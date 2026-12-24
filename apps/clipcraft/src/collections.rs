//! What the collection menus ask for.

use clipcraft_core::{Captured, Entry, PaletteFormat};

use crate::{ClipCraft, now};

impl ClipCraft {
    /// Shows a collection created without an entry, which the user wants to
    /// fill next.
    pub(crate) fn create_collection(&mut self, name: &str, entry: Option<i64>) -> clipcraft_storage::Result<()> {
        match entry {
            Some(entry) => self.store.create_collection_with(name, entry, now()).map(drop),
            None => self.store.create_collection(name, now()).map(|id| self.panel.show_collection(id)),
        }
    }

    /// The colours of the collection as text, and how many there are.
    fn palette(&self, id: i64, format: PaletteFormat) -> clipcraft_storage::Result<Option<(String, usize)>> {
        let collections = self.store.collections()?;
        let ids = collections.iter().find(|c| c.id == id).map(|c| c.entries.as_slice()).unwrap_or_default();
        let entries: Vec<&Entry> = ids.iter().filter_map(|id| self.entries.iter().find(|e| e.id == *id)).collect();
        let count = entries.iter().filter(|e| e.color().is_some()).count();
        Ok(format.export(entries).map(|text| (text, count)))
    }

    pub(crate) fn copy_palette(&mut self, id: i64, format: PaletteFormat) {
        let palette = self.palette(id, format);
        let Some(Some((text, count))) = self.report("Could not read the collection", palette) else { return };
        let written = self.clipboard.write(&Captured::Text(text));
        if self.report("Could not write clipboard", written).is_some() {
            let colors = if count == 1 { "1 colour".to_owned() } else { format!("{count} colours") };
            self.panel.set_notice(format!("Copied {colors} as {}.", format.name()));
        }
    }
}

#[cfg(test)]
mod tests {
    use std::sync::PoisonError;

    use clipcraft_core::{Captured, PaletteFormat, Tab};
    use clipcraft_ui::PanelAction;
    use eframe::egui::Context;

    use crate::tests::{CLIPBOARD, frame, hidden_app};
    use crate::{AppEvent, ClipCraft};

    /// An app whose collection Brand holds #FF6842 and a text; returns its id.
    fn with_brand(ctx: &Context, name: &str) -> (ClipCraft, std::path::PathBuf, i64) {
        let (mut app, dir) = hidden_app(ctx, name);
        let copies = ["#FF6842", "a snippet", "loose"].map(|text| AppEvent::Captured(Captured::Text(text.into())));
        frame(&mut app, ctx, copies.into());
        let id = |app: &ClipCraft, text: &str| app.entries.iter().find(|e| e.text == text).unwrap().id;
        let (color, snippet) = (id(&app, "#FF6842"), id(&app, "a snippet"));
        app.handle_action(ctx, PanelAction::CreateCollection { name: "Brand".into(), entry: Some(color) });
        let brand = app.store.collections().unwrap()[0].id;
        app.handle_action(ctx, PanelAction::SetCollected { collection: brand, entry: snippet, collected: true });
        (app, dir, brand)
    }

    #[test]
    fn collections_are_filled_kept_and_deleted_without_losing_entries() {
        let ctx = Context::default();
        let (mut app, dir, brand) = with_brand(&ctx, "collections");
        assert_eq!(app.panel.tab(), Tab::All, "stays where the entry is");
        app.handle_action(&ctx, PanelAction::ClearUnpinned);
        assert_eq!(app.entries.len(), 2);

        app.handle_action(&ctx, PanelAction::CreateCollection { name: "brand".into(), entry: None });
        assert!(app.panel.status().unwrap().ends_with("you already have a collection with this name"));
        app.handle_action(&ctx, PanelAction::CreateCollection { name: "Next".into(), entry: None });
        assert_eq!(app.panel.tab(), Tab::Collection, "shows the new one");
        app.handle_action(&ctx, PanelAction::RenameCollection(brand, "Logo".into()));
        let snippet = app.entries.iter().find(|e| e.text == "a snippet").unwrap().id;
        app.handle_action(&ctx, PanelAction::SetCollected { collection: brand, entry: snippet, collected: false });
        let shown: Vec<_> = app.store.collections().unwrap().into_iter().map(|c| (c.name, c.entries.len())).collect();
        assert_eq!(shown, [("Logo".to_owned(), 1), ("Next".to_owned(), 0)]);

        app.handle_action(&ctx, PanelAction::DeleteCollection(brand));
        assert_eq!((app.store.collections().unwrap().len(), app.entries.len()), (1, 2));
        drop(app);
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn only_the_colours_of_a_collection_are_exported() {
        let ctx = Context::default();
        let (app, dir, brand) = with_brand(&ctx, "palette");
        let palette = app.palette(brand, PaletteFormat::Css).unwrap();
        assert_eq!(palette, Some((":root {\n  --color-1: #FF6842;\n}\n".into(), 1)));
        assert_eq!(app.palette(999, PaletteFormat::Css).unwrap(), None);
        drop(app);
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    #[ignore = "writes the system clipboard; run it in a session or window station of its own"]
    fn a_palette_goes_on_the_clipboard() {
        let _turn = CLIPBOARD.lock().unwrap_or_else(PoisonError::into_inner);
        let ctx = Context::default();
        let (mut app, dir, brand) = with_brand(&ctx, "palette-clipboard");
        app.handle_action(&ctx, PanelAction::CopyPalette(brand, PaletteFormat::Tailwind4));
        assert_eq!(app.panel.status(), Some("Copied 1 colour as Tailwind v4 theme."));
        let text = arboard::Clipboard::new().unwrap().get_text().unwrap();
        assert_eq!(text.replace("\r\n", "\n"), "@theme {\n  --color-color-1: #FF6842;\n}\n");
        drop(app);
        let _ = std::fs::remove_dir_all(dir);
    }
}
