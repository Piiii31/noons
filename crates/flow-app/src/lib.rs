//! What the desktop app does that needs no window: history, schedules and
//! creating flows. The command line uses the same code.

pub mod artifact;
mod builtin;
pub mod carry;
mod chat;
pub mod chooser;
mod claude_status;
pub mod cli_versions;
mod conductor;
mod conductor_http;
mod connectors;
mod council;
mod create;
mod data;
mod discover;
mod document;
mod earlier;
mod favorites;
mod files;
mod finder;
mod github;
mod graphify;
mod history;
mod hub;
pub mod install;
mod job_steps;
mod learned;
mod library;
mod links;
mod mission;
mod models;
pub mod n8n;
mod offered;
mod pack;
mod planner;
mod profiles;
mod program_models;
mod provider_accounts;
pub mod providers;
pub mod reach;
mod readiness;
pub mod recovery;
pub mod registry;
mod resting;
mod rights;
mod roles;
pub mod routing;
mod run;
mod runs;
pub mod saver;
mod schedule;
mod scout;
mod settings;
mod shelf;
mod skills;
mod store;
mod system;
mod takeover;
mod templates;
mod token;
pub mod tools;
mod triggers;

pub use builtin::{builtin_plugin, handbook, is_builtin_skill};
pub use chat::{Chat, ChatError, ChatMessage, ChatUpdate, Earlier, Standby};
pub use claude_status::{
    claude_status, claude_status_as, parse_auth_status, sign_in, ClaudeStatus,
};
pub use conductor::{
    Asker, Assignment, Changed, Conductor, FlowJob, FlowReview, JobAsk, JobState, Launch,
    MissionView, PieceState, PieceView, Scheduling, Stop, DEFAULT_CAP_USD, MOST_AT_ONCE, WAIT_MOST,
};
pub use conductor_http::{bridged, Bridge};
pub use connectors::{
    about_connector, claude_settings_file, filled_connector, keep_connector, needed_keys,
    parse_connector, read_claude_servers, readiness, ready_connectors, resolve_connectors,
    save_keys, servers_of_claude, with_saved_keys, Added, ConnectorError, ConnectorNote, Draft,
    Keychain, Pasted, Readiness, Secret, Trusted, Vault,
};
pub use create::{
    changed_flow, newly_unlisted, propose, providers_named, unlisted_models, Conversation,
    CreateError, CreateOptions, Need, Proposal, ProposeRequest, ProviderNote, Unlisted,
};
pub use data::data_dir;
pub use discover::{add_found_skill, Discovery, Looked, OnHub};
pub use document::{pin_skills, problems, read_flow, read_shared, write_flow};
pub use favorites::{id_for, Favorite, Favorites};
pub use files::{editable, inside, list_folder, make_folder, Entry, FileError};
pub use finder::{add_skills, find_skills, skill_steps, Candidate, Pick, Reader, Search};
pub use flow_agent::AnyEngine;
/// What the web is searched with, when the person has a key for it.
pub use flow_agent::Search as WebSearch;
pub use github::{
    account, gist_file_name, is_github_link, publish_gist, Account, Api, GitHub, Published, Reply,
    TOKEN_PAGE,
};
pub use history::{
    HelperRecord, History, NewRun, NodeRecord, NodeStatus, Recorder, RunRecord, RunStatus, Trigger,
    KEPT_RUNS,
};
pub use hub::{global_skills, project_skills, web_hub};
pub use job_steps::{JobStep, StepState};
pub use learned::{record_written, written_by_mission};
pub use library::{Library, SavedFlow};
pub use links::is_claude_link;
pub use models::{reading_choices, reading_model, ModelList, ReadingChoices};
pub use offered::Offered;
pub use pack::{pack, read_brought, receive, BuiltFile, Pack, PackChoices, Received, Written};
pub use planner::{Approved, PlanTurn, PlanView, Planner};
pub use profiles::{Profile, ProfileError, Profiles, OWN_ACCOUNT};
pub use provider_accounts::{Book, ProviderAccount, ProviderAccounts};
pub use resting::Resting;
pub use roles::{fill_roles, works_offline};
pub use run::{
    run_recorded, run_scheduled, run_scheduled_standing_by, run_scheduled_with, Outcome,
    CALL_TIMEOUT,
};
pub use runs::{Runs, Sink, StartRun, Update};
pub use saver::{find_python, python_candidates, Saver, SaverError, SAVER_PIN};
pub use schedule::{NewSchedule, Schedule, ScheduleError, Schedules, When};
pub use scout::Elsewhere;
pub use settings::{AddedService, ModelCost, Settings, Spacing, TextSize, Theme};
pub use shelf::Shelf;
pub use skills::available_skills;
pub use store::{install_reviewed, list_repo, review, ListedSkill, Listing, Review, ReviewedSkill};
pub use system::{
    cron_line, crontab_with, crontab_without, launch_agent, task_xml, Job, Scheduler,
    SystemScheduler,
};
pub use takeover::{every_model, offered_now, others_now, Others};
pub use templates::{templates, Template};
pub use token::{choose_token, clean_token, set_token, stored_token};
pub use triggers::{FlowTrigger, NewTrigger, On, Start, TriggerError, Triggers, Watch};
