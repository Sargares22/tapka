//! Holds src/capsule to the record (tests/golden) of the web page the capsule once was: *the page*
//! here. Its own runner: every case of the record is a test, so none is left out.
//!
//! cargo test --test golden                          every case, the first five failures in full
//! cargo test --test golden -- page/carrying         the cases with that in their name
//! cargo test --test golden -- --stage 1             the cases of a stage
//! cargo test --test golden -- --show 20 ...         more failures in full
//!
//! A case fails at its first step that differs: what it was sent, what the page did, what the core
//! did. The record is never changed to make a case pass.

#![allow(dead_code)]
#[path = "../src/capsule/mod.rs"]
mod capsule;

use capsule::core::Core;
use capsule::paint::{Align, Draw, Measure, Op, Shape, Style};
use capsule::pictures::{look, Look};
use capsule::view::{Effect, Event, View};
use serde_json::{json, Map, Value};
use std::collections::HashMap;
use std::panic::{catch_unwind, AssertUnwindSafe};

/// The record's clock starts here.
const T0: u64 = 1_700_000_000_000;
/// How far a rectangle may be from the page's, px; a label's, whose words two engines measure; a
/// channel of a colour; a share, a percent of an arc, a scale.
const NEAR: f64 = 0.5;
const NEAR_LABEL: f64 = 2.0;
const NEAR_COLOR: f64 = 1.5;
const NEAR_SHARE: f64 = 0.005;
/// How many cases the record has: fewer is a record read badly, not a pass.
const CASES: usize = 22 + 54 + 300 + 26;

/// The sizes the page measured. A text it never measured so is the core asking for the wrong one.
struct Sizes(HashMap<String, (f32, f32)>);
impl Measure for Sizes {
    fn text(&self, text: &str, style: Style, max_w: f32, max_lines: u32) -> (f32, f32) {
        let wide = if max_w.is_finite() { format!("{max_w}") } else { "inf".into() };
        let key = format!("{style}|{wide}|{max_lines}|{text}");
        *self.0.get(&key).unwrap_or_else(|| panic!("the page never measured \"{key}\" (style|max_w|max_lines|text)"))
    }
}

fn hash(text: &str) -> String {
    let h = text.bytes().fold(0x811c_9dc5_u32, |h, b| (h ^ b as u32).wrapping_mul(0x0100_0193));
    format!("{h:08x}")
}

/// An op as the record writes it.
fn written(op: &Op) -> Value {
    let mut out = Map::new();
    out.insert("id".into(), json!(format!("{}.{}", op.part, op.role)));
    out.insert("r".into(), json!(op.rect));
    if op.alpha != 1.0 {
        out.insert("a".into(), json!(op.alpha));
    }
    if op.grey {
        out.insert("g".into(), json!(1));
    }
    if (op.scale - 1.0).abs() >= 0.004 {
        out.insert("s".into(), json!(op.scale));
    }
    let draw = match &op.draw {
        Draw::Box { corners, fill, line, shadow } => {
            let mut b = json!({ "k": "box", "rc": corners, "f": fill });
            if let Some((w, c)) = line {
                b["l"] = json!([w, c]);
            }
            if let Some((down, blur, c)) = shadow {
                b["sh"] = json!([down, blur, c]);
            }
            b
        }
        Draw::Text { text, style, color, align, .. } => {
            let align = match align {
                Align::Left => "left",
                Align::Center => "center",
                Align::Right => "right",
            };
            json!({ "k": "text", "t": text, "st": style.to_string(), "c": color, "al": align })
        }
        Draw::Glyph { svg, color } => json!({ "k": "glyph", "h": hash(svg), "c": color }),
        Draw::Picture { src, on: Some((back, ink)) } => json!({ "k": "pic", "h": hash(src), "b": back, "i": ink }),
        Draw::Picture { src, on: None } => json!({ "k": "pic", "h": hash(src) }),
        Draw::Arc { shape, value, color, track } => {
            let shape = match shape {
                Shape::Rim => "rim",
                Shape::Square => "square",
                Shape::Outer => "outer",
            };
            json!({ "k": "arc", "sh": shape, "v": value, "c": color, "tr": track })
        }
        Draw::Clip { before, after, across } => json!({ "k": "clip", "b": before, "e": after, "x": across }),
    };
    out.extend(draw.as_object().unwrap().clone());
    Value::Object(out)
}

/// Where two values of an op differ: the same shape all the way down, numbers near enough.
fn apart(path: &str, want: &Value, got: &Value, label: bool) -> Option<String> {
    let differ = || Some(format!("{path}: the page {want}, the core {got}"));
    match (want, got) {
        (Value::Number(a), Value::Number(b)) => {
            let (a, b) = (a.as_f64().unwrap(), b.as_f64().unwrap());
            let field = path.rsplit(' ').next().unwrap_or("");
            let channel = ["c[", "f[", "i[", "b[", "tr[", "l[1][", "sh[2]["].iter().any(|c| field.starts_with(c));
            let near = match field.split('[').next().unwrap_or("") {
                "r" if label => NEAR_LABEL,
                "r" => NEAR,
                // The last of a colour is its alpha
                _ if channel && !field.ends_with("[3]") => NEAR_COLOR,
                _ => NEAR_SHARE,
            };
            ((a - b).abs() > near).then(differ).flatten()
        }
        (Value::Array(a), Value::Array(b)) if a.len() == b.len() => a.iter().zip(b).enumerate().find_map(|(i, (a, b))| apart(&format!("{path}[{i}]"), a, b, label)),
        (Value::Object(a), Value::Object(b)) => {
            let keys: std::collections::BTreeSet<&String> = a.keys().chain(b.keys()).collect();
            keys.into_iter().find_map(|k| apart(&format!("{path} {k}"), a.get(k).unwrap_or(&Value::Null), b.get(k).unwrap_or(&Value::Null), label))
        }
        _ => (want != got).then(differ).flatten(),
    }
}

fn id(op: &Value) -> &str {
    op["id"].as_str().unwrap_or("?")
}

/// The whole list against the record: the same ops in the same order.
fn same_list(want: &[Value], got: &[Value], label: bool) -> Result<(), String> {
    let ids = |ops: &[Value]| ops.iter().map(|o| id(o).to_string()).collect::<Vec<_>>();
    let (a, b) = (ids(want), ids(got));
    if a != b {
        let lost: Vec<_> = a.iter().filter(|i| !b.contains(i)).collect();
        let more: Vec<_> = b.iter().filter(|i| !a.contains(i)).collect();
        return Err(if lost.is_empty() && more.is_empty() { format!("the order: the page {}, the core {}", a.join(" "), b.join(" ")) } else { format!("the page has {lost:?} besides, the core has {more:?} besides") });
    }
    want.iter().zip(got).find_map(|(a, b)| apart(id(a), a, b, label || id(a).starts_with("label."))).map_or(Ok(()), Err)
}

struct Run<'a> {
    core: Core,
    sizes: &'a Sizes,
    view: Map<String, Value>,
    did: Vec<(u64, Value)>,
    now: u64,
    /// Every op as it was at the last step that recorded ops.
    drawn: Vec<(String, Value)>,
}

impl Run<'_> {
    fn send(&mut self, event: Event) {
        let effects: Vec<Effect> = self.core.event(T0 + self.now, event, self.sizes);
        let now = self.now;
        self.did.extend(effects.into_iter().map(|e| (now, serde_json::to_value(e).unwrap())));
    }

    /// The times the core asked to be woken at, up to `to`.
    fn wait(&mut self, to: u64) -> Result<(), String> {
        let mut same = 0;
        while let Some(at) = self.core.wake().filter(|&at| at <= T0 + to) {
            let at = at.saturating_sub(T0).max(self.now);
            same = if at == self.now { same + 1 } else { 0 };
            if same > 20 {
                return Err(format!("the core asks to be woken at {at} again and again"));
            }
            self.now = at;
            self.send(Event::Tick);
        }
        self.now = to;
        Ok(())
    }

    fn ops(&self) -> Vec<Value> {
        self.core.paint(T0 + self.now, self.sizes).iter().map(written).collect()
    }

    /// What step `s` led to, taken right before the next one.
    fn check(&mut self, s: &Value, until: u64) -> Result<(), String> {
        self.wait(until)?;
        let want: Vec<(u64, Value)> = s["fx"].as_array().unwrap().iter().map(|e| (e[0].as_u64().unwrap(), e[1].clone())).collect();
        let did = std::mem::take(&mut self.did);
        let told = |l: &[(u64, Value)]| l.iter().map(|(t, e)| format!("{t} {e}")).collect::<Vec<_>>().join(", ");
        let alike = want.len() == did.len() && want.iter().zip(&did).all(|((t, a), (u, b))| t == u && apart("effect", a, b, false).is_none());
        if !alike {
            return Err(format!("what it asks for: the page [{}], the core [{}]", told(&want), told(&did)));
        }
        let Some(scroll) = s["scroll"].as_array() else { return Ok(()) };
        let (keys, meters) = self.core.scrolled();
        if let Some(why) = apart("r", &json!(scroll), &json!([keys, meters]), false) {
            return Err(format!("scroll of keys and meters: {why}"));
        }
        let got = self.ops();
        let none = Vec::new();
        let label: Vec<Value> = got.iter().filter(|o| id(o).starts_with("label.")).cloned().collect();
        same_list(s["label"].as_array().unwrap_or(&none), &label, true).map_err(|why| format!("the label: {why}"))?;
        // A step may say what changed since the last one that did
        for gone in s["gone"].as_array().unwrap_or(&none) {
            self.drawn.retain(|(i, _)| i != gone.as_str().unwrap());
        }
        for op in s["ops"].as_array().unwrap_or(&none) {
            match self.drawn.iter_mut().find(|(i, _)| i == id(op)) {
                Some(old) => old.1 = op.clone(),
                None => self.drawn.push((id(op).to_string(), op.clone())),
            }
        }
        if self.drawn.is_empty() {
            return Ok(());
        }
        for op in &got {
            let Some((_, want)) = self.drawn.iter().find(|(i, _)| i == id(op)) else { return Err(format!("the core draws {} besides", id(op))) };
            if let Some(why) = apart(id(op), want, op, id(op).starts_with("label.")) {
                return Err(why);
            }
        }
        match self.drawn.iter().find(|(i, _)| !got.iter().any(|o| id(o) == i)) {
            Some((lost, _)) => Err(format!("the core does not draw {lost}")),
            None => Ok(()),
        }
    }
}

/// The event of step `s`: a view comes as what changed since the last one.
fn event(run: &mut Run, e: &Value) -> Event {
    let Some(v) = e.get("view") else { return serde_json::from_value(e.clone()).unwrap_or_else(|why| panic!("the record has an event the core does not know: {why}: {e}")) };
    for (k, x) in v["view"].as_object().unwrap() {
        if x.is_null() {
            run.view.remove(k);
        } else {
            run.view.insert(k.clone(), x.clone());
        }
    }
    let view: View = serde_json::from_value(Value::Object(run.view.clone())).unwrap_or_else(|why| panic!("a view the core does not know: {why}"));
    Event::View { view: Box::new(view), set: v["set"].as_bool().unwrap(), note: v["note"].as_str().map(String::from) }
}

fn replay(case: &Value, sizes: &Sizes) -> Result<(), String> {
    let mut run = Run { core: Core::new(), sizes, view: Map::new(), did: Vec::new(), now: 0, drawn: Vec::new() };
    let steps = case["steps"].as_array().unwrap();
    for (i, s) in steps.iter().enumerate() {
        let sent = || {
            let e = s["e"].to_string();
            format!("step {i} of {} at {} ms, {}", steps.len(), s["t"], e.chars().take(160).collect::<String>())
        };
        let until = steps.get(i + 1).map_or(&case["until"], |n| &n["t"]).as_u64().unwrap();
        run.now = s["t"].as_u64().unwrap();
        let done = catch_unwind(AssertUnwindSafe(|| {
            let e = event(&mut run, &s["e"]);
            run.send(e);
            run.check(s, until)
        }));
        match done {
            Ok(done) => done.map_err(|why| format!("{}\n    {why}", sent()))?,
            Err(p) => {
                let why = p.downcast_ref::<String>().cloned().or_else(|| p.downcast_ref::<&str>().map(|s| s.to_string())).unwrap_or_default();
                return Err(format!("{}\n    it panicked: {why}", sent()));
            }
        }
    }
    same_list(case["ops"].as_array().unwrap(), &run.ops(), false).map_err(|why| format!("at the end, {} ms\n    {why}", run.now))?;
    for hit in case["hits"].as_array().unwrap_or(&Vec::new()) {
        let at = (hit[0].as_f64().unwrap() as f32, hit[1].as_f64().unwrap() as f32);
        let part = run.core.part_at(at).to_string();
        if part != hit[2].as_str().unwrap() {
            return Err(format!("what is at {at:?}: the page {}, the core {part}", hit[2]));
        }
    }
    Ok(())
}

fn picture(case: &Value) -> Result<(), String> {
    use base64::Engine;
    let px = base64::engine::general_purpose::STANDARD.decode(case["px"].as_str().unwrap()).unwrap();
    let back = [0, 1, 2].map(|i| case["back"][i].as_u64().unwrap() as u8);
    let got = match look(&px, back) {
        Look::AsIs => "as_is",
        Look::Ink => "ink",
        Look::Plate => "plate",
    };
    if got == case["look"] { Ok(()) } else { Err(format!("the page {}, the core {got}", case["look"])) }
}

fn main() {
    let dir = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/golden/");
    let read = |name: &str| std::fs::read_to_string(format!("{dir}{name}")).unwrap_or_else(|why| panic!("{name}: {why}"));
    let lines = |name: &str| -> Vec<Value> { read(name).lines().map(|l| serde_json::from_str(l).unwrap()).collect() };
    let mut args = std::env::args().skip(1);
    let (mut only, mut stage, mut show) = (None, None, 5);
    while let Some(a) = args.next() {
        match a.as_str() {
            "--stage" => stage = args.next().and_then(|n| n.parse::<u64>().ok()),
            "--show" => show = args.next().and_then(|n| n.parse().ok()).unwrap_or(show),
            a if a.starts_with('-') => {}
            _ => only = Some(a),
        }
    }
    let sizes: HashMap<String, (f32, f32)> = serde_json::from_str(&read("measures.json")).unwrap();
    let sizes = Sizes(sizes);
    let mut cases: Vec<Value> = ["page.jsonl", "scenes.jsonl", "random.jsonl"].iter().flat_map(|f| lines(f)).collect();
    cases.extend(lines("pictures.jsonl").into_iter().map(|mut c| {
        c["name"] = json!(format!("pictures/{}", c["name"].as_str().unwrap()));
        c["stage"] = json!(3);
        c
    }));
    assert_eq!(cases.len(), CASES, "the record has another number of cases");
    // Every event and view of the record is one the core can be sent, whatever it does about it, and
    // every list of ops compared with itself is the same
    for case in cases.iter().filter(|c| c["px"].is_null()) {
        let mut run = Run { core: Core::new(), sizes: &sizes, view: Map::new(), did: Vec::new(), now: 0, drawn: Vec::new() };
        for s in case["steps"].as_array().unwrap() {
            event(&mut run, &s["e"]);
        }
        let ops = case["ops"].as_array().unwrap();
        assert_eq!(same_list(ops, ops, false), Ok(()));
    }
    std::panic::set_hook(Box::new(|_| {}));
    let mut ran = 0;
    let mut failed: Vec<(String, String)> = Vec::new();
    for case in &cases {
        let name = case["name"].as_str().unwrap();
        if only.as_ref().is_some_and(|o| !name.contains(o.as_str())) || stage.is_some_and(|s| case["stage"] != s) {
            continue;
        }
        ran += 1;
        let done = if case["px"].is_string() { catch_unwind(|| picture(case)).unwrap_or(Err("it panicked".into())) } else { replay(case, &sizes) };
        if let Err(why) = done {
            failed.push((name.into(), why));
        }
    }
    for (name, why) in failed.iter().take(show) {
        println!("FAILED {name}\n  {why}");
    }
    if failed.len() > show {
        let rest: Vec<&str> = failed[show..].iter().map(|(n, _)| n.as_str()).collect();
        println!("and {}: {}", rest.len(), rest.iter().take(40).copied().collect::<Vec<_>>().join(" "));
    }
    println!("golden: {} of {ran} cases as the page", ran - failed.len());
    if ran == 0 || !failed.is_empty() {
        std::process::exit(1);
    }
}
