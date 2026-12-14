//! Linea di dettaglio RTT di un hop (egui_plot).

use eframe::egui;
use egui_plot::{Line, MarkerShape, Plot, Points};

use crate::model::HopData;
use crate::theme::Palette;

/// Interpolazione della linea RTT.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LineMode {
    Wavy,
    Corners,
}

/// `Corners` lascia i punti com'erano; `Wavy` interpola con Catmull-Rom.
pub fn curve(points: &[[f64; 2]], mode: LineMode) -> Vec<[f64; 2]> {
    match mode {
        LineMode::Corners => points.to_vec(),
        LineMode::Wavy => wavy(points),
    }
}

fn wavy(points: &[[f64; 2]]) -> Vec<[f64; 2]> {
    if points.len() < 2 {
        return points.to_vec();
    }
    let (mut min_y, mut max_y) = (f64::INFINITY, f64::NEG_INFINITY);
    for p in points {
        min_y = min_y.min(p[1]);
        max_y = max_y.max(p[1]);
    }
    let mut out = Vec::with_capacity(points.len() * 4);
    out.push(points[0]);
    for i in 0..points.len() - 1 {
        let p0 = points[i.saturating_sub(1)];
        let p1 = points[i];
        let p2 = points[i + 1];
        let p3 = points[(i + 2).min(points.len() - 1)];
        for step in 1..=4u8 {
            let t = f64::from(step) / 4.0;
            let p = catmull_rom(p0, p1, p2, p3, t);
            // Catmull-Rom può sforare: X resta nel segmento, Y nei dati.
            let (x0, x1) = (p1[0].min(p2[0]), p1[0].max(p2[0]));
            out.push([p[0].clamp(x0, x1), p[1].clamp(min_y, max_y)]);
        }
    }
    out
}

fn catmull_rom(p0: [f64; 2], p1: [f64; 2], p2: [f64; 2], p3: [f64; 2], t: f64) -> [f64; 2] {
    let t2 = t * t;
    let t3 = t2 * t;
    let spline = |a: f64, b: f64, c: f64, d: f64| {
        0.5 * (2.0 * b
            + (-a + c) * t
            + (2.0 * a - 5.0 * b + 4.0 * c - d) * t2
            + (-a + 3.0 * b - 3.0 * c + d) * t3)
    };
    [
        spline(p0[0], p1[0], p2[0], p3[0]),
        spline(p0[1], p1[1], p2[1], p3[1]),
    ]
}

/// Marker dei timeout: croce rossa sulla linea di zero.
fn timeout_marker() -> MarkerShape {
    MarkerShape::Cross
}

/// Punti già filtrati/interpolati della linea di dettaglio, riusati fra i frame.
pub struct DetailCache {
    key: Option<(u64, u64, u64, u8)>,
    rtt: Vec<egui_plot::PlotPoint>,
    lost: Vec<egui_plot::PlotPoint>,
    recomputations: u64,
}

impl Default for DetailCache {
    fn default() -> Self {
        Self::new()
    }
}

impl DetailCache {
    pub fn new() -> Self {
        Self {
            key: None,
            rtt: Vec::new(),
            lost: Vec::new(),
            recomputations: 0,
        }
    }

    /// Ricalcola solo se cambiano campioni (`hop.version`), finestra o modalità.
    pub fn update(&mut self, hop: &HopData, view: (f64, f64), mode: LineMode) {
        let key = (hop.version, view.0.to_bits(), view.1.to_bits(), mode as u8);
        if self.key == Some(key) {
            return;
        }
        self.key = Some(key);
        self.rtt.clear();
        self.lost.clear();
        let mut raw = Vec::new();
        for sample in &hop.samples {
            if sample.t < view.0 || sample.t > view.1 {
                continue;
            }
            match sample.rtt {
                Some(value) => raw.push([sample.t, value * 1000.0]),
                None => self.lost.push([sample.t, 0.0].into()),
            }
        }
        self.rtt = curve(&raw, mode).into_iter().map(Into::into).collect();
        self.recomputations += 1;
    }

    pub fn recomputations(&self) -> u64 {
        self.recomputations
    }
}

/// Legenda sopra il grafico, allineata a destra; restituisce l'ingombro verticale.
fn legend_row(ui: &mut egui::Ui, palette: &Palette) -> f32 {
    const ROW_H: f32 = 16.0;
    // `with_layout` prenderebbe tutta l'area disponibile, lasciando zero al Plot.
    ui.allocate_ui_with_layout(
        egui::vec2(ui.available_width(), ROW_H),
        egui::Layout::right_to_left(egui::Align::Center),
        |ui| {
            legend_item(ui, palette, palette.bad, true, "Timeout");
            legend_item(ui, palette, palette.accent, false, "RTT");
        },
    );
    ROW_H + ui.spacing().item_spacing.y
}

fn legend_item(
    ui: &mut egui::Ui,
    palette: &Palette,
    color: egui::Color32,
    cross: bool,
    text: &str,
) {
    ui.label(egui::RichText::new(text).size(11.0).color(palette.muted));
    let (rect, _) = ui.allocate_exact_size(egui::vec2(14.0, 10.0), egui::Sense::hover());
    let stroke = egui::Stroke::new(1.5, color);
    if cross {
        let r = rect.shrink(1.0);
        ui.painter()
            .line_segment([r.left_top(), r.right_bottom()], stroke);
        ui.painter()
            .line_segment([r.right_top(), r.left_bottom()], stroke);
    } else {
        let y = rect.center().y;
        ui.painter().line_segment(
            [egui::pos2(rect.left(), y), egui::pos2(rect.right(), y)],
            stroke,
        );
    }
}

/// Grafico `egui_plot` con RTT e croci dei timeout sulla linea di zero.
pub fn draw(
    ui: &mut egui::Ui,
    hop: &HopData,
    view: (f64, f64),
    mode: LineMode,
    palette: &Palette,
    height: f32,
    cache: &mut DetailCache,
) {
    cache.update(hop, view, mode);

    let legend_h = legend_row(ui, palette);
    Plot::new("hop-detail")
        .height((height - legend_h).max(40.0))
        .auto_bounds(egui::Vec2b::new(false, true))
        .include_y(0.0)
        .x_axis_label("s")
        .y_axis_label("ms")
        .show(ui, |plot_ui| {
            if view.1 > view.0 {
                plot_ui.set_plot_bounds_x(view.0..=view.1);
            }
            if !cache.rtt.is_empty() {
                plot_ui.line(Line::new("RTT", cache.rtt.as_slice()).color(palette.accent));
            }
            if !cache.lost.is_empty() {
                plot_ui.points(
                    Points::new("Timeout", cache.lost.as_slice())
                        .shape(timeout_marker())
                        .color(palette.bad)
                        .radius(3.0),
                );
            }
        });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn corners_mode_is_identity() {
        let p = [[0.0, 1.0], [1.0, 2.0], [2.0, 1.5]];
        assert_eq!(curve(&p, LineMode::Corners), p);
    }

    #[test]
    fn wavy_mode_adds_points_and_keeps_ends() {
        let p = [[0.0, 1.0], [1.0, 3.0], [2.0, 2.0]];
        let c = curve(&p, LineMode::Wavy);
        assert!(c.len() > 3);
        assert_eq!(c.first(), Some(&p[0]));
        assert_eq!(c.last(), Some(&p[2]));
    }

    #[test]
    fn wavy_mode_is_monotonic_between_points() {
        let p = [[0.0, 1.0], [1.0, 5.0], [2.0, 2.0], [3.0, 4.0]];
        let c = curve(&p, LineMode::Wavy);
        assert!(c.iter().all(|q| (1.0..=5.0).contains(&q[1])), "{c:?}");
    }

    #[test]
    fn wavy_mode_never_goes_back_in_time() {
        let p = [[0.0, 1.0], [0.1, 3.0], [5.0, 2.0], [5.2, 4.0]];
        let c = curve(&p, LineMode::Wavy);
        assert!(
            c.windows(2).all(|w| w[1][0] >= w[0][0]),
            "ascisse non monotone: {c:?}"
        );
    }

    #[test]
    fn timeout_marker_is_a_cross() {
        assert_eq!(timeout_marker(), MarkerShape::Cross);
    }

    #[test]
    fn update_reuses_points_when_key_is_unchanged() {
        let mut hop = HopData::new(1, None);
        hop.record(1.0, Some(0.01));
        hop.record(2.0, Some(0.02));
        let mut cache = DetailCache::new();
        cache.update(&hop, (0.0, 10.0), LineMode::Wavy);
        let points = cache.rtt.len();
        cache.update(&hop, (0.0, 10.0), LineMode::Wavy);
        assert_eq!(cache.recomputations(), 1);
        assert_eq!(cache.rtt.len(), points);
    }

    #[test]
    fn update_recomputes_on_new_samples() {
        let mut hop = HopData::new(1, None);
        hop.record(1.0, Some(0.01));
        let mut cache = DetailCache::new();
        cache.update(&hop, (0.0, 10.0), LineMode::Wavy);
        assert_eq!(cache.recomputations(), 1);
        hop.record(2.0, Some(0.02));
        cache.update(&hop, (0.0, 10.0), LineMode::Wavy);
        assert_eq!(cache.recomputations(), 2);
    }
}
