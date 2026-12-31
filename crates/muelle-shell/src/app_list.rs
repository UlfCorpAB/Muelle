//! The apps installed on this PC, as Windows' own Start lists them, without
//! web links, folders and shortcuts to programs that are gone. What only
//! comes with an app, as its manual and its uninstaller, is marked.

use std::{
    collections::HashMap,
    env, fs,
    path::{Path, PathBuf},
    time::{SystemTime, UNIX_EPOCH},
};

use muelle_core::apps::GAME_ADDRESSES;
use windows::{
    Win32::{
        Storage::EnhancedStorage::{
            PKEY_AppUserModel_ID, PKEY_Link_Arguments, PKEY_Link_TargetParsingPath,
        },
        UI::Shell::{
            BHID_EnumItems, FOLDERID_AppsFolder, IEnumShellItems, IShellItem, IShellItem2,
            KF_FLAG_DEFAULT, SHGetKnownFolderItem, SIGDN_NORMALDISPLAY,
        },
    },
    core::Interface,
};

use crate::{
    icons::PACKAGE_FOLDER,
    pins,
    tracker::{APPS_FOLDER, is_program, normalize_id},
};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Installed {
    /// What opens it, written as the dock writes its apps where it can be:
    /// then its windows, its pin and its chosen icon are the same app's.
    pub id: String,
    pub name: String,
    /// What Windows calls it (`AppUserModelID`), in lower case.
    pub identity: String,
    /// The program behind it, in lower case, or the address of a game that
    /// its launcher starts; empty for a Store app.
    pub program: String,
    /// What its launcher is told to start ("discord.exe"), in lower case.
    pub started: Option<String>,
    /// When its shortcut was made, in seconds since 1970; 0 if not known.
    pub added: u64,
    /// A manual, an uninstaller and the like: only there for who types its
    /// whole name.
    pub aside: bool,
}

/// An app as Windows lists it.
#[derive(Clone, Debug, Default)]
struct Listed {
    name: String,
    /// Its identity (`AppUserModelID`), which opens it too.
    identity: String,
    target: Option<String>,
    arguments: String,
    /// The folder of a Store app.
    folder: Option<String>,
}

impl Listed {
    /// Windows goes on listing a Store app whose drive is gone, and here and
    /// there its old browser, which opens nothing any more.
    fn is_gone(&self) -> bool {
        let folder = self.folder.as_deref().map(Path::new);
        self.identity.eq_ignore_ascii_case(OLD_EDGE)
            || folder.is_some_and(|folder| matches!(folder.try_exists(), Ok(false)))
    }
}

/// Reads them all, in the order of their names. Takes a second or so: off the
/// dock's own thread.
///
/// Requires COM to be initialized on the calling thread.
#[must_use]
pub fn read() -> Vec<Installed> {
    let added = shortcuts_added();
    let there = listed().into_iter().filter(|app| !app.is_gone());
    let apps = there.filter_map(|app| {
        let mut app = installed(app, Path::is_file)?;
        if let Some(when) = added.get(&app.name.to_lowercase()) {
            app.added = *when;
        }
        Some(app)
    });
    in_order(apps.collect())
}

/// By name, each app once: two shortcuts to one program are one app, under
/// the shorter of their names.
fn in_order(mut apps: Vec<Installed>) -> Vec<Installed> {
    apps.sort_by_cached_key(|app| (app.id.clone(), app.name.chars().count(), app.name.clone()));
    apps.dedup_by(|next, first| next.id == first.id);
    apps.sort_by_cached_key(|app| (app.name.to_lowercase(), app.id.clone()));
    apps
}

fn installed(app: Listed, exists: impl Fn(&Path) -> bool) -> Option<Installed> {
    let name = app.name.trim();
    if name.is_empty() {
        return None;
    }
    let by_identity = format!("{APPS_FOLDER}{}", app.identity);
    let made = |id: String, program: String, aside: bool| Installed {
        id,
        name: name.to_owned(),
        identity: app.identity.to_lowercase(),
        program,
        started: started_by(&app.arguments),
        added: 0,
        aside: aside || is_no_app(name),
    };
    let target = app.target.as_deref().unwrap_or_default();
    // A link, which may be a game: its launcher opens it by an address.
    let address = if target.is_empty() {
        &app.identity
    } else {
        target
    };
    if let Some((kind, _)) = address.split_once("://") {
        let is_game = GAME_ADDRESSES.contains(&kind.to_lowercase().as_str());
        return is_game.then(|| made(address.to_owned(), address.to_lowercase(), false));
    }
    if target.is_empty() {
        return Some(made(by_identity, String::new(), false));
    }
    let path = Path::new(target);
    let on_a_drive = target.get(1..3) == Some(":\\");
    if on_a_drive && !exists(path) {
        return None;
    }
    let program = target.to_lowercase();
    let kind = Path::new(&program).extension();
    let is_document = kind.is_some_and(|kind| DOCUMENTS.iter().any(|document| kind == *document));
    let removes =
        UNINSTALLERS.iter().any(|end| program.ends_with(end)) || is_msi_removal(&app.arguments);
    // By its program only if that alone opens it: "Developer Command Prompt"
    // is `cmd.exe` with something to say to it.
    let alone = app.arguments.trim().is_empty() && is_program(target);
    let id = if app.identity == EXPLORER {
        explorer()
    } else if alone && !pins::is_separate_app(&app.identity, target) {
        normalize_id(target)
    } else {
        by_identity
    };
    Some(made(id, program, is_document || removes))
}

/// `Update.exe --processStart Discord.exe`, as many apps are opened that
/// update themselves.
fn started_by(arguments: &str) -> Option<String> {
    let (_, after) = arguments.split_once("--processStart")?;
    let after = after.trim_start_matches(['=', ' ']);
    let program = match after.strip_prefix('"') {
        Some(quoted) => quoted.split('"').next(),
        None => after.split_whitespace().next(),
    };
    program
        .map(|program| program.trim_matches('"').to_lowercase())
        .filter(|program| is_program(program))
}

fn is_msi_removal(arguments: &str) -> bool {
    let arguments = arguments.to_lowercase();
    arguments.starts_with("/x{") || arguments.starts_with("/x {")
}

/// The dock's name for File Explorer.
fn explorer() -> String {
    let windows = env::var("WINDIR").unwrap_or_default();
    normalize_id(&format!("{windows}\\explorer.exe"))
}

/// File Explorer is no program to Windows, but a place in the shell.
const EXPLORER: &str = "Microsoft.Windows.Explorer";
/// The browser that today's Edge took the place of.
const OLD_EDGE: &str = "Microsoft.MicrosoftEdge_8wekyb3d8bbwe!MicrosoftEdge";

const DOCUMENTS: [&str; 15] = [
    "txt", "htm", "html", "pdf", "url", "chm", "rtf", "md", "ini", "log", "doc", "docx", "hlp",
    "website", "xml",
];

const UNINSTALLERS: [&str; 5] = [
    "\\uninstall.exe",
    "\\uninst.exe",
    "\\unins000.exe",
    "\\uninstaller.exe",
    "\\unins001.exe",
];

/// Words that no app has in its name, but what comes with one does.
fn is_no_app(name: &str) -> bool {
    const ANYWHERE: [&str; 23] = [
        "uninstall",
        "user manual",
        "user guide",
        "user's guide",
        "reference manual",
        "readme",
        "read me",
        "documentation",
        "release notes",
        "what's new",
        "website",
        "web site",
        "homepage",
        "home page",
        "on the web",
        "license agreement",
        "changelog",
        "module docs",
        "report a problem",
        "error reporter",
        "crash reporter",
        "support center",
        "reset preferences",
    ];
    const AT_THE_END: [&str; 9] = [
        " help",
        " manual",
        " manuals",
        " license",
        " faq",
        " faqs",
        " docs",
        " reference",
        " (web)",
    ];
    const WHOLE: [&str; 7] = [
        "help",
        "manual",
        "license",
        "faq",
        "documentation",
        "manuals",
        "website",
    ];
    let name = name.to_lowercase().replace('\u{2019}', "'");
    ANYWHERE.iter().any(|words| name.contains(words))
        || AT_THE_END.iter().any(|words| name.ends_with(words))
        || WHOLE.contains(&name.as_str())
}

fn listed() -> Vec<Listed> {
    let mut found = Vec::new();
    // SAFETY: Reads items of a known folder; every pointer lives through its
    // call.
    unsafe {
        let Ok(folder) =
            SHGetKnownFolderItem::<IShellItem>(&FOLDERID_AppsFolder, KF_FLAG_DEFAULT, None)
        else {
            return found;
        };
        let Ok(items) = folder.BindToHandler::<_, IEnumShellItems>(None, &BHID_EnumItems) else {
            return found;
        };
        loop {
            let mut batch: [Option<IShellItem>; 16] = Default::default();
            let mut count = 0;
            let _ = items.Next(&mut batch, Some(&raw mut count));
            if count == 0 {
                return found;
            }
            found.extend(batch.into_iter().flatten().filter_map(|item| about(&item)));
        }
    }
}

/// # Safety
/// COM is initialized on this thread.
unsafe fn about(item: &IShellItem) -> Option<Listed> {
    // SAFETY: The caller's; what the shell allocates is freed by
    // `take_string`.
    unsafe {
        let name = pins::take_string(item.GetDisplayName(SIGDN_NORMALDISPLAY).ok()?)?;
        let item: IShellItem2 = item.cast().ok()?;
        let text = |key| {
            item.GetString(key)
                .ok()
                .and_then(|text| pins::take_string(text))
        };
        Some(Listed {
            name,
            identity: text(&PKEY_AppUserModel_ID)?,
            target: text(&PKEY_Link_TargetParsingPath),
            arguments: text(&PKEY_Link_Arguments).unwrap_or_default(),
            folder: text(&PACKAGE_FOLDER),
        })
    }
}

/// When each shortcut of the Start menu was made, by its name in lower case.
fn shortcuts_added() -> HashMap<String, u64> {
    let mut added = HashMap::new();
    for root in ["ProgramData", "APPDATA"] {
        if let Some(root) = env::var_os(root) {
            let folder = PathBuf::from(root).join("Microsoft\\Windows\\Start Menu\\Programs");
            walk(&folder, 0, &mut added);
        }
    }
    added
}

fn walk(folder: &Path, depth: usize, added: &mut HashMap<String, u64>) {
    for entry in fs::read_dir(folder).into_iter().flatten().flatten() {
        let Ok(about) = entry.metadata() else {
            continue;
        };
        let path = entry.path();
        if about.is_dir() {
            if depth < 6 {
                walk(&path, depth + 1, added);
            }
        } else if let Some(name) = path.file_stem()
            && let Ok(made) = about
                .created()
                .unwrap_or(SystemTime::UNIX_EPOCH)
                .duration_since(UNIX_EPOCH)
        {
            let name = name.to_string_lossy().to_lowercase();
            let when = added.entry(name).or_insert(u64::MAX);
            *when = (*when).min(made.as_secs());
        }
    }
}

#[cfg(test)]
#[path = "app_list/tests.rs"]
mod tests;
