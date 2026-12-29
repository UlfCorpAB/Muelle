//! What Windows has to say about an icon, on a slip of glass under it. Clicks
//! go through it.
use crate::{
    appearance::Look,
    control_center::view::fade,
    gfx::{
        Gfx,
        menu::{Mark, paint},
    },
    scene::{Theme, shadow},
};
use anyhow::Result;
use std::sync::OnceLock;
use windows::{
    UI::Composition::{Desktop::DesktopWindowTarget, Visual},
    Win32::{
        Foundation::{HWND, LPARAM, LRESULT, RECT, WPARAM},
        System::{LibraryLoader::GetModuleHandleW, WinRT::Composition::ICompositorDesktopInterop},
        UI::WindowsAndMessaging::*,
    },
    core::{Interface, w},
};
use windows_numerics::{Vector2, Vector3};

const FONT: f32 = 12.0;
const PAD: (f32, f32) = (9.0, 5.0);
const RADIUS: f32 = 8.0;
/// The longest line, room for the shadow, and the space under the icon.
const MOST: f32 = 280.0;
const ROOM: f32 = 40.0;
const GAP: f32 = 2.0;
const MARGIN: f32 = 6.0;

pub struct Tip {
    hwnd: HWND,
    target: DesktopWindowTarget,
}

impl Tip {
    /// Shows `text` under `button`, on the display `screen`; both in pixels.
    pub fn show(
        gfx: &Gfx,
        look: Look,
        scale: f32,
        text: &str,
        button: RECT,
        screen: RECT,
    ) -> Result<Self> {
        let px = |v: f32| (v * scale).round();
        let words = gfx.paragraph(text, FONT * scale, 400, px(MOST))?;
        let size = Vector2::new(
            words.width + 2.0 * px(PAD.0),
            words.height + 2.0 * px(PAD.1),
        );
        let ink = if look.light {
            paint(23, 23, 26, 1.0)
        } else {
            paint(255, 255, 255, 1.0)
        };
        let at = (px(PAD.0), px(PAD.1));
        let picture = gfx.menu_sheet(
            size.X,
            size.Y,
            &[Mark::Words {
                words: &words,
                at,
                ink,
            }],
        )?;

        let c = &gfx.compositor;
        let root = c.CreateContainerVisual()?;
        root.SetRelativeSizeAdjustment(Vector2::new(1.0, 1.0))?;
        let slip = c.CreateContainerVisual()?;
        slip.SetSize(size)?;
        slip.SetOffset(Vector3::new(px(ROOM), px(ROOM), 0.0))?;
        root.Children()?.InsertAtTop(&slip)?;
        let layers = slip.Children()?;
        let radius = RADIUS * scale;
        layers.InsertAtTop(&shadow(gfx, size, radius, scale, look.light)?)?;
        let tint = crate::menu::MenuStyle::Phone.inks(look.light).glass;
        layers.InsertAtTop(&Theme::menu(gfx, look, tint, size, radius, scale)?)?;
        let sprite = c.CreateSpriteVisual()?;
        sprite.SetSize(size)?;
        sprite.SetBrush(&picture)?;
        layers.InsertAtTop(&sprite)?;

        let (left, top) = place((size.X as i32, size.Y as i32), button, screen, scale);
        let room = px(ROOM) as i32;
        let bounds = RECT {
            left: left - room,
            top: top - room,
            right: left + size.X as i32 + room,
            bottom: top + size.Y as i32 + room,
        };
        let hwnd = create(bounds)?;
        // SAFETY: Our own live window; it is destroyed if this fails.
        let target = unsafe {
            c.cast::<ICompositorDesktopInterop>()
                .and_then(|interop| interop.CreateDesktopWindowTarget(hwnd, true))
        };
        let target = target.inspect_err(|_| {
            // SAFETY: Our own window, which nothing uses.
            let _ = unsafe { DestroyWindow(hwnd) };
        })?;
        let tip = Self { hwnd, target };
        tip.target.SetRoot(&root)?;
        fade(c, &slip, 0.0, 1.0, 90)?;
        // SAFETY: Our own window.
        let _ = unsafe { ShowWindow(hwnd, SW_SHOWNOACTIVATE) };
        Ok(tip)
    }
}

impl Drop for Tip {
    fn drop(&mut self) {
        let _ = self.target.SetRoot(None::<&Visual>);
        let _ = self.target.Close();
        // SAFETY: Our own window.
        let _ = unsafe { DestroyWindow(self.hwnd) };
    }
}

/// Under the button's middle, but on the display.
fn place(size: (i32, i32), button: RECT, screen: RECT, scale: f32) -> (i32, i32) {
    let px = |v: f32| (v * scale).round() as i32;
    let left = (button.left + button.right - size.0) / 2;
    let most = screen.right - px(MARGIN) - size.0;
    let under = button.bottom + px(GAP);
    let top = if under + size.1 > screen.bottom - px(MARGIN) {
        button.top - px(GAP) - size.1
    } else {
        under
    };
    (left.min(most).max(screen.left + px(MARGIN)), top)
}

fn create(bounds: RECT) -> Result<HWND> {
    static CLASS: OnceLock<()> = OnceLock::new();
    // SAFETY: A window class and a window of our own.
    unsafe {
        let instance = GetModuleHandleW(None)?;
        let class = w!("MuelleTrayTip");
        CLASS.get_or_init(|| {
            RegisterClassW(&WNDCLASSW {
                lpfnWndProc: Some(procedure),
                hInstance: instance.into(),
                lpszClassName: class,
                ..Default::default()
            });
        });
        let hwnd = CreateWindowExW(
            WS_EX_NOREDIRECTIONBITMAP
                | WS_EX_LAYERED
                | WS_EX_TRANSPARENT
                | WS_EX_NOACTIVATE
                | WS_EX_TOOLWINDOW
                | WS_EX_TOPMOST,
            class,
            w!(""),
            WS_POPUP,
            bounds.left,
            bounds.top,
            bounds.right - bounds.left,
            bounds.bottom - bounds.top,
            None,
            None,
            Some(instance.into()),
            None,
        )?;
        muelle_shell::system::enable_backdrop(hwnd.0 as isize);
        Ok(hwnd)
    }
}

unsafe extern "system" fn procedure(hwnd: HWND, msg: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    // SAFETY: The message as it came.
    unsafe { DefWindowProcW(hwnd, msg, w, l) }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_tip_should_be_under_its_icon_and_on_the_display() {
        let rect = |left, top, right, bottom| RECT {
            left,
            top,
            right,
            bottom,
        };
        let screen = rect(0, 0, 1920, 1080);
        let button = rect(1000, 100, 1040, 140);
        assert_eq!(place((100, 24), button, screen, 1.0), (970, 142));
        let at_the_end = rect(1870, 100, 1910, 140);
        assert_eq!(place((200, 24), at_the_end, screen, 1.0), (1714, 142));
        let at_the_foot = rect(1000, 1030, 1040, 1070);
        assert_eq!(place((100, 24), at_the_foot, screen, 1.0), (970, 1004));
    }
}
