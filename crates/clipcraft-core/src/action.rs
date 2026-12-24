//! Actions that fit what a text entry holds: a link or JSON. They work on the
//! text alone, without the network, and return new text; the entry stays as it
//! was copied.

use serde_json::value::RawValue;

use crate::{TextFlavor, text_flavor};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TextAction {
    /// A link without the parameters that only track who opens it.
    CleanLink,
    MarkdownLink,
    FormatJson,
    MinifyJson,
}

impl TextAction {
    pub const ALL: [TextAction; 4] =
        [TextAction::CleanLink, TextAction::MarkdownLink, TextAction::FormatJson, TextAction::MinifyJson];

    /// The menu item.
    pub fn title(self) -> &'static str {
        match self {
            TextAction::CleanLink => "Paste without tracking",
            TextAction::MarkdownLink => "Paste as Markdown link",
            TextAction::FormatJson => "Paste formatted JSON",
            TextAction::MinifyJson => "Paste minified JSON",
        }
    }

    /// The new text, or `None` if the action does not fit `text`.
    pub fn apply(self, text: &str) -> Option<String> {
        let text = text.trim();
        match self {
            TextAction::CleanLink => without_tracking(text).filter(|clean| clean != text),
            TextAction::MarkdownLink => markdown_link(text),
            TextAction::FormatJson => rewrite_json(text, true),
            TextAction::MinifyJson => rewrite_json(text, false),
        }
    }

    /// Whether the action fits `text`. JSON that already looks that way still
    /// offers both.
    pub fn fits(self, text: &str) -> bool {
        self.apply(text).is_some()
    }
}

/// Parameters added by advertising, mailing and sharing tools.
const TRACKING: [&str; 42] = [
    "fbclid", "gclid", "gclsrc", "dclid", "gbraid", "wbraid", "gad_source", "gad_campaignid", "srsltid", "_gl", "msclkid",
    "yclid", "ysclid", "_openstat", "twclid", "ttclid", "li_fat_id", "igsh", "igshid", "epik", "rb_clickid", "mc_cid",
    "mc_eid", "_hsenc", "_hsmi", "__hssc", "__hstc", "__hsfp", "hsctatracking", "mkt_tok", "vero_id", "vero_conv",
    "oly_anon_id", "oly_enc_id", "wickedid", "ml_subscriber", "ml_subscriber_hash", "_branch_match_id", "_kx", "irclickid",
    "s_kwcid", "ef_id",
];
/// Sites whose `si` parameter tells who shared the link. Elsewhere it may mean
/// anything.
const SHARE_ID_SITES: [&str; 3] = ["youtube.com", "youtu.be", "spotify.com"];

fn is_web_link(text: &str) -> bool {
    text_flavor(text) == TextFlavor::Link && !starts_with_ignoring_case(text, "mailto:")
}

fn starts_with_ignoring_case(text: &str, start: &str) -> bool {
    text.get(..start.len()).is_some_and(|s| s.eq_ignore_ascii_case(start))
}

fn has_scheme(link: &str) -> bool {
    starts_with_ignoring_case(link, "http://") || starts_with_ignoring_case(link, "https://")
}

/// The part after `https://`.
fn address(link: &str) -> &str {
    if has_scheme(link) { link.split_once("//").map_or(link, |(_, rest)| rest) } else { link }
}

/// Leaves every other character of the link as it is, the order and spelling of
/// the remaining parameters included.
fn without_tracking(link: &str) -> Option<String> {
    if !is_web_link(link) {
        return None;
    }
    let (before, fragment) = link.find('#').map_or((link, ""), |at| link.split_at(at));
    let Some((page, query)) = before.split_once('?') else { return Some(link.to_owned()) };
    let authority = address(page).split('/').next().unwrap_or_default();
    let host = authority.rsplit('@').next().unwrap_or_default().split(':').next().unwrap_or_default().to_ascii_lowercase();
    let has_share_id =
        SHARE_ID_SITES.iter().any(|site| host.strip_suffix(site).is_some_and(|sub| sub.is_empty() || sub.ends_with('.')));
    let tracks = |parameter: &&str| {
        let name = parameter.split('=').next().unwrap_or_default().to_ascii_lowercase();
        name.starts_with("utm_") || TRACKING.contains(&name.as_str()) || (has_share_id && name == "si")
    };
    if !query.split('&').any(|parameter| tracks(&parameter)) {
        return Some(link.to_owned());
    }
    let kept = query.split('&').filter(|parameter| !tracks(parameter)).collect::<Vec<_>>().join("&");
    let mark = if kept.is_empty() { "" } else { "?" };
    Some(format!("{page}{mark}{kept}{fragment}"))
}

/// `[example.com/page](https://example.com/page)`: the page's title is not
/// known without asking the site.
fn markdown_link(link: &str) -> Option<String> {
    if !is_web_link(link) {
        return None;
    }
    let scheme = if has_scheme(link) { "" } else { "https://" };
    let shown = address(link);
    let shown = shown.strip_suffix('/').unwrap_or(shown);
    Some(format!("[{}]({scheme}{})", escape(shown, r"\`*_[]<>~"), escape(link, r"\()<>")))
}

/// Escapes the `special` characters, and each `&` that Markdown would read as
/// the start of a character reference such as `&amp;`.
fn escape(text: &str, special: &str) -> String {
    let mut escaped = String::with_capacity(text.len());
    for (at, c) in text.char_indices() {
        let is_reference = || {
            let name = text[at + 1..].split(';').next().unwrap_or_default();
            let ends = text[at + 1..].len() > name.len();
            ends && !name.is_empty() && name.chars().all(|c| c.is_ascii_alphanumeric() || c == '#')
        };
        if special.contains(c) || (c == '&' && is_reference()) {
            escaped.push('\\');
        }
        escaped.push(c);
    }
    escaped
}

/// Deeper JSON is left alone: its indentation alone could fill the memory.
const MAX_DEPTH: usize = 128;

/// Changes only the space between the parts of a JSON object or array, so
/// numbers, escapes, repeated keys and the order of keys stay as copied.
fn rewrite_json(text: &str, indent: bool) -> Option<String> {
    if !text.starts_with(['{', '[']) || serde_json::from_str::<&RawValue>(text).is_err() {
        return None;
    }
    let mut out = String::with_capacity(text.len());
    let new_line = |out: &mut String, depth: usize| {
        if indent {
            out.push('\n');
            out.extend(std::iter::repeat_n("  ", depth));
        }
    };
    let (mut depth, mut in_string, mut escaped) = (0, false, false);
    // Whether the last part opened an object or array, which may stay empty.
    let mut just_opened = false;
    for c in text.chars() {
        if in_string {
            out.push(c);
            in_string = escaped || c != '"';
            escaped = !escaped && c == '\\';
            continue;
        }
        if c.is_ascii_whitespace() {
            continue;
        }
        let closes = matches!(c, '}' | ']');
        depth -= usize::from(closes);
        // An empty object or array stays on one line.
        if closes != just_opened {
            new_line(&mut out, depth);
        }
        out.push(c);
        just_opened = matches!(c, '{' | '[');
        depth += usize::from(just_opened);
        if depth > MAX_DEPTH {
            return None;
        }
        match c {
            '"' => in_string = true,
            ',' => new_line(&mut out, depth),
            ':' if indent => out.push(' '),
            _ => {}
        }
    }
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::TextAction;

    fn clean(link: &str) -> Option<String> {
        TextAction::CleanLink.apply(link)
    }

    #[test]
    fn tracking_parameters_go_and_everything_else_stays() {
        for (link, wanted) in [
            ("https://a.com/p?utm_source=x&id=7&UTM_Medium=y&fbclid=z#part", "https://a.com/p?id=7#part"),
            ("https://a.com/p?gclid=1", "https://a.com/p"),
            ("https://a.com/?q=a%20b&&x&mc_eid=1", "https://a.com/?q=a%20b&&x"),
            ("a.com/p?utm_id=1&b=2", "a.com/p?b=2"),
            (" https://youtu.be/abc?si=who&t=42 ", "https://youtu.be/abc?t=42"),
            ("https://www.youtube.com:443/watch?v=1&si=who", "https://www.youtube.com:443/watch?v=1"),
            ("https://user@youtu.be/a?si=1", "https://user@youtu.be/a"),
            ("https://open.spotify.com/track/1?si=who", "https://open.spotify.com/track/1"),
        ] {
            assert_eq!(clean(link).as_deref(), Some(wanted), "{link}");
        }
    }

    #[test]
    fn links_without_tracking_do_not_offer_to_remove_it() {
        for text in [
            "https://a.com/p?id=7",
            "https://a.com/p",
            "https://a.com/search?q=utm_source&si=2",
            "https://notyoutube.com/?si=1",
            "https://a.com/#/page?utm_source=x",
            "mailto:a@b.co?utm_source=x",
            "see https://a.com?utm_source=x",
            "",
        ] {
            assert_eq!(clean(text), None, "{text}");
        }
    }

    #[test]
    fn links_become_markdown_that_reads_back_as_the_same_link() {
        for (link, wanted) in [
            ("https://egui.rs/", "[egui.rs](https://egui.rs/)"),
            ("github.com/a/b_c", r"[github.com/a/b\_c](https://github.com/a/b_c)"),
            ("https://en.wikipedia.org/wiki/Rust_(film)", r"[en.wikipedia.org/wiki/Rust\_(film)](https://en.wikipedia.org/wiki/Rust_\(film\))"),
            ("https://a.com/?a=1&b=2", "[a.com/?a=1&b=2](https://a.com/?a=1&b=2)"),
            ("https://a.com/?a=1&amp;b=2", r"[a.com/?a=1\&amp;b=2](https://a.com/?a=1\&amp;b=2)"),
            ("HTTP://a.com/[x]", r"[a.com/\[x\]](HTTP://a.com/[x])"),
        ] {
            assert_eq!(TextAction::MarkdownLink.apply(link).as_deref(), Some(wanted));
        }
        for text in ["hello", "mailto:a@b.co", "notes.txt"] {
            assert_eq!(TextAction::MarkdownLink.apply(text), None, "{text}");
        }
    }

    #[test]
    fn json_changes_only_the_space_between_its_parts() {
        let copied = r#" {"b": 1.0, "a":[1e400,-0, {} ,[ ] ],"a" : "x, {\"y\": 1}\\",
            "big":12345678901234567890123, "n":null} "#;
        let formatted = r#"{
  "b": 1.0,
  "a": [
    1e400,
    -0,
    {},
    []
  ],
  "a": "x, {\"y\": 1}\\",
  "big": 12345678901234567890123,
  "n": null
}"#;
        let minified = r#"{"b":1.0,"a":[1e400,-0,{},[]],"a":"x, {\"y\": 1}\\","big":12345678901234567890123,"n":null}"#;
        for text in [copied, formatted, minified] {
            assert_eq!(TextAction::FormatJson.apply(text).as_deref(), Some(formatted));
            assert_eq!(TextAction::MinifyJson.apply(text).as_deref(), Some(minified));
        }
    }

    #[test]
    fn only_json_objects_and_arrays_offer_json_actions() {
        for text in ["12", "\"text\"", "true", "{a: 1}", "[1, 2", "{} {}", "[1,]", "{ let x = 1; }", ""] {
            assert!(!TextAction::ALL.iter().any(|action| action.fits(text)), "{text}");
        }
        let nested = |depth: usize| "[".repeat(depth) + &"]".repeat(depth);
        assert!(TextAction::FormatJson.fits(&nested(128)));
        assert!(!TextAction::FormatJson.fits(&nested(100_000)), "too deep to indent");
    }
}
