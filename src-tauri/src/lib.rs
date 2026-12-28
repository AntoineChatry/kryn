//! Tauri shell: thin glue between the WebView and `kryn-core`.
//! No business logic here (docs/DESIGN.md, D1).

mod commands;
#[cfg(windows)]
mod helper_window;
mod state;

use tauri::Manager;
use tauri_plugin_window_state::StateFlags;

use state::AppState;

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    kryn_core::documents::answer_as_helper();
    tauri::Builder::default()
        // Window size/position/maximized are saved on close and restored at start.
        // The official plugin keeps them in its own JSON file in the app config dir.
        .plugin(
            tauri_plugin_window_state::Builder::default()
                .with_state_flags(StateFlags::SIZE | StateFlags::POSITION | StateFlags::MAXIMIZED)
                .build(),
        )
        // Used from Rust only (folder picker, open in file manager): no permission is
        // granted to the WebView for these plugins.
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_opener::init())
        .plugin(tauri_plugin_updater::Builder::new().build())
        .on_window_event(commands::files::on_window_event)
        .setup(|app| {
            // %APPDATA%\<identifier>\ on Windows.
            let dir = app.path().app_data_dir()?;
            kryn_core::secrets::init(&dir, &app.config().identifier);
            app.manage(AppState::init(&dir));
            if let Some(window) = app.get_webview_window("main") {
                // Hidden until then (tauri.conf.json): no instant in another theme.
                commands::app::startup_theme(&window, &app.state::<AppState>());
                window.show()?;
                #[cfg(windows)]
                helper_window::protect(window.hwnd()?.0);
            }
            commands::mcp::init(app.handle());
            commands::attachments::init(app.handle());
            commands::preview::init(app.handle());
            commands::schedules::init(app.handle());
            commands::updates::init(app.handle());
            commands::backup::init(app.handle());
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            commands::app::app_status,
            commands::app::open_external,
            commands::app::window_set_theme,
            commands::app::notify,
            commands::backup::backup_save,
            commands::backup::backup_open,
            commands::backup::backup_restore,
            commands::backup::backup_auto,
            commands::backup::backup_auto_turn,
            commands::backup::backup_auto_folder,
            commands::updates::update_supported,
            commands::updates::update_check,
            commands::updates::update_install,
            commands::assist::assist_title,
            commands::assist::assist_commit_message,
            commands::vault::vault_status,
            commands::vault::vault_move_key,
            commands::vault::vault_remove,
            commands::vault::vault_start_over,
            commands::settings::settings_get,
            commands::settings::settings_set,
            commands::settings::settings_delete,
            commands::settings::settings_list,
            commands::events::events_recent,
            commands::activity::system_load,
            commands::activity::model_usage,
            commands::activity::activity_log,
            commands::projects::projects_list,
            commands::projects::projects_pick_folder,
            commands::projects::projects_add,
            commands::projects::projects_remove,
            commands::projects::projects_mark_opened,
            commands::projects::projects_set_setup,
            commands::projects::projects_set_preferred,
            commands::projects::projects_set_local_only,
            commands::projects::run_commands,
            commands::projects::run_commands_set,
            commands::projects::prompts_list,
            commands::projects::projects_open_folder,
            commands::projects::projects_git_status,
            commands::page_tests::page_tests_draft,
            commands::page_tests::page_tests_list,
            commands::page_tests::page_tests_set_fresh,
            commands::page_tests::page_tests_save,
            commands::page_tests::page_tests_remove,
            commands::page_tests::page_tests_run,
            commands::page_tests::page_tests_stop,
            commands::checks::checks_get,
            commands::checks::checks_set,
            commands::checks::checks_run,
            commands::checks::checks_stop,
            commands::projects::folders_list,
            commands::projects::folders_add,
            commands::projects::folders_set_write,
            commands::projects::folders_remove,
            commands::projects::allowed_commands_list,
            commands::projects::allowed_commands_remove,
            commands::projects::project_file_get,
            commands::projects::project_file_approve,
            commands::projects::project_file_revoke,
            commands::skills::skills_list,
            commands::skills::skills_show,
            commands::skills::skills_enable,
            commands::skills::skills_approve,
            commands::skills::skills_revoke,
            commands::skills::skills_open_folder,
            commands::providers::providers_list,
            commands::providers::providers_upsert,
            commands::providers::providers_delete,
            commands::providers::providers_set_secret,
            commands::providers::providers_test,
            commands::providers::providers_models,
            commands::providers::providers_find,
            commands::providers::antigravity_quota,
            commands::providers::chatgpt_account,
            commands::providers::chatgpt_sign_in,
            commands::providers::chatgpt_sign_in_stop,
            commands::providers::chatgpt_sign_out,
            commands::providers::runtime_status,
            commands::agents::agents_list,
            commands::agents::agents_presets,
            commands::agents::agents_tools,
            commands::agents::agents_save,
            commands::agents::agents_delete,
            commands::agents::agents_assistant_tools,
            commands::agents::agents_set_assistant_tools,
            commands::agents::routing_list,
            commands::agents::routing_set,
            commands::mcp::mcp_list,
            commands::mcp::mcp_save,
            commands::mcp::mcp_restart,
            commands::mcp::mcp_delete,
            commands::mcp::mcp_offers,
            commands::mcp::mcp_prompt,
            commands::mcp::mcp_resource,
            commands::mcp::mcp_sign_in,
            commands::mcp::mcp_sign_out,
            commands::sessions::sessions_list,
            commands::sessions::sessions_create,
            commands::sessions::sessions_messages,
            commands::sessions::sessions_restart_preview,
            commands::sessions::sessions_restart,
            commands::sessions::sessions_search,
            commands::sessions::sessions_active,
            commands::sessions::sessions_active_asked,
            commands::sessions::worktrees_leftover,
            commands::sessions::sessions_set_snoozed,
            commands::sessions::sessions_wake_due,
            commands::sessions::worktrees_remove_leftover,
            commands::sessions::sessions_export,
            commands::sessions::model_params_get,
            commands::sessions::model_params_set,
            commands::sessions::sessions_rename,
            commands::sessions::sessions_set_pinned,
            commands::sessions::sessions_set_archived,
            commands::sessions::sessions_set_model,
            commands::sessions::sessions_delete,
            commands::sessions::sessions_worktree,
            commands::sessions::sessions_open_folder,
            commands::sessions::sessions_cancel,
            commands::sessions::sessions_tell,
            commands::sessions::sessions_send,
            commands::sessions::sessions_compact,
            commands::sessions::sessions_summaries,
            commands::sessions::sessions_summary_remove,
            commands::sessions::unsent_list,
            commands::sessions::unsent_keep,
            commands::side::side_ask,
            commands::side::side_stop,
            commands::side::side_uses,
            commands::sessions::tool_calls_answer,
            commands::sessions::tool_calls_diff,
            commands::sessions::tool_calls_changes,
            commands::sessions::tool_calls_undo,
            commands::sessions::sessions_tools,
            commands::files::files_list,
            commands::files::files_folder,
            commands::files::files_read,
            commands::files::files_write,
            commands::files::files_create,
            commands::files::files_rename,
            commands::files::files_delete,
            commands::files::files_reveal,
            commands::files::files_unsaved,
            commands::files::files_quit,
            commands::sessions::sessions_set_permission_level,
            commands::sessions::sessions_update_tools,
            commands::sessions::sessions_tool_updates,
            commands::sessions::sessions_give_project,
            commands::attachments::attachments_pick,
            commands::attachments::attachments_dropped,
            commands::attachments::attachments_unlock,
            commands::attachments::attachments_clipboard,
            commands::attachments::attachments_image,
            commands::sessions::project_instructions,
            commands::sessions::project_instructions_create,
            commands::schedules::schedules_list,
            commands::schedules::schedules_save,
            commands::schedules::schedules_set_paused,
            commands::schedules::schedules_run,
            commands::schedules::schedules_dismiss,
            commands::schedules::schedules_delete,
            commands::plans::plans_list,
            commands::plans::plans_under_way,
            commands::plans::plans_create,
            commands::plans::plans_save,
            commands::plans::plans_approve,
            commands::plans::plans_refuse,
            commands::plans::plans_stop,
            commands::plans::plans_resume,
            commands::plans::plans_retry,
            commands::plans::plans_mark_done,
            commands::plans::plans_delete,
            commands::duels::duels_list,
            commands::duels::duels_create,
            commands::duels::duels_stop,
            commands::duels::duels_retry,
            commands::duels::duels_check,
            commands::duels::duels_keep,
            commands::duels::duels_find_merged,
            commands::duels::duels_results,
            commands::duels::duels_delete,
            commands::loops::loops_start,
            commands::loops::loops_stop,
            commands::loops::loops_list,
            commands::loops::loops_dismiss,
            commands::git::git_changes,
            commands::git::git_diff,
            commands::git::git_log,
            commands::git::git_commit_detail,
            commands::git::git_branches,
            commands::git::git_commit,
            commands::git::git_push,
            commands::git::git_pull,
            commands::git::git_fetch,
            commands::git::git_create_branch,
            commands::git::git_switch_branch,
            commands::git::git_work,
            commands::git::git_merge_preview,
            commands::git::git_merge,
            commands::git::git_conflict_take,
            commands::git::git_conflict_resolved,
            commands::git::git_conflict_finish,
            commands::git::git_conflict_abort,
            commands::preview::preview_open,
            commands::preview::preview_place,
            commands::preview::preview_move,
            commands::preview::preview_state,
            commands::preview::preview_close,
            commands::preview::preview_pick,
            commands::preview::preview_picked,
            commands::preview::preview_errors,
            commands::preview::preview_capture,
            commands::github::github_repositories,
            commands::github::github_pulls,
            commands::github::github_pull,
            commands::github::github_pull_diff,
            commands::github::github_proposal,
            commands::github::github_pull_create,
            commands::github::github_issues,
            commands::github::github_issue,
            commands::terminals::terminal_open,
            commands::terminals::terminal_shells,
            commands::terminals::terminal_write,
            commands::terminals::terminal_resize,
            commands::terminals::terminal_seen,
            commands::terminals::terminal_close,
            commands::terminals::terminal_close_all,
        ])
        .build(tauri::generate_context!())
        .expect("error while running Kryn")
        .run(|app, event| {
            // Windows only ends what is attached to the consoles.
            if let tauri::RunEvent::Exit = event {
                app.state::<AppState>().terminals.end_all(std::time::Duration::from_secs(2));
            }
        });
}
