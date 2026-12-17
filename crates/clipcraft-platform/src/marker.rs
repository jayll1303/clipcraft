//! Per-platform change detection and privacy markers.
//!
//! Windows exposes a sequence number that changes with every clipboard write
//! and the formats password managers set to keep content out of history.
//! Elsewhere the content itself is hashed and no privacy marker is read.

pub enum Privacy {
    Allowed,
    /// Another app marked the content as not for clipboard history.
    Private,
    /// The clipboard is held by another app; try again on the next poll.
    Busy,
}

#[cfg(windows)]
mod imp {
    use super::Privacy;

    /// Formats whose presence means "do not record this".
    const EXCLUDE_FORMATS: [&str; 2] = ["ExcludeClipboardContentFromMonitorProcessing", "Clipboard Viewer Ignore"];
    /// Formats holding a DWORD that, when zero, means "keep out of history".
    /// `CanUploadToCloudClipboard` is left out: like Windows' own history,
    /// local-only ClipCraft may keep content that must not be synced.
    const ZERO_MEANS_EXCLUDE: [&str; 1] = ["CanIncludeInClipboardHistory"];

    pub fn current() -> Option<u64> {
        clipboard_win::raw::seq_num().map(|n| u64::from(n.get()))
    }

    pub fn privacy() -> Privacy {
        let Ok(_open) = clipboard_win::Clipboard::new_attempts(10) else { return Privacy::Busy };
        let available = |name: &str| clipboard_win::register_format(name).filter(|f| clipboard_win::is_format_avail(f.get()));
        if EXCLUDE_FORMATS.iter().any(|name| available(name).is_some()) {
            return Privacy::Private;
        }
        for name in ZERO_MEANS_EXCLUDE {
            if let Some(format) = available(name) {
                let mut value = Vec::new();
                if clipboard_win::raw::get_vec(format.get(), &mut value).is_ok() && value.iter().all(|b| *b == 0) {
                    return Privacy::Private;
                }
            }
        }
        Privacy::Allowed
    }
}

#[cfg(not(windows))]
mod imp {
    use std::hash::{DefaultHasher, Hash, Hasher};

    use super::Privacy;

    pub fn current() -> Option<u64> {
        let mut clipboard = arboard::Clipboard::new().ok()?;
        let mut hasher = DefaultHasher::new();
        if let Ok(text) = clipboard.get_text() {
            text.hash(&mut hasher);
        } else if let Ok(image) = clipboard.get_image() {
            image.bytes.hash(&mut hasher);
        }
        Some(hasher.finish())
    }

    pub fn privacy() -> Privacy {
        Privacy::Allowed
    }
}

pub use imp::{current, privacy};
