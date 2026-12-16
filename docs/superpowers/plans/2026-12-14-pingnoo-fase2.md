# Pingnoo-renew fase 2 — piano di implementazione

> **For agentic workers:** REQUIRED SUB-SKILL: ogni task è implementato dal subagent `fixer` con un brief che indica file, righe, modifica esatta e comando di validazione; dopo ogni task un revisore legge il diff reale prima del task successivo. Gli step usano checkbox (`- [ ]`).

**Goal:** trasformare il porting Rust di pingnoo in un analizzatore con più sessioni in parallelo, corsie orizzontali per hop con scala cromatica, tre gauge tondi, timeline, masking degli host, report, temi dark/yellow e README in italiano con versione inglese.

**Architecture:** un solo crate (`rust/`), GUI `eframe`/`egui`. `Session` (in `session.rs`) possiede un engine e tutto lo stato di una scheda; `ui.rs` è il guscio che disegna schede, pannelli e finestre; i grafici sono moduli `Painter` in `src/charts/`; `egui_plot` resta solo per la linea di dettaglio. Engine, socket, probe e CLI non cambiano.

**Tech Stack:** Rust 1.97, `eframe` 0.38, `egui_plot` 0.39, `libc`; dipendenze nuove `regex`, `serde` (derive), `serde_json`.

**Spec:** `docs/superpowers/specs/2026-12-14-pingnoo-fase2-design.md`

## Global Constraints

- **Non è un repository git**: niente commit, niente worktree, niente branch. La validazione di ogni task è `cd rust && cargo test` e `cd rust && cargo clippy --all-targets -- -D warnings`, con exit status ed output riportati.
- Tutte le scritture di codice le fa il subagent `fixer`; l'orchestratore legge, misura e revisiona.
- Dipendenze ammesse: solo `regex = "1"`, `serde = { version = "1", features = ["derive"] }`, `serde_json = "1"`. Nessuna altra.
- `engine.rs`, `socket.rs`, `probe.rs`, `icmp.rs`, `cli.rs` restano invariati (salvo dove un task lo dice esplicitamente).
- Testo dell'interfaccia in italiano. Valori numerici (ms, %, IP) in monospace.
- API di `egui`/`eframe` verificate sulle sorgenti in `/tmp/opencode/egui-check/` (egui 0.38.0, eframe 0.38.0, egui_plot 0.39.0): prima di usare un campo di stile o un metodo, il fixer controlla lì il nome esatto.
- Il socket ICMP `SOCK_DGRAM` funziona su questa macchina (`ping_group_range = 65534 65534`, utente nel gruppo `nogroup`); `SOCK_RAW` no.
- `DISPLAY=:0`, `WAYLAND_DISPLAY=wayland-0`, `xvfb-run` presente: gli screenshot si fanno con `examples/screenshot.rs`.
- Soglie di default: RTT verde < 30 ms, giallo < 100 ms, rosso ≥ 100; jitter verde < 10 ms, giallo < 30 ms, rosso ≥ 30; loss verde < 1 %, giallo < 5 %, rosso ≥ 5 %; alert loss a 5 %.

## Review Focus

Input e condizioni che la specifica implica ma che i test di un singolo task non coprono, con il task che li pinna:

1. **Regex non valida nelle impostazioni** → il programma non va in panico e la finestra impostazioni segnala quale pattern è stato scartato. Test in Task 3 (`mask::tests::invalid_pattern_is_reported_not_fatal`).
2. **Soglie o tema cambiati a sessione ferma** → le corsie si ricolorano lo stesso (la chiave di cache include la generazione delle impostazioni). Test in Task 7 (`lanes::tests::threshold_change_invalidates_cache`).
3. **Sessione ricaricata da file, sola lettura** → nessun engine, nessun socket, timeline navigabile, report ed export funzionano. Test in Task 5 (`session::tests::loaded_session_is_readonly_and_navigable`).
4. **64 hop × 3600 campioni** → il costo per frame resta limitato dal bucketing. Test in Task 7 (`charts::tests::bucketize_64x3600_is_bounded`).
5. **IP privato con masking attivo** → resta visibile; IP pubblico → `***`. Test in Task 3 (`mask::tests::private_addresses_stay_visible`).
6. **Intervallo non valido digitato** → messaggio di errore, nessun engine avviato. Test in Task 5 (`session::tests::invalid_interval_starts_nothing`).

---

### Task 0: impalcatura (per lavorare con due fixer in parallelo)

**Files:**
- Modify: `rust/Cargo.toml`
- Modify: `rust/src/lib.rs`
- Create (stub, solo doc-comment in testa): `rust/src/theme.rs`, `rust/src/settings.rs`, `rust/src/mask.rs`, `rust/src/dns.rs`, `rust/src/session.rs`, `rust/src/report.rs`, `rust/src/icons.rs`, `rust/src/charts/mod.rs`, `rust/src/charts/lanes.rs`, `rust/src/charts/gauge.rs`, `rust/src/charts/bars.rs`, `rust/src/charts/minimap.rs`, `rust/src/charts/detail.rs`

**Interfaces:**
- Consumes: niente.
- Produces: i moduli dichiarati in `lib.rs` e `charts/mod.rs`, così i task successivi non toccano più `lib.rs` né `Cargo.toml`.

- [ ] **Step 1: aggiungere le dipendenze** a `rust/Cargo.toml`: `regex = "1"`, `serde = { version = "1", features = ["derive"] }`, `serde_json = "1"`.
- [ ] **Step 2: dichiarare i moduli** in `lib.rs` (`theme, settings, mask, dns, session, report, charts, icons`) e in `charts/mod.rs` (`lanes, gauge, bars, minimap, detail`), creando ogni file come stub vuoto con un doc-comment di una riga.
- [ ] **Step 3: verificare**

Run: `cd rust && cargo test 2>&1 | tail -10`, `cd rust && cargo clippy --all-targets -- -D warnings 2>&1 | tail -5`, `cd rust && cargo build --release 2>&1 | tail -3`
Expected: test verdi, clippy pulito, build release Ok. I test di `ui.rs` esistenti continuano a passare.

---

### Task 1: dipendenze, modello, tema

**Files:**
- Modify: `rust/src/model.rs`
- Modify: `rust/src/theme.rs` (stub del Task 0)

**Interfaces:**
- Consumes: Task 0 (moduli già dichiarati, dipendenze già presenti; non toccare `lib.rs` né `Cargo.toml`).
- Produces:
  - `model::HopData` con `pub hostname: Option<String>` e `pub version: u64`; `HopData::new` li inizializza a `None` e `0`; `record` incrementa `version`; `pub fn set_hostname(&mut self, name: String)`.
  - `theme::Theme { Dark, Yellow }` con `#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize)]` e `pub fn label(self) -> &'static str` (`"Scuro"`, `"Giallo"`).
  - `theme::Palette` con i campi `base, panel, elevated, border, text, muted, grid, accent, chart_bg, ok, warn, bad, lost: egui::Color32`; `pub fn dark() -> Self`, `pub fn yellow() -> Self`, `pub fn mix(&self, other: &Palette, t: f32) -> Palette` (interpolazione lineare per canale, `t` limitato a 0..=1).
  - `theme::apply(ctx: &egui::Context, p: &Palette)`.

- [ ] **Step 1: scrivere i test che falliscono**

In `rust/src/theme.rs`, modulo `tests`:
- `dark_palette_uses_layered_backgrounds`: `Palette::dark().base == Color32::from_rgb(0x11,0x13,0x17)`, `panel == from_rgb(0x18,0x1B,0x20)`, `elevated == from_rgb(0x20,0x24,0x2B)`, `chart_bg == Color32::BLACK`.
- `mix_interpolates_and_clamps`: `Palette::dark().mix(&Palette::yellow(), 0.0).base == Palette::dark().base`, `.mix(.., 1.0).base == Palette::yellow().base`, e `.mix(.., 2.0)` uguale a `t = 1.0`.
- `theme_labels_are_italian`: `Theme::Dark.label() == "Scuro"`, `Theme::Yellow.label() == "Giallo"`.

In `rust/src/model.rs`, modulo `tests`:
- `record_bumps_version`: dopo tre `record`, `version == 3`.
- `hostname_is_optional`: `HopData::new(1, None).hostname.is_none()`; dopo `set_hostname("a".into())` è `Some("a")`.

- [ ] **Step 2: verificare che falliscano**

Run: `cd rust && cargo test theme model 2>&1 | tail -20`
Expected: FAIL (modulo `theme` assente, campi `hostname`/`version` assenti).

- [ ] **Step 3: implementare**

- `Cargo.toml`: aggiungere le tre dipendenze.
- `lib.rs`: `pub mod theme;`.
- `model.rs`: i due campi, l'incremento in `record`, `set_hostname`. I test esistenti restano validi.
- `theme.rs`: palette scure come dai test; palette Yellow chiara con accento ambra e colori di scala leggibili su chiaro; `apply` imposta `ctx.style_mut(|s| …)` con `Visuals` derivati dalla palette (sfondo `base`, pannelli `panel`, hover `elevated`, testo `text`), raggio angoli 5 px per i widget e 9 px per finestre e pannelli, spaziature multiple di 4 px, e `ctx.set_visuals` coerente con il tema. I nomi esatti dei campi di stile si controllano in `/tmp/opencode/egui-check/egui-0.38.0/src/style.rs`.

- [ ] **Step 4: verificare che passino**

Run: `cd rust && cargo test 2>&1 | tail -15` e `cd rust && cargo clippy --all-targets -- -D warnings 2>&1 | tail -5`
Expected: tutti i test passano, clippy senza avvisi.

---

### Task 2: impostazioni persistenti

**Files:**
- Create: `rust/src/settings.rs`
- Modify: `rust/src/lib.rs`

**Interfaces:**
- Consumes: `theme::Theme`.
- Produces:
  - `settings::Settings` con `#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]` e `impl Default`:
    `theme: Theme` (Dark), `interval: String` (`"2.5s"`), `rtt_warn_ms: f64` (30.0), `rtt_bad_ms: f64` (100.0), `jitter_warn_ms: f64` (10.0), `jitter_bad_ms: f64` (30.0), `loss_warn_pct: f64` (1.0), `loss_bad_pct: f64` (5.0), `alert_loss_pct: f64` (5.0), `mask_enabled: bool` (false), `hide_public_ip: bool` (true), `mask_regexes: Vec<String>` (vuoto).
  - `pub fn config_path() -> Option<PathBuf>`: `$XDG_CONFIG_HOME/pingnoo-renew/settings.json`, altrimenti `$HOME/.config/pingnoo-renew/settings.json`.
  - `pub fn load_from(path: &Path) -> Settings`, `pub fn save_to(path: &Path, s: &Settings) -> io::Result<()>`, `pub fn load() -> Settings`, `pub fn save(s: &Settings) -> io::Result<()>`.
  - `load_from` su file mancante o non valido restituisce `Settings::default()` senza errore; `save_to` crea la cartella.

- [ ] **Step 1: scrivere i test che falliscono**

In `rust/src/settings.rs`, modulo `tests` (cartella temporanea sotto `/tmp/opencode/`):
- `roundtrip_preserves_every_field`: `save_to` poi `load_from` su un `Settings` con tutti i campi diversi dal default → uguale.
- `missing_file_yields_defaults`: path inesistente → `Settings::default()`.
- `invalid_file_yields_defaults`: file con contenuto `"non json"` → default, nessun panico.
- `save_creates_parent_directory`: path in una cartella che non esiste → `save_to` Ok e file presente.
- `config_path_ends_with_settings_json`: con `XDG_CONFIG_HOME` impostata → finisce con `pingnoo-renew/settings.json`.

- [ ] **Step 2: verificare che falliscano**

Run: `cd rust && cargo test settings 2>&1 | tail -20`
Expected: FAIL (modulo assente).

- [ ] **Step 3: implementare** `settings.rs` e `pub mod settings;` in `lib.rs`.

- [ ] **Step 4: verificare che passino**

Run: `cd rust && cargo test 2>&1 | tail -15` e clippy come nel Task 1.

---

### Task 3: masking degli host

**Files:**
- Create: `rust/src/mask.rs`
- Modify: `rust/src/lib.rs`

**Interfaces:**
- Consumes: niente.
- Produces:
  - `mask::Masker { regexes: Vec<Regex>, hide_public_ip: bool, invalid: Vec<String> }`.
  - `pub fn new(patterns: &[String], hide_public_ip: bool) -> Self`: un pattern non compilabile finisce in `invalid` e non in `regexes`.
  - `pub fn invalid(&self) -> &[String]`.
  - `pub fn mask(&self, text: &str) -> String`: applica ogni regex con sostituzione `***`, poi, se `hide_public_ip`, sostituisce con `***` ogni token IPv4 pubblico presente nel testo.
  - `pub fn mask_addr(&self, addr: Option<Ipv4Addr>) -> String`.
  - `pub fn is_public(addr: Ipv4Addr) -> bool`: privati = RFC 1918, `127.0.0.0/8`, `169.254.0.0/16`, `100.64.0.0/10`, `0.0.0.0/8`; tutto il resto è pubblico.

- [ ] **Step 1: scrivere i test che falliscono**

In `rust/src/mask.rs`, modulo `tests`:
- `invalid_pattern_is_reported_not_fatal`: `Masker::new(&["(".to_string()], false)` non va in panico, `invalid() == ["("]`, `mask("192.168.1.1") == "192.168.1.1"`.
- `regex_replaces_matches`: pattern `r"\.example\.com$"` su `"router.example.com"` → `"***"`.
- `private_addresses_stay_visible`: con `hide_public_ip = true`, `mask("10.0.0.1 172.16.0.1 192.168.1.1 127.0.0.1 169.254.1.1 100.64.0.1")` resta identico.
- `public_addresses_are_hidden`: `mask("8.8.8.8")` → `"***"`; `mask("hop 8.8.8.8 fine")` → `"hop *** fine"`.
- `masking_disabled_keeps_everything`: `hide_public_ip = false` e nessuna regex → testo identico.
- `mask_addr_handles_missing`: `mask_addr(None) == "-"`, `mask_addr(Some(8.8.8.8)) == "***"` con `hide_public_ip = true`.

- [ ] **Step 2: verificare che falliscano**

Run: `cd rust && cargo test mask 2>&1 | tail -20`
Expected: FAIL (modulo assente).

- [ ] **Step 3: implementare** `mask.rs` (token IPv4: sequenze massimali di cifre e punti, parse con `Ipv4Addr::from_str`) e `pub mod mask;` in `lib.rs`.

- [ ] **Step 4: verificare che passino**

Run: `cd rust && cargo test 2>&1 | tail -15` e clippy.

---

### Task 4: reverse DNS asincrono

**Files:**
- Create: `rust/src/dns.rs`
- Modify: `rust/src/lib.rs`

**Interfaces:**
- Consumes: `libc`.
- Produces:
  - `dns::ResolveFn = fn(Ipv4Addr) -> Option<String>`.
  - `dns::DnsResolver { tx, rx }` con `pub fn spawn(resolve: ResolveFn) -> Self` (thread worker con coda di richieste), `pub fn spawn_default() -> Self` (usa `libc::getnameinfo`), `pub fn request(&self, addr: Ipv4Addr)`, `pub fn try_recv(&self) -> Option<(Ipv4Addr, String)>`.
  - Il worker non deve mai bloccare il chiamante; una richiesta duplicata per lo stesso indirizzo si risolve una volta sola.

- [ ] **Step 1: scrivere i test che falliscono**

In `rust/src/dns.rs`, modulo `tests`:
- `resolves_through_injected_function`: `spawn` con funzione che restituisce `Some("router".into())` per `10.0.0.1`; dopo `request`, `try_recv` con attesa fino a 2 s restituisce `(10.0.0.1, "router")`.
- `no_name_yields_no_result`: funzione che restituisce `None` → `try_recv` resta `None` per 200 ms.
- `duplicate_request_resolves_once`: due `request` dello stesso indirizzo → un solo risultato.

- [ ] **Step 2: verificare che falliscano**

Run: `cd rust && cargo test dns 2>&1 | tail -20`
Expected: FAIL (modulo assente).

- [ ] **Step 3: implementare** `dns.rs` e `pub mod dns;` in `lib.rs`. `spawn_default` chiama `getnameinfo` su `sockaddr_in` con flag `0`; se fallisce restituisce `None`.

- [ ] **Step 4: verificare che passino**

Run: `cd rust && cargo test 2>&1 | tail -15` e clippy.

---

### Task 5: sessione

**Files:**
- Create: `rust/src/session.rs`
- Modify: `rust/src/lib.rs`
- Modify: `rust/src/ui.rs` (rimuovere `record_result` e i test che dipendono da `App`/`record_result`: `record_result_routes_to_matching_hop`, `selection_preset_survives_partial_discovery`, `selection_preset_is_kept_when_hops_are_enough`, `discovery_without_pingable_hops_stops_the_run`, `stop_cancels_pending_resolve_and_discovery`, `app_accepts_exit_after`)

**Interfaces:**
- Consumes: `engine::{Engine, Command, Event, resolve}`, `model::{HopData, PingResult, ResultCode, parse_interval}`, `probe::SocketProbe`, `dns::DnsResolver`, `mask::Masker`.
- Produces:
  - `pub fn record_result(hops: &mut [HopData], r: &PingResult, t: f64)` (stessa logica di fase 1).
  - `session::DiscoveryProgress { pub current_ttl: u16, pub found: usize, pub max_hops: u16 }`.
  - `session::Session` con campi pubblici `id: u64, host: String, interval: String, status: String, running: bool, readonly: bool, hops: Vec<HopData>, selected: usize, search: String, view_end: Option<f64>, alert: bool, discovery: Option<DiscoveryProgress>, version: u64, started_epoch: Option<u64>` e metodi:
    - `pub fn new(id: u64) -> Self`
    - `pub fn start(&mut self)`: parse dell'intervallo, apertura di `SocketProbe`, spawn dell'engine, risoluzione in thread; un errore finisce in `status` e lascia `running == false`.
    - `pub fn stop(&mut self)`
    - `pub fn poll(&mut self) -> bool`: drena eventi dell'engine, risoluzione e DNS; restituisce `true` se qualcosa è cambiato; incrementa `version` a ogni campione registrato.
    - `pub fn elapsed(&self) -> f64`
    - `pub fn range(&self) -> Option<(f64, f64)>`: primo e ultimo istante dei campioni.
    - `pub fn window(&self) -> (f64, f64)`: fine = `view_end` o `elapsed()`; inizio = fine − 600 s; `view_end` limitato a `range()`.
    - `pub fn set_view(&mut self, end: f64)`, `pub fn step_view(&mut self, delta: f64)`, `pub fn go_live(&mut self)`
    - `pub fn target(&self) -> Option<&HopData>`: ultimo hop con indirizzo.
    - `pub fn visible(&self) -> Vec<usize>`: indici degli hop il cui TTL, indirizzo o hostname contiene `search` (case-insensitive).
    - `pub fn to_saved(&self) -> SavedSession`, `pub fn from_saved(id: u64, saved: SavedSession) -> Self` (readonly, nessun engine).
  - `session::SavedSession { host: String, interval: String, started_epoch: u64, hops: Vec<SavedHop> }` e `session::SavedHop { ttl: u16, addr: Option<String>, hostname: Option<String>, replies: u64, timeouts: u64, min: f64, max: f64, avg: f64, last: f64, jitter: f64, samples: Vec<(f64, Option<f64>)> }`, entrambi con `Serialize`/`Deserialize`.
  - `pub fn write_saved(saved: &SavedSession, path: &Path) -> io::Result<()>`, `pub fn read_saved(path: &Path) -> io::Result<SavedSession>`.

- [ ] **Step 1: scrivere i test che falliscono**

In `rust/src/session.rs`, modulo `tests` (i test spostati da `ui.rs` vanno adattati a `Session`):
- `record_result_routes_to_matching_hop` (stessa asserzione di fase 1).
- `selection_preset_survives_partial_discovery` e `selection_preset_is_kept_when_hops_are_enough` (stesse asserzioni, su `Session`).
- `discovery_without_pingable_hops_stops_the_run`.
- `stop_cancels_pending_resolve_and_discovery`.
- `invalid_interval_starts_nothing`: `interval = "abc"`, `start()` → `running == false`, `status` non vuoto, nessun engine (verificato da `poll() == false` e `hops.is_empty()`).
- `window_follows_live_and_clamps_to_range`: con campioni a `t = 0.0` e `t = 900.0` ed `elapsed` simulato, `go_live()` → fine 900, inizio 300; `set_view(-50.0)` → fine limitata a 0.0; `set_view(5000.0)` → fine limitata a 900.0.
- `visible_filters_by_search`: tre hop con indirizzi e hostname diversi; `search = "ROUTER"` → solo l'hop con hostname `router.local`.
- `alert_fires_above_threshold`: hop di destinazione con 10 campioni di cui 1 perso → `alert == true` con soglia 5 %; con 0 persi → `false`.
- `saved_roundtrip_keeps_hops_and_samples`: `to_saved` → `write_saved` → `read_saved` → `from_saved` → stessi ttl, indirizzi, hostname, statistiche e numero di campioni.
- `loaded_session_is_readonly_and_navigable`: `from_saved` → `readonly == true`, `poll()` non avvia nulla, `set_view` e `window()` funzionano.

- [ ] **Step 2: verificare che falliscano**

Run: `cd rust && cargo test session 2>&1 | tail -25`
Expected: FAIL (modulo assente).

- [ ] **Step 3: implementare** `session.rs`, `pub mod session;` in `lib.rs`, e rimuovere da `ui.rs` `record_result` e i test elencati (lasciare in `ui.rs` solo ciò che serve al guscio del Task 10).

- [ ] **Step 4: verificare che passino**

Run: `cd rust && cargo test 2>&1 | tail -15` e clippy. `ui.rs` deve compilare: se il guscio non è ancora scritto, lasciare `App` con i campi minimi e nessun test.

---

### Task 6: report testo, CSV e appunti

**Files:**
- Create: `rust/src/report.rs`
- Modify: `rust/src/lib.rs`

**Interfaces:**
- Consumes: `session::Session`, `mask::Masker`, `settings::Settings`.
- Produces:
  - `pub fn text_report(session: &Session, masker: &Masker, settings: &Settings) -> String`: intestazione con host mascherato, intervallo, durata; una riga per hop con `ttl`, indirizzo o hostname mascherato, loss %, ultimo/min/medio/max ms, jitter ms; riga `ALLARME: loss …` se `session.alert`.
  - `pub fn csv_report(session: &Session, masker: &Masker) -> String`: intestazione `ttl,address,hostname,loss_pct,last_ms,min_ms,avg_ms,max_ms,jitter_ms` e una riga per hop; i valori assenti sono vuoti.
  - `pub fn copy_to_clipboard(ctx: &egui::Context, text: String)` → `ctx.copy_text(text)`.

- [ ] **Step 1: scrivere i test che falliscono**

In `rust/src/report.rs`, modulo `tests`, con una `Session` costruita a mano (due hop, uno con hostname, campioni con un timeout):
- `text_report_lists_every_hop_with_masked_host`: con `Masker` che oscura `8.8.8.8`, il report contiene `ttl=2`, contiene `***`, non contiene `8.8.8.8`, e contiene `loss`.
- `text_report_marks_alert`: con `alert = true` il report contiene `ALLARME`.
- `csv_report_has_header_and_one_row_per_hop`: la prima riga è l'intestazione, poi una riga per hop, e i campi sono tanti quanti l'intestazione.
- `csv_report_leaves_missing_values_empty`: un hop senza campioni ha i campi numerici vuoti.

- [ ] **Step 2: verificare che falliscano**

Run: `cd rust && cargo test report 2>&1 | tail -20`
Expected: FAIL (modulo assente).

- [ ] **Step 3: implementare** `report.rs` e `pub mod report;` in `lib.rs`.

- [ ] **Step 4: verificare che passino**

Run: `cd rust && cargo test 2>&1 | tail -15` e clippy.

---

### Task 7: corsie per hop

**Files:**
- Create: `rust/src/charts/mod.rs`
- Create: `rust/src/charts/lanes.rs`
- Modify: `rust/src/lib.rs`

**Interfaces:**
- Consumes: `model::{HopData, Sample}`, `theme::Palette`, `settings::Settings`.
- Produces:
  - `charts::Bucket { pub t: f64, pub min_ms: f64, pub max_ms: f64, pub lost: bool }`.
  - `pub fn bucketize(samples: &VecDeque<Sample>, t0: f64, t1: f64, cols: usize) -> Vec<Option<Bucket>>`: colonna = `floor((t - t0) / (t1 - t0) * cols)`, limitata a `0..cols`; `t` del bucket è la media degli istanti; `min_ms`/`max_ms` in ms, `-1.0` se il bucket ha solo timeout; `lost` è vero se il bucket contiene almeno un timeout.
  - `charts::Thresholds { rtt_warn, rtt_bad, jitter_warn, jitter_bad, loss_warn, loss_bad: f64 }` con `impl From<&Settings>`.
  - `pub fn rtt_color(ms: f64, warn: f64, bad: f64, p: &Palette) -> Color32`, `pub fn pct_color(pct: f64, warn: f64, bad: f64, p: &Palette) -> Color32`: `ms < warn` → `p.ok`, `ms < bad` → `p.warn`, altrimenti `p.bad`.
  - `pub fn ms(seconds: f64) -> String` (`-` per valori negativi, altrimenti `{:.1}`), `pub fn pct(value: f64) -> String`.
  - `charts::lanes::Lanes` con `pub fn new() -> Self`, `pub fn update(&mut self, hops: &[HopData], view: (f64, f64), cols: usize, version: u64, gen: u64)`, `pub fn draw(&self, ui: &mut egui::Ui, palette: &Palette, th: &Thresholds, labels: &[String], selected: usize, sel: &mut usize) -> Option<Hover>`; `pub struct Hover { pub row: usize, pub text: String }`.
  - La chiave di cache è `(version, gen, t0, t1, cols, hops.len())`; `update` ricalcola solo se cambia. `draw` disegna una riga per hop (altezza 14 px, 2 px di distanza), etichetta a sinistra, celle colorate con `rtt_color(max_ms, …)`, croce su fondo `palette.chart_bg` quando `lost`; un clic sulla riga scrive l'indice in `*sel`; il tooltip esce da `Hover`.

- [ ] **Step 1: scrivere i test che falliscono**

In `rust/src/charts/mod.rs`, modulo `tests`:
- `bucket_keeps_the_peak`: 100 campioni con RTT 10 ms e uno con 900 ms in un bucket da 10 colonne → il bucket che contiene il picco ha `max_ms == 900.0`.
- `bucket_with_timeout_is_lost`: un bucket con un timeout e un RTT valido → `lost == true` e `max_ms` del campione valido.
- `bucket_outside_window_is_dropped`: un campione a `t` fuori da `(t0, t1)` non compare in nessun bucket.
- `bucketize_64x3600_is_bounded`: 64 hop × 3600 campioni in 200 colonne → `bucketize` per tutti gli hop in meno di 250 ms (misurato con `Instant`; soglia generosa per non essere sensibile al carico).
- `scale_colors_follow_thresholds`: `rtt_color(10.0, 30.0, 100.0, &Palette::dark()) == ok`, `rtt_color(50.0, …) == warn`, `rtt_color(150.0, …) == bad`.

In `rust/src/charts/lanes.rs`, modulo `tests`:
- `update_reuses_cache_when_key_is_unchanged`: due `update` con la stessa chiave non ricalcolano (verificato con un contatore di ricalcoli esposto da `pub fn recomputations(&self) -> u64`).
- `threshold_change_invalidates_cache`: `update` con `gen` diverso ricalcola.
- `row_index_maps_to_hop`: `Lanes::draw` su un'area finta non va in panico con zero hop e con tre hop.

- [ ] **Step 2: verificare che falliscano**

Run: `cd rust && cargo test charts 2>&1 | tail -25`
Expected: FAIL (modulo assente).

- [ ] **Step 3: implementare** `charts/mod.rs`, `charts/lanes.rs`, `pub mod charts;` in `lib.rs`.

- [ ] **Step 4: verificare che passino**

Run: `cd rust && cargo test 2>&1 | tail -15` e clippy.

---

### Task 8: gauge, barre e mini-mappa

**Files:**
- Create: `rust/src/charts/gauge.rs`
- Create: `rust/src/charts/bars.rs`
- Create: `rust/src/charts/minimap.rs`
- Modify: `rust/src/charts/mod.rs`

**Interfaces:**
- Consumes: `charts::{Bucket, Thresholds, bucketize, rtt_color, pct_color, ms, pct}`, `theme::Palette`, `model::HopData`.
- Produces:
  - `gauge::GaugeSpec { pub label: &'static str, pub unit: &'static str, pub min: f64, pub max: f64, pub warn: f64, pub bad: f64, pub decimals: u8 }`.
  - `gauge::GaugeAnim { shown: f64, ready: bool }` con `pub fn step(&mut self, target: f64, dt: f32) -> bool`: al primo passo parte da `target`; poi insegue con easing esponenziale (`shown += (target - shown) * (1 - exp(-dt * 10))`); restituisce `true` finché la differenza supera `1e-3` del fondo scala.
  - `pub fn draw(ui: &mut egui::Ui, spec: &GaugeSpec, value: f64, palette: &Palette)`: arco di fondo, bande verde/giallo/rosso tra `min`, `warn`, `bad`, `max`, arco del valore, numero grande al centro in monospace, etichetta sotto, minimo e massimo ai lati.
  - `bars::draw(ui: &mut egui::Ui, hops: &[HopData], palette: &Palette, th: &Thresholds, labels: &[String], selected: usize, sel: &mut usize)`: una barra orizzontale per hop con min/medio/max, colore del medio secondo `rtt_color`, clic che scrive in `*sel`.
  - `minimap::Minimap` con `pub fn new()`, `pub fn update(&mut self, hops: &[HopData], range: (f64, f64), cols: usize, version: u64, gen: u64)`, `pub fn draw(&self, ui: &mut egui::Ui, palette: &Palette, th: &Thresholds, range: (f64, f64), view: (f64, f64), target: &mut Option<f64>)`: mostra tutta la sessione, evidenzia la finestra attiva, e un clic o trascinamento scrive in `*target` la fine della finestra richiesta.

- [ ] **Step 1: scrivere i test che falliscono**

In `gauge.rs`, modulo `tests`:
- `first_step_snaps_to_target`: `step(42.0, 0.016)` → `shown == 42.0` e restituisce `false`.
- `easing_moves_towards_target_without_overshoot`: dopo un passo da 0 verso 100, `0 < shown < 100`; dopo molti passi `shown` si avvicina a 100 e `step` restituisce `false`.
- `value_is_clamped_to_scale`: `step(500.0, …)` con scala 0..100 → `shown` non supera `max` nel disegno (la funzione `clamp_to_scale` è pubblica e testata).

In `minimap.rs`, modulo `tests`:
- `update_recomputes_only_on_key_change` (stesso contatore di `Lanes`).
- `scrub_target_is_clamped_to_range`: `clamp_target(5000.0, (0.0, 900.0)) == 900.0`.

- [ ] **Step 2: verificare che falliscano**

Run: `cd rust && cargo test gauge minimap bars 2>&1 | tail -25`
Expected: FAIL (moduli assenti).

- [ ] **Step 3: implementare** i tre moduli e le dichiarazioni in `charts/mod.rs`.

- [ ] **Step 4: verificare che passino**

Run: `cd rust && cargo test 2>&1 | tail -15` e clippy.

---

### Task 9: linea di dettaglio e icone

**Files:**
- Create: `rust/src/charts/detail.rs`
- Create: `rust/src/icons.rs`
- Modify: `rust/src/charts/mod.rs`
- Modify: `rust/src/lib.rs`

**Interfaces:**
- Consumes: `model::HopData`, `theme::Palette`, `egui_plot::{Line, Points, MarkerShape, Plot, Legend}`.
- Produces:
  - `detail::LineMode { Wavy, Corners }`.
  - `pub fn curve(points: &[[f64; 2]], mode: LineMode) -> Vec<[f64; 2]>`: `Corners` restituisce i punti invariati; `Wavy` interpola con Catmull-Rom (4 punti per segmento) e mantiene il primo e l'ultimo punto.
  - `pub fn draw(ui: &mut egui::Ui, hop: &HopData, view: (f64, f64), mode: LineMode, palette: &Palette)`: grafico `egui_plot` con la linea RTT e le croci dei timeout sulla linea di zero.
  - `icons::Icon { Play, Pause, Target, Mask, Export, Settings, Sun, Moon }`, `pub fn paint(painter: &egui::Painter, icon: Icon, center: egui::Pos2, size: f32, color: Color32, stroke: f32)`, `pub fn button(ui: &mut egui::Ui, icon: Icon, tooltip: &str) -> egui::Response`.

- [ ] **Step 1: scrivere i test che falliscono**

In `detail.rs`, modulo `tests`:
- `corners_mode_is_identity`: `curve(&p, Corners) == p`.
- `wavy_mode_adds_points_and_keeps_ends`: con 3 punti, `curve(&p, Wavy).len() > 3`, il primo e l'ultimo coincidono con gli originali.
- `wavy_mode_is_monotonic_between_points`: con punti tutti crescenti su X, la curva resta compresa tra il minimo e il massimo di Y dei punti originali.

In `icons.rs`, modulo `tests`:
- `every_icon_paints_without_panic`: per ogni `Icon`, `paint` su un `Painter` di prova non va in panico (il `Painter` si ottiene da un `egui::Context` fittizio in un test; se l'API non lo consente, il test verifica solo che `Icon` abbia otto varianti).

- [ ] **Step 2: verificare che falliscano**

Run: `cd rust && cargo test detail icons 2>&1 | tail -25`
Expected: FAIL (moduli assenti).

- [ ] **Step 3: implementare** `detail.rs`, `icons.rs`, le dichiarazioni in `charts/mod.rs` e `pub mod icons;` in `lib.rs`.

- [ ] **Step 4: verificare che passino**

Run: `cd rust && cargo test 2>&1 | tail -15` e clippy.

---

### Task 10: guscio della finestra

**Files:**
- Modify: `rust/src/ui.rs`
- Modify: `rust/src/main.rs`
- Modify: `rust/examples/screenshot.rs`

**Interfaces:**
- Consumes: tutto ciò che i task 1–9 producono.
- Produces:
  - `ui::Options { pub host: Option<String>, pub autostart: bool, pub selected: usize, pub size: (f32, f32), pub exit_after: Option<Duration>, pub theme: Option<Theme> }` con `impl Default` (host `None`, `autostart: false`, `selected: 0`, `size: (1280.0, 800.0)`, `exit_after: None`, `theme: None`).
  - `ui::App { sessions: Vec<Session>, active: usize, next_id: u64, settings: Settings, settings_gen: u64, masker: Masker, show_settings: bool, lanes: Lanes, minimap: Minimap, gauges: [GaugeAnim; 3], line_mode: LineMode, theme_anim: Option<(Palette, Palette, Instant)>, export_path: String, save_path: String, opened: Option<Instant>, autostart: bool, exit_after: Option<Duration> }` con `pub fn new(options: Options) -> Self`.
  - `impl eframe::App for App`: `fn ui(&mut self, ui: &mut egui::Ui, frame: &mut eframe::Frame)` e `fn on_exit(&mut self, _gl: Option<&eframe::glow::Context>)` (salva le impostazioni).
  - `main.rs`: flag `--exit-after <secondi>` per la GUI; senza flag la GUI non si chiude da sola. `--ping` e `--traceroute` invariati.
  - `examples/screenshot.rs`: opzione `--theme <dark|yellow>`.

- [ ] **Step 1: scrivere i test che falliscono**

In `rust/src/ui.rs`, modulo `tests`:
- `app_starts_with_one_session_and_dark_theme`: `App::new(Options::default())` → una sessione, `settings.theme == Theme::Dark`.
- `theme_option_overrides_settings`: con `theme: Some(Theme::Yellow)` → `settings.theme == Theme::Yellow`.
- `add_and_close_session`: `add_session()` → due sessioni; `close_session(0)` → una, e la sessione chiusa non lascia engine (verificato da `sessions.len()` e `running == false`).
- `settings_change_bumps_generation`: `apply_settings(Settings { rtt_warn_ms: 50.0, ..Default::default() })` → `settings_gen` incrementato e `masker` ricostruito.

- [ ] **Step 2: verificare che falliscano**

Run: `cd rust && cargo test ui 2>&1 | tail -25`
Expected: FAIL.

- [ ] **Step 3: implementare**

- `ui.rs`: barra in alto (titolo, host, intervallo, Avvia/Pausa con icona, Maschera, Esporta, Impostazioni, toggle tema a destra), schede delle sessioni con "+" e chiusura, tabella hop in alto (monospace per i numeri, ricerca, riga rossa se `alert`), corsie al centro, barra della timeline (slider, ◀ ▶, Live) con mini-mappa, tre gauge in basso, finestra impostazioni, pannello export (percorso + CSV + copia report + salva sessione + carica sessione).
- Transizioni: cambio tema interpolato in 200 ms con `Palette::mix`; comparsa riga con dissolvenza; gauge con `GaugeAnim::step`; cambio scheda con dissolvenza breve.
- Repaint: `request_repaint_after(50 ms)` se una sessione è attiva, `16 ms` se un'animazione è in corso, immediata se `poll()` ha restituito `true`; da fermo nessuna repaint.
- `main.rs` ed `examples/screenshot.rs` come nelle interfacce.

- [ ] **Step 4: verificare che passino**

Run: `cd rust && cargo test 2>&1 | tail -15`, clippy, e `cd rust && cargo build --release 2>&1 | tail -3`.

---

### Task 10b: firma nell'angolo e correzioni dopo revisione

**Files:**
- Modify: `rust/src/ui.rs`
- Modify: `rust/src/charts/gauge.rs` (solo l'accessore del valore mostrato)
- Modify: `rust/src/charts/detail.rs` (solo il parametro di altezza)

**Interfaces:**
- Consumes: il guscio del Task 10.
- Produces:
  - `ui::CREDIT: &str = "written by reverseloop-dev"`, mostrata in alto a destra accanto al toggle del tema: corsivo, grigio attenuato (`palette.muted`) su fondo nero, font piccolo, in entrambi i temi.
  - `gauge::GaugeAnim::value(&self) -> f64` (il valore mostrato, già animato).
  - `detail::draw(ui, hop, view, mode, palette, height: f32)`.

- [ ] **Step 1: test che falliscono**

In `ui.rs`: `credit_text_is_english_and_italic` verifica che `CREDIT == "written by reverseloop-dev"`; `app_uses_injected_settings` verifica che con `Options { settings: Some(Settings::default()), .. }` il tema sia `Theme::Dark` anche se su disco c'è altro. In `gauge.rs`: `value_follows_shown` verifica che dopo `step(42.0, 0.016)` `value() == 42.0`.

- [ ] **Step 2: implementare**

- `Options` guadagna `pub settings: Option<Settings>`: se `Some`, `App::new` usa quelle invece di `settings::load()`. Il test `app_starts_with_one_session_and_dark_theme` passa `Some(Settings::default())` e non dipende più dal disco.
- I gauge usano `GaugeAnim::value()` per il valore disegnato, così l'arco segue l'animazione.
- `detail::draw` riceve l'altezza dal chiamante (niente più 160 px fissi).
- La firma va disegnata in alto a destra, a sinistra del toggle del tema, con `egui::Frame` a fondo nero, margine interno 4/8 px, raggio 4 px, testo `RichText` in corsivo, colore `palette.muted`, dimensione 11 px.

- [ ] **Step 3: verificare**

Run: `cd rust && cargo test 2>&1 | tail -10`, `cd rust && cargo clippy --all-targets -- -D warnings 2>&1 | tail -5`, `cd rust && cargo build --release 2>&1 | tail -3`, `cd rust && timeout 90 ./target/release/pingnoo-renew --exit-after 5; echo "exit=$?"`
Expected: tutto verde, GUI che si chiude con exit 0 e stderr vuoto.

---

### Task 10c: layout dei grafici e corsie di jitter

**Files:**
- Modify: `rust/src/charts/mod.rs`, `rust/src/charts/lanes.rs`
- Modify: `rust/src/ui.rs`

**Interfaces:**
- Consumes: il guscio del Task 10 e i grafici del Task 7.
- Produces:
  - `charts::Metric { Rtt, Jitter }`.
  - `pub fn jitter_series(samples: &VecDeque<Sample>) -> Vec<(f64, Option<f64>)>`: `(t, jitter_ms)` con `None` dove manca uno dei due campioni consecutivi.
  - `pub fn bucketize_metric(samples, t0, t1, cols, metric: Metric) -> Vec<Option<Bucket>>`.
  - `lanes::Lanes::new(metric: Metric)`; `update` e `draw` conservano le firme attuali; le soglie usate sono quelle della metrica.

- [ ] **Step 1: test che falliscono**

- `jitter_series_computes_absolute_deltas`: campioni 10, 20, 15 ms → jitter 10, 5 ms; un timeout in mezzo produce `None` e non azzera la catena successiva.
- `jitter_lane_uses_jitter_thresholds`: con soglie jitter 10/30, un bucket da 20 ms è giallo mentre con soglie RTT 30/100 sarebbe verde.
- `ui::tests`: un test che verifica che la tabella espone una riga per ogni hop visibile (con 10 hop, 10 righe) e che l'area della linea di dettaglio ha un'altezza minima di 120 px.

- [ ] **Step 2: implementare**

- Corsie di jitter sotto le corsie RTT, con titolo "Jitter per hop".
- Area centrale divisa in due: sopra lo `ScrollArea` con corsie RTT, legenda, corsie di jitter e barre; sotto una fascia fissa di almeno 220 px con la linea di dettaglio dell'hop selezionato e il toggle Ondulata/Spigoli. La linea di dettaglio e la legenda non devono mai finire sotto la piega.
- Tabella hop: deve mostrare tutte le righe degli hop visibili dentro il suo `ScrollArea`; verificare con uno scatto che con 10 hop se ne vedano almeno 6 senza scorrere.

- [ ] **Step 3: verificare**

Run: `cd rust && cargo test 2>&1 | tail -10`, `cd rust && cargo clippy --all-targets -- -D warnings 2>&1 | tail -5`, `cd rust && cargo build --release --example screenshot 2>&1 | tail -3`, poi due scatti a 1280×800 (dark e yellow) e controllo visivo di tabella, legenda, corsie di jitter e linea di dettaglio.

---

### Task 16: passaggio del designer

**Files:** nessuna modifica al codice in questa fase.

**Interfaces:**
- Consumes: la galleria di screenshot e la finestra funzionante.
- Produces: una lista di proposte visive, ognuna con prima e dopo descritti, da sottoporre all'utente.

- [ ] **Step 1: revisione visiva**

Il designer guarda gli screenshot della galleria e la finestra reale, e valuta: leggibilità, gerarchia visiva, contrasto nei due temi, spaziature, coerenza di icone e raggi, chiarezza di corsie, gauge, legenda e timeline.

- [ ] **Step 2: proposte**

Ogni proposta indica: elemento interessato, problema, modifica consigliata, effetto atteso. Nessuna modifica viene applicata in questa fase. Le proposte sono ordinate per impatto.

- [ ] **Step 3: decisione dell'utente**

L'utente sceglie quali proposte accettare. Le proposte rifiutate si archiviano nel registro con il motivo.

- [ ] **Step 4: applicazione**

Solo le proposte accettate diventano modifiche del fixer, ciascuna con uno scatto di verifica prima e dopo.

---

### Task 15: revisione finale e ciclo di correzione

**Files:** tutti quelli che la revisione segnala.

**Interfaces:**
- Consumes: l'albero completo (codice, test, strumenti, screenshot, README, AppImage).
- Produces: un verbale di revisione, le correzioni e un secondo verbale che le conferma.

- [ ] **Step 1: revisione completa con il revisore più capace**

Un revisore fresco legge l'intero albero e riferisce per gravità: difetti funzionali, bug di logica, colli di bottiglia, violazioni della specifica, test mancanti, difetti grafici negli screenshot, errori nel README. Ogni rilievo indica file e riga e come riprodurlo.

- [ ] **Step 2: correzione**

Ogni rilievo grave o importante diventa una correzione mirata del fixer proprietario del file, con il test che la copre quando il rilievo è logico.

- [ ] **Step 3: revisione di conferma**

Un revisore verifica solo le correzioni e gli eventuali nuovi difetti introdotti. Se restano rilievi aperti si torna allo Step 2.

- [ ] **Step 4: chiusura**

Il ciclo si chiude quando la revisione di conferma non segnala nulla di grave o importante. Tetto: cinque giri; se al quinto resta qualcosa, si riporta all'utente cosa resta e perché, senza spingere.

---

### Task 17: pannello Logstalgia accanto alla tabella

**Files:**
- Create: `rust/src/charts/pong.rs`
- Modify: `rust/src/charts/mod.rs`, `rust/src/ui.rs`

**Interfaces:**
- Consumes: `model::HopData`, `theme::Palette`, `charts::Thresholds`, `charts::rtt_color`.
- Produces:
  - `charts::pong::Pong` con `new()`, `update(&mut self, hop: &HopData)` (spawna una pallina per ogni campione nuovo di quell'hop, al più 40 attive, le più vecchie scartate), `draw(&self, ui, palette, th, label_destra: &str)`.
  - **Resa fedele a Logstalgia**: fondo scuro con una griglia tenue; in alto una striscia di log a carattere monospazio che scorre da destra a sinistra con le ultime sonde dell'hop selezionato (`seq N · 12.3 ms` oppure `seq N · perso`), con dissolvenza ai bordi; due palette verticali arrotondate, a sinistra «noi» e a destra l'indirizzo dell'hop, che si muovono in verticale per intercettare la pallina; ogni sonda è una pallina con una posizione verticale propria, che viaggia da sinistra a destra e torna (andata+ritorno = RTT, con un minimo di ~60 ms per restare visibile e un tetto per non restare appesa), lasciando una breve scia che sfuma; colore della pallina con `rtt_color(rtt_ms, warn, bad, palette)`, timeout con `palette.lost` e la pallina che arriva a destra e si dissolve senza tornare. Mentre ci sono palline o testo in movimento la finestra chiede repaint ravvicinata.

- [ ] **Step 1: test che falliscono**

- `ball_position_maps_elapsed_to_round_trip`: dato un istante e una pallina con RTT noto, la posizione va da 0 a 1 (andata) e torna a 0 (ritorno), limitata a 0..=1.
- `lost_ball_never_returns`: una pallina persa raggiunge 1 e non torna mai.
- `balls_are_capped`: dopo 100 campioni, le palline attive sono al più 40.

- [ ] **Step 2: implementare** `pong.rs`, `pub mod pong;` in `charts/mod.rs`, e il pannello in `ui.rs`: nella sezione della tabella hop, la tabella sta a sinistra e il pannello a destra, con lo stesso spazio in altezza; il pannello mostra le due palette e le palline dell'hop selezionato, e il nome dell'hop a destra.

- [ ] **Step 3: verificare**

Run: `cd rust && cargo test 2>&1 | tail -8`, `cd rust && cargo clippy --all-targets -- -D warnings 2>&1 | tail -5`, due scatti (dark e yellow) con una sessione attiva e l'hop selezionato: apri i PNG e controlla che le palline rimbalzino tra le due palette con i colori giusti.

- [ ] **Step 4: screenshot, README e release**

- Scatto del pannello in `docs/screenshots/pong.png` (con frecce numerate dove servono), didascalia in `README.md` e `README.en.md`, e menzione della nuova funzione e dello zoom del grafico di dettaglio nelle due lingue.
- Ricompilazione dell'AppImage sull'host (`distrobox-host-exec ... bash rust/packaging/appimage.sh`), prova su host e nel container, e sostituzione dell'asset nella release `v0.2.0`.
- Commit unico su `main` (amend + force push) con codice, screenshot e README aggiornati.

---

### Task 18: colori di pallina e scia secondo i millisecondi e la legenda

**Files:**
- Modify: `rust/src/charts/pong.rs` (solo se serve a rendere coerente il colore)

**Regola di colore (la legenda RTT è la fonte unica):**
- Le soglie sono quelle della legenda accanto alle corsie: `rtt_warn_ms = 30`, `rtt_bad_ms = 100` (modificabili dalle impostazioni).
- Verde: RTT < 30 ms; giallo: 30 ms ≤ RTT < 100 ms; rosso: RTT ≥ 100 ms.
- Pacchetto perso / timeout: grigio `palette.lost`, che nella legenda è il colore della croce dei pacchetti persi.
- RTT non valido (negativo, sentinella `-1.0`, non finito): trattato come perso.
- La pallina e la sua scia usano **lo stesso identico colore**, calcolato con `rtt_color(rtt_ms, th.rtt_warn, th.rtt_bad, palette)`: mai colori diversi tra pallina e scia.
- Ogni hop colora le proprie palline in base al proprio RTT: con più hop si vedono palline di colore diverso a seconda della latenza di ciascun hop.
- Il colore non dipende dal tema in modo diverso dalla legenda: la palette (`ok`/`warn`/`bad`/`lost`) è quella del tema corrente, quindi pallina e legenda restano allineati anche cambiando tema.

**Rendering:**
- Pallina: nucleo luminoso + alone morbido del colore di soglia (già presente), con un punto quasi bianco al centro.
- Scia: nastro continuo dello stesso colore, che sfuma dalla coda alla testa; la coda è la più sbiadita (già presente).
- Nube al rimbalzo: dello stesso colore della pallina.

**Test:**
- `rtt_color` mappa già i tre intervalli e i confini (già coperto in `charts`); aggiungi in `pong.rs` un test che verifica che pallina e scia leggano lo stesso colore per lo stesso `rtt_ms`, e che un `rtt_ms` nullo/negativo finisca su `palette.lost`.

**Verifica visiva:** scatti in dark e yellow con hop a latenze diverse; controllare che i colori di pallina e scia coincidano con la legenda e che i pacchetti persi siano grigi.

---

### Task 14: pubblicazione sul repo remoto

**Files:** nessuno nel progetto.

**Interfaces:**
- Consumes: l'albero completo e verificato.
- Produces: il repo `https://github.com/reverseloop-dev/rust-pingnoo-renew` aggiornato.

- [ ] **Step 1: chiarire l'accesso** — come si raggiunge il container Kali (docker, ssh, altro) e con quali credenziali; il repo è privato (404 da fuori).
- [ ] **Step 2: verificare l'albero** — `cargo test`, clippy, build release, AppImage ricostruita e provata.
- [ ] **Step 3: pubblicare** — solo dopo conferma esplicita dell'utente, perché è un'azione con effetti fuori dal lavoro locale.

---

### Task 11: screenshot annotati, verifica visiva e prestazioni

**Files:**
- Modify: `rust/examples/screenshot.rs` (opzioni per lo stato da fotografare)
- Modify: `rust/src/ui.rs` (solo i campi di `Options` e i ganci che servono a preparare lo stato; niente modifiche al layout)
- Create: `tools/annotate-screenshot.py`
- Create: `docs/screenshots/*.png`

**Interfaces:**
- Consumes: il binario release del Task 10, ImageMagick 7, Python 3 con Pillow 12.
- Produces: una galleria di screenshot annotati e un rapporto di prestazioni.

- [ ] **Step 1: estendere l'esempio di cattura**

Aggiungere a `examples/screenshot.rs` le opzioni che preparano lo stato da fotografare, ognuna con il suo campo in `ui::Options`: `--settings` (apre la finestra impostazioni), `--mask` (attiva il masking), `--line <wavy|corners>`, `--discovery <secondi>` (fotografa la scoperta in corso, fermando l'attesa a quel punto), `--sessions <n>` (apre n sessioni), `--export` (apre il pannello export), `--timeline <secondi>` (sposta la fine della finestra indietro nel tempo), `--settings-file <percorso>` (carica le impostazioni da un file JSON), `--ppi <f32>` (imposta `pixels_per_point`, default 1.0; la galleria usa 2.0 per avere testo nitido). I campi nuovi di `Options` hanno default che non cambiano il comportamento attuale.

- [ ] **Step 2: scrivere `tools/annotate-screenshot.py`**

Script Python con Pillow, invocato come `python3 tools/annotate-screenshot.py <ingresso.png> <uscita.png> --crop x,y,w,h --arrow x1,y1,x2,y2 --badge n ...` (ripetibile). Disegna: ritaglio, frecce con punta piena e spessore 3 px, un cerchietto numerato vicino alla punta, e salva il PNG. Le coordinate sono in pixel dell'immagine di ingresso. Lo script deve funzionare su entrambi i temi (colore della freccia: bianco con bordo scuro in dark, nero con bordo chiaro in chiaro, deciso da `--theme`).

- [ ] **Step 3: produrre la galleria**

Regole di chiarezza: scatti a `--size 1600x1000 --ppi 2.0` (nitidezza doppia), mai ridimensionati; ogni scatto di dettaglio è un ritaglio dell'area interessata, non la finestra intera; le frecce vanno solo dove il particolare non si spiega da solo.

Elenco degli scatti, ognuno in `docs/screenshots/` con il nome indicato:

| file | contenuto | annotazioni |
|---|---|---|
| `main-dark.png` | finestra intera, tema scuro | nessuna |
| `main-yellow.png` | finestra intera, tema giallo | nessuna |
| `menu.png` | barra dei comandi, ritaglio | frecce su Avvia/Pausa, Maschera, Esporta, Impostazioni, firma, toggle tema |
| `tabs.png` | schede delle sessioni, ritaglio | frecce sulle due schede e sul "+" |
| `hops.png` | tabella hop, ritaglio | frecce su riga selezionata, riga in allarme, colonna jitter |
| `masking.png` | tabella con masking attivo, ritaglio | frecce su IP pubblico mascherato e IP privato visibile |
| `lanes-dark.png` | corsie RTT, ritaglio, tema scuro | frecce su cella verde, gialla, rossa, croce di pacchetto perso |
| `lanes-yellow.png` | corsie RTT, ritaglio, tema giallo | stesse frecce |
| `legend.png` | legenda delle soglie, ritaglio | frecce sulle tre soglie e sulla croce dei persi |
| `jitter-lanes.png` | corsie di jitter, ritaglio | frecce su una cella di jitter alto e su una di jitter basso |
| `bars.png` | barre RTT per hop, ritaglio | frecce su barra min–max e marcatore del medio |
| `detail-wavy.png` | linea di dettaglio ondulata, ritaglio | freccia su un picco |
| `detail-corners.png` | linea di dettaglio a spigoli, ritaglio | freccia sullo stesso picco |
| `gauge-rtt.png` | un solo gauge, il RTT medio, ritaglio grande | frecce su banda verde, gialla, rossa, valore al centro, etichetta con unità, minimo e massimo |
| `gauge-loss.png` | un solo gauge, la loss, ritaglio grande | frecce sulle stesse parti |
| `gauge-jitter.png` | un solo gauge, il jitter, ritaglio grande | frecce sulle stesse parti |
| `gauges-yellow.png` | i tre gauge, ritaglio, tema giallo | nessuna |
| `timeline.png` | slider e mini-mappa, ritaglio | frecce su finestra attiva nella mini-mappa e pulsante Live |
| `discovery.png` | anteprima della scoperta in corso, ritaglio | freccia sulla barra di avanzamento |
| `settings.png` | finestra impostazioni | frecce su soglie, regex, elenco delle regex non valide |
| `export.png` | pannello export | frecce su Esporta CSV, Copia report, Salva sessione, Carica sessione |
| `cli.png`, `appimage.png` | rigenerati | nessuna |

Expected: tutti i file presenti, ognuno con dimensioni sensate: i ritagli non vuoti e leggibili a dimensione reale, la finestra intera 3200×2000 pixel.

- [ ] **Step 4: controllo visivo**

Aprire ogni PNG e verificare: fondo nero dell'area grafici in dark, colori leggibili in chiaro, croci sui pacchetti persi, gauge con bande e numero al centro, legenda con le soglie, frecce che puntano davvero al particolare descritto. Correggere le coordinate e rigenerare finché ogni freccia è sul bersaglio.

- [ ] **Step 5: misura del costo per frame**

Run: `cd rust && cargo test --release bucketize_64x3600_is_bounded -- --nocapture` e riportare il tempo misurato.
Expected: sotto 250 ms in debug, e in release ben sotto.

- [ ] **Step 6: nessun I/O sul thread UI**

Run: `cd rust && grep -n "write_saved\|save_to\|getnameinfo\|to_socket_addrs" src/ui.rs src/session.rs src/dns.rs`
Expected: le chiamate compaiono solo in `dns.rs` (thread worker), in `session.rs` come funzioni chiamate da thread, mai nel corpo di `App::ui`.

---

### Task 11b: prova funzionale completa

**Files:** nessuna modifica al codice, salvo difetti trovati (che vanno segnalati e corretti).

**Interfaces:**
- Consumes: il binario release, l'esempio `screenshot`, la CLI.
- Produces: un verbale di prova con esito per ogni voce.

- [ ] **Step 1: eseguire la checklist e riportare l'esito voce per voce**

| voce | come si prova | esito atteso |
|---|---|---|
| avvio GUI | `./target/release/pingnoo-renew --exit-after 5` | exit 0, stderr vuoto |
| scoperta e ping | sessione su `127.0.0.1` con attesa di 20 s, poi scatto | tabella con hop, corsie con celle, gauge con valori |
| sessioni in parallelo | `--sessions 2` | due schede, entrambe con dati |
| timeline | `--timeline 120` | finestra spostata indietro, mini-mappa con la finestra evidenziata |
| linea di dettaglio | `--line wavy` e `--line corners` | due rese diverse dello stesso hop |
| masking | `--mask` | IP pubblico `***`, IP privato visibile |
| impostazioni | `--settings` | finestra aperta, soglie e regex visibili |
| export | `--export` | pannello con i quattro pulsanti |
| CSV e report | prova da CLI o da test | file con intestazione e una riga per hop |
| salva e carica sessione | roundtrip su file | sessione ricaricata in sola lettura, timeline navigabile |
| persistenza impostazioni | `settings::save` poi `load` | valori identici |
| CLI | `--traceroute 127.0.0.1` e `--ping 127.0.0.1 --count 3` | righe attese, exit 0 |
| AppImage | ricostruita e provata | CLI e GUI con exit 0 |
| test e clippy | `cargo test`, `cargo clippy --all-targets -- -D warnings` | verdi |

- [ ] **Step 2: correggere ciò che non passa**

Ogni voce fallita diventa una correzione mirata, con il test che la copre, e la checklist si ripete finché tutte le voci passano.

---

### Task 12: README in italiano e in inglese

**Files:**
- Modify: `README.md`
- Create: `README.en.md`

**Interfaces:**
- Consumes: gli screenshot del Task 11.
- Produces: due README con la stessa struttura.

- [ ] **Step 1: scrivere `README.md` in italiano**

Regole di stile: chiaro e non monotono, con molti screenshot; ogni immagine ha una didascalia sotto che dice cosa guardare e, dove ci sono frecce, cosa indica ogni numero; i confronti dark/yellow stanno affiancati; badge colorati in cima; niente muri di testo.

Struttura:
1. Intestazione: logo centrato, badge (licenza GPLv3, Rust, Linux, AppImage), link di lingua `README.en.md`.
2. Che cos'è, in tre righe.
3. Galleria: finestra intera nei due temi affiancate.
4. La finestra, sezione per sezione, ognuna con il suo screenshot di dettaglio e la didascalia: barra dei comandi (`menu.png`), schede delle sessioni (`tabs.png`), tabella hop (`hops.png`), corsie RTT (`lanes-dark.png`, `lanes-yellow.png`), legenda (`legend.png`), corsie di jitter (`jitter-lanes.png`), barre (`bars.png`), linea di dettaglio ondulata e a spigoli (`detail-wavy.png`, `detail-corners.png`), gauge uno per volta (`gauge-rtt.png`, `gauge-loss.png`, `gauge-jitter.png`, `gauges-yellow.png`), timeline e mini-mappa (`timeline.png`), anteprima della scoperta (`discovery.png`).
5. Mascheramento degli host, con `masking.png`.
6. Report, export e sessioni salvate, con `export.png`.
7. Riga di comando, con `cli.png`.
8. AppImage, con `appimage.png`.
9. Parti tecniche in menu a tendina `<details>`: compilazione dal sorgente; test; packaging dell'AppImage; come funziona il socket ping; formato del CSV e del file di sessione; impostazioni salvate; prestazioni e scelte per la fluidità; limiti noti.
10. Requisiti Linux: socket ping non privilegiato, `net.ipv4.ping_group_range`, nota sulla precisione dei timestamp.
11. Licenza e crediti.

- [ ] **Step 2: scrivere `README.en.md` in inglese**

Stessa struttura, stesse immagini, stesse didascalie tradotte, con il link di lingua verso `README.md`.

- [ ] **Step 3: verificare i link e le immagini**

Run: `grep -c "<details>" README.md README.en.md && grep -n "README.en.md" README.md && grep -n "](README.md)" README.en.md && for f in $(grep -oE 'docs/screenshots/[a-z0-9._-]+\.png' README.md README.en.md | cut -d: -f2 | sort -u); do test -f "$f" || echo "MANCA $f"; done`
Expected: i due README hanno ciascuno almeno otto `<details>`, entrambi i link di lingua presenti, nessuna riga "MANCA".

---

### Task 13: AppImage e verifica finale

**Files:**
- Modify: `rust/packaging/appimage.sh` (solo se serve)
- Create: `pingnoo-renew-x86_64.AppImage` (artefatto, non versionato)

**Interfaces:**
- Consumes: il binario release e lo script di packaging esistente.
- Produces: un AppImage costruito e provato.

- [ ] **Step 1: costruire**

Run: `bash rust/packaging/appimage.sh 2>&1 | tail -5`
Expected: `pingnoo-renew-x86_64.AppImage` nella root del repo, exit 0.

- [ ] **Step 2: provare la CLI dentro l'AppImage**

Run: `./pingnoo-renew-x86_64.AppImage --traceroute 127.0.0.1 --max-hops 3 2>&1 | tail -10`
Expected: righe `ttl=…` ed exit 0.

- [ ] **Step 3: provare la GUI dentro l'AppImage**

Run: `timeout 60 ./pingnoo-renew-x86_64.AppImage --exit-after 5; echo "exit=$?"`
Expected: la finestra si apre e si chiude da sola, `exit=0`, stderr vuoto.

- [ ] **Step 4: prova finale dell'albero**

Run: `cd rust && cargo test 2>&1 | tail -5 && cargo clippy --all-targets -- -D warnings 2>&1 | tail -3`
Expected: tutto verde.

---

## Self-review

- Copertura della specifica: temi (Task 1, 10), impostazioni e persistenza (Task 2, 10), masking (Task 3, 10), reverse DNS (Task 4, 5), sessioni e timeline (Task 5, 10), report ed export (Task 6, 10), corsie e scala colori (Task 7), gauge, barre, mini-mappa (Task 8), linea di dettaglio e icone (Task 9), guscio e transizioni (Task 10), verifica e prestazioni (Task 11), README (Task 12), AppImage (Task 13).
- I tipi sono coerenti tra i task: `Session`, `Masker`, `Settings`, `Palette`, `Thresholds`, `Bucket`, `Lanes`, `Minimap`, `GaugeSpec`, `GaugeAnim`, `LineMode`, `Icon`, `SavedSession`, `SavedHop` sono definiti una volta sola nei rispettivi task e consumati con gli stessi nomi.
- Nessun task scrive in `engine.rs`, `socket.rs`, `probe.rs`, `icmp.rs`, `cli.rs`.
- I sei punti del Review Focus hanno ciascuno un test nel task che possiede il codice.
