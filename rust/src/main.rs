use std::time::Duration;

// glibc 2.43 ha ri-versato `atan2f` su GLIBC_2.43; lo reindirizzo alla vecchia
// versione GLIBC_2.2.5, così l'AppImage continua a girare su glibc <= 2.35.
#[cfg(all(target_os = "linux", target_arch = "x86_64", target_env = "gnu"))]
core::arch::global_asm!(
    r#"
    .symver _atan2f_compat, atan2f@GLIBC_2.2.5
    .globl atan2f
    .type atan2f, @function
atan2f:
    jmp _atan2f_compat@PLT
    .size atan2f, .-atan2f
    "#
);

fn args_from<I: IntoIterator<Item = std::ffi::OsString>>(args: I) -> Result<Vec<String>, String> {
    args.into_iter()
        .map(|arg| {
            arg.into_string()
                .map_err(|arg| format!("argomento non UTF-8: {}", arg.to_string_lossy()))
        })
        .collect()
}

/// `--exit-after <secondi>` vale solo per la GUI; `None` non è una invocazione con timeout.
fn exit_after_arg(args: &[String]) -> Result<Option<Duration>, String> {
    match args {
        [flag] if flag == "--exit-after" => Err("--exit-after: manca il valore in secondi".into()),
        [flag, secs] if flag == "--exit-after" => secs
            .parse::<u64>()
            .map(|secs| Some(Duration::from_secs(secs)))
            .map_err(|e| format!("--exit-after: {e}")),
        [flag, _, ..] if flag == "--exit-after" => {
            Err("--exit-after: atteso un solo valore in secondi".into())
        }
        _ => Ok(None),
    }
}

fn main() {
    let args = match args_from(std::env::args_os().skip(1)) {
        Ok(args) => args,
        Err(e) => {
            eprintln!("{e}");
            std::process::exit(2);
        }
    };
    let gui = args.is_empty() || args.first().is_some_and(|arg| arg == "--exit-after");
    if gui {
        let exit_after = match exit_after_arg(&args) {
            Ok(value) => value,
            Err(e) => {
                eprintln!("{e}");
                std::process::exit(2);
            }
        };
        let options = pingnoo_renew::ui::Options {
            exit_after,
            ..Default::default()
        };
        if let Err(e) = pingnoo_renew::ui::run_with(options) {
            eprintln!("gui: {e}");
            std::process::exit(1);
        }
        return;
    }
    std::process::exit(pingnoo_renew::cli::run(&args));
}

#[cfg(test)]
mod tests {
    use super::*;

    fn args(values: &[&str]) -> Vec<String> {
        values.iter().map(|v| (*v).to_string()).collect()
    }

    #[test]
    fn rejects_non_utf8_arguments() {
        use std::ffi::OsString;
        assert_eq!(
            args_from(vec![OsString::from("--ping")]),
            Ok(vec!["--ping".to_string()])
        );
        #[cfg(unix)]
        {
            use std::os::unix::ffi::OsStringExt;
            assert!(args_from(vec![
                OsString::from("--ping"),
                OsString::from_vec(vec![0xff])
            ])
            .is_err());
        }
    }

    #[test]
    fn exit_after_only_applies_to_the_gui() {
        assert_eq!(exit_after_arg(&[]), Ok(None));
        assert_eq!(
            exit_after_arg(&args(&["--exit-after", "5"])),
            Ok(Some(Duration::from_secs(5)))
        );
        assert_eq!(exit_after_arg(&args(&["--ping", "1.1.1.1"])), Ok(None));
        assert!(exit_after_arg(&args(&["--exit-after"])).is_err());
        assert!(exit_after_arg(&args(&["--exit-after", "abc"])).is_err());
        assert!(exit_after_arg(&args(&["--exit-after", "5", "6"])).is_err());
    }
}
