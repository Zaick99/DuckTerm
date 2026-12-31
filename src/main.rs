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

Senza argomenti ripristina le schede o mostra la pagina iniziale.",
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

#[cfg(target_os = "linux")]
fn missing_keyboard(x11: bool, wayland: bool, available: impl Fn(&std::ffi::CStr) -> bool) -> Option<&'static str> {
    if !available(c"libxkbcommon.so.0") {
        Some("libxkbcommon.so.0")
    } else if x11 && !wayland && !available(c"libxkbcommon-x11.so.0") {
        Some("libxkbcommon-x11.so.0")
    } else {
        None
    }
}

#[cfg(target_os = "linux")]
fn check_keyboard() {
    let set = |key| std::env::var_os(key).is_some_and(|s| !s.is_empty());
    let wayland = set("WAYLAND_DISPLAY") || set("WAYLAND_SOCKET");
    let available = |name: &std::ffi::CStr| {
        // SAFETY: nomi costanti terminati da NUL; nessun simbolo sopravvive al dlclose.
        unsafe {
            let handle = libc::dlopen(name.as_ptr(), libc::RTLD_NOW | libc::RTLD_LOCAL);
            if handle.is_null() {
                return false;
            }
            libc::dlclose(handle);
            true
        }
    };
    if let Some(name) = missing_keyboard(set("DISPLAY"), wayland, available) {
        eprintln!("DuckTerm: cannot load {name}. Debian/Ubuntu: sudo apt install libxkbcommon0 libxkbcommon-x11-0 libxcb-xkb1");
        std::process::exit(1);
    }
}

/// A cassaforte aperta le password sono in memoria: gli altri programmi dello stesso utente, agenti
/// compresi, non devono poterla leggere, né finire in un core dump. Le shell aperte da qui non lo ereditano.
#[cfg(target_os = "linux")]
fn seal_memory() {
    // SAFETY: cambia solo un attributo di questo processo; fallire non toglie niente.
    unsafe { libc::prctl(libc::PR_SET_DUMPABLE, 0, 0, 0, 0) };
}

#[cfg(not(target_os = "linux"))]
fn seal_memory() {}

fn main() -> eframe::Result {
    // Estende la protezione del linker anche alle DLL caricate a runtime dal renderer.
    #[cfg(windows)]
    {
        use windows::Win32::System::LibraryLoader::{LOAD_LIBRARY_SEARCH_SYSTEM32, SetDefaultDllDirectories};
        // SAFETY: costante valida, nessun puntatore; prima di inizializzare il renderer.
        unsafe { SetDefaultDllDirectories(LOAD_LIBRARY_SEARCH_SYSTEM32) }.expect("System32 DLL search");
    }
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
    #[cfg(target_os = "linux")]
    check_keyboard();
    seal_memory();
    duckterm::store::private();
    duckterm::run(duckterm::app::options(), open)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn p(s: &str) -> Profile {
        parse(&[s.into()]).unwrap().unwrap()
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn x11_needs_its_keyboard_library_but_wayland_does_not() {
        assert_eq!(missing_keyboard(true, false, |_| false), Some("libxkbcommon.so.0"));
        let base_only = |name: &std::ffi::CStr| name == c"libxkbcommon.so.0";
        assert_eq!(missing_keyboard(true, false, base_only), Some("libxkbcommon-x11.so.0"));
        assert_eq!(missing_keyboard(true, true, base_only), None);
        assert_eq!(missing_keyboard(true, false, |_| true), None);
    }

    #[test]
    fn command_line() {
        assert!(parse(&[]).unwrap().is_none());
        assert_eq!(p("--local").kind, Kind::Local);
        assert_eq!((p("root@srv").kind, p("root@srv").port), (Kind::Ssh, 22));
        assert_eq!((p("telnet://sw01").port, p("telnet://sw01:2323").port), (23, 2323));
        assert_eq!(p("ssh://a@[::1]:2200/").port, 2200);
        assert!(parse(&["tcp://host".into()]).is_err(), "la TCP grezza non ha una porta predefinita");
        assert!(parse(&["--boh".into()]).is_err());
    }
}
