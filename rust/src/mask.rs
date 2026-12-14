//! Mascheramento degli host: regex utente e IP pubblici.

use regex::Regex;
use std::net::Ipv4Addr;

/// Maschera host e indirizzi in testo già formattato.
///
/// Una regex che colpisce un token maschera l'intero token; i pattern non possono
/// attraversare spazi.
pub struct Masker {
    regexes: Vec<Regex>,
    hide_public_ip: bool,
    invalid: Vec<String>,
}

impl Masker {
    pub fn new(patterns: &[String], hide_public_ip: bool) -> Self {
        let mut regexes = Vec::new();
        let mut invalid = Vec::new();
        for p in patterns {
            match Regex::new(p) {
                Ok(re) => regexes.push(re),
                Err(_) => invalid.push(p.clone()),
            }
        }
        Self {
            regexes,
            hide_public_ip,
            invalid,
        }
    }

    pub fn invalid(&self) -> &[String] {
        &self.invalid
    }

    /// Applica le regex e, se attivo, nasconde gli IPv4 pubblici.
    ///
    /// Una regex che colpisce un token maschera l'intero token; i pattern non possono
    /// attraversare spazi.
    pub fn mask(&self, text: &str) -> String {
        let mut out = text.to_string();
        if !self.regexes.is_empty() {
            // shortcut: una regex che colpisce parte di un host maschera l'host intero,
            // non la sola sottostringa; passare a replace_all se serve il parziale.
            out = rewrite_tokens(
                &out,
                |c| !c.is_whitespace(),
                |tok| {
                    self.regexes
                        .iter()
                        .any(|re| re.is_match(tok))
                        .then(|| "***".to_string())
                },
            );
        }
        if self.hide_public_ip {
            out = rewrite_tokens(&out, |c| c.is_ascii_digit() || c == '.', hide_public_ip);
        }
        out
    }

    pub fn mask_addr(&self, addr: Option<Ipv4Addr>) -> String {
        match addr {
            None => "-".to_string(),
            Some(a) => self.mask(&a.to_string()),
        }
    }

    pub fn is_public(addr: Ipv4Addr) -> bool {
        let o = addr.octets();
        !(o[0] == 10
            || (o[0] == 172 && (16..=31).contains(&o[1]))
            || (o[0] == 192 && o[1] == 168)
            || o[0] == 127
            || (o[0] == 169 && o[1] == 254)
            || (o[0] == 100 && (64..=127).contains(&o[1]))
            || o[0] == 0)
    }
}

fn rewrite_tokens(
    text: &str,
    in_token: impl Fn(char) -> bool,
    replacement: impl Fn(&str) -> Option<String>,
) -> String {
    let mut out = String::with_capacity(text.len());
    let mut token = String::new();
    for ch in text.chars() {
        if in_token(ch) {
            token.push(ch);
        } else {
            push_token(&mut out, &mut token, &replacement);
            out.push(ch);
        }
    }
    push_token(&mut out, &mut token, &replacement);
    out
}

fn push_token(out: &mut String, token: &mut String, replacement: &impl Fn(&str) -> Option<String>) {
    if token.is_empty() {
        return;
    }
    match replacement(token) {
        Some(masked) => out.push_str(&masked),
        None => out.push_str(token),
    }
    token.clear();
}

/// Maschera il token se il suo nucleo (senza punti ai bordi) è un IPv4 pubblico.
/// I punti ai bordi restano: `"8.8.8.8."` → `"***."`.
fn hide_public_ip(token: &str) -> Option<String> {
    let lead = token.len() - token.trim_start_matches('.').len();
    let trail = token.len() - token.trim_end_matches('.').len();
    if lead + trail >= token.len() {
        return None;
    }
    let core = &token[lead..token.len() - trail];
    match core.parse::<Ipv4Addr>() {
        Ok(addr) if Masker::is_public(addr) => Some(format!(
            "{}***{}",
            &token[..lead],
            &token[token.len() - trail..]
        )),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn invalid_pattern_is_reported_not_fatal() {
        let m = Masker::new(&["(".to_string()], false);
        assert_eq!(m.invalid(), ["("]);
        assert_eq!(m.mask("192.168.1.1"), "192.168.1.1");
    }

    #[test]
    fn regex_replaces_matches() {
        let m = Masker::new(&[r"\.example\.com$".to_string()], false);
        assert_eq!(m.mask("router.example.com"), "***");
    }

    #[test]
    fn private_addresses_stay_visible() {
        let m = Masker::new(&[], true);
        let s = "10.0.0.1 172.16.0.1 192.168.1.1 127.0.0.1 169.254.1.1 100.64.0.1";
        assert_eq!(m.mask(s), s);
    }

    #[test]
    fn public_addresses_are_hidden() {
        let m = Masker::new(&[], true);
        assert_eq!(m.mask("8.8.8.8"), "***");
        assert_eq!(m.mask("hop 8.8.8.8 fine"), "hop *** fine");
    }

    #[test]
    fn masking_disabled_keeps_everything() {
        let m = Masker::new(&[], false);
        let s = "hop 8.8.8.8 fine";
        assert_eq!(m.mask(s), s);
    }

    #[test]
    fn regex_also_masks_addresses() {
        let m = Masker::new(&[r"192\.168\.1\.1".to_string()], false);
        assert_eq!(m.mask_addr(Some(Ipv4Addr::new(192, 168, 1, 1))), "***");
    }

    #[test]
    fn public_addr_hidden_private_visible_without_regex() {
        let m = Masker::new(&[], true);
        assert_eq!(m.mask_addr(Some(Ipv4Addr::new(8, 8, 8, 8))), "***");
        assert_eq!(
            m.mask_addr(Some(Ipv4Addr::new(192, 168, 1, 1))),
            "192.168.1.1"
        );
    }

    #[test]
    fn edge_dots_do_not_hide_public_addresses() {
        let m = Masker::new(&[], true);
        assert_eq!(m.mask("vedi 8.8.8.8."), "vedi ***.");
        assert_eq!(m.mask("8.8.8.8.in-addr.arpa"), "***.in-addr.arpa");
    }

    #[test]
    fn mask_addr_handles_missing() {
        let m = Masker::new(&[], true);
        assert_eq!(m.mask_addr(None), "-");
        assert_eq!(m.mask_addr(Some(Ipv4Addr::new(8, 8, 8, 8))), "***");
    }
}
