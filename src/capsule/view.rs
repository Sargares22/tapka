//! What the capsule is told and what it asks for: the view it draws, the events that reach it, the
//! effects it wants done. The names in JSON are the ones the record of the page uses
//! (`tests/golden`).

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Deserialize, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Edge {
    #[default]
    Right,
    Left,
    Top,
}

/// The theme that is drawn: whoever makes the view has already turned `system` into one of these.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Deserialize, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Theme {
    #[default]
    Dark,
    Light,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Pointer {
    Mouse,
    Touch,
    Pen,
}

/// An item as it shows. `at` is its place in the settings file.
#[derive(Debug, Clone, PartialEq, Default, Deserialize)]
#[serde(default)]
pub struct Item {
    pub at: usize,
    pub name: String,
    pub hint: Option<String>,
    /// A picture: a data address of a PNG.
    pub icon: Option<String>,
    /// A built-in icon: the SVG itself, drawn in the ink of the theme.
    pub glyph: Option<String>,
    pub on: bool,
    pub live: bool,
    pub held: bool,
    pub lost: bool,
    /// The meter of the item's program, by its place among the meters.
    pub ring: Option<usize>,
    /// The percent its program shows on the taskbar, when it has no meter.
    pub rim: Option<u8>,
}

#[derive(Debug, Clone, PartialEq, Default, Deserialize)]
#[serde(default)]
pub struct Sign {
    pub name: String,
    pub hint: String,
    pub glyph: String,
}

#[derive(Debug, Clone, PartialEq, Default, Deserialize)]
#[serde(default)]
pub struct Meter {
    pub name: String,
    pub icon: Option<String>,
    pub target: Option<String>,
    /// The service of an AI limit.
    pub limit: Option<String>,
    #[serde(flatten)]
    pub reading: Reading,
}

/// What a meter shows now. An event that brings none for a meter empties it.
#[derive(Debug, Clone, PartialEq, Default, Deserialize)]
#[serde(default)]
pub struct Reading {
    pub value: Option<u8>,
    pub outer: Option<u8>,
    pub hint: Vec<String>,
    pub rows: Vec<String>,
    pub when: Vec<String>,
    pub ago: Option<String>,
    pub problem: Option<String>,
    pub stale: bool,
    pub sign_in: bool,
}

#[derive(Debug, Clone, PartialEq, Default, Deserialize)]
#[serde(default)]
pub struct Task {
    pub id: Option<String>,
    pub name: String,
    pub percent: Option<f64>,
    pub status: String,
    /// Percent a second, as the writer says it.
    pub rate: Option<f64>,
    /// When the file was written, ms since 1970: the same clock as `now` of `Core::event`.
    pub written: u64,
    pub stale: bool,
    pub ago: Option<String>,
    pub elapsed: String,
}

/// Everything the capsule draws. Lengths are in logical px.
#[derive(Debug, Clone, PartialEq, Default, Deserialize)]
#[serde(default)]
pub struct View {
    pub items: Vec<Item>,
    pub cell: f32,
    pub tablet: bool,
    pub edge: Edge,
    pub theme: Theme,
    /// `#rrggbb`.
    pub accent: String,
    pub click_sound: bool,
    /// The plus: its name and hint.
    pub add: (String, String),
    pub gear: Sign,
    pub fold: Sign,
    pub unfold: String,
    pub folded: bool,
    /// The pill with the plus and with the two signs; without it the pill fills the window between
    /// the rooms for its shadow.
    pub pill: Option<(f32, f32)>,
    pub length: Option<usize>,
    /// The room the keys and the meters share, with the plus and with the signs.
    pub room: Option<(f32, f32)>,
    pub reach: Vec<Reach>,
    pub meters: Vec<Meter>,
    pub tasks: Vec<Task>,
    pub task_cells: usize,
    pub more_tasks: Option<(String, String)>,
    pub generation: Option<u64>,
    pub readings: Option<u64>,
    pub divider: Option<f64>,
    pub lost: String,
    pub no_data: Option<String>,
    pub used: String,
    pub age: Option<u32>,
}

/// What the end grip may stretch the capsule to: the cells, the pill with the signs, the room of its
/// keys and meters.
#[derive(Debug, Clone, Copy, PartialEq, Deserialize)]
#[serde(from = "Vec<f64>")]
pub struct Reach {
    pub cells: usize,
    pub pill: f32,
    pub room: Option<f32>,
}

impl From<Vec<f64>> for Reach {
    fn from(r: Vec<f64>) -> Reach {
        Reach { cells: r[0] as usize, pill: r[1] as f32, room: r.get(2).map(|&v| v as f32) }
    }
}

/// What a command the capsule sent came to. A command whose end changes nothing has none.
#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Saved {
    /// The window has its size for the closed foot.
    FootClosed,
    Divider,
    Length,
    /// A key or a meter could not be put where it was carried.
    MoveFailed,
}

/// Everything that reaches the capsule. Points are logical px of the window.
#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Event {
    /// The window's size, before anything else and whenever it changes.
    Size(f32, f32),
    /// Whether the person asked Windows for less motion.
    Calm(bool),
    Down { id: u32, kind: Pointer, at: (f32, f32) },
    Move { id: u32, at: (f32, f32) },
    Up { id: u32, at: (f32, f32) },
    /// The press was taken away.
    Cancel { id: u32 },
    /// The capture was lost; the pointer's own events may still come (the end grip waits for them).
    Lost { id: u32 },
    /// Where the cursor is over the window, the strip Windows drags included; none once it has left.
    Hover(Option<(f32, f32)>),
    Wheel { at: (f32, f32), by: f32 },
    /// The answer to `Effect::Ask`, in the order they were asked.
    View { view: Box<View>, set: bool, note: Option<String> },
    /// The program in front changed which items show; its words, the first time.
    Set(Option<String>),
    Reload,
    /// Windows began to carry the capsule; a `Reload` ends it.
    Carry,
    /// Rust ended a drag of the end grip.
    Stretch,
    Failed { at: Option<usize>, title: String, why: String },
    /// Running and live, by an item's place in the settings file.
    Marks(Vec<(bool, bool)>),
    /// The items whose key is held down, by their places in the settings file.
    Held(Vec<usize>),
    Rims { age: u32, rims: Vec<(usize, u8)> },
    Meters { generation: u64, readings: Option<u64>, values: Vec<Option<Reading>> },
    Tasks { cells: usize, tasks: Vec<Task> },
    /// The card of programs added items: their places, and the words that ask for a tap.
    Added { at: Vec<usize>, tip: String },
    Saved(Saved),
    /// What `Effect::SignIn` came to: the words to say at the meter that was tapped, or none.
    SignIn { meter: usize, words: Option<String> },
    /// The time `Core::wake` named has come.
    Tick,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Step {
    Start,
    Step,
    End,
}

/// What the capsule wants done, and nothing else.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Effect {
    Ask { set: bool, note: Option<String> },
    Tap { index: Option<usize>, pointer: Pointer },
    /// The signs opened or closed: the window is sized. Closed is answered by `Saved::FootClosed`.
    Foot(bool),
    Fold,
    Unfold,
    MoveItem { from: usize, to: usize, name: String },
    MoveMeter { from: usize, to: usize, name: String, target: Option<String> },
    OpenMeter { index: usize, name: String, target: String },
    SignIn { meter: usize, service: String },
    SetDivider(f64),
    Resize { cells: Option<usize>, step: Step, pointer: Option<Pointer>, why: Option<String> },
    SetLength(usize),
    Click,
}
