//! SSH su `russh`: salti, autenticazione, impronte, porte inoltrate.
//!
//! Lo scambio di chiavi post-quantum è sempre proposto per primo; con `pq_only` è l'unico.

use crate::lang::tr;
use crate::tf;
use std::borrow::Cow;
use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use russh::client::{self, AuthResult, ChannelOpenHandle, Handle, KeyboardInteractiveAuthResponse as Kbd};
use russh::keys::{Algorithm, HashAlg, PrivateKey, PrivateKeyWithHashAlg, PublicKeyOrCertificate, agent::AgentIdentity, agent::client::AgentClient};
use russh::{Channel, ChannelMsg, ChannelOpenFailure, ChannelWriteHalf, Disconnect, MethodKind, MethodSet, Preferred};
use russh::{cipher, kex, mac};
use tokio::io::{AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt, copy_bidirectional};
use tokio::net::{TcpListener, TcpStream};
use tokio::sync::mpsc::UnboundedReceiver;

use super::{Stop, stopped, Script, closed_early, dial};
use crate::files::Remote;
use crate::model::{Auth, Forward, ForwardKind, Profile};
use crate::store::{self, HostCheck};
use crate::term::{Cmd, Kex, Shared, Sink, Status};

type Remotes = Arc<Mutex<HashMap<u32, (String, u16)>>>;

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

fn preferred(p: &Profile) -> Preferred {
    let mut k = PQ.to_vec();
    if !p.pq_only {
        k.extend(CLASSIC);
        if p.legacy {
            k.extend(OLD);
        }
    }
    k.extend(EXT);
    let mut d = Preferred { kex: Cow::Owned(k), ..Preferred::DEFAULT };
    // Zlib prima dell'autenticazione è superficie d'attacco e su reti moderne rallenta.
    d.compression = Cow::Borrowed(&[russh::compression::NONE]);
    if p.legacy {
        d.cipher.to_mut().extend([cipher::AES_256_CBC, cipher::AES_192_CBC, cipher::AES_128_CBC, cipher::TRIPLE_DES_CBC]);
        d.mac.to_mut().extend([mac::HMAC_SHA1_ETM, mac::HMAC_SHA1]);
    } else {
        // `ssh-rsa` firma con SHA-1: solo per gli apparati vecchi.
        d.key.to_mut().retain(|a| *a != Algorithm::Rsa { hash: None });
    }
    d
}

pub(crate) struct Client {
    host: String,
    port: u16,
    shared: Arc<Shared>,
    /// Solo l'ultimo salto mostra il suo scambio di chiavi nella barra di stato.
    target: bool,
    remotes: Remotes,
    /// Il server può usare le chiavi dell'agente, finché dura la sessione.
    agent: bool,
}

impl client::Handler for Client {
    type Error = russh::Error;

    async fn check_server_key(&mut self, key: &PublicKeyOrCertificate) -> Result<bool, Self::Error> {
        let PublicKeyOrCertificate::PublicKey { key, .. } = key else { return Ok(false) };
        let print = key.fingerprint(HashAlg::Sha256).to_string();
        let kind = key.algorithm().to_string();
        let at = format!("{}:{}", self.host, self.port);
        let (title, text, ok, danger) = match store::check_host(&self.host, self.port, &print)? {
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
        let to = self.remotes.lock().unwrap_or_else(|e| e.into_inner()).get(&port).cloned();
        // Nessun inoltro richiesto su questa porta: il server non decide da sé dove collegarsi.
        let Some((host, port)) = to else {
            reply.reject(ChannelOpenFailure::AdministrativelyProhibited).await;
            return Ok(());
        };
        tokio::spawn(async move {
            match dial(&host, port).await {
                Ok(mut s) => {
                    reply.accept().await;
                    let _ = copy_bidirectional(&mut s, &mut channel.into_stream()).await;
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
            tr("Il server non offre uno scambio di chiavi post-quantum e questa connessione lo pretende").into()
        }
        russh::Error::NoCommonAlgo { kind, theirs, .. } if !p.legacy => {
            tf!("Nessun algoritmo in comune ({}); il server offre {}. Per un apparato vecchio attiva «Algoritmi obsoleti»", format!("{:?}", kind), theirs.join(", "))
        }
        russh::Error::UnknownKey => tr("Chiave dell'host non accettata").into(),
        russh::Error::IO(e) => format!("SSH: {}", super::fault(&e)),
        e => format!("SSH: {e}"),
    }
}

pub async fn run(p: Profile, chain: Vec<Profile>, sink: &mut Sink, mut rx: UnboundedReceiver<Cmd>, mut stop: Stop) -> Result<(), String> {
    let hops: Vec<Profile> = chain.into_iter().chain([p.clone()]).collect();
    let shared = sink.shared.clone();
    let remotes = Remotes::default();
    let (note_tx, mut notes) = tokio::sync::mpsc::unbounded_channel::<String>();

    // Le maniglie dei salti vanno tenute vive: chiuderne una chiude tutto ciò che ci passa.
    let mut handles: Vec<Handle<Client>> = tokio::select! {
        h = connect(&hops, sink, &remotes) => h?,
        _ = closed_early(&mut rx) => return Ok(()),
    };
    let handle = handles.pop().expect("almeno la destinazione");
    let ch = handle.channel_open_session().await.map_err(|e| explain(e, &p))?;
    let s = shared.size();
    ch.request_pty(false, "xterm-256color", s.num_cols.into(), s.num_lines.into(), 0, 0, &[]).await.map_err(|e| explain(e, &p))?;
    if p.agent {
        ch.agent_forward(false).await.map_err(|e| explain(e, &p))?;
    }
    ch.request_shell(false).await.map_err(|e| explain(e, &p))?;
    shared.set_status(Status::Open);

    let handle = Arc::new(handle);
    let remote = Arc::new(Remote::new(handle.clone(), crate::store::machine(&p.user, &p.host, p.port)));
    shared.set_remote(Some(remote.clone()));
    let mut tasks = tokio::task::JoinSet::new();
    tasks.spawn(async move { remote.sweep().await });
    for f in p.forwards.iter().cloned() {
        match f.kind {
            ForwardKind::Remote => {
                // Registrata prima della richiesta: il server può usarla appena risponde.
                let key = u32::from(f.port);
                remotes.lock().unwrap_or_else(|e| e.into_inner()).insert(key, (f.target.clone(), f.target_port));
                match handle.tcpip_forward(f.bind.clone(), key).await {
                    Ok(_) => sink.note(&tf!("Inoltro remoto: {}:{} → {}:{}", f.bind, f.port, f.target, f.target_port)),
                    Err(_) => sink.note(&tf!("Il server ha rifiutato l'inoltro remoto della porta {}", f.port)),
                }
            }
            _ => drop(tasks.spawn(listen(f, handle.clone(), note_tx.clone()))),
        }
    }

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
    let end = loop {
        tokio::select! {
            m = rd.wait() => match m {
                Some(ChannelMsg::Data { data } | ChannelMsg::ExtendedData { data, .. }) => {
                    sink.feed(&data);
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
            _ = writer.join_next() => break Ok(()),
            _ = stopped(&mut stop) => break Ok(()),
        }
    };
    writer.abort_all();
    tasks.abort_all();
    let _ = tokio::time::timeout(Duration::from_secs(2), handle.disconnect(Disconnect::ByApplication, "", "")).await;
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

async fn connect(hops: &[Profile], sink: &mut Sink, remotes: &Remotes) -> Result<Vec<Handle<Client>>, String> {
    let mut handles: Vec<Handle<Client>> = vec![];
    for (i, p) in hops.iter().enumerate() {
        let via = if i > 0 { tf!(" passando da {}", hops[i - 1].host) } else { String::new() };
        sink.note(&tf!("Connessione a {}:{}{}", p.host, p.port, via));
        let mut config = client::Config::default();
        config.client_id = russh::SshId::Standard(concat!("SSH-2.0-DuckTerm_", env!("CARGO_PKG_VERSION")).into());
        config.preferred = preferred(p);
        config.keepalive_interval = (p.keepalive > 0).then(|| Duration::from_secs(p.keepalive.into()));
        config.nodelay = true;
        let config = Arc::new(config);
        let client = Client {
            host: p.host.trim().into(),
            port: p.port,
            shared: sink.shared.clone(),
            target: i + 1 == hops.len(),
            agent: p.agent && i + 1 == hops.len(),
            remotes: if i + 1 == hops.len() { remotes.clone() } else { Remotes::default() },
        };
        let mut h = match handles.last() {
            None => handshake(config, dial(&p.host, p.port).await?, client).await,
            Some(prev) => {
                let ch = prev
                    .channel_open_direct_tcpip(p.host.trim(), p.port.into(), "127.0.0.1", 0)
                    .await
                    .map_err(|e| tf!("{} non raggiunge {}:{}: {}", hops[i - 1].host, p.host, p.port, e))?;
                handshake(config, ch.into_stream(), client).await
            }
        }
        .map_err(|e| explain(e, p))?;
        let r = authenticate(&mut h, p, sink).await;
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

async fn authenticate(h: &mut Handle<Client>, p: &Profile, sink: &mut Sink) -> Result<(), String> {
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
        } else if auto {
            for k in default_keys() {
                if a.can(MethodKind::PublicKey) && a.key(k).await? {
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
    let mut pass = (!p.key_pass.is_empty()).then(|| p.key_pass.clone());
    for _ in 0..3 {
        match russh::keys::decode_secret_key(&text, pass.as_deref()) {
            Ok(k) => return Ok(k),
            Err(russh::keys::Error::KeyIsEncrypted) => {}
            Err(e) if pass.is_none() && !text.contains("ncryp") => return Err(tf!("Chiave non leggibile: {}", e)),
            Err(_) => {}
        }
        if pass.is_some() {
            shared.wrong(tr("Passphrase della chiave errata"));
        }
        let f = vec![(tr("Passphrase").to_string(), false)];
        let a = shared.ask(tr("Chiave protetta"), tr("La chiave privata è cifrata."), f, tr("Sblocca"), false).await;
        pass = Some(a.and_then(|mut v| v.pop()).ok_or(tr("Accesso annullato"))?);
    }
    Err(tr("Passphrase della chiave errata").into())
}

fn home() -> Option<std::path::PathBuf> {
    std::env::var_os(if cfg!(windows) { "USERPROFILE" } else { "HOME" }).map(Into::into)
}

fn expand(s: &str) -> std::path::PathBuf {
    match (s.strip_prefix("~/").or_else(|| s.strip_prefix("~\\")), home()) {
        (Some(r), Some(h)) => h.join(r),
        _ => s.into(),
    }
}

/// Le chiavi abituali di OpenSSH, solo se non sono protette da passphrase.
fn default_keys() -> Vec<PrivateKey> {
    let Some(h) = home() else { return vec![] };
    ["id_ed25519", "id_ecdsa", "id_rsa"]
        .iter()
        .filter_map(|n| std::fs::read_to_string(h.join(".ssh").join(n)).ok())
        .filter_map(|t| russh::keys::decode_secret_key(&zeroize::Zeroizing::new(t), None).ok())
        .collect()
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

async fn listen(f: Forward, h: Arc<Handle<Client>>, notes: tokio::sync::mpsc::UnboundedSender<String>) {
    let l = match TcpListener::bind((f.bind.as_str(), f.port)).await {
        Ok(l) => l,
        Err(e) => {
            let _ = notes.send(tf!("Porta {}:{} non disponibile: {}", f.bind, f.port, e));
            return;
        }
    };
    let what = match f.kind {
        ForwardKind::Dynamic => tr("proxy SOCKS5").into(),
        _ => format!("{}:{}", f.target, f.target_port),
    };
    let _ = notes.send(tf!("Inoltro: {}:{} → {}", f.bind, f.port, what));
    while let Ok((mut s, from)) = l.accept().await {
        let (h, f) = (h.clone(), f.clone());
        tokio::spawn(async move {
            let _ = s.set_nodelay(true);
            let (host, port) = match f.kind {
                ForwardKind::Dynamic => match socks(&mut s).await {
                    Ok(t) => t,
                    Err(_) => return,
                },
                _ => (f.target, f.target_port),
            };
            let ch = h.channel_open_direct_tcpip(host, port.into(), from.ip().to_string(), from.port().into()).await;
            if f.kind == ForwardKind::Dynamic {
                let code = if ch.is_ok() { 0 } else { 5 };
                if s.write_all(&[5, code, 0, 1, 0, 0, 0, 0, 0, 0]).await.is_err() {
                    return;
                }
            }
            if let Ok(ch) = ch {
                let _ = copy_bidirectional(&mut s, &mut ch.into_stream()).await;
            }
        });
    }
}

/// SOCKS5 (RFC 1928), solo CONNECT senza autenticazione. I nomi li risolve il server SSH.
async fn socks(s: &mut TcpStream) -> std::io::Result<(String, u16)> {
    let bad = || std::io::Error::from(std::io::ErrorKind::InvalidData);
    if s.read_u8().await? != 5 {
        return Err(bad());
    }
    let mut methods = vec![0; s.read_u8().await?.into()];
    s.read_exact(&mut methods).await?;
    if !methods.contains(&0) {
        s.write_all(&[5, 0xff]).await?;
        return Err(bad());
    }
    s.write_all(&[5, 0]).await?;
    let mut head = [0; 4];
    s.read_exact(&mut head).await?;
    if head[..2] != [5, 1] {
        s.write_all(&[5, 7, 0, 1, 0, 0, 0, 0, 0, 0]).await?;
        return Err(bad());
    }
    let host = match head[3] {
        1 => std::net::Ipv4Addr::from(s.read_u32().await?).to_string(),
        4 => std::net::Ipv6Addr::from(s.read_u128().await?).to_string(),
        3 => {
            let mut name = vec![0; s.read_u8().await?.into()];
            s.read_exact(&mut name).await?;
            String::from_utf8(name).map_err(|_| bad())?
        }
        _ => return Err(bad()),
    };
    Ok((host, s.read_u16().await?))
}
