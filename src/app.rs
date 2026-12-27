//! L'applicazione: barra dei menu, schede, finestra di connessione, dialoghi.

use crate::lang::tr;
use crate::tf;
use std::sync::mpsc;
use std::time::{Duration, Instant};

use eframe::egui::{
    self, Align, Button, CentralPanel, Context, Event, Frame, Id, Key, Layout, Margin, Modal, Modifiers, Panel, RichText, ScrollArea,
    Sense, TextEdit, ThemePreference, Ui, ViewportCommand, vec2,
};
use tokio::sync::oneshot;

use crate::duck::{self, Palette};
use crate::form::Form;
use crate::glyphs;
use crate::group::{self, Group, Member};
use crate::history::{self, History};
use crate::keys;
use crate::motion::Motion;
use crate::model::{Kind, Profile, Settings, ThemeChoice};
use crate::session::{Session, local};
use crate::sound::{self, Sound};
use crate::term::{Ask, Status};
use crate::update::{self, How, State, Updater};
use crate::vault::{self, Vault};
use crate::view::{self, Find, Out, View};
use crate::{schemes, store};
#[cfg(not(target_os = "android"))]
use crate::sshconfig;

pub enum Safe {
    None,
    Locked,
    /// Argon2id lavora mezzo secondo: sta su un altro thread e l'interfaccia non si ferma.
    Working(mpsc::Receiver<Result<Vault, vault::Error>>),
    Open(Box<Vault>),
}

mod frame;
mod panes;
mod settings;
use panes::{Drag, Thing, Win, Zones};

enum Page {
    Connect(Box<Form>),
    Term(Box<Term>),
    Group(Box<Group>),
}

struct Term {
    s: Session,
    v: View,
    ask: Option<(Ask, Vec<String>, bool)>,
    group: String,
    /// Scollegata di proposito: la scheda resta, pronta per essere ricollegata.
    parked: bool,
}

struct Tab {
    id: u64,
    page: Page,
}

/// Di chi è l'icona che si sta scegliendo.
enum Whose {
    Tab(u64),
    Group(String),
}

enum Dialog {
    /// Creazione della cassaforte; se c'è un profilo, lo salva appena è pronta.
    Create { a: String, b: String, then: Option<Profile>, focus: bool },
    ChangePassword { a: String, b: String, focus: bool },
    Paste { tab: u64, text: String },
    Delete(String),
    Broadcast { tab: u64, command: String, count: usize },
    Disconnect(String),
    Icon { of: Whose, filter: String, focus: bool },
    NewGroup { tab: u64, name: String, focus: bool },
    Info(String, String),
    Update { version: String, admin: bool },
}

pub struct App {
    set: Settings,
    safe: Safe,
    unlock: String,
    unlock_error: Option<String>,
    /// Le impostazioni stanno sopra alle schede, e non ne occupano una.
    preferring: bool,
    prefs: settings::Prefs,
    /// Le connessioni chiuse mentre il loro gruppo è aperto, per riprenderle.
    closed: Vec<Profile>,
    motion: Motion,
    pending_save: Option<Profile>,
    hist: History,
    /// Da quando la storia ha comandi non ancora scritti.
    unsaved: Option<Instant>,
    /// Preferenze cambiate e non ancora scritte.
    settle: bool,
    /// Ogni sessione, gruppo o modulo aperto, ovunque sia mostrato.
    tabs: Vec<Tab>,
    active: usize,
    /// Le schede in alto, nell'ordine in cui si vedono.
    wins: Vec<Win>,
    drag: Option<Drag>,
    zones: Zones,
    /// Le icone dei gruppi finché non c'è una cassaforte aperta.
    loose_icons: std::collections::BTreeMap<String, String>,
    /// La scheda su cui ci si è fermati trascinando, e da quando.
    dwell: Option<(u64, f64)>,
    next: u64,
    dialog: Option<Dialog>,
    /// La scheda appena aperta o scelta prende la tastiera.
    grab: bool,
    /// La papera sul tema chiaro e su quello scuro, del colore opposto allo sfondo: sta solo nelle impostazioni.
    logo: [egui::TextureHandle; 2],
    title: String,
    heard: Heard,
    pub(crate) updater: Updater,
    frame: frame::Win,
    /// Uscendo, riaprirsi con la versione nuova.
    restart: bool,
}

/// Ciò che c'era al fotogramma prima: dalle differenze nascono i suoni.
#[derive(Default)]
struct Heard {
    tabs: Vec<u64>,
    open: Vec<u64>,
    last: Option<Instant>,
}

/// Cosa chiede la finestra di connessione.
pub enum Want {
    Open(Profile),
    Save(Profile),
    SaveOpen(Profile),
    Delete(String),
    OpenGroup(String),
    /// Scegliere l'icona della connessione che si sta scrivendo.
    Icon,
    GroupIcon(String),
    Unlock,
    /// Presa dall'elenco per trascinarla altrove.
    Drag(String),
}

fn icon() -> egui::IconData {
    eframe::icon_data::from_png_bytes(include_bytes!("../assets/linux/256.png")).expect("icona valida")
}

pub fn options() -> eframe::NativeOptions {
    eframe::NativeOptions {
        viewport: frame::undecorated(
            egui::ViewportBuilder::default()
                .with_title("DuckTerm")
                // Va deciso alla creazione; finché non serve, `frame::glass` la dichiara piena.
                .with_transparent(cfg!(not(target_os = "android")))
                .with_app_id("duckterm")
                .with_icon(icon())
                .with_inner_size([980.0, 660.0])
                .with_min_inner_size([360.0, 320.0]),
        ),
        // Dimensioni, posizione e se era ingrandita: eframe le salva qui e le riprende all'avvio.
        persist_window: true,
        persistence_path: (!cfg!(target_os = "android")).then(|| store::dir().join("window.ron")),
        // Si disegna solo quando cambia qualcosa: aspettare il vsync aggiungerebbe soltanto
        // fino a un fotogramma di ritardo fra il tasto e la lettera.
        glow_options: eframe::egui_glow::GlowConfiguration { vsync: false, ..Default::default() },
        clipboard_shortcuts: false,
        ..Default::default()
    }
}

/// Quello che si sceglie dal tasto destro o dalle impostazioni.
#[derive(Clone)]
enum Deed {
    New(Kind),
    Open(Profile),
    /// Ricollega o apre ciò che manca del gruppo.
    Gather(String),
    Disconnect(String),
    Common(String),
    /// Una connessione in un gruppo che non è il suo, finché la sua scheda è aperta.
    Lend(String, Profile),
    /// Riapre una sessione chiusa, nella sua scheda.
    Again(u64),
    Edit(u64, Edit),
}

#[derive(Clone, Copy)]
enum Edit {
    Copy,
    Paste,
    All,
    Find,
    Clear,
}

impl Edit {
    /// Tutte, col loro nome e i tasti.
    fn list() -> [(Edit, &'static str, String); 5] {
        let cmd = if cfg!(target_os = "macos") { "⌘" } else { tr("Ctrl+Maiusc+") };
        [
            (Edit::Copy, tr("Copia"), format!("{cmd}C")),
            (Edit::Paste, tr("Incolla"), format!("{cmd}V")),
            (Edit::All, tr("Seleziona tutto"), String::new()),
            (Edit::Find, tr("Cerca…"), format!("{cmd}F")),
            (Edit::Clear, tr("Svuota lo storico"), String::new()),
        ]
    }
}

impl App {
    pub fn new(cc: &eframe::CreationContext<'_>, open: Option<Profile>) -> Self {
        duck::install(&cc.egui_ctx);
        let set = store::load_settings();
        crate::lang::set(&set.language);
        duck::set_glass(set.transparency);
        frame::glass(&cc.egui_ctx);
        let duck = |png: &[u8]| eframe::icon_data::from_png_bytes(png).expect("icona valida");
        let img = |i: egui::IconData| egui::ColorImage::from_rgba_unmultiplied([i.width as usize, i.height as usize], &i.rgba);
        let opt = egui::TextureOptions { mipmap_mode: Some(egui::TextureFilter::Linear), ..egui::TextureOptions::LINEAR };
        let mut app = App {
            set,
            safe: if Vault::exists(store::dir()) { Safe::Locked } else { Safe::None },
            unlock: String::new(),
            unlock_error: None,
            preferring: false,
            prefs: settings::Prefs::default(),
            closed: vec![],
            motion: Motion::default(),
            pending_save: None,
            hist: History::default(),
            unsaved: None,
            settle: false,
            tabs: vec![],
            active: 0,
            wins: vec![],
            drag: None,
            zones: Zones::default(),
            loose_icons: Default::default(),
            dwell: None,
            next: 0,
            dialog: None,
            grab: true,
            logo: [cc.egui_ctx.load_texture("logo-nero", img(duck(include_bytes!("../assets/duck-black.png"))), opt), cc.egui_ctx.load_texture("logo-bianco", img(duck(include_bytes!("../assets/duck-white.png"))), opt)],
            title: String::new(),
            heard: Heard::default(),
            updater: Updater::new(),
            frame: frame::Win::new(cc),
            restart: false,
        };
        app.apply_theme(&cc.egui_ctx);
        app.hist.read_shells();
        match open {
            Some(p) => app.open(&cc.egui_ctx, p, None),
            None => app.connect_tab(Kind::Ssh),
        }
        app
    }

    fn apply_theme(&self, ctx: &Context) {
        ctx.set_theme(match self.set.theme {
            ThemeChoice::System => ThemePreference::System,
            ThemeChoice::Light => ThemePreference::Light,
            ThemeChoice::Dark => ThemePreference::Dark,
        });
    }

    fn info(&mut self, title: &str, text: impl Into<String>) {
        self.dialog = Some(Dialog::Info(title.into(), text.into()));
    }

    fn save_settings(&mut self) {
        if let Err(e) = store::save_settings(&self.set) {
            self.info(tr("Preferenze non salvate"), e.to_string());
        }
    }

    fn profiles(&self) -> Vec<Profile> {
        match &self.safe {
            Safe::Open(v) => v.data.profiles.clone(),
            _ => vec![],
        }
    }

    // ---- schede ----

    fn push(&mut self, page: Page) {
        self.next += 1;
        let id = self.next;
        self.tabs.push(Tab { id, page });
        self.wins.push(Win::one(id));
        self.go(self.tabs.len() - 1);
    }

    fn connect_tab(&mut self, kind: Kind) {
        // Una pagina sola, dietro al `+`: se c'è già si torna lì, e ciò che vi era scritto resta.
        let ready = self.wins.iter().position(|w| self.blank(w));
        if let Some(w) = ready {
            if let Some(i) = self.index(self.wins[w].focus)
                && let Page::Connect(f) = &mut self.tabs[i].page
                && f.p.kind != kind
            {
                **f = Form::new(Profile::of(kind));
            }
            return self.go_win(w);
        }
        self.push(Page::Connect(Box::new(Form::new(Profile::of(kind)))));
    }

    /// `at`: la scheda da trasformare in terminale; altrimenti se ne apre una nuova.
    fn open(&mut self, ctx: &Context, mut p: Profile, at: Option<usize>) {
        self.closed.retain(|x| *x != p);
        if p.kind == Kind::Local && p.command.trim().is_empty() {
            p.command.clone_from(&self.set.shell);
        }
        // Un comando scritto a mano si esegue com'è.
        p.dressed = self.set.dress && (p.command.trim().is_empty() || local::shells().iter().any(|s| s.1 == p.command));
        let chain = match self.chain(&p) {
            Ok(c) => c,
            Err(e) => return self.info(tr("Salto SSH"), e),
        };
        let scheme = schemes::pick(&self.set.scheme, ctx.global_style().visuals.dark_mode);
        // Riaprendo, la scheda resta quella: il gruppo può essere stato scelto lì.
        let old = at.and_then(|i| match &self.tabs[i].page {
            Page::Term(t) => Some(t.group.clone()),
            _ => None,
        });
        let group = old.unwrap_or_else(|| p.group.clone());
        let s = Session::open(ctx, p, chain, self.set.scrollback, scheme);
        let page = Page::Term(Box::new(Term { s, v: View::default(), ask: None, group, parked: false }));
        match at {
            Some(i) => {
                self.tabs[i].page = page;
                self.grab = true;
            }
            None => self.push(page),
        }
    }

    /// I salti da attraversare, dal primo all'ultimo. Un salto può averne a sua volta.
    fn chain(&self, p: &Profile) -> Result<Vec<Profile>, String> {
        fn expand(all: &[Profile], jump: &str, depth: usize, out: &mut Vec<Profile>) -> Result<(), String> {
            if depth > 8 {
                return Err(tr("I salti SSH si richiamano a vicenda").into());
            }
            for j in jump.split(',').map(str::trim).filter(|j| !j.is_empty()) {
                let hop = all
                    .iter()
                    .find(|p| p.kind == Kind::Ssh && p.name == j)
                    .cloned()
                    .or_else(|| Profile::parse_target(j))
                    .ok_or_else(|| tf!("«{}» non è una connessione salvata né un indirizzo valido", j))?;
                expand(all, &hop.jump, depth + 1, out)?;
                out.push(hop);
            }
            Ok(())
        }
        let mut out = vec![];
        if p.kind == Kind::Ssh {
            expand(&self.profiles(), &p.jump, 0, &mut out)?;
        }
        Ok(out)
    }

    // ---- gruppi ----

    /// I gruppi delle connessioni salvate e delle sessioni aperte.
    fn groups(&self) -> std::collections::BTreeSet<String> {
        let open = self.tabs.iter().filter_map(|t| match &t.page {
            Page::Term(t) => Some(t.group.clone()),
            _ => None,
        });
        self.profiles().into_iter().map(|p| p.group).chain(open).filter(|g| !g.is_empty()).collect()
    }

    /// Porta alla shell comune del gruppo, creandola se non c'è. Vuoto: tutte le sessioni.
    fn group_tab(&mut self, name: &str) {
        match self.tabs.iter().position(|t| matches!(&t.page, Page::Group(g) if g.name == name)) {
            Some(i) => self.go(i),
            None => self.push(Page::Group(Box::new(Group::new(name.into())))),
        }
    }

    fn in_group(t: &Tab, name: &str) -> bool {
        matches!(&t.page, Page::Term(t) if name.is_empty() || t.group == name)
    }

    /// Se una connessione ha già la sua scheda in quel gruppo: prestata a un altro, qui manca.
    fn holds(&self, group: &str, p: &Profile) -> bool {
        self.tabs.iter().any(|t| Self::in_group(t, group) && matches!(&t.page, Page::Term(t) if t.s.profile.name == p.name))
    }

    /// Le connessioni del gruppo che non hanno una scheda: quelle salvate, e quelle chiuse da poco.
    fn unopened(&self, name: &str) -> Vec<Profile> {
        let has = |p: &Profile| self.holds(name, p);
        let mut out: Vec<Profile> = if name.is_empty() { vec![] } else { self.profiles().into_iter().filter(|p| p.group == name && !has(p)).collect() };
        for p in self.closed.iter().filter(|p| name.is_empty() || p.group == name) {
            if p.name.is_empty() || !(has(p) || out.iter().any(|x| x.name == p.name)) {
                out.push(p.clone());
            }
        }
        out
    }

    /// Quante sessioni del gruppo sono vive e quante chiuse.
    fn group_state(&self, name: &str) -> (usize, usize) {
        let closed = |t: &&Tab| matches!(&t.page, Page::Term(t) if matches!(t.s.shared.status(), Status::Closed(_)));
        let all = self.tabs.iter().filter(|t| Self::in_group(t, name));
        let off = all.clone().filter(closed).count();
        (all.count() - off, off)
    }

    /// Ricollega le sessioni chiuse nella loro scheda, apre quelle che mancano, poi la shell comune.
    fn open_group(&mut self, ctx: &Context, name: &str) {
        for i in 0..self.tabs.len() {
            if !Self::in_group(&self.tabs[i], name) {
                continue;
            }
            if let Page::Term(t) = &self.tabs[i].page
                && matches!(t.s.shared.status(), Status::Closed(_))
            {
                let p = t.s.profile.clone();
                self.open(ctx, p, Some(i));
            }
        }
        let new = self.unopened(name);
        let first = !self.tabs.iter().any(|t| matches!(&t.page, Page::Group(g) if g.name == name));
        let arrange = first || !new.is_empty();
        for p in new {
            self.open(ctx, p, None);
        }
        self.group_tab(name);
        // Su uno schermo stretto dieci riquadri non si leggono: restano le schede.
        let area = ctx.content_rect().size();
        if arrange && self.set.grid && area.x >= 700.0 && self.group_state(name).0 > 1 {
            self.grid(area, name);
        }
    }

    /// Con un comando in corso prima si chiede: interromperlo a metà non si può annullare.
    fn ask_disconnect(&mut self, name: &str) {
        let busy = self.tabs.iter().any(|t| matches!(&t.page, Page::Group(g) if g.busy() && (g.name == name || name.is_empty() || g.name.is_empty())));
        if busy {
            self.dialog = Some(Dialog::Disconnect(name.into()));
        } else {
            self.disconnect_group(name);
        }
    }

    fn disconnect_group(&mut self, name: &str) {
        for t in self.tabs.iter_mut().filter(|t| Self::in_group(t, name)) {
            if let Page::Term(t) = &mut t.page
                && !matches!(t.s.shared.status(), Status::Closed(_))
            {
                t.ask = None;
                t.parked = true;
                t.s.disconnect();
            }
        }
    }

    /// Le sessioni di un gruppo, separate dalla scheda che le comanda.
    fn members<'a>(tabs: &'a [Tab], name: &str) -> Vec<Member<'a>> {
        let mut v: Vec<Member> = vec![];
        for t in tabs {
            let Page::Term(x) = &t.page else { continue };
            if !name.is_empty() && x.group != name {
                continue;
            }
            // Due sessioni sulla stessa macchina devono restare distinguibili nei risultati.
            let base = x.s.profile.title();
            let same = v.iter().filter(|m| m.s.profile.title() == base).count();
            let name = if same == 0 { base } else { format!("{base} ({})", same + 1) };
            v.push(Member { tab: t.id, name, s: &x.s, asking: x.ask.as_ref().is_some_and(|a| !a.0.reply.is_closed()) || x.s.shared.has_ask() });
        }
        v
    }

    fn group_page(&mut self, ui: &mut Ui, p: &Palette, i: usize) {
        let grab = self.take_grab(i);
        // La scheda si toglie un momento: serve modificabile insieme alle altre in lettura.
        let Page::Group(mut g) = std::mem::replace(&mut self.tabs[i].page, Page::Group(Box::default())) else { return };
        let unopened = self.unopened(&g.name);
        let names: Vec<String> = unopened.iter().map(Profile::title).collect();
        let scheme = schemes::pick(&self.set.scheme, ui.visuals().dark_mode);
        let id = self.tabs[i].id;
        let grid = self.gridded(id, &g.name);
        let want = {
            let m = Self::members(&self.tabs, &g.name);
            let size = self.set.font_size.min(if grid { 12.0 } else { f32::MAX });
            let k = group::Look { p, scheme: &scheme, hist: &self.hist, size, tint: self.set.tint, suggest: self.set.suggest, grid };
            g.show(ui, &k, id, &m, &names, grab)
        };
        let name = g.name.clone();
        let ran = g.ran.take();
        self.tabs[i].page = Page::Group(g);
        if let Some(c) = ran {
            self.remember_group(&name, &c);
        }
        match want {
            Some(group::Ask::Grid) => self.grid(ui.ctx().content_rect().size(), &name),
            Some(group::Ask::Apart) => self.ungrid(id, &name),
            Some(group::Ask::Confirm(command, count)) => self.dialog = Some(Dialog::Broadcast { tab: self.tabs[i].id, command, count }),
            Some(group::Ask::Go(tab)) => {
                if let Some(j) = self.tabs.iter().position(|t| t.id == tab) {
                    self.go(j);
                }
            }
            Some(group::Ask::Disconnect) => self.ask_disconnect(&name),
            Some(group::Ask::Connect) => {
                let ctx = ui.ctx().clone();
                self.open_group(&ctx, &name);
            }
            Some(group::Ask::Reopen(n)) => {
                let (ctx, alone) = (ui.ctx().clone(), !self.tabs.iter().any(|t| Self::in_group(t, &name)));
                if let Some(p) = unopened.into_iter().nth(n) {
                    self.open(&ctx, p, None);
                    self.group_tab(&name);
                    // Torna con le altre, se stavano insieme.
                    let area = ctx.content_rect().size();
                    if grid || (alone && self.set.grid && area.x >= 700.0) {
                        self.grid(area, &name);
                    }
                }
            }
            None => {}
        }
    }

    fn remember_group(&mut self, name: &str, command: &str) {
        if self.set.suggest {
            self.hist.add(&format!("❯ {name}"), name, command);
        }
    }

    /// Scrive la storia cifrata, se la cassaforte è aperta. Chiusa, resta in memoria.
    fn save_history(&mut self) {
        self.unsaved = None;
        if let Safe::Open(v) = &self.safe
            && self.hist.dirty
        {
            self.hist.dirty = false;
            if let Err(e) = v.save_history(&self.hist.to_bytes()) {
                self.info(tr("Storia dei comandi non salvata"), e.to_string());
            }
        }
    }

    fn broadcast(&mut self, tab: u64, command: &str) {
        let Some(i) = self.tabs.iter().position(|t| t.id == tab) else { return };
        let Page::Group(mut g) = std::mem::replace(&mut self.tabs[i].page, Page::Group(Box::default())) else { return };
        g.run(command, &Self::members(&self.tabs, &g.name));
        g.ran = None;
        let name = g.name.clone();
        self.tabs[i].page = Page::Group(g);
        self.remember_group(&name, command);
    }

    fn close(&mut self, i: usize) {
        let Some(id) = self.tabs.get(i).map(|t| t.id) else { return };
        let was = self.active == i;
        let w = self.wins.iter().position(|w| w.root.has(id)).unwrap_or(0);
        self.detach(id);
        let gone = self.tabs.remove(i);
        let shell = |g: &str| self.tabs.iter().any(|t| matches!(&t.page, Page::Group(x) if x.name.is_empty() || x.name == g));
        if let Page::Term(t) = &gone.page
            && shell(&t.group)
        {
            self.closed.push(Profile { group: t.group.clone(), ..t.s.profile.clone() });
        }
        if let Page::Group(_) = &gone.page {
            let keep: Vec<bool> = self.closed.iter().map(|p| shell(&p.group)).collect();
            let mut keep = keep.into_iter();
            self.closed.retain(|_| keep.next().unwrap_or(false));
        }
        if self.active > i {
            self.active -= 1;
        }
        if self.tabs.is_empty() {
            self.connect_tab(Kind::Ssh);
        } else if was {
            // Un altro riquadro della stessa finestra, altrimenti la scheda che ne prende il posto.
            self.go_win(w.min(self.wins.len() - 1));
        }
        self.grab = true;
    }

    fn go(&mut self, i: usize) {
        self.preferring = false;
        self.active = i;
        self.grab = true;
        let id = self.tabs[i].id;
        let w = self.win();
        let win = &mut self.wins[w];
        win.focus = id;
        if win.big.is_some_and(|b| b != id) {
            win.big = None;
        }
    }

    fn term(&mut self) -> Option<&mut Term> {
        if self.preferring {
            return None;
        }
        match &mut self.tabs.get_mut(self.active)?.page {
            Page::Term(t) => Some(t),
            _ => None,
        }
    }

    // ---- cassaforte ----

    fn work(&mut self, ctx: &Context, f: impl FnOnce() -> Result<Vault, vault::Error> + Send + 'static) {
        let (tx, rx) = mpsc::channel();
        let ctx = ctx.clone();
        std::thread::spawn(move || {
            let _ = tx.send(f());
            ctx.request_repaint();
        });
        self.safe = Safe::Working(rx);
    }

    fn poll_safe(&mut self) {
        let Safe::Working(rx) = &self.safe else { return };
        match rx.try_recv() {
            Err(mpsc::TryRecvError::Empty) => {}
            Ok(Ok(v)) => {
                if let Some(b) = v.load_history() {
                    self.hist.merge(&b);
                }
                self.safe = Safe::Open(Box::new(v));
                self.unlock_error = None;
                if let Some(p) = self.pending_save.take() {
                    self.save_profile(p);
                }
            }
            Ok(Err(e)) => {
                self.safe = if Vault::exists(store::dir()) { Safe::Locked } else { Safe::None };
                self.unlock_error = Some(e.to_string());
            }
            Err(_) => self.safe = Safe::Locked,
        }
    }

    fn lock(&mut self) {
        self.save_history();
        self.hist.lock();
        // Portano con sé le password.
        self.closed.clear();
        self.safe = Safe::Locked;
    }

    fn unlock(&mut self, ctx: &Context) {
        let pw = zeroize::Zeroizing::new(std::mem::take(&mut self.unlock));
        self.work(ctx, move || Vault::unlock(store::dir(), &pw));
    }

    fn save_profile(&mut self, mut p: Profile) {
        match &mut self.safe {
            Safe::Open(v) => {
                p.name = p.title();
                let before = v.data.clone();
                match v.data.profiles.iter_mut().find(|x| x.name == p.name) {
                    Some(x) => *x = p,
                    None => v.data.profiles.push(p),
                }
                v.data.profiles.sort_by_key(|p| p.name.to_lowercase());
                if let Err(e) = v.save() {
                    v.data = before;
                    self.info(tr("Connessione non salvata"), e.to_string());
                }
            }
            Safe::None => self.dialog = Some(Dialog::Create { a: String::new(), b: String::new(), then: Some(p), focus: true }),
            Safe::Locked | Safe::Working(_) => self.info(tr("Cassaforte chiusa"), tr("Sbloccala con la password, poi salva di nuovo.")),
        }
    }

    /// Alla scheda aperta e, se è salvata, anche alla connessione.
    fn group_icons(&self) -> &std::collections::BTreeMap<String, String> {
        match &self.safe {
            Safe::Open(v) => &v.data.groups,
            _ => &self.loose_icons,
        }
    }

    /// Vuota: torna quella più usata fra le macchine del gruppo.
    fn set_group_icon(&mut self, group: &str, icon: &str) {
        let list = match &mut self.safe {
            Safe::Open(v) => &mut v.data.groups,
            _ => &mut self.loose_icons,
        };
        let before = list.clone();
        if icon.is_empty() {
            list.remove(group);
        } else {
            list.insert(group.into(), icon.into());
        }
        if let Safe::Open(v) = &mut self.safe
            && let Err(e) = v.save()
        {
            v.data.groups = before;
            self.info(tr("Icona non salvata"), e.to_string());
        }
    }

    fn set_icon(&mut self, tab: u64, icon: &str) {
        let Some(t) = self.tabs.iter_mut().find(|t| t.id == tab) else { return };
        match &mut t.page {
            Page::Connect(f) => f.p.icon = icon.into(),
            Page::Term(t) => {
                t.s.profile.icon = icon.into();
                let name = t.s.profile.name.clone();
                if let Some(p) = self.profiles().into_iter().find(|p| p.name == name) {
                    self.save_profile(Profile { icon: icon.into(), ..p });
                }
            }
            Page::Group(_) => {}
        }
    }

    fn delete_profile(&mut self, name: &str) {
        if let Safe::Open(v) = &mut self.safe {
            let before = v.data.clone();
            v.data.profiles.retain(|p| p.name != name);
            if let Err(e) = v.save() {
                v.data = before;
                self.info(tr("Connessione non eliminata"), e.to_string());
            }
        }
    }

    #[cfg(not(target_os = "android"))]
    fn import(&mut self) {
        let found = sshconfig::load();
        let Safe::Open(v) = &mut self.safe else {
            return self.info(tr("Cassaforte chiusa"), tr("Sblocca o crea la cassaforte prima di importare: le connessioni finiscono lì."));
        };
        let before = v.data.clone();
        let mut n = 0;
        for p in found {
            if !v.data.profiles.iter().any(|x| x.name == p.name) {
                v.data.profiles.push(p);
                n += 1;
            }
        }
        v.data.profiles.sort_by_key(|p| p.name.to_lowercase());
        if let Err(e) = v.save() {
            v.data = before;
            return self.info(tr("Importazione non riuscita"), e.to_string());
        }
        self.info(tr("Importazione"), match n {
            0 => tr("Nessuna connessione nuova in ~/.ssh/config.").into(),
            1 => tr("Aggiunta 1 connessione.").to_string(),
            n => tf!("Aggiunte {} connessioni.", n),
        });
    }

    // ---- menu ----

    fn act(&mut self, ctx: &Context, d: Deed) {
        match d {
            Deed::New(k) => self.connect_tab(k),
            Deed::Open(p) => self.open(ctx, p, None),
            Deed::Gather(g) => self.open_group(ctx, &g),
            Deed::Disconnect(g) => self.ask_disconnect(&g),
            Deed::Common(g) => self.group_tab(&g),
            Deed::Lend(g, p) => self.lend(ctx, &g, p),
            Deed::Again(tab) => {
                if let Some(i) = self.index(tab)
                    && let Page::Term(t) = &self.tabs[i].page
                {
                    let p = t.s.profile.clone();
                    self.open(ctx, p, Some(i));
                }
            }
            Deed::Edit(tab, e) => {
                let Some(i) = self.index(tab) else { return };
                self.go(i);
                match e {
                    Edit::Paste => self.request_paste(ctx),
                    Edit::Find => self.start_find(),
                    _ => {
                        let Some(t) = self.term() else { return };
                        match e {
                            Edit::Copy => t.v.copy(ctx, &t.s),
                            Edit::All => t.v.select_all(&t.s),
                            _ => t.v.clear_history(&t.s),
                        }
                    }
                }
            }
        }
    }

    /// Apre `p` fra le macchine di `group` senza cambiare ciò che è salvato.
    fn lend(&mut self, ctx: &Context, group: &str, p: Profile) {
        let shell = self.tabs.iter().find(|t| matches!(&t.page, Page::Group(g) if g.name == group)).map(|t| t.id);
        let grid = shell.is_some_and(|id| self.gridded(id, group));
        let before = self.next;
        self.open(ctx, p, None);
        if self.next == before {
            return;
        }
        if let Some(Page::Term(t)) = self.tabs.last_mut().map(|t| &mut t.page) {
            t.group = group.into();
        }
        self.group_tab(group);
        if grid {
            self.grid(ctx.content_rect().size(), group);
        }
    }

    /// Le voci di un gruppo, nel tasto destro della sua scheda.
    fn group_menu(&self, ui: &mut Ui, g: &str) -> Option<Deed> {
        let mut out = None;
        let (live, off) = self.group_state(g);
        let new = self.unopened(g).len();
        if off + new > 0 && ui.button(format!("{} ({})", if off > 0 { tr("Ricollega") } else { tr("Apri") }, off + new)).clicked() {
            out = Some(Deed::Gather(g.into()));
        }
        if live > 0 && ui.button(tf!("Disconnetti ({})", live)).clicked() {
            out = Some(Deed::Disconnect(g.into()));
        }
        if ui.button(tr("Shell comune")).clicked() {
            out = Some(Deed::Common(g.into()));
        }
        let others: Vec<Profile> = self.profiles().into_iter().filter(|p| p.group != g && !self.holds(g, p)).collect();
        if !others.is_empty() {
            duck::fold(ui, tr("Aggiungi solo per ora"), |ui| {
                ScrollArea::vertical().max_height(240.0).show(ui, |ui| {
                    for p in others {
                        let b = Button::new(&p.name).shortcut_text(panes::cut(&p.group, 12));
                        if ui.add(b).clicked() {
                            out = Some(Deed::Lend(g.into(), p));
                        }
                    }
                });
            });
        }
        out
    }

    /// Le voci di una sessione, nel tasto destro della sua scheda o del suo riquadro.
    fn session_menu(&self, ui: &mut Ui, tab: &Tab) -> Option<Deed> {
        let Page::Term(t) = &tab.page else { return None };
        let mut out = None;
        if matches!(t.s.shared.status(), Status::Closed(_)) && ui.button(tr("Ricollega")).clicked() {
            out = Some(Deed::Again(tab.id));
        }
        duck::fold(ui, tr("Modifica"), |ui| {
            for (e, name, keys) in Edit::list() {
                if ui.add(Button::new(name).shortcut_text(keys)).clicked() {
                    out = Some(Deed::Edit(tab.id, e));
                }
            }
        });
        out
    }

    /// Al più un suono per volta, il più importante. Scrivere nel terminale resta muto.
    fn sounds(&mut self) {
        let tabs: Vec<u64> = self.tabs.iter().map(|t| t.id).collect();
        let far = |t: &&Tab| matches!(&t.page, Page::Term(x) if x.s.profile.kind != Kind::Local && x.s.shared.status() == Status::Open);
        let open: Vec<u64> = self.tabs.iter().filter(far).map(|t| t.id).collect();
        let was = std::mem::replace(&mut self.heard, Heard { tabs, open, last: None });
        let (now, first) = (&mut self.heard, was.tabs.is_empty());
        now.last = was.last;
        let s = if now.open.iter().any(|i| !was.open.contains(i)) {
            Sound::Connected
        } else if now.tabs.iter().any(|i| !was.tabs.contains(i)) {
            Sound::Open
        } else {
            return;
        };
        // Un gruppo di dieci macchine si collega con un suono, non con dieci.
        let rest = Duration::from_millis(if s == Sound::Connected { 700 } else { 90 });
        if self.set.sounds && (!first || s == Sound::Connected) && now.last.is_none_or(|t| t.elapsed() > rest) {
            now.last = Some(Instant::now());
            sound::play(s);
        }
    }

    /// L'unica barra: le schede e i gruppi aperti, e a destra menu e impostazioni.
    fn top_bar(&mut self, ui: &mut Ui, p: &Palette) {
        let whole = ui.max_rect();
        self.zones.bar = Some(whole);
        self.grip(ui);
        ui.spacing_mut().interact_size.y = duck::BAR;
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            ui.spacing_mut().item_spacing = egui::Vec2::ZERO;
            self.window_buttons(ui, p);
            ui.add_space(if cfg!(target_os = "android") { 4.0 } else { 12.0 });
            if settings::gear(ui, p, self.preferring).clicked() {
                self.prefer(!self.preferring);
            }
            if settings::plus(ui, p).clicked() {
                self.plus();
            }
            match self.updater.state() {
                State::Ready(v, how, _) => {
                    if duck::small_primary(ui, p, tr("Aggiorna")).on_hover_text(tf!("DuckTerm {} è pronto", v)).clicked() {
                        self.dialog = Some(Dialog::Update { version: v.to_string(), admin: how == How::Deb });
                    }
                }
                State::ByHand(v, why) => {
                    if duck::small_primary(ui, p, tr("Aggiorna")).on_hover_text(tf!("C'è DuckTerm {}. {}", v, why)).clicked() {
                        ui.ctx().open_url(egui::OpenUrl::new_tab(update::PAGE));
                    }
                }
                _ => {}
            }
            // L'unica cosa da sapere senza chiederla: questo collegamento non è post-quantum.
            if let Some(t) = self.term()
                && t.s.shared.kex().is_some_and(|k| !k.post_quantum)
                && ui.available_width() > 420.0
            {
                duck::chip(ui, tr("Scambio classico"), p.accent)
                    .on_hover_text(tr("Il server non offre uno scambio post-quantum: il traffico registrato oggi potrebbe essere letto in futuro."));
            }
            ui.with_layout(Layout::left_to_right(Align::Center), |ui| {
                self.lights(ui);
                ui.add_space(4.0);
                // Resta sempre un po' di barra vuota, da cui prendere la finestra.
                let room = (ui.available_width() - if cfg!(target_os = "android") { 0.0 } else { 40.0 }).max(0.0);
                ScrollArea::horizontal().max_width(room).scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::AlwaysHidden).show(ui, |ui| {
                    ui.horizontal(|ui| self.tab_strip(ui, p, room));
                });
            });
        });
    }

    fn plus(&mut self) {
        match self.wins.iter().position(|w| self.blank(w)) {
            Some(w) => self.go_win(w),
            None => self.connect_tab(Kind::Ssh),
        }
    }

    fn tab_strip(&mut self, ui: &mut Ui, p: &Palette, room: f32) {
        let (mut go, mut close, mut set, mut fresh, mut icon, mut drag, mut badge) = (None, None, None, None, None, None, None);
        let groups = self.groups();
        let current = self.win();
        self.faces(p, ui.ctx());
        // Se non ci stanno tutte restano le icone, e il nome lo mostra quella sotto il mouse.
        let tight = self.zones.faces.iter().map(|(_, f)| f.width(ui)).sum::<f32>() > room;
        let (mut over, mut last, mut deed) = (None, None, None);
        self.zones.strip.clear();
        // Trascinando verso un bordo della fila, la fila scorre.
        if self.drag.is_some()
            && let Some(at) = ui.input(|i| i.pointer.latest_pos()).filter(|at| ui.clip_rect().contains(*at))
        {
            let c = ui.clip_rect();
            let by = if at.x < c.left() + 24.0 { 8.0 } else if at.x > c.right() - 24.0 { -8.0 } else { 0.0 };
            if by != 0.0 {
                ui.scroll_with_delta(vec2(by, 0.0));
                ui.ctx().request_repaint_after(Duration::from_millis(16));
            }
        }
        // La scheda che si trascina lascia il suo posto, e le altre le fanno spazio dove cadrà.
        let taken = self.drag.as_ref().and_then(|d| d.lifted());
        for (w, win) in self.wins.iter().enumerate() {
            if taken == Some(win.id) {
                continue;
            }
            // La pagina per collegarsi non è una scheda: è il `+`.
            let Some((face, i)) = self.face(win, p, ui.ctx()) else { continue };
            self.leaving(ui, p, last);
            last = Some(win.id);
            self.gap(ui, p, Some(win.id));
            let t = &self.tabs[i];
            let on = w == current && !self.preferring;
            let (r, resp) = ui.allocate_exact_size(vec2(self.tab_width(ui, &face, win.id, tight, on), duck::BAR), Sense::click_and_drag());
            self.zones.strip.push((win.id, r));
            let open = r.width() > face.width(ui) * 0.8;
            let x = egui::Rect::from_center_size(r.right_center() - vec2(20.0, 0.0), vec2(20.0, 20.0));
            let xr = ui.interact(x, ui.scope_id().with(("chiudi", win.id)), Sense::click());
            let hover = resp.hovered() || xr.hovered();
            if hover {
                over = Some(win.id);
            }
            face.paint(ui, p, r, on, hover);
            if open && (on || hover) {
                if xr.hovered() {
                    ui.painter().circle_filled(x.center(), 9.0, p.bg_pressed);
                }
                panes::cross(ui, x.center(), 3.0, if xr.hovered() { p.red } else if on { p.label } else { p.label_2 });
            }
            if (open && xr.clicked()) || resp.middle_clicked() {
                close = Some(w);
            } else if resp.clicked() || xr.clicked() {
                go = Some(w);
            } else if resp.drag_started() {
                drag = Some(win.id);
            }
            // Col dito, lungo la barra si scorre; portandola fuori la scheda si stacca.
            if cfg!(target_os = "android") && resp.dragged() {
                ui.scroll_with_delta(vec2(resp.drag_delta().x, 0.0));
            }
            if let Page::Term(x) = &t.page {
                let resp = resp.clone().on_hover_ui(|ui| drop(ui.label(Self::about(x))));
                duck::context(&resp, |ui| {
                    if let Some(g) = &face.group {
                        deed = self.group_menu(ui, g).or(deed.take());
                        if ui.button(tr("Icona del gruppo…")).clicked() {
                            badge = Some(g.clone());
                        }
                        ui.separator();
                    }
                    deed = self.session_menu(ui, t).or(deed.take());
                    duck::fold(ui, tr("Gruppo"), |ui| {
                        if ui.radio(x.group.is_empty(), tr("Nessuno")).clicked() {
                            set = Some((i, String::new()));
                        }
                        for g in &groups {
                            if ui.radio(x.group == *g, g).clicked() {
                                set = Some((i, g.clone()));
                            }
                        }
                        if ui.button(tr("Nuovo…")).clicked() {
                            fresh = Some(t.id);
                        }
                    });
                    if ui.button(tr("Icona…")).clicked() {
                        icon = Some(t.id);
                    }
                    if ui.button(tr("Chiudi")).clicked() {
                        close = Some(w);
                    }
                });
            } else if let Some(g) = &face.group {
                duck::context(&resp, |ui| {
                    deed = self.group_menu(ui, g).or(deed.take());
                    if ui.button(tr("Icona del gruppo…")).clicked() {
                        badge = Some(g.clone());
                    }
                    if ui.button(tr("Chiudi")).clicked() {
                        close = Some(w);
                    }
                });
            }
            if on && self.grab {
                resp.scroll_to_me(None);
            }
        }
        self.leaving(ui, p, last);
        self.gap(ui, p, None);
        self.zones.over = over;
        if let Some((i, g)) = set
            && let Page::Term(t) = &mut self.tabs[i].page
        {
            t.group = g;
        }
        if let Some(g) = badge {
            self.dialog = Some(Dialog::Icon { of: Whose::Group(g), filter: String::new(), focus: true });
        }
        if let Some(tab) = icon {
            self.dialog = Some(Dialog::Icon { of: Whose::Tab(tab), filter: String::new(), focus: true });
        }
        if let Some(tab) = fresh {
            self.dialog = Some(Dialog::NewGroup { tab, name: String::new(), focus: true });
        }
        if let Some(d) = deed {
            self.act(ui.ctx(), d);
        }
        if let Some(w) = go {
            self.go_win(w);
        }
        if let Some(w) = drag {
            self.start_drag(Thing::Win(w), p, ui.ctx());
        }
        if let Some(w) = close {
            self.close_win(w);
        }
    }

    /// Lo stato di una sessione, per chi si ferma sulla sua scheda.
    fn about(t: &Term) -> String {
        let mut out = match t.s.shared.status() {
            Status::Connecting => tr("In connessione").to_string(),
            Status::Open => tr("Connesso").into(),
            Status::Closed(None) => tr("Chiusa").into(),
            Status::Closed(Some(e)) => tf!("Interrotta: {}", e),
        };
        let q = &t.s.profile;
        match q.kind {
            Kind::Local => {}
            Kind::Serial => out += &format!("\n{} · {} {}{}{}", q.device, q.baud, q.data_bits, q.parity, q.stop_bits),
            _ => out += &format!("\n{}:{}", q.host, q.port),
        }
        if let Some(k) = t.s.shared.kex() {
            let how = if k.post_quantum { tr("post-quantum") } else { tr("classico") };
            out += &tf!("\nScambio {}: {}\nCifrario: {}", how, k.name, k.cipher);
        }
        let z = t.s.shared.size();
        out + &format!("\n{}×{}", z.num_cols, z.num_lines)
    }

    // ---- terminale ----

    fn start_find(&mut self) {
        if let Some(t) = self.term() {
            t.v.find.get_or_insert_with(Find::default).focus = true;
        }
    }

    fn request_paste(&mut self, ctx: &Context) {
        #[cfg(target_os = "android")]
        if let Some(text) = crate::android::clipboard() {
            let id = self.tabs[self.active].id;
            return self.paste(id, text, true);
        }
        ctx.send_viewport_cmd(ViewportCommand::RequestPaste);
        ctx.request_repaint();
        self.grab = true;
    }

    fn paste(&mut self, tab: u64, text: String, ask: bool) {
        let warn = self.set.warn_multiline_paste && ask;
        let Some(t) = self.tabs.iter_mut().find(|t| t.id == tab) else { return };
        let Page::Term(t) = &mut t.page else { return };
        let mode = *t.s.screen.lock().mode();
        let bracketed = mode.contains(alacritty_terminal::term::TermMode::BRACKETED_PASTE);
        // Con il bracketed paste la shell mostra il testo senza eseguirlo: non serve chiedere.
        if warn && !bracketed && text.trim_end_matches(['\n', '\r']).contains(['\n', '\r']) {
            self.dialog = Some(Dialog::Paste { tab, text });
        } else if t.s.shared.status() == Status::Open {
            let b = keys::paste(&text, mode);
            t.v.type_bytes(&t.s, b);
        }
    }

    fn terminal(&mut self, ui: &mut Ui, p: &Palette, i: usize) {
        let id = self.tabs[i].id;
        let scheme = schemes::pick(&self.set.scheme, ui.visuals().dark_mode);
        let grab = self.take_grab(i);
        let set = Settings { font_size: self.font_for(id, ui.available_width()), ..self.set.clone() };
        let Page::Term(t) = &mut self.tabs[i].page else { return };
        t.s.shared.set_scheme(scheme.clone());
        let mut reconnect = false;

        if t.v.find.is_some() {
            Panel::top(Id::unique(("cerca", id))).frame(Frame::new().fill(p.bg_sidebar).inner_margin(Margin::symmetric(10, 6))).show(ui, |ui| {
                ui.horizontal(|ui| {
                    let f = t.v.find.as_mut().expect("appena visto");
                    let r = ui.add(TextEdit::singleline(&mut f.text).hint_text(tr("Cerca nello storico")).desired_width(240.0));
                    if std::mem::take(&mut f.focus) {
                        r.request_focus();
                    }
                    let missing = f.missing;
                    let enter = r.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter));
                    let down = ui.input(|i| i.modifiers.shift);
                    if enter {
                        r.request_focus();
                    }
                    let up = ui.button(tr("Precedente")).clicked();
                    let next = ui.button(tr("Successivo")).clicked();
                    if enter || up || next {
                        t.v.search(&t.s, up || (enter && !down));
                    }
                    if missing {
                        ui.label(RichText::new(tr("Nessun risultato")).color(p.red));
                    }
                    if ui.button(tr("Chiudi")).clicked() || ui.input(|i| i.key_pressed(Key::Escape)) {
                        t.v.find = None;
                        self.grab = true;
                    }
                });
            });
        }
        #[cfg(target_os = "android")]
        Panel::bottom(Id::unique(("tasti", id))).frame(Frame::new().fill(p.bg_sidebar).inner_margin(Margin::symmetric(4, 4))).show(ui, |ui| {
            touch_keys(ui, t, p);
        });
        if let Status::Closed(why) = t.s.shared.status() {
            Panel::bottom(Id::unique(("chiusa", id))).frame(Frame::new().fill(p.bg_sidebar).inner_margin(Margin::symmetric(12, 8))).show(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        reconnect = duck::primary(ui, p, tr("Riapri")).clicked();
                        ui.with_layout(Layout::left_to_right(Align::Center), |ui| {
                            ui.add(egui::Label::new(why.unwrap_or_else(|| tr("Sessione terminata. Invio la riapre.").into())).truncate());
                        });
                    });
                });
            });
        }
        let out = CentralPanel::default().frame(Frame::NONE).show(ui, |ui| t.v.show(ui, id, &t.s, &t.group, &set, &scheme, &self.hist, grab)).inner;
        if let Some(c) = t.s.shared.take_clipboard() {
            ui.ctx().copy_text(c);
        }
        let mut pastes = vec![];
        for o in out {
            match o {
                Out::Paste(x) => pastes.push(x),
                Out::Reconnect => reconnect = true,
                Out::Ran(c) if self.set.suggest => self.hist.add(&history::place(&t.s.profile), &t.group, &c),
                Out::Ran(_) => {}
            }
        }
        if reconnect {
            let q = t.s.profile.clone();
            let ctx = ui.ctx().clone();
            return self.open(&ctx, q, Some(i));
        }
        for x in pastes {
            self.paste(id, x, true);
        }
    }

    // ---- dialoghi ----

    /// Le domande della sessione visibile: impronta, password, codici.
    fn ask(&mut self, ctx: &Context, p: &Palette) {
        // Prima il riquadro attivo, poi gli altri visibili; nella shell comune si risponde anche
        // per le sessioni del gruppo, una alla volta.
        let asking = |i: &usize| matches!(&self.tabs[*i].page, Page::Term(t) if t.ask.as_ref().is_some_and(|a| !a.0.reply.is_closed()) || t.s.shared.has_ask());
        let mut seen = vec![self.active];
        seen.extend(self.wins[self.win()].root.panes().into_iter().filter_map(|id| self.index(id)));
        let grouped = seen.iter().filter_map(|i| match &self.tabs[*i].page {
            Page::Group(g) => Self::members(&self.tabs, &g.name).into_iter().find(|m| m.asking).and_then(|m| self.index(m.tab)),
            _ => None,
        });
        let Some(at) = seen.iter().copied().chain(grouped).find(asking) else { return };
        let Page::Term(t) = &mut self.tabs[at].page else { return };
        if let Some((a, ..)) = &t.ask
            && a.reply.is_closed()
        {
            t.ask = None;
        }
        if t.ask.is_none() {
            t.ask = t.s.shared.next_ask().map(|a| {
                let n = a.fields.len();
                (a, vec![String::new(); n], true)
            });
        }
        let who = t.s.profile.title();
        let Some((a, values, fresh)) = &mut t.ask else { return };
        let mut done = None;
        let r = Modal::new(Id::unique("domanda")).frame(Frame::popup(&ctx.global_style()).inner_margin(18)).show(ctx, |ui| {
            ui.set_width(dialog_width(ui));
            ui.heading(&a.title);
            duck::caption(ui, p, &who);
            if !a.text.is_empty() {
                ui.add(egui::Label::new(&a.text).wrap().selectable(true));
            }
            let mut enter = false;
            for (i, (label, echo)) in a.fields.iter().enumerate() {
                duck::caption(ui, p, label);
                let r = ui.add(TextEdit::singleline(&mut values[i]).password(!echo).desired_width(f32::INFINITY));
                if std::mem::take(fresh) {
                    r.request_focus();
                }
                enter |= r.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter));
            }
            ui.add_space(6.0);
            ui.horizontal(|ui| {
                let yes = if a.danger { duck::danger(ui, p, a.ok) } else { duck::primary(ui, p, a.ok) };
                if yes.clicked() || enter {
                    done = Some(true);
                }
                if duck::soft(ui, tr("Annulla")).clicked() {
                    done = Some(false);
                }
            });
        });
        if r.should_close() {
            done.get_or_insert(false);
        }
        if let Some(ok) = done {
            let (a, values, _) = t.ask.take().expect("appena vista");
            answer(a.reply, ok.then_some(values));
            self.grab = true;
        }
    }

    fn dialogs(&mut self, ctx: &Context, p: &Palette) {
        let Some(mut d) = self.dialog.take() else { return };
        let mut keep = true;
        let r = Modal::new(Id::unique("dialogo")).frame(Frame::popup(&ctx.global_style()).inner_margin(18)).show(ctx, |ui| {
            ui.set_width(dialog_width(ui));
            match &mut d {
                Dialog::Create { a, b, then, focus } => {
                    ui.heading(tr("Crea la cassaforte"));
                    ui.label(tr("Le connessioni salvate, password comprese, stanno in un file cifrato. Scegli la password che lo apre: se la perdi non c'è modo di recuperarle."));
                    if let Some(ok) = two_passwords(ui, p, a, b, focus, tr("Crea")) {
                        keep = false;
                        if ok {
                            self.pending_save = then.take();
                            let pw = zeroize::Zeroizing::new(std::mem::take(a));
                            self.work(ctx, move || Vault::create(store::dir(), &pw));
                        }
                    }
                }
                Dialog::ChangePassword { a, b, focus } => {
                    ui.heading(tr("Cambia password"));
                    ui.label(tr("Le copie vecchie di key.duck restano apribili con la password di prima."));
                    if let Some(ok) = two_passwords(ui, p, a, b, focus, tr("Cambia")) {
                        keep = false;
                        if ok && matches!(self.safe, Safe::Open(_)) {
                            let Safe::Open(v) = std::mem::replace(&mut self.safe, Safe::Locked) else { return };
                            let pw = zeroize::Zeroizing::new(std::mem::take(a));
                            self.work(ctx, move || v.change_password(&pw).map(|()| *v));
                        }
                    }
                }
                Dialog::Paste { tab, text } => {
                    let n = text.trim_end().lines().count();
                    ui.heading(tf!("Incollare {} righe?", n));
                    ui.label(tr("Il programma in ascolto le eseguirà una dopo l'altra."));
                    Frame::new().fill(p.bg_field_alt).corner_radius(duck::FIELD).inner_margin(8).show(ui, |ui| {
                        ScrollArea::both().max_height(200.0).show(ui, |ui| {
                            let head: String = text.chars().take(4000).collect();
                            ui.add(egui::Label::new(RichText::new(head).monospace()).wrap_mode(egui::TextWrapMode::Extend));
                        });
                    });
                    ui.horizontal(|ui| {
                        if duck::primary(ui, p, tr("Incolla")).clicked() || ui.input(|i| i.key_pressed(Key::Enter)) {
                            keep = false;
                            let (tab, text) = (*tab, std::mem::take(text));
                            self.paste(tab, text, false);
                        }
                        if duck::soft(ui, tr("Annulla")).clicked() {
                            keep = false;
                        }
                    });
                }
                Dialog::Delete(name) => {
                    ui.heading(tf!("Eliminare «{}»?", name));
                    ui.label(tr("La connessione e la sua password spariscono dalla cassaforte."));
                    ui.horizontal(|ui| {
                        if duck::danger(ui, p, tr("Elimina")).clicked() {
                            keep = false;
                            self.delete_profile(name);
                        }
                        if duck::soft(ui, tr("Annulla")).clicked() {
                            keep = false;
                        }
                    });
                }
                Dialog::Broadcast { tab, command, count } => {
                    ui.heading(tf!("Eseguire su {} macchine?", count));
                    ui.label(RichText::new(command.as_str()).monospace());
                    ui.label(tr("Questo comando può cancellare dati o spegnere le macchine, e parte su tutte insieme."));
                    ui.horizontal(|ui| {
                        if duck::danger(ui, p, tr("Esegui su tutte")).clicked() {
                            keep = false;
                            self.broadcast(*tab, command);
                        }
                        if duck::soft(ui, tr("Annulla")).clicked() {
                            keep = false;
                        }
                    });
                }
                Dialog::Icon { of, filter, focus } => {
                    match of {
                        Whose::Tab(_) => ui.heading(tr("Icona della scheda")),
                        Whose::Group(g) => ui.heading(tf!("Icona del gruppo {}", g)),
                    };
                    if matches!(of, Whose::Group(_)) && !matches!(self.safe, Safe::Open(_)) {
                        duck::caption(ui, p, tr("Senza una cassaforte aperta vale fino alla chiusura di DuckTerm."));
                    }
                    let r = ui.add(TextEdit::singleline(filter).hint_text(tr("Cerca: ubuntu, cisco, database…")).desired_width(f32::INFINITY));
                    if std::mem::take(focus) {
                        r.request_focus();
                    }
                    let now = match of {
                        Whose::Group(g) => self.group_icons().get(g).cloned(),
                        Whose::Tab(tab) => self.tabs.iter().find(|t| t.id == *tab).map(|t| match &t.page {
                            Page::Connect(f) => f.p.icon.clone(),
                            Page::Term(t) => t.s.profile.icon.clone(),
                            Page::Group(_) => String::new(),
                        }),
                    };
                    let mut pick = glyphs::pick(ui, p, filter, &now.unwrap_or_default());
                    ui.horizontal(|ui| {
                        if duck::soft(ui, if matches!(of, Whose::Group(_)) { tr("Automatica") } else { tr("Nessuna icona") }).clicked() {
                            pick = Some("");
                        }
                        if duck::soft(ui, tr("Annulla")).clicked() {
                            keep = false;
                        }
                    });
                    if let Some(id) = pick {
                        keep = false;
                        match of {
                            Whose::Tab(tab) => self.set_icon(*tab, id),
                            Whose::Group(g) => self.set_group_icon(g, id),
                        }
                    }
                }
                Dialog::Disconnect(name) => {
                    ui.heading(tr("Disconnettere con un comando in corso?"));
                    ui.label(tr("Il comando si interrompe a metà sulle macchine che non hanno finito, a meno che non giri in tmux o screen."));
                    ui.horizontal(|ui| {
                        if duck::danger(ui, p, tr("Disconnetti")).clicked() {
                            keep = false;
                            self.disconnect_group(name);
                        }
                        if duck::soft(ui, tr("Annulla")).clicked() {
                            keep = false;
                        }
                    });
                }
                Dialog::NewGroup { tab, name, focus } => {
                    ui.heading(tr("Gruppo della sessione"));
                    duck::caption(ui, p, tr("Nome, nuovo o esistente. Per renderlo permanente scrivilo anche nella connessione salvata."));
                    let r = ui.add(TextEdit::singleline(name).hint_text(tr("Switch di accesso")).desired_width(f32::INFINITY));
                    if std::mem::take(focus) {
                        r.request_focus();
                    }
                    let enter = r.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter));
                    ui.horizontal(|ui| {
                        if (duck::primary(ui, p, tr("Aggiungi")).clicked() || enter) && !name.trim().is_empty() {
                            keep = false;
                            if let Some(Page::Term(t)) = self.tabs.iter_mut().find(|t| t.id == *tab).map(|t| &mut t.page) {
                                t.group = name.trim().into();
                            }
                        }
                        if duck::soft(ui, tr("Annulla")).clicked() {
                            keep = false;
                        }
                    });
                }
                Dialog::Update { version, admin } => {
                    ui.heading(tf!("DuckTerm {} è pronto", version));
                    let open = self.tabs.iter().filter(|t| matches!(&t.page, Page::Term(x) if x.s.shared.status() == Status::Open)).count();
                    if open > 0 {
                        ui.label(tf!("Riavviando si chiudono le sessioni aperte ({}), con ciò che sta girando.", open));
                    }
                    duck::caption(ui, p, if *admin { tr("È un pacchetto di sistema: chiederà la password di amministratore.") } else { tr("Se aspetti, si installa da solo quando chiudi DuckTerm.") });
                    ui.horizontal(|ui| {
                        if duck::primary(ui, p, tr("Riavvia ora")).clicked() {
                            keep = false;
                            // La password si chiede con la finestra ancora aperta: annullando non si perde nulla.
                            let ok = match self.updater.state() {
                                State::Ready(_, How::Deb, next) => match update::apply(&How::Deb, &next) {
                                    Ok(()) => {
                                        self.updater.failed(String::new());
                                        update::restart(&How::Deb);
                                        true
                                    }
                                    Err(e) => {
                                        self.info(tr("Aggiornamento non installato"), e);
                                        false
                                    }
                                },
                                _ => {
                                    self.restart = true;
                                    true
                                }
                            };
                            if ok {
                                ctx.send_viewport_cmd(ViewportCommand::Close);
                            }
                        }
                        if duck::soft(ui, tr("Più tardi")).clicked() {
                            keep = false;
                        }
                    });
                }
                Dialog::Info(title, text) => {
                    ui.heading(title.as_str());
                    ui.label(text.as_str());
                    if duck::primary(ui, p, tr("Va bene")).clicked() || ui.input(|i| i.key_pressed(Key::Enter)) {
                        keep = false;
                    }
                }
            }
        });
        if keep && !r.should_close() {
            // Un'azione può aver aperto un dialogo nuovo: quello ha la precedenza.
            self.dialog.get_or_insert(d);
        } else {
            self.grab = true;
        }
    }

    // ---- scorciatoie ----

    fn shortcuts(&mut self, ctx: &Context) {
        let cmd = if cfg!(target_os = "macos") { Modifiers::MAC_CMD } else { Modifiers::CTRL | Modifiers::SHIFT };
        let zoom = if cfg!(target_os = "macos") { Modifiers::MAC_CMD } else { Modifiers::CTRL };
        // Una sola passata: `Tab` e i caratteri vanno tolti prima che li veda egui.
        let mut hit = vec![];
        ctx.input_mut(|i| {
            i.events.retain(|e| {
                let Event::Key { key, pressed: true, modifiers: m, .. } = e else { return true };
                let is = |want: Modifiers| m.matches_exact(want);
                let act = match key {
                    Key::T if is(cmd) => 1,
                    Key::W if is(cmd) => 2,
                    Key::F if is(cmd) => 3,
                    Key::Tab if is(Modifiers::CTRL) => 4,
                    Key::Tab if is(Modifiers::CTRL | Modifiers::SHIFT) => 5,
                    Key::Plus | Key::Equals if m.matches_logically(zoom) => 6,
                    Key::Minus if is(zoom) => 7,
                    Key::Num0 if is(zoom) => 8,
                    _ => return true,
                };
                hit.push(act);
                false
            })
        });
        for h in hit {
            let (n, w) = (self.wins.len(), self.win());
            match h {
                1 => self.connect_tab(Kind::Ssh),
                2 if self.preferring => self.prefer(false),
                2 => self.close(self.active),
                3 if self.preferring => self.prefs.search(),
                3 => self.start_find(),
                4 => self.go_win((w + 1) % n),
                5 => self.go_win((w + n - 1) % n),
                h => {
                    self.set.font_size = match h {
                        6 => (self.set.font_size + 1.0).min(40.0),
                        7 => (self.set.font_size - 1.0).max(7.0),
                        _ => Settings::default().font_size,
                    };
                    self.save_settings();
                }
            }
        }
    }
}

fn dialog_width(ui: &Ui) -> f32 {
    (ui.ctx().content_rect().width() - 60.0).clamp(240.0, 440.0)
}

fn answer(tx: oneshot::Sender<Option<Vec<String>>>, v: Option<Vec<String>>) {
    let _ = tx.send(v);
}

/// `Some(true)` confermato, `Some(false)` annullato.
fn two_passwords(ui: &mut Ui, p: &Palette, a: &mut String, b: &mut String, focus: &mut bool, ok: &str) -> Option<bool> {
    duck::caption(ui, p, tr("Password"));
    let r = ui.add(TextEdit::singleline(a).password(true).desired_width(f32::INFINITY));
    if std::mem::take(focus) {
        r.request_focus();
    }
    duck::caption(ui, p, tr("Ripetila"));
    let r = ui.add(TextEdit::singleline(b).password(true).desired_width(f32::INFINITY));
    let enter = r.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter));
    let problem = if a.chars().count() < 8 {
        Some(tr("Almeno 8 caratteri; una frase di quattro parole è meglio"))
    } else if a != b {
        Some(tr("Le due password non coincidono"))
    } else {
        None
    };
    duck::caption(ui, p, problem.unwrap_or(" "));
    let mut out = None;
    ui.horizontal(|ui| {
        let r = ui.add_enabled_ui(problem.is_none(), |ui| duck::primary(ui, p, ok)).inner;
        if problem.is_none() && (r.clicked() || enter) {
            out = Some(true);
        }
        if duck::soft(ui, tr("Annulla")).clicked() {
            out = Some(false);
        }
    });
    out
}

/// I tasti che le tastiere dei telefoni non hanno.
#[cfg(target_os = "android")]
fn touch_keys(ui: &mut Ui, t: &mut Term, p: &Palette) {
    ScrollArea::horizontal().scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::AlwaysHidden).show(ui, |ui| {
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 4.0;
            let key = |ui: &mut Ui, text: &str, on: bool| {
                let b = Button::new(text).min_size(vec2(42.0, 38.0));
                ui.add(if on { b.fill(p.chosen) } else { b }).clicked()
            };
            if key(ui, "⌨", false) {
                crate::android::show_keyboard();
            }
            if key(ui, "Ctrl", t.v.sticky_ctrl) {
                t.v.sticky_ctrl = !t.v.sticky_ctrl;
            }
            let mode = *t.s.screen.lock().mode();
            for (l, k) in [
                ("Esc", Key::Escape), ("Tab", Key::Tab), ("↑", Key::ArrowUp), ("↓", Key::ArrowDown), ("←", Key::ArrowLeft), ("→", Key::ArrowRight),
            ] {
                if key(ui, l, false)
                    && let Some(b) = keys::encode(k, Modifiers::NONE, mode, false)
                {
                    t.v.type_bytes(&t.s, b);
                }
            }
            for l in ["|", "/", "-", "~"] {
                if key(ui, l, false) {
                    t.v.type_bytes(&t.s, l.into());
                }
            }
            if key(ui, tr("Seleziona"), t.v.touch_select) {
                t.v.touch_select = !t.v.touch_select;
            }
            for (l, k) in [("Home", Key::Home), (tr("Fine"), Key::End), (tr("Pag↑"), Key::PageUp), (tr("Pag↓"), Key::PageDown)] {
                if key(ui, l, false)
                    && let Some(b) = keys::encode(k, Modifiers::NONE, mode, false)
                {
                    t.v.type_bytes(&t.s, b);
                }
            }
        });
    });
}

impl eframe::App for App {
    fn clear_color(&self, v: &egui::Visuals) -> [f32; 4] {
        v.panel_fill.gamma_multiply(duck::cover()).to_normalized_gamma_f32()
    }

    /// Ctrl+C in un terminale è un segnale, in un campo di testo è una copia: decide chi ha
    /// la tastiera, prima che egui veda gli eventi.
    fn raw_input_hook(&mut self, ctx: &Context, raw: &mut egui::RawInput) {
        frame::grab_edges(ctx, raw);
        let in_term = matches!(self.tabs.get(self.active), Some(Tab { id, page: Page::Term(_) }) if ctx.memory(|m| m.has_focus(view::focus_id(*id))));
        let mac = cfg!(target_os = "macos");
        let mut paste = false;
        raw.events.retain_mut(|e| {
            let Event::Key { key, pressed: true, modifiers: m, .. } = e else { return true };
            let shift_insert = *key == Key::Insert && m.matches_exact(Modifiers::SHIFT);
            let cmd = if mac {
                m.mac_cmd && !m.shift
            } else if in_term {
                m.ctrl && m.shift && !m.alt
            } else {
                m.ctrl && !m.alt
            };
            match key {
                Key::V if cmd => paste = true,
                Key::Insert if shift_insert => paste = true,
                Key::C if cmd => *e = Event::Copy,
                Key::X if cmd && !in_term => *e = Event::Cut,
                _ => return true,
            }
            !matches!(e, Event::Key { .. })
        });
        if paste {
            #[cfg(target_os = "android")]
            if let Some(t) = crate::android::clipboard() {
                raw.events.push(Event::Paste(t));
                return;
            }
            ctx.send_viewport_cmd(ViewportCommand::RequestPaste);
            ctx.request_repaint();
        }
    }

    fn persist_egui_memory(&self) -> bool {
        false
    }

    fn on_exit(&mut self, _: Option<&eframe::glow::Context>) {
        self.save_history();
        if let State::Ready(_, how, next) = self.updater.state() {
            // Il pacchetto di sistema chiede una password: solo se lo si è chiesto.
            if (self.restart || how != How::Deb) && update::apply(&how, &next).is_ok() && self.restart {
                update::restart(&how);
            }
        }
    }

    fn ui(&mut self, ui: &mut Ui, frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        // I tre pulsanti di macOS, in mezzo alla nostra barra; altrove non fa nulla.
        frame.set_traffic_lights_position(&ctx, egui::Rangef::new(0.0, duck::BAR), 12.0);
        let p = duck::window_palette(ui.visuals().dark_mode);
        self.poll_safe();
        self.shortcuts(&ctx);
        for t in &mut self.tabs {
            if let Page::Group(g) = &mut t.page
                && g.busy()
            {
                g.poll();
                ctx.request_repaint_after(Duration::from_millis(80));
            }
        }

        #[cfg(target_os = "android")]
        {
            let (top, bottom) = crate::android::insets(ctx.content_rect().height(), ctx.pixels_per_point());
            let f = Frame::new().fill(p.solid);
            Panel::top("stato").exact_size(top).frame(f).show_separator_line(false).show(ui, |_| {});
            Panel::bottom("tastiera").exact_size(bottom).frame(f).show_separator_line(false).show(ui, |_| {});
        }
        // La barra resta piena anche con la finestra trasparente.
        let bar = Frame::new().fill(p.solid).inner_margin(Margin::ZERO);
        Panel::top("barra").exact_size(duck::BAR).frame(bar).show_separator_line(false).show(ui, |ui| self.top_bar(ui, &p));
        // Un po' d'aria fra la barra e quello che c'è sotto.
        let body = Frame::new().fill(p.bg_content).inner_margin(Margin { top: 3, ..Margin::ZERO });
        CentralPanel::default().frame(body).show(ui, |ui| if self.preferring { self.settings_page(ui, &p) } else { self.panes(ui, &p) });
        self.drag_step(&ctx, &p);
        // Una domanda della sessione che sta sotto aspetta che si esca dalle impostazioni.
        if !self.preferring {
            self.ask(&ctx, &p);
        }
        self.dialogs(&ctx, &p);
        self.motion.finish(&ctx);
        #[cfg(target_os = "android")]
        ctx.output(|o| {
            for c in &o.commands {
                if let egui::OutputCommand::CopyText(t) = c {
                    crate::android::set_clipboard(t);
                }
            }
        });
        // Aprire una scheda dentro il disegno: serve un altro fotogramma per darle la tastiera.
        if self.grab {
            ctx.request_repaint();
        }
        // Una shell chiusa con `exit` porta via la sua scheda, come fa PuTTY.
        let finished = self.tabs.iter().position(|t| match &t.page {
            Page::Term(t) => !t.parked && t.s.shared.status() == Status::Closed(None) && matches!(t.s.profile.kind, Kind::Local | Kind::Ssh),
            _ => false,
        });
        if let Some(i) = finished {
            self.close(i);
        }
        if self.hist.dirty && matches!(self.safe, Safe::Open(_)) {
            const REST: Duration = Duration::from_secs(20);
            let since = self.unsaved.get_or_insert_with(Instant::now).elapsed();
            match REST.checked_sub(since) {
                Some(left) if !left.is_zero() => ctx.request_repaint_after(left),
                _ => self.save_history(),
            }
        }
        if matches!(self.safe, Safe::Working(_)) {
            ctx.request_repaint_after(Duration::from_millis(100));
        }

        if self.set.update {
            self.updater.tick(&ctx);
        }
        frame::edge_cursor(&ctx);
        self.sounds();

        let title = match self.tabs.get(self.active).map(|t| &t.page) {
            Some(Page::Term(t)) => format!("{} — DuckTerm", t.s.shared.title().unwrap_or_else(|| t.s.profile.title())),
            Some(Page::Group(g)) if !g.name.is_empty() => format!("{} — DuckTerm", g.name),
            _ => "DuckTerm".into(),
        };
        if title != self.title {
            ctx.send_viewport_cmd(ViewportCommand::Title(title.clone()));
            self.title = title;
        }
    }
}
