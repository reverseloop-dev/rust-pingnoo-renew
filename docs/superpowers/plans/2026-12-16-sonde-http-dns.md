# Sonde HTTP/HTTPS e DNS — piano

Spec: `docs/superpowers/specs/2026-12-16-sonde-http-dns-design.md`. Repo non git locale: si verifica con comandi. Max 2 fixer in parallelo.
Validazione: `cd rust && cargo test` + `cargo clippy --all-targets -- -D warnings` + AppImage.

## Task A — modulo `probes` + settings + session (+ Cargo ureq)

File: `rust/Cargo.toml`, `rust/src/lib.rs`, `rust/src/probes.rs` (nuovo), `rust/src/settings.rs`, `rust/src/session.rs`.

- `Cargo.toml`: `ureq = { version = "2.12", default-features = false, features = ["tls"] }`.
- `lib.rs`: `pub mod probes;`.
- `probes.rs`:
  - `pub enum ProbeKind { Http, Dns }` con `label() -> "HTTP"/"DNS"`, `key() -> "http"/"dns"`, `parse(&str) -> Option<ProbeKind>`.
  - `pub struct ProbeSeries { pub kind: ProbeKind, pub target: String, pub data: HopData }`.
  - `pub fn http_probe(url: &str, timeout: Duration) -> Option<f64>` (secondi): `ureq::AgentBuilder::new().timeout(timeout).build()`; HEAD; su `ureq::Error::Status(405|501, _)` rifai GET; qualunque risposta HTTP (anche status errore) = `Some(elapsed)`; errore trasporto = `None`.
  - `pub fn dns_resolver() -> Option<Ipv4Addr>`: prima riga `nameserver <ipv4>` di `/etc/resolv.conf`.
  - `pub fn dns_probe(server: Ipv4Addr, name: &str, timeout: Duration) -> Option<f64>`: query DNS A via UdpSocket (bind 0.0.0.0:0, read timeout), ID casuale (pid+nanos), valida lunghezza>=12, ID uguale, bit QR; misura elapsed; None su timeout/errore.
  - `pub struct ExtraSample { pub kind: ProbeKind, pub t: f64, pub rtt: Option<f64> }`
  - `pub fn spawn_extra(f: impl Fn() -> Option<f64> + Send + 'static, kind: ProbeKind, interval: Duration, started: Instant, tx: Sender<ExtraSample>, stop_rx: Receiver<()>)`: loop { misura `let t = started.elapsed().as_secs_f64();` PRIMA o dopo? t = istante di fine sonda; rtt = f(); invia ExtraSample { kind, t: started.elapsed(), rtt }; attesa stop_rx.recv_timeout(interval) → break su Ok/Disconnected, continua su Timeout }.
  - Test unitari: `http_probe` contro server HTTP locale in ascolto su 127.0.0.1 (TcpListener, risposta `HTTP/1.1 200 OK\r\nContent-Length: 0\r\n\r\n`) → Some; porta chiusa → None. `dns_resolver` su file finto? estrai `fn parse_nameserver(text: &str) -> Option<Ipv4Addr>` e testalo. `dns_probe` con un fake UDP responder locale (thread che risponde con stesso ID) → Some; nessuna risposta → None. `ProbeKind` label/key/parse roundtrip.
- `settings.rs`: aggiungi `pub http_probe_url: String` (default `""`), `pub dns_probe: bool` (default `false`).
- `session.rs`:
  - `pub extras: Vec<ProbeSeries>`, `pub http_url: String`, `pub dns_probe: bool` su `Session`.
  - campi privati: `extra_rx: Option<Receiver<ExtraSample>>`, `extra_stops: Vec<Sender<()>>`.
  - `discover()`: chiama stop extra (invia su extra_stops, svuota), `self.extras.clear()`, `self.extra_rx = None`.
  - `DiscoveryDone`: dopo `Command::Start` (o prima) spawna le sonde attive:
    - HTTP se `!self.http_url.trim().is_empty()`: series `ProbeSeries { kind: Http, target: url.clone(), data: HopData::new(0, None) }`; thread con closure `move || http_probe(&url, Duration::from_secs(5))`.
    - DNS se `self.dns_probe && self.host.parse::<Ipv4Addr>().is_err()` e `dns_resolver()` Some: target = host; thread `move || dns_probe(server, &name, Duration::from_secs(2))`.
    - un solo canale `extra_rx` condiviso.
  - `poll()`: drena extra_rx → trova `extras` per kind, `series.data.record(sample.t, sample.rtt)`, `version += 1`, changed=true. (se manca la series, ignorare o crearla).
  - `stop()`: invia stop a extra_stops, `extra_rx = None` (samples restano). `start()` invia anche stop ai thread precedenti.
  - Saved: `SavedSession { ..., #[serde(default)] pub probes: Vec<SavedProbe> }`; `SavedProbe { kind: String, target: String, replies: u64, timeouts: u64, min: f64, max: f64, avg: f64, last: f64, jitter: f64, samples: Vec<(f64, Option<f64>)> }`. `to_saved`/`from_saved` mappano; da file: cap MAX_SAMPLES e scarta t non finiti. Aggiorna i literal `SavedSession { ... }` nei test con `probes: Vec::new()` e aggiungi test roundtrip con una sonda.
  - Test: `extras_record_and_survive_save_load`; `stop_clears_extra_threads` (almeno niente panic); avvio con sonde spente → extras vuoto.

## Task B — charts/detail.rs linee extra (senza rompere la firma `draw`)

File: `rust/src/charts/detail.rs`.

- `pub struct ExtraSeries<'a> { pub label: &'a str, pub color: egui::Color32, pub samples: &'a std::collections::VecDeque<crate::model::Sample> }`.
- `pub fn draw(...)` esistente resta e chiama `draw_with_extras(..., &[])`.
- `pub fn draw_with_extras(ui, hop, view, mode, palette, height, cache, extras: &[ExtraSeries])`: come `draw`, più:
  - legenda (legend_row): aggiungi voci linea per ogni extra (colore proprio, label).
  - nel `plot.show`: per ogni extra, punti `[t, rtt*1000.0]` con `view.0..=view.1` e `rtt Some` → `plot_ui.line(Line::new(extra.label, pts.as_slice()).color(extra.color))`.
- Helper pura `fn extra_points(samples: &VecDeque<Sample>, view: (f64, f64)) -> Vec<[f64; 2]>` + test (filtra view, scarta None, converte ms).

## Task C — UI (dopo A e B)

File: `rust/src/ui.rs`.

- Colori: `const HTTP_COLOR: egui::Color32 = from_rgb(0xA7, 0x8B, 0xFA);` `const DNS_COLOR: egui::Color32 = from_rgb(0xFB, 0x92, 0x3C);`
- Settings window: nuovo gruppo "Sonde": `TextEdit` per `draft.http_probe_url` (hint `https://esempio.it/`, vuoto = spenta) e `checkbox(&mut draft.dns_probe, "Sonda DNS (query A del host di sessione)")`.
- Sync: `apply_settings` imposta su ogni sessione `session.http_url = self.settings.http_probe_url.clone(); session.dns_probe = self.settings.dns_probe;`; anche in `App::new` (prima sessione) e `add_session`.
- `App` campo `extra_gauges: [GaugeAnim; 2]` (init in `App::new`).
- `gauges_panel`: dopo la riga dei 3 gauge, se `session.extras` non vuota disegna una NUOVA riga (`ui.horizontal`) con un gauge per kind presente:
  - label `"HTTP"`/`"DNS"`, unit `"ms"`, min 0, max `(th.rtt_bad*2.0).max(value*1.5).max(1.0)`, warn `th.rtt_warn`, bad `th.rtt_bad`, decimals 1, valore = `series.data.avg.max(0.0) * 1000.0`, step con `extra_gauges[0|1].step_scaled(...)`; aggiorna `gauges_moving`.
- `gauges_section`: `let has_extras = !self.session().extras.is_empty(); let content_h = bottom_band_height(viewport_height) + if has_extras { GAUGE_SIDE + GAUGE_GAP } else { 0.0 };` e nel ramo impilato `gauges_height` abbastanza alta per 2 righe se extras.
- `detail_panel`: costruisci `Vec<detail::ExtraSeries>` da `session.extras` (label `kind.label()`, colore HTTP/DNS, samples `&series.data.samples`) e chiama `detail::draw_with_extras(..., &extras)`.
- Export PNG (`png_export_frame` ramo Detail): passa `&[]` a `draw_with_extras`.
- Test: unit test pura per la selezione/valori degli extra gauge (`fn extra_gauge_specs(...)` o simile) e aggiorna literal `Settings { .. }` se il compilatore chiede i nuovi campi.

## Task D — verifica, AppImage, prova

- `cargo test` + clippy; script AppImage (`PINGNOO_MAX_GLIBC=2.35` deve passare; se `ureq`/rustls/ring tira su simboli >2.35 fermarsi e riportare).
- Test reale: avvia GUI/CLI? Prova con sessione host `example.com` e URL `http://example.com/` + sonda DNS attiva; verifica campioni e screenshot (Xvfb) di gauge e linea di dettaglio; mostra all'utente PRIMA del push e aggiornamento README.
