# Pingnoo in Rust — design (2026-12-13)

## Intent

Pingnoo (analizzatore traceroute C++/Qt, ~80k righe in `src/`, di cui ~31k di codice proprio) viene riscritto in Rust. Richiesta dell'utente: "trasformare questo progetto tutto in rust, trovare i bug e correggerli, testare il software e creare l'AppImage". L'originale non compila su questa macchina (niente cmake, niente Qt), quindi il porting è anche l'unico modo per avere un binario verificabile.

## Goals

1. Un binario `pingnoo-renew` in Rust che fa: scoperta del percorso (traceroute), ping periodico per ogni hop con TTL fisso, tabella hop, grafico latenza, grafico jitter.
2. Test automatici (`cargo test`) che passano senza rete esterna (loopback e probe simulato).
3. AppImage x86_64 costruibile con uno script e che si avvia.
4. I bug dell'originale elencati più sotto non vengono riprodotti.

## Non-goals (fase 1)

Plugin system e componenti caricabili, Ribbon UI, mappa OSM, system tray, i18n (unica lingua presente: cs_CZ, 240 messaggi `unfinished`), preferiti, export PDF/PNG/CSV, masker host (regex e IP pubblico), provider GeoIP, IPv6, persistenza su disco, tema chiaro/scuro, supporto macOS e Windows. Aggiunte: fallback `SOCK_RAW` (richiede `CAP_NET_RAW`, non testabile su questa macchina) e più target contemporanei.

## Anti-goals

- Nessuna dipendenza da Qt, cmake o header di sviluppo di sistema.
- Nessuna astrazione "per il futuro" oltre a quelle che servono ai test.
- Nessuna cancellazione del C++ senza backup.

## Constraints (verificati)

- Rust 1.96.0, cargo 1.96.0; crates.io raggiungibile.
- Nessun header di sviluppo X11/GL/fontconfig; librerie runtime presenti (`libX11.so.6`, `libGL.so.1`, `libEGL.so.1`, `libwayland-client.so.0`, `libxkbcommon.so.0`). `eframe` 0.38.0 + `egui_plot` 0.39.0 compilano e si avviano (spike: exit 0, finestra 800x600, chiusura pulita).
- `appimagetool` non installato, scaricabile da GitHub; FUSE funziona (spike: AppImage costruita ed eseguita, exit 0).
- ICMP (spike): `net.ipv4.ping_group_range = 0 2147483647`, socket `SOCK_DGRAM` ICMP senza root. `SOCK_RAW` fallisce con EPERM (`CapEff=0x0`). In DGRAM il kernel riscrive l'identificatore con la porta locale del socket, la sequenza resta intatta, i buffer ricevuti non hanno header IP e i time exceeded arrivano solo sulla coda errori (`IP_RECVERR`, `MSG_ERRQUEUE`) con il mittente in `SO_EE_OFFENDER`.
- Il repo è git (branch `rust-port`): la rimozione del C++ è recuperabile da git e dall'archivio di backup.

## Approcci valutati

- **A (scelto)** — core-first, GUI nativa Rust (eframe/egui): prima engine e test, poi GUI, poi AppImage. Parità parziale: ping, traceroute, grafici, hop.
- **B** — Tauri (backend Rust, UI web): scartato, non è tutto Rust e aggiunge WebKit/Node.
- **C** — parità completa 1:1 (plugin, ribbon, mappa, GeoIP, tray, preferiti, i18n): scartato, settimane di lavoro.
- **D** — binding Qt da Rust: scartato, Qt assente e non è tutto Rust.

## Decisioni prese

- **Un solo target alla volta**: un host con N hop; più target contemporanei in fase 2.
- **Grafici dell'hop selezionato**: latenza e jitter dell'hop scelto in tabella. L'originale impila un grafico per hop, in fase 1 non lo si fa.
- **Statistiche cumulative**: `replies`, `timeouts`, min, max e media contano dalla partenza; il ring buffer da 3600 campioni limita solo ciò che il grafico mostra.
- **AppImage per questa macchina**: nessuna libreria di sistema inclusa; su altre distro l'avvio dipende da libGL/X11/Wayland dell'ospite.

## Design

### Layout

```
rust/
  Cargo.toml            # un solo crate: lib + bin
  src/lib.rs
  src/main.rs           # bin: GUI di default, CLI con flag
  src/icmp.rs           # build/parse pacchetti ICMPv4, checksum
  src/socket.rs         # socket ICMP: DGRAM con fallback RAW
  src/engine.rs         # worker: invio a intervallo, ricezione, timeout, scoperta percorso
  src/model.rs          # PingResult, HopData, statistiche
  src/probe.rs          # trait Probe (invio/ricezione), impl reale e impl simulata per i test
  src/cli.rs            # modalità headless
  src/ui.rs             # eframe
  tests/                # integrazione: loopback e probe simulato
  packaging/appimage.sh # costruisce AppDir e AppImage
docs/superpowers/specs/2026-12-13-pingnoo-rust-design.md
```

Dipendenze: `libc` (serve per `recvmsg(MSG_ERRQUEUE)` e per i cmsg), `eframe` (`default-features = false`, features `default_fonts`, `glow`, `wayland`, `x11`), `egui_plot`. Nient'altro.

API eframe 0.38 da rispettare: `eframe::App` richiede `fn ui(&mut self, ui: &mut egui::Ui, frame: &mut eframe::Frame)` (non esiste più `update`); `egui` si usa come `eframe::egui`; `egui_plot::Line::new(name, series)`; `Context::screen_rect()` è sostituito da `ctx.input(|i| i.viewport_rect())`.

### Modello dati

Unità: secondi come nell'originale, millisecondi solo in UI.

- `PingResult { sample: u64, code: Ok|NoReply|TimeExceeded, addr: IpAddr, request_time: SystemTime, rtt: f64, ttl: u16 }`
- `HopData { ttl: u16, addr: Option<IpAddr>, samples: VecDeque<Sample>, replies: u64, timeouts: u64, min, max, avg, last, jitter }`
- `Sample { t: f64, rtt: Option<f64> }` — `None` è un timeout.
- Statistiche come nell'originale: media = somma/conteggio (l'originale usa la media mobile `(prev*(n-1)+v)/n`, stesso risultato), min e max con sentinella `-1` finché non c'è un campione, packet loss = `timeouts/(replies+timeouts)*100`, jitter = `|rtt - rtt_precedente|` con il primo campione escluso.
- Campioni per hop limitati a 3600 (ring buffer).

### Socket

- Solo `SOCK_DGRAM`/`IPPROTO_ICMP` IPv4, senza privilegi. Se l'apertura fallisce, il binario stampa un messaggio chiaro: serve un socket ICMP non privilegiato, cioè `net.ipv4.ping_group_range` che includa l'utente.
- `IP_RECVERR` attivo sul socket: le risposte eco arrivano sulla coda normale, gli errori ICMP (time exceeded) solo sulla coda errori.
- `set_ttl` via `IP_TTL`; invio con `send_to`.
- Ricezione: `poll` su entrambe le code, poi `recvmsg` (normale) e `recvmsg(MSG_ERRQUEUE)`. Il buffer ricevuto non contiene mai un header IP: è il messaggio ICMP nudo (eco) oppure il messaggio eco originale (time exceeded). Il mittente di un errore sta in `SO_EE_OFFENDER` dentro il cmsg `sock_extended_err`, non in `msg_name`; il tipo si classifica con `ee_type`/`ee_code`, non con `ee_errno`.
- L'identificatore ICMP viene riscritto dal kernel con la porta locale del socket; la sequenza passa invariata.
- Il fallback `SOCK_RAW` è fuori scope (non testabile qui: `SOCK_RAW` restituisce EPERM, `CapEff=0x0`).

### Engine

- Un solo thread worker che possiede socket e stato; comandi e risultati su canali `mpsc`, niente mutex.
- Comandi: `AddTarget { addr, ttl }`, `Start`, `Stop`, `Discover { addr, max_hops, timeout }`, `Shutdown`.
- Invio: a ogni intervallo un echo per ogni target con sequenza univoca; `pending: HashMap<u16, (target, Instant)>`. La sequenza è `u16` e va in overflow: le voci scadute vengono rimosse prima che la sequenza torni su un valore già usato.
- Ricezione: `poll` con timeout breve su coda normale e coda errori; un eco di risposta (tipo 0) è `Ok` con RTT misurato dall'invio; un errore con `ee_type = 11` è `TimeExceeded` e l'hop è il mittente `SO_EE_OFFENDER`; la sequenza si legge a offset 6 del messaggio eco restituito. Le scadenze producono `NoReply`.
- Scoperta percorso: TTL da 1 a `max_hops` (64), timeout 1 s per hop; `Ok` aggiunge l'hop e si ferma, `TimeExceeded` aggiunge il router, `NoReply` aggiunge un hop vuoto. Come `RouteEngine` dell'originale. Su questa rete il primo hop non risponde a TTL 1: il risultato atteso è un hop vuoto.

### UI (eframe)

- Barra in alto: host, intervallo (formato `2.5s`, `500ms`, `1m`), Avvia/Ferma, stato della scoperta.
- Tabella hop: TTL, indirizzo, loss %, ultimo/min/medio/max in ms, jitter in ms.
- Grafico latenza dell'hop selezionato (linea RTT in ms, timeout come barre rosse) e grafico jitter.
- Finestra di tempo predefinita 600 s, rientro y iniziale 10 ms (costanti dell'originale).

### CLI (per i test)

- `pingnoo-renew --traceroute <host> [--max-hops N] [--timeout-ms T]`
- `pingnoo-renew --ping <host> --ttl N --count C --interval-ms I`
- Una riga per risultato; exit 0 se almeno un risultato è `Ok`.
- Senza flag: GUI.

### Packaging

- `rust/packaging/appimage.sh`: scarica `appimagetool-x86_64.AppImage` e ne verifica lo sha256, costruisce `AppDir` con `AppRun`, `pingnoo-renew.desktop`, icona PNG 256x256 (ripresa da `src/app` finché esiste, poi copiata in `rust/packaging/`), binario release; produce `pingnoo-renew-x86_64.AppImage` nella root del repo.
- Nessuna libreria di sistema inclusa: il binario usa libGL/X11/Wayland dell'ospite.

### Test

- Unit: checksum (vettore `0x38D1` dell'originale), roundtrip build/parse di echo, parsing di un payload reale della coda errori con estrazione di sequenza e mittente, statistiche, parsing dell'intervallo, logica di scoperta percorso con probe simulato.
- Integrazione: ping a `127.0.0.1` con TTL 1 su socket reale; se il socket non è disponibile il test si salta con messaggio e non fallisce.
- `cargo clippy --all-targets -- -D warnings` pulito.
- Smoke: CLI su `127.0.0.1` e `1.1.1.1`; GUI avviata con `timeout` e stderr vuoto.

## Bug dell'originale che il porting non riproduce

- Memoria illimitata: ogni campione di ogni hop resta per sempre → ring buffer da 3600.
- `RouteAnalyserWidget::onPingResult` usa una `QMap` `static` per l'evidenziazione dei massimi, condivisa fra tutte le istanze → stato per hop.
- `QHostInfo::fromName()` sincrono per hop blocca il thread UI → nessun reverse DNS in fase 1.
- `PingCommandPingEngine`: RTT pari alla durata del processo `ping`, non al RTT riportato → RTT misurato sul socket.
- `IPAPIGeoIPProvider`: validazione JSON invertita (`if (!jsonDocument.isObject())`) → fuori scope fase 1.
- `PublicIPHostMasker::mask()` ritorna sempre `true` → fuori scope fase 1.
- `src/app/main.cpp`: `translationsPath = applicationDir.exists("translations")` assegna un bool → fuori scope fase 1.
- Test originali: path di include di Catch2 errato, i test non compilano; in Rust i test fanno parte del crate.

## Rimozione del C++

L'utente ha chiesto la pulizia completa a fine porting, dopo verifica. Prima va creato un backup `tar.gz` della working tree in `/var/home/hybrid/Documenti/Progetti/pingnoo-loopdev/pingnoo-backup-<data>.tar.gz`.

Vanno rimossi: `src/`, `tests/`, `translations/`, `cmake/`, `docker/`, `dpkg/`, `installer/`, `pkg/`, `rpm/`, `travis/`, `tools/`, `pingnoo_support_python/`, `docs/Doxyfile`, `docs/autobuild/`, `docs/build/`, `docs/sphinx/`, `CMakeLists.txt`, `.travis.yml`, `.clang-tidy`, `.gitmodules`, `createhooks.py`, `deploy.py`, `pingnoo.dic`, `valgrind.sh`.

Vanno riscritti per Rust `README.md` e `DEVELOPING.md`. `LICENSE`, `COPYING.md`, `SECURITY.md`, `contributing.md`, `ROADMAP.md`, `.gitignore` e `artwork/` restano, con i riferimenti al C++ aggiornati dove serve. Il workspace Rust resta in `rust/`, senza spostamento in root. `docs/superpowers/` resta.

## Lasciato al costruttore

Nomi esatti di tipi e moduli, dettagli di threading, stile della UI, formato esatto dell'output CLI, modo di disegnare i timeout nel grafico. Il livello socket usa `libc` direttamente perché `MSG_ERRQUEUE` e i messaggi di controllo non sono esposti da crate di livello superiore.
