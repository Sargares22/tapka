//! Presses on the keys. A press and a release on one key less than `SLOP` apart is a tap. A finger
//! or a pen that moves before the long press scrolls the list; held, the press shows the key's
//! label, and moved after that the key is carried to another place among the keys.

use super::core::{Core, Cx, Elem, Kind, Timer, LABEL_STAYS_MS};
use super::label::Anchor;
use super::paint::Part;
use super::place::{Along, METER};
use super::view::{Effect, Pointer};

pub(super) const LONG_PRESS_MS: u64 = 400;
pub(super) const SLOP: f32 = 8.0;
/// Near an end of the list a carried key makes the list scroll on, this far a move.
const EDGE: f32 = 22.0;
const EDGE_STEP: f32 = 6.0;

#[derive(Debug, Clone)]
pub(super) struct Press {
    id: u32,
    kind: Pointer,
    /// The place in `shown` of the key under the press, as it was at the press.
    key: Option<usize>,
    /// What the key was: the release taps it whatever is drawn by then.
    item: Option<(Kind, usize, String)>,
    at: (f32, f32),
    /// How far the list was scrolled at the press.
    scroll: f32,
    pub long: bool,
    scrolling: bool,
    veiled: bool,
    pub carried: bool,
}

/// A key or a meter held and then moved, along its list: where it was, where it would land now.
#[derive(Debug, Clone)]
pub(super) struct Carry {
    meters: bool,
    from: usize,
    to: usize,
    starts: Vec<f32>,
    size: f32,
    /// Where the press began, and how far its list was scrolled then.
    at: (f32, f32),
    scroll: f32,
}

/// How a drawn key or meter is moved from its own place, and whether it stands out. A key that
/// was put in another place stays there, standing out, until the new order is drawn.
#[derive(Debug, Clone, Copy, Default)]
pub(super) struct Moved {
    pub by: f32,
    pub carried: bool,
}

impl Core {
    pub(super) fn pointer_down(&mut self, id: u32, kind: Pointer, at: (f32, f32), cx: &mut Cx) {
        // A new press over a live one: the old one is taken away first
        self.drop_press(cx);
        self.drop_tick(cx);
        if let Some(old) = self.task_press {
            self.task_cancel(old, cx);
        }
        if let Some(old) = self.pull_id() {
            self.pull_end(old, cx);
        }
        self.end_reach(Some("pointercancel"), cx);
        let part = self.hit(at);
        if !self.in_keys(part) {
            return;
        }
        self.touched(kind == Pointer::Mouse);
        match part {
            Part::Stretch => return self.reach_down(id, kind, at, cx),
            Part::Divider => return self.pull_down(id),
            Part::Meter(i) => return self.tick_down(id, kind, Some(i), at),
            Part::Meters => return self.tick_down(id, kind, None, at),
            Part::Task(i) => return self.task_down(id, Some(i)),
            Part::Tasks => return self.task_down(id, None),
            Part::TaskLine => return,
            _ => {}
        }
        self.hide_card();
        let key = self.key_of(part);
        let item = key.and_then(|i| Some((self.kind(i)?, self.items.get(i).map_or(0, |it| it.at), self.items.get(i).map_or_else(String::new, |it| it.name.clone()))));
        let veiled = key.is_some_and(|i| self.kind(i) == Some(Kind::Item) && self.veiled(i));
        self.press = Some(Press { id, kind, key, item, at, scroll: self.list_scroll, long: false, scrolling: false, veiled, carried: false });
        // A veiled key does not dip, shows no label and is not carried
        let Some(i) = key.filter(|_| !veiled) else { return };
        let elem = self.elem(i);
        self.down = Some(elem);
        // A touch of a sign keeps the signs up for their time again
        if self.signs && matches!(self.kind(i), Some(Kind::Plus | Kind::Gear | Kind::Fold)) {
            self.wait_for_signs();
        }
        self.card_timer = self.after(LONG_PRESS_MS, Timer::Long(elem));
    }

    pub(super) fn long_press(&mut self, elem: Elem) {
        let Some(press) = &mut self.press else { return };
        press.long = true;
        // The folded key has no label
        if matches!(press.item, Some((Kind::Unfold, ..))) {
            return;
        }
        self.show_card(Anchor::Key(elem));
        // Should the release never come, the label still does not stay for good
        self.card_timer = self.after(LABEL_STAYS_MS, Timer::Drop);
    }

    pub(super) fn pointer_move(&mut self, id: u32, at: (f32, f32), cx: &mut Cx) {
        self.reach_move(id, at, cx);
        self.pull_move(id, at);
        self.tick_move(id, at);
        let Some(p) = self.press.clone().filter(|p| p.id == id) else { return };
        if p.carried {
            return self.carry_along(false, at);
        }
        let (dx, dy) = (at.0 - p.at.0, at.1 - p.at.1);
        if !p.scrolling && dx.hypot(dy) < SLOP {
            return;
        }
        let kind = p.item.as_ref().map(|i| i.0);
        // The folded key is carried by Windows: a press that reached here and moved is nothing
        if kind == Some(Kind::Unfold) {
            self.set_scrolling();
            self.down = None;
            return;
        }
        // A key that moves after its label came up is being carried to another place
        if let (true, false, Some(Kind::Item), Some(from)) = (p.long, p.scrolling, kind, p.key) {
            if let Some(press) = &mut self.press {
                press.carried = true;
            }
            self.begin_carry(false, from, p.at, p.scroll);
            return self.carry_along(false, at);
        }
        if p.kind == Pointer::Mouse {
            return;
        }
        // A finger that moves before that is scrolling
        self.set_scrolling();
        self.hide_card();
        self.down = None;
        let delta = at.along(self.flat()) - p.at.along(self.flat());
        self.scroll_list(p.scroll - delta);
    }

    fn set_scrolling(&mut self) {
        if let Some(p) = &mut self.press {
            p.scrolling = true;
        }
    }

    /// The key or meter at `from` of its list comes off it: it follows the pointer from here.
    pub(super) fn begin_carry(&mut self, meters: bool, from: usize, at: (f32, f32), scroll: f32) {
        self.hide_card();
        self.down = None;
        let (starts, size, count) = self.row_starts(meters);
        self.carry = Some(Carry { meters, from, to: from, starts, size, at, scroll });
        let rows = if meters { &mut self.moved_meters } else { &mut self.moved };
        rows.resize(count, Moved::default());
        if let Some(row) = rows.get_mut(from) {
            row.carried = true;
        }
    }

    /// The carried one follows the pointer along its list, the ones it passes step aside, and near
    /// an end of the list the list scrolls on.
    pub(super) fn carry_along(&mut self, meters: bool, at: (f32, f32)) {
        let flat = self.flat();
        let layout = self.layout();
        let part = if meters { layout.meters.unwrap_or_default() } else { layout.list };
        let (near, far) = self.on_screen_box(part).span(flat);
        let along = at.along(flat);
        let step =if along < near + EDGE {
            -EDGE_STEP
        } else if along > far - EDGE {
            EDGE_STEP
        } else {
            0.0
        };
        if meters {
            self.scroll_meters(self.meter_scroll + step);
        } else {
            self.scroll_list(self.list_scroll + step);
        }
        let scrolled = if meters { self.meter_scroll } else { self.list_scroll };
        let Some(c) = self.carry.as_mut().filter(|c| c.meters == meters) else { return };
        let moved = along - c.at.along(flat) + scrolled - c.scroll;
        let (Some(&first), Some(&last), Some(&own)) = (c.starts.first(), c.starts.last(), c.starts.get(c.from)) else { return };
        let moved = moved.min(last - own).max(first - own);
        let now = own + moved;
        c.to = c.starts.iter().enumerate().fold(c.from, |best, (i, &s)| if (s - now).abs() < (c.starts[best] - now).abs() { i } else { best });
        // The others make room
        let rows = if meters { &mut self.moved_meters } else { &mut self.moved };
        for (i, row) in rows.iter_mut().enumerate() {
            row.by = if i == c.from {
                moved
            } else if i > c.from && i <= c.to {
                -c.size
            } else if i < c.from && i >= c.to {
                c.size
            } else {
                0.0
            };
        }
    }

    /// The carry is over. One that changed places stays where it was put; otherwise everything
    /// goes back.
    pub(super) fn settle(&mut self, keep: bool) {
        let Some(c) = self.carry.take() else { return };
        let rows = if c.meters { &mut self.moved_meters } else { &mut self.moved };
        if keep {
            if let Some(row) = rows.get_mut(c.from) {
                row.by = c.starts[c.to] - c.starts[c.from];
            }
            return;
        }
        for row in rows.iter_mut() {
            row.by = 0.0;
        }
        if let Some(row) = rows.get_mut(c.from) {
            row.carried = false;
        }
    }

    /// The carried one is let go: its place and its new place, when they differ.
    pub(super) fn settle_carry(&mut self) -> Option<(usize, usize)> {
        let (from, to) = self.carry.as_ref().map(|c| (c.from, c.to))?;
        self.settle(from != to);
        (from != to).then_some((from, to))
    }

    pub(super) fn pointer_up(&mut self, id: u32, at: (f32, f32), cx: &mut Cx) {
        self.tick_up(id, at, cx);
        self.pull_end(id, cx);
        self.task_up(id, cx);
        self.release(id, at, cx);
        if self.drag_of(id).is_some() {
            self.end_reach(None, cx);
        }
    }

    fn release(&mut self, id: u32, at: (f32, f32), cx: &mut Cx) {
        let Some(p) = self.press.take_if(|p| p.id == id) else { return };
        self.down = None;
        self.hide_card();
        let still = !p.scrolling && (at.0 - p.at.0).hypot(at.1 - p.at.1) < SLOP;
        if matches!(p.item, Some((Kind::Unfold, ..))) {
            // Touched and not moved, however long, it brings the capsule back
            if still {
                self.click(cx);
                cx.push(Effect::Unfold);
            }
            return self.after_press(cx);
        }
        if let Some((from, to)) = p.carried.then(|| self.settle_carry()).flatten() {
            if let (Some(from), Some(to)) = (self.items.get(from), self.items.get(to)) {
                cx.push(Effect::MoveItem { from: from.at, to: to.at, name: from.name.clone() });
            }
        }
        let tap = p.key.filter(|&i| still && !p.long && self.on_screen(i));
        if let (Some(i), Some((kind, item_at, _))) = (tap, &p.item) {
            if p.veiled {
                self.reveal(i);
            } else {
                if *kind == Kind::Item {
                    self.end_tip();
                }
                let elem = self.elem(i);
                self.flash(elem);
                self.click(cx);
                match kind {
                    Kind::Plus => self.open_signs(cx),
                    Kind::Fold => cx.push(Effect::Fold),
                    // The gear has no place in the settings file
                    _ => cx.push(Effect::Tap { index: (*kind == Kind::Item).then_some(*item_at), pointer: p.kind }),
                }
            }
        }
        // A touch of any key puts the plus back
        if self.signs && matches!(p.item, Some((Kind::Item, ..))) {
            self.close_signs(cx);
        }
        self.after_press(cx);
    }

    /// The press is taken away without a release: nothing stays pressed and no label stays open.
    pub(super) fn drop_press(&mut self, cx: &mut Cx) {
        let Some(p) = self.press.take() else { return };
        if p.carried {
            self.settle(false);
        }
        self.down = None;
        self.hide_card();
        self.after_press(cx);
    }

    pub(super) fn pointer_cancel(&mut self, id: u32, cx: &mut Cx) {
        self.take_away(id, cx);
        if self.drag_of(id).is_some() {
            self.end_reach(Some("pointercancel"), cx);
        }
    }

    pub(super) fn pointer_lost(&mut self, id: u32, cx: &mut Cx) {
        self.take_away(id, cx);
        self.reach_lost(id);
    }

    /// Whatever the pointer pressed, but the end grip, is taken away from it.
    fn take_away(&mut self, id: u32, cx: &mut Cx) {
        if self.press.as_ref().is_some_and(|p| p.id == id) {
            self.drop_press(cx);
        }
        if self.tick_id() == Some(id) {
            self.drop_tick(cx);
        }
        self.pull_end(id, cx);
        self.task_cancel(id, cx);
    }

    /// A key the fading end of the list hides by more than a third is not there to be tapped.
    pub(super) fn veiled(&self, i: usize) -> bool {
        let flat = self.flat();
        let (from, to) = self.key_box(i).on_screen.span(flat);
        let (near, far) = self.on_screen_box(self.layout().list).span(flat);
        let (before, after) = self.fades_px(self.fade_list);
        let clear = to.min(far - after) - from.max(near + before);
        clear < (to - from) * 2.0 / 3.0
    }

    /// The list scrolls until the key stands whole, a peek from the end it was hidden at.
    pub(super) fn reveal(&mut self, i: usize) {
        const PEEK: f32 = 18.0;
        let flat = self.flat();
        let (from, to) = self.item_box(i).span(flat);
        let (near, far) = self.on_screen_box(self.layout().list).span(flat);
        let by = if from + to > near + far { to - (far - PEEK) } else { from - (near + PEEK) };
        let was = self.list_scroll;
        self.scroll_list(was + by);
        self.scroll_smoothly(was);
    }

    /// Where each key of the list, or each meter, starts along its list, how long one is and how
    /// many there are.
    fn row_starts(&self, meters: bool) -> (Vec<f32>, f32, usize) {
        let flat = self.flat();
        let layout = self.layout();
        let (part, size, count) = if meters { (layout.meters.unwrap_or_default(), METER, self.meters.len()) } else { (layout.list, self.cell, self.items.len()) };
        let start = part.span(flat).0 - layout.pill.span(flat).0;
        let starts = (0..count).map(|i| (start + i as f32 * size).round()).collect();
        (starts, size.round(), count)
    }
}
