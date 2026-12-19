//! Visual language for TikLoad: warm paper light theme, deep ink dark theme,
//! Inter typography and Phosphor icons. Everything is painted natively by egui.

use eframe::egui::{
    self, Color32, Context, CornerRadius, FontData, FontDefinitions, FontFamily, FontId, Shadow,
    Stroke, ThemePreference,
};
use std::sync::Arc;
use tokload_core::ThemeMode;

pub const INTER_REGULAR: &str = "Inter";
pub const INTER_MEDIUM: &str = "InterMedium";
pub const INTER_SEMIBOLD: &str = "InterSemiBold";
pub const INTER_BOLD: &str = "InterBold";
pub const DISPLAY_SEMIBOLD: &str = "InterDisplaySemiBold";
pub const DISPLAY_BOLD: &str = "InterDisplayBold";
pub const ICONS: &str = "phosphor";
pub const ICONS_FILL: &str = "phosphor-fill";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Weight {
    Regular,
    Medium,
    SemiBold,
    Bold,
    DisplaySemiBold,
    DisplayBold,
}

pub fn family(weight: Weight) -> FontFamily {
    let name = match weight {
        Weight::Regular => INTER_REGULAR,
        Weight::Medium => INTER_MEDIUM,
        Weight::SemiBold => INTER_SEMIBOLD,
        Weight::Bold => INTER_BOLD,
        Weight::DisplaySemiBold => DISPLAY_SEMIBOLD,
        Weight::DisplayBold => DISPLAY_BOLD,
    };
    FontFamily::Name(name.into())
}

pub fn icon_family() -> FontFamily {
    FontFamily::Name(ICONS.into())
}

pub fn icon_fill_family() -> FontFamily {
    FontFamily::Name(ICONS_FILL.into())
}

pub fn font(size: f32, weight: Weight) -> FontId {
    FontId::new(size, family(weight))
}

pub fn icon_font(size: f32) -> FontId {
    FontId::new(size, icon_family())
}

pub fn icon_fill_font(size: f32) -> FontId {
    FontId::new(size, icon_fill_family())
}

/// Rich text with Inter weight + size + color.
pub fn rich(text: impl Into<String>, size: f32, weight: Weight, color: Color32) -> egui::RichText {
    egui::RichText::new(text)
        .font(font(size, weight))
        .color(color)
}

/// Icon glyph drawn with the Phosphor icon family (for inline icon labels).
pub fn icon_rich(icon: &str, size: f32, color: Color32) -> egui::RichText {
    egui::RichText::new(icon).font(icon_font(size)).color(color)
}

/// Install bundled fonts once. Icons stay available as fallback in every weight.
pub fn install_fonts(ctx: &Context) {
    let mut fonts = FontDefinitions::default();
    let fallbacks = fonts
        .families
        .get(&FontFamily::Proportional)
        .cloned()
        .unwrap_or_default();

    let weights: [(&str, &'static [u8]); 6] = [
        (
            INTER_REGULAR,
            include_bytes!("../assets/fonts/Inter-Regular.ttf"),
        ),
        (
            INTER_MEDIUM,
            include_bytes!("../assets/fonts/Inter-Medium.ttf"),
        ),
        (
            INTER_SEMIBOLD,
            include_bytes!("../assets/fonts/Inter-SemiBold.ttf"),
        ),
        (INTER_BOLD, include_bytes!("../assets/fonts/Inter-Bold.ttf")),
        (
            DISPLAY_SEMIBOLD,
            include_bytes!("../assets/fonts/InterDisplay-SemiBold.ttf"),
        ),
        (
            DISPLAY_BOLD,
            include_bytes!("../assets/fonts/InterDisplay-Bold.ttf"),
        ),
    ];
    for (name, bytes) in weights {
        fonts
            .font_data
            .insert(name.to_owned(), Arc::new(FontData::from_static(bytes)));
    }

    // Arabic fallback (Noto Sans Arabic, variable font). Inter does not cover Arabic.
    const ARABIC: &str = "NotoSansArabic";
    fonts.font_data.insert(
        ARABIC.to_owned(),
        Arc::new(FontData::from_static(include_bytes!(
            "../assets/fonts/NotoSansArabic.ttf"
        ))),
    );

    // Register icon fonts as named families (and let them be used via ICONS*).
    egui_phosphor::add_font_bytes_as_family(&mut fonts, ICONS, egui_phosphor::bytes::regular::FONT);
    egui_phosphor::add_font_bytes_as_family(
        &mut fonts,
        ICONS_FILL,
        egui_phosphor::bytes::fill::FONT,
    );

    let mut proportional: Vec<String> = vec![
        INTER_REGULAR.to_owned(),
        ICONS.to_owned(),
        ARABIC.to_owned(),
    ];
    proportional.extend(fallbacks.iter().cloned());
    fonts
        .families
        .insert(FontFamily::Proportional, proportional);

    for (name, _) in weights {
        let mut keys: Vec<String> = vec![name.to_owned(), ICONS.to_owned(), ARABIC.to_owned()];
        keys.extend(fallbacks.iter().cloned());
        fonts.families.insert(FontFamily::Name(name.into()), keys);
    }
    // The icon families must not include Inter: icon glyphs resolve from Phosphor.
    let mut icon_keys: Vec<String> = vec![ICONS.to_owned(), ARABIC.to_owned()];
    icon_keys.extend(fallbacks.iter().cloned());
    fonts
        .families
        .insert(FontFamily::Name(ICONS.into()), icon_keys);
    let mut fill_keys: Vec<String> = vec![ICONS_FILL.to_owned(), ARABIC.to_owned()];
    fill_keys.extend(fallbacks.iter().cloned());
    fonts
        .families
        .insert(FontFamily::Name(ICONS_FILL.into()), fill_keys);

    ctx.set_fonts(fonts);
}

#[derive(Debug, Clone)]
pub struct Palette {
    pub dark: bool,
    pub bg: Color32,
    pub sidebar: Color32,
    pub surface: Color32,
    pub surface2: Color32,
    pub surface3: Color32,
    pub hover: Color32,
    pub text: Color32,
    pub text2: Color32,
    pub text3: Color32,
    pub border: Color32,
    pub border_strong: Color32,
    pub accent: Color32,
    pub accent_hover: Color32,
    pub accent_pressed: Color32,
    pub accent_soft: Color32,
    pub accent_soft2: Color32,
    pub teal: Color32,
    pub teal_soft: Color32,
    pub success: Color32,
    pub success_soft: Color32,
    pub warning: Color32,
    pub warning_soft: Color32,
    pub danger: Color32,
    pub danger_soft: Color32,
    pub shadow: Color32,
    pub overlay: Color32,
    pub white: Color32,
}

impl Palette {
    pub fn light() -> Self {
        Self {
            dark: false,
            bg: Color32::from_rgb(0xF6, 0xF5, 0xF2),
            sidebar: Color32::from_rgb(0xFD, 0xFC, 0xFA),
            surface: Color32::from_rgb(0xFF, 0xFF, 0xFF),
            surface2: Color32::from_rgb(0xF2, 0xF0, 0xEC),
            surface3: Color32::from_rgb(0xE9, 0xE6, 0xE0),
            hover: Color32::from_rgb(0xF7, 0xF5, 0xF1),
            text: Color32::from_rgb(0x17, 0x18, 0x1C),
            text2: Color32::from_rgb(0x63, 0x64, 0x6C),
            text3: Color32::from_rgb(0x99, 0x99, 0xA2),
            border: Color32::from_rgb(0xE9, 0xE6, 0xE0),
            border_strong: Color32::from_rgb(0xD8, 0xD4, 0xCC),
            accent: Color32::from_rgb(0xFE, 0x2C, 0x55),
            accent_hover: Color32::from_rgb(0xE9, 0x1F, 0x47),
            accent_pressed: Color32::from_rgb(0xCF, 0x17, 0x3C),
            accent_soft: Color32::from_rgb(0xFF, 0xE8, 0xEC),
            accent_soft2: Color32::from_rgb(0xFF, 0xD6, 0xDE),
            teal: Color32::from_rgb(0x0E, 0xA5, 0x9C),
            teal_soft: Color32::from_rgb(0xE0, 0xF6, 0xF4),
            success: Color32::from_rgb(0x12, 0x94, 0x66),
            success_soft: Color32::from_rgb(0xE1, 0xF5, 0xEC),
            warning: Color32::from_rgb(0xC9, 0x7C, 0x0E),
            warning_soft: Color32::from_rgb(0xFF, 0xF2, 0xDC),
            danger: Color32::from_rgb(0xD1, 0x3E, 0x3E),
            danger_soft: Color32::from_rgb(0xFC, 0xE7, 0xE7),
            shadow: Color32::from_rgba_unmultiplied(23, 24, 28, 18),
            overlay: Color32::from_rgba_unmultiplied(23, 24, 28, 105),
            white: Color32::WHITE,
        }
    }

    pub fn dark() -> Self {
        Self {
            dark: true,
            bg: Color32::from_rgb(0x0F, 0x10, 0x14),
            sidebar: Color32::from_rgb(0x15, 0x16, 0x1B),
            surface: Color32::from_rgb(0x19, 0x1B, 0x21),
            surface2: Color32::from_rgb(0x22, 0x24, 0x2D),
            surface3: Color32::from_rgb(0x2C, 0x2E, 0x39),
            hover: Color32::from_rgb(0x1E, 0x20, 0x27),
            text: Color32::from_rgb(0xF4, 0xF3, 0xF0),
            text2: Color32::from_rgb(0xA8, 0xA9, 0xB4),
            text3: Color32::from_rgb(0x72, 0x74, 0x80),
            border: Color32::from_rgb(0x2A, 0x2C, 0x36),
            border_strong: Color32::from_rgb(0x3A, 0x3D, 0x4A),
            accent: Color32::from_rgb(0xFF, 0x3B, 0x61),
            accent_hover: Color32::from_rgb(0xFF, 0x50, 0x73),
            accent_pressed: Color32::from_rgb(0xE6, 0x2A, 0x50),
            accent_soft: Color32::from_rgb(0x3A, 0x1C, 0x27),
            accent_soft2: Color32::from_rgb(0x4D, 0x23, 0x31),
            teal: Color32::from_rgb(0x2D, 0xD4, 0xC8),
            teal_soft: Color32::from_rgb(0x16, 0x34, 0x36),
            success: Color32::from_rgb(0x3D, 0xD1, 0x94),
            success_soft: Color32::from_rgb(0x15, 0x34, 0x29),
            warning: Color32::from_rgb(0xF0, 0xB0, 0x4A),
            warning_soft: Color32::from_rgb(0x37, 0x2B, 0x16),
            danger: Color32::from_rgb(0xF0, 0x6B, 0x6B),
            danger_soft: Color32::from_rgb(0x3A, 0x1D, 0x21),
            shadow: Color32::from_rgba_unmultiplied(0, 0, 0, 70),
            overlay: Color32::from_rgba_unmultiplied(0, 0, 0, 150),
            white: Color32::from_rgb(0xFF, 0xFF, 0xFF),
        }
    }

    pub fn of(mode: ThemeMode) -> Self {
        match mode {
            ThemeMode::Light => Self::light(),
            ThemeMode::Dark => Self::dark(),
        }
    }

    pub fn card_shadow(&self) -> Shadow {
        Shadow {
            offset: [0, 2],
            blur: 12,
            spread: 0,
            color: self.shadow,
        }
    }

    pub fn modal_shadow(&self) -> Shadow {
        Shadow {
            offset: [0, 12],
            blur: 40,
            spread: 0,
            color: if self.dark {
                Color32::from_black_alpha(120)
            } else {
                Color32::from_rgba_unmultiplied(23, 24, 28, 48)
            },
        }
    }

    pub fn muted_on_accent(&self) -> Color32 {
        Color32::from_rgba_unmultiplied(255, 255, 255, 210)
    }
}

/// Apply palette + rounded native widget styling to egui.
pub fn apply_theme(ctx: &Context, mode: ThemeMode) {
    let p = Palette::of(mode);
    ctx.set_theme(match mode {
        ThemeMode::Light => ThemePreference::Light,
        ThemeMode::Dark => ThemePreference::Dark,
    });
    let mut v = if p.dark {
        egui::Visuals::dark()
    } else {
        egui::Visuals::light()
    };
    v.override_text_color = Some(p.text);
    v.panel_fill = p.bg;
    v.window_fill = p.surface;
    v.window_stroke = Stroke::new(1.0, p.border);
    v.window_corner_radius = CornerRadius::same(16);
    v.window_shadow = Shadow {
        offset: [0, 10],
        blur: 34,
        spread: 0,
        color: p.shadow,
    };
    v.popup_shadow = Shadow {
        offset: [0, 6],
        blur: 22,
        spread: 0,
        color: p.shadow,
    };
    v.menu_corner_radius = CornerRadius::same(12);
    v.extreme_bg_color = p.surface2;
    v.faint_bg_color = p.surface2;
    v.hyperlink_color = p.accent;
    v.warn_fg_color = p.warning;
    v.error_fg_color = p.danger;
    v.selection.bg_fill = p.accent_soft2;
    v.selection.stroke = Stroke::new(1.0, p.accent);
    v.text_cursor.stroke = Stroke::new(2.0, p.accent);

    let widgets = &mut v.widgets;
    widgets.noninteractive.bg_fill = p.surface;
    widgets.noninteractive.weak_bg_fill = p.surface;
    widgets.noninteractive.bg_stroke = Stroke::new(1.0, p.border);
    widgets.noninteractive.fg_stroke = Stroke::new(1.0, p.text2);
    widgets.noninteractive.corner_radius = CornerRadius::same(10);
    widgets.noninteractive.expansion = 0.0;

    widgets.inactive.bg_fill = p.surface2;
    widgets.inactive.weak_bg_fill = p.surface2;
    widgets.inactive.bg_stroke = Stroke::new(1.0, p.border);
    widgets.inactive.fg_stroke = Stroke::new(1.0, p.text);
    widgets.inactive.corner_radius = CornerRadius::same(9);
    widgets.inactive.expansion = 0.0;

    widgets.hovered.bg_fill = p.hover;
    widgets.hovered.weak_bg_fill = p.hover;
    widgets.hovered.bg_stroke = Stroke::new(1.0, p.border_strong);
    widgets.hovered.fg_stroke = Stroke::new(1.0, p.text);
    widgets.hovered.corner_radius = CornerRadius::same(9);
    widgets.hovered.expansion = 0.0;

    widgets.active.bg_fill = p.surface3;
    widgets.active.weak_bg_fill = p.surface3;
    widgets.active.bg_stroke = Stroke::new(1.0, p.accent);
    widgets.active.fg_stroke = Stroke::new(1.0, p.text);
    widgets.active.corner_radius = CornerRadius::same(9);
    widgets.active.expansion = 0.0;

    widgets.open.bg_fill = p.surface2;
    widgets.open.weak_bg_fill = p.surface2;
    widgets.open.bg_stroke = Stroke::new(1.0, p.border_strong);
    widgets.open.fg_stroke = Stroke::new(1.0, p.text);
    widgets.open.corner_radius = CornerRadius::same(9);
    widgets.open.expansion = 0.0;

    ctx.set_visuals_of(
        if p.dark {
            egui::Theme::Dark
        } else {
            egui::Theme::Light
        },
        v,
    );
    ctx.all_styles_mut(|style| {
        style.spacing.item_spacing = egui::vec2(8.0, 8.0);
        style.spacing.button_padding = egui::vec2(12.0, 7.0);
        style.spacing.scroll = egui::style::ScrollStyle::floating();
        style.animation_time = 0.12;
        style
            .text_styles
            .insert(egui::TextStyle::Body, font(14.0, Weight::Regular));
        style
            .text_styles
            .insert(egui::TextStyle::Button, font(14.0, Weight::Medium));
        style
            .text_styles
            .insert(egui::TextStyle::Heading, font(26.0, Weight::DisplayBold));
        style
            .text_styles
            .insert(egui::TextStyle::Small, font(12.0, Weight::Regular));
        style
            .text_styles
            .insert(egui::TextStyle::Monospace, FontId::monospace(12.5));
    });
}

// ---------------------------------------------------------------------------
// Formatting helpers shared by all pages
// ---------------------------------------------------------------------------

pub fn format_bytes(bytes: i64) -> String {
    if bytes <= 0 {
        return format!("0 {}", crate::i18n::unit("B"));
    }
    let b = bytes as f64;
    const UNIT_KEYS: [&str; 5] = ["B", "KB", "MB", "GB", "TB"];
    let mut value = b;
    let mut unit = 0;
    while value >= 1024.0 && unit < UNIT_KEYS.len() - 1 {
        value /= 1024.0;
        unit += 1;
    }
    let label = crate::i18n::unit(UNIT_KEYS[unit]);
    if unit == 0 {
        format!("{} {}", value as i64, label)
    } else if value >= 100.0 {
        format!("{:.0} {}", value, label)
    } else if value >= 10.0 {
        format!("{:.1} {}", value, label)
    } else {
        format!("{:.2} {}", value, label)
    }
}

pub fn format_speed(bytes_per_sec: i64) -> String {
    if bytes_per_sec <= 0 {
        format!(
            "0 {}{}",
            crate::i18n::unit("KB"),
            crate::i18n::unit("per_sec")
        )
    } else {
        format!(
            "{}{}",
            format_bytes(bytes_per_sec),
            crate::i18n::unit("per_sec")
        )
    }
}

pub fn format_count(n: i64) -> String {
    // Group thousands with a thin space, Russian style.
    let neg = n < 0;
    let digits = n.abs().to_string();
    let mut out = String::new();
    for (i, ch) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i) % 3 == 0 {
            out.push('\u{2009}');
        }
        out.push(ch);
    }
    if neg { format!("-{out}") } else { out }
}

pub fn plural_ru(n: i64, one: &str, few: &str, many: &str) -> String {
    let n_abs = n.abs();
    let form = if (11..=14).contains(&(n_abs % 100)) {
        many
    } else {
        match n_abs % 10 {
            1 => one,
            2..=4 => few,
            _ => many,
        }
    };
    format!("{} {}", format_count(n), form)
}

pub fn format_date(ts: Option<i64>) -> String {
    ts.and_then(|t| chrono::DateTime::from_timestamp(t, 0))
        .map(|d| {
            d.with_timezone(&chrono::Local)
                .format("%d.%m.%Y")
                .to_string()
        })
        .unwrap_or_else(|| "—".into())
}

pub fn format_datetime(ts: Option<i64>) -> String {
    ts.and_then(|t| chrono::DateTime::from_timestamp(t, 0))
        .map(|d| {
            d.with_timezone(&chrono::Local)
                .format("%d.%m.%Y, %H:%M")
                .to_string()
        })
        .unwrap_or_else(|| "—".into())
}

pub fn format_relative(ts: Option<i64>) -> String {
    let Some(ts) = ts else {
        return crate::i18n::t("ещё не обновлялось").into();
    };
    let now = chrono::Utc::now().timestamp();
    let diff = now - ts;
    let ago = |amount: i64, unit: &'static str| -> String {
        crate::i18n::unit("ago").replace("{time}", &crate::i18n::plural(amount, unit))
    };
    if diff < 0 {
        return crate::i18n::unit("just_now").into();
    }
    if diff < 60 {
        crate::i18n::unit("just_now").into()
    } else if diff < 3600 {
        ago(diff / 60, "minute")
    } else if diff < 86_400 {
        ago(diff / 3600, "hour")
    } else if diff < 86_400 * 30 {
        ago(diff / 86_400, "day")
    } else {
        format_date(Some(ts))
    }
}

pub fn format_duration(ms: Option<i64>) -> String {
    let total = ms.unwrap_or(0) / 1000;
    if total <= 0 {
        return "—".into();
    }
    if total >= 3600 {
        format!(
            "{}:{:02}:{:02}",
            total / 3600,
            (total % 3600) / 60,
            total % 60
        )
    } else {
        format!("{}:{:02}", total / 60, total % 60)
    }
}

/// Truncate with an ellipsis for canvas-painted text (no layout needed).
pub fn truncate_text(text: &str, max_chars: usize) -> String {
    let single = text.split_whitespace().collect::<Vec<_>>().join(" ");
    if single.chars().count() <= max_chars {
        single
    } else {
        let mut s: String = single.chars().take(max_chars.saturating_sub(1)).collect();
        s.push('…');
        s
    }
}

/// Deterministic accent hue for covers/avatars that have no downloaded image yet.
pub fn seed_color(seed: &str, dark: bool) -> (Color32, Color32) {
    let hash = seed.bytes().fold(2166136261u32, |acc, b| {
        (acc ^ b as u32).wrapping_mul(16777619)
    });
    let palettes_light = [
        (
            Color32::from_rgb(0xFF, 0xE3, 0xE8),
            Color32::from_rgb(0xFE, 0x2C, 0x55),
        ),
        (
            Color32::from_rgb(0xDD, 0xF3, 0xF1),
            Color32::from_rgb(0x0E, 0xA5, 0x9C),
        ),
        (
            Color32::from_rgb(0xE9, 0xE4, 0xFF),
            Color32::from_rgb(0x6D, 0x4A, 0xE8),
        ),
        (
            Color32::from_rgb(0xFF, 0xEE, 0xD8),
            Color32::from_rgb(0xDD, 0x84, 0x18),
        ),
        (
            Color32::from_rgb(0xDC, 0xEA, 0xFF),
            Color32::from_rgb(0x2E, 0x6F, 0xD9),
        ),
        (
            Color32::from_rgb(0xF8, 0xE1, 0xF0),
            Color32::from_rgb(0xC2, 0x3D, 0xA8),
        ),
    ];
    let palettes_dark = [
        (
            Color32::from_rgb(0x3A, 0x1C, 0x27),
            Color32::from_rgb(0xFF, 0x5C, 0x7D),
        ),
        (
            Color32::from_rgb(0x15, 0x34, 0x36),
            Color32::from_rgb(0x2D, 0xD4, 0xC8),
        ),
        (
            Color32::from_rgb(0x26, 0x20, 0x45),
            Color32::from_rgb(0x9B, 0x82, 0xF5),
        ),
        (
            Color32::from_rgb(0x37, 0x2B, 0x16),
            Color32::from_rgb(0xF0, 0xB0, 0x4A),
        ),
        (
            Color32::from_rgb(0x18, 0x2A, 0x47),
            Color32::from_rgb(0x5D, 0x9B, 0xFF),
        ),
        (
            Color32::from_rgb(0x38, 0x1D, 0x3F),
            Color32::from_rgb(0xE0, 0x70, 0xD8),
        ),
    ];
    let palettes = if dark {
        &palettes_dark
    } else {
        &palettes_light
    };
    palettes[(hash as usize) % palettes.len()]
}
