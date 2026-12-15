//! Guscio della finestra: barra dei comandi, schede, tabella, corsie, gauge, timeline.

use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::sync::mpsc::{channel, Receiver, TryRecvError};
use std::time::{Duration, Instant};

use eframe::egui;

use crate::charts::detail::{self, DetailCache, LineMode};
use crate::charts::gauge::{self, GaugeAnim, GaugeSpec};
use crate::charts::lanes::Lanes;
use crate::charts::minimap::{self, Minimap};
use crate::charts::pong::Pong;
use crate::charts::{bars, Metric, Thresholds};
use crate::icons::{self, Icon};
use crate::model::HopData;
use crate::mask::Masker;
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

/// Raggio giallo sulla firma: una passata ogni ciclo, visibile solo durante la passata.
const SIGNATURE_CYCLE_S: f32 = 4.0;
const SIGNATURE_SWEEP_S: f32 = 0.7;
const SIGNATURE_BAND_W: f32 = 22.0;
const SIGNATURE_SHINE_DARK: egui::Color32 = egui::Color32::from_rgb(0xF5, 0xB8, 0x4B);
const SIGNATURE_SHINE_LIGHT: egui::Color32 = egui::Color32::from_rgb(0xC9, 0x8A, 0x00);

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
) -> egui::Rect {
    let (rect, _) = ui.allocate_exact_size(galley.size(), egui::Sense::hover());
    ui.painter()
        .galley_with_override_text_color(rect.min, galley.clone(), color);
    rect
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
    Archify(std::io::Result<()>),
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
    pub line_mode: LineMode,
    pub theme_anim: Option<(Palette, Palette, Instant)>,
    pub export_path: String,
    pub save_path: String,
    pub opened: Option<Instant>,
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
}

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
            line_mode: options.line_mode.unwrap_or(LineMode::Wavy),
            theme_anim: None,
            export_path: default_path("pingnoo-export.csv"),
            save_path: default_path("pingnoo-session.json"),
            opened: None,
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
        };

        let mut first = Session::new(app.next_id);
        app.next_id += 1;
        if let Some(host) = options.host {
            first.host = host;
        }
        first.selected = options.selected;
        first.interval = app.settings.interval.clone();
        first.set_alert_threshold(app.settings.alert_loss_pct);
        let host = first.host.clone();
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
        app
    }

    pub fn add_session(&mut self) {
        // Ogni nuova scheda riparte con tutte le sezioni aperte.
        self.sections = Sections::default();
        let mut session = Session::new(self.next_id);
        self.next_id += 1;
        session.interval = self.settings.interval.clone();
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
        for session in &mut self.sessions {
            session.set_alert_threshold(self.settings.alert_loss_pct);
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
        self.manual_sessions.contains(&self.sessions[self.active].id)
    }

    fn mark_manual_selection(&mut self) {
        self.manual_sessions.insert(self.sessions[self.active].id);
    }

    /// La cache del dettaglio vale per (sessione, hop): altrimenti mostra l'hop sbagliato.
    fn sync_detail_cache(&mut self) {
        let session = &self.sessions[self.active];
        let key = (session.id, session.selected);
        if self.detail_key != Some(key) {
            self.detail_key = Some(key);
            self.detail_cache = DetailCache::new();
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
                self.report_export_status(None, "operazione interrotta");
                return true;
            }
        };
        self.file_rx = None;
        let target = self.job_session.take();
        match job {
            FileJob::Csv(Ok(())) => self.report_export_status(target, "CSV esportato"),
            FileJob::Csv(Err(e)) => {
                self.report_export_status(target, &format!("export CSV fallito: {e}"))
            }
            FileJob::Saved(Ok(())) => self.report_export_status(target, "sessione salvata"),
            FileJob::Saved(Err(e)) => {
                self.report_export_status(target, &format!("salvataggio fallito: {e}"))
            }
            FileJob::Settings(Ok(())) => {}
            FileJob::Settings(Err(e)) => {
                self.set_status(target, &format!("impostazioni non salvate: {e}"))
            }
            FileJob::Archify(Ok(())) => {
                self.report_export_status(target, "percorso 3D esportato con Archify")
            }
            FileJob::Archify(Err(e)) => {
                self.report_export_status(target, &format!("export 3D fallito: {e}"))
            }
            FileJob::Loaded(Ok(saved)) => {
                let id = self.next_id;
                self.next_id += 1;
                let mut session = Session::from_saved(id, saved);
                session.set_alert_threshold(self.settings.alert_loss_pct);
                self.sessions.push(session);
                self.active = self.sessions.len() - 1;
                self.export_status = "sessione caricata".to_string();
            }
            FileJob::Loaded(Err(e)) => {
                self.report_export_status(target, &format!("caricamento fallito: {e}"))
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
            let icon = if self.settings.theme == Theme::Dark {
                Icon::Sun
            } else {
                Icon::Moon
            };
            if icons::button(ui, icon, "Cambia tema").clicked() {
                self.settings.theme = match self.settings.theme {
                    Theme::Dark => Theme::Yellow,
                    Theme::Yellow => Theme::Dark,
                };
                self.start_theme_anim();
            }
            ui.label(self.settings.theme.label());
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
            let text_rect = if credit_dark {
                egui::Frame::new()
                    .fill(egui::Color32::BLACK)
                    .inner_margin(egui::Margin::symmetric(8, 4))
                    .corner_radius(4)
                    .show(ui, |ui| paint_credit_text(ui, &galley, palette.muted))
                    .inner
            } else {
                paint_credit_text(ui, &galley, palette.muted)
            };
            if shine_now {
                if let Some(band) = shine_band_rect(text_rect, shine_position(cycle)) {
                    // Stesso galley, stessa posizione: solo i pixel delle lettere
                    // dentro la banda diventano gialli, nessun riquadro di fondo.
                    ui.painter().with_clip_rect(band).galley_with_override_text_color(
                        text_rect.min,
                        galley,
                        shine_color,
                    );
                }
            }

    }

    /// Avvia o ferma la dashboard web LAN.
    fn toggle_web(&mut self) {
        if let Some(server) = self.web.take() {
            server.stop();
            self.web_tick = None;
            self.set_status(None, "dashboard web fermata");
            return;
        }
        match web::WebServer::start(8080) {
            Ok(server) => {
                let label = web_status_text(true, web::WebServer::lan_ip(), Some(server.addr()));
                self.web = Some(server);
                self.web_tick = None;
                self.set_status(None, &label);
            }
            Err(e) => self.set_status(None, &format!("dashboard web non avviata: {e}")),
        }
    }

    fn command_bar(&mut self, ui: &mut egui::Ui, opened: Instant) {
        let palette = self.palette;
        let credit_dark = credit_on_dark(self.settings.theme);
        let shine_color = if self.settings.theme == Theme::Dark {
            SIGNATURE_SHINE_DARK
        } else {
            SIGNATURE_SHINE_LIGHT
        };
        let cycle = opened.elapsed().as_secs_f32() % SIGNATURE_CYCLE_S;
        let shine_now = shine_visible(cycle);
        if shine_now {
            ui.ctx().request_repaint_after(Duration::from_millis(16));
        } else {
            let wait = (SIGNATURE_CYCLE_S - cycle).max(0.01);
            ui.ctx().request_repaint_after(Duration::from_secs_f32(wait));
        }
        ui.horizontal_wrapped(|ui| {
            ui.label(egui::RichText::new("pingnoo-renew").strong().size(20.0));
            ui.label("Host");
            let host_response = ui.add(
                egui::TextEdit::singleline(&mut self.session_mut().host).desired_width(200.0),
            );
            ui.label("Intervallo");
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
            let tooltip = if running { "Pausa" } else { "Avvia" };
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

            let response = icons::button(ui, Icon::Mask, "Maschera host");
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

            if icons::button(ui, Icon::Export, "Esporta").clicked() {
                self.show_export = !self.show_export;
            }
            if icons::button(ui, Icon::Settings, "Impostazioni").clicked() {
                self.open_settings();
            }
            let online = self.web.is_some();
            let web_addr = self.web.as_ref().map(web::WebServer::addr);
            let label = web_status_text(online, if online { web::WebServer::lan_ip() } else { None }, web_addr);
            let color = if online { palette.ok } else { palette.bad };
            if ui
                .add(egui::Button::new(egui::RichText::new(label).color(color)))
                .on_hover_text("Dashboard web sulla LAN")
                .clicked()
            {
                self.toggle_web();
            }
            if ui
                .button("Esporta 3D")
                .on_hover_text("Esporta la rotta in Archify")
                .clicked()
            {
                self.export_archify();
            }

            ui.add_space(6.0);
            self.theme_credit(ui, palette, credit_dark, shine_now, cycle, shine_color);
        });

        ui.horizontal_wrapped(|ui| {
            let session = self.session();
            let readonly = if session.readonly {
                " · sola lettura"
            } else {
                ""
            };
            ui.label(format!("{}{readonly}", session.status));
        });
    }

    fn tabs(&mut self, ui: &mut egui::Ui) {
        let names: Vec<String> = self
            .sessions
            .iter()
            .enumerate()
            .map(|(i, s)| {
                if s.host.is_empty() {
                    format!("sessione {}", i + 1)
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
                    .layout_no_wrap(
                        name.clone(),
                        egui::FontId::proportional(15.0),
                        palette.text,
                    )
                    .size()
                    .x;
                // La "×" sta dentro la pillola, ma lo spazio è riservato sempre.
                let (rect, response) = ui.allocate_exact_size(
                    egui::vec2(text_w + 32.0, 24.0),
                    egui::Sense::click(),
                );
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
                .on_hover_text("Nuova sessione")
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
        // Righe compatte: il Grid legge la spaziatura prima del contenuto.
        ui.spacing_mut().item_spacing.y = 2.0;
        ui.spacing_mut().button_padding = egui::vec2(4.0, 0.0);
        ui.spacing_mut().interact_size.y = 16.0;
        ui.horizontal(|ui| {
            ui.label("Cerca");
            ui.add(
                egui::TextEdit::singleline(&mut self.session_mut().search)
                    .desired_width(220.0)
                    .hint_text("ttl, indirizzo o hostname"),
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
                        for name in [
                            "TTL",
                            "Indirizzo",
                            "Hostname",
                            "Loss %",
                            "Ultimo",
                            "Min",
                            "Medio",
                            "Max",
                            "Jitter",
                        ] {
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
                                row_rect = Some(row_rect.map_or(response.rect, |r| {
                                    r.union(response.rect)
                                }));
                            }
                            ui.end_row();
                            let Some(rect) = row_rect else { continue };
                            let highlight =
                                row_highlight(selected == *idx, Some(*ttl) == alert_ttl);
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
                                ui.painter().rect_filled(full, 2.0, tint.gamma_multiply(alpha));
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
        section_header(ui, &palette, "Hop", &mut self.sections.hops);
        if !self.sections.hops {
            return;
        }
        let width = ui.available_width().max(1.0);
        let table_rows = self.hop_rows();
        let natural_w = hop_table_natural_width(ui, &table_rows);
        let (table_w, panel_w) = hop_columns(width, natural_w);
        let body_h = (table_rows.len() as f32 * 23.0 + 56.0).clamp(140.0, 270.0);
        let top = ui.cursor().min;

        // Hop passati al pannello (tutti o solo il selezionato) e loro etichette.
        let selected = self.sessions[self.active].selected;
        let slice = pong_hops(
            self.all_hops,
            &self.sessions[self.active].hops,
            selected,
        );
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
            ui.label("Tutti gli hop");
            ui.label(
                egui::RichText::new(
                    "Le palline sono le sonde ping: il colore indica la latenza (verde bassa, gialla media, rossa alta); a destra i trattini sono gli IP, a sinistra il mio host.",
                )
                .small()
                .color(palette.muted),
            );
        });
        if has_samples {
            self.pong.draw(&mut panel_ui, &palette, &th, &labels);
        } else {
            panel_ui.allocate_ui_with_layout(
                panel_ui.available_size(),
                egui::Layout::centered_and_justified(egui::Direction::TopDown),
                |ui| {
                    ui.label("Seleziona un hop con risposte");
                },
            );
        }
    }

    fn discovery_bar(&mut self, ui: &mut egui::Ui) {
        let Some(progress) = self.session().discovery else {
            return;
        };
        let done = if progress.max_hops == 0 {
            0.0
        } else {
            (f32::from(progress.current_ttl) / f32::from(progress.max_hops)).clamp(0.0, 1.0)
        };
        ui.label(format!(
            "Scoperta del percorso: hop {} di {} · {} hop trovati",
            progress.current_ttl, progress.max_hops, progress.found
        ));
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
        let fade = self
            .tab_fade
            .map_or(1.0, |(_, started)| fade_opacity(started.elapsed(), TAB_FADE));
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

            section_header(ui, &palette, "Latenza per hop", &mut sections.rtt);
            if sections.rtt {
                legend(ui, &palette, th.rtt_warn, th.rtt_bad, None);
                let cols = ((ui.available_width() / 4.0).round() as usize).clamp(50, 600);
                lanes.update(&session.hops, view, cols, version, *settings_gen);
                let hover = ui
                    .allocate_ui_with_layout(
                        egui::vec2(ui.available_width(), heights[1]),
                        egui::Layout::top_down(egui::Align::Min),
                        |ui| {
                            lanes.draw(
                                ui,
                                &palette,
                                &th,
                                &labels,
                                session.selected,
                                &mut sel,
                                started,
                            )
                        },
                    )
                    .inner;
                if let Some(hover) = hover {
                    hover_tooltip(ui, &hover.text);
                }
            }

            section_header(ui, &palette, "Jitter per hop", &mut sections.jitter);
            if sections.jitter {
                legend(ui, &palette, th.jitter_warn, th.jitter_bad, None);
                let cols = ((ui.available_width() / 4.0).round() as usize).clamp(50, 600);
                jitter_lanes.update(&session.hops, view, cols, version, *settings_gen);
                let hover = ui
                    .allocate_ui_with_layout(
                        egui::vec2(ui.available_width(), heights[2]),
                        egui::Layout::top_down(egui::Align::Min),
                        |ui| {
                            jitter_lanes.draw(
                                ui,
                                &palette,
                                &th,
                                &labels,
                                session.selected,
                                &mut sel,
                                started,
                            )
                        },
                    )
                    .inner;
                if let Some(hover) = hover {
                    hover_tooltip(ui, &hover.text);
                }
            }

            section_header(ui, &palette, "Barre RTT per hop", &mut sections.bars);
            if sections.bars {
                ui.allocate_ui_with_layout(
                    egui::vec2(ui.available_width(), heights[3]),
                    egui::Layout::top_down(egui::Align::Min),
                    |ui| {
                        bars::draw(
                            ui,
                            &session.hops,
                            &palette,
                            &th,
                            &labels,
                            sel,
                            &mut sel,
                        );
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
        section_header(
            ui,
            &palette,
            "Gauge e linea di dettaglio",
            &mut self.sections.gauges,
        );
        if !self.sections.gauges {
            return;
        }
        let content_h = bottom_band_height(viewport_height);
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
                let gauges_height = content_h.min(GAUGE_SIDE);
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

    /// Avvia fuori dalla UI l'export della rotta in Archify.
    fn export_archify(&mut self) {
        let Some(script) = archify_script() else {
            self.set_status(None, "Archify non trovato");
            return;
        };
        let labels = self.hop_labels();
        let json = archify_route_json(&self.sessions[self.active].hops, &labels);
        let Ok(json_text) = serde_json::to_string_pretty(&json) else {
            self.set_status(None, "export 3D fallito: JSON non serializzabile");
            return;
        };
        let stamp = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |d| d.as_millis());
        let json_path = std::path::PathBuf::from(format!(
            "/tmp/opencode/pingnoo-route-{stamp}.json"
        ));
        let html_path = json_path.with_extension("html");
        self.set_status(None, "export 3D in corso…");
        self.spawn_job(move || {
            let result = (|| -> std::io::Result<()> {
                std::fs::create_dir_all("/tmp/opencode")?;
                std::fs::write(&json_path, json_text)?;
                let status = std::process::Command::new("node")
                    .arg(&script)
                    .arg("deliver")
                    .arg("architecture")
                    .arg(&json_path)
                    .arg(&html_path)
                    .arg("--open")
                    .status()?;
                if !status.success() {
                    return Err(std::io::Error::other(format!("Archify: {status}")));
                }
                Ok(())
            })();
            FileJob::Archify(result)
        });
    }

    /// Linea di dettaglio dell'hop selezionato, con il selettore della modalità.
    fn detail_panel(&mut self, ui: &mut egui::Ui, band_height: f32) {
        ui.horizontal(|ui| {
            ui.label("Linea di dettaglio");
            ui.selectable_value(&mut self.line_mode, LineMode::Wavy, "Ondulata");
            ui.selectable_value(&mut self.line_mode, LineMode::Corners, "Spigoli");
        });
        let palette = self.palette;
        let session = &self.sessions[self.active];
        let view = session.window();
        let hop = session.hops.get(session.selected);
        match hop {
            Some(hop) if !hop.samples.is_empty() => detail::draw(
                ui,
                hop,
                view,
                self.line_mode,
                &palette,
                (band_height - 70.0).max(60.0),
                &mut self.detail_cache,
            ),
            _ => {
                let size = ui.available_size();
                ui.allocate_ui_with_layout(
                    size,
                    egui::Layout::centered_and_justified(egui::Direction::TopDown),
                    |ui| {
                        ui.vertical_centered(|ui| {
                            ui.label("Nessun dato per questo hop");
                            ui.label(
                                egui::RichText::new(
                                    "Seleziona un hop con risposte nella tabella o nelle corsie",
                                )
                                .small(),
                            );
                        });
                    },
                );
            }
        }
    }

    fn timeline(&mut self, ui: &mut egui::Ui, dt: f32) {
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
                ui.label("nessun dato");
                return;
            };
            let mut end = session.window().1;
            let slider = egui::Slider::new(&mut end, lo..=hi)
                .show_value(false)
                .text("fine finestra (s)");
            if ui.add(slider).changed() {
                session.set_view(end);
            }
            if ui
                .button(egui::RichText::new("◀").monospace())
                .on_hover_text("Indietro di 300 s")
                .clicked()
            {
                session.step_view(-VIEW_STEP_S);
            }
            if ui
                .button(egui::RichText::new("▶").monospace())
                .on_hover_text("Avanti di 300 s")
                .clicked()
            {
                session.step_view(VIEW_STEP_S);
            }
            if ui
                .button("Live")
                .on_hover_text("Torna in tempo reale")
                .clicked()
            {
                session.go_live();
            }
        });

        let Some((lo, hi)) = range else {
            return;
        };
        let cols = ((ui.available_width() / 4.0).round() as usize).clamp(50, 600);
        minimap.update(&session.hops, (lo, hi), cols, session.version, *settings_gen);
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
            },
            GaugeSpec {
                label: "RTT medio",
                unit: "ms",
                min: 0.0,
                max: rtt_max,
                warn: th.rtt_warn,
                bad: th.rtt_bad,
                decimals: 1,
            },
            GaugeSpec {
                label: "Jitter",
                unit: "ms",
                min: 0.0,
                max: jitter_max,
                warn: th.jitter_warn,
                bad: th.jitter_bad,
                decimals: 1,
            },
        ];
        let moving = [
            self.gauges[0].step_scaled(loss, dt, specs[0].max - specs[0].min),
            self.gauges[1].step_scaled(rtt, dt, specs[1].max - specs[1].min),
            self.gauges[2].step_scaled(jitter, dt, specs[2].max - specs[2].min),
        ];
        self.gauges_moving = moving.iter().any(|m| *m);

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
    }

    fn settings_window(&mut self, ctx: &egui::Context) {
        if !self.show_settings {
            return;
        }
        let invalid: Vec<String> = self.masker.invalid().to_vec();
        let draft = &mut self.settings_draft;
        let mut apply = false;
        let mut cancel = false;
        let response = egui::Modal::new(egui::Id::unique("settings-modal")).show(ctx, |ui| {
            ui.set_width(440.0);
            ui.heading("Impostazioni");
            egui::ScrollArea::vertical().max_height(600.0).show(ui, |ui| {
                egui::Grid::new("settings-grid")
                    .num_columns(2)
                    .show(ui, |ui| {
                        ui.label("Tema");
                        egui::ComboBox::from_id_salt("theme")
                            .selected_text(draft.theme.label())
                            .show_ui(ui, |ui| {
                                ui.selectable_value(
                                    &mut draft.theme,
                                    Theme::Dark,
                                    Theme::Dark.label(),
                                );
                                ui.selectable_value(
                                    &mut draft.theme,
                                    Theme::Yellow,
                                    Theme::Yellow.label(),
                                );
                            });
                        ui.end_row();

                        ui.label("Scala dell'interfaccia");
                        ui.add(
                            egui::Slider::new(&mut draft.ui_scale, 1.0..=2.0).step_by(0.05),
                        );
                        ui.end_row();

                        ui.label("Intervallo");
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
                            ("Soglia alert (%)", &mut draft.alert_loss_pct),
                        ] {
                            ui.label(label);
                            ui.add(egui::DragValue::new(value).speed(0.5).range(0.0..=f64::MAX));
                            ui.end_row();
                        }
                    });

                ui.separator();
                ui.horizontal(|ui| {
                    ui.checkbox(&mut draft.mask_enabled, "Maschera host");
                    help_marker(
                        ui,
                        "Accende il mascheramento su tabella, grafici, report, CSV e appunti. Con la maschera accesa, gli host e gli indirizzi che corrispondono alle regex qui sotto vengono sostituiti da ***. Usala quando devi condividere, stampare o esportare i risultati. Se è spenta, l'IP pubblico qui sotto non ha effetto.",
                    );
                });
                ui.horizontal(|ui| {
                    ui.checkbox(&mut draft.hide_public_ip, "Oscura IP pubblici");
                    help_marker(
                        ui,
                        "Con la maschera accesa, sostituisce da *** anche gli indirizzi IP pubblici del percorso. Restano visibili gli indirizzi di rete locale, di loopback e link-local. Usala quando non vuoi mostrare a terzi gli IP pubblici; se ti basta nascondere solo alcuni host, lasciala spenta e usa le regex.",
                    );
                });
                ui.add_space(4.0);
                ui.label(
                    egui::RichText::new(
                        "Le due opzioni funzionano insieme: la maschera accende il filtro, l'IP pubblico decide se nascondere anche gli indirizzi pubblici. Con la maschera spenta nessun dato viene mascherato.",
                    )
                    .small(),
                );
                ui.label("Regex da mascherare (una per riga)");
                ui.add(
                    egui::TextEdit::multiline(&mut self.regex_text)
                        .desired_rows(4)
                        .desired_width(f32::INFINITY),
                );
                if !invalid.is_empty() {
                    ui.colored_label(
                        egui::Color32::from_rgb(0xFF, 0x5C, 0x5C),
                        format!("Regex non valide: {}", invalid.join(", ")),
                    );
                }
            });

            ui.separator();
            ui.horizontal(|ui| {
                apply = ui.button("Applica").clicked();
                cancel = ui.button("Annulla").clicked();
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
        let mut open = true;
        let mut actions = [false; 4];
        // Un job per volta: niente secondo job che perderebbe l'esito del primo.
        let busy = self.export_busy();
        egui::Window::new("Esporta")
            .open(&mut open)
            .resizable(false)
            .show(ctx, |ui| {
                ui.label("Percorso del file");
                ui.add(
                    egui::TextEdit::singleline(&mut self.export_path).desired_width(360.0),
                );
                ui.horizontal(|ui| {
                    actions[0] =
                        ui.add_enabled(!busy, egui::Button::new("Esporta CSV")).clicked();
                    actions[1] =
                        ui.add_enabled(!busy, egui::Button::new("Copia report")).clicked();
                });
                ui.separator();
                ui.label("Sessione (JSON)");
                ui.add(egui::TextEdit::singleline(&mut self.save_path).desired_width(360.0));
                ui.horizontal(|ui| {
                    actions[2] =
                        ui.add_enabled(!busy, egui::Button::new("Salva sessione")).clicked();
                    actions[3] =
                        ui.add_enabled(!busy, egui::Button::new("Carica sessione")).clicked();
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
                self.report_export_status(None, "percorso CSV vuoto: indica un file");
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
            match copy_report_to_clipboard(ctx, &text) {
                Ok(()) => self.report_export_status(None, "report copiato negli appunti"),
                Err(e) => self.report_export_status(None, &format!("copia report fallita: {e}")),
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

        if let Some(delay) = self.exit_after {
            if opened.elapsed() >= delay {
                ctx.send_viewport_cmd(egui::ViewportCommand::Close);
            }
        }

        let running = self.sessions.iter().any(|s| s.running);
        let discovering = self
            .discovery_after
            .is_some_and(|d| opened.elapsed() < d);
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

/// Ingombro del separatore fra gauge e linea di dettaglio.
const SEPARATOR_W: f32 = 10.0;

/// Sotto questa larghezza il dettaglio non ci sta accanto ai gauge.
const MIN_DETAIL_W: f32 = 180.0;

/// Larghezza fissa per tre gauge affiancati alla loro dimensione massima (180 px).
fn gauges_width() -> f32 {
    3.0 * GAUGE_SIDE + 2.0 * GAUGE_GAP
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

/// Larghezza naturale delle colonne della tabella hop (intestazioni + celle).
fn hop_table_natural_width(ui: &egui::Ui, rows: &[(usize, u16, [String; 9])]) -> f32 {
    const HEADERS: [&str; 9] = [
        "TTL",
        "Indirizzo",
        "Hostname",
        "Loss %",
        "Ultimo",
        "Min",
        "Medio",
        "Max",
        "Jitter",
    ];
    let mono = egui::FontId::monospace(15.0);
    let prop = egui::FontId::proportional(15.0);
    let mut widths = [0.0_f32; 9];
    ui.ctx().fonts_mut(|fonts| {
        for (i, header) in HEADERS.iter().enumerate() {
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
    let spacing = ui.spacing().item_spacing.x * (HEADERS.len() as f32 - 1.0);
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

/// Script Archify se `node` e il file esistono.
fn archify_script() -> Option<std::path::PathBuf> {
    let home = std::env::var_os("HOME")?;
    let script = std::path::PathBuf::from(home).join(".agents/skills/archify/bin/archify.mjs");
    if !script.is_file() {
        return None;
    }
    let node_ok = std::process::Command::new("node")
        .arg("--version")
        .output()
        .is_ok_and(|out| out.status.success());
    node_ok.then_some(script)
}

/// JSON Archify minimo della rotta: «il mio host» → hop con indirizzo, RTT in ms.
fn archify_route_json(hops: &[HopData], labels: &[String]) -> serde_json::Value {
    use serde_json::json;

    let mut components = vec![json!({
        "id": "noi",
        "type": "frontend",
        "label": "il mio host",
        "pos": [40, 160],
        "size": [140, 70]
    })];
    let mut connections = Vec::new();
    let mut previous = "noi".to_string();
    let mut index = 0usize;
    for (i, hop) in hops.iter().enumerate() {
        if hop.addr.is_none() {
            continue;
        }
        let id = format!("hop-{}", hop.ttl);
        let label = labels
            .get(i)
            .cloned()
            .unwrap_or_else(|| hop.ttl.to_string());
        let rtt = if hop.last >= 0.0 {
            format!("{} ms", crate::charts::fmt_ms(hop.last * 1000.0))
        } else {
            "-".to_string()
        };
        components.push(json!({
            "id": id,
            "type": "backend",
            "label": label,
            "sublabel": format!("RTT {rtt}"),
            "pos": [220 + index * 190, 160],
            "size": [160, 70]
        }));
        connections.push(json!({
            "from": previous,
            "to": id,
            "label": format!("RTT {rtt}")
        }));
        previous = id;
        index += 1;
    }
    json!({
        "schema_version": 1,
        "diagram_type": "architecture",
        "meta": {
            "title": "Percorso di rete",
            "locale": "en",
            "output": "percorso-3d.html"
        },
        "components": components,
        "connections": connections
    })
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
    let (loss_pct, rtt_avg_ms, jitter_ms) = session.target().map_or(
        (-1.0, -1.0, -1.0),
        |hop| (hop.packet_loss(), hop.avg * 1000.0, hop.jitter * 1000.0),
    );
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
        hops,
        loss_pct,
        rtt_avg_ms,
        jitter_ms,
        samples,
        selected,
    }
}

/// Copia il report negli appunti di sistema; `ctx.copy_text` resta il fallback interno.
fn copy_report_to_clipboard(ctx: &egui::Context, text: &str) -> Result<(), String> {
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
        "nessuno strumento clipboard disponibile".to_string()
    } else {
        errors.join("; ")
    })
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

fn section_header(ui: &mut egui::Ui, palette: &Palette, title: &str, open: &mut bool) {
    let width = ui.available_width().max(1.0);
    let (rect, response) =
        ui.allocate_exact_size(egui::vec2(width, SECTION_HEADER_H), egui::Sense::click());
    if response.hovered() {
        ui.painter()
            .rect_filled(rect, 3.0, palette.elevated.gamma_multiply(0.6));
    }
    let title_galley = ui.painter().layout_no_wrap(
        title.to_owned(),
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
            desc.to_owned(),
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

fn legend(ui: &mut egui::Ui, palette: &Palette, warn: f64, bad: f64, title: Option<&str>) {
    let labels = legend_labels(warn, bad);
    ui.horizontal(|ui| {
        swatch(ui, palette.ok, &labels[0]);
        swatch(ui, palette.warn, &labels[1]);
        swatch(ui, palette.bad, &labels[2]);
        lost_swatch(ui, palette.lost, "pacchetto perso");
        if let Some(title) = title {
            ui.with_layout(
                egui::Layout::right_to_left(egui::Align::Center),
                |ui| {
                    ui.label(egui::RichText::new(title).strong());
                },
            );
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
    fn credit_text_is_english_and_italic() {
        assert_eq!(CREDIT, "written by reverseloop-dev");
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
        assert_eq!(
            closed[1] + closed[2] + closed[3],
            3.0 * SECTION_HEADER_H
        );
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
        assert!(app.sessions[0].status.contains("fallito"), "{}", app.sessions[0].status);
        assert!(app.export_status.contains("fallito"), "{}", app.export_status);
    }

    #[test]
    fn web_snapshot_converts_hops_to_ms_and_gauges() {
        use std::net::Ipv4Addr;
        use crate::model::HopData;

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
    fn archify_export_action_is_still_callable() {
        let _export: fn(&mut App) = App::export_archify;
        let json = archify_route_json(&[], &[]);
        assert_eq!(json["diagram_type"], "architecture");
    }

    #[test]
    fn archify_json_has_route_nodes_and_rtt_ms() {
        use std::net::Ipv4Addr;
        use crate::model::HopData;

        let mut answered = HopData::new(1, Some(Ipv4Addr::new(192, 168, 1, 1)));
        answered.record(1.0, Some(0.0125));
        let silent = HopData::new(2, None);
        let mut dest = HopData::new(3, Some(Ipv4Addr::new(1, 1, 1, 1)));
        dest.record(1.0, Some(0.025));
        let hops = [answered, silent, dest];
        let labels = vec![
            "1 · 192.168.1.1".to_string(),
            "2 · -".to_string(),
            "3 · 1.1.1.1".to_string(),
        ];
        let json = archify_route_json(&hops, &labels);
        assert_eq!(json["schema_version"], 1);
        assert_eq!(json["diagram_type"], "architecture");
        let components = json["components"].as_array().unwrap();
        assert_eq!(components.len(), 3, "{json}");
        assert_eq!(components[0]["id"], "noi");
        assert_eq!(components[0]["label"], "il mio host");
        assert_eq!(components[1]["id"], "hop-1");
        assert_eq!(components[1]["label"], "1 · 192.168.1.1");
        assert!(components[1]["sublabel"].as_str().unwrap().contains("12.5 ms"));
        assert_eq!(components[2]["id"], "hop-3");
        let connections = json["connections"].as_array().unwrap();
        assert_eq!(connections.len(), 2);
        assert_eq!(connections[0]["from"], "noi");
        assert_eq!(connections[0]["to"], "hop-1");
        assert!(connections[0]["label"].as_str().unwrap().contains("12.5 ms"));
        assert_eq!(connections[1]["to"], "hop-3");
        assert!(connections[1]["label"].as_str().unwrap().contains("25.0 ms"));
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
        assert_eq!(app.sections, Sections {
            hops: true,
            rtt: true,
            jitter: true,
            bars: true,
            gauges: true,
        });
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
