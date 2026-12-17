//! What kind of text an entry holds, so the list can show a link, code or
//! prose icon and set code in a monospace font.

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TextFlavor {
    Link,
    Code,
    Plain,
}

/// Command names that, followed by a space, start a shell command.
/// Words that double as English ("go", "make") are left out.
const COMMANDS: [&str; 20] = [
    "git", "npm", "npx", "pnpm", "yarn", "cargo", "rustup", "cd", "ls", "docker", "kubectl", "python", "python3",
    "pip", "sudo", "curl", "wget", "ssh", "node", "winget",
];
/// Words that open a line of source code.
const CODE_STARTS: [&str; 7] = ["fn ", "pub fn ", "def ", "function ", "#include", "SELECT ", "import "];
/// Keywords that are also English words: code only with a code symbol on
/// the same line, so "let me know" stays prose.
const KEYWORD_STARTS: [&str; 6] = ["const ", "let ", "use ", "from ", "class ", "async "];

pub fn text_flavor(text: &str) -> TextFlavor {
    let trimmed = text.trim();
    if is_link(trimmed) {
        return TextFlavor::Link;
    }
    if is_code(trimmed) {
        return TextFlavor::Code;
    }
    TextFlavor::Plain
}

fn is_link(text: &str) -> bool {
    if text.is_empty() || text.chars().any(char::is_whitespace) {
        return false;
    }
    let lower = text.to_ascii_lowercase();
    if ["http://", "https://", "www.", "mailto:"].iter().any(|p| lower.starts_with(p)) {
        return true;
    }
    // "github.com/owner/repo": a dotted host with a letters-only top-level
    // domain, then a path. Bare "a.b" is too often a file name.
    let Some((host, _path)) = text.split_once('/') else { return false };
    let Some((name, tld)) = host.rsplit_once('.') else { return false };
    !name.is_empty() && tld.len() >= 2 && tld.chars().all(|c| c.is_ascii_alphabetic())
}

fn is_code(text: &str) -> bool {
    let first = text.lines().next().unwrap_or("").trim_start();
    if first.starts_with("$ ") || first.starts_with("> ") {
        return true;
    }
    let command = first.split_whitespace().next().unwrap_or("");
    if first.contains(' ') && COMMANDS.contains(&command) {
        return true;
    }
    if CODE_STARTS.iter().any(|start| first.starts_with(start)) {
        return true;
    }
    let has_symbol = ['=', ';', '(', '{'].iter().any(|c| first.contains(*c)) || first.contains("::");
    if has_symbol && KEYWORD_STARTS.iter().any(|start| first.starts_with(start)) {
        return true;
    }
    let symbols = ["();", "=>", "::", "{", "};", "!=", "=="];
    let lines = text.lines().count();
    let symbolic = text.lines().filter(|line| symbols.iter().any(|s| line.contains(s))).count();
    symbolic > 0 && (lines == 1 || symbolic * 3 >= lines)
}

#[cfg(test)]
mod tests {
    use super::{TextFlavor, text_flavor};

    #[test]
    fn recognises_links() {
        for text in ["https://unikorn.vn/t/winv", "github.com/jayll1303/WindowsClipboardMods", "www.example.com", " mailto:a@b.co "] {
            assert_eq!(text_flavor(text), TextFlavor::Link, "{text:?}");
        }
        for text in ["/home/prod/voicebot/datasets", "notes.txt", "C:\\Users\\a", "see https://x.y now", "v1.2/3"] {
            assert_ne!(text_flavor(text), TextFlavor::Link, "{text:?}");
        }
    }

    #[test]
    fn recognises_code() {
        for text in [
            "git checkout -b feature/search",
            "$ cargo test",
            "fn main() {\n    println!(\"hi\");\n}",
            "const x = () => 1;",
            "SELECT * FROM entries",
        ] {
            assert_eq!(text_flavor(text), TextFlavor::Code, "{text:?}");
        }
    }

    #[test]
    fn prose_stays_plain() {
        for text in ["Let's meet at 10 tomorrow.", "dựng dataset eval", "go home early", "Cinematic lighting, soft shadow", "let me know", "use this one"] {
            assert_eq!(text_flavor(text), TextFlavor::Plain, "{text:?}");
        }
    }
}
