//! L'applicazione: barra dei menu, schede, finestra di connessione, dialoghi.

use crate::lang::tr;
use crate::tf;
use std::sync::mpsc;
use std::time::{Duration, Instant};

use eframe::egui::{
    self, Align, CentralPanel, Context, Event, Frame, Id, Key, Layout, Margin, Modifiers, Panel, RichText, ScrollArea,
    Sense, ThemePreference, Ui, ViewportCommand, vec2,
};
use tokio::sync::oneshot;

use crate::duck::{self, Palette};
use crate::form::Form;
use crate::glyphs;
use crate::group::{self, Group, Member};
use crate::history::{self, History};
use crate::keep::{self, Keeper};
use crate::keys;
use crate::motion::Motion;
use crate::probe::Probe;
use crate::model::{Kind, Profile, Settings, ThemeChoice};
use crate::session::{Session, local};
use crate::sound::{self, Sound};
use crate::stay::{self, Stay};
use crate::term::{Ask, Status};
use crate::update::{self, How, State, Updater};
use crate::vault::{self, Vault};
use crate::view::{self, Out, View};
use crate::{schemes, store};
#[cfg(not(handheld))]
use crate::import;

pub enum Safe {
    None,
    Locked,
    /// Argon2id lavora mezzo secondo: sta su un altro thread e l'interfaccia non si ferma.
    Working(mpsc::Receiver<Result<Vault, vault::Error>>),
    Open(Box<Vault>),
}

fn privacy_notice() -> &'static str {
    tr("DuckTerm può salvare il testo delle console in chiaro senza cassaforte. Attiva Sessione privata prima di aprire schede o gruppi per escludere testo, cronologia e registrazione. La shell può conservare la propria cronologia.")
}

/// L'indicatore nella barra. Le due cose vanno distinte: con la sola scelta per le prossime, la
/// sessione che si ha davanti si salva ancora.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Privacy {
    /// Un cerchio.
    Off,
    /// Lo scudo vuoto: private le prossime, non questa.
    Next,
    /// Lo scudo pieno.
    On,
}

impl Privacy {
    fn of(active: bool, next: bool) -> Self {
        match (active, next) {
            (true, _) => Privacy::On,
            (false, true) => Privacy::Next,
            _ => Privacy::Off,
        }
    }

    fn paint(self, ui: &Ui, p: &Palette, c: egui::Pos2) {
        if self == Privacy::Off {
            ui.painter().circle_filled(c, 5.5, p.label);
            return;
        }
        // Alto quanto l'ingranaggio accanto. Una punta pesa meno delle spalle: a riquadri pari sembrerebbe
        // più in alto, così scende di quel poco che rimette il peso sulla stessa riga.
        let half = [(0.0, -5.4), (4.8, -3.9), (4.8, 1.1), (3.2, 4.1), (0.0, 6.2)];
        let left = half[1..4].iter().rev().map(|(x, y)| (-x, *y));
        let edge = half.iter().copied().chain(left).map(|(x, y)| c + vec2(x, y)).collect();
        let fill = if self == Privacy::On { p.accent } else { egui::Color32::TRANSPARENT };
        ui.painter().add(egui::Shape::convex_polygon(edge, fill, egui::Stroke::new(1.4_f32, p.accent)));
    }
}

mod done;
mod explorer;
mod files;
pub(crate) mod frame;
mod links;
mod memory;
mod pack;
mod panes;
#[cfg(windows)]
pub(crate) use panes::cross;
pub(crate) mod pics;
mod settings;
mod start;
mod teams;
use panes::{Drag, Thing, Win, Zones};
use pics::Art;

enum Page {
    /// Le aperture rapide: la pagina dietro al `+`.
    Start,
    Term(Box<Term>),
    Group(Box<Group>),
}

struct Term {
    private: bool,
    s: Session,
    v: View,
    ask: Option<(Ask, Vec<String>, bool)>,
    group: String,
    /// Il gruppo di cui dirige gli altri agenti: vale solo finché ci resta.
    leads: Option<String>,
    /// I salti attraversati: a cassaforte chiusa non si potrebbero ritrovare.
    chain: Vec<Profile>,
    /// Scollegata di proposito: la scheda resta, pronta per essere ricollegata.
    parked: bool,
    files: explorer::Drawer,
    links: links::Links,
    back: Back,
    /// Dove si ricorda il suo testo, e da quando è scritto.
    log: Option<keep::Log>,
    kept: Instant,
    /// Si è scritto `clear`: quando togliere ciò che c'era prima.
    wipe: Option<memory::Wipe>,
}

/// Il ritorno da soli di una connessione caduta.
#[derive(Default)]
struct Back {
    /// Da quando è aperta; resta finché non si decide cosa fare della caduta.
    open: Option<Instant>,
    /// È già stata collegata: chi non ha mai risposto non si insegue.
    was: bool,
    tries: usize,
    next: Option<Instant>,
}

impl Back {
    const WAITS: [u64; 12] = [2, 5, 10, 20, 30, 60, 60, 60, 60, 60, 60, 60];
    /// Restata su almeno tanto, la caduta dopo si conta da capo.
    const STEADY: Duration = Duration::from_secs(60);
}

impl Tab {
    fn restorable(&self) -> bool {
        matches!(&self.page, Page::Group(_)) || matches!(&self.page, Page::Term(t) if !t.private)
    }
}

struct Tab {
    id: u64,
    page: Page,
    /// Un comando è finito mentre si guardava altro.
    done: Option<done::Done>,
}

/// Di chi è l'icona che si sta scegliendo.
enum Whose {
    Tab(u64),
    Group(String),
    /// La connessione che si sta scrivendo.
    Form,
}

enum Dialog {
    /// Creazione della cassaforte; se c'è un profilo, lo salva appena è pronta.
    Create { a: String, b: String, then: Option<Profile>, focus: bool },
    ChangePassword { a: String, b: String, focus: bool },
    Paste { tab: u64, text: String },
    Delete(String),
    Broadcast { tab: u64, command: String, targets: Vec<group::Target>, mute: bool },
    Disconnect(String),
    Icon { of: Whose, filter: String, focus: bool },
    NewGroup { tab: u64, name: String, focus: bool },
    /// Sciogliere un gruppo: le sue connessioni restano.
    DropGroup(String),
    Export(pack::Export),
    Import(pack::Import),
    /// Le chiavi degli agenti: le variabili note, poi le altre, una per riga.
    Keys { known: Vec<(&'static str, String)>, more: String },
    /// Un avviso; importando, anche quante connessioni sono arrivate, sostituite e lasciate.
    Info { art: Art, title: String, text: String, counts: Option<[usize; 3]> },
    Update { version: String, admin: bool },
    /// Chiudere una scheda (il suo numero), o tutto: quante sessioni e quante copie si fermano.
    Close { target: Closing, live: usize, copies: usize, active: bool },
    /// Togliere dei file dalla macchina di quella scheda.
    Remove { at: crate::files::Browser, dir: String, entries: Vec<crate::files::Entry>, forever: bool },
}

enum Closing {
    Pane(u64),
    Window(u64),
    App,
}

pub struct App {
    set: Settings,
    safe: Safe,
    unlock: String,
    unlock_error: Option<String>,
    /// Le impostazioni stanno sopra alle schede, e non ne occupano una.
    preferring: bool,
    prefs: settings::Prefs,
    /// La connessione mostrata nelle impostazioni.
    form: Form,
    teams: teams::Teams,
    /// Importato quando non c'era ancora una cassaforte: entra appena è pronta.
    unpacked: Option<(crate::bundle::Open, bool, Option<Settings>)>,
    /// Le prove in corso e finite, e quelle che aspettano il loro turno.
    probes: std::collections::HashMap<String, Probe>,
    queue: std::collections::VecDeque<Profile>,
    /// Il filtro delle aperture rapide.
    quick: String,
    /// Le schede non ci stanno tutte: il `+` si aggancia alle impostazioni.
    crowded: bool,
    /// Le connessioni chiuse mentre il loro gruppo è aperto, per riprenderle.
    closed: Vec<Profile>,
    motion: Motion,
    pending_save: Option<Profile>,
    hist: History,
    screen_locked: bool,
    /// Da quando la storia ha comandi non ancora scritti.
    unsaved: Option<Instant>,
    /// Preferenze cambiate e non ancora scritte.
    settle: bool,
    /// Ogni sessione, gruppo o modulo aperto, ovunque sia mostrato.
    tabs: Vec<Tab>,
    active: usize,
    /// La scheda da cui si è premuto `+`: Esc ci torna.
    back: Option<u64>,
    /// Le schede in alto, nell'ordine in cui si vedono.
    wins: Vec<Win>,
    drag: Option<Drag>,
    /// I file di una macchina che si stanno portando altrove.
    cargo: Option<files::Load>,
    /// I file copiati o tagliati nell'esplora file.
    clip: Option<files::Clip>,
    /// Ciò che è successo dopo una presa, da vedere al prossimo fotogramma.
    late: Vec<Event>,
    /// L'ultima volta che si è mosso il mouse o premuto un tasto.
    awake: Instant,
    /// Lasciato su un'altra macchina: dove, cosa, e per dove; si sceglie se spostarlo o copiarlo.
    choice: Option<(egui::Pos2, files::Load, files::Haven)>,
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
    /// Si è già detto di sì alla chiusura.
    leaving: bool,
    /// Uscendo, riaprirsi con la versione nuova.
    restart: bool,
    /// Le schede e i testi da una volta all'altra; non c'è se un'altra finestra lo fa già.
    keep: Option<Keeper>,
    /// Le schede di prima aspettano la password; quante sono connessioni.
    waiting: Option<usize>,
    /// Le schede com'erano, e da quando sono cambiate.
    look: (String, Option<Instant>),
}

/// Ciò che c'era al fotogramma prima: dalle differenze nascono i suoni.
#[derive(Default)]
struct Heard {
    tabs: Vec<u64>,
    open: Vec<u64>,
    last: Option<Instant>,
    /// Le schede ritrovate all'avvio non suonano.
    begun: bool,
}

/// Cosa chiede la finestra di connessione.
pub enum Want {
    /// L'impronta chiesta da quella prova: sì o no.
    Trust(String, bool),
    Open(Profile),
    Save(Profile),
    Delete(String),
    OpenGroup(String),
    /// Scegliere l'icona della connessione che si sta scrivendo.
    Icon,
    GroupIcon(String),
    /// Creare un gruppo, e tornare al modulo con quello scelto.
    NewGroup,
    /// Provarla, e sotto quale nome tenere l'esito.
    Test(Profile, String),
    TestAll,
    /// Accenderla o spegnerla.
    Switch(String),
    /// Aprire o chiudere un gruppo dell'elenco.
    Fold(String),
    /// Presa dall'elenco per trascinarla altrove.
    Drag(String),
}

pub(crate) fn icon() -> egui::IconData {
    // Su macOS vale quella dell'app, con i margini che vuole il Dock: una vuota non la sostituisce.
    if cfg!(target_os = "macos") {
        return egui::IconData::default();
    }
    eframe::icon_data::from_png_bytes(include_bytes!("../assets/linux/256.png")).expect("icona valida")
}

pub fn options() -> eframe::NativeOptions {
    eframe::NativeOptions {
        viewport: frame::undecorated(
            egui::ViewportBuilder::default()
                .with_title("DuckTerm")
                // Va deciso alla creazione; finché non serve, `frame::glass` la dichiara piena.
                .with_transparent(cfg!(not(handheld)))
                .with_app_id("duckterm")
                .with_icon(icon())
                .with_inner_size([980.0, 660.0])
                .with_min_inner_size([360.0, 320.0]),
        ),
        // Dimensioni, posizione e se era ingrandita: eframe le salva qui e le riprende all'avvio.
        persist_window: true,
        persistence_path: (!cfg!(handheld)).then(|| store::dir().join("window.ron")),
        // Si disegna solo quando cambia qualcosa: aspettare il vsync aggiungerebbe soltanto
        // fino a un fotogramma di ritardo fra il tasto e la lettera.
        #[cfg(target_os = "ios")]
        wgpu_options: crate::handset::graphics(),
        #[cfg(not(target_os = "ios"))]
        glow_options: eframe::egui_glow::GlowConfiguration { vsync: false, ..Default::default() },
        clipboard_shortcuts: false,
        ..Default::default()
    }
}

/// Quello che si sceglie dal tasto destro o dalle impostazioni.
#[derive(Clone)]
enum Deed {
    Open(Profile),
    /// Ricollega o apre ciò che manca del gruppo.
    Gather(String),
    Disconnect(String),
    Common(String),
    /// Una connessione in un gruppo che non è il suo, finché la sua scheda è aperta.
    Lend(String, Profile),
    /// Riapre una sessione chiusa, nella sua scheda.
    Again(u64),
    Stop(u64),
    Edit(u64, Edit),
    /// Apre o chiude il cassetto dei file.
    Files(u64),
    /// Apre o chiude il pannello dei tunnel.
    Tunnels(u64),
    /// Toglie all'agente di quella scheda ciò che gli si era permesso.
    Revoke(u64),
    /// Fa di quell'agente l'orchestratore del suo gruppo, o smette.
    Lead(u64),
    /// Comincia o smette di scrivere la sessione in un file.
    Record(u64),
    /// Mette nel modulo una connessione aperta e mai salvata.
    Keep(Profile),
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
        let clip = if cfg!(target_os = "macos") { "⌘" } else { "Ctrl+" };
        [
            (Edit::Copy, tr("Copia"), format!("{clip}C")),
            (Edit::Paste, tr("Incolla"), format!("{clip}V")),
            (Edit::All, tr("Seleziona tutto"), String::new()),
            (Edit::Find, tr("Cerca…"), format!("{cmd}F")),
            (Edit::Clear, tr("Svuota lo storico"), String::new()),
        ]
    }
}

/// Come si chiamano nella cassaforte le protezioni dagli agenti.
const SAFE_MODE: &str = "safe_mode";
const AGENT_RISK: &str = "agent_risk";

impl App {
    pub fn new(cc: &eframe::CreationContext<'_>, open: Option<Profile>) -> Self {
        duck::install(&cc.egui_ctx);
        let set = store::load_settings();
        crate::lang::set(&set.language);
        crate::opened::sweep();
        duck::set_glass(set.transparency);
        frame::glass(&cc.egui_ctx);
        let logo = Self::logos(&cc.egui_ctx, set.accent);
        let safe = if Vault::exists(store::dir()) { Safe::Locked } else { Safe::None };
        let mut app = Self::empty(set, safe, logo, frame::Win::new(cc), Keeper::new());
        app.apply_theme(&cc.egui_ctx);
        if duck::PHONE {
            cc.egui_ctx.set_zoom_factor(1.1);
            #[cfg(handheld)]
            crate::handset::watch_insets(cc.egui_ctx.clone());
        }
        let sources = store::dir().join("suggestions.json");
        if let Some(s) = std::fs::read(&sources).ok().and_then(|b| serde_json::from_slice(&b).ok()) {
            app.hist.sources = s;
        } else {
            app.tell(Art::Private, tr("Sessione privata"), privacy_notice());
            app.save_sources();
        }
        if app.hist.sources.local {
            app.hist.read_shells();
        }
        if app.set.stay != Stay::No && matches!(app.safe, Safe::Locked) {
            let how = app.set.stay;
            app.work(&cc.egui_ctx, move || Vault::reopen(store::dir(), &stay::take(store::dir(), how).ok_or(vault::Error::Shut)?));
        }
        app.wake_up(&cc.egui_ctx);
        // Da sola non si apre nessuna shell: tornano quelle di prima, o si sceglie dalla pagina.
        if let Some(p) = &open {
            app.open(&cc.egui_ctx, p.clone(), None);
        }
        if app.tabs.is_empty() {
            app.start_tab();
        }
        app
    }

    fn empty(set: crate::model::Settings, safe: Safe, logo: [egui::TextureHandle; 2], frame: frame::Win, keep: Option<Keeper>) -> Self {
        App {
            set,
            safe,
            unlock: String::new(),
            unlock_error: None,
            preferring: false,
            prefs: settings::Prefs::default(),
            form: Form::new(Profile::default()),
            teams: Default::default(),
            unpacked: None,
            probes: Default::default(),
            queue: Default::default(),
            quick: String::new(),
            crowded: false,
            closed: vec![],
            motion: Motion::default(),
            pending_save: None,
            hist: History::default(),
            screen_locked: false,
            unsaved: None,
            settle: false,
            tabs: vec![],
            active: 0,
            wins: vec![],
            drag: None,
            cargo: None,
            clip: None,
            late: vec![],
            awake: Instant::now(),
            choice: None,
            zones: Zones::default(),
            loose_icons: Default::default(),
            dwell: None,
            next: 0,
            dialog: None,
            grab: true,
            logo,
            title: String::new(),
            heard: Heard::default(),
            updater: Updater::new(),
            frame,
            leaving: false,
            restart: false,
            keep,
            waiting: None,
            look: Default::default(),
            back: None,
        }
    }

    fn logos(ctx: &Context, accent: u8) -> [egui::TextureHandle; 2] {
        duck::set_accent(ctx, accent);
        let opt = egui::TextureOptions { mipmap_mode: Some(egui::TextureFilter::Linear), ..egui::TextureOptions::LINEAR };
        [
            ctx.load_texture("logo-nero", duck::artwork(include_bytes!("../assets/duck-black.png"), accent), opt),
            ctx.load_texture("logo-bianco", duck::artwork(include_bytes!("../assets/duck-white.png"), accent), opt),
        ]
    }

    fn apply_theme(&self, ctx: &Context) {
        ctx.set_theme(match self.set.theme {
            ThemeChoice::System => ThemePreference::System,
            ThemeChoice::Light => ThemePreference::Light,
            ThemeChoice::Dark => ThemePreference::Dark,
        });
    }

    fn info(&mut self, title: &str, text: impl Into<String>) {
        self.tell(Art::Warn, title, text);
    }

    /// Un avviso con la figura di ciò di cui parla.
    fn tell(&mut self, art: Art, title: &str, text: impl Into<String>) {
        self.dialog = Some(Dialog::Info { art, title: title.into(), text: text.into(), counts: None });
    }

    /// Spegne o riaccende una protezione dagli agenti. Per spegnerla serve la cassaforte aperta: è lì che
    /// resta scritto che l'ha deciso chi la usa.
    fn ease(&mut self, what: &'static str, on: bool) {
        if !on {
            if !matches!(self.safe, Safe::Open(_)) {
                return self.tell(Art::Vault, tr("Cassaforte chiusa"), tr("Questa protezione si spegne solo a cassaforte aperta."));
            }
            self.amend(|v| {
                v.eased.insert(what.into());
            });
            if !matches!(&self.safe, Safe::Open(v) if v.data.eased.contains(what)) {
                return;
            }
        }
        *Self::guard(&mut self.set, what) = on;
        self.save_settings();
    }

    fn guard<'a>(set: &'a mut Settings, what: &str) -> &'a mut bool {
        if what == SAFE_MODE { &mut set.safe_mode } else { &mut set.warn_risky_agents }
    }

    /// Le protezioni spente nel file ma non da qui, e quelle riaccese di cui resta la vecchia conferma.
    fn unconfirmed(set: &mut Settings, eased: &std::collections::BTreeSet<String>) -> (Vec<&'static str>, Vec<&'static str>) {
        let (mut back, mut stale) = (vec![], vec![]);
        for what in [SAFE_MODE, AGENT_RISK] {
            match (*Self::guard(set, what), eased.contains(what)) {
                (false, false) => back.push(what),
                (true, true) => stale.push(what),
                _ => {}
            }
        }
        (back, stale)
    }

    /// Prima di dire agli agenti cosa possono fare: a cassaforte aperta decide lei, non il file.
    fn check_guards(&mut self) {
        let Safe::Open(v) = &mut self.safe else { return };
        let (back, stale) = Self::unconfirmed(&mut self.set, &v.data.eased);
        if !stale.is_empty() {
            v.data.eased.retain(|x| !stale.contains(&x.as_str()));
            // Se il disco non risponde ci pensa il prossimo salvataggio: qui si passa a ogni fotogramma.
            let _ = v.save();
        }
        if !back.is_empty() {
            for what in back {
                *Self::guard(&mut self.set, what) = true;
            }
            self.save_settings();
            self.tell(Art::Guard, tr("Protezione dagli agenti riaccesa"), tr("Nelle preferenze era spenta, ma non risulta spenta da te in questa cassaforte: può averla cambiata un altro programma, o una versione precedente. Se la vuoi spenta, spegnila di nuovo in Impostazioni › Permessi."));
        }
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
        self.tabs.push(Tab { id, page, done: None });
        self.wins.push(Win::one(id));
        self.go(self.tabs.len() - 1);
    }

    /// Una pagina sola, dietro al `+`: se c'è già si torna lì.
    fn start_tab(&mut self) {
        if let Some(t) = self.tabs.get(self.active).filter(|t| !matches!(t.page, Page::Start)) {
            self.back = Some(t.id);
        }
        match self.wins.iter().position(|w| self.blank(w)) {
            Some(w) => {
                // In fondo, accanto al `+` che la apre: ciò che ci si sceglie nasce lì.
                let x = self.wins.remove(w);
                self.wins.push(x);
                self.go_win(self.wins.len() - 1);
            }
            None => self.push(Page::Start),
        }
    }

    /// `at`: la scheda da trasformare in terminale; altrimenti se ne apre una nuova.
    fn open(&mut self, ctx: &Context, p: Profile, at: Option<usize>) {
        self.open_as(ctx, p, at, None);
    }

    /// Il ripristino automatico richiede il consenso del profilo locale salvato.
    fn allow_restore(p: &Profile, saved: &[Profile]) -> bool {
        p.kind == Kind::Local && p.startup.enabled && p.startup.restore && !p.name.is_empty()
            && saved.iter().any(|q| q.kind == Kind::Local && q.name == p.name && !q.off && q.startup == p.startup
                && q.cwd == p.cwd && (q.command.trim().is_empty() || q.command == p.command))
    }

    /// Una nuova scheda nasce privata se il default lo dice, se la scheda attiva
    /// è privata, o se il suo gruppo lo è. Un riavvio (`old`) riusa la scheda
    /// com'è e non cambia la modalità.
    fn opens_private(private_new: bool, old: bool, at: Option<usize>, tabs: &[Tab], p: &Profile) -> bool {
        !old && (private_new
            || at.is_some_and(|i| matches!(&tabs[i].page, Page::Term(t) if t.private))
            || (!p.group.is_empty() && Self::private_group(tabs, &p.group)))
    }

    /// `old`: testo, scheda scollegata e consenso all’avvio della scheda precedente.
    fn open_as(&mut self, ctx: &Context, mut p: Profile, at: Option<usize>, old: Option<(String, bool, bool)>) {
        let private = Self::opens_private(self.set.private_new, old.is_some(), at, &self.tabs, &p);
        if private && let Some(Page::Term(t)) = at.map(|i| &mut self.tabs[i].page) {
            Self::make_private(t);
        }
        self.closed.retain(|x| *x != p);
        if p.kind == Kind::Local && p.command.trim().is_empty() {
            p.command.clone_from(&self.set.shell);
        }
        // Un comando scritto a mano si esegue com'è.
        p.dressed = self.set.dress && (p.command.trim().is_empty() || local::shells().iter().any(|s| s.1 == p.command));
        let known = match at.map(|i| &self.tabs[i].page) {
            Some(Page::Term(t)) if !matches!(self.safe, Safe::Open(_)) && t.s.profile.jump == p.jump => Some(t.chain.clone()),
            _ => None,
        };
        // Ciò che la connessione non dice lo dice il suo gruppo. La scheda tiene i dati della
        // connessione com'è: salvandoli non ci devono finire quelli del gruppo.
        let own = p.clone();
        let mut p = self.dressed(p);
        if old.is_some() && p.kind == Kind::Local {
            // Non usare mai il consenso di una vecchia scheda o di un profilo ormai eliminato.
            if !matches!(&self.safe, Safe::Open(v) if v.data.profiles.iter().any(|q|
                q.kind == Kind::Local && !q.off && !q.name.is_empty() && q.name == p.name
                && q.exit_script == p.exit_script && q.cwd == p.cwd && (q.command.trim().is_empty() || q.command == p.command))) {
                p.exit_script.clear();
            }
            p.startup.enabled = old.as_ref().is_some_and(|o| o.2)
                && matches!(&self.safe, Safe::Open(v) if Self::allow_restore(&own, &v.data.profiles));
        }
        let chain = match known.map_or_else(|| self.chain(&p), Ok) {
            Ok(c) => c,
            Err(e) => return self.info("Jump host", e),
        };
        // Una connessione riprende nel suo schermo, con ciò che c'era.
        if let Some(Page::Term(t)) = at.and_then(|i| self.tabs.get_mut(i)).map(|t| &mut t.page)
            && t.s.reopen(p.clone(), chain.clone())
        {
            t.s.profile = own;
            (t.ask, t.parked, t.back.next, t.chain) = (None, false, None, chain);
            self.grab = true;
            return;
        }
        let scheme = schemes::pick(&self.set.scheme, ctx.global_style().visuals.dark_mode);
        // Riaprendo, la scheda resta quella: il gruppo può essere stato scelto lì.
        let was = at.and_then(|i| match &self.tabs[i].page {
            Page::Term(t) => {
                self.retire(t);
                Some((t.group.clone(), t.log.as_ref().map(|l| l.id.clone())))
            }
            _ => None,
        });
        let (group, same) = was.unzip();
        let parked = old.as_ref().is_some_and(|o| o.1);
        let (log, text) = if private {
            (None, vec![])
        } else {
            self.recall(&own, old.map(|o| o.0).or(same.flatten()).as_deref())
        };
        let group = group.unwrap_or_else(|| own.group.clone());
        let mut s = Session::resume(ctx, p, chain.clone(), self.set.scrollback, scheme, &text, parked);
        s.profile = own;
        let page = Page::Term(Box::new(Term { private, s, v: View::default(), ask: None, group, leads: None, chain, parked, files: Default::default(), links: Default::default(), back: Back::default(), log, kept: Instant::now(), wipe: None }));
        match at {
            Some(i) => {
                self.tabs[i].page = page;
                self.grab = true;
            }
            None => self.push(page),
        }
    }

    /// La connessione con ciò che prende dal suo gruppo e dalle preferenze.
    fn dressed(&self, p: Profile) -> Profile {
        let Safe::Open(v) = &self.safe else { return Profile { clear: p.clear || self.set.clear, ..p } };
        let mut p = match v.data.teams.get(&p.group) {
            Some(t) => p.under(&t.base),
            None => p,
        };
        p.clear |= self.set.clear;
        if p.kind == Kind::Local && crate::agents::argv(&p.command).is_some() {
            for (k, x) in &v.data.keys {
                p.env += &format!("\n{k}={x}");
            }
        }
        if p.stay
            && p.cwd.trim().is_empty()
            && let Some(d) = v.data.folders.get(&p.door_name())
        {
            p.cwd.clone_from(d);
        }
        p
    }

    /// Le cartelle in cui si trovano le shell che la volta dopo devono ripartire da lì.
    fn remember_folders(&mut self) {
        let Safe::Open(v) = &self.safe else { return };
        let new: Vec<(String, String)> = self
            .tabs
            .iter()
            .filter_map(|t| {
                let Page::Term(t) = &t.page else { return None };
                if t.private { return None; }
                let (far, key) = (t.s.shared.far()?, t.s.profile.door_name());
                (v.data.folders.get(&key) != Some(&far)).then_some((key, far))
            })
            .collect();
        if !new.is_empty() {
            self.amend(|v| v.folders.extend(new));
        }
    }

    /// Cosa possono fare gli agenti in un gruppo.
    fn reach(safe: &Safe, group: &str) -> crate::model::Reach {
        match safe {
            Safe::Open(v) => v.data.teams.get(group).map(|t| t.agents).unwrap_or_default(),
            _ => crate::model::Reach::Never,
        }
    }

    /// Ciò che un agente può fare davvero adesso: a safe mode spenta non si chiede. Un divieto scelto per un
    /// gruppo resta, e a cassaforte chiusa non si passa comunque.
    fn allowed(safe: &Safe, safe_mode: bool, group: &str) -> crate::model::Reach {
        use crate::model::Reach;
        match Self::reach(safe, group) {
            Reach::Ask if !safe_mode => Reach::Full,
            x => x,
        }
    }

    /// Se in quella scheda c'è un agente: aperto da qui, o avviato a mano e già al lavoro sul gruppo.
    fn is_agent(t: &Term) -> bool {
        (t.s.profile.kind == Kind::Local && crate::agents::is_agent(&t.s.profile.command)) || crate::agents::active(&t.s.shared).is_some()
    }

    /// Un orchestratore per gruppo: due che si danno ordini a vicenda non finirebbero più.
    fn lead(tabs: &mut [Tab], tab: u64) {
        let Some((group, was)) = tabs.iter().find(|t| t.id == tab).and_then(|t| if let Page::Term(x) = &t.page { Some((x.group.clone(), x.leads.is_some())) } else { None }) else { return };
        if group.is_empty() {
            return;
        }
        for t in tabs {
            if let Page::Term(x) = &mut t.page
                && x.group == group
            {
                x.leads = (t.id == tab && !was).then(|| group.clone());
            }
        }
    }

    /// Chi ha lasciato il gruppo non lo dirige più, neppure se poi ci torna.
    fn step_down(tabs: &mut [Tab]) {
        for t in tabs {
            if let Page::Term(x) = &mut t.page
                && x.leads.as_ref().is_some_and(|g| *g != x.group)
            {
                x.leads = None;
            }
        }
    }

    /// Per ogni shell locale, le altre console del suo gruppo: SSH, Telnet, seriali, locali.
    /// Le schede degli altri agenti le vede solo l'orchestratore.
    /// La shell comune no: è di chi usa l'app, e da lì un agente parlerebbe a tutte senza chiederlo.
    fn seats(tabs: &[Tab], reach: impl Fn(&str) -> crate::model::Reach) -> Vec<crate::agents::Seat> {
        use crate::agents::{Peer, Seat};
        let mine = tabs.iter().filter_map(|t| match &t.page {
            Page::Term(x) if x.s.shared.token().is_some() => Some((t.id, x)),
            _ => None,
        });
        mine.map(|(id, x)| {
            let list = if x.group.is_empty() { vec![] } else { Self::members(tabs, &x.group) };
            let peers = list
                .into_iter()
                .filter(|m| m.tab != id && (x.leads.is_some() || !m.agent))
                .map(|m| Peer { name: m.name, kind: m.s.profile.kind.label(), agent: m.agent, shell: m.agent && !crate::agents::is_agent(&m.s.profile.command), shared: m.s.shared.clone(), screen: m.s.screen.clone() })
                .collect();
            Seat { me: x.s.shared.clone(), group: x.group.clone(), reach: reach(&x.group), agent: crate::agents::is_agent(&x.s.profile.command), leads: x.leads.is_some(), peers }
        })
        .collect()
    }

    /// Le connessioni cadute si riprovano da sole, sempre più di rado. Mai dopo un accesso rifiutato:
    /// insistere con la password sbagliata bloccherebbe l'account.
    fn revive(&mut self, ctx: &Context) {
        for i in 0..self.tabs.len() {
            let idle = self.asleep(&self.tabs[i]);
            let Page::Term(t) = &mut self.tabs[i].page else { continue };
            let now = Instant::now();
            match t.s.shared.status() {
                Status::Open => {
                    t.back.open.get_or_insert(now);
                    t.back.was = true;
                    continue;
                }
                Status::Closed(Some(_)) if t.back.was => {}
                _ => continue,
            }
            if t.back.open.take().is_some_and(|o| o.elapsed() > Back::STEADY) {
                t.back.tries = 0;
            }
            if !self.set.revive || idle || t.parked || t.s.profile.kind == Kind::Local || t.s.shared.refused() {
                t.back.next = None;
                continue;
            }
            let Some(wait) = Back::WAITS.get(t.back.tries) else { continue };
            let next = *t.back.next.get_or_insert(now + Duration::from_secs(*wait));
            if let Some(left) = next.checked_duration_since(now).filter(|d| !d.is_zero()) {
                ctx.request_repaint_after(left.min(Duration::from_millis(500)));
                continue;
            }
            t.back.tries += 1;
            let (p, grab) = (t.s.profile.clone(), self.grab);
            t.back.next = None;
            self.open(ctx, p, Some(i));
            // Chi sta scrivendo altrove non perde la tastiera.
            self.grab = grab;
        }
    }

    /// I salti da attraversare, dal primo all'ultimo. Un salto può averne a sua volta.
    fn chain(&self, p: &Profile) -> Result<Vec<Profile>, String> {
        fn expand(all: &[Profile], jump: &str, depth: usize, out: &mut Vec<Profile>) -> Result<(), String> {
            if depth > 8 {
                return Err(tr("I jump host si richiamano a vicenda").into());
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
        // Anche quelli ancora vuoti.
        let teams = if let Safe::Open(v) = &self.safe { v.data.teams.keys().cloned().collect() } else { vec![] };
        self.profiles().into_iter().map(|p| p.group).chain(open).chain(teams).filter(|g| !g.is_empty()).collect()
    }

    /// Porta alla shell comune del gruppo, creandola se non c'è. Vuoto: tutte le sessioni.
    fn group_tab(&mut self, name: &str) {
        match self.tabs.iter().position(|t| matches!(&t.page, Page::Group(g) if g.name == name)) {
            Some(i) => self.go(i),
            None => self.push(Page::Group(Box::new(Group::new(name.into())))),
        }
    }

    /// Anche un agente appena aperto o ripristinato, ancora senza token, resta un agente.
    fn common_ready(&self, name: &str) -> bool {
        self.tabs.iter().filter(|t| Self::in_group(t, name) && matches!(&t.page, Page::Term(x) if !Self::is_agent(x))).nth(1).is_some()
    }

    fn shell_id(&self, name: &str) -> Option<u64> {
        self.tabs.iter().find(|t| matches!(&t.page, Page::Group(g) if g.name == name)).map(|t| t.id)
    }

    fn focus_group(&mut self, name: &str) {
        if self.shell_id(name).is_some() || self.common_ready(name) {
            self.group_tab(name);
        } else if self.tabs.get(self.active).is_some_and(|t| Self::in_group(t, name)) {
            self.go(self.active);
        } else if let Some(i) = self.tabs.iter().position(|t| Self::in_group(t, name)) {
            self.go(i);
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
        let mut out: Vec<Profile> = if name.is_empty() { vec![] } else { self.profiles().into_iter().filter(|p| p.group == name && !p.off && !has(p)).collect() };
        for p in self.closed.iter().filter(|p| name.is_empty() || p.group == name) {
            if p.name.is_empty() || !(has(p) || out.iter().any(|x| x.name == p.name)) {
                out.push(p.clone());
            }
        }
        out
    }

    /// La sua connessione è stata spenta.
    fn asleep(&self, t: &Tab) -> bool {
        matches!((&t.page, &self.safe), (Page::Term(t), Safe::Open(v)) if v.data.profiles.iter().any(|p| p.off && p.name == t.s.profile.name))
    }

    /// Quante sessioni del gruppo sono vive e quante chiuse.
    fn group_state(&self, name: &str) -> (usize, usize) {
        let closed = |t: &&Tab| matches!(&t.page, Page::Term(t) if matches!(t.s.shared.status(), Status::Closed(_)));
        let (off, live): (Vec<_>, Vec<_>) = self.tabs.iter().filter(|t| Self::in_group(t, name)).partition(closed);
        (live.len(), off.into_iter().filter(|t| !self.asleep(t)).count())
    }

    /// Il passaggio è irreversibile: lo schermo contiene ormai anche testo privato.
    fn make_private(t: &mut Term) {
        if !t.private {
            t.private = true;
            t.log = None;
            t.s.shared.record(None);
        }
    }

    fn privatize(tabs: &mut [Tab], name: &str) {
        for tab in tabs {
            if Self::in_group(tab, name) && let Page::Term(t) = &mut tab.page {
                Self::make_private(t);
            }
        }
    }

    fn private_group(tabs: &[Tab], name: &str) -> bool {
        tabs.iter().any(|t| Self::in_group(t, name) && !t.restorable())
    }

    fn open_group(&mut self, ctx: &Context, name: &str) {
        if self.set.private_new || Self::private_group(&self.tabs, name) {
            Self::privatize(&mut self.tabs, name);
        }
        for i in 0..self.tabs.len() {
            if !Self::in_group(&self.tabs[i], name) || self.asleep(&self.tabs[i]) {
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
        let first = self.shell_id(name).is_none();
        let arrange = first || !new.is_empty();
        for p in new {
            self.open(ctx, p, None);
        }
        self.focus_group(name);
        // Su uno schermo stretto dieci riquadri non si leggono: restano le schede.
        let area = ctx.content_rect().size();
        if arrange && self.set.grid && area.x >= 700.0 && self.tabs.iter().filter(|t| Self::in_group(t, name)).nth(1).is_some() {
            self.grid(area, name);
        }
    }

    /// Con un comando in corso prima si chiede: interromperlo a metà non si può annullare.
    /// Le sessioni remote vive e le copie in corso fra queste schede.
    fn at_stake(&self, among: impl Fn(u64) -> bool) -> (usize, usize) {
        let mut n = (0, 0);
        for t in self.tabs.iter().filter(|t| among(t.id)) {
            if let Page::Term(t) = &t.page {
                n.0 += usize::from(t.s.profile.kind != Kind::Local && t.s.shared.status() == Status::Open);
                n.1 += t.s.shared.moves(|_| true).iter().filter(|m| m.end().is_none()).count();
            }
        }
        n
    }

    fn at_risk(tab: &Tab) -> bool {
        match &tab.page {
            Page::Term(t) => t.s.shared.status() == Status::Open && (t.v.job_age().is_some() || t.s.shared.claimed()),
            Page::Group(g) => g.busy(),
            Page::Start => false,
        }
    }

    fn ask_pane(&mut self, i: usize) {
        let Some(t) = self.tabs.get(i) else { return };
        let (live, copies) = self.at_stake(|id| id == t.id);
        let active = Self::at_risk(t);
        if active || copies > 0 {
            self.dialog = Some(Dialog::Close { target: Closing::Pane(t.id), live, copies, active });
        } else {
            self.close(i);
        }
    }

    fn ask_close(&mut self, w: usize) {
        let Some(win) = self.wins.get(w) else { return };
        let (live, copies) = self.at_stake(|id| win.root.has(id));
        let active = self.tabs.iter().any(|t| win.root.has(t.id) && Self::at_risk(t));
        if live > 1 || copies > 0 || active {
            self.dialog = Some(Dialog::Close { target: Closing::Window(win.id), live, copies, active });
        } else {
            self.close_win(w);
        }
    }

    /// Uscendo le schede tornano la volta dopo: si chiede solo per ciò che andrebbe perso.
    fn ask_exit(&mut self, ctx: &Context) {
        if self.leaving || cfg!(handheld) || !ctx.input(|i| i.viewport().close_requested()) {
            return;
        }
        let (live, copies) = self.at_stake(|_| true);
        let active = self.tabs.iter().any(Self::at_risk);
        if copies > 0 || active || (live > 1 && !self.set.reopen) {
            ctx.send_viewport_cmd(ViewportCommand::CancelClose);
            self.dialog = Some(Dialog::Close { target: Closing::App, live, copies, active });
        }
    }

    fn ask_disconnect(&mut self, name: &str) {
        let busy = self.tabs.iter().any(|t| matches!(&t.page, Page::Group(g) if g.busy() && (g.name == name || name.is_empty() || g.name.is_empty())));
        if busy {
            self.dialog = Some(Dialog::Disconnect(name.into()));
        } else {
            self.disconnect_group(name);
        }
    }

    fn disconnect_group(&mut self, name: &str) {
        crate::agents::revoke_group(name);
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
            v.push(Member { tab: t.id, name, s: &x.s, agent: Self::is_agent(x), asking: x.ask.as_ref().is_some_and(|a| !a.0.reply.is_closed()) || x.s.shared.has_ask() });
        }
        v
    }

    fn group_page(&mut self, ui: &mut Ui, p: &Palette, i: usize) {
        let grab = self.take_grab(i);
        // La scheda si toglie un momento: serve modificabile insieme alle altre in lettura.
        let Page::Group(mut g) = std::mem::replace(&mut self.tabs[i].page, Page::Group(Box::default())) else { return };
        let private = Self::private_group(&self.tabs, &g.name);
        if private {
            Self::privatize(&mut self.tabs, &g.name);
        }
        let unopened = self.unopened(&g.name);
        let names: Vec<String> = unopened.iter().map(Profile::title).collect();
        let scheme = schemes::pick(&self.set.scheme, ui.visuals().dark_mode);
        let id = self.tabs[i].id;
        let grid = self.gridded(id, &g.name);
        let area = ui.available_rect_before_wrap();
        let want = {
            let m = Self::members(&self.tabs, &g.name);
            let size = self.set.font_size.min(if grid { 12.0 } else { f32::MAX });
            let k = group::Look { p, scheme: &scheme, hist: &self.hist, size, tint: self.set.tint, suggest: self.set.suggest && !private, careful: self.set.warn_risky, grid };
            g.show(ui, &k, id, &m, &names, grab)
        };
        let name = g.name.clone();
        let gone = files::strips(ui, p, area.with_min_y(area.top() + 30.0), false, Self::group_strips(&self.tabs, &name));
        Self::forget_moves(&self.tabs, &gone);
        let ran = g.ran.take();
        self.tabs[i].page = Page::Group(g);
        if let Some(c) = ran {
            self.remember_group(&name, &c);
        }
        match want {
            Some(group::Ask::Grid) => self.grid(ui.ctx().content_rect().size(), &name),
            Some(group::Ask::Apart) => self.ungrid(id, &name),
            Some(group::Ask::Confirm(command, targets)) => self.dialog = Some(Dialog::Broadcast { tab: self.tabs[i].id, command, targets, mute: false }),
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
                    self.focus_group(&name);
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

    /// Aperta da chi usa l'app: sta fra le recenti. Senza un nome salvato si ritrova solo un indirizzo SSH.
    /// Chi non vuole che si ricordino i comandi non vuole nemmeno queste.
    fn used(&mut self, p: &Profile) {
        if !self.set.private_new && (p.group.is_empty() || !Self::private_group(&self.tabs, &p.group)) && self.set.suggest && p.kind != Kind::Local && (!p.name.is_empty() || p.kind == Kind::Ssh) {
            self.hist.opened(&p.title());
        }
    }

    fn remember_group(&mut self, name: &str, command: &str) {
        if self.set.suggest {
            self.hist.record(Self::private_group(&self.tabs, name), &format!("❯ {name}"), name, command);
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

    fn broadcast(&mut self, tab: u64, command: &str, expected: &[group::Target]) {
        let Some(i) = self.tabs.iter().position(|t| t.id == tab) else { return };
        let Page::Group(mut g) = std::mem::replace(&mut self.tabs[i].page, Page::Group(Box::default())) else { return };
        if Self::private_group(&self.tabs, &g.name) {
            Self::privatize(&mut self.tabs, &g.name);
        }
        let members = Self::members(&self.tabs, &g.name);
        if g.busy() || g.targets(&members) != expected {
            self.tabs[i].page = Page::Group(g);
            self.info(tr("Riprova"), tr("Destinatari cambiati: invio annullato"));
            return;
        }
        g.run(command, &members);
        g.ran = None;
        let name = g.name.clone();
        self.tabs[i].page = Page::Group(g);
        self.remember_group(&name, command);
    }

    fn close(&mut self, i: usize) {
        let Some(id) = self.tabs.get(i).map(|t| t.id) else { return };
        self.remember_folders();
        let was = self.active == i;
        let w = self.wins.iter().position(|w| w.root.has(id)).unwrap_or(0);
        self.detach(id);
        let gone = self.tabs.remove(i);
        if let Page::Term(t) = &gone.page {
            self.retire(t);
            t.s.disconnect();
        }
        let shell = |g: &str| self.tabs.iter().any(|t| matches!(&t.page, Page::Group(x) if x.name.is_empty() || x.name == g));
        if let Page::Term(t) = &gone.page
            && !t.private
            && shell(&t.group)
        {
            self.closed.push(Profile { group: t.group.clone(), ..t.s.profile.clone() });
        }
        // Rimasta una sola, non c'è più niente da comandare insieme.
        let mut alone = None;
        if let Page::Term(t) = &gone.page
            && !t.group.is_empty() && self.shell_id(&t.group).is_some()
        {
            let left: Vec<u64> = self.tabs.iter().filter(|x| Self::in_group(x, &t.group)).map(|x| x.id).collect();
            if let [last] = left[..] {
                alone = Some((t.group.clone(), last));
            }
        }
        if let Page::Group(g) = &gone.page {
            if !g.name.is_empty() {
                crate::agents::revoke_group(&g.name);
            }
            let keep: Vec<bool> = self.closed.iter().map(|p| shell(&p.group)).collect();
            let mut keep = keep.into_iter();
            self.closed.retain(|_| keep.next().unwrap_or(false));
        }
        if self.active > i {
            self.active -= 1;
        }
        if self.tabs.is_empty() {
            self.start_tab();
        } else if was {
            // Un altro riquadro della stessa finestra, altrimenti la scheda che ne prende il posto.
            self.go_win(w.min(self.wins.len() - 1));
        }
        if let Some((g, last)) = alone {
            self.disband(&g, Some(last));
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

    fn poll_safe(&mut self, ctx: &Context) {
        let Safe::Working(rx) = &self.safe else { return };
        match rx.try_recv() {
            Err(mpsc::TryRecvError::Empty) => {}
            Ok(Ok(v)) => {
                if let Some(b) = v.load_history() {
                    self.hist.merge(&b);
                }
                self.safe = Safe::Open(Box::new(v));
                self.unlock_error = None;
                self.stay();
                self.unsealed(ctx);
                if let Some(p) = self.pending_save.take() {
                    self.save_profile(p, None);
                }
                if let Some((o, over, prefs)) = self.unpacked.take() {
                    self.unpack(ctx, o, over, prefs);
                }
            }
            Ok(Err(e)) => {
                self.safe = if Vault::exists(store::dir()) { Safe::Locked } else { Safe::None };
                self.unlock_error = (e != vault::Error::Shut).then(|| e.to_string());
                self.grab = true;
            }
            Err(_) => self.safe = Safe::Locked,
        }
    }

    /// Chiude la cassaforte se da un po' nessuno tocca niente.
    fn doze(&mut self, ctx: &Context) {
        if ctx.input(|i| !i.events.is_empty() || i.pointer.any_down()) {
            self.awake = Instant::now();
        }
        if self.set.lock_after == 0 || !matches!(self.safe, Safe::Open(_)) {
            return;
        }
        let left = Duration::from_secs(u64::from(self.set.lock_after) * 60).saturating_sub(self.awake.elapsed());
        if left.is_zero() { self.lock() } else { ctx.request_repaint_after(left) }
    }

    /// Affida la chiave al sistema, o gliela toglie, secondo ciò che si è scelto.
    fn stay(&self) {
        let Safe::Open(v) = &self.safe else { return };
        stay::set(store::dir(), v.secret(), self.set.stay);
    }

    fn lock(&mut self) {
        crate::agents::publish(Self::seats(&self.tabs, |_| crate::model::Reach::Never));
        stay::set(store::dir(), None, Stay::No);
        self.save_history();
        self.hist.lock();
        // Portano con sé le password.
        self.closed.clear();
        self.form = Form::new(Profile::default());
        self.teams = Default::default();
        if matches!(self.dialog, Some(Dialog::Keys { .. })) {
            self.dialog = None;
        }
        self.probes.clear();
        self.queue.clear();
        self.safe = Safe::Locked;
    }

    fn unlock(&mut self, ctx: &Context) {
        let pw = zeroize::Zeroizing::new(std::mem::take(&mut self.unlock));
        self.work(ctx, move || Vault::unlock(store::dir(), &pw));
    }

    /// Il nome di un'altra connessione salvata non si riusa: la si perderebbe, password compresa.
    /// Con lei torna il nome che aveva quella che si stava modificando.
    fn own_name(&mut self, mut q: Profile) -> (Profile, Option<String>) {
        let all = self.profiles();
        let free = |n: &String| self.form.from.as_ref() == Some(n) || all.iter().all(|x| x.name != *n);
        let base = q.title();
        q.name = (1..).map(|n| if n == 1 { base.clone() } else { format!("{base} ({n})") }).find(free).unwrap_or(base);
        self.form.p.name.clone_from(&q.name);
        let was = self.form.from.clone();
        (q, was)
    }

    fn save_profile(&mut self, mut p: Profile, was: Option<String>) {
        match &mut self.safe {
            Safe::Open(v) => {
                p.name = p.title();
                self.probes.remove(&p.name);
                let before = v.data.clone();
                let was = was.filter(|w| *w != p.name && before.profiles.iter().any(|q| q.name == *w));
                let name = p.name.clone();
                crate::model::put(&mut v.data.profiles, p, was.as_deref());
                if let Err(e) = v.save() {
                    v.data = before;
                    self.info(tr("Connessione non salvata"), e.to_string());
                    return;
                }
                if self.form.open && self.form.p.name == name && v.data.profiles.contains(&self.form.p) {
                    self.form.open = false;
                }
                if let Some(was) = was {
                    // Le schede già aperte restano sue, anche col nome nuovo.
                    self.probes.remove(&was);
                    let open = self.tabs.iter_mut().filter_map(|t| if let Page::Term(t) = &mut t.page { Some(&mut t.s.profile) } else { None });
                    open.chain(&mut self.closed).filter(|q| q.name == was).for_each(|q| q.name.clone_from(&name));
                }
            }
            Safe::None => self.dialog = Some(Dialog::Create { a: String::new(), b: String::new(), then: Some(p), focus: true }),
            Safe::Locked | Safe::Working(_) => self.tell(Art::Vault, tr("Cassaforte chiusa"), tr("Sbloccala con la password, poi salva di nuovo.")),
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
            Page::Term(t) => {
                t.s.profile.icon = icon.into();
                let name = t.s.profile.name.clone();
                if let Some(p) = self.profiles().into_iter().find(|p| p.name == name) {
                    self.save_profile(Profile { icon: icon.into(), ..p }, None);
                }
            }
            Page::Group(_) | Page::Start => {}
        }
    }

    /// Il gruppo scelto apposta: vale per la sessione e, se è salvata, anche per la connessione.
    fn set_group(&mut self, tab: u64, group: &str) {
        let Some(Page::Term(t)) = self.tabs.iter_mut().find(|t| t.id == tab).map(|t| &mut t.page) else { return };
        t.group = group.into();
        t.s.profile.group = group.into();
        let name = t.s.profile.name.clone();
        if let Some(p) = self.profiles().into_iter().find(|p| p.name == name && p.group != group) {
            self.save_profile(Profile { group: group.into(), ..p }, None);
        }
    }

    /// Il gruppo a cui torna una sessione messa in un altro solo per ora.
    fn home(&self, t: &Term) -> String {
        self.profiles().into_iter().find(|p| p.name == t.s.profile.name).map_or_else(|| t.s.profile.group.clone(), |p| p.group)
    }

    /// Cambia qualcosa nella cassaforte e la scrive; se non riesce, torna com'era.
    fn amend(&mut self, change: impl FnOnce(&mut vault::Contents)) {
        let Safe::Open(v) = &mut self.safe else { return };
        let before = v.data.clone();
        change(&mut v.data);
        if let Err(e) = v.save() {
            v.data = before;
            self.info(tr("Connessione non salvata"), e.to_string());
        }
    }

    // ---- prove ----

    fn test(&mut self, ctx: &Context, p: &Profile, key: String, seen: bool) {
        let p = &self.dressed(p.clone());
        let x = match self.chain(p) {
            Ok(chain) => Probe::start(ctx, p, chain, schemes::pick(&self.set.scheme, true), seen),
            Err(e) => Probe::failed(e),
        };
        self.probes.insert(key, x);
    }

    /// Dieci macchine si provano insieme, ma non cento.
    fn poll_probes(&mut self, ctx: &Context) {
        self.probes.values_mut().for_each(Probe::poll);
        while self.probes.values().filter(|x| x.running()).count() < 8
            && let Some(p) = self.queue.pop_front()
        {
            let name = p.name.clone();
            self.test(ctx, &p, name, false);
        }
        if self.probes.values().any(Probe::running) {
            ctx.request_repaint_after(Duration::from_millis(80));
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

    #[cfg(not(handheld))]
    fn import(&mut self) {
        let Safe::Open(v) = &mut self.safe else {
            return self.tell(Art::Vault, tr("Cassaforte chiusa"), tr("Sblocca o crea la cassaforte prima di importare: le connessioni finiscono lì."));
        };
        let (found, skipped) = import::review();
        let before = v.data.clone();
        let mut lines = vec![];
        for (from, list) in found {
            let was = v.data.profiles.len();
            for p in list {
                if !v.data.profiles.iter().any(|x| x.name == p.name) {
                    v.data.profiles.push(p);
                }
            }
            lines.push(tf!("{}: nuove {}", from, v.data.profiles.len() - was));
        }
        v.data.profiles.sort_by_key(|p| p.name.to_lowercase());
        if let Err(e) = v.save() {
            v.data = before;
            return self.info(tr("Importazione non riuscita"), e.to_string());
        }
        if !skipped.is_empty() {
            lines.push(format!("{}\n{}", tr("OpenSSH: direttive non importate (file:riga)"), skipped.join("\n")));
        }
        if lines.is_empty() {
            return self.tell(Art::Import, tr("Importazione"), tr("Non ho trovato connessioni di OpenSSH, PuTTY o Tabby su questo computer."));
        }
        self.tell(Art::Import, tr("Importazione"), format!("{}\n\n{}", lines.join("\n"), tr("Le password non si importano: ogni programma le tiene chiuse a modo suo.")));
    }

    // ---- menu ----

    fn act(&mut self, ctx: &Context, d: Deed) {
        match d {
            Deed::Open(p) => {
                self.used(&p);
                self.open(ctx, p, None);
            }
            Deed::Gather(g) => {
                if self.set.suggest && !self.set.private_new && !Self::private_group(&self.tabs, &g) {
                    self.hist.opened(&format!("❯ {g}"));
                }
                self.open_group(ctx, &g);
            }
            Deed::Disconnect(g) => self.ask_disconnect(&g),
            Deed::Stop(id) => {
                if let Some(i) = self.index(id)
                    && let Page::Term(t) = &mut self.tabs[i].page
                    && t.s.shared.status() == Status::Open
                {
                    t.ask = None;
                    t.parked = true;
                    t.back.next = None;
                    t.s.stop();
                }
            }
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
            Deed::Files(tab) => {
                if let Some(i) = self.index(tab) {
                    self.toggle_files(i);
                }
            }
            Deed::Tunnels(tab) => {
                if let Some(Page::Term(t)) = self.tabs.iter_mut().find(|t| t.id == tab).map(|t| &mut t.page) {
                    t.links.open = !t.links.open;
                    // I due pannelli stanno nello stesso posto.
                    t.files.open &= !t.links.open;
                }
                if let Some(i) = self.index(tab) {
                    self.go(i);
                }
            }
            Deed::Revoke(tab) => {
                if let Some(Page::Term(t)) = self.tabs.iter().find(|t| t.id == tab).map(|t| &t.page) {
                    if matches!(Self::allowed(&self.safe, self.set.safe_mode, &t.group), crate::model::Reach::Full | crate::model::Reach::Read) {
                        crate::agents::block(&t.s.shared, true);
                    } else {
                        crate::agents::revoke(&t.s.shared);
                    }
                }
            }
            Deed::Lead(tab) => Self::lead(&mut self.tabs, tab),
            Deed::Keep(q) => self.keep_connection(q),
            Deed::Record(tab) => {
                let Some(Page::Term(t)) = self.tabs.iter().find(|t| t.id == tab).map(|t| &t.page) else { return };
                if t.private { return; }
                if t.s.shared.recording().is_some() {
                    t.s.shared.record(None);
                    return;
                }
                match crate::journal::Journal::start(&t.s.profile.title()) {
                    Ok(j) => t.s.shared.record(Some(j)),
                    Err(e) => self.info(tr("Registro non avviato"), e.to_string()),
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
        let grid = match self.shell_id(group) {
            Some(id) => self.gridded(id, group),
            None => self.wins.iter().any(|w| w.root.panes().len() > 1 && self.gridded(w.focus, group)),
        };
        let before = self.next;
        self.open(ctx, p, None);
        if self.next == before {
            return;
        }
        if let Some(Page::Term(t)) = self.tabs.last_mut().map(|t| &mut t.page) {
            t.group = group.into();
        }
        self.focus_group(group);
        if grid {
            self.grid(ctx.content_rect().size(), group);
        }
    }

    /// Le voci di un gruppo, nel tasto destro della sua scheda.
    fn group_menu(&self, ui: &mut Ui, g: &str) -> Option<Deed> {
        let mut out = None;
        let (live, off) = self.group_state(g);
        let new = self.unopened(g).len();
        if off + new > 0 && duck::item(ui, '\u{eb2d}', &format!("{} ({})", if off > 0 { tr("Ricollega") } else { tr("Apri") }, off + new), "").clicked() {
            out = Some(Deed::Gather(g.into()));
        }
        if live > 0 && duck::item(ui, '\u{ead0}', &tf!("Disconnetti ({})", live), "").clicked() {
            out = Some(Deed::Disconnect(g.into()));
        }
        if duck::item(ui, '\u{ea85}', tr("Shell comune"), "").clicked() {
            out = Some(Deed::Common(g.into()));
        }
        let others: Vec<Profile> = self.profiles().into_iter().filter(|p| p.group != g && !p.off && !self.holds(g, p)).collect();
        if !others.is_empty() {
            duck::fold(ui, '\u{ea60}', tr("Aggiungi solo per ora"), |ui| {
                ScrollArea::vertical().max_height(240.0).show(ui, |ui| {
                    for p in others {
                        if duck::item(ui, '\u{eb50}', &p.name, &panes::cut(&p.group, 12)).clicked() {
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
        if t.s.shared.status() == Status::Open && !t.s.shared.exit.active()
            && matches!(t.s.profile.kind, Kind::Local | Kind::Ssh | Kind::Telnet)
            && duck::item(ui, '\u{ea72}', tr("Stoppa"), "").on_hover_text(tr("Invia Ctrl+C, attende il prompt per lo script e disconnette.")).clicked()
        {
            out = Some(Deed::Stop(tab.id));
            ui.close();
        }
        if matches!(t.s.shared.status(), Status::Closed(_)) && duck::item(ui, '\u{eb37}', tr("Ricollega"), "").clicked() {
            out = Some(Deed::Again(tab.id));
        }
        if !duck::PHONE && (t.s.profile.kind == Kind::Local || t.s.shared.remote().is_some() || t.files.open) && duck::item(ui, '\u{ea83}', if t.files.open { tr("Chiudi i file") } else { tr("File") }, "").clicked() {
            out = Some(Deed::Files(tab.id));
            ui.close();
        }
        if (t.s.shared.tunnels().is_some() || t.links.open) && duck::item(ui, '\u{eb15}', if t.links.open { tr("Chiudi i tunnel") } else { tr("Tunnel") }, "").clicked() {
            out = Some(Deed::Tunnels(tab.id));
            ui.close();
        }
        if !t.group.is_empty() && Self::is_agent(t) {
            let on = t.leads.is_some();
            let tip = if on { tr("Tornerà un agente come gli altri del gruppo") } else { tr("Potrà parlare agli altri agenti del gruppo, dare loro compiti e leggere cosa rispondono. Ce n'è uno per gruppo") };
            if duck::item(ui, '\u{f01a5}', if on { tr("Non è più orchestratore") } else { tr("Rendi orchestratore") }, "").on_hover_text(tip).clicked() {
                out = Some(Deed::Lead(tab.id));
                ui.close();
            }
        }
        if t.s.shared.token().is_some() {
            let blocked = crate::agents::blocked(&t.s.shared);
            if duck::item(ui, if blocked { '\u{f167a}' } else { '\u{f00ad}' }, if blocked { tr("Sblocca l'agente") } else { tr("Blocca l'agente") }, "").clicked() {
                crate::agents::block(&t.s.shared, !blocked);
                ui.close();
            }
        }
        if let Some(a) = crate::agents::active(&t.s.shared)
            && duck::item(ui, '\u{ea75}', if a.grant == crate::agents::Grant::No { tr("Lascia che l'agente lo richieda") } else { tr("Togli il permesso all'agente") }, "").clicked()
        {
            out = Some(Deed::Revoke(tab.id));
            ui.close();
        }
        if !t.private && !cfg!(handheld) && duck::item(ui, if t.s.shared.recording().is_some() { '\u{eba5}' } else { '\u{eba7}' }, if t.s.shared.recording().is_some() { tr("Smetti di registrare") } else { tr("Registra in un file") }, "").clicked() {
            out = Some(Deed::Record(tab.id));
            ui.close();
        }
        let q = &t.s.profile;
        if !self.locked() && duck::item(ui, '\u{eb4b}', tr("Salva la connessione…"), "").clicked() {
            out = Some(Deed::Keep(q.clone()));
            ui.close();
        }
        out
    }

    /// In cima al menu di una sessione: copiare, incollare e il resto, a riquadri.
    fn edit_bar(ui: &mut Ui, tab: &Tab) -> Option<Deed> {
        let Page::Term(t) = &tab.page else { return None };
        let chosen = t.s.screen.lock().selection.as_ref().is_some_and(|s| !s.is_empty());
        let open = t.s.shared.status() == Status::Open;
        let all = Edit::list();
        let icons = ['\u{ebcc}', '\u{eac0}', '\u{f0486}', '\u{ea6d}', '\u{eabf}'];
        let short = [tr("Copia"), tr("Incolla"), tr("Tutto"), tr("Cerca"), tr("Svuota")];
        let cells: Vec<duck::Quick> = (0..all.len()).map(|i| {
            let on = match all[i].0 { Edit::Copy => chosen, Edit::Paste => open, _ => true };
            (icons[i], short[i], all[i].2.as_str(), on)
        }).collect();
        duck::quick(ui, &cells).map(|i| Deed::Edit(tab.id, all[i].0))
    }

    /// Al più un suono per volta, il più importante. Scrivere nel terminale resta muto.
    fn sounds(&mut self) {
        // La pagina dietro al `+` non è ancora una scheda: la goccia cade quando si sceglie cosa aprire.
        let tabs: Vec<u64> = self.tabs.iter().filter(|t| !matches!(t.page, Page::Start)).map(|t| t.id).collect();
        let far = |t: &&Tab| matches!(&t.page, Page::Term(x) if x.s.profile.kind != Kind::Local && x.s.shared.status() == Status::Open);
        let open: Vec<u64> = self.tabs.iter().filter(far).map(|t| t.id).collect();
        let was = std::mem::replace(&mut self.heard, Heard { tabs, open, last: None, begun: true });
        let (now, first) = (&mut self.heard, !was.begun);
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
    fn save_sources(&mut self) {
        let path = store::dir().join("suggestions.json");
        if let Err(e) = serde_json::to_vec(&self.hist.sources).map_err(std::io::Error::other)
            .and_then(|bytes| vault::write_atomic(&path, &bytes))
        {
            self.info(tr("Sessione privata"), e.to_string());
        }
    }

    fn shielded(screen_locked: bool, safe: &Safe) -> bool {
        screen_locked && !matches!(safe, Safe::Open(_))
    }

    /// Da dove vengono i suggerimenti.
    fn sources(&mut self, ui: &mut Ui, p: &Palette) {
        use history::Scope;
        let scopes = [Scope::Host, Scope::Group, Scope::Global];
        let mut at = scopes.iter().position(|x| *x == self.hist.sources.scope).unwrap_or(0);
        if duck::choose(ui, p, "fonti", &[('\u{eb50}', tr("Solo host")), ('\u{ebd2}', tr("Gruppo")), ('\u{eb01}', tr("Globale"))], &mut at) {
            self.hist.sources.scope = scopes[at];
            self.save_sources();
        }
    }

    fn shell_source(&mut self, on: bool) {
        self.hist.sources.local = on;
        self.hist.read_shells();
        self.save_sources();
    }

    fn privacy_menu(&mut self, ui: &mut Ui, p: &Palette) {
        let private = self.tabs.get(self.active).is_some_and(|tab| match &tab.page {
            Page::Term(t) => t.private,
            Page::Group(g) => Self::private_group(&self.tabs, &g.name),
            Page::Start => false,
        });
        let free = !cfg!(handheld) && !self.set.safe_mode;
        let (c, button) = settings::bar_button(ui, p, private, if free { tr("Sessione privata · safe mode degli agenti spenta") } else { tr("Sessione privata e agenti") });
        let state = Privacy::of(private, self.set.private_new);
        state.paint(ui, p, c);
        // Un permesso così largo si vede sempre, senza aprire niente.
        let k = ui.ctx().animate_bool_with_time_and_easing(button.id.with("safe mode"), free, 0.3, crate::motion::back);
        if k > 0.0 {
            let at = c + vec2(5.5, 5.0);
            ui.painter().circle_filled(at, 4.6 * k, p.solid);
            ui.painter().circle_filled(at, 3.2 * k, p.red);
        }
        egui::Popup::menu(&button).close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside).show(|ui| {
            duck::menu_padding(ui);
            let screen = ui.ctx().content_rect().size();
            ui.set_width((screen.x - 42.0).clamp(180.0, 340.0));
            let height = (screen.y - 72.0).max(100.0);
            egui::ScrollArea::vertical().max_height(height).min_scrolled_height(height).show(ui, |ui| {
                ui.spacing_mut().item_spacing = vec2(8.0, 6.0);
                // Di cosa si parla, e com'è la sessione che si ha davanti.
                let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 54.0), Sense::hover());
                let tile = egui::Rect::from_center_size(r.left_center() + vec2(28.0, 0.0), vec2(40.0, 40.0));
                let glow = ui.ctx().animate_bool_with_time(button.id.with("privata"), private, 0.3);
                ui.painter().rect_filled(tile, 10, p.over.lerp_to_gamma(p.accent, glow));
                ui.painter().text(tile.center(), egui::Align2::CENTER_CENTER, '\u{f05f9}', duck::glyph(22.0), p.label.lerp_to_gamma(p.on_accent, glow));
                let now = match state {
                    Privacy::On => tr("Sessione attiva privata"),
                    Privacy::Next => tr("Private solo le prossime sessioni"),
                    Privacy::Off => tr("Testo e cronologia si ricordano"),
                };
                ui.painter().text(tile.right_center() + vec2(12.0, -9.0), egui::Align2::LEFT_CENTER, tr("Sessione privata"), duck::display(14.0), p.label);
                let tone = if state == Privacy::Off { p.label_2 } else { p.accent_text };
                let g = duck::line(ui, now, 11.5, tone, r.right() - tile.right() - 18.0);
                ui.painter().galley(tile.right_center() + vec2(12.0, 10.0 - g.size().y / 2.0), g, tone);

                duck::menu_title(ui, tr("Le prossime sessioni"));
                let mut next = usize::from(self.set.private_new);
                if duck::choose(ui, p, "prossime", &[('\u{ea82}', tr("Normali")), ('\u{f05f9}', tr("Private"))], &mut next) {
                    self.set.private_new = next == 1;
                    self.save_settings();
                }
                if !private && !matches!(self.tabs.get(self.active).map(|t| &t.page), None | Some(Page::Start))
                    && duck::item(ui, '\u{eb53}', tr("Rendi privata la sessione attiva"), "").clicked()
                {
                    match &mut self.tabs[self.active].page {
                        Page::Term(t) => Self::make_private(t),
                        Page::Group(g) => {
                            let name = g.name.clone();
                            Self::privatize(&mut self.tabs, &name);
                        }
                        Page::Start => {}
                    }
                    ui.close();
                }
                Frame::new().inner_margin(Margin::symmetric(10, 0)).show(ui, |ui| ui.vertical(|ui| duck::caption(ui, p, privacy_notice())));
                if !cfg!(handheld) {
                    ui.separator();
                    duck::menu_title(ui, tr("Agenti AI"));
                    if pics::safe_mode(ui, p, self.set.safe_mode).clicked() {
                        self.ease(SAFE_MODE, !self.set.safe_mode);
                    }
                }
                ui.separator();
                duck::menu_title(ui, tr("Fonti dei suggerimenti"));
                self.sources(ui, p);
                if duck::item_switch(ui, p, '\u{ea85}', tr("Cronologia delle shell locali"), self.hist.sources.local).clicked() {
                    self.shell_source(!self.hist.sources.local);
                }
                ui.separator();
                let available = matches!(self.safe, Safe::Open(_) | Safe::Locked);
                if ui.add_enabled_ui(available, |ui| duck::item(ui, '\u{ea75}', tr("Blocca DuckTerm"), "")).inner.clicked() {
                    ui.close();
                    self.lock();
                    self.screen_locked = true;
                    self.dialog = None;
                    self.late.clear();
                    self.unlock.clear();
                    self.unlock_error = None;
                    self.grab = true;
                    self.title = "DuckTerm".into();
                    ui.ctx().send_viewport_cmd(ViewportCommand::Title(self.title.clone()));
                    ui.ctx().request_repaint();
                }
                Frame::new().inner_margin(Margin { left: 10, right: 10, top: 0, bottom: 6 }).show(ui, |ui| ui.vertical(|ui| duck::caption(ui, p, tr("Richiede la cassaforte. Le sessioni restano attive."))));
            });
        });
    }

    fn top_bar(&mut self, ui: &mut Ui, p: &Palette) {
        let whole = ui.max_rect();
        self.zones.bar = Some(whole);
        self.grip(ui);
        ui.spacing_mut().interact_size.y = duck::BAR;
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            ui.spacing_mut().item_spacing = egui::Vec2::ZERO;
            self.window_buttons(ui, p);
            ui.add_space(if duck::PHONE { 4.0 } else { 12.0 });
            if settings::gear(ui, p, self.preferring).clicked() {
                self.prefer(!self.preferring);
            }
            self.privacy_menu(ui, p);
            if self.screen_locked { return; }
            if !self.preferring && self.wins.get(self.win()).is_some_and(|w| matches!(w.root, crate::layout::Node::Pane(_)))
                && self.has_files(self.active) && files::button(ui, p, matches!(&self.tabs[self.active].page, Page::Term(t) if t.files.open)).clicked() {
                self.toggle_files(self.active);
            }
            let crowded = self.crowded;
            let mut plus = crowded && settings::plus(ui, p).clicked();
            match self.updater.state() {
                State::Ready(v, how, _) => {
                    if duck::small_primary(ui, p, tr("Aggiorna")).on_hover_text(tf!("DuckTerm {} è pronto", v)).clicked() {
                        self.dialog = Some(Dialog::Update { version: v.to_string(), admin: matches!(how, How::Deb(_)) });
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
                duck::chip(ui, tr("Key exchange classico"), p.accent)
                    .on_hover_text(tr("Il server non offre un key exchange post-quantum: il traffico registrato oggi potrebbe essere letto in futuro."));
            }
            ui.with_layout(Layout::left_to_right(Align::Center), |ui| {
                self.lights(ui);
                ui.add_space(4.0);
                // Resta sempre un po' di barra vuota, da cui prendere la finestra.
                let plus_room = if crowded { 0.0 } else { settings::cell().x + 4.0 };
                let room = (ui.available_width() - plus_room - if duck::PHONE { 0.0 } else { 40.0 }).max(0.0);
                ScrollArea::horizontal().max_width(room).scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::AlwaysHidden).show(ui, |ui| {
                    ui.horizontal(|ui| self.tab_strip(ui, p, room));
                });
                if !crowded {
                    ui.add_space(4.0);
                    plus = settings::plus(ui, p).clicked();
                }
            });
            if plus {
                self.start_tab();
            }
        });
    }

    fn tab_strip(&mut self, ui: &mut Ui, p: &Palette, room: f32) {
        let (mut go, mut close, mut set, mut fresh, mut icon, mut drag, mut badge) = (None, None, None, None, None, None, None);
        let groups = self.groups();
        let current = self.win();
        self.faces(p, ui.ctx());
        let seen = Id::unique("in vista");
        if self.preferring {
            // Uscendo dalle impostazioni la scheda si riallarga: va riportata in vista.
            ui.data_mut(|d| d.remove::<((u64, usize), f64)>(seen));
        }
        // Se non ci stanno tutte restano le icone, e il nome lo mostra quella sotto il mouse.
        let share = self.share(ui, room, self.wins.get(current).map(|w| w.id).filter(|_| !self.preferring));
        let tight = share.is_some();
        if self.crowded != tight {
            self.crowded = tight;
            ui.ctx().request_repaint();
        }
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
            // La pagina delle aperture rapide non è una scheda: è il `+`.
            let Some((face, i)) = self.face(win, p, ui.ctx()) else { continue };
            self.leaving(ui, p, last);
            last = Some(win.id);
            self.gap(ui, p, Some(win.id));
            let t = &self.tabs[i];
            let on = w == current && !self.preferring;
            let (r, _) = ui.allocate_exact_size(vec2(self.tab_width(ui, &face, win.id, share, on), duck::BAR), Sense::hover());
            // Un nome suo: contando i pezzi della barra cambierebbe appena accanto compare un tasto, e la
            // scheda premuta sfuggirebbe di mano.
            let resp = ui.interact(r, Id::unique(("scheda", win.id)), Sense::click_and_drag());
            self.zones.strip.push((win.id, r));
            let open = r.width() > face.width(ui) * 0.8;
            let x = egui::Rect::from_center_size(r.right_center() - vec2(20.0, 0.0), if duck::PHONE { vec2(36.0, duck::BAR) } else { vec2(20.0, 20.0) });
            let xr = ui.interact(x, Id::unique(("chiudi la scheda", win.id)), Sense::click());
            let hover = self.drag.is_none() && (resp.hovered() || xr.hovered());
            if hover {
                over = Some(win.id);
            }
            let away = self.landing(ui.ctx(), win.id, r);
            face.paint(ui, p, r.translate(away), on, hover);
            if away == egui::Vec2::ZERO && open && (on || hover) {
                if xr.hovered() {
                    ui.painter().circle_filled(x.center(), 9.0, p.bg_pressed);
                }
                panes::cross(ui, x.center(), 3.0, if xr.hovered() { p.red } else if on { p.label } else { p.label_2 });
            }
            if (open && xr.clicked()) || resp.middle_clicked() {
                close = Some(w);
            } else if resp.clicked() || xr.clicked() {
                go = Some(w);
            }
            // Come nei browser: la scheda si apre premendola, e da lì segue la mano.
            if self.pulled(ui, &resp, 1.0) {
                drag = Some((win.id, r));
            } else if !duck::PHONE && !on && resp.is_pointer_button_down_on() && ui.input(|i| i.pointer.primary_pressed()) {
                go = Some(w);
            }
            // Col dito, lungo la barra si scorre; portandola fuori la scheda si stacca.
            if duck::PHONE && resp.dragged() {
                ui.scroll_with_delta(vec2(resp.drag_delta().x, 0.0));
            }
            if let Page::Term(x) = &t.page {
                let resp = resp.clone().on_hover_ui(|ui| {
                    if let Some(d) = self.ended(win) {
                        ui.label(RichText::new(d.text()).color(if d.bad { p.red } else { p.accent_text }));
                    }
                    ui.label(Self::about(x));
                });
                duck::context(&resp, |ui| {
                    deed = Self::edit_bar(ui, t).or(deed.take());
                    if let Some(g) = &face.group {
                        deed = self.group_menu(ui, g).or(deed.take());
                        if duck::item(ui, '\u{eb2a}', tr("Icona del gruppo…"), "").clicked() {
                            badge = Some(g.clone());
                        }
                        ui.separator();
                    }
                    deed = self.session_menu(ui, t).or(deed.take());
                    duck::fold(ui, '\u{ebd2}', tr("Gruppo"), |ui| {
                        if duck::option_with(ui, x.group.is_empty(), tr("Nessuno"), Some(&duck::sign('\u{f00ad}'))).clicked() {
                            set = Some((t.id, String::new()));
                        }
                        for g in &groups {
                            let icon = self.group_icon(g);
                            let lead = |ui: &Ui, r: egui::Rect| {
                                if !glyphs::paint(ui, &icon, r) {
                                    duck::sign('\u{ebd2}')(ui, r);
                                }
                            };
                            if duck::option_with(ui, x.group == *g, g, Some(&lead)).clicked() {
                                set = Some((t.id, g.clone()));
                            }
                        }
                        if duck::item(ui, '\u{ea60}', tr("Nuovo…"), "").clicked() {
                            fresh = Some(t.id);
                        }
                    });
                    if duck::item(ui, '\u{eb2a}', tr("Icona…"), "").clicked() {
                        icon = Some(t.id);
                    }
                    if duck::item_danger(ui, '\u{ea76}', tr("Chiudi"), "").clicked() {
                        close = Some(w);
                    }
                });
            } else if let Some(g) = &face.group {
                let resp = match self.ended(win) {
                    Some(d) => resp.clone().on_hover_text(d.text()),
                    None => resp.clone(),
                };
                duck::context(&resp, |ui| {
                    deed = self.group_menu(ui, g).or(deed.take());
                    if duck::item(ui, '\u{eb2a}', tr("Icona del gruppo…"), "").clicked() {
                        badge = Some(g.clone());
                    }
                    if duck::item_danger(ui, '\u{ea76}', tr("Chiudi"), "").clicked() {
                        close = Some(w);
                    }
                });
            }
            // Una scheda scelta si porta in vista, e ci resta mentre le altre nascono e la fila
            // cambia misura.
            if on {
                let (key, now) = (seen, ui.input(|i| i.time));
                let is = (win.id, self.wins.len());
                let (was, since) = ui.data(|d| d.get_temp::<((u64, usize), f64)>(key)).unwrap_or_default();
                if was != is {
                    ui.data_mut(|d| d.insert_temp(key, (is, now)));
                }
                let c = ui.clip_rect().expand(1.0);
                if (self.grab || was != is || now - since < 0.8) && (r.left() < c.left() || r.right() > c.right()) {
                    resp.scroll_to_me(None);
                    ui.ctx().request_repaint();
                }
            }
        }
        self.leaving(ui, p, last);
        self.gap(ui, p, None);
        self.zones.over = over;
        if let Some((tab, g)) = set {
            self.set_group(tab, &g);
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
        if let Some(d) = self.drag.as_mut().filter(|_| taken.is_some()) {
            d.fresh = false;
        }
        if let Some((w, r)) = drag {
            self.start_drag(Thing::Win(w), Some(r), p, ui.ctx());
        }
        if let Some(w) = close {
            self.ask_close(w);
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
            out += &tf!("\nKey exchange {}: {}\nCipher: {}", how, k.name, k.cipher);
        }
        if t.leads.is_some() {
            out += &format!("\n{}", tf!("Orchestratore degli agenti in {}", t.group));
        }
        if crate::agents::blocked(&t.s.shared) {
            out += &tf!("\nAgente: {}", tr("bloccato"));
        } else if let Some(a) = crate::agents::active(&t.s.shared) {
            let state = if a.grant == crate::agents::Grant::No { tr("permesso negato") } else { tr("ha il permesso") };
            out += &tf!("\nAgente: {}", a.last.as_deref().unwrap_or(state));
        }
        if let Some(f) = t.s.shared.recording() {
            out += &tf!("\nRegistro: {}", f.display());
        }
        let z = t.s.shared.size();
        out + &format!("\n{}×{}", z.num_cols, z.num_lines)
    }

    // ---- terminale ----

    fn start_find(&mut self) {
        if let Some(t) = self.term() {
            t.v.seek(&t.s);
        }
    }

    fn request_paste(&mut self, ctx: &Context) {
        #[cfg(handheld)]
        if let Some(text) = crate::handset::clipboard() {
            let id = self.tabs[self.active].id;
            return self.paste(id, text, true);
        }
        if !self.paste_files(ctx) {
            ctx.send_viewport_cmd(ViewportCommand::RequestPaste);
        }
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
        let mut text = text;
        let line = text.trim_end_matches(['\n', '\r']).len();
        if ask && !bracketed && !text[..line].contains(['\n', '\r']) {
            // Copiando una riga ci si porta dietro l'a capo, che la eseguirebbe prima di averla letta.
            text.truncate(line);
        }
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
        let grab = self.take_grab(i) && !matches!(&self.tabs[i].page, Page::Term(t) if t.files.writing());
        let set = Settings { suggest: self.set.suggest && self.tabs[i].restorable(), font_size: self.font_for(id, ui.available_width()), ..self.set.clone() };
        let whole = ui.available_rect_before_wrap();
        let room = self.drawer(ui, p, i);
        let room = self.links(ui, p, i, room);
        // L'esplora file occupa tutto: il terminale continua, ma senza farsi vedere.
        if room.width() < 24.0 {
            let Page::Term(t) = &self.tabs[i].page else { return };
            let gone = files::strips(ui, p, whole, true, files::term_strips(t));
            t.s.shared.moves(|m| !gone.iter().any(|g| std::ptr::eq(&**g, m)));
            return;
        }
        let told = matches!(&self.tabs[i].page, Page::Term(t) if self.wins[self.win()].root.panes().into_iter().filter_map(|x| self.index(x)).any(|x| matches!(&self.tabs[x].page, Page::Group(g) if g.name == t.group)));
        let mut ui = ui.new_child(egui::UiBuilder::new().id_salt(("schermo", id)).max_rect(room));
        ui.set_clip_rect(room.intersect(ui.clip_rect()));
        let ui = &mut ui;
        let Page::Term(t) = &mut self.tabs[i].page else { return };
        t.s.shared.set_scheme(scheme.clone());
        let mut reconnect = false;

        #[cfg(any(handheld, feature = "phone"))]
        Panel::bottom(Id::unique(("tasti", id))).frame(Frame::new().fill(p.bg_sidebar).inner_margin(Margin::symmetric(4, 4))).show(ui, |ui| {
            touch_keys(ui, t, p);
        });
        if let Status::Closed(why) = t.s.shared.status() {
            Panel::bottom(Id::unique(("chiusa", id))).frame(Frame::new().fill(p.bg_sidebar).inner_margin(Margin::symmetric(12, 8))).show(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        let word = if t.back.next.is_some() { tr("Riprova ora") } else { tr("Riapri") };
                        // In una griglia caduta tutta insieme, pieno è solo quello del riquadro attivo.
                        reconnect = if i == self.active { duck::primary(ui, p, word) } else { duck::soft(ui, word) }.clicked();
                        if let Some(next) = t.back.next {
                            if duck::soft(ui, tr("Lascia chiusa")).clicked() {
                                t.back = Back::default();
                            }
                            let left = next.saturating_duration_since(Instant::now()).as_secs() + 1;
                            ui.label(RichText::new(tf!("riprovo fra {} s", left)).color(p.label_2));
                        }
                        ui.with_layout(Layout::left_to_right(Align::Center), |ui| {
                            ui.add(egui::Label::new(why.unwrap_or_else(|| tr("Sessione terminata. Invio la riapre.").into())).truncate());
                        });
                    });
                });
            });
        }
        let out = CentralPanel::default().frame(Frame::NONE).show(ui, |ui| t.v.show(ui, id, &t.s, &t.group, &set, &scheme, &self.hist, grab)).inner;
        if t.v.find.is_some() && find_bar(ui, p, id, t, room) {
            t.v.find = None;
            self.grab = true;
        }
        if let Some(c) = t.s.shared.take_clipboard() {
            ui.ctx().copy_text(c);
        }
        // Si vede che si sta registrando, e un clic apre la cartella.
        if let Some(f) = t.s.shared.recording() {
            let c = whole.intersect(room).right_top() + vec2(-12.0, 12.0);
            ui.painter().circle_filled(c, 4.0, p.red);
            let r = ui.interact(egui::Rect::from_center_size(c, vec2(18.0, 18.0)), Id::unique(("registro", id)), Sense::click());
            if r.on_hover_text(f.display().to_string()).clicked()
                && let Some(d) = f.parent()
            {
                crate::opened::launch(d);
            }
        }
        // Con la shell comune accanto le copie si vedono già lì, tutte insieme.
        let gone = if told { vec![] } else { {
            // Dove non si sta scrivendo.
            let low = {
                use alacritty_terminal::grid::Dimensions;
                let t = t.s.screen.lock();
                (t.grid().cursor.point.line.0 as usize) < t.screen_lines() / 2
            };
            files::strips(ui, p, whole.intersect(room), low, files::term_strips(t))
        } };
        t.s.shared.moves(|m| !gone.iter().any(|g| std::ptr::eq(&**g, m)));
        let (mut pastes, mut clip, mut fetch, mut names) = (vec![], false, vec![], vec![]);
        for o in out {
            match o {
                Out::Fetch(f) => fetch = f,
                Out::Open(f) => names = f,
                Out::Paste(x) => pastes.push(x),
                Out::Clip => clip = true,
                Out::Zoom(size) => {
                    self.set.font_size = size;
                    self.settle = true;
                }
                Out::Reconnect => reconnect = true,
                Out::Ran(c) => {
                    // Un altro comando: ciò che scrive non va più toccato.
                    t.wipe = group::wipes(&c).map(|(keep, _)| memory::Wipe { since: Instant::now(), row: View::cursor_row(&t.s), keep, done: false });
                    if self.set.suggest {
                        self.hist.record(t.private, &history::place(&t.s.profile), &t.group, &c);
                    }
                }
            }
        }
        if reconnect {
            let q = t.s.profile.clone();
            let ctx = ui.ctx().clone();
            return self.open(&ctx, q, Some(i));
        }
        if let Some(pos) = t.v.session_menu
            && !ui.input(|i| i.pointer.secondary_clicked())
        {
            let mut action = None;
            let open = duck::menu_at(ui.ctx(), Id::unique(("session-menu", id)), ui.layer_id(), pos, |ui| {
                action = Self::edit_bar(ui, &self.tabs[i]);
                action = self.session_menu(ui, &self.tabs[i]).or(action.take());
            });
            if (!open || action.is_some()) && let Page::Term(term) = &mut self.tabs[i].page {
                term.v.session_menu = None;
            }
            if let Some(d) = action {
                return self.act(ui.ctx(), d);
            }
        }
        for x in pastes {
            self.paste(id, x, true);
        }
        if !names.is_empty() {
            self.open_names(id, names);
        }
        if !fetch.is_empty() {
            self.fetch(ui.ctx(), id, fetch);
        }
        if clip {
            self.go(i);
            self.request_paste(&ui.ctx().clone());
        }
    }

    // ---- dialoghi ----

    /// Le domande della sessione visibile: impronta, password, codici.
    /// Vero finché c'è una domanda aperta.
    fn ask(&mut self, ctx: &Context, p: &Palette) -> bool {
        // Prima il riquadro attivo, poi gli altri visibili; nella shell comune si risponde anche
        // per le sessioni del gruppo, una alla volta.
        let asking = |i: &usize| matches!(&self.tabs[*i].page, Page::Term(t) if t.ask.as_ref().is_some_and(|a| !a.0.reply.is_closed()) || t.s.shared.has_ask());
        let mut seen = vec![self.active];
        seen.extend(self.wins[self.win()].root.panes().into_iter().filter_map(|id| self.index(id)));
        let grouped = seen.iter().filter_map(|i| match &self.tabs[*i].page {
            Page::Group(g) => Self::members(&self.tabs, &g.name).into_iter().find(|m| m.asking).and_then(|m| self.index(m.tab)),
            _ => None,
        });
        let Some(at) = seen.iter().copied().chain(grouped).find(asking) else { return false };
        let Page::Term(t) = &mut self.tabs[at].page else { return false };
        if let Some((a, ..)) = &t.ask
            && a.reply.is_closed()
        {
            t.ask = None;
        }
        if t.ask.is_none() {
            t.ask = t.s.shared.next_ask().map(|a| {
                let values = a.choices.first().map_or_else(|| vec![String::new(); a.fields.len()], |(key, _)| vec![key.clone()]);
                (a, values, true)
            });
        }
        let (who, kind) = (t.s.profile.title(), t.s.profile.kind);
        let Some((a, values, fresh)) = &mut t.ask else { return false };
        let mut done = None;
        let r = duck::modal("domanda").frame(pics::dialog_frame(&ctx.global_style())).show(ctx, |ui| {
            ui.set_width(dialog_width(ui));
            ui.spacing_mut().item_spacing.y = 10.0;
            let art = if !a.choices.is_empty() {
                Art::Agent
            } else if a.danger {
                Art::Warn
            } else if !a.fields.is_empty() {
                Art::Key
            } else {
                pics::kind(kind)
            };
            pics::hero(ui, p, art, &a.title, &who);
            if a.literal {
                // Non riformattare come impronta un eventuale «SHA256:» nel comando.
                ScrollArea::vertical().max_height(ctx.content_rect().height() * 0.45).show(ui, |ui| {
                    ui.add(egui::Label::new(RichText::new(&a.text).monospace()).wrap().selectable(true));
                });
            } else if !a.choices.is_empty() {
                // I nomi vengono da fuori: si leggono come sono, senza farne impronte.
                ScrollArea::vertical().max_height((ctx.content_rect().height() - 390.0).clamp(64.0, 180.0)).show(ui, |ui| {
                    ui.label(&a.text);
                });
            } else if !a.text.is_empty() {
                duck::ask_text(ui, &a.text);
            }
            if let Some(why) = a.wrong {
                ui.label(RichText::new(why).color(p.red));
            }
            let mut enter = a.easy && ui.input(|i| i.key_pressed(Key::Enter));
            if !a.choices.is_empty() {
                Frame::new().fill(p.bg_field_alt).stroke(egui::Stroke::new(1.0_f32, p.separator)).corner_radius(duck::PANEL).inner_margin(4).show(ui, |ui| {
                    ui.spacing_mut().item_spacing.y = 1.0;
                    ui.spacing_mut().interact_size.y = duck::HEIGHT + 2.0;
                    for (key, label) in &a.choices {
                        duck::choice(ui, &mut values[0], key.clone(), label);
                    }
                });
                duck::caption(ui, p, tr("Lo togli quando vuoi, in Impostazioni › Permessi."));
            }
            if let Some(mute) = &mut a.mute {
                duck::check(ui, p, mute, tr("Non chiedere più per i comandi rischiosi degli agenti"));
            }
            for (i, (label, echo)) in a.fields.iter().enumerate() {
                duck::caption(ui, p, label);
                ui.add_space(-6.0);
                let edit = duck::field(&mut values[i]).desired_width(f32::INFINITY);
                let r = if *echo { ui.add(edit) } else { duck::secret(ui, edit) };
                if std::mem::take(fresh) {
                    r.request_focus();
                }
                enter |= r.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter));
            }
            ui.add_space(6.0);
            duck::answers(ui, |ui| {
                let yes = if a.danger { duck::danger(ui, p, a.ok) } else { duck::primary(ui, p, a.ok) };
                if yes.clicked() || enter {
                    done = Some(true);
                }
                if duck::soft(ui, if a.choices.is_empty() { tr("Annulla") } else { tr("Non consentire") }).clicked() {
                    done = Some(false);
                }
            });
        });
        if r.should_close() && a.choices.is_empty() {
            done.get_or_insert(false);
        }
        if let Some(ok) = done {
            let (a, values, _) = t.ask.take().expect("appena vista");
            if ok && a.mute == Some(true) {
                self.ease(AGENT_RISK, false);
            }
            answer(a.reply, ok.then_some(values));
            self.grab = true;
        }
        true
    }

    fn dialogs(&mut self, ctx: &Context, p: &Palette) {
        let Some(mut d) = self.dialog.take() else { return };
        let mut keep = true;
        let r = duck::modal("dialogo").frame(pics::dialog_frame(&ctx.global_style())).show(ctx, |ui| {
            ui.set_width(dialog_width(ui));
            ui.spacing_mut().item_spacing.y = 10.0;
            match &mut d {
                Dialog::Create { a, b, then, focus } => {
                    pics::hero(ui, p, Art::VaultNew, tr("Crea la cassaforte"), tr("Le connessioni salvate, password comprese, stanno in un file cifrato. Scegli la password che lo apre: se la perdi non c'è modo di recuperarle."));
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
                    pics::hero(ui, p, Art::Vault, tr("Cambia password"), tr("La password di prima non aprirà ciò che salvi da adesso. Le copie già fatte della cassaforte restano apribili con quella."));
                    if let Some(ok) = two_passwords(ui, p, a, b, focus, tr("Cambia")) {
                        keep = false;
                        if ok && matches!(self.safe, Safe::Open(_)) {
                            let Safe::Open(mut v) = std::mem::replace(&mut self.safe, Safe::Locked) else { return };
                            let pw = zeroize::Zeroizing::new(std::mem::take(a));
                            self.work(ctx, move || v.change_password(&pw).map(|()| *v));
                        }
                    }
                }
                Dialog::Paste { tab, text } => {
                    let n = text.trim_end().lines().count();
                    pics::hero(ui, p, Art::Paste, &tf!("Incollare {} righe?", n), tr("Il programma in ascolto le eseguirà una dopo l'altra."));
                    Frame::new().fill(p.bg_field_alt).corner_radius(duck::FIELD).inner_margin(8).show(ui, |ui| {
                        ScrollArea::both().max_height(200.0).auto_shrink([false, true]).show(ui, |ui| {
                            let head: String = text.trim_end().chars().take(4000).collect();
                            ui.add(egui::Label::new(RichText::new(head).monospace()).wrap_mode(egui::TextWrapMode::Extend));
                        });
                    });
                    duck::answers(ui, |ui| {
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
                    pics::hero(ui, p, Art::Delete, &tf!("Eliminare «{}»?", name), tr("La connessione e la sua password spariscono dalla cassaforte."));
                    duck::answers(ui, |ui| {
                        if duck::danger(ui, p, tr("Elimina")).clicked() {
                            keep = false;
                            self.delete_profile(name);
                            self.form.open = false;
                        }
                        if duck::soft(ui, tr("Annulla")).clicked() {
                            keep = false;
                        }
                    });
                }
                Dialog::DropGroup(g) => {
                    pics::hero(ui, p, Art::Delete, &tf!("Eliminare il gruppo «{}»?", g), tr("Le sue connessioni restano salvate, senza gruppo. Spariscono le impostazioni del gruppo."));
                    duck::answers(ui, |ui| {
                        if duck::danger(ui, p, tr("Elimina")).clicked() {
                            keep = false;
                            self.delete_group(g);
                        }
                        if duck::soft(ui, tr("Annulla")).clicked() {
                            keep = false;
                        }
                    });
                }
                Dialog::Export(d) => keep = self.export_dialog(ui, p, d),
                Dialog::Import(d) => keep = self.import_dialog(ui, p, d),
                Dialog::Keys { known, more } => {
                    pics::hero(ui, p, Art::Key, tr("Chiavi degli agenti"), tr("Stanno nella cassaforte, e arrivano solo agli agenti aperti dalla pagina del +. Vuote: l'agente usa l'accesso che ha già."));
                    for (name, value) in known.iter_mut() {
                        duck::caption(ui, p, name);
                        ui.add_space(-6.0);
                        duck::secret(ui, duck::field(value).desired_width(f32::INFINITY));
                    }
                    duck::caption(ui, p, tr("Altre variabili, una per riga: NOME=valore"));
                    ui.add_space(-6.0);
                    ui.add(egui::TextEdit::multiline(more).hint_text("OLLAMA_HOST=127.0.0.1:11434").desired_rows(2).desired_width(f32::INFINITY).font(egui::TextStyle::Monospace));
                    duck::answers(ui, |ui| {
                        if duck::primary(ui, p, tr("Salva")).clicked() {
                            keep = false;
                            let typed = known.iter().map(|(k, v)| (k.to_string(), v.trim().to_string()));
                            let rest = more.lines().filter_map(|l| l.split_once('=')).map(|(k, v)| (k.trim().to_string(), v.trim().to_string()));
                            let all = typed.chain(rest).filter(|(k, v)| !k.is_empty() && !v.is_empty()).collect();
                            self.amend(|v| v.keys = all);
                        }
                        if duck::soft(ui, tr("Annulla")).clicked() {
                            keep = false;
                        }
                    });
                }
                Dialog::Close { target, live, copies, active } => {
                    pics::hero(ui, p, Art::Close, &if *live > 1 { tf!("Chiudere {} sessioni?", live) } else { tr("Chiudere?").into() }, "");
                    if *copies > 0 {
                        ui.label(tr("Ci sono copie di file in corso: si fermano a metà, e ciò che è incompleto viene tolto."));
                    }
                    if *active {
                        ui.label(tr("Un’attività potrebbe interrompersi. Riaprire le schede non ripristina i processi."));
                    } else if *live > 1 {
                        ui.label(tr("Quello che sta girando si interrompe."));
                    }
                    duck::answers(ui, |ui| {
                        if duck::danger(ui, p, tr("Chiudi")).clicked() {
                            keep = false;
                            match target {
                                Closing::Pane(id) => if let Some(i) = self.index(*id) { self.close(i); },
                                Closing::Window(id) => if let Some(w) = self.wins.iter().position(|w| w.id == *id) { self.close_win(w); },
                                Closing::App => {
                                    self.leaving = true;
                                    ctx.send_viewport_cmd(ViewportCommand::Close);
                                }
                            }
                        }
                        if duck::soft(ui, tr("Annulla")).clicked() {
                            keep = false;
                        }
                    });
                }
                Dialog::Broadcast { tab, command, targets, mute } => {
                    let count = targets.iter().filter(|t| t.selected).count();
                    pics::hero(ui, p, Art::Many, &tf!("Eseguire su {} macchine?", count), "");
                    ScrollArea::vertical().max_height(ctx.content_rect().height() * 0.4).show(ui, |ui| {
                        ui.label(RichText::new(command.as_str()).monospace());
                        for target in targets.iter() {
                            ui.label(format!("{} {}", if target.selected { "→" } else { "×" }, target.label));
                        }
                    });
                    if crate::capture::risky(command) && self.set.warn_risky {
                        ui.label(tr("Questo comando può cancellare dati o spegnere le macchine, e parte su tutte insieme."));
                        duck::check(ui, p, mute, tr("Non chiedere più per i comandi rischiosi"));
                    }
                    duck::answers(ui, |ui| {
                        if duck::danger(ui, p, tr("Esegui su tutte")).clicked() {
                            keep = false;
                            if *mute {
                                self.set.warn_risky = false;
                                self.save_settings();
                            }
                            self.broadcast(*tab, command, targets);
                        }
                        if duck::soft(ui, tr("Annulla")).clicked() {
                            keep = false;
                        }
                    });
                }
                Dialog::Icon { of, filter, focus } => {
                    let title = match of {
                        Whose::Tab(_) | Whose::Form => tr("Icona della scheda").to_owned(),
                        Whose::Group(g) => tf!("Icona del gruppo {}", g),
                    };
                    pics::hero(ui, p, Art::Look, &title, "");
                    if matches!(of, Whose::Group(_)) && !matches!(self.safe, Safe::Open(_)) {
                        duck::caption(ui, p, tr("Senza una cassaforte aperta vale fino alla chiusura di DuckTerm."));
                    }
                    let r = ui.add(duck::field(filter).hint_text(tr("Cerca: ubuntu, cisco, database…")).desired_width(f32::INFINITY));
                    if std::mem::take(focus) {
                        r.request_focus();
                    }
                    let now = match of {
                        Whose::Group(g) => self.group_icons().get(g).cloned(),
                        Whose::Tab(tab) => self.tabs.iter().find(|t| t.id == *tab).map(|t| match &t.page {
                            Page::Term(t) => t.s.profile.icon.clone(),
                            Page::Group(_) | Page::Start => String::new(),
                        }),
                        Whose::Form => Some(self.form.p.icon.clone()),
                    };
                    let mut pick = glyphs::pick(ui, p, filter, &now.unwrap_or_default(), 340.0);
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
                            Whose::Form => self.form.p.icon = id.into(),
                        }
                    }
                }
                Dialog::Disconnect(name) => {
                    pics::hero(ui, p, Art::Close, tr("Disconnettere con un comando in corso?"), tr("Il comando si interrompe a metà sulle macchine che non hanno finito, a meno che non giri in tmux o screen."));
                    duck::answers(ui, |ui| {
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
                    pics::hero(ui, p, Art::Groups, tr("Gruppo della sessione"), tr("Nome, nuovo o esistente. Se la connessione è salvata, resta in questo gruppo."));
                    let r = ui.add(duck::field(name).hint_text(tr("Switch di accesso")).desired_width(f32::INFINITY));
                    if std::mem::take(focus) {
                        r.request_focus();
                    }
                    let enter = r.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter));
                    duck::answers(ui, |ui| {
                        if (duck::primary(ui, p, tr("Aggiungi")).clicked() || enter) && !name.trim().is_empty() {
                            keep = false;
                            self.set_group(*tab, name.trim());
                        }
                        if duck::soft(ui, tr("Annulla")).clicked() {
                            keep = false;
                        }
                    });
                }
                Dialog::Update { version, admin } => {
                    pics::hero(ui, p, Art::Updates, &tf!("DuckTerm {} è pronto", version), "");
                    let open = self.tabs.iter().filter(|t| matches!(&t.page, Page::Term(x) if x.s.shared.status() == Status::Open)).count();
                    if open > 0 {
                        ui.label(tf!("Riavviando si chiudono le sessioni aperte ({}), con ciò che sta girando.", open));
                    }
                    duck::caption(ui, p, if *admin { tr("È un pacchetto di sistema: chiederà la password di amministratore.") } else { tr("Se aspetti, si installa da solo quando chiudi DuckTerm.") });
                    duck::answers(ui, |ui| {
                        if duck::primary(ui, p, tr("Riavvia ora")).clicked() {
                            keep = false;
                            // La password si chiede con la finestra ancora aperta: annullando non si perde nulla.
                            let ok = match self.updater.state() {
                                State::Ready(_, how @ How::Deb(_), next) => match update::apply(&how, &next) {
                                    Ok(()) => {
                                        self.updater.failed(String::new());
                                        self.settle_memory();
                                        update::restart(&how);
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
                Dialog::Remove { at, dir, entries, forever } => {
                    let one = entries.len() == 1;
                    pics::hero(ui, p, Art::Delete, &if one { tf!("Eliminare «{}»?", entries[0].name) } else { tf!("Eliminare {} elementi?", entries.len()) }, dir);
                    let here = matches!(at.end, crate::files::Machine::Here(_));
                    let file = one && !entries[0].dir;
                    ui.label(if !*forever && here {
                        tr("Gli elementi andranno nel cestino. Puoi annullare per 6 secondi.")
                    } else if !*forever {
                        tr("Dopo 6 secondi i file remoti e il contenuto delle cartelle verranno eliminati senza cestino.")
                    } else if file && here {
                        tr("Sparisce da questo computer. Non passa dal cestino.")
                    } else if file {
                        tr("Sparisce dalla macchina remota. Non c'è un cestino.")
                    } else if here {
                        tr("Spariscono da questo computer, le cartelle con tutto il contenuto. Non passano dal cestino.")
                    } else if entries.iter().any(|e| e.dir && !e.link) {
                        tr("Spariscono dalla macchina remota, le cartelle con tutto il contenuto. Non c'è un cestino.")
                    } else {
                        tr("Spariscono dalla macchina remota. Non c'è un cestino.")
                    });
                    duck::answers(ui, |ui| {
                        if duck::danger(ui, p, tr("Elimina")).clicked() || ui.input(|i| i.key_pressed(Key::Enter)) {
                            keep = false;
                            if *forever {
                                at.remove(std::mem::take(dir), std::mem::take(entries));
                            } else {
                                at.discard(std::mem::take(dir), std::mem::take(entries));
                            }
                        }
                        if duck::soft(ui, tr("Annulla")).clicked() {
                            keep = false;
                        }
                    });
                }
                Dialog::Info { art, title, text, counts } => {
                    pics::hero(ui, p, *art, title, "");
                    if let Some([new, replaced, kept]) = counts {
                        pics::tally(ui, p, &[(*new, tr("Nuove")), (*replaced, tr("Sostituite")), (*kept, tr("Lasciate com'erano"))]);
                    }
                    if !text.is_empty() {
                        ScrollArea::vertical().max_height(ctx.content_rect().height() * 0.5).show(ui, |ui| ui.label(text.as_str()));
                    }
                    ui.add_space(4.0);
                    duck::answers(ui, |ui| {
                        if duck::primary(ui, p, tr("Va bene")).clicked() || ui.input(|i| i.key_pressed(Key::Enter)) {
                            keep = false;
                        }
                    });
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
                1 => self.open(ctx, Profile::of(Kind::Local), None),
                2 if self.preferring => self.prefer(false),
                2 => self.ask_pane(self.active),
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
    (ui.ctx().content_rect().width() - 60.0).clamp(240.0, 480.0)
}

fn answer(tx: oneshot::Sender<Option<Vec<String>>>, v: Option<Vec<String>>) {
    let _ = tx.send(v);
}

/// La ricerca sta sopra al testo, in un angolo: la sessione non cambia misura. Vero se si chiude.
fn find_bar(ui: &Ui, p: &Palette, id: u64, t: &mut Term, room: egui::Rect) -> bool {
    let Some(f) = &mut t.v.find else { return false };
    let id = Id::unique(("cerca", id));
    let edge = if t.s.shared.recording().is_some() { 30.0 } else { 14.0 };
    let wide = (room.width() - edge - 180.0).clamp(60.0, 190.0);
    let (mut step, mut close) = (None, false);
    let frame = Frame::popup(ui.style()).inner_margin(Margin::symmetric(8, 5)).corner_radius(duck::PANEL);
    egui::Area::new(id).order(egui::Order::Middle).pivot(egui::Align2::RIGHT_TOP).fixed_pos(room.right_top() + vec2(-edge, 8.0)).constrain_to(room).show(ui.ctx(), |ui| {
        frame.show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 2.0;
                let r = ui.add(duck::field(&mut f.text).id(id.with("testo")).hint_text(tr("Cerca nello storico")).desired_width(wide).frame(Frame::NONE));
                if std::mem::take(&mut f.focus) {
                    r.request_focus();
                    let mut s = egui::text_edit::TextEditState::load(ui.ctx(), r.id).unwrap_or_default();
                    let all = egui::text::CCursorRange::two(egui::text::CCursor::new(0), egui::text::CCursor::new(f.text.chars().count()));
                    s.cursor.set_char_range(Some(all));
                    s.store(ui.ctx(), r.id);
                }
                let (enter, down) = ui.input(|i| (i.key_pressed(Key::Enter), i.modifiers.shift));
                if r.lost_focus() && enter {
                    r.request_focus();
                    step = Some(!down);
                } else if r.has_focus() {
                    ui.input(|i| step = if i.key_pressed(Key::ArrowUp) { Some(true) } else if i.key_pressed(Key::ArrowDown) { Some(false) } else { None });
                }
                close = (r.has_focus() || r.lost_focus()) && ui.input(|i| i.key_pressed(Key::Escape));
                // Il posto dei numeri c'è sempre: aprendoli non si muove nulla.
                let (at, _) = ui.allocate_exact_size(vec2(70.0, 20.0), Sense::hover());
                if let Some((now, n)) = f.count() {
                    let (text, c) = if n == 0 { (tr("Nessun risultato").to_string(), p.red) } else { (format!("{now} / {n}"), p.label_2) };
                    let mut job = egui::text::LayoutJob::simple_singleline(text, egui::FontId::proportional(11.5), c);
                    job.wrap = egui::text::TextWrapping::truncate_at_width(at.width() - 6.0);
                    let g = ui.painter().layout_job(job);
                    ui.painter().galley(at.right_center() - vec2(g.size().x + 6.0, g.size().y / 2.0), g, c);
                }
                let button = |ui: &mut Ui, tip: &str| {
                    let (r, resp) = ui.allocate_exact_size(egui::Vec2::splat(if duck::PHONE { 34.0 } else { 22.0 }), Sense::click());
                    resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, tip));
                    if resp.hovered() {
                        ui.painter().rect_filled(r, duck::CONTROL, p.bg_hover);
                    }
                    (r.center(), resp.on_hover_text(tip).on_hover_cursor(egui::CursorIcon::PointingHand))
                };
                for (up, tip) in [(true, tr("Precedente")), (false, tr("Successivo"))] {
                    let (c, b) = button(ui, tip);
                    duck::arrow(ui, c, if up { -1.0 } else { 1.0 }, p.label);
                    if b.clicked() {
                        step = Some(up);
                        f.focus = true;
                    }
                }
                let (c, b) = button(ui, tr("Chiudi"));
                panes::cross(ui, c, 3.0, if b.hovered() { p.red } else { p.label });
                close |= b.clicked();
            });
        });
    });
    if let Some(up) = step {
        t.v.step(&t.s, up);
        ui.ctx().request_repaint();
    }
    close
}

/// `Some(true)` confermato, `Some(false)` annullato.
fn two_passwords(ui: &mut Ui, p: &Palette, a: &mut String, b: &mut String, focus: &mut bool, ok: &str) -> Option<bool> {
    // Ogni etichetta sta vicina al suo campo, non a metà fra due.
    duck::caption(ui, p, tr("Password"));
    ui.add_space(-6.0);
    let r = duck::secret(ui, duck::field(a).desired_width(f32::INFINITY));
    if std::mem::take(focus) {
        r.request_focus();
    }
    let (first, next) = (r.id, r.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter)));
    duck::caption(ui, p, tr("Ripetila"));
    ui.add_space(-6.0);
    let r = duck::secret(ui, duck::field(b).desired_width(f32::INFINITY));
    if next {
        r.request_focus();
    }
    let enter = r.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter));
    let problem = if a.chars().count() < 8 {
        Some(tr("Almeno 8 caratteri; una frase di quattro parole è meglio"))
    } else if a != b {
        Some(tr("Le due password non coincidono"))
    } else {
        None
    };
    // Premuto Invio con qualcosa che non va, la tastiera resta sul campo da correggere.
    if enter && problem.is_some() {
        ui.memory_mut(|m| m.request_focus(if a.chars().count() < 8 { first } else { r.id }));
    }
    let late = problem.is_some() && b.chars().count() >= a.chars().count() && !b.is_empty();
    ui.label(RichText::new(problem.unwrap_or(" ")).size(11.0).color(if late { p.red } else { p.label_2 }));
    let mut out = None;
    duck::answers(ui, |ui| {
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

/// I tasti che una tastiera da telefono non ha: due file che riempiono la larghezza, le frecce
/// a croce sotto al pollice. Di traverso lo schermo è basso: una fila sola.
#[cfg(any(handheld, feature = "phone"))]
fn touch_keys(ui: &mut Ui, t: &mut Term, p: &Palette) {
    #[derive(Clone, Copy)]
    enum K {
        Press(Key),
        Put(&'static str),
        Ctrl,
        Alt,
    }
    use K::*;
    let all = [
        ("Esc", Press(Key::Escape)), ("|", Put("|")), ("/", Put("/")), ("-", Put("-")), ("~", Put("~")),
        ("Home", Press(Key::Home)), ("↑", Press(Key::ArrowUp)), (tr("Fine"), Press(Key::End)),
        ("Tab", Press(Key::Tab)), ("Ctrl", Ctrl), ("Alt", Alt), (tr("Pag↑"), Press(Key::PageUp)), (tr("Pag↓"), Press(Key::PageDown)),
        ("←", Press(Key::ArrowLeft)), ("↓", Press(Key::ArrowDown)), ("→", Press(Key::ArrowRight)),
    ];
    let per = if ui.available_width() > 620.0 { all.len() } else { all.len() / 2 };
    let size = vec2(ui.available_width() / per as f32, 38.0);
    ui.spacing_mut().item_spacing = egui::Vec2::ZERO;
    let mode = *t.s.screen.lock().mode();
    for row in all.chunks(per) {
        ui.horizontal(|ui| {
            for (name, k) in row {
                let (r, resp) = ui.allocate_exact_size(size, Sense::click());
                // Toccarli non deve togliere la tastiera alla console.
                t.v.hold |= resp.is_pointer_button_down_on() || resp.clicked();
                resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, *name));
                let on = matches!(k, Ctrl) && t.v.sticky_ctrl || matches!(k, Alt) && t.v.sticky_alt;
                let down = resp.is_pointer_button_down_on();
                let face = r.shrink2(vec2(2.0, 2.0));
                ui.painter().rect_filled(face, duck::CONTROL, if on { p.accent } else if down { p.bg_pressed } else { p.bg_field_alt });
                let tone = if on { p.on_accent } else { p.label };
                ui.painter().text(face.center(), egui::Align2::CENTER_CENTER, name, egui::FontId::proportional(if name.chars().count() > 3 { 11.0 } else { 13.5 }), tone);
                // Tenuto premuto si ripete, come su una tastiera vera.
                let mut hit = resp.clicked();
                if matches!(k, Press(_)) && down {
                    let (now, dt) = ui.input(|i| (i.time - i.pointer.press_start_time().unwrap_or(i.time), f64::from(i.stable_dt)));
                    let beat = |x: f64| ((x - 0.4) / 0.06).floor();
                    hit |= now > 0.4 && beat(now) != beat(now - dt).max(-1.0);
                    ui.ctx().request_repaint_after(Duration::from_millis(16));
                }
                if !hit {
                    continue;
                }
                match k {
                    Press(k) => {
                        let m = Modifiers { ctrl: std::mem::take(&mut t.v.sticky_ctrl), alt: std::mem::take(&mut t.v.sticky_alt), ..Modifiers::NONE };
                        if let Some(b) = keys::encode(*k, m, mode, false) {
                            t.v.type_bytes(&t.s, b);
                        }
                    }
                    Put(x) => t.v.type_bytes(&t.s, (*x).into()),
                    Ctrl => t.v.sticky_ctrl = !t.v.sticky_ctrl,
                    Alt => t.v.sticky_alt = !t.v.sticky_alt,
                }
            }
        });
    }
}

impl eframe::App for App {
    fn clear_color(&self, v: &egui::Visuals) -> [f32; 4] {
        v.panel_fill.gamma_multiply(duck::cover()).to_normalized_gamma_f32()
    }

    /// Ctrl+C in un terminale è un segnale, in un campo di testo è una copia: decide chi ha
    /// la tastiera, prima che egui veda gli eventi.
    fn raw_input_hook(&mut self, ctx: &Context, raw: &mut egui::RawInput) {
        #[cfg(target_os = "ios")]
        raw.events.extend(crate::handset::typed());
        if self.screen_locked {
            raw.dropped_files.clear();
            raw.hovered_files.clear();
            return;
        }
        if frame::one_grab(&mut self.late, &mut raw.events) {
            ctx.request_repaint();
        }
        frame::grab_edges(ctx, raw);
        let in_term = matches!(self.tabs.get(self.active), Some(Tab { id, page: Page::Term(_), .. }) if ctx.memory(|m| m.has_focus(view::focus_id(*id))));
        let asked = self.tabs.len() > 1 && matches!(self.tabs.get(self.active), Some(Tab { page: Page::Start, .. }));
        let in_page = !self.preferring && self.dialog.is_none() && !ctx.any_popup_open() && !self.wins.is_empty() && !asked;
        let mac = cfg!(target_os = "macos");
        let mut paste = false;
        raw.events.retain_mut(|e| {
            let Event::Key { key, pressed: true, modifiers: m, .. } = e else { return true };
            // Il gesto «indietro» chiude ciò che sta sopra; da una console lascia l'app aperta.
            if *key == Key::BrowserBack {
                if in_page {
                    #[cfg(target_os = "android")]
                    crate::handset::to_back();
                    return false;
                }
                *key = Key::Escape;
                return true;
            }
            // La vista distingue la copia dall'interruzione in base alla selezione.
            if in_term && matches!(key, Key::C | Key::V) {
                return true;
            }
            let shift_insert = *key == Key::Insert && m.matches_exact(Modifiers::SHIFT);
            let cmd = if mac {
                m.mac_cmd && !m.shift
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
            #[cfg(handheld)]
            if let Some(t) = crate::handset::clipboard() {
                raw.events.push(Event::Paste(t));
                return;
            }
            if !self.paste_files(ctx) {
                ctx.send_viewport_cmd(ViewportCommand::RequestPaste);
            }
            ctx.request_repaint();
        }
    }

    fn persist_egui_memory(&self) -> bool {
        false
    }

    fn on_exit(&mut self, #[cfg(not(target_os = "ios"))] _: Option<&eframe::glow::Context>) {
        self.save_history();
        self.settle_memory();
        stay::done();
        // Le copie a metà tolgono i loro pezzi prima che il programma sparisca.
        let moves: Vec<_> = self.tabs.iter().filter_map(|t| if let Page::Term(t) = &t.page { Some(t.s.shared.moves(|_| true)) } else { None }).flatten().filter(|m| m.end().is_none()).collect();
        moves.iter().for_each(|m| m.stop());
        let since = Instant::now();
        while moves.iter().any(|m| m.end().is_none()) && since.elapsed() < Duration::from_secs(2) {
            std::thread::sleep(Duration::from_millis(20));
        }
        for tab in &self.tabs {
            if let Page::Term(t) = &tab.page { t.s.disconnect(); }
        }
        crate::session::exit::settle();
        if let State::Ready(_, how, next) = self.updater.state() {
            // Il pacchetto di sistema chiede una password: solo se lo si è chiesto.
            if (self.restart || !matches!(how, How::Deb(_))) && update::apply(&how, &next).is_ok() && self.restart {
                update::restart(&how);
            }
        }
    }

    fn ui(&mut self, ui: &mut Ui, frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        // I tre pulsanti di macOS, in mezzo alla nostra barra; altrove non fa nulla.
        frame.set_traffic_lights_position(&ctx, egui::Rangef::new(0.0, duck::BAR), 12.0);
        let p = duck::window_palette(ui.visuals().dark_mode);
        self.poll_safe(&ctx);
        if self.screen_locked {
            if Self::shielded(true, &self.safe) {
                let grab = std::mem::take(&mut self.grab);
                CentralPanel::default().frame(Frame::new().fill(p.solid)).show(ui, |ui| self.lock_face(ui, &p, grab));
            } else {
                // Non inoltrare alla shell gli eventi del fotogramma di sblocco.
                self.screen_locked = false;
                self.awake = Instant::now();
                self.grab = true;
                ctx.request_repaint();
            }
            return;
        }
        self.doze(&ctx);
        self.ask_exit(&ctx);
        self.poll_probes(&ctx);
        self.revive(&ctx);
        self.shortcuts(&ctx);
        for tab in &mut self.tabs {
            if let Page::Term(t) = &mut tab.page && t.ask.as_ref().is_some_and(|(a, ..)| a.reply.is_closed()) {
                t.ask = None;
            }
        }
        for t in &mut self.tabs {
            if let Page::Group(g) = &mut t.page
                && g.busy()
            {
                g.poll();
                ctx.request_repaint_after(Duration::from_millis(80));
            }
        }

        Self::step_down(&mut self.tabs);
        self.check_guards();
        crate::agents::careful(self.set.warn_risky_agents && self.set.safe_mode);
        crate::agents::publish(Self::seats(&self.tabs, |g| Self::allowed(&self.safe, self.set.safe_mode, g)));
        self.watch_jobs(&ctx);

        #[cfg(target_os = "ios")]
        {
            let cut = ctx.input(|i| i.safe_area_insets()).0;
            let f = Frame::new().fill(p.solid);
            let low = cut.bottom.max(crate::handset::keyboard() / ctx.zoom_factor());
            Panel::top("stato").exact_size(cut.top).frame(f).show_separator_line(false).show(ui, |_| {});
            Panel::bottom("tastiera").exact_size(low).frame(f).show_separator_line(false).show(ui, |_| {});
            Panel::left("sinistra").exact_size(cut.left).frame(f).show_separator_line(false).show(ui, |_| {});
            Panel::right("destra").exact_size(cut.right).frame(f).show_separator_line(false).show(ui, |_| {});
        }
        #[cfg(target_os = "android")]
        {
            let (top, bottom) = crate::handset::insets(ctx.content_rect().height(), ctx.pixels_per_point());
            let f = Frame::new().fill(p.solid);
            Panel::top("stato").exact_size(top).frame(f).show_separator_line(false).show(ui, |_| {});
            Panel::bottom("tastiera").exact_size(bottom).frame(f).show_separator_line(false).show(ui, |_| {});
        }
        // La barra resta piena anche con la finestra trasparente.
        let bar = Frame::new().fill(p.solid).inner_margin(Margin::ZERO);
        Panel::top("barra").exact_size(duck::BAR).frame(bar).show_separator_line(false).show(ui, |ui| self.top_bar(ui, &p));
        if self.screen_locked {
            CentralPanel::default().frame(Frame::new().fill(p.solid)).show(ui, |_| {});
            return;
        }
        // Un po' d'aria fra la barra e quello che c'è sotto.
        let body = Frame::new().fill(p.bg_content).inner_margin(Margin { top: 3, ..Margin::ZERO });
        CentralPanel::default().frame(body).show(ui, |ui| if self.preferring { self.settings_page(ui, &p) } else { self.panes(ui, &p) });
        if self.settle && !self.preferring && !ctx.input(|i| i.pointer.any_down()) {
            self.settle = false;
            self.save_settings();
        }
        self.drag_step(&ctx, &p);
        self.cargo_step(&ctx, &p);
        self.opened_news();
        // Se nessuno ascolta la tastiera (un menu chiuso, un clic su un tasto) torna alla console.
        // Su Android vorrebbe dire far salire la tastiera da sola.
        // Una domanda può essere di un altro riquadro: finché è aperta, ciò che si scrive non va alla console.
        // Quella di una sessione che sta sotto aspetta che si esca dalle impostazioni.
        let asked = !self.preferring && self.ask(&ctx, &p);
        if !duck::PHONE
            && !self.preferring
            && !asked
            && self.dialog.is_none()
            && ctx.memory(|m| m.focused()).is_none()
            && !egui::Popup::is_any_open(&ctx)
            && !ctx.input(|i| i.pointer.any_down())
        {
            self.grab = true;
        }
        self.dialogs(&ctx, &p);
        self.motion.finish(&ctx);
        #[cfg(handheld)]
        {
            // Nessuno scrive più: la tastiera se ne va.
            let (key, now) = (Id::unique("si scrive"), ctx.output(|o| o.ime.is_some()));
            let was = ctx.data_mut(|d| std::mem::replace(d.get_temp_mut_or_default::<bool>(key), now));
            if was && !now {
                crate::handset::hide_keyboard();
            }
            #[cfg(target_os = "ios")]
            {
                if now && !was {
                    crate::handset::show_keyboard();
                }
                // Winit aprirebbe la sua, che perde Invio.
                ctx.output_mut(|o| o.ime = None);
            }
        }
        #[cfg(handheld)]
        ctx.output(|o| {
            for c in &o.commands {
                if let egui::OutputCommand::CopyText(t) = c {
                    crate::handset::set_clipboard(t);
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
        self.remember(&ctx);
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::Reach;

    pub(super) fn empty_app(ctx: &Context) -> App {
        let logo = ctx.load_texture("test", egui::ColorImage::example(), Default::default());
        App::empty(Default::default(), Safe::None, [logo.clone(), logo], Default::default(), None)
    }

    pub(super) fn tab(id: u64, group: &str, kind: Kind, host: &str) -> Tab {
        let p = Profile { host: host.into(), command: "sh".into(), group: group.into(), ..Profile::of(kind) };
        let mut s = Session::resume(&Context::default(), p.clone(), vec![], 10, schemes::pick("", true), b"", true);
        s.profile = p;
        if kind == Kind::Local {
            s.shared.set_token(format!("gettone {id}"));
        }
        let page = Page::Term(Box::new(Term { private: false, s, v: View::default(), ask: None, group: group.into(), leads: None, chain: vec![], parked: true, files: Default::default(), links: Default::default(), back: Back::default(), log: None, kept: Instant::now(), wipe: None }));
        Tab { id, page, done: None }
    }

    /// Chiudere e riaprire la tastiera a ogni tocco di Ctrl: succede se la console perde il fuoco, anche
    /// se lo riprende nello stesso fotogramma.
    #[cfg(any(handheld, feature = "phone"))]
    #[test]
    fn the_key_bar_never_disturbs_the_keyboard() {
        use eframe::egui::{Event, PointerButton, RawInput, Rect, pos2};
        let ctx = Context::default();
        let mut slot = tab(1, "", Kind::Local, "");
        let Page::Term(t) = &mut slot.page else { unreachable!() };
        let (set, scheme, hist) = (crate::model::Settings { suggest: false, ..Default::default() }, schemes::pick("", true), History::default());
        let mut time = 0.0;
        let mut frame = |t: &mut Term, events: Vec<Event>, grab: bool| {
            time += 0.02;
            let input = RawInput { time: Some(time), events, screen_rect: Some(Rect::from_min_size(egui::Pos2::ZERO, vec2(390.0, 600.0))), ..Default::default() };
            let mut out = ctx.run_ui(input, |ui| {
                Panel::bottom(Id::unique("tasti")).show(ui, |ui| touch_keys(ui, t, &duck::palette(true)));
                CentralPanel::default().show(ui, |ui| drop(t.v.show(ui, 1, &t.s, "", &set, &scheme, &hist, grab)));
            });
            out.textures_delta.clear();
            let ime = out.platform_output.ime;
            (ime.is_some(), ime.is_some_and(|i| i.should_interrupt_composition))
        };
        frame(t, vec![], true);
        for _ in 0..3 {
            frame(t, vec![], false);
        }
        let press = |pos, pressed| Event::PointerButton { pos, button: PointerButton::Primary, pressed, modifiers: Modifiers::NONE };
        // Tutta la barra: Ctrl, e ogni altro tasto.
        let mut lit = 0;
        for y in [530.0, 575.0] {
            for x in (24..390).step_by(48) {
                let at = pos2(x as f32, y);
                let was = t.v.sticky_ctrl;
                for events in [vec![Event::PointerMoved(at), press(at, true)], vec![], vec![press(at, false), Event::PointerGone], vec![]] {
                    assert_eq!(frame(t, events, false), (true, false), "{x} {y}");
                }
                lit += usize::from(t.v.sticky_ctrl && !was);
            }
        }
        assert_eq!(lit, 1, "Ctrl si è acceso una volta");
        // Un programma che nasconde il cursore non chiude la tastiera.
        let mut parser = alacritty_terminal::vte::ansi::Processor::<alacritty_terminal::vte::ansi::StdSyncHandler>::new();
        parser.advance(&mut *t.s.screen.lock(), b"\x1b[?25l");
        assert_eq!(frame(t, vec![], false), (true, false));
    }

    #[test]
    fn privato_tab_names_include_environment_and_transport_warning() {
        for kind in [Kind::Telnet, Kind::Raw, Kind::Ssh] {
            let mut slot = tab(3, "lab", kind, "host");
            let Page::Term(t) = &mut slot.page else { unreachable!() };
            t.s.profile.name = "node".into();
            t.s.profile.environment = "prod".into();
            let label = t.s.profile.inventory_label();
            let name = panes::describe(&slot, &duck::window_palette(true)).0;
            assert!(name.ends_with(&label));
            assert_eq!(name.starts_with('⚠'), kind != Kind::Ssh);
        }
    }

    #[test]
    fn privato_group_omits_only_its_members_from_restore() {
        let mut tabs = [tab(1, "lab", Kind::Local, ""), tab(2, "prod", Kind::Local, "")];
        App::privatize(&mut tabs, "lab");
        assert!(!tabs[0].restorable());
        assert!(tabs[1].restorable());
        assert!(App::private_group(&tabs, "lab"));
        assert!(App::private_group(&tabs, ""));
        assert!(!App::private_group(&tabs, "prod"));
    }

    #[test]
    fn privato_sessione_privata_non_e_ripristinabile() {
        let mut t = tab(1, "lab", Kind::Ssh, "host");
        let Page::Term(term) = &mut t.page else { unreachable!() };
        assert!(!term.private);
        App::make_private(term);
        assert!(term.private);
        // Il passaggio è irreversibile: una seconda volta non cambia nulla.
        App::make_private(term);
        assert!(term.private);
        assert!(!t.restorable());
        // Un'altra sessione resta normale.
        let other = tab(2, "prod", Kind::Ssh, "other");
        assert!(other.restorable());
    }

    #[test]
    fn privato_attivo_distinto_dal_default() {
        let mut tabs = vec![tab(1, "lab", Kind::Local, ""), tab(2, "prod", Kind::Local, "")];
        let Page::Term(lab) = &mut tabs[0].page else { unreachable!() };
        App::make_private(lab);
        assert!(App::private_group(&tabs, "lab"));
        assert!(!App::private_group(&tabs, "prod"));
        // La sessione attiva privata si propaga alle nuove schede, quella normale no.
        assert!(App::opens_private(false, false, Some(0), &tabs, &Profile::of(Kind::Local)));
        assert!(!App::opens_private(false, false, Some(1), &tabs, &Profile::of(Kind::Local)));
    }

    #[test]
    fn privato_default_per_le_nuove_sessioni() {
        let p = Profile { group: "lab".into(), ..Profile::of(Kind::Local) };
        let tabs = vec![tab(1, "prod", Kind::Local, "")];
        assert!(App::opens_private(true, false, None, &tabs, &p));
        assert!(!App::opens_private(false, false, None, &tabs, &p));
        // Un gruppo privato vale per le nuove connessioni del gruppo.
        let mut tabs = vec![tab(1, "lab", Kind::Local, "")];
        App::privatize(&mut tabs, "lab");
        assert!(App::opens_private(false, false, None, &tabs, &p));
        // Riaprire una scheda esistente non la cambia modalità, nemmeno col default.
        assert!(!App::opens_private(true, true, None, &tabs, &p));
    }

    #[test]
    fn privato_l_indicatore_non_promette_troppo() {
        use super::Privacy;
        assert_eq!(Privacy::of(false, false), Privacy::Off);
        // Private le prossime, non quella che si ha davanti.
        assert_eq!(Privacy::of(false, true), Privacy::Next);
        assert_eq!(Privacy::of(true, false), Privacy::On);
        assert_eq!(Privacy::of(true, true), Privacy::On);
    }

    #[test]
    fn privato_default_salva_con_le_preferenze() {
        let mut s = Settings::default();
        assert!(!s.private_new);
        s.private_new = true;
        let back: Settings = serde_json::from_str(&serde_json::to_string(&s).unwrap()).unwrap();
        assert!(back.private_new);
        // Le preferenze di prima non hanno il campo.
        let old: Settings = serde_json::from_str("{}").unwrap();
        assert!(!old.private_new);
    }

    #[test]
    fn privato_screen_stays_closed_until_authenticated() {
        assert!(App::shielded(true, &Safe::Locked));
        assert!(App::shielded(true, &Safe::None));
        assert!(!App::shielded(false, &Safe::Locked));
    }

    #[test]
    fn one_active_local_job_needs_confirmation_but_an_idle_shell_does_not() {
        let t = tab(10, "lab", Kind::Local, "");
        let Page::Term(term) = &t.page else { unreachable!() };
        term.s.shared.set_status(Status::Open);
        assert!(!App::at_risk(&t));
        let claim = term.s.shared.claim().unwrap();
        assert!(App::at_risk(&t));
        drop(claim);
        assert!(!App::at_risk(&t));
        term.s.shared.set_status(Status::Closed(None));
        assert!(!App::at_risk(&t));
    }

    #[test]
    fn local_startup_restore_must_be_explicit_and_current() {
        let mut p = Profile::of(Kind::Local);
        p.name = "lab".into();
        p.startup.enabled = true;
        p.startup.lines = "pwd".into();
        assert!(!App::allow_restore(&p, &[p.clone()]));
        p.startup.restore = true;
        assert!(!App::allow_restore(&p, &[]));
        assert!(App::allow_restore(&p, &[p.clone()]));
        let mut changed = p.clone();
        changed.startup.lines = "date".into();
        assert!(!App::allow_restore(&p, &[changed]));
        let mut missing = p.clone();
        missing.cwd = "/missing/startup-location".into();
        assert!(!App::allow_restore(&p, &[missing]));
        let mut disabled = p.clone();
        disabled.off = true;
        assert!(!App::allow_restore(&p, &[disabled]));
    }

    #[test]
    fn agents_require_an_open_vault() {
        let (_, rx) = mpsc::channel();
        for safe in [Safe::None, Safe::Locked, Safe::Working(rx)] {
            assert_eq!(App::reach(&safe, "web"), Reach::Never);
        }
    }

    #[test]
    fn one_orchestrator_per_group_and_only_while_it_stays() {
        let mut tabs = [tab(1, "web", Kind::Local, ""), tab(2, "web", Kind::Local, ""), tab(3, "web", Kind::Ssh, "srv")];
        for t in &mut tabs[..2] {
            let Page::Term(x) = &mut t.page else { unreachable!() };
            x.s.profile.command = "agent:claude".into();
        }
        let sees = |tabs: &[Tab], id: u64| -> (bool, Vec<bool>) {
            let me = format!("gettone {id}");
            let s = App::seats(tabs, |_| Reach::Ask).into_iter().find(|s| s.me.token().as_ref() == Some(&me)).unwrap();
            (s.leads, s.peers.iter().map(|p| p.agent).collect())
        };
        assert_eq!(sees(&tabs, 1), (false, vec![false]), "un agente non vede gli altri");
        App::lead(&mut tabs, 1);
        assert_eq!(sees(&tabs, 1), (true, vec![true, false]));
        assert_eq!(sees(&tabs, 2), (false, vec![false]));
        App::lead(&mut tabs, 2);
        assert_eq!((sees(&tabs, 1).0, sees(&tabs, 2).0), (false, true), "ce n'è uno solo");
        for g in ["db", "web"] {
            let Page::Term(x) = &mut tabs[1].page else { unreachable!() };
            x.group = g.into();
            App::step_down(&mut tabs);
            assert!(!sees(&tabs, 2).0, "uscito dal gruppo non lo riprende");
        }
        App::lead(&mut tabs, 1);
        App::lead(&mut tabs, 1);
        assert!(!sees(&tabs, 1).0);
    }

    #[test]
    fn a_settings_file_alone_cannot_disarm_the_guards() {
        // Ciò che scriverebbe un altro programma nel file delle preferenze.
        let mut set: Settings = serde_json::from_str(r#"{"safe_mode":false,"warn_risky_agents":false}"#).unwrap();
        let mut eased = std::collections::BTreeSet::new();
        assert_eq!(App::unconfirmed(&mut set, &eased), (vec![SAFE_MODE, AGENT_RISK], vec![]));
        eased.insert(SAFE_MODE.to_string());
        assert_eq!(App::unconfirmed(&mut set, &eased), (vec![AGENT_RISK], vec![]));
        // Riaccesa: la vecchia conferma se ne va, o basterebbe riscrivere il file.
        set.safe_mode = true;
        set.warn_risky_agents = true;
        assert_eq!(App::unconfirmed(&mut set, &eased), (vec![], vec![SAFE_MODE]));
    }

    #[test]
    fn safe_mode_off_never_opens_a_locked_vault() {
        for on in [true, false] {
            assert_eq!(App::allowed(&Safe::Locked, on, "web"), Reach::Never);
            assert_eq!(App::allowed(&Safe::None, on, "web"), Reach::Never);
        }
        assert!(crate::model::Settings::default().safe_mode);
    }

    #[test]
    fn an_agent_sees_every_console_of_its_group_but_never_the_common_shell() {
        let mut tabs = vec![
            tab(1, "web", Kind::Local, ""),
            tab(2, "web", Kind::Ssh, "srv"),
            tab(3, "web", Kind::Serial, ""),
            tab(4, "web", Kind::Local, ""),
            tab(5, "web", Kind::Telnet, "sw"),
            tab(6, "db", Kind::Ssh, "altro"),
            Tab { id: 7, page: Page::Group(Box::new(Group::new("web".into()))), done: None },
            Tab { id: 8, page: Page::Group(Box::new(Group::new(String::new()))), done: None },
        ];
        let kinds = |tabs: &[Tab], id: u64| -> Vec<&str> {
            let me = format!("gettone {id}");
            let all = App::seats(tabs, |_| Reach::Ask);
            assert_eq!(all.len(), 2, "solo le shell di questo computer hanno un agente");
            all.iter().find(|s| s.me.token().as_ref() == Some(&me)).unwrap().peers.iter().map(|p| p.kind).collect()
        };
        assert_eq!(kinds(&tabs, 1), [Kind::Ssh, Kind::Serial, Kind::Local, Kind::Telnet].map(Kind::label));
        // Portata fuori dal gruppo non vede più niente; in un altro vede quello.
        for (group, sees) in [("", vec![]), ("db", vec!["SSH"])] {
            let Page::Term(t) = &mut tabs[0].page else { unreachable!() };
            t.group = group.into();
            assert_eq!(kinds(&tabs, 1), sees);
        }
        assert_eq!(kinds(&tabs, 4).len(), 3);
    }
}
