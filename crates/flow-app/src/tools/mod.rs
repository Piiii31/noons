//! Tools: public programs from GitHub that a flow uses instead of building the
//! job again. They are found and read first, installed only after a person says
//! so, and started by Noon itself, not by the step.

mod exec;
mod find;
mod host;
mod install;
mod release;
mod serve;

pub use exec::{cap, inside, is_secret_name, program_path, start, Output};
pub(crate) use find::attach_tool;
pub use find::{add_tools, find_tools, tool_steps, ToolCandidate, ToolPick, ToolSearch};
pub use host::{env_key, save_tool_env, tool_states, tools_dir, with_tools, EnvState, ToolState};
pub use install::{install_tool, tool_ready, Progress};
pub use serve::{run_tool_mcp, serve, ToolServer};
