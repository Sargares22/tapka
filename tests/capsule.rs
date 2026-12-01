//! What holds of the capsule's core and the record of the page (tests/golden.rs) does not show:
//! the page stayed stuck or broke there.

#![allow(dead_code)]
#[path = "../src/capsule/mod.rs"]
mod capsule;

use capsule::core::Core;
use capsule::paint::{Measure, Op, Part, Role, Style};
use capsule::view::{Effect, Event, Pointer, Saved, View};
use serde_json::{json, Value};

/// Every text 6 px a letter in lines of 16.
struct Letters;
impl Measure for Letters {
    fn text(&self, text: &str, _: Style, max_w: f32, _: u32) -> (f32, f32) {
        ((text.chars().count() as f32 * 6.0).min(max_w), 16.0)
    }
}

const T0: u64 = 1_700_000_000_000;

/// A capsule of six keys, two meters and two tasks of which the first moves on, at `edge`.
fn full(edge: &str) -> Value {
    let items: Vec<Value> = (0..6).map(|at| json!({ "at": at, "name": format!("Key {at}") })).collect();
    let meter = |name: &str| json!({ "name": name, "target": "x.exe", "value": 40 });
    json!({
        "items": items, "cell": 54, "edge": edge, "click_sound": true,
        "add": ["Add", "Add a key"], "gear": { "name": "Settings" }, "fold": { "name": "Fold" },
        "pill": [553, 635], "room": [298, 298], "reach": [[3, 480, 220], [5, 635, 298], [7, 760, 420]],
        "meters": [meter("One"), meter("Two")],
        "tasks": [
            { "id": "a", "name": "Copy", "percent": 10.0, "rate": 1.0, "written": T0, "elapsed": "0:07" },
            { "id": "b", "name": "Build", "status": "Busy", "elapsed": "1:07" }
        ],
        "task_cells": 2, "generation": 1, "readings": 1
    })
}

/// A core, its clock and what it asked for since it was last looked at.
struct Capsule {
    core: Core,
    now: u64,
    did: Vec<Effect>,
}

impl Capsule {
    fn new(edge: &str) -> Capsule {
        let mut c = Capsule { core: Core::new(), now: T0, did: Vec::new() };
        c.send(Event::Size(900.0, 900.0));
        c.send(Event::Reload);
        c.view(full(edge));
        c.take();
        c
    }

    fn send(&mut self, event: Event) {
        self.did.extend(self.core.event(self.now, event, &Letters));
    }

    fn view(&mut self, view: Value) {
        let view: View = serde_json::from_value(view).unwrap();
        self.send(Event::View { view: Box::new(view), set: false, note: None });
    }

    fn take(&mut self) -> Vec<Effect> {
        std::mem::take(&mut self.did)
    }

    /// A point of the window where the part is.
    fn at(&self, part: Part) -> (f32, f32) {
        let mut points = (0..900).step_by(3).flat_map(|y| (0..900).step_by(3).map(move |x| (x as f32, y as f32)));
        points.find(|&p| self.core.part_at(p) == part).unwrap_or_else(|| panic!("no {part} anywhere"))
    }

    fn down(&mut self, id: u32, part: Part) {
        let at = self.at(part);
        self.send(Event::Down { id, kind: Pointer::Touch, at });
    }

    fn labelled(&self) -> bool {
        self.core.paint(self.now, &Letters).iter().any(|op| op.part == Part::Label)
    }

    /// Sends `Tick` at the time asked for. The next time is never in the past.
    fn tick(&mut self) {
        let at = self.core.wake().expect("nothing waits");
        self.now = self.now.max(at);
        self.send(Event::Tick);
        assert!(self.core.wake().is_none_or(|next| next >= self.now), "woken in the past");
    }

    /// Ticks until nothing waits.
    fn rest(&mut self) {
        for _ in 0..1000 {
            if self.core.wake().is_none() {
                return;
            }
            self.tick();
        }
        panic!("the core never stops asking to be woken");
    }
}

fn asks(did: &[Effect]) -> usize {
    did.iter().filter(|e| matches!(e, Effect::Ask { .. })).count()
}

#[test]
fn a_new_press_takes_the_live_one_away() {
    let mut c = Capsule::new("right");
    c.down(1, Part::Key(0));
    c.send(Event::Set(None));
    assert_eq!(c.take(), [], "a drawing waits for the release");
    c.down(2, Part::Key(1));
    assert_eq!(c.take(), [Effect::Ask { set: true, note: None }]);
    let at = c.at(Part::Key(0));
    c.send(Event::Up { id: 1, at });
    assert_eq!(c.take(), [], "the old press taps nothing");
}

#[test]
fn signs_closing_under_the_end_grip_end_its_drag() {
    let mut c = Capsule::new("right");
    let plus = c.at(Part::Plus);
    c.send(Event::Down { id: 1, kind: Pointer::Touch, at: plus });
    c.send(Event::Up { id: 1, at: plus });
    assert!(c.take().contains(&Effect::Foot(true)));
    while !c.take().contains(&Effect::Foot(false)) {
        c.tick();
    }
    c.down(2, Part::Stretch);
    c.send(Event::Set(None));
    c.take();
    c.send(Event::Saved(Saved::FootClosed));
    let did = c.take();
    assert!(did.iter().any(|e| matches!(e, Effect::Resize { why: Some(why), .. } if why == "the signs closed")), "{did:?}");
    assert_eq!(asks(&did), 1, "{did:?}");
}

#[test]
fn something_that_waits_names_a_time_and_all_of_it_comes_to_an_end() {
    let mut c = Capsule::new("right");
    // The bar of a task moves on between the writes
    assert!(c.core.wake().is_some());
    c.rest();
    for part in [Part::Key(0), Part::Meter(0), Part::Task(0), Part::Plus] {
        c.down(1, part);
        if part == Part::Key(0) || part == Part::Meter(0) {
            assert!(c.core.wake().is_some(), "a held {part} waits for its long press");
        }
        // Never let go
        c.rest();
        c.send(Event::Cancel { id: 1 });
        c.rest();
    }
    let key = c.at(Part::Key(1));
    // The cursor a finger left leaves first
    c.send(Event::Hover(None));
    c.send(Event::Hover(Some(key)));
    assert!(c.core.wake().is_some(), "a label waits for the cursor to stay");
    c.send(Event::Failed { at: Some(1), title: "No".into(), why: "Gone".into() });
    assert!(c.core.wake().is_some(), "the words of a failure stay for a while");
    c.rest();
    c.down(1, Part::Key(1));
    c.send(Event::Up { id: 1, at: key });
    assert!(c.core.wake().is_some(), "the tapped key stays dipped for a moment");
    c.rest();
}

#[test]
fn a_task_that_loses_its_capture_hides_its_label() {
    let mut c = Capsule::new("right");
    c.down(1, Part::Task(0));
    assert!(c.labelled());
    c.send(Event::Lost { id: 1 });
    assert!(!c.labelled());
}

// ---------- motions: the picture lags behind the places, which are final at once

/// `full` without the bar that runs for ever.
fn quiet() -> Value {
    let mut view = full("right");
    view["tasks"] = json!([view["tasks"][0]]);
    view["task_cells"] = json!(1);
    view
}

/// A capsule showing `view` with nothing on its way.
fn showing(view: Value, calm: bool) -> Capsule {
    let mut c = Capsule::new("right");
    c.send(Event::Calm(calm));
    c.send(Event::Reload);
    c.view(view);
    c.take();
    c.now += 1000;
    c
}

impl Capsule {
    /// The op of a part, `after` ms from now.
    fn op(&self, after: u64, part: Part, role: Role) -> Op {
        let ops = self.core.paint(self.now + after, &Letters);
        ops.into_iter().find(|op| op.part == part && op.role == role).unwrap_or_else(|| panic!("no {part}.{role}"))
    }

    fn moving(&self, after: u64) -> bool {
        self.core.moving(self.now + after)
    }

    /// A key held until its label comes and then moved `by` down the list.
    fn carry(&mut self, from: usize, by: f32) {
        let at = self.at(Part::Key(from));
        self.send(Event::Down { id: 1, kind: Pointer::Touch, at });
        self.now += 500;
        while self.core.wake().is_some_and(|at| at <= self.now) {
            self.send(Event::Tick);
        }
        self.send(Event::Move { id: 1, at: (at.0, at.1 + by) });
    }
}

#[test]
fn a_key_dips_over_a_moment_and_is_there_at_once_with_less_motion() {
    let mut c = showing(quiet(), false);
    assert!(!c.moving(0));
    c.down(1, Part::Key(0));
    let wide = |c: &Capsule, after| c.op(after, Part::Key(0), Role::Box).rect[2];
    assert_eq!(wide(&c, 0), 46.0);
    let half = wide(&c, 60);
    assert!(half < 45.0 && half > 42.4, "{half}");
    assert!((wide(&c, 120) - 46.0 * 0.92).abs() < 0.01);
    assert!(c.moving(60) && !c.moving(120));

    let mut c = showing(quiet(), true);
    c.down(1, Part::Key(0));
    assert!((wide(&c, 0) - 46.0 * 0.92).abs() < 0.01 && !c.moving(0));
}

#[test]
fn a_carried_capsule_lifts_off_its_edge_over_a_moment() {
    let mut c = showing(quiet(), false);
    let left = |c: &Capsule, after| c.op(after, Part::Pill, Role::Box).rect[0];
    let was = left(&c, 0);
    c.send(Event::Carry);
    assert_eq!(left(&c, 0), was);
    let (half, done) = (left(&c, 75), left(&c, 150));
    assert!(done < half && half < was, "{was} {half} {done}");
    assert_eq!(done, left(&c, 1000));
    assert!(c.moving(75) && !c.moving(150));
}

#[test]
fn keys_step_aside_for_a_carried_one_which_follows_at_once() {
    let mut c = showing(quiet(), false);
    let top = |c: &Capsule, after, key| c.op(after, Part::Key(key), Role::Box).rect[1];
    let (first, second) = (top(&c, 0, 0), top(&c, 0, 1));
    c.carry(0, 60.0);
    // The long press and the carry begin in one picture: only the one passed is still on its way
    assert!(top(&c, 0, 0) > first + 40.0);
    assert_eq!(top(&c, 0, 1), second);
    let (half, done) = (top(&c, 60, 1), top(&c, 120, 1));
    assert!(done < half && half < second, "{second} {half} {done}");
    assert!((done - first).abs() < 0.01);
    // Where it will be pressed is where it will stand
    assert_eq!(c.core.part_at((870.0, first + 23.0)), Part::Key(1));
}

#[test]
fn a_key_a_set_brought_fades_in_and_grows() {
    for calm in [false, true] {
        let mut c = showing(quiet(), calm);
        let mut view = quiet();
        view["items"].as_array_mut().unwrap().insert(0, json!({ "at": 9, "name": "New" }));
        let view: View = serde_json::from_value(view).unwrap();
        c.send(Event::Set(None));
        c.send(Event::View { view: Box::new(view), set: true, note: None });
        let new = |after| c.op(after, Part::Key(0), Role::Box);
        if calm {
            assert!(new(0).alpha == 1.0 && !c.moving(0));
            continue;
        }
        assert_eq!(new(0).alpha, 0.0);
        assert!((new(0).rect[2] - 46.0 * 0.85).abs() < 0.01);
        assert!(new(90).alpha > 0.0 && new(90).alpha < 1.0);
        assert!(new(180).alpha == 1.0 && new(180).rect[2] == 46.0);
        // The keys that were there before do not
        assert_eq!(c.op(0, Part::Key(1), Role::Box).alpha, 1.0);
        assert!(c.moving(90) && !c.moving(180));
    }
}

#[test]
fn the_list_scrolls_to_an_added_key_over_a_while() {
    for calm in [false, true] {
        let mut c = showing(quiet(), calm);
        let top = |c: &Capsule, after| c.op(after, Part::Key(5), Role::Box).rect[1];
        let was = top(&c, 0);
        c.send(Event::Added { at: vec![5], tip: String::new() });
        let end = c.core.scrolled().0;
        assert!(end > 0.0, "the list had to scroll");
        let done = top(&c, 2000);
        assert!((was - done - end).abs() < 0.01);
        if calm {
            assert!(top(&c, 0) == done && !c.moving(0));
            continue;
        }
        assert_eq!(top(&c, 0), was);
        let ms = (end.sqrt() * 1000.0 / 60.0) as u64;
        let half = top(&c, ms / 2);
        assert!(done < half && half < was, "{was} {half} {done}");
        assert!(c.moving(ms / 2) && !c.moving(ms));
    }
}

#[test]
fn a_bar_without_a_percent_runs_and_stands_whole_with_less_motion() {
    let c = Capsule::new("right");
    let fill = |c: &Capsule, after| c.op(after, Part::Task(1), Role::Fill);
    let track = c.op(0, Part::Task(1), Role::Track).rect;
    let at = |after| fill(&c, after).rect[0] - track[0];
    assert_eq!(at(0), 0.0);
    assert!((at(800) - track[2] * 0.3).abs() < 0.1);
    assert!((at(1600) - track[2] * 0.6).abs() < 0.1);
    assert!((at(2400) - at(800)).abs() < 0.1, "back the same way");
    assert!((fill(&c, 0).rect[2] - track[2] * 0.4).abs() < 0.01);
    assert!(c.moving(1_000_000));

    let mut c = Capsule::new("right");
    c.send(Event::Calm(true));
    assert!((fill(&c, 800).rect[2] - track[2]).abs() < 0.01 && fill(&c, 800).rect[0] == track[0]);
    assert!(!c.moving(0));
}

#[test]
fn a_meter_dips_as_a_key_does() {
    let mut c = showing(quiet(), false);
    c.down(1, Part::Meter(0));
    let wide = |after| c.op(after, Part::Meter(0), Role::Box).rect[2];
    assert_eq!(wide(0), 34.0);
    assert!(wide(60) < 34.0 && wide(60) > 34.0 * 0.92);
    assert!((wide(120) - 34.0 * 0.92).abs() < 0.01);
}

/// A made-up sequence from a seed: the same every run.
struct Dice(u64);
impl Dice {
    fn up_to(&mut self, n: u64) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0 % n
    }

    fn point(&mut self) -> (f32, f32) {
        // Mostly on the capsule, wherever its edge has put it
        let (a, b) = (self.up_to(3800) as f32 / 4.0 - 25.0, self.up_to(300) as f32 / 4.0);
        match self.up_to(3) {
            0 => (900.0 - b, a),
            1 => (a, b),
            _ => (b, a),
        }
    }
}

#[test]
fn nothing_sent_in_any_order_breaks_the_core() {
    for seed in 1..400u64 {
        let mut dice = Dice(seed.wrapping_mul(0x9e37_79b9_7f4a_7c15));
        let mut c = Capsule::new(["right", "left", "top"][seed as usize % 3]);
        for _ in 0..300 {
            c.now += dice.up_to(500);
            let id = dice.up_to(2) as u32;
            let at = dice.point();
            let kind = [Pointer::Mouse, Pointer::Touch, Pointer::Pen][dice.up_to(3) as usize];
            let event = match dice.up_to(16) {
                0 | 1 => Event::Down { id, kind, at },
                2 | 3 => Event::Move { id, at },
                4 => Event::Up { id, at },
                5 => Event::Cancel { id },
                6 => Event::Lost { id },
                7 => Event::Hover((dice.up_to(4) > 0).then_some(at)),
                8 => Event::Wheel { at, by: dice.up_to(240) as f32 - 120.0 },
                9 => Event::Size([0.0, 900.0][dice.up_to(2) as usize], [0.0, 900.0][dice.up_to(2) as usize]),
                10 => Event::Set(None),
                11 => Event::Saved([Saved::FootClosed, Saved::Divider, Saved::Length, Saved::MoveFailed][dice.up_to(4) as usize].clone()),
                12 => Event::Calm(dice.up_to(2) == 0),
                13 | 14 => {
                    let mut view = full(["right", "left", "top"][dice.up_to(3) as usize]);
                    match dice.up_to(4) {
                        0 => view["items"] = json!([]),
                        1 => view = json!({}),
                        2 => view["folded"] = json!(true),
                        _ => {}
                    }
                    c.view(view);
                    continue;
                }
                _ => Event::Tick,
            };
            c.send(event);
            c.core.paint(c.now + dice.up_to(200), &Letters);
            c.core.moving(c.now);
        }
    }
}

// ---------- the click

/// The samples of the click, from a WAV file of 16 bits, one channel.
fn click_samples() -> (u32, Vec<f64>) {
    let wav = capsule::sound::wav();
    let word = |at: usize| u32::from_le_bytes(wav[at..at + 4].try_into().unwrap());
    assert_eq!((&wav[..4], &wav[8..16], &wav[36..40]), (&b"RIFF"[..], &b"WAVEfmt "[..], &b"data"[..]));
    assert_eq!(word(4) as usize, wav.len() - 8);
    assert_eq!(word(40) as usize, wav.len() - 44);
    (word(24), wav[44..].chunks(2).map(|c| f64::from(i16::from_le_bytes([c[0], c[1]]))).collect())
}

/// The frequency between the crossings of zero going up within the time given, in seconds.
fn pitch(rate: u32, samples: &[f64], from: f64, to: f64) -> f64 {
    let up: Vec<f64> = (1..samples.len())
        .filter(|&i| samples[i - 1] < 0.0 && samples[i] >= 0.0)
        .map(|i| (i as f64 - samples[i] / (samples[i] - samples[i - 1])) / f64::from(rate))
        .filter(|&t| t >= from && t <= to)
        .collect();
    (up.len() - 1) as f64 / (up[up.len() - 1] - up[0])
}

#[test]
fn the_click_is_the_pages_falling_tone() {
    let (rate, samples) = click_samples();
    assert!((samples.len() as f64 / f64::from(rate) - 0.03).abs() < 0.0001, "{} samples", samples.len());
    // The first turns are near 1800 Hz, past the fall it is 700 Hz
    let first = pitch(rate, &samples, 0.0, 0.0025);
    assert!((1500.0..1800.0).contains(&first), "{first} Hz at the start");
    let last = pitch(rate, &samples, 0.021, 0.03);
    assert!((last - 700.0).abs() < 10.0, "{last} Hz at the end");
    // 0.06 of full scale, and a little less by the first top
    let loudest = samples.iter().fold(0.0f64, |m, &s| m.max(s.abs()));
    assert!((0.045..=0.06).contains(&(loudest / 32767.0)), "loudest {loudest}");
    // No step a speaker would give as a crack: it starts at zero, ends all but silent and never
    // moves further in a sample than the fastest turn at its loudest
    assert_eq!(samples[0], 0.0);
    assert!(samples[samples.len() - 1].abs() <= 5.0, "ends at {}", samples[samples.len() - 1]);
    let most = std::f64::consts::TAU * 1800.0 / f64::from(rate) * 0.06 * 32767.0;
    assert!(samples.windows(2).all(|w| (w[1] - w[0]).abs() <= most + 1.0));
}
