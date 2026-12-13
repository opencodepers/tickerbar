//! Notification-area icon. Windows only; every other system gets a stub, so
//! the app code stays the same.

/// What the user asked for in the tray menu.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Action {
    /// Show the bar, or hide it when it is already visible.
    ToggleShow,
    /// Pin the bar on top, or let it go behind other windows.
    TogglePin,
    /// Save and exit.
    Quit,
}

#[cfg(windows)]
mod imp {
    use super::Action;
    use tray_icon::menu::{CheckMenuItem, Menu, MenuEvent, MenuItem, PredefinedMenuItem};
    use tray_icon::{Icon, MouseButton, MouseButtonState, TrayIcon, TrayIconBuilder, TrayIconEvent};

    pub struct Tray {
        icon: TrayIcon,
        show: MenuItem,
        pin: CheckMenuItem,
        quit: MenuItem,
    }

    impl Tray {
        /// Build the icon and its menu.
        pub fn new(rgba: &[u8], width: u32, height: u32, pinned: bool) -> Option<Self> {
            let pixels = rgba.to_vec();
            let built = std::panic::catch_unwind(move || -> Result<Self, String> {
                let icon = Icon::from_rgba(pixels, width, height).map_err(|err| err.to_string())?;
                let menu = Menu::new();
                let show = MenuItem::new("Hide bar", true, None);
                let pin = CheckMenuItem::new("Pin on top", true, pinned, None);
                let quit = MenuItem::new("Quit", true, None);
                for item in [
                    menu.append(&show),
                    menu.append(&pin),
                    menu.append(&PredefinedMenuItem::separator()),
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
                Ok(Self { icon, show, pin, quit })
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
                } else if id == self.pin.id() {
                    actions.push(Action::TogglePin);
                } else if id == self.quit.id() {
                    actions.push(Action::Quit);
                }
            }
            while let Ok(event) = TrayIconEvent::receiver().try_recv() {
                match event {
                    TrayIconEvent::DoubleClick { .. } => actions.push(Action::ToggleShow),
                    TrayIconEvent::Click {
                        button: MouseButton::Left,
                        button_state: MouseButtonState::Up,
                        ..
                    } => {}
                    _ => {}
                }
            }
            actions
        }

        /// Update the show/hide label to match the bar's state.
        pub fn set_show_label(&mut self, hidden: bool) {
            let text = if hidden { "Show bar" } else { "Hide bar" };
            self.show.set_text(text);
        }

        /// Update the pin check mark.
        pub fn set_pin_checked(&mut self, pinned: bool) {
            self.pin.set_checked(pinned);
        }

        /// The label the show item would carry for a given state.
        pub fn show_label(hidden: bool) -> &'static str {
            if hidden { "Show bar" } else { "Hide bar" }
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
        pub fn new(_rgba: &[u8], _width: u32, _height: u32, _pinned: bool) -> Option<Self> {
            None
        }

        pub fn poll(&mut self) -> Vec<Action> {
            Vec::new()
        }

        pub fn set_show_label(&mut self, _hidden: bool) {}

        pub fn set_pin_checked(&mut self, _pinned: bool) {}

        pub fn show_label(hidden: bool) -> &'static str {
            if hidden { "Show bar" } else { "Hide bar" }
        }

        pub fn remove(self) {}
    }
}

pub use imp::Tray;
