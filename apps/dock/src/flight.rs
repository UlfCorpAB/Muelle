//! Genie animation: a window flies into the dock when minimized and back out
//! when restored from the dock.
//!
//! Windows cannot deform another app's window, Windows 11 ignores the shell's
//! minimize-target hint, and a minimized window can no longer be captured. So,
//! to minimize:
//!
//! 1. one live DWM thumbnail is shown exactly where the window was (nothing
//!    changes on screen);
//! 2. at the same moment a worker thread copies that rectangle from the
//!    screen: a snapshot, as macOS also uses for its genie;
//! 3. the snapshot becomes one composition surface shared by thin horizontal
//!    strips (plain composition visuals) that follow the genie curves
//!    (`muelle_core::genie`), and they start flying at once;
//! 4. the stand-in stays under them for two more frames: composition commits
//!    asynchronously while DWM drops a thumbnail on the very next frame, and
//!    removing it at once left a frame with neither, a visible flash.
//!
//! When the dock only hears of a minimize, the window has already vanished,
//! and every millisecond until the stand-in shows is a flash of what was
//! behind it. So the dock gets ready ahead of time whenever it can (an
//! [`Armed`] minimize): when the minimize button is pressed (the window goes
//! when it is released, some 100 ms later; see `press_watch`), and when it
//! minimizes a window itself. The stand-in then covers the window before it goes, looking just
//! like it, and the copy is under way. Otherwise the stand-in goes up first
//! thing, before the dock even knows where the window will land
//! (`Flight::start`, then `Flight::aim`).
//!
//! Until the strips move, the window just sits there, and that pause reads as
//! lag. It is the screen copy, 30-80 ms that GDI takes whatever the size, so
//! nothing else waits on it: no frames are counted before it, and none after,
//! and the strips leave the moment both the copy and the slot are there
//! ([`Flight::take_off_if_ready`]), not at the next frame. Waiting two frames
//! on each side used to add up to about 200 ms.
//!
//! The dock does not move the strips itself. Each strip gets two expression
//! animations (offset and scale) that read two shared values, `bend` and
//! `shift`, and those two are keyframe animations: the system compositor runs
//! the whole flight on its own thread at the display's refresh rate. Placing
//! ~300 strips from the UI thread every frame was measured at 8-10 ms a frame
//! and made the compositor skip every other refresh.
//!
//! To restore, the same strips play backwards from a quarter-size copy of that
//! snapshot (a [`Snapshot`], kept while the window is minimized), and the real
//! window is restored underneath once they reach full size. A window that was
//! not minimized with the genie has no snapshot and restores without it.
//!
//! Many DWM thumbnails instead of a snapshot were measured and rejected: DWM
//! drops frames beyond about 16 of them (plan section 8).
//!
//! On a dock at the left or right edge the genie runs the same way, in a
//! frame turned a quarter ([`Turn`]): the window flows "down" into the slot
//! in that frame, which the overlay shows turned toward the dock. The copy
//! of the window is turned to match on the capture worker. A pure rotation,
//! never a mirror, so its pixels stay as they were.
//!
//! Everything lives on a transparent overlay window that exists only while
//! the animation runs. The system's own minimize animation must already be
//! off for the window (see `App::calm_windows`): it starts before the dock
//! hears about the minimize and cannot be cancelled afterwards.

use std::{
    sync::{
        OnceLock,
        atomic::{AtomicBool, Ordering},
        mpsc::{Receiver, TryRecvError, channel},
    },
    thread,
    time::{Duration, Instant},
};

use anyhow::Result;
use muelle_core::{
    frame::DockEdge,
    genie::{Edges, Genie},
};
use muelle_shell::{icons::IconImage, screen, tracker};
use windows::{
    Foundation::TimeSpan,
    UI::Composition::{
        CompositionPropertySet, CompositionStretch, ContainerVisual, Desktop::DesktopWindowTarget,
        SpriteVisual,
    },
    Win32::{
        Foundation::{HWND, LPARAM, LRESULT, RECT, WPARAM},
        Graphics::Dwm::{
            DWM_THUMBNAIL_PROPERTIES, DWM_TNP_OPACITY, DWM_TNP_RECTDESTINATION,
            DWM_TNP_SOURCECLIENTAREAONLY, DWM_TNP_VISIBLE, DwmRegisterThumbnail,
            DwmUnregisterThumbnail, DwmUpdateThumbnailProperties,
        },
        System::{LibraryLoader::GetModuleHandleW, WinRT::Composition::ICompositorDesktopInterop},
        UI::WindowsAndMessaging::{
            CreateWindowExW, DefWindowProcW, DestroyWindow, HWND_TOPMOST, RegisterClassW,
            SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE, SWP_SHOWWINDOW, SetWindowPos, WNDCLASSW,
            WS_EX_LAYERED, WS_EX_NOACTIVATE, WS_EX_NOREDIRECTIONBITMAP, WS_EX_TOOLWINDOW,
            WS_EX_TOPMOST, WS_EX_TRANSPARENT, WS_POPUP,
        },
    },
    core::{HSTRING, Interface, h, w},
};
use windows_numerics::{Matrix3x2, Matrix4x4, Vector2};

use crate::gfx::Gfx;

/// Screen rows per strip: the edge of the funnel steps by at most a few pixels.
const STRIP_ROWS: u32 = 3;
const MAX_STRIPS: u32 = 400;
/// Samples of the bend and slide curves handed to the compositor, which
/// interpolates between them at the display's refresh rate.
const KEYFRAMES: u32 = 30;
/// Extra source rows each strip draws below itself. Strips sit at fractional
/// positions while they fly; overlapping the next one (same pixels) leaves no
/// seam between their antialiased edges.
const OVERLAP_ROWS: f32 = 1.0;
/// Frames a minimize waits to learn its dock slot before giving up.
const FRAMES_TO_AIM: u32 = 2;
/// Frames the strips and the stand-in overlap before the stand-in goes.
const HANDOVER_FRAMES: u32 = 2;
/// The dock's own thumbnail fades in over the last part of the animation.
const LANDING_START: f32 = 0.8;
/// How long the last frame of a restore stays up at least, so the real
/// window has certainly appeared underneath it.
const SETTLE: Duration = Duration::from_millis(120);
/// How long it stays up at most while the window is still coming back or
/// painting: FL Studio takes some 125 ms to restore and 210 ms more to paint
/// its 150 panels, and removing the frame at 120 ms showed them half drawn.
const SETTLE_LIMIT: Duration = Duration::from_millis(800);
/// Abandon a stalled screen copy instead of keeping its overlay and frame loop alive.
const CAPTURE_TIMEOUT: Duration = Duration::from_millis(750);
const FLIGHT_TIMEOUT: Duration = Duration::from_secs(2);
static CAPTURE_BUSY: AtomicBool = AtomicBool::new(false);

/// The display, direction and stacking chosen before an animation is visible.
pub struct Placement {
    pub screen: RECT,
    pub edge: DockEdge,
    /// App-icon animations pass behind the Dock; separate thumbnails can fly over it.
    pub behind: Option<HWND>,
}

fn show_overlay(overlay: HWND, behind: Option<HWND>) -> windows::core::Result<()> {
    // SAFETY: Our own overlay. Showing and stacking are one operation: showing
    // at the top first can expose a full-window copy over the Dock for a frame.
    unsafe {
        SetWindowPos(
            overlay,
            Some(behind.unwrap_or(HWND_TOPMOST)),
            0,
            0,
            0,
            0,
            SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_SHOWWINDOW,
        )
    }
}

struct CapturePermit;

impl CapturePermit {
    fn acquire() -> Option<Self> {
        CAPTURE_BUSY
            .compare_exchange(false, true, Ordering::AcqRel, Ordering::Acquire)
            .ok()
            .map(|_| Self)
    }
}

impl Drop for CapturePermit {
    fn drop(&mut self) {
        CAPTURE_BUSY.store(false, Ordering::Release);
    }
}

/// What a minimized window looked like, to fly it back out of the dock.
/// Half the resolution in each direction: a quarter of the memory, and the
/// softness does not show in a half-second animation. Packed, too (see
/// [`Packed`]), so that the dock can keep one for many windows.
pub struct Snapshot {
    /// Turned for the dock's edge at the time (see [`Turn`]).
    image: Packed,
    /// Where the window was, in screen coordinates.
    window: RECT,
    edge: DockEdge,
}

impl Snapshot {
    /// The memory its picture takes.
    pub fn bytes(&self) -> usize {
        self.image.bytes.len()
    }

    /// Width of the window divided by its height.
    pub fn aspect(&self) -> f32 {
        let window = self.window;
        (window.right - window.left) as f32 / (window.bottom - window.top).max(1) as f32
    }
}

/// The genie's frame on a dock at the left or right edge: the overlay
/// (`width` x `height` screen pixels) turned a quarter, so the window flows
/// toward the dock as it flows down toward a bottom dock.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Turn {
    edge: DockEdge,
    width: f32,
    height: f32,
}

impl Turn {
    fn new(edge: DockEdge, screen: RECT) -> Self {
        Self {
            edge,
            width: (screen.right - screen.left) as f32,
            height: (screen.bottom - screen.top) as f32,
        }
    }

    /// The frame's size: the overlay's, turned on the sides.
    fn size(self) -> (f32, f32) {
        if self.edge.is_vertical() {
            (self.height, self.width)
        } else {
            (self.width, self.height)
        }
    }

    /// Overlay-local edges in the frame.
    fn edges(self, local: Edges) -> Edges {
        match self.edge {
            DockEdge::Bottom => local,
            // Frame x runs down the screen, frame y toward the left edge.
            DockEdge::Left => Edges {
                left: local.top,
                right: local.bottom,
                top: self.width - local.right,
                bottom: self.width - local.left,
            },
            // Frame x runs up the screen, frame y toward the right edge.
            DockEdge::Right => Edges {
                left: self.height - local.bottom,
                right: self.height - local.top,
                top: local.left,
                bottom: local.right,
            },
        }
    }

    /// The frame shown in the overlay (row vectors, as Composition).
    fn matrix(self) -> Option<Matrix4x4> {
        let (m11, m12, m21, m22, m41, m42) = match self.edge {
            DockEdge::Bottom => return None,
            DockEdge::Left => (0.0, 1.0, -1.0, 0.0, self.width, 0.0),
            DockEdge::Right => (0.0, -1.0, 1.0, 0.0, 0.0, self.height),
        };
        Some(Matrix4x4 {
            M11: m11,
            M12: m12,
            M21: m21,
            M22: m22,
            M33: 1.0,
            M41: m41,
            M42: m42,
            M44: 1.0,
            ..Matrix4x4::default()
        })
    }

    /// Turns the overlay's root into the frame. Its size becomes the
    /// frame's, or the clip at the slot would cut the turned strips off.
    fn apply(self, root: &ContainerVisual) -> Result<()> {
        if let Some(matrix) = self.matrix() {
            let (width, height) = self.size();
            root.SetRelativeSizeAdjustment(Vector2 { X: 0.0, Y: 0.0 })?;
            root.SetSize(Vector2 {
                X: width,
                Y: height,
            })?;
            root.SetTransformMatrix(matrix)?;
        }
        Ok(())
    }

    /// A copy of the window as it reads in the frame.
    fn image(self, image: IconImage) -> IconImage {
        if !self.edge.is_vertical() {
            return image;
        }
        let (w, h) = (image.width as usize, image.height as usize);
        let mut bgra = vec![0u8; w * h * 4];
        // In the frame the image is `h` wide and `w` tall.
        for fy in 0..w {
            for fx in 0..h {
                let (x, y) = match self.edge {
                    DockEdge::Left => (w - 1 - fy, fx),
                    _ => (fy, h - 1 - fx),
                };
                let from = (y * w + x) * 4;
                let to = (fy * h + fx) * 4;
                bgra[to..to + 4].copy_from_slice(&image.bgra[from..from + 4]);
            }
        }
        IconImage {
            width: image.height,
            height: image.width,
            bgra,
        }
    }
}

struct Piece {
    visual: SpriteVisual,
    /// First source row and row count, in snapshot pixels.
    top: f32,
    rows: f32,
}

struct Captured {
    image: IconImage,
    restore: Packed,
}

/// A picture packed by runs: a stretch of up to 128 identical pixels, as a
/// window's flat backgrounds and empty space are, takes 5 bytes, and anything
/// else one byte more per 128 pixels than unpacked. A window's picture
/// typically shrinks several times over, and unpacks in a few milliseconds.
struct Packed {
    width: u32,
    height: u32,
    /// Each part starts with a byte: with the top bit set, the one pixel that
    /// follows repeats (the low bits + 1) times; without it, (the byte + 1)
    /// different pixels follow.
    bytes: Vec<u8>,
}

impl Packed {
    const SPAN: usize = 128;

    fn new(image: &IconImage) -> Self {
        let (pixels, _) = image.bgra.as_chunks::<4>();
        let mut bytes = Vec::with_capacity(image.bgra.len() / 8);
        let different = |bytes: &mut Vec<u8>, pixels: &[[u8; 4]]| {
            for part in pixels.chunks(Self::SPAN) {
                bytes.push((part.len() - 1) as u8);
                bytes.extend(part.iter().flatten());
            }
        };
        let (mut at, mut pending) = (0, 0);
        while at < pixels.len() {
            let run = pixels[at..]
                .iter()
                .take(Self::SPAN)
                .take_while(|&&pixel| pixel == pixels[at])
                .count();
            if run >= 2 {
                different(&mut bytes, &pixels[pending..at]);
                bytes.push(0x80 | (run - 1) as u8);
                bytes.extend(pixels[at]);
                at += run;
                pending = at;
            } else {
                at += 1;
            }
        }
        different(&mut bytes, &pixels[pending..]);
        bytes.shrink_to_fit();
        Self {
            width: image.width,
            height: image.height,
            bytes,
        }
    }

    fn unpack(&self) -> IconImage {
        let size = self.width as usize * self.height as usize * 4;
        let mut bgra = Vec::with_capacity(size);
        let mut rest = self.bytes.as_slice();
        while let Some((&control, after)) = rest.split_first() {
            let count = usize::from(control & 0x7F) + 1;
            let length = if control & 0x80 == 0 { count * 4 } else { 4 };
            let Some((pixels, after)) = after.split_at_checked(length) else {
                break;
            };
            if control & 0x80 == 0 {
                bgra.extend_from_slice(pixels);
            } else {
                for _ in 0..count {
                    bgra.extend_from_slice(pixels);
                }
            }
            rest = after;
        }
        bgra.resize(size, 0);
        IconImage {
            width: self.width,
            height: self.height,
            bgra,
        }
    }
}

enum Phase {
    /// The stand-in thumbnail is on screen while a worker copies the screen.
    Standing {
        thumbnail: isize,
        frames: u32,
        shot: Receiver<Option<Captured>>,
        started: Instant,
    },
    Flying {
        start: Instant,
        /// Kept alive: the strips' animations read it.
        _drive: CompositionPropertySet,
        /// The stand-in of a minimize and the frames it has overlapped the
        /// strips, until they are certainly on screen.
        stand_in: Option<(isize, u32)>,
    },
    /// A restore has reached full size and waits for the real window.
    Settling {
        /// Until then, whatever the window does.
        until: Instant,
        /// Until then, while the window is still restoring or painting.
        limit: Instant,
    },
}

pub struct Flight {
    /// The window being minimized or restored.
    pub hwnd: isize,
    created_at: Instant,
    /// How long the flight lasts (Settings → Genie speed).
    seconds: f32,
    foreground: isize,
    overlay: HWND,
    /// The window under the overlay that holds a minimize's stand-in.
    stand: Option<HWND>,
    /// Kept alive: it owns the overlay's visual tree.
    _target: DesktopWindowTarget,
    root: ContainerVisual,
    /// The monitor the overlay covers.
    screen: RECT,
    /// The frame the genie runs in, and the window's screen rectangle.
    turn: Turn,
    source: RECT,
    genie: Genie,
    /// The dock slot is known (a minimize learns it a little after it starts).
    aimed: bool,
    phase: Phase,
    /// Out of the dock instead of into it.
    restoring: bool,
    /// The real window still has to be restored (restore flights only).
    restore_pending: bool,
    /// Reduced restore pixels prepared on the capture worker.
    captured: Option<(Packed, RECT)>,
}

unsafe extern "system" fn overlay_proc(hwnd: HWND, msg: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    // SAFETY: Standard forwarding; the overlay handles no messages itself.
    unsafe { DefWindowProcW(hwnd, msg, w, l) }
}

fn intersect(a: RECT, b: RECT) -> RECT {
    RECT {
        left: a.left.max(b.left),
        top: a.top.max(b.top),
        right: a.right.min(b.right),
        bottom: a.bottom.min(b.bottom),
    }
}

fn is_empty(rect: RECT) -> bool {
    rect.right <= rect.left || rect.bottom <= rect.top
}

/// Averages each 2×2 block of pixels into one.
fn halved(image: &IconImage) -> IconImage {
    let (width, height) = ((image.width / 2).max(1), (image.height / 2).max(1));
    let stride = image.width as usize * 4;
    let mut bgra = Vec::with_capacity((width * height * 4) as usize);
    for y in 0..height as usize {
        // The last row or column of a one-pixel-wide image pairs with itself.
        let upper = (y * 2).min(image.height as usize - 1) * stride;
        let lower = (y * 2 + 1).min(image.height as usize - 1) * stride;
        for x in 0..width as usize {
            let left = (x * 2).min(image.width as usize - 1) * 4;
            let right = (x * 2 + 1).min(image.width as usize - 1) * 4;
            for channel in 0..4 {
                let sum = u16::from(image.bgra[upper + left + channel])
                    + u16::from(image.bgra[upper + right + channel])
                    + u16::from(image.bgra[lower + left + channel])
                    + u16::from(image.bgra[lower + right + channel]);
                bgra.push((sum / 4) as u8);
            }
        }
    }
    IconImage {
        width,
        height,
        bgra,
    }
}

/// A transparent, click-through window that covers `screen` during a flight.
fn create_window(screen: RECT) -> Option<HWND> {
    static CLASS: OnceLock<bool> = OnceLock::new();
    let class = w!("MuelleFlight");
    // SAFETY: Standard class registration and window creation on the UI
    // thread; the window is destroyed here on failure, or by `Flight::drop`.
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

/// The window the strips are drawn on, with the root of its visual tree.
fn create_overlay(gfx: &Gfx, screen: RECT) -> Option<(HWND, DesktopWindowTarget, ContainerVisual)> {
    let overlay = create_window(screen)?;
    // SAFETY: `overlay` is the live window created above; it is destroyed
    // here on failure, or by `Flight::drop`.
    unsafe {
        let tree = || -> Result<(DesktopWindowTarget, ContainerVisual)> {
            let target = gfx
                .compositor
                .cast::<ICompositorDesktopInterop>()?
                .CreateDesktopWindowTarget(overlay, true)?;
            let root = gfx.compositor.CreateContainerVisual()?;
            root.SetRelativeSizeAdjustment(Vector2 { X: 1.0, Y: 1.0 })?;
            target.SetRoot(&root)?;
            Ok((target, root))
        };
        match tree() {
            Ok((target, root)) => Some((overlay, target, root)),
            Err(_) => {
                let _ = DestroyWindow(overlay);
                None
            }
        }
    }
}

/// Cuts `image` into the strips of a window `window_height` screen pixels tall.
fn cut(
    gfx: &Gfx,
    root: &ContainerVisual,
    image: &IconImage,
    window_height: u32,
) -> Result<Vec<Piece>> {
    let surface = gfx.image_surface(image)?;
    let count = (window_height / STRIP_ROWS).clamp(1, MAX_STRIPS);
    // A full-size image is cut on whole rows, so the first frame matches the
    // screen exactly; a reduced one on fractions, so every strip is stretched
    // by the same amount.
    let exact = image.height == window_height;
    let row = |index: u32| {
        let row = index as f32 * image.height as f32 / count as f32;
        if exact { row.floor() } else { row }
    };
    let compositor = &gfx.compositor;
    let children = root.Children()?;
    (0..count)
        .map(|index| {
            let (top, rows) = (row(index), row(index + 1) - row(index));
            let brush = compositor.CreateSurfaceBrushWithSurface(&surface)?;
            brush.SetStretch(CompositionStretch::None)?;
            brush.SetHorizontalAlignmentRatio(0.0)?;
            brush.SetVerticalAlignmentRatio(0.0)?;
            // Bring this strip's first row to the top of the visual.
            brush.SetTransformMatrix(Matrix3x2::translation(0.0, -top))?;
            // The visual has the strip's natural size; its animated scale
            // squeezes it into place.
            let visual = compositor.CreateSpriteVisual()?;
            visual.SetSize(Vector2 {
                X: image.width as f32,
                Y: rows + OVERLAP_ROWS,
            })?;
            visual.SetBrush(&brush)?;
            children.InsertAtTop(&visual)?;
            Ok(Piece { visual, top, rows })
        })
        .collect()
}

/// Hands the flight to the compositor: every strip follows `genie` for the
/// flight's duration, into the slot or (`reverse`) out of it.
///
/// The expressions are `Genie::frame` written for the compositor: a strip's
/// top is its resting row plus `shift`, its bottom stops at the slot, and its
/// sides follow the cosine funnel scaled by `bend`.
/// Ties every strip to two shared values, `bend` and `shift`, set to the
/// first frame of the flight (the window, or the slot when `reverse`); the
/// strips stay still until [`launch`] animates those values.
fn bind(
    gfx: &Gfx,
    genie: &Genie,
    pieces: &[Piece],
    image: (f32, f32),
    reverse: bool,
) -> Result<CompositionPropertySet> {
    let compositor = &gfx.compositor;
    let (window, slot) = (genie.window, genie.slot);
    let travel = (slot.bottom - window.top).max(0.0);
    let at = |progress: f32| if reverse { 1.0 - progress } else { progress };

    let drive = compositor.CreatePropertySet()?;
    drive.InsertScalar(h!("bend"), Genie::bend(at(0.0)))?;
    drive.InsertScalar(h!("shift"), Genie::slide(at(0.0)) * travel)?;

    // How far along the funnel the middle of the strip is, eased by a cosine.
    let curve = format!(
        "((1 - Cos(3.14159265 * Clamp(((y0 + Min(y1, {bottom:.3} - d.shift)) * 0.5 + d.shift - ({top:.3})) / {span:.3}, 0, 1))) * 0.5 * d.bend)",
        bottom = slot.bottom,
        top = window.top,
        span = (slot.top - window.top).max(1.0),
    );
    let offset = format!(
        "Vector3(({left:.3}) + ({shrink:.3}) * {curve}, y0 + d.shift, 0)",
        left = window.left,
        shrink = slot.left - window.left,
    );
    let scale = format!(
        "Vector3((({width:.3}) + ({narrow:.3}) * {curve}) / {source:.3}, Max(Min(y1, {bottom:.3} - d.shift) - y0, 0) / rows, 1)",
        width = window.right - window.left,
        narrow = (slot.right - slot.left) - (window.right - window.left),
        source = image.0,
        bottom = slot.bottom,
    );
    let offset = compositor.CreateExpressionAnimationWithExpression(&HSTRING::from(offset))?;
    let scale = compositor.CreateExpressionAnimationWithExpression(&HSTRING::from(scale))?;
    offset.SetReferenceParameter(h!("d"), &drive)?;
    scale.SetReferenceParameter(h!("d"), &drive)?;

    // Screen rows per source row.
    let stretch = (window.bottom - window.top) / image.1;
    for piece in pieces {
        let y0 = window.top + piece.top * stretch;
        let y1 = y0 + piece.rows * stretch;
        // Each start takes a copy of the animation with these values.
        offset.SetScalarParameter(h!("y0"), y0)?;
        offset.SetScalarParameter(h!("y1"), y1)?;
        scale.SetScalarParameter(h!("y0"), y0)?;
        scale.SetScalarParameter(h!("y1"), y1)?;
        scale.SetScalarParameter(h!("rows"), piece.rows)?;
        piece.visual.StartAnimation(h!("Offset"), &offset)?;
        piece.visual.StartAnimation(h!("Scale"), &scale)?;
    }
    Ok(drive)
}

/// Starts the flight bound by [`bind`]: the compositor animates `bend` and
/// `shift` for `seconds` at the display's refresh rate.
fn launch(
    gfx: &Gfx,
    genie: &Genie,
    drive: &CompositionPropertySet,
    reverse: bool,
    seconds: f32,
) -> Result<()> {
    let compositor = &gfx.compositor;
    let travel = (genie.slot.bottom - genie.window.top).max(0.0);
    let at = |progress: f32| if reverse { 1.0 - progress } else { progress };
    let linear = compositor.CreateLinearEasingFunction()?;
    let duration = TimeSpan {
        Duration: (seconds * 1e7) as i64,
    };
    let animate = |name: &HSTRING, curve: fn(f32) -> f32, amount: f32| -> Result<()> {
        let animation = compositor.CreateScalarKeyFrameAnimation()?;
        animation.SetDuration(duration)?;
        for step in 0..=KEYFRAMES {
            let progress = step as f32 / KEYFRAMES as f32;
            animation.InsertKeyFrameWithEasingFunction(
                progress,
                curve(at(progress)) * amount,
                &linear,
            )?;
        }
        drive.StartAnimation(name, &animation)?;
        Ok(())
    };
    animate(h!("bend"), Genie::bend, 1.0)?;
    animate(h!("shift"), Genie::slide, travel)?;
    Ok(())
}

/// Nothing is drawn below the slot: strips vanish as they enter it.
fn clip_at_slot(gfx: &Gfx, root: &ContainerVisual, genie: &Genie, turn: Turn) -> Result<()> {
    let below = turn.size().1 - genie.slot.bottom;
    let clip = gfx
        .compositor
        .CreateInsetClipWithInsets(0.0, 0.0, 0.0, below.max(0.0))?;
    root.SetClip(&clip)?;
    Ok(())
}

fn local(rect: RECT, screen: RECT) -> Edges {
    Edges {
        left: (rect.left - screen.left) as f32,
        top: (rect.top - screen.top) as f32,
        right: (rect.right - screen.left) as f32,
        bottom: (rect.bottom - screen.top) as f32,
    }
}

/// A window about to be minimized, and where it is.
pub struct Minimizing {
    pub hwnd: isize,
    /// The part that shows on screen (`tracker::rect_on_screen`): what the
    /// genie copies and flies, so nothing around the window comes along, and
    /// exactly where its live thumbnail lands.
    pub frame: RECT,
    /// The monitor the overlay covers.
    pub screen: RECT,
    pub edge: DockEdge,
    /// The stand-in goes right under this window (the dock), above every
    /// ordinary window: the window activated when this one goes cannot
    /// cover it.
    pub below: HWND,
}

/// A minimize made ready: the stand-in (a live DWM thumbnail exactly where
/// the window is, which looks just like it) is on screen and the copy of the
/// screen is under way.
///
/// The dock arms one ahead of time when the minimize button is pressed (the
/// window goes when it is released) or when it minimizes a window itself.
/// When the window then vanishes, the stand-in is already in its place, so
/// what was behind it never shows, and the copy is usually ready, so the
/// strips leave at once. Dropping it takes everything down again.
pub struct Armed {
    pub hwnd: isize,
    parts: Option<Parts>,
}

struct Parts {
    overlay: HWND,
    stand: HWND,
    target: DesktopWindowTarget,
    root: ContainerVisual,
    screen: RECT,
    turn: Turn,
    visible: RECT,
    thumbnail: isize,
    shot: Receiver<Option<Captured>>,
}

impl Armed {
    /// Puts up the stand-in of `minimizing` and starts copying the screen.
    pub fn new(gfx: &Gfx, minimizing: Minimizing) -> Option<Self> {
        let Minimizing {
            hwnd,
            frame,
            screen,
            edge,
            below,
        } = minimizing;
        let turn = Turn::new(edge, screen);
        // A timed-out GDI call cannot be cancelled safely. Keep at most one
        // outstanding copy, including a worker whose overlay was abandoned.
        let capture_permit = CapturePermit::acquire()?;
        // Only what is on screen can be copied from it.
        let visible = intersect(frame, screen);
        if is_empty(visible) {
            return None;
        }
        // The stand-in has a window of its own, under the strips: DWM draws a
        // thumbnail over everything else in its window, and there it would
        // hide the first frames of the flight.
        let stand = create_window(screen)?;
        let Some((overlay, target, root)) = create_overlay(gfx, screen) else {
            // SAFETY: Our own window, destroyed once.
            unsafe {
                let _ = DestroyWindow(stand);
            }
            return None;
        };
        if turn.apply(&root).is_err() {
            // SAFETY: Our own windows, destroyed once.
            unsafe {
                let _ = DestroyWindow(stand);
                let _ = DestroyWindow(overlay);
            }
            return None;
        }
        // SAFETY: Both are the live windows created above; they are destroyed
        // here on failure, or when the flight or this `Armed` goes.
        let thumbnail = unsafe {
            let Ok(thumbnail) = DwmRegisterThumbnail(stand, HWND(hwnd as *mut _)) else {
                let _ = DestroyWindow(stand);
                let _ = DestroyWindow(overlay);
                return None;
            };
            // The stand-in, exactly over the window: DWM's thumbnail is the
            // window without its invisible borders, pixel for pixel.
            let properties = DWM_THUMBNAIL_PROPERTIES {
                dwFlags: DWM_TNP_RECTDESTINATION
                    | DWM_TNP_VISIBLE
                    | DWM_TNP_OPACITY
                    | DWM_TNP_SOURCECLIENTAREAONLY,
                rcDestination: RECT {
                    left: frame.left - screen.left,
                    top: frame.top - screen.top,
                    right: frame.right - screen.left,
                    bottom: frame.bottom - screen.top,
                },
                opacity: 255,
                fVisible: true.into(),
                fSourceClientAreaOnly: false.into(),
                ..Default::default()
            };
            let _ = DwmUpdateThumbnailProperties(thumbnail, &properties);
            let _ = SetWindowPos(
                stand,
                Some(below),
                0,
                0,
                0,
                0,
                SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_SHOWWINDOW,
            );
            thumbnail
        };
        // Copying the screen takes 30-80 ms however small the rectangle, so it
        // runs on a worker from the first moment instead of holding the dock.
        // GDI reads what DWM composes next: the window, or its stand-in.
        let (sender, shot) = channel();
        let capture = thread::Builder::new()
            .name("muelle-capture".into())
            .spawn(move || {
                let _permit = capture_permit;
                let shot = screen::capture(visible).map(|image| {
                    let image = turn.image(image);
                    Captured {
                        restore: Packed::new(&halved(&image)),
                        image,
                    }
                });
                let _ = sender.send(shot);
            });
        let armed = Self {
            hwnd,
            parts: Some(Parts {
                overlay,
                stand,
                target,
                root,
                screen,
                turn,
                visible,
                thumbnail,
                shot,
            }),
        };
        // Dropping `armed` takes the windows down again.
        capture.is_ok().then_some(armed)
    }
}

impl Drop for Armed {
    fn drop(&mut self) {
        if let Some(parts) = self.parts.take() {
            // SAFETY: Created in `new` and not handed to a flight: released once.
            unsafe {
                let _ = DwmUnregisterThumbnail(parts.thumbnail);
                let _ = DestroyWindow(parts.stand);
                let _ = DestroyWindow(parts.overlay);
            }
        }
    }
}

impl Flight {
    /// Puts up the stand-in of a window that is being minimized, where it was
    /// (see [`Armed::new`]). The flight takes off once [`Flight::aim`] gives
    /// it its slot and the copy of the screen is ready.
    pub fn start(gfx: &Gfx, minimizing: Minimizing, seconds: f32) -> Option<Self> {
        Self::launch(Armed::new(gfx, minimizing)?, seconds)
    }

    /// Turns a stand-in put up ahead of time into the flight of the window,
    /// which has now started minimizing.
    pub fn launch(mut armed: Armed, seconds: f32) -> Option<Self> {
        let parts = armed.parts.take()?;
        let Parts {
            overlay,
            stand,
            target,
            root,
            screen,
            turn,
            visible,
            thumbnail,
            shot,
        } = parts;
        // The overlay is still empty: showing it changes nothing on screen.
        let _ = show_overlay(overlay, None);
        let window = turn.edges(local(visible, screen));
        Some(Self {
            hwnd: armed.hwnd,
            created_at: Instant::now(),
            seconds,
            foreground: tracker::foreground_window(),
            overlay,
            stand: Some(stand),
            _target: target,
            root,
            screen,
            turn,
            source: visible,
            // Until `aim`, the slot is the window itself.
            genie: Genie {
                window,
                slot: window,
            },
            aimed: false,
            phase: Phase::Standing {
                thumbnail,
                frames: 0,
                shot,
                started: Instant::now(),
            },
            restoring: false,
            restore_pending: false,
            captured: None,
        })
    }

    /// Flies a minimized window out of its dock slot (`slot`, a screen
    /// rectangle) back to where `snapshot` was taken. The caller restores the
    /// real window when [`Flight::take_restore`] says so.
    pub fn restore(
        gfx: &Gfx,
        hwnd: isize,
        snapshot: &Snapshot,
        slot: RECT,
        placement: Placement,
        seconds: f32,
    ) -> Option<Self> {
        let Placement {
            screen,
            edge,
            behind,
        } = placement;
        // A copy turned for another edge (the dock moved meanwhile) would
        // fly sideways: the window just comes back.
        let source = intersect(snapshot.window, screen);
        if is_empty(source) || snapshot.edge != edge {
            return None;
        }
        let turn = Turn::new(edge, screen);
        let (overlay, target, root) = create_overlay(gfx, screen)?;
        let genie = Genie {
            window: turn.edges(local(source, screen)),
            slot: turn.edges(local(slot, screen)),
        };
        let height = (genie.window.bottom - genie.window.top) as u32;
        let image = &snapshot.image.unpack();
        let size = (image.width as f32, image.height as f32);
        let drive = turn
            .apply(&root)
            .and_then(|()| clip_at_slot(gfx, &root, &genie, turn))
            .and_then(|()| cut(gfx, &root, image, height))
            .and_then(|pieces| bind(gfx, &genie, &pieces, size, true))
            .and_then(|drive| launch(gfx, &genie, &drive, true, seconds).map(|()| drive));
        let Ok(drive) = drive else {
            // SAFETY: Our own window, destroyed once.
            unsafe {
                let _ = DestroyWindow(overlay);
            }
            return None;
        };
        let flight = Self {
            hwnd,
            created_at: Instant::now(),
            seconds,
            foreground: tracker::foreground_window(),
            overlay,
            stand: None,
            _target: target,
            root,
            screen,
            turn,
            source,
            genie,
            aimed: true,
            phase: Phase::Flying {
                start: Instant::now(),
                _drive: drive,
                stand_in: None,
            },
            restoring: true,
            restore_pending: true,
            captured: None,
        };
        show_overlay(flight.overlay, behind).ok()?;
        Some(flight)
    }

    /// Advances the animation; returns `false` once it has finished (or cannot go on).
    pub fn step(&mut self, gfx: &Gfx, now: Instant) -> bool {
        let elapsed = now.saturating_duration_since(self.created_at);
        if elapsed >= FLIGHT_TIMEOUT
            || (matches!(self.phase, Phase::Standing { .. }) && elapsed >= CAPTURE_TIMEOUT)
        {
            self.restore_pending = false;
            return false;
        }
        match &mut self.phase {
            Phase::Standing {
                frames, started, ..
            } => {
                if now.saturating_duration_since(*started) >= CAPTURE_TIMEOUT {
                    return false;
                }
                *frames += 1;
                // No slot to fly to: the window just stays minimized.
                if !self.aimed {
                    return *frames <= FRAMES_TO_AIM;
                }
                self.take_off_if_ready(gfx)
            }
            // The compositor is flying the strips; only the end is ours.
            Phase::Flying {
                start, stand_in, ..
            } => {
                if let Some((thumbnail, frames)) = stand_in {
                    *frames += 1;
                    if *frames > HANDOVER_FRAMES {
                        // The strips are on screen by now: the stand-in can go.
                        // SAFETY: `thumbnail` came from DwmRegisterThumbnail and is released once.
                        unsafe {
                            let _ = DwmUnregisterThumbnail(*thumbnail);
                        }
                        *stand_in = None;
                    }
                }
                let t = now.saturating_duration_since(*start).as_secs_f32() / self.seconds;
                if t < 1.0 {
                    return true;
                }
                if !self.restoring {
                    return false;
                }
                self.phase = Phase::Settling {
                    until: now + SETTLE,
                    limit: now + SETTLE_LIMIT,
                };
                true
            }
            // The window is restored as this phase begins (`take_restore`),
            // and the last frame stays over it until it has painted.
            Phase::Settling { until, limit } => {
                now < *until || (now < *limit && tracker::still_painting(self.hwnd))
            }
        }
    }

    /// Gives a minimize its dock slot (a screen rectangle).
    pub fn aim(&mut self, gfx: &Gfx, slot: RECT) {
        self.genie.slot = self.turn.edges(local(slot, self.screen));
        self.aimed = true;
        // Without the clip the flight still works; strips would only show a
        // little below the slot.
        let _ = clip_at_slot(gfx, &self.root, &self.genie, self.turn);
    }

    /// Starts the strips as soon as the flight has its slot and the copy of
    /// the screen has arrived, without waiting for the next frame. `false`
    /// if the flight cannot go on.
    pub fn take_off_if_ready(&mut self, gfx: &Gfx) -> bool {
        let Phase::Standing {
            thumbnail, shot, ..
        } = &self.phase
        else {
            return true;
        };
        if !self.aimed {
            return true;
        }
        let image = match shot.try_recv() {
            Ok(Some(image)) => image,
            Err(TryRecvError::Empty) => return true,
            Ok(None) | Err(TryRecvError::Disconnected) => return false,
        };
        let thumbnail = *thumbnail;
        let Ok(drive) = self.take_off(gfx, image) else {
            return false;
        };
        // The clock starts now, so copying the screen does not eat the
        // animation.
        self.phase = Phase::Flying {
            start: Instant::now(),
            _drive: drive,
            stand_in: Some((thumbnail, 0)),
        };
        true
    }

    /// Puts the flight right under `dock` in the z-order, so a window flying
    /// into (or out of) an app icon passes behind the dock's glass instead
    /// of over it. The stand-in window stays just under the strips.
    pub fn tuck_under(&self, dock: HWND) {
        let flags = SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE;
        // SAFETY: Reorders our own live windows; nothing else changes.
        unsafe {
            let _ = SetWindowPos(self.overlay, Some(dock), 0, 0, 0, 0, flags);
            if let Some(stand) = self.stand {
                let _ = SetWindowPos(stand, Some(self.overlay), 0, 0, 0, 0, flags);
            }
        }
    }

    #[must_use]
    pub fn needs_aim(&self) -> bool {
        !self.aimed
    }

    /// A delayed restore belongs to the original activation request. Once
    /// another app wins the foreground, the overlay and request are stale.
    pub fn is_current(&self, foreground: isize) -> bool {
        activation_is_current(self.restoring, self.foreground, self.hwnd, foreground)
    }

    /// Width of the flying window divided by its height, on screen.
    #[must_use]
    pub fn aspect(&self) -> f32 {
        let window = self.source;
        (window.right - window.left) as f32 / (window.bottom - window.top).max(1) as f32
    }

    /// `true`, once, when the real window has to be restored: the restore
    /// animation has reached full size, or has ended early.
    pub fn take_restore(&mut self, finished: bool) -> bool {
        let due = finished || matches!(self.phase, Phase::Settling { .. });
        due && std::mem::take(&mut self.restore_pending)
    }

    /// The snapshot of a window that has just been minimized, to restore it
    /// with the genie later.
    pub fn take_snapshot_for_restore(&mut self) -> Option<Snapshot> {
        let edge = self.turn.edge;
        self.captured.take().map(|(image, window)| Snapshot {
            image,
            window,
            edge,
        })
    }

    /// Opacity (0..=255) of the dock's own thumbnail for this window: it
    /// fades in as the genie lands, and out as it takes off.
    pub fn landing_opacity(&self, now: Instant) -> u8 {
        let Phase::Flying { start, .. } = &self.phase else {
            return 0;
        };
        let elapsed = now.saturating_duration_since(*start).as_secs_f32() / self.seconds;
        let t = if self.restoring {
            1.0 - elapsed
        } else {
            elapsed
        };
        (((t - LANDING_START) / (1.0 - LANDING_START)).clamp(0.0, 1.0) * 255.0) as u8
    }

    /// Cuts the copy of the window (`image`) into strips, ties them to the
    /// genie and starts it.
    fn take_off(&mut self, gfx: &Gfx, captured: Captured) -> Result<CompositionPropertySet> {
        let Captured { image, restore } = captured;
        let window = self.source;
        let pieces = cut(gfx, &self.root, &image, image.height)?;
        let size = (image.width as f32, image.height as f32);
        let drive = bind(gfx, &self.genie, &pieces, size, false)?;
        launch(gfx, &self.genie, &drive, false, self.seconds)?;
        self.captured = Some((restore, window));
        Ok(drive)
    }
}

fn activation_is_current(
    restoring: bool,
    requested_from: isize,
    target: isize,
    foreground: isize,
) -> bool {
    // Minimization normally hands focus to the next app. Only a delayed
    // restoration could steal focus back and must be cancelled on that switch.
    !restoring || foreground == 0 || foreground == requested_from || foreground == target
}

impl Drop for Flight {
    fn drop(&mut self) {
        // SAFETY: The handles were created in `start` or `restore` and are
        // released once.
        unsafe {
            if let Phase::Standing { thumbnail, .. }
            | Phase::Flying {
                stand_in: Some((thumbnail, _)),
                ..
            } = &self.phase
            {
                let thumbnail = *thumbnail;
                let _ = DwmUnregisterThumbnail(thumbnail);
            }
            if let Some(stand) = self.stand {
                let _ = DestroyWindow(stand);
            }
            let _ = DestroyWindow(self.overlay);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_packed_picture_unpacks_to_the_same_pixels() {
        let pixel = |value: u32| value.to_le_bytes();
        let mut seed = 7u32;
        let mut noise = move || {
            seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            seed >> 8
        };
        // Runs of every length around the 128-pixel limit, between noise.
        let mut mixed = Vec::new();
        for run in [1, 2, 3, 127, 128, 129, 255, 256, 300] {
            mixed.extend((0..run).map(|_| pixel(0xFF20_2020)));
            mixed.extend((0..run % 7 + 1).map(|_| pixel(noise())));
        }
        let pictures: Vec<Vec<[u8; 4]>> = vec![
            vec![pixel(0xFF11_2233); 37 * 5],
            (0..37 * 5).map(|_| pixel(noise())).collect(),
            (0..400).map(|index| pixel(index / 2)).collect(),
            mixed,
            vec![pixel(1)],
        ];
        for pixels in pictures {
            let image = IconImage {
                width: pixels.len() as u32,
                height: 1,
                bgra: pixels.iter().flatten().copied().collect(),
            };
            let packed = Packed::new(&image);
            assert!(packed.bytes.len() <= image.bgra.len() + image.bgra.len() / 512 + 1);
            assert_eq!(packed.unpack().bgra, image.bgra);
        }
        // A flat picture packs to almost nothing.
        let flat = IconImage {
            width: 1280,
            height: 700,
            bgra: vec![40; 1280 * 700 * 4],
        };
        assert!(Packed::new(&flat).bytes.len() < 40_000);
    }

    fn edges(left: f32, top: f32, right: f32, bottom: f32) -> Edges {
        Edges {
            left,
            top,
            right,
            bottom,
        }
    }

    /// The frame shown through `matrix` puts every point back where it was
    /// on screen, and the slot (at the dock) is "below" the window in it.
    #[test]
    fn a_turned_frame_maps_back_to_the_screen_and_flows_toward_the_dock() {
        let screen = RECT {
            left: 0,
            top: 0,
            right: 1920,
            bottom: 1080,
        };
        let window = edges(600.0, 200.0, 1400.0, 800.0);
        for (edge, slot) in [
            (DockEdge::Left, edges(20.0, 500.0, 70.0, 550.0)),
            (DockEdge::Right, edges(1850.0, 500.0, 1900.0, 550.0)),
        ] {
            let turn = Turn::new(edge, screen);
            let m = turn.matrix().unwrap_or_default();
            let show =
                |x: f32, y: f32| (x * m.M11 + y * m.M21 + m.M41, x * m.M12 + y * m.M22 + m.M42);
            let frame = turn.edges(window);
            // Two opposite corners land on two opposite corners of the window.
            let corners = [show(frame.left, frame.top), show(frame.right, frame.bottom)];
            for (x, y) in corners {
                assert!(x == window.left || x == window.right, "{edge:?} {x}");
                assert!(y == window.top || y == window.bottom, "{edge:?} {y}");
            }
            let slot = turn.edges(slot);
            assert!(
                slot.top > frame.bottom,
                "{edge:?}: the slot is beyond the window"
            );
            let (width, height) = turn.size();
            assert!(frame.right <= width && slot.bottom <= height);
        }
    }

    #[test]
    fn a_turned_copy_keeps_every_pixel_once() {
        // 3x2 image, each pixel's blue channel its index.
        let image = IconImage {
            width: 3,
            height: 2,
            bgra: (0..6u8).flat_map(|i| [i, 0, 0, 255]).collect(),
        };
        let screen = RECT {
            left: 0,
            top: 0,
            right: 1920,
            bottom: 1080,
        };
        for edge in [DockEdge::Left, DockEdge::Right] {
            let turned = Turn::new(edge, screen).image(image.clone());
            assert_eq!((turned.width, turned.height), (2, 3));
            let mut seen: Vec<u8> = turned.bgra.chunks(4).map(|px| px[0]).collect();
            seen.sort_unstable();
            assert_eq!(seen, vec![0, 1, 2, 3, 4, 5]);
        }
        let same = Turn::new(DockEdge::Bottom, screen).image(image.clone());
        assert_eq!(same, image);
    }

    #[test]
    fn minimizing_keeps_its_capture_when_focus_passes_to_the_next_window() {
        assert!(activation_is_current(false, 10, 10, 20));
    }

    #[test]
    fn restoring_cannot_take_focus_back_after_the_user_switches_apps() {
        assert!(!activation_is_current(true, 10, 30, 20));
        assert!(activation_is_current(true, 10, 30, 10));
        assert!(activation_is_current(true, 10, 30, 30));
        assert!(activation_is_current(true, 10, 30, 0));
    }

    #[test]
    fn restore_pixels_average_each_block_and_keep_alpha() {
        let image = IconImage {
            width: 2,
            height: 2,
            bgra: vec![
                0, 10, 20, 255, 20, 30, 40, 255, 40, 50, 60, 255, 60, 70, 80, 255,
            ],
        };
        let reduced = halved(&image);
        assert_eq!((reduced.width, reduced.height), (1, 1));
        assert_eq!(reduced.bgra, [30, 40, 50, 255]);
    }

    #[test]
    fn restore_pixels_accept_a_single_pixel_window() {
        let image = IconImage {
            width: 1,
            height: 1,
            bgra: vec![1, 2, 3, 255],
        };
        assert_eq!(halved(&image), image);
    }

    #[test]
    fn stalled_capture_keeps_its_slot_until_the_worker_finishes() {
        let first = CapturePermit::acquire();
        assert!(first.is_some());
        assert!(CapturePermit::acquire().is_none());
        drop(first);
        assert!(CapturePermit::acquire().is_some());
    }
}

#[cfg(test)]
mod native_tests {
    use super::*;
    use windows::Win32::{
        System::WinRT::{
            CreateDispatcherQueueController, DQTAT_COM_STA, DQTYPE_THREAD_CURRENT,
            DispatcherQueueOptions,
        },
        UI::WindowsAndMessaging::{
            GW_HWNDPREV, GetForegroundWindow, GetWindow, IsWindow, IsWindowVisible,
            SW_SHOWNOACTIVATE, ShowWindow, WS_OVERLAPPEDWINDOW,
        },
    };

    struct Source(HWND);
    impl Drop for Source {
        fn drop(&mut self) {
            // SAFETY: This test owns the HWND.
            unsafe {
                let _ = DestroyWindow(self.0);
            }
        }
    }

    #[test]
    #[ignore = "Offscreen test-owned stacking only; no live app, capture or focus changes"]
    fn native_first_presentation_stacks_the_flight_below_the_dock() -> Result<()> {
        let create = || -> windows::core::Result<Source> {
            // SAFETY: Small offscreen windows; nothing is activated.
            unsafe {
                CreateWindowExW(
                    WS_EX_TOPMOST | WS_EX_NOACTIVATE | WS_EX_TOOLWINDOW,
                    w!("STATIC"),
                    w!("Muelle flight stacking regression"),
                    WS_POPUP,
                    -32000,
                    -32000,
                    1,
                    1,
                    None,
                    None,
                    None,
                    None,
                )
                .map(Source)
            }
        };
        let dock = create()?;
        let overlay = create()?;
        let foreground = unsafe { GetForegroundWindow() };
        show_overlay(dock.0, None)?;
        assert!(!unsafe { IsWindowVisible(overlay.0) }.as_bool());
        show_overlay(overlay.0, Some(dock.0))?;
        assert!(unsafe { IsWindowVisible(overlay.0) }.as_bool());
        assert_eq!(unsafe { GetWindow(overlay.0, GW_HWNDPREV) }?, dock.0);
        // The separate-minimized-thumbnail policy can still fly above the Dock.
        // Other topmost system windows can sit between them: compare order,
        // not adjacency, when moving the overlay to the top of that band.
        show_overlay(overlay.0, None)?;
        let mut previous = dock.0;
        let mut overlay_above = false;
        for _ in 0..512 {
            let Ok(next) = (unsafe { GetWindow(previous, GW_HWNDPREV) }) else {
                break;
            };
            if next == overlay.0 {
                overlay_above = true;
                break;
            }
            previous = next;
        }
        assert!(overlay_above);
        assert_eq!(unsafe { GetForegroundWindow() }, foreground);
        Ok(())
    }

    #[test]
    #[ignore = "requires an interactive Windows desktop and DWM"]
    fn native_stalled_capture_should_release_overlays_without_late_restore() -> Result<()> {
        let _queue = unsafe {
            CreateDispatcherQueueController(DispatcherQueueOptions {
                dwSize: size_of::<DispatcherQueueOptions>() as u32,
                threadType: DQTYPE_THREAD_CURRENT,
                apartmentType: DQTAT_COM_STA,
            })?
        };
        let source = Source(unsafe {
            CreateWindowExW(
                WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE,
                w!("STATIC"),
                w!("Muelle animation test"),
                WS_OVERLAPPEDWINDOW,
                10,
                10,
                240,
                160,
                None,
                None,
                None,
                None,
            )?
        });
        unsafe {
            let _ = ShowWindow(source.0, SW_SHOWNOACTIVATE);
        }
        let gfx = Gfx::new()?;
        let screen = RECT {
            left: 0,
            top: 0,
            right: 640,
            bottom: 480,
        };
        let frame = RECT {
            left: 10,
            top: 10,
            right: 250,
            bottom: 170,
        };
        let minimizing = Minimizing {
            hwnd: source.0.0 as isize,
            frame,
            screen,
            edge: DockEdge::Bottom,
            below: HWND_TOPMOST,
        };
        let mut flight = Flight::start(&gfx, minimizing, 0.5)
            .ok_or_else(|| anyhow::anyhow!("could not create the native animation"))?;
        let overlay = flight.overlay;
        let stand = flight.stand;
        let unrelated = if flight.foreground != 123 { 123 } else { 124 };
        assert!(
            !flight.is_current(unrelated),
            "switching apps invalidates the animation"
        );
        // Replace the graphics worker with one that never delivers a result.
        let (_sender, stalled) = channel();
        if let Phase::Standing { shot, .. } = &mut flight.phase {
            *shot = stalled;
        }
        flight.aim(
            &gfx,
            RECT {
                left: 300,
                top: 400,
                right: 340,
                bottom: 440,
            },
        );
        flight.created_at = Instant::now() - CAPTURE_TIMEOUT;
        flight.restore_pending = true;
        assert!(!flight.step(&gfx, Instant::now()));
        assert!(
            !flight.take_restore(true),
            "timing out must not reactivate a stale target"
        );
        drop(flight);
        assert!(!unsafe { IsWindow(Some(overlay)) }.as_bool());
        if let Some(stand) = stand {
            assert!(!unsafe { IsWindow(Some(stand)) }.as_bool());
        }
        Ok(())
    }
}
