//! Gauge tondi con bande di soglia e animazione.

use eframe::egui;

use crate::theme::Palette;

/// Parametri di un gauge: scala, soglie e formattazione.
pub struct GaugeSpec {
    pub label: &'static str,
    pub unit: &'static str,
    pub min: f64,
    pub max: f64,
    pub warn: f64,
    pub bad: f64,
    pub decimals: u8,
    /// `true` = bande invertite: valore alto = verde.
    pub reversed: bool,
}

/// Valore mostrato, inseguito con easing esponenziale.
pub struct GaugeAnim {
    shown: f64,
    ready: bool,
}

impl Default for GaugeAnim {
    fn default() -> Self {
        Self::new()
    }
}

impl GaugeAnim {
    pub fn new() -> Self {
        Self {
            shown: 0.0,
            ready: false,
        }
    }

    /// `true` finché il valore non ha raggiunto il target.
    pub fn step(&mut self, target: f64, dt: f32) -> bool {
        self.step_scaled(target, dt, target.abs().max(1.0))
    }

    /// Come `step`, con la soglia di convergenza `1e-3 * scale`.
    pub fn step_scaled(&mut self, target: f64, dt: f32, scale: f64) -> bool {
        if !self.ready {
            self.ready = true;
            self.shown = target;
            return false;
        }
        let ease = f64::from(1.0 - (-dt * 10.0).exp());
        self.shown += (target - self.shown) * ease;
        (target - self.shown).abs() > 1e-3 * scale.abs()
    }

    /// Valore mostrato, già interpolato dall'easing.
    pub fn value(&self) -> f64 {
        self.shown
    }
}

/// Limita `value` a `min..=max`.
pub fn clamp_to_scale(value: f64, min: f64, max: f64) -> f64 {
    value.clamp(min, max)
}

/// Testo centrale del gauge: "-" per valori negativi (sonda senza risposte).
pub fn gauge_value_text(spec: &GaugeSpec, value: f64) -> String {
    if value < 0.0 {
        "-".to_string()
    } else {
        format!(
            "{:.digits$}",
            clamp_to_scale(value, spec.min, spec.max),
            digits = spec.decimals as usize
        )
    }
}

/// Tacca del valore: lunghezza in px, larghezza del tratto chiaro e bordo scuro.
const TICK_HALF: f32 = 5.0;
const TICK_WIDTH: f32 = 2.0;
const TICK_BORDER: f32 = 4.0;
/// Opacità della parte di banda oltre il valore.
const BEYOND_VALUE: f32 = 0.45;

/// Angolo (radianti) di `value` sull'arco, saturato a `min..=max`.
pub fn value_angle(value: f64, min: f64, max: f64) -> f32 {
    const START: f32 = 135f32.to_radians();
    const SWEEP: f32 = 270f32.to_radians();
    let span = (max - min).max(1e-9);
    START + (((value - min) / span).clamp(0.0, 1.0) as f32) * SWEEP
}

/// Arco di fondo, bande di soglia, tacca del valore e testo centrale.
pub fn draw(ui: &mut egui::Ui, spec: &GaugeSpec, value: f64, palette: &Palette) {
    use egui::{Align2, Color32, FontId, Pos2, Shape, Stroke};

    let side = ui.available_width().clamp(110.0, 180.0);
    let (rect, _) = ui.allocate_exact_size(egui::vec2(side, side), egui::Sense::hover());
    let painter = ui.painter();
    let center = rect.center();
    let radius = side * 0.5 - 8.0;

    let angle = |v: f64| value_angle(v, spec.min, spec.max);
    let arc = |from: f64, to: f64, width: f32, color: Color32| {
        let (a0, a1) = (angle(from), angle(to));
        let steps = (((a1 - a0).abs() / 0.08).ceil() as usize).max(1);
        let points: Vec<Pos2> = (0..=steps)
            .map(|i| {
                let a = a0 + (a1 - a0) * i as f32 / steps as f32;
                egui::pos2(center.x + radius * a.cos(), center.y + radius * a.sin())
            })
            .collect();
        painter.add(Shape::line(points, Stroke::new(width, color)));
    };

    arc(spec.min, spec.max, 9.0, palette.grid);

    let shown = clamp_to_scale(value, spec.min, spec.max);
    // Le bande restano visibili per intero: piene fino al valore, spente oltre.
    let band = |from: f64, to: f64, color: Color32| {
        let dim = color.gamma_multiply(BEYOND_VALUE);
        if shown <= from {
            arc(from, to, 6.0, dim);
        } else if shown >= to {
            arc(from, to, 6.0, color);
        } else {
            arc(from, shown, 6.0, color);
            arc(shown, to, 6.0, dim);
        }
    };
    if spec.reversed {
        band(spec.min, spec.warn, palette.bad);
        band(spec.warn, spec.bad, palette.warn);
        band(spec.bad, spec.max, palette.ok);
    } else {
        band(spec.min, spec.warn, palette.ok);
        band(spec.warn, spec.bad, palette.warn);
        band(spec.bad, spec.max, palette.bad);
    }

    let dir = egui::vec2(angle(shown).cos(), angle(shown).sin());
    let (p0, p1) = (
        center + dir * (radius - TICK_HALF),
        center + dir * (radius + TICK_HALF),
    );
    painter.line_segment([p0, p1], Stroke::new(TICK_BORDER, Color32::BLACK));
    painter.line_segment([p0, p1], Stroke::new(TICK_WIDTH, palette.text));

    painter.text(
        center,
        Align2::CENTER_CENTER,
        gauge_value_text(spec, value),
        FontId::monospace(side * 0.20),
        palette.text,
    );
    let caption = if spec.unit.is_empty() {
        spec.label.to_owned()
    } else {
        format!("{} ({})", spec.label, spec.unit)
    };
    painter.text(
        egui::pos2(center.x, center.y + side * 0.16),
        Align2::CENTER_CENTER,
        caption,
        FontId::proportional(13.0),
        palette.muted,
    );
    painter.text(
        egui::pos2(rect.left() + 2.0, rect.bottom() - 2.0),
        Align2::LEFT_BOTTOM,
        format!("{:.0}", spec.min),
        FontId::monospace(12.0),
        palette.text.gamma_multiply(0.8),
    );
    painter.text(
        egui::pos2(rect.right() - 2.0, rect.bottom() - 2.0),
        Align2::RIGHT_BOTTOM,
        format!("{:.0}", spec.max),
        FontId::monospace(12.0),
        palette.text.gamma_multiply(0.8),
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn first_step_snaps_to_target() {
        let mut anim = GaugeAnim::new();
        assert!(!anim.step(42.0, 0.016));
        assert_eq!(anim.shown, 42.0);
    }

    #[test]
    fn easing_moves_towards_target_without_overshoot() {
        let mut anim = GaugeAnim::new();
        assert!(!anim.step(0.0, 0.016));
        assert_eq!(anim.shown, 0.0);
        assert!(anim.step(100.0, 0.016));
        assert!(anim.shown > 0.0 && anim.shown < 100.0);
        let mut moving = true;
        for _ in 0..200 {
            moving = anim.step(100.0, 0.05);
        }
        assert!(!moving);
        assert!((anim.shown - 100.0).abs() < 1.0);
    }

    #[test]
    fn value_follows_shown() {
        let mut anim = GaugeAnim::new();
        assert!(!anim.step(42.0, 0.016));
        assert_eq!(anim.value(), 42.0);
    }

    #[test]
    fn value_is_clamped_to_scale() {
        assert_eq!(clamp_to_scale(500.0, 0.0, 100.0), 100.0);
        assert_eq!(clamp_to_scale(-5.0, 0.0, 100.0), 0.0);
    }

    #[test]
    fn value_angle_spans_the_arc_and_clamps() {
        let start = 135f32.to_radians();
        let sweep = 270f32.to_radians();
        assert!((value_angle(0.0, 0.0, 100.0) - start).abs() < 1e-6);
        assert!((value_angle(100.0, 0.0, 100.0) - (start + sweep)).abs() < 1e-6);
        assert!((value_angle(50.0, 0.0, 100.0) - (start + sweep * 0.5)).abs() < 1e-6);
        assert_eq!(value_angle(-10.0, 0.0, 100.0), value_angle(0.0, 0.0, 100.0));
        assert_eq!(
            value_angle(500.0, 0.0, 100.0),
            value_angle(100.0, 0.0, 100.0)
        );
    }

    #[test]
    fn gauge_value_text_shows_dash_for_negative_and_clamps() {
        let spec = GaugeSpec {
            label: "Test",
            unit: "ms",
            min: 0.0,
            max: 100.0,
            warn: 30.0,
            bad: 60.0,
            decimals: 1,
            reversed: false,
        };
        assert_eq!(gauge_value_text(&spec, -1.0), "-");
        assert_eq!(gauge_value_text(&spec, 42.345), "42.3");
        assert_eq!(gauge_value_text(&spec, 250.0), "100.0");
    }

    #[test]
    fn scaled_step_stops_at_scale_fraction() {
        let mut anim = GaugeAnim::new();
        assert!(!anim.step_scaled(0.0, 0.016, 200.0));
        assert!(anim.step_scaled(150.0, 0.05, 200.0));
        let mut moving = true;
        for _ in 0..500 {
            moving = anim.step_scaled(150.0, 0.05, 200.0);
        }
        assert!(!moving);
        assert!((150.0 - anim.shown).abs() <= 0.2);
    }
}
