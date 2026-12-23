//! Platform-free building blocks of ClipCraft: what a clipboard entry is, how
//! colour strings are recognised, how the history is searched and which
//! entries the retention policy removes, and the paste stack.

pub mod color;
pub mod entry;
pub mod filter;
pub mod flavor;
pub mod retention;
pub mod settings;
pub mod stack;
pub mod startup;

pub use color::{ColorFormat, Rgba};
pub use entry::{Captured, Entry, EntryKind, ImageMeta, PasteAs, RgbaImage};
pub use filter::{Tab, filter_entries};
pub use flavor::{TextFlavor, text_flavor};
pub use retention::{PruneCandidate, Retention};
pub use settings::{MAX_LABEL_CHARS, Settings, limit_label};
pub use stack::PasteStack;
pub use startup::StartupState;
