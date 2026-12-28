//! The ClipCraft history panel: a borderless window with a search box, All
//! and Pinned tabs, and the history in the current theme's layout (a list, a
//! list beside a preview, a grid of cards or a shelf). Every entry shows its
//! Alt+N key. The panel only reports what the user asked for as
//! [`PanelAction`]s; the app applies them to the store and the clipboard.

mod cards;
mod collections;
mod list;
mod preview;
mod restore;
pub mod theme;
mod widgets;

use std::collections::{HashMap, HashSet};

use clipcraft_core::{
    Collection, ColorFormat, Entry, MAX_LABEL_CHARS, PaletteFormat, PasteStack, Settings, Shortcut, ShortcutAction,
    StartupState, Tab, TextAction, filter_entries,
};
use collections::{Naming, NamingState};
use egui::{
    Align, Button, Color32, CornerRadius, CursorIcon, Event, Frame, Key, Layout as EguiLayout, Margin, Modifiers, Popup,
    Rect, ResizeDirection, Response, RichText, Sense, Shadow, Stroke, StrokeKind, Ui, UiBuilder, Vec2,
    ViewportCommand, text::LayoutJob,
};
pub use restore::{RestorePreview, settings_changes};
pub use theme::{ThemeId, install as install_theme};
use theme::{Layout, Look, TabStyle};
use widgets::{Icon, Images, icon_button, key_hint, pill};

/// What the menu item that queues an entry says beside it.
const STACK_KEY: &str = "Ctrl+Enter";

pub(crate) const QUICK_KEYS: [Key; 9] =
    [Key::Num1, Key::Num2, Key::Num3, Key::Num4, Key::Num5, Key::Num6, Key::Num7, Key::Num8, Key::Num9];
const TABS: [Tab; 3] = [Tab::All, Tab::Pinned, Tab::Collection];
/// Room kept for the search box and the ⋯ button beside Shelf's tabs.
const SHELF_SEARCH: f32 = 250.0;
/// Longest name of a tab, so one collection's cannot fill the row.
const TAB_TEXT_WIDTH: f32 = 170.0;
const FOOTER_HEIGHT: f32 = 46.0;
/// Room for the hard shadow of themes that have one.
const HARD_SHADOW: f32 = 7.0;

#[derive(Debug, Clone, PartialEq)]
pub enum PanelAction {
    Paste(i64),
    /// Paste formatted text without its formatting.
    PasteAsText(i64),
    /// Paste a colour written in the given format.
    PasteAsColor(i64, ColorFormat),
    /// Paste a link or JSON changed by the action.
    PasteChanged(i64, TextAction),
    /// Choose a file and save an image to it.
    SaveImage(i64),
    /// Add the entry to the paste stack, or take it out.
    ToggleQueued(i64),
    /// Paste the paste stack's next entry.
    PasteNext,
    CancelStack,
    TogglePin(i64),
    SetLabel(i64, String),
    Delete(i64),
    ClearUnpinned,
    /// Create a collection that starts with the entry, if there is one.
    CreateCollection { name: String, entry: Option<i64> },
    RenameCollection(i64, String),
    /// Delete a collection but not its entries.
    DeleteCollection(i64),
    /// Put the entry in the collection, or take it out.
    SetCollected { collection: i64, entry: i64, collected: bool },
    /// Copy the colours of a collection.
    CopyPalette(i64, PaletteFormat),
    SetPaused(bool),
    SetTheme(ThemeId),
    SetSettings(Settings),
    /// Start ClipCraft when the user signs in, or no longer.
    SetStartup(bool),
    /// Wait for the keys of a new shortcut; see [`HistoryPanel::record_shortcut`].
    RecordShortcut(ShortcutAction),
    /// The keys pressed as the new shortcut. The window cannot tell whether a
    /// Windows key was among them.
    SetShortcut(ShortcutAction, Shortcut),
    ResetShortcut(ShortcutAction),
    /// Choose a file and write a backup to it.
    BackUp,
    /// Choose a backup and show what restoring it changes.
    ChooseBackup,
    /// Restore the backup whose changes are shown.
    Restore,
    CancelRestore,
    Hide,
    Quit,
}

/// Which version of an image entry to load.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ImageDetail {
    Thumbnail,
    /// The full image, for the preview pane.
    Full,
}

/// How Settings shows a shortcut that works in any app.
#[derive(Debug, Clone, Default)]
pub struct ShortcutInfo {
    /// E.g. "Ctrl+Alt+V".
    pub shown: String,
    /// The environment variable that sets it, so Settings cannot change it.
    pub variable: Option<&'static str>,
    /// False if another app has it.
    pub works: bool,
}

/// Loads the PNG of an image entry.
pub type ImageSource<'a> = &'a mut dyn FnMut(i64, ImageDetail) -> Option<Vec<u8>>;

#[derive(Default)]
pub struct HistoryPanel {
    query: String,
    tab: Tab,
    selected: usize,
    scroll_to_selected: bool,
    focus_search: bool,
    /// What is being named and the name typed so far.
    naming: NamingState,
    /// A problem to show above the list, such as a failed paste.
    status: Option<String>,
    /// Whether `status` is good news instead.
    good_news: bool,
    /// The backup the user is asked about, instead of showing the history.
    restore: Option<RestorePreview>,
    /// How the window is opened, e.g. "Ctrl+Alt+V", for the empty state.
    shortcut: Option<String>,
    theme: ThemeId,
    images: Images,
    settings: Settings,
    startup: StartupState,
    /// In the order of [`ShortcutAction::ALL`].
    shortcuts: [ShortcutInfo; 3],
    /// The shortcut being changed, and why the last keys were refused.
    recording: Option<(ShortcutAction, Option<String>)>,
    /// Labelled entries showing their original content until the panel is
    /// shown again.
    revealed: HashSet<i64>,
    collections: Vec<Collection>,
    /// The one the collections tab shows; always one of `collections`.
    collection: Option<i64>,
    stack: PasteStack,
    /// The shortcut that pastes the stack's next entry, while it is taken.
    stack_shortcut: Option<String>,
}

/// What the layouts share while drawing one frame.
pub(crate) struct Shared<'a, 's> {
    pub look: Look,
    pub settings: Settings,
    pub images: &'a mut Images,
    pub source: ImageSource<'s>,
    pub actions: &'a mut Vec<PanelAction>,
    pub naming: &'a mut NamingState,
    pub revealed: &'a mut HashSet<i64>,
    pub stack: &'a PasteStack,
    pub collections: &'a [Collection],
    pub selected: usize,
    pub scroll_to_selected: bool,
    /// A click selects (and a double click pastes) instead of pasting.
    pub select_on_click: bool,
    /// The entry the user clicked to select.
    pub clicked: Option<usize>,
}

impl Shared<'_, '_> {
    /// Handles clicks, scrolling and the context menu of one entry.
    pub fn respond(&mut self, index: usize, entry: &Entry, response: &Response) {
        if index == self.selected && self.scroll_to_selected {
            response.scroll_to_me(None);
        }
        // Without a stack a Ctrl+click is an ordinary click.
        let queueing = self.stack.is_active() && response.ctx.input(|i| i.modifiers.command);
        if queueing {
            if response.clicked() {
                self.actions.push(PanelAction::ToggleQueued(entry.id));
            }
        } else if self.select_on_click {
            if response.clicked() {
                self.clicked = Some(index);
            }
            if response.double_clicked() {
                self.actions.push(PanelAction::Paste(entry.id));
            }
        } else if response.clicked() {
            self.actions.push(PanelAction::Paste(entry.id));
        }
        if response.hovered() {
            response.ctx.set_cursor_icon(CursorIcon::PointingHand);
        }
        let mut menu = self.menu();
        response.context_menu(|ui| entry_menu(ui, entry, &mut menu));
    }

    /// What an entry's menu changes.
    pub fn menu(&mut self) -> EntryMenu<'_> {
        EntryMenu { actions: self.actions, naming: self.naming, revealed: self.revealed, stack: self.stack, collections: self.collections }
    }

    /// Whether the entry's label hides its content.
    pub fn masked(&self, entry: &Entry) -> bool {
        entry.label.is_some() && !self.revealed.contains(&entry.id)
    }

    pub fn title(&self, entry: &Entry, max_chars: usize) -> String {
        widgets::title(entry, max_chars, self.masked(entry))
    }

    pub fn details(&self, entry: &Entry) -> String {
        widgets::details(entry, self.masked(entry))
    }

    pub fn thumbnail(&mut self, ui: &Ui, id: i64) -> Option<egui::TextureHandle> {
        let gray = self.look.grayscale_images;
        self.images.thumbnail(ui, id, gray, &mut *self.source)
    }
}

impl HistoryPanel {
    /// Prepares the panel for being shown again on `tab`: search focused,
    /// first row selected, labels masking their entries again.
    pub fn reset_for_show(&mut self, tab: Tab) {
        self.query.clear();
        self.tab = tab;
        self.selected = 0;
        self.naming = None;
        self.recording = None;
        self.revealed.clear();
        self.focus_search = true;
        self.scroll_to_selected = true;
    }

    pub fn tab(&self) -> Tab {
        self.tab
    }

    pub fn settings(&self) -> Settings {
        self.settings
    }

    pub fn set_settings(&mut self, settings: Settings) {
        self.settings = settings.clamped();
    }

    pub fn startup(&self) -> &StartupState {
        &self.startup
    }

    /// Shows whether ClipCraft starts at sign-in.
    pub fn set_startup(&mut self, startup: StartupState) {
        self.startup = startup;
    }

    pub fn set_status(&mut self, status: Option<String>) {
        self.status = status;
        self.good_news = false;
    }

    /// Shows that something worked, where problems are shown.
    pub fn set_notice(&mut self, notice: String) {
        self.status = Some(notice);
        self.good_news = true;
    }

    pub fn status(&self) -> Option<&str> {
        self.status.as_deref()
    }

    /// Asks whether to restore a backup, or goes back to the history.
    pub fn set_restore(&mut self, restore: Option<RestorePreview>) {
        if restore.is_some() {
            self.naming = None;
            self.recording = None;
        } else if self.restore.is_some() {
            self.focus_search = true;
        }
        self.restore = restore;
    }

    pub fn restore(&self) -> Option<&RestorePreview> {
        self.restore.as_ref()
    }

    pub fn set_shortcut(&mut self, shortcut: Option<String>) {
        self.shortcut = shortcut;
    }

    pub fn set_shortcuts(&mut self, shortcuts: [ShortcutInfo; 3]) {
        self.shortcuts = shortcuts;
    }

    /// Reports the next keys as the new shortcut of `action` instead of acting
    /// on them, until [`HistoryPanel::stop_recording`] or Esc.
    pub fn record_shortcut(&mut self, action: ShortcutAction) {
        self.naming = None;
        self.recording = Some((action, None));
    }

    pub fn recording(&self) -> Option<ShortcutAction> {
        self.recording.as_ref().map(|(action, _)| *action)
    }

    /// Says why the pressed keys cannot be the new shortcut.
    pub fn refuse_shortcut(&mut self, problem: String) {
        if let Some((_, shown)) = &mut self.recording {
            *shown = Some(problem);
        }
    }

    pub fn stop_recording(&mut self) {
        self.recording = None;
        self.focus_search = true;
    }

    /// Lists the collections. If the one shown is gone, the first is shown
    /// instead, or all entries.
    pub fn set_collections(&mut self, collections: Vec<Collection>) {
        self.collections = collections;
        if self.shown_collection().is_none() {
            self.collection = self.collections.first().map(|c| c.id);
            if self.tab == Tab::Collection {
                self.tab = Tab::All;
                self.selected = 0;
            }
        }
    }

    pub fn show_collection(&mut self, id: i64) {
        self.collection = Some(id);
        self.tab = Tab::Collection;
        self.selected = 0;
        self.scroll_to_selected = true;
    }

    fn shown_collection(&self) -> Option<&Collection> {
        self.collections.iter().find(|c| Some(c.id) == self.collection)
    }

    /// The entries of the collection, in its order.
    fn collected<'e>(collection: Option<&Collection>, entries: &'e [Entry]) -> Vec<&'e Entry> {
        let by_id: HashMap<i64, &Entry> = entries.iter().map(|e| (e.id, e)).collect();
        collection.into_iter().flat_map(|c| &c.entries).filter_map(|id| by_id.get(id).copied()).collect()
    }

    /// Shows the paste stack and the shortcut that pastes its next entry.
    pub fn set_stack(&mut self, stack: PasteStack, shortcut: Option<String>) {
        self.stack = stack;
        self.stack_shortcut = shortcut;
    }

    pub fn theme(&self) -> ThemeId {
        self.theme
    }

    /// Switches to the theme's look. The app resizes the window.
    pub fn set_theme(&mut self, ctx: &egui::Context, theme: ThemeId) {
        self.theme = theme;
        theme::apply(ctx, theme);
        self.scroll_to_selected = true;
    }

    /// Drops cached images of entries no longer in the history.
    pub fn retain_thumbnails(&mut self, entries: &[Entry]) {
        self.images.retain(entries);
    }

    pub fn show(&mut self, ui: &mut Ui, entries: &[Entry], paused: bool, source: ImageSource<'_>) -> Vec<PanelAction> {
        let look = self.theme.look();
        let mut actions = Vec::new();
        if self.restore.is_some() {
            self.restore_page(ui, &look, paused, &mut actions);
            return actions;
        }
        let visible = if self.tab == Tab::Collection {
            filter_entries(Self::collected(self.shown_collection(), entries), self.tab, &self.query)
        } else {
            filter_entries(entries, self.tab, &self.query)
        };
        self.selected = self.selected.min(visible.len().saturating_sub(1));
        let selected_id = visible.get(self.selected).map(|e| e.id);
        if let Some(action) = self.recording() {
            self.record_keys(ui, action, &mut actions);
        } else if self.naming.is_some() {
            self.name_keys(ui, &mut actions);
        } else {
            self.list_keys(ui, look.layout, &visible, selected_id, &mut actions);
        }

        let inner = ui.max_rect();
        let window = self.window(ui, &look, paused, &mut actions);
        let body = window.shrink(look.padding);
        let footer_top = if look.footer { window.bottom() - FOOTER_HEIGHT } else { body.bottom() };
        let content = UiBuilder::new()
            .max_rect(Rect::from_min_max(body.min, egui::pos2(body.right(), footer_top - 4.0)))
            .layout(EguiLayout::top_down(Align::Min));
        ui.scope_builder(content, |ui| {
            self.header(ui, &look, paused, entries, &mut actions);
            self.status_bar(ui, &look);
            self.name_bar(ui, &look);
            self.shortcut_bar(ui, &look, &mut actions);
            self.stack_bar(ui, &look, entries, &mut actions);
            let viewport = ui.available_rect_before_wrap().height();
            let fitted = if visible.is_empty() {
                empty_state(ui, &look, self.tab, &self.query, self.shortcut.as_deref());
                let shared = self.shared(look, source, &mut actions);
                f32::from(shared.settings.min_visible_items) * (list::min_row_height(ui, &shared) + look.row_gap)
            } else {
                self.body(ui, look, &visible, source, &mut actions)
            };
            self.fit_height(ui, look.layout, inner, viewport, fitted);
        });
        if look.footer {
            footer(ui, &look, Rect::from_min_max(egui::pos2(window.left(), footer_top), window.max));
        }
        resize_grip(ui, window, &look);
        actions
    }

    /// Asks about the chosen backup in the place of the history, so no key or
    /// click pastes meanwhile.
    fn restore_page(&mut self, ui: &mut Ui, look: &Look, paused: bool, actions: &mut Vec<PanelAction>) {
        let window = self.window(ui, look, paused, actions);
        let content = UiBuilder::new().max_rect(window.shrink(look.padding + 6.0)).layout(EguiLayout::top_down(Align::Min));
        ui.scope_builder(content, |ui| {
            self.status_bar(ui, look);
            if let Some(preview) = &self.restore {
                restore::show(ui, look, preview, actions);
            }
        });
        resize_grip(ui, window, look);
    }

    /// Paints the window and makes its empty parts drag it; returns its rect.
    fn window(&mut self, ui: &mut Ui, look: &Look, paused: bool, actions: &mut Vec<PanelAction>) -> Rect {
        let mut window = ui.max_rect();
        if look.hard_shadow {
            window.max -= Vec2::splat(HARD_SHADOW);
        }
        // Registered first, so every widget drawn later sits on top of it:
        // dragging any empty part of the panel moves the window.
        let background = ui.interact(window, ui.scope_id().with("window-drag"), Sense::click_and_drag());
        if background.drag_started() {
            ui.ctx().send_viewport_cmd(ViewportCommand::StartDrag);
        }
        if self.restore.is_none() {
            background.context_menu(|ui| window_menu(ui, &self.menu_info(paused), actions));
        }
        paint_window(ui, look, window);
        window
    }

    fn menu_info(&self, paused: bool) -> MenuInfo<'_> {
        MenuInfo { theme: self.theme, settings: self.settings, startup: &self.startup, shortcuts: &self.shortcuts, paused }
    }

    fn shared<'a, 's>(&'a mut self, look: Look, source: ImageSource<'s>, actions: &'a mut Vec<PanelAction>) -> Shared<'a, 's> {
        Shared {
            look,
            settings: self.settings,
            images: &mut self.images,
            source,
            actions,
            naming: &mut self.naming,
            revealed: &mut self.revealed,
            stack: &self.stack,
            collections: &self.collections,
            selected: self.selected,
            scroll_to_selected: self.scroll_to_selected,
            select_on_click: look.layout == Layout::Split,
            clicked: None,
        }
    }

    /// Draws the entries; returns the height the list layouts need to fit
    /// the first rows (0 for the card layouts).
    fn body(&mut self, ui: &mut Ui, look: Look, visible: &[&Entry], source: ImageSource<'_>, actions: &mut Vec<PanelAction>) -> f32 {
        let mut shared = self.shared(look, source, actions);
        let fitted = match look.layout {
            Layout::List => list::show(ui, &mut shared, visible),
            Layout::Split => {
                let full = ui.available_rect_before_wrap();
                let left_width = (full.width() * 0.45).clamp(240.0, 440.0);
                let left = Rect::from_min_size(full.min, Vec2::new(left_width, full.height()));
                let right = Rect::from_min_max(egui::pos2(left.right() + 18.0, full.top() + 4.0), full.max);
                ui.painter().vline(left.right() + 9.0, full.y_range(), Stroke::new(1.0, look.divider));
                let fitted = ui.scope_builder(UiBuilder::new().max_rect(left), |ui| list::show(ui, &mut shared, visible)).inner;
                let entry = visible.get(shared.clicked.unwrap_or(shared.selected)).copied();
                ui.scope_builder(UiBuilder::new().max_rect(right), |ui| preview::show(ui, &mut shared, entry));
                fitted
            }
            Layout::Grid => {
                cards::grid(ui, &mut shared, visible);
                0.0
            }
            Layout::Shelf => {
                cards::shelf(ui, &mut shared, visible);
                0.0
            }
        };
        if let Some(index) = shared.clicked {
            self.selected = index;
        }
        self.scroll_to_selected = false;
        fitted
    }

    /// With "Maximum visible items" set, resizes the window so the list
    /// shows the first rows without scrolling, within the screen. Card
    /// layouts keep the size the user gives them.
    fn fit_height(&self, ui: &Ui, layout: Layout, inner: Rect, viewport: f32, fitted: f32) {
        if self.settings.max_visible_items == 0 || !matches!(layout, Layout::List | Layout::Split) {
            return;
        }
        let min = self.theme.window_size().1.y;
        let (top, monitor) = ui.ctx().input(|i| {
            let viewport = i.viewport();
            (viewport.outer_rect.map_or(0.0, |r| r.top()), viewport.monitor_size.map(|m| m.y))
        });
        let wanted = fit_window_height(inner.height(), viewport, fitted, (min, monitor.map(|m| m - top.max(0.0) - 12.0)));
        if (wanted - inner.height()).abs() > 1.0 {
            ui.ctx().send_viewport_cmd(ViewportCommand::InnerSize(Vec2::new(inner.width(), wanted)));
        }
    }

    fn list_keys(
        &mut self,
        ui: &mut Ui,
        layout: Layout,
        visible: &[&Entry],
        selected: Option<i64>,
        actions: &mut Vec<PanelAction>,
    ) {
        let quick_paste = self.settings.quick_paste;
        let steps = self.step_keys(ui, layout);
        if steps != 0 {
            let last = visible.len().saturating_sub(1) as isize;
            self.selected = (self.selected as isize + steps).clamp(0, last.max(0)) as usize;
            self.scroll_to_selected = true;
        }
        ui.input_mut(|input| {
            // Before Ctrl+Enter, which also matches with Shift held.
            if input.consume_key(Modifiers::COMMAND | Modifiers::SHIFT, Key::Enter) && self.stack.is_active() {
                actions.push(PanelAction::CancelStack);
            }
            if input.consume_key(Modifiers::COMMAND, Key::Tab) {
                self.tab = match self.tab {
                    Tab::All => Tab::Pinned,
                    Tab::Pinned if self.collection.is_some() => Tab::Collection,
                    _ => Tab::All,
                };
                self.selected = 0;
            }
            if input.consume_key(Modifiers::NONE, Key::Escape) {
                if self.query.is_empty() {
                    actions.push(PanelAction::Hide);
                } else {
                    self.query.clear();
                }
            }
            if input.consume_key(Modifiers::COMMAND, Key::F) {
                self.focus_search = true;
            }
            for (index, key) in QUICK_KEYS.iter().enumerate() {
                if quick_paste
                    && input.consume_key(Modifiers::ALT, *key)
                    && let Some(entry) = visible.get(index)
                {
                    actions.push(PanelAction::Paste(entry.id));
                }
            }
        });
        let Some(id) = selected else { return };
        ui.input_mut(|input| {
            if input.consume_key(Modifiers::COMMAND, Key::Enter) {
                actions.push(PanelAction::ToggleQueued(id));
            }
            if input.consume_key(Modifiers::SHIFT, Key::Enter) {
                actions.push(PanelAction::PasteAsText(id));
            }
            if input.consume_key(Modifiers::NONE, Key::Enter) {
                actions.push(PanelAction::Paste(id));
            }
            if input.consume_key(Modifiers::COMMAND, Key::P) {
                actions.push(PanelAction::TogglePin(id));
            }
            if input.consume_key(Modifiers::COMMAND, Key::Delete) {
                actions.push(PanelAction::Delete(id));
            }
            if input.consume_key(Modifiers::NONE, Key::F2) {
                let label = visible[self.selected].label.clone().unwrap_or_default();
                self.naming = Some((Naming::Label(id), label));
            }
        });
    }

    /// How far the arrow keys move the selection in this layout. Left and
    /// Right only move it while the search box is empty, so they still move
    /// the text cursor in a query.
    fn step_keys(&self, ui: &mut Ui, layout: Layout) -> isize {
        let sideways = self.query.is_empty() && matches!(layout, Layout::Grid | Layout::Shelf);
        let row = if layout == Layout::Grid { 2 } else { 1 };
        ui.input_mut(|input| {
            let mut steps = 0;
            if input.consume_key(Modifiers::NONE, Key::ArrowDown) {
                steps += row;
            }
            if input.consume_key(Modifiers::NONE, Key::ArrowUp) {
                steps -= row;
            }
            if sideways && input.consume_key(Modifiers::NONE, Key::ArrowRight) {
                steps += 1;
            }
            if sideways && input.consume_key(Modifiers::NONE, Key::ArrowLeft) {
                steps -= 1;
            }
            steps
        })
    }

    fn name_keys(&mut self, ui: &mut Ui, actions: &mut Vec<PanelAction>) {
        let (enter, escape) = ui.input_mut(|input| {
            (input.consume_key(Modifiers::NONE, Key::Enter), input.consume_key(Modifiers::NONE, Key::Escape))
        });
        if enter && let Some((naming, name)) = self.naming.take() {
            actions.push(naming.action(name));
        }
        if escape {
            self.naming = None;
        }
        if enter || escape {
            self.focus_search = true;
        }
    }

    /// Takes every key from the search box and the list, and reports the first
    /// that can be a shortcut.
    fn record_keys(&mut self, ui: &mut Ui, action: ShortcutAction, actions: &mut Vec<PanelAction>) {
        let mut problem = None;
        let mut cancelled = false;
        ui.input_mut(|input| {
            let held = input.modifiers;
            input.events.retain(|event| {
                match event {
                    Event::Key { key: Key::Escape, pressed: true, modifiers, .. } if modifiers.is_none() => cancelled = true,
                    Event::Key { key, physical_key, pressed: true, repeat: false, modifiers } => {
                        match pressed_shortcut(*key, *physical_key, *modifiers) {
                            Some(shortcut) => actions.push(PanelAction::SetShortcut(action, shortcut)),
                            None => {
                                problem = Some("Use a letter, a digit, F1 to F24, an arrow, Space, Insert, Delete, Home, End, PageUp or PageDown.");
                            }
                        }
                    }
                    Event::Cut | Event::Copy | Event::Paste(_) | Event::PasteImage(_) => {
                        match clipboard_shortcut(event, held) {
                            Some(shortcut) => actions.push(PanelAction::SetShortcut(action, shortcut)),
                            None => {
                                problem =
                                    Some("Cut, copy and paste belong to the app you are using. Choose another shortcut.");
                            }
                        }
                    }
                    Event::Key { .. } | Event::Text(_) | Event::Ime(_) => {}
                    _ => return true,
                }
                false
            });
        });
        if let Some(problem) = problem {
            self.refuse_shortcut(problem.to_owned());
        }
        if cancelled {
            self.stop_recording();
        }
    }

    fn header(&mut self, ui: &mut Ui, look: &Look, paused: bool, entries: &[Entry], actions: &mut Vec<PanelAction>) {
        if look.layout == Layout::Shelf {
            ui.horizontal(|ui| {
                self.tabs_row(ui, look, entries, actions);
                ui.with_layout(EguiLayout::right_to_left(Align::Center), |ui| {
                    let more = ui.add(icon_button(Icon::More, 16.0, look.text)).on_hover_text("More");
                    Popup::menu(&more).show(|ui| window_menu(ui, &self.menu_info(paused), actions));
                    let width = (ui.available_width() * 0.62).clamp(200.0, 520.0).min(ui.available_width());
                    let row = EguiLayout::left_to_right(Align::Center);
                    ui.allocate_ui_with_layout(Vec2::new(width, 44.0), row, |ui| self.search(ui, look, paused, actions));
                });
            });
            ui.add_space(12.0);
            return;
        }
        self.search(ui, look, paused, actions);
        if look.search_rule {
            ui.add_space(4.0);
            rule(ui, look);
            ui.add_space(2.0);
        } else {
            ui.add_space(8.0);
        }
        self.tabs_row(ui, look, entries, actions);
        if look.tabs_rule {
            rule(ui, look);
        }
        ui.add_space(if look.layout == Layout::Grid { 14.0 } else { 8.0 });
    }

    fn search(&mut self, ui: &mut Ui, look: &Look, paused: bool, actions: &mut Vec<PanelAction>) {
        let before = self.query.clone();
        let id = ui.scope_id().with("search");
        let focused = ui.memory(|m| m.has_focus(id));
        let border = if focused && !look.mono_ui && look.input_border_width < 2.0 {
            look.accent.gamma_multiply(0.75)
        } else {
            look.input_border
        };
        let vertical = (look.search_size * 0.55) as i8;
        let frame = if look.search_boxed {
            Frame::new()
                .fill(look.input)
                .stroke(Stroke::new(look.input_border_width, border))
                .corner_radius(CornerRadius::same(look.search_radius))
                .inner_margin(Margin { left: 14, right: 8, top: vertical, bottom: vertical })
        } else {
            Frame::new().inner_margin(Margin { left: 10, right: 4, top: 6, bottom: 6 })
        };
        frame.show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 12.0;
                let prompt = if look.mono_ui {
                    RichText::new(">").font(look.font(look.search_size + 3.0)).color(look.text)
                } else {
                    Icon::Search.text(look.search_size + 1.0).color(look.text)
                };
                ui.label(prompt);
                ui.with_layout(EguiLayout::right_to_left(Align::Center), |ui| {
                    self.search_buttons(ui, look, paused, actions);
                    let hint = RichText::new("Search clipboard").color(look.text_secondary).font(search_font(look));
                    let edit = ui.add(
                        egui::TextEdit::singleline(&mut self.query)
                            .id(id)
                            .hint_text(hint)
                            .frame(Frame::NONE)
                            .text_color(look.text)
                            .desired_width(f32::INFINITY)
                            .font(search_font(look)),
                    );
                    let nothing_focused = ui.memory(|m| m.focused().is_none());
                    if self.focus_search || (self.naming.is_none() && nothing_focused) {
                        edit.request_focus();
                        self.focus_search = false;
                    }
                });
            });
        });
        if before != self.query {
            self.selected = 0;
            self.scroll_to_selected = true;
        }
    }

    /// The ⋯ menu, the theme picker and the "Paused" chip, right to left.
    fn search_buttons(&self, ui: &mut Ui, look: &Look, paused: bool, actions: &mut Vec<PanelAction>) {
        // Every theme keeps the ⋯ menu, so the theme can always be changed;
        // Shelf has it beside the search box instead.
        if look.layout != Layout::Shelf {
            let more = ui.add(icon_button(Icon::More, 16.0, look.text_secondary)).on_hover_text("More");
            Popup::menu(&more).show(|ui| window_menu(ui, &self.menu_info(paused), actions));
        }
        if look.theme_button {
            let palette = ui.add(icon_button(Icon::Palette, 18.0, look.text_secondary)).on_hover_text("Theme");
            Popup::menu(&palette).show(|ui| theme_menu(ui, self.theme, actions));
        }
        if paused {
            pill(ui, look, "Paused");
        }
    }

    fn tabs_row(&mut self, ui: &mut Ui, look: &Look, entries: &[Entry], actions: &mut Vec<PanelAction>) {
        let reserved = if look.layout == Layout::Shelf { SHELF_SEARCH } else { 0.0 };
        let right = ui.max_rect().right() - reserved;
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = match look.tabs {
                TabStyle::Underline => 26.0,
                TabStyle::Boxed => -look.input_border_width,
                TabStyle::Bracket | TabStyle::Pill => 18.0,
            };
            ui.add_space(if look.tabs == TabStyle::Underline { 6.0 } else { 0.0 });
            for tab in TABS {
                let selected = self.tab == tab;
                let name = self.shown_collection().filter(|_| tab == Tab::Collection).map_or(tab.title(), |c| &c.name);
                let room = right - ui.cursor().left();
                let response = tab_button(ui, look, tab, name, selected, room);
                if response.hovered() {
                    ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
                }
                if tab == Tab::Collection {
                    self.collections_tab(&response, entries, actions);
                } else if response.clicked() && !selected {
                    self.tab = tab;
                    self.selected = 0;
                    self.scroll_to_selected = true;
                }
            }
        });
    }

    /// A click shows the collection shown last and opens the menu.
    fn collections_tab(&mut self, response: &Response, entries: &[Entry], actions: &mut Vec<PanelAction>) {
        if response.clicked()
            && self.tab != Tab::Collection
            && let Some(id) = self.collection
        {
            self.show_collection(id);
        }
        let shown = self.collections.iter().find(|c| Some(c.id) == self.collection);
        let collected = if Popup::menu(response).is_open() { Self::collected(shown, entries) } else { Vec::new() };
        let shown = shown.map(|collection| (collection, collected.as_slice()));
        let naming = &mut self.naming;
        let menu = Popup::menu(response).show(|ui| collections::tab_menu(ui, &self.collections, shown, naming, actions));
        if let Some(id) = menu.and_then(|menu| menu.inner) {
            self.show_collection(id);
        }
        response.clone().on_hover_text("Collections");
    }

    fn status_bar(&mut self, ui: &mut Ui, look: &Look) {
        let Some(status) = self.status.clone() else { return };
        let (fill, color) = if self.good_news { (look.input, look.text) } else { (look.danger_fill, look.danger) };
        let frame = Frame::new()
            .fill(fill)
            .corner_radius(CornerRadius::same(look.row_radius.min(8)))
            .inner_margin(Margin::symmetric(12, 8));
        frame.show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.with_layout(EguiLayout::right_to_left(Align::Min), |ui| {
                let close = Button::new(RichText::new("✕").color(color)).frame_when_inactive(false);
                if ui.add(close).on_hover_text("Dismiss").clicked() {
                    self.status = None;
                }
                ui.add(egui::Label::new(RichText::new(status).color(color).font(look.font(12.5))).wrap());
            });
        });
        ui.add_space(6.0);
    }

    /// While a paste stack is active: how many entries are left, the next
    /// one, its shortcut (which also works as a button) and Cancel.
    fn stack_bar(&self, ui: &mut Ui, look: &Look, entries: &[Entry], actions: &mut Vec<PanelAction>) {
        let Some(next) = self.stack.next() else { return };
        let title = entries.iter().find(|e| e.id == next).map_or_else(String::new, |entry| {
            widgets::title(entry, 120, entry.label.is_some() && !self.revealed.contains(&entry.id))
        });
        let frame = Frame::new()
            .fill(look.input)
            .stroke(Stroke::new(1.0, look.accent))
            .corner_radius(CornerRadius::same(look.search_radius.min(8)))
            .inner_margin(Margin { left: 12, right: 4, top: 2, bottom: 2 });
        frame.show(ui, |ui| {
            let size = Vec2::new(ui.available_width(), 28.0);
            ui.allocate_ui_with_layout(size, EguiLayout::right_to_left(Align::Center), |ui| {
                ui.spacing_mut().item_spacing.x = 6.0;
                let cancel = Button::new(RichText::new("×").color(look.text).font(look.font(18.0))).frame_when_inactive(false);
                if ui.add(cancel).on_hover_text("Cancel the stack (Ctrl+Shift+Enter)").clicked() {
                    actions.push(PanelAction::CancelStack);
                }
                let shortcut = RichText::new(self.stack_shortcut.as_deref().unwrap_or("Paste next"));
                let paste = Button::new(shortcut.color(look.on_accent).font(look.font(12.5))).fill(look.accent);
                if ui.add(paste).on_hover_text("Paste the next entry; the shortcut works in any app").clicked() {
                    actions.push(PanelAction::PasteNext);
                }
                ui.with_layout(EguiLayout::left_to_right(Align::Center), |ui| {
                    let left = RichText::new(format!("{} left", self.stack.len()));
                    ui.label(left.color(look.text).font(look.bold(13.0)));
                    let next = RichText::new(format!("Next: {title}")).color(look.text).font(look.font(13.0));
                    ui.add(egui::Label::new(next).truncate().selectable(false));
                });
            });
        });
        ui.add_space(6.0);
    }

    /// While a shortcut is being changed: what to press, why the last keys were
    /// refused, and how to go back.
    fn shortcut_bar(&self, ui: &mut Ui, look: &Look, actions: &mut Vec<PanelAction>) {
        let Some((action, problem)) = &self.recording else { return };
        let action = *action;
        let frame = Frame::new()
            .fill(look.input)
            .stroke(Stroke::new(1.0, look.accent))
            .corner_radius(CornerRadius::same(look.search_radius.min(8)))
            .inner_margin(Margin::symmetric(12, 7));
        frame.show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.spacing_mut().item_spacing.y = 5.0;
            let line = |ui: &mut Ui, text: String, font, color| {
                ui.add(egui::Label::new(RichText::new(text).font(font).color(color)).wrap());
            };
            line(ui, format!("{}: press the new shortcut", action.title()), look.bold(13.0), look.text);
            match problem {
                Some(problem) => line(ui, problem.clone(), look.font(12.5), look.danger),
                None => {
                    let now = &self.shortcuts[action as usize].shown;
                    line(ui, format!("Now {now}. Esc cancels."), look.font(12.5), look.text_secondary);
                }
            }
            let reset = RichText::new(format!("Reset to {}", action.default_shortcut())).font(look.font(12.5));
            if ui.add(Button::new(reset.color(look.on_accent)).fill(look.accent)).clicked() {
                actions.push(PanelAction::ResetShortcut(action));
            }
        });
        ui.add_space(6.0);
    }

    fn name_bar(&mut self, ui: &mut Ui, look: &Look) {
        let Some((naming, name)) = &mut self.naming else { return };
        let icon = if matches!(naming, Naming::Label(_)) { Icon::Tag } else { Icon::Folder };
        let frame = Frame::new()
            .fill(look.input)
            .stroke(Stroke::new(1.0, look.accent))
            .corner_radius(CornerRadius::same(look.search_radius.min(8)))
            .inner_margin(Margin::symmetric(12, 7));
        frame.show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.label(icon.text(14.0).color(look.accent));
                let edit = egui::TextEdit::singleline(name)
                    .char_limit(MAX_LABEL_CHARS)
                    .hint_text(RichText::new(naming.hint()).color(look.text_secondary))
                    .frame(Frame::NONE)
                    .text_color(look.text)
                    .desired_width(f32::INFINITY);
                ui.add(edit).request_focus();
            });
        });
        ui.add_space(6.0);
    }
}

/// The shortcut of a pressed key, if a shortcut can use that key. Letters are
/// told by what is on the key. Digits also by its place, as Shift, and some
/// layouts, turn them into punctuation.
fn pressed_shortcut(key: Key, physical_key: Option<Key>, modifiers: Modifiers) -> Option<Shortcut> {
    let digit = physical_key.filter(|key| matches!(key.name().as_bytes(), [b'0'..=b'9']));
    let shortcut = Shortcut::key(key.name()).or_else(|| Shortcut::key(digit?.name()))?;
    Some(shortcut.with(modifiers.ctrl, modifiers.alt, modifiers.shift))
}

/// The shortcut behind a cut, copy or paste event. Not only Ctrl+X, Ctrl+C and
/// Ctrl+V arrive as these, but also Delete with Shift and Insert with Ctrl or
/// Shift, whatever else is held. `None` for a plain cut, copy or paste, which
/// includes Ctrl+Insert, as it looks the same as Ctrl+C.
fn clipboard_shortcut(event: &Event, held: Modifiers) -> Option<Shortcut> {
    let key = match event {
        Event::Cut if held.shift => "Delete",
        Event::Copy if held.ctrl && (held.alt || held.shift) => "Insert",
        Event::Paste(_) | Event::PasteImage(_) if held.shift => "Insert",
        _ => return None,
    };
    Some(Shortcut::key(key)?.with(held.ctrl, held.alt, held.shift))
}

fn search_font(look: &Look) -> egui::FontId {
    if look.heavy_titles { look.bold(look.search_size) } else { look.font(look.search_size) }
}

/// One tab in the theme's tab style. A name that needs more than `room` is cut,
/// or left out beside an icon.
fn tab_button(ui: &mut Ui, look: &Look, tab: Tab, name: &str, selected: bool, room: f32) -> Response {
    let icon = match tab {
        Tab::Pinned if look.pinned_tab_icon => Some(Icon::Pin),
        Tab::Collection => Some(Icon::Folder),
        _ => None,
    };
    let title = if look.tabs == TabStyle::Bracket && selected { format!("[{name}]") } else { name.to_owned() };
    let (font, padding) = match look.tabs {
        TabStyle::Underline if selected => (look.bold(16.0), Vec2::new(2.0, 6.0)),
        TabStyle::Underline => (look.font(16.0), Vec2::new(2.0, 6.0)),
        TabStyle::Bracket => (look.font(17.0), Vec2::new(4.0, 3.0)),
        TabStyle::Boxed => (look.bold(18.0), Vec2::new(30.0, 8.0)),
        TabStyle::Pill => (look.bold(16.0), Vec2::new(22.0, 9.0)),
    };
    let filled = selected && look.tabs != TabStyle::Underline;
    let color = match (filled, selected) {
        (true, _) => look.on_accent,
        (false, true) => look.text,
        (false, false) if look.tabs == TabStyle::Underline => look.text_secondary,
        (false, false) => look.text,
    };
    let layout = |title: &str, room: f32| {
        let mut job = icon_text(icon, title, font.clone(), color);
        job.wrap = egui::text::TextWrapping::truncate_at_width(room.max(1.0));
        ui.painter().layout_job(job)
    };
    let text_room = (room - padding.x * 2.0).min(TAB_TEXT_WIDTH);
    let least = font.size * 4.5;
    let galley = if icon.is_some() && text_room < least { layout("", f32::INFINITY) } else { layout(&title, text_room) };
    let (rect, response) = ui.allocate_exact_size(galley.size() + padding * 2.0, Sense::click());
    let painter = ui.painter();
    match look.tabs {
        TabStyle::Underline if selected => {
            let bar = Rect::from_min_size(egui::pos2(rect.left() - 4.0, rect.bottom() + 2.0), Vec2::new(rect.width() + 8.0, 3.0));
            painter.rect_filled(bar, CornerRadius::same(2), look.accent);
        }
        TabStyle::Bracket if selected => {
            painter.rect_filled(rect, CornerRadius::ZERO, look.accent);
        }
        TabStyle::Boxed => {
            let fill = if selected { look.accent } else { look.input };
            painter.rect(rect, CornerRadius::ZERO, fill, Stroke::new(look.input_border_width, look.input_border), StrokeKind::Inside);
        }
        TabStyle::Pill if selected => {
            let shadow = Shadow { offset: [0, 3], blur: 10, spread: 0, color: look.accent.gamma_multiply(0.35) };
            painter.add(shadow.as_shape(rect, CornerRadius::same(255)));
            painter.rect_filled(rect, CornerRadius::same(255), look.accent);
        }
        _ => {}
    }
    painter.galley(rect.min + padding, galley, color);
    response
}

/// A line of text with an optional icon in front.
pub(crate) fn icon_text(icon: Option<Icon>, text: &str, font: egui::FontId, color: Color32) -> LayoutJob {
    let mut job = LayoutJob::default();
    if let Some(icon) = icon {
        let size = font.size;
        job.append(&icon.as_str(), 0.0, egui::TextFormat::simple(icon.font(size * 0.9), color));
        job.append(text, size * 0.45, egui::TextFormat::simple(font, color));
    } else {
        job.append(text, 0.0, egui::TextFormat::simple(font, color));
    }
    job
}

fn rule(ui: &mut Ui, look: &Look) {
    let width = if look.mono_ui { 1.5 } else { 1.0 };
    let (rect, _) = ui.allocate_exact_size(Vec2::new(ui.available_width(), width), Sense::hover());
    ui.painter().hline(rect.x_range(), rect.center().y, Stroke::new(width, look.divider));
}

/// The window's background, border and, per theme, gradient, double frame
/// or hard shadow.
fn paint_window(ui: &Ui, look: &Look, window: Rect) {
    let painter = ui.painter();
    let radius = CornerRadius::same(look.radius);
    if look.hard_shadow {
        painter.rect_filled(window.translate(Vec2::splat(HARD_SHADOW)), radius, look.window_border);
    }
    match look.window_bottom {
        Some(bottom) => paint_gradient(ui, window, look.radius, look.window, bottom),
        None => {
            painter.rect_filled(window, radius, look.window);
        }
    }
    painter.rect_stroke(window, radius, Stroke::new(look.border_width, look.window_border), StrokeKind::Inside);
    if look.double_border {
        painter.rect_stroke(window.shrink(7.0), radius, Stroke::new(look.border_width, look.window_border), StrokeKind::Inside);
    }
}

/// A top-to-bottom gradient inside the window's rounded corners: the
/// rounded top and bottom bands as clipped rounded rectangles, the middle as
/// a mesh.
fn paint_gradient(ui: &Ui, window: Rect, radius: u8, top: Color32, bottom: Color32) {
    let r = f32::from(radius);
    let middle = Rect::from_min_max(egui::pos2(window.left(), window.top() + r), egui::pos2(window.right(), window.bottom() - r));
    let top_band = Rect::from_min_max(window.min, egui::pos2(window.right(), middle.top()));
    ui.painter().with_clip_rect(top_band).rect_filled(window, CornerRadius::same(radius), top);
    let mut mesh = egui::Mesh::default();
    for (pos, color) in [
        (middle.left_top(), top),
        (middle.right_top(), top),
        (middle.right_bottom(), bottom),
        (middle.left_bottom(), bottom),
    ] {
        mesh.colored_vertex(pos, color);
    }
    mesh.add_triangle(0, 1, 2);
    mesh.add_triangle(0, 2, 3);
    ui.painter().add(mesh);
    let bottom_band = Rect::from_min_max(egui::pos2(window.left(), middle.bottom()), window.max);
    ui.painter().with_clip_rect(bottom_band).rect_filled(window, CornerRadius::same(radius), bottom);
}

fn theme_menu(ui: &mut Ui, current: ThemeId, actions: &mut Vec<PanelAction>) {
    ui.set_min_width(170.0);
    for id in ThemeId::ALL {
        if ui.add(Button::selectable(id == current, id.name())).clicked() && id != current {
            actions.push(PanelAction::SetTheme(id));
        }
    }
}

/// The app's name and version; every crate shares the workspace's version.
const VERSION: &str = concat!("ClipCraft ", env!("CARGO_PKG_VERSION"));

/// What the window's menu shows.
struct MenuInfo<'p> {
    theme: ThemeId,
    settings: Settings,
    startup: &'p StartupState,
    shortcuts: &'p [ShortcutInfo; 3],
    paused: bool,
}

fn window_menu(ui: &mut Ui, info: &MenuInfo<'_>, actions: &mut Vec<PanelAction>) {
    ui.set_min_width(190.0);
    // Tight rows, so the menu fits the lowest window (Shelf).
    ui.spacing_mut().item_spacing.y = 2.0;
    let pause = if info.paused { "Resume capture" } else { "Pause capture" };
    if ui.button(pause).clicked() {
        actions.push(PanelAction::SetPaused(!info.paused));
    }
    if ui.button("Clear unpinned items").on_hover_text("Keeps entries in a collection.").clicked() {
        actions.push(PanelAction::ClearUnpinned);
    }
    ui.menu_button("Theme", |ui| theme_menu(ui, info.theme, actions));
    ui.menu_button("Settings", |ui| {
        // The lowest windows cannot show every setting at once.
        let height = ui.ctx().content_rect().height() - 30.0;
        egui::ScrollArea::vertical().max_height(height).show(ui, |ui| settings_menu(ui, info, actions));
    });
    if ui.button("Back up to a file…").on_hover_text("Saves the history and the settings. The file is not encrypted.").clicked() {
        actions.push(PanelAction::BackUp);
    }
    if ui.button("Restore a backup…").on_hover_text("Shows what will change before anything does.").clicked() {
        actions.push(PanelAction::ChooseBackup);
    }
    ui.separator();
    if ui.add(Button::new("Hide").shortcut_text("Esc")).clicked() {
        actions.push(PanelAction::Hide);
    }
    if ui.button("Quit ClipCraft").clicked() {
        actions.push(PanelAction::Quit);
    }
    ui.separator();
    ui.weak(VERSION);
}

/// The settings the Win+V Panel Tweaks mod offers, as far as they apply to
/// ClipCraft's own window, and those of ClipCraft itself. Every change is
/// saved at once.
fn settings_menu(ui: &mut Ui, info: &MenuInfo<'_>, actions: &mut Vec<PanelAction>) {
    ui.set_min_width(300.0);
    let settings = info.settings;
    let mut next = settings;
    ui.checkbox(&mut next.win_v, "Open ClipCraft with Win+V")
        .on_hover_text(
            "Win+V opens ClipCraft instead of Windows' clipboard panel while ClipCraft runs. \
             Nothing in Windows is changed: Windows' panel comes back when this is off or ClipCraft quits.",
        );
    startup_setting(ui, info.startup, actions);
    ui.checkbox(&mut next.quick_paste, "Quick-paste with Alt+1 to Alt+9");
    ui.checkbox(&mut next.include_browser_private, "Keep Chrome and Edge copies marked not for history")
        .on_hover_text(
            "Copies from Incognito and InPrivate windows carry this mark. Copies that password managers \
             exclude are never kept.",
        );
    ui.checkbox(&mut next.read_images, "Find images by the text in them").on_hover_text(
        "Reads the text in images you copy, on this computer only, one at a time in the background. \
         Copies marked as private are not read.",
    );
    ui.separator();
    ui.weak("Shortcuts in any app");
    for (action, shortcut) in ShortcutAction::ALL.into_iter().zip(info.shortcuts) {
        shortcut_setting(ui, action, shortcut, actions);
    }
    ui.separator();
    count_setting(ui, "Text lines, at least", &mut next.min_text_lines, 1);
    count_setting(ui, "Text lines, at most", &mut next.max_text_lines, 1);
    count_setting(ui, "Visible items, at least", &mut next.min_visible_items, 1);
    count_setting(ui, "Visible items, at most (0 = any height)", &mut next.max_visible_items, 0)
        .on_hover_text("Fits the window's height to this many entries in list themes, then scrolls.");
    ui.horizontal(|ui| {
        ui.label("Content size");
        ui.add(egui::DragValue::new(&mut next.content_scale).range(50..=200).suffix(" %").speed(1.0));
    })
    .response
    .on_hover_text("Also Ctrl+Plus, Ctrl+Minus and Ctrl+0.");
    let next = next.clamped();
    if next != settings {
        actions.push(PanelAction::SetSettings(next));
    }
}

/// Shows what Windows will do at sign-in, which the user can also change
/// outside ClipCraft.
fn startup_setting(ui: &mut Ui, startup: &StartupState, actions: &mut Vec<PanelAction>) {
    let can_change = matches!(startup, StartupState::Off | StartupState::On | StartupState::OtherPath(_));
    let mut on = *startup == StartupState::On;
    let checkbox = ui.add_enabled(can_change, egui::Checkbox::new(&mut on, "Start with Windows"));
    if checkbox.on_hover_text("Starts ClipCraft hidden in the tray when you sign in.").changed() {
        actions.push(PanelAction::SetStartup(on));
    }
    let note = match startup {
        StartupState::Off | StartupState::On => return,
        StartupState::Unavailable => "Windows' list of startup apps cannot be read.".to_owned(),
        StartupState::TurnedOffInWindows => {
            "Turned off in Windows. Turn it on in Task Manager › Startup apps.".to_owned()
        }
        StartupState::OtherPath(path) => format!("Set for another path: {path}. Tick to start this copy instead."),
        StartupState::Missing(path) => {
            format!("Windows will not find {path}: it was moved or deleted. Open ClipCraft from its new place first.")
        }
    };
    ui.indent("startup-note", |ui| {
        ui.add(egui::Label::new(RichText::new(note).weak()).wrap());
        if *startup != StartupState::Unavailable && ui.button("Remove from startup apps").clicked() {
            actions.push(PanelAction::SetStartup(false));
        }
    });
}

fn shortcut_setting(ui: &mut Ui, action: ShortcutAction, info: &ShortcutInfo, actions: &mut Vec<PanelAction>) {
    let button = Button::new(action.title()).shortcut_text(info.shown.as_str());
    if ui.add_enabled(info.variable.is_none(), button).on_hover_text("Click, then press the new shortcut.").clicked() {
        actions.push(PanelAction::RecordShortcut(action));
    }
    let overridden = info.variable.map(|name| format!("Set by the variable {name}, which overrides this setting."));
    let unavailable = (!info.works).then(|| "Not working: another app has it, or it is not a shortcut.".to_owned());
    for note in overridden.into_iter().chain(unavailable) {
        ui.indent((action.title(), &note), |ui| ui.add(egui::Label::new(RichText::new(&note).weak()).wrap()));
    }
}

fn count_setting(ui: &mut Ui, label: &str, value: &mut u8, min: u8) -> Response {
    ui.horizontal(|ui| {
        ui.label(label);
        ui.with_layout(EguiLayout::right_to_left(Align::Center), |ui| {
            ui.add(egui::DragValue::new(value).range(min..=100).speed(0.1));
        });
    })
    .response
}

/// The window height that shows `fitted` points of list where the list now
/// has `viewport`, within `(min, max)`.
fn fit_window_height(window: f32, viewport: f32, fitted: f32, (min, max): (f32, Option<f32>)) -> f32 {
    let wanted = (window - viewport + fitted).max(min);
    max.map_or(wanted, |max| wanted.min(max.max(min)))
}

/// What an entry's menu can change besides reporting actions.
pub(crate) struct EntryMenu<'m> {
    pub actions: &'m mut Vec<PanelAction>,
    pub naming: &'m mut NamingState,
    pub revealed: &'m mut HashSet<i64>,
    pub stack: &'m PasteStack,
    pub collections: &'m [Collection],
}

/// The actions for the entry's text, worked out once rather than in each frame
/// that shows the menu.
fn fitting_actions(ui: &Ui, entry: &Entry) -> Vec<TextAction> {
    // An id can come back after its entry is deleted, but not with these.
    let wanted = (entry.id, entry.created_at, entry.text.len());
    let place = egui::Id::unique("fitting-actions");
    let known = ui.data(|data| data.get_temp::<((i64, i64, usize), Vec<TextAction>)>(place));
    if let Some((_, actions)) = known.filter(|(of, _)| *of == wanted) {
        return actions;
    }
    let actions: Vec<TextAction> = entry.actions().collect();
    ui.data_mut(|data| data.insert_temp(place, (wanted, actions.clone())));
    actions
}

pub(crate) fn entry_menu(ui: &mut Ui, entry: &Entry, menu: &mut EntryMenu<'_>) {
    ui.set_min_width(170.0);
    // No gaps, so the longest menu still fits the lowest window (Shelf).
    ui.spacing_mut().item_spacing.y = 0.0;
    if ui.add(Button::new("Paste").shortcut_text("Enter")).clicked() {
        menu.actions.push(PanelAction::Paste(entry.id));
    }
    if entry.rich && ui.add(Button::new("Paste as text").shortcut_text("Shift+Enter")).clicked() {
        menu.actions.push(PanelAction::PasteAsText(entry.id));
    }
    if entry.color().is_some() {
        for format in ColorFormat::ALL {
            if ui.button(format!("Paste as {}", format.name())).clicked() {
                menu.actions.push(PanelAction::PasteAsColor(entry.id, format));
            }
        }
    }
    for action in fitting_actions(ui, entry) {
        if ui.button(action.title()).clicked() {
            menu.actions.push(PanelAction::PasteChanged(entry.id, action));
        }
    }
    if entry.image.is_some() && ui.button("Save as PNG…").clicked() {
        menu.actions.push(PanelAction::SaveImage(entry.id));
    }
    let queue = if menu.stack.position(entry.id).is_some() { "Remove from stack" } else { "Add to stack" };
    if ui.add(Button::new(queue).shortcut_text(STACK_KEY)).clicked() {
        menu.actions.push(PanelAction::ToggleQueued(entry.id));
    }
    let pin = if entry.pinned { "Unpin" } else { "Pin" };
    if ui.add(Button::new(pin).shortcut_text("Ctrl+P")).clicked() {
        menu.actions.push(PanelAction::TogglePin(entry.id));
    }
    ui.menu_button("Collections", |ui| collections::entry_menu(ui, entry.id, menu.collections, menu.naming, menu.actions));
    if ui.add(Button::new("Edit label").shortcut_text("F2")).clicked() {
        *menu.naming = Some((Naming::Label(entry.id), entry.label.clone().unwrap_or_default()));
    }
    if entry.label.is_some() {
        let shown = menu.revealed.contains(&entry.id);
        if ui.button(if shown { "Show label" } else { "Show original" }).clicked() && !menu.revealed.remove(&entry.id) {
            menu.revealed.insert(entry.id);
        }
    }
    ui.separator();
    if ui.add(Button::new("Delete").shortcut_text("Ctrl+Del")).clicked() {
        menu.actions.push(PanelAction::Delete(entry.id));
    }
}

/// Key hints along the bottom: keycaps in the Command theme, plain text in
/// the Terminal theme.
fn footer(ui: &mut Ui, look: &Look, rect: Rect) {
    let inner = rect.shrink2(Vec2::new(look.padding + 4.0, 0.0));
    let rule_width = if look.mono_ui { 1.5 } else { 1.0 };
    let rule_inset = if look.double_border { look.padding } else { 0.0 };
    ui.painter().hline(
        (rect.left() + rule_inset)..=(rect.right() - rule_inset),
        rect.top(),
        Stroke::new(rule_width, look.divider),
    );
    let mut footer = ui.new_child(UiBuilder::new().max_rect(inner).layout(EguiLayout::left_to_right(Align::Center)));
    footer.spacing_mut().item_spacing.x = 8.0;
    let hint = |ui: &mut Ui, text: &str| {
        ui.label(RichText::new(text).color(look.text_secondary).font(look.font(14.0)));
    };
    if look.mono_ui {
        for (key, what) in [("Enter", "Paste"), ("Esc", "Close")] {
            footer.label(RichText::new(format!("{key} {what}")).color(look.text).font(look.font(15.0)));
            footer.add_space(28.0);
        }
        return;
    }
    key_hint(&mut footer, look, "↑", false);
    key_hint(&mut footer, look, "↓", false);
    hint(&mut footer, "Navigate");
    footer.with_layout(EguiLayout::right_to_left(Align::Center), |ui| {
        ui.spacing_mut().item_spacing.x = 8.0;
        hint(ui, "Close");
        key_hint(ui, look, "Esc", false);
        ui.add_space(18.0);
        hint(ui, "Paste");
        key_hint(ui, look, "Enter", false);
    });
}

fn empty_state(ui: &mut Ui, look: &Look, tab: Tab, query: &str, shortcut: Option<&str>) {
    ui.add_space(40.0);
    ui.vertical_centered(|ui| {
        ui.label(Icon::Clipboard.text(34.0).color(look.text_secondary));
        ui.add_space(4.0);
        let heading = |text: &str| RichText::new(text).font(look.bold(17.0)).color(look.text);
        let line = |text: String| RichText::new(text).font(look.font(14.0)).color(look.text_secondary);
        if query.trim().is_empty() && tab == Tab::Collection {
            ui.label(heading("Nothing in this collection yet"));
            ui.label(line("Open an entry's menu and choose Collections.".into()));
        } else if query.trim().is_empty() {
            ui.label(heading("Nothing here yet"));
            ui.label(line("Copy text, a colour or an image and it shows up here.".into()));
            if let Some(shortcut) = shortcut {
                ui.label(line(format!("Press {shortcut} anywhere to open ClipCraft.")));
            }
        } else {
            ui.label(heading("No matches"));
            ui.label(line(format!("Nothing in this tab contains “{}”.", query.trim())));
        }
    });
}

/// A small corner handle that resizes the borderless window.
fn resize_grip(ui: &mut Ui, window: Rect, look: &Look) {
    let rect = Rect::from_min_max(window.right_bottom() - Vec2::splat(16.0), window.right_bottom());
    let response = ui.interact(rect, ui.scope_id().with("resize-grip"), Sense::drag());
    if response.hovered() || response.dragged() {
        ui.ctx().set_cursor_icon(CursorIcon::ResizeSouthEast);
    }
    if response.drag_started() {
        ui.ctx().send_viewport_cmd(ViewportCommand::BeginResize(ResizeDirection::SouthEast));
    }
    if response.hovered() {
        for (dx, dy) in [(6.0, 10.0), (10.0, 10.0), (10.0, 6.0)] {
            ui.painter().circle_filled(window.right_bottom() - Vec2::new(dx, dy), 1.0, look.text_secondary);
        }
    }
}

#[cfg(test)]
mod tests {
    use clipcraft_core::{
        Captured, Collection, ColorFormat, Entry, PaletteFormat, PasteStack, RestoreSummary, Shortcut, ShortcutAction,
        StartupState, Tab,
    };
    use egui::{Context, Event, Key, Modifiers, PointerButton, Pos2, RawInput, Rect, Shape};

    use super::{HistoryPanel, Icon, PanelAction, RestorePreview, ShortcutInfo, ThemeId, fit_window_height, install_theme, window_menu};

    fn entry(text: &str) -> Entry {
        Entry {
            id: 7,
            kind: Captured::Text(text.to_owned()).kind(),
            text: text.to_owned(),
            label: None,
            pinned: false,
            created_at: 0,
            used_at: 0,
            image: None,
            rich: false,
            image_text: String::new(),
        }
    }

    /// A panel drawn without a window, at its theme's smallest size.
    struct Headless {
        ctx: Context,
        panel: HistoryPanel,
        entries: Vec<Entry>,
        screen: Rect,
        time: f64,
        modifiers: Modifiers,
    }

    impl Headless {
        fn new(theme: ThemeId, entry: Entry) -> Headless {
            let ctx = Context::default();
            install_theme(&ctx);
            let mut panel = HistoryPanel::default();
            panel.set_theme(&ctx, theme);
            let screen = Rect::from_min_size(Pos2::ZERO, theme.window_size().1);
            let mut headless = Headless { ctx, panel, entries: vec![entry], screen, time: 0.0, modifiers: Modifiers::NONE };
            // Popups and scroll areas need a few frames to settle.
            headless.frames(vec![]);
            headless
        }

        fn frame(&mut self, events: Vec<Event>) -> (Vec<PanelAction>, Vec<(String, Rect)>) {
            self.time += 0.2;
            let input =
                RawInput { screen_rect: Some(self.screen), time: Some(self.time), events, ..RawInput::default() };
            let mut actions = Vec::new();
            let mut output = self.ctx.run_ui(input, |ui| {
                actions.extend(self.panel.show(ui, &self.entries, false, &mut |_, _| None));
            });
            output.textures_delta.clear();
            let texts = output.shapes.iter().filter_map(|s| match &s.shape {
                Shape::Text(t) if !t.galley.text().is_empty() => Some((t.galley.text().to_owned(), t.visual_bounding_rect())),
                _ => None,
            });
            (actions, texts.collect())
        }

        /// Sends `events`, then draws until nothing moves; returns every
        /// action and the texts on screen at the end.
        fn frames(&mut self, events: Vec<Event>) -> (Vec<PanelAction>, Vec<(String, Rect)>) {
            let (mut actions, _) = self.frame(events);
            for _ in 0..3 {
                actions.extend(self.frame(vec![]).0);
            }
            let (last, texts) = self.frame(vec![]);
            actions.extend(last);
            (actions, texts)
        }

        fn click(&mut self, pos: Pos2, button: PointerButton) -> (Vec<PanelAction>, Vec<(String, Rect)>) {
            let modifiers = self.modifiers;
            let press = |pressed| Event::PointerButton { pos, button, pressed, modifiers };
            self.frame(vec![Event::PointerMoved(pos)]);
            let (mut actions, _) = self.frame(vec![press(true)]);
            let (after, texts) = self.frames(vec![press(false)]);
            actions.extend(after);
            (actions, texts)
        }

        /// Right-clicks the entry; returns the texts on screen, those of the
        /// menu first.
        fn open_menu(&mut self, title: &str) -> Vec<(String, Rect)> {
            let (_, texts) = self.frames(vec![]);
            let (_, mut texts) = self.click(find(&texts, title).center(), PointerButton::Secondary);
            texts.reverse();
            texts
        }
    }

    /// Opens the window's menu from its edge, then Settings; returns the texts
    /// on screen, those of the menus first.
    fn open_settings(headless: &mut Headless) -> Vec<(String, Rect)> {
        let (_, mut texts) = headless.click(Pos2::new(3.0, 60.0), PointerButton::Secondary);
        texts.reverse();
        let settings = texts.iter().find(|(text, _)| text.starts_with("Settings")).expect("a Settings item").1;
        let (_, mut texts) = headless.click(settings.center(), PointerButton::Primary);
        texts.reverse();
        texts
    }

    fn wheel(distance: f32) -> Event {
        Event::MouseWheel {
            unit: egui::MouseWheelUnit::Point,
            delta: egui::vec2(0.0, distance),
            phase: egui::TouchPhase::Move,
            source: egui::MouseWheelSource::Wheel,
            modifiers: Modifiers::NONE,
        }
    }

    /// Turns the mouse wheel over the open Settings; returns the texts on
    /// screen, those of the menus first.
    fn scroll_settings(headless: &mut Headless, distance: f32) -> Vec<(String, Rect)> {
        let (_, texts) = headless.frames(vec![]);
        headless.frame(vec![Event::PointerMoved(find(&texts, "Start with Windows").center())]);
        headless.frames(vec![wheel(distance)]);
        let (_, mut texts) = headless.frames(vec![]);
        texts.reverse();
        texts
    }

    #[test]
    fn settings_show_and_change_whether_windows_starts_clipcraft() {
        let old = r"C:\Users\someone\Downloads\clipcraft-v0.3.0-windows-x64\clipcraft.exe";
        for theme in ThemeId::ALL {
            for (state, item, wanted) in [
                (StartupState::Off, "Start with Windows", Some(true)),
                (StartupState::On, "Start with Windows", Some(false)),
                (StartupState::OtherPath(old.into()), "Start with Windows", Some(true)),
                (StartupState::OtherPath(old.into()), "Remove from startup apps", Some(false)),
                (StartupState::Missing(old.into()), "Start with Windows", None),
                (StartupState::Missing(old.into()), "Remove from startup apps", Some(false)),
                (StartupState::TurnedOffInWindows, "Start with Windows", None),
                (StartupState::TurnedOffInWindows, "Remove from startup apps", Some(false)),
                (StartupState::Unavailable, "Start with Windows", None),
            ] {
                let mut headless = Headless::new(theme, entry("hello"));
                headless.panel.set_startup(state.clone());
                let texts = open_settings(&mut headless);
                let rect = find(&texts, item);
                assert!(headless.screen.contains_rect(rect), "{theme:?} {state:?}: {item} is cut off");
                let (actions, _) = headless.click(rect.center(), PointerButton::Primary);
                let wanted: Vec<_> = wanted.into_iter().map(PanelAction::SetStartup).collect();
                assert_eq!(actions, wanted, "{theme:?} {state:?}: {item}");
            }
        }
    }

    /// A shortcut as Settings shows it.
    fn info(shown: &str, variable: Option<&'static str>) -> ShortcutInfo {
        ShortcutInfo { shown: shown.into(), variable, works: true }
    }

    #[test]
    fn settings_offer_each_shortcut_unless_a_variable_sets_it() {
        for theme in ThemeId::ALL {
            for (title, wanted) in [
                ("Open the window", None),
                ("Open the Pinned tab", Some(ShortcutAction::OpenPinned)),
                ("Paste the next stack entry", Some(ShortcutAction::PasteNext)),
            ] {
                let mut headless = Headless::new(theme, entry("hello"));
                headless.panel.set_shortcuts([
                    info("Ctrl+Shift+J", Some("CLIPCRAFT_HOTKEY")),
                    info("Ctrl+Alt+Shift+V", None),
                    info("Ctrl+Alt+N", None),
                ]);
                open_settings(&mut headless);
                let texts = scroll_settings(&mut headless, -110.0);
                find(&texts, "Ctrl+Shift+J");
                find(&texts, "Set by the variable CLIPCRAFT_HOTKEY, which overrides this setting.");
                let row = find(&texts, title);
                assert!(headless.screen.contains_rect(row), "{theme:?}: {title} is cut off");
                let (actions, _) = headless.click(row.center(), PointerButton::Primary);
                let wanted: Vec<_> = wanted.into_iter().map(PanelAction::RecordShortcut).collect();
                assert_eq!(actions, wanted, "{theme:?}: {title}");
            }
        }
    }

    #[test]
    fn keys_pressed_as_a_new_shortcut_do_nothing_else() {
        let ctrl_shift = Modifiers::COMMAND | Modifiers::CTRL | Modifiers::SHIFT;
        let action = ShortcutAction::OpenWindow;
        let set = |text: &str| vec![PanelAction::SetShortcut(action, Shortcut::parse(text).unwrap())];
        for theme in ThemeId::ALL {
            let mut headless = Headless::new(theme, entry("hello"));
            headless.panel.set_shortcuts([info("Ctrl+Alt+V", None), info("", None), info("", None)]);
            headless.panel.record_shortcut(action);
            let (_, texts) = headless.frames(vec![]);
            for text in ["Open the window: press the new shortcut", "Now Ctrl+Alt+V. Esc cancels.", "Reset to Ctrl+Alt+V"] {
                assert!(headless.screen.contains_rect(find(&texts, text)), "{theme:?}: {text} is cut off");
            }
            assert_eq!(headless.frames(vec![key(Key::J, ctrl_shift), Event::Text("j".into())]).0, set("ctrl+shift+KeyJ"));
            let shifted_digit = Event::Key {
                key: Key::Exclamationmark,
                physical_key: Some(Key::Num1),
                pressed: true,
                repeat: false,
                modifiers: ctrl_shift,
            };
            assert_eq!(headless.frames(vec![shifted_digit]).0, set("ctrl+shift+Digit1"));

            for (event, reason) in [(key(Key::Enter, Modifiers::ALT), "Use a letter"), (Event::Paste("x".into()), "Cut, copy and paste")] {
                let (actions, texts) = headless.frames(vec![event]);
                assert_eq!(actions, [], "{theme:?}");
                let shown = texts.iter().find(|(text, _)| text.starts_with(reason)).expect("the reason");
                assert!(headless.screen.contains_rect(shown.1), "{theme:?}: the reason is cut off");
            }
            let reset = find(&headless.frames(vec![]).1, "Reset to Ctrl+Alt+V").center();
            assert_eq!(headless.click(reset, PointerButton::Primary).0, [PanelAction::ResetShortcut(action)]);

            assert_eq!(headless.frames(vec![key(Key::Escape, Modifiers::NONE)]).0, [], "Esc only cancels");
            assert_eq!(headless.panel.recording(), None);
            assert_eq!(headless.panel.query, "", "nothing was typed");
            assert_eq!(headless.frames(vec![key(Key::Enter, Modifiers::NONE)]).0, [PanelAction::Paste(7)]);
        }
    }

    #[test]
    fn insert_and_delete_can_be_chosen_although_they_arrive_as_cut_copy_or_paste() {
        let (ctrl, alt, shift) = (Modifiers::COMMAND | Modifiers::CTRL, Modifiers::ALT, Modifiers::SHIFT);
        let paste = Event::Paste("x".into());
        for (event, held, wanted) in [
            (Event::Cut, ctrl | shift, Some("Delete")),
            (Event::Cut, alt | shift, Some("Delete")),
            // The app adds the Windows key, or refuses it.
            (Event::Cut, shift, Some("Delete")),
            (Event::Copy, ctrl | alt, Some("Insert")),
            (Event::Copy, ctrl | shift, Some("Insert")),
            (Event::Copy, ctrl | alt | shift, Some("Insert")),
            (paste.clone(), alt | shift, Some("Insert")),
            (paste.clone(), shift, Some("Insert")),
            (Event::Cut, ctrl, None),
            (Event::Copy, ctrl, None),
            (paste, ctrl, None),
        ] {
            let mut headless = Headless::new(ThemeId::default(), entry("hello"));
            headless.panel.record_shortcut(ShortcutAction::OpenWindow);
            let (actions, texts) = headless.frames(vec![Event::ModifiersChanged(held), event.clone()]);
            let set = |name| {
                let shortcut = Shortcut::key(name).unwrap().with(held.ctrl, held.alt, held.shift);
                PanelAction::SetShortcut(ShortcutAction::OpenWindow, shortcut)
            };
            assert_eq!(actions, wanted.map(set).into_iter().collect::<Vec<_>>(), "{event:?} {held:?}");
            let refused = texts.iter().any(|(text, _)| text.starts_with("Cut, copy and paste"));
            assert_eq!(refused, wanted.is_none(), "{event:?} {held:?}");
        }
    }

    #[test]
    fn every_theme_reaches_the_last_setting() {
        for theme in ThemeId::ALL {
            let mut headless = Headless::new(theme, entry("hello"));
            headless.panel.set_startup(StartupState::OtherPath(r"C:\Old\clipcraft.exe".into()));
            open_settings(&mut headless);
            let texts = scroll_settings(&mut headless, -2000.0);
            let screen = headless.screen;
            assert!(screen.contains_rect(find(&texts, "Content size")), "{theme:?}: the last setting is cut off");
        }
    }

    fn find(texts: &[(String, Rect)], wanted: &str) -> Rect {
        let found = texts.iter().find(|(text, _)| text == wanted);
        found.unwrap_or_else(|| panic!("{wanted:?} is not among {texts:?}")).1
    }

    #[test]
    fn long_notes_and_links_stay_clear_of_the_paper_cards_hint() {
        let note = "Ask the printer about thick cream paper, then send the final poster to everyone";
        let link = "https://example.com/a/rather/long/path/that/never/fits/on/one/card";
        let (default_size, min_size) = ThemeId::Paper.window_size();
        for size in [default_size, min_size] {
            for text in [note, link] {
                let mut headless = Headless::new(ThemeId::Paper, entry(text));
                headless.screen = Rect::from_min_size(Pos2::ZERO, size);
                let (_, texts) = headless.frames(vec![]);
                let (shown, hint) = (find(&texts, text), find(&texts, "Alt 1"));
                assert!(shown.height() < 40.0, "{size:?}: more than one line of {text}: {shown:?}");
                assert!(!shown.intersects(hint), "{size:?}: {text} at {shown:?} is under {hint:?}");
            }
        }
    }

    #[test]
    fn every_theme_offers_a_colour_in_each_format() {
        for theme in ThemeId::ALL {
            for format in ColorFormat::ALL {
                // Every optional row of the menu shows, so it is at its tallest.
                let color = Entry { label: Some("Brand".into()), rich: true, ..entry("#FF684280") };
                let mut headless = Headless::new(theme, color);
                let menu = headless.open_menu("Brand");
                let screen = headless.screen;
                for item in ["Paste", "Paste as text", "Paste as HEX", "Paste as RGB", "Paste as HSL", "Add to stack", "Delete"] {
                    assert!(screen.contains_rect(find(&menu, item)), "{theme:?}: {item} is cut off");
                }
                let item = find(&menu, &format!("Paste as {}", format.name()));
                let (actions, _) = headless.click(item.center(), PointerButton::Primary);
                assert_eq!(actions, [PanelAction::PasteAsColor(7, format)], "{theme:?}");
            }
        }
    }

    #[test]
    fn only_colours_offer_colour_formats() {
        let menu = Headless::new(ThemeId::default(), entry("hello")).open_menu("hello");
        find(&menu, "Paste");
        assert!(!menu.iter().any(|(text, _)| text.starts_with("Paste as")));
    }

    #[test]
    fn every_theme_offers_the_actions_that_fit_the_entry() {
        use clipcraft_core::{EntryKind, ImageMeta, TextAction};

        let changed = |action: TextAction| (action.title(), PanelAction::PasteChanged(7, action));
        let image = ImageMeta { width: 8, height: 6, bytes: 9 };
        for (entry, wanted) in [
            (entry("https://a.com/?utm_source=x"), vec![changed(TextAction::CleanLink), changed(TextAction::MarkdownLink)]),
            (entry("https://a.com/"), vec![changed(TextAction::MarkdownLink)]),
            (entry("[1, 2]"), vec![changed(TextAction::FormatJson), changed(TextAction::MinifyJson)]),
            (Entry { kind: EntryKind::Image, image: Some(image), ..entry("") }, vec![("Save as PNG…", PanelAction::SaveImage(7))]),
            (entry("hello"), vec![]),
        ] {
            // Every optional row of the menu shows, so it is at its tallest.
            let entry = Entry { label: Some("Brand".into()), rich: entry.image.is_none(), ..entry };
            for theme in ThemeId::ALL {
                let mut headless = Headless::new(theme, entry.clone());
                // Cards show no title over an image.
                let menu = headless.open_menu("Alt 1");
                assert!(headless.screen.contains_rect(find(&menu, "Delete")), "{theme:?}: Delete is cut off");
                let all = TextAction::ALL.map(TextAction::title).into_iter().chain(["Save as PNG…"]);
                let shown: Vec<_> = all.filter(|title| menu.iter().any(|(text, _)| text == title)).collect();
                assert_eq!(shown, wanted.iter().map(|(title, _)| *title).collect::<Vec<_>>(), "{theme:?}");
                for (title, action) in &wanted {
                    let mut headless = Headless::new(theme, entry.clone());
                    let menu = headless.open_menu("Alt 1");
                    let (actions, _) = headless.click(find(&menu, title).center(), PointerButton::Primary);
                    assert_eq!(actions.as_slice(), std::slice::from_ref(action), "{theme:?}");
                }
            }
        }
    }

    /// Entries 1, 2 and 3; Brand holds 3 and 1, Ads nothing.
    fn with_collections(theme: ThemeId) -> Headless {
        let mut headless = with_stack(theme, &[]);
        headless.entries[2].text = "#FF6842".into();
        headless.entries[2].kind = clipcraft_core::EntryKind::Color;
        let collection = |id, name: &str, entries: &[i64]| Collection { id, name: name.into(), entries: entries.into() };
        headless.panel.set_collections(vec![collection(5, "Ads", &[]), collection(6, "Brand", &[3, 1])]);
        headless.frames(vec![]);
        headless
    }

    /// Opens the menu of the collections tab, found by its folder icon or name.
    fn open_collections(headless: &mut Headless) -> Vec<(String, Rect)> {
        let (_, texts) = headless.frames(vec![]);
        let icon = Icon::Folder.as_str();
        let tab = texts.iter().find(|(text, _)| text.starts_with(&icon)).expect("the collections tab").1;
        assert!(headless.screen.contains_rect(tab), "the tab is cut off");
        for (text, rect) in &texts {
            assert!(!rect.shrink(1.0).intersects(tab) || *rect == tab, "the tab covers {text}");
        }
        let (_, mut texts) = headless.click(tab.center(), PointerButton::Primary);
        texts.reverse();
        texts
    }

    #[test]
    fn every_theme_puts_an_entry_in_collections_and_takes_it_out() {
        for theme in ThemeId::ALL {
            for (name, collection, collected) in [("Ads", 5, true), ("Brand", 6, false)] {
                let mut headless = with_collections(theme);
                let menu = headless.open_menu("first");
                let (_, mut texts) = headless.click(find_start(&menu, "Collections").center(), PointerButton::Primary);
                texts.reverse();
                let item = find(&texts, name);
                assert!(headless.screen.contains_rect(item), "{theme:?}: {name} is cut off");
                let (actions, _) = headless.click(item.center(), PointerButton::Primary);
                assert_eq!(actions, [PanelAction::SetCollected { collection, entry: 1, collected }], "{theme:?}");
            }
        }
    }

    #[test]
    fn a_new_collection_is_named_and_starts_with_the_entry() {
        for theme in ThemeId::ALL {
            let mut headless = with_collections(theme);
            let menu = headless.open_menu("first");
            let (_, texts) = headless.click(find_start(&menu, "Collections").center(), PointerButton::Primary);
            headless.click(find(&texts, "New collection…").center(), PointerButton::Primary);
            headless.frames(vec![Event::Text("Logo".into())]);
            let (actions, _) = headless.frames(vec![key(Key::Enter, Modifiers::NONE)]);
            assert_eq!(actions, [PanelAction::CreateCollection { name: "Logo".into(), entry: Some(1) }], "{theme:?}");
        }
    }

    #[test]
    fn every_theme_shows_a_collection_in_its_order_with_its_size() {
        for theme in ThemeId::ALL {
            let mut headless = with_collections(theme);
            let texts = open_collections(&mut headless);
            headless.click(find(&texts, "Brand").center(), PointerButton::Primary);
            assert_eq!(headless.panel.tab(), Tab::Collection);
            let (_, texts) = headless.frames(vec![]);
            assert!(!texts.iter().any(|(text, _)| text == "second"), "{theme:?}: not in it");
            assert_eq!(headless.frames(vec![key(Key::Num2, Modifiers::ALT)]).0, [PanelAction::Paste(1)], "{theme:?}");

            let texts = open_collections(&mut headless);
            find(&texts, "2 entries · 12 B");
            for text in ["Ads", "Brand", "New collection…", "Rename…"] {
                assert!(headless.screen.contains_rect(find(&texts, text)), "{theme:?}: {text} is cut off");
            }
            for format in PaletteFormat::ALL {
                let mut headless = with_collections(theme);
                headless.panel.show_collection(6);
                let texts = open_collections(&mut headless);
                let item = find(&texts, &format!("Copy as {}", format.name()));
                let (actions, _) = headless.click(item.center(), PointerButton::Primary);
                assert_eq!(actions, [PanelAction::CopyPalette(6, format)], "{theme:?}");
            }
            let (_, texts) = headless.click(find_start(&texts, "Delete collection").center(), PointerButton::Primary);
            let item = find(&texts, "Delete, but keep its entries");
            assert!(headless.screen.contains_rect(item), "{theme:?}: Delete is cut off");
            let (actions, _) = headless.click(item.center(), PointerButton::Primary);
            assert_eq!(actions, [PanelAction::DeleteCollection(6)], "{theme:?}");
        }
    }

    #[test]
    fn a_collection_can_be_renamed_and_one_without_colours_exports_nothing() {
        let mut headless = with_collections(ThemeId::default());
        headless.panel.show_collection(5);
        let texts = open_collections(&mut headless);
        let copy = find(&texts, "Copy as CSS variables").center();
        assert_eq!(headless.click(copy, PointerButton::Primary).0, []);
        let texts = open_collections(&mut headless);
        let texts = if texts.iter().any(|(text, _)| text == "Rename…") { texts } else { open_collections(&mut headless) };
        headless.click(find(&texts, "Rename…").center(), PointerButton::Primary);
        headless.frames(vec![key(Key::End, Modifiers::NONE), Event::Text("!".into())]);
        let (actions, _) = headless.frames(vec![key(Key::Enter, Modifiers::NONE)]);
        assert_eq!(actions, [PanelAction::RenameCollection(5, "Ads!".into())]);
    }

    #[test]
    fn ctrl_tab_reaches_collections_and_a_deleted_one_goes_back_to_all() {
        let mut headless = with_collections(ThemeId::default());
        let next = || vec![key(Key::Tab, Modifiers::COMMAND)];
        let mut tabs = Vec::new();
        for _ in 0..4 {
            headless.frames(next());
            tabs.push(headless.panel.tab());
        }
        assert_eq!(tabs, [Tab::Pinned, Tab::Collection, Tab::All, Tab::Pinned]);
        headless.frames(next());
        headless.panel.set_collections(vec![]);
        assert_eq!(headless.panel.tab(), Tab::All);
        headless.frames(next());
        headless.frames(next());
        assert_eq!(headless.panel.tab(), Tab::All, "skipped while there are none");
    }

    #[test]
    fn long_names_and_many_collections_still_fit() {
        for theme in ThemeId::ALL {
            let mut headless = with_collections(theme);
            let name = |id: i64| format!("{id} A collection with quite a long name for such a small window");
            let many = (0..40).map(|id| Collection { id, name: name(id), entries: vec![1] }).collect();
            headless.panel.set_collections(many);
            headless.panel.show_collection(0);
            let texts = open_collections(&mut headless);
            for text in ["New collection…", "1 entry · 5 B", "Rename…"] {
                assert!(headless.screen.contains_rect(find(&texts, text)), "{theme:?}: {text} is cut off");
            }
        }
    }

    fn find_start(texts: &[(String, Rect)], wanted: &str) -> Rect {
        let found = texts.iter().find(|(text, _)| text.starts_with(wanted));
        found.unwrap_or_else(|| panic!("{wanted:?} is not among {texts:?}")).1
    }

    #[test]
    fn enter_click_and_quick_keys_paste_a_colour_as_copied() {
        for theme in ThemeId::ALL {
            let mut headless = Headless::new(theme, entry("#FF6842"));
            for event in [key(Key::Enter, Modifiers::NONE), key(Key::Num1, Modifiers::ALT)] {
                assert_eq!(headless.frames(vec![event]).0, [PanelAction::Paste(7)], "{theme:?}");
            }
            let (_, texts) = headless.frames(vec![]);
            let row = find(&texts, "#FF6842").center();
            let (mut actions, _) = headless.click(row, PointerButton::Primary);
            // Studio selects on a click and pastes with its button.
            if theme == ThemeId::Studio {
                assert_eq!(actions, []);
                let button = texts.iter().find(|(text, _)| text.starts_with("Paste") && text != "Paste");
                actions = headless.click(button.unwrap().1.center(), PointerButton::Primary).0;
            }
            assert_eq!(actions, [PanelAction::Paste(7)], "{theme:?}");
        }
    }

    /// Entries 1, 2 and 3 in a theme, with these ids queued.
    fn with_stack(theme: ThemeId, queued: &[i64]) -> Headless {
        let mut headless = Headless::new(theme, entry("first"));
        headless.entries = [(1, "first"), (2, "second"), (3, "third")]
            .map(|(id, text)| Entry { id, ..entry(text) })
            .into();
        let mut stack = PasteStack::default();
        queued.iter().for_each(|id| stack.toggle(*id));
        headless.panel.set_stack(stack, Some("Ctrl+Alt+N".into()));
        headless.frames(vec![]);
        headless
    }

    fn key(key: Key, modifiers: Modifiers) -> Event {
        Event::Key { key, physical_key: None, pressed: true, repeat: false, modifiers }
    }

    #[test]
    fn every_theme_shows_the_stack_and_its_order() {
        for theme in ThemeId::ALL {
            let mut headless = with_stack(theme, &[2, 1]);
            let (_, texts) = headless.frames(vec![]);
            let screen = headless.screen;
            for text in ["2 left", "Next: second", "Ctrl+Alt+N", "×"] {
                assert!(screen.contains_rect(find(&texts, text)), "{theme:?}: {text} is cut off");
            }
            let bar = find(&texts, "Next: second");
            assert!(bar.right() <= find(&texts, "Ctrl+Alt+N").left(), "{theme:?}: the bar overlaps itself");
            let (one, two) = (find(&texts, "1"), find(&texts, "2"));
            assert!(screen.contains_rect(one) && screen.contains_rect(two), "{theme:?}: a badge is cut off");
            // A badge sits on the corner of its row's icon, but on no words.
            let words = texts.iter().filter(|(text, _)| text.contains(char::is_alphanumeric));
            for (text, rect) in words {
                let badge = [one, two].contains(rect);
                assert!(badge || !(rect.intersects(one) || rect.intersects(two)), "{theme:?}: a badge covers {text}");
            }
            let near = |badge: Rect, title: &str| badge.center().distance(find(&texts, title).center());
            assert!(near(one, "second") < near(one, "first"), "{theme:?}: 1 is on the wrong entry");

            let (actions, _) = headless.click(find(&texts, "Ctrl+Alt+N").center(), PointerButton::Primary);
            assert_eq!(actions, [PanelAction::PasteNext], "{theme:?}");
            let (actions, _) = headless.click(find(&texts, "×").center(), PointerButton::Primary);
            assert_eq!(actions, [PanelAction::CancelStack], "{theme:?}");
        }
    }

    #[test]
    fn the_stack_bar_keeps_a_labelled_entry_hidden() {
        let mut headless = with_stack(ThemeId::default(), &[2]);
        headless.entries[1].label = Some("Key".into());
        let (_, texts) = headless.frames(vec![]);
        find(&texts, "Next: Key");
        assert!(!texts.iter().any(|(text, _)| text.contains("second")));
    }

    #[test]
    fn the_keyboard_queues_and_cancels() {
        let ctrl_shift = Modifiers::COMMAND | Modifiers::SHIFT;
        for theme in ThemeId::ALL {
            let mut headless = with_stack(theme, &[]);
            let queue = key(Key::Enter, Modifiers::COMMAND);
            assert_eq!(headless.frames(vec![queue.clone()]).0, [PanelAction::ToggleQueued(1)], "{theme:?}");
            assert_eq!(headless.frames(vec![key(Key::Enter, ctrl_shift)]).0, [], "{theme:?}: nothing to cancel");
            let mut headless = with_stack(theme, &[1]);
            assert_eq!(headless.frames(vec![key(Key::Enter, ctrl_shift)]).0, [PanelAction::CancelStack], "{theme:?}");
            assert_eq!(headless.frames(vec![key(Key::Enter, Modifiers::NONE)]).0, [PanelAction::Paste(1)], "{theme:?}");
        }
    }

    #[test]
    fn the_menu_queues_and_ctrl_click_only_with_a_stack() {
        for theme in ThemeId::ALL {
            for (queued, item) in [(&[][..], "Add to stack"), (&[1], "Remove from stack")] {
                let mut headless = with_stack(theme, queued);
                let menu = headless.open_menu("first");
                let (actions, _) = headless.click(find(&menu, item).center(), PointerButton::Primary);
                assert_eq!(actions, [PanelAction::ToggleQueued(1)], "{theme:?}");
            }
            for (queued, wanted) in [(&[][..], PanelAction::Paste(3)), (&[1], PanelAction::ToggleQueued(3))] {
                let mut headless = with_stack(theme, queued);
                let (_, texts) = headless.frames(vec![]);
                let pos = find(&texts, "third").center();
                headless.modifiers = Modifiers::COMMAND | Modifiers::CTRL;
                headless.frame(vec![Event::ModifiersChanged(headless.modifiers)]);
                let (actions, _) = headless.click(pos, PointerButton::Primary);
                // Studio selects on a click, with or without Ctrl.
                let selects = theme == ThemeId::Studio && queued.is_empty();
                assert_eq!(actions, if selects { vec![] } else { vec![wanted] }, "{theme:?}");
            }
        }
    }

    #[test]
    fn every_theme_offers_backup_and_restore() {
        for theme in ThemeId::ALL {
            for (item, wanted) in
                [("Back up to a file…", PanelAction::BackUp), ("Restore a backup…", PanelAction::ChooseBackup)]
            {
                let mut headless = Headless::new(theme, entry("hello"));
                let (_, texts) = headless.click(Pos2::new(3.0, 60.0), PointerButton::Secondary);
                for text in [item, concat!("ClipCraft ", env!("CARGO_PKG_VERSION"))] {
                    assert!(headless.screen.contains_rect(find(&texts, text)), "{theme:?}: {text} is cut off");
                }
                let (actions, _) = headless.click(find(&texts, item).center(), PointerButton::Primary);
                assert_eq!(actions, [wanted], "{theme:?}");
            }
        }
    }

    #[test]
    fn every_theme_asks_before_restoring_and_pastes_nothing_meanwhile() {
        let summary = RestoreSummary { added: 12, added_images: 3, pinned: 1, labelled: 4, relabelled: 2, left_out: 5, ..Default::default() };
        let preview = RestorePreview {
            file: "ClipCraft 2026-12-24.clipcraft".into(),
            made: "2026-12-24".into(),
            summary,
            settings: vec!["Theme: Command → Paper".into()],
        };
        for theme in ThemeId::ALL {
            let mut headless = Headless::new(theme, entry("hello"));
            headless.panel.set_restore(Some(preview.clone()));
            let (_, texts) = headless.frames(vec![]);
            let shown = [
                "Restore this backup?",
                "ClipCraft 2026-12-24.clipcraft · made 2026-12-24",
                "Adds 12 entries, 3 of them images.",
                "Cancel",
                "Restore",
            ];
            for text in shown {
                assert!(headless.screen.contains_rect(find(&texts, text)), "{theme:?}: {text} is cut off");
            }
            // The lowest window scrolls to the last lines.
            headless.frame(vec![Event::PointerMoved(find(&texts, "History").center())]);
            headless.frames(vec![wheel(-500.0)]);
            let (_, texts) = headless.frames(vec![]);
            for text in ["Deletes and unpins nothing.", "Theme: Command → Paper"] {
                assert!(headless.screen.contains_rect(find(&texts, text)), "{theme:?}: {text} is out of reach");
            }
            assert!(!texts.iter().any(|(text, _)| text == "hello"), "{theme:?}: the history shows");
            let keys = [key(Key::Enter, Modifiers::NONE), key(Key::Num1, Modifiers::ALT), key(Key::Delete, Modifiers::COMMAND)];
            assert_eq!(headless.frames(keys.into()).0, [], "{theme:?}");
            for (button, wanted) in [("Restore", PanelAction::Restore), ("Cancel", PanelAction::CancelRestore)] {
                let (actions, _) = headless.click(find(&texts, button).center(), PointerButton::Primary);
                assert_eq!(actions, [wanted], "{theme:?}");
            }
            assert_eq!(headless.frames(vec![key(Key::Escape, Modifiers::NONE)]).0, [PanelAction::CancelRestore]);

            let nothing = RestorePreview { summary: RestoreSummary::default(), settings: vec![], ..preview.clone() };
            headless.panel.set_restore(Some(nothing));
            let (_, texts) = headless.frames(vec![]);
            let (actions, _) = headless.click(find(&texts, "Restore").center(), PointerButton::Primary);
            assert_eq!(actions, [], "{theme:?}: nothing to restore");

            headless.panel.set_restore(None);
            headless.frames(vec![]);
            assert_eq!(headless.frames(vec![key(Key::Enter, Modifiers::NONE)]).0, [PanelAction::Paste(7)], "{theme:?}");
        }
    }

    #[test]
    fn window_menu_shows_the_version() {
        let mut output = Context::default().run_ui(RawInput::default(), |ui| {
            window_menu(ui, &HistoryPanel::default().menu_info(false), &mut Vec::new());
        });
        let version = format!("ClipCraft {}", env!("CARGO_PKG_VERSION"));
        let shown = output.shapes.iter().any(|s| matches!(&s.shape, Shape::Text(t) if t.galley.text() == version));
        output.textures_delta.clear();
        assert!(shown);
    }

    #[test]
    fn fitting_resizes_by_the_missing_list_height_within_limits() {
        // A 600 high window with 400 of list that needs 250 shrinks to 450.
        assert_eq!(fit_window_height(600.0, 400.0, 250.0, (300.0, Some(1000.0))), 450.0);
        assert_eq!(fit_window_height(600.0, 400.0, 900.0, (300.0, Some(1000.0))), 1000.0);
        assert_eq!(fit_window_height(600.0, 400.0, 10.0, (300.0, None)), 300.0);
        // A screen smaller than the minimum keeps the minimum.
        assert_eq!(fit_window_height(600.0, 400.0, 900.0, (300.0, Some(200.0))), 300.0);
    }
}
