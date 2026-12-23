#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct WindowRect {
    pub x: i32,
    pub y: i32,
    pub width: i32,
    pub height: i32,
    pub is_minimized: bool,
    pub is_foreground: bool,
}

#[cfg(target_os = "windows")]
mod imp {
    use super::WindowRect;
    use std::path::PathBuf;
    use std::sync::mpsc::Sender;
    use std::sync::OnceLock;
    use windows::core::{PCWSTR, PWSTR};
    use windows::Win32::Foundation::{
        CloseHandle, GetLastError, ERROR_ALREADY_EXISTS, HANDLE, HWND, LPARAM, LRESULT, POINT,
        RECT, WPARAM,
    };
    use windows::Win32::Graphics::Gdi::ClientToScreen;
    use windows::Win32::System::Threading::{
        CreateMutexW, OpenProcess, QueryFullProcessImageNameW, PROCESS_NAME_WIN32,
        PROCESS_QUERY_LIMITED_INFORMATION,
    };
    use windows::Win32::UI::WindowsAndMessaging::{
        BringWindowToTop, CallNextHookEx, DispatchMessageW, FindWindowW, GetClientRect,
        GetCursorPos, GetForegroundWindow, GetMessageW, GetWindowThreadProcessId, IsIconic,
        SetForegroundWindow, SetWindowsHookExW, ShowWindow, TranslateMessage, HHOOK, MSG,
        MSLLHOOKSTRUCT, SW_RESTORE, SW_SHOW, WH_MOUSE_LL, WM_MOUSEWHEEL,
    };

    static WHEEL_TX: OnceLock<std::sync::Mutex<Option<Sender<(i32, i32, i32)>>>> = OnceLock::new();

    unsafe extern "system" fn low_level_mouse_proc(
        code: i32,
        wparam: WPARAM,
        lparam: LPARAM,
    ) -> LRESULT {
        if code >= 0 && wparam.0 as u32 == WM_MOUSEWHEEL {
            let info = &*(lparam.0 as *const MSLLHOOKSTRUCT);
            let delta = ((info.mouseData >> 16) as u16) as i16 as i32;
            if let Some(lock) = WHEEL_TX.get() {
                if let Ok(guard) = lock.lock() {
                    if let Some(tx) = guard.as_ref() {
                        let _ = tx.send((info.pt.x, info.pt.y, delta));
                    }
                }
            }
        }
        CallNextHookEx(HHOOK::default(), code, wparam, lparam)
    }

    /// Spawn a dedicated Win32 message-pump thread that observes `WM_MOUSEWHEEL` events
    /// without blocking or consuming them, so click-through overlay panels can scroll smoothly.
    pub fn start_mouse_wheel_observer(tx: Sender<(i32, i32, i32)>) {
        let cell = WHEEL_TX.get_or_init(|| std::sync::Mutex::new(None));
        if let Ok(mut guard) = cell.lock() {
            *guard = Some(tx);
        }
        std::thread::spawn(|| unsafe {
            let hook = SetWindowsHookExW(WH_MOUSE_LL, Some(low_level_mouse_proc), None, 0);
            if hook.is_err() {
                return;
            }
            let mut msg = MSG::default();
            while GetMessageW(&mut msg, HWND::default(), 0, 0).as_bool() {
                let _ = TranslateMessage(&msg);
                DispatchMessageW(&msg);
            }
        });
    }

    fn to_wide(s: &str) -> Vec<u16> {
        s.encode_utf16().chain(std::iter::once(0)).collect()
    }

    fn find_hearthstone_hwnd() -> Option<HWND> {
        let class_name = to_wide("UnityWndClass");
        let titles = ["炉石传说", "Hearthstone"];
        for title in titles {
            let title_w = to_wide(title);
            let hwnd =
                unsafe { FindWindowW(PCWSTR(class_name.as_ptr()), PCWSTR(title_w.as_ptr())) };
            if let Ok(h) = hwnd {
                if !h.0.is_null() {
                    return Some(h);
                }
            }
        }
        None
    }

    /// Return the live Hearthstone window handle (`HWND`) and process ID (`PID`).
    pub fn find_hearthstone_hwnd_and_pid() -> Option<(isize, u32)> {
        let hwnd = find_hearthstone_hwnd()?;
        let mut pid: u32 = 0;
        unsafe {
            GetWindowThreadProcessId(hwnd, Some(&mut pid));
        }
        if pid == 0 {
            return None;
        }
        Some((hwnd.0 as isize, pid))
    }

    /// Resolve the running Hearthstone executable's parent directory (e.g. `C:\Program Files (x86)\Hearthstone`).
    pub fn find_hearthstone_install_dir() -> Option<PathBuf> {
        let hwnd = find_hearthstone_hwnd()?;
        let mut pid: u32 = 0;
        unsafe {
            GetWindowThreadProcessId(hwnd, Some(&mut pid));
        }
        if pid == 0 {
            return None;
        }
        let handle = unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid) }.ok()?;
        let mut buf = vec![0u16; 1024];
        let mut size = buf.len() as u32;
        let ok = unsafe {
            QueryFullProcessImageNameW(handle, PROCESS_NAME_WIN32, PWSTR(buf.as_mut_ptr()), &mut size)
        }
        .is_ok();
        let _ = unsafe { CloseHandle(handle) };
        if !ok || size == 0 {
            return None;
        }
        let exe_path = String::from_utf16_lossy(&buf[..size as usize]);
        PathBuf::from(exe_path).parent().map(|p| p.to_path_buf())
    }

    pub fn find_hearthstone_window() -> Option<WindowRect> {
        let hwnd = find_hearthstone_hwnd()?;
        let is_minimized = unsafe { IsIconic(hwnd).as_bool() };
        let fg = unsafe { GetForegroundWindow() };
        let is_foreground = fg == hwnd;

        let mut client_rect = RECT::default();
        if unsafe { GetClientRect(hwnd, &mut client_rect) }.is_err() {
            return None;
        }
        let mut top_left = POINT {
            x: client_rect.left,
            y: client_rect.top,
        };
        let _ = unsafe { ClientToScreen(hwnd, &mut top_left) };

        let width = (client_rect.right - client_rect.left).max(0);
        let height = (client_rect.bottom - client_rect.top).max(0);
        if width == 0 || height == 0 {
            return None;
        }

        Some(WindowRect {
            x: top_left.x,
            y: top_left.y,
            width,
            height,
            is_minimized,
            is_foreground,
        })
    }

    pub fn is_window_foreground(raw_hwnd: isize) -> bool {
        let fg = unsafe { GetForegroundWindow() };
        fg.0 as isize == raw_hwnd
    }

    /// Restore (if minimized) and bring the Hearthstone game window to the foreground.
    /// Returns `Some(WindowRect)` when Hearthstone is running, or `None` if not found.
    pub fn focus_hearthstone_window() -> Option<WindowRect> {
        let hwnd = find_hearthstone_hwnd()?;
        unsafe {
            if IsIconic(hwnd).as_bool() {
                let _ = ShowWindow(hwnd, SW_RESTORE);
            }
            let _ = BringWindowToTop(hwnd);
            let _ = SetForegroundWindow(hwnd);
        }
        find_hearthstone_window()
    }

    pub fn get_cursor_pos() -> Option<(i32, i32)> {
        let mut pt = POINT::default();
        if unsafe { GetCursorPos(&mut pt) }.is_ok() {
            Some((pt.x, pt.y))
        } else {
            None
        }
    }

    pub struct SingleInstanceGuard {
        handles: Vec<HANDLE>,
    }

    impl Drop for SingleInstanceGuard {
        fn drop(&mut self) {
            for handle in self.handles.drain(..) {
                if !handle.is_invalid() {
                    unsafe {
                        let _ = CloseHandle(handle);
                    }
                }
            }
        }
    }

    pub fn focus_existing_window() {
        let titles = [
            "HearthLens 炉镜 — 炉石传说记牌器",
            "HearthLens",
            "HSBuddy — 炉石传说记牌器",
            "HSBuddy",
        ];
        for title in titles {
            let title_w = to_wide(title);
            if let Ok(hwnd) = unsafe { FindWindowW(PCWSTR::null(), PCWSTR(title_w.as_ptr())) } {
                if !hwnd.0.is_null() {
                    unsafe {
                        if IsIconic(hwnd).as_bool() {
                            let _ = ShowWindow(hwnd, SW_RESTORE);
                        } else {
                            let _ = ShowWindow(hwnd, SW_SHOW);
                        }
                        let _ = BringWindowToTop(hwnd);
                        let _ = SetForegroundWindow(hwnd);
                    }
                    return;
                }
            }
        }
    }

    fn create_single_instance_mutex(mutex_name: &str) -> Option<HANDLE> {
        let name_w = to_wide(mutex_name);
        let handle = unsafe { CreateMutexW(None, false, PCWSTR(name_w.as_ptr())) }.ok()?;
        let already_exists = unsafe { GetLastError() } == ERROR_ALREADY_EXISTS;
        if already_exists {
            unsafe {
                let _ = CloseHandle(handle);
            }
            return None;
        }
        Some(handle)
    }

    pub fn acquire_single_instance_named(mutex_name: &str) -> Option<SingleInstanceGuard> {
        let handle = create_single_instance_mutex(mutex_name)?;
        Some(SingleInstanceGuard {
            handles: vec![handle],
        })
    }

    /// Acquire every mutex in `mutex_names`; if any already exists, release all acquired
    /// handles and return `None` so two instances (including mixed old/new versions) can
    /// never run concurrently.
    pub fn acquire_single_instance_group(mutex_names: &[&str]) -> Option<SingleInstanceGuard> {
        let mut handles = Vec::with_capacity(mutex_names.len());
        for name in mutex_names {
            match create_single_instance_mutex(name) {
                Some(handle) => handles.push(handle),
                None => {
                    // Dropping the guard closes every mutex acquired so far.
                    drop(SingleInstanceGuard { handles });
                    return None;
                }
            }
        }
        Some(SingleInstanceGuard { handles })
    }

    /// Acquire the global HearthLens single-instance lock, holding both the current
    /// mutex name and the legacy HSBuddy name so mixed old/new installs cannot double-run.
    /// If another instance is already running, brings its main window to the foreground.
    pub fn acquire_single_instance() -> Option<SingleInstanceGuard> {
        const MUTEX_NAMES: [&str; 2] = [
            "Local\\HearthLens_SingleInstance_Mutex_v1",
            "Local\\HSBuddy_SingleInstance_Mutex_v1",
        ];
        let guard = acquire_single_instance_group(&MUTEX_NAMES);
        if guard.is_none() {
            focus_existing_window();
        }
        guard
    }
}

#[cfg(not(target_os = "windows"))]
mod imp {
    use super::WindowRect;
    use std::path::PathBuf;
    use std::sync::mpsc::Sender;

    pub struct SingleInstanceGuard;

    pub fn acquire_single_instance() -> Option<SingleInstanceGuard> {
        Some(SingleInstanceGuard)
    }

    pub fn acquire_single_instance_named(_mutex_name: &str) -> Option<SingleInstanceGuard> {
        Some(SingleInstanceGuard)
    }

    pub fn acquire_single_instance_group(_mutex_names: &[&str]) -> Option<SingleInstanceGuard> {
        Some(SingleInstanceGuard)
    }

    pub fn focus_existing_window() {}

    pub fn start_mouse_wheel_observer(_tx: Sender<(i32, i32, i32)>) {}

    pub fn find_hearthstone_hwnd_and_pid() -> Option<(isize, u32)> {
        None
    }

    pub fn find_hearthstone_install_dir() -> Option<PathBuf> {
        None
    }

    pub fn find_hearthstone_window() -> Option<WindowRect> {
        None
    }

    pub fn is_window_foreground(_raw_hwnd: isize) -> bool {
        false
    }

    pub fn focus_hearthstone_window() -> Option<WindowRect> {
        None
    }

    pub fn get_cursor_pos() -> Option<(i32, i32)> {
        None
    }
}

pub use imp::{
    acquire_single_instance, acquire_single_instance_group, acquire_single_instance_named,
    find_hearthstone_hwnd_and_pid, find_hearthstone_install_dir, find_hearthstone_window,
    focus_existing_window, focus_hearthstone_window, get_cursor_pos, is_window_foreground,
    start_mouse_wheel_observer, SingleInstanceGuard,
};

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_single_instance_mutex_blocks_second_and_releases_on_drop() {
        let name = format!("Local\\HearthLens_Test_Mutex_{}", uuid::Uuid::new_v4());
        let first = acquire_single_instance_named(&name);
        assert!(first.is_some(), "First acquisition must succeed");

        let second = acquire_single_instance_named(&name);
        assert!(
            second.is_none(),
            "Second acquisition while first is alive must be blocked"
        );

        drop(first);

        let third = acquire_single_instance_named(&name);
        assert!(
            third.is_some(),
            "Acquisition after releasing first guard must succeed"
        );
    }

    #[test]
    fn test_new_and_legacy_mutex_group_prevents_double_run() {
        let new_name = format!("Local\\HearthLens_Test_New_{}", uuid::Uuid::new_v4());
        let legacy_name = format!("Local\\HSBuddy_Test_Legacy_{}", uuid::Uuid::new_v4());
        let names = [new_name.as_str(), legacy_name.as_str()];

        let first = acquire_single_instance_group(&names);
        assert!(first.is_some(), "First group acquisition must succeed");

        let second = acquire_single_instance_group(&names);
        assert!(
            second.is_none(),
            "Second group acquisition must be blocked by the held pair"
        );

        drop(first);
        assert!(
            acquire_single_instance_group(&names).is_some(),
            "Releasing the pair must allow a new instance"
        );
    }

    #[test]
    fn test_legacy_mutex_holder_blocks_new_version() {
        let new_name = format!("Local\\HearthLens_Test_New_{}", uuid::Uuid::new_v4());
        let legacy_name = format!("Local\\HSBuddy_Test_Legacy_{}", uuid::Uuid::new_v4());
        let names = [new_name.as_str(), legacy_name.as_str()];

        // Simulate an old HSBuddy instance holding only the legacy mutex.
        let legacy_only = acquire_single_instance_named(&legacy_name);
        assert!(legacy_only.is_some());

        assert!(
            acquire_single_instance_group(&names).is_none(),
            "Legacy mutex holder must block the new version"
        );

        // The failed group acquisition must not leak the newly created mutex:
        // after releasing the legacy instance, the new version can start.
        drop(legacy_only);
        let reacquired = acquire_single_instance_group(&names);
        assert!(
            reacquired.is_some(),
            "No mutex handle may leak after a blocked group acquisition"
        );
        drop(reacquired);
    }
}
