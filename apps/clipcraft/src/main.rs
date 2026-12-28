//! ClipCraft: keeps a local clipboard history of text, colours and images and
//! pastes any entry back from a keyboard-first window.
//!
//! Options: `--hidden` starts in the tray. `CLIPCRAFT_HOTKEY` sets the shortcut
//! that opens the window instead of the settings, `CLIPCRAFT_PINNED_HOTKEY` the
//! one that opens the Pinned tab (empty turns it off), `CLIPCRAFT_DATA_DIR` the folder of the history database. The chosen
//! theme is kept in a `theme` file and the other settings in a `settings`
//! file next to the history.

#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod app_icon;
mod backup;
mod collections;
mod files;
mod image_text;
mod instance;
mod shortcuts;
mod tray;

use std::path::PathBuf;
use std::sync::Arc;
use std::sync::mpsc::{Receiver, Sender, channel};
use std::thread;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use clipcraft_core::{Captured, Entry, PasteAs, PasteStack, Retention, Settings, Shortcut, ShortcutAction, Tab, WIN_V_REFUSED};
use clipcraft_platform::{Startup, SystemClipboard, cursor_position, send_paste_keystroke};
use clipcraft_storage::{Backup, Store};
use clipcraft_ui::{HistoryPanel, ImageDetail, PanelAction, ThemeId};
use clipcraft_win_v::{WinV, modifiers_held, numpad_digit_held, win_held};
use eframe::egui::{self, ViewportCommand};
use files::{AskForFile, FileRequest};
use global_hotkey::{GlobalHotKeyEvent, GlobalHotKeyManager, HotKeyState};
use image_text::ReadImage;
use shortcuts::{Registrar, Shortcuts};

/// Time for the previous app to take focus back before Ctrl+V is pressed.
const PASTE_DELAY: Duration = Duration::from_millis(120);

/// Time for the target app to read the clipboard before the stack's next entry
/// may replace what is on it.
const READ_DELAY: Duration = Duration::from_millis(250);

/// Where a window that starts hidden waits, off every screen, so that nothing
/// flashes when it is first restored.
const PARKED_POSITION: egui::Pos2 = egui::pos2(-10_000.0, -10_000.0);

/// Everything that reaches the app from other threads and the OS.
pub enum AppEvent {
    Captured(Captured),
    /// New content that is kept although another app marked it as private.
    CapturedPrivate(Captured),
    /// The text in the image with this hash, or why it could not be read.
    ImageRead([u8; 32], Result<String, String>),
    /// Shows the window on the tab, or hides it if it already shows that tab.
    ToggleWindow(Tab),
    ShowWindow,
    /// One of ClipCraft's shortcuts was pressed; holds the id Windows reported.
    Shortcut(u32),
    /// Win+V was pressed while ClipCraft has it.
    WinV,
    /// Paste the stack's next entry.
    PasteNext,
    /// The paste of a stack's entry is over.
    PastedNext,
    TogglePause,
    SetTheme(ThemeId),
    /// How many entries were backed up to which file, or why not; `None` if the
    /// user chose no file.
    BackedUp(Option<Result<(usize, PathBuf), String>>),
    /// A backup was chosen and is being checked, which can take a while.
    CheckingBackup,
    /// The backup to restore, once the user agrees.
    BackupChosen(Option<Result<Box<Backup>, String>>),
    /// Where an image was saved, or why not.
    ImageSaved(Option<Result<PathBuf, String>>),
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
    let hotkeys = GlobalHotKeyManager::new().ok().map(|manager| Box::new(manager) as Box<dyn Registrar>);
    let theme = load_theme(&dir);
    let settings = load_settings(&dir);
    let mut shortcuts = Shortcuts::new(hotkeys, &settings, |name| std::env::var(name).ok());
    let shortcut_problems = shortcuts.start();
    let (theme_size, min_size) = theme.window_size();
    let size = settings.window_size.map_or(theme_size, |(w, h)| egui::vec2(w, h).max(min_size));
    let mut viewport = egui::ViewportBuilder::default()
        .with_title("ClipCraft")
        .with_inner_size(size)
        .with_min_inner_size(min_size)
        .with_decorations(false)
        .with_transparent(true)
        .with_resizable(true)
        .with_always_on_top()
        .with_visible(!start_hidden)
        .with_icon(Arc::new(app_icon::icon_data()));
    if start_hidden && cfg!(windows) {
        viewport = viewport.with_position(PARKED_POSITION);
    }
    let options = eframe::NativeOptions { viewport, ..Default::default() };

    eframe::run_native(
        "ClipCraft",
        options,
        Box::new(move |cc| {
            let parked = if start_hidden { park(cc) } else { Parked::No };
            clipcraft_ui::install_theme(&cc.egui_ctx);
            let (sender, receiver) = channel();
            let events = EventSender { sender, ctx: cc.egui_ctx.clone() };
            let instance = primary.serve(events.clone());
            let on_hotkey = events.clone();
            GlobalHotKeyEvent::set_event_handler(Some(move |event: GlobalHotKeyEvent| {
                if event.state == HotKeyState::Pressed {
                    on_hotkey.send(AppEvent::Shortcut(event.id));
                }
            }));
            let clipboard = SystemClipboard::new();
            clipboard.set_include_browser_private(settings.include_browser_private);
            let on_win_v = events.clone();
            let win_v = WinV::new(move || on_win_v.send(AppEvent::WinV));
            let on_capture = events.clone();
            clipboard.watch(move |captured, private| {
                on_capture.send(if private { AppEvent::CapturedPrivate(captured) } else { AppEvent::Captured(captured) });
            });
            let tray = tray::Tray::create(&events, theme).map_err(|e| eprintln!("ClipCraft tray: {e}")).ok();
            let parts = Parts {
                store,
                clipboard,
                events: receiver,
                sender: events,
                press_paste: press_paste_once_keys_are_up,
                tray,
                shortcuts,
                shortcut_problems,
                win_held,
                numpad_digit_held,
                win_v,
                startup: Startup::new(),
                ask_for_file: Box::new(files::ask_with_dialog),
                read_image: image_text::read,
                instance,
                dir,
                theme,
                settings,
                parked,
            };
            Ok(Box::new(ClipCraft::new(&cc.egui_ctx, parts, !start_hidden)))
        }),
    )
}

/// A window that starts hidden and has not been opened yet.
///
/// eframe shows every window once it has painted its first frame, even one
/// created invisible. It paints no frame for a minimized window, so the window
/// waits minimized as well as hidden. A minimized window can be neither moved
/// nor resized, so the first opening restores it off screen, lets it paint
/// there and only then moves it to the pointer.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Parked {
    /// Opened before, or not started hidden.
    No,
    /// Hidden and minimized.
    Waiting,
    /// Restored off screen, painting its first frame.
    Restored,
}

/// Parks the window before eframe paints it. Only Windows, the tested
/// platform, is known to support this.
fn park(cc: &eframe::CreationContext<'_>) -> Parked {
    let Some(window) = cc.winit_window().filter(|_| cfg!(windows)) else { return Parked::No };
    window.set_minimized(true);
    Parked::Waiting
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
    let store = Store::open(&dir.join(HISTORY_FILE)).map_err(|e| e.to_string())?;
    Ok(Some((store, primary, dir)))
}

/// Why shortcuts that arrive from Windows in another form are refused.
const ALT_F4_REFUSED: &str = "Alt+F4 closes windows. Choose another shortcut.";
const NUMBER_PAD_REFUSED: &str = "Digits of the number pad cannot be used. Press one above the letters.";
const HISTORY_FILE: &str = "history.sqlite3";
const THEME_FILE: &str = "theme";

/// The theme saved last time, or the default one.
fn load_theme(dir: &std::path::Path) -> ThemeId {
    std::fs::read_to_string(dir.join(THEME_FILE)).ok().and_then(|slug| ThemeId::from_slug(&slug)).unwrap_or_default()
}

fn save_theme(dir: &std::path::Path, theme: ThemeId) -> std::io::Result<()> {
    std::fs::write(dir.join(THEME_FILE), theme.slug())
}

const SETTINGS_FILE: &str = "settings";

fn load_settings(dir: &std::path::Path) -> Settings {
    std::fs::read_to_string(dir.join(SETTINGS_FILE)).map(|text| Settings::parse(&text)).unwrap_or_default()
}

fn save_settings(dir: &std::path::Path, settings: &Settings) -> std::io::Result<()> {
    std::fs::write(dir.join(SETTINGS_FILE), settings.to_text())
}

/// The content scale as an egui zoom factor.
fn zoom_of(settings: &Settings) -> f32 {
    f32::from(settings.content_scale) / 100.0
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

/// Presses Ctrl+V in the app with keyboard focus, once the shortcut that asked
/// for it is released and does not turn it into another shortcut.
fn press_paste_once_keys_are_up() {
    while modifiers_held() {
        thread::sleep(Duration::from_millis(10));
    }
    thread::sleep(PASTE_DELAY);
    press_paste();
}

fn press_paste() {
    if let Err(e) = send_paste_keystroke() {
        eprintln!("Paste: {e}");
    }
}

fn now() -> i64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs() as i64)
}

/// What `main` sets up before the app starts.
struct Parts {
    store: Store,
    clipboard: SystemClipboard,
    events: Receiver<AppEvent>,
    sender: EventSender,
    /// Pastes in the app with keyboard focus; blocks until it has.
    press_paste: fn(),
    tray: Option<tray::Tray>,
    shortcuts: Shortcuts,
    /// What to tell the user about shortcuts that do not work.
    shortcut_problems: Option<String>,
    /// Whether a Windows key is down.
    win_held: fn() -> bool,
    /// Whether a digit of the number pad is down, which egui reports as the
    /// digit above the letters.
    numpad_digit_held: fn() -> bool,
    win_v: WinV,
    startup: Startup,
    ask_for_file: AskForFile,
    /// Reads the text in a PNG; blocks until it has.
    read_image: ReadImage,
    instance: instance::PrimaryGuard,
    dir: PathBuf,
    theme: ThemeId,
    settings: Settings,
    parked: Parked,
}

struct ClipCraft {
    store: Store,
    clipboard: SystemClipboard,
    events: Receiver<AppEvent>,
    tray: Option<tray::Tray>,
    shortcuts: Shortcuts,
    win_held: fn() -> bool,
    /// Whether a digit of the number pad is down, which egui reports as the
    /// digit above the letters.
    numpad_digit_held: fn() -> bool,
    /// Win+V opening ClipCraft instead of Windows' panel, when turned on.
    win_v: WinV,
    /// Whether Windows starts ClipCraft at sign-in.
    startup: Startup,
    ask_for_file: AskForFile,
    read_image: ReadImage,
    /// The image whose text is being read; one at a time.
    reading_image: Option<[u8; 32]>,
    /// The file to ask for once the window can own the dialog.
    file_request: Option<FileRequest>,
    /// A file dialog is open, or what it was for is being done.
    choosing_file: bool,
    /// The backup the user is asked about.
    restoring: Option<Box<Backup>>,
    /// Kept alive so a second launch finds this instance.
    _instance: instance::PrimaryGuard,
    panel: HistoryPanel,
    /// Folder of the history and the theme file.
    dir: PathBuf,
    entries: Vec<Entry>,
    retention: Retention,
    visible: bool,
    parked: Parked,
    /// Whether the window had focus in the previous frame, to hide it when
    /// the user clicks away like the Win+V panel does.
    was_focused: bool,
    /// Entry to paste once every modifier key is up, so Alt+1 does not
    /// arrive in the target app as Ctrl+Alt+V.
    pending_paste: Option<(i64, PasteAs)>,
    /// Entries to paste one by one; gone when the app quits.
    stack: PasteStack,
    /// A stack's entry is being pasted; another must not replace it on the
    /// clipboard yet.
    pasting_next: bool,
    /// Presses of the shortcut still to be carried out.
    next_presses: usize,
    sender: EventSender,
    press_paste: fn(),
    quitting: bool,
}

impl ClipCraft {
    fn new(ctx: &egui::Context, parts: Parts, visible: bool) -> ClipCraft {
        let mut app = ClipCraft {
            store: parts.store,
            clipboard: parts.clipboard,
            events: parts.events,
            tray: parts.tray,
            shortcuts: parts.shortcuts,
            win_held: parts.win_held,
            numpad_digit_held: parts.numpad_digit_held,
            win_v: parts.win_v,
            startup: parts.startup,
            ask_for_file: parts.ask_for_file,
            read_image: parts.read_image,
            reading_image: None,
            file_request: None,
            choosing_file: false,
            restoring: None,
            _instance: parts.instance,
            panel: HistoryPanel::default(),
            dir: parts.dir,
            entries: Vec::new(),
            retention: Retention::default(),
            visible,
            parked: parts.parked,
            was_focused: false,
            pending_paste: None,
            stack: PasteStack::default(),
            pasting_next: false,
            next_presses: 0,
            sender: parts.sender,
            press_paste: parts.press_paste,
            quitting: false,
        };
        app.panel.set_theme(ctx, parts.theme);
        app.panel.set_settings(parts.settings);
        ctx.set_zoom_factor(zoom_of(&parts.settings));
        app.panel.set_status(parts.shortcut_problems);
        if parts.settings.win_v {
            let taken = app.win_v.set_enabled(true);
            app.report("Could not take over Win+V", taken);
        }
        app.show_shortcuts();
        app.panel.set_startup(app.startup.state());
        app.panel.reset_for_show(Tab::All);
        app.prune();
        app.reload();
        app.read_next_image();
        app
    }

    fn reload(&mut self) {
        let loaded = self.store.list().and_then(|entries| Ok((entries, self.store.collections()?)));
        match loaded {
            Ok((entries, collections)) => {
                self.panel.set_collections(collections);
                self.panel.retain_thumbnails(&entries);
                self.stack.retain(|id| entries.iter().any(|e| e.id == id));
                self.entries = entries;
                self.show_stack();
                self.show_restore();
            }
            Err(e) => self.panel.set_status(Some(format!("Could not read history: {e}"))),
        }
    }

    /// Shows the stack in the panel, and holds its shortcut only while the
    /// stack is active.
    fn show_stack(&mut self) {
        if !self.stack.is_active() {
            self.next_presses = 0;
        }
        self.shortcuts.hold_next(self.stack.is_active());
        let shortcut = self.shortcuts.working(ShortcutAction::PasteNext).map(str::to_owned);
        self.panel.set_stack(self.stack.clone(), shortcut);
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

    fn show(&mut self, ctx: &egui::Context, tab: Tab) {
        self.panel.reset_for_show(tab);
        // It may have been changed in Task Manager meanwhile.
        self.panel.set_startup(self.startup.state());
        self.reload();
        self.visible = true;
        self.was_focused = false;
        if self.parked == Parked::Waiting {
            self.restore_off_screen(ctx);
        } else {
            self.place(ctx);
        }
    }

    /// First step of opening a parked window; `logic` places it one frame later.
    fn restore_off_screen(&mut self, ctx: &egui::Context) {
        self.parked = Parked::Restored;
        ctx.send_viewport_cmd(ViewportCommand::Visible(true));
        ctx.send_viewport_cmd(ViewportCommand::Minimized(false));
        // The theme may have changed while the window could not be resized.
        let (theme_size, min_size) = self.panel.theme().window_size();
        let size = self.panel.settings().window_size.map_or(theme_size, |(w, h)| egui::vec2(w, h).max(min_size));
        ctx.send_viewport_cmd(ViewportCommand::InnerSize(size / ctx.zoom_factor()));
        ctx.request_repaint();
    }

    /// Moves the window next to the pointer, shows it and gives it focus.
    fn place(&self, ctx: &egui::Context) {
        if let Some((x, y)) = cursor_position() {
            let preferred = self.panel.theme().window_size().0;
            let zoom = ctx.zoom_factor();
            let (scale, window, screen) = ctx.input(|i| {
                let viewport = i.viewport();
                let window = viewport.outer_rect.map_or(preferred, |r| r.size());
                // Points include the content size (zoom), like the position
                // the window is moved to.
                (viewport.native_pixels_per_point.unwrap_or(1.0) * zoom, window, viewport.monitor_size)
            });
            let pointer = egui::pos2(x as f32 / scale, y as f32 / scale);
            ctx.send_viewport_cmd(ViewportCommand::OuterPosition(position_near(pointer, window, screen)));
        }
        ctx.send_viewport_cmd(ViewportCommand::Visible(true));
        ctx.send_viewport_cmd(ViewportCommand::Minimized(false));
        ctx.send_viewport_cmd(ViewportCommand::Focus);
    }

    /// Hides the window and remembers its size for the next start.
    fn hide(&mut self, ctx: &egui::Context) {
        self.visible = false;
        ctx.send_viewport_cmd(ViewportCommand::Visible(false));
        // Kept without the content size, as the window is created at start.
        let zoom = ctx.zoom_factor();
        let size = ctx.input(|i| i.viewport().inner_rect.map(|r| ((r.width() * zoom).round(), (r.height() * zoom).round())));
        if let Some(size) = size {
            let mut settings = self.panel.settings();
            if settings.window_size != Some(size) {
                settings.window_size = Some(size);
                self.set_settings(ctx, settings);
            }
        }
    }

    /// Shows the shortcuts in Settings, and in the empty state the one that
    /// opens ClipCraft.
    fn show_shortcuts(&mut self) {
        let working = self.shortcuts.working(ShortcutAction::OpenWindow);
        let shortcut = if self.win_v.is_enabled() { Some("Win+V") } else { working }.map(str::to_owned);
        self.panel.set_shortcut(shortcut);
        self.panel.set_shortcuts(self.shortcuts.info());
    }

    /// Applies and saves a changed shortcut. If it cannot be used, the panel
    /// says why and keeps waiting for another.
    fn change_shortcut(&mut self, ctx: &egui::Context, action: ShortcutAction, shortcut: Shortcut) {
        if let Err(problem) = self.shortcuts.change(action, shortcut) {
            self.panel.refuse_shortcut(problem);
            return;
        }
        self.panel.stop_recording();
        // It may have been about the previous shortcut.
        self.panel.set_status(None);
        let mut settings = self.panel.settings();
        settings.set_shortcut(action, shortcut);
        self.set_settings(ctx, settings);
        self.show_shortcuts();
        self.show_stack();
    }

    /// The action whose new shortcut the panel is waiting for.
    fn recording(&self) -> Option<ShortcutAction> {
        self.panel.recording().filter(|_| self.visible)
    }

    /// Windows keeps ClipCraft's own shortcuts from the window, so pressing one
    /// as the new shortcut arrives here.
    fn press_shortcut(&mut self, ctx: &egui::Context, id: u32) {
        let Some(action) = self.shortcuts.action_of(id) else { return };
        match (self.recording(), action) {
            (Some(recording), _) if recording == action => self.panel.stop_recording(),
            (Some(_), _) => {
                let shown = self.shortcuts.working(action).unwrap_or_default();
                self.panel.refuse_shortcut(shortcuts::already_used(shown, action));
            }
            (None, ShortcutAction::OpenWindow) => self.handle_event(ctx, AppEvent::ToggleWindow(Tab::All)),
            (None, ShortcutAction::OpenPinned) => self.handle_event(ctx, AppEvent::ToggleWindow(Tab::Pinned)),
            (None, ShortcutAction::PasteNext) => self.handle_event(ctx, AppEvent::PasteNext),
        }
    }

    /// Applies and saves changed settings.
    fn set_settings(&mut self, ctx: &egui::Context, settings: Settings) {
        let mut settings = settings.clamped();
        let old = self.panel.settings();
        if settings.win_v != old.win_v {
            let taken = self.win_v.set_enabled(settings.win_v);
            if self.report("Could not take over Win+V", taken).is_none() {
                settings.win_v = self.win_v.is_enabled();
            }
        }
        self.panel.set_settings(settings);
        self.clipboard.set_include_browser_private(settings.include_browser_private);
        if settings.win_v != old.win_v {
            self.show_shortcuts();
        }
        if settings.content_scale != old.content_scale {
            ctx.set_zoom_factor(zoom_of(&settings));
        }
        let saved = save_settings(&self.dir, &settings);
        self.report("Could not save the settings", saved);
        self.read_next_image();
        self.show_restore();
    }

    fn set_startup(&mut self, on: bool) {
        let changed = self.startup.set(on);
        self.report("Could not change whether ClipCraft starts with Windows", changed);
        self.panel.set_startup(self.startup.state());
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
        // The new layout starts from its own size.
        let mut settings = self.panel.settings();
        settings.window_size = None;
        self.set_settings(ctx, settings);
    }

    fn set_paused(&mut self, paused: bool) {
        self.clipboard.set_paused(paused);
        if let Some(tray) = &self.tray {
            tray.set_paused(paused);
        }
    }

    /// Shows what was just copied.
    fn captured(&mut self, recorded: clipcraft_storage::Result<i64>) {
        if let Some(id) = self.report("Could not save clipboard", recorded) {
            self.stack.add_copy(id);
            self.prune();
            self.reload();
            self.read_next_image();
        }
    }

    fn handle_event(&mut self, ctx: &egui::Context, event: AppEvent) {
        match event {
            AppEvent::Captured(captured) => {
                let recorded = self.store.record(&captured, now());
                self.captured(recorded);
            }
            AppEvent::CapturedPrivate(captured) => {
                let recorded = self.store.record_private(&captured, now());
                self.captured(recorded);
            }
            AppEvent::ImageRead(hash, text) => self.image_read(hash, text),
            AppEvent::ToggleWindow(tab) if self.visible && self.panel.tab() == tab => self.hide(ctx),
            AppEvent::ToggleWindow(tab) => self.show(ctx, tab),
            AppEvent::ShowWindow => self.show(ctx, Tab::All),
            AppEvent::Shortcut(id) => self.press_shortcut(ctx, id),
            AppEvent::WinV => match self.recording() {
                Some(_) => self.panel.refuse_shortcut(WIN_V_REFUSED.into()),
                None => self.handle_event(ctx, AppEvent::ToggleWindow(Tab::All)),
            },
            AppEvent::PasteNext => {
                self.next_presses += 1;
                self.paste_next(ctx);
            }
            AppEvent::PastedNext => {
                self.pasting_next = false;
                self.paste_next(ctx);
            }
            AppEvent::TogglePause => self.set_paused(!self.clipboard.is_paused()),
            AppEvent::SetTheme(theme) => self.set_theme(ctx, theme),
            AppEvent::BackedUp(result) => self.backed_up(ctx, result),
            AppEvent::CheckingBackup => self.panel.set_notice("Checking the backup…".into()),
            AppEvent::BackupChosen(result) => self.backup_chosen(ctx, result),
            AppEvent::ImageSaved(result) => self.image_saved(ctx, result),
            AppEvent::Quit => {
                self.quitting = true;
                self.stop_reading_image();
                ctx.send_viewport_cmd(ViewportCommand::Close);
            }
        }
    }

    fn handle_action(&mut self, ctx: &egui::Context, action: PanelAction) {
        let result = match action {
            PanelAction::Paste(id) => {
                self.pending_paste = Some((id, PasteAs::Original));
                Ok(())
            }
            PanelAction::PasteAsText(id) => {
                self.pending_paste = Some((id, PasteAs::PlainText));
                Ok(())
            }
            PanelAction::PasteAsColor(id, format) => {
                self.pending_paste = Some((id, PasteAs::Color(format)));
                Ok(())
            }
            PanelAction::PasteChanged(id, action) => {
                self.pending_paste = Some((id, PasteAs::Changed(action)));
                Ok(())
            }
            PanelAction::SaveImage(id) => {
                self.ask_to_save_image(id);
                Ok(())
            }
            PanelAction::SetSettings(settings) => {
                self.set_settings(ctx, settings);
                Ok(())
            }
            PanelAction::SetStartup(on) => {
                self.set_startup(on);
                Ok(())
            }
            PanelAction::RecordShortcut(action) => {
                self.panel.record_shortcut(action);
                Ok(())
            }
            PanelAction::SetShortcut(action, mut shortcut) => {
                if shortcut.is_digit() && (self.numpad_digit_held)() {
                    self.panel.refuse_shortcut(NUMBER_PAD_REFUSED.into());
                } else {
                    shortcut.win = (self.win_held)();
                    self.change_shortcut(ctx, action, shortcut);
                }
                Ok(())
            }
            PanelAction::ResetShortcut(action) => {
                self.change_shortcut(ctx, action, action.default_shortcut());
                Ok(())
            }
            PanelAction::ToggleQueued(id) => {
                self.stack.toggle(id);
                Ok(())
            }
            PanelAction::PasteNext => {
                self.handle_event(ctx, AppEvent::PasteNext);
                Ok(())
            }
            PanelAction::CancelStack => {
                self.stack.clear();
                Ok(())
            }
            PanelAction::TogglePin(id) => {
                let pinned = self.entries.iter().any(|e| e.id == id && e.pinned);
                self.store.set_pinned(id, !pinned)
            }
            PanelAction::SetLabel(id, label) => self.store.set_label(id, Some(&label)),
            PanelAction::Delete(id) => self.store.delete(id),
            PanelAction::ClearUnpinned => self.store.clear_unpinned().map(drop),
            PanelAction::CreateCollection { name, entry } => self.create_collection(&name, entry),
            PanelAction::RenameCollection(id, name) => self.store.rename_collection(id, &name),
            PanelAction::DeleteCollection(id) => self.store.delete_collection(id),
            PanelAction::SetCollected { collection, entry, collected } => {
                self.store.set_collected(collection, entry, collected)
            }
            PanelAction::CopyPalette(id, format) => {
                self.copy_palette(id, format);
                Ok(())
            }
            PanelAction::SetPaused(paused) => {
                self.set_paused(paused);
                Ok(())
            }
            PanelAction::SetTheme(theme) => {
                self.set_theme(ctx, theme);
                Ok(())
            }
            PanelAction::BackUp => {
                self.file_request = Some(self.suggested_backup());
                Ok(())
            }
            PanelAction::ChooseBackup => {
                self.file_request = Some(FileRequest::OpenBackup);
                Ok(())
            }
            PanelAction::Restore => {
                self.restore(ctx);
                Ok(())
            }
            PanelAction::CancelRestore => {
                self.cancel_restore();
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

    /// Puts the entry on the clipboard as `paste_as`; returns whether it is
    /// there.
    fn put_on_clipboard(&mut self, id: i64, paste_as: PasteAs) -> bool {
        let content = self.store.content(id);
        let Some(Some(content)) = self.report("Could not load entry", content) else { return false };
        let written = self.clipboard.write(&content.into_pasted(paste_as));
        if self.report("Could not write clipboard", written).is_none() {
            return false;
        }
        let touched = self.store.touch(id, now());
        self.report("Could not update history", touched);
        true
    }

    /// Puts the entry on the clipboard, hides the window and presses Ctrl+V in
    /// the app that gets focus back.
    fn paste(&mut self, ctx: &egui::Context, id: i64, paste_as: PasteAs) {
        if !self.put_on_clipboard(id, paste_as) {
            return;
        }
        self.reload();
        self.hide(ctx);
        thread::spawn(|| {
            thread::sleep(PASTE_DELAY);
            press_paste();
        });
    }

    /// Pastes the stack's next entry if one was asked for and the paste before
    /// it is over. An entry that cannot be put on the clipboard stays next.
    fn paste_next(&mut self, ctx: &egui::Context) {
        if self.pasting_next || self.next_presses == 0 {
            return;
        }
        let Some(id) = self.stack.next() else {
            self.next_presses = 0;
            return;
        };
        if !self.put_on_clipboard(id, PasteAs::Original) {
            self.next_presses = 0;
            return;
        }
        self.next_presses -= 1;
        self.stack.advance();
        self.reload();
        if self.visible {
            self.hide(ctx);
        }
        self.pasting_next = true;
        let (press_paste, sender) = (self.press_paste, self.sender.clone());
        thread::spawn(move || {
            press_paste();
            thread::sleep(READ_DELAY);
            sender.send(AppEvent::PastedNext);
        });
    }
}

impl eframe::App for ClipCraft {
    /// Transparent, so the panel's rounded corners show the desktop.
    fn clear_color(&self, _visuals: &egui::Visuals) -> [f32; 4] {
        [0.0; 4]
    }

    fn logic(&mut self, ctx: &egui::Context, frame: &mut eframe::Frame) {
        if self.parked == Parked::Restored {
            self.parked = Parked::No;
            if self.visible {
                if cursor_position().is_none() {
                    // Nothing to open next to, but not off screen either.
                    ctx.send_viewport_cmd(ViewportCommand::OuterPosition(egui::pos2(100.0, 100.0)));
                }
                self.place(ctx);
                // Restoring makes the window think it has focus even if another
                // app keeps it, and eframe then skips `ViewportCommand::Focus`.
                if let Some(window) = frame.winit_window() {
                    window.focus_window();
                }
            } else {
                // Hidden again at once: eframe still shows the first frame.
                ctx.send_viewport_cmd(ViewportCommand::Visible(false));
            }
        }
        while let Ok(event) = self.events.try_recv() {
            self.handle_event(ctx, event);
        }
        if ctx.input(|i| i.viewport().close_requested()) && !self.quitting {
            ctx.send_viewport_cmd(ViewportCommand::CancelClose);
            match self.recording() {
                // Windows turns Alt+F4 into this; the window never gets the keys.
                Some(_) => self.panel.refuse_shortcut(ALT_F4_REFUSED.into()),
                None => self.hide(ctx),
            }
        }
        if let Some((id, paste_as)) = self.pending_paste {
            if ctx.input(|i| i.modifiers.any()) {
                ctx.request_repaint_after(Duration::from_millis(16));
            } else {
                self.pending_paste = None;
                self.paste(ctx, id, paste_as);
            }
        }
        // Ctrl+Plus, Ctrl+Minus and Ctrl+0 change egui's zoom; keep it.
        let scale = (ctx.zoom_factor() * 100.0).round().clamp(50.0, 200.0) as u16;
        let mut settings = self.panel.settings();
        if scale != settings.content_scale {
            settings.content_scale = scale;
            self.set_settings(ctx, settings);
        } else if (ctx.zoom_factor() - zoom_of(&settings)).abs() > 0.004 {
            // Zoomed past the allowed range: back to the nearest size kept.
            ctx.set_zoom_factor(zoom_of(&settings));
        }
        let focused = ctx.input(|i| i.viewport().focused.unwrap_or(false));
        if self.visible && self.was_focused && !focused && self.pending_paste.is_none() && !self.choosing_file {
            self.hide(ctx);
        }
        self.was_focused = self.visible && focused;
    }

    fn ui(&mut self, ui: &mut egui::Ui, frame: &mut eframe::Frame) {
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
        if let Some(request) = self.file_request.take() {
            self.ask_for_file(request, frame);
        }
        if self.pending_paste.is_some() {
            ctx.request_repaint();
        }
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use std::sync::mpsc::channel;
    use std::sync::{Mutex, PoisonError};

    use clipcraft_core::{Captured, ColorFormat, PasteAs, Settings, Shortcut, ShortcutAction, Tab, TextAction};
    use clipcraft_platform::{Startup, SystemClipboard};
    use clipcraft_storage::Store;
    use clipcraft_ui::{PanelAction, ThemeId};
    use clipcraft_win_v::WinV;
    use eframe::App;
    use eframe::egui::{Context, RawInput, ViewportCommand, ViewportId, pos2, vec2};

    use super::{AppEvent, ClipCraft, Parked, Parts, instance, position_near};
    use crate::shortcuts::Shortcuts;
    use crate::shortcuts::tests::FakeWindows;

    /// Held by tests that use the system clipboard, which they all share.
    pub(crate) static CLIPBOARD: Mutex<()> = Mutex::new(());

    /// The window commands of one frame that first receives `events`. No
    /// window exists; the commands are what eframe would carry out.
    pub(crate) fn frame(app: &mut ClipCraft, ctx: &Context, events: Vec<AppEvent>) -> Vec<ViewportCommand> {
        let (sender, receiver) = channel();
        events.into_iter().for_each(|event| sender.send(event).unwrap());
        app.events = receiver;
        let mut output =
            ctx.run_logic(&RawInput::default(), |ctx| app.logic(ctx, &mut eframe::Frame::_new_kittest()));
        output.viewport_commands.remove(&ViewportId::ROOT).unwrap_or_default()
    }

    /// An app without a window, tray or shortcuts, waiting hidden; returns
    /// its folder too.
    pub(crate) fn hidden_app(ctx: &Context, name: &str) -> (ClipCraft, std::path::PathBuf) {
        let dir = std::env::temp_dir().join(format!("clipcraft-{name}-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let (sender, events) = channel();
        let sender = super::EventSender { sender, ctx: ctx.clone() };
        let settings = Settings { window_size: Some((600.0, 700.0)), ..Settings::default() };
        let parts = Parts {
            store: Store::open(&dir.join(super::HISTORY_FILE)).unwrap(),
            clipboard: SystemClipboard::new(),
            events,
            sender: sender.clone(),
            press_paste: || {},
            tray: None,
            shortcuts: Shortcuts::new(None, &settings, |_| None),
            shortcut_problems: None,
            win_held: || false,
            numpad_digit_held: || false,
            win_v: WinV::new(|| {}),
            startup: Startup::at(&startup_key(&dir), &dir.join("clipcraft.exe")),
            ask_for_file: Box::new(|_, _| Box::new(|| None)),
            read_image: |_| Ok(String::new()),
            instance: instance::claim(&dir).unwrap().unwrap().serve(sender),
            dir: dir.clone(),
            theme: ThemeId::default(),
            settings,
            parked: Parked::Waiting,
        };
        (ClipCraft::new(ctx, parts, false), dir)
    }

    /// A registry key of the test's own instead of Windows' list of startup
    /// apps. It exists only once a test turns the setting on.
    fn startup_key(dir: &std::path::Path) -> String {
        format!(r"Software\{}", dir.file_name().unwrap().to_str().unwrap())
    }

    #[cfg(windows)]
    #[test]
    fn starting_with_windows_can_be_turned_on_and_off_and_is_read_again_when_shown() {
        use clipcraft_core::StartupState;

        let ctx = Context::default();
        let (mut app, dir) = hidden_app(&ctx, "startup");
        assert_eq!(app.startup.state(), StartupState::Off, "off by default");
        let exe = dir.join("clipcraft.exe");
        std::fs::write(&exe, "").unwrap();
        app.handle_action(&ctx, PanelAction::SetStartup(true));
        let on = (app.startup.state(), app.panel.startup().clone());
        // As Task Manager or another copy would, behind ClipCraft's back.
        let other = dir.join("other.exe");
        std::fs::write(&other, "").unwrap();
        Startup::at(&startup_key(&dir), &other).set(true).unwrap();
        frame(&mut app, &ctx, vec![AppEvent::ShowWindow]);
        let changed = app.panel.startup().clone();
        app.handle_action(&ctx, PanelAction::SetStartup(false));
        let off = (app.startup.state(), app.panel.startup().clone());
        winreg::RegKey::predef(winreg::enums::HKEY_CURRENT_USER).delete_subkey_all(startup_key(&dir)).unwrap();

        assert_eq!(on, (StartupState::On, StartupState::On));
        assert_eq!(changed, StartupState::OtherPath(other.to_str().unwrap().into()));
        assert_eq!(off, (StartupState::Off, StartupState::Off));
        drop(app);
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn choosing_how_to_paste_waits_for_the_keys_and_keeps_the_history() {
        let ctx = Context::default();
        let (mut app, dir) = hidden_app(&ctx, "paste-as");
        let id = app.store.record(&Captured::Text("#ff6842".into()), 1).unwrap();
        let before = app.store.list().unwrap();
        for (action, paste_as) in [
            (PanelAction::Paste(id), PasteAs::Original),
            (PanelAction::PasteAsText(id), PasteAs::PlainText),
            (PanelAction::PasteAsColor(id, ColorFormat::Hsl), PasteAs::Color(ColorFormat::Hsl)),
            (PanelAction::PasteChanged(id, TextAction::CleanLink), PasteAs::Changed(TextAction::CleanLink)),
        ] {
            app.handle_action(&ctx, action);
            assert_eq!(app.pending_paste, Some((id, paste_as)));
            assert_eq!(app.store.list().unwrap(), before);
        }
        drop(app);
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn copies_join_an_active_stack_and_deleted_entries_leave_it() {
        let ctx = Context::default();
        let (mut app, dir) = hidden_app(&ctx, "stack");
        let copy = |text: &str| AppEvent::Captured(Captured::Text(text.into()));
        frame(&mut app, &ctx, vec![copy("one"), copy("two")]);
        assert!(!app.stack.is_active(), "copies alone start no stack");

        let id = |app: &ClipCraft, text: &str| app.entries.iter().find(|e| e.text == text).unwrap().id;
        let (one, two) = (id(&app, "one"), id(&app, "two"));
        app.handle_action(&ctx, PanelAction::ToggleQueued(two));
        app.handle_action(&ctx, PanelAction::ToggleQueued(one));
        frame(&mut app, &ctx, vec![copy("three"), copy("two")]);
        let three = id(&app, "three");
        assert_eq!([two, one, three].map(|id| app.stack.position(id)), [Some(1), Some(2), Some(3)]);

        app.handle_action(&ctx, PanelAction::Delete(two));
        assert_eq!([one, three].map(|id| app.stack.position(id)), [Some(1), Some(2)]);
        app.handle_action(&ctx, PanelAction::ClearUnpinned);
        assert!(!app.stack.is_active());
        drop(app);
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn without_a_stack_paste_next_does_nothing_now_or_later() {
        let ctx = Context::default();
        let (mut app, dir) = hidden_app(&ctx, "no-stack");
        let id = app.store.record(&Captured::Text("one".into()), 1).unwrap();
        app.reload();
        frame(&mut app, &ctx, vec![AppEvent::PasteNext]);
        app.handle_action(&ctx, PanelAction::ToggleQueued(id));
        frame(&mut app, &ctx, vec![AppEvent::PastedNext]);
        assert_eq!((app.stack.next(), app.next_presses, app.pasting_next), (Some(id), 0, false));
        app.handle_action(&ctx, PanelAction::CancelStack);
        assert!(!app.stack.is_active());
        drop(app);
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    #[ignore = "writes the system clipboard; run it in a session or window station of its own"]
    fn a_copy_in_another_app_is_captured() {
        let _turn = CLIPBOARD.lock().unwrap_or_else(PoisonError::into_inner);
        let clipboard = SystemClipboard::new();
        let (sender, captured) = channel();
        clipboard.watch(move |content, private| drop(sender.send((content, private))));
        let next = || captured.recv_timeout(std::time::Duration::from_secs(20)).expect("the copy");
        let mut other = arboard::Clipboard::new().unwrap();
        other.set_text("copied elsewhere").unwrap();
        assert_eq!(next(), (Captured::Text("copied elsewhere".into()), false));
        let rgba = [255, 0, 0, 255, 0, 0, 255, 255];
        other.set_image(arboard::ImageData { width: 2, height: 1, bytes: rgba[..].into() }).unwrap();
        let image = clipcraft_core::RgbaImage { width: 2, height: 1, rgba: rgba.into() };
        assert_eq!(next(), (Captured::Image(image), false));
        // Its thread lives on, but leaves the clipboard to the other tests.
        clipboard.set_paused(true);
    }

    #[test]
    #[ignore = "writes the system clipboard; run it in a session or window station of its own"]
    fn each_press_puts_the_next_entry_on_the_clipboard() {
        let _turn = CLIPBOARD.lock().unwrap_or_else(PoisonError::into_inner);
        let ctx = Context::default();
        let (mut app, dir) = hidden_app(&ctx, "stack-clipboard");
        let on_clipboard = || arboard::Clipboard::new().unwrap().get_text().unwrap();
        let ids = ["one", "two", "three"].map(|text| app.store.record(&Captured::Text(text.into()), 1).unwrap());
        app.reload();
        ids.into_iter().for_each(|id| app.handle_action(&ctx, PanelAction::ToggleQueued(id)));

        // The second press waits until the first paste is over.
        frame(&mut app, &ctx, vec![AppEvent::PasteNext, AppEvent::PasteNext]);
        assert_eq!((on_clipboard().as_str(), app.stack.len()), ("one", 2));
        frame(&mut app, &ctx, vec![AppEvent::PastedNext]);
        assert_eq!((on_clipboard().as_str(), app.stack.len()), ("two", 1));
        frame(&mut app, &ctx, vec![AppEvent::PastedNext]);
        assert_eq!(app.stack.len(), 1, "no press left");
        frame(&mut app, &ctx, vec![AppEvent::PasteNext]);
        assert_eq!((on_clipboard().as_str(), app.stack.is_active()), ("three", false));
        drop(app);
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    #[ignore = "takes a system-wide shortcut; run it on a desktop nobody is using"]
    fn the_shortcut_is_held_only_while_a_stack_is_active() {
        let ctx = Context::default();
        let (mut app, dir) = hidden_app(&ctx, "stack-shortcut");
        let system = || Some(Box::new(super::GlobalHotKeyManager::new().unwrap()) as Box<dyn super::Registrar>);
        app.shortcuts = Shortcuts::new(system(), &Settings::default(), |_| None);
        // Stands for another app that wants the same shortcuts.
        let mut other = Shortcuts::new(system(), &Settings::default(), |_| None);
        let mut free = || {
            other.hold_next(true);
            let text = other.working(ShortcutAction::PasteNext).unwrap().to_owned();
            other.hold_next(false);
            text
        };
        let id = app.store.record(&Captured::Text("one".into()), 1).unwrap();
        app.reload();
        assert_eq!(free(), "Ctrl+Alt+N");
        app.handle_action(&ctx, PanelAction::ToggleQueued(id));
        assert_eq!(app.shortcuts.working(ShortcutAction::PasteNext), Some("Ctrl+Alt+N"));
        assert_eq!(free(), "Ctrl+Alt+Shift+N", "the first is taken");
        app.handle_action(&ctx, PanelAction::CancelStack);
        assert_eq!(app.shortcuts.working(ShortcutAction::PasteNext), None);
        assert_eq!(free(), "Ctrl+Alt+N", "given back");
        drop(app);
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn a_window_started_hidden_is_restored_off_screen_before_it_is_placed() {
        let ctx = Context::default();
        let (mut app, dir) = hidden_app(&ctx, "parked");
        let show = ViewportCommand::Visible(true);
        let moves = |commands: &[ViewportCommand]| {
            commands.iter().any(|command| matches!(command, ViewportCommand::OuterPosition(_)))
        };

        assert!(!frame(&mut app, &ctx, vec![]).contains(&show), "stays hidden until opened");

        let restored = frame(&mut app, &ctx, vec![AppEvent::ToggleWindow(Tab::All)]);
        assert!(restored.contains(&show) && restored.contains(&ViewportCommand::Minimized(false)));
        assert!(restored.contains(&ViewportCommand::InnerSize(vec2(600.0, 700.0))), "keeps the saved size");
        assert!(!moves(&restored), "paints off screen first");

        let placed = frame(&mut app, &ctx, vec![]);
        assert!(moves(&placed) && placed.contains(&ViewportCommand::Focus));

        let hidden = frame(&mut app, &ctx, vec![AppEvent::ToggleWindow(Tab::All)]);
        assert!(hidden.contains(&ViewportCommand::Visible(false)));

        let shown_again = frame(&mut app, &ctx, vec![AppEvent::ShowWindow]);
        assert!(moves(&shown_again) && shown_again.contains(&show), "opens in one step from now on");

        app.visible = false;
        app.parked = Parked::Waiting;
        let toggle = || AppEvent::ToggleWindow(Tab::All);
        frame(&mut app, &ctx, vec![toggle(), toggle()]);
        assert_eq!(frame(&mut app, &ctx, vec![]), [ViewportCommand::Visible(false)], "hidden before it was placed");
        drop(app);
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn a_new_shortcut_works_at_once_and_is_saved() {
        let ctx = Context::default();
        let (mut app, dir) = hidden_app(&ctx, "shortcuts");
        let windows = FakeWindows::default();
        windows.give_away("ctrl+shift+KeyK");
        app.shortcuts = Shortcuts::new(Some(Box::new(windows.clone())), &Settings::default(), |_| None);
        assert_eq!(app.shortcuts.start(), None);
        let press = |text: &str| AppEvent::Shortcut(text.parse::<global_hotkey::hotkey::HotKey>().unwrap().id());
        let record = |app: &mut ClipCraft, key: &str| {
            let shortcut = Shortcut::key(key).unwrap().with(true, false, true);
            app.handle_action(&ctx, PanelAction::SetShortcut(ShortcutAction::OpenWindow, shortcut));
        };
        frame(&mut app, &ctx, vec![press("ctrl+alt+KeyV")]);
        assert!(app.visible);
        app.handle_action(&ctx, PanelAction::RecordShortcut(ShortcutAction::OpenWindow));

        record(&mut app, "K");
        assert!(app.recording().is_some(), "taken: still waiting for another");
        frame(&mut app, &ctx, vec![press("ctrl+alt+shift+KeyV"), AppEvent::WinV]);
        assert!(app.visible && app.recording().is_some(), "ClipCraft's own shortcuts do not act meanwhile");
        assert!(windows.holds(&["ctrl+alt+KeyV", "ctrl+alt+shift+KeyV"]));
        assert_eq!(super::load_settings(&dir).open_shortcut, ShortcutAction::OpenWindow.default_shortcut());

        app.numpad_digit_held = || true;
        record(&mut app, "1");
        assert!(app.recording().is_some(), "a digit of the number pad would not work");
        app.win_held = || true;
        record(&mut app, "J");
        assert!(app.recording().is_none());
        assert_eq!(super::load_settings(&dir).open_shortcut.to_string(), "Win+Ctrl+Shift+J");
        frame(&mut app, &ctx, vec![press("ctrl+alt+KeyV")]);
        assert!(app.visible, "the old shortcut does nothing");
        frame(&mut app, &ctx, vec![press("super+ctrl+shift+KeyJ")]);
        assert!(!app.visible, "the new one hides the window");

        app.handle_action(&ctx, PanelAction::ResetShortcut(ShortcutAction::OpenWindow));
        assert!(windows.holds(&["ctrl+alt+KeyV", "ctrl+alt+shift+KeyV"]));
        assert_eq!(super::load_settings(&dir), app.panel.settings());
        drop(app);
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn closing_the_window_hides_it_unless_it_waits_for_a_shortcut() {
        let ctx = Context::default();
        let (mut app, dir) = hidden_app(&ctx, "close");
        let close = |app: &mut ClipCraft| {
            let mut input = RawInput::default();
            input.viewports.entry(ViewportId::ROOT).or_default().events.push(eframe::egui::ViewportEvent::Close);
            let mut output = ctx.run_logic(&input, |ctx| app.logic(ctx, &mut eframe::Frame::_new_kittest()));
            output.viewport_commands.remove(&ViewportId::ROOT).unwrap_or_default()
        };
        app.visible = true;
        app.handle_action(&ctx, PanelAction::RecordShortcut(ShortcutAction::OpenWindow));
        let commands = close(&mut app);
        assert!(commands.contains(&ViewportCommand::CancelClose));
        assert!(app.visible && app.recording().is_some(), "Alt+F4 is refused like any other shortcut");

        app.panel.stop_recording();
        assert!(close(&mut app).contains(&ViewportCommand::CancelClose));
        assert!(!app.visible);
        drop(app);
        let _ = std::fs::remove_dir_all(dir);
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
