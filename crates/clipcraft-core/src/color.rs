//! Recognises colour values copied as text: `#RGB`, `#RGBA`, `#RRGGBB`,
//! `#RRGGBBAA`, `rgb()`/`rgba()` and `hsl()`/`hsla()` in both the comma and
//! the space-separated CSS syntax.

/// Longest text still checked for a colour; anything longer is prose.
const MAX_COLOR_TEXT: usize = 64;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Rgba {
    pub r: u8,
    pub g: u8,
    pub b: u8,
    pub a: u8,
}

impl Rgba {
    pub fn to_hex(self) -> String {
        if self.a == 255 {
            format!("#{:02X}{:02X}{:02X}", self.r, self.g, self.b)
        } else {
            format!("#{:02X}{:02X}{:02X}{:02X}", self.r, self.g, self.b, self.a)
        }
    }

    pub fn to_rgb_string(self) -> String {
        if self.a == 255 {
            format!("RGB({}, {}, {})", self.r, self.g, self.b)
        } else {
            format!("RGBA({}, {}, {}, {})", self.r, self.g, self.b, alpha_text(self.a))
        }
    }

    pub fn to_hsl_string(self) -> String {
        let (h, s, l) = rgb_to_hsl(self.r, self.g, self.b);
        format!("HSL({h:.0}, {s:.0}%, {l:.0}%)")
    }
}

fn alpha_text(a: u8) -> String {
    let value = f32::from(a) / 255.0;
    let text = format!("{value:.2}");
    text.trim_end_matches('0').trim_end_matches('.').to_owned()
}

/// Parses a whole string as a colour. Surrounding whitespace is ignored; any
/// other text around the colour makes it not a colour.
pub fn parse(text: &str) -> Option<Rgba> {
    let text = text.trim();
    if text.is_empty() || text.len() > MAX_COLOR_TEXT {
        return None;
    }
    if let Some(hex) = text.strip_prefix('#') {
        return parse_hex(hex);
    }
    let lower = text.to_ascii_lowercase();
    let (name, args) = split_function(&lower)?;
    match name {
        "rgb" | "rgba" => parse_rgb_args(&args),
        "hsl" | "hsla" => parse_hsl_args(&args),
        _ => None,
    }
}

fn parse_hex(hex: &str) -> Option<Rgba> {
    if !hex.bytes().all(|b| b.is_ascii_hexdigit()) {
        return None;
    }
    let nibble = |i: usize| u8::from_str_radix(&hex[i..=i], 16).ok().map(|v| v * 17);
    let byte = |i: usize| u8::from_str_radix(&hex[i..i + 2], 16).ok();
    match hex.len() {
        3 => Some(Rgba { r: nibble(0)?, g: nibble(1)?, b: nibble(2)?, a: 255 }),
        4 => Some(Rgba { r: nibble(0)?, g: nibble(1)?, b: nibble(2)?, a: nibble(3)? }),
        6 => Some(Rgba { r: byte(0)?, g: byte(2)?, b: byte(4)?, a: 255 }),
        8 => Some(Rgba { r: byte(0)?, g: byte(2)?, b: byte(4)?, a: byte(6)? }),
        _ => None,
    }
}

/// Splits `name(a, b, c / d)` into the name and its arguments, the alpha
/// after `/` or a fourth comma value included.
fn split_function(text: &str) -> Option<(&str, Vec<&str>)> {
    let open = text.find('(')?;
    let inner = text[open + 1..].strip_suffix(')')?;
    let name = text[..open].trim();
    let args: Vec<&str> = if inner.contains(',') {
        inner.split(',').map(str::trim).collect()
    } else {
        let (main, alpha) = match inner.split_once('/') {
            Some((main, alpha)) => (main, Some(alpha.trim())),
            None => (inner, None),
        };
        main.split_whitespace().chain(alpha).collect()
    };
    if args.iter().any(|a| a.is_empty()) {
        return None;
    }
    Some((name, args))
}

fn parse_rgb_args(args: &[&str]) -> Option<Rgba> {
    let [r, g, b, rest @ ..] = args else { return None };
    let channel = |s: &str| -> Option<u8> {
        let value = match s.strip_suffix('%') {
            Some(p) => p.parse::<f32>().ok()? * 2.55,
            None => s.parse::<f32>().ok()?,
        };
        (0.0..=255.0).contains(&value).then(|| value.round() as u8)
    };
    Some(Rgba { r: channel(r)?, g: channel(g)?, b: channel(b)?, a: parse_alpha(rest)? })
}

fn parse_hsl_args(args: &[&str]) -> Option<Rgba> {
    let [h, s, l, rest @ ..] = args else { return None };
    let hue = h.strip_suffix("deg").unwrap_or(h).parse::<f32>().ok()?;
    let percent = |v: &str| -> Option<f32> {
        let value = v.strip_suffix('%')?.parse::<f32>().ok()?;
        (0.0..=100.0).contains(&value).then_some(value / 100.0)
    };
    let (r, g, b) = hsl_to_rgb(hue, percent(s)?, percent(l)?);
    Some(Rgba { r, g, b, a: parse_alpha(rest)? })
}

fn parse_alpha(rest: &[&str]) -> Option<u8> {
    match rest {
        [] => Some(255),
        [a] => {
            let value = match a.strip_suffix('%') {
                Some(p) => p.parse::<f32>().ok()? / 100.0,
                None => a.parse::<f32>().ok()?,
            };
            (0.0..=1.0).contains(&value).then(|| (value * 255.0).round() as u8)
        }
        _ => None,
    }
}

fn hsl_to_rgb(hue: f32, s: f32, l: f32) -> (u8, u8, u8) {
    let h = hue.rem_euclid(360.0) / 60.0;
    let c = (1.0 - (2.0 * l - 1.0).abs()) * s;
    let x = c * (1.0 - (h % 2.0 - 1.0).abs());
    let (r, g, b) = match h as u32 {
        0 => (c, x, 0.0),
        1 => (x, c, 0.0),
        2 => (0.0, c, x),
        3 => (0.0, x, c),
        4 => (x, 0.0, c),
        _ => (c, 0.0, x),
    };
    let m = l - c / 2.0;
    let to_u8 = |v: f32| ((v + m) * 255.0).round().clamp(0.0, 255.0) as u8;
    (to_u8(r), to_u8(g), to_u8(b))
}

fn rgb_to_hsl(r: u8, g: u8, b: u8) -> (f32, f32, f32) {
    let (r, g, b) = (f32::from(r) / 255.0, f32::from(g) / 255.0, f32::from(b) / 255.0);
    let max = r.max(g).max(b);
    let min = r.min(g).min(b);
    let l = (max + min) / 2.0;
    let d = max - min;
    if d == 0.0 {
        return (0.0, 0.0, l * 100.0);
    }
    let s = d / (1.0 - (2.0 * l - 1.0).abs());
    let h = if max == r {
        60.0 * ((g - b) / d).rem_euclid(6.0)
    } else if max == g {
        60.0 * ((b - r) / d + 2.0)
    } else {
        60.0 * ((r - g) / d + 4.0)
    };
    (h, s * 100.0, l * 100.0)
}

#[cfg(test)]
mod tests {
    use super::{Rgba, parse};

    const ORANGE: Rgba = Rgba { r: 255, g: 104, b: 66, a: 255 };

    #[test]
    fn parses_hex_forms() {
        assert_eq!(parse("#FF6842"), Some(ORANGE));
        assert_eq!(parse("  #ff6842\n"), Some(ORANGE));
        assert_eq!(parse("#fff"), Some(Rgba { r: 255, g: 255, b: 255, a: 255 }));
        assert_eq!(parse("#ff684280").map(|c| c.a), Some(128));
        assert_eq!(parse("#f008").map(|c| c.a), Some(136));
    }

    #[test]
    fn parses_rgb_and_hsl_functions() {
        assert_eq!(parse("rgb(255, 104, 66)"), Some(ORANGE));
        assert_eq!(parse("RGB(255 104 66)"), Some(ORANGE));
        assert_eq!(parse("rgba(255, 104, 66, 0.5)").map(|c| c.a), Some(128));
        assert_eq!(parse("rgb(255 104 66 / 50%)").map(|c| c.a), Some(128));
        assert_eq!(parse("rgb(100%, 0%, 0%)"), Some(Rgba { r: 255, g: 0, b: 0, a: 255 }));
        assert_eq!(parse("hsl(0, 100%, 50%)"), Some(Rgba { r: 255, g: 0, b: 0, a: 255 }));
        assert_eq!(parse("hsl(120deg 100% 25%)"), Some(Rgba { r: 0, g: 128, b: 0, a: 255 }));
    }

    #[test]
    fn rejects_non_colours() {
        for text in [
            "",
            "FF6842",
            "#GG0000",
            "#12345",
            "rgb(256, 0, 0)",
            "rgb(1, 2)",
            "rgb(1, 2, 3",
            "hsl(0, 100, 50)",
            "colour #FF6842",
            "deadbeef",
        ] {
            assert_eq!(parse(text), None, "{text:?}");
        }
    }

    #[test]
    fn formats_other_notations() {
        assert_eq!(ORANGE.to_hex(), "#FF6842");
        assert_eq!(ORANGE.to_rgb_string(), "RGB(255, 104, 66)");
        assert_eq!(ORANGE.to_hsl_string(), "HSL(12, 100%, 63%)");
        let translucent = Rgba { a: 128, ..ORANGE };
        assert_eq!(translucent.to_hex(), "#FF684280");
        assert_eq!(translucent.to_rgb_string(), "RGBA(255, 104, 66, 0.5)");
    }
}
