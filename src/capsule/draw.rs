//! The list of what is drawn, put on a 32-bit surface with premultiplied alpha through Direct2D and
//! DirectWrite. It reads `Op` and nothing else: what is where, and in what colour, the core decided.

use super::paint::{Align, Draw, Measure, Op, Part, Rect, Rgba, Shape, Style};
use super::pictures::{self, Look};
use std::cell::RefCell;
use std::collections::HashMap;
use std::hash::Hash;
use windows::core::{w, Interface, Result};
use windows::Win32::Foundation::{D2DERR_RECREATE_TARGET, E_FAIL, RECT};
use windows::Win32::Graphics::Direct2D::Common::*;
use windows::Win32::Graphics::Direct2D::*;
use windows::Win32::Graphics::DirectWrite::*;
use windows::Win32::Graphics::Dxgi::Common::DXGI_FORMAT_B8G8R8A8_UNORM;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::UI::Shell::SHCreateMemStream;
use windows_numerics::{Matrix3x2, Vector2};

/// What was made for one frame and used again in the next. What a frame did not ask for is dropped.
struct Cache<K, V>(HashMap<K, (V, bool)>);

impl<K: Hash + Eq, V: Clone> Cache<K, V> {
    fn new() -> Self {
        Cache(HashMap::new())
    }

    fn get(&mut self, key: K, make: impl FnOnce() -> Result<V>) -> Result<V> {
        if let Some(held) = self.0.get_mut(&key) {
            held.1 = true;
            return Ok(held.0.clone());
        }
        let made = make()?;
        self.0.insert(key, (made.clone(), true));
        Ok(made)
    }

    fn sweep(&mut self) {
        self.0.retain(|_, held| std::mem::replace(&mut held.1, false));
    }
}

// ---------- text

/// Segoe UI: how far its letters go above and below the line they stand on, of its size.
const ASCENT: f32 = 2210.0 / 2048.0;
const DESCENT: f32 = 514.0 / 2048.0;
/// No width at all: a line as long as its words.
const ENDLESS: f32 = 100_000.0;

struct Face {
    size: f32,
    weight: i32,
    /// None: the font's own.
    line: Option<f32>,
    /// Digits of one width.
    even: bool,
    /// In one line whatever its length.
    one: bool,
}

/// The page's styles. Segoe UI has no weight 500: the page's browser took the semibold one, as the
/// widths it measured say.
fn face(style: Style) -> Face {
    let f = |size, weight, line, even, one| Face { size, weight, line, even, one };
    match style {
        Style::Letter => f(16.0, 700, None, false, true),
        Style::DialLetter => f(12.0, 700, None, false, true),
        Style::Percent => f(10.5, 400, Some(12.0), true, true),
        Style::TaskName => f(10.0, 400, Some(13.0), false, true),
        Style::TaskPercent => f(13.0, 700, Some(16.0), true, true),
        Style::TaskTime => f(12.0, 600, Some(16.0), true, true),
        Style::Title => f(13.0, 600, None, false, false),
        Style::GaugeTitle => f(15.0, 600, None, false, false),
        Style::Sub => f(11.0, 400, None, false, false),
        Style::Row => f(11.0, 400, None, false, true),
        Style::RowPercent => f(15.0, 600, None, true, true),
        Style::Hint => f(10.5, 400, Some(14.0), false, false),
        Style::Problem => f(11.0, 400, None, false, false),
    }
}

impl Face {
    /// The height of a line and how far down in it the letters stand, with `scale` dots to a px. A
    /// browser has the font's own measures in whole dots.
    fn line_and_base(&self, scale: f32) -> (f32, f32) {
        let (up, down) = ((self.size * ASCENT * scale).round(), (self.size * DESCENT * scale).round());
        let line = self.line.map_or(up + down, |l| l * scale);
        (line / scale, (((line - up - down) / 2.0).floor() + up) / scale)
    }
}

/// A layout as it is asked for: text, style, width in bits, lines, alignment.
type Asked = (String, Style, u32, u32, u8);

/// The text half of the drawing: what a text takes, and its layout.
pub struct Words {
    /// Dots to a logical px: a line's height goes by whole dots.
    scale: f32,
    factory: IDWriteFactory,
    params: IDWriteRenderingParams,
    even: IDWriteTypography,
    formats: RefCell<HashMap<Style, IDWriteTextFormat>>,
    layouts: RefCell<Cache<Asked, IDWriteTextLayout>>,
}

impl Words {
    fn new(scale: f32) -> Result<Words> {
        unsafe {
            let factory: IDWriteFactory = DWriteCreateFactory(DWRITE_FACTORY_TYPE_SHARED)?;
            // Letters as a browser draws them on nothing: grey edges, placed between dots
            let own = factory.CreateRenderingParams()?;
            let params = factory.CreateCustomRenderingParams(own.GetGamma(), own.GetEnhancedContrast(), 0.0, DWRITE_PIXEL_GEOMETRY_FLAT, DWRITE_RENDERING_MODE_NATURAL_SYMMETRIC)?;
            let even = factory.CreateTypography()?;
            even.AddFontFeature(DWRITE_FONT_FEATURE { nameTag: DWRITE_FONT_FEATURE_TAG_TABULAR_FIGURES, parameter: 1 })?;
            Ok(Words { scale, factory, params, even, formats: RefCell::new(HashMap::new()), layouts: RefCell::new(Cache::new()) })
        }
    }

    fn format(&self, style: Style) -> Result<IDWriteTextFormat> {
        if let Some(f) = self.formats.borrow().get(&style) {
            return Ok(f.clone());
        }
        let f = face(style);
        let made = unsafe { self.factory.CreateTextFormat(w!("Segoe UI"), None, DWRITE_FONT_WEIGHT(f.weight), DWRITE_FONT_STYLE_NORMAL, DWRITE_FONT_STRETCH_NORMAL, f.size, w!("en-us"))? };
        self.formats.borrow_mut().insert(style, made.clone());
        Ok(made)
    }

    /// A text laid out in `width`; `lines` is 0 for as many as it takes. A word longer than a line
    /// is broken, and what does not fit ends in dots.
    fn layout(&self, text: &str, style: Style, width: f32, lines: u32, align: Align) -> Result<IDWriteTextLayout> {
        let key = (text.to_string(), style, width.to_bits(), lines, align as u8);
        self.layouts.borrow_mut().get(key, || unsafe {
            let f = face(style);
            let (line, base) = f.line_and_base(self.scale);
            let format = self.format(style)?;
            let utf: Vec<u16> = text.encode_utf16().collect();
            let high = if lines == 0 { ENDLESS } else { lines as f32 * line + 0.5 };
            let layout = self.factory.CreateTextLayout(&utf, &format, width.max(0.0), high)?;
            layout.SetLineSpacing(DWRITE_LINE_SPACING_METHOD_UNIFORM, line, base)?;
            layout.SetWordWrapping(if f.one { DWRITE_WORD_WRAPPING_NO_WRAP } else { DWRITE_WORD_WRAPPING_EMERGENCY_BREAK })?;
            if f.even {
                layout.SetTypography(&self.even, DWRITE_TEXT_RANGE { startPosition: 0, length: utf.len() as u32 })?;
            }
            // A line that does not fit starts at the start, whatever its alignment, as in a browser
            let mut whole = DWRITE_TEXT_METRICS::default();
            layout.GetMetrics(&mut whole)?;
            let over = f.one && whole.widthIncludingTrailingWhitespace > width;
            layout.SetTextAlignment(match align {
                _ if over => DWRITE_TEXT_ALIGNMENT_LEADING,
                Align::Left => DWRITE_TEXT_ALIGNMENT_LEADING,
                Align::Center => DWRITE_TEXT_ALIGNMENT_CENTER,
                Align::Right => DWRITE_TEXT_ALIGNMENT_TRAILING,
            })?;
            let trimming = DWRITE_TRIMMING { granularity: DWRITE_TRIMMING_GRANULARITY_CHARACTER, delimiter: 0, delimiterCount: 0 };
            layout.SetTrimming(&trimming, &self.factory.CreateEllipsisTrimmingSign(&format)?)?;
            Ok(layout)
        })
    }

    fn metrics(&self, text: &str, style: Style, width: f32) -> Result<DWRITE_TEXT_METRICS> {
        let layout = self.layout(text, style, width, 0, Align::Left)?;
        let mut m = DWRITE_TEXT_METRICS::default();
        unsafe { layout.GetMetrics(&mut m)? };
        Ok(m)
    }

    fn size(&self, text: &str, style: Style, max_w: f32, max_lines: u32) -> Result<(f32, f32)> {
        let line = face(style).line_and_base(self.scale).0;
        let whole = self.metrics(text, style, ENDLESS)?;
        let natural = whole.widthIncludingTrailingWhitespace;
        // As wide as its words, and never wider than it may be
        let (w, count) = if natural <= max_w { (natural, whole.lineCount) } else { (max_w, self.metrics(text, style, max_w)?.lineCount) };
        let count = if max_lines == 0 { count } else { count.min(max_lines) };
        Ok((w, count as f32 * line))
    }
}

impl Measure for Words {
    fn text(&self, text: &str, style: Style, max_w: f32, max_lines: u32) -> (f32, f32) {
        // Segoe UI is of Windows itself: without it there is nothing to draw with
        self.size(text, style, max_w, max_lines).expect("DirectWrite measures a text")
    }
}

// ---------- the surface

/// 32 bits a dot (blue, green, red, alpha, premultiplied), top row first, in a DC of its own.
struct Surface {
    dc: HDC,
    bitmap: HBITMAP,
    old: HGDIOBJ,
    bits: *mut u8,
    w: u32,
    h: u32,
}

impl Surface {
    fn new(w: u32, h: u32) -> Result<Surface> {
        unsafe {
            let info = BITMAPINFO { bmiHeader: BITMAPINFOHEADER { biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32, biWidth: w as i32, biHeight: -(h as i32), biPlanes: 1, biBitCount: 32, ..Default::default() }, ..Default::default() };
            let dc = CreateCompatibleDC(None);
            let mut bits = std::ptr::null_mut();
            let bitmap = match CreateDIBSection(None, &info, DIB_RGB_COLORS, &mut bits, None, 0) {
                Ok(b) => b,
                Err(e) => {
                    let _ = DeleteDC(dc);
                    return Err(e);
                }
            };
            let old = SelectObject(dc, bitmap.into());
            Ok(Surface { dc, bitmap, old, bits: bits.cast(), w, h })
        }
    }

    fn pixels(&self) -> &[u8] {
        unsafe { std::slice::from_raw_parts(self.bits, (self.w * self.h * 4) as usize) }
    }

    fn bounds(&self) -> RECT {
        RECT { left: 0, top: 0, right: self.w as i32, bottom: self.h as i32 }
    }
}

impl Drop for Surface {
    fn drop(&mut self) {
        unsafe {
            SelectObject(self.dc, self.old);
            let _ = DeleteObject(self.bitmap.into());
            let _ = DeleteDC(self.dc);
        }
    }
}

// ---------- geometry

fn pt(x: f32, y: f32) -> Vector2 {
    Vector2 { X: x, Y: y }
}

fn rect_f(x: f32, y: f32, w: f32, h: f32) -> D2D_RECT_F {
    D2D_RECT_F { left: x, top: y, right: x + w, bottom: y + h }
}

/// `m` and then `n`.
fn then(m: Matrix3x2, n: Matrix3x2) -> Matrix3x2 {
    Matrix3x2 {
        M11: m.M11 * n.M11 + m.M12 * n.M21,
        M12: m.M11 * n.M12 + m.M12 * n.M22,
        M21: m.M21 * n.M11 + m.M22 * n.M21,
        M22: m.M21 * n.M12 + m.M22 * n.M22,
        M31: m.M31 * n.M11 + m.M32 * n.M21 + n.M31,
        M32: m.M31 * n.M12 + m.M32 * n.M22 + n.M32,
    }
}

/// Everything `by` times as large, then moved to `at`.
fn placed(by: f32, at: (f32, f32)) -> Matrix3x2 {
    Matrix3x2 { M11: by, M12: 0.0, M21: 0.0, M22: by, M31: at.0, M32: at.1 }
}

/// An icon's corner on a whole dot of the screen, as a browser puts it: its thin lines stay sharp.
/// A scaled one is on the move and stays where it is.
fn on_dots(op: &Op, scale: f32) -> (f32, f32) {
    let [x, y, ..] = op.rect;
    if (op.scale - 1.0).abs() >= 0.004 {
        return (x, y);
    }
    ((x * scale).round() / scale, (y * scale).round() / scale)
}

/// A figure of a rounded rectangle, corners clockwise from the top left.
unsafe fn rounded(sink: &ID2D1GeometrySink, [x, y, w, h]: Rect, c: [f32; 4]) {
    let arc = |to: Vector2, r: f32| {
        if r > 0.0 {
            sink.AddArc(&D2D1_ARC_SEGMENT { point: to, size: D2D_SIZE_F { width: r, height: r }, rotationAngle: 0.0, sweepDirection: D2D1_SWEEP_DIRECTION_CLOCKWISE, arcSize: D2D1_ARC_SIZE_SMALL });
        }
    };
    sink.BeginFigure(pt(x + c[0], y), D2D1_FIGURE_BEGIN_FILLED);
    sink.AddLine(pt(x + w - c[1], y));
    arc(pt(x + w, y + c[1]), c[1]);
    sink.AddLine(pt(x + w, y + h - c[2]));
    arc(pt(x + w - c[2], y + h), c[2]);
    sink.AddLine(pt(x + c[3], y + h));
    arc(pt(x, y + h - c[3]), c[3]);
    sink.AddLine(pt(x, y + c[0]));
    arc(pt(x + c[0], y), c[0]);
    sink.EndFigure(D2D1_FIGURE_END_CLOSED);
}

/// A rounded rectangle, or with `inside` the ring between it and itself that far in.
fn outline(factory: &ID2D1Factory, r: Rect, c: [f32; 4], inside: Option<f32>) -> Result<ID2D1PathGeometry> {
    unsafe {
        let path = factory.CreatePathGeometry()?;
        let sink = path.Open()?;
        let simple: &ID2D1GeometrySink = &sink;
        rounded(simple, r, c);
        if let Some(line) = inside {
            let [x, y, w, h] = r;
            if w > 2.0 * line && h > 2.0 * line {
                rounded(simple, [x + line, y + line, w - 2.0 * line, h - 2.0 * line], c.map(|v| (v - line).max(0.0)));
            }
        }
        sink.Close()?;
        Ok(path)
    }
}

/// The line a key's rim or a meter's outline runs along: its box, how far in it runs, the radius of
/// its corners and its width.
fn ring(shape: Shape) -> (f32, f32, f32, f32) {
    match shape {
        Shape::Rim => (46.0, 1.3, 12.7, 2.6),
        Shape::Square => (34.0, 1.5, 8.5, 3.0),
        Shape::Outer => (39.0, 0.75, 11.75, 1.5),
    }
}

/// From the middle of the top clockwise, and its length.
fn ring_path(factory: &ID2D1Factory, shape: Shape) -> Result<(ID2D1PathGeometry, f32)> {
    let (side, off, r, _) = ring(shape);
    let (a, b) = (off, side - off);
    unsafe {
        let path = factory.CreatePathGeometry()?;
        let sink = path.Open()?;
        let arc = |x: f32, y: f32| sink.AddArc(&D2D1_ARC_SEGMENT { point: pt(x, y), size: D2D_SIZE_F { width: r, height: r }, rotationAngle: 0.0, sweepDirection: D2D1_SWEEP_DIRECTION_CLOCKWISE, arcSize: D2D1_ARC_SIZE_SMALL });
        sink.BeginFigure(pt(side / 2.0, a), D2D1_FIGURE_BEGIN_HOLLOW);
        sink.AddLine(pt(b - r, a));
        arc(b, a + r);
        sink.AddLine(pt(b, b - r));
        arc(b - r, b);
        sink.AddLine(pt(a + r, b));
        arc(a, b - r);
        sink.AddLine(pt(a, a + r));
        arc(a + r, a);
        sink.EndFigure(D2D1_FIGURE_END_CLOSED);
        sink.Close()?;
        Ok((path, 4.0 * (b - a - 2.0 * r) + std::f32::consts::TAU * r))
    }
}

// ---------- shadows

/// The share of a bell curve of width 1 below `x`.
fn below(x: f32) -> f32 {
    let t = (x * std::f32::consts::FRAC_1_SQRT_2).abs();
    let d = 1.0 + t * (0.278393 + t * (0.230389 + t * (0.000972 + t * 0.078108)));
    let erf = 1.0 - 1.0 / (d * d * d * d);
    0.5 + 0.5 * erf.copysign(x)
}

/// Where a rounded rectangle of `w` by `h` starts and ends across at `y` of it.
fn across(y: f32, w: f32, h: f32, c: [f32; 4]) -> (f32, f32) {
    let inset = |r: f32, from: f32| if from < r { r - (r * r - (r - from) * (r - from)).max(0.0).sqrt() } else { 0.0 };
    let left = inset(c[0], y).max(inset(c[3], h - y));
    let right = inset(c[1], y).max(inset(c[2], h - y));
    (left, w - right)
}

/// How much of the dot at `(x, y)` a rounded rectangle covers.
fn covers(x: f32, y: f32, w: f32, h: f32, c: [f32; 4]) -> f32 {
    let r = match (x < w / 2.0, y < h / 2.0) {
        (true, true) => c[0],
        (false, true) => c[1],
        (false, false) => c[2],
        (true, false) => c[3],
    };
    let (dx, dy) = ((x - w / 2.0).abs() - (w / 2.0 - r), (y - h / 2.0).abs() - (h / 2.0 - r));
    let apart = dx.max(0.0).hypot(dy.max(0.0)) + dx.max(dy).min(0.0) - r;
    (0.5 - apart).clamp(0.0, 1.0)
}

/// The dots of the shadow of a rounded rectangle, as a browser casts it: the shape `down` lower,
/// blurred by a bell curve of width `sigma`, and nothing of it under the rectangle itself. All in
/// dots; `at` is where the rectangle's corner is in the picture of `size`.
fn shadow_dots(size: (u32, u32), at: (f32, f32), w: f32, h: f32, c: [f32; 4], down: f32, sigma: f32, color: Rgba) -> Vec<u8> {
    const SLICES: usize = 12;
    let mut out = vec![0u8; (size.0 * size.1 * 4) as usize];
    let reach = 3.0 * sigma;
    // Well inside the rectangle nothing shows
    let deep = c.iter().fold(1.0f32, |m, &r| m.max(r));
    for row in 0..size.1 {
        let y = row as f32 + 0.5 - at.1;
        let in_rows = y > deep && y < h - deep;
        let (from, to) = ((y - down - reach).max(0.0), (y - down + reach).min(h));
        if to <= from {
            continue;
        }
        let step = (to - from) / SLICES as f32;
        let slices: [(f32, f32, f32); SLICES] = std::array::from_fn(|i| {
            let a = from + i as f32 * step;
            let weight = below((a + step - (y - down)) / sigma) - below((a - (y - down)) / sigma);
            let (l, r) = across(a + step / 2.0, w, h, c);
            (weight, l, r)
        });
        for col in 0..size.0 {
            let x = col as f32 + 0.5 - at.0;
            if in_rows && x > 1.0 && x < w - 1.0 {
                continue;
            }
            let out_of = 1.0 - covers(x, y, w, h, c);
            if out_of <= 0.0 {
                continue;
            }
            let cast: f32 = slices.iter().map(|&(weight, l, r)| weight * (below((r - x) / sigma) - below((l - x) / sigma))).sum();
            let a = (cast * out_of * color[3]).clamp(0.0, 1.0);
            let dot = ((row * size.0 + col) * 4) as usize;
            for (i, ch) in [color[2], color[1], color[0]].into_iter().enumerate() {
                out[dot + i] = (ch * a).round() as u8;
            }
            out[dot + 3] = (a * 255.0).round() as u8;
        }
    }
    out
}

// ---------- colours

/// A colour, or its grey as CSS makes it.
fn toned(c: Rgba, grey: bool) -> D2D1_COLOR_F {
    let [r, g, b] = if grey { [0.2126 * c[0] + 0.7152 * c[1] + 0.0722 * c[2]; 3] } else { [c[0], c[1], c[2]] };
    D2D1_COLOR_F { r: r / 255.0, g: g / 255.0, b: b / 255.0, a: c[3] }
}

// ---------- pictures

/// Makes a picture of any size fill the 24 by 24 it is drawn in: what its own width and height say
/// is its view box, if it names none, and no longer its size.
fn whole(svg: &ID2D1SvgDocument) -> Result<()> {
    unsafe {
        let root = svg.GetRoot()?;
        let side = |name| -> Option<f32> {
            let mut length = D2D1_SVG_LENGTH::default();
            let bytes = std::mem::size_of_val(&length) as u32;
            root.GetAttributeValue2(name, D2D1_SVG_ATTRIBUTE_POD_TYPE_LENGTH, std::ptr::from_mut(&mut length).cast(), bytes).ok()?;
            (length.units == D2D1_SVG_LENGTH_UNITS_NUMBER && length.value > 0.0).then_some(length.value)
        };
        if !root.IsAttributeSpecified(w!("viewBox"), None).as_bool() {
            if let (Some(width), Some(height)) = (side(w!("width")), side(w!("height"))) {
                let view = D2D1_SVG_VIEWBOX { x: 0.0, y: 0.0, width, height };
                root.SetAttributeValue2(w!("viewBox"), D2D1_SVG_ATTRIBUTE_POD_TYPE_VIEWBOX, std::ptr::from_ref(&view).cast(), std::mem::size_of_val(&view) as u32)?;
            }
        }
        for name in [w!("width"), w!("height")] {
            if root.IsAttributeSpecified(name, None).as_bool() {
                root.RemoveAttribute(name)?;
            }
        }
        Ok(())
    }
}

// ---------- what holds the target

/// What lives as long as the target, and is made again with it.
struct Device {
    target: ID2D1DCRenderTarget,
    context: ID2D1DeviceContext5,
    brush: ID2D1SolidColorBrush,
    /// An SVG by its text and the colour it is drawn in.
    svgs: Cache<(String, [u8; 3]), ID2D1SvgDocument>,
    pictures: Cache<PictureKey, (Look, ID2D1Bitmap)>,
    shadows: Cache<[u32; 12], ID2D1Bitmap>,
}

/// Source, the colour behind and the ink if it must read on it, grey, and the dots of its longer
/// side for a vector one.
type PictureKey = (String, Option<([u8; 3], [u8; 3])>, bool, u32);

fn bytes(c: Rgba) -> [u8; 3] {
    [c[0], c[1], c[2]].map(|v| v.round().clamp(0.0, 255.0) as u8)
}

impl Device {
    fn new(factory: &ID2D1Factory) -> Result<Device> {
        unsafe {
            let target = factory.CreateDCRenderTarget(&D2D1_RENDER_TARGET_PROPERTIES {
                // The processor draws: no video memory and no threads of a driver for a capsule
                r#type: D2D1_RENDER_TARGET_TYPE_SOFTWARE,
                pixelFormat: D2D1_PIXEL_FORMAT { format: DXGI_FORMAT_B8G8R8A8_UNORM, alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED },
                dpiX: 96.0,
                dpiY: 96.0,
                ..Default::default()
            })?;
            let context: ID2D1DeviceContext5 = target.cast()?;
            let brush = target.CreateSolidColorBrush(&D2D1_COLOR_F::default(), None)?;
            Ok(Device { target, context, brush, svgs: Cache::new(), pictures: Cache::new(), shadows: Cache::new() })
        }
    }

    fn svg(&mut self, text: &str, ink: [u8; 3]) -> Result<ID2D1SvgDocument> {
        let context = &self.context;
        self.svgs.get((text.to_string(), ink), || unsafe {
            let [r, g, b] = ink;
            let text = text.replace("currentColor", &format!("#{r:02x}{g:02x}{b:02x}"));
            let stream = SHCreateMemStream(Some(text.as_bytes())).ok_or_else(|| windows::core::Error::from_hresult(E_FAIL))?;
            context.CreateSvgDocument(&stream, D2D_SIZE_F { width: 24.0, height: 24.0 })
        })
    }

    fn bitmap(&self, w: u32, h: u32, dots: &[u8]) -> Result<ID2D1Bitmap> {
        let props = D2D1_BITMAP_PROPERTIES { pixelFormat: D2D1_PIXEL_FORMAT { format: DXGI_FORMAT_B8G8R8A8_UNORM, alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED }, dpiX: 96.0, dpiY: 96.0 };
        unsafe { self.target.CreateBitmap(D2D_SIZE_U { width: w, height: h }, Some(dots.as_ptr().cast()), w * 4, &props) }
    }

    /// Draws on a surface of its own, outside of any frame, and gives its dots.
    fn aside(&self, w: u32, h: u32, draw: impl FnOnce(&ID2D1DeviceContext5) -> Result<()>) -> Result<Vec<u8>> {
        let surface = Surface::new(w, h)?;
        unsafe {
            self.target.BindDC(surface.dc, &surface.bounds())?;
            self.context.BeginDraw();
            self.context.Clear(None);
            let done = draw(&self.context);
            self.context.SetTransform(&Matrix3x2::identity());
            self.context.EndDraw(None, None)?;
            done?;
            let _ = GdiFlush();
        }
        Ok(surface.pixels().to_vec())
    }

    /// The dots of a picture, `side` dots at most across, and their width and height.
    fn source(&mut self, src: &str, side: u32) -> Result<(u32, u32, Vec<u8>)> {
        if let Some(dots) = pictures::png_dots(src) {
            return Ok(dots);
        }
        let Some(text) = pictures::svg_text(src) else { return Err(windows::core::Error::from_hresult(E_FAIL)) };
        // A picture by itself has no ink of the page: black, as in a browser
        let svg = self.svg(&text, [0, 0, 0])?;
        whole(&svg)?;
        let dots = self.aside(side, side, |context| unsafe {
            context.SetTransform(&placed(side as f32 / 24.0, (0.0, 0.0)));
            context.DrawSvgDocument(&svg);
            Ok(())
        })?;
        Ok((side, side, dots))
    }

    /// How a picture reads on `back`, looked at as the page did: on 24 by 24 dots, the colours not
    /// multiplied.
    fn reads(&self, w: u32, h: u32, dots: &[u8], back: [u8; 3]) -> Result<Look> {
        let whole = self.bitmap(w, h, dots)?;
        let mut small = self.aside(24, 24, |context| unsafe {
            context.DrawBitmap(&whole, Some(&rect_f(0.0, 0.0, 24.0, 24.0)), 1.0, D2D1_INTERPOLATION_MODE_LINEAR, None, None);
            Ok(())
        })?;
        for d in small.chunks_exact_mut(4) {
            let a = u32::from(d[3]);
            let plain = |v: u8| (u32::from(v) * 255).checked_div(a).unwrap_or(0).min(255) as u8;
            let (b, g, r) = (plain(d[0]), plain(d[1]), plain(d[2]));
            d[..3].copy_from_slice(&[r, g, b]);
        }
        Ok(pictures::look(&small, back))
    }

    /// A picture ready to be drawn: how it reads on its key, and its dots dressed for that.
    fn picture(&mut self, key: PictureKey) -> Result<(Look, ID2D1Bitmap)> {
        if let Some(held) = self.pictures.0.get_mut(&key) {
            held.1 = true;
            return Ok(held.0.clone());
        }
        let (src, on, grey, side) = &key;
        let (w, h, mut dots) = self.source(src, *side)?;
        let look = match on {
            Some((back, _)) => self.reads(w, h, &dots, *back)?,
            None => Look::AsIs,
        };
        for d in dots.chunks_exact_mut(4) {
            let a = u32::from(d[3]);
            if let (Look::Ink, Some((_, ink))) = (look, on) {
                for (to, from) in d[..3].iter_mut().zip([ink[2], ink[1], ink[0]]) {
                    *to = (u32::from(from) * a / 255) as u8;
                }
            }
            if *grey {
                let l = (0.0722 * f32::from(d[0]) + 0.7152 * f32::from(d[1]) + 0.2126 * f32::from(d[2])).round() as u8;
                d[..3].fill(l);
            }
        }
        let made = (look, self.bitmap(w, h, &dots)?);
        self.pictures.0.insert(key, (made.clone(), true));
        Ok(made)
    }
}

// ---------- the painter

pub struct Painter {
    factory: ID2D1Factory,
    words: Words,
    rings: HashMap<u8, (ID2D1PathGeometry, f32)>,
    surface: Option<Surface>,
    device: Option<Device>,
}

/// What is made before a frame begins, one for an op that needs it.
enum Ready {
    Nothing,
    Svg(ID2D1SvgDocument),
    Picture(Look, ID2D1Bitmap),
    /// A shadow's picture and where its corner goes, in dots.
    Shadow(ID2D1Bitmap, D2D_RECT_F),
}

/// The side of a picture in dots.
fn side_of(op: &Op, scale: f32) -> u32 {
    (op.rect[2].max(op.rect[3]) * scale).round().max(1.0) as u32
}

impl Painter {
    /// For a screen with `scale` dots to a logical px.
    pub fn new(scale: f32) -> std::result::Result<Painter, String> {
        let made = || -> Result<Painter> {
            let factory: ID2D1Factory = unsafe { D2D1CreateFactory(D2D1_FACTORY_TYPE_SINGLE_THREADED, None)? };
            Ok(Painter { factory, words: Words::new(scale)?, rings: HashMap::new(), surface: None, device: None })
        };
        made().map_err(|e| e.to_string())
    }

    /// The screen's scale changed: texts are measured and drawn by it from here on.
    pub fn set_scale(&mut self, scale: f32) {
        if self.words.scale != scale {
            self.words.scale = scale;
            self.words.layouts.borrow_mut().0.clear();
        }
    }

    /// Lets go of the surface, the target and all that lived with them, for a window that is hidden
    /// or that Windows took the drawing from. The next frame makes them again.
    pub fn release(&mut self) {
        self.surface = None;
        self.device = None;
        self.words.layouts.borrow_mut().0.clear();
    }

    /// What measures the texts of the list this one draws.
    pub fn words(&self) -> &Words {
        &self.words
    }

    /// The DC holding the last frame, for the window to show.
    pub fn dc(&self) -> Option<HDC> {
        self.surface.as_ref().map(|s| s.dc)
    }

    /// The dots of the last frame: blue, green, red, alpha, premultiplied, top row first.
    #[allow(dead_code)] // the stand saves its pictures from them
    pub fn pixels(&self) -> &[u8] {
        self.surface.as_ref().map_or(&[], |s| s.pixels())
    }

    /// A frame of `size` dots.
    pub fn draw(&mut self, ops: &[Op], size: (u32, u32)) -> std::result::Result<(), String> {
        let scale = self.words.scale;
        let done = match self.frame(ops, size, scale) {
            // The target was lost: it and all that lived with it is made again
            Err(e) if e.code() == D2DERR_RECREATE_TARGET => {
                self.device = None;
                self.frame(ops, size, scale)
            }
            done => done,
        };
        if let Some(d) = &mut self.device {
            d.svgs.sweep();
            d.pictures.sweep();
            d.shadows.sweep();
        }
        self.words.layouts.borrow_mut().sweep();
        done.map_err(|e| e.to_string())
    }

    fn frame(&mut self, ops: &[Op], size: (u32, u32), scale: f32) -> Result<()> {
        if self.surface.as_ref().is_none_or(|s| (s.w, s.h) != size) {
            self.surface = None;
            self.surface = Some(Surface::new(size.0, size.1)?);
        }
        if self.device.is_none() {
            self.device = Some(Device::new(&self.factory)?);
        }
        for shape in [Shape::Rim, Shape::Square, Shape::Outer] {
            if !self.rings.contains_key(&(shape as u8)) {
                self.rings.insert(shape as u8, ring_path(&self.factory, shape)?);
            }
        }
        let (Some(surface), Some(device)) = (&self.surface, &mut self.device) else { return Ok(()) };
        // What draws on a surface of its own comes first: a frame cannot be begun inside another
        let mut ready = Vec::with_capacity(ops.len());
        for op in ops {
            ready.push(match &op.draw {
                Draw::Glyph { svg, color } => {
                    let ink = toned(*color, op.grey);
                    Ready::Svg(device.svg(svg, bytes([ink.r, ink.g, ink.b, 1.0].map(|v| v * 255.0)))?)
                }
                // A picture that cannot be read is not drawn, as a broken one is not by a browser
                Draw::Picture { src, on } => {
                    let on = on.map(|(back, ink)| (bytes(back), bytes(ink)));
                    let key = (src.clone(), on, op.grey, side_of(op, scale));
                    device.picture(key).map_or(Ready::Nothing, |(look, bitmap)| Ready::Picture(look, bitmap))
                }
                Draw::Box { corners, shadow: Some((down, blur, color)), .. } => shadow(device, op, *corners, *down, *blur, *color, scale)?,
                _ => Ready::Nothing,
            });
        }
        unsafe {
            device.target.BindDC(surface.dc, &surface.bounds())?;
            let context = device.context.clone();
            context.BeginDraw();
            context.Clear(None);
            context.SetAntialiasMode(D2D1_ANTIALIAS_MODE_PER_PRIMITIVE);
            context.SetTextAntialiasMode(D2D1_TEXT_ANTIALIAS_MODE_GRAYSCALE);
            context.SetTextRenderingParams(&self.words.params);
            let base = placed(scale, (0.0, 0.0));
            // The list whose ops are being cut, while they last
            let mut clipped: Option<Part> = None;
            let mut done = Ok(());
            for (op, ready) in ops.iter().zip(&ready) {
                let of_list = match (clipped, op.part) {
                    (Some(Part::List), Part::Key(_)) | (Some(Part::Meters), Part::Meter(_)) => true,
                    _ => false,
                };
                if clipped.is_some() && (!of_list || matches!(op.draw, Draw::Clip { .. })) {
                    context.PopLayer();
                    clipped = None;
                }
                context.SetTransform(&base);
                if let Draw::Clip { before, after, across } = op.draw {
                    done = clip(&context, op.rect, before * op.scale, after * op.scale, across);
                    if done.is_err() {
                        break;
                    }
                    clipped = Some(op.part);
                    continue;
                }
                if op.alpha <= 0.0 {
                    continue;
                }
                let faint = op.alpha < 1.0;
                if faint {
                    push(&context, around(op.rect, BEYOND), op.alpha, None);
                }
                done = one(&self.factory, &self.words, &self.rings, device, op, ready, base);
                if faint {
                    context.PopLayer();
                }
                if done.is_err() {
                    break;
                }
            }
            if clipped.is_some() {
                context.PopLayer();
            }
            context.SetTransform(&Matrix3x2::identity());
            context.EndDraw(None, None)?;
            done?;
            let _ = GdiFlush();
        }
        Ok(())
    }
}

/// How far an op draws past its rect, in px: a shadow, a plate.
const BEYOND: f32 = 64.0;

/// A layer's bounds are what Direct2D makes a surface for: unbounded, each one was the whole
/// window's, 5 MB of the process.
fn around([x, y, w, h]: Rect, by: f32) -> D2D_RECT_F {
    rect_f(x - by, y - by, w + 2.0 * by, h + 2.0 * by)
}

unsafe fn push(context: &ID2D1DeviceContext5, bounds: D2D_RECT_F, opacity: f32, mask: Option<ID2D1Brush>) {
    let layer = D2D1_LAYER_PARAMETERS1 {
        contentBounds: bounds,
        geometricMask: std::mem::ManuallyDrop::new(None),
        maskAntialiasMode: D2D1_ANTIALIAS_MODE_PER_PRIMITIVE,
        maskTransform: Matrix3x2::identity(),
        opacity,
        opacityBrush: std::mem::ManuallyDrop::new(mask),
        layerOptions: D2D1_LAYER_OPTIONS1_NONE,
    };
    context.PushLayer(&layer, None);
    // The layer holds the brush on its own from here
    drop(std::mem::ManuallyDrop::into_inner(layer.opacityBrush));
}

/// Cut by `r`, fading to nothing over `before` px at its start and `after` px at its end.
unsafe fn clip(context: &ID2D1DeviceContext5, r: Rect, before: f32, after: f32, across: bool) -> Result<()> {
    let [x, y, w, h] = r;
    let length = if across { w } else { h };
    let mask = if (before > 0.0 || after > 0.0) && length > 0.0 {
        let solid = D2D1_COLOR_F { r: 0.0, g: 0.0, b: 0.0, a: 1.0 };
        let gone = D2D1_COLOR_F { a: 0.0, ..solid };
        let (a, b) = ((before / length).min(1.0), (1.0 - after / length).max(0.0));
        let stop = |position, color| D2D1_GRADIENT_STOP { position, color };
        let stops = [
            stop(0.0, if before > 0.0 { gone } else { solid }),
            stop(a, solid),
            stop(b, solid),
            stop(1.0, if after > 0.0 { gone } else { solid }),
        ];
        let target: &ID2D1RenderTarget = context;
        let stops = target.CreateGradientStopCollection(&stops, D2D1_GAMMA_2_2, D2D1_EXTEND_MODE_CLAMP)?;
        let ends = D2D1_LINEAR_GRADIENT_BRUSH_PROPERTIES { startPoint: pt(x, y), endPoint: if across { pt(x + w, y) } else { pt(x, y + h) } };
        Some(target.CreateLinearGradientBrush(&ends, None, &stops)?.cast::<ID2D1Brush>()?)
    } else {
        None
    };
    push(context, rect_f(x, y, w, h), 1.0, mask);
    Ok(())
}

fn shadow(device: &mut Device, op: &Op, corners: [f32; 4], down: f32, blur: f32, color: Rgba, scale: f32) -> Result<Ready> {
    let by = scale * op.scale;
    let [x, y, w, h] = op.rect.map(|v| v * scale);
    let c = corners.map(|r| r * by);
    let (down, sigma) = (down * by, (blur * by / 2.0).max(0.01));
    let reach = (3.0 * sigma).ceil();
    let (left, top) = ((x - reach).floor(), (y - reach).floor());
    let size = (((x + w + reach).ceil() - left) as u32, ((y + h + down + reach).ceil() - top) as u32);
    let at = (x - left, y - top);
    let key = [at.0, at.1, w, h, c[0], c[1], c[2], c[3], down, sigma, color[3], color[0] * 65536.0 + color[1] * 256.0 + color[2]].map(f32::to_bits);
    let bitmap = match device.shadows.0.get_mut(&key) {
        Some(held) => {
            held.1 = true;
            held.0.clone()
        }
        None => {
            let made = device.bitmap(size.0, size.1, &shadow_dots(size, at, w, h, c, down, sigma, color))?;
            device.shadows.0.insert(key, (made.clone(), true));
            made
        }
    };
    Ok(Ready::Shadow(bitmap, rect_f(left, top, size.0 as f32, size.1 as f32)))
}

/// One op that is not a clip. The target is already scaled to logical px.
unsafe fn one(factory: &ID2D1Factory, words: &Words, rings: &HashMap<u8, (ID2D1PathGeometry, f32)>, device: &Device, op: &Op, ready: &Ready, base: Matrix3x2) -> Result<()> {
    let context = &device.context;
    let brush = &device.brush;
    let rect = op.rect;
    let [x, y, w, h] = rect;
    let paint = |c: Rgba| brush.SetColor(&toned(c, op.grey));
    match &op.draw {
        Draw::Box { corners, fill, line, .. } => {
            if let Ready::Shadow(bitmap, to) = ready {
                // Its dots are the surface's own: nothing between them is made up
                context.SetTransform(&Matrix3x2::identity());
                context.DrawBitmap(bitmap, Some(to), 1.0, D2D1_INTERPOLATION_MODE_NEAREST_NEIGHBOR, None, None);
                context.SetTransform(&base);
            }
            let c = corners.map(|r| r * op.scale);
            if fill[3] > 0.0 {
                paint(*fill);
                if c == [0.0; 4] {
                    context.FillRectangle(&rect_f(x, y, w, h), brush);
                } else if c == [c[0]; 4] {
                    context.FillRoundedRectangle(&D2D1_ROUNDED_RECT { rect: rect_f(x, y, w, h), radiusX: c[0], radiusY: c[0] }, brush);
                } else {
                    context.FillGeometry(&outline(factory, rect, c, None)?, brush, None);
                }
            }
            if let Some((width, color)) = line {
                paint(*color);
                context.FillGeometry(&outline(factory, rect, c, Some(width * op.scale))?, brush, None);
            }
        }
        Draw::Text { text, style, color, align, lines } => {
            let by = op.scale;
            let (w, h) = (w / by, h / by);
            let layout = words.layout(text, *style, w, *lines, *align)?;
            let mut m = DWRITE_TEXT_METRICS::default();
            layout.GetMetrics(&mut m)?;
            let line = face(*style).line_and_base(words.scale).0;
            let count = if *lines == 0 { m.lineCount } else { m.lineCount.min(*lines) };
            context.SetTransform(&then(placed(by, (x, y)), base));
            paint(*color);
            let mut down = (h - count as f32 * line) / 2.0;
            // Letters stand on whole dots up and down, and between them across, as in a browser
            if (by - 1.0).abs() < 0.004 {
                let dots = base.M11;
                down = ((y + down) * dots).round() / dots - y;
            }
            let origin = pt(0.0, down);
            let target: &ID2D1RenderTarget = context;
            target.DrawTextLayout(origin, &layout, brush, D2D1_DRAW_TEXT_OPTIONS_NO_SNAP | D2D1_DRAW_TEXT_OPTIONS_ENABLE_COLOR_FONT);
        }
        Draw::Glyph { color, .. } => {
            if let Ready::Svg(svg) = ready {
                context.SetTransform(&then(placed(w / 24.0, on_dots(op, base.M11)), base));
                let faint = color[3] < 1.0;
                if faint {
                    // In the icon's own 24 by 24
                    push(context, around([0.0, 0.0, 24.0, 24.0], 4.0), color[3], None);
                }
                context.DrawSvgDocument(svg);
                if faint {
                    context.PopLayer();
                }
            }
        }
        Draw::Picture { on, .. } => {
            if let Ready::Picture(look, bitmap) = ready {
                if let (Look::Plate, Some((_, ink))) = (*look, on) {
                    // The picture keeps its size; the plate goes round it
                    let pad = w / 6.0;
                    let plate = [x - pad, y - pad, w + 2.0 * pad, h + 2.0 * pad];
                    paint(*ink);
                    context.FillGeometry(&outline(factory, plate, [w * 9.0 / 24.0; 4], None)?, brush, None);
                }
                // Whole, in the middle of its place
                let size = bitmap.GetSize();
                let by = (w / size.width).min(h / size.height);
                let (pw, ph) = (size.width * by, size.height * by);
                let to = rect_f(x + (w - pw) / 2.0, y + (h - ph) / 2.0, pw, ph);
                context.DrawBitmap(bitmap, Some(&to), 1.0, D2D1_INTERPOLATION_MODE_HIGH_QUALITY_CUBIC, None, None);
            }
        }
        Draw::Arc { shape, value, color, track } => {
            let (side, _, _, width) = ring(*shape);
            let Some((path, length)) = rings.get(&(*shape as u8)) else { return Ok(()) };
            context.SetTransform(&then(placed(w / side, (x, y)), base));
            paint(*track);
            context.DrawGeometry(path, brush, width, None);
            let share = value.clamp(0.0, 100.0) / 100.0;
            if share > 0.0 {
                paint(*color);
                if share >= 1.0 {
                    context.DrawGeometry(path, brush, width, None);
                } else {
                    // One dash as long as the share, and a gap that hides the rest
                    let dashes = [share * length / width, 2.0 * length / width];
                    let style = factory.CreateStrokeStyle(&D2D1_STROKE_STYLE_PROPERTIES { dashStyle: D2D1_DASH_STYLE_CUSTOM, miterLimit: 10.0, ..Default::default() }, Some(&dashes))?;
                    context.DrawGeometry(path, brush, width, &style);
                }
            }
        }
        Draw::Clip { .. } => {}
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::capsule::paint::Role;
    use base64::Engine;

    /// The alpha of three dots of a 24 by 24 drawing of an SVG: near the first corner, in the middle,
    /// near the last corner.
    fn drawn(svg: &str) -> [u8; 3] {
        let src = format!("data:image/svg+xml;base64,{}", base64::engine::general_purpose::STANDARD.encode(svg));
        let op = Op { part: Part::Key(0), role: Role::Icon, rect: [0.0, 0.0, 24.0, 24.0], scale: 1.0, alpha: 1.0, grey: false, draw: Draw::Picture { src, on: None } };
        let mut painter = Painter::new(1.0).unwrap();
        painter.draw(&[op], (24, 24)).unwrap();
        [2, 12, 21].map(|at| painter.pixels()[(at * 24 + at) * 4 + 3])
    }

    #[test]
    fn an_svg_of_any_size_fills_its_place() {
        let shape = r##"<rect width="512" height="512" fill="#f00"/>"##;
        for size in [r#"viewBox="0 0 512 512""#, r#"width="512" height="512""#, r#"width="512px" height="512px" viewBox="0 0 512 512""#] {
            assert_eq!(drawn(&format!(r#"<svg xmlns="http://www.w3.org/2000/svg" {size}>{shape}</svg>"#)), [255; 3], "{size}");
        }
        // Only the first half of the picture's own side is filled
        let half = r##"<svg xmlns="http://www.w3.org/2000/svg" width="512" height="512"><rect width="256" height="256" fill="#f00"/></svg>"##;
        assert_eq!(drawn(half)[0], 255);
        assert_eq!(drawn(half)[2], 0);
    }

    #[test]
    fn an_svg_of_css_and_text_is_still_drawn() {
        let svg = r##"<?xml version="1.0"?><svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24"><style>.a{fill:#f00}</style><defs><filter id="f"/></defs><rect class="a" width="24" height="24"/><text>t</text></svg>"##;
        assert_eq!(drawn(svg), [255; 3]);
    }
}
