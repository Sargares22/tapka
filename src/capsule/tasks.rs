//! The tasks: the list as it came, how far each bar has got between the writes of its file, and the
//! press that shows a task's label.

use super::core::{Core, Cx, Timer, LABEL_STAYS_MS};
use super::label::Anchor;
use super::view::Task;

/// A bar between the writes is moved on this often.
const GLIDE_MS: u64 = 250;
/// The writes the speed and the usual step are taken from.
const GLIDE_POINTS: usize = 6;
/// How far past a usual step the bar goes on.
const GLIDE_SLACK: f64 = 1.2;
/// The usual step before there are two writes.
const GLIDE_STEP_MS: f64 = 10_000.0;

/// What is known of one task's bar.
#[derive(Debug, Clone)]
pub(super) struct Glide {
    /// Of each write that changed the percent: when, and the percent.
    points: Vec<(u64, f64)>,
    pub shown: f64,
    rate: Option<f64>,
    stale: bool,
}

impl Glide {
    /// Where the bar is at `now`, and whether it still moves on.
    fn at(&self, now: u64, calm: bool) -> (f64, bool) {
        let (Some(&(t0, p0)), Some(&(t1, p1))) = (self.points.first(), self.points.last()) else { return (self.shown, false) };
        let steps = self.points.len() - 1;
        let timed = steps > 0 && t1 > t0;
        let step = if timed { (t1 - t0) as f64 / steps as f64 } else { GLIDE_STEP_MS };
        let rate = self.rate.unwrap_or_else(|| if timed { (p1 - p0) / (t1 - t0) as f64 * 1000.0 } else { 0.0 });
        if self.stale || calm || rate.is_nan() || rate <= 0.0 {
            return (self.shown, false);
        }
        let quiet = now.saturating_sub(t1) as f64;
        let reach = step * GLIDE_SLACK;
        (100f64.min(self.shown.max(p1 + rate * quiet.min(reach) / 1000.0)), quiet < reach)
    }
}

impl Core {
    /// A new list of tasks: each bar learns of its write.
    pub(super) fn track_tasks(&mut self) {
        let mut seen = Vec::new();
        for t in &self.tasks {
            let (Some(id), Some(percent)) = (&t.id, t.percent) else { continue };
            seen.push(id.clone());
            let fresh = Glide { points: vec![(t.written, percent)], shown: percent, rate: None, stale: false };
            let g = self.glides.entry(id.clone()).or_insert_with(|| fresh.clone());
            let last = g.points.last().copied().unwrap_or((t.written, percent));
            // A percent lower than the last is work begun anew: the bar starts again from it
            if percent < last.1 {
                *g = fresh;
            } else if percent > last.1 && t.written > last.0 {
                g.points.push((t.written, percent));
                if g.points.len() > GLIDE_POINTS {
                    g.points.remove(0);
                }
                g.shown = g.shown.max(percent);
            }
            g.rate = t.rate;
            g.stale = t.stale;
        }
        self.glides.retain(|id, _| seen.contains(id));
        self.glide_on();
    }

    pub(super) fn glide_on(&mut self) {
        self.clear(self.glide_timer);
        let (now, calm) = (self.now, self.calm);
        let mut moving = false;
        for g in self.glides.values_mut() {
            let (shown, on) = g.at(now, calm);
            g.shown = shown;
            moving |= on;
        }
        self.glide_timer = if moving { self.after(GLIDE_MS, Timer::Glide) } else { None };
    }

    pub(super) fn tasks_told(&mut self, cells: usize, tasks: Vec<Task>, cx: &mut Cx) {
        if self.folded {
            return;
        }
        // Another number of cells has already sized the window and takes a drawing, which leaves the
        // keys and the meters scrolled as they were
        if cells != self.task_cells {
            return self.redraw_kept((self.list_scroll, self.meter_scroll), cx);
        }
        self.tasks = tasks;
        self.track_tasks();
        if let Some(anchor @ Anchor::Task(_)) = self.card.as_ref().map(|c| c.anchor) {
            self.show_card(anchor);
        }
    }

    // ---------- presses: a task does nothing but show its label

    pub(super) fn task_down(&mut self, id: u32, task: Option<usize>) {
        self.hide_card();
        self.task_press = Some(id);
        if let Some(at) = task {
            self.show_card(Anchor::Task(super::core::Elem { at, drawing: self.drawing }));
        }
    }

    pub(super) fn task_up(&mut self, id: u32, cx: &mut Cx) {
        if self.task_press.take_if(|p| *p == id).is_none() {
            return;
        }
        self.clear(self.card_timer);
        if self.card.is_some() {
            self.card_timer = self.after(LABEL_STAYS_MS, Timer::HideCard);
        }
        self.after_press(cx);
    }

    /// The press is taken away, or its capture lost.
    pub(super) fn task_cancel(&mut self, id: u32, cx: &mut Cx) {
        if self.task_press.take_if(|p| *p == id).is_none() {
            return;
        }
        self.hide_card();
        self.after_press(cx);
    }
}
