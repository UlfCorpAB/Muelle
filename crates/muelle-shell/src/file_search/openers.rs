//! Which app opens a kind of file.
use std::{collections::HashMap, path::Path};
use windows::{
    Win32::UI::Shell::{
        ASSOCF_INIT_IGNOREUNKNOWN, ASSOCSTR, ASSOCSTR_APPID, ASSOCSTR_EXECUTABLE, AssocQueryStringW,
    },
    core::{HSTRING, PWSTR},
};

/// Programs that stand in for others: their icon would say nothing.
const STAND_INS: &[&str] = &["openwith.exe", "rundll32.exe", "dllhost.exe", "cmd.exe"];

/// Each kind is looked up once.
#[derive(Default)]
pub struct Openers {
    known: HashMap<String, Option<String>>,
}

impl Openers {
    /// The app that opens the file at `path`, by the dock's id. `path` in
    /// lower case.
    pub fn of(&mut self, path: &str) -> Option<String> {
        let ending = Path::new(path).extension()?.to_string_lossy();
        if let Some(known) = self.known.get(ending.as_ref()) {
            return known.clone();
        }
        let opener = opener(&format!(".{ending}"));
        self.known.insert(ending.into_owned(), opener.clone());
        opener
    }
}

fn opener(kind: &str) -> Option<String> {
    // A Store app has an identity with a "!" in it, and no program to open.
    if let Some(app) = told(kind, ASSOCSTR_APPID).filter(|app| app.contains('!')) {
        return Some(format!("shell:AppsFolder\\{app}"));
    }
    let program = told(kind, ASSOCSTR_EXECUTABLE)?.to_lowercase();
    let name = Path::new(&program).file_name()?.to_string_lossy();
    let is_app = Path::new(&program).is_absolute() && !STAND_INS.contains(&name.as_ref());
    is_app.then_some(program)
}

fn told(kind: &str, what: ASSOCSTR) -> Option<String> {
    let kind = HSTRING::from(kind);
    let mut text = [0u16; 1024];
    let mut length = text.len() as u32;
    // SAFETY: The buffer is as long as told, and lives through the call.
    let told = unsafe {
        AssocQueryStringW(
            ASSOCF_INIT_IGNOREUNKNOWN,
            what,
            &kind,
            None,
            Some(PWSTR(text.as_mut_ptr())),
            &raw mut length,
        )
    };
    told.ok().ok()?;
    let text = text.get(..(length as usize).checked_sub(1)?)?;
    let text = String::from_utf16_lossy(text);
    (!text.is_empty()).then_some(text)
}
