use crate::models::LogConfigStatus;
use crate::{app_data_root, app_log, log_config};
use tauri::AppHandle;

#[tauri::command]
pub(crate) async fn get_log_config_status() -> Result<LogConfigStatus, String> {
    Ok(log_config::check_log_config())
}

#[tauri::command]
pub(crate) async fn apply_log_config() -> Result<LogConfigStatus, String> {
    log_config::ensure_log_config()
}

#[tauri::command]
pub(crate) async fn write_frontend_log(
    level: String,
    source: String,
    message: String,
) -> Result<(), String> {
    app_log::log(&level, &source, &message);
    Ok(())
}

#[tauri::command]
pub(crate) async fn get_app_log_path(app: AppHandle) -> Result<String, String> {
    if let Some(p) = app_log::current_log_path() {
        return Ok(p.to_string_lossy().to_string());
    }
    let fallback = app_data_root(&app).join("logs").join("hearthlens.log");
    Ok(fallback.to_string_lossy().to_string())
}

#[tauri::command]
pub(crate) async fn open_logs_folder(app: AppHandle) -> Result<(), String> {
    let dir = app_log::current_log_path()
        .and_then(|p| p.parent().map(|d| d.to_path_buf()))
        .unwrap_or_else(|| app_data_root(&app).join("logs"));
    std::fs::create_dir_all(&dir).map_err(|e| format!("无法创建日志目录: {}", e))?;
    #[cfg(target_os = "windows")]
    {
        let log_file = dir.join("hearthlens.log");
        if log_file.exists() {
            let arg = format!("/select,{}", log_file.to_string_lossy());
            std::process::Command::new("explorer")
                .arg(arg)
                .spawn()
                .map_err(|e| e.to_string())?;
        } else {
            std::process::Command::new("explorer")
                .arg(&dir)
                .spawn()
                .map_err(|e| e.to_string())?;
        }
    }
    Ok(())
}
