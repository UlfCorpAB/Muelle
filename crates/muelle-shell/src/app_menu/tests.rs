//! A stand-in for a tray app, in a process of its own, on a desktop that is
//! never shown. No app of the user's is ever clicked here.
#![allow(clippy::expect_used)]
use super::*;
use crate::icons::IconImage;
use std::{
    process::{Child, Command, Stdio},
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, AtomicU64, Ordering},
    },
};
use windows::Win32::{
    Foundation::{GENERIC_ALL, LRESULT},
    System::{
        LibraryLoader::GetModuleHandleW,
        StationsAndDesktops::{
            CloseDesktop, CreateDesktopW, DESKTOP_CONTROL_FLAGS, HDESK, SetThreadDesktop,
        },
    },
};

const DESKTOP: &str = "MUELLE_STAND_IN_DESKTOP";
const CLICKED: u32 = WM_APP + 1;
/// A click opens the menu numbered so, instead of the first.
const NEXT_MENU: u32 = WM_APP + 2;
/// Answers the last command chosen.
const LAST: u32 = WM_APP + 3;
const AT: (i32, i32) = (300, 200);

struct Desk(HDESK);

impl Desk {
    fn enter(name: &str) -> windows::core::Result<Self> {
        // SAFETY: A desktop of the tests', for a thread without windows.
        unsafe {
            let desk = CreateDesktopW(
                &windows::core::HSTRING::from(name),
                windows::core::PCWSTR::null(),
                None,
                DESKTOP_CONTROL_FLAGS(0),
                GENERIC_ALL.0,
                None,
            )?;
            SetThreadDesktop(desk)?;
            Ok(Self(desk))
        }
    }
}

impl Drop for Desk {
    fn drop(&mut self) {
        // SAFETY: Ours; Windows keeps it for as long as a thread is on it.
        let _ = unsafe { CloseDesktop(self.0) };
    }
}

/* -------------------------------------------------------- The stand-in */

unsafe extern "system" fn stand_in(window: HWND, message: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    static WHICH: AtomicU64 = AtomicU64::new(0);
    static CHOSEN: AtomicU64 = AtomicU64::new(0);
    // SAFETY: Menus of its own, on its own thread.
    unsafe {
        match message {
            CLICKED if l.0 as u32 == WM_RBUTTONUP => {
                let which = WHICH.load(Ordering::Relaxed);
                if which == 9 {
                    // Draws its own: any window by the pointer.
                    let _ = SetWindowPos(window, None, AT.0, AT.1, 200, 90, SWP_SHOWWINDOW);
                    return LRESULT(0);
                }
                let menu = menu(which);
                let _ = SetForegroundWindow(window);
                let flags = TPM_RETURNCMD | TPM_RIGHTBUTTON;
                let chosen = TrackPopupMenu(menu, flags, AT.0, AT.1, None, window, None);
                CHOSEN.store(chosen.0 as u64, Ordering::Relaxed);
                let _ = DestroyMenu(menu);
                LRESULT(0)
            }
            WM_INITMENUPOPUP => {
                let menu = HMENU(w.0 as *mut _);
                if GetMenuItemCount(Some(menu)) == 0 {
                    let _ = AppendMenuW(menu, MF_STRING, 41, w!("Only now"));
                }
                LRESULT(0)
            }
            NEXT_MENU => {
                WHICH.store(w.0 as u64, Ordering::Relaxed);
                CHOSEN.store(0, Ordering::Relaxed);
                let _ = ShowWindow(window, SW_HIDE);
                LRESULT(0)
            }
            LAST => LRESULT(CHOSEN.load(Ordering::Relaxed) as isize),
            _ => DefWindowProcW(window, message, w, l),
        }
    }
}

/// 0: as many apps have it. 1: the same, some time later. 2: with a row it
/// draws itself. 3: with one it draws too, but gives a name.
unsafe fn menu(which: u64) -> HMENU {
    // SAFETY: Menus of its own.
    unsafe {
        let make = || CreatePopupMenu().expect("a menu");
        let (menu, devices, late) = (make(), make(), make());
        let add = |to, flags, id, text| {
            let _ = AppendMenuW(to, flags, id, text);
        };
        add(devices, MF_STRING, 21, w!("Speakers"));
        add(devices, MF_STRING | MF_CHECKED, 22, w!("Headphones"));
        if which == 1 {
            add(menu, MF_STRING, 10, w!("Update to 2.0"));
        }
        add(menu, MF_STRING, 11, w!("&Open Tést App\tCtrl+O"));
        add(menu, MF_STRING | MF_CHECKED, 12, w!("Start with Windows"));
        add(menu, MF_POPUP, devices.0 as usize, w!("Audio device"));
        add(menu, MF_POPUP, late.0 as usize, w!("Profiles"));
        add(menu, MF_STRING | MF_GRAYED, 13, w!("Check for updates"));
        add(menu, MF_SEPARATOR, 0, windows::core::PCWSTR::null());
        if which == 2 {
            add(menu, MF_OWNERDRAW, 15, windows::core::PCWSTR::null());
        }
        if which == 3 {
            let mut text = w!("Hide for now").as_wide().to_vec();
            text.push(0);
            let info = MENUITEMINFOW {
                cbSize: size_of::<MENUITEMINFOW>() as u32,
                fMask: MIIM_FTYPE | MIIM_STRING | MIIM_ID,
                fType: MFT_OWNERDRAW,
                wID: 16,
                dwTypeData: windows::core::PWSTR(text.as_mut_ptr()),
                cch: text.len() as u32 - 1,
                ..Default::default()
            };
            InsertMenuItemW(menu, 0, true, &info).expect("a row");
        }
        add(menu, MF_STRING, 14, w!("&Quit"));
        menu
    }
}

/// Not a test: what the others start as a program of its own.
#[test]
#[ignore = "started by the other tests"]
fn run_stand_in() -> windows::core::Result<()> {
    let Ok(desktop) = std::env::var(DESKTOP) else {
        return Ok(());
    };
    let _desk = Desk::enter(&desktop)?;
    // SAFETY: A plain window and its loop.
    unsafe {
        let instance = GetModuleHandleW(None)?;
        RegisterClassW(&WNDCLASSW {
            lpfnWndProc: Some(stand_in),
            hInstance: instance.into(),
            lpszClassName: w!("MuelleStandIn"),
            ..Default::default()
        });
        CreateWindowExW(
            WS_EX_TOOLWINDOW,
            w!("MuelleStandIn"),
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

/* -------------------------------------------------- What is done to it */

/// One test program at a time: each turns Windows' menu fade off for all of
/// them, and on again. Its end gives the turn to the next.
fn wait_for_turn() {
    use windows::Win32::System::Threading::{CreateMutexW, WaitForSingleObject};
    // SAFETY: A mutex of the tests', kept until this program ends.
    unsafe {
        let turn = CreateMutexW(None, false, w!("MuelleMenuTests")).expect("a mutex");
        WaitForSingleObject(turn, 60_000);
    }
}

struct App {
    icon: TrayIcon,
    program: Child,
    _desk: Desk,
}

impl App {
    fn start(test: &str) -> windows::core::Result<Self> {
        wait_for_turn();
        let desktop = format!("muelle-{test}-{}", std::process::id());
        let desk = Desk::enter(&desktop)?;
        let program = Command::new(std::env::current_exe().expect("this program"))
            .args(["app_menu::tests::run_stand_in", "--exact", "--ignored"])
            .env(DESKTOP, &desktop)
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .expect("a stand-in");
        let started = Instant::now();
        let window = loop {
            // SAFETY: A read-only lookup.
            if let Ok(window) = unsafe { FindWindowW(w!("MuelleStandIn"), None) } {
                break window;
            }
            assert!(started.elapsed().as_secs() < 10, "no stand-in");
            sleep(Duration::from_millis(10));
        };
        Ok(Self {
            icon: TrayIcon::new(
                window.0 as isize,
                (7, CLICKED, 0),
                IconImage {
                    width: 0,
                    height: 0,
                    bgra: Vec::new(),
                },
            ),
            program,
            _desk: desk,
        })
    }

    fn next(&self, which: usize) {
        tell(self.icon.window(), NEXT_MENU, which).expect("an answer");
    }

    fn last(&self) -> isize {
        // It chooses in its own time.
        let started = Instant::now();
        loop {
            let last = tell(self.icon.window(), LAST, 0).unwrap_or(0);
            if last != 0 || started.elapsed() > Duration::from_millis(400) {
                return last;
            }
            sleep(Duration::from_millis(5));
        }
    }

    fn choose(&self, path: &[usize], texts: &[&str]) -> windows::core::Result<bool> {
        let texts: Vec<String> = texts.iter().map(|&text| text.to_owned()).collect();
        choose(&self.icon, AT, path, &texts)
    }
}

impl Drop for App {
    fn drop(&mut self) {
        let _ = self.program.kill();
        let _ = self.program.wait();
    }
}

fn choice(text: &str, ticked: bool, enabled: bool) -> Row {
    Row::Choice {
        text: text.into(),
        ticked,
        enabled,
    }
}

fn more(text: &str, rows: Vec<Row>) -> Row {
    Row::More {
        text: text.into(),
        enabled: true,
        rows,
    }
}

#[test]
#[ignore = "starts a stand-in app on a desktop that is not shown"]
fn native_menu_should_be_read_as_the_app_has_it() -> windows::core::Result<()> {
    let app = App::start("read")?;
    let as_it_is = Answer::Menu(vec![
        choice("&Open Tést App\tCtrl+O", false, true),
        choice("Start with Windows", true, true),
        more(
            "Audio device",
            vec![
                choice("Speakers", false, true),
                choice("Headphones", true, true),
            ],
        ),
        more("Profiles", vec![choice("Only now", false, true)]),
        choice("Check for updates", false, false),
        Row::Divider,
        choice("&Quit", false, true),
    ]);
    for _ in 0..3 {
        let started = Instant::now();
        assert_eq!(ask(&app.icon, AT)?, as_it_is);
        println!("read and closed in {:?}", started.elapsed());
        assert_eq!(menus_of(&app.icon).count(), 0, "left open");
        assert_eq!(app.last(), 0, "nothing was chosen");
    }
    Ok(())
}

#[test]
#[ignore = "starts a stand-in app on a desktop that is not shown"]
fn native_choice_should_be_made_in_the_apps_own_menu() -> windows::core::Result<()> {
    let app = App::start("choose")?;
    assert!(app.choose(&[0], &["&Open Tést App\tCtrl+O"])?);
    assert_eq!(app.last(), 11);
    app.next(0);
    assert!(app.choose(&[2, 1], &["Audio device", "Headphones"])?);
    assert_eq!(app.last(), 22);
    app.next(0);
    assert!(app.choose(&[3, 0], &["Profiles", "Only now"])?);
    assert_eq!(app.last(), 41);
    // Everything has moved a row down since it was read.
    app.next(1);
    assert!(app.choose(&[6], &["&Quit"])?);
    assert_eq!(app.last(), 14);
    // And a row that is not there any more is not chosen by its place.
    app.next(0);
    assert!(!app.choose(&[0], &["Update to 2.0"])?);
    assert_eq!(app.last(), 0);
    assert_eq!(menus_of(&app.icon).count(), 0, "left open");
    Ok(())
}

#[test]
#[ignore = "starts a stand-in app on a desktop that is not shown"]
fn native_menus_that_cannot_be_read_should_be_left_to_the_app() -> windows::core::Result<()> {
    let app = App::start("own")?;
    app.next(2);
    // The user has it now: in its place, and to be seen.
    let window = menus_of(&app.icon).next();
    assert_eq!(window, None);
    let Answer::Own(shown, what) = ask(&app.icon, AT)? else {
        panic!("a row without a name");
    };
    println!("{what}");
    let window = menus_of(&app.icon).next().expect("its menu");
    assert_eq!(window.0 as isize, shown);
    assert!(is_seen(shown));
    let mut rect = RECT::default();
    // SAFETY: Read-only questions about it.
    let style = unsafe {
        GetWindowRect(window, &mut rect)?;
        GetWindowLongPtrW(window, GWL_EXSTYLE)
    };
    assert_eq!((rect.left, rect.top), AT);
    assert_eq!(style & WS_EX_LAYERED.0 as isize, 0);
    // Its app may be busy: again until it answers, as `open` does.
    let started = Instant::now();
    let mut tries = 1;
    let menu = loop {
        match Unseen::catch(window) {
            Some(menu) => break menu,
            None => assert!(started.elapsed() < Duration::from_secs(2), "the menu"),
        }
        tries += 1;
        sleep(LOOK);
    };
    println!("caught at try {tries}, after {:?}", started.elapsed());
    menu.close();
    assert!(!is_seen(shown));

    // Something it shows instead: back in its place as well.
    app.next(9);
    let started = Instant::now();
    let Answer::Own(shown, what) = ask(&app.icon, AT)? else {
        panic!("no menu at all");
    };
    println!("its own was noticed in {:?}: {what}", started.elapsed());
    assert_eq!(shown, app.icon.window().0 as isize);
    let moved = Instant::now();
    loop {
        // SAFETY: A read-only question about it.
        unsafe { GetWindowRect(app.icon.window(), &mut rect)? };
        if (rect.left, rect.top) == AT {
            break;
        }
        assert!(moved.elapsed() < Duration::from_secs(1), "{rect:?}");
        sleep(LOOK);
    }
    assert!(is_seen(shown));
    Ok(())
}

#[test]
#[ignore = "starts a stand-in app on a desktop that is not shown"]
fn native_rows_an_app_draws_should_be_read_if_they_have_names() -> windows::core::Result<()> {
    let app = App::start("named")?;
    app.next(3);
    let Answer::Menu(rows) = ask(&app.icon, AT)? else {
        panic!("not read");
    };
    assert_eq!(rows[0], choice("Hide for now", false, true));
    assert_eq!(rows[1], choice("&Open Tést App\tCtrl+O", false, true));
    assert!(app.choose(&[0], &["Hide for now"])?);
    assert_eq!(app.last(), 16);
    Ok(())
}

/// How long the app's own menu could have been seen, looking all the time.
#[test]
#[ignore = "starts a stand-in app on a desktop that is not shown"]
fn native_menu_should_not_be_seen() -> windows::core::Result<()> {
    let app = App::start("unseen")?;
    let done = Arc::new(AtomicBool::new(false));
    let seen = Arc::new(Mutex::new(Vec::new()));
    let desktop = format!("muelle-unseen-{}", std::process::id());
    let watcher = std::thread::spawn({
        let (icon, done, seen) = (app.icon.clone(), done.clone(), seen.clone());
        move || {
            let _desk = Desk::enter(&desktop).expect("the desktop");
            let mut since: Option<Instant> = None;
            while !done.load(Ordering::Relaxed) {
                let shows = menus_of(&icon).any(shows);
                match (shows, since) {
                    (true, None) => since = Some(Instant::now()),
                    (false, Some(start)) => {
                        seen.lock().expect("the times").push(start.elapsed());
                        since = None;
                    }
                    _ => {}
                }
            }
        }
    });
    for _ in 0..25 {
        ask(&app.icon, AT)?;
        app.next(0);
        assert!(app.choose(&[2, 0], &["Audio device", "Speakers"])?);
        assert_eq!(app.last(), 21);
        app.next(0);
    }
    done.store(true, Ordering::Relaxed);
    watcher.join().expect("the watcher");
    let mut seen = seen.lock().expect("the times").clone();
    seen.sort();
    let long = seen.iter().filter(|took| took.as_millis() >= 2).count();
    println!(
        "{} of 50 could be seen, {long} for 2 ms or more: {seen:?}",
        seen.len()
    );
    let longest = seen.last().copied().unwrap_or_default();
    assert!(longest < Duration::from_millis(16), "{longest:?}");
    Ok(())
}

fn shows(window: HWND) -> bool {
    let (mut alpha, mut flags) = (255, LAYERED_WINDOW_ATTRIBUTES_FLAGS(0));
    let mut rect = RECT::default();
    // SAFETY: Read-only questions with valid outputs.
    unsafe {
        let layered = GetWindowLongPtrW(window, GWL_EXSTYLE) & WS_EX_LAYERED.0 as isize != 0;
        let known =
            GetLayeredWindowAttributes(window, None, Some(&mut alpha), Some(&mut flags)).is_ok();
        IsWindowVisible(window).as_bool()
            && GetWindowRect(window, &mut rect).is_ok()
            && rect.left > -20_000
            // Without its attributes, Windows does not draw it at all.
            && !(layered && (!known || alpha == 0))
    }
}

#[test]
fn a_row_should_be_found_by_its_name_when_it_has_moved() {
    let rows = [
        choice("New", false, true),
        choice("Open", false, true),
        Row::Divider,
        choice("Twice", false, true),
        choice("Twice", false, true),
    ];
    assert_eq!(place(&rows, 1, "Open"), Some(1));
    assert_eq!(place(&rows, 0, "Open"), Some(1));
    assert_eq!(place(&rows, 40, "New"), Some(0));
    assert_eq!(place(&rows, 4, "Twice"), Some(4));
    // Two with the same name, and neither where it was: better none.
    assert_eq!(place(&rows, 0, "Twice"), None);
    assert_eq!(place(&rows, 2, "Gone"), None);
}
