//! Caffeine's menu, on a right-click on its button in the menu bar: how long
//! to keep the computer awake. The request itself is in `muelle_shell`.
use super::{
    App, MenuItem, MenuRequest, MenuTarget, Outside,
    caffeine_box::{self, Answer},
    desktop::{set_timer, stop_timer},
    with_app,
};
use crate::{gfx::Gfx, menu, strings::text};
use anyhow::Result;
use chrono::{Local, NaiveDateTime, NaiveTime, TimeDelta, TimeZone};
use muelle_shell::caffeine::{self, Time};
use std::time::Duration;
use windows::Win32::Foundation::POINT;

/// The time chosen is over.
pub(super) const TIMER: usize = 36;

const MINUTES: [u32; 5] = [5, 15, 30, 45, 60];
/// The commands of the times are their minutes.
const UNTIL_OFF: u32 = 1000;
const CUSTOM: u32 = 1001;

fn minutes(count: u32) -> Time {
    Time {
        lasts: Duration::from_secs(u64::from(count) * 60),
        until: None,
    }
}

/// The next time a clock that says `now` says `hour`:`minute`: today, or
/// tomorrow if that has passed.
fn next(now: NaiveDateTime, (hour, minute): (u32, u32)) -> Option<NaiveDateTime> {
    let today = now
        .date()
        .and_time(NaiveTime::from_hms_opt(hour, minute, 0)?);
    if today > now {
        Some(today)
    } else {
        today.checked_add_signed(TimeDelta::days(1))
    }
}

fn until(at: (u32, u32)) -> Option<Time> {
    let now = Local::now();
    let end = next(now.naive_local(), at)?;
    // Skipped when the clocks go forward: an hour later, as they then say.
    let end = Local.from_local_datetime(&end).earliest().or_else(|| {
        Local
            .from_local_datetime(&(end + TimeDelta::hours(1)))
            .earliest()
    })?;
    Some(Time {
        lasts: (end - now).to_std().ok()?,
        until: Some(at),
    })
}

/// What is in use, when it is none of the menu's times.
fn custom(time: Option<Time>) -> Option<Answer> {
    let time = time?;
    if let Some((hour, minute)) = time.until {
        return Some(Answer::Until(hour, minute));
    }
    let count = u32::try_from(time.lasts.as_secs() / 60).ok()?;
    (!MINUTES.contains(&count)).then_some(Answer::Minutes(count))
}

fn items(on: bool, time: Option<Time>) -> Vec<MenuItem> {
    let t = text();
    let name = |count: u32| t.caffeine_minutes.replace("{minutes}", &count.to_string());
    let item = |command, label, checked| MenuItem::Action {
        command,
        label,
        checked,
        enabled: true,
        icon: None,
    };
    let mut items: Vec<MenuItem> = MINUTES
        .iter()
        .map(|&count| item(count, name(count), time == Some(minutes(count))))
        .collect();
    let custom = custom(time);
    items.push(item(
        CUSTOM,
        match custom {
            Some(Answer::Minutes(count)) => format!("{} ({})", t.caffeine_custom, name(count)),
            Some(Answer::Until(hour, minute)) => {
                format!("{} ({hour:02}:{minute:02})", t.caffeine_custom)
            }
            None => t.caffeine_custom.to_owned(),
        },
        custom.is_some(),
    ));
    items.push(MenuItem::Separator);
    items.push(item(
        UNTIL_OFF,
        t.caffeine_until_off.to_owned(),
        on && time.is_none(),
    ));
    items
}

/// What a command of the menu asks for: a time, or until it is turned off.
fn chosen(command: u32) -> Option<Option<Time>> {
    match command {
        UNTIL_OFF => Some(None),
        count => MINUTES.contains(&count).then(|| Some(minutes(count))),
    }
}

pub(super) fn menu(gfx: &Gfx, anchor: POINT) -> Outside {
    Outside::Menu(MenuRequest {
        gfx: gfx.clone(),
        target: MenuTarget::Caffeine(anchor),
        items: items(caffeine::is_on(), caffeine::time()),
        anchor,
        style: menu::MenuStyle::Mac,
        placement: menu::Placement::Below,
        look: crate::appearance::menu_bar(),
    })
}

/// Asks for how long, and stays awake for it. The app must not be
/// borrowed: the box is open meanwhile.
pub(super) fn ask(anchor: POINT) {
    let light = crate::appearance::menu_bar().light;
    let time = match caffeine_box::ask(anchor, light, custom(caffeine::time())) {
        Some(Answer::Minutes(count)) => Some(minutes(count)),
        Some(Answer::Until(hour, minute)) => until((hour, minute)),
        None => None,
    };
    if let Some(time) = time {
        with_app("cafeína", |app| app.keep_awake(Some(time)));
    }
}

impl App {
    pub(super) fn caffeine_command(
        &mut self,
        command: u32,
        anchor: POINT,
    ) -> Result<Option<Outside>> {
        if command == CUSTOM {
            return Ok(Some(Outside::AskCaffeine(anchor)));
        }
        if let Some(time) = chosen(command) {
            self.keep_awake(time)?;
        }
        Ok(None)
    }

    fn keep_awake(&mut self, time: Option<Time>) -> Result<()> {
        if let Err(error) = caffeine::keep(time) {
            muelle_shell::log::line(&format!("cafeína: {error}"));
        }
        self.time_caffeine()
    }

    /// Turns it off if its time is over, or waits for what is left of it.
    /// It may have been turned off, or on again, since the timer was set.
    pub(super) fn time_caffeine(&mut self) -> Result<()> {
        stop_timer(TIMER);
        match caffeine::left() {
            Some(Duration::ZERO) => caffeine::set(false)?,
            // Rounded up, so as not to come back just before the end.
            Some(left) => set_timer(TIMER, left.as_millis() as u32 + 1),
            None => {}
        }
        match &mut self.menubar {
            Some(bar) => bar.refresh(&self.gfx),
            None => Ok(()),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use anyhow::Context;

    #[test]
    fn every_item_should_ask_for_what_it_says() {
        let asked: Vec<_> = items(false, None)
            .iter()
            .filter_map(|item| match item {
                MenuItem::Action { command, label, .. } => Some((label.clone(), chosen(*command))),
                _ => None,
            })
            .collect();
        assert_eq!(asked.len(), 7);
        for ((label, time), count) in asked.iter().zip([5, 15, 30, 45, 60]) {
            assert!(label.contains(&count.to_string()), "{label}");
            assert_eq!(*time, Some(Some(minutes(count))));
            assert_eq!(minutes(count).lasts.as_secs(), u64::from(count) * 60);
        }
        assert_eq!(asked[5].1, None, "it asks first");
        assert_eq!(asked[6].1, Some(None));
        assert_eq!(chosen(0), None);
        assert_eq!(chosen(7), None);
    }

    #[test]
    fn only_what_is_in_use_should_be_checked() {
        let checked = |on, time| -> Vec<(u32, String)> {
            items(on, time)
                .into_iter()
                .filter_map(|item| match item {
                    MenuItem::Action {
                        command,
                        label,
                        checked: true,
                        ..
                    } => Some((command, label)),
                    _ => None,
                })
                .collect()
        };
        let commands = |on, time| -> Vec<u32> {
            checked(on, time)
                .into_iter()
                .map(|(command, _)| command)
                .collect()
        };
        assert!(commands(false, None).is_empty());
        assert_eq!(commands(true, None), [UNTIL_OFF]);
        assert_eq!(commands(true, Some(minutes(45))), [45]);
        let own = checked(true, Some(minutes(90)));
        assert_eq!(own.len(), 1);
        assert!(own[0].0 == CUSTOM && own[0].1.contains("90"));
        // A clock time is the user's own even when it is 45 minutes away.
        let own = checked(
            true,
            Some(Time {
                until: Some((9, 5)),
                ..minutes(45)
            }),
        );
        assert_eq!(own.len(), 1);
        assert!(own[0].0 == CUSTOM && own[0].1.contains("09:05"));
    }

    #[test]
    fn a_clock_time_should_be_the_next_one() -> Result<()> {
        let at = |text: &str| NaiveDateTime::parse_from_str(text, "%Y-%m-%d %H:%M:%S");
        let now = at("2026-12-31 22:10:30")?;
        assert_eq!(next(now, (23, 30)), Some(at("2026-12-31 23:30:00")?));
        assert_eq!(next(now, (22, 11)), Some(at("2026-12-31 22:11:00")?));
        assert_eq!(next(now, (22, 10)), Some(at("2027-01-01 22:10:00")?));
        assert_eq!(next(now, (0, 0)), Some(at("2027-01-01 00:00:00")?));
        assert_eq!(next(now, (24, 0)), None);
        let time = until((12, 0)).context("noon")?;
        // A day has 25 hours when the clocks go back.
        assert!(time.until == Some((12, 0)) && time.lasts <= Duration::from_secs(25 * 3600));
        Ok(())
    }
}
