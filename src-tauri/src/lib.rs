pub mod agents;
pub mod app_supervisor;
pub mod cli_signin;
pub mod command_routing;
pub mod commands;
pub mod connections;
pub mod gate;
pub mod handoffs;
pub mod profiles;
pub mod process_tree;
pub mod project_match;
pub mod pty;
pub mod session_room;
pub mod supervisor;
pub mod window_state;

use commands::agents::{agent_backends, agent_create, agent_list, agent_models, agent_remove, agent_set_orchestrator, agent_signed_in, agent_start, agent_update};
use commands::skills::{skill_list, skill_save};
use commands::analytics::{get_analytics, get_analytics_work};
use commands::audit_log::{audit_log_read, audit_log_repair};
use commands::handoffs::{handoff_cancel, handoff_list, handoff_read, handoff_retry};
use commands::profiles::{profile_create, profile_github_status, profile_list, profile_select, profile_sign_in, profile_sign_in_open, profile_sign_in_read, profile_sign_in_submit, profile_tool_status};
use commands::pull_requests::{repo_pull_request, repo_pull_requests, repo_pull_request_create};
use commands::connections::{
    connection_add, connection_allow, connection_disallow, connection_list, connection_refresh, connection_remove, connection_secret_exists, connection_secret_remove, connection_secret_set, connection_secret_unlock,
    connection_set_strict, connection_strict, connection_tools, ConnectionsState,
};
use commands::dialog::{notify_owner, pick_folder, set_unsaved_work};
use commands::diagnostics::{diagnostics_export, diagnostics_report};
use commands::gate::{approval_why, gate_overview, gate_rule_remove};
use commands::fs::{fs_list, fs_read, fs_read_image, fs_read_office, fs_read_pdf, fs_write};
use commands::fs_ops::{fs_create, fs_delete, fs_rename};
use commands::fs_search::{fs_find, fs_search};
use commands::repo_map::{map_files, map_imports, map_save_png};
use commands::git::{git_branch_create, git_commit, git_discard, git_history, git_push, git_stage, git_worktree_add, git_worktree_prune, git_worktree_remove, git_worktree_states, git_unstage, git_diff, git_review_changes, git_review_diff, git_status, git_worktrees};
use commands::git_watch::{git_unwatch, git_watch, GitWatchState, Watchers};
use commands::intelligence::{get_capabilities, get_contract_atlas, get_evidence, get_freshness};
use commands::projects::{get_approvals, get_projects, get_work_orders};
use commands::project_write::project_add;
use commands::sessions::{
    session_answer, session_dispatch, session_end, session_interrupt, session_list, session_replay, session_resume, session_send, session_start, session_watch, SessionsState,
    thread_attach, thread_create, thread_delete, thread_events, thread_list, thread_members, thread_send,
};
use commands::status::{get_adapters, get_status};
use commands::timeline::get_timeline;
use commands::verified_run::{
    verified_run_approve, verified_run_capabilities, verified_run_list, verified_run_marker,
    verified_run_promote, verified_run_show, verified_run_start,
};
use commands::work_orders::get_work_order_graph;
use commands::board_write::{board_capabilities, board_change, board_pending, board_recover, board_transition};
use pty::commands::{pty_ack, pty_kill, pty_resize, pty_spawn, pty_write, PtyState};
use pty::session::PtyManager;
use tauri::Manager;

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    // A crash in release leaves its reason in the log, not only on a console nobody sees.
    let default_hook = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        log::error!("the app panicked: {info}");
        default_hook(info);
    }));
    tauri::Builder::default()
        // a second launch brings the first window forward instead of opening a window whose sessions cannot start
        .plugin(tauri_plugin_single_instance::init(|app, _args, _cwd| {
            if let Some(window) = app.get_webview_window("main") {
                let _ = window.unminimize();
                let _ = window.show();
                let _ = window.set_focus();
            }
        }))
        .manage(PtyState(PtyManager::new()))
        .manage(GitWatchState(std::sync::Arc::new(Watchers::new())))
        .manage(SessionsState::new())
        .manage(ConnectionsState::new())
        .manage(commands::dialog::UnsavedWork::default())
        .on_window_event(|window, event| {
            // Closing with unsaved text in the editor asks first.
            if let tauri::WindowEvent::CloseRequested { api, .. } = event {
                commands::dialog::guard_close(window, api);
                // where the window is now, for the next start (a close the owner cancels leaves it just as true)
                if let Ok(dir) = window.app_handle().path().app_data_dir() {
                    window_state::remember(window, &dir);
                }
            }
            // Closing the window ends every terminal and every repository watcher; nothing is left running behind it.
            if let tauri::WindowEvent::Destroyed = event {
                window.state::<PtyState>().0.kill_all();
                window.state::<GitWatchState>().0.stop_all();
                // ... and every agent session's process: the log keeps the sessions, and the next start finds them suspended.
                window.state::<SessionsState>().stop();
            }
        })
        .on_page_load(|webview, payload| {
            // A page that starts loading has dropped its terminals' and watchers' channels and ids; end what it opened.
            if let tauri::webview::PageLoadEvent::Started = payload.event() {
                webview.state::<PtyState>().0.kill_owned_by(webview.label());
                webview.state::<GitWatchState>().0.stop_owned_by(webview.label());
                webview.state::<SessionsState>().stop_watch();
            }
        })
        .plugin(tauri_plugin_notification::init())
        .setup(|app| {
            // The log is a file in release builds too (up to three files of 2 MB), and a console line as well when developing.
            let mut log = tauri_plugin_log::Builder::default()
                .level(log::LevelFilter::Info)
                .max_file_size(2_000_000)
                .rotation_strategy(tauri_plugin_log::RotationStrategy::KeepSome(3))
                .clear_targets()
                .target(tauri_plugin_log::Target::new(tauri_plugin_log::TargetKind::LogDir { file_name: Some(commands::diagnostics::LOG_NAME.into()) }));
            if cfg!(debug_assertions) {
                log = log.target(tauri_plugin_log::Target::new(tauri_plugin_log::TargetKind::Stdout));
            }
            app.handle().plugin(log.build())?;
            if let (Ok(dir), Some(window)) = (app.path().app_data_dir(), app.get_webview_window("main")) {
                window_state::restore(&window, &dir);
            }
            app.state::<SessionsState>().start(app.handle());
            // after the sessions: the connections read the agents from the supervisor
            app.state::<ConnectionsState>().start(app.handle(), &app.state::<SessionsState>());
            if let (Ok(dir), Some(keychain)) = (app.path().app_data_dir(), app.state::<ConnectionsState>().keychain()) {
                if let Err(why) = profiles::install(&dir, keychain) {
                    log::error!("account profiles are unavailable: {why}");
                }
            }
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            get_status,
            get_analytics,
            get_analytics_work,
            get_adapters,
            get_projects,
            project_add,
            get_work_orders,
            get_work_order_graph,
            board_transition,
            board_change,
            board_pending,
            board_recover,
            board_capabilities,
            get_timeline,
            audit_log_read,
            audit_log_repair,
            get_approvals,
            get_capabilities,
            get_freshness,
            get_evidence,
            get_contract_atlas,
            pty_spawn,
            pty_write,
            pty_resize,
            pty_ack,
            pty_kill,
            git_status,
            git_diff,
            git_stage,
            git_unstage,
            git_discard,
            git_commit,
            git_branch_create,
            git_history,
            git_push,
            git_worktree_add,
            git_worktree_remove,
            git_worktree_prune,
            git_worktree_states,
            git_worktrees,
            git_review_changes,
            git_review_diff,
            git_watch,
            git_unwatch,
            pick_folder,
            gate_overview,
            gate_rule_remove,
            approval_why,
            notify_owner,
            set_unsaved_work,
            diagnostics_report,
            diagnostics_export,
            fs_list,
            fs_read,
            fs_read_image,
            fs_read_pdf,
            fs_read_office,
            map_files,
            map_imports,
            map_save_png,
            fs_write,
            fs_create,
            fs_rename,
            fs_delete,
            fs_find,
            fs_search,
            session_list,
            session_start,
            session_dispatch,
            session_send,
            session_interrupt,
            session_answer,
            session_end,
            session_resume,
            session_replay,
            session_watch,
            thread_list,
            thread_create,
            thread_delete,
            thread_members,
            thread_events,
            thread_attach,
            thread_send,
            agent_list,
            agent_backends,
            agent_create,
            agent_update,
            agent_models,
            agent_signed_in,
            agent_set_orchestrator,
            agent_remove,
            agent_start,
            skill_list,
            skill_save,
            handoff_list,
            handoff_cancel,
            handoff_retry,
            handoff_read,
            connection_list,
            connection_add,
            connection_remove,
            connection_refresh,
            connection_tools,
            connection_allow,
            connection_disallow,
            connection_strict,
            connection_set_strict,
            connection_secret_set,
            connection_secret_remove,
            connection_secret_exists,
            connection_secret_unlock,
            profile_list,
            profile_create,
            profile_select,
            profile_github_status,
            profile_sign_in,
            profile_sign_in_open,
            profile_sign_in_read,
            profile_sign_in_submit,
            profile_tool_status,
            repo_pull_requests,
            repo_pull_request_create,
            repo_pull_request,
            verified_run_capabilities,
            verified_run_list,
            verified_run_show,
            verified_run_start,
            verified_run_approve,
            verified_run_promote,
            verified_run_marker,
        ])
        .run(tauri::generate_context!())
        .expect("error while running tauri application");
}
