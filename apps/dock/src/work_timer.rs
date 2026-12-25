//! The one work timer that every menu bar shows (`muelle_core::work_timer`).
//! Only the interface's thread uses it.
use muelle_core::work_timer::WorkTimer;
use std::cell::Cell;

thread_local! {
    static TIMER: Cell<WorkTimer> = const { Cell::new(WorkTimer::new()) };
}

pub fn get() -> WorkTimer {
    TIMER.get()
}

pub fn change<R>(change: impl FnOnce(&mut WorkTimer) -> R) -> R {
    let mut timer = TIMER.get();
    let result = change(&mut timer);
    TIMER.set(timer);
    result
}
