use tray_icon::{
    menu::{Menu, MenuEvent, MenuItem},
    MouseButton, TrayIcon, TrayIconBuilder, TrayIconEvent,
};

pub struct AppTray {
    icon: TrayIcon,
    quit: MenuItem,
}

pub enum TrayEvent {
    Settings,
    None,
}

impl AppTray {
    pub fn new() -> Result<Self, String> {
        let menu = Menu::new();

        let quit = MenuItem::new(crate::language::tr("結束", "Quit"), true, None);
        menu.append(&quit).map_err(|e| format!("Menu: {e}"))?;

        let icon = create_app_icon();

        let tray = TrayIconBuilder::new()
            .with_menu(Box::new(menu))
            .with_menu_on_left_click(false)
            .with_tooltip("Capture")
            .with_icon(icon)
            .build()
            .map_err(|e| format!("Tray build: {e}"))?;

        Ok(Self { icon: tray, quit })
    }

    pub fn refresh_language(&self) {
        self.quit.set_text(crate::language::tr("結束", "Quit"));
    }

    /// 取出下一個有意義的托盤事件；呼叫端重複呼叫直到 `None`。
    /// 主迴圈只在有訊息時醒來，因此必須清空通道，不能每次只取一筆。
    pub fn poll_event(&self) -> TrayEvent {
        #[cfg(windows)]
        if crate::instance::take_exit_request() {
            return self.quit();
        }
        // Double-click on tray icon → Settings；移入、移動等事件略過。
        while let Ok(event) = TrayIconEvent::receiver().try_recv() {
            if let TrayIconEvent::DoubleClick {
                button: MouseButton::Left,
                ..
            } = event
            {
                return TrayEvent::Settings;
            }
        }

        // Right-click context menu events
        while let Ok(event) = MenuEvent::receiver().try_recv() {
            if event.id() == self.quit.id() {
                return self.quit();
            }
        }
        TrayEvent::None
    }

    fn quit(&self) -> TrayEvent {
        #[cfg(windows)]
        if !crate::ref_board::save_before_exit() {
            return TrayEvent::None;
        }
        log::info!("Quit requested: exiting process");
        let _ = self.icon.set_visible(false);
        std::process::exit(0);
    }
}

fn create_app_icon() -> tray_icon::Icon {
    let rgba = include_bytes!("../assets/capture-tray-32.rgba").to_vec();
    tray_icon::Icon::from_rgba(rgba, 32, 32).expect("embedded tray icon must be valid RGBA")
}
