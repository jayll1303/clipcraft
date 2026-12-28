//! The system clipboard: noticing new content, skipping what other apps mark
//! as private, writing an entry back and pressing Ctrl+V in the target app.
//! Also whether ClipCraft starts when the user signs in.

use std::borrow::Cow;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, PoisonError};
use std::thread;
use std::time::Duration;

use clipcraft_core::{Captured, RgbaImage};

mod marker;
mod startup;

pub use startup::Startup;

/// How often the clipboard is checked for a change.
const POLL_INTERVAL: Duration = Duration::from_millis(300);
/// Text longer than this is not kept.
pub const MAX_TEXT_BYTES: usize = 1024 * 1024;
/// Images with more pixels than this are not kept.
pub const MAX_IMAGE_PIXELS: u64 = 64 * 1024 * 1024;

#[derive(Debug, thiserror::Error)]
pub enum PlatformError {
    #[error("clipboard: {0}")]
    Clipboard(#[from] arboard::Error),
    #[error("keyboard input: {0}")]
    Input(String),
}

pub type Result<T> = std::result::Result<T, PlatformError>;

/// Shared access to the system clipboard. Cloning shares the same state.
#[derive(Clone, Default)]
pub struct SystemClipboard {
    paused: Arc<AtomicBool>,
    /// Keep Chrome and Edge copies marked only as "not for history".
    include_browser_private: Arc<AtomicBool>,
    /// The change marker of the clipboard content last seen or written by
    /// ClipCraft; held while reading or writing so our own writes are never
    /// captured as new content.
    last_seen: Arc<Mutex<Option<u64>>>,
}

impl SystemClipboard {
    pub fn new() -> SystemClipboard {
        SystemClipboard::default()
    }

    pub fn is_paused(&self) -> bool {
        self.paused.load(Ordering::Relaxed)
    }

    /// While paused nothing is captured, and content copied meanwhile is not
    /// picked up on resume.
    pub fn set_paused(&self, paused: bool) {
        self.paused.store(paused, Ordering::Relaxed);
    }

    /// Whether Chrome and Edge copies marked only as "not for clipboard
    /// history" (private windows mark their copies so) are kept. Explicit
    /// exclusions, such as password managers set, are always honoured.
    pub fn set_include_browser_private(&self, include: bool) {
        self.include_browser_private.store(include, Ordering::Relaxed);
    }

    /// Calls `on_capture` from a background thread for each new clipboard
    /// content that may be kept, and whether it is marked private all the same;
    /// see [`SystemClipboard::set_include_browser_private`]. Content already on the clipboard
    /// at start is skipped.
    pub fn watch(&self, mut on_capture: impl FnMut(Captured, bool) + Send + 'static) {
        let this = self.clone();
        *this.lock_last_seen() = marker::current();
        thread::Builder::new()
            .name("clipcraft-watch".into())
            .spawn(move || {
                loop {
                    thread::sleep(POLL_INTERVAL);
                    if let Some((captured, private)) = this.poll() {
                        on_capture(captured, private);
                    }
                }
            })
            .expect("spawning the clipboard watcher thread");
    }

    fn lock_last_seen(&self) -> std::sync::MutexGuard<'_, Option<u64>> {
        self.last_seen.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn poll(&self) -> Option<(Captured, bool)> {
        let privacy = || marker::privacy(self.include_browser_private.load(Ordering::Relaxed));
        self.poll_from(marker::current, privacy, read_content)
    }

    /// `current` gives the clipboard's change marker, `privacy` and `read` look
    /// at what is on it.
    fn poll_from(
        &self,
        current: impl Fn() -> Option<u64>,
        privacy: impl FnOnce() -> marker::Privacy,
        read: impl FnOnce() -> Option<Captured>,
    ) -> Option<(Captured, bool)> {
        let mut last_seen = self.lock_last_seen();
        let seen = current()?;
        if *last_seen == Some(seen) {
            return None;
        }
        if self.is_paused() {
            *last_seen = Some(seen);
            return None;
        }
        let private = match privacy() {
            marker::Privacy::Busy => return None,
            marker::Privacy::Private => {
                *last_seen = Some(seen);
                return None;
            }
            marker::Privacy::Allowed => false,
            marker::Privacy::KeptPrivate => true,
        };
        let captured = read();
        // Something was copied meanwhile, perhaps marked private: what was read
        // may be that, so look at it afresh on the next poll.
        if current() != Some(seen) {
            return None;
        }
        *last_seen = Some(seen);
        Some((captured?, private))
    }

    /// Puts `content` on the clipboard without capturing it as new.
    pub fn write(&self, content: &Captured) -> Result<()> {
        let mut last_seen = self.lock_last_seen();
        let mut clipboard = arboard::Clipboard::new()?;
        match content {
            Captured::Text(text) => clipboard.set_text(text.as_str())?,
            Captured::Rich { text, html } => clipboard.set_html(html.as_str(), Some(text.as_str()))?,
            Captured::Image(image) => clipboard.set_image(arboard::ImageData {
                width: image.width as usize,
                height: image.height as usize,
                bytes: Cow::Borrowed(&image.rgba),
            })?,
        }
        *last_seen = marker::current();
        Ok(())
    }
}

fn read_content() -> Option<Captured> {
    let mut clipboard = arboard::Clipboard::new().ok()?;
    // Text wins when both are present: spreadsheet and document apps put a
    // picture of the selection next to its text.
    if let Ok(text) = clipboard.get_text()
        && !text.trim().is_empty()
    {
        if text.len() > MAX_TEXT_BYTES {
            return None;
        }
        // Formatting is kept, as Windows' clipboard history does, unless it
        // is too large to keep.
        return Some(match clipboard.get().html() {
            Ok(html) if !html.trim().is_empty() && html.len() <= MAX_TEXT_BYTES => Captured::Rich { text, html },
            _ => Captured::Text(text),
        });
    }
    let image = clipboard.get_image().ok()?;
    let pixels = image.width as u64 * image.height as u64;
    if pixels == 0 || pixels > MAX_IMAGE_PIXELS {
        return None;
    }
    Some(Captured::Image(RgbaImage {
        width: u32::try_from(image.width).ok()?,
        height: u32::try_from(image.height).ok()?,
        rgba: image.bytes.into_owned(),
    }))
}

/// Presses Ctrl+V (Cmd+V on macOS) in whichever app has keyboard focus.
pub fn send_paste_keystroke() -> Result<()> {
    use enigo::{Direction, Enigo, Key, Keyboard, Settings};
    let input_error = |e: &dyn std::fmt::Display| PlatformError::Input(e.to_string());
    let mut enigo = Enigo::new(&Settings::default()).map_err(|e| input_error(&e))?;
    let modifier = if cfg!(target_os = "macos") { Key::Meta } else { Key::Control };
    enigo.key(modifier, Direction::Press).map_err(|e| input_error(&e))?;
    let pressed = enigo.key(Key::Unicode('v'), Direction::Click);
    enigo.key(modifier, Direction::Release).map_err(|e| input_error(&e))?;
    pressed.map_err(|e| input_error(&e))
}

/// The mouse pointer in physical screen pixels, to open the window where the
/// user is working.
pub fn cursor_position() -> Option<(i32, i32)> {
    use enigo::{Enigo, Mouse, Settings};
    Enigo::new(&Settings::default()).ok()?.location().ok()
}

#[cfg(test)]
mod tests {
    use std::cell::Cell;

    use clipcraft_core::Captured;

    use super::SystemClipboard;
    use super::marker::Privacy;

    fn text(text: &str) -> Option<Captured> {
        Some(Captured::Text(text.into()))
    }

    #[test]
    fn a_private_copy_made_while_reading_is_not_kept() {
        let clipboard = SystemClipboard::new();
        let number = Cell::new(1);
        let current = || Some(number.get());
        let replaced = || {
            number.set(2);
            text("secret")
        };
        assert_eq!(clipboard.poll_from(current, || Privacy::Allowed, replaced), None);
        assert_eq!(clipboard.poll_from(current, || Privacy::Private, || panic!("read a private copy")), None);
        number.set(3);
        assert_eq!(clipboard.poll_from(current, || Privacy::KeptPrivate, || text("kept")), Some((text("kept").unwrap(), true)));
        assert_eq!(clipboard.poll_from(current, || Privacy::Allowed, || panic!("read twice")), None);
    }

    #[test]
    fn an_ordinary_copy_made_while_reading_is_kept_on_the_next_poll() {
        let clipboard = SystemClipboard::new();
        let number = Cell::new(1);
        let current = || Some(number.get());
        let replaced = || {
            number.set(2);
            text("old")
        };
        assert_eq!(clipboard.poll_from(current, || Privacy::Allowed, replaced), None);
        assert_eq!(clipboard.poll_from(current, || Privacy::Allowed, || text("new")), Some((text("new").unwrap(), false)));
    }
}
