//! Headless command line: `--ping` and `--traceroute` without a window.

use std::net::Ipv4Addr;
use std::sync::mpsc::RecvTimeoutError;
use std::time::{Duration, Instant};

use crate::engine::{self, Command, Engine, Event};
use crate::i18n::Lang;
use crate::model::{PingResult, ResultCode};
use crate::probe::SocketProbe;

/// What the command line asks the engine for.
#[derive(Clone, PartialEq, Debug)]
pub enum Mode {
    Traceroute {
        host: String,
        max_hops: u16,
        timeout: Duration,
    },
    Ping {
        host: String,
        ttl: u16,
        count: u32,
        interval: Duration,
    },
}

const USAGE: &str = "uso: pingnoo-renew --ping <host> [--ttl <1-255>] [--count <1-1000000>] [--interval-ms <1-600000>]
       pingnoo-renew --traceroute <host> [--max-hops <1-255>] [--timeout-ms <1-600000>]";

const USAGE_EN: &str = "usage: pingnoo-renew --ping <host> [--ttl <1-255>] [--count <1-1000000>] [--interval-ms <1-600000>]
       pingnoo-renew --traceroute <host> [--max-hops <1-255>] [--timeout-ms <1-600000>]";

const MISSING_MODE: &str = "serve --ping <host> oppure --traceroute <host>";

fn usage(lang: Lang) -> &'static str {
    if lang.is_it() {
        USAGE
    } else {
        USAGE_EN
    }
}

enum Kind {
    Ping,
    Traceroute,
}

/// Parses the arguments after the program name, in Italian.
pub fn parse_args(args: &[String]) -> Result<Mode, String> {
    parse_args_lang(args, Lang::It)
}

/// Come [`parse_args`], con i messaggi nella lingua indicata.
pub fn parse_args_lang(args: &[String], lang: Lang) -> Result<Mode, String> {
    let mut mode: Option<(Kind, String)> = None;
    let mut max_hops = 64u16;
    let mut timeout_ms = 1000u32;
    let mut ttl = 64u16;
    let mut count = 4u32;
    let mut interval_ms = 1000u32;

    let mut i = 0;
    while i < args.len() {
        let arg = args[i].as_str();
        match arg {
            "--ping" | "--traceroute" => {
                if mode.is_some() {
                    return Err(if lang.is_it() {
                        "un solo modo per invocazione: --ping o --traceroute".into()
                    } else {
                        "only one mode per invocation: --ping or --traceroute".into()
                    });
                }
                let host = value(args, i, arg, lang)?.to_string();
                let kind = if arg == "--ping" {
                    Kind::Ping
                } else {
                    Kind::Traceroute
                };
                mode = Some((kind, host));
                i += 2;
            }
            "--max-hops" => {
                max_hops = number(arg, value(args, i, arg, lang)?, 1, 255, lang)? as u16;
                i += 2;
            }
            "--timeout-ms" => {
                timeout_ms = number(arg, value(args, i, arg, lang)?, 1, 600_000, lang)?;
                i += 2;
            }
            "--ttl" => {
                ttl = number(arg, value(args, i, arg, lang)?, 1, 255, lang)? as u16;
                i += 2;
            }
            "--count" => {
                count = number(arg, value(args, i, arg, lang)?, 1, 1_000_000, lang)?;
                i += 2;
            }
            "--interval-ms" => {
                interval_ms = number(arg, value(args, i, arg, lang)?, 1, 600_000, lang)?;
                i += 2;
            }
            _ => {
                return Err(if lang.is_it() {
                    format!("opzione sconosciuta: {arg}")
                } else {
                    format!("unknown option: {arg}")
                });
            }
        }
    }

    let Some((kind, host)) = mode else {
        return Err(if lang.is_it() {
            MISSING_MODE.into()
        } else {
            "use --ping <host> or --traceroute <host>".into()
        });
    };
    Ok(match kind {
        Kind::Ping => Mode::Ping {
            host,
            ttl,
            count,
            interval: Duration::from_millis(interval_ms.into()),
        },
        Kind::Traceroute => Mode::Traceroute {
            host,
            max_hops,
            timeout: Duration::from_millis(timeout_ms.into()),
        },
    })
}

fn value<'a>(args: &'a [String], i: usize, opt: &str, lang: Lang) -> Result<&'a str, String> {
    args.get(i + 1).map(String::as_str).ok_or_else(|| {
        if lang.is_it() {
            format!("{opt}: manca il valore")
        } else {
            format!("{opt}: missing value")
        }
    })
}

fn number(opt: &str, text: &str, min: u32, max: u32, lang: Lang) -> Result<u32, String> {
    let value: u32 = text.parse().map_err(|_| {
        if lang.is_it() {
            format!("{opt}: valore non numerico: {text}")
        } else {
            format!("{opt}: non-numeric value: {text}")
        }
    })?;
    if !(min..=max).contains(&value) {
        return Err(if lang.is_it() {
            format!("{opt}: valore fuori da {min}..={max}: {value}")
        } else {
            format!("{opt}: value out of range {min}..={max}: {value}")
        });
    }
    Ok(value)
}

/// Parses `args` (without the program name), runs the mode and returns the exit code:
/// 0 if at least one result was `Ok`, 1 if none was, 2 for a usage or setup error.
pub fn run(args: &[String]) -> i32 {
    let lang = crate::settings::load().lang;
    let mode = match parse_args_lang(args, lang) {
        Ok(mode) => mode,
        Err(e) => {
            eprintln!("{e}");
            eprintln!("{}", usage(lang));
            return 2;
        }
    };
    let probe = match SocketProbe::new() {
        Ok(probe) => probe,
        Err(e) => {
            if lang.is_it() {
                eprintln!("socket ICMP non disponibile: {e}");
                eprintln!(
                    "serve un socket ICMP non privilegiato: net.ipv4.ping_group_range \
                     deve coprire l'utente (es. sysctl -w net.ipv4.ping_group_range=\"0 2147483647\"); \
                     il fallback con socket raw non è implementato"
                );
            } else {
                eprintln!("ICMP socket unavailable: {e}");
                eprintln!(
                    "an unprivileged ICMP socket is required: net.ipv4.ping_group_range \
                     must cover the user (e.g. sysctl -w net.ipv4.ping_group_range=\"0 2147483647\"); \
                     the raw socket fallback is not implemented"
                );
            }
            return 2;
        }
    };
    match match mode {
        Mode::Traceroute {
            host,
            max_hops,
            timeout,
        } => traceroute(probe, &host, max_hops, timeout, lang),
        Mode::Ping {
            host,
            ttl,
            count,
            interval,
        } => ping(probe, &host, ttl, count, interval, lang),
    } {
        Ok(true) => 0,
        Ok(false) => 1,
        // Setup failed: the message is already on stderr.
        Err(()) => 2,
    }
}

fn traceroute(
    probe: SocketProbe,
    host: &str,
    max_hops: u16,
    timeout: Duration,
    lang: Lang,
) -> Result<bool, ()> {
    let target = resolve(host)?;
    let engine = Engine::spawn(probe, Duration::from_secs(1), timeout);
    if engine
        .send(Command::Discover {
            addr: target,
            max_hops,
            timeout,
        })
        .is_err()
    {
        eprintln!(
            "{}",
            if lang.is_it() {
                "motore terminato"
            } else {
                "engine terminated"
            }
        );
        return Err(());
    }

    let mut found = false;
    // One hop per `timeout` at worst, plus slack for thread wakeups.
    let deadline = Instant::now() + timeout * u32::from(max_hops) + Duration::from_secs(1);
    loop {
        let wait = deadline.saturating_duration_since(Instant::now());
        match engine.rx.recv_timeout(wait) {
            Ok(Event::RouteHop { ttl, addr: None }) => {
                println!("ttl={ttl} from=- code=NoReply");
            }
            Ok(Event::RouteHop {
                ttl,
                addr: Some(addr),
            }) => {
                // Only the target itself answers an echo request with an echo reply.
                let code = if addr == target {
                    found = true;
                    "Ok"
                } else {
                    "TimeExceeded"
                };
                println!("ttl={ttl} from={addr} code={code}");
            }
            Ok(Event::DiscoveryDone) => break,
            Ok(Event::Error(e)) => eprintln!("{e}"),
            // No ping target is running during a discovery.
            Ok(Event::Result(_)) => {}
            Err(RecvTimeoutError::Timeout) => {
                if lang.is_it() {
                    eprintln!("scoperta non conclusa entro {max_hops} hop");
                } else {
                    eprintln!("discovery did not finish within {max_hops} hops");
                }
                break;
            }
            Err(RecvTimeoutError::Disconnected) => break,
        }
    }
    let _ = engine.send(Command::Shutdown);
    Ok(found)
}

/// How long a probe waits for its reply. At least one second, so a small
/// `--interval-ms` never expires a probe before its answer can arrive.
fn reply_timeout(interval: Duration) -> Duration {
    interval.max(Duration::from_secs(1))
}

fn ping(
    probe: SocketProbe,
    host: &str,
    ttl: u16,
    count: u32,
    interval: Duration,
    lang: Lang,
) -> Result<bool, ()> {
    let target = resolve(host)?;
    let engine = Engine::spawn(probe, interval, reply_timeout(interval));
    let started = engine
        .send(Command::AddTarget { addr: target, ttl })
        .and_then(|()| engine.send(Command::Start));
    if started.is_err() {
        eprintln!(
            "{}",
            if lang.is_it() {
                "motore terminato"
            } else {
                "engine terminated"
            }
        );
        return Err(());
    }

    let mut got = 0;
    let mut found = false;
    // Covers `count * interval + reply_timeout` for every accepted range.
    let deadline = Instant::now() + interval * count * 2 + Duration::from_secs(1);
    while got < count {
        let wait = deadline.saturating_duration_since(Instant::now());
        match engine.rx.recv_timeout(wait) {
            Ok(Event::Result(r)) => {
                found |= r.code == ResultCode::Ok;
                println!("{}", line(&r));
                got += 1;
            }
            Ok(Event::Error(e)) => eprintln!("{e}"),
            // No discovery runs in ping mode.
            Ok(Event::RouteHop { .. } | Event::DiscoveryDone) => {}
            Err(RecvTimeoutError::Timeout) => {
                if lang.is_it() {
                    eprintln!("nessun risultato entro il tempo previsto");
                } else {
                    eprintln!("no result within the expected time");
                }
                break;
            }
            Err(RecvTimeoutError::Disconnected) => break,
        }
    }
    let _ = engine.send(Command::Shutdown);
    Ok(found)
}

/// `engine::resolve`, with the failure printed.
fn resolve(host: &str) -> Result<Ipv4Addr, ()> {
    engine::resolve(host).map_err(|e| eprintln!("{host}: {e}"))
}

/// One line per result. A `NoReply` carries the `-1.0` sentinel, printed as `-`.
fn line(r: &PingResult) -> String {
    let rtt = match r.code {
        ResultCode::NoReply => "-".to_string(),
        _ => format!("{:.3}", r.rtt * 1000.0),
    };
    format!(
        "seq={} ttl={} from={} code={:?} rtt_ms={rtt}",
        r.sample, r.ttl, r.addr, r.code
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{Duration, SystemTime};

    #[test]
    fn parses_ping_and_traceroute() {
        let a = |s: &[&str]| s.iter().map(|x| x.to_string()).collect::<Vec<_>>();
        assert_eq!(
            parse_args(&a(&[
                "--ping",
                "1.1.1.1",
                "--ttl",
                "3",
                "--count",
                "2",
                "--interval-ms",
                "100"
            ])),
            Ok(Mode::Ping {
                host: "1.1.1.1".into(),
                ttl: 3,
                count: 2,
                interval: Duration::from_millis(100)
            })
        );
        assert_eq!(
            parse_args(&a(&["--traceroute", "1.1.1.1"])),
            Ok(Mode::Traceroute {
                host: "1.1.1.1".into(),
                max_hops: 64,
                timeout: Duration::from_millis(1000)
            })
        );
        assert!(parse_args(&a(&["--ping"])).is_err());
        assert!(parse_args(&a(&["--boh", "1.1.1.1"])).is_err());
    }

    #[test]
    fn english_cli_messages_follow_language() {
        let a = |s: &[&str]| s.iter().map(|x| x.to_string()).collect::<Vec<_>>();
        assert_eq!(
            parse_args_lang(&a(&["--boh", "x"]), Lang::En),
            Err("unknown option: --boh".into())
        );
        assert_eq!(
            parse_args_lang(&a(&["--ping", "1.1.1.1", "--ttl"]), Lang::En),
            Err("--ttl: missing value".into())
        );
        assert_eq!(
            parse_args_lang(&a(&["--ping", "1.1.1.1", "--ttl", "x"]), Lang::En),
            Err("--ttl: non-numeric value: x".into())
        );
        assert_eq!(
            parse_args_lang(&a(&["--ping", "1.1.1.1", "--ttl", "0"]), Lang::En),
            Err("--ttl: value out of range 1..=255: 0".into())
        );
        assert!(parse_args_lang(&a(&[]), Lang::En)
            .unwrap_err()
            .contains("use --ping"));
        assert!(usage(Lang::En).starts_with("usage:"));
        assert!(usage(Lang::It).starts_with("uso:"));
    }

    #[test]
    fn rejects_out_of_range_values() {
        let a = |s: &[&str]| s.iter().map(|x| x.to_string()).collect::<Vec<_>>();
        for bad in [
            vec!["--ping", "1.1.1.1", "--ttl", "0"],
            vec!["--ping", "1.1.1.1", "--ttl", "256"],
            vec!["--ping", "1.1.1.1", "--count", "0"],
            vec!["--ping", "1.1.1.1", "--count", "1000001"],
            vec!["--ping", "1.1.1.1", "--interval-ms", "600001"],
            vec!["--traceroute", "1.1.1.1", "--max-hops", "0"],
            vec!["--traceroute", "1.1.1.1", "--max-hops", "256"],
            vec!["--traceroute", "1.1.1.1", "--timeout-ms", "600001"],
            vec!["--ping", "1.1.1.1", "--traceroute", "1.1.1.1"],
            vec![],
        ] {
            assert!(parse_args(&a(&bad)).is_err(), "{bad:?}");
        }
    }

    #[test]
    fn reply_timeout_never_below_one_second() {
        assert!(reply_timeout(Duration::from_millis(5)) >= Duration::from_secs(1));
        assert_eq!(
            reply_timeout(Duration::from_secs(30)),
            Duration::from_secs(30)
        );
    }

    #[test]
    fn no_reply_has_no_rtt() {
        let r = PingResult {
            sample: 7,
            code: ResultCode::NoReply,
            addr: Ipv4Addr::LOCALHOST,
            request_time: SystemTime::now(),
            rtt: -1.0,
            ttl: 2,
            t: 0.0,
        };
        assert_eq!(line(&r), "seq=7 ttl=2 from=127.0.0.1 code=NoReply rtt_ms=-");
        let r = PingResult {
            code: ResultCode::Ok,
            rtt: 0.012_345,
            ..r
        };
        assert_eq!(line(&r), "seq=7 ttl=2 from=127.0.0.1 code=Ok rtt_ms=12.345");
    }
}
