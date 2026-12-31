//! I file di una macchina collegata in SSH: sfogliarli, spostarli e copiarli, da e verso questo
//! computer o direttamente da una macchina all'altra.
//!
//! Tutto passa dalla connessione già aperta, su un canale suo: non si chiede un'altra password.

use std::collections::{HashSet, VecDeque};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use russh::ChannelMsg;
use russh::client::Handle;
use russh_sftp::client::error::Error;
use russh_sftp::client::rawsession::PendingWrite;
use russh_sftp::client::{Config, RawSftpSession};
use russh_sftp::protocol::{Data, FileAttributes, OpenFlags, SftpHandle, StatusCode};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::sync::{Notify, OnceCell, watch};
use tokio::task::{JoinHandle, JoinSet};

use crate::lang::tr;
use crate::session::{runtime, ssh::Client};
use crate::term::{Shared, lock};
use crate::tf;

/// Quante richieste viaggiano insieme: con una alla volta la velocità la decide la distanza.
const WINDOW: usize = 64;

/// Quale cartella è quella della shell: SFTP non lo sa, il sistema sì. La shell è figlia dello
/// stesso `sshd`, e sta su un terminale. Con più schede sullo stesso collegamento sono più d'una:
/// si elencano dalla più vecchia, col numero del processo.
const WHERE: &str = "exec sh -c '\
for f in $(grep -l \"^PPid:[[:space:]]*$PPID\\$\" /proc/[0-9]*/status 2>/dev/null); do \
d=${f%/status}; case $(readlink $d/fd/0) in /dev/pts/*|/dev/tty*) echo \"${d#/proc/} $(readlink $d/cwd)\";; esac; done; \
[ -r /proc/self/status ] || for i in $(pgrep -P $PPID 2>/dev/null); do case $(ps -o tty= -p $i) in *[0-9]*) lsof -a -p $i -d cwd -Fn 2>/dev/null | sed -n \"s/^n/$i /p\";; esac; done'";

/// Le shell aperte su un collegamento, dalla più vecchia.
#[derive(Default)]
pub(crate) struct Shells(Mutex<(u64, Vec<u64>)>);

impl Shells {
    pub fn enter(self: &Arc<Self>) -> Shell {
        let mut s = lock(&self.0);
        s.0 += 1;
        let id = s.0;
        s.1.push(id);
        Shell { all: self.clone(), id, pid: Default::default() }
    }
}

pub(crate) struct Shell {
    all: Arc<Shells>,
    id: u64,
    /// Il suo processo, una volta riconosciuto.
    pid: std::sync::OnceLock<u32>,
}

impl Shell {
    /// La sua cartella, fra quelle elencate da `WHERE`. `Err` se i conti non tornano, perché una shell
    /// sta ancora aprendosi o finendo: a indovinare si darebbe la cartella di un'altra scheda.
    fn place(&self, text: &str) -> Result<Option<String>, ()> {
        let mut all: Vec<(u32, &str)> = text.lines().filter_map(|l| l.split_once(' ')).filter_map(|(p, d)| Some((p.parse().ok()?, d))).collect();
        all.sort_by_key(|x| x.0);
        let mine = self.pid.get().and_then(|p| all.iter().find(|x| x.0 == *p));
        let x = match mine {
            Some(x) => x,
            None if all.is_empty() => return Ok(None),
            None => {
                let s = lock(&self.all.0);
                let at = s.1.iter().position(|x| *x == self.id).filter(|_| all.len() == s.1.len()).ok_or(())?;
                let _ = self.pid.set(all[at].0);
                &all[at]
            }
        };
        Ok(Some(x.1).filter(|d| d.starts_with('/') && !d.ends_with(" (deleted)")).map(Into::into))
    }
}

impl Drop for Shell {
    fn drop(&mut self) {
        lock(&self.all.0).1.retain(|x| *x != self.id);
    }
}

struct Sftp {
    raw: RawSftpSession,
    read: u32,
    write: usize,
    /// Il server sa sostituire un file in un colpo solo.
    posix: bool,
    /// Non risponde più: al prossimo uso si apre un canale nuovo.
    lost: AtomicBool,
}

impl Sftp {
    fn why(&self, e: Error) -> String {
        if !matches!(e, Error::Status(_) | Error::Limited(_)) {
            self.lost.store(true, Ordering::Relaxed);
        }
        explain(e)
    }
    fn lost(&self) -> bool {
        self.lost.load(Ordering::Relaxed)
    }
}

pub type Res<T> = Result<T, String>;

fn explain(e: Error) -> String {
    match e {
        Error::Status(s) => match s.status_code {
            StatusCode::NoSuchFile => tr("non esiste").into(),
            StatusCode::PermissionDenied => tr("permesso negato").into(),
            c if s.error_message.is_empty() => c.to_string(),
            _ => clean(&s.error_message),
        },
        Error::Timeout => tr("il server non risponde").into(),
        e => clean(&e.to_string()),
    }
}

/// Un testo del server da mostrare: su una riga, senza caratteri di controllo.
fn clean(s: &str) -> String {
    s.chars().filter(|c| !c.is_control()).take(200).collect()
}

fn missing(e: &Error) -> bool {
    matches!(e, Error::Status(s) if s.status_code == StatusCode::NoSuchFile)
}

fn eof(e: &Error) -> bool {
    matches!(e, Error::Status(s) if s.status_code == StatusCode::Eof)
}

#[derive(Clone, PartialEq, Debug)]
pub struct Entry {
    pub name: String,
    pub dir: bool,
    pub link: bool,
    pub size: u64,
    /// Né file, né cartella: aprire una FIFO o un dispositivo può non finire mai.
    pub odd: bool,
    pub mode: Option<u32>,
    pub mtime: Option<u32>,
}

/// I file della macchina all'altro capo di una sessione. Il canale si apre al primo uso.
pub struct Remote {
    h: Arc<Handle<Client>>,
    sftp: tokio::sync::Mutex<Option<Arc<Sftp>>>,
    /// Di quale macchina si tratta, per ritrovarci i pezzi lasciati a metà.
    key: String,
    /// Quale shell è, fra quelle dello stesso collegamento.
    shell: Shell,
}

impl Remote {
    pub(crate) fn new(h: Arc<Handle<Client>>, key: String, shell: Shell) -> Self {
        Self { h, sftp: Default::default(), key, shell }
    }

    async fn sftp(&self) -> Res<Arc<Sftp>> {
        let mut slot = self.sftp.lock().await;
        if let Some(s) = slot.as_ref().filter(|s| !s.lost()) {
            return Ok(s.clone());
        }
        *slot = None;
        let no = |_| tr("Questa macchina non offre SFTP").to_string();
        let ch = self.h.channel_open_session().await.map_err(no)?;
        ch.request_subsystem(true, "sftp").await.map_err(no)?;
        let raw = RawSftpSession::new_with_config(ch.into_stream(), Config { request_timeout_secs: 30, ..Default::default() });
        let v = raw.init().await.map_err(|_| tr("Questa macchina non offre SFTP").to_string())?;
        // Senza limiti dichiarati vale quello che ogni server deve accettare.
        let (mut read, mut write) = (32 * 1024, 32 * 1024);
        if v.extensions.contains_key("limits@openssh.com")
            && let Ok(l) = raw.limits().await
        {
            let most = |n: u64| if n == 0 { 32 * 1024 } else { n.min(64 * 1024) };
            (read, write) = (most(l.max_read_len) as u32, most(l.max_write_len) as usize);
        }
        let posix = v.extensions.contains_key("posix-rename@openssh.com");
        let s = Arc::new(Sftp { raw, read, write, posix, lost: AtomicBool::new(false) });
        *slot = Some(s.clone());
        Ok(s)
    }

    /// Un canale che risponde davvero: quello di prima, o uno nuovo se è morto.
    async fn awake(&self) -> Res<Arc<Sftp>> {
        let s = self.sftp().await?;
        match real(&s, ".").await {
            Err(_) if s.lost() => self.sftp().await,
            _ => Ok(s),
        }
    }

    /// Toglie i pezzi rimasti da una copia interrotta con la connessione o con l'app. Se uno sta
    /// ancora crescendo lo sta scrivendo un'altra finestra, e non si tocca.
    pub(crate) async fn sweep(&self) {
        let old: Vec<String> = crate::store::pieces(&self.key).into_iter().filter(|p| leaf(p).starts_with(PIECE) && !lock(&LIVE).contains(p)).collect();
        if old.is_empty() {
            return;
        }
        let Ok(s) = self.sftp().await else { return };
        let state = async |p: &String| match s.raw.lstat(p.clone()).await {
            Ok(a) => Some(Some((a.attrs.size, a.attrs.mtime))),
            Err(e) if missing(&e) => Some(None),
            Err(_) => None,
        };
        let mut was = vec![];
        for p in &old {
            was.push(state(p).await);
        }
        if was.iter().any(|w| matches!(w, Some(Some(_)))) {
            tokio::time::sleep(Duration::from_secs(if cfg!(debug_assertions) { 1 } else { 20 })).await;
        }
        for (p, was) in old.iter().zip(was) {
            let gone = match was {
                Some(None) => true,
                Some(Some(_)) if state(p).await == was => s.raw.remove(p.clone()).await.is_ok(),
                _ => false,
            };
            if gone {
                crate::store::piece(&self.key, p, false);
            }
        }
    }

    /// La cartella della shell e quella personale.
    pub(crate) async fn places(&self) -> Option<(String, String)> {
        let cwd = self.cwd().await.ok()?;
        Some((cwd, real(&*self.sftp().await.ok()?, ".").await.ok()?))
    }

    pub(crate) async fn names(&self, dir: &str) -> Option<Vec<String>> {
        Some(list(&self.sftp().await.ok()?, dir).await.ok()?.into_iter().map(|e| e.name).collect())
    }

    pub(crate) fn key(&self) -> String {
        self.key.clone()
    }

    /// Grandezza, data, e se è una cartella.
    pub(crate) async fn stamp(&self, path: &str) -> Res<Option<(Option<u64>, Option<u32>, bool)>> {
        let s = self.awake().await?;
        match s.raw.stat(path).await {
            Ok(a) => Ok(Some((a.attrs.size, a.attrs.mtime, a.attrs.file_type().is_dir()))),
            Err(e) if missing(&e) => Ok(None),
            Err(e) => Err(format!("{path}: {}", s.why(e))),
        }
    }

    pub(crate) async fn exists(&self, path: &str) -> bool {
        match self.sftp().await {
            Ok(s) => s.raw.lstat(path).await.is_ok(),
            Err(_) => false,
        }
    }

    async fn cwd(&self) -> Res<String> {
        // Prima SFTP: un apparato che non lo offre non deve ricevere un comando da eseguire.
        let s = self.sftp().await?;
        if let Ok(Some(d)) = tokio::time::timeout(Duration::from_secs(4), self.ask_shell()).await {
            return Ok(d);
        }
        real(&s, ".").await
    }

    async fn ask_shell(&self) -> Option<String> {
        for _ in 0..6 {
            if let Ok(d) = self.shell.place(&self.list_shells().await?) {
                return d;
            }
            tokio::time::sleep(Duration::from_millis(200)).await;
        }
        None
    }

    async fn list_shells(&self) -> Option<String> {
        let mut ch = self.h.channel_open_session().await.ok()?;
        ch.exec(true, WHERE).await.ok()?;
        let mut out = vec![];
        while let Some(m) = ch.wait().await {
            match m {
                ChannelMsg::Data { data } if out.len() < 64 * 1024 => out.extend_from_slice(&data),
                ChannelMsg::Close => break,
                _ => {}
            }
        }
        String::from_utf8(out).ok()
    }
}

async fn real(s: &Sftp, path: &str) -> Res<String> {
    let n = s.raw.realpath(path).await.map_err(|e| format!("{path}: {}", s.why(e)))?;
    n.files.first().map(|f| f.filename.to_string()).ok_or_else(|| format!("{path}: {}", tr("non esiste")))
}

async fn list(s: &Arc<Sftp>, dir: &str) -> Res<Vec<Entry>> {
    let bad = |e| format!("{dir}: {}", s.why(e));
    let h = s.raw.opendir(dir).await.map_err(bad)?.handle;
    let mut out = vec![];
    let end = loop {
        match s.raw.readdir(h.clone()).await {
            Ok(n) if n.files.is_empty() => break Ok(()),
            Ok(n) => out.extend(n.files.into_iter().filter_map(|f| {
                let name = f.filename.to_string();
                // Il nome arriva dal server: non deve poter uscire dalla sua cartella.
                let sane = !name.is_empty() && name != "." && name != ".." && !name.contains(['/', '\0']);
                sane.then(|| {
                    let t = f.attrs.file_type();
                    Entry { name, dir: t.is_dir(), link: t.is_symlink(), odd: f.attrs.permissions.is_some() && t.is_other(), size: f.attrs.size.unwrap_or(0), mode: f.attrs.permissions, mtime: f.attrs.mtime }
                })
            })),
            Err(e) if eof(&e) => break Ok(()),
            Err(e) => break Err(bad(e)),
        }
    };
    let _ = s.raw.close(h).await;
    end?;
    // Un collegamento può portare a una cartella: si chiede, molte domande insieme.
    let links: Vec<usize> = (0..out.len()).filter(|i| out[*i].link).collect();
    for some in links.chunks(WINDOW) {
        let mut asks = JoinSet::new();
        for &i in some {
            let (s, path) = (s.clone(), join(dir, &out[i].name));
            asks.spawn(async move { (i, s.raw.stat(path).await) });
        }
        while let Some(Ok((i, r))) = asks.join_next().await {
            if let Ok(a) = r {
                let t = a.attrs.file_type();
                (out[i].dir, out[i].odd, out[i].size) = (t.is_dir(), a.attrs.permissions.is_some() && t.is_other(), a.attrs.size.unwrap_or(0));
            }
        }
    }
    out.sort_by_cached_key(|e| (!e.dir, e.name.to_lowercase()));
    Ok(out)
}

pub fn join(dir: &str, name: &str) -> String {
    format!("{}/{name}", dir.trim_end_matches('/'))
}

/// La cartella che contiene `path`.
pub fn parent(path: &str) -> &str {
    match path.trim_end_matches('/').rfind('/') {
        Some(0) | None => "/",
        Some(i) => &path[..i],
    }
}

/// Un percorso remoto parte sempre dalla radice: uno vuoto è una cartella non ancora letta.
fn rooted(path: &str) -> Res<()> {
    if path.starts_with('/') { Ok(()) } else { Err(format!("«{path}»: {}", tr("non esiste"))) }
}

pub fn leaf(path: &str) -> &str {
    path.trim_end_matches('/').rsplit('/').next().unwrap_or(path)
}

// ---- sfogliare ----

#[derive(Default)]
pub struct Shelf {
    pub path: String,
    pub list: Arc<Vec<Entry>>,
    pub error: Option<String>,
    pub busy: bool,
    /// Quante volte l'elenco è cambiato: chi lo mostra sa quando rifare i suoi conti.
    pub turn: u64,
    /// A quale punto di `changes` risale l'elenco: se sul disco è cambiato altro, va riletto.
    pub fresh: u64,
    /// La richiesta più recente: una risposta in ritardo non sostituisce quella dopo.
    last: u64,
}

/// Di chi sono i file: di una macchina collegata, o di questo computer.
#[derive(Clone)]
pub enum Machine {
    There(Arc<Remote>),
    /// Nella cartella in cui sta la sua shell.
    Here(Arc<Shared>),
}

impl Machine {
    /// Gli stessi file: tutte le shell di questo computer vedono lo stesso disco.
    pub fn alike(&self, o: &Self) -> bool {
        matches!((self, o), (Self::Here(_), Self::Here(_))) || self.same(o)
    }

    pub fn same(&self, o: &Self) -> bool {
        match (self, o) {
            (Self::There(a), Self::There(b)) => Arc::ptr_eq(a, b),
            (Self::Here(a), Self::Here(b)) => Arc::ptr_eq(a, b),
            _ => false,
        }
    }
}

/// Una cartella aperta. Ogni operazione torna subito; l'esito si vede in `shelf`.
#[derive(Clone)]
pub struct Browser {
    pub end: Machine,
    shared: Arc<Shared>,
    shelf: Arc<Mutex<Shelf>>,
    done: Done,
}

/// Una rinomina o uno spostamento riuscito: su quale macchina, e da dove a dove.
type Deed = (Machine, Vec<(String, String)>);

/// Ciò che si può annullare, dal più vecchio. Le cartelle aperte nello stesso pannello lo condividono.
pub type Done = Arc<Mutex<Vec<Deed>>>;

/// Quanto si ha per ripensarci dopo aver eliminato.
const REGRET: Duration = Duration::from_secs(6);

/// Ciò che si è eliminato e c'è ancora.
struct Going {
    id: u64,
    end: Machine,
    paths: Vec<String>,
    since: Instant,
    /// Tempo scaduto: lo si sta togliendo.
    sure: bool,
}

static GOING: Mutex<Vec<Going>> = Mutex::new(vec![]);

/// Quante volte DuckTerm ha cambiato dei file, qui o altrove.
static CHANGES: AtomicU64 = AtomicU64::new(0);

pub fn changes() -> u64 {
    CHANGES.load(Ordering::Relaxed)
}

fn changed() -> u64 {
    CHANGES.fetch_add(1, Ordering::Relaxed) + 1
}

impl Browser {
    pub fn new(end: Machine, shared: Arc<Shared>) -> Self {
        Self::sharing(end, shared, Done::default())
    }

    /// Con altre cartelle, di cui annulla anche gli spostamenti.
    pub fn sharing(end: Machine, shared: Arc<Shared>, done: Done) -> Self {
        Self { end, shared, shelf: Arc::default(), done }
    }

    /// C'è uno spostamento da annullare su questa macchina.
    pub fn can_undo(&self) -> bool {
        lock(&self.done).last().is_some_and(|d| d.0.alike(&self.end))
    }

    /// Rimette al suo posto l'ultima cosa spostata o rinominata. Un posto intanto preso non si tocca.
    pub fn undo(&self) {
        if self.can_undo()
            && let Some((_, pairs)) = lock(&self.done).pop()
        {
            self.act(self.here(), Job::Rename(pairs.into_iter().rev().map(|(a, b)| (b, a)).collect(), false));
        }
    }

    pub fn shelf<R>(&self, f: impl FnOnce(&Shelf) -> R) -> R {
        f(&lock(&self.shelf))
    }

    /// Se quel percorso, nella cartella aperta, è una cartella.
    pub fn is_dir(&self, path: &str) -> bool {
        self.shelf(|s| join(&s.path, leaf(path)) == path && s.list.iter().any(|e| e.dir && e.name == leaf(path)))
    }

    /// Fa qualcosa e poi rilegge la cartella. `None`: quella della shell.
    fn act(&self, to: Option<String>, job: Job) {
        let me = self.clone();
        let look = matches!(job, Job::Look);
        let noted = !matches!(job, Job::Rename(_, false));
        let gone: Option<Vec<String>> = if let Job::Remove(dir, l, _) = &job { Some(l.iter().map(|e| join(dir, &e.name)).collect()) } else { None };
        let mut fresh = changes();
        let turn = {
            let mut s = lock(&self.shelf);
            s.last += 1;
            s.busy = true;
            s.last
        };
        runtime().spawn(async move {
            let mut done = vec![];
            let r = match &me.end {
                Machine::There(r) => r.browse(to, job, &mut done).await,
                Machine::Here(s) => {
                    let cwd = s.folder();
                    let (r, d) = tokio::task::spawn_blocking(move || {
                        let mut done = vec![];
                        (here::browse(cwd, to, job, &mut done), done)
                    })
                    .await
                    .unwrap_or_else(|e| (Err(e.to_string()), vec![]));
                    done = d;
                    r
                }
            };
            if !look {
                fresh = changed();
            }
            if noted && !done.is_empty() {
                let mut all = lock(&me.done);
                all.push((me.end.clone(), done));
                let over = all.len().saturating_sub(50);
                all.drain(..over);
            }
            {
                let mut s = lock(&me.shelf);
                if s.last == turn {
                    s.busy = false;
                    s.fresh = fresh;
                    match r {
                        Ok((path, l, e)) => {
                            (s.path, s.list, s.error) = (path, Arc::new(l), e);
                            s.turn += 1;
                        }
                        Err(e) => s.error = Some(e),
                    }
                }
            }
            if let Some(gone) = gone {
                lock(&GOING).retain(|g| !g.sure || g.paths != gone || !g.end.alike(&me.end));
            }
            me.shared.notify();
        });
    }

    pub fn go(&self, to: Option<String>) {
        self.act(to, Job::Look);
    }

    pub fn refresh(&self) {
        self.go(self.here());
    }

    fn here(&self) -> Option<String> {
        self.shelf(|s| s.path.clone()).starts_with('/').then(|| self.shelf(|s| s.path.clone()))
    }

    /// Una cartella nuova, o un file vuoto.
    pub fn make(&self, path: String, dir: bool) {
        self.act(self.here(), Job::Make(path, dir));
    }

    /// Sposta o rinomina. Un nome già preso è un errore, non una sostituzione: non tutti i server
    /// lo rifiutano da soli.
    pub fn rename(&self, pairs: Vec<(String, String)>) {
        self.act(self.here(), Job::Rename(pairs, true));
    }

    /// Le cartelle con tutto il contenuto; i collegamenti si tolgono senza seguirli. `dir` è quella
    /// in cui si è scelto: intanto se ne può essere aperta un'altra.
    pub fn remove(&self, dir: String, entries: Vec<Entry>) {
        self.act(self.here(), Job::Remove(dir, entries, true));
    }

    /// Spariscono subito dalla vista, e davvero solo dopo `REGRET`: fino ad allora si torna indietro.
    /// Di qui vanno nel cestino. Chiudendo l'app prima, restano dov'erano.
    pub fn discard(&self, dir: String, entries: Vec<Entry>) {
        let id = changed();
        let paths = entries.iter().map(|e| join(&dir, &e.name)).collect();
        let mut deadline = {
            let mut all = lock(&GOING);
            let since = Instant::now();
            // Il pulsante Rimetti agisce sull'intera macchina: anche il timer è unico.
            for g in all.iter_mut().filter(|g| !g.sure && g.end.alike(&self.end)) {
                g.since = since;
            }
            all.push(Going { id, end: self.end.clone(), paths, since, sure: false });
            since + REGRET
        };
        let me = self.clone();
        runtime().spawn(async move {
            loop {
                tokio::time::sleep_until(deadline.into()).await;
                let mut all = lock(&GOING);
                let Some(g) = all.iter().find(|g| g.id == id) else { return };
                deadline = g.since + REGRET;
                if Instant::now() >= deadline {
                    // Una sola decisione per tutti i lotti, anche se i task si svegliano sfalsati.
                    for g in all.iter_mut().filter(|g| g.end.alike(&me.end) && g.since + REGRET <= deadline) {
                        g.sure = true;
                    }
                    break;
                }
            }
            me.act(me.here(), Job::Remove(dir, entries, false));
        });
        self.shared.notify();
    }

    /// Quante cose se ne stanno andando da questa macchina, e quanto resta per ripensarci, da 1 a 0.
    pub fn going(&self) -> Option<(usize, f32)> {
        let all = lock(&GOING);
        let mine = || all.iter().filter(|g| !g.sure && g.end.alike(&self.end));
        let last = mine().map(|g| g.since).max()?;
        Some((mine().map(|g| g.paths.len()).sum(), 1.0 - (last.elapsed().as_secs_f32() / REGRET.as_secs_f32()).min(1.0)))
    }

    /// Ci si ripensa: torna tutto com'era.
    pub fn restore(&self) {
        lock(&GOING).retain(|g| g.sure || !g.end.alike(&self.end));
        changed();
    }

    /// I percorsi già tolti dalla vista.
    pub fn leaving(&self) -> Vec<String> {
        lock(&GOING).iter().filter(|g| g.end.alike(&self.end)).flat_map(|g| g.paths.clone()).collect()
    }
}

/// Tutto ciò che c'è sotto una cartella, mentre lo si raccoglie. Il nome di ogni voce è il percorso
/// da lì; lasciando cadere l'albero la ricerca si ferma.
#[derive(Default)]
pub struct Tree {
    list: Mutex<Arc<Vec<Entry>>>,
    /// Quante volte l'elenco è cresciuto.
    turn: AtomicU64,
    busy: AtomicBool,
    /// Troppi: ci si è fermati prima della fine.
    pub cut: AtomicBool,
}

impl Tree {
    pub fn read(&self) -> (Arc<Vec<Entry>>, u64, bool) {
        (lock(&self.list).clone(), self.turn.load(Ordering::Relaxed), self.busy.load(Ordering::Relaxed))
    }

    fn add(&self, some: &mut Vec<Entry>) {
        if !some.is_empty() {
            Arc::make_mut(&mut lock(&self.list)).append(some);
            self.turn.fetch_add(1, Ordering::Relaxed);
        }
    }
}

/// Oltre, un elenco non serve più a nessuno.
const MANY: usize = 100_000;

impl Browser {
    /// Cerca anche sotto alla cartella `top`; quelle nascoste solo se si vedono.
    pub fn tree(&self, top: String, hidden: bool) -> Arc<Tree> {
        let t = Arc::new(Tree { busy: AtomicBool::new(true), ..Default::default() });
        let (weak, shared) = (Arc::downgrade(&t), self.shared.clone());
        // Le cartelle del sistema che non sono file veri non finiscono mai.
        let skip = move |path: &str, e: &Entry| e.link || (!hidden && e.name.starts_with('.')) || matches!(path, "/proc" | "/sys" | "/dev" | "/run");
        let under = |rel: &str, l: Vec<Entry>| -> Vec<Entry> { l.into_iter().map(|e| if rel.is_empty() { e } else { Entry { name: format!("{rel}/{}", e.name), ..e } }).collect() };
        // Una cartella letta: le sue voci si aggiungono, le sue cartelle si mettono in coda.
        let step = move |rel: String, l: Vec<Entry>, todo: &mut VecDeque<String>, some: &mut Vec<Entry>, top: &str| {
            for e in l.iter().filter(|e| e.dir) {
                let next = if rel.is_empty() { e.name.clone() } else { format!("{rel}/{}", e.name) };
                if !skip(&join(top, &next), e) {
                    todo.push_back(next);
                }
            }
            some.extend(under(&rel, l));
        };
        const EACH: Duration = Duration::from_millis(120);
        match self.end.clone() {
            Machine::Here(_) => {
                std::thread::spawn(move || {
                    let (mut todo, mut some, mut n, mut last) = (VecDeque::from([String::new()]), vec![], 0, Instant::now());
                    while let Some(rel) = todo.pop_front() {
                        if let Ok(l) = here::list(&if rel.is_empty() { top.clone() } else { join(&top, &rel) }) {
                            n += l.len();
                            step(rel, l, &mut todo, &mut some, &top);
                        }
                        if last.elapsed() > EACH || n > MANY {
                            let Some(t) = weak.upgrade() else { return };
                            t.add(&mut some);
                            shared.notify();
                            last = Instant::now();
                            if n > MANY {
                                t.cut.store(true, Ordering::Relaxed);
                                break;
                            }
                        }
                    }
                    if let Some(t) = weak.upgrade() {
                        t.add(&mut some);
                        t.busy.store(false, Ordering::Relaxed);
                        shared.notify();
                    }
                });
            }
            Machine::There(r) => {
                runtime().spawn(async move {
                    let (mut todo, mut some, mut n, mut last) = (VecDeque::from([String::new()]), vec![], 0, Instant::now());
                    let mut asks = JoinSet::new();
                    if let Ok(s) = r.sftp().await {
                        loop {
                            // Molte cartelle insieme: con una alla volta la durata la decide la distanza.
                            while asks.len() < 16
                                && let Some(rel) = todo.pop_front()
                            {
                                let (s, dir) = (s.clone(), if rel.is_empty() { top.clone() } else { join(&top, &rel) });
                                asks.spawn(async move { (rel, list(&s, &dir).await) });
                            }
                            let Some(x) = asks.join_next().await else { break };
                            if let Ok((rel, Ok(l))) = x {
                                n += l.len();
                                step(rel, l, &mut todo, &mut some, &top);
                            }
                            if last.elapsed() > EACH || n > MANY || s.lost() {
                                let Some(t) = weak.upgrade() else { return };
                                t.add(&mut some);
                                shared.notify();
                                last = Instant::now();
                                if n > MANY || s.lost() {
                                    t.cut.store(true, Ordering::Relaxed);
                                    break;
                                }
                            }
                        }
                    }
                    if let Some(t) = weak.upgrade() {
                        t.add(&mut some);
                        t.busy.store(false, Ordering::Relaxed);
                        shared.notify();
                    }
                });
            }
        }
        t
    }

    /// L'inizio di un file, o ciò che contiene una cartella; `job` ne fa quello che serve, fuori dalla finestra.
    pub fn peek(&self, path: String, dir: bool, max: u64, job: impl FnOnce(Res<Inside>) + Send + 'static) {
        let (end, shared) = (self.end.clone(), self.shared.clone());
        runtime().spawn(async move {
            let r = async {
                match end {
                    Machine::There(r) => {
                        let s = r.sftp().await?;
                        if dir {
                            return Ok(Inside::Folder(list(&s, &path).await?));
                        }
                        let size = s.raw.stat(path.clone()).await.map_err(|e| format!("{path}: {}", s.why(e)))?.attrs.size.unwrap_or(0);
                        let mut src = Source::open(&Spot::There(r.clone(), path), size.min(max)).await?;
                        let mut out = vec![];
                        while (out.len() as u64) < max
                            && let Some(b) = src.chunk().await?
                        {
                            out.extend_from_slice(&b);
                        }
                        out.truncate(max as usize);
                        Ok(Inside::File(out))
                    }
                    Machine::Here(_) => tokio::task::spawn_blocking(move || {
                        if dir {
                            return Ok(Inside::Folder(here::list(&path)?));
                        }
                        use std::io::Read;
                        let mut out = vec![];
                        std::fs::File::open(here::native(&path)).and_then(|f| f.take(max).read_to_end(&mut out)).map_err(|e| format!("{path}: {}", told(&e)))?;
                        Ok(Inside::File(out))
                    })
                    .await
                    .unwrap_or_else(|e| Err(e.to_string())),
                }
            };
            let r = tokio::time::timeout(Duration::from_secs(20), r).await.unwrap_or_else(|_| Err(tr("il server non risponde").into()));
            let _ = tokio::task::spawn_blocking(move || job(r)).await;
            shared.notify();
        });
    }
}

pub enum Inside {
    File(Vec<u8>),
    Folder(Vec<Entry>),
}

/// Cosa fare prima di rileggere la cartella.
enum Job {
    Look,
    /// Una cartella, o un file vuoto.
    Make(String, bool),
    /// Da dove a dove, e se si potrà annullare.
    Rename(Vec<(String, String)>, bool),
    /// Vero: per sempre, senza passare dal cestino di questo computer.
    Remove(String, Vec<Entry>, bool),
}

/// Se un nome nuovo è quello che un altro sta per lasciare (`1` → `2` e `2` → `3`), prima si mettono
/// tutti da parte. Torna i passi, e quanti sono quelli che mettono da parte.
fn steps(pairs: Vec<(String, String)>) -> (Vec<(String, String)>, usize) {
    let pairs: Vec<_> = pairs.into_iter().filter(|(a, b)| a != b).collect();
    let old: HashSet<&String> = pairs.iter().map(|x| &x.0).collect();
    if !pairs.iter().any(|x| old.contains(&x.1)) {
        return (pairs, 0);
    }
    let aside: Vec<String> = pairs.iter().map(|x| join(parent(&x.0), &aside())).collect();
    let n = pairs.len();
    (pairs.iter().zip(&aside).map(|(x, t)| (x.0.clone(), t.clone())).chain(pairs.iter().zip(&aside).map(|(x, t)| (t.clone(), x.1.clone()))).collect(), n)
}

/// Cosa è stato spostato davvero, dopo `ok` passi. `Err`: cosa rimettere com'era.
fn outcome(steps: &[(String, String)], first: usize, ok: usize) -> Result<Vec<(String, String)>, Vec<(String, String)>> {
    if first == 0 {
        Ok(steps[..ok].to_vec())
    } else if ok == steps.len() {
        Ok(steps[..first].iter().zip(&steps[first..]).map(|(a, b)| (a.0.clone(), b.1.clone())).collect())
    } else {
        Err(steps[..ok].iter().rev().map(|(a, b)| (b.clone(), a.clone())).collect())
    }
}

/// La cartella che si vede, ciò che contiene, e cosa non è riuscito.
type Look = (String, Vec<Entry>, Option<String>);

impl Remote {
    async fn browse(&self, to: Option<String>, job: Job, moved: &mut Vec<(String, String)>) -> Res<Look> {
        let spot = async || match &to {
            Some(p) => {
                let s = self.sftp().await?;
                let p = real(&s, p).await.map_err(|e| (e, s.lost()));
                Ok::<_, String>((s, p))
            }
            None => {
                let p = self.cwd().await?;
                Ok((self.sftp().await?, Ok(p)))
            }
        };
        // Un canale morto si riapre e si riprova, una volta.
        let (s, path) = match spot().await? {
            (_, Err((_, true))) => spot().await?,
            x => x,
        };
        let path = path.map_err(|e| e.0)?;
        let done = work(&s, job, moved).await;
        let l = match list(&s, &path).await {
            Err(_) if s.lost() => list(&self.sftp().await?, &path).await?,
            l => l?,
        };
        Ok((path, l, done.err()))
    }
}

async fn work(s: &Arc<Sftp>, job: Job, moved: &mut Vec<(String, String)>) -> Res<()> {
    match job {
        Job::Look => {}
        Job::Make(path, dir) => {
            rooted(&path)?;
            let bad = |e| format!("{path}: {}", s.why(e));
            if dir {
                s.raw.mkdir(path.clone(), FileAttributes::empty()).await.map_err(bad)?;
            } else {
                if s.raw.lstat(path.clone()).await.is_ok() {
                    return Err(tf!("{}: c'è già", path));
                }
                let h = s.raw.open(path.clone(), OpenFlags::CREATE | OpenFlags::EXCLUDE | OpenFlags::WRITE, FileAttributes::empty()).await.map_err(bad)?.handle;
                s.raw.close(h).await.map_err(bad)?;
            }
        }
        Job::Rename(pairs, _) => {
            let (steps, first) = steps(pairs);
            let mut ok = 0;
            let mut r = Ok(());
            for (a, b) in &steps {
                r = async {
                    rooted(a)?;
                    rooted(b)?;
                    // Dove maiuscole e minuscole si equivalgono, `readme` c'è già: è lui.
                    if a.to_lowercase() != b.to_lowercase() && s.raw.lstat(b.clone()).await.is_ok() {
                        return Err(tf!("{}: c'è già", b));
                    }
                    s.raw.rename(a.clone(), b.clone()).await.map(drop).map_err(|e| format!("{a}: {}", s.why(e)))
                }
                .await;
                if r.is_err() {
                    break;
                }
                ok += 1;
            }
            match outcome(&steps, first, ok) {
                Ok(d) => *moved = d,
                Err(back) => {
                    for (a, b) in back {
                        let _ = s.raw.rename(a, b).await;
                    }
                }
            }
            r?;
        }
        Job::Remove(dir, entries, _) => {
            rooted(&dir)?;
            let mut todo: Vec<(String, bool, bool)> = entries.into_iter().map(|e| (join(&dir, &e.name), e.dir && !e.link, false)).collect();
            while let Some((path, dir, emptied)) = todo.pop() {
                let r = if !dir {
                    s.raw.remove(path.clone()).await
                } else if emptied {
                    s.raw.rmdir(path.clone()).await
                } else {
                    let inside = list(s, &path).await?;
                    todo.push((path.clone(), true, true));
                    todo.extend(inside.into_iter().map(|e| (join(&path, &e.name), e.dir && !e.link, false)));
                    continue;
                };
                r.map_err(|e| format!("{path}: {}", s.why(e)))?;
            }
        }
    }
    Ok(())
}

/// Lo stesso, sul disco di questo computer. I percorsi hanno la forma di quelli remoti, anche su
/// Windows: `/C:/Users`, e `/` elenca i dischi.
pub mod here {
    use super::*;

    fn to_windows(p: &str) -> String {
        let p = if p.starts_with("//") { p } else { p.trim_start_matches('/') };
        let p = p.replace('/', "\\");
        // `C:` da solo sarebbe la cartella corrente di quel disco.
        if p.len() == 2 && p.ends_with(':') { p + "\\" } else { p }
    }

    fn from_windows(p: &str) -> String {
        let p = p.replace('\\', "/");
        let p = match p.strip_prefix("//?/UNC/") {
            Some(net) => format!("//{net}"),
            None => p.strip_prefix("//?/").unwrap_or(&p).to_string(),
        };
        if p.as_bytes().get(1) == Some(&b':') { format!("/{}", p.trim_end_matches('/')) } else { p }
    }

    /// Il percorso come lo vuole il sistema.
    pub fn native(p: &str) -> PathBuf {
        if cfg!(windows) { to_windows(p).into() } else { p.into() }
    }

    /// Stanno sullo stesso disco: spostare vuol dire solo cambiare nome.
    pub fn same_disk(a: &Path, b: &Path) -> bool {
        #[cfg(unix)]
        {
            use std::os::unix::fs::MetadataExt;
            let dev = |p: &Path| p.symlink_metadata().ok().map(|m| m.dev());
            dev(a) == b.metadata().ok().map(|m| m.dev())
        }
        #[cfg(not(unix))]
        {
            a.components().next() == b.components().next()
        }
    }

    pub fn common(p: &Path) -> String {
        let p = p.to_string_lossy();
        if cfg!(windows) { from_windows(&p) } else { p.into_owned() }
    }

    pub fn home() -> PathBuf {
        std::env::var_os(if cfg!(windows) { "USERPROFILE" } else { "HOME" }).map_or_else(|| "/".into(), PathBuf::from)
    }

    pub(super) fn list(dir: &str) -> Res<Vec<Entry>> {
        #[cfg(windows)]
        if dir == "/" {
            #[link(name = "kernel32")]
            unsafe extern "system" {
                fn GetLogicalDrives() -> u32;
            }
            // SAFETY: nessun argomento, e torna una maschera di bit.
            let on = unsafe { GetLogicalDrives() };
            return Ok((0..26u8).filter(|i| on >> i & 1 == 1).map(|i| Entry { name: format!("{}:", (b'A' + i) as char), dir: true, link: false, size: 0, odd: false, mode: None, mtime: None }).collect());
        }
        let bad = |e: std::io::Error| format!("{dir}: {}", told(&e));
        let mut out = vec![];
        for e in std::fs::read_dir(native(dir)).map_err(bad)?.flatten() {
            let Ok(own) = e.metadata() else { continue };
            let link = own.file_type().is_symlink();
            // Di un collegamento conta dove porta; se non porta da nessuna parte, è lui.
            let d = if link { std::fs::metadata(e.path()).unwrap_or(own) } else { own };
            out.push(Entry { name: e.file_name().to_string_lossy().into_owned(), dir: d.is_dir(), link, size: d.len(), odd: !d.is_dir() && !d.is_file(), mode: mode(&d), mtime: d.modified().ok().and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok()).and_then(|t| u32::try_from(t.as_secs()).ok()) });
        }
        out.sort_by_cached_key(|e| (!e.dir, e.name.to_lowercase()));
        Ok(out)
    }

    #[cfg(unix)]
    fn mode(d: &std::fs::Metadata) -> Option<u32> {
        Some(std::os::unix::fs::PermissionsExt::mode(&d.permissions()))
    }
    #[cfg(not(unix))]
    fn mode(_: &std::fs::Metadata) -> Option<u32> {
        None
    }

    fn work(job: Job, moved: &mut Vec<(String, String)>) -> Res<()> {
        let bad = |p: &str, e: std::io::Error| format!("{p}: {}", told(&e));
        match job {
            Job::Look => {}
            Job::Make(p, dir) => {
                rooted(&p)?;
                let at = native(&p);
                let r = if dir { std::fs::create_dir(at) } else { std::fs::OpenOptions::new().write(true).create_new(true).open(at).map(drop) };
                r.map_err(|e| bad(&p, e))?;
            }
            Job::Rename(pairs, _) => {
                let (steps, first) = steps(pairs);
                let mut ok = 0;
                let r = steps.iter().try_for_each(|(a, b)| {
                    rooted(a)?;
                    rooted(b)?;
                    if a.to_lowercase() != b.to_lowercase() && native(b).symlink_metadata().is_ok() {
                        return Err(tf!("{}: c'è già", b));
                    }
                    std::fs::rename(native(a), native(b)).map_err(|e| bad(a, e))?;
                    ok += 1;
                    Ok(())
                });
                match outcome(&steps, first, ok) {
                    Ok(d) => *moved = d,
                    Err(back) => {
                        for (a, b) in back {
                            let _ = std::fs::rename(native(&a), native(&b));
                        }
                    }
                }
                r?;
            }
            Job::Remove(dir, entries, forever) => {
                rooted(&dir)?;
                for e in entries {
                    let p = join(&dir, &e.name);
                    let at = native(&p);
                    if !forever {
                        crate::trash::put(&at).map_err(|e| format!("{p}: {e}"))?;
                        continue;
                    }
                    let r = if e.dir && !e.link {
                        std::fs::remove_dir_all(&at)
                    } else {
                        // Su Windows un collegamento a una cartella si toglie come una cartella.
                        std::fs::remove_file(&at).or_else(|x| if cfg!(windows) && e.link { std::fs::remove_dir(&at) } else { Err(x) })
                    };
                    r.map_err(|e| bad(&p, e))?;
                }
            }
        }
        Ok(())
    }

    pub(super) fn browse(cwd: Option<PathBuf>, to: Option<String>, job: Job, moved: &mut Vec<(String, String)>) -> Res<Look> {
        let cwd = cwd.unwrap_or_else(home);
        let path = match to.as_deref() {
            Some("/") => "/".to_string(),
            Some(p) => {
                // Scritto a mano può essere anche `~`, `..` o `C:\\Users`.
                let at = match p.strip_prefix('~') {
                    Some(r) if r.is_empty() || r.starts_with(['/', '\\']) => home().join(r.trim_start_matches(['/', '\\'])),
                    _ if cfg!(windows) && !p.starts_with('/') => cwd.join(p),
                    _ => cwd.join(native(p)),
                };
                common(&at.canonicalize().map_err(|e| format!("{p}: {}", told(&e)))?)
            }
            None => common(&cwd),
        };
        let done = work(job, moved);
        Ok((path.clone(), list(&path)?, done.err()))
    }

    #[cfg(test)]
    mod tests {
        use super::*;

        #[test]
        fn windows_paths_look_like_the_others() {
            for (w, c) in [("C:\\", "/C:"), ("C:\\Users\\io", "/C:/Users/io"), ("\\\\nas\\foto", "//nas/foto")] {
                assert_eq!((from_windows(w), to_windows(c)), (c.to_string(), w.to_string()));
            }
            assert_eq!(from_windows("\\\\?\\C:\\x"), "/C:/x");
            assert_eq!(from_windows("\\\\?\\UNC\\nas\\foto"), "//nas/foto");
            assert_eq!((parent("/C:/Users"), parent("/C:"), join("/", "C:")), ("/C:", "/", "/C:".to_string()));
        }

        #[test]
        fn a_folder_of_this_computer() {
            let dir = std::env::temp_dir().join(format!("duck-qui-{}", std::process::id()));
            let _ = std::fs::remove_dir_all(&dir);
            std::fs::create_dir_all(dir.join("sotto")).unwrap();
            std::fs::write(dir.join("a.txt"), "x").unwrap();
            let go = |to: Option<String>, job| browse(Some(dir.clone()), to, job, &mut vec![]).unwrap();
            let names = |l: &[Entry]| l.iter().map(|e| e.name.clone()).collect::<Vec<_>>();
            let (path, l, _) = go(Some(common(&dir)), Job::Look);
            assert_eq!(names(&l), ["sotto", "a.txt"]);
            let (_, l, e) = go(None, Job::Rename(vec![(join(&path, "a.txt"), join(&path, "sotto/b.txt"))], true));
            assert_eq!((names(&l), e), (vec!["sotto".to_string()], None));
            for dir in [true, false] {
                assert!(go(None, Job::Make(join(&path, "sotto"), dir)).2.is_some());
            }
            assert_eq!(names(&go(None, Job::Make(join(&path, "nuovo.txt"), false)).1), ["sotto", "nuovo.txt"]);
            let l = go(None, Job::Look).1;
            let (_, l, e) = go(None, Job::Remove(path, l, true));
            assert_eq!((l.len(), e), (0, None));
            std::fs::remove_dir_all(&dir).unwrap();
        }
    }
}

// ---- copiare ----

/// Un file o una cartella: su questo computer, o su una macchina remota.
#[derive(Clone)]
pub enum Spot {
    Here(PathBuf),
    There(Arc<Remote>, String),
}

impl Spot {
    fn name(&self) -> String {
        match self {
            Spot::Here(p) => p.file_name().map_or_else(|| p.display().to_string(), |n| n.to_string_lossy().into_owned()),
            Spot::There(_, p) => leaf(p).to_string(),
        }
    }
}

/// Dove copiare.
#[derive(Clone)]
pub enum Dest {
    Here(PathBuf),
    /// `None`: la cartella in cui sta la shell.
    There(Arc<Remote>, Option<String>),
}

#[derive(Clone, PartialEq, Debug)]
pub enum End {
    Done,
    Stopped,
    Failed(String),
}

/// Una copia in corso o finita.
pub struct Move {
    /// Le copie partite insieme su più macchine hanno lo stesso numero.
    pub batch: u64,
    pub label: String,
    /// Verso una macchina remota, o verso questo computer.
    pub up: bool,
    total: AtomicU64,
    done: AtomicU64,
    since: Instant,
    place: Mutex<String>,
    end: Mutex<Option<(End, Instant)>>,
    stop: Notify,
    /// Si è chiesto di fermarsi.
    asked: AtomicBool,
    /// Sta mettendo al suo posto un file, o togliendo gli originali: a metà non ci si ferma.
    firm: AtomicBool,
    /// I file già copiati per intero.
    whole: AtomicU64,
    /// Cosa dire a cose fatte, al posto della cartella d'arrivo.
    pub note: Mutex<String>,
    /// Il file a metà, da togliere se ci si ferma.
    half: Mutex<Option<Spot>>,
}

impl Move {
    pub fn end(&self) -> Option<(End, Instant)> {
        lock(&self.end).clone()
    }
    pub fn stop(&self) {
        self.asked.store(true, Ordering::Release);
        self.stop.notify_one();
    }
    /// Si è chiesto di fermarla, e non è ancora ferma.
    pub fn halting(&self) -> bool {
        self.asked.load(Ordering::Acquire) && self.end().is_none()
    }
    /// In un punto in cui non si può interrompere.
    pub fn firm(&self) -> bool {
        self.firm.load(Ordering::Acquire)
    }
    /// Ciò che, cominciato, va portato in fondo anche se intanto si chiede di fermarsi.
    async fn through<T>(&self, work: impl Future<Output = T>) -> T {
        self.firm.store(true, Ordering::Release);
        let r = work.await;
        self.firm.store(false, Ordering::Release);
        r
    }
    /// Lavora finché non si chiede di fermarsi; ciò che si dice alla fine è ciò che è successo.
    async fn guide(&self, work: impl Future<Output = Res<End>>) -> End {
        tokio::pin!(work);
        let end = loop {
            tokio::select! {
                r = &mut work => break r.unwrap_or_else(End::Failed),
                // Altrimenti se ne accorge `run`, appena ha finito ciò che non si può lasciare a metà.
                _ = self.stop.notified() => if !self.firm() { break End::Stopped },
            }
        };
        let n = self.whole.load(Ordering::Relaxed);
        let mut note = lock(&self.note);
        if end == End::Stopped && n > 0 && note.is_empty() {
            *note = tf!("Fermata. File già copiati: {}", n);
        }
        end
    }
    pub fn bytes(&self) -> (u64, u64) {
        (self.done.load(Ordering::Relaxed), self.total.load(Ordering::Relaxed))
    }
    /// Byte al secondo, dalla partenza.
    pub fn speed(&self) -> f64 {
        let t = self.end().map_or_else(|| self.since.elapsed(), |e| e.1 - self.since);
        self.bytes().0 as f64 / t.as_secs_f64().max(0.05)
    }
    /// La cartella d'arrivo, quando si sa.
    pub fn place(&self) -> String {
        lock(&self.place).clone()
    }
}

/// La stessa domanda per tutte le copie partite insieme: si risponde una volta, vedendo ciò che
/// c'è già su ognuna.
#[derive(Clone)]
pub struct Answer {
    vote: Arc<Vote>,
    // Per i salvataggi dall'editor: ricontrollare anche prima della sostituzione.
    expected: Option<Expected>,
    who: String,
}

struct Vote {
    /// Quante macchine devono ancora guardare cosa c'è.
    left: watch::Sender<usize>,
    found: Mutex<Vec<String>>,
    /// La risposta, e quante delle cose trovate mostrava la domanda.
    said: OnceCell<(bool, usize)>,
}

impl Default for Answer {
    fn default() -> Self {
        Self::all(vec![String::new()]).remove(0)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct EditMeta {
    pub mode: Option<u32>,
    pub uid: Option<u32>,
    pub gid: Option<u32>,
}

impl EditMeta {
    fn from_attrs(a: &FileAttributes) -> Self {
        Self { mode: a.permissions, uid: a.uid, gid: a.gid }
    }

    pub fn regular(self) -> bool {
        self.mode.is_some_and(|m| m & 0o170000 == 0o100000)
    }
}

pub(crate) fn digest(bytes: &[u8]) -> [u8; 32] {
    use sha2::{Digest, Sha256};
    Sha256::digest(bytes).into()
}

fn matches_content(bytes: &[u8], hash: &[u8; 32]) -> bool {
    digest(bytes) == *hash
}

#[derive(Clone, Copy)]
struct Expected {
    size: u64,
    time: u32,
    meta: EditMeta,
    base: [u8; 32],
    local: [u8; 32],
}

impl Remote {
    pub(crate) async fn edit_meta(&self, path: &str) -> Res<(EditMeta, String)> {
        let s = self.awake().await?;
        let a = s.raw.lstat(path).await.map_err(|e| s.why(e))?.attrs;
        Ok((EditMeta::from_attrs(&a), real(&s, path).await?))
    }

    pub(crate) async fn edit_matches(self: &Arc<Self>, path: &str, size: u64, hash: &[u8; 32]) -> Res<bool> {
        let mut src = Source::open(&Spot::There(self.clone(), path.into()), size).await?;
        let mut bytes = vec![];
        while let Some(chunk) = src.chunk().await? {
            bytes.extend(chunk);
            if bytes.len() as u64 > size { return Ok(false); }
        }
        Ok(bytes.len() as u64 == size && matches_content(&bytes, hash))
    }
}

#[cfg(test)]
#[test]
fn edit_guard_checks_content_permissions_and_links() {
    let mut a = FileAttributes::empty();
    a.permissions = Some(0o100640);
    a.uid = Some(1);
    a.gid = Some(2);
    let original = EditMeta::from_attrs(&a);
    assert!(original.regular());
    a.permissions = Some(0o100600);
    assert_ne!(original, EditMeta::from_attrs(&a));
    a.permissions = Some(0o120777);
    assert!(!EditMeta::from_attrs(&a).regular());
    assert!(!matches_content(b"abc", &digest(b"xyz")));
}

impl Answer {
    /// Una per macchina, coi loro nomi.
    pub fn all(who: Vec<String>) -> Vec<Self> {
        let vote = Arc::new(Vote { left: watch::channel(who.len()).0, found: Mutex::default(), said: OnceCell::new() });
        who.into_iter().map(|who| Self { vote: vote.clone(), expected: None, who }).collect()
    }

    /// Già risposto di sì.
    pub fn yes() -> Self {
        let vote = Arc::new(Vote { left: watch::channel(1).0, found: Mutex::default(), said: OnceCell::new_with(Some((true, usize::MAX))) });
        Self { vote, expected: None, who: String::new() }
    }

    pub(crate) fn checked(size: u64, time: u32, meta: EditMeta, base: [u8; 32], local: [u8; 32]) -> Self {
        Self { expected: Some(Expected { size, time, meta, base, local }), ..Self::yes() }
    }

    async fn ask(shared: &Shared, text: String) -> bool {
        let warning = tr("I collegamenti possono indirizzare la copia al bersaglio. Permessi, proprietario, date e ACL possono cambiare.");
        shared.ask(tr("Sostituire?"), format!("{text}\n\n{warning}"), vec![], tr("Sostituisci"), true).await.is_some()
    }

    async fn replace(self, shared: &Shared, place: &str, taken: &[String], mut seen: Seen) -> bool {
        if taken.is_empty() {
            return true;
        }
        let names = taken.iter().take(6).cloned().collect::<Vec<_>>().join("\n") + if taken.len() > 6 { "\n…" } else { "" };
        let place = if self.who.is_empty() { place.to_string() } else { format!("{} · {place}", self.who) };
        let mine = tf!("In {} ci sono già:\n\n{}", place, names);
        let v = &self.vote;
        let n = {
            let mut f = lock(&v.found);
            f.push(mine.clone());
            f.len()
        };
        seen.done();
        // Una macchina lenta non ferma le altre per sempre: se arriva dopo, chiede per sé.
        let _ = tokio::time::timeout(Duration::from_secs(10), v.left.subscribe().wait_for(|n| *n == 0)).await;
        let (yes, shown) = *v
            .said
            .get_or_init(|| async {
                let all = lock(&v.found).clone();
                (Self::ask(shared, all.join("\n\n")).await, all.len())
            })
            .await;
        yes && (n <= shown || Self::ask(shared, mine).await)
    }
}

/// Dice alle altre che questa ha guardato, anche se finisce prima per un errore.
struct Seen(Option<Arc<Vote>>);

impl Seen {
    fn done(&mut self) {
        if let Some(v) = self.0.take() {
            v.left.send_modify(|n| *n -= 1);
        }
    }
}

impl Drop for Seen {
    fn drop(&mut self) {
        self.done();
    }
}

/// Come comincia il nome di un file non ancora finito.
const PIECE: &str = ".duck-";

/// I pezzi remoti che questa finestra sta scrivendo.
static LIVE: Mutex<std::collections::BTreeSet<String>> = Mutex::new(std::collections::BTreeSet::new());

/// Toglie il file a metà. Se la macchina non risponde se ne prende nota, e si toglie tornandoci.
async fn tidy(m: &Move) {
    let half = lock(&m.half).take();
    match half {
        Some(Spot::Here(p)) => drop(tokio::fs::remove_file(p).await),
        Some(Spot::There(r, p)) => {
            let gone = match r.sftp().await {
                Ok(s) => match s.raw.remove(p.clone()).await {
                    Ok(_) => true,
                    Err(e) => missing(&e),
                },
                Err(_) => false,
            };
            crate::store::piece(&r.key, &p, !gone);
            lock(&LIVE).remove(&p);
        }
        None => {}
    }
}

/// Comincia a copiare. Le domande e lo stato vanno alla sessione di `shared`.
pub fn copy(shared: &Arc<Shared>, batch: u64, from: Vec<Spot>, to: Dest, answer: Answer) -> Arc<Move> {
    start(shared, batch, from, to, answer, false)
}

/// Come `copy`, e poi toglie gli originali: solo a copia riuscita per intero, e solo ciò che si è
/// copiato davvero.
pub fn shift(shared: &Arc<Shared>, batch: u64, from: Vec<Spot>, to: Dest) -> Arc<Move> {
    start(shared, batch, from, to, Answer::default(), true)
}

fn start(shared: &Arc<Shared>, batch: u64, from: Vec<Spot>, to: Dest, answer: Answer, shift: bool) -> Arc<Move> {
    let label = match from.as_slice() {
        [one] => one.name(),
        all => tf!("{} elementi", all.len()),
    };
    let m = Arc::new(Move {
        batch,
        label,
        up: matches!(to, Dest::There(..)),
        total: AtomicU64::new(0),
        done: AtomicU64::new(0),
        since: Instant::now(),
        place: Mutex::default(),
        end: Mutex::new(None),
        stop: Notify::new(),
        asked: AtomicBool::new(false),
        firm: AtomicBool::new(false),
        whole: AtomicU64::new(0),
        note: Mutex::default(),
        half: Mutex::new(None),
    });
    shared.moving(m.clone());
    let (m2, shared) = (m.clone(), shared.clone());
    runtime().spawn(async move {
        let end = m2.guide(run(&m2, &shared, from, to, answer, shift)).await;
        tidy(&m2).await;
        *lock(&m2.end) = Some((end, Instant::now()));
        changed();
        shared.notify();
    });
    m
}

/// Una cosa da copiare, e dove rispetto alla cartella d'arrivo.
struct Item {
    from: Spot,
    rel: Vec<String>,
    dir: bool,
    size: u64,
    mode: Option<u32>,
    mtime: Option<u32>,
}

async fn run(m: &Move, shared: &Shared, from: Vec<Spot>, to: Dest, answer: Answer, take: bool) -> Res<End> {
    let seen = Seen(Some(answer.vote.clone()));
    let mut ends: Vec<Arc<Sftp>> = vec![];
    if let Dest::There(r, _) = &to {
        ends.push(r.awake().await?);
    }
    if let Some(Spot::There(r, _)) = from.first() {
        ends.push(r.awake().await?);
    }
    let to = match to {
        Dest::Here(p) => Spot::Here(p),
        Dest::There(r, p) => {
            let p = match p {
                Some(p) => p,
                None => r.cwd().await?,
            };
            rooted(&p)?;
            Spot::There(r, p)
        }
    };
    let place = match &to {
        Spot::Here(p) => p.display().to_string(),
        Spot::There(_, p) => p.clone(),
    };
    m.place.lock().unwrap_or_else(|e| e.into_inner()).clone_from(&place);

    // Ciò che non si può copiare non ferma il resto: alla fine si dice.
    let (mut items, mut bad) = (vec![], vec![]);
    let mut used = HashSet::new();
    let mut tops = HashSet::new();
    for f in from {
        let name = f.name();
        let one = match &f {
            Spot::Here(p) => p.display().to_string(),
            Spot::There(_, p) => p.clone(),
        };
        if !tops.insert(one) {
            continue;
        }
        // Un doppione, accanto all'originale: si numera anche quello.
        let mut first = 1;
        if f.sits_in(&to) {
            first = 2;
            while look(&at(&to, &[numbered(&name, first)])?).await?.is_some() {
                first += 1;
            }
        }
        // Due cose con lo stesso nome, prese in cartelle diverse: la seconda si numera.
        let name = (first..).map(|n| numbered(&name, n)).find(|n| used.insert(same(&to, n))).expect("prima o poi è libero");
        if let Err(e) = walk(f, name, &mut items, &mut bad).await {
            bad.push(e);
        }
    }
    m.total.store(items.iter().map(|i| i.size).sum(), Ordering::Relaxed);

    let mut taken = vec![];
    for i in items.iter().filter(|i| i.rel.len() == 1) {
        if look(&at(&to, &i.rel)?).await?.is_some() {
            taken.push(i.rel[0].clone());
        }
    }
    let expected = answer.expected;
    if expected.is_some() && (items.len() != 1 || items[0].dir || items[0].rel.len() != 1) {
        return Err(tf!("«{}» intanto è cambiato", place));
    }
    if !answer.replace(shared, &place, &taken, seen).await {
        return Ok(End::Stopped);
    }

    let (mut good, mut row) = (0, 0);
    let mut written = HashSet::new();
    for i in &mut items {
        if m.halting() {
            return Ok(End::Stopped);
        }
        let r = async {
            if i.dir {
                return folder(&at(&to, &i.rel)?).await;
            }
            // Dentro una cartella due nomi diversi là possono essere lo stesso nome qui.
            let last = i.rel.pop().unwrap_or_default();
            let up = i.rel.join("/");
            let name = (1..).map(|n| numbered(&last, n)).find(|n| written.insert(same(&to, &format!("{up}/{n}")))).expect("prima o poi è libero");
            i.rel.push(name);
            one(m, i, at(&to, &i.rel)?, expected).await
        }
        .await;
        match r {
            Ok(()) => {
                (good, row) = (good + 1, 0);
                m.whole.fetch_add(u64::from(!i.dir), Ordering::Relaxed);
            }
            Err(e) => {
                tidy(m).await;
                bad.push(e);
                row += 1;
                // Se manca la connessione, o il disco è pieno, insistere non serve.
                if row >= 20 || ends.iter().any(|s| s.lost()) {
                    break;
                }
            }
        }
    }
    if take && bad.is_empty() {
        if m.halting() {
            *lock(&m.note) = tr("Fermata: copiato, e gli originali sono rimasti").into();
            return Ok(End::Stopped);
        }
        // Non ci si ferma a metà: un originale potrebbe avere, per un attimo, un altro nome.
        return Ok(match m.through(tokio::spawn(async move { drop_originals(&items, &to).await })).await.map_err(|e| e.to_string())? {
            Ok(()) => End::Done,
            Err(e) => End::Failed(tf!("Copiato, ma l'originale è rimasto: {}", e)),
        });
    }
    Ok(match bad.len() {
        0 => End::Done,
        1 if good == 0 => End::Failed(bad.remove(0)),
        n => End::Failed(tf!("Non copiati: {}", n) + "\n" + &bad.iter().take(12).cloned().collect::<Vec<_>>().join("\n") + if n > 12 { "\n…" } else { "" }),
    })
}

async fn drop_originals(items: &[Item], to: &Spot) -> Res<()> {
    // Due sessioni possono essere la stessa macchina: se togliendo l'originale sparisse anche la
    // copia, sarebbero la stessa cosa.
    for i in items.iter().filter(|i| i.rel.len() == 1) {
        let copy = at(to, &i.rel)?;
        let aside = i.from.beside(&aside());
        i.from.rename(&aside).await?;
        let there = look(&copy).await;
        aside.rename(&i.from).await?;
        if there?.is_none() {
            return Err(tr("è già lì").into());
        }
    }
    // Prima i file, poi le cartelle dalla più interna: una che non si è svuotata resta.
    for i in items.iter().filter(|i| !i.dir) {
        if !i.from.same_as(i).await? {
            return Err(tf!("«{}» intanto è cambiato", i.from.name()));
        }
        i.from.remove(false).await?;
    }
    let mut dirs: Vec<&Item> = items.iter().filter(|i| i.dir).collect();
    dirs.sort_by_key(|i| std::cmp::Reverse(i.rel.len()));
    for i in dirs {
        i.from.remove(true).await?;
    }
    Ok(())
}

impl Spot {
    fn sits_in(&self, dir: &Spot) -> bool {
        match (self, dir) {
            (Spot::Here(p), Spot::Here(d)) => p.parent() == Some(d),
            (Spot::There(a, p), Spot::There(b, d)) => Arc::ptr_eq(a, b) && parent(p) == d,
            _ => false,
        }
    }

    fn beside(&self, name: &str) -> Spot {
        match self {
            Spot::Here(p) => Spot::Here(p.with_file_name(name)),
            Spot::There(r, p) => Spot::There(r.clone(), join(parent(p), name)),
        }
    }

    async fn rename(&self, to: &Spot) -> Res<()> {
        match (self, to) {
            (Spot::Here(a), Spot::Here(b)) => tokio::fs::rename(a, b).await.map_err(|e| format!("{}: {}", a.display(), told(&e))),
            (Spot::There(r, a), Spot::There(_, b)) => {
                let s = r.sftp().await?;
                s.raw.rename(a.clone(), b.clone()).await.map(drop).map_err(|e| format!("{a}: {}", s.why(e)))
            }
            _ => unreachable!("sempre accanto a sé"),
        }
    }

    async fn remove(&self, dir: bool) -> Res<()> {
        match self {
            Spot::Here(p) => if dir { tokio::fs::remove_dir(p).await } else { tokio::fs::remove_file(p).await }.map_err(|e| format!("{}: {}", p.display(), told(&e))),
            Spot::There(r, p) => {
                let s = r.sftp().await?;
                if dir { s.raw.rmdir(p.clone()).await } else { s.raw.remove(p.clone()).await }.map(drop).map_err(|e| format!("{p}: {}", s.why(e)))
            }
        }
    }

    /// È ancora quello che si è copiato? Di un collegamento conta solo la grandezza di dove porta.
    async fn same_as(&self, i: &Item) -> Res<bool> {
        let secs = |t: std::io::Result<std::time::SystemTime>| t.ok().and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok()).map(|t| t.as_secs() as u32);
        let (size, mtime, link) = match self {
            Spot::Here(p) => {
                let bad = |e: std::io::Error| format!("{}: {}", p.display(), told(&e));
                let d = tokio::fs::metadata(p).await.map_err(bad)?;
                (Some(d.len()), secs(d.modified()), tokio::fs::symlink_metadata(p).await.map_err(bad)?.is_symlink())
            }
            Spot::There(r, p) => {
                let s = r.sftp().await?;
                let bad = |e| format!("{p}: {}", s.why(e));
                let a = s.raw.stat(p.clone()).await.map_err(bad)?.attrs;
                (a.size, a.mtime, s.raw.lstat(p.clone()).await.map_err(bad)?.attrs.file_type().is_symlink())
            }
        };
        Ok(size.is_none_or(|n| n == i.size) && (link || i.mtime.is_none() || mtime == i.mtime))
    }
}

/// `x.txt`, `x (2).txt`, `x (3).txt`…
fn numbered(name: &str, n: usize) -> String {
    match name.rsplit_once('.') {
        _ if n == 1 => name.into(),
        Some((a, b)) if !a.is_empty() => format!("{a} ({n}).{b}"),
        _ => format!("{name} ({n})"),
    }
}

/// Due nomi uguali per chi li riceve danno lo stesso testo.
fn same(to: &Spot, name: &str) -> String {
    match to {
        Spot::There(..) => name.into(),
        Spot::Here(_) => {
            let s = name.split('/').map(|n| local_name(n).unwrap_or_default()).collect::<Vec<_>>().join("/");
            if cfg!(any(windows, target_os = "macos")) { s.to_lowercase() } else { s }
        }
    }
}

/// Il posto di un elemento dentro la cartella d'arrivo.
fn at(dir: &Spot, rel: &[String]) -> Res<Spot> {
    Ok(match dir {
        Spot::Here(p) => {
            let mut p = p.clone();
            for n in rel {
                p.push(local_name(n).ok_or_else(|| tf!("«{}» non è un nome valido qui", clean(n)))?);
            }
            Spot::Here(p)
        }
        Spot::There(r, p) => Spot::There(r.clone(), rel.iter().fold(p.clone(), |p, n| join(&p, n))),
    })
}

/// Un nome scelto dal server, reso innocuo per questo computer. Su Windows `..\x`, `C:x` e `nul`
/// uscirebbero dalla cartella o finirebbero su un dispositivo.
fn local_name(n: &str) -> Option<String> {
    if n.is_empty() || n == "." || n == ".." || n.contains(['/', '\0']) {
        return None;
    }
    if !cfg!(windows) {
        return Some(n.into());
    }
    let s: String = n.chars().map(|c| if c.is_control() || "\\:*?\"<>|".contains(c) { '_' } else { c }).collect();
    let s = s.trim_end_matches(['.', ' ']).to_string();
    let stem = s.split('.').next().unwrap_or("").trim_end().to_uppercase();
    let device = ["CON", "PRN", "AUX", "NUL"].contains(&stem.as_str())
        || (stem.chars().count() == 4 && (stem.starts_with("COM") || stem.starts_with("LPT")));
    Some(if s.is_empty() || device { format!("_{s}") } else { s })
}

/// Tutto ciò che c'è sotto. Dentro le cartelle i collegamenti ad altre cartelle non si seguono:
/// potrebbero tornare indietro all'infinito.
async fn walk(top: Spot, name: String, out: &mut Vec<Item>, bad: &mut Vec<String>) -> Res<()> {
    match top {
        Spot::Here(top) => {
            top.file_name().ok_or_else(|| tf!("«{}» non si può copiare", top.display()))?;
            let mut todo = vec![(top, vec![name])];
            while let Some((path, rel)) = todo.pop() {
                let why = |e: std::io::Error| format!("{}: {}", path.display(), told(&e));
                let d = match tokio::fs::metadata(&path).await {
                    Ok(d) => d,
                    Err(e) => {
                        bad.push(why(e));
                        continue;
                    }
                };
                if d.is_dir() {
                    if rel.len() > 1 && tokio::fs::symlink_metadata(&path).await.is_ok_and(|m| m.is_symlink()) {
                        continue;
                    }
                    match tokio::fs::read_dir(&path).await {
                        Ok(mut r) => {
                            while let Some(e) = r.next_entry().await.map_err(why)? {
                                let mut rel = rel.clone();
                                rel.push(e.file_name().to_string_lossy().into_owned());
                                todo.push((e.path(), rel));
                            }
                        }
                        Err(e) => bad.push(why(e)),
                    }
                } else if !d.is_file() {
                    continue;
                }
                #[cfg(unix)]
                let mode = Some(std::os::unix::fs::PermissionsExt::mode(&d.permissions()));
                #[cfg(not(unix))]
                let mode = None;
                let mtime = d.modified().ok().and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok()).and_then(|t| u32::try_from(t.as_secs()).ok());
                out.push(Item { from: Spot::Here(path), rel, dir: d.is_dir(), size: if d.is_dir() { 0 } else { d.len() }, mode, mtime });
            }
        }
        Spot::There(r, top) => {
            rooted(&top)?;
            let s = r.sftp().await?;
            let a = s.raw.stat(top.clone()).await.map_err(|e| format!("{top}: {}", s.why(e)))?.attrs;
            let t = a.file_type();
            if a.permissions.is_some() && t.is_other() {
                return Err(tf!("«{}» non si può copiare", top));
            }
            let e = Entry { name, dir: t.is_dir(), link: false, odd: false, size: a.size.unwrap_or(0), mode: a.permissions, mtime: a.mtime };
            let rel = vec![e.name.clone()];
            let mut todo = vec![(top, rel, e)];
            while let Some((path, rel, e)) = todo.pop() {
                if e.odd {
                    continue;
                }
                if e.dir {
                    if e.link {
                        continue;
                    }
                    match list(&s, &path).await {
                        Ok(l) => {
                            for x in l {
                                let mut rel = rel.clone();
                                rel.push(x.name.clone());
                                todo.push((join(&path, &x.name), rel, x));
                            }
                        }
                        Err(e) if s.lost() => return Err(e),
                        Err(e) => bad.push(e),
                    }
                }
                out.push(Item { from: Spot::There(r.clone(), path), rel, dir: e.dir, size: if e.dir { 0 } else { e.size }, mode: e.mode.filter(|_| !e.link), mtime: e.mtime });
            }
        }
    }
    Ok(())
}

/// Cosa c'è già in quel posto.
async fn look(at: &Spot) -> Res<Option<FileAttributes>> {
    match at {
        Spot::Here(p) => Ok(tokio::fs::metadata(p).await.ok().map(|_| FileAttributes::empty())),
        Spot::There(r, p) => {
            let s = r.sftp().await?;
            match s.raw.stat(p.clone()).await {
                Ok(a) => Ok(Some(a.attrs)),
                Err(e) if missing(&e) => Ok(None),
                Err(e) => Err(format!("{p}: {}", s.why(e))),
            }
        }
    }
}

async fn folder(at: &Spot) -> Res<()> {
    match at {
        Spot::Here(p) => tokio::fs::create_dir_all(p).await.map_err(|e| format!("{}: {}", p.display(), told(&e))),
        Spot::There(r, p) => {
            let s = r.sftp().await?;
            match s.raw.mkdir(p.clone(), FileAttributes::empty()).await {
                Ok(_) => Ok(()),
                Err(e) => match s.raw.stat(p.clone()).await {
                    Ok(a) if a.attrs.file_type().is_dir() => Ok(()),
                    _ => Err(format!("{p}: {}", s.why(e))),
                },
            }
        }
    }
}

/// Un file. Si scrive accanto con un altro nome e si mette al suo posto solo alla fine: chi lo sta
/// usando non lo vede mai a metà, e fermandosi quello di prima è ancora lì.
async fn one(m: &Move, i: &Item, to: Spot, expected: Option<Expected>) -> Res<()> {
    let mut src = Source::open(&i.from, i.size).await?;
    match to {
        Spot::Here(to) => {
            let bad = |e: std::io::Error| format!("{}: {}", to.display(), told(&e));
            // Attraverso un collegamento si sostituisce il file a cui porta, non il collegamento.
            let old = tokio::fs::canonicalize(&to).await.ok();
            let to = old.as_ref().unwrap_or(&to);
            let part = beside(to);
            let mut o = tokio::fs::OpenOptions::new();
            o.write(true).create_new(true);
            // Una chiave privata resta privata, già mentre arriva.
            #[cfg(unix)]
            o.mode(i.mode.map_or(0o666, |m| m & 0o777));
            let mut f = o.open(&part).await.map_err(bad)?;
            *lock(&m.half) = Some(Spot::Here(part.clone()));
            while let Some(b) = src.chunk().await? {
                f.write_all(&b).await.map_err(bad)?;
                m.done.fetch_add(b.len() as u64, Ordering::Relaxed);
            }
            f.flush().await.map_err(bad)?;
            // Chi si sostituisce tiene i suoi permessi.
            #[cfg(unix)]
            if old.is_some()
                && let Ok(d) = tokio::fs::metadata(to).await
            {
                let _ = f.set_permissions(d.permissions()).await;
            }
            if let Some(t) = i.mtime {
                let f = f.into_std().await;
                let _ = tokio::task::spawn_blocking(move || f.set_modified(std::time::UNIX_EPOCH + Duration::from_secs(t.into()))).await;
            }
            m.through(tokio::fs::rename(&part, to)).await.map_err(bad)?;
            *lock(&m.half) = None;
        }
        Spot::There(r, to) => {
            let s = r.sftp().await?;
            let bad = |e| format!("{to}: {}", s.why(e));
            // Attraverso un collegamento si sostituisce il file a cui porta, non il collegamento.
            let old = match s.raw.stat(to.clone()).await {
                Ok(a) => Some(a.attrs),
                Err(e) if missing(&e) && expected.is_none() => None,
                Err(e) => return Err(bad(e)),
            };
            let verify = |a: &FileAttributes| {
                if expected.is_some_and(|e| a.size != Some(e.size) || a.mtime != Some(e.time) || !e.meta.regular() || EditMeta::from_attrs(a) != e.meta) {
                    return Err(tf!("«{}» intanto è cambiato", to));
                }
                Ok(())
            };
            if let Some(a) = &old {
                verify(a)?;
            }
            let resolved = if old.is_some() { real(&s, &to).await? } else { to.clone() };
            if expected.is_some() && resolved != to {
                return Err(tf!("«{}» intanto è cambiato", to));
            }
            let to = resolved;
            let part = join(parent(&to), &aside());
            let mut new = FileAttributes::empty();
            new.permissions = i.mode.map(|m| m & 0o777);
            let h = s.raw.open(part.clone(), OpenFlags::CREATE | OpenFlags::EXCLUDE | OpenFlags::WRITE, new).await.map_err(bad)?.handle;
            lock(&LIVE).insert(part.clone());
            *lock(&m.half) = Some(Spot::There(r.clone(), part.clone()));
            // Di una copia lunga si prende nota subito: l'app può chiudersi a metà.
            let (since, mut noted) = (Instant::now(), false);
            let (mut wait, mut off): (VecDeque<PendingWrite>, u64) = (VecDeque::new(), 0);
            while let Some(b) = src.chunk().await? {
                if !noted && since.elapsed() > Duration::from_secs(1) {
                    noted = true;
                    crate::store::piece(&r.key, &part, true);
                }
                for b in b.chunks(s.write) {
                    if wait.len() >= WINDOW {
                        wait.pop_front().expect("appena contate").await.map_err(bad)?;
                    }
                    wait.push_back(s.raw.write_nowait(&h, off, b).map_err(bad)?);
                    off += b.len() as u64;
                    m.done.fetch_add(b.len() as u64, Ordering::Relaxed);
                }
            }
            for w in wait {
                w.await.map_err(bad)?;
            }
            let mut a = FileAttributes::empty();
            (a.atime, a.mtime) = (i.mtime, i.mtime);
            let _ = s.raw.fsetstat(h.clone(), a).await;
            if let Some(old) = &old {
                // Permessi e proprietario restano quelli del file che si sostituisce.
                let mut a = FileAttributes::empty();
                a.permissions = old.permissions.map(|m| m & 0o7777);
                let _ = s.raw.fsetstat(h.clone(), a).await;
                let mut a = FileAttributes::empty();
                (a.uid, a.gid) = (old.uid, old.gid);
                let _ = s.raw.fsetstat(h.clone(), a).await;
            }
            s.raw.close(h).await.map_err(bad)?;
            if let Some(e) = expected {
                // Verifica anche il contenuto realmente trasferito e gli attributi
                // effettivi: fsetstat può fallire o essere ignorato dal server.
                let staged = s.raw.lstat(part.clone()).await.map_err(bad)?.attrs;
                if EditMeta::from_attrs(&staged) != e.meta || staged.size != Some(i.size)
                    || !r.edit_matches(&part, i.size, &e.local).await?
                    || !r.edit_matches(&to, e.size, &e.base).await?
                    || real(&s, &to).await? != to
                {
                    return Err(tf!("«{}» intanto è cambiato", to));
                }
                verify(&s.raw.lstat(to.clone()).await.map_err(bad)?.attrs)?;
            }
            // Da qui non ci si ferma a metà: il file di prima potrebbe essere già da parte.
            *lock(&m.half) = None;
            let key = r.key.clone();
            m.through(tokio::spawn(async move {
                let r = swap(&s, &part, &to, old.is_some()).await;
                let gone = r.is_ok() || s.raw.remove(part.clone()).await.is_ok();
                if noted || !gone {
                    crate::store::piece(&key, &part, !gone);
                }
                lock(&LIVE).remove(&part);
                r
            }))
            .await
            .map_err(|e| e.to_string())??;
        }
    }
    Ok(())
}

/// Mette il file nuovo al posto del vecchio, che non si perde qualunque cosa vada storta.
async fn swap(s: &Sftp, part: &str, to: &str, old: bool) -> Res<()> {
    let bad = |e| format!("{to}: {}", s.why(e));
    if s.posix {
        match s.raw.posix_rename(part, to).await {
            Ok(_) => return Ok(()),
            Err(Error::Status(e)) if e.status_code == StatusCode::OpUnsupported => {}
            Err(e) => return Err(bad(e)),
        }
    }
    if !old {
        return s.raw.rename(part, to).await.map(drop).map_err(bad);
    }
    let away = join(parent(to), &aside());
    s.raw.rename(to, away.clone()).await.map_err(bad)?;
    if let Err(e) = s.raw.rename(part, to).await {
        let e = bad(e);
        return Err(match s.raw.rename(away.clone(), to).await {
            Ok(_) => e,
            Err(_) => tf!("{}. Il file di prima è in {}", e, away),
        });
    }
    let _ = s.raw.remove(away).await;
    Ok(())
}

/// Un errore di questo computer, nella lingua dell'app quando è uno dei soliti.
fn told(e: &std::io::Error) -> String {
    use std::io::ErrorKind as K;
    match e.kind() {
        K::NotFound => tr("non esiste").into(),
        K::PermissionDenied => tr("permesso negato").into(),
        K::StorageFull => tr("disco pieno").into(),
        _ => e.to_string(),
    }
}

fn beside(p: &Path) -> PathBuf {
    p.with_file_name(aside())
}

/// Un nome provvisorio, sempre diverso: più macchine di un gruppo possono avere la stessa cartella
/// condivisa, e scrivere insieme lo stesso file.
fn aside() -> String {
    use std::hash::{BuildHasher, Hasher};
    format!("{PIECE}{:016x}", std::hash::RandomState::new().build_hasher().finish())
}

enum Source {
    Here(tokio::fs::File, PathBuf),
    There { s: Arc<Sftp>, h: SftpHandle, path: String, wait: VecDeque<(u64, JoinHandle<Result<Data, Error>>)>, next: u64, size: u64, over: bool },
}

impl Source {
    async fn open(at: &Spot, size: u64) -> Res<Self> {
        match at {
            Spot::Here(p) => Ok(Self::Here(tokio::fs::File::open(p).await.map_err(|e| format!("{}: {}", p.display(), told(&e)))?, p.clone())),
            Spot::There(r, p) => {
                let s = r.sftp().await?;
                let h = s.raw.open(p.clone(), OpenFlags::READ, FileAttributes::empty()).await.map_err(|e| format!("{p}: {}", s.why(e)))?.handle;
                Ok(Self::There { s, h, path: p.clone(), wait: VecDeque::new(), next: 0, size, over: false })
            }
        }
    }

    /// Il pezzo che segue, nell'ordine; `None` alla fine.
    async fn chunk(&mut self) -> Res<Option<Vec<u8>>> {
        match self {
            Self::Here(f, path) => {
                let mut b = vec![0; 256 * 1024];
                let n = f.read(&mut b).await.map_err(|e| format!("{}: {}", path.display(), told(&e)))?;
                b.truncate(n);
                Ok((n > 0).then_some(b))
            }
            Self::There { s, h, path, wait, next, size, over } => {
                if *over {
                    return Ok(None);
                }
                // Oltre la dimensione dichiarata si va avanti uno per volta: può essere cresciuto,
                // o essere uno di quelli di /proc, che dicono di essere vuoti.
                while wait.is_empty() || (wait.len() < WINDOW && *next < *size) {
                    let (s, h, off) = (s.clone(), h.clone(), *next);
                    *next += u64::from(s.read);
                    wait.push_back((off, tokio::spawn(async move { s.raw.read(h, off, s.read).await })));
                }
                let (off, r) = wait.pop_front().expect("appena riempita");
                let bad = |e| format!("{path}: {}", s.why(e));
                let mut data = match r.await.map_err(|e| e.to_string())? {
                    Ok(d) => d.data,
                    Err(e) if eof(&e) => vec![],
                    Err(e) => return Err(bad(e)),
                };
                // Il server può dare meno di quanto chiesto senza essere alla fine.
                while !data.is_empty() && data.len() < s.read as usize {
                    match s.raw.read(h.clone(), off + data.len() as u64, s.read - data.len() as u32).await {
                        Ok(d) if d.data.is_empty() => break,
                        Ok(d) => data.extend(d.data),
                        Err(e) if eof(&e) => break,
                        Err(e) => return Err(bad(e)),
                    }
                }
                *over = data.len() < s.read as usize;
                Ok((!data.is_empty()).then_some(data))
            }
        }
    }
}

impl Drop for Source {
    fn drop(&mut self) {
        if let Self::There { s, h, .. } = self {
            let (s, h) = (s.clone(), std::mem::take(h));
            tokio::spawn(async move { drop(s.raw.close(h).await) });
        }
    }
}

// ---- questo computer ----

/// Dove finisce ciò che si scarica senza dire dove.
pub fn downloads() -> PathBuf {
    // La cartella dell'app che si vede in «File».
    #[cfg(target_os = "ios")]
    return PathBuf::from(std::env::var_os("HOME").unwrap_or_default()).join("Documents");
    #[cfg(not(target_os = "ios"))]
    personal("Downloads", "XDG_DOWNLOAD_DIR").unwrap_or_else(|p| p)
}

/// Dove finisce ciò che si trascina fuori dalla finestra.
pub fn desktop() -> PathBuf {
    #[cfg(windows)]
    if let Some(d) = known_desktop() {
        return d;
    }
    personal("Desktop", "XDG_DESKTOP_DIR").unwrap_or_else(|_| downloads())
}

/// Su Windows la scrivania può stare altrove, per esempio in OneDrive: lo sa solo il sistema.
#[cfg(windows)]
fn known_desktop() -> Option<PathBuf> {
    use std::os::windows::ffi::OsStringExt;
    #[repr(C)]
    struct Guid(u32, u16, u16, [u8; 8]);
    #[link(name = "shell32")]
    unsafe extern "system" {
        fn SHGetKnownFolderPath(id: *const Guid, flags: u32, token: *mut std::ffi::c_void, out: *mut *mut u16) -> i32;
    }
    #[link(name = "ole32")]
    unsafe extern "system" {
        fn CoTaskMemFree(p: *mut std::ffi::c_void);
    }
    let id = Guid(0xB4BF_CC3A, 0xDB2C, 0x424C, [0xB0, 0x29, 0x7F, 0xE9, 0x9A, 0x87, 0xC6, 0x41]);
    let mut p = std::ptr::null_mut();
    // SAFETY: il sistema scrive in `p` una stringa terminata da zero, da liberare anche se fallisce.
    unsafe {
        let ok = SHGetKnownFolderPath(&id, 0, std::ptr::null_mut(), &mut p) == 0 && !p.is_null();
        let path = ok.then(|| {
            let n = (0..).take_while(|i| *p.add(*i) != 0).count();
            PathBuf::from(std::ffi::OsString::from_wide(std::slice::from_raw_parts(p, n)))
        });
        CoTaskMemFree(p.cast());
        path.filter(|d| d.is_dir())
    }
}

/// Una cartella personale; se non c'è, quella che le contiene.
fn personal(name: &str, xdg: &str) -> Result<PathBuf, PathBuf> {
    let var = |k: &str| std::env::var_os(k).filter(|v| !v.is_empty()).map(PathBuf::from);
    let home = var(if cfg!(windows) { "USERPROFILE" } else { "HOME" }).unwrap_or_else(|| ".".into());
    if cfg!(target_os = "linux") {
        let conf = var("XDG_CONFIG_HOME").unwrap_or_else(|| home.join(".config")).join("user-dirs.dirs");
        let text = std::fs::read_to_string(conf).unwrap_or_default();
        let dir = text.lines().find_map(|l| l.trim().strip_prefix(xdg)?.strip_prefix('=')).map(|d| d.trim_matches('"'));
        if let Some(d) = dir {
            let d = d.strip_prefix("$HOME/").map_or_else(|| PathBuf::from(d), |r| home.join(r));
            if d.is_dir() {
                return Ok(d);
            }
        }
    }
    let d = home.join(name);
    if d.is_dir() { Ok(d) } else { Err(home) }
}

/// La cartella in cui sta un processo di questo computer.
pub fn folder_of(pid: u32) -> Option<PathBuf> {
    #[cfg(any(target_os = "linux", target_os = "android"))]
    return std::fs::read_link(format!("/proc/{pid}/cwd")).ok().filter(|p| p.is_dir());
    #[cfg(target_os = "macos")]
    {
        // SAFETY: la struttura è di soli numeri e array, e il sistema ne scrive al più `size` byte.
        let info = unsafe {
            let mut i: libc::proc_vnodepathinfo = std::mem::zeroed();
            let size = size_of::<libc::proc_vnodepathinfo>() as i32;
            let n = libc::proc_pidinfo(pid as i32, libc::PROC_PIDVNODEPATHINFO, 0, (&raw mut i).cast(), size);
            (n == size).then_some(i)
        }?;
        let bytes: Vec<u8> = info.pvi_cdir.vip_path.iter().flatten().take_while(|c| **c != 0).map(|c| *c as u8).collect();
        use std::os::unix::ffi::OsStringExt;
        return Some(PathBuf::from(std::ffi::OsString::from_vec(bytes))).filter(|p| p.is_dir());
    }
    #[cfg(not(any(target_os = "linux", target_os = "android", target_os = "macos")))]
    {
        let _ = pid;
        None
    }
}

/// Un programma di Windows, col percorso intero: col solo nome si cercherebbe prima accanto a
/// DuckTerm, che può stare nella cartella dei download.
pub fn system(name: &str) -> PathBuf {
    let root = std::env::var_os("SystemRoot").filter(|r| !r.is_empty()).unwrap_or_else(|| r"C:\Windows".into());
    PathBuf::from(root).join(name)
}

/// `1,4 MB`: le dimensioni come le mostra un gestore di file.
pub fn size(n: u64) -> String {
    const UNITS: [&str; 5] = ["B", "KB", "MB", "GB", "TB"];
    let (mut x, mut k) = (n as f64, 0);
    // Tre cifre bastano: a 1000 si passa all'unità dopo, che è di 1024.
    while x >= 999.5 && k + 1 < UNITS.len() {
        x /= 1024.0;
        k += 1;
    }
    let digits = if k == 0 || x >= 99.95 { 0 } else if x >= 9.995 { 1 } else { 2 };
    let n = format!("{x:.digits$}");
    let n = if digits > 0 { n.trim_end_matches('0').trim_end_matches('.') } else { &n };
    format!("{n} {}", UNITS[k])
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Ciò che si legge alla fine è ciò che è successo, in qualunque momento si sia premuto «Ferma».
    #[test]
    fn a_stopped_move_says_what_really_happened() {
        const N: usize = 30;
        let (_, shared) = crate::term::new(&eframe::egui::Context::default(), 50, crate::schemes::pick("", true));
        let count = |d: &Path| std::fs::read_dir(d).unwrap().flatten().filter(|e| !e.file_name().to_string_lossy().starts_with(PIECE)).count();
        let (mut done, mut stopped) = (0, 0);
        for round in 0..60u64 {
            let root = std::env::temp_dir().join(format!("duck-ferma-{}-{round}", std::process::id()));
            let (a, b) = (root.join("a"), root.join("b"));
            std::fs::create_dir_all(&a).unwrap();
            std::fs::create_dir_all(&b).unwrap();
            let from: Vec<Spot> = (0..N).map(|i| a.join(format!("{i}.txt"))).inspect(|p| std::fs::write(p, "contenuto").unwrap()).map(Spot::Here).collect();
            let m = shift(&shared, 1, from, Dest::Here(b.clone()));
            std::thread::sleep(Duration::from_micros(round * 400));
            m.stop();
            let since = Instant::now();
            while m.end().is_none() {
                assert!(since.elapsed() < Duration::from_secs(20), "non finisce");
                std::thread::sleep(Duration::from_millis(1));
            }
            let seen = (count(&a), count(&b));
            std::thread::sleep(Duration::from_millis(15));
            assert_eq!((count(&a), count(&b)), seen, "detta finita, e invece va avanti: giro {round}");
            match m.end().unwrap().0 {
                End::Done => {
                    assert_eq!(seen, (0, N));
                    done += 1;
                }
                End::Stopped => {
                    assert_eq!(seen.0, N, "fermata: gli originali ci sono tutti");
                    assert_eq!(seen.1 as u64, m.whole.load(Ordering::Relaxed));
                    assert!(seen.1 == 0 || !lock(&m.note).is_empty());
                    stopped += 1;
                }
                End::Failed(e) => panic!("{e}"),
            }
            std::fs::remove_dir_all(root).unwrap();
        }
        assert!(stopped > 0, "{done} finite, {stopped} fermate");
        println!("{done} finite, {stopped} fermate");
    }

    #[test]
    fn undo_deadline_is_shared_by_the_whole_selection() {
        let (_, shared) = crate::term::new(&eframe::egui::Context::default(), 50, crate::schemes::pick("", true));
        let b = Browser::new(Machine::Here(shared.clone()), shared);
        let start = Instant::now() - Duration::from_secs(4);
        let id = changed();
        lock(&GOING).push(Going { id, end: b.end.clone(), paths: vec!["/one".into()], since: start, sure: false });
        let sandbox = std::env::temp_dir().join(format!("duck-regret-{}", std::process::id()));
        b.discard(sandbox.display().to_string(), vec![Entry { name: "two".into(), size: 0, dir: false, link: false, odd: false, mode: None, mtime: None }]);
        let times: Vec<_> = lock(&GOING).iter().filter(|g| g.end.alike(&b.end)).map(|g| g.since).collect();
        let shown = b.going().unwrap();
        b.restore();
        assert_eq!(times.len(), 2);
        assert_eq!(times[0], times[1]);
        assert_eq!(shown.0, 2);
        assert!(b.leaving().is_empty());
    }

    #[test]
    fn names_that_pass_from_one_to_the_next() {
        let p = |v: &[(&str, &str)]| v.iter().map(|(a, b)| (format!("/{a}"), format!("/{b}"))).collect::<Vec<_>>();
        assert_eq!(steps(p(&[("a", "b"), ("c", "c")])), (p(&[("a", "b")]), 0));
        let (s, first) = steps(p(&[("1", "2"), ("2", "3")]));
        assert_eq!((s.len(), first), (4, 2));
        assert_eq!(outcome(&s, first, 4), Ok(p(&[("1", "2"), ("2", "3")])));
        // Fermandosi a metà si torna a com'era, partendo dall'ultimo.
        let back = outcome(&s, first, 3).unwrap_err();
        assert_eq!((back[0].0.as_str(), back[2].1.as_str()), ("/2", "/1"));
    }

    #[test]
    fn a_tab_never_gets_the_folder_of_another() {
        let all = Arc::<Shells>::default();
        let (a, b) = (all.enter(), all.enter());
        let some = |d: &str| Ok(Some(d.to_string()));
        // La seconda non è ancora partita, poi sì.
        assert_eq!((a.place("10 /usr"), b.place("10 /usr")), (Err(()), Err(())));
        assert_eq!(a.place("20 /etc\n10 /usr"), some("/usr"));
        drop(a);
        // La prima sta finendo, e della seconda non si sa ancora il processo.
        assert_eq!(b.place("10 /usr\n20 /etc"), Err(()));
        assert_eq!(b.place("20 /etc"), some("/etc"));
        assert_eq!(b.place("10 /usr\n20 /var"), some("/var"));
        assert_eq!(b.place(""), Ok(None));
    }

    #[test]
    fn paths() {
        assert_eq!((parent("/a/b"), parent("/a"), parent("/"), parent("/a/b/")), ("/a", "/", "/", "/a"));
        assert_eq!((leaf("/a/b"), leaf("/a/b/"), leaf("x")), ("b", "b", "x"));
        assert_eq!((join("/", "x"), join("/a", "x")), ("/x".into(), "/a/x".into()));
    }

    #[test]
    fn a_name_from_the_server_stays_in_its_folder() {
        for n in ["", ".", "..", "a/b", "/etc/passwd", "../x"] {
            assert!(local_name(n).is_none(), "{n}");
        }
        assert!(local_name("due punti: sì").is_some());
        assert!(at(&Spot::Here("/tmp".into()), &["ok".into(), "..".into()]).is_err());
    }

    #[test]
    fn the_same_name_twice() {
        assert_eq!([numbered("a.txt", 1), numbered("a.txt", 2), numbered(".bashrc", 2), numbered("log", 3)], ["a.txt", "a (2).txt", ".bashrc (2)", "log (3)"]);
    }

    #[test]
    fn sizes() {
        assert_eq!([size(0), size(999), size(1024), size(1536), size(1_440_000), size(12_900_000), size(250_000_000), size(1 << 30)], ["0 B", "999 B", "1 KB", "1.5 KB", "1.37 MB", "12.3 MB", "238 MB", "1 GB"]);
    }
}
