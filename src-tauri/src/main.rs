#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

#[cfg(windows)]
fn show_startup_error(error: &str) {
    use windows_sys::Win32::UI::WindowsAndMessaging::{MessageBoxW, MB_ICONERROR, MB_OK};
    let title: Vec<u16> = "MiniTrans 启动失败\0".encode_utf16().collect();
    let message: Vec<u16> = format!(
        "MiniTrans 未能启动。\n\n{error}\n\n日志位置：%LOCALAPPDATA%\\MiniTrans\\startup.log\0"
    )
    .encode_utf16()
    .collect();
    unsafe {
        MessageBoxW(
            std::ptr::null_mut(),
            message.as_ptr(),
            title.as_ptr(),
            MB_OK | MB_ICONERROR,
        );
    }
}

#[cfg(not(windows))]
fn show_startup_error(_: &str) {}

fn main() {
    minitrans_lib::startup_log("stage=main.entry");
    std::panic::set_hook(Box::new(|panic| {
        minitrans_lib::startup_log(&format!("panic: {panic}"));
        eprintln!("{panic}");
        if let Some(message) = panic
            .payload()
            .downcast_ref::<String>()
            .map(String::as_str)
            .or_else(|| panic.payload().downcast_ref::<&str>().copied())
            .and_then(|message| message.strip_prefix("Failed to setup app: "))
        {
            show_startup_error(message);
        }
    }));
    minitrans_lib::startup_log("stage=panic_handler.installed");
    minitrans_lib::startup_log("stage=tauri.run.begin");
    if let Err(error) = minitrans_lib::run() {
        minitrans_lib::startup_log(&format!("startup failed: {error}"));
        eprintln!("MiniTrans: {error}");
        show_startup_error(&error.to_string());
        std::process::exit(1);
    }
    minitrans_lib::startup_log("stage=tauri.run.returned");
}
