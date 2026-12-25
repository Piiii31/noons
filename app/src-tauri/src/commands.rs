//! What the window may ask for. Each command is a thin door onto `flow-app`,
//! where the work is done and tested.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use flow_app::carry;
use flow_app::chooser::{self, Fallback, Job, Lists, Wishes};
use flow_app::drafts::{self, Drafts};
use flow_app::fitting::{self, things};
use flow_app::is_claude_link;
use flow_app::n8n;
use flow_app::providers::{
    self, catalog_of, chat_for, clean_address, engine_for, models_of, ready_for_plans,
    running_models, search_note, stand_in, statuses_now, test_of, with_catalogs, with_local_models,
    ProviderStatus, Tested,
};
use flow_app::reach::{self, Reach};
use flow_app::tools::{
    find_tools, install_tool, save_tool_env, tool_states, tool_steps, tools_dir,
    Progress as Telling, ToolPick, ToolSearch, ToolState,
};
use flow_app::{add_found_skill, better, Candidate, Discovery, Looked, OnHub};
use flow_app::{
    available_skills, changed_flow, claude_settings_file, claude_status, claude_status_as,
    filled_connector, global_skills, in_front, install_reviewed, keep_connector, list_folder,
    list_repo, make_folder, newly_unlisted, parse_connector, pin_skills, project_skills,
    providers_named, read_claude_servers, read_flow, readiness, review, templates, web_hub,
    works_offline, write_flow, Added, Approved, Chat, ChatMessage, ChatUpdate, ClaudeStatus,
    CreateOptions, Draft, Entry, Favorite, Favorites, History, Keychain, Library, Listing,
    NewSchedule, Pasted, Pick, PlanTurn, PlanView, Planner, Readiness, Review, RunRecord, Runs,
    SavedFlow, Schedule, Schedules, Settings, Shelf, Sink, Standby, StartRun, SystemScheduler,
    Trusted, Unlisted, When,
};
use flow_app::{every_model, find_python, offered_now, update, AnyEngine, Saver};
use flow_app::{find_skills, skill_steps, Need, Reader, Search};
use flow_app::{pack, read_brought, read_shared, receive, record_written, written_by_mission};
use flow_app::{reading_choices, reading_model, ModelList, ReadingChoices};
use flow_app::{sign_in, Profile, Profiles, ProviderAccount, ProviderAccounts, OWN_ACCOUNT};
use flow_app::{Bridge, Conductor, FlowJob, Launch, MissionView, Stop};
use flow_app::{BuiltFile, Pack, PackChoices, Received};
use flow_app::{FlowTrigger, NewTrigger, On, Scheduling, Triggers};
use flow_core::{parse, to_markdown, Flow, McpServer, StepStyle, ToolRef};
use flow_runner::{
    describe, is_removed_app, split_model, AccountChange, ClaudeCli, Description, Hooked,
    LimitChoice, Provider, Switch,
};
use serde::{Deserialize, Serialize};
use skill_hub::{installed, remove, Fetch, Installed, RepoHit};
use tauri::{AppHandle, Emitter, Manager, State};
use tauri_plugin_dialog::DialogExt;
use tauri_plugin_opener::OpenerExt;

/// The event the window listens to for everything about a run.
const RUN_EVENT: &str = "run";
/// What Claude is doing while it plans a flow, one line at a time.
const CREATE_EVENT: &str = "create";
const BETTER_EVENT: &str = "better";
/// What happens in the conversation in the working folder, one update at a time.
const CHAT_EVENT: &str = "chat";
/// What adding a tool is doing, one line at a time.
const TOOL_EVENT: &str = "tool";
const INSTALL_EVENT: &str = "install";
/// How much of a browser has been downloaded, in percent.
const REACH_EVENT: &str = "reach";
/// How a flow a model started is going, one snapshot at a time.
const JOB_EVENT: &str = "job";

pub struct App {
    pub models: Arc<ModelList>,
    /// The other providers' model lists, kept for a while.
    pub lists: Arc<Lists>,
    pub runs: Runs,
    pub planner: Planner,
    pub chat: Chat,
    pub installing: flow_app::install::Installing,
    /// Stops the tries of smaller models that are running, when it is sent or dropped.
    pub trying: Mutex<Option<tokio::sync::oneshot::Sender<()>>>,
    pub data: PathBuf,
    /// What lets a model start and watch flows.
    pub conductor: Conductor,
    /// What lets a model read the web with a browser of Noon's own.
    pub reach: Arc<Reach>,
    /// The connector that gives Claude Code the same tools. `None` when it could not start,
    /// and then Claude Code simply has no flow tools.
    pub bridge: Option<Bridge>,
}

/// The conductor: it starts flows through `runs` as the person's own runs are started, and
/// tells the window how each goes. `window` is filled in once the window exists.
pub fn conductor_for(
    data: PathBuf,
    runs: Runs,
    window: Arc<std::sync::OnceLock<AppHandle>>,
    reach: Arc<Reach>,
) -> Conductor {
    let launch: Launch = {
        let (data, runs) = (data.clone(), runs.clone());
        Arc::new(move |run, sink| {
            let claude = claude_for_run(&data);
            let engine = engine_for(&data, &Settings::load(&data), claude);
            runs.start(run, Arc::new(engine), &data, sink)
        })
    };
    let stop: Stop = Arc::new(move |run: &str| runs.stop(run));
    let changed = Arc::new({
        let window = window.clone();
        move |job: FlowJob| {
            if let Some(window) = window.get() {
                // A closed window is not a reason to stop the flow.
                let _ = window.emit(JOB_EVENT, job);
            }
        }
    });
    let scheduling: Scheduling = {
        let data = data.clone();
        Arc::new(move |new| set_schedule(&data, new).map_err(|e| e.to_string()))
    };
    let discovery = Arc::new(AppDiscovery {
        window,
        data: data.clone(),
    });
    Conductor::new(data, launch, stop, changed)
        .scheduling(scheduling)
        .discovering(discovery)
        .reaching(reach)
}

/// How what Noon reads the web and works in apps with stands.
#[derive(Serialize)]
pub struct ReachState {
    /// The names of the browsers that are here, the first choice first.
    browsers: Vec<String>,
    /// Why there is none yet, when Noon is getting one or could not.
    waits: Option<String>,
    /// This computer lets Noon work in its apps, and see what they look like. Only a Mac asks the
    /// person about that.
    allowed: bool,
    sees: bool,
    /// Noon can use the person's mouse here.
    mouse: bool,
}

#[tauri::command(async)]
pub fn reach_state(state: State<'_, App>) -> ReachState {
    let here = reach::engines(&state.data).into_iter();
    ReachState {
        browsers: here.map(|one| one.name).collect(),
        waits: reach::waits(),
        allowed: reach::allowed(),
        sees: reach::sees(),
        mouse: reach::has_mouse(),
    }
}

/// Begins to get ready what is missing of it: from the files the installer put beside Noon, or by
/// downloading. The window asks once it is up, and hears when that is over.
#[tauri::command]
pub async fn reach_get(app: AppHandle, state: State<'_, App>) -> Answer<()> {
    static BEGUN: AtomicBool = AtomicBool::new(false);
    // A window that is loaded again asks again.
    if BEGUN.swap(true, Ordering::Relaxed) {
        return Ok(());
    }
    let brought = app.path().resource_dir().unwrap_or_default().join("tools");
    // Version 0.8 brought it, and an installer leaves there what it does not know.
    let _ = std::fs::remove_file(brought.join("Freefall-windows-x64.msi"));
    let missing = reach::missing(&state.data).await;
    if !missing.is_empty() {
        let data = state.data.clone();
        tauri::async_runtime::spawn(async move {
            reach::add_all(&data, &brought, missing).await;
            let _ = app.emit(REACH_EVENT, ());
        });
    }
    Ok(())
}

/// Opens the page of a Mac's settings where the person lets Noon work in apps, or see them.
#[tauri::command(async)]
pub fn reach_ask_to_allow(looks: bool) {
    reach::ask_to_allow(looks);
}

/// What the person wants followed in single apps.
#[tauri::command(async)]
pub fn app_notes(state: State<'_, App>) -> Answer<Vec<reach::AppNote>> {
    reach::app_notes(&state.data)
}

#[tauri::command(async)]
pub fn forget_app_note(state: State<'_, App>, app: String, note: String) -> Answer<()> {
    reach::forget_app_note(&state.data, &app, &note)
}

/// The jobs Noon can do again by itself.
#[tauri::command(async)]
pub fn done_jobs(state: State<'_, App>) -> Answer<Vec<reach::Remembered>> {
    reach::jobs(&state.data)
}

#[tauri::command(async)]
pub fn forget_job(state: State<'_, App>, asked: String) -> Answer<()> {
    reach::forget_job(&state.data, &asked)
}

/// Whether the numbers, dates and names of an answer stand in the pages its chat has read.
#[tauri::command(async)]
pub fn chat_proof(
    state: State<'_, App>,
    chat: String,
    answer: String,
    asked: String,
) -> Option<reach::Proof> {
    state.reach.proof(&chat, &answer, &asked)
}

/// The pages read and found in a chat, for the sources under its answers.
#[tauri::command(async)]
pub fn chat_sources(state: State<'_, App>, chat: String) -> Vec<reach::Known> {
    state.reach.sources(&chat)
}

#[derive(Serialize)]
pub struct Allowed {
    key: String,
    says: String,
}

/// What the person has said yes to in a chat, and still holds.
#[tauri::command(async)]
pub fn chat_allows(state: State<'_, App>, chat: String) -> Vec<Allowed> {
    let mut all = state.chat.allows(&chat);
    all.extend(state.conductor.allows());
    let shown = |right: flow_runner::Right| Allowed {
        key: right.key,
        says: right.says,
    };
    all.into_iter().map(shown).collect()
}

#[tauri::command(async)]
pub fn chat_take_back(state: State<'_, App>, key: String) {
    state.chat.take_back(&key);
    state.conductor.take_back(&key);
}

/// The sites the person has signed in to for Noon's browser.
#[tauri::command(async)]
pub fn reach_sign_ins(state: State<'_, App>) -> Vec<reach::SignIn> {
    reach::sign_ins(&state.data)
}

#[tauri::command]
pub async fn reach_forget_sign_in(state: State<'_, App>, id: String) -> Answer<()> {
    state.reach.close().await;
    let data = state.data.clone();
    tauri::async_runtime::spawn_blocking(move || reach::forget_sign_in(&data, &id))
        .await
        .map_err(say)?
}

/// How often the watched folders are looked at.
const WATCH_EVERY: Duration = Duration::from_secs(3);

/// Starts what new files in watched folders call for, for as long as the app is open.
pub fn watch_folders(runs: Runs, data: PathBuf) {
    tauri::async_runtime::spawn(async move {
        let folder = data.clone();
        let engine = move || {
            let claude = claude_for_run(&folder);
            Arc::new(engine_for(&folder, &Settings::load(&folder), claude))
        };
        runs.keep_watch(data, engine, WATCH_EVERY).await
    });
}

/// Hands a flow to the system's scheduler. The app itself is what the system starts; see
/// `scheduled_run` in main.
fn set_schedule(data: &Path, new: NewSchedule) -> Result<Schedule, Box<dyn std::error::Error>> {
    let new = NewSchedule {
        claude: claude(data)
            .ok()
            .and_then(|claude| std::path::absolute(claude.program).ok()),
        ..new
    };
    Ok(Schedules::new(data).add(new, &std::env::current_exe()?, &SystemScheduler)?)
}

/// The flows a model started in this chat, for the cards in it.
#[tauri::command]
pub fn jobs_list(state: State<'_, App>) -> Vec<FlowJob> {
    state.conductor.jobs()
}

/// Whether the flow, its calls filled in, runs on this computer alone.
#[tauri::command(async)]
pub fn flow_works_offline(state: State<'_, App>, mut flow: Flow) -> bool {
    let library = Library::new(&state.data);
    library.expand(&mut flow).is_ok() && works_offline(&flow, &Settings::load(&state.data))
}

/// What a model did in this chat, as one flow with its steps filled in, to open on the canvas
/// and save.
#[tauri::command]
pub fn jobs_as_flow(state: State<'_, App>) -> Answer<Flow> {
    let mut flow = state.conductor.as_flow()?;
    Library::new(&state.data).expand(&mut flow)?;
    Ok(flow)
}

/// The mission approved in this chat, for the board beside it.
#[tauri::command]
pub fn mission_get(state: State<'_, App>) -> Option<MissionView> {
    state.conductor.mission()
}

/// Stops a flow a model started. `false` when it is not running.
#[tauri::command]
pub fn job_stop(state: State<'_, App>, run: String) -> bool {
    state.runs.stop(&run)
}

type Answer<T> = Result<T, String>;

fn say(error: impl std::fmt::Display) -> String {
    error.to_string()
}

/// The Claude Code to use. A window has no console to share, so each call must
/// not open one.
fn claude(data: &Path) -> Answer<ClaudeCli> {
    Ok(ClaudeCli {
        program: Settings::load(data).claude_program()?,
        hide_window: true,
    })
}

/// The Claude Code a run starts with. Without one, the steps that use Claude say
/// so when they start, and a flow that only uses other providers still runs.
fn claude_for_run(data: &Path) -> ClaudeCli {
    claude(data).unwrap_or_else(|_| ClaudeCli {
        program: PathBuf::new(),
        hide_window: true,
    })
}

/// Every model that can be asked now. Gathering asks servers and starts programs.
async fn connected(
    state: &App,
    settings: &Settings,
    claude: &ClaudeCli,
) -> Answer<Vec<chooser::Candidate>> {
    every_model(settings, claude, &state.models, &state.lists).await
}

/// The person's usual model, when it can be asked here.
fn usual_model(settings: &Settings) -> Option<&str> {
    let claude_here = settings.claude_program().is_ok();
    settings
        .default_model
        .as_deref()
        .filter(|model| claude_here || split_model(Some(model)).provider != Provider::Claude)
}

/// The models that read skills, the first to be asked first: the one chosen in Settings,
/// else what costs least of all that is connected. `usual` reads when no list can be had.
async fn skill_readers(
    state: &App,
    claude: &ClaudeCli,
    usual: Option<&str>,
) -> Answer<Vec<String>> {
    let settings = Settings::load(&state.data);
    let chosen = settings.reading_model.as_deref();
    // One chosen by hand is asked without gathering anything.
    if let Some(model) = chooser::by_hand(chosen, settings.claude_program().is_ok()) {
        return Ok(vec![model]);
    }
    let mut found = connected(state, &settings, claude).await?;
    let active = state.conductor.active_model();
    let usual = usual
        .or(active.as_deref())
        .or_else(|| usual_model(&settings));
    let resting = state.runs.at_their_limit();
    found.retain(|one| resting.until(&one.model, flow_runner::unix_now()).is_none());
    let mut wishes = Wishes::of(&settings);
    wishes.default_model = usual;
    chooser::readers(chosen, &found, &wishes, None)
}

/// What looks for skills and programs, and the model that reads what it finds. A reader
/// that does not answer gives way to the next.
async fn finder(state: &App, tell: Option<Telling>) -> Answer<(Fallback<AnyEngine>, String)> {
    let claude = claude_for_run(&state.data);
    let readers = skill_readers(state, &claude, None).await?;
    let first = readers[0].clone();
    let settings = Settings::load(&state.data);
    let checks = if settings.reading_model.as_deref().is_none_or(str::is_empty) {
        Some(connected(state, &settings, &claude).await?)
    } else {
        None
    };
    let mut engine = Fallback::new(engine_for(&state.data, &settings, claude), readers);
    if let Some(all) = checks {
        engine = engine.checking(state.runs.at_their_limit(), all);
    }
    if let Some(tell) = tell {
        engine = engine.telling(tell);
    }
    Ok((engine, first))
}

/// What a chat looks on GitHub with: the same GitHub and reading model as "Create with AI",
/// chosen when the search is made, so that it is the one set now.
struct AppDiscovery {
    window: Arc<std::sync::OnceLock<AppHandle>>,
    data: PathBuf,
}

impl AppDiscovery {
    async fn on_github(&self, tell: &Telling) -> Answer<OnHub<impl Fetch, Fallback<AnyEngine>>> {
        let window = self.window.get().ok_or("Noon is still starting")?;
        let (engine, model) = finder(&window.state::<App>(), Some(tell.clone())).await?;
        Ok(OnHub {
            hub: web_hub(),
            engine,
            model,
            user_settings: false,
            workdir: self.data.clone(),
            web: reach::search_of(&self.data),
        })
    }
}

impl Discovery for AppDiscovery {
    fn skills<'a>(&'a self, needs: &'a [Need], tell: &'a Telling) -> Looked<'a, Search> {
        Box::pin(async move {
            match self.on_github(tell).await {
                Ok(github) => github.skills(needs, tell).await,
                Err(why) => Search {
                    problems: vec![why],
                    ..Default::default()
                },
            }
        })
    }

    fn programs<'a>(&'a self, needs: &'a [Need], tell: &'a Telling) -> Looked<'a, ToolSearch> {
        Box::pin(async move {
            match self.on_github(tell).await {
                Ok(github) => github.programs(needs, tell).await,
                Err(why) => ToolSearch {
                    problems: vec![why],
                    ..Default::default()
                },
            }
        })
    }

    fn add_skill<'a>(
        &'a self,
        skill: &'a Candidate,
        folder: &'a Path,
    ) -> Looked<'a, Result<(), String>> {
        Box::pin(async move { add_found_skill(&web_hub(), skill, folder).await })
    }

    fn add_program<'a>(
        &'a self,
        tool: &'a ToolRef,
        tools: &'a Path,
        tell: Telling,
    ) -> Looked<'a, Result<(), String>> {
        Box::pin(async move {
            install_tool(&web_hub(), tool, tools, true, tell)
                .await
                .map(|_| ())
        })
    }
}

/// What reads skills right now, to show beside the model being chatted with. `chosen` is
/// the reader as the window has it, which may not be saved yet.
#[tauri::command]
pub async fn skill_reader_now(state: State<'_, App>, chosen: String) -> Answer<chooser::ReaderNow> {
    let settings = Settings::load(&state.data);
    let claude = claude_for_run(&state.data);
    let found = connected(&state, &settings, &claude).await?;
    let chosen = Some(chosen.as_str());
    let readers = chooser::readers(
        chosen,
        &found,
        &Wishes::of(&settings),
        usual_model(&settings),
    )?;
    let by_hand = chooser::by_hand(chosen, settings.claude_program().is_ok()).is_some();
    Ok(chooser::reader_now(&readers[0], by_hand, &found))
}

/// The token saver's hooks for a chat or a run, when the person turned it on.
async fn saver_hooked(state: &App, claude: &ClaudeCli) -> Option<Hooked> {
    if !Settings::load(&state.data).token_saver {
        return None;
    }
    let saver = Saver::new(&state.data);
    if !saver.ready() {
        return None;
    }
    // Its hooks run inside Claude Code, so only a model of Claude's can be theirs.
    let chosen = Settings::load(&state.data)
        .reading_model
        .filter(|model| !model.is_empty())
        .filter(|model| split_model(Some(model)).provider == Provider::Claude);
    let list = match chosen {
        Some(_) => Vec::new(),
        None => state.models.of(claude).await,
    };
    saver.hooked(&reading_model(chosen.as_deref(), &list))
}

/// Whether the token saver is downloaded and can run.
#[tauri::command]
pub fn saver_ready(state: State<'_, App>) -> bool {
    Saver::new(&state.data).ready()
}

/// Gets the token saver ready: it needs Python, and is downloaded once.
#[tauri::command]
pub async fn saver_prepare(state: State<'_, App>) -> Answer<()> {
    // It starts programs and waits, which must not hold up the window.
    let python = tauri::async_runtime::spawn_blocking(find_python)
        .await
        .map_err(say)?
        .ok_or("The token saver needs Python 3.10 or newer. Install it from python.org, then turn the saver on again.")?;
    Saver::new(&state.data)
        .install(&web_hub(), &python)
        .await
        .map_err(say)
}

/// Deletes the token saver and what it learned.
#[tauri::command]
pub fn saver_remove(state: State<'_, App>) -> Answer<()> {
    Saver::new(&state.data).remove().map_err(say)
}

/// Where agents work when no folder was chosen: a folder of their own, not the
/// home folder with everything in it. The folder keeps the name from before the app was
/// called Noon: it may hold skills the person installed.
#[tauri::command]
pub fn default_folder() -> Answer<String> {
    let folder = std::env::home_dir()
        .ok_or("this computer has no home folder")?
        .join("FlowAgent");
    std::fs::create_dir_all(&folder).map_err(say)?;
    Ok(folder.display().to_string())
}

#[tauri::command]
pub fn settings_get(state: State<'_, App>) -> Settings {
    Settings::load(&state.data)
}

#[tauri::command]
pub fn settings_save(app: AppHandle, state: State<'_, App>, settings: Settings) -> Answer<()> {
    let keys = Settings::load(&state.data).voice_keys != settings.voice_keys;
    settings.save(&state.data).map_err(say)?;
    if keys {
        crate::voice::take_keys(&app);
    }
    state.runs.at_their_limit().clear_checks();
    state.lists.clear();
    state.conductor.forget_catalog();
    Ok(())
}

/// Asks Claude Code whether it is there and signed in. Costs nothing.
#[tauri::command]
pub async fn claude_check(state: State<'_, App>) -> Answer<ClaudeStatus> {
    let program = Settings::load(&state.data).claude_program().ok();
    // It starts a program and waits, which must not hold up the window.
    tauri::async_runtime::spawn_blocking(move || claude_status(program.as_deref()))
        .await
        .map_err(say)
}

/// What Claude Code says it offers, for the lists a model is chosen from. Empty when it
/// cannot be asked. No model is called.
#[tauri::command]
pub async fn claude_models(
    state: State<'_, App>,
    refresh: Option<bool>,
) -> Answer<Vec<flow_runner::ModelInfo>> {
    Ok(match claude(&state.data) {
        Ok(claude) => state.models.load(&claude, refresh.unwrap_or(false)).await,
        Err(_) => Vec::new(),
    })
}

#[tauri::command]
pub async fn reading_models(state: State<'_, App>) -> Answer<ReadingChoices> {
    let list = match claude(&state.data) {
        Ok(claude) => state.models.of(&claude).await,
        Err(_) => Vec::new(),
    };
    Ok(reading_choices(&list))
}

/// Reads skills on GitHub for the steps Claude asked about. Nothing is
/// installed: that waits for the person.
#[tauri::command]
pub async fn find_step_skills(
    state: State<'_, App>,
    flow: Flow,
    folder: String,
    needs: Vec<Need>,
    user_settings: bool,
) -> Answer<Search> {
    let folder = PathBuf::from(folder);
    let (engine, model) = finder(&state, None).await?;
    let reader = Reader {
        model,
        engine: &engine,
        user_settings,
        workdir: &folder,
        web: reach::search_of(&state.data),
    };
    let steps = skill_steps(&flow.graph);
    Ok(find_skills(&web_hub(), &reader, &needs, &steps, &|_| {}).await)
}

/// Reads public programs on GitHub for the steps Claude asked about. Nothing
/// is downloaded beyond their READMEs, and nothing is installed or run.
#[tauri::command]
pub async fn find_step_tools(
    state: State<'_, App>,
    flow: Flow,
    folder: String,
    needs: Vec<Need>,
    user_settings: bool,
) -> Answer<ToolSearch> {
    let folder = PathBuf::from(folder);
    let (engine, model) = finder(&state, None).await?;
    let reader = Reader {
        model,
        engine: &engine,
        user_settings,
        workdir: &folder,
        web: reach::search_of(&state.data),
    };
    let steps = tool_steps(&flow.graph);
    Ok(find_tools(&web_hub(), &reader, &needs, &steps, &|_| {}).await)
}

/// Which steps of a flow a smaller model could do, and what trying that costs at most.
#[tauri::command(async)]
pub fn better_look(state: State<'_, App>, flow: Flow) -> better::Look {
    better::look(
        &flow,
        &History::new(&state.data),
        &Settings::load(&state.data),
    )
}

/// Tries them. Nothing of the flow is run or changed.
#[tauri::command]
pub async fn better_try(
    app: AppHandle,
    state: State<'_, App>,
    flow: Flow,
    folder: String,
) -> Answer<Vec<better::Tried>> {
    let settings = Settings::load(&state.data);
    let look = better::look(&flow, &History::new(&state.data), &settings);
    // No other model stands in for one that does not answer: that one is what is being tried.
    let engine = engine_for(&state.data, &settings, claude_for_run(&state.data));
    let tell = move |line: String| {
        let _ = app.emit(BETTER_EVENT, line);
    };
    let (stop, stopped) = tokio::sync::oneshot::channel();
    *state.trying.lock().map_err(say)? = Some(stop);
    tokio::select! {
        tried = better::try_out(&look, &engine, Path::new(&folder), &tell) => Ok(tried),
        _ = stopped => Err("Stopped.".into()),
    }
}

#[tauri::command]
pub fn better_stop(state: State<'_, App>) {
    if let Ok(mut trying) = state.trying.lock() {
        trying.take();
    }
}

/// The flows that are not saved yet, the one that changed last first.
#[tauri::command]
pub fn drafts_list(state: State<'_, App>) -> Vec<drafts::Listed> {
    Drafts::new(&state.data).list()
}

#[tauri::command]
pub fn draft_save(
    state: State<'_, App>,
    id: String,
    flow: Flow,
    path: Option<String>,
) -> Answer<()> {
    Drafts::new(&state.data).save(&id, &flow, path)
}

#[tauri::command]
pub fn draft_open(state: State<'_, App>, id: String) -> Answer<drafts::Draft> {
    Drafts::new(&state.data).load(&id)
}

#[tauri::command]
pub fn draft_remove(state: State<'_, App>, id: String) -> Answer<()> {
    Drafts::new(&state.data).remove(&id)
}

/// A flow that comes with the app.
#[derive(Serialize)]
pub struct Example {
    id: &'static str,
    flow: Flow,
}

#[tauri::command]
pub fn examples() -> Vec<Example> {
    templates()
        .iter()
        .filter_map(|template| {
            Some(Example {
                id: template.id,
                flow: parse(template.text).ok()?,
            })
        })
        .collect()
}

#[tauri::command]
pub fn open_flow(state: State<'_, App>, path: String) -> Answer<Flow> {
    let path = PathBuf::from(path);
    let flow = read_flow(&path)?;
    // A flow the person opened is one of their flows, like one they saved.
    let _ = Library::new(&state.data).record(&path);
    Ok(flow)
}

/// The flows the person saved or opened, most recently written first.
#[tauri::command(async)]
pub fn library_list(state: State<'_, App>) -> Vec<SavedFlow> {
    Library::new(&state.data).marked(&Settings::load(&state.data))
}

/// Takes a flow off the list of the person's flows. The file stays where it is.
#[tauri::command]
pub fn library_forget(state: State<'_, App>, path: String) -> Answer<()> {
    Library::new(&state.data).forget(&path)
}

/// Reads a flow from text. A step that calls a saved flow by its name gets a copy of that flow.
#[tauri::command]
pub fn parse_flow(state: State<'_, App>, text: String) -> Answer<Flow> {
    let mut flow = parse(&text).map_err(say)?;
    Library::new(&state.data).expand(&mut flow)?;
    Ok(flow)
}

/// A flow whose calls have no steps yet, with each one filled in from the saved flow it names.
#[tauri::command]
pub fn flow_expand(state: State<'_, App>, mut flow: Flow) -> Answer<Flow> {
    Library::new(&state.data).expand(&mut flow)?;
    Ok(flow)
}

/// n8n workflow files read as flows. The files are read here, and only the flows
/// and what became of each node go to the window: never the file, never a key in it.
#[tauri::command]
pub fn n8n_read(paths: Vec<String>) -> Answer<n8n::Reading> {
    let paths: Vec<PathBuf> = paths.into_iter().map(PathBuf::from).collect();
    n8n::read_files(&paths)
}

/// The same for text that was pasted, as n8n copies it from its canvas.
#[tauri::command]
pub fn n8n_read_text(text: String) -> Answer<n8n::Reading> {
    Ok(n8n::Reading {
        workflows: n8n::read_text(&text).map_err(say)?,
        problems: Vec::new(),
    })
}

/// A flow about to leave the app, with where its skills come from written in.
#[derive(Serialize)]
pub struct Shared {
    flow: Flow,
    text: String,
    /// Skills that whoever receives the file cannot install from it.
    unknown_skills: Vec<String>,
}

fn share_ready(mut flow: Flow, folder: &str) -> Answer<Shared> {
    let unknown_skills = pin_skills(&mut flow, &PathBuf::from(folder));
    Ok(Shared {
        text: to_markdown(&flow).map_err(say)?,
        flow,
        unknown_skills,
    })
}

#[tauri::command]
pub fn flow_markdown(flow: Flow, folder: String) -> Answer<Shared> {
    share_ready(flow, &folder)
}

/// This computer's home folder, which is never named in what is shared.
fn home_folder() -> Option<PathBuf> {
    ["USERPROFILE", "HOME"]
        .iter()
        .find_map(|name| std::env::var_os(name).filter(|v| !v.is_empty()))
        .map(PathBuf::from)
}

/// The flow given, or the one in the file, as it would be shared. A mission's built files are
/// looked for in the folder that holds its `missions` folder.
fn packed(
    data: &Path,
    flow: Option<Flow>,
    path: Option<String>,
    folder: &str,
    choices: &PackChoices,
) -> Answer<Pack> {
    let path = path.map(PathBuf::from);
    let flow = match (flow, &path) {
        (Some(flow), _) => flow,
        (None, Some(path)) => Library::new(data).whole(path)?,
        (None, None) => return Err("there is no flow to share".into()),
    };
    let folder = path
        .as_deref()
        .and_then(Path::parent)
        .filter(|p| p.file_name().is_some_and(|n| n == "missions"))
        .and_then(Path::parent)
        .map_or_else(|| PathBuf::from(folder), Path::to_path_buf);
    let written = path
        .as_deref()
        .map(|p| written_by_mission(data, p))
        .unwrap_or_default();
    let shared = share_ready(flow, &folder.display().to_string())?;
    pack(
        &shared.flow,
        &folder,
        &written,
        choices,
        home_folder().as_deref(),
    )
}

/// What is in the file that would be shared, and why it may not be yet.
#[tauri::command]
pub fn pack_flow(
    state: State<'_, App>,
    flow: Option<Flow>,
    path: Option<String>,
    folder: String,
    choices: PackChoices,
) -> Answer<Pack> {
    packed(&state.data, flow, path, &folder, &choices)
}

/// Saves the file to share. It is made again here, so what is saved is what was checked.
#[tauri::command]
pub fn save_pack(
    state: State<'_, App>,
    flow: Option<Flow>,
    path: Option<String>,
    folder: String,
    choices: PackChoices,
    to: String,
) -> Answer<()> {
    let made = packed(&state.data, flow, path, &folder, &choices)?;
    if !made.blocks.is_empty() {
        return Err(format!("Not saved: {}.", made.blocks.join("; ")));
    }
    std::fs::write(&to, made.text).map_err(|e| format!("cannot write {to}: {e}"))
}

/// The text of a shared flow: the one pasted, or the one in the file.
fn shared_text(path: Option<String>, text: Option<String>) -> Answer<String> {
    match (path, text) {
        (Some(path), _) => read_shared(Path::new(&path)),
        (None, Some(text)) => Ok(text),
        (None, None) => Err("there is nothing to open".into()),
    }
}

/// The files a flow from outside brings, to read before it is opened.
#[tauri::command]
pub fn brought_files(path: Option<String>, text: Option<String>) -> Answer<Vec<BuiltFile>> {
    read_brought(&shared_text(path, text)?)
}

/// Writes a received flow and the files it brings into a new folder in `folder`.
#[tauri::command]
pub fn receive_flow(
    state: State<'_, App>,
    path: Option<String>,
    text: Option<String>,
    folder: String,
) -> Answer<Received> {
    let got = receive(&shared_text(path, text)?, Path::new(&folder))?;
    let flow = PathBuf::from(&got.flow);
    // So that it can be shared on, with the same files.
    for file in &got.files {
        record_written(&state.data, &flow, Path::new(&got.folder), file);
    }
    let _ = Library::new(&state.data).record(&flow);
    Ok(got)
}

/// The flows the person starred, newest first.
#[tauri::command]
pub fn favorites_list(state: State<'_, App>) -> Vec<Favorite> {
    Favorites::new(&state.data).list()
}

/// Keeps the flow as a favorite, with where its skills come from written in.
#[tauri::command]
pub fn favorite_add(state: State<'_, App>, flow: Flow, folder: String) -> Answer<Favorite> {
    let shared = share_ready(flow, &folder)?;
    Favorites::new(&state.data).add(&shared.flow)
}

#[tauri::command]
pub fn favorite_open(state: State<'_, App>, id: String) -> Answer<Flow> {
    Favorites::new(&state.data).load(&id)
}

/// The step cards the person has added to their own app, by name.
#[tauri::command]
pub fn styles_list(state: State<'_, App>) -> BTreeMap<String, StepStyle> {
    Shelf::new(&state.data).list()
}

/// Adds step cards that came with a flow, or that an AI made. Cards already
/// there are not added twice. Returns the names the new ones were kept under.
#[tauri::command]
pub fn styles_add(
    state: State<'_, App>,
    styles: BTreeMap<String, StepStyle>,
) -> Answer<Vec<String>> {
    Shelf::new(&state.data).add(&styles)
}

#[tauri::command]
pub fn style_remove(state: State<'_, App>, id: String) -> Answer<()> {
    Shelf::new(&state.data).remove(&id)
}

#[tauri::command]
pub fn favorite_remove(state: State<'_, App>, id: String) -> Answer<()> {
    Favorites::new(&state.data).remove(&id)
}

#[tauri::command]
pub fn save_flow(
    state: State<'_, App>,
    path: String,
    flow: Flow,
    folder: String,
) -> Answer<Shared> {
    let shared = share_ready(flow, &folder)?;
    let path = PathBuf::from(path);
    write_flow(&path, &shared.flow)?;
    let _ = Library::new(&state.data).record(&path);
    Ok(shared)
}

#[tauri::command]
pub fn check_flow(state: State<'_, App>, flow: Flow, folder: String) -> Vec<String> {
    Library::new(&state.data).checked(&flow, &PathBuf::from(folder))
}

/// A flow's description, with what the person should know before it runs.
#[derive(Serialize)]
pub struct Described {
    #[serde(flatten)]
    description: Description,
    notes: Vec<String>,
}

// The keychain can be slow to answer, so this stays off the window's thread.
#[tauri::command(async)]
pub fn describe_flow(state: State<'_, App>, flow: Flow, folder: String) -> Described {
    let whole = Library::new(&state.data).filled(&flow);
    let settings = Settings::load(&state.data);
    let other = stand_in(&settings, &claude_for_run(&state.data));
    let notes = search_note(
        &whole,
        reach::search_of(&state.data).is_some(),
        other.as_deref(),
    );
    Described {
        description: describe(&whole, &PathBuf::from(folder)),
        notes: notes.into_iter().collect(),
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RunRequest {
    flow: Flow,
    folder: String,
    inputs: BTreeMap<String, String>,
    auto_approve: bool,
    user_settings: bool,
    #[serde(default)]
    source: Option<String>,
    /// An earlier run to keep the finished steps of.
    #[serde(default)]
    resume: Option<String>,
}

#[tauri::command]
pub async fn start_run(
    app: AppHandle,
    state: State<'_, App>,
    request: RunRequest,
) -> Answer<String> {
    let sink: Sink = Arc::new(move |update| {
        // A closed window is not a reason to stop the run.
        let _ = app.emit(RUN_EVENT, update);
    });
    let claude = claude_for_run(&state.data);
    let hooked = saver_hooked(&state, &claude).await;
    let engine = engine_for(&state.data, &Settings::load(&state.data), claude);
    state.runs.start(
        StartRun {
            flow: request.flow,
            workdir: request.folder.into(),
            inputs: request.inputs,
            auto_approve: request.auto_approve,
            asks: false,
            user_settings: request.user_settings,
            source: request.source,
            hooked,
            resume: request.resume,
        },
        Arc::new(engine),
        &state.data,
        sink,
    )
}

#[tauri::command]
pub fn answer_checkpoint(
    state: State<'_, App>,
    run: String,
    node: String,
    answer: Option<String>,
) -> bool {
    state.runs.answer(&run, &node, answer)
}

#[tauri::command]
pub fn stop_run(state: State<'_, App>, run: String) -> bool {
    state.runs.stop(&run)
}

/// What a person decides about a step that ran into its limit.
#[derive(Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum LimitAnswer {
    /// Wait until it lifts, then carry on by itself.
    Wait,
    /// Try again now.
    Now,
    /// Give up on the step. It can be gone on with later.
    Stop,
    /// Carry on as another account, and perhaps with another model.
    Switch {
        account: Option<String>,
        model: Option<String>,
    },
    /// Allow this many dollars more, perhaps with a cheaper model.
    Raise { usd: f64, model: Option<String> },
}

#[tauri::command]
pub fn choose_limit(
    state: State<'_, App>,
    run: String,
    node: String,
    answer: LimitAnswer,
) -> Answer<bool> {
    let choice = match answer {
        LimitAnswer::Wait => LimitChoice::Wait,
        LimitAnswer::Now => LimitChoice::Now,
        LimitAnswer::Stop => LimitChoice::Stop,
        LimitAnswer::Raise { usd, model } => LimitChoice::Raise { usd, model },
        LimitAnswer::Switch { account, model } => {
            let account = match account.as_deref() {
                None => AccountChange::Keep,
                Some(OWN_ACCOUNT) => AccountChange::Own,
                Some(id) => AccountChange::Folder(
                    Profiles::new(&state.data)
                        .config_dir(id)
                        .ok_or("there is no such account")?,
                ),
            };
            let model = model.filter(|model| !model.trim().is_empty());
            LimitChoice::Switch(Switch {
                account,
                model,
                costs_nothing_more: false,
            })
        }
    };
    Ok(state.runs.choose(&run, &node, choice))
}

/// An account as the window shows it. What Claude Code says about the account's
/// email address goes no further than `claude_status_as`.
#[derive(Serialize)]
pub struct AccountView {
    id: String,
    name: String,
    /// The person's own Claude Code, which cannot be removed.
    own: bool,
}

#[tauri::command]
pub fn accounts_list(state: State<'_, App>) -> Vec<AccountView> {
    let own = AccountView {
        id: OWN_ACCOUNT.into(),
        name: "Your Claude Code".into(),
        own: true,
    };
    let others = Profiles::new(&state.data)
        .list()
        .into_iter()
        .map(|Profile { id, name }| AccountView {
            id,
            name,
            own: false,
        });
    std::iter::once(own).chain(others).collect()
}

#[tauri::command]
pub fn account_add(state: State<'_, App>, name: String) -> Answer<Profile> {
    Profiles::new(&state.data).add(&name).map_err(say)
}

#[tauri::command]
pub fn account_remove(state: State<'_, App>, id: String) -> Answer<()> {
    Profiles::new(&state.data).remove(&id).map_err(say)
}

/// Whether that account is signed in. Costs nothing.
#[tauri::command]
pub async fn account_check(state: State<'_, App>, id: String) -> Answer<ClaudeStatus> {
    let program = Settings::load(&state.data).claude_program().ok();
    let folder = match id.as_str() {
        OWN_ACCOUNT => None,
        id => Some(
            Profiles::new(&state.data)
                .config_dir(id)
                .ok_or("there is no such account")?,
        ),
    };
    tauri::async_runtime::spawn_blocking(move || {
        claude_status_as(program.as_deref(), folder.as_deref())
    })
    .await
    .map_err(say)
}

/// Opens Claude's sign-in in the person's browser for that account.
#[tauri::command]
pub async fn account_sign_in(state: State<'_, App>, id: String) -> Answer<()> {
    // The one that waits for a message goes on with the old account.
    state.chat.rest().await;
    let program = Settings::load(&state.data).claude_program()?;
    let folder = match id.as_str() {
        OWN_ACCOUNT => None,
        id => Some(
            Profiles::new(&state.data)
                .config_dir(id)
                .ok_or("there is no such account")?,
        ),
    };
    sign_in(&program, folder.as_deref()).map_err(say)
}

#[tauri::command]
pub fn history_list(state: State<'_, App>) -> Vec<RunRecord> {
    History::new(&state.data).list()
}

#[tauri::command]
pub fn history_load(state: State<'_, App>, id: String) -> Answer<RunRecord> {
    History::new(&state.data).load(&id).map_err(say)
}

/// Forgets these runs, and says how many.
#[tauri::command]
pub fn history_delete(state: State<'_, App>, ids: Vec<String>) -> Answer<usize> {
    History::new(&state.data).delete(&ids).map_err(say)
}

/// Gives a run a name and a note, in place of any it had.
#[tauri::command]
pub fn history_edit(
    state: State<'_, App>,
    id: String,
    title: Option<String>,
    note: Option<String>,
) -> Answer<RunRecord> {
    History::new(&state.data)
        .edit(&id, title, note)
        .map_err(say)
}

#[tauri::command]
pub fn history_clear(state: State<'_, App>) -> Answer<()> {
    History::new(&state.data).clear().map_err(say)
}

/// Writes a run's answer where the person says. The question is asked from here,
/// so the window never names the file.
#[tauri::command]
pub async fn save_answer(app: AppHandle, name: String, text: String) -> Answer<Option<String>> {
    let picked = app
        .dialog()
        .file()
        .add_filter("Text", &["md", "txt"])
        .set_file_name(format!("{name}.md"))
        .blocking_save_file();
    let Some(picked) = picked else {
        return Ok(None);
    };
    let path = picked.into_path().map_err(say)?;
    std::fs::write(&path, text).map_err(say)?;
    Ok(Some(path.display().to_string()))
}

/// Shows the folder that holds settings, history and schedules. The window cannot
/// name any other.
#[tauri::command]
pub fn open_data_folder(app: AppHandle, state: State<'_, App>) -> Answer<()> {
    std::fs::create_dir_all(&state.data).map_err(say)?;
    app.opener()
        .open_path(state.data.display().to_string(), None::<&str>)
        .map_err(say)
}

/// A file a step said it made, for the window to show. It is read only from inside the folder
/// the flow worked in, and only up to a size the window can hold; see `flow_app::artifact`.
#[tauri::command]
pub async fn artifact_read(folder: String, path: String) -> Answer<flow_app::artifact::Artifact> {
    tauri::async_runtime::spawn_blocking(move || {
        flow_app::artifact::read(Path::new(&folder), &path)
    })
    .await
    .map_err(say)?
}

/// Opens a file a step made with the program the system has for it, or shows where it is. A file
/// that could run is only ever shown in its folder, never opened.
#[tauri::command]
pub fn artifact_open(app: AppHandle, folder: String, path: String, reveal: bool) -> Answer<()> {
    let real = flow_app::artifact::resolve(Path::new(&folder), &path)?;
    let shown = real.display().to_string();
    if reveal || !flow_app::artifact::may_open(&shown) {
        return app.opener().reveal_item_in_dir(&real).map_err(say);
    }
    app.opener().open_path(shown, None::<&str>).map_err(say)
}

/// Saves a copy of a file a step made where the person chose in the save window. The file is
/// only read from inside the folder the flow worked in.
#[tauri::command]
pub async fn artifact_save_copy(folder: String, path: String, to: String) -> Answer<String> {
    tauri::async_runtime::spawn_blocking(move || {
        flow_app::artifact::save_copy(Path::new(&folder), &path, Path::new(&to))
    })
    .await
    .map_err(say)?
}

#[derive(Serialize)]
pub struct ScheduleView {
    #[serde(flatten)]
    schedule: Schedule,
    when_text: String,
}

impl From<Schedule> for ScheduleView {
    fn from(schedule: Schedule) -> Self {
        ScheduleView {
            when_text: schedule.when.to_string(),
            schedule,
        }
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ScheduleRequest {
    flow: Flow,
    folder: String,
    inputs: BTreeMap<String, String>,
    auto_approve: bool,
    user_settings: bool,
    when: When,
}

#[tauri::command]
pub fn schedule_list(state: State<'_, App>) -> Vec<ScheduleView> {
    let all = Schedules::new(&state.data).list();
    all.into_iter().map(ScheduleView::from).collect()
}

#[tauri::command]
pub async fn schedule_add(state: State<'_, App>, request: ScheduleRequest) -> Answer<ScheduleView> {
    let new = NewSchedule {
        flow_text: to_markdown(&request.flow).map_err(say)?,
        when: request.when,
        workdir: request.folder.into(),
        inputs: request.inputs,
        auto_approve: request.auto_approve,
        user_settings: request.user_settings,
        claude: None,
    };
    set_schedule(&state.data, new)
        .map(ScheduleView::from)
        .map_err(say)
}

#[tauri::command]
pub async fn schedule_remove(state: State<'_, App>, id: String) -> Answer<()> {
    Schedules::new(&state.data)
        .remove(&id, &SystemScheduler)
        .map_err(say)
}

#[derive(Serialize)]
pub struct TriggerView {
    #[serde(flatten)]
    trigger: FlowTrigger,
    on_text: String,
}

impl From<FlowTrigger> for TriggerView {
    fn from(trigger: FlowTrigger) -> Self {
        TriggerView {
            on_text: trigger.on.to_string(),
            trigger,
        }
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TriggerRequest {
    flow: Flow,
    folder: String,
    inputs: BTreeMap<String, String>,
    user_settings: bool,
    on: On,
    input: Option<String>,
}

#[tauri::command]
pub fn trigger_list(state: State<'_, App>) -> Vec<TriggerView> {
    let all = Triggers::new(&state.data).list();
    all.into_iter().map(TriggerView::from).collect()
}

#[tauri::command(async)]
pub fn trigger_add(state: State<'_, App>, request: TriggerRequest) -> Answer<TriggerView> {
    let new = NewTrigger {
        flow_text: to_markdown(&request.flow).map_err(say)?,
        on: request.on,
        input: request.input,
        workdir: request.folder.into(),
        inputs: request.inputs,
        user_settings: request.user_settings,
    };
    Triggers::new(&state.data)
        .add(new)
        .map(TriggerView::from)
        .map_err(say)
}

#[tauri::command]
pub fn trigger_remove(state: State<'_, App>, id: String) -> Answer<()> {
    Triggers::new(&state.data).remove(&id).map_err(say)
}

#[derive(Serialize)]
pub struct Found {
    repos: Vec<RepoHit>,
    /// Matching skills in Anthropic's own repository.
    official: Vec<String>,
}

#[tauri::command]
pub async fn search_skills(query: String) -> Answer<Found> {
    let hub = web_hub();
    let repos = hub.search(&query, 20).await.map_err(say)?;
    // Best effort: the search itself has already worked.
    let official = hub.official(&query).await.unwrap_or_default();
    Ok(Found { repos, official })
}

#[tauri::command]
pub async fn repo_skills(repo: String) -> Answer<Listing> {
    list_repo(&web_hub(), &repo).await
}

#[tauri::command]
pub async fn review_skills(
    repo: String,
    git_ref: Option<String>,
    paths: Vec<String>,
) -> Answer<Review> {
    review(&web_hub(), &repo, git_ref.as_deref(), &paths).await
}

/// A project's skills folder, or the user's own.
fn skills_folder(project: Option<String>) -> Answer<PathBuf> {
    match project {
        Some(folder) => {
            let folder = PathBuf::from(folder);
            match folder.is_dir() {
                true => Ok(project_skills(&folder)),
                false => Err(format!("{} is not a folder", folder.display())),
            }
        }
        None => Ok(global_skills()),
    }
}

#[tauri::command]
pub async fn install_skills(
    repo: String,
    sha: String,
    paths: Vec<String>,
    project: Option<String>,
    allow_risky: bool,
) -> Answer<Vec<String>> {
    let target = skills_folder(project)?;
    install_reviewed(&web_hub(), &repo, &sha, &paths, &target, allow_risky).await
}

#[tauri::command]
pub fn installed_skills(project: Option<String>) -> Answer<Vec<Installed>> {
    installed(&skills_folder(project)?).map_err(say)
}

#[tauri::command]
pub fn remove_skill(name: String, project: Option<String>) -> Answer<()> {
    remove(&skills_folder(project)?, &name).map_err(say)
}

#[derive(Serialize)]
pub struct SkillChoice {
    name: String,
    about: String,
}

#[tauri::command]
pub fn skill_choices(folder: String) -> Vec<SkillChoice> {
    available_skills(&PathBuf::from(folder))
        .into_iter()
        .map(|(name, about)| SkillChoice { name, about })
        .collect()
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CreateRequest {
    message: String,
    restart: bool,
    options: CreateOptions,
    folder: String,
    #[serde(default)]
    connectors: Vec<McpServer>,
}

/// Claude plans a flow, or changes its plan. Nothing is installed or run.
#[tauri::command]
pub async fn create_propose(
    app: AppHandle,
    state: State<'_, App>,
    request: CreateRequest,
) -> Answer<PlanView> {
    plan_turn(
        app,
        &state,
        request.message,
        request.restart,
        request.options,
        request.folder,
        request.connectors,
    )
    .await
}

async fn plan_turn(
    app: AppHandle,
    state: &State<'_, App>,
    message: String,
    restart: bool,
    options: CreateOptions,
    folder: String,
    connectors: Vec<McpServer>,
) -> Answer<PlanView> {
    let folder = PathBuf::from(folder);
    if !folder.is_dir() {
        return Err(format!("{} is not a folder", folder.display()));
    }
    let settings = Settings::load(&state.data);
    // A Claude model needs Claude Code. A model of another provider plans without it.
    let by_claude = split_model(Some(&options.model)).provider == Provider::Claude;
    let claude = match by_claude {
        true => claude(&state.data)?,
        false => claude_for_run(&state.data),
    };
    let mut offered = offered_now(&settings, &claude, &state.models, &state.lists).await?;
    offered.resting = state.runs.at_their_limit();
    let all = offered.models.clone();
    state.conductor.offer(offered);
    // With no other reader to be had, the model that plans reads too.
    let readers = skill_readers(state, &claude, Some(&options.model))
        .await
        .unwrap_or_else(|_| vec![options.model.clone()]);
    // Each ready provider's whole list, to check the models a plan names against. A
    // list that cannot be had, such as with no network, only means no check.
    let ready = ready_for_plans(&settings, &statuses_now(&settings));
    let providers = {
        let settings = settings.clone();
        tauri::async_runtime::spawn_blocking(move || {
            with_catalogs(ready, |provider| catalog_of(&settings, &Keychain, provider))
        })
        .await
        .map_err(say)?
    };
    let turn = PlanTurn {
        message,
        restart,
        options,
        folder,
        about_connectors: Default::default(),
        providers,
        connectors,
        reading_model: readers[0].clone(),
    };
    let progress = move |line: String| {
        // A closed window is not a reason to stop planning; Stop is.
        let _ = app.emit(CREATE_EVENT, line);
    };
    // Calls made for the reader move to another reader when it does not answer.
    let mut engine = Fallback::new(engine_for(&state.data, &settings, claude), readers);
    if settings.reading_model.as_deref().is_none_or(str::is_empty) {
        engine = engine.checking(state.runs.at_their_limit(), all);
    }
    // The model that plans is taken over as a chat's is, at a limit or out of reach.
    let standby = Takeover {
        state,
        settings: settings.clone(),
    };
    state.planner.search_with(reach::search_of(&state.data));
    state
        .planner
        .turn_with(turn, &engine, &web_hub(), &standby, &progress)
        .await
        .map_err(say)
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct N8nPlanRequest {
    drafts: Vec<n8n::Draft>,
    goal: n8n::Goal,
    /// What the person typed about the result, if anything.
    #[serde(default)]
    wish: String,
    options: CreateOptions,
    folder: String,
    #[serde(default)]
    connectors: Vec<McpServer>,
}

/// Claude mixes n8n workflows into one flow, or improves one. It is given the draft
/// flows Noon already made, and what each workflow did, as data. This always starts
/// a new plan; changes the person asks for after it go through `create_propose`.
#[tauri::command]
pub async fn n8n_plan(
    app: AppHandle,
    state: State<'_, App>,
    request: N8nPlanRequest,
) -> Answer<PlanView> {
    let count = request.drafts.len();
    if count == 0 {
        return Err("There is no n8n workflow to work from.".into());
    }
    if count > n8n::MOST_WORKFLOWS {
        return Err(format!(
            "There are {count} n8n workflows here. Noon works with up to {} at a time.",
            n8n::MOST_WORKFLOWS
        ));
    }
    if request.goal == n8n::Goal::Mix && count < 2 {
        return Err("Mixing needs two or more workflows.".into());
    }
    let message = n8n::brief(&request.drafts, request.goal, &request.wish);
    if message.chars().count() > 2 * n8n::MOST_BRIEF {
        return Err("These workflows are too big to give to Claude together. Try fewer.".into());
    }
    plan_turn(
        app,
        &state,
        message,
        true,
        request.options,
        request.folder,
        request.connectors,
    )
    .await
}

/// Looks for the skills and programs of the plan there is again, as after a limit on
/// GitHub lifted. `model` reads what is found; without it one is picked as usual.
#[tauri::command]
pub async fn create_search_again(
    app: AppHandle,
    state: State<'_, App>,
    model: Option<String>,
) -> Answer<PlanView> {
    let claude = claude_for_run(&state.data);
    let settings = Settings::load(&state.data);
    let checks = if model.is_none() && settings.reading_model.as_deref().is_none_or(str::is_empty) {
        Some(connected(&state, &settings, &claude).await?)
    } else {
        None
    };
    let mut readers = skill_readers(&state, &claude, model.as_deref()).await?;
    // The one chosen here is asked first; the others still stand behind it.
    if let Some(model) = model {
        readers.retain(|reader| *reader != model);
        readers.insert(0, model);
    }
    let reading_model = readers[0].clone();
    let mut engine = Fallback::new(engine_for(&state.data, &settings, claude), readers);
    if let Some(all) = checks {
        engine = engine.checking(state.runs.at_their_limit(), all);
    }
    let progress = move |line: String| {
        let _ = app.emit(CREATE_EVENT, line);
    };
    state.planner.search_with(reach::search_of(&state.data));
    state
        .planner
        .search_again(&engine, &web_hub(), reading_model, &progress)
        .await
        .map_err(say)
}

#[tauri::command]
pub fn create_cancel(state: State<'_, App>) -> bool {
    state.planner.stop()
}

/// Install the reviewed selections. Keep the dialog open on failure for retry.
#[tauri::command]
pub async fn create_approve(
    app: AppHandle,
    state: State<'_, App>,
    revision: u64,
    picks: Vec<Pick>,
    tool_picks: Vec<ToolPick>,
    allow_risky: bool,
    allow_unusual: bool,
) -> Answer<Approved> {
    let planner = state.planner.reviewed(revision)?;
    let mut approved = planner.approve(&web_hub(), &picks, allow_risky).await?;
    if !approved.notes.is_empty() {
        return Err(approved.notes.join("\n"));
    }
    if tool_picks.is_empty() {
        return Ok(approved);
    }
    let (flow, added) = planner.with_tools(approved.flow, &tool_picks)?;
    approved.flow = flow;
    let hub = web_hub();
    for tool in added {
        let name = tool.name.clone();
        let progress = tool_progress(&app, &name);
        let tools = tools_dir(&state.data);
        if let Err(why) = install_tool(&hub, &tool, &tools, allow_unusual, progress).await {
            return Err(format!("The tool {name} could not be added: {why}"));
        }
    }
    Ok(approved)
}

/// Tells the window what adding a tool is doing.
fn tool_progress(app: &AppHandle, tool: &str) -> flow_app::tools::Progress {
    let (app, tool) = (app.clone(), tool.to_string());
    Arc::new(move |line: String| {
        // A closed window is not a reason to stop adding a tool.
        let _ = app.emit(
            TOOL_EVENT,
            serde_json::json!({ "tool": tool, "line": line }),
        );
    })
}

/// Which tools of a flow are installed, and which of their values are missing.
/// The values themselves never leave the password store.
#[tauri::command]
pub fn flow_tools(state: State<'_, App>, flow: Flow) -> Vec<ToolState> {
    tool_states(&Keychain, &state.data, &flow)
}

/// Adds one of the flow's tools to this computer: its code at the pinned
/// commit, then its setup. Setup lines that are not the usual kind run only
/// when the person has agreed to them.
#[tauri::command]
pub async fn tool_install(
    app: AppHandle,
    state: State<'_, App>,
    flow: Flow,
    name: String,
    allow_unusual: bool,
) -> Answer<()> {
    let tool = flow
        .meta
        .requires
        .tools
        .iter()
        .find(|tool| tool.name == name)
        .cloned()
        .ok_or_else(|| format!("the flow has no tool `{name}`"))?;
    let progress = tool_progress(&app, &name);
    install_tool(
        &web_hub(),
        &tool,
        &tools_dir(&state.data),
        allow_unusual,
        progress,
    )
    .await
    .map(|_| ())
}

/// Keeps a value a tool reads, such as a key, in the password store.
#[tauri::command]
pub fn tool_env_save(flow: Flow, tool: String, var: String, value: String) -> Answer<()> {
    save_tool_env(&Keychain, &flow, &tool, &var, &value)
}

/// Sends a message to Claude in the working folder. It returns when the turn is
/// over; what happens meanwhile arrives as events.
#[tauri::command]
pub async fn chat_send(
    app: AppHandle,
    state: State<'_, App>,
    mut message: ChatMessage,
) -> Answer<()> {
    let by_claude = split_model(message.model.as_deref()).provider == Provider::Claude;
    // A model of another company does not need Claude Code on this computer.
    let claude = match by_claude {
        true => claude(&state.data)?,
        false => claude_for_run(&state.data),
    };
    let settings = Settings::load(&state.data);
    // A new conversation starts with nothing spent on flows.
    if message.restart {
        state.conductor.reset();
    }
    inform(&state, &claude, &settings, &mut message).await?;
    equip(&state, &claude, &settings, &mut message).await?;
    let chat = chat_for(&state.data, &settings, claude);
    let standby = Takeover {
        state: &state,
        settings,
    };
    state
        .chat
        .send_with(message, &chat, &standby, chat_events(app))
        .await
        .map_err(say)
}

/// What whoever answers a message can be told the person has: models, flows, skills, connectors
/// and programs.
async fn inform(
    state: &App,
    claude: &ClaudeCli,
    settings: &Settings,
    message: &mut ChatMessage,
) -> Answer<()> {
    // Whoever is chatting learns which models the person has connected. A new conversation
    // also asks the model servers on this computer what they have.
    let ready = ready_for_plans(settings, &statuses_now(settings));
    let new_talk = message.restart || message.resume.is_none();
    let chat_model = message.model.clone();
    message.providers = {
        let settings = settings.clone();
        tauri::async_runtime::spawn_blocking(move || {
            with_local_models(ready, &settings, chat_model.as_deref(), |provider| {
                new_talk
                    .then(|| running_models(&settings, &Keychain, provider))
                    .flatten()
            })
        })
        .await
        .map_err(say)?
    };
    let folder = Path::new(&message.folder);
    message.has = things(&state.data, folder, claude_settings_file().as_deref());
    // A council is decided by the model the chat is with, and stays where that one is.
    let chat_with = message
        .model
        .clone()
        .or_else(|| settings.default_model.clone());
    let done = fitting::done_jobs(&state.data, chat_with.as_deref().unwrap_or_default());
    message.has.extend(done);
    state.conductor.chatting_with(chat_with);
    // And whether a flow that searches the web can, on each of its steps.
    let other = stand_in(settings, claude);
    let searches = reach::search_of(&state.data).is_some();
    state.conductor.searching(searches, other);
    Ok(())
}

/// What whoever answers a message is started with: the token saver, and the tools for working
/// with flows, pages and apps.
async fn equip(
    state: &App,
    claude: &ClaudeCli,
    settings: &Settings,
    message: &mut ChatMessage,
) -> Answer<()> {
    // Hooks are Claude Code's; the others have none.
    let by_claude = split_model(message.model.as_deref()).provider == Provider::Claude;
    message.hooked = match by_claude {
        true => saver_hooked(state, claude).await,
        false => None,
    };
    // What the person has right now, so that a step is not put on a model that is not there.
    let mut offered = offered_now(settings, claude, &state.models, &state.lists).await?;
    offered.resting = state.runs.at_their_limit();
    state.conductor.offer(offered);
    state.reach.get_ready(message.apps_off);
    // Claude Code reaches the tools through the local connector; Gemini and Codex ask for them
    // in words. They ask in the chat before a flow is let do more than the person has allowed,
    // and say there what a long search or install is doing.
    let all = state.conductor.toolbox_telling(
        PathBuf::from(&message.folder),
        message.hooked.clone(),
        state.chat.asker(),
        state.chat.teller(),
    );
    let tools = in_front(all, message);
    // For Claude Code only, but given whoever is asked first: a Claude model may take over.
    if let Some(bridge) = &state.bridge {
        bridge.serve(tools.clone());
        message.mcp_config = Some(bridge.config());
    }
    message.toolbox = Some(tools);
    Ok(())
}

/// The person has begun to write: what will answer starts now, so that it answers sooner. What
/// goes wrong is said when the message is sent.
#[tauri::command]
pub async fn chat_ahead(state: State<'_, App>, mut message: ChatMessage) -> Answer<()> {
    let provider = split_model(message.model.as_deref()).provider;
    // Only these two can wait for a message.
    let waits = matches!(provider, Provider::Claude | Provider::Codex);
    if !waits || state.chat.is_open() || state.installing.busy() {
        return Ok(());
    }
    let (claude, settings) = (claude_for_run(&state.data), Settings::load(&state.data));
    equip(&state, &claude, &settings, &mut message).await?;
    let chat = chat_for(&state.data, &settings, claude);
    state.chat.ahead(message, &chat).await;
    Ok(())
}

/// Who takes over in the chat when its model stops: the other models the person has connected,
/// as the settings rank them.
struct Takeover<'a> {
    state: &'a App,
    settings: Settings,
}

impl Standby for Takeover<'_> {
    async fn others(&self) -> Vec<chooser::Candidate> {
        let claude = claude_for_run(&self.state.data);
        let found = connected(self.state, &self.settings, &claude)
            .await
            .unwrap_or_default();
        chooser::ranked(&found, Job::TakeOver, &Wishes::of(&self.settings))
    }

    async fn check(&self, one: &chooser::Candidate, tools: bool, approved: bool) -> Answer<()> {
        self.state
            .runs
            .at_their_limit()
            .verify(one, tools, approved)
            .await
            .map(|_| ())
    }

    async fn shorter(&self, model: &str, text: &str) -> Option<String> {
        let claude = claude_for_run(&self.state.data);
        let engine = engine_for(&self.state.data, &self.settings, claude);
        carry::shorter(&engine, model, &self.state.data, text).await
    }

    fn by_itself(&self) -> bool {
        self.settings.switch_models
    }
}

/// What installing a program would do here, to read before it is done.
#[tauri::command]
pub fn install_plan(kind: flow_app::install::Kind) -> flow_app::install::Plan {
    flow_app::install::plan(
        kind,
        flow_app::install::Os::current(),
        flow_app::install::Have::now(),
    )
}

/// Installs one of the programs Noon works with, as the plan said. What
/// it prints arrives as events, one line at a time. Nothing but the kind comes
/// from the window: what runs is chosen here.
#[tauri::command]
pub async fn install_run(
    app: AppHandle,
    state: State<'_, App>,
    kind: flow_app::install::Kind,
) -> Answer<()> {
    use flow_app::install::{found, run, Have, Os};
    let (stop, _running) = state.installing.begin()?;
    run(
        kind,
        Os::current(),
        Have::now(),
        install_lines(app, kind),
        stop,
    )
    .await?;
    match found(kind) {
        Some(_) => Ok(()),
        None => {
            Err("It finished, but Noon cannot find it yet. Close Noon and open it again.".into())
        }
    }
}

fn install_lines(app: AppHandle, kind: flow_app::install::Kind) -> flow_app::install::Lines {
    Arc::new(move |line| {
        // A closed window is not a reason to stop installing.
        let _ = app.emit(
            INSTALL_EVENT,
            serde_json::json!({ "kind": kind, "line": line }),
        );
    })
}

/// The command line programs that are here, each with its version and its maker's newest.
#[tauri::command]
pub async fn program_versions(state: State<'_, App>) -> Answer<Vec<update::Program>> {
    let settings = Settings::load(&state.data);
    tauri::async_runtime::spawn_blocking(move || update::programs(&settings))
        .await
        .map_err(say)
}

/// The last versions of one of them, the newest first.
#[tauri::command]
pub async fn program_releases(
    state: State<'_, App>,
    kind: flow_app::install::Kind,
) -> Answer<Vec<update::Release>> {
    let settings = Settings::load(&state.data);
    tauri::async_runtime::spawn_blocking(move || update::others(&settings, kind))
        .await
        .map_err(say)?
}

/// Brings one of them to a version, or to the newest. What it prints arrives as the lines of
/// an install do, and `install_stop` stops it.
#[tauri::command]
pub async fn program_update(
    app: AppHandle,
    state: State<'_, App>,
    kind: flow_app::install::Kind,
    version: Option<String>,
) -> Answer<String> {
    // A program cannot be replaced safely while it works.
    if state.runs.going() || state.chat.is_open() {
        return Err("A chat or a flow is at work. Wait until it is done, then update.".into());
    }
    let (stop, _running) = state.installing.begin()?;
    state.chat.rest().await;
    let settings = Settings::load(&state.data);
    let done = update::update(&settings, kind, version, install_lines(app, kind), stop).await;
    // Another version offers other models.
    state.lists.clear();
    state.conductor.forget_catalog();
    done
}

/// Stops the install that is running.
#[tauri::command]
pub fn install_stop(state: State<'_, App>) -> bool {
    state.installing.stop()
}

/// Opens the download page of a program that cannot be installed from here.
/// The page comes from the plan, never from the window.
#[tauri::command]
pub fn install_page(app: AppHandle, kind: flow_app::install::Kind) -> Answer<()> {
    let plan = flow_app::install::plan(
        kind,
        flow_app::install::Os::current(),
        flow_app::install::Have::now(),
    );
    let page = plan.page.ok_or("This one has no download page.")?;
    app.opener().open_url(page, None::<&str>).map_err(say)
}

/// Opens the resolved CLI in a terminal for interactive setup.
#[tauri::command]
pub async fn install_sign_in(state: State<'_, App>, kind: flow_app::install::Kind) -> Answer<()> {
    use flow_app::install::{sign_in_terminal, Os};
    state.chat.rest().await;
    let (provider, _) = update::program(kind)?;
    let program = Settings::load(&state.data).resolve_program(provider)?.path;
    let (shell, args) = sign_in_terminal(kind, Os::current(), &program.to_string_lossy())
        .ok_or("Open a terminal and run the program once to sign in.")?;
    std::process::Command::new(shell)
        .args(args)
        .spawn()
        .map(|_| ())
        .map_err(say)
}

/// Turns Remote Control on for the conversation. It returns when it is off
/// again; what happens meanwhile arrives as events.
#[tauri::command]
pub async fn chat_remote_on(
    app: AppHandle,
    state: State<'_, App>,
    mut message: ChatMessage,
) -> Answer<()> {
    let claude = claude(&state.data)?;
    let settings = Settings::load(&state.data);
    inform(&state, &claude, &settings, &mut message).await?;
    equip(&state, &claude, &settings, &mut message).await?;
    let chat = chat_for(&state.data, &settings, claude);
    state
        .chat
        .remote(message, &chat, chat_events(app))
        .await
        .map_err(say)
}

#[tauri::command]
pub fn chat_remote_off(state: State<'_, App>) -> bool {
    state.chat.remote_off()
}

fn chat_events(app: AppHandle) -> impl FnMut(ChatUpdate) + Send {
    move |update| {
        // A closed window is not a reason to stop; Stop is.
        let _ = app.emit(CHAT_EVENT, update);
    }
}

#[tauri::command]
pub async fn review_assignments(
    state: State<'_, App>,
    folder: String,
    file: String,
    base: Option<Flow>,
) -> Answer<flow_app::FlowReview> {
    if !state.conductor.has_catalog() {
        let settings = Settings::load(&state.data);
        let claude = claude_for_run(&state.data);
        let mut offered = offered_now(&settings, &claude, &state.models, &state.lists).await?;
        offered.resting = state.runs.at_their_limit();
        state.conductor.offer(offered);
    }
    let folder = PathBuf::from(folder);
    state
        .conductor
        .review_checked(&folder, &file, base.as_ref())
        .await
}

#[tauri::command]
pub async fn install_assignment(
    state: State<'_, App>,
    folder: String,
    file: String,
    base: Option<Flow>,
    selected: flow_app::Assignment,
) -> Answer<()> {
    state
        .conductor
        .install_assignment(&PathBuf::from(folder), &file, base.as_ref(), selected)
        .await
}

/// The flow in a file Claude wrote in the chat, if it may replace the open one.
/// What the flow is allowed to do and may spend stay as the person set them.
#[tauri::command]
pub async fn flow_from_answer(
    state: State<'_, App>,
    file: String,
    base: Flow,
    folder: String,
    browser: bool,
) -> Answer<Flow> {
    let folder = PathBuf::from(folder);
    let flow = changed_flow(&file, &base, &folder, &available_skills(&folder), browser)?;
    let flow = state
        .conductor
        .review_flow(&folder, flow, Some(&base))?
        .ready()?;
    // A model of another provider that the provider does not offer would fail the
    // step it is on. Only providers the flow names are asked for their list, so
    // most changes reach no network.
    let named = providers_named(&flow);
    if named.is_empty() {
        return Ok(flow);
    }
    let settings = Settings::load(&state.data);
    let ready: Vec<_> = ready_for_plans(&settings, &statuses_now(&settings))
        .into_iter()
        .filter(|note| named.contains(&note.id))
        .collect();
    let providers = {
        let settings = settings.clone();
        tauri::async_runtime::spawn_blocking(move || {
            with_catalogs(ready, |provider| catalog_of(&settings, &Keychain, provider))
        })
        .await
        .map_err(say)?
    };
    let wrong = newly_unlisted(&flow, &base, &providers);
    if wrong.is_empty() {
        return Ok(flow);
    }
    Err(wrong
        .iter()
        .map(Unlisted::problem)
        .collect::<Vec<_>>()
        .join(" "))
}

/// Opens a page on claude.ai, such as the one of a Remote Control session.
/// Nothing else.
#[tauri::command]
pub fn open_claude_link(app: AppHandle, url: String) -> Answer<()> {
    if !is_claude_link(&url) {
        return Err("Noon opens only pages on claude.ai.".into());
    }
    app.opener().open_url(url, None::<&str>).map_err(say)
}

/// The person's yes to a plan written into an answer, where no card asked: its flow is
/// saved, as it is when a card is approved.
#[tauri::command(async)]
pub fn chat_approve_plan(state: State<'_, App>, folder: String, file: String) -> Answer<String> {
    let tools = state.conductor.toolbox(PathBuf::from(folder), None);
    let saved = tools.save_plan(&file);
    saved.unwrap_or_else(|| Err("Flows cannot be saved from here.".into()))
}

#[tauri::command]
pub fn chat_answer(state: State<'_, App>, id: String, allow: bool, always: bool) -> bool {
    state.chat.answer(&id, allow, always)
}

/// Sends a suggested flow back with what the person wants changed.
#[tauri::command]
pub fn chat_revise(state: State<'_, App>, id: String, words: String) -> bool {
    state.chat.revise(&id, &words)
}

/// The flows a chat wrote or ran that there is to share.
#[tauri::command(async)]
pub fn chat_flows(state: State<'_, App>, chat: String, folder: String) -> Vec<SavedFlow> {
    let library = Library::new(&state.data);
    state.chat.flows(&chat, &library, Path::new(&folder))
}

/// Forgets what Noon kept of these chats. The models' own conversations are theirs.
#[tauri::command(async)]
pub fn chat_forget(state: State<'_, App>, chats: Vec<String>) {
    for chat in &chats {
        state.chat.forget(chat);
        state.reach.forget(chat);
    }
}

#[tauri::command]
pub fn chat_stop(state: State<'_, App>) -> bool {
    // What the model started is not left running, and spending, behind its back.
    state.conductor.stop_all();
    let reach = state.reach.clone();
    tauri::async_runtime::spawn(async move { reach.stop().await });
    state.chat.stop()
}

/// The person wrote a message while the model works. It must not wait for what they are shown.
#[tauri::command]
pub fn chat_wrote(state: State<'_, App>) {
    state.reach.wrote();
}

#[tauri::command]
pub async fn folder_list(folder: String, path: String) -> Answer<Vec<Entry>> {
    list_folder(Path::new(&folder), &path).map_err(say)
}

/// Makes a folder to work in and says where it is.
#[tauri::command]
pub async fn folder_new(parent: String, name: String) -> Answer<String> {
    let made = make_folder(Path::new(&parent), &name).map_err(say)?;
    Ok(made.display().to_string())
}

/// Looks a tool up in the official registry of MCP servers. Only the words the
/// person typed leave the computer.
#[tauri::command]
pub async fn connector_find(query: String) -> Answer<Vec<flow_app::registry::Found>> {
    tauri::async_runtime::spawn_blocking(move || flow_app::registry::search(&query))
        .await
        .map_err(say)?
}

fn provider_named(id: &str) -> Answer<Provider> {
    Provider::from_id(id).ok_or_else(|| format!("{id} is not a provider Noon knows."))
}

/// Where each provider is and whether it has a key. A key is never in it.
#[tauri::command(async)]
pub fn provider_status(state: State<'_, App>, inspect: Option<bool>) -> Vec<ProviderStatus> {
    let mut statuses = statuses_now(&Settings::load(&state.data));
    if inspect.unwrap_or(false) {
        flow_app::providers::inspect_programs(&mut statuses);
    }
    statuses
}

/// Keeps a key in the system keychain. It does not come back. It replaces the key of the
/// account in use, or makes the first account.
#[tauri::command]
pub fn provider_key_save(state: State<'_, App>, provider: String, key: String) -> Answer<()> {
    state.runs.at_their_limit().clear_checks();
    state.lists.clear();
    state.conductor.forget_catalog();
    ProviderAccounts::new(&state.data).save_in_use(&Keychain, provider_named(&provider)?, &key)
}

/// Forgets the key of the account in use; the next account, if there is one, takes over.
#[tauri::command]
pub fn provider_key_clear(state: State<'_, App>, provider: String) -> Answer<()> {
    state.runs.at_their_limit().clear_checks();
    state.lists.clear();
    state.conductor.forget_catalog();
    ProviderAccounts::new(&state.data).clear_in_use(&Keychain, provider_named(&provider)?)
}

/// The accounts of one company that sells its models by key. No key is in it.
#[derive(Serialize)]
pub struct ProviderAccountsView {
    provider: String,
    active: Option<String>,
    accounts: Vec<ProviderAccount>,
}

/// The accounts of every provider that takes a key, with the one in use marked.
#[tauri::command]
pub fn provider_accounts_list(state: State<'_, App>) -> Vec<ProviderAccountsView> {
    let books = ProviderAccounts::new(&state.data);
    providers::all(&Settings::load(&state.data))
        .into_iter()
        .filter(|provider| provider.needs_key())
        .map(|provider| {
            let book = books.book(&Keychain, provider);
            ProviderAccountsView {
                provider: provider.id().into(),
                active: book.active,
                accounts: book.accounts,
            }
        })
        .collect()
}

/// Adds an account with its key. The first one is put in use; later ones wait to be chosen.
#[tauri::command]
pub fn provider_account_add(
    state: State<'_, App>,
    provider: String,
    name: String,
    key: String,
) -> Answer<ProviderAccount> {
    state.runs.at_their_limit().clear_checks();
    state.lists.clear();
    state.conductor.forget_catalog();
    ProviderAccounts::new(&state.data).add(&Keychain, provider_named(&provider)?, &name, &key)
}

/// Makes an account the one whose key is used from now on.
#[tauri::command]
pub fn provider_account_use(state: State<'_, App>, provider: String, id: String) -> Answer<()> {
    state.runs.at_their_limit().clear_checks();
    state.lists.clear();
    state.conductor.forget_catalog();
    ProviderAccounts::new(&state.data).use_account(&Keychain, provider_named(&provider)?, &id)
}

#[tauri::command]
pub fn provider_account_remove(state: State<'_, App>, provider: String, id: String) -> Answer<()> {
    state.runs.at_their_limit().clear_checks();
    state.lists.clear();
    state.conductor.forget_catalog();
    ProviderAccounts::new(&state.data).remove(&Keychain, provider_named(&provider)?, &id)
}

/// Makes a typed address ready to keep, or says what is wrong with it.
#[tauri::command]
pub fn provider_address_check(provider: String, address: String) -> Answer<String> {
    clean_address(provider_named(&provider)?, &address)
}

/// Review local options without opening the received project or granting access.
#[tauri::command]
pub async fn import_routes(
    state: State<'_, App>,
    cards: Vec<flow_core::AgentNode>,
    tools: bool,
) -> Answer<Vec<Option<flow_app::routing::Suggestion>>> {
    if cards.len() > 256 {
        return Err("Review up to 256 locked cards at a time.".into());
    }
    let others = flow_app::others_now(
        state.data.clone(),
        None,
        true,
        state.models.clone(),
        state.lists.clone(),
    );
    Ok(flow_app::routing::suggestions(cards, tools, others, state.runs.at_their_limit()).await)
}

/// The models a provider offers, from the address saved in Settings.
#[tauri::command]
pub async fn provider_models(state: State<'_, App>, provider: String) -> Answer<Vec<String>> {
    let provider = provider_named(&provider)?;
    let settings = Settings::load(&state.data);
    tauri::async_runtime::spawn_blocking(move || models_of(&settings, &Keychain, provider))
        .await
        .map_err(say)?
}

/// How much of its limits the account of a program has used. No model is asked.
#[tauri::command]
pub async fn account_usage(state: State<'_, App>, provider: String) -> Answer<flow_runner::Usage> {
    let provider = provider_named(&provider)?;
    state.runs.at_their_limit().usage(provider).await
}

/// The models a provider offers, each with its price, whether it is free and
/// whether it takes tools, for the search on the canvas. Keys stay on this side.
#[tauri::command]
pub async fn provider_catalog(
    state: State<'_, App>,
    provider: String,
) -> Answer<Vec<flow_app::providers::ModelInfo>> {
    let provider = provider_named(&provider)?;
    // Asking a program starts it, and one that runs cannot be replaced.
    if provider.reach() == flow_runner::Reach::Program && state.installing.busy() {
        return Err("A program is being updated. Its models are read after that.".into());
    }
    let settings = Settings::load(&state.data);
    tauri::async_runtime::spawn_blocking(move || catalog_of(&settings, &Keychain, provider))
        .await
        .map_err(say)?
}

/// Asks a model to use a small tool, so that a person learns before a flow does
/// whether it can act on this computer.
#[tauri::command]
pub async fn provider_test(
    state: State<'_, App>,
    provider: String,
    model: String,
) -> Answer<Tested> {
    let provider = provider_named(&provider)?;
    let settings = Settings::load(&state.data);
    tauri::async_runtime::spawn_blocking(move || test_of(&settings, &Keychain, provider, &model))
        .await
        .map_err(say)?
}

/// Reads a connector the way people paste it. Its keys come back with it: they
/// are what the person has just typed.
#[tauri::command]
pub fn connector_read(text: String) -> Answer<Vec<Pasted>> {
    parse_connector(&text).map_err(say)
}

/// A connector Claude Code already has. The values of its keys stay here.
#[derive(Serialize)]
pub struct KnownConnector {
    name: String,
    config: serde_json::Value,
    /// The keys Claude Code holds for it, by name.
    copied: Vec<String>,
}

fn known_to_claude(folder: &str) -> Vec<Pasted> {
    claude_settings_file()
        .map(|file| read_claude_servers(&file, Path::new(folder)))
        .unwrap_or_default()
}

#[tauri::command(async)]
pub fn connectors_of_claude(folder: String) -> Vec<KnownConnector> {
    known_to_claude(&folder)
        .into_iter()
        .map(|found| KnownConnector {
            copied: found
                .secrets
                .into_iter()
                .map(|secret| secret.name)
                .collect(),
            name: found.name,
            config: found.config,
        })
        .collect()
}

/// Puts the keys of a connector that is being added into the system keychain.
/// Adding it is also the person's word that it may be started.
#[tauri::command(async)]
pub fn connector_keep(state: State<'_, App>, draft: Draft, folder: String) -> Answer<()> {
    keep_connector(&Keychain, &draft, &known_to_claude(&folder))?;
    // So that a flow written later can use it by name.
    Added::new(&state.data).add(&draft.name, &draft.config)?;
    Trusted::new(&state.data).add(&draft.config, Path::new(&folder))
}

/// Starts a connector through Claude Code to see whether it answers. Nothing is
/// sent to Claude, so it costs nothing.
#[tauri::command]
pub async fn connector_test(state: State<'_, App>, draft: Draft, folder: String) -> Answer<String> {
    Trusted::new(&state.data).add(&draft.config, Path::new(&folder))?;
    let config = filled_connector(&Keychain, &draft, &known_to_claude(&folder));
    claude(&state.data)?
        .check_server(&draft.name, &config, Path::new(&folder))
        .await
        .map_err(say)
}

#[derive(Serialize)]
pub struct ConnectorStatus {
    /// What Claude Code says, or `missing-key` or `unchecked`.
    status: String,
    /// The names of the keys that are nowhere to be found.
    missing: Vec<String>,
}

/// Whether a connector of the flow would answer. Its program is started only
/// when the person has approved it, or does so now with `approve`.
#[tauri::command]
pub async fn connector_status(
    state: State<'_, App>,
    name: String,
    config: serde_json::Value,
    folder: String,
    approve: bool,
) -> Answer<ConnectorStatus> {
    // One of the apps Noon used to have: nothing to start.
    if is_removed_app(&config) {
        return Ok(ConnectorStatus {
            status: "app-removed".into(),
            missing: Vec::new(),
        });
    }
    let folder = Path::new(&folder);
    let trusted = Trusted::new(&state.data);
    if approve {
        trusted.add(&config, folder)?;
    }
    let env = |name: &str| std::env::var(name).ok();
    let (status, missing) = match readiness(&Keychain, &trusted, &config, folder, env) {
        Readiness::MissingKey(missing) => ("missing-key".to_string(), missing),
        Readiness::Unchecked => ("unchecked".to_string(), Vec::new()),
        Readiness::Check(filled) => {
            let cli = claude(&state.data)?;
            let status = cli.check_server(&name, &filled, folder).await;
            (status.map_err(say)?, Vec::new())
        }
    };
    Ok(ConnectorStatus { status, missing })
}
