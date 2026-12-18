//! Icone vettoriali disegnate con il Painter di egui.

use eframe::egui;

use crate::i18n::Lang;

/// Icone dell'interfaccia.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Icon {
    Play,
    Pause,
    Target,
    Mask,
    Export,
    Settings,
    Sun,
    Moon,
}

/// Disegna l'icona centrata in `center`, dentro un quadrato di lato `size`.
pub fn paint(
    painter: &egui::Painter,
    icon: Icon,
    center: egui::Pos2,
    size: f32,
    color: egui::Color32,
    stroke: f32,
) {
    let r = size * 0.5;
    let line_stroke = egui::Stroke::new(stroke, color);
    let at = |x: f32, y: f32| egui::pos2(center.x + x * r, center.y + y * r);
    let line = |a, b| painter.line_segment([a, b], line_stroke);
    let spokes = |inner: f32, outer: f32| {
        for i in 0..8 {
            let a = std::f32::consts::TAU * i as f32 / 8.0;
            line(
                at(inner * a.cos(), inner * a.sin()),
                at(outer * a.cos(), outer * a.sin()),
            );
        }
    };

    match icon {
        Icon::Play => {
            painter.add(egui::Shape::convex_polygon(
                vec![at(-0.55, -0.75), at(-0.55, 0.75), at(0.75, 0.0)],
                color,
                egui::Stroke::NONE,
            ));
        }
        Icon::Pause => {
            let bar = egui::vec2(r * 0.32, r * 1.5);
            painter.rect_filled(
                egui::Rect::from_center_size(at(-0.32, 0.0), bar),
                0.0,
                color,
            );
            painter.rect_filled(egui::Rect::from_center_size(at(0.32, 0.0), bar), 0.0, color);
        }
        Icon::Target => {
            painter.circle_stroke(center, r * 0.85, line_stroke);
            painter.circle_filled(center, r * 0.15, color);
            for (dx, dy) in [(0.0, 1.0), (0.0, -1.0), (1.0, 0.0), (-1.0, 0.0)] {
                line(at(dx * 0.95, dy * 0.95), at(dx * 0.55, dy * 0.55));
            }
        }
        Icon::Mask => {
            painter.circle_stroke(center, r * 0.85, line_stroke);
            line(at(-0.8, -0.8), at(0.8, 0.8));
        }
        Icon::Export => {
            line(at(-0.1, 0.1), at(0.75, -0.75));
            line(at(0.75, -0.75), at(0.2, -0.75));
            line(at(0.75, -0.75), at(0.75, -0.2));
            painter.add(egui::Shape::line(
                vec![at(-0.8, -0.15), at(-0.8, 0.8), at(0.55, 0.8), at(0.55, 0.3)],
                line_stroke,
            ));
        }
        Icon::Settings => {
            painter.circle_stroke(center, r * 0.4, line_stroke);
            spokes(0.6, 0.9);
        }
        Icon::Sun => {
            painter.circle_stroke(center, r * 0.45, line_stroke);
            spokes(0.65, 0.95);
        }
        Icon::Moon => {
            let mut points = Vec::with_capacity(26);
            for i in 0..=12 {
                let a = (60.0 + 240.0 * i as f32 / 12.0).to_radians();
                points.push(at(0.85 * a.cos(), 0.85 * a.sin()));
            }
            for i in 0..=12 {
                let a = (300.0 - 240.0 * i as f32 / 12.0).to_radians();
                points.push(at(0.35 + 0.55 * a.cos(), 0.55 * a.sin()));
            }
            painter.add(egui::Shape::line(points, line_stroke));
        }
    }
}

/// Bandiera della lingua disegnata nel rettangolo dato.
pub fn paint_flag(painter: &egui::Painter, lang: Lang, rect: egui::Rect) {
    match lang {
        Lang::It => {
            let w = rect.width() / 3.0;
            let green = egui::Color32::from_rgb(0x00, 0x92, 0x46);
            let white = egui::Color32::WHITE;
            let red = egui::Color32::from_rgb(0xCE, 0x2B, 0x37);
            for (i, color) in [green, white, red].into_iter().enumerate() {
                let stripe = egui::Rect::from_min_size(
                    egui::pos2(rect.left() + w * i as f32, rect.top()),
                    egui::vec2(w + 0.5, rect.height()),
                );
                painter.rect_filled(stripe, 0.0, color);
            }
        }
        Lang::En => {
            let red = egui::Color32::from_rgb(0xCE, 0x11, 0x24);
            painter.rect_filled(rect, 0.0, egui::Color32::WHITE);
            let band_w = rect.width() * 0.2;
            let band_h = rect.height() * 0.2;
            painter.rect_filled(
                egui::Rect::from_center_size(rect.center(), egui::vec2(band_w, rect.height())),
                0.0,
                red,
            );
            painter.rect_filled(
                egui::Rect::from_center_size(rect.center(), egui::vec2(rect.width(), band_h)),
                0.0,
                red,
            );
        }
    }
}

/// Bottone con bandiera e tooltip; bordo accent se selezionato.
pub fn flag_button(
    ui: &mut egui::Ui,
    lang: Lang,
    selected: bool,
    accent: egui::Color32,
    border: egui::Color32,
    tooltip: &str,
) -> egui::Response {
    let (rect, response) = ui.allocate_exact_size(egui::vec2(26.0, 18.0), egui::Sense::click());
    let painter = ui.painter();
    let flag = rect.shrink(1.0);
    paint_flag(painter, lang, flag);
    if response.hovered() {
        painter.rect_filled(
            flag,
            0.0,
            ui.visuals().widgets.hovered.bg_fill.gamma_multiply(0.18),
        );
    }
    let (width, color) = if selected {
        (2.0, accent)
    } else {
        (1.0, border)
    };
    painter.rect_stroke(
        rect,
        2.0,
        egui::Stroke::new(width, color),
        egui::StrokeKind::Inside,
    );
    response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, tooltip));
    response.on_hover_text(tooltip)
}

/// Bottone quadrato con sola icona e tooltip.
pub fn button(ui: &mut egui::Ui, icon: Icon, tooltip: &str) -> egui::Response {
    let size = ui.spacing().interact_size.y.max(20.0);
    let (rect, response) = ui.allocate_exact_size(egui::vec2(size, size), egui::Sense::click());
    let color = ui.style().interact(&response).fg_stroke.color;
    paint(ui.painter(), icon, rect.center(), size * 0.6, color, 1.5);
    response.on_hover_text(tooltip)
}

#[cfg(test)]
mod tests {
    use super::*;

    const ALL: [Icon; 8] = [
        Icon::Play,
        Icon::Pause,
        Icon::Target,
        Icon::Mask,
        Icon::Export,
        Icon::Settings,
        Icon::Sun,
        Icon::Moon,
    ];

    #[test]
    fn every_icon_paints_without_panic() {
        egui::__run_test_ui(|ui| {
            let painter = ui.painter();
            for icon in ALL {
                paint(
                    painter,
                    icon,
                    egui::pos2(10.0, 10.0),
                    20.0,
                    egui::Color32::WHITE,
                    1.5,
                );
            }
        });
        assert_eq!(ALL.len(), 8);
    }

    #[test]
    fn both_flags_paint_without_panic() {
        egui::__run_test_ui(|ui| {
            let accent = egui::Color32::WHITE;
            let border = egui::Color32::GRAY;
            let _ = flag_button(ui, Lang::It, true, accent, border, "Italiano");
            let _ = flag_button(ui, Lang::En, false, accent, border, "English");
            paint_flag(
                ui.painter(),
                Lang::It,
                egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(26.0, 18.0)),
            );
            paint_flag(
                ui.painter(),
                Lang::En,
                egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(26.0, 18.0)),
            );
        });
    }
}
