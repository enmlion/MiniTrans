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
    use std::{
        sync::{
            atomic::{AtomicUsize, Ordering},
            mpsc, OnceLock,
        },
        thread,
        time::{Duration, Instant},
    };
    use tauri::{AppHandle, Emitter, Manager};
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
        Foundation::{
            CloseHandle, GetLastError, GlobalFree, SetLastError, HWND, LPARAM, LRESULT, WPARAM,
        },
        Globalization::{MultiByteToWideChar, CP_ACP},
        System::{
            DataExchange::{
                CloseClipboard, EmptyClipboard, EnumClipboardFormats, GetClipboardData,
                GetClipboardOwner, GetClipboardSequenceNumber, OpenClipboard,
                RegisterClipboardFormatW, SetClipboardData,
            },
            Memory::{GlobalAlloc, GlobalLock, GlobalSize, GlobalUnlock, GMEM_MOVEABLE},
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
                CallNextHookEx, CopyImage, DispatchMessageW, GetAncestor, GetCursorInfo,
                GetForegroundWindow, GetMessageW, GetSystemMetrics, GetWindowThreadProcessId,
                LoadCursorW, SendMessageTimeoutW, SetWindowsHookExW, TranslateMessage,
                UnhookWindowsHookEx, WindowFromPoint, CURSORINFO, CURSOR_SHOWING, GA_ROOT,
                HTBORDER, HTBOTTOM, HTBOTTOMLEFT, HTBOTTOMRIGHT, HTCAPTION, HTCLOSE, HTHSCROLL,
                HTLEFT, HTMAXBUTTON, HTMENU, HTMINBUTTON, HTRIGHT, HTSIZE, HTSYSMENU, HTTOP,
                HTTOPLEFT, HTTOPRIGHT, HTVSCROLL, IDC_CROSS, IDC_SIZE, IDC_SIZEALL, IDC_SIZENESW,
                IDC_SIZENS, IDC_SIZENWSE, IDC_SIZEWE, IMAGE_BITMAP, LLMHF_INJECTED,
                LR_CREATEDIBSECTION, MSG, MSLLHOOKSTRUCT, SMTO_ABORTIFHUNG, SMTO_BLOCK,
                SMTO_ERRORONEXIT, SM_CXDOUBLECLK, SM_CYDOUBLECLK, WH_MOUSE_LL, WM_LBUTTONDOWN,
                WM_LBUTTONUP, WM_NCHITTEST, WM_QUIT,
            },
        },
    };

    const CF_TEXT: u32 = 1;
    const CF_UNICODETEXT: u32 = 13;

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
                copy_selection(&app, release, pid)
            };
            let Some(text) = text else {
                continue;
            };
            if !gesture_is_current(release) {
                continue;
            }

            if let Some(toolbar) = app.get_webview_window("toolbar") {
                let scale = toolbar.scale_factor().unwrap_or(1.0);
                // Match the toolbar root's 32px top padding for hover tooltips.
                let pill_inset = (32.0 * scale).round() as i32;
                let pill_height = (36.0 * scale).round() as i32;
                let mut position = tauri::PhysicalPosition::new(
                    release.x.saturating_add(8),
                    release
                        .y
                        .saturating_sub(pill_height)
                        .saturating_sub(8)
                        .saturating_sub(pill_inset),
                );
                if let Ok(Some(monitor)) =
                    toolbar.monitor_from_point(release.x.into(), release.y.into())
                {
                    let top = monitor
                        .work_area()
                        .position
                        .y
                        .saturating_add((12.0 * monitor.scale_factor()).round() as i32);
                    if position.y.saturating_add(pill_inset) < top {
                        position.y = release.y.saturating_add(8).saturating_sub(pill_inset);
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
                if let Err(error) = app.emit_to("toolbar", "minitrans://toolbar-selection", ()) {
                    crate::startup_log(&format!("selection toolbar reset event failed: {error}"));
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

    #[derive(Debug)]
    enum ClipboardFormatBackup {
        Global { format: u32, bytes: Vec<u8> },
        Bitmap { format: u32, handle: isize },
    }

    struct ClipboardBackup {
        formats: Vec<ClipboardFormatBackup>,
        complete: bool,
    }

    impl Drop for ClipboardBackup {
        fn drop(&mut self) {
            for format in &self.formats {
                if let ClipboardFormatBackup::Bitmap { handle, .. } = format {
                    unsafe { windows_sys::Win32::Graphics::Gdi::DeleteObject(*handle as _) };
                }
            }
        }
    }

    impl ClipboardBackup {
        fn capture(owner: HWND) -> Result<(Self, u32), String> {
            let mut opened = false;
            for attempt in 0..4 {
                if unsafe { OpenClipboard(owner) } != 0 {
                    opened = true;
                    break;
                }
                if attempt < 3 {
                    thread::sleep(Duration::from_millis(12));
                }
            }
            if !opened {
                return Err(format!(
                    "cannot open clipboard for backup after retries: {}",
                    std::io::Error::last_os_error()
                ));
            }
            let captured = (|| {
                let mut backup = ClipboardBackup {
                    formats: Vec::new(),
                    complete: true,
                };
                let mut available_formats = Vec::new();
                let mut format = 0;
                loop {
                    unsafe { SetLastError(0) };
                    let next = unsafe { EnumClipboardFormats(format) };
                    if next == 0 {
                        if unsafe { GetLastError() } != 0 {
                            backup.complete = false;
                            crate::startup_log(
                                "selection clipboard backup: format enumeration ended with an error; continuing with captured formats",
                            );
                        }
                        break;
                    }
                    available_formats.push(next);
                    format = next;
                }

                let png = registered_clipboard_format("PNG");
                let preferred_image = [png, 17, 8, 2, 130]
                    .into_iter()
                    .find(|candidate| *candidate != 0 && available_formats.contains(candidate));
                let mut total_bytes = 0usize;
                for next in available_formats {
                    if [png, 17, 8, 2, 130].contains(&next)
                        && preferred_image.is_some_and(|preferred| preferred != next)
                    {
                        continue;
                    }
                    let handle = unsafe { GetClipboardData(next) };
                    if handle.is_null() {
                        backup.complete = false;
                        crate::startup_log(&format!(
                            "selection clipboard backup skipped unreadable format {next}"
                        ));
                        continue;
                    }
                    if next == 2 || next == 130 {
                        let bitmap =
                            unsafe { CopyImage(handle, IMAGE_BITMAP, 0, 0, LR_CREATEDIBSECTION) };
                        if bitmap.is_null() {
                            backup.complete = false;
                            crate::startup_log(&format!(
                                "selection clipboard backup skipped unreadable bitmap format {next}"
                            ));
                            continue;
                        }
                        backup.formats.push(ClipboardFormatBackup::Bitmap {
                            format: next,
                            handle: bitmap as isize,
                        });
                    } else {
                        let size = unsafe { GlobalSize(handle) };
                        if size == 0
                            || size > 64 * 1024 * 1024
                            || total_bytes.saturating_add(size) > 256 * 1024 * 1024
                        {
                            backup.complete = false;
                            crate::startup_log(&format!(
                                "selection clipboard backup skipped oversized format {next} ({size} bytes)"
                            ));
                            continue;
                        }
                        let data = unsafe { GlobalLock(handle) };
                        if data.is_null() {
                            backup.complete = false;
                            crate::startup_log(&format!(
                                "selection clipboard backup skipped locked format {next}"
                            ));
                            continue;
                        }
                        let bytes =
                            unsafe { std::slice::from_raw_parts(data.cast::<u8>(), size) }.to_vec();
                        unsafe { GlobalUnlock(handle) };
                        total_bytes += size;
                        backup.formats.push(ClipboardFormatBackup::Global {
                            format: next,
                            bytes,
                        });
                    }
                }
                Ok((backup, unsafe { GetClipboardSequenceNumber() }))
            })();
            unsafe { CloseClipboard() };
            captured
        }

        fn restore(&self, owner: HWND) -> Result<(), String> {
            if !self.complete {
                return Err(
                    "clipboard backup was incomplete; refusing to replace original clipboard data"
                        .to_string(),
                );
            }
            if unsafe { OpenClipboard(owner) } == 0 {
                return Err(format!(
                    "cannot open clipboard for restore: {}",
                    std::io::Error::last_os_error()
                ));
            }
            let restored = (|| {
                // Exclude the temporary Ctrl+C payload from Windows clipboard history before
                // replacing it. Windows cannot remove an item already saved in Win+V.
                if !set_history_exclusion_marker() {
                    crate::startup_log("selection clipboard history exclusion marker unavailable");
                }
                if unsafe { EmptyClipboard() } == 0 {
                    return Err("cannot clear temporary selection from clipboard".to_string());
                }
                for item in &self.formats {
                    match item {
                        ClipboardFormatBackup::Global { format, bytes } => {
                            let memory = unsafe { GlobalAlloc(GMEM_MOVEABLE, bytes.len()) };
                            if memory.is_null() {
                                return Err(format!("cannot allocate clipboard format {format}"));
                            }
                            let destination = unsafe { GlobalLock(memory) };
                            if destination.is_null() {
                                unsafe { GlobalFree(memory) };
                                return Err(format!("cannot lock clipboard format {format}"));
                            }
                            unsafe {
                                std::ptr::copy_nonoverlapping(
                                    bytes.as_ptr(),
                                    destination.cast::<u8>(),
                                    bytes.len(),
                                );
                                GlobalUnlock(memory);
                            }
                            if unsafe { SetClipboardData(*format, memory) }.is_null() {
                                unsafe { GlobalFree(memory) };
                                return Err(format!("cannot restore clipboard format {format}"));
                            }
                        }
                        ClipboardFormatBackup::Bitmap { format, handle } => {
                            let bitmap = unsafe {
                                CopyImage(*handle as _, IMAGE_BITMAP, 0, 0, LR_CREATEDIBSECTION)
                            };
                            if bitmap.is_null() {
                                return Err(format!("cannot duplicate clipboard bitmap {format}"));
                            }
                            if unsafe { SetClipboardData(*format, bitmap) }.is_null() {
                                unsafe {
                                    windows_sys::Win32::Graphics::Gdi::DeleteObject(bitmap as _)
                                };
                                return Err(format!("cannot restore clipboard bitmap {format}"));
                            }
                        }
                    }
                }
                if !self.formats.is_empty() && !set_history_exclusion_marker() {
                    crate::startup_log("selection restore history exclusion marker unavailable");
                }
                Ok(())
            })();
            unsafe { CloseClipboard() };
            restored
        }
    }

    fn history_marker_format() -> u32 {
        registered_clipboard_format("CanIncludeInClipboardHistory")
    }

    fn registered_clipboard_format(name: &str) -> u32 {
        let name: Vec<u16> = name.encode_utf16().chain(std::iter::once(0)).collect();
        unsafe { RegisterClipboardFormatW(name.as_ptr()) }
    }

    fn set_history_exclusion_marker() -> bool {
        let format = history_marker_format();
        if format == 0 {
            return false;
        }
        let memory = unsafe { GlobalAlloc(GMEM_MOVEABLE, std::mem::size_of::<u32>()) };
        if memory.is_null() {
            return false;
        }
        let destination = unsafe { GlobalLock(memory) };
        if destination.is_null() {
            unsafe { GlobalFree(memory) };
            return false;
        }
        unsafe {
            *destination.cast::<u32>() = 0;
            GlobalUnlock(memory);
        }
        if unsafe { SetClipboardData(format, memory) }.is_null() {
            unsafe { GlobalFree(memory) };
            false
        } else {
            true
        }
    }

    struct ClipboardRestoreGuard {
        backup: Option<ClipboardBackup>,
        owner: HWND,
        target_pid: u32,
        original_sequence: u32,
        changed_sequence: Option<u32>,
    }

    impl ClipboardRestoreGuard {
        fn observe_target_copy(&mut self) {
            let sequence = unsafe { GetClipboardSequenceNumber() };
            let clipboard_owner = unsafe { GetClipboardOwner() };
            if sequence != self.original_sequence
                && clipboard_owned_by_target(clipboard_owner, self.target_pid)
            {
                self.changed_sequence = Some(sequence);
            }
        }
    }

    impl Drop for ClipboardRestoreGuard {
        fn drop(&mut self) {
            self.observe_target_copy();
            let Some(mut expected_sequence) = self.changed_sequence else {
                return;
            };
            let Some(backup) = self.backup.take() else {
                crate::startup_log(
                    "selection clipboard restore skipped because the original clipboard could not be backed up",
                );
                return;
            };
            if !backup.complete {
                crate::startup_log(
                    "selection clipboard restore skipped because the captured clipboard formats were incomplete",
                );
                return;
            }
            let owner = self.owner as isize;
            let target_pid = self.target_pid;
            if let Err(error) = thread::Builder::new()
                .name("minitrans-clipboard-restore".into())
                .spawn(move || {
                    for attempt in 0..3 {
                        if unsafe { GetClipboardSequenceNumber() } != expected_sequence {
                            return;
                        }
                        match backup.restore(owner as HWND) {
                            Ok(()) => return,
                            Err(error) => crate::startup_log(&format!(
                                "selection clipboard restore attempt {} failed: {error}",
                                attempt + 1
                            )),
                        }
                        if attempt < 2 {
                            thread::sleep(Duration::from_millis(20));
                            let clipboard_owner = unsafe { GetClipboardOwner() };
                            if clipboard_owner as isize != owner
                                && !clipboard_owned_by_target(clipboard_owner, target_pid)
                            {
                                return;
                            }
                            expected_sequence = unsafe { GetClipboardSequenceNumber() };
                        }
                    }
                })
            {
                crate::startup_log(&format!(
                    "selection clipboard restore worker could not start: {error}"
                ));
            }
        }
    }

    fn read_unicode_clipboard_text() -> Option<String> {
        let mut opened = false;
        for attempt in 0..4 {
            if unsafe { OpenClipboard(std::ptr::null_mut()) } != 0 {
                opened = true;
                break;
            }
            if attempt < 3 {
                thread::sleep(Duration::from_millis(10));
            }
        }
        if !opened {
            crate::startup_log(&format!(
                "selection clipboard text read failed: OpenClipboard remained busy: {}",
                std::io::Error::last_os_error()
            ));
            return None;
        }

        let result = unsafe {
            let unicode_data = GetClipboardData(CF_UNICODETEXT);
            if !unicode_data.is_null() {
                let size = GlobalSize(unicode_data);
                if size < std::mem::size_of::<u16>() || size > 4 * 1024 * 1024 {
                    None
                } else {
                    let pointer = GlobalLock(unicode_data).cast::<u16>();
                    if pointer.is_null() {
                        None
                    } else {
                        let units =
                            std::slice::from_raw_parts(pointer, size / std::mem::size_of::<u16>());
                        let length = units
                            .iter()
                            .position(|unit| *unit == 0)
                            .unwrap_or(units.len());
                        let text = String::from_utf16_lossy(&units[..length]);
                        GlobalUnlock(unicode_data);
                        Some(text)
                    }
                }
            } else {
                let ansi_data = GetClipboardData(CF_TEXT);
                if ansi_data.is_null() {
                    None
                } else {
                    let size = GlobalSize(ansi_data);
                    if size == 0 || size > 4 * 1024 * 1024 {
                        None
                    } else {
                        let pointer = GlobalLock(ansi_data).cast::<u8>();
                        if pointer.is_null() {
                            None
                        } else {
                            let bytes = std::slice::from_raw_parts(pointer, size);
                            let length = bytes.iter().position(|byte| *byte == 0).unwrap_or(size);
                            let bytes = &bytes[..length];
                            let wide_len = MultiByteToWideChar(
                                CP_ACP,
                                0,
                                bytes.as_ptr(),
                                bytes.len().min(i32::MAX as usize) as i32,
                                std::ptr::null_mut(),
                                0,
                            );
                            let text = if wide_len <= 0 {
                                None
                            } else {
                                let mut wide = vec![0u16; wide_len as usize];
                                let converted = MultiByteToWideChar(
                                    CP_ACP,
                                    0,
                                    bytes.as_ptr(),
                                    bytes.len().min(i32::MAX as usize) as i32,
                                    wide.as_mut_ptr(),
                                    wide_len,
                                );
                                (converted == wide_len).then(|| String::from_utf16_lossy(&wide))
                            };
                            GlobalUnlock(ansi_data);
                            text
                        }
                    }
                }
            }
        };
        unsafe { CloseClipboard() };
        result
    }

    fn clipboard_owned_by_target(owner: HWND, pid: u32) -> bool {
        window_process_id(owner) == Some(pid)
            || (owner.is_null() && window_process_id(unsafe { GetForegroundWindow() }) == Some(pid))
    }

    fn clipboard_owner_window(app: &AppHandle) -> Option<HWND> {
        app.get_webview_window("toolbar")
            .or_else(|| app.get_webview_window("settings"))
            .and_then(|window| window.hwnd().ok())
            .map(|window| window.0)
    }

    fn copy_selection(app: &AppHandle, event: MouseEvent, pid: u32) -> Option<String> {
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
        let owner = clipboard_owner_window(app)?;
        let (backup, seq_before) = match ClipboardBackup::capture(owner) {
            Ok((backup, sequence)) => (Some(backup), sequence),
            Err(error) => {
                crate::startup_log(&format!(
                    "selection clipboard backup failed; continuing Ctrl+C capture without restore: {error}"
                ));
                (None, unsafe { GetClipboardSequenceNumber() })
            }
        };
        if unsafe { GetClipboardSequenceNumber() } != seq_before
            || !gesture_is_current(event)
            || [VK_CONTROL, VK_SHIFT, VK_MENU, VK_LWIN, VK_RWIN, b'C' as u16]
                .into_iter()
                .any(|key| unsafe { GetAsyncKeyState(key as i32) } < 0)
        {
            return None;
        }
        let mut restore = ClipboardRestoreGuard {
            backup,
            owner,
            target_pid: pid,
            original_sequence: seq_before,
            changed_sequence: None,
        };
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
            if sent > 0 {
                let release_keys = if sent >= 3 {
                    &inputs[3..]
                } else {
                    &inputs[2..]
                };
                unsafe {
                    SendInput(
                        release_keys.len() as u32,
                        release_keys.as_ptr(),
                        std::mem::size_of::<INPUT>() as i32,
                    );
                }
                let release_deadline = Instant::now() + Duration::from_millis(150);
                while Instant::now() < release_deadline {
                    restore.observe_target_copy();
                    if restore.changed_sequence.is_some() {
                        break;
                    }
                    thread::sleep(Duration::from_millis(15));
                }
            }
            return None;
        }
        let deadline = Instant::now() + Duration::from_millis(250);
        let mut saw_sequence_change = false;
        let mut saw_empty_text = false;
        loop {
            let sequence = unsafe { GetClipboardSequenceNumber() };
            restore.observe_target_copy();
            if sequence != 0 && sequence != seq_before {
                saw_sequence_change = true;
                // An unrelated copy can also change the sequence number.
                if window_process_id(unsafe { GetClipboardOwner() }) != Some(pid) {
                    crate::startup_log(
                        "selection copy fallback: clipboard sequence changed but the new owner is not the target process",
                    );
                } else {
                    match read_unicode_clipboard_text() {
                        Some(text) if !text.trim().is_empty() => {
                            if unsafe { GetClipboardSequenceNumber() } == sequence {
                                return Some(text);
                            }
                        }
                        Some(_) => saw_empty_text = true,
                        None => saw_empty_text = true,
                    }
                }
            }
            let remaining = deadline.saturating_duration_since(Instant::now());
            if remaining.is_zero() {
                if !saw_sequence_change {
                    crate::startup_log(
                        "selection copy fallback failed: clipboard sequence number did not change after Ctrl+C",
                    );
                } else if saw_empty_text {
                    crate::startup_log(
                        "selection copy fallback failed: clipboard sequence changed but CF_UNICODETEXT was empty or unavailable",
                    );
                } else {
                    crate::startup_log(
                        "selection copy fallback failed: clipboard changed without readable text from the target process",
                    );
                }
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
