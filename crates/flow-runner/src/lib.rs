//! Runs Noon flows on the user's own Claude Code.

mod chat;
mod claude;
mod describe;
mod doing;
mod engine;
mod events;
mod executor;
mod held;
mod hooked;
mod limit;
mod locate;
mod manage;
mod models;
pub mod operations;
mod preflight;
mod provider;
mod skills;
mod toolbox;
mod usage;

pub use chat::{chat_args, ChatEvent, ChatMode, ChatRequest, Converse, Reply, Told};
pub use claude::{build_args, Browser, ClaudeRequest, Session, NODE_ROLE};
pub use describe::{
    describe, setup_info, Description, InputInfo, McpInfo, NodeInfo, SetupInfo, SkillInfo, ToolInfo,
};
pub use doing::doing_now;
pub use engine::{ClaudeCli, Engine, EngineError};
pub use events::{parse_line, ClaudeEvent, NodeResult};
pub use executor::{
    checked, run_flow, HelperNews, RunEvent, RunReport, MOST_MODELS_AT_ONCE, PASSED,
};
pub use held::{Held, Stays, Waits};
pub use hooked::Hooked;
pub use limit::{
    of_error, of_result, trouble_of_error, trouble_of_result, unix_now, wait_for, AccountChange,
    Limit, LimitChoice, LimitGate, Paused, RateLimit, RestingGate, Spend, Switch, Why,
    DEFAULT_WAIT,
};
pub use locate::{locate, locate_in, resolve_cli, Places, ResolvedCli};
pub use models::{cheapest, ModelInfo};
pub use preflight::{
    check, is_removed_app, preflight, Approver, Checkpoint, Kept, PreflightError, Ready,
    RunOptions, Serve, StepOf, StepTools, ToolHost, OWN,
};
pub use provider::{join_model, removed, split_model, Provider, Reach, Service, Target, CUSTOM};
pub use skills::{build_plugin, find_skill, skill_search_dirs, SkillError, PLUGIN_NAME};
pub use toolbox::{
    claude_name, replaces, DoneBefore, Fill, Right, Tell, ToolAnswer, ToolSpec, Toolbox,
    SERVER as TOOLBOX_SERVER,
};
pub use usage::{Allowance, Usage};
