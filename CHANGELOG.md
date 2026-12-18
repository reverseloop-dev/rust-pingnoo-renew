# Changelog

## Novità 0.3.0

- Interfaccia bilingue italiano/inglese: due pulsanti ITA e ENG accanto al pulsante tema in alto a destra; un clic cambia subito la lingua dell'app.
- Campo Host con alone giallo animato che gira lungo il contorno; si spegne appena si scrive dentro. Ben visibile nel tema scuro e in quello chiaro.
- La firma `written by reverseloop-dev` è cliccabile e apre il README del repository GitHub: `README.md` (italiano) quando l'app è in italiano, altrimenti `README.en.md` (inglese); accanto compare la versione dell'app (`Ver. 0.3.0`), aggiornata automaticamente a ogni bump.
- La lingua scelta viene salvata in `settings.json` (`lang`) e mantenuta alla chiusura; al primo avvio il default è italiano.
- Tradotti in inglese barra dei comandi, schede, tabella degli hop, grafici e legende, gauge, linea di dettaglio, timeline, finestra Impostazioni, pannello Esporta, esportazione grafici PNG, dashboard web e messaggi di stato; in italiano tutto resta come prima.
- AppImage ricompilata per la versione 0.3.0.

## Funzionalità

- Riscrittura completa in Rust del progetto pingnoo (originale C++/Qt)
- Più sessioni di analisi in parallelo, una scheda per sessione
- Corsie orizzontali per hop: RTT e jitter nel tempo, scala verde/giallo/rosso, croce sui pacchetti persi, asse temporale
- Tre gauge tondi (perdita, RTT medio, jitter) della destinazione
- Pannello in stile Logstalgia accanto alla tabella: una paletta per ogni IP con switch "Tutti gli hop", palline = sonde ping fedeli alla realtà (una per sonda, RTT reale), colore verde/giallo/rosso per la latenza, pacchetto perso grigio che si dissolve con scia a fumo, flash del trattino di 3 s e onda d'urto al colpo, "il mio host" a sinistra
- Timeline con mini-mappa per rivedere la sessione nel tempo
- Linea di dettaglio: zoom con pulsanti 400/200/100 ms (default 200), griglia verticale a numero costante di righe, asse X "◀ Secondi ▶" mai sotto zero, asse Y in millisecondi, crocette rosse sui timeout, riga "1 quadratino = …"
- Cinque sezioni collassabili con freccia grigia, tutte aperte all'avvio, con un unico scroll sul lato sinistro
- Tema Scuro e Giallo, scala dell'interfaccia regolabile, transizioni animate
- Mascheramento degli host (regex e IP pubblico) su tabella, grafici, report, CSV e appunti, con aiuto in linea
- Reverse DNS asincrono degli hop
- Report testuale e CSV, copia negli appunti, salvataggio e ricaricamento delle sessioni
- Persistenza delle impostazioni con scrittura atomica
- Dashboard web su LAN: tasto "Web: OFFLINE/ONLINE" accanto a Impostazioni, su `http://<ip>:<porta>` (solo LAN, nessuna password), con tabella, gauge circolari in tempo reale e linea di dettaglio con gli stessi controlli dell'app
- Esporta 3D (Archify): pulsante accanto a Web che genera un HTML interattivo della rotta e lo apre nel browser (richiede `node` e la skill Archify)
- Invio nei campi Host o Intervallo avvia la sessione
- Riga di comando `--ping` e `--traceroute`
- AppImage con glibc 2.35 o successiva e controllo della versione nello script di packaging
- README in italiano e inglese con galleria di screenshot, logo con firma

## Bug corretti

- Reverse DNS che interrogava l'indirizzo con i byte invertiti
- Finestra "live" della sessione caricata ancorata al primo campione
- Cache di corsie e mini-mappa che potevano mostrare i dati di un'altra scheda
- Costo per frame di `range()` che cresceva con la lunghezza della sessione
- Barra della scoperta che restava bloccata dopo lo stop
- Hostname persi al riavvio e ora di inizio non riallineata
- CSV senza escaping (virgole, a capo, formule)
- `mask_addr` che ignorava le regex e IP con punto finale non mascherati
- Overflow e perdita di pacchetti nel calcolo della loss
- L'interruttore della maschera che non governava report, CSV e appunti
- Linea di dettaglio che mostrava l'hop sbagliato cambiando selezione
- Avvio automatico che avviava solo la scheda attiva
- Dissolvenze inerti e inerzia della timeline assente
- Flag di selezione manuale condiviso tra le sessioni
- Job su file con un solo slot e stato sulla scheda sbagliata
- Righe della tabella calcolate due volte per frame
- Larghezza negativa con finestra stretta
- Salvataggio delle impostazioni non atomico
- Argomenti dello strumento di cattura non validati
- Linea di dettaglio sparita dopo la modifica della legenda
- Copia del report non funzionante (mancava la feature clipboard di eframe)
- Grafici che collassavano dopo aver ripristinato la finestra da icona (timestamp dei campioni)
- Menu in alto che diventava trasparente o veniva coperto
- Contenuto che spariva scrollando
- Grafico tagliato a destra
- Sovrapposizioni nella barra dei comandi
- Toggle Ondulata/Spigoli apparentemente non funzionante (in realtà sub-pixel a zoom basso)
- AppImage non avviabile sull'host per glibc più recente del richiesto

## Changelog (English)

## What's new in 0.3.0

- Bilingual Italian/English interface: ITA and ENG buttons next to the theme button in the top-right corner; one click switches the app language immediately.
- Host field with an animated yellow glow rotating around its outline; it stops as soon as you type inside. Clearly visible in both dark and light themes.
- The `written by reverseloop-dev` signature is clickable and opens the repository README on GitHub: Italian `README.md` when the app language is Italian, English `README.en.md` otherwise; the app version (`Ver. 0.3.0`) is shown next to it and follows every version bump.
- The chosen language is saved in `settings.json` (`lang`) and kept across restarts; the first-run default is Italian.
- English translations for the command bar, tabs, hop table, charts and legends, gauges, detail line, timeline, Settings dialog, Export panel, PNG chart export, web dashboard and status messages; Italian stays as before.
- AppImage rebuilt for version 0.3.0.

### Features

- Complete rewrite of the pingnoo project in Rust (originally C++/Qt)
- Multiple analysis sessions in parallel, one tab per session
- Horizontal lanes per hop: RTT and jitter over time, green/yellow/red scale, cross on lost packets, time axis
- Three round gauges (loss, mean RTT, jitter) of the target
- Logstalgia-style panel next to the table: one paddle per IP with a "Tutti gli hop" switch, balls = real ping probes (one per probe, real RTT), green/yellow/red colour for latency, lost packet grey and dissolving with a smoke trail, 3 s dash flash and shockwave on impact, "il mio host" on the left
- Timeline with mini-map to review the session over time
- Detail line: zoom with 400/200/100 ms buttons (default 200), vertical grid with a constant number of rows, X axis "◀ Secondi ▶" never below zero, Y axis in milliseconds, red crosses on timeouts, "1 quadratino = …" row
- Five collapsible sections with a grey arrow, all open on start-up, with a single scroll bar on the left side
- Dark and Yellow themes, adjustable interface scale, animated transitions
- Host masking (regex and public IP) on table, charts, report, CSV and clipboard, with inline help
- Asynchronous reverse DNS of the hops
- Text and CSV report, copy to clipboard, saving and reloading sessions
- Settings persistence with atomic write
- Web dashboard on the LAN: "Web: OFFLINE/ONLINE" button next to Settings, at `http://<ip>:<port>` (LAN only, no password), with table, real-time round gauges and detail line with the same controls as the app
- 3D Export (Archify): button next to Web that generates an interactive HTML view of the route and opens it in the browser (requires `node` and the Archify skill)
- Enter in the Host or Intervallo field starts the session
- Command line `--ping` and `--traceroute`
- AppImage with glibc 2.35 or later and version check in the packaging script
- Italian and English README with screenshot gallery, logo with signature

### Fixed bugs

- Reverse DNS that queried the address with reversed bytes
- "Live" window of a loaded session pinned to the first sample
- Lanes and mini-map caches that could show another tab's data
- Per-frame cost of `range()` growing with session length
- Discovery bar stuck after stop
- Hostnames lost on restart and start time not realigned
- CSV without escaping (commas, newlines, formulas)
- `mask_addr` ignoring regexes and trailing-dot IPs not masked
- Overflow and packet loss in the loss calculation
- Mask switch not governing report, CSV and clipboard
- Detail line showing the wrong hop when the selection changed
- Auto-start that started only the active tab
- Inert fades and missing timeline inertia
- Manual selection flag shared between sessions
- File jobs with a single slot and status on the wrong tab
- Table rows computed twice per frame
- Negative width with a narrow window
- Non-atomic settings save
- Capture tool arguments not validated
- Detail line disappearing after changing the legend
- Report copy not working (missing the clipboard feature of eframe)
- Charts collapsing after restoring the window from icon (sample timestamps)
- Top menu turning transparent or getting covered
- Content disappearing while scrolling
- Chart clipped on the right
- Overlaps in the command bar
- Ondulata/Spigoli toggle seemingly not working (actually sub-pixel at low zoom)
- AppImage not starting on the host because of a glibc newer than required
