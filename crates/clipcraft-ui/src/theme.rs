//! ClipCraft's nine themes, each matching one of the concept designs: four
//! layouts (list, split with a preview, two-column cards, a horizontal shelf)
//! and the colours, fonts and shapes that set each theme apart. Windows fonts
//! (Segoe UI, Cascadia Mono, Ink Free, Segoe Fluent Icons) are used when they
//! exist; otherwise egui's own fonts stand in.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use egui::{
    Color32, Context, CornerRadius, FontData, FontDefinitions, FontFamily, FontId, Margin, Stroke, Theme, Vec2,
    Visuals,
};

pub(crate) const ICON_FAMILY: &str = "fluent-icons";
const BOLD_FAMILY: &str = "bold";
const HEAVY_FAMILY: &str = "heavy";
const HAND_FAMILY: &str = "hand";
/// Whether the Fluent icon font was found; otherwise icons use plain glyphs.
pub(crate) static ICONS_LOADED: AtomicBool = AtomicBool::new(false);

/// The themes, in the order the theme menus list them.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ThemeId {
    #[default]
    Command,
    Compact,
    Studio,
    LiquidGlass,
    Oled,
    Terminal,
    NeoBrutalism,
    Paper,
    Shelf,
}

impl ThemeId {
    pub const ALL: [ThemeId; 9] = [
        ThemeId::Command,
        ThemeId::Compact,
        ThemeId::Studio,
        ThemeId::LiquidGlass,
        ThemeId::Oled,
        ThemeId::Terminal,
        ThemeId::NeoBrutalism,
        ThemeId::Paper,
        ThemeId::Shelf,
    ];

    pub fn name(self) -> &'static str {
        match self {
            ThemeId::Command => "Command",
            ThemeId::Compact => "Compact",
            ThemeId::Studio => "Studio",
            ThemeId::LiquidGlass => "Liquid Glass",
            ThemeId::Oled => "OLED",
            ThemeId::Terminal => "Terminal",
            ThemeId::NeoBrutalism => "Neo-brutalism",
            ThemeId::Paper => "Paper",
            ThemeId::Shelf => "Shelf",
        }
    }

    /// The name stored in the settings file.
    pub fn slug(self) -> &'static str {
        match self {
            ThemeId::Command => "command",
            ThemeId::Compact => "compact",
            ThemeId::Studio => "studio",
            ThemeId::LiquidGlass => "liquid-glass",
            ThemeId::Oled => "oled",
            ThemeId::Terminal => "terminal",
            ThemeId::NeoBrutalism => "neo-brutalism",
            ThemeId::Paper => "paper",
            ThemeId::Shelf => "shelf",
        }
    }

    pub fn from_slug(slug: &str) -> Option<ThemeId> {
        ThemeId::ALL.into_iter().find(|id| id.slug() == slug.trim())
    }

    /// The window's preferred and smallest size for this theme's layout.
    pub fn window_size(self) -> (Vec2, Vec2) {
        match self.look().layout {
            Layout::List => (Vec2::new(440.0, 600.0), Vec2::new(340.0, 420.0)),
            Layout::Split => (Vec2::new(780.0, 520.0), Vec2::new(620.0, 400.0)),
            Layout::Grid => (Vec2::new(560.0, 640.0), Vec2::new(440.0, 440.0)),
            Layout::Shelf => (Vec2::new(980.0, 380.0), Vec2::new(560.0, 320.0)),
        }
    }

    pub(crate) fn look(self) -> Look {
        match self {
            ThemeId::Command => command(),
            ThemeId::Compact => compact(),
            ThemeId::Studio => studio(),
            ThemeId::LiquidGlass => liquid_glass(),
            ThemeId::Oled => oled(),
            ThemeId::Terminal => terminal(),
            ThemeId::NeoBrutalism => neo_brutalism(),
            ThemeId::Paper => paper(),
            ThemeId::Shelf => shelf(),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Layout {
    List,
    /// A list with a large preview of the selected entry beside it.
    Split,
    /// Two columns of cards.
    Grid,
    /// One row of tall cards that scrolls sideways.
    Shelf,
}

/// How the selected row stands out.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Selection {
    /// Tinted fill and an accent bar at the left edge.
    Bar,
    /// Tinted fill and an accent outline.
    Outline,
    /// Solid fill in `selected_fill` with `selected_text`.
    Solid,
}

/// What sits at the start of a list row.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Leading {
    /// A monochrome outline icon; colours as swatches.
    Outline,
    /// The same outline icon for colours too, as in the OLED concept.
    OutlineOnly,
    /// Icons in a colour per kind of entry.
    Colored,
    /// White icons on rounded tiles in a colour per kind.
    Tiles,
    /// Three-letter tags such as IMG or URL.
    Tags,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum KeyStyle {
    /// Outlined keycap.
    Outline,
    /// Text only.
    Plain,
    /// Rounded chip with a fill.
    Pill,
    /// Square box with a heavy border.
    Box,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum TabStyle {
    Underline,
    /// `[All]` on an accent block, as in a terminal.
    Bracket,
    /// Adjoining boxes with heavy borders.
    Boxed,
    /// The selected tab as a filled pill.
    Pill,
}

/// Look of the cards in the grid and shelf layouts.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum CardStyle {
    Brutal,
    Paper,
    Shelf,
}

/// Everything that differs between themes.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Look {
    pub dark: bool,
    pub layout: Layout,
    pub card: CardStyle,
    // Window.
    pub window: Color32,
    /// Bottom colour of a top-to-bottom gradient, for glassy themes.
    pub window_bottom: Option<Color32>,
    pub window_border: Color32,
    pub border_width: f32,
    pub double_border: bool,
    pub hard_shadow: bool,
    pub radius: u8,
    pub padding: f32,
    // Text.
    pub text: Color32,
    pub text_secondary: Color32,
    pub accent: Color32,
    /// Text drawn on the accent colour.
    pub on_accent: Color32,
    pub mono_ui: bool,
    pub mono_code: bool,
    pub heavy_titles: bool,
    pub title_size: f32,
    // Search box.
    pub input: Color32,
    pub input_border: Color32,
    pub input_border_width: f32,
    pub search_radius: u8,
    pub search_boxed: bool,
    pub search_size: f32,
    pub menu_button: bool,
    pub theme_button: bool,
    pub search_rule: bool,
    // Tabs.
    pub tabs: TabStyle,
    pub tabs_rule: bool,
    pub pinned_tab_icon: bool,
    pub divider: Color32,
    // Rows.
    pub leading: Leading,
    pub row_height: f32,
    pub image_row_height: f32,
    pub row_radius: u8,
    pub row_gap: f32,
    pub row_dividers: bool,
    pub row_cards: bool,
    pub card_fill: Color32,
    pub card_border: Color32,
    pub row_hover: Color32,
    pub row_selected: Color32,
    pub selection: Selection,
    pub selected_fill: Color32,
    pub selected_text: Color32,
    pub row_thumbnails: bool,
    pub thumbnail: Vec2,
    pub grayscale_images: bool,
    pub hover_actions: bool,
    // Keys.
    pub keys: KeyStyle,
    pub key_fill: Color32,
    pub key_border: Color32,
    pub key_text: Color32,
    pub footer: bool,
    // Problems.
    pub danger: Color32,
    pub danger_fill: Color32,
}

impl Look {
    /// The theme's body font.
    pub fn font(&self, size: f32) -> FontId {
        if self.mono_ui { FontId::monospace(size) } else { FontId::proportional(size) }
    }

    /// A bold font, or the theme's extra-heavy one.
    pub fn bold(&self, size: f32) -> FontId {
        if self.mono_ui {
            return FontId::monospace(size);
        }
        let family = if self.heavy_titles { HEAVY_FAMILY } else { BOLD_FAMILY };
        FontId::new(size, FontFamily::Name(family.into()))
    }

    pub fn hand(size: f32) -> FontId {
        FontId::new(size, FontFamily::Name(HAND_FAMILY.into()))
    }
}

fn rgb(hex: u32) -> Color32 {
    let [_, r, g, b] = hex.to_be_bytes();
    Color32::from_rgb(r, g, b)
}

fn rgba(hex: u32, alpha: u8) -> Color32 {
    let [_, r, g, b] = hex.to_be_bytes();
    Color32::from_rgba_unmultiplied(r, g, b, alpha)
}

/// The dark indigo list with outlined key hints and a footer.
fn command() -> Look {
    Look {
        dark: true,
        layout: Layout::List,
        card: CardStyle::Paper,
        window: rgb(0x171A23),
        window_bottom: None,
        window_border: rgb(0x343A48),
        border_width: 1.0,
        double_border: false,
        hard_shadow: false,
        radius: 16,
        padding: 16.0,
        text: rgb(0xECEEF4),
        text_secondary: rgb(0x8E94A4),
        accent: rgb(0xA5B4FC),
        on_accent: rgb(0x14161E),
        mono_ui: false,
        mono_code: true,
        heavy_titles: false,
        title_size: 15.5,
        input: rgb(0x1B1F29),
        input_border: rgb(0x3A4050),
        input_border_width: 1.0,
        search_radius: 12,
        search_boxed: true,
        search_size: 16.0,
        menu_button: true,
        theme_button: false,
        search_rule: true,
        tabs: TabStyle::Underline,
        tabs_rule: false,
        pinned_tab_icon: true,
        divider: rgb(0x292E3A),
        leading: Leading::Outline,
        row_height: 50.0,
        image_row_height: 72.0,
        row_radius: 9,
        row_gap: 2.0,
        row_dividers: false,
        row_cards: false,
        card_fill: Color32::TRANSPARENT,
        card_border: Color32::TRANSPARENT,
        row_hover: rgb(0x1F2330),
        row_selected: rgb(0x2A2F3D),
        selection: Selection::Bar,
        selected_fill: rgb(0x2A2F3D),
        selected_text: rgb(0xECEEF4),
        row_thumbnails: true,
        thumbnail: Vec2::new(104.0, 58.0),
        grayscale_images: false,
        hover_actions: true,
        keys: KeyStyle::Outline,
        key_fill: Color32::TRANSPARENT,
        key_border: rgb(0x525868),
        key_text: rgb(0xECEEF4),
        footer: true,
        danger: rgb(0xFCA5A5),
        danger_fill: rgb(0x3A2228),
    }
}

/// The light Fluent list: coloured icons, ruled rows, plain key hints.
fn compact() -> Look {
    Look {
        dark: false,
        window: rgb(0xEDF2FA),
        window_border: rgb(0xD3DCE8),
        text: rgb(0x16191F),
        text_secondary: rgb(0x5E6876),
        accent: rgb(0x0F6CBD),
        on_accent: Color32::WHITE,
        mono_code: false,
        title_size: 16.0,
        input: rgb(0xF8FAFD),
        input_border: rgb(0xC5CFDC),
        search_radius: 8,
        menu_button: false,
        search_rule: false,
        tabs_rule: true,
        pinned_tab_icon: false,
        divider: rgb(0xD5DDE8),
        leading: Leading::Colored,
        row_height: 48.0,
        row_radius: 4,
        row_gap: 0.0,
        row_dividers: true,
        row_hover: rgb(0xE2EAF6),
        row_selected: rgb(0xCFE1F8),
        selected_fill: rgb(0xCFE1F8),
        selected_text: rgb(0x16191F),
        row_thumbnails: false,
        hover_actions: false,
        keys: KeyStyle::Plain,
        key_text: rgb(0x5E6876),
        footer: false,
        danger: rgb(0xB42318),
        danger_fill: rgb(0xFDECEC),
        ..command()
    }
}

/// A dark list beside a large preview, with a mint accent.
fn studio() -> Look {
    Look {
        layout: Layout::Split,
        window: rgb(0x1C1D20),
        window_border: rgb(0x33353A),
        text: rgb(0xEDEDED),
        text_secondary: rgb(0xA2A5AB),
        accent: rgb(0x7EE0B5),
        on_accent: rgb(0x0E1A14),
        mono_code: false,
        title_size: 16.0,
        input: rgb(0x232427),
        input_border: rgb(0x3A3C42),
        search_radius: 10,
        theme_button: true,
        search_rule: false,
        pinned_tab_icon: false,
        divider: rgb(0x303236),
        row_height: 50.0,
        row_gap: 0.0,
        row_dividers: true,
        row_hover: rgb(0x26282C),
        row_selected: rgb(0x22382E),
        selection: Selection::Outline,
        selected_fill: rgb(0x22382E),
        selected_text: rgb(0xEDEDED),
        row_thumbnails: false,
        hover_actions: false,
        keys: KeyStyle::Plain,
        key_text: rgb(0xA2A5AB),
        footer: false,
        ..command()
    }
}

/// Frosted light glass: rows as glass cards with coloured app tiles.
fn liquid_glass() -> Look {
    Look {
        dark: false,
        window: rgba(0xDCE8FB, 242),
        window_bottom: Some(rgba(0xF4E2EC, 242)),
        window_border: rgba(0xFFFFFF, 230),
        border_width: 1.5,
        radius: 26,
        padding: 18.0,
        text: rgb(0x0F1E3D),
        text_secondary: rgb(0x47587A),
        accent: rgb(0x1D6BF3),
        on_accent: Color32::WHITE,
        mono_code: false,
        title_size: 17.0,
        input: rgba(0xFFFFFF, 150),
        input_border: rgba(0xFFFFFF, 235),
        search_radius: 24,
        search_size: 17.0,
        menu_button: false,
        search_rule: false,
        tabs_rule: true,
        pinned_tab_icon: false,
        divider: rgba(0x8FA3C8, 110),
        leading: Leading::Tiles,
        row_height: 60.0,
        image_row_height: 80.0,
        row_radius: 16,
        row_gap: 8.0,
        row_cards: true,
        card_fill: rgba(0xFFFFFF, 105),
        card_border: rgba(0xFFFFFF, 200),
        row_hover: rgba(0xFFFFFF, 150),
        row_selected: rgba(0xB9D3FF, 190),
        selection: Selection::Outline,
        selected_fill: rgba(0xB9D3FF, 190),
        selected_text: rgb(0x0F1E3D),
        thumbnail: Vec2::new(96.0, 62.0),
        hover_actions: false,
        keys: KeyStyle::Pill,
        key_fill: rgba(0xFFFFFF, 140),
        key_border: rgba(0xFFFFFF, 235),
        key_text: rgb(0x0F1E3D),
        footer: false,
        danger: rgb(0xB42318),
        danger_fill: rgba(0xFDECEC, 220),
        ..command()
    }
}

/// True black with white outlines; the selected row turns white.
fn oled() -> Look {
    Look {
        window: Color32::BLACK,
        window_border: rgb(0x3C3C3C),
        radius: 22,
        text: rgb(0xF4F4F4),
        text_secondary: rgb(0x9C9C9C),
        accent: Color32::WHITE,
        on_accent: Color32::BLACK,
        mono_code: false,
        title_size: 17.0,
        input: Color32::BLACK,
        input_border: rgb(0x555555),
        search_radius: 12,
        search_size: 17.0,
        menu_button: false,
        search_rule: false,
        pinned_tab_icon: false,
        divider: rgb(0x2A2A2A),
        leading: Leading::OutlineOnly,
        row_height: 56.0,
        image_row_height: 76.0,
        row_radius: 14,
        row_gap: 4.0,
        row_hover: rgb(0x161616),
        selection: Selection::Solid,
        selected_fill: Color32::WHITE,
        selected_text: Color32::BLACK,
        thumbnail: Vec2::new(84.0, 60.0),
        grayscale_images: true,
        hover_actions: false,
        keys: KeyStyle::Plain,
        key_text: rgb(0x9C9C9C),
        footer: false,
        ..command()
    }
}

/// Green-on-black monospace with a double frame and type tags.
fn terminal() -> Look {
    Look {
        window: rgb(0x03100A),
        window_border: rgb(0x5BF08A),
        border_width: 1.5,
        double_border: true,
        radius: 0,
        padding: 22.0,
        text: rgb(0x62F58F),
        text_secondary: rgb(0x3DB565),
        accent: rgb(0x62F58F),
        on_accent: rgb(0x03100A),
        mono_ui: true,
        title_size: 16.0,
        input: rgb(0x03100A),
        input_border: rgb(0x5BF08A),
        input_border_width: 1.5,
        search_radius: 0,
        search_size: 17.0,
        menu_button: false,
        search_rule: false,
        tabs: TabStyle::Bracket,
        tabs_rule: true,
        pinned_tab_icon: false,
        divider: rgb(0x3DB565),
        leading: Leading::Tags,
        row_height: 44.0,
        row_radius: 0,
        row_gap: 2.0,
        row_hover: rgb(0x0A2414),
        selection: Selection::Solid,
        selected_fill: rgb(0x62F58F),
        selected_text: rgb(0x03100A),
        row_thumbnails: false,
        hover_actions: false,
        keys: KeyStyle::Plain,
        key_text: rgb(0x62F58F),
        danger: rgb(0xFF8A8A),
        danger_fill: rgb(0x2A0E0E),
        ..command()
    }
}

/// Cream paper, heavy black borders, hard shadows and loud card colours.
fn neo_brutalism() -> Look {
    Look {
        dark: false,
        layout: Layout::Grid,
        card: CardStyle::Brutal,
        window: rgb(0xFBF7EC),
        window_border: rgb(0x111111),
        border_width: 3.0,
        hard_shadow: true,
        radius: 0,
        padding: 20.0,
        text: rgb(0x111111),
        text_secondary: rgb(0x3A3A3A),
        accent: rgb(0xFFE14D),
        on_accent: rgb(0x111111),
        heavy_titles: true,
        title_size: 17.0,
        input: Color32::WHITE,
        input_border: rgb(0x111111),
        input_border_width: 3.0,
        search_radius: 0,
        search_size: 19.0,
        menu_button: false,
        search_rule: false,
        tabs: TabStyle::Boxed,
        pinned_tab_icon: false,
        divider: rgb(0x111111),
        row_hover: rgb(0xF2EBD8),
        selected_fill: rgb(0xFFE14D),
        selected_text: rgb(0x111111),
        keys: KeyStyle::Box,
        key_fill: Color32::WHITE,
        key_border: rgb(0x111111),
        key_text: rgb(0x111111),
        footer: false,
        danger: rgb(0xB42318),
        danger_fill: rgb(0xFFD6D6),
        ..command()
    }
}

/// Warm paper cards: notes, a code card and handwriting.
fn paper() -> Look {
    Look {
        dark: false,
        layout: Layout::Grid,
        card: CardStyle::Paper,
        window: rgb(0xF6EFE5),
        window_border: rgb(0xE6DACA),
        radius: 18,
        padding: 18.0,
        text: rgb(0x2A2521),
        text_secondary: rgb(0x6E655B),
        accent: rgb(0xE0601F),
        on_accent: Color32::WHITE,
        mono_code: true,
        title_size: 16.0,
        input: Color32::TRANSPARENT,
        input_border: Color32::TRANSPARENT,
        search_boxed: false,
        search_size: 17.0,
        search_rule: false,
        tabs_rule: true,
        pinned_tab_icon: false,
        divider: rgb(0xE2D5C3),
        row_hover: rgb(0xEFE6D9),
        keys: KeyStyle::Pill,
        key_fill: rgb(0xF4ECDF),
        key_border: rgb(0xE2D5C3),
        key_text: rgb(0x2A2521),
        footer: false,
        danger: rgb(0xB42318),
        danger_fill: rgb(0xFBE3DA),
        ..command()
    }
}

/// A lavender shelf of tall cards that scrolls sideways.
fn shelf() -> Look {
    Look {
        dark: false,
        layout: Layout::Shelf,
        card: CardStyle::Shelf,
        window: rgba(0xE8DCFA, 245),
        window_bottom: Some(rgba(0xD9C6F4, 245)),
        window_border: rgba(0xFFFFFF, 210),
        border_width: 1.5,
        radius: 22,
        padding: 18.0,
        text: rgb(0x3A0F57),
        text_secondary: rgb(0x6A4A86),
        accent: rgb(0x7B2CBF),
        on_accent: Color32::WHITE,
        mono_code: true,
        title_size: 17.0,
        input: rgba(0xFFFFFF, 170),
        input_border: rgba(0xFFFFFF, 235),
        search_radius: 22,
        search_size: 16.0,
        search_rule: false,
        tabs: TabStyle::Pill,
        pinned_tab_icon: true,
        divider: rgba(0x9B7BC0, 120),
        row_hover: rgba(0xFFFFFF, 90),
        keys: KeyStyle::Pill,
        key_fill: rgba(0xFFFFFF, 190),
        key_border: rgba(0xFFFFFF, 235),
        key_text: rgb(0x3A0F57),
        footer: false,
        danger: rgb(0xB42318),
        danger_fill: rgba(0xFDECEC, 230),
        ..command()
    }
}

/// Installs the fonts. Call once at start-up, then [`apply`].
pub fn install(ctx: &Context) {
    let mut fonts = FontDefinitions::default();
    let fallback = fonts.families.get(&FontFamily::Proportional).cloned().unwrap_or_default();
    let mono_fallback = fonts.families.get(&FontFamily::Monospace).cloned().unwrap_or_default();
    let body = load(&mut fonts, "segoe-ui", &["segoeui.ttf"]);
    let bold = load(&mut fonts, "segoe-ui-bold", &["seguisb.ttf", "segoeuib.ttf"]);
    let heavy = load(&mut fonts, "segoe-ui-black", &["seguibl.ttf", "segoeuib.ttf"]);
    let hand = load(&mut fonts, "ink-free", &["Inkfree.ttf"]);
    let code = load(&mut fonts, "code", &["CascadiaMono.ttf", "consola.ttf"]);
    let icons = load(&mut fonts, ICON_FAMILY, &["SegoeIcons.ttf", "segmdl2.ttf"]);
    ICONS_LOADED.store(icons.is_some(), Ordering::Relaxed);

    // Each family falls back to Segoe UI, then egui's fonts, so Vietnamese
    // and other text a font lacks still renders.
    let chain = |first: &[Option<String>], rest: &[String]| -> Vec<String> {
        first.iter().flatten().cloned().chain(rest.iter().cloned()).collect()
    };
    fonts.families.insert(FontFamily::Proportional, chain(std::slice::from_ref(&body), &fallback));
    fonts.families.insert(FontFamily::Name(BOLD_FAMILY.into()), chain(&[bold, body.clone()], &fallback));
    fonts.families.insert(FontFamily::Name(HEAVY_FAMILY.into()), chain(&[heavy, body.clone()], &fallback));
    fonts.families.insert(FontFamily::Name(HAND_FAMILY.into()), chain(&[hand, body.clone()], &fallback));
    let mono_rest: Vec<String> = mono_fallback.into_iter().chain(fallback.iter().cloned()).collect();
    fonts.families.insert(FontFamily::Monospace, chain(&[code, body], &mono_rest));
    fonts.families.insert(FontFamily::Name(ICON_FAMILY.into()), chain(&[icons], &fallback));
    ctx.set_fonts(fonts);
}

/// Adds the first font file found under `name`; returns the name if found.
fn load(fonts: &mut FontDefinitions, name: &str, files: &[&str]) -> Option<String> {
    let bytes = read_font(files)?;
    fonts.font_data.insert(name.into(), Arc::new(FontData::from_owned(bytes)));
    Some(name.to_owned())
}

/// Switches egui's visuals and text styles to the theme.
pub fn apply(ctx: &Context, id: ThemeId) {
    let look = id.look();
    let theme = if look.dark { Theme::Dark } else { Theme::Light };
    ctx.set_theme(theme);
    ctx.set_visuals_of(theme, visuals(&look));
    ctx.style_mut_of(theme, |style| {
        style.spacing.item_spacing = Vec2::new(8.0, 8.0);
        style.spacing.button_padding = Vec2::new(10.0, 5.0);
        style.spacing.interact_size.y = 28.0;
        style.spacing.menu_margin = Margin::same(6);
        for (text_style, size) in [
            (egui::TextStyle::Body, 14.0),
            (egui::TextStyle::Button, 14.0),
            (egui::TextStyle::Small, 12.0),
        ] {
            style.text_styles.insert(text_style, look.font(size));
        }
        style.text_styles.insert(egui::TextStyle::Monospace, FontId::monospace(14.0));
    });
}

fn visuals(look: &Look) -> Visuals {
    let mut v = if look.dark { Visuals::dark() } else { Visuals::light() };
    // Menus and tooltips sit on an opaque version of the window colour.
    let menu = look.window.to_opaque();
    v.panel_fill = Color32::TRANSPARENT;
    v.window_fill = menu;
    v.window_stroke = Stroke::new(1.0, look.divider.to_opaque());
    v.window_corner_radius = CornerRadius::same(look.radius.min(10));
    v.menu_corner_radius = CornerRadius::same(look.radius.min(10));
    v.extreme_bg_color = look.input;
    v.text_edit_bg_color = Some(look.input);
    v.faint_bg_color = look.row_hover;
    v.override_text_color = Some(look.text);
    v.weak_text_color = Some(look.text_secondary);
    v.hyperlink_color = look.accent;
    v.error_fg_color = look.danger;
    v.selection.bg_fill = look.accent.gamma_multiply(0.35);
    v.selection.stroke = Stroke::new(1.0, look.accent);
    let cursor_width = if look.mono_ui { 8.0 } else { 1.5 };
    v.text_cursor.stroke = Stroke::new(cursor_width, look.text);
    let hover = if look.dark { look.row_selected } else { look.row_hover.to_opaque() };
    for widget in [
        &mut v.widgets.noninteractive,
        &mut v.widgets.inactive,
        &mut v.widgets.hovered,
        &mut v.widgets.active,
        &mut v.widgets.open,
    ] {
        widget.corner_radius = CornerRadius::same(look.row_radius.min(6));
        widget.expansion = 0.0;
        widget.fg_stroke = Stroke::new(1.0, look.text);
    }
    v.widgets.noninteractive.bg_stroke = Stroke::new(1.0, look.divider);
    v.widgets.inactive.weak_bg_fill = Color32::TRANSPARENT;
    v.widgets.inactive.bg_fill = Color32::TRANSPARENT;
    v.widgets.inactive.bg_stroke = Stroke::NONE;
    v.widgets.hovered.weak_bg_fill = hover;
    v.widgets.hovered.bg_fill = hover;
    v.widgets.hovered.bg_stroke = Stroke::NONE;
    v.widgets.active.weak_bg_fill = hover;
    v.widgets.active.bg_stroke = Stroke::new(1.0, look.accent);
    v.widgets.open.weak_bg_fill = hover;
    v
}

/// Reads the first font found in the Windows font folder.
fn read_font(names: &[&str]) -> Option<Vec<u8>> {
    let dir = std::env::var_os("WINDIR").map(|w| std::path::PathBuf::from(w).join("Fonts"))?;
    names.iter().find_map(|name| std::fs::read(dir.join(name)).ok())
}

#[cfg(test)]
mod tests {
    use super::ThemeId;

    #[test]
    fn theme_names_round_trip() {
        for id in ThemeId::ALL {
            assert_eq!(ThemeId::from_slug(id.slug()), Some(id));
        }
        assert_eq!(ThemeId::from_slug("nope"), None);
    }
}
