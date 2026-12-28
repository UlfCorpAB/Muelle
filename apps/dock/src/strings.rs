//! User-facing dock text. The language follows
//! the Windows display language unless the user overrides it in Settings.
//! `&` marks the menu access key.

use std::sync::atomic::{AtomicU8, Ordering};

use muelle_config::Language;
use muelle_shell::system::{UiLanguage, ui_language};

mod ar;
mod bn;
mod en;
mod es;
mod fr;
mod hi;
mod pt;
mod zh;

pub struct Strings {
    pub open: &'static str,
    pub new_window: &'static str,
    pub keep_in_dock: &'static str,
    pub show_in_explorer: &'static str,
    pub quit_app: &'static str,
    pub end_task: &'static str,
    pub end_task_failed: &'static str,
    pub empty_bin: &'static str,
    pub turn_hiding_on: &'static str,
    pub turn_hiding_off: &'static str,
    pub quit_dock: &'static str,
    pub start: &'static str,
    pub remove: &'static str,
    pub close_window: &'static str,
    pub ungroup: &'static str,
    pub settings: &'static str,
    pub run_as_admin: &'static str,
    pub show_desktop: &'static str,
    pub task_manager: &'static str,
    pub taskbar_settings: &'static str,
    pub usage_title: &'static str,
    pub usage_refresh: &'static str,
    pub usage_refreshing: &'static str,
    pub usage_sign_in: &'static str,
    pub usage_claude_sign_in: &'static str,
    pub usage_gemini_sign_in: &'static str,
    pub usage_unavailable: &'static str,
    pub usage_loading: &'static str,
    pub usage_stale: &'static str,
    pub usage_resets: &'static str,
    pub usage_updated: &'static str,
    pub usage_used: &'static str,
    pub media_title: &'static str,
    pub media_no_output: &'static str,
    pub media_no_progress: &'static str,
    pub lyrics_searching: &'static str,
    pub lyrics_earlier: &'static str,
    pub lyrics_later: &'static str,
    pub folder_empty: &'static str,
    pub folder_unavailable: &'static str,
    pub change_folder: &'static str,
    pub remove_from_dock: &'static str,
    pub change_icon: &'static str,
    pub restore_icon: &'static str,
    /// In a window preview's menu: moves the window to the display the
    /// preview is on.
    pub move_to_this_screen: &'static str,
    /// In the dock's menu, instead of the Show Desktop button's drawer when
    /// no app is open on another display.
    pub nothing_elsewhere: &'static str,
    /// What the menu bar's Caffeine button says under the pointer.
    pub caffeine_on: &'static str,
    pub caffeine_off: &'static str,
    /// In its menu, how long to stay awake: "{minutes}" is the number.
    pub caffeine_minutes: &'static str,
    pub caffeine_until_off: &'static str,
    pub caffeine_custom: &'static str,
    /// The box for one's own time: its title, its question and its two
    /// answers. "{most}" is the largest number of minutes.
    pub caffeine_name: &'static str,
    pub caffeine_ask: &'static str,
    pub caffeine_for: &'static str,
    pub caffeine_until: &'static str,
    /// On the menu bar's work timer, in as few letters as possible: its
    /// button, the unit after the number of minutes, and the end.
    pub timer_start: &'static str,
    pub timer_unit: &'static str,
    pub timer_over: &'static str,
    /// Under the time left in the control center, short: a timer for nothing
    /// in particular.
    pub control_working: &'static str,
    /// Above the speakers and headphones to choose from.
    pub control_play_on: &'static str,
    /// Where the volume of each app would be.
    pub control_no_apps: &'static str,
    /// The tabs of Session Desk's part of the control center, short: the next
    /// card, what happened lately, and the songs' notes.
    pub desk_next: &'static str,
    pub desk_recent: &'static str,
    pub desk_notes: &'static str,
    /// The buttons on a card, short: done, and another one first.
    pub desk_done: &'static str,
    pub desk_not_now: &'static str,
    /// Which of the open cards it is: "{place}" of "{count}".
    pub desk_place: &'static str,
    /// After the card's column: its song is open in FL Studio.
    pub desk_open_in_fl: &'static str,
    /// Instead of a card, a note or something that happened.
    pub desk_nothing_left: &'static str,
    pub desk_no_notes: &'static str,
    pub desk_nothing_yet: &'static str,
    /// In the field for a new card: "{song}" is where it goes.
    pub desk_add_to: &'static str,
    /// In the search for that song.
    pub desk_find: &'static str,
    pub desk_no_song: &'static str,
    /// How many open cards a song has.
    pub desk_open_cards: &'static str,
    /// Session Desk's helper is not running, or is not installed.
    pub desk_closed: &'static str,
    pub desk_missing: &'static str,
    /// What happened to a song: worked on it from one time to another, and
    /// a card ticked or added.
    pub desk_worked: &'static str,
    pub desk_saved: &'static str,
    pub desk_ticked: &'static str,
    pub desk_added: &'static str,
    pub desk_today: &'static str,
    /// Opens the note's song in Session Desk.
    pub desk_open: &'static str,
    pub ok: &'static str,
    pub cancel: &'static str,
    /// In the desktop clock's menu: its sizes, and taking it away.
    pub clock_small: &'static str,
    pub clock_medium: &'static str,
    pub clock_large: &'static str,
    pub clock_remove: &'static str,
    /// The icon dialog's file types: pictures and icon files, and every file.
    pub icon_pictures: &'static str,
    pub all_files: &'static str,
    pub icon_unreadable: &'static str,
    pub shell_operation_failed: &'static str,
    pub keyboard_settings: &'static str,
    /// Opens Windows Sound settings, at the end of the player's output menu.
    pub sound_settings: &'static str,
    pub keyboard: &'static str,
    pub jump_pinned: &'static str,
    pub jump_frequent: &'static str,
    pub jump_recent: &'static str,
    pub jump_tasks: &'static str,
}

#[cfg(test)]
pub const ENGLISH: &Strings = &en::TEXT;
#[cfg(test)]
pub const ALL: [&Strings; 8] = [
    &es::TEXT,
    &en::TEXT,
    &fr::TEXT,
    &zh::TEXT,
    &hi::TEXT,
    &ar::TEXT,
    &bn::TEXT,
    &pt::TEXT,
];

/// 0 = not chosen yet (follow Windows). Nonzero values identify static catalogs.
static LANGUAGE: AtomicU8 = AtomicU8::new(0);

pub fn set_language(language: Language) {
    let chosen = match language {
        Language::Auto => ui_language(),
        Language::Es => UiLanguage::Spanish,
        Language::En => UiLanguage::English,
        Language::Fr => UiLanguage::French,
        Language::Zh => UiLanguage::Chinese,
        Language::Hi => UiLanguage::Hindi,
        Language::Ar => UiLanguage::Arabic,
        Language::Bn => UiLanguage::Bengali,
        Language::Pt => UiLanguage::Portuguese,
    };
    let stored = match chosen {
        UiLanguage::Spanish => 1,
        UiLanguage::English => 2,
        UiLanguage::French => 3,
        UiLanguage::Chinese => 4,
        UiLanguage::Hindi => 5,
        UiLanguage::Arabic => 6,
        UiLanguage::Bengali => 7,
        UiLanguage::Portuguese => 8,
    };
    LANGUAGE.store(stored, Ordering::Relaxed);
}

fn chosen_language() -> u8 {
    let language = LANGUAGE.load(Ordering::Relaxed);
    if language == 0 {
        set_language(Language::Auto);
        LANGUAGE.load(Ordering::Relaxed)
    } else {
        language
    }
}

pub fn text() -> &'static Strings {
    match chosen_language() {
        1 => &es::TEXT,
        3 => &fr::TEXT,
        4 => &zh::TEXT,
        5 => &hi::TEXT,
        6 => &ar::TEXT,
        7 => &bn::TEXT,
        8 => &pt::TEXT,
        _ => &en::TEXT,
    }
}

/// The language the text is in, never `Auto`. Part of the menu bar's
/// rendered-content key.
pub fn language() -> Language {
    match chosen_language() {
        1 => Language::Es,
        3 => Language::Fr,
        4 => Language::Zh,
        5 => Language::Hi,
        6 => Language::Ar,
        7 => Language::Bn,
        8 => Language::Pt,
        _ => Language::En,
    }
}
