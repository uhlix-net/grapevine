//! Colour themes for the app's own parts (top bar, chat list, Signal chats, menus).
//! "System" follows Windows' light or dark setting. The Google Messages page is told to be
//! light or dark to match; its own colours stay Google's.

use std::path::PathBuf;

use eframe::egui::{self, Color32};

pub struct Palette {
    pub name: &'static str,
    pub dark: bool,
    /// Top bar.
    pub bar: Color32,
    /// Chat list.
    pub list: Color32,
    /// Signal chats and setup screens.
    pub panel: Color32,
    /// Text boxes.
    pub field: Color32,
    /// Selection, unread marks, links.
    pub accent: Color32,
    /// Message bubbles: sent and received, with their text colours.
    pub sent: Color32,
    pub sent_text: Color32,
    pub received: Color32,
    /// Ordinary and secondary text.
    pub ink: Color32,
    pub muted: Color32,
}

const fn rgb(r: u8, g: u8, b: u8) -> Color32 {
    Color32::from_rgb(r, g, b)
}

/// The themes, in the order the picker lists them: "System" (Light or Dark as the computer is
/// set), then Star Term's. Uhlix, Dark and Light are its window colours; the others come from
/// the background, text and blue of its terminal themes.
pub const THEMES: &[Palette] = &[
    Palette {
        name: "System",
        dark: false,
        bar: rgb(246, 248, 252),
        list: Color32::WHITE,
        panel: rgb(246, 248, 252),
        field: Color32::WHITE,
        accent: rgb(35, 85, 204),
        sent: rgb(39, 93, 224),
        sent_text: Color32::WHITE,
        received: Color32::WHITE,
        ink: rgb(25, 39, 63),
        muted: rgb(98, 113, 136),
    },
    Palette {
        name: "Uhlix",
        dark: true,
        bar: rgb(20, 32, 46),
        list: rgb(16, 25, 37),
        panel: rgb(11, 17, 27),
        field: rgb(11, 17, 27),
        accent: rgb(255, 177, 115),
        sent: rgb(255, 177, 115),
        sent_text: rgb(28, 18, 11),
        received: rgb(27, 43, 61),
        ink: rgb(243, 246, 249),
        muted: rgb(186, 198, 211),
    },
    Palette {
        name: "Dark",
        dark: true,
        bar: rgb(17, 24, 40),
        list: rgb(13, 18, 32),
        panel: rgb(10, 14, 23),
        field: rgb(13, 18, 32),
        accent: rgb(0, 217, 255),
        sent: rgb(10, 90, 112),
        sent_text: Color32::WHITE,
        received: rgb(20, 30, 48),
        ink: rgb(231, 237, 246),
        muted: rgb(147, 161, 184),
    },
    Palette {
        name: "Light",
        dark: false,
        bar: rgb(226, 228, 232),
        list: rgb(233, 235, 238),
        panel: rgb(223, 225, 229),
        field: rgb(240, 241, 243),
        accent: rgb(0, 103, 192),
        sent: rgb(0, 103, 192),
        sent_text: Color32::WHITE,
        received: rgb(244, 245, 247),
        ink: rgb(31, 35, 40),
        muted: rgb(84, 89, 95),
    },
    Palette {
        name: "Solarized Dark",
        dark: true,
        bar: rgb(12, 52, 63),
        list: rgb(7, 48, 59),
        panel: rgb(0, 43, 54),
        field: rgb(0, 32, 40),
        accent: rgb(64, 153, 215),
        sent: rgb(33, 122, 185),
        sent_text: Color32::WHITE,
        received: rgb(14, 55, 65),
        ink: rgb(141, 157, 158),
        muted: rgb(108, 131, 135),
    },
    Palette {
        name: "Solarized Light",
        dark: false,
        bar: rgb(239, 235, 218),
        list: rgb(245, 240, 222),
        panel: rgb(253, 246, 227),
        field: rgb(254, 248, 234),
        accent: rgb(31, 114, 172),
        sent: rgb(33, 122, 185),
        sent_text: Color32::WHITE,
        received: rgb(236, 232, 216),
        ink: rgb(87, 106, 113),
        muted: rgb(118, 127, 126),
    },
    Palette {
        name: "Dracula",
        dark: true,
        bar: rgb(59, 61, 71),
        list: rgb(50, 52, 63),
        panel: rgb(40, 42, 54),
        field: rgb(30, 32, 40),
        accent: rgb(189, 147, 249),
        sent: rgb(132, 103, 174),
        sent_text: Color32::WHITE,
        received: rgb(63, 65, 75),
        ink: rgb(248, 248, 242),
        muted: rgb(186, 186, 186),
    },
    Palette {
        name: "Monokai",
        dark: true,
        bar: rgb(58, 59, 53),
        list: rgb(49, 50, 44),
        panel: rgb(39, 40, 34),
        field: rgb(29, 30, 26),
        accent: rgb(102, 217, 232),
        sent: rgb(59, 126, 135),
        sent_text: Color32::WHITE,
        received: rgb(62, 63, 57),
        ink: rgb(248, 248, 242),
        muted: rgb(185, 186, 180),
    },
    Palette {
        name: "Nord",
        dark: true,
        bar: rgb(61, 67, 79),
        list: rgb(54, 60, 72),
        panel: rgb(46, 52, 64),
        field: rgb(34, 39, 48),
        accent: rgb(139, 169, 198),
        sent: rgb(95, 119, 143),
        sent_text: Color32::WHITE,
        received: rgb(65, 71, 83),
        ink: rgb(216, 222, 233),
        muted: rgb(165, 171, 182),
    },
    Palette {
        name: "One Dark",
        dark: true,
        bar: rgb(52, 56, 65),
        list: rgb(47, 51, 59),
        panel: rgb(40, 44, 52),
        field: rgb(30, 33, 39),
        accent: rgb(97, 175, 239),
        sent: rgb(68, 122, 167),
        sent_text: Color32::WHITE,
        received: rgb(54, 59, 67),
        ink: rgb(171, 178, 191),
        muted: rgb(132, 138, 149),
    },
    Palette {
        name: "Gruvbox Dark",
        dark: true,
        bar: rgb(58, 56, 52),
        list: rgb(50, 49, 47),
        panel: rgb(40, 40, 40),
        field: rgb(30, 30, 30),
        accent: rgb(131, 165, 152),
        sent: rgb(97, 122, 112),
        sent_text: Color32::WHITE,
        received: rgb(61, 60, 55),
        ink: rgb(235, 219, 178),
        muted: rgb(176, 165, 137),
    },
    Palette {
        name: "Campbell",
        dark: true,
        bar: rgb(29, 29, 29),
        list: rgb(22, 22, 22),
        panel: rgb(12, 12, 12),
        field: rgb(9, 9, 9),
        accent: rgb(59, 120, 255),
        sent: rgb(54, 110, 235),
        sent_text: Color32::WHITE,
        received: rgb(33, 33, 33),
        ink: rgb(204, 204, 204),
        muted: rgb(146, 146, 146),
    },
    Palette {
        name: "PowerShell",
        dark: true,
        bar: rgb(19, 51, 97),
        list: rgb(11, 44, 92),
        panel: rgb(1, 36, 86),
        field: rgb(1, 27, 64),
        accent: rgb(94, 144, 255),
        sent: rgb(54, 110, 235),
        sent_text: Color32::WHITE,
        received: rgb(23, 54, 99),
        ink: rgb(204, 204, 204),
        muted: rgb(143, 154, 169),
    },
];

pub const SYSTEM: usize = 0;
pub const DARK: usize = 2;
pub const LIGHT: usize = 3;

const SYSTEM_DARK: Palette = Palette {
    name: "System",
    dark: true,
    bar: rgb(25, 35, 55),
    list: rgb(25, 35, 55),
    panel: rgb(16, 24, 39),
    field: rgb(25, 35, 55),
    accent: rgb(162, 194, 255),
    sent: rgb(39, 93, 224),
    sent_text: Color32::WHITE,
    received: rgb(29, 42, 64),
    ink: rgb(238, 244, 255),
    muted: rgb(165, 182, 207),
};

/// The palette in use: "System" becomes Light or Dark as Windows is set.
pub fn palette(choice: usize, system_dark: bool) -> &'static Palette {
    match choice {
        SYSTEM if system_dark => &SYSTEM_DARK,
        i => THEMES.get(i).unwrap_or(&THEMES[SYSTEM]),
    }
}

pub fn index_of(name: &str) -> Option<usize> {
    THEMES.iter().position(|t| t.name.eq_ignore_ascii_case(name.trim()))
}

fn mix(a: Color32, b: Color32, t: f32) -> Color32 {
    let f = |x: u8, y: u8| (x as f32 + (y as f32 - x as f32) * t).round() as u8;
    Color32::from_rgb(f(a.r(), b.r()), f(a.g(), b.g()), f(a.b(), b.b()))
}

fn visuals(p: &Palette) -> egui::Visuals {
    let mut v = if p.dark { egui::Visuals::dark() } else { egui::Visuals::light() };
    v.panel_fill = p.panel;
    v.window_fill = p.list;
    v.extreme_bg_color = p.field;
    v.faint_bg_color = mix(p.panel, p.bar, 0.5);
    v.hyperlink_color = p.accent;
    v.text_cursor.stroke.color = p.accent;
    v.widgets.noninteractive.fg_stroke.color = p.ink;
    v.widgets.inactive.fg_stroke.color = p.ink;
    v.widgets.active.fg_stroke.color = p.ink;
    v.weak_text_color = Some(p.muted);
    // Text selection needs more contrast than a selected conversation.
    v.selection.bg_fill = if p.dark { mix(p.accent, Color32::BLACK, 0.45) } else { mix(p.accent, Color32::WHITE, 0.62) };
    // Buttons take a hint of the accent.
    let base = mix(p.bar, if p.dark { Color32::WHITE } else { Color32::BLACK }, 0.06);
    v.widgets.inactive.weak_bg_fill = base;
    v.widgets.inactive.bg_fill = base;
    v.widgets.hovered.weak_bg_fill = mix(base, p.accent, 0.16);
    v.widgets.hovered.bg_fill = mix(base, p.accent, 0.16);
    v.widgets.active.weak_bg_fill = mix(base, p.accent, 0.3);
    v.widgets.active.bg_fill = mix(base, p.accent, 0.3);

    // A clean, modern finish: rounded controls, hairline borders, soft shadows.
    let hairline = egui::Stroke::new(1.0, line(p));
    v.widgets.noninteractive.bg_stroke = hairline;
    v.widgets.inactive.bg_stroke = egui::Stroke::NONE;
    v.widgets.hovered.bg_stroke = egui::Stroke::NONE;
    v.widgets.active.bg_stroke = egui::Stroke::NONE;
    v.widgets.open.bg_stroke = egui::Stroke::NONE;
    for w in [
        &mut v.widgets.noninteractive,
        &mut v.widgets.inactive,
        &mut v.widgets.hovered,
        &mut v.widgets.active,
        &mut v.widgets.open,
    ] {
        w.corner_radius = egui::CornerRadius::same(8);
        w.expansion = 0.0;
    }
    v.window_stroke = hairline;
    v.window_corner_radius = egui::CornerRadius::same(12);
    v.menu_corner_radius = egui::CornerRadius::same(10);
    v.window_fill = if p.dark { mix(p.list, Color32::WHITE, 0.05) } else { Color32::WHITE };
    let shadow = egui::Shadow {
        offset: [0, 6],
        blur: 22,
        spread: 0,
        color: Color32::from_black_alpha(if p.dark { 110 } else { 38 }),
    };
    v.popup_shadow = shadow;
    v.window_shadow = shadow;
    v
}

pub fn selected_row(p: &Palette) -> Color32 {
    mix(p.list, p.accent, if p.dark { 0.19 } else { 0.10 })
}

/// The thin line between areas: barely darker (or lighter) than the list.
pub fn line(p: &Palette) -> Color32 {
    if p.name == "System" && !p.dark { return rgb(226, 231, 239); }
    if p.name == "Uhlix" { return rgb(43, 58, 75); }
    if p.name == "Dark" { return rgb(30, 42, 64); }
    mix(p.list, if p.dark { Color32::WHITE } else { Color32::BLACK }, if p.dark { 0.1 } else { 0.09 })
}

/// Roomier spacing for buttons, menus and fields.
fn spacing(ctx: &egui::Context) {
    ctx.all_styles_mut(|s| {
        s.spacing.button_padding = egui::vec2(12.0, 5.0);
        s.spacing.item_spacing = egui::vec2(8.0, 6.0);
        s.spacing.interact_size.y = 28.0;
        s.spacing.menu_margin = egui::Margin::same(6);
        s.spacing.window_margin = egui::Margin::same(10);
        // The scroll bar gets its own strip instead of lying over what it scrolls.
        s.spacing.scroll.floating_allocated_width = s.spacing.scroll.bar_width + 2.0;
    });
}

/// Applies a theme choice to the window.
pub fn apply(ctx: &egui::Context, choice: usize) {
    if choice == SYSTEM {
        ctx.set_visuals_of(egui::Theme::Light, visuals(palette(SYSTEM, false)));
        ctx.set_visuals_of(egui::Theme::Dark, visuals(palette(SYSTEM, true)));
        ctx.set_theme(egui::ThemePreference::System);
    } else {
        let p = palette(choice, false);
        let v = visuals(p);
        ctx.set_visuals_of(egui::Theme::Light, v.clone());
        ctx.set_visuals_of(egui::Theme::Dark, v);
        ctx.set_theme(if p.dark { egui::ThemePreference::Dark } else { egui::ThemePreference::Light });
    }
    spacing(ctx);
}

/// Sizes the interface can be drawn at, in percent.
pub const SCALES: [u16; 6] = [80, 90, 100, 110, 125, 150];

pub fn scale(ctx: &egui::Context, percent: u16) {
    ctx.set_zoom_factor(f32::from(percent) / 100.0);
}

fn parse_scale(text: &str) -> u16 {
    text.trim().parse().ok().filter(|p| SCALES.contains(p)).unwrap_or(100)
}

pub fn load_scale() -> u16 {
    parse_scale(&std::fs::read_to_string(crate::app_folder().join("scale.txt")).unwrap_or_default())
}

pub fn save_scale(percent: u16) {
    let dir = crate::app_folder();
    let _ = std::fs::create_dir_all(&dir);
    let _ = std::fs::write(dir.join("scale.txt"), percent.to_string());
}

/// The saved choice lives beside the app's other data.
fn file() -> PathBuf {
    crate::app_folder().join("theme.txt")
}

pub fn load() -> usize {
    std::fs::read_to_string(file()).ok().and_then(|s| index_of(&s)).unwrap_or(SYSTEM)
}

pub fn compact() -> bool {
    crate::app_folder().join("compact.txt").is_file()
}

/// Whether the chat list offers archived chats (off unless turned on).
pub fn load_show_archived() -> bool {
    crate::app_folder().join("archived.txt").exists()
}

pub fn save_show_archived(enabled: bool) {
    let dir = crate::app_folder();
    let path = dir.join("archived.txt");
    if enabled {
        let _ = std::fs::create_dir_all(dir);
        let _ = std::fs::write(path, "show");
    } else {
        let _ = std::fs::remove_file(path);
    }
}

pub fn save_compact(enabled: bool) {
    let dir = crate::app_folder();
    let path = dir.join("compact.txt");
    if enabled {
        let _ = std::fs::create_dir_all(dir);
        let _ = std::fs::write(path, "compact");
    } else {
        let _ = std::fs::remove_file(path);
    }
}

pub fn save(choice: usize) {
    let path = file();
    if let Some(dir) = path.parent() {
        let _ = std::fs::create_dir_all(dir);
    }
    let _ = std::fs::write(path, THEMES[choice.min(THEMES.len() - 1)].name);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn scroll_bars_have_their_own_room() {
        let ctx = egui::Context::default();
        apply(&ctx, SYSTEM);
        let scroll = ctx.global_style().spacing.scroll;
        assert!(scroll.allocated_width() >= scroll.bar_width);
    }

    #[test]
    fn theme_names_and_system() {
        assert_eq!(index_of(" uhlix "), Some(1));
        assert_eq!(index_of("light"), Some(LIGHT));
        assert_eq!(index_of("dark"), Some(DARK));
        // A theme from an earlier version falls back to System.
        assert_eq!(index_of("Ocean"), None);
        assert!(palette(SYSTEM, true).dark && !palette(SYSTEM, false).dark);
        assert_eq!(palette(99, false).name, "System");
        assert_eq!(THEMES.len(), 13);
        assert_eq!(parse_scale("125\n"), 125);
        assert_eq!(parse_scale("1000"), 100);
        assert_eq!(parse_scale(""), 100);
    }
}
