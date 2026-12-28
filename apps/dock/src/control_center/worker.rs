//! Does what takes Windows a while, on a thread of its own and at most a
//! hundred times a second: the apps' volumes and icons, and the brightness of
//! HDR displays. It ends with the panel, and sleeps unless there is work.
use anyhow::Result;
use muelle_shell::{
    app_volumes::{AppSound, Mixer},
    hdr::Displays,
    icons::{self, IconImage},
};
use std::{
    collections::HashSet,
    sync::mpsc::{Receiver, RecvTimeoutError, Sender, channel},
    time::{Duration, Instant},
};
use windows::Win32::System::Com::{COINIT_APARTMENTTHREADED, CoInitializeEx, CoUninitialize};

/// How often the apps are read again while they are listed.
const EACH: Duration = Duration::from_secs(1);
/// Sooner after a change of ours.
const SOON: Duration = Duration::from_millis(200);
/// From one change to the next.
const PAUSE: Duration = Duration::from_millis(10);

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Order {
    /// Whether the apps are listed.
    List(bool),
    Volume(String, u8),
    Mute(String, bool),
    /// And whether it has been let go.
    Brightness(u8, bool),
}

pub enum Report {
    Apps(Vec<AppSound>),
    Icon(String, IconImage),
}

pub struct Worker {
    orders: Sender<(u32, Order)>,
    reports: Receiver<(u32, Report)>,
    /// How many orders it was given.
    asked: u32,
}

impl Worker {
    /// `tell` is called on the thread, after a report. `side`: how large the
    /// icons are, in pixels.
    pub fn start(
        displays: Option<Displays>,
        side: u32,
        tell: impl Fn() + Send + 'static,
    ) -> Result<Self> {
        let (orders, incoming) = channel();
        let (outgoing, reports) = channel();
        std::thread::Builder::new()
            .name("muelle-controls".into())
            .spawn(move || {
                // SAFETY: Balanced below, once everything of COM's is gone.
                let com = unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) };
                work(&incoming, displays.as_ref(), side, |seen, report| {
                    if outgoing.send((seen, report)).is_ok() {
                        tell();
                    }
                });
                if com.is_ok() {
                    // SAFETY: Pairs the one above.
                    unsafe { CoUninitialize() };
                }
            })?;
        Ok(Self {
            orders,
            reports,
            asked: 0,
        })
    }

    pub fn ask(&mut self, order: Order) {
        self.asked = self.asked.wrapping_add(1);
        let _ = self.orders.send((self.asked, order));
    }

    /// What came in, without what our own later orders have overtaken.
    pub fn reports(&self) -> Vec<Report> {
        let current = |(seen, report)| match report {
            Report::Apps(_) if seen != self.asked => None,
            report => Some(report),
        };
        self.reports.try_iter().filter_map(current).collect()
    }
}

/// Only the last of the orders for each thing matters.
fn newest(orders: Vec<Order>) -> Vec<Order> {
    let same = |a: &Order, b: &Order| match (a, b) {
        (Order::List(_), Order::List(_)) | (Order::Brightness(..), Order::Brightness(..)) => true,
        (Order::Volume(a, _), Order::Volume(b, _)) | (Order::Mute(a, _), Order::Mute(b, _)) => {
            a == b
        }
        _ => false,
    };
    let mut kept: Vec<Order> = Vec::with_capacity(orders.len());
    for order in orders {
        kept.retain(|old| !same(old, &order));
        kept.push(order);
    }
    kept
}

fn work(
    orders: &Receiver<(u32, Order)>,
    displays: Option<&Displays>,
    side: u32,
    report: impl Fn(u32, Report),
) {
    let (mut mixer, mut seen, mut wait) = (None::<Mixer>, 0, EACH);
    let mut known: HashSet<String> = HashSet::new();
    loop {
        let first = if mixer.is_some() {
            orders.recv_timeout(wait)
        } else {
            orders.recv().map_err(|_| RecvTimeoutError::Disconnected)
        };
        match first {
            Err(RecvTimeoutError::Disconnected) => return,
            Err(RecvTimeoutError::Timeout) => {}
            Ok(first) => {
                let start = Instant::now();
                let all: Vec<_> = std::iter::once(first).chain(orders.try_iter()).collect();
                seen = all.last().map_or(seen, |(number, _)| *number);
                let mut listed = false;
                for order in newest(all.into_iter().map(|(_, order)| order).collect()) {
                    match (order, &mixer) {
                        (Order::List(on), _) => {
                            (mixer, listed) = (on.then(Mixer::new), on);
                            known.clear();
                        }
                        (Order::Volume(program, percent), Some(mixer)) => {
                            mixer.set(&program, percent);
                        }
                        (Order::Mute(program, mute), Some(mixer)) => mixer.mute(&program, mute),
                        (Order::Brightness(percent, last), _) => {
                            if let Some(displays) = displays {
                                displays.set(percent, last);
                            }
                        }
                        (Order::Volume(..) | Order::Mute(..), None) => {}
                    }
                }
                if !listed {
                    std::thread::sleep(PAUSE.saturating_sub(start.elapsed()));
                    wait = SOON;
                    continue;
                }
            }
        }
        wait = EACH;
        let Some(mixer) = &mut mixer else {
            continue;
        };
        let apps = mixer.refresh();
        let programs: Vec<String> = apps.iter().map(|app| app.program.clone()).collect();
        report(seen, Report::Apps(apps));
        for program in programs {
            if known.contains(&program) {
                continue;
            }
            if let Ok(icon) = icons::load_icon(&program, side) {
                report(seen, Report::Icon(program.clone(), icon));
            }
            known.insert(program);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_newest_order_for_each_thing_should_count() {
        let volume = |program: &str, percent| Order::Volume(program.into(), percent);
        let mute = |program: &str, mute| Order::Mute(program.into(), mute);
        let orders = vec![
            volume("a", 10),
            mute("a", true),
            volume("b", 20),
            Order::Brightness(30, false),
            volume("a", 11),
            Order::Brightness(31, true),
            mute("a", false),
        ];
        let left = [
            volume("b", 20),
            volume("a", 11),
            Order::Brightness(31, true),
            mute("a", false),
        ];
        assert_eq!(newest(orders), left);
    }

    #[test]
    fn what_was_overtaken_should_not_be_reported() -> Result<()> {
        let mut worker = Worker::start(None, 20, || {})?;
        // Without a display, and with nothing listed, this changes nothing.
        worker.ask(Order::Brightness(50, true));
        let (tell, reports) = channel();
        worker.reports = reports;
        tell.send((0, Report::Apps(Vec::new())))?;
        assert!(worker.reports().is_empty(), "from before the order");
        tell.send((1, Report::Apps(Vec::new())))?;
        assert_eq!(worker.reports().len(), 1);
        Ok(())
    }

    #[test]
    #[ignore = "reads the sounds of whoever runs it; changes nothing"]
    fn native_apps_are_listed_with_their_icons() -> Result<()> {
        let (tell, told) = channel();
        let mut worker = Worker::start(Displays::find(), 40, move || {
            let _ = tell.send(());
        })?;
        let start = Instant::now();
        worker.ask(Order::List(true));
        let (mut apps, mut icons) = (Vec::new(), 0);
        while start.elapsed() < Duration::from_millis(1500) {
            let _ = told.recv_timeout(Duration::from_millis(100));
            for report in worker.reports() {
                match report {
                    Report::Apps(now) => apps = now,
                    Report::Icon(_, icon) => {
                        assert_eq!((icon.width, icon.height), (40, 40));
                        icons += 1;
                    }
                }
            }
        }
        println!("{} apps, {icons} icons", apps.len());
        assert_eq!(apps.len(), icons);
        Ok(())
    }
}
