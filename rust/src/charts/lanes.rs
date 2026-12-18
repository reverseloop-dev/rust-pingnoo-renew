//! Corsie orizzontali per hop con scala cromatica e cache.

use eframe::egui;

use crate::model::HopData;
use crate::theme::Palette;

use super::{bucketize_metric, rtt_color, Bucket, Metric, Thresholds};
use crate::i18n::Lang;

/// Hop sotto il puntatore, con il testo del tooltip.
pub struct Hover {
    pub row: usize,
    pub text: String,
}

/// `(version, gen, t0 bits, t1 bits, cols, hops.len())`.
type Key = (u64, u64, u64, u64, u64, u64);

pub struct Lanes {
    metric: Metric,
    key: Option<Key>,
    view: (f64, f64),
    rows: Vec<Vec<Option<Bucket>>>,
    recomputations: u64,
}

impl Default for Lanes {
    fn default() -> Self {
        Self::new(Metric::Rtt)
    }
}

impl Lanes {
    pub fn new(metric: Metric) -> Self {
        Self {
            metric,
            key: None,
            view: (0.0, 0.0),
            rows: Vec::new(),
            recomputations: 0,
        }
    }

    pub fn recomputations(&self) -> u64 {
        self.recomputations
    }

    fn thresholds(&self, th: &Thresholds) -> (f64, f64) {
        match self.metric {
            Metric::Rtt => (th.rtt_warn, th.rtt_bad),
            Metric::Jitter => (th.jitter_warn, th.jitter_bad),
        }
    }

    pub fn update(
        &mut self,
        hops: &[HopData],
        view: (f64, f64),
        cols: usize,
        version: u64,
        gen: u64,
    ) {
        self.view = view;
        let key = (
            version,
            gen,
            view.0.to_bits(),
            view.1.to_bits(),
            cols as u64,
            hops.len() as u64,
        );
        if self.key == Some(key) {
            return;
        }
        self.key = Some(key);
        self.rows = hops
            .iter()
            .map(|hop| bucketize_metric(&hop.samples, view.0, view.1, cols, self.metric))
            .collect();
        self.recomputations += 1;
    }

    #[allow(clippy::too_many_arguments)]
    pub fn draw(
        &self,
        ui: &mut egui::Ui,
        palette: &Palette,
        th: &Thresholds,
        labels: &[String],
        selected: usize,
        sel: &mut usize,
        started_epoch: Option<u64>,
    ) -> Option<Hover> {
        self.draw_lang(
            ui,
            palette,
            th,
            labels,
            selected,
            sel,
            started_epoch,
            Lang::It,
        )
    }

    #[allow(clippy::too_many_arguments)]
    pub fn draw_lang(
        &self,
        ui: &mut egui::Ui,
        palette: &Palette,
        th: &Thresholds,
        labels: &[String],
        selected: usize,
        sel: &mut usize,
        started_epoch: Option<u64>,
        lang: Lang,
    ) -> Option<Hover> {
        const ROW_H: f32 = 16.0;
        const GAP: f32 = 2.0;
        const LABEL_W: f32 = 120.0;
        const AXIS_H: f32 = 18.0;

        let ticks = axis_ticks(self.view);
        let width = ui.available_width().max(1.0);
        let rows_h = (self.rows.len() as f32 * (ROW_H + GAP)).max(1.0);
        let body_h = if self.rows.is_empty() || ticks.is_empty() {
            rows_h
        } else {
            rows_h + AXIS_H
        };
        let (rect, _) = ui.allocate_exact_size(egui::vec2(width, body_h), egui::Sense::hover());
        if self.rows.is_empty() {
            return None;
        }

        let painter = ui.painter();
        let plot_left = rect.left() + LABEL_W;
        let plot_width = (rect.right() - plot_left).max(1.0);
        painter.rect_filled(
            egui::Rect::from_min_size(
                egui::pos2(plot_left, rect.top()),
                egui::vec2(plot_width, body_h),
            ),
            0.0,
            palette.chart_bg,
        );

        let (warn, bad) = self.thresholds(th);
        let mut hover = None;
        for (row, buckets) in self.rows.iter().enumerate() {
            let top = rect.top() + row as f32 * (ROW_H + GAP);
            let row_rect = egui::Rect::from_min_size(
                egui::pos2(rect.left(), top),
                egui::vec2(rect.width(), ROW_H),
            );
            let response = ui.interact(
                row_rect,
                ui.scope_id().with(("lane", row)),
                egui::Sense::click(),
            );

            if let Some(label) = labels.get(row) {
                painter.text(
                    egui::pos2(row_rect.left(), row_rect.center().y),
                    egui::Align2::LEFT_CENTER,
                    label,
                    egui::FontId::proportional(13.0),
                    palette.text,
                );
            }

            let cell_w = plot_width / buckets.len().max(1) as f32;
            for (col, bucket) in buckets.iter().enumerate() {
                let Some(bucket) = bucket else { continue };
                let cell = egui::Rect::from_min_size(
                    egui::pos2(plot_left + col as f32 * cell_w, row_rect.top()),
                    egui::vec2(cell_w.max(1.0), ROW_H),
                );
                if let Some(color) = cell_color(bucket, warn, bad, palette) {
                    painter.rect_filled(cell, 0.0, color);
                } else if bucket.lost {
                    painter.rect_filled(cell, 0.0, palette.chart_bg);
                }
                if bucket.lost {
                    let cross = cell.shrink(4.0);
                    let stroke = egui::Stroke::new(1.0, palette.lost.gamma_multiply(0.75));
                    painter.line_segment([cross.left_top(), cross.right_bottom()], stroke);
                    painter.line_segment([cross.right_top(), cross.left_bottom()], stroke);
                }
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
            if response.hovered() {
                if let Some(pos) = response.hover_pos() {
                    let col = column_at(pos.x, plot_left, cell_w, buckets.len());
                    if let Some(Some(bucket)) = buckets.get(col) {
                        hover = Some(Hover {
                            row,
                            text: cell_text(labels, row, bucket, started_epoch, lang),
                        });
                    }
                }
            }
        }

        if !ticks.is_empty() {
            let axis_top = rect.top() + self.rows.len() as f32 * (ROW_H + GAP);
            let line_y = axis_top + 3.0;
            let line_stroke = egui::Stroke::new(1.0, palette.grid);
            painter.line_segment(
                [
                    egui::pos2(plot_left, line_y),
                    egui::pos2(plot_left + plot_width, line_y),
                ],
                line_stroke,
            );
            let span = (self.view.1 - self.view.0).max(1e-9);
            for (i, (t, label)) in ticks.iter().enumerate() {
                let x = plot_left + ((t - self.view.0) / span) as f32 * plot_width;
                painter.line_segment(
                    [egui::pos2(x, line_y), egui::pos2(x, line_y + 3.0)],
                    egui::Stroke::new(1.0, palette.muted),
                );
                let anchor = if i == 0 {
                    egui::Align2::LEFT_CENTER
                } else if i + 1 == ticks.len() {
                    egui::Align2::RIGHT_CENTER
                } else {
                    egui::Align2::CENTER_CENTER
                };
                painter.text(
                    egui::pos2(x, axis_top + 11.0),
                    anchor,
                    label,
                    egui::FontId::monospace(11.0),
                    palette.muted,
                );
            }
        }
        hover
    }
}

/// Colore della cella; `None` quando la croce del timeout vince sul colore.
fn cell_color(bucket: &Bucket, warn: f64, bad: f64, palette: &Palette) -> Option<egui::Color32> {
    if bucket.lost || bucket.max_ms < 0.0 {
        None
    } else {
        Some(rtt_color(bucket.max_ms, warn, bad, palette))
    }
}

/// Colonna sotto `x`, saturata a `0..cols`.
pub fn column_at(x: f32, left: f32, cell_w: f32, cols: usize) -> usize {
    if cols == 0 || cell_w <= 0.0 {
        return 0;
    }
    ((x - left) / cell_w).floor().clamp(0.0, (cols - 1) as f32) as usize
}

/// Cinque tick `(istante, etichetta)` relativi alla fine della finestra;
/// vuoto se la finestra è vuota o non valida.
pub fn axis_ticks(view: (f64, f64)) -> Vec<(f64, String)> {
    let (t0, t1) = view;
    if !t0.is_finite() || !t1.is_finite() || t1 <= t0 {
        return Vec::new();
    }
    let span = t1 - t0;
    (0..=4)
        .map(|i| {
            let rel = span * (f64::from(i) / 4.0 - 1.0);
            (t1 + rel, format!("{rel:.0} s"))
        })
        .collect()
}

/// Ora UTC `HH:MM:SS` dai secondi epoch.
pub fn clock_utc(epoch_secs: u64) -> String {
    let secs = epoch_secs % 86_400;
    format!(
        "{:02}:{:02}:{:02}",
        secs / 3600,
        (secs % 3600) / 60,
        secs % 60
    )
}

fn cell_text(
    labels: &[String],
    row: usize,
    bucket: &Bucket,
    started_epoch: Option<u64>,
    lang: Lang,
) -> String {
    let name = labels.get(row).map_or("hop", String::as_str);
    let values = if bucket.min_ms >= 0.0 {
        format!(
            "{}..{} ms",
            super::fmt_ms(bucket.min_ms),
            super::fmt_ms(bucket.max_ms)
        )
    } else {
        lang.tr("perso").to_owned()
    };
    let mut text = format!("{name} — {values} · t={:.1} s", bucket.t);
    if bucket.lost {
        text.push_str(" · ");
        text.push_str(lang.tr("pacchetto perso"));
    }
    if let Some(start) = started_epoch {
        let secs = start.saturating_add(bucket.t.round() as u64);
        text.push_str(&format!(" · {}", clock_utc(secs)));
    }
    text
}

#[cfg(test)]
mod tests {
    use super::*;

    fn with_ui(mut f: impl FnMut(&mut egui::Ui)) {
        let ctx = egui::Context::default();
        let output = ctx.run_ui(egui::RawInput::default(), |ui| f(ui));
        output.drop_without_applying_deltas();
    }

    fn hop(ttl: u16) -> HopData {
        let mut hop = HopData::new(ttl, None);
        for i in 0..10 {
            hop.record(f64::from(i), Some(0.010));
        }
        hop
    }

    #[test]
    fn update_reuses_cache_when_key_is_unchanged() {
        let mut lanes = Lanes::new(Metric::Rtt);
        let hops = [hop(1), hop(2)];
        lanes.update(&hops, (0.0, 10.0), 20, 5, 0);
        assert_eq!(lanes.recomputations(), 1);
        lanes.update(&hops, (0.0, 10.0), 20, 5, 0);
        assert_eq!(lanes.recomputations(), 1);
    }

    #[test]
    fn threshold_change_invalidates_cache() {
        let mut lanes = Lanes::new(Metric::Rtt);
        let hops = [hop(1)];
        lanes.update(&hops, (0.0, 10.0), 20, 5, 0);
        lanes.update(&hops, (0.0, 10.0), 20, 5, 1);
        assert_eq!(lanes.recomputations(), 2);
    }

    #[test]
    fn row_index_maps_to_hop() {
        let palette = Palette::dark();
        let th = Thresholds {
            rtt_warn: 30.0,
            rtt_bad: 100.0,
            jitter_warn: 10.0,
            jitter_bad: 30.0,
            loss_warn: 1.0,
            loss_bad: 5.0,
        };
        let mut lanes = Lanes::new(Metric::Rtt);
        let mut sel = 0;
        lanes.update(&[], (0.0, 10.0), 20, 1, 0);
        with_ui(|ui| {
            assert!(lanes
                .draw(ui, &palette, &th, &[], 0, &mut sel, None)
                .is_none());
        });

        let hops = [hop(1), hop(2), hop(3)];
        lanes.update(&hops, (0.0, 10.0), 20, 2, 0);
        let labels = vec!["a".to_owned(), "b".to_owned(), "c".to_owned()];
        with_ui(|ui| {
            let _ = lanes.draw(ui, &palette, &th, &labels, 1, &mut sel, None);
        });
        assert_eq!(sel, 0);
    }

    #[test]
    fn jitter_lane_uses_jitter_thresholds() {
        let th = Thresholds {
            rtt_warn: 30.0,
            rtt_bad: 100.0,
            jitter_warn: 10.0,
            jitter_bad: 30.0,
            loss_warn: 1.0,
            loss_bad: 5.0,
        };
        let palette = Palette::dark();
        let jitter = Lanes::new(Metric::Jitter).thresholds(&th);
        let rtt = Lanes::new(Metric::Rtt).thresholds(&th);
        assert_eq!(jitter, (10.0, 30.0));
        assert_eq!(rtt, (30.0, 100.0));
        assert_eq!(rtt_color(20.0, jitter.0, jitter.1, &palette), palette.warn);
        assert_eq!(rtt_color(20.0, rtt.0, rtt.1, &palette), palette.ok);
    }

    #[test]
    fn clock_is_utc_time_of_day() {
        assert_eq!(clock_utc(0), "00:00:00");
        assert_eq!(clock_utc(3661), "01:01:01");
        assert_eq!(clock_utc(86399), "23:59:59");
    }

    #[test]
    fn axis_ticks_cover_the_window_relative_to_its_end() {
        let ticks = axis_ticks((0.0, 600.0));
        let labels: Vec<&str> = ticks.iter().map(|(_, l)| l.as_str()).collect();
        assert_eq!(labels, ["-600 s", "-450 s", "-300 s", "-150 s", "0 s"]);
        assert_eq!(ticks.first().map(|t| t.0), Some(0.0));
        assert_eq!(ticks.last().map(|t| t.0), Some(600.0));
        assert!(axis_ticks((5.0, 5.0)).is_empty());
        assert!(axis_ticks((0.0, f64::NAN)).is_empty());
    }

    #[test]
    fn column_follows_cell_grid() {
        assert_eq!(column_at(10.0, 10.0, 4.0, 5), 0);
        assert_eq!(column_at(16.0, 10.0, 4.0, 5), 1);
        assert_eq!(column_at(100.0, 10.0, 4.0, 5), 4);
        assert_eq!(column_at(10.0, 10.0, 4.0, 0), 0);
    }

    #[test]
    fn lost_bucket_hides_the_color() {
        let palette = Palette::dark();
        let lost = Bucket {
            t: 0.0,
            min_ms: 5.0,
            max_ms: 20.0,
            lost: true,
        };
        let valid = Bucket {
            lost: false,
            ..lost
        };
        assert_eq!(cell_color(&lost, 30.0, 100.0, &palette), None);
        assert_eq!(cell_color(&valid, 30.0, 100.0, &palette), Some(palette.ok));
    }
}
