//! Contro un vero `sshd`, avviato qui su porte libere. Senza `sshd` i test si saltano.
#![cfg(unix)]

use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::Once;
use std::time::{Duration, Instant};

use duckterm::model::{Auth, Forward, ForwardKind, Kind, Profile, Step};
use duckterm::schemes;
use duckterm::session::Session;
use duckterm::term::Status;
use eframe::egui;

const SSHD: &str = "/usr/sbin/sshd";

struct Server {
    child: Child,
    port: u16,
    dir: PathBuf,
}

impl Drop for Server {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

fn free_port() -> u16 {
    TcpListener::bind("127.0.0.1:0").unwrap().local_addr().unwrap().port()
}

fn keygen(path: &Path, pass: &str) {
    let ok = Command::new("ssh-keygen").args(["-q", "-t", "ed25519", "-N", pass, "-f"]).arg(path).status().unwrap();
    assert!(ok.success());
}

fn server(name: &str, extra: &str) -> Option<Server> {
    if !Path::new(SSHD).exists() {
        eprintln!("sshd non installato: test saltato");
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
    keygen(&dir.join("host"), "");
    keygen(&dir.join("user"), "");
    keygen(&dir.join("locked"), "papera");
    let mut auth = std::fs::read_to_string(dir.join("user.pub")).unwrap();
    auth += &std::fs::read_to_string(dir.join("locked.pub")).unwrap();
    std::fs::write(dir.join("authorized"), auth).unwrap();
    let port = free_port();
    let conf = format!(
        "Port {port}\nListenAddress 127.0.0.1\nHostKey {0}/host\nAuthorizedKeysFile {0}/authorized\nStrictModes no\nPidFile none\nPermitRootLogin yes\nUsePAM no\n{extra}\n",
        dir.display()
    );
    std::fs::write(dir.join("conf"), conf).unwrap();
    let child = Command::new(SSHD).args(["-D", "-f"]).arg(dir.join("conf")).stderr(Stdio::null()).spawn().unwrap();
    let end = Instant::now() + Duration::from_secs(10);
    while TcpStream::connect(("127.0.0.1", port)).is_err() {
        assert!(Instant::now() < end, "sshd non parte");
        std::thread::sleep(Duration::from_millis(20));
    }
    Some(Server { child, port, dir })
}

fn profile(s: &Server) -> Profile {
    Profile {
        host: "127.0.0.1".into(),
        port: s.port,
        user: String::from_utf8(Command::new("id").arg("-un").output().unwrap().stdout).unwrap().trim().into(),
        auth: Auth::Key,
        key: s.dir.join("user").display().to_string(),
        ..Profile::of(Kind::Ssh)
    }
}

fn open(p: Profile, chain: Vec<Profile>) -> Session {
    Session::open(&egui::Context::default(), p, chain, 1000, schemes::pick("", true))
}

fn screen(s: &Session) -> String {
    let t = s.screen.lock();
    t.renderable_content().display_iter.map(|c| c.cell.c).collect()
}

/// Aspetta una condizione rispondendo alle domande; torna i titoli delle domande viste.
fn until(s: &Session, answer: impl Fn(&str) -> Option<Vec<String>>, ok: impl Fn(&Session) -> bool) -> Vec<String> {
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

fn is_open(s: &Session) -> bool {
    if let Status::Closed(e) = s.shared.status() {
        panic!("chiusa: {e:?}\n{}", screen(s));
    }
    s.shared.status() == Status::Open
}

fn failed(s: &Session) -> Option<String> {
    match s.shared.status() {
        Status::Closed(e) => Some(e.unwrap_or_default()),
        _ => None,
    }
}

fn yes(_: &str) -> Option<Vec<String>> {
    Some(vec![])
}

#[test]
fn shell_is_post_quantum_and_host_is_remembered() {
    let Some(srv) = server("shell", "") else { return };
    let mut p = profile(&srv);
    p.steps = vec![Step { expect: String::new(), send: "echo du$((40+2))ck".into() }];
    let s = open(p.clone(), vec![]);
    assert_eq!(until(&s, yes, is_open), ["Host mai visto"]);
    until(&s, yes, |s| screen(s).contains("du42ck"));
    let k = s.shared.kex().unwrap();
    assert!(k.post_quantum, "{}", k.name);
    s.shared.input(*b"exit\r");
    until(&s, yes, |s| s.shared.status() == Status::Closed(None));
    let again = open(p, vec![]);
    assert!(until(&again, yes, is_open).is_empty());
}

#[test]
fn changed_host_key_blocks() {
    let Some(srv) = server("changed", "") else { return };
    duckterm::store::trust_host("127.0.0.1", srv.port, "SHA256:altra").unwrap();
    let s = open(profile(&srv), vec![]);
    let seen = until(&s, |_| None, |s| failed(s).is_some());
    assert_eq!(seen, ["La chiave dell'host è cambiata"]);
    assert!(failed(&s).unwrap().contains("non accettata"), "{:?}", failed(&s));
}

#[test]
fn classic_server_works_unless_pq_is_required() {
    let Some(srv) = server("classic", "KexAlgorithms curve25519-sha256") else { return };
    let mut p = profile(&srv);
    let s = open(p.clone(), vec![]);
    until(&s, yes, is_open);
    assert!(!s.shared.kex().unwrap().post_quantum);
    p.pq_only = true;
    let s = open(p, vec![]);
    until(&s, yes, |s| failed(s).is_some());
    assert!(failed(&s).unwrap().contains("post-quantum"), "{:?}", failed(&s));
}

#[test]
fn locked_key_asks_for_the_passphrase() {
    let Some(srv) = server("locked", "") else { return };
    let mut p = profile(&srv);
    // Il testo incollato vale quanto il percorso.
    p.key = std::fs::read_to_string(srv.dir.join("locked")).unwrap();
    let s = open(p, vec![]);
    let seen = until(&s, |t| Some(if t == "Chiave protetta" { vec!["papera".into()] } else { vec![] }), is_open);
    assert_eq!(seen, ["Host mai visto", "Chiave protetta"]);
}

fn echo_server() -> u16 {
    let l = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = l.local_addr().unwrap().port();
    std::thread::spawn(move || {
        for s in l.incoming().flatten() {
            std::thread::spawn(move || std::io::copy(&mut s.try_clone().unwrap(), &mut &s));
        }
    });
    port
}

fn bounce(mut c: TcpStream) {
    c.set_read_timeout(Some(Duration::from_secs(10))).unwrap();
    c.write_all(b"quack").unwrap();
    let mut b = [0; 5];
    c.read_exact(&mut b).unwrap();
    assert_eq!(&b, b"quack");
}

fn dial(port: u16) -> TcpStream {
    let end = Instant::now() + Duration::from_secs(10);
    loop {
        match TcpStream::connect(("127.0.0.1", port)) {
            Ok(c) => return c,
            Err(e) => assert!(Instant::now() < end, "{e}"),
        }
        std::thread::sleep(Duration::from_millis(20));
    }
}

#[test]
fn forwards_through_a_jump() {
    let Some(srv) = server("fwd", "") else { return };
    let Some(hop) = server("hop", "") else { return };
    let echo = echo_server();
    let (local, socks, remote) = (free_port(), free_port(), free_port());
    let f = |kind, port| Forward { kind, port, target_port: echo, ..Default::default() };
    let mut p = profile(&srv);
    p.forwards = vec![f(ForwardKind::Local, local), f(ForwardKind::Dynamic, socks), f(ForwardKind::Remote, remote)];
    let s = open(p, vec![profile(&hop)]);
    assert_eq!(until(&s, yes, is_open).len(), 2, "due host, due impronte");
    bounce(dial(local));
    bounce(dial(remote));
    let mut c = dial(socks);
    c.set_read_timeout(Some(Duration::from_secs(10))).unwrap();
    c.write_all(&[5, 1, 0]).unwrap();
    let mut b = [0; 2];
    c.read_exact(&mut b).unwrap();
    assert_eq!(b, [5, 0]);
    let mut r = vec![5, 1, 0, 3, 9];
    r.extend(b"localhost");
    r.extend(echo.to_be_bytes());
    c.write_all(&r).unwrap();
    let mut b = [0; 10];
    c.read_exact(&mut b).unwrap();
    assert_eq!(b[1], 0);
    bounce(c);
}

/// Un incolla molto più grande della finestra SSH, mentre il server risponde con altrettanto.
#[test]
fn huge_paste_does_not_deadlock() {
    let Some(srv) = server("paste", "") else { return };
    let mut p = profile(&srv);
    p.steps = vec![Step { expect: String::new(), send: "stty raw -echo; echo pron''to; head -c 8000000 | tee /dev/tty | cksum".into() }];
    let s = open(p, vec![]);
    until(&s, yes, is_open);
    until(&s, yes, |s| screen(s).contains("pronto"));
    s.shared.input(vec![b'x'; 8_000_000]);
    let want = Command::new("sh").args(["-c", "head -c 8000000 /dev/zero | tr '\\0' x | cksum"]).output().unwrap().stdout;
    let want = String::from_utf8(want).unwrap().trim().to_string();
    until(&s, yes, |s| screen(s).contains(&want));
}

#[test]
fn local_shell() {
    let mut p = Profile::of(Kind::Local);
    p.command = "/bin/sh -c 'echo quack; exit 3'".into();
    let s = open(p, vec![]);
    until(&s, yes, |s| failed(s).is_some());
    assert!(screen(&s).contains("quack"));
    assert_eq!(failed(&s).unwrap(), "Terminato con codice 3");
}

/// Tre shell, un comando: chi trova, chi no, chi sbaglia; e un paginatore da far scorrere.
#[test]
fn group_runs_everywhere_and_sorts_the_answers() {
    use duckterm::capture::Outcome;
    use duckterm::group::{Group, Member, State};

    let base = std::env::temp_dir().join(format!("duckterm-group-{}", std::process::id()));
    let names = ["uno", "due", "tre"];
    let all: Vec<Session> = names
        .iter()
        .map(|n| {
            let d = base.join(n);
            std::fs::create_dir_all(&d).unwrap();
            let mut p = Profile::of(Kind::Local);
            p.name = n.to_string();
            p.command = "/usr/bin/env PS1=sw# ENV= /bin/sh -i".into();
            p.cwd = d.display().to_string();
            open(p, vec![])
        })
        .collect();
    std::fs::write(base.join("due/x.conf"), "").unwrap();
    for s in &all {
        until(s, yes, |s| screen(s).trim_end().ends_with('#'));
    }
    let members: Vec<Member> =
        all.iter().enumerate().map(|(i, s)| Member { tab: i as u64, name: names[i].into(), s, asking: false }).collect();
    let mut g = Group::new("prova".into());
    let mut go = |cmd: &str, answer: Option<&str>| -> Vec<(Option<Outcome>, String)> {
        g.run(cmd, &members);
        let end = Instant::now() + Duration::from_secs(20);
        let mut answered = false;
        while g.busy() {
            g.poll();
            let waiting = g.runs.last().unwrap().machines.iter().filter(|m| matches!(m.state, State::Waiting(_))).count();
            if let Some(a) = answer.filter(|_| waiting == 3 && !answered) {
                g.reply(a);
                answered = true;
            }
            assert!(Instant::now() < end, "{cmd}: {}", screen(&all[0]));
            std::thread::sleep(Duration::from_millis(10));
        }
        let r = g.runs.last().unwrap();
        r.machines.iter().map(|m| (if let State::Done(o) = m.state { Some(o) } else { None }, m.text.clone())).collect()
    };
    let r = go("find . -name x.conf", None);
    assert_eq!(r[0], (Some(Outcome::Nothing), String::new()));
    assert_eq!(r[1], (Some(Outcome::Hit), "./x.conf".into()));
    assert_eq!(go("comando_che_non_esiste", None)[2].0, Some(Outcome::Error));
    let more = r"stty -icanon -echo; echo prima; printf ' --More-- '; dd bs=1 count=1 2>/dev/null >/dev/null; printf '\r          \r'; echo dopo; stty sane";
    for (o, t) in go(more, None) {
        assert_eq!((o, t.as_str()), (Some(Outcome::Hit), "prima\ndopo"));
    }
    // Come sudo: una domanda, una risposta per tutte, che non compare nel risultato.
    let sudo = "stty -echo; printf 'Password: '; read x; stty echo; echo; echo ok-$x";
    for (o, t) in go(sudo, Some("papera")) {
        assert_eq!((o, t.as_str()), (Some(Outcome::Hit), "Password:\nok-papera"));
    }
}

/// Disconnettere è immediato anche con un incolla che nessuno legge, e poi ci si ricollega.
#[test]
fn disconnect_is_prompt_and_leaves_nothing_behind() {
    let Some(srv) = server("disc", "") else { return };
    let mut p = profile(&srv);
    p.steps = vec![Step { expect: String::new(), send: "stty raw -echo; echo pron''to; sleep 600".into() }];
    let s = open(p.clone(), vec![]);
    until(&s, yes, |s| is_open(s) && screen(s).contains("pronto"));
    s.shared.input(vec![b'x'; 30_000_000]);
    std::thread::sleep(Duration::from_millis(300));
    let t = Instant::now();
    s.disconnect();
    until(&s, yes, |s| s.shared.status() == Status::Closed(None));
    assert!(t.elapsed() < Duration::from_secs(4), "{:?}", t.elapsed());
    let again = open(p, vec![]);
    until(&again, yes, is_open);

    // Una domanda rimasta in sospeso sparisce con la sessione.
    duckterm::store::trust_host("127.0.0.1", srv.port, "SHA256:altra").unwrap();
    let asking = open(profile(&srv), vec![]);
    let end = Instant::now() + Duration::from_secs(10);
    while !asking.shared.has_ask() {
        assert!(Instant::now() < end);
        std::thread::sleep(Duration::from_millis(5));
    }
    asking.disconnect();
    until(&asking, yes, |s| s.shared.status() == Status::Closed(None));
    assert!(!asking.shared.has_ask());

    let mut p = Profile::of(Kind::Local);
    p.command = "/bin/sh -c 'echo pid:$$:; exec sleep 600'".into();
    let l = open(p, vec![]);
    until(&l, yes, |s| screen(s).matches(':').count() > 1);
    let pid = screen(&l).split(':').nth(1).unwrap().to_string();
    l.disconnect();
    assert_eq!(l.shared.status(), Status::Closed(None));
    let end = Instant::now() + Duration::from_secs(5);
    while Path::new("/proc").join(&pid).exists() {
        assert!(Instant::now() < end, "il processo {pid} è ancora vivo");
        std::thread::sleep(Duration::from_millis(20));
    }
}
