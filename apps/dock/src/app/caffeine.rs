//! Caffeine's menu, on a right-click on its button in the menu bar: how long
//! to keep the computer awake. The request itself is in `muelle_shell`.
use super::{
    App, MenuItem, MenuRequest, MenuTarget, Outside,
    desktop::{set_timer, stop_timer},
};
use crate::{gfx::Gfx, menu, strings::text};
use anyhow::Result;
use muelle_shell::caffeine;
use std::time::Duration;
use windows::Win32::Foundation::POINT;

/// The time chosen is over.
pub(super) const TIMER: usize = 36;

const MINUTES: [u32; 5] = [5, 15, 30, 45, 60];
/// The commands of the times are their minutes.
const UNTIL_OFF: u32 = 1000;

fn minutes(count: u32) -> Duration {
    Duration::from_secs(u64::from(count) * 60)
}

fn items() -> Vec<MenuItem> {
    let t = text();
    let time = caffeine::time();
    let item = |command, label, checked| MenuItem::Action {
        command,
        label,
        checked,
        enabled: true,
        icon: None,
    };
    let mut items: Vec<MenuItem> = MINUTES
        .iter()
        .map(|&count| {
            item(
                count,
                t.caffeine_minutes.replace("{minutes}", &count.to_string()),
                time == Some(minutes(count)),
            )
        })
        .collect();
    items.push(MenuItem::Separator);
    items.push(item(
        UNTIL_OFF,
        t.caffeine_until_off.to_owned(),
        caffeine::is_on() && time.is_none(),
    ));
    items
}

/// What a command of the menu asks for: a time, or until it is turned off.
fn chosen(command: u32) -> Option<Option<Duration>> {
    match command {
        UNTIL_OFF => Some(None),
        count => MINUTES.contains(&count).then(|| Some(minutes(count))),
    }
}

pub(super) fn menu(gfx: &Gfx, anchor: POINT) -> Outside {
    Outside::Menu(MenuRequest {
        gfx: gfx.clone(),
        target: MenuTarget::Caffeine,
        items: items(),
        anchor,
        placement: menu::Placement::Below,
        look: crate::appearance::menu_bar(),
    })
}

impl App {
    pub(super) fn caffeine_command(&mut self, command: u32) -> Result<()> {
        let Some(time) = chosen(command) else {
            return Ok(());
        };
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

    #[test]
    fn every_item_should_ask_for_what_it_says() {
        let asked: Vec<_> = items()
            .iter()
            .filter_map(|item| match item {
                MenuItem::Action { command, label, .. } => Some((label.clone(), chosen(*command))),
                _ => None,
            })
            .collect();
        assert_eq!(asked.len(), 6);
        for ((label, time), count) in asked.iter().zip([5, 15, 30, 45, 60]) {
            assert!(label.contains(&count.to_string()), "{label}");
            assert_eq!(*time, Some(Some(Duration::from_secs(count * 60))));
        }
        assert_eq!(asked[5].1, Some(None));
        assert_eq!(chosen(0), None);
        assert_eq!(chosen(7), None);
    }
}
