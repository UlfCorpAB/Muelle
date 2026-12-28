use super::*;
use anyhow::Context;

const COUNTING: Face = Face::Counting {
    digits: 5,
    paused: false,
};
const CONTROLS: Face = Face::Controls {
    digits: 5,
    paused: false,
};

/// Every bar worth trying: how wide, where the name on the left ends and
/// where the timer's icon does, in window pixels, with the scale.
fn bars(check: impl Fn(f32, f32, f32, f32)) {
    for scale in [1.0, 1.25, 1.5, 2.0] {
        for width in [1024.0, 1280.0, 1366.0, 1536.0, 1920.0, 2560.0, 3840.0] {
            for name in [14.0, 90.0, 260.0, 420.0] {
                for items in [180.0, 330.0, 480.0, 640.0, 800.0] {
                    let px = |logical: f32| (logical * scale).round();
                    // Too crowded for the bar as it is, without a timer.
                    if name + items + 60.0 < width {
                        check(px(width), px(name), px(width - items), scale);
                    }
                }
            }
        }
    }
}

#[test]
fn nothing_should_collide_or_leave_the_bar() {
    let sizes = |scale: f32| Sizes {
        number: 23.0 * scale,
        unit: 41.0 * scale,
        start: 58.0 * scale,
        time: 43.0 * scale,
        words: 82.0 * scale,
    };
    let islands = [(None, 0), (Some(164.0), 0), (None, 2), (Some(164.0), 2)];
    for style in [IslandStyle::Notch, IslandStyle::Bubble] {
        for face in [Face::Closed, Face::Setting, COUNTING, CONTROLS, Face::Over] {
            for (music, providers) in islands {
                bars(|width, name, right, scale| {
                    let island = Beside {
                        style,
                        scale,
                        width,
                        name_end: name,
                        music: music.map(|music| music * scale),
                        providers,
                    };
                    let sizes = sizes(scale);
                    let laid = |short| strip::strip(face, short, false, &sizes, scale).width;
                    let place = island.place(face, right, laid(false), laid(true));
                    let what = format!("{style:?} {face:?} {width} {name} {right} {scale}");
                    assert!(place.fit.left >= 0.0, "{what}");
                    assert!(place.fit.left < right && place.room_end < right, "{what}");
                    let [(_, first), (_, second)] = island.triggers(place.room_end, island.music);
                    for span in [first, second].into_iter().flatten() {
                        assert!(span.right <= place.fit.left, "{what}: {}", span.right);
                        assert!(span.left >= name, "{what}: {}", span.left);
                    }
                    if !place.fit.over_name && face != Face::Closed {
                        assert!(place.fit.left >= name, "{what}");
                    }
                });
            }
        }
    }
}

#[test]
fn the_notch_should_only_move_when_the_short_form_needs_it() {
    let island = |width| Beside {
        style: IslandStyle::Notch,
        scale: 1.0,
        width,
        name_end: 90.0,
        music: Some(164.0),
        providers: 2,
    };
    let notch_end = |island: &Beside, room_end| {
        let [_, (_, usage)] = island.triggers(room_end, island.music);
        usage.map(|span| span.right)
    };
    let (wide, laptop) = (island(1920.0), island(1366.0));
    let closed = |island: &Beside, right| island.place(Face::Closed, right, 22.0, 22.0).room_end;
    let open = |island: &Beside, right| island.place(Face::Setting, right, 170.0, 116.0);
    // Plenty of room: in full, and the notch stays where it is.
    let place = open(&wide, 1540.0);
    assert!(!place.fit.short);
    assert_eq!(
        notch_end(&wide, place.room_end),
        notch_end(&wide, closed(&wide, 1540.0))
    );
    // Room for the short form only.
    let place = open(&laptop, 1070.0);
    assert!(place.fit.short);
    assert_eq!(
        notch_end(&laptop, place.room_end),
        notch_end(&laptop, closed(&laptop, 1070.0))
    );
    // Not even for that: the notch makes way.
    let place = open(&laptop, 960.0);
    assert!(place.fit.short);
    assert!(notch_end(&laptop, place.room_end) < notch_end(&laptop, closed(&laptop, 960.0)));
}

fn fixture() -> Result<(windows::System::DispatcherQueueController, Gfx, MenuBar)> {
    let (queue, gfx) = crate::gfx::lock_clock::private_gfx()?;
    let mut bar = MenuBar::create(&gfx, false, false, true, MenuBarWidgets::default())?;
    bar.set_visible(false)?;
    Ok((queue, gfx, bar))
}

/// The middle of the timer's part that does `press`.
fn at(bar: &MenuBar, press: Press) -> Result<f32> {
    bar.zones
        .iter()
        .find(|(_, _, action)| *action == Action::Timer(press))
        .map(|(left, right, _)| (left + right) / 2.0)
        .with_context(|| format!("no {press:?} on the timer"))
}

/// A song playing, with its lyrics, and an AI usage.
fn busy(look: &mut Look) {
    look.track = Some(Track::test_fixture());
    look.active_providers.0[Provider::Claude as usize] = true;
    look.widgets.live_lyrics = true;
    look.lyrics = lyrics::State::Found(Arc::new(lyrics::Sheet::test(&[
        (0, "The line that is being sung now"),
        (90_000, "And the next"),
    ])));
}

fn face(bar: &MenuBar) -> Option<Face> {
    bar.look.as_ref().map(|look| look.timer)
}

#[test]
#[ignore = "Hidden compositor fixture; opens no window"]
fn native_timer_opens_starts_and_ends_on_every_bar() -> Result<()> {
    let (_queue, gfx, mut bar) = fixture()?;
    let screen = bar.look.as_ref().context("initial look")?.screen;
    bar.set_displays(&gfx, &[screen])?;
    let height = bar.visual_height;
    let click = |bar: &mut MenuBar, press| -> Result<()> {
        let x = at(bar, press)?;
        bar.click(&gfx, x, 10.0)?;
        assert_eq!(bar.visual_height, height, "it stays in the bar");
        Ok(())
    };
    // Directly left of Caffeine.
    let zone = |bar: &MenuBar, wanted| {
        bar.zones
            .iter()
            .position(|(_, _, action)| *action == wanted)
    };
    let icon = zone(&bar, Action::Timer(Press::Icon)).context("timer zone")?;
    let coffee = zone(&bar, Action::Caffeine).context("caffeine zone")?;
    assert_eq!(icon, coffee + 1);
    assert!(bar.zones[icon].1 <= bar.zones[coffee].0);

    click(&mut bar, Press::Icon)?;
    assert_eq!(face(&bar), Some(Face::Setting));
    assert_eq!(face(&bar.mirrors[0]), Some(Face::Closed));
    // Only the number is another one after a step.
    let drawn = |bar: &MenuBar, key| {
        let shown = bar.timer.shown.as_ref()?;
        let piece = shown.pieces.iter().find(|piece| piece.key == key)?;
        Some(piece.content.clone())
    };
    let keys = [Key::Unit, Key::Less, Key::More, Key::Start];
    let still = |bar: &MenuBar| keys.map(|key| drawn(bar, key));
    let (before, number) = (still(&bar), drawn(&bar, Key::Number));
    click(&mut bar, Press::More)?;
    assert_eq!(work_timer::get().minutes(), 30);
    assert!(before.iter().any(Option::is_some) && still(&bar) == before);
    assert_ne!(drawn(&bar, Key::Number), number);
    click(&mut bar, Press::Less)?;
    assert_eq!(work_timer::get().minutes(), 25);

    click(&mut bar, Press::Start)?;
    for bar in std::iter::once(&bar).chain(&bar.mirrors) {
        assert_eq!(face(bar), Some(COUNTING));
    }
    // Its buttons come out only where it was clicked.
    click(&mut bar, Press::Icon)?;
    assert_eq!(face(&bar), Some(CONTROLS));
    assert_eq!(face(&bar.mirrors[0]), Some(COUNTING));
    click(&mut bar, Press::Pause)?;
    assert_eq!(
        face(&bar.mirrors[0]),
        Some(Face::Counting {
            digits: 5,
            paused: true
        })
    );
    click(&mut bar, Press::Pause)?;
    assert_eq!(face(&bar), Some(CONTROLS));
    // A click elsewhere only puts the buttons away.
    bar.dismiss_island(&gfx)?;
    assert_eq!(face(&bar), Some(COUNTING));
    click(&mut bar, Press::Icon)?;
    click(&mut bar, Press::Cancel)?;
    for bar in std::iter::once(&bar).chain(&bar.mirrors) {
        assert_eq!(face(bar), Some(Face::Closed));
    }

    // Open on the other display it is closed on this one, and it starts
    // there for both.
    click(&mut bar, Press::Icon)?;
    let copy = bar.mirrors[0].hwnd.0 as isize;
    let there = |bar: &mut MenuBar, press| {
        let x = at(&bar.mirrors[0], press)?;
        bar.with_bar(&gfx, copy, |bar| bar.click(&gfx, x, 10.0))
    };
    there(&mut bar, Press::Icon)?;
    assert_eq!(face(&bar), Some(Face::Closed));
    assert_eq!(face(&bar.mirrors[0]), Some(Face::Setting));
    there(&mut bar, Press::Start)?;
    for bar in std::iter::once(&bar).chain(&bar.mirrors) {
        assert_eq!(face(bar), Some(COUNTING));
    }
    // And back: one is open at a time.
    there(&mut bar, Press::Icon)?;
    click(&mut bar, Press::Icon)?;
    assert_eq!(face(&bar), Some(CONTROLS));
    assert_eq!(face(&bar.mirrors[0]), Some(COUNTING));

    // The end shows on both until it is clicked.
    let end = Instant::now() + Duration::from_secs(3 * 60 * 60);
    assert!(work_timer::change(|timer| timer.ran_out(end)));
    bar.timer_tick(&gfx)?;
    for bar in std::iter::once(&bar).chain(&bar.mirrors) {
        assert_eq!(face(bar), Some(Face::Over));
    }
    click(&mut bar, Press::Capsule)?;
    for bar in std::iter::once(&bar).chain(&bar.mirrors) {
        assert_eq!(face(bar), Some(Face::Closed));
    }
    assert_eq!(bar.visual_height, height);
    Ok(())
}

#[test]
#[ignore = "Hidden compositor fixture; opens no window"]
fn native_timer_shows_only_under_way_if_kept_in_the_control_center() -> Result<()> {
    let (_queue, gfx, mut bar) = fixture()?;
    let coffee = |bar: &MenuBar| {
        let zone = bar.zones.iter().find(|zone| zone.2 == Action::Caffeine);
        zone.map(|zone| zone.0)
    };
    let place = coffee(&bar);
    let widgets = MenuBarWidgets {
        work_timer: false,
        ..MenuBarWidgets::default()
    };
    bar.set_widgets(&gfx, widgets)?;
    assert!(at(&bar, Press::Icon).is_err(), "nothing to click");
    // Started from the panel, it shows and answers as ever; then it goes.
    work_timer::change(|timer| timer.start(Instant::now()));
    bar.timer_tick(&gfx)?;
    assert_eq!(face(&bar), Some(COUNTING));
    assert_eq!(coffee(&bar), place, "nothing else moves");
    for press in [Press::Icon, Press::Cancel] {
        let x = at(&bar, press)?;
        bar.click(&gfx, x, 10.0)?;
    }
    assert_eq!(face(&bar), Some(Face::Closed));
    assert!(at(&bar, Press::Icon).is_err());
    Ok(())
}

#[test]
#[ignore = "Hidden compositor fixture; opens no window"]
fn native_timer_closes_once_the_pointer_has_been_away() -> Result<()> {
    let (_queue, gfx, mut bar) = fixture()?;
    let icon = at(&bar, Press::Icon)?;
    // In time back on it, it stays open: the timer it set comes to nothing.
    bar.click(&gfx, icon, 10.0)?;
    bar.pointer_moved(&gfx, 20.0, 10.0)?;
    assert!(bar.leave_grace && face(&bar) == Some(Face::Setting));
    let minus = at(&bar, Press::Less)?;
    bar.pointer_moved(&gfx, minus, 10.0)?;
    assert!(!bar.leave_grace);
    bar.leave_grace_over(&gfx)?;
    assert_eq!(face(&bar), Some(Face::Setting));
    // Away for good, it closes; a started one goes on counting.
    bar.pointer_moved(&gfx, 20.0, 10.0)?;
    bar.leave_grace_over(&gfx)?;
    assert_eq!(face(&bar), Some(Face::Closed));
    for press in [Press::Icon, Press::Start, Press::Icon] {
        let x = at(&bar, press)?;
        bar.click(&gfx, x, 10.0)?;
    }
    assert_eq!(face(&bar), Some(CONTROLS));
    bar.pointer_moved(&gfx, 20.0, 10.0)?;
    bar.leave_grace_over(&gfx)?;
    assert_eq!(face(&bar), Some(COUNTING));
    Ok(())
}

#[test]
#[ignore = "Hidden compositor fixture; opens no window"]
fn native_timer_scrolls_by_five_minutes_a_notch() -> Result<()> {
    let (_queue, gfx, mut bar) = fixture()?;
    let scroll = |bar: &mut MenuBar, x: f32, delta: i16| {
        let point = POINT {
            x: bar.bounds.left + x as i32,
            y: bar.bounds.top + 10,
        };
        bar.scroll_island_at(&gfx, point, delta, false)
    };
    // Closed, the wheel is not the timer's.
    let icon = at(&bar, Press::Icon)?;
    assert!(!scroll(&mut bar, icon, 120)?);
    bar.click(&gfx, icon, 10.0)?;
    let span = bar.timer.span;
    let middle = (span.left + span.right) / 2.0;
    for (x, delta, expected) in [
        (middle, 120, 30),
        (span.left + 2.0, 240, 40),
        (icon, -120, 35),
        // A touchpad's small steps add up, until it turns back.
        (middle, 60, 35),
        (middle, 60, 40),
        (middle, 100, 40),
        (middle, -60, 40),
        (middle, -60, 35),
        (middle, 12_000, 120),
        (middle, 120, 120),
        (middle, -12_000, 5),
        (middle, 480, 25),
    ] {
        assert!(scroll(&mut bar, x, delta)?, "{delta}");
        assert_eq!(work_timer::get().minutes(), expected, "{delta}");
    }
    assert!(!scroll(&mut bar, span.left - 3.0, 120)?);
    // Started, the time left is not for scrolling.
    for press in [Press::Start, Press::Icon] {
        let x = at(&bar, press)?;
        bar.click(&gfx, x, 10.0)?;
        assert!(!scroll(&mut bar, icon, 120)?);
        assert_eq!(work_timer::get().minutes(), 25);
    }
    work_timer::change(muelle_core::work_timer::WorkTimer::cancel);
    Ok(())
}

#[test]
#[ignore = "Hidden compositor fixture; opens no window"]
fn native_timer_stays_inside_bars_of_every_size() -> Result<()> {
    let (_queue, gfx, mut bar) = fixture()?;
    let look = bar.look.clone().context("initial look")?;
    let start = Instant::now();
    for (width, scale) in [
        (1024, 1.0),
        (1366, 1.0),
        (1920, 1.25),
        (1920, 1.5),
        (2560, 1.0),
    ] {
        for style in [IslandStyle::Notch, IslandStyle::Bubble] {
            for state in 0..4 {
                work_timer::change(|timer| {
                    timer.cancel();
                    timer.open();
                    if state > 0 {
                        timer.start(start);
                    }
                    if state == 3 {
                        timer.ran_out(start + Duration::from_secs(9000));
                    }
                });
                bar.timer_open = state < 2;
                let mut look = look.clone();
                look.screen = RECT {
                    left: 0,
                    top: 0,
                    right: width,
                    bottom: 768,
                };
                look.scale = scale;
                look.widgets.island_style = style;
                look.app_name = "An app with quite a long name".into();
                busy(&mut look);
                bar.apply_look(&gfx, look)?;
                let what = format!("{width} at {scale}, {style:?}, {state}: {:?}", face(&bar));
                let span = bar.timer.span;
                assert!(span.left >= 0.0 && span.right <= width as f32, "{what}");
                assert!(bar.triggers_span.right <= span.left, "{what}");
                assert!(width < 1900 || bar.live_span.width() > 0.0, "{what}");
                assert_eq!(bar.visual_height, bar.bounds.bottom, "{what}");
            }
        }
    }
    work_timer::change(muelle_core::work_timer::WorkTimer::cancel);
    Ok(())
}

#[test]
#[ignore = "Hidden compositor fixture; opens no window"]
fn native_digits_are_all_as_wide() -> Result<()> {
    let (_queue, gfx) = crate::gfx::lock_clock::private_gfx()?;
    for scale in [1.0, 1.25, 1.5, 2.0] {
        let width =
            |text: &str| -> Result<f32> { Ok(gfx.counting_brush(text, scale, FONT)?.width) };
        for digit in 1..10 {
            assert_eq!(
                width(&format!("{digit}{digit}:{digit}{digit}"))?,
                width("00:00")?
            );
        }
    }
    Ok(())
}

/// The columns of a picture `width` wide that change between two pictures,
/// by more than the compositor's rounding: now and then a colour is one
/// level off.
fn changed(before: &[u8], after: &[u8], width: usize) -> Vec<usize> {
    (0..width)
        .filter(|x| {
            (0..before.len() / 4 / width).any(|y| {
                let at = (y * width + x) * 4;
                (at..at + 4).any(|byte| before[byte].abs_diff(after[byte]) > 2)
            })
        })
        .collect()
}

const WIDTH: i32 = 1366;

/// A real bar past the edge of the displays, to look at while it moves.
/// `MUELLE_TIMER_FRAMES`: a folder for what it looked like.
struct Filmed {
    _queue: windows::System::DispatcherQueueController,
    gfx: Gfx,
    bar: MenuBar,
    name: &'static str,
    height: i32,
}

impl Filmed {
    fn new(name: &'static str, scale: f32, change: impl Fn(&mut Look)) -> Result<Self> {
        let (_queue, gfx, mut bar) = fixture()?;
        let mut look = bar.look.clone().context("look")?;
        look.screen = RECT {
            left: 20_000,
            top: 0,
            right: 20_000 + WIDTH,
            bottom: 768,
        };
        look.scale = scale;
        // Solid: there is nothing to see through to out there.
        look.glass = false;
        look.app_name = "Muelle".into();
        change(&mut look);
        // Auto-hiding, it takes no room from the windows on the displays.
        (bar.visible, bar.revealed) = (true, true);
        bar.mirror = Some(Mirror {
            display: look.screen,
            source: Some(look.clone()),
        });
        bar.apply_look(&gfx, look)?;
        bar.reset_surface()?;
        crate::lock_clock::tests::pump(Duration::from_millis(300));
        let height = bar.visual_height;
        Ok(Self {
            _queue,
            gfx,
            bar,
            name,
            height,
        })
    }

    fn keep(&self, frame: &str) -> Result<Vec<u8>> {
        let height = self.height;
        let pixels = crate::lock_clock::tests::picture_of(self.bar.hwnd, WIDTH, height)?;
        if let Some(folder) = std::env::var_os("MUELLE_TIMER_FRAMES") {
            let file = format!("{}_{frame}_{WIDTH}x{height}.bgra", self.name);
            std::fs::write(std::path::PathBuf::from(folder).join(file), &pixels)?;
        }
        Ok(pixels)
    }

    /// Presses a part of it, and what it looks like after so many ms.
    fn press(&mut self, press: Press, what: &str, times: &[u64]) -> Result<Vec<Vec<u8>>> {
        self.bar.press_timer(&self.gfx, press)?;
        assert_eq!(self.bar.visual_height, self.height, "{what}");
        let started = Instant::now();
        let frame = |&ms: &u64| {
            let at = started + Duration::from_millis(ms);
            crate::lock_clock::tests::pump(at.saturating_duration_since(Instant::now()));
            self.keep(&format!("{what}_{ms:03}"))
        };
        times.iter().map(frame).collect()
    }

    /// Where a piece is, in window pixels.
    fn place(&self, key: Key) -> Result<std::ops::Range<usize>> {
        let shown = self.bar.timer.shown.as_ref().context("shown")?;
        let mut pieces = shown.strip.pieces.iter();
        let piece = pieces.find(|piece| piece.key == key).context("piece")?;
        let right = self.bar.timer.span.right - piece.right;
        Ok((right - piece.width) as usize..right as usize)
    }
}

/// How far the minus button is from the left edge of a black capsule that
/// starts right of `from`, along the middle of the picture.
fn minus_from_edge(picture: &[u8], from: usize) -> Option<usize> {
    let row = picture.len() / 4 / WIDTH as usize / 2 * WIDTH as usize;
    let shade = |x: usize| picture[(row + x) * 4..][..3].iter().copied().max();
    let find = |from, shades: std::ops::Range<u8>| {
        (from..WIDTH as usize).find(|&x| shade(x).is_some_and(|shade| shades.contains(&shade)))
    };
    let edge = find(from, 0..12)?;
    // The button's grey, not the edge of something white.
    Some(find(edge, 50..64)? - edge)
}

/// The contents hang on the capsule's left edge, and ride with it.
fn assert_riding(film: &Filmed, open: Span, frames: &[Vec<u8>], what: &str) -> Result<()> {
    let look = film.bar.look.as_ref().context("look")?;
    if look.light {
        return Ok(()); // Its greys are too close to one another to measure.
    }
    let px = |logical: f32| (logical * look.scale).round() as usize;
    let icon = open.right as usize - px(strip::ICON_MARGIN) - px(strip::ICON);
    let gaps: Vec<_> = frames
        .iter()
        .map(|frame| minus_from_edge(frame, open.left as usize - px(4.0)))
        .collect();
    let at_rest = px(3.0);
    assert!(
        gaps.iter()
            .all(|gap| gap.is_some_and(|gap| gap.abs_diff(at_rest) <= 1)),
        "{} {what}: {gaps:?}",
        film.name
    );
    // They come out from behind the icon, fading there rather than cut off,
    // and never show through it.
    for frame in frames {
        let orange = |x: &usize| {
            frame
                .as_chunks::<{ WIDTH as usize * 4 }>()
                .0
                .iter()
                .any(|row| row[x * 4 + 2] > 120 && row[x * 4] < 60)
        };
        assert!(
            !(icon - 1..icon + px(strip::ICON)).any(|x| orange(&x)),
            "{what}"
        );
    }
    Ok(())
}

/// Opens it, steps, starts, pauses and ends it.
fn film(mut film: Filmed) -> Result<()> {
    let (name, scale) = (film.name, film.bar.look.as_ref().context("look")?.scale);
    let closed = film.keep("0closed")?;
    let icon = film.bar.timer.span;
    let opening = film.press(
        Press::Icon,
        "1open",
        &[40, 80, 120, 180, 240, 320, 420, 800],
    )?;
    let end = (film.bar.timer.span.right + 1.0) as usize;
    let room = (film.bar.timer.span.left - 8.0 * scale) as usize;
    let reach = |picture: &Vec<u8>| {
        let changed = changed(&closed, picture, WIDTH as usize);
        assert!(changed.iter().all(|x| (room..=end).contains(x)), "{name}");
        changed.first().copied()
    };
    let reached: Vec<_> = opening.iter().map(reach).collect();
    let (first, last) = (reached[0], reached[reached.len() - 1]);
    assert!(first > last, "{name}: it grows to the left: {reached:?}");
    assert!(last < Some(icon.left as usize - 90), "{name}: {reached:?}");
    // Once it is no longer fading in.
    let open = film.bar.timer.span;
    assert_riding(&film, open, &opening[2..], "opening")?;
    let (number, unit) = (film.place(Key::Number)?, film.place(Key::Unit)?);
    for step in film.press(Press::More, "2more", &[30, 60, 90, 130, 180, 240, 500])? {
        let changed = changed(&opening[opening.len() - 1], &step, WIDTH as usize);
        assert!(changed.iter().any(|x| number.contains(x)), "{name}");
        assert!(
            !changed.iter().any(|x| unit.contains(x)),
            "{name}: only the number"
        );
    }
    let less = film.press(Press::Less, "3less", &[60, 120, 500])?;
    // The wheel presses no button: only the number moves.
    let over = POINT {
        x: film.bar.bounds.left + unit.start as i32,
        y: film.bar.bounds.top + 10,
    };
    assert!(film.bar.scroll_island_at(&film.gfx, over, 120, false)?);
    for ms in [40, 60, 80, 400] {
        crate::lock_clock::tests::pump(Duration::from_millis(ms));
        let changed = changed(
            &less[2],
            &film.keep(&format!("3scroll_{ms:03}"))?,
            WIDTH as usize,
        );
        assert!(!changed.is_empty(), "{name}: the wheel turns it");
        assert!(changed.iter().all(|x| number.contains(x)), "{name}");
    }
    let closing = film.press(Press::Icon, "3shut", &[40, 80, 120, 160, 200, 300, 600])?;
    assert_riding(&film, open, &closing[..4], "closing")?;
    assert!(changed(&closed, &closing[6], WIDTH as usize).is_empty());
    film.press(Press::Icon, "3wide", &[600])?;
    film.press(Press::Start, "4start", &[40, 80, 120, 180, 240, 600])?;
    film.press(Press::Icon, "5controls", &[60, 120, 200, 700])?;
    film.press(Press::Pause, "6pause", &[60, 500])?;
    let gone = film.press(Press::Cancel, "7cancel", &[60, 120, 200, 600])?;
    assert!(
        changed(&closed, &gone[3], WIDTH as usize).is_empty(),
        "{name}"
    );
    work_timer::change(|timer| {
        timer.start(Instant::now());
        timer.ran_out(Instant::now() + Duration::from_secs(9000))
    });
    film.bar.timer_tick(&film.gfx)?;
    crate::lock_clock::tests::pump(Duration::from_millis(700));
    film.keep("9over")?;
    film.press(Press::Capsule, "9over_gone", &[60, 120, 200, 600])?;
    film.bar.set_visible(false)
}

#[test]
#[ignore = "shows a bar past the edge of the displays"]
fn native_timer_moves_inside_a_dark_bar() -> Result<()> {
    film(Filmed::new("dark", 1.0, |look| look.light = false)?)
}

#[test]
#[ignore = "shows a bar past the edge of the displays"]
fn native_timer_moves_inside_a_light_bar() -> Result<()> {
    film(Filmed::new("light", 1.0, |look| look.light = true)?)
}

#[test]
#[ignore = "shows a bar past the edge of the displays"]
fn native_timer_moves_inside_a_large_bar() -> Result<()> {
    film(Filmed::new("large", 1.5, |look| look.light = false)?)
}

/// The time left stays where it is while its buttons come and go.
#[test]
#[ignore = "shows a bar past the edge of the displays"]
fn native_timer_keeps_the_time_still() -> Result<()> {
    let mut film = Filmed::new("still", 1.0, |look| look.light = false)?;
    film.press(Press::Icon, "0open", &[])?;
    // Paused, so that no second goes by meanwhile.
    film.press(Press::Start, "1start", &[])?;
    let counting = film.press(Press::Pause, "1pause", &[700])?;
    let time = film.place(Key::Time)?;
    let mut frames = film.press(Press::Icon, "2out", &[30, 60, 90, 130, 180, 240, 600])?;
    frames.extend(film.press(Press::Capsule, "3in", &[30, 60, 90, 130, 180, 240, 600])?);
    // The digits' rows, clear of the capsule's own round corners.
    let row = WIDTH as usize * 4;
    let digits = |picture: &Vec<u8>| picture[8 * row..20 * row].to_vec();
    for (index, frame) in frames.iter().enumerate() {
        let changed = changed(&digits(&counting[0]), &digits(frame), WIDTH as usize);
        let moved: Vec<_> = changed.iter().filter(|x| time.contains(x)).collect();
        assert!(moved.is_empty(), "frame {index}: {moved:?} of {time:?}");
    }
    film.bar.set_visible(false)
}

/// With the notch, the lyrics and many items the others make way for it.
#[test]
#[ignore = "shows a bar past the edge of the displays"]
fn native_timer_pushes_the_notch_aside() -> Result<()> {
    let mut film = Filmed::new("busy", 1.25, |look| {
        look.light = false;
        busy(look);
    })?;
    let closed = film.keep("0closed")?;
    let notch = film.bar.triggers_span;
    let mut frames = film.press(Press::Icon, "1open", &[40, 80, 120, 180, 240, 320, 800])?;
    let (moved, strip) = (film.bar.triggers_span, film.bar.timer.span);
    assert!(moved.right < notch.right && moved.right <= strip.left);
    frames.extend(film.press(Press::Start, "2start", &[40, 80, 120, 180, 240, 600])?);
    frames.extend(film.press(Press::Icon, "3controls", &[60, 120, 600])?);
    frames.extend(film.press(Press::Cancel, "4cancel", &[40, 80, 120, 180, 240, 600])?);
    assert_eq!(film.bar.triggers_span.right, notch.right);
    // The app's name, 13 px a letter at the most, is never covered.
    let name = 0..(1.25 * 40.0) as usize;
    for (index, frame) in frames.iter().enumerate() {
        let changed = changed(&closed, frame, WIDTH as usize);
        assert!(!changed.iter().any(|x| name.contains(x)), "frame {index}");
    }
    film.bar.set_visible(false)
}

#[test]
#[ignore = "shows a bar past the edge of the displays"]
fn native_timer_speaks_european_languages() -> Result<()> {
    speak(&[
        ("es", Language::Es),
        ("fr", Language::Fr),
        ("pt", Language::Pt),
    ])
}

#[test]
#[ignore = "shows a bar past the edge of the displays"]
fn native_timer_speaks_asian_languages() -> Result<()> {
    speak(&[
        ("ar", Language::Ar),
        ("bn", Language::Bn),
        ("hi", Language::Hi),
        ("zh", Language::Zh),
    ])
}

/// The words are of other lengths in other languages, and in Arabic the
/// unit comes on the other side.
fn speak(languages: &[(&'static str, Language)]) -> Result<()> {
    for &(name, language) in languages {
        strings::set_language(language);
        let mut film = Filmed::new(name, 1.0, |look| look.light = false)?;
        film.press(Press::Icon, "1open", &[700])?;
        let (number, unit) = (film.place(Key::Number)?, film.place(Key::Unit)?);
        assert_eq!(unit.end <= number.start, language == Language::Ar);
        film.press(Press::Start, "2start", &[600])?;
        work_timer::change(|timer| timer.ran_out(Instant::now() + Duration::from_secs(9000)));
        film.bar.timer_tick(&film.gfx)?;
        crate::lock_clock::tests::pump(Duration::from_millis(600));
        film.keep("3over")?;
        film.press(Press::Capsule, "4gone", &[])?;
        film.bar.set_visible(false)?;
    }
    Ok(())
}
