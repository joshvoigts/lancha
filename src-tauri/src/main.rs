// No frontend build step: the files in `../ui` are embedded at compile time and
// served over Tauri's own protocol.

mod launchd;

#[tauri::command]
async fn list_jobs() -> Vec<launchd::Job> {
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

fn main() {
    tauri::Builder::default()
        .invoke_handler(tauri::generate_handler![list_jobs, job_action])
        .run(tauri::generate_context!())
        .expect("failed to run the app");
}