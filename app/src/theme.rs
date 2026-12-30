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
}

const fn rgb(r: u8, g: u8, b: u8) -> Color32 {
    Color32::from_rgb(r, g, b)
}

/// The themes, in the order the picker lists them. "System" (index 0) uses Light or Dark.
pub const THEMES: &[Palette] = &[
    Palette {
        name: "System",
        dark: false,
        bar: rgb(246, 248, 252),
        list: rgb(255, 255, 255),
        panel: rgb(246, 248, 252),
        field: rgb(255, 255, 255),
        accent: rgb(35, 85, 204),
        sent: rgb(39, 93, 224),
        sent_text: Color32::WHITE,
        received: rgb(255, 255, 255),
    },
    Palette {
        name: "Light",
        dark: false,
        bar: rgb(246, 248, 252),
        list: rgb(255, 255, 255),
        panel: rgb(246, 248, 252),
        field: rgb(255, 255, 255),
        accent: rgb(35, 85, 204),
        sent: rgb(39, 93, 224),
        sent_text: Color32::WHITE,
        received: rgb(255, 255, 255),
    },
    Palette {
        name: "Dark",
        dark: true,
        bar: rgb(25, 35, 55),
        list: rgb(25, 35, 55),
        panel: rgb(16, 24, 39),
        field: rgb(25, 35, 55),
        accent: rgb(162, 194, 255),
        sent: rgb(39, 93, 224),
        sent_text: Color32::WHITE,
        received: rgb(29, 42, 64),
    },
    Palette {
        name: "Ocean",
        dark: false,
        bar: rgb(219, 235, 242),
        list: rgb(233, 243, 248),
        panel: rgb(245, 250, 252),
        field: rgb(255, 255, 255),
        accent: rgb(0, 118, 150),
        sent: rgb(0, 121, 148),
        sent_text: Color32::WHITE,
        received: rgb(220, 233, 240),
    },
    Palette {
        name: "Sunset",
        dark: false,
        bar: rgb(250, 230, 216),
        list: rgb(253, 241, 232),
        panel: rgb(255, 249, 244),
        field: rgb(255, 255, 255),
        accent: rgb(204, 85, 40),
        sent: rgb(209, 88, 44),
        sent_text: Color32::WHITE,
        received: rgb(245, 225, 212),
    },
    Palette {
        name: "Rose",
        dark: false,
        bar: rgb(247, 226, 235),
        list: rgb(251, 238, 244),
        panel: rgb(255, 248, 251),
        field: rgb(255, 255, 255),
        accent: rgb(190, 50, 105),
        sent: rgb(190, 54, 108),
        sent_text: Color32::WHITE,
        received: rgb(242, 222, 231),
    },
    Palette {
        name: "Forest",
        dark: true,
        bar: rgb(30, 43, 35),
        list: rgb(25, 36, 29),
        panel: rgb(19, 28, 22),
        field: rgb(11, 17, 13),
        accent: rgb(118, 196, 138),
        sent: rgb(44, 122, 78),
        sent_text: Color32::WHITE,
        received: rgb(40, 56, 46),
    },
    Palette {
        name: "Midnight",
        dark: true,
        bar: rgb(27, 31, 50),
        list: rgb(22, 26, 42),
        panel: rgb(15, 18, 31),
        field: rgb(9, 11, 21),
        accent: rgb(146, 156, 255),
        sent: rgb(90, 82, 216),
        sent_text: Color32::WHITE,
        received: rgb(36, 42, 66),
    },
];

pub const SYSTEM: usize = 0;
pub const LIGHT: usize = 1;
pub const DARK: usize = 2;

/// The palette in use: "System" becomes Light or Dark as Windows is set.
pub fn palette(choice: usize, system_dark: bool) -> &'static Palette {
    match choice {
        SYSTEM if system_dark => &THEMES[DARK],
        SYSTEM => &THEMES[LIGHT],
        i => THEMES.get(i).unwrap_or(&THEMES[LIGHT]),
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
    if matches!(p.name, "Light" | "Dark") {
        let ink = if p.dark { rgb(238, 244, 255) } else { rgb(25, 39, 63) };
        v.widgets.noninteractive.fg_stroke.color = ink;
        v.widgets.active.fg_stroke.color = ink;
        v.weak_text_color = Some(if p.dark { rgb(165, 182, 207) } else { rgb(98, 113, 136) });
    }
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
    if p.name == "Light" { return rgb(226, 231, 239); }
    if p.name == "Dark" { return rgb(45, 58, 80); }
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
        ctx.set_visuals_of(egui::Theme::Light, visuals(&THEMES[LIGHT]));
        ctx.set_visuals_of(egui::Theme::Dark, visuals(&THEMES[DARK]));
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
        assert_eq!(index_of(" ocean "), Some(3));
        assert_eq!(index_of("nope"), None);
        assert!(palette(SYSTEM, true).dark && !palette(SYSTEM, false).dark);
        assert_eq!(palette(99, false).name, "Light");
    }
}
