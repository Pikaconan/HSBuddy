use crate::models::{NewsBrowserStatus, NewsFeedSnapshot};
use crate::news_browser;
use tauri::AppHandle;

#[tauri::command]
pub(crate) async fn get_news_feed(
    source: String,
    force_refresh: Option<bool>,
    app: AppHandle,
) -> Result<NewsFeedSnapshot, String> {
    news_browser::fetch_news_feed(&app, &source, force_refresh.unwrap_or(false)).await
}

#[tauri::command]
pub(crate) async fn news_browser_sync(
    visible: bool,
    x: f64,
    y: f64,
    width: f64,
    height: f64,
    url: Option<String>,
    app: AppHandle,
) -> Result<NewsBrowserStatus, String> {
    news_browser::sync_news_webview(&app, visible, x, y, width, height, url).await
}

#[tauri::command]
pub(crate) async fn news_browser_navigate(
    url: String,
    app: AppHandle,
) -> Result<NewsBrowserStatus, String> {
    news_browser::navigate_news_webview(&app, &url).await
}

#[tauri::command]
pub(crate) async fn news_browser_eval_action(
    action: String,
    app: AppHandle,
) -> Result<NewsBrowserStatus, String> {
    news_browser::eval_news_action(&app, &action).await
}

#[tauri::command]
pub(crate) async fn news_browser_destroy(app: AppHandle) -> Result<NewsBrowserStatus, String> {
    news_browser::destroy_news_webview(&app).await
}

#[tauri::command]
pub(crate) async fn news_browser_open_external(
    url: Option<String>,
    app: AppHandle,
) -> Result<(), String> {
    news_browser::open_news_external(&app, url).await
}

#[tauri::command]
pub(crate) async fn news_browser_status(app: AppHandle) -> Result<NewsBrowserStatus, String> {
    Ok(news_browser::get_news_status(&app).await)
}
