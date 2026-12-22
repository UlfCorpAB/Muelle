//! Shows a window where it is, on another display, while the pointer rests
//! on it in the Show Desktop button's drawer: a live picture of it over
//! everything there, with the rest of that display dimmed so that it stands
//! out. The window itself is left alone: not raised, restored nor activated.

use std::sync::OnceLock;

use anyhow::Result;
use windows::{
    UI::Composition::{Desktop::DesktopWindowTarget, SpriteVisual},
    Win32::{
        Foundation::{HWND, LPARAM, LRESULT, RECT, WPARAM},
        Graphics::Dwm::{
            DWM_THUMBNAIL_PROPERTIES, DWM_TNP_OPACITY, DWM_TNP_RECTDESTINATION,
            DWM_TNP_SOURCECLIENTAREAONLY, DWM_TNP_VISIBLE, DwmQueryThumbnailSourceSize,
            DwmRegisterThumbnail, DwmUnregisterThumbnail, DwmUpdateThumbnailProperties,
        },
        System::{LibraryLoader::GetModuleHandleW, WinRT::Composition::ICompositorDesktopInterop},
        UI::WindowsAndMessaging::{
            CreateWindowExW, DefWindowProcW, DestroyWindow, RegisterClassW, SWP_NOACTIVATE,
            SWP_NOMOVE, SWP_NOSIZE, SWP_SHOWWINDOW, SetWindowPos, WNDCLASSW, WS_EX_LAYERED,
            WS_EX_NOACTIVATE, WS_EX_NOREDIRECTIONBITMAP, WS_EX_TOOLWINDOW, WS_EX_TOPMOST,
            WS_EX_TRANSPARENT, WS_POPUP,
        },
    },
    core::{Interface, w},
};
use windows_numerics::Vector2;

use crate::gfx::Gfx;

/// How dark the rest of the display gets: 0 = not at all, 1 = black.
const DIM: f32 = 0.35;
const FADE_IN_SECONDS: f32 = 0.16;
const FADE_OUT_SECONDS: f32 = 0.14;

/// A window's live picture, drawn by DWM.
struct Picture {
    hwnd: isize,
    thumbnail: isize,
    /// How far in it has faded, from 0 to 1.
    shown: f32,
}

impl Picture {
    fn new(overlay: HWND, hwnd: isize, place: RECT) -> Option<Self> {
        // SAFETY: Both are windows; the call fails for a source that closed.
        let thumbnail = unsafe { DwmRegisterThumbnail(overlay, HWND(hwnd as *mut _)) }.ok()?;
        let picture = Self {
            hwnd,
            thumbnail,
            shown: 0.0,
        };
        // SAFETY: The thumbnail registered just above.
        let source = unsafe { DwmQueryThumbnailSourceSize(thumbnail) }.unwrap_or_default();
        picture.update(&DWM_THUMBNAIL_PROPERTIES {
            dwFlags: DWM_TNP_RECTDESTINATION
                | DWM_TNP_VISIBLE
                | DWM_TNP_OPACITY
                | DWM_TNP_SOURCECLIENTAREAONLY,
            rcDestination: fitted(place, (source.cx, source.cy)),
            opacity: 0,
            fVisible: true.into(),
            fSourceClientAreaOnly: false.into(),
            ..Default::default()
        });
        Some(picture)
    }

    fn set_opacity(&self, opacity: f32) {
        self.update(&DWM_THUMBNAIL_PROPERTIES {
            dwFlags: DWM_TNP_OPACITY,
            opacity: (opacity.clamp(0.0, 1.0) * 255.0).round() as u8,
            ..Default::default()
        });
    }

    fn update(&self, properties: &DWM_THUMBNAIL_PROPERTIES) {
        // SAFETY: A live thumbnail of ours; it fails once its window is gone.
        unsafe {
            let _ = DwmUpdateThumbnailProperties(self.thumbnail, properties);
        }
    }
}

impl Drop for Picture {
    fn drop(&mut self) {
        // SAFETY: Registered in `new` and released once.
        unsafe {
            let _ = DwmUnregisterThumbnail(self.thumbnail);
        }
    }
}

pub struct Peek {
    overlay: HWND,
    _target: DesktopWindowTarget,
    /// Darkens the display under the pictures.
    dim: SpriteVisual,
    screen: RECT,
    /// The window shown last; under it, the one it takes over from.
    pictures: Vec<Picture>,
    /// How far in the whole has faded, from 0 to 1.
    shown: f32,
    leaving: bool,
}

impl Peek {
    /// Fades in `hwnd` at `frame`, on the display `screen`, just under the
    /// dock's window `below`. `None` if Windows cannot show it.
    pub fn show(gfx: &Gfx, hwnd: isize, frame: RECT, screen: RECT, below: HWND) -> Option<Self> {
        let overlay = create_window(screen)?;
        let tree = || -> Result<(DesktopWindowTarget, SpriteVisual)> {
            // SAFETY: Our own live window, on its owning thread.
            let target = unsafe {
                gfx.compositor
                    .cast::<ICompositorDesktopInterop>()?
                    .CreateDesktopWindowTarget(overlay, true)?
            };
            let dim = gfx.compositor.CreateSpriteVisual()?;
            dim.SetRelativeSizeAdjustment(Vector2 { X: 1.0, Y: 1.0 })?;
            dim.SetBrush(
                &gfx.compositor
                    .CreateColorBrushWithColor(windows::UI::Colors::Black()?)?,
            )?;
            dim.SetOpacity(0.0)?;
            target.SetRoot(&dim)?;
            Ok((target, dim))
        };
        let Ok((target, dim)) = tree() else {
            // SAFETY: Our own window, destroyed once.
            unsafe {
                let _ = DestroyWindow(overlay);
            }
            return None;
        };
        let mut peek = Self {
            overlay,
            _target: target,
            dim,
            screen,
            pictures: Vec::new(),
            shown: 0.0,
            leaving: false,
        };
        if !peek.turn_to(hwnd, frame, screen) {
            return None;
        }
        // SAFETY: Shows our own window without activating it.
        unsafe {
            let _ = SetWindowPos(
                overlay,
                Some(below),
                0,
                0,
                0,
                0,
                SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_SHOWWINDOW,
            );
        }
        Some(peek)
    }

    /// Fades over to `hwnd` at `frame`. `false` if it is on another display
    /// or cannot be shown.
    pub fn turn_to(&mut self, hwnd: isize, frame: RECT, screen: RECT) -> bool {
        if screen != self.screen {
            return false;
        }
        let place = RECT {
            left: frame.left - screen.left,
            top: frame.top - screen.top,
            right: frame.right - screen.left,
            bottom: frame.bottom - screen.top,
        };
        // Back to one that is still fading: it starts over, on top.
        self.pictures.retain(|picture| picture.hwnd != hwnd);
        let Some(picture) = Picture::new(self.overlay, hwnd, place) else {
            return false;
        };
        self.pictures.push(picture);
        self.leaving = false;
        true
    }

    /// The window it shows, unless it is on its way out.
    pub fn window(&self) -> Option<isize> {
        self.pictures
            .last()
            .filter(|_| !self.leaving)
            .map(|picture| picture.hwnd)
    }

    pub fn leave(&mut self) {
        self.leaving = true;
    }

    pub fn is_moving(&self) -> bool {
        self.leaving
            || self.shown < 1.0
            || self
                .pictures
                .last()
                .is_some_and(|picture| picture.shown < 1.0)
    }

    /// Moves the fades on by `dt` seconds. `false` once it has faded out.
    pub fn step(&mut self, dt: f32) -> bool {
        if !self.is_moving() {
            return true;
        }
        self.shown = faded(self.shown, self.leaving, dt);
        if self.leaving && self.shown <= 0.0 {
            return false;
        }
        if let Some(picture) = self.pictures.last_mut() {
            picture.shown = faded(picture.shown, false, dt);
            if picture.shown >= 1.0 {
                let replaced = self.pictures.len() - 1;
                self.pictures.drain(..replaced);
            }
        }
        let _ = self.dim.SetOpacity(eased(self.shown) * DIM);
        for picture in &self.pictures {
            let leaving = if self.leaving { eased(self.shown) } else { 1.0 };
            picture.set_opacity(eased(picture.shown) * leaving);
        }
        true
    }
}

impl Drop for Peek {
    fn drop(&mut self) {
        self.pictures.clear();
        // SAFETY: Our own window, destroyed once on its owning thread.
        unsafe {
            let _ = DestroyWindow(self.overlay);
        }
    }
}

/// `shown` after `dt` seconds of fading in, or out.
fn faded(shown: f32, out: bool, dt: f32) -> f32 {
    if out {
        (shown - dt / FADE_OUT_SECONDS).max(0.0)
    } else {
        (shown + dt / FADE_IN_SECONDS).min(1.0)
    }
}

fn eased(t: f32) -> f32 {
    t * t * (3.0 - 2.0 * t)
}

/// `place`, or as much of its middle as a picture of `size` fills without
/// being stretched. The two only differ when Windows does not know where a
/// minimized window goes back to.
fn fitted(place: RECT, size: (i32, i32)) -> RECT {
    let (width, height) = (place.right - place.left, place.bottom - place.top);
    if size.0 <= 0 || size.1 <= 0 || width <= 0 || height <= 0 {
        return place;
    }
    let scale = (width as f32 / size.0 as f32).min(height as f32 / size.1 as f32);
    let (fit_width, fit_height) = (size.0 as f32 * scale, size.1 as f32 * scale);
    // A few pixels off are the window's borders, not another shape.
    if width as f32 - fit_width < width as f32 * 0.03
        && height as f32 - fit_height < height as f32 * 0.03
    {
        return place;
    }
    let left = place.left + ((width as f32 - fit_width) / 2.0).round() as i32;
    let top = place.top + ((height as f32 - fit_height) / 2.0).round() as i32;
    RECT {
        left,
        top,
        right: left + fit_width.round() as i32,
        bottom: top + fit_height.round() as i32,
    }
}

unsafe extern "system" fn overlay_proc(hwnd: HWND, msg: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    // SAFETY: Forwards the untouched message of our own window.
    unsafe { DefWindowProcW(hwnd, msg, w, l) }
}

/// A transparent, click-through window over the display `screen`.
fn create_window(screen: RECT) -> Option<HWND> {
    static CLASS: OnceLock<bool> = OnceLock::new();
    let class = w!("MuellePeek");
    // SAFETY: Standard class registration and window creation on the UI
    // thread; `Peek` destroys the window.
    unsafe {
        let instance = GetModuleHandleW(None).ok()?;
        CLASS.get_or_init(|| {
            RegisterClassW(&WNDCLASSW {
                lpfnWndProc: Some(overlay_proc),
                hInstance: instance.into(),
                lpszClassName: class,
                ..Default::default()
            }) != 0
        });
        CreateWindowExW(
            WS_EX_LAYERED
                | WS_EX_TRANSPARENT
                | WS_EX_NOREDIRECTIONBITMAP
                | WS_EX_TOPMOST
                | WS_EX_TOOLWINDOW
                | WS_EX_NOACTIVATE,
            class,
            w!(""),
            WS_POPUP,
            screen.left,
            screen.top,
            screen.right - screen.left,
            screen.bottom - screen.top,
            None,
            None,
            Some(instance.into()),
            None,
        )
        .ok()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const PLACE: RECT = RECT {
        left: 100,
        top: 50,
        right: 900,
        bottom: 650,
    };

    #[test]
    fn a_picture_should_fill_its_windows_place() {
        assert_eq!(fitted(PLACE, (800, 600)), PLACE);
        // The invisible borders make the source a little larger.
        assert_eq!(fitted(PLACE, (814, 607)), PLACE);
        // Unknown: as if it were right.
        assert_eq!(fitted(PLACE, (0, 0)), PLACE);
    }

    #[test]
    fn a_picture_of_another_shape_should_not_be_stretched() {
        let wide = fitted(PLACE, (1600, 600));
        assert_eq!((wide.left, wide.right), (100, 900));
        assert_eq!((wide.top, wide.bottom), (200, 500));
        let tall = fitted(PLACE, (300, 600));
        assert_eq!((tall.top, tall.bottom), (50, 650));
        assert_eq!((tall.left, tall.right), (350, 650));
    }

    #[test]
    fn fades_should_end_where_they_are_going() {
        let mut shown = 0.0;
        for _ in 0..30 {
            shown = faded(shown, false, 1.0 / 60.0);
        }
        assert_eq!(shown, 1.0);
        for _ in 0..30 {
            shown = faded(shown, true, 1.0 / 60.0);
        }
        assert_eq!(shown, 0.0);
    }
}
