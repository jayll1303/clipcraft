//! Per-platform change detection and privacy markers.
//!
//! Windows exposes a sequence number that changes with every clipboard write
//! and the formats password managers set to keep content out of history.
//! Elsewhere the content itself is hashed and no privacy marker is read.

pub enum Privacy {
    Allowed,
    /// Another app marked the content as private, but the user keeps such copies.
    KeptPrivate,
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
    /// Formats Chromium (Chrome, Edge) writes with copies from web pages.
    const CHROMIUM_FORMAT_PREFIXES: [&str; 2] = ["Chromium internal source", "Chromium Web Custom MIME Data Format"];

    pub fn current() -> Option<u64> {
        clipboard_win::raw::seq_num().map(|n| u64::from(n.get()))
    }

    /// With `include_browser_private`, a Chromium copy whose only marker is
    /// "not for clipboard history" is kept as private; explicit exclusions still win.
    pub fn privacy(include_browser_private: bool) -> Privacy {
        let Ok(_open) = clipboard_win::Clipboard::new_attempts(10) else { return Privacy::Busy };
        let available = |name: &str| clipboard_win::register_format(name).filter(|f| clipboard_win::is_format_avail(f.get()));
        if EXCLUDE_FORMATS.iter().any(|name| available(name).is_some()) {
            return Privacy::Private;
        }
        let names = || clipboard_win::raw::EnumFormats::new().filter_map(clipboard_win::raw::format_name_big);
        super::decide(
            ZERO_MEANS_EXCLUDE.iter().any(|name| {
                available(name).is_some_and(|format| {
                    let mut value = Vec::new();
                    clipboard_win::raw::get_vec(format.get(), &mut value).is_ok() && value.iter().all(|b| *b == 0)
                })
            }),
            include_browser_private && super::is_chromium(names(), &CHROMIUM_FORMAT_PREFIXES),
        )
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

    pub fn privacy(_include_browser_private: bool) -> Privacy {
        Privacy::Allowed
    }
}

pub use imp::{current, privacy};

/// Content marked "not for history" stays out unless it came from Chromium
/// and the user opted in to such copies.
#[cfg_attr(not(windows), allow(dead_code))]
fn decide(not_for_history: bool, opted_in_chromium: bool) -> Privacy {
    match (not_for_history, opted_in_chromium) {
        (false, _) => Privacy::Allowed,
        (true, true) => Privacy::KeptPrivate,
        (true, false) => Privacy::Private,
    }
}

/// Whether any clipboard format name shows a Chromium copy.
#[cfg_attr(not(windows), allow(dead_code))]
fn is_chromium(mut names: impl Iterator<Item = String>, prefixes: &[&str]) -> bool {
    names.any(|name| prefixes.iter().any(|prefix| name.starts_with(prefix)))
}

#[cfg(test)]
mod tests {
    use super::{Privacy, decide, is_chromium};

    const PREFIXES: [&str; 2] = ["Chromium internal source", "Chromium Web Custom MIME Data Format"];

    #[test]
    fn only_opted_in_chromium_copies_pass_the_history_marker() {
        assert!(matches!(decide(false, false), Privacy::Allowed));
        assert!(matches!(decide(true, false), Privacy::Private));
        assert!(matches!(decide(true, true), Privacy::KeptPrivate));
    }

    #[test]
    fn recognises_chromium_formats() {
        let names = |list: &[&str]| list.iter().map(|s| (*s).to_owned()).collect::<Vec<_>>().into_iter();
        assert!(is_chromium(names(&["HTML Format", "Chromium internal source URL"]), &PREFIXES));
        assert!(is_chromium(names(&["Chromium internal source RFH token"]), &PREFIXES));
        assert!(!is_chromium(names(&["HTML Format", "CanIncludeInClipboardHistory"]), &PREFIXES));
    }
}
