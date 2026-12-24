//! The colours of a collection written for a style sheet or Tailwind.

use std::collections::HashSet;

use unicode_normalization::UnicodeNormalization;
use unicode_normalization::char::is_combining_mark;

use crate::{ColorFormat, Entry};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PaletteFormat {
    Css,
    /// `@theme` variables, for a style sheet.
    Tailwind4,
    /// `tailwind.config.js`.
    Tailwind3,
}

impl PaletteFormat {
    pub const ALL: [PaletteFormat; 3] = [PaletteFormat::Css, PaletteFormat::Tailwind4, PaletteFormat::Tailwind3];

    /// "Copy as …"
    pub fn name(self) -> &'static str {
        match self {
            PaletteFormat::Css => "CSS variables",
            PaletteFormat::Tailwind4 => "Tailwind v4 theme",
            PaletteFormat::Tailwind3 => "Tailwind v3 config",
        }
    }

    /// The colours among `entries`, in their order; `None` if there are none.
    pub fn export<'a>(self, entries: impl IntoIterator<Item = &'a Entry>) -> Option<String> {
        let colors = named_colors(entries);
        if colors.is_empty() {
            return None;
        }
        let lines = |before: &str, between: &str, after: &str| -> String {
            colors.iter().map(|(name, hex)| format!("{before}{name}{between}{hex}{after}\n")).collect()
        };
        Some(match self {
            PaletteFormat::Css => format!(":root {{\n{}}}\n", lines("  --", ": ", ";")),
            PaletteFormat::Tailwind4 => format!("@theme {{\n{}}}\n", lines("  --color-", ": ", ";")),
            // As `DEFAULT`, a colour named `red` joins Tailwind's own reds. As a
            // plain value it would replace them all.
            PaletteFormat::Tailwind3 => format!(
                "/** @type {{import('tailwindcss').Config}} */\nmodule.exports = {{\n  theme: {{\n    extend: {{\n      \
                 colors: {{\n{}      }},\n    }},\n  }},\n}};\n",
                lines("        '", "': { DEFAULT: '", "' },")
            ),
        })
    }
}

/// Each colour as HEX with a name of its own: its label, or its place.
fn named_colors<'a>(entries: impl IntoIterator<Item = &'a Entry>) -> Vec<(String, String)> {
    let mut used = HashSet::new();
    let colors = entries.into_iter().filter_map(|entry| Some((entry, entry.color()?)));
    colors
        .enumerate()
        .map(|(index, (entry, color))| {
            let label = entry.label.as_deref().map(slug).filter(|name| !name.is_empty());
            let base = label.unwrap_or_else(|| format!("color-{}", index + 1));
            let numbered = (2..).map(|number| format!("{base}-{number}"));
            let name = std::iter::once(base.clone()).chain(numbered).find(|name| !used.contains(name)).unwrap_or_default();
            used.insert(name.clone());
            (name, color.to_format(ColorFormat::Hex))
        })
        .collect()
}

/// "Đỏ đậm (nền)" as `do-dam-nen`: plain letters and digits only, as class
/// names need them.
fn slug(label: &str) -> String {
    let plain = label.nfd().filter(|c| !is_combining_mark(*c)).flat_map(char::to_lowercase);
    let plain: String = plain.map(|c| if c == 'đ' { 'd' } else { c }).collect();
    plain.split(|c: char| !c.is_ascii_alphanumeric()).filter(|part| !part.is_empty()).collect::<Vec<_>>().join("-")
}

#[cfg(test)]
mod tests {
    use super::{PaletteFormat, slug};
    use crate::{Captured, Entry};

    fn entry(text: &str, label: Option<&str>) -> Entry {
        Entry {
            id: 0,
            kind: Captured::Text(text.into()).kind(),
            text: text.into(),
            label: label.map(Into::into),
            pinned: false,
            created_at: 0,
            used_at: 0,
            image: None,
            rich: false,
        }
    }

    #[test]
    fn a_palette_exports_in_every_format() {
        let entries =
            [entry("#ff6842", Some("Brand")), entry("not a colour", Some("Note")), entry("rgba(43, 45, 66, 0.5)", None)];
        let export = |format: PaletteFormat| format.export(&entries).unwrap();
        assert_eq!(export(PaletteFormat::Css), ":root {\n  --brand: #FF6842;\n  --color-2: #2B2D4280;\n}\n");
        assert_eq!(
            export(PaletteFormat::Tailwind4),
            "@theme {\n  --color-brand: #FF6842;\n  --color-color-2: #2B2D4280;\n}\n"
        );
        assert_eq!(
            export(PaletteFormat::Tailwind3),
            "/** @type {import('tailwindcss').Config} */
module.exports = {
  theme: {
    extend: {
      colors: {
        'brand': { DEFAULT: '#FF6842' },
        'color-2': { DEFAULT: '#2B2D4280' },
      },
    },
  },
};
"
        );
        for format in PaletteFormat::ALL {
            assert_eq!(format.export(&entries[1..2]), None, "no colours");
        }
    }

    #[test]
    fn every_colour_gets_a_name_of_its_own() {
        let labels = [Some("Red"), Some("red!"), Some("Red 2"), Some("???"), None, Some("color 5")];
        let entries = labels.map(|label| entry("#FF0000", label));
        let css = PaletteFormat::Css.export(&entries).unwrap();
        let names: Vec<&str> = css.lines().filter_map(|line| line.trim().strip_suffix(": #FF0000;")).collect();
        assert_eq!(names, ["--red", "--red-2", "--red-2-2", "--color-4", "--color-5", "--color-5-2"]);
    }

    #[test]
    fn labels_become_names_that_a_style_sheet_accepts() {
        for (label, wanted) in
            [("Đỏ đậm (nền)", "do-dam-nen"), ("  Primary / 500 ", "primary-500"), ("x: red; } </style>", "x-red-style"), ("赤", "")]
        {
            assert_eq!(slug(label), wanted);
        }
    }
}
