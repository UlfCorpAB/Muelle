//! The start menu's apps, as far as they can be sorted without Windows: which
//! group each belongs to, how much it is used, and which ones a few typed
//! letters mean.

/// What an app is for. In the order of the start menu's tabs.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Group {
    Music,
    Creativity,
    Games,
    Internet,
    Work,
    Tools,
}

impl Group {
    pub const ALL: [Self; 6] = [
        Self::Music,
        Self::Creativity,
        Self::Games,
        Self::Internet,
        Self::Work,
        Self::Tools,
    ];

    /// Its name where it is saved, which is the same for good.
    #[must_use]
    pub fn key(self) -> &'static str {
        match self {
            Self::Music => "music",
            Self::Creativity => "creativity",
            Self::Games => "games",
            Self::Internet => "internet",
            Self::Work => "work",
            Self::Tools => "tools",
        }
    }

    #[must_use]
    pub fn of_key(key: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|group| group.key() == key)
    }
}

/// Addresses that a game's shortcut opens in its launcher.
pub const GAME_ADDRESSES: [&str; 6] = [
    "steam",
    "com.epicgames.launcher",
    "uplay",
    "origin2",
    "goggalaxy",
    "battlenet",
];

/// Folders that tell what is in them, whatever it is called. `program` is
/// in lower case.
const FOLDERS: [(&str, Group); 23] = [
    ("\\steamapps\\", Group::Games),
    ("\\epic games\\", Group::Games),
    ("\\riot games\\", Group::Games),
    ("\\rockstar games\\", Group::Games),
    ("\\electronic arts\\", Group::Games),
    ("\\ubisoft\\", Group::Games),
    ("\\gog galaxy\\", Group::Games),
    ("\\overwolf\\", Group::Games),
    ("\\openra\\", Group::Games),
    ("\\roblox\\", Group::Games),
    ("\\native instruments\\", Group::Music),
    ("\\image-line\\", Group::Music),
    ("\\spectrasonics\\", Group::Music),
    ("\\vstplugins\\", Group::Music),
    ("\\vst3\\", Group::Music),
    ("\\steinberg\\", Group::Music),
    ("\\celemony\\", Group::Music),
    ("\\vb\\voicemeeter\\", Group::Music),
    ("\\ample sound\\", Group::Music),
    ("\\equalizerapo\\", Group::Music),
    ("\\blackmagic design\\", Group::Creativity),
    ("\\davinci resolve\\", Group::Creativity),
    ("\\adobe\\", Group::Creativity),
];

/// Words of well-known apps' names. A word counts only as a whole one:
/// "word" is not in "WordPad", nor "arma" in "Karma". The first that is
/// found decides, so what tells more comes first.
const NAMES: [(Group, &[&str]); 7] = [
    // Known by more words than one, which alone would mislead.
    (
        Group::Tools,
        &[
            "camera hub",
            "driver",
            "nvidia app",
            "afterburner",
            "visual studio installer",
            "game bar",
        ],
    ),
    (
        Group::Music,
        &[
            "ableton",
            "ample",
            "analog lab",
            "arturia",
            "audacity",
            "audition",
            "bitwig",
            "cubase",
            "cymatics",
            "daw",
            "dj",
            "eq",
            "equalizer",
            "expose",
            "fl studio",
            "garageband",
            "guitar",
            "itunes",
            "keyscape",
            "komplete",
            "kontakt",
            "lufs",
            "maschine",
            "mastering",
            "melodyne",
            "meter",
            "midi",
            "mixcraft",
            "mixxx",
            "music",
            "musescore",
            "native access",
            "neuralampmodeler",
            "omnisphere",
            "ozone",
            "piano",
            "pro tools",
            "reaktor",
            "reaper",
            "reason",
            "rekordbox",
            "samplitude",
            "score",
            "serato",
            "serum",
            "service center",
            "shazam",
            "sibelius",
            "sonos",
            "sonarworks",
            "soundcloud",
            "soundtoys",
            "splice",
            "spotify",
            "ssl usb",
            "studio one",
            "synth",
            "synthesia",
            "tidal",
            "traktor",
            "vital",
            "voicemeeter",
            "anthemscore",
            "drmeter",
            "waves central",
            "youtube music",
        ],
    ),
    (
        Group::Games,
        &[
            "a3launcher",
            "arma",
            "assassin's creed",
            "balatro",
            "battle.net",
            "battlefield",
            "call of duty",
            "civilization",
            "counter-strike",
            "crash bandicoot",
            "crewlink",
            "curseforge",
            "cyberpunk",
            "dark souls",
            "days to die",
            "dayz",
            "doom",
            "dota",
            "ea",
            "elden ring",
            "elder scrolls",
            "epic games",
            "fallout",
            "fortnite",
            "ftb",
            "game",
            "games",
            "geforce now",
            "gog",
            "grand theft auto",
            "gta",
            "half-life",
            "halo",
            "hollow knight",
            "league of legends",
            "minecraft",
            "modrinth",
            "moonlight",
            "oculus",
            "openra",
            "overwatch",
            "overwolf",
            "playnite",
            "portal",
            "r2modman",
            "rainbow six",
            "red alert",
            "resident evil",
            "riot client",
            "roblox",
            "rockstar",
            "skyrim",
            "stardew",
            "steam",
            "steamvr",
            "terraria",
            "the sims",
            "the witcher",
            "tiberian dawn",
            "ubisoft connect",
            "valheim",
            "valorant",
            "vrchat",
            "warcraft",
            "xbox",
            "dzlauncher",
            "dzsalauncher",
            "vengeance",
            "dune",
            "solitaire",
        ],
    ),
    (
        Group::Creativity,
        &[
            "3d builder",
            "affinity",
            "after effects",
            "aseprite",
            "autocad",
            "blender",
            "blockbench",
            "cad",
            "canva",
            "capcut",
            "cavalry",
            "cinema 4d",
            "clip studio",
            "clipchamp",
            "cura",
            "darktable",
            "davinci",
            "draw",
            "figma",
            "freecad",
            "fusion 360",
            "gimp",
            "godot",
            "houdini",
            "illustrator",
            "indesign",
            "inkscape",
            "inkview",
            "krita",
            "lightroom",
            "maya",
            "obs",
            "paint",
            "photo",
            "photos",
            "photoshop",
            "premiere",
            "print 3d",
            "prusaslicer",
            "pureref",
            "roblox studio",
            "sketchup",
            "solidcraft",
            "photocraft",
            "pdfcraft",
            "gridcraft",
            "artcraft",
            "substance",
            "unity",
            "unity hub",
            "unreal",
            "vegas",
            "wacom",
            "zbrush",
            "creatorcompanion",
        ],
    ),
    (
        Group::Internet,
        &[
            "anydesk",
            "arc",
            "brave",
            "browser",
            "chrome",
            "chatgpt",
            "claude",
            "copilot",
            "discord",
            "dropbox",
            "edge",
            "facebook",
            "filezilla",
            "firefox",
            "gemini",
            "google drive",
            "hamachi",
            "icloud",
            "instagram",
            "messenger",
            "netflix",
            "news",
            "onedrive",
            "opera",
            "parsec",
            "phone link",
            "plex",
            "proton vpn",
            "qbittorrent",
            "reddit",
            "remote desktop",
            "signal",
            "skype",
            "snapchat",
            "stremio",
            "teams",
            "teamspeak",
            "teamviewer",
            "telegram",
            "thunderbird",
            "tiktok",
            "tor",
            "twitch",
            "twitter",
            "utorrent",
            "µtorrent",
            "vivaldi",
            "vpn",
            "weather",
            "whatsapp",
            "wikipedia",
            "winscp",
            "youtube",
            "zoom",
        ],
    ),
    (
        Group::Work,
        &[
            "access",
            "acrobat",
            "android studio",
            "calendar",
            "clion",
            "code",
            "cursor",
            "evernote",
            "excel",
            "foxit",
            "git",
            "github",
            "gitkraken",
            "goodnotes",
            "intellij",
            "jira",
            "keynote",
            "libreoffice",
            "linear",
            "mail",
            "miro",
            "node.js",
            "notepad",
            "notepad++",
            "notepads",
            "notion",
            "obsidian",
            "onenote",
            "openoffice",
            "outlook",
            "pdf",
            "pdfelement",
            "pdfgear",
            "powerpoint",
            "power automate",
            "publisher",
            "pycharm",
            "python",
            "rider",
            "session desk",
            "slack",
            "sticky notes",
            "sublime text",
            "sumatrapdf",
            "to do",
            "todoist",
            "trello",
            "visio",
            "visual studio",
            "webstorm",
            "word",
            "wordpad",
            "xls",
            "digiexam",
            "idle",
            "journal",
            "calculator",
        ],
    ),
    (
        Group::Tools,
        &["terminal", "powershell", "command prompt", "registry"],
    ),
];

/// The group an app most likely belongs to. `program` is its path or its
/// address, in lower case. What cannot be told is a tool.
#[must_use]
pub fn guess(name: &str, program: &str) -> Group {
    if let Some((kind, _)) = program.split_once("://")
        && GAME_ADDRESSES.contains(&kind)
    {
        // Steam sells tools too: the ones known by name are theirs.
        return by_name(&fold(name)).unwrap_or(Group::Games);
    }
    // What comes with Windows, and what programmers' kits put in Start.
    if program.contains("\\windows\\") || program.contains("\\windows kits\\") {
        return Group::Tools;
    }
    let folder = FOLDERS.iter().find(|(part, _)| program.contains(part));
    folder
        .map(|(_, group)| *group)
        .or_else(|| by_name(&fold(name)))
        .unwrap_or(Group::Tools)
}

fn by_name(name: &str) -> Option<Group> {
    NAMES
        .iter()
        .find(|(_, words)| words.iter().any(|words| has_words(name, words)))
        .map(|(group, _)| *group)
}

/// Whether `words` stand in `name` with nothing else against them. A number
/// may follow: "Blender 4.3", "cs2".
fn has_words(name: &str, words: &str) -> bool {
    name.match_indices(words).any(|(at, _)| {
        let before = name[..at].chars().next_back();
        let after = name[at + words.len()..].chars().next();
        !before.is_some_and(char::is_alphanumeric) && !after.is_some_and(char::is_alphabetic)
    })
}

/// In lower case, and without the marks on European letters: "Émile" is
/// found by "emile".
#[must_use]
pub fn fold(text: &str) -> String {
    text.chars()
        .flat_map(char::to_lowercase)
        .map(|sign| match sign {
            'à'..='å' => 'a',
            'ç' => 'c',
            'è'..='ë' => 'e',
            'ì'..='ï' => 'i',
            'ñ' => 'n',
            'ò'..='ö' | 'ø' => 'o',
            'ù'..='ü' => 'u',
            'ý' | 'ÿ' => 'y',
            '\u{2019}' => '\'',
            sign => sign,
        })
        .collect()
}

/// How well a name answers to what was typed, best first.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Fit {
    /// It is the name.
    Whole,
    /// The name begins with it.
    Beginning,
    /// Each word typed begins a word of the name, or it is their initials.
    Words,
    /// It is somewhere in it.
    Within,
}

/// Both folded (see [`fold`]); `typed` without spaces around it.
#[must_use]
pub fn fit(name: &str, typed: &str) -> Option<Fit> {
    if typed.is_empty() {
        return None;
    }
    if name == typed {
        return Some(Fit::Whole);
    }
    if name.starts_with(typed) {
        return Some(Fit::Beginning);
    }
    let words: Vec<&str> = name
        .split(|sign: char| !sign.is_alphanumeric())
        .filter(|word| !word.is_empty())
        .collect();
    let letters = typed.chars().count();
    let mut left = words;
    if letters > 1 && begin(&left, typed) == Some(0)
        || typed.split_whitespace().all(|part| answer(&mut left, part))
    {
        return Some(Fit::Words);
    }
    // "photoshop" is one word to its maker and two to some; and one letter
    // is in nearly every name.
    let together = |text: &str| text.replace([' ', '-', '_', '.'], "");
    (letters > 1 && together(name).contains(&together(typed))).then_some(Fit::Within)
}

/// Takes the words out of `left` that `part` stands for: one it begins, or
/// some in a row whose initials it is ("vs" of "Visual Studio Code").
fn answer(left: &mut Vec<&str>, part: &str) -> bool {
    if let Some(at) = left.iter().position(|word| word.starts_with(part)) {
        left.remove(at);
        return true;
    }
    let count = part.chars().count();
    match begin(left, part) {
        Some(at) if count > 1 => {
            left.drain(at..at + count);
            true
        }
        _ => false,
    }
}

/// The first of the words in a row whose initials are `letters`.
fn begin(words: &[&str], letters: &str) -> Option<usize> {
    let count = letters.chars().count();
    words.windows(count.max(1)).position(|row| {
        let initials = row.iter().filter_map(|word| word.chars().next());
        initials.eq(letters.chars())
    })
}

/// How long until an app opened once counts for half of that.
const HALF_LIFE: f64 = 14.0 * 86_400.0;
/// Opened again this soon, it is the same time: a splash screen, a second
/// window, the start menu's own count and that of the window that came.
const SAME_TIME: u64 = 60;

/// How much an app is used: the times it was opened, the older ones for less.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Use {
    pub score: f64,
    /// When it was last opened, in seconds since 1970.
    pub at: u64,
}

impl Use {
    /// What is left of it at `now`.
    #[must_use]
    pub fn worth(self, now: u64) -> f64 {
        let since = now.saturating_sub(self.at) as f64;
        self.score * 0.5_f64.powf(since / HALF_LIFE)
    }

    /// It was opened; whether that counts.
    pub fn opened(&mut self, now: u64) -> bool {
        if self.score > 0.0 && now.abs_diff(self.at) < SAME_TIME {
            return false;
        }
        *self = Self {
            score: self.worth(now) + 1.0,
            at: now,
        };
        true
    }

    /// As good a start as Windows' own count can give: `times` in all, the
    /// last one at `at`. Hundreds of times over the years say little of now.
    #[must_use]
    pub fn from_count(times: u32, at: u64) -> Self {
        Self {
            score: f64::from(times).ln_1p(),
            at,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn apps_should_be_sorted_by_name_folder_and_launcher() {
        for (name, program, group) in [
            ("FL Studio 21", r"c:\il\fl64.exe", Group::Music),
            (
                "Kontakt 5",
                r"c:\x\native instruments\kontakt 5.exe",
                Group::Music,
            ),
            (
                "Some Synth",
                r"c:\programs\vstplugins\some.exe",
                Group::Music,
            ),
            ("Blender 4.3", r"c:\blender.exe", Group::Creativity),
            (
                "Adobe Photoshop 2021",
                r"c:\photoshop.exe",
                Group::Creativity,
            ),
            ("Space Pirates", "steam://rungameid/12", Group::Games),
            ("Blender", "steam://rungameid/365670", Group::Creativity),
            (
                "Space Pirates",
                r"d:\steamapps\common\space\space.exe",
                Group::Games,
            ),
            ("Firefox Nightly", r"c:\firefox.exe", Group::Internet),
            ("µTorrent", r"c:\utorrent.exe", Group::Internet),
            ("Word", "", Group::Work),
            ("Visual Studio Code", r"c:\code.exe", Group::Work),
            (
                "Event Viewer",
                r"c:\windows\system32\eventvwr.msc",
                Group::Tools,
            ),
            (
                "Developer Command Prompt",
                r"c:\windows\system32\cmd.exe",
                Group::Tools,
            ),
            ("Whatever This Is", r"c:\what.exe", Group::Tools),
        ] {
            assert_eq!(guess(name, program), group, "{name} {program}");
        }
    }

    #[test]
    fn a_word_should_count_only_as_a_whole_one() {
        assert!(has_words("fl studio 21", "fl studio"));
        assert!(has_words("steamvr2", "steamvr"));
        assert!(!has_words("karma", "arma"));
        assert!(!has_words("wordpress", "word"));
        assert!(!has_words("passwords", "word"));
        assert!(has_words("karma arma 3", "arma"), "the second one is");
    }

    #[test]
    fn typing_should_find_names_as_people_shorten_them() {
        let found = |name: &str, typed: &str| fit(&fold(name), &fold(typed));
        assert_eq!(found("Steam", "steam"), Some(Fit::Whole));
        assert_eq!(found("Steam", "st"), Some(Fit::Beginning));
        assert_eq!(found("FL Studio 21", "st"), Some(Fit::Words));
        assert_eq!(found("FL Studio 21", "studio fl"), Some(Fit::Words));
        assert_eq!(found("Visual Studio Code", "vsc"), Some(Fit::Words));
        assert_eq!(found("Visual Studio Code", "vs code"), Some(Fit::Words));
        assert_eq!(found("Visual Studio Code", "vs cat"), None);
        assert_eq!(found("Adobe Photoshop", "photo shop"), Some(Fit::Within));
        assert_eq!(
            found("Counter-Strike 2", "counter strike"),
            Some(Fit::Words)
        );
        assert_eq!(found("Discord", "cord"), Some(Fit::Within));
        assert_eq!(found("Discord", "c"), None, "one letter begins a word");
        assert_eq!(found("Pokémon", "pokemon"), Some(Fit::Whole));
        assert_eq!(found("Discord", "steam"), None);
        assert_eq!(found("Discord", ""), None);
        assert!(Fit::Whole < Fit::Beginning && Fit::Words < Fit::Within);
    }

    #[test]
    fn recent_use_should_weigh_more_than_old_habits() {
        const DAY: u64 = 86_400;
        let (mut old, mut new) = (Use::default(), Use::default());
        for day in 0..10 {
            assert!(old.opened(DAY * day));
        }
        for day in 50..53 {
            assert!(new.opened(DAY * day));
        }
        let now = 53 * DAY;
        assert!(new.worth(now) > old.worth(now));
        assert!(old.worth(now) > 0.0);
        // Twice within a minute is once.
        let before = new;
        assert!(!new.opened(before.at + 20));
        assert_eq!(new, before);
        // A clock set back does not make it worth more.
        assert!(new.worth(0) <= new.score);
    }

    #[test]
    fn windows_counts_should_only_give_a_start() {
        let often = Use::from_count(900, 0);
        let mut now_and_then = Use::default();
        for week in 0..8 {
            now_and_then.opened(week * 7 * 86_400);
        }
        assert!(often.worth(0) < 7.0);
        assert!(now_and_then.worth(49 * 86_400) > often.worth(49 * 86_400));
        assert_eq!(Use::from_count(0, 5).worth(5), 0.0);
    }
}
