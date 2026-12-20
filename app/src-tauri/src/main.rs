#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod commands;
mod launch;
mod startup;
mod voice;

use std::path::PathBuf;
use std::process::ExitCode;
use std::sync::{Arc, OnceLock};
use std::time::Duration;

use flow_app::chooser::Lists;
use flow_app::{data_dir, others_now, run_scheduled, Chat, ModelList, Planner, RunStatus, Runs};
use tauri::Manager;

use crate::commands::App;

/// `schedule run <id> --data <dir>`: how the system's scheduler starts the app
/// to run a flow, with no window.
fn scheduled_run() -> Option<ExitCode> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let words: Vec<&str> = args.iter().map(String::as_str).collect();
    let (id, data) = match words.as_slice() {
        ["schedule", "run", id] => (*id, data_dir()),
        ["schedule", "run", id, "--data", data] => (*id, PathBuf::from(data)),
        _ => return None,
    };
    let Ok(runtime) = tokio::runtime::Runtime::new() else {
        return Some(ExitCode::FAILURE);
    };
    let record = runtime.block_on(run_scheduled(&data, id, true));
    Some(
        match record.is_ok_and(|record| record.status == RunStatus::Succeeded) {
            true => ExitCode::SUCCESS,
            false => ExitCode::FAILURE,
        },
    )
}

/// `tool-mcp --dir <folder> --run <line> --name <name>`: how a step is given a
/// tool, when Claude Code starts this program as one of its connectors.
fn tool_mcp() -> Option<ExitCode> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let (first, rest) = args.split_first()?;
    if first != "tool-mcp" {
        return None;
    }
    Some(match flow_app::tools::run_tool_mcp(rest) {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("tool-mcp: {e}");
            ExitCode::FAILURE
        }
    })
}

fn main() -> ExitCode {
    if let Some(code) = tool_mcp() {
        return code;
    }
    if let Some(code) = scheduled_run() {
        return code;
    }
    let data = data_dir();
    // What Claude Code and the providers offer, asked for once and shared.
    let models = Arc::new(ModelList::default());
    let lists: Arc<Lists> = Arc::default();
    // A step whose model is at its limit goes on with another.
    let others = others_now(data.clone(), None, true, models.clone(), lists.clone());
    let runs = Runs::default().standing_by(others);
    // Made first, so that each check sees the data folder as the last run left it.
    let checks = startup::checks(&data);
    let window = Arc::new(OnceLock::new());
    commands::watch_folders(runs.clone(), data.clone());
    let conductor = commands::conductor_for(data.clone(), runs.clone(), window.clone());
    // The connector for Claude Code. If it cannot start, the rest of the app is unaffected.
    let bridge = tauri::async_runtime::block_on(flow_app::Bridge::start())
        .map_err(|e| eprintln!("the flow tools for Claude Code could not start: {e}"))
        .ok();
    let built = tauri::Builder::default()
        .manage(launch::Launch::now())
        .setup(move |app| {
            let _ = window.set(app.handle().clone());
            launch::start_checks(app.handle(), checks);
            let handle = app.handle().clone();
            std::thread::spawn(move || {
                std::thread::sleep(launch::MOST);
                launch::open_main(&handle);
            });
            Ok(())
        })
        // What the checks found so far is drawn once the launch window can draw.
        .on_page_load(|webview, payload| {
            let loaded = payload.event() == tauri::webview::PageLoadEvent::Finished;
            if loaded && webview.label() == launch::SPLASH {
                launch::show(webview.app_handle());
            }
        })
        // Closing the launch window while it is all there is means: do not start.
        .on_window_event(|window, event| {
            let closing = matches!(event, tauri::WindowEvent::CloseRequested { .. });
            if closing
                && window.label() == launch::SPLASH
                && !window.state::<launch::Launch>().opened()
            {
                window.app_handle().exit(0);
            }
        })
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_notification::init())
        // Used from Rust only, so it need not watch the page for links.
        .plugin(
            tauri_plugin_opener::Builder::new()
                .open_js_links_on_click(false)
                .build(),
        )
        .manage(App {
            models,
            lists,
            runs,
            planner: Planner::default(),
            chat: Chat::keeping(data.join("chats")),
            installing: flow_app::install::Installing::default(),
            data,
            conductor,
            bridge,
        })
        .invoke_handler(tauri::generate_handler![
            launch::app_ready,
            commands::default_folder,
            commands::jobs_list,
            commands::job_stop,
            commands::jobs_as_flow,
            commands::flow_works_offline,
            commands::mission_get,
            commands::pack_flow,
            commands::save_pack,
            commands::brought_files,
            commands::receive_flow,
            voice::voice_typing,
            commands::chat_send,
            commands::chat_answer,
            commands::chat_approve_plan,
            commands::chat_revise,
            commands::chat_stop,
            commands::chat_forget,
            commands::chat_flows,
            commands::chat_remote_on,
            commands::chat_remote_off,
            commands::flow_from_answer,
            commands::open_claude_link,
            commands::folder_list,
            commands::folder_new,
            commands::settings_get,
            commands::settings_save,
            commands::claude_check,
            commands::reading_models,
            commands::claude_models,
            commands::skill_reader_now,
            commands::find_step_skills,
            commands::find_step_tools,
            commands::flow_tools,
            commands::tool_install,
            commands::tool_env_save,
            commands::saver_ready,
            commands::saver_prepare,
            commands::saver_remove,
            commands::examples,
            commands::recovery_load,
            commands::recovery_save,
            commands::recovery_clear,
            commands::open_flow,
            commands::parse_flow,
            commands::n8n_read,
            commands::n8n_read_text,
            commands::flow_markdown,
            commands::save_flow,
            commands::favorites_list,
            commands::library_list,
            commands::library_forget,
            commands::flow_expand,
            commands::favorite_add,
            commands::favorite_open,
            commands::favorite_remove,
            commands::styles_list,
            commands::styles_add,
            commands::style_remove,
            commands::check_flow,
            commands::describe_flow,
            commands::start_run,
            commands::answer_checkpoint,
            commands::stop_run,
            commands::choose_limit,
            commands::accounts_list,
            commands::account_add,
            commands::account_remove,
            commands::account_check,
            commands::account_sign_in,
            commands::history_list,
            commands::history_load,
            commands::history_clear,
            commands::history_delete,
            commands::history_edit,
            commands::save_answer,
            commands::open_data_folder,
            commands::artifact_read,
            commands::artifact_open,
            commands::artifact_save_copy,
            commands::schedule_list,
            commands::schedule_add,
            commands::schedule_remove,
            commands::trigger_list,
            commands::trigger_add,
            commands::trigger_remove,
            commands::github_token_state,
            commands::save_github_token,
            commands::github_account,
            commands::github_publish,
            commands::open_token_page,
            commands::search_key_state,
            commands::search_key_save,
            commands::open_search_key_page,
            commands::open_github_link,
            commands::search_skills,
            commands::repo_skills,
            commands::review_skills,
            commands::install_skills,
            commands::installed_skills,
            commands::remove_skill,
            commands::skill_choices,
            commands::create_propose,
            commands::n8n_plan,
            commands::create_cancel,
            commands::create_search_again,
            commands::create_approve,
            commands::connector_read,
            commands::connector_find,
            commands::provider_status,
            commands::provider_key_save,
            commands::provider_key_clear,
            commands::provider_accounts_list,
            commands::provider_account_add,
            commands::provider_account_use,
            commands::provider_account_remove,
            commands::provider_address_check,
            commands::provider_models,
            commands::provider_catalog,
            commands::install_plan,
            commands::install_run,
            commands::install_stop,
            commands::install_page,
            commands::install_sign_in,
            commands::provider_test,
            commands::connectors_of_claude,
            commands::connector_keep,
            commands::connector_test,
            commands::connector_status,
        ])
        .build(tauri::generate_context!());
    let app = match built {
        Ok(app) => app,
        Err(e) => {
            eprintln!("the window could not be opened: {e}");
            return ExitCode::FAILURE;
        }
    };
    app.run(|handle, event| {
        // Calls to Claude would outlive the window and go on spending.
        if !matches!(event, tauri::RunEvent::Exit) {
            return;
        }
        let state = handle.state::<App>();
        let runs = state.runs.stop_all();
        state.conductor.stop_all();
        // And one kept for Remote Control could still be reached.
        state.chat.close();
        if runs > 0 {
            std::thread::sleep(Duration::from_millis(500));
        }
        for _ in 0..40 {
            if !state.chat.is_open() {
                break;
            }
            std::thread::sleep(Duration::from_millis(50));
        }
    });
    ExitCode::SUCCESS
}
