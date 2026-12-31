//! Ciò che resta da una volta all'altra: le schede aperte e il testo delle loro console, fino a
//! `clear`. Con una cassaforte sta cifrato verso la sua chiave pubblica: si scrive anche a
//! cassaforte chiusa, si rilegge solo aprendola. Senza, sono file leggibili solo dall'utente.

use std::fs::File;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{Sender, channel};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant, SystemTime};

use alacritty_terminal::Term;
use alacritty_terminal::event::EventListener;
use alacritty_terminal::grid::{Dimensions, Scroll};
use alacritty_terminal::index::{Column, Line};
use alacritty_terminal::term::TermMode;
use alacritty_terminal::term::cell::{Cell, Flags};
use alacritty_terminal::vte::ansi::{Color, Processor, StdSyncHandler};
use serde::{Deserialize, Serialize};

use crate::layout::Node;
use crate::model::{Kind, Profile};
use crate::store;
use crate::term::Screen;
use crate::vault::{Lid, TABS_BEFORE, Vault, write_atomic};

/// Oltre, delle righe più vecchie si fa a meno.
const MOST: usize = 4 * 1024 * 1024;
const LOGS: usize = 100;
const AGE: Duration = Duration::from_secs(90 * 24 * 3600);

// ---- le schede ----

#[derive(Deserialize, Default, Clone)]
#[serde(default)]
pub struct Saved {
    pub tabs: Vec<Old>,
    pub wins: Vec<OldWin>,
    pub active: usize,
    /// Quante connessioni aspettano che si apra la cassaforte.
    pub waiting: usize,
}

#[derive(Deserialize, Clone)]
pub struct Old {
    pub id: u64,
    pub page: What,
}

#[derive(Deserialize, Clone)]
pub enum What {
    Group(String),
    Term { profile: Box<Profile>, group: String, log: String, parked: bool },
}

#[derive(Serialize, Deserialize, Clone)]
pub struct OldWin {
    pub root: Node,
    pub focus: u64,
    pub big: Option<u64>,
    pub fit: bool,
}

// Il formato completo resta leggibile anche per le schede delle versioni precedenti.
// Per scriverlo serve invece una scelta esplicita, solo sul percorso cifrato.
#[derive(Serialize)]
struct Snapshot<'a> {
    tabs: Vec<TabView<'a>>,
    wins: &'a [OldWin],
    active: usize,
    waiting: usize,
}

#[derive(Serialize)]
struct TabView<'a> {
    id: u64,
    page: PageView<'a>,
}

#[derive(Serialize)]
enum PageView<'a> {
    Group(&'a str),
    Term { profile: ProfileView<'a>, group: &'a str, log: &'a str, parked: bool },
}

#[derive(Serialize)]
#[serde(untagged)]
enum ProfileView<'a> {
    Full(&'a Profile),
    Network { kind: Kind, host: &'a str, port: u16, user: &'a str },
    Local { kind: Kind, port: u16, cwd: &'a str },
    Serial { kind: Kind, port: u16, device: &'a str, baud: u32, data_bits: u8, stop_bits: u8, parity: char, flow: char },
}

impl Saved {
    fn snapshot(&self, sealed: bool) -> Snapshot<'_> {
        let tabs = self.tabs.iter().map(|t| {
            let page = match &t.page {
                What::Group(g) => PageView::Group(g),
                What::Term { profile: p, group, log, parked } => {
                    let kind = p.kind;
                    let profile = match kind {
                        _ if sealed => ProfileView::Full(p),
                        Kind::Local => ProfileView::Local { kind, port: p.port, cwd: &p.cwd },
                        Kind::Serial => ProfileView::Serial {
                            kind, port: p.port, device: &p.device, baud: p.baud, data_bits: p.data_bits,
                            stop_bits: p.stop_bits, parity: p.parity, flow: p.flow,
                        },
                        Kind::Ssh | Kind::Telnet | Kind::Raw => ProfileView::Network { kind, host: &p.host, port: p.port, user: &p.user },
                    };
                    PageView::Term { profile, group, log, parked: *parked }
                }
            };
            TabView { id: t.id, page }
        }).collect();
        Snapshot { tabs, wins: &self.wins, active: self.active, waiting: self.waiting }
    }
}

impl Serialize for Saved {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        self.snapshot(false).serialize(serializer)
    }
}

// ---- i testi ----

/// Il testo di una console: di quale connessione, e quale fra i suoi.
#[derive(Clone, PartialEq, Debug)]
pub struct Log {
    conn: String,
    pub id: String,
    /// A cassaforte chiusa il testo di prima non si legge: intanto si scrive un pezzo in più.
    part: u32,
    pub sealed: bool,
}

impl Log {
    pub fn part(&self) -> u32 {
        self.part
    }
}

/// Due connessioni con la stessa destinazione hanno la stessa storia. Il nome del file non la dice.
fn conn(p: &Profile) -> String {
    let what = match p.kind {
        Kind::Local => format!("local|{}", p.command),
        Kind::Serial => format!("serial|{}", p.device),
        k => format!("{k:?}|{}|{}", p.user, p.host),
    };
    store::machine(&what, "", if p.kind == Kind::Local { 0 } else { p.port }).chars().take(24).collect()
}

enum Job {
    Text(Screen, Log, Option<Arc<Lid>>),
    Tabs(Vec<u8>, usize, Option<Arc<Lid>>),
    Forget(Option<Log>),
    /// I testi scritti in chiaro prima che ci fosse una cassaforte.
    Seal(Arc<Lid>),
    Done(Sender<()>),
}

/// Com'è andata a rileggere le schede dell'ultima volta.
pub enum Past {
    Nothing,
    Whole(Saved),
    /// Le ultime sono rovinate: queste sono quelle riaperte la volta prima.
    Before(Saved),
    /// Rovinate, e non c'è altro. Il file resta da parte.
    Lost,
    /// Ci sono ma non si leggono: non ci si scrive sopra.
    Unreadable(String),
}

const DAMAGED: &str = "damaged";

/// `vault`: quelle cifrate. Quelle in chiaro le può aver scritte chiunque.
fn past(dir: &Path, vault: Option<&Vault>) -> Past {
    let (name, before) = if vault.is_some() { ("tabs.duck", TABS_BEFORE) } else { ("tabs.json", "tabs.before.json") };
    let open = |raw: &[u8]| -> Option<Saved> {
        match vault {
            Some(v) => serde_json::from_slice(&v.unseal_tabs(raw)?).ok(),
            None => serde_json::from_slice(raw).ok(),
        }
    };
    let earlier = || std::fs::read(dir.join(before)).ok().and_then(|b| open(&b));
    let raw = match std::fs::read(dir.join(name)) {
        Ok(raw) => raw,
        // Dopo un recupero può non esserci ancora stato un salvataggio: la copia di prima vale ancora.
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return earlier().map_or(Past::Nothing, Past::Before),
        Err(e) => return Past::Unreadable(e.to_string()),
    };
    if let Some(s) = open(&raw) {
        let _ = write_atomic(&dir.join(before), &raw);
        return Past::Whole(s);
    }
    if let Err(e) = std::fs::rename(dir.join(name), dir.join(format!("{name}.{DAMAGED}"))) {
        return Past::Unreadable(e.to_string());
    }
    // Di una cassaforte che non c'è più: non è un guasto.
    let foreign = vault.is_some_and(|v| v.foreign_tabs(&raw));
    earlier().map_or(if foreign { Past::Nothing } else { Past::Lost }, Past::Before)
}

fn write_tabs(dir: &Path, b: &[u8], waiting: usize, lid: Option<&Lid>) -> Result<(), String> {
    let (plain, sealed) = (dir.join("tabs.json"), dir.join("tabs.duck"));
    let put = |to: &Path, b: &[u8]| write_atomic(to, b).map_err(|e| e.to_string());
    match lid {
        Some(l) => {
            put(&sealed, &l.seal_tabs(b).map_err(|e| e.to_string())?)?;
            put(&plain, format!("{{\"waiting\":{waiting}}}").as_bytes())?;
            // Con una cassaforte non resta in chiaro niente di prima.
            for n in ["tabs.before.json", "tabs.json.damaged"] {
                let _ = std::fs::remove_file(dir.join(n));
            }
        }
        None => {
            put(&plain, b)?;
            let _ = std::fs::remove_file(sealed);
        }
    }
    Ok(())
}

/// Cosa non si riesce a scrivere. Guarisce solo scrivendo la stessa cosa, non perché ne è riuscita un'altra.
#[derive(Default)]
struct Health {
    /// Il testo di una console, o le schede se il nome è vuoto.
    bad: std::collections::HashSet<String>,
    told: Option<Instant>,
    news: Option<String>,
}

impl Health {
    /// Fra un avviso e l'altro: un disco che va e viene non deve riaprire il dialogo di continuo.
    const REST: Duration = Duration::from_secs(600);

    /// `Ok(false)`: non c'era niente da scrivere, e non dice niente.
    fn mark(&mut self, what: &str, r: Result<bool, String>) {
        match r {
            Ok(true) => drop(self.bad.remove(what)),
            Ok(false) => {}
            Err(e) => {
                if self.bad.is_empty() && self.told.is_none_or(|t| t.elapsed() >= Self::REST) {
                    self.told = Some(Instant::now());
                    self.news = Some(e);
                }
                self.bad.insert(what.into());
            }
        }
    }
}

/// Uscendo senza essere riusciti a salvare si cambia nome a un file che c'è già: riesce anche a disco pieno.
const LEAVING: [&str; 2] = ["saved", "unsaved"];

/// Solo la prima finestra ricorda: due che scrivono le stesse schede si coprirebbero.
pub struct Keeper {
    _alone: File,
    pub lid: Option<Arc<Lid>>,
    jobs: Sender<Job>,
    health: Arc<Mutex<Health>>,
    /// Le schede di prima non si leggono: scrivendo si perderebbero.
    hold: std::cell::Cell<bool>,
    /// L'ultima volta si è usciti senza riuscire a salvare.
    pub unsaved: bool,
}

fn dir() -> PathBuf {
    store::dir().join("console")
}

/// `connessione-numero.pezzo.duck` o `.txt`.
fn files() -> Vec<(PathBuf, String, String, u32, SystemTime)> {
    let all = std::fs::read_dir(dir()).into_iter().flatten().flatten();
    all.filter_map(|e| {
        let path = e.path();
        let name = path.file_name()?.to_str()?.to_string();
        let mut dots = name.split('.');
        let (conn, id) = dots.next()?.split_once('-')?;
        let part = dots.next()?.parse().ok()?;
        dots.next().filter(|x| ["duck", "txt"].contains(x))?;
        Some((path, conn.to_string(), id.to_string(), part, e.metadata().ok()?.modified().ok()?))
    })
    .collect()
}

impl Keeper {
    pub fn new() -> Option<Self> {
        std::fs::create_dir_all(store::dir()).ok()?;
        let alone = File::create(store::dir().join("window.lock")).ok()?;
        alone.try_lock().ok()?;
        let (jobs, todo) = channel();
        let health = Arc::new(Mutex::new(Health::default()));
        let marks = health.clone();
        let [saved, unsaved] = LEAVING.map(|n| store::dir().join(n));
        let late = std::fs::rename(&unsaved, &saved).is_ok();
        if !saved.exists() {
            let _ = File::create(&saved);
        }
        std::thread::Builder::new()
            .name("duck-keep".into())
            .spawn(move || {
                for j in todo {
                    let what = match &j {
                        Job::Text(_, log, _) | Job::Forget(Some(log)) => Some(log.id.clone()),
                        Job::Tabs(..) => Some(String::new()),
                        _ => None,
                    };
                    let r = work(j);
                    if let Some(what) = what {
                        marks.lock().unwrap_or_else(|e| e.into_inner()).mark(&what, r);
                    }
                }
            })
            .ok()?;
        let mut all = files();
        all.sort_by_key(|f| std::cmp::Reverse(f.4));
        for (i, f) in all.iter().enumerate() {
            if i >= LOGS || f.4.elapsed().is_ok_and(|a| a > AGE) {
                let _ = std::fs::remove_file(&f.0);
            }
        }
        Some(Self { _alone: alone, lid: Lid::load(store::dir()).map(Arc::new), jobs, health, hold: std::cell::Cell::new(false), unsaved: late })
    }

    /// La cassaforte si è aperta, o è appena nata.
    pub fn open(&mut self, lid: Lid) {
        let lid = Arc::new(lid);
        self.lid = Some(lid.clone());
        let _ = self.jobs.send(Job::Seal(lid));
    }

    /// Aspetta che ciò che si è chiesto sia sul disco. Falso se non ha fatto in tempo.
    pub fn flush(&self) -> bool {
        let (tx, rx) = channel();
        self.jobs.send(Job::Done(tx)).is_ok() && rx.recv_timeout(Duration::from_secs(5)).is_ok()
    }

    /// Perché si è cominciato a non riuscire a scrivere, una volta sola.
    pub fn trouble(&self) -> Option<String> {
        self.health.lock().unwrap_or_else(|e| e.into_inner()).news.take()
    }

    /// Ciò che sul disco è rimasto indietro: i testi per nome, le schede col nome vuoto.
    pub fn behind(&self) -> std::collections::HashSet<String> {
        self.health.lock().unwrap_or_else(|e| e.into_inner()).bad.clone()
    }

    /// Si esce: se qualcosa non è finito sul disco lo si dirà riaprendo.
    pub fn leave(&self) {
        if !self.flush() || !self.behind().is_empty() {
            let [saved, unsaved] = LEAVING.map(|n| store::dir().join(n));
            let _ = std::fs::rename(saved, unsaved);
        }
    }

    /// Il testo da riprendere per questa connessione: quello detto, o l'ultimo che nessuna scheda
    /// aperta sta usando; altrimenti uno nuovo.
    /// `below`: solo i pezzi prima di quello.
    pub fn take(&self, p: &Profile, id: Option<&str>, used: &[&str], below: u32, vault: Option<&Vault>) -> (Log, Vec<u8>) {
        self.flush();
        let conn = conn(p);
        let mut mine: Vec<_> = files().into_iter().filter(|f| if let Some(id) = id { f.2 == id } else { f.1 == conn && !used.contains(&f.2.as_str()) }).collect();
        mine.sort_by_key(|f| f.4);
        let Some(last) = mine.last().map(|f| f.2.clone()) else {
            return (Log { conn, id: id.map_or_else(fresh, Into::into), part: 0, sealed: false }, vec![]);
        };
        mine.retain(|f| f.2 == last && f.3 < below);
        mine.sort_by_key(|f| f.3);
        let mut log = Log { conn: mine.first().map_or(conn, |f| f.1.clone()), id: last, part: 0, sealed: false };
        let mut text = vec![];
        for f in &mine {
            let Ok(raw) = std::fs::read(&f.0) else { continue };
            if f.0.extension().is_some_and(|x| x == "txt") {
                text.extend(raw);
            } else if let Some(v) = vault {
                // Una cassaforte rifatta non apre i testi di quella di prima: si ricomincia.
                text.extend(v.unseal(&raw).unwrap_or_default().iter());
            } else {
                log.sealed = true;
            }
        }
        if log.sealed {
            log.part = mine.last().map_or(0, |f| f.3) + 1;
            text.clear();
        }
        (log, text)
    }

    pub fn save(&self, screen: &Screen, log: &Log) {
        // Con una cassaforte di cui non si conosce ancora la chiave non si scrive in chiaro.
        if self.lid.is_some() || !Vault::exists(store::dir()) {
            let _ = self.jobs.send(Job::Text(screen.clone(), log.clone(), self.lid.clone()));
        }
    }

    pub fn save_tabs(&self, s: &Saved) {
        if !self.hold.get()
            && (self.lid.is_some() || !Vault::exists(store::dir()))
            && let Ok(b) = serde_json::to_vec(&s.snapshot(self.lid.is_some()))
        {
            let _ = self.jobs.send(Job::Tabs(b, s.waiting, self.lid.clone()));
        }
    }

    /// `None`: tutti.
    pub fn forget(&self, log: Option<&Log>) {
        let _ = self.jobs.send(Job::Forget(log.cloned()));
    }

    /// Le schede dell'ultima volta.
    pub fn past(&self, vault: Option<&Vault>) -> Past {
        let past = past(store::dir(), vault);
        self.hold.set(matches!(past, Past::Unreadable(_)));
        past
    }

    /// A cassaforte chiusa si sa solo quante connessioni aspettano.
    pub fn waiting() -> usize {
        let raw = std::fs::read(store::dir().join("tabs.json")).unwrap_or_default();
        serde_json::from_slice::<Saved>(&raw).map_or(0, |s| s.waiting)
    }

    pub fn sealed_tabs() -> bool {
        store::dir().join("tabs.duck").exists()
    }
}

fn fresh() -> String {
    let mut b = [0u8; 8];
    let _ = getrandom::fill(&mut b);
    b.iter().map(|b| format!("{b:02x}")).collect()
}

/// Vero se ha scritto. Se non riesce dice perché: ciò che c'era sul disco è rimasto com'era.
fn work(j: Job) -> Result<bool, String> {
    // Con un'altra password adesso c'è un'altra chiave: chiuso con questa non lo aprirebbe nessuno.
    let stale = match &j {
        Job::Text(_, _, l) | Job::Tabs(_, _, l) => l.as_ref().is_some_and(|l| !l.fits(store::dir())),
        _ => false,
    };
    if stale {
        return Ok(false);
    }
    match j {
        Job::Seal(l) => {
            for (path, ..) in files().into_iter().filter(|f| f.0.extension().is_some_and(|x| x == "txt")) {
                let to = path.with_extension("duck");
                let when = std::fs::metadata(&path).and_then(|m| m.modified());
                if !to.exists() {
                    if !std::fs::read(&path).is_ok_and(|b| l.seal(&b).is_ok_and(|r| write_atomic(&to, &r).is_ok())) {
                        continue;
                    }
                    if let Ok(t) = when {
                        let _ = std::fs::OpenOptions::new().write(true).open(&to).and_then(|f| f.set_modified(t));
                    }
                }
                let _ = std::fs::remove_file(path);
            }
        }
        Job::Text(screen, log, lid) => {
            let Some(text) = dump(&screen.lock()) else { return Ok(false) };
            let name = |ext| dir().join(format!("{}-{}.{}.{ext}", log.conn, log.id, log.part));
            let to = name(if lid.is_some() { "duck" } else { "txt" });
            let blank = text.iter().all(u8::is_ascii_whitespace);
            if !blank {
                let raw = match &lid {
                    Some(l) => l.seal(&text).map_err(|e| e.to_string())?,
                    None => text,
                };
                write_atomic(&to, &raw).map_err(|e| e.to_string())?;
            }
            // Ciò che era in altri pezzi, o in chiaro, adesso è tutto qui.
            for f in files().iter().filter(|f| f.2 == log.id && (blank || f.0 != to) && f.3 >= log.part) {
                let _ = std::fs::remove_file(&f.0);
            }
        }
        Job::Tabs(b, waiting, lid) => write_tabs(store::dir(), &b, waiting, lid.as_deref())?,
        Job::Forget(log) => {
            for f in files().iter().filter(|f| log.as_ref().is_none_or(|l| f.2 == l.id)) {
                let _ = std::fs::remove_file(&f.0);
            }
        }
        Job::Done(tx) => drop(tx.send(())),
    }
    Ok(true)
}

// ---- dallo schermo al testo, e ritorno ----

/// I colori di una cella, come li direbbe un programma.
fn paint(c: &Cell, out: &mut Vec<u8>) {
    let mut s = String::from("\x1b[0");
    for (f, n) in [
        (Flags::BOLD, "1"), (Flags::DIM, "2"), (Flags::ITALIC, "3"), (Flags::UNDERLINE, "4"), (Flags::DOUBLE_UNDERLINE, "21"),
        (Flags::INVERSE, "7"), (Flags::HIDDEN, "8"), (Flags::STRIKEOUT, "9"),
    ] {
        if c.flags.contains(f) {
            s += ";";
            s += n;
        }
    }
    for (c, base) in [(c.fg, 30), (c.bg, 40)] {
        match c {
            Color::Named(n) if (n as usize) < 8 => s += &format!(";{}", base + n as usize),
            Color::Named(n) if (n as usize) < 16 => s += &format!(";{}", base + 60 + n as usize - 8),
            Color::Named(_) => {}
            Color::Indexed(i) => s += &format!(";{};5;{i}", base + 8),
            Color::Spec(c) => s += &format!(";{};2;{};{};{}", base + 8, c.r, c.g, c.b),
        }
    }
    out.extend(s.as_bytes());
    out.push(b'm');
}

/// Le righe da `from` a `to`, coi colori. Una riga spezzata dallo schermo torna intera.
fn rows<T>(t: &Term<T>, from: i32, to: i32) -> Vec<u8> {
    let last = t.last_column();
    let look = |c: &Cell| (c.fg, c.bg, c.flags & (Flags::BOLD | Flags::DIM | Flags::ITALIC | Flags::ALL_UNDERLINES | Flags::INVERSE | Flags::HIDDEN | Flags::STRIKEOUT));
    let plain = look(&Cell::default());
    let mut now = plain;
    let mut out = vec![];
    for l in from..=to {
        let row = &t.grid()[Line(l)];
        let wrapped = row[last].flags.contains(Flags::WRAPLINE);
        let end = if wrapped { last.0 + 1 } else { (0..=last.0).rev().find(|c| row[Column(*c)].c != ' ' || look(&row[Column(*c)]) != plain).map_or(0, |c| c + 1) };
        for c in 0..end {
            let cell = &row[Column(c)];
            if cell.flags.intersects(Flags::WIDE_CHAR_SPACER | Flags::LEADING_WIDE_CHAR_SPACER) {
                continue;
            }
            if look(cell) != now {
                now = look(cell);
                paint(cell, &mut out);
            }
            let mut b = [0; 4];
            for c in std::iter::once(&cell.c).chain(cell.zerowidth().into_iter().flatten()).filter(|c| !c.is_control()) {
                out.extend(c.encode_utf8(&mut b).as_bytes());
            }
        }
        if !wrapped && l < to {
            if now != plain {
                now = plain;
                out.extend(b"\x1b[0m");
            }
            out.extend(b"\r\n");
        }
    }
    out.extend(b"\x1b[0m");
    out
}

fn blank<T>(t: &Term<T>, l: i32) -> bool {
    (0..t.columns()).all(|c| t.grid()[Line(l)][Column(c)].c == ' ')
}

/// L'ultima riga scritta, o quella del cursore.
fn bottom<T>(t: &Term<T>) -> i32 {
    let at = t.grid().cursor.point.line.0;
    (at..=t.bottommost_line().0).rev().find(|l| !blank(t, *l)).unwrap_or(at)
}

/// Tutto ciò che si può leggere scorrendo. Un programma a tutto schermo copre la console: niente.
fn dump<T>(t: &Term<T>) -> Option<Vec<u8>> {
    if t.mode().contains(TermMode::ALT_SCREEN) {
        return None;
    }
    let top = t.topmost_line().0;
    let end = (top..=bottom(t)).rev().find(|l| !blank(t, *l)).unwrap_or(top);
    let mut v = rows(t, top, end);
    v.extend(b"\r\n");
    if v.len() > MOST {
        let cut = v.len() - MOST;
        let at = v[cut..].iter().position(|b| *b == b'\n').map_or(cut, |i| cut + i + 1);
        v.drain(..at);
    }
    Some(v)
}

/// Esce dallo schermo di `vim` e simili, prima di chiudere: sotto c'è la console.
pub fn uncover(s: &Screen) {
    let mut t = s.lock();
    if t.mode().contains(TermMode::ALT_SCREEN) {
        t.swap_alt();
    }
}

/// Quello che si mette sopra: il testo di prima, e dove finisce.
fn head(text: &[u8]) -> Vec<u8> {
    let mut v = text.to_vec();
    v.extend(format!("\x1b[0;2m── {} ──\x1b[0m\r\n", crate::lang::tr("fine della sessione precedente")).as_bytes());
    v
}

/// Mette il testo di prima sopra a ciò che c'è già. `apart`: chi scrive tiene un suo schermo
/// (ConPTY), e il nostro non si può spostare: il testo va tutto nello storico.
pub fn prepend<T: EventListener>(t: &mut Term<T>, text: &[u8], apart: bool) -> bool {
    if t.mode().contains(TermMode::ALT_SCREEN) {
        return false;
    }
    let feed = |t: &mut Term<T>, b: &[u8]| Processor::<StdSyncHandler>::new().advance(t, b);
    let (top, end, at, tall) = (t.topmost_line().0, bottom(t), t.grid().cursor.point, t.screen_lines());
    let empty = end == at.line.0 && blank(t, end) && end == 0 && top == 0;
    let mut v = head(text);
    if apart {
        if top < 0 {
            v.extend(rows(t, top, -1));
            v.extend(b"\r\n");
        }
        v.extend(b"\r\n".repeat(tall));
        v.extend(b"\x1b[H");
        for l in 0..=end {
            v.extend(format!("\x1b[{};1H", l + 1).as_bytes());
            v.extend(rows(t, l, l));
        }
        v.extend(format!("\x1b[{};{}H", at.line.0 + 1, at.column.0 + 1).as_bytes());
    } else if !empty {
        v.extend(rows(t, top, end));
        if end > at.line.0 {
            v.extend(format!("\x1b[{}A", end - at.line.0).as_bytes());
        }
        v.extend(format!("\x1b[{}G", at.column.0 + 1).as_bytes());
    }
    t.selection = None;
    feed(t, b"\x1b[0m\x1b[H\x1b[2J");
    t.grid_mut().clear_history();
    feed(t, &v);
    t.scroll_display(Scroll::Bottom);
    true
}

#[cfg(test)]
mod tests {
    use super::*;
    use alacritty_terminal::event::VoidListener;
    use alacritty_terminal::term::{Config, test::TermSize};

    fn folder(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("duckterm-keep-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    #[test]
    fn a_ruined_snapshot_gives_back_the_one_before() {
        for sealed in [false, true] {
            let d = folder(if sealed { "chiuse" } else { "aperte" });
            let vault = sealed.then(|| Vault::create(&d, "a").unwrap());
            let lid = vault.as_ref().map(Vault::lid);
            let write = |n: usize| {
                let s = Saved { active: n, ..Default::default() };
                write_tabs(&d, &serde_json::to_vec(&s.snapshot(sealed)).unwrap(), 0, lid.as_ref())
            };
            let read = || past(&d, vault.as_ref());
            assert!(matches!(read(), Past::Nothing));
            write(1).unwrap();
            assert!(matches!(read(), Past::Whole(s) if s.active == 1));
            write(2).unwrap();
            let file = d.join(if sealed { "tabs.duck" } else { "tabs.json" });
            let raw = std::fs::read(&file).unwrap();
            std::fs::write(&file, &raw[..raw.len() / 2]).unwrap();
            assert!(matches!(read(), Past::Before(s) if s.active == 1));
            // Il rovinato resta da parte; finché non si salva di nuovo, si riparte da quelle.
            assert_eq!(std::fs::read(file.with_extension(format!("{}.damaged", file.extension().unwrap().to_str().unwrap()))).unwrap(), raw[..raw.len() / 2]);
            assert!(matches!(read(), Past::Before(s) if s.active == 1));
            // Pieno di zeri, come dopo che è mancata la corrente.
            std::fs::write(&file, vec![0; raw.len()]).unwrap();
            assert!(matches!(read(), Past::Before(s) if s.active == 1));
            // Una scrittura che non riesce lo dice, e lascia ciò che c'era.
            write(3).unwrap();
            let wall = d.join("tabs.tmp");
            std::fs::create_dir_all(wall.join("x")).unwrap();
            assert!(write(4).is_err());
            assert!(matches!(read(), Past::Whole(s) if s.active == 3));
            std::fs::remove_dir_all(wall).unwrap();
            // Presente ma illeggibile non è assente.
            std::fs::remove_file(&file).unwrap();
            std::fs::create_dir(&file).unwrap();
            assert!(matches!(read(), Past::Unreadable(_)));
            std::fs::remove_dir_all(d).unwrap();
        }
    }

    #[test]
    fn a_failure_is_told_once_and_heals_only_by_itself() {
        let mut h = Health::default();
        let bad = || Err("disco pieno".to_string());
        h.mark("a", bad());
        assert_eq!(h.news.take().as_deref(), Some("disco pieno"));
        for _ in 0..5 {
            // Le schede si salvano, il testo no.
            h.mark("", Ok(true));
            h.mark("a", Ok(false));
            h.mark("a", bad());
            assert!(h.news.is_none() && h.bad.len() == 1);
        }
        // Va e viene: guarito, ma non se ne riparla subito.
        h.mark("a", Ok(true));
        assert!(h.bad.is_empty());
        h.mark("", bad());
        assert!(h.news.is_none() && h.bad.contains(""));
    }

    #[test]
    fn a_vault_leaves_no_readable_tabs_behind() {
        let d = folder("chiaro");
        write_tabs(&d, b"{\"active\":1}", 0, None).unwrap();
        assert!(matches!(past(&d, None), Past::Whole(_)) && d.join("tabs.before.json").exists());
        let v = Vault::create(&d, "a").unwrap();
        write_tabs(&d, b"{\"active\":1}", 2, Some(&v.lid())).unwrap();
        assert!(!d.join("tabs.before.json").exists());
        // Quelle di un'altra cassaforte non sono un guasto.
        let e = folder("altra");
        let w = Vault::create(&e, "a").unwrap();
        std::fs::copy(d.join("tabs.duck"), e.join("tabs.duck")).unwrap();
        assert!(matches!(past(&e, Some(&w)), Past::Nothing));
        for d in [d, e] {
            std::fs::remove_dir_all(d).unwrap();
        }
    }

    #[test]
    fn schede_in_chiaro_solo_campi_ammessi() {
        let mut p = Profile::of(Kind::Ssh);
        p.host = "server".into();
        p.password = "SENTINELLA".into();
        p.key = p.password.clone();
        p.proxy.password = p.password.clone();
        p.proxy.command = p.password.clone();
        p.script = p.password.clone();
        p.env = p.password.clone();
        p.group = p.password.clone();
        let page = What::Term { profile: Box::new(p), group: "gruppo".into(), log: "abcd".into(), parked: false };
        let s = Saved { tabs: vec![Old { id: 1, page }, Old { id: 2, page: What::Group("gruppo".into()) }], ..Default::default() };
        let full = serde_json::to_vec(&s.snapshot(true)).unwrap();
        let s: Saved = serde_json::from_slice(&full).unwrap();
        assert!(matches!(&s.tabs[0].page, What::Term { profile, .. } if profile.proxy.password == "SENTINELLA" && profile.script == "SENTINELLA"));
        let raw = serde_json::to_string(&s).unwrap();
        assert!(!raw.contains("SENTINELLA"));
        let v: serde_json::Value = serde_json::from_str(&raw).unwrap();
        assert_eq!(v["tabs"][0]["page"]["Term"]["profile"], serde_json::json!({"kind":"Ssh","host":"server","port":22,"user":""}));
        let back: Saved = serde_json::from_str(&raw).unwrap();
        assert!(matches!(&back.tabs[1].page, What::Group(g) if g == "gruppo"));
    }

    #[test]
    fn ripristino_locale_e_seriale_senza_comandi() {
        for kind in [Kind::Local, Kind::Serial] {
            let mut p = Profile::of(kind);
            if kind == Kind::Local {
                p.cwd = "/home/example".into();
            } else {
                p.device = "ttyS0".into();
                p.baud = 115200;
            }
            let mut saved = p.clone();
            saved.command = "SENTINELLA".into();
            saved.startup.enabled = true;
            saved.startup.lines = "SENTINELLA".into();
            saved.startup.restore = true;
            let page = What::Term { profile: Box::new(saved), group: "g".into(), log: "id".into(), parked: true };
            let win = OldWin { root: Node::Pane(3), focus: 3, big: Some(3), fit: true };
            let s = Saved { tabs: vec![Old { id: 3, page }], wins: vec![win], ..Default::default() };
            let back: Saved = serde_json::from_slice(&serde_json::to_vec(&s).unwrap()).unwrap();
            assert!(back.wins[0].root.has(3));
            assert!(matches!(&back.tabs[0].page, What::Term { profile, group, log, parked: true } if **profile == p && group == "g" && log == "id"));
        }
    }

    fn term(b: &[u8]) -> Term<VoidListener> {
        let mut t = Term::new(Config::default(), &TermSize::new(20, 5), VoidListener);
        Processor::<StdSyncHandler>::new().advance(&mut t, b);
        t
    }
    fn text<T>(t: &Term<T>) -> String {
        let all = t.bounds_to_string(alacritty_terminal::index::Point::new(t.topmost_line(), Column(0)), alacritty_terminal::index::Point::new(t.bottommost_line(), t.last_column()));
        all.lines().map(str::trim_end).collect::<Vec<_>>().join("\n").trim_end().into()
    }

    #[test]
    fn a_screen_comes_back_as_it_was() {
        let t = term("uno\r\n\x1b[1;31mdue\x1b[0m tre \x1b[48;2;1;2;3mfondo\x1b[0m\r\nuna riga più lunga dello schermo, 日本\r\n\r\n4\r\n5\r\n$ ".as_bytes());
        let d = dump(&t).unwrap();
        let u = term(&d);
        assert_eq!(text(&t), text(&u));
        assert_eq!(dump(&u).unwrap(), d);
        let top = |t: &Term<VoidListener>| -> Cell { t.grid()[Line(t.topmost_line().0 + 1)][Column(0)].clone() };
        assert_eq!((top(&t).fg, top(&t).flags), (top(&u).fg, top(&u).flags));
        assert!(dump(&term(b"x\x1b[?1049hvim")).is_none());
    }

    #[test]
    fn yesterday_goes_above_today() {
        for apart in [false, true] {
            let mut t = term(b"oggi\r\n$ ls");
            let at = t.grid().cursor.point.column;
            assert!(prepend(&mut t, b"ieri\r\n", apart));
            let s = text(&t);
            assert!(s.starts_with("ieri\n──") && s.ends_with("oggi\n$ ls"), "{s}");
            assert_eq!(t.grid().cursor.point.column, at);
            Processor::<StdSyncHandler>::new().advance(&mut t, b"!");
            assert!(text(&t).ends_with("$ ls!"));
        }
        let mut t = term(b"");
        prepend(&mut t, b"ieri\r\n", false);
        assert_eq!(t.grid().cursor.point.column, Column(0));
    }
}
