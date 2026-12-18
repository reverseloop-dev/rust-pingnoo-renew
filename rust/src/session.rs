//! Sessione di analisi: engine, hop, timeline e salvataggio su file.

use std::collections::{HashSet, VecDeque};
use std::fmt::Write;
use std::io;
use std::net::Ipv4Addr;
use std::path::Path;
use std::sync::mpsc::{channel, Receiver, RecvTimeoutError, Sender, TryRecvError};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};

use crate::dns::DnsResolver;
use crate::engine::{resolve, Command, Engine, Event};
use crate::i18n::Lang;
use crate::model::{parse_interval, HopData, PingResult, ResultCode, Sample, MAX_SAMPLES};
use crate::probe::SocketProbe;
use crate::probes::{
    dns_probe, dns_resolver, http_probe, mtu_probe, spawn_extra, ExtraSample, ProbeKind,
    ProbeSeries,
};

/// Width of the plotted history, in seconds.
pub const WINDOW_S: f64 = 600.0;

/// Routes one probe result to the hop with the same TTL, if any.
/// Like the original, only `NoReply` counts as a timeout: routers answer with
/// `TimeExceeded` and a valid round-trip time.
pub fn record_result(hops: &mut [HopData], r: &PingResult, t: f64) {
    let Some(hop) = hops.iter_mut().find(|h| h.ttl == r.ttl) else {
        return;
    };
    hop.record(t, (r.code != ResultCode::NoReply).then_some(r.rtt));
}

/// Traceroute in corso: il TTL appena sondato e gli hop che hanno risposto.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DiscoveryProgress {
    pub current_ttl: u16,
    pub found: usize,
    pub max_hops: u16,
}

fn now_epoch() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_secs())
}

/// Substring match ignoring ASCII case. `needle` must already be lowercase.
// shortcut: solo ASCII case-insensitive; i nomi non-ASCII si trovano solo al caso esatto.
fn contains_ignore_case(haystack: &str, needle: &str) -> bool {
    let (h, n) = (haystack.as_bytes(), needle.as_bytes());
    n.is_empty() || (n.len() <= h.len() && h.windows(n.len()).any(|w| w.eq_ignore_ascii_case(n)))
}

/// Etichetta della sessione attiva: host, hop e vista della timeline.
pub struct Session {
    pub id: u64,
    pub host: String,
    pub interval: String,
    pub status: String,
    /// Lingua dei messaggi di stato generati dalla sessione.
    pub lang: Lang,
    pub running: bool,
    pub readonly: bool,
    pub hops: Vec<HopData>,
    pub selected: usize,
    pub search: String,
    pub view_end: Option<f64>,
    pub alert: bool,
    pub alert_loss_pct: f64,
    pub discovery: Option<DiscoveryProgress>,
    pub version: u64,
    pub started_epoch: Option<u64>,
    engine: Option<Engine>,
    start: Option<Instant>,
    resolve_rx: Option<Receiver<io::Result<Ipv4Addr>>>,
    dns: Option<DnsResolver>,
    /// Indirizzi per cui il reverse DNS è già stato chiesto: una volta per indirizzo.
    dns_requested: HashSet<Ipv4Addr>,
    pub extras: Vec<ProbeSeries>,
    pub http_url: String,
    pub dns_probe: bool,
    extra_rx: Option<Receiver<ExtraSample>>,
    extra_stops: Vec<Sender<()>>,
    /// PMTU stimata verso la destinazione.
    pub path_mtu: Option<u16>,
    mtu_rx: Option<Receiver<Option<u16>>>,
    mtu_stop: Option<Sender<()>>,
}

impl Session {
    pub fn new(id: u64) -> Self {
        Self {
            id,
            host: String::new(),
            interval: "2.5s".to_string(),
            status: String::new(),
            lang: Lang::It,
            running: false,
            readonly: false,
            hops: Vec::new(),
            selected: 0,
            search: String::new(),
            view_end: None,
            alert: false,
            alert_loss_pct: 5.0,
            discovery: None,
            // Unique per session: the lanes/minimap caches are keyed on it and shared between tabs.
            version: id.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1,
            started_epoch: None,
            engine: None,
            start: None,
            resolve_rx: None,
            dns: None,
            dns_requested: HashSet::new(),
            extras: Vec::new(),
            http_url: String::new(),
            dns_probe: false,
            extra_rx: None,
            extra_stops: Vec::new(),
            path_mtu: None,
            mtu_rx: None,
            mtu_stop: None,
        }
    }

    /// Cambia lingua e adatta gli stati noti già mostrati.
    pub fn set_lang(&mut self, lang: Lang) {
        if self.lang == lang {
            return;
        }
        self.lang = lang;
        self.status = translate_status(&self.status, lang);
    }

    pub fn set_alert_threshold(&mut self, pct: f64) {
        self.alert_loss_pct = pct;
    }

    /// Aggiorna le sonde e le riavvia se sono già attive.
    pub fn set_probe_config(&mut self, http_url: String, dns_probe: bool) {
        self.http_url = http_url;
        self.dns_probe = dns_probe;
        if self.running && self.discovery.is_none() {
            self.start_extras();
        }
    }

    /// Parse, socket, engine, resolve: un errore finisce in `status` e non avvia nulla.
    pub fn start(&mut self) {
        if self.readonly {
            self.status = self.lang.tr("sessione caricata: sola lettura").to_string();
            self.running = false;
            return;
        }
        self.stop_extras();
        self.stop_mtu();
        self.path_mtu = None;
        let interval = match parse_interval(&self.interval) {
            Ok(interval) => interval,
            Err(e) => {
                self.status = e;
                return;
            }
        };
        let probe = match SocketProbe::new() {
            Ok(probe) => probe,
            Err(e) => {
                self.status = if self.lang.is_it() {
                    format!(
                        "socket ICMP non disponibile ({e}): serve net.ipv4.ping_group_range che copra l'utente; il fallback con socket raw non è implementato"
                    )
                } else {
                    format!(
                        "ICMP socket unavailable ({e}): net.ipv4.ping_group_range must cover the user; raw socket fallback is not implemented"
                    )
                };
                return;
            }
        };

        // Replacing the engine drops the previous command channel, which ends its worker.
        self.engine = Some(Engine::spawn(probe, interval, Duration::from_secs(1)));
        self.running = true;
        self.status = if self.lang.is_it() {
            format!("risoluzione di {}…", self.host)
        } else {
            format!("resolving {}…", self.host)
        };
        self.dns.get_or_insert_with(DnsResolver::spawn_default);
        self.started_epoch.get_or_insert_with(now_epoch);

        let host = self.host.clone();
        let (tx, rx) = channel();
        self.resolve_rx = Some(rx);
        std::thread::spawn(move || {
            let _ = tx.send(resolve(&host));
        });
    }

    pub fn stop(&mut self) {
        self.send(Command::Stop);
        // A resolve still in flight would otherwise start a fresh discovery.
        self.resolve_rx = None;
        // The worker drops the discovery without `DiscoveryDone`: clear it here.
        self.discovery = None;
        self.stop_extras();
        self.stop_mtu();
        self.running = false;
        self.status = self.lang.tr("fermo").to_string();
    }

    fn send(&self, cmd: Command) {
        if let Some(engine) = &self.engine {
            let _ = engine.send(cmd);
        }
    }

    pub fn elapsed(&self) -> f64 {
        self.start.map_or(0.0, |s| s.elapsed().as_secs_f64())
    }

    /// First and last sample instant. Samples are appended in time order, so each hop
    /// only needs its ends: the cost is O(hops), not O(samples).
    pub fn range(&self) -> Option<(f64, f64)> {
        let mut first = f64::INFINITY;
        let mut last = f64::NEG_INFINITY;
        for hop in &self.hops {
            if let Some(sample) = hop.samples.front() {
                first = first.min(sample.t);
            }
            if let Some(sample) = hop.samples.back() {
                last = last.max(sample.t);
            }
        }
        (first <= last).then_some((first, last))
    }

    pub fn window(&self) -> (f64, f64) {
        let Some((lo, hi)) = self.range() else {
            return (0.0, 0.0);
        };
        // A loaded session has no clock: "live" means the last saved sample.
        let live = if self.readonly { hi } else { self.elapsed() };
        let end = self.view_end.unwrap_or(live).clamp(lo, hi);
        (end - WINDOW_S, end)
    }

    pub fn set_view(&mut self, end: f64) {
        self.view_end = Some(end);
    }

    pub fn step_view(&mut self, delta: f64) {
        self.view_end = Some(self.window().1 + delta);
    }

    pub fn go_live(&mut self) {
        self.view_end = None;
    }

    /// Ultimo hop con un indirizzo: la destinazione dell'analisi.
    pub fn target(&self) -> Option<&HopData> {
        self.hops.iter().rev().find(|h| h.addr.is_some())
    }

    fn target_alert(&self) -> bool {
        self.target()
            .is_some_and(|h| h.packet_loss() > self.alert_loss_pct)
    }

    /// Indici degli hop il cui TTL, indirizzo o hostname contiene `search`.
    pub fn visible(&self) -> Vec<usize> {
        let needle = self.search.to_lowercase();
        let mut text = String::new();
        let mut visible = Vec::new();
        for (i, hop) in self.hops.iter().enumerate() {
            if needle.is_empty() {
                visible.push(i);
                continue;
            }
            text.clear();
            let _ = write!(text, "{}", hop.ttl);
            let mut hit = contains_ignore_case(&text, &needle);
            if !hit {
                if let Some(addr) = hop.addr {
                    text.clear();
                    let _ = write!(text, "{addr}");
                    hit = contains_ignore_case(&text, &needle);
                }
            }
            if !hit {
                hit = hop
                    .hostname
                    .as_deref()
                    .is_some_and(|n| contains_ignore_case(n, &needle));
            }
            if hit {
                visible.push(i);
            }
        }
        visible
    }

    /// Drena engine, risoluzione e reverse DNS; `true` se qualcosa è cambiato.
    pub fn poll(&mut self) -> bool {
        let mut changed = false;

        let mut events = Vec::new();
        if let Some(engine) = &self.engine {
            while let Ok(event) = engine.rx.try_recv() {
                events.push(event);
            }
        }
        if !events.is_empty() {
            changed = true;
        }
        for event in events {
            self.on_event(event);
        }

        changed |= self.poll_resolve();
        changed |= self.poll_dns();
        changed |= self.poll_extras();
        changed |= self.poll_mtu();

        let alert = self.target_alert();
        if alert != self.alert {
            self.alert = alert;
            changed = true;
        }
        changed
    }

    fn poll_resolve(&mut self) -> bool {
        let Some(rx) = &self.resolve_rx else {
            return false;
        };
        let received = match rx.try_recv() {
            Ok(result) => result,
            Err(TryRecvError::Empty) => return false,
            Err(TryRecvError::Disconnected) => return false,
        };
        self.resolve_rx = None;
        match received {
            Ok(addr) => self.discover(addr),
            Err(e) => {
                self.running = false;
                self.status = if self.lang.is_it() {
                    format!("risoluzione fallita: {e}")
                } else {
                    format!("resolution failed: {e}")
                };
            }
        }
        true
    }

    fn poll_extras(&mut self) -> bool {
        let Some(rx) = &self.extra_rx else {
            return false;
        };
        let mut samples = Vec::new();
        while let Ok(sample) = rx.try_recv() {
            samples.push(sample);
        }
        let mut changed = false;
        for sample in samples {
            if let Some(series) = self.extras.iter_mut().find(|e| e.kind == sample.kind) {
                series.data.record(sample.t, sample.rtt);
                changed = true;
            }
        }
        if changed {
            self.version += 1;
        }
        changed
    }

    fn poll_mtu(&mut self) -> bool {
        let Some(rx) = &self.mtu_rx else {
            return false;
        };
        let mut changed = false;
        while let Ok(sample) = rx.try_recv() {
            // un timeout transitorio non cancella l'ultima MTU misurata; si azzera a start/discover
            if let Some(mtu) = sample {
                self.path_mtu = Some(mtu);
                changed = true;
            }
        }
        changed
    }

    fn stop_mtu(&mut self) {
        if let Some(tx) = self.mtu_stop.take() {
            let _ = tx.send(());
        }
        self.mtu_rx = None;
    }

    fn start_mtu(&mut self, target: Ipv4Addr) {
        self.stop_mtu();
        let (tx, rx) = channel();
        let (stop_tx, stop_rx) = channel();
        self.mtu_rx = Some(rx);
        self.mtu_stop = Some(stop_tx);
        std::thread::spawn(move || loop {
            let v = mtu_probe(target, Duration::from_secs(3));
            if tx.send(v).is_err() {
                break;
            }
            match stop_rx.recv_timeout(Duration::from_secs(60)) {
                Err(RecvTimeoutError::Timeout) => {}
                _ => break,
            }
        });
    }

    fn stop_extras(&mut self) {
        for tx in self.extra_stops.drain(..) {
            let _ = tx.send(());
        }
        self.extra_rx = None;
    }

    fn start_extras(&mut self) {
        self.stop_extras();
        self.extras.clear();
        let interval = parse_interval(&self.interval).unwrap_or(Duration::from_secs(1));
        let started = self.start.unwrap_or_else(Instant::now);
        let (tx, rx) = channel();
        self.extra_rx = Some(rx);
        if !self.http_url.trim().is_empty() {
            let url = self.http_url.trim().to_string();
            self.extras.push(ProbeSeries {
                kind: ProbeKind::Http,
                target: url.clone(),
                data: HopData::new(0, None),
            });
            let (stop_tx, stop_rx) = channel();
            self.extra_stops.push(stop_tx);
            spawn_extra(
                move || http_probe(&url, Duration::from_secs(5)),
                ProbeKind::Http,
                interval,
                started,
                tx.clone(),
                stop_rx,
            );
        }
        if self.dns_probe && self.host.parse::<Ipv4Addr>().is_err() {
            if let Some(server) = dns_resolver() {
                let name = self.host.trim().to_string();
                self.extras.push(ProbeSeries {
                    kind: ProbeKind::Dns,
                    target: self.host.clone(),
                    data: HopData::new(0, None),
                });
                let (stop_tx, stop_rx) = channel();
                self.extra_stops.push(stop_tx);
                spawn_extra(
                    move || dns_probe(server, &name, Duration::from_secs(2)),
                    ProbeKind::Dns,
                    interval,
                    started,
                    tx.clone(),
                    stop_rx,
                );
            }
        }
    }

    fn discover(&mut self, addr: Ipv4Addr) {
        self.stop_extras();
        self.stop_mtu();
        self.path_mtu = None;
        self.extras.clear();
        self.hops.clear();
        self.start = Some(Instant::now());
        // The samples restart from 0: the session's epoch restarts with them.
        self.started_epoch = Some(now_epoch());
        // Hops are recreated without hostnames: ask again (the resolver answers from its cache).
        self.dns_requested.clear();
        self.status = if self.lang.is_it() {
            format!("scoperta del percorso verso {addr}…")
        } else {
            format!("discovering route to {addr}…")
        };
        self.discovery = Some(DiscoveryProgress {
            current_ttl: 1,
            found: 0,
            max_hops: 64,
        });
        self.send(Command::Discover {
            addr,
            max_hops: 64,
            timeout: Duration::from_secs(1),
        });
    }

    fn poll_dns(&mut self) -> bool {
        let Some(dns) = &self.dns else {
            return false;
        };
        let mut changed = false;
        for hop in &self.hops {
            let Some(addr) = hop.addr else { continue };
            if hop.hostname.is_some() {
                continue;
            }
            if self.dns_requested.insert(addr) {
                dns.request(addr);
            }
        }
        while let Some((addr, name)) = dns.try_recv() {
            for hop in self.hops.iter_mut().filter(|h| h.addr == Some(addr)) {
                hop.set_hostname(name.clone());
            }
            changed = true;
        }
        changed
    }

    fn on_event(&mut self, event: Event) {
        match event {
            Event::Result(r) => {
                record_result(&mut self.hops, &r, r.t);
                self.version += 1;
            }
            Event::RouteHop { ttl, addr } => {
                self.hops.push(HopData::new(ttl, addr));
                if let Some(progress) = &mut self.discovery {
                    progress.current_ttl = ttl;
                    progress.found = self.hops.iter().filter(|h| h.addr.is_some()).count();
                }
            }
            Event::DiscoveryDone => {
                self.discovery = None;
                // The hop set is final now, so this is the one place the preset is clamped.
                if !self.hops.is_empty() {
                    self.selected = self.selected.min(self.hops.len() - 1);
                }
                if !self.running {
                    return;
                }
                let mut targets = 0;
                for hop in &self.hops {
                    if let Some(addr) = hop.addr {
                        self.send(Command::AddTarget { addr, ttl: hop.ttl });
                        targets += 1;
                    }
                }
                // Hops without an address are not pingable: no targets means nothing to run.
                if targets == 0 {
                    self.running = false;
                    self.status = self.lang.tr("nessun hop ha risposto").to_string();
                    return;
                }
                self.send(Command::Start);
                self.start_extras();
                if let Some(addr) = self.hops.iter().rev().find_map(|h| h.addr) {
                    self.start_mtu(addr);
                }
                self.status = if self.lang.is_it() {
                    format!("in corso ({})", self.host)
                } else {
                    format!("running ({})", self.host)
                };
            }
            Event::Error(e) => {
                self.status = if self.lang.is_it() {
                    format!("errore: {e}")
                } else {
                    format!("error: {e}")
                };
            }
        }
    }

    pub fn to_saved(&self) -> SavedSession {
        SavedSession {
            host: self.host.clone(),
            interval: self.interval.clone(),
            started_epoch: self.started_epoch.unwrap_or(0),
            hops: self
                .hops
                .iter()
                .map(|hop| SavedHop {
                    ttl: hop.ttl,
                    addr: hop.addr.map(|a| a.to_string()),
                    hostname: hop.hostname.clone(),
                    replies: hop.replies,
                    timeouts: hop.timeouts,
                    min: hop.min,
                    max: hop.max,
                    avg: hop.avg,
                    last: hop.last,
                    jitter: hop.jitter,
                    samples: hop.samples.iter().map(|s| (s.t, s.rtt)).collect(),
                })
                .collect(),
            probes: self
                .extras
                .iter()
                .map(|series| SavedProbe {
                    kind: series.kind.key().to_string(),
                    target: series.target.clone(),
                    replies: series.data.replies,
                    timeouts: series.data.timeouts,
                    min: series.data.min,
                    max: series.data.max,
                    avg: series.data.avg,
                    last: series.data.last,
                    jitter: series.data.jitter,
                    samples: series.data.samples.iter().map(|s| (s.t, s.rtt)).collect(),
                })
                .collect(),
        }
    }

    pub fn from_saved(id: u64, saved: SavedSession) -> Self {
        let mut session = Self::new(id);
        session.host = saved.host;
        session.interval = saved.interval;
        session.started_epoch = Some(saved.started_epoch);
        session.readonly = true;
        session.status = session.lang.tr("sessione caricata").to_string();
        session.hops = saved
            .hops
            .iter()
            .map(|hop| {
                let mut data =
                    HopData::new(hop.ttl, hop.addr.as_deref().and_then(|a| a.parse().ok()));
                data.hostname = hop.hostname.clone();
                data.replies = hop.replies;
                data.timeouts = hop.timeouts;
                data.min = hop.min;
                data.max = hop.max;
                data.avg = hop.avg;
                data.last = hop.last;
                data.jitter = hop.jitter;
                // The file is untrusted: drop non-finite instants and keep the ring buffer bound.
                data.samples = hop
                    .samples
                    .iter()
                    .filter(|(t, _)| t.is_finite())
                    .map(|&(t, rtt)| Sample { t, rtt })
                    .collect::<VecDeque<Sample>>();
                let excess = data.samples.len().saturating_sub(MAX_SAMPLES);
                data.samples.drain(..excess);
                data
            })
            .collect();
        session.extras = saved
            .probes
            .iter()
            .filter_map(|probe| {
                let kind = ProbeKind::parse(&probe.kind)?;
                let mut data = HopData::new(0, None);
                data.replies = probe.replies;
                data.timeouts = probe.timeouts;
                data.min = probe.min;
                data.max = probe.max;
                data.avg = probe.avg;
                data.last = probe.last;
                data.jitter = probe.jitter;
                // The file is untrusted: drop non-finite instants and keep the ring buffer bound.
                data.samples = probe
                    .samples
                    .iter()
                    .filter(|(t, _)| t.is_finite())
                    .map(|&(t, rtt)| Sample { t, rtt })
                    .collect::<VecDeque<Sample>>();
                let excess = data.samples.len().saturating_sub(MAX_SAMPLES);
                data.samples.drain(..excess);
                Some(ProbeSeries {
                    kind,
                    target: probe.target.clone(),
                    data,
                })
            })
            .collect();
        session.alert = session.target_alert();
        session
    }
}

/// Una sessione come viene scritta su disco.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct SavedSession {
    pub host: String,
    pub interval: String,
    pub started_epoch: u64,
    pub hops: Vec<SavedHop>,
    #[serde(default)]
    pub probes: Vec<SavedProbe>,
}

/// Una sonda extra come viene scritta su disco.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct SavedProbe {
    pub kind: String,
    pub target: String,
    pub replies: u64,
    pub timeouts: u64,
    pub min: f64,
    pub max: f64,
    pub avg: f64,
    pub last: f64,
    pub jitter: f64,
    pub samples: Vec<(f64, Option<f64>)>,
}

/// Un hop come viene scritto su disco.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct SavedHop {
    pub ttl: u16,
    pub addr: Option<String>,
    pub hostname: Option<String>,
    pub replies: u64,
    pub timeouts: u64,
    pub min: f64,
    pub max: f64,
    pub avg: f64,
    pub last: f64,
    pub jitter: f64,
    pub samples: Vec<(f64, Option<f64>)>,
}

pub fn write_saved(saved: &SavedSession, path: &Path) -> io::Result<()> {
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    let text = serde_json::to_string_pretty(saved).map_err(io::Error::other)?;
    std::fs::write(path, text)
}

pub fn read_saved(path: &Path) -> io::Result<SavedSession> {
    let text = std::fs::read_to_string(path)?;
    serde_json::from_str(&text)
        .map_err(|e| io::Error::new(io::ErrorKind::InvalidData, e.to_string()))
}

/// Traduce gli stati noti fra italiano e inglese.
pub(crate) fn translate_status(status: &str, lang: Lang) -> String {
    if status.is_empty() {
        return String::new();
    }
    const EXACT: [&str; 10] = [
        "sessione caricata",
        "sessione caricata: sola lettura",
        "fermo",
        "nessun hop ha risposto",
        "operazione interrotta",
        "CSV esportato",
        "sessione salvata",
        "dashboard web fermata",
        "percorso CSV vuoto: indica un file",
        "report copiato negli appunti",
    ];
    for key in EXACT {
        if status == key || status == Lang::En.tr(key) {
            return lang.tr(key).to_string();
        }
    }
    let patterns: [(&str, &str, &str, &str); 15] = [
        ("risoluzione di ", "…", "resolving ", "…"),
        ("risoluzione fallita: ", "", "resolution failed: ", ""),
        (
            "scoperta del percorso verso ",
            "…",
            "discovering route to ",
            "…",
        ),
        ("in corso (", ")", "running (", ")"),
        ("errore: ", "", "error: ", ""),
        (
            "socket ICMP non disponibile (",
            "): serve net.ipv4.ping_group_range che copra l'utente; il fallback con socket raw non è implementato",
            "ICMP socket unavailable (",
            "): net.ipv4.ping_group_range must cover the user; raw socket fallback is not implemented",
        ),
        ("export CSV fallito: ", "", "CSV export failed: ", ""),
        ("salvataggio fallito: ", "", "save failed: ", ""),
        ("impostazioni non salvate: ", "", "settings not saved: ", ""),
        ("caricamento fallito: ", "", "load failed: ", ""),
        (
            "dashboard web non avviata: ",
            "",
            "web dashboard not started: ",
            "",
        ),
        ("copia report fallita: ", "", "copy report failed: ", ""),
        ("grafici esportati in ", "", "charts exported to ", ""),
        ("export PNG fallito: ", "", "PNG export failed: ", ""),
        (
            "nessuno strumento clipboard disponibile",
            "",
            "no clipboard tool available",
            "",
        ),
    ];
    for (it_pre, it_suf, en_pre, en_suf) in patterns {
        let mid = status
            .strip_prefix(it_pre)
            .and_then(|s| s.strip_suffix(it_suf))
            .or_else(|| {
                status
                    .strip_prefix(en_pre)
                    .and_then(|s| s.strip_suffix(en_suf))
            });
        if let Some(mid) = mid {
            return if lang.is_it() {
                format!("{it_pre}{mid}{it_suf}")
            } else {
                format!("{en_pre}{mid}{en_suf}")
            };
        }
    }
    status.to_string()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::dns::DnsResolver;
    use crate::model::MAX_SAMPLES;
    use std::path::PathBuf;
    use std::time::{Instant, SystemTime};

    #[test]
    fn session_language_translates_statuses_and_preserves_default_italian() {
        let mut s = Session::new(1);
        assert_eq!(s.lang, Lang::It);
        s.host = "example.com".into();
        s.running = true;
        s.on_event(Event::RouteHop { ttl: 1, addr: None });
        s.on_event(Event::DiscoveryDone);
        assert_eq!(s.status, "nessun hop ha risposto");
        s.set_lang(Lang::En);
        assert_eq!(s.status, "no hop replied");

        s.status = "in corso (example.com)".into();
        s.set_lang(Lang::It);
        assert_eq!(s.status, "in corso (example.com)");
        s.set_lang(Lang::En);
        assert_eq!(s.status, "running (example.com)");

        let loaded = Session::from_saved(
            2,
            SavedSession {
                host: "example.com".into(),
                interval: "1s".into(),
                started_epoch: 0,
                hops: Vec::new(),
                probes: Vec::new(),
            },
        );
        assert_eq!(loaded.status, "sessione caricata");
        let mut loaded = loaded;
        loaded.set_lang(Lang::En);
        assert_eq!(loaded.status, "session loaded");

        let mut s = Session::new(3);
        s.status = "socket ICMP non disponibile (denied): serve net.ipv4.ping_group_range che copra l'utente; il fallback con socket raw non è implementato".into();
        s.set_lang(Lang::En);
        assert_eq!(
            s.status,
            "ICMP socket unavailable (denied): net.ipv4.ping_group_range must cover the user; raw socket fallback is not implemented"
        );
        s.set_lang(Lang::It);
        assert!(s.status.starts_with("socket ICMP non disponibile (denied)"));
    }

    #[test]
    fn record_result_routes_to_matching_hop() {
        let mut hops = vec![
            HopData::new(1, None),
            HopData::new(2, Some(Ipv4Addr::new(127, 0, 0, 1))),
        ];
        let ok = PingResult {
            sample: 1,
            code: ResultCode::Ok,
            addr: Ipv4Addr::new(127, 0, 0, 1),
            request_time: SystemTime::now(),
            rtt: 0.012,
            ttl: 2,
            t: 1.0,
        };
        record_result(&mut hops, &ok, 1.0);
        assert_eq!(hops[1].replies, 1);
        let lost = PingResult {
            code: ResultCode::NoReply,
            ttl: 2,
            ..ok.clone()
        };
        record_result(&mut hops, &lost, 2.0);
        assert_eq!(hops[1].timeouts, 1);
        let unknown = PingResult { ttl: 9, ..ok };
        record_result(&mut hops, &unknown, 3.0);
        assert_eq!(hops[0].samples.len(), 0);

        // A router answering with TimeExceeded still carries a round-trip time.
        let exceeded = PingResult {
            sample: 2,
            code: ResultCode::TimeExceeded,
            addr: Ipv4Addr::new(127, 0, 0, 1),
            request_time: SystemTime::now(),
            rtt: 0.020,
            ttl: 2,
            t: 4.0,
        };
        record_result(&mut hops, &exceeded, 4.0);
        assert_eq!(hops[1].replies, 2);
        assert_eq!(hops[1].timeouts, 1);
    }

    #[test]
    fn selection_preset_survives_partial_discovery() {
        let mut s = Session::new(1);
        s.selected = 5;
        s.running = true;
        for ttl in 1..=3 {
            s.on_event(Event::RouteHop { ttl, addr: None });
        }
        // Discovery is still in flight: the preset must not collapse to the hops seen so far.
        assert_eq!(s.selected, 5);

        s.on_event(Event::DiscoveryDone);
        assert_eq!(s.selected, 2);
    }

    #[test]
    fn selection_preset_is_kept_when_hops_are_enough() {
        let mut s = Session::new(1);
        s.selected = 2;
        s.running = true;
        for ttl in 1..=5 {
            s.on_event(Event::RouteHop { ttl, addr: None });
        }
        s.on_event(Event::DiscoveryDone);
        assert_eq!(s.selected, 2);
    }

    #[test]
    fn discovery_without_pingable_hops_stops_the_run() {
        // (a) resolve succeeded but the first send failed: zero hops.
        let mut s = Session::new(1);
        s.running = true;
        s.on_event(Event::DiscoveryDone);
        assert!(!s.running);
        assert!(!s.status.starts_with("in corso"), "{}", s.status);

        // (b) every hop is silent: hops but zero targets.
        let mut s = Session::new(1);
        s.running = true;
        for ttl in 1..=64 {
            s.on_event(Event::RouteHop { ttl, addr: None });
        }
        s.on_event(Event::DiscoveryDone);
        assert!(!s.running);
        assert!(!s.status.starts_with("in corso"), "{}", s.status);
    }

    #[test]
    fn stop_cancels_pending_resolve_and_discovery() {
        let mut s = Session::new(1);
        let (_tx, rx) = channel();
        s.resolve_rx = Some(rx);
        s.running = true;

        s.stop();
        assert!(s.resolve_rx.is_none());
        assert!(!s.running);

        s.hops
            .push(HopData::new(1, Some(Ipv4Addr::new(192, 168, 0, 1))));
        s.on_event(Event::DiscoveryDone);
        assert_eq!(s.status, "fermo");
    }

    #[test]
    fn invalid_interval_starts_nothing() {
        let mut s = Session::new(1);
        s.interval = "abc".to_string();
        s.start();
        assert!(!s.running);
        assert!(!s.status.is_empty());
        assert!(!s.poll());
        assert!(s.hops.is_empty());
    }

    #[test]
    fn window_follows_live_and_clamps_to_range() {
        let mut s = Session::new(1);
        let mut hop = HopData::new(1, Some(Ipv4Addr::LOCALHOST));
        hop.record(0.0, Some(0.010));
        hop.record(900.0, Some(0.020));
        s.hops.push(hop);
        s.start = Instant::now().checked_sub(Duration::from_secs(900));

        s.go_live();
        assert_eq!(s.window(), (300.0, 900.0));

        s.set_view(-50.0);
        assert_eq!(s.window().1, 0.0);

        s.set_view(5000.0);
        assert_eq!(s.window().1, 900.0);
    }

    #[test]
    fn visible_filters_by_search() {
        let mut s = Session::new(1);
        let mut router = HopData::new(1, Some(Ipv4Addr::new(192, 168, 1, 1)));
        router.set_hostname("router.local".to_string());
        let mut switch = HopData::new(2, Some(Ipv4Addr::new(192, 168, 1, 2)));
        switch.set_hostname("switch.local".to_string());
        let host = HopData::new(3, Some(Ipv4Addr::new(8, 8, 8, 8)));
        s.hops = vec![router, switch, host];

        s.search = "ROUTER".to_string();
        assert_eq!(s.visible(), vec![0]);
    }

    #[test]
    fn alert_fires_above_threshold() {
        let mut s = Session::new(1);
        s.hops
            .push(HopData::new(1, Some(Ipv4Addr::new(192, 168, 1, 1))));
        let mut target = HopData::new(2, Some(Ipv4Addr::new(8, 8, 8, 8)));
        for i in 0..10 {
            let rtt = (i != 0).then_some(0.010);
            target.record(i as f64, rtt);
        }
        s.hops.push(target);

        assert!(s.poll());
        assert!(s.alert);

        // Same hop, now without losses.
        s.hops[1].timeouts = 0;
        s.hops[1].replies = 10;
        assert!(s.poll());
        assert!(!s.alert);
    }

    #[test]
    fn saved_roundtrip_keeps_hops_and_samples() {
        let mut s = Session::new(7);
        s.host = "example.com".to_string();
        s.interval = "1s".to_string();
        s.started_epoch = Some(1_700_000_000);
        let mut router = HopData::new(1, Some(Ipv4Addr::new(192, 168, 1, 1)));
        router.set_hostname("router.local".to_string());
        router.record(0.0, Some(0.010));
        router.record(1.0, None);
        s.hops.push(router);
        s.hops
            .push(HopData::new(2, Some(Ipv4Addr::new(8, 8, 8, 8))));

        let path = PathBuf::from(format!(
            "/tmp/opencode/pingnoo-session-roundtrip-{}.json",
            std::process::id()
        ));
        write_saved(&s.to_saved(), &path).expect("write");
        let loaded = Session::from_saved(9, read_saved(&path).expect("read"));
        let _ = std::fs::remove_file(&path);

        assert_eq!(loaded.id, 9);
        assert_eq!(loaded.host, "example.com");
        assert_eq!(loaded.interval, "1s");
        assert_eq!(loaded.started_epoch, Some(1_700_000_000));
        assert_eq!(loaded.hops.len(), 2);
        assert_eq!(loaded.hops[0].ttl, 1);
        assert_eq!(loaded.hops[0].addr, Some(Ipv4Addr::new(192, 168, 1, 1)));
        assert_eq!(loaded.hops[0].hostname.as_deref(), Some("router.local"));
        assert_eq!(loaded.hops[0].replies, 1);
        assert_eq!(loaded.hops[0].timeouts, 1);
        assert_eq!(loaded.hops[0].last, 0.010);
        assert_eq!(loaded.hops[0].min, 0.010);
        assert_eq!(loaded.hops[0].max, 0.010);
        assert_eq!(loaded.hops[0].samples.len(), 2);
        assert_eq!(loaded.hops[1].addr, Some(Ipv4Addr::new(8, 8, 8, 8)));
        assert_eq!(loaded.hops[1].samples.len(), 0);
    }

    #[test]
    fn loaded_session_is_readonly_and_navigable() {
        let saved = SavedSession {
            host: "example.com".to_string(),
            interval: "1s".to_string(),
            started_epoch: 1_700_000_000,
            hops: vec![SavedHop {
                ttl: 1,
                addr: Some("192.168.1.1".to_string()),
                hostname: None,
                replies: 2,
                timeouts: 0,
                min: 0.010,
                max: 0.020,
                avg: 0.015,
                last: 0.020,
                jitter: 0.010,
                samples: vec![(0.0, Some(0.010)), (10.0, Some(0.020))],
            }],
            probes: Vec::new(),
        };
        let mut loaded = Session::from_saved(3, saved);
        assert!(loaded.readonly);
        assert!(!loaded.running);
        assert!(loaded.engine.is_none());
        assert!(!loaded.poll());

        loaded.set_view(5.0);
        assert_eq!(loaded.window().1, 5.0);
    }

    fn saved_hop(ttl: u16, addr: Option<&str>, samples: Vec<(f64, Option<f64>)>) -> SavedHop {
        SavedHop {
            ttl,
            addr: addr.map(str::to_string),
            hostname: None,
            replies: 0,
            timeouts: 0,
            min: -1.0,
            max: -1.0,
            avg: -1.0,
            last: -1.0,
            jitter: -1.0,
            samples,
        }
    }

    fn empty_saved() -> SavedSession {
        SavedSession {
            host: "example.com".to_string(),
            interval: "1s".to_string(),
            started_epoch: 0,
            hops: Vec::new(),
            probes: Vec::new(),
        }
    }

    #[test]
    fn start_on_loaded_session_keeps_it_readonly() {
        let saved = SavedSession {
            host: "example.com".to_string(),
            interval: "1s".to_string(),
            started_epoch: 1_700_000_000,
            hops: vec![SavedHop {
                ttl: 1,
                addr: Some("192.168.1.1".to_string()),
                hostname: None,
                replies: 2,
                timeouts: 0,
                min: 0.010,
                max: 0.020,
                avg: 0.015,
                last: 0.020,
                jitter: 0.010,
                samples: vec![(0.0, Some(0.010)), (10.0, Some(0.020))],
            }],
            probes: Vec::new(),
        };
        let mut loaded = Session::from_saved(3, saved);
        loaded.start();
        assert!(loaded.readonly);
        assert!(!loaded.running);
        assert!(loaded.engine.is_none());
        assert!(loaded.dns.is_none());
        assert_eq!(loaded.hops.len(), 1);
        assert!(loaded.status.contains("sola lettura"), "{}", loaded.status);
        assert!(!loaded.poll());
    }

    fn poll_until(s: &mut Session, done: impl Fn(&Session) -> bool) {
        let deadline = Instant::now() + Duration::from_secs(2);
        while Instant::now() < deadline {
            s.poll();
            if done(s) {
                return;
            }
            std::thread::sleep(Duration::from_millis(5));
        }
    }

    #[test]
    fn loaded_session_window_ends_at_last_sample() {
        let mut saved = empty_saved();
        saved.hops = vec![saved_hop(
            1,
            Some("192.168.1.1"),
            vec![(0.0, Some(0.010)), (900.0, Some(0.020))],
        )];
        let mut loaded = Session::from_saved(1, saved);
        assert_eq!(loaded.view_end, None);
        assert_eq!(loaded.window(), (300.0, 900.0));

        loaded.set_view(5.0);
        assert_eq!(loaded.window().1, 5.0);
        loaded.go_live();
        assert_eq!(loaded.window(), (300.0, 900.0));
    }

    #[test]
    fn version_identifies_the_session() {
        assert_ne!(Session::new(1).version, Session::new(2).version);
        let loaded = Session::from_saved(7, empty_saved());
        assert_eq!(loaded.version, Session::new(7).version);
    }

    #[test]
    fn range_cost_does_not_grow_with_samples() {
        let mut s = Session::new(1);
        for ttl in 1..=64 {
            let mut hop = HopData::new(ttl, Some(Ipv4Addr::new(192, 168, 0, 1)));
            for i in 0..MAX_SAMPLES {
                hop.record(i as f64, Some(0.001));
            }
            s.hops.push(hop);
        }
        let started = Instant::now();
        for _ in 0..1000 {
            std::hint::black_box(s.window());
        }
        let elapsed = started.elapsed();
        assert!(elapsed < Duration::from_millis(50), "{elapsed:?}");
    }

    #[test]
    fn range_follows_the_ring_buffer() {
        let mut s = Session::new(1);
        let mut hop = HopData::new(1, Some(Ipv4Addr::LOCALHOST));
        for i in 0..=MAX_SAMPLES as u32 {
            hop.record(f64::from(i), Some(0.001));
        }
        s.hops.push(hop);
        assert_eq!(s.range(), Some((1.0, MAX_SAMPLES as f64)));
    }

    #[test]
    fn stop_clears_discovery() {
        let mut s = Session::new(1);
        s.discovery = Some(DiscoveryProgress {
            current_ttl: 3,
            found: 2,
            max_hops: 64,
        });
        s.running = true;
        s.stop();
        assert!(s.discovery.is_none());
    }

    #[test]
    fn restart_resets_started_epoch() {
        let mut s = Session::new(1);
        s.started_epoch = Some(1);
        s.discover(Ipv4Addr::new(127, 0, 0, 1));
        assert!(s.started_epoch.is_some_and(|e| e > 1));
    }

    #[test]
    fn hostnames_come_back_after_restart() {
        let mut s = Session::new(1);
        s.hops
            .push(HopData::new(1, Some(Ipv4Addr::new(192, 168, 1, 1))));
        s.dns = Some(DnsResolver::spawn(|_| Some("router.local".to_string())));
        poll_until(&mut s, |s| s.hops[0].hostname.is_some());
        assert_eq!(s.hops[0].hostname.as_deref(), Some("router.local"));

        // Restart: the hop is recreated by discovery without its hostname.
        s.discover(Ipv4Addr::new(8, 8, 8, 8));
        s.hops
            .push(HopData::new(1, Some(Ipv4Addr::new(192, 168, 1, 1))));
        poll_until(&mut s, |s| s.hops[0].hostname.is_some());
        assert_eq!(s.hops[0].hostname.as_deref(), Some("router.local"));
    }

    #[test]
    fn from_saved_caps_samples() {
        let samples: Vec<(f64, Option<f64>)> =
            (0..10_000).map(|i| (f64::from(i), Some(0.001))).collect();
        let loaded = Session::from_saved(
            1,
            SavedSession {
                hops: vec![saved_hop(1, Some("192.168.1.1"), samples)],
                ..empty_saved()
            },
        );
        let hop = &loaded.hops[0];
        assert_eq!(hop.samples.len(), MAX_SAMPLES);
        assert_eq!(
            hop.samples.front().unwrap().t,
            9999.0 - (MAX_SAMPLES - 1) as f64
        );
        assert_eq!(hop.samples.back().unwrap().t, 9999.0);
    }

    #[test]
    fn from_saved_drops_non_finite_times() {
        let loaded = Session::from_saved(
            1,
            SavedSession {
                hops: vec![saved_hop(
                    1,
                    Some("192.168.1.1"),
                    vec![
                        (0.0, Some(0.010)),
                        (f64::NAN, Some(0.011)),
                        (f64::INFINITY, None),
                        (2.0, None),
                    ],
                )],
                ..empty_saved()
            },
        );
        let hop = &loaded.hops[0];
        assert_eq!(hop.samples.len(), 2);
        assert!(hop.samples.iter().all(|s| s.t.is_finite()));
    }

    #[test]
    fn visible_matches_search_case_and_ttl() {
        let mut s = Session::new(1);
        let mut router = HopData::new(1, Some(Ipv4Addr::new(192, 168, 1, 1)));
        router.set_hostname("Router.Local".to_string());
        let switch = HopData::new(12, Some(Ipv4Addr::new(192, 168, 1, 2)));
        s.hops = vec![router, switch];

        s.search.clear();
        assert_eq!(s.visible(), vec![0, 1]);
        s.search = "rOuTeR".to_string();
        assert_eq!(s.visible(), vec![0]);
        s.search = "12".to_string();
        assert_eq!(s.visible(), vec![1]);
        s.search = "192.168.1.2".to_string();
        assert_eq!(s.visible(), vec![1]);
    }

    #[test]
    fn extras_record_and_survive_save_load() {
        use std::net::TcpListener;
        let listener = TcpListener::bind("127.0.0.1:0").expect("bind");
        let addr = listener.local_addr().expect("addr");
        std::thread::spawn(move || {
            if let Ok((mut stream, _)) = listener.accept() {
                use std::io::{Read, Write};
                let mut buf = [0u8; 1024];
                let _ = stream.read(&mut buf);
                let _ = stream.write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 0\r\n\r\n");
                let _ = stream.flush();
            }
        });
        let mut s = Session::new(1);
        s.host = "example.com".to_string();
        s.interval = "100ms".to_string();
        s.http_url = format!("http://{addr}/");
        s.start = Some(Instant::now());
        s.running = true;
        s.hops
            .push(HopData::new(1, Some(Ipv4Addr::new(127, 0, 0, 1))));
        s.on_event(Event::DiscoveryDone);
        assert_eq!(s.extras.len(), 1);
        assert_eq!(s.extras[0].kind, ProbeKind::Http);
        poll_until(&mut s, |s| !s.extras[0].data.samples.is_empty());
        assert_eq!(s.extras[0].data.replies, 1);
        s.stop();

        let path = PathBuf::from(format!(
            "/tmp/opencode/pingnoo-extras-roundtrip-{}.json",
            std::process::id()
        ));
        write_saved(&s.to_saved(), &path).expect("write");
        let loaded = Session::from_saved(2, read_saved(&path).expect("read"));
        let _ = std::fs::remove_file(&path);
        assert_eq!(loaded.extras.len(), 1);
        assert_eq!(loaded.extras[0].kind, ProbeKind::Http);
        assert_eq!(loaded.extras[0].target, format!("http://{addr}/"));
        assert_eq!(loaded.extras[0].data.replies, 1);
        assert!(!loaded.extras[0].data.samples.is_empty());
    }

    #[test]
    fn stop_clears_extra_threads() {
        let mut s = Session::new(1);
        s.http_url = "http://127.0.0.1:1/".to_string();
        s.start = Some(Instant::now());
        let (tx, rx) = channel();
        let (stop_tx, stop_rx) = channel();
        s.extra_rx = Some(rx);
        s.extra_stops.push(stop_tx);
        spawn_extra(
            || Some(0.001),
            ProbeKind::Http,
            Duration::from_secs(60),
            Instant::now(),
            tx,
            stop_rx,
        );
        s.extras.push(ProbeSeries {
            kind: ProbeKind::Http,
            target: "x".to_string(),
            data: HopData::new(0, None),
        });
        s.poll();
        s.stop();
        assert!(s.extra_stops.is_empty());
        assert!(s.extra_rx.is_none());
        assert_eq!(s.extras.len(), 1);
    }

    #[test]
    fn set_probe_config_updates_fields() {
        let mut s = Session::new(1);
        s.set_probe_config("http://127.0.0.1:1/".to_string(), true);
        assert_eq!(s.http_url, "http://127.0.0.1:1/");
        assert!(s.dns_probe);
    }

    #[test]
    fn set_probe_config_restarts_extras_when_running() {
        let mut s = Session::new(1);
        s.host = "example.com".to_string();
        s.running = true;
        assert!(s.discovery.is_none());
        s.set_probe_config("http://127.0.0.1:1/".to_string(), false);
        assert_eq!(s.extras.len(), 1);
        assert_eq!(s.extras[0].kind, ProbeKind::Http);
        assert_eq!(s.extras[0].target, "http://127.0.0.1:1/");
        s.stop();
    }

    #[test]
    fn discover_clears_path_mtu() {
        let mut s = Session::new(1);
        s.path_mtu = Some(1400);
        s.discover(Ipv4Addr::new(127, 0, 0, 1));
        assert_eq!(s.path_mtu, None);

        s.path_mtu = Some(1400);
        s.stop();
        assert_eq!(s.path_mtu, Some(1400));
    }

    #[test]
    fn mtu_probe_records_path_mtu_for_localhost() {
        let mut s = Session::new(1);
        s.start_mtu(Ipv4Addr::LOCALHOST);
        poll_until(&mut s, |s| s.path_mtu.is_some());
        assert_eq!(s.path_mtu, Some(1500));
        s.stop_mtu();
    }

    #[test]
    fn probes_off_produce_no_extras() {
        let mut s = Session::new(1);
        s.host = "example.com".to_string();
        s.running = true;
        s.hops
            .push(HopData::new(1, Some(Ipv4Addr::new(127, 0, 0, 1))));
        s.on_event(Event::DiscoveryDone);
        assert!(s.extras.is_empty());
        s.stop();
    }
}
