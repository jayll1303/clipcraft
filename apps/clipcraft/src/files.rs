//! Windows' own dialogs for choosing a file, and what is read from or written
//! to it.

use std::path::PathBuf;
use std::thread;

use clipcraft_storage::{Backup, BackupInfo, Store, replace_file};
use eframe::egui::{self, ViewportCommand};

use crate::{AppEvent, ClipCraft, HISTORY_FILE, now};

/// What the user is asked for.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FileRequest {
    /// Where to write a backup; holds the suggested name.
    SaveBackup(String),
    /// Which backup to read.
    OpenBackup,
    /// Where to save the image of an entry.
    SaveImage { id: i64, name: String },
}

/// Waits for the user's answer; `None` if they cancel. Runs on a thread of its
/// own, so the window keeps working meanwhile.
pub type Answer = Box<dyn FnOnce() -> Option<PathBuf> + Send>;

/// Prepares the dialog for a request. It belongs to the app's window, which
/// always stays on top of windows that do not.
pub type AskForFile = Box<dyn Fn(&FileRequest, &eframe::Frame) -> Answer>;

pub fn ask_with_dialog(request: &FileRequest, frame: &eframe::Frame) -> Answer {
    let dialog = rfd::FileDialog::new().set_parent(frame);
    match request {
        FileRequest::SaveBackup(name) => {
            let dialog = dialog.set_title("Back up ClipCraft").set_file_name(name);
            let dialog = dialog.add_filter("ClipCraft backup", &[crate::backup::EXTENSION]);
            Box::new(move || dialog.save_file())
        }
        FileRequest::OpenBackup => {
            let dialog = dialog.set_title("Restore a ClipCraft backup");
            let dialog = dialog.add_filter("ClipCraft backup", &[crate::backup::EXTENSION]).add_filter("All files", &["*"]);
            Box::new(move || dialog.pick_file())
        }
        FileRequest::SaveImage { name, .. } => {
            let dialog = dialog.set_title("Save the image").set_file_name(name).add_filter("PNG image", &["png"]);
            Box::new(move || dialog.save_file())
        }
    }
}

impl ClipCraft {
    /// Asks for a file and does the slow part, all on another thread; the
    /// result arrives as an event. One request at a time.
    pub(crate) fn ask_for_file(&mut self, request: FileRequest, frame: &eframe::Frame) {
        if self.choosing_file {
            return;
        }
        self.choosing_file = true;
        let answer = (self.ask_for_file)(&request, frame);
        let sender = self.sender.clone();
        let history = self.dir.join(HISTORY_FILE);
        let settings = self.panel.settings().to_text();
        let theme = self.panel.theme().slug().to_owned();
        thread::spawn(move || {
            let path = answer();
            sender.send(match request {
                FileRequest::SaveBackup(_) => AppEvent::BackedUp(path.map(|path| {
                    let info =
                        BackupInfo { made_at: now(), app_version: env!("CARGO_PKG_VERSION").into(), settings, theme };
                    // A connection of its own: the app keeps using the history.
                    let count = Store::open(&history).and_then(|store| store.back_up(&path, &info));
                    count.map(|count| (count, path)).map_err(|e| e.to_string())
                })),
                FileRequest::SaveImage { id, .. } => AppEvent::ImageSaved(path.map(|path| {
                    let png = Store::open(&history).and_then(|store| store.image_png(id)).map_err(|e| e.to_string())?;
                    let png = png.ok_or("it is no longer in the history")?;
                    replace_file(&path, |part| Ok(std::fs::write(part, png)?)).map_err(|e| e.to_string())?;
                    Ok(path)
                })),
                FileRequest::OpenBackup => {
                    if path.is_some() {
                        sender.send(AppEvent::CheckingBackup);
                    }
                    AppEvent::BackupChosen(path.map(|path| Backup::open(&path).map(Box::new).map_err(|e| e.to_string())))
                }
            });
        });
    }

    /// The file dialog is gone and its work done: shows the window again.
    pub(crate) fn file_chosen(&mut self, ctx: &egui::Context) {
        self.choosing_file = false;
        if self.visible {
            ctx.send_viewport_cmd(ViewportCommand::Focus);
        } else {
            self.show(ctx, self.panel.tab());
        }
    }

    /// Asks where to save the image of the entry, exactly as it was copied.
    pub(crate) fn ask_to_save_image(&mut self, id: i64) {
        let Some(image) = self.entries.iter().find(|e| e.id == id).and_then(|e| e.image) else { return };
        let name = format!("ClipCraft {}x{}.png", image.width, image.height);
        self.file_request = Some(FileRequest::SaveImage { id, name });
    }

    pub(crate) fn image_saved(&mut self, ctx: &egui::Context, result: Option<Result<PathBuf, String>>) {
        self.file_chosen(ctx);
        let Some(result) = result else { return };
        if let Some(path) = self.report("Could not save the image", result) {
            self.panel.set_notice(format!("Saved the image to {}.", path.display()));
        }
    }
}

#[cfg(test)]
mod tests {
    use clipcraft_core::{Captured, RgbaImage};
    use clipcraft_storage::Store;
    use clipcraft_ui::PanelAction;
    use eframe::egui::Context;

    use crate::AppEvent;
    use crate::backup::tests::choose;
    use crate::tests::{frame, hidden_app};

    #[test]
    fn an_image_is_saved_as_copied_and_its_entry_stays() {
        let ctx = Context::default();
        let (mut app, dir) = hidden_app(&ctx, "save-image");
        let image = Captured::Image(RgbaImage { width: 2, height: 1, rgba: vec![255, 0, 0, 255, 0, 0, 255, 128] });
        frame(&mut app, &ctx, vec![AppEvent::Captured(image.clone())]);
        let (id, before) = (app.entries[0].id, app.store.list().unwrap());
        app.ask_to_save_image(id);
        let name = "ClipCraft 2x1.png".to_owned();
        assert_eq!(app.file_request.take(), Some(super::FileRequest::SaveImage { id, name }));

        let path = dir.join("saved.png");
        choose(&mut app, &ctx, PanelAction::SaveImage(id), Some(&path));
        assert!(app.panel.status().unwrap().starts_with("Saved the image to "));
        let png = std::fs::read(&path).unwrap();
        assert!(png.starts_with(b"\x89PNG"));
        assert_eq!(Some(png), app.store.image_png(id).unwrap(), "which holds the pixels that were copied");
        assert_eq!(app.store.content(id).unwrap(), Some(image));
        assert_eq!(app.store.list().unwrap(), before);

        choose(&mut app, &ctx, PanelAction::SaveImage(id), Some(&dir.join("missing").join("a.png")));
        assert!(app.panel.status().unwrap().starts_with("Could not save the image"));

        // Deleted while the user was choosing a file.
        Store::open(&dir.join(crate::HISTORY_FILE)).unwrap().delete(id).unwrap();
        let late = dir.join("late.png");
        choose(&mut app, &ctx, PanelAction::SaveImage(id), Some(&late));
        assert_eq!(app.panel.status(), Some("Could not save the image: it is no longer in the history"));
        assert!(!late.exists());
        drop(app);
        let _ = std::fs::remove_dir_all(dir);
    }
}
