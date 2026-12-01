//! The page's motions. The core's places are final at once, so a press, `part_at` and every effect
//! go by them; here the picture of a moment lags behind them, on the page's curves and times.
//!
//! After each event every moving value is aimed at what it is now; one drawn anew starts there.
//! With less motion nothing takes any time. A task's bar with a percent has no motion here: it
//! goes on by the steps of its glide (`tasks`).

use super::core::{Core, Elem};
use super::paint::{Op, Part, Role};
use std::collections::HashMap;

/// A key or a meter dips, stands out or springs back.
const DIP_MS: u64 = 120;
/// The ones a carried key passes step aside, and it settles into its place.
const ASIDE_MS: u64 = 120;
/// The carried capsule lifts off its edge.
const LIFT_MS: u64 = 150;
/// A key a set brought fades in and grows from `APPEAR_FROM`.
const APPEAR_MS: u64 = 180;
const APPEAR_FROM: f32 = 0.85;
/// A bar without a percent runs from one end of its track to the other, and back as long.
const RUN_MS: u64 = 1600;
/// How far it runs, of the track.
const RUN: f32 = 0.6;

/// A timing curve of CSS: the two middle points of a cubic Bezier from (0, 0) to (1, 1).
#[derive(Debug, Clone, Copy)]
struct Curve(f32, f32, f32, f32);
const LINEAR: Curve = Curve(0.0, 0.0, 1.0, 1.0);
const EASE: Curve = Curve(0.25, 0.1, 0.25, 1.0);
const EASE_OUT: Curve = Curve(0.0, 0.0, 0.58, 1.0);
const EASE_IN_OUT: Curve = Curve(0.42, 0.0, 0.58, 1.0);

impl Curve {
    /// How far along at the share `x` of the time.
    fn at(self, x: f32) -> f32 {
        if x <= 0.0 {
            return 0.0;
        }
        let Curve(x1, y1, x2, y2) = self;
        let bezier = |a: f32, b: f32, t: f32| 3.0 * a * t * (1.0 - t) * (1.0 - t) + 3.0 * b * t * t * (1.0 - t) + t * t * t;
        // `x` only grows along the curve, so its parameter is found by halves
        let (mut low, mut high) = (0.0, 1.0);
        for _ in 0..20 {
            let t = (low + high) / 2.0;
            if bezier(x1, x2, t) < x {
                low = t;
            } else {
                high = t;
            }
        }
        bezier(y1, y2, (low + high) / 2.0)
    }
}

#[derive(Debug, Clone, Copy)]
struct Tween {
    from: f32,
    to: f32,
    start: u64,
    ms: u64,
    curve: Curve,
}

impl Tween {
    fn still(to: f32) -> Tween {
        Tween { from: to, to, start: 0, ms: 0, curve: LINEAR }
    }

    fn at(&self, now: u64) -> f32 {
        let gone = now.saturating_sub(self.start);
        if gone >= self.ms {
            return self.to;
        }
        self.from + (self.to - self.from) * self.curve.at(gone as f32 / self.ms as f32)
    }

    fn moving(&self, now: u64) -> bool {
        now < self.start + self.ms && self.from != self.to
    }
}

/// What may be on its way. `Elem`s of keys, meters and tasks are each counted as their own.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
enum Track {
    KeyScale(Elem),
    KeyShift(Elem),
    Appear(Elem),
    MeterScale(Elem),
    MeterShift(Elem),
    /// 0 on its edge, 1 lifted off it.
    Lift,
    /// The list on its way to a key.
    Scroll,
}

#[derive(Debug, Default)]
pub(super) struct Motion {
    tracks: HashMap<Track, Tween>,
    /// Since when each bar without a percent has been running.
    running: HashMap<Elem, u64>,
}

impl Motion {
    fn value(&self, track: Track, now: u64) -> Option<(f32, f32)> {
        self.tracks.get(&track).map(|t| (t.at(now), t.to))
    }
}

impl Core {
    /// Whether the picture is still changing by itself: frames are to be drawn while it is.
    pub fn moving(&self, now: u64) -> bool {
        self.motion.tracks.values().any(|t| t.moving(now)) || !self.motion.running.is_empty()
    }

    /// The list is on its way from where it was seen to where it now is, as a smooth scroll of the
    /// browser went: the longer the way, the longer it takes, by its square root.
    pub(super) fn scroll_smoothly(&mut self, was: f32) {
        let from = self.motion.value(Track::Scroll, self.now).filter(|&(_, to)| to == was).map_or(was, |(at, _)| at);
        let to = self.list_scroll;
        if self.calm || from == to {
            return;
        }
        let ms = ((to - from).abs().sqrt() * 1000.0 / 60.0) as u64;
        self.motion.tracks.insert(Track::Scroll, Tween { from, to, start: self.now, ms, curve: EASE_IN_OUT });
    }

    /// The key at a place of the list fades in.
    pub(super) fn appear(&mut self, i: usize) {
        if !self.calm {
            let tween = Tween { from: 0.0, to: 1.0, start: self.now, ms: APPEAR_MS, curve: EASE_OUT };
            self.motion.tracks.insert(Track::Appear(self.elem(i)), tween);
        }
    }

    /// Aims every moving value at what it is after an event.
    pub(super) fn animate(&mut self) {
        let old = std::mem::take(&mut self.motion);
        let mut new = Motion::default();
        let (now, calm) = (self.now, self.calm);
        let mut aim = |track: Track, to: f32, ms: u64, curve: Curve| {
            let ms = if calm { 0 } else { ms };
            let tween = match old.tracks.get(&track) {
                Some(&t) if t.to == to && !calm => t,
                Some(t) if t.to != to => Tween { from: t.at(now), to, start: now, ms, curve },
                _ => Tween::still(to),
            };
            new.tracks.insert(track, tween);
        };
        // The carried one follows the pointer at once while the others step aside; let go in a new
        // place it settles there, and a carry taken away puts everything back at once
        let carrying = self.carry.is_some();
        let aside = |carried: bool| if carrying != carried { ASIDE_MS } else { 0 };

        let lifted = self.dragging && !self.folded;
        aim(Track::Lift, if lifted { 1.0 } else { 0.0 }, LIFT_MS, EASE);
        let mut keys = Vec::new();
        for i in 0..self.items.len() + 3 {
            if self.kind(i).is_none() {
                continue;
            }
            let (e, moved) = (self.elem(i), self.moved(i));
            keys.push(e);
            aim(Track::KeyScale(e), self.key_scale(i), DIP_MS, EASE_OUT);
            aim(Track::KeyShift(e), moved.by, aside(moved.carried), EASE);
        }
        for i in 0..self.meters.len() {
            let (e, moved) = (Elem { at: i, drawing: self.drawing }, self.moved_meter(i));
            aim(Track::MeterScale(e), self.meter_scale(i), DIP_MS, EASE_OUT);
            aim(Track::MeterShift(e), moved.by, aside(moved.carried), EASE);
        }

        if !calm {
            // The cell that says how many more has no bar
            let bars = self.task_cells - usize::from(self.more_tasks_count() > 0 && self.task_cells > 0);
            for (i, task) in self.tasks.iter().enumerate().take(bars) {
                if task.percent.is_none() {
                    let e = Elem { at: i, drawing: self.drawing };
                    new.running.insert(e, old.running.get(&e).copied().unwrap_or(now));
                }
            }
            for (&track, &tween) in &old.tracks {
                let keep = match track {
                    Track::Appear(e) => keys.contains(&e),
                    // A list moved by anything else goes there at once
                    Track::Scroll => tween.to == self.list_scroll,
                    _ => false,
                };
                if keep && tween.moving(now) {
                    new.tracks.insert(track, tween);
                }
            }
        }
        self.motion = new;
    }

    /// The final picture put where it is at `now`.
    pub(super) fn in_motion(&self, now: u64, ops: &mut [Op]) {
        let motion = &self.motion;
        let flat = self.flat();
        let along = usize::from(!flat);
        // The carried capsule is drawn lifted; here is how much of that is still to come
        let lifted = self.lift_scale();
        let lift = motion.value(Track::Lift, now).filter(|&(at, to)| !self.folded && at != to);
        let about = self.pill_box().middle();
        let by = self.lift_by();
        let scroll = motion.value(Track::Scroll, now).map_or(0.0, |(at, to)| to - at);
        let mut dial = (0.0, 0.0);
        let mut track = [0.0; 4];
        for op in ops {
            if op.part == Part::Label {
                continue;
            }
            let (mut ratio, mut middle, mut shift, mut alpha) = (1.0, (0.0, 0.0), 0.0, 1.0);
            if let Some(i) = self.key_of(op.part) {
                let e = self.elem(i);
                middle = self.key_box(i).on_screen.middle();
                if let Some((at, to)) = motion.value(Track::KeyScale(e), now) {
                    ratio = at / to;
                }
                if let Some((at, to)) = motion.value(Track::KeyShift(e), now) {
                    shift = at - to;
                }
                if let Some((grown, _)) = motion.value(Track::Appear(e), now) {
                    ratio *= APPEAR_FROM + (1.0 - APPEAR_FROM) * grown;
                    alpha = grown;
                }
                if i < self.items.len() {
                    shift += scroll;
                }
                // The bar of a running program is the cell's, not the key's
                if op.role == Role::Bar {
                    ratio = 1.0;
                }
            } else if let Part::Meter(i) = op.part {
                let e = Elem { at: i, drawing: self.drawing };
                // The square comes first, and what is on it shares its middle
                if op.role == Role::Box {
                    dial = (op.rect[0] + op.rect[2] / 2.0, op.rect[1] + op.rect[3] / 2.0);
                }
                middle = dial;
                if op.role != Role::Percent {
                    if let Some((at, to)) = motion.value(Track::MeterScale(e), now) {
                        ratio = at / to;
                    }
                }
                if let Some((at, to)) = motion.value(Track::MeterShift(e), now) {
                    shift = at - to;
                }
            } else if let Part::Task(i) = op.part {
                let e = Elem { at: i, drawing: self.drawing };
                if op.role == Role::Track {
                    track = op.rect;
                }
                if op.role == Role::Fill {
                    if let Some(&since) = motion.running.get(&e) {
                        let gone = now.saturating_sub(since) % (2 * RUN_MS);
                        let way = if gone > RUN_MS { 2 * RUN_MS - gone } else { gone };
                        op.rect[0] += track[2] * RUN * EASE_IN_OUT.at(way as f32 / RUN_MS as f32);
                    }
                }
            }
            op.alpha *= alpha;
            if ratio != 1.0 {
                let [x, y, w, h] = op.rect;
                op.rect = [middle.0 + (x - middle.0) * ratio, middle.1 + (y - middle.1) * ratio, w * ratio, h * ratio];
                op.scale *= ratio;
            }
            op.rect[along] += shift * lifted;
            if let Some((at, to)) = lift {
                let ratio = (1.0 + 0.03 * at) / (1.0 + 0.03 * to);
                let [x, y, w, h] = op.rect;
                let moved = |v: f32, about: f32, way: f32| about + (v - about - way * to) * ratio + way * at;
                op.rect = [moved(x, about.0, by.0), moved(y, about.1, by.1), w * ratio, h * ratio];
                op.scale *= ratio;
            }
        }
    }
}
