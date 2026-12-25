//! What Noon takes from [Freefall](https://github.com/walidboulanouar/freefall) v0.3.0 (MIT, see
//! `LICENSE-Freefall`): the lines a model writes to work in an app, the names of keys, places in a
//! picture, and a person's notes for an app.
//!
//! `commands`, `draw`, `elements`, `keys`, `links`, `mapping` and `py` are the Rust Freefall's
//! authors wrote, without what Noon has no use for. `notes` and `plain` are ported from their
//! Python. All of it gave the same answers as the Python original, on its recorded answers and on
//! made-up ones.

#![forbid(unsafe_code)]

pub mod commands;
pub mod draw;
pub mod elements;
pub mod instant;
pub mod keys;
pub mod links;
pub mod mapping;
pub mod notes;
mod plain;
pub mod py;
mod tlds;

pub use plain::plain;
