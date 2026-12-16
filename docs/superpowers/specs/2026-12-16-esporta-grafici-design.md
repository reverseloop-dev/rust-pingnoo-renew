# Esporta grafici (PNG) + snapshot web offline

Data: 2026-12-16
Repo: non git. Validazione: `cd rust && cargo test` + `cargo clippy --all-targets -- -D warnings` + AppImage.

## Intent e perché

- `Esporta 3D` (Archify) richiede `node` + la skill `~/.agents/skills/archify/bin/archify.mjs`; su un PC che non ce l'ha non funziona. Si sostituisce con l'export dei grafici in PNG.
- Chi visualizza la dashboard web deve poter scaricare un HTML congelato del momento, apribile offline in modo identico.

## Goal

1. Pulsante `Esporta grafici` al posto di `Esporta 3D`: finestra con checkbox dei grafici, due cursori inizio/fine (con data e ora), campo cartella, `Salva PNG`.
2. Ogni PNG ha un'intestazione: `il mio host -> <target>` e l'intervallo `dal <data+ora> al <data+ora> UTC`.
3. Lo stesso range temporale si applica a tutti i grafici selezionati (barre e gauge inclusi, finestrati).
4. Rimozione completa di Archify: pulsante, `export_archify`, `archify_script`, `archify_route_json`, `FileJob::Archify`, test relativi, riga README "Esporta 3D (Archify)".
5. Web: pulsante `Scarica HTML` nella dashboard → `/snapshot.html` con lo snapshot corrente incorporato, apribile offline identico.

## Non-goal

- Tabella hop e pannello Logstalgia non esportabili in PNG.
- Si esporta solo la sessione attiva.
- Nessun selettore temporale sul lato web: lo snapshot è il momento del download.

## Grafici (checkbox)

`rtt`, `jitter`, `barre`, `dettaglio`, `gauge`, `timeline`.

## Tempo (range custom)

- Due cursori `inizio`/`fine` su `session.range()`, default = finestra corrente (600s).
- A fianco di ogni cursore la data+ora assoluta UTC: `inizio = started_epoch + t`.
- RTT/jitter/dettaglio disegnano il range (le funzioni accettano già un `view` esplicito).
- Barre: min/medio/max ricalcolati sui soli campioni del range.
- Gauge: perdita/RTT medio/jitter ricalcolati sui campioni del range.
- Timeline: mini-mappa dell'intera sessione con il range evidenziato.

## Output PNG

- Un PNG per grafico, cartella scelta dall'utente, nomi fissi: `rtt.png`, `jitter.png`, `barre.png`, `dettaglio.png`, `gauge.png`, `timeline.png`.
- Dimensione = finestra corrente (l'utente ridimensiona la finestra per la dimensione desiderata).

## Rendering PNG

Modalità export in-app: la finestra disegna un grafico alla volta a schermo pieno con `view=(inizio, fine)`, cattura via `request_screenshot`, salva, passa al successivo; stato "esporto n/m…". La vista live non viene toccata.

## Web offline

- Route `/snapshot.html`: stessa `PAGE` ma con `<script>const SNAPSHOT = {json};</script>` incorporato e bootstrap `render(SNAPSHOT)` al posto di `poll()`/`setInterval` (nessun `fetch`, funziona da `file://`). `Content-Disposition: attachment`.
- Pulsante `Scarica HTML` nell'header della pagina web.
- Zoom 400/200/100 e Ondulata/Spigoli restano attivi anche offline (rilavorano su `lastSnap`).

## Vincoli e scelte

- Nessuna nuova dipendenza (niente `chrono`): formatter data UTC ~10 righe (algoritmo giorni-civili).
- Fonte = `il mio host` letterale (stessa etichetta del pannello Logstalgia); target = `session.host`.
- Timestamp UTC `AAAA-MM-GG HH:MM:SS`.
- Snapshot web = snapshot server corrente al momento del download.
- PNG: si usa la crate `png` 0.18, già presente in `Cargo.lock` (transitiva): nessun nuovo download, solo dipendenza diretta.

## Come funziona oggi (punti toccati)

- `ui.rs`: `command_bar` pulsante `Esporta 3D` (~856) → `export_archify` (~1484); `export_window` (~1822); `FileJob` enum (~132) con variante `Archify`; `poll_file_jobs` (~588); test Archify (~3178-3210).
- `charts/*`: `lanes.draw(ui, …, view, …)`, `detail.draw(ui, …, view, …)` accettano già un view arbitrario; `bars.draw` usa min/max cumulativi (non finestrati); `gauge.draw` prende un valore scalare; `minimap.draw` prende (range, view).
- `session.rs`: `range()`, `window()` (sempre 600s), `started_epoch`, `host`.
- `charts/lanes.rs`: `clock_utc(epoch_secs) -> HH:MM:SS` già presente.
- `web.rs`: `PAGE` statica + `/data.json` poll 1s; `handle_conn` instrada `/` e `/data.json`.
