//! Report testuale e CSV di una sessione.

use eframe::egui;

use crate::mask::Masker;
use crate::session::Session;
use crate::settings::Settings;

/// Report leggibile: intestazione, una riga per hop, avviso se la loss supera la soglia.
pub fn text_report(session: &Session, masker: &Masker, settings: &Settings) -> String {
    let (start, end) = session.range().unwrap_or((0.0, 0.0));
    let it = session.lang.is_it();
    let mut out = if it {
        format!(
            "Sessione: {}\nIntervallo: {}\nDurata: {:.1} s\n",
            masker.mask(&session.host),
            session.interval,
            end - start
        )
    } else {
        format!(
            "Session: {}\nInterval: {}\nDuration: {:.1} s\n",
            masker.mask(&session.host),
            session.interval,
            end - start
        )
    };
    for hop in &session.hops {
        let hostname = hop
            .hostname
            .as_deref()
            .map_or_else(String::new, |n| masker.mask(n));
        let last_label = if it { "ultimo" } else { "last" };
        let avg_label = if it { "medio" } else { "avg" };
        out.push_str(&format!(
            "ttl={}  {}  {}  loss {}  {last_label} {} ms  min {} ms  {avg_label} {} ms  max {} ms  jitter {} ms\n",
            hop.ttl,
            masker.mask_addr(hop.addr),
            dash(hostname),
            dash(percent(hop.packet_loss())),
            dash(ms(hop.last)),
            dash(ms(hop.min)),
            dash(ms(hop.avg)),
            dash(ms(hop.max)),
            dash(ms(hop.jitter)),
        ));
    }
    if session.alert {
        let loss = session.target().map_or(-1.0, |h| h.packet_loss());
        if it {
            out.push_str(&format!(
                "ALLARME: loss {} oltre la soglia {}%\n",
                dash(percent(loss)),
                settings.alert_loss_pct
            ));
        } else {
            out.push_str(&format!(
                "ALERT: loss {} above threshold {}%\n",
                dash(percent(loss)),
                settings.alert_loss_pct
            ));
        }
    }
    out
}

/// Report CSV: intestazione fissa e una riga per hop, valori assenti vuoti.
pub fn csv_report(session: &Session, masker: &Masker) -> String {
    let mut out =
        String::from("ttl,address,hostname,loss_pct,last_ms,min_ms,avg_ms,max_ms,jitter_ms\n");
    for hop in &session.hops {
        let addr = hop
            .addr
            .map(|a| masker.mask_addr(Some(a)))
            .unwrap_or_default();
        let hostname = hop
            .hostname
            .as_deref()
            .map_or_else(String::new, |n| masker.mask(n));
        out.push_str(&format!(
            "{},{},{},{},{},{},{},{},{}\n",
            hop.ttl,
            csv_field(&addr),
            csv_field(&hostname),
            csv_field(&percent(hop.packet_loss())),
            csv_field(&ms(hop.last)),
            csv_field(&ms(hop.min)),
            csv_field(&ms(hop.avg)),
            csv_field(&ms(hop.max)),
            csv_field(&ms(hop.jitter)),
        ));
    }
    out
}

pub fn copy_to_clipboard(ctx: &egui::Context, text: String) {
    ctx.copy_text(text);
}

/// Quoting RFC 4180 (virgolette raddoppiate) e neutralizzazione delle formule
/// (`=`, `+`, `-`, `@` in testa) che un foglio di calcolo eseguirebbe.
fn csv_field(value: &str) -> String {
    let guarded = if value.starts_with(['=', '+', '-', '@']) {
        format!("'{value}")
    } else {
        value.to_string()
    };
    if guarded.contains([',', '"', '\n', '\r']) {
        format!("\"{}\"", guarded.replace('"', "\"\""))
    } else {
        guarded
    }
}

fn ms(seconds: f64) -> String {
    if seconds < 0.0 {
        String::new()
    } else {
        format!("{:.1}", seconds * 1000.0)
    }
}

fn percent(value: f64) -> String {
    if value < 0.0 {
        String::new()
    } else {
        format!("{value:.1}")
    }
}

fn dash(value: String) -> String {
    if value.is_empty() {
        "-".to_string()
    } else {
        value
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::HopData;
    use std::net::Ipv4Addr;

    fn session() -> Session {
        let mut s = Session::new(1);
        s.host = "example.com".to_string();
        s.interval = "1s".to_string();
        let mut router = HopData::new(1, Some(Ipv4Addr::new(192, 168, 1, 1)));
        router.set_hostname("router.local".to_string());
        router.record(0.0, Some(0.010));
        router.record(1.0, Some(0.012));
        s.hops.push(router);
        let mut host = HopData::new(2, Some(Ipv4Addr::new(8, 8, 8, 8)));
        host.record(0.0, Some(0.020));
        host.record(1.0, None);
        s.hops.push(host);
        s
    }

    fn masker() -> Masker {
        Masker::new(&[], true)
    }

    #[test]
    fn text_report_lists_every_hop_with_masked_host() {
        let report = text_report(&session(), &masker(), &Settings::default());
        assert!(report.contains("ttl=1"), "{report}");
        assert!(report.contains("ttl=2"), "{report}");
        assert!(report.contains("***"), "{report}");
        assert!(!report.contains("8.8.8.8"), "{report}");
        assert!(report.contains("loss"), "{report}");
    }

    #[test]
    fn text_report_follows_english_language() {
        let mut s = session();
        s.alert = true;
        s.set_lang(crate::i18n::Lang::En);
        let report = text_report(&s, &masker(), &Settings::default());
        assert!(report.starts_with("Session: "), "{report}");
        assert!(report.contains("\nInterval: "), "{report}");
        assert!(report.contains("\nDuration: "), "{report}");
        assert!(report.contains(" last "), "{report}");
        assert!(report.contains(" avg "), "{report}");
        assert!(report.contains("ALERT:"), "{report}");
        assert!(report.contains("above threshold"), "{report}");
        assert!(!report.contains("Sessione:"), "{report}");
        assert!(!report.contains("ALLARME"), "{report}");
    }

    #[test]
    fn text_report_marks_alert() {
        let mut s = session();
        s.alert = true;
        let report = text_report(&s, &masker(), &Settings::default());
        assert!(report.contains("ALLARME"), "{report}");
    }

    #[test]
    fn csv_report_has_header_and_one_row_per_hop() {
        let csv = csv_report(&session(), &masker());
        let lines: Vec<&str> = csv.lines().collect();
        assert_eq!(lines.len(), 3, "{csv}");
        let fields: Vec<&str> = lines[0].split(',').collect();
        assert_eq!(
            fields,
            [
                "ttl",
                "address",
                "hostname",
                "loss_pct",
                "last_ms",
                "min_ms",
                "avg_ms",
                "max_ms",
                "jitter_ms"
            ]
        );
        for line in &lines[1..] {
            assert_eq!(line.split(',').count(), fields.len(), "{line}");
        }
    }

    #[test]
    fn csv_report_leaves_missing_values_empty() {
        let mut s = Session::new(2);
        s.hops
            .push(HopData::new(1, Some(Ipv4Addr::new(192, 168, 1, 1))));
        let csv = csv_report(&s, &masker());
        let mut lines = csv.lines();
        lines.next();
        assert_eq!(lines.next().unwrap(), "1,192.168.1.1,,,,,,,");
        assert_eq!(lines.next(), None);
    }

    fn csv_session(hostname: &str) -> Session {
        let mut s = Session::new(3);
        let mut hop = HopData::new(1, Some(Ipv4Addr::new(10, 0, 0, 1)));
        hop.set_hostname(hostname.to_string());
        hop.record(0.0, Some(0.010));
        s.hops.push(hop);
        s
    }

    /// Parser CSV minimo (virgolette RFC 4180, newline dentro i campi) per contare i campi.
    fn parse_csv(text: &str) -> Vec<Vec<String>> {
        let mut records = Vec::new();
        let mut record = Vec::new();
        let mut field = String::new();
        let mut quoted = false;
        let mut chars = text.chars().peekable();
        while let Some(c) = chars.next() {
            match c {
                '"' if quoted && chars.peek() == Some(&'"') => {
                    chars.next();
                    field.push('"');
                }
                '"' => quoted = !quoted,
                ',' if !quoted => record.push(std::mem::take(&mut field)),
                '\n' if !quoted => {
                    record.push(std::mem::take(&mut field));
                    records.push(std::mem::take(&mut record));
                }
                _ => field.push(c),
            }
        }
        if !field.is_empty() || !record.is_empty() {
            record.push(field);
            records.push(record);
        }
        records
    }

    #[test]
    fn csv_quotes_commas_and_newlines() {
        for name in ["a,b", "a\nb"] {
            let csv = csv_report(&csv_session(name), &masker());
            let records = parse_csv(&csv);
            assert_eq!(records.len(), 2, "{csv}");
            assert_eq!(records[1].len(), 9, "{csv}");
            assert_eq!(records[1][2], name, "{csv}");
        }
    }

    #[test]
    fn csv_neutralizes_formulas() {
        let csv = csv_report(&csv_session("=cmd|' /C calc'!A0"), &masker());
        let records = parse_csv(&csv);
        assert!(!records[1][2].starts_with('='), "{csv}");
        assert!(records[1][2].starts_with('\''), "{csv}");
    }
}
