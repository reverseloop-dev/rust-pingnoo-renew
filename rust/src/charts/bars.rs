//! Barre orizzontali min/medio/max per hop.

use eframe::egui;

use crate::model::HopData;
use crate::theme::Palette;

use super::{rtt_color, Thresholds};

/// Fondo scala delle barre: il picco maggiore o almeno 1.5× la soglia rossa.
fn scale_for(hops: &[HopData], th: &Thresholds) -> f64 {
    let peak = hops
        .iter()
        .filter(|h| h.max >= 0.0)
        .map(|h| h.max)
        .fold(0.0_f64, f64::max)
        * 1000.0;
    peak.max(th.rtt_bad * 1.5).max(1.0)
}

/// Una barra per hop con min/medio/max; clic per selezionare.
pub fn draw(
    ui: &mut egui::Ui,
    hops: &[HopData],
    palette: &Palette,
    th: &Thresholds,
    labels: &[String],
    selected: usize,
    sel: &mut usize,
) {
    const ROW_H: f32 = 14.0;
    const GAP: f32 = 6.0;
    const LABEL_W: f32 = 120.0;

    let width = ui.available_width().max(1.0);
    let pitch = ROW_H + GAP;
    let height = (hops.len() as f32 * pitch).max(1.0);
    let (rect, _) = ui.allocate_exact_size(egui::vec2(width, height), egui::Sense::hover());
    if hops.is_empty() {
        return;
    }

    let painter = ui.painter();
    let scale = scale_for(hops, th);
    let plot_left = rect.left() + LABEL_W;
    let plot_w = (rect.right() - plot_left).max(1.0);
    let x = |value_ms: f64| {
        plot_left + ((value_ms / scale).clamp(0.0, 1.0) as f32) * plot_w
    };

    for (row, hop) in hops.iter().enumerate() {
        let top = rect.top() + row as f32 * pitch;
        let row_rect = egui::Rect::from_min_size(
            egui::pos2(rect.left(), top),
            egui::vec2(rect.width(), ROW_H),
        );
        let response = ui.interact(row_rect, ui.scope_id().with(("bar", row)), egui::Sense::click());

        if let Some(label) = labels.get(row) {
            painter.text(
                egui::pos2(row_rect.left(), row_rect.center().y),
                egui::Align2::LEFT_CENTER,
                label,
                egui::FontId::proportional(13.0),
                palette.text,
            );
        }

        let track = egui::Rect::from_min_size(
            egui::pos2(plot_left, top + 2.0),
            egui::vec2(plot_w, 10.0),
        );
        painter.rect_filled(track, 2.0, palette.grid);

        if hop.max >= 0.0 {
            let min_ms = hop.min * 1000.0;
            let avg_ms = hop.avg * 1000.0;
            let max_ms = hop.max * 1000.0;
            let from = x(min_ms);
            let to = x(max_ms).max(from + 1.0);
            painter.rect_filled(
                egui::Rect::from_min_max(
                    egui::pos2(from, top + 2.0),
                    egui::pos2(to, top + 12.0),
                ),
                2.0,
                palette.muted.gamma_multiply(0.45),
            );
            let avg_x = x(avg_ms);
            painter.rect_filled(
                egui::Rect::from_center_size(
                    egui::pos2(avg_x, top + 7.0),
                    egui::vec2(3.0, ROW_H),
                ),
                0.0,
                rtt_color(avg_ms, th.rtt_warn, th.rtt_bad, palette),
            );
        }

        if row == selected {
            painter.rect_stroke(
                row_rect,
                0.0,
                egui::Stroke::new(1.0, palette.accent),
                egui::StrokeKind::Inside,
            );
        }
        if response.clicked() {
            *sel = row;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn thresholds() -> Thresholds {
        Thresholds {
            rtt_warn: 30.0,
            rtt_bad: 100.0,
            jitter_warn: 10.0,
            jitter_bad: 30.0,
            loss_warn: 1.0,
            loss_bad: 5.0,
        }
    }

    fn with_ui(mut f: impl FnMut(&mut egui::Ui)) {
        let ctx = egui::Context::default();
        let output = ctx.run_ui(egui::RawInput::default(), |ui| f(ui));
        output.drop_without_applying_deltas();
    }

    #[test]
    fn scale_covers_bad_threshold_and_peak() {
        let th = thresholds();
        assert_eq!(scale_for(&[], &th), 150.0);
        let mut hop = HopData::new(1, None);
        hop.record(0.0, Some(1.0));
        assert!(scale_for(&[hop], &th) >= 1000.0);
    }

    #[test]
    fn draw_handles_empty_and_sample_less_hops() {
        let palette = Palette::dark();
        let th = thresholds();
        let mut sel = 0;
        with_ui(|ui| {
            draw(ui, &[], &palette, &th, &[], 0, &mut sel);
        });

        let hops = [HopData::new(1, None), HopData::new(2, None)];
        let labels = vec!["a".to_owned(), "b".to_owned()];
        with_ui(|ui| {
            draw(ui, &hops, &palette, &th, &labels, 1, &mut sel);
        });
        assert_eq!(sel, 0);
    }
}
