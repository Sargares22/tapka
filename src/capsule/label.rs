//! The label, on the inner side of the pill, level with its key, meter or task: what it says, where
//! it stands and what it looks like.

use super::core::{Core, Elem, Kind};
use super::ops::{box_op, text_op, Palette};
use super::paint::{Align, Measure, Op, Part, Role, Style};
use super::place::{Along, Box4};
use super::view::Edge;

/// The widest a label's words get, and its padding.
const WORDS: f32 = 236.0;
const PAD: (f32, f32) = (12.0, 9.0);
/// From the edge of the window to the label.
const OFF: f32 = 70.0;
/// How thick the line over a problem is.
const RULE: f32 = 0.5;
/// The room the label keeps from the window's ends.
const MARGIN: f32 = 8.0;
/// Between the columns of the rows of a meter or a task.
const GAP: f32 = 10.0;
/// The words of a row stand this much lower than its percent: they share its baseline.
const BASELINE: f32 = 4.0;
/// The most lines a cell of more tasks lists.
const MORE_LINES: usize = 10;

/// What the label is level with.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Anchor {
    Key(Elem),
    Meter(Elem),
    Task(Elem),
    /// A note about the keys.
    List,
}

/// Width and height.
type Size = (f32, f32);

/// What the label of a meter or a task says besides its title.
#[derive(Debug, Clone, Default)]
struct Gauge {
    /// A name, a percent, when it resets.
    rows: Vec<[String; 3]>,
    hint: Vec<String>,
    problem: String,
    stale: bool,
    /// A task's words are cut to lines.
    task: bool,
}

#[derive(Debug, Clone)]
pub(super) struct Card {
    pub anchor: Anchor,
    pub title: String,
    sub: String,
    gauge: Option<Gauge>,
    /// Along the capsule, the middle of what the label is level with, as it stood when the label
    /// was put there.
    level: f32,
}

/// One line of words in the label and where it goes, from the top left of the words.
struct Line {
    role: Role,
    at: Box4,
    text: String,
    style: Style,
    align: Align,
    lines: u32,
}

/// The label laid out: its size, its words, and the top of the line over a problem.
struct Laid {
    size: Size,
    words: Vec<Line>,
    rule: Option<f32>,
}

impl Card {
    fn lay(&self, window: Size, edge: Edge, measure: &dyn Measure) -> Laid {
        let none = Gauge::default();
        let gauge = self.gauge.as_ref().unwrap_or(&none);
        // Flat, the window has room for very little under the strip
        let flat_task = gauge.task && edge == Edge::Top;
        let cut = |flat: u32, upright: u32| match (gauge.task, edge) {
            (false, _) => 0,
            (true, Edge::Top) => flat,
            _ => upright,
        };
        let mut wide = 0f32;
        let mut said = |text: &str, style, lines| {
            let size = measure.text(text, style, WORDS, lines);
            wide = wide.max(size.0);
            size.1
        };
        let title_style = if self.gauge.is_some() { Style::GaugeTitle } else { Style::Title };
        let title = said(&self.title, title_style, cut(1, 2));
        let sub = (!self.sub.is_empty()).then(|| said(&self.sub, Style::Sub, 0));
        let hints: Vec<f32> = gauge.hint.iter().map(|h| if h.is_empty() { 0.0 } else { said(h, Style::Hint, cut(3, 12)) }).collect();
        let problem_lines = u32::from(flat_task);
        let problem = (!gauge.problem.is_empty()).then(|| said(&gauge.problem, Style::Problem, problem_lines));

        // The rows are a grid: rows without names leave out the first column
        let rows: &[[String; 3]] = if flat_task { &[] } else { &gauge.rows };
        let first = usize::from(!rows.iter().any(|r| !r[0].is_empty()));
        let style = |col: usize| if col == 1 { Style::RowPercent } else { Style::Row };
        let sizes: Vec<[Size; 3]> = rows.iter().map(|r| std::array::from_fn(|c| if c < first || r[c].is_empty() { (0.0, 0.0) } else { measure.text(&r[c], style(c), f32::INFINITY, 0) })).collect();
        let mut columns: [f32; 3] = std::array::from_fn(|c| sizes.iter().map(|s| s[c].0).fold(0.0, f32::max));
        let grid = if rows.is_empty() { 0.0 } else { columns[first..].iter().sum::<f32>() + GAP * (2 - first) as f32 };
        wide = wide.max(grid);

        let mut width = wide + 2.0 * PAD.0;
        width = width.min(WORDS + 2.0 * PAD.0);
        if edge != Edge::Top {
            width = width.min(window.0 - OFF);
        }
        let inner = width - 2.0 * PAD.0;
        // What the grid leaves: the last column takes it all when there are no names
        let free = (inner - grid).max(0.0);
        if first == 0 {
            columns.iter_mut().for_each(|c| *c += free / 3.0);
        } else {
            columns[2] += free;
        }

        let mut words = Vec::new();
        let mut y = 0.0;
        let mut line = |role, top: f32, height: f32, text: &str, style, lines| {
            words.push(Line { role, at: Box4::new(0.0, top, inner, height), text: text.into(), style, align: Align::Left, lines });
        };
        line(Role::Title, y, title, &self.title, title_style, cut(1, 2));
        y += title;
        if let Some(h) = sub {
            line(Role::Sub, y + 2.0, h, &self.sub, Style::Sub, 0);
            y += 2.0 + h;
        }
        if !rows.is_empty() {
            y += 3.0;
            for (n, (row, size)) in rows.iter().zip(&sizes).enumerate() {
                let height = size[1].1;
                let mut x = 0.0;
                for c in first..3 {
                    if !row[c].is_empty() {
                        let (role, align, down) = match c {
                            0 => (Role::RowName(n), Align::Left, BASELINE),
                            1 => (Role::RowPercent(n), Align::Right, 0.0),
                            _ => (Role::RowWhen(n), Align::Left, BASELINE),
                        };
                        words.push(Line { role, at: Box4::new(x, y + down, columns[c], size[c].1), text: row[c].clone(), style: style(c), align, lines: 0 });
                    }
                    x += columns[c] + GAP;
                }
                y += height;
            }
        }
        let mut line = |role, top: f32, height: f32, text: &str, style, lines| {
            words.push(Line { role, at: Box4::new(0.0, top, inner, height), text: text.into(), style, align: Align::Left, lines });
        };
        // A task's note and, flat, its problem take their margins even with nothing in them: the
        // page's rule for a task shows them whatever they hold
        if !hints.is_empty() || gauge.task {
            y += 4.0;
            for (i, (text, &h)) in gauge.hint.iter().zip(&hints).enumerate() {
                if !text.is_empty() {
                    line(Role::Hint(i), y, h, text, Style::Hint, cut(3, 12));
                }
                y += h;
            }
        }
        let mut rule = None;
        if let Some(h) = problem {
            let (over, under) = if flat_task { (3.0, 3.0) } else { (7.0, 6.0) };
            y += over;
            rule = Some(y);
            y += RULE + under;
            line(Role::Problem, y, h, &gauge.problem, Style::Problem, problem_lines);
            y += h;
        } else if flat_task {
            y += 3.0 + RULE + 3.0;
        }
        Laid { size: (width, y + 2.0 * PAD.1), words, rule }
    }
}

impl Core {
    pub(super) fn show_card(&mut self, anchor: Anchor) {
        match anchor {
            Anchor::Key(elem) => self.show_key_card(elem),
            Anchor::Meter(elem) => self.show_meter_card(elem),
            Anchor::Task(elem) => self.show_task_card(elem),
            Anchor::List => {}
        }
    }

    fn show_key_card(&mut self, elem: Elem) {
        let (title, sub) = match self.kind(elem.at) {
            Some(Kind::Item) => {
                let it = &self.items[elem.at];
                (it.name.clone(), if it.lost { self.lost_words.clone() } else { it.hint.clone().unwrap_or_default() })
            }
            Some(Kind::Plus) => (self.add.0.clone(), self.add.1.clone()),
            Some(Kind::Gear) => (self.gear.name.clone(), self.gear.hint.clone()),
            Some(Kind::Fold) => (self.fold_sign.name.clone(), self.fold_sign.hint.clone()),
            _ => return,
        };
        self.open_card(Anchor::Key(elem), title, sub);
    }

    /// A row for the percent and one for the second number; how old a stale reading is and the
    /// file's own lines under them; the problem last.
    fn show_meter_card(&mut self, elem: Elem) {
        let Some(m) = self.meters.get(elem.at) else { return };
        let r = &m.reading;
        self.card_at = self.meter_scroll;
        let row = |at: usize, v: u8| [r.rows.get(at).cloned().unwrap_or_default(), format!("{v}\u{a0}%"), r.when.get(at).cloned().unwrap_or_default()];
        let rows = r.value.map_or_else(Vec::new, |v| std::iter::once(row(0, v)).chain(r.outer.map(|o| row(1, o))).collect());
        let sub = match r.value {
            None => self.no_data.clone(),
            Some(_) if m.limit.as_ref().is_some_and(|l| !l.is_empty()) => self.used.clone(),
            Some(_) => String::new(),
        };
        let hint = r.ago.iter().filter(|a| !a.is_empty()).chain(&r.hint).cloned().collect();
        let gauge = Gauge { rows, hint, problem: r.problem.clone().unwrap_or_default(), stale: r.stale, task: false };
        let title = m.name.clone();
        self.open_gauge(Anchor::Meter(elem), title, sub, gauge);
    }

    /// A task's label; the cell of more lists the tasks that have none.
    fn show_task_card(&mut self, elem: Elem) {
        let at = elem.at;
        let more = self.more_tasks_count();
        let how_far = |percent: Option<f64>, elapsed: &str, sign: &str| percent.map_or_else(|| elapsed.to_string(), |p| format!("{p}{sign}"));
        let (title, gauge) = if more > 0 && at + 1 == self.task_cells {
            let rest = &self.tasks[at..];
            let mut lines: Vec<String> = rest.iter().take(MORE_LINES).map(|t| format!("{} · {}", t.name, how_far(t.percent, &t.elapsed, "%"))).collect();
            if rest.len() > MORE_LINES {
                lines.push(format!("+{}", rest.len() - MORE_LINES));
            }
            (format!("{}: {more}", self.more_words.1), Gauge { hint: lines, task: true, ..Gauge::default() })
        } else {
            let Some(t) = self.tasks.get(at) else { return };
            let gauge = Gauge {
                rows: vec![[String::new(), how_far(t.percent, &t.elapsed, "\u{a0}%"), String::new()]],
                hint: (!t.status.is_empty()).then(|| t.status.clone()).into_iter().collect(),
                problem: t.ago.clone().unwrap_or_default(),
                stale: t.stale,
                task: true,
            };
            (t.name.clone(), gauge)
        };
        self.open_gauge(Anchor::Task(elem), title, String::new(), gauge);
    }

    /// A folded capsule shows no label of any kind.
    pub(super) fn open_card(&mut self, anchor: Anchor, title: String, sub: String) {
        self.put_card(Card { anchor, title, sub, gauge: None, level: 0.0 });
    }

    fn open_gauge(&mut self, anchor: Anchor, title: String, sub: String, gauge: Gauge) {
        self.put_card(Card { anchor, title, sub, gauge: Some(gauge), level: 0.0 });
    }

    fn put_card(&mut self, card: Card) {
        self.failing = false;
        if self.folded {
            return;
        }
        self.card = Some(card);
        self.place_card();
    }

    fn place_card(&mut self) {
        let Some(card) = &self.card else { return };
        let on = match card.anchor {
            Anchor::List => self.on_screen_box(self.layout().list),
            Anchor::Key(e) if self.stands(e) => self.item_box(e.at),
            Anchor::Meter(e) if e.drawing == self.drawing => self.on_screen_box(self.meter_box(e.at)),
            Anchor::Task(e) if e.drawing == self.drawing => self.on_screen_box(self.task_box(e.at)),
            _ => Box4::default(),
        };
        let (from, to) = on.span(self.flat());
        if let Some(card) = &mut self.card {
            card.level = (from + to) / 2.0;
        }
    }

    pub(super) fn hide_card(&mut self) {
        self.clear(self.card_timer);
        self.card_timer = None;
        self.failing = false;
        self.card = None;
    }

    /// The list scrolled under an open label: the label goes with its key, and closes once the key
    /// has left the part of the list that shows.
    pub(super) fn follow_card(&mut self) {
        let Some(Anchor::Key(e)) = self.card.as_ref().map(|c| c.anchor) else { return };
        if self.kind(e.at) != Some(Kind::Item) || !self.stands(e) {
            return;
        }
        let flat = self.flat();
        let (from, to) = self.item_box(e.at).span(flat);
        let middle = (from + to) / 2.0;
        let (near, far) = self.on_screen_box(self.layout().list).span(flat);
        if middle < near || middle > far {
            self.hide_card();
        } else {
            self.place_card();
        }
    }

    pub(super) fn label_ops(&self, palette: &Palette, measure: &dyn Measure, out: &mut Vec<Op>) {
        let Some(card) = &self.card else { return };
        let laid = card.lay(self.size, self.edge, measure);
        let (w, h) = laid.size;
        // Centred on its key, but inside the window
        let flat = self.flat();
        let half = (w, h).along(flat).round() / 2.0;
        let low = half + MARGIN;
        let high = (self.size.along(flat) - half - MARGIN).max(low);
        let at = card.level.max(low).min(high);
        let (x, y) = match self.edge {
            Edge::Right => (self.size.0 - OFF - w, at - h / 2.0),
            Edge::Left => (OFF, at - h / 2.0),
            Edge::Top => (at - w / 2.0, OFF),
        };
        let shadow = Some((2.0, 10.0, [0.0, 0.0, 0.0, 0.35]));
        out.push(box_op(Part::Label, Role::Box, Box4::new(x, y, w, h), [12.0; 4], palette.label, Some((1.0, palette.rim)), shadow));
        let (left, top) = (x + PAD.0, y + PAD.1);
        let stale = card.gauge.as_ref().is_some_and(|g| g.stale);
        for l in laid.words {
            // The line over a problem comes right before its words
            if l.role == Role::Problem {
                if let Some(rule) = laid.rule {
                    out.push(box_op(Part::Label, Role::Rule, Box4::new(left, top + rule, w - 2.0 * PAD.0, RULE), [0.0; 4], palette.track, None, None));
                }
            }
            let color = match l.role {
                Role::Title => palette.ink,
                Role::RowPercent(_) if !stale => palette.ink,
                Role::Problem => palette.warn,
                _ => palette.ink_dim,
            };
            let at = Box4::new(left + l.at.x, top + l.at.y, l.at.w, l.at.h);
            let mut op = text_op(Part::Label, l.role, at, &l.text, l.style, color, l.align);
            if matches!(l.role, Role::Hint(_)) {
                op.alpha = 0.85;
            }
            if let super::paint::Draw::Text { lines, .. } = &mut op.draw {
                *lines = l.lines;
            }
            out.push(op);
        }
    }
}
