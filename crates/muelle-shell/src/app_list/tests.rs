use super::*;
use windows::Win32::System::Com::{COINIT_APARTMENTTHREADED, CoInitializeEx};

fn app(name: &str, identity: &str, target: &str, arguments: &str) -> Listed {
    Listed {
        name: name.into(),
        identity: identity.into(),
        target: (!target.is_empty()).then(|| target.into()),
        arguments: arguments.into(),
        folder: None,
    }
}

fn read_one(app: Listed) -> Option<Installed> {
    installed(app, |path| !path.starts_with(r"C:\Gone"))
}

#[test]
fn an_app_should_be_the_same_one_as_in_the_dock() {
    let store = app(
        "Calculator",
        "Microsoft.WindowsCalculator_8wekyb3d8bbwe!App",
        "",
        "",
    );
    let store = read_one(store).map(|app| app.id);
    let id = r"shell:AppsFolder\Microsoft.WindowsCalculator_8wekyb3d8bbwe!App";
    assert_eq!(store.as_deref(), Some(id));
    // Something to say to a program makes it another app than the program.
    let prompt = app(
        "Build Prompt",
        "Prompt.1",
        r"C:\Windows\System32\cmd.exe",
        "/k build",
    );
    let prompt = read_one(prompt);
    assert_eq!(
        prompt.as_ref().map(|app| app.id.as_str()),
        Some(r"shell:AppsFolder\Prompt.1")
    );
    assert_eq!(
        prompt.map(|app| app.program).as_deref(),
        Some(r"c:\windows\system32\cmd.exe")
    );
}

#[test]
fn a_store_app_without_its_folder_should_be_left_out() {
    let mut game = app("Paper", "Paper_1!App", "", "");
    assert!(!game.is_gone());
    game.folder = Some(env::temp_dir().to_string_lossy().into_owned());
    assert!(!game.is_gone());
    game.folder = Some(r"C:\Gone\Paper_1".into());
    assert!(game.is_gone());
    assert!(app("Microsoft Edge", OLD_EDGE, "", "").is_gone());
}

#[test]
fn what_is_no_app_should_be_set_aside() {
    for (name, target) in [
        ("Uninstall Paper", r"C:\Paper\u.exe"),
        ("Paper User Manual", r"C:\Paper\paper.exe"),
        ("Paper Help", r"C:\Paper\paper.exe"),
        ("Paper", r"C:\Paper\guide.PDF"),
        ("Remove Paper", r"C:\Paper\unins000.exe"),
    ] {
        let one = read_one(app(name, "Paper.1", target, ""));
        assert_eq!(one.map(|app| app.aside), Some(true), "{name} {target}");
    }
    let msi = app(
        "Take Paper away",
        "P",
        r"C:\Windows\System32\msiexec.exe",
        "/X{12-34}",
    );
    assert_eq!(read_one(msi).map(|app| app.aside), Some(true));
    // These only sound like it.
    for name in ["Helpdesk", "Manual Camera", "Readiris", "Docs"] {
        let one = read_one(app(name, "A.1", "", ""));
        assert_eq!(one.map(|app| app.aside), Some(false), "{name}");
    }
}

#[test]
fn links_and_what_is_gone_should_be_left_out() {
    assert_eq!(read_one(app("Paper", "P", r"C:\Gone\paper.exe", "")), None);
    assert_eq!(
        read_one(app("Paper", "P", "https://example.com/", "")),
        None
    );
    assert_eq!(read_one(app("Paper", "http://example.com", "", "")), None);
}

#[test]
fn a_game_should_be_opened_by_its_launcher() {
    let game = read_one(app("Space Game", "x", "steam://rungameid/12", ""));
    assert_eq!(
        game.map(|app| app.id).as_deref(),
        Some("steam://rungameid/12")
    );
    let game = read_one(app("Space Game", "steam://rungameid/12", "", ""));
    assert_eq!(
        game.map(|app| app.program).as_deref(),
        Some("steam://rungameid/12")
    );
}

#[test]
fn what_an_updater_starts_should_be_known() {
    assert_eq!(
        started_by("--processStart Chat.exe").as_deref(),
        Some("chat.exe")
    );
    assert_eq!(
        started_by("--processStart \"My Chat.exe\"").as_deref(),
        Some("my chat.exe")
    );
    assert_eq!(
        started_by("--processStart=\"Chat.exe\" --a").as_deref(),
        Some("chat.exe")
    );
    assert_eq!(started_by("--silent"), None);
}

#[test]
fn each_app_should_be_there_once_by_name() {
    let one = |id: &str, name: &str| Installed {
        id: id.into(),
        name: name.into(),
        identity: String::new(),
        program: String::new(),
        started: None,
        added: 0,
        aside: false,
    };
    let apps = in_order(vec![
        one("b", "paper (x64)"),
        one("a", "Zebra"),
        one("b", "Paper"),
        one("c", "apple"),
    ]);
    let names: Vec<&str> = apps.iter().map(|app| app.name.as_str()).collect();
    assert_eq!(names, ["apple", "Paper", "Zebra"]);
}

/// Counts, or with `MUELLE_APPS=<file>` everything, written there.
#[test]
#[ignore = "reads the apps of this PC"]
fn native_apps_of_this_pc() {
    // SAFETY: A thread of the test's own, which ends with it.
    let _ = unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) };
    let started = std::time::Instant::now();
    let (all, apps) = (listed().len(), read());
    let took = started.elapsed();
    let count = |is: fn(&Installed) -> bool| apps.iter().filter(|app| is(app)).count();
    println!(
        "{all} listed in {took:?}: {} apps ({} programs, {} from the Store, {} dated), {} aside",
        count(|app| !app.aside),
        count(|app| app.id == app.program),
        count(|app| app.program.is_empty()),
        count(|app| app.added > 0),
        count(|app| app.aside),
    );
    if let Some(file) = env::var_os("MUELLE_APPS") {
        let lines: Vec<String> = apps
            .iter()
            .map(|app| {
                let group = muelle_core::apps::guess(&app.name, &app.program);
                let Installed {
                    id,
                    name,
                    program,
                    started,
                    added,
                    aside,
                    ..
                } = app;
                format!("{group:?}\t{name}\t{id}\t{program}\t{started:?}\t{added}\t{aside}")
            })
            .collect();
        assert!(fs::write(file, lines.join("\n")).is_ok());
    }
    assert!(!apps.is_empty());
}

/// Which apps of this PC have a blank page or a tiny picture for an icon.
#[test]
#[ignore = "prints the apps of this PC; for the owner's own screen"]
fn native_icons_of_this_pc() {
    // SAFETY: A thread of the test's own.
    let _ = unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) };
    let cache = crate::icon_cache::IconCache::default();
    let mut same = std::collections::HashMap::<Vec<u8>, Vec<String>>::new();
    for app in read().into_iter().filter(|app| !app.aside) {
        let told = format!("{} | {} | {}", app.name, app.id, app.program);
        let Ok(icon) = cache.small(&app.id, 56) else {
            println!("none: {told}");
            continue;
        };
        let side = icon.width as usize;
        let seen = (0..side * side).filter(|at| icon.bgra[at * 4 + 3] > 24);
        let (mut least, mut most) = (side, 0);
        for at in seen {
            least = least.min(at % side).min(at / side);
            most = most.max(at % side).max(at / side);
        }
        if most < least || most - least < side / 2 {
            println!("tiny ({least}-{most}): {told}");
        }
        same.entry(icon.bgra).or_default().push(told);
    }
    let mut same: Vec<_> = same.into_values().filter(|apps| apps.len() > 2).collect();
    same.sort_by_key(|apps| std::cmp::Reverse(apps.len()));
    for apps in same {
        println!("== {} the same", apps.len());
        for app in apps {
            println!("   {app}");
        }
    }
}
