//! Vista 3D del percorso di rete: proiezione prospettica fatta a mano.

use std::time::Instant;

use eframe::egui::{self, Align2, Color32, FontId, Pos2, Stroke, Vec2};

use crate::i18n::Lang;
use crate::model::HopData;
use crate::theme::Palette;

use super::{rtt_color, Thresholds};

/// Distanza della camera dall'origine, in unità mondo.
const CAMERA_DIST: f32 = 6.0;
/// Rotazione automatica in radianti al secondo.
const AUTO_SPIN: f32 = 0.05;
/// Sensibilità del trascinamento orizzontale.
const DRAG_SPIN: f32 = 0.01;
/// Quota del pavimento della griglia.
const FLOOR_Y: f32 = -1.6;

/// Proietta un punto mondo; restituisce anche il fattore di scala prospettico
/// (più grande = più vicino) usato per dimensionare nodi e ordinamento.
fn project_depth(p: [f32; 3], angle: f32, scale: f32) -> (f32, f32, f32) {
    let (s, c) = angle.sin_cos();
    let (x, y, z) = (p[0], p[1], p[2]);
    let xr = x * c - z * s;
    let zr = x * s + z * c;
    let depth = (CAMERA_DIST - zr).max(0.1);
    let f = scale / depth;
    (xr * f, y * f, f)
}

/// Proiezione prospettica: punto 3D, angolo di rotazione (rad) e scala (px).
pub fn project(p: [f32; 3], angle: f32, scale: f32) -> (f32, f32) {
    let (x, y, _) = project_depth(p, angle, scale);
    if x.is_finite() && y.is_finite() {
        (x, y)
    } else {
        (0.0, 0.0)
    }
}

/// Colore di un hop: `rtt_color` sull'ultimo RTT in ms, `lost` se perso ora.
pub fn color_for_hop(hop: &HopData, th: &Thresholds, p: &Palette) -> Color32 {
    let lost_now = hop.replies == 0
        || hop.last < 0.0
        || matches!(hop.samples.back(), Some(s) if s.rtt.is_none());
    if lost_now {
        p.lost
    } else {
        rtt_color(hop.last * 1000.0, th.rtt_warn, th.rtt_bad, p)
    }
}

fn with_alpha(c: Color32, a: f32) -> Color32 {
    Color32::from_rgba_unmultiplied(c.r(), c.g(), c.b(), (a.clamp(0.0, 1.0) * 255.0) as u8)
}

pub struct Path3d {
    angle: f32,
    last: Option<Instant>,
    spinning: bool,
}

impl Default for Path3d {
    fn default() -> Self {
        Self::new()
    }
}

impl Path3d {
    pub fn new() -> Self {
        Self {
            angle: 0.0,
            last: None,
            spinning: false,
        }
    }

    /// `true` se la scena sta ruotando (serve al chiamante per il repaint).
    pub fn active(&self) -> bool {
        self.spinning
    }

    pub fn draw(
        &mut self,
        ui: &mut egui::Ui,
        hops: &[HopData],
        palette: &Palette,
        th: &Thresholds,
        labels: &[String],
    ) {
        self.draw_lang(ui, hops, palette, th, labels, Lang::It);
    }

    pub fn draw_lang(
        &mut self,
        ui: &mut egui::Ui,
        hops: &[HopData],
        palette: &Palette,
        th: &Thresholds,
        labels: &[String],
        lang: Lang,
    ) {
        let width = ui.available_width().max(1.0);
        let height = (width * 0.32).clamp(180.0, 280.0);
        let (rect, response) =
            ui.allocate_exact_size(egui::vec2(width, height), egui::Sense::click_and_drag());
        let painter = ui.painter_at(rect);
        painter.rect_filled(rect, 6.0, palette.chart_bg);

        let now = Instant::now();
        if let Some(prev) = self.last {
            let dt = now.duration_since(prev).as_secs_f32().clamp(0.0, 0.1);
            self.angle += dt * AUTO_SPIN;
        }
        self.last = Some(now);
        if response.dragged() {
            let dx = response.drag_delta().x;
            if dx != 0.0 {
                self.angle += dx * DRAG_SPIN;
            }
        }

        if hops.is_empty() {
            self.spinning = false;
            painter.text(
                rect.center(),
                Align2::CENTER_CENTER,
                lang.tr("Nessun dato"),
                FontId::proportional(15.0),
                palette.muted,
            );
            return;
        }
        self.spinning = true;

        let n = hops.len();
        let mut max_ms = th.rtt_bad.max(1.0) as f32;
        for hop in hops {
            if hop.last > 0.0 {
                max_ms = max_ms.max((hop.last * 1000.0) as f32);
            }
        }
        let span = 3.6;
        let scale = rect.width().min(rect.height() * 1.4) * 0.22;
        let center = Pos2::new(rect.center().x, rect.center().y + rect.height() * 0.08);
        let to_screen = |p: [f32; 3]| -> (Pos2, f32) {
            let (x, y, f) = project_depth(p, self.angle, scale);
            (Pos2::new(center.x + x, center.y - y), f)
        };

        // Griglia sul pavimento, disegnata per prima (sempre dietro).
        let grid_color = with_alpha(palette.grid, 0.7);
        let grid_stroke = Stroke::new(1.0, grid_color);
        for k in 0..=4 {
            let t = k as f32 / 4.0;
            let x = -2.4 + t * 4.8;
            let (a, _) = to_screen([x, FLOOR_Y, -1.8]);
            let (b, _) = to_screen([x, FLOOR_Y, 1.8]);
            painter.line_segment([a, b], grid_stroke);
            let z = -1.8 + t * 3.6;
            let (a, _) = to_screen([-2.4, FLOOR_Y, z]);
            let (b, _) = to_screen([2.4, FLOOR_Y, z]);
            painter.line_segment([a, b], grid_stroke);
        }

        // Nodi sul tracciato: X = indice, Y = RTT, Z = leggera curva.
        let mut nodes: Vec<([f32; 3], Pos2, f32, Color32)> = Vec::with_capacity(n);
        for (i, hop) in hops.iter().enumerate() {
            let t = if n > 1 {
                i as f32 / (n - 1) as f32
            } else {
                0.5
            };
            let x = (t - 0.5) * span;
            let ms = if hop.last > 0.0 {
                (hop.last * 1000.0) as f32
            } else {
                0.0
            };
            let y = FLOOR_Y + 0.5 + (ms / max_ms).clamp(0.0, 1.0) * 2.6;
            let z = (t * std::f32::consts::PI).sin() * 0.6;
            let p3 = [x, y, z];
            let (pos, f) = to_screen(p3);
            nodes.push((p3, pos, f, color_for_hop(hop, th, palette)));
        }

        // Segmenti con profondità media, poi ordinamento del pittore (lontani prima).
        enum Item {
            Segment(usize),
            Node(usize),
        }
        let mut items: Vec<(f32, Item)> = Vec::with_capacity(n * 2);
        for i in 0..n {
            items.push((nodes[i].2, Item::Node(i)));
            if i + 1 < n {
                let depth = (nodes[i].2 + nodes[i + 1].2) * 0.5;
                items.push((depth, Item::Segment(i)));
            }
        }
        items.sort_by(|a, b| a.0.total_cmp(&b.0));

        for (_, item) in items {
            match item {
                Item::Segment(i) => {
                    let (a, b) = (nodes[i].1, nodes[i + 1].1);
                    let color = nodes[i + 1].3;
                    painter.line_segment([a, b], Stroke::new(7.0, with_alpha(color, 0.16)));
                    painter.line_segment([a, b], Stroke::new(2.5, with_alpha(color, 0.9)));
                }
                Item::Node(i) => {
                    let (_, pos, f, color) = nodes[i];
                    let r = (f * 0.55).clamp(3.0, 11.0);
                    painter.circle_filled(pos, r * 2.4, with_alpha(color, 0.18));
                    painter.circle_filled(pos, r * 1.5, with_alpha(color, 0.22));
                    painter.circle_filled(pos, r, color);
                    painter.circle_filled(
                        pos - Vec2::new(r * 0.3, r * 0.3),
                        r * 0.35,
                        with_alpha(Color32::WHITE, 0.55),
                    );
                    let label = labels
                        .get(i)
                        .filter(|s| !s.is_empty())
                        .cloned()
                        .unwrap_or_else(|| hops[i].ttl.to_string());
                    painter.text(
                        pos + Vec2::new(0.0, -r - 7.0),
                        Align2::CENTER_BOTTOM,
                        label,
                        FontId::proportional(11.0),
                        with_alpha(palette.muted, 0.9),
                    );
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::charts::rtt_color;

    fn th() -> Thresholds {
        Thresholds {
            rtt_warn: 30.0,
            rtt_bad: 100.0,
            jitter_warn: 10.0,
            jitter_bad: 30.0,
            loss_warn: 1.0,
            loss_bad: 5.0,
        }
    }

    fn hop(rtt: Option<f64>) -> HopData {
        let mut h = HopData::new(1, None);
        h.record(0.0, rtt);
        h
    }

    #[test]
    fn project_is_finite_and_perspective_scales_closer_points() {
        let (far_x, far_y) = project([0.5, 1.0, -1.5], 0.0, 100.0);
        let (close_x, close_y) = project([0.5, 1.0, 1.5], 0.0, 100.0);
        assert!(close_x.is_finite() && close_y.is_finite());
        assert!(close_y > far_y && close_y > 0.0, "{close_y} <= {far_y}");
        assert!(close_x > far_x, "x vicino {close_x} <= x lontano {far_x}");
        for angle in [0.4, 1.2, -2.0, 3.0] {
            let (x, y) = project([0.5, 1.0, 1.5], angle, 100.0);
            assert!(x.is_finite() && y.is_finite());
        }
    }

    #[test]
    fn project_is_finite_for_extreme_inputs() {
        let (x, y) = project([1e6, -1e6, 1e6], 0.0, 100.0);
        assert!(x.is_finite() && y.is_finite());
        let (x, y) = project([0.0, 0.0, 100.0], 0.0, 100.0);
        assert!(x.is_finite() && y.is_finite());
    }

    #[test]
    fn color_for_hop_follows_rtt_scale() {
        let p = Palette::dark();
        let t = th();
        assert_eq!(
            color_for_hop(&hop(Some(0.010)), &t, &p),
            rtt_color(10.0, t.rtt_warn, t.rtt_bad, &p)
        );
        assert_eq!(color_for_hop(&hop(Some(0.010)), &t, &p), p.ok);
        assert_eq!(color_for_hop(&hop(Some(0.050)), &t, &p), p.warn);
        assert_eq!(color_for_hop(&hop(Some(0.150)), &t, &p), p.bad);
    }

    #[test]
    fn color_for_hop_marks_lost_as_lost() {
        let p = Palette::dark();
        let t = th();
        assert_eq!(color_for_hop(&hop(None), &t, &p), p.lost);
        assert_eq!(color_for_hop(&HopData::new(1, None), &t, &p), p.lost);
        let mut h = hop(Some(0.010));
        h.record(1.0, None);
        assert_eq!(color_for_hop(&h, &t, &p), p.lost);
    }
}
