//! Notification-area icon. Windows only; every other system gets a stub, so
//! the app code stays the same.

/// What the user asked for in the tray menu.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Action {
    /// Show the bar, or hide it when it is already up.
    ToggleShow,
    /// Show the bar and open the settings panel.
    Settings,
    /// Fetch again and reconnect the stream.
    Reload,
    /// Save, remove the icon and close the process.
    Quit,
}

#[cfg(windows)]
mod imp {
    use super::Action;
    use tray_icon::menu::{Menu, MenuEvent, MenuItem, PredefinedMenuItem};
    use tray_icon::{Icon, MouseButton, MouseButtonState, TrayIcon, TrayIconBuilder, TrayIconEvent};

    pub struct Tray {
        icon: TrayIcon,
        show: MenuItem,
        settings: MenuItem,
        reload: MenuItem,
        quit: MenuItem,
    }

    impl Tray {
        /// Build the icon and its menu. Returns `None` when the shell refuses
        /// the icon, so a tray problem never stops the bar from running.
        pub fn new(rgba: &[u8], width: u32, height: u32) -> Option<Self> {
            let pixels = rgba.to_vec();
            let built = std::panic::catch_unwind(move || -> Result<Self, String> {
                let icon = Icon::from_rgba(pixels, width, height).map_err(|err| err.to_string())?;
                let menu = Menu::new();
                let show = MenuItem::new("Show / Hide the bar", true, None);
                let settings = MenuItem::new("Settings…", true, None);
                let reload = MenuItem::new("Reload quotes", true, None);
                let separator = PredefinedMenuItem::separator();
                let quit = MenuItem::new("Quit Tickerbar", true, None);
                for item in [
                    menu.append(&show),
                    menu.append(&settings),
                    menu.append(&reload),
                    menu.append(&separator),
                    menu.append(&quit),
                ] {
                    item.map_err(|err| err.to_string())?;
                }
                let icon = TrayIconBuilder::new()
                    .with_menu(Box::new(menu))
                    .with_tooltip("Tickerbar")
                    .with_icon(icon)
                    .build()
                    .map_err(|err| err.to_string())?;
                Ok(Self {
                    icon,
                    show,
                    settings,
                    reload,
                    quit,
                })
            });
            match built {
                Ok(Ok(tray)) => Some(tray),
                _ => None,
            }
        }

        /// Drain what happened since the last call.
        pub fn poll(&mut self) -> Vec<Action> {
            let mut actions = Vec::new();
            while let Ok(event) = MenuEvent::receiver().try_recv() {
                let id = event.id();
                if id == self.show.id() {
                    actions.push(Action::ToggleShow);
                } else if id == self.settings.id() {
                    actions.push(Action::Settings);
                } else if id == self.reload.id() {
                    actions.push(Action::Reload);
                } else if id == self.quit.id() {
                    actions.push(Action::Quit);
                }
            }
            while let Ok(event) = TrayIconEvent::receiver().try_recv() {
                if let TrayIconEvent::Click {
                    button: MouseButton::Left,
                    button_state: MouseButtonState::Up,
                    ..
                } = event
                {
                    actions.push(Action::ToggleShow);
                }
            }
            actions
        }

        /// Remove the icon from the notification area now.
        pub fn remove(self) {
            drop(self.icon);
        }
    }
}

#[cfg(not(windows))]
mod imp {
    use super::Action;

    /// No notification area outside Windows.
    pub struct Tray(());

    impl Tray {
        pub fn new(_rgba: &[u8], _width: u32, _height: u32) -> Option<Self> {
            None
        }

        pub fn poll(&mut self) -> Vec<Action> {
            Vec::new()
        }

        pub fn remove(self) {}
    }
}

pub use imp::Tray;
