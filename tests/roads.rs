//! Strade, tunnel, algoritmi e agenti contro un vero `sshd`. Senza `sshd` i test si saltano.
#![cfg(unix)]

#[path = "common/mod.rs"]
mod common;
use common::*;

use std::io::{BufRead, BufReader, Read, Write};
use std::net::{TcpListener, TcpStream};
use std::process::{Command, Stdio};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use duckterm::agents::{self, Peer, Seat};
use duckterm::model::{Forward, ForwardKind, Kind, Profile, Proxy, Reach, Way};
use duckterm::session::tunnel::State;
use duckterm::term::Status;

/// Un proxy che accetta sia SOCKS5 con password sia HTTP CONNECT, e conta chi passa.
fn proxy() -> (u16, Arc<Mutex<Vec<String>>>) {
    let l = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = l.local_addr().unwrap().port();
    let seen = Arc::new(Mutex::new(vec![]));
    let s2 = seen.clone();
    std::thread::spawn(move || {
        for c in l.incoming() {
            let (mut c, seen) = (c.unwrap(), s2.clone());
            std::thread::spawn(move || {
                let mut b = [0u8; 1];
                c.read_exact(&mut b).unwrap();
                let to: u16 = if b[0] == 5 {
                    let mut n = [0u8; 1];
                    c.read_exact(&mut n).unwrap();
                    c.read_exact(&mut vec![0; n[0].into()]).unwrap();
                    c.write_all(&[5, 2]).unwrap();
                    let mut a = vec![0; 2 + 2 + 1 + 6];
                    c.read_exact(&mut a).unwrap();
                    let ok = a == [&[1, 2][..], b"io", &[6], b"papera"].concat();
                    c.write_all(&[1, u8::from(!ok)]).unwrap();
                    if !ok {
                        return;
                    }
                    let mut h = [0u8; 10];
                    c.read_exact(&mut h).unwrap();
                    c.write_all(&[5, 0, 0, 1, 0, 0, 0, 0, 0, 0]).unwrap();
                    seen.lock().unwrap().push("socks".into());
                    u16::from_be_bytes([h[8], h[9]])
                } else {
                    let mut head = vec![b[0]];
                    while !head.ends_with(b"\r\n\r\n") {
                        c.read_exact(&mut b).unwrap();
                        head.push(b[0]);
                    }
                    let head = String::from_utf8(head).unwrap();
                    if !head.contains("Basic aW86cGFwZXJh") {
                        c.write_all(b"HTTP/1.1 407 Proxy Authentication Required\r\n\r\n").unwrap();
                        return;
                    }
                    c.write_all(b"HTTP/1.1 200 Connection established\r\nX: y\r\n\r\n").unwrap();
                    seen.lock().unwrap().push("http".into());
                    head.split_whitespace().nth(1).unwrap().rsplit(':').next().unwrap().parse().unwrap()
                };
                let t = TcpStream::connect(("127.0.0.1", to)).unwrap();
                let (mut a, mut b2, mut c2, mut d) = (c.try_clone().unwrap(), t.try_clone().unwrap(), t, c);
                std::thread::spawn(move || drop(std::io::copy(&mut a, &mut b2)));
                let _ = std::io::copy(&mut c2, &mut d);
            });
        }
    });
    (port, seen)
}

#[test]
fn every_road_leads_to_the_shell() {
    let Some(srv) = server("roads", "") else { return };
    let (port, seen) = proxy();
    let at = |way, user: &str, password: &str| Profile {
        way,
        proxy: Proxy { host: "127.0.0.1".into(), port, user: user.into(), password: password.into(), command: "nc %h %p".into() },
        ..profile(&srv)
    };
    for way in [Way::Socks, Way::Http, Way::Command] {
        let s = open(at(way, "io", "papera"), vec![]);
        until(&s, yes, is_open);
        s.shared.input(*b"echo via$((40+2))\r");
        until(&s, yes, |s| screen(s).contains("via42"));
    }
    assert_eq!(*seen.lock().unwrap(), ["socks", "http"]);
    for (way, say) in [(Way::Socks, "non accettati"), (Way::Http, "non accettati")] {
        let s = open(at(way, "io", "sbagli"), vec![]);
        until(&s, yes, |s| failed(s).is_some());
        assert!(failed(&s).unwrap().contains(say), "{:?}", failed(&s));
    }
}

#[test]
fn tunnels_come_and_go_while_the_session_is_open() {
    let Some(srv) = server("tunnels", "") else { return };
    let echo = echo_server();
    let s = open(profile(&srv), vec![]);
    until(&s, yes, is_open);
    until(&s, yes, |s| s.shared.tunnels().is_some());
    let t = s.shared.tunnels().unwrap();
    let wait = |x: &duckterm::session::tunnel::Tunnel| {
        for _ in 0..500 {
            if x.state() != State::Starting {
                break;
            }
            std::thread::sleep(Duration::from_millis(10));
        }
        x.state()
    };
    // Stay below the macOS ephemeral range: outgoing SSH connections must not take these ports.
    // Hold each reservation until its tunnel is ready to bind, and wait before starting the next.
    let mut ports = (20000..30000).filter_map(|port| TcpListener::bind(("127.0.0.1", port)).ok());
    let f = |kind, port, target_port| Forward { kind, port, target: "127.0.0.1".into(), target_port, ..Forward::default() };
    let mut start = |kind, target| {
        let reservation = ports.next().expect("no free tunnel test port");
        let port = reservation.local_addr().unwrap().port();
        drop(reservation);
        let tunnel = t.open(f(kind, port, target), |_| ());
        assert_eq!(wait(&tunnel), State::Up);
        (port, tunnel)
    };
    let (a, local) = start(ForwardKind::Local, echo);
    let (b, remote) = start(ForwardKind::Remote, echo);
    let (d, dynamic) = start(ForwardKind::Dynamic, 0);
    assert_eq!([wait(&local), wait(&remote), wait(&dynamic)], [State::Up, State::Up, State::Up]);
    let same = t.open(f(ForwardKind::Remote, b, echo), |_| ());
    let busy = t.open(f(ForwardKind::Local, a, echo), |_| ());
    assert!(matches!(wait(&same), State::Failed(_)) && matches!(wait(&busy), State::Failed(_)));
    t.shut(same.id);
    let mut open = vec![];
    for port in [a, b] {
        let mut c = dial(port);
        c.write_all(b"quack").unwrap();
        let mut got = [0; 5];
        c.read_exact(&mut got).unwrap();
        assert_eq!(&got, b"quack");
        open.push(c);
    }
    assert_eq!((local.used(), remote.used()), ((1, 1), (1, 1)));
    // Chiudere il tunnel stacca anche chi lo stava usando.
    t.shut(local.id);
    open[0].set_read_timeout(Some(Duration::from_secs(5))).unwrap();
    assert_eq!(open[0].read(&mut [0; 1]).unwrap_or(0), 0);
    std::thread::sleep(Duration::from_millis(100));
    assert!(TcpStream::connect(("127.0.0.1", a)).is_err());
    t.shut(remote.id);
    std::thread::sleep(Duration::from_millis(300));
    assert!(TcpStream::connect(("127.0.0.1", b)).is_err());
    assert_eq!(t.list().len(), 2);
    drop(t);
    s.disconnect();
    until(&s, yes, |s| matches!(s.shared.status(), Status::Closed(_)));
    std::thread::sleep(Duration::from_millis(100));
    assert!(TcpStream::connect(("127.0.0.1", d)).is_err());
}

#[test]
fn two_tabs_share_one_connection() {
    let Some(srv) = server("reuse", "Subsystem sftp internal-sftp\n") else { return };
    let p = Profile { reuse: true, ..profile(&srv) };
    let a = open(p.clone(), vec![]);
    until(&a, yes, is_open);
    // Il canale dei file, aperto fra le due shell, non è una scheda.
    folder(&a);
    let b = open(p.clone(), vec![]);
    until(&b, yes, is_open);
    let who = |s| {
        let s: &duckterm::session::Session = s;
        s.shared.input(*b"echo \"<$SSH_CONNECTION>\"\r");
        until(s, yes, |s| screen(s).contains("<127.0.0.1 "));
        let t = screen(s);
        t[t.find("<127.").unwrap()..].split('>').next().unwrap().to_string()
    };
    let first = who(&a);
    assert_eq!(first, who(&b));
    // Ognuna sa in quale cartella sta la sua shell. Su macOS /etc è un collegamento, e si vede il percorso vero.
    let real = |d: &str| std::fs::canonicalize(d).unwrap().display().to_string();
    let mut n = 0;
    for (s, d) in [(&a, "/usr"), (&b, "/etc")] {
        n += 1;
        s.shared.input(format!("cd {d}; echo fatto$(({n}))\r"));
        until(s, yes, |s| screen(s).contains(&format!("fatto{n}")));
        assert_eq!(folder(s), real(d));
    }
    // La prima se ne va, l'altra resta.
    a.disconnect();
    until(&a, yes, |s| matches!(s.shared.status(), Status::Closed(_)));
    b.shared.input(*b"echo ancora$((1+1))\r");
    until(&b, yes, |s| screen(s).contains("ancora2"));
    assert_eq!(folder(&b), real("/etc"));
    let c = open(Profile { reuse: false, ..p }, vec![]);
    until(&c, yes, is_open);
    assert_ne!(first, who(&c));
}

#[test]
fn settings_of_the_connection_are_obeyed() {
    std::fs::write("/tmp/duckterm-banner", "Solo chi e' autorizzato\n").unwrap();
    let Some(srv) = server("extras", "Subsystem sftp internal-sftp\nBanner /tmp/duckterm-banner\nAcceptEnv PAPERA\nCiphers aes256-ctr\nMACs hmac-sha1\nCompression yes\nX11Forwarding yes\nX11UseLocalhost yes\n") else { return };
    // Il server offre solo hmac-sha1: senza sceglierlo non ci si intende.
    let s = open(profile(&srv), vec![]);
    until(&s, yes, |s| failed(s).is_some());
    let mut p = profile(&srv);
    p.algs.mac = vec!["hmac-sha1".into()];
    p.algs.cipher = vec!["aes256-ctr".into(), "chacha20-poly1305@openssh.com".into()];
    p.algs.zip = vec!["zlib@openssh.com".into()];
    p.env = "PAPERA=quack\n".into();
    p.term = "vt220".into();
    p.script = "echo \"$PAPERA-$TERM\"\necho fi$((1+1))ne".into();
    p.stay = true;
    p.cwd = srv.dir.join("a 'b").display().to_string();
    std::fs::create_dir_all(&p.cwd).unwrap();
    let s = open(p.clone(), vec![]);
    until(&s, yes, |s| screen(s).contains("fi2ne"));
    let t = screen(&s);
    assert!(t.contains("quack-vt220") && t.contains("Solo chi e"), "{t}");
    s.shared.input(*b"clear; pwd\r");
    until(&s, yes, |s| screen(s).contains("a 'b"));
    until(&s, yes, |s| s.shared.far().is_some_and(|d| d.ends_with("a 'b")));
    // Pulire non perde niente: ciò che c'era è salito.
    let s = open(Profile { clear: true, script: String::new(), ..p.clone() }, vec![]);
    until(&s, yes, |s| screen(s).lines().next().is_some_and(|l| !l.contains("Connessione a") && l.trim_end().ends_with(['#', '$'])));
    assert!(!screen(&s).contains("Solo chi e"), "{}", screen(&s));
    let s = open(Profile { quiet: true, clear: true, ..p }, vec![]);
    until(&s, yes, |s| screen(s).contains("fi2ne"));
    let t = screen(&s);
    assert!(!t.contains("Solo chi e") && !t.contains("Connessione a"), "{t}");
}

#[test]
fn windows_come_back_only_with_the_right_cookie() {
    // Su macOS arriva con XQuartz, e senza sshd non inoltra le finestre.
    if cfg!(target_os = "macos") && std::process::Command::new("xauth").arg("version").output().is_err() {
        eprintln!("xauth non installato: test saltato");
        return;
    }
    let Some(srv) = server("x11", "X11Forwarding yes\nX11UseLocalhost yes\n") else { return };
    // Uno schermo finto: annota come gli si presenta chi apre una finestra.
    let l = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = l.local_addr().unwrap().port();
    if port < 6000 {
        return;
    }
    let auth = srv.dir.join("xauth");
    let mut f = vec![255, 255];
    for part in [&b""[..], (port - 6000).to_string().as_bytes(), b"MIT-MAGIC-COOKIE-1", b"0123456789abcdef"] {
        f.extend((part.len() as u16).to_be_bytes());
        f.extend(part);
    }
    std::fs::write(&auth, f).unwrap();
    // SAFETY: nessun altro test di questo file legge queste due variabili.
    unsafe {
        std::env::set_var("DISPLAY", format!("127.0.0.1:{}", port - 6000));
        std::env::set_var("XAUTHORITY", &auth);
    }
    let s = open(Profile { x11: true, ..profile(&srv) }, vec![]);
    until(&s, yes, is_open);
    s.shared.input(*b"unset XAUTHORITY; echo \"[$DISPLAY]\"; xauth list | tail -1; echo fi$((1+1))ne\r");
    until(&s, yes, |s| screen(s).contains("fi2ne"));
    let t = screen(&s);
    let Some(d) = t.split("[localhost:").nth(1).and_then(|r| r.split(']').next()) else { panic!("nessun DISPLAY: {t}") };
    let num: u16 = d.split('.').next().unwrap().parse().unwrap();
    let cookie = t.split("MIT-MAGIC-COOKIE-1").nth(1).unwrap_or_default().split_whitespace().next().unwrap_or_default().to_string();
    assert_eq!(cookie.len(), 32, "{t}");
    let raw: Vec<u8> = (0..16).map(|i| u8::from_str_radix(&cookie[2 * i..2 * i + 2], 16).unwrap()).collect();
    let hello = |c: &[u8]| {
        let mut m = b"l\0\x0b\0\0\0\x12\0\x10\0\0\0MIT-MAGIC-COOKIE-1\0\0".to_vec();
        m.extend(c);
        let mut s = TcpStream::connect(("127.0.0.1", 6000 + num)).unwrap();
        s.write_all(&m).unwrap();
        s
    };
    let mut bad = hello(&[7; 16]);
    bad.set_read_timeout(Some(Duration::from_secs(5))).unwrap();
    assert_eq!(bad.read(&mut [0; 1]).unwrap_or(0), 0, "il biscotto sbagliato non passa");
    let _good = hello(&raw);
    let (mut near, _) = l.accept().unwrap();
    let mut got = [0; 48];
    near.read_exact(&mut got).unwrap();
    assert_eq!(&got[32..], b"0123456789abcdef");
}

/// Un client MCP, come lo avvia un agente dentro alla scheda.
struct Client {
    child: std::process::Child,
    out: BufReader<std::process::ChildStdout>,
}

impl Client {
    fn new(at: &str) -> Self {
        let mut child = Command::new(env!("CARGO_BIN_EXE_DuckTerm")).arg("--mcp").env(agents::VAR, at).stdin(Stdio::piped()).stdout(Stdio::piped()).spawn().unwrap();
        let out = BufReader::new(child.stdout.take().unwrap());
        let mut c = Self { child, out };
        let hello = serde_json::json!({ "jsonrpc": "2.0", "id": 0, "method": "initialize", "params": { "clientInfo": { "name": "prova", "version": "1" } } });
        writeln!(c.child.stdin.as_mut().unwrap(), "{hello}").unwrap();
        c.out.read_line(&mut String::new()).unwrap();
        c
    }
    fn call(&mut self, name: &str, args: serde_json::Value) -> (bool, String) {
        let m = serde_json::json!({ "jsonrpc": "2.0", "id": 1, "method": "tools/call", "params": { "name": name, "arguments": args } });
        writeln!(self.child.stdin.as_mut().unwrap(), "{m}").unwrap();
        let mut l = String::new();
        self.out.read_line(&mut l).unwrap();
        let v: serde_json::Value = serde_json::from_str(&l).unwrap();
        if v["result"]["isError"] == false {
            let data = &v["result"]["structuredContent"];
            assert!(data.is_object());
            for row in data["results"].as_array().into_iter().flatten() {
                assert!(row["id"].is_string() && row["truncated"].is_boolean() && row["source"].is_string());
                assert!(row["start_ms"].is_number() && row["end_ms"].is_number());
                assert!(!row.to_string().contains("sentinel-879"));
            }
        }
        (!v["result"]["isError"].as_bool().unwrap(), v["result"]["content"][0]["text"].as_str().unwrap().into())
    }
}

impl Drop for Client {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

#[test]
fn an_agent_uses_its_group_and_nothing_else() {
    use serde_json::json;
    let Some(srv) = server("agent", "") else { return };
    let far = open(profile(&srv), vec![]);
    until(&far, yes, is_open);
    far.shared.input(*b"PS1='far$ '; clear\r");
    until(&far, yes, |s| screen(s).trim_start().starts_with("far$"));
    let me = open(Profile { command: "sh".into(), env: "PS1=qui$ ".into(), ..Profile::of(Kind::Local) }, vec![]);
    until(&me, yes, is_open);
    me.shared.input(format!("echo \"<${}>\"\r", agents::VAR));
    until(&me, yes, |s| screen(s).contains("<127."));
    let t = screen(&me);
    let at: String = t[t.find("<127.").unwrap() + 1..].split('>').next().unwrap().split_whitespace().collect();
    let place = |group: &str, reach| {
        let peers = vec![Peer { name: "far".into(), kind: "SSH", agent: false, shell: false, shared: far.shared.clone(), screen: far.screen.clone() }];
        agents::publish(vec![Seat { me: me.shared.clone(), group: group.into(), reach, agent: false, leads: false, peers: if group.is_empty() { vec![] } else { peers } }]);
    };
    let on = json!({ "on": ["far"], "command": "echo $((6*7)); cd /tmp" });
    let mut c = Client::new(&at);
    place("", Reach::Full);
    assert!(!c.call("list_connections", json!({})).0, "fuori da un gruppo non c'è niente");
    agents::block(&me.shared, true);
    agents::revoke(&me.shared);
    for reach in [Reach::Never, Reach::Full, Reach::Read, Reach::Ask] {
        place("other", reach);
        assert!(!c.call("list_connections", json!({})).0);
    }
    agents::block(&me.shared, false);
    place("web", Reach::Read);
    let (ok, t) = c.call("list_connections", json!({}));
    assert!(ok && t.contains("- far · SSH · connected") && t.contains("read-only"), "{t}");
    assert!(!c.call("run_command", on.clone()).0);
    assert!(c.call("read_screen", json!({ "on": ["far"] })).1.contains("far$"));
    place("web", Reach::Full);
    let (ok, t) = c.call("run_command", on.clone());
    assert!(ok && t.contains("[done]") && t.contains("exit unverified") && t.contains("42"), "{t}");
    let (_, t) = c.call("run_command", json!({ "on": ["*"], "command": "pwd" }));
    assert!(t.contains("/tmp"), "la sessione è una sola: {t}");
    assert!(!c.call("run_command", json!({ "on": ["altra"], "command": "id" })).0);

    // Ciò che ha fatto resta nella console, firmato, anche se prova a cancellarlo.
    let log = || duckterm::capture::last_lines(&*far.screen.lock(), 500);
    let lines = log();
    let at_line = lines.lines().position(|l| l.contains("echo $((6*7))")).unwrap_or_else(|| panic!("{lines}"));
    assert_eq!(lines.lines().nth(at_line - 1).unwrap().trim(), "● agente prova", "{lines}");
    c.call("run_command", json!({ "on": ["far"], "command": "printf '\\033[H\\033[2J\\033[3J'" }));
    for _ in 0..30 {
        c.call("run_command", json!({ "on": ["far"], "command": "seq 1 5" }));
    }
    let lines = log();
    assert!(lines.contains("echo $((6*7))") && lines.contains("\n42\n"), "{lines}");
    assert_eq!(lines.matches("● agente prova").count(), 33, "{lines}");

    for (name, args) in [
        ("run_command", json!({"on":["far"],"command":"echo TOKEN=sentinel-879"})),
        ("send_keys", json!({"on":["far"],"text":"echo TOKEN=sentinel-879","enter":true})),
        ("read_screen", json!({"on":["far"],"lines":500})),
    ] {
        let (ok, text) = c.call(name, args);
        assert!(ok && text.contains("[redacted]") && !text.contains("sentinel-879"), "{text}");
    }

    // Il codice proviene dal terminale: non è un esito autenticato dal trasporto.
    let (ok, t) = c.call("run_command", json!({ "on": ["far"], "command": "printf 'check\\r\\n\\033]133;D;1\\007'" }));
    assert!(ok && t.contains("OSC 133 D; exit 1") && t.contains("check") && !t.contains("prompt detected"), "{t}");

    // Gli errori di una destinazione non nascondono gli esiti delle altre.
    let busy = open(Profile { command: "sh".into(), ..Profile::of(Kind::Local) }, vec![]);
    until(&busy, yes, is_open);
    let claim = busy.shared.claim().unwrap();
    let peers = vec![
        Peer { name: "busy".into(), kind: "local", agent: false, shell: false, shared: busy.shared.clone(), screen: busy.screen.clone() },
        Peer { name: "far".into(), kind: "SSH", agent: false, shell: false, shared: far.shared.clone(), screen: far.screen.clone() },
    ];
    agents::publish(vec![Seat { me: me.shared.clone(), group: "web".into(), reach: Reach::Full, agent: false, leads: false, peers }]);
    let (ok, t) = c.call("send_keys", json!({ "on": ["busy", "far"], "text": "echo pronto", "enter": true }));
    assert!(ok && t.contains("busy [busy") && t.contains("far [sent]") && t.contains("pronto"), "{t}");
    let folder = duckterm::store::dir().join("agents");
    std::fs::create_dir_all(&folder).unwrap();
    let policy = folder.join("policy.json");
    std::fs::write(&policy, r#"{"audit":true}"#).unwrap();
    let (ok, t) = c.call("run_command", json!({ "on": ["busy", "assente", "far"], "command": "pwd" }));
    let events: Vec<serde_json::Value> = serde_json::from_slice(&std::fs::read(folder.join("audit.json")).unwrap()).unwrap();
    assert_eq!(events.len(), 3);
    assert!(events.iter().all(|e| e["id"] == events[0]["id"]));
    eprintln!("MCP_AUDIT_VERIFIED");
    assert_eq!(events[2]["status"], "done");
    assert_eq!(events[1]["status"], "not found");
    assert!(events[0]["status"].as_str().unwrap().starts_with("busy"));
    assert!(events.iter().all(|e| e["agent_claim"] == "prova" && e["consent"] == "group policy" && e.get("output").is_none()));
    std::fs::write(&policy, r#"{"exclude":["far"],"proposals_only":true}"#).unwrap();
    assert!(!c.call("read_screen",json!({"on":["far"]})).0);
    assert!(!c.call("run_command",json!({"on":["busy"],"command":"pwd"})).0);
    std::fs::remove_file(&policy).unwrap();
    assert!(ok && t.contains("busy [busy") && t.contains("assente [not found]") && t.contains("far [done]"), "{t}");
    assert!(t.find("busy [") < t.find("assente [") && t.find("assente [") < t.find("far ["));
    drop(claim);

    // La risposta a una vecchia domanda non deve riaprire l'accesso, nemmeno dopo lo sblocco.
    place("web", Reach::Ask);
    for block in [true, false] {
        std::thread::scope(|scope| {
            let request = scope.spawn(|| c.call("list_connections", json!({})));
            let start = std::time::Instant::now();
            let question = loop {
                if let Some(q) = me.shared.next_ask() {
                    break q;
                }
                assert!(start.elapsed() < Duration::from_secs(5));
                std::thread::sleep(Duration::from_millis(5));
            };
            if block {
                agents::block(&me.shared, true);
                agents::block(&me.shared, false);
            } else {
                place("", Reach::Ask);
            }
            let _ = question.reply.send(Some(vec![]));
            let (ok, text) = request.join().unwrap();
            assert!(!ok && !text.contains("far"), "{text}");
        });
    }

    // Chiede una volta sola, e solo finché resta lì.
    let asked = |c: &mut Client, args, answer: Option<Vec<String>>| {
        let stop = Arc::new(std::sync::atomic::AtomicBool::new(false));
        let (s, stop2) = (me.shared.clone(), stop.clone());
        let h = std::thread::spawn(move || {
            let mut n = 0;
            while !stop2.load(std::sync::atomic::Ordering::Relaxed) {
                if let Some(a) = s.next_ask() {
                    n += 1;
                    let _ = a.reply.send(answer.clone());
                }
                std::thread::sleep(Duration::from_millis(5));
            }
            n
        });
        let r = c.call("run_command", args);
        stop.store(true, std::sync::atomic::Ordering::Relaxed);
        (r.0, r.1, h.join().unwrap())
    };
    place("web", Reach::Ask);
    let (ok, _, n) = asked(&mut c, on.clone(), None);
    assert_eq!((ok, n), (false, 1));
    assert_eq!(asked(&mut c, on.clone(), Some(vec![])).2, 0, "un no resta un no");
    agents::revoke(&me.shared);
    // Solo la policy per singola azione offre la scelta «0».
    std::fs::write(&policy, r#"{"consent_seconds":0}"#).unwrap();
    let (ok, result, n) = asked(&mut c, on.clone(), Some(vec!["0".into()]));
    assert_eq!((ok, n), (true, 1), "{result}");
    assert_eq!(asked(&mut c, on.clone(), Some(vec!["0".into()])).2, 1);
    std::fs::remove_file(&policy).unwrap();
    // A differenza della singola azione, il consenso di gruppo resta valido.
    let (ok, _, n) = asked(&mut c, on.clone(), Some(vec!["group".into()]));
    assert_eq!((ok, n), (true, 1));
    let (ok, _, n) = asked(&mut c, on.clone(), None);
    assert_eq!((ok, n), (true, 0));
    // Un comando che cancella si conferma comunque.
    let (ok, t, n) = asked(&mut c, json!({ "on": ["far"], "command": "rm -rf /tmp/duckterm-niente" }), None);
    assert_eq!((ok, n), (false, 1), "{t}");
    place("db", Reach::Ask);
    let (ok, _, n) = asked(&mut c, on.clone(), None);
    assert_eq!((ok, n), (false, 1), "gruppo nuovo, permesso da chiedere");

    // Tolta dal gruppo a comando in corso: finisce lì.
    place("web", Reach::Full);
    std::thread::scope(|x| {
        x.spawn(|| {
            std::thread::sleep(Duration::from_millis(900));
            place("", Reach::Full);
        });
        let (_, t) = c.call("run_command", json!({ "on": ["far"], "command": "sleep 5; echo tardi" }));
        assert!(t.contains("access ended") && !t.contains("tardi"), "{t}");
    });
    let out = Command::new(env!("CARGO_BIN_EXE_DuckTerm")).args(["--agent", "list"]).env(agents::VAR, &at).output().unwrap();
    assert!(!out.status.success() && String::from_utf8_lossy(&out.stderr).contains("not in a DuckTerm group"));
    let mut wrong = Client::new(&format!("{}/00", at.split('/').next().unwrap()));
    assert!(!wrong.call("list_connections", json!({})).0);
}

/// La cartella che il gestore file apre per quella scheda.
fn folder(s: &duckterm::session::Session) -> String {
    use duckterm::files::{Browser, Machine};
    until(s, yes, |s| s.shared.remote().is_some());
    let v = Browser::new(Machine::There(s.shared.remote().unwrap()), s.shared.clone());
    v.go(None);
    until(s, yes, |_| v.shelf(|x| !x.busy));
    v.shelf(|x| x.path.clone())
}
