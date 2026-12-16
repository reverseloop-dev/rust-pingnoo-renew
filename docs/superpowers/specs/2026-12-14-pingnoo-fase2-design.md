# Pingnoo-renew fase 2 — design (2026-12-14)

## Intent

Il porting Rust di pingnoo (fase 1: engine + tabella + due grafici dell'hop selezionato) passa alla fase 2. L'utente vuole il nuovo tool con la base del vecchio (traceroute + ping per hop, tabella, grafici RTT/jitter, CLI headless) più: temi giorno/notte, grafici a corsie orizzontali per hop con scala cromatica, gauge tondi stile Grafana, timeline, sessioni parallele, masking degli host, report, e un README in italiano con versione inglese. Tutto in Rust, senza colli di bottiglia.

## Goals

1. Più sessioni di analisi in parallelo, ognuna con il suo engine, la sua tabella, i suoi grafici e la sua timeline.
2. Grafici a corsie: una riga orizzontale per hop, X = tempo, colore = RTT (verde basso, giallo medio, rosso picco), cella vuota con croce = pacchetto perso.
3. Tre gauge tondi (loss %, RTT medio, jitter) della destinazione, stile Grafana, sotto i grafici orizzontali.
4. Temi Dark (default, fondo nero) e Yellow (chiaro, accento ambra), toggle in alto a destra; colori leggibili in entrambi.
5. Timeline: slider + avanti/indietro + "live" per ispezionare la sessione nel tempo.
6. Masking host: regex + rilevamento IP pubblico, applicato a tabella, report, CSV e appunti.
7. Scoperta progressiva: anteprima dell'avanzamento nell'area grafici mentre la tabella si popola.
8. Fluidità: nessun collo di bottiglia; costo per frame limitato e indipendente dalla lunghezza della sessione.
9. AppImage costruita e avviata; README in italiano (default) con `README.en.md`.
10. Extra approvati: copia report negli appunti, reverse DNS asincrono, persistenza impostazioni, alert loss oltre soglia, ricerca/filtro hop, export CSV + report testo, salva/ricarica sessione, tooltip su cella, legenda colori con soglie configurabili, barre RTT per hop, mini-mappa timeline, transizioni superfluide (ogni cambio di stato visibile è animato), vista di dettaglio a linea (ondulata o a spigoli) cliccando su una corsia.

## Non-goals

- Plugin system, Ribbon UI, mappa OSM, GeoIP, system tray, preferiti, export PDF/PNG, IPv6, Windows/macOS, i18n dell'interfaccia (resta in italiano), fallback `SOCK_RAW`.
- Zoom e pan con rotella sulle corsie (non richiesti).
- Sincronizzazione tra sessioni: ogni sessione è indipendente.

## Anti-goals

- Nessuna dipendenza da Qt, cmake o header di sviluppo.
- Nessuna astrazione "per il futuro": nuovi moduli solo dove il compito lo richiede.
- Nessun lavoro bloccante sul thread UI (risoluzione DNS, I/O file).
- Nessuna ricostruzione completa delle serie a ogni frame.

## Constraints (verificati in fase 1)

- Rust 1.96, `eframe` 0.38 + `egui_plot` 0.39, `libc`; socket ICMP `SOCK_DGRAM` senza privilegi con `IP_RECVERR`; Linux.
- `egui` non ha todo tool: lo stato del piano vive nei file di `docs/superpowers/`.
- Le API di `eframe` 0.38: `App::ui(&mut self, ui: &mut egui::Ui, frame: &mut eframe::Frame)`; `Context::input(|i| i.viewport_rect())`.
- Il repo remoto `reverseloop-dev/rust-pingnoo-renew` risponde 404: non è leggibile, il README va scritto per quel repo.

## Approcci valutati

- **A (scelto)** — estendere l'app egui esistente: schede = sessioni, corsie/gauge/barre/mini-mappa disegnati con `egui::Painter`, `egui_plot` solo per la linea di dettaglio, temi via `Visuals` + palette propria, masking e report in moduli dedicati.
- **B** — workspace con crate separati (core, gui, report): più struttura, più tempo di build, nessun vantaggio per un binario singolo.
- **C** — sessioni come finestre o processi separati: più pesante, nessun guadagno.

## Decisioni prese

- **Sessioni in schede**: una scheda per sessione, "+" ne apre un'altra, chiudere una scheda ferma il suo engine.
- **Corsie disegnate a mano** (`Painter`): il controllo su colore, decimazione e costo per frame è necessario; `egui_plot` non ha una vista a corsie.
- **Scala colori assoluta e configurabile**: soglie in ms (default verde < 30, giallo < 100, rosso ≥ 100) per RTT e jitter; loss: verde < 1 %, giallo < 5 %, rosso ≥ 5 %. Valori in settings.
- **Tema Yellow = chiaro** con accento ambra; Dark = fondo nero con accento verde/ciano.
- **Timeline**: finestra di 600 s, ring buffer di 3600 campioni per hop (come fase 1). Lo slider copre il buffer disponibile; oltre il buffer non c'è storia.
- **Mascheramento**: si applica a ciò che esce (tabella, report, CSV, appunti) ed è attivabile dall'utente; i dati in memoria restano intatti.
- **DNS inverso asincrono**: `std::net` non fa lookup PTR, quindi il thread di `dns.rs` usa `libc::getnameinfo` (già dipendenza) e invia `(ttl, hostname)` alla sessione; la tabella mostra l'hostname quando arriva.
- **Persistenza**: `~/.config/pingnoo-renew/settings.json` (tema, soglie, regex, intervallo, soglia alert) e file di sessione JSON; `serde` + `serde_json`.
- **Tre dipendenze nuove**: `regex`, `serde` (derive), `serde_json`.
- **Vista di dettaglio**: clic su una corsia seleziona l'hop e apre il grafico a linea del suo RTT; un toggle sceglie tra linea ondulata (curva smussata) e linea a spigoli (segmenti rettilinei). I timeout restano croci rosse sulla linea di zero.
- **Nessuna modifica al socket o al motore**: la fase 2 è tutta modello, sessione, grafica, report e impostazioni.

## Design

### Layout dei moduli

```
rust/
  src/lib.rs
  src/main.rs            # GUI di default, CLI con flag
  src/icmp.rs            # invariato
  src/socket.rs          # invariato
  src/probe.rs           # invariato
  src/engine.rs          # invariato (comandi ed eventi attuali)
  src/model.rs           # HopData + hostname + contatore di versione
  src/dns.rs             # reverse DNS asincrono
  src/mask.rs            # Masker: regex + IP pubblico
  src/settings.rs        # Settings + carica/salva JSON
  src/theme.rs           # Theme, Palette, applicazione ai Visuals
  src/session.rs         # Sessione: engine, hop, timeline, stato, salva/ricarica
  src/report.rs          # report testo, CSV, appunti (con masking)
  src/charts/mod.rs      # tipi condivisi, bucketing, scala colori
  src/charts/lanes.rs    # corsie per hop + tooltip + legenda
  src/charts/detail.rs   # linea di dettaglio (ondulata / spigoli)
  src/charts/bars.rs     # barre RTT per hop
  src/charts/minimap.rs  # mini-mappa della timeline
  src/charts/gauge.rs    # gauge tondi
  src/icons.rs           # cinque icone vettoriali disegnate
  src/cli.rs             # invariato
  src/ui.rs              # guscio: schede, barra in alto, finestra impostazioni, pannelli
  examples/screenshot.rs # resta: avvolge ui::App e guadagna --theme
  tests/                 # loopback (invariato) + test di sessione/report
  packaging/appimage.sh  # invariato
```

`main.rs` guadagna un flag `--exit-after <secondi>` che chiude la GUI da sola: serve per provare l'AppImage senza interazione. `examples/screenshot.rs` guadagna `--theme <dark|yellow>` per non dipendere dalle impostazioni salvate. Le impostazioni si salvano in `on_exit`.

### Sessione

```
Session {
  id, host, interval_text, status, running,
  engine: Option<Engine>, resolve_rx, dns_rx,
  start: Option<Instant>, hops: Vec<HopData>,
  selected: usize, search: String,
  view_end: Option<f64>,          // None = live
  discovery: Option<DiscoveryProgress>,   // ttl in volo, hop trovati
  alert: bool,
}
```

- Una sessione possiede un engine; più sessioni = più thread worker, uno per scheda.
- Gli eventi dell'engine si drenano a ogni frame per ogni sessione (non solo quella attiva): le sessioni in background continuano a raccogliere dati.
- `HopData` guadagna `hostname: Option<String>` e `version: u64` (incrementato a ogni campione) per invalidare le cache dei grafici.
- Salva/ricarica: la sessione si serializza in JSON (hop, campioni, statistiche, host, intervallo, inizio) e si riapre in sola lettura (nessun engine), con la timeline navigabile.
- Il salvataggio gira su un thread dedicato (64 hop × 3600 campioni sono alcuni MB di JSON) e non blocca la UI. `Session.start` è un `Instant` e non si serializza: si salva l'ora di inizio come epoch in secondi, mentre `Sample.t` resta relativo all'inizio della sessione.
- Il file di sessione contiene i dati non mascherati; il masking si applica a tabella, report, CSV e appunti.
- Le statistiche restano cumulative dall'avvio (decisione di fase 1): tabella e gauge usano i campi di `HopData`; solo corsie, linea di dettaglio e mini-mappa lavorano sulla finestra della timeline.
- L'alert scatta quando la loss della destinazione supera `alert_loss_pct`.

### Timeline

- Finestra di 600 s; `view_end = None` significa "live" (la finestra segue l'ultimo campione).
- Slider: posizione della fine della finestra tra il primo campione disponibile e l'ultimo; ◀ ▶ spostano di mezza finestra; "Live" riporta in coda.
- Mini-mappa sotto le corsie: tutta la sessione con la finestra attiva evidenziata e le zone di perdita marcate.
- Fuori dalla finestra le corsie mostrano solo i campioni nel buffer.

### Grafici

- **Corsie**: una riga per hop, altezza fissa per riga, etichetta a sinistra (TTL + indirizzo o hostname, mascherati se il masking è attivo). Ogni campione è una cella; il colore segue le soglie; un timeout è una cella vuota con croce. Il bucketing per colonna di pixel prende min e max del bucket e disegna il peggiore dei due, così un picco non sparisce mai; in un bucket con almeno un pacchetto perso la croce vince sul colore. Tooltip al passaggio del mouse: RTT in ms, orario, esito.
- **Corsie di jitter**: un secondo blocco di corsie, stessa struttura, con il jitter per campione (`|RTT_i − RTT_{i−1}|`) e le soglie di jitter; un timeout spezza la catena e resta una croce.
- **Cache dei grafici**: la chiave è `(HopData::version, finestra della timeline, generazione delle impostazioni e del tema)`; cambiare soglie o tema ricolora subito anche le sessioni ferme o ricaricate.
- **Legenda**: scala verde/giallo/rosso con le soglie correnti, accanto alle corsie.
- **Barre RTT per hop**: barre orizzontali min/medio/max per hop, stesse soglie di colore.
- **Linea di dettaglio**: RTT dell'hop selezionato nel tempo, timeout come croci rosse a zero; toggle ondulata (curva smussata) / spigoli (segmenti rettilinei). `egui_plot` 0.39 non ha linee smussate: la versione ondulata si ottiene interpolando i punti (Catmull-Rom) e passando la curva a `Line`.
- **Mini-mappa**: tutta la sessione con la finestra attiva evidenziata e le zone di perdita marcate, con lo stesso bucketing per colonna di pixel e la stessa cache delle corsie.
- **Gauge**: tre quadranti con arco a bande verde/giallo/rosso, arco di valore, numero grande al centro, etichetta sotto, minimo e massimo ai lati. Valori della destinazione (ultimo hop con indirizzo). Loss e jitter hanno soglie proprie; il RTT medio usa le soglie RTT.
- **Anteprima di scoperta**: finché la scoperta è in corso, l'area grafici mostra una barra di avanzamento (hop esaminati, hop trovati, probe in volo) e le corsie si riempiono man mano che arrivano gli hop.

### Transizioni superfluide

Ogni cambio di stato visibile è animato, senza scatti e senza far salire il carico:

- Cambio tema: interpolazione della palette su circa 200 ms, non un salto.
- Comparsa di un hop: la riga della corsia e la riga di tabella entrano con dissolvenza e leggera espansione dall'alto.
- Valori dei gauge e delle barre: il valore disegnato insegue quello reale con easing, così l'ago non saltella a ogni campione.
- Cambio scheda e apertura della finestra impostazioni: dissolvenza breve.
- Timeline: lo spostamento della finestra scorre con inerzia leggera verso la posizione richiesta.

Regole: le animazioni usano il tempo del frame (`Instant`), non un contatore di frame; la repaint si richiede solo mentre un'animazione è in corso; a regime il costo resta quello della repaint da 100 ms. Nessuna animazione tocca il thread dell'engine né i dati.

### Design system

- **Layout della finestra**, dall'alto in basso: barra dei comandi, schede delle sessioni, tabella hop (altezza limitata, scorrevole), corsie (area centrale, scorrevole), barra della timeline con mini-mappa, tre gauge. Niente pannello laterale.
- **Raggi**: 4–6 px per bottoni, input e badge; 8–10 px per card e pannelli. Niente spigoli vivi, niente pillole, niente bordi spessi.
- **Dark a livelli**: sfondo base `#111317`, pannelli `#181B20`, elementi elevati e hover `#20242B`, bordi 1 px semitrasparenti solo dove separano. L'area dei grafici è nera.
- **Yellow**: fondo chiaro con gli stessi livelli in versione chiara e accento ambra; i colori di scala restano leggibili su chiaro.
- **Tipografia**: sans-serif per etichette e controlli; monospace per tutti i valori numerici (ms, %, IP) in tabella e nei gauge, così le cifre non vibrano durante l'aggiornamento.
- **Spaziatura**: multipli di 4/8 px, padding generoso attorno a gauge e pannelli.
- **Icone**: cinque icone vettoriali disegnate con il `Painter`, monocromatiche, tratto 1,5–2 px, accanto alle azioni Avvia/Pausa, Target, Maschera, Esporta, Impostazioni. Nessun font di icone.
- **Firma**: in alto a destra, subito a sinistra del toggle del tema, la scritta `written by reverseloop-dev` in corsivo, grigio attenuato su fondo nero, piccola: visibile ma discreta, in entrambi i temi.

### Temi

- `Theme::Dark` (default) e `Theme::Yellow`. Una `Palette` contiene fondo, pannello, elemento elevato, testo, griglia, accento e i colori di scala (ok, warn, bad, perso), più i colori per i due temi.
- Il toggle in alto a destra disegna l'icona sole/luna con il `Painter` e mostra il nome del tema.
- Il cambio tema interpola la palette in circa 200 ms; l'animazione si ferma da sola e non tiene viva la repaint.

### Masking

- `Masker { regexes: Vec<Regex>, hide_public_ip: bool }`.
- `mask(&str) -> String`: applica le regex (sostituzione con `***`) e, se attivo, oscura ogni IPv4 non privato (RFC 1918, loopback, link-local, CGNAT restano visibili).
- Si applica a: celle della tabella, report testuale, CSV, appunti, etichette dei grafici.
- Nella finestra impostazioni: campo con una regex per riga, checkbox "oscura IP pubblici", checkbox "maschera host" (un solo interruttore: tabella, grafici e output).

### Report

- Report testo: intestazione (host mascherato, intervallo, durata, tema), una riga per hop con TTL, indirizzo/hostname, loss, ultimo/min/medio/max, jitter; riga di allerta se la loss supera la soglia.
- CSV: una riga di intestazione e una riga per hop, stesse colonne.
- "Copia" mette il report negli appunti con `egui::Context::copy_text(String)` (`PlatformOutput` non ha un campo `copied_text` in egui 0.38).
- "Esporta CSV" e "Salva sessione" aprono un dialogo di salvataggio: `rfd` non è una dipendenza ammessa in questa fase, quindi il percorso si scrive in un campo di testo accanto al pulsante, con la cartella di lavoro come default.

### Impostazioni

```
Settings { theme, interval, rtt_warn_ms, rtt_bad_ms, jitter_warn_ms, jitter_bad_ms,
           loss_warn_pct, loss_bad_pct, alert_loss_pct, mask_enabled, hide_public_ip,
           mask_regexes: Vec<String> }
```

- Caricamento all'avvio da `~/.config/pingnoo-renew/settings.json`; un file mancante o non valido lascia i default senza errore.
- Salvataggio alla chiusura della finestra e quando si preme "Applica" nella finestra impostazioni.

### Persistenza della sessione

- `session.json` con host, intervallo, inizio, hop (ttl, indirizzo, hostname, statistiche, campioni).
- Ricaricata, la sessione è in sola lettura: niente engine, timeline navigabile, report ed export disponibili.

### Prestazioni

- Cache per corsia e per mini-mappa: le celle si ricalcolano solo quando cambia la chiave `(version, finestra, generazione impostazioni/tema)`.
- Bucketing per colonna di pixel: il costo per frame è limitato da righe × colonne, non dal numero di campioni.
- Repaint, senza toccare l'engine: `request_repaint_after(50 ms)` mentre una sessione è attiva, `16 ms` mentre un'animazione è in corso, repaint immediata nel frame in cui sono arrivati eventi, nessuna repaint periodica da fermo.
- Nessun I/O, nessuna risoluzione DNS e nessuna allocazione grande sul thread UI.
- `record_result` resta O(hop) con ricerca per TTL; con 64 hop è trascurabile.
- Verifica: un test misura la costruzione delle corsie con 64 hop × 3600 campioni e fallisce se supera una soglia generosa (ordine di 50 ms in debug).

### Test

- `mask`: regex su hostname e IP, IP pubblico vs privato, masking disattivato.
- `settings`: roundtrip JSON, file mancante, file non valido.
- `session`: roundtrip salva/ricarica, timeline che si aggancia a "live", selezione che sopravvive alla scoperta parziale, alert loss.
- `report`: contenuto di testo e CSV con e senza masking.
- `charts`: bucketing che non perde un picco, scala colori alle soglie, gauge che mappa valore e banda.
- `dns`: mappa indirizzo→hostname con probe simulato.
- Esistenti: engine, model, cli, ui, loopback.
- `cargo clippy --all-targets -- -D warnings` pulito.

### Verifica finale

- `cargo test`, `cargo clippy --all-targets -- -D warnings`, `cargo build --release`.
- AppImage: `bash rust/packaging/appimage.sh`, poi avvio dell'AppImage in modalità CLI su `127.0.0.1` e avvio della GUI con `--exit-after` (uscita pulita, codice 0, stderr vuoto); screenshot della finestra nei due temi con `examples/screenshot.rs --theme`.
- Controllo visivo: corsie con scala verde/giallo/rosso, croci sui persi, gauge, legenda, mini-mappa, timeline.

### README

- `README.md` in italiano (default) con in cima il link a `README.en.md`; `README.en.md` in inglese con il link a `README.md`. Stessa struttura e stesse immagini.
- Contenuto: cos'è, finestra, corsie, gauge, timeline, sessioni, masking, report, CLI, AppImage, requisiti Linux (ping socket, `net.ipv4.ping_group_range`, precisione dei timestamp), limiti, licenza, crediti.

## Lasciato al costruttore

- Nomi esatti di tipi e funzioni, dettagli del disegno dei gauge, forma esatta della curva ondulata, formato preciso di report e CSV, testo esatto delle etichette.
- Dove serve una scelta grafica non specificata, si segue lo stile già presente nella finestra.
