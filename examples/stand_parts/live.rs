//! The capsule's real window for the stand: a recorded scene on it at the left edge of the primary
//! screen, where the program's own capsule is not, and a host that answers what it asks for as the
//! program would, writing each ask down. Nothing is run and no key is sent.

use crate::capsule::sound;
use crate::capsule::view::{Effect, Event, Saved, View};
use crate::capsule::window::{primary_screen, Bounds, Capsule, Land, Landing, Out};
use serde_json::{json, Map, Value};
use std::sync::mpsc::{Receiver, RecvTimeoutError};
use std::sync::Arc;
use std::time::{Duration, Instant};
use windows::Win32::UI::HiDpi::{SetProcessDpiAwarenessContext, DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2};

/// The scene the window shows, and its size in logical px, open and folded.
const SCENE: &str = "left-dark-tasks";
pub const OPEN: (f32, f32) = (348.0, 857.0);
pub const FOLDED: (f32, f32) = (78.0, 84.0);

/// A frame the window said it showed.
pub struct Frame {
    pub at: Instant,
    pub ms: Option<f32>,
    pub moving: bool,
}

pub struct Host {
    pub capsule: Capsule,
    outs: Receiver<Out>,
    pub view: Map<String, Value>,
    pub folded: bool,
    pub work: Bounds,
    /// Dots to a logical px, and the person's own part of it.
    pub k: f64,
    zoom: f64,
    /// Where the open capsule's window stands, down from the top of the work area.
    pub top: i32,
    pub folded_top: i32,
    /// What was asked for, and the carries, in the order told.
    pub asked: Vec<Effect>,
    pub began: usize,
    pub carried: Vec<Bounds>,
    pub frames: Vec<Frame>,
    /// How late the starts of touches came, and when the last was.
    waited: Vec<f32>,
    touched: Option<Instant>,
    pub troubles: Vec<String>,
    pub gone: bool,
    loud: bool,
    started: Instant,
}

/// The view of the scene, with a list long enough to scroll and nothing in it that moves by itself.
fn scene_view(folded_glyph: bool) -> Result<Map<String, Value>, String> {
    let all = crate::scenes();
    let find = |wanted: &str| all.iter().find(|s| crate::name(s) == wanted).ok_or_else(|| format!("no scene {wanted}"));
    let last = |wanted: &str| -> Result<Map<String, Value>, String> {
        let mut view = Map::new();
        for step in find(wanted)?["steps"].as_array().ok_or("no steps")? {
            if let Some(v) = step["e"].get("view") {
                for (key, value) in v["view"].as_object().ok_or("no view")? {
                    if value.is_null() {
                        view.remove(key);
                    } else {
                        view.insert(key.clone(), value.clone());
                    }
                }
            }
        }
        Ok(view)
    };
    let mut view = last(SCENE)?;
    view.insert("click_sound".into(), json!(true));
    if folded_glyph {
        let folded = last("left-dark-folded")?;
        if let Some(unfold) = folded.get("unfold") {
            view.insert("unfold".into(), unfold.clone());
        }
    }
    // A bar that runs or glides would keep the window drawing and never at rest
    if let Some(tasks) = view.get_mut("tasks").and_then(Value::as_array_mut) {
        for task in tasks {
            if let Some(task) = task.as_object_mut() {
                task.entry("percent").or_insert(json!(30));
                task.remove("rate");
                task.remove("written");
            }
        }
    }
    Ok(view)
}

impl Host {
    pub fn new(loud: bool) -> Result<Host, String> {
        unsafe {
            let _ = SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
        }
        let (work, scale) = primary_screen().ok_or("no screen")?;
        // The whole window fits the height of the work area, with room to be carried down
        let zoom = (0.9 * f64::from(work.3) / (f64::from(OPEN.1) * scale)).min(1.0);
        let (sender, outs) = std::sync::mpsc::channel();
        let capsule = Capsule::start(sender, true);
        let view = scene_view(true)?;
        Ok(Host { capsule, outs, view, folded: false, work, k: scale * zoom, zoom, top: 0, folded_top: 0, asked: Vec::new(), began: 0, carried: Vec::new(), frames: Vec::new(), waited: Vec::new(), touched: None, troubles: Vec::new(), gone: false, loud, started: Instant::now() })
    }

    /// Where the window stands now: against the left edge.
    pub fn bounds(&self) -> Bounds {
        let (size, top) = if self.folded { (FOLDED, self.folded_top) } else { (OPEN, self.top) };
        let (w, h) = ((f64::from(size.0) * self.k).round() as i32, (f64::from(size.1) * self.k).round() as i32);
        (self.work.0, self.work.1 + top, w, h)
    }

    pub fn place(&self) {
        let (work, k) = (self.work, self.k);
        // Carried, it stays on the left half of the screen, and the outline shows the left edge
        let landing: Landing = Arc::new(move |at: Bounds| {
            let x = at.0.clamp(work.0, (work.0 + work.2 * 2 / 5 - at.2).max(work.0));
            let y = at.1.clamp(work.1, (work.1 + work.3 - at.3).max(work.1));
            let pill = (60.0 * k).round() as i32;
            Land { at: (x, y), slot: (work.0, y, pill, at.3), radius: (30.0 * k).round() as i32, rgb: 0x008a_b4ff }
        });
        self.capsule.place(self.bounds(), self.k, Some(landing));
    }

    pub fn start(&mut self) {
        self.place();
        self.capsule.event(Event::Reload);
        self.capsule.show();
    }

    pub fn current_view(&self) -> Result<View, String> {
        let mut view = self.view.clone();
        if self.folded {
            view.insert("folded".into(), json!(true));
        }
        serde_json::from_value(Value::Object(view)).map_err(|e| e.to_string())
    }

    pub fn fold(&mut self, folded: bool) {
        self.folded = folded;
        self.place();
        self.capsule.event(Event::Reload);
    }

    fn log(&self, line: &str) {
        println!("{:7.3} {line}", self.started.elapsed().as_secs_f64());
    }

    /// Takes up what the window says for as long as given.
    pub fn pump(&mut self, how_long: Duration) {
        let end = Instant::now() + how_long;
        loop {
            let left = end.saturating_duration_since(Instant::now());
            match self.outs.recv_timeout(left) {
                Ok(out) => self.react(out),
                Err(RecvTimeoutError::Timeout) => return,
                Err(RecvTimeoutError::Disconnected) => {
                    self.gone = true;
                    return;
                }
            }
        }
    }

    fn react(&mut self, out: Out) {
        match out {
            Out::Effect(effect) => {
                self.log(&format!("effect {effect:?}"));
                self.asked.push(effect.clone());
                self.answer(effect);
            }
            Out::CarryBegan => {
                self.log("carry began");
                self.began += 1;
            }
            Out::Carried(at) => {
                self.log(&format!("carried to {at:?}"));
                self.carried.push(at);
                let top = (at.1 - self.work.1).max(0);
                if self.folded {
                    self.folded_top = top;
                } else {
                    self.top = top;
                }
                self.place();
                self.capsule.event(Event::Reload);
            }
            Out::Surroundings => {
                if let Some((work, scale)) = primary_screen() {
                    if work != self.work || (scale * self.zoom - self.k).abs() > 0.001 {
                        self.work = work;
                        self.k = scale * self.zoom;
                        self.log(&format!("the screen changed: {work:?}, {scale}"));
                        self.place();
                    }
                }
            }
            Out::Drawn { ms, moving } => self.frames.push(Frame { at: Instant::now(), ms, moving }),
            Out::Waited(ms) => {
                let pause = self.touched.map_or(0.0, |t| t.elapsed().as_secs_f32());
                self.log(&format!("touch came after {ms:.1} ms, {pause:.1} s after the last"));
                self.touched = Some(Instant::now());
                self.waited.push(ms);
            }
            Out::Trouble(why) => {
                self.log(&format!("TROUBLE {why}"));
                self.troubles.push(why);
            }
            Out::Gone => {
                self.log("the window is gone");
                self.gone = true;
            }
        }
    }

    /// What the program's thread of effects would do about it.
    fn answer(&mut self, effect: Effect) {
        match effect {
            Effect::Ask { set, note } => match self.current_view() {
                Ok(view) => self.capsule.event(Event::View { view: Box::new(view), set, note }),
                Err(why) => self.troubles.push(why),
            },
            Effect::Foot(false) => self.capsule.event(Event::Saved(Saved::FootClosed)),
            Effect::SetDivider(share) => {
                self.view.insert("divider".into(), json!(share));
                self.capsule.event(Event::Saved(Saved::Divider));
            }
            Effect::SetLength(cells) => {
                self.view.insert("length".into(), json!(cells));
                self.capsule.event(Event::Saved(Saved::Length));
            }
            Effect::MoveItem { from, to, .. } => {
                self.carry_in("items", from, to);
                self.capsule.event(Event::Reload);
            }
            Effect::MoveMeter { from, to, .. } => {
                self.carry_in("meters", from, to);
                self.capsule.event(Event::Reload);
            }
            Effect::Fold => self.fold(true),
            Effect::Unfold => self.fold(false),
            Effect::Click if self.loud => sound::click(),
            _ => {}
        }
    }

    fn carry_in(&mut self, list: &str, from: usize, to: usize) {
        let Some(entries) = self.view.get_mut(list).and_then(Value::as_array_mut) else { return };
        if from >= entries.len() || to >= entries.len() {
            return;
        }
        let moved = entries.remove(from);
        entries.insert(to, moved);
        // The places of the items in the settings file are their places in the list
        if list == "items" {
            for (at, entry) in entries.iter_mut().enumerate() {
                entry["at"] = json!(at);
            }
        }
    }
}

/// The window with the scene, for a person to try; it closes by itself.
pub fn window(seconds: u64) -> Result<(), String> {
    let mut host = Host::new(true)?;
    host.start();
    println!("the capsule is at {:?} for {seconds} s; every ask is written down, nothing runs", host.bounds());
    let end = Instant::now() + Duration::from_secs(seconds);
    while Instant::now() < end && !host.gone {
        host.pump(Duration::from_millis(100));
    }
    crate::probe::report(&host.frames);
    let n = host.waited.len();
    let late = host.waited.iter().filter(|&&ms| ms > 30.0).count();
    println!("touches: {n}, from the sensor to the window {:.1} ms at the median, {late} later than 30 ms", crate::probe::middle(&mut host.waited, 50));
    Ok(())
}
