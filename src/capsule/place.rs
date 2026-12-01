//! Where everything stands: the parts of the pill, the keys and the meters along their lists, what
//! is at a point, and how far a list scrolls. The numbers are the page's.

use super::core::{Core, Kind};
use super::paint::{Part, Rect};
use super::press::Moved;
use super::view::Edge;

pub(super) const PILL: f32 = 60.0;
/// The window keeps this before and after the pill.
const ROOM: f32 = 12.0;
const GRIP: f32 = 44.0;
const ADD: f32 = 38.0;
const END: f32 = 3.0;
const STRETCH: f32 = 44.0;
pub(super) const LINE: f32 = 14.0;
pub(super) const METER: f32 = 52.0;
/// The fade of an end of a list with more past it.
const FADE: f32 = 26.0;

/// A point or a size along the capsule: across for a capsule at the top, down at the sides.
pub(super) trait Along {
    fn along(self, flat: bool) -> f32;
}

impl Along for (f32, f32) {
    fn along(self, flat: bool) -> f32 {
        if flat {
            self.0
        } else {
            self.1
        }
    }
}

#[derive(Debug, Clone, Copy, Default)]
pub(super) struct Box4 {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
}

impl Box4 {
    pub fn new(x: f32, y: f32, w: f32, h: f32) -> Box4 {
        Box4 { x, y, w, h }
    }

    /// Where it starts and ends along the capsule.
    pub fn span(&self, flat: bool) -> (f32, f32) {
        if flat {
            (self.x, self.x + self.w)
        } else {
            (self.y, self.y + self.h)
        }
    }

    pub fn rect(&self) -> Rect {
        [self.x, self.y, self.w, self.h]
    }

    fn has(&self, at: (f32, f32)) -> bool {
        at.0 >= self.x && at.0 < self.x + self.w && at.1 >= self.y && at.1 < self.y + self.h
    }

    pub fn middle(&self) -> (f32, f32) {
        (self.x + self.w / 2.0, self.y + self.h / 2.0)
    }

    /// A box of `w` by `h` with the same middle.
    pub fn inner(&self, w: f32, h: f32) -> Box4 {
        let (x, y) = self.middle();
        Box4::new(x - w / 2.0, y - h / 2.0, w, h)
    }

    /// Scaled about `about` and then moved.
    pub fn transformed(&self, about: (f32, f32), scale: f32, by: (f32, f32)) -> Box4 {
        Box4::new(about.0 + (self.x - about.0) * scale + by.0, about.1 + (self.y - about.1) * scale + by.1, self.w * scale, self.h * scale)
    }

    /// A part of it, from `from` along the capsule and `len` long.
    fn slice(&self, flat: bool, from: f32, len: f32) -> Box4 {
        if flat {
            Box4::new(self.x + from, self.y, len, self.h)
        } else {
            Box4::new(self.x, self.y + from, self.w, len)
        }
    }

    fn length(&self, flat: bool) -> f32 {
        if flat {
            self.w
        } else {
            self.h
        }
    }
}

/// The parts of the pill, where they would stand if it were not carried.
#[derive(Debug, Default)]
pub(super) struct Layout {
    pub pill: Box4,
    pub grip: Box4,
    pub list: Box4,
    pub divider: Option<Box4>,
    pub meters: Option<Box4>,
    /// The line before the tasks, and their cells.
    pub taskline: Option<Box4>,
    pub tasks: Option<Box4>,
    /// The places in `shown` of the signs of the foot, and where they are.
    pub foot: Vec<(usize, Box4)>,
    pub stretch: Option<Box4>,
}

/// A key as it is drawn.
pub(super) struct KeyBox {
    /// The key's box, with every move and scale it has.
    pub on_screen: Box4,
    pub scale: f32,
}

impl Core {
    pub(super) fn pill_box(&self) -> Box4 {
        let (w, h) = self.size;
        if self.flat() {
            let long = if self.folded { PILL } else { self.pill_len.unwrap_or(w - 2.0 * ROOM) };
            return Box4::new(ROOM, 0.0, long, PILL);
        }
        let long = if self.folded { PILL } else { self.pill_len.unwrap_or(h - 2.0 * ROOM) };
        let x = if self.edge == Edge::Left { 0.0 } else { w - PILL };
        Box4::new(x, ROOM, PILL, long)
    }

    pub(super) fn layout(&self) -> Layout {
        let flat = self.flat();
        let pill = self.pill_box();
        if self.folded {
            return Layout { pill, ..Layout::default() };
        }
        let meters = !self.meters.is_empty();
        let foot: &[usize] = if self.signs { &[1, 2] } else { &[0] };
        let stretch = if self.signs { STRETCH } else { 0.0 };
        let mut at = GRIP;
        let rest = pill.length(flat) - GRIP - END - ADD * foot.len() as f32 - stretch - self.section();
        let (list_len, meters_len) = match self.shares.filter(|_| meters) {
            Some((k, m)) => (k, m),
            None => (rest.max(0.0), 0.0),
        };
        let mut next = |len: f32| {
            let b = pill.slice(flat, at, len);
            at += len;
            b
        };
        let list = next(list_len);
        let divider = meters.then(|| next(LINE));
        let meters = meters.then(|| next(meters_len));
        let taskline = (self.task_cells > 0).then(|| next(LINE));
        let tasks = (self.task_cells > 0).then(|| next(self.task_cells as f32 * METER));
        let foot = foot.iter().map(|&k| (self.items.len() + k, next(ADD))).collect();
        let stretch = self.signs.then(|| next(STRETCH));
        Layout { pill, grip: pill.slice(flat, 0.0, GRIP), list, divider, meters, taskline, tasks, foot, stretch }
    }

    /// What the section of tasks and its line take of the pill.
    fn section(&self) -> f32 {
        if self.task_cells > 0 {
            LINE + self.task_cells as f32 * METER
        } else {
            0.0
        }
    }

    // ---------- meters and tasks

    /// The cell of a meter, with the move of a carry, before the lift.
    pub(super) fn meter_box(&self, i: usize) -> Box4 {
        let Some(list) = self.layout().meters else { return Box4::default() };
        let shift = self.moved_meter(i).by;
        list.slice(self.flat(), i as f32 * METER - self.meter_scroll + shift, METER)
    }

    pub(super) fn moved_meter(&self, i: usize) -> Moved {
        self.moved_meters.get(i).copied().unwrap_or_default()
    }

    /// The meters in the order they are drawn: those that stand out last.
    pub(super) fn meter_order(&self) -> impl DoubleEndedIterator<Item = usize> + '_ {
        let all = 0..self.meters.len();
        all.clone().filter(|&i| !self.moved_meter(i).carried).chain(all.filter(|&i| self.moved_meter(i).carried))
    }

    pub(super) fn task_box(&self, i: usize) -> Box4 {
        let Some(tasks) = self.layout().tasks else { return Box4::default() };
        tasks.slice(self.flat(), i as f32 * METER, METER)
    }

    // ---------- the carried capsule

    /// What a box of the pill becomes while Windows carries the capsule: lifted off its edge and a
    /// little larger.
    pub(super) fn on_screen_box(&self, b: Box4) -> Box4 {
        if !self.dragging || self.folded {
            return b;
        }
        b.transformed(self.pill_box().middle(), self.lift_scale(), self.lift_by())
    }

    pub(super) fn lift_scale(&self) -> f32 {
        if self.dragging && !self.folded {
            1.03
        } else {
            1.0
        }
    }

    /// Which way a carried capsule is lifted off its edge, and how far.
    pub(super) fn lift_by(&self) -> (f32, f32) {
        match self.edge {
            Edge::Right => (-8.0, 0.0),
            Edge::Left => (8.0, 0.0),
            Edge::Top => (0.0, 8.0),
        }
    }

    // ---------- keys

    /// The cell of the key at a place of `shown`, with the move of a carry, before the lift.
    fn cell_box(&self, i: usize) -> Box4 {
        let layout = self.layout();
        if self.folded {
            return layout.pill;
        }
        if i < self.items.len() {
            let flat = self.flat();
            let shift = self.moved(i).by;
            return layout.list.slice(flat, i as f32 * self.cell - self.list_scroll + shift, self.cell);
        }
        layout.foot.iter().find(|f| f.0 == i).map_or_else(Box4::default, |f| f.1)
    }

    /// What a carry did to the key at a place of `shown`: nothing to the foot's.
    pub(super) fn moved(&self, i: usize) -> Moved {
        if i >= self.items.len() {
            return Moved::default();
        }
        self.moved.get(i).copied().unwrap_or_default()
    }

    /// The places of the keys of the list in the order they are drawn: those that stand out last.
    pub(super) fn drawn_order(&self) -> impl DoubleEndedIterator<Item = usize> + '_ {
        let all = 0..self.items.len();
        all.clone().filter(|&i| !self.moved(i).carried).chain(all.filter(|&i| self.moved(i).carried))
    }

    /// The cell of a key as it is on the screen.
    pub(super) fn item_box(&self, i: usize) -> Box4 {
        self.on_screen_box(self.cell_box(i))
    }

    /// The scale a key itself is drawn at: held, flashed, carried.
    pub(super) fn key_scale(&self, i: usize) -> f32 {
        let e = self.elem(i);
        if self.moved(i).carried {
            1.12
        } else if self.flashed == Some(e) || self.down == Some(e) {
            0.92
        } else {
            1.0
        }
    }

    pub(super) fn key_box(&self, i: usize) -> KeyBox {
        let (w, h) = match self.kind(i) {
            Some(Kind::Plus | Kind::Gear | Kind::Fold) if self.flat() => (30.0, 46.0),
            Some(Kind::Plus | Kind::Gear | Kind::Fold) => (46.0, 30.0),
            _ => (46.0, 46.0),
        };
        let scale = self.key_scale(i);
        let key = self.cell_box(i).inner(w, h);
        let key = key.inner(w * scale, h * scale);
        KeyBox { on_screen: self.on_screen_box(key), scale: scale * self.lift_scale() }
    }

    /// The place in `shown` of a part that is a key.
    pub(super) fn key_of(&self, part: Part) -> Option<usize> {
        let n = self.items.len();
        match part {
            Part::Key(i) => Some(i),
            Part::Plus => Some(n),
            Part::Gear => Some(n + 1),
            Part::Fold => Some(n + 2),
            Part::Unfold => Some(0),
            _ => None,
        }
    }

    // ---------- what is at a point

    /// Whether a press on the part is the keys' strip's to take.
    pub(super) fn in_keys(&self, part: Part) -> bool {
        !matches!(part, Part::Outside | Part::Label | Part::Grip)
    }

    pub(super) fn hit(&self, at: (f32, f32)) -> Part {
        let layout = self.layout();
        // A carried capsule is looked into where it is shown
        let at = if self.dragging && !self.folded {
            let (about, by, s) = (self.pill_box().middle(), self.lift_by(), self.lift_scale());
            (about.0 + (at.0 - by.0 - about.0) / s, about.1 + (at.1 - by.1 - about.1) / s)
        } else {
            at
        };
        let flat = self.flat();
        let pill = layout.pill;
        if self.folded {
            return if pill.has(at) { Part::Unfold } else { Part::Outside };
        }
        // The strip before the handle belongs to it
        let before = if flat { Box4::new(pill.x - ROOM, pill.y, ROOM, pill.h) } else { Box4::new(pill.x, pill.y - ROOM, pill.w, ROOM) };
        if before.has(at) || layout.grip.has(at) {
            return Part::Grip;
        }
        if let Some(s) = layout.stretch {
            if s.has(at) {
                return Part::Stretch;
            }
        }
        if layout.list.has(at) {
            // Of keys over each other the one drawn last
            let over = self.drawn_order().rev().find(|&i| self.cell_box(i).has(at));
            return over.map_or(Part::List, Part::Key);
        }
        if layout.divider.is_some_and(|d| d.has(at)) {
            return Part::Divider;
        }
        if layout.meters.is_some_and(|m| m.has(at)) {
            let over = self.meter_order().rev().find(|&i| self.meter_box(i).has(at));
            return over.map_or(Part::Meters, Part::Meter);
        }
        if layout.taskline.is_some_and(|l| l.has(at)) {
            return Part::TaskLine;
        }
        if layout.tasks.is_some_and(|t| t.has(at)) {
            let over = (0..self.task_cells).find(|&i| self.task_box(i).has(at));
            return over.map_or(Part::Tasks, Part::Task);
        }
        for &(i, b) in &layout.foot {
            if b.has(at) {
                return match self.kind(i) {
                    Some(Kind::Gear) => Part::Gear,
                    Some(Kind::Fold) => Part::Fold,
                    _ => Part::Plus,
                };
            }
        }
        if pill.has(at) {
            Part::Pill
        } else {
            Part::Outside
        }
    }

    // ---------- sharing the room, scrolling, fades

    /// The keys and the meters share the room between them as `parts` in layout.rs does.
    pub(super) fn share(&mut self) {
        self.shares = (!self.meters.is_empty()).then(|| self.parts(self.room_now()));
        self.stretch_pill();
        self.clamp_scroll();
    }

    pub(super) fn stretch_pill(&mut self) {
        let Some((short, long)) = self.lengths else { return };
        self.pill_len = (!self.folded).then_some(if self.signs { long } else { short });
    }

    pub(super) fn room_now(&self) -> f32 {
        if let Some((short, long)) = self.room {
            return if self.signs { long } else { short };
        }
        let Some((short, long)) = self.lengths else { return 0.0 };
        let signs = if self.signs { ADD + STRETCH } else { 0.0 };
        let line = if self.meters.is_empty() { 0.0 } else { LINE };
        (if self.signs { long } else { short }) - GRIP - ADD - END - signs - line - self.section()
    }

    /// The line moves the border inside the room a whole meter at a time.
    pub(super) fn parts(&self, room: f32) -> (f32, f32) {
        let (n, m, cell) = (self.count as f32, self.meters.len() as f32, self.cell);
        let r = room.max(0.0);
        if self.count == 0 {
            return (0.0, (m * METER).min(r));
        }
        if cell + METER > r {
            let k = r * cell / (cell + METER);
            return (k, r - k);
        }
        let most = m.min(((r - cell) / METER + 1e-6).floor());
        let fewest = most.min(((r - n * cell) / METER - 1e-6).ceil().max(1.0));
        let wanted = self.split.map_or(most, |s| ((1.0 - s) * r / METER).round().max(0.0));
        let shown = wanted.max(fewest).min(most);
        (r - shown * METER, shown * METER)
    }

    /// How far a list of `len` px of content scrolls in a part of `client` px.
    fn scroll_end(content: f32, client: f32) -> f32 {
        (content - client).max(0.0)
    }

    fn ends(&self) -> (f32, f32) {
        let flat = self.flat();
        let layout = self.layout();
        if self.folded {
            return (0.0, 0.0);
        }
        let list = Self::scroll_end(self.items.len() as f32 * self.cell, layout.list.length(flat));
        // Down the side a meter reached one px past its cell on the page, where it was drawn at the
        // moment, a carried one's place included; across the top it did not
        let reach = |i: usize| i as f32 * METER + self.moved_meter(i).by + METER + if flat { 0.0 } else { 1.0 };
        let long = (0..self.meters.len()).map(reach).fold(self.meters.len() as f32 * METER, f32::max);
        let meters = layout.meters.map_or(0.0, |m| Self::scroll_end(long, m.length(flat)));
        (list, meters)
    }

    pub(super) fn scroll_list(&mut self, to: f32) {
        self.list_scroll = to.clamp(0.0, self.ends().0);
    }

    pub(super) fn scroll_meters(&mut self, to: f32) {
        self.meter_scroll = to.clamp(0.0, self.ends().1);
    }

    pub(super) fn clamp_scroll(&mut self) {
        let (list, meters) = self.ends();
        self.list_scroll = self.list_scroll.min(list);
        self.meter_scroll = self.meter_scroll.min(meters);
    }

    /// A list says where it goes on: whether there is more before it and after it.
    pub(super) fn fade(&mut self) {
        let (list, meters) = self.ends();
        self.fade_list = (self.list_scroll > 2.0, self.list_scroll < list - 2.0);
        self.fade_meters = (self.meter_scroll > 2.0, self.meter_scroll < meters - 2.0);
    }

    pub(super) fn fades_px(&self, (before, after): (bool, bool)) -> (f32, f32) {
        let px = |on| if on { FADE } else { 0.0 };
        (px(before), px(after))
    }
}
