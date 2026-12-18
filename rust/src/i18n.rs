//! Lingue dell'interfaccia: italiano (predefinito) e inglese.

use serde::{Deserialize, Serialize};

/// Lingua dell'interfaccia.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Lang {
    #[default]
    It,
    En,
}

impl Lang {
    pub fn is_it(self) -> bool {
        matches!(self, Lang::It)
    }

    /// Traduce una stringa italiana; gli inglesi sconosciuti restano invariati.
    pub fn tr(self, it: &'static str) -> &'static str {
        if self.is_it() {
            return it;
        }
        match it {
            "Impostazioni" => "Settings",
            "sessione caricata" => "session loaded",
            "operazione interrotta" => "operation interrupted",
            "CSV esportato" => "CSV exported",
            "sessione salvata" => "session saved",
            "dashboard web fermata" => "web dashboard stopped",
            "sessione caricata: sola lettura" => "session loaded: read-only",
            "fermo" => "stopped",
            "nessun hop ha risposto" => "no hop replied",
            "socket ICMP non disponibile ({e}): serve net.ipv4.ping_group_range che copra l'utente; il fallback con socket raw non è implementato" => "ICMP socket unavailable ({e}): net.ipv4.ping_group_range must cover the user; raw socket fallback is not implemented",
            "Host" => "Host",
            "Hop" => "Hop",
            "Jitter" => "Jitter",
            "Gauge" => "Gauge",
            "Timeline" => "Timeline",
            "Live" => "Live",
            "TTL" => "TTL",
            "Hostname" => "Hostname",
            "Loss %" => "Loss %",
            "Min" => "Min",
            "Max" => "Max",
            "Loss" => "Loss",
            "Timeout" => "Timeout",
            "RTT" => "RTT",
            "MTU" => "MTU",
            "Scuro" => "Dark",
            "Giallo" => "Yellow",
            "Cambia tema" => "Switch theme",
            "Intervallo" => "Interval",
            "dominio o IP, es. google.it" => "domain or IP, e.g. google.it",
            "Pausa" => "Pause",
            "Avvia" => "Start",
            "Maschera host" => "Mask hosts",
            "Esporta" => "Export",
            "Esporta grafici" => "Export charts",
            "Dashboard web sulla LAN" => "Web dashboard on LAN",
            "Salva i grafici selezionati come PNG" => "Save selected charts as PNG",
            " · sola lettura" => " · read-only",
            "Nuova sessione" => "New session",
            "Cerca" => "Search",
            "ttl, indirizzo o hostname" => "ttl, address or hostname",
            "Indirizzo" => "Address",
            "Ultimo" => "Last",
            "Medio" => "Avg",
            "Tutti gli hop" => "All hops",
            "Le palline sono le sonde ping: il colore indica la latenza (verde bassa, gialla media, rossa alta); a destra i trattini sono gli IP, a sinistra il mio host." => {
                "The balls are ping probes: color shows latency (green low, yellow medium, red high); on the right the dashes are IPs, on the left my host."
            }
            "Seleziona un hop con risposte" => "Select a hop with replies",
            "Latenza per hop" => "Latency per hop",
            "Jitter per hop" => "Jitter per hop",
            "Barre RTT per hop" => "RTT bars per hop",
            "Gauge e linea di dettaglio" => "Gauges and detail line",
            "RTT: tempo che un pacchetto impiega ad andare e tornare, in ms." => {
                "RTT: time a packet takes to go and come back, in ms."
            }
            "Jitter: variazione tra un RTT e il successivo." => {
                "Jitter: variation between one RTT and the next."
            }
            "RTT minimo, medio e massimo di ogni hop." => {
                "Minimum, average and maximum RTT for each hop."
            }
            "Linea di dettaglio" => "Detail line",
            "Ondulata" => "Wavy",
            "Spigoli" => "Corners",
            "Nessun dato per questo hop" => "No data for this hop",
            "Seleziona un hop con risposte nella tabella o nelle corsie" => {
                "Select a hop with replies in the table or lanes"
            }
            "nessun dato" => "no data",
            "fine finestra (s)" => "window end (s)",
            "Indietro di 300 s" => "Back 300 s",
            "Avanti di 300 s" => "Forward 300 s",
            "Torna in tempo reale" => "Return to live",
            "RTT medio" => "Avg RTT",
            "percorso" => "path",
            "Tema" => "Theme",
            "Scala dell'interfaccia" => "Interface scale",
            "Soglia alert (%)" => "Alert threshold (%)",
            "Sonde" => "Probes",
            "URL sonda HTTP/HTTPS" => "HTTP/HTTPS probe URL",
            "https://esempio.it/ (vuoto = spenta)" => "https://example.com/ (empty = off)",
            "Sonda DNS (query A del host di sessione)" => {
                "DNS probe (A query for the session host)"
            }
            "Oscura IP pubblici" => "Hide public IPs",
            "Accende il mascheramento su tabella, grafici, report, CSV e appunti. Con la maschera accesa, gli host e gli indirizzi che corrispondono alle regex qui sotto vengono sostituiti da ***. Usala quando devi condividere, stampare o esportare i risultati. Se è spenta, l'IP pubblico qui sotto non ha effetto." => {
                "Turns on masking for the table, charts, reports, CSV and clipboard. With masking on, hosts and addresses matching the regexes below are replaced with ***. Use it when you need to share, print or export results. When off, the public IP option below has no effect."
            }
            "Con la maschera accesa, sostituisce da *** anche gli indirizzi IP pubblici del percorso. Restano visibili gli indirizzi di rete locale, di loopback e link-local. Usala quando non vuoi mostrare a terzi gli IP pubblici; se ti basta nascondere solo alcuni host, lasciala spenta e usa le regex." => {
                "With masking on, also replaces public IP addresses along the path with ***. Local network, loopback and link-local addresses remain visible. Use it when you do not want to show public IPs to others; if hiding just a few hosts is enough, leave it off and use regexes."
            }
            "Le due opzioni funzionano insieme: la maschera accende il filtro, l'IP pubblico decide se nascondere anche gli indirizzi pubblici. Con la maschera spenta nessun dato viene mascherato." => {
                "The two options work together: masking turns on the filter, public IP decides whether to hide public addresses too. With masking off no data is masked."
            }
            "Regex da mascherare (una per riga)" => "Regexes to mask (one per line)",
            "Applica" => "Apply",
            "Annulla" => "Cancel",
            "Percorso del file" => "File path",
            "Esporta CSV" => "Export CSV",
            "Copia report" => "Copy report",
            "Sessione (JSON)" => "Session (JSON)",
            "Salva sessione" => "Save session",
            "Carica sessione" => "Load session",
            "percorso CSV vuoto: indica un file" => "empty CSV path: specify a file",
            "report copiato negli appunti" => "report copied to clipboard",
            "Grafici" => "Charts",
            "Tempo" => "Time",
            "inizio" => "start",
            "fine" => "end",
            "nessun dato nella sessione" => "no data in the session",
            "Cartella iniziale" => "Initial folder",
            "Salva PNG" => "Save PNG",
            "Salva grafici PNG" => "Save PNG charts",
            "nessun hop" => "no hops",
            "pacchetto perso" => "lost packet",
            "perso" => "lost",
            "nessun hop da mostrare" => "no hops to show",
            "il mio host" => "my host",
            "Nessun dato" => "No data",
            "◀ Secondi ▶" => "◀ Seconds ▶",
            "Millisecondi" => "Milliseconds",
            "nessuno strumento clipboard disponibile" => "no clipboard tool available",
            "Apri il repository GitHub" => "Open the GitHub repository",
            "impossibile aprire il repository GitHub" => "could not open the GitHub repository",
            "Corsie RTT" => "RTT lanes",
            "Corsie jitter" => "Jitter lanes",
            "Barre RTT" => "RTT bars",
            _ => it,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_is_italian() {
        assert_eq!(Lang::default(), Lang::It);
        assert!(Lang::It.is_it());
        assert!(!Lang::En.is_it());
    }

    #[test]
    fn english_translates_known_strings() {
        assert_eq!(Lang::En.tr("Impostazioni"), "Settings");
        assert_eq!(Lang::En.tr("Tema"), "Theme");
        assert_eq!(Lang::En.tr("nessun hop"), "no hops");
    }

    #[test]
    fn unknown_strings_fall_back_to_italian() {
        assert_eq!(Lang::En.tr("TTL"), "TTL");
        assert_eq!(Lang::En.tr("stringa sconosciuta"), "stringa sconosciuta");
    }

    #[test]
    fn italian_passes_through_unchanged() {
        assert_eq!(Lang::It.tr("Impostazioni"), "Impostazioni");
        assert_eq!(Lang::It.tr("unknown"), "unknown");
    }
}
