//! Real menus, on a desktop of their own that is never shown: nothing pops up
//! over what the user is doing, and no keys or clicks are sent to anyone.
use super::super::{
    Picture, Sign,
    sheet::{ROOM, Row},
};
use super::*;
use crate::{
    appearance::Material,
    gfx::{
        lock_clock::private_gfx,
        trial::{keep, picture_of, pump},
    },
};
use windows::Win32::{
    Foundation::GENERIC_ALL,
    System::StationsAndDesktops::{
        CloseDesktop, CreateDesktopW, DESKTOP_CONTROL_FLAGS, HDESK, SetThreadDesktop,
    },
    UI::Input::KeyboardAndMouse::VIRTUAL_KEY,
};

/// This thread's windows are on it for as long as it lives.
struct Unseen(HDESK);

impl Unseen {
    fn new() -> Result<Self> {
        // SAFETY: A desktop of our own, for a thread without windows.
        unsafe {
            let name = windows::core::HSTRING::from(format!("muelle-{}", std::process::id()));
            let desk = CreateDesktopW(
                &name,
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

impl Drop for Unseen {
    fn drop(&mut self) {
        // SAFETY: Ours; Windows keeps it until this thread is done with it.
        let _ = unsafe { CloseDesktop(self.0) };
    }
}

fn look(light: bool, glass: bool) -> Look {
    Look {
        material: Material::Frosted,
        light,
        glass,
        transparency: 50,
    }
}

fn row(command: u32, label: &str, checked: bool, enabled: bool, sign: Option<Sign>) -> MenuItem {
    MenuItem::Action {
        command,
        label: label.into(),
        checked,
        enabled,
        icon: sign.map(Picture::Sign),
    }
}

/// The dock's own menu, as it is.
fn dock_menu() -> Vec<MenuItem> {
    vec![
        MenuItem::signed(1, "Turn &Hiding Off", Sign::Hiding),
        MenuItem::signed(2, "Show &Desktop", Sign::Desktop),
        MenuItem::Separator,
        MenuItem::signed(3, "&Task Manager", Sign::Tasks),
        MenuItem::signed(4, "Taskbar Settings…", Sign::Sliders),
        MenuItem::Separator,
        MenuItem::signed(5, "Muelle &Settings…", Sign::Gear),
        MenuItem::Separator,
        MenuItem::signed(6, "&Quit Muelle", Sign::Power),
    ]
}

/// An app's: a jump list, windows and every symbol there is.
fn app_menu() -> Vec<MenuItem> {
    vec![
        MenuItem::Header("Recent".into()),
        row(1, "Paper Boats 4.flp", false, true, None),
        row(2, "Night Ferry.flp", false, true, None),
        MenuItem::Separator,
        MenuItem::signed(3, "Paper Boats 4 - FL Studio", Sign::Window),
        MenuItem::Separator,
        MenuItem::signed(4, "New Window", Sign::NewWindow),
        row(5, "&Keep in Dock", true, true, Some(Sign::Pin)),
        MenuItem::signed(6, "Run as Administrator", Sign::Shield),
        MenuItem::signed(7, "Show in File Explorer", Sign::Folder),
        MenuItem::signed(8, "Change Icon…", Sign::Picture),
        MenuItem::signed(9, "Restore Original Icon", Sign::Undo),
        MenuItem::Separator,
        MenuItem::signed(10, "Quit", Sign::Quit),
        row(11, "End Task", false, false, Some(Sign::Stop)),
    ]
}

/// What is left of the symbols.
fn other_menu() -> Vec<MenuItem> {
    vec![
        MenuItem::signed(1, "Open", Sign::Open),
        MenuItem::signed(2, "Ungroup", Sign::Apart),
        MenuItem::signed(3, "Move Window to This Screen", Sign::ToScreen),
        MenuItem::signed(4, "Close Window", Sign::CloseWindow),
        MenuItem::signed(5, "Remove from Dock", Sign::Remove),
        MenuItem::signed(6, "Empty Recycle Bin", Sign::Bin),
    ]
}

/// An app's in the start menu.
fn start_menu() -> Vec<MenuItem> {
    vec![
        MenuItem::signed(1, "&Open", Sign::Open),
        row(2, "&Keep in Dock", true, true, Some(Sign::Pin)),
        MenuItem::Separator,
        MenuItem::signed(3, "Change &Icon…", Sign::Picture),
        MenuItem::signed(4, "Res&tore Original Icon", Sign::Undo),
        MenuItem::Submenu {
            label: "Move to &Group".into(),
            enabled: true,
            items: groups_menu(),
        },
        MenuItem::Separator,
        MenuItem::signed(5, "&Hide from the Start Menu", Sign::Remove),
    ]
}

/// Its groups, with a tick at its own.
fn groups_menu() -> Vec<MenuItem> {
    vec![
        row(71, "Music", false, true, None),
        row(72, "Creativity", true, true, None),
        row(73, "Games", false, true, None),
    ]
}

/// One of a tray app's, which has no symbols.
fn tray_menu() -> Vec<MenuItem> {
    vec![
        row(1, "&Open\tCtrl+O", false, true, None),
        row(2, "Start with &Windows", true, true, None),
        MenuItem::Submenu {
            label: "Audio &device".into(),
            enabled: true,
            items: vec![
                row(21, "Speakers", true, true, None),
                row(22, "Headphones", false, true, None),
            ],
        },
        row(3, "Check for updates", false, false, None),
        MenuItem::Separator,
        row(4, "&Quit", false, true, None),
    ]
}

/// What a person does with an open menu, in the order given.
enum Act {
    Key(VIRTUAL_KEY),
    Letter(char),
    /// The pointer goes to a height on the first menu, in logical pixels, and
    /// clicks there.
    Click(f32),
    ClickOutside,
}

/// The menu for `items`, with `acts` done to it: what is chosen.
fn chosen(gfx: &Gfx, style: MenuStyle, items: &[MenuItem], acts: &[Act]) -> Result<Option<u32>> {
    let popup = Popup::open(
        gfx,
        HWND::default(),
        items,
        POINT { x: 600, y: 300 },
        look(false, true),
        style,
        Placement::Pointer,
    )?;
    let hwnd = popup.hwnd();
    let post = |message, w: usize, l: isize| {
        // SAFETY: Our own window.
        unsafe { PostMessageW(Some(hwnd), message, WPARAM(w), LPARAM(l)) }
    };
    for act in acts {
        match act {
            Act::Key(key) => post(WM_KEYDOWN, key.0.into(), 0)?,
            Act::Letter(letter) => post(WM_KEYDOWN, letter.to_ascii_uppercase() as usize, 0)?,
            Act::Click(height) => {
                let x = popup.px(ROOM.0 + 40.0);
                let y = popup.px(ROOM.1 + height);
                let at = ((y << 16) | x) as isize;
                post(WM_MOUSEMOVE, 0, at)?;
                post(WM_LBUTTONDOWN, 1, at)?;
                post(WM_LBUTTONUP, 0, at)?;
            }
            Act::ClickOutside => post(WM_LBUTTONDOWN, 1, 0)?,
        }
    }
    // Whatever was done, a menu that is still open goes.
    post(WM_CANCELMODE, 0, 0)?;
    Ok(popup.run())
}

#[test]
#[ignore = "opens menus on a desktop that is not shown"]
fn native_keys_should_choose_rows_and_open_submenus() -> Result<()> {
    use Act::Key;
    let _desk = Unseen::new()?;
    let (_queue, gfx) = private_gfx()?;
    let menu = tray_menu();
    let mac = |acts: &[Act]| chosen(&gfx, MenuStyle::Mac, &menu, acts);
    assert_eq!(mac(&[Key(VK_DOWN), Key(VK_RETURN)])?, Some(1));
    // Up from nothing is the last one; the greyed one is skipped.
    assert_eq!(mac(&[Key(VK_UP), Key(VK_RETURN)])?, Some(4));
    assert_eq!(
        mac(&[Key(VK_END), Key(VK_UP), Key(VK_UP), Key(VK_RETURN)])?,
        Some(2)
    );
    assert_eq!(mac(&[Act::Letter('q')])?, Some(4));
    // Into the submenu, and its second row.
    let into = [Key(VK_DOWN), Key(VK_DOWN), Key(VK_DOWN), Key(VK_RIGHT)];
    let then = |more: Vec<Act>| {
        let mut acts = vec![Key(VK_DOWN), Key(VK_DOWN), Key(VK_DOWN), Key(VK_RIGHT)];
        acts.extend(more);
        mac(&acts)
    };
    assert_eq!(mac(&into)?, None);
    assert_eq!(then(vec![Key(VK_RETURN)])?, Some(21));
    assert_eq!(then(vec![Key(VK_DOWN), Key(VK_RETURN)])?, Some(22));
    // Out of it, and on to the next row below.
    let out = vec![Key(VK_LEFT), Key(VK_DOWN), Key(VK_RETURN)];
    assert_eq!(then(out)?, Some(4));
    assert_eq!(
        then(vec![Key(VK_ESCAPE), Key(VK_ESCAPE), Act::Letter('q')])?,
        None
    );
    Ok(())
}

#[test]
#[ignore = "opens menus on a desktop that is not shown"]
fn native_clicks_should_choose_what_is_under_them() -> Result<()> {
    let _desk = Unseen::new()?;
    let (_queue, gfx) = private_gfx()?;
    let menu = dock_menu();
    let phone = |acts: &[Act]| chosen(&gfx, MenuStyle::Phone, &menu, acts);
    assert_eq!(phone(&[Act::Click(19.0)])?, Some(1));
    assert_eq!(phone(&[Act::Click(38.0 + 19.0)])?, Some(2));
    // A divider is not a choice; the menu stays for the next click.
    let divider = 2.0 * 38.0 + 1.5;
    assert_eq!(phone(&[Act::Click(divider)])?, None);
    assert_eq!(phone(&[Act::Click(divider), Act::Click(19.0)])?, Some(1));
    assert_eq!(phone(&[Act::ClickOutside, Act::Click(19.0)])?, None);
    Ok(())
}

/// `MUELLE_MENU_FRAMES`: a folder for a picture of every menu, dark and light.
#[test]
#[ignore = "shows windows past the edge of the displays"]
fn native_menus_should_look_right_in_both_styles() -> Result<()> {
    let folder = std::env::var_os("MUELLE_MENU_FRAMES").map(std::path::PathBuf::from);
    let (_queue, gfx) = private_gfx()?;
    let menus = [
        ("dock", MenuStyle::Phone, dock_menu(), Some(3)),
        ("app", MenuStyle::Phone, app_menu(), Some(7)),
        ("other", MenuStyle::Phone, other_menu(), None),
        ("start", MenuStyle::Phone, start_menu(), Some(5)),
        ("groups", MenuStyle::Phone, groups_menu(), Some(1)),
        ("tray", MenuStyle::Mac, tray_menu(), Some(1)),
        ("dock-as-mac", MenuStyle::Mac, dock_menu(), Some(3)),
    ];
    for (name, style, items, hot) in menus {
        for (light, scale) in [(false, 1.0), (true, 1.0), (false, 2.0), (true, 2.0)] {
            let mut sheet = Sheet::new(&gfx, &items, style, look(light, false), scale, 2000.0)?;
            sheet.set_hot(hot)?;
            let px = |v: f32| (v * scale).round() as i32;
            let (width, height) = (
                sheet.width as i32 + px(2.0 * ROOM.0),
                sheet.height as i32 + px(ROOM.1 + ROOM.2),
            );
            let window = Window::new(&gfx)?;
            window.target.SetRoot(&sheet.root)?;
            let flags = SWP_NOACTIVATE | SWP_SHOWWINDOW;
            // SAFETY: Our own window.
            unsafe { SetWindowPos(window.hwnd, None, 20_000, 100, width, height, flags)? };
            pump(Duration::from_millis(250));
            let pixels = picture_of(window.hwnd, width, height)?;
            let at = |x: i32, y: i32| {
                let index = ((y * width + x) * 4) as usize;
                [pixels[index + 2], pixels[index + 1], pixels[index]]
            };
            if let Some(folder) = &folder {
                let kind = if light { "light" } else { "dark" };
                let file = folder.join(format!("{name}-{kind}-{scale}.bgra"));
                keep(&file, width, height, &pixels)?;
            }
            // The highlight is on its row and nowhere else.
            let Some(hot) = hot else { continue };
            let lit = &sheet.rows[hot];
            let y = |top: f32| px(ROOM.1) + top as i32;
            let x = px(ROOM.0) + sheet.width as i32 / 2 + px(70.0);
            let middle = at(x, y(lit.top + lit.height / 2.0));
            let plain = at(x, y(sheet.rows[0].top + sheet.rows[0].height / 2.0));
            anyhow::ensure!(middle != plain, "{name}: no highlight, {middle:?}");
            // The hairlines at the menu's side are the same as by the next row.
            for x in px(ROOM.0)..px(ROOM.0 + 2.0) {
                let beside = |row: &Row| at(x, y(row.top + row.height / 2.0));
                assert_eq!(beside(lit), beside(&sheet.rows[hot - 1]), "{name}: {x}");
            }
            if style == MenuStyle::Mac {
                assert_eq!(middle, [10, 132, 255], "{name}, light {light}");
            }
        }
    }
    Ok(())
}

/// From being asked for to being on the screen, less the display's own next
/// frame.
#[test]
#[ignore = "measures time, on a desktop that is not shown"]
fn native_menus_should_open_at_once() -> Result<()> {
    let _desk = Unseen::new()?;
    let (_queue, gfx) = private_gfx()?;
    for (name, style, items) in [
        ("dock", MenuStyle::Phone, dock_menu()),
        ("app", MenuStyle::Phone, app_menu()),
        ("tray", MenuStyle::Mac, tray_menu()),
    ] {
        for light in [false, true] {
            let mut took = Vec::new();
            for _ in 0..20 {
                let started = Instant::now();
                let popup = Popup::open(
                    &gfx,
                    HWND::default(),
                    &items,
                    POINT { x: 600, y: 300 },
                    look(light, true),
                    style,
                    Placement::Pointer,
                )?;
                took.push(started.elapsed());
                popup.close();
            }
            let first = took[0];
            took.sort();
            println!(
                "{name}, light {light}: first {first:?}, usually {:?}, at most {:?}",
                took[10], took[19]
            );
            assert!(
                took[10] < Duration::from_millis(16),
                "{name}: {:?}",
                took[10]
            );
        }
    }
    Ok(())
}
