#![allow(clippy::expect_used)]
use super::*;
use crate::{
    app::{APP, visibility::tests::Fixture, with_app},
    gfx::{
        lock_clock::private_gfx,
        trial::{keep, picture_of, pump},
    },
};
use std::{
    process::{Child, Command, Stdio},
    sync::atomic::{AtomicIsize, Ordering},
};
use windows::{
    Win32::{
        Foundation::{CloseHandle, GENERIC_ALL, LPARAM, LRESULT, WAIT_OBJECT_0, WPARAM},
        System::{
            Console::{GetStdHandle, STD_ERROR_HANDLE, STD_OUTPUT_HANDLE},
            LibraryLoader::GetModuleHandleW,
            StationsAndDesktops::{CloseDesktop, CreateDesktopW, DESKTOP_CONTROL_FLAGS},
            Threading::{
                CreateMutexW, CreateProcessW, GetExitCodeProcess, PROCESS_CREATION_FLAGS,
                PROCESS_INFORMATION, STARTF_USESTDHANDLES, STARTUPINFOW, TerminateProcess,
                WaitForSingleObject,
            },
        },
        UI::WindowsAndMessaging::*,
    },
    core::{HSTRING, PCWSTR, PWSTR, w},
};

fn choice(text: &str) -> Row {
    Row::Choice {
        text: text.into(),
        ticked: false,
        enabled: true,
    }
}

#[test]
fn every_command_should_lead_to_its_own_row() {
    let rows = vec![
        choice("&Open"),
        Row::Divider,
        Row::More {
            text: "Device".into(),
            enabled: true,
            rows: vec![choice("Speakers"), choice("Headphones")],
        },
        choice("Quit"),
    ];
    let mut ways = Vec::new();
    let items = items(rows, &Way::default(), &mut ways);
    let way = |places: &[usize], names: &[&str]| -> Way {
        (
            places.to_vec(),
            names.iter().map(|&name| name.to_owned()).collect(),
        )
    };
    let commands = |items: &[MenuItem]| -> Vec<(String, u32)> {
        items
            .iter()
            .filter_map(|item| match item {
                MenuItem::Action { command, label, .. } => Some((label.clone(), *command)),
                _ => None,
            })
            .collect()
    };
    let MenuItem::Submenu { items: inner, .. } = &items[2] else {
        panic!("a submenu");
    };
    let at = |command: u32| ways[command as usize - 1].clone();
    let outer = commands(&items);
    assert_eq!(outer[0].0, "&Open");
    assert_eq!(at(outer[0].1), way(&[0], &["&Open"]));
    assert_eq!(at(outer[1].1), way(&[3], &["Quit"]));
    let inner = commands(inner);
    assert_eq!(at(inner[1].1), way(&[2, 1], &["Device", "Headphones"]));
    assert!(matches!(items[1], MenuItem::Separator));
}

#[test]
fn the_panel_should_be_under_its_arrow_and_on_the_display() {
    let screen = RECT {
        left: -1920,
        top: 0,
        right: 0,
        bottom: 1080,
    };
    assert_eq!(left_of(screen, 1.0, 176, -500), -588);
    assert_eq!(left_of(screen, 1.0, 176, -20), -190);
    assert_eq!(left_of(screen, 1.0, 176, -1900), -1906);
}

/* ------------------------------------------------------- The whole way */

const CLICKED: u32 = WM_APP + 1;
/// Answers what it has heard: the last row chosen, and the clicks.
const HEARD: u32 = WM_APP + 2;
/// From now on it shows a window of its own instead of a menu; or hides it.
const OWN: u32 = WM_APP + 3;

/// Runs a test of this program on a desktop that is not shown, with every
/// thread and program it starts. One at a time, as those of `app_menu`:
/// Windows' menu fade is off for all of them meanwhile.
pub(in crate::app) fn run_unseen(test: &str) -> Result<()> {
    // SAFETY: A desktop and a program of our own; both are given back. The
    // mutex is kept until this program ends.
    unsafe {
        let turn = CreateMutexW(None, false, w!("MuelleMenuTests"))?;
        WaitForSingleObject(turn, 60_000);
        let mut name = HSTRING::from(format!("muelle-tray-{}", std::process::id())).to_vec();
        name.push(0);
        let desk = CreateDesktopW(
            PCWSTR(name.as_ptr()),
            PCWSTR::null(),
            None,
            DESKTOP_CONTROL_FLAGS(0),
            GENERIC_ALL.0,
            None,
        )?;
        let program = std::env::current_exe()?;
        let line = format!(
            "\"{}\" {test} --exact --ignored --nocapture",
            program.display()
        );
        let mut line: Vec<u16> = line.encode_utf16().chain([0]).collect();
        let startup = STARTUPINFOW {
            cb: size_of::<STARTUPINFOW>() as u32,
            lpDesktop: PWSTR(name.as_mut_ptr()),
            dwFlags: STARTF_USESTDHANDLES,
            hStdOutput: GetStdHandle(STD_OUTPUT_HANDLE)?,
            hStdError: GetStdHandle(STD_ERROR_HANDLE)?,
            ..Default::default()
        };
        let mut started = PROCESS_INFORMATION::default();
        CreateProcessW(
            None,
            Some(PWSTR(line.as_mut_ptr())),
            None,
            None,
            true,
            PROCESS_CREATION_FLAGS(0),
            None,
            None,
            &startup,
            &mut started,
        )?;
        let ended = WaitForSingleObject(started.hProcess, 30_000) == WAIT_OBJECT_0;
        if !ended {
            let _ = TerminateProcess(started.hProcess, 1);
        }
        let mut code = 1;
        let _ = GetExitCodeProcess(started.hProcess, &mut code);
        let _ = CloseHandle(started.hThread);
        let _ = CloseHandle(started.hProcess);
        let _ = CloseDesktop(desk);
        anyhow::ensure!(ended && code == 0, "it failed there");
    }
    Ok(())
}

unsafe extern "system" fn stand_in(window: HWND, message: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    static CHOSEN: AtomicIsize = AtomicIsize::new(0);
    static LEFT: AtomicIsize = AtomicIsize::new(0);
    static DOUBLE: AtomicIsize = AtomicIsize::new(0);
    static DRAWS: AtomicIsize = AtomicIsize::new(0);
    // SAFETY: Menus of its own, on its own thread.
    unsafe {
        match message {
            CLICKED => {
                match l.0 as u32 {
                    WM_LBUTTONDOWN => _ = LEFT.fetch_add(1, Ordering::Relaxed),
                    WM_LBUTTONDBLCLK => _ = DOUBLE.fetch_add(1, Ordering::Relaxed),
                    WM_RBUTTONUP if DRAWS.load(Ordering::Relaxed) != 0 => {
                        let _ = SetWindowPos(window, None, 300, 200, 200, 90, SWP_SHOWWINDOW);
                        let _ = SetForegroundWindow(window);
                    }
                    WM_RBUTTONUP => {
                        let make = || CreatePopupMenu().expect("a menu");
                        let (menu, more) = (make(), make());
                        let _ = AppendMenuW(more, MF_STRING, 21, w!("Speakers"));
                        let _ = AppendMenuW(more, MF_STRING, 22, w!("Headphones"));
                        let _ = AppendMenuW(menu, MF_STRING, 11, w!("&Open"));
                        let _ = AppendMenuW(menu, MF_POPUP, more.0 as usize, w!("Device"));
                        let _ = AppendMenuW(menu, MF_SEPARATOR, 0, PCWSTR::null());
                        let _ = AppendMenuW(menu, MF_STRING, 14, w!("&Quit"));
                        let _ = SetForegroundWindow(window);
                        let flags = TPM_RETURNCMD | TPM_RIGHTBUTTON;
                        let chosen = TrackPopupMenu(menu, flags, 300, 200, None, window, None);
                        if chosen.0 != 0 {
                            CHOSEN.store(chosen.0 as isize, Ordering::Relaxed);
                        }
                        let _ = DestroyMenu(menu);
                    }
                    _ => {}
                }
                LRESULT(0)
            }
            OWN => {
                DRAWS.store(w.0 as isize, Ordering::Relaxed);
                let _ = ShowWindow(window, SW_HIDE);
                LRESULT(0)
            }
            HEARD => {
                let heard = |count: &AtomicIsize| count.load(Ordering::Relaxed);
                LRESULT(heard(&CHOSEN) | heard(&LEFT) << 8 | heard(&DOUBLE) << 16)
            }
            _ => DefWindowProcW(window, message, w, l),
        }
    }
}

/// Not a test: what the next one starts as a program of its own.
#[test]
#[ignore = "started by another test, with MUELLE_TRAY_STAND_IN"]
fn run_tray_stand_in() -> Result<()> {
    if std::env::var_os("MUELLE_TRAY_STAND_IN").is_none() {
        return Ok(());
    }
    // SAFETY: A plain window and its loop.
    unsafe {
        let instance = GetModuleHandleW(None)?;
        RegisterClassW(&WNDCLASSW {
            lpfnWndProc: Some(stand_in),
            hInstance: instance.into(),
            lpszClassName: w!("MuelleTrayStandIn"),
            ..Default::default()
        });
        CreateWindowExW(
            WS_EX_TOOLWINDOW,
            w!("MuelleTrayStandIn"),
            w!(""),
            WS_POPUP,
            0,
            0,
            1,
            1,
            None,
            None,
            Some(instance.into()),
            None,
        )?;
        let mut message = MSG::default();
        while GetMessageW(&mut message, None, 0, 0).0 > 0 {
            DispatchMessageW(&message);
        }
    }
    Ok(())
}

struct Program(Child);

impl Drop for Program {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

fn icon(window: HWND, hue: u8) -> TrayIcon {
    let bgra = (0..256).flat_map(|_| [hue, 160, 255 - hue, 255]).collect();
    let image = IconImage {
        width: 16,
        height: 16,
        bgra,
    };
    let mut icon = TrayIcon::new(window.0 as isize, (7, CLICKED, 0), image);
    icon.text = "Stand-in\nEverything is fine".into();
    icon
}

/// The keys pressed as soon as a menu of ours is up.
static KEYS: Mutex<Vec<VIRTUAL_KEY>> = Mutex::new(Vec::new());

unsafe extern "system" fn press_keys(_: HWND, _: u32, _: usize, _: u32) {
    // SAFETY: Messages to our own menu.
    unsafe {
        let Ok(menu) = FindWindowW(w!("MuelleMenu"), None) else {
            return;
        };
        for key in KEYS.lock().expect("the keys").drain(..) {
            let _ = PostMessageW(Some(menu), WM_KEYDOWN, WPARAM(key.0.into()), LPARAM(0));
        }
    }
}

/// Clicks, a double click, a menu read from an app and shown as ours, and a
/// choice in it: all with a stand-in, on a desktop that is not shown.
#[test]
#[ignore = "starts a stand-in app on a desktop that is not shown"]
fn native_tray_should_work_from_the_icon_to_the_app() -> Result<()> {
    if std::env::var_os("MUELLE_TRAY_UNSEEN").is_none() {
        // SAFETY: Nothing else in this program reads or writes it.
        unsafe { std::env::set_var("MUELLE_TRAY_UNSEEN", "1") };
        return run_unseen(
            "app::app_tray::tests::native_tray_should_work_from_the_icon_to_the_app",
        );
    }
    let program = Command::new(std::env::current_exe()?)
        .args([
            "app::app_tray::tests::run_tray_stand_in",
            "--exact",
            "--ignored",
        ])
        .env("MUELLE_TRAY_STAND_IN", "1")
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()?;
    let _program = Program(program);
    let started = Instant::now();
    let app_window = loop {
        // SAFETY: A read-only lookup.
        if let Ok(window) = unsafe { FindWindowW(w!("MuelleTrayStandIn"), None) } {
            break window;
        }
        anyhow::ensure!(started.elapsed() < Duration::from_secs(10), "no stand-in");
        thread::sleep(Duration::from_millis(10));
    };
    let heard = || {
        // SAFETY: The stand-in answers at once.
        let heard = unsafe { SendMessageW(app_window, HEARD, None, None) }.0;
        (heard & 0xFF, heard >> 8 & 0xFF, heard >> 16 & 0xFF)
    };

    let (_queue, _gfx) = private_gfx()?;
    let fixture = Fixture::new()?;
    APP.with(|cell| *cell.borrow_mut() = Some(fixture.app));
    let on = |what: &mut dyn FnMut(&mut App) -> Result<()>| {
        APP.with(|cell| what(cell.try_borrow_mut()?.as_mut().context("no app")?))
    };
    let monitor = Monitor {
        screen: RECT {
            left: 0,
            top: 0,
            right: 1920,
            bottom: 1080,
        },
        work_left: 0,
        work_top: 28,
        work_right: 1920,
        work_bottom: 1080,
        scale: 1.0,
    };
    let mut hwnd = HWND::default();
    on(&mut |app| {
        let icons = (0..5).map(|at| icon(app_window, at * 50)).collect();
        app.open_app_tray(POINT { x: 900, y: 28 }, &monitor, icons)?;
        let open = app.app_tray.open.as_mut().context("not open")?;
        open.window.show();
        hwnd = open.window.hwnd();
        Ok(())
    })?;
    pump(Duration::from_millis(400));
    // The third icon, in the window's own pixels.
    let at = {
        let (x, y) = Grid::of(5).cell(2);
        let (x, y) = (x + SIDE + CELL / 2.0, y + GAP + CELL / 2.0);
        ((y as i32) << 16 | x as i32) as isize
    };
    let post = |message: u32, w: usize, at: isize| {
        // SAFETY: A message to our own window.
        unsafe { PostMessageW(Some(hwnd), message, WPARAM(w), LPARAM(at)) }
    };

    // Not as a message: the real pointer is not there, so Windows would say
    // that it has left.
    event(Event::Move((at & 0xFFFF) as f32, (at >> 16) as f32, false));
    on(&mut |app| {
        app.app_tray_tip()?;
        let open = app.app_tray.open.as_ref().context("closed")?;
        assert_eq!(open.lit, Some(2));
        assert!(open.tip.is_some(), "its words");
        Ok(())
    })?;
    post(WM_LBUTTONDOWN, 1, at)?;
    post(WM_LBUTTONUP, 0, at)?;
    pump(Duration::from_millis(100));
    assert_eq!(heard(), (0, 1, 0), "one click");
    post(WM_LBUTTONDBLCLK, 1, at)?;
    post(WM_LBUTTONUP, 0, at)?;
    pump(Duration::from_millis(100));
    assert_eq!(heard(), (0, 1, 1), "and the second of two");

    // A menu the app draws itself: the tray waits for it, and stays.
    let own = |on: usize| {
        // SAFETY: The stand-in answers at once.
        unsafe { SendMessageW(app_window, OWN, Some(WPARAM(on)), None) };
    };
    let guest = || {
        APP.with(|cell| {
            let app = cell.borrow();
            let open = app.as_ref().and_then(|app| app.app_tray.open.as_ref());
            open.map(Open::is_waiting)
        })
    };
    own(1);
    post(WM_RBUTTONDOWN, 2, at)?;
    post(WM_RBUTTONUP, 0, at)?;
    let started = Instant::now();
    while ANSWER.lock().expect("the answer").is_none() {
        anyhow::ensure!(started.elapsed() < Duration::from_secs(3), "no answer");
        pump(Duration::from_millis(5));
    }
    with_app_then("prueba", App::app_tray_answered);
    for _ in 0..5 {
        pump(Duration::from_millis(60));
        with_app("prueba", App::app_tray_guest);
        assert_eq!(guest(), Some(true), "open, behind the app's own");
    }
    own(0);
    for _ in 0..5 {
        pump(Duration::from_millis(60));
        with_app("prueba", App::app_tray_guest);
        assert_eq!(guest(), Some(false), "and still, once that is gone");
    }

    // Its menu, in ours; "Headphones" is chosen with the keys.
    *KEYS.lock().expect("the keys") = vec![VK_DOWN, VK_DOWN, VK_RIGHT, VK_DOWN, VK_RETURN];
    post(WM_RBUTTONDOWN, 2, at)?;
    post(WM_RBUTTONUP, 0, at)?;
    let started = Instant::now();
    while ANSWER.lock().expect("the answer").is_none() {
        anyhow::ensure!(started.elapsed() < Duration::from_secs(3), "no answer");
        pump(Duration::from_millis(5));
    }
    println!("the app's menu was read in {:?}", started.elapsed());
    // SAFETY: A timer of this thread's; the menu's own loop runs it.
    let timer = unsafe { SetTimer(None, 0, 60, Some(press_keys)) };
    with_app_then("prueba", App::app_tray_answered);
    // SAFETY: The timer set above.
    unsafe { KillTimer(None, timer)? };
    let started = Instant::now();
    while heard().0 == 0 && started.elapsed() < Duration::from_secs(3) {
        pump(Duration::from_millis(5));
    }
    assert_eq!(heard(), (22, 1, 1), "the row that was chosen");
    on(&mut |app| {
        assert!(!app.app_tray_is_open(), "a choice closes it");
        app.drop_app_tray();
        Ok(())
    })?;
    APP.with(|cell| cell.borrow_mut().take());
    Ok(())
}

/// A program with a menu of Windows Forms, which draws its own. As Qt does,
/// it shows something else in the menu's place first.
const FORMS: &str = r#"
Add-Type -ReferencedAssemblies System.Windows.Forms, System.Drawing -TypeDefinition @'
using System; using System.Drawing; using System.Runtime.InteropServices; using System.Windows.Forms;
public class StandIn : Form {
  [DllImport("user32.dll")] static extern bool SetForegroundWindow(IntPtr window);
  readonly ContextMenuStrip menu = new ContextMenuStrip();
  readonly Form picture = new Form { FormBorderStyle = FormBorderStyle.None, ShowInTaskbar = false,
    StartPosition = FormStartPosition.Manual, Location = new Point(300, 200), Size = new Size(150, 90) };
  readonly Timer fade = new Timer { Interval = 120 };
  int chosen;
  public StandIn() {
    Text = "MuelleFormsStandIn"; ShowInTaskbar = false; FormBorderStyle = FormBorderStyle.None;
    StartPosition = FormStartPosition.Manual; Location = new Point(-9000, 0); Size = new Size(10, 10);
    fade.Tick += delegate {
      fade.Stop(); picture.Hide(); SetForegroundWindow(Handle); menu.Show(new Point(300, 200));
    };
    Add("Configuration", 1, false, true); Add("Fish & chips", 2, true, true);
    menu.Items.Add(new ToolStripSeparator());
    Add("Updates", 3, false, false); Add("Exit", 4, false, true);
  }
  void Add(string text, int number, bool ticked, bool enabled) {
    var item = new ToolStripMenuItem(text.Replace("&", "&&")) { Checked = ticked, Enabled = enabled };
    item.Click += delegate { chosen = number; };
    menu.Items.Add(item);
  }
  protected override void WndProc(ref Message m) {
    if (m.Msg == 0x8001 && (int)m.LParam == 0x205) { picture.Show(); fade.Start(); }
    else if (m.Msg == 0x8002) { m.Result = (IntPtr)(chosen | (menu.Visible ? 256 : 0)); chosen = 0; return; }
    base.WndProc(ref m);
  }
}
'@
[System.Windows.Forms.Application]::Run((New-Object StandIn))
"#;

#[test]
#[ignore = "starts a stand-in app on a desktop that is not shown"]
fn native_a_menu_the_app_draws_should_be_read_and_chosen_from() -> Result<()> {
    if std::env::var_os("MUELLE_TRAY_UNSEEN").is_none() {
        // SAFETY: Nothing else in this program reads or writes it.
        unsafe { std::env::set_var("MUELLE_TRAY_UNSEEN", "1") };
        return run_unseen(
            "app::app_tray::tests::native_a_menu_the_app_draws_should_be_read_and_chosen_from",
        );
    }
    let program = Command::new("powershell")
        .args(["-NoProfile", "-Sta", "-Command", FORMS])
        .stdout(Stdio::null())
        .spawn()?;
    let _program = Program(program);
    let started = Instant::now();
    let window = loop {
        // SAFETY: A read-only lookup.
        if let Ok(window) = unsafe { FindWindowW(None, w!("MuelleFormsStandIn")) } {
            break window;
        }
        anyhow::ensure!(started.elapsed() < Duration::from_secs(20), "no stand-in");
        thread::sleep(Duration::from_millis(20));
    };
    thread::sleep(Duration::from_millis(300));
    let icon = icon(window, 0);
    // What was chosen since the last time, and whether the menu is up.
    let heard = || {
        // SAFETY: The stand-in answers at once.
        let heard = unsafe { SendMessageW(window, HEARD, None, None) }.0;
        (heard & 0xFF, heard & 0x100 != 0)
    };
    let row = |text: &str, ticked, enabled| Row::Choice {
        text: text.into(),
        ticked,
        enabled,
    };
    for _ in 0..3 {
        let started = Instant::now();
        let answer = app_menu::ask(&icon, (300, 200))?;
        println!("answered in {:?}", started.elapsed());
        let as_it_is = Answer::Menu(vec![
            row("Configuration", false, true),
            row("Fish && chips", true, true),
            Row::Divider,
            row("Updates", false, false),
            row("Exit", false, true),
        ]);
        assert_eq!(answer, as_it_is);
        assert_eq!(heard(), (0, false), "closed, with nothing chosen");
    }
    for (place, text, number) in [(4, "Exit", 4), (0, "Configuration", 1)] {
        let chosen = app_menu::choose(&icon, (300, 200), &[place], &[text.to_owned()])?;
        thread::sleep(Duration::from_millis(250));
        assert_eq!((chosen, heard()), (true, (number, false)), "{text}");
    }
    let gone = app_menu::choose(&icon, (300, 200), &[1], &["Not there".to_owned()])?;
    assert_eq!((gone, heard()), (false, (0, false)));
    Ok(())
}

/// `MUELLE_TRAY_FRAMES`: a folder for pictures of the panel, dark and light.
#[test]
#[ignore = "shows windows past the edge of the displays"]
fn native_tray_should_look_right() -> Result<()> {
    let folder = std::env::var_os("MUELLE_TRAY_FRAMES").map(std::path::PathBuf::from);
    let (_queue, gfx) = private_gfx()?;
    let icons: Vec<TrayIcon> = match std::env::var_os("MUELLE_TRAY_REAL") {
        Some(_) => tray_icons::read().context("no icons")?,
        None => (0..13).map(|at| icon(HWND::default(), at * 18)).collect(),
    };
    let images: Vec<&IconImage> = icons.iter().map(|icon| &icon.image).collect();
    for (light, scale) in [(false, 1.0), (true, 1.0), (false, 2.0), (true, 2.0)] {
        let look = Look {
            material: crate::appearance::Material::Frosted,
            light,
            glass: false,
            transparency: 100,
        };
        let grid = Grid::of(images.len());
        let px = |v: f32| (v * scale).round() as i32;
        let corner = (px(SIDE) as f32, px(GAP) as f32);
        let view = View::new(&gfx, look, scale, &images, corner, 80.0 * scale)?;
        view.light(Some(1))?;
        let (width, height) = room(grid, scale);
        let bounds = RECT {
            left: 20_000,
            top: 100,
            right: 20_000 + width,
            bottom: 100 + height,
        };
        let window = Window::new(&gfx, bounds, view.root(), |_| {})?;
        window.show_quietly();
        pump(Duration::from_millis(250));
        let pixels = picture_of(window.hwnd(), width, height)?;
        let at = |index: usize, (dx, dy): (f32, f32)| {
            let (x, y) = grid.cell(index);
            let (x, y) = (px(SIDE + x + dx), px(GAP + y + dy));
            let at = ((y * width + x) * 4) as usize;
            [pixels[at], pixels[at + 1], pixels[at + 2]]
        };
        assert_ne!(at(1, (4.0, 20.0)), at(2, (4.0, 20.0)), "the lit one");
        if std::env::var_os("MUELLE_TRAY_REAL").is_none() {
            for index in 0..13 {
                let hue = index as u8 * 18;
                assert_eq!(at(index, (20.0, 20.0)), [hue, 160, 255 - hue], "{index}");
            }
        }
        if let Some(folder) = &folder {
            let kind = if light { "light" } else { "dark" };
            keep(
                &folder.join(format!("tray-{kind}-{scale}.bgra")),
                width,
                height,
                &pixels,
            )?;
        }
    }
    Ok(())
}
