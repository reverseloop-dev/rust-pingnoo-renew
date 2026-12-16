# Esporta grafici (PNG) + snapshot web offline — Piano di implementazione

> **For agentic workers:** REQUIRED SUB-SKILL: superpowers:subagent-driven-development (recommended) or superpowers:executing-plans. Steps use checkbox (`- [ ]`) syntax. **Nota ambiente:** le modifiche di codice vanno delegate al subagent `fixer` (AGENTS.md); ogni task termina con `cargo test` + `cargo clippy --all-targets -- -D warnings` verdi. Il repo non è git: niente commit/worktree, si verifica per file + comandi.

**Goal:** Sostituire "Esporta 3D" (Archify) con "Esporta grafici" (PNG, range temporale custom con data/ora, intestazione `il mio host → target`), e aggiungere alla dashboard web il download di uno snapshot HTML offline.

**Architecture:** L'export PNG riusa le funzioni di disegno dei grafici (che già accettano un `view` esplicito) in una "modalità export" in-app: un grafico alla volta a schermo pieno, `request_screenshot` → `ColorImage` → `png` crate → file. Lo snapshot web serve una variante della `PAGE` con lo snapshot incorporato e niente `fetch`.

**Tech Stack:** Rust 2021, eframe 0.38/egui, `png` 0.18 (già in `Cargo.lock`), nessuna altra dipendenza nuova.

**Spec:** `docs/superpowers/specs/2026-12-16-esporta-grafici-design.md`

## Global Constraints

- Nessuna dipendenza nuova oltre a `png = "0.18"` (già presente in `Cargo.lock` come transitiva).
- Timestamp UTC nel formato `AAAA-MM-GG HH:MM:SS` (spazio, non `T`).
- Fonte intestazione = stringa letterale `il mio host`; target = `session.host`.
- Nomi file fissi: `rtt.png`, `jitter.png`, `barre.png`, `dettaglio.png`, `gauge.png`, `timeline.png`.
- Validazione: `cd rust && cargo test` + `cargo clippy --all-targets -- -D warnings`.
- Unità: `HopData` tiene min/avg/max/last/jitter in **secondi**; i campioni `Sample { t: f64, rtt: Option<f64> }` sono (secondi dall'avvio, rtt in secondi).
- Lingua UI: italiano.

## Review Focus

Le cinque condizioni che più facilmente rompono l'uso reale, non coperte dal design esplicito:

1. **Sessione senza campioni nel range** (o range vuoto): `windowed_bar_stats`/`windowed_gauge_stats` non devono fare `unwrap`/NaN. Test in Task 2.
2. **`started_epoch` assente** (sessione mai avviata o salvata senza epoch): l'intestazione non deve fare panic; mostra `--` al posto di data/ora. Test in Task 2.
3. **Cartella di output inesistente o non scrivibile**: lo stato riporta un errore, non un crash. Test in Task 3 (write_png su path inesistente → Err).
4. **Range con `fine < inizio` o fuori da `session.range()`**: la finestra di selezione lo impedisce (clamp ai cursori) e `Salva PNG` valida. Test in Task 4.
5. **Host con `</script>` (o `<` ) nello snapshot web**: il JSON incorporato deve essere escapato (`<` → `\u003c`) o il tag script si rompe. Test in Task 6.

---

## Struttura file

- **Crea** `rust/src/export_png.rs` — enum `ChartKind`, `format_utc`, stats finestrati, `write_png`, `PngExport` (stato macchina export).
- **Modifica** `rust/src/lib.rs` — `pub mod export_png;`.
- **Modifica** `rust/src/ui.rs` — pulsante + finestra "Esporta grafici", stato `png_export`, loop di rendering; rimozione Archify.
- **Modifica** `rust/src/web.rs` — route `/snapshot.html` + pulsante `Scarica HTML`.
- **Modifica** `rust/Cargo.toml` — `png = "0.18"`.
- **Modifica** `rust/examples/screenshot.rs` — flag `--export-png <dir>` per la verifica end-to-end.
- **Modifica** `README.md` / `README.en.md` — sezione "Esporta grafici", snapshot web, rimozione Archify.

---

### Task 1: Rimuovere Archify

**Files:**
- Modify: `rust/src/ui.rs` (pulsante ~856-862, `export_archify` 1483-1522, `archify_script` 2209-2221, `archify_route_json` 2223-2278, variante `FileJob::Archify` 137, ramo poll 617-622, test 3178-3210)
- Modify: `rust/src/lib.rs` (se serve: nessuna)

**Interfaces:**
- Produce: nessuna (solo rimozione). Il pulsante `Esporta 3D` e le funzioni Archify spariscono; il resto compila invariato.

- [ ] **Step 1: Rimuovi il pulsante e le funzioni Archify**

In `ui.rs`: elimina il blocco del pulsante (`ui.button("Esporta 3D").on_hover_text("Esporta la rotta in Archify")…` con la chiamata `self.export_archify()`), le tre funzioni `export_archify`, `archify_script`, `archify_route_json`, la variante `Archify(std::io::Result<()>)` in `FileJob`, e il ramo `FileJob::Archify(Ok(..))/Err(..)` in `poll_file_jobs`. Elimina i due test `archify_export_action_is_still_callable` e `archify_json_has_route_nodes_and_rtt_ms`.

- [ ] **Step 2: Verifica build, test e clippy**

Run: `cd rust && cargo build --release && cargo test && cargo clippy --all-targets -- -D warnings`
Expected: tutti exit 0; `grep -ri archify rust/src` non deve restituire nulla (fuori dai file di documentazione).

---

### Task 2: Modulo `export_png` — ChartKind, format_utc, stats finestrati

**Files:**
- Create: `rust/src/export_png.rs`
- Modify: `rust/src/lib.rs` (`pub mod export_png;`)

**Interfaces:**
- Produces (usati da Task 4, 5):
  - `pub enum ChartKind { Rtt, Jitter, Bars, Detail, Gauges, Timeline }` con `pub fn label(self) -> &'static str` (`"Corsie RTT"`, `"Corsie jitter"`, `"Barre RTT"`, `"Linea di dettaglio"`, `"Gauge"`, `"Timeline"`), `pub fn file_name(self) -> &'static str` (`"rtt.png"`, `"jitter.png"`, `"barre.png"`, `"dettaglio.png"`, `"gauge.png"`, `"timeline.png"`), `pub const ALL: [ChartKind; 6]`.
  - `pub fn format_utc(epoch_secs: u64) -> String` → `"AAAA-MM-GG HH:MM:SS"` UTC.
  - `pub fn windowed_bar_stats(hops: &[HopData], range: (f64, f64)) -> Vec<Option<(f64, f64, f64)>>` → per hop `Some((min_s, avg_s, max_s))` sui campioni con `t ∈ [range.0, range.1]` e `rtt` presente, oppure `None` se nessun campione nel range.
  - `pub fn windowed_gauge_stats(hop: &HopData, range: (f64, f64)) -> (f64, f64, f64)` → `(loss_pct, avg_ms, jitter_ms)` sui campioni con `t ∈ [range.0, range.1]`: loss_pct = 100 × campioni con `rtt == None` / totale nel range (0 se nessun campione); avg_ms = media dei `rtt` presenti × 1000 (−1.0 se nessun rtt); jitter_ms = media di |rtt_i − rtt_{i-1}| × 1000 fra i soli `rtt` presenti in ordine (saltando i `None`), 0 se meno di 2 rtt presenti.

- [ ] **Step 1: Test falliscono**

Scrivi in `export_png.rs` il `#[cfg(test)]` con questi test (comportamenti attesi dal design):
- `chart_kind_labels_and_filenames_are_italian` — per ogni variante `label()` e `file_name()` corrispondono ai valori sopra; `ALL.len() == 6`.
- `format_utc_renders_date_and_time` — `format_utc(0) == "1970-01-01 00:00:00"`, `format_utc(1_767_225_600) == "2026-01-01 00:00:00"` (epoch 2026-01-01 UTC), e `format_utc(1_767_225_600 + 3661) == "2026-01-01 01:01:01"`.
- `windowed_bar_stats_empty_range_returns_none` — con `HopData` senza campioni nel range → tutti `None`; nessun NaN.
- `windowed_gauge_stats_empty_hop_returns_sentinels` — hop vuoto → `(0.0, -1.0, 0.0)`.
- `windowed_stats_respect_the_range` — hop con campioni a `t=0,1,2,3` (rtt 1s,2s,3s,4s) e range `(1.0, 3.0)`: `windowed_bar_stats` = `Some((2.0, 2.5, 3.0))`; `windowed_gauge_stats` su rtt `[0.1,0.2,None,0.4]` nel range completo → loss 25, avg_ms 233.33…, jitter_ms = media |Δ| fra i tre rtt presenti.

- [ ] **Step 2: Run test → FAIL** (modulo non esiste o funzioni assenti)

- [ ] **Step 3: Implementa** `format_utc` (algoritmo giorni-civili: giorni dall'epoch → anno/mese/giorno, poi HH:MM:SS dal resto; ~12 righe, nessuna dipendenza), `windowed_bar_stats`, `windowed_gauge_stats` (loop sui `hop.samples`). `HopData` è in `crate::model`, `Sample` idem.

- [ ] **Step 4: Run test → PASS**

---

### Task 3: Scrittura PNG con la crate `png`

**Files:**
- Modify: `rust/Cargo.toml` (`png = "0.18"` in `[dependencies]`)
- Modify: `rust/src/export_png.rs` (`write_png`)

**Interfaces:**
- Produces: `pub fn write_png(path: &std::path::Path, image: &eframe::egui::ColorImage) -> std::io::Result<()>` — codifica RGBA8 (ColorType::Rgba), larghezza/altezza da `image.size`, `image.as_raw()` come byte.

- [ ] **Step 1: Test fallisce** — `png_roundtrip_writes_readable_file`: crea un `ColorImage` 4×3 con un pixel rosso (255,0,0,255) in (0,0) e gli altri neri, `write_png` su un path in `/tmp/opencode/`, poi rileggi con `png::Decoder` e assert: dimensione 4×3, pixel (0,0)==[255,0,0,255], pixel (1,0)==[0,0,0,255]. Secondo test `png_write_to_missing_dir_fails`: path in una cartella inesistente → `Err`.

- [ ] **Step 2: Run test → FAIL**

- [ ] **Step 3: Implementa** `write_png` con `png::Encoder` (`set_color(ColorType::Rgba)`, `set_depth(BitDepth::Eight)`, `write_header`, `write_image_data(image.as_raw())`). Converti gli errori `png` in `std::io::Error`.

- [ ] **Step 4: Run test → PASS**

---

### Task 4: Finestra "Esporta grafici" (selezione)

**Files:**
- Modify: `rust/src/ui.rs`

**Interfaces:**
- Consumes: `ChartKind::{ALL,label}`, `format_utc`, `windowed_*` (Task 2).
- Produces: stato in `App`:
  - `pub png_export: Option<PngExport>` (definito in Task 5; qui si popola con grafici selezionati + range + dir)
  - `pub show_png_export: bool`, `pub png_dir: String` (default `default_path("pingnoo-grafici")`), `pub png_range: (f64, f64)`, `pub png_charts: [bool; 6]` (default `[true; 6]`).

- [ ] **Step 1: Pulsante** — in `command_bar`, al posto del rimosso `Esporta 3D`, aggiungi `ui.button("Esporta grafici")` che imposta `self.show_png_export = true`.

- [ ] **Step 2: Finestra di selezione** — nuova `fn png_export_window(&mut self, ctx)` invocata in `App::ui` accanto a `settings_window`/`export_window`. Una `egui::Window::new("Esporta grafici").open(&mut open)…` con:
  - 6 checkbox, una per `ChartKind::ALL[i]` con `label()`, su `self.png_charts[i]`;
  - due `egui::Slider` `inizio`/`fine` su `self.png_range` con range `session.range().unwrap_or((0.0, 0.0))`, clamp `fine ≥ inizio`; sotto ogni slider un'etichetta `format_utc(started_epoch.unwrap_or(0).saturating_add(t as u64))` (se `started_epoch` è `None`, mostra `--`);
  - campo cartella `TextEdit::singleline(&mut self.png_dir)`;
  - pulsante `Salva PNG` (disabilitato se nessuna checkbox attiva o `png_dir` vuota o range vuoto).
  - Alla chiusura (`open == false`) `self.show_png_export = false`.
  - Su `Salva PNG`: costruisci `PngExport { charts, range, dir, .. }` (vedi Task 5), `self.png_export = Some(..)`, `self.show_png_export = false`.

- [ ] **Step 3: Test logica di validazione** — estrai la validazione in `fn png_export_valid(charts: &[bool; 6], dir: &str, range: (f64, f64)) -> bool` e test: `[false;6]` → false; dir vuota → false; `range.1 <= range.0` → false; caso buono → true.

- [ ] **Step 4: Run `cargo test` + `cargo clippy --all-targets -- -D warnings` → PASS** (il test del task 3 del design: nessun panic con range/clamp).

---

### Task 5: Modalità export (rendering + screenshot loop)

**Files:**
- Modify: `rust/src/ui.rs` (integrazione in `App::ui`)
- Modify: `rust/examples/screenshot.rs` (flag `--export-png`)

**Interfaces:**
- Consumes: `write_png` (Task 3), `ChartKind`/`format_utc`/`windowed_*` (Task 2), stato `png_export` (Task 4).
- Produces: `PngExport` è definito in `ui.rs` da Task 4 (`pub charts: Vec<ChartKind>`, `pub range: (f64, f64)`, `pub dir: std::path::PathBuf`, `pub idx: usize`, `pub shot: Option<Arc<Mutex<Option<Arc<egui::ColorImage>>>>>`, `pub asked: bool`); qui si aggiunge il disegno e il loop.

- [ ] **Step 1: Integrazione in `App::ui`** — in cima a `App::ui` (dopo `tick_theme`), se `let Some(exp) = &mut self.png_export` esegui il frame di export e `return` (salta i pannelli normali):
  - disegna un `egui::CentralPanel` con: barra intestazione (due righe: `il mio host → {session.host}` in grassetto; `dal {format_utc(start)} al {format_utc(end)} UTC` in `palette.muted`) + il grafico corrente sotto;
  - se non `asked`: `ctx.request_screenshot(callback)` che salva l'`ColorImage` in `exp.shot` e richiede repaint; `asked = true`;
  - al frame successivo, se `shot` contiene l'immagine: `write_png(&exp.dir.join(chart.file_name()), &image)`, poi `idx += 1` e `asked = false`; se `idx == charts.len()` → `self.png_export = None` e `set_status(None, "grafici esportati in <dir>")` (in errore: status con l'errore e `png_export = None`).

- [ ] **Step 2: Disegno del grafico corrente** — in `export_png.rs`, `pub fn draw_chart(ui, kind: ChartKind, hops: &[HopData], labels: &[String], palette: &Palette, th: &Thresholds, range: (f64, f64), full: (f64, f64), selected: usize, host: &str, start_epoch: u64, end_epoch: u64)`:
  - Intestazione come sopra, poi in base a `kind`:
    - `Rtt`/`Jitter`: crea una `Lanes` locale, `update(&hops, range, cols, 0, 0)` con `cols = ((ui.available_width()/4.0) as usize).clamp(50, 600)` e `draw(ui, palette, th, labels, selected, &mut sel)` (per Jitter la `Lanes` col metrico jitter — vedi `Lanes` in `charts`).
    - `Bars`: clona `hops`, per ogni hop con `windowed_bar_stats` presente sovrascrivi `min/avg/max` (in secondi), poi `charts::bars::draw(ui, &hops2, palette, th, labels, selected, &mut sel)`.
    - `Detail`: `charts::detail::draw(ui, hop_selezionato, range, mode, palette, height, &mut DetailCache::default())`.
    - `Gauges`: `windowed_gauge_stats(target, range)` → tre `gauge::draw` con gli stessi `GaugeSpec` di `gauges_panel`.
    - `Timeline`: `minimap.update(&hops, full, cols, 0, 0)` + `minimap.draw(ui, palette, th, full, range, &mut None)`.
  - Il richiedente deve consultare le firme reali in `charts/*.rs` (`lanes`, `detail`, `bars`, `gauge`, `minimap`) e adattare gli argomenti; i nomi sopra sono indicativi, le firme reali hanno la precedenza.

- [ ] **Step 3: Verifica end-to-end via `examples/screenshot.rs`** — aggiungi il flag `--export-png <dir>`: quando presente, dopo `--wait`, al posto della cattura della finestra intera, costruisci un `PngExport { charts: ChartKind::ALL.to_vec(), range: sessione corrente, dir, .. }`, lo inietti in `App` (campo `png_export`) e lasci che il loop scriva i 6 PNG, poi esci. Run: `cd rust && cargo run --release --example screenshot -- --host 127.0.0.1 --wait 6 --export-png /tmp/opencode/png-export`; Expected: exit 0 e `/tmp/opencode/png-export/` contiene `rtt.png`, `jitter.png`, `barre.png`, `dettaglio.png`, `gauge.png`, `timeline.png` (6 file, non vuoti). Riporta `ls -la`.

- [ ] **Step 4: `cargo test` + `cargo clippy --all-targets -- -D warnings` → PASS**

---

### Task 6: Snapshot web offline

**Files:**
- Modify: `rust/src/web.rs`

**Interfaces:**
- Produce: `pub fn offline_page(json: &str) -> String` — `PAGE` con `<script>const SNAPSHOT = {json_escaped};</script>` inserito prima del `<script>` principale e il bootstrap finale `initGauges(); renderAxes(); poll(); setInterval(poll, 1000);` sostituito da `initGauges(); renderAxes(); render(SNAPSHOT);`. `json_escaped` = json con `</` → `<\/` e `<` → `\u003c`.

- [ ] **Step 1: Test falliscono** — in `web.rs` tests:
  - `offline_page_embeds_snapshot_and_skips_poll` — `offline_page(r#"{"host":"example.test"}"#)` contiene `const SNAPSHOT = {` , `"host":"example.test"`, `render(SNAPSHOT)`, e NON contiene `setInterval(poll`.
  - `offline_page_escapes_script_tag` — `offline_page(r#"{"host":"</script><script>"}"#)` NON contiene la sottostringa letterale `</script><script>` (deve essere escapata).

- [ ] **Step 2: Run test → FAIL**

- [ ] **Step 3: Implementa** — `offline_page` (sostituzione stringa sul `PAGE`: trova il marker del bootstrap e rimpiazza). Aggiungi in `handle_conn` la route `"/snapshot.html"` che serve `offline_page(&json)` con `Content-Disposition: attachment; filename="pingnoo-snapshot.html"` (header aggiuntivo nella risposta). Aggiungi nel `PAGE` un pulsante nell'`<header>`: `<a class="meta" href="/snapshot.html" download>Scarica HTML</a>` (o un `<button>` equivalente).

- [ ] **Step 4: Test integrazione** — `server_serves_offline_snapshot`: avvia server, `GET /snapshot.html`, assert 200 OK, `Content-Disposition` presente, body contiene `const SNAPSHOT =` e l'host dello snapshot.

- [ ] **Step 5: `cargo test` + `cargo clippy --all-targets -- -D warnings` → PASS**

---

### Task 7: README + ricostruzione AppImage

**Files:**
- Modify: `README.md`, `README.en.md`

- [ ] **Step 1: README** — rimuovi la sezione "## Esporta 3D (Archify)" e il punto "6 il tasto Esporta 3D (Archify)" nel testo del menu della barra (rinumera 7→6, 8→7); aggiungi una sezione "## Esporta grafici (PNG)" (checkbox grafici, range con data/ora, un PNG per grafico in cartella) e nel paragrafo della dashboard web una frase sullo "Scarica HTML" offline.

- [ ] **Step 2: Ricostruisci e prova l'AppImage** — `bash rust/packaging/appimage.sh`; poi verifica: binario interno max glibc ≤ 2.35 (`objdump -T … | grep -o 'GLIBC_[0-9.]*' | sort -V | tail -1`), `./pingnoo-renew-x86_64.AppImage --ping 127.0.0.1 --count 1` exit 0, `./pingnoo-renew-x86_64.AppImage --exit-after 5` exit 0. Riporta tutti gli output.

---

## Self-review

- **Spec coverage:** Goal 1→Task 4/5; Goal 2→Task 5 (intestazione); Goal 3→Task 2/5 (barre+gauge finestrati); Goal 4→Task 1; Goal 5→Task 6; non-goal rispettati (nessun Logstalgia/tabella; solo sessione attiva).
- **Step scan:** ogni step nomina test + asserzioni + valori o la firma esatta; i corpi dei loop di stats sono lasciati all'implementatore con semantica fissata.
- **Type consistency:** `ChartKind`, `format_utc`, `windowed_bar_stats`, `windowed_gauge_stats`, `write_png`, `PngExport` hanno lo stesso nome e firma in Task 2/3/4/5; `png_export: Option<PngExport>` definito in Task 5 e usato in Task 4/5.
- **Review Focus:** (1) test Task 2 `*_empty_*`; (2) `format_utc` su epoch 0 + fallback `--` in Task 4; (3) `png_write_to_missing_dir_fails` Task 3; (4) `png_export_valid` Task 4; (5) `offline_page_escapes_script_tag` Task 6.
- **Proportion:** il piano specifica interfacce e test, non trascrive i corpi; le firme reali di `charts/*` restano la fonte (Step 2 Task 5 lo dice).
