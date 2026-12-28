//! What ClipCraft captures from the clipboard and keeps in its history.

use crate::action::TextAction;
use crate::color::{self, ColorFormat, Rgba};

/// An image as 8-bit RGBA rows, top to bottom.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RgbaImage {
    pub width: u32,
    pub height: u32,
    pub rgba: Vec<u8>,
}

/// Clipboard content as read from, or written to, the system clipboard.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Captured {
    Text(String),
    /// Formatted text: the HTML fragment and its plain-text version.
    Rich { text: String, html: String },
    Image(RgbaImage),
}

/// How an entry goes on the clipboard when it is pasted. The stored entry
/// stays as it was copied.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PasteAs {
    Original,
    /// Without formatting.
    PlainText,
    /// A colour rewritten in another notation, without formatting.
    Color(ColorFormat),
    /// A link or JSON changed by an action, without formatting.
    Changed(TextAction),
}

impl Captured {
    /// Identifies identical content, so copying it again bumps the existing
    /// entry instead of adding a duplicate.
    /// Formatted and plain copies of the same text are one entry; the
    /// latest copy decides whether it keeps its formatting.
    pub fn content_hash(&self) -> [u8; 32] {
        let mut hasher = blake3::Hasher::new();
        match self {
            Captured::Text(text) | Captured::Rich { text, .. } => {
                hasher.update(b"text\0");
                hasher.update(text.as_bytes());
            }
            Captured::Image(image) => {
                hasher.update(b"image\0");
                hasher.update(&image.width.to_le_bytes());
                hasher.update(&image.height.to_le_bytes());
                hasher.update(&image.rgba);
            }
        }
        *hasher.finalize().as_bytes()
    }

    pub fn kind(&self) -> EntryKind {
        match self {
            Captured::Text(text) | Captured::Rich { text, .. } if color::parse(text).is_some() => EntryKind::Color,
            Captured::Text(_) | Captured::Rich { .. } => EntryKind::Text,
            Captured::Image(_) => EntryKind::Image,
        }
    }

    /// The same content without formatting, for "Paste as text".
    pub fn into_plain(self) -> Captured {
        match self {
            Captured::Rich { text, .. } => Captured::Text(text),
            other => other,
        }
    }

    /// What to put on the clipboard for `paste_as`. Text it does not fit, such
    /// as a colour format for text that is not a colour, stays as it is.
    pub fn into_pasted(self, paste_as: PasteAs) -> Captured {
        match (paste_as, &self) {
            (PasteAs::Original, _) => self,
            (PasteAs::PlainText, _) => self.into_plain(),
            (PasteAs::Color(format), Captured::Text(text) | Captured::Rich { text, .. }) => {
                color::parse(text).map_or(self, |color| Captured::Text(color.to_format(format)))
            }
            (PasteAs::Changed(action), Captured::Text(text) | Captured::Rich { text, .. }) => {
                action.apply(text).map_or(self, Captured::Text)
            }
            (PasteAs::Color(_) | PasteAs::Changed(_), Captured::Image(_)) => self,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EntryKind {
    Text,
    Color,
    Image,
}

impl EntryKind {
    pub fn code(self) -> i64 {
        match self {
            EntryKind::Text => 0,
            EntryKind::Color => 1,
            EntryKind::Image => 2,
        }
    }

    pub fn from_code(code: i64) -> Option<Self> {
        match code {
            0 => Some(EntryKind::Text),
            1 => Some(EntryKind::Color),
            2 => Some(EntryKind::Image),
            _ => None,
        }
    }
}

/// Size of a stored image, kept with the entry so the list never has to load
/// image data.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ImageMeta {
    pub width: u32,
    pub height: u32,
    /// Bytes of the stored PNG.
    pub bytes: u64,
}

/// One item of the history, without image data.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Entry {
    pub id: i64,
    pub kind: EntryKind,
    /// The copied text; empty for images.
    pub text: String,
    pub label: Option<String>,
    pub pinned: bool,
    /// Unix seconds when first captured.
    pub created_at: i64,
    /// Unix seconds when last captured or pasted; the list is newest first.
    pub used_at: i64,
    pub image: Option<ImageMeta>,
    /// The text was copied with formatting (HTML), so it can also be pasted
    /// as plain text.
    pub rich: bool,
    /// The words read in an image, as [`crate::fold`] leaves them. Only for
    /// search.
    pub image_text: String,
}

impl Entry {
    /// The actions that fit what the entry holds. Tries each of them, which
    /// takes a while for long JSON.
    pub fn actions(&self) -> impl Iterator<Item = TextAction> {
        let text = (self.kind == EntryKind::Text).then_some(self.text.as_str());
        TextAction::ALL.into_iter().filter(move |action| text.is_some_and(|text| action.fits(text)))
    }

    pub fn color(&self) -> Option<Rgba> {
        match self.kind {
            EntryKind::Color => color::parse(&self.text),
            _ => None,
        }
    }

    /// The text search runs against: label, content, and for images their
    /// size so "1920" finds a 1920 × 1080 picture.
    pub fn search_text(&self) -> String {
        let mut text = self.label.clone().unwrap_or_default();
        text.push('\n');
        match (&self.image, self.color()) {
            (Some(image), _) => {
                text.push_str(&format!("image {}x{} {} × {}", image.width, image.height, image.width, image.height));
            }
            (None, Some(color)) => {
                text.push_str(&self.text);
                text.push('\n');
                text.push_str(&color.to_hex());
                text.push(' ');
                text.push_str(&color.to_rgb_string());
            }
            (None, None) => text.push_str(&self.text),
        }
        text.to_lowercase()
    }

    /// The first non-empty line of the text, cut to `max_chars`.
    pub fn preview_line(&self, max_chars: usize) -> String {
        let line = self.text.lines().map(str::trim).find(|l| !l.is_empty()).unwrap_or("");
        let mut preview: String = line.chars().take(max_chars).collect();
        if line.chars().count() > max_chars || self.text.trim().lines().nth(1).is_some() {
            preview.push('…');
        }
        preview
    }
}

#[cfg(test)]
mod tests {
    use super::{Captured, ColorFormat, Entry, EntryKind, ImageMeta, PasteAs, RgbaImage};

    fn text_entry(text: &str) -> Entry {
        Entry {
            id: 1,
            kind: Captured::Text(text.to_owned()).kind(),
            text: text.to_owned(),
            label: None,
            pinned: false,
            created_at: 0,
            used_at: 0,
            image: None,
            rich: false,
            image_text: String::new(),
        }
    }

    #[test]
    fn classifies_colour_text() {
        assert_eq!(Captured::Text("#FF6842".into()).kind(), EntryKind::Color);
        assert_eq!(Captured::Text("hello".into()).kind(), EntryKind::Text);
        let image = RgbaImage { width: 1, height: 1, rgba: vec![0; 4] };
        assert_eq!(Captured::Image(image).kind(), EntryKind::Image);
    }

    #[test]
    fn hash_separates_kinds_and_content() {
        let a = Captured::Text("a".into()).content_hash();
        assert_eq!(a, Captured::Text("a".into()).content_hash());
        assert_ne!(a, Captured::Text("b".into()).content_hash());
        let wide = RgbaImage { width: 2, height: 1, rgba: vec![0; 8] };
        let tall = RgbaImage { width: 1, height: 2, rgba: vec![0; 8] };
        assert_ne!(Captured::Image(wide).content_hash(), Captured::Image(tall).content_hash());
        let rich = Captured::Rich { text: "a".into(), html: "<b>a</b>".into() };
        assert_eq!(rich.content_hash(), a);
    }

    #[test]
    fn rich_text_pastes_as_plain_text() {
        let rich = Captured::Rich { text: "#FF6842".into(), html: "<b>#FF6842</b>".into() };
        assert_eq!(rich.kind(), EntryKind::Color);
        assert_eq!(rich.into_plain(), Captured::Text("#FF6842".into()));
    }

    #[test]
    fn a_colour_pastes_in_the_chosen_format() {
        let text = |text: &str| Captured::Text(text.into());
        let rich = Captured::Rich { text: " #ff684280 ".into(), html: "<b>#ff684280</b>".into() };
        assert_eq!(rich.clone().into_pasted(PasteAs::Original), rich);
        assert_eq!(rich.clone().into_pasted(PasteAs::PlainText), text(" #ff684280 "));
        let pasted = |format| rich.clone().into_pasted(PasteAs::Color(format));
        assert_eq!(pasted(ColorFormat::Hex), text("#FF684280"));
        assert_eq!(pasted(ColorFormat::Rgb), text("rgba(255, 104, 66, 0.5)"));
        assert_eq!(pasted(ColorFormat::Hsl), text("hsla(12, 100%, 63%, 0.5)"));
        assert_eq!(text("hello").into_pasted(PasteAs::Color(ColorFormat::Hex)), text("hello"));
    }

    #[test]
    fn search_text_covers_colour_notations_and_image_size() {
        let color = text_entry("rgb(255, 104, 66)");
        assert!(color.search_text().contains("#ff6842"));
        let mut image = text_entry("");
        image.kind = EntryKind::Image;
        image.image = Some(ImageMeta { width: 1920, height: 1080, bytes: 10 });
        image.label = Some("Mountain".into());
        let text = image.search_text();
        assert!(text.contains("mountain") && text.contains("1920x1080"));
    }

    #[test]
    fn preview_takes_first_line() {
        assert_eq!(text_entry("\n  first line \nsecond").preview_line(40), "first line…");
        assert_eq!(text_entry("abcdef").preview_line(3), "abc…");
        assert_eq!(text_entry("abc").preview_line(3), "abc");
    }
}
