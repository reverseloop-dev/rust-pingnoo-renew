//! Impostazioni persistenti (JSON): soglie, intervallo, tema, masking.

use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::i18n::Lang;
use crate::theme::Theme;

/// Preferenze utente; i campi mancanti in un JSON vecchio tornano al default.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    pub theme: Theme,
    /// Lingua dell'interfaccia; predefinita l'italiano.
    pub lang: Lang,
    pub interval: String,
    pub rtt_warn_ms: f64,
    pub rtt_bad_ms: f64,
    pub jitter_warn_ms: f64,
    pub jitter_bad_ms: f64,
    pub loss_warn_pct: f64,
    pub loss_bad_pct: f64,
    pub alert_loss_pct: f64,
    pub mask_enabled: bool,
    pub hide_public_ip: bool,
    pub mask_regexes: Vec<String>,
    /// Scala globale dell'interfaccia.
    pub ui_scale: f32,
    /// URL della sonda HTTP/HTTPS; vuoto = spenta.
    pub http_probe_url: String,
    /// Sonda DNS (query A del host di sessione).
    pub dns_probe: bool,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            theme: Theme::Dark,
            lang: Lang::It,
            interval: "2.5s".into(),
            rtt_warn_ms: 30.0,
            rtt_bad_ms: 100.0,
            jitter_warn_ms: 10.0,
            jitter_bad_ms: 30.0,
            loss_warn_pct: 1.0,
            loss_bad_pct: 5.0,
            alert_loss_pct: 5.0,
            mask_enabled: false,
            hide_public_ip: true,
            mask_regexes: Vec::new(),
            ui_scale: 1.25,
            http_probe_url: String::new(),
            dns_probe: true,
        }
    }
}

/// `$XDG_CONFIG_HOME/pingnoo-renew/settings.json`, altrimenti `~/.config/...`.
pub fn config_path() -> Option<PathBuf> {
    let dir = std::env::var_os("XDG_CONFIG_HOME")
        .filter(|v| !v.is_empty())
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".config")))?;
    Some(dir.join("pingnoo-renew").join("settings.json"))
}

pub fn load_from(path: &Path) -> Settings {
    let Ok(text) = fs::read_to_string(path) else {
        return Settings::default();
    };
    let mut settings: Settings = serde_json::from_str(&text).unwrap_or_default();
    // Un file scritto male non deve portare la finestra fuori scala.
    settings.ui_scale = settings.ui_scale.clamp(1.0, 2.0);
    settings
}

pub fn save_to(path: &Path, s: &Settings) -> io::Result<()> {
    if let Some(dir) = path.parent() {
        fs::create_dir_all(dir)?;
    }
    let text = serde_json::to_string_pretty(s).map_err(io::Error::other)?;
    // Write beside the target and rename: an interrupted save never leaves a truncated file.
    let temp = path.with_extension("json.tmp");
    fs::write(&temp, text)?;
    if let Err(e) = fs::rename(&temp, path) {
        let _ = fs::remove_file(&temp);
        return Err(e);
    }
    Ok(())
}

pub fn load() -> Settings {
    config_path().map_or_else(Settings::default, |p| load_from(&p))
}

pub fn save(s: &Settings) -> io::Result<()> {
    let path = config_path().ok_or_else(|| {
        io::Error::new(
            io::ErrorKind::NotFound,
            "nessuna cartella di configurazione",
        )
    })?;
    save_to(&path, s)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::ffi::OsString;
    use std::os::unix::fs::{MetadataExt, PermissionsExt};

    fn tmp(name: &str) -> PathBuf {
        PathBuf::from(format!(
            "/tmp/opencode/pingnoo-settings-{name}-{}",
            std::process::id()
        ))
    }

    #[test]
    fn save_to_replaces_the_file_atomically() {
        let dir = tmp("atomic");
        let _ = fs::remove_dir_all(&dir);
        let path = dir.join("settings.json");
        save_to(&path, &Settings::default()).expect("save");
        let before = fs::metadata(&path).expect("metadata").ino();

        let custom = Settings {
            interval: "750ms".to_string(),
            ..Settings::default()
        };
        save_to(&path, &custom).expect("save");
        assert_eq!(load_from(&path), custom);
        // A temp file renamed over the target: the old inode is never truncated in place.
        assert_ne!(
            fs::metadata(&path).expect("metadata").ino(),
            before,
            "save must go through a temporary file and a rename"
        );
        let names: Vec<OsString> = fs::read_dir(&dir)
            .expect("dir")
            .map(|e| e.expect("entry").file_name())
            .collect();
        assert_eq!(names, [OsString::from("settings.json")]);
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn save_to_reports_a_read_only_directory() {
        let dir = tmp("readonly");
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).expect("mkdir");
        let path = dir.join("settings.json");

        let mut perms = fs::metadata(&dir).expect("metadata").permissions();
        perms.set_mode(0o555);
        fs::set_permissions(&dir, perms.clone()).expect("chmod");
        let result = save_to(&path, &Settings::default());
        perms.set_mode(0o755);
        fs::set_permissions(&dir, perms).expect("chmod");

        assert!(result.is_err(), "a read-only directory must fail");
        let names: Vec<OsString> = fs::read_dir(&dir)
            .expect("dir")
            .map(|e| e.expect("entry").file_name())
            .collect();
        assert!(names.is_empty(), "no partial file may be left: {names:?}");
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn language_defaults_to_italian_and_roundtrips() {
        assert_eq!(Settings::default().lang, Lang::It);

        let dir = tmp("lang");
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).expect("mkdir");
        let path = dir.join("settings.json");

        fs::write(&path, r#"{"interval":"750ms"}"#).expect("write");
        assert_eq!(load_from(&path).lang, Lang::It);

        fs::write(&path, r#"{"lang":"en"}"#).expect("write");
        let loaded = load_from(&path);
        assert_eq!(loaded.lang, Lang::En);
        assert_eq!(loaded.interval, Settings::default().interval);

        save_to(&path, &loaded).expect("save");
        assert_eq!(load_from(&path).lang, Lang::En);
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn partial_json_keeps_defaults_for_missing_fields() {
        let dir = tmp("partial");
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).expect("mkdir");
        let path = dir.join("settings.json");
        fs::write(&path, r#"{"interval":"750ms","alert_loss_pct":9.5}"#).expect("write");

        let loaded = load_from(&path);
        let default = Settings::default();
        assert_eq!(loaded.interval, "750ms");
        assert_eq!(loaded.alert_loss_pct, 9.5);
        assert_eq!(loaded.theme, default.theme);
        assert_eq!(loaded.hide_public_ip, default.hide_public_ip);
        assert_eq!(loaded.mask_regexes, default.mask_regexes);
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn roundtrip_preserves_every_field() {
        let path = tmp("roundtrip").join("settings.json");
        let _ = std::fs::remove_dir_all(tmp("roundtrip"));
        let custom = Settings {
            theme: Theme::Yellow,
            lang: Lang::En,
            interval: "750ms".into(),
            rtt_warn_ms: 12.5,
            rtt_bad_ms: 42.0,
            jitter_warn_ms: 3.5,
            jitter_bad_ms: 11.0,
            loss_warn_pct: 0.5,
            loss_bad_pct: 2.5,
            alert_loss_pct: 7.5,
            mask_enabled: true,
            hide_public_ip: false,
            mask_regexes: vec!["10\\..*".into(), "x".into()],
            ui_scale: 1.4,
            http_probe_url: "https://esempio.it/".into(),
            dns_probe: true,
        };
        save_to(&path, &custom).expect("save");
        assert_eq!(load_from(&path), custom);
        let _ = std::fs::remove_dir_all(tmp("roundtrip"));
    }

    #[test]
    fn ui_scale_defaults_to_1_25_and_is_clamped_on_load() {
        assert_eq!(Settings::default().ui_scale, 1.25);

        let path = tmp("scale").join("settings.json");
        let _ = std::fs::remove_dir_all(tmp("scale"));
        save_to(
            &path,
            &Settings {
                ui_scale: 9.0,
                ..Settings::default()
            },
        )
        .expect("save");
        assert_eq!(load_from(&path).ui_scale, 2.0);
        save_to(
            &path,
            &Settings {
                ui_scale: 0.1,
                ..Settings::default()
            },
        )
        .expect("save");
        assert_eq!(load_from(&path).ui_scale, 1.0);
        let _ = std::fs::remove_dir_all(tmp("scale"));
    }

    #[test]
    fn missing_file_yields_defaults() {
        let path = tmp("missing").join("nope.json");
        let _ = std::fs::remove_dir_all(tmp("missing"));
        assert_eq!(load_from(&path), Settings::default());
    }

    #[test]
    fn invalid_file_yields_defaults() {
        let dir = tmp("invalid");
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).expect("mkdir");
        let path = dir.join("settings.json");
        std::fs::write(&path, "non json").expect("write");
        assert_eq!(load_from(&path), Settings::default());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn save_creates_parent_directory() {
        let dir = tmp("parents").join("a").join("b");
        let _ = std::fs::remove_dir_all(tmp("parents"));
        let path = dir.join("settings.json");
        save_to(&path, &Settings::default()).expect("save");
        assert!(path.is_file());
        let _ = std::fs::remove_dir_all(tmp("parents"));
    }

    #[test]
    fn config_path_ends_with_settings_json() {
        let dir = tmp("xdg");
        let previous = std::env::var_os("XDG_CONFIG_HOME");
        std::env::set_var("XDG_CONFIG_HOME", &dir);
        let path = config_path();
        match previous {
            Some(value) => std::env::set_var("XDG_CONFIG_HOME", value),
            None => std::env::remove_var("XDG_CONFIG_HOME"),
        }
        let path = path.expect("path");
        assert!(path.ends_with("pingnoo-renew/settings.json"), "{path:?}");
    }
}
