//! The analogue clock on the desktop, like a macOS widget. It lies above the
//! wallpaper and its icons and below every window (see
//! `muelle_shell::desktop_layer`), and never takes the focus.
//!
//! As the dock, it is two windows. One draws and lets the mouse through; it
//! spans every display, so that the clock moves inside it, in step with the
//! compositor. The other, invisible, is the card's own shape and takes the
//! clicks: around the clock they reach the desktop.
//!
//! The hands are turned by the compositor on its own; the dock sleeps.

pub mod placement;

use std::{sync::OnceLock, time::Duration};

use anyhow::Result;
use muelle_core::clock::{HOUR_HAND_TURN, Hands, MINUTE_HAND_TURN, SECOND_HAND_TURN};
use windows::{
    UI::Composition::{
        AnimationIterationBehavior, CompositionBrush, CompositionEasingFunction, ContainerVisual,
        Desktop::DesktopWindowTarget, SpriteVisual,
    },
    Win32::{
        Foundation::{HANDLE, HWND, LPARAM, LRESULT, POINT, RECT, WPARAM},
        Graphics::Gdi::{CreateRoundRectRgn, SetWindowRgn},
        System::{LibraryLoader::GetModuleHandleW, WinRT::Composition::ICompositorDesktopInterop},
        UI::{
            Input::KeyboardAndMouse::{GetCapture, ReleaseCapture, SetCapture},
            WindowsAndMessaging::{
                CreateWindowExW, DefWindowProcW, DestroyWindow, GetMessagePos, GetSystemMetrics,
                IDC_ARROW, LoadCursorW, MA_NOACTIVATE, RegisterClassW, SM_CXVIRTUALSCREEN,
                SM_CYVIRTUALSCREEN, SM_XVIRTUALSCREEN, SM_YVIRTUALSCREEN, SWP_NOACTIVATE,
                SWP_NOZORDER, SetPropW, SetWindowPos, WINDOW_EX_STYLE, WM_CAPTURECHANGED,
                WM_LBUTTONDOWN, WM_LBUTTONUP, WM_MOUSEACTIVATE, WM_MOUSEMOVE, WM_RBUTTONUP,
                WNDCLASSW, WS_EX_LAYERED, WS_EX_NOACTIVATE, WS_EX_NOREDIRECTIONBITMAP,
                WS_EX_TOOLWINDOW, WS_EX_TRANSPARENT, WS_POPUP,
            },
        },
    },
    core::{Interface, h, w},
};
use windows_numerics::{Vector2, Vector3};

use crate::{
    appearance::Look,
    gfx::{
        Gfx,
        clock::{CLOCK_RADIUS, ClockHand, ClockStyle},
    },
};

/// Room for the shadow around the card, in logical pixels.
const SHADOW: f32 = 26.0;
/// How much larger the clock is while it is being dragged.
const LIFTED: f32 = 1.04;
/// How much of its colour the wallpaper keeps behind the quiet clock, in
/// percent.
const QUIET_VIBRANCY: u8 = 70;
/// The shadow of the quiet clock, against the usual one.
const QUIET_SHADOW: f32 = 0.6;

pub const FADE: Duration = Duration::from_millis(350);
const GLIDE: Duration = Duration::from_millis(260);
const LIFT: Duration = Duration::from_millis(180);

/// What the mouse did on the clock, posted to the dock with the point on
/// screen (see [`crate::app::clock_signal`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(usize)]
pub enum Touch {
    Press,
    Move,
    Release,
    /// Another window took the mouse in the middle of a press.
    Cancel,
    Menu,
}

impl Touch {
    pub fn from_message(value: usize) -> Option<Self> {
        [
            Self::Press,
            Self::Move,
            Self::Release,
            Self::Cancel,
            Self::Menu,
        ]
        .into_iter()
        .find(|touch| *touch as usize == value)
    }
}

/// How the hands move.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Pace {
    /// All three glide.
    Sweep,
    /// Once a minute, without the second hand: to save energy, or because
    /// Windows' animations are off, or while something runs full screen.
    Minutes,
    /// Nobody sees the clock.
    Rest,
}

/// What the pace depends on.
#[derive(Clone, Copy, Debug, Default)]
pub struct Surroundings {
    /// Under other windows, or the session is locked.
    pub hidden: bool,
    pub fullscreen: bool,
    pub energy_saver: bool,
    pub animations_off: bool,
}

impl Surroundings {
    pub fn pace(self) -> Pace {
        if self.hidden {
            Pace::Rest
        } else if self.fullscreen || self.energy_saver || self.animations_off {
            Pace::Minutes
        } else {
            Pace::Sweep
        }
    }
}

/// What is in front of the clock.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Front {
    Desktop,
    App,
    /// A menu, Start, the dock's own windows...
    Passing,
}

/// Whether the clock is quiet, as macOS' widgets: without colour while an app
/// is in use. Something passing changes nothing, unless no app is left.
pub fn is_quiet(front: Front, any_app_open: bool, before: bool) -> bool {
    match front {
        Front::Desktop => false,
        Front::App => true,
        Front::Passing => before && any_app_open,
    }
}

/// What the drawing depends on.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Key {
    /// In physical pixels.
    pub side: u32,
    pub scale: f32,
    pub look: Look,
}

/// A colour and a quiet version of the same thing, one over the other.
struct Pair {
    colour: SpriteVisual,
    quiet: SpriteVisual,
}

struct Tree {
    /// The clock: moves in the window, and grows while it is dragged.
    body: ContainerVisual,
    shadow: SpriteVisual,
    faces: Pair,
    /// What shows through the quiet face.
    glass: Option<ContainerVisual>,
    /// In the order of [`ClockHand`]: what turns, and what is drawn on it.
    hands: [(ContainerVisual, Pair); 3],
}

pub struct DesktopClock {
    visual: HWND,
    input: HWND,
    target: DesktopWindowTarget,
    tree: Tree,
    key: Key,
    /// Of the drawing window, on screen.
    bounds: RECT,
    /// The card's top left corner, on screen.
    at: (i32, i32),
    quiet: bool,
    pace: Pace,
}

impl DesktopClock {
    /// A clock with its corner at `at`, hidden until a
    /// [`muelle_shell::desktop_layer::Keeper`] shows its windows.
    pub fn new(gfx: &Gfx, key: Key, at: (i32, i32)) -> Result<Self> {
        let bounds = every_display();
        let visual = create_window(WS_EX_LAYERED | WS_EX_TRANSPARENT, bounds)?;
        let input = match create_window(WINDOW_EX_STYLE::default(), RECT::default()) {
            Ok(input) => input,
            Err(error) => {
                destroy(visual);
                return Err(error);
            }
        };
        muelle_shell::system::enable_backdrop(visual.0 as isize);
        let make = || -> Result<(DesktopWindowTarget, Tree)> {
            // SAFETY: Our own live window, on its owning thread.
            let target = unsafe {
                gfx.compositor
                    .cast::<ICompositorDesktopInterop>()?
                    .CreateDesktopWindowTarget(visual, true)?
            };
            Ok((target, Tree::new(gfx, key)?))
        };
        let (target, tree) = match make() {
            Ok(made) => made,
            Err(error) => {
                destroy(visual);
                destroy(input);
                return Err(error);
            }
        };
        let clock = Self {
            visual,
            input,
            target,
            tree,
            key,
            bounds,
            at,
            quiet: false,
            pace: Pace::Rest,
        };
        clock.show_tree()?;
        clock.shape_input();
        Ok(clock)
    }

    /// Its windows, from top to bottom.
    pub fn windows(&self) -> [isize; 2] {
        [self.input.0 as isize, self.visual.0 as isize]
    }

    pub fn key(&self) -> Key {
        self.key
    }

    pub fn at(&self) -> (i32, i32) {
        self.at
    }

    pub fn is_quiet(&self) -> bool {
        self.quiet
    }

    /// The card, on screen.
    pub fn card(&self) -> RECT {
        let side = self.key.side as i32;
        RECT {
            left: self.at.0,
            top: self.at.1,
            right: self.at.0 + side,
            bottom: self.at.1 + side,
        }
    }

    /// Draws the clock again for `key`, and covers the displays there are now.
    /// The hands need a new [`Self::set_pace`] afterwards if it says so.
    pub fn redraw(&mut self, gfx: &Gfx, key: Key) -> Result<bool> {
        let bounds = every_display();
        if bounds != self.bounds {
            self.bounds = bounds;
            move_window(self.visual, bounds);
            self.go(self.at)?;
        }
        if key == self.key {
            return Ok(false);
        }
        self.tree = Tree::new(gfx, key)?;
        self.key = key;
        self.show_tree()?;
        self.shape_input();
        Ok(true)
    }

    fn show_tree(&self) -> Result<()> {
        self.tree.set_quiet(self.quiet)?;
        self.go(self.at)?;
        self.target.SetRoot(&self.tree.body)?;
        Ok(())
    }

    /// Gives the window that takes the clicks the card's place and shape.
    fn shape_input(&self) {
        move_window(self.input, self.card());
        let side = self.key.side as i32;
        let round = (self.key.side as f32 * CLOCK_RADIUS * 2.0).round() as i32;
        // SAFETY: Windows owns the region once it is set; the call fails for
        // an invalid one, and then the whole square takes the clicks.
        unsafe {
            let region = CreateRoundRectRgn(0, 0, side + 1, side + 1, round, round);
            let _ = SetWindowRgn(self.input, Some(region), false);
        }
    }

    /// Where the body goes in the window for a card at `at`.
    fn offset(&self, at: (i32, i32)) -> Vector3 {
        Vector3::new(
            (at.0 - self.bounds.left) as f32,
            (at.1 - self.bounds.top) as f32,
            0.0,
        )
    }

    fn go(&self, at: (i32, i32)) -> Result<()> {
        self.tree.body.StopAnimation(h!("Offset"))?;
        self.tree.body.SetOffset(self.offset(at))?;
        Ok(())
    }

    /// Follows the pointer: at once.
    pub fn move_to(&mut self, at: (i32, i32)) -> Result<()> {
        if at == self.at {
            return Ok(());
        }
        self.at = at;
        self.go(at)?;
        move_window(self.input, self.card());
        Ok(())
    }

    /// Slides to its place after a drop.
    pub fn glide_to(&mut self, gfx: &Gfx, at: (i32, i32)) -> Result<()> {
        if at == self.at {
            return Ok(());
        }
        let (from, to) = (self.offset(self.at), self.offset(at));
        self.at = at;
        move_window(self.input, self.card());
        let slide = gfx.compositor.CreateVector3KeyFrameAnimation()?;
        slide.InsertKeyFrame(0.0, from)?;
        slide.InsertKeyFrameWithEasingFunction(1.0, to, &settling(gfx)?)?;
        slide.SetDuration(GLIDE.into())?;
        self.tree.body.StartAnimation(h!("Offset"), &slide)?;
        Ok(())
    }

    /// Picked up, or put down.
    pub fn lift(&self, gfx: &Gfx, up: bool) -> Result<()> {
        let size = if up { LIFTED } else { 1.0 };
        let grow = gfx.compositor.CreateVector3KeyFrameAnimation()?;
        grow.InsertKeyFrameWithEasingFunction(1.0, Vector3::new(size, size, 1.0), &settling(gfx)?)?;
        grow.SetDuration(LIFT.into())?;
        self.tree.body.StartAnimation(h!("Scale"), &grow)?;
        Ok(())
    }

    /// Fades to the quiet clock, or back to the one with colour.
    pub fn set_quiet(&mut self, gfx: &Gfx, quiet: bool, animate: bool) -> Result<()> {
        if quiet == self.quiet {
            return Ok(());
        }
        self.quiet = quiet;
        if animate {
            self.tree.fade_quiet(gfx, quiet)
        } else {
            self.tree.set_quiet(quiet)
        }
    }

    pub fn pace(&self) -> Pace {
        self.pace
    }

    /// Sets the hands to the time `seconds` after midnight and leaves them
    /// moving at `pace`.
    pub fn set_pace(&mut self, gfx: &Gfx, pace: Pace, seconds: f64) -> Result<()> {
        self.pace = pace;
        self.tree.set_hands(gfx, pace, seconds)
    }

    /// The wallpaper changed: see `Gfx::refresh_backdrops`.
    pub fn refresh_backdrops(&self, gfx: &Gfx) -> Result<()> {
        gfx.refresh_backdrops(&self.tree.body)?;
        Ok(())
    }
}

impl Drop for DesktopClock {
    fn drop(&mut self) {
        let _ = self.target.Close();
        destroy(self.input);
        destroy(self.visual);
    }
}

impl Tree {
    fn new(gfx: &Gfx, key: Key) -> Result<Self> {
        let c = &gfx.compositor;
        let side = key.side as f32;
        let whole = Vector2::new(side, side);
        let middle = Vector3::new(side / 2.0, side / 2.0, 0.0);
        let style = |quiet| ClockStyle {
            light: key.look.light,
            quiet,
            glass: key.look.glass,
        };
        let sprite = |brush: &CompositionBrush, size: Vector2| {
            let sprite = c.CreateSpriteVisual()?;
            sprite.SetBrush(brush)?;
            sprite.SetSize(size)?;
            anyhow::Ok(sprite)
        };

        let body = c.CreateContainerVisual()?;
        body.SetSize(whole)?;
        body.SetCenterPoint(middle)?;
        let layers = body.Children()?;

        let spread = (SHADOW * key.scale).ceil();
        let shadow = sprite(
            &gfx.clock_shadow(side, spread)?.cast()?,
            Vector2::new(side + spread * 2.0, side + spread * 2.0),
        )?;
        shadow.SetOffset(Vector3::new(-spread, -spread, 0.0))?;
        layers.InsertAtTop(&shadow)?;

        let glass = if key.look.glass {
            let glass = c.CreateContainerVisual()?;
            glass.SetSize(whole)?;
            let corners = c.CreateRoundedRectangleGeometry()?;
            corners.SetSize(whole)?;
            corners.SetCornerRadius(Vector2::new(side * CLOCK_RADIUS, side * CLOCK_RADIUS))?;
            glass.SetClip(&c.CreateGeometricClipWithGeometry(&corners)?)?;
            glass
                .Children()?
                .InsertAtTop(&sprite(&gfx.backdrop(QUIET_VIBRANCY, 255)?, whole)?)?;
            layers.InsertAtTop(&glass)?;
            Some(glass)
        } else {
            None
        };
        let face = |quiet| {
            let face = sprite(&gfx.clock_face(key.side, style(quiet))?.cast()?, whole)?;
            layers.InsertAtTop(&face)?;
            anyhow::Ok(face)
        };
        let faces = Pair {
            quiet: face(true)?,
            colour: face(false)?,
        };

        let hand = |hand: ClockHand| {
            let turning = c.CreateContainerVisual()?;
            turning.SetSize(whole)?;
            turning.SetCenterPoint(middle)?;
            let drawn = |quiet| {
                let drawn = gfx.clock_hand(hand, side, style(quiet))?;
                let sprite = sprite(
                    &drawn.brush.cast()?,
                    Vector2::new(drawn.width, drawn.height),
                )?;
                sprite.SetOffset(Vector3::new(
                    (side - drawn.width) / 2.0,
                    side / 2.0 - drawn.pivot,
                    0.0,
                ))?;
                turning.Children()?.InsertAtTop(&sprite)?;
                anyhow::Ok(sprite)
            };
            let pair = Pair {
                quiet: drawn(true)?,
                colour: drawn(false)?,
            };
            layers.InsertAtTop(&turning)?;
            anyhow::Ok((turning, pair))
        };
        let hands = [
            hand(ClockHand::Hour)?,
            hand(ClockHand::Minute)?,
            hand(ClockHand::Second)?,
        ];
        Ok(Self {
            body,
            shadow,
            faces,
            glass,
            hands,
        })
    }

    /// Everything that fades, with its opacity when quiet and with colour.
    fn fading(&self) -> Result<Vec<(ContainerVisual, f32, f32)>> {
        let mut fading = vec![(self.shadow.cast()?, QUIET_SHADOW, 1.0)];
        for pair in std::iter::once(&self.faces).chain(self.hands.iter().map(|(_, pair)| pair)) {
            fading.push((pair.quiet.cast()?, 1.0, 0.0));
            fading.push((pair.colour.cast()?, 0.0, 1.0));
        }
        if let Some(glass) = &self.glass {
            fading.push((glass.clone(), 1.0, 0.0));
        }
        Ok(fading)
    }

    fn set_quiet(&self, quiet: bool) -> Result<()> {
        for (visual, when_quiet, with_colour) in self.fading()? {
            visual.StopAnimation(h!("Opacity"))?;
            visual.SetOpacity(if quiet { when_quiet } else { with_colour })?;
        }
        Ok(())
    }

    fn fade_quiet(&self, gfx: &Gfx, quiet: bool) -> Result<()> {
        for (visual, when_quiet, with_colour) in self.fading()? {
            let to = if quiet { when_quiet } else { with_colour };
            fade(gfx, &visual, to)?;
        }
        Ok(())
    }

    fn set_hands(&self, gfx: &Gfx, pace: Pace, seconds: f64) -> Result<()> {
        let hands = match pace {
            Pace::Minutes => Hands::at_minute(seconds),
            Pace::Sweep | Pace::Rest => Hands::at(seconds),
        };
        let angles = [
            (hands.hour, HOUR_HAND_TURN),
            (hands.minute, MINUTE_HAND_TURN),
            (hands.second, SECOND_HAND_TURN),
        ];
        for ((turning, _), (angle, turn)) in self.hands.iter().zip(angles) {
            turning.StopAnimation(h!("RotationAngleInDegrees"))?;
            turning.SetRotationAngleInDegrees(angle)?;
            if pace == Pace::Sweep {
                let sweep = gfx.compositor.CreateScalarKeyFrameAnimation()?;
                let even = gfx.compositor.CreateLinearEasingFunction()?;
                sweep.InsertKeyFrame(0.0, angle)?;
                sweep.InsertKeyFrameWithEasingFunction(1.0, angle + 360.0, &even)?;
                sweep.SetDuration(turn.into())?;
                sweep.SetIterationBehavior(AnimationIterationBehavior::Forever)?;
                turning.StartAnimation(h!("RotationAngleInDegrees"), &sweep)?;
            }
        }
        let second = &self.hands[ClockHand::Second as usize].0;
        match pace {
            Pace::Sweep => fade(gfx, second, 1.0),
            Pace::Minutes => {
                second.StopAnimation(h!("Opacity"))?;
                second.SetOpacity(0.0)?;
                Ok(())
            }
            Pace::Rest => Ok(()),
        }
    }
}

/// From the opacity it has now to `to`.
pub fn fade(gfx: &Gfx, visual: &ContainerVisual, to: f32) -> Result<()> {
    let fade = gfx.compositor.CreateScalarKeyFrameAnimation()?;
    fade.InsertKeyFrameWithEasingFunction(1.0, to, &settling(gfx)?)?;
    fade.SetDuration(FADE.into())?;
    visual.StartAnimation(h!("Opacity"), &fade)?;
    Ok(())
}

/// Quick at first, and slower towards the end.
pub fn settling(gfx: &Gfx) -> Result<CompositionEasingFunction> {
    Ok(gfx
        .compositor
        .CreateCubicBezierEasingFunction(Vector2::new(0.2, 0.8), Vector2::new(0.2, 1.0))?
        .cast()?)
}

/// The rectangle around every display.
fn every_display() -> RECT {
    // SAFETY: Read-only system metrics.
    let [left, top, width, height] = [
        SM_XVIRTUALSCREEN,
        SM_YVIRTUALSCREEN,
        SM_CXVIRTUALSCREEN,
        SM_CYVIRTUALSCREEN,
    ]
    .map(|metric| unsafe { GetSystemMetrics(metric) });
    RECT {
        left,
        top,
        right: left + width,
        bottom: top + height,
    }
}

pub fn move_window(hwnd: HWND, to: RECT) {
    // SAFETY: Our own window, on its owning thread; its place in the order
    // belongs to the desktop layer's keeper.
    unsafe {
        let _ = SetWindowPos(
            hwnd,
            None,
            to.left,
            to.top,
            to.right - to.left,
            to.bottom - to.top,
            SWP_NOZORDER | SWP_NOACTIVATE,
        );
    }
}

pub fn destroy(hwnd: HWND) {
    // SAFETY: Our own window, destroyed once on its owning thread.
    unsafe {
        let _ = DestroyWindow(hwnd);
    }
}

/// A window that never takes the focus nor shows in the taskbar or Alt+Tab,
/// hidden for now.
pub fn create_window(extra: WINDOW_EX_STYLE, place: RECT) -> Result<HWND> {
    static CLASS: OnceLock<bool> = OnceLock::new();
    let class = w!("MuelleClock");
    // SAFETY: Standard class registration and window creation on the UI
    // thread; `DesktopClock` destroys the window.
    unsafe {
        let instance = GetModuleHandleW(None)?;
        let cursor = LoadCursorW(None, IDC_ARROW)?;
        CLASS.get_or_init(|| {
            RegisterClassW(&WNDCLASSW {
                lpfnWndProc: Some(clock_proc),
                hInstance: instance.into(),
                hCursor: cursor,
                lpszClassName: class,
                ..Default::default()
            }) != 0
        });
        let hwnd = CreateWindowExW(
            extra | WS_EX_NOREDIRECTIONBITMAP | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE,
            class,
            w!(""),
            WS_POPUP,
            place.left,
            place.top,
            place.right - place.left,
            place.bottom - place.top,
            None,
            None,
            Some(instance.into()),
            None,
        )?;
        // As large as the displays, but not a full-screen app: this is how
        // Windows lets a window say so.
        let _ = SetPropW(
            hwnd,
            w!("NonRudeHWND"),
            Some(HANDLE(std::ptr::without_provenance_mut(1))),
        );
        Ok(hwnd)
    }
}

unsafe extern "system" fn clock_proc(hwnd: HWND, msg: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    // SAFETY: Mouse capture and default handling for our own window, on its
    // owning thread.
    unsafe {
        let touch = match msg {
            WM_MOUSEACTIVATE => return LRESULT(MA_NOACTIVATE as isize),
            WM_LBUTTONDOWN => {
                SetCapture(hwnd);
                Touch::Press
            }
            WM_MOUSEMOVE if GetCapture() == hwnd => Touch::Move,
            WM_LBUTTONUP if GetCapture() == hwnd => {
                // Before letting go, which reports a lost capture.
                signal(Touch::Release);
                let _ = ReleaseCapture();
                return LRESULT(0);
            }
            WM_CAPTURECHANGED => Touch::Cancel,
            WM_RBUTTONUP => Touch::Menu,
            _ => return DefWindowProcW(hwnd, msg, w, l),
        };
        signal(touch);
    }
    LRESULT(0)
}

/// Tells the dock, with where the pointer was at that moment.
fn signal(touch: Touch) {
    // SAFETY: Reads the point of the message being handled.
    let at = unsafe { GetMessagePos() };
    crate::app::clock_signal(touch as usize, at);
}

/// The point a [`Touch`] came with.
pub fn point(packed: LPARAM) -> POINT {
    crate::press_watch::point(packed)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hands_should_glide_only_when_someone_sees_them_and_nothing_asks_to_save() {
        let usual = Surroundings::default();
        assert_eq!(usual.pace(), Pace::Sweep);
        for calm in [
            Surroundings {
                fullscreen: true,
                ..usual
            },
            Surroundings {
                energy_saver: true,
                ..usual
            },
            Surroundings {
                animations_off: true,
                ..usual
            },
        ] {
            assert_eq!(calm.pace(), Pace::Minutes, "{calm:?}");
            let hidden = Surroundings {
                hidden: true,
                ..calm
            };
            assert_eq!(hidden.pace(), Pace::Rest, "{hidden:?}");
        }
    }

    #[test]
    fn the_clock_should_be_quiet_while_an_app_is_in_use() {
        for before in [false, true] {
            assert!(is_quiet(Front::App, true, before));
            assert!(!is_quiet(Front::Desktop, true, before));
            assert!(!is_quiet(Front::Desktop, false, before));
        }
    }

    #[test]
    fn a_menu_should_leave_the_clock_as_it_was_unless_no_app_is_open() {
        assert!(is_quiet(Front::Passing, true, true));
        assert!(!is_quiet(Front::Passing, true, false));
        // The last app closed, and the focus went to nothing in particular.
        assert!(!is_quiet(Front::Passing, false, true));
    }

    #[test]
    fn a_touch_should_read_back_from_its_message() {
        for touch in [
            Touch::Press,
            Touch::Move,
            Touch::Release,
            Touch::Cancel,
            Touch::Menu,
        ] {
            assert_eq!(Touch::from_message(touch as usize), Some(touch));
        }
        assert_eq!(Touch::from_message(99), None);
    }

    /// With colour and quiet, light and dark, in a row over everything at the
    /// left of the primary display.
    #[test]
    #[ignore = "Shows four clocks on this screen for some seconds; takes no focus"]
    fn native_clocks_in_every_version() -> Result<()> {
        use crate::appearance::Material;
        use std::time::Instant;
        use windows::Win32::{
            System::WinRT::{
                CreateDispatcherQueueController, DQTAT_COM_STA, DQTYPE_THREAD_CURRENT,
                DispatcherQueueOptions,
            },
            UI::WindowsAndMessaging::{
                DispatchMessageW, HWND_TOPMOST, MSG, PM_REMOVE, PeekMessageW, SWP_NOMOVE,
                SWP_NOSIZE, SWP_SHOWWINDOW,
            },
        };
        // SAFETY: A private dispatcher on this test thread.
        let _queue = unsafe {
            CreateDispatcherQueueController(DispatcherQueueOptions {
                dwSize: size_of::<DispatcherQueueOptions>() as u32,
                threadType: DQTYPE_THREAD_CURRENT,
                apartmentType: DQTAT_COM_STA,
            })?
        };
        let seconds = std::env::var("MUELLE_CLOCK_SECONDS")
            .ok()
            .and_then(|seconds| seconds.parse().ok())
            .unwrap_or(3);
        let gfx = Gfx::new()?;
        let mut clocks = Vec::new();
        for (index, (light, quiet)) in [(true, false), (true, true), (false, false), (false, true)]
            .into_iter()
            .enumerate()
        {
            let key = Key {
                side: 160,
                scale: 1.0,
                look: Look {
                    material: Material::Frosted,
                    light,
                    glass: true,
                    transparency: 50,
                },
            };
            let mut clock = DesktopClock::new(&gfx, key, (300 + index as i32 * 220, 300))?;
            clock.set_pace(&gfx, Pace::Sweep, f64::from(10 * 3600 + 9 * 60 + 36))?;
            clock.set_quiet(&gfx, quiet, true)?;
            for hwnd in clock.windows() {
                // SAFETY: Shows our own windows without activating them.
                unsafe {
                    SetWindowPos(
                        HWND(hwnd as *mut _),
                        Some(HWND_TOPMOST),
                        0,
                        0,
                        0,
                        0,
                        SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_SHOWWINDOW,
                    )?;
                }
            }
            clocks.push(clock);
        }
        let started = Instant::now();
        let mut msg = MSG::default();
        while started.elapsed() < Duration::from_secs(seconds) {
            // SAFETY: The usual loop for the windows of this thread.
            unsafe {
                while PeekMessageW(&mut msg, None, 0, 0, PM_REMOVE).as_bool() {
                    DispatchMessageW(&msg);
                }
            }
            std::thread::sleep(Duration::from_millis(5));
        }
        assert!(clocks.iter().all(|clock| clock.pace() == Pace::Sweep));
        Ok(())
    }
}
