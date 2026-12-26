use std::sync::atomic::{AtomicBool, Ordering};
use tauri::{
    menu::{Menu, MenuItem},
    tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent},
};

static SELECTION_ENABLED: AtomicBool = AtomicBool::new(true);
static TRAY_INSTALLED: AtomicBool = AtomicBool::new(false);
static TRAY_VISIBLE: AtomicBool = AtomicBool::new(false);

pub fn is_visible() -> bool {
    TRAY_VISIBLE.load(Ordering::Acquire)
}

pub fn install(app: &tauri::AppHandle) -> tauri::Result<()> {
    if TRAY_INSTALLED.load(Ordering::Acquire) {
        return Ok(());
    }
    let icon = tray_icon()?;
    let toggle = MenuItem::with_id(app, "toggle", "启用/暂停划词", true, None::<&str>)?;
    let settings = MenuItem::with_id(app, "settings", "设置", true, None::<&str>)?;
    let quit = MenuItem::with_id(app, "quit", "退出", true, None::<&str>)?;
    let menu = Menu::with_items(app, &[&toggle, &settings, &quit])?;
    let tray = TrayIconBuilder::with_id("minitrans-tray")
        .icon(icon)
        .tooltip("MiniTrans")
        .menu(&menu)
        .show_menu_on_left_click(false)
        .on_tray_icon_event(|tray, event| match event {
            TrayIconEvent::Click {
                button: MouseButton::Left,
                button_state: MouseButtonState::Up,
                ..
            }
            | TrayIconEvent::DoubleClick {
                button: MouseButton::Left,
                ..
            } => {
                if let Err(error) = crate::present_dictionary_window(tray.app_handle()) {
                    crate::startup_log(&format!("could not open dictionary from tray: {error}"));
                }
            }
            _ => {}
        })
        .on_menu_event(|app, event| match event.id().as_ref() {
            "toggle" => {
                SELECTION_ENABLED.store(
                    !SELECTION_ENABLED.load(Ordering::Relaxed),
                    Ordering::Relaxed,
                );
            }
            "settings" => {
                if let Err(error) = crate::present_settings_window(app) {
                    crate::startup_log(&format!("could not present settings window: {error}"));
                }
            }
            "quit" => app.exit(0),
            _ => {}
        })
        .build(app)?;
    tray.set_visible(true)?;
    tray.set_tooltip(Some("MiniTrans"))?;
    TRAY_VISIBLE.store(true, Ordering::Release);
    crate::startup_log(&format!("system tray created and visible: {:?}", tray.id()));
    TRAY_INSTALLED.store(true, Ordering::Release);
    Ok(())
}

pub fn app_icon() -> tauri::Result<tauri::image::Image<'static>> {
    tauri::image::Image::from_bytes(include_bytes!("../icons/icon.ico"))
}

fn tray_icon() -> tauri::Result<tauri::image::Image<'static>> {
    tauri::image::Image::from_bytes(include_bytes!("../icons/tray-icon.png"))
}

pub fn selection_enabled() -> bool {
    SELECTION_ENABLED.load(Ordering::Relaxed)
}

#[cfg(test)]
mod tests {
    #[test]
    fn app_icon_decodes_largest_embedded_frame() {
        let icon = super::app_icon().expect("the bundled application icon should decode");
        assert_eq!((icon.width(), icon.height()), (256, 256));
    }
}
