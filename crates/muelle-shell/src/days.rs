//! Days as people say them, and the sign for decimals of the user's region.
use crate::system::day_text;
use windows::{
    Win32::{
        Foundation::{FILETIME, SYSTEMTIME},
        Globalization::{GetLocaleInfoEx, LOCALE_SDECIMAL},
        System::Time::{FileTimeToSystemTime, SystemTimeToTzSpecificLocalTime},
    },
    core::PCWSTR,
};

/// A day of the calendar here.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Day {
    pub year: u16,
    pub month: u16,
    pub day: u16,
}

impl Day {
    /// The day it was here so many seconds after 1970 began.
    #[must_use]
    pub fn of(seconds: u64) -> Option<Self> {
        let ticks = seconds
            .checked_add(11_644_473_600)?
            .checked_mul(10_000_000)?;
        let time = FILETIME {
            dwLowDateTime: ticks as u32,
            dwHighDateTime: (ticks >> 32) as u32,
        };
        let (mut there, mut here) = (SYSTEMTIME::default(), SYSTEMTIME::default());
        // SAFETY: The structures live through the calls.
        unsafe {
            FileTimeToSystemTime(&raw const time, &raw mut there).ok()?;
            SystemTimeToTzSpecificLocalTime(None, &raw const there, &raw mut here).ok()?;
        }
        Some(Self {
            year: here.wYear,
            month: here.wMonth,
            day: here.wDay,
        })
    }

    /// Short, as the user's region writes it: "22 Dec", and the year if that
    /// is another than `this_year`.
    #[must_use]
    pub fn text(self, this_year: u16) -> String {
        let text = day_text(self.year, self.month, self.day, false);
        if self.year == this_year {
            text
        } else {
            format!("{text} {}", self.year)
        }
    }
}

/// Whether decimals come after a comma here.
#[must_use]
pub fn decimal_comma() -> bool {
    let mut sign = [0u16; 8];
    // SAFETY: The buffer lives through the call.
    let written = unsafe { GetLocaleInfoEx(PCWSTR::null(), LOCALE_SDECIMAL, Some(&mut sign)) };
    written > 1 && sign[0] == u16::from(b',')
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_time_should_have_its_day() {
        // Noon, so that it is the same day nearly everywhere.
        let day = Day::of(1_767_182_400);
        assert_eq!(
            day,
            Some(Day {
                year: 2025,
                month: 12,
                day: 31
            })
        );
        let day = day.unwrap_or(Day {
            year: 0,
            month: 0,
            day: 0,
        });
        assert!(day.text(2026).ends_with(" 2025"));
        assert!(!day.text(2025).contains("2025") && day.text(2025).contains("31"));
        assert!(Day::of(u64::MAX).is_none());
    }
}
