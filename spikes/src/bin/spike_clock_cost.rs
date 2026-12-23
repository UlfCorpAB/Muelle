//! Prototype: what a clock hand that never stops costs the compositor, and
//! whether a window's rounded region lets clicks at its corners through.
//!
//! Usage: `spike_clock_cost still|sweep|step|glass [seconds]`: a hand at rest,
//! turned by the compositor on every refresh, turned by a 30 Hz timer, or
//! turned by the compositor over blurred glass. Measure `dwm` meanwhile.

use std::{env, time::Instant};

use windows::{
    Foundation::TimeSpan,
    UI::{
        Color,
        Composition::{AnimationIterationBehavior, Compositor},
    },
    Win32::{
        Foundation::{HWND, LPARAM, LRESULT, POINT, WPARAM},
        Graphics::Gdi::{CreateRoundRectRgn, SetWindowRgn},
        System::{
            LibraryLoader::GetModuleHandleW,
            WinRT::{
                Composition::ICompositorDesktopInterop, CreateDispatcherQueueController,
                DQTAT_COM_STA, DQTYPE_THREAD_CURRENT, DispatcherQueueOptions,
            },
        },
        UI::{
            HiDpi::{DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2, SetProcessDpiAwarenessContext},
            WindowsAndMessaging::{
                CreateWindowExW, DefWindowProcW, DispatchMessageW, GetMessageW, MSG,
                RegisterClassW, SW_SHOWNOACTIVATE, SetTimer, ShowWindow, WNDCLASSW,
                WS_EX_NOACTIVATE, WS_EX_NOREDIRECTIONBITMAP, WS_EX_TOOLWINDOW, WS_EX_TOPMOST,
                WS_POPUP, WindowFromPoint,
            },
        },
    },
    core::{Interface, Result, h, w},
};
use windows_numerics::{Vector2, Vector3};

const SIDE: i32 = 170;
const RADIUS: i32 = 38;
const LEFT: i32 = 300;
const TOP: i32 = 300;

unsafe extern "system" fn wndproc(hwnd: HWND, msg: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    // SAFETY: Forwards our own window's message.
    unsafe { DefWindowProcW(hwnd, msg, w, l) }
}

fn main() -> Result<()> {
    let mode = env::args().nth(1).unwrap_or_else(|| "still".into());
    let seconds: f32 = env::args()
        .nth(2)
        .and_then(|text| text.parse().ok())
        .unwrap_or(8.0);
    // SAFETY: Ordinary start-up of a UI thread, then its own window.
    unsafe {
        let _ = SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
        let _queue = CreateDispatcherQueueController(DispatcherQueueOptions {
            dwSize: size_of::<DispatcherQueueOptions>() as u32,
            threadType: DQTYPE_THREAD_CURRENT,
            apartmentType: DQTAT_COM_STA,
        })?;
        let compositor = Compositor::new()?;
        let instance = GetModuleHandleW(None)?;
        RegisterClassW(&WNDCLASSW {
            lpfnWndProc: Some(wndproc),
            hInstance: instance.into(),
            lpszClassName: w!("MuelleSpikeClock"),
            ..Default::default()
        });
        let hwnd = CreateWindowExW(
            WS_EX_NOREDIRECTIONBITMAP | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE | WS_EX_TOPMOST,
            w!("MuelleSpikeClock"),
            w!(""),
            WS_POPUP,
            LEFT,
            TOP,
            SIDE,
            SIDE,
            None,
            None,
            Some(instance.into()),
            None,
        )?;
        muelle_shell::system::enable_backdrop(hwnd.0 as isize);
        let target = compositor
            .cast::<ICompositorDesktopInterop>()?
            .CreateDesktopWindowTarget(hwnd, false)?;
        let root = compositor.CreateContainerVisual()?;
        root.SetRelativeSizeAdjustment(Vector2 { X: 1.0, Y: 1.0 })?;
        let color = |a, r, g, b| {
            compositor.CreateColorBrushWithColor(Color {
                A: a,
                R: r,
                G: g,
                B: b,
            })
        };
        let face = compositor.CreateSpriteVisual()?;
        face.SetRelativeSizeAdjustment(Vector2 { X: 1.0, Y: 1.0 })?;
        if mode == "glass" {
            face.SetBrush(&compositor.CreateHostBackdropBrush()?)?;
        } else {
            face.SetBrush(&color(255, 245, 245, 247)?)?;
        }
        root.Children()?.InsertAtTop(&face)?;
        let hand = compositor.CreateSpriteVisual()?;
        hand.SetSize(Vector2 { X: 2.0, Y: 70.0 })?;
        hand.SetOffset(Vector3 {
            X: SIDE as f32 / 2.0 - 1.0,
            Y: SIDE as f32 / 2.0 - 70.0,
            Z: 0.0,
        })?;
        hand.SetCenterPoint(Vector3 {
            X: 1.0,
            Y: 70.0,
            Z: 0.0,
        })?;
        hand.SetBrush(&color(255, 255, 140, 0)?)?;
        root.Children()?.InsertAtTop(&hand)?;
        target.SetRoot(&root)?;
        if mode == "sweep" || mode == "glass" {
            let sweep = compositor.CreateScalarKeyFrameAnimation()?;
            let linear = compositor.CreateLinearEasingFunction()?;
            sweep.InsertKeyFrame(0.0, 0.0)?;
            sweep.InsertKeyFrameWithEasingFunction(1.0, 360.0, &linear)?;
            sweep.SetDuration(TimeSpan {
                Duration: 60 * 10_000_000,
            })?;
            sweep.SetIterationBehavior(AnimationIterationBehavior::Forever)?;
            hand.StartAnimation(h!("RotationAngleInDegrees"), &sweep)?;
        }

        let region = CreateRoundRectRgn(0, 0, SIDE + 1, SIDE + 1, RADIUS * 2, RADIUS * 2);
        SetWindowRgn(hwnd, Some(region), false);
        let _ = ShowWindow(hwnd, SW_SHOWNOACTIVATE);
        SetTimer(Some(hwnd), 1, if mode == "step" { 33 } else { 250 }, None);
        let hits = |x: i32, y: i32| {
            WindowFromPoint(POINT {
                x: LEFT + x,
                y: TOP + y,
            }) == hwnd
        };
        println!(
            "middle is ours: {}; corner is ours: {}",
            hits(SIDE / 2, SIDE / 2),
            hits(3, 3)
        );

        let start = Instant::now();
        let mut msg = MSG::default();
        while start.elapsed().as_secs_f32() < seconds && GetMessageW(&mut msg, None, 0, 0).as_bool()
        {
            if mode == "step" {
                hand.SetRotationAngleInDegrees(start.elapsed().as_secs_f32() * 6.0)?;
            }
            DispatchMessageW(&msg);
        }
    }
    Ok(())
}
