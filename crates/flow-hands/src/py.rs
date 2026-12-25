//! How Python reads text: `clients/brain/pycompat` of Freefall's authors, as it is. The patterns
//! and rules of the original are written with Python's `re` and `str`, which read spaces, digits,
//! letters and case differently from Rust's `regex` and `str`.

pub mod pattern;
#[rustfmt::skip]
pub mod pyclass;
pub mod re;
pub mod text;
