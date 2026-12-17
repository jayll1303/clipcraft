//! The tray icon: left click shows the window; the menu shows it, pauses
//! capture, switches theme or quits.

use tray_icon::menu::{CheckMenuItem, Menu, MenuEvent, MenuId, MenuItem, PredefinedMenuItem, Submenu};
use tray_icon::{Icon, MouseButton, MouseButtonState, TrayIcon, TrayIconBuilder, TrayIconEvent};

use clipcraft_ui::ThemeId;

use crate::{AppEvent, EventSender, app_icon};

pub struct Tray {
    _icon: TrayIcon,
    pause: CheckMenuItem,
    themes: Vec<(ThemeId, CheckMenuItem)>,
}

impl Tray {
    pub fn create(events: &EventSender, current: ThemeId) -> Result<Tray, String> {
        let show = MenuItem::new("Show ClipCraft", true, None);
        let pause = CheckMenuItem::new("Pause capture", true, false, None);
        let themes: Vec<(ThemeId, CheckMenuItem)> = ThemeId::ALL
            .into_iter()
            .map(|id| (id, CheckMenuItem::new(id.name(), true, id == current, None)))
            .collect();
        let theme_menu = Submenu::new("Theme", true);
        for (_, item) in &themes {
            theme_menu.append(item).map_err(|e| e.to_string())?;
        }
        let quit = MenuItem::new("Quit", true, None);
        let menu = Menu::with_items(&[&show, &pause, &theme_menu, &PredefinedMenuItem::separator(), &quit])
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
        let theme_ids: Vec<(MenuId, ThemeId)> = themes.iter().map(|(id, item)| (item.id().clone(), *id)).collect();
        let on_menu = events.clone();
        MenuEvent::set_event_handler(Some(std::sync::Arc::new(move |event: MenuEvent| {
            if event.id == show_id {
                on_menu.send(AppEvent::ShowWindow);
            } else if event.id == pause_id {
                on_menu.send(AppEvent::TogglePause);
            } else if event.id == quit_id {
                on_menu.send(AppEvent::Quit);
            } else if let Some((_, theme)) = theme_ids.iter().find(|(id, _)| *id == event.id) {
                on_menu.send(AppEvent::SetTheme(*theme));
            }
        })));
        let on_click = events.clone();
        TrayIconEvent::set_event_handler(Some(move |event: TrayIconEvent| {
            if let TrayIconEvent::Click { button: MouseButton::Left, button_state: MouseButtonState::Up, .. } = event {
                on_click.send(AppEvent::ShowWindow);
            }
        }));
        Ok(Tray { _icon: tray, pause, themes })
    }

    pub fn set_paused(&self, paused: bool) {
        self.pause.set_checked(paused);
    }

    /// Ticks only the current theme; a clicked check item ticks itself.
    pub fn set_theme(&self, current: ThemeId) {
        for (id, item) in &self.themes {
            item.set_checked(*id == current);
        }
    }
}
