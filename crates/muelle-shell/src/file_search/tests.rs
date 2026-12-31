#![allow(clippy::unwrap_used)]
use super::*;
use std::{
    cell::RefCell,
    sync::atomic::{AtomicUsize, Ordering},
    time::{Duration, Instant},
};

fn row(path: &str, changed: u64) -> Row {
    Row {
        address: format!("file:{}", path.replace('\\', "/")),
        changed,
        words: String::new(),
    }
}

fn names(found: &[Found]) -> Vec<&str> {
    found.iter().map(|one| one.name.as_str()).collect()
}

/// What `look_for` gives, from made-up rows.
fn answers(typed: &str, source: impl Fn(Question) -> Vec<Row>) -> (Vec<Answer>, Vec<Question>) {
    let (mut answers, asked) = (Vec::new(), RefCell::new(Vec::new()));
    look_for(
        typed,
        &mut Openers::default(),
        &mut |question, _, _| {
            asked.borrow_mut().push(question);
            Ok(source(question))
        },
        &|| false,
        &mut |answer| answers.push(answer),
    );
    (answers, asked.into_inner())
}

#[test]
fn what_people_made_should_come_before_what_programs_made() {
    let (answers, _) = answers("mix", |question| match question {
        Question::Documents => vec![
            row(r"C:\Users\Me\web\node_modules\mix\readme.md", 900),
            row(r"C:\Users\Me\Music\New mix.flp", 800),
            row(r"C:\Users\Me\Documents\Mix notes.txt", 100),
        ],
        Question::Folders => vec![
            row(r"C:\Users\Me\AppData\Local\Mix", 900),
            row(r"C:\Users\Me\Music\Mixes", 10),
        ],
        Question::Inside => vec![Row {
            words: "Turn the lead down.\r\nThen mix it again, and louder.".into(),
            ..row(r"C:\Users\Me\Documents\To do.txt", 700)
        }],
        Question::Names => vec![
            row(r"C:\Samples\Mix kick.wav", 950),
            row(r"C:\Users\Me\Music\New mix.flp", 800),
        ],
    });
    // Twice: names first, and all of it at the end.
    let [first, last] = answers.as_slice() else {
        panic!("{} answers", answers.len());
    };
    assert_eq!(names(&first.files), ["New mix.flp", "Mix notes.txt"]);
    assert_eq!(names(&first.folders), ["Mixes", "Mix"]);
    assert!(!first.whole && last.whole);
    assert_eq!(first.folders, last.folders);
    assert_eq!(
        names(&last.files),
        [
            "New mix.flp",
            "Mix notes.txt",
            "To do.txt",
            "Mix kick.wav",
            "readme.md"
        ]
    );
    let inside: Vec<_> = last.files.iter().map(|one| one.inside.as_deref()).collect();
    let place = "the lead down. Then mix it again, and louder.";
    assert_eq!(inside, [None, None, Some(place), None, None]);
    assert_eq!(last.files[0].path, r"C:\Users\Me\Music\New mix.flp");
}

#[test]
fn words_inside_should_wait_for_the_third_letter() {
    let asked = |typed: &str| answers(typed, |_| Vec::new()).1;
    assert!(!asked("mi").contains(&Question::Inside));
    assert!(asked("mix").contains(&Question::Inside));
    assert!(asked("a mix").contains(&Question::Inside));
    // Nothing to look for: the answer is there at once, and is empty.
    let (answers, asked) = answers(" -'\" ", |_| vec![row(r"C:\a\b.txt", 1)]);
    assert!(asked.is_empty());
    assert_eq!(answers.len(), 1);
    assert!(answers[0].whole && answers[0].files.is_empty());
}

#[test]
fn an_index_that_fails_should_be_asked_only_once() {
    let mut answers = Vec::new();
    let mut asked = 0;
    look_for(
        "mix",
        &mut Openers::default(),
        &mut |_, _, _| {
            asked += 1;
            Err(windows::Win32::Foundation::E_FAIL.into())
        },
        &|| false,
        &mut |answer| answers.push(answer),
    );
    assert_eq!(asked, 1);
    assert!(answers.last().is_some_and(|last| last.whole));
}

#[test]
fn a_newer_letter_should_drop_the_older_question() {
    static TOLD: AtomicUsize = AtomicUsize::new(0);
    let desk = Shared::default();
    let search = FileSearch {
        desk: Arc::clone(&desk),
    };
    let (entered, waits) = std::sync::mpsc::channel();
    let (go, gate) = std::sync::mpsc::channel::<()>();
    let shared = Arc::clone(&desk);
    let work = thread::spawn(move || {
        let tell = || {
            TOLD.fetch_add(1, Ordering::SeqCst);
        };
        let source: Source<'_> = &mut |question, words, stop| {
            if question == Question::Documents && words == ["m"] {
                entered.send(()).unwrap();
                gate.recv().unwrap();
                assert!(stop(), "it does not hear of the newer one");
            }
            Ok(vec![row(&format!(r"C:\a\{}.txt", words[0]), 5)])
        };
        serve(&shared, tell, &mut Openers::default(), source);
    });
    search.ask("m");
    waits.recv().unwrap();
    search.ask("mi");
    go.send(()).unwrap();
    let before = Instant::now();
    let answer = loop {
        match search.take() {
            Some(answer) if answer.whole => break answer,
            _ => assert!(before.elapsed() < Duration::from_secs(5), "no answer"),
        }
        thread::sleep(Duration::from_millis(2));
    };
    assert_eq!(answer.typed, "mi");
    assert_eq!(names(&answer.files), ["mi.txt"]);
    assert_eq!(TOLD.load(Ordering::SeqCst), 2, "the first one was given");
    drop(search);
    work.join().unwrap();
}

#[test]
fn only_letters_and_digits_should_reach_the_question() {
    assert_eq!(words_of("  Final-mix_2 (v3)"), ["final", "mix", "2", "v3"]);
    assert_eq!(words_of("it's 100%*"), ["it", "s", "100"]);
    assert!(words_of("\"' ; -- ").is_empty());
    assert_eq!(words_of("Ærø Ünder"), ["ærø", "ünder"]);
}

#[test]
fn an_address_should_become_a_path() {
    let path = |address| path_of(address);
    assert_eq!(
        path("file:C:/Users/Me/a b.txt").as_deref(),
        Some(r"C:\Users\Me\a b.txt")
    );
    assert_eq!(path("file:///D:/a.txt").as_deref(), Some(r"D:\a.txt"));
    assert_eq!(path("mapi://{x}/y"), None);
    assert_eq!(path("file:"), None);
}

#[test]
fn programs_folders_should_be_known() {
    for theirs in [
        r"c:\users\me\appdata\roaming\x\a.txt",
        r"c:\code\web\node_modules\a\readme.md",
        r"c:\users\me\.cargo\registry\readme.md",
        r"c:\code\app\target\debug\notes.txt",
        r"d:\program files\x\manual.pdf",
        r"c:\users\me\pictures\desktop.ini",
    ] {
        assert!(is_workings(theirs), "{theirs}");
    }
    for own in [
        r"c:\users\me\documents\windows tips.txt",
        r"c:\users\me\music\.notes.txt",
        r"d:\projects\targets\plan.docx",
    ] {
        assert!(!is_workings(own), "{own}");
    }
}

#[test]
fn the_place_should_begin_a_few_words_before() {
    let words = ["mix".to_owned()];
    let text = "One two three four five six (Mixdown) eight\r\n\r\nnine.";
    assert_eq!(
        around(text, &words).as_deref(),
        Some("three four five six (Mixdown) eight nine.")
    );
    assert_eq!(around("remixed only", &words), None);
    let long = format!("mix {}", "x".repeat(5000));
    assert!(around(&long, &words).unwrap().chars().count() < 200);
}

#[test]
fn a_text_should_be_read_however_it_was_saved() {
    let file = std::env::temp_dir().join(format!("muelle-words-{}.txt", std::process::id()));
    let path = file.to_string_lossy().into_owned();
    std::fs::write(&file, "plain mix").unwrap();
    let plain = read_start(&path);
    let wide: Vec<u8> = [0xff, 0xfe]
        .into_iter()
        .chain("wide mix".encode_utf16().flat_map(u16::to_le_bytes))
        .collect();
    std::fs::write(&file, wide).unwrap();
    let wide = read_start(&path);
    std::fs::remove_file(&file).unwrap();
    assert_eq!(plain.as_deref(), Some("plain mix"));
    assert_eq!(wide.as_deref(), Some("wide mix"));
    assert_eq!(read_start(&path), None);
}

/// The thread and all, as the start menu uses it.
#[test]
#[ignore = "asks the index of this PC; prints counts and times"]
fn native_search_should_answer_the_newest_question() -> std::io::Result<()> {
    static TOLD: AtomicUsize = AtomicUsize::new(0);
    let search = FileSearch::start(|| {
        TOLD.fetch_add(1, Ordering::SeqCst);
    })?;
    // As fast as anyone types.
    for typed in ["d", "do", "doc"] {
        search.ask(typed);
        thread::sleep(Duration::from_millis(60));
    }
    let before = Instant::now();
    let answer = loop {
        match search.take() {
            Some(answer) if answer.whole => break answer,
            _ => assert!(before.elapsed() < Duration::from_secs(10), "no answer"),
        }
        thread::sleep(Duration::from_millis(5));
    };
    println!(
        "{} files, {} folders {:?} after the last letter; told {} times",
        answer.files.len(),
        answer.folders.len(),
        before.elapsed(),
        TOLD.load(Ordering::SeqCst)
    );
    assert_eq!(answer.typed, "doc");
    Ok(())
}

/// Counts and times only: no name of a file is written anywhere.
#[test]
#[ignore = "asks the index of this PC; prints counts and times"]
fn native_index_of_this_pc_should_answer() -> std::result::Result<(), Box<dyn std::error::Error>> {
    // SAFETY: COM for this thread, which ends with the test.
    unsafe { CoInitializeEx(None, COINIT_MULTITHREADED).ok()? };
    let before = Instant::now();
    let mut index = Some(Index::open()?);
    println!("connected in {:?}", before.elapsed());
    let mut openers = Openers::default();
    for typed in [
        "s",
        "mi",
        "mix",
        "read",
        "kick",
        "final mix",
        "track",
        "2026",
        "zqxjk",
    ] {
        let before = Instant::now();
        let mut steps = Vec::new();
        let mut last = Answer::default();
        look_for(
            typed,
            &mut openers,
            &mut |question, words, stop| {
                let before = Instant::now();
                let rows = ask(&mut index, question, words, stop)?;
                steps.push(format!(
                    "{question:?} {} in {:?}",
                    rows.len(),
                    before.elapsed()
                ));
                Ok(rows)
            },
            &|| false,
            &mut |answer| {
                println!("  {typed}: given after {:?}", before.elapsed());
                last = answer;
            },
        );
        let there = |list: &[Found]| {
            let there = list
                .iter()
                .filter(|one| std::path::Path::new(&one.path).exists());
            format!("{} of {} there", there.count(), list.len())
        };
        let inside = last.files.iter().filter_map(|one| one.inside.as_deref());
        let known = inside.clone().filter(|place| !place.is_empty()).count();
        println!(
            "{typed}: {}; files {}, folders {}, inside {} ({known} with their place), \
             with an app {}",
            steps.join(", "),
            there(&last.files),
            there(&last.folders),
            inside.count(),
            last.files.iter().filter(|one| one.opener.is_some()).count(),
        );
        assert!(typed != "s" || !last.files.is_empty(), "the index is empty");
        assert!(last.files.iter().all(|one| one.changed < 4_000_000_000));
    }
    Ok(())
}
