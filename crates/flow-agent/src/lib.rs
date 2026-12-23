//! Noon's own agent: any model behind an OpenAI-style address becomes an
//! agent that works on this computer, with the same rules a Claude step has.

pub mod acp;
mod agent;
mod any;
pub mod args;
mod chat;
pub mod cli;
pub mod mcp;
pub mod memory;
pub mod permit;
mod pictures;
pub mod price;
pub mod probe;
pub mod repair;
pub mod safe;
pub mod skills;
pub mod tools;
pub mod wire;
mod words;

pub use agent::{AgentEngine, Keys, Rooms};
pub use any::AnyEngine;
pub use chat::AnyChat;
pub use memory::Memory;
pub use price::{Listed, Price, Prices};
pub use tools::{Hit, Search};
