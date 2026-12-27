#![cfg_attr(windows, windows_subsystem = "windows")]

use duckterm::lang::{self, tr};
use duckterm::model::{Kind, Profile};
use duckterm::tf;

fn help() -> &'static str {
    tr(
        "DuckTerm [destinazione]

  utente@host[:porta]      SSH
  ssh://utente@host:porta  SSH
  telnet://host[:porta]    Telnet
  tcp://host:porta         TCP grezzo
  -l, --local [comando]    shell locale
  -V, --version            versione

Senza argomenti apre una shell locale.",
    )
}

fn parse(args: &[String]) -> Result<Option<Profile>, String> {
    let Some(first) = args.first() else { return Ok(None) };
    if matches!(first.as_str(), "-l" | "--local") {
        return Ok(Some(Profile { command: args[1..].join(" "), ..Profile::of(Kind::Local) }));
    }
    let (kind, rest) = match first.split_once("://") {
        Some(("ssh", r)) => (Kind::Ssh, r),
        Some(("telnet", r)) => (Kind::Telnet, r),
        Some(("tcp", r)) => (Kind::Raw, r),
        Some((s, _)) => return Err(tf!("Protocollo sconosciuto: {}", s)),
        None if first.starts_with('-') => return Err(tf!("Opzione sconosciuta: {}", first)),
        None => (Kind::Ssh, first.as_str()),
    };
    let rest = rest.trim_end_matches('/');
    let mut p = Profile::parse_target(rest).ok_or_else(|| tf!("Destinazione non valida: {}", rest))?;
    let explicit = rest.rsplit(['@', ']']).next().is_some_and(|t| t.matches(':').count() == 1);
    if !explicit {
        p.port = kind.default_port();
    }
    p.kind = kind;
    match p.problem() {
        Some(e) => Err(e.into()),
        None => Ok(Some(p)),
    }
}

fn main() -> eframe::Result {
    #[cfg(target_os = "ios")]
    duckterm::ready();
    let args: Vec<String> = std::env::args().skip(1).collect();
    match args.first().map(String::as_str) {
        Some("-h" | "--help") => {
            lang::set(&duckterm::store::load_settings().language);
            println!("{}", help());
            return Ok(());
        }
        Some("-V" | "--version") => {
            println!("DuckTerm {}", env!("CARGO_PKG_VERSION"));
            return Ok(());
        }
        Some("--mcp") => std::process::exit(duckterm::agents::mcp()),
        Some("--agent") => std::process::exit(duckterm::agents::cli(&args[1..])),
        Some("--ls") => std::process::exit(duckterm::ls::run(&args[1..])),
        _ => {}
    }
    lang::set(&duckterm::store::load_settings().language);
    #[cfg(windows)]
    {
        let exe = std::env::current_exe().unwrap_or_default();
        if let Some((task, quiet)) = duckterm::setup::task(&args, &exe.file_stem().unwrap_or_default().to_string_lossy()) {
            std::process::exit(duckterm::setup::run(task, quiet));
        }
        duckterm::setup::refresh();
    }
    let open = parse(&args).unwrap_or_else(|e| {
        eprintln!("{e}\n\n{}", help());
        std::process::exit(2);
    });
    duckterm::store::private();
    duckterm::run(duckterm::app::options(), open)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn p(s: &str) -> Profile {
        parse(&[s.into()]).unwrap().unwrap()
    }

    #[test]
    fn command_line() {
        assert_eq!((p("root@srv").kind, p("root@srv").port), (Kind::Ssh, 22));
        assert_eq!((p("telnet://sw01").port, p("telnet://sw01:2323").port), (23, 2323));
        assert_eq!(p("ssh://a@[::1]:2200/").port, 2200);
        assert!(parse(&["tcp://host".into()]).is_err(), "la TCP grezza non ha una porta predefinita");
        assert!(parse(&["--boh".into()]).is_err());
    }
}
