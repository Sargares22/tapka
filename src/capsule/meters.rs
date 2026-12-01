//! The meters: the newest values and which list they belong to, the line before the meters that is
//! pulled, and the presses on the meters, which show a label at once, open a program on a tap and
//! carry a meter held and then moved.

use super::core::{Core, Cx, Elem, Timer, LABEL_STAYS_MS};
use super::label::Anchor;
use super::place::{Along, LINE};
use super::press::{LONG_PRESS_MS, SLOP};
use super::view::{Effect, Pointer, Reading};

/// The last values that came with a count of changes: a drawing copied earlier must not undo them.
#[derive(Debug, Clone)]
pub(super) struct Latest {
    generation: u64,
    readings: u64,
    values: Vec<Option<Reading>>,
}

/// The line before the meters under a finger, a pen or the mouse.
#[derive(Debug, Clone)]
pub(super) struct Pull {
    id: u32,
    moved: bool,
}

/// A press on the meters.
#[derive(Debug, Clone)]
pub(super) struct Tick {
    id: u32,
    kind: Pointer,
    /// The meter under the press, none beside them.
    pub meter: Option<Elem>,
    at: (f32, f32),
    scroll: f32,
    long: bool,
    scrolling: bool,
    carried: bool,
    /// The meter dips.
    pub down: bool,
    hold: Option<u64>,
}

impl Core {
    pub(super) fn meter_values(&mut self, generation: u64, readings: Option<u64>, values: Vec<Option<Reading>>) {
        if let (Some(latest), Some(readings)) = (&self.latest, readings) {
            if readings <= latest.readings {
                return;
            }
        }
        if let Some(readings) = readings {
            self.latest = Some(Latest { generation, readings, values: values.clone() });
        }
        // Values of another list than the one drawn go to no meter
        if self.generation != Some(generation) {
            return;
        }
        self.take_values(&values);
        // An open label of a meter says the new value
        if let Some(anchor @ Anchor::Meter(_)) = self.card.as_ref().map(|c| c.anchor) {
            self.show_card(anchor);
        }
    }

    fn take_values(&mut self, values: &[Option<Reading>]) {
        for (meter, value) in self.meters.iter_mut().zip(values) {
            meter.reading = value.clone().unwrap_or_default();
        }
    }

    /// A drawing copied before the newest values does not put old ones back.
    pub(super) fn keep_newest(&mut self, readings: Option<u64>) {
        let Some(latest) = &self.latest else { return };
        if Some(latest.generation) == self.generation && latest.readings > readings.unwrap_or(0) {
            let values = latest.values.clone();
            self.take_values(&values);
        }
    }

    pub(super) fn pull_id(&self) -> Option<u32> {
        self.pull.as_ref().map(|p| p.id)
    }

    pub(super) fn tick_id(&self) -> Option<u32> {
        self.tick.as_ref().map(|t| t.id)
    }

    // ---------- the line

    pub(super) fn pull_down(&mut self, id: u32) {
        self.hide_card();
        self.pull = Some(Pull { id, moved: false });
    }

    /// The line stands at the number of meters nearest to the pointer.
    pub(super) fn pull_move(&mut self, id: u32, at: (f32, f32)) {
        if self.pull.as_ref().is_none_or(|p| p.id != id) {
            return;
        }
        let from = self.on_screen_box(self.layout().list).span(self.flat()).0;
        let room = self.room_now();
        if room <= 0.0 {
            return;
        }
        let share = ((at.along(self.flat()) - from - LINE / 2.0) / room).clamp(0.0, 1.0);
        self.split = Some(share);
        self.split = Some(self.parts(room).0 / room);
        if let Some(pull) = &mut self.pull {
            pull.moved = true;
        }
        self.share();
    }

    /// Let go, or taken away: either way the line stays where it was drawn.
    pub(super) fn pull_end(&mut self, id: u32, cx: &mut Cx) {
        let Some(pull) = self.pull.take_if(|p| p.id == id) else { return };
        match self.split.filter(|_| pull.moved) {
            // The capsule is drawn anew once Rust has the place: `Saved::Divider`
            Some(split) => cx.push(Effect::SetDivider(split as f64)),
            None => self.after_press(cx),
        }
    }

    // ---------- the meters

    pub(super) fn tick_down(&mut self, id: u32, kind: Pointer, meter: Option<usize>, at: (f32, f32)) {
        self.hide_card();
        let meter = meter.map(|at| Elem { at, drawing: self.drawing });
        self.tick = Some(Tick { id, kind, meter, at, scroll: self.meter_scroll, long: false, scrolling: false, carried: false, down: meter.is_some(), hold: None });
        let Some(elem) = meter else { return };
        self.show_card(Anchor::Meter(elem));
        let hold = self.after(LONG_PRESS_MS, Timer::Hold(elem));
        if let Some(tick) = &mut self.tick {
            tick.hold = hold;
        }
    }

    pub(super) fn tick_held(&mut self, elem: Elem) {
        let Some(tick) = self.tick.as_mut().filter(|t| t.meter == Some(elem)) else { return };
        tick.long = true;
        // Should the release never come, the label still does not stay for good
        self.card_timer = self.after(LABEL_STAYS_MS, Timer::DropTick);
    }

    pub(super) fn tick_move(&mut self, id: u32, at: (f32, f32)) {
        let Some(t) = self.tick.clone().filter(|t| t.id == id) else { return };
        if t.carried {
            return self.carry_along(true, at);
        }
        if !t.scrolling && (at.0 - t.at.0).hypot(at.1 - t.at.1) < SLOP {
            return;
        }
        if let (true, false, Some(meter)) = (t.long, t.scrolling, t.meter) {
            if let Some(tick) = &mut self.tick {
                tick.carried = true;
                tick.down = false;
            }
            self.begin_carry(true, meter.at, t.at, t.scroll);
            return self.carry_along(true, at);
        }
        if t.kind == Pointer::Mouse {
            return;
        }
        if let Some(tick) = &mut self.tick {
            tick.scrolling = true;
            tick.down = false;
        }
        let before = self.meter_scroll;
        self.scroll_meters(t.scroll - (at.along(self.flat()) - t.at.along(self.flat())));
        // The label goes once the meters move under it, not at the end of the list
        if self.meter_scroll != before {
            self.hide_card();
        }
    }

    pub(super) fn tick_up(&mut self, id: u32, at: (f32, f32), cx: &mut Cx) {
        let Some(t) = self.tick.take_if(|t| t.id == id) else { return };
        self.clear(t.hold);
        if self.signs {
            self.close_signs(cx);
        }
        if t.carried {
            if let Some((from, to)) = self.settle_carry() {
                // The meter goes with its name and program: a file changed meanwhile moves nothing
                if let Some(m) = self.meters.get(from) {
                    cx.push(Effect::MoveMeter { from, to, name: m.name.clone(), target: m.target.clone() });
                }
            }
            return self.after_press(cx);
        }
        // The label stays a while after the release, unless the meters scrolled it away
        self.clear(self.card_timer);
        if self.card.as_ref().is_some_and(|c| t.meter.map(Anchor::Meter) == Some(c.anchor)) {
            self.card_timer = self.after(LABEL_STAYS_MS, Timer::HideCard);
        }
        let still = !t.scrolling && (at.0 - t.at.0).hypot(at.1 - t.at.1) < SLOP;
        let tapped = t.meter.filter(|_| still && !t.long);
        if let Some((elem, m)) = tapped.and_then(|e| Some((e, self.meters.get(e.at)?.clone()))) {
            if let Some(target) = m.target.clone().filter(|t| !t.is_empty()) {
                self.click(cx);
                cx.push(Effect::OpenMeter { index: elem.at, name: m.name, target });
            } else if let Some(service) = m.limit.clone().filter(|l| !l.is_empty() && m.reading.sign_in) {
                self.click(cx);
                let meter = self.meters.iter().position(|o| o.limit.as_ref() == Some(&service)).unwrap_or(elem.at);
                self.signing = Some((meter, elem, m.name));
                cx.push(Effect::SignIn { meter, service });
            }
        }
        self.after_press(cx);
    }

    /// The press is taken away without a release.
    pub(super) fn drop_tick(&mut self, cx: &mut Cx) {
        let Some(t) = self.tick.take() else { return };
        self.clear(t.hold);
        if t.carried {
            self.settle(false);
        }
        self.hide_card();
        self.after_press(cx);
    }

    /// What the sign-in of a service came to: its words show beside the meter that was tapped.
    pub(super) fn signed_in(&mut self, meter: usize, words: Option<String>) {
        let Some((_, elem, name)) = self.signing.take_if(|s| s.0 == meter) else { return };
        if let Some(words) = words.filter(|w| !w.is_empty()) {
            self.open_card(Anchor::Meter(elem), name, words);
        }
    }
}
