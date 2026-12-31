//! The icons of the start menu's hundreds of apps, at the sizes they are
//! drawn. They are read on threads of their own, those in view first, and
//! kept from then on.
use muelle_shell::{custom_icons, icon_cache::IconCache, icons::IconImage, imagery, power};
use std::{
    collections::{HashMap, HashSet, VecDeque},
    path::PathBuf,
    rc::Rc,
    sync::{Arc, Condvar, Mutex, MutexGuard},
    thread,
    time::Duration,
};
use windows::Win32::System::Com::{COINIT_APARTMENTTHREADED, CoInitializeEx, CoUninitialize};

const WORKERS: usize = 3;
/// How long a thread waits for more to do before it ends.
const IDLE: Duration = Duration::from_secs(4);

/// One icon: what opens the app, the picture chosen for it, and how large.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Wanted {
    pub id: String,
    pub chosen: Option<PathBuf>,
    /// In pixels.
    pub side: u32,
}

#[derive(Default)]
struct Desk {
    waiting: VecDeque<Wanted>,
    done: Vec<(Wanted, Option<IconImage>)>,
    workers: usize,
}

type Load = fn(&Wanted) -> Option<IconImage>;

pub struct Pictures {
    /// `None`: it has no icon that can be read.
    have: HashMap<Wanted, Option<Rc<IconImage>>>,
    asked: HashSet<Wanted>,
    desk: Arc<(Mutex<Desk>, Condvar)>,
    load: Load,
    /// Told from another thread when some are done.
    tell: fn(),
}

impl Pictures {
    /// Reads nothing yet.
    pub fn new(tell: fn()) -> Self {
        Self::reading(load, tell)
    }

    fn reading(load: Load, tell: fn()) -> Self {
        Self {
            have: HashMap::new(),
            asked: HashSet::new(),
            desk: Arc::default(),
            load,
            tell,
        }
    }

    /// The icon, if it has been read; `Some(None)` if it cannot be.
    pub fn get(&self, wanted: &Wanted) -> Option<Option<Rc<IconImage>>> {
        self.have.get(wanted).cloned()
    }

    /// Reads these before any that were asked for earlier.
    pub fn ask(&mut self, wanted: Vec<Wanted>) {
        let mut desk = lock(&self.desk.0);
        let mut first = VecDeque::new();
        for one in wanted {
            if self.have.contains_key(&one) {
                continue;
            }
            let is_new = self.asked.insert(one.clone());
            let place = desk.waiting.iter().position(|other| *other == one);
            // Asked for before and not waiting: it is being read.
            if is_new || place.and_then(|at| desk.waiting.remove(at)).is_some() {
                first.push_back(one);
            }
        }
        if first.is_empty() {
            return;
        }
        first.append(&mut desk.waiting);
        desk.waiting = first;
        let needed = desk.waiting.len().min(WORKERS);
        while desk.workers < needed {
            let (shared, load, tell) = (Arc::clone(&self.desk), self.load, self.tell);
            let started = thread::Builder::new()
                .name("muelle-start-icons".into())
                .spawn(move || work(&shared, load, tell));
            if let Err(error) = started {
                muelle_shell::log::line(&format!("menú de inicio: iconos: {error}"));
                break;
            }
            desk.workers += 1;
        }
        self.desk.1.notify_all();
    }

    /// Takes in what has been read; whether that was anything.
    pub fn collect(&mut self) -> bool {
        let done = std::mem::take(&mut lock(&self.desk.0).done);
        let any = !done.is_empty();
        for (wanted, image) in done {
            self.asked.remove(&wanted);
            self.have.insert(wanted, image.map(Rc::new));
        }
        any
    }

    #[cfg(test)]
    pub fn put(&mut self, wanted: Wanted, image: Option<IconImage>) {
        self.have.insert(wanted, image.map(Rc::new));
    }

    /// How much memory they take, in bytes.
    #[cfg(test)]
    pub fn weight(&self) -> usize {
        self.have
            .values()
            .flatten()
            .map(|image| image.bgra.len())
            .sum()
    }
}

fn lock(desk: &Mutex<Desk>) -> MutexGuard<'_, Desk> {
    desk.lock().unwrap_or_else(|error| error.into_inner())
}

fn work(shared: &(Mutex<Desk>, Condvar), load: Load, tell: fn()) {
    power::set_thread_efficiency(false);
    // SAFETY: The thread's own apartment, left again below once every shell
    // object is gone.
    let com = unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) };
    let mut desk = lock(&shared.0);
    loop {
        if let Some(wanted) = desk.waiting.pop_front() {
            // Nobody waits for a shell extension with the desk in their hands.
            drop(desk);
            let image = com.is_ok().then(|| load(&wanted)).flatten();
            desk = lock(&shared.0);
            desk.done.push((wanted, image));
            if desk.done.len() == 1 {
                tell();
            }
            continue;
        }
        let (again, waited) = shared
            .1
            .wait_timeout(desk, IDLE)
            .unwrap_or_else(|error| error.into_inner());
        desk = again;
        if waited.timed_out() && desk.waiting.is_empty() {
            break;
        }
    }
    desk.workers -= 1;
    drop(desk);
    if com.is_ok() {
        // SAFETY: Balances the call above.
        unsafe { CoUninitialize() };
    }
}

fn load(wanted: &Wanted) -> Option<IconImage> {
    let chosen = wanted.chosen.as_ref().and_then(|path| {
        let icon = custom_icons::load(path, crate::assets::ICON_SIZE)?;
        imagery::scaled(&icon, wanted.side)
    });
    chosen.or_else(|| IconCache::default().small(&wanted.id, wanted.side).ok())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicUsize, Ordering};

    fn wanted(id: &str) -> Wanted {
        Wanted {
            id: id.into(),
            chosen: None,
            side: 2,
        }
    }

    fn wait_for(pictures: &mut Pictures, ids: &[&str]) {
        for _ in 0..500 {
            pictures.collect();
            if ids.iter().all(|id| pictures.get(&wanted(id)).is_some()) {
                return;
            }
            thread::sleep(Duration::from_millis(4));
        }
        panic!("not read in time");
    }

    #[test]
    fn each_icon_should_be_read_once_and_kept() {
        static READ: AtomicUsize = AtomicUsize::new(0);
        static TOLD: AtomicUsize = AtomicUsize::new(0);
        fn load(wanted: &Wanted) -> Option<IconImage> {
            READ.fetch_add(1, Ordering::Relaxed);
            (wanted.id != "none").then(|| IconImage {
                width: 2,
                height: 2,
                bgra: vec![9; 16],
            })
        }
        fn told() {
            TOLD.fetch_add(1, Ordering::Relaxed);
        }
        let mut pictures = Pictures::reading(load, told);
        assert!(pictures.get(&wanted("a")).is_none() && !pictures.collect());
        pictures.ask(vec![wanted("a"), wanted("b"), wanted("none")]);
        pictures.ask(vec![wanted("b"), wanted("a")]);
        wait_for(&mut pictures, &["a", "b", "none"]);
        pictures.ask(vec![wanted("a"), wanted("none")]);
        thread::sleep(Duration::from_millis(30));
        assert_eq!(READ.load(Ordering::Relaxed), 3);
        assert!(TOLD.load(Ordering::Relaxed) >= 1);
        assert!(matches!(pictures.get(&wanted("a")), Some(Some(_))));
        assert!(matches!(pictures.get(&wanted("none")), Some(None)));
        assert_eq!(pictures.weight(), 32);
    }

    #[test]
    fn what_is_in_view_now_should_come_first() {
        // Nobody reads: the order they wait in is what counts.
        let mut pictures = Pictures::reading(|_| None, || {});
        lock(&pictures.desk.0).workers = WORKERS;
        pictures.ask(vec![wanted("a"), wanted("b"), wanted("c")]);
        pictures.ask(vec![wanted("d"), wanted("c")]);
        let waiting: Vec<String> = lock(&pictures.desk.0)
            .waiting
            .iter()
            .map(|one| one.id.clone())
            .collect();
        assert_eq!(waiting, ["d", "c", "a", "b"]);
    }
}
