//! The Tauri shell: one window and five commands over `launchd`. macOS only.

use crate::launchd;
use tauri::Builder;

#[tauri::command]
async fn list_jobs() -> launchd::Snapshot {
    launchd::scan()
}

#[tauri::command]
async fn job_action(
    action: String,
    path: String,
    label: String,
    domain: String,
) -> Result<String, String> {
    launchd::action(&action, &path, &label, &domain)
}

#[tauri::command]
async fn read_job(path: String) -> Result<launchd::Draft, String> {
    launchd::read_job(&path)
}

#[tauri::command]
async fn save_job(draft: launchd::Draft) -> Result<String, String> {
    launchd::save_job(draft)
}

#[tauri::command]
async fn inspect(path: String, label: String, domain: String) -> launchd::Inspection {
    launchd::inspect(&path, &label, &domain)
}

pub fn run() {
    Builder::default()
        .invoke_handler(tauri::generate_handler![
            list_jobs, job_action, read_job, save_job, inspect
        ])
        .run(tauri::generate_context!())
        .expect("failed to run the app");
}
