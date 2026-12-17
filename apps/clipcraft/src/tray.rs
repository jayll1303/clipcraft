//! The tray icon: left click shows the window; the menu shows it, pauses
//! capture or quits.

use tray_icon::menu::{CheckMenuItem, Menu, MenuEvent, MenuItem, PredefinedMenuItem};
use tray_icon::{Icon, MouseButton, MouseButtonState, TrayIcon, TrayIconBuilder, TrayIconEvent};

use crate::{AppEvent, EventSender, app_icon};

pub struct Tray {
    _icon: TrayIcon,
    pause: CheckMenuItem,
}

impl Tray {
    pub fn create(events: &EventSender) -> Result<Tray, String> {
        let show = MenuItem::new("Show ClipCraft", true, None);
        let pause = CheckMenuItem::new("Pause capture", true, false, None);
        let quit = MenuItem::new("Quit", true, None);
        let menu = Menu::with_items(&[&show, &pause, &PredefinedMenuItem::separator(), &quit])
            .map_err(|e| e.to_string())?;
        let icon = Icon::from_rgba(app_icon::rgba(), app_icon::SIZE, app_icon::SIZE).map_err(|e| e.to_string())?;
        let tray = TrayIconBuilder::new()
            .with_tooltip("ClipCraft")
            .with_icon(icon)
            .with_menu(Box::new(menu))
            .with_menu_on_left_click(false)
            .build()
            .map_err(|e| e.to_string())?;

        let (show_id, pause_id, quit_id) = (show.id().clone(), pause.id().clone(), quit.id().clone());
        let on_menu = events.clone();
        MenuEvent::set_event_handler(Some(std::sync::Arc::new(move |event: MenuEvent| {
            if event.id == show_id {
                on_menu.send(AppEvent::ShowWindow);
            } else if event.id == pause_id {
                on_menu.send(AppEvent::TogglePause);
            } else if event.id == quit_id {
                on_menu.send(AppEvent::Quit);
            }
        })));
        let on_click = events.clone();
        TrayIconEvent::set_event_handler(Some(move |event: TrayIconEvent| {
            if let TrayIconEvent::Click { button: MouseButton::Left, button_state: MouseButtonState::Up, .. } = event {
                on_click.send(AppEvent::ShowWindow);
            }
        }));
        Ok(Tray { _icon: tray, pause })
    }

    pub fn set_paused(&self, paused: bool) {
        self.pause.set_checked(paused);
    }
}
