//! Windows' own dialogs for choosing a file.

use std::path::PathBuf;

/// What the user is asked for.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FileRequest {
    /// Where to write a backup; holds the suggested name.
    SaveBackup(String),
    /// Which backup to read.
    OpenBackup,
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
    }
}
