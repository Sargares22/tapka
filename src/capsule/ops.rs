//! The list of what is drawn, back to front: the page's colours and the cascade of its styles, in
//! the order the page drew them.

use super::core::{Core, Elem, Kind, PLUS};
use super::label::Anchor;
use super::paint::{Align, Draw, Measure, Op, Part, Rect, Rgba, Role, Shape, Style};
use super::place::{Box4, PILL};
use super::view::{Edge, Theme};

/// Above this a meter takes the warning colour.
const WARN: u8 = 80;

pub(super) struct Palette {
    pub track: Rgba,
    pub warn: Rgba,
    pill: Rgba,
    key: Rgba,
    key_hot: Rgba,
    pub label: Rgba,
    pub ink: Rgba,
    ink_2: Rgba,
    pub ink_dim: Rgba,
    accent: Rgba,
    pub rim: Rgba,
    bar: Rgba,
    bar_hot: Rgba,
}

const fn solid(r: u8, g: u8, b: u8) -> Rgba {
    [r as f32, g as f32, b as f32, 1.0]
}

fn with_alpha(c: Rgba, alpha: f32) -> Rgba {
    [c[0], c[1], c[2], alpha]
}

/// `share` of `a` and the rest of `b`, both solid.
fn mix(a: Rgba, b: Rgba, share: f32) -> Rgba {
    let m = |i: usize| (a[i] * share + b[i] * (1.0 - share)).round();
    [m(0), m(1), m(2), 1.0]
}

impl Palette {
    pub fn of(theme: Theme, accent: &str) -> Palette {
        let hex = |i: usize| accent.get(i..i + 2).and_then(|h| u8::from_str_radix(h, 16).ok());
        let accent = match (hex(1), hex(3), hex(5)) {
            (Some(r), Some(g), Some(b)) => solid(r, g, b),
            _ => solid(0x8a, 0xb4, 0xff),
        };
        let veil = |c: f32, a: f32| [c, c, c, a];
        match theme {
            Theme::Dark => Palette {
                pill: solid(14, 15, 18),
                key: solid(28, 29, 34),
                key_hot: solid(42, 44, 51),
                label: solid(23, 24, 28),
                ink: solid(255, 255, 255),
                ink_2: solid(230, 232, 238),
                ink_dim: solid(139, 143, 154),
                accent,
                rim: veil(255.0, 0.10),
                bar: veil(255.0, 0.28),
                bar_hot: veil(255.0, 0.55),
                track: veil(255.0, 0.08),
                warn: solid(255, 179, 64),
            },
            Theme::Light => Palette {
                pill: solid(238, 240, 244),
                key: solid(255, 255, 255),
                key_hot: solid(223, 227, 234),
                label: solid(255, 255, 255),
                ink: solid(21, 23, 28),
                ink_2: solid(42, 45, 52),
                ink_dim: solid(103, 108, 120),
                accent,
                rim: veil(0.0, 0.12),
                bar: veil(0.0, 0.28),
                bar_hot: veil(0.0, 0.55),
                track: veil(0.0, 0.08),
                warn: solid(196, 106, 0),
            },
        }
    }
}

fn op(part: Part, role: Role, rect: Rect, draw: Draw) -> Op {
    Op { part, role, rect, scale: 1.0, alpha: 1.0, grey: false, draw }
}

/// A box. Corners that do not fit the box are made smaller, all together.
pub(super) fn box_op(part: Part, role: Role, at: Box4, corners: [f32; 4], fill: Rgba, line: Option<(f32, Rgba)>, shadow: Option<(f32, f32, Rgba)>) -> Op {
    let c = corners;
    let fit = |side: f32, two: f32| side / if two > 0.0 { two } else { 1.0 };
    let f = 1f32.min(fit(at.w, c[0] + c[1])).min(fit(at.w, c[2] + c[3])).min(fit(at.h, c[0] + c[3])).min(fit(at.h, c[1] + c[2]));
    op(part, role, at.rect(), Draw::Box { corners: c.map(|r| r * f), fill, line, shadow })
}

pub(super) fn text_op(part: Part, role: Role, at: Box4, text: &str, style: Style, color: Rgba, align: Align) -> Op {
    op(part, role, at.rect(), Draw::Text { text: text.into(), style, color, align, lines: 0 })
}

/// A box in the pill: carried with it.
fn in_pill(core: &Core, mut o: Op) -> Op {
    let [x, y, w, h] = o.rect;
    o.rect = core.on_screen_box(Box4::new(x, y, w, h)).rect();
    o.scale = core.lift_scale();
    o
}

/// A thin bar of the handle, a line or a grip, in the pill. A grip's is rounded, a line is not.
fn bar(core: &Core, part: Part, at: Box4, color: Rgba) -> Op {
    let radius = if matches!(part, Part::Divider | Part::TaskLine) { 0.0 } else { 3.0 };
    in_pill(core, box_op(part, Role::Bar, at, [radius; 4], color, None, None))
}

/// The thin line across a cell of 14 px before the meters or the tasks, `off` in from the pill's
/// sides.
fn line_box(d: Box4, flat: bool, off: f32) -> Box4 {
    if flat {
        Box4::new(d.x + 6.5, d.y + off, 1.0, d.h - 2.0 * off)
    } else {
        Box4::new(d.x + off, d.y + 6.5, d.w - 2.0 * off, 1.0)
    }
}

fn letter(name: &str) -> String {
    name.chars().next().map(|c| c.to_uppercase().collect()).unwrap_or_default()
}

impl Core {
    pub(super) fn ops(&self, measure: &dyn Measure) -> Vec<Op> {
        let p = Palette::of(self.theme, &self.accent);
        let layout = self.layout();
        let flat = self.flat();
        let mut out = Vec::new();
        // Before the first view there is no capsule yet
        if self.drawing == 0 {
            return out;
        }
        out.push(self.pill_op(&p, layout.pill));
        if self.folded {
            self.key_ops(&p, 0, &mut out);
        } else {
            out.push(self.grip_op(&p, layout.grip));
            out.push(self.clip_op(Part::List, layout.list, self.fade_list));
            // A carried key is drawn over the others
            for i in self.drawn_order() {
                self.key_ops(&p, i, &mut out);
            }
            if let (Some(d), Some(m)) = (layout.divider, layout.meters) {
                // Under the cursor or pulled, the line is longer and in the accent
                let lit = self.divider_hot || self.pull.is_some();
                let (off, color) = if lit { (10.0, p.accent) } else { (14.0, p.bar) };
                out.push(bar(self, Part::Divider, line_box(d, flat, off), color));
                out.push(self.clip_op(Part::Meters, m, self.fade_meters));
                // A carried meter is drawn over the others
                for i in self.meter_order() {
                    self.meter_ops(&p, i, &mut out);
                }
            }
            if let (Some(line), Some(tasks)) = (layout.taskline, layout.tasks) {
                out.push(bar(self, Part::TaskLine, line_box(line, flat, 14.0), p.bar));
                out.push(in_pill(self, box_op(Part::Tasks, Role::Box, tasks, [0.0; 4], with_alpha(p.accent, 0.09), None, None)));
                for i in 0..self.task_cells {
                    self.task_ops(&p, i, &mut out);
                }
            }
            for &(i, _) in &layout.foot {
                self.key_ops(&p, i, &mut out);
            }
            if let Some(s) = layout.stretch {
                out.push(self.stretch_op(&p, s));
            }
        }
        self.label_ops(&p, measure, &mut out);
        out
    }

    fn pill_op(&self, p: &Palette, at: Box4) -> Op {
        let r = 22.0;
        let corners = match self.edge {
            _ if self.dragging => [r; 4],
            Edge::Right => [r, 0.0, 0.0, r],
            Edge::Left => [0.0, r, r, 0.0],
            Edge::Top => [0.0, 0.0, r, r],
        };
        let (line, shadow) = if self.dragging {
            ((1.5, with_alpha(p.accent, 0.7)), (6.0, 12.0, [0.0, 0.0, 0.0, 0.5]))
        } else {
            ((1.0, p.rim), (2.0, 10.0, [0.0, 0.0, 0.0, 0.35]))
        };
        in_pill(self, box_op(Part::Pill, Role::Box, at, corners, p.pill, Some(line), Some(shadow)))
    }

    fn grip_op(&self, p: &Palette, g: Box4) -> Op {
        let (len, color) = if self.dragging {
            (34.0, p.accent)
        } else if self.grip_hot {
            (30.0, p.bar_hot)
        } else {
            (26.0, p.bar)
        };
        let at = if self.flat() { Box4::new(g.x + 20.0, g.y + PILL / 2.0 - len / 2.0, 5.0, len) } else { Box4::new(g.x + PILL / 2.0 - len / 2.0, g.y + 20.0, len, 5.0) };
        bar(self, Part::Grip, at, color)
    }

    fn stretch_op(&self, p: &Palette, s: Box4) -> Op {
        let (len, color) = if self.stretch_pulled {
            (34.0, p.accent)
        } else if self.stretch_hot {
            (30.0, p.bar_hot)
        } else {
            (26.0, p.bar)
        };
        let at = if self.flat() {
            Box4::new(s.x + s.w - 22.0, s.y + PILL / 2.0 - len / 2.0, 5.0, len)
        } else {
            Box4::new(s.x + PILL / 2.0 - len / 2.0, s.y + s.h - 22.0, len, 5.0)
        };
        bar(self, Part::Stretch, at, color)
    }

    fn clip_op(&self, part: Part, at: Box4, fades: (bool, bool)) -> Op {
        let (before, after) = self.fades_px(fades);
        in_pill(self, op(part, Role::Clip, at.rect(), Draw::Clip { before, after, across: self.flat() }))
    }

    /// The key at a place of `shown`: its box, the bar of a running program, what is on it and the
    /// ring along its rim.
    fn key_ops(&self, p: &Palette, i: usize, out: &mut Vec<Op>) {
        let Some(kind) = self.kind(i) else { return };
        let elem = self.elem(i);
        let part = match kind {
            Kind::Item => Part::Key(i),
            Kind::Plus => Part::Plus,
            Kind::Gear => Part::Gear,
            Kind::Fold => Part::Fold,
            Kind::Unfold => Part::Unfold,
        };
        let item = (kind == Kind::Item).then(|| &self.items[i]);
        let add = matches!(kind, Kind::Plus | Kind::Gear | Kind::Fold);
        let unfold = kind == Kind::Unfold;
        let (hot, down) = (self.hot == Some(Anchor::Key(elem)), self.down == Some(elem));
        let flash = self.flashed == Some(elem);
        let carried = self.moved(i).carried;
        let lit = item.is_some_and(|it| it.live || it.held);
        let lost = item.is_some_and(|it| it.lost);
        let alpha = if lost {
            0.45
        } else if self.dragging {
            0.6
        } else {
            1.0
        };
        // The later rule of the page's styles wins
        let mut fill = p.key;
        let mut color = p.ink_2;
        let mut line = None;
        let mut shadow = None;
        if lit {
            fill = mix(p.accent, p.key, 0.24);
            line = Some((1.5, p.accent));
        }
        if hot || down {
            fill = p.key_hot;
        }
        if flash {
            fill = mix(p.accent, p.key_hot, 0.28);
            line = Some((1.0, with_alpha(p.accent, 0.45)));
        }
        if carried {
            fill = p.key_hot;
            line = Some((1.5, p.accent));
            shadow = Some((4.0, 10.0, [0.0, 0.0, 0.0, 0.45]));
        }
        if add {
            fill = if hot || down { p.key } else { [0.0; 4] };
            color = if hot || down { p.ink_2 } else { p.ink_dim };
        }
        if unfold {
            fill = mix(p.accent, p.key, if hot || down { 0.36 } else { 0.24 });
            line = Some((1.5, p.accent));
            color = p.ink;
        }
        let key = self.key_box(i);
        let at = key.on_screen;
        // A part of the key, with the key's alpha and grey
        let on_key = |mut o: Op| {
            o.scale = key.scale;
            o.alpha = alpha;
            o.grey = lost;
            o
        };
        let radius = if add { 11.0 } else { 14.0 };
        if fill[3] != 0.0 || line.is_some() || shadow.is_some() {
            // The corners are the style's own: the scale is told apart
            let side = |v: f32| v / key.scale;
            let mut b = box_op(part, Role::Box, Box4::new(0.0, 0.0, side(at.w), side(at.h)), [radius; 4], fill, line, shadow);
            b.rect = at.rect();
            out.push(on_key(b));
        }
        if item.is_some_and(|it| it.on) {
            let c = self.item_box(i);
            let s = self.lift_scale();
            let bar = match self.edge {
                Edge::Right => Box4::new(c.x + c.w - 4.5 * s, c.y + c.h / 2.0 - 7.0 * s, 3.0 * s, 14.0 * s),
                Edge::Left => Box4::new(c.x + 1.5 * s, c.y + c.h / 2.0 - 7.0 * s, 3.0 * s, 14.0 * s),
                Edge::Top => Box4::new(c.x + c.w / 2.0 - 7.0 * s, c.y + 1.5 * s, 14.0 * s, 3.0 * s),
            };
            let (w, h) = if self.flat() { (14.0, 3.0) } else { (3.0, 14.0) };
            let mut o = box_op(part, Role::Bar, Box4::new(0.0, 0.0, w, h), [2.0; 4], p.accent, None, None);
            o.rect = bar.rect();
            o.scale = s;
            out.push(o);
        }
        let (glyph, picture, name) = match kind {
            Kind::Item => {
                let it = &self.items[i];
                (it.glyph.as_deref(), it.icon.as_deref(), it.name.as_str())
            }
            Kind::Plus => (Some(PLUS), None, ""),
            Kind::Gear => (Some(self.gear.glyph.as_str()), None, ""),
            Kind::Fold => (Some(self.fold_sign.glyph.as_str()), None, ""),
            Kind::Unfold => (Some(self.unfold_glyph.as_str()), None, ""),
        };
        let icon = |side: f32| at.inner(side * key.scale, side * key.scale);
        if let Some(svg) = glyph.filter(|g| !g.is_empty()) {
            out.push(on_key(op(part, Role::Icon, icon(if add { 20.0 } else { 24.0 }).rect(), Draw::Glyph { svg: svg.into(), color })));
        } else if let Some(src) = picture {
            out.push(on_key(op(part, Role::Icon, icon(24.0).rect(), Draw::Picture { src: src.into(), on: Some((p.key, p.ink_2)) })));
        } else if !name.is_empty() {
            out.push(on_key(text_op(part, Role::Letter, at, &letter(name), Style::Letter, color, Align::Center)));
        }
        if let Some(it) = item {
            // A key of a program with a meter shows it; another, the progress on the taskbar
            let value = match it.ring {
                Some(m) => Some(self.meters.get(m).and_then(|m| m.reading.value)),
                None => self.rims.get(&it.at).map(|&v| Some(v)),
            };
            if let Some(value) = value {
                let color = if value.is_some_and(|v| v > WARN) { p.warn } else { p.accent };
                let draw = Draw::Arc { shape: Shape::Rim, value: value.unwrap_or(0) as f32, color, track: p.track };
                out.push(on_key(op(part, Role::Arc, at.rect(), draw)));
            }
        }
    }

    fn meter_down(&self, i: usize) -> bool {
        let elem = Elem { at: i, drawing: self.drawing };
        self.tick.as_ref().is_some_and(|t| t.down && t.meter == Some(elem))
    }

    /// The square dips and stands out as a key does, and what is on it with it.
    pub(super) fn meter_scale(&self, i: usize) -> f32 {
        if self.meter_down(i) {
            0.92
        } else if self.moved_meter(i).carried {
            1.12
        } else {
            1.0
        }
    }

    fn meter_ops(&self, p: &Palette, i: usize, out: &mut Vec<Op>) {
        let meter = &self.meters[i];
        let part = Part::Meter(i);
        let reading = &meter.reading;
        let cell = self.meter_box(i);
        // The square, the percent under it: at the top of the cell, or in its middle when flat
        let top = if self.flat() { cell.y + (cell.h - 34.0 - 3.0 - 12.0) / 2.0 } else { cell.y + 2.5 };
        let square = Box4::new(cell.x + (cell.w - 34.0) / 2.0, top, 34.0, 34.0);
        let elem = Elem { at: i, drawing: self.drawing };
        let carried = self.moved_meter(i).carried;
        let down = self.meter_down(i);
        let hot = self.hot == Some(Anchor::Meter(elem));
        let scale = self.meter_scale(i);
        let dial = square.inner(34.0 * scale, 34.0 * scale);
        let none = reading.value.is_none();
        let stale = reading.stale && !none;
        let alpha = if self.dragging { 0.6 } else { 1.0 };
        let in_meter = |mut o: Op| {
            o.alpha = alpha;
            in_pill(self, o)
        };
        let on_dial = |o: Op| {
            let mut o = in_meter(o);
            o.scale *= scale;
            if matches!(o.role, Role::Icon | Role::Letter) && (none || stale) {
                o.alpha *= 0.45;
                o.grey = true;
            }
            o
        };
        let fill = if hot || down || carried { p.key_hot } else { p.key };
        let line = carried.then_some((1.5, p.accent));
        let shadow = carried.then_some((4.0, 10.0, [0.0, 0.0, 0.0, 0.45]));
        let mut back = box_op(part, Role::Box, square, [10.0; 4], fill, line, shadow);
        back.rect = dial.rect();
        out.push(on_dial(back));
        let arc = |role, shape, at: Box4, value: Option<u8>, share: f32| {
            let warn = value.is_some_and(|v| v > WARN);
            let full = if stale { p.ink_dim } else if warn { p.warn } else { p.accent };
            // The second outline is fainter than the square's own
            let faint = if stale { 0.6 } else if warn { 0.7 } else { 0.6 };
            let color = with_alpha(full, if share < 1.0 { faint } else { 1.0 });
            op(part, role, at.rect(), Draw::Arc { shape, value: value.unwrap_or(0) as f32, color, track: p.track })
        };
        out.push(on_dial(arc(Role::Arc, Shape::Square, dial, reading.value, 1.0)));
        if reading.outer.is_some() {
            out.push(on_dial(arc(Role::Outer, Shape::Outer, dial.inner(39.0 * scale, 39.0 * scale), reading.outer, 0.6)));
        }
        match &meter.icon {
            Some(src) => out.push(on_dial(op(part, Role::Icon, dial.inner(16.0 * scale, 16.0 * scale).rect(), Draw::Picture { src: src.clone(), on: None }))),
            None => out.push(on_dial(text_op(part, Role::Letter, dial, &letter(&meter.name), Style::DialLetter, p.ink_2, Align::Center))),
        }
        let percent = reading.value.map_or_else(|| "—".to_string(), |v| format!("{v}%"));
        let under = Box4::new(cell.x, square.y + 34.0 + 3.0, cell.w, 12.0);
        out.push(in_meter(text_op(part, Role::Percent, under, &percent, Style::Percent, p.ink_dim, Align::Center)));
    }

    /// A cell of the tasks: the name, how far it is or how long it has run, and the bar. With more
    /// tasks than cells the last one says how many more.
    fn task_ops(&self, p: &Palette, i: usize, out: &mut Vec<Op>) {
        let part = Part::Task(i);
        let more = self.more_tasks_count();
        let last = more > 0 && i + 1 == self.task_cells;
        let task = self.tasks.get(i).filter(|_| !last);
        if task.is_none() && !last {
            return;
        }
        let cell = self.task_box(i);
        let alpha = if self.dragging { 0.6 } else { 1.0 };
        let in_cell = |mut o: Op| {
            o.alpha *= alpha;
            in_pill(self, o)
        };
        if self.hot == Some(Anchor::Task(Elem { at: i, drawing: self.drawing })) {
            out.push(in_cell(box_op(part, Role::Box, cell, [0.0; 4], p.key_hot, None, None)));
        }
        // 3 and 4 px around; the name, the percent and the bar 2 apart, in the middle
        let top = cell.y + 3.0 + (cell.h - 6.0 - 36.0) / 2.0;
        let (x, w) = (cell.x + 4.0, cell.w - 8.0);
        let stale = task.is_some_and(|t| t.stale);
        let running = task.is_some_and(|t| t.percent.is_none());
        let name = task.map_or(self.more_words.0.as_str(), |t| t.name.as_str());
        let how_far = match task {
            None => more.to_string(),
            Some(t) => t.percent.map_or_else(|| t.elapsed.clone(), |v| format!("{v}%")),
        };
        if !name.is_empty() {
            out.push(in_cell(text_op(part, Role::Name, Box4::new(x, top, w, 13.0), name, Style::TaskName, p.ink_dim, Align::Center)));
        }
        if !how_far.is_empty() {
            let style = if running { Style::TaskTime } else { Style::TaskPercent };
            let color = if stale { p.ink_dim } else { p.ink };
            out.push(in_cell(text_op(part, Role::Percent, Box4::new(x, top + 15.0, w, 16.0), &how_far, style, color, Align::Center)));
        }
        let Some(task) = task else { return };
        let bar = Box4::new(x, top + 33.0, w, 3.0);
        out.push(in_cell(box_op(part, Role::Track, bar, [2.0; 4], p.track, None, None)));
        let color = if stale { p.warn } else { p.accent };
        // Without a percent the bar only runs; with less motion it stands whole and faint
        let (share, faint) = match task.percent {
            None if self.calm => (100.0, 0.5),
            None => (40.0, 1.0),
            Some(v) => (task.id.as_ref().and_then(|id| self.glides.get(id)).map_or(v, |g| g.shown), 1.0),
        };
        let filled = w * share.clamp(0.0, 100.0) as f32 / 100.0;
        if filled >= 0.5 {
            // The corners fit the bar's width in whole px, as the page's did
            let mut fill = box_op(part, Role::Fill, Box4::new(bar.x, bar.y, filled.round(), bar.h), [2.0; 4], color, None, None);
            fill.rect[2] = filled;
            fill.alpha = faint;
            out.push(in_cell(fill));
        }
    }
}
