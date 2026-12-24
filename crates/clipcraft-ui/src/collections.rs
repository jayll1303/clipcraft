//! The menus that show, fill and export collections.

use clipcraft_core::{Collection, Entry, PaletteFormat};
use egui::{Button, ScrollArea, Ui};

use crate::PanelAction;
use crate::widgets::human_bytes;

/// What the name typed in the bar above the entries is for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Naming {
    /// The label of an entry.
    Label(i64),
    /// A new collection, starting with this entry if there is one.
    NewCollection(Option<i64>),
    /// Another name for a collection.
    Collection(i64),
}

impl Naming {
    pub fn hint(self) -> &'static str {
        match self {
            Naming::Label(_) => "Label · Enter to save · Esc to cancel",
            _ => "Collection name · Enter to save · Esc to cancel",
        }
    }

    pub fn action(self, name: String) -> PanelAction {
        match self {
            Naming::Label(id) => PanelAction::SetLabel(id, name),
            Naming::NewCollection(entry) => PanelAction::CreateCollection { name, entry },
            Naming::Collection(id) => PanelAction::RenameCollection(id, name),
        }
    }
}

pub(crate) type NamingState = Option<(Naming, String)>;

/// "3 entries · 1.2 MB". The size counts text and images as they are stored.
fn size(entries: &[&Entry]) -> String {
    let bytes = entries.iter().map(|e| e.image.map_or(e.text.len() as u64, |image| image.bytes)).sum();
    let count = if entries.len() == 1 { "1 entry".to_owned() } else { format!("{} entries", entries.len()) };
    format!("{count} · {}", human_bytes(bytes))
}

/// The names in a list that scrolls once it is longer than `height`.
fn names<'c>(
    ui: &mut Ui,
    collections: &'c [Collection],
    height: f32,
    ticked: impl Fn(&Collection) -> bool,
) -> Option<&'c Collection> {
    let mut clicked = None;
    ScrollArea::vertical().max_height(height.max(44.0)).show(ui, |ui| {
        for collection in collections {
            let button = Button::selectable(ticked(collection), &collection.name).truncate();
            if ui.add(button).clicked() {
                clicked = Some(collection.id);
            }
        }
    });
    collections.iter().find(|c| Some(c.id) == clicked)
}

/// Puts the entry in collections or takes it out.
pub(crate) fn entry_menu(
    ui: &mut Ui,
    entry: i64,
    collections: &[Collection],
    naming: &mut NamingState,
    actions: &mut Vec<PanelAction>,
) {
    ui.set_width(190.0);
    let height = ui.ctx().content_rect().height() - 60.0;
    let inside = |collection: &Collection| collection.entries.contains(&entry);
    if let Some(collection) = names(ui, collections, height, inside) {
        let collected = !inside(collection);
        actions.push(PanelAction::SetCollected { collection: collection.id, entry, collected });
    }
    if ui.button("New collection…").clicked() {
        *naming = Some((Naming::NewCollection(Some(entry)), String::new()));
    }
}

/// The menu of the collections tab: which one to show and, for the one shown,
/// its size and what can be done with it. Returns the one to show.
pub(crate) fn tab_menu(
    ui: &mut Ui,
    collections: &[Collection],
    shown: Option<(&Collection, &[&Entry])>,
    naming: &mut NamingState,
    actions: &mut Vec<PanelAction>,
) -> Option<i64> {
    ui.set_width(200.0);
    // Tight rows, so the menu fits the lowest window (Shelf).
    ui.spacing_mut().item_spacing.y = 2.0;
    let below = if shown.is_some() { 250.0 } else { 60.0 };
    let height = ui.ctx().content_rect().height() - below;
    let chosen = names(ui, collections, height, |c| shown.is_some_and(|(shown, _)| shown.id == c.id)).map(|c| c.id);
    if ui.button("New collection…").clicked() {
        *naming = Some((Naming::NewCollection(None), String::new()));
    }
    let Some((collection, entries)) = shown else { return chosen };
    ui.separator();
    ui.weak(size(entries));
    for format in PaletteFormat::ALL {
        let has_colors = entries.iter().any(|e| e.color().is_some());
        let copy = ui.add_enabled(has_colors, Button::new(format!("Copy as {}", format.name())));
        if copy.on_disabled_hover_text("There are no colours in this collection.").clicked() {
            actions.push(PanelAction::CopyPalette(collection.id, format));
        }
    }
    if ui.button("Rename…").clicked() {
        *naming = Some((Naming::Collection(collection.id), collection.name.clone()));
    }
    ui.menu_button("Delete collection", |ui| {
        if ui.button("Delete, but keep its entries").clicked() {
            actions.push(PanelAction::DeleteCollection(collection.id));
        }
    });
    chosen
}
