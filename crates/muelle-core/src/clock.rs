//! Where the hands of an analogue clock point, in degrees clockwise from
//! twelve.

use std::time::Duration;

const MINUTE: f64 = 60.0;
const HOUR: f64 = 60.0 * MINUTE;
const HALF_DAY: f64 = 12.0 * HOUR;

/// How long each hand takes to go round once.
pub const SECOND_HAND_TURN: Duration = Duration::from_secs(60);
pub const MINUTE_HAND_TURN: Duration = Duration::from_secs(60 * 60);
pub const HOUR_HAND_TURN: Duration = Duration::from_secs(12 * 60 * 60);

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Hands {
    pub hour: f32,
    pub minute: f32,
    pub second: f32,
}

impl Hands {
    /// The hands `seconds` after midnight, all three gliding.
    #[must_use]
    pub fn at(seconds: f64) -> Self {
        let turned = |turn: f64| (seconds.rem_euclid(turn) / turn * 360.0) as f32;
        Self {
            hour: turned(HALF_DAY),
            minute: turned(HOUR),
            second: turned(MINUTE),
        }
    }

    /// The same for a clock that only moves once a minute: the hands wait on
    /// the last whole minute, the second hand at twelve.
    #[must_use]
    pub fn at_minute(seconds: f64) -> Self {
        Self::at((seconds / MINUTE).floor() * MINUTE)
    }
}

/// How long until the next whole minute, never zero.
#[must_use]
pub fn until_next_minute(seconds: f64) -> Duration {
    Duration::from_secs_f64((MINUTE - seconds.rem_euclid(MINUTE)).clamp(0.001, MINUTE))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn time(hour: u32, minute: u32, second: f64) -> f64 {
        f64::from(hour) * HOUR + f64::from(minute) * MINUTE + second
    }

    fn assert_near(actual: f32, expected: f32) {
        assert!(
            (actual - expected).abs() < 0.01,
            "{actual} should be {expected}"
        );
    }

    #[test]
    fn hands_should_point_where_a_real_clock_has_them() {
        for (at, hour, minute, second) in [
            (time(0, 0, 0.0), 0.0, 0.0, 0.0),
            (time(3, 0, 0.0), 90.0, 0.0, 0.0),
            // Half past: the hour hand is halfway to the next hour.
            (time(6, 30, 0.0), 195.0, 180.0, 0.0),
            (time(10, 9, 30.0), 304.75, 57.0, 180.0),
            // Afternoon, on a twelve-hour face.
            (time(15, 0, 0.0), 90.0, 0.0, 0.0),
            (time(23, 59, 59.5), 359.996, 359.95, 357.0),
        ] {
            let hands = Hands::at(at);
            assert_near(hands.hour, hour);
            assert_near(hands.minute, minute);
            assert_near(hands.second, second);
        }
    }

    #[test]
    fn hands_should_glide_between_seconds_and_stay_within_a_turn() {
        assert_near(Hands::at(time(1, 0, 15.5)).second, 93.0);
        let mut at = 0.0;
        while at < 86_400.0 {
            let hands = Hands::at(at);
            for angle in [hands.hour, hands.minute, hands.second] {
                assert!((0.0..=360.0).contains(&angle), "{angle} at {at}");
            }
            at += 977.3;
        }
    }

    #[test]
    fn a_resting_clock_should_wait_on_the_last_whole_minute() {
        let resting = Hands::at_minute(time(10, 9, 59.9));
        assert_near(resting.minute, 54.0);
        assert_near(resting.second, 0.0);
        assert_near(resting.hour, 304.5);
        assert_eq!(resting, Hands::at_minute(time(10, 9, 0.0)));
    }

    #[test]
    fn the_next_minute_should_never_be_now_or_further_than_a_minute() {
        assert_eq!(until_next_minute(time(10, 9, 0.0)), Duration::from_secs(60));
        assert_eq!(
            until_next_minute(time(10, 9, 45.0)),
            Duration::from_secs(15)
        );
        assert!(until_next_minute(time(10, 9, 59.999_999)) >= Duration::from_millis(1));
    }

    #[test]
    fn a_whole_turn_should_match_each_hands_speed() {
        // One second on, each hand has turned 360 degrees over its turn.
        let (before, after) = (Hands::at(time(4, 20, 10.0)), Hands::at(time(4, 20, 11.0)));
        for (moved, turn) in [
            (after.second - before.second, SECOND_HAND_TURN),
            (after.minute - before.minute, MINUTE_HAND_TURN),
            (after.hour - before.hour, HOUR_HAND_TURN),
        ] {
            assert!((f64::from(moved) - 360.0 / turn.as_secs_f64()).abs() < 0.001);
        }
    }
}
