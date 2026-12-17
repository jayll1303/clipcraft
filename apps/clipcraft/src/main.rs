//! ClipCraft: keeps a local clipboard history of text, colours and images and
//! pastes any entry back from a keyboard-first window.
//!
//! Options: `--hidden` starts in the tray. `CLIPCRAFT_HOTKEY` overrides the
//! global shortcut (default `ctrl+alt+KeyV`), `CLIPCRAFT_DATA_DIR` the folder
//! of the history database. The chosen theme is kept in a `theme` file next
//! to the history.

#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod app_icon;
mod instance;
mod tray;

use std::path::PathBuf;
use std::sync::Arc;
use std::sync::mpsc::{Receiver, Sender, channel};
use std::thread;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use clipcraft_core::{Captured, Entry, Retention};
use clipcraft_platform::{SystemClipboard, cursor_position, send_paste_keystroke};
use clipcraft_storage::Store;
use clipcraft_ui::{HistoryPanel, ImageDetail, PanelAction, ThemeId};
use eframe::egui::{self, ViewportCommand};
use global_hotkey::hotkey::HotKey;
use global_hotkey::{GlobalHotKeyEvent, GlobalHotKeyManager, HotKeyState};

const DEFAULT_HOTKEY: &str = "ctrl+alt+KeyV";
/// Time for the previous app to take focus back before Ctrl+V is pressed.
const PASTE_DELAY: Duration = Duration::from_millis(120);

/// Everything that reaches the app from other threads and the OS.
pub enum AppEvent {
    Captured(Captured),
    ToggleWindow,
    ShowWindow,
    TogglePause,
    SetTheme(ThemeId),
    Quit,
}

/// Sends an event and wakes the app, even while its window is hidden.
#[derive(Clone)]
pub struct EventSender {
    sender: Sender<AppEvent>,
    ctx: egui::Context,
}

impl EventSender {
    pub fn send(&self, event: AppEvent) {
        if self.sender.send(event).is_ok() {
            self.ctx.request_repaint();
        }
    }
}

fn main() -> eframe::Result {
    let start_hidden = std::env::args().any(|arg| arg == "--hidden");
    let (store, primary, dir) = match open_store() {
        Ok(Some(opened)) => opened,
        // Another ClipCraft owns this history and has been asked to show itself.
        Ok(None) => return Ok(()),
        Err(message) => {
            eprintln!("ClipCraft cannot open its history: {message}");
            std::process::exit(1);
        }
    };
    // The manager must live on the thread that runs the event loop.
    let hotkeys = GlobalHotKeyManager::new().ok();
    let hotkey_text = std::env::var("CLIPCRAFT_HOTKEY").unwrap_or_else(|_| DEFAULT_HOTKEY.to_owned());
    let hotkey_result = register_hotkey(hotkeys.as_ref(), &hotkey_text);

    let theme = load_theme(&dir);
    let (size, min_size) = theme.window_size();
    let viewport = egui::ViewportBuilder::default()
        .with_title("ClipCraft")
        .with_inner_size(size)
        .with_min_inner_size(min_size)
        .with_decorations(false)
        .with_transparent(true)
        .with_resizable(true)
        .with_always_on_top()
        .with_visible(!start_hidden)
        .with_icon(Arc::new(app_icon::icon_data()));
    let options = eframe::NativeOptions { viewport, ..Default::default() };

    eframe::run_native(
        "ClipCraft",
        options,
        Box::new(move |cc| {
            clipcraft_ui::install_theme(&cc.egui_ctx);
            let (sender, receiver) = channel();
            let events = EventSender { sender, ctx: cc.egui_ctx.clone() };
            let instance = primary.serve(events.clone());
            let shortcut = pretty_shortcut(&hotkey_text);
            let hotkey_status = match hotkey_result {
                Ok(hotkey) => {
                    let on_hotkey = events.clone();
                    let id = hotkey.id();
                    GlobalHotKeyEvent::set_event_handler(Some(move |event: GlobalHotKeyEvent| {
                        if event.id == id && event.state == HotKeyState::Pressed {
                            on_hotkey.send(AppEvent::ToggleWindow);
                        }
                    }));
                    None
                }
                Err(_) => Some(format!(
                    "{shortcut} is already used by another app, so ClipCraft opens from the tray icon. \
                     Set CLIPCRAFT_HOTKEY (for example ctrl+shift+KeyV) to choose another shortcut."
                )),
            };
            let clipboard = SystemClipboard::new();
            let on_capture = events.clone();
            clipboard.watch(move |captured| on_capture.send(AppEvent::Captured(captured)));
            let tray = tray::Tray::create(&events, theme).map_err(|e| eprintln!("ClipCraft tray: {e}")).ok();
            let shortcut = hotkey_status.is_none().then_some(shortcut);
            let parts = Parts {
                store,
                clipboard,
                events: receiver,
                tray,
                hotkeys,
                hotkey_status,
                shortcut,
                instance,
                dir,
                theme,
            };
            Ok(Box::new(ClipCraft::new(&cc.egui_ctx, parts, !start_hidden)))
        }),
    )
}

fn data_dir() -> Option<PathBuf> {
    if let Some(dir) = std::env::var_os("CLIPCRAFT_DATA_DIR") {
        return Some(PathBuf::from(dir));
    }
    directories::ProjectDirs::from("dev", "ClipCraft", "ClipCraft").map(|dirs| dirs.data_dir().to_path_buf())
}

/// Opens the history unless another ClipCraft already owns it (`Ok(None)`).
fn open_store() -> Result<Option<(Store, instance::Primary, PathBuf)>, String> {
    let dir = data_dir().ok_or("no data folder for this user")?;
    let in_dir = |e: &dyn std::fmt::Display| format!("{}: {e}", dir.display());
    std::fs::create_dir_all(&dir).map_err(|e| in_dir(&e))?;
    let Some(primary) = instance::claim(&dir).map_err(|e| in_dir(&e))? else { return Ok(None) };
    let store = Store::open(&dir.join("history.sqlite3")).map_err(|e| e.to_string())?;
    Ok(Some((store, primary, dir)))
}

const THEME_FILE: &str = "theme";

/// The theme saved last time, or the default one.
fn load_theme(dir: &std::path::Path) -> ThemeId {
    std::fs::read_to_string(dir.join(THEME_FILE)).ok().and_then(|slug| ThemeId::from_slug(&slug)).unwrap_or_default()
}

fn save_theme(dir: &std::path::Path, theme: ThemeId) -> std::io::Result<()> {
    std::fs::write(dir.join(THEME_FILE), theme.slug())
}

/// "ctrl+alt+KeyV" as people write it: "Ctrl+Alt+V".
fn pretty_shortcut(text: &str) -> String {
    text.split('+')
        .map(|part| {
            let part = part.trim();
            let key = part.strip_prefix("Key").or_else(|| part.strip_prefix("Digit")).unwrap_or(part);
            let mut chars = key.chars();
            chars.next().map(|c| c.to_uppercase().chain(chars).collect::<String>()).unwrap_or_default()
        })
        .collect::<Vec<_>>()
        .join("+")
}

/// Where to put the window so it opens next to the pointer and stays on the
/// pointer's screen, in points.
fn position_near(pointer: egui::Pos2, window: egui::Vec2, screen: Option<egui::Vec2>) -> egui::Pos2 {
    const GAP: f32 = 12.0;
    let mut pos = egui::pos2(pointer.x - window.x / 2.0, pointer.y + GAP);
    if let Some(screen) = screen
        && pointer.x <= screen.x
        && pointer.y <= screen.y
    {
        if pos.y + window.y > screen.y {
            pos.y = (pointer.y - GAP - window.y).max(0.0);
        }
        pos.x = pos.x.clamp(GAP, (screen.x - window.x - GAP).max(GAP));
    }
    pos
}

fn register_hotkey(manager: Option<&GlobalHotKeyManager>, text: &str) -> Result<HotKey, String> {
    let manager = manager.ok_or("Global shortcuts are unavailable; use the tray icon.")?;
    let hotkey: HotKey = text.parse().map_err(|e| format!("Shortcut {text:?} is not valid: {e}"))?;
    manager.register(hotkey).map_err(|e| format!("Shortcut {text:?} is taken: {e}"))?;
    Ok(hotkey)
}

fn now() -> i64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs() as i64)
}

/// What `main` sets up before the app starts.
struct Parts {
    store: Store,
    clipboard: SystemClipboard,
    events: Receiver<AppEvent>,
    tray: Option<tray::Tray>,
    hotkeys: Option<GlobalHotKeyManager>,
    hotkey_status: Option<String>,
    shortcut: Option<String>,
    instance: instance::PrimaryGuard,
    dir: PathBuf,
    theme: ThemeId,
}

struct ClipCraft {
    store: Store,
    clipboard: SystemClipboard,
    events: Receiver<AppEvent>,
    tray: Option<tray::Tray>,
    /// Kept alive so the shortcut stays registered.
    _hotkeys: Option<GlobalHotKeyManager>,
    /// Kept alive so a second launch finds this instance.
    _instance: instance::PrimaryGuard,
    panel: HistoryPanel,
    /// Folder of the history and the theme file.
    dir: PathBuf,
    entries: Vec<Entry>,
    retention: Retention,
    visible: bool,
    /// Whether the window had focus in the previous frame, to hide it when
    /// the user clicks away like the Win+V panel does.
    was_focused: bool,
    /// Entry to paste once every modifier key is up, so Alt+1 does not
    /// arrive in the target app as Ctrl+Alt+V.
    pending_paste: Option<i64>,
    quitting: bool,
}

impl ClipCraft {
    fn new(ctx: &egui::Context, parts: Parts, visible: bool) -> ClipCraft {
        let mut app = ClipCraft {
            store: parts.store,
            clipboard: parts.clipboard,
            events: parts.events,
            tray: parts.tray,
            _hotkeys: parts.hotkeys,
            _instance: parts.instance,
            panel: HistoryPanel::default(),
            dir: parts.dir,
            entries: Vec::new(),
            retention: Retention::default(),
            visible,
            was_focused: false,
            pending_paste: None,
            quitting: false,
        };
        app.panel.set_theme(ctx, parts.theme);
        app.panel.set_status(parts.hotkey_status);
        app.panel.set_shortcut(parts.shortcut);
        app.panel.reset_for_show();
        app.prune();
        app.reload();
        app
    }

    fn reload(&mut self) {
        match self.store.list() {
            Ok(entries) => {
                self.panel.retain_thumbnails(&entries);
                self.entries = entries;
            }
            Err(e) => self.panel.set_status(Some(format!("Could not read history: {e}"))),
        }
    }

    fn prune(&mut self) {
        if let Err(e) = self.store.prune(&self.retention, now()) {
            self.panel.set_status(Some(format!("Could not trim history: {e}")));
        }
    }

    /// Shows a failure in the footer; returns the value on success.
    fn report<T, E: std::fmt::Display>(&mut self, what: &str, result: Result<T, E>) -> Option<T> {
        result.map_err(|e| self.panel.set_status(Some(format!("{what}: {e}")))).ok()
    }

    fn show(&mut self, ctx: &egui::Context) {
        self.panel.reset_for_show();
        self.reload();
        self.visible = true;
        self.was_focused = false;
        if let Some((x, y)) = cursor_position() {
            let preferred = self.panel.theme().window_size().0;
            let (scale, window, screen) = ctx.input(|i| {
                let viewport = i.viewport();
                let window = viewport.outer_rect.map_or(preferred, |r| r.size());
                (viewport.native_pixels_per_point.unwrap_or(1.0), window, viewport.monitor_size)
            });
            let pointer = egui::pos2(x as f32 / scale, y as f32 / scale);
            ctx.send_viewport_cmd(ViewportCommand::OuterPosition(position_near(pointer, window, screen)));
        }
        ctx.send_viewport_cmd(ViewportCommand::Visible(true));
        ctx.send_viewport_cmd(ViewportCommand::Minimized(false));
        ctx.send_viewport_cmd(ViewportCommand::Focus);
    }

    fn hide(&mut self, ctx: &egui::Context) {
        self.visible = false;
        ctx.send_viewport_cmd(ViewportCommand::Visible(false));
    }

    /// Switches theme, resizes the window to the theme's layout and
    /// remembers the choice.
    fn set_theme(&mut self, ctx: &egui::Context, theme: ThemeId) {
        // Clicking the ticked theme in the tray unticks it; tick it again.
        if let Some(tray) = &self.tray {
            tray.set_theme(theme);
        }
        if theme == self.panel.theme() {
            return;
        }
        self.panel.set_theme(ctx, theme);
        let (size, min_size) = theme.window_size();
        ctx.send_viewport_cmd(ViewportCommand::MinInnerSize(min_size));
        ctx.send_viewport_cmd(ViewportCommand::InnerSize(size));
        let saved = save_theme(&self.dir, theme);
        self.report("Could not save the theme", saved);
    }

    fn set_paused(&mut self, paused: bool) {
        self.clipboard.set_paused(paused);
        if let Some(tray) = &self.tray {
            tray.set_paused(paused);
        }
    }

    fn handle_event(&mut self, ctx: &egui::Context, event: AppEvent) {
        match event {
            AppEvent::Captured(captured) => {
                let recorded = self.store.record(&captured, now());
                if self.report("Could not save clipboard", recorded).is_some() {
                    self.prune();
                    self.reload();
                }
            }
            AppEvent::ToggleWindow if self.visible => self.hide(ctx),
            AppEvent::ToggleWindow | AppEvent::ShowWindow => self.show(ctx),
            AppEvent::TogglePause => self.set_paused(!self.clipboard.is_paused()),
            AppEvent::SetTheme(theme) => self.set_theme(ctx, theme),
            AppEvent::Quit => {
                self.quitting = true;
                ctx.send_viewport_cmd(ViewportCommand::Close);
            }
        }
    }

    fn handle_action(&mut self, ctx: &egui::Context, action: PanelAction) {
        let result = match action {
            PanelAction::Paste(id) => {
                self.pending_paste = Some(id);
                Ok(())
            }
            PanelAction::TogglePin(id) => {
                let pinned = self.entries.iter().any(|e| e.id == id && e.pinned);
                self.store.set_pinned(id, !pinned)
            }
            PanelAction::SetLabel(id, label) => self.store.set_label(id, Some(&label)),
            PanelAction::Delete(id) => self.store.delete(id),
            PanelAction::ClearUnpinned => self.store.clear_unpinned().map(drop),
            PanelAction::SetPaused(paused) => {
                self.set_paused(paused);
                Ok(())
            }
            PanelAction::SetTheme(theme) => {
                self.set_theme(ctx, theme);
                Ok(())
            }
            PanelAction::Hide => {
                self.hide(ctx);
                Ok(())
            }
            PanelAction::Quit => {
                self.handle_event(ctx, AppEvent::Quit);
                Ok(())
            }
        };
        if self.report("Could not update history", result).is_some() {
            self.reload();
        }
    }

    /// Puts the entry on the clipboard, hides the window and presses Ctrl+V
    /// in the app that gets focus back.
    fn paste(&mut self, ctx: &egui::Context, id: i64) {
        let content = self.store.content(id);
        let Some(Some(content)) = self.report("Could not load entry", content) else { return };
        let written = self.clipboard.write(&content);
        if self.report("Could not write clipboard", written).is_none() {
            return;
        }
        let touched = self.store.touch(id, now());
        self.report("Could not update history", touched);
        self.reload();
        self.hide(ctx);
        thread::spawn(|| {
            thread::sleep(PASTE_DELAY);
            if let Err(e) = send_paste_keystroke() {
                eprintln!("ClipCraft paste: {e}");
            }
        });
    }
}

impl eframe::App for ClipCraft {
    /// Transparent, so the panel's rounded corners show the desktop.
    fn clear_color(&self, _visuals: &egui::Visuals) -> [f32; 4] {
        [0.0; 4]
    }

    fn logic(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        while let Ok(event) = self.events.try_recv() {
            self.handle_event(ctx, event);
        }
        if ctx.input(|i| i.viewport().close_requested()) && !self.quitting {
            ctx.send_viewport_cmd(ViewportCommand::CancelClose);
            self.hide(ctx);
        }
        if let Some(id) = self.pending_paste {
            if ctx.input(|i| i.modifiers.any()) {
                ctx.request_repaint_after(Duration::from_millis(16));
            } else {
                self.pending_paste = None;
                self.paste(ctx, id);
            }
        }
        let focused = ctx.input(|i| i.viewport().focused.unwrap_or(false));
        if self.visible && self.was_focused && !focused && self.pending_paste.is_none() {
            self.hide(ctx);
        }
        self.was_focused = self.visible && focused;
    }

    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        let paused = self.clipboard.is_paused();
        let store = &self.store;
        let mut images = |id, detail| match detail {
            ImageDetail::Thumbnail => store.thumbnail(id).ok().flatten(),
            ImageDetail::Full => store.image_png(id).ok().flatten(),
        };
        let actions = self.panel.show(ui, &self.entries, paused, &mut images);
        for action in actions {
            self.handle_action(&ctx, action);
        }
        if self.pending_paste.is_some() {
            ctx.request_repaint();
        }
    }
}

#[cfg(test)]
mod tests {
    use eframe::egui::{pos2, vec2};

    use super::{position_near, pretty_shortcut};

    #[test]
    fn shortcuts_read_like_windows() {
        assert_eq!(pretty_shortcut("ctrl+alt+KeyV"), "Ctrl+Alt+V");
        assert_eq!(pretty_shortcut("shift+super+Digit1"), "Shift+Super+1");
    }

    #[test]
    fn window_opens_below_the_pointer_and_stays_on_screen() {
        let window = vec2(400.0, 600.0);
        let screen = Some(vec2(1920.0, 1080.0));
        assert_eq!(position_near(pos2(960.0, 100.0), window, screen), pos2(760.0, 112.0));
        assert_eq!(position_near(pos2(960.0, 900.0), window, screen), pos2(760.0, 288.0));
        assert_eq!(position_near(pos2(10.0, 100.0), window, screen), pos2(12.0, 112.0));
        assert_eq!(position_near(pos2(1910.0, 100.0), window, screen), pos2(1508.0, 112.0));
    }
}
