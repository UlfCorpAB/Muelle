//! The menu bar's work timer: a time set in steps of five minutes, and its
//! countdown. The callers say what time it is.
use std::time::{Duration, Instant};

/// What it offers each time it is opened.
pub const USUAL: u32 = 25;
pub const STEP: u32 = 5;
pub const LEAST: u32 = 5;
pub const MOST: u32 = 120;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum State {
    /// Not started: `minutes` can be changed.
    Idle,
    Running {
        ends: Instant,
    },
    Paused {
        left: Duration,
    },
    /// The time is up, and nobody has seen it yet.
    Over,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct WorkTimer {
    minutes: u32,
    state: State,
}

impl Default for WorkTimer {
    fn default() -> Self {
        Self::new()
    }
}

impl WorkTimer {
    pub const fn new() -> Self {
        Self {
            minutes: USUAL,
            state: State::Idle,
        }
    }

    pub fn minutes(&self) -> u32 {
        self.minutes
    }

    pub fn state(&self) -> State {
        self.state
    }

    /// Back to the usual time, unless it is under way.
    pub fn open(&mut self) {
        if self.state == State::Idle {
            self.minutes = USUAL;
        }
    }

    /// One step more or less; whether the time changed.
    pub fn step(&mut self, more: bool) -> bool {
        if self.state != State::Idle {
            return false;
        }
        let before = self.minutes;
        self.minutes = if more { before + STEP } else { before - STEP }.clamp(LEAST, MOST);
        self.minutes != before
    }

    pub fn start(&mut self, now: Instant) {
        let lasts = Duration::from_secs(u64::from(self.minutes) * 60);
        self.state = State::Running { ends: now + lasts };
    }

    /// Counts down from any number of minutes, whatever it was doing.
    pub fn start_for(&mut self, minutes: u32, now: Instant) {
        self.minutes = minutes;
        self.start(now);
    }

    /// Stops the countdown where it is, or goes on from there.
    pub fn pause(&mut self, now: Instant) {
        self.state = match self.state {
            State::Running { ends } => State::Paused {
                left: ends.saturating_duration_since(now),
            },
            State::Paused { left } => State::Running { ends: now + left },
            other => other,
        };
    }

    /// No countdown, whatever it was doing.
    pub fn cancel(&mut self) {
        self.state = State::Idle;
    }

    /// Whether the time has run out since the last call.
    pub fn ran_out(&mut self, now: Instant) -> bool {
        let over = matches!(self.state, State::Running { ends } if ends <= now);
        if over {
            self.state = State::Over;
        }
        over
    }

    /// The time left as it shows, "24:59": whole seconds, rounded up.
    pub fn shown(&self, now: Instant) -> Option<String> {
        let seconds = whole_seconds(self.left(now)?);
        Some(format!("{}:{:02}", seconds / 60, seconds % 60))
    }

    /// How much of the time is left, from 1 to 0.
    pub fn part_left(&self, now: Instant) -> Option<f32> {
        let whole = f32::max(self.minutes as f32 * 60.0, 1.0);
        Some((self.left(now)?.as_secs_f32() / whole).clamp(0.0, 1.0))
    }

    /// How long until what it shows changes.
    pub fn wait(&self, now: Instant) -> Option<Duration> {
        if !matches!(self.state, State::Running { .. }) {
            return None;
        }
        let left = self.left(now)?;
        let next = Duration::from_secs(whole_seconds(left).saturating_sub(1));
        Some(left - next)
    }

    fn left(&self, now: Instant) -> Option<Duration> {
        match self.state {
            State::Running { ends } => Some(ends.saturating_duration_since(now)),
            State::Paused { left } => Some(left),
            State::Idle | State::Over => None,
        }
    }
}

fn whole_seconds(left: Duration) -> u64 {
    left.as_secs() + u64::from(left.subsec_nanos() > 0)
}

#[cfg(test)]
mod tests {
    use super::*;

    const SECOND: Duration = Duration::from_secs(1);

    fn running(minutes_more: u32) -> (WorkTimer, Instant) {
        let (mut timer, now) = (WorkTimer::new(), Instant::now());
        for _ in 0..minutes_more / STEP {
            timer.step(true);
        }
        timer.start(now);
        (timer, now)
    }

    #[test]
    fn it_should_offer_25_minutes_every_time() {
        let mut timer = WorkTimer::new();
        assert_eq!(timer.minutes(), 25);
        timer.step(true);
        timer.step(true);
        timer.open();
        assert_eq!(timer.minutes(), 25);
    }

    #[test]
    fn a_step_should_be_five_minutes_either_way() {
        let mut timer = WorkTimer::new();
        assert!(timer.step(true));
        assert_eq!(timer.minutes(), 30);
        assert!(timer.step(false) && timer.step(false));
        assert_eq!(timer.minutes(), 20);
    }

    #[test]
    fn steps_should_stop_at_five_minutes_and_two_hours() {
        let mut timer = WorkTimer::new();
        assert_eq!((0..50).filter(|_| timer.step(false)).count(), 4);
        assert_eq!(timer.minutes(), 5);
        assert_eq!((0..50).filter(|_| timer.step(true)).count(), 23);
        assert_eq!(timer.minutes(), 120);
    }

    #[test]
    fn the_time_should_not_change_while_it_counts() {
        let (mut timer, now) = running(0);
        assert!(!timer.step(true));
        timer.open();
        assert_eq!(timer.shown(now).as_deref(), Some("25:00"));
    }

    #[test]
    fn it_should_tell_how_much_is_left() {
        let (mut timer, now) = running(0);
        assert_eq!(timer.part_left(now), Some(1.0));
        assert_eq!(timer.part_left(now + SECOND * 750), Some(0.5));
        assert_eq!(timer.part_left(now + SECOND * 9000), Some(0.0));
        timer.pause(now + SECOND * 375);
        assert_eq!(timer.part_left(now + SECOND * 9000), Some(0.75));
        timer.start_for(1, now);
        assert_eq!(timer.part_left(now + SECOND * 15), Some(0.75));
        timer.cancel();
        assert_eq!(timer.part_left(now), None);
    }

    #[test]
    fn it_should_count_down_in_whole_seconds() {
        let (timer, now) = running(0);
        for (after, shown) in [
            (Duration::ZERO, "25:00"),
            (Duration::from_millis(1), "25:00"),
            (SECOND, "24:59"),
            (SECOND * 1491, "0:09"),
            (Duration::from_millis(1_499_999), "0:01"),
            (SECOND * 1500, "0:00"),
        ] {
            assert_eq!(timer.shown(now + after).as_deref(), Some(shown));
        }
        let (timer, now) = running(95);
        assert_eq!(timer.shown(now).as_deref(), Some("120:00"));
        assert_eq!(WorkTimer::new().shown(now), None);
    }

    #[test]
    fn it_should_wake_when_the_next_second_shows() {
        let (timer, now) = running(0);
        for after in [0, 1, 400, 999, 1000, 1_499_300] {
            let at = now + Duration::from_millis(after);
            let wait = timer.wait(at).unwrap_or_default();
            assert!(wait > Duration::ZERO && wait <= SECOND, "{after}: {wait:?}");
            let next = at + wait;
            assert_ne!(timer.shown(at), timer.shown(next), "{after}");
            let just_before = next - Duration::from_micros(1);
            assert_eq!(timer.shown(at), timer.shown(just_before), "{after}");
        }
        assert_eq!(WorkTimer::new().wait(now), None);
    }

    #[test]
    fn running_out_should_be_told_once() {
        let (mut timer, now) = running(0);
        assert!(!timer.ran_out(now + SECOND * 1499));
        // The computer may have slept through the end.
        assert!(timer.ran_out(now + SECOND * 9000));
        assert_eq!(timer.state(), State::Over);
        assert!(!timer.ran_out(now + SECOND * 9001));
        assert_eq!(timer.wait(now + SECOND * 9001), None);
        assert_eq!(timer.shown(now + SECOND * 9001), None);
        timer.cancel();
        assert_eq!(timer.state(), State::Idle);
    }

    #[test]
    fn a_pause_should_keep_what_is_left() {
        let (mut timer, now) = running(0);
        timer.pause(now + SECOND * 60);
        let later = now + SECOND * 5000;
        assert_eq!(timer.shown(later).as_deref(), Some("24:00"));
        assert!(!timer.ran_out(later) && timer.wait(later).is_none());
        timer.pause(later);
        assert_eq!(timer.shown(later + SECOND).as_deref(), Some("23:59"));
        assert!(timer.ran_out(later + SECOND * 1440));
    }

    #[test]
    fn a_pause_without_a_countdown_should_do_nothing() {
        let mut timer = WorkTimer::new();
        timer.pause(Instant::now());
        assert_eq!(timer.state(), State::Idle);
    }

    #[test]
    fn a_card_should_take_the_timer_over_for_as_long_as_it_takes() {
        let (mut timer, now) = running(0);
        timer.start_for(180, now + SECOND);
        assert_eq!(timer.shown(now + SECOND).as_deref(), Some("180:00"));
        timer.cancel();
        timer.open();
        assert_eq!(timer.minutes(), USUAL, "the menu bar offers the usual time");
    }
}
