//! Platform-free building blocks of ClipCraft: what a clipboard entry is, how
//! its text can be changed when it is pasted, how colour strings are
//! recognised, how the history is searched and which entries the retention
//! policy removes, what restoring a backup changes, the paste stack and the
//! shortcuts.

pub mod action;
pub mod collection;
pub mod color;
pub mod entry;
pub mod filter;
pub mod flavor;
pub mod palette;
pub mod restore;
pub mod retention;
pub mod settings;
pub mod shortcut;
pub mod stack;
pub mod startup;

pub use action::TextAction;
pub use collection::Collection;
pub use color::{ColorFormat, Rgba};
pub use entry::{Captured, Entry, EntryKind, ImageMeta, PasteAs, RgbaImage};
pub use filter::{Tab, filter_entries, fold};
pub use flavor::{TextFlavor, text_flavor};
pub use palette::PaletteFormat;
pub use restore::{CollectionState, EntryState, HistoryState, RestoreChange, RestorePlan, RestoreSummary, plan_restore};
pub use retention::{PruneCandidate, Retention};
pub use settings::{MAX_LABEL_CHARS, Settings, limit_label};
pub use shortcut::{Shortcut, ShortcutAction, WIN_V_REFUSED};
pub use stack::PasteStack;
pub use startup::StartupState;
