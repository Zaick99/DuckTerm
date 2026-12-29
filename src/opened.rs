//! Aprire un file col suo programma. Uno di una macchina remota si scarica in una cartella
//! privata. Solo i testi riconosciuti e verificati possono tornare sul server.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, SystemTime};

use crate::files::{self, Answer, Dest, End, Move, Remote, Spot, leaf, parent};
use crate::lang::tr;
use crate::session::runtime;
use crate::term::{Shared, lock};
use crate::tf;

/// Ciò che l'interfaccia deve ancora mostrare.
pub enum News {
    Say(String, String),
    /// Era una cartella: si apre nell'esplora file di quella sessione.
    Folder(Arc<Shared>, String),
}

static NEWS: Mutex<Vec<News>> = Mutex::new(vec![]);

pub fn news() -> Vec<News> {
    std::mem::take(&mut *lock(&NEWS))
}

fn say(shared: Option<&Shared>, title: String, text: String) {
    lock(&NEWS).push(News::Say(title, text));
    if let Some(s) = shared {
        s.notify();
    }
}

fn ext(name: &str) -> String {
    name.rsplit_once('.').map(|x| x.1.to_lowercase()).unwrap_or_default()
}

/// Aprirlo vorrebbe dire eseguirlo: uno che arriva da un server si legge soltanto.
fn script(name: &str) -> bool {
    const ALL: &str = " bat cmd ps1 psm1 vbs vbe js jse wsf wsh hta reg inf sh bash zsh fish command tool csh ksh py pyw pl rb php lua tcl ahk desktop scpt applescript ";
    ALL.contains(&format!(" {} ", ext(name)))
}

/// Un programma, o qualcosa che ne installa uno: si scarica e basta.
pub fn program(name: &str) -> bool {
    const ALL: &str = " exe com scr msi msix msixbundle appx appxbundle appinstaller msp cpl lnk url pif jar dll gadget application settingcontent-ms library-ms search-ms scf chm pkg dmg app terminal webloc appimage deb rpm flatpakref run iso img vhd vhdx ";
    ALL.contains(&format!(" {} ", ext(name)))
}

fn is_text(p: &Path) -> bool {
    use std::io::Read;
    let mut b = vec![];
    let read = std::fs::File::open(p).and_then(|f| f.take(8192).read_to_end(&mut b));
    read.is_ok() && (b.starts_with(&[0xFF, 0xFE]) || b.starts_with(&[0xFE, 0xFF]) || !b.contains(&0))
}

/// Apre un file, o mostra una cartella, col programma che il sistema gli dà. Un testo che non ne ha
/// uno si apre nel blocco note.
pub fn launch(p: &Path) {
    start(p, false, None);
}

fn start(p: &Path, text: bool, shared: Option<Arc<Shared>>) {
    let p = p.to_path_buf();
    // Il sistema può metterci qualche secondo.
    std::thread::spawn(move || {
        if !run(&p, text) {
            let name = p.file_name().unwrap_or_default().to_string_lossy().into_owned();
            say(shared.as_deref(), tr("Non si apre").into(), tf!("Nessun programma di questo computer apre «{}». La copia è in:\n{}", name, p.display()));
        }
    });
}

#[cfg(windows)]
fn run(p: &Path, text: bool) -> bool {
    use std::os::windows::ffi::OsStrExt;
    use windows::Win32::System::Com::{COINIT_APARTMENTTHREADED, COINIT_DISABLE_OLE1DDE, CoInitializeEx, CoUninitialize};
    use windows::Win32::UI::Shell::{ASSOCF_INIT_IGNOREUNKNOWN, ASSOCSTR_EXECUTABLE, AssocQueryStringW, SEE_MASK_FLAG_NO_UI, SEE_MASK_NOASYNC, SHELLEXECUTEINFOW, ShellExecuteExW};
    use windows::core::PCWSTR;
    let wide = |s: &std::ffi::OsStr| s.encode_wide().chain([0]).collect::<Vec<u16>>();
    let known = p.extension().is_some_and(|e| {
        let mut dot = std::ffi::OsString::from(".");
        dot.push(e);
        let (dot, mut n) = (wide(&dot), 0);
        // SAFETY: `dot` finisce con uno zero; senza un posto dove scrivere torna solo la lunghezza.
        unsafe { AssocQueryStringW(ASSOCF_INIT_IGNOREUNKNOWN, ASSOCSTR_EXECUTABLE, PCWSTR(dot.as_ptr()), PCWSTR::null(), None, &mut n) }.is_ok() && n > 1
    });
    if text || (!known && p.is_file() && is_text(p)) {
        return std::process::Command::new(files::system("notepad.exe")).arg(p).spawn().is_ok();
    }
    let file = wide(p.as_os_str());
    let mut i = SHELLEXECUTEINFOW {
        cbSize: size_of::<SHELLEXECUTEINFOW>() as u32,
        fMask: SEE_MASK_NOASYNC | SEE_MASK_FLAG_NO_UI,
        lpFile: PCWSTR(file.as_ptr()),
        nShow: 1,
        ..Default::default()
    };
    // SAFETY: `file` vive per tutta la chiamata, e COM si chiude solo se si è aperto qui.
    unsafe {
        let com = CoInitializeEx(None, COINIT_APARTMENTTHREADED | COINIT_DISABLE_OLE1DDE).is_ok();
        let ok = ShellExecuteExW(&mut i).is_ok();
        if com {
            CoUninitialize();
        }
        ok
    }
}

#[cfg(not(windows))]
fn run(p: &Path, text: bool) -> bool {
    use std::process::{Command, Stdio};
    let go = |c: &mut Command| c.stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).status().is_ok_and(|s| s.success());
    if cfg!(target_os = "macos") {
        (!text && go(Command::new("open").arg(p))) || (p.is_file() && is_text(p) && go(Command::new("open").args(["-a", "TextEdit"]).arg(p)))
    } else if text {
        ["gnome-text-editor", "gedit", "kate", "mousepad", "xed", "kwrite", "leafpad"]
            .iter().any(|editor| go(Command::new(editor).arg(p)))
    } else {
        go(Command::new("xdg-open").arg(p))
    }
}

/// Un file remoto aperto qui.
#[derive(Clone)]
struct Open {
    key: String,
    path: String,
    file: PathBuf,
    /// Com'era sul server l'ultima volta che le due copie erano uguali.
    far: Far,
    meta: files::EditMeta,
    base: Arc<Vec<u8>>,
}

type Far = (Option<u64>, Option<u32>, bool);

#[derive(Debug, PartialEq)]
enum Check {
    Same(u64, u32),
    Changed,
    Removed,
    Unknown(String),
}

fn check(old: Far, current: Result<Option<Far>, String>) -> Check {
    match current {
        Err(e) => Check::Unknown(e),
        Ok(None) => Check::Removed,
        Ok(Some(now @ (Some(size), Some(time), false))) if old == now => Check::Same(size, time),
        Ok(Some((Some(_), Some(_), false))) if matches!(old, (Some(_), Some(_), false)) => Check::Changed,
        _ => Check::Unknown("stat: ?".into()),
    }
}

fn can_sync(key: &str, current: &str, approved_connection: bool) -> bool {
    key == current && approved_connection
}

static OPEN: Mutex<Vec<Open>> = Mutex::new(vec![]);

fn room() -> PathBuf {
    crate::store::dir().join("open")
}

/// Le copie vecchie di una settimana se ne vanno, all'avvio.
pub fn sweep() {
    std::thread::spawn(|| {
        let mut drafts = vec![];
        for d in std::fs::read_dir(room()).into_iter().flatten().flatten() {
            if let Some(path) = sweep_one(&d.path()) {
                drafts.push(path.display().to_string());
            }
        }
        if !drafts.is_empty() {
            say(None, tr("Modifiche non inviate").into(), drafts.join("\n"));
        }
    });
}

fn number() -> u64 {
    // Lontano dai numeri delle copie chieste dall'interfaccia.
    static NEXT: AtomicU64 = AtomicU64::new(1 << 40);
    NEXT.fetch_add(1, Ordering::Relaxed)
}

async fn over(m: &Move) -> End {
    loop {
        if let Some((e, _)) = m.end() {
            return e;
        }
        tokio::time::sleep(Duration::from_millis(60)).await;
    }
}

/// Apre un file della macchina all'altro capo.
pub fn remote(shared: &Arc<Shared>, path: String) {
    let shared = shared.clone();
    runtime().spawn(async move {
        let generation = shared.generation();
        let Some(r) = shared.remote() else { return };
        if let Err(e) = open(&shared, &r, generation, path).await {
            say(Some(&shared), tr("Non si apre").into(), e);
        }
    });
}

/// Una cartella nuova, che vede solo chi usa DuckTerm.
fn nest(prefix: &str) -> Result<PathBuf, String> {
    let when = SystemTime::now().duration_since(SystemTime::UNIX_EPOCH).map_or(0, |d| d.as_nanos());
    let dir = room().join(format!("{prefix}{when:x}-{}", number() & 0xFFFF));
    let mut b = std::fs::DirBuilder::new();
    #[cfg(unix)]
    std::os::unix::fs::DirBuilderExt::mode(&mut b, 0o700);
    b.recursive(true).create(&dir).map_err(|e| e.to_string())?;
    Ok(dir)
}

/// Dei file remoti copiati, portati qui perché li possano incollare anche gli altri programmi.
pub struct Stage {
    sealed: Arc<std::sync::atomic::AtomicBool>,
    dir: PathBuf,
    m: Arc<Move>,
}

/// Oltre, copiare vorrebbe dire scaricare per minuti qualcosa che forse non serve.
const HEAVY: u64 = 512 << 20;

impl Stage {
    pub fn new(shared: &Arc<Shared>, r: &Arc<Remote>, paths: &[String]) -> Option<Self> {
        let private = nest("clip-").ok()?;
        let lease = reserve(&private)?;
        let dir = private.join("data");
        std::fs::create_dir(&dir).ok()?;
        lock(&LEASES).push(lease);
        let m = files::copy(shared, number(), paths.iter().map(|p| Spot::There(r.clone(), p.clone())).collect(), Dest::Here(dir.clone()), Answer::yes());
        *lock(&m.note) = tr("pronto da incollare anche fuori da DuckTerm").into();
        let sealed = Arc::new(std::sync::atomic::AtomicBool::new(false));
        let ready = sealed.clone();
        let task = m.clone();
        let notify = Arc::downgrade(shared);
        let origin = paths.join(", ");
        runtime().spawn(async move {
            if over(&task).await == End::Done {
                let _ = tokio::task::spawn_blocking(move || {
                    let _ = std::fs::write(private.join("origin"), origin);
                    cache::seal_clip(&private);
                }).await;
            } else {
                // Gli appunti non hanno ricevuto questi percorsi.
                let _ = tokio::fs::remove_dir_all(private).await;
            }
            ready.store(true, Ordering::Release);
            if let Some(shared) = notify.upgrade() { shared.notify(); }
        });
        Some(Self { dir, m, sealed })
    }

    /// I file, appena ci sono tutti; `Some` vuoto se non arriveranno.
    pub fn ready(&self) -> Option<Vec<PathBuf>> {
        let threshold = std::env::var("DUCKTERM_CLIPBOARD_MIB").ok().and_then(|v| v.parse::<u64>().ok()).and_then(|n| n.checked_mul(1 << 20)).unwrap_or(HEAVY);
        if self.m.bytes().1 > threshold && self.m.end().is_none() {
            *lock(&self.m.note) = tr("troppo grande per gli appunti: trascinalo fuori dalla finestra").into();
            self.m.stop();
        }
        if !self.sealed.load(Ordering::Acquire) { return None; }
        let mut all: Vec<PathBuf> = match self.m.end()?.0 {
            End::Done => std::fs::read_dir(&self.dir).into_iter().flatten().flatten().map(|f| f.path()).collect(),
            _ => vec![],
        };
        all.sort();
        Some(all)
    }

    /// Si è copiato altro: quello che stava arrivando non serve più.
    pub fn stop(&self) {
        if self.m.end().is_none() {
            lock(&self.m.note).clear();
            self.m.stop();
        }
    }
}

async fn open(shared: &Arc<Shared>, r: &Arc<Remote>, generation: u64, path: String) -> Result<(), String> {
    let far = r.stamp(&path).await?.ok_or_else(|| format!("{path}: {}", tr("non esiste")))?;
    if far.2 {
        lock(&NEWS).push(News::Folder(shared.clone(), path));
        shared.notify();
        return Ok(());
    }
    let name = leaf(&path).to_string();
    let (meta, target) = r.edit_meta(&path).await?;
    let was = lock(&OPEN).iter().find(|o| o.key == r.key() && o.path == path && o.file.is_file()).cloned();
    if let Some(o) = was && o.far == far && o.meta == meta && path == target
        && r.edit_matches(&path, o.base.len() as u64, &files::digest(&o.base)).await? {
        let f = o.file;
        say(Some(shared), tr("Editor di testo → SFTP").into(), format!("{} → {path}", f.display()));
        start(&f, true, Some(shared.clone()));
        return Ok(());
    }
    let private = nest("edit-")?;
    let lease = reserve(&private).ok_or_else(|| tr("Non si apre").to_string())?;
    let dir = private.join("data");
    std::fs::create_dir(&dir).map_err(|e| e.to_string())?;
    let m = files::copy(shared, number(), vec![Spot::There(r.clone(), path.clone())], Dest::Here(dir.clone()), Answer::yes());
    *lock(&m.note) = tr("Copia").into();
    // Perché non è arrivato lo dice già la striscia della copia.
    if over(&m).await != End::Done {
        let _ = tokio::fs::remove_dir_all(&private).await;
        return Ok(());
    }
    let file = std::fs::read_dir(&dir).map_err(|e| e.to_string())?.flatten().map(|f| f.path()).next().ok_or_else(|| tf!("{}: non è arrivato", name))?;
    // Un file di sola lettura là si modifica lo stesso, e non si esegue mai.
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = std::fs::set_permissions(&file, std::fs::Permissions::from_mode(0o600));
    }
    let snap = snapshot(&file);
    let at = snap.as_ref().map(|x| x.0);
    let receipt_stamp = if at.is_none() {
        let path = file.clone();
        tokio::task::spawn_blocking(move || disk_stamp(&path)).await.ok().flatten()
    } else { at };
    remember(&private, receipt_stamp);
    let _ = std::fs::write(private.join("origin"), &path);
    let can_edit = meta.regular() && target == path && far.1.is_some() && far.0.is_some()
        && file.file_name().is_some_and(|n| n.to_string_lossy() == name.as_str())
        && snap.as_ref().is_some_and(|(v, data)| Some(v.0) == far.0 && editable(&name, data));
    let mode = if can_edit { tr("Editor di testo → SFTP") } else { tr("Sola lettura · nessun invio") };
    let number = |n: Option<u32>| n.map_or_else(|| "?".into(), |v| v.to_string());
    let permissions = meta.mode.map_or_else(|| "?".into(), |m| format!("{m:o}"));
    let link = if meta.mode.is_some_and(|m| m & 0o170000 == 0o120000) { " ↗" } else { "" };
    let details = format!("{mode}\nSFTP: {path}{link} → {target}\n{permissions} · UID {} · GID {} · mtime {}\n{}: {}", number(meta.uid), number(meta.gid), number(far.1), tr("Locale"), file.display());
    if !can_edit {
        let mut perm = file.metadata().map_err(|e| e.to_string())?.permissions();
        perm.set_readonly(true);
        std::fs::set_permissions(&file, perm).map_err(|e| e.to_string())?;
    }
    if !panel(shared, details, can_edit).await || generation != shared.generation() { return Ok(()); }
    if program(&name) {
        return Err(tf!("«{}» è un programma: è stato solo scaricato, in\n{}", name, file.display()));
    }
    // Un editor esterno può sopravvivere al watcher: proteggere la copia fino all'uscita.
    lock(&LEASES).push(lease);
    let Some((_, data)) = snap.filter(|_| can_edit) else {
        if is_text(&file) { start(&file, true, Some(shared.clone())); }
        else { launch(&dir); }
        return Ok(());
    };
    let opened = Open { key: r.key(), path, file: file.clone(), far, meta, base: Arc::new(data) };
    lock(&OPEN).push(opened.clone());
    start(&file, true, Some(shared.clone()));
    runtime().spawn(follow(Arc::downgrade(shared), Arc::downgrade(r), generation, opened, private, at));
    Ok(())
}

const MAX_EDIT: u64 = 8 << 20;
type Stamp = (u64, SystemTime, [u8; 32]);

fn editable(name: &str, data: &[u8]) -> bool {
    let known = script(name) || matches!(ext(name).as_str(), "conf" | "cfg" | "ini" | "toml" | "yaml" | "yml" | "json" | "xml" | "txt" | "md" | "env" | "properties" | "service" | "config" | "log" | "csv" | "rs" | "css" | "html")
        || matches!(name, "config" | "hosts" | "fstab" | "sshd_config" | "ssh_config" | "authorized_keys" | "Dockerfile" | "Makefile" | ".bashrc" | ".profile" | ".zshrc") || data.starts_with(b"#!");
    known && !program(name) && !data.contains(&0) && std::str::from_utf8(data).is_ok()
}

fn snapshot(p: &Path) -> Option<(Stamp, Vec<u8>)> {
    use std::io::Read;
    if !p.symlink_metadata().ok()?.is_file() { return None; }
    let f = std::fs::File::open(p).ok()?;
    let m = f.metadata().ok()?;
    if m.len() > MAX_EDIT { return None; }
    let mut bytes = vec![];
    f.take(MAX_EDIT + 1).read_to_end(&mut bytes).ok()?;
    if bytes.len() as u64 != m.len() { return None; }
    Some(((m.len(), m.modified().ok()?, files::digest(&bytes)), bytes))
}

// Le copie di sola lettura possono superare il limite dell'editor.
fn disk_stamp(p: &Path) -> Option<Stamp> {
    use sha2::{Digest, Sha256};
    use std::io::Read;
    if !p.symlink_metadata().ok()?.is_file() { return None; }
    let mut f = std::fs::File::open(p).ok()?;
    let m = f.metadata().ok()?;
    let mut hash = Sha256::new();
    let mut chunk = vec![0; 65536];
    let mut size = 0;
    loop {
        let n = f.read(&mut chunk).ok()?;
        if n == 0 { break; }
        hash.update(&chunk[..n]);
        size += n as u64;
        if size > m.len() { return None; }
    }
    (size == m.len()).then_some((size, m.modified().ok()?, hash.finalize().into()))
}

fn stamp(p: &Path) -> Option<Stamp> {
    snapshot(p).map(|x| x.0)
}

// La ricevuta sta fuori dalla cartella dei file: il nome remoto è arbitrario.
// La si aggiorna solo dopo la conferma, mai quando si rileva una modifica.
fn receipt(at: Option<Stamp>) -> Option<String> {
    let (size, time, hash) = at?;
    let ns = time.duration_since(SystemTime::UNIX_EPOCH).ok()?.as_nanos();
    Some(format!("{size}:{ns}:{hash:x?}"))
}

fn remember(dir: &Path, at: Option<Stamp>) {
    if let Some(value) = receipt(at) {
        let _ = std::fs::write(dir.join("sent"), value);
    }
}

mod cache;
use cache::{LEASES, panel, reserve, sweep_one};
#[cfg(test)]
use cache::clean;

fn pending(dir: &Path) -> bool {
    let Ok(mut entries) = std::fs::read_dir(dir.join("data")) else { return true };
    let Some(Ok(entry)) = entries.next() else { return true };
    let Some(now) = receipt(disk_stamp(&entry.path())) else { return true };
    entries.next().is_some() || !std::fs::read_to_string(dir.join("sent")).is_ok_and(|sent| sent == now)
}

fn save_as(file: &Path, to: &Path) -> std::io::Result<()> {
    if !to.is_absolute() {
        return Err(std::io::Error::other(tr("scrivi il percorso")));
    }
    let mut input = std::fs::File::open(file)?;
    let mut options = std::fs::OpenOptions::new();
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
    let mut output = options.write(true).create_new(true).open(to)?;
    std::io::copy(&mut input, &mut output)?;
    output.sync_all()
}

const LIMIT: usize = 64 * 1024;

fn difference(local: &[u8], remote: &[u8]) -> String {
    let at = local.iter().zip(remote).take(LIMIT).take_while(|(a, b)| a == b).count();
    if at == LIMIT && local.len().max(remote.len()) > LIMIT {
        return format!("0..{LIMIT} B = …");
    }
    if local == remote {
        return "=".into();
    }
    let line = local[..at].iter().filter(|&&b| b == b'\n').count() + 1;
    let excerpt = |data: &[u8]| {
        let start = data[..at].iter().rposition(|&b| b == b'\n').map_or(0, |i| i + 1).max(at.saturating_sub(40));
        let text = String::from_utf8_lossy(&data[start..data.len().min(at + 80)]);
        format!("{:?}", text.split('\n').next().unwrap_or_default())
    };
    format!("#{line} · {at} B\n{}: {}\nSFTP: {}", tr("Locale"), excerpt(local), excerpt(remote))
}

fn three(base: &[u8], local: &[u8], remote: &[u8]) -> String {
    let at = base.iter().zip(local).zip(remote).take_while(|((a,b),c)| a == b && b == c).count();
    let excerpt = |data: &[u8]| {
        let bytes = &data[at.saturating_sub(32)..data.len().min(at+96)];
        format!("{:?} ({} B)", String::from_utf8_lossy(bytes), data.len())
    };
    format!("@{at} B\n{}: {}\n{}: {}\nSFTP: {}\n{}", tr("Versione iniziale"), excerpt(base), tr("Locale"), excerpt(local), excerpt(remote), difference(local, remote))
}

async fn compare(s: &Arc<Shared>, r: &Arc<Remote>, path: &str, file: &Path, base: &[u8]) -> Result<String, String> {
    use tokio::io::AsyncReadExt;
    let (tx, rx) = tokio::sync::oneshot::channel();
    let browser = files::Browser::new(files::Machine::There(r.clone()), s.clone());
    let limit = MAX_EDIT + 1;
    browser.peek(path.into(), false, limit, move |result| {
        let _ = tx.send(result);
    });
    let files::Inside::File(remote) = rx.await.map_err(|e| e.to_string())?? else { return Err(tr("non esiste").into()) };
    let mut local = vec![];
    let f = tokio::fs::File::open(file).await.map_err(|e| e.to_string())?;
    f.take(limit).read_to_end(&mut local).await.map_err(|e| e.to_string())?;
    Ok(three(base, &local, &remote))
}

#[derive(Debug, PartialEq)]
enum Decision {
    Retry,
    Suspend,
    Stop,
}

// renew cancella le domande in coda, non quelle già mostrate. In entrambi i
// casi la risposta non vale per il nuovo collegamento, neppure se era «R».
async fn resolve(s: &Shared, generation: u64, connected: impl Fn() -> bool, question: impl Future<Output = bool>) -> Decision {
    let current = || s.generation() == generation && connected();
    let mut question = std::pin::pin!(question);
    while current() {
        tokio::select! {
            retry = &mut question => {
                if !current() {
                    break;
                }
                return if retry { Decision::Retry } else { Decision::Stop };
            }
            _ = tokio::time::sleep(Duration::from_millis(700)) => {}
        }
    }
    Decision::Suspend
}

// La domanda della sessione ha un solo pulsante di conferma. Nessuna scelta
// predefinita: Invio da solo, confronto e copia locale non inviano nulla.
async fn ask_draft(s: &Arc<Shared>, r: Option<&Arc<Remote>>, path: &str, file: &Path, base: &[u8], problem: Check) -> bool {
    let reason = match &problem {
        Check::Changed => tf!("«{}» intanto è cambiato", path),
        Check::Removed => format!("{path}: {}", tr("non esiste")),
        Check::Unknown(e) => format!("{path} · {}\n{e}", tr("Esito non verificato")),
        Check::Same(..) => return false,
    };
    let mut options = format!("R: {} · S: {} ({} · {})", tr("Riprova"), tr("Salva"), tr("Nome nuovo"), tr("Locale"));
    let remote = r.filter(|_| problem != Check::Removed);
    if remote.is_some() {
        options.push_str(&format!(" · C: {}", tr("Confronta")));
    }
    let mut extra = match remote {
        Some(r) if problem == Check::Changed => compare(s, r, path, file, base).await.unwrap_or_else(|e| e),
        _ => String::new(),
    };
    loop {
        let text = format!("{reason}\n{}: {}\n{extra}", tr("Locale"), file.display());
        let Some(answer) = s.ask(tr("Modifiche non inviate"), text, vec![(options.clone(), true)], tr("Continua"), false).await else { return false };
        match answer.first().map(|a| a.trim().to_ascii_uppercase()).as_deref() {
            Some("R") => return true,
            Some("C") => {
                if let Some(r) = remote {
                    extra = compare(s, r, path, file, base).await.unwrap_or_else(|e| e);
                }
            }
            Some("S") => {
                let Some(values) = s.ask(tr("Salva"), file.display().to_string(), vec![(tr("scrivi il percorso").into(), true)], tr("Salva"), false).await else { continue };
                let Some(name) = values.first() else { continue };
                let (from, to) = (file.to_owned(), PathBuf::from(name));
                match tokio::task::spawn_blocking(move || save_as(&from, &to)).await {
                    Ok(Ok(())) => {
                        say(Some(s), tr("Copia").into(), name.clone());
                        return false;
                    }
                    Ok(Err(e)) => extra = e.to_string(),
                    Err(e) => extra = e.to_string(),
                }
            }
            _ => {}
        }
    }
}

async fn send(s: &Arc<Shared>, r: &Arc<Remote>, generation: u64, o: &Open, now: Stamp) -> Result<(Far, Vec<u8>), Check> {
    let state = check(o.far, r.stamp(&o.path).await);
    let Check::Same(size, time) = state else { return Err(state) };
    let base = files::digest(&o.base);
    if r.edit_meta(&o.path).await.map_err(Check::Unknown)? != (o.meta, o.path.clone())
        || !r.edit_matches(&o.path, size, &base).await.map_err(Check::Unknown)? {
        return Err(Check::Changed);
    }
    let (version, data) = snapshot(&o.file).ok_or(Check::Changed)?;
    if version != now || !editable(leaf(&o.path), &data) || s.generation() != generation || s.remote().is_none_or(|current| !Arc::ptr_eq(&current, r)) {
        return Err(Check::Unknown(tf!("«{}» intanto è cambiato", o.path)));
    }
    let dest = Dest::There(r.clone(), Some(parent(&o.path).into()));
    let m = files::copy(s, number(), vec![Spot::Here(o.file.clone())], dest, Answer::checked(size, time, o.meta, base, now.2));
    match over(&m).await {
        End::Done => match r.stamp(&o.path).await {
            Ok(Some(f @ (Some(bytes), Some(_), false))) if bytes == now.0 => {
                if r.edit_meta(&o.path).await.map_err(Check::Unknown)? != (o.meta, o.path.clone())
                    || !r.edit_matches(&o.path, bytes, &now.2).await.map_err(Check::Unknown)? {
                    return Err(Check::Changed);
                }
                Ok((f, data))
            }
            Err(e) => Err(Check::Unknown(e)),
            Ok(None) => Err(Check::Removed),
            _ => Err(Check::Unknown(tf!("«{}» intanto è cambiato", o.path))),
        },
        End::Failed(e) => {
            if matches!(r.edit_matches(&o.path, size, &base).await, Ok(false)) {
                Err(Check::Changed)
            } else {
                Err(Check::Unknown(e))
            }
        }
        End::Stopped => Err(Check::Unknown(tr("Fermata").into())),
    }
}

/// Una disconnessione o un invio fallito sospendono il controllo: solo R lo riattiva.
async fn follow(
    shared: std::sync::Weak<Shared>,
    mut connection: std::sync::Weak<Remote>,
    mut approved: u64,
    mut o: Open,
    private: PathBuf,
    at: Option<Stamp>,
) {
    let (mut sent, mut last) = (at, at);
    let mut notified = false;
    loop {
        tokio::time::sleep(Duration::from_millis(700)).await;
        let path = o.file.clone();
        let now = tokio::task::spawn_blocking(move || stamp(&path)).await.ok().flatten();
        if now.is_none() && o.file.exists() && !notified {
            say(shared.upgrade().as_deref(), tr("Modifiche non inviate").into(), format!("{} · ≤ {} B", o.file.display(), MAX_EDIT));
            notified = true;
        }
        if now == sent || now != last {
            last = now;
            continue;
        }
        let Some(now) = now else { continue };
        let session = shared.upgrade();
        let generation = session.as_ref().map(|s| s.generation());
        let remote = session.as_ref().and_then(|s| s.remote()).filter(|r| r.key() == o.key);
        let (Some(s), Some(generation), Some(r)) = (&session, generation, remote) else {
            if !notified {
                say(session.as_deref(), tr("Modifiche non inviate").into(), tf!("«{}» è cambiato, ma la sessione è chiusa. Le modifiche sono in:\n{}", leaf(&o.path), o.file.display()));
                notified = true;
            }
            if session.is_none() {
                break;
            }
            connection = Default::default();
            continue;
        };
        notified = false;
        let result = if can_sync(&o.key, &r.key(), approved == generation && connection.ptr_eq(&Arc::downgrade(&r))) {
            send(s, &r, generation, &o, now).await
        } else {
            Err(Check::Unknown(tr("Connessione chiusa").into()))
        };
        match result {
            Ok((far, data)) => {
                o.far = far;
                o.base = Arc::new(data);
                sent = Some(now);
                remember(&private, sent);
                if let Some(entry) = lock(&OPEN).iter_mut().find(|entry| entry.file == o.file) {
                    entry.far = far;
                    entry.base = o.base.clone();
                }
            }
            Err(problem) => {
                connection = Default::default();
                let connected = || s.remote().is_some_and(|now| Arc::ptr_eq(&now, &r));
                let question = ask_draft(s, Some(&r), &o.path, &o.file, &o.base, problem);
                match resolve(s, generation, connected, question).await {
                    Decision::Stop => break,
                    Decision::Suspend => continue,
                    Decision::Retry => {
                        connection = Arc::downgrade(&r);
                        approved = generation;
                        last = None;
                    }
                }
            }
        }
    }
    lock(&OPEN).retain(|entry| entry.file != o.file);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_verified_unchanged_file_can_be_sent() {
        let old = (Some(4), Some(7), false);
        assert_eq!(check(old, Ok(Some(old))), Check::Same(4, 7));
        assert_eq!(check(old, Ok(Some((Some(5), Some(7), false)))), Check::Changed);
        assert_eq!(check(old, Ok(None)), Check::Removed);
        assert_eq!(check(old, Err("offline".into())), Check::Unknown("offline".into()));
        let incomplete = (Some(4), None, false);
        assert!(matches!(check(incomplete, Ok(Some(incomplete))), Check::Unknown(_)));
    }

    #[test]
    fn sweep_preserves_unsent_edits_even_if_the_watcher_never_ran() {
        let dir = std::env::temp_dir().join(format!("edit-test-{}", std::process::id()));
        std::fs::create_dir(&dir).unwrap();
        let file = dir.join("data/note");
        std::fs::create_dir(dir.join("data")).unwrap();
        std::fs::write(&file, "old").unwrap();
        let before = stamp(&file);
        remember(&dir, before);
        assert!(!pending(&dir));
        std::fs::write(&file, "new").unwrap();
        std::fs::OpenOptions::new().write(true).open(&file).unwrap().set_modified(before.unwrap().1).unwrap();
        assert_eq!(stamp(&file).unwrap().1, before.unwrap().1);
        assert!(pending(&dir), "same size and time is still a draft");
        assert!(!clean(&dir));
        assert_eq!(std::fs::read(&file).unwrap(), b"new");
        std::fs::write(&file, "draft").unwrap();
        assert!(pending(&dir));
        #[cfg(unix)]
        for path in [&file, &dir.join("data"), &dir.join("sent"), &dir] {
            std::fs::File::open(path).unwrap().set_modified(SystemTime::UNIX_EPOCH).unwrap();
        }
        assert_eq!(sweep_one(&dir), Some(dir.join("data")));
        assert_eq!(std::fs::read(&file).unwrap(), b"draft");
        std::fs::write(dir.join("sent"), "?").unwrap();
        assert!(pending(&dir));
        remember(&dir, stamp(&file));
        assert!(!pending(&dir));
        let lease = reserve(&dir).unwrap();
        assert!(!clean(&dir));
        drop(lease);
        assert!(clean(&dir));
        assert!(!dir.exists());
    }

    #[test]
    fn comparison_shows_first_difference_without_executing_either_copy() {
        let text = difference(b"a\nleft", b"a\nright");
        assert!(text.contains("2") && text.contains("left") && text.contains("right"));
        assert!(!difference(b"a\0", b"b\0").contains('\0'));
    }

    #[test]
    fn save_as_never_clobbers_an_existing_file() {
        let dir = std::env::temp_dir().join(format!("copy-test-{}", std::process::id()));
        std::fs::create_dir(&dir).unwrap();
        let (file, copy) = (dir.join("draft"), dir.join("copy"));
        std::fs::write(&file, "first").unwrap();
        save_as(&file, &copy).unwrap();
        std::fs::write(&file, "second").unwrap();
        assert!(save_as(&file, &copy).is_err());
        assert_eq!(std::fs::read(&copy).unwrap(), b"first");
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[tokio::test]
    async fn offline_draft_waits_without_a_prompt_or_a_strong_session_reference() {
        let (_, s) = crate::term::new(&Default::default(), 0, crate::schemes::pick("", true));
        let weak = Arc::downgrade(&s);
        let file = std::env::temp_dir().join(format!("draft-{}", std::process::id()));
        std::fs::write(&file, "draft").unwrap();
        let o = Open { key: "alpha".into(), path: "/note".into(), file: file.clone(), far: (Some(1), Some(2), false), meta: files::EditMeta { mode: None, uid: None, gid: None }, base: Arc::default() };
        let mut watcher = std::pin::pin!(follow(weak.clone(), Default::default(), s.generation(), o, PathBuf::new(), None));
        assert!(tokio::time::timeout(Duration::from_millis(1700), &mut watcher).await.is_err());
        let asked = s.has_ask();
        drop(s);
        std::fs::remove_file(&file).unwrap();
        assert!(!asked);
        assert!(weak.upgrade().is_none());
        assert!(lock(&NEWS).iter().any(|n| matches!(n, News::Say(_, text) if text.contains(&file.display().to_string()))));
    }

    #[tokio::test]
    async fn renew_with_a_queued_question_does_not_abandon_the_draft() {
        let (_, s) = crate::term::new(&Default::default(), 0, crate::schemes::pick("", true));
        let ask = ask_draft(&s, None, "/note", Path::new("draft"), b"", Check::Changed);
        let mut question = std::pin::pin!(resolve(&s, s.generation(), || true, ask));
        tokio::select! {
            biased;
            _ = &mut question => panic!("expected a pending question"),
            _ = tokio::task::yield_now() => {}
        }
        assert!(s.has_ask());
        s.renew();
        assert_eq!(question.await, Decision::Suspend);
    }

    #[tokio::test]
    async fn only_a_fresh_retry_after_reconnect_authorizes_the_draft() {
        let (_, s) = crate::term::new(&Default::default(), 0, crate::schemes::pick("", true));
        for expected in [Decision::Suspend, Decision::Retry] {
            let ask = ask_draft(&s, None, "/note", Path::new("draft"), b"", Check::Changed);
            let mut question = std::pin::pin!(resolve(&s, s.generation(), || true, ask));
            tokio::select! {
                biased;
                _ = &mut question => panic!("expected a pending question"),
                _ = tokio::task::yield_now() => {}
            }
            let shown = s.next_ask().unwrap();
            if expected == Decision::Suspend {
                s.renew();
            }
            shown.reply.send(Some(vec!["R".into()])).unwrap();
            assert_eq!(question.await, expected);
        }
    }

    #[test]
    fn retry_is_explicit_and_never_switches_server() {
        assert!(!can_sync("alpha", "alpha", false));
        assert!(!can_sync("alpha", "beta", true));
        assert!(can_sync("alpha", "alpha", true));
    }

    #[test]
    fn clipboard_cleanup_skips_modified_trees() {
        let dir = std::env::temp_dir().join(format!("clip-test-{}", std::process::id()));
        let data = dir.join("data");
        std::fs::create_dir_all(data.join("folder")).unwrap();
        let file = data.join("folder/note");
        std::fs::write(&file,b"one").unwrap();
        cache::seal_clip(&dir);
        std::fs::write(&file,b"two").unwrap();
        assert!(!clean(&dir));
        assert_eq!(std::fs::read(&file).unwrap(),b"two");
        cache::seal_clip(&dir);
        assert!(clean(&dir));
    }

    #[test]
    fn read_only_large_files_still_have_receipts() {
        let file = std::env::temp_dir().join(format!("large-edit-{}",std::process::id()));
        std::fs::File::create(&file).unwrap().set_len(MAX_EDIT + 1).unwrap();
        assert!(snapshot(&file).is_none());
        assert_eq!(disk_stamp(&file).unwrap().0,MAX_EDIT + 1);
        std::fs::remove_file(file).unwrap();
    }

    #[test]
    fn edit_policy_and_three_versions() {
        assert!(editable("app.conf", b"setting=1") && editable("run.sh", b"exit"));
        assert!(!editable("x.xyz", b"abc") && !editable("app.conf", b"a\0x"));
        let diff = three(b"old", b"new", b"alt");
        for value in ["old", "new", "alt"] { assert!(diff.contains(value)); }
    }

    #[test]
    fn what_comes_from_a_server_is_never_run() {
        assert!(script("Deploy.SH") && script("a.b.py") && !script("sh") && !script("nginx.conf") && !script("note.txt"));
        assert!(program("setup.EXE") && program("x.lnk") && !program("exe") && !program("relazione.docx"));
    }
}
