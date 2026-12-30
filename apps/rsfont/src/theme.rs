//! Visual identity for RsFont.
//!
//! One palette per egui theme (light/dark), shared spacing and typography
//! tokens, and a system-adaptive theme mode. All foreground/background pairs
//! meet WCAG 2.2 AA contrast (at least 4.5:1).

use std::collections::BTreeMap;

use egui::style::{Selection, WidgetVisuals, Widgets};
use egui::{
    Color32, Context, CornerRadius, CursorIcon, FontFamily, FontId, Frame, Margin, Spacing, Stroke,
    Style, TextStyle, Theme, ThemePreference, vec2,
};

use crate::i18n::{self, Language};

/// Spacing scale (logical pixels).
pub const SPACE_XS: f32 = 4.0;
pub const SPACE_SM: f32 = 8.0;
pub const SPACE_MD: f32 = 12.0;
pub const SPACE_LG: f32 = 16.0;
pub const SPACE_XL: f32 = 24.0;
/// Shared corner radius for cards, buttons and inputs.
pub const RADIUS: u8 = 8;
/// Card inner and outer margins (logical pixels).
pub const CARD_MARGIN: i8 = 12;

/// Theme choice exposed in the top bar.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ThemeMode {
    /// Follow the operating system setting.
    #[default]
    System,
    /// Force the light palette.
    Light,
    /// Force the dark palette.
    Dark,
}

impl ThemeMode {
    /// All choices shown in the theme switcher.
    pub const ALL: [Self; 3] = [Self::System, Self::Light, Self::Dark];

    /// Localized label for this choice.
    pub fn label(self, lang: Language) -> String {
        i18n::text(
            lang,
            match self {
                Self::System => "theme-system",
                Self::Light => "theme-light",
                Self::Dark => "theme-dark",
            },
        )
    }

    /// Matching egui theme preference.
    pub fn preference(self) -> ThemePreference {
        match self {
            Self::System => ThemePreference::System,
            Self::Light => ThemePreference::Light,
            Self::Dark => ThemePreference::Dark,
        }
    }

    /// Applies the choice to the egui context.
    pub fn apply(self, ctx: &Context) {
        ctx.set_theme(self.preference());
    }
}

/// Semantic color tokens for one theme.
#[derive(Debug, Clone, Copy)]
pub struct Palette {
    pub canvas: Color32,
    pub panel: Color32,
    pub surface: Color32,
    pub text: Color32,
    pub weak: Color32,
    pub accent: Color32,
    pub accent_text: Color32,
    pub accent_fill: Color32,
    pub selection_bg: Color32,
    pub border: Color32,
    pub faint: Color32,
    pub extreme: Color32,
    pub warn: Color32,
    pub error: Color32,
    pub variable_bg: Color32,
    pub variable_fg: Color32,
    pub installed_bg: Color32,
    pub installed_fg: Color32,
}

impl Palette {
    fn light() -> Self {
        Self {
            canvas: Color32::from_rgb(0xF6, 0xF8, 0xFB),
            panel: Color32::from_rgb(0xFF, 0xFF, 0xFF),
            surface: Color32::from_rgb(0xFF, 0xFF, 0xFF),
            text: Color32::from_rgb(0x14, 0x21, 0x3D),
            weak: Color32::from_rgb(0x47, 0x55, 0x69),
            accent: Color32::from_rgb(0x24, 0x54, 0xB8),
            accent_text: Color32::from_rgb(0xFF, 0xFF, 0xFF),
            accent_fill: Color32::from_rgb(0x24, 0x54, 0xB8),
            selection_bg: Color32::from_rgb(0xDB, 0xE7, 0xFD),
            border: Color32::from_rgb(0xD8, 0xDE, 0xE9),
            faint: Color32::from_rgb(0xEE, 0xF2, 0xF7),
            extreme: Color32::from_rgb(0xF3, 0xF6, 0xFA),
            warn: Color32::from_rgb(0x9A, 0x5B, 0x00),
            error: Color32::from_rgb(0xC6, 0x28, 0x28),
            variable_bg: Color32::from_rgb(0xE8, 0xE0, 0xFB),
            variable_fg: Color32::from_rgb(0x4C, 0x2A, 0x93),
            installed_bg: Color32::from_rgb(0xDC, 0xF3, 0xE6),
            installed_fg: Color32::from_rgb(0x14, 0x53, 0x2D),
        }
    }

    fn dark() -> Self {
        Self {
            canvas: Color32::from_rgb(0x16, 0x1A, 0x22),
            panel: Color32::from_rgb(0x1E, 0x24, 0x30),
            surface: Color32::from_rgb(0x23, 0x2A, 0x37),
            text: Color32::from_rgb(0xED, 0xF1, 0xF7),
            weak: Color32::from_rgb(0xA8, 0xB3, 0xC5),
            accent: Color32::from_rgb(0x8F, 0xB2, 0xFF),
            accent_text: Color32::from_rgb(0xFF, 0xFF, 0xFF),
            accent_fill: Color32::from_rgb(0x35, 0x66, 0xD0),
            selection_bg: Color32::from_rgb(0x29, 0x40, 0x6B),
            border: Color32::from_rgb(0x35, 0x3E, 0x4E),
            faint: Color32::from_rgb(0x1E, 0x24, 0x30),
            extreme: Color32::from_rgb(0x12, 0x16, 0x1D),
            warn: Color32::from_rgb(0xFF, 0xB4, 0x54),
            error: Color32::from_rgb(0xFF, 0x7A, 0x7A),
            variable_bg: Color32::from_rgb(0x35, 0x29, 0x4F),
            variable_fg: Color32::from_rgb(0xDE, 0xC9, 0xFF),
            installed_bg: Color32::from_rgb(0x1C, 0x3A, 0x2B),
            installed_fg: Color32::from_rgb(0x9B, 0xE3, 0xB8),
        }
    }
}

/// Semantic palette active in `ctx`.
#[must_use]
pub fn palette(ctx: &Context) -> Palette {
    match ctx.theme() {
        Theme::Light => Palette::light(),
        Theme::Dark => Palette::dark(),
    }
}

/// Installs the RsFont styles into `ctx` and applies `mode`.
pub fn configure(ctx: &Context, mode: ThemeMode) {
    apply_visuals(ctx, Theme::Light, Palette::light());
    apply_visuals(ctx, Theme::Dark, Palette::dark());
    ctx.all_styles_mut(apply_style);
    mode.apply(ctx);
}

/// Card frame used for grouped panels.
pub fn card_frame(ctx: &Context) -> Frame {
    let p = palette(ctx);
    let style = ctx.style_of(ctx.theme());
    Frame::group(&style)
        .fill(p.surface)
        .stroke(Stroke::new(1.0, p.border))
        .corner_radius(CornerRadius::same(RADIUS))
        .inner_margin(Margin::same(CARD_MARGIN))
        .outer_margin(Margin::symmetric(0, 4))
}

/// Framed stage for the font specimen, with tighter padding to keep the
/// details panel compact.
pub fn specimen_frame(ctx: &Context) -> Frame {
    let p = palette(ctx);
    let style = ctx.style_of(ctx.theme());
    Frame::group(&style)
        .fill(p.canvas)
        .stroke(Stroke::new(1.0, p.border))
        .corner_radius(CornerRadius::same(RADIUS))
        .inner_margin(Margin::symmetric(10, 6))
}

fn apply_style(style: &mut Style) {
    style.spacing = Spacing {
        item_spacing: vec2(SPACE_SM, SPACE_XS),
        button_padding: vec2(SPACE_MD, 3.0),
        interact_size: vec2(40.0, 22.0),
        slider_width: 180.0,
        slider_rail_height: 6.0,
        combo_width: 140.0,
        ..style.spacing.clone()
    };
    style.text_styles = text_styles();
}

fn text_styles() -> BTreeMap<TextStyle, FontId> {
    let proportional = FontFamily::Proportional;
    [
        (TextStyle::Heading, FontId::new(20.0, proportional.clone())),
        (TextStyle::Body, FontId::new(13.5, proportional.clone())),
        (TextStyle::Button, FontId::new(13.5, proportional.clone())),
        (TextStyle::Small, FontId::new(11.0, proportional)),
        (
            TextStyle::Monospace,
            FontId::new(12.0, FontFamily::Monospace),
        ),
    ]
    .into()
}

fn apply_visuals(ctx: &Context, theme: Theme, p: Palette) {
    let dark_mode = theme == Theme::Dark;
    let border = Stroke::new(1.0, p.border);
    let accent_stroke = Stroke::new(1.5, p.accent);
    let mut visuals = theme.default_visuals();
    visuals.dark_mode = dark_mode;
    visuals.panel_fill = p.panel;
    visuals.window_fill = p.panel;
    visuals.window_stroke = border;
    visuals.faint_bg_color = p.faint;
    visuals.extreme_bg_color = p.extreme;
    visuals.text_edit_bg_color = Some(p.surface);
    visuals.weak_text_color = Some(p.weak);
    visuals.warn_fg_color = p.warn;
    visuals.error_fg_color = p.error;
    visuals.hyperlink_color = p.accent;
    visuals.selection = Selection {
        bg_fill: p.selection_bg,
        stroke: Stroke::new(1.0, p.text),
    };
    visuals.window_corner_radius = CornerRadius::same(RADIUS);
    visuals.menu_corner_radius = CornerRadius::same(6);
    visuals.collapsing_header_frame = true;
    visuals.slider_trailing_fill = true;
    visuals.interact_cursor = Some(CursorIcon::PointingHand);
    visuals.table.striped = true;
    visuals.table.stripe_fill = Some(p.faint);
    visuals.table.header_fill = p.panel;
    visuals.table.selected_row_fill = Some(p.selection_bg);
    visuals.table.hovered_row_fill = Some(p.faint);
    visuals.widgets = widgets(p, border, accent_stroke);
    ctx.set_style_of(
        theme,
        Style {
            visuals,
            ..theme.default_style()
        },
    );
}

fn widgets(p: Palette, border: Stroke, accent_stroke: Stroke) -> Widgets {
    let radius = CornerRadius::same(RADIUS);
    Widgets {
        noninteractive: WidgetVisuals {
            weak_bg_fill: p.panel,
            bg_fill: p.canvas,
            bg_stroke: border,
            fg_stroke: Stroke::new(1.0, p.text),
            corner_radius: radius,
            expansion: 0.0,
        },
        inactive: WidgetVisuals {
            weak_bg_fill: p.faint,
            bg_fill: p.surface,
            bg_stroke: border,
            fg_stroke: Stroke::new(1.0, p.text),
            corner_radius: radius,
            expansion: 0.0,
        },
        hovered: WidgetVisuals {
            weak_bg_fill: p.selection_bg,
            bg_fill: p.selection_bg,
            bg_stroke: accent_stroke,
            fg_stroke: Stroke::new(1.0, p.text),
            corner_radius: radius,
            expansion: 0.0,
        },
        active: WidgetVisuals {
            weak_bg_fill: p.accent_fill,
            bg_fill: p.accent_fill,
            bg_stroke: accent_stroke,
            fg_stroke: Stroke::new(1.0, p.accent_text),
            corner_radius: radius,
            expansion: 0.0,
        },
        open: WidgetVisuals {
            weak_bg_fill: p.selection_bg,
            bg_fill: p.surface,
            bg_stroke: accent_stroke,
            fg_stroke: Stroke::new(1.0, p.text),
            corner_radius: radius,
            expansion: 0.0,
        },
    }
}

/// Accent button with guaranteed-contrast label, used for primary actions.
pub fn primary_button<'a>(ctx: &Context, label: impl Into<String>) -> egui::Button<'a> {
    let p = palette(ctx);
    egui::Button::new(egui::RichText::new(label).color(p.accent_text).strong())
        .fill(p.accent_fill)
        .stroke(Stroke::new(1.0, p.accent_fill))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn luminance(c: Color32) -> f32 {
        let channel = |byte: u8| {
            let v = f32::from(byte) / 255.0;
            if v <= 0.04045 {
                v / 12.92
            } else {
                ((v + 0.055) / 1.055).powf(2.4)
            }
        };
        0.2126 * channel(c.r()) + 0.7152 * channel(c.g()) + 0.0722 * channel(c.b())
    }

    fn contrast(a: Color32, b: Color32) -> f32 {
        let (hi, lo) = if luminance(a) >= luminance(b) {
            (luminance(a), luminance(b))
        } else {
            (luminance(b), luminance(a))
        };
        (hi + 0.05) / (lo + 0.05)
    }

    #[test]
    fn both_palettes_meet_wcag_aa_contrast() {
        for p in [Palette::light(), Palette::dark()] {
            let pairs = [
                ("text on panel", p.text, p.panel),
                ("text on canvas", p.text, p.canvas),
                ("text on surface", p.text, p.surface),
                ("weak on panel", p.weak, p.panel),
                ("weak on canvas", p.weak, p.canvas),
                ("accent text on fill", p.accent_text, p.accent_fill),
                ("text on selection", p.text, p.selection_bg),
                ("warn on panel", p.warn, p.panel),
                ("error on panel", p.error, p.panel),
                ("variable badge", p.variable_fg, p.variable_bg),
                ("installed badge", p.installed_fg, p.installed_bg),
            ];
            for (name, fg, bg) in pairs {
                assert!(
                    contrast(fg, bg) >= 4.5,
                    "{name} fails WCAG AA contrast ({:.2}:1)",
                    contrast(fg, bg)
                );
            }
        }
    }

    #[test]
    fn theme_labels_follow_language() {
        assert_eq!(ThemeMode::System.label(Language::English), "System");
        assert_eq!(ThemeMode::Dark.label(Language::Spanish), "Oscuro");
        assert_eq!(ThemeMode::Light.label(Language::Spanish), "Claro");
    }
}
