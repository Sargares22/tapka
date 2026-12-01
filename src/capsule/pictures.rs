//! The pictures on the keys: their dots, and how each reads on its key.

use base64::Engine;

/// How a picture is drawn so that it is not lost on its key.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Look {
    AsIs,
    /// Of one colour: in the ink of the theme.
    Ink,
    /// On a plate of that ink.
    Plate,
}

/// What a data address of this kind holds.
fn data(src: &str, mime: &str) -> Option<Vec<u8>> {
    let encoded = src.strip_prefix("data:")?.strip_prefix(mime)?.strip_prefix(";base64,")?;
    base64::engine::general_purpose::STANDARD.decode(encoded).ok()
}

/// The text of an SVG picture.
pub fn svg_text(src: &str) -> Option<String> {
    String::from_utf8(data(src, "image/svg+xml")?).ok()
}

/// The width, height and dots of a PNG picture: blue, green, red, alpha, premultiplied.
pub fn png_dots(src: &str) -> Option<(u32, u32, Vec<u8>)> {
    let file = data(src, "image/png")?;
    let mut decoder = png::Decoder::new(file.as_slice());
    decoder.set_transformations(png::Transformations::normalize_to_color8());
    let mut reader = decoder.read_info().ok()?;
    let mut raw = vec![0; reader.output_buffer_size()];
    let frame = reader.next_frame(&mut raw).ok()?;
    let channels = frame.color_type.samples();
    let dots = raw[..frame.buffer_size()]
        .chunks_exact(channels)
        .flat_map(|d| {
            let [r, g, b, a] = match *d {
                [v] => [v, v, v, 255],
                [v, a] => [v, v, v, a],
                [r, g, b] => [r, g, b, 255],
                _ => [d[0], d[1], d[2], d[3]],
            };
            let by = |v: u8| ((u32::from(v) * u32::from(a) + 127) / 255) as u8;
            [by(b), by(g), by(r), a]
        })
        .collect();
    Some((frame.width, frame.height, dots))
}

/// How close to the key's colour a dot is hard to see.
const LOST: u32 = 90;

/// How a picture of 24 by 24 dots (red, green, blue and alpha, not multiplied) reads on `back`.
/// A picture mostly lost on it is of one colour (drawn in the ink) or not (drawn on a plate).
pub fn look(px: &[u8], back: [u8; 3]) -> Look {
    let (mut dots, mut lost, mut low, mut high, mut colour) = (0u32, 0u32, 255u8, 0u8, 0u8);
    for [r, g, b, a] in px.chunks_exact(4).map(|d| [d[0], d[1], d[2], d[3]]) {
        // A dot this faint says nothing
        if a < 96 {
            continue;
        }
        dots += 1;
        let apart: u32 = [r, g, b].iter().zip(back).map(|(&x, y)| u32::from(x.abs_diff(y)).pow(2)).sum();
        lost += u32::from(apart < LOST * LOST);
        let (min, max) = (r.min(g).min(b), r.max(g).max(b));
        low = low.min(min);
        high = high.max(max);
        colour = colour.max(max - min);
    }
    if dots == 0 || f64::from(lost) < f64::from(dots) * 0.7 {
        Look::AsIs
    } else if high.saturating_sub(low) > 64 || colour > 40 {
        Look::Plate
    } else {
        Look::Ink
    }
}
