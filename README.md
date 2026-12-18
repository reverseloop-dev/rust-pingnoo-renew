<h1 align="center">La velocità REALE della tua connessione è quella del suo punto più lento</h1>

<p align="center"><em>Controlla ogni tappa del percorso (hop) con pingnoo-renew per scovare il collo di bottiglia e capire come agire.</em></p>

<p align="center"><img src="docs/logo.svg" width="720" alt="pingnoo-renew"></p>

<p align="center">
  <img src="https://img.shields.io/badge/licenza-GPLv3-blue.svg" alt="Licenza GPLv3">
  <img src="https://img.shields.io/badge/Rust-2021-orange.svg" alt="Rust 2021">
  <img src="https://img.shields.io/badge/Linux-solo-2e8b57.svg" alt="Solo Linux">
  <img src="https://img.shields.io/badge/AppImage-x86__64-8a2be2.svg" alt="AppImage x86_64">
</p>

<p align="center">
  <a href="https://rustyard.store/apps/pingnoo-renew/"><img src="docs/rustyard.png" height="36" alt="Rustyard"></a><br>
  <strong>pingnoo-renew si trova nel <a href="https://rustyard.store/apps/pingnoo-renew/">Software Center Rustyard</a></strong>: installala da lì per tenerla sempre aggiornata.
</p>

Modifiche e bug corretti: [CHANGELOG.md](CHANGELOG.md)

**Italiano** · [English](README.en.md)

## Che cos'è

Fork di [pingnoo](https://github.com/nedrysoft/pingnoo) di Nedrysoft, riscritto da zero in Rust.
Fa un traceroute verso un host e poi continua a fare ping a ogni hop che risponde.
Perdita, RTT e jitter si accumulano hop per hop in una tabella, in corsie colorate e in gauge.

## Galleria

| Scuro (predefinito) | Giallo |
|---|---|
| <img src="docs/screenshots/main-dark.png" alt="finestra intera, tema scuro"> | <img src="docs/screenshots/main-yellow.png" alt="finestra intera, tema giallo"> |

*La stessa finestra nei due temi: in alto la barra dei comandi, poi le schede delle sessioni e la tabella degli hop, sotto i grafici, in fondo la timeline; l'ultima fascia ospita i gauge a sinistra e la linea di dettaglio a destra. Il tema si cambia dal sole/luna in alto a destra.*

## Perché esiste questo progetto

Questo progetto nasce dalle ceneri di [pingnoo](https://github.com/nedrysoft/pingnoo), l'analizzatore di rete di Nedrysoft rimasto senza manutenzione. Non è un semplice fork, ma il tentativo di riportarlo in vita e adattarlo a un uso quotidiano moderno.

Finora avevo sempre costruito i miei strumenti da zero, ma Pingnoo mi mancava: in tante occasioni — anche sulla connessione di casa — mi ha permesso di individuare a colpo d'occhio dov'era il collo di bottiglia e capire se un rallentamento partiva da:

* **Reti locali o Wi-Fi:** latenze o instabilità interne prima ancora di uscire su internet.
* **Linea del provider (ISP):** congestioni o variazioni lungo i primi passaggi verso la rete esterna.
* **Percorso intermedio o server remoto:** rallentamenti su nodi specifici lungo la rotta o sulla destinazione finale.
* **VPN attive o tunnel cifrati:** il traffico esce fluido verso il primo nodo, ma schizza la latenza o cala la banda quando entra nel server VPN, oppure si blocca solo su certi servizi a causa di MTU o saturazione del concentratore VPN.
* **Switch, cavi e porte di rete (inclusi link a 100 Mbps o loop):** un cavo danneggiato, una porta difettosa o una negoziazione degradata su uno switch possono creare micro-perdite o jitter tra due dispositivi della stessa LAN, anche quando il Wi-Fi o la fibra esterna sembrano a posto.
* **Doppio NAT, firewall o router casalingo in affanno:** la connessione verso l'esterno funziona a tratti, ma la latenza cresce proprio sull'hop del router locale quando ci sono troppe connessioni simultanee, regole di NAT o un secondo router/modem in cascata.
* **Roaming Wi-Fi o interferenze radio:** mentre ti sposti in casa o in ufficio, il dispositivo resta agganciato a un access point lontano o su un canale saturo: vedi subito picchi di latenza e packet loss sull'ultimo miglio wireless prima ancora di raggiungere il gateway.
* **Instradamento asimmetrico o peering saturo:** l'andata verso un server o un servizio cloud appare rapida, ma il ritorno passa da un percorso diverso e congestionato, oppure un singolo AS mostra perdite solo verso specifiche destinazioni.
* **DNS lento o non raggiungibile:** le pagine o le app impiegano secondi a partire anche se la connessione di rete ha latenza bassa, segno che il collo di bottiglia è nella risoluzione dei nomi e non nel trasporto dei pacchetti.

Quando ho visto che il progetto originale si era fermato, ho deciso di riprenderlo in mano con un doppio obiettivo: **dargli nuove funzionalità** e un'interfaccia più moderna. Già che c'ero, l'ho ricompilato interamente in **Rust** per puntare su prestazioni elevate, reattività e una base di codice più semplice da mantenere nel tempo.

Spero che vi piaccia. Come sempre, se avete consigli, segnalazioni o correzioni, aprite una pull request o scrivere a 4lbis@linuxmail.com

<p align="center">
  <picture>
    <source srcset="https://raw.githubusercontent.com/reverseloop-dev/rust-pingnoo-renew/main/docs/video/pingnoo-renew-demo.webp" type="image/webp">
    <img src="docs/video/pingnoo-renew-demo.gif" alt="video demo pingnoo-renew (loop)" width="640">
  </picture>
</p>

*Un minuto di tour dell'app, in loop: finestra e temi, tabella degli hop, pannello Logstalgia, corsie RTT e jitter, barre, linea di dettaglio con zoom, gauge, sonde HTTP/DNS/MTU, esporta grafici, PNG e HTML offline, dashboard web, impostazioni e AppImage. Dove il browser supporta il WebP animato carica la versione leggera (5,0 MB); altrimenti la GIF (5,4 MB). La versione MP4 1280×720 25 fps è in [docs/video/pingnoo-renew-demo.mp4](docs/video/pingnoo-renew-demo.mp4).*

## La finestra, sezione per sezione

Le cinque sezioni sono collassabili con una freccia grigia a destra del titolo, tutte aperte all'avvio; lo scroll è unico sul lato sinistro della finestra.

### Barra dei comandi

<img src="docs/screenshots/menu.png" alt="barra dei comandi">

*La barra dei comandi. A sinistra il nome, i campi Host e Intervallo (Invio in uno dei due campi avvia la sessione). Poi:*

- **1** Avvia/Pausa
- **2** Maschera: attiva/disattiva il mascheramento
- **3** Esporta
- **4** Impostazioni
- **5** il tasto `Web: OFFLINE/ONLINE` per la dashboard web
- **6** il tasto `Esporta grafici`
- **7** la firma `written by reverseloop-dev`
- **8** il nome del tema corrente e il toggle sole/luna

*Sotto la barra corre la riga di stato.*

### Schede delle sessioni

<img src="docs/screenshots/tabs.png" alt="schede delle sessioni">

*Più sessioni in parallelo:*

- **1** la scheda attiva, con la sua `×` di chiusura dentro la scheda
- **2** la seconda scheda di sessione
- **3** il `+` che apre una nuova sessione

### Tabella degli hop

<img src="docs/screenshots/hops.png" alt="tabella degli hop">

*Una riga per TTL con indirizzo, hostname, perdita, ultimo/minimo/medio/massimo RTT e jitter: RTT e jitter in millisecondi, perdita in percentuale.*

- **1** la riga selezionata, tinta a tutta larghezza con una barra d'accento a sinistra
- **2** la riga della destinazione in allarme, con tinta e barra rosse
- **3** la colonna del jitter

Il campo `Cerca` filtra le righe per TTL, indirizzo o hostname.

### Pannello in stile Logstalgia ([logstalgia.io](https://logstalgia.io/) e [github.com/acaudwell/Logstalgia](https://github.com/acaudwell/Logstalgia))

<img src="docs/screenshots/pong.png" alt="pannello Logstalgia accanto alla tabella">

*Alla destra della tabella, il traffico in stile Logstalgia: «il mio host» sta a sinistra e per ogni IP c'è un'asticella (paletta); lo switch `Tutti gli hop` mostra tutte le palette, altrimenti quella dell'hop selezionato.*

- **1** le palline sono le sonde ping: una pallina per sonda reale, il tempo di volo è limitato a 300–5000 ms per leggibilità
- **2** colore verde/giallo/rosso secondo la latenza
- **3** il pacchetto perso è grigio e si dissolve, con la scia a fumo
- **4** al colpo la paletta colpita lampeggia per 3 s e parte un'onda d'urto

*La striscia di log in alto elenca le sonde come `seq N · X ms` (o `seq N · perso`).*

### Corsie RTT

| Scuro | Giallo |
|---|---|
| <img src="docs/screenshots/lanes-dark.png" alt="corsie RTT, tema scuro"> | <img src="docs/screenshots/lanes-yellow.png" alt="corsie RTT, tema giallo"> |

*Una corsia per hop, un campione per colonna:*

- **1** verde = RTT basso
- **2** giallo = RTT medio
- **3** rosso = picco oltre la soglia alta
- **4** la croce, più piccola, del pacchetto perso

*Sotto le corsie l'asse del tempo va da `-600 s` a `0 s`.*

Passando il mouse su una corsia compare un tooltip con minimo e massimo in ms, il tempo e l'ora UTC; un clic sulla corsia seleziona l'hop.

L'RTT è il tempo che un pacchetto impiega per arrivare a un hop e tornare indietro, misurato in millisecondi.

### Legenda delle soglie

<img src="docs/screenshots/legend.png" alt="legenda delle soglie">

*La legenda ripete i limiti in uso:*

- **1** verde sotto i 30 ms
- **2** giallo sotto i 100 ms
- **3** rosso da 100 ms in su
- **4** la croce dei pacchetti persi

*Le stesse soglie si cambiano dalle Impostazioni.*

### Corsie di jitter

<img src="docs/screenshots/jitter-lanes.png" alt="corsie di jitter">

*Come le corsie RTT, ma sulla variazione fra un campione e l'altro:*

- **1** una cella di jitter alto
- **2** una cella di jitter basso
- **3** la legenda del blocco con le soglie di jitter, 10 ms e 30 ms

Il jitter è la variazione tra un RTT e il successivo: più è alto, più la connessione è instabile.

### Barre RTT per hop

<img src="docs/screenshots/bars.png" alt="barre RTT per hop">

*Un colpo d'occhio sulla distribuzione:*

- **1** la barra va dal minimo al massimo
- **2** il marcatore indica il valore medio sulla barra min-max

Un clic sulla barra seleziona l'hop.

### Linea di dettaglio

| Ondulata | A spigoli |
|---|---|
| <img src="docs/screenshots/detail-wavy.png" alt="linea di dettaglio ondulata"> | <img src="docs/screenshots/detail-corners.png" alt="linea di dettaglio a spigoli"> |

*Lo stesso hop, due modi di disegnare la linea:*

- **1** la legenda, sopra il grafico
- **2** l'asse y in millisecondi, da 0 al fondo scala dello zoom (1000/400/200/100 ms, default 100)
- **3** l'asse x `◀ Secondi ▶` limitato alla finestra, mai sotto zero
- **4** le crocette rosse dei timeout

*I pulsanti di zoom 1000/400/200/100 ms (il 1000 ms è il primo) e la rotella cambiano scala fino a griglie da 10 ms; la griglia verticale ha 10 righe costanti e, sotto il grafico, la riga `1 quadratino = … ms/s` dice quanto vale ogni quadratino. La freccia punta allo stesso picco, arrotondato nella versione ondulata e spezzato in quella a spigoli. La scelta si fa dal selettore Ondulata/Spigoli accanto alla linea di dettaglio.*

<img src="docs/screenshots/detail-pair.png" alt="le due rese della linea di dettaglio affiancate">

*Le due rese affiancate, dallo stesso istante:*

- **1** ondulata
- **2** a spigoli

*Con lo stesso picco nello stesso punto.*

<img src="docs/screenshots/detail-zoom.png" alt="zoom della linea di dettaglio">

*Zoom a 100 ms (il predefinito) con i pulsanti 1000/400/200/100: la griglia verticale a numero costante di righe, l'asse x `◀ Secondi ▶`, le crocette rosse dei timeout e la riga `1 quadratino = … ms/s`.*

### Gauge

| Perdita | RTT medio | Jitter |
|---|---|---|
| <img src="docs/screenshots/gauge-loss.png" alt="gauge della perdita"> | <img src="docs/screenshots/gauge-rtt.png" alt="gauge del RTT"> | <img src="docs/screenshots/gauge-jitter.png" alt="gauge del jitter"> |

*Un gauge per metrica:*

- **1** banda verde
- **2** banda gialla
- **3** banda rossa
- **4** la tacca che segna il valore, con il numero al centro
- **5** l'etichetta con l'unità
- **6** minimo e massimo ai lati della scala

*Le tre bande restano sempre visibili, la parte oltre il valore è attenuata e non c'è arco azzurro. I gauge riassumono l'hop di destinazione (l'ultimo hop con un indirizzo).*

<img src="docs/screenshots/gauges-yellow.png" alt="i tre gauge insieme, tema giallo">

*I tre gauge affiancati nel tema chiaro, nell'ordine in cui compaiono: perdita, RTT medio e jitter con le stesse bande verde/giallo/rosso.*

<img src="docs/screenshots/gauges-good.png" alt="i tre gauge tutti in fascia verde">

*I tre gauge con tutti i valori in fascia verde:*

- **1** perdita
- **2** RTT medio
- **3** jitter

*Ognuno con la tacca del valore dentro la banda verde.*

### Sonde HTTP/HTTPS, DNS e MTU

<img src="docs/screenshots/sonde.png" alt="sonde HTTP, DNS e MTU nella riga dei gauge e nella linea di dettaglio">

*Le sonde extra nella fascia in basso:*

- **1** gauge `HTTP (ms)`, `DNS (ms)` e `MTU (B)` in una seconda riga, con il nome della sonda in piccolo sotto (`example.com`, `google.it`, `percorso`)
- **2** la linea di dettaglio con le tre serie: RTT azzurra, HTTP viola, DNS arancione
- **3** lo zoom automatico: 1000 ms se l'host è un dominio, 100 ms se è un IP

*Impostazioni → Sonde: il campo URL HTTP/HTTPS (vuoto = sonda spenta, es. `https://example.com/`; richiesta HEAD con fallback GET, timeout 5 s) e la checkbox `Sonda DNS`, attiva di default (query A del nome host della sessione al resolver di sistema, primo nameserver IPv4; saltata se il campo Host è un IP). La sonda MTU (PMTUD via UDP con DF, senza privilegi) è sempre attiva: misura l'MTU del percorso in byte, scala 1280–1500 con bande invertite (rosso sotto 1380, giallo 1380–1480, verde da 1480). Le sonde partono dopo la scoperta, allo stesso intervallo della sessione, e si salvano nel file sessione. Nell'app e nella dashboard web live le tre linee sono colorate e continue; nei file di stampa (PNG e HTML offline) i colori sono più scuri e i tratti diversi: RTT continua, HTTP tratteggiata, DNS puntinata, con legenda.*

<img src="docs/screenshots/sonde-impostazioni.png" alt="sezione Sonde nelle Impostazioni">

*La finestra Impostazioni, sezione Sonde:*

- **1** il campo URL della sonda HTTP/HTTPS
- **2** la checkbox della sonda DNS (query A del host di sessione)

### Timeline e mini-mappa

<img src="docs/screenshots/timeline.png" alt="timeline e mini-mappa">

- **1** lo slider sposta una finestra di 600 s lungo l'intera sessione registrata, i pulsanti ◀/▶ la spostano di 300 s
- **2** la mini-mappa mostra l'intera sessione e la finestra attiva
- **3** il pulsante Live torna in tempo reale

*Un clic sulla mini-mappa salta a quel punto.*

### Scoperta del percorso

<img src="docs/screenshots/discovery.png" alt="scoperta del percorso in corso">

*Durante la scoperta la tabella si riempie un hop alla volta:*

- **1** la barra di avanzamento, una striscia sottile sotto il testo che non copre la scritta

*Alla fine gli hop che rispondono diventano bersagli ping e i grafici partono.*

### Quando qualcosa va storto

<img src="docs/screenshots/error-state.png" alt="sessione in errore per risoluzione fallita">

*Una risoluzione fallita:*

- **1** la sessione segnalata in errore
- **2** il messaggio nella riga di stato

*La finestra resta aperta e si può correggere l'host.*

<p align="center">
  <a href="https://rustyard.store/apps/pingnoo-renew/"><img src="docs/rustyard.png" height="28" alt="Rustyard"></a><br>
  <strong>pingnoo-renew si trova nel <a href="https://rustyard.store/apps/pingnoo-renew/">Software Center Rustyard</a></strong>: aggiornamenti automatici.
</p>

## Mascherare gli host

<img src="docs/screenshots/masking.png" alt="tabella con il mascheramento attivo">

*Con il mascheramento attivo:*

- **1** gli IP pubblici sostituiti da `***`
- **2** gli hostname mascherati
- **3** gli indirizzi privati ancora visibili

Le regole sono due, e si combinano: una lista di espressioni regolari scritte dall'utente e il rilevamento automatico dell'IP pubblico (tutto ciò che non è privato, loopback, link-local, CGNAT o `0.0.0.0/8`). Il mascheramento vale per tabella, grafici, report, CSV, appunti e dashboard web.

<img src="docs/screenshots/settings.png" alt="finestra delle impostazioni">

*La finestra Impostazioni:*

- **1** il cursore Scala dell'interfaccia (default 1,25, da 1,0 a 2,0)
- **2** le soglie

*Tema, intervallo e mascheramento stanno nella stessa finestra.*

<img src="docs/screenshots/settings-invalid.png" alt="impostazioni con una regex non valida">

*Con una regex non valida:*

- **1** il campo delle regex
- **2** l'elenco delle regex scartate, che le segnala invece di applicarle

## Report, export e sessioni

<img src="docs/screenshots/export.png" alt="pannello di export">

*Il pannello Esporta: CSV del report, copia del report testuale negli appunti, salvataggio della sessione in JSON e ricarica di una sessione salvata. Una sessione ricaricata si apre in sola lettura, ma timeline e grafici restano navigabili.*

## Dashboard web

<img src="docs/screenshots/web.png" alt="dashboard web">

*Il tasto `Web: OFFLINE/ONLINE` accanto a Impostazioni accende la dashboard: ascolta su tutte le interfacce (`0.0.0.0:8080`, una porta libera se occupata), senza password, raggiungibile su `http://<ip>:<porta>`; è pensata per la LAN ma resta esposta oltre se l'host ha IP pubblici.*

- **1** la tabella degli hop
- **2** i gauge circolari in tempo reale, con la seconda riga HTTP/DNS/MTU quando le sonde sono attive
- **3** la linea di dettaglio con gli stessi controlli dell'app: 1000/400/200/100 ms (default 100), Ondulata/Spigoli, e le linee extra HTTP (viola) e DNS (arancione) continue e colorate nel live; in fondo la striscia di celle TTL

*Il link `Scarica HTML` nell'intestazione scarica uno snapshot del momento con lo stesso aspetto della dashboard, apribile offline (niente rete), in un file chiamato `pingnoo-snapshot-reverseloop_dev.html`: dove il browser lo permette chiede dove salvare, altrimenti usa il download del browser.*

*Prudenza: non esporla su Internet senza protezione, perché chiunque raggiunga la porta vede i dati della sessione.*

<img src="docs/screenshots/web-offline.png" alt="snapshot HTML offline, pronto per la stampa">

*Lo snapshot HTML scaricato con `Scarica HTML`: sfondo bianco e testo scuro, pensato per stampare su un foglio bianco; gauge (anche la seconda riga HTTP/DNS/MTU con il nome della sonda), linea di dettaglio con le tre linee distinte in stampa (RTT continua, HTTP tratteggiata, DNS puntinata, colori più scuri) e relativa legenda, pulsanti 1000/400/200/100 (default 100) e tabella restano leggibili.*

## Esporta grafici (PNG)

<img src="docs/screenshots/esporta-grafici.png" alt="finestra Esporta grafici">

*La finestra Esporta grafici:*

- **1** le checkbox dei grafici (corsie RTT, corsie jitter, barre RTT, linea di dettaglio, gauge, timeline)
- **2** i due cursori del range temporale, inizio e fine, con data e ora UTC accanto a ciascuno
- **3** la cartella iniziale
- **4** `Salva PNG`, che apre la finestra di salvataggio per scegliere dove salvare e con quale nome (predefinito `pingnoo-grafici-reverseloop_dev.png`)

<img src="docs/screenshots/export-png.png" alt="PNG esportato, unico file bianco">

*Il PNG esportato: un unico file `pingnoo-grafici-reverseloop_dev.png` con tutti i grafici selezionati impilati in verticale, lo stesso range temporale su tutti, sfondo bianco e testo scuro per la stampa su carta. Il PNG include i gauge extra HTTP/DNS/MTU con il nome della sonda e, nella linea di dettaglio, le tre linee distinte per la stampa (RTT continua, HTTP tratteggiata, DNS puntinata, colori più scuri) con legenda. In cima a ogni grafico c'è l'intestazione `il mio host -> <target>` e l'intervallo `dal <data e ora> al <data e ora> UTC`.*

## Riga di comando

<img src="docs/screenshots/cli.png" alt="output della riga di comando">

*Le due modalità senza finestra: `--traceroute <host>` elenca gli hop con TTL, indirizzo e codice di risposta, con `--max-hops` e `--timeout-ms`; `--ping <host>` misura un solo hop e ne stampa i tempi, con `--ttl`, `--count` e `--interval-ms` a disposizione. Il flag `--exit-after <secondi>` chiude la GUI da sola.*

```bash
pingnoo-renew --traceroute example.com --max-hops 20
pingnoo-renew --ping example.com --count 10 --interval-ms 500
```

## AppImage

<img src="docs/screenshots/appimage.png" alt="AppImage in modalità CLI">

*L'AppImage in modalità CLI: `--traceroute` e `--ping` girano dal pacchetto, che contiene binario e voce desktop e gira su una distribuzione Linux recente senza installare nulla.*

## Parti tecniche

<details>
<summary>Compilare dal sorgente</summary>

Serve un toolchain Rust con l'edizione 2021 e le librerie di runtime elencate in [Requisiti Linux](#requisiti-linux).

```bash
cd rust && cargo build --release
```

Il binario è `rust/target/release/pingnoo-renew`. Senza argomenti apre la GUI; `--ping` e `--traceroute` girano senza finestra. Le dipendenze dirette sono poche: `eframe` 0.38 con backend `glow`, `egui_plot` 0.39, `libc`, `regex`, `serde` e `serde_json`, più `ureq` 2 (rustls) per la sonda HTTP/HTTPS, `rfd` 0.18 per il dialog di salvataggio e `png` 0.18 per l'export.

</details>

<details>
<summary>Test</summary>

```bash
cd rust && cargo test
cd rust && cargo clippy --all-targets -- -D warnings
```

I test unitari coprono motore, impostazioni, masking, report e bucket dei grafici con sonde simulate. `rust/tests/loopback.rs` apre un socket ICMP vero sul loopback e si salta da solo se il socket non è disponibile: una suite verde non prova che l'ICMP funzioni sulla tua macchina.

</details>

<details>
<summary>Packaging dell'AppImage</summary>

```bash
bash rust/packaging/appimage.sh
```

Lo script ricompila il binario release, riempie un AppDir nuovo con binario, file `.desktop` e icona, e impacchetta con un `appimagetool` fissato a una versione di cui verifica il checksum a ogni giro. Al primo avvio lo strumento viene scaricato, quindi serve rete una volta sola. Il risultato è `pingnoo-renew-x86_64.AppImage` nella radice del repository.

</details>

<details>
<summary>Come funziona il socket ping</summary>

Ogni sonda è una echo request ICMP inviata da un socket ping non privilegiato: `socket(AF_INET, SOCK_DGRAM, IPPROTO_ICMP)`. Il kernel assegna l'identificatore di echo e consegna solo le risposte di quel socket, quindi non servono privilegi. Sul socket è attivo anche `IP_RECVERR`.

La scoperta manda echo request con TTL 1, 2, 3, … impostando `IP_TTL` prima di ogni invio. Il router che porta il TTL a zero risponde `TimeExceeded`; su un socket ping quella risposta non arriva come pacchetto normale ma come voce della coda errori, e comunque dice quale router l'ha mandata. Il tempo si misura alla lettura della risposta, quindi anche il `TimeExceeded` di un router intermedio porta con sé un tempo reale, come la `EchoReply` del bersaglio.

Gli hop che non rispondono mai restano in tabella senza indirizzo. Finita la scoperta, l'indirizzo di ogni hop diventa un bersaglio ping e il motore lo sonda a rotazione all'intervallo configurato.

</details>

<details>
<summary>Formato del CSV e del file di sessione</summary>

Il CSV ha intestazione fissa e una riga per hop, con i valori assenti lasciati vuoti:

```text
ttl,address,hostname,loss_pct,last_ms,min_ms,avg_ms,max_ms,jitter_ms
```

Il file di sessione è JSON: host, intervallo, `started_epoch`, e per ogni hop TTL, indirizzo, hostname, conteggi di risposte e timeout, min/max/medio/ultimo/jitter più la serie dei campioni `(secondi, rtt opzionale)`. Il file di sessione **non** viene mascherato: il mascheramento si applica a tabella, grafici, report, CSV, appunti e dashboard web, non ai dati grezzi salvati.

</details>

<details>
<summary>Impostazioni salvate</summary>

Le preferenze stanno in `~/.config/pingnoo-renew/settings.json` (o sotto `$XDG_CONFIG_HOME`), in JSON leggibile. Contengono tema, scala dell'interfaccia (default 1,25, limitata a 1,0–2,0), intervallo, le sei soglie di RTT, jitter e perdita, la soglia di alert, l'interruttore del masking, il flag dell'IP pubblico, la lista di regex, l'URL della sonda HTTP (`http_probe_url`, vuoto = spenta) e la sonda DNS (`dns_probe`, attiva di default). I campi mancanti in un file vecchio tornano al default, quindi un aggiornamento non rompe il file.

</details>

<details>
<summary>Prestazioni e scelte per la fluidità</summary>

Ogni hop tiene 3600 campioni, la finestra della timeline è di 600 secondi e il disegno delle corsie lavora su bucket: i campioni vengono ridotti al numero di colonne effettivamente visibili prima di essere disegnati, così il disegno dipende dalle colonne visibili; il ricalcolo dei bucket resta limitato dal tetto di 3600 campioni per hop. Reverse DNS, salvataggio e caricamento girano su thread di lavoro: quasi tutto l'I/O è su thread; il salvataggio delle impostazioni all'uscita e la copia negli appunti avvengono sul thread dell'interfaccia. Le animazioni del tema e dei gauge sono brevi e non bloccanti.

</details>

<details>
<summary>Limiti noti</summary>

- Solo Linux: Windows e macOS non sono supportati.
- Niente IPv6: il socket ICMP è solo v4.
- Nessun plugin, nessuna mappa, nessun GeoIP.
- La riscrittura non è una sostituzione completa del pingnoo originale.
- Il file di sessione non è mascherato (vedi sopra).
- L'interfaccia è solo in italiano; questa è la sua traduzione inglese nel README, non nell'app.

</details>

## Requisiti Linux

- Un socket ping non privilegiato: `net.ipv4.ping_group_range` deve coprire il tuo utente.

  ```bash
  sudo sysctl -w net.ipv4.ping_group_range="0 2147483647"
  ```

  Senza, nella GUI la sessione va in stato d'errore con il messaggio e il tentativo si ferma; nella CLI il programma esce con codice 2. Non c'è fallback su socket raw.
- Le librerie di runtime `libX11.so.6`, `libGL.so.1`, `libEGL.so.1`, `libwayland-client.so.0` e `libxkbcommon.so.0`.
- Un toolchain Rust (edizione 2021) solo se compili dal sorgente.
- I timestamp vengono dal clock di sistema: la precisione è quella che il kernel e la rete concedono, nell'ordine dei decimi di millisecondo. Non è un misuratore hardware.

## In arrivo

- Solo AppImage: niente applicazione nativa per Windows, su Windows si usa WSL. La scelta serve a concentrare le forze su un solo pacchetto, così da tenerlo aggiornato più facilmente.
- Porting per Alpine Linux (in lavorazione).
- Probabile porting per Android (APK).
- Plugin
- Mappa e GeoIP
- Lingua dell'interfaccia: italiano e inglese selezionabili dalle impostazioni

## Licenza

pingnoo-renew è distribuito con la [GNU General Public License v3.0](LICENSE), la stessa licenza del pingnoo originale. Distribuito così com'è, senza garanzie.

## Crediti

Questa versione non ufficiale nasce da [pingnoo](https://github.com/nedrysoft/pingnoo) e non è affiliata né approvata dal progetto originale. Grazie a Nedrysoft e Adrian Carpenter, che hanno creato e mantenuto pingnoo, e a chiunque ci abbia contribuito: la riscrittura parte da quel lavoro e da quelle idee su cosa debba mostrare un analizzatore di traceroute.

## Segnalazioni bug

Per segnalare bug: [4lbis@linuxmail.com](mailto:4lbis@linuxmail.com)

Canale IRC: **#tuxlab.site** • **Libera.Chat**

<p align="center">
  <img src="docs/icon.png" alt="pingnoo-renew" width="180">
</p>

Se il progetto ti è piaciuto, metti una stella su GitHub: [reverseloop-dev/rust-pingnoo-renew](https://github.com/reverseloop-dev/rust-pingnoo-renew).

<p align="center">
  <a href="https://rustyard.store/apps/pingnoo-renew/"><img src="docs/rustyard.png" height="40" alt="Rustyard"></a><br>
  <strong>pingnoo-renew si trova nel <a href="https://rustyard.store/apps/pingnoo-renew/">Software Center Rustyard</a></strong>: tienila sempre aggiornata da lì.
</p>
