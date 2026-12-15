//! Linea di dettaglio RTT di un hop (egui_plot).

use eframe::egui;
use egui_plot::{Axis, AxisHints, Line, MarkerShape, Plot, Points};

use crate::model::HopData;
use crate::theme::Palette;

/// Etichetta dell'asse X: frecce indietro/avanti attorno alla parola.
pub const X_AXIS_LABEL: &str = "◀ Secondi ▶";

/// Numero leggibile del passo: intero o un decimale.
fn grid_value(value: f64) -> String {
    if !value.is_finite() || value <= 0.0 {
        return "1".to_owned();
    }
    let rounded = if value >= 10.0 {
        value.round()
    } else {
        (value * 10.0).round() / 10.0
    };
    if (rounded - rounded.round()).abs() < 1e-9 {
        format!("{rounded:.0}")
    } else {
        format!("{rounded:.1}")
    }
}

/// Passo effettivo: quello dato se valido, altrimenti i limiti divisi per le
/// divisioni visibili (5).
fn resolved_step(lo: f64, hi: f64, step: f64) -> f64 {
    if step.is_finite() && step > 0.0 {
        return step;
    }
    let range = (hi - lo).abs();
    if range.is_finite() && range > 0.0 {
        range / 5.0
    } else {
        1.0
    }
}

/// «1 quadratino = N ms» dal passo verticale.
pub fn y_grid_label(lo: f64, hi: f64, step: f64) -> String {
    format!(
        "1 quadratino = {} ms",
        grid_value(resolved_step(lo, hi, step))
    )
}

/// «1 quadratino = M s» dal passo orizzontale.
pub fn x_grid_label(lo: f64, hi: f64, step: f64) -> String {
    format!(
        "1 quadratino = {} s",
        grid_value(resolved_step(lo, hi, step))
    )
}

/// Passo in base 10 (potenza di dieci) ricavato dai limiti.
fn nice_step(range: f64) -> f64 {
    if !range.is_finite() || range <= 0.0 {
        return 1.0;
    }
    10f64.powf((range / 5.0).log10().round())
}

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

/// Livello di zoom verticale, limitato a 0..=2.
pub fn clamp_zoom_level(level: i32) -> u8 {
    level.clamp(0, 2) as u8
}

/// (limite massimo Y, passo griglia) per il livello di zoom.
pub fn y_axis_scale(level: u8) -> (f64, f64) {
    match clamp_zoom_level(i32::from(level)) {
        0 => (400.0, 40.0),
        1 => (200.0, 20.0),
        _ => (100.0, 10.0),
    }
}

/// Numero di divisioni della griglia Y (costante a tutti i livelli).
pub fn y_grid_divisions(level: u8) -> usize {
    let (max, step) = y_axis_scale(level);
    (max / step).round() as usize
}

/// Il limite sinistro dell'asse X non scende mai sotto zero.
pub fn x_left_limit(view_left: f64) -> f64 {
    if view_left.is_finite() {
        view_left.max(0.0)
    } else {
        0.0
    }
}

/// Punti già filtrati/interpolati della linea di dettaglio, riusati fra i frame.
pub struct DetailCache {
    key: Option<(u64, u64, u64, u8)>,
    rtt: Vec<egui_plot::PlotPoint>,
    lost: Vec<egui_plot::PlotPoint>,
    recomputations: u64,
    zoom_level: u8,
    scroll_accum: f32,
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
            zoom_level: 1,
            scroll_accum: 0.0,
        }
    }

    /// Applica la rotella: una tacca cambia un livello, limitato a 0..=2.
    fn apply_scroll(&mut self, delta: f32) {
        if !delta.is_finite() {
            return;
        }
        self.scroll_accum += delta;
        const NOTCH: f32 = 40.0;
        while self.scroll_accum.abs() >= NOTCH {
            let step = if self.scroll_accum > 0.0 { 1 } else { -1 };
            self.zoom_level = clamp_zoom_level(i32::from(self.zoom_level) + step);
            self.scroll_accum -= step as f32 * NOTCH;
        }
    }

    pub fn zoom_level(&self) -> u8 {
        self.zoom_level
    }

    /// Imposta il livello di zoom, limitato a 0..=2.
    pub fn set_zoom(&mut self, level: u8) {
        self.zoom_level = clamp_zoom_level(i32::from(level));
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

/// Passo delle etichette Y: il passo del livello, diradato se non ci sta in alto.
fn y_label_step(level: u8, plot_h: f32) -> f64 {
    let zoom = clamp_zoom_level(i32::from(level));
    let (max, step) = y_axis_scale(zoom);
    if zoom == 2 {
        // A 100 ms le etichette restano ogni 10 ms, senza diradamento.
        return 10.0;
    }
    let base = step;
    let h = if plot_h.is_finite() && plot_h > 0.0 {
        f64::from(plot_h)
    } else {
        200.0
    };
    let needed = 22.0 * max / h;
    // Multipli consecutivi in base 10 (10, 20, 30…), non la serie 1-2-5.
    base * (needed / base).ceil().max(1.0)
}

/// Griglia Y del livello; `label_step` marca le righe con etichetta.
fn y_grid_marks(level: u8, label_step: f64) -> Vec<egui_plot::GridMark> {
    let zoom = clamp_zoom_level(i32::from(level));
    let (_max, step) = y_axis_scale(zoom);
    let mut marks = Vec::new();
    let count = y_grid_divisions(zoom) as i64;
    for i in 0..=count {
        let v = i as f64 * step;
        let size = if (v % label_step).abs() < 1e-9 {
            label_step
        } else {
            step
        };
        marks.push(egui_plot::GridMark {
            value: v,
            step_size: size,
        });
    }
    marks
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
    let zoom = clamp_zoom_level(i32::from(cache.zoom_level));
    let (y_max, y_step) = y_axis_scale(zoom);

    let legend_h = legend_row(ui, palette);
    // Riga della scala della griglia, sotto il grafico.
    const FOOTER_H: f32 = 18.0;
    // `ui.rs` passa già l'altezza al netto dell'intestazione: recupera spazio per le etichette.
    let plot_h = (height - legend_h - FOOTER_H + 24.0).max(40.0);
    let label_step = y_label_step(zoom, plot_h);
    let label_font = egui::FontId::proportional(14.0);
    let x_axis = AxisHints::new(Axis::X)
        .label(egui::RichText::new(X_AXIS_LABEL).monospace().size(15.0).strong())
        .tick_label_font(label_font.clone())
        .tick_label_color(palette.text);
    let y_axis = AxisHints::new(Axis::Y)
        .label(egui::RichText::new("Millisecondi").size(15.0).strong())
        .tick_label_font(label_font)
        .tick_label_color(palette.text)
        .label_spacing(egui::Rangef::new(10.0, 14.0))
        .formatter(move |mark, _range| {
            if mark.step_size < label_step - 1e-9 {
                String::new()
            } else {
                format!("{:.0}", mark.value)
            }
        });
    let mut bounds = egui_plot::PlotBounds::from_min_max([0.0, 0.0], [1.0, 1.0]);
    let plot = Plot::new("hop-detail")
        .height(plot_h)
        .auto_bounds(egui::Vec2b::new(false, false))
        .allow_drag(false)
        .allow_zoom(false)
        .allow_scroll(false)
        .allow_axis_zoom_drag(false)
        .allow_boxed_zoom(false)
        .allow_double_click_reset(false)
        .custom_x_axes(vec![x_axis])
        .custom_y_axes(vec![y_axis])
        .y_axis_min_width(52.0)
        .y_grid_spacer(move |_input| y_grid_marks(zoom, label_step));
    let plot_response = plot.show(ui, |plot_ui| {
        bounds = plot_ui.plot_bounds();
        let xlo = x_left_limit(view.0);
        let xhi = view.1.max(xlo);
        if xhi > xlo {
            plot_ui.set_plot_bounds_x(xlo..=xhi);
        }
        plot_ui.set_plot_bounds_y(0.0..=y_max);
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
    if plot_response.response.hovered() {
        let delta = ui.ctx().input(|i| i.smooth_scroll_delta.y);
        cache.apply_scroll(delta);
    }

    let xr = bounds.range_x();
    let (xlo, xhi) = (*xr.start(), *xr.end());
    let scale = format!(
        "{} · {}",
        y_grid_label(0.0, y_max, y_step),
        x_grid_label(xlo, xhi, nice_step(xhi - xlo))
    );
    ui.allocate_ui_with_layout(
        egui::vec2(ui.available_width(), FOOTER_H),
        egui::Layout::left_to_right(egui::Align::Center),
        |ui| {
            ui.spacing_mut().item_spacing.x = 4.0;
            ui.spacing_mut().button_padding = egui::vec2(4.0, 1.0);
            for (label, level) in [("400 ms", 0u8), ("200 ms", 1), ("100 ms", 2)] {
                let active = cache.zoom_level() == level;
                if ui
                    .selectable_label(active, egui::RichText::new(label).size(11.0))
                    .clicked()
                {
                    cache.set_zoom(level);
                }
            }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                ui.label(egui::RichText::new(scale).size(12.0).color(palette.muted));
            });
        },
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn y_grid_label_reports_the_step() {
        assert_eq!(y_grid_label(0.0, 100.0, 20.0), "1 quadratino = 20 ms");
        assert_eq!(y_grid_label(0.0, 100.0, 0.5), "1 quadratino = 0.5 ms");
        // Passo non ricavabile: si usa comunque l'intervallo, non un valore fisso.
        let fallback = y_grid_label(0.0, 90.0, f64::NAN);
        assert!(fallback.starts_with("1 quadratino = "), "{fallback}");
        assert!(fallback.ends_with(" ms"), "{fallback}");
        assert_ne!(fallback, "1 quadratino = 20 ms");
    }

    #[test]
    fn x_grid_label_reports_the_step_in_seconds() {
        assert_eq!(x_grid_label(0.0, 600.0, 150.0), "1 quadratino = 150 s");
        assert_eq!(x_grid_label(0.0, 60.0, 0.5), "1 quadratino = 0.5 s");
    }

    #[test]
    fn x_axis_label_has_secondi_and_both_arrows() {
        assert!(X_AXIS_LABEL.contains("Secondi"));
        assert!(X_AXIS_LABEL.contains('◀'));
        assert!(X_AXIS_LABEL.contains('▶'));
    }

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
    fn y_labels_at_max_zoom_use_decimal_steps() {
        // A 100 ms (livello 2) le etichette sono ogni 10 ms e non si diradano.
        for h in [60.0, 120.0, 200.0, 300.0, 600.0, 1200.0] {
            assert_eq!(y_label_step(2, h), 10.0);
        }
        let marks = y_grid_marks(2, y_label_step(2, 200.0));
        let values: Vec<f64> = marks.iter().map(|m| m.value).collect();
        assert_eq!(values, [0.0, 10.0, 20.0, 30.0, 40.0, 50.0, 60.0, 70.0, 80.0, 90.0, 100.0]);
        assert!(marks.iter().all(|m| (m.step_size - 10.0).abs() < 1e-9));
    }

    #[test]
    fn x_step_uses_powers_of_ten() {
        assert_eq!(nice_step(300.0), 100.0);
        assert_eq!(nice_step(600.0), 100.0);
        assert_eq!(nice_step(60.0), 10.0);
        assert_eq!(x_grid_label(0.0, 300.0, nice_step(300.0)), "1 quadratino = 100 s");
    }

    #[test]
    fn update_recomputes_when_mode_changes() {
        let mut hop = HopData::new(1, None);
        hop.record(1.0, Some(0.010));
        hop.record(2.0, Some(0.050));
        hop.record(3.0, Some(0.010));
        let mut cache = DetailCache::new();
        cache.update(&hop, (0.0, 10.0), LineMode::Corners);
        let corners = cache.rtt.clone();
        cache.update(&hop, (0.0, 10.0), LineMode::Wavy);
        assert_eq!(cache.recomputations(), 2);
        assert!(cache.rtt.len() > corners.len());
        assert_ne!(cache.rtt, corners);
    }

    #[test]
    fn y_grid_divisions_are_constant_across_levels() {
        assert_eq!(y_grid_divisions(0), 10);
        assert_eq!(y_grid_divisions(1), 10);
        assert_eq!(y_grid_divisions(2), 10);
        for level in 0..=2u8 {
            let marks = y_grid_marks(level, y_axis_scale(level).1);
            assert_eq!(marks.len(), y_grid_divisions(level) + 1);
        }
    }

    #[test]
    fn default_zoom_level_is_200_ms() {
        let cache = DetailCache::new();
        assert_eq!(cache.zoom_level(), 1);
        assert_eq!(y_axis_scale(cache.zoom_level()), (200.0, 20.0));
    }

    #[test]
    fn zoom_levels_map_to_max_and_grid_step() {
        assert_eq!(y_axis_scale(0), (400.0, 40.0));
        assert_eq!(y_axis_scale(1), (200.0, 20.0));
        assert_eq!(y_axis_scale(2), (100.0, 10.0));
    }

    #[test]
    fn set_zoom_clamps_to_0_2() {
        let mut cache = DetailCache::new();
        cache.set_zoom(1);
        assert_eq!(cache.zoom_level(), 1);
        cache.set_zoom(9);
        assert_eq!(cache.zoom_level(), 2);
        cache.set_zoom(0);
        assert_eq!(cache.zoom_level(), 0);
    }

    #[test]
    fn zoom_level_is_clamped_to_0_2() {
        assert_eq!(clamp_zoom_level(-1), 0);
        assert_eq!(clamp_zoom_level(3), 2);
        assert_eq!(clamp_zoom_level(2), 2);
    }

    #[test]
    fn x_left_limit_is_never_negative() {
        assert_eq!(x_left_limit(-100.0), 0.0);
        assert_eq!(x_left_limit(5.0), 5.0);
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
