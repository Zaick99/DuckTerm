//! SSH su `russh`: salti, autenticazione, impronte, porte inoltrate.
//!
//! Lo scambio di chiavi post-quantum è sempre proposto per primo; con `pq_only` è l'unico.

mod known;
use known::Said;

use crate::lang::tr;
use crate::tf;
use std::borrow::Cow;
use std::sync::{Arc, Mutex, Weak};
use std::time::Duration;

use russh::client::{self, AuthResult, ChannelOpenHandle, Handle, KeyboardInteractiveAuthResponse as Kbd};
use russh::keys::{Algorithm, HashAlg, PrivateKey, PrivateKeyWithHashAlg, PublicKeyOrCertificate, agent::AgentIdentity, agent::client::AgentClient};
use russh::{Channel, ChannelMsg, ChannelOpenFailure, ChannelWriteHalf, Disconnect, MethodKind, MethodSet, Preferred};
use russh::{cipher, kex, mac};
use tokio::io::{AsyncRead, AsyncWrite, copy_bidirectional};
use tokio::sync::mpsc::UnboundedReceiver;

use super::tunnel::{Remotes, Tunnels};
use super::{Hush, Script, Stop, Typist, closed_early, dial, road, stopped, x11};
use crate::files::Remote;
use crate::model::{Algs, Auth, Profile};
use crate::store::{self, HostCheck};
use crate::term::{Cmd, Kex, Shared, Sink, Status, lock};

const PQ: &[kex::Name] = &[
    kex::MLKEM768X25519_SHA256,
    kex::MLKEM1024NISTP384_SHA384,
    kex::MLKEM768NISTP256_SHA256,
    kex::SNTRUP761X25519_SHA512,
    kex::SNTRUP761X25519_SHA512_OPENSSH,
];
const CLASSIC: &[kex::Name] = &[
    kex::CURVE25519,
    kex::CURVE25519_PRE_RFC_8731,
    kex::ECDH_SHA2_NISTP256,
    kex::ECDH_SHA2_NISTP384,
    kex::ECDH_SHA2_NISTP521,
    kex::DH_G16_SHA512,
    kex::DH_GEX_SHA256,
    kex::DH_G14_SHA256,
];
const OLD: &[kex::Name] = &[kex::DH_G14_SHA1, kex::DH_GEX_SHA1, kex::DH_G1_SHA1];
const EXT: &[kex::Name] = &[
    kex::EXTENSION_SUPPORT_AS_CLIENT,
    kex::EXTENSION_SUPPORT_AS_SERVER,
    kex::EXTENSION_OPENSSH_STRICT_KEX_AS_CLIENT,
    kex::EXTENSION_OPENSSH_STRICT_KEX_AS_SERVER,
];

const MORE: &[kex::Name] = &[kex::DH_G15_SHA512, kex::DH_G17_SHA512, kex::DH_G18_SHA512];
const CBC: &[cipher::Name] = &[cipher::AES_256_CBC, cipher::AES_192_CBC, cipher::AES_128_CBC, cipher::TRIPLE_DES_CBC];
const CIPHERS: &[cipher::Name] =
    &[cipher::CHACHA20_POLY1305, cipher::AES_256_GCM, cipher::AES_128_GCM, cipher::AES_256_CTR, cipher::AES_192_CTR, cipher::AES_128_CTR];
const MACS: &[mac::Name] = &[mac::HMAC_SHA512_ETM, mac::HMAC_SHA256_ETM, mac::HMAC_SHA512, mac::HMAC_SHA256];
const SHA1: &[mac::Name] = &[mac::HMAC_SHA1_ETM, mac::HMAC_SHA1];
/// Quella prima dell'autenticazione per ultima: è superficie d'attacco.
const ZIP: &[russh::compression::Name] = &[russh::compression::ZLIB_LEGACY, russh::compression::ZLIB];

/// Le chiavi degli host, dalla preferita; le ultime si propongono solo se scelte.
fn host_keys() -> Vec<Algorithm> {
    let mut k = Preferred::DEFAULT.key.to_vec();
    k.retain(|a| *a != Algorithm::Rsa { hash: None });
    k.extend([Algorithm::SkEd25519, Algorithm::SkEcdsaSha2NistP256, Algorithm::Rsa { hash: None }, Algorithm::Dsa]);
    k
}
const RARE: usize = 4;

fn names<T: AsRef<str>>(l: &[T]) -> Vec<String> {
    l.iter().map(|n| n.as_ref().into()).collect()
}

/// Tutto ciò che si può scegliere, nell'ordine in cui si propone.
pub fn known() -> Algs {
    Algs {
        cipher: names(&[CIPHERS, CBC].concat()),
        kex: names(&[PQ, CLASSIC, MORE, OLD].concat()),
        mac: names(&[MACS, SHA1].concat()),
        key: host_keys().iter().map(ToString::to_string).collect(),
        zip: names(&[ZIP, &[russh::compression::NONE]].concat()),
    }
}

/// Ciò che questa connessione propone davvero.
pub fn offered(p: &Profile) -> Algs {
    let d = preferred(p);
    Algs {
        cipher: names(&d.cipher),
        kex: names(&d.kex).into_iter().filter(|n| !EXT.iter().any(|e| e.as_ref() == n)).collect(),
        mac: names(&d.mac),
        key: d.key.iter().map(ToString::to_string).collect(),
        zip: names(&d.compression),
    }
}

/// Le scelte, nel nostro ordine; se non ce n'è di valide, quelle solite.
fn pick<T: Clone>(all: &[T], usual: Vec<T>, chosen: &[String], name: impl Fn(&T) -> String) -> Vec<T> {
    let v: Vec<T> = all.iter().filter(|x| chosen.contains(&name(x))).cloned().collect();
    if v.is_empty() { usual } else { v }
}

fn preferred(p: &Profile) -> Preferred {
    let name = |n: &dyn AsRef<str>| n.as_ref().to_string();
    let old = p.legacy && !p.pq_only;
    let (mut k, mut c, mut m) = (PQ.to_vec(), CIPHERS.to_vec(), MACS.to_vec());
    let mut keys = host_keys();
    keys.truncate(keys.len() - RARE);
    if !p.pq_only {
        k.extend(CLASSIC);
    }
    if old {
        k.extend(OLD);
    }
    if p.legacy {
        c.extend(CBC);
        m.extend(SHA1);
        // `ssh-rsa` firma con SHA-1: solo per gli apparati vecchi.
        keys.push(Algorithm::Rsa { hash: None });
    }
    // Chi pretende il post-quantum lo ottiene anche se ha scelto altro.
    let every = if p.pq_only { PQ.to_vec() } else { [PQ, CLASSIC, MORE, OLD].concat() };
    let mut k = pick(&every, k, &p.algs.kex, |n| name(n));
    k.extend(EXT);
    Preferred {
        kex: Cow::Owned(k),
        cipher: Cow::Owned(pick(&[CIPHERS, CBC].concat(), c, &p.algs.cipher, |n| name(n))),
        mac: Cow::Owned(pick(&[MACS, SHA1].concat(), m, &p.algs.mac, |n| name(n))),
        key: Cow::Owned(pick(&host_keys(), keys, &p.algs.key, ToString::to_string)),
        compression: Cow::Owned(pick(&[ZIP, &[russh::compression::NONE]].concat(), vec![russh::compression::NONE], &p.algs.zip, |n| name(n))),
        ..Preferred::DEFAULT
    }
}

pub(crate) struct Client {
    rules: known::Rules,
    host: String,
    port: u16,
    shared: Arc<Shared>,
    /// Solo l'ultimo salto mostra il suo scambio di chiavi nella barra di stato.
    target: bool,
    remotes: Remotes,
    /// Il server può usare le chiavi dell'agente, finché dura la sessione.
    agent: bool,
    /// Lo schermo su cui il server può aprire finestre.
    x11: Option<x11::Screen>,
    /// Il benvenuto del server, da mostrare appena si può.
    banner: Arc<Mutex<String>>,
}

impl client::Handler for Client {
    type Error = russh::Error;

    async fn check_server_key(&mut self, key: &PublicKeyOrCertificate) -> Result<bool, Self::Error> {
        let (key, said) = self.rules.check(&self.host, key).inspect_err(|_| self.shared.refuse())?;
        let print = key.fingerprint(HashAlg::Sha256).to_string();
        let kind = key.algorithm().to_string();
        let at = format!("{}:{}", self.host, self.port);
        if said == Said::Certified {
            return Ok(true);
        }
        // Ciò che si è accettato qui vale più di una riga vecchia di `known_hosts`.
        let found = match (store::check_host(&self.host, self.port, &print)?, said) {
            (HostCheck::Unknown, Said::Known) => HostCheck::Known,
            (HostCheck::Unknown, Said::Changed(old)) => HostCheck::Changed(old),
            (x, _) => x,
        };
        let (title, text, ok, danger) = match found {
            HostCheck::Known => return Ok(true),
            HostCheck::Unknown => (
                tr("Host mai visto"),
                tf!("{} presenta questa chiave {}:\n\n{}\n\nConfrontala con quella che ti ha dato chi gestisce il server.", at, kind, print),
                tr("Mi fido"),
                false,
            ),
            HostCheck::Changed(old) => (
                tr("La chiave dell'host è cambiata"),
                tf!(
                    "{} non presenta più la chiave salvata.\n\nPrima: {}\nAdesso: {} ({})\n\nPuò essere un server reinstallato, oppure qualcuno in mezzo alla connessione. Non proseguire se non sai perché è cambiata.", at, old, print, kind
                ),
                tr("Sostituisci e prosegui"),
                true,
            ),
        };
        if self.shared.ask(title, text, vec![], ok, danger).await.is_none() {
            self.shared.refuse();
            return Ok(false);
        }
        store::trust_host(&self.host, self.port, &print)?;
        Ok(true)
    }

    async fn auth_banner(&mut self, text: &str, _: &mut client::Session) -> Result<(), Self::Error> {
        let mut b = lock(&self.banner);
        if b.len() < 16 * 1024 {
            b.push_str(text);
        }
        Ok(())
    }

    async fn server_channel_open_x11(&mut self, channel: Channel<client::Msg>, _: &str, _: u32, reply: ChannelOpenHandle, _: &mut client::Session) -> Result<(), Self::Error> {
        let Some(x) = self.x11.clone() else {
            reply.reject(ChannelOpenFailure::AdministrativelyProhibited).await;
            return Ok(());
        };
        tokio::spawn(async move {
            reply.accept().await;
            let _ = x.serve(channel.into_stream()).await;
        });
        Ok(())
    }

    async fn kex_done(&mut self, _: Option<&[u8]>, n: &russh::Names, _: &mut client::Session) -> Result<(), Self::Error> {
        if self.target {
            self.shared.set_kex(Kex {
                name: n.kex.as_ref().into(),
                cipher: n.client_cipher.as_ref().into(),
                post_quantum: PQ.contains(&n.kex),
            });
        }
        Ok(())
    }

    async fn server_channel_open_agent_forward(&mut self, channel: Channel<client::Msg>, reply: ChannelOpenHandle, _: &mut client::Session) -> Result<(), Self::Error> {
        // Un server a cui non è stato concesso non può chiederlo da sé.
        if !self.agent {
            reply.reject(ChannelOpenFailure::AdministrativelyProhibited).await;
            return Ok(());
        }
        tokio::spawn(async move {
            match agent_socket().await {
                Ok(mut s) => {
                    reply.accept().await;
                    let _ = copy_bidirectional(&mut s, &mut channel.into_stream()).await;
                }
                Err(_) => reply.reject(ChannelOpenFailure::ConnectFailed).await,
            }
        });
        Ok(())
    }

    async fn server_channel_open_forwarded_tcpip(
        &mut self,
        channel: Channel<client::Msg>,
        _: &str,
        port: u32,
        _: &str,
        _: u32,
        reply: ChannelOpenHandle,
        _: &mut client::Session,
    ) -> Result<(), Self::Error> {
        let to = lock(&self.remotes).get(&port).cloned();
        // Nessun inoltro richiesto su questa porta: il server non decide da sé dove collegarsi.
        let Some(t) = to else {
            reply.reject(ChannelOpenFailure::AdministrativelyProhibited).await;
            return Ok(());
        };
        tokio::spawn(async move {
            match dial(&t.f.target, t.f.target_port).await {
                Ok(s) => {
                    reply.accept().await;
                    t.carry(s, channel.into_stream()).await;
                }
                Err(_) => reply.reject(ChannelOpenFailure::ConnectFailed).await,
            }
        });
        Ok(())
    }
}

/// Il collegamento grezzo con l'agente di questo computer, per darlo al server.
#[cfg(unix)]
async fn agent_socket() -> std::io::Result<tokio::net::UnixStream> {
    let path = std::env::var_os("SSH_AUTH_SOCK").ok_or(std::io::ErrorKind::NotFound)?;
    tokio::net::UnixStream::connect(path).await
}

#[cfg(windows)]
async fn agent_socket() -> std::io::Result<tokio::net::windows::named_pipe::NamedPipeClient> {
    tokio::net::windows::named_pipe::ClientOptions::new().open(r"\\.\pipe\openssh-ssh-agent")
}

fn explain(e: russh::Error, p: &Profile) -> String {
    match e {
        russh::Error::NoCommonAlgo { kind: russh::AlgorithmKind::Kex, .. } if p.pq_only => {
            tr("Il server non offre un key exchange post-quantum e questa connessione lo pretende").into()
        }
        russh::Error::NoCommonAlgo { kind: russh::AlgorithmKind::Key, theirs, .. } if theirs.iter().any(|key| key.ends_with("-cert-v01@openssh.com")) => {
            tr("Certificato host SSH non valido o non attendibile").into()
        }
        russh::Error::NoCommonAlgo { kind, theirs, .. } if !p.legacy => {
            tf!("Nessun algoritmo in comune ({}); il server offre {}. Per un apparato vecchio attiva «Legacy algorithms»", format!("{:?}", kind), theirs.join(", "))
        }
        russh::Error::UnknownKey => tr("Chiave dell'host non accettata").into(),
        russh::Error::IO(e) => format!("SSH: {}", super::fault(&e)),
        e => format!("SSH: {e}"),
    }
}

/// Un collegamento, con tutto ciò che ci passa. Più schede possono averlo in comune.
struct Line {
    /// I salti vanno tenuti vivi: chiuderne uno chiude tutto ciò che ci passa.
    _hops: Vec<Handle<Client>>,
    h: Arc<Handle<Client>>,
    tunnels: Arc<Tunnels>,
    kex: Option<Kex>,
    x11: Option<x11::Screen>,
    shells: Arc<crate::files::Shells>,
}

/// Un collegamento aperto e i dati con cui lo si è aperto.
type Known = (Profile, Vec<Profile>, Weak<Line>);
static LINES: Mutex<Vec<Known>> = Mutex::new(vec![]);

/// Ciò che decide a quale macchina si entra, e come.
fn door(p: &Profile) -> Profile {
    let d = Profile::default();
    Profile {
        name: d.name,
        group: d.group,
        icon: d.icon,
        steps: d.steps,
        script: d.script,
        exit_script: d.exit_script,
        forwards: d.forwards,
        cwd: d.cwd,
        env: d.env,
        term: d.term,
        quiet: d.quiet,
        clear: d.clear,
        stay: d.stay,
        alone: d.alone,
        ..p.clone()
    }
}

fn find_line(p: &Profile, chain: &[Profile]) -> Option<Arc<Line>> {
    let mut l = lock(&LINES);
    l.retain(|x| x.2.strong_count() > 0);
    l.iter().find(|x| x.0 == *p && x.1 == chain).and_then(|x| x.2.upgrade()).filter(|x| !x.h.is_closed())
}

/// Una shell che parte dalla cartella dell'ultima volta.
fn shell_in(dir: &str) -> Option<String> {
    let fit = dir.starts_with('/') && !dir.chars().any(char::is_control);
    fit.then(|| format!("cd '{}' 2>/dev/null; exec \"$SHELL\" -l", dir.replace('\'', "'\\''")))
}

pub async fn run(p: Profile, chain: Vec<Profile>, sink: &mut Sink, mut rx: UnboundedReceiver<Cmd>, mut stop: Stop) -> Result<(), String> {
    let shared = sink.shared.clone();
    let (note_tx, mut notes) = tokio::sync::mpsc::unbounded_channel::<String>();
    let key = door(&p);

    let mut found = None;
    if p.reuse
        && let Some(l) = find_line(&key, &chain)
        // Un server può limitare le sessioni di un collegamento: allora se ne apre un altro.
        && let Ok(ch) = l.h.channel_open_session().await
    {
        sink.note(&tf!("Dal collegamento già aperto con {}", p.host));
        if let Some(k) = &l.kex {
            shared.set_kex(k.clone());
        }
        found = Some((l, ch));
    }
    let (line, ch) = match found {
        Some(x) => x,
        None => {
            let hops: Vec<Profile> = chain.iter().cloned().chain([p.clone()]).collect();
            let remotes = Remotes::default();
            let screen = if p.x11 { x11::Screen::find() } else { None };
            let mut handles: Vec<Handle<Client>> = tokio::select! {
                h = connect(&hops, sink, &remotes, &screen) => h?,
                _ = closed_early(&mut rx) => return Ok(()),
            };
            let h = Arc::new(handles.pop().expect("almeno la destinazione"));
            let ch = h.channel_open_session().await.map_err(|e| explain(e, &p))?;
            let tunnels = Tunnels::new(h.clone(), remotes, shared.context());
            let l = Arc::new(Line { _hops: handles, h, tunnels, kex: shared.kex(), x11: screen, shells: Arc::default() });
            if p.reuse {
                lock(&LINES).push((key, chain, Arc::downgrade(&l)));
            }
            for f in p.forwards.iter().cloned() {
                let tx = note_tx.clone();
                l.tunnels.open(f, move |t| drop(tx.send(t)));
            }
            (l, ch)
        }
    };
    let e = |e| explain(e, &p);
    let s = shared.size();
    let term = Some(p.term.trim()).filter(|t| !t.is_empty()).unwrap_or("xterm-256color");
    ch.request_pty(false, term, s.num_cols.into(), s.num_lines.into(), 0, 0, &[]).await.map_err(e)?;
    if p.agent {
        ch.agent_forward(false).await.map_err(e)?;
    }
    if p.x11 {
        match &line.x11 {
            Some(x) => ch.request_x11(false, false, x.protocol(), x.cookie(), x.screen).await.map_err(e)?,
            None => sink.note(tr("X11: su questo computer non c'è uno schermo X acceso")),
        }
    }
    for (k, v) in p.env.lines().filter_map(|l| l.split_once('=')) {
        ch.set_env(false, k.trim(), v.trim()).await.map_err(e)?;
    }
    let shell = line.shells.enter();
    match shell_in(&p.cwd).filter(|_| p.stay) {
        Some(c) => ch.exec(false, c).await.map_err(e)?,
        None => ch.request_shell(false).await.map_err(e)?,
    }
    shared.set_status(Status::Open);
    shared.set_tunnels(Some(line.tunnels.clone()));

    let remote = Arc::new(Remote::new(line.h.clone(), crate::store::machine(&p.user, &p.host, p.port), shell));
    shared.set_remote(Some(remote.clone()));
    let mut tasks = tokio::task::JoinSet::new();
    let (r, x, stay) = (remote, shared.clone(), p.stay);
    tasks.spawn(async move {
        r.sweep().await;
        if !stay {
            return;
        }
        // Dove si trova la shell si chiede ogni tanto, e solo se intanto ci si è scritto.
        let mut seen = 0;
        loop {
            tokio::time::sleep(Duration::from_secs(5)).await;
            let now = x.typed();
            if now != seen
                && let Some((d, _)) = r.places().await
            {
                seen = now;
                x.set_far(d);
            }
        }
    });

    let mut script = Script::new(&p.steps);
    if let Some(b) = script.start() {
        shared.input(b);
    }
    let (mut rd, wr) = ch.split();
    // La scrittura sta in un compito suo: un incolla enorme aspetta la finestra del server
    // senza fermare la lettura, che è ciò che quella finestra la libera.
    let mut writer = tokio::task::JoinSet::new();
    writer.spawn(write(rx, wr));
    let mut code = None;
    let mut hush = p.quiet.then(Hush::new);
    let mut typist = Typist::new(&p.script, p.clear);
    let end = loop {
        tokio::select! {
            m = rd.wait() => match m {
                Some(ChannelMsg::Data { data } | ChannelMsg::ExtendedData { data, .. }) => {
                    match &mut hush {
                        Some(h) => h.hold(&data),
                        None => sink.feed(&data),
                    }
                    let r = script.feed(&data);
                    if !r.is_empty() { shared.input(r); }
                }
                Some(ChannelMsg::ExitStatus { exit_status }) => code = Some(exit_status),
                Some(ChannelMsg::Close) => break Ok(()),
                None if code.is_none() => break Err(tr("Connessione persa").into()),
                None => break Ok(()),
                _ => {}
            },
            Some(n) = notes.recv() => sink.note(&n),
            _ = tokio::time::sleep(Duration::from_millis(60)), if hush.is_some() || (typist.busy() && script.done()) => {
                if let Some(h) = &hush {
                    if let Some(b) = h.release() {
                        sink.feed(&b);
                        hush = None;
                    }
                } else if let Some(l) = typist.next(sink) {
                    shared.input(l);
                }
            }
            _ = writer.join_next() => break Ok(()),
            _ = stopped(&mut stop) => break Ok(()),
        }
    };
    writer.abort_all();
    tasks.abort_all();
    if let Some(h) = hush {
        sink.feed(&h.all());
    }
    shared.set_tunnels(None);
    shared.set_remote(None);
    // L'ultima scheda chiude il collegamento.
    if let Some(l) = Arc::into_inner(line) {
        l.tunnels.close();
        let _ = tokio::time::timeout(Duration::from_secs(2), l.h.disconnect(Disconnect::ByApplication, "", "")).await;
    }
    end
}

async fn write(mut rx: UnboundedReceiver<Cmd>, wr: ChannelWriteHalf<client::Msg>) {
    while let Some(c) = rx.recv().await {
        let r = match c {
            Cmd::Input(b) => wr.data_bytes(b).await,
            Cmd::Resize(s) => wr.window_change(s.num_cols.into(), s.num_lines.into(), 0, 0).await,
            Cmd::Close => break,
        };
        if r.is_err() {
            break;
        }
    }
    let _ = wr.close().await;
}

async fn connect(hops: &[Profile], sink: &mut Sink, remotes: &Remotes, screen: &Option<x11::Screen>) -> Result<Vec<Handle<Client>>, String> {
    let mut handles: Vec<Handle<Client>> = vec![];
    for (i, p) in hops.iter().enumerate() {
        let via = if i > 0 { tf!(" passando da {}", hops[i - 1].host) } else { String::new() };
        sink.note(&tf!("Connessione a {}:{}{}", p.host, p.port, via));
        let mut config = client::Config::default();
        config.client_id = russh::SshId::Standard(concat!("SSH-2.0-DuckTerm_", env!("CARGO_PKG_VERSION")).into());
        config.preferred = preferred(p);
        let rules = known::Rules::load(p.host.trim(), p.port).map_err(|e| {
            sink.shared.refuse();
            format!("SSH known_hosts: {e}")
        })?;
        // Se qui è già accettata una chiave, si continua a chiedere quella.
        if store::trusted(p.host.trim(), p.port).is_none() {
            rules.prefer(config.preferred.key.to_mut());
        }
        if rules.certificates() {
            config.preferred.host_key_certificates = config.preferred.key.clone();
        }
        config.keepalive_interval = (p.keepalive > 0).then(|| Duration::from_secs(p.keepalive.into()));
        config.keepalive_max = p.keepalive_max.max(1) as usize;
        config.nodelay = true;
        let config = Arc::new(config);
        let last = i + 1 == hops.len();
        let banner = Arc::new(Mutex::new(String::new()));
        let client = Client {
            rules,
            host: p.host.trim().into(),
            port: p.port,
            shared: sink.shared.clone(),
            target: last,
            agent: p.agent && last,
            remotes: if last { remotes.clone() } else { Remotes::default() },
            x11: screen.clone().filter(|_| last),
            banner: banner.clone(),
        };
        let wire = match handles.last() {
            None => road::take(p).await?,
            Some(prev) => {
                let ch = prev
                    .channel_open_direct_tcpip(p.host.trim(), p.port.into(), "127.0.0.1", 0)
                    .await
                    .map_err(|e| tf!("{} non raggiunge {}:{}: {}", hops[i - 1].host, p.host, p.port, e))?;
                Box::new(ch.into_stream())
            }
        };
        let shared = sink.shared.clone();
        let mut h = tokio::select! {
            h = handshake(config, wire, client) => h.map_err(|e| explain(e, p))?,
            _ = shared.idle_for(Duration::from_secs(p.patience.clamp(1, 600).into())) => {
                return Err(tf!("{}:{} non risponde ({} s)", p.host, p.port, p.patience.max(1)));
            }
        };
        let r = authenticate(&mut h, p, sink, &banner).await;
        greet(sink, p, &banner);
        r.inspect_err(|_| sink.shared.refuse())?;
        handles.push(h);
    }
    Ok(handles)
}

async fn handshake<S>(config: Arc<client::Config>, s: S, c: Client) -> Result<Handle<Client>, russh::Error>
where
    S: AsyncRead + AsyncWrite + Unpin + Send + 'static,
{
    client::connect_stream(config, s, c).await
}

/// Lo stato di un'autenticazione: cosa accetta ancora il server.
struct Attempt<'a> {
    h: &'a mut Handle<Client>,
    user: String,
    left: MethodSet,
    p: &'a Profile,
}

impl Attempt<'_> {
    /// `true` se l'accesso è riuscito.
    fn note(&mut self, r: AuthResult) -> bool {
        match r {
            AuthResult::Success => true,
            AuthResult::Failure { remaining_methods, .. } => {
                self.left = remaining_methods;
                false
            }
        }
    }
    fn can(&self, m: MethodKind) -> bool {
        self.left.contains(&m)
    }
    fn err(&self) -> impl Fn(russh::Error) -> String + use<> {
        let p = self.p.clone();
        move |e| explain(e, &p)
    }

    async fn key(&mut self, k: PrivateKey) -> Result<bool, String> {
        let hash = if k.algorithm().is_rsa() { self.h.best_supported_rsa_hash().await.map_err(self.err())?.flatten() } else { None };
        let r = self.h.authenticate_publickey(self.user.clone(), PrivateKeyWithHashAlg::new(Arc::new(k), hash)).await.map_err(self.err())?;
        Ok(self.note(r))
    }

    async fn agent(&mut self) -> Result<bool, String> {
        let Some(mut a) = agent().await else { return Ok(false) };
        let ids = a.request_identities().await.unwrap_or_default();
        // I server chiudono dopo `MaxAuthTries` (6): oltre le prime chiavi si perde la password.
        for id in ids.into_iter().take(4) {
            let AgentIdentity::PublicKey { key, .. } = id else { continue };
            let hash = if key.algorithm().is_rsa() { self.h.best_supported_rsa_hash().await.map_err(self.err())?.flatten() } else { None };
            // Un errore è l'agente che rifiuta (es. conferma negata): si prova la prossima.
            if let Ok(r) = self.h.authenticate_publickey_with(self.user.clone(), key, hash, &mut a).await {
                let ok = self.note(r);
                if ok || !self.can(MethodKind::PublicKey) {
                    return Ok(ok);
                }
            }
        }
        Ok(false)
    }

    async fn interactive(&mut self, shared: &Shared, saved: &mut Option<String>) -> Result<bool, String> {
        let mut r = self.h.authenticate_keyboard_interactive_start(self.user.clone(), None).await.map_err(self.err())?;
        loop {
            match r {
                Kbd::Success => return Ok(true),
                Kbd::Failure { remaining_methods, .. } => {
                    self.left = remaining_methods;
                    return Ok(false);
                }
                Kbd::InfoRequest { name, instructions, prompts } => {
                    let answers = if prompts.is_empty() {
                        vec![]
                    } else if let (1, false, Some(pw)) = (prompts.len(), prompts[0].echo, saved.take()) {
                        // Una sola domanda nascosta è la password: PAM la chiede così.
                        vec![pw]
                    } else {
                        // Il titolo è nostro: un server potrebbe imitare la richiesta della password maestra.
                        let title = tf!("Accesso a {}", self.p.host);
                        let said = plain(&format!("{name}\n{instructions}"), 500);
                        let text = if said.is_empty() { said } else { format!("{}\n{said}", tr("Il server scrive:")) };
                        let fields = prompts.into_iter().map(|q| (plain(&q.prompt, 120), q.echo)).collect();
                        shared.ask(title, text, fields, tr("Continua"), false).await.ok_or(tr("Accesso annullato"))?
                    };
                    r = self.h.authenticate_keyboard_interactive_respond(answers).await.map_err(self.err())?;
                }
            }
        }
    }
}

/// Un testo del server, senza caratteri di controllo e senza che possa riempire lo schermo.
fn plain(s: &str, most: usize) -> String {
    let invisible = |c: char| c.is_control() && c != '\n' || matches!(c, '\u{200b}'..='\u{200f}' | '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}');
    let lines: Vec<String> = s.lines().map(|l| l.chars().filter(|c| !invisible(*c)).collect::<String>().trim().to_string()).filter(|l| !l.is_empty()).take(12).collect();
    let all = lines.join("\n");
    let cut: String = all.chars().take(most).collect();
    if cut.len() < all.len() { cut + "…" } else { cut }
}

/// Mostra ciò che il server ha detto finora, a meno che non lo si voglia sapere.
fn greet(sink: &mut Sink, p: &Profile, banner: &Mutex<String>) {
    let text = std::mem::take(&mut *lock(banner));
    if p.quiet || text.trim().is_empty() {
        return;
    }
    let clean = |l: &str| l.chars().filter(|c| !c.is_control() || *c == '\t').collect::<String>();
    let lines: Vec<String> = text.trim_end().lines().map(clean).collect();
    sink.feed(format!("\x1b[2m{}\x1b[0m\r\n", lines.join("\r\n")).as_bytes());
}

async fn authenticate(h: &mut Handle<Client>, p: &Profile, sink: &mut Sink, banner: &Mutex<String>) -> Result<(), String> {
    let shared = sink.shared.clone();
    let user = if p.user.trim().is_empty() {
        let f = vec![(tr("Utente").to_string(), true)];
        let a = shared.ask(tf!("Accesso a {}", p.host), "", f, tr("Continua"), false).await;
        a.and_then(|mut v| v.pop()).filter(|u| !u.trim().is_empty()).ok_or(tr("Accesso annullato"))?
    } else {
        p.user.clone()
    };
    let user = user.trim().to_string();
    let mut a = Attempt { h, user, left: MethodSet::empty(), p };
    let none = a.h.authenticate_none(a.user.clone()).await.map_err(a.err())?;
    if a.note(none) {
        return Ok(());
    }
    // Prima di chiedere la password: di solito è un avviso di cui tenere conto.
    greet(sink, p, banner);

    let auto = p.auth == Auth::Auto;
    if (auto || p.auth == Auth::Agent) && a.can(MethodKind::PublicKey) && a.agent().await? {
        return Ok(());
    }
    if (auto || p.auth == Auth::Key) && a.can(MethodKind::PublicKey) {
        if !p.key.trim().is_empty() {
            let k = load_key(p, &shared).await?;
            if a.key(k).await? {
                return Ok(());
            }
            sink.note(tr("Il server non accetta questa chiave"));
        } else if auto && let Some(home) = home() {
            for name in ["id_ed25519", "id_ecdsa", "id_rsa"] {
                if !a.can(MethodKind::PublicKey) {
                    break;
                }
                let Ok(text) = std::fs::read_to_string(home.join(".ssh").join(name)) else {
                    continue;
                };
                let text = zeroize::Zeroizing::new(text);
                let k = match russh::keys::decode_secret_key(&text, None) {
                    Ok(k) => k,
                    Err(russh::keys::Error::KeyIsEncrypted) => unlock(&text, name, &shared).await?,
                    Err(_) => continue,
                };
                if a.key(k).await? {
                    return Ok(());
                }
            }
        }
    }
    if auto || p.auth == Auth::Password || a.left.is_empty() {
        let mut saved = (!p.password.is_empty()).then(|| p.password.clone());
        for _ in 0..3 {
            if a.can(MethodKind::Password) {
                let pw = match saved.take() {
                    Some(pw) => pw,
                    None => {
                        let f = vec![(tr("Password").to_string(), false)];
                        let ans = shared.ask(tf!("Accesso a {}", p.host), tf!("Utente {}", a.user), f, tr("Accedi"), false).await;
                        ans.and_then(|mut v| v.pop()).ok_or(tr("Accesso annullato"))?
                    }
                };
                let r = a.h.authenticate_password(a.user.clone(), pw.clone()).await.map_err(a.err())?;
                if a.note(r) {
                    return Ok(());
                }
                // Password giusta ma serve un secondo fattore: resta solo il dialogo.
                if !a.can(MethodKind::Password) && a.can(MethodKind::KeyboardInteractive) {
                    continue;
                }
                sink.note(tr("Password non accettata"));
                shared.wrong(tr("Password non accettata"));
            } else if a.can(MethodKind::KeyboardInteractive) {
                if a.interactive(&shared, &mut saved).await? {
                    return Ok(());
                }
                sink.note(tr("Accesso non riuscito"));
                shared.wrong(tr("Accesso non riuscito"));
            } else {
                break;
            }
        }
    } else if a.can(MethodKind::KeyboardInteractive) && a.interactive(&shared, &mut None).await? {
        // Chiave accettata e secondo fattore richiesto.
        return Ok(());
    }
    let left: Vec<String> = a.left.iter().map(|m| <&str>::from(m).to_string()).collect();
    Err(if left.is_empty() { tr("Il server ha rifiutato l'accesso").into() } else { tf!("Accesso rifiutato; il server accetta: {}", left.join(", ")) })
}

fn is_pem(s: &str) -> bool {
    s.contains("-----BEGIN") || s.trim_start().starts_with("PuTTY-User-Key-File")
}

/// La metà che si dà al server: scelta per sbaglio al posto dell'altra.
fn is_public(s: &str) -> bool {
    let s = s.trim_start();
    ["ssh-ed25519 ", "ssh-rsa ", "ecdsa-sha2-", "sk-ssh-", "sk-ecdsa-", "---- BEGIN SSH2 PUBLIC KEY"].iter().any(|k| s.starts_with(k))
}

async fn load_key(p: &Profile, shared: &Shared) -> Result<PrivateKey, String> {
    let text = if is_pem(&p.key) || is_public(&p.key) {
        p.key.clone()
    } else {
        let path = expand(p.key.trim());
        std::fs::read_to_string(&path).map_err(|e| match e.kind() {
            std::io::ErrorKind::NotFound => tf!("Il file della chiave non c'è: {}", path.display()),
            _ => format!("{}: {e}", path.display()),
        })?
    };
    let text = zeroize::Zeroizing::new(text);
    if is_public(&text) {
        return Err(tr("Questa è la chiave pubblica: serve quella privata, di solito il file con lo stesso nome senza .pub").into());
    }
    let pass = (!p.key_pass.is_empty()).then_some(p.key_pass.as_str());
    match russh::keys::decode_secret_key(&text, pass) {
        Ok(k) => return Ok(k),
        Err(russh::keys::Error::KeyIsEncrypted) => {}
        Err(e) if pass.is_none() && !text.contains("ncryp") => {
            return Err(tf!("Chiave non leggibile: {}", e));
        }
        Err(_) => {}
    }
    if pass.is_some() {
        shared.wrong(tr("Passphrase della chiave errata"));
    }
    unlock(&text, "", shared).await
}

async fn unlock(text: &str, name: &str, shared: &Shared) -> Result<PrivateKey, String> {
    for attempt in 0..3 {
        if attempt > 0 {
            shared.wrong(tr("Passphrase della chiave errata"));
        }
        let f = vec![(tr("Passphrase").to_string(), false)];
        let message = format!("{} {name}", tr("La chiave privata è cifrata."));
        let a = shared.ask(tr("Chiave protetta"), message.trim(), f, tr("Sblocca"), false).await;
        let pass = zeroize::Zeroizing::new(a.and_then(|mut v| v.pop()).ok_or(tr("Accesso annullato"))?);
        if let Ok(k) = russh::keys::decode_secret_key(text, Some(&pass)) {
            return Ok(k);
        }
    }
    Err(tr("Passphrase della chiave errata").into())
}

fn home() -> Option<std::path::PathBuf> {
    std::env::var_os(if cfg!(windows) { "USERPROFILE" } else { "HOME" }).map(Into::into)
}

pub(crate) fn expand(s: &str) -> std::path::PathBuf {
    match (s.strip_prefix("~/").or_else(|| s.strip_prefix("~\\")), home()) {
        (Some(r), Some(h)) => h.join(r),
        _ => s.into(),
    }
}

type AnyAgent = AgentClient<Box<dyn russh::keys::agent::client::AgentStream + Send + Unpin>>;

async fn agent() -> Option<AnyAgent> {
    #[cfg(unix)]
    return AgentClient::connect_env().await.ok().map(|a| a.dynamic());
    #[cfg(windows)]
    {
        if let Ok(a) = AgentClient::connect_named_pipe(r"\\.\pipe\openssh-ssh-agent").await {
            return Some(a.dynamic());
        }
        AgentClient::connect_pageant().await.ok().map(|a| a.dynamic())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn algorithms_follow_the_choice() {
        let p = Profile::default();
        let usual = offered(&p);
        assert!(usual.kex[0].starts_with("mlkem768x25519") && !usual.mac.iter().any(|m| m.contains("sha1")));
        assert!(!usual.key.contains(&"ssh-rsa".to_string()) && usual.zip == ["none"]);
        let mut q = p.clone();
        q.algs.cipher = vec!["aes128-cbc".into(), "aes256-gcm@openssh.com".into(), "inventato".into()];
        q.algs.key = vec!["ssh-dss".into(), "rsa-sha2-256".into()];
        q.algs.zip = vec!["zlib@openssh.com".into(), "none".into()];
        let o = offered(&q);
        assert_eq!(o.cipher, ["aes256-gcm@openssh.com", "aes128-cbc"]);
        assert_eq!(o.key, ["rsa-sha2-256", "ssh-dss"]);
        assert_eq!(o.zip, ["zlib@openssh.com", "none"]);
        // Una scelta che non ha senso non lascia senza algoritmi, né aggira il post-quantum.
        q.algs.cipher = vec!["inventato".into()];
        q.algs.kex = vec!["diffie-hellman-group1-sha1".into()];
        q.pq_only = true;
        assert_eq!(offered(&q).cipher, usual.cipher);
        assert!(offered(&q).kex.iter().all(|k| k.contains("mlkem") || k.contains("sntrup")));
        let all = known();
        for (a, b) in [(&all.cipher, &usual.cipher), (&all.kex, &usual.kex), (&all.mac, &usual.mac), (&all.key, &usual.key)] {
            assert!(b.iter().all(|n| a.contains(n)), "{a:?} {b:?}");
        }
    }

    #[test]
    fn a_folder_name_stays_a_name() {
        assert_eq!(shell_in("/a b/l'x").unwrap(), r#"cd '/a b/l'\''x' 2>/dev/null; exec "$SHELL" -l"#);
        assert!(shell_in("C:\\x").is_none() && shell_in("/a\nid").is_none());
    }
}
