//! The list of what is drawn. It is the whole picture: whoever draws it decides nothing.

/// Left, top, width, height in logical px of the window, as it lands on the screen.
pub type Rect = [f32; 4];
/// Red, green and blue 0..255, alpha 0..1.
pub type Rgba = [f32; 4];

/// A part of the capsule. Keys, meters and tasks are counted as they are drawn.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Part {
    Outside,
    Pill,
    Grip,
    List,
    Key(usize),
    Divider,
    Meters,
    Meter(usize),
    TaskLine,
    Tasks,
    Task(usize),
    Plus,
    Gear,
    Fold,
    Stretch,
    Unfold,
    Label,
}

impl std::fmt::Display for Part {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        match self {
            Part::Key(i) => write!(f, "key{i}"),
            Part::Meter(i) => write!(f, "meter{i}"),
            Part::Task(i) => write!(f, "task{i}"),
            other => write!(f, "{}", format!("{other:?}").to_lowercase()),
        }
    }
}

/// What of a part an op draws.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Role {
    Box,
    /// The plate under a picture is not here: `Draw::Picture` is drawn on one if it needs it.
    Icon,
    Letter,
    /// The bar of a running program, of a grip; the line of a divider.
    Bar,
    /// A key's rim, a meter's outline.
    Arc,
    /// A meter's second outline.
    Outer,
    Name,
    Percent,
    /// The track of a task's bar, and how far it is filled.
    Track,
    Fill,
    /// What the ops of a list are cut by.
    Clip,
    Title,
    Sub,
    RowName(usize),
    RowPercent(usize),
    RowWhen(usize),
    Hint(usize),
    /// The thin line over a label's problem.
    Rule,
    Problem,
}

impl std::fmt::Display for Role {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        match self {
            Role::RowName(i) => write!(f, "row{i}name"),
            Role::RowPercent(i) => write!(f, "row{i}percent"),
            Role::RowWhen(i) => write!(f, "row{i}when"),
            Role::Hint(i) => write!(f, "hint{i}"),
            other => write!(f, "{}", format!("{other:?}").to_lowercase()),
        }
    }
}

/// A style of text: Segoe UI, its size in px, its weight, the height of its line (none: the font's
/// own). The draw part and the record of the page both go by the name.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Style {
    /// 16, 700: the first letter of a name on a key.
    Letter,
    /// 12, 700: the same on a meter.
    DialLetter,
    /// 10.5 in a line of 12, digits of one width.
    Percent,
    /// 10 in a line of 13.
    TaskName,
    /// 13, 700 in a line of 16, digits of one width.
    TaskPercent,
    /// 12, 600 in a line of 16, digits of one width: the time of work of a task without a percent.
    TaskTime,
    /// 13, 600.
    Title,
    /// 15, 500: the title of a meter's or a task's label.
    GaugeTitle,
    /// 11.
    Sub,
    /// 11, in one line whatever its length.
    Row,
    /// 15, 500, digits of one width, in one line.
    RowPercent,
    /// 10.5 in a line of 14.
    Hint,
    /// 11.
    Problem,
}

impl std::fmt::Display for Style {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        write!(f, "{}", format!("{self:?}").to_lowercase())
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Align {
    Left,
    Center,
    Right,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Shape {
    /// A key's rim: 46 px with 14 px corners, a 2.6 px line inside it.
    Rim,
    /// A meter's outline: 34 px with 10 px corners, a 3 px line inside it.
    Square,
    /// A meter's second outline: 39 px with 12.5 px corners, a 1.5 px line inside it.
    Outer,
}

#[derive(Debug, Clone, PartialEq)]
pub enum Draw {
    /// Corners clockwise from the top left; `line` is drawn inside the edge; the shadow is blurred
    /// as in CSS: `(down, blur, colour)`.
    Box { corners: [f32; 4], fill: Rgba, line: Option<(f32, Rgba)>, shadow: Option<(f32, f32, Rgba)> },
    /// In `rect`, in the middle of its height; at most `lines` lines (0: as many as it takes), the
    /// last one cut with dots.
    Text { text: String, style: Style, color: Rgba, align: Align, lines: u32 },
    /// An SVG of the panel's own in one colour.
    Glyph { svg: String, color: Rgba },
    /// A picture: as it is, or with `on` (the colour it lies on, the ink of the theme) in that ink
    /// or on a plate of it, as it reads there.
    Picture { src: String, on: Option<(Rgba, Rgba)> },
    /// From the middle of the top clockwise, `value` percent of the way round.
    Arc { shape: Shape, value: f32, color: Rgba, track: Rgba },
    /// The ops after this one, up to the next `Clip` or a part of another list, are cut by `rect` and
    /// fade to nothing over `before` px at its start and `after` px at its end.
    Clip { before: f32, after: f32, across: bool },
}

#[derive(Debug, Clone, PartialEq)]
pub struct Op {
    pub part: Part,
    pub role: Role,
    pub rect: Rect,
    /// `rect` has it already; corners, lines and letters are times this.
    pub scale: f32,
    pub alpha: f32,
    pub grey: bool,
    pub draw: Draw,
}

/// The size of a text. Every text a label shows is measured through this: `max_w` is the widest
/// line, infinite for a style of one line, and `max_lines` is 0 for as many as it takes.
pub trait Measure {
    fn text(&self, text: &str, style: Style, max_w: f32, max_lines: u32) -> (f32, f32);
}
