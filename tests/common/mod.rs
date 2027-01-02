//! Un `sshd` vero su una porta libera, e come si guarda una sessione.
#![allow(dead_code)]

use std::collections::HashSet;
use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::{Mutex, Once};
use std::time::{Duration, Instant};

use duckterm::model::{Auth, Kind, Profile};
use duckterm::schemes;
use duckterm::session::Session;
use duckterm::term::Status;
use eframe::egui;

pub const SSHD: &str = "/usr/sbin/sshd";

pub struct Server {
    pub child: Child,
    pub port: u16,
    pub dir: PathBuf,
}

impl Drop for Server {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

/// Mai due volte la stessa: gli host accettati sono comuni a tutti i test e si riconoscono dalla porta.
pub fn free_port() -> u16 {
    static USED: Mutex<Option<HashSet<u16>>> = Mutex::new(None);
    loop {
        let port = TcpListener::bind("127.0.0.1:0").unwrap().local_addr().unwrap().port();
        if USED.lock().unwrap().get_or_insert_default().insert(port) {
            return port;
        }
    }
}

#[test]
fn free_ports_are_never_handed_out_twice() {
    let mut seen = HashSet::new();
    assert!((0..2000).all(|_| seen.insert(free_port())));
}

pub fn keygen(path: &Path, pass: &str) {
    let ok = Command::new("ssh-keygen").args(["-q", "-t", "ed25519", "-N", pass, "-f"]).arg(path).status().unwrap();
    assert!(ok.success());
}

#[test]
#[should_panic(expected = "sshd obbligatorio")]
fn required_server_cannot_be_skipped() {
    require_server(false, true);
}

fn require_server(exists: bool, required: bool) {
    assert!(exists || !required, "sshd obbligatorio per i test di integrazione: {SSHD}");
}

#[test]
fn refusing_unknown_host_ends_handshake() {
    #[cfg(unix)]
    let Some(srv) = server("refuse", "") else {
        return;
    };
    #[cfg(unix)]
    let port = srv.port;
    #[cfg(windows)]
    let port = {
        let port = std::env::var("DUCKTERM_TEST_PORT").unwrap().parse().unwrap();
        let dir = std::env::temp_dir().join(format!("duckterm-refuse-{}", std::process::id()));
        std::fs::create_dir(&dir).unwrap();
        duckterm::store::set_dir(dir);
        assert!(greets(port), "missing Windows SSH test host");
        eprintln!("SSH_STARTED refusing_unknown_host_ends_handshake");
        port
    };
    let p = Profile { host: "127.0.0.1".into(), port, user: "fixture".into(), ..Profile::of(Kind::Ssh) };
    let s = open(p, vec![]);
    let prompts = until(&s, |_| None, |s| failed(s).is_some());
    assert_eq!(prompts, ["Host mai visto"]);
}

pub fn server(name: &str, extra: &str) -> Option<Server> {
    let exists = Path::new(SSHD).is_file();
    require_server(exists, std::env::var_os("DUCKTERM_REQUIRE_SSHD").is_some() || std::env::var_os("GITHUB_ACTIONS").is_some());
    if !exists {
        eprintln!("SSH_SKIPPED {} sshd non installato: test saltato", std::thread::current().name().unwrap_or(name));
        return None;
    }
    static HOME: Once = Once::new();
    HOME.call_once(|| {
        let d = std::env::temp_dir().join(format!("duckterm-ssh-home-{}", std::process::id()));
        std::fs::create_dir_all(&d).unwrap();
        duckterm::store::set_dir(d);
        let _ = std::fs::create_dir_all("/run/sshd");
    });
    let dir = std::env::temp_dir().join(format!("duckterm-ssh-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    // Su macOS /var è un collegamento, e la shell dice il percorso vero.
    let dir = dir.canonicalize().unwrap();
    keygen(&dir.join("host"), "");
    keygen(&dir.join("user"), "");
    keygen(&dir.join("locked"), "papera");
    let mut auth = std::fs::read_to_string(dir.join("user.pub")).unwrap();
    auth += &std::fs::read_to_string(dir.join("locked.pub")).unwrap();
    std::fs::write(dir.join("authorized"), auth).unwrap();
    // Fra la scelta della porta e l'avvio può prendersela un altro test: allora sshd esce, e si riprova.
    for _ in 0..10 {
        let port = free_port();
        let conf = format!(
            "Port {port}\nListenAddress 127.0.0.1\nHostKey {0}/host\nAuthorizedKeysFile {0}/authorized\nStrictModes no\nPidFile none\nPermitRootLogin yes\nUsePAM no\n{extra}\n",
            dir.display()
        );
        std::fs::write(dir.join("conf"), conf).unwrap();
        let child = Command::new(SSHD).args(["-D", "-f"]).arg(dir.join("conf")).stderr(Stdio::null()).spawn().unwrap();
        let mut srv = Server { child, port, dir: dir.clone() };
        let end = Instant::now() + Duration::from_secs(10);
        while srv.child.try_wait().unwrap().is_none() {
            assert!(Instant::now() < end, "sshd non parte");
            std::thread::sleep(Duration::from_millis(50));
            if greets(port) && srv.child.try_wait().unwrap().is_none() {
                // One test may start several hosts. The CI report counts test names, not connections.
                eprintln!("SSH_STARTED {}", std::thread::current().name().unwrap_or(name));
                return Some(srv);
            }
        }
    }
    panic!("sshd non parte: conf in {}", dir.display());
}

fn greets(port: u16) -> bool {
    let Ok(mut c) = TcpStream::connect(("127.0.0.1", port)) else {
        return false;
    };
    let _ = c.set_read_timeout(Some(Duration::from_secs(2)));
    let mut b = [0; 4];
    c.read_exact(&mut b).is_ok() && &b == b"SSH-"
}

pub fn profile(s: &Server) -> Profile {
    Profile {
        host: "127.0.0.1".into(),
        port: s.port,
        user: String::from_utf8(Command::new("id").arg("-un").output().unwrap().stdout).unwrap().trim().into(),
        auth: Auth::Key,
        key: s.dir.join("user").display().to_string(),
        ..Profile::of(Kind::Ssh)
    }
}

pub fn open(p: Profile, chain: Vec<Profile>) -> Session {
    Session::open(&egui::Context::default(), p, chain, 1000, schemes::pick("", true))
}

pub fn screen(s: &Session) -> String {
    let t = s.screen.lock();
    t.renderable_content().display_iter.map(|c| c.cell.c).collect()
}

/// Aspetta una condizione rispondendo alle domande; torna i titoli delle domande viste.
pub fn until(s: &Session, answer: impl Fn(&str) -> Option<Vec<String>>, ok: impl Fn(&Session) -> bool) -> Vec<String> {
    let end = Instant::now() + Duration::from_secs(20);
    let mut seen = vec![];
    while !ok(s) {
        if let Some(a) = s.shared.next_ask() {
            let _ = a.reply.send(answer(&a.title));
            seen.push(a.title);
        }
        assert!(Instant::now() < end, "tempo scaduto: {:?} {:?} {}", s.shared.status(), seen, screen(s));
        std::thread::sleep(Duration::from_millis(5));
    }
    seen
}

pub fn is_open(s: &Session) -> bool {
    if let Status::Closed(e) = s.shared.status() {
        panic!("chiusa: {e:?}\n{}", screen(s));
    }
    s.shared.status() == Status::Open
}

pub fn failed(s: &Session) -> Option<String> {
    match s.shared.status() {
        Status::Closed(e) => Some(e.unwrap_or_default()),
        _ => None,
    }
}

pub fn yes(_: &str) -> Option<Vec<String>> {
    Some(vec![])
}

pub fn echo_server() -> u16 {
    let l = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = l.local_addr().unwrap().port();
    std::thread::spawn(move || {
        for s in l.incoming().flatten() {
            std::thread::spawn(move || std::io::copy(&mut s.try_clone().unwrap(), &mut &s));
        }
    });
    port
}

pub fn bounce(mut c: TcpStream) {
    c.set_read_timeout(Some(Duration::from_secs(10))).unwrap();
    c.write_all(b"quack").unwrap();
    let mut b = [0; 5];
    c.read_exact(&mut b).unwrap();
    assert_eq!(&b, b"quack");
}

pub fn dial(port: u16) -> TcpStream {
    let end = Instant::now() + Duration::from_secs(10);
    loop {
        match TcpStream::connect(("127.0.0.1", port)) {
            Ok(c) => return c,
            Err(e) => assert!(Instant::now() < end, "{e}"),
        }
        std::thread::sleep(Duration::from_millis(20));
    }
}
