// No frontend build step: the files in `../ui` are embedded at compile time and
// served over Tauri's own protocol.

mod launchd;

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

fn main() {
    tauri::Builder::default()
        .invoke_handler(tauri::generate_handler![
            list_jobs, job_action, read_job, save_job
        ])
        .run(tauri::generate_context!())
        .expect("failed to run the app");
}