# Ledger — piano: docs/superpowers/plans/2026-12-14-pingnoo-fase2.md

Spec: `docs/superpowers/specs/2026-12-14-pingnoo-fase2-design.md`
Repo: non git. Nessun commit, nessun worktree. Validazione: `cd rust && cargo test` + `cd rust && cargo clippy --all-targets -- -D warnings`.

## Rulings

- Ruling: due fixer in parallelo solo su file disgiunti, con `lib.rs` e `Cargo.toml` congelati dopo il Task 0 — richiesta dell'utente di velocizzare; il rischio di conflitti si elimina congelando i file condivisi.
- Ruling: niente worktree né commit — la cartella non è un repository git; la verifica è per file e per esecuzione dei comandi.

## Stato

- Task 0: completo (verificato: 13 stub, moduli dichiarati, dipendenze presenti; test e clippy verdi)
- Task 1: completo (corsia A, `model.rs` + `theme.rs`; test e clippy verdi; revisione: ok)
- Task 2: completo (corsia A, `settings.rs`; test e clippy verdi; revisione: ok)
- Task 3: completo (corsia B, `mask.rs`; revisione: ok, masking a token intero coerente con il test del brief)
- Task 4: completo (corsia B, `dns.rs`; fix dell'ordine dei byte verificato: `sockaddr_in` con `from_ne_bytes`, test dedicato)
- Task 5: completo (corsia A, `session.rs` con 12 test; aggiunta guardia `readonly` in `start()` dopo revisione)
- Task 6: completo (corsia A, `report.rs` con 4 test; revisione: ok)
- Task 7: completo (corsia B, `charts/mod.rs` + `lanes.rs`; 19 test in `charts`; revisione: ok)
- Task 8: completo (corsia B, `gauge.rs`, `bars.rs`, `minimap.rs`; revisione: ok)
- Task 9: completo (corsia B, `detail.rs`, `icons.rs`; revisione: ok)
- Task 10: completo (un fixer, `ui.rs` + `main.rs` + `examples/screenshot.rs`; 82 test, clippy pulito, GUI exit 0)
- Task 10b: completo (firma `written by reverseloop-dev`, animazione gauge, altezza linea di dettaglio, impostazioni iniettabili nei test; 85 test, clippy pulito)
- Task 10c: in corso — due fixer in parallelo: corsie di jitter in `charts/*` e layout dei grafici in `ui.rs` (tabella con tutte le righe, linea di dettaglio e legenda sempre visibili)
- Task 11: attesa (galleria screenshot annotati, 16 scatti; strumenti pronti: opzioni dell'esempio `screenshot` e `tools/annotate-screenshot.py`)
- Task 12: attesa (README italiano + inglese)
- Task 13: completo (AppImage 5 741 048 byte, CLI e GUI provate dentro l'AppImage, exit 0). Da ricostruire alla fine, dopo le ultime modifiche alla UI.
- Task 14: attesa — push diretto su `main` del repo esistente `https://github.com/reverseloop-dev/rust-pingnoo-renew`, dal container Kali (già qui: `CONTAINER_ID=KALI`, SSH autenticato come `reverseloop-dev`, `main` a `304af9a`). La cartella di lavoro non è un repo git: si clona il remoto in una cartella temporanea, si copia sopra l'albero locale, si committa e si spinge. L'AppImage resta fuori (`.gitignore` ha `*.AppImage`). Push solo dopo conferma esplicita dell'utente.
- Task 15: attesa — revisione finale con il revisore più capace, poi correzione, poi revisione di conferma, in ciclo fino a nessun rilievo grave o importante (tetto cinque giri). Il push viene dopo.
- Task 16: attesa — passaggio del designer sulla galleria e sulla finestra: propone modifiche visive senza applicarle, l'utente decide quali accettare, e solo le accettate diventano modifiche con scatto prima e dopo.

## Note per i task successivi

- `egui` non è una dipendenza diretta: i moduli usano `use eframe::egui;` (come `theme.rs`).
- In egui 0.38 lo stile si modifica con `ctx.global_style_mut`, non `style_mut`.
- `HopData` ha ora `hostname: Option<String>`, `version: u64` e `set_hostname`.
- `Settings` ha `#[serde(default)]`: un JSON vecchio o incompleto carica i default.

## Lotti

- Lotto 0: Task 0 (un fixer).
- Lotto 1: corsia A = Task 1 poi Task 2; corsia B = Task 3 poi Task 4.
- Lotto 2: corsia A = Task 5 poi Task 6; corsia B = Task 7 poi Task 8 poi Task 9.
- Lotto 3: Task 10 (un fixer).
- Lotto 4: corsia A = Task 11; corsia B = Task 13. Poi Task 12.
