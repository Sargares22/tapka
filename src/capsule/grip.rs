//! The end grip: it follows a finger, a pen or the mouse along the capsule a whole cell at a time,
//! the pill as long as Rust said for that many cells, and saves the length once, on the release.

use super::core::{Core, Cx, Timer};
use super::view::{Effect, Pointer, Step};

/// A lost capture does not end the drag while the pointer's events still come within this.
const LOST_MS: u64 = 600;

#[derive(Debug, Clone)]
pub(super) struct Reaching {
    pub id: u32,
    /// Where along the capsule the press began, and the length of the pill then.
    at: f32,
    long: f32,
    /// The cells the drag has set, none until the pill first moved.
    cells: Option<usize>,
    pub mouse: bool,
    pub lost: Option<u64>,
}

impl Core {
    pub(super) fn reach_down(&mut self, id: u32, kind: Pointer, at: (f32, f32), cx: &mut Cx) {
        self.hide_card();
        let Some((_, long)) = self.lengths.filter(|_| !self.reach.is_empty()) else { return };
        self.reaching = Some(Reaching { id, at: self.along(at), long, cells: None, mouse: kind == Pointer::Mouse, lost: None });
        self.stretch_pulled = true;
        self.wait_for_signs();
        cx.push(Effect::Resize { cells: None, step: Step::Start, pointer: Some(kind), why: None });
    }

    /// The drag the events of a pointer belong to.
    pub(super) fn drag_of(&self, id: u32) -> Option<&Reaching> {
        self.reaching.as_ref().filter(|r| r.id == id)
    }

    pub(super) fn reach_move(&mut self, id: u32, at: (f32, f32), cx: &mut Cx) {
        let Some(r) = self.drag_of(id) else { return };
        if r.lost.is_some() {
            self.clear(r.lost);
            let again = self.after(LOST_MS, Timer::LostReach);
            if let Some(r) = &mut self.reaching {
                r.lost = again;
            }
        }
        self.reach_to(self.along(at), cx);
    }

    /// The pointer is at `to` along the capsule.
    pub(super) fn reach_to(&mut self, to: f32, cx: &mut Cx) {
        let (Some(r), Some((short, long))) = (self.reaching.as_ref(), self.lengths) else { return };
        // The length drawn now is one of the steps, so the pill moves only once the pointer is
        // nearer another
        let want = r.long + to - r.at;
        let mut best = (r.cells, long, None);
        for step in &self.reach {
            if (step.pill - want).abs() < (best.1 - want).abs() {
                best = (Some(step.cells), step.pill, step.room);
            }
        }
        let (cells, pill, room) = best;
        if pill == long {
            return;
        }
        if let Some(r) = &mut self.reaching {
            r.cells = cells;
        }
        self.length = cells;
        self.lengths = Some((short, pill));
        if let (Some((a, b)), r) = (self.room, room) {
            self.room = Some((a, r.unwrap_or(b)));
        }
        // The keys and the meters share the new room
        self.share();
        cx.push(Effect::Resize { cells, step: Step::Step, pointer: None, why: None });
    }

    /// The drag is over: let go, it saves what it set; taken away (`why`), it saves nothing.
    pub(super) fn end_reach(&mut self, why: Option<&str>, cx: &mut Cx) {
        let Some(r) = self.reaching.take() else { return };
        self.clear(r.lost);
        self.stretch_pulled = false;
        self.wait_for_signs();
        match (r.cells, why) {
            // The capsule is drawn anew once Rust has the length: `Saved::Length`
            (Some(cells), None) => cx.push(Effect::SetLength(cells)),
            _ => {
                let why = why.unwrap_or("let go without a move").to_string();
                cx.push(Effect::Resize { cells: None, step: Step::End, pointer: None, why: Some(why) });
                if r.cells.is_some() {
                    self.put_off_drawing();
                }
                self.after_press(cx);
            }
        }
    }

    pub(super) fn reach_lost(&mut self, id: u32) {
        if self.reaching.as_ref().is_none_or(|r| r.id != id || r.lost.is_some()) {
            return;
        }
        let timer = self.after(LOST_MS, Timer::LostReach);
        if let Some(r) = &mut self.reaching {
            r.lost = timer;
        }
    }
}
