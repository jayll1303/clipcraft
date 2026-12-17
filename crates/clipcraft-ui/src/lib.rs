//! The ClipCraft history panel: a borderless window with a search box, All
//! and Pinned tabs, and the history in the current theme's layout (a list, a
//! list beside a preview, a grid of cards or a shelf). Every entry shows its
//! Alt+N key. The panel only reports what the user asked for as
//! [`PanelAction`]s; the app applies them to the store and the clipboard.

mod cards;
mod list;
mod preview;
pub mod theme;
mod widgets;

use clipcraft_core::{Entry, Tab, filter_entries};
use egui::{
    Align, Button, Color32, CornerRadius, CursorIcon, Frame, Key, Layout as EguiLayout, Margin, Modifiers, Popup,
    Rect, ResizeDirection, Response, RichText, Sense, Shadow, Stroke, StrokeKind, Ui, UiBuilder, Vec2,
    ViewportCommand, text::LayoutJob,
};
pub use theme::{ThemeId, install as install_theme};
use theme::{Layout, Look, TabStyle};
use widgets::{Icon, Images, icon_button, key_hint, pill};

pub(crate) const QUICK_KEYS: [Key; 9] =
    [Key::Num1, Key::Num2, Key::Num3, Key::Num4, Key::Num5, Key::Num6, Key::Num7, Key::Num8, Key::Num9];
/// The concepts show only these two tabs.
const TABS: [Tab; 2] = [Tab::All, Tab::Pinned];
const FOOTER_HEIGHT: f32 = 46.0;
/// Room for the hard shadow of themes that have one.
const HARD_SHADOW: f32 = 7.0;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PanelAction {
    Paste(i64),
    TogglePin(i64),
    SetLabel(i64, String),
    Delete(i64),
    ClearUnpinned,
    SetPaused(bool),
    SetTheme(ThemeId),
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

/// Loads the PNG of an image entry.
pub type ImageSource<'a> = &'a mut dyn FnMut(i64, ImageDetail) -> Option<Vec<u8>>;

#[derive(Default)]
pub struct HistoryPanel {
    query: String,
    tab: Tab,
    selected: usize,
    scroll_to_selected: bool,
    focus_search: bool,
    /// The entry being labelled and the label typed so far.
    renaming: Option<(i64, String)>,
    /// A problem to show above the list, such as a failed paste.
    status: Option<String>,
    /// How the window is opened, e.g. "Ctrl+Alt+V", for the empty state.
    shortcut: Option<String>,
    theme: ThemeId,
    images: Images,
}

/// What the layouts share while drawing one frame.
pub(crate) struct Shared<'a, 's> {
    pub look: Look,
    pub images: &'a mut Images,
    pub source: ImageSource<'s>,
    pub actions: &'a mut Vec<PanelAction>,
    pub renaming: &'a mut Option<(i64, String)>,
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
        if self.select_on_click {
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
        let (actions, renaming) = (&mut *self.actions, &mut *self.renaming);
        response.context_menu(|ui| entry_menu(ui, entry, actions, renaming));
    }

    pub fn thumbnail(&mut self, ui: &Ui, id: i64) -> Option<egui::TextureHandle> {
        let gray = self.look.grayscale_images;
        self.images.thumbnail(ui, id, gray, &mut *self.source)
    }
}

impl HistoryPanel {
    /// Prepares the panel for being shown again: search focused, first row
    /// selected.
    pub fn reset_for_show(&mut self) {
        self.query.clear();
        self.selected = 0;
        self.renaming = None;
        self.focus_search = true;
        self.scroll_to_selected = true;
    }

    pub fn set_status(&mut self, status: Option<String>) {
        self.status = status;
    }

    pub fn set_shortcut(&mut self, shortcut: Option<String>) {
        self.shortcut = shortcut;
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
        let visible = filter_entries(entries, self.tab, &self.query);
        self.selected = self.selected.min(visible.len().saturating_sub(1));
        let selected_id = visible.get(self.selected).map(|e| e.id);
        if self.renaming.is_some() {
            self.rename_keys(ui, &mut actions);
        } else {
            self.list_keys(ui, look.layout, &visible, selected_id, &mut actions);
        }

        let window = self.window(ui, &look, paused, &mut actions);
        let body = window.shrink(look.padding);
        let footer_top = if look.footer { window.bottom() - FOOTER_HEIGHT } else { body.bottom() };
        let content = UiBuilder::new()
            .max_rect(Rect::from_min_max(body.min, egui::pos2(body.right(), footer_top - 4.0)))
            .layout(EguiLayout::top_down(Align::Min));
        ui.scope_builder(content, |ui| {
            self.header(ui, &look, paused, &mut actions);
            self.status_bar(ui, &look);
            self.rename_bar(ui, &look);
            if visible.is_empty() {
                empty_state(ui, &look, &self.query, self.shortcut.as_deref());
            } else {
                self.body(ui, look, &visible, source, &mut actions);
            }
        });
        if look.footer {
            footer(ui, &look, Rect::from_min_max(egui::pos2(window.left(), footer_top), window.max));
        }
        resize_grip(ui, window, &look);
        actions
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
        let theme = self.theme;
        background.context_menu(|ui| window_menu(ui, theme, paused, actions));
        paint_window(ui, look, window);
        window
    }

    fn body(&mut self, ui: &mut Ui, look: Look, visible: &[&Entry], source: ImageSource<'_>, actions: &mut Vec<PanelAction>) {
        let mut shared = Shared {
            look,
            images: &mut self.images,
            source,
            actions,
            renaming: &mut self.renaming,
            selected: self.selected,
            scroll_to_selected: self.scroll_to_selected,
            select_on_click: look.layout == Layout::Split,
            clicked: None,
        };
        match look.layout {
            Layout::List => list::show(ui, &mut shared, visible),
            Layout::Split => {
                let full = ui.available_rect_before_wrap();
                let left_width = (full.width() * 0.45).clamp(240.0, 440.0);
                let left = Rect::from_min_size(full.min, Vec2::new(left_width, full.height()));
                let right = Rect::from_min_max(egui::pos2(left.right() + 18.0, full.top() + 4.0), full.max);
                ui.painter().vline(left.right() + 9.0, full.y_range(), Stroke::new(1.0, look.divider));
                ui.scope_builder(UiBuilder::new().max_rect(left), |ui| list::show(ui, &mut shared, visible));
                let entry = visible.get(shared.clicked.unwrap_or(shared.selected)).copied();
                ui.scope_builder(UiBuilder::new().max_rect(right), |ui| preview::show(ui, &mut shared, entry));
            }
            Layout::Grid => cards::grid(ui, &mut shared, visible),
            Layout::Shelf => cards::shelf(ui, &mut shared, visible),
        }
        if let Some(index) = shared.clicked {
            self.selected = index;
        }
        self.scroll_to_selected = false;
    }

    fn list_keys(
        &mut self,
        ui: &mut Ui,
        layout: Layout,
        visible: &[&Entry],
        selected: Option<i64>,
        actions: &mut Vec<PanelAction>,
    ) {
        let steps = self.step_keys(ui, layout);
        if steps != 0 {
            let last = visible.len().saturating_sub(1) as isize;
            self.selected = (self.selected as isize + steps).clamp(0, last.max(0)) as usize;
            self.scroll_to_selected = true;
        }
        ui.input_mut(|input| {
            if input.consume_key(Modifiers::COMMAND, Key::Tab) {
                self.tab = if self.tab == Tab::All { Tab::Pinned } else { Tab::All };
                self.selected = 0;
            }
            if input.consume_key(Modifiers::NONE, Key::Escape) {
                if self.query.is_empty() {
                    actions.push(PanelAction::Hide);
                } else {
                    self.query.clear();
                }
            }
            for (index, key) in QUICK_KEYS.iter().enumerate() {
                if input.consume_key(Modifiers::ALT, *key)
                    && let Some(entry) = visible.get(index)
                {
                    actions.push(PanelAction::Paste(entry.id));
                }
            }
        });
        let Some(id) = selected else { return };
        ui.input_mut(|input| {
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
                self.renaming = Some((id, label));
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

    fn rename_keys(&mut self, ui: &mut Ui, actions: &mut Vec<PanelAction>) {
        let (enter, escape) = ui.input_mut(|input| {
            (input.consume_key(Modifiers::NONE, Key::Enter), input.consume_key(Modifiers::NONE, Key::Escape))
        });
        if enter && let Some((id, label)) = self.renaming.take() {
            actions.push(PanelAction::SetLabel(id, label));
        }
        if escape {
            self.renaming = None;
        }
        if enter || escape {
            self.focus_search = true;
        }
    }

    fn header(&mut self, ui: &mut Ui, look: &Look, paused: bool, actions: &mut Vec<PanelAction>) {
        if look.layout == Layout::Shelf {
            ui.horizontal(|ui| {
                self.tabs_row(ui, look);
                ui.with_layout(EguiLayout::right_to_left(Align::Center), |ui| {
                    let more = ui.add(icon_button(Icon::More, 16.0, look.text)).on_hover_text("More");
                    let theme = self.theme;
                    Popup::menu(&more).show(|ui| window_menu(ui, theme, paused, actions));
                    let width = (ui.available_width() * 0.62).clamp(200.0, 520.0);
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
        self.tabs_row(ui, look);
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
                    if self.focus_search || (self.renaming.is_none() && nothing_focused) {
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
        let theme = self.theme;
        // Every theme keeps the ⋯ menu, so the theme can always be changed;
        // Shelf has it beside the search box instead.
        if look.layout != Layout::Shelf {
            let more = ui.add(icon_button(Icon::More, 16.0, look.text_secondary)).on_hover_text("More");
            Popup::menu(&more).show(|ui| window_menu(ui, theme, paused, actions));
        }
        if look.theme_button {
            let palette = ui.add(icon_button(Icon::Palette, 18.0, look.text_secondary)).on_hover_text("Theme");
            Popup::menu(&palette).show(|ui| theme_menu(ui, theme, actions));
        }
        if paused {
            pill(ui, look, "Paused");
        }
    }

    fn tabs_row(&mut self, ui: &mut Ui, look: &Look) {
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = match look.tabs {
                TabStyle::Underline => 26.0,
                TabStyle::Boxed => -look.input_border_width,
                TabStyle::Bracket | TabStyle::Pill => 18.0,
            };
            ui.add_space(if look.tabs == TabStyle::Underline { 6.0 } else { 0.0 });
            for tab in TABS {
                let selected = self.tab == tab;
                let response = tab_button(ui, look, tab, selected);
                if response.hovered() {
                    ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
                }
                if response.clicked() && !selected {
                    self.tab = tab;
                    self.selected = 0;
                    self.scroll_to_selected = true;
                }
            }
        });
    }

    fn status_bar(&mut self, ui: &mut Ui, look: &Look) {
        let Some(status) = self.status.clone() else { return };
        let frame = Frame::new()
            .fill(look.danger_fill)
            .corner_radius(CornerRadius::same(look.row_radius.min(8)))
            .inner_margin(Margin::symmetric(12, 8));
        frame.show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.with_layout(EguiLayout::right_to_left(Align::Min), |ui| {
                let close = Button::new(RichText::new("✕").color(look.danger)).frame_when_inactive(false);
                if ui.add(close).on_hover_text("Dismiss").clicked() {
                    self.status = None;
                }
                ui.add(egui::Label::new(RichText::new(status).color(look.danger).font(look.font(12.5))).wrap());
            });
        });
        ui.add_space(6.0);
    }

    fn rename_bar(&mut self, ui: &mut Ui, look: &Look) {
        let Some((_, label)) = &mut self.renaming else { return };
        let frame = Frame::new()
            .fill(look.input)
            .stroke(Stroke::new(1.0, look.accent))
            .corner_radius(CornerRadius::same(look.search_radius.min(8)))
            .inner_margin(Margin::symmetric(12, 7));
        frame.show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.label(Icon::Tag.text(14.0).color(look.accent));
                let edit = egui::TextEdit::singleline(label)
                    .hint_text(RichText::new("Label · Enter to save · Esc to cancel").color(look.text_secondary))
                    .frame(Frame::NONE)
                    .text_color(look.text)
                    .desired_width(f32::INFINITY);
                ui.add(edit).request_focus();
            });
        });
        ui.add_space(6.0);
    }
}

fn search_font(look: &Look) -> egui::FontId {
    if look.heavy_titles { look.bold(look.search_size) } else { look.font(look.search_size) }
}

/// One tab in the theme's tab style.
fn tab_button(ui: &mut Ui, look: &Look, tab: Tab, selected: bool) -> Response {
    let icon = (tab == Tab::Pinned && look.pinned_tab_icon).then_some(Icon::Pin);
    let title = if look.tabs == TabStyle::Bracket && selected { format!("[{}]", tab.title()) } else { tab.title().to_owned() };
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
    let galley = ui.painter().layout_job(icon_text(icon, &title, font, color));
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

fn window_menu(ui: &mut Ui, theme: ThemeId, paused: bool, actions: &mut Vec<PanelAction>) {
    ui.set_min_width(190.0);
    let pause = if paused { "Resume capture" } else { "Pause capture" };
    if ui.button(pause).clicked() {
        actions.push(PanelAction::SetPaused(!paused));
    }
    if ui.button("Clear unpinned items").clicked() {
        actions.push(PanelAction::ClearUnpinned);
    }
    ui.menu_button("Theme", |ui| theme_menu(ui, theme, actions));
    ui.separator();
    if ui.add(Button::new("Hide").shortcut_text("Esc")).clicked() {
        actions.push(PanelAction::Hide);
    }
    if ui.button("Quit ClipCraft").clicked() {
        actions.push(PanelAction::Quit);
    }
}

pub(crate) fn entry_menu(ui: &mut Ui, entry: &Entry, actions: &mut Vec<PanelAction>, renaming: &mut Option<(i64, String)>) {
    ui.set_min_width(170.0);
    if ui.add(Button::new("Paste").shortcut_text("Enter")).clicked() {
        actions.push(PanelAction::Paste(entry.id));
    }
    let pin = if entry.pinned { "Unpin" } else { "Pin" };
    if ui.add(Button::new(pin).shortcut_text("Ctrl+P")).clicked() {
        actions.push(PanelAction::TogglePin(entry.id));
    }
    if ui.add(Button::new("Edit label").shortcut_text("F2")).clicked() {
        *renaming = Some((entry.id, entry.label.clone().unwrap_or_default()));
    }
    ui.separator();
    if ui.add(Button::new("Delete").shortcut_text("Ctrl+Del")).clicked() {
        actions.push(PanelAction::Delete(entry.id));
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

fn empty_state(ui: &mut Ui, look: &Look, query: &str, shortcut: Option<&str>) {
    ui.add_space(40.0);
    ui.vertical_centered(|ui| {
        ui.label(Icon::Clipboard.text(34.0).color(look.text_secondary));
        ui.add_space(4.0);
        let heading = |text: &str| RichText::new(text).font(look.bold(17.0)).color(look.text);
        let line = |text: String| RichText::new(text).font(look.font(14.0)).color(look.text_secondary);
        if query.trim().is_empty() {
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
