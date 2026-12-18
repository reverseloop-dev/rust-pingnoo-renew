//! Pannello in stile Logstalgia: una pallina per sonda, andata e ritorno tra le palette.

use std::cell::{Cell, RefCell};
use std::collections::VecDeque;
use std::time::{Duration, Instant};

use eframe::egui;

use crate::i18n::Lang;
use crate::model::HopData;
use crate::theme::Palette;

use super::{fmt_ms, rtt_color, Thresholds};

/// Tetto base per hop (poi limitato a `MAX_BALLS`).
const BALLS_PER_HOP: usize = 12;
const MAX_BALLS: usize = 80;
const MAX_LOG: usize = 32;
/// Altezza massima/minima della fascia log e della fascia etichette.
const LOG_BAND_MIN: f32 = 14.0;
const LOG_BAND_MAX: f32 = 18.0;
const LABEL_BAND_H: f32 = 18.0;
const MIN_RTT_MS: f64 = 300.0;
const MAX_RTT_MS: f64 = 5000.0;
/// Durata dell'andata+ritorno di una pallina persa (ms).
const LOST_TRIP_MS: f64 = 900.0;
/// Il fantasma resta a sfumare per circa due secondi dopo la fine del giro.
const GHOST_MS: f64 = 2000.0;
const TRAIL_LEN: usize = 36;
/// Frazione di andata+ritorno tra due punti della scia (passi piccoli: nastro continuo).
const TRAIL_STEP: f64 = 0.006;
/// Durata e numero di particelle dello sbuffo al rimbalzo.
const PUFF_MS: f64 = 400.0;
const PUFF_CIRCLES: usize = 10;
/// Righe trasversali della mesh della scia (profilo morbido centro→bordi).
const RIBBON_ROWS: usize = 7;
/// Tempo di dissipazione (ms) dell'opacità della scia.
const DISSIP_MS: f64 = 1400.0;
/// Velocità della striscia di log (px/s) e distanza di dissolvenza ai bordi.
const LOG_SPEED: f32 = 60.0;
const LOG_FADE: f32 = 40.0;
/// Oltre questa età una riga di log è uscita dal pannello.
const LOG_TTL_SECS: f64 = 8.0;
const GRID_STEP: f32 = 24.0;
/// Durata (s) dell'evidenziazione della paletta colpita.
const HIT_FLASH_SECS: f32 = 3.0;
/// Durata (s), raggio massimo (px) e numero massimo di onde d'urto attive per paletta.
const SHOCKWAVE_SECS: f32 = 2.0;
const SHOCKWAVE_MAX_RADIUS: f32 = 30.0;
const MAX_WAVES: usize = 8;

struct Ball {
    /// Indice dell'hop nella slice passata a `update`.
    hop: usize,
    start: Instant,
    /// Istante in cui la pallina completa il giro (inizio della coda del fantasma).
    end: Instant,
    rtt_ms: f64,
    lost: bool,
    /// Vero dopo che l'impatto con la paletta destra è stato registrato.
    hit_logged: Cell<bool>,
}

impl Ball {
    fn new(hop: usize, start: Instant, rtt_ms: f64, lost: bool) -> Self {
        let duration_ms = if lost { LOST_TRIP_MS } else { rtt_ms };
        let end = start + Duration::from_secs_f64(duration_ms / 1000.0);
        Self {
            hop,
            start,
            end,
            rtt_ms,
            lost,
            hit_logged: Cell::new(false),
        }
    }

    fn duration_ms(&self) -> f64 {
        if self.lost {
            LOST_TRIP_MS
        } else {
            self.rtt_ms
        }
    }

    /// Vero quando anche il fantasma ha finito di sfumare.
    fn finished(&self, now: Instant) -> bool {
        now.saturating_duration_since(self.end).as_secs_f64() * 1000.0 >= GHOST_MS
    }
}

struct LogLine {
    text: String,
    born: Instant,
}

/// Stato per hop: versione vista e sequenza del log.
struct HopState {
    ttl: u16,
    version: u64,
    seq: u64,
}

impl HopState {
    fn new(ttl: u16) -> Self {
        Self {
            ttl,
            version: 0,
            seq: 0,
        }
    }
}

pub struct Pong {
    states: Vec<HopState>,
    balls: Vec<Ball>,
    log: VecDeque<LogLine>,
    /// Ultimo colpo subito da ogni paletta destra: `(istante, colore della pallina)`.
    hits: RefCell<Vec<Option<(Instant, egui::Color32)>>>,
    /// Onde d'urto attive per paletta destra: `(istante del colpo, colore della pallina)`.
    waves: RefCell<Vec<Vec<(Instant, egui::Color32)>>>,
}

impl Default for Pong {
    fn default() -> Self {
        Self::new()
    }
}

impl Pong {
    pub fn new() -> Self {
        Self {
            states: Vec::new(),
            balls: Vec::new(),
            log: VecDeque::new(),
            hits: RefCell::new(Vec::new()),
            waves: RefCell::new(Vec::new()),
        }
    }

    /// Crea una pallina per ogni campione reale nuovo di ogni hop, in ordine.
    pub fn update(&mut self, hops: &[HopData]) {
        let same = hops.len() == self.states.len()
            && hops.iter().zip(&self.states).all(|(h, s)| h.ttl == s.ttl);
        if !same {
            self.states = hops.iter().map(|h| HopState::new(h.ttl)).collect();
            self.balls.clear();
            self.log.clear();
            self.hits = RefCell::new(vec![None; hops.len()]);
            self.waves = RefCell::new(vec![Vec::new(); hops.len()]);
        }
        let now = Instant::now();
        let Self {
            states, balls, log, ..
        } = self;
        for (idx, hop) in hops.iter().enumerate() {
            let st = &mut states[idx];
            if hop.version < st.version {
                st.version = 0;
                st.seq = 0;
            }
            let new = (hop.version - st.version) as usize;
            if new > 0 {
                st.version = hop.version;
                // Dopo suspend/resume evita di generare migliaia di palline in un colpo.
                let fresh = new.min(MAX_BALLS);
                let skip = hop.samples.len().saturating_sub(fresh);
                for (i, sample) in hop.samples.iter().skip(skip).enumerate() {
                    st.seq += 1;
                    let (rtt_ms, lost) = match sample.rtt {
                        Some(r) => (visible_rtt_ms(r), false),
                        None => (0.0, true),
                    };
                    balls.push(Ball::new(idx, now, rtt_ms, lost));
                    let text = if lost {
                        format!("seq {} · perso", st.seq)
                    } else {
                        format!("seq {} · {} ms", st.seq, fmt_ms(rtt_ms))
                    };
                    // Le righe nate insieme entrano sfalsate, così restano leggibili.
                    log.push_back(LogLine {
                        text,
                        born: now + Duration::from_millis(i as u64 * 120),
                    });
                }
            }
        }

        balls.retain(|b| !b.finished(now));
        let cap = ball_cap(hops.len());
        if balls.len() > cap {
            let excess = balls.len() - cap;
            balls.drain(..excess);
        }
        while log.len() > MAX_LOG {
            log.pop_front();
        }
    }

    /// Vero se ci sono palline (o fantasmi) in volo o righe di log ancora nel pannello.
    pub fn active(&self) -> bool {
        let now = Instant::now();
        let in_flight = self.balls.iter().any(|b| !b.finished(now));
        let log_moving = self
            .log
            .iter()
            .any(|l| l.born.elapsed().as_secs_f64() < LOG_TTL_SECS);
        in_flight || log_moving
    }

    pub fn draw(&self, ui: &mut egui::Ui, palette: &Palette, th: &Thresholds, labels: &[String]) {
        self.draw_lang(ui, palette, th, labels, Lang::It);
    }

    /// Come [`Self::draw`], con i testi nella lingua indicata.
    pub fn draw_lang(
        &self,
        ui: &mut egui::Ui,
        palette: &Palette,
        th: &Thresholds,
        labels: &[String],
        lang: Lang,
    ) {
        use egui::{Align2, Color32, FontId, Pos2, Stroke};

        let avail = ui.available_size();
        let size = egui::vec2(
            avail.x.max(1.0),
            if avail.y.is_finite() {
                avail.y.clamp(120.0, 800.0)
            } else {
                240.0
            },
        );
        let (rect, _) = ui.allocate_exact_size(size, egui::Sense::hover());
        let painter = ui.painter_at(rect);
        // Tema chiaro: bagliori più marcati per restare visibili sul fondo giallo.
        let light =
            palette.chart_bg.r() as u32 + palette.chart_bg.g() as u32 + palette.chart_bg.b() as u32
                > 383;
        let glow_boost: f32 = if light { 1.9 } else { 1.0 };

        // Fondo: gradiente verticale sottile dal chart_bg verso l'elevated del tema.
        let bg_top = mix_color(palette.chart_bg, palette.elevated, 0.30);
        let bg_bottom = palette.chart_bg;
        let bands = 24;
        for i in 0..bands {
            let t0 = i as f32 / bands as f32;
            let t1 = (i + 1) as f32 / bands as f32;
            let band = egui::Rect::from_min_max(
                Pos2::new(rect.left(), rect.top() + rect.height() * t0),
                Pos2::new(rect.right(), rect.top() + rect.height() * t1 + 0.5),
            );
            painter.rect_filled(band, 0.0, mix_color(bg_top, bg_bottom, t0));
        }
        // Vignettatura morbida ai lati: strisce con opacità decrescente verso il centro.
        let vig_bands = 8;
        let vig_w = rect.width() * 0.08 / vig_bands as f32;
        for i in 0..vig_bands {
            let t = i as f32 / vig_bands as f32;
            let alpha = ((1.0 - t) * (1.0 - t) * 18.0) as u8;
            if alpha == 0 {
                continue;
            }
            let color = Color32::from_black_alpha(alpha);
            let lx = rect.left() + i as f32 * vig_w;
            painter.rect_filled(
                egui::Rect::from_min_max(
                    Pos2::new(lx, rect.top()),
                    Pos2::new(lx + vig_w + 0.5, rect.bottom()),
                ),
                0.0,
                color,
            );
            let rx = rect.right() - (i as f32 + 1.0) * vig_w;
            painter.rect_filled(
                egui::Rect::from_min_max(
                    Pos2::new(rx - 0.5, rect.top()),
                    Pos2::new(rx + vig_w, rect.bottom()),
                ),
                0.0,
                color,
            );
        }

        // Griglia appena percettibile.
        let grid = palette.grid.gamma_multiply(0.22);
        let mut gx = rect.left() + GRID_STEP;
        while gx < rect.right() {
            painter.line_segment(
                [Pos2::new(gx, rect.top()), Pos2::new(gx, rect.bottom())],
                Stroke::new(1.0, grid),
            );
            gx += GRID_STEP;
        }
        let mut gy = rect.top() + GRID_STEP;
        while gy < rect.bottom() {
            painter.line_segment(
                [Pos2::new(rect.left(), gy), Pos2::new(rect.right(), gy)],
                Stroke::new(1.0, grid),
            );
            gy += GRID_STEP;
        }

        // Senza hop o etichette: segnaposto.
        let hops = self.states.len();
        if hops == 0 || labels.is_empty() {
            painter.text(
                rect.center(),
                Align2::CENTER_CENTER,
                lang.tr("nessun hop da mostrare"),
                FontId::proportional(13.0),
                palette.muted,
            );
            return;
        }

        // Striscia di log in una fascia alta separata, ritagliata alla sola fascia:
        // scorre verso sinistra con dissolvenza e non tocca palette o etichette.
        let log_h = log_band_height(rect.height());
        let log_y = rect.top() + ((log_h - 13.0) * 0.5).max(0.0);
        let log_clip =
            egui::Rect::from_min_max(rect.min, Pos2::new(rect.right(), rect.top() + log_h));
        let log_painter = ui.painter_at(log_clip);
        // Impaginazione dalla più recente alla più vecchia: ogni riga è confinata a
        // sinistra della successiva, così le righe di hop diversi non si sovrappongono.
        let mut cursor = f32::INFINITY;
        for line in self.log.iter().rev() {
            let elapsed = line.born.elapsed().as_secs_f32();
            let natural = rect.right() - elapsed * LOG_SPEED;
            let x_right = natural.min(cursor);
            let text = if lang.is_it() {
                line.text.clone()
            } else {
                line.text.replace(" · perso", " · lost")
            };
            let width = text.chars().count() as f32 * 7.2;
            cursor = x_right - width - 18.0;
            let x_left = x_right - width;
            if x_right <= rect.left() || x_left >= rect.right() {
                continue;
            }
            let fade_in = ((rect.right() - x_right) / LOG_FADE).clamp(0.0, 1.0);
            let fade_out = ((x_left - rect.left()) / LOG_FADE).clamp(0.0, 1.0);
            let alpha = fade_in.min(fade_out);
            if alpha <= 0.02 {
                continue;
            }
            let color = palette.text.gamma_multiply(alpha * 0.55);
            log_painter.text(
                Pos2::new(x_right, log_y),
                Align2::RIGHT_TOP,
                &text,
                FontId::monospace(12.0),
                color,
            );
        }

        // Area di gioco: rail «il mio host» a sinistra, colonna di palette a destra (una per hop).
        // Margini verticali per il bagliore: le palette non entrano nella fascia log/basso.
        let top = rect.top() + log_h + 10.0;
        let bottom = (rect.bottom() - LABEL_BAND_H - 10.0).max(top + 1.0);
        let play_h = (bottom - top).max(1.0);
        let pad_w = 8.0;
        // Spazio a sinistra per l'etichetta «il mio host», speculare a quello degli IP.
        let left_label_space = (rect.width() * 0.20).clamp(78.0, 130.0);
        let left_x = rect.left() + left_label_space;
        let label_space = (rect.width() * 0.28).clamp(56.0, 150.0);
        let right_x = (rect.right() - label_space - pad_w).max(left_x + pad_w + 20.0);
        let pad_h = (play_h / hops as f32 * 0.55).clamp(10.0, 120.0);
        let y_of_hop = |i: usize| top + hop_lane(i, hops) * play_h;
        let (label_font, label_step) = label_layout(hops, play_h);

        // Registra l'impatto sulla paletta destra: la prima volta che ogni pallina
        // raggiunge la paletta (metà giro), annota istante e colore per l'hop.
        let now = Instant::now();
        let hits_len = self.hits.borrow().len();
        if hits_len != hops {
            self.hits.borrow_mut().resize(hops, None);
        }
        if self.waves.borrow().len() != hops {
            self.waves.borrow_mut().resize(hops, Vec::new());
        }
        for ball in &self.balls {
            if ball.hit_logged.get() {
                continue;
            }
            let dur = ball.duration_ms();
            if ball.start.elapsed().as_secs_f64() * 1000.0 < dur * 0.5 {
                continue;
            }
            ball.hit_logged.set(true);
            if ball.hop < hops {
                let rtt = (!ball.lost).then_some(ball.rtt_ms);
                let color = ball_color(rtt, th.rtt_warn, th.rtt_bad, palette);
                self.hits.borrow_mut()[ball.hop] = Some((now, color));
                push_wave(&mut self.waves.borrow_mut()[ball.hop], (now, color));
            }
        }
        for list in self.waves.borrow_mut().iter_mut() {
            list.retain(|(at, _)| at.elapsed().as_secs_f32() < SHOCKWAVE_SECS);
        }

        // Palette come sorgenti di luce: capsule sottili con strati di bagliore morbido
        // (niente barra piena e piatta).
        let draw_paddle = |center: Pos2, w: f32, h: f32, glow: f32, core: f32, tint: Color32| {
            let radius = |rw: f32| egui::CornerRadius::same((rw * 0.5).ceil() as u8);
            for (extra, alpha) in [(18.0, 0.055), (10.0, 0.11), (4.0, 0.22)] {
                painter.rect_filled(
                    egui::Rect::from_center_size(center, egui::vec2(w + extra, h + extra)),
                    radius(w + extra),
                    tint.gamma_multiply((alpha * glow * glow_boost).min(0.55)),
                );
            }
            painter.rect_filled(
                egui::Rect::from_center_size(center, egui::vec2(w, h)),
                radius(w),
                tint.gamma_multiply(core),
            );
            if w >= 4.0 {
                let highlight = egui::Rect::from_min_size(
                    Pos2::new(center.x - w * 0.5 + 1.0, center.y - h * 0.5 + 1.5),
                    egui::vec2((w - 2.0).max(1.0), 2.5),
                );
                painter.rect_filled(
                    highlight,
                    radius(2.5),
                    mix_color(tint, Color32::WHITE, 0.65).gamma_multiply(0.7),
                );
            }
        };

        // Rail «il mio host»: quasi una spia luminosa, sottile e tenue, estesa in verticale
        // quanto basta a coprire le altezze degli hop; etichetta dietro (a sinistra) del rail.
        let top_hop_y = y_of_hop(hops - 1);
        let bot_hop_y = y_of_hop(0);
        let left_center_y = (top_hop_y + bot_hop_y) * 0.5;
        let left_h = ((bot_hop_y - top_hop_y) + pad_h * 0.6).min(play_h);
        draw_paddle(
            Pos2::new(left_x + pad_w * 0.5, left_center_y),
            3.0,
            left_h.max(pad_h * 0.5),
            1.35,
            0.50,
            palette.accent,
        );
        painter.text(
            Pos2::new(left_x - 2.0, left_center_y),
            Align2::RIGHT_CENTER,
            lang.tr("il mio host"),
            FontId::monospace(label_font),
            palette.muted,
        );

        // Onde d'urto: anelli al punto di contatto che si allargano e sfumano (clip all'area
        // di gioco, così non entrano nella fascia log né toccano le etichette in alto).
        let wave_clip =
            egui::Rect::from_min_max(Pos2::new(rect.left(), top), Pos2::new(rect.right(), bottom));
        let wave_painter = ui.painter_at(wave_clip);
        for (i, list) in self.waves.borrow().iter().enumerate() {
            let center = Pos2::new(right_x + pad_w * 0.5, y_of_hop(i.min(hops - 1)));
            for (at, color) in list {
                let age = at.elapsed().as_secs_f32();
                let Some((radius, alpha)) = shockwave(age, SHOCKWAVE_SECS) else {
                    continue;
                };
                let width = (1.0 + 1.2 * alpha).clamp(0.8, 2.0);
                wave_painter.circle_stroke(
                    center,
                    radius,
                    Stroke::new(width, color.gamma_multiply(alpha)),
                );
            }
        }

        // Palette a destra: una per hop, dal più basso (indice minore) al più alto.
        // Etichette mai sovrapposte: font ridotto e, se serve, solo indici multipli di `step`.
        for i in 0..hops {
            let y = y_of_hop(i);
            // Paletta colpita da poco: tinta del colore della pallina che sfuma all'originale.
            let tint = match self.hits.borrow().get(i).and_then(|h| *h) {
                Some((at, color)) => hit_flash_color(
                    color,
                    palette.accent,
                    at.elapsed().as_secs_f32(),
                    HIT_FLASH_SECS,
                ),
                None => palette.accent,
            };
            draw_paddle(
                Pos2::new(right_x + pad_w * 0.5, y),
                5.0,
                pad_h,
                1.15,
                0.88,
                tint,
            );
            if let Some(label) = labels.get(i) {
                if i % label_step == 0 && !label.is_empty() {
                    painter.text(
                        Pos2::new(right_x + pad_w + 5.0, y),
                        Align2::LEFT_CENTER,
                        label,
                        FontId::monospace(label_font),
                        palette.muted,
                    );
                }
            }
        }
        // Palline con scia a nastro, sbuffo al rimbalzo e bagliore, sulla corsia del loro hop.
        let travel = (right_x - (left_x + pad_w)).max(1.0);
        let x_of = |pos: f32| left_x + pad_w + pos * travel;
        for ball in &self.balls {
            let base_y = top + ball_lane(ball.hop.min(hops - 1), hops) * play_h;
            let elapsed = ball.start.elapsed();
            let elapsed_ms = elapsed.as_secs_f64() * 1000.0;
            let dur = ball.duration_ms();
            let over_ms = elapsed_ms - dur;
            if over_ms >= GHOST_MS {
                continue;
            }
            let frac = (elapsed_ms / dur).min(1.0);
            // Durante il giro vale 1; dopo la fine sfuma in GHOST_MS salendo piano.
            let ghost_t = (over_ms / GHOST_MS).clamp(0.0, 1.0) as f32;
            let ghost = 1.0 - ghost_t;
            let rise = ghost_t * 14.0;
            let y_at = |_frac: f64| (base_y - rise).clamp(top, bottom);
            let rtt = (!ball.lost).then_some(ball.rtt_ms);
            let color = ball_color(rtt, th.rtt_warn, th.rtt_bad, palette);
            let smoke = trail_color(rtt, th.rtt_warn, th.rtt_bad, palette);

            // Scia a nastro continuo: polilinea a più righe trasversali (centro intenso,
            // bordi morbidi), larghezza ondulata e opacità che cala nel tempo e verso la coda.
            let trail_frac = if ball.lost && frac > 0.5 { 0.5 } else { frac };
            let mut ribbon: Vec<(Pos2, f32, f32)> = Vec::with_capacity(TRAIL_LEN + 1);
            ribbon.push((
                Pos2::new(x_of(ball_position(frac, ball.lost)), y_at(frac)),
                ribbon_half_width(0.0),
                0.55 * ghost,
            ));
            for k in 0..TRAIL_LEN {
                let Some(pos) = trail_position(trail_frac, ball.lost, k) else {
                    continue;
                };
                let t = k as f32 / (TRAIL_LEN - 1) as f32;
                let f = trail_frac - (k + 1) as f64 * TRAIL_STEP;
                // Età del punto (ms) + penalità per i tratti vecchi: dissipazione nel tempo.
                let age_ms = (elapsed_ms - f * dur).max(0.0) + k as f64 * 60.0;
                let dissip = (-age_ms / DISSIP_MS).exp() as f32;
                ribbon.push((
                    Pos2::new(x_of(pos), y_at(f)),
                    ribbon_half_width(t),
                    trail_alpha(k) * ghost * dissip,
                ));
            }
            // Alone largo e tenue (fumo) sotto, nastro centrale più deciso sopra.
            draw_ribbon(&painter, &ribbon, 2.6, 0.22, smoke);
            draw_ribbon(&painter, &ribbon, 1.0, 1.0, smoke);

            // Sbuffo al rimbalzo: particelle morbide che salgono, si espandono e svaniscono.
            let contacts = [
                (Duration::from_secs_f64(dur / 2000.0), 1.0f32),
                (Duration::from_secs_f64(dur / 1000.0), 0.0),
            ];
            for (i, (at, pos_x)) in contacts.iter().enumerate() {
                if ball.lost && i == 1 {
                    continue;
                }
                if elapsed < *at {
                    continue;
                }
                let age_ms = (elapsed - *at).as_secs_f64() * 1000.0;
                let contact_y = if i == 0 { y_at(0.5) } else { y_at(1.0) };
                for j in 0..PUFF_CIRCLES {
                    let Some((dx, dy, radius, alpha)) = puff_circle(age_ms, j) else {
                        continue;
                    };
                    let p = Pos2::new(x_of(*pos_x) + dx, contact_y + dy);
                    painter.circle_filled(p, radius * 2.1, color.gamma_multiply(alpha * 0.22));
                    painter.circle_filled(p, radius, color.gamma_multiply(alpha));
                }
            }

            // Punto di luce morbido: alone diffuso ampio (sorgente luminosa, non pallino
            // con bordo netto), nucleo piccolo e punto quasi bianco al centro.
            let pos = ball_position(frac, ball.lost);
            let scale = 1.0 + 0.55 * (1.0 - ghost);
            let center = Pos2::new(x_of(pos), y_at(frac));
            for (r, a) in [(19.0, 0.040), (14.0, 0.075), (10.0, 0.13), (6.5, 0.26)] {
                painter.circle_filled(
                    center,
                    r * scale,
                    color.gamma_multiply((a * glow_boost).min(0.55) * ghost),
                );
            }
            painter.circle_filled(center, 2.8 * scale, color.gamma_multiply(0.90 * ghost));
            painter.circle_filled(
                center,
                1.3 * scale,
                mix_color(color, Color32::WHITE, 0.85).gamma_multiply(ghost),
            );
        }
    }
}

/// Hash deterministico (splitmix64) per l'irregolarità delle particelle della nube.
fn splitmix(seq: u64) -> u64 {
    let mut z = seq.wrapping_add(0x9E37_79B9_7F4A_7C15);
    z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
    z ^ (z >> 31)
}

/// Corsia verticale (0..=1) di una pallina: deterministica dall'indice dell'hop.
pub fn ball_lane(hop: usize, hops: usize) -> f32 {
    hop_lane(hop, hops)
}

/// Impaginazione delle etichette degli hop: `(font, passo)`.
/// Il passo è calcolato perché etichette visibili (indici multipli del passo)
/// distino almeno `font + 2` px: non si sovrappongono mai.
pub fn label_layout(hop_count: usize, play_h: f32) -> (f32, usize) {
    if hop_count == 0 {
        return (11.0, 1);
    }
    let cell = (play_h / hop_count as f32).max(0.5);
    let font = if cell >= 16.0 { 11.0 } else { 9.0 };
    let line = font + 2.0;
    let step = ((line / cell).ceil() as usize).max(1);
    (font, step)
}

/// Corsia verticale (0..=1) della paletta dell'hop `index` su `count` hop:
/// l'indice minore sta in basso (lane maggiore), il maggiore in alto.
pub fn hop_lane(index: usize, count: usize) -> f32 {
    if count == 0 {
        return 0.5;
    }
    let i = index.min(count - 1);
    1.0 - (i as f32 + 0.5) / count as f32
}

/// Tetto di palline attive: proporzionale agli hop, con massimo `MAX_BALLS`.
pub fn ball_cap(hop_count: usize) -> usize {
    (hop_count * BALLS_PER_HOP).min(MAX_BALLS)
}

/// Colore di pallina e scia: stessa scala della legenda; nullo/negativo/non finito → perso.
pub fn ball_color(rtt_ms: Option<f64>, warn: f64, bad: f64, palette: &Palette) -> egui::Color32 {
    match rtt_ms {
        Some(ms) if ms.is_finite() && ms >= 0.0 => rtt_color(ms, warn, bad, palette),
        _ => palette.lost,
    }
}

/// Colore della scia: identico a quello della pallina.
pub fn trail_color(rtt_ms: Option<f64>, warn: f64, bad: f64, palette: &Palette) -> egui::Color32 {
    ball_color(rtt_ms, warn, bad, palette)
}

/// Larghezza (metà) del nastro della scia: cala dalla testa (`t = 0`) alla coda (`t = 1`)
/// con piccole onde sovrapposte, così i bordi sono sfrangiati come fumo.
pub fn ribbon_half_width(t: f32) -> f32 {
    let t = t.clamp(0.0, 1.0);
    let base = 3.2 * (1.0 - 0.72 * t);
    let wobble = 1.0 + 0.16 * (t * 17.0 + 0.6).sin() + 0.09 * (t * 39.0).sin();
    (base * wobble).max(0.7)
}

/// Disegna il nastro come mesh a più righe trasversali: centro intenso, bordi sfumati
/// (feather), con un alone largo opzionale e colore per vertice (sfumatura continua).
fn draw_ribbon(
    painter: &egui::Painter,
    points: &[(egui::Pos2, f32, f32)],
    width_scale: f32,
    alpha_scale: f32,
    color: egui::Color32,
) {
    if points.len() < 2 {
        return;
    }
    let mut mesh = egui::Mesh::default();
    let rows = RIBBON_ROWS;
    for (idx, (p, half_w, alpha)) in points.iter().enumerate() {
        let prev = if idx == 0 { *p } else { points[idx - 1].0 };
        let next = points.get(idx + 1).map_or(*p, |q| q.0);
        let mut dir = next - prev;
        let len = dir.length();
        dir = if len > 1e-3 {
            dir / len
        } else {
            egui::vec2(1.0, 0.0)
        };
        // Perpendicolare alla direzione locale (la pallina viaggia in orizzontale).
        let normal = egui::vec2(-dir.y, dir.x);
        let base_alpha = alpha * alpha_scale;
        for r in 0..rows {
            let u = -1.0 + 2.0 * r as f32 / (rows - 1) as f32;
            let feather = (1.0 - u * u).max(0.0).powf(1.5);
            let a = (base_alpha * feather).clamp(0.0, 1.0);
            mesh.vertices.push(egui::epaint::Vertex {
                pos: *p + normal * (*half_w * width_scale * u),
                uv: egui::epaint::WHITE_UV,
                color: color.gamma_multiply(a),
            });
        }
        if idx > 0 {
            let cur = idx as u32 * rows as u32;
            let prev_row = cur - rows as u32;
            for r in 0..rows as u32 - 1 {
                let a = prev_row + r;
                let b = cur + r;
                mesh.indices
                    .extend_from_slice(&[a, b, a + 1, a + 1, b, b + 1]);
            }
        }
    }
    painter.add(egui::Shape::mesh(mesh));
}

/// Colore della paletta colpita: a `elapsed_s = 0` è quello della pallina, a
/// `elapsed_s >= duration_s` torna all'originale, con transizione morbida.
pub fn hit_flash_color(
    ball: egui::Color32,
    original: egui::Color32,
    elapsed_s: f32,
    duration_s: f32,
) -> egui::Color32 {
    if duration_s <= 0.0 || elapsed_s <= 0.0 {
        return if duration_s <= 0.0 { original } else { ball };
    }
    let t = (elapsed_s / duration_s).clamp(0.0, 1.0);
    mix_color(ball, original, t)
}

/// Raggio (px) e opacità dell'onda d'urto a `age_s` dal colpo: `None` fuori durata.
/// Il raggio cresce fino a `SHOCKWAVE_MAX_RADIUS`, l'opacità cala fino a 0.
pub fn shockwave(age_s: f32, duration_s: f32) -> Option<(f32, f32)> {
    if age_s < 0.0 || duration_s <= 0.0 || age_s >= duration_s {
        return None;
    }
    let t = (age_s / duration_s).clamp(0.0, 1.0);
    let ease = 1.0 - (1.0 - t) * (1.0 - t);
    let radius = 4.0 + (SHOCKWAVE_MAX_RADIUS - 4.0) * ease;
    let alpha = 0.55 * (1.0 - t).powf(1.5);
    Some((radius, alpha))
}

/// Aggiunge un'onda al trattino, scartando la più vecchia oltre `MAX_WAVES`.
fn push_wave(list: &mut Vec<(Instant, egui::Color32)>, wave: (Instant, egui::Color32)) {
    if list.len() >= MAX_WAVES {
        list.remove(0);
    }
    list.push(wave);
}

/// Interpolazione lineare fra due colori; `t` viene limitato a 0..=1.
fn mix_color(a: egui::Color32, b: egui::Color32, t: f32) -> egui::Color32 {
    let t = t.clamp(0.0, 1.0);
    let f = |x: u8, y: u8| (x as f32 + (y as f32 - x as f32) * t).round() as u8;
    egui::Color32::from_rgb(f(a.r(), b.r()), f(a.g(), b.g()), f(a.b(), b.b()))
}

/// Posizione orizzontale (0..=1) data la frazione di andata+ritorno trascorsa.
/// Andata 0→1 nella prima metà, ritorno 1→0 nella seconda; la persa arriva a 1 e resta.
pub fn ball_position(frac: f64, lost: bool) -> f32 {
    let frac = frac.clamp(0.0, 1.0);
    if lost {
        return (frac * 2.0).min(1.0) as f32;
    }
    let pos = if frac <= 0.5 {
        frac * 2.0
    } else {
        (1.0 - frac) * 2.0
    };
    pos.clamp(0.0, 1.0) as f32
}

/// Opacità del punto `k` della scia (0 = più vicino alla pallina, il più intenso).
/// Curva morbida: i punti vecchi, verso l'origine, svaniscono prima.
pub fn trail_alpha(k: usize) -> f32 {
    if TRAIL_LEN <= 1 {
        return 0.5;
    }
    let t = (k as f32 / (TRAIL_LEN - 1) as f32).clamp(0.0, 1.0);
    0.05 + 0.45 * (1.0 - t).powf(1.6)
}

/// Particella `j` dello sbuffo al rimbalzo a `age_ms` dal contatto:
/// `Some((dx, dy, raggio, opacità))`, `None` fuori dalla sua durata.
/// Ogni particella ha direzione, velocità, durata e raggio leggermente diversi;
/// si espande, sale piano e sfuma in modo continuo e irregolare.
pub fn puff_circle(age_ms: f64, j: usize) -> Option<(f32, f32, f32, f32)> {
    if age_ms < 0.0 || j >= PUFF_CIRCLES {
        return None;
    }
    let h = splitmix(j as u64 + 0x51ED_270B);
    let ux = ((h & 0xFFFF) as f32 / 65535.0) * 2.0 - 1.0;
    let uy = (((h >> 16) & 0xFFFF) as f32 / 65535.0) * 2.0 - 1.0;
    let ur = ((h >> 32) & 0xFFFF) as f32 / 65535.0;
    let life = PUFF_MS * (0.55 + 0.45 * f64::from(ur));
    if age_ms >= life {
        return None;
    }
    let p = (age_ms / life) as f32;
    let hx = ux.abs().max(0.25) * ux.signum();
    let dx = hx * (1.5 + 6.5 * p) * (0.6 + 0.6 * ur);
    let dy = -(1.5 + 10.0 * p) * (0.45 + 0.55 * (uy * 0.5 + 0.5));
    let radius = (1.6 + 5.2 * p) * (0.7 + 0.6 * ur);
    let alpha = 0.30 * (1.0 - p).powf(1.5) * (0.6 + 0.5 * ur);
    Some((dx, dy, radius.max(0.5), alpha.max(0.0)))
}

/// Posizione orizzontale del punto `k` della scia, `k` istanti indietro nel tempo.
pub fn trail_position(frac: f64, lost: bool, k: usize) -> Option<f32> {
    let f = frac - (k + 1) as f64 * TRAIL_STEP;
    if f < 0.0 || (lost && f > 0.5) {
        return None;
    }
    Some(ball_position(f, lost))
}

/// RTT in secondi → millisecondi, limitato a un intervallo visibile.
pub fn visible_rtt_ms(rtt_seconds: f64) -> f64 {
    let ms = rtt_seconds * 1000.0;
    if ms.is_nan() {
        return MIN_RTT_MS;
    }
    ms.clamp(MIN_RTT_MS, MAX_RTT_MS)
}

/// Altezza della fascia log: 16-18 px con spazio normale, ridotta se il pannello è basso.
fn log_band_height(panel_h: f32) -> f32 {
    (panel_h * 0.15).clamp(LOG_BAND_MIN, LOG_BAND_MAX)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::HopData;

    fn one(hop: &HopData) -> [HopData; 1] {
        [hop.clone()]
    }

    #[test]
    fn ball_position_maps_elapsed_to_round_trip() {
        for (frac, expected) in [(0.0, 0.0), (0.25, 0.5), (0.5, 1.0), (0.75, 0.5), (1.0, 0.0)] {
            let pos = ball_position(frac, false);
            assert!(
                (pos - expected).abs() < 1e-6,
                "{frac} -> {pos} != {expected}"
            );
            assert!((0.0..=1.0).contains(&pos));
        }
        assert!((0.0..=1.0).contains(&ball_position(-1.0, false)));
        assert!((0.0..=1.0).contains(&ball_position(2.0, false)));
    }

    #[test]
    fn lost_ball_never_returns() {
        for frac in [0.5, 0.75, 1.0, 2.0] {
            assert_eq!(ball_position(frac, true), 1.0);
        }
        assert_eq!(ball_position(0.25, true), 0.5);
    }

    #[test]
    fn rtt_is_clamped_to_visible_range() {
        assert_eq!(visible_rtt_ms(0.0), 300.0);
        assert_eq!(visible_rtt_ms(0.010), 300.0);
        assert!((visible_rtt_ms(0.500) - 500.0).abs() < 1e-9);
        assert_eq!(visible_rtt_ms(10.0), 5000.0);
    }

    #[test]
    fn trail_alpha_decreases_from_half_to_light() {
        let alphas: Vec<f32> = (0..TRAIL_LEN).map(trail_alpha).collect();
        assert!((alphas[0] - 0.5).abs() < 1e-3, "{alphas:?}");
        assert!((alphas[TRAIL_LEN - 1] - 0.05).abs() < 1e-3, "{alphas:?}");
        assert!(alphas.windows(2).all(|w| w[0] > w[1]), "{alphas:?}");
        assert!(alphas.iter().all(|a| *a > 0.0));
    }

    #[test]
    fn trail_positions_lie_behind_the_ball() {
        let frac = 0.25;
        let head = ball_position(frac, false);
        let mut prev = head;
        for k in 0..TRAIL_LEN {
            let pos = trail_position(frac, false, k).expect("posizione della scia");
            assert!(pos < prev, "k={k}: {pos} non dietro {prev}");
            assert!((0.0..=1.0).contains(&pos));
            prev = pos;
        }
        assert!(trail_position(0.0, false, 0).is_none());
        assert!(trail_position(0.75, true, 0).is_none());
    }

    #[test]
    fn ribbon_tapers_from_head_to_tail() {
        let head = ribbon_half_width(0.0);
        let tail = ribbon_half_width(1.0);
        assert!(head > tail && tail > 0.0, "{head} {tail}");
        let widths: Vec<f32> = (0..=40)
            .map(|i| ribbon_half_width(i as f32 / 40.0))
            .collect();
        assert!(widths.iter().all(|w| *w > 0.0));
        assert!(
            widths.windows(2).any(|w| w[1] > w[0]),
            "i bordi devono essere ondulati, non monotoni"
        );
    }

    #[test]
    fn ball_and_trail_share_legend_color() {
        let p = Palette::dark();
        for ms in [10.0, 50.0, 150.0] {
            let expected = rtt_color(ms, 30.0, 100.0, &p);
            assert_eq!(ball_color(Some(ms), 30.0, 100.0, &p), expected);
            assert_eq!(trail_color(Some(ms), 30.0, 100.0, &p), expected);
            assert_eq!(
                ball_color(Some(ms), 30.0, 100.0, &p),
                trail_color(Some(ms), 30.0, 100.0, &p)
            );
        }
        assert_eq!(ball_color(None, 30.0, 100.0, &p), p.lost);
        assert_eq!(ball_color(Some(-1.0), 30.0, 100.0, &p), p.lost);
        assert_eq!(trail_color(Some(f64::NAN), 30.0, 100.0, &p), p.lost);
        assert_eq!(trail_color(None, 30.0, 100.0, &p), p.lost);
    }

    #[test]
    fn puff_expands_and_fades_within_its_duration() {
        assert!(puff_circle(-1.0, 0).is_none());
        assert!(puff_circle(PUFF_MS, 0).is_none());
        assert!(puff_circle(10.0, PUFF_CIRCLES).is_none());
        let early = puff_circle(10.0, 0).expect("sbuffo iniziale");
        let late = puff_circle(100.0, 0).expect("sbuffo in corso");
        assert!(late.2 > early.2, "il raggio deve espandersi");
        assert!(late.3 < early.3, "l'opacità deve calare");
        assert!(early.3 > 0.0 && late.3 > 0.0);
        assert!(early.1 < 0.0, "le particelle salgono");
    }

    #[test]
    fn ball_height_is_deterministic_by_hop_index() {
        let count = 5;
        // Stessa richiesta, stesso risultato: nessuna casualità.
        for i in 0..count {
            assert_eq!(ball_lane(i, count), ball_lane(i, count));
        }
        // Altezze diverse per hop diversi, ordinate dal basso verso l'alto, in 0..=1.
        for i in 0..count {
            let lane = ball_lane(i, count);
            assert!((0.0..=1.0).contains(&lane));
            assert!(lane > 0.0 && lane < 1.0);
            if i + 1 < count {
                assert!(lane > ball_lane(i + 1, count));
            }
        }
        // Indice fuori intervallo: clampato come il controllo su hop_lane.
        assert_eq!(ball_lane(99, count), ball_lane(count - 1, count));
        assert_eq!(ball_lane(0, 1), 0.5);
    }

    #[test]
    fn update_spawns_one_ball_per_real_sample_in_order() {
        let mut pong = Pong::new();
        let mut hop = HopData::new(1, None);
        hop.record(0.0, Some(0.050));
        hop.record(1.62, Some(5.200));
        hop.record(2.5, None);
        pong.update(&one(&hop));
        assert_eq!(pong.balls.len(), 3);
        assert_eq!(pong.balls[0].hop, 0);
        assert!((pong.balls[0].rtt_ms - 300.0).abs() < 1e-6, "clamp minimo");
        assert!(!pong.balls[0].lost);
        assert!(
            (pong.balls[1].rtt_ms - 5000.0).abs() < 1e-6,
            "clamp massimo"
        );
        assert!(!pong.balls[1].lost);
        assert!(pong.balls[2].lost, "timeout reale → pallina persa");

        // Senza campioni nuovi non nascono palline (nessun timer di riempimento).
        std::thread::sleep(Duration::from_millis(600));
        pong.update(&one(&hop));
        assert_eq!(pong.balls.len(), 3, "nessuna pallina finta dal timer");
    }

    #[test]
    fn hit_flash_fades_from_ball_to_original() {
        let ball = egui::Color32::from_rgb(255, 92, 92);
        let original = egui::Color32::from_rgb(76, 194, 255);
        assert_eq!(hit_flash_color(ball, original, 0.0, 3.0), ball);
        assert_eq!(hit_flash_color(ball, original, 3.0, 3.0), original);
        assert_eq!(hit_flash_color(ball, original, 9.0, 3.0), original);
        let mid = hit_flash_color(ball, original, 1.5, 3.0);
        let half = |a: u8, b: u8| (i32::from(a) + i32::from(b)) as f32 / 2.0;
        for (got, avg) in [
            (mid.r(), half(ball.r(), original.r())),
            (mid.g(), half(ball.g(), original.g())),
            (mid.b(), half(ball.b(), original.b())),
        ] {
            assert!((f32::from(got) - avg).abs() <= 1.0, "canale {got} != {avg}");
        }
        // La tinta cambia in modo continuo anche a tempi intermedi.
        let quarter = hit_flash_color(ball, original, 0.75, 3.0);
        assert_ne!(quarter, ball);
        assert_ne!(quarter, original);
    }

    #[test]
    fn shockwave_expands_and_fades_to_zero() {
        assert!(shockwave(-0.1, SHOCKWAVE_SECS).is_none());
        assert!(shockwave(SHOCKWAVE_SECS, SHOCKWAVE_SECS).is_none());
        assert!(shockwave(2.5, SHOCKWAVE_SECS).is_none());
        let mut prev_r = 0.0f32;
        let mut prev_a = f32::INFINITY;
        for step in 0..20 {
            let age = step as f32 / 20.0 * SHOCKWAVE_SECS;
            let (r, a) = shockwave(age, SHOCKWAVE_SECS).expect("onda attiva");
            assert!(r > prev_r, "il raggio deve crescere: {r} <= {prev_r}");
            assert!(a < prev_a, "l'opacità deve calare: {a} >= {prev_a}");
            assert!(r <= SHOCKWAVE_MAX_RADIUS + 1e-3);
            assert!((0.0..=1.0).contains(&a));
            prev_r = r;
            prev_a = a;
        }
        assert!(
            prev_a > 0.0 && prev_a < 0.05,
            "residuo a fine vita: {prev_a}"
        );
        assert!(
            shockwave(SHOCKWAVE_SECS, SHOCKWAVE_SECS).is_none(),
            "a 2 s opacità 0"
        );
    }

    #[test]
    fn waves_per_paddle_are_capped() {
        let c = egui::Color32::WHITE;
        let now = Instant::now();
        let mut list = Vec::new();
        for i in 0..12u64 {
            push_wave(&mut list, (now + Duration::from_millis(i), c));
        }
        assert_eq!(list.len(), MAX_WAVES);
        assert_eq!(
            list[0].0,
            now + Duration::from_millis(4),
            "scartate le più vecchie"
        );
    }

    #[test]
    fn paddle_hit_is_recorded_when_ball_reaches_it() {
        let p = Palette::dark();
        let th = Thresholds {
            rtt_warn: 30.0,
            rtt_bad: 100.0,
            jitter_warn: 10.0,
            jitter_bad: 30.0,
            loss_warn: 1.0,
            loss_bad: 5.0,
        };
        let mut pong = Pong::new();
        let mut hop = HopData::new(1, None);
        hop.record(0.0, Some(0.500));
        pong.update(&one(&hop));
        assert!(pong.hits.borrow()[0].is_none());
        let labels = vec!["127.0.0.1".to_string()];
        let ctx = egui::Context::default();
        // Prima del contatto (metà giro = 250 ms) non succede nulla.
        let mut out = ctx.run_ui(egui::RawInput::default(), |ui| {
            ui.allocate_ui_with_layout(
                egui::vec2(300.0, 240.0),
                egui::Layout::top_down(egui::Align::Min),
                |ui| pong.draw(ui, &p, &th, &labels),
            );
        });
        out.textures_delta.clear();
        assert!(
            pong.hits.borrow()[0].is_none(),
            "nessun colpo prima della paletta"
        );
        // Dopo il contatto la paletta ricorda istante e colore della pallina.
        pong.balls[0].start = Instant::now() - Duration::from_millis(300);
        let mut out = ctx.run_ui(egui::RawInput::default(), |ui| {
            ui.allocate_ui_with_layout(
                egui::vec2(300.0, 240.0),
                egui::Layout::top_down(egui::Align::Min),
                |ui| pong.draw(ui, &p, &th, &labels),
            );
        });
        out.textures_delta.clear();
        let hit = pong.hits.borrow()[0].expect("colpo registrato");
        assert_eq!(hit.1, rtt_color(500.0, 30.0, 100.0, &p));
        assert!(hit.0.elapsed() < Duration::from_secs(3));
        assert_eq!(pong.waves.borrow()[0].len(), 1, "un'onda d'urto al colpo");
        assert_eq!(pong.waves.borrow()[0][0].1, hit.1);
    }

    #[test]
    fn hop_paddles_ordered_bottom_to_top() {
        let count = 4;
        for i in 0..count - 1 {
            assert!(
                hop_lane(i, count) > hop_lane(i + 1, count),
                "l'hop {i} deve stare più in basso dell'hop {}",
                i + 1
            );
        }
        for i in 0..count {
            let lane = hop_lane(i, count);
            assert!((0.0..=1.0).contains(&lane));
        }
        assert_eq!(hop_lane(0, 1), 0.5);
        assert_eq!(hop_lane(3, 4), hop_lane(9, 4));
    }

    #[test]
    fn ball_cap_scales_with_hop_count() {
        assert_eq!(ball_cap(1), 12);
        assert_eq!(ball_cap(3), 36);
        assert_eq!(ball_cap(10), 80);

        let mut pong = Pong::new();
        let mut hops: Vec<HopData> = (1..=3).map(|ttl| HopData::new(ttl, None)).collect();
        for i in 0..100 {
            for hop in &mut hops {
                hop.record(f64::from(i), Some(0.010));
            }
            pong.update(&hops);
        }
        assert_eq!(pong.balls.len(), ball_cap(3));
    }

    #[test]
    fn large_sample_jump_spawns_at_most_the_cap() {
        let mut pong = Pong::new();
        let mut hop = HopData::new(1, None);
        for i in 0..3600 {
            hop.record(f64::from(i), Some(0.010));
        }
        pong.update(&one(&hop));
        let cap = ball_cap(1);
        assert_eq!(pong.balls.len(), cap);
        pong.update(&one(&hop));
        assert_eq!(
            pong.balls.len(),
            cap,
            "l'update successiva non rigenera palline"
        );
    }

    #[test]
    fn ghost_survives_about_two_seconds_after_the_trip() {
        let mut pong = Pong::new();
        let mut hop = HopData::new(1, None);
        hop.record(0.0, Some(0.500));
        hop.record(1.0, Some(0.500));
        pong.update(&one(&hop));
        let now = Instant::now();
        let n = pong.balls.len();
        // Fine corsa un secondo fa: il fantasma è ancora attivo.
        let mut ball = pong.balls.pop().expect("pallina");
        ball.end = now - Duration::from_millis(1_000);
        pong.balls.push(ball);
        pong.update(&one(&hop));
        assert_eq!(pong.balls.len(), n, "il fantasma non va rimosso subito");
        // Fine corsa oltre due secondi fa: il fantasma è finito.
        let mut ball = pong.balls.pop().expect("pallina");
        ball.end = now - Duration::from_millis(2_100);
        pong.balls.push(ball);
        pong.update(&one(&hop));
        assert!(pong.balls.iter().all(|b| !b.finished(Instant::now())));
        assert!(pong.balls.len() < n, "il fantasma finito va rimosso");
    }

    #[test]
    fn multiple_hops_tag_their_balls() {
        let mut pong = Pong::new();
        let mut hops = [HopData::new(1, None), HopData::new(2, None)];
        hops[0].record(0.0, Some(0.400));
        hops[1].record(0.0, Some(0.600));
        pong.update(&hops);
        assert_eq!(pong.balls.len(), 2);
        assert_eq!(pong.balls[0].hop, 0);
        assert_eq!(pong.balls[1].hop, 1);
        assert!((pong.balls[0].rtt_ms - 400.0).abs() < 1e-6);
        assert!((pong.balls[1].rtt_ms - 600.0).abs() < 1e-6);
    }

    #[test]
    fn hop_labels_never_overlap() {
        for hops in [1usize, 2, 5, 10, 12, 20, 40] {
            for play_h in [40.0f32, 100.0, 240.0, 600.0] {
                let (font, step) = label_layout(hops, play_h);
                assert!(step >= 1);
                let cell = play_h / hops as f32;
                let gap = cell * step as f32;
                assert!(
                    gap + 1e-4 >= font + 2.0,
                    "hops={hops} play_h={play_h}: font={font} step={step} cell={cell} gap={gap}"
                );
            }
        }
        let (f, s) = label_layout(12, 100.0);
        assert_eq!((f, s), (9.0, 2), "12 hop in 100 px: una etichetta ogni due");
        assert_eq!(label_layout(1, 100.0), (11.0, 1));
    }

    #[test]
    fn layout_bands_do_not_overlap() {
        for h in [60.0f32, 120.0, 240.0, 800.0] {
            let log_h = log_band_height(h);
            assert!((LOG_BAND_MIN..=LOG_BAND_MAX).contains(&log_h));
            assert!(log_h + LABEL_BAND_H < h, "h={h} log={log_h}");
        }
    }

    #[test]
    fn draw_does_not_panic_on_real_egui_context() {
        let p = Palette::dark();
        let th = Thresholds {
            rtt_warn: 30.0,
            rtt_bad: 100.0,
            jitter_warn: 10.0,
            jitter_bad: 30.0,
            loss_warn: 1.0,
            loss_bad: 5.0,
        };
        let mut pong = Pong::new();
        let mut hops: Vec<HopData> = (1..=12).map(|ttl| HopData::new(ttl, None)).collect();
        hops[0].record(0.0, Some(0.012));
        hops[1].record(0.0, None);
        hops[2].record(0.0, Some(0.600));
        pong.update(&hops);
        let mut labels: Vec<String> = (1..=12).map(|i| format!("10.0.0.{i}")).collect();
        labels[2].clear();
        let empty: Vec<String> = Vec::new();
        let ctx = egui::Context::default();
        let mut output = ctx.run_ui(egui::RawInput::default(), |ui| {
            ui.allocate_ui_with_layout(
                egui::vec2(300.0, 240.0),
                egui::Layout::top_down(egui::Align::Min),
                |ui| pong.draw(ui, &p, &th, &labels),
            );
            ui.allocate_ui_with_layout(
                egui::vec2(200.0, 60.0),
                egui::Layout::top_down(egui::Align::Min),
                |ui| pong.draw(ui, &p, &th, &labels),
            );
            ui.allocate_ui_with_layout(
                egui::vec2(200.0, 120.0),
                egui::Layout::top_down(egui::Align::Min),
                |ui| pong.draw(ui, &p, &th, &empty),
            );
            ui.allocate_ui_with_layout(
                egui::vec2(200.0, 120.0),
                egui::Layout::top_down(egui::Align::Min),
                |ui| pong.draw(ui, &p, &th, &[]),
            );
        });
        output.textures_delta.clear();
        assert!(!output.shapes.is_empty());
    }
}
