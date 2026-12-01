//! The capsule. `core`, `view` and `paint` are the contract between its two parts: the pure one,
//! which knows nothing of Windows, and the thin one, which owns the window and draws. *The page* in
//! the comments here is the web page the capsule once was; tests/golden holds what it did.

pub mod core;
pub mod draw;
mod grip;
mod label;
mod meters;
mod motion;
mod ops;
pub mod paint;
pub mod pictures;
mod place;
mod press;
pub mod sound;
mod tasks;
pub mod view;
pub mod window;
