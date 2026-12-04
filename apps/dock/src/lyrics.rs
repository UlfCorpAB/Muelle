//! Synced lyrics for the player, looked up on LRCLIB (opt-in). A worker
//! fetches once per song; showing them afterwards needs only the player's
//! clock.
//!
//! Anyone can add to LRCLIB, and one song often has many entries whose
//! listed lengths differ wildly. The length alone is therefore never
//! trusted: see `choose`.

use crate::media::Track;
use serde::Deserialize;
use std::{
    collections::HashMap,
    fs,
    io::Read,
    path::PathBuf,
    sync::{
        Arc, LazyLock, Mutex,
        atomic::{AtomicBool, AtomicI32, AtomicIsize, Ordering},
        mpsc::{self, Receiver, Sender},
    },
    thread,
    time::Duration,
};
use windows::Win32::{
    Foundation::{HWND, LPARAM, WPARAM},
    UI::WindowsAndMessaging::PostMessageW,
};

const MAX_BODY: u64 = 4 * 1024 * 1024;
const MAX_LINES: usize = 300;
const MAX_LINE_CHARS: usize = 200;
const CACHED_SONGS: usize = 40;
const SAVED_SHIFTS: usize = 500;
/// Skipping quickly through songs looks up only the one it stops at.
const SETTLE: Duration = Duration::from_millis(350);
/// An entry this much longer or shorter than the player says is another
/// version. Crossfade shortens what Spotify reports by up to 12 s.
const MAX_LENGTH_GAP: f64 = 20.0;
const MAX_SHIFT_MS: i32 = 20_000;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Line {
    pub at_ms: i64,
    /// Empty: a break in the singing.
    pub text: String,
}

#[derive(Debug)]
pub struct Sheet {
    pub lines: Vec<Line>,
    key: String,
    /// How much later than written the lines show: the user's correction.
    shift_ms: AtomicI32,
}

impl Sheet {
    pub fn shift_ms(&self) -> i32 {
        self.shift_ms.load(Ordering::Relaxed)
    }

    /// Shows this song's lines later (or earlier), now and next time.
    pub fn nudge(&self, by_ms: i32) {
        let shift = (self.shift_ms() + by_ms).clamp(-MAX_SHIFT_MS, MAX_SHIFT_MS);
        self.shift_ms.store(shift, Ordering::Relaxed);
        let mut shifts = load_shifts();
        if shift == 0 {
            shifts.remove(&self.key);
        } else if shifts.len() < SAVED_SHIFTS || shifts.contains_key(&self.key) {
            shifts.insert(self.key.clone(), shift);
        }
        save_shifts(&shifts);
    }

    /// The line sung at `position_ms` of the song, if any has begun, and
    /// how long until the next one.
    pub fn at(&self, position_ms: i64) -> (Option<usize>, Option<i64>) {
        let position = position_ms - i64::from(self.shift_ms());
        let next = self.lines.partition_point(|line| line.at_ms <= position);
        (
            next.checked_sub(1),
            self.lines.get(next).map(|line| line.at_ms - position),
        )
    }

    #[cfg(test)]
    pub fn test(lines: &[(i64, &str)]) -> Self {
        Self {
            lines: lines
                .iter()
                .map(|(at_ms, text)| Line {
                    at_ms: *at_ms,
                    text: (*text).into(),
                })
                .collect(),
            key: String::new(),
            shift_ms: AtomicI32::new(0),
        }
    }
}

#[derive(Clone, Debug, Default)]
pub enum State {
    /// The setting is off, or this is not a song (no album: a video).
    #[default]
    Off,
    Searching,
    Missing,
    Found(Arc<Sheet>),
}

impl PartialEq for State {
    fn eq(&self, other: &Self) -> bool {
        match (self, other) {
            (Self::Off, Self::Off)
            | (Self::Searching, Self::Searching)
            | (Self::Missing, Self::Missing) => true,
            (Self::Found(a), Self::Found(b)) => Arc::ptr_eq(a, b),
            _ => false,
        }
    }
}

impl State {
    /// Whether the player makes room for lyrics.
    pub fn shown(&self) -> bool {
        matches!(self, Self::Searching | Self::Found(_))
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
struct Song {
    title: String,
    artist: String,
    album: String,
    /// In seconds, once the player has said.
    length: Option<f64>,
}

impl Song {
    /// Only what has an album: never the titles of videos in a browser.
    fn of(track: &Track) -> Option<Self> {
        let [title, artist, album] =
            [&track.title, &track.artist, &track.album].map(|text| text.trim().to_owned());
        (!title.is_empty() && !artist.is_empty() && !album.is_empty()).then(|| Self {
            title,
            artist,
            album,
            length: track
                .timeline
                .map(|timeline| timeline.duration.as_secs_f64()),
        })
    }

    fn key(&self) -> String {
        format!(
            "{}|{}|{}",
            plain(&self.artist),
            plain(&self.title),
            plain(&self.album)
        )
    }
}

#[derive(Default)]
struct Shared {
    song: Song,
    state: State,
}

pub struct Watch {
    window: Arc<AtomicIsize>,
    shared: Arc<Mutex<Shared>>,
    requests: Sender<Song>,
}

impl Watch {
    pub fn start(hwnd: HWND, message: u32) -> Option<Self> {
        let window = Arc::new(AtomicIsize::new(hwnd.0 as isize));
        let shared = Arc::new(Mutex::new(Shared::default()));
        let (requests, inbox) = mpsc::channel();
        {
            let (window, shared) = (window.clone(), shared.clone());
            thread::Builder::new()
                .name("muelle-lyrics".into())
                .spawn(move || run(&window, message, &shared, &inbox))
                .ok()?;
        }
        Some(Self {
            window,
            shared,
            requests,
        })
    }

    /// The lyrics of `track` so far, asking for them when it is a new one.
    pub fn follow(&self, track: Option<&Track>) -> State {
        let Some(mut song) = track.and_then(Song::of) else {
            return State::Off;
        };
        let Ok(mut shared) = self.shared.lock() else {
            return State::Off;
        };
        let same = shared.song.key() == song.key();
        if same && song.length.is_none() {
            song.length = shared.song.length;
        }
        if shared.song != song {
            if !same {
                shared.state = State::Searching;
            }
            shared.song = song.clone();
            let _ = self.requests.send(song);
        }
        shared.state.clone()
    }
}

impl Drop for Watch {
    fn drop(&mut self) {
        self.window.store(0, Ordering::Release);
    }
}

fn run(window: &AtomicIsize, message: u32, shared: &Mutex<Shared>, inbox: &Receiver<Song>) {
    let Ok(client) = reqwest::blocking::Client::builder()
        .https_only(true)
        .connect_timeout(Duration::from_secs(4))
        .timeout(Duration::from_secs(10))
        .redirect(reqwest::redirect::Policy::none())
        .retry(reqwest::retry::never())
        .user_agent(concat!("Muelle/", env!("CARGO_PKG_VERSION")))
        .build()
    else {
        return;
    };
    let mut found: HashMap<String, Vec<Entry>> = HashMap::new();
    let mut shown: Option<(String, i64)> = None;
    while let Ok(mut song) = inbox.recv() {
        if !found.contains_key(&song.key()) {
            thread::sleep(SETTLE);
        }
        while let Ok(newer) = inbox.try_recv() {
            song = newer;
        }
        if window.load(Ordering::Acquire) == 0 {
            return;
        }
        let key = song.key();
        if !found.contains_key(&key) {
            match search(&client, &song) {
                Ok(entries) => {
                    if found.len() >= CACHED_SONGS {
                        found.clear();
                    }
                    found.insert(key.clone(), entries);
                }
                // Not remembered, so playing it again asks again.
                Err(error) => muelle_shell::log::line(&format!("letra: {error}")),
            }
        }
        let entry = found.get(&key).and_then(|entries| choose(entries, &song));
        // No titles in the log: only what helps with timing.
        if let Some(entry) = entry {
            muelle_shell::log::line(&format!(
                "letra: entrada {}, {:.1} s, reproductor {:.1} s",
                entry.id,
                entry.duration.unwrap_or_default(),
                song.length.unwrap_or_default()
            ));
        }
        {
            let Ok(mut shared) = shared.lock() else {
                return;
            };
            // Another song by now: its own request follows.
            if shared.song.key() != key {
                continue;
            }
            let chosen = entry.map(|entry| (key.clone(), entry.id));
            // Choosing again with the song's length often changes nothing:
            // then the same sheet stays, and nothing is redrawn.
            if chosen.is_some() && chosen == shown && matches!(shared.state, State::Found(_)) {
                continue;
            }
            shown = chosen;
            shared.state = entry.map_or(State::Missing, |entry| {
                State::Found(Arc::new(Sheet {
                    lines: entry.lines.clone(),
                    shift_ms: AtomicI32::new(load_shifts().get(&key).copied().unwrap_or(0)),
                    key,
                }))
            });
        }
        let hwnd = window.load(Ordering::Acquire);
        if hwnd != 0 {
            // SAFETY: Only posts a value to the live owner.
            unsafe {
                let _ = PostMessageW(Some(HWND(hwnd as *mut _)), message, WPARAM(0), LPARAM(0));
            }
        }
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Record {
    id: i64,
    track_name: Option<String>,
    artist_name: Option<String>,
    album_name: Option<String>,
    duration: Option<f64>,
    synced_lyrics: Option<String>,
}

#[derive(Clone, Debug)]
struct Entry {
    id: i64,
    title: String,
    artist: String,
    album: String,
    duration: Option<f64>,
    lines: Vec<Line>,
}

fn search(client: &reqwest::blocking::Client, song: &Song) -> Result<Vec<Entry>, String> {
    let mut tries = vec![(song.title.as_str(), song.artist.as_str())];
    let simple = (base_title(&song.title), first_artist(&song.artist));
    if simple != tries[0] {
        tries.push(simple);
    }
    let mut entries = Vec::new();
    for (title, artist) in tries {
        entries.extend(fetch(client, title, artist)?);
        if choose(&entries, song).is_some() {
            break;
        }
    }
    Ok(entries)
}

fn fetch(
    client: &reqwest::blocking::Client,
    title: &str,
    artist: &str,
) -> Result<Vec<Entry>, String> {
    let mut url = reqwest::Url::parse("https://lrclib.net/api/search")
        .map_err(|_| "dirección no válida".to_owned())?;
    url.query_pairs_mut()
        .append_pair("track_name", title)
        .append_pair("artist_name", artist);
    let response = client
        .get(url)
        .send()
        .map_err(|error| error.without_url().to_string())?;
    if !response.status().is_success() {
        return Err(format!("HTTP {}", response.status().as_u16()));
    }
    let mut bytes = Vec::new();
    response
        .take(MAX_BODY + 1)
        .read_to_end(&mut bytes)
        .map_err(|error| error.to_string())?;
    if bytes.len() as u64 > MAX_BODY {
        return Err("respuesta demasiado grande".into());
    }
    let records: Vec<Record> =
        serde_json::from_slice(&bytes).map_err(|_| "respuesta no válida".to_owned())?;
    Ok(records
        .into_iter()
        .filter_map(|record| {
            let lines = parse(&record.synced_lyrics?);
            (lines.len() >= 2).then(|| Entry {
                id: record.id,
                title: record.track_name.unwrap_or_default(),
                artist: record.artist_name.unwrap_or_default(),
                album: record.album_name.unwrap_or_default(),
                duration: record.duration.filter(|length| *length > 0.0),
                lines,
            })
        })
        .collect())
}

/// The LRC format: `[mm:ss.xx] text`, possibly several times on a line.
fn parse(text: &str) -> Vec<Line> {
    let mut lines = Vec::new();
    for row in text.lines() {
        let mut rest = row.trim();
        let mut times = Vec::new();
        while let Some((stamp, after)) = rest
            .strip_prefix('[')
            .and_then(|inner| inner.split_once(']'))
        {
            let Some(at_ms) = milliseconds(stamp) else {
                break;
            };
            times.push(at_ms);
            rest = after.trim_start();
        }
        let text: String = without_word_times(rest)
            .trim()
            .chars()
            .take(MAX_LINE_CHARS)
            .collect();
        lines.extend(times.into_iter().map(|at_ms| Line {
            at_ms,
            text: text.clone(),
        }));
    }
    lines.sort_by_key(|line| line.at_ms);
    lines.truncate(MAX_LINES);
    // Breaks around the song are not lines to show.
    let sung = lines.iter().position(|line| !line.text.is_empty());
    lines.drain(..sung.unwrap_or(lines.len()));
    while lines.last().is_some_and(|line| line.text.is_empty()) {
        lines.pop();
    }
    lines
}

fn milliseconds(stamp: &str) -> Option<i64> {
    let (minutes, seconds) = stamp.split_once(':')?;
    let minutes: u32 = minutes.trim().parse().ok()?;
    let seconds: f64 = seconds.trim().parse().ok()?;
    (minutes < 600 && (0.0..60.0).contains(&seconds))
        .then(|| i64::from(minutes) * 60_000 + (seconds * 1000.0).round() as i64)
}

/// Some entries time each word too, as `<mm:ss.xx>`.
fn without_word_times(text: &str) -> String {
    let mut out = String::new();
    let mut rest = text;
    while let Some((before, after)) = rest.split_once('<') {
        out.push_str(before);
        match after.split_once('>') {
            Some((stamp, tail)) if milliseconds(stamp).is_some() => rest = tail,
            _ => {
                out.push('<');
                rest = after;
            }
        }
    }
    out.push_str(rest);
    out
}

/// Letters and digits only, to compare names.
fn plain(text: &str) -> String {
    text.chars()
        .filter(|character| character.is_alphanumeric())
        .flat_map(char::to_lowercase)
        .collect()
}

/// Without "(feat. …)", "- Remastered 2011" and the like.
fn base_title(title: &str) -> &str {
    [" - ", " (", " ["]
        .into_iter()
        .filter_map(|mark| title.find(mark))
        .filter(|at| *at > 0)
        .min()
        .map_or(title, |at| &title[..at])
}

fn first_artist(artist: &str) -> &str {
    [",", ";", " feat"]
        .into_iter()
        .filter_map(|mark| artist.find(mark))
        .filter(|at| *at > 0)
        .min()
        .map_or(artist, |at| artist[..at].trim())
}

fn same_timing(a: &Entry, b: &Entry) -> bool {
    let close = |a: Option<&Line>, b: Option<&Line>| {
        a.zip(b)
            .is_some_and(|(a, b)| (a.at_ms - b.at_ms).abs() <= 500)
    };
    close(a.lines.first(), b.lines.first()) && close(a.lines.last(), b.lines.last())
}

/// The entry to trust: of the right song, not contradicting itself (lines
/// after its own end) or the player, of about the player's length, and
/// with timing that other entries agree on.
fn choose<'a>(entries: &'a [Entry], song: &Song) -> Option<&'a Entry> {
    let title = plain(&song.title);
    let base = plain(base_title(&song.title));
    let artist = plain(&song.artist);
    let lead = plain(first_artist(&song.artist));
    let album = plain(&song.album);
    let gap = |entry: &Entry| song.length.zip(entry.duration).map(|(a, b)| (a - b).abs());
    let right: Vec<&Entry> = entries
        .iter()
        .filter(|entry| {
            let theirs = plain(&entry.artist);
            let artists =
                !theirs.is_empty() && (theirs.contains(&lead) || artist.contains(&theirs));
            let titles = plain(&entry.title) == title || plain(base_title(&entry.title)) == base;
            let last = entry.lines.last().map_or(0.0, |line| line.at_ms as f64) / 1000.0;
            artists
                && titles
                && entry.duration.is_none_or(|length| last <= length + 2.0)
                && song.length.is_none_or(|length| last <= length + 15.0)
                && gap(entry).is_none_or(|gap| gap <= MAX_LENGTH_GAP)
        })
        .collect();
    right.iter().copied().max_by_key(|entry| {
        let gap = gap(entry).unwrap_or(MAX_LENGTH_GAP);
        let closeness = if gap <= 5.0 {
            2
        } else {
            i32::from(gap <= 13.0)
        };
        let agreeing = right
            .iter()
            .filter(|other| same_timing(entry, other))
            .count();
        let same_album = usize::from(plain(&entry.album) == album);
        (
            plain(&entry.title) == title,
            closeness,
            agreeing + 3 * same_album,
            // Then the nearest length, and always the same one.
            -(gap * 10.0) as i64,
            -entry.id,
        )
    })
}

/// Whether the live line is put away behind the island, on every bar. It
/// stays so between runs: an empty file says it is.
pub fn tucked() -> bool {
    TUCKED.load(Ordering::Relaxed)
}

pub fn tuck(away: bool) {
    TUCKED.store(away, Ordering::Relaxed);
    if let Some(path) = tucked_path() {
        let _ = if away {
            fs::write(path, [])
        } else {
            fs::remove_file(path)
        };
    }
}

static TUCKED: LazyLock<AtomicBool> =
    LazyLock::new(|| AtomicBool::new(tucked_path().is_some_and(|path| path.exists())));

fn tucked_path() -> Option<PathBuf> {
    Some(PathBuf::from(std::env::var_os("LOCALAPPDATA")?).join("Muelle\\lyrics-tucked"))
}

fn shifts_path() -> Option<PathBuf> {
    Some(PathBuf::from(std::env::var_os("LOCALAPPDATA")?).join("Muelle\\lyrics.json"))
}

fn load_shifts() -> HashMap<String, i32> {
    shifts_path()
        .and_then(|path| fs::read(path).ok())
        .and_then(|bytes| serde_json::from_slice(&bytes).ok())
        .unwrap_or_default()
}

fn save_shifts(shifts: &HashMap<String, i32>) {
    if let Some(path) = shifts_path()
        && let Ok(bytes) = serde_json::to_vec(shifts)
    {
        let _ = fs::write(path, bytes);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn entry(id: i64, album: &str, duration: f64, first: i64, last: i64) -> Entry {
        Entry {
            id,
            title: "Backseat".into(),
            artist: "Balu Brigada".into(),
            album: album.into(),
            duration: Some(duration),
            lines: [first, last]
                .map(|at_ms| Line {
                    at_ms,
                    text: "la".into(),
                })
                .to_vec(),
        }
    }

    fn song(length: f64) -> Song {
        Song {
            title: "Backseat".into(),
            artist: "Balu Brigada".into(),
            album: "Portal".into(),
            length: Some(length),
        }
    }

    #[test]
    fn wrong_listed_lengths_lose_to_the_timing_entries_agree_on() {
        // As on LRCLIB: the same timing under many lengths, one odd one out.
        let entries = [
            entry(1, "Download", 118.0, 32_850, 207_770),
            entry(2, "Backseat", 240.0, 32_850, 207_770),
            entry(3, "Other", 383.0, 90_000, 300_000),
            entry(4, "Sideways", 384.0, 32_850, 207_770),
            entry(5, "Single", 383.0, 32_850, 207_770),
        ];
        // Spotify says 6:20.4 with crossfade on.
        assert_eq!(choose(&entries, &song(380.4)).map(|e| e.id), Some(5));
        assert!(
            choose(&entries[..2], &song(380.4)).is_none(),
            "only impossible or other versions"
        );
        let mut other = song(380.4);
        other.artist = "Someone Else".into();
        assert!(choose(&entries, &other).is_none());
        let mut unknown = song(0.0);
        unknown.length = None;
        assert!(choose(&entries, &unknown).is_some(), "before the length");
    }

    #[test]
    fn titles_are_matched_without_their_extras() {
        assert_eq!(base_title("Song (feat. B) - Live"), "Song");
        assert_eq!(base_title("(Intro)"), "(Intro)");
        assert_eq!(first_artist("A, B"), "A");
        let mut asked = song(380.4);
        asked.title = "Backseat - Remastered".into();
        let entries = [entry(1, "x", 381.0, 1_000, 200_000)];
        assert!(choose(&entries, &asked).is_some());
    }

    #[test]
    fn lrc_lines_are_read_sorted_and_cleaned() {
        let lines = parse(
            "[ar:x]\n[00:01.00]\n[01:05.5][00:10.25] <00:10.25> two <00:11.00>words\n\
             [00:20.00]\n[00:75.00] bad\nplain\n[00:30.00] a < b\n[02:00.00]",
        );
        let shown: Vec<_> = lines.iter().map(|l| (l.at_ms, l.text.as_str())).collect();
        assert_eq!(
            shown,
            [
                (10_250, "two words"),
                (20_000, ""),
                (30_000, "a < b"),
                (65_500, "two words"),
            ]
        );
        assert!(parse("[00:01.00]\n[00:02.00]").is_empty());
    }

    #[test]
    fn a_shift_moves_every_line_and_the_wait_for_the_next() {
        let sheet = Sheet::test(&[(1_000, "a"), (2_000, "b")]);
        assert_eq!(sheet.at(0), (None, Some(1_000)));
        assert_eq!(sheet.at(1_500), (Some(0), Some(500)));
        assert_eq!(sheet.at(9_000), (Some(1), None));
        sheet.shift_ms.store(1_000, Ordering::Relaxed);
        assert_eq!(sheet.at(1_500), (None, Some(500)));
    }

    #[test]
    fn videos_without_an_album_are_never_looked_up() {
        let mut track = Track::test_fixture();
        assert!(Song::of(&track).is_none());
        track.album = "Album".into();
        assert!(Song::of(&track).is_some());
    }

    /// Asks the real service: `cargo test -p muelle lyrics -- --ignored`.
    #[test]
    #[ignore = "needs the network"]
    fn the_service_answers() -> Result<(), String> {
        let client = reqwest::blocking::Client::builder()
            .user_agent(concat!("Muelle/", env!("CARGO_PKG_VERSION")))
            .build()
            .map_err(|error| error.to_string())?;
        let song = song(380.4);
        let entries = search(&client, &song)?;
        let chosen = choose(&entries, &song).ok_or("none chosen")?;
        println!("{} of {}: {:?}", chosen.id, entries.len(), chosen.duration);
        assert!((375.0..390.0).contains(&chosen.duration.unwrap_or_default()));
        Ok(())
    }
}
