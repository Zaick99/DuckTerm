//! Una sessione aperta: terminale, stato condiviso e il protocollo che la alimenta.

use crate::lang::tr;
use crate::tf;
use std::sync::{Arc, OnceLock};
use std::time::Duration;

use eframe::egui;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpStream;
use tokio::runtime::Runtime;
use tokio::sync::mpsc::{UnboundedReceiver, unbounded_channel};
use tokio::sync::watch;

use crate::model::{Kind, Profile, Step};
use crate::schemes::Scheme;
use crate::term::{self, Cmd, Screen, Shared, Sink, Status};

mod dress;
pub mod local;
#[cfg(not(target_os = "android"))]
pub mod serial;
pub(crate) mod ssh;
mod telnet;

pub struct Session {
    pub profile: Profile,
    pub screen: Screen,
    pub shared: Arc<Shared>,
}

impl Drop for Session {
    fn drop(&mut self) {
        self.shared.send(Cmd::Close);
    }
}

pub(crate) fn runtime() -> &'static Runtime {
    static RT: OnceLock<Runtime> = OnceLock::new();
    RT.get_or_init(|| {
        tokio::runtime::Builder::new_multi_thread()
            .worker_threads(2)
            .thread_name("duck-net")
            .enable_all()
            .build()
            .expect("runtime di rete")
    })
}

impl Session {
    /// `chain`: i salti SSH da attraversare, nell'ordine, prima di `profile`.
    pub fn open(ctx: &egui::Context, profile: Profile, chain: Vec<Profile>, scrollback: usize, scheme: Arc<Scheme>) -> Session {
        Self::resume(ctx, profile, chain, scrollback, scheme, &[], false)
    }

    /// Come `open`, sotto al testo della volta prima. `parked`: senza collegarsi.
    pub fn resume(ctx: &egui::Context, profile: Profile, chain: Vec<Profile>, scrollback: usize, scheme: Arc<Scheme>, before: &[u8], parked: bool) -> Session {
        let (screen, shared) = term::new(ctx, scrollback, scheme);
        if !before.is_empty() {
            crate::keep::prepend(&mut screen.lock(), before, cfg!(windows) && profile.kind == Kind::Local);
        }
        let sink = Sink::new(screen.clone(), shared.clone());
        let s = Session { profile, screen, shared };
        if parked {
            s.shared.set_status(Status::Closed(None));
        } else {
            s.start(chain, sink);
        }
        s
    }

    fn start(&self, chain: Vec<Profile>, sink: Sink) {
        let (profile, shared) = (&self.profile, &self.shared);
        match profile.kind {
            Kind::Local => local::start(profile, self.screen.clone(), sink),
            #[cfg(not(target_os = "android"))]
            Kind::Serial => serial::start(profile.clone(), sink),
            #[cfg(target_os = "android")]
            Kind::Serial => shared.set_status(Status::Closed(Some(tr("Porte seriali non disponibili su Android").into()))),
            _ => {
                let (tx, rx) = unbounded_channel();
                let (stop, stopped) = watch::channel(false);
                shared.set_writer(move |c| {
                    // La coda può essere ferma dietro a un incolla che il server non legge.
                    if matches!(c, Cmd::Close) {
                        stop.send_replace(true);
                    }
                    let _ = tx.send(c);
                });
                let p = profile.clone();
                runtime().spawn(network(p, chain, sink, rx, stopped));
            }
        }
    }

    /// Si ricollega nello stesso schermo: ciò che c'era resta, sopra. Falso se non si può: la shell
    /// locale ha un processo che può non aver ancora finito di scriverci.
    pub fn reopen(&mut self, profile: Profile, chain: Vec<Profile>) -> bool {
        if profile.kind == Kind::Local || self.profile.kind == Kind::Local || !matches!(self.shared.status(), Status::Closed(_)) {
            return false;
        }
        self.profile = profile;
        self.shared.renew();
        let mut sink = Sink::new(self.screen.clone(), self.shared.clone());
        // Un programma interrotto a metà lascia lo schermo alternativo, il mouse, i colori.
        sink.feed(b"\x1b[?1049l\x1b[?1000l\x1b[?1002l\x1b[?1003l\x1b[?1006l\x1b[?2004l\x1b[?1l\x1b>\x1b7\x1b[r\x1b8\x1b[0m\x1b[?25h\r\n");
        self.start(chain, sink);
        true
    }

    /// Chiude il collegamento lasciando leggibile lo schermo.
    pub fn disconnect(&self) {
        self.shared.send(Cmd::Close);
        // La pty si spegne senza avvisare nessuno.
        if self.profile.kind == Kind::Local && self.shared.status() == Status::Open {
            self.shared.set_status(Status::Closed(None));
        }
    }
}

pub(crate) type Stop = watch::Receiver<bool>;

pub(crate) async fn stopped(s: &mut Stop) {
    let _ = s.wait_for(|x| *x).await;
}

async fn network(p: Profile, chain: Vec<Profile>, mut sink: Sink, rx: UnboundedReceiver<Cmd>, stop: Stop) {
    let shared = sink.shared.clone();
    let mut late = stop.clone();
    let end = tokio::select! {
        r = async {
            match p.kind {
                Kind::Ssh => ssh::run(p, chain, &mut sink, rx, stop).await,
                _ => tcp(p, &mut sink, rx).await,
            }
        } => r,
        // Un host che non risponde più non può tenere aperta la sessione.
        _ = async {
            stopped(&mut late).await;
            tokio::time::sleep(Duration::from_secs(3)).await;
        } => Ok(()),
    };
    shared.set_remote(None);
    match end {
        Ok(()) => {
            sink.note(tr("Connessione chiusa"));
            shared.set_status(Status::Closed(None));
        }
        Err(e) => {
            sink.note(&e);
            shared.set_status(Status::Closed(Some(e)));
        }
    }
}

/// Un errore di rete, detto con parole di tutti.
pub(crate) fn fault(e: &std::io::Error) -> String {
    use std::io::ErrorKind as K;
    match e.kind() {
        K::ConnectionRefused => tr("rifiuta la connessione").into(),
        K::HostUnreachable => tr("non si raggiunge").into(),
        K::NetworkUnreachable | K::NetworkDown => tr("la rete non è raggiungibile").into(),
        K::ConnectionReset | K::ConnectionAborted | K::BrokenPipe | K::UnexpectedEof => tr("la connessione è caduta").into(),
        K::TimedOut => tr("non risponde").into(),
        _ if e.to_string().contains("lookup") => tr("nome sconosciuto").into(),
        _ => e.to_string().split(" (os error").next().unwrap_or_default().into(),
    }
}

pub(crate) async fn dial(host: &str, port: u16) -> Result<TcpStream, String> {
    let t = std::time::Duration::from_secs(15);
    let s = tokio::time::timeout(t, TcpStream::connect((host.trim(), port)))
        .await
        .map_err(|_| tf!("{}:{} non risponde (15 s)", host, port))?
        .map_err(|e| format!("{host}:{port}: {}", fault(&e)))?;
    let _ = s.set_nodelay(true);
    Ok(s)
}

/// Aspetta la chiusura della scheda mentre si è ancora in fase di connessione.
pub(crate) async fn closed_early(rx: &mut UnboundedReceiver<Cmd>) {
    while let Some(c) = rx.recv().await {
        if matches!(c, Cmd::Close) {
            break;
        }
    }
}

/// Telnet e TCP grezzo: stesso ciclo, con o senza negoziazione.
async fn tcp(p: Profile, sink: &mut Sink, mut rx: UnboundedReceiver<Cmd>) -> Result<(), String> {
    sink.note(&tf!("Connessione a {}:{}", p.host, p.port));
    let stream = tokio::select! {
        s = dial(&p.host, p.port) => s?,
        _ = closed_early(&mut rx) => return Ok(()),
    };
    sink.shared.set_status(Status::Open);
    let (mut rd, mut wr) = stream.into_split();
    let mut telnet = (p.kind == Kind::Telnet).then(|| telnet::Telnet::new(sink.shared.size()));
    let mut script = Script::new(&p.steps);
    let mut login = Login::new(&p);
    if let Some(b) = script.start() {
        wr.write_all(&b).await.map_err(|e| e.to_string())?;
    }
    let mut buf = vec![0u8; 32 * 1024];
    let mut out = Vec::new();
    loop {
        tokio::select! {
            n = rd.read(&mut buf) => {
                let n = n.map_err(|e| tf!("Connessione interrotta: {}", e))?;
                if n == 0 { return Ok(()) }
                let mut reply = Vec::new();
                let data: &[u8] = match &mut telnet {
                    Some(t) => { out.clear(); t.receive(&buf[..n], &mut out, &mut reply); &out }
                    None => &buf[..n],
                };
                sink.feed(data);
                let mut say = script.feed(data);
                say.extend(login.feed(data));
                reply.extend(if telnet.is_some() { telnet::escape(&say) } else { line_endings(&say) });
                if !reply.is_empty() {
                    wr.write_all(&reply).await.map_err(|e| e.to_string())?;
                }
            }
            c = rx.recv() => {
                let bytes = match c {
                    None | Some(Cmd::Close) => return Ok(()),
                    Some(Cmd::Input(b)) => {
                        if b != b"\r" { login.stop(); }
                        match &telnet {
                            Some(t) => {
                                // Senza eco remoto (NVT puro) quello che si scrive va mostrato qui.
                                if t.local_echo() { sink.feed(&echo(&b)); }
                                telnet::escape(&b)
                            }
                            None => { sink.feed(&echo(&b)); line_endings(&b) }
                        }
                    }
                    Some(Cmd::Resize(s)) => telnet.as_mut().map(|t| t.resize(s)).unwrap_or_default(),
                };
                wr.write_all(&bytes).await.map_err(|e| tf!("Connessione interrotta: {}", e))?;
            }
        }
    }
}

fn echo(b: &[u8]) -> Vec<u8> {
    let mut o = Vec::with_capacity(b.len() + 2);
    for &c in b {
        match c {
            b'\r' => o.extend_from_slice(b"\r\n"),
            0x7f | 0x08 => o.extend_from_slice(b"\x08 \x08"),
            0x1b => o.extend_from_slice(b"^["),
            _ => o.push(c),
        }
    }
    o
}

/// Su una TCP grezza Invio deve essere una riga intera: HTTP e SMTP la vogliono così.
fn line_endings(b: &[u8]) -> Vec<u8> {
    let mut o = Vec::with_capacity(b.len() + 2);
    for &c in b {
        o.push(c);
        if c == b'\r' {
            o.push(b'\n');
        }
    }
    o
}

/// Gli script di accesso. Conserva la coda di ciò che arriva, così un prompt spezzato fra
/// due pacchetti viene riconosciuto lo stesso.
pub(crate) struct Script {
    steps: std::collections::VecDeque<(Vec<u8>, Vec<u8>)>,
    tail: Vec<u8>,
    /// Un passo che non arriva scade: ore dopo, un file con scritto `Password:` si prenderebbe il segreto.
    until: std::time::Instant,
}

impl Script {
    const WAIT: std::time::Duration = std::time::Duration::from_secs(180);

    pub fn new(steps: &[Step]) -> Self {
        let steps = steps
            .iter()
            .filter(|s| !(s.expect.is_empty() && s.send.is_empty()))
            .map(|s| {
                let mut send = unescape(&s.send);
                send.push(b'\r');
                (unescape(&s.expect), send)
            })
            .collect();
        Self { steps, tail: vec![], until: std::time::Instant::now() + Self::WAIT }
    }

    /// I passi iniziali senza testo da aspettare partono subito.
    pub fn start(&mut self) -> Option<Vec<u8>> {
        let mut out = vec![];
        while self.steps.front().is_some_and(|s| s.0.is_empty()) {
            out.extend(self.steps.pop_front().expect("appena visto").1);
        }
        (!out.is_empty()).then_some(out)
    }

    pub fn feed(&mut self, data: &[u8]) -> Vec<u8> {
        let mut out = vec![];
        if self.steps.is_empty() {
            return out;
        }
        if std::time::Instant::now() > self.until {
            self.steps.clear();
            return out;
        }
        self.tail.extend_from_slice(data);
        while let Some((expect, _)) = self.steps.front() {
            let Some(at) = self.tail.windows(expect.len()).position(|w| w == expect) else { break };
            self.tail.drain(..at + expect.len());
            out.extend(self.steps.pop_front().expect("appena visto").1);
            out.extend(self.start().unwrap_or_default());
            self.until = std::time::Instant::now() + Self::WAIT;
        }
        let keep = self.steps.front().map_or(0, |s| s.0.len().saturating_sub(1));
        let cut = self.tail.len().saturating_sub(keep);
        self.tail.drain(..cut);
        out
    }
}

/// Utente e password salvati, dove il protocollo non ha un'autenticazione sua: si scrivono
/// quando la riga in corso li chiede, ognuno una volta sola. Se sono sbagliati non si insiste,
/// o l'account finirebbe bloccato.
pub(crate) struct Login {
    user: Option<String>,
    password: Option<zeroize::Zeroizing<String>>,
    line: Vec<u8>,
    until: std::time::Instant,
}

impl Login {
    const USER: &[&str] = &["login:", "username:", "user name:", "user:", "user id:", "userid:", "utente:"];
    const PASSWORD: &[&str] = &["password:", "passwd:", "passcode:"];

    pub fn new(p: &Profile) -> Self {
        let some = |s: &str| (!s.is_empty()).then(|| s.to_string());
        Self {
            user: some(&p.user),
            password: some(&p.password).map(Into::into),
            line: vec![],
            // Più tardi un «Password:» è di un altro programma.
            until: std::time::Instant::now() + std::time::Duration::from_secs(90),
        }
    }

    /// Chi scrive a mano fa da sé.
    pub fn stop(&mut self) {
        (self.user, self.password) = (None, None);
    }

    pub fn feed(&mut self, data: &[u8]) -> Vec<u8> {
        if self.user.is_none() && self.password.is_none() {
            return vec![];
        }
        if std::time::Instant::now() > self.until {
            self.stop();
            return vec![];
        }
        self.line.extend_from_slice(data);
        if let Some(at) = self.line.iter().rposition(|b| matches!(b, b'\n' | b'\r')) {
            self.line.drain(..=at);
        }
        let cut = self.line.len().saturating_sub(256);
        self.line.drain(..cut);
        let text = plain(&self.line).to_lowercase();
        let ends = |list: &[&str]| list.iter().any(|w| text.trim_end().ends_with(w));
        let said = if ends(Self::PASSWORD) {
            // Chiesta la password, l'utente non serve più.
            self.user = None;
            self.password.take().map(|p| p.as_bytes().to_vec())
        } else if ends(Self::USER) {
            self.user.take().map(String::into_bytes)
        } else {
            None
        };
        let Some(mut out) = said else { return vec![] };
        self.line.clear();
        out.push(b'\r');
        out
    }
}

/// Il testo senza le sequenze di controllo: un prompt può essere colorato.
fn plain(b: &[u8]) -> String {
    let mut out = String::new();
    let text = String::from_utf8_lossy(b);
    let mut it = text.chars().peekable();
    while let Some(c) = it.next() {
        if c == '\x1b' {
            if it.next_if_eq(&'[').is_some() {
                while it.next().is_some_and(|c| !('@'..='~').contains(&c)) {}
            }
        } else if !c.is_control() {
            out.push(c);
        }
    }
    out
}

fn unescape(s: &str) -> Vec<u8> {
    let mut out = String::new();
    let mut it = s.chars();
    while let Some(c) = it.next() {
        if c != '\\' {
            out.push(c);
            continue;
        }
        match it.next() {
            Some('n') => out.push('\n'),
            Some('r') => out.push('\r'),
            Some('t') => out.push('\t'),
            Some('e') => out.push('\x1b'),
            Some('a') => out.push('\x07'),
            Some('b') => out.push('\x08'),
            Some('x') => {
                let hex: String = it.clone().take(2).collect();
                match u8::from_str_radix(&hex, 16) {
                    Ok(b) if hex.len() == 2 => {
                        out.push(b as char);
                        it.nth(1);
                    }
                    _ => out.push('x'),
                }
            }
            Some(c) => out.push(c),
            None => out.push('\\'),
        }
    }
    out.into_bytes()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn step(e: &str, s: &str) -> Step {
        Step { expect: e.into(), send: s.into() }
    }

    #[test]
    fn script_matches_across_packets() {
        let mut s = Script::new(&[step("", "ciao"), step("login:", "root"), step("word:", r"a\x41\\")]);
        assert_eq!(s.start().unwrap(), b"ciao\r");
        assert!(s.feed(b"srv lo").is_empty());
        assert_eq!(s.feed(b"gin: "), b"root\r");
        assert_eq!(s.feed(b"Password: "), b"aA\\\r");
        assert!(s.feed(b"login: Password:").is_empty(), "ogni passo vale una volta");
    }

    #[test]
    fn login_answers_each_prompt_once() {
        let p = Profile { user: "admin".into(), password: "s3 gr".into(), ..Profile::of(Kind::Telnet) };
        let mut l = Login::new(&p);
        assert!(l.feed(b"Benvenuto, last login: ieri\r\nUser Access Verification\r\n\r\nUser").is_empty());
        assert_eq!(l.feed(b"name: "), b"admin\r");
        assert!(l.feed(b"admin\r\n").is_empty());
        assert_eq!(l.feed(b"\x1b[1mPassword:\x1b[0m "), b"s3 gr\r");
        assert!(l.feed(b"\r\nLogin incorrect\r\nlogin: ").is_empty(), "un tentativo solo");
        assert!(l.feed(b"\r\nPassword: ").is_empty());
        // Un apparato che chiede la sola password.
        let mut l = Login::new(&p);
        assert_eq!(l.feed(b"\r\nPassword: "), b"s3 gr\r");
        let mut l = Login::new(&p);
        l.stop();
        assert!(l.feed(b"login: ").is_empty());
    }

    #[test]
    fn script_two_prompts_in_one_packet() {
        let mut s = Script::new(&[step("a", "1"), step("b", "2")]);
        assert_eq!(s.feed(b"xaxb"), b"1\r2\r");
    }

    #[test]
    fn a_step_that_never_comes_expires() {
        let mut s = Script::new(&[Step { expect: "Password:".into(), send: "segreto".into() }]);
        s.until = std::time::Instant::now() - std::time::Duration::from_millis(1);
        assert!(s.feed(b"Password:").is_empty() && s.feed(b"Password:").is_empty());
    }
}
