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
    // Su macOS /var è un collegamento, e la shell dice il percorso vero.
    let dir = dir.canonicalize().unwrap();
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
                g.reply(a, false);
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

const SFTP: &str = "Subsystem sftp internal-sftp\nAllowAgentForwarding yes";

/// Aspetta la fine di una copia; torna come è andata e le domande fatte.
fn finish(s: &Session, m: &duckterm::files::Move, answer: impl Fn(&str) -> Option<Vec<String>>) -> (duckterm::files::End, Vec<String>) {
    let seen = until(s, answer, |_| m.end().is_some());
    (m.end().unwrap().0, seen)
}

fn sftp_session(srv: &Server, dir: &Path) -> Session {
    std::fs::create_dir_all(dir).unwrap();
    let mut p = profile(srv);
    p.steps = vec![Step { expect: String::new(), send: format!("cd {} && echo pron''to", dir.display()) }];
    let s = open(p, vec![]);
    until(&s, yes, |s| is_open(s) && screen(s).contains("pronto") && s.shared.remote().is_some());
    s
}

#[test]
fn files_go_where_the_shell_is_and_come_back_whole() {
    use duckterm::files::{Dest, End, Spot, copy};
    let Some(srv) = server("sftp", SFTP) else { return };
    let (far, near, back) = (srv.dir.join("lontano"), srv.dir.join("qui"), srv.dir.join("tornati"));
    let s = sftp_session(&srv, &far);
    let r = s.shared.remote().unwrap();
    std::fs::create_dir_all(near.join("cosa/dentro")).unwrap();
    std::fs::create_dir_all(&back).unwrap();
    // Non multiplo di nessun blocco, e senza ripetizioni che nascondano pezzi scambiati.
    let big: Vec<u8> = (0..40_000_003u32).map(|i| (i.wrapping_mul(2654435761) >> 13) as u8).collect();
    std::fs::write(near.join("cosa/grande"), &big).unwrap();
    std::fs::write(near.join("cosa/dentro/è vuoto"), "").unwrap();
    std::os::unix::fs::symlink(&near, near.join("cosa/giro")).unwrap();

    let t = Instant::now();
    let m = copy(&s.shared, 1, vec![Spot::Here(near.join("cosa"))], Dest::There(r.clone(), None), Default::default());
    assert_eq!(finish(&s, &m, yes), (End::Done, vec![]));
    eprintln!("su: {:.0} MB/s", 40.0 / t.elapsed().as_secs_f64());
    assert!(std::fs::read(far.join("cosa/grande")).unwrap() == big);
    assert!(far.join("cosa/dentro/è vuoto").exists());
    assert!(!far.join("cosa/giro").exists(), "un collegamento a una cartella non si segue");
    assert_eq!(m.place(), far.display().to_string());
    assert_eq!(m.bytes(), (big.len() as u64, big.len() as u64));

    let t = Instant::now();
    let m = copy(&s.shared, 2, vec![Spot::There(r.clone(), far.join("cosa").display().to_string())], Dest::Here(back.clone()), Default::default());
    assert_eq!(finish(&s, &m, yes), (End::Done, vec![]));
    eprintln!("giù: {:.0} MB/s", 40.0 / t.elapsed().as_secs_f64());
    assert!(std::fs::read(back.join("cosa/grande")).unwrap() == big);

    // Un file che dichiara di essere vuoto e non lo è: di quelli ce n'è in /proc, solo su Linux.
    if cfg!(target_os = "linux") {
        let m = copy(&s.shared, 3, vec![Spot::There(r.clone(), "/proc/version".into())], Dest::Here(back.clone()), Default::default());
        assert_eq!(finish(&s, &m, yes).0, End::Done);
        assert_eq!(std::fs::read(back.join("version")).unwrap(), std::fs::read("/proc/version").unwrap());
    }

    // Chi c'è già si sostituisce solo se si dice di sì, tenendo i suoi permessi.
    use std::os::unix::fs::PermissionsExt;
    std::fs::write(near.join("conf"), "nuovo").unwrap();
    std::fs::write(far.join("conf"), "vecchio").unwrap();
    std::fs::set_permissions(far.join("conf"), std::fs::Permissions::from_mode(0o640)).unwrap();
    let put = || copy(&s.shared, 4, vec![Spot::Here(near.join("conf"))], Dest::There(r.clone(), None), Default::default());
    assert_eq!(finish(&s, &put(), |_| None), (End::Stopped, vec!["Sostituire?".into()]));
    assert_eq!(std::fs::read_to_string(far.join("conf")).unwrap(), "vecchio");
    assert_eq!(finish(&s, &put(), yes).0, End::Done);
    assert_eq!(std::fs::read_to_string(far.join("conf")).unwrap(), "nuovo");
    assert_eq!(std::fs::metadata(far.join("conf")).unwrap().permissions().mode() & 0o777, 0o640);

    // Copiato su sé stesso resta intero.
    let me = Spot::There(r.clone(), far.join("cosa/grande").display().to_string());
    let m = copy(&s.shared, 5, vec![me], Dest::There(r.clone(), Some(far.join("cosa").display().to_string())), Default::default());
    assert_eq!(finish(&s, &m, yes).0, End::Done);
    assert!(std::fs::read(far.join("cosa/grande")).unwrap() == big);

    // Fermata a metà non lascia pezzi in giro.
    std::fs::File::create(near.join("enorme")).unwrap().set_len(4_000_000_000).unwrap();
    let m = copy(&s.shared, 6, vec![Spot::Here(near.join("enorme"))], Dest::There(r.clone(), None), Default::default());
    until(&s, yes, |_| m.bytes().0 > 0);
    m.stop();
    assert_eq!(finish(&s, &m, yes).0, End::Stopped);
    let left: Vec<_> = std::fs::read_dir(&far).unwrap().map(|e| e.unwrap().file_name()).collect();
    assert_eq!(left.len(), 2, "{left:?}");

    let m = copy(&s.shared, 7, vec![Spot::There(r, "/non/c'è".into())], Dest::Here(back), Default::default());
    assert_eq!(finish(&s, &m, yes).0, End::Failed("/non/c'è: non esiste".into()));
}

#[test]
fn files_from_one_machine_to_another_and_a_folder_to_browse() {
    use duckterm::files::{Browser, Dest, End, Spot, copy};
    let (Some(a), Some(b)) = (server("da", SFTP), server("a", SFTP)) else { return };
    let (da, db) = (a.dir.join("casa"), b.dir.join("casa"));
    let (sa, sb) = (sftp_session(&a, &da), sftp_session(&b, &db));
    let data = vec![7u8; 3_000_001];
    std::fs::write(da.join("x"), &data).unwrap();
    let m = copy(&sb.shared, 1, vec![Spot::There(sa.shared.remote().unwrap(), da.join("x").display().to_string())], Dest::There(sb.shared.remote().unwrap(), None), Default::default());
    assert_eq!(finish(&sb, &m, yes).0, End::Done);
    assert!(std::fs::read(db.join("x")).unwrap() == data);

    // Un gruppo con la cartella condivisa: lo stesso file, nello stesso posto, nello stesso momento.
    let from = || vec![Spot::There(sa.shared.remote().unwrap(), da.join("x").display().to_string())];
    let same = |n| copy(&sb.shared, n, from(), Dest::There(sb.shared.remote().unwrap(), Some(db.join("insieme").display().to_string())), Default::default());
    std::fs::create_dir(db.join("insieme")).unwrap();
    let (m, n) = (same(2), same(3));
    assert_eq!((finish(&sb, &m, yes).0, finish(&sb, &n, yes).0), (End::Done, End::Done));
    assert!(std::fs::read(db.join("insieme/x")).unwrap() == data);
    assert_eq!(std::fs::read_dir(db.join("insieme")).unwrap().count(), 1, "niente di provvisorio");
    std::fs::remove_dir_all(db.join("insieme")).unwrap();

    let v = Browser::new(duckterm::files::Machine::There(sb.shared.remote().unwrap()), sb.shared.clone());
    let ready = |v: &Browser| until(&sb, yes, |_| v.shelf(|s| !s.busy));
    let names = |v: &Browser| v.shelf(|s| s.list.iter().map(|e| e.name.clone()).collect::<Vec<_>>());
    v.go(None);
    ready(&v);
    assert_eq!(v.shelf(|s| s.path.clone()), db.display().to_string());
    v.mkdir(db.join("Zeta").display().to_string());
    ready(&v);
    assert_eq!(names(&v), ["Zeta", "x"], "prima le cartelle");
    v.rename(vec![(db.join("x").display().to_string(), db.join("Zeta/y").display().to_string())]);
    ready(&v);
    assert!(db.join("Zeta/y").exists());
    // Il collegamento si toglie, ciò a cui porta resta.
    std::os::unix::fs::symlink(&da, db.join("Zeta/via")).unwrap();
    v.remove(db.display().to_string(), v.shelf(|s| s.list.to_vec()));
    ready(&v);
    assert_eq!((names(&v).len(), v.shelf(|s| s.error.clone())), (0, None));
    assert!(da.join("x").exists());
    v.go(Some("/non/esiste".into()));
    ready(&v);
    assert!(v.shelf(|s| s.error.is_some() && s.path == db.display().to_string()), "un errore lascia dov'eri");
}

/// Spostare toglie l'originale solo dopo, e mai se la copia è lui stesso.
#[test]
fn moving_from_one_machine_to_another() {
    use duckterm::files::{Dest, End, Spot, shift};
    let (Some(a), Some(b)) = (server("sposta-da", SFTP), server("sposta-a", SFTP)) else { return };
    let (da, db) = (a.dir.join("casa"), b.dir.join("casa"));
    let (sa, sb) = (sftp_session(&a, &da), sftp_session(&b, &db));
    let from = |p: &std::path::Path| vec![Spot::There(sa.shared.remote().unwrap(), p.display().to_string())];
    let to = |p: &std::path::Path| Dest::There(sb.shared.remote().unwrap(), Some(p.display().to_string()));
    std::fs::create_dir_all(da.join("dir/sotto")).unwrap();
    std::fs::write(da.join("dir/sotto/x"), "ciao").unwrap();
    std::os::unix::fs::symlink("sotto/x", da.join("dir/via")).unwrap();
    let m = shift(&sb.shared, 1, from(&da.join("dir")), to(&db), || {});
    assert_eq!(finish(&sb, &m, yes).0, End::Done);
    assert_eq!(std::fs::read(db.join("dir/sotto/x")).unwrap(), b"ciao");
    assert!(!da.join("dir").exists());

    // Lo stesso posto, visto da due sessioni.
    std::fs::write(da.join("y"), "resta").unwrap();
    let m = shift(&sb.shared, 2, from(&da.join("y")), to(&da), || {});
    assert!(matches!(finish(&sb, &m, yes).0, End::Failed(_)));
    assert_eq!(std::fs::read(da.join("y")).unwrap(), b"resta");
    assert_eq!(std::fs::read_dir(&da).unwrap().count(), 1, "niente di provvisorio");

    // Un collegamento a una cartella non si copia: la sua cartella resta, e lo si dice.
    std::fs::create_dir(da.join("misto")).unwrap();
    std::os::unix::fs::symlink("/etc", da.join("misto/etc")).unwrap();
    let m = shift(&sb.shared, 3, from(&da.join("misto")), to(&db), || {});
    assert!(matches!(finish(&sb, &m, yes).0, End::Failed(_)));
    assert!(da.join("misto/etc").is_symlink());

    // Da questo computer.
    let near = a.dir.join("z");
    std::fs::write(&near, "via").unwrap();
    let m = shift(&sb.shared, 4, vec![Spot::Here(near.clone())], to(&db), || {});
    assert_eq!(finish(&sb, &m, yes).0, End::Done);
    assert!(!near.exists() && db.join("z").exists());
}

/// Senza chiederlo il server non arriva all'agente; chiedendolo sì.
#[test]
fn agent_only_when_allowed() {
    let Some(srv) = server("agente", SFTP) else { return };
    let sock = srv.dir.join("agente.sock");
    let mut agent = Command::new("ssh-agent").args(["-D", "-a"]).arg(&sock).stdout(Stdio::null()).stderr(Stdio::null()).spawn().unwrap();
    let end = Instant::now() + Duration::from_secs(5);
    while !sock.exists() {
        assert!(Instant::now() < end);
        std::thread::sleep(Duration::from_millis(10));
    }
    let ok = Command::new("ssh-add").arg("-q").arg(srv.dir.join("user")).env("SSH_AUTH_SOCK", &sock).status().unwrap();
    assert!(ok.success());
    // SAFETY: gli altri test usano solo chiavi loro, e nessuno legge questa variabile mentre cambia.
    unsafe { std::env::set_var("SSH_AUTH_SOCK", &sock) };
    let mut p = profile(&srv);
    p.steps = vec![Step { expect: String::new(), send: "ssh-add -l; echo fi''ne".into() }];
    let s = open(p.clone(), vec![]);
    until(&s, yes, |s| screen(s).contains("fine"));
    assert!(!screen(&s).contains("ED25519"), "{}", screen(&s));
    p.agent = true;
    let s = open(p, vec![]);
    until(&s, yes, |s| screen(s).contains("fine"));
    assert!(screen(&s).contains("ED25519"), "{}", screen(&s));
    let _ = agent.kill();
    let _ = agent.wait();
}

/// Caduta e ripresa: lo schermo di prima resta, e si può di nuovo scrivere.
#[test]
fn reopening_keeps_the_screen() {
    let Some(srv) = server("ancora", "") else { return };
    let mut s = open(profile(&srv), vec![]);
    until(&s, yes, is_open);
    s.shared.input(*b"echo pri''ma; printf '\\033[?1049h\\033[?1000h'\r");
    until(&s, yes, |s| s.screen.lock().mode().contains(alacritty_terminal::term::TermMode::ALT_SCREEN));
    s.disconnect();
    until(&s, yes, |s| failed(s).is_some());
    let p = s.profile.clone();
    assert!(s.reopen(p, vec![]));
    until(&s, yes, is_open);
    s.shared.input(*b"echo do''po\r");
    until(&s, yes, |s| screen(s).contains("dopo"));
    assert!(screen(&s).contains("prima"));
    assert!(!s.shared.refused());
}

/// Ciò che va storto non porta via niente: né i file di prima, né il resto della copia.
#[test]
fn nothing_is_lost_when_something_goes_wrong() {
    use duckterm::files::{Browser, Dest, End, Spot, copy};
    use std::os::unix::fs::PermissionsExt;
    let Some(srv) = server("guai", SFTP) else { return };
    let Some(hard) = server("rigido", "Subsystem sftp internal-sftp -P posix-rename,rename") else { return };
    let (far, near, old) = (srv.dir.join("lontano"), srv.dir.join("qui"), hard.dir.join("casa"));
    let (s, h) = (sftp_session(&srv, &far), sftp_session(&hard, &old));
    let (r, rh) = (s.shared.remote().unwrap(), h.shared.remote().unwrap());
    let there = |r: &std::sync::Arc<duckterm::files::Remote>, p: PathBuf| Spot::There(r.clone(), p.display().to_string());
    let names = |d: &Path| {
        let mut v: Vec<String> = std::fs::read_dir(d).unwrap().map(|e| e.unwrap().file_name().to_string_lossy().into_owned()).collect();
        v.sort();
        v
    };
    for d in ["a", "b", "prog"] {
        std::fs::create_dir_all(near.join(d)).unwrap();
    }

    // Un server che non lascia rinominare: il vecchio resta, il pezzo nuovo no.
    std::fs::write(old.join("conf"), "vecchio").unwrap();
    std::fs::write(near.join("conf"), "nuovo").unwrap();
    let m = copy(&h.shared, 1, vec![Spot::Here(near.join("conf"))], Dest::There(rh, None), Default::default());
    assert!(matches!(finish(&h, &m, yes).0, End::Failed(_)));
    assert_eq!((names(&old), std::fs::read_to_string(old.join("conf")).unwrap()), (vec!["conf".into()], "vecchio".into()));

    // Lo stesso nome da due cartelle.
    std::fs::write(near.join("a/x.txt"), "a").unwrap();
    std::fs::write(near.join("b/x.txt"), "b").unwrap();
    let m = copy(&s.shared, 2, vec![Spot::Here(near.join("a/x.txt")), Spot::Here(near.join("b/x.txt"))], Dest::There(r.clone(), None), Default::default());
    assert_eq!(finish(&s, &m, yes).0, End::Done);
    assert_eq!((names(&far), std::fs::read_to_string(far.join("x (2).txt")).unwrap()), (vec!["x (2).txt".into(), "x.txt".into()], "b".into()));

    // Un collegamento rotto, una FIFO, una chiave privata: arriva tutto il resto, e resta privato.
    std::fs::write(near.join("prog/id"), "chiave").unwrap();
    std::fs::set_permissions(near.join("prog/id"), std::fs::Permissions::from_mode(0o600)).unwrap();
    std::os::unix::fs::symlink("/non/c'è", near.join("prog/rotto")).unwrap();
    assert!(Command::new("mkfifo").arg(near.join("prog/tubo")).status().unwrap().success());
    for (n, from, to) in [
        (3, Spot::Here(near.join("prog")), Dest::There(r.clone(), None)),
        (4, there(&r, near.join("prog")), Dest::Here(srv.dir.join("tornati"))),
    ] {
        std::fs::create_dir_all(srv.dir.join("tornati")).unwrap();
        let m = copy(&s.shared, n, vec![from], to, Default::default());
        assert!(matches!(finish(&s, &m, yes).0, End::Failed(e) if e.starts_with("Non copiati: 1")), "{:?}", m.end());
    }
    for d in [far.join("prog"), srv.dir.join("tornati/prog")] {
        assert_eq!(names(&d), ["id"]);
        assert_eq!(std::fs::metadata(d.join("id")).unwrap().permissions().mode() & 0o777, 0o600);
    }

    // Una cartella non ancora letta non è la radice.
    let m = copy(&s.shared, 5, vec![Spot::Here(near.join("conf"))], Dest::There(r.clone(), Some(String::new())), Default::default());
    assert!(matches!(finish(&s, &m, yes).0, End::Failed(_)));

    // Si toglie dalla cartella in cui si è scelto, anche se nel frattempo se ne è aperta un'altra;
    // e spostando non si copre un omonimo.
    let v = Browser::new(duckterm::files::Machine::There(r.clone()), s.shared.clone());
    let ready = || until(&s, yes, |_| v.shelf(|s| !s.busy));
    let at = |p: &str| near.join(p).display().to_string();
    v.go(Some(at("a")));
    ready();
    let picked = v.shelf(|s| s.list.to_vec());
    v.go(Some(at("b")));
    ready();
    v.rename(vec![(at("a/x.txt"), at("b/x.txt"))]);
    ready();
    assert!(v.shelf(|s| s.error.is_some()) && std::fs::read_to_string(near.join("b/x.txt")).unwrap() == "b");
    v.remove(at("a"), picked);
    ready();
    assert_eq!((names(&near.join("a")).len(), names(&near.join("b")).len()), (0, 1));
}

/// Morto il canale dei file se ne apre un altro, e caduta la connessione i pezzi si tolgono tornando.
/// Il processo da chiudere si riconosce da `/proc`: solo Linux.
#[test]
#[cfg(target_os = "linux")]
fn sftp_comes_back_and_cleans_up() {
    use duckterm::files::{Browser, Dest, End, Spot, copy};
    let Some(srv) = server("torna", "Subsystem sftp /usr/lib/openssh/sftp-server") else { return };
    let far = srv.dir.join("lontano");
    let mut s = sftp_session(&srv, &far);
    let r = s.shared.remote().unwrap();
    let v = Browser::new(duckterm::files::Machine::There(r.clone()), s.shared.clone());
    let look = || {
        v.go(Some(far.display().to_string()));
        until(&s, yes, |_| v.shelf(|s| !s.busy));
        v.shelf(|s| s.error.clone())
    };
    assert_eq!(look(), None);
    let kill = format!("for p in $(pgrep -x sftp-server); do grep -qz 'SSH_CONNECTION=.* {}$' /proc/$p/environ && kill $p; done", srv.port);
    assert!(Command::new("sh").args(["-c", &kill]).status().is_ok());
    std::thread::sleep(Duration::from_millis(300));
    assert_eq!(look(), None);

    let big = srv.dir.join("grande");
    std::fs::File::create(&big).unwrap().set_len(6_000_000_000).unwrap();
    let m = copy(&s.shared, 1, vec![Spot::Here(big)], Dest::There(r, None), Default::default());
    until(&s, yes, |_| m.bytes().0 > 100_000_000);
    s.disconnect();
    assert!(matches!(finish(&s, &m, yes).0, End::Failed(_)));
    let left = || std::fs::read_dir(&far).unwrap().count();
    assert_eq!(left(), 1, "il pezzo rimasto");
    until(&s, yes, |s| failed(s).is_some());
    let p = s.profile.clone();
    assert!(s.reopen(p, vec![]));
    until(&s, yes, |_| left() == 0);
}
