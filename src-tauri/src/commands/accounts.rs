use crate::models::{
    BnetAccount, BnetPathDetectResult, BnetRegionInfo, BnetStatusSnapshot, BnetSwitchResult,
};
use crate::{app_log, bnet_account, overlay_win32, AppState};
use std::path::PathBuf;
use std::time::{SystemTime, UNIX_EPOCH};
use tauri::{AppHandle, Emitter, State};
use uuid::Uuid;

static SWITCH: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

#[tauri::command]
pub(crate) async fn get_bnet_status(
    state: State<'_, AppState>,
) -> Result<BnetStatusSnapshot, String> {
    let custom_path = state.settings.lock().unwrap().bnet_exe_path.clone();
    let in_game = state.game_state.lock().unwrap().in_game;
    let accounts = state.storage.lock().unwrap().list_bnet_accounts()?;

    tokio::task::spawn_blocking(move || {
        let path_detect = bnet_account::detect_bnet_exe_path(if custom_path.trim().is_empty() {
            None
        } else {
            Some(custom_path.as_str())
        });
        let install_dir = path_detect
            .resolved_path
            .as_deref()
            .and_then(|p| PathBuf::from(p).parent().map(|d| d.to_path_buf()));
        let config_path = bnet_account::battle_net_config_path();
        let live_state =
            bnet_account::read_live_bnet_state_at(&config_path, install_dir.as_deref())?;
        let bnet_running = bnet_account::is_bnet_running();
        let hearthstone_running = overlay_win32::find_hearthstone_hwnd_and_pid().is_some();
        let matched_account_id = bnet_account::match_saved_account_id(&accounts, &live_state);
        Ok(BnetStatusSnapshot {
            path_detect,
            live_state,
            bnet_running,
            hearthstone_running,
            in_game,
            matched_account_id,
        })
    })
    .await
    .map_err(|e| format!("读取战网状态任务失败: {}", e))?
}

#[tauri::command]
pub(crate) async fn list_bnet_accounts(
    state: State<'_, AppState>,
) -> Result<Vec<BnetAccount>, String> {
    let custom_path = state.settings.lock().unwrap().bnet_exe_path.clone();
    let mut accounts = state.storage.lock().unwrap().list_bnet_accounts()?;

    let matched_id = tokio::task::spawn_blocking({
        let accounts_clone = accounts.clone();
        move || {
            let path_detect =
                bnet_account::detect_bnet_exe_path(if custom_path.trim().is_empty() {
                    None
                } else {
                    Some(custom_path.as_str())
                });
            let install_dir = path_detect
                .resolved_path
                .as_deref()
                .and_then(|p| PathBuf::from(p).parent().map(|d| d.to_path_buf()));
            let config_path = bnet_account::battle_net_config_path();
            bnet_account::read_live_bnet_state_at(&config_path, install_dir.as_deref())
                .ok()
                .and_then(|live| bnet_account::match_saved_account_id(&accounts_clone, &live))
        }
    })
    .await
    .map_err(|e| format!("查询战网账号列表失败: {}", e))?;

    for acc in &mut accounts {
        acc.is_current = matched_id.as_deref() == Some(acc.id.as_str());
    }
    Ok(accounts)
}

#[tauri::command]
pub(crate) async fn save_current_bnet_account(
    display_name: Option<String>,
    remark: Option<String>,
    close_bnet_first: Option<bool>,
    state: State<'_, AppState>,
    app: AppHandle,
) -> Result<BnetAccount, String> {
    let custom_path = state.settings.lock().unwrap().bnet_exe_path.clone();
    let should_close = close_bnet_first.unwrap_or(true);

    let live_state = tokio::task::spawn_blocking(move || {
        if should_close && bnet_account::is_bnet_running() {
            bnet_account::close_bnet_processes()?;
        }
        let path_detect = bnet_account::detect_bnet_exe_path(if custom_path.trim().is_empty() {
            None
        } else {
            Some(custom_path.as_str())
        });
        let install_dir = path_detect
            .resolved_path
            .as_deref()
            .and_then(|p| PathBuf::from(p).parent().map(|d| d.to_path_buf()));
        let config_path = bnet_account::battle_net_config_path();
        bnet_account::read_live_bnet_state_at(&config_path, install_dir.as_deref())
    })
    .await
    .map_err(|e| format!("保存当前战网账号任务失败: {}", e))??;

    let Some(email) = live_state
        .current_email
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string)
    else {
        return Err(
            "未检测到已登录的战网账号：请先在战网客户端登录并勾选「保持登录状态」，再重试保存"
                .to_string(),
        );
    };

    let region = live_state
        .current_region
        .as_ref()
        .map(|r| r.region.clone())
        .unwrap_or_default();
    let login_address = live_state
        .current_region
        .as_ref()
        .and_then(|r| r.login_address.clone());
    let login_tassadar = live_state
        .current_region
        .as_ref()
        .and_then(|r| r.login_tassadar.clone());

    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0);

    let mut saved = {
        let storage = state.storage.lock().unwrap();
        let existing = storage.find_bnet_account_by_email_region(&email, &region)?;
        let existing_count = storage.list_bnet_accounts().map(|v| v.len()).unwrap_or(0);
        let resolved_name = display_name
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_string)
            .or_else(|| existing.as_ref().map(|e| e.display_name.clone()))
            .unwrap_or_else(|| bnet_account::default_neutral_display_name(existing_count));
        let resolved_remark = match remark {
            Some(r) => {
                let t = r.trim();
                if t.is_empty() {
                    None
                } else {
                    Some(t.to_string())
                }
            }
            None => existing.as_ref().and_then(|e| e.remark.clone()),
        };

        let acc = BnetAccount {
            id: existing
                .as_ref()
                .map(|e| e.id.clone())
                .unwrap_or_else(|| Uuid::new_v4().to_string()),
            account_email: email.clone(),
            display_name: resolved_name,
            remark: resolved_remark,
            region: region.clone(),
            login_address,
            login_tassadar,
            sort_order: existing.as_ref().map(|e| e.sort_order).unwrap_or(0),
            last_switched_at: Some(now),
            created_at: existing.as_ref().map(|e| e.created_at).unwrap_or(now),
            updated_at: now,
            is_current: true,
        };
        storage.upsert_bnet_account(&acc)?
    };
    saved.is_current = true;

    app_log::info("bnet", format!("Saved Battle.net account id={}", saved.id));
    let _ = app.emit("bnet-accounts-updated", ());
    Ok(saved)
}

#[tauri::command]
pub(crate) async fn switch_bnet_account(
    account_id: String,
    force_if_hs_running: Option<bool>,
    state: State<'_, AppState>,
    app: AppHandle,
) -> Result<BnetSwitchResult, String> {
    let _switch = SWITCH.lock().await;
    let target = state
        .storage
        .lock()
        .unwrap()
        .get_bnet_account(&account_id)?
        .ok_or_else(|| "目标战网账号不存在".to_string())?;
    let (custom_path, sync_region) = {
        let s = state.settings.lock().unwrap();
        (s.bnet_exe_path.clone(), s.bnet_sync_region)
    };
    let force = force_if_hs_running.unwrap_or(false);
    let all_accounts = state.storage.lock().unwrap().list_bnet_accounts()?;

    let target_clone = target.clone();
    let (result, backfill_info) = tokio::task::spawn_blocking(move || {
        let path_detect = bnet_account::detect_bnet_exe_path(if custom_path.trim().is_empty() {
            None
        } else {
            Some(custom_path.as_str())
        });
        let Some(exe_str) = path_detect.resolved_path else {
            return Err("未找到 Battle.net.exe，请先在「路径与切换设置」中指定战网客户端路径".to_string());
        };
        let exe_path = PathBuf::from(&exe_str);
        let install_dir = exe_path.parent().map(|d| d.to_path_buf());

        if !force && overlay_win32::find_hearthstone_hwnd_and_pid().is_some() {
            return Err("HEARTHSTONE_RUNNING:检测到《炉石传说》正在运行，此时重启战网不会强关炉石，但可能导致网络异常，确认继续切换吗？".to_string());
        }

        bnet_account::close_bnet_processes()?;

        let config_path = bnet_account::battle_net_config_path();
        let live_before =
            bnet_account::read_live_bnet_state_at(&config_path, install_dir.as_deref())?;

        // Check if we can opportunistically backfill missing region metadata on the previous account
        let mut backfill: Option<(String, BnetRegionInfo)> = None;
        if let Some(ref cur_reg) = live_before.current_region {
            if let Some(prev_id) = bnet_account::match_saved_account_id(&all_accounts, &live_before)
            {
                if prev_id != target_clone.id {
                    if let Some(prev_acc) = all_accounts.iter().find(|a| a.id == prev_id) {
                        if prev_acc.region.trim().is_empty()
                            || prev_acc.login_address.is_none()
                            || prev_acc.login_tassadar.is_none()
                        {
                            backfill = Some((prev_id, cur_reg.clone()));
                        }
                    }
                }
            }
        }

        let same_email = live_before
            .current_email
            .as_deref()
            .map(|e| e.eq_ignore_ascii_case(&target_clone.account_email))
            .unwrap_or(false);
        let same_region = !sync_region
            || target_clone.region.trim().is_empty()
            || live_before
                .current_region
                .as_ref()
                .map(|r| r.region.eq_ignore_ascii_case(&target_clone.region))
                .unwrap_or(false);

        if same_email && same_region {
            bnet_account::launch_bnet_exe(&exe_path)?;
            return Ok((
                BnetSwitchResult {
                    switched: false,
                    already_current: true,
                    launched: true,
                    message: "已是当前账号，已为你直接启动战网".to_string(),
                    cleared_cookie_files: Vec::new(),
                },
                backfill,
            ));
        }

        let region_patch = if sync_region && !target_clone.region.trim().is_empty() {
            Some(BnetRegionInfo {
                region: target_clone.region.clone(),
                login_address: target_clone.login_address.clone(),
                login_tassadar: target_clone.login_tassadar.clone(),
            })
        } else {
            None
        };

        bnet_account::patch_and_write_config(
            &config_path,
            &target_clone.account_email,
            region_patch.as_ref(),
            install_dir.as_deref(),
        )?;
        bnet_account::launch_bnet_exe(&exe_path)?;

        Ok((
            BnetSwitchResult {
                switched: true,
                already_current: false,
                launched: true,
                message: "已切换账号并正在启动战网".to_string(),
                cleared_cookie_files: Vec::new(),
            },
            backfill,
        ))
    })
    .await
    .map_err(|e| format!("切换战网账号任务失败: {}", e))??;

    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0);
    {
        let storage = state.storage.lock().unwrap();
        let _ = storage.touch_bnet_account_switched(&target.id, now);
        if let Some((prev_id, reg_info)) = backfill_info {
            let _ = storage.update_bnet_account_region_details(
                &prev_id,
                &reg_info.region,
                reg_info.login_address.as_deref(),
                reg_info.login_tassadar.as_deref(),
                now,
            );
        }
    }

    app_log::info(
        "bnet",
        format!(
            "Switch Battle.net account id={} result: switched={}, already_current={}",
            target.id, result.switched, result.already_current
        ),
    );
    let _ = app.emit("bnet-accounts-updated", ());
    Ok(result)
}

#[tauri::command]
pub(crate) async fn login_new_bnet_account(
    force_if_hs_running: Option<bool>,
    state: State<'_, AppState>,
    app: AppHandle,
) -> Result<BnetSwitchResult, String> {
    let _switch = SWITCH.lock().await;
    let custom_path = state.settings.lock().unwrap().bnet_exe_path.clone();
    let force = force_if_hs_running.unwrap_or(false);

    let result = tokio::task::spawn_blocking(move || {
        let path_detect = bnet_account::detect_bnet_exe_path(if custom_path.trim().is_empty() {
            None
        } else {
            Some(custom_path.as_str())
        });
        let Some(exe_str) = path_detect.resolved_path else {
            return Err("未找到 Battle.net.exe，请先在「路径与切换设置」中指定战网客户端路径".to_string());
        };
        let exe_path = PathBuf::from(&exe_str);
        let install_dir = exe_path.parent().map(|d| d.to_path_buf());

        if !force && overlay_win32::find_hearthstone_hwnd_and_pid().is_some() {
            return Err("HEARTHSTONE_RUNNING:检测到《炉石传说》正在运行，此时重启战网不会强关炉石，但可能导致网络异常，确认继续登录新账号吗？".to_string());
        }

        bnet_account::close_bnet_processes()?;

        let config_path = bnet_account::battle_net_config_path();
        if config_path.exists() {
            bnet_account::patch_and_write_config(&config_path, "", None, install_dir.as_deref())?;
        }
        let cleared_cookie_files = bnet_account::clear_new_login_browser_cookies();
        bnet_account::launch_bnet_exe(&exe_path)?;

        Ok(BnetSwitchResult {
            switched: true,
            already_current: false,
            launched: true,
            message: format!(
                "已清空当前自动登录态（清理 {} 个浏览器缓存文件）并重启战网，请登录新账号并勾选「保持登录状态」",
                cleared_cookie_files.len()
            ),
            cleared_cookie_files,
        })
    })
    .await
    .map_err(|e| format!("登录新战网账号任务失败: {}", e))??;

    app_log::info(
        "bnet",
        format!(
            "Prepared Battle.net for new account login (cleared {} cookie files)",
            result.cleared_cookie_files.len()
        ),
    );
    let _ = app.emit("bnet-accounts-updated", ());
    Ok(result)
}

#[tauri::command]
pub(crate) async fn update_bnet_account(
    account_id: String,
    display_name: Option<String>,
    remark: Option<String>,
    region: Option<String>,
    state: State<'_, AppState>,
    app: AppHandle,
) -> Result<BnetAccount, String> {
    if display_name
        .as_deref()
        .is_some_and(|name| name.trim().is_empty())
    {
        return Err("账号昵称不能为空".to_string());
    }
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0);
    let updated = state.storage.lock().unwrap().update_bnet_account_meta(
        &account_id,
        display_name.as_deref(),
        remark.as_deref(),
        region.as_deref(),
        now,
    )?;
    app_log::info(
        "bnet",
        format!("Updated Battle.net account id={}", updated.id),
    );
    let _ = app.emit("bnet-accounts-updated", ());
    Ok(updated)
}

#[tauri::command]
pub(crate) async fn delete_bnet_account(
    account_id: String,
    state: State<'_, AppState>,
    app: AppHandle,
) -> Result<(), String> {
    state
        .storage
        .lock()
        .unwrap()
        .delete_bnet_account(&account_id)?;
    app_log::info("bnet", "Deleted Battle.net account");
    let _ = app.emit("bnet-accounts-updated", ());
    Ok(())
}

#[tauri::command]
pub(crate) async fn detect_bnet_path(
    custom_path: Option<String>,
) -> Result<BnetPathDetectResult, String> {
    tokio::task::spawn_blocking(move || bnet_account::detect_bnet_exe_path(custom_path.as_deref()))
        .await
        .map_err(|e| format!("探测战网路径失败: {}", e))
}

#[tauri::command]
pub(crate) async fn launch_bnet_client(state: State<'_, AppState>) -> Result<(), String> {
    let custom_path = state.settings.lock().unwrap().bnet_exe_path.clone();
    tokio::task::spawn_blocking(move || {
        let path_detect = bnet_account::detect_bnet_exe_path(if custom_path.trim().is_empty() {
            None
        } else {
            Some(custom_path.as_str())
        });
        let Some(exe_str) = path_detect.resolved_path else {
            return Err(
                "未找到 Battle.net.exe，请先在「路径与切换设置」中指定战网客户端路径".to_string(),
            );
        };
        bnet_account::launch_bnet_exe(&PathBuf::from(exe_str))
    })
    .await
    .map_err(|e| format!("启动战网客户端失败: {}", e))?
}

#[tokio::test]
async fn login_and_switch_are_exclusive() {
    let first = SWITCH.lock().await;
    assert!(SWITCH.try_lock().is_err());
    drop(first);
    assert!(SWITCH.try_lock().is_ok());
}
