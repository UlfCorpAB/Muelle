//! What Windows' index says, made fit to be shown: which words to ask for,
//! where a file is, whose it is, and the place where a word stands in it.
use std::{fs::File, io::Read, os::windows::fs::MetadataExt, path::Path};

/// The kinds of files that people make and keep. Sound samples are not among
/// them, nor what programs are made of: there are thousands of those.
pub const DOCUMENTS: &[&str] = &[
    // Text, tables, slides.
    "txt", "md", "rtf", "pdf", "doc", "docx", "docm", "odt", "xls", "xlsx", "xlsm", "csv", "ods",
    "ppt", "pptx", "odp", "epub", "pages", "numbers", "key", "one", "html", "htm", "eml", "srt",
    // Pictures and drawings.
    "png", "jpg", "jpeg", "gif", "webp", "bmp", "tif", "tiff", "heic", "svg", "psd", "psb", "ai",
    "eps", "kra", "clip", "afphoto", "afdesign", "indd", "xd", "fig",
    // Films and finished music, and what they are made with.
    "mp4", "mov", "mkv", "avi", "webm", "wmv", "mp3", "m4a", "ogg", "opus", "flp", "als", "cpr",
    "ptx", "rpp", "song", "logicx", "mid", "midi", "mscz", "veg", "prproj", "aep", "drp",
    // Models, archives, calendars.
    "blend", "stl", "step", "stp", "3mf", "obj", "f3d", "dwg", "dxf", "skp", "zip", "rar", "7z",
    "iso", "ics", "vcf",
];

/// Folders that programs fill, whatever is in them.
const WORKINGS: &[&str] = &[
    "appdata",
    "program files",
    "program files (x86)",
    "programdata",
    "windows",
    "node_modules",
    "site-packages",
    "dist-packages",
    "__pycache__",
    "steamapps",
    "target",
    "venv",
];

/// The words that were typed, as the index has them: only letters and digits,
/// so that nothing else reaches the question.
pub fn words_of(typed: &str) -> Vec<String> {
    typed
        .split(|sign: char| !sign.is_alphanumeric())
        .filter(|word| !word.is_empty())
        .take(8)
        .map(str::to_lowercase)
        .collect()
}

/// `file:C:/Users/…` as a path.
pub fn path_of(address: &str) -> Option<String> {
    let path = address.strip_prefix("file:")?.trim_start_matches("///");
    (path.len() > 3).then(|| path.replace('/', "\\"))
}

/// Whether it belongs to a program rather than to a person. In lower case.
pub fn is_workings(path: &str) -> bool {
    let mut folders = path.split('\\').skip(1).peekable();
    while let Some(folder) = folders.next() {
        let is_last = folders.peek().is_none();
        // A file may begin with a dot; a folder that does is a program's.
        if !is_last && (folder.starts_with(['.', '$']) || WORKINGS.contains(&folder)) {
            return true;
        }
    }
    path.ends_with("\\desktop.ini") || path.ends_with("\\thumbs.db")
}

/// Plain text, which can be read here.
pub fn is_document_words(path: &str) -> bool {
    let ending = Path::new(path).extension();
    let ending = ending.map(|ending| ending.to_string_lossy().to_lowercase());
    ending.is_some_and(|ending| ["txt", "md", "csv", "srt"].contains(&ending.as_str()))
}

/// The first part of a text file; nothing of one that is only in the cloud,
/// which would be downloaded for it.
pub fn read_start(path: &str) -> Option<String> {
    const MOST: u64 = 64 * 1024;
    /// Offline, and to be fetched when it is opened or read.
    const ELSEWHERE: u32 = 0x1000 | 0x4_0000 | 0x40_0000;
    let about = std::fs::metadata(path).ok()?;
    if !about.is_file() || about.file_attributes() & ELSEWHERE != 0 {
        return None;
    }
    let mut bytes = Vec::new();
    File::open(path)
        .ok()?
        .take(MOST)
        .read_to_end(&mut bytes)
        .ok()?;
    Some(match bytes.as_slice() {
        [0xff, 0xfe, rest @ ..] => {
            let units = rest.as_chunks::<2>().0.iter();
            let units: Vec<u16> = units.map(|pair| u16::from_le_bytes(*pair)).collect();
            String::from_utf16_lossy(&units)
        }
        bytes => String::from_utf8_lossy(bytes).into_owned(),
    })
}

/// The words around the first one in `text` that one of `words` begins.
pub fn around(text: &str, words: &[String]) -> Option<String> {
    const BEFORE: usize = 4;
    const LONG: usize = 90;
    let parts: Vec<&str> = text.split_whitespace().collect();
    let begins = |part: &&str| {
        let lower = part.to_lowercase();
        let mut inner = lower.split(|sign: char| !sign.is_alphanumeric());
        inner.any(|inner| words.iter().any(|word| inner.starts_with(word)))
    };
    let at = parts.iter().position(begins)?;
    let mut place = String::new();
    for part in &parts[at.saturating_sub(BEFORE)..] {
        if place.chars().count() > LONG {
            break;
        }
        if !place.is_empty() {
            place.push(' ');
        }
        // One without a space in it may be a page long.
        place.extend(part.chars().filter(|sign| !sign.is_control()).take(LONG));
    }
    Some(place)
}
