//! The capsule itself: what it shows and what it does about what happens. Nothing here knows of
//! Windows, the clock or a file: everything comes with an event.
//!
//! The state and what reaches it is here; the presses are in `press`, the end grip in `grip`, the
//! label in `label`, the geometry in `place`, the picture in `ops`.

use super::grip::Reaching;
use super::label::{Anchor, Card};
use super::meters::{Latest, Pull, Tick};
use super::motion::Motion;
use super::paint::{Measure, Op, Part};
use super::place::Along;
use super::press::{Carry, Moved, Press};
use super::tasks::Glide;
use super::view::{Edge, Effect, Event, Item, Meter, Reach, Saved, Sign, Task, Theme, View};
use std::collections::{HashMap, VecDeque};

pub(super) const LABEL_STAYS_MS: u64 = 4000;
pub(super) const HOVER_MS: u64 = 300;
pub(super) const SIGNS_MS: u64 = 4000;
const NOTE_MS: u64 = 2000;
const FLASH_MS: u64 = 140;
const ADDED_MS: u64 = 3000;
const TIP_MS: u64 = 6000;
const FAILED_MS: u64 = 2500;

/// The plus at the foot, the same picture as the record's.
pub(super) const PLUS: &str = r#"<svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round"><path d="M12 5.5v13M5.5 12h13"/></svg>"#;

/// Where the effects of the handlers of one event go.
pub(super) type Cx = Vec<Effect>;

/// A key of `shown` (or a meter) as it was drawn: a later drawing makes another one.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub(super) struct Elem {
    pub at: usize,
    pub drawing: u64,
}

/// What a place of `shown` holds.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Kind {
    Item,
    Plus,
    Gear,
    Fold,
    Unfold,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Timer {
    /// A press held long enough to ask for its label.
    Long(Elem),
    /// The label of a long press that never ended goes.
    Drop,
    /// A meter held long enough to be carried, and the end of such a hold that never ended.
    Hold(Elem),
    DropTick,
    Hover(Anchor),
    /// The label of a meter or a task goes, a while after the release.
    HideCard,
    Glide,
    CloseLabel,
    Signs,
    Flash,
    Tip,
    LostReach,
}

#[derive(Debug, Clone, Copy)]
struct Due {
    id: u64,
    at: u64,
    what: Timer,
}

/// A drawing that waits: whether it brings a new set, and its note.
#[derive(Debug, Clone, Default)]
struct Later {
    set: bool,
    note: Option<String>,
}

#[derive(Debug, Clone)]
pub(super) struct Failure {
    at: Option<usize>,
    title: String,
    why: String,
}

/// What is to be done once a drawing asked for is made or put off.
#[derive(Debug, Default)]
struct Asked {
    failure: Option<Failure>,
    /// Where the keys and the meters are to be scrolled back to.
    scroll: Option<(f32, f32)>,
}

#[derive(Debug, Default)]
pub struct Core {
    pub(super) now: u64,
    pub(super) size: (f32, f32),
    pub(super) calm: bool,

    // What the last view said
    pub(super) edge: Edge,
    pub(super) theme: Theme,
    pub(super) accent: String,
    pub(super) tablet: bool,
    pub(super) sound: bool,
    pub(super) lost_words: String,
    pub(super) folded: bool,
    pub(super) unfold_glyph: String,
    pub(super) add: (String, String),
    pub(super) gear: Sign,
    pub(super) fold_sign: Sign,
    pub(super) cell: f32,
    /// The items of the last view that was not folded; none while folded.
    pub(super) items: Vec<Item>,
    pub(super) count: usize,
    pub(super) rims: HashMap<usize, u8>,
    age: Option<u32>,
    pub(super) meters: Vec<Meter>,
    pub(super) reach: Vec<Reach>,
    pub(super) room: Option<(f32, f32)>,
    pub(super) lengths: Option<(f32, f32)>,
    pub(super) length: Option<usize>,
    pub(super) split: Option<f32>,
    /// The generation of the list of meters drawn.
    pub(super) generation: Option<u64>,
    pub(super) latest: Option<Latest>,
    pub(super) no_data: String,
    pub(super) used: String,
    pub(super) tasks: Vec<Task>,
    pub(super) task_cells: usize,
    /// The words of the cell of more tasks.
    pub(super) more_words: (String, String),
    pub(super) glides: HashMap<String, Glide>,
    pub(super) glide_timer: Option<u64>,

    /// How long the pill was last drawn along itself; none: as long as the window leaves.
    pub(super) pill_len: Option<f32>,
    /// The parts of the keys and of the meters, when there are meters.
    pub(super) shares: Option<(f32, f32)>,
    pub(super) list_scroll: f32,
    pub(super) meter_scroll: f32,
    /// The positions at the last look: a change is a scroll.
    was_scroll: (f32, f32),
    /// More before and after the list and the meters, as the last look found.
    pub(super) fade_list: (bool, bool),
    pub(super) fade_meters: (bool, bool),

    /// Counts the drawings of the keys and of the foot.
    pub(super) drawing: u64,
    pub(super) foot_drawing: u64,

    pub(super) press: Option<Press>,
    pub(super) carry: Option<Carry>,
    /// By place in the list: the keys a carry moved, and the meters.
    pub(super) moved: Vec<Moved>,
    pub(super) moved_meters: Vec<Moved>,
    pub(super) reaching: Option<Reaching>,
    pub(super) pull: Option<Pull>,
    pub(super) tick: Option<Tick>,
    /// The pointer of a press on the tasks.
    pub(super) task_press: Option<u32>,
    /// The meter whose sign-in was asked for, by what was sent and what was tapped, and its name.
    pub(super) signing: Option<(usize, Elem, String)>,
    pub(super) down: Option<Elem>,
    pub(super) flashed: Option<Elem>,
    /// What the cursor lights.
    pub(super) hot: Option<Anchor>,
    pub(super) grip_hot: bool,
    pub(super) divider_hot: bool,
    pub(super) stretch_hot: bool,
    pub(super) stretch_pulled: bool,
    pub(super) dragging: bool,
    after_touch: bool,
    over_pill: bool,

    pub(super) signs: bool,
    closing: bool,

    pub(super) card: Option<Card>,
    /// How far the meters were scrolled when the label of one opened.
    pub(super) card_at: f32,
    pub(super) failing: bool,
    pub(super) tip: Option<String>,
    tip_words: String,
    pub(super) added: Vec<usize>,
    added_until: u64,
    set_change: bool,
    later: Option<Later>,
    failed: Option<Failure>,
    /// What follows each drawing asked for.
    asked: VecDeque<Asked>,

    timers: Vec<Due>,
    last_timer: u64,
    pub(super) card_timer: Option<u64>,
    pub(super) signs_timer: Option<u64>,
    flash_timer: Option<u64>,
    tip_timer: Option<u64>,

    pub(super) motion: Motion,
    /// The places in the settings file of the keys last drawn: what a set brought is not among them.
    before: Vec<usize>,
}

impl Core {
    pub fn new() -> Core {
        Core::default()
    }

    /// Something happened at `now`, ms since 1970. Returns what is to be done about it, in order.
    pub fn event(&mut self, now: u64, event: Event, _measure: &dyn Measure) -> Vec<Effect> {
        // Texts are measured only when drawn: a label closed before that is never asked for
        self.now = now;
        let mut fx = Cx::new();
        let cx = &mut fx;
        match event {
            Event::Size(w, h) => {
                self.size = (w, h);
                self.clamp_scroll();
            }
            Event::Calm(calm) => self.calm = calm,
            Event::Down { id, kind, at } => self.pointer_down(id, kind, at, cx),
            Event::Move { id, at } => self.pointer_move(id, at, cx),
            Event::Up { id, at } => self.pointer_up(id, at, cx),
            Event::Cancel { id } => self.pointer_cancel(id, cx),
            Event::Lost { id } => self.pointer_lost(id, cx),
            Event::Hover(at) => self.hover(at, cx),
            Event::Wheel { at, by } => self.wheel(at, by),
            Event::View { view, set, note } => self.drawn(*view, set, note),
            Event::Set(note) => self.redraw(true, note, None, cx),
            Event::Reload => {
                self.dragging = false;
                self.redraw(false, None, None, cx);
            }
            Event::Carry => {
                self.press = None;
                self.down = None;
                if let Some(tick) = &mut self.tick {
                    tick.down = false;
                }
                self.hide_card();
                self.dragging = true;
            }
            Event::Stretch => self.end_by_rust(cx),
            Event::Failed { at, title, why } => self.fail(Failure { at, title, why }),
            Event::Marks(marks) => {
                for it in &mut self.items {
                    if let Some(&(on, live)) = marks.get(it.at) {
                        it.on = on;
                        it.live = live;
                    }
                }
            }
            Event::Held(held) => {
                for it in &mut self.items {
                    it.held = held.contains(&it.at);
                }
            }
            Event::Rims { age, rims } => {
                if Some(age) == self.age {
                    self.rims = rims.into_iter().collect();
                }
            }
            Event::Added { at, tip } => {
                self.added = at;
                self.tip_words = tip;
                self.added_until = self.now + ADDED_MS;
                self.show_added();
            }
            Event::Saved(Saved::FootClosed) => self.foot_closed(cx),
            Event::Saved(Saved::Length | Saved::Divider) => {
                self.put_off(false, None);
                self.after_press(cx);
            }
            Event::Saved(Saved::MoveFailed) => self.redraw(false, None, None, cx),
            Event::Meters { generation, readings, values } => self.meter_values(generation, readings, values),
            Event::Tasks { cells, tasks } => self.tasks_told(cells, tasks, cx),
            Event::SignIn { meter, words } => self.signed_in(meter, words),
            Event::Tick => self.tick(cx),
        }
        self.look();
        self.animate();
        fx
    }

    /// When to send `Event::Tick`; none: nothing is waiting for a time.
    pub fn wake(&self) -> Option<u64> {
        self.timers.iter().map(|t| t.at).min()
    }

    /// The picture at `now`, back to front.
    pub fn paint(&self, now: u64, measure: &dyn Measure) -> Vec<Op> {
        let mut ops = self.ops(measure);
        self.in_motion(now, &mut ops);
        ops
    }

    /// What is at a point of the window. `Outside` and `Label` let a press through to the window
    /// behind; `Grip` and `Unfold` are what Windows drags.
    pub fn part_at(&self, at: (f32, f32)) -> Part {
        self.hit(at)
    }

    /// How far the keys and the meters are scrolled.
    #[allow(dead_code)] // read by the tests of the record and the stand, which include this module
    pub fn scrolled(&self) -> (f32, f32) {
        (self.list_scroll, self.meter_scroll)
    }

    // ---------- timers

    pub(super) fn after(&mut self, ms: u64, what: Timer) -> Option<u64> {
        self.last_timer += 1;
        self.timers.push(Due { id: self.last_timer, at: self.now + ms, what });
        Some(self.last_timer)
    }

    pub(super) fn clear(&mut self, timer: Option<u64>) {
        if let Some(id) = timer {
            self.timers.retain(|t| t.id != id);
        }
    }

    /// The first of the timers whose time has come.
    fn tick(&mut self, cx: &mut Cx) {
        let due = self.timers.iter().enumerate().filter(|(_, t)| t.at <= self.now).min_by_key(|(_, t)| (t.at, t.id)).map(|(i, _)| i);
        let Some(due) = due else { return };
        match self.timers.remove(due).what {
            Timer::Long(elem) => self.long_press(elem),
            Timer::Drop => self.drop_press(cx),
            Timer::Hold(elem) => self.tick_held(elem),
            Timer::DropTick => self.drop_tick(cx),
            Timer::Hover(anchor) => self.show_card(anchor),
            Timer::HideCard => self.hide_card(),
            Timer::Glide => self.glide_on(),
            Timer::CloseLabel => self.close_label(),
            Timer::Signs => {
                if self.press.is_some() || self.reaching.is_some() || (self.over_pill && !self.after_touch) {
                    self.wait_for_signs();
                } else {
                    self.close_signs(cx);
                }
            }
            Timer::Flash => self.flashed = None,
            Timer::Tip => self.end_tip(),
            Timer::LostReach => self.end_reach(Some("lost capture"), cx),
        }
    }

    // ---------- what is shown

    /// The number of keys in `shown`: the items and, after them, the plus, the gear and the arrow.
    pub(super) fn kind(&self, i: usize) -> Option<Kind> {
        if self.folded {
            return (i == 0).then_some(Kind::Unfold);
        }
        let n = self.items.len();
        match i.checked_sub(n) {
            None => Some(Kind::Item),
            Some(0) => Some(Kind::Plus),
            Some(1) => Some(Kind::Gear),
            Some(2) => Some(Kind::Fold),
            _ => None,
        }
    }

    pub(super) fn elem(&self, at: usize) -> Elem {
        let drawing = match self.kind(at) {
            Some(Kind::Plus | Kind::Gear | Kind::Fold) => self.foot_drawing,
            _ => self.drawing,
        };
        Elem { at, drawing }
    }

    /// Whether the key is still the one on the screen.
    pub(super) fn stands(&self, e: Elem) -> bool {
        self.elem(e.at) == e && self.on_screen(e.at)
    }

    pub(super) fn on_screen(&self, i: usize) -> bool {
        match self.kind(i) {
            Some(Kind::Item | Kind::Unfold) => true,
            Some(Kind::Plus) => !self.signs,
            Some(Kind::Gear | Kind::Fold) => self.signs,
            None => false,
        }
    }

    // ---------- the drawing

    fn put_off(&mut self, set: bool, note: Option<String>) {
        let was = self.later.take().unwrap_or_default();
        self.later = Some(Later { set: set || was.set, note: note.filter(|n| !n.is_empty()).or(was.note) });
    }

    fn busy(&self) -> bool {
        self.press.is_some() || self.reaching.is_some() || self.pull.is_some() || self.tick.is_some() || self.task_press.is_some()
    }

    /// Asks for the view; `then` is said once it is drawn or put off.
    fn redraw(&mut self, set: bool, note: Option<String>, then: Option<Failure>, cx: &mut Cx) {
        if self.busy() {
            self.put_off(set, note);
            if let Some(f) = then {
                self.fail(f);
            }
            return;
        }
        cx.push(Effect::Ask { set, note });
        self.asked.push_back(Asked { failure: then, scroll: None });
    }

    /// Asks for the view and has the lists scrolled to `scroll` after it.
    pub(super) fn redraw_kept(&mut self, scroll: (f32, f32), cx: &mut Cx) {
        let before = self.asked.len();
        self.redraw(false, None, None, cx);
        if self.asked.len() > before {
            if let Some(asked) = self.asked.back_mut() {
                asked.scroll = Some(scroll);
            }
        }
    }

    /// The answer to `Effect::Ask`.
    fn drawn(&mut self, view: View, set: bool, note: Option<String>) {
        let Asked { failure: then, scroll } = self.asked.pop_front().unwrap_or_default();
        if self.busy() {
            self.put_off(set, note);
        } else {
            self.set_change |= set;
            self.render(view);
            if let Some(note) = note.filter(|n| !n.is_empty()) {
                self.open_card(Anchor::List, note, String::new());
                self.card_timer = self.after(NOTE_MS, Timer::CloseLabel);
            }
        }
        if let Some(f) = then {
            self.fail(f);
        }
        if let Some((list, meters)) = scroll {
            self.scroll_list(list);
            self.scroll_meters(meters);
        }
    }

    fn render(&mut self, view: View) {
        self.hide_card();
        self.tablet = view.tablet;
        self.sound = view.click_sound;
        self.lost_words = view.lost;
        self.theme = view.theme;
        self.accent = view.accent;
        self.edge = view.edge;
        self.folded = view.folded;
        self.lengths = view.pill;
        // A drawing makes every key anew and takes the lists out of the window, so they come back
        // unscrolled
        self.drawing += 1;
        self.list_scroll = 0.0;
        self.meter_scroll = 0.0;
        self.carry = None;
        self.moved.clear();
        self.moved_meters.clear();
        if view.folded {
            self.clear(self.signs_timer);
            self.signs = false;
            self.set_change = false;
            self.stretch_pill();
            self.unfold_glyph = view.unfold;
            self.items.clear();
            self.meters.clear();
            self.tasks.clear();
            self.task_cells = 0;
            self.track_tasks();
            self.shares = None;
            return;
        }
        self.cell = view.cell;
        self.count = view.items.len();
        self.rims = view.items.iter().filter_map(|it| it.rim.map(|r| (it.at, r))).collect();
        self.age = view.age;
        self.items = view.items;
        self.meters = view.meters;
        self.tasks = view.tasks;
        self.track_tasks();
        self.task_cells = view.task_cells;
        if let Some(words) = view.more_tasks {
            self.more_words = words;
        }
        self.generation = view.generation;
        self.keep_newest(view.readings);
        self.no_data = view.no_data.filter(|w| !w.is_empty()).unwrap_or_else(|| "—".into());
        self.used = view.used;
        self.split = view.divider.map(|d| d as f32);
        self.length = view.length;
        self.reach = view.reach;
        self.room = view.room;
        self.add = view.add;
        self.gear = view.gear;
        self.fold_sign = view.fold;
        self.draw_foot();
        self.fade();
        let shown: Vec<usize> = self.items.iter().map(|it| it.at).collect();
        if self.set_change {
            // The list goes back to its start, where the first keys stand still, and the keys the
            // program brought fade in where they land
            self.set_change = false;
            self.list_scroll = 0.0;
            for (i, at) in shown.iter().enumerate() {
                if !self.before.contains(at) {
                    self.appear(i);
                }
            }
        }
        self.before = shown;
        self.show_added();
        self.show_tip();
    }

    /// The foot is made anew, and the keys and meters share the room that leaves.
    pub(super) fn draw_foot(&mut self) {
        self.foot_drawing += 1;
        self.share();
    }

    // ---------- the signs

    pub(super) fn open_signs(&mut self, cx: &mut Cx) {
        self.signs = true;
        self.draw_foot();
        self.wait_for_signs();
        cx.push(Effect::Foot(true));
    }

    pub(super) fn wait_for_signs(&mut self) {
        self.clear(self.signs_timer);
        self.signs_timer = self.after(SIGNS_MS, Timer::Signs);
    }

    pub(super) fn close_signs(&mut self, cx: &mut Cx) {
        self.clear(self.signs_timer);
        if !self.signs || self.closing {
            return;
        }
        self.closing = true;
        cx.push(Effect::Foot(false));
    }

    fn foot_closed(&mut self, cx: &mut Cx) {
        self.closing = false;
        if !self.signs {
            return;
        }
        self.signs = false;
        if !self.folded {
            self.draw_foot();
        }
        // The end grip goes with the signs, and a drag of it with the grip
        self.end_reach(Some("the signs closed"), cx);
    }

    // ---------- after a press

    /// A tap that ran its action: for a moment its key dips as if held.
    pub(super) fn flash(&mut self, elem: Elem) {
        self.clear(self.flash_timer);
        self.flashed = Some(elem);
        self.flash_timer = self.after(FLASH_MS, Timer::Flash);
    }

    pub(super) fn click(&self, cx: &mut Cx) {
        if self.sound {
            cx.push(Effect::Click);
        }
    }

    /// The drawing that was put off comes first: drawing closes any label, so the words about a
    /// key that did not work come up after it.
    pub(super) fn after_press(&mut self, cx: &mut Cx) {
        let failed = self.failed.take();
        match self.later.take() {
            Some(later) => self.redraw(later.set, later.note, failed, cx),
            None => match failed {
                Some(f) => self.fail(f),
                None => self.show_tip(),
            },
        }
    }

    pub(super) fn end_by_rust(&mut self, cx: &mut Cx) {
        let Some(reaching) = self.reaching.take() else { return };
        self.clear(reaching.lost);
        self.stretch_pulled = false;
        self.put_off(false, None);
        self.after_press(cx);
    }

    pub(super) fn put_off_drawing(&mut self) {
        self.put_off(false, None);
    }

    // ---------- labels that come by themselves

    /// A tap did not do what its key is for. While a key is held the words wait for the release.
    fn fail(&mut self, f: Failure) {
        self.failed = self.press.is_some().then(|| f.clone());
        if self.press.is_some() || self.folded {
            return;
        }
        let at = match f.at {
            None => Some(self.count + if self.signs { 2 } else { 0 }),
            Some(at) => self.items.iter().position(|it| it.at == at),
        };
        let Some(at) = at.filter(|&i| self.on_screen(i)) else { return };
        self.clear(self.card_timer);
        let elem = self.elem(at);
        self.open_card(Anchor::Key(elem), f.title, f.why);
        self.failing = true;
        self.card_timer = self.after(FAILED_MS, Timer::CloseLabel);
    }

    /// The new keys stand in view: the label beside the list asks for a tap.
    fn start_tip(&mut self) {
        if self.tip_words.is_empty() {
            return;
        }
        self.tip = Some(std::mem::take(&mut self.tip_words));
        self.clear(self.tip_timer);
        self.tip_timer = self.after(TIP_MS, Timer::Tip);
        self.show_tip();
    }

    fn show_tip(&mut self) {
        let Some(tip) = self.tip.clone() else { return };
        if self.folded || self.press.is_some() || self.failing || self.card.is_some() {
            return;
        }
        self.open_card(Anchor::List, tip, String::new());
    }

    /// Only the tip's own words are closed: a note in its place keeps its time.
    pub(super) fn end_tip(&mut self) {
        // Called by its timer and by a tap on a key
        self.clear(self.tip_timer);
        let Some(tip) = self.tip.take() else { return };
        if self.card.as_ref().is_some_and(|c| c.anchor == Anchor::List && c.title == tip) {
            self.hide_card();
        }
    }

    fn close_label(&mut self) {
        self.hide_card();
        self.show_tip();
    }

    /// The keys the card of programs added are brought into view; then the tip.
    fn show_added(&mut self) {
        if self.added.is_empty() || self.folded {
            return;
        }
        if self.now > self.added_until {
            self.added.clear();
            return;
        }
        let Some(last) = self.items.iter().rposition(|it| self.added.contains(&it.at)) else { return };
        if self.veiled(last) {
            self.reveal(last);
        }
        if !self.veiled(last) {
            self.added.clear();
            self.start_tip();
        }
    }

    // ---------- the cursor and the wheel

    /// How many tasks the cell of more stands for.
    pub(super) fn more_tasks_count(&self) -> usize {
        if self.tasks.len() > self.task_cells {
            (self.tasks.len() + 1).saturating_sub(self.task_cells)
        } else {
            0
        }
    }

    fn hover(&mut self, at: Option<(f32, f32)>, cx: &mut Cx) {
        let was_over = self.over_pill && !self.after_touch;
        let part = at.map_or(Part::Outside, |at| self.hit(at));
        self.over_pill = part != Part::Outside;
        // The cursor moves the end grip too, for a mouse only: a finger leaves it where it was
        if let (Some(at), true) = (at, self.reaching.as_ref().is_some_and(|r| r.mouse)) {
            return self.reach_to(self.along(at), cx);
        }
        if at.is_none() {
            self.after_touch = false;
        }
        // The mouse left the pill: the signs have their time again from now
        if self.signs && was_over && !self.over_pill {
            self.wait_for_signs();
        }
        if at.is_none() && self.press.as_ref().is_some_and(|p| p.long && !p.carried) {
            self.drop_press(cx);
        }
        // While a meter or a task is pressed its label is the press's, not the cursor's
        if self.tick.is_some() || self.task_press.is_some() {
            return;
        }
        let shows = at.is_some() && !self.after_touch && self.press.is_none();
        let part = if shows { part } else { Part::Outside };
        self.grip_hot = part == Part::Grip;
        self.divider_hot = part == Part::Divider;
        self.stretch_hot = part == Part::Stretch;
        let drawing = self.drawing;
        let over = match part {
            Part::Meter(at) => Some(Anchor::Meter(Elem { at, drawing })),
            Part::Task(at) => Some(Anchor::Task(Elem { at, drawing })),
            _ => self.key_of(part).map(|i| Anchor::Key(self.elem(i))),
        };
        // A key drawn anew is another one
        if over == self.hot {
            return;
        }
        self.hot = over;
        if self.press.is_some() {
            return;
        }
        let quiet = !self.failing && self.tip.is_none();
        if quiet {
            self.hide_card();
        }
        let Some(anchor) = over else { return };
        if !self.tablet && !self.failing && self.tip.is_none() {
            self.card_timer = self.after(HOVER_MS, Timer::Hover(anchor));
        }
    }

    pub(super) fn touched(&mut self, mouse: bool) {
        self.after_touch = !mouse;
        self.hot = None;
    }

    fn wheel(&mut self, at: (f32, f32), by: f32) {
        match self.hit(at) {
            Part::Key(_) | Part::List => self.scroll_list(self.list_scroll + by),
            Part::Meter(_) | Part::Meters => self.scroll_meters(self.meter_scroll + by),
            _ => {}
        }
    }

    // ---------- scrolling

    /// What the browser did after each step: the fades, and whatever follows a list that moved.
    fn look(&mut self) {
        for _ in 0..4 {
            self.clamp_scroll();
            self.fade();
            let now = (self.list_scroll, self.meter_scroll);
            if now == self.was_scroll {
                return;
            }
            let list_moved = now.0 != self.was_scroll.0;
            let meters_moved = now.1 != self.was_scroll.1;
            self.was_scroll = now;
            // A meter's label does not follow it along its list
            if meters_moved && now.1 != self.card_at && matches!(self.card.as_ref().map(|c| c.anchor), Some(Anchor::Meter(_))) {
                self.hide_card();
            }
            if list_moved {
                self.follow_card();
                self.show_added();
            }
        }
    }

    pub(super) fn along(&self, at: (f32, f32)) -> f32 {
        at.along(self.flat())
    }

    pub(super) fn flat(&self) -> bool {
        self.edge == Edge::Top
    }
}
