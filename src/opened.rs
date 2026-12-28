//! Aprire un file col suo programma. Uno di una macchina remota si scarica in una cartella
//! privata, e a ogni salvataggio torna da solo dov'era.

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
        (!text && go(Command::new("open").arg(p))) || (p.is_file() && is_text(p) && go(Command::new("open").arg("-t").arg(p)))
    } else {
        go(Command::new("xdg-open").arg(p))
    }
}

/// Un file remoto aperto qui.
struct Open {
    key: String,
    path: String,
    file: PathBuf,
    /// Com'era sul server l'ultima volta che le due copie erano uguali.
    far: Far,
}

type Far = (Option<u64>, Option<u32>, bool);

static OPEN: Mutex<Vec<Open>> = Mutex::new(vec![]);

fn room() -> PathBuf {
    crate::store::dir().join("open")
}

/// Le copie vecchie di una settimana se ne vanno, all'avvio.
pub fn sweep() {
    std::thread::spawn(|| {
        for d in std::fs::read_dir(room()).into_iter().flatten().flatten() {
            let fresh = |p: &Path| p.metadata().and_then(|m| m.modified()).is_ok_and(|t| t.elapsed().map_or(true, |e| e < Duration::from_secs(7 * 86_400)));
            let inside = std::fs::read_dir(d.path()).into_iter().flatten().flatten().any(|f| fresh(&f.path()));
            if !inside && !fresh(&d.path()) {
                let _ = std::fs::remove_dir_all(d.path());
            }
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
        let Some(r) = shared.remote() else { return };
        if let Err(e) = open(&shared, &r, path).await {
            say(Some(&shared), tr("Non si apre").into(), e);
        }
    });
}

/// Una cartella nuova, che vede solo chi usa DuckTerm.
fn nest() -> Result<PathBuf, String> {
    let when = SystemTime::now().duration_since(SystemTime::UNIX_EPOCH).map_or(0, |d| d.as_nanos());
    let dir = room().join(format!("{when:x}-{}", number() & 0xFFFF));
    let mut b = std::fs::DirBuilder::new();
    #[cfg(unix)]
    std::os::unix::fs::DirBuilderExt::mode(&mut b, 0o700);
    b.recursive(true).create(&dir).map_err(|e| e.to_string())?;
    Ok(dir)
}

/// Dei file remoti copiati, portati qui perché li possano incollare anche gli altri programmi.
pub struct Stage {
    dir: PathBuf,
    m: Arc<Move>,
}

/// Oltre, copiare vorrebbe dire scaricare per minuti qualcosa che forse non serve.
const HEAVY: u64 = 512 << 20;

impl Stage {
    pub fn new(shared: &Arc<Shared>, r: &Arc<Remote>, paths: &[String]) -> Option<Self> {
        let dir = nest().ok()?;
        let m = files::copy(shared, number(), paths.iter().map(|p| Spot::There(r.clone(), p.clone())).collect(), Dest::Here(dir.clone()), Answer::yes());
        *lock(&m.note) = tr("pronto da incollare anche fuori da DuckTerm").into();
        Some(Self { dir, m })
    }

    /// I file, appena ci sono tutti; `Some` vuoto se non arriveranno.
    pub fn ready(&self) -> Option<Vec<PathBuf>> {
        if self.m.bytes().1 > HEAVY && self.m.end().is_none() {
            *lock(&self.m.note) = tr("troppo grande per gli appunti: trascinalo fuori dalla finestra").into();
            self.m.stop();
        }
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

async fn open(shared: &Arc<Shared>, r: &Arc<Remote>, path: String) -> Result<(), String> {
    let far = r.stamp(&path).await?;
    if far.2 {
        lock(&NEWS).push(News::Folder(shared.clone(), path));
        shared.notify();
        return Ok(());
    }
    let name = leaf(&path).to_string();
    let text = script(&name);
    let was = lock(&OPEN).iter().find(|o| o.key == r.key() && o.path == path && o.far == far && o.file.is_file()).map(|o| o.file.clone());
    if let Some(f) = was {
        start(&f, text, Some(shared.clone()));
        return Ok(());
    }
    let dir = nest()?;
    let m = files::copy(shared, number(), vec![Spot::There(r.clone(), path.clone())], Dest::Here(dir.clone()), Answer::yes());
    *lock(&m.note) = tr("aperto: se lo salvi torna sul server").into();
    // Perché non è arrivato lo dice già la striscia della copia.
    if over(&m).await != End::Done {
        let _ = tokio::fs::remove_dir_all(&dir).await;
        return Ok(());
    }
    let file = std::fs::read_dir(&dir).map_err(|e| e.to_string())?.flatten().map(|f| f.path()).next().ok_or_else(|| tf!("{}: non è arrivato", name))?;
    // Un file di sola lettura là si modifica lo stesso, e non si esegue mai.
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = std::fs::set_permissions(&file, std::fs::Permissions::from_mode(0o600));
    }
    if program(&name) {
        return Err(tf!("«{}» è un programma: è stato solo scaricato, in\n{}", name, file.display()));
    }
    lock(&OPEN).push(Open { key: r.key(), path: path.clone(), file: file.clone(), far });
    let at = stamp(&file);
    start(&file, text, Some(shared.clone()));
    // Un nome che qui non è ammesso è stato cambiato: tornerebbe con quello sbagliato.
    if file.file_name().is_some_and(|n| n.to_string_lossy() == name.as_str()) {
        runtime().spawn(follow(Arc::downgrade(shared), path, file, far, at));
    }
    Ok(())
}

fn stamp(p: &Path) -> Option<(u64, SystemTime)> {
    let m = p.metadata().ok()?;
    Some((m.len(), m.modified().ok()?))
}

/// Finché l'app è aperta, ogni salvataggio torna sul server. Se intanto là il file è cambiato, si chiede.
async fn follow(shared: std::sync::Weak<Shared>, path: String, file: PathBuf, mut far: Far, at: Option<(u64, SystemTime)>) {
    let (mut sent, mut last) = (at, at);
    let mut told = false;
    loop {
        tokio::time::sleep(Duration::from_millis(700)).await;
        let now = stamp(&file);
        // Un programma può scrivere a pezzi, o sostituire il file: si aspetta che stia fermo.
        if now.is_none() || now == sent || now != last {
            last = now.or(last);
            continue;
        }
        let lost = || say(None, tr("Modifiche non inviate").into(), tf!("«{}» è cambiato, ma la sessione è chiusa. Le modifiche sono in:\n{}", leaf(&path), file.display()));
        let Some(s) = shared.upgrade() else { return lost() };
        let Some(r) = s.remote() else {
            // Ricollegandosi partono da sole.
            if !told {
                told = true;
                lost();
                s.notify();
            }
            continue;
        };
        let there = r.stamp(&path).await;
        let answer = if there.is_err() || there == Ok(far) { Answer::yes() } else { Answer::default() };
        let m = files::copy(&s, number(), vec![Spot::Here(file.clone())], Dest::There(r.clone(), Some(parent(&path).into())), answer);
        let end = over(&m).await;
        if end == End::Done
            && let Ok(f) = r.stamp(&path).await
        {
            far = f;
            if let Some(o) = lock(&OPEN).iter_mut().find(|o| o.file == file) {
                o.far = f;
            }
        }
        // Se è caduta la connessione si riprova; un rifiuto, o un errore già mostrato, no.
        if !(matches!(end, End::Failed(_)) && s.remote().is_none_or(|x| !Arc::ptr_eq(&x, &r))) {
            sent = now;
            told = false;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_comes_from_a_server_is_never_run() {
        assert!(script("Deploy.SH") && script("a.b.py") && !script("sh") && !script("nginx.conf") && !script("note.txt"));
        assert!(program("setup.EXE") && program("x.lnk") && !program("exe") && !program("relazione.docx"));
    }
}
