//! The capsule's stand: the recorded scenes (tests/golden) played through the core and drawn,
//! without the program; with `--window` or `--probe` in the capsule's real window at the left edge.
//!
//! cargo run --example stand -- --window           the capsule on the screen for 60 s, for a hand
//! cargo run --example stand -- --probe            ten checks with an injected finger and pen
//! cargo run --example stand -- --shots <folder>   every scene as a PNG, two dots to a px
//! cargo run --example stand -- --measures         the sizes of texts against the page's
//! cargo run --release --example stand -- --frames how long a frame of everything at once takes
//! cargo run --release --example stand -- --idle   the private memory of a process that drew once

#![allow(dead_code)]
#[path = "../src/capsule/mod.rs"]
mod capsule;
#[path = "stand_parts/live.rs"]
mod live;
#[path = "stand_parts/probe.rs"]
mod probe;

use capsule::core::Core;
use capsule::draw::Painter;
use capsule::paint::{Measure, Op, Style};
use capsule::view::{Event, Pointer, View};
use serde_json::{Map, Value};
use std::collections::HashMap;
use std::time::Instant;

const GOLDEN: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/golden/");
/// The record's clock starts here.
const T0: u64 = 1_700_000_000_000;
const SCALE: f32 = 2.0;

/// The sizes the page measured: with them a picture differs by its drawing alone.
struct Sizes(HashMap<String, (f32, f32)>);
impl Measure for Sizes {
    fn text(&self, text: &str, style: Style, max_w: f32, max_lines: u32) -> (f32, f32) {
        let wide = if max_w.is_finite() { format!("{max_w}") } else { "inf".into() };
        let key = format!("{style}|{wide}|{max_lines}|{text}");
        *self.0.get(&key).unwrap_or_else(|| panic!("the page never measured \"{key}\""))
    }
}

fn read(name: &str) -> String {
    std::fs::read_to_string(format!("{GOLDEN}{name}")).unwrap_or_else(|why| panic!("{name}: {why}"))
}

fn sizes() -> Sizes {
    Sizes(serde_json::from_str(&read("measures.json")).expect("measures.json"))
}

fn scenes() -> Vec<Value> {
    read("scenes.jsonl").lines().map(|l| serde_json::from_str(l).expect("a scene")).collect()
}

fn name(scene: &Value) -> &str {
    scene["name"].as_str().and_then(|n| n.split('/').nth(1)).expect("a name")
}

/// A core taken through a scene: it, when it ended and the window's size in logical px.
struct Played {
    core: Core,
    now: u64,
    size: (f32, f32),
}

impl Played {
    fn send(&mut self, event: Event, measure: &dyn Measure) {
        if let Event::Size(w, h) = event {
            self.size = (w, h);
        }
        self.core.event(T0 + self.now, event, measure);
    }

    /// Wakes the core whenever it asked to be, up to `to`.
    fn wait(&mut self, to: u64, measure: &dyn Measure) {
        while let Some(at) = self.core.wake().filter(|&at| at <= T0 + to) {
            self.now = at.saturating_sub(T0).max(self.now);
            self.send(Event::Tick, measure);
        }
        self.now = to;
    }

    fn ops(&self, measure: &dyn Measure) -> Vec<Op> {
        self.core.paint(T0 + self.now, measure)
    }

    fn dots(&self) -> (u32, u32) {
        ((self.size.0 * SCALE).round() as u32, (self.size.1 * SCALE).round() as u32)
    }
}

fn play(scene: &Value, measure: &dyn Measure) -> Played {
    let mut played = Played { core: Core::new(), now: 0, size: (0.0, 0.0) };
    let mut view = Map::new();
    let steps = scene["steps"].as_array().expect("steps");
    for (i, step) in steps.iter().enumerate() {
        played.now = step["t"].as_u64().expect("a time");
        let sent = &step["e"];
        // A view comes as what changed since the last one
        let event = match sent.get("view") {
            None => serde_json::from_value(sent.clone()).expect("an event"),
            Some(v) => {
                for (key, value) in v["view"].as_object().expect("a view") {
                    if value.is_null() {
                        view.remove(key);
                    } else {
                        view.insert(key.clone(), value.clone());
                    }
                }
                let whole: View = serde_json::from_value(Value::Object(view.clone())).expect("a view");
                Event::View { view: Box::new(whole), set: v["set"].as_bool().expect("set"), note: v["note"].as_str().map(String::from) }
            }
        };
        played.send(event, measure);
        let until = steps.get(i + 1).map_or(&scene["until"], |n| &n["t"]).as_u64().expect("a time");
        played.wait(until, measure);
    }
    played
}

fn save(path: &std::path::Path, (w, h): (u32, u32), dots: &[u8]) -> Result<(), String> {
    // A PNG holds colours that are not multiplied by their alpha
    let plain: Vec<u8> = dots
        .chunks_exact(4)
        .flat_map(|d| {
            let a = u32::from(d[3]);
            let by = |v: u8| (u32::from(v) * 255 + a / 2).checked_div(a).unwrap_or(0).min(255) as u8;
            [by(d[2]), by(d[1]), by(d[0]), d[3]]
        })
        .collect();
    let file = std::fs::File::create(path).map_err(|e| e.to_string())?;
    let mut encoder = png::Encoder::new(std::io::BufWriter::new(file), w, h);
    encoder.set_color(png::ColorType::Rgba);
    encoder.set_depth(png::BitDepth::Eight);
    encoder.write_header().and_then(|mut writer| writer.write_image_data(&plain)).map_err(|e| e.to_string())
}

fn shots(folder: &str) -> Result<(), String> {
    std::fs::create_dir_all(folder).map_err(|e| e.to_string())?;
    let (sizes, mut painter) = (sizes(), Painter::new(SCALE)?);
    let all = scenes();
    for scene in &all {
        let played = play(scene, &sizes);
        painter.draw(&played.ops(&sizes), played.dots())?;
        save(&std::path::Path::new(folder).join(format!("{}.png", name(scene))), played.dots(), painter.pixels())?;
    }
    println!("{} pictures in {folder}", all.len());
    Ok(())
}

fn measures() -> Result<(), String> {
    use Style::*;
    let styles = [Letter, DialLetter, Percent, TaskName, TaskPercent, TaskTime, Title, GaugeTitle, Sub, Row, RowPercent, Hint, Problem];
    let painter = Painter::new(SCALE)?;
    let page = sizes().0;
    let (mut worst, mut off) = ((0.0f32, 0.0f32), Vec::new());
    for (key, &(w, h)) in &page {
        let mut parts = key.splitn(4, '|');
        let mut part = || parts.next().ok_or_else(|| format!("a key without its parts: {key}"));
        let (style, max_w, max_lines, text) = (part()?, part()?, part()?, part()?);
        let style = *styles.iter().find(|s| s.to_string() == style).ok_or_else(|| format!("no style {style}"))?;
        let max_w = if max_w == "inf" { f32::INFINITY } else { max_w.parse().map_err(|_| format!("a width: {key}"))? };
        let got = painter.words().text(text, style, max_w, max_lines.parse().map_err(|_| format!("lines: {key}"))?);
        let apart = ((got.0 - w).abs(), (got.1 - h).abs());
        worst = (worst.0.max(apart.0), worst.1.max(apart.1));
        if apart.0 > 1.0 || apart.1 > 1.0 {
            off.push(format!("{key}: the page [{w}, {h}], DirectWrite [{:.2}, {}]", got.0, got.1));
        }
    }
    off.sort();
    off.iter().for_each(|line| println!("{line}"));
    println!("{} of {} texts within 1 px; worst: {:.2} px wide, {:.2} px high", page.len() - off.len(), page.len(), worst.0, worst.1);
    Ok(())
}

/// Everything at once: the scene with keys, meters and tasks, and a meter's label open.
fn everything(measure: &dyn Measure) -> Result<Played, String> {
    let all = scenes();
    let scene = all.iter().find(|s| name(s) == "right-dark-tasks").ok_or("no scene right-dark-tasks")?;
    let mut played = play(scene, measure);
    // The window at its real size: 696 by 1500 dots
    played.send(Event::Size(348.0, 750.0), measure);
    let meter = played.ops(measure).into_iter().find(|o| o.part.to_string() == "meter0").ok_or("no meter")?;
    let at = (meter.rect[0] + meter.rect[2] / 2.0, meter.rect[1] + meter.rect[3] / 2.0);
    played.send(Event::Down { id: 1, kind: Pointer::Touch, at }, measure);
    played.send(Event::Up { id: 1, at }, measure);
    if !played.ops(measure).iter().any(|o| o.part.to_string() == "label") {
        return Err("the label did not open".into());
    }
    Ok(played)
}

fn frames() -> Result<(), String> {
    let mut painter = Painter::new(SCALE)?;
    let played = everything(painter.words())?;
    let mut times = Vec::new();
    let started = Instant::now();
    painter.draw(&played.ops(painter.words()), played.dots())?;
    let first = started.elapsed().as_secs_f64() * 1000.0;
    // A frame as the window will make it: the list, then the drawing
    for _ in 0..300 {
        let started = Instant::now();
        let ops = played.ops(painter.words());
        painter.draw(&ops, played.dots())?;
        times.push(started.elapsed().as_secs_f64() * 1000.0);
    }
    times.sort_by(f64::total_cmp);
    let (w, h) = played.dots();
    println!("frame {w}x{h}, {} ops: median {:.2} ms, 95% {:.2} ms; the first, with nothing made yet, {first:.1} ms", played.ops(painter.words()).len(), times[times.len() / 2], times[times.len() * 95 / 100]);
    Ok(())
}

fn private_bytes() -> Result<usize, String> {
    use windows::Win32::System::ProcessStatus::{GetProcessMemoryInfo, PROCESS_MEMORY_COUNTERS, PROCESS_MEMORY_COUNTERS_EX};
    use windows::Win32::System::Threading::GetCurrentProcess;
    let mut counters = PROCESS_MEMORY_COUNTERS_EX::default();
    let size = std::mem::size_of_val(&counters) as u32;
    unsafe { GetProcessMemoryInfo(GetCurrentProcess(), std::ptr::from_mut(&mut counters).cast::<PROCESS_MEMORY_COUNTERS>(), size) }.map_err(|e| e.to_string())?;
    Ok(counters.PrivateUsage)
}

fn idle() -> Result<(), String> {
    let before = private_bytes()?;
    let mut painter = Painter::new(SCALE)?;
    let played = everything(painter.words())?;
    let ops = played.ops(painter.words());
    painter.draw(&ops, played.dots())?;
    let drawn = private_bytes()?;
    // Direct2D keeps what it worked with for a moment, and then lets it go
    std::thread::sleep(std::time::Duration::from_secs(3));
    let rested = private_bytes()?;
    let mb = |b: usize| b as f64 / (1024.0 * 1024.0);
    let (w, h) = played.dots();
    println!("drawn once {w}x{h}: private {:.1} MB, 3 s later {:.1} MB, {:.1} MB before the painter", mb(drawn), mb(rested), mb(before));
    // Held to here, as the program would hold them
    drop((painter, played, ops));
    Ok(())
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let done = match args.iter().map(String::as_str).collect::<Vec<_>>()[..] {
        ["--shots", folder] => shots(folder),
        ["--measures"] => measures(),
        ["--frames"] => frames(),
        ["--idle"] => idle(),
        ["--window"] => live::window(60),
        ["--window", "--seconds", n] => n.parse().map_err(|_| format!("not a number: {n}")).and_then(live::window),
        ["--probe"] => probe::run(),
        _ => Err("one of: --shots <folder>, --measures, --frames, --idle, --window [--seconds N], --probe".into()),
    };
    if let Err(why) = done {
        eprintln!("{why}");
        std::process::exit(1);
    }
}
