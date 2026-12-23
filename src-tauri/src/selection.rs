//! Global selection capture. Call `install(&app.handle())` once from Tauri setup.

static SELECTED: std::sync::Mutex<Option<String>> = std::sync::Mutex::new(None);

pub fn current_selection() -> Result<Option<String>, String> {
    SELECTED
        .lock()
        .map(|mut text| text.take())
        .map_err(|_| "无法读取选中文本".into())
}

#[cfg(not(windows))]
pub fn install(_app: &tauri::AppHandle) -> Result<(), String> {
    Ok(())
}

#[cfg(windows)]
mod win {
    use std::{
        sync::{
            atomic::{AtomicUsize, Ordering},
            mpsc, OnceLock,
        },
        thread,
        time::{Duration, Instant},
    };
    use tauri::{AppHandle, Manager};
    use windows_sys::Win32::{
        Foundation::{HWND, LPARAM, LRESULT, POINT, WPARAM},
        UI::{
            Input::KeyboardAndMouse::{
                GetAsyncKeyState, GetDoubleClickTime, SendInput, INPUT, INPUT_0, INPUT_KEYBOARD,
                KEYBDINPUT, KEYEVENTF_KEYUP, VK_CONTROL,
            },
            WindowsAndMessaging::{
                CallNextHookEx, DispatchMessageW, GetAncestor, GetForegroundWindow, GetMessageW,
                GetSystemMetrics, SetWindowsHookExW, TranslateMessage, UnhookWindowsHookEx,
                WindowFromPoint, GA_ROOT, MSG, MSLLHOOKSTRUCT, SM_CXDOUBLECLK, SM_CXDRAG,
                SM_CYDOUBLECLK, SM_CYDRAG, WH_MOUSE_LL, WM_LBUTTONDOWN, WM_LBUTTONUP, WM_QUIT,
            },
        },
    };

    #[derive(Clone, Copy)]
    struct Release {
        x: i32,
        y: i32,
        down: bool,
        at: Instant,
        target_window: isize,
        foreground_window: isize,
    }

    static SENDER: OnceLock<mpsc::SyncSender<Release>> = OnceLock::new();
    static STARTED: OnceLock<()> = OnceLock::new();
    static DROPPED_EVENTS: AtomicUsize = AtomicUsize::new(0);

    pub fn install(app: &AppHandle) -> Result<(), String> {
        if STARTED.get().is_some() {
            return Ok(());
        }
        let (ready_tx, ready_rx) = mpsc::sync_channel(1);
        let app = app.clone();
        thread::Builder::new()
            .name("minitrans-hook".into())
            .spawn(move || hook_thread(app, ready_tx))
            .map_err(|e| format!("cannot start selection hook thread: {e}"))?;
        ready_rx
            .recv_timeout(Duration::from_secs(5))
            .map_err(|e| format!("selection hook startup timed out: {e}"))??;
        let _ = STARTED.set(());
        Ok(())
    }

    fn hook_thread(app: AppHandle, ready: mpsc::SyncSender<Result<(), String>>) {
        let (tx, rx) = mpsc::sync_channel(256);
        let hook =
            unsafe { SetWindowsHookExW(WH_MOUSE_LL, Some(mouse_hook), std::ptr::null_mut(), 0) };
        if hook.is_null() {
            let _ = ready.send(Err(format!(
                "SetWindowsHookExW failed: {}",
                std::io::Error::last_os_error()
            )));
            return;
        }
        let worker_app = app.clone();
        if let Err(error) = thread::Builder::new()
            .name("minitrans-selection-worker".into())
            .spawn(move || selection_worker(worker_app, rx))
        {
            unsafe {
                UnhookWindowsHookEx(hook);
            }
            let _ = ready.send(Err(format!("cannot start selection worker: {error}")));
            return;
        }
        let _ = SENDER.set(tx);
        let _ = ready.send(Ok(()));

        // WH_MOUSE_LL is delivered on this thread; keep a message pump running.
        let mut msg: MSG = unsafe { std::mem::zeroed() };
        while unsafe { GetMessageW(&mut msg, std::ptr::null_mut(), 0, 0) } > 0 {
            if msg.message == WM_QUIT {
                break;
            }
            unsafe {
                TranslateMessage(&msg);
                DispatchMessageW(&msg);
            }
        }
        unsafe {
            UnhookWindowsHookEx(hook);
        }
    }

    unsafe extern "system" fn mouse_hook(code: i32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
        if code >= 0 && matches!(wparam as u32, WM_LBUTTONDOWN | WM_LBUTTONUP) {
            if let Some(tx) = SENDER.get() {
                let info = &*(lparam as *const MSLLHOOKSTRUCT);
                let target_window = root_window(WindowFromPoint(POINT {
                    x: info.pt.x,
                    y: info.pt.y,
                }));
                let foreground_window = root_window(GetForegroundWindow());
                if tx
                    .try_send(Release {
                        x: info.pt.x,
                        y: info.pt.y,
                        down: wparam as u32 == WM_LBUTTONDOWN,
                        at: Instant::now(),
                        target_window,
                        foreground_window,
                    })
                    .is_err()
                {
                    DROPPED_EVENTS.fetch_add(1, Ordering::Relaxed);
                }
            }
        }
        CallNextHookEx(std::ptr::null_mut(), code, wparam, lparam)
    }

    fn selection_worker(app: AppHandle, rx: mpsc::Receiver<Release>) {
        let mut pressed: Option<Release> = None;
        let mut last_click: Option<Release> = None;
        while let Ok(release) = rx.recv() {
            let dropped = DROPPED_EVENTS.swap(0, Ordering::Relaxed);
            if dropped > 0 {
                crate::startup_log(&format!(
                    "selection hook dropped {dropped} queued mouse events"
                ));
            }
            let own_click =
                is_minitrans_event(&app, release.target_window, release.foreground_window);
            if release.down {
                pressed = (!own_click).then_some(release);
                if !own_click {
                    if let Some(toolbar) = app.get_webview_window("toolbar") {
                        let _ = toolbar.hide();
                    }
                    let _ = super::current_selection();
                } else {
                    crate::startup_log(
                        "selection ignored: mouse down target or foreground is MiniTrans",
                    );
                }
                continue;
            }
            let Some(start) = pressed.take() else {
                continue;
            };
            let metric = |index| unsafe { GetSystemMetrics(index) }.max(1) as u32;
            let dragged = start.x.abs_diff(release.x) >= metric(SM_CXDRAG)
                || start.y.abs_diff(release.y) >= metric(SM_CYDRAG);
            let double = !dragged
                && last_click.is_some_and(|last| {
                    start.at.saturating_duration_since(last.at)
                        <= Duration::from_millis(unsafe { GetDoubleClickTime() }.into())
                        && last.x.abs_diff(start.x) <= metric(SM_CXDOUBLECLK) / 2
                        && last.y.abs_diff(start.y) <= metric(SM_CYDOUBLECLK) / 2
                });
            last_click = (!dragged && !double && !own_click).then_some(release);
            if own_click {
                crate::startup_log("selection ignored: mouse up target or foreground is MiniTrans");
                continue;
            }
            if !dragged && !double {
                continue;
            }
            if !crate::tray::selection_enabled()
                || !app.state::<crate::config::ConfigState>().get().enabled
            {
                crate::startup_log("selection ignored: selection toolbar is disabled");
                continue;
            }
            if unsafe { GetAsyncKeyState(VK_CONTROL as i32) } < 0 {
                crate::startup_log("selection ignored: Ctrl is still held");
                continue;
            }
            let Some(text) = copy_selection(&app) else {
                continue;
            };
            if text.trim().is_empty() {
                continue;
            }

            if let Some(toolbar) = app.get_webview_window("toolbar") {
                let height = toolbar
                    .outer_size()
                    .map(|size| size.height as i32)
                    .unwrap_or(42);
                let mut position = tauri::PhysicalPosition::new(
                    release.x.saturating_add(8),
                    release.y.saturating_sub(height).saturating_sub(6),
                );
                if let Ok(Some(monitor)) =
                    toolbar.monitor_from_point(release.x.into(), release.y.into())
                {
                    let top = monitor
                        .work_area()
                        .position
                        .y
                        .saturating_add((12.0 * monitor.scale_factor()).round() as i32);
                    if position.y < top {
                        position.y = release.y.saturating_add(8);
                    }
                }
                if let Ok(mut pending) = super::SELECTED.lock() {
                    *pending = Some(text);
                }
                if let Err(error) = toolbar.set_position(tauri::Position::Physical(position)) {
                    crate::startup_log(&format!(
                        "selection toolbar position update failed: {error}"
                    ));
                    continue;
                }
                if let Err(error) = crate::clamp_window_to_work_area(&toolbar) {
                    crate::startup_log(&format!("selection toolbar clamp failed: {error}"));
                    continue;
                }
                if let Err(error) = toolbar.set_always_on_top(true) {
                    crate::startup_log(&format!(
                        "selection toolbar topmost update failed: {error}"
                    ));
                }
                if let Err(error) = toolbar.show() {
                    crate::startup_log(&format!("selection toolbar show failed: {error}"));
                } else {
                    crate::startup_log("selection toolbar shown without taking focus");
                }
            } else {
                crate::startup_log("selection captured but toolbar window is unavailable");
            }
        }
    }

    fn root_window(window: HWND) -> isize {
        if window.is_null() {
            return 0;
        }
        let root = unsafe { GetAncestor(window, GA_ROOT) };
        if root.is_null() {
            window as isize
        } else {
            root as isize
        }
    }

    fn is_minitrans_event(app: &AppHandle, target_window: isize, foreground_window: isize) -> bool {
        let event_window = if target_window != 0 {
            target_window
        } else {
            foreground_window
        };
        app.webview_windows().values().any(|window| {
            window.hwnd().ok().is_some_and(|handle| {
                let hwnd = root_window(handle.0);
                hwnd != 0 && hwnd == event_window
            })
        })
    }

    fn copy_selection(_app: &AppHandle) -> Option<String> {
        let mut clipboard = match arboard::Clipboard::new() {
            Ok(clipboard) => clipboard,
            Err(error) => {
                crate::startup_log(&format!("selection clipboard open failed: {error}"));
                return None;
            }
        };
        // arboard preserves text only. Restore that text even if copying fails.
        let old_text = clipboard.get_text().ok();
        if let Err(error) = clipboard.set_text("") {
            crate::startup_log(&format!("selection clipboard clear failed: {error}"));
            return None;
        }
        let inputs = [
            key_input(VK_CONTROL, false),
            key_input(b'C' as u16, false),
            key_input(b'C' as u16, true),
            key_input(VK_CONTROL, true),
        ];
        let sent = unsafe {
            SendInput(
                inputs.len() as u32,
                inputs.as_ptr(),
                std::mem::size_of::<INPUT>() as i32,
            )
        };
        if sent != inputs.len() as u32 {
            crate::startup_log(&format!(
                "selection copy SendInput incomplete: sent {sent}/{} events",
                inputs.len()
            ));
            let release_keys = [key_input(b'C' as u16, true), key_input(VK_CONTROL, true)];
            unsafe {
                SendInput(
                    release_keys.len() as u32,
                    release_keys.as_ptr(),
                    std::mem::size_of::<INPUT>() as i32,
                );
            }
            if let Some(previous) = old_text {
                let _ = clipboard.set_text(previous);
            }
            return None;
        }
        let deadline = Instant::now() + Duration::from_millis(500);
        let selected = loop {
            if let Ok(text) = clipboard.get_text() {
                if !text.is_empty() {
                    break Some(text);
                }
            }
            if Instant::now() >= deadline {
                crate::startup_log("selection clipboard did not receive copied text within 500ms");
                break None;
            }
            thread::sleep(Duration::from_millis(10));
        };
        if let Some(previous) = old_text {
            let _ = clipboard.set_text(previous);
        }
        if let Some(text) = &selected {
            crate::startup_log(&format!(
                "selection text captured: {} chars",
                text.chars().count()
            ));
        }
        selected
    }

    fn key_input(vk: u16, up: bool) -> INPUT {
        INPUT {
            r#type: INPUT_KEYBOARD,
            Anonymous: INPUT_0 {
                ki: KEYBDINPUT {
                    wVk: vk,
                    wScan: 0,
                    dwFlags: if up { KEYEVENTF_KEYUP } else { 0 },
                    time: 0,
                    dwExtraInfo: 0,
                },
            },
        }
    }
}

#[cfg(windows)]
pub use win::install;
