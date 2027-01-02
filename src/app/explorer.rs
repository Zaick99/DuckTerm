//! L'esplora file accanto al terminale: schede di cartelle, due pannelli affiancati, ognuno su una
//! macchina qualsiasi. Tutto si fa trascinando; la tastiera è una scorciatoia, mai l'unica via.

use std::collections::{BTreeMap, BTreeSet};
use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, Instant, SystemTime};

use eframe::egui::{
    self, Align2, CursorIcon, Event, FontId, Id, Key, Modifiers, Pos2, Rect, ScrollArea, Sense, Stroke, StrokeKind, TextEdit, Ui, UiBuilder, Vec2, pos2, vec2,
};

use super::files::{HERE, Perch, Spots, sign};
use super::pics::{self, Sheet};
use crate::clock;
use crate::duck::{self, Palette};
use crate::files::here::native;
use crate::files::{self, Browser, Done, Entry, Machine, Tree, join, leaf, parent};
use crate::lang::tr;
use crate::motion;
use crate::peek::{self, Peek};
use crate::term::{Shared, lock};
use crate::tf;

#[cfg(test)]
#[path = "explorer_selection_test.rs"]
mod selection_tests;

const ROW: f32 = if duck::PHONE { 36.0 } else { 27.0 };
const TABS: f32 = 36.0;
const FOOT: f32 = 44.0;
/// I tasti della barra e i campi, alti uguale.
const KEY: f32 = 28.0;
/// Quanto il contenuto sta staccato dai bordi del pannello.
const EDGE: f32 = 10.0;
/// Quanto è grande una casella nella vista a icone; in larghezza si allarga a riempire la fila.
const TILE: Vec2 = vec2(76.0, 98.0);
/// Quante icone stanno in una fila anche nel pannello stretto, finché ognuna è larga almeno `SLIM`.
const FEW: f32 = 4.0;
const SLIM: f32 = 58.0;

/// Come si dispongono i nomi: uno per riga, o affiancati.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Lay {
    cols: usize,
    size: Vec2,
}

impl Lay {
    fn of(room: f32, tiles: bool) -> Self {
        if !tiles {
            return Lay { cols: 1, size: vec2(room, ROW) };
        }
        let cols = (room / TILE.x).floor().max((room / SLIM).floor().min(FEW)).max(1.0);
        Lay { cols: cols as usize, size: vec2((room / cols).floor(), TILE.y) }
    }
    /// Ciò che si vede di una casella: largo uguale per tutte, in mezzo al suo posto.
    fn face(cell: Rect) -> Rect {
        Rect::from_center_size(cell.center(), vec2((cell.width() - 4.0).min(TILE.x - 2.0), cell.height() - 8.0))
    }
    fn lines(self, n: usize) -> usize {
        n.div_ceil(self.cols)
    }
    /// Il posto del nome `n`, dalla cima dell'elenco.
    fn at(self, n: usize) -> Rect {
        Rect::from_min_size(pos2(self.size.x * (n % self.cols) as f32, self.size.y * (n / self.cols) as f32), self.size)
    }
}

/// Una macchina di cui si possono vedere i file.
pub struct Host {
    pub id: u64,
    pub name: String,
    /// `None`: la sua sessione non è collegata.
    pub machine: Option<Machine>,
    pub shared: Arc<Shared>,
    /// Le cartelle preferite.
    pub places: Vec<String>,
}

impl Host {
    fn here(&self) -> bool {
        matches!(self.machine, Some(Machine::Here(_)))
    }
}

/// Cosa chiede l'esplora file. Il numero è quello della macchina.
pub enum Ask {
    Drag(u64, Vec<String>),
    Download(u64, Vec<String>),
    /// Un file di questo computer, con il suo programma.
    Open(String),
    /// Dei file di una macchina: si aprono qui, e salvandoli tornano là.
    Edit(u64, Vec<String>),
    /// La cartella in cui si è scelto, e cosa.
    Remove { at: Browser, dir: String, entries: Vec<Entry>, forever: bool },
    /// Una copia accanto all'originale.
    Twin(u64, Vec<String>, String),
    /// Negli appunti; vero se incollando si sposta.
    Clip(u64, Vec<String>, bool),
    Paste(u64, String),
    Console(u64, String),
    /// Mette o toglie dai preferiti.
    Star(u64, String),
    /// Porta lì ciò che si stava spostando.
    Put { from: u64, paths: Vec<String>, on: u64, dir: String },
    /// La tastiera torna al terminale.
    Leave,
}

/// Cosa cambia nelle schede e nei pannelli, a disegno finito.
enum Step {
    Tab(u64, String),
    Beside(u64, String),
}

#[derive(Default)]
pub struct Drawer {
    pub open: bool,
    /// Largo quanto la finestra: il terminale aspetta di lato.
    pub full: bool,
    sides: Vec<Side>,
    /// Uno sopra l'altro, invece che affiancati.
    stacked: bool,
    /// Di quanto la divisione si scosta dalla metà.
    lean: f32,
    /// Il pannello usato per ultimo.
    at: usize,
    hidden: bool,
    /// Icone grandi affiancate, invece dell'elenco.
    pub tiles: bool,
    done: Done,
    /// Ciò che si sta spostando, mentre si cerca la cartella giusta.
    moving: Option<(u64, Vec<String>)>,
    /// Il nome da mostrare mentre la barra dello spostamento si richiude.
    moved: String,
    /// La scheda che si sta trascinando.
    carry: Option<(usize, usize)>,
    /// Le ultime cartelle viste, dalla più recente.
    recent: Vec<(u64, String)>,
    /// Un suo campo, o l'elenco, ha la tastiera.
    keys: bool,
}

#[derive(Default)]
struct Side {
    tabs: Vec<Folder>,
    on: usize,
}

#[derive(Clone, Copy, PartialEq, Debug, Default)]
enum By {
    #[default]
    Name,
    When,
    Size,
}

struct Edit {
    /// Il nome di prima; `None` per una cartella nuova.
    old: Option<String>,
    /// Nuovo, è un file e non una cartella.
    file: bool,
    text: String,
    focus: bool,
}

/// Il nome nuovo di più file, scritto una volta sola.
struct Batch {
    /// Nome di prima e data del file, nell'ordine in cui si vedono.
    names: Vec<(String, Option<u32>)>,
    text: String,
    find: String,
    with: String,
    focus: bool,
    /// I nomi nuovi, e se non vanno bene; da rifare quando cambia ciò che è scritto.
    new: Vec<(String, bool)>,
    made: String,
}

impl Batch {
    fn make(&mut self) {
        let key = [&*self.text, &*self.find, &*self.with].join("\0");
        if self.made == key && !self.new.is_empty() {
            return;
        }
        self.made = key;
        let new: Vec<String> = (0..self.names.len()).map(|i| renamed(self, i)).collect();
        let mut seen = std::collections::HashMap::<String, usize>::new();
        for n in &new {
            *seen.entry(n.to_lowercase()).or_default() += 1;
        }
        self.new = new.into_iter().map(|n| (seen[&n.to_lowercase()] > 1 || !good_name(&n), n)).map(|(bad, n)| (n, bad)).collect();
    }
}

struct Band {
    /// Dove è cominciato, rispetto alla cima dell'elenco e non alla finestra.
    from: Pos2,
    base: BTreeSet<String>,
}

struct Glance {
    path: String,
    slot: peek::Slot,
    image: Option<egui::TextureHandle>,
}

/// Quanto pesa una cartella, con tutto ciò che contiene.
#[derive(Default)]
struct Weight {
    /// Finché la si sta ancora leggendo.
    tree: Option<Arc<Tree>>,
    seen: u64,
    sum: u64,
    /// Troppi file, o la connessione è caduta: ce n'è altro.
    more: bool,
}

impl Weight {
    fn read(&mut self) {
        let Some(t) = &self.tree else { return };
        let (list, seen, busy) = t.read();
        if seen != self.seen || !busy {
            (self.seen, self.sum) = (seen, list.iter().filter(|e| !e.dir).map(|e| e.size).sum());
        }
        if !busy {
            self.more = t.cut.load(std::sync::atomic::Ordering::Relaxed);
            self.tree = None;
        }
    }

    fn say(&self) -> String {
        format!("{}{}", files::size(self.sum), if self.tree.is_some() { "…" } else if self.more { "+" } else { "" })
    }
}

#[derive(Default)]
struct Folder {
    heavy: BTreeMap<String, Weight>,
    id: u64,
    on: u64,
    b: Option<Browser>,
    /// Va dietro ai `cd` della shell.
    follow: bool,
    first: Option<String>,
    back: Vec<String>,
    ahead: Vec<String>,
    was: String,
    /// Si sta andando avanti o indietro: non è una visita nuova.
    stepping: bool,
    turn: u64,
    typed: String,
    typing: bool,
    pick: BTreeSet<String>,
    /// Da dove parte Maiusc, e dove si è.
    anchor: Option<String>,
    cursor: Option<String>,
    filter: String,
    tree: Option<(Arc<Tree>, bool)>,
    by: By,
    down: bool,
    shown: Arc<Vec<usize>>,
    shown_for: Option<(u64, u64, String, By, bool, bool, bool, Vec<String>)>,
    edit: Option<Edit>,
    batch: Option<Batch>,
    band: Option<Band>,
    look: bool,
    glance: Option<Glance>,
    /// Da quando il file da guardare è questo: scorrendo in fretta non se ne legge nessuno.
    since: Option<(String, Instant)>,
    offset: f32,
    force: Option<f32>,
    /// La riga in cui si è va portata in vista.
    reveal: bool,
    /// Di una cartella di qui: dove stava la shell, quando si è guardato, e com'era la cartella.
    cwd: Option<PathBuf>,
    looked: Option<Instant>,
    stamp: Option<(Option<SystemTime>, u64)>,
}

/// Ciò che una cartella condivide con le altre, mentre si disegna.
struct Desk<'a> {
    hosts: &'a [Host],
    /// Si vedono macchine diverse: ognuna dice il suo nome.
    many: bool,
    hidden: &'a mut bool,
    tiles: &'a mut bool,
    moving: &'a mut Option<(u64, Vec<String>)>,
    moved: &'a mut String,
    recent: &'a [(u64, String)],
    done: &'a Done,
    keys: &'a mut bool,
    out: &'a mut Vec<Ask>,
    steps: &'a mut Vec<Step>,
    spots: &'a mut Spots,
}

fn confirm_removal(local: bool, forever: bool, entries: &[Entry]) -> bool {
    forever || entries.len() > 1 || (!local && entries.iter().any(|e| e.dir && !e.link))
}

fn list_id(folder: u64) -> Id {
    Id::unique(("elenco dei file", folder))
}

fn command(key: &str) -> String {
    if cfg!(target_os = "macos") { format!("⌘{key}") } else { format!("Ctrl+{key}") }
}

/// Una voce di menu, con il suo tasto a destra.
fn item(ui: &mut Ui, icon: char, label: &str, key: &str) -> bool {
    let hit = duck::item(ui, icon, label, key).clicked();
    if hit {
        ui.close();
    }
    hit
}

/// L'ordine in cui li metterebbe una persona: `foto2` prima di `foto10`.
fn natural(a: &str, b: &str) -> std::cmp::Ordering {
    let (mut a, mut b) = (a, b);
    let digits = |s: &str| s.bytes().take_while(u8::is_ascii_digit).count();
    loop {
        let (n, m) = (digits(a), digits(b));
        if n > 0 && m > 0 {
            let (x, y) = (a[..n].trim_start_matches('0'), b[..m].trim_start_matches('0'));
            match x.len().cmp(&y.len()).then_with(|| x.cmp(y)) {
                std::cmp::Ordering::Equal => (a, b) = (&a[n..], &b[m..]),
                o => return o,
            }
            continue;
        }
        let (Some(x), Some(y)) = (a.chars().next(), b.chars().next()) else { return a.len().cmp(&b.len()) };
        if x != y {
            return x.cmp(&y);
        }
        (a, b) = (&a[x.len_utf8()..], &b[y.len_utf8()..]);
    }
}

fn hits(name: &str, words: &[String]) -> bool {
    let low = name.to_lowercase();
    words.iter().all(|w| low.contains(w.as_str()))
}

/// Quali voci si vedono, e in che ordine: prima le cartelle.
fn arrange(list: &[Entry], filter: &str, by: By, down: bool, hidden: bool) -> Vec<usize> {
    let words: Vec<String> = filter.split_whitespace().map(str::to_lowercase).collect();
    let mut out: Vec<(usize, String)> = list
        .iter()
        .enumerate()
        .filter(|(_, e)| (hidden || !leaf(&e.name).starts_with('.')) && hits(&e.name, &words))
        .map(|(i, e)| (i, leaf(&e.name).to_lowercase()))
        .collect();
    out.sort_by(|a, b| {
        let (x, y) = (&list[a.0], &list[b.0]);
        let o = match by {
            By::Name => std::cmp::Ordering::Equal,
            By::When => x.mtime.cmp(&y.mtime),
            By::Size => x.size.cmp(&y.size),
        };
        let o = o.then_with(|| natural(&a.1, &b.1)).then_with(|| x.name.cmp(&y.name));
        y.dir.cmp(&x.dir).then(if down { o.reverse() } else { o })
    });
    out.into_iter().map(|x| x.0).collect()
}

/// Il nome nuovo di una voce: `{nome}`, `{numero}` e `{data}` diventano i suoi, l'estensione resta.
fn renamed(b: &Batch, i: usize) -> String {
    let (old, when) = &b.names[i];
    let (stem, ext) = match old.rfind('.') {
        Some(n) if n > 0 => old.split_at(n),
        _ => (old.as_str(), ""),
    };
    let stem = if b.find.is_empty() { stem.to_string() } else { stem.replace(&b.find, &b.with) };
    let wide = b.names.len().to_string().len().max(2);
    let day = clock::date(when.map_or_else(clock::now, i64::from));
    let put = |t: &str, k: &str, v: &str| t.replace(&format!("{{{k}}}"), v);
    // Per ultimo il nome: potrebbe contenere qualcosa che somiglia a un segnaposto.
    let t = put(&put(&b.text, tr("numero"), &format!("{:0wide$}", i + 1)), tr("data"), &day);
    put(&t, tr("nome"), &stem).trim().to_string() + ext
}

/// Le coppie da rinominare, o `None` se due nomi coincidono o uno non va bene.
fn renames(b: &mut Batch, dir: &str) -> Option<Vec<(String, String)>> {
    b.make();
    if b.new.iter().any(|n| n.1) {
        return None;
    }
    let out: Vec<_> = b.names.iter().zip(&b.new).filter(|(o, n)| o.0 != n.0).map(|(o, n)| (join(dir, &o.0), join(dir, &n.0))).collect();
    (!out.is_empty()).then_some(out)
}

fn good_name(n: &str) -> bool {
    !n.is_empty() && !n.contains('/') && !n.contains('\0') && n != "." && n != ".."
}

/// Il percorso a pezzi, ognuno con la cartella a cui porta.
fn crumbs(path: &str) -> Vec<(String, String)> {
    let mut at = String::new();
    path.split('/')
        .filter(|s| !s.is_empty())
        .map(|s| {
            at = if at.is_empty() && path.starts_with("//") { format!("//{s}") } else { format!("{at}/{s}") };
            (s.to_string(), at.clone())
        })
        .collect()
}

/// `rw-r--r--`
fn measure(ui: &Ui, value: &str, tone: egui::Color32, width: f32) -> std::sync::Arc<egui::Galley> {
    let mut job = egui::text::LayoutJob::default();
    for token in value.split_inclusive(' ') {
        let size = if token.trim().parse::<f64>().is_ok() { duck::BODY } else { duck::NOTE };
        job.append(token, 0.0, egui::TextFormat::simple(FontId::proportional(size), tone));
    }
    job.wrap = egui::text::TextWrapping::truncate_at_width(width.max(0.0));
    ui.painter().layout_job(job)
}

fn rights(mode: u32) -> String {
    (0..9).map(|i| if mode >> (8 - i) & 1 == 1 { ['r', 'w', 'x'][i % 3] } else { '-' }).collect()
}

fn folder_name(path: &str) -> String {
    match leaf(path) {
        "" => "/".into(),
        n => n.into(),
    }
}

impl Drawer {
    /// L'elenco o un suo campo aspettano la tastiera: non va ridata al terminale.
    pub fn writing(&self) -> bool {
        self.open && self.keys
    }

    fn folders(&self) -> impl Iterator<Item = &Folder> {
        self.sides.iter().flat_map(|s| &s.tabs)
    }

    /// Una cartella aperta su quella macchina, per farle fare qualcosa.
    pub fn browser(&self, on: u64) -> Option<&Browser> {
        self.folders().find(|f| f.on == on && f.b.is_some()).and_then(|f| f.b.as_ref())
    }

    pub fn is_dir(&self, on: u64, path: &str) -> bool {
        self.folders().any(|f| {
            let inside = |l: &[Entry]| l.iter().any(|e| e.dir && join(&f.was, &e.name) == path);
            f.on == on && (f.b.as_ref().is_some_and(|b| b.shelf(|s| inside(&s.list))) || f.tree.as_ref().is_some_and(|t| inside(&t.0.read().0)))
        })
    }

    /// La cartella il cui elenco ha la tastiera.
    #[cfg(not(handheld))]
    pub fn focused(&self, ctx: &egui::Context) -> Option<(u64, String)> {
        let s = self.sides.get(self.at).filter(|_| self.open)?;
        let f = s.tabs.get(s.on)?;
        (ctx.memory(|m| m.has_focus(list_id(f.id))) && f.was.starts_with('/')).then(|| (f.on, f.was.clone()))
    }

    /// Aprirlo vuol dire «i file di dove sono adesso».
    pub fn reopened(&mut self) {
        if let Some(f) = self.sides.get_mut(self.at).and_then(|s| s.tabs.get_mut(s.on)).filter(|f| f.follow)
            && let Some(b) = &f.b
        {
            b.go(None);
        }
    }

    fn folder(&mut self, on: u64, path: Option<String>) -> Folder {
        // Il focus di egui è condiviso anche fra esploratori di terminali diversi.
        use std::sync::atomic::{AtomicU64, Ordering};
        static NEXT: AtomicU64 = AtomicU64::new(1);
        Folder { id: NEXT.fetch_add(1, Ordering::Relaxed), on, first: path, ..Default::default() }
    }

    /// Apre l'esplora file su una cartella di quella macchina.
    pub fn visit(&mut self, on: u64, path: String) {
        self.open = true;
        let f = self.folder(on, Some(path));
        if self.sides.is_empty() {
            self.sides.push(Side::default());
        }
        let at = self.at.min(self.sides.len() - 1);
        let s = &mut self.sides[at];
        s.tabs.push(f);
        s.on = s.tabs.len() - 1;
    }

    /// Ha due pannelli affiancati, che chiedono più spazio.
    pub fn beside(&self) -> bool {
        self.sides.len() > 1 && !self.stacked
    }

    /// Disegna tutto in `area`, che può allargarsi fino a `most`; quello che si può raggiungere trascinando va in `spots`.
    pub fn show(&mut self, ui: &mut Ui, p: &Palette, host: u64, hosts: &[Host], area: Rect, most: f32, spots: &mut Spots) -> Vec<Ask> {
        ui.painter().rect_filled(area, 0, duck::ground(ui, p.bg_sidebar));
        let mut ui = ui.new_child(UiBuilder::new().id_salt(("esplora file", host)).max_rect(area));
        ui.set_clip_rect(area.intersect(ui.clip_rect()));
        let ui = &mut ui;
        if self.sides.is_empty() {
            let mut f = self.folder(host, None);
            f.follow = true;
            self.sides.push(Side { tabs: vec![f], on: 0 });
        }
        let (mut out, mut steps) = (vec![], vec![]);
        self.keys = false;

        // Un pannello nuovo si fa spazio, invece di comparire.
        let two = self.sides.len() > 1;
        let k = ui.ctx().animate_bool_with_time_and_easing(Id::unique(("due pannelli", host)), two, 0.2, motion::out);
        let rects = if two {
            let share = (0.5 + self.lean).clamp(0.2, 0.8);
            let share = 1.0 - (1.0 - share) * k;
            if self.stacked {
                let y = (area.top() + area.height() * share).round();
                vec![area.with_max_y(y), area.with_min_y(y)]
            } else {
                let x = (area.left() + area.width() * share).round();
                vec![area.with_max_x(x), area.with_min_x(x)]
            }
        } else {
            vec![area]
        };
        if let Some(at) = ui.input(|i| i.pointer.any_pressed().then(|| i.pointer.interact_pos()).flatten())
            && let Some(n) = rects.iter().position(|r| r.contains(at))
        {
            self.at = n;
        }
        self.at = self.at.min(self.sides.len() - 1);
        let many = self.folders().any(|f| f.on != host);
        let mut shut = None;
        for (n, r) in rects.iter().enumerate() {
            // Mentre si apre non c'è ancora posto per niente.
            if r.width() < 130.0 || r.height() < 90.0 {
                continue;
            }
            shut = shut.or(self.tab_row(ui, p, n, r.with_max_y(r.top() + TABS), host, hosts, spots, &mut steps).map(|i| (n, i)));
            let Self { sides, hidden, tiles, done, moving, moved, recent, keys, .. } = self;
            let side = &mut sides[n];
            let mut d = Desk { hosts, many, hidden, tiles, moving, moved, recent, done, keys, out: &mut out, steps: &mut steps, spots };
            side.tabs[side.on].show(ui, p, &mut d, r.with_min_y(r.top() + TABS));
        }
        if let [a, _] = rects[..] {
            self.divide(ui, p, area, a);
        }
        if let Some((n, i)) = shut {
            self.drop_tab(n, i);
        } else {
            self.carried(ui, p, area, &rects);
        }
        // La linea che separa dal terminale e fra i pannelli sta sopra a tutto.
        ui.painter().vline(area.left(), area.y_range(), Stroke::new(1.0_f32, p.separator));
        if let Some(f) = self.sides.get(self.at).and_then(|s| s.tabs.get(s.on)).filter(|f| f.was.starts_with('/')) {
            let now = (f.on, f.was.clone());
            if self.recent.first() != Some(&now) {
                self.recent.retain(|x| *x != now);
                self.recent.insert(0, now);
                self.recent.truncate(12);
            }
        }
        for s in steps {
            if self.sides.is_empty() {
                break;
            }
            let (Step::Tab(on, path) | Step::Beside(on, path)) = &s;
            let f = self.folder(*on, Some(path.clone()));
            if matches!(s, Step::Beside(..)) {
                if self.sides.len() < 2 {
                    self.stacked = most < 720.0;
                    self.sides.push(Side { tabs: vec![f], on: 0 });
                } else {
                    let s = &mut self.sides[1 - self.at];
                    s.tabs.push(f);
                    s.on = s.tabs.len() - 1;
                }
                self.at = self.sides.len() - 1;
            } else {
                let s = &mut self.sides[self.at];
                s.on += 1;
                s.tabs.insert(s.on, f);
            }
        }
        out
    }

    /// Le schede di un pannello. Ognuna si trascina, e riceve ciò che le si lascia sopra.
    #[allow(clippy::too_many_arguments)]
    fn tab_row(&mut self, ui: &mut Ui, p: &Palette, n: usize, row: Rect, host: u64, hosts: &[Host], spots: &mut Spots, steps: &mut Vec<Step>) -> Option<usize> {
        let last = n + 1 == self.sides.len();
        let mut right = row.right() - EDGE + 4.0;
        let mut spot = |ui: &mut Ui, glyph: char, name: &str, lit: bool| {
            let r = Rect::from_min_size(pos2(right - 24.0, row.center().y - 11.0), vec2(24.0, 22.0));
            right -= 24.0;
            let mut ui = ui.new_child(UiBuilder::new().id_salt((name, n)).max_rect(r));
            let resp = sign(&mut ui, p, glyph, name);
            if lit {
                ui.painter().text(r.center(), Align2::CENTER_CENTER, glyph, FontId::proportional(12.0), p.accent);
            }
            resp
        };
        if n == 0 && self.sides.len() == 1 || last && !self.stacked || n == 0 && self.stacked {
            let (glyph, name) = if self.full { ('\u{f066}', tr("Accanto al terminale")) } else { ('\u{f065}', tr("Tutta la finestra")) };
            if spot(ui, glyph, name, self.full).clicked() {
                self.full = !self.full;
            }
        }
        let look = self.sides[n].tabs[self.sides[n].on].look;
        if spot(ui, '\u{f06e}', tr("Guarda dentro (barra spaziatrice)"), look).clicked() {
            let s = &mut self.sides[n];
            s.tabs[s.on].look = !look;
        }

        let s = &mut self.sides[n];
        let room = (right - 26.0 - (row.left() + EDGE)).max(0.0);
        let names: Vec<String> = s.tabs.iter().map(|f| if f.was.is_empty() { "…".into() } else { folder_name(&f.was) + if f.tree.is_some() { " […]" } else { "" } }).collect();
        let most = (room / s.tabs.len() as f32).clamp(34.0, 160.0);
        let mut x = row.left() + EDGE;
        let (mut close, mut go, mut carry) = (None, None, None);
        for (i, name) in names.iter().enumerate() {
            let g = duck::line(ui, name, duck::NOTE, if i != s.on { p.label_2 } else if n == self.at { p.accent_text } else { p.label }, most - 50.0);
            let r = Rect::from_min_size(pos2(x, row.top()), vec2((g.size().x + 50.0).min(most), TABS));
            x = r.right();
            let f = &s.tabs[i];
            let resp = ui.interact(r, Id::unique(("scheda di cartella", f.id)), Sense::click_and_drag());
            resp.widget_info(|| egui::WidgetInfo::selected(egui::Role::Tab, true, i == s.on, name));
            // Come le schede in alto; nel pannello che non si sta usando resta grigia.
            duck::lit(ui, p, r.shrink2(vec2(1.0, 4.0)), if n == self.at { p.accent } else { p.label_3 }, i == s.on, resp.hovered());
            pics::sheet(ui, Sheet::Folder, Rect::from_center_size(r.left_center() + vec2(16.0, 0.0), Vec2::splat(17.0)), egui::Color32::WHITE);
            ui.painter().galley(pos2(r.left() + 29.0, r.center().y - g.size().y * 0.5), g, p.label);
            if f.was.starts_with('/') && hosts.iter().any(|h| h.id == f.on) {
                spots.push(Perch { on: f.on, rect: r, path: f.was.clone() });
            }
            let c = Rect::from_center_size(pos2(r.right() - 11.0, r.center().y), vec2(18.0, 18.0));
            if most >= 60.0 && (resp.hovered() || i == s.on) {
                let q = ui.interact(c, resp.id.with("chiudi"), Sense::click());
                super::panes::cross(ui, c.center(), 2.6, if q.hovered() { p.red } else { p.label_3 });
                if q.on_hover_text(tr("Chiudi")).clicked() {
                    close = Some(i);
                }
            }
            if resp.clicked() {
                go = Some(i);
            }
            if resp.middle_clicked() {
                close = Some(i);
            }
            if resp.drag_started() {
                carry = Some(i);
            }
            let (on, was, id) = (f.on, f.was.clone(), f.id);
            duck::context(&resp, |ui| {
                if item(ui, '\u{eb23}', tr("Doppione della scheda"), "") {
                    steps.push(Step::Tab(on, was.clone()));
                }
                if item(ui, '\u{eb56}', tr("Apri in un pannello accanto"), "") {
                    steps.push(Step::Beside(on, was.clone()));
                }
                if item(ui, '\u{ea76}', tr("Chiudi"), "") {
                    close = s.tabs.iter().position(|f| f.id == id);
                }
            });
            resp.on_hover_text(if on == HERE || hosts.len() > 1 { hosts.iter().find(|h| h.id == on).map_or_else(|| was.clone(), |h| format!("{} · {was}", h.name)) } else { was });
        }
        // Dietro al `+`: la stessa cartella, o un'altra macchina.
        let r = Rect::from_min_size(pos2(x + 2.0, row.center().y - 11.0), vec2(24.0, 22.0));
        let mut plus = ui.new_child(UiBuilder::new().id_salt(("altra scheda", n)).max_rect(r));
        let resp = sign(&mut plus, p, '\u{f067}', tr("Un'altra cartella"));
        let now = &s.tabs[s.on];
        let (on, was) = (now.on, now.was.clone());
        egui::Popup::menu(&resp).close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside).show(|ui| {
            duck::menu(ui, |ui| {
                if item(ui, '\u{ea83}', tr("Questa cartella"), "") {
                    steps.push(Step::Tab(on, was.clone()));
                }
                ui.separator();
                let mut titled = false;
                for h in hosts.iter().filter(|h| h.machine.is_some()) {
                    // Prima questo computer e la macchina della scheda, poi quelle del suo gruppo.
                    if !h.here() && h.id != host && !std::mem::replace(&mut titled, true) {
                        ui.separator();
                        duck::menu_title(ui, tr("Nello stesso gruppo"));
                    }
                    if item(ui, if h.here() { '\u{f0322}' } else { '\u{eb50}' }, &h.name, "") {
                        steps.push(Step::Tab(h.id, if h.here() { "~".into() } else { String::new() }));
                    }
                }
            });
        });
        if !steps.is_empty() {
            self.at = n;
        }
        let s = &mut self.sides[n];
        if let Some(i) = go {
            s.on = i;
            let id = s.tabs[i].id;
            ui.memory_mut(|m| m.request_focus(list_id(id)));
        }
        if let Some(i) = carry {
            s.on = i;
            self.carry = Some((n, i));
        }
        close
    }

    /// Toglie una scheda, e con l'ultima il suo pannello; con l'ultimo pannello si chiude tutto.
    fn drop_tab(&mut self, n: usize, i: usize) {
        let s = &mut self.sides[n];
        s.tabs.remove(i);
        if s.on > i || s.on == s.tabs.len() {
            s.on = s.on.saturating_sub(1);
        }
        if s.tabs.is_empty() {
            self.sides.remove(n);
            self.at = 0;
            // La prossima volta si riparte da dove sta la shell.
            if self.sides.is_empty() {
                (self.open, self.full) = (false, false);
            }
        }
    }

    fn divide(&mut self, ui: &mut Ui, p: &Palette, area: Rect, a: Rect) {
        let (r, icon) = if self.stacked {
            (Rect::from_center_size(pos2(area.center().x, a.bottom()), vec2(area.width(), 7.0)), CursorIcon::ResizeVertical)
        } else {
            (Rect::from_center_size(pos2(a.right(), area.center().y), vec2(7.0, area.height())), CursorIcon::ResizeHorizontal)
        };
        let g = ui.interact(r, Id::unique(("fra i pannelli", ui.scope_id())), Sense::click_and_drag()).on_hover_and_drag_cursor(icon);
        let line = if g.hovered() || g.dragged() { Stroke::new(2.0_f32, p.accent) } else { Stroke::new(1.0_f32, p.separator) };
        if self.stacked {
            ui.painter().hline(area.x_range(), a.bottom(), line);
        } else {
            ui.painter().vline(a.right(), area.y_range(), line);
        }
        if g.double_clicked() {
            self.lean = 0.0;
        } else if g.dragged()
            && let Some(at) = g.interact_pointer_pos()
        {
            let k = if self.stacked { (at.y - area.top()) / area.height() } else { (at.x - area.left()) / area.width() };
            self.lean = (k - 0.5).clamp(-0.3, 0.3);
        }
    }

    /// La scheda che si sta trascinando: su una fila di schede ci si infila, su un bordo divide il pannello.
    fn carried(&mut self, ui: &mut Ui, p: &Palette, area: Rect, rects: &[Rect]) {
        let Some((from, i)) = self.carry else { return };
        let (at, down) = ui.input(|i| (i.pointer.latest_pos(), i.pointer.primary_down()));
        let Some(at) = at.filter(|_| !ui.input(|i| i.key_pressed(Key::Escape))) else {
            self.carry = None;
            return;
        };
        let Some(f) = self.sides.get(from).and_then(|s| s.tabs.get(i)) else {
            self.carry = None;
            return;
        };
        let name = folder_name(&f.was);
        enum To {
            Row(usize, usize),
            Split { stacked: bool, first: bool },
        }
        let hit = rects.iter().position(|r| r.contains(at));
        let to = hit.and_then(|n| {
            let r = rects[n];
            if at.y < r.top() + TABS || rects.len() > 1 {
                // Il posto fra le schede, dal punto in cui si è.
                let mut x = r.left() + 6.0;
                let mut k = 0;
                if at.y < r.top() + TABS {
                    for f in &self.sides[n].tabs {
                        let w = ui.ctx().read_response(Id::unique(("scheda di cartella", f.id))).map_or(60.0, |q| q.rect.width());
                        if at.x > x + w * 0.5 {
                            k += 1;
                        }
                        x += w;
                    }
                } else {
                    k = self.sides[n].tabs.len();
                }
                return Some(To::Row(n, k));
            }
            let (x, y) = ((at.x - r.left()) / r.width(), (at.y - r.top()) / r.height());
            // Vince il bordo più vicino; in mezzo non succede niente.
            let near = [(x, false, true), (1.0 - x, false, false), (y, true, true), (1.0 - y, true, false)];
            let (d, stacked, first) = near.into_iter().min_by(|a, b| a.0.total_cmp(&b.0))?;
            (d < 0.35).then_some(To::Split { stacked, first })
        });
        let lit = to.as_ref().map(|t| match t {
            To::Row(n, _) if at.y < rects[*n].top() + TABS => rects[*n].with_max_y(rects[*n].top() + TABS),
            To::Row(n, _) => rects[*n],
            To::Split { stacked: true, first } => if *first { area.with_max_y(area.center().y) } else { area.with_min_y(area.center().y) },
            To::Split { stacked: false, first } => if *first { area.with_max_x(area.center().x) } else { area.with_min_x(area.center().x) },
        });
        let paint = ui.ctx().layer_painter(egui::LayerId::new(egui::Order::Tooltip, Id::unique("scheda di cartella in mano")));
        if let Some(r) = lit {
            paint.rect(r, 4, duck::alpha(p.accent, 0x28), Stroke::new(2.0_f32, p.accent), StrokeKind::Inside);
        }
        let g = paint.layout_no_wrap(name, FontId::proportional(duck::NOTE), p.label);
        let (size, whole) = (g.size() + vec2(38.0, 12.0), ui.ctx().content_rect());
        let r = Rect::from_min_size((at + vec2(12.0, 10.0)).min(whole.max - size), size);
        paint.rect(r, 4, p.solid, Stroke::new(1.0_f32, p.accent), StrokeKind::Inside);
        paint.text(r.left_center() + vec2(16.0, 0.0), Align2::CENTER_CENTER, '\u{f07b}', FontId::proportional(12.5), p.accent);
        paint.galley(r.min + vec2(28.0, 6.0), g, p.label);
        ui.ctx().set_cursor_icon(CursorIcon::Grabbing);
        if down {
            return;
        }
        self.carry = None;
        match to {
            Some(To::Row(n, k)) => {
                if n != from && at.y >= rects[n].top() + TABS || n != from || (k != i && k != i + 1) {
                    let f = self.sides[from].tabs.remove(i);
                    let k = if n == from && k > i { k - 1 } else { k };
                    let k = k.min(self.sides[n].tabs.len());
                    self.sides[n].tabs.insert(k, f);
                    self.sides[n].on = k;
                    self.at = n;
                    let s = &mut self.sides[from];
                    s.on = if n == from { k } else { s.on.min(s.tabs.len().saturating_sub(1)) };
                    if s.tabs.is_empty() {
                        self.sides.remove(from);
                        self.at = 0;
                    }
                }
            }
            Some(To::Split { stacked, first }) => {
                // Da sola, resta dov'è e l'altro pannello parte dalla stessa cartella.
                let f = if self.sides[from].tabs.len() > 1 {
                    let f = self.sides[from].tabs.remove(i);
                    let s = &mut self.sides[from];
                    s.on = s.on.min(s.tabs.len() - 1);
                    f
                } else {
                    let (on, was) = (self.sides[from].tabs[i].on, self.sides[from].tabs[i].was.clone());
                    self.folder(on, Some(was))
                };
                (self.stacked, self.lean) = (stacked, 0.0);
                let at = usize::from(!first);
                self.sides.insert(at, Side { tabs: vec![f], on: 0 });
                self.at = at;
            }
            None => {}
        }
    }
}

impl Folder {
    fn go(&mut self, path: String) {
        self.stepping = false;
        if let Some(b) = &self.b {
            b.go(Some(path));
        }
    }

    fn step(&mut self, ahead: bool) {
        let (from, to) = if ahead { (&mut self.ahead, &mut self.back) } else { (&mut self.back, &mut self.ahead) };
        if let Some(path) = from.pop() {
            to.push(self.was.clone());
            self.go(path);
            self.stepping = true;
        }
    }

    fn up(&mut self) {
        if self.was != "/" {
            self.go(parent(&self.was).into());
        }
    }

    /// Una cartella di qui si rilegge quando cambia; quella della shell va dietro ai `cd`.
    fn keep_up(&mut self, ui: &Ui, shared: &Shared, b: &Browser) {
        const EACH: Duration = Duration::from_millis(400);
        let past = self.looked.map_or(EACH, |t| t.elapsed());
        if past < EACH {
            return ui.ctx().request_repaint_after(EACH - past);
        }
        self.looked = Some(Instant::now());
        let cwd = shared.folder().filter(|_| self.follow);
        let (path, busy, list) = b.shelf(|s| (s.path.clone(), s.busy, s.list.clone()));
        let dir = native(&path);
        // Un file che cresce non tocca la data della cartella; di elenchi enormi si guarda solo quella.
        let sum = if list.len() > 500 { 0 } else { list.iter().filter(|e| !e.dir).filter_map(|e| dir.join(&e.name).metadata().ok()).fold(0u64, |n, m| n.rotate_left(7) ^ m.len()) };
        let stamp = Some((std::fs::metadata(&dir).and_then(|m| m.modified()).ok(), sum));
        if self.cwd.is_some() && cwd != self.cwd {
            self.stepping = false;
            b.go(None);
        } else if !busy && self.stamp.is_some() && stamp != self.stamp {
            b.refresh();
        }
        (self.cwd, self.stamp) = (cwd, stamp);
    }

    /// Dopo una rilettura: se la cartella è un'altra si ricomincia, se è la stessa si tiene ciò che c'è ancora.
    fn settle(&mut self, path: &str, list: &[Entry], here: bool) {
        self.typed = if here && cfg!(windows) { native(path).display().to_string() } else { path.into() };
        if path == self.was {
            if self.tree.is_none() {
                self.pick.retain(|n| list.iter().any(|e| e.name == *n));
            }
            return;
        }
        let was = std::mem::replace(&mut self.was, path.into());
        if !was.is_empty() && !self.stepping {
            self.back.push(was.clone());
            self.ahead.clear();
        }
        self.stepping = false;
        self.pick.clear();
        self.filter.clear();
        self.heavy.clear();
        (self.tree, self.edit, self.batch, self.band, self.anchor) = (None, None, None, None, None);
        // Salendo si ritrova la cartella da cui si viene.
        self.cursor = was.strip_prefix(path.trim_end_matches('/')).and_then(|r| r.strip_prefix('/')).and_then(|r| r.split('/').next()).filter(|n| !n.is_empty()).map(String::from);
        self.pick.extend(self.cursor.clone());
        self.force = Some(0.0);
        self.reveal = self.cursor.is_some();
    }

    fn chosen(&self) -> Vec<String> {
        self.pick.iter().map(|n| join(&self.was, n)).collect()
    }

    fn show(&mut self, ui: &mut Ui, p: &Palette, d: &mut Desk, area: Rect) {
        let mut ui = ui.new_child(UiBuilder::new().id_salt(("cartella", self.id)).max_rect(area.shrink2(vec2(EDGE, 4.0))));
        ui.set_clip_rect(area.intersect(ui.clip_rect()));
        let ui = &mut ui;
        ui.spacing_mut().item_spacing.y = 8.0;
        let hosts = d.hosts;
        let Some(host) = hosts.iter().find(|h| h.id == self.on) else {
            duck::caption(ui, p, tr("Questa macchina non è collegata, o non è nello stesso gruppo."));
            return;
        };
        let Some(machine) = &host.machine else {
            duck::caption(ui, p, tr("La sessione non è collegata."));
            return;
        };
        // Dopo un ricollegamento resta dov'era.
        if self.b.as_ref().is_none_or(|b| !b.end.same(machine)) {
            let b = Browser::sharing(machine.clone(), host.shared.clone(), d.done.clone());
            let to = if self.was.is_empty() { self.first.take() } else { Some(self.was.clone()) };
            b.go(to.filter(|p| !p.is_empty()));
            (self.b, self.turn, self.tree) = (Some(b), 0, None);
        }
        let Some(b) = self.b.clone() else { return };
        let here = host.here();
        if here {
            self.keep_up(ui, &host.shared, &b);
        }
        let (path, list, error, busy, turn, fresh) = b.shelf(|s| (s.path.clone(), s.list.clone(), s.error.clone(), s.busy, s.turn, s.fresh));
        if !busy && fresh < files::changes() && path.starts_with('/') {
            b.refresh();
        }
        if turn != self.turn {
            self.turn = turn;
            self.settle(&path, &list, here);
            if let Some(t) = &self.tree {
                self.tree = Some((b.tree(path.clone(), t.1), t.1));
            }
        }
        // L'elenco che si vede: la cartella, o tutto ciò che c'è sotto.
        if let Some((_, was)) = &self.tree
            && *was != *d.hidden
        {
            self.tree = Some((b.tree(path.clone(), *d.hidden), *d.hidden));
        }
        let deep = self.tree.as_ref().map(|t| t.0.read());
        let (list, seen, digging) = deep.map_or((list, 0, false), |(l, n, busy)| (l, n, busy));
        let key = (turn, seen, self.filter.clone(), self.by, self.down, *d.hidden, self.tree.is_some(), b.leaving());
        if self.shown_for.as_ref() != Some(&key) {
            let mut shown = arrange(&list, &self.filter, self.by, self.down, *d.hidden);
            let leaving = &key.7;
            if !leaving.is_empty() {
                let visible = |name: &str| {
                    let p = join(&path, name);
                    !leaving.iter().any(|g| p.strip_prefix(g.as_str()).is_some_and(|r| r.is_empty() || r.starts_with('/')))
                };
                shown.retain(|i| visible(&list[*i].name));
                self.pick.retain(|name| visible(name));
            }
            self.shown = Arc::new(shown);
            self.shown_for = Some(key);
        }
        let shown = self.shown.clone();

        // Prima della barra: i pezzi del percorso, che vengono dopo, hanno la precedenza.
        // Finché non si sa quale cartella è, non ci si può lasciare niente.
        if path.starts_with('/') {
            d.spots.push(Perch { on: self.on, rect: area, path: path.clone() });
        }
        // L'Invio che chiude un campo qui sotto non deve valere anche per l'elenco.
        let ready = ui.memory(|m| m.has_focus(list_id(self.id)));
        self.bar(ui, p, d, host, &b, &path);
        if busy || digging {
            // Una riga sottile che scorre: la cartella di prima resta leggibile.
            let line = Rect::from_min_size(ui.cursor().min - vec2(0.0, 5.0), vec2(ui.available_width(), 1.5));
            let at = (ui.input(|i| i.time) * 0.9).fract() as f32;
            let w = line.width() * 0.3;
            let x = line.left() - w + (line.width() + w) * at;
            ui.painter().with_clip_rect(line).rect_filled(Rect::from_min_size(pos2(x, line.top()), vec2(w, 1.5)), 0, p.accent);
            ui.ctx().request_repaint_after(Duration::from_millis(16));
        }
        if let Some(e) = &error {
            ui.add(egui::Label::new(egui::RichText::new(e).size(duck::NOTE).color(p.red)).wrap());
        }
        self.new_folder(ui, d, &b, &path);

        let foot = self.foot_height(ui, d, area);
        let mut body = Rect::from_min_max(pos2(area.left() + EDGE, ui.cursor().top()), pos2(area.right() - EDGE, area.bottom() - foot));
        let open = ui.ctx().animate_bool_with_time_and_easing(Id::unique(("guarda dentro", self.id)), self.look, 0.2, motion::out);
        if open > 0.0 {
            let side = body.width() >= 520.0;
            let r = if side { body.with_min_x((body.right() - body.width() * 0.45 * open).round()) } else { body.with_min_y((body.bottom() - body.height() * 0.5 * open).round()) };
            let gap = 8.0 * open;
            body = if side { body.with_max_x(r.left() - gap) } else { body.with_max_y(r.top() - gap) };
            sheet_card(ui, p, r);
            self.inside(ui, p, &b, &list, r);
        }
        sheet_card(ui, p, body);
        let body = body.shrink(4.0);
        self.keyboard(ui, d, &b, host, &list, &shown, body, ready);
        if let Some(b) = &mut self.batch {
            b.make();
        }
        self.rows(ui, p, d, &b, host, &list, &shown, body);
        if shown.is_empty() && !busy && !digging && error.is_none() {
            let say = if self.filter.is_empty() { tr("Cartella vuota") } else { tr("Nessun file con questo nome") };
            ui.painter().with_clip_rect(body).text(body.center(), Align2::CENTER_CENTER, say, FontId::proportional(duck::NOTE), p.label_3);
        }
        self.foot(ui, p, d, &b, &list, &shown, Rect::from_min_max(pos2(area.left(), area.bottom() - foot), area.max));
    }

    // ---- in cima ----

    /// Come si vede la cartella, i preferiti e il resto.
    fn tools(&mut self, ui: &mut Ui, p: &Palette, d: &mut Desk, host: &Host, b: &Browser, path: &str) {
        if view_button(ui, p, *d.tiles).clicked() {
            *d.tiles = !*d.tiles;
            self.reveal = self.cursor.is_some();
        }
        let loved = host.places.iter().any(|x| x == path);
        let star = tool(ui, p, '\u{f005}', tr("Preferiti e recenti"), loved);
        self.places(&star, d, host, path, loved);
        let more = tool(ui, p, '\u{f142}', tr("Altro"), false);
        egui::Popup::menu(&more).close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside).show(|ui| {
            duck::menu(ui, |ui| self.folder_menu(ui, d, b, path));
        });
    }

    fn bar(&mut self, ui: &mut Ui, p: &Palette, d: &mut Desk, host: &Host, b: &Browser, path: &str) {
        let here = host.here();
        // Su Windows il percorso si mostra e si scrive com'è là.
        let text = if here && cfg!(windows) && path != "/" { native(path).display().to_string() } else { path.to_string() };
        ui.allocate_ui_with_layout(vec2(ui.available_width(), KEY), egui::Layout::left_to_right(egui::Align::Center), |ui| {
            ui.spacing_mut().item_spacing.x = 3.0;
            let wide = ui.available_width() > 250.0;
            ui.add_enabled_ui(!self.back.is_empty(), |ui| {
                if tool(ui, p, '\u{f060}', tr("Indietro"), false).clicked() {
                    self.step(false);
                }
            });
            if wide {
                ui.add_enabled_ui(!self.ahead.is_empty(), |ui| {
                    if tool(ui, p, '\u{f061}', tr("Avanti"), false).clicked() {
                        self.step(true);
                    }
                });
            }
            if tool(ui, p, '\u{f062}', tr("Cartella superiore"), false).clicked() {
                self.up();
            }
            let room = (ui.available_width() - 3.0 * (KEY + 3.0)).max(20.0);
            self.trail(ui, p, d, host, b, path, &text, room);
            self.tools(ui, p, d, host, b, path);
        });
    }

    /// Il percorso: ogni pezzo è una cartella in cui andare, o in cui lasciare qualcosa.
    #[allow(clippy::too_many_arguments)]
    fn trail(&mut self, ui: &mut Ui, p: &Palette, d: &mut Desk, host: &Host, b: &Browser, path: &str, text: &str, room: f32) {
        let hint = tr("Vuoto e Invio: la cartella in cui sta la shell");
        if self.typing {
            *d.keys = true;
            let r = ui.add_sized([room, KEY], TextEdit::singleline(&mut self.typed).font(FontId::proportional(duck::NOTE)).frame(egui::Frame::NONE.fill(p.bg_field).stroke(Stroke::new(1.0_f32, p.accent)).corner_radius(duck::FIELD).inner_margin(egui::Margin::symmetric(8, 0))).align(Align2::LEFT_CENTER));
            if r.lost_focus() {
                if ui.input(|i| i.key_pressed(Key::Enter)) {
                    self.stepping = false;
                    let to = Some(self.typed.trim().to_string()).filter(|t| !t.is_empty());
                    b.go(to.or_else(|| (self.on == HERE).then(|| "~".into())));
                }
                self.typed = text.into();
                self.typing = false;
                ui.memory_mut(|m| m.request_focus(list_id(self.id)));
            } else if !r.has_focus() {
                r.request_focus();
            }
            r.on_hover_text(hint);
            return;
        }
        let (r, resp) = ui.allocate_exact_size(vec2(room, KEY), Sense::click());
        resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::TextInput, true, path));
        ui.painter().rect(r, duck::FIELD, p.bg_field, Stroke::new(1.0_f32, p.border), StrokeKind::Inside);
        let resp = resp.on_hover_text(format!("{text}\n{hint}")).on_hover_cursor(CursorIcon::Text);
        let paint = ui.painter().with_clip_rect(r);
        let mut parts: Vec<(String, String, egui::Color32)> = crumbs(path).into_iter().map(|(n, t)| (n, t, p.label_2)).collect();
        let root = if d.many { (host.name.clone(), p.accent_text) } else { ("/".into(), p.label_2) };
        parts.insert(0, (root.0, "/".into(), root.1));
        if let Some(l) = parts.last_mut().filter(|l| l.1 != "/" || !d.many) {
            l.2 = p.label;
        }
        let sep = paint.layout_no_wrap("›".into(), FontId::proportional(duck::NOTE), p.label_3);
        let wide = |n: usize| if n == 0 { 9.0 } else { sep.size().x + 8.0 };
        let mut g: Vec<_> = parts.iter().map(|x| paint.layout_no_wrap(x.0.clone(), FontId::proportional(duck::NOTE), x.2)).collect();
        // Di un percorso lungo conta la fine: si toglie dall'inizio, ma il nome della macchina resta.
        let mut from = 1;
        let all = |g: &[Arc<egui::Galley>], from: usize| g.iter().enumerate().filter(|(i, _)| *i == 0 || *i >= from).map(|(i, g)| g.size().x + wide(i)).sum::<f32>() + if from > 1 { 14.0 } else { 0.0 };
        while from + 1 < g.len() && all(&g, from) > room - 10.0 {
            from += 1;
        }
        if let Some(n) = g.len().checked_sub(1).filter(|n| *n > 0) {
            let rest = all(&g, from) - g[n].size().x;
            g[n] = duck::line(ui, &parts[n].0, duck::NOTE, parts[n].2, (room - 10.0 - rest).max(24.0));
        }
        let mut x = r.left();
        for (i, g) in g.into_iter().enumerate() {
            if i > 0 && i < from {
                if i == 1 {
                    paint.text(pos2(x + 6.0, r.center().y), Align2::LEFT_CENTER, "…", FontId::proportional(duck::NOTE), p.label_3);
                    x += 14.0;
                }
                continue;
            }
            if i > 0 {
                paint.galley(pos2(x + 4.0, r.center().y - sep.size().y * 0.5), sep.clone(), p.label_3);
            }
            x += wide(i);
            let q = Rect::from_min_size(pos2(x, r.top()), vec2(g.size().x, r.height()));
            x = q.right();
            let hot = ui.interact(q.expand2(vec2(3.0, 0.0)).intersect(r), Id::unique(("pezzo di percorso", self.id, i)), Sense::click()).on_hover_cursor(CursorIcon::PointingHand);
            if hot.hovered() {
                paint.rect_filled(q.expand2(vec2(3.0, -4.0)), 3, p.bg_hover);
            }
            paint.galley(pos2(q.left(), r.center().y - g.size().y * 0.5), g, p.label);
            d.spots.push(Perch { on: self.on, rect: q, path: parts[i].1.clone() });
            if hot.clicked() {
                self.go(parts[i].1.clone());
            }
        }
        if resp.clicked() {
            self.typing = true;
        }
    }

    fn places(&mut self, star: &egui::Response, d: &mut Desk, host: &Host, path: &str, loved: bool) {
        let mut to = None;
        egui::Popup::menu(star).close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside).show(|ui| {
            duck::menu(ui, |ui| {
                if item(ui, '\u{ea6a}', if loved { tr("Togli dai preferiti") } else { tr("Aggiungi ai preferiti") }, "") {
                    d.out.push(Ask::Star(self.on, path.into()));
                }
                let mut row = |ui: &mut Ui, path: &str| {
                    let c = duck::palette(ui.visuals().dark_mode);
                    let (r, resp) = ui.allocate_exact_size(vec2(ui.available_width(), ui.spacing().interact_size.y), Sense::click());
                    resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, path));
                    ui.painter().rect_filled(r, duck::CONTROL, c.over.gamma_multiply(duck::hover(ui, &resp)));
                    ui.painter().text(r.left_center() + vec2(14.0, 0.0), Align2::CENTER_CENTER, '\u{f07b}', FontId::proportional(11.0), c.accent);
                    let shown = if host.here() && cfg!(windows) { native(path).display().to_string() } else { path.to_string() };
                    let g = duck::path_line(ui, &shown, duck::NOTE, c.label, r.width() - 34.0);
                    ui.painter().galley(pos2(r.left() + 26.0, r.center().y - g.size().y * 0.5), g, c.label);
                    if resp.clicked() {
                        to = Some(path.to_string());
                        ui.close();
                    }
                };
                if !host.places.is_empty() {
                    ui.separator();
                    duck::menu_title(ui, tr("Preferiti"));
                    host.places.iter().for_each(|x| row(ui, x));
                }
                let mut own: Vec<String> = vec![];
                if host.here() {
                    ui.separator();
                    duck::menu_title(ui, tr("Su questo computer"));
                    own = [files::here::home(), files::desktop(), files::downloads()].iter().map(|x| files::here::common(x)).collect();
                    // Dove non c'è una cartella dei download è quella personale.
                    own.dedup();
                    if own.len() > 1 && own.first() == own.last() {
                        own.pop();
                    }
                    own.iter().for_each(|x| row(ui, x));
                }
                let recent: Vec<_> = d.recent.iter().filter(|x| x.0 == self.on && x.1 != path && !host.places.contains(&x.1) && !own.contains(&x.1)).take(6).collect();
                if !recent.is_empty() {
                    ui.separator();
                    duck::menu_title(ui, tr("Recenti"));
                    recent.into_iter().for_each(|x| row(ui, &x.1));
                }
            });
        });
        if let Some(t) = to {
            self.go(t);
        }
    }

    /// Ciò che si può fare nella cartella: sta dietro ai tre punti e al tasto destro nel vuoto.
    fn folder_menu(&mut self, ui: &mut Ui, d: &mut Desk, b: &Browser, path: &str) {
        let paste = command("V");
        let hit = duck::quick(ui, &[('\u{ea80}', tr("Cartella"), "", true), ('\u{ea7f}', tr("File"), "", true), ('\u{eac0}', tr("Incolla"), &paste, true), ('\u{eb37}', tr("Rileggi"), "F5", true)]);
        match hit {
            Some(n @ (0 | 1)) => self.edit = Some(Edit { old: None, file: n == 1, text: String::new(), focus: true }),
            Some(2) => d.out.push(Ask::Paste(self.on, path.into())),
            Some(_) => b.refresh(),
            None => {}
        }
        if b.can_undo() && item(ui, '\u{eae2}', tr("Annulla l'ultimo spostamento"), &command("Z")) {
            b.undo();
        }
        ui.separator();
        if item(ui, '\u{eb56}', tr("Apri in un pannello accanto"), "") {
            d.steps.push(Step::Beside(self.on, path.into()));
        }
        if item(ui, '\u{ea85}', tr("Apri qui una console"), "") {
            d.out.push(Ask::Console(self.on, path.into()));
        }
        if item(ui, '\u{eb15}', tr("Copia il percorso"), "") {
            self.copy_path(ui, d, &[path.to_string()]);
        }
        ui.separator();
        for (by, name, icon) in [(By::Name, tr("Ordina per nome"), '\u{f05bd}'), (By::When, tr("Ordina per data"), '\u{eab0}'), (By::Size, tr("Ordina per peso"), '\u{f05a1}')] {
            if duck::option_with(ui, self.by == by, name, Some(&duck::sign(icon))).clicked() {
                self.sort(by);
            }
        }
        ui.separator();
        for (tiles, name, icon) in [(false, tr("Elenco"), '\u{f03a}'), (true, tr("Icone grandi"), '\u{f009}')] {
            if duck::option_with(ui, *d.tiles == tiles, name, Some(&duck::sign(icon))).clicked() {
                *d.tiles = tiles;
                self.reveal = self.cursor.is_some();
            }
        }
        ui.separator();
        if duck::option_with(ui, *d.hidden, tr("File nascosti"), Some(&duck::sign('\u{eae7}'))).clicked() {
            *d.hidden = !*d.hidden;
        }
    }

    /// Lo stesso criterio due volte lo capovolge; date e pesi cominciano dai più grandi.
    fn sort(&mut self, by: By) {
        self.down = if self.by == by { !self.down } else { by != By::Name };
        self.by = by;
    }

    fn copy_path(&self, ui: &Ui, d: &Desk, paths: &[String]) {
        let here = d.hosts.iter().any(|h| h.id == self.on && h.here());
        ui.ctx().copy_text(paths.iter().map(|x| if here { native(x).display().to_string() } else { x.clone() }).collect::<Vec<_>>().join("\n"));
    }

    fn new_folder(&mut self, ui: &mut Ui, d: &mut Desk, b: &Browser, path: &str) {
        let Some(e) = self.edit.as_mut().filter(|e| e.old.is_none()) else { return };
        *d.keys = true;
        let r = ui.add(duck::field(&mut e.text).hint_text(if e.file { tr("Nome del file") } else { tr("Nome della cartella") }).desired_width(f32::INFINITY));
        if std::mem::take(&mut e.focus) {
            r.request_focus();
        } else if r.lost_focus() {
            let name = e.text.trim().to_string();
            if ui.input(|i| i.key_pressed(Key::Enter)) && good_name(&name) {
                b.make(join(path, &name), !e.file);
                (self.cursor, self.reveal) = (Some(name.clone()), true);
                self.pick = BTreeSet::from([name]);
            }
            self.edit = None;
            ui.memory_mut(|m| m.request_focus(list_id(self.id)));
        }
    }

    // ---- l'elenco ----

    fn select(&mut self, name: &str, list: &[Entry], shown: &[usize], m: Modifiers) {
        let at = |n: &str| shown.iter().position(|i| list[*i].name == n);
        let more = m.command || m.ctrl;
        if m.shift
            && let (Some(a), Some(z)) = (self.anchor.as_deref().and_then(at), at(name))
        {
            if !more {
                self.pick.clear();
            }
            self.pick.extend(shown[a.min(z)..=a.max(z)].iter().map(|i| list[*i].name.clone()));
        } else if more {
            if !self.pick.remove(name) {
                self.pick.insert(name.into());
            }
            self.anchor = Some(name.into());
        } else {
            self.pick = BTreeSet::from([name.to_string()]);
            self.anchor = Some(name.into());
        }
        self.cursor = Some(name.into());
    }

    fn open(&mut self, d: &mut Desk, host: &Host, e: &Entry) {
        let full = join(&self.was, &e.name);
        if e.dir {
            self.go(full);
        } else if host.here() {
            d.out.push(Ask::Open(full));
        } else if e.odd || crate::opened::program(&e.name) {
            // Un programma preso da un server non si avvia da qui.
            d.out.push(Ask::Download(self.on, vec![full]));
        } else {
            d.out.push(Ask::Edit(self.on, vec![full]));
        }
    }

    fn rename(&mut self, list: &[Entry], shown: &[usize]) {
        // Trovati in cartelle diverse si rinominano uno per volta.
        let flat = self.pick.iter().all(|n| !n.contains('/'));
        if self.pick.len() > 1 && flat {
            let names = shown.iter().map(|i| &list[*i]).filter(|e| self.pick.contains(&e.name)).map(|e| (e.name.clone(), e.mtime)).collect();
            self.batch = Some(Batch { names, text: format!("{{{}}}", tr("nome")), find: String::new(), with: String::new(), focus: true, new: vec![], made: String::new() });
        } else if let Some(n) = self.pick.first().cloned() {
            self.edit = Some(Edit { text: leaf(&n).into(), old: Some(n.clone()), file: false, focus: true });
            (self.cursor, self.reveal) = (Some(n), true);
        }
    }

    /// Via subito, con qualche secondo per ripensarci; `forever` chiede, e salta il cestino.
    fn remove(&mut self, d: &mut Desk, b: &Browser, list: &[Entry], shown: &[usize], forever: bool) {
        let entries: Vec<Entry> = list.iter().filter(|e| self.pick.contains(&e.name)).cloned().collect();
        if entries.is_empty() {
            return;
        }
        if confirm_removal(matches!(&b.end, Machine::Here(_)), forever, &entries) {
            return d.out.push(Ask::Remove { at: b.clone(), dir: self.was.clone(), entries, forever });
        }
        // Il cursore passa a chi viene dopo, così si può continuare.
        let at = shown.iter().rposition(|i| self.pick.contains(&list[*i].name)).unwrap_or(0);
        let left = |i: &&usize| !self.pick.contains(&list[**i].name);
        self.cursor = shown[at..].iter().find(left).or_else(|| shown[..at].iter().rev().find(left)).map(|i| list[*i].name.clone());
        self.pick.clear();
        self.anchor = None;
        b.discard(self.was.clone(), entries);
    }

    #[allow(clippy::too_many_arguments)]
    fn keyboard(&mut self, ui: &mut Ui, d: &mut Desk, b: &Browser, host: &Host, list: &[Entry], shown: &[usize], body: Rect, ready: bool) {
        let id = list_id(self.id);
        if !ui.memory(|m| m.has_focus(id)) {
            return;
        }
        *d.keys = true;
        ui.memory_mut(|m| m.set_focus_lock_filter(id, egui::EventFilter { tab: true, horizontal_arrows: true, vertical_arrows: true, escape: true }));
        if !ready || egui::Popup::is_any_open(ui.ctx()) || self.band.is_some() {
            return;
        }
        let lay = Lay::of(body.width() - 14.0, *d.tiles);
        let step = lay.cols as isize;
        // Affiancate, destra e sinistra scorrono la fila; nell'elenco entrano ed escono dalle cartelle.
        let beside = *d.tiles;
        let page = ((body.height() / lay.size.y) as isize - if beside { 0 } else { 2 }).max(1) * step;
        for e in ui.input(|i| i.events.clone()) {
            match e {
                Event::Copy if !self.pick.is_empty() => d.out.push(Ask::Clip(self.on, self.chosen(), false)),
                Event::Cut if !self.pick.is_empty() => d.out.push(Ask::Clip(self.on, self.chosen(), true)),
                Event::Text(t) if t == " " => self.look = !self.look,
                // Si comincia a scrivere e si cerca, senza premere altro.
                Event::Text(t) if !t.chars().any(char::is_control) => {
                    // Il campo si disegna dopo, in questo stesso fotogramma: la lettera la prende lui.
                    let f = Id::unique(("filtro dei file", self.id));
                    let mut s = egui::text_edit::TextEditState::default();
                    s.cursor.set_char_range(Some(egui::text::CCursorRange::one(egui::text::CCursor::new(self.filter.chars().count()))));
                    s.store(ui.ctx(), f);
                    ui.memory_mut(|m| m.request_focus(f));
                }
                Event::Key { key, pressed: true, modifiers: m, .. } => {
                    let cmd = m.command || m.ctrl;
                    let mut by = 0;
                    match key {
                        Key::ArrowUp if m.alt || cmd => self.up(),
                        Key::ArrowLeft if m.alt => self.step(false),
                        Key::ArrowRight if m.alt => self.step(true),
                        Key::ArrowUp => by = -step,
                        Key::ArrowDown => by = step,
                        Key::ArrowLeft if beside && !cmd => by = -1,
                        Key::ArrowRight if beside && !cmd => by = 1,
                        Key::PageUp => by = -page,
                        Key::PageDown => by = page,
                        Key::Home => by = -(shown.len() as isize),
                        Key::End => by = shown.len() as isize,
                        Key::Backspace | Key::ArrowLeft if !cmd => self.up(),
                        Key::Delete | Key::Backspace => self.remove(d, b, list, shown, m.shift),
                        Key::Enter | Key::ArrowRight => {
                            if let Some(e) = self.cursor.as_ref().and_then(|c| shown.iter().map(|i| &list[*i]).find(|e| e.name == *c)).filter(|e| key == Key::Enter || e.dir) {
                                self.open(d, host, &e.clone());
                            }
                        }
                        Key::F2 => self.rename(list, shown),
                        // Con Ctrl fisico su macOS arrivano tasti, non gli eventi di ⌘.
                        Key::C | Key::X
                            if m.ctrl && !m.alt && !m.shift && !self.pick.is_empty() =>
                        {
                            d.out.push(Ask::Clip(self.on, self.chosen(), key == Key::X));
                        }
                        Key::V if m.ctrl && !m.alt && !m.shift && self.was.starts_with('/') => {
                            d.out.push(Ask::Paste(self.on, self.was.clone()));
                        }
                        Key::F5 => b.refresh(),
                        Key::A if cmd => self.pick = shown.iter().map(|i| list[*i].name.clone()).collect(),
                        Key::Z if cmd => if b.going().is_some() { b.restore() } else { b.undo() },
                        Key::F if cmd => ui.memory_mut(|m| m.request_focus(Id::unique(("filtro dei file", self.id)))),
                        Key::Escape => {
                            if d.moving.is_some() {
                                *d.moving = None;
                            } else if !self.filter.is_empty() || self.tree.is_some() {
                                self.filter.clear();
                                self.tree = None;
                            } else if self.look {
                                self.look = false;
                            } else if !self.pick.is_empty() {
                                self.pick.clear();
                            } else {
                                d.out.push(Ask::Leave);
                            }
                        }
                        _ => {}
                    }
                    if by != 0 && !shown.is_empty() {
                        let last = shown.len() as isize - 1;
                        let at = self.cursor.as_ref().and_then(|c| shown.iter().position(|i| list[*i].name == *c));
                        let to = at.map_or(if by > 0 { 0 } else { last }, |n| {
                            let n = n as isize;
                            // Dalla prima fila non si sale di lato; in giù, da una fila piena si arriva all'ultimo.
                            if by == -step && n + by < 0 || by == step && n / step == last / step { n } else { (n + by).clamp(0, last) }
                        });
                        let name = list[shown[to as usize]].name.clone();
                        if self.anchor.is_none() {
                            self.anchor = self.cursor.clone();
                        }
                        self.select(&name, list, shown, if m.shift { Modifiers::SHIFT } else { Modifiers::NONE });
                        self.reveal = true;
                    }
                }
                _ => {}
            }
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn rows(&mut self, ui: &mut Ui, p: &Palette, d: &mut Desk, b: &Browser, host: &Host, list: &[Entry], shown: &[usize], body: Rect) {
        // Quali colonne ci stanno.
        let w = body.width();
        let (size, when, rwx) = (if w >= 210.0 { 72.0 } else { 0.0 }, if w >= 270.0 { 96.0 } else { 0.0 }, if w >= 560.0 && list.iter().any(|e| e.mode.is_some()) { 112.0 } else { 0.0 });
        let edge = body.right() - 14.0;
        let cols = (edge - size - when - rwx, edge - size - when, edge - size, edge);
        let tiles = *d.tiles;
        let body = if tiles {
            body
        } else {
            let head = body.with_max_y(body.top() + 20.0);
            self.headings(ui, p, head, cols);
            body.with_min_y(head.bottom())
        };
        if body.height() < 4.0 {
            return;
        }
        let id = list_id(self.id);
        let mut rows = ui.new_child(UiBuilder::new().max_rect(body.shrink2(vec2(4.0, 0.0))));
        rows.set_clip_rect(body.intersect(ui.clip_rect()));
        rows.spacing_mut().item_spacing.y = 0.0;
        let clip = rows.clip_rect();
        // Lo spazio vuoto sotto l'elenco si comporta come la cartella.
        let blank = rows.interact(body, id, Sense::click_and_drag());
        let pressed = rows.input(|i| i.pointer.any_pressed().then(|| i.pointer.interact_pos()).flatten()).filter(|at| body.contains(*at));
        if pressed.is_some() && self.edit.is_none() && !egui::Popup::is_any_open(rows.ctx()) && self.batch.is_none() {
            blank.request_focus();
        }
        // Anche lo spazio, su ciò che ha la tastiera, per egui è un clic.
        if blank.clicked_by(egui::PointerButton::Primary) {
            self.pick.clear();
        }
        let origin = rows.input(|i| i.pointer.press_origin());
        let loose = d.moving.is_none() && self.batch.is_none();
        if blank.drag_started_by(egui::PointerButton::Primary) && loose {
            self.start_band(&rows, body, origin);
        }
        // La riga in cui si è si porta in vista quanto basta.
        let tall = body.height();
        let lay = Lay::of(body.width() - 14.0, tiles);
        let full = lay.lines(shown.len()) as f32 * lay.size.y;
        if std::mem::take(&mut self.reveal)
            && let Some(n) = self.cursor.as_ref().and_then(|c| shown.iter().position(|i| list[*i].name == *c))
        {
            let (top, off) = (lay.at(n).top(), self.force.unwrap_or(self.offset));
            self.force = Some(off.min(top).max(top + lay.size.y - tall).max(0.0));
        }
        self.pull_band(&rows, body, full, lay, list, shown);
        let mut area = ScrollArea::vertical().id_salt(("righe", self.id)).auto_shrink(false);
        if let Some(y) = self.force.take() {
            area = area.vertical_scroll_offset(y);
        }
        let now = clock::now();
        let words: Vec<String> = self.filter.split_whitespace().map(str::to_lowercase).collect();
        let some = !self.pick.is_empty();
        let from = motion::mark(&rows);
        let out = area.show_rows(&mut rows, lay.size.y, lay.lines(shown.len()), |ui, range| {
            for line in range {
                let (whole, _) = ui.allocate_exact_size(vec2(ui.available_width() - 6.0, lay.size.y), Sense::hover());
                for n in line * lay.cols..((line + 1) * lay.cols).min(shown.len()) {
                    let e = &list[shown[n]];
                    let r = if tiles { Lay::face(Rect::from_min_size(whole.min + vec2(lay.at(n).left(), 0.0), lay.size)) } else { whole };
                    let resp = ui.interact(r, ui.scope_id().with(("nome", self.id, &e.name)), Sense::click_and_drag());
                    self.row(ui, p, d, b, host, list, shown, e, r, resp, Look { cols, clip, now, words: &words, some, origin, loose, body, tiles });
                }
            }
        });
        // Cambiando vista le cose arrivano da sotto.
        motion::enter(&rows, Id::unique(("vista dei file", self.id)), u64::from(tiles), from, vec2(0.0, 14.0), 0.0);
        self.offset = out.state.clamped_offset().y;
        if let Some(b) = &self.band
            && let Some(at) = ui.input(|i| i.pointer.latest_pos())
        {
            let top = body.top() - self.offset;
            let r = Rect::from_two_pos(pos2(b.from.x, b.from.y + top), at).intersect(body);
            let paint = ui.painter().with_clip_rect(clip);
            paint.rect(r, 2, duck::alpha(p.accent, 0x20), Stroke::new(1.0_f32, p.accent), StrokeKind::Inside);
        }
        duck::context(&blank, |ui| self.folder_menu(ui, d, b, &self.was.clone()));
    }

    fn headings(&mut self, ui: &mut Ui, p: &Palette, r: Rect, cols: (f32, f32, f32, f32)) {
        ui.painter().hline(r.x_range(), r.bottom() - 0.5, Stroke::new(1.0_f32, p.separator));
        let mut head = |by: Option<By>, x: std::ops::Range<f32>, name: &str, right: bool| {
            if x.end - x.start < 20.0 {
                return;
            }
            let q = Rect::from_x_y_ranges(x.start..=x.end, r.y_range());
            let on = by == Some(self.by);
            let resp = ui.interact(q, Id::unique(("colonna", self.id, name)), Sense::click());
            let c = if resp.hovered() && by.is_some() { p.label } else if on { p.label_2 } else { p.label_3 };
            let t = if on { format!("{name} {}", if self.down { '\u{f0d7}' } else { '\u{f0d8}' }) } else { name.into() };
            let (at, how) = if right { (q.right_center(), Align2::RIGHT_CENTER) } else { (q.left_center(), Align2::LEFT_CENTER) };
            ui.painter().text(at, how, t, FontId::proportional(duck::NOTE), c);
            if let Some(by) = by {
                resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, name));
                if resp.on_hover_cursor(CursorIcon::PointingHand).clicked() {
                    self.sort(by);
                }
            }
        };
        head(Some(By::Name), r.left() + 50.0..cols.0 - 6.0, tr("Nome"), false);
        head(None, cols.0 + 8.0..cols.1, tr("Permessi"), true);
        head(Some(By::When), cols.1..cols.2, tr("Modificato"), true);
        head(Some(By::Size), cols.2..cols.3, tr("Peso"), true);
    }

    fn start_band(&mut self, ui: &Ui, body: Rect, origin: Option<Pos2>) {
        let Some(at) = origin else { return };
        let keep = ui.input(|i| i.modifiers.command || i.modifiers.ctrl || i.modifiers.shift);
        let base = if keep { self.pick.clone() } else { BTreeSet::new() };
        self.band = Some(Band { from: pos2(at.x, at.y - body.top() + self.offset), base });
    }

    /// Il riquadro sceglie ciò che tocca; oltre il bordo l'elenco scorre da solo.
    fn pull_band(&mut self, ui: &Ui, body: Rect, full: f32, lay: Lay, list: &[Entry], shown: &[usize]) {
        let Some(band) = &self.band else { return };
        let (at, down, dt) = ui.input(|i| (i.pointer.latest_pos(), i.pointer.primary_down(), i.stable_dt.min(0.05)));
        let (Some(at), true) = (at, down) else {
            self.band = None;
            return;
        };
        let over = if at.y < body.top() { at.y - body.top() } else if at.y > body.bottom() { at.y - body.bottom() } else { 0.0 };
        let mut offset = self.offset;
        if over != 0.0 {
            offset = (offset + over.clamp(-60.0, 60.0) * 12.0 * dt).clamp(0.0, (full - body.height()).max(0.0));
            self.force = Some(offset);
            ui.ctx().request_repaint();
        }
        let y = at.y - body.top() + offset;
        self.pick.clone_from(&band.base);
        let left = body.left() + 4.0;
        let (one, two) = (pos2(band.from.x - left, band.from.y), pos2(at.x - left, y));
        self.pick.extend(touched(lay, shown.len(), one, two).map(|n| list[shown[n]].name.clone()));
        // Da qui riparte Maiusc.
        let under = |q: Pos2| touched(lay, shown.len(), q, q).next().map(|n| list[shown[n]].name.clone());
        self.anchor = under(one);
        self.cursor = under(two).or(self.cursor.take());
    }

    #[allow(clippy::too_many_arguments)]
    fn row(&mut self, ui: &mut Ui, p: &Palette, d: &mut Desk, b: &Browser, host: &Host, list: &[Entry], shown: &[usize], e: &Entry, r: Rect, resp: egui::Response, l: Look) {
        let full = join(&self.was, &e.name);
        let on = self.pick.contains(&e.name);
        // Spostando si sceglie una cartella: i file restano visibili, ma in secondo piano.
        let off = d.moving.as_ref().is_some_and(|(m, all)| !e.dir || (*m == self.on && all.contains(&full)));
        let batch = self.batch.as_ref().filter(|_| on).and_then(|b| b.names.iter().position(|n| n.0 == e.name));
        resp.widget_info(|| egui::WidgetInfo::selected(egui::Role::ListItem, true, on, &e.name));
        let focus = ui.memory(|m| m.has_focus(list_id(self.id)));
        if on || (resp.hovered() && !off && self.band.is_none()) {
            let round = if l.tiles { duck::PANEL } else { duck::CONTROL };
            ui.painter().rect_filled(r, round, if on { picked(p) } else { p.bg_hover });
            if on {
                ui.painter().rect_stroke(r, round, Stroke::new(1.5_f32, p.accent), StrokeKind::Inside);
            }
        }
        if focus && self.cursor.as_deref() == Some(&e.name) {
            ui.painter().rect_stroke(r, if l.tiles { duck::PANEL } else { duck::CONTROL }, Stroke::new(1.0_f32, p.accent.gamma_multiply(0.6)), StrokeKind::Inside);
        }
        let name = leaf(&e.name);
        let dim = if off { p.label_3 } else if name.starts_with('.') { p.label_2 } else { p.label };
        let (resp, grip) = if l.tiles {
            match self.tile(ui, p, d, b, e, r, resp, &l, dim, off, batch) {
                Some(x) => x,
                None => return,
            }
        } else {
            // La casella si vede quando serve, ma il suo posto c'è sempre.
            let boxed = Rect::from_center_size(r.left_center() + vec2(12.0, 0.0), vec2(13.0, 13.0));
            if loose_box(d, self.batch.is_some()) && (l.some || resp.hovered()) {
                if on {
                    ui.painter().rect_filled(boxed, 3, p.accent);
                    ui.painter().text(boxed.center(), Align2::CENTER_CENTER, '\u{f00c}', FontId::proportional(8.0), p.on_accent);
                } else {
                    ui.painter().rect_stroke(boxed, 3, Stroke::new(1.0_f32, p.border), StrokeKind::Inside);
                }
            }
            figure(ui, e, r.left_center() + vec2(33.0, 0.0), 19.0, off || name.starts_with('.'));
            let (a, z, k, end) = l.cols;
            let side = |x: f32, t: String, room: f32| {
                let g = measure(ui, &t, p.label_3, room - 4.0);
                ui.painter().galley(pos2(x - g.size().x, r.center().y - g.size().y / 2.0), g, p.label_3);
            };
            let start = r.left() + 46.0;
            let mut stop = a - 6.0;
            if let Some(n) = batch.and_then(|n| self.batch.as_ref()?.new.get(n)) {
                // Il nome che avrà, e com'era.
                let clash = n.1;
                let g = duck::line(ui, &n.0, duck::NOTE, if clash { p.red } else if n.0 == e.name { p.label } else { p.accent_text }, (end - start) * 0.6);
                ui.painter().galley(pos2(start, r.center().y - g.size().y * 0.5), g, p.label);
                if n.0 != e.name {
                    let g = duck::line(ui, &tf!("era {}", e.name), duck::NOTE, p.label_3, (end - start) * 0.38);
                    ui.painter().galley(pos2(end - g.size().x, r.center().y - g.size().y * 0.5), g, p.label_3);
                }
                return;
            }
            if end - k > 1.0
                && e.dir
                && let Some(w) = self.heavy.get_mut(&e.name)
            {
                w.read();
                side(end, w.say(), end - k);
            }
            if end - k > 1.0 && !e.dir {
                side(end, files::size(e.size), end - k);
            }
            if k - z > 1.0
                && let Some(t) = e.mtime
            {
                side(k, clock::ago(t.into(), l.now), k - z);
            }
            if z - a > 1.0
                && let Some(m) = e.mode
            {
                ui.painter().text(pos2(z, r.center().y), Align2::RIGHT_CENTER, rights(m), FontId::monospace(duck::NOTE), p.label_3);
            }
            if e.size == 0 && e.dir && k - z < 1.0 {
                stop = end;
            }
            if self.edit.as_ref().is_some_and(|x| x.old.as_ref() == Some(&e.name)) {
                return self.edit_name(ui, d, b, e, Rect::from_min_max(pos2(start - 4.0, r.top() + 1.0), pos2(stop, r.bottom() - 1.0)));
            }
            let label = if e.link { format!("{name} ↗") } else { name.to_string() };
            let g = named(ui, p, &label, e.name.strip_suffix(name).unwrap_or_default().trim_end_matches('/'), l.words, dim, stop - start);
            let grip = r.with_max_x(start + g.size().x + 4.0);
            let resp = if g.elided { resp.on_hover_text(&e.name) } else { resp };
            ui.painter().galley(pos2(start, r.center().y - g.size().y * 0.5), g, dim);
            (resp, grip)
        };
        if self.batch.is_some() {
            return;
        }
        if d.moving.is_some() {
            if resp.clicked() && !off {
                self.go(full);
            }
            return;
        }
        if e.dir {
            d.spots.push(Perch { on: self.on, rect: r.intersect(l.clip), path: full.clone() });
        }
        let m = ui.input(|i| i.modifiers);
        let from = l.origin.filter(|o| l.body.contains(*o));
        let boxed = |at: Option<Pos2>| !l.tiles && at.is_some_and(|o| o.x < r.left() + 22.0);
        // Al rilascio l'origine della pressione non c'è già più: per i clic vale dov'è il puntatore.
        let ticked = boxed(resp.interact_pointer_pos());
        let in_box = boxed(from);
        if resp.drag_started_by(egui::PointerButton::Primary) && l.loose {
            // Dal nome, o da ciò che è già scelto, si porta via; dal resto della riga si sceglie.
            if !in_box && (on || from.is_some_and(|o| grip.contains(o))) {
                if !on {
                    self.select(&e.name, list, shown, Modifiers::NONE);
                }
                d.out.push(Ask::Drag(self.on, self.chosen()));
            } else {
                self.start_band(ui, l.body, l.origin);
                if in_box && let Some(b) = &mut self.band {
                    b.base.clone_from(&self.pick);
                }
            }
        } else if resp.double_clicked() && !ticked {
            if m.command || m.ctrl {
                if e.dir {
                    d.steps.push(Step::Tab(self.on, full.clone()));
                }
            } else {
                self.open(d, host, e);
            }
        } else if resp.middle_clicked() && e.dir {
            d.steps.push(Step::Tab(self.on, full.clone()));
        } else if resp.clicked() {
            // Il rilascio sulla riga toglie il focus allo sfondo: si ridà alla lista,
            // così le scorciatoie usano lo stesso pannello del trascinamento.
            ui.memory_mut(|m| m.request_focus(list_id(self.id)));
            self.select(&e.name, list, shown, if ticked { Modifiers::CTRL } else { m });
        } else if resp.secondary_clicked() && !on {
            self.select(&e.name, list, shown, Modifiers::NONE);
        }
        duck::context(&resp, |ui| self.entry_menu(ui, d, b, host, list, shown, e, &full));
    }

    /// Un nome nella vista a icone: la figura, sotto il nome su una riga e il peso. Ogni cosa sta sempre alla
    /// stessa altezza; il nome intero e la data si leggono fermandosi sopra.
    /// Torna da dove lo si può prendere, o niente se lo si sta rinominando.
    #[allow(clippy::too_many_arguments)]
    fn tile(&mut self, ui: &mut Ui, p: &Palette, d: &mut Desk, b: &Browser, e: &Entry, r: Rect, resp: egui::Response, l: &Look, dim: egui::Color32, off: bool, batch: Option<usize>) -> Option<(egui::Response, Rect)> {
        let k = if off { 0.0 } else { duck::hover(ui, &resp) };
        let c = pos2(r.center().x, r.top() + 27.0);
        figure(ui, e, c, 42.0 + 2.0 * k, off || leaf(&e.name).starts_with('.'));
        let top = r.top() + 53.0;
        if self.edit.as_ref().is_some_and(|x| x.old.as_ref() == Some(&e.name)) {
            self.edit_name(ui, d, b, e, Rect::from_min_size(pos2(r.left() + 3.0, top - 3.0), vec2(r.width() - 6.0, 22.0)));
            return None;
        }
        let on = self.pick.contains(&e.name);
        let new = batch.and_then(|n| self.batch.as_ref()?.new.get(n));
        let name = leaf(&e.name);
        let label = new.map_or_else(|| if e.link { format!("{name} ↗") } else { name.to_string() }, |n| n.0.clone());
        let bright = p.label;
        let tone = match new {
            Some((_, true)) => p.red,
            _ if on => bright,
            Some((n, _)) if *n != e.name => p.accent_text,
            _ => dim,
        };
        let mut job = lit(p, &label, "", if on { &[] } else { l.words }, tone);
        for s in &mut job.sections {
            s.format.font_id.size = duck::NOTE;
        }
        job.wrap = egui::text::TextWrapping::truncate_at_width(r.width() - 6.0);
        let g = ui.painter().layout_job(job);
        let half = (g.size().x / 2.0).max(21.0) + 3.0;
        ui.painter().galley(pos2(c.x - g.size().x / 2.0, top), g, tone);
        let weight = if e.dir {
            self.heavy.get_mut(&e.name).map_or_else(
                || "--".into(),
                |w| {
                    w.read();
                    w.say()
                },
            )
        } else {
            files::size(e.size)
        };
        let soft = if on { p.label_2 } else { p.label_3 };
        let g = measure(ui, &weight, soft, r.width() - 6.0);
        ui.painter().galley(pos2(c.x - g.size().x / 2.0, top + 16.0), g, soft);
        let grip = Rect::from_min_max(pos2(c.x - half, r.top()), pos2(c.x + half, r.bottom()));
        let when = e.mtime.map(|t| format!("\n{}", clock::ago(t.into(), l.now))).unwrap_or_default();
        Some((resp.on_hover_text(format!("{}{when}", e.name)), grip))
    }

    #[allow(clippy::too_many_arguments)]
    fn entry_menu(&mut self, ui: &mut Ui, d: &mut Desk, b: &Browser, host: &Host, list: &[Entry], shown: &[usize], e: &Entry, full: &str) {
        let all = self.chosen();
        let (copy, cut, paste) = (command("C"), command("X"), command("V"));
        let erase = if cfg!(target_os = "macos") { "⌘⌫" } else { tr("Canc") };
        let hit = duck::quick(ui, &[
            ('\u{f0190}', tr("Taglia"), &cut, true),
            ('\u{ebcc}', tr("Copia"), &copy, true),
            ('\u{eac0}', tr("Incolla"), &paste, true),
            ('\u{ec61}', tr("Rinomina"), "F2", true),
            ('\u{ea81}', tr("Elimina"), erase, true),
        ]);
        match hit {
            Some(n @ (0 | 1)) => d.out.push(Ask::Clip(self.on, all.clone(), n == 0)),
            Some(2) => d.out.push(Ask::Paste(self.on, if e.dir { full.into() } else { self.was.clone() })),
            Some(3) => self.rename(list, shown),
            Some(_) => self.remove(d, b, list, shown, false),
            None => {}
        }
        if (e.dir || host.here() || !(e.odd || crate::opened::program(&e.name))) && item(ui, '\u{eaf7}', tr("Apri"), tr("Invio")) {
            // Più file scelti si aprono tutti; una cartella è una sola.
            let many: Vec<&Entry> = list.iter().filter(|x| self.pick.contains(&x.name) && !x.dir).collect();
            if !e.dir && many.len() > 1 {
                many.into_iter().take(12).for_each(|x| self.open(d, host, x));
            } else {
                self.open(d, host, e);
            }
        }
        if e.dir {
            if item(ui, '\u{eb23}', tr("Apri in un'altra scheda"), "") {
                d.steps.push(Step::Tab(self.on, full.into()));
            }
        } else if item(ui, '\u{ea70}', tr("Guarda dentro"), tr("Spazio")) {
            self.look = true;
        }
        // Di un file, la cartella che lo contiene.
        let dir = if e.dir { full } else { parent(full) };
        if item(ui, '\u{eb56}', tr("Apri in un pannello accanto"), "") {
            d.steps.push(Step::Beside(self.on, dir.into()));
        }
        if item(ui, '\u{ea85}', tr("Apri qui una console"), "") {
            d.out.push(Ask::Console(self.on, dir.into()));
        }
        if !host.here() && item(ui, '\u{eac2}', tr("Scarica"), "") {
            d.out.push(Ask::Download(self.on, all.clone()));
        }
        ui.separator();
        if item(ui, '\u{f0191}', tr("Duplica"), "") {
            d.out.push(Ask::Twin(self.on, all.clone(), self.was.clone()));
        }
        if item(ui, '\u{eb15}', tr("Copia il percorso"), "") {
            self.copy_path(ui, d, &all);
        }
        if e.dir && item(ui, '\u{f05a1}', tr("Calcola il peso"), "") {
            for x in list.iter().filter(|x| x.dir && self.pick.contains(&x.name)) {
                self.heavy.insert(x.name.clone(), Weight { tree: Some(b.tree(join(&self.was, &x.name), true)), ..Default::default() });
            }
        }
        ui.separator();
        if item(ui, '\u{f01be}', tr("Sposta…"), "") {
            *d.moved = if let [one] = all.as_slice() { leaf(one).into() } else { tf!("{} elementi", all.len()) };
            *d.moving = Some((self.on, all));
            self.pick.clear();
        }
        if b.can_undo() && item(ui, '\u{eae2}', tr("Annulla l'ultimo spostamento"), &command("Z")) {
            b.undo();
        }
    }

    fn edit_name(&mut self, ui: &mut Ui, d: &mut Desk, b: &Browser, e: &Entry, r: Rect) {
        let Some(x) = &mut self.edit else { return };
        *d.keys = true;
        let q = ui.put(r, TextEdit::singleline(&mut x.text).id(Id::unique(("nome nuovo", self.id))).font(FontId::proportional(duck::NOTE)).frame(egui::Frame::NONE.fill(ui.visuals().text_edit_bg_color()).corner_radius(3).inner_margin(egui::Margin::symmetric(4, 0))).align(Align2::LEFT_CENTER));
        ui.painter().rect_stroke(r, 3, Stroke::new(1.0_f32, ui.visuals().selection.stroke.color), StrokeKind::Outside);
        if std::mem::take(&mut x.focus) {
            q.request_focus();
            // Si riscrive il nome, di rado l'estensione.
            let stem = if e.dir { None } else { x.text.rfind('.').filter(|n| *n > 0) };
            let end = stem.map_or(x.text.chars().count(), |n| x.text[..n].chars().count());
            let mut s = egui::text_edit::TextEditState::load(ui.ctx(), q.id).unwrap_or_default();
            s.cursor.set_char_range(Some(egui::text::CCursorRange::two(egui::text::CCursor::new(0), egui::text::CCursor::new(end))));
            s.store(ui.ctx(), q.id);
        } else if q.lost_focus() {
            let name = x.text.trim().to_string();
            if !ui.input(|i| i.key_pressed(Key::Escape)) && good_name(&name) && name != leaf(&e.name) {
                let old = join(&self.was, &e.name);
                let new = join(parent(&old), &name);
                let rel = new[self.was.trim_end_matches('/').len()..].trim_start_matches('/').to_string();
                (self.pick, self.cursor, self.reveal) = (BTreeSet::from([rel.clone()]), Some(rel), true);
                b.rename(vec![(old, new)]);
            }
            self.edit = None;
            ui.memory_mut(|m| m.request_focus(list_id(self.id)));
        }
    }

    // ---- in fondo ----

    fn foot_height(&self, ui: &Ui, d: &Desk, area: Rect) -> f32 {
        let go = ui.ctx().animate_bool_with_time_and_easing(Id::unique(("sposta", self.id)), d.moving.is_some(), 0.2, motion::out);
        let more = ui.ctx().animate_bool_with_time_and_easing(Id::unique(("rinomina insieme", self.id)), self.batch.is_some(), 0.2, motion::out);
        FOOT + self.sorry(ui) + 50.0 * go + if area.width() < 460.0 { 112.0 } else { 40.0 } * more
    }

    #[allow(clippy::too_many_arguments)]
    fn foot(&mut self, ui: &mut Ui, p: &Palette, d: &mut Desk, b: &Browser, list: &[Entry], shown: &[usize], mut r: Rect) {
        let high = self.sorry(ui);
        if high > 0.0 {
            let (up, down) = r.split_top_bottom_at_y(r.top() + high);
            self.regret(ui, p, b, up);
            r = down;
        }
        if self.batch.is_some() {
            return self.batch_bar(ui, d, p, b, r.shrink2(vec2(EDGE - 6.0, 0.0)));
        }
        if d.moving.is_some() || r.height() > FOOT + 0.5 {
            return self.put_bar(ui, p, d, b, r.shrink2(vec2(EDGE - 6.0, 0.0)));
        }
        let r = r.shrink2(vec2(EDGE, 8.0));
        let mut ui = ui.new_child(UiBuilder::new().id_salt("fondo").max_rect(r).layout(egui::Layout::left_to_right(egui::Align::Center)));
        let ui = &mut ui;
        ui.spacing_mut().item_spacing.x = 4.0;
        // A destra, quanti sono; con qualcosa di scelto, quanti e quanto pesano.
        let (dirs, plain) = shown.iter().fold((0, 0), |n, i| if list[*i].dir { (n.0 + 1, n.1) } else { (n.0, n.1 + 1) });
        let cut = self.tree.as_ref().is_some_and(|t| t.0.cut.load(std::sync::atomic::Ordering::Relaxed));
        let (say, tone) = if self.pick.is_empty() {
            (format!("\u{f07b} {dirs}  \u{f15b} {plain}{}", if cut { "+" } else { "" }), p.label_3)
        } else {
            let sum: u64 = list.iter().filter(|e| !e.dir && self.pick.contains(&e.name)).map(|e| e.size).sum();
            let n = if self.pick.len() == 1 { tr("1 scelto").to_string() } else { tf!("{} scelti", self.pick.len()) };
            (if sum > 0 { format!("{n} · {}", files::size(sum)) } else { n }, p.accent_text)
        };
        let g = ui.painter().layout_no_wrap(say, FontId::proportional(duck::NOTE), tone);
        let room = (r.width() - g.size().x - 14.0).clamp(70.0, 280.0);
        ui.painter().galley(pos2(r.right() - 2.0 - g.size().x, r.center().y - g.size().y * 0.5), g, tone);

        let id = Id::unique(("filtro dei file", self.id));
        let whole = Rect::from_min_size(r.min, vec2(room, r.height()));
        let busy = ui.memory(|m| m.has_focus(id));
        ui.painter().rect(whole, duck::FIELD, p.bg_field, Stroke::new(1.0_f32, if busy { p.accent } else { p.border }), StrokeKind::Inside);
        let (g, _) = ui.allocate_exact_size(vec2(24.0, 22.0), Sense::hover());
        ui.painter().text(g.center(), Align2::CENTER_CENTER, '\u{f0b0}', FontId::proportional(10.0), if self.filter.is_empty() { p.label_3 } else { p.accent });
        let q = ui.add_sized([room - 62.0, 22.0], TextEdit::singleline(&mut self.filter).id(id).hint_text(tr("Filtra…")).font(FontId::proportional(duck::NOTE)).frame(egui::Frame::NONE).align(Align2::LEFT_CENTER));
        if q.has_focus() {
            *d.keys = true;
        }
        let (enter, esc, down) = ui.input(|i| (i.key_pressed(Key::Enter), i.key_pressed(Key::Escape), i.key_pressed(Key::ArrowDown)));
        if (q.lost_focus() && (enter || esc)) || (q.has_focus() && down) {
            if esc {
                self.filter.clear();
                self.tree = None;
            } else if let Some(i) = shown.first() {
                // Il primo trovato: Invio di nuovo e si apre.
                let name = list[*i].name.clone();
                self.select(&name, list, shown, Modifiers::NONE);
                self.reveal = true;
            }
            ui.memory_mut(|m| m.request_focus(list_id(self.id)));
        }
        let deep = self.tree.is_some();
        let t = sign(ui, p, '\u{f0e8}', tr("Cerca anche nelle sottocartelle"));
        if deep {
            ui.painter().text(t.rect.center(), Align2::CENTER_CENTER, '\u{f0e8}', FontId::proportional(12.0), p.accent);
        }
        if t.clicked() {
            self.tree = if deep { None } else { Some((b.tree(self.was.clone(), *d.hidden), *d.hidden)) };
            self.pick.clear();
            ui.memory_mut(|m| m.request_focus(id));
        }
    }

    /// Quanto è alta la striscia di ciò che si è appena eliminato.
    fn sorry(&self, ui: &Ui) -> f32 {
        let on = self.b.as_ref().is_some_and(|b| b.going().is_some());
        (34.0 * ui.ctx().animate_bool_with_time_and_easing(Id::unique(("eliminati", self.id)), on, 0.18, motion::out)).round()
    }

    /// Cosa si è eliminato, e il modo di riaverlo finché si è in tempo.
    fn regret(&mut self, ui: &mut Ui, p: &Palette, b: &Browser, r: Rect) {
        let Some((n, left)) = b.going() else { return };
        ui.ctx().request_repaint_after(Duration::from_millis(33));
        let clip = ui.painter().with_clip_rect(r.intersect(ui.clip_rect()));
        clip.hline(r.x_range(), r.top(), Stroke::new(1.0_f32, p.separator));
        clip.hline(r.left()..=r.left() + r.width() * left, r.top() + 1.0, Stroke::new(2.0_f32, p.accent));
        let full = Rect::from_min_size(r.min, vec2(r.width(), 34.0));
        clip.text(full.left_center() + vec2(17.0, 1.0), Align2::CENTER_CENTER, '\u{f1f8}', FontId::proportional(11.5), p.label_2);
        let g = duck::line(ui, &if n == 1 { tr("1 eliminato").to_string() } else { tf!("{} eliminati", n) }, duck::NOTE, p.label, (r.width() - 120.0).max(40.0));
        clip.galley(pos2(full.left() + 31.0, full.center().y + 1.0 - g.size().y * 0.5), g, p.label);
        let mut ui = ui.new_child(UiBuilder::new().id_salt("ripensarci").max_rect(full.shrink2(vec2(8.0, 4.0))).layout(egui::Layout::right_to_left(egui::Align::Center)));
        ui.set_clip_rect(r.intersect(ui.clip_rect()));
        if duck::soft(&mut ui, tr("Rimetti")).clicked() {
            b.restore();
            ui.memory_mut(|m| m.request_focus(list_id(self.id)));
        }
    }

    /// Spostando: si gira fra le cartelle, anche di un'altra macchina, e qui si conclude.
    fn put_bar(&mut self, ui: &mut Ui, p: &Palette, d: &mut Desk, b: &Browser, r: Rect) {
        let go = ((r.height() - FOOT) / 50.0).clamp(0.0, 1.0);
        ui.painter().rect_filled(r, 0, p.accent.gamma_multiply(0.14 * go));
        ui.painter().hline(r.x_range(), r.top(), Stroke::new(1.0_f32, p.accent.gamma_multiply(go)));
        let mut ui = ui.new_child(UiBuilder::new().id_salt("barra dello spostamento").max_rect(r.shrink2(vec2(9.0, 8.0))));
        ui.set_clip_rect(r.intersect(ui.clip_rect()));
        ui.set_opacity(go);
        ui.add(egui::Label::new(egui::RichText::new(tf!("Sposta «{}»: apri la cartella giusta", d.moved)).size(duck::NOTE)).truncate());
        ui.add_space(4.0);
        // Dov'è già, o dentro sé stessa, non si va.
        let path = &self.was;
        let ready = !b.shelf(|s| s.busy) && path.starts_with('/') && d.moving.as_ref().is_some_and(|(on, m)| *on != self.on || m.iter().all(|x| parent(x) != path && x != path && !path.starts_with(&format!("{x}/"))));
        ui.horizontal(|ui| {
            if ui.add_enabled_ui(ready, |ui| duck::primary(ui, p, tr("Sposta qui"))).inner.clicked()
                && let Some((from, paths)) = d.moving.take()
            {
                self.pick = paths.iter().map(|x| leaf(x).to_string()).collect();
                d.out.push(Ask::Put { from, paths, on: self.on, dir: self.was.clone() });
            }
            if duck::soft(ui, tr("Annulla")).clicked() {
                *d.moving = None;
            }
        });
    }

    fn batch_bar(&mut self, ui: &mut Ui, d: &mut Desk, p: &Palette, b: &Browser, r: Rect) {
        let Some(x) = &mut self.batch else { return };
        *d.keys = true;
        let mut ui = ui.new_child(UiBuilder::new().id_salt("rinomina insieme").max_rect(r.shrink2(vec2(8.0, 6.0))));
        ui.set_clip_rect(r.intersect(ui.clip_rect()));
        let ui = &mut ui;
        ui.spacing_mut().item_spacing = vec2(6.0, 6.0);
        let narrow = r.width() < 460.0;
        let all = ui.available_width();
        let mut done = None;
        let field = |ui: &mut Ui, s: &mut String, hint: &str, w: f32| ui.add_sized([w, 24.0], TextEdit::singleline(s).hint_text(hint).font(FontId::proportional(duck::NOTE)).margin(egui::Margin::symmetric(6, 0)).align(Align2::LEFT_CENTER));
        ui.horizontal(|ui| {
            let q = field(ui, &mut x.text, tr("Nome nuovo"), if narrow { all } else { all * 0.45 });
            if std::mem::take(&mut x.focus) {
                q.request_focus();
            }
            if q.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter)) {
                done = Some(true);
            }
            if !narrow {
                chips(ui, &mut x.text, q.id);
            }
        });
        if narrow {
            ui.horizontal(|ui| chips(ui, &mut x.text, Id::NULL));
        }
        let pairs = renames(x, &self.was);
        let n = pairs.as_ref().map_or(0, Vec::len);
        let mut end = |ui: &mut Ui| {
            if ui.add_enabled_ui(n > 0, |ui| duck::small_primary(ui, p, &tf!("Rinomina {}", n))).inner.clicked() {
                done = Some(true);
            }
            if duck::small(ui, tr("Annulla")).clicked() {
                done = Some(false);
            }
        };
        ui.horizontal(|ui| {
            let w = if narrow { (all - 6.0) * 0.5 } else { all * 0.225 - 3.0 };
            field(ui, &mut x.find, tr("Togli o cambia…"), w);
            field(ui, &mut x.with, tr("…con"), w);
            if !narrow {
                end(ui);
            }
        });
        if narrow {
            ui.horizontal(|ui| end(ui));
        }
        if ui.input(|i| i.key_pressed(Key::Escape)) {
            done = Some(false);
        }
        match (done, pairs) {
            (Some(true), Some(pairs)) => {
                self.pick = x.new.iter().map(|n| n.0.clone()).collect();
                b.rename(pairs);
            }
            (Some(false), _) => {}
            _ => return,
        }
        self.batch = None;
        ui.memory_mut(|m| m.request_focus(list_id(self.id)));
    }

    // ---- guardare dentro ----

    fn inside(&mut self, ui: &mut Ui, p: &Palette, b: &Browser, list: &[Entry], r: Rect) {
        let inner = r.shrink2(vec2(12.0, 9.0));
        if inner.width() < 40.0 || inner.height() < 40.0 {
            return;
        }
        let mut ui = ui.new_child(UiBuilder::new().id_salt("guarda dentro").max_rect(inner));
        ui.set_clip_rect(r.intersect(ui.clip_rect()));
        let ui = &mut ui;
        let Some(e) = self.cursor.as_ref().and_then(|c| list.iter().find(|e| e.name == *c)) else {
            ui.painter().text(r.center(), Align2::CENTER_CENTER, tr("Scegli un file per vederlo qui"), FontId::proportional(duck::NOTE), p.label_3);
            return;
        };
        let g = duck::line(ui, leaf(&e.name), duck::NOTE, p.label, inner.width() - 24.0);
        let (h, _) = ui.allocate_exact_size(vec2(inner.width(), 20.0), Sense::hover());
        ui.painter().galley(pos2(h.left(), h.center().y - g.size().y * 0.5), g, p.label);
        let c = Rect::from_center_size(h.right_center() - vec2(9.0, 0.0), vec2(20.0, 20.0));
        let q = ui.interact(c, Id::unique(("chiudi l'occhiata", self.id)), Sense::click());
        super::panes::cross(ui, c.center(), 3.0, if q.hovered() { p.red } else { p.label_3 });
        if q.on_hover_text(tr("Chiudi")).clicked() {
            self.look = false;
        }
        // Chi è, in poche parole.
        let mut about = vec![];
        if !e.dir {
            about.push(files::size(e.size));
        }
        about.extend(e.mtime.map(|t| clock::ago(t.into(), clock::now())));
        about.extend(e.mode.map(rights));

        let path = join(&self.was, &e.name);
        let key = format!("{path}\0{:?}\0{}", e.mtime, e.size);
        if self.since.as_ref().is_none_or(|s| s.0 != key) {
            self.since = Some((key.clone(), Instant::now()));
        }
        const CALM: Duration = Duration::from_millis(120);
        let calm = self.since.as_ref().map_or(CALM, |s| s.1.elapsed());
        if self.glance.as_ref().is_none_or(|g| g.path != key) {
            if calm < CALM {
                ui.ctx().request_repaint_after(CALM - calm);
            } else {
                self.glance = Some(Glance { path: key, slot: peek::ask(b, path, e), image: None });
            }
        }
        let foot = 18.0;
        let room = Rect::from_min_max(ui.cursor().min, pos2(inner.right(), inner.bottom() - foot));
        if let Some(g) = &mut self.glance {
            let slot = lock(&g.slot);
            match &*slot {
                None => {}
                Some(Peek::Nothing(why)) => {
                    let g = ui.painter().layout(why.clone(), FontId::proportional(duck::NOTE), p.label_3, room.width());
                    ui.painter().galley(room.center() - g.size() * 0.5, g, p.label_3);
                }
                Some(Peek::Image(i, real)) => {
                    let t = g.image.get_or_insert_with(|| ui.ctx().load_texture("occhiata", i.clone(), egui::TextureOptions::LINEAR));
                    let size = t.resolution_vec2();
                    // Un'immagine piccola resta com'è.
                    let k = (room.width() / size.x).min(room.height() / size.y).min(1.0);
                    let at = Rect::from_center_size(room.center(), size * k);
                    ui.painter().image(t.id(), at, Rect::from_min_max(Pos2::ZERO, pos2(1.0, 1.0)), egui::Color32::WHITE);
                    about.push(format!("{}×{}", real[0], real[1]));
                }
                Some(Peek::Folder(l)) => {
                    let mut ui = ui.new_child(UiBuilder::new().max_rect(room));
                    let shown = arrange(l, "", By::Name, false, false);
                    if shown.is_empty() {
                        ui.painter().text(room.center(), Align2::CENTER_CENTER, tr("Cartella vuota"), FontId::proportional(duck::NOTE), p.label_3);
                    }
                    ScrollArea::vertical().id_salt("dentro la cartella").auto_shrink(false).show_rows(&mut ui, 20.0, shown.len(), |ui, range| {
                        for i in &shown[range] {
                            let (r, _) = ui.allocate_exact_size(vec2(ui.available_width() - 8.0, 20.0), Sense::hover());
                            figure(ui, &l[*i], r.left_center() + vec2(8.0, 0.0), 16.0, false);
                            let g = duck::line(ui, &l[*i].name, duck::NOTE, p.label_2, r.width() - 22.0);
                            ui.painter().galley(pos2(r.left() + 20.0, r.center().y - g.size().y * 0.5), g, p.label_2);
                        }
                    });
                    about.push(tf!("{} elementi", l.len()));
                }
                Some(Peek::Text(t)) => {
                    let mut ui = ui.new_child(UiBuilder::new().max_rect(room));
                    let lines: Vec<&str> = t.lines().collect();
                    let kind = peek::kind(&e.name);
                    let wide = lines.len().to_string().len();
                    ui.spacing_mut().item_spacing.y = 0.0;
                    ScrollArea::both().id_salt("dentro il file").auto_shrink(false).show_rows(&mut ui, 16.0, lines.len(), |ui, range| {
                        for n in range {
                            let mut job = peek::line(lines[n], kind, p, duck::NOTE);
                            let num = format!("{:>wide$}  ", n + 1);
                            let f = egui::text::TextFormat { font_id: FontId::monospace(duck::NOTE), color: p.label_3.gamma_multiply(0.7), ..Default::default() };
                            let mut all = egui::text::LayoutJob::default();
                            all.append(&num, 0.0, f);
                            for s in std::mem::take(&mut job.sections) {
                                all.append(&job.text[s.byte_range.start.0..s.byte_range.end.0], 0.0, s.format);
                            }
                            let g = ui.painter().layout_job(all);
                            let (r, _) = ui.allocate_exact_size(vec2(g.size().x.max(ui.available_width()), 16.0), Sense::hover());
                            ui.painter().galley(r.min, g, p.label);
                        }
                    });
                }
            }
        }
        let g = duck::line(ui, &about.join(" · "), duck::NOTE, p.label_3, inner.width());
        ui.painter().galley(pos2(inner.left(), inner.bottom() - g.size().y), g, p.label_3);
    }
}

/// Ciò che serve a una riga, uguale per tutte.
struct Look<'a> {
    /// Dove finiscono nome, permessi, data e peso.
    cols: (f32, f32, f32, f32),
    clip: Rect,
    now: i64,
    words: &'a [String],
    /// C'è già qualcosa di scelto: le caselle si vedono tutte.
    some: bool,
    origin: Option<Pos2>,
    loose: bool,
    body: Rect,
    /// Una casella con l'icona grande, invece di una riga.
    tiles: bool,
}

/// I nomi toccati dal riquadro fra due punti, misurati dalla cima dell'elenco. In una riga conta solo l'altezza.
fn touched(lay: Lay, n: usize, a: Pos2, z: Pos2) -> impl Iterator<Item = usize> {
    let mut r = Rect::from_two_pos(a, z);
    if lay.cols == 1 && lay.size.y == ROW {
        (r.min.x, r.max.x) = (0.0, 1.0);
    }
    let first = (r.top().max(0.0) / lay.size.y) as usize * lay.cols;
    let last = if r.bottom() < 0.0 { 0 } else { ((r.bottom() / lay.size.y) as usize + 1) * lay.cols };
    (first..last.min(n)).filter(move |i| {
        let q = lay.at(*i);
        q.left() <= r.right() && r.left() < q.right() && q.top() <= r.bottom() && r.top() < q.bottom()
    })
}

/// Il tasto che cambia vista: quattro caselle che diventano tre righe, e viceversa.
fn view_button(ui: &mut Ui, p: &Palette, tiles: bool) -> egui::Response {
    let name = if tiles { tr("Vedi come elenco") } else { tr("Vedi con icone grandi") };
    let (r, resp) = ui.allocate_exact_size(Vec2::splat(KEY), Sense::click());
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, name));
    let hot = tool_ground(ui, p, r, &resp);
    // Mostra la vista in cui si passa.
    let k = ui.ctx().animate_bool_with_time_and_easing(resp.id.with("vista"), !tiles, 0.22, motion::out);
    let c = p.label_2.lerp_to_gamma(p.accent, hot);
    for (x, y) in [(-1.0_f32, -1.0_f32), (1.0, -1.0), (-1.0, 1.0), (1.0, 1.0)] {
        // Da casella a mezza riga: si appiattisce e si allunga verso il centro.
        let size = vec2(5.0 + 1.6 * (1.0 - k), 5.0 * k + 1.6 * (1.0 - k));
        ui.painter().rect_filled(Rect::from_center_size(r.center() + vec2(x * 3.25, y * (3.25 + 1.0 * (1.0 - k))), size), 1, c);
    }
    if k < 1.0 {
        ui.painter().rect_filled(Rect::from_center_size(r.center(), vec2(13.0, 1.6)), 1, c.gamma_multiply(1.0 - k));
    }
    resp.on_hover_cursor(CursorIcon::PointingHand).on_hover_text(name)
}

/// La figura di un file o di una cartella, larga `size`; ciò che è nascosto o fuori gioco sbiadisce.
fn figure(ui: &Ui, e: &Entry, c: Pos2, size: f32, dim: bool) {
    let tint = if dim { egui::Color32::WHITE.gamma_multiply(0.45) } else { egui::Color32::WHITE };
    pics::sheet(ui, kind(e), Rect::from_center_size(c, Vec2::splat(size)), tint);
}

/// Selezione neutra con bordo nel colore principale.
fn picked(p: &Palette) -> egui::Color32 {
    p.chosen
}

/// Un riquadro come quelli delle impostazioni.
fn sheet_card(ui: &Ui, p: &Palette, r: Rect) {
    ui.painter().rect(r, duck::CARD, p.bg_field_alt.gamma_multiply(duck::cover()), Stroke::new(1.0_f32, p.separator), StrokeKind::Inside);
}

/// Il fondo di un tasto della barra. Torna quanto è sotto il mouse.
fn tool_ground(ui: &Ui, p: &Palette, r: Rect, resp: &egui::Response) -> f32 {
    let k = duck::hover(ui, resp);
    ui.painter().rect(r, duck::FIELD, p.bg_field_alt.lerp_to_gamma(p.over, k), Stroke::new(1.0_f32, p.border.lerp_to_gamma(p.accent, k)), StrokeKind::Inside);
    k
}

/// Un tasto di sola icona; `on` se ciò che dice vale già.
fn tool(ui: &mut Ui, p: &Palette, glyph: char, name: &str, on: bool) -> egui::Response {
    let enabled = ui.is_enabled();
    let (r, resp) = ui.allocate_exact_size(Vec2::splat(KEY), Sense::click());
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, enabled, name));
    let k = tool_ground(ui, p, r, &resp);
    ui.painter().text(r.center(), Align2::CENTER_CENTER, glyph, FontId::proportional(12.0), if on { p.accent } else { p.label_2.lerp_to_gamma(p.accent, k) });
    resp.on_hover_cursor(CursorIcon::PointingHand).on_hover_text(name)
}

fn loose_box(d: &Desk, batch: bool) -> bool {
    d.moving.is_none() && !batch
}

/// I pezzi da mettere nel nome nuovo.
fn chips(ui: &mut Ui, text: &mut String, field: Id) {
    for k in [tr("nome"), tr("numero"), tr("data")] {
        if duck::small(ui, k).clicked() {
            text.push_str(&format!("{{{k}}}"));
            if field != Id::NULL {
                ui.memory_mut(|m| m.request_focus(field));
            }
        }
    }
}

/// Che figura ha, da com'è chiamato.
fn kind(e: &Entry) -> Sheet {
    if e.dir {
        return Sheet::Folder;
    }
    let ext = e.name.rsplit('.').next().filter(|x| x.len() < e.name.len()).unwrap_or_default().to_lowercase();
    match ext.as_str() {
        _ if peek::is_image(&e.name) => Sheet::Image,
        "svg" | "ico" | "heic" | "avif" | "tif" | "tiff" | "psd" => Sheet::Image,
        "zip" | "gz" | "tgz" | "xz" | "bz2" | "7z" | "rar" | "tar" | "zst" | "deb" | "rpm" | "jar" => Sheet::Archive,
        "conf" | "cfg" | "cnf" | "ini" | "toml" | "yml" | "yaml" | "json" | "xml" | "env" | "service" | "plist" | "reg" | "lock" => Sheet::Conf,
        "html" | "css" | "js" | "ts" | "tsx" | "jsx" | "rs" | "py" | "c" | "h" | "cpp" | "hpp" | "cs" | "go" | "java" | "kt" | "swift" | "rb" | "php" | "sql" | "vue" | "lua" => Sheet::Code,
        "sh" | "bash" | "zsh" | "fish" | "ps1" | "bat" | "cmd" => Sheet::Script,
        "exe" | "msi" | "app" | "apk" | "ipa" | "appimage" | "dll" | "so" | "dylib" => Sheet::App,
        "iso" | "img" | "dmg" | "vhd" | "vhdx" | "vmdk" | "qcow2" => Sheet::Disc,
        "txt" | "md" | "log" | "rtf" => Sheet::Text,
        "doc" | "docx" | "odt" => Sheet::Doc,
        "xls" | "xlsx" | "ods" | "csv" | "tsv" => Sheet::Table,
        "ppt" | "pptx" | "odp" => Sheet::Slides,
        "pdf" => Sheet::Pdf,
        "mp3" | "wav" | "flac" | "ogg" | "m4a" | "aac" => Sheet::Audio,
        "mp4" | "mkv" | "avi" | "mov" | "webm" => Sheet::Video,
        _ => Sheet::Plain,
    }
}

/// Il nome con ciò che si è cercato in evidenza; di un trovato più sotto, anche dove sta.
fn named(ui: &Ui, p: &Palette, name: &str, under: &str, words: &[String], c: egui::Color32, room: f32) -> Arc<egui::Galley> {
    if words.is_empty() && under.is_empty() {
        return duck::line(ui, name, duck::NOTE, c, room);
    }
    let mut job = lit(p, name, under, words, c);
    job.wrap = egui::text::TextWrapping::truncate_at_width(room.max(0.0));
    ui.painter().layout_job(job)
}

fn lit(p: &Palette, name: &str, under: &str, words: &[String], c: egui::Color32) -> egui::text::LayoutJob {
    let f = |size: f32, color| egui::text::TextFormat { font_id: FontId::proportional(size), color, ..Default::default() };
    let mut job = egui::text::LayoutJob::default();
    let mut put = |text: &str, size: f32, c: egui::Color32| {
        let mut lit = vec![false; text.len()];
        let low = text.to_lowercase();
        // Dove le minuscole hanno un'altra lunghezza le posizioni non tornano: niente evidenza.
        if low.len() == text.len() {
            for w in words {
                for (i, _) in low.match_indices(w.as_str()) {
                    lit[i..i + w.len()].fill(true);
                }
            }
        }
        for ch in text.char_indices() {
            job.append(&text[ch.0..ch.0 + ch.1.len_utf8()], 0.0, f(size, if lit[ch.0] { p.accent_text } else { c }));
        }
    };
    put(name, duck::NOTE, c);
    if !under.is_empty() {
        put(&format!("  › {under}"), duck::NOTE, p.label_3);
    }
    job
}

#[cfg(test)]
mod tests {
    use super::*;

    fn entry(name: &str, dir: bool, size: u64, mtime: u32) -> Entry {
        Entry { name: name.into(), dir, link: false, size, odd: false, mode: None, mtime: Some(mtime) }
    }

    #[test]
    fn the_order_a_person_would_use() {
        let l = [entry("foto10", false, 5, 1), entry("foto2", false, 9, 3), entry("Zeta", true, 0, 2), entry(".git", true, 0, 2), entry("a/foto7", false, 1, 9)];
        let names = |v: Vec<usize>| v.into_iter().map(|i| l[i].name.as_str()).collect::<Vec<_>>();
        assert_eq!(names(arrange(&l, "", By::Name, false, false)), ["Zeta", "foto2", "a/foto7", "foto10"]);
        assert_eq!(names(arrange(&l, "", By::When, true, false)), ["Zeta", "a/foto7", "foto2", "foto10"]);
        assert_eq!(names(arrange(&l, "FOTO 1", By::Size, false, true)), ["foto10"]);
        assert_eq!(arrange(&l, "", By::Name, true, true).len(), 5);
        assert_eq!(natural("a01", "a1"), std::cmp::Ordering::Equal);
    }

    #[test]
    fn names_side_by_side() {
        let lay = Lay::of(4.0 * TILE.x + 12.0, true);
        assert_eq!((lay.cols, lay.lines(9)), (4, 3));
        assert_eq!(Lay::of(60.0, true).cols, 1);
        let q = |x: f32, y: f32| pos2(lay.size.x * x, lay.size.y * y);
        let hit = |a, z| touched(lay, 9, a, z).collect::<Vec<_>>();
        // Il riquadro prende solo le colonne che tocca, in qualsiasi verso lo si tiri.
        assert_eq!(hit(q(1.2, 0.5), q(2.5, 1.5)), [1, 2, 5, 6]);
        assert_eq!(hit(q(2.5, 1.5), q(1.2, 0.5)), [1, 2, 5, 6]);
        assert_eq!(hit(q(0.5, 2.5), q(3.5, 9.0)), [8]);
        assert!(hit(q(0.5, -2.0), q(3.5, -1.0)).is_empty());
        // Nell'elenco conta solo l'altezza.
        let rows = Lay::of(420.0, false);
        assert_eq!(touched(rows, 9, pos2(900.0, ROW * 1.5), pos2(950.0, ROW * 3.5)).collect::<Vec<_>>(), [1, 2, 3]);
    }

    #[test]
    fn many_names_written_once() {
        let mut b = Batch { names: vec![("IMG_1.JPG".into(), Some(0)), ("IMG_2.JPG".into(), Some(0))], text: "{nome}".into(), find: "IMG_".into(), with: "rack-".into(), focus: false, new: vec![], made: String::new() };
        assert_eq!((renamed(&b, 0), renamed(&b, 1)), ("rack-1.JPG".into(), "rack-2.JPG".into()));
        b.text = "foto {numero}".into();
        assert_eq!(renames(&mut b, "/x").unwrap()[1], ("/x/IMG_2.JPG".to_string(), "/x/foto 02.JPG".to_string()));
        // Tutti con lo stesso nome, o con una barra dentro, non si può.
        b.text = "foto".into();
        assert!(renames(&mut b, "/x").is_none());
        b.text = "a/{numero}".into();
        assert!(renames(&mut b, "/x").is_none());
    }

    #[test]
    fn a_path_in_pieces() {
        let c = |p: &str| crumbs(p).into_iter().map(|x| x.1).collect::<Vec<_>>();
        assert_eq!(c("/etc/nginx"), ["/etc", "/etc/nginx"]);
        assert_eq!(c("/C:/Users"), ["/C:", "/C:/Users"]);
        assert_eq!(c("//nas/foto"), ["//nas", "//nas/foto"]);
        assert!(c("/").is_empty());
        assert_eq!(rights(0o100754), "rwxr-xr--");
    }
}
