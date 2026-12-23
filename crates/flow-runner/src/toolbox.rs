//! Tools a conversation is given besides the ones it has by itself. The same tools reach
//! Claude Code through a connector Noon serves on this computer, and a model Noon runs itself
//! directly, so that every model works with them the same way.

use std::future::Future;
use std::pin::Pin;
use std::sync::Arc;

use serde_json::Value;

/// One tool: what it is called, what it does, and what it takes.
#[derive(Debug, Clone, PartialEq)]
pub struct ToolSpec {
    pub name: String,
    pub description: String,
    /// The JSON Schema `properties` of what it takes.
    pub properties: Value,
    pub required: Vec<String>,
    /// The person need not be asked about it: it only looks, or the app itself keeps it inside
    /// what they have approved.
    pub looks: bool,
}

/// Something a call could do that the person has to allow first.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Right {
    /// Exactly what is allowed: a changed command or connector is asked about again.
    pub key: String,
    /// In words, for the person.
    pub says: String,
}

/// The answer to a call: what to tell the model, and whether it worked.
pub type ToolAnswer = Result<String, String>;

pub trait Toolbox: Send + Sync + std::fmt::Debug {
    fn tools(&self) -> Vec<ToolSpec>;

    /// A turn of this chat begins, with what the person said.
    fn begins(&self, _chat: &str, _said: &str) {}

    /// The turn is over, however it ended.
    fn ends(&self) {}

    /// What this call could do that the person has not allowed yet. Empty when there is
    /// nothing to allow.
    fn wants(&self, _name: &str, _input: &Value) -> Vec<Right> {
        Vec::new()
    }

    /// Why this call would be refused whatever the person said, so that they are not asked.
    fn refuses(&self, _name: &str, _input: &Value) -> Option<String> {
        None
    }

    /// The person allowed these, for this conversation.
    fn allow(&self, _rights: &[Right]) {}

    /// Whether this call would change nothing, so that nobody need be asked about it.
    fn changes_nothing(&self, _name: &str, _input: &Value) -> bool {
        false
    }

    /// Saves the flow of a plan the person has approved. `None` where flows cannot be saved.
    fn save_plan(&self, _markdown: &str) -> Option<ToolAnswer> {
        None
    }

    /// What a model that takes over must know of work already started, so that it does not
    /// start it again. `None` when there is nothing to say.
    fn standing(&self) -> Option<String> {
        None
    }

    /// Does what the tool says. An error is told to the model in words, and it may try again.
    fn call<'a>(
        &'a self,
        name: &'a str,
        input: Value,
    ) -> Pin<Box<dyn Future<Output = ToolAnswer> + Send + 'a>>;
}

/// Several sets of tools as one, for a step that has more than one.
#[derive(Debug)]
pub(crate) struct Joined(pub Vec<Arc<dyn Toolbox>>);

impl Toolbox for Joined {
    fn tools(&self) -> Vec<ToolSpec> {
        self.0.iter().flat_map(|one| one.tools()).collect()
    }

    fn call<'a>(
        &'a self,
        name: &'a str,
        input: Value,
    ) -> Pin<Box<dyn Future<Output = ToolAnswer> + Send + 'a>> {
        let has = |one: &&Arc<dyn Toolbox>| one.tools().iter().any(|tool| tool.name == name);
        match self.0.iter().find(has) {
            Some(one) => one.call(name, input),
            None => Box::pin(async move { Err(format!("there is no tool {name}")) }),
        }
    }
}

/// The name of the connector Noon serves for flows, as Claude Code knows it.
pub const SERVER: &str = "noon";

/// The name Claude Code gives a tool of a connector: `mcp__<server>__<tool>`.
pub fn claude_name(server: &str, tool: &str) -> String {
    format!("mcp__{server}__{tool}")
}
