//! Temi dark/yellow: palette e stile egui.

use eframe::egui;
use serde::{Deserialize, Serialize};

/// Tema selezionabile dall'utente.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub enum Theme {
    Dark,
    Yellow,
}

impl Theme {
    pub fn label(self) -> &'static str {
        match self {
            Theme::Dark => "Scuro",
            Theme::Yellow => "Giallo",
        }
    }
}

/// Colori di un tema; `mix` serve alle transizioni fra temi.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Palette {
    pub base: egui::Color32,
    pub panel: egui::Color32,
    pub elevated: egui::Color32,
    pub border: egui::Color32,
    pub text: egui::Color32,
    pub muted: egui::Color32,
    pub grid: egui::Color32,
    pub accent: egui::Color32,
    pub chart_bg: egui::Color32,
    pub ok: egui::Color32,
    pub warn: egui::Color32,
    pub bad: egui::Color32,
    pub lost: egui::Color32,
    /// Freccia di collasso: fucsia, fuori dalla scala dei grafici.
    pub collapse: egui::Color32,
}

impl Palette {
    pub fn dark() -> Self {
        Self {
            base: egui::Color32::from_rgb(0x11, 0x13, 0x17),
            panel: egui::Color32::from_rgb(0x18, 0x1B, 0x20),
            elevated: egui::Color32::from_rgb(0x20, 0x24, 0x2B),
            border: egui::Color32::from_rgb(0x2C, 0x32, 0x3B),
            text: egui::Color32::from_rgb(0xE6, 0xE9, 0xEF),
            muted: egui::Color32::from_rgb(0x8A, 0x93, 0xA0),
            grid: egui::Color32::from_rgb(0x23, 0x27, 0x2E),
            accent: egui::Color32::from_rgb(0x4C, 0xC2, 0xFF),
            chart_bg: egui::Color32::BLACK,
            ok: egui::Color32::from_rgb(0x3D, 0xDC, 0x84),
            warn: egui::Color32::from_rgb(0xF5, 0xB8, 0x4B),
            bad: egui::Color32::from_rgb(0xFF, 0x5C, 0x5C),
            lost: egui::Color32::from_rgb(0x6E, 0x77, 0x83),
            collapse: egui::Color32::from_rgb(0x9A, 0xA3, 0xAF),
        }
    }

    pub fn yellow() -> Self {
        Self {
            base: egui::Color32::from_rgb(0xF6, 0xF1, 0xE3),
            panel: egui::Color32::from_rgb(0xFF, 0xFB, 0xF0),
            elevated: egui::Color32::from_rgb(0xFF, 0xFF, 0xFF),
            border: egui::Color32::from_rgb(0xE2, 0xD8, 0xBE),
            text: egui::Color32::from_rgb(0x1E, 0x1B, 0x14),
            muted: egui::Color32::from_rgb(0x6E, 0x63, 0x50),
            grid: egui::Color32::from_rgb(0xE6, 0xDC, 0xC4),
            accent: egui::Color32::from_rgb(0xB2, 0x6A, 0x00),
            chart_bg: egui::Color32::from_rgb(0xFF, 0xFC, 0xF2),
            ok: egui::Color32::from_rgb(0x2F, 0x7D, 0x46),
            warn: egui::Color32::from_rgb(0xA8, 0x6A, 0x00),
            bad: egui::Color32::from_rgb(0xB3, 0x26, 0x1E),
            lost: egui::Color32::from_rgb(0x8A, 0x80, 0x70),
            collapse: egui::Color32::from_rgb(0x6B, 0x72, 0x80),
        }
    }

    /// Interpolazione lineare per canale; `t` viene limitato a 0..=1.
    pub fn mix(&self, other: &Palette, t: f32) -> Palette {
        let t = t.clamp(0.0, 1.0);
        let mix = |a: egui::Color32, b: egui::Color32| {
            let f = |a: u8, b: u8| (a as f32 + (b as f32 - a as f32) * t).round() as u8;
            egui::Color32::from_rgb(f(a.r(), b.r()), f(a.g(), b.g()), f(a.b(), b.b()))
        };
        Palette {
            base: mix(self.base, other.base),
            panel: mix(self.panel, other.panel),
            elevated: mix(self.elevated, other.elevated),
            border: mix(self.border, other.border),
            text: mix(self.text, other.text),
            muted: mix(self.muted, other.muted),
            grid: mix(self.grid, other.grid),
            accent: mix(self.accent, other.accent),
            chart_bg: mix(self.chart_bg, other.chart_bg),
            ok: mix(self.ok, other.ok),
            warn: mix(self.warn, other.warn),
            bad: mix(self.bad, other.bad),
            lost: mix(self.lost, other.lost),
            collapse: mix(self.collapse, other.collapse),
        }
    }
}

/// Applica palette e spaziature al contesto egui.
pub fn apply(ctx: &egui::Context, p: &Palette) {
    let visuals = visuals_for(p);
    ctx.global_style_mut(|s| {
        s.visuals = visuals.clone();
        for (style, size) in [
            (egui::TextStyle::Body, 15.0),
            (egui::TextStyle::Button, 15.0),
            (egui::TextStyle::Monospace, 15.0),
            (egui::TextStyle::Small, 13.0),
            (egui::TextStyle::Heading, 18.0),
        ] {
            s.text_styles.entry(style).or_default().size = size;
        }
        s.spacing.item_spacing = egui::vec2(8.0, 8.0);
        s.spacing.button_padding = egui::vec2(12.0, 8.0);
        s.spacing.window_margin = egui::Margin::same(12);
        s.spacing.menu_margin = egui::Margin::same(8);
        s.spacing.indent = 20.0;
    });
    ctx.set_visuals(visuals);
}

const WIDGET_RADIUS: u8 = 5;
const WINDOW_RADIUS: u8 = 9;

fn visuals_for(p: &Palette) -> egui::Visuals {
    use egui::{CornerRadius, Stroke, style::WidgetVisuals};

    let light = p.base.r() as u32 + p.base.g() as u32 + p.base.b() as u32 > 383;
    let mut v = if light {
        egui::Visuals::light()
    } else {
        egui::Visuals::dark()
    };

    let widget = |bg: egui::Color32, fg: egui::Color32, stroke: egui::Color32| WidgetVisuals {
        bg_fill: bg,
        weak_bg_fill: bg,
        bg_stroke: Stroke::new(1.0, stroke),
        corner_radius: CornerRadius::same(WIDGET_RADIUS),
        fg_stroke: Stroke::new(1.0, fg),
        expansion: 0.0,
    };

    v.widgets = egui::style::Widgets {
        noninteractive: widget(p.panel, p.muted, p.border),
        inactive: widget(p.panel, p.text, p.border),
        hovered: widget(p.elevated, p.text, p.accent),
        active: widget(p.elevated, p.accent, p.accent),
        open: widget(p.elevated, p.text, p.border),
    };
    v.override_text_color = Some(p.text);
    v.panel_fill = p.panel;
    v.window_fill = p.panel;
    v.window_stroke = Stroke::new(1.0, p.border);
    v.window_corner_radius = CornerRadius::same(WINDOW_RADIUS);
    v.menu_corner_radius = CornerRadius::same(WINDOW_RADIUS);
    v.extreme_bg_color = p.base;
    v.faint_bg_color = p.elevated;
    v.selection = egui::style::Selection {
        bg_fill: p.accent.gamma_multiply(0.35),
        stroke: Stroke::new(1.0, p.accent),
    };
    v.hyperlink_color = p.accent;
    v.warn_fg_color = p.warn;
    v.error_fg_color = p.bad;
    v
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dark_palette_uses_layered_backgrounds() {
        let p = Palette::dark();
        assert_eq!(p.base, egui::Color32::from_rgb(0x11, 0x13, 0x17));
        assert_eq!(p.panel, egui::Color32::from_rgb(0x18, 0x1B, 0x20));
        assert_eq!(p.elevated, egui::Color32::from_rgb(0x20, 0x24, 0x2B));
        assert_eq!(p.chart_bg, egui::Color32::BLACK);
    }

    #[test]
    fn mix_interpolates_and_clamps() {
        let (dark, yellow) = (Palette::dark(), Palette::yellow());
        assert_eq!(dark.mix(&yellow, 0.0).base, dark.base);
        assert_eq!(dark.mix(&yellow, 1.0).base, yellow.base);
        assert_eq!(dark.mix(&yellow, 2.0).base, dark.mix(&yellow, 1.0).base);
    }

    #[test]
    fn collapse_arrow_color_is_unique_and_theme_specific() {
        for palette in [Palette::dark(), Palette::yellow()] {
            for scale in [
                palette.ok,
                palette.warn,
                palette.bad,
                palette.lost,
                palette.accent,
            ] {
                assert_ne!(palette.collapse, scale);
            }
            for old in [
                egui::Color32::from_rgb(0xFF, 0x2B, 0xD6),
                egui::Color32::from_rgb(0xC4, 0x00, 0x9A),
                egui::Color32::from_rgb(0xA7, 0x8B, 0xFA),
                egui::Color32::from_rgb(0x7C, 0x5C, 0xD6),
            ] {
                assert_ne!(palette.collapse, old);
            }
        }
        assert_eq!(
            Palette::dark().collapse,
            egui::Color32::from_rgb(0x9A, 0xA3, 0xAF)
        );
        assert_eq!(
            Palette::yellow().collapse,
            egui::Color32::from_rgb(0x6B, 0x72, 0x80)
        );
    }

    #[test]
    fn theme_labels_are_italian() {
        assert_eq!(Theme::Dark.label(), "Scuro");
        assert_eq!(Theme::Yellow.label(), "Giallo");
    }

    #[test]
    fn apply_sets_readable_text_sizes() {
        let ctx = egui::Context::default();
        apply(&ctx, &Palette::dark());
        ctx.global_style_mut(|s| {
            let size = |style: egui::TextStyle| s.text_styles.get(&style).map_or(0.0, |f| f.size);
            assert_eq!(size(egui::TextStyle::Body), 15.0);
            assert_eq!(size(egui::TextStyle::Button), 15.0);
            assert_eq!(size(egui::TextStyle::Monospace), 15.0);
            assert_eq!(size(egui::TextStyle::Small), 13.0);
            assert_eq!(size(egui::TextStyle::Heading), 18.0);
        });
    }
}
