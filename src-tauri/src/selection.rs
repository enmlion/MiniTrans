//! Global selection capture. Call `install(&app.handle())` once from Tauri setup.

static SELECTED: std::sync::Mutex<Option<String>> = std::sync::Mutex::new(None);

pub fn current_selection() -> Result<Option<String>, String> {
    SELECTED
        .lock()
        .map(|mut text| text.take())
        .map_err(|_| "无法读取选中文本".into())
}

pub fn peek_selection() -> Result<Option<String>, String> {
    SELECTED
        .lock()
        .map(|text| text.clone())
        .map_err(|_| "无法读取选中文本".into())
}

#[cfg(not(windows))]
pub fn install(_app: &tauri::AppHandle) -> Result<(), String> {
    Ok(())
}

#[cfg(windows)]
mod win {
    use arboard::SetExtWindows;
    use std::{
        sync::{
            atomic::{AtomicUsize, Ordering},
            mpsc, OnceLock,
        },
        thread,
        time::{Duration, Instant},
    };
    use tauri::{AppHandle, Manager};
    use windows::{
        core::Interface,
        Win32::{
            System::Com::{
                CoCreateInstance, CoInitializeEx, CoUninitialize, CLSCTX_INPROC_SERVER,
                COINIT_MULTITHREADED,
            },
            UI::Accessibility::{
                CUIAutomation8, IUIAutomation, IUIAutomation2, IUIAutomationTextPattern,
                UIA_TextPatternId,
            },
        },
    };
    use windows_sys::Win32::{
        Foundation::{CloseHandle, HWND, LPARAM, LRESULT, WPARAM},
        System::{
            DataExchange::{GetClipboardOwner, GetClipboardSequenceNumber},
            Threading::{
                OpenProcess, QueryFullProcessImageNameW, PROCESS_NAME_WIN32,
                PROCESS_QUERY_LIMITED_INFORMATION,
            },
        },
        UI::{
            Input::KeyboardAndMouse::{
                GetAsyncKeyState, GetDoubleClickTime, SendInput, INPUT, INPUT_0, INPUT_KEYBOARD,
                KEYBDINPUT, KEYEVENTF_KEYUP, VK_CONTROL, VK_LWIN, VK_MENU, VK_RWIN, VK_SHIFT,
            },
            WindowsAndMessaging::{
                CallNextHookEx, DispatchMessageW, GetAncestor, GetCursorInfo, GetForegroundWindow,
                GetMessageW, GetSystemMetrics, GetWindowThreadProcessId, LoadCursorW,
                SendMessageTimeoutW, SetWindowsHookExW, TranslateMessage, UnhookWindowsHookEx,
                WindowFromPoint, CURSORINFO, CURSOR_SHOWING, GA_ROOT, HTBORDER, HTBOTTOM,
                HTBOTTOMLEFT, HTBOTTOMRIGHT, HTCAPTION, HTCLOSE, HTHSCROLL, HTLEFT, HTMAXBUTTON,
                HTMENU, HTMINBUTTON, HTRIGHT, HTSIZE, HTSYSMENU, HTTOP, HTTOPLEFT, HTTOPRIGHT,
                HTVSCROLL, IDC_CROSS, IDC_SIZE, IDC_SIZEALL, IDC_SIZENESW, IDC_SIZENS,
                IDC_SIZENWSE, IDC_SIZEWE, LLMHF_INJECTED, MSG, MSLLHOOKSTRUCT, SMTO_ABORTIFHUNG,
                SMTO_BLOCK, SMTO_ERRORONEXIT, SM_CXDOUBLECLK, SM_CYDOUBLECLK, WH_MOUSE_LL,
                WM_LBUTTONDOWN, WM_LBUTTONUP, WM_NCHITTEST, WM_QUIT,
            },
        },
    };

    #[derive(Clone, Copy)]
    struct MouseEvent {
        x: i32,
        y: i32,
        down: bool,
        at: Instant,
        gesture: usize,
        operation_cursor: bool,
        hit_window: isize,
        target_window: isize,
        foreground_window: isize,
    }

    static SENDER: OnceLock<mpsc::SyncSender<MouseEvent>> = OnceLock::new();
    static STARTED: OnceLock<()> = OnceLock::new();
    static DROPPED_EVENTS: AtomicUsize = AtomicUsize::new(0);
    static GESTURE: AtomicUsize = AtomicUsize::new(0);
    static OPERATION_CURSORS: OnceLock<[usize; 7]> = OnceLock::new();

    // UIA is still allowed for these applications. Extend this list to opt
    // additional programs out of synthetic keyboard input.
    const COPY_FALLBACK_BLOCKLIST: &[&str] = &[
        "WindowsTerminal.exe",
        "WindowsTerminalPreview.exe",
        "OpenConsole.exe",
        "conhost.exe",
        "cmd.exe",
        "powershell.exe",
        "pwsh.exe",
        "SnippingTool.exe",
        "ScreenClippingHost.exe",
    ];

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
        let _ = OPERATION_CURSORS.set(
            [
                IDC_CROSS,
                IDC_SIZE,
                IDC_SIZEALL,
                IDC_SIZENESW,
                IDC_SIZENS,
                IDC_SIZENWSE,
                IDC_SIZEWE,
            ]
            .map(|cursor| unsafe { LoadCursorW(std::ptr::null_mut(), cursor) } as usize),
        );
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
                if info.flags & LLMHF_INJECTED != 0 {
                    return CallNextHookEx(std::ptr::null_mut(), code, wparam, lparam);
                }
                let down = wparam as u32 == WM_LBUTTONDOWN;
                let gesture = if down {
                    GESTURE.fetch_add(1, Ordering::Relaxed).wrapping_add(1)
                } else {
                    GESTURE.load(Ordering::Relaxed)
                };
                let hit_window = WindowFromPoint(info.pt);
                let target_window = root_window(hit_window);
                let foreground_window = root_window(GetForegroundWindow());
                if tx
                    .try_send(MouseEvent {
                        x: info.pt.x,
                        y: info.pt.y,
                        down,
                        at: Instant::now(),
                        gesture,
                        operation_cursor: is_obvious_operation_cursor(),
                        hit_window: hit_window as isize,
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

    fn selection_worker(app: AppHandle, rx: mpsc::Receiver<MouseEvent>) {
        let com = ComApartment::initialize();
        let automation = com.as_ref().and_then(|_| create_automation());
        let mut pressed: Option<MouseEvent> = None;
        let mut last_click: Option<MouseEvent> = None;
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
                }
                continue;
            }
            let Some(start) = pressed.take() else {
                continue;
            };
            if own_click {
                continue;
            }
            if start.gesture != release.gesture {
                last_click = None;
                continue;
            }
            if start.operation_cursor {
                last_click = None;
                continue;
            }
            if start.target_window != release.target_window || release.target_window == 0 {
                last_click = None;
                continue;
            }
            let dragged = drag_reaches_threshold(start, release);
            let double_clicked = if dragged {
                last_click = None;
                false
            } else {
                let is_double = last_click
                    .take()
                    .is_some_and(|previous| is_system_double_click(previous, start));
                if !is_double {
                    last_click = Some(release);
                    continue;
                }
                true
            };
            if !crate::tray::selection_enabled()
                || !app.state::<crate::config::ConfigState>().get().enabled
            {
                continue;
            }
            if !gesture_is_current(release) {
                continue;
            }
            if hit_is_explicitly_non_client(start) || hit_is_explicitly_non_client(release) {
                continue;
            }
            // The low-level hook runs before the application receives button-up.
            thread::sleep(Duration::from_millis(if double_clicked { 45 } else { 20 }));
            if !gesture_is_current(release) {
                continue;
            }
            let Some(pid) = window_process_id(release.target_window as HWND) else {
                continue;
            };
            let text = automation
                .as_ref()
                .and_then(|uia| read_uia_selection(uia, pid));
            let text = if let Some(text) = text {
                Some(text)
            } else {
                copy_selection(release, pid)
            };
            let Some(text) = text else {
                continue;
            };
            if !gesture_is_current(release) {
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

    fn drag_reaches_threshold(start: MouseEvent, end: MouseEvent) -> bool {
        // Clamp before squaring so even extreme signed screen coordinates are safe.
        let dx = start.x.abs_diff(end.x).min(6);
        let dy = start.y.abs_diff(end.y).min(6);
        dx * dx + dy * dy >= 36
    }

    fn is_system_double_click(previous_release: MouseEvent, current_press: MouseEvent) -> bool {
        let elapsed = current_press
            .at
            .saturating_duration_since(previous_release.at);
        let timeout = Duration::from_millis(unsafe { GetDoubleClickTime() } as u64);
        let width = unsafe { GetSystemMetrics(SM_CXDOUBLECLK) }
            .unsigned_abs()
            .max(1);
        let height = unsafe { GetSystemMetrics(SM_CYDOUBLECLK) }
            .unsigned_abs()
            .max(1);
        elapsed <= timeout
            && previous_release.x.abs_diff(current_press.x) <= width
            && previous_release.y.abs_diff(current_press.y) <= height
    }

    fn is_obvious_operation_cursor() -> bool {
        let Some(cursors) = OPERATION_CURSORS.get() else {
            return false;
        };
        let mut cursor = CURSORINFO {
            cbSize: std::mem::size_of::<CURSORINFO>() as u32,
            ..unsafe { std::mem::zeroed() }
        };
        if unsafe { GetCursorInfo(&mut cursor) == 0 } || cursor.flags & CURSOR_SHOWING == 0 {
            return false;
        }
        cursors
            .iter()
            .any(|&handle| handle != 0 && cursor.hCursor as usize == handle)
    }

    fn hit_is_explicitly_non_client(event: MouseEvent) -> bool {
        let point = (((event.x as u32) & 0xffff) | (((event.y as u32) & 0xffff) << 16)) as LPARAM;
        let explicit_non_client = |hwnd: isize| -> Option<bool> {
            let mut hit = 0;
            let answered = unsafe {
                SendMessageTimeoutW(
                    hwnd as HWND,
                    WM_NCHITTEST,
                    0,
                    point,
                    SMTO_ABORTIFHUNG | SMTO_BLOCK | SMTO_ERRORONEXIT,
                    30,
                    &mut hit,
                )
            };
            if answered == 0 {
                return None;
            }
            let hit = hit as u32;
            Some(matches!(
                hit,
                HTCAPTION
                    | HTBORDER
                    | HTSIZE
                    | HTMINBUTTON
                    | HTMAXBUTTON
                    | HTCLOSE
                    | HTSYSMENU
                    | HTMENU
                    | HTHSCROLL
                    | HTVSCROLL
                    | HTLEFT
                    | HTRIGHT
                    | HTTOP
                    | HTTOPLEFT
                    | HTTOPRIGHT
                    | HTBOTTOM
                    | HTBOTTOMLEFT
                    | HTBOTTOMRIGHT
            ))
        };
        if event.hit_window == 0 || root_window(event.hit_window as HWND) != event.target_window {
            return false;
        }
        // A timeout or unsupported hit-test must not swallow normal selection. Only explicit
        // title-bar, window-control, scroll-bar or resize hit codes block the gesture.
        explicit_non_client(event.target_window) == Some(true)
            || (event.hit_window != event.target_window
                && explicit_non_client(event.hit_window) == Some(true))
    }

    fn gesture_is_current(event: MouseEvent) -> bool {
        GESTURE.load(Ordering::Relaxed) == event.gesture
            && root_window(unsafe { GetForegroundWindow() }) == event.target_window
    }

    fn window_process_id(hwnd: HWND) -> Option<u32> {
        let mut pid = 0;
        let thread_id = unsafe { GetWindowThreadProcessId(hwnd, &mut pid) };
        (thread_id != 0 && pid != 0).then_some(pid)
    }

    fn copy_fallback_allowed(pid: u32) -> bool {
        if COPY_FALLBACK_BLOCKLIST.is_empty() {
            return true;
        }
        let process = unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid) };
        if process.is_null() {
            crate::startup_log("selection copy fallback blocked: target process name unavailable");
            return false;
        }
        // QueryFullProcessImageNameW supports paths longer than MAX_PATH.
        let mut path = vec![0u16; 32_768];
        let mut len = path.len() as u32;
        let ok = unsafe {
            let ok = QueryFullProcessImageNameW(
                process,
                PROCESS_NAME_WIN32,
                path.as_mut_ptr(),
                &mut len,
            );
            CloseHandle(process);
            ok
        };
        if ok == 0 || len == 0 {
            crate::startup_log("selection copy fallback blocked: process name query failed");
            return false;
        }
        let path = String::from_utf16_lossy(&path[..len as usize]);
        let name = path.rsplit(['\\', '/']).next().unwrap_or_default();
        let allowed = !COPY_FALLBACK_BLOCKLIST
            .iter()
            .any(|blocked| name.eq_ignore_ascii_case(blocked));
        if !allowed {
            crate::startup_log(&format!("selection copy fallback blocked for {name}"));
        }
        allowed
    }

    struct ComApartment;

    impl ComApartment {
        fn initialize() -> Option<Self> {
            let result = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) };
            if result.is_ok() {
                Some(Self)
            } else {
                crate::startup_log(&format!(
                    "selection UIA COM initialization failed: {result:?}"
                ));
                None
            }
        }
    }

    impl Drop for ComApartment {
        fn drop(&mut self) {
            unsafe { CoUninitialize() };
        }
    }

    fn create_automation() -> Option<IUIAutomation> {
        let result: windows::core::Result<IUIAutomation> =
            unsafe { CoCreateInstance(&CUIAutomation8, None, CLSCTX_INPROC_SERVER) };
        match result {
            Ok(uia) => {
                if let Ok(settings) = uia.cast::<IUIAutomation2>() {
                    unsafe {
                        let _ = settings.SetConnectionTimeout(200);
                        let _ = settings.SetTransactionTimeout(200);
                    }
                }
                Some(uia)
            }
            Err(error) => {
                crate::startup_log(&format!("selection UIA initialization failed: {error}"));
                None
            }
        }
    }

    fn read_uia_selection(uia: &IUIAutomation, pid: u32) -> Option<String> {
        unsafe {
            let element = uia.GetFocusedElement().ok()?;
            if element.CurrentProcessId().ok()? as u32 != pid {
                return None;
            }
            let pattern: IUIAutomationTextPattern =
                element.GetCurrentPatternAs(UIA_TextPatternId).ok()?;
            let ranges = pattern.GetSelection().ok()?;
            let mut selected = Vec::new();
            for index in 0..ranges.Length().ok()? {
                if let Ok(text) = ranges.GetElement(index).and_then(|range| range.GetText(-1)) {
                    let text = text.to_string();
                    if !text.trim().is_empty() {
                        selected.push(text);
                    }
                }
            }
            (!selected.is_empty()).then(|| selected.join("\n"))
        }
    }

    fn copy_selection(event: MouseEvent, pid: u32) -> Option<String> {
        if !gesture_is_current(event) {
            crate::startup_log("selection copy fallback skipped: foreground window changed");
            return None;
        }
        if !copy_fallback_allowed(pid) {
            return None;
        }
        let foreground = unsafe { GetForegroundWindow() };
        if root_window(foreground) != event.target_window
            || window_process_id(foreground) != Some(pid)
        {
            crate::startup_log("selection copy fallback skipped: foreground process changed");
            return None;
        }
        let mut clipboard = match arboard::Clipboard::new() {
            Ok(clipboard) => clipboard,
            Err(error) => {
                crate::startup_log(&format!("selection clipboard open failed: {error}"));
                return None;
            }
        };
        let seq_before = unsafe { GetClipboardSequenceNumber() };
        // Reading a bitmap or screenshot as text fails normally. That must not block the
        // selection flow. Preserve text when it is available, otherwise let the sequence
        // number determine whether Ctrl+C produced a new clipboard value.
        let old_text = clipboard.get_text().ok();
        if unsafe { GetClipboardSequenceNumber() } != seq_before
            || !gesture_is_current(event)
            || [VK_CONTROL, VK_SHIFT, VK_MENU, VK_LWIN, VK_RWIN, b'C' as u16]
                .into_iter()
                .any(|key| unsafe { GetAsyncKeyState(key as i32) } < 0)
        {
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
            let release_keys = match sent {
                1 | 3 => &inputs[3..],
                2 => &inputs[2..],
                _ => return None,
            };
            unsafe {
                SendInput(
                    release_keys.len() as u32,
                    release_keys.as_ptr(),
                    std::mem::size_of::<INPUT>() as i32,
                );
            }
            return None;
        }
        let deadline = Instant::now() + Duration::from_millis(150);
        loop {
            let sequence = unsafe { GetClipboardSequenceNumber() };
            if sequence != 0 && sequence != seq_before {
                // An unrelated copy can also change the sequence number.
                if window_process_id(unsafe { GetClipboardOwner() }) != Some(pid) {
                    return None;
                }
                let copied_text = clipboard.get_text().ok();
                if unsafe { GetClipboardSequenceNumber() } == sequence {
                    if let Some(previous) = old_text
                        .as_ref()
                        .filter(|previous| copied_text.as_ref() != Some(*previous))
                    {
                        // Keep the original text and exclude the restoration write from history.
                        let restore = clipboard.set().exclude_from_history();
                        if unsafe { GetClipboardSequenceNumber() } == sequence {
                            if let Err(error) = restore.text(previous.as_str()) {
                                crate::startup_log(&format!(
                                    "selection clipboard restore failed: {error}"
                                ));
                            }
                        }
                    }
                    return copied_text.filter(|text| !text.trim().is_empty());
                }
            }
            let remaining = deadline.saturating_duration_since(Instant::now());
            if remaining.is_zero() {
                crate::startup_log(
                    "selection copy fallback ended: no changed non-empty clipboard text",
                );
                return None;
            }
            thread::sleep(remaining.min(Duration::from_millis(15)));
        }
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
