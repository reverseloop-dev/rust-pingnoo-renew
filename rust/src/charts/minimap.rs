//! Mini-mappa della timeline con finestra attiva e scrub.

use eframe::egui;

use crate::model::HopData;
use crate::theme::Palette;

use super::{bucketize, rtt_color, Bucket, Thresholds};

/// `(version, gen, t0 bits, t1 bits, cols, hops.len())`.
type Key = (u64, u64, u64, u64, u64, u64);

pub struct Minimap {
    key: Option<Key>,
    cols: Vec<Option<Bucket>>,
    recomputations: u64,
}

impl Default for Minimap {
    fn default() -> Self {
        Self::new()
    }
}

impl Minimap {
    pub fn new() -> Self {
        Self {
            key: None,
            cols: Vec::new(),
            recomputations: 0,
        }
    }

    pub fn recomputations(&self) -> u64 {
        self.recomputations
    }

    /// Aggrega tutti gli hop in una colonna per istante.
    pub fn update(
        &mut self,
        hops: &[HopData],
        range: (f64, f64),
        cols: usize,
        version: u64,
        gen: u64,
    ) {
        let key = (
            version,
            gen,
            range.0.to_bits(),
            range.1.to_bits(),
            cols as u64,
            hops.len() as u64,
        );
        if self.key == Some(key) {
            return;
        }
        self.key = Some(key);
        self.cols = vec![None; cols];
        if cols > 0 && range.1 > range.0 {
            for hop in hops {
                for (i, bucket) in bucketize(&hop.samples, range.0, range.1, cols)
                    .into_iter()
                    .enumerate()
                {
                    let Some(bucket) = bucket else { continue };
                    self.cols[i] = Some(match self.cols[i] {
                        None => bucket,
                        Some(prev) => Bucket {
                            t: prev.t,
                            min_ms: min_value(prev.min_ms, bucket.min_ms),
                            max_ms: prev.max_ms.max(bucket.max_ms),
                            lost: prev.lost || bucket.lost,
                        },
                    });
                }
            }
        }
        self.recomputations += 1;
    }

    pub fn draw(
        &self,
        ui: &mut egui::Ui,
        palette: &Palette,
        th: &Thresholds,
        range: (f64, f64),
        view: (f64, f64),
        target: &mut Option<f64>,
    ) {
        let width = ui.available_width().max(1.0);
        let (rect, response) =
            ui.allocate_exact_size(egui::vec2(width, 28.0), egui::Sense::click_and_drag());
        let painter = ui.painter();
        painter.rect_filled(rect, 0.0, palette.chart_bg);
        if range.1 <= range.0 || !range.0.is_finite() || !range.1.is_finite() {
            return;
        }

        let cols = self.cols.len().max(1);
        let cell_w = rect.width() / cols as f32;
        for (i, bucket) in self.cols.iter().enumerate() {
            let Some(bucket) = bucket else { continue };
            let cell = egui::Rect::from_min_size(
                egui::pos2(rect.left() + i as f32 * cell_w, rect.top()),
                egui::vec2(cell_w.max(1.0), rect.height()),
            );
            if bucket.lost {
                painter.rect_filled(cell, 0.0, palette.lost.gamma_multiply(0.6));
            } else if bucket.max_ms >= 0.0 {
                let color = rtt_color(bucket.max_ms, th.rtt_warn, th.rtt_bad, palette);
                painter.rect_filled(cell, 0.0, color);
            }
        }

        let x = |t: f64| {
            rect.left()
                + (((t - range.0) / (range.1 - range.0)).clamp(0.0, 1.0) as f32) * rect.width()
        };
        let window = egui::Rect::from_min_max(
            egui::pos2(x(view.0), rect.top()),
            egui::pos2(x(view.1), rect.bottom()),
        );
        painter.rect_filled(window, 0.0, palette.accent.gamma_multiply(0.15));
        painter.rect_stroke(
            window,
            0.0,
            egui::Stroke::new(1.0, palette.accent),
            egui::StrokeKind::Inside,
        );

        if response.clicked() || response.dragged() {
            if let Some(pos) = response.interact_pointer_pos() {
                let frac = f64::from((pos.x - rect.left()) / rect.width()).clamp(0.0, 1.0);
                *target = Some(clamp_target(range.0 + frac * (range.1 - range.0), range));
            }
        }
    }
}

/// Limita l'istante scelto con lo scrub all'intervallo della sessione.
pub fn clamp_target(t: f64, range: (f64, f64)) -> f64 {
    t.clamp(range.0, range.1)
}

/// Minimo ignorando la sentinella `-1.0`.
fn min_value(a: f64, b: f64) -> f64 {
    match (a < 0.0, b < 0.0) {
        (true, true) => -1.0,
        (true, false) => b,
        (false, true) => a,
        (false, false) => a.min(b),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn hop(ttl: u16) -> HopData {
        let mut hop = HopData::new(ttl, None);
        for i in 0..10 {
            hop.record(f64::from(i), Some(0.010));
        }
        hop
    }

    #[test]
    fn update_recomputes_only_on_key_change() {
        let mut map = Minimap::new();
        let hops = [hop(1)];
        map.update(&hops, (0.0, 10.0), 20, 1, 0);
        assert_eq!(map.recomputations(), 1);
        map.update(&hops, (0.0, 10.0), 20, 1, 0);
        assert_eq!(map.recomputations(), 1);
        map.update(&hops, (0.0, 10.0), 20, 2, 0);
        assert_eq!(map.recomputations(), 2);
    }

    #[test]
    fn scrub_target_is_clamped_to_range() {
        assert_eq!(clamp_target(5000.0, (0.0, 900.0)), 900.0);
        assert_eq!(clamp_target(-5.0, (0.0, 900.0)), 0.0);
    }
}
