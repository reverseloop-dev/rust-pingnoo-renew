# Sonde HTTP/HTTPS e DNS — design

Data: 2026-12-16. Spec di riferimento: `docs/superpowers/specs/2026-12-16-esporta-grafici-design.md` (pattern progetto).

## Intent

Aggiungere due sonde oltre all'ICMP:
1. **HTTP/HTTPS**: tempo di risposta applicativo di un URL (HEAD, fallback GET su 405/501; qualunque status HTTP conta come risposta; timeout 5 s; TLS con `ureq` 2 rustls+webpki, pure Rust). Serve a distinguere rete lenta da servizio lento; solo verso il target, non per-hop.
2. **DNS**: latenza del resolver di sistema su query A del nome host della sessione (UDP 53, primo `nameserver` IPv4 di `/etc/resolv.conf`, timeout 2 s; risposta valida = ID corrispondente e bit QR).

## Configurazione (Settings, nuovo gruppo "Sonde")

- `http_probe_url: String` (default `""` = sonda spenta)
- `dns_probe: bool` (default `false`)
- Campi con `serde(default)` → file vecchi compatibili.
- Le impostazioni si applicano alle sessioni (campi `Session.http_url`, `Session.dns_probe`); le sonde partono alla prossima scoperta (come il ping ICMP).
- DNS spenta se l'host sessione è un IPv4 o non c'è nameserver.

## Campionamento

- Partono alla fine della scoperta (`DiscoveryDone`), stesso intervallo della sessione, `t` relativo a `Session.start`.
- Ogni sonda ha una `ProbeSeries { kind: ProbeKind (Http|Dns), target: String, data: HopData }` in `Session.extras: Vec<ProbeSeries>` (riuso di HopData: ring 3600, medie/min/max/jitter/loss).
- Risultato = `Some(ms)` (in secondi come HopData) oppure `None` = perso/timeout.
- Thread dedicati con stop channel; `Session::stop()` li ferma; `discover()` azzera `extras`.
- Salvati nel file sessione: `SavedSession.probes: Vec<SavedProbe>` con `#[serde(default)]`.

## Visualizzazione (app)

- **Linea di dettaglio**: due linee extra sul grafico, colori distinti: HTTP viola `#A78BFA`, DNS arancione `#FB923C`; legenda aggiornata con voci HTTP/DNS.
- **Gauge**: nuova riga "a capo" sotto i tre esistenti con gauge **HTTP ms** e **DNS ms** (valore = media ms della serie, bande soglia RTT warn/bad, etichette distinte). Altezza fascia inferiore aumentata quando ci sono extra.
- Tabella hop e corsie restano solo hop ICMP.

## Non-obiettivi (questa fase)

- Dashboard web/HTML offline e export PNG non includono le sonde.
- CSV/report non cambiano.
- Niente configurazione del resolver (si usa quello di sistema).

## Dipendenze

- `ureq = { version = "2.12", default-features = false, features = ["tls"] }` in `rust/Cargo.toml` (pure Rust; verificare il tetto glibc 2.35 in packaging).
