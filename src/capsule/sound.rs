//! The click of a key, as the page made it with WebAudio: a sine that falls from 1800 Hz to 700 Hz
//! in 20 ms and stays there, its volume falling from 0.06 to 0.0001 in 25 ms, over at 30 ms. The
//! bytes are worked out once and Windows plays them from memory without being waited for.

use std::f64::consts::TAU;
use std::sync::OnceLock;
use windows::core::PCWSTR;
use windows::Win32::Media::Audio::{PlaySoundW, SND_ASYNC, SND_MEMORY, SND_NODEFAULT};

const RATE: u32 = 44_100;
const SECONDS: f64 = 0.03;
/// The frequency and the volume, from where to where and in what time, both along an exponential.
const PITCH: (f64, f64, f64) = (1800.0, 700.0, 0.02);
const LEVEL: (f64, f64, f64) = (0.06, 0.0001, 0.025);

/// An exponential ramp of WebAudio at `t`: from the first value to the second, which then stays.
fn ramp((from, to, ms): (f64, f64, f64), t: f64) -> f64 {
    from * (to / from).powf((t / ms).min(1.0))
}

/// A WAV file of the click: 16 bits, one channel.
pub fn wav() -> Vec<u8> {
    let count = (f64::from(RATE) * SECONDS).round() as u32;
    let data = count * 2;
    let mut out = Vec::with_capacity(44 + data as usize);
    out.extend_from_slice(b"RIFF");
    out.extend_from_slice(&(36 + data).to_le_bytes());
    out.extend_from_slice(b"WAVEfmt ");
    out.extend_from_slice(&16u32.to_le_bytes());
    out.extend_from_slice(&1u16.to_le_bytes()); // PCM
    out.extend_from_slice(&1u16.to_le_bytes()); // one channel
    out.extend_from_slice(&RATE.to_le_bytes());
    out.extend_from_slice(&(RATE * 2).to_le_bytes());
    out.extend_from_slice(&2u16.to_le_bytes());
    out.extend_from_slice(&16u16.to_le_bytes());
    out.extend_from_slice(b"data");
    out.extend_from_slice(&data.to_le_bytes());
    // The phase is the sum of the frequencies passed, so the sine never jumps
    let mut turns = 0.0;
    for i in 0..count {
        let t = f64::from(i) / f64::from(RATE);
        let sample = (turns * TAU).sin() * ramp(LEVEL, t) * f64::from(i16::MAX);
        out.extend_from_slice(&(sample.round() as i16).to_le_bytes());
        turns += ramp(PITCH, t) / f64::from(RATE);
    }
    out
}

/// Plays the click and returns at once.
pub fn click() {
    // Windows reads the bytes while it plays: they must stay where they are
    static BYTES: OnceLock<Vec<u8>> = OnceLock::new();
    let bytes = BYTES.get_or_init(wav);
    unsafe {
        let _ = PlaySoundW(PCWSTR(bytes.as_ptr().cast()), None, SND_MEMORY | SND_ASYNC | SND_NODEFAULT);
    }
}
