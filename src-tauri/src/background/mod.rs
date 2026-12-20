mod capture;
mod cards;
mod clipboard;
mod game;
mod overlay;

use tauri::AppHandle;

pub(crate) fn spawn_background_tasks(app: AppHandle) {
    cards::spawn(app.clone());
    game::spawn(app.clone());
    overlay::spawn(app.clone());
    clipboard::spawn(app);
}
