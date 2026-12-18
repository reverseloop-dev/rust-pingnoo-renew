//! Guscio della finestra: barra dei comandi, schede, tabella, corsie, gauge, timeline.

use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::sync::mpsc::{channel, Receiver, TryRecvError};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use eframe::egui;

use crate::charts::detail::{self, DetailCache, LineMode};
use crate::charts::gauge::{self, GaugeAnim, GaugeSpec};
use crate::charts::lanes::Lanes;
use crate::charts::minimap::{self, Minimap};
use crate::charts::pong::Pong;
use crate::charts::{bars, Metric, Thresholds};
use crate::export_png::{self, ChartKind};
use crate::i18n::Lang;
use crate::icons::{self, Icon};
use crate::mask::Masker;
use crate::model::HopData;
use crate::probes::ProbeKind;
use crate::report;
use crate::session::{self, SavedSession, Session};
use crate::settings::{self, Settings};
use crate::theme::{self, Palette, Theme};
use crate::web;

/// Durata della dissolvenza fra temi.
const THEME_FADE: Duration = Duration::from_millis(200);
/// Durata della dissolvenza di comparsa di un hop.
const HOP_FADE: Duration = Duration::from_millis(300);
/// Durata della dissolvenza al cambio scheda.
const TAB_FADE: Duration = Duration::from_millis(150);
/// Passo dei pulsanti della timeline, in secondi.
const VIEW_STEP_S: f64 = 300.0;
/// Firma mostrata nell'angolo della barra dei comandi.
pub const CREDIT: &str = "written by reverseloop-dev";
/// Repository GitHub del progetto, aperto dal click sulla firma.
pub const REPO_URL: &str = "https://github.com/reverseloop-dev/rust-pingnoo-renew";
/// README italiano del repository.
pub const REPO_URL_IT: &str =
    "https://github.com/reverseloop-dev/rust-pingnoo-renew/blob/main/README.md";
/// README inglese del repository.
pub const REPO_URL_EN: &str =
    "https://github.com/reverseloop-dev/rust-pingnoo-renew/blob/main/README.en.md";

/// README del repository nella lingua dell'interfaccia.
pub fn repo_readme_url(lang: Lang) -> &'static str {
    if lang.is_it() {
        REPO_URL_IT
    } else {
        REPO_URL_EN
    }
}

/// Etichetta della versione, derivata dal `Cargo.toml`.
pub fn app_version_label() -> String {
    format!("Ver. {}", env!("CARGO_PKG_VERSION"))
}

/// Raggio giallo sulla firma: una passata ogni ciclo, visibile solo durante la passata.
const SIGNATURE_CYCLE_S: f32 = 4.0;
const SIGNATURE_SWEEP_S: f32 = 0.7;
const SIGNATURE_BAND_W: f32 = 22.0;
const SIGNATURE_SHINE_DARK: egui::Color32 = egui::Color32::from_rgb(0xF5, 0xB8, 0x4B);
const SIGNATURE_SHINE_LIGHT: egui::Color32 = egui::Color32::from_rgb(0xC9, 0x8A, 0x00);
const HTTP_COLOR: egui::Color32 = egui::Color32::from_rgb(0xA7, 0x8B, 0xFA);
const DNS_COLOR: egui::Color32 = egui::Color32::from_rgb(0xFB, 0x92, 0x3C);
const PRINT_HTTP_COLOR: egui::Color32 = egui::Color32::from_rgb(0x6D, 0x28, 0xD9);
const PRINT_DNS_COLOR: egui::Color32 = egui::Color32::from_rgb(0xC2, 0x41, 0x0C);

/// Frazione orizzontale 0..1 del raggio durante la passata.
fn shine_position(elapsed_in_cycle: f32) -> f32 {
    if !elapsed_in_cycle.is_finite() || elapsed_in_cycle <= 0.0 {
        0.0
    } else {
        (elapsed_in_cycle / SIGNATURE_SWEEP_S).clamp(0.0, 1.0)
    }
}

/// `true` solo durante la passata; nel resto del ciclo il raggio è invisibile.
fn shine_visible(elapsed_in_cycle: f32) -> bool {
    elapsed_in_cycle.is_finite() && (0.0..SIGNATURE_SWEEP_S).contains(&elapsed_in_cycle)
}

/// Intervallo x della banda visibile, già ritagliato al rettangolo del testo.
fn shine_band_span(text_rect: egui::Rect, t: f32) -> Option<(f32, f32)> {
    let travel = text_rect.width() + SIGNATURE_BAND_W;
    let center = text_rect.left() - SIGNATURE_BAND_W / 2.0 + t.clamp(0.0, 1.0) * travel;
    let left = (center - SIGNATURE_BAND_W / 2.0).max(text_rect.left());
    let right = (center + SIGNATURE_BAND_W / 2.0).min(text_rect.right());
    (right > left).then_some((left, right))
}

/// Rettangolo della banda verticale, dentro il rettangolo del testo.
fn shine_band_rect(text_rect: egui::Rect, t: f32) -> Option<egui::Rect> {
    let (left, right) = shine_band_span(text_rect, t)?;
    Some(egui::Rect::from_min_max(
        egui::pos2(left, text_rect.top()),
        egui::pos2(right, text_rect.bottom()),
    ))
}

/// Disegna il galley della firma nel colore dato, allocando il solo ingombro del testo.
fn paint_credit_text(
    ui: &mut egui::Ui,
    galley: &std::sync::Arc<egui::Galley>,
    color: egui::Color32,
) -> (egui::Rect, egui::Response) {
    let (rect, response) = ui.allocate_exact_size(galley.size(), egui::Sense::click());
    ui.painter()
        .galley_with_override_text_color(rect.min, galley.clone(), color);
    (rect, response)
}

/// Raggio del contorno arrotondato del campo Host.
const HOST_GLOW_RADIUS: f32 = 6.0;
/// Punti campionati uniformemente lungo il perimetro del campo Host.
const HOST_GLOW_SAMPLES: usize = 120;
/// Frazione del perimetro coperta dal tratto illuminato (almeno `HOST_GLOW_MIN_TRAIL`).
const HOST_GLOW_TRAIL_FRACTION: f32 = 0.36;
const HOST_GLOW_MIN_TRAIL: f32 = 80.0;
/// Raggio del punto luminoso in testa al tratto.
const HOST_GLOW_HEAD_RADIUS: f32 = 4.0;
/// Aloni e nucleo del bagliore sul campo Host, per tema.
const HOST_GLOW_DARK_GLOW: egui::Color32 = egui::Color32::from_rgb(255, 184, 0);
const HOST_GLOW_LIGHT_GLOW: egui::Color32 = egui::Color32::from_rgb(230, 120, 0);
const HOST_GLOW_DARK_CORE: egui::Color32 = egui::Color32::from_rgb(255, 235, 110);
const HOST_GLOW_LIGHT_CORE: egui::Color32 = egui::Color32::from_rgb(255, 180, 0);

#[derive(Clone, Copy)]
struct HostGlowColors {
    glow: egui::Color32,
    mid: egui::Color32,
    core: egui::Color32,
}

fn host_glow_colors(theme: Theme, shine: egui::Color32) -> HostGlowColors {
    match theme {
        Theme::Dark => HostGlowColors {
            glow: HOST_GLOW_DARK_GLOW,
            mid: shine,
            core: HOST_GLOW_DARK_CORE,
        },
        Theme::Yellow => HostGlowColors {
            glow: HOST_GLOW_LIGHT_GLOW,
            mid: shine,
            core: HOST_GLOW_LIGHT_CORE,
        },
    }
}

/// Fase 0..1 della passata sul campo Host: stesso ciclo della firma.
fn host_glow_phase(elapsed: Duration) -> f32 {
    shine_position(elapsed.as_secs_f32() % SIGNATURE_CYCLE_S)
}

/// Vertici del contorno di un rettangolo arrotondato, in senso orario.
fn rounded_rect_outline(rect: egui::Rect, radius: f32) -> Vec<egui::Pos2> {
    const CORNER_STEPS: usize = 8;
    let r = radius.clamp(0.0, rect.width().min(rect.height()) * 0.5);
    let corners = [
        (
            rect.right() - r,
            rect.top() + r,
            -std::f32::consts::FRAC_PI_2,
        ),
        (rect.right() - r, rect.bottom() - r, 0.0),
        (
            rect.left() + r,
            rect.bottom() - r,
            std::f32::consts::FRAC_PI_2,
        ),
        (rect.left() + r, rect.top() + r, std::f32::consts::PI),
    ];
    let mut points = Vec::with_capacity(4 * (CORNER_STEPS + 1));
    for (cx, cy, start) in corners {
        for step in 0..=CORNER_STEPS {
            let a = start + std::f32::consts::FRAC_PI_2 * step as f32 / CORNER_STEPS as f32;
            points.push(egui::pos2(cx + r * a.cos(), cy + r * a.sin()));
        }
    }
    points
}

/// Lunghezze cumulate del contorno chiuso: l'ultimo valore è il perimetro.
fn cumulative_lengths(points: &[egui::Pos2]) -> Vec<f32> {
    let mut out = Vec::with_capacity(points.len() + 1);
    out.push(0.0);
    for (i, point) in points.iter().enumerate() {
        let next = points[(i + 1) % points.len()];
        out.push(out[i] + point.distance(next));
    }
    out
}

/// Ricampiona un contorno chiuso a passo d'arco uniforme.
fn resample_closed(points: &[egui::Pos2], count: usize) -> Vec<egui::Pos2> {
    if points.is_empty() || count == 0 {
        return Vec::new();
    }
    let cum = cumulative_lengths(points);
    let total = *cum.last().unwrap_or(&0.0);
    if total <= f32::EPSILON {
        return vec![points[0]; count];
    }
    let mut out = Vec::with_capacity(count);
    let mut seg = 0usize;
    for k in 0..count {
        let target = total * k as f32 / count as f32;
        while seg + 1 < points.len() && cum[seg + 1] <= target {
            seg += 1;
        }
        let len = cum[seg + 1] - cum[seg];
        let f = if len > f32::EPSILON {
            (target - cum[seg]) / len
        } else {
            0.0
        };
        let a = points[seg];
        let b = points[(seg + 1) % points.len()];
        out.push(egui::pos2(a.x + (b.x - a.x) * f, a.y + (b.y - a.y) * f));
    }
    out
}

/// Lunghezza del tratto illuminato: ~36% del perimetro, almeno 80 px.
fn host_glow_trail_length(total: f32) -> f32 {
    if total <= 0.0 {
        return 0.0;
    }
    (total * HOST_GLOW_TRAIL_FRACTION)
        .max(HOST_GLOW_MIN_TRAIL)
        .min(total * 0.6)
}

/// Distanza all'indietro dalla testa lungo il giro (0 sulla testa, cresce dietro).
fn behind_distance(head: f32, sample: f32, total: f32) -> f32 {
    if total <= 0.0 {
        return 0.0;
    }
    let d = (head - sample) % total;
    if d < 0.0 {
        d + total
    } else {
        d
    }
}

/// Punto sul giro a distanza `dist` dal campione 0, interpolato fra i campioni.
fn point_on_samples(samples: &[egui::Pos2], dist: f32, total: f32) -> Option<egui::Pos2> {
    if samples.is_empty() || total <= 0.0 {
        return None;
    }
    let t = (dist.rem_euclid(total) / total) * samples.len() as f32;
    let i = (t.floor() as usize) % samples.len();
    let f = t - t.floor();
    let a = samples[i];
    let b = samples[(i + 1) % samples.len()];
    Some(egui::pos2(a.x + (b.x - a.x) * f, a.y + (b.y - a.y) * f))
}

/// Banda gialla periodica lungo il bordo del campo Host, sincronizzata con la firma.
fn paint_host_glow(painter: &egui::Painter, rect: egui::Rect, phase: f32, colors: HostGlowColors) {
    let outline = rounded_rect_outline(rect.expand(2.0), HOST_GLOW_RADIUS);
    let samples = resample_closed(&outline, HOST_GLOW_SAMPLES);
    if samples.len() < 2 {
        return;
    }
    let cum = cumulative_lengths(&outline);
    let total = *cum.last().unwrap_or(&0.0);
    if total <= f32::EPSILON {
        return;
    }
    let t = if phase.is_finite() {
        phase.clamp(0.0, 1.0)
    } else {
        0.0
    };
    let trail = host_glow_trail_length(total);
    let head_dist = t * total;
    let step = total / samples.len() as f32;
    let with_alpha = |c: egui::Color32, a: f32| {
        egui::Color32::from_rgba_unmultiplied(
            c.r(),
            c.g(),
            c.b(),
            (a.clamp(0.0, 1.0) * 255.0).round() as u8,
        )
    };
    for i in 0..samples.len() {
        let a = samples[i];
        let b = samples[(i + 1) % samples.len()];
        let mid = (i as f32 + 0.5) * step;
        let behind = behind_distance(head_dist, mid, total);
        if behind >= trail {
            continue;
        }
        let f = 1.0 - behind / trail;
        let glow = f * f;
        painter.line_segment(
            [a, b],
            egui::Stroke::new(15.0, with_alpha(colors.glow, glow * 0.45)),
        );
        painter.line_segment(
            [a, b],
            egui::Stroke::new(8.5, with_alpha(colors.mid, f * 0.9)),
        );
        painter.line_segment([a, b], egui::Stroke::new(3.6, with_alpha(colors.core, f)));
    }
    if let Some(head_pos) = point_on_samples(&samples, head_dist, total) {
        painter.circle_filled(
            head_pos,
            HOST_GLOW_HEAD_RADIUS * 1.7,
            with_alpha(colors.glow, 0.45),
        );
        painter.circle_filled(
            head_pos,
            HOST_GLOW_HEAD_RADIUS * 1.25,
            with_alpha(colors.mid, 0.95),
        );
        painter.circle_filled(
            head_pos,
            HOST_GLOW_HEAD_RADIUS * 0.75,
            with_alpha(colors.core, 1.0),
        );
    }
}

/// Una delle sezioni collassabili della finestra.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Section {
    Hops,
    Rtt,
    Jitter,
    Bars,
    Gauges,
}

/// Stato aperto/chiuso delle sezioni: vive con l'`App`, non si azzera a ogni frame.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Sections {
    pub hops: bool,
    pub rtt: bool,
    pub jitter: bool,
    pub bars: bool,
    pub gauges: bool,
}

impl Default for Sections {
    fn default() -> Self {
        Self {
            hops: true,
            rtt: true,
            jitter: true,
            bars: true,
            gauges: true,
        }
    }
}

impl Sections {
    fn set_open(&mut self, section: Section, open: bool) {
        match section {
            Section::Hops => self.hops = open,
            Section::Rtt => self.rtt = open,
            Section::Jitter => self.jitter = open,
            Section::Bars => self.bars = open,
            Section::Gauges => self.gauges = open,
        }
    }
}

/// Lavoro su file che gira fuori dal thread della UI.
enum FileJob {
    Csv(std::io::Result<()>),
    Saved(std::io::Result<()>),
    Loaded(std::io::Result<SavedSession>),
    Settings(std::io::Result<()>),
}

/// Startup parameters, used by the example binary that renders the README screenshots.
pub struct Options {
    pub host: Option<String>,
    pub autostart: bool,
    pub selected: usize,
    pub size: (f32, f32),
    /// Closes the window this long after the first frame; `None` never closes by itself.
    pub exit_after: Option<Duration>,
    /// Overrides the theme from the saved settings.
    pub theme: Option<Theme>,
    /// Impostazioni esplicite: `Some` evita la lettura da disco.
    pub settings: Option<Settings>,
    /// Apre la finestra delle impostazioni al primo frame.
    pub open_settings: bool,
    /// Apre il pannello di export al primo frame.
    pub open_export: bool,
    /// Apre la finestra «Esporta grafici» al primo frame.
    pub open_png_export: bool,
    /// Attiva il masking con le regex e i flag predefiniti.
    pub mask: bool,
    /// Modalità della linea di dettaglio; `None` lascia `Wavy`.
    pub line_mode: Option<LineMode>,
    /// Numero di sessioni da aprire; 1 è il comportamento normale.
    pub sessions: usize,
    /// Fine finestra indietro di N secondi rispetto all'ultimo campione.
    pub timeline_back: Option<f64>,
    /// Per N secondi la UI resta fluida: serve a fotografare la scoperta in corso.
    pub discovery_after: Option<Duration>,
    /// File JSON da cui leggere le impostazioni invece del disco.
    pub settings_file: Option<PathBuf>,
    /// Scala globale della UI, applicata al primo frame.
    pub ui_scale: f32,
    /// Pixel fisici per punto: cattura nitida.
    pub ppi: f32,
    /// Sezioni chiuse all'avvio; vuoto le lascia tutte aperte.
    pub collapse: Vec<Section>,
    /// Percorso CSV precompilato nel pannello Esporta; `None` usa il default.
    pub export_path: Option<String>,
    /// Percorso sessione JSON precompilato; `None` usa il default.
    pub session_path: Option<String>,
    /// Cartella iniziale del pannello Esporta grafici; `None` usa il default.
    pub png_dir: Option<String>,
}

impl Default for Options {
    fn default() -> Self {
        Self {
            host: None,
            autostart: false,
            selected: 0,
            size: (1280.0, 800.0),
            exit_after: None,
            theme: None,
            settings: None,
            open_settings: false,
            open_export: false,
            open_png_export: false,
            mask: false,
            line_mode: None,
            sessions: 1,
            timeline_back: None,
            discovery_after: None,
            settings_file: None,
            ui_scale: 1.25,
            ppi: 1.0,
            collapse: Vec::new(),
            export_path: None,
            session_path: None,
            png_dir: None,
        }
    }
}

/// Opens the window with the default options.
pub fn run() -> eframe::Result<()> {
    run_with(Options::default())
}

pub fn run_with(options: Options) -> eframe::Result<()> {
    let native_options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default().with_inner_size(options.size),
        ..Default::default()
    };
    eframe::run_native(
        "pingnoo-renew",
        native_options,
        Box::new(|_cc| Ok(Box::new(App::new(options)))),
    )
}

pub struct App {
    pub sessions: Vec<Session>,
    pub active: usize,
    pub next_id: u64,
    pub settings: Settings,
    pub settings_gen: u64,
    pub masker: Masker,
    pub show_settings: bool,
    /// Sezioni grafici aperte: restano come sono al cambio scheda.
    pub sections: Sections,
    pub lanes: Lanes,
    pub jitter_lanes: Lanes,
    pub pong: Pong,
    /// Pannello Logstalgia: tutti gli hop (true) o solo il selezionato.
    pub all_hops: bool,
    /// Dashboard web LAN, se avviata.
    pub web: Option<web::WebServer>,
    pub minimap: Minimap,
    pub gauges: [GaugeAnim; 3],
    pub extra_gauges: [GaugeAnim; 2],
    pub mtu_gauge: GaugeAnim,
    pub line_mode: LineMode,
    pub theme_anim: Option<(Palette, Palette, Instant)>,
    pub export_path: String,
    pub save_path: String,
    pub opened: Option<Instant>,
    /// Il campo Host pulito all'avvio suggerisce dove scrivere finché non lo si modifica.
    pub host_glow_active: bool,
    pub autostart: bool,
    pub exit_after: Option<Duration>,
    /// Fine finestra bloccata indietro di N secondi: usato dagli screenshot.
    pub timeline_back: Option<f64>,
    /// Finché non scade, la UI chiede frame ravvicinati per la scoperta.
    pub discovery_after: Option<Duration>,
    /// Scala globale applicata al primo frame.
    pub ui_scale: f32,
    /// Sessione dell'offset corrente dello scroll delle corsie.
    scroll_session: Option<usize>,
    /// Offset richiesto dalla barra a sinistra, applicato al frame successivo.
    pending_scroll: Option<f32>,
    /// Scheda dell'ultimo cambio: la dissolvenza dei grafici riparte quando cambia.
    tab_fade: Option<(u64, Instant)>,
    /// Prima comparsa di ogni hop (`ttl`), per scheda: la riga in tabella dissolve.
    hop_seen: HashMap<(u64, u16), Instant>,
    /// Schede con una scelta manuale dell'hop: l'auto-selezione non le tocca.
    manual_sessions: HashSet<u64>,
    /// Ultima scala applicata al contesto.
    applied_scale: f32,
    /// Punti della linea di dettaglio, riusati fra i frame.
    detail_cache: DetailCache,
    /// (sessione, hop) della cache del dettaglio: cambiano, la cache si azzera.
    detail_key: Option<(u64, usize)>,
    /// (sessione, host): se cambia, lo zoom automatico torna al default.
    detail_host: Option<(u64, String)>,
    /// (sessione, hop) corrente del pannello Logstalgia: cambia, il pannello si azzera.
    pong_key: Option<(u64, usize)>,
    /// Ultimo aggiornamento dello snapshot web (limita a ~500 ms).
    web_tick: Option<Instant>,
    /// Inerzia della fine finestra della timeline.
    window_follow: WindowFollow,
    /// Sessione a cui appartiene `window_follow`.
    window_follow_session: Option<u64>,
    /// Pixel fisici per punto, applicati al primo frame.
    ppi: f32,

    /// Copia modificabile delle impostazioni mostrata dalla finestra.
    settings_draft: Settings,
    /// Regex del campo multilinea, una per riga.
    regex_text: String,
    show_export: bool,
    file_rx: Option<Receiver<FileJob>>,
    /// Id della sessione che ha lanciato il job in corso: lì va l'esito.
    job_session: Option<u64>,
    /// Ultimo esito di export/copia mostrato nel pannello Esporta.
    export_status: String,
    palette: Palette,
    /// Il tema salvato è già stato applicato al contesto.
    theme_ready: bool,
    last_frame: Option<Instant>,
    /// Almeno un gauge sta ancora inseguendo il suo valore.
    gauges_moving: bool,
    /// Finestra «Esporta grafici» aperta.
    show_png_export: bool,
    /// Cartella di destinazione dei PNG.
    png_dir: String,
    /// Grafici selezionati, indicizzati come `ChartKind::ALL`.
    png_charts: [bool; 6],
    /// Range temporale scelto (secondi dall'avvio).
    png_range: (f64, f64),
    /// Export PNG in corso: macchina a stati.
    png_export: Option<PngExport>,
}

/// Stato della modalità export PNG: un grafico alla volta via screenshot.
struct PngExport {
    charts: Vec<ChartKind>,
    range: (f64, f64),
    /// Percorso completo del file PNG da scrivere.
    path: PathBuf,
    idx: usize,
    shot: Option<std::sync::Arc<std::sync::Mutex<Option<std::sync::Arc<egui::ColorImage>>>>>,
    asked: bool,
    frames: Vec<egui::ColorImage>,
    crop_h: f32,
}

/// Nome dell'unico file PNG prodotto dall'export.
const PNG_EXPORT_FILE: &str = "pingnoo-grafici-reverseloop_dev.png";

impl App {
    pub fn new(options: Options) -> Self {
        let mut settings = match (&options.settings_file, &options.settings) {
            (Some(path), _) => settings::load_from(path),
            (None, Some(settings)) => settings.clone(),
            (None, None) => settings::load(),
        };
        if options.mask {
            settings.mask_enabled = true;
        }
        if let Some(theme) = options.theme {
            settings.theme = theme;
        }
        // 1.25 è il default di `Options`: in quel caso vale la scala salvata.
        let ui_scale = if (options.ui_scale - 1.25).abs() < f32::EPSILON {
            settings.ui_scale
        } else {
            options.ui_scale
        }
        .clamp(1.0, 2.0);
        let palette = palette_for(settings.theme);
        let mut app = Self {
            sessions: Vec::new(),
            active: 0,
            next_id: 1,
            settings_gen: 0,
            masker: Masker::new(&settings.mask_regexes, settings.hide_public_ip),
            settings_draft: settings.clone(),
            regex_text: settings.mask_regexes.join("\n"),
            settings: settings.clone(),
            show_settings: options.open_settings,
            show_export: options.open_export,
            sections: Sections::default(),
            lanes: Lanes::new(Metric::Rtt),
            jitter_lanes: Lanes::new(Metric::Jitter),
            pong: Pong::new(),
            all_hops: true,
            web: None,
            minimap: Minimap::new(),
            gauges: std::array::from_fn(|_| GaugeAnim::new()),
            extra_gauges: std::array::from_fn(|_| GaugeAnim::new()),
            mtu_gauge: GaugeAnim::new(),
            line_mode: options.line_mode.unwrap_or(LineMode::Wavy),
            theme_anim: None,
            export_path: default_path("pingnoo-export.csv"),
            save_path: default_path("pingnoo-session.json"),
            opened: None,
            host_glow_active: false,
            autostart: options.autostart,
            exit_after: options.exit_after,
            timeline_back: options.timeline_back,
            discovery_after: options.discovery_after,
            ui_scale,
            scroll_session: None,
            pending_scroll: None,
            tab_fade: None,
            hop_seen: HashMap::new(),
            manual_sessions: HashSet::new(),
            applied_scale: 0.0,
            detail_cache: DetailCache::new(),
            detail_key: None,
            detail_host: None,
            pong_key: None,
            web_tick: None,
            window_follow: WindowFollow::new(),
            window_follow_session: None,
            ppi: options.ppi,
            file_rx: None,
            job_session: None,
            export_status: String::new(),
            palette,
            theme_ready: false,
            last_frame: None,
            gauges_moving: false,
            show_png_export: options.open_png_export,
            png_dir: default_path("pingnoo-grafici"),
            png_charts: [true; 6],
            png_range: (0.0, 0.0),
            png_export: None,
        };

        let mut first = Session::new(app.next_id);
        app.next_id += 1;
        first.set_lang(app.settings.lang);
        if let Some(host) = options.host {
            first.host = host;
        }
        first.selected = options.selected;
        first.interval = app.settings.interval.clone();
        first.http_url = app.settings.http_probe_url.clone();
        first.dns_probe = app.settings.dns_probe;
        first.set_alert_threshold(app.settings.alert_loss_pct);
        let host = first.host.clone();
        app.host_glow_active = host.is_empty();
        app.sessions.push(first);
        // `--sessions n`: le schede in più puntano allo stesso host.
        for _ in 1..options.sessions.max(1) {
            app.add_session();
        }
        if app.sessions.len() > 1 {
            for session in &mut app.sessions {
                session.host = host.clone();
            }
        }
        // L'opzione esplicita vale anche dopo le schede create da `--sessions`.
        for section in options.collapse {
            app.sections.set_open(section, false);
        }
        if let Some(path) = options.export_path {
            app.export_path = path;
        }
        if let Some(path) = options.session_path {
            app.save_path = path;
        }
        if let Some(path) = options.png_dir {
            app.png_dir = path;
        }
        app
    }

    pub fn add_session(&mut self) {
        // Ogni nuova scheda riparte con tutte le sezioni aperte.
        self.sections = Sections::default();
        let mut session = Session::new(self.next_id);
        self.next_id += 1;
        session.set_lang(self.settings.lang);
        session.interval = self.settings.interval.clone();
        session.http_url = self.settings.http_probe_url.clone();
        session.dns_probe = self.settings.dns_probe;
        session.set_alert_threshold(self.settings.alert_loss_pct);
        self.sessions.push(session);
        self.active = self.sessions.len() - 1;
    }

    /// Chiude la scheda: ferma l'engine e toglie la sessione.
    pub fn close_session(&mut self, idx: usize) {
        if idx >= self.sessions.len() {
            return;
        }
        let id = self.sessions[idx].id;
        self.sessions[idx].stop();
        self.sessions.remove(idx);
        self.hop_seen.retain(|(session, _), _| *session != id);
        self.manual_sessions.remove(&id);
        if self.sessions.is_empty() {
            self.add_session();
        }
        if idx < self.active {
            self.active -= 1;
        }
        self.active = self.active.min(self.sessions.len() - 1);
    }

    /// Aggiorna le impostazioni in memoria: nessun I/O qui, il salvataggio va su un thread.
    pub fn apply_settings(&mut self, settings: Settings) {
        let theme_changed = settings.theme != self.settings.theme;
        self.ui_scale = settings.ui_scale.clamp(1.0, 2.0);
        self.settings = settings;
        self.masker = Masker::new(&self.settings.mask_regexes, self.settings.hide_public_ip);
        self.settings_gen += 1;
        self.settings_draft = self.settings.clone();
        self.regex_text = self.settings.mask_regexes.join("\n");
        let lang = self.settings.lang;
        for session in &mut self.sessions {
            session.set_lang(lang);
            session.set_alert_threshold(self.settings.alert_loss_pct);
            session.set_probe_config(
                self.settings.http_probe_url.clone(),
                self.settings.dns_probe,
            );
        }
        if theme_changed {
            self.start_theme_anim();
        }
    }

    fn session(&self) -> &Session {
        &self.sessions[self.active]
    }

    fn session_mut(&mut self) -> &mut Session {
        &mut self.sessions[self.active]
    }

    /// La scheda attiva ha una scelta manuale dell'hop.
    fn selection_manual(&self) -> bool {
        self.manual_sessions
            .contains(&self.sessions[self.active].id)
    }

    fn mark_manual_selection(&mut self) {
        self.manual_sessions.insert(self.sessions[self.active].id);
    }

    /// La cache del dettaglio vale per (sessione, hop): altrimenti mostra l'hop sbagliato.
    fn sync_detail_cache(&mut self) {
        let (id, selected, host) = {
            let session = &self.sessions[self.active];
            (session.id, session.selected, session.host.clone())
        };
        let host_key = (id, host.clone());
        let host_changed = self.detail_host.as_ref() != Some(&host_key);
        if host_changed {
            self.detail_host = Some(host_key);
        }
        let key = (id, selected);
        if host_changed || self.detail_key != Some(key) {
            self.detail_key = Some(key);
            self.detail_cache = DetailCache::new();
            self.detail_cache.set_zoom(default_detail_zoom(&host));
        }
    }

    /// Il pannello Logstalgia si azzera al cambio sessione (o hop, in modo singolo).
    fn sync_pong(&mut self) {
        let session = &self.sessions[self.active];
        let key = if self.all_hops {
            (session.id, usize::MAX)
        } else {
            (session.id, session.selected)
        };
        if self.pong_key != Some(key) {
            self.pong_key = Some(key);
            self.pong = Pong::new();
        }
    }

    /// Avvio automatico: tutte le schede partono, non solo l'attiva.
    fn autostart_all(&mut self) {
        if !self.autostart {
            return;
        }
        self.autostart = false;
        for session in &mut self.sessions {
            session.start();
        }
    }

    /// Masker per l'export: spento l'interruttore, non maschera nulla.
    fn export_masker(&self) -> Masker {
        if self.settings.mask_enabled {
            Masker::new(&self.settings.mask_regexes, self.settings.hide_public_ip)
        } else {
            Masker::new(&[], false)
        }
    }

    /// Dopo la scoperta, evita di mostrare un hop muto: passa all'ultimo con dati.
    fn auto_select_if_muted(&mut self) {
        if self.selection_manual() {
            return;
        }
        let session = &mut self.sessions[self.active];
        if session.discovery.is_some() {
            return;
        }
        let muted = match session.hops.get(session.selected) {
            Some(hop) => hop.samples.is_empty(),
            None => true,
        };
        if !muted {
            return;
        }
        if let Some(idx) = session.hops.iter().rposition(|h| !h.samples.is_empty()) {
            session.selected = idx;
        }
    }

    fn start_theme_anim(&mut self) {
        let target = palette_for(self.settings.theme);
        if target != self.palette {
            self.theme_anim = Some((self.palette, target, Instant::now()));
        }
    }

    fn tick_theme(&mut self, ctx: &egui::Context) {
        if !self.theme_ready {
            theme::apply(ctx, &self.palette);
            self.theme_ready = true;
        }
        let Some((from, to, started)) = self.theme_anim else {
            return;
        };
        let t = started.elapsed().as_secs_f32() / THEME_FADE.as_secs_f32();
        if t >= 1.0 {
            self.palette = to;
            theme::apply(ctx, &to);
            self.theme_anim = None;
        } else {
            let mixed = from.mix(&to, t);
            self.palette = mixed;
            theme::apply(ctx, &mixed);
        }
    }

    fn set_language(&mut self, lang: Lang) {
        if self.settings.lang == lang {
            return;
        }
        self.settings.lang = lang;
        self.settings_draft.lang = lang;
        for session in &mut self.sessions {
            session.set_lang(lang);
        }
        self.export_status = session::translate_status(&self.export_status, lang);
        if let Err(e) = settings::save(&self.settings) {
            let msg = if lang.is_it() {
                format!("impostazioni non salvate: {e}")
            } else {
                format!("settings not saved: {e}")
            };
            self.set_status(None, &msg);
        }
    }

    fn open_settings(&mut self) {
        self.settings_draft = self.settings.clone();
        self.regex_text = self.settings.mask_regexes.join("\n");
        self.show_settings = true;
    }

    fn spawn_job(&mut self, job: impl FnOnce() -> FileJob + Send + 'static) {
        let (tx, rx) = channel();
        std::thread::spawn(move || {
            let _ = tx.send(job());
        });
        // shortcut: un solo job per volta; applicare le impostazioni durante un export
        // sostituisce lo slot e perde quell'esito, passare a una coda se serve.
        self.file_rx = Some(rx);
        self.job_session = Some(self.sessions[self.active].id);
    }
    /// I pulsanti del pannello Esporta sono attivi solo senza un job in corso.
    fn export_busy(&self) -> bool {
        self.file_rx.is_some()
    }

    /// Esito di export/copia: stato della scheda e stato visibile nel pannello.
    fn report_export_status(&mut self, id: Option<u64>, text: &str) {
        self.export_status = text.to_string();
        self.set_status(id, text);
    }

    fn poll_file_jobs(&mut self) -> bool {
        let Some(rx) = &self.file_rx else {
            return false;
        };
        let job = match rx.try_recv() {
            Ok(job) => job,
            Err(TryRecvError::Empty) => return false,
            Err(TryRecvError::Disconnected) => {
                self.file_rx = None;
                self.job_session = None;
                let lang = self.settings.lang;
                let msg = if lang.is_it() {
                    "operazione interrotta".to_string()
                } else {
                    "operation interrupted".to_string()
                };
                self.report_export_status(None, &msg);
                return true;
            }
        };
        self.file_rx = None;
        let target = self.job_session.take();
        let lang = self.settings.lang;
        match job {
            FileJob::Csv(Ok(())) => {
                let msg = if lang.is_it() {
                    "CSV esportato"
                } else {
                    "CSV exported"
                };
                self.report_export_status(target, msg);
            }
            FileJob::Csv(Err(e)) => {
                let msg = if lang.is_it() {
                    format!("export CSV fallito: {e}")
                } else {
                    format!("CSV export failed: {e}")
                };
                self.report_export_status(target, &msg);
            }
            FileJob::Saved(Ok(())) => {
                let msg = if lang.is_it() {
                    "sessione salvata"
                } else {
                    "session saved"
                };
                self.report_export_status(target, msg);
            }
            FileJob::Saved(Err(e)) => {
                let msg = if lang.is_it() {
                    format!("salvataggio fallito: {e}")
                } else {
                    format!("save failed: {e}")
                };
                self.report_export_status(target, &msg);
            }
            FileJob::Settings(Ok(())) => {}
            FileJob::Settings(Err(e)) => {
                let msg = if lang.is_it() {
                    format!("impostazioni non salvate: {e}")
                } else {
                    format!("settings not saved: {e}")
                };
                self.set_status(target, &msg);
            }
            FileJob::Loaded(Ok(saved)) => {
                let id = self.next_id;
                self.next_id += 1;
                let mut session = Session::from_saved(id, saved);
                session.set_lang(lang);
                session.set_alert_threshold(self.settings.alert_loss_pct);
                self.sessions.push(session);
                self.active = self.sessions.len() - 1;
                self.export_status = if lang.is_it() {
                    "sessione caricata".to_string()
                } else {
                    "session loaded".to_string()
                };
            }
            FileJob::Loaded(Err(e)) => {
                let msg = if lang.is_it() {
                    format!("caricamento fallito: {e}")
                } else {
                    format!("load failed: {e}")
                };
                self.report_export_status(target, &msg);
            }
        }
        true
    }

    /// Scrive lo stato sulla scheda che ha lanciato il job (o su quella attiva).
    fn set_status(&mut self, id: Option<u64>, text: &str) {
        let idx = id
            .and_then(|id| self.sessions.iter().position(|s| s.id == id))
            .unwrap_or(self.active);
        if let Some(session) = self.sessions.get_mut(idx) {
            session.status = text.to_string();
        }
    }

    /// Etichette delle corsie, con il masking applicato quando è attivo.
    fn hop_labels(&self) -> Vec<String> {
        let session = self.session();
        session
            .hops
            .iter()
            .map(|hop| {
                let name = if self.settings.mask_enabled {
                    match hop.addr {
                        Some(_) => self.masker.mask_addr(hop.addr),
                        None => hop
                            .hostname
                            .as_deref()
                            .map_or_else(|| "-".to_string(), |n| self.masker.mask(n)),
                    }
                } else {
                    match hop.addr {
                        Some(addr) => addr.to_string(),
                        None => hop.hostname.clone().unwrap_or_else(|| "-".to_string()),
                    }
                };
                format!("{} · {name}", hop.ttl)
            })
            .collect()
    }

    /// Etichetta di un hop per il pannello Logstalgia, con masking come la tabella.
    fn hop_net_label(&self, hop: &HopData) -> String {
        if self.settings.mask_enabled {
            match hop.addr {
                Some(_) => self.masker.mask_addr(hop.addr),
                None => hop
                    .hostname
                    .as_deref()
                    .map_or_else(|| "-".to_string(), |name| self.masker.mask(name)),
            }
        } else {
            match hop.addr {
                Some(addr) => addr.to_string(),
                None => hop.hostname.clone().unwrap_or_else(|| "-".to_string()),
            }
        }
    }

    /// Tema, etichetta e firma con il raggio: gruppo di destra della barra comandi.
    #[allow(clippy::too_many_arguments)]
    fn theme_credit(
        &mut self,
        ui: &mut egui::Ui,
        palette: Palette,
        credit_dark: bool,
        shine_now: bool,
        cycle: f32,
        shine_color: egui::Color32,
    ) {
        let lang = self.settings.lang;
        let icon = if self.settings.theme == Theme::Dark {
            Icon::Sun
        } else {
            Icon::Moon
        };
        if icons::button(ui, icon, lang.tr("Cambia tema")).clicked() {
            self.settings.theme = match self.settings.theme {
                Theme::Dark => Theme::Yellow,
                Theme::Yellow => Theme::Dark,
            };
            self.start_theme_anim();
        }
        ui.label(lang.tr(self.settings.theme.label()));
        if icons::lang_button(
            ui,
            "ENG",
            lang == Lang::En,
            palette.accent,
            palette.border,
            "English",
        )
        .clicked()
        {
            self.set_language(Lang::En);
            ui.ctx().request_repaint();
        }
        if icons::lang_button(
            ui,
            "ITA",
            lang == Lang::It,
            palette.accent,
            palette.border,
            "Italiano",
        )
        .clicked()
        {
            self.set_language(Lang::It);
            ui.ctx().request_repaint();
        }
        let credit = egui::RichText::new(CREDIT)
            .italics()
            .color(palette.muted)
            .size(12.0);
        let galley = egui::WidgetText::from(credit).into_galley(
            ui,
            Some(egui::TextWrapMode::Extend),
            f32::INFINITY,
            egui::TextStyle::Body,
        );
        // Nel tema chiaro un fondo nero sembra un bordo: solo testo.
        let (text_rect, credit_response) = if credit_dark {
            egui::Frame::new()
                .fill(egui::Color32::BLACK)
                .inner_margin(egui::Margin::symmetric(8, 4))
                .corner_radius(4)
                .show(ui, |ui| paint_credit_text(ui, &galley, palette.muted))
                .inner
        } else {
            paint_credit_text(ui, &galley, palette.muted)
        };
        let credit_response = credit_response
            .on_hover_cursor(egui::CursorIcon::PointingHand)
            .on_hover_text(lang.tr("Apri il repository GitHub"));
        if credit_response.clicked() && !open_url(repo_readme_url(lang)) {
            self.set_status(None, lang.tr("impossibile aprire il repository GitHub"));
            ui.ctx().request_repaint();
        }
        if shine_now {
            if let Some(band) = shine_band_rect(text_rect, shine_position(cycle)) {
                // Stesso galley, stessa posizione: solo i pixel delle lettere
                // dentro la banda diventano gialli, nessun riquadro di fondo.
                ui.painter()
                    .with_clip_rect(band)
                    .galley_with_override_text_color(text_rect.min, galley, shine_color);
            }
        }
        ui.label(
            egui::RichText::new(app_version_label())
                .color(palette.muted)
                .size(12.0),
        );
    }

    /// Avvia o ferma la dashboard web LAN.
    fn toggle_web(&mut self) {
        let lang = self.settings.lang;
        if let Some(server) = self.web.take() {
            server.stop();
            self.web_tick = None;
            let msg = if lang.is_it() {
                "dashboard web fermata"
            } else {
                "web dashboard stopped"
            };
            self.set_status(None, msg);
            return;
        }
        match web::WebServer::start(8080) {
            Ok(server) => {
                let label = web_status_text(true, web::WebServer::lan_ip(), Some(server.addr()));
                self.web = Some(server);
                self.web_tick = None;
                self.set_status(None, &label);
            }
            Err(e) => {
                let msg = if lang.is_it() {
                    format!("dashboard web non avviata: {e}")
                } else {
                    format!("web dashboard not started: {e}")
                };
                self.set_status(None, &msg);
            }
        }
    }

    /// Spegne per sempre il bagliore del campo Host alla prima modifica o host pieno.
    fn update_host_glow(&mut self, edited: bool) {
        if edited || !self.session().host.is_empty() {
            self.host_glow_active = false;
        }
    }

    fn command_bar(&mut self, ui: &mut egui::Ui, opened: Instant) {
        let palette = self.palette;
        let lang = self.settings.lang;
        let credit_dark = credit_on_dark(self.settings.theme);
        let shine_color = if self.settings.theme == Theme::Dark {
            SIGNATURE_SHINE_DARK
        } else {
            SIGNATURE_SHINE_LIGHT
        };
        let elapsed = opened.elapsed();
        let cycle = elapsed.as_secs_f32() % SIGNATURE_CYCLE_S;
        let shine_now = shine_visible(cycle);
        if shine_now {
            ui.ctx().request_repaint_after(Duration::from_millis(16));
        } else {
            let wait = (SIGNATURE_CYCLE_S - cycle).max(0.01);
            ui.ctx()
                .request_repaint_after(Duration::from_secs_f32(wait));
        }
        ui.horizontal(|ui| {
            ui.label(egui::RichText::new("pingnoo-renew").strong().size(20.0));
            ui.label("Host");
            let host_response = ui.add(
                egui::TextEdit::singleline(&mut self.session_mut().host)
                    .desired_width(200.0)
                    .hint_text(lang.tr("dominio o IP, es. google.it")),
            );
            self.update_host_glow(host_response.changed());
            if self.host_glow_active && shine_now {
                paint_host_glow(
                    ui.painter(),
                    host_response.rect,
                    host_glow_phase(elapsed),
                    host_glow_colors(self.settings.theme, shine_color),
                );
            }
            ui.label(lang.tr("Intervallo"));
            let interval_response = ui.add(
                egui::TextEdit::singleline(&mut self.session_mut().interval).desired_width(60.0),
            );
            // Invio in Host o Intervallo equivale al pulsante Avvia.
            if ui.ctx().input(|input| input.key_pressed(egui::Key::Enter))
                && (host_response.lost_focus() || interval_response.lost_focus())
            {
                let running = self.session().running;
                let readonly = self.session().readonly;
                if !running && !readonly {
                    self.session_mut().start();
                }
            }

            let running = self.session().running;
            let readonly = self.session().readonly;
            let icon = if running { Icon::Pause } else { Icon::Play };
            let tooltip = if running {
                lang.tr("Pausa")
            } else {
                lang.tr("Avvia")
            };
            let enabled = running || !readonly;
            let clicked = ui
                .add_enabled_ui(enabled, |ui| icons::button(ui, icon, tooltip))
                .inner
                .clicked();
            if clicked {
                if running {
                    self.session_mut().stop();
                } else {
                    self.session_mut().start();
                }
            }

            let response = icons::button(ui, Icon::Mask, lang.tr("Maschera host"));
            if self.settings.mask_enabled {
                ui.painter().rect_stroke(
                    response.rect,
                    2.0,
                    egui::Stroke::new(1.0, palette.accent),
                    egui::StrokeKind::Inside,
                );
            }
            if response.clicked() {
                self.settings.mask_enabled = !self.settings.mask_enabled;
                self.settings_gen += 1;
            }

            if icons::button(ui, Icon::Export, lang.tr("Esporta")).clicked() {
                self.show_export = !self.show_export;
            }
            if icons::button(ui, Icon::Settings, lang.tr("Impostazioni")).clicked() {
                self.open_settings();
            }
            let online = self.web.is_some();
            let web_addr = self.web.as_ref().map(web::WebServer::addr);
            let label = web_status_text(
                online,
                if online {
                    web::WebServer::lan_ip()
                } else {
                    None
                },
                web_addr,
            );
            let color = if online { palette.ok } else { palette.bad };
            if ui
                .add(egui::Button::new(egui::RichText::new(label).color(color)))
                .on_hover_text(lang.tr("Dashboard web sulla LAN"))
                .clicked()
            {
                self.toggle_web();
            }
            if ui
                .button(lang.tr("Esporta grafici"))
                .on_hover_text(lang.tr("Salva i grafici selezionati come PNG"))
                .clicked()
            {
                self.show_png_export = true;
                self.png_range = (0.0, 0.0);
            }
            ui.add_space(6.0);
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                self.theme_credit(ui, palette, credit_dark, shine_now, cycle, shine_color);
            });
        });

        ui.horizontal_wrapped(|ui| {
            let session = self.session();
            let readonly = if session.readonly {
                lang.tr(" · sola lettura")
            } else {
                ""
            };
            ui.label(format!("{}{readonly}", session.status));
        });
    }

    fn tabs(&mut self, ui: &mut egui::Ui) {
        let lang = self.settings.lang;
        let names: Vec<String> = self
            .sessions
            .iter()
            .enumerate()
            .map(|(i, s)| {
                if s.host.is_empty() {
                    if lang.is_it() {
                        format!("sessione {}", i + 1)
                    } else {
                        format!("session {}", i + 1)
                    }
                } else {
                    s.host.clone()
                }
            })
            .collect();
        let active = self.active;
        let palette = self.palette;
        let (mut select, mut close, mut add) = (None, None, false);
        ui.horizontal(|ui| {
            for (i, name) in names.iter().enumerate() {
                let text_w = ui
                    .painter()
                    .layout_no_wrap(name.clone(), egui::FontId::proportional(15.0), palette.text)
                    .size()
                    .x;
                // La "×" sta dentro la pillola, ma lo spazio è riservato sempre.
                let (rect, response) =
                    ui.allocate_exact_size(egui::vec2(text_w + 32.0, 24.0), egui::Sense::click());
                let bg = if active == i {
                    palette.elevated
                } else if response.hovered() {
                    palette.panel
                } else {
                    egui::Color32::TRANSPARENT
                };
                if bg != egui::Color32::TRANSPARENT {
                    ui.painter().rect_filled(rect, 4.0, bg);
                }
                ui.painter().text(
                    egui::pos2(rect.left() + 8.0, rect.center().y),
                    egui::Align2::LEFT_CENTER,
                    name,
                    egui::FontId::proportional(15.0),
                    if active == i {
                        palette.text
                    } else {
                        palette.muted
                    },
                );
                if active == i || response.hovered() {
                    ui.painter().text(
                        egui::pos2(rect.right() - 14.0, rect.center().y),
                        egui::Align2::CENTER_CENTER,
                        "×",
                        egui::FontId::proportional(15.0),
                        palette.muted,
                    );
                }
                if response.clicked() {
                    if response
                        .interact_pointer_pos()
                        .is_some_and(|p| p.x > rect.right() - 26.0)
                    {
                        close = Some(i);
                    } else {
                        select = Some(i);
                    }
                }
                ui.add_space(4.0);
            }
            if ui
                .small_button("+")
                .on_hover_text(lang.tr("Nuova sessione"))
                .clicked()
            {
                add = true;
            }
        });
        if let Some(i) = select {
            self.active = i;
        }
        if let Some(i) = close {
            self.close_session(i);
        }
        if add {
            self.add_session();
        }
    }

    /// Righe già formattate della tabella, una per ogni hop visibile.
    fn hop_rows(&self) -> Vec<(usize, u16, [String; 9])> {
        self.session()
            .visible()
            .iter()
            .filter_map(|&i| {
                let hop = self.sessions[self.active].hops.get(i)?;
                Some((
                    i,
                    hop.ttl,
                    [
                        hop.ttl.to_string(),
                        if self.settings.mask_enabled {
                            self.masker.mask_addr(hop.addr)
                        } else {
                            hop.addr.map_or_else(|| "-".to_string(), |a| a.to_string())
                        },
                        match (&hop.hostname, self.settings.mask_enabled) {
                            (Some(name), true) => self.masker.mask(name),
                            (Some(name), false) => name.clone(),
                            (None, _) => "-".to_string(),
                        },
                        crate::charts::fmt_pct(hop.packet_loss()),
                        crate::charts::fmt_ms(hop.last * 1000.0),
                        crate::charts::fmt_ms(hop.min * 1000.0),
                        crate::charts::fmt_ms(hop.avg * 1000.0),
                        crate::charts::fmt_ms(hop.max * 1000.0),
                        crate::charts::fmt_ms(hop.jitter * 1000.0),
                    ],
                ))
            })
            .collect()
    }

    /// Tabella hop, senza scroll proprio: scorre con la pagina.
    fn hop_table(&mut self, ui: &mut egui::Ui) {
        let lang = self.settings.lang;
        // Righe compatte: il Grid legge la spaziatura prima del contenuto.
        ui.spacing_mut().item_spacing.y = 2.0;
        ui.spacing_mut().button_padding = egui::vec2(4.0, 0.0);
        ui.spacing_mut().interact_size.y = 16.0;
        ui.horizontal(|ui| {
            ui.label(lang.tr("Cerca"));
            ui.add(
                egui::TextEdit::singleline(&mut self.session_mut().search)
                    .desired_width(220.0)
                    .hint_text(lang.tr("ttl, indirizzo o hostname")),
            );
        });

        // I dati della tabella, già formattati: nessun prestito di `self` dentro il loop.
        let rows = self.hop_rows();
        let selected = self.session().selected;
        let session_id = self.session().id;
        let alert_ttl = if self.session().alert {
            self.session().target().map(|h| h.ttl)
        } else {
            None
        };
        let palette = self.palette;
        let mut new_selected = None;
        let mut fading = false;

        egui::Grid::new("hop-table")
            .striped(true)
            .num_columns(9)
            .show(ui, |ui| {
                for name in hop_headers(lang) {
                    ui.strong(name);
                }
                ui.end_row();

                for (idx, ttl, cells) in &rows {
                    let seen = *self
                        .hop_seen
                        .entry((session_id, *ttl))
                        .or_insert_with(Instant::now);
                    let fade = fade_opacity(seen.elapsed(), HOP_FADE);
                    fading |= fade < 1.0;
                    let mut row_rect: Option<egui::Rect> = None;
                    for cell in cells {
                        let text = egui::RichText::new(cell)
                            .monospace()
                            .color(palette.text.gamma_multiply(fade));
                        let response = ui.label(text);
                        row_rect = Some(row_rect.map_or(response.rect, |r| r.union(response.rect)));
                    }
                    ui.end_row();
                    let Some(rect) = row_rect else { continue };
                    let highlight = row_highlight(selected == *idx, Some(*ttl) == alert_ttl);
                    if highlight != RowHighlight::None {
                        // Tinta a tutta larghezza, niente pillole per cella.
                        let full = egui::Rect::from_min_max(
                            egui::pos2(ui.max_rect().left(), rect.top() - 1.0),
                            egui::pos2(ui.max_rect().right(), rect.bottom() + 1.0),
                        );
                        let (tint, bar) = match highlight {
                            RowHighlight::Selected => (palette.accent, palette.accent),
                            RowHighlight::SelectedAlert => (palette.accent, palette.bad),
                            RowHighlight::Alert => (palette.bad, palette.bad),
                            RowHighlight::None => unreachable!(),
                        };
                        let alpha = if highlight == RowHighlight::Alert {
                            0.12
                        } else {
                            0.18
                        };
                        ui.painter()
                            .rect_filled(full, 2.0, tint.gamma_multiply(alpha));
                        ui.painter().rect_filled(
                            egui::Rect::from_min_size(
                                full.left_top(),
                                egui::vec2(3.0, full.height()),
                            ),
                            0.0,
                            bar,
                        );
                    }
                    let response = ui.interact(
                        rect,
                        egui::Id::unique(("hop-row", self.active, ttl)),
                        egui::Sense::click(),
                    );
                    if response.clicked() {
                        new_selected = Some(*idx);
                    }
                }
            });

        if let Some(idx) = new_selected {
            self.sessions[self.active].selected = idx;
            self.mark_manual_selection();
        }
        if fading {
            ui.ctx().request_repaint();
        }
    }

    /// Lista degli hop e pannello Logstalgia, con intestazione collassabile.
    fn hop_section(&mut self, ui: &mut egui::Ui) {
        let palette = self.palette;
        let lang = self.settings.lang;
        section_header(ui, &palette, "Hop", &mut self.sections.hops, lang);
        if !self.sections.hops {
            return;
        }
        let width = ui.available_width().max(1.0);
        let table_rows = self.hop_rows();
        let natural_w = hop_table_natural_width(ui, &table_rows, lang);
        let (table_w, panel_w) = hop_columns(width, natural_w);
        let body_h = (table_rows.len() as f32 * 23.0 + 56.0).clamp(140.0, 270.0);
        let top = ui.cursor().min;

        // Hop passati al pannello (tutti o solo il selezionato) e loro etichette.
        let selected = self.sessions[self.active].selected;
        let slice = pong_hops(self.all_hops, &self.sessions[self.active].hops, selected);
        let labels: Vec<String> = slice.iter().map(|hop| self.hop_net_label(hop)).collect();
        let has_samples = slice.iter().any(|hop| !hop.samples.is_empty());
        self.pong.update(slice);

        let table_rect = egui::Rect::from_min_size(top, egui::vec2(table_w, body_h));
        let panel_rect = egui::Rect::from_min_size(
            egui::pos2(top.x + table_w + HOP_SEP_W, top.y),
            egui::vec2(panel_w, body_h),
        );
        ui.allocate_rect(
            egui::Rect::from_min_size(top, egui::vec2(width, body_h)),
            egui::Sense::hover(),
        );
        let mut table_ui = ui.new_child(
            egui::UiBuilder::new()
                .max_rect(table_rect)
                .layout(egui::Layout::top_down(egui::Align::Min)),
        );
        table_ui.shrink_clip_rect(table_rect);
        // Se la finestra è stretta la tabella scorre in orizzontale: l'intestazione
        // non viene mai tagliata dal pannello.
        egui::ScrollArea::horizontal()
            .id_salt(("hop-table-h", self.active))
            .auto_shrink([false, true])
            .show(&mut table_ui, |ui| {
                ui.set_min_width(natural_w);
                ui.scope(|ui| self.hop_table(ui));
            });
        let sep_x = table_rect.right() + HOP_SEP_W * 0.5;
        ui.painter().line_segment(
            [
                egui::pos2(sep_x, table_rect.top()),
                egui::pos2(sep_x, table_rect.bottom()),
            ],
            egui::Stroke::new(1.0, palette.border),
        );
        let th = Thresholds::from(&self.settings);
        let mut panel_ui = ui.new_child(
            egui::UiBuilder::new()
                .max_rect(panel_rect)
                .layout(egui::Layout::top_down(egui::Align::Min)),
        );
        panel_ui.shrink_clip_rect(panel_rect);
        panel_ui.horizontal_wrapped(|ui| {
            ui.checkbox(&mut self.all_hops, "");
            ui.label(lang.tr("Tutti gli hop"));
            ui.label(
                egui::RichText::new(lang.tr(
                    "Le palline sono le sonde ping: il colore indica la latenza (verde bassa, gialla media, rossa alta); a destra i trattini sono gli IP, a sinistra il mio host.",
                ))
                .small()
                .color(palette.muted),
            );
        });
        if has_samples {
            self.pong
                .draw_lang(&mut panel_ui, &palette, &th, &labels, lang);
        } else {
            panel_ui.allocate_ui_with_layout(
                panel_ui.available_size(),
                egui::Layout::centered_and_justified(egui::Direction::TopDown),
                |ui| {
                    ui.label(lang.tr("Seleziona un hop con risposte"));
                },
            );
        }
    }

    fn discovery_bar(&mut self, ui: &mut egui::Ui) {
        let Some(progress) = self.session().discovery else {
            return;
        };
        let lang = self.settings.lang;
        let done = if progress.max_hops == 0 {
            0.0
        } else {
            (f32::from(progress.current_ttl) / f32::from(progress.max_hops)).clamp(0.0, 1.0)
        };
        let text = if lang.is_it() {
            format!(
                "Scoperta del percorso: hop {} di {} · {} hop trovati",
                progress.current_ttl, progress.max_hops, progress.found
            )
        } else {
            format!(
                "Route discovery: hop {} of {} · {} hops found",
                progress.current_ttl, progress.max_hops, progress.found
            )
        };
        ui.label(text);
        let width = ui.available_width();
        let (rect, _) = ui.allocate_exact_size(egui::vec2(width, 4.0), egui::Sense::hover());
        ui.painter().rect_filled(rect, 2.0, self.palette.grid);
        if done > 0.0 {
            let fill = egui::Rect::from_min_size(rect.min, egui::vec2(rect.width() * done, 4.0));
            ui.painter().rect_filled(fill, 2.0, self.palette.accent);
        }
    }

    /// Unica pagina scorrevole: tabella, grafici e fascia dei gauge insieme.
    fn page(&mut self, ui: &mut egui::Ui, dt: f32) {
        // Il cambio scheda dissolve la pagina: opacità a tempo, non `animate_bool`.
        let session_id = self.sessions[self.active].id;
        if self.tab_fade.map(|(id, _)| id) != Some(session_id) {
            self.tab_fade = Some((session_id, Instant::now()));
        }
        let fade = self.tab_fade.map_or(1.0, |(_, started)| {
            fade_opacity(started.elapsed(), TAB_FADE)
        });
        if fade < 1.0 {
            ui.ctx().request_repaint();
        }
        ui.multiply_opacity(fade);

        let central_height = ui.available_height();
        // Cambio sessione (o primo frame): la pagina riparte dall'alto.
        let reset_scroll = self.scroll_session != Some(self.active);
        self.scroll_session = Some(self.active);
        self.sync_detail_cache();
        self.sync_pong();

        // Un solo scroll per tutta la pagina, direttamente sul CentralPanel:
        // niente child con clip fisso. La barra nativa è nascosta e la disegniamo
        // a sinistra; i margini del Frame tengono il contenuto lontano dai bordi.
        let mut area = egui::ScrollArea::vertical()
            .id_salt("page-scroll")
            .scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::AlwaysHidden)
            .auto_shrink([false, false]);
        if reset_scroll {
            area = area.vertical_scroll_offset(0.0);
            self.pending_scroll = None;
        } else if let Some(offset) = self.pending_scroll.take() {
            area = area.vertical_scroll_offset(offset);
        }
        let output = area.show(ui, |ui| {
            egui::Frame::new()
                .inner_margin(egui::Margin {
                    left: 12,
                    right: 16,
                    top: 0,
                    bottom: 0,
                })
                .show(ui, |ui| {
                    self.discovery_bar(ui);
                    self.hop_section(ui);
                    self.chart_sections(ui);
                    self.gauges_section(ui, dt, central_height);
                    // Margine di chiusura: a fondo pagina l'ultima riga resta intera.
                    ui.add_space(16.0);
                });
        });

        let inner = output.inner_rect;
        let track = egui::Rect::from_min_max(
            egui::pos2(inner.left() + 1.0, inner.top()),
            egui::pos2(inner.left() + 9.0, inner.bottom()),
        );

        let palette = self.palette;
        if let Some(offset) = left_scroll_bar(
            ui,
            &palette,
            track,
            output.state.clamped_offset().y,
            output.content_size.y,
            output.inner_rect.height(),
        ) {
            self.pending_scroll = Some(offset);
            ui.ctx().request_repaint();
        }
    }

    /// Legende, corsie e barre: nessuno scroll proprio, scorrono con la pagina.
    fn chart_sections(&mut self, ui: &mut egui::Ui) {
        let palette = self.palette;
        let lang = self.settings.lang;
        let th = Thresholds::from(&self.settings);
        let labels = self.hop_labels();
        let mut manual = false;
        {
            let Self {
                sessions,
                active,
                lanes,
                jitter_lanes,
                sections,
                settings_gen,
                ..
            } = self;
            let session = &mut sessions[*active];
            let view = session.window();
            let started = session.started_epoch;
            let version = session.version;

            let rows = session.hops.len();
            let full = [
                0.0,
                lanes_body_height(rows),
                lanes_body_height(rows),
                bars_body_height(rows),
                0.0,
            ];
            let heights = section_heights(
                [
                    sections.hops,
                    sections.rtt,
                    sections.jitter,
                    sections.bars,
                    sections.gauges,
                ],
                full,
            );
            let mut sel = session.selected;

            section_header(ui, &palette, "Latenza per hop", &mut sections.rtt, lang);
            if sections.rtt {
                legend(ui, &palette, th.rtt_warn, th.rtt_bad, None, lang);
                let cols = ((ui.available_width() / 4.0).round() as usize).clamp(50, 600);
                lanes.update(&session.hops, view, cols, version, *settings_gen);
                let hover = ui
                    .allocate_ui_with_layout(
                        egui::vec2(ui.available_width(), heights[1]),
                        egui::Layout::top_down(egui::Align::Min),
                        |ui| {
                            lanes.draw_lang(
                                ui,
                                &palette,
                                &th,
                                &labels,
                                session.selected,
                                &mut sel,
                                started,
                                lang,
                            )
                        },
                    )
                    .inner;
                if let Some(hover) = hover {
                    hover_tooltip(ui, &hover.text);
                }
            }

            section_header(ui, &palette, "Jitter per hop", &mut sections.jitter, lang);
            if sections.jitter {
                legend(ui, &palette, th.jitter_warn, th.jitter_bad, None, lang);
                let cols = ((ui.available_width() / 4.0).round() as usize).clamp(50, 600);
                jitter_lanes.update(&session.hops, view, cols, version, *settings_gen);
                let hover = ui
                    .allocate_ui_with_layout(
                        egui::vec2(ui.available_width(), heights[2]),
                        egui::Layout::top_down(egui::Align::Min),
                        |ui| {
                            jitter_lanes.draw_lang(
                                ui,
                                &palette,
                                &th,
                                &labels,
                                session.selected,
                                &mut sel,
                                started,
                                lang,
                            )
                        },
                    )
                    .inner;
                if let Some(hover) = hover {
                    hover_tooltip(ui, &hover.text);
                }
            }

            section_header(ui, &palette, "Barre RTT per hop", &mut sections.bars, lang);
            if sections.bars {
                ui.allocate_ui_with_layout(
                    egui::vec2(ui.available_width(), heights[3]),
                    egui::Layout::top_down(egui::Align::Min),
                    |ui| {
                        bars::draw(ui, &session.hops, &palette, &th, &labels, sel, &mut sel);
                    },
                );
            }
            if sel != session.selected {
                session.selected = sel;
                manual = true;
            }
        }
        if manual {
            self.mark_manual_selection();
        }
    }

    /// Fascia gauge e linea di dettaglio, in fondo alla pagina.
    fn gauges_section(&mut self, ui: &mut egui::Ui, dt: f32, viewport_height: f32) {
        let palette = self.palette;
        let lang = self.settings.lang;
        section_header(
            ui,
            &palette,
            "Gauge e linea di dettaglio",
            &mut self.sections.gauges,
            lang,
        );
        if !self.sections.gauges {
            return;
        }
        let has_extras = !self.session().extras.is_empty() || self.session().path_mtu.is_some();
        let content_h = {
            let base = bottom_band_height(viewport_height);
            if has_extras {
                base.max(GAUGE_SIDE + GAUGE_GAP + EXTRA_GAUGE_W + 24.0)
            } else {
                base
            }
        };
        let width = ui.available_width();
        let side_by_side = detail_column(width).is_some();
        let layout = if side_by_side {
            egui::Layout::left_to_right(egui::Align::Min)
        } else {
            egui::Layout::top_down(egui::Align::Min)
        };
        ui.allocate_ui_with_layout(egui::vec2(width, content_h), layout, |ui| {
            if side_by_side {
                ui.allocate_ui_with_layout(
                    egui::vec2(gauges_width(), content_h),
                    egui::Layout::top_down(egui::Align::Min),
                    |ui| self.gauges_panel(ui, dt),
                );
                ui.separator();
                let detail_width = ui.available_width().max(0.0);
                ui.allocate_ui_with_layout(
                    egui::vec2(detail_width, content_h),
                    egui::Layout::top_down(egui::Align::Min),
                    |ui| self.detail_panel(ui, content_h),
                );
            } else {
                // Gauge in alto, dettaglio nel resto: larghezze mai negative.
                let gauges_height = if has_extras {
                    GAUGE_SIDE + GAUGE_GAP + EXTRA_GAUGE_W + 24.0
                } else {
                    content_h.min(GAUGE_SIDE)
                };
                ui.allocate_ui_with_layout(
                    egui::vec2(ui.available_width().max(0.0), gauges_height),
                    egui::Layout::top_down(egui::Align::Min),
                    |ui| self.gauges_panel(ui, dt),
                );
                ui.separator();
                let rest = ui.available_height().max(0.0);
                let detail_width = ui.available_width().max(0.0);
                ui.allocate_ui_with_layout(
                    egui::vec2(detail_width, rest),
                    egui::Layout::top_down(egui::Align::Min),
                    |ui| self.detail_panel(ui, rest.max(120.0)),
                );
            }
        });
    }

    /// Linea di dettaglio dell'hop selezionato, con il selettore della modalità.
    fn detail_panel(&mut self, ui: &mut egui::Ui, band_height: f32) {
        let lang = self.settings.lang;
        ui.horizontal(|ui| {
            ui.label(lang.tr("Linea di dettaglio"));
            ui.selectable_value(&mut self.line_mode, LineMode::Wavy, lang.tr("Ondulata"));
            ui.selectable_value(&mut self.line_mode, LineMode::Corners, lang.tr("Spigoli"));
        });
        let palette = self.palette;
        let session = &self.sessions[self.active];
        let hop = session.hops.get(session.selected);
        let extras: Vec<detail::ExtraSeries> = session
            .extras
            .iter()
            .map(|s| detail::ExtraSeries {
                label: s.kind.label(),
                color: match s.kind {
                    ProbeKind::Http => HTTP_COLOR,
                    ProbeKind::Dns => DNS_COLOR,
                },
                samples: &s.data.samples,
                dash: detail::ExtraDash::Solid,
            })
            .collect();
        match hop {
            Some(hop) if !hop.samples.is_empty() => {
                let latest = hop
                    .samples
                    .back()
                    .map(|s| s.t)
                    .into_iter()
                    .chain(
                        session
                            .extras
                            .iter()
                            .filter_map(|s| s.data.samples.back().map(|p| p.t)),
                    )
                    .fold(None, |acc: Option<f64>, t| {
                        Some(acc.map_or(t, |a| a.max(t)))
                    });
                let view = detail::anchor_view(latest, session.window());
                detail::draw_with_extras(
                    ui,
                    hop,
                    view,
                    self.line_mode,
                    &palette,
                    (band_height - 70.0).max(60.0),
                    &mut self.detail_cache,
                    &extras,
                    lang,
                )
            }
            _ => {
                let size = ui.available_size();
                ui.allocate_ui_with_layout(
                    size,
                    egui::Layout::centered_and_justified(egui::Direction::TopDown),
                    |ui| {
                        ui.vertical_centered(|ui| {
                            ui.label(lang.tr("Nessun dato per questo hop"));
                            ui.label(
                                egui::RichText::new(lang.tr(
                                    "Seleziona un hop con risposte nella tabella o nelle corsie",
                                ))
                                .small(),
                            );
                        });
                    },
                );
            }
        }
    }

    fn timeline(&mut self, ui: &mut egui::Ui, dt: f32) {
        let lang = self.settings.lang;
        let th = Thresholds::from(&self.settings);
        let palette = self.palette;
        let Self {
            sessions,
            active,
            minimap,
            settings_gen,
            window_follow,
            window_follow_session,
            ..
        } = self;
        let session = &mut sessions[*active];
        let range = session.range();

        ui.horizontal(|ui| {
            ui.label("Timeline");
            let Some((lo, hi)) = range else {
                ui.label(lang.tr("nessun dato"));
                return;
            };
            let mut end = session.window().1;
            let slider = egui::Slider::new(&mut end, lo..=hi)
                .show_value(false)
                .text(lang.tr("fine finestra (s)"));
            if ui.add(slider).changed() {
                session.set_view(end);
            }
            if ui
                .button(egui::RichText::new("◀").monospace())
                .on_hover_text(lang.tr("Indietro di 300 s"))
                .clicked()
            {
                session.step_view(-VIEW_STEP_S);
            }
            if ui
                .button(egui::RichText::new("▶").monospace())
                .on_hover_text(lang.tr("Avanti di 300 s"))
                .clicked()
            {
                session.step_view(VIEW_STEP_S);
            }
            if ui
                .button("Live")
                .on_hover_text(lang.tr("Torna in tempo reale"))
                .clicked()
            {
                session.go_live();
            }
        });

        let Some((lo, hi)) = range else {
            return;
        };
        let cols = ((ui.available_width() / 4.0).round() as usize).clamp(50, 600);
        minimap.update(
            &session.hops,
            (lo, hi),
            cols,
            session.version,
            *settings_gen,
        );
        // Inerzia: la fine mostrata insegue quella richiesta, senza saltare.
        if *window_follow_session != Some(session.id) {
            *window_follow_session = Some(session.id);
            window_follow.reset();
        }
        let (w_lo, w_hi) = session.window();
        let moving = window_follow.step(w_hi, dt);
        let shown_end = window_follow.value().clamp(lo, hi);
        let view = (shown_end - (w_hi - w_lo), shown_end);
        let mut target = None;
        minimap.draw(ui, &palette, &th, (lo, hi), view, &mut target);
        if moving {
            ui.ctx().request_repaint_after(Duration::from_millis(16));
        }
        if let Some(end) = target {
            session.set_view(minimap::clamp_target(end, (lo, hi)));
        }
    }

    fn gauges_panel(&mut self, ui: &mut egui::Ui, dt: f32) {
        let lang = self.settings.lang;
        let th = Thresholds::from(&self.settings);
        let (loss, rtt, jitter) = {
            let target = self.session().target();
            (
                target.map_or(0.0, |h| h.packet_loss().max(0.0)),
                target.map_or(0.0, |h| h.avg.max(0.0) * 1000.0),
                target.map_or(0.0, |h| h.jitter.max(0.0) * 1000.0),
            )
        };
        let rtt_max = (th.rtt_bad * 2.0).max(rtt * 1.5).max(1.0);
        let jitter_max = (th.jitter_bad * 2.0).max(jitter * 1.5).max(1.0);
        let specs = [
            GaugeSpec {
                label: "Loss",
                unit: "%",
                min: 0.0,
                max: 100.0,
                warn: th.loss_warn,
                bad: th.loss_bad,
                decimals: 1,
                reversed: false,
            },
            GaugeSpec {
                label: lang.tr("RTT medio"),
                unit: "ms",
                min: 0.0,
                max: rtt_max,
                warn: th.rtt_warn,
                bad: th.rtt_bad,
                decimals: 1,
                reversed: false,
            },
            GaugeSpec {
                label: "Jitter",
                unit: "ms",
                min: 0.0,
                max: jitter_max,
                warn: th.jitter_warn,
                bad: th.jitter_bad,
                decimals: 1,
                reversed: false,
            },
        ];
        let moving = [
            self.gauges[0].step_scaled(loss, dt, specs[0].max - specs[0].min),
            self.gauges[1].step_scaled(rtt, dt, specs[1].max - specs[1].min),
            self.gauges[2].step_scaled(jitter, dt, specs[2].max - specs[2].min),
        ];
        let mut gauges_moving = moving.iter().any(|m| *m);

        let shown = [
            self.gauges[0].value(),
            self.gauges[1].value(),
            self.gauges[2].value(),
        ];
        let palette = self.palette;
        ui.horizontal(|ui| {
            for (spec, value) in specs.iter().zip(shown) {
                gauge::draw(ui, spec, value, &palette);
            }
        });

        let extra = extra_gauge_values(self.session());
        let path_mtu = self.session().path_mtu;
        if !extra.is_empty() || path_mtu.is_some() {
            let extra_specs: Vec<GaugeSpec> = extra
                .iter()
                .map(|&(kind, value, _)| GaugeSpec {
                    label: kind.label(),
                    unit: "ms",
                    min: 0.0,
                    max: (th.rtt_bad * 2.0).max(value * 1.5).max(1.0),
                    warn: th.rtt_warn,
                    bad: th.rtt_bad,
                    decimals: 1,
                    reversed: false,
                })
                .collect();
            for (&(kind, value, _), spec) in extra.iter().zip(&extra_specs) {
                let idx = extra_gauge_index(kind);
                gauges_moving |= self.extra_gauges[idx].step_scaled(value, dt, spec.max - spec.min);
            }
            let extra_shown: Vec<f64> = extra
                .iter()
                .map(|&(kind, _, _)| self.extra_gauges[extra_gauge_index(kind)].value())
                .collect();
            let mtu_spec = GaugeSpec {
                label: "MTU",
                unit: "B",
                min: 1280.0,
                max: 1500.0,
                warn: 1380.0,
                bad: 1480.0,
                decimals: 0,
                reversed: true,
            };
            if let Some(mtu) = path_mtu {
                gauges_moving |=
                    self.mtu_gauge
                        .step_scaled(mtu as f64, dt, mtu_spec.max - mtu_spec.min);
            }
            ui.horizontal(|ui| {
                for ((spec, value), (_, _, name)) in extra_specs.iter().zip(extra_shown).zip(&extra)
                {
                    ui.allocate_ui_with_layout(
                        egui::vec2(EXTRA_GAUGE_W, EXTRA_GAUGE_W + 16.0),
                        egui::Layout::top_down(egui::Align::Center),
                        |ui| {
                            ui.allocate_ui_with_layout(
                                egui::vec2(EXTRA_GAUGE_W, EXTRA_GAUGE_W),
                                egui::Layout::top_down(egui::Align::Min),
                                |ui| gauge::draw(ui, spec, value, &palette),
                            );
                            ui.label(egui::RichText::new(name).size(10.0).color(palette.muted));
                        },
                    );
                }
                if path_mtu.is_some() {
                    let value = self.mtu_gauge.value();
                    ui.allocate_ui_with_layout(
                        egui::vec2(EXTRA_GAUGE_W, EXTRA_GAUGE_W + 16.0),
                        egui::Layout::top_down(egui::Align::Center),
                        |ui| {
                            ui.allocate_ui_with_layout(
                                egui::vec2(EXTRA_GAUGE_W, EXTRA_GAUGE_W),
                                egui::Layout::top_down(egui::Align::Min),
                                |ui| gauge::draw(ui, &mtu_spec, value, &palette),
                            );
                            ui.label(
                                egui::RichText::new(lang.tr("percorso"))
                                    .size(10.0)
                                    .color(palette.muted),
                            );
                        },
                    );
                }
            });
        }
        self.gauges_moving = gauges_moving;
    }

    fn settings_window(&mut self, ctx: &egui::Context) {
        if !self.show_settings {
            return;
        }
        let invalid: Vec<String> = self.masker.invalid().to_vec();
        let lang = self.settings.lang;
        let draft = &mut self.settings_draft;
        let mut apply = false;
        let mut cancel = false;
        let response = egui::Modal::new(egui::Id::unique("settings-modal")).show(ctx, |ui| {
            ui.set_width(440.0);
            ui.heading(lang.tr("Impostazioni"));
            egui::ScrollArea::vertical().max_height(600.0).show(ui, |ui| {
                egui::Grid::new("settings-grid")
                    .num_columns(2)
                    .show(ui, |ui| {
                        ui.label(lang.tr("Tema"));
                        egui::ComboBox::from_id_salt("theme")
                            .selected_text(lang.tr(draft.theme.label()))
                            .show_ui(ui, |ui| {
                                ui.selectable_value(
                                    &mut draft.theme,
                                    Theme::Dark,
                                    lang.tr(Theme::Dark.label()),
                                );
                                ui.selectable_value(
                                    &mut draft.theme,
                                    Theme::Yellow,
                                    lang.tr(Theme::Yellow.label()),
                                );
                            });
                        ui.end_row();

                        ui.label(lang.tr("Scala dell'interfaccia"));
                        ui.add(
                            egui::Slider::new(&mut draft.ui_scale, 1.0..=2.0).step_by(0.05),
                        );
                        ui.end_row();

                        ui.label(lang.tr("Intervallo"));
                        ui.add(
                            egui::TextEdit::singleline(&mut draft.interval).desired_width(120.0),
                        );
                        ui.end_row();

                        for (label, value) in [
                            ("RTT warn (ms)", &mut draft.rtt_warn_ms),
                            ("RTT bad (ms)", &mut draft.rtt_bad_ms),
                            ("Jitter warn (ms)", &mut draft.jitter_warn_ms),
                            ("Jitter bad (ms)", &mut draft.jitter_bad_ms),
                            ("Loss warn (%)", &mut draft.loss_warn_pct),
                            ("Loss bad (%)", &mut draft.loss_bad_pct),
                            (lang.tr("Soglia alert (%)"), &mut draft.alert_loss_pct),
                        ] {
                            ui.label(label);
                            ui.add(egui::DragValue::new(value).speed(0.5).range(0.0..=f64::MAX));
                            ui.end_row();
                        }
                    });

                ui.separator();
                ui.label(lang.tr("Sonde"));
                ui.label(lang.tr("URL sonda HTTP/HTTPS"));
                ui.add(
                    egui::TextEdit::singleline(&mut draft.http_probe_url)
                        .desired_width(260.0)
                        .hint_text(lang.tr("https://esempio.it/ (vuoto = spenta)")),
                );
                ui.checkbox(
                    &mut draft.dns_probe,
                    lang.tr("Sonda DNS (query A del host di sessione)"),
                );

                ui.separator();
                ui.horizontal(|ui| {
                    ui.checkbox(&mut draft.mask_enabled, lang.tr("Maschera host"));
                    help_marker(
                        ui,
                        lang.tr(
                            "Accende il mascheramento su tabella, grafici, report, CSV e appunti. Con la maschera accesa, gli host e gli indirizzi che corrispondono alle regex qui sotto vengono sostituiti da ***. Usala quando devi condividere, stampare o esportare i risultati. Se è spenta, l'IP pubblico qui sotto non ha effetto.",
                        ),
                    );
                });
                ui.horizontal(|ui| {
                    ui.checkbox(&mut draft.hide_public_ip, lang.tr("Oscura IP pubblici"));
                    help_marker(
                        ui,
                        lang.tr(
                            "Con la maschera accesa, sostituisce da *** anche gli indirizzi IP pubblici del percorso. Restano visibili gli indirizzi di rete locale, di loopback e link-local. Usala quando non vuoi mostrare a terzi gli IP pubblici; se ti basta nascondere solo alcuni host, lasciala spenta e usa le regex.",
                        ),
                    );
                });
                ui.add_space(4.0);
                ui.label(
                    egui::RichText::new(lang.tr(
                        "Le due opzioni funzionano insieme: la maschera accende il filtro, l'IP pubblico decide se nascondere anche gli indirizzi pubblici. Con la maschera spenta nessun dato viene mascherato.",
                    ))
                    .small(),
                );
                ui.label(lang.tr("Regex da mascherare (una per riga)"));
                ui.add(
                    egui::TextEdit::multiline(&mut self.regex_text)
                        .desired_rows(4)
                        .desired_width(f32::INFINITY),
                );
                if !invalid.is_empty() {
                    let text = if lang.is_it() {
                        format!("Regex non valide: {}", invalid.join(", "))
                    } else {
                        format!("Invalid regexes: {}", invalid.join(", "))
                    };
                    ui.colored_label(egui::Color32::from_rgb(0xFF, 0x5C, 0x5C), text);
                }
            });

            ui.separator();
            ui.horizontal(|ui| {
                apply = ui.button(lang.tr("Applica")).clicked();
                cancel = ui.button(lang.tr("Annulla")).clicked();
            });
        });

        if apply {
            let mut settings = self.settings_draft.clone();
            settings.mask_regexes = self
                .regex_text
                .lines()
                .map(str::trim)
                .filter(|line| !line.is_empty())
                .map(str::to_string)
                .collect();
            self.apply_settings(settings);
            let settings = self.settings.clone();
            self.spawn_job(move || FileJob::Settings(settings::save(&settings)));
            self.show_settings = false;
        } else if cancel || response.should_close() {
            self.show_settings = false;
        }
    }

    fn export_window(&mut self, ctx: &egui::Context) {
        if !self.show_export {
            return;
        }
        let lang = self.settings.lang;
        let mut open = true;
        let mut actions = [false; 4];
        // Un job per volta: niente secondo job che perderebbe l'esito del primo.
        let busy = self.export_busy();
        egui::Window::new(lang.tr("Esporta"))
            .open(&mut open)
            .resizable(false)
            .show(ctx, |ui| {
                ui.label(lang.tr("Percorso del file"));
                ui.add(egui::TextEdit::singleline(&mut self.export_path).desired_width(360.0));
                ui.horizontal(|ui| {
                    actions[0] = ui
                        .add_enabled(!busy, egui::Button::new(lang.tr("Esporta CSV")))
                        .clicked();
                    actions[1] = ui
                        .add_enabled(!busy, egui::Button::new(lang.tr("Copia report")))
                        .clicked();
                });
                ui.separator();
                ui.label(lang.tr("Sessione (JSON)"));
                ui.add(egui::TextEdit::singleline(&mut self.save_path).desired_width(360.0));
                ui.horizontal(|ui| {
                    actions[2] = ui
                        .add_enabled(!busy, egui::Button::new(lang.tr("Salva sessione")))
                        .clicked();
                    actions[3] = ui
                        .add_enabled(!busy, egui::Button::new(lang.tr("Carica sessione")))
                        .clicked();
                });
                if !self.export_status.is_empty() {
                    ui.add_space(4.0);
                    ui.label(egui::RichText::new(&self.export_status).small());
                }
            });
        if !open {
            self.show_export = false;
        }

        if actions[0] {
            let trimmed = self.export_path.trim().to_string();
            if trimmed.is_empty() {
                self.report_export_status(None, lang.tr("percorso CSV vuoto: indica un file"));
            } else {
                let path = PathBuf::from(trimmed);
                let masker = self.export_masker();
                let csv = report::csv_report(self.session(), &masker);
                self.spawn_job(move || FileJob::Csv(std::fs::write(&path, csv)));
            }
        }
        if actions[1] {
            let masker = self.export_masker();
            let text = report::text_report(self.session(), &masker, &self.settings);
            match copy_report_to_clipboard(ctx, &text, lang) {
                Ok(()) => self.report_export_status(None, lang.tr("report copiato negli appunti")),
                Err(e) => {
                    let msg = if lang.is_it() {
                        format!("copia report fallita: {e}")
                    } else {
                        format!("copy report failed: {e}")
                    };
                    self.report_export_status(None, &msg);
                }
            }
        }
        if actions[2] {
            let path = PathBuf::from(self.save_path.trim());
            let saved = self.session().to_saved();
            self.spawn_job(move || FileJob::Saved(session::write_saved(&saved, &path)));
        }
        if actions[3] {
            let path = PathBuf::from(self.save_path.trim());
            self.spawn_job(move || FileJob::Loaded(session::read_saved(&path)));
        }
        if actions.iter().any(|action| *action) {
            ctx.request_repaint();
        }
    }

    fn png_export_window(&mut self, ctx: &egui::Context) {
        if !self.show_png_export {
            return;
        }
        let lang = self.settings.lang;
        let mut open = true;
        let mut save: Option<(Vec<ChartKind>, PathBuf)> = None;
        let range = self.session().range();
        let started = self.session().started_epoch;
        let window = self.session().window();
        egui::Window::new(lang.tr("Esporta grafici"))
            .open(&mut open)
            .resizable(false)
            .show(ctx, |ui| {
                ui.label(lang.tr("Grafici"));
                for (i, kind) in ChartKind::ALL.iter().enumerate() {
                    ui.checkbox(&mut self.png_charts[i], kind.label_for(lang));
                }
                ui.separator();
                ui.label(lang.tr("Tempo"));
                if let Some((lo, hi)) = range {
                    let hi = hi.max(lo);
                    self.png_range.0 = self.png_range.0.clamp(lo, hi);
                    self.png_range.1 = self.png_range.1.clamp(lo, hi);
                    if self.png_range.1 <= self.png_range.0 {
                        self.png_range = default_png_range(range, window);
                    }
                    if self.png_range.1 < self.png_range.0 {
                        self.png_range.1 = self.png_range.0;
                    }
                    ui.add(
                        egui::Slider::new(&mut self.png_range.0, lo..=hi)
                            .show_value(false)
                            .text(lang.tr("inizio")),
                    );
                    ui.label(png_time_label(started, self.png_range.0));
                    ui.add(
                        egui::Slider::new(&mut self.png_range.1, lo..=hi)
                            .show_value(false)
                            .text(lang.tr("fine")),
                    );
                    self.png_range.1 = self.png_range.1.max(self.png_range.0);
                    ui.label(png_time_label(started, self.png_range.1));
                } else {
                    ui.label(lang.tr("nessun dato nella sessione"));
                }
                ui.separator();
                ui.label(lang.tr("Cartella iniziale"));
                ui.add(egui::TextEdit::singleline(&mut self.png_dir).desired_width(360.0));
                let enabled = png_export_valid(&self.png_charts, self.png_range, range.is_some());
                if ui
                    .add_enabled(enabled, egui::Button::new(lang.tr("Salva PNG")))
                    .clicked()
                {
                    let mut dialog = rfd::FileDialog::new()
                        .set_title(lang.tr("Salva grafici PNG"))
                        .set_file_name(PNG_EXPORT_FILE);
                    let start_dir = PathBuf::from(self.png_dir.trim());
                    if !self.png_dir.trim().is_empty() {
                        dialog = dialog.set_directory(&start_dir);
                    }
                    if let Some(path) = dialog.save_file() {
                        let charts = ChartKind::ALL
                            .iter()
                            .zip(self.png_charts)
                            .filter_map(|(k, on)| on.then_some(*k))
                            .collect();
                        save = Some((charts, path));
                    }
                }
            });
        if !open {
            self.show_png_export = false;
        }
        if let Some((charts, path)) = save {
            self.png_export = Some(PngExport {
                charts,
                range: self.png_range,
                path,
                idx: 0,
                shot: None,
                asked: false,
                frames: Vec::new(),
                crop_h: 0.0,
            });
            self.show_png_export = false;
        }
    }

    /// Avvia l'export PNG di tutti i grafici sul range completo della sessione attiva.
    pub fn start_png_export(&mut self, dir: PathBuf) -> bool {
        let Some(range) = self.session().range() else {
            return false;
        };
        self.png_export = Some(PngExport {
            charts: ChartKind::ALL.to_vec(),
            range,
            path: dir.join(PNG_EXPORT_FILE),
            idx: 0,
            shot: None,
            asked: false,
            frames: Vec::new(),
            crop_h: 0.0,
        });
        true
    }

    pub fn png_export_running(&self) -> bool {
        self.png_export.is_some()
    }

    /// Disegna il grafico corrente a schermo pieno e salva lo screenshot del frame prima.
    fn png_export_frame(&mut self, ui: &mut egui::Ui, ctx: &egui::Context) {
        let lang = self.settings.lang;
        let palette = export_palette();
        theme::apply(ctx, &palette);
        let Some(exp) = self.png_export.as_mut() else {
            return;
        };
        if exp.charts.get(exp.idx).is_none() {
            let path = exp.path.clone();
            self.png_export = None;
            theme::apply(ctx, &self.palette);
            let msg = if lang.is_it() {
                format!("grafici esportati in {}", path.display())
            } else {
                format!("charts exported to {}", path.display())
            };
            self.set_status(None, &msg);
            return;
        }
        if let Some(image) = exp.shot.as_ref().and_then(|s| s.lock().unwrap().take()) {
            let [width, height] = image.resolution();
            let ppp = ctx.pixels_per_point();
            let crop_px = ((exp.crop_h * ppp).ceil() as usize).clamp(1, height);
            let pixels = image.pixels()[..width * crop_px].to_vec();
            exp.frames
                .push(egui::ColorImage::new([width, crop_px], pixels));
            exp.idx += 1;
            exp.asked = false;
            exp.shot = None;
            if exp.idx >= exp.charts.len() {
                let composed = stack_png_frames(&exp.frames);
                let path = exp.path.clone();
                let result = match path.parent() {
                    Some(parent) => std::fs::create_dir_all(parent),
                    None => Ok(()),
                }
                .and_then(|()| export_png::write_png(&path, &composed));
                self.png_export = None;
                theme::apply(ctx, &self.palette);
                match result {
                    Ok(()) => {
                        let msg = if lang.is_it() {
                            format!("grafici esportati in {}", path.display())
                        } else {
                            format!("charts exported to {}", path.display())
                        };
                        self.set_status(None, &msg)
                    }
                    Err(e) => {
                        let msg = if lang.is_it() {
                            format!("export PNG fallito: {e}")
                        } else {
                            format!("PNG export failed: {e}")
                        };
                        self.set_status(None, &msg)
                    }
                }
                return;
            }
        }

        let labels = self.hop_labels();
        let th = Thresholds::from(&self.settings);
        let line_mode = self.line_mode;
        let session = &self.sessions[self.active];
        let Some(exp) = self.png_export.as_mut() else {
            return;
        };
        let kind = exp.charts[exp.idx];
        let range = exp.range;
        let mut sel = session.selected;
        let started = session.started_epoch.unwrap_or(0);
        let start = started.saturating_add(range.0.max(0.0).round() as u64);
        let end = started.saturating_add(range.1.max(0.0).round() as u64);

        let response = egui::CentralPanel::default()
            .frame(
                egui::Frame::new()
                    .fill(egui::Color32::WHITE)
                    .inner_margin(egui::Margin::same(16)),
            )
            .show(ui, |ui| {
                ui.label(
                    egui::RichText::new(png_host_title(lang, &session.host))
                        .strong()
                        .size(18.0)
                        .color(palette.text),
                );
                ui.label(
                    egui::RichText::new(png_time_title(lang, start, end)).color(palette.muted),
                );
                let cols = ((ui.available_width() / 4.0).round() as usize).clamp(50, 600);
                match kind {
                    ChartKind::Rtt | ChartKind::Jitter => {
                        let metric = if kind == ChartKind::Rtt {
                            Metric::Rtt
                        } else {
                            Metric::Jitter
                        };
                        let mut lanes = Lanes::new(metric);
                        lanes.update(&session.hops, range, cols, 0, 0);
                        lanes.draw_lang(
                            ui,
                            &palette,
                            &th,
                            &labels,
                            session.selected,
                            &mut sel,
                            session.started_epoch,
                            lang,
                        );
                    }
                    ChartKind::Bars => {
                        let mut hops2 = session.hops.clone();
                        let stats = export_png::windowed_bar_stats(&session.hops, range);
                        for (hop, stat) in hops2.iter_mut().zip(stats) {
                            if let Some((mn, av, mx)) = stat {
                                hop.min = mn;
                                hop.avg = av;
                                hop.max = mx;
                            }
                        }
                        bars::draw(
                            ui,
                            &hops2,
                            &palette,
                            &th,
                            &labels,
                            session.selected,
                            &mut sel,
                        );
                    }
                    ChartKind::Detail => match session.hops.get(session.selected) {
                        Some(hop) => {
                            let height = 320.0;
                            let extras: Vec<detail::ExtraSeries> = session
                                .extras
                                .iter()
                                .map(|s| match s.kind {
                                    ProbeKind::Http => detail::ExtraSeries {
                                        label: s.kind.label(),
                                        color: PRINT_HTTP_COLOR,
                                        samples: &s.data.samples,
                                        dash: detail::ExtraDash::Dashed,
                                    },
                                    ProbeKind::Dns => detail::ExtraSeries {
                                        label: s.kind.label(),
                                        color: PRINT_DNS_COLOR,
                                        samples: &s.data.samples,
                                        dash: detail::ExtraDash::Dotted,
                                    },
                                })
                                .collect();
                            let latest = hop
                                .samples
                                .iter()
                                .map(|s| s.t)
                                .chain(
                                    session
                                        .extras
                                        .iter()
                                        .flat_map(|s| s.data.samples.iter().map(|p| p.t)),
                                )
                                .filter(|t| *t >= range.0 && *t <= range.1)
                                .fold(None, |acc: Option<f64>, t| {
                                    Some(acc.map_or(t, |a| a.max(t)))
                                });
                            let view = detail::anchor_view(latest, range);
                            let mut cache = DetailCache::new();
                            cache.set_zoom(default_detail_zoom(&session.host));
                            detail::draw_with_extras(
                                ui, hop, view, line_mode, &palette, height, &mut cache, &extras,
                                lang,
                            );
                        }
                        None => {
                            ui.label(lang.tr("nessun hop"));
                        }
                    },
                    ChartKind::Gauges => {
                        let (loss, rtt, jitter) = session.target().map_or((0.0, -1.0, 0.0), |h| {
                            export_png::windowed_gauge_stats(h, range)
                        });
                        let loss = loss.max(0.0);
                        let rtt = rtt.max(0.0);
                        let jitter = jitter.max(0.0);
                        let rtt_max = (th.rtt_bad * 2.0).max(rtt * 1.5).max(1.0);
                        let jitter_max = (th.jitter_bad * 2.0).max(jitter * 1.5).max(1.0);
                        let specs = [
                            GaugeSpec {
                                label: "Loss",
                                unit: "%",
                                min: 0.0,
                                max: 100.0,
                                warn: th.loss_warn,
                                bad: th.loss_bad,
                                decimals: 1,
                                reversed: false,
                            },
                            GaugeSpec {
                                label: lang.tr("RTT medio"),
                                unit: "ms",
                                min: 0.0,
                                max: rtt_max,
                                warn: th.rtt_warn,
                                bad: th.rtt_bad,
                                decimals: 1,
                                reversed: false,
                            },
                            GaugeSpec {
                                label: "Jitter",
                                unit: "ms",
                                min: 0.0,
                                max: jitter_max,
                                warn: th.jitter_warn,
                                bad: th.jitter_bad,
                                decimals: 1,
                                reversed: false,
                            },
                        ];
                        let values = [loss, rtt, jitter];
                        ui.horizontal(|ui| {
                            for (spec, value) in specs.iter().zip(values) {
                                gauge::draw(ui, spec, value, &palette);
                            }
                        });
                        let extra_rows: Vec<(String, GaugeSpec, f64, String)> = session
                            .extras
                            .iter()
                            .map(|s| {
                                let value = export_png::windowed_gauge_stats(&s.data, range).1;
                                (
                                    s.kind.label().to_string(),
                                    GaugeSpec {
                                        label: s.kind.label(),
                                        unit: "ms",
                                        min: 0.0,
                                        max: (th.rtt_bad * 2.0).max(value * 1.5).max(1.0),
                                        warn: th.rtt_warn,
                                        bad: th.rtt_bad,
                                        decimals: 1,
                                        reversed: false,
                                    },
                                    value,
                                    probe_display_name(s.kind, &s.target),
                                )
                            })
                            .chain(session.path_mtu.map(|mtu| {
                                let spec = GaugeSpec {
                                    label: "MTU",
                                    unit: "B",
                                    min: 1280.0,
                                    max: 1500.0,
                                    warn: 1380.0,
                                    bad: 1480.0,
                                    decimals: 0,
                                    reversed: true,
                                };
                                (
                                    spec.label.to_string(),
                                    spec,
                                    mtu as f64,
                                    lang.tr("percorso").to_string(),
                                )
                            }))
                            .collect();
                        if !extra_rows.is_empty() {
                            ui.horizontal(|ui| {
                                for (_, spec, value, name) in &extra_rows {
                                    ui.allocate_ui_with_layout(
                                        egui::vec2(140.0, 140.0 + 16.0),
                                        egui::Layout::top_down(egui::Align::Center),
                                        |ui| {
                                            ui.allocate_ui_with_layout(
                                                egui::vec2(140.0, 140.0),
                                                egui::Layout::top_down(egui::Align::Min),
                                                |ui| gauge::draw(ui, spec, *value, &palette),
                                            );
                                            ui.label(
                                                egui::RichText::new(name)
                                                    .size(12.0)
                                                    .color(palette.muted),
                                            );
                                        },
                                    );
                                }
                            });
                        }
                    }
                    ChartKind::Timeline => {
                        let full = session.range().unwrap_or(range);
                        let mut mm = Minimap::new();
                        mm.update(&session.hops, full, cols, 0, 0);
                        let mut none = None;
                        mm.draw(ui, &palette, &th, full, range, &mut none);
                    }
                }
                ui.cursor().top() + 16.0
            });
        exp.crop_h = response.inner;

        if !exp.asked {
            let store: Arc<Mutex<Option<Arc<egui::ColorImage>>>> = Arc::new(Mutex::new(None));
            let store2 = Arc::clone(&store);
            let ctx2 = ctx.clone();
            ctx.request_screenshot(move |image| {
                *store2.lock().unwrap() = Some(image);
                ctx2.request_repaint();
            });
            exp.shot = Some(store);
            exp.asked = true;
        }
        ctx.request_repaint();
    }
}

impl eframe::App for App {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        // PPI della cattura: una sola volta, al primo frame.
        if self.opened.is_none() {
            ctx.set_pixels_per_point(self.ppi);
        }
        // Pixel fisici per punto = scala UI × PPI: più pixel, stesso layout logico.
        let ppp = self.ui_scale * self.ppi;
        if (self.applied_scale - ppp).abs() > 1e-4 {
            ctx.set_pixels_per_point(ppp);
            self.applied_scale = ppp;
        }
        let opened = *self.opened.get_or_insert_with(Instant::now);

        self.autostart_all();

        let mut changed = false;
        for session in &mut self.sessions {
            changed |= session.poll();
        }
        if self.poll_file_jobs() {
            ctx.request_repaint();
        }
        // Dashboard web: snapshot della sessione attiva ogni ~500 ms.
        if self.web.is_some()
            && self
                .web_tick
                .is_none_or(|tick| tick.elapsed() >= Duration::from_millis(500))
        {
            self.web_tick = Some(Instant::now());
            let snapshot = web_snapshot(self.session(), &self.masker, &self.settings);
            if let Some(server) = &self.web {
                server.update(snapshot);
            }
            ctx.request_repaint_after(Duration::from_millis(500));
        }
        // Finestra bloccata indietro rispetto all'ultimo campione, per gli screenshot.
        if let Some(back) = self.timeline_back {
            if let Some((_, hi)) = self.session().range() {
                self.session_mut().set_view(hi - back);
            }
        }
        if changed {
            ctx.request_repaint();
        }
        self.auto_select_if_muted();

        self.tick_theme(&ctx);
        if self.png_export.is_some() {
            self.png_export_frame(ui, &ctx);
            return;
        }

        let dt = self
            .last_frame
            .map_or(0.016, |last| last.elapsed().as_secs_f32().min(0.1));
        self.last_frame = Some(Instant::now());

        egui::Panel::top("controls").show(ui, |ui| self.command_bar(ui, opened));
        egui::Panel::top("sessions").show(ui, |ui| self.tabs(ui));
        egui::Panel::bottom("timeline").show(ui, |ui| self.timeline(ui, dt));
        egui::CentralPanel::default().show(ui, |ui| self.page(ui, dt));

        self.settings_window(&ctx);
        self.export_window(&ctx);
        self.png_export_window(&ctx);

        if let Some(delay) = self.exit_after {
            if opened.elapsed() >= delay {
                ctx.send_viewport_cmd(egui::ViewportCommand::Close);
            }
        }

        let running = self.sessions.iter().any(|s| s.running);
        let discovering = self.discovery_after.is_some_and(|d| opened.elapsed() < d);
        if self.theme_anim.is_some() || self.gauges_moving || discovering || self.pong.active() {
            ctx.request_repaint_after(Duration::from_millis(16));
        } else if running || self.file_rx.is_some() || self.exit_after.is_some() {
            ctx.request_repaint_after(Duration::from_millis(50));
        }
    }

    fn on_exit(&mut self, _gl: Option<&eframe::glow::Context>) {
        // Un errore di scrittura non deve far fallire la chiusura.
        let _ = settings::save(&self.settings);
    }
}

fn palette_for(theme: Theme) -> Palette {
    match theme {
        Theme::Dark => Palette::dark(),
        Theme::Yellow => Palette::yellow(),
    }
}

/// Palette da stampa: sfondo bianco, testo scuro, usata dall'export PNG.
fn export_palette() -> Palette {
    Palette {
        base: egui::Color32::WHITE,
        panel: egui::Color32::WHITE,
        elevated: egui::Color32::WHITE,
        border: egui::Color32::from_rgb(0xDD, 0xDD, 0xDD),
        text: egui::Color32::from_rgb(0x1E, 0x1B, 0x14),
        muted: egui::Color32::from_rgb(0x55, 0x55, 0x55),
        grid: egui::Color32::from_rgb(0xE5, 0xE5, 0xE5),
        accent: egui::Color32::from_rgb(0x00, 0x66, 0xCC),
        chart_bg: egui::Color32::WHITE,
        ok: egui::Color32::from_rgb(0x1F, 0x7A, 0x3D),
        warn: egui::Color32::from_rgb(0xA8, 0x6A, 0x00),
        bad: egui::Color32::from_rgb(0xB3, 0x26, 0x1E),
        lost: egui::Color32::from_rgb(0x66, 0x66, 0x66),
        collapse: egui::Color32::from_rgb(0x66, 0x66, 0x66),
    }
}

/// Impila i frame in verticale su fondo bianco, con una striscia bianca di 24 px fra l'uno e l'altro.
fn stack_png_frames(frames: &[egui::ColorImage]) -> egui::ColorImage {
    const GAP: usize = 24;
    if frames.is_empty() {
        return egui::ColorImage::filled([1, 1], egui::Color32::WHITE);
    }
    let width = frames
        .iter()
        .map(|f| f.resolution()[0])
        .max()
        .unwrap_or(1)
        .max(1);
    let height = frames.iter().map(|f| f.resolution()[1]).sum::<usize>() + GAP * (frames.len() - 1);
    let mut out = egui::ColorImage::filled([width, height], egui::Color32::WHITE);
    let mut y = 0;
    for frame in frames {
        let [fw, fh] = frame.resolution();
        for row in 0..fh {
            let src = &frame.pixels()[row * fw..(row + 1) * fw];
            out.pixels_mut()[(y + row) * width..(y + row) * width + fw].copy_from_slice(src);
        }
        y += fh + GAP;
    }
    out
}

/// Sfondo nero dietro la firma solo nel tema scuro.
fn credit_on_dark(theme: Theme) -> bool {
    matches!(theme, Theme::Dark)
}

/// Altezza della fascia fissa in basso: 220 px quando c'è spazio, mai sotto
/// 120 px. Su finestre basse 220 px lascerebbe le corsie senza area visibile.
fn detail_area_height(available: f32) -> f32 {
    let share = available * 0.45;
    if available >= 460.0 {
        share.clamp(220.0, 320.0)
    } else {
        share.max(120.0).min(available)
    }
}

/// Spazio fra due gauge nel pannello.
const GAUGE_GAP: f32 = 8.0;

/// Lato massimo di un gauge.
const GAUGE_SIDE: f32 = 180.0;

/// Lato dei gauge extra (HTTP/DNS).
const EXTRA_GAUGE_W: f32 = GAUGE_SIDE * 0.65;

/// Ingombro del separatore fra gauge e linea di dettaglio.
const SEPARATOR_W: f32 = 10.0;

/// Sotto questa larghezza il dettaglio non ci sta accanto ai gauge.
const MIN_DETAIL_W: f32 = 180.0;

/// Larghezza fissa per tre gauge affiancati alla loro dimensione massima (180 px).
fn gauges_width() -> f32 {
    3.0 * GAUGE_SIDE + 2.0 * GAUGE_GAP
}

/// Indice in `extra_gauges`: HTTP poi DNS.
fn extra_gauge_index(kind: ProbeKind) -> usize {
    match kind {
        ProbeKind::Http => 0,
        ProbeKind::Dns => 1,
    }
}

/// Zoom verticale predefinito: 1000 ms se l'host è un dominio, 100 ms se è un IPv4.
fn default_detail_zoom(host: &str) -> u8 {
    if host.trim().parse::<std::net::Ipv4Addr>().is_ok() {
        3
    } else {
        0
    }
}

/// Nome breve della sonda da mostrare sotto il gauge: dominio per HTTP e DNS.
fn probe_display_name(kind: ProbeKind, target: &str) -> String {
    let full = match kind {
        ProbeKind::Http => {
            let rest = target
                .strip_prefix("https://")
                .or_else(|| target.strip_prefix("http://"))
                .unwrap_or(target);
            let host = rest.split('/').next().unwrap_or("").trim();
            let host = host.rsplit_once('@').map_or(host, |(_, after)| after);
            if host.is_empty() {
                target.trim()
            } else {
                host
            }
        }
        ProbeKind::Dns => target.trim(),
    };
    let mut chars = full.chars();
    let short: String = chars.by_ref().take(24).collect();
    if chars.next().is_some() {
        format!("{short}…")
    } else {
        short
    }
}

/// Valori in ms dei gauge extra presenti, nell'ordine HTTP poi DNS.
fn extra_gauge_values(session: &Session) -> Vec<(ProbeKind, f64, String)> {
    [ProbeKind::Http, ProbeKind::Dns]
        .into_iter()
        .filter_map(|kind| {
            session.extras.iter().find(|s| s.kind == kind).map(|s| {
                let ms = if s.data.replies == 0 || s.data.avg < 0.0 {
                    -1.0
                } else {
                    s.data.avg * 1000.0
                };
                (kind, ms, probe_display_name(kind, &s.target))
            })
        })
        .collect()
}

/// Larghezza della colonna del dettaglio accanto ai gauge; `None` se va impilata.
fn detail_column(width: f32) -> Option<f32> {
    let detail = width - gauges_width() - SEPARATOR_W;
    (detail >= MIN_DETAIL_W).then_some(detail.max(0.0))
}

/// Opacità della dissolvenza: 0 all'inizio, 1 alla durata.
fn fade_opacity(elapsed: Duration, fade: Duration) -> f32 {
    let total = fade.as_secs_f32();
    if total <= 0.0 {
        return 1.0;
    }
    (elapsed.as_secs_f32() / total).clamp(0.0, 1.0)
}

/// Inerzia della fine finestra della timeline: insegue il valore richiesto.
struct WindowFollow {
    shown: f64,
    ready: bool,
}

impl WindowFollow {
    fn new() -> Self {
        Self {
            shown: 0.0,
            ready: false,
        }
    }

    /// Al cambio scheda riparte dal valore richiesto, senza trascinare il vecchio.
    fn reset(&mut self) {
        self.ready = false;
    }

    /// `true` finché la fine mostrata non ha raggiunto quella richiesta.
    fn step(&mut self, target: f64, dt: f32) -> bool {
        if !self.ready {
            self.ready = true;
            self.shown = target;
            return false;
        }
        follow_step(&mut self.shown, target, dt)
    }

    fn value(&self) -> f64 {
        self.shown
    }
}

/// Un passo dell'inerzia: avvicina `shown` a `target`; `true` se deve continuare.
fn follow_step(shown: &mut f64, target: f64, dt: f32) -> bool {
    let ease = f64::from(1.0 - (-dt * 12.0).exp());
    *shown += (target - *shown) * ease;
    if (target - *shown).abs() <= 0.001 {
        *shown = target;
        return false;
    }
    true
}

/// Fascia inferiore con gauge e dettaglio affiancati: almeno 200 px.
fn bottom_band_height(available: f32) -> f32 {
    (available * 0.5)
        .max(detail_area_height(available))
        .clamp(200.0, 300.0)
}

/// Passo di una riga di corsie: `ROW_H` 16 + `GAP` 2 in `charts::lanes`.
const LANE_PITCH: f32 = 18.0;

/// Altezza dell'asse temporale sotto le corsie in `charts::lanes`.
const LANE_AXIS_H: f32 = 18.0;

/// Passo di una barra: `ROW_H` 14 + `GAP` 6 in `charts::bars`.
const BARS_PITCH: f32 = 20.0;

/// Altezza dell'intestazione di una sezione chiusa.
const SECTION_HEADER_H: f32 = 32.0;

/// Spazio fra la tabella hop e il pannello Logstalgia, separatore incluso:
/// 16 px di margine per lato oltre alla linea.
const HOP_SEP_W: f32 = 34.0;

/// Larghezza minima del pannello Logstalgia quando la finestra è stretta.
const PONG_MIN_W: f32 = 200.0;

/// Larghezze (tabella, pannello) della sezione hop: la tabella prende solo la
/// larghezza che le serve, il pannello tutto il resto (almeno 200 px se c'è spazio).
fn hop_columns(width: f32, table_natural: f32) -> (f32, f32) {
    let width = width.max(0.0);
    let max_table = (width - HOP_SEP_W - PONG_MIN_W).max(0.0);
    let table = table_natural.max(0.0).min(max_table);
    let panel = (width - table - HOP_SEP_W).max(0.0);
    (table, panel)
}

/// Hop da passare al pannello Logstalgia: tutti o solo il selezionato.
fn pong_hops(all_hops: bool, hops: &[HopData], selected: usize) -> &[HopData] {
    if all_hops {
        hops
    } else if selected < hops.len() {
        &hops[selected..=selected]
    } else {
        &[]
    }
}

/// Intestazioni della tabella hop nella lingua scelta.
fn hop_headers(lang: Lang) -> [&'static str; 9] {
    [
        "TTL",
        lang.tr("Indirizzo"),
        "Hostname",
        "Loss %",
        lang.tr("Ultimo"),
        "Min",
        lang.tr("Medio"),
        "Max",
        lang.tr("Jitter"),
    ]
}

/// Larghezza naturale delle colonne della tabella hop (intestazioni + celle).
fn hop_table_natural_width(ui: &egui::Ui, rows: &[(usize, u16, [String; 9])], lang: Lang) -> f32 {
    let headers = hop_headers(lang);
    let mono = egui::FontId::monospace(15.0);
    let prop = egui::FontId::proportional(15.0);
    let mut widths = [0.0_f32; 9];
    ui.ctx().fonts_mut(|fonts| {
        for (i, header) in headers.iter().enumerate() {
            widths[i] = fonts
                .layout_no_wrap((*header).to_string(), prop.clone(), egui::Color32::WHITE)
                .size()
                .x;
        }
        for (_, _, cells) in rows {
            for (i, cell) in cells.iter().enumerate() {
                let width = fonts
                    .layout_no_wrap(cell.clone(), mono.clone(), egui::Color32::WHITE)
                    .size()
                    .x;
                widths[i] = widths[i].max(width);
            }
        }
    });
    let spacing = ui.spacing().item_spacing.x * (headers.len() as f32 - 1.0);
    // Margine extra: l'ultima colonna non deve toccare il bordo del pannello.
    widths.iter().sum::<f32>() + spacing + 56.0
}

/// Altezza del blocco corsie: tutte le righe più l'asse temporale.
fn lanes_body_height(rows: usize) -> f32 {
    (rows as f32 * LANE_PITCH).max(1.0) + LANE_AXIS_H
}

/// Altezza del blocco barre: tutte le righe.
fn bars_body_height(rows: usize) -> f32 {
    (rows as f32 * BARS_PITCH).max(1.0)
}

/// Altezza di una sezione: chiusa vale la sola intestazione, aperta il contenuto intero.
fn section_height(open: bool, full: f32) -> f32 {
    if open {
        full
    } else {
        SECTION_HEADER_H
    }
}

/// Altezze delle cinque sezioni (hop, RTT, jitter, barre, gauge).
fn section_heights(open: [bool; 5], full: [f32; 5]) -> [f32; 5] {
    std::array::from_fn(|i| section_height(open[i], full[i]))
}

/// Evidenziazione di una riga della tabella hop.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum RowHighlight {
    None,
    Selected,
    Alert,
    SelectedAlert,
}

fn row_highlight(selected: bool, alert: bool) -> RowHighlight {
    match (selected, alert) {
        (true, true) => RowHighlight::SelectedAlert,
        (true, false) => RowHighlight::Selected,
        (false, true) => RowHighlight::Alert,
        (false, false) => RowHighlight::None,
    }
}

/// Etichetta del pulsante web: OFFLINE oppure ONLINE con l'indirizzo LAN.
fn web_status_text(
    online: bool,
    lan: Option<std::net::Ipv4Addr>,
    addr: Option<std::net::SocketAddr>,
) -> String {
    if !online {
        return "Web: OFFLINE".to_string();
    }
    let port = addr.map_or(8080, |addr| addr.port());
    let ip = lan
        .map(|ip| ip.to_string())
        .or_else(|| addr.map(|addr| addr.ip().to_string()))
        .unwrap_or_else(|| "127.0.0.1".to_string());
    format!("Web: ONLINE · http://{ip}:{port}")
}

/// Snapshot per la dashboard web: hop in millisecondi, gauge dal target.
fn web_snapshot(session: &Session, masker: &Masker, settings: &Settings) -> web::Snapshot {
    let hops: Vec<web::HopRow> = session
        .hops
        .iter()
        .map(|hop| {
            let addr = if settings.mask_enabled {
                masker.mask_addr(hop.addr)
            } else {
                hop.addr
                    .map_or_else(|| "-".to_string(), |addr| addr.to_string())
            };
            let hostname = if settings.mask_enabled {
                hop.hostname
                    .as_deref()
                    .map_or_else(|| "-".to_string(), |name| masker.mask(name))
            } else {
                hop.hostname.clone().unwrap_or_else(|| "-".to_string())
            };
            web::HopRow {
                ttl: hop.ttl,
                addr,
                hostname,
                loss_pct: hop.packet_loss(),
                last_ms: hop.last * 1000.0,
                min_ms: hop.min * 1000.0,
                avg_ms: hop.avg * 1000.0,
                max_ms: hop.max * 1000.0,
                jitter_ms: hop.jitter * 1000.0,
            }
        })
        .collect();
    let (loss_pct, rtt_avg_ms, jitter_ms) = session.target().map_or((-1.0, -1.0, -1.0), |hop| {
        (hop.packet_loss(), hop.avg * 1000.0, hop.jitter * 1000.0)
    });
    let detail_idx = (session.selected < session.hops.len()
        && !session.hops[session.selected].samples.is_empty())
    .then_some(session.selected)
    .or_else(|| session.hops.iter().rposition(|hop| !hop.samples.is_empty()));
    let selected = detail_idx.map_or_else(String::new, |idx| {
        let row = &hops[idx];
        let name = if row.addr != "-" {
            row.addr.as_str()
        } else {
            row.hostname.as_str()
        };
        format!("ttl={} · {name}", session.hops[idx].ttl)
    });
    let samples = detail_idx.map_or_else(Vec::new, |idx| {
        let all = &session.hops[idx].samples;
        all.iter()
            .skip(all.len().saturating_sub(300))
            .map(|s| web::SampleRow {
                t: s.t,
                rtt_ms: s.rtt.map_or(-1.0, |rtt| rtt * 1000.0),
            })
            .collect()
    });
    let extras: Vec<web::ExtraSeriesRow> = session
        .extras
        .iter()
        .map(|series| {
            let label = probe_display_name(series.kind, &series.target);
            let target = if settings.mask_enabled {
                masker.mask(&label)
            } else {
                label
            };
            web::ExtraSeriesRow {
                kind: series.kind.key().to_string(),
                label: series.kind.label().to_string(),
                target,
                value_ms: if series.data.replies > 0 {
                    series.data.avg.max(0.0) * 1000.0
                } else {
                    -1.0
                },
                samples: series
                    .data
                    .samples
                    .iter()
                    .skip(series.data.samples.len().saturating_sub(300))
                    .map(|s| web::SampleRow {
                        t: s.t,
                        rtt_ms: s.rtt.map_or(-1.0, |v| v * 1000.0),
                    })
                    .collect(),
            }
        })
        .collect();
    web::Snapshot {
        host: if settings.mask_enabled {
            masker.mask(&session.host)
        } else {
            session.host.clone()
        },
        running: session.running,
        interval: session.interval.clone(),
        status: if settings.mask_enabled {
            masker.mask(&session.status)
        } else {
            session.status.clone()
        },
        theme: if settings.theme == Theme::Dark {
            "dark"
        } else {
            "yellow"
        },
        lang: settings.lang,
        hops,
        loss_pct,
        rtt_avg_ms,
        jitter_ms,
        samples,
        selected,
        extras,
        path_mtu: session.path_mtu,
    }
}

/// Copia il report negli appunti di sistema; `ctx.copy_text` resta il fallback interno.
fn copy_report_to_clipboard(ctx: &egui::Context, text: &str, lang: Lang) -> Result<(), String> {
    use std::io::Write;
    use std::process::{Command, Stdio};

    ctx.copy_text(text.to_string());
    let mut candidates: Vec<(&str, Vec<&str>)> = Vec::new();
    if std::env::var_os("WAYLAND_DISPLAY").is_some() {
        candidates.push(("wl-copy", Vec::new()));
    }
    if std::env::var_os("DISPLAY").is_some() || candidates.is_empty() {
        candidates.push(("xclip", vec!["-selection", "clipboard"]));
        candidates.push(("xsel", vec!["--clipboard", "--input"]));
    }
    let mut errors = Vec::new();
    for (program, args) in candidates {
        let spawned = Command::new(program)
            .args(&args)
            .stdin(Stdio::piped())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn();
        match spawned {
            Ok(mut child) => {
                let written = child
                    .stdin
                    .as_mut()
                    .is_some_and(|stdin| stdin.write_all(text.as_bytes()).is_ok());
                drop(child.stdin.take());
                match child.wait() {
                    Ok(status) if status.success() && written => return Ok(()),
                    Ok(status) => errors.push(format!("{program}: {status}")),
                    Err(e) => errors.push(format!("{program}: {e}")),
                }
            }
            Err(e) => errors.push(format!("{program}: {e}")),
        }
    }
    Err(if errors.is_empty() {
        lang.tr("nessuno strumento clipboard disponibile")
            .to_string()
    } else {
        errors.join("; ")
    })
}

/// Prova ad aprire l'URL nel browser di sistema, senza bloccare la UI.
fn open_url(url: &str) -> bool {
    use std::process::{Command, Stdio};

    let candidates: [(&str, &[&str]); 3] = [
        ("xdg-open", &[]),
        ("gio", &["open"]),
        ("sensible-browser", &[]),
    ];
    for (program, args) in candidates {
        if let Ok(mut child) = Command::new(program)
            .args(args)
            .arg(url)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
        {
            // Raccoglie il figlio in background per non lasciare zombie.
            std::thread::spawn(move || {
                let _ = child.wait();
            });
            return true;
        }
    }
    false
}

/// Intestazione host del PNG esportato, nella lingua scelta.
fn png_host_title(lang: Lang, host: &str) -> String {
    if lang.is_it() {
        format!("il mio host -> {host}")
    } else {
        format!("my host -> {host}")
    }
}

/// Intervallo UTC del PNG esportato, nella lingua scelta.
fn png_time_title(lang: Lang, start: u64, end: u64) -> String {
    if lang.is_it() {
        format!(
            "dal {} al {} UTC",
            export_png::format_utc(start),
            export_png::format_utc(end)
        )
    } else {
        format!(
            "from {} to {} UTC",
            export_png::format_utc(start),
            export_png::format_utc(end)
        )
    }
}

/// Etichetta UTC di un istante in secondi dall'avvio della sessione.
fn png_time_label(started: Option<u64>, secs: f64) -> String {
    match started {
        Some(t) => export_png::format_utc(t.saturating_add(secs.round().max(0.0) as u64)),
        None => "--".to_string(),
    }
}

/// Range PNG predefinito: finestra corrente della sessione, ritagliata sul range dati.
fn default_png_range(range: Option<(f64, f64)>, window: (f64, f64)) -> (f64, f64) {
    let Some((lo, hi)) = range else {
        return (0.0, 0.0);
    };
    let lo = lo.max(0.0);
    let hi = hi.max(lo);
    let win = (window.0.clamp(lo, hi), window.1.clamp(lo, hi));
    if win.1 > win.0 {
        win
    } else {
        (lo, hi)
    }
}

/// True se c'è almeno un grafico, range valido e sessione con dati.
fn png_export_valid(charts: &[bool; 6], range: (f64, f64), has_data: bool) -> bool {
    has_data && charts.iter().any(|c| *c) && range.1 > range.0
}

/// Percorso predefinito nella cartella di lavoro corrente.
fn default_path(name: &str) -> String {
    std::env::current_dir().map_or_else(
        |_| name.to_string(),
        |dir| dir.join(name).display().to_string(),
    )
}

/// Tooltip al puntatore: in egui 0.38 è `Tooltip::always_open(..).at_pointer()`.
fn hover_tooltip(ui: &egui::Ui, text: &str) {
    let _ = egui::Tooltip::always_open(
        ui.ctx().clone(),
        ui.layer_id(),
        ui.scope_id().with("lane-tooltip"),
        egui::PopupAnchor::Pointer,
    )
    .show(|ui| {
        ui.label(text);
    });
}

/// Etichette delle tre bande di una legenda: warn, warn..bad, bad.
fn legend_labels(warn: f64, bad: f64) -> [String; 3] {
    [
        format!("< {} ms", crate::charts::fmt_ms(warn)),
        format!("< {} ms", crate::charts::fmt_ms(bad)),
        format!("≥ {} ms", crate::charts::fmt_ms(bad)),
    ]
}

/// Posizione e altezza del cursore dentro la traccia, dall'offset reale.
fn scroll_thumb(track_h: f32, content_h: f32, viewport_h: f32, offset: f32) -> (f32, f32) {
    let max_offset = (content_h - viewport_h).max(0.0);
    let ratio = if content_h > 0.0 {
        viewport_h / content_h
    } else {
        1.0
    };
    let thumb_h = (track_h * ratio).clamp(24.0, track_h);
    let travel = (track_h - thumb_h).max(0.0);
    let t = if max_offset > 0.0 {
        (offset / max_offset).clamp(0.0, 1.0)
    } else {
        0.0
    };
    (t * travel, thumb_h)
}

/// Offset corrispondente a un punto della traccia (centro del cursore).
fn scroll_offset_at(track_h: f32, thumb_h: f32, max_offset: f32, y: f32) -> f32 {
    let travel = (track_h - thumb_h).max(1.0);
    (y / travel).clamp(0.0, 1.0) * max_offset
}

/// Barra verticale a sinistra, sincronizzata con l'offset reale dello `ScrollArea`.
fn left_scroll_bar(
    ui: &mut egui::Ui,
    palette: &Palette,
    bar: egui::Rect,
    offset: f32,
    content_h: f32,
    viewport_h: f32,
) -> Option<f32> {
    let max_offset = (content_h - viewport_h).max(0.0);
    if max_offset <= 0.5 || bar.height() <= 1.0 {
        return None;
    }
    let (thumb_y, thumb_h) = scroll_thumb(bar.height(), content_h, viewport_h, offset);
    let response = ui.interact(
        bar,
        ui.scope_id().with("page-scrollbar-left"),
        egui::Sense::click_and_drag(),
    );
    let thumb = egui::Rect::from_min_size(
        egui::pos2(bar.left() + 2.0, bar.top() + thumb_y),
        egui::vec2((bar.width() - 4.0).max(1.0), thumb_h),
    );

    // Traccia quasi invisibile; cursore discreto a riposo, più presente al passaggio.
    ui.painter()
        .rect_filled(bar, 4.0, palette.muted.gamma_multiply(0.07));
    let active = response.hovered() || response.dragged();
    ui.painter().rect_filled(
        thumb,
        3.0,
        palette
            .muted
            .gamma_multiply(if active { 0.55 } else { 0.28 }),
    );
    if response.dragged() || response.clicked() {
        let pointer = response.interact_pointer_pos()?;
        let y = pointer.y - bar.top() - thumb_h / 2.0;
        return Some(scroll_offset_at(bar.height(), thumb_h, max_offset, y));
    }
    None
}

/// «?» con la spiegazione in tooltip, nello stesso colore del testo del tema.
fn help_marker(ui: &mut egui::Ui, text: &str) {
    let color = ui.visuals().text_color();
    ui.add(
        egui::Label::new(egui::RichText::new("?").monospace().strong().color(color))
            .sense(egui::Sense::hover()),
    )
    .on_hover_text(text);
}

/// Intestazione di una sezione: titolo a sinistra, chevron a destra, clic per aprire/chiudere.
/// Descrizione breve accanto al titolo delle sezioni con grafici.
fn section_description(title: &str) -> Option<&'static str> {
    match title {
        "Latenza per hop" => {
            Some("RTT: tempo che un pacchetto impiega ad andare e tornare, in ms.")
        }
        "Jitter per hop" => Some("Jitter: variazione tra un RTT e il successivo."),
        "Barre RTT per hop" => Some("RTT minimo, medio e massimo di ogni hop."),
        _ => None,
    }
}

fn section_header(
    ui: &mut egui::Ui,
    palette: &Palette,
    title: &'static str,
    open: &mut bool,
    lang: Lang,
) {
    let width = ui.available_width().max(1.0);
    let (rect, response) =
        ui.allocate_exact_size(egui::vec2(width, SECTION_HEADER_H), egui::Sense::click());
    if response.hovered() {
        ui.painter()
            .rect_filled(rect, 3.0, palette.elevated.gamma_multiply(0.6));
    }
    let title_galley = ui.painter().layout_no_wrap(
        lang.tr(title).to_owned(),
        egui::FontId::proportional(15.0),
        palette.text,
    );
    let title_x = rect.left() + 2.0;
    let title_y = rect.center().y - title_galley.size().y / 2.0;
    ui.painter().galley(
        egui::pos2(title_x, title_y),
        title_galley.clone(),
        palette.text,
    );
    if let Some(desc) = section_description(title) {
        let galley = ui.painter().layout_no_wrap(
            lang.tr(desc).to_owned(),
            egui::FontId::proportional(11.0),
            palette.muted,
        );
        let x = title_x + title_galley.size().x + 12.0;
        if x + galley.size().x < rect.right() - 36.0 {
            ui.painter().galley(
                egui::pos2(x, rect.center().y - galley.size().y / 2.0),
                galley,
                palette.muted,
            );
        }
    }
    // Fucsia dedicato, disegnato: nessun glifo dipendente dal font. Clic su tutta la riga.
    let c = egui::pos2(rect.right() - 20.0, rect.center().y);
    let r = 3.5;
    let points = if *open {
        // Punta in basso: sezione aperta.
        [
            egui::pos2(c.x - r, c.y - r * 0.5),
            egui::pos2(c.x, c.y + r * 0.5),
            egui::pos2(c.x + r, c.y - r * 0.5),
        ]
    } else {
        // Punta a destra: sezione chiusa, stessa freccia ruotata.
        [
            egui::pos2(c.x - r * 0.5, c.y - r),
            egui::pos2(c.x + r * 0.5, c.y),
            egui::pos2(c.x - r * 0.5, c.y + r),
        ]
    };
    let stroke = egui::Stroke::new(1.2, palette.collapse);
    ui.painter().line_segment([points[0], points[1]], stroke);
    ui.painter().line_segment([points[1], points[2]], stroke);
    if response.clicked() {
        *open = !*open;
    }
}

fn legend(
    ui: &mut egui::Ui,
    palette: &Palette,
    warn: f64,
    bad: f64,
    title: Option<&str>,
    lang: Lang,
) {
    let labels = legend_labels(warn, bad);
    ui.horizontal(|ui| {
        swatch(ui, palette.ok, &labels[0]);
        swatch(ui, palette.warn, &labels[1]);
        swatch(ui, palette.bad, &labels[2]);
        lost_swatch(ui, palette.lost, lang.tr("pacchetto perso"));
        if let Some(title) = title {
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                ui.label(egui::RichText::new(title).strong());
            });
        }
    });
}

fn swatch(ui: &mut egui::Ui, color: egui::Color32, text: &str) {
    let (rect, _) = ui.allocate_exact_size(egui::vec2(12.0, 12.0), egui::Sense::hover());
    ui.painter().rect_filled(rect, 2.0, color);
    ui.label(text);
}

fn lost_swatch(ui: &mut egui::Ui, color: egui::Color32, text: &str) {
    let (rect, _) = ui.allocate_exact_size(egui::vec2(12.0, 12.0), egui::Sense::hover());
    let stroke = egui::Stroke::new(1.0, color);
    let cross = rect.shrink(2.0);
    ui.painter()
        .line_segment([cross.left_top(), cross.right_bottom()], stroke);
    ui.painter()
        .line_segment([cross.right_top(), cross.left_bottom()], stroke);
    ui.label(text);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::settings::Settings;
    use crate::theme::Theme;

    /// Impostazioni esplicite: i test non leggono mai quelle su disco.
    fn options() -> Options {
        Options {
            settings: Some(Settings::default()),
            ..Options::default()
        }
    }

    #[test]
    fn app_starts_with_one_session_and_dark_theme() {
        let app = App::new(options());
        assert_eq!(app.sessions.len(), 1);
        assert_eq!(app.settings.theme, Theme::Dark);
        assert_eq!(app.active, 0);
    }

    #[test]
    fn theme_option_overrides_settings() {
        let app = App::new(Options {
            theme: Some(Theme::Yellow),
            ..options()
        });
        assert_eq!(app.settings.theme, Theme::Yellow);
    }

    #[test]
    fn app_uses_injected_settings() {
        let app = App::new(options());
        assert_eq!(app.settings.theme, Theme::Dark);

        // Un tema iniettato vince su quello eventualmente salvato su disco.
        let app = App::new(Options {
            settings: Some(Settings {
                theme: Theme::Yellow,
                ..Settings::default()
            }),
            ..Options::default()
        });
        assert_eq!(app.settings.theme, Theme::Yellow);
    }

    #[test]
    fn png_export_titles_follow_language() {
        assert_eq!(
            png_host_title(Lang::It, "example.com"),
            "il mio host -> example.com"
        );
        assert_eq!(
            png_host_title(Lang::En, "example.com"),
            "my host -> example.com"
        );
        assert_eq!(
            png_time_title(Lang::It, 0, 60),
            "dal 1970-01-01 00:00:00 al 1970-01-01 00:01:00 UTC"
        );
        assert_eq!(
            png_time_title(Lang::En, 0, 60),
            "from 1970-01-01 00:00:00 to 1970-01-01 00:01:00 UTC"
        );
    }

    #[test]
    fn app_and_apply_settings_keep_the_saved_language() {
        let app = App::new(Options {
            settings: Some(Settings {
                lang: Lang::En,
                ..Settings::default()
            }),
            ..Options::default()
        });
        assert_eq!(app.settings.lang, Lang::En);
        assert_eq!(app.settings_draft.lang, Lang::En);

        let mut app = App::new(options());
        assert_eq!(app.settings.lang, Lang::It);
        app.apply_settings(Settings {
            lang: Lang::En,
            ..Settings::default()
        });
        assert_eq!(app.settings.lang, Lang::En);
        assert_eq!(app.settings_draft.lang, Lang::En);
    }

    #[test]
    fn png_export_valid_requires_chart_and_range() {
        assert!(!png_export_valid(&[false; 6], (0.0, 10.0), true));
        assert!(!png_export_valid(&[true; 6], (10.0, 10.0), true));
        assert!(!png_export_valid(&[true; 6], (0.0, 10.0), false));
        assert!(png_export_valid(&[true; 6], (0.0, 10.0), true));
    }

    #[test]
    fn png_export_valid_rejects_inverted_range() {
        assert!(!png_export_valid(&[true; 6], (20.0, 10.0), true));
    }

    #[test]
    fn start_png_export_joins_file_name() {
        use crate::model::HopData;
        let mut app = App::new(options());
        let mut hop = HopData::new(1, None);
        hop.record(1.0, Some(0.001));
        hop.record(5.0, Some(0.002));
        app.sessions[0].hops = vec![hop];
        assert!(app.start_png_export(PathBuf::from("/tmp/x")));
        assert_eq!(
            app.png_export.as_ref().unwrap().path,
            PathBuf::from("/tmp/x").join(PNG_EXPORT_FILE)
        );
    }

    #[test]
    fn default_png_range_uses_clamped_session_window() {
        assert_eq!(
            default_png_range(Some((0.0, 30.0)), (-570.0, 30.0)),
            (0.0, 30.0)
        );
        assert_eq!(
            default_png_range(Some((5.0, 40.0)), (10.0, 30.0)),
            (10.0, 30.0)
        );
        assert_eq!(default_png_range(None, (0.0, 30.0)), (0.0, 0.0));
    }

    #[test]
    fn export_palette_is_white_with_dark_text() {
        let p = export_palette();
        assert_eq!(p.base, egui::Color32::WHITE);
        assert_eq!(p.panel, egui::Color32::WHITE);
        assert_eq!(p.chart_bg, egui::Color32::WHITE);
        assert!(p.text.r() < 128 && p.text.g() < 128 && p.text.b() < 128);
    }

    #[test]
    fn stack_png_frames_stacks_vertically_with_white_gap() {
        let red = egui::ColorImage::filled([2, 2], egui::Color32::RED);
        let blue = egui::ColorImage::filled([2, 2], egui::Color32::BLUE);
        let out = stack_png_frames(&[red, blue]);
        assert_eq!(out.resolution(), [2, 28]);
        let px = |x: usize, y: usize| out.pixels()[y * 2 + x];
        assert_eq!(px(0, 0), egui::Color32::RED);
        assert_eq!(px(1, 1), egui::Color32::RED);
        assert_eq!(px(0, 2), egui::Color32::WHITE);
        assert_eq!(px(1, 23), egui::Color32::WHITE);
        assert_eq!(px(0, 24), egui::Color32::WHITE);
        assert_eq!(px(1, 25), egui::Color32::WHITE);
        assert_eq!(px(0, 26), egui::Color32::BLUE);
        assert_eq!(px(1, 27), egui::Color32::BLUE);
    }

    #[test]
    fn stack_png_frames_uses_widest_frame() {
        let a = egui::ColorImage::filled([2, 2], egui::Color32::RED);
        let b = egui::ColorImage::filled([3, 1], egui::Color32::BLUE);
        let out = stack_png_frames(&[a, b]);
        assert_eq!(out.resolution()[0], 3);
    }

    #[test]
    fn credit_text_is_english_and_italic() {
        assert_eq!(CREDIT, "written by reverseloop-dev");
    }

    #[test]
    fn version_label_uses_package_version() {
        assert_eq!(
            app_version_label(),
            format!("Ver. {}", env!("CARGO_PKG_VERSION"))
        );
    }

    #[test]
    fn repo_url_points_to_github_repository() {
        assert_eq!(
            REPO_URL,
            "https://github.com/reverseloop-dev/rust-pingnoo-renew"
        );
        assert!(REPO_URL.starts_with("https://github.com/"));
    }

    #[test]
    fn repo_readme_url_follows_language() {
        assert_eq!(repo_readme_url(Lang::It), REPO_URL_IT);
        assert_eq!(repo_readme_url(Lang::En), REPO_URL_EN);
        assert!(REPO_URL_IT.ends_with("/README.md"));
        assert!(REPO_URL_EN.ends_with("/README.en.md"));
        assert!(REPO_URL_IT.starts_with(REPO_URL));
        assert!(REPO_URL_EN.starts_with(REPO_URL));
    }

    #[test]
    fn repo_tooltip_and_open_error_are_translated() {
        assert_eq!(
            Lang::It.tr("Apri il repository GitHub"),
            "Apri il repository GitHub"
        );
        assert_eq!(
            Lang::En.tr("Apri il repository GitHub"),
            "Open the GitHub repository"
        );
        assert_eq!(
            Lang::En.tr("impossibile aprire il repository GitHub"),
            "could not open the GitHub repository"
        );
    }

    #[test]
    fn credit_background_only_in_dark_theme() {
        assert!(credit_on_dark(Theme::Dark));
        assert!(!credit_on_dark(Theme::Yellow));
    }

    #[test]
    fn hop_table_exposes_one_row_per_visible_hop() {
        use crate::model::HopData;
        let mut app = App::new(options());
        app.sessions[0].hops = (1..=10).map(|ttl| HopData::new(ttl, None)).collect();
        assert_eq!(app.hop_rows().len(), 10);
    }

    #[test]
    fn detail_area_has_minimum_height() {
        assert!(detail_area_height(800.0) >= 120.0);
        assert!(detail_area_height(300.0) >= 120.0);
        assert!(detail_area_height(120.0) >= 120.0);
    }

    #[test]
    fn hop_table_masks_public_addresses_when_enabled() {
        use crate::model::HopData;
        use std::net::Ipv4Addr;

        let mut app = App::new(Options {
            settings: Some(Settings {
                mask_enabled: true,
                hide_public_ip: true,
                ..Settings::default()
            }),
            ..Options::default()
        });
        let public = HopData::new(1, Some(Ipv4Addr::new(1, 1, 1, 1)));
        let private = HopData::new(2, Some(Ipv4Addr::new(192, 168, 1, 1)));
        app.sessions[0].hops = vec![public, private];
        let rows = app.hop_rows();
        assert_eq!(rows[0].2[1], "***");
        assert_eq!(rows[1].2[1], "192.168.1.1");

        app.settings.mask_enabled = false;
        let rows = app.hop_rows();
        assert_eq!(rows[0].2[1], "1.1.1.1");
        assert_eq!(rows[1].2[1], "192.168.1.1");
    }

    #[test]
    fn options_ppi_defaults_and_overrides() {
        assert_eq!(Options::default().ppi, 1.0);
        let options = Options {
            ppi: 2.0,
            ..Options::default()
        };
        assert_eq!(options.ppi, 2.0);
    }

    #[test]
    fn options_ui_scale_defaults_and_overrides() {
        assert_eq!(Options::default().ui_scale, 1.25);
        let options = Options {
            ui_scale: 1.0,
            ..Options::default()
        };
        assert_eq!(options.ui_scale, 1.0);
    }

    #[test]
    fn legends_use_their_own_thresholds() {
        let th = Thresholds::from(&Settings::default());
        assert_eq!(
            legend_labels(th.rtt_warn, th.rtt_bad),
            ["< 30.0 ms", "< 100.0 ms", "≥ 100.0 ms"]
        );
        assert_eq!(
            legend_labels(th.jitter_warn, th.jitter_bad),
            ["< 10.0 ms", "< 30.0 ms", "≥ 30.0 ms"]
        );
    }

    #[test]
    fn row_highlight_choice() {
        assert_eq!(row_highlight(false, false), RowHighlight::None);
        assert_eq!(row_highlight(true, false), RowHighlight::Selected);
        assert_eq!(row_highlight(false, true), RowHighlight::Alert);
        assert_eq!(row_highlight(true, true), RowHighlight::SelectedAlert);
    }

    #[test]
    fn extra_gauge_values_ordered_http_then_dns_in_ms() {
        use crate::model::HopData;
        use crate::probes::{ProbeKind, ProbeSeries};

        let mut session = Session::new(1);
        assert!(extra_gauge_values(&session).is_empty());

        let mut dns = HopData::new(0, None);
        dns.record(1.0, Some(0.040));
        let mut http = HopData::new(0, None);
        http.record(1.0, Some(0.120));
        // Inserite al contrario: l'ordine resta HTTP poi DNS.
        session.extras.push(ProbeSeries {
            kind: ProbeKind::Dns,
            target: "example.com".into(),
            data: dns,
        });
        session.extras.push(ProbeSeries {
            kind: ProbeKind::Http,
            target: "https://example.com/".into(),
            data: http,
        });

        let values = extra_gauge_values(&session);
        assert_eq!(values.len(), 2);
        assert_eq!(values[0].0, ProbeKind::Http);
        assert_eq!(values[0].0.label(), "HTTP");
        assert!((values[0].1 - 120.0).abs() < 1e-9);
        assert_eq!(values[0].2, "example.com");
        assert_eq!(values[1].0, ProbeKind::Dns);
        assert_eq!(values[1].0.label(), "DNS");
        assert!((values[1].1 - 40.0).abs() < 1e-9);
        assert_eq!(values[1].2, "example.com");

        // Sonda senza risposte: -1.0, mostrato come "-".
        let mut empty = Session::new(2);
        empty.extras.push(ProbeSeries {
            kind: ProbeKind::Http,
            target: "https://example.com/".into(),
            data: HopData::new(0, None),
        });
        let values = extra_gauge_values(&empty);
        assert_eq!(values.len(), 1);
        assert_eq!(values[0].1, -1.0);
    }

    #[test]
    fn default_detail_zoom_by_host_kind() {
        assert_eq!(default_detail_zoom("google.it"), 0);
        assert_eq!(default_detail_zoom("8.8.8.8"), 3);
        assert_eq!(default_detail_zoom(" localhost "), 0);
    }

    #[test]
    fn probe_display_name_strips_scheme_and_truncates() {
        use crate::probes::ProbeKind;
        assert_eq!(
            probe_display_name(ProbeKind::Http, "https://example.com/path"),
            "example.com"
        );
        assert_eq!(
            probe_display_name(ProbeKind::Http, "http://google.it/"),
            "google.it"
        );
        assert_eq!(
            probe_display_name(ProbeKind::Http, "google.it"),
            "google.it"
        );
        assert_eq!(
            probe_display_name(ProbeKind::Http, "https://user:pass@example.com/x"),
            "example.com"
        );
        let long = "a".repeat(30);
        assert_eq!(
            probe_display_name(ProbeKind::Dns, &long),
            format!("{}…", "a".repeat(24))
        );
    }

    #[test]
    fn bottom_band_holds_gauges_and_detail() {
        assert!(bottom_band_height(800.0) >= 200.0);
        assert!(bottom_band_height(400.0) >= 200.0);
        assert!(bottom_band_height(300.0) >= 200.0);
        assert!(gauges_width() >= 3.0 * 110.0 + 2.0 * GAUGE_GAP);
    }

    #[test]
    fn auto_selects_a_hop_with_samples_unless_manual() {
        use crate::model::HopData;
        let mut app = App::new(options());
        let muted = HopData::new(1, None);
        let mut answered = HopData::new(2, None);
        answered.record(1.0, Some(0.01));
        app.sessions[0].hops = vec![muted, answered];
        app.sessions[0].selected = 0;
        app.auto_select_if_muted();
        assert_eq!(app.sessions[0].selected, 1);

        // Già su un hop con campioni: non cambia.
        app.auto_select_if_muted();
        assert_eq!(app.sessions[0].selected, 1);

        // Scelta manuale: mai sovrascritta.
        app.sessions[0].selected = 0;
        app.mark_manual_selection();
        app.auto_select_if_muted();
        assert_eq!(app.sessions[0].selected, 0);
    }

    #[test]
    fn add_and_close_session() {
        let mut app = App::new(options());
        app.add_session();
        assert_eq!(app.sessions.len(), 2);
        app.sessions[0].running = true;
        app.close_session(0);
        assert_eq!(app.sessions.len(), 1);
        assert_eq!(app.active, 0);
        assert!(!app.sessions[0].running);
        assert!(!app.sessions.iter().any(|s| s.running));
    }

    #[test]
    fn settings_change_bumps_generation() {
        let mut app = App::new(options());
        let gen = app.settings_gen;
        app.apply_settings(Settings {
            rtt_warn_ms: 50.0,
            mask_regexes: vec!["(".to_string()],
            ..Settings::default()
        });
        assert_eq!(app.settings_gen, gen + 1);
        assert_eq!(app.settings.rtt_warn_ms, 50.0);
        assert_eq!(app.masker.invalid(), ["("]);
    }

    #[test]
    fn export_is_masked_only_when_the_toggle_is_on() {
        use crate::model::HopData;
        use std::net::Ipv4Addr;

        let settings = Settings {
            mask_enabled: false,
            hide_public_ip: true,
            ..Settings::default()
        };
        let mut app = App::new(Options {
            settings: Some(settings.clone()),
            ..Options::default()
        });
        app.sessions[0].host = "example.com".to_string();
        let mut hop = HopData::new(1, Some(Ipv4Addr::new(1, 1, 1, 1)));
        hop.record(1.0, Some(0.010));
        app.sessions[0].hops = vec![hop];

        // Maschera spenta: l'export mostra l'indirizzo come la tabella.
        let masker = app.export_masker();
        let csv = report::csv_report(&app.sessions[0], &masker);
        assert!(csv.contains("1.1.1.1"), "{csv}");
        let text = report::text_report(&app.sessions[0], &masker, &app.settings);
        assert!(text.contains("1.1.1.1"), "{text}");

        // Maschera accesa: l'export lo nasconde.
        app.apply_settings(Settings {
            mask_enabled: true,
            ..settings
        });
        let masker = app.export_masker();
        let csv = report::csv_report(&app.sessions[0], &masker);
        assert!(csv.contains("***"), "{csv}");
        assert!(!csv.contains("1.1.1.1"), "{csv}");
    }

    #[test]
    fn detail_cache_recomputes_when_hop_or_session_changes() {
        use crate::model::HopData;

        let mut app = App::new(options());
        let mut first = HopData::new(1, None);
        first.record(1.0, Some(0.010));
        let mut second = HopData::new(2, None);
        second.record(1.0, Some(0.020));
        // Pari numero di campioni: la sola chiave dei campioni non distingue gli hop.
        assert_eq!(first.version, second.version);
        app.sessions[0].hops = vec![first, second];
        let view = app.sessions[0].window();
        let mode = app.line_mode;

        app.sessions[0].selected = 0;
        app.sync_detail_cache();
        app.detail_cache
            .update(&app.sessions[0].hops[0], view, mode);
        assert_eq!(app.detail_cache.recomputations(), 1);

        // Hop diverso, stessi campioni: la cache riparte azzerata e ricalcola.
        app.sessions[0].selected = 1;
        app.sync_detail_cache();
        assert_eq!(app.detail_cache.recomputations(), 0);
        app.detail_cache
            .update(&app.sessions[0].hops[1], view, mode);
        assert_eq!(app.detail_cache.recomputations(), 1);

        // Sessione diversa con hop identici: la cache riparte azzerata.
        let hops = app.sessions[0].hops.clone();
        app.add_session();
        app.sessions[app.active].hops = hops;
        app.sessions[app.active].selected = 1;
        app.sync_detail_cache();
        assert_eq!(app.detail_cache.recomputations(), 0);
        app.detail_cache
            .update(&app.sessions[app.active].hops[1], view, mode);
        assert_eq!(app.detail_cache.recomputations(), 1);
    }

    #[test]
    fn autostart_starts_every_session() {
        let mut app = App::new(Options {
            autostart: true,
            sessions: 2,
            ..options()
        });
        // In sola lettura `start` non apre socket: basta vedere che è chiamato.
        for session in &mut app.sessions {
            session.readonly = true;
        }
        app.autostart_all();
        assert!(!app.autostart);
        for session in &app.sessions {
            assert_eq!(session.status, "sessione caricata: sola lettura");
        }
    }

    #[test]
    fn manual_selection_is_per_session() {
        use crate::model::HopData;

        let mut app = App::new(options());
        let mut answered = HopData::new(1, None);
        answered.record(1.0, Some(0.010));
        app.sessions[0].hops = vec![answered];
        app.mark_manual_selection();

        // Scheda nuova: hop muto selezionato, deve passare all'ultimo con dati.
        app.add_session();
        let muted = HopData::new(1, None);
        let mut answered = HopData::new(2, None);
        answered.record(1.0, Some(0.010));
        app.sessions[1].hops = vec![muted, answered];
        app.sessions[1].selected = 0;
        app.auto_select_if_muted();
        assert_eq!(app.sessions[1].selected, 1);
    }

    #[test]
    fn job_status_goes_to_the_session_that_started_it() {
        let mut app = App::new(options());
        app.add_session();
        let first = app.sessions[0].id;
        app.active = 0;
        app.spawn_job(|| FileJob::Csv(Ok(())));
        // L'utente cambia scheda prima che il job finisca.
        app.active = 1;

        let deadline = Instant::now() + Duration::from_secs(5);
        while app.file_rx.is_some() && Instant::now() < deadline {
            app.poll_file_jobs();
            std::thread::sleep(Duration::from_millis(1));
        }
        assert!(app.file_rx.is_none(), "job non completato");
        assert_eq!(app.sessions[0].id, first);
        assert_eq!(app.sessions[0].status, "CSV esportato");
        assert_eq!(app.sessions[1].status, "");
    }

    #[test]
    fn narrow_window_stacks_instead_of_negative_width() {
        assert_eq!(detail_column(300.0), None);
        for width in [0.0, 100.0, 300.0, 800.0, 1600.0] {
            assert!(
                detail_column(width).is_none_or(|w| w >= 0.0),
                "larghezza negativa a {width}"
            );
        }
        assert!(detail_column(1600.0).is_some_and(|w| w > 0.0));
    }

    #[test]
    fn fade_opacity_ramps_from_zero_to_one() {
        assert_eq!(fade_opacity(Duration::ZERO, HOP_FADE), 0.0);
        assert_eq!(fade_opacity(HOP_FADE, HOP_FADE), 1.0);
        assert_eq!(fade_opacity(HOP_FADE * 2, HOP_FADE), 1.0);
    }

    #[test]
    fn closed_section_keeps_only_the_header() {
        let full = [200.0, 300.0, 240.0, 180.0, 260.0];
        let heights = section_heights([true, false, true, false, true], full);
        assert_eq!(heights[0], 200.0);
        assert_eq!(heights[1], SECTION_HEADER_H);
        assert_eq!(heights[2], 240.0);
        assert_eq!(heights[3], SECTION_HEADER_H);
        assert_eq!(heights[4], 260.0);
        // Sezioni chiuse adiacenti: solo le intestazioni, nessuno spazio extra.
        let closed = section_heights([true, false, false, false, true], full);
        assert_eq!(closed[1] + closed[2] + closed[3], 3.0 * SECTION_HEADER_H);
    }

    #[test]
    fn all_open_sections_total_their_full_heights() {
        let full = [
            SECTION_HEADER_H + 200.0,
            lanes_body_height(10),
            lanes_body_height(10),
            bars_body_height(10),
            SECTION_HEADER_H + 220.0,
        ];
        let heights = section_heights([true; 5], full);
        assert_eq!(heights, full);
        let total: f32 = heights.iter().sum();
        assert_eq!(total, full.iter().sum::<f32>());
        // Ogni riga entra per intero: nessun taglio del contenuto.
        assert!(full[1] >= 10.0 * LANE_PITCH + LANE_AXIS_H);
        assert!(full[3] >= 10.0 * BARS_PITCH);
    }

    #[test]
    fn export_buttons_reenable_after_job_success_and_failure() {
        let mut app = App::new(options());
        let jobs: [fn() -> FileJob; 2] = [
            || FileJob::Csv(Ok(())),
            || {
                FileJob::Csv(Err(std::io::Error::new(
                    std::io::ErrorKind::PermissionDenied,
                    "negato",
                )))
            },
        ];
        for job in jobs {
            app.spawn_job(job);
            assert!(app.export_busy());
            let deadline = Instant::now() + Duration::from_secs(5);
            while app.export_busy() && Instant::now() < deadline {
                app.poll_file_jobs();
                std::thread::sleep(Duration::from_millis(1));
            }
            assert!(!app.export_busy(), "pulsanti ancora disabilitati");
        }
        assert!(
            app.sessions[0].status.contains("fallito"),
            "{}",
            app.sessions[0].status
        );
        assert!(
            app.export_status.contains("fallito"),
            "{}",
            app.export_status
        );
    }

    #[test]
    fn web_snapshot_converts_hops_to_ms_and_gauges() {
        use crate::model::HopData;
        use std::net::Ipv4Addr;

        let mut session = Session::new(7);
        session.host = "example.com".to_string();
        session.interval = "2.5s".to_string();
        session.status = "in corso".to_string();
        session.running = true;
        let mut hop = HopData::new(1, Some(Ipv4Addr::new(192, 168, 1, 1)));
        hop.set_hostname("gateway.lan".to_string());
        hop.record(0.0, Some(0.010));
        hop.record(1.0, Some(0.020));
        let missing = HopData::new(2, None);
        session.hops = vec![hop, missing];
        session.selected = 0;

        let settings = Settings::default();
        let masker = Masker::new(&[], false);
        let snap = web_snapshot(&session, &masker, &settings);
        assert_eq!(snap.host, "example.com");
        assert!(snap.running);
        assert_eq!(snap.interval, "2.5s");
        assert_eq!(snap.theme, "dark");
        assert_eq!(snap.hops.len(), 2);
        assert_eq!(snap.hops[0].addr, "192.168.1.1");
        assert_eq!(snap.hops[0].hostname, "gateway.lan");
        assert!((snap.hops[0].last_ms - 20.0).abs() < 1e-9);
        assert!((snap.hops[0].min_ms - 10.0).abs() < 1e-9);
        assert!((snap.hops[0].avg_ms - 15.0).abs() < 1e-9);
        assert!((snap.hops[0].max_ms - 20.0).abs() < 1e-9);
        assert_eq!(snap.hops[1].addr, "-");
        assert!((snap.hops[1].last_ms + 1000.0).abs() < 1e-9);
        // Gauge dal target: ultimo hop con indirizzo (quello con campioni).
        assert!((snap.rtt_avg_ms - 15.0).abs() < 1e-9);
        assert!((snap.loss_pct - 0.0).abs() < 1e-9);

        // Maschera attiva: indirizzo pubblico e hostname passano dal masker.
        let masked_settings = Settings {
            mask_enabled: true,
            hide_public_ip: true,
            ..Settings::default()
        };
        let masker = Masker::new(&["gateway".to_string()], true);
        let mut public = HopData::new(1, Some(Ipv4Addr::new(8, 8, 8, 8)));
        public.set_hostname("gateway.lan".to_string());
        session.hops = vec![public];
        let snap = web_snapshot(&session, &masker, &masked_settings);
        assert_eq!(snap.hops[0].addr, "***");
        assert_eq!(snap.hops[0].hostname, "***");
    }

    #[test]
    fn web_snapshot_carries_settings_language() {
        let mut session = Session::new(10);
        session.set_lang(Lang::En);
        session.status = "running (example.com)".into();
        let settings = Settings {
            lang: Lang::En,
            ..Settings::default()
        };
        let masker = Masker::new(&[], false);
        let snap = web_snapshot(&session, &masker, &settings);
        assert_eq!(snap.lang, Lang::En);
        assert_eq!(snap.status, "running (example.com)");
    }

    #[test]
    fn web_snapshot_masks_status_only_when_enabled() {
        let mut session = Session::new(9);
        session.status = "in corso (1.1.1.1)".to_string();
        let masker = Masker::new(&[], true);

        let unmasked = Settings {
            mask_enabled: false,
            ..Settings::default()
        };
        let snap = web_snapshot(&session, &masker, &unmasked);
        assert_eq!(snap.status, "in corso (1.1.1.1)");

        let masked = Settings {
            mask_enabled: true,
            hide_public_ip: true,
            ..Settings::default()
        };
        let snap = web_snapshot(&session, &masker, &masked);
        assert_eq!(snap.status, "in corso (***)");
    }

    #[test]
    fn section_descriptions_cover_the_three_charts() {
        let cases = [
            (
                "Latenza per hop",
                "RTT: tempo che un pacchetto impiega ad andare e tornare, in ms.",
            ),
            (
                "Jitter per hop",
                "Jitter: variazione tra un RTT e il successivo.",
            ),
            (
                "Barre RTT per hop",
                "RTT minimo, medio e massimo di ogni hop.",
            ),
        ];
        for (title, expected) in cases {
            let desc = section_description(title).unwrap_or_else(|| panic!("manca {title}"));
            assert!(!desc.is_empty());
            assert_eq!(desc, expected);
        }
        assert!(section_description("Hop").is_none());
        assert!(section_description("Gauge e linea di dettaglio").is_none());
    }

    #[test]
    fn web_status_label_is_online_or_offline() {
        use std::net::{Ipv4Addr, SocketAddr};
        let lan = Some(Ipv4Addr::new(192, 168, 1, 5));
        let addr: SocketAddr = "0.0.0.0:8080".parse().unwrap();
        assert_eq!(web_status_text(false, lan, Some(addr)), "Web: OFFLINE");
        assert_eq!(
            web_status_text(true, lan, Some(addr)),
            "Web: ONLINE · http://192.168.1.5:8080"
        );
        let fallback: SocketAddr = "127.0.0.1:9000".parse().unwrap();
        assert_eq!(
            web_status_text(true, None, Some(fallback)),
            "Web: ONLINE · http://127.0.0.1:9000"
        );
    }

    #[test]
    fn all_hops_defaults_to_true() {
        assert!(App::new(options()).all_hops);
    }

    #[test]
    fn pong_hops_filters_by_all_hops_flag() {
        use crate::model::HopData;
        let hops: Vec<HopData> = (1..=3).map(|ttl| HopData::new(ttl, None)).collect();
        assert_eq!(pong_hops(true, &hops, 1).len(), 3);
        let one = pong_hops(false, &hops, 1);
        assert_eq!(one.len(), 1);
        assert_eq!(one[0].ttl, 2);
        assert!(pong_hops(false, &hops, 9).is_empty());
        assert!(pong_hops(true, &[], 0).is_empty());
    }

    #[test]
    fn hop_columns_give_table_its_width_and_pong_the_rest() {
        let (table, panel) = hop_columns(1200.0, 500.0);
        assert_eq!(table, 500.0);
        assert_eq!(panel, 1200.0 - 500.0 - HOP_SEP_W);
        for width in [700.0, 900.0, 1600.0] {
            let (t, p) = hop_columns(width, 500.0);
            assert!(p >= 200.0, "width={width} p={p}");
            assert!(t <= 500.0, "width={width} t={t}");
            assert!((t + p + HOP_SEP_W - width).abs() < 0.001);
        }
        // Finestra stretta: il pannello tiene il minimo e la tabella si restringe.
        let (t, p) = hop_columns(600.0, 500.0);
        assert!(p >= 200.0, "p={p}");
        assert!((t + p + HOP_SEP_W - 600.0).abs() < 0.001);
    }

    #[test]
    fn pong_resets_when_session_or_hop_changes() {
        use crate::model::HopData;
        let mut app = App::new(options());
        let mut hop = HopData::new(1, None);
        hop.record(1.0, Some(0.01));
        app.sessions[0].hops = vec![hop.clone(), hop];
        app.sync_pong();
        let first = app.sessions[0].hops[0].clone();
        app.pong.update(std::slice::from_ref(&first));
        assert!(app.pong.active());
        app.sync_pong();
        assert!(app.pong.active(), "stesso hop: non deve azzerare");

        // Con tutti gli hop attivo il cambio hop non azzera il pannello.
        app.sessions[0].selected = 1;
        app.sync_pong();
        assert!(app.pong.active(), "tutti gli hop: il cambio hop non azzera");

        // Passando al modo singolo il pannello riparte.
        app.all_hops = false;
        app.sync_pong();
        assert!(!app.pong.active(), "modo singolo: deve azzerare");
        let second = app.sessions[0].hops[1].clone();
        app.pong.update(std::slice::from_ref(&second));
        assert!(app.pong.active());

        // In modo singolo il cambio hop azzera.
        app.sessions[0].selected = 0;
        app.sync_pong();
        assert!(!app.pong.active(), "cambio hop singolo: deve azzerare");

        // Il cambio sessione azzera sempre.
        app.all_hops = true;
        app.pong.update(std::slice::from_ref(&first));
        assert!(app.pong.active());
        app.add_session();
        app.sessions[app.active].hops = vec![HopData::new(1, None)];
        app.sync_pong();
        assert!(!app.pong.active(), "cambio sessione: deve azzerare");
    }

    #[test]
    fn shine_position_moves_across_during_the_sweep() {
        assert_eq!(shine_position(0.0), 0.0);
        assert!((shine_position(SIGNATURE_SWEEP_S / 2.0) - 0.5).abs() < 1e-5);
        assert_eq!(shine_position(SIGNATURE_SWEEP_S), 1.0);
        assert_eq!(shine_position(SIGNATURE_SWEEP_S * 2.0), 1.0);
    }

    #[test]
    fn shine_stays_within_the_text_rectangle() {
        let text = egui::Rect::from_min_size(egui::pos2(100.0, 10.0), egui::vec2(160.0, 16.0));
        assert_eq!(shine_band_span(text, 0.0), None);
        assert_eq!(shine_band_span(text, 1.0), None);
        for step in 0..=20 {
            let t = step as f32 / 20.0;
            if let Some((left, right)) = shine_band_span(text, t) {
                assert!(left >= text.left(), "t={t} left={left}");
                assert!(right <= text.right(), "t={t} right={right}");
                assert!(
                    right - left <= text.width(),
                    "t={t} banda {} > testo {}",
                    right - left,
                    text.width()
                );
            }
        }
    }

    #[test]
    fn shine_is_visible_only_during_the_sweep() {
        assert!(shine_visible(0.0));
        assert!(shine_visible(SIGNATURE_SWEEP_S * 0.5));
        assert!(!shine_visible(SIGNATURE_SWEEP_S));
        assert!(!shine_visible(SIGNATURE_CYCLE_S - 0.01));
        assert!(!shine_visible(-0.1));
        assert!(!shine_visible(f32::NAN));
    }

    #[test]
    fn host_glow_phase_follows_signature_sweep() {
        assert_eq!(host_glow_phase(Duration::ZERO), 0.0);
        let mid = host_glow_phase(Duration::from_secs_f32(SIGNATURE_SWEEP_S * 0.5));
        assert!((mid - 0.5).abs() < 1e-5, "mid={mid}");
        let after = SIGNATURE_SWEEP_S + 0.1;
        assert_eq!(host_glow_phase(Duration::from_secs_f32(after)), 1.0);
        assert!(!shine_visible(after % SIGNATURE_CYCLE_S));
        assert_eq!(
            host_glow_phase(Duration::from_secs_f32(SIGNATURE_CYCLE_S)),
            0.0
        );
        let next = host_glow_phase(Duration::from_secs_f32(
            SIGNATURE_CYCLE_S + SIGNATURE_SWEEP_S * 0.5,
        ));
        assert!(next.is_finite());
        assert!((next - 0.5).abs() < 0.01, "next={next}");
    }

    #[test]
    fn host_glow_outline_is_closed_and_monotonic() {
        let rect = egui::Rect::from_min_size(egui::pos2(0.0, 0.0), egui::vec2(200.0, 24.0));
        let outline = rounded_rect_outline(rect, HOST_GLOW_RADIUS);
        assert!(outline.len() >= 12);
        let cum = cumulative_lengths(&outline);
        assert_eq!(cum.len(), outline.len() + 1);
        assert_eq!(cum[0], 0.0);
        for pair in cum.windows(2) {
            assert!(pair[1] >= pair[0]);
            assert!(pair[1].is_finite());
        }
        let total = *cum.last().unwrap();
        let expected = 2.0 * 200.0 + 2.0 * 24.0 - 8.0 * HOST_GLOW_RADIUS
            + 2.0 * std::f32::consts::PI * HOST_GLOW_RADIUS;
        assert!((total - expected).abs() < 1.0, "total={total}");
        let samples = resample_closed(&outline, HOST_GLOW_SAMPLES);
        assert_eq!(samples.len(), HOST_GLOW_SAMPLES);
        for p in samples {
            assert!(p.x >= rect.left() - 0.01 && p.x <= rect.right() + 0.01);
            assert!(p.y >= rect.top() - 0.01 && p.y <= rect.bottom() + 0.01);
        }
    }

    #[test]
    fn host_glow_trail_covers_a_visible_arc() {
        let rect = egui::Rect::from_min_size(egui::pos2(0.0, 0.0), egui::vec2(200.0, 24.0));
        let outline = rounded_rect_outline(rect.expand(2.0), HOST_GLOW_RADIUS);
        let total = *cumulative_lengths(&outline).last().unwrap();
        let trail = host_glow_trail_length(total);
        assert!(trail > total * 0.1, "trail={trail} total={total}");
        assert!(
            (0.30..=0.40).contains(&(trail / total)),
            "frazione={}",
            trail / total
        );
        assert_eq!(host_glow_trail_length(0.0), 0.0);
        assert!((host_glow_trail_length(100.0) - 60.0).abs() < 1e-4);
        assert!(behind_distance(10.0, 10.0, 100.0).abs() < 1e-5);
        assert!((behind_distance(10.0, 20.0, 100.0) - 90.0).abs() < 1e-5);
        assert!((behind_distance(20.0, 10.0, 100.0) - 10.0).abs() < 1e-5);
        assert_eq!(behind_distance(0.0, 0.0, 0.0), 0.0);
        let samples = resample_closed(&outline, HOST_GLOW_SAMPLES);
        assert!(point_on_samples(&samples, 0.0, total).is_some());
        assert!(point_on_samples(&samples, total * 0.5, total).is_some());
        assert!(point_on_samples(&samples, 0.0, 0.0).is_none());
        assert!(point_on_samples(&[], 0.0, 1.0).is_none());
    }

    #[test]
    fn host_glow_paints_in_both_themes_without_panic() {
        for (theme, shine) in [
            (Theme::Dark, SIGNATURE_SHINE_DARK),
            (Theme::Yellow, SIGNATURE_SHINE_LIGHT),
        ] {
            let colors = host_glow_colors(theme, shine);
            egui::__run_test_ui(|ui| {
                let rect =
                    egui::Rect::from_min_size(egui::pos2(10.0, 10.0), egui::vec2(200.0, 24.0));
                for phase in [0.0, 0.25, 0.5, 0.75, 1.0, f32::NAN, -1.0, 2.0] {
                    paint_host_glow(ui.painter(), rect, phase, colors);
                }
            });
        }
    }

    #[test]
    fn host_glow_active_only_for_empty_initial_host_until_edit() {
        let mut app = App::new(options());
        assert!(app.host_glow_active);
        app.update_host_glow(false);
        assert!(app.host_glow_active, "senza modifiche resta attivo");
        app.sessions[0].host = "example.com".into();
        app.update_host_glow(false);
        assert!(!app.host_glow_active, "host non vuoto spegne il bagliore");
        app.sessions[0].host.clear();
        app.update_host_glow(false);
        assert!(!app.host_glow_active, "svuotato non riattiva");

        let mut edited = App::new(options());
        edited.update_host_glow(true);
        assert!(!edited.host_glow_active, "prima modifica spegne");
        edited.sessions[0].host.clear();
        edited.update_host_glow(false);
        assert!(!edited.host_glow_active, "la modifica resta definitiva");

        let prefilled = App::new(Options {
            host: Some("example.com".into()),
            ..options()
        });
        assert!(!prefilled.host_glow_active);
        let empty_prefill = App::new(Options {
            host: Some(String::new()),
            ..options()
        });
        assert!(empty_prefill.host_glow_active);
    }

    #[test]
    fn scroll_thumb_stays_inside_the_track() {
        let (y0, h) = scroll_thumb(100.0, 1000.0, 500.0, 0.0);
        assert_eq!(y0, 0.0);
        assert!((24.0..=100.0).contains(&h));
        let (y1, _) = scroll_thumb(100.0, 1000.0, 500.0, 500.0);
        assert!((y1 - (100.0 - h)).abs() < 1e-6, "{y1}");
        // Nessun overflow: cursore a piena traccia.
        assert_eq!(scroll_thumb(100.0, 400.0, 500.0, 0.0), (0.0, 100.0));
    }

    #[test]
    fn app_and_new_sessions_start_with_all_sections_open() {
        let mut app = App::new(options());
        assert_eq!(app.sections, Sections::default());
        assert!(app.sections.hops);
        assert!(app.sections.rtt);
        assert!(app.sections.jitter);
        assert!(app.sections.bars);
        assert!(app.sections.gauges);

        app.add_session();
        assert_eq!(app.sections, Sections::default());
        assert_eq!(
            app.sections,
            Sections {
                hops: true,
                rtt: true,
                jitter: true,
                bars: true,
                gauges: true,
            }
        );
    }

    #[test]
    fn collapse_option_closes_only_the_requested_section() {
        let app = App::new(Options {
            collapse: vec![Section::Jitter],
            ..options()
        });
        assert!(!app.sections.jitter);
        assert!(app.sections.hops);
        assert!(app.sections.rtt);
        assert!(app.sections.bars);
        assert!(app.sections.gauges);
    }

    #[test]
    fn sections_start_open_and_close_independently() {
        let mut sections = Sections::default();
        assert!(sections.hops);
        assert!(sections.rtt);
        assert!(sections.jitter);
        assert!(sections.bars);
        assert!(sections.gauges);

        sections.set_open(Section::Hops, false);
        assert!(!sections.hops);
        assert!(sections.rtt);
        assert!(sections.jitter);
        assert!(sections.bars);
        assert!(sections.gauges);
    }

    #[test]
    fn window_follow_eases_towards_the_target() {
        let mut shown = 0.0;
        assert!(follow_step(&mut shown, 100.0, 0.016));
        assert!(shown > 0.0 && shown < 100.0, "{shown}");

        for _ in 0..1000 {
            if !follow_step(&mut shown, 100.0, 0.016) {
                break;
            }
        }
        assert!((shown - 100.0).abs() <= 0.001, "{shown}");
    }

    #[test]
    fn close_session_index_math_with_three_tabs() {
        let mut app = App::new(options());
        app.add_session();
        app.add_session();
        let ids: Vec<u64> = app.sessions.iter().map(|s| s.id).collect();
        assert_eq!(app.sessions.len(), 3);
        assert_eq!(app.active, 2);

        // Chiudere la prima: l'attiva scende di uno ma resta la stessa scheda.
        app.close_session(0);
        assert_eq!(app.sessions.len(), 2);
        assert_eq!(app.active, 1);
        assert_eq!(app.sessions[app.active].id, ids[2]);

        // Chiudere l'ultima mentre l'attiva è la prima: l'attiva non cambia.
        app.active = 0;
        app.close_session(1);
        assert_eq!(app.sessions.len(), 1);
        assert_eq!(app.active, 0);
        assert_eq!(app.sessions[0].id, ids[1]);

        // Chiudere l'attiva rimasta: resta una scheda nuova.
        let last = app.sessions[0].id;
        app.close_session(0);
        assert_eq!(app.sessions.len(), 1);
        assert_eq!(app.active, 0);
        assert_ne!(app.sessions[0].id, last);
    }
}
