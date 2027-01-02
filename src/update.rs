//! Gli aggiornamenti: si guarda l'ultima release su GitHub, si scarica il file di questo sistema,
//! se ne controlla l'impronta e lo si prepara accanto al programma. Il cambio vero è una
//! rinomina, fatta uscendo o riavviando: una sessione aperta non viene mai interrotta da sola.

use crate::lang::tr;
use crate::tf;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, Instant};

use eframe::egui;
use sha2::{Digest, Sha256};

pub const PAGE: &str = "https://github.com/Zaick99/DuckTerm/releases/latest";
const EVERY: Duration = Duration::from_secs(24 * 3600);
/// Senza rete, come aprendo l'app in galleria, si riprova prima di domani.
const AGAIN: Duration = Duration::from_secs(15 * 60);
/// Nessun pacchetto ci si avvicina: oltre, non è uno dei nostri.
const LIMIT: u64 = 200 * 1024 * 1024;
/// Le chiavi pubbliche di chi firma le release, una per riga. Un file vuoto blocca gli aggiornamenti.
const SIGNERS: &str = include_str!("../assets/signers.pub");
/// Lo scopo scritto nella firma (`ssh-keygen -Y sign -n duckterm`): una fatta per altro non vale.
const PURPOSE: &str = "duckterm";

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Debug)]
pub struct Version(u32, u32, u32);

impl Version {
    pub fn parse(s: &str) -> Option<Self> {
        let mut n = s.strip_prefix('v').unwrap_or(s).split('.').map(|p| if p.len() < 7 && p.bytes().all(|b| b.is_ascii_digit()) { p.parse().ok() } else { None });
        let v = Version(n.next()??, n.next()??, n.next()??);
        n.next().is_none().then_some(v)
    }
}

impl std::fmt::Display for Version {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}.{}.{}", self.0, self.1, self.2)
    }
}

/// Come è installato questo DuckTerm, e quindi come si cambia.
#[derive(Clone, PartialEq, Debug)]
pub enum How {
    /// Un eseguibile solo, in una cartella in cui si può scrivere.
    File(PathBuf),
    /// L'applicazione di macOS.
    Bundle(PathBuf),
    /// Il pacchetto Debian: lo cambia dpkg, con la password di amministratore.
    /// Con l\'impronta che deve avere il pacchetto.
    Deb(String),
    /// L'APK di Android, che installa il sistema. Vero se lo si è chiesto: prima si dice solo che c'è,
    /// perché sul telefono lo scaricamento può costare.
    Phone(bool),
    /// Non si può da qui, e perché.
    ByHand(&'static str),
}

#[derive(Clone, PartialEq, Debug, Default)]
pub enum State {
    #[default]
    Idle,
    Checking,
    Latest,
    /// C'è, e si scarica quando lo si chiede.
    Offer(Version),
    Downloading(Version),
    /// La sta mettendo il sistema, che può chiedere conferma.
    #[cfg_attr(not(target_os = "android"), allow(dead_code))]
    Installing(Version),
    /// Il pacchetto di sistema è già al suo posto: lo usa chi riapre.
    Installed(Version),
    /// Pronto: il file da mettere al posto di quello in uso.
    Ready(Version, How, PathBuf),
    ByHand(Version, &'static str),
    Failed(String),
}

/// Da dove arrivano le versioni.
struct Source {
    /// Rimanda alla pagina dell'ultima release, che finisce col suo tag.
    latest: String,
    files: String,
    https: bool,
    signers: String,
    /// Una versione che qui non è partita: non si riprende da sola.
    skip: Option<Version>,
}

fn source() -> Source {
    // Solo nelle build di prova: in quelle pubblicate l'indirizzo non si cambia.
    #[cfg(debug_assertions)]
    if let Ok(u) = std::env::var("DUCKTERM_UPDATE_URL") {
        return Source { latest: format!("{u}/latest"), files: u, https: false, signers: std::env::var("DUCKTERM_UPDATE_KEY").unwrap_or(SIGNERS.into()), skip: None };
    }
    Source {
        // Non da api.github.com: lì bastano 60 richieste l'ora da tutta la rete di casa, e poi risponde 403.
        latest: PAGE.into(),
        files: "https://github.com/Zaick99/DuckTerm/releases/download".into(),
        https: true,
        signers: SIGNERS.into(),
        skip: None,
    }
}

/// Il percorso del programma, letto all'avvio: dopo il cambio il sistema indica il file vecchio.
fn exe() -> Option<&'static PathBuf> {
    static EXE: OnceLock<Option<PathBuf>> = OnceLock::new();
    EXE.get_or_init(|| std::env::current_exe().and_then(|e| e.canonicalize()).ok()).as_ref()
}

fn writable(dir: &Path) -> bool {
    let probe = dir.join(format!(".duckterm-{}", std::process::id()));
    let ok = std::fs::File::create(&probe).is_ok();
    let _ = std::fs::remove_file(probe);
    ok
}

fn how() -> How {
    if cfg!(target_os = "android") {
        return How::Phone(false);
    }
    if cfg!(handheld) {
        return How::ByHand(tr("Sul telefono si installa dalla pagina di download"));
    }
    let Some(exe) = exe() else { return How::ByHand(tr("Non si trova il file del programma")) };
    if cfg!(target_os = "macos") {
        let Some(app) = exe.ancestors().find(|p| p.extension().is_some_and(|e| e == "app")) else {
            return How::ByHand(tr("DuckTerm non è dentro la sua applicazione"));
        };
        if app.starts_with("/Volumes") || app.to_string_lossy().contains("/AppTranslocation/") {
            return How::ByHand(tr("Sposta DuckTerm nella cartella Applicazioni e riaprilo"));
        }
        return match app.parent().is_some_and(writable) {
            true => How::Bundle(app.into()),
            false => How::ByHand(tr("Non si può scrivere nella cartella di DuckTerm")),
        };
    }
    if cfg!(target_os = "linux") && run("dpkg-query", &["-S".as_ref(), exe.as_os_str()]).is_ok() {
        return How::Deb(String::new());
    }
    match exe.parent().is_some_and(writable) {
        true => How::File(exe.clone()),
        false => How::ByHand(tr("Non si può scrivere nella cartella di DuckTerm")),
    }
}

fn asset(v: Version, how: &How) -> Option<String> {
    let arch = std::env::consts::ARCH;
    Some(match how {
        How::Bundle(_) => format!("DuckTerm-{v}-macos.dmg"),
        How::Deb(_) => format!("DuckTerm-{v}-linux-{}.deb", if arch == "aarch64" { "arm64" } else { "amd64" }),
        How::File(_) if cfg!(windows) => if arch == "aarch64" { "DuckTerm-arm64.exe" } else { "DuckTerm.exe" }.into(),
        How::File(_) => format!("DuckTerm-{v}-linux-{arch}.tar.gz"),
        How::Phone(_) => format!("DuckTerm-{v}-android.apk"),
        How::ByHand(_) => return None,
    })
}

fn run(program: &str, args: &[&std::ffi::OsStr]) -> Result<String, String> {
    let out = std::process::Command::new(program).args(args).stdin(std::process::Stdio::null()).output().map_err(|e| format!("{program}: {e}"))?;
    if out.status.success() {
        Ok(String::from_utf8_lossy(&out.stdout).into_owned())
    } else {
        let e = String::from_utf8_lossy(&out.stderr);
        Err(format!("{program}: {}", e.trim().lines().last().unwrap_or(tr("non riuscito"))))
    }
}

fn agent(https: bool) -> ureq::Agent {
    use ureq::tls::{RootCerts, TlsConfig};
    // Con le autorità del sistema funziona anche dietro il proxy di un'azienda.
    #[cfg(not(handheld))]
    let roots = RootCerts::PlatformVerifier;
    #[cfg(handheld)]
    let roots = RootCerts::WebPki;
    // Per scaricare un file pubblico, di cui si controlla l'impronta, lo scambio classico basta;
    // l'altro motore vorrebbe CMake e NASM su ogni sistema.
    #[allow(deprecated)]
    let crypto = Arc::new(rustls::crypto::ring::default_provider());
    let tls = TlsConfig::builder().root_certs(roots).unversioned_rustls_crypto_provider(crypto).build();
    ureq::Agent::config_builder()
        .https_only(https)
        .user_agent("DuckTerm")
        .timeout_connect(Some(Duration::from_secs(20)))
        .timeout_global(Some(Duration::from_secs(1800)))
        .tls_config(tls)
        .build()
        .new_agent()
}

fn text(a: &ureq::Agent, url: &str) -> Result<String, String> {
    a.get(url).call().map_err(|e| e.to_string())?.body_mut().with_config().limit(1024 * 1024).read_to_string().map_err(|e| e.to_string())
}

/// L'impronta attesa per un file, dall'elenco pubblicato insieme alla release.
fn expected(sums: &str, name: &str) -> Option<String> {
    sums.lines().find_map(|l| {
        let (hash, file) = l.split_once(char::is_whitespace)?;
        let hex = hash.len() == 64 && hash.bytes().all(|b| b.is_ascii_hexdigit());
        (hex && file.trim_start_matches([' ', '*']) == name).then(|| hash.to_lowercase())
    })
}

/// L'elenco delle impronte vale solo se l'ha firmato chi ha la chiave, che su GitHub non c'è: chi si
/// prendesse l'account non potrebbe far installare niente. I nomi dei file dicono la versione, e così
/// un elenco vero ma vecchio non passa per nuovo.
fn signed(sums: &str, sig: &str, signers: &str, v: Version) -> Result<(), String> {
    use russh::keys::ssh_key::{PublicKey, SshSig};
    let good = SshSig::from_pem(sig.trim()).is_ok_and(|s| signers.lines().filter_map(|l| PublicKey::from_openssh(l.trim()).ok()).any(|k| k.verify(PURPOSE, sums.as_bytes(), &s).is_ok()));
    if !good {
        return Err(tr("la firma della versione nuova non è valida: non la installo").into());
    }
    let mine = format!("DuckTerm-{v}-");
    // Solo i quattro file Windows hanno un nome fisso. Anche le righe binarie
    // di sha256sum (con '*') devono riferirsi alla stessa versione.
    let mut names = sums.lines()
        .filter_map(|l| l.split_whitespace().nth(1))
        .map(|n| n.trim_start_matches('*'))
        .filter(|n| !matches!(*n, "DuckTerm.exe" | "DuckTerm-arm64.exe" | "DuckTerm-Setup.exe" | "DuckTerm-Setup-arm64.exe"))
        .peekable();
    if names.peek().is_some() && names.all(|n| n.starts_with(&mine)) { Ok(()) } else { Err(tr("la firma è di un'altra versione: non la installo").into()) }
}

fn download(a: &ureq::Agent, url: &str, to: &Path, want: &str) -> Result<(), String> {
    let part = to.with_extension(format!("part{}", std::process::id()));
    let go = || -> Result<(), String> {
        let mut r = a.get(url).call().map_err(|e| e.to_string())?;
        let mut from = r.body_mut().as_reader().take(LIMIT);
        let mut file = std::fs::File::create(&part).map_err(|e| e.to_string())?;
        let (mut hash, mut buf) = (Sha256::new(), vec![0u8; 64 * 1024]);
        loop {
            let n = from.read(&mut buf).map_err(|e| e.to_string())?;
            if n == 0 {
                break;
            }
            hash.update(&buf[..n]);
            file.write_all(&buf[..n]).map_err(|e| e.to_string())?;
        }
        file.sync_all().map_err(|e| e.to_string())?;
        let got: String = hash.finalize().iter().map(|b| format!("{b:02x}")).collect();
        if got != want {
            return Err(tr("l'impronta del file scaricato non corrisponde: non lo installo").into());
        }
        std::fs::rename(&part, to).map_err(|e| e.to_string())
    };
    let r = go();
    let _ = std::fs::remove_file(&part);
    r
}

/// Il nuovo programma deve partire e dire la versione promessa, prima di prendere il posto di questo.
fn speaks(program: &Path, v: Version) -> Result<(), String> {
    let said = run(&program.to_string_lossy(), &["-V".as_ref()])?;
    if said.trim() == format!("DuckTerm {v}") { Ok(()) } else { Err(tr("il file scaricato non è la versione attesa").into()) }
}

/// Mette la versione nuova accanto a quella in uso, sullo stesso disco: resterà solo da rinominare.
fn prepare(v: Version, how: &How, got: &Path) -> Result<PathBuf, String> {
    let err = |e: std::io::Error| e.to_string();
    match how {
        How::File(exe) => {
            let next = exe.with_file_name(if cfg!(windows) { "DuckTerm.new.exe" } else { ".DuckTerm.new" });
            if cfg!(windows) {
                std::fs::copy(got, &next).map_err(err)?;
            } else {
                let dir = got.with_extension("d");
                std::fs::create_dir_all(&dir).map_err(err)?;
                let member = format!("DuckTerm-{v}/bin/DuckTerm");
                run("tar", &["-xzf".as_ref(), got.as_os_str(), "-C".as_ref(), dir.as_os_str(), member.as_ref()])?;
                let r = std::fs::copy(dir.join(&member), &next).map_err(err);
                let _ = std::fs::remove_dir_all(&dir);
                r?;
                speaks(&next, v)?;
            }
            let _ = std::fs::remove_file(got);
            Ok(next)
        }
        How::Bundle(app) => {
            let next = app.with_file_name(".DuckTerm-nuovo.app");
            if next.exists() {
                std::fs::remove_dir_all(&next).map_err(err)?;
            }
            let mount = got.with_extension("mnt");
            std::fs::create_dir_all(&mount).map_err(err)?;
            run("hdiutil", &["attach".as_ref(), "-nobrowse".as_ref(), "-readonly".as_ref(), "-mountpoint".as_ref(), mount.as_os_str(), got.as_os_str()])?;
            let copied = run("ditto", &[mount.join("DuckTerm.app").as_os_str(), next.as_os_str()]);
            let _ = run("hdiutil", &["detach".as_ref(), "-force".as_ref(), mount.as_os_str()]);
            copied?;
            run("codesign", &["--verify".as_ref(), "--deep".as_ref(), next.as_os_str()])?;
            speaks(&next.join("Contents/MacOS/DuckTerm"), v)?;
            let _ = std::fs::remove_file(got);
            Ok(next)
        }
        How::Deb(_) | How::Phone(_) | How::ByHand(_) => Ok(got.into()),
    }
}

const INSTALL: &str = r#"set -e; umask 077; d=$(mktemp -d); trap 'rm -rf "$d"' EXIT; cp -- "$1" "$d/p.deb"; echo "$2  $d/p.deb" | sha256sum -c --quiet - >&2; dpkg -i "$d/p.deb""#;

/// Mette la versione nuova al posto di questa. Se qualcosa va storto torna quella di prima; se riesce dà
/// dove la si è messa da parte, finché la nuova non ha dimostrato di partire.
pub fn apply(how: &How, next: &Path) -> Result<Option<PathBuf>, String> {
    let swap = |target: &Path, old: &Path| -> Result<(), String> {
        std::fs::rename(target, old).map_err(|e| e.to_string())?;
        std::fs::rename(next, target).map_err(|e| {
            let _ = std::fs::rename(old, target);
            e.to_string()
        })
    };
    match how {
        // Windows non sovrascrive un programma aperto, ma lo lascia rinominare.
        How::File(exe) if cfg!(windows) => {
            let old = exe.with_file_name(format!("DuckTerm.old-{}.exe", std::process::id()));
            swap(exe, &old).map(|()| Some(old))
        }
        How::File(exe) => {
            if !next.exists() {
                return Err(tf!("{}: non esiste", next.display()));
            }
            let old = exe.with_file_name(".DuckTerm.before");
            let _ = std::fs::remove_file(&old);
            // Un secondo nome per lo stesso file: il programma al suo posto non manca nemmeno per un istante.
            std::fs::hard_link(exe, &old).or_else(|_| std::fs::copy(exe, &old).map(drop)).map_err(|e| e.to_string())?;
            std::fs::rename(next, exe).map_err(|e| {
                let _ = std::fs::remove_file(&old);
                e.to_string()
            })?;
            Ok(Some(old))
        }
        How::Bundle(app) => {
            let old = app.with_file_name(format!(".DuckTerm-vecchio-{}.app", std::process::id()));
            swap(app, &old).map(|()| Some(old))
        }
        // Il pacchetto sta in una cartella dell'utente, e chiunque giri come lui può scambiarlo: chi
        // installa ne fa una copia sua e controlla quella.
        How::Deb(sum) => run("pkexec", &["/bin/sh".as_ref(), "-c".as_ref(), INSTALL.as_ref(), "duckterm".as_ref(), next.as_os_str(), sum.as_ref()]).map(|_| None),
        // Lo fa il sistema, da `Updater::install`: uscendo non c'è niente da sostituire.
        How::Phone(_) => Err(String::new()),
        How::ByHand(why) => Err((*why).into()),
    }
}

/// Rimette la versione messa da parte da `apply`.
fn undo(how: &How, old: &Path) -> Result<(), String> {
    let (How::File(target) | How::Bundle(target)) = how else { return Err(String::new()) };
    // Windows e le cartelle non si sovrascrivono: quella che non parte si toglie di mezzo.
    let bad = target.with_file_name(format!(".DuckTerm-non-parte-{}", std::process::id()));
    std::fs::rename(target, &bad).map_err(|e| e.to_string())?;
    if let Err(e) = std::fs::rename(old, target) {
        let _ = std::fs::rename(&bad, target);
        return Err(e.to_string());
    }
    let _ = if bad.is_dir() { std::fs::remove_dir_all(bad) } else { std::fs::remove_file(bad) };
    Ok(())
}

/// Apre il programma. Se finisce subito con un errore non è partito.
fn launch(how: &How) -> Result<(), String> {
    const TRIAL: Duration = Duration::from_secs(3);
    let program = match how {
        // Si guarda com'è finito `open`: dice lui se l'app si è aperta.
        How::Bundle(app) => return run("open", &["-n".as_ref(), app.as_os_str()]).map(drop),
        How::File(e) => e.as_path(),
        _ => exe().ok_or("?")?,
    };
    let mut child = std::process::Command::new(program).spawn().map_err(|e| e.to_string())?;
    let since = Instant::now();
    while since.elapsed() < TRIAL {
        match child.try_wait() {
            Ok(Some(end)) if !end.success() => return Err(end.to_string()),
            Ok(None) => std::thread::sleep(Duration::from_millis(50)),
            _ => break,
        }
    }
    Ok(())
}

pub fn restart(how: &How) {
    let _ = launch(how);
}

const LAST: &str = "update.json";

/// Com'è andato l'ultimo aggiornamento, per chi si apre dopo.
fn write_last(dir: &Path, to: Version, error: Option<&str>, old: Option<&Path>) {
    let v = serde_json::json!({ "to": to.to_string(), "error": error, "old": old });
    let _ = crate::vault::write_atomic(&dir.join(LAST), v.to_string().as_bytes());
}

const HELD: &str = "update.held";

/// La versione che su questo computer non è partita.
fn held(dir: &Path) -> Option<Version> {
    Version::parse(std::fs::read_to_string(dir.join(HELD)).ok()?.trim())
}

/// Un'altra finestra l'ha già messa al suo posto.
fn already(dir: &Path, v: Version) -> bool {
    let raw = std::fs::read(dir.join(LAST)).unwrap_or_default();
    let last: serde_json::Value = serde_json::from_slice(&raw).unwrap_or_default();
    last["error"].is_null() && last["to"].as_str().and_then(Version::parse) == Some(v)
}

/// Uscendo: installa, e con `again` riapre. Se la nuova finisce subito con un errore torna quella di prima,
/// che lo dirà e non la riprenderà da sola.
pub fn finish(dir: &Path, v: Version, how: &How, next: &Path, again: bool) {
    let done = {
        // Due finestre che si chiudono insieme: la seconda non deve coprire la copia di prima.
        let turn = std::fs::File::create(dir.join("update.lock")).ok();
        let _turn = turn.as_ref().map(std::fs::File::lock);
        if already(dir, v) {
            Ok(None)
        } else {
            let done = apply(how, next);
            write_last(dir, v, done.as_ref().err().map(String::as_str), done.as_ref().ok().and_then(Option::as_deref));
            done
        }
    };
    if !again {
        return;
    }
    let Err(e) = launch(how) else { return };
    if let Ok(Some(old)) = done
        && undo(how, &old).is_ok()
    {
        let _ = crate::vault::write_atomic(&dir.join(HELD), v.to_string().as_bytes());
        write_last(dir, v, Some(&tf!("la versione nuova non è partita ({}), e ho rimesso quella di prima", e)), None);
        restart(how);
    }
}

/// Ciò che resta dell'ultimo aggiornamento.
#[derive(Debug, PartialEq)]
enum Last {
    Nothing,
    /// Questa è la nuova; la vecchia sta lì.
    New(Option<PathBuf>),
    Failed(String),
}

fn read_last(dir: &Path, mine: Version) -> Last {
    let Ok(raw) = std::fs::read(dir.join(LAST)) else { return Last::Nothing };
    let v: serde_json::Value = serde_json::from_slice(&raw).unwrap_or_default();
    let Some(to) = v["to"].as_str().and_then(Version::parse) else { return Last::Nothing };
    if to == mine {
        return Last::New(v["old"].as_str().map(PathBuf::from));
    }
    let _ = std::fs::remove_file(dir.join(LAST));
    // Intanto se n'è messa una ancora più nuova: di quella non importa più.
    if mine > to {
        return Last::Nothing;
    }
    let why = v["error"].as_str().filter(|e| !e.is_empty()).unwrap_or(tr("si è aperta ancora la versione di prima"));
    Last::Failed(tf!("DuckTerm {} non è installato: {}. Stai usando la {}; le connessioni e la cassaforte sono come prima. Puoi riprovare da Impostazioni › Aggiornamenti.", to, why, mine))
}

fn look(from: &Source, how: How, mine: Version, dir: &Path, tell: &dyn Fn(State)) -> Result<State, String> {
    use ureq::ResponseExt;
    let a = agent(from.https);
    let page = a.head(&from.latest).call().map_err(|e| e.to_string())?;
    let v = page.get_uri().path().rsplit_once("/tag/").and_then(|(_, tag)| Version::parse(tag)).ok_or(tr("risposta di GitHub non riconosciuta"))?;
    if v <= mine {
        return Ok(State::Latest);
    }
    if from.skip == Some(v) {
        return Ok(State::Offer(v));
    }
    let name = match (&how, asset(v, &how)) {
        (How::Phone(false), _) => return Ok(State::Offer(v)),
        (How::ByHand(why), _) => return Ok(State::ByHand(v, why)),
        (_, Some(n)) => n,
        _ => return Ok(State::Latest),
    };
    tell(State::Downloading(v));
    let base = format!("{}/v{v}", from.files);
    let sums = text(&a, &format!("{base}/SHA256SUMS.txt"))?;
    let sig = match a.get(format!("{base}/SHA256SUMS.txt.sig")).call() {
        Err(ureq::Error::StatusCode(404)) => return Err(tf!("DuckTerm {} c'è, ma non è ancora firmato: si installa quando lo sarà", v)),
        Err(e) => return Err(e.to_string()),
        Ok(mut r) => r.body_mut().with_config().limit(64 * 1024).read_to_string().map_err(|e| e.to_string())?,
    };
    signed(&sums, &sig, &from.signers, v)?;
    let want = expected(&sums, &name).ok_or(tr("manca l'impronta del file"))?;
    std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    let got = dir.join(&name);
    download(&a, &format!("{base}/{name}"), &got, &want)?;
    let next = prepare(v, &how, &got)?;
    let how = if let How::Deb(_) = how { How::Deb(want) } else { how };
    Ok(State::Ready(v, how, next))
}

#[derive(Default)]
pub struct Updater {
    state: Arc<Mutex<State>>,
    last: Option<Instant>,
    /// Chiesto a mano: se non riesce va detto, invece di riprovare domani.
    asked: bool,
    /// Perché l'ultimo aggiornamento non c'è.
    report: Option<String>,
    /// La versione di prima, da togliere quando questa ha dimostrato di funzionare.
    before: Option<(Instant, Option<PathBuf>)>,
    held: Option<Version>,
}

impl Updater {
    pub fn new() -> Self {
        // Riuscendo, l'installazione chiude l'app prima che possa togliere il file: lo si fa riaprendo.
        #[cfg(target_os = "android")]
        let _ = std::fs::remove_dir_all(crate::store::dir().join("update"));
        let mut new = Self::default();
        match Version::parse(env!("CARGO_PKG_VERSION")).map_or(Last::Nothing, |v| read_last(crate::store::dir(), v)) {
            Last::Nothing => {}
            Last::New(old) => new.before = Some((Instant::now(), old)),
            Last::Failed(e) => new.report = Some(e),
        }
        new.held = held(crate::store::dir());
        let kept = new.before.as_ref().and_then(|b| b.1.clone());
        // Si legge adesso, finché il file è quello da cui si è partiti.
        if let Some(dir) = exe().and_then(|e| e.parent()).filter(|_| cfg!(windows)) {
            for f in std::fs::read_dir(dir).into_iter().flatten().flatten() {
                if f.file_name().to_string_lossy().starts_with("DuckTerm.old-") && Some(f.path()) != kept {
                    let _ = std::fs::remove_file(f.path());
                }
            }
        }
        new
    }

    /// L'altra volta non è partita: si installa solo chiedendolo, e provandola.
    pub fn on_trial(&self, v: Version) -> bool {
        self.held == Some(v)
    }

    /// Una volta sola.
    pub fn report(&mut self) -> Option<String> {
        self.report.take()
    }

    /// Aperta da un po' senza guai: la versione di prima non serve più.
    pub fn trust(&mut self, ctx: &egui::Context) {
        const WELL: Duration = Duration::from_secs(20);
        let Some((since, _)) = &self.before else { return };
        if let Some(left) = WELL.checked_sub(since.elapsed()).filter(|l| !l.is_zero()) {
            return ctx.request_repaint_after(left);
        }
        if let Some((_, Some(old))) = self.before.take() {
            let _ = if old.is_dir() { std::fs::remove_dir_all(old) } else { std::fs::remove_file(old) };
        }
        for n in [LAST, HELD] {
            let _ = std::fs::remove_file(crate::store::dir().join(n));
        }
        self.held = None;
    }

    pub fn state(&self) -> State {
        self.state.lock().unwrap_or_else(|e| e.into_inner()).clone()
    }

    /// Un controllo al giorno, il primo all'avvio; se non riesce si riprova dopo un po'.
    pub fn tick(&mut self, ctx: &egui::Context) {
        let every = if matches!(self.state(), State::Failed(_)) { AGAIN } else { EVERY };
        let left = self.last.map_or(Duration::ZERO, |t| every.saturating_sub(t.elapsed()));
        if left.is_zero() {
            self.check(ctx);
        }
        ctx.request_repaint_after(if left.is_zero() { every } else { left });
    }

    pub fn check(&mut self, ctx: &egui::Context) {
        self.start(ctx, how);
    }

    /// Scarica adesso la versione che c'è.
    pub fn fetch(&mut self, ctx: &egui::Context) {
        self.asked = true;
        self.start(ctx, if cfg!(target_os = "android") { || How::Phone(true) } else { how });
    }

    fn teller(&self, ctx: &egui::Context) -> impl Fn(State) + Send + 'static {
        let (state, ctx) = (self.state.clone(), ctx.clone());
        move |s: State| {
            *state.lock().unwrap_or_else(|e| e.into_inner()) = s;
            ctx.request_repaint();
        }
    }

    /// Consegna al sistema l'APK pronto.
    #[cfg(target_os = "android")]
    pub fn install(&mut self, ctx: &egui::Context) {
        let State::Ready(v, How::Phone(_), next) = self.state() else { return };
        let tell = self.teller(ctx);
        tell(State::Installing(v));
        let work = move || {
            let end = crate::handset::install(&next);
            // Qui si arriva solo se è rimasta questa versione.
            let _ = std::fs::remove_file(&next);
            tell(match end {
                Ok(()) => State::Offer(v),
                Err(e) => State::Failed(e),
            });
        };
        let _ = std::thread::Builder::new().name("installazione".into()).spawn(work);
    }

    /// Perché non è riuscito ciò che si era chiesto a mano; una volta sola.
    pub fn refused(&mut self) -> Option<String> {
        match self.state() {
            State::Failed(e) if std::mem::take(&mut self.asked) => Some(e),
            State::Offer(_) | State::Latest => {
                self.asked = false;
                None
            }
            _ => None,
        }
    }

    fn start(&mut self, ctx: &egui::Context, how: fn() -> How) {
        if matches!(self.state(), State::Checking | State::Downloading(_) | State::Installing(_) | State::Installed(_) | State::Ready(..)) {
            return;
        }
        self.last = Some(Instant::now());
        let tell = self.teller(ctx);
        tell(State::Checking);
        let skip = self.held.filter(|_| !self.asked);
        let work = move || {
            let mine = Version::parse(env!("CARGO_PKG_VERSION")).expect("versione del pacchetto");
            let dir = crate::store::dir().join("update");
            tell(look(&Source { skip, ..source() }, how(), mine, &dir, &tell).unwrap_or_else(State::Failed));
        };
        let _ = std::thread::Builder::new().name("aggiornamenti".into()).spawn(work);
    }

    pub fn installed(&self, v: Version) {
        *self.state.lock().unwrap_or_else(|e| e.into_inner()) = State::Installed(v);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Come risponde github.com: la pagina dell'ultima release rimanda a quella del suo tag.
    const TO_TAG: &[u8] = b"HTTP/1.1 302 Found\r\nLocation: /releases/tag/v9.0.0\r\nContent-Length: 0\r\nConnection: close\r\n\r\n";

    #[test]
    fn versions() {
        let v = |s: &str| Version::parse(s);
        assert!(v("v0.10.0") > v("0.9.9"));
        assert_eq!(v("v1.2.3").unwrap().to_string(), "1.2.3");
        for bad in ["", "1.2", "1.2.3.4", "1.2.x", "v1.2.3-rc1", "../../x", "1.2.+3"] {
            assert_eq!(v(bad), None, "{bad}");
        }
    }

    #[test]
    fn sums() {
        let h = "AB".repeat(32);
        let list = format!("{h}  DuckTerm.exe\n{h} *DuckTerm-arm64.exe\ncorta  altro\n");
        assert_eq!(expected(&list, "DuckTerm.exe"), Some(h.to_lowercase()));
        assert!(expected(&list, "DuckTerm-arm64.exe").is_some());
        assert_eq!(expected(&list, "altro"), None);
        assert_eq!(expected(&list, "Term.exe"), None);
    }

    /// Una firma fatta davvero con `ssh-keygen`; la chiave privata è stata buttata.
    #[test]
    fn signatures_made_by_ssh_keygen() {
        use russh::keys::ssh_key::{PublicKey, SshSig};
        let key = PublicKey::from_openssh("ssh-ed25519 AAAAC3NzaC1lZDI1NTE5AAAAIL1TOhH5eE/YzB51RdkR1gNG5P6Xf9BAFlk2Ff4lNoC6 prova").unwrap();
        let sig = SshSig::from_pem("-----BEGIN SSH SIGNATURE-----\nU1NIU0lHAAAAAQAAADMAAAALc3NoLWVkMjU1MTkAAAAgvVM6Efl4T9jMHnVF2RHWA0bk/p\nd/0EAWWTYV/iU2gLoAAAAIZHVja3Rlcm0AAAAAAAAABnNoYTUxMgAAAFMAAAALc3NoLWVk\nMjU1MTkAAABAEXRKLpKiffQf8e8JxiQFbnjFIn389RgB1FQ768fX8fVE52visaKYCSYe6R\nxklXhLJP1L8mcfmS8FI+TIX3jGDA==\n-----END SSH SIGNATURE-----").unwrap();
        let other = SshSig::from_pem("-----BEGIN SSH SIGNATURE-----\nU1NIU0lHAAAAAQAAADMAAAALc3NoLWVkMjU1MTkAAAAgvVM6Efl4T9jMHnVF2RHWA0bk/p\nd/0EAWWTYV/iU2gLoAAAAFYWx0cm8AAAAAAAAABnNoYTUxMgAAAFMAAAALc3NoLWVkMjU1\nMTkAAABA/E7dbqmE5gzIr6u6Vz0o5i3YUifkGJeZuEGUn77t10VKVUxKEvLfY1BuHsWq4L\nPhzdNQp5qZWcWMHsJw4w4bCg==\n-----END SSH SIGNATURE-----").unwrap();
        assert!(key.verify(PURPOSE, b"prova\n", &sig).is_ok());
        assert!(key.verify(PURPOSE, b"prova!\n", &sig).is_err());
        assert!(key.verify(PURPOSE, b"prova\n", &other).is_err());
    }

    fn signer(seed: u8) -> (String, impl Fn(&str) -> String) {
        use russh::keys::ssh_key::{HashAlg, LineEnding, PrivateKey, private::Ed25519Keypair};
        let k = PrivateKey::from(Ed25519Keypair::from_seed(&[seed; 32]));
        (k.public_key().to_openssh().unwrap(), move |m: &str| k.sign(PURPOSE, HashAlg::Sha512, m.as_bytes()).unwrap().to_pem(LineEnding::LF).unwrap())
    }

    #[test]
    fn only_the_owner_signs_and_only_this_version() {
        let ((mine, sign), (_, thief)) = (signer(1), signer(2));
        let v = Version(1, 2, 3);
        let list = format!("{0}  DuckTerm-1.2.3-macos.dmg\n{0}  DuckTerm.exe\n{0}  DuckTerm-arm64.exe\n", "ab".repeat(32));
        let two = format!("{}\n{mine}\n", signer(3).0);
        assert_eq!(signed(&list, &sign(&list), &mine, v), Ok(()));
        assert_eq!(signed(&list, &sign(&list), &two, v), Ok(()));
        assert!(signed(&list, &thief(&list), &mine, v).is_err());
        assert!(signed(&list.replace("ab", "cd"), &sign(&list), &mine, v).is_err());
        assert!(signed(&list, "", &mine, v).is_err());
        // Una release vecchia, firmata davvero, spacciata per nuova.
        assert!(signed(&list, &sign(&list), &mine, Version(1, 2, 4)).is_err());
        let mixed = format!("{list}{} *DuckTerm-1.2.2-android.apk\n", "ab".repeat(32));
        assert!(signed(&mixed, &sign(&mixed), &mine, v).is_err());
        let bare = format!("{}  DuckTerm.exe\n", "ab".repeat(32));
        assert!(signed(&bare, &sign(&bare), &mine, v).is_err());
    }

    /// Sul telefono prima si dice che c'è; si scarica solo chiedendolo, e con gli stessi controlli.
    #[test]
    fn a_phone_downloads_only_when_asked() {
        let dir = std::env::temp_dir().join(format!("duck-phone-{}", std::process::id()));
        let (key, sign) = signer(9);
        let name = "DuckTerm-9.0.0-android.apk";
        let serve = |sums: String, sig: String| {
            let l = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
            let at = format!("http://{}", l.local_addr().unwrap());
            let seen = Arc::new(Mutex::new(Vec::<String>::new()));
            let log = seen.clone();
            std::thread::spawn(move || {
                for mut c in l.incoming().flatten() {
                    let mut buf = [0u8; 4096];
                    let n = c.read(&mut buf).unwrap_or(0);
                    let path = String::from_utf8_lossy(&buf[..n]).split(' ').nth(1).unwrap_or_default().to_string();
                    if path == "/latest" {
                        let _ = c.write_all(TO_TAG);
                        log.lock().unwrap().push(path);
                        continue;
                    }
                    let out = match path.rsplit('/').next().unwrap() {
                        "SHA256SUMS.txt" => sums.clone(),
                        "SHA256SUMS.txt.sig" => sig.clone(),
                        _ => "apk".to_string(),
                    };
                    log.lock().unwrap().push(path);
                    let _ = write!(c, "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{out}", out.len());
                }
            });
            (Source { latest: format!("{at}/latest"), files: at, https: false, signers: key.clone(), skip: None }, seen)
        };
        let hash: String = Sha256::digest(b"apk").iter().map(|b| format!("{b:02x}")).collect();
        let old = Version(0, 1, 0);
        let good = format!("{hash}  {name}\n");
        let (from, seen) = serve(good.clone(), sign(&good));
        assert_eq!(look(&from, How::Phone(false), old, &dir, &|_| {}), Ok(State::Offer(Version(9, 0, 0))));
        assert_eq!(*seen.lock().unwrap(), ["/latest", "/releases/tag/v9.0.0"], "non si scarica niente da soli");
        let Ok(State::Ready(_, How::Phone(true), apk)) = look(&from, How::Phone(true), old, &dir, &|_| {}) else { panic!("non pronto") };
        assert_eq!(std::fs::read(&apk).unwrap(), b"apk");
        // Quella che non è partita si propone soltanto, su ogni sistema.
        let shy = Source { skip: Some(Version(9, 0, 0)), latest: from.latest.clone(), files: from.files.clone(), https: false, signers: key.clone() };
        let file = How::File("/x/DuckTerm".into());
        assert_eq!(look(&shy, file, old, &dir, &|_| {}), Ok(State::Offer(Version(9, 0, 0))));
        assert!(apply(&How::Phone(true), &apk).is_err(), "uscendo non si tocca");
        std::fs::remove_file(&apk).unwrap();
        // Firmato bene ma con un altro contenuto, e giusto ma firmato da un altro: niente resta sul telefono.
        let other = format!("{}  {name}\n", "0".repeat(64));
        for (sums, sig) in [(other.clone(), sign(&other)), (good.clone(), signer(8).1(&good))] {
            assert!(look(&serve(sums, sig).0, How::Phone(true), old, &dir, &|_| {}).is_err());
            assert!(!apk.exists());
        }
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[cfg(unix)]
    #[test]
    fn a_version_that_does_not_start_gives_way_to_the_one_before() {
        use std::os::unix::fs::PermissionsExt;
        let d = std::env::temp_dir().join(format!("duck-finish-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        let (exe, next, ran) = (d.join("DuckTerm"), d.join(".DuckTerm.new"), d.join("ran"));
        let script = |to: &Path, body: &str| {
            std::fs::write(to, format!("#!/bin/sh\n{body}\n")).unwrap();
            std::fs::set_permissions(to, std::fs::Permissions::from_mode(0o755)).unwrap();
        };
        let old = format!("echo old >> '{}'", ran.display());
        let (mine, v, how) = (Version(1, 0, 0), Version(2, 0, 0), How::File(exe.clone()));
        let says = |what: &str| matches!(read_last(&d, mine), Last::Failed(e) if e.contains("2.0.0") && e.contains(what));
        script(&exe, &old);
        // Non parte: torna quella di prima, che si riapre e lo sa.
        script(&next, "exit 3");
        finish(&d, v, &how, &next, true);
        assert!(std::fs::read_to_string(&exe).unwrap().contains(&old) && ran.exists());
        assert!(says("3"));
        assert_eq!(read_last(&d, mine), Last::Nothing, "si dice una volta sola");
        assert_eq!(held(&d), Some(v), "e non si riprende da sola");
        // Chi intanto ne ha messa una più nuova a mano non ne sente parlare.
        write_last(&d, v, Some("x"), None);
        assert_eq!(read_last(&d, Version(3, 0, 0)), Last::Nothing);
        // Non si riesce a metterla al suo posto: resta quella di prima, e si riapre lo stesso.
        std::fs::remove_file(&ran).unwrap();
        finish(&d, v, &how, &d.join("non c'è"), true);
        assert!(std::fs::read_to_string(&exe).unwrap().contains(&old) && ran.exists() && says(""));
        assert!(!d.join(".DuckTerm.before").exists());
        // Riuscita, senza riaprire: la vecchia aspetta che la nuova si apra.
        script(&next, "exit 0");
        finish(&d, v, &how, &next, false);
        let Last::New(Some(kept)) = read_last(&d, v) else { panic!("non segnata") };
        assert!(std::fs::read_to_string(kept).unwrap().contains(&old));
        assert!(!std::fs::read_to_string(&exe).unwrap().contains(&old));
        // Una seconda finestra che si chiude dopo non copre la copia di prima, nemmeno col file riscaricato.
        script(&next, "exit 0");
        finish(&d, v, &how, &next, false);
        let Last::New(Some(kept)) = read_last(&d, v) else { panic!("persa") };
        assert!(std::fs::read_to_string(kept).unwrap().contains(&old));
        std::fs::remove_dir_all(d).unwrap();
    }

    /// Lo stesso comando che gira da amministratore, con un `dpkg` finto.
    #[cfg(target_os = "linux")]
    #[test]
    fn a_swapped_package_is_not_installed() {
        use std::os::unix::fs::PermissionsExt;
        let dir = std::env::temp_dir().join(format!("duck-deb-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("dpkg"), format!("#!/bin/sh\ncp \"$2\" {}/fatto\n", dir.display())).unwrap();
        std::fs::set_permissions(dir.join("dpkg"), std::fs::Permissions::from_mode(0o755)).unwrap();
        let deb = dir.join("a.deb");
        let sum: String = Sha256::digest(b"buono").iter().map(|b| format!("{b:02x}")).collect();
        let path = format!("{}:{}", dir.display(), std::env::var("PATH").unwrap());
        for (what, ok) in [("cattivo", false), ("buono", true)] {
            std::fs::write(&deb, what).unwrap();
            let r = std::process::Command::new("/bin/sh").args(["-c", INSTALL, "duckterm"]).arg(&deb).arg(&sum).env("PATH", &path).output().unwrap();
            assert_eq!((r.status.success(), dir.join("fatto").exists()), (ok, ok), "{r:?}");
        }
        std::fs::remove_dir_all(dir).unwrap();
    }

    /// Un giro completo su un server finto: scarica, controlla, prepara e sostituisce.
    #[cfg(target_os = "linux")]
    #[test]
    fn whole_round() {
        use std::os::unix::fs::PermissionsExt;
        let dir = std::env::temp_dir().join(format!("duck-update-{}", std::process::id()));
        let tree = dir.join("DuckTerm-9.0.0/bin");
        std::fs::create_dir_all(&tree).unwrap();
        std::fs::write(tree.join("DuckTerm"), "#!/bin/sh\necho DuckTerm 9.0.0\n").unwrap();
        std::fs::set_permissions(tree.join("DuckTerm"), std::fs::Permissions::from_mode(0o755)).unwrap();
        let tar = dir.join("a.tar.gz");
        run("tar", &["-C".as_ref(), dir.as_os_str(), "-czf".as_ref(), tar.as_os_str(), "DuckTerm-9.0.0".as_ref()]).unwrap();
        let body = std::fs::read(&tar).unwrap();
        let good: String = Sha256::digest(&body).iter().map(|b| format!("{b:02x}")).collect();
        let name = format!("DuckTerm-9.0.0-linux-{}.tar.gz", std::env::consts::ARCH);
        let (key, sign) = signer(7);
        let serve = |hash: String, sig: Option<String>| {
            let l = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
            let at = format!("http://{}", l.local_addr().unwrap());
            let (body, name, key) = (body.clone(), name.clone(), key.clone());
            std::thread::spawn(move || {
                for mut c in l.incoming().flatten() {
                    let mut buf = [0u8; 4096];
                    let n = c.read(&mut buf).unwrap_or(0);
                    let ask = String::from_utf8_lossy(&buf[..n]).into_owned();
                    if ask.contains("/SHA256SUMS.txt.sig ") && sig.is_none() {
                        let _ = c.write_all(b"HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\nConnection: close\r\n\r\n");
                        continue;
                    }
                    if ask.contains(" /latest ") {
                        let _ = c.write_all(TO_TAG);
                        continue;
                    }
                    let out = if ask.contains("/v9.0.0/SHA256SUMS.txt ") {
                        format!("{hash}  {name}\n").into_bytes()
                    } else if ask.contains("/SHA256SUMS.txt.sig ") {
                        sig.clone().unwrap().into_bytes()
                    } else {
                        body.clone()
                    };
                    let _ = write!(c, "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n", out.len());
                    let _ = c.write_all(&out);
                }
            });
            Source { latest: format!("{at}/latest"), files: at, https: false, signers: key, skip: None }
        };
        let ok = |hash: &str| Some(sign(&format!("{hash}  {name}\n")));
        let exe = dir.join("DuckTerm");
        std::fs::write(&exe, "vecchio").unwrap();
        let how = How::File(exe.clone());
        let old = Version(0, 1, 0);
        let bad = look(&serve("0".repeat(64), ok(&"0".repeat(64))), how.clone(), old, &dir.join("d"), &|_| {});
        assert!(bad.unwrap_err().contains("impronta"));
        assert_eq!(std::fs::read(&exe).unwrap(), b"vecchio");
        let none = look(&serve(good.clone(), None), how.clone(), old, &dir.join("d"), &|_| {});
        assert!(none.unwrap_err().contains("firmato"));
        let fake = look(&serve(good.clone(), Some(signer(8).1(&format!("{good}  {name}\n")))), how.clone(), old, &dir.join("d"), &|_| {});
        assert!(fake.unwrap_err().contains("firma"));
        let mut untrusted = serve(good.clone(), ok(&good));
        untrusted.signers = " \n".into();
        let blocked = dir.join("blocked");
        assert!(look(&untrusted, how.clone(), old, &blocked, &|_| {}).is_err());
        assert!(!blocked.exists());
        let from = serve(good.clone(), ok(&good));
        assert_eq!(look(&from, how.clone(), Version(9, 0, 0), &dir.join("d"), &|_| {}), Ok(State::Latest));
        let Ok(State::Ready(v, how, next)) = look(&from, how, old, &dir.join("d"), &|_| {}) else { panic!("non pronto") };
        assert_eq!(v, Version(9, 0, 0));
        assert_eq!(std::fs::read(&exe).unwrap(), b"vecchio", "prima dell'uscita non si tocca");
        apply(&how, &next).unwrap();
        speaks(&exe, v).unwrap();
        std::fs::remove_dir_all(dir).unwrap();
    }
}
