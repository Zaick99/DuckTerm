//! Finestre divise in riquadri, e tutto quello che si fa trascinando: riordinare le schede,
//! dividere, spostare, scambiare, staccare, ridimensionare, mettere in un gruppo.

use crate::lang::tr;
use crate::tf;
use eframe::egui::{
    self, Color32, Context, CursorIcon, FontId, Frame, Id, Key, LayerId, Margin, Order, Panel, Pos2, Rect, Sense, Stroke, StrokeKind, Ui, UiBuilder, Vec2, pos2, vec2,
};

use super::{App, Dialog, Page, Safe, Tab, Whose};
use crate::duck::{self, Palette};
use crate::form::GroupZone;
use crate::glyphs;
use crate::motion::{self, Style};
use crate::layout::{Divider, Node, Side, Snap};
use crate::model::{Kind, Profile};
use crate::term::Status;
use crate::vault::{Fav, Star};

/// Una scheda in alto: uno o più riquadri, ognuno con la sua `Tab`.
pub struct Win {
    pub id: u64,
    pub root: Node,
    /// L'ultimo riquadro usato, quello che torna scegliendo la scheda.
    pub focus: u64,
    /// Il riquadro ingrandito a tutta la finestra.
    pub big: Option<u64>,
    /// Griglia di un gruppo: il carattere si stringe finché nei riquadri stanno 80 colonne.
    pub fit: bool,
}

impl Win {
    pub fn one(id: u64) -> Self {
        Win { id, root: Node::Pane(id), focus: id, big: None, fit: false }
    }
}

/// Quanto prende la console del gruppo, sotto alle altre.
const COMMON: f32 = 0.34;

/// Cosa si sta trascinando.
#[derive(Clone, PartialEq)]
pub enum Thing {
    Win(u64),
    Pane(u64),
    /// Una connessione dell'elenco, per nome.
    Saved(String),
    /// Qualcosa della pagina iniziale che non è salvato: una shell, un agente, un indirizzo.
    New(Box<Profile>),
    /// Un gruppo intero, per nome.
    Team(String),
}

impl Thing {
    /// Non ha ancora una scheda: si aprirà lasciandola.
    fn unopened(&self) -> bool {
        matches!(self, Thing::Saved(_) | Thing::New(_) | Thing::Team(_))
    }

    /// Come sta fra i preferiti. Un indirizzo scritto a mano non ci va: prima si salva.
    pub(super) fn star(&self) -> Option<Star> {
        match self {
            Thing::Saved(name) => Some((Fav::Saved, name.clone())),
            Thing::Team(g) => Some((Fav::Group, g.clone())),
            Thing::New(q) => (q.kind == Kind::Local).then(|| (Fav::Local, q.command.clone())),
            Thing::Win(_) | Thing::Pane(_) => None,
        }
    }
}

/// Un confine preso, e com'erano i riquadri in quel momento.
pub struct Grip {
    win: u64,
    root: Node,
    lines: Vec<Divider>,
}

pub struct Drag {
    pub thing: Thing,
    face: Face,
    /// Dove la si è presa, dal suo angolo: lì resta il cursore finché non la si lascia.
    hold: Vec2,
    wide: f32,
    /// Appena presa: il suo posto è già vuoto, non si apre piano.
    pub fresh: bool,
    /// Col dito, finché si resta sulla barra si scorrono le schede.
    left_bar: bool,
    /// Quando la si è presa.
    since: f64,
    /// La scheda della fila a cui si sta agganciando, da quando, e se è già presa.
    hook: Option<(u64, f64, bool)>,
    /// Dove finirebbe lasciandola adesso: i riquadri si dispongono già così.
    drop: Option<Drop>,
    /// Prima di quale scheda si apre lo spazio.
    gap: Option<Option<u64>>,
}

impl Drag {
    /// La scheda tolta dalla fila finché la si porta in giro.
    pub fn lifted(&self) -> Option<u64> {
        match self.thing {
            Thing::Win(w) if self.left_bar => Some(w),
            _ => None,
        }
    }
}

/// Come si presenta una scheda in alto.
#[derive(Clone)]
pub struct Face {
    name: String,
    icon: String,
    /// Il segno di chi non ha un'icona, quando la scheda è stretta.
    sign: char,
    dot: Option<Color32>,
    /// Un comando finito che non si è ancora visto: se con errori, e quando.
    done: Option<(bool, f64)>,
    /// Il gruppo di cui è la scheda, se è di uno intero.
    pub group: Option<String>,
    /// Dentro c'è un agente che può usare le altre schede.
    pub agent: bool,
    /// Dirige gli altri agenti del suo gruppo.
    leads: bool,
}

impl Face {
    fn lead(&self) -> f32 {
        if !self.icon.is_empty() { 26.0 } else if self.done.is_some() { 18.0 } else if self.dot.is_some() { 14.0 } else { 0.0 }
    }

    /// Il nome, e accanto se c'è un agente.
    fn job(&self, fg: Color32, accent: Color32) -> egui::text::LayoutJob {
        let mut j = egui::text::LayoutJob::default();
        j.append(&self.name, 0.0, egui::TextFormat::simple(FontId::proportional(duck::NOTE), fg));
        if self.leads {
            j.append("\u{f01a5}", 8.0, egui::TextFormat { valign: egui::Align::Center, ..egui::TextFormat::simple(duck::glyph(13.0), accent) });
            j.append(tr("orchestratore"), 4.0, egui::TextFormat::simple(FontId::proportional(duck::NOTE), accent));
        } else if self.agent {
            j.append(&format!("● {}", tr("agente")), 8.0, egui::TextFormat::simple(FontId::proportional(duck::NOTE), accent));
        }
        j
    }

    fn text(&self, ui: &Ui, fg: Color32) -> std::sync::Arc<egui::Galley> {
        let accent = duck::palette(ui.visuals().dark_mode).accent_text;
        ui.fonts_mut(|f| f.layout_job(self.job(fg, accent)))
    }

    fn width_in(&self, ctx: &Context) -> f32 {
        let text = ctx.fonts_mut(|f| f.layout_job(self.job(Color32::WHITE, Color32::WHITE)).size().x);
        (text + self.lead() + 54.0).max(84.0)
    }

    pub fn width(&self, ui: &Ui) -> f32 {
        (self.text(ui, Color32::WHITE).size().x + self.lead() + 54.0).max(84.0)
    }

    /// Con meno spazio di `width` il nome lascia il posto alla sola icona.
    pub fn paint(&self, ui: &Ui, p: &Palette, r: Rect, on: bool, hover: bool) {
        let name = ((r.width() - TIGHT) / (self.width(ui) - TIGHT).min(22.0)).clamp(0.0, 1.0);
        duck::lit(ui, p, r.shrink2(vec2(2.0, 4.0)), p.accent, on, hover);
        let icon = Rect::from_center_size(r.left_center() + vec2(24.0, 0.0), Vec2::splat(18.0));
        if !self.icon.is_empty() {
            glyphs::paint(ui, &self.icon, icon.shrink(1.0));
        }
        let c = self.done.map(|d| if d.0 { p.red } else { p.accent }).or(self.dot);
        if let Some(c) = c {
            let at = if self.icon.is_empty() && name > 0.0 { r.left_center() + vec2(19.0, 0.0) } else { icon.right_bottom() - vec2(1.0, 1.0) };
            if let Some((bad, since)) = self.done {
                // Più grande del solito punto, con dentro com'è andata.
                let k = motion::slide(ui.ctx(), Id::unique(("finito", since.to_bits())), 0.0, 1.0, 0.35, motion::back);
                let v = |x: f32, y: f32| at + vec2(x, y) * k;
                ui.painter().circle_filled(at, 7.5 * k, p.solid);
                ui.painter().circle_filled(at, 6.0 * k, c);
                let line = Stroke::new(1.5_f32 * k, p.on_accent);
                if bad {
                    ui.painter().line_segment([v(0.0, -3.0), v(0.0, 0.8)], line);
                    ui.painter().circle_filled(v(0.0, 2.8), 0.9 * k, p.on_accent);
                } else {
                    // Il ritorno del prompt non certifica il successo: un punto, non una spunta.
                    ui.painter().circle_filled(at, 1.8 * k, p.on_accent);
                }
            } else {
                // Il bordo scuro serve solo a staccarlo da un'icona.
                if at != r.left_center() + vec2(19.0, 0.0) {
                    duck::mark(ui, at, 10.0, p.solid);
                }
                duck::mark(ui, at, 7.0, c);
            }
        }
        let fg = if on { p.accent_text } else { p.label_2 };
        let paint = ui.painter().with_clip_rect(r.intersect(ui.clip_rect()));
        if self.icon.is_empty() && name < 1.0 {
            paint.text(icon.center(), egui::Align2::CENTER_CENTER, self.sign, FontId::proportional(14.0), fg.gamma_multiply(1.0 - name));
        }
        let k = name * name;
        let mut job = self.job(fg.gamma_multiply(k), p.accent_text.gamma_multiply(k));
        // La croce si vede solo su quella attiva o sotto il mouse, che sono larghe.
        let end = if r.width() < self.width(ui) - 1.0 { 10.0 } else { 0.0 };
        job.wrap = egui::text::TextWrapping::truncate_at_width((r.width() - 16.0 - self.lead() - end).max(1.0));
        let g = ui.painter().layout_job(job);
        paint.galley(r.left_center() + vec2(16.0 + self.lead(), -g.size().y / 2.0), g, fg);
    }
}

/// Quanto ci si ferma sulla scheda di una console sola prima che le due facciano un gruppo.
const REST: f64 = 0.22;

#[derive(Clone, PartialEq, Debug)]
enum Drop {
    /// Una scheda propria, prima di quella indicata o in fondo.
    Strip(Option<u64>),
    Side(u64, Side),
    Edge(Side),
    /// Fra due vicini, o da un lato di entrambi.
    Pair(u64, u64, Option<Side>),
    Swap(u64),
    /// Il gruppo salvato di una connessione dell'elenco.
    Group(String),
    /// Dentro la scheda di un gruppo, solo per ora.
    Join(String),
    /// Sulla scheda di una console sola: le due fanno un gruppo.
    Meet(u64),
    /// Dai lati della pagina iniziale: si apre da sola, al posto della pagina.
    Alone(Side),
    /// Su un gruppo della pagina iniziale: si apre lì dentro.
    Into(String),
    /// Fra i preferiti, prima di quello indicato o in fondo.
    Star(Option<Star>),
}

/// Un posto fra i preferiti: davanti a chi, e la barra che lo segna.
pub(super) struct Slot {
    before: Option<Star>,
    bar: [Pos2; 2],
    /// È già lì.
    pub(super) same: bool,
}

/// Dove sono finite le cose nell'ultimo fotogramma: serve a capire dove si lascia.
#[derive(Default)]
pub struct Zones {
    pub bar: Option<Rect>,
    pub strip: Vec<(u64, Rect)>,
    content: Option<Rect>,
    panes: Vec<(u64, Rect)>,
    pub groups: Vec<GroupZone>,
    /// I gruppi della pagina iniziale.
    pub tiles: Vec<GroupZone>,
    /// I suoi preferiti, e dove si lascia ciò che lo diventa.
    pub stars: Vec<(Star, Rect)>,
    pub top: Option<Rect>,
    /// I cassetti dei file e le loro cartelle.
    /// Le cartelle che si vedono, con la scheda che le mostra.
    pub files: Vec<(u64, super::files::Perch)>,
    /// Dove si vede ogni riquadro adesso, mentre scivola al suo posto.
    shown: Vec<(u64, Rect)>,
    moving: bool,
    /// Sul telefono, la console a cui vanno i tasti in fondo allo schermo.
    #[cfg(any(handheld, feature = "phone"))]
    keys: Option<u64>,
    /// La finestra dell'ultimo fotogramma, e il suo posto nella fila.
    win: Option<(u64, usize)>,
    /// Trascinamento annullato: finché non si alza il dito non ne comincia un altro.
    stuck: bool,
    grip: Option<Grip>,
    /// La scheda appena lasciata, da dove e da quando: raggiunge il suo posto.
    pub landing: Option<(u64, Pos2, f64)>,
    /// La scheda sotto il mouse.
    pub over: Option<u64>,
    /// Le schede in fila, e quelle chiuse che si stringono: dopo quale stavano, da quando.
    pub faces: Vec<(u64, Face)>,
    leaving: Vec<(Option<u64>, Face, f32, f64)>,
}

impl Zones {
    pub fn panes(&self) -> &[(u64, Rect)] {
        &self.panes
    }
}

/// Una connessione dell'elenco non ha ancora un riquadro: nell'anteprima tiene questo.
const UNBORN: u64 = 0;
/// Quanto sono tondi i riquadri, e quanto stanno staccati dalla finestra.
const ROUND: f32 = 4.0;
const EDGE: f32 = 4.0;

/// La scheda ridotta alla sola icona.
const TIGHT: f32 = 48.0;

const HEAD: f32 = if duck::PHONE { 28.0 } else { 22.0 };
/// La fila dei nomi, quando sul telefono si vede un riquadro per volta.
const PASS: f32 = 38.0;
/// La stessa, quando resta posto per poche righe.
const THIN: f32 = 24.0;

/// Nome, stato e icona di una scheda o di un riquadro.
pub fn describe(t: &Tab, p: &Palette) -> (String, Option<Color32>, String) {
    match &t.page {
        Page::Start => (tr("Apri").into(), None, String::new()),
        Page::Group(g) => (
            if g.name.is_empty() { tr("❯ Tutte").into() } else { format!("❯ {}", g.name) },
            g.busy().then_some(p.accent),
            String::new(),
        ),
        Page::Term(t) => {
            let q = &t.s.profile;
            let name = if q.name.is_empty() { t.s.shared.title().unwrap_or_else(|| q.title()) } else { q.inventory_label() };
            let name = if matches!(q.kind, crate::model::Kind::Telnet | crate::model::Kind::Raw) {
                format!("⚠ {} · {name}", tr("Non cifrato"))
            } else {
                name
            };
            let dot = match t.s.shared.status() {
                _ if t.ask.is_some() || t.s.shared.has_ask() => p.accent,
                Status::Connecting => p.accent,
                Status::Open => p.green,
                Status::Closed(None) => p.label_3,
                Status::Closed(Some(_)) => p.red,
            };
            let icon = if glyphs::all().iter().any(|g| g.id == q.icon) { q.icon.clone() } else { String::new() };
            (name, Some(dot), icon)
        }
    }
}

pub fn cut(name: &str, most: usize) -> String {
    if name.chars().count() > most { name.chars().take(most - 1).chain(['…']).collect() } else { name.into() }
}

pub fn cross(ui: &Ui, c: Pos2, half: f32, color: Color32) {
    let s = Stroke::new(1.25_f32, color);
    ui.painter().line_segment([c + vec2(-half, -half), c + vec2(half, half)], s);
    ui.painter().line_segment([c + vec2(-half, half), c + vec2(half, -half)], s);
}

/// Uno schermo da telefono, comunque lo si tenga: un tablet ha posto per la griglia del computer.
fn small(ctx: &Context) -> bool {
    duck::PHONE && ctx.content_rect().size().min_elem() < 600.0
}

/// Cosa si è scelto dal menu di un riquadro.
#[derive(Default)]
struct Chosen {
    deed: Option<super::Deed>,
    big: bool,
    alone: bool,
    close: bool,
}

impl App {
    /// La finestra che contiene la scheda attiva.
    pub(super) fn win(&self) -> usize {
        let id = self.tabs.get(self.active).map_or(0, |t| t.id);
        self.wins.iter().position(|w| w.root.has(id)).unwrap_or(0)
    }

    /// Una finestra con le sole aperture rapide.
    pub(super) fn blank(&self, w: &Win) -> bool {
        w.root.panes().into_iter().all(|id| self.index(id).is_some_and(|i| matches!(self.tabs[i].page, Page::Start)))
    }

    pub(super) fn index(&self, id: u64) -> Option<usize> {
        self.tabs.iter().position(|t| t.id == id)
    }

    /// Una finestra con quel riquadro solo. Il nome della scheda può essere già di un'altra
    /// finestra, da cui il riquadro è uscito: due uguali si ruberebbero i clic.
    fn own(&mut self, id: u64) -> Win {
        let mut win = Win::one(id);
        if self.wins.iter().any(|w| w.id == id) {
            self.next += 1;
            win.id = self.next;
        }
        win
    }

    pub(super) fn go_win(&mut self, w: usize) {
        if let Some(i) = self.wins.get(w).and_then(|w| self.index(w.focus)) {
            self.go(i);
        }
    }

    pub(super) fn close_win(&mut self, w: usize) {
        let Some(ids) = self.wins.get(w).map(|w| w.root.panes()) else { return };
        for id in ids {
            if let Some(i) = self.index(id) {
                self.close(i);
            }
        }
    }

    /// Toglie un riquadro dalla sua finestra; la finestra vuota sparisce.
    pub(super) fn detach(&mut self, id: u64) {
        let Some(w) = self.wins.iter().position(|w| w.root.has(id)) else { return };
        let win = &mut self.wins[w];
        match std::mem::replace(&mut win.root, Node::Pane(0)).without(id) {
            Some(root) => {
                win.root = root;
                if win.focus == id {
                    win.focus = win.root.panes()[0];
                }
                if win.big == Some(id) {
                    win.big = None;
                }
            }
            None => drop(self.wins.remove(w)),
        }
    }

    /// Quella scelta, o la più usata fra le sue macchine.
    pub(super) fn group_icon(&self, g: &str) -> String {
        let known = |x: &&String| glyphs::all().iter().any(|k| k.id == **x);
        if let Some(x) = self.group_icons().get(g).filter(known) {
            return x.clone();
        }
        let icons: Vec<&String> = self.tabs.iter().filter(|t| Self::in_group(t, g)).filter_map(|t| if let Page::Term(x) = &t.page { Some(&x.s.profile.icon) } else { None }).filter(known).collect();
        // Da chiuso valgono quelle salvate: aprendolo non deve cambiare faccia.
        let icons = match &self.safe {
            Safe::Open(v) if icons.is_empty() => v.data.profiles.iter().filter(|q| q.group == g).map(|q| &q.icon).filter(known).collect(),
            _ => icons,
        };
        icons.iter().rev().max_by_key(|x| icons.iter().filter(|y| y == x).count()).map(|x| x.to_string()).unwrap_or_default()
    }

    /// L'ultimo comando finito in quella finestra mentre si guardava altro.
    pub(super) fn ended(&self, w: &Win) -> Option<&super::done::Done> {
        let all = w.root.panes().into_iter().filter_map(|id| self.index(id)).filter_map(|i| self.tabs[i].done.as_ref());
        all.max_by(|a, b| a.at.total_cmp(&b.at))
    }

    /// Come `describe`, con l'icona del gruppo per la sua shell comune.
    fn look(&self, t: &Tab, p: &Palette) -> (String, Option<Color32>, String) {
        let (name, dot, icon) = describe(t, p);
        if let Page::Group(g) = &t.page {
            let icon = self.group_icon(&g.name);
            if !icon.is_empty() {
                return (name.trim_start_matches("❯ ").into(), dot, icon);
            }
        }
        (name, dot, icon)
    }

    /// Il gruppo dà il nome alla scheda e la sua icona più usata; una console da sola aggiunge il
    /// proprio. Torna anche la sessione di cui la scheda parla; nulla se c'è solo il `+`.
    pub(super) fn face(&self, w: &Win, p: &Palette) -> Option<(Face, usize)> {
        let named = |id: u64| self.index(id).filter(|i| !matches!(self.tabs[*i].page, Page::Start));
        let ids = w.root.panes();
        let i = named(w.focus).or_else(|| ids.iter().copied().find_map(named))?;
        let (mut name, dot, mut icon) = describe(&self.tabs[i], p);
        let inside: Vec<&Tab> = ids.iter().filter_map(|id| self.index(*id)).map(|i| &self.tabs[i]).collect();
        let terms: Vec<_> = inside.iter().filter_map(|t| if let Page::Term(x) = &t.page { Some(&x.group) } else { None }).collect();
        let whole = inside.iter().find_map(|t| if let Page::Group(g) = &t.page { Some(&g.name) } else { None });
        let shared = terms.first().filter(|g| !g.is_empty() && terms.iter().all(|x| x == *g)).copied();
        match (whole, shared) {
            (Some(g), _) => name = if g.is_empty() { tr("Tutte").into() } else { g.clone() },
            (None, Some(g)) if ids.len() > 1 => name.clone_from(g),
            // Sul telefono la barra è corta, e il nome del gruppo le farebbe tutte uguali.
            (None, Some(_)) if duck::PHONE => {}
            (None, Some(g)) => name = format!("{} · {name}", cut(g, 14)),
            _ if ids.len() > 1 => name = format!("{} +{}", cut(&name, 20), ids.len() - 1),
            _ => {}
        }
        let group = whole.or(shared.filter(|_| ids.len() > 1)).cloned();
        if let Some(g) = &group {
            icon = self.group_icon(g);
        }
        if icon.is_empty() && whole.is_some() {
            name = format!("❯ {name}");
        }
        let sign = match &self.tabs[i].page {
            Page::Group(_) => '\u{f009}',
            _ if whole.is_some() => '\u{f009}',
            _ => '\u{f120}',
        };
        let agent = inside.iter().any(|t| matches!(&t.page, Page::Term(x) if crate::agents::active(&x.s.shared).is_some()));
        let leads = inside.iter().any(|t| matches!(&t.page, Page::Term(x) if x.leads.is_some()));
        Some((Face { agent, leads, name: cut(&name, 28), icon, sign, dot, done: self.ended(w).map(|d| (d.bad, d.at)), group: group.filter(|g| !g.is_empty()) }, i))
    }

    /// `was`: la scheda da staccare, dove si vede.
    pub(super) fn start_drag(&mut self, thing: Thing, was: Option<Rect>, p: &Palette, ctx: &Context) {
        let plain = |name: &str, dot, icon: String| Face { agent: false, leads: false, name: cut(name, 28), sign: '\u{f120}', dot, done: None, group: None, icon };
        let face = match &thing {
            Thing::Win(w) => self.wins.iter().find(|x| x.id == *w).and_then(|w| self.face(w, p)).map(|f| f.0),
            Thing::Pane(id) => self.tabs.iter().find(|t| t.id == *id).map(|t| self.look(t, p)).map(|(name, dot, icon)| plain(&name, dot, icon)),
            Thing::Saved(name) => Some(plain(name, None, self.profiles().into_iter().find(|p| p.name == *name).map(|p| p.icon).unwrap_or_default())),
            Thing::New(q) if q.name.is_empty() && q.kind == Kind::Local => {
                let shell = crate::session::local::shells().iter().find(|s| s.1 == q.command).map_or(tr("Console locale"), |s| &s.0);
                Some(plain(shell, None, String::new()))
            }
            Thing::New(q) => Some(plain(&q.title(), None, q.icon.clone())),
            Thing::Team(g) => Some(Face { sign: '\u{f009}', ..plain(g, None, self.group_icon(g)) }),
        };
        let Some(face) = face else { return };
        let from = ctx.input(|i| i.pointer.press_origin().or(i.pointer.latest_pos())).unwrap_or_default();
        let (hold, wide) = was.map_or((vec2(24.0, duck::BAR / 2.0), 0.0), |r| (from - r.min, r.width()));
        let left_bar = !duck::PHONE || !matches!(thing, Thing::Win(_));
        // Le connessioni dell'elenco si spostano anche da un gruppo all'altro, lì dove sono.
        self.preferring &= matches!(thing, Thing::Saved(_));
        // Il suo posto resta aperto da subito: sotto la mano non si muove nulla.
        let gap = match thing {
            Thing::Win(w) if left_bar => self.wins.iter().position(|x| x.id == w).map(|k| self.wins.get(k + 1).map(|x| x.id)),
            _ => None,
        };
        self.zones.landing = None;
        self.drag = Some(Drag { thing, face, hold, wide, fresh: true, left_bar, since: ctx.input(|i| i.time), hook: None, drop: None, gap });
    }

    /// Il mouse premuto qui si è mosso di `by`: si comincia, senza la soglia di egui.
    pub(super) fn pulled(&self, ui: &Ui, resp: &egui::Response, by: f32) -> bool {
        if duck::PHONE {
            return resp.drag_started();
        }
        self.drag.is_none()
            && !self.zones.stuck
            && resp.is_pointer_button_down_on()
            && ui.input(|i| i.pointer.primary_down() && i.pointer.press_origin().zip(i.pointer.latest_pos()).is_some_and(|(a, b)| a.distance(b) >= by))
    }

    /// Di quanto la scheda appena lasciata è ancora lontana dal suo posto.
    pub(super) fn landing(&self, ctx: &Context, win: u64, r: Rect) -> Vec2 {
        let Some((_, from, since)) = self.zones.landing.filter(|l| l.0 == win) else { return Vec2::ZERO };
        let k = motion::out(((ctx.input(|i| i.time) - since) / 0.16) as f32);
        if k < 1.0 {
            ctx.request_repaint();
        }
        (from - r.min) * (1.0 - k)
    }

    /// Le schede in fila adesso; quelle che non ci sono più cominciano a stringersi.
    pub(super) fn faces(&mut self, p: &Palette, ctx: &Context) {
        let now = ctx.input(|i| i.time);
        let faces: Vec<_> = self.wins.iter().filter_map(|w| Some((w.id, self.face(w, p)?.0))).collect();
        let was = std::mem::take(&mut self.zones.faces);
        let mut before = None;
        for (id, f) in was {
            if faces.iter().any(|x| x.0 == id) {
                before = Some(id);
            } else if let Some((_, r)) = self.zones.strip.iter().find(|x| x.0 == id) {
                self.zones.leaving.push((before, f, r.width(), now));
            }
        }
        self.zones.faces = faces;
        self.zones.leaving.retain(|x| now - x.3 < 0.2);
    }

    /// Quanto è larga adesso: cresce aprendosi, e da stretta si allarga sotto il mouse. `share` è ciò
    /// che spetta a ognuna quando non ci stanno tutte; quella attiva tiene sempre il suo nome.
    pub(super) fn tab_width(&self, ui: &Ui, face: &Face, win: u64, share: Option<f32>, on: bool) -> f32 {
        let full = face.width(ui);
        let want = match share {
            Some(s) if !on && !(self.zones.over == Some(win) && self.drag.is_none()) => s.min(full),
            _ => full,
        };
        motion::slide(ui.ctx(), Id::unique(("larga", win)), 0.0, want, 0.2, motion::out)
    }

    /// Lo spazio per ognuna delle altre, se in `room` non ci stanno tutte intere.
    pub(super) fn share(&self, ui: &Ui, room: f32, current: Option<u64>) -> Option<f32> {
        let wide = |f: &Face| f.width(ui);
        let all: f32 = self.zones.faces.iter().map(|(_, f)| wide(f)).sum();
        if all <= room {
            return None;
        }
        let mut rest: Vec<f32> = self.zones.faces.iter().filter(|x| Some(x.0) != current).map(|(_, f)| wide(f)).collect();
        rest.sort_by(f32::total_cmp);
        let mut left = room - self.zones.faces.iter().filter(|x| Some(x.0) == current).map(|(_, f)| wide(f)).sum::<f32>();
        // Chi ha un nome corto lascia agli altri lo spazio che non usa.
        for (i, w) in rest.iter().enumerate() {
            let each = left / (rest.len() - i) as f32;
            if *w >= each {
                // Sotto a questa misura del nome non si legge nulla: meglio la sola icona.
                // Col dito non c'è un passaggio del mouse che lo mostri: la fila si allunga e scorre.
                if duck::PHONE {
                    return Some(each.max(104.0));
                }
                return Some(if each < TIGHT + 22.0 { TIGHT } else { each });
            }
            left -= w;
        }
        None
    }

    /// Le schede appena chiuse che stavano dopo `after`.
    pub(super) fn leaving(&self, ui: &mut Ui, p: &Palette, after: Option<u64>) {
        let now = ui.input(|i| i.time);
        for (_, f, wide, since) in self.zones.leaving.iter().filter(|x| x.0 == after) {
            let k = 1.0 - motion::out(((now - since) / 0.2) as f32);
            let (r, _) = ui.allocate_exact_size(vec2(wide * k, duck::BAR), Sense::hover());
            ui.scope(|ui| {
                ui.set_clip_rect(ui.clip_rect().intersect(r));
                ui.set_opacity(k);
                f.paint(ui, p, Rect::from_min_size(r.min, vec2(*wide, duck::BAR)), false, false);
            });
            ui.ctx().request_repaint();
        }
    }

    /// Lo spazio nella fila prima di `next`, dove cadrebbe la scheda che si trascina.
    pub(super) fn gap(&self, ui: &mut Ui, p: &Palette, next: Option<u64>) {
        let here = self.drag.as_ref().filter(|d| d.gap == Some(next));
        let want = here.map_or(0.0, |d| if d.wide > 0.0 { d.wide } else { d.face.width(ui) });
        // Presa o lasciata, la fila è già al suo posto: scorre solo mentre la si porta.
        let slow = self.drag.as_ref().is_some_and(|d| !d.fresh);
        let wide = ui.ctx().animate_value_with_time(Id::unique(("spazio", next)), want, if slow { 0.12 } else { 0.0 });
        if wide < 0.5 {
            return;
        }
        let (r, _) = ui.allocate_exact_size(vec2(wide, duck::BAR), Sense::hover());
        if here.is_some() {
            ui.painter().rect_filled(r.shrink2(vec2(2.0, 4.0)), duck::CONTROL, p.bg_hover);
        }
    }

    // ---- riquadri ----

    /// Come sarebbe la finestra lasciando adesso, e quali riquadri sono quelli portati.
    fn after(&self, d: &Drag) -> Option<(Node, Vec<u64>)> {
        let here = &self.wins[self.win()];
        let root = here.root.clone();
        let (rest, new) = match &d.thing {
            Thing::Win(w) if *w == here.id => return None,
            Thing::Win(w) => (Some(root), self.wins.iter().find(|x| x.id == *w)?.root.clone()),
            Thing::Pane(id) if root.has(*id) => (root.without(*id), Node::Pane(*id)),
            Thing::Pane(id) => (Some(root), Node::Pane(*id)),
            Thing::Saved(_) | Thing::New(_) => (Some(root), Node::Pane(UNBORN)),
            // Un gruppo si unisce, non si mette in un riquadro.
            Thing::Team(_) => return None,
        };
        let mut carried = new.panes();
        let root = match (d.drop.as_ref()?, &d.thing) {
            (Drop::Side(at, side), _) => {
                let mut r = rest.filter(|r| r.has(*at))?;
                r.split(*at, *side, new);
                r
            }
            (Drop::Edge(side), _) => {
                let mut r = rest?;
                r.beside(*side, new);
                r
            }
            (Drop::Pair(a, b, side), _) => {
                let mut r = rest?;
                r.pair(*a, *b, *side, new);
                r
            }
            (Drop::Swap(b), Thing::Pane(a)) => {
                let mut r = here.root.clone();
                r.swap(*a, *b);
                r
            }
            (Drop::Strip(_), Thing::Pane(id)) if here.root.has(*id) => {
                carried.clear();
                rest?
            }
            _ => return None,
        };
        Some((root, carried))
    }

    /// I tasti che al telefono mancano, una volta sola per tutti i riquadri: vanno a quello attivo.
    #[cfg(any(handheld, feature = "phone"))]
    fn keys(&mut self, ui: &mut Ui, p: &Palette) {
        // Col dito giù non cambiano: la pagina si muoverebbe sotto a ciò che si sta toccando.
        // Nemmeno nell'istante in cui si alza: il tocco vale per ciò che c'è lì in quel momento.
        let touching = ui.input(|i| i.pointer.any_down() || i.pointer.any_released());
        if touching {
            ui.ctx().request_repaint();
        } else {
            self.zones.keys = self.tabs.get(self.active).filter(|t| matches!(&t.page, Page::Term(x) if !x.files.open)).map(|t| t.id);
        }
        let here = self.win();
        let Some(i) = self.zones.keys.filter(|id| self.wins[here].root.has(*id)).and_then(|id| self.index(id)) else { return };
        let Page::Term(t) = &mut self.tabs[i].page else { return };
        egui::Panel::bottom("tasti").frame(Frame::new().fill(p.bg_sidebar).inner_margin(Margin::symmetric(4, 4))).show(ui, |ui| super::touch_keys(ui, t, p));
    }

    /// Un riquadro per volta: i nomi di tutti in fila, per passare dall'uno all'altro. `back` se ci
    /// starebbero anche insieme.
    fn switcher(&mut self, ui: &mut Ui, p: &Palette, r: Rect, one: u64, back: bool) {
        let w = self.win();
        ui.painter().rect_filled(r, 0, p.bg_toolbar);
        let mut row = r;
        if back {
            let b = Rect::from_min_max(pos2(r.right() - 44.0, r.top()), r.max);
            row.max.x = b.left();
            let q = ui.interact(b, Id::unique("tutti i riquadri"), Sense::click());
            q.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, tr("Torna ai riquadri")));
            ui.painter().text(b.center(), egui::Align2::CENTER_CENTER, '\u{eb4d}', duck::glyph(15.0), if q.is_pointer_button_down_on() { p.accent } else { p.label_2 });
            if q.clicked() {
                self.wins[w].big = None;
            }
        }
        let (mut go, mut chosen) = (None, None);
        let mut child = ui.new_child(UiBuilder::new().id_salt("passa").max_rect(row));
        egui::ScrollArea::horizontal().scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::AlwaysHidden).show(&mut child, |ui| {
            // Più bassa di un tasto: altrimenti la fila crescerebbe e i nomi uscirebbero di sotto.
            ui.spacing_mut().interact_size.y = r.height();
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 0.0;
                for id in self.wins[w].root.panes() {
                    let Some(i) = self.index(id) else { continue };
                    let (name, dot, icon) = self.look(&self.tabs[i], p);
                    let on = id == one;
                    let fg = if on { p.accent_text } else { p.label_2 };
                    let g = duck::line(ui, &name, duck::NOTE, fg, 150.0);
                    let lead = if icon.is_empty() { 0.0 } else { 21.0 } + if dot.is_some() { 13.0 } else { 0.0 };
                    let (c, _) = ui.allocate_exact_size(vec2((g.size().x + lead + 24.0).max(64.0), r.height()), Sense::hover());
                    let q = ui.interact(c, Id::unique(("passa", id)), Sense::click());
                    q.widget_info(|| egui::WidgetInfo::selected(egui::Role::Tab, true, on, &name));
                    duck::lit(ui, p, c.shrink2(vec2(2.0, 3.0)), p.accent, on, q.is_pointer_button_down_on());
                    let mut x = c.left() + 12.0;
                    if !icon.is_empty() {
                        glyphs::paint(ui, &icon, Rect::from_center_size(pos2(x + 7.0, c.center().y), Vec2::splat(14.0)));
                        x += 21.0;
                    }
                    if let Some(d) = dot {
                        duck::mark(ui, pos2(x + 3.0, c.center().y), 6.0, d);
                        x += 13.0;
                    }
                    ui.painter().galley(pos2(x, c.center().y - g.size().y / 2.0), g, fg);
                    // Scelto da altrove, il suo nome si porta in vista.
                    let seen = Id::unique("passa in vista");
                    if on && ui.data(|d| d.get_temp::<u64>(seen)) != Some(id) {
                        ui.data_mut(|d| d.insert_temp(seen, id));
                        ui.scroll_to_rect(c, None);
                    }
                    if q.clicked() {
                        go = Some(i);
                    }
                    duck::context(&q, |ui| chosen = Some((id, self.pane_menu(ui, id, w))));
                }
            });
        });
        if let Some(i) = go {
            let (id, big) = (self.tabs[i].id, self.wins[w].big.is_some());
            self.go(i);
            if big {
                self.wins[w].big = Some(id);
            }
        }
        if let Some((id, c)) = chosen {
            self.apply_choice(ui, id, c);
        }
    }

    /// Il menu di un riquadro.
    fn pane_menu(&mut self, ui: &mut Ui, id: u64, w: usize) -> Chosen {
        let mut out = Chosen::default();
        let Some(i) = self.index(id) else { return out };
        out.deed = Self::edit_bar(ui, &self.tabs[i]);
        let full = self.wins[w].big == Some(id);
        if duck::item(ui, if full { '\u{eb4d}' } else { '\u{eb4c}' }, if full { tr("Torna ai riquadri") } else { tr("Ingrandisci") }, "").clicked() {
            out.big = true;
            ui.close();
        }
        if duck::item(ui, '\u{eb23}', tr("Porta in una scheda sua"), "").clicked() {
            out.alone = true;
            ui.close();
        }
        if let Page::Group(g) = &self.tabs[i].page
            && !g.name.is_empty()
        {
            out.deed = self.group_menu(ui, &g.name).or(out.deed.take());
        }
        out.deed = self.session_menu(ui, &self.tabs[i]).or(out.deed.take());
        if matches!(self.tabs[i].page, Page::Term(_)) {
            if duck::item(ui, '\u{ebd2}', tr("Metti questa sessione in un gruppo…"), "").clicked() {
                self.dialog = Some(Dialog::NewGroup { tab: id, name: String::new(), focus: true });
                ui.close();
            }
            if duck::item(ui, '\u{eb2a}', tr("Icona…"), "").clicked() {
                self.dialog = Some(Dialog::Icon { of: Whose::Tab(id), filter: String::new(), focus: true });
                ui.close();
            }
        }
        if duck::item_danger(ui, '\u{ea76}', tr("Chiudi"), "").clicked() {
            out.close = true;
            ui.close();
        }
        out
    }

    fn apply_choice(&mut self, ui: &Ui, id: u64, c: Chosen) {
        let Some(i) = self.index(id) else { return };
        let w = self.win();
        if c.big {
            let win = &mut self.wins[w];
            win.big = if win.big == Some(id) { None } else { Some(id) };
            self.go(i);
        }
        if let Some(d) = c.deed {
            return self.act(ui.ctx(), d);
        }
        if c.close {
            self.ask_pane(i);
        } else if c.alone {
            self.detach(id);
            let win = self.own(id);
            self.wins.insert((w + 1).min(self.wins.len()), win);
            self.go_home(id);
            self.go(i);
        }
    }

    pub(super) fn panes(&mut self, ui: &mut Ui, p: &Palette) {
        #[cfg(any(handheld, feature = "phone"))]
        self.keys(ui, p);
        let mut area = ui.available_rect_before_wrap();
        let w = self.win();
        // Sul telefono i riquadri stanno in fila lungo il lato lungo, e girandolo si girano con lui.
        let phone = small(ui.ctx());
        let tall = ui.ctx().content_rect().aspect_ratio() < 1.0;
        if phone && let Some(root) = self.wins[w].root.line(tall) {
            self.wins[w].root = root;
            self.zones.grip = None;
        }
        // Prima dei terminali, che altrimenti se lo prenderebbero.
        if self.zones.grip.is_some()
            && ui.input_mut(|i| i.consume_key(egui::Modifiers::NONE, Key::Escape))
            && let Some(g) = self.zones.grip.take()
        {
            ui.ctx().stop_dragging();
            self.zones.stuck = true;
            if let Some(w) = self.wins.iter_mut().find(|w| w.id == g.win) {
                w.root = g.root;
            }
        }
        let mut panes = vec![];
        let mut dividers = vec![];
        let seat = |area: Rect, many: bool| if many { area.shrink(EDGE) } else { area };
        let mut many = self.wins[w].root.panes().len() > 1;
        match self.wins[w].big {
            Some(id) if many => panes.push((id, seat(area, true))),
            _ => self.wins[w].root.place(seat(area, many), &mut panes, &mut dividers),
        }
        if phone && many && self.drag.is_none() {
            let mut all = vec![];
            self.wins[w].root.place(area.shrink(EDGE), &mut all, &mut vec![]);
            let cramped = Node::cramped(&all, tall);
            if cramped || self.wins[w].big.is_some() {
                let one = self.wins[w].big.unwrap_or(self.wins[w].focus);
                // Fra la tastiera e la barra può non restare che qualche riga: servono tutte.
                // La fila si assottiglia ma resta: si deve sempre sapere a chi si scrive.
                if area.height() >= 44.0 {
                    let row = area.with_max_y(area.top() + if area.height() < 110.0 { THIN } else { PASS });
                    area.min.y = row.bottom();
                    self.switcher(ui, p, row, one, !cramped);
                }
                // Dalla fila si può averne scelto un altro, o chiuso questo.
                let Some(win) = self.wins.get(self.win()).filter(|x| x.root.has(one)) else { return };
                many = false;
                dividers.clear();
                panes = vec![(win.big.unwrap_or(win.focus), area)];
            }
        }
        let w = self.win();
        self.zones.content = Some(area);
        // Dove si lascia si decide sulla disposizione vera, non su quella che si muove.
        self.zones.panes.clone_from(&panes);
        self.zones.groups.clear();
        self.zones.files.clear();
        let mut carried = vec![];
        if let Some((root, new)) = self.drag.as_ref().filter(|d| d.left_bar).and_then(|d| self.after(d)) {
            let root = if phone { root.line(tall).unwrap_or(root) } else { root };
            many = root.panes().len() > 1;
            panes.clear();
            root.place(seat(area, many), &mut panes, &mut vec![]);
            carried = new;
        }
        // Cambiando scheda la nuova arriva dal suo lato; nella stessa, gli altri riquadri fanno spazio.
        let win = (self.wins[w].id, w);
        let last = self.zones.win.replace(win);
        let mut style = Style::Pane;
        if last.is_some_and(|l| l.0 != win.0) {
            style = Style::Side(if last.is_some_and(|l| l.1 > w) { -1.0 } else { 1.0 });
            self.motion.switched();
        } else if last.is_some() && !(panes.len() == self.zones.shown.len() && panes.iter().all(|x| self.zones.shown.iter().any(|y| y.0 == x.0))) {
            self.zones.moving = true;
        }
        // Ogni riquadro scivola verso il suo posto; a cose ferme ci sta e basta.
        let glide = self.drag.is_some() || self.zones.moving;
        let (dt, at) = ui.input(|i| (i.stable_dt.min(0.05), i.pointer.latest_pos()));
        let mut busy = false;
        for (id, r) in &mut panes {
            let to = *r;
            let was = self.zones.shown.iter().find(|x| x.0 == *id).map(|x| x.1);
            let from = was.or_else(|| carried.contains(id).then(|| Rect::from_center_size(at.unwrap_or(to.center()), to.size() * 0.5)));
            if let Some(from) = from.filter(|_| glide) {
                let far = (from.min - to.min).abs().max_elem().max((from.max - to.max).abs().max_elem());
                if far > 0.5 {
                    busy = true;
                    *r = from.lerp_towards(&to, 1.0 - (-dt * 18.0).exp());
                }
            }
        }
        self.zones.shown.clone_from(&panes);
        self.zones.moving = busy || self.drag.is_some();
        if busy {
            ui.ctx().request_repaint();
        }
        let still = self.zones.moving;
        // Quelli portati si disegnano sopra gli altri.
        panes.sort_by_key(|x| carried.contains(&x.0));
        let win = self.wins[w].id;
        for (id, r) in panes {
            if id == UNBORN {
                self.unborn(ui, p, r);
                continue;
            }
            // Premere dentro un riquadro lo rende quello attivo; i menu aperti sopra non contano.
            if many && !still && ui.input(|i| i.pointer.any_pressed()) && ui.rect_contains_pointer(r) && self.dialog.is_none()
                && let Some(i) = self.index(id)
            {
                self.active = i;
                if let Some(w) = self.wins.iter_mut().find(|w| w.id == win) {
                    w.focus = id;
                }
                // Sulla testata non c'è niente che prenda la tastiera da sé.
                self.grab |= ui.input(|i| i.pointer.latest_pos()).is_some_and(|at| at.y < r.top() + HEAD);
            }
            // Disegnando il riquadro di prima la sua scheda può essere stata chiusa.
            let Some(i) = self.index(id) else { continue };
            if let Page::Term(t) = &mut self.tabs[i].page {
                t.v.still = still;
            }
            let icon = self.look(&self.tabs[i], p).2;
            let from = motion::mark(ui);
            let kind = std::mem::discriminant(&self.tabs[i].page);
            // Un nome suo: contando ciò che lo precede cambierebbe quando compaiono i tasti o la testata, e il
            // campo in cui si scrive perderebbe il fuoco. Sul telefono la tastiera si richiuderebbe da sola.
            let mut child = ui.new_child(UiBuilder::new().scope_id(Id::unique(("riquadro", id))).max_rect(r));
            child.set_clip_rect(r.intersect(ui.clip_rect()));
            if many {
                self.head(&mut child, p, id);
            }
            if let Some(i) = self.index(id) {
                let mut inside = child.new_child(UiBuilder::new().scope_id(Id::unique(("pagina", id))).max_rect(child.available_rect_before_wrap()));
                self.page(&mut inside, p, i);
            }
            if many {
                let paint = ui.painter().with_clip_rect(r.intersect(ui.clip_rect()));
                // Il contenuto è squadrato: fuori dalla curva lo si copre col fondo.
                paint.rect_stroke(r, ROUND, Stroke::new(ROUND * 0.5, p.bg_content), StrokeKind::Outside);
                let on = self.index(id) == Some(self.active);
                let tone = glyphs::tone(ui.ctx(), &icon).unwrap_or(p.accent);
                let line = if carried.contains(&id) {
                    paint.rect_filled(r, ROUND, duck::alpha(p.accent, 0x1C));
                    Stroke::new(2.0_f32, p.accent)
                } else if on {
                    Stroke::new(1.0_f32, duck::alpha(tone, 0xB0))
                } else {
                    Stroke::new(1.0_f32, p.separator)
                };
                paint.rect_stroke(r, ROUND, line, StrokeKind::Inside);
            }
            self.motion.track(ui, Id::unique(("riquadro", id, kind)), from, style, true);
        }
        // Disegnando una pagina la sua scheda può essersi chiusa, e le altre aver cambiato posto.
        let Some(w) = self.wins.iter().position(|w| w.id == win).filter(|_| !still) else { return };
        let reach = if duck::PHONE { 10.0 } else { 2.0 };
        let lines = dividers.iter().enumerate().map(|(k, d)| {
            let zone = d.rect.expand2(if d.stacked { vec2(0.0, reach) } else { vec2(reach, 0.0) });
            (zone, vec![k], if d.stacked { CursorIcon::ResizeVertical } else { CursorIcon::ResizeHorizontal })
        });
        // Gli incroci stanno sopra alle linee.
        let crossings = Node::crossings(&dividers).into_iter().map(|(at, all)| (Rect::from_center_size(at, Vec2::splat(12.0 + reach * 2.0)), all, CursorIcon::AllScroll));
        let mut held = false;
        for (zone, all, cursor) in lines.chain(crossings).collect::<Vec<_>>() {
            let name: Vec<_> = all.iter().map(|k| (&dividers[*k].path, dividers[*k].at)).collect();
            let r = ui.interact(zone, ui.scope_id().with(("confine", win, name)), Sense::click_and_drag()).on_hover_and_drag_cursor(cursor);
            if duck::PHONE && all.len() == 1 {
                // Col dito non c'è un cursore che dica dove prenderla.
                let d = &dividers[all[0]];
                let grip = Rect::from_center_size(d.rect.center(), if d.stacked { vec2(36.0, 3.0) } else { vec2(3.0, 36.0) });
                ui.painter().rect_filled(grip, 2, p.label_3);
            }
            if r.hovered() || r.dragged() {
                for d in all.iter().map(|k| &dividers[*k]) {
                    let line = d.rect.shrink2(if d.stacked { vec2(ROUND, 1.5) } else { vec2(1.5, ROUND) });
                    ui.painter().rect_filled(line, 2, p.accent);
                }
            }
            if r.double_clicked() {
                for k in &all {
                    self.wins[w].root.shift(&dividers[*k], None);
                }
            } else if r.dragged()
                && !self.zones.stuck
                && let Some(at) = r.interact_pointer_pos()
            {
                held = true;
                // Sempre da com'era alla presa: tornando indietro chi era stato spinto torna al suo posto.
                let g = self.zones.grip.get_or_insert_with(|| Grip { win, root: self.wins[w].root.clone(), lines: dividers.clone() });
                let mut root = g.root.clone();
                for d in all.iter().filter_map(|k| g.lines.get(*k)) {
                    let (here, now) = if d.stacked { (at.y, d.rect.center().y) } else { (at.x, d.rect.center().x) };
                    let (to, snap) = d.snap(here, &g.lines);
                    root.shift(d, Some(to - now));
                    if let Some(s) = snap {
                        guide(ui, p, area, d, to, s);
                    }
                }
                self.wins[w].root = root;
                ui.ctx().request_repaint();
            }
        }
        if !held {
            self.zones.grip = None;
        }
    }

    /// Il posto di una connessione che si aprirà lasciandola.
    fn unborn(&self, ui: &Ui, p: &Palette, r: Rect) {
        let Some(d) = &self.drag else { return };
        let paint = ui.painter().with_clip_rect(r.intersect(ui.clip_rect()));
        paint.rect_filled(r, ROUND, p.solid);
        paint.rect(r, ROUND, duck::alpha(p.accent, 0x1C), Stroke::new(2.0_f32, p.accent), StrokeKind::Inside);
        glyphs::paint_on(&paint, &d.face.icon, Rect::from_center_size(r.center() - vec2(0.0, 20.0), Vec2::splat(32.0)));
        paint.text(r.center() + vec2(0.0, 14.0), egui::Align2::CENTER_CENTER, &d.face.name, FontId::proportional(duck::BODY), p.label);
    }

    /// La testata di un riquadro: si prende per spostarlo.
    fn head(&mut self, ui: &mut Ui, p: &Palette, id: u64) {
        let Some(i) = self.index(id) else { return };
        let w = self.win();
        let on = i == self.active;
        let (name, dot, icon) = self.look(&self.tabs[i], p);
        let (mut drag, mut chosen) = (false, Chosen::default());
        Panel::top(Id::unique(("testata", id))).exact_size(HEAD).frame(Frame::new().fill(p.bg_toolbar).inner_margin(Margin::ZERO)).show_separator_line(false).show(ui, |ui| {
            let r = ui.max_rect();
            let folder = self.has_files(i);
            let tools = if duck::PHONE { 76.0 } else if folder { 54.0 } else { 30.0 };
            let mut title = r;
            title.max.x = (r.right() - tools).max(r.left());
            let resp = ui.interact(title, Id::unique(("prendi", id)), Sense::click_and_drag()).on_hover_cursor(CursorIcon::Grab);
            resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, &name));
            // Quello attivo lo dice il contorno, e basta.
            if resp.hovered() {
                ui.painter().rect_filled(r, 0, p.bg_hover);
            }
            let mut x = r.left() + 9.0;
            if !icon.is_empty() {
                glyphs::paint(ui, &icon, Rect::from_center_size(pos2(x + 7.0, r.center().y), Vec2::splat(14.0)));
                x += 21.0;
            }
            if let Some(c) = dot {
                duck::mark(ui, pos2(x + 3.0, r.center().y), 6.0, c);
                x += 13.0;
            }
            let fg = if on { p.label } else { p.label_2 };
            if folder {
                let b = Rect::from_center_size(pos2(r.right() - 38.0, r.center().y), vec2(24.0, HEAD));
                let open = matches!(&self.tabs[i].page, Page::Term(t) if t.files.open);
                let q = ui.interact(b, Id::unique(("file-riquadro", id)), Sense::click())
                    .on_hover_cursor(CursorIcon::PointingHand).on_hover_text(format!("{} · {}", tr("File"), name));
                q.widget_info(|| egui::WidgetInfo::selected(egui::Role::Button, true, open, tr("File")));
                if q.hovered() || q.has_focus() {
                    ui.painter().rect_filled(b.shrink(1.0), duck::CONTROL, p.bg_pressed);
                }
                super::files::folder(ui, p, b.center(), &q, open, 7.5);
                if q.clicked() {
                    self.toggle_files(i);
                }
            }
            let room = (title.right() - x).max(0.0);
            let g = duck::line(ui, &name, duck::NOTE, fg, room);
            let end = x + g.size().x;
            ui.painter().galley(pos2(x, r.center().y - g.size().y / 2.0), g, fg);
            if matches!(&self.tabs[i].page, Page::Term(t) if t.leads.is_some()) && end + 22.0 < x + room {
                ui.painter().text(pos2(end + 8.0, r.center().y), egui::Align2::LEFT_CENTER, '\u{f01a5}', duck::glyph(13.0), p.accent_text);
            }
            if duck::PHONE {
                // Il doppio tocco e il menu non si vedono: per ingrandire c'è anche il tasto.
                let b = Rect::from_center_size(pos2(r.right() - 57.0, r.center().y), vec2(38.0, HEAD));
                let q = ui.interact(b, Id::unique(("ingrandisci", id)), Sense::click());
                q.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, tr("Ingrandisci")));
                ui.painter().text(b.center(), egui::Align2::CENTER_CENTER, '\u{eb4c}', duck::glyph(13.0), if q.is_pointer_button_down_on() { p.accent } else { fg });
                chosen.big = q.clicked();
            }
            let b = Rect::from_center_size(pos2(r.right() - if duck::PHONE { 19.0 } else { 14.0 }, r.center().y), vec2(if duck::PHONE { 38.0 } else { 24.0 }, HEAD));
            let q = ui.interact(b, Id::unique(("chiudi", id)), Sense::click()).on_hover_text(tr("Chiudi"));
            q.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, tr("Chiudi")));
            if q.hovered() {
                ui.painter().circle_filled(b.center(), 8.5, p.bg_pressed);
            }
            cross(ui, b.center(), 2.75, if q.hovered() { p.red } else { fg });
            chosen.close = q.clicked();
            chosen.big |= resp.double_clicked();
            // Tutto il resto sta nel tasto destro.
            duck::context(&resp, |ui| {
                let c = self.pane_menu(ui, id, w);
                chosen = Chosen { deed: c.deed, big: c.big || chosen.big, alone: c.alone, close: c.close || chosen.close };
            });
            if resp.clicked() {
                self.grab = true;
            }
            drag = self.pulled(ui, &resp, 4.0);
        });
        if drag {
            self.start_drag(Thing::Pane(id), None, p, ui.ctx());
        }
        self.apply_choice(ui, id, chosen);
    }

    fn page(&mut self, ui: &mut Ui, p: &Palette, i: usize) {
        match &self.tabs[i].page {
            Page::Term(_) => self.terminal(ui, p, i),
            Page::Group(_) => self.group_page(ui, p, i),
            Page::Start => self.start_page(ui, p, i),
        }
    }

    /// La tastiera va una volta sola, al riquadro attivo.
    pub(super) fn take_grab(&mut self, i: usize) -> bool {
        i == self.active && std::mem::take(&mut self.grab) && self.dialog.is_none()
    }

    // ---- griglia di un gruppo ----

    /// Una griglia qui si legge. Sul telefono sì, comunque lo si tenga: se non ci sta si vede una console per volta.
    pub(super) fn grid_fits(area: Vec2) -> bool {
        duck::PHONE || area.x >= 700.0
    }

    /// Le console del gruppo e la sua shell comune sono già in una finestra sola.
    pub(super) fn gridded(&self, group: u64, name: &str) -> bool {
        let Some(w) = self.wins.iter().find(|w| w.root.has(group)) else { return false };
        let mut m = self.tabs.iter().filter(|t| Self::in_group(t, name)).peekable();
        m.peek().is_some() && m.all(|t| w.root.has(t.id))
    }

    /// Tutte le console insieme, con la shell comune sotto.
    pub(super) fn grid(&mut self, area: Vec2, name: &str) {
        let shell = self.shell_id(name);
        let ids: Vec<u64> = self.tabs.iter().filter(|t| Self::in_group(t, name)).map(|t| t.id).collect();
        if ids.is_empty() {
            return;
        }
        let focus = shell.or_else(|| self.tabs.get(self.active).map(|t| t.id).filter(|id| ids.contains(id))).unwrap_or(ids[0]);
        let at = self.wins.iter().position(|w| w.root.has(focus)).unwrap_or(self.wins.len());
        let root = if let Some(group) = shell {
            let rows = match Node::grid(&ids, vec2(area.x, area.y * (1.0 - COMMON))) {
                Node::Split { stacked: true, kids } => kids.into_iter().map(|k| k.0).collect(),
                one => vec![one],
            };
            let each = (1.0 - COMMON) / rows.len() as f32;
            let kids = rows.into_iter().map(|r| (r, each)).chain([(Node::Pane(group), COMMON)]).collect();
            Node::Split { stacked: true, kids }
        } else {
            Node::grid(&ids, area)
        };
        for id in ids.into_iter().chain(shell) {
            self.detach(id);
        }
        let win = Win { id: self.own(focus).id, root, focus, big: None, fit: true };
        self.wins.insert(at.min(self.wins.len()), win);
        if let Some(i) = self.index(focus) {
            self.go(i);
        }
    }

    /// Ogni console della griglia torna nella sua scheda.
    pub(super) fn ungrid(&mut self, group: u64, name: &str) {
        let Some(w) = self.wins.iter().find(|w| w.root.has(group)) else { return };
        let ids: Vec<u64> = w.root.panes().into_iter().filter(|id| *id != group && self.tabs.iter().any(|t| t.id == *id && Self::in_group(t, name))).collect();
        for id in &ids {
            self.detach(*id);
        }
        let at = self.wins.iter().position(|w| w.root.has(group)).map_or(self.wins.len(), |w| w + 1);
        let own: Vec<Win> = ids.into_iter().map(|id| self.own(id)).collect();
        self.wins.splice(at..at, own);
        if let Some(w) = self.wins.iter_mut().find(|w| w.root.has(group)) {
            w.fit = false;
        }
        self.grab = true;
    }

    /// Il carattere per un riquadro largo `width`.
    pub(super) fn font_for(&self, id: u64, width: f32) -> f32 {
        let full = self.set.font_size;
        match self.wins.iter().find(|w| w.root.has(id)) {
            // Sul telefono 80 colonne vorrebbero lettere illeggibili: si stringe appena, e solo se sono in più.
            Some(_) if duck::PHONE && self.zones.panes.len() > 1 => full.min(11.0),
            Some(_) if duck::PHONE => full,
            // Nel font incluso una cella è larga circa 0,6 volte il corpo.
            Some(w) if w.fit && w.big.is_none() => ((width / 80.0 / 0.6 * 2.0).floor() / 2.0).max(8.0).min(full),
            _ => full,
        }
    }

    // ---- trascinamento ----

    /// Le sessioni che si stanno trascinando: solo quelle possono entrare in un gruppo.
    fn dragged_terms(&self, t: &Thing) -> Vec<u64> {
        let ids = match t {
            Thing::Win(w) => self.wins.iter().find(|x| x.id == *w).map(|w| w.root.panes()).unwrap_or_default(),
            Thing::Pane(id) => vec![*id],
            _ => vec![],
        };
        ids.into_iter().filter(|id| self.index(*id).is_some_and(|i| matches!(self.tabs[i].page, Page::Term(_)))).collect()
    }

    fn group_of(&self, tab: u64) -> Option<String> {
        match &self.tabs[self.index(tab)?].page {
            Page::Group(g) if !g.name.is_empty() => Some(g.name.clone()),
            _ => None,
        }
    }

    /// Il gruppo la cui shell comune sta in quella finestra.
    fn group_in(&self, w: &Win) -> Option<String> {
        w.root.panes().into_iter().find_map(|id| self.group_of(id))
    }

    fn shared_name(&self, w: &Win) -> Option<String> {
        let ids = w.root.panes();
        if ids.len() < 2 { return None; }
        let Page::Term(t) = &self.tabs[self.index(ids[0])?].page else { return None };
        (!t.group.is_empty() && ids.iter().all(|id| self.index(*id).is_some_and(|i| Self::in_group(&self.tabs[i], &t.group))))
            .then(|| t.group.clone())
    }

    /// Portata fuori, una sessione che era lì solo per ora torna al suo gruppo.
    fn go_home(&mut self, id: u64) {
        let Some(i) = self.index(id) else { return };
        let Page::Term(t) = &self.tabs[i].page else { return };
        let g = self.home(t);
        if let Page::Term(t) = &mut self.tabs[i].page {
            t.group = g;
        }
    }

    /// Le sessioni entrano nella scheda del gruppo; le connessioni salvate restano come sono.
    pub(super) fn join(&mut self, area: Vec2, group: &str, ids: &[u64]) {
        let shell = self.shell_id(group);
        let grid = shell.is_none_or(|id| self.gridded(id, group));
        for id in ids {
            if let Some(i) = self.index(*id)
                && let Page::Term(t) = &mut self.tabs[i].page
            {
                t.group = group.into();
            }
        }
        self.focus_group(group);
        if grid || self.tabs.iter().filter(|t| Self::in_group(t, group)).all(|t| ids.contains(&t.id)) {
            return self.grid(area, group);
        }
        let Some(shell) = shell else { return };
        // Le altre stanno ognuna nella sua scheda: qui entrano solo queste, sopra alla shell comune.
        for id in ids {
            self.detach(*id);
            if let Some(w) = self.wins.iter_mut().find(|w| w.root.has(shell)) {
                w.root.split(shell, Side::Top, Node::Pane(*id));
            }
        }
        if let Some(i) = self.index(shell) {
            self.go(i);
        }
    }

    fn groupable(&self, thing: &Thing) -> bool {
        thing.unopened() || !self.dragged_terms(thing).is_empty()
    }

    /// La connessione che si aprirà lasciandola.
    fn carried(&self, thing: &Thing) -> Option<Profile> {
        match thing {
            Thing::Saved(name) => self.profiles().into_iter().find(|p| p.name == *name),
            Thing::New(q) => Some((**q).clone()),
            _ => None,
        }
    }

    /// Ciò che manca nel gruppo `g` di quello che si porta. Una shell nuova è sempre un'altra.
    fn guests(&self, thing: &Thing, g: &str) -> Vec<Profile> {
        match thing {
            Thing::Team(from) => self.profiles().into_iter().filter(|q| q.group == *from && !q.off && !self.holds(g, q)).collect(),
            Thing::Saved(_) => self.carried(thing).into_iter().filter(|q| !self.holds(g, q)).collect(),
            _ => self.carried(thing).into_iter().collect(),
        }
    }

    /// Apre un gruppo come cliccandolo. Falso se non se n'è aperto niente.
    fn gather(&mut self, ctx: &Context, g: &str) -> bool {
        self.act(ctx, super::Deed::Gather(g.into()));
        self.tabs.iter().any(|t| Self::in_group(t, g))
    }

    /// La pagina iniziale lascia il posto a ciò che si è aperto da lì.
    fn leave_start(&mut self, page: Option<u64>) {
        if let Some(i) = page.and_then(|id| self.index(id)).filter(|_| self.tabs.len() > 1) {
            let here = self.tabs[self.active].id;
            self.close(i);
            if let Some(i) = self.index(here) {
                self.go(i);
            }
        }
    }

    /// Nessuna console di gruppo lì dentro.
    fn bare(&self, w: &Win) -> bool {
        w.root.panes().into_iter().filter_map(|id| self.index(id)).all(|i| !matches!(self.tabs[i].page, Page::Group(_)))
    }

    /// Cosa succede lasciandola sulla scheda `w` della fila: entra nel suo gruppo, o ne nasce uno.
    fn welcomes(&self, w: u64, thing: &Thing) -> Option<Drop> {
        let win = self.wins.iter().find(|x| x.id == w)?;
        let own = match thing {
            Thing::Win(x) => *x == w,
            Thing::Pane(id) => win.root.has(*id),
            _ => false,
        };
        if own || !self.groupable(thing) {
            return None;
        }
        if let Some(g) = self.group_in(win).or_else(|| self.shared_name(win)) {
            return Some(Drop::Join(g));
        }
        let guest = match thing {
            Thing::Win(x) => self.wins.iter().find(|y| y.id == *x).is_some_and(|y| self.bare(y)),
            _ => true,
        };
        (guest && self.bare(win) && self.terms(win) > 0).then_some(Drop::Meet(w))
    }

    /// L'aggancio alle schede della fila. Quella di un gruppo prende appena ci si è sopra; quella di una
    /// console sola quando ci si ferma, perché passandoci si sta riordinando. Presa, si tiene finché non
    /// ci si allontana davvero.
    fn hook(&mut self, ctx: &Context, at: Pos2, thing: &Thing) -> Option<Drop> {
        let was = self.drag.as_ref()?.hook;
        let held = was.filter(|h| h.2).and_then(|h| self.zones.strip.iter().find(|x| x.0 == h.0)).filter(|x| x.1.expand2(vec2(6.0, 18.0)).contains(at));
        let near = |r: Rect| r.shrink2(vec2((r.width() * 0.12).min(14.0), 0.0)).contains(at);
        let over = held.or_else(|| self.zones.strip.iter().find(|x| near(x.1))).map(|x| x.0);
        let drop = over.and_then(|w| self.welcomes(w, thing));
        let (now, slow) = ctx.input(|i| (i.time, i.pointer.velocity().length() < 120.0));
        let next = over.filter(|_| drop.is_some()).map(|w| {
            let (since, held) = was.filter(|h| h.0 == w).map_or((now, false), |h| (if slow || h.2 { h.1 } else { now }, h.2));
            (w, since, held || matches!(drop, Some(Drop::Join(_))) || now - since > REST)
        });
        if next.is_some_and(|h| !h.2) {
            ctx.request_repaint();
        }
        if let Some(d) = &mut self.drag {
            d.hook = next;
        }
        drop.filter(|_| next.is_some_and(|h| h.2))
    }

    /// Le schede della fila pronte ad accogliere: quelle dei gruppi respirano, quella su cui ci si ferma si
    /// riempie, e presa mostra il segno.
    fn welcome(&self, ctx: &Context, paint: &egui::Painter, p: &Palette, drop: Option<&Drop>) {
        let Some(d) = self.drag.as_ref().filter(|_| ctx.input(|i| i.pointer.any_down())) else { return };
        let now = ctx.input(|i| i.time);
        let beat = ((now * 3.2).sin() * 0.5 + 0.5) as f32;
        for (w, r) in &self.zones.strip {
            let Some(what) = self.welcomes(*w, &d.thing) else { continue };
            let r = r.shrink2(vec2(2.0, 3.0));
            let k = ctx.animate_bool_with_time_and_easing(Id::unique(("aggancio", w)), drop == Some(&what) && d.hook.is_some_and(|h| h.0 == *w), 0.16, motion::out);
            if matches!(what, Drop::Join(_)) && k < 1.0 {
                paint.rect_stroke(r, ROUND, Stroke::new(1.0_f32, duck::alpha(p.accent, (70.0 + 80.0 * beat) as u8)), StrokeKind::Inside);
                ctx.request_repaint();
            }
            if let Some((_, since, false)) = d.hook.filter(|h| h.0 == *w) {
                let full = ((now - since) / REST).clamp(0.0, 1.0) as f32;
                paint.rect_filled(r.with_min_y(r.bottom() - r.height() * full), ROUND, duck::alpha(p.accent, 0x38));
            }
            if k > 0.0 {
                let r = r.expand(2.0 * k);
                paint.rect(r, ROUND, duck::alpha(p.accent, (0x48 as f32 * k) as u8), Stroke::new(2.0 * k, p.accent), StrokeKind::Inside);
                let c = r.right_center() - vec2(14.0, 0.0);
                paint.circle_filled(c, 9.0 * k, p.accent);
                paint.text(c, egui::Align2::CENTER_CENTER, '\u{ea60}', duck::glyph(11.0 * k), p.on_accent);
                ctx.request_repaint();
            }
        }
    }

    /// `mid`: il centro della scheda portata; nella fila conta quello, non il punto da cui la si tiene.
    fn target(&self, at: Pos2, mid: f32, thing: &Thing) -> Option<Drop> {
        let z = &self.zones;
        let groupable = self.groupable(thing);
        if z.bar.is_some_and(|b| b.contains(at)) {
            // Appena presa è ancora nella fila: davanti a sé stessa non c'è spazio da aprire.
            let next = z.strip.iter().find(|(w, r)| *thing != Thing::Win(*w) && mid < r.center().x).map(|x| x.0);
            return Some(Drop::Strip(next));
        }
        if let Thing::Saved(name) = thing
            && let Some((g, _)) = z.groups.iter().find(|x| x.1.contains(at))
        {
            // Lasciarla nel suo gruppo non cambia nulla.
            return self.profiles().iter().any(|p| p.name == *name && p.group != *g).then(|| Drop::Group(g.clone()));
        }
        if self.preferring {
            return None;
        }
        let area = z.content.filter(|c| c.contains(at))?;
        // Sulla pagina iniziale si sceglie solo come aprirla: in un gruppo, o da sola ai lati.
        if thing.unopened()
            && let Some(page) = self.opening()
            && page.contains(at)
        {
            if let Some(s) = self.slot(at, thing) {
                return (!s.same).then_some(Drop::Star(s.before));
            }
            if let Some((g, _)) = z.tiles.iter().find(|x| x.1.contains(at)) {
                // Un gruppo su sé stesso non va da nessuna parte.
                return (*thing != Thing::Team(g.clone())).then(|| Drop::Into(g.clone()));
            }
            return wings(page).into_iter().find(|w| w.1.contains(at)).map(|w| Drop::Alone(w.0));
        }
        // Altrove un gruppo si unisce a quello che si vede, o ne accoglie le console.
        if matches!(thing, Thing::Team(_)) {
            let here = &self.wins[self.win()];
            return match self.group_in(here).or_else(|| self.shared_name(here)) {
                Some(g) => Some(Drop::Join(g)),
                None => (self.terms(here) > 0).then_some(Drop::Meet(here.id)),
            };
        }
        let inside = |id: u64| match thing {
            Thing::Win(w) => self.wins.iter().any(|x| x.id == *w && x.root.has(id)),
            Thing::Pane(p) => *p == id,
            _ => false,
        };
        let here = &self.wins[self.win()];
        if here.big.is_none() && z.panes.len() > 1 && !z.panes.iter().all(|x| inside(x.0)) {
            let near = [(at.x - area.left(), Side::Left), (area.right() - at.x, Side::Right), (at.y - area.top(), Side::Top), (area.bottom() - at.y, Side::Bottom)];
            if let Some((_, side)) = near.into_iter().find(|x| x.0 < 18.0) {
                return Some(Drop::Edge(side));
            }
        }
        if here.big.is_none()
            && let Some((a, b, side)) = here.root.seam(area, at, inside)
        {
            return Some(Drop::Pair(a, b, side));
        }
        let (id, r) = *z.panes.iter().find(|x| x.1.contains(at))?;
        if inside(id) {
            return None;
        }
        let middle = (at.x - r.center().x).abs() < r.width() * 0.2 && (at.y - r.center().y).abs() < r.height() * 0.2;
        if middle {
            if groupable && let Some(g) = self.group_of(id) {
                return Some(Drop::Join(g));
            }
            if matches!(thing, Thing::Pane(p) if here.root.has(*p)) {
                return Some(Drop::Swap(id));
            }
        }
        Some(Drop::Side(id, Side::nearest(r, at)))
    }

    /// Il posto fra i preferiti più vicino ad `at`. Nel mezzo di un gruppo preferito si entra nel gruppo.
    pub(super) fn slot(&self, at: Pos2, thing: &Thing) -> Option<Slot> {
        const OUT: f32 = duck::GAP / 2.0;
        let z = &self.zones;
        let area = z.top.filter(|r| r.contains(at))?;
        let it = thing.star().filter(|s| self.safe.starred(s).is_some())?;
        let into = |(s, r): &(Star, Rect)| s.0 == Fav::Group && *s != it && r.shrink2(vec2(r.width() * 0.25, 0.0)).contains(at);
        if z.stars.iter().any(into) {
            return None;
        }
        // In ordine di lettura: la prima a cui il puntatore sta davanti. In colonna conta solo l'altezza.
        let column = z.stars.iter().all(|x| x.1.width() > area.width() * 0.6);
        let ahead = |r: &Rect| if column { at.y < r.center().y } else { at.y < r.top() - OUT || at.y <= r.bottom() + OUT && at.x < r.center().x };
        let k = z.stars.iter().position(|x| ahead(&x.1)).unwrap_or(z.stars.len());
        let own = z.stars.iter().position(|x| x.0 == it);
        // La barra sta dalla parte del puntatore: a fine riga, non in testa a quella dopo.
        let (r, after) = match z.stars.get(k) {
            Some((_, r)) if k == 0 || column || at.y >= r.top() - OUT => (*r, false),
            _ => z.stars.get(k.wrapping_sub(1)).map_or((area, false), |x| (x.1, true)),
        };
        let bar = if column {
            let y = if after { r.bottom() + OUT } else { r.top() - OUT };
            [pos2(r.left(), y), pos2(r.right(), y)]
        } else {
            let x = if after { r.right() + OUT } else { r.left() - OUT };
            [pos2(x, r.top()), pos2(x, r.bottom())]
        };
        Some(Slot { before: z.stars.get(k).map(|x| x.0.clone()), bar, same: own.is_some_and(|o| o == k || o + 1 == k) })
    }

    /// Nelle prove una pagina si disegna da sola, senza i riquadri intorno.
    #[cfg(test)]
    pub(super) fn fills(&mut self, r: Rect) {
        self.zones.content = Some(r);
        self.zones.panes = vec![(self.tabs[self.active].id, r)];
    }

    /// La pagina iniziale, se si vede.
    fn opening(&self) -> Option<Rect> {
        let shown = |id: u64| self.index(id).is_some_and(|i| matches!(self.tabs[i].page, Page::Start));
        self.zones.panes.iter().find(|x| shown(x.0) && !self.preferring).map(|x| x.1)
    }

    /// Una volta per fotogramma, a cose disegnate: mostra dove si finirebbe e, al rilascio, lo fa.
    pub(super) fn drag_step(&mut self, ctx: &Context, p: &Palette) {
        self.zones.stuck &= ctx.input(|i| i.pointer.any_down());
        let Some(d) = &mut self.drag else { return };
        let (at, down, esc) = ctx.input(|i| (i.pointer.latest_pos(), i.pointer.any_down(), i.key_pressed(Key::Escape)));
        let Some(at) = at else { return drop(self.drag.take()) };
        if esc {
            ctx.stop_dragging();
            self.zones.stuck = true;
            return drop(self.drag.take());
        }
        let float = Rect::from_min_size(at - d.hold, vec2(if d.wide > 0.0 { d.wide } else { d.face.width_in(ctx) }, duck::BAR));
        let now = ctx.input(|i| i.time);
        let on_bar = self.zones.bar.is_some_and(|b| b.contains(at));
        d.left_bar |= !on_bar;
        let left_bar = d.left_bar;
        let thing = d.thing.clone();
        if !left_bar {
            if !down {
                self.drag = None;
            }
            return;
        }
        let hooked = self.hook(ctx, at, &thing);
        // Agganciata, un dito che scivola appena sotto la barra non la perde.
        let on_bar = on_bar || hooked.is_some();
        // La scheda visibile portata giù lascia vedere quella accanto, per poterle unire.
        if let Thing::Win(w) = thing
            && !on_bar
            && self.wins.len() > 1
            && self.wins[self.win()].id == w
        {
            let k = self.win();
            self.go_win(if k > 0 { k - 1 } else { 1 });
            if let Some(d) = &mut self.drag {
                (d.drop, d.gap) = (None, None);
            }
            self.preview(ctx, p, float, None);
            ctx.request_repaint();
            return;
        }
        let drop = hooked.or_else(|| self.target(at, float.center().x, &thing));
        if !down {
            // La fila di questo fotogramma è già disegnata senza di lei.
            self.preview(ctx, p, float, None);
            let pairs = self.pairs();
            let done = drop.is_some_and(|x| self.drop_on(ctx, &thing, x));
            self.part(&pairs);
            // Lasciata dove non succede nulla: si torna a guardare quello che si era preso.
            if !done
                && let Thing::Win(w) = thing
                && let Some(k) = self.wins.iter().position(|x| x.id == w)
            {
                self.go_win(k);
            }
            self.drag = None;
            let id = match thing {
                Thing::Win(w) => Some(w),
                Thing::Pane(id) => self.wins.iter().find(|w| w.root == Node::Pane(id)).map(|w| w.id),
                _ => None,
            };
            self.zones.landing = id.filter(|_| on_bar).map(|id| (id, float.min, now));
            ctx.request_repaint();
            return;
        }
        self.preview(ctx, p, float, drop.as_ref());
        if let Some(d) = &mut self.drag {
            d.gap = match &drop {
                Some(Drop::Strip(next)) => Some(*next),
                // Richiudere lo spazio toglierebbe la scheda del gruppo da sotto il puntatore.
                Some(Drop::Join(_) | Drop::Meet(_)) if on_bar => d.gap,
                _ => None,
            };
            if d.drop != drop {
                d.drop.clone_from(&drop);
                ctx.request_repaint();
            }
        }
        let over = self.zones.strip.iter().find(|x| x.1.contains(at)).map(|x| x.0).filter(|w| thing != Thing::Win(*w));
        self.dwell_on(ctx, over);
        ctx.set_cursor_icon(if drop.is_some() { CursorIcon::Grabbing } else { CursorIcon::NoDrop });
    }

    /// Fermi su un'altra scheda per un attimo, la si apre: si può lasciare dentro.
    pub(super) fn dwell_on(&mut self, ctx: &Context, over: Option<u64>) {
        let now = ctx.input(|i| i.time);
        if over != self.dwell.map(|x| x.0) {
            self.dwell = over.map(|w| (w, now));
        }
        if let Some((w, since)) = self.dwell
            && (self.wins[self.win()].id != w || self.preferring)
        {
            if now - since > 0.5
                && let Some(k) = self.wins.iter().position(|x| x.id == w)
            {
                self.go_win(k);
            }
            ctx.request_repaint_after(std::time::Duration::from_millis(100));
        }
    }

    fn preview(&self, ctx: &Context, p: &Palette, float: Rect, drop: Option<&Drop>) {
        let paint = ctx.layer_painter(LayerId::new(Order::Tooltip, Id::unique("trascina")));
        let z = &self.zones;
        let area = |r: Rect| {
            paint.rect(r, ROUND, duck::alpha(p.accent, 0x48), Stroke::new(2.0_f32, p.accent), StrokeKind::Inside);
        };
        let mut say = None;
        if let Some(d) = self.drag.as_ref().filter(|d| d.thing.unopened() && ctx.input(|i| i.pointer.any_down()))
            && let Some(page) = self.opening()
        {
            self.landings(ctx, &paint, p, page, d.since, drop);
        }
        self.welcome(ctx, &paint, p, drop);
        let team = self.drag.as_ref().is_some_and(|d| matches!(d.thing, Thing::Team(_)));
        // Un gruppo prende tutta la finestra, non un lato: la si accende intera.
        if team && matches!(drop, Some(Drop::Meet(_) | Drop::Join(_))) && ctx.input(|i| i.pointer.latest_pos()).is_some_and(|at| z.content.is_some_and(|c| c.contains(at))) {
            drop_area(z.content, area);
        }
        match drop {
            Some(Drop::Alone(_)) if team => say = Some(tr("si apre il gruppo").to_string()),
            Some(Drop::Alone(_)) => say = Some(tr("si apre da sola").to_string()),
            Some(Drop::Into(g)) => say = Some(tf!("si apre in {}", g)),
            Some(Drop::Star(_)) => {
                let already = self.drag.as_ref().and_then(|d| d.thing.star()).is_some_and(|s| self.safe.starred(&s) == Some(true));
                say = Some(if already { tr("si sposta qui") } else { tr("fra i preferiti") }.to_string());
            }
            Some(Drop::Swap(_)) => say = Some(tr("scambia").to_string()),
            Some(Drop::Meet(_)) => say = Some(tr("insieme in un gruppo").to_string()),
            Some(x) if self.drag.as_ref().is_some_and(|d| self.meets(&d.thing, x)) => say = Some(tr("insieme in un gruppo").to_string()),
            Some(Drop::Group(g) | Drop::Join(g)) => {
                let tab = |id: u64| self.group_of(id).as_deref() == Some(g);
                for (_, r) in z.groups.iter().filter(|x| x.0 == *g) {
                    paint.rect_filled(*r, 4, duck::alpha(p.accent, 0x48));
                }
                drop_area(z.panes.iter().filter(|_| !self.preferring && !team).find(|x| tab(x.0)).map(|x| x.1), area);
                say = Some(match drop {
                    Some(Drop::Join(_)) if self.drag.as_ref().is_some_and(|d| d.thing == Thing::Team(g.clone())) => tr("si apre il gruppo").into(),
                    Some(Drop::Join(_)) => tf!("in {}, solo per ora", g),
                    _ if g.is_empty() => tr("togli dal gruppo").into(),
                    _ => tf!("nel gruppo {}", g),
                });
            }
            _ => {}
        }
        let Some(d) = &self.drag else { return };
        // Agganciata a un'altra scheda scende un poco, o la coprirebbe.
        let low = ctx.animate_bool_with_time_and_easing(Id::unique("agganciata"), d.hook.is_some_and(|h| h.2), 0.14, motion::out);
        let float = float.translate(vec2(0.0, 30.0 * low));
        // La scheda stessa, attaccata al cursore nel punto in cui la si è presa.
        let ui = Ui::new(ctx.clone(), Id::unique("in mano"), egui::UiBuilder::new().layer_id(paint.layer_id()).max_rect(ctx.content_rect()));
        let r = float.shrink2(vec2(2.0, 4.0));
        paint.add(egui::Shadow { offset: [0, 3], blur: 12, spread: 0, color: Color32::from_black_alpha(110) }.as_shape(r, duck::CONTROL));
        paint.rect_filled(r, duck::CONTROL, p.solid);
        d.face.paint(&ui, p, float, true, false);
        let Some(say) = say else { return };
        let g = paint.layout_no_wrap(say, FontId::proportional(duck::NOTE), p.label);
        let size = g.size() + vec2(16.0, 8.0);
        let screen = ctx.content_rect();
        let min = pos2(float.left().min(screen.right() - size.x).max(screen.left()), (float.bottom() + 4.0).min(screen.bottom() - size.y));
        paint.rect(Rect::from_min_size(min, size), 4, p.solid, Stroke::new(1.0_f32, p.border), StrokeKind::Inside);
        paint.galley(min + vec2(8.0, 4.0), g, p.label);
    }

    /// Dove si può lasciare ciò che si prende dalla pagina iniziale: i due lati entrano scorrendo, e i
    /// gruppi si accendono.
    fn landings(&self, ctx: &Context, paint: &egui::Painter, p: &Palette, page: Rect, since: f64, drop: Option<&Drop>) {
        let now = ctx.input(|i| i.time);
        let k = motion::out(((now - since) / 0.28) as f32);
        let paint = paint.with_clip_rect(page);
        let own = self.drag.as_ref().and_then(|d| if let Thing::Team(g) = &d.thing { Some(g) } else { None });
        let warm = |id: Id, on: bool| ctx.animate_bool_with_time_and_easing(id, on, 0.16, motion::out);
        for (side, r) in wings(page) {
            let hot = warm(Id::unique(("lato", side == Side::Left)), drop == Some(&Drop::Alone(side)));
            let away = if side == Side::Left { -1.0 } else { 1.0 } * (1.0 - k) * (r.width() + 12.0);
            let r = r.translate(vec2(away, 0.0));
            paint.rect(r, duck::CARD, p.solid.lerp_to_gamma(p.chosen, hot), Stroke::NONE, StrokeKind::Inside);
            let edge = [r.left_top(), r.right_top(), r.right_bottom(), r.left_bottom(), r.left_top()];
            // Il tratteggio scorre: è un posto che aspetta qualcosa.
            let run = (now * 14.0).rem_euclid(10.0) as f32;
            paint.extend(egui::Shape::dashed_line_with_offset(&edge, Stroke::new(1.0 + hot, p.border.lerp_to_gamma(p.accent, 0.5 + 0.5 * hot)), &[6.0], &[4.0], run));
            let c = r.center() - vec2(0.0, 14.0);
            super::pics::opening(&paint, p, c, hot, now);
            let g = paint.layout(if own.is_some() { tr("Apri il gruppo") } else { tr("Apri da sola") }.into(), FontId::proportional(duck::NOTE), p.label, r.width() - 12.0);
            paint.galley(pos2(c.x - g.size().x / 2.0, c.y + 34.0), g, p.label);
        }
        let beat = ((now * 3.2).sin() * 0.5 + 0.5) as f32;
        if let Some(r) = self.zones.top.filter(|r| r.height() > 8.0 && self.drag.as_ref().is_some_and(|d| d.thing.star().is_some())) {
            let hot = warm(Id::unique("fra i preferiti"), matches!(drop, Some(Drop::Star(_))));
            if self.zones.stars.is_empty() {
                // Non ce n'è ancora nessuno: il posto scende dall'alto, come gli altri due entrano dai lati.
                let r = r.translate(vec2(0.0, (k - 1.0) * (r.height() + 24.0)));
                paint.rect(r, duck::CARD, p.solid.lerp_to_gamma(p.chosen, hot), Stroke::NONE, StrokeKind::Inside);
                let edge = [r.left_top(), r.right_top(), r.right_bottom(), r.left_bottom(), r.left_top()];
                let run = (now * 14.0).rem_euclid(10.0) as f32;
                paint.extend(egui::Shape::dashed_line_with_offset(&edge, Stroke::new(1.0 + hot, p.border.lerp_to_gamma(p.accent, 0.5 + 0.5 * hot)), &[6.0], &[4.0], run));
                let g = paint.layout_no_wrap(tr("Tieni in cima, fra i preferiti").into(), FontId::proportional(duck::NOTE), p.label);
                let left = r.center().x - (g.size().x + 24.0) / 2.0;
                paint.text(pos2(left + 8.0, r.center().y), egui::Align2::CENTER_CENTER, if hot > 0.5 { '\u{eb59}' } else { '\u{ea6a}' }, duck::glyph(15.0 + 2.0 * hot), p.accent);
                paint.galley(pos2(left + 24.0, r.center().y - g.size().y / 2.0), g, p.label);
            } else {
                paint.rect_stroke(r, duck::PANEL, Stroke::new(1.0_f32, duck::alpha(p.accent, (90.0 + 70.0 * beat) as u8)), StrokeKind::Outside);
                if let Some(s) = ctx.input(|i| i.pointer.latest_pos()).filter(|_| hot > 0.0).and_then(|at| self.slot(at, &self.drag.as_ref()?.thing)).filter(|s| !s.same) {
                    paint.line_segment(s.bar, Stroke::new(3.0 * hot, p.accent));
                }
            }
        }
        for (g, r) in self.zones.tiles.iter().filter(|t| t.1.height() > 8.0 && Some(&t.0) != own) {
            let hot = warm(Id::unique(("gruppo che accoglie", g)), matches!(drop, Some(Drop::Into(x)) if x == g));
            // Solo il contorno: dentro c'è un gruppo intero, e si deve continuare a leggerlo.
            let line = Stroke::new(1.0 + hot, duck::alpha(p.accent, (90.0 + 70.0 * beat * (1.0 - hot) + 165.0 * hot) as u8));
            paint.rect_stroke(r.expand(3.0 * hot), duck::PANEL, line, StrokeKind::Outside);
            if hot > 0.0 {
                let c = r.right_center() - vec2(20.0, 5.0 * (1.0 - hot) - 2.0 * beat);
                paint.circle_filled(c, 11.0 * hot, p.accent);
                paint.text(c, egui::Align2::CENTER_CENTER, '\u{ea60}', duck::glyph(13.0 * hot), p.on_accent);
            }
        }
        ctx.request_repaint();
    }

    /// Vero se qualcosa è cambiato.
    fn drop_on(&mut self, ctx: &Context, thing: &Thing, drop: Drop) -> bool {
        let area = ctx.content_rect().size();
        match (&drop, thing) {
            (Drop::Group(g), Thing::Saved(name)) => {
                if let Some(q) = self.profiles().into_iter().find(|p| p.name == *name) {
                    self.save_profile(crate::model::Profile { group: g.clone(), ..q }, None);
                }
                return true;
            }
            (Drop::Group(_), _) => return false,
            (Drop::Star(before), _) => {
                let Some(it) = thing.star() else { return false };
                self.amend(|v| v.star_at(it, before.as_ref()));
                return true;
            }
            (Drop::Alone(_) | Drop::Into(_), _) if thing.unopened() => {
                let page = self.zones.panes.iter().map(|x| x.0).find(|id| self.index(*id).is_some_and(|i| matches!(self.tabs[i].page, Page::Start)));
                self.quick.clear();
                let Drop::Into(g) = &drop else {
                    if let Thing::Team(g) = thing {
                        if !self.gather(ctx, g) {
                            return false;
                        }
                        self.leave_start(page);
                        return true;
                    }
                    let Some(q) = self.carried(thing) else { return false };
                    self.used(&q);
                    self.open(ctx, q, page.and_then(|id| self.index(id)));
                    return true;
                };
                if !self.bring(ctx, thing, g) {
                    return false;
                }
                if self.set.grid && Self::grid_fits(area) {
                    self.grid(area, g);
                }
                self.leave_start(page);
                return true;
            }
            (Drop::Alone(_) | Drop::Into(_), _) => return false,
            (Drop::Join(g), Thing::Team(from)) if g == from => return self.gather(ctx, g),
            (Drop::Join(g), _) if thing.unopened() => return self.bring(ctx, thing, g),
            (Drop::Meet(w), Thing::Team(g)) => {
                let ids = self.wins.iter().find(|x| x.id == *w).map(|x| x.root.panes()).unwrap_or_default();
                if ids.is_empty() || !self.gather(ctx, g) {
                    return false;
                }
                self.join(area, g, &ids);
                return true;
            }
            (Drop::Strip(next), Thing::Team(g)) => {
                let before: Vec<u64> = self.wins.iter().map(|w| w.id).collect();
                if !self.gather(ctx, g) {
                    return false;
                }
                // Le finestre appena nate vanno dove si è lasciato; quelle che c'erano restano al loro posto.
                let here = self.tabs[self.active].id;
                let (old, new): (Vec<Win>, Vec<Win>) = std::mem::take(&mut self.wins).into_iter().partition(|w| before.contains(&w.id));
                self.wins = old;
                let k = next.and_then(|n| self.wins.iter().position(|w| w.id == n)).unwrap_or(self.wins.len());
                self.wins.splice(k..k, new);
                return self.show_pane(here);
            }
            (Drop::Meet(w), _) => {
                // Si apre quella scheda e ci si mette accanto: da lì il gruppo nasce come sempre.
                let Some(k) = self.wins.iter().position(|x| x.id == *w) else { return false };
                self.go_win(k);
                return self.drop_on(ctx, thing, Drop::Side(self.wins[k].focus, Side::Right));
            }
            (Drop::Join(g), _) => {
                self.join(area, g, &self.dragged_terms(thing));
                return true;
            }
            _ => {}
        }
        if let (Drop::Swap(b), Thing::Pane(a)) = (&drop, thing) {
            let w = self.win();
            self.wins[w].root.swap(*a, *b);
            return self.show_pane(*a);
        }
        // Dove si va, prima di staccare: la finestra d'arrivo può cambiare posto nell'elenco.
        let dest = self.wins[self.win()].id;
        let meet = self.meets(thing, &drop);
        let named = self.shared_name(&self.wins[self.win()]);
        let (root, focus) = match thing {
            Thing::Win(w) => {
                if drop == Drop::Strip(Some(*w)) {
                    return false;
                }
                let Some(k) = self.wins.iter().position(|x| x.id == *w) else { return false };
                let win = self.wins.remove(k);
                (win.root, win.focus)
            }
            Thing::Pane(id) => {
                // Nel frattempo la sessione può essere finita da sola.
                if self.index(*id).is_none() {
                    return false;
                }
                self.detach(*id);
                (Node::Pane(*id), *id)
            }
            // Già trattato sopra, ovunque lo si lasci.
            Thing::Team(_) => return false,
            Thing::Saved(_) | Thing::New(_) => {
                let Some(q) = self.carried(thing) else { return false };
                let before = self.tabs.len();
                self.open(ctx, q, None);
                if self.tabs.len() == before {
                    return false;
                }
                let id = self.tabs[before].id;
                self.detach(id);
                (Node::Pane(id), id)
            }
        };
        let win = self.wins.iter().position(|w| w.id == dest);
        // Dentro la finestra di un gruppo se ne fa parte, finché ci si sta.
        let mut ids = root.panes();
        match &drop {
            Drop::Strip(_) if matches!(thing, Thing::Pane(_)) => ids.into_iter().for_each(|id| self.go_home(id)),
            Drop::Side(..) | Drop::Edge(_) | Drop::Pair(..) => {
                let mut g = win.and_then(|w| self.group_in(&self.wins[w]));
                // Al contrario, chi porta la sua console di gruppo accoglie quelle che trova.
                if let Some(w) = win.filter(|_| g.is_none()) {
                    g = ids.iter().find_map(|id| self.group_of(*id));
                    ids.extend(self.wins[w].root.panes());
                }
                if let Some(g) = g {
                    for id in ids {
                        if let Some(i) = self.index(id)
                            && let Page::Term(t) = &mut self.tabs[i].page
                        {
                            t.group.clone_from(&g);
                        }
                    }
                }
            }
            _ => {}
        }
        match (drop, win) {
            (Drop::Side(at, side), Some(w)) if self.wins[w].root.has(at) => self.wins[w].root.split(at, side, root),
            (Drop::Edge(side), Some(w)) => self.wins[w].root.beside(side, root),
            (Drop::Pair(a, b, side), Some(w)) if self.wins[w].root.has(a) && self.wins[w].root.has(b) => self.wins[w].root.pair(a, b, side, root),
            (drop, _) => {
                let k = match drop {
                    Drop::Strip(Some(next)) => self.wins.iter().position(|w| w.id == next),
                    _ => None,
                };
                let id = match thing {
                    Thing::Win(w) => *w,
                    _ => {
                        self.next += 1;
                        self.next
                    }
                };
                self.wins.insert(k.unwrap_or(self.wins.len()), Win { id, root, focus, big: None, fit: false });
            }
        }
        if let Some(w) = self.wins.iter().position(|w| w.id == dest).filter(|_| meet) {
            self.unite(w, named);
        }
        self.show_pane(focus)
    }

    /// Apre nel gruppo `g` ciò che si porta, solo per ora. Se c'è già tutto si va lì.
    fn bring(&mut self, ctx: &Context, thing: &Thing, g: &str) -> bool {
        let list = self.guests(thing, g);
        if list.is_empty() {
            self.focus_group(g);
            return self.tabs.iter().any(|t| Self::in_group(t, g));
        }
        let start = self.next;
        for q in list {
            let before = self.next;
            self.used(&q);
            self.lend(ctx, g, q);
            // C'è qualcosa da risolvere, come un jump host che manca: le altre farebbero la stessa domanda.
            if self.next == before {
                break;
            }
        }
        self.next != start
    }

    /// Lasciandola qui due console si incontrano, e nessuna delle due ha già una console di gruppo.
    fn meets(&self, thing: &Thing, drop: &Drop) -> bool {
        if !matches!(drop, Drop::Side(..) | Drop::Edge(_) | Drop::Pair(..)) {
            return false;
        }
        let here = &self.wins[self.win()];
        let guest = match thing {
            Thing::Win(w) => self.wins.iter().find(|x| x.id == *w).is_some_and(|x| x.id != here.id && self.bare(x) && self.terms(x) > 0),
            Thing::Pane(id) => !here.root.has(*id) && self.index(*id).is_none_or(|i| matches!(self.tabs[i].page, Page::Term(_))),
            Thing::Saved(_) | Thing::New(_) => true,
            Thing::Team(_) => false,
        };
        guest && self.bare(here) && self.terms(here) > 0
    }

    /// Quante console ci sono in quella finestra.
    fn terms(&self, w: &Win) -> usize {
        w.root.panes().into_iter().filter_map(|id| self.index(id)).filter(|i| matches!(self.tabs[*i].page, Page::Term(_))).count()
    }

    /// Le console di quella finestra diventano un gruppo, con la sua console sotto. Se il gruppo che
    /// hanno già ne ha altre altrove se ne fa uno nuovo: un comando non deve finire dove non si vede.
    fn unite(&mut self, w: usize, named: Option<String>) {
        let ids: Vec<u64> = self.wins[w].root.panes().into_iter().filter(|id| self.index(*id).is_some_and(|i| matches!(self.tabs[i].page, Page::Term(_)))).collect();
        if ids.len() < 2 {
            return;
        }
        let own = self.index(ids[0]).and_then(|i| if let Page::Term(t) = &self.tabs[i].page { Some(t.group.clone()) } else { None });
        let own = own.filter(|g| !g.is_empty() && self.tabs.iter().all(|t| Self::in_group(t, g) == ids.contains(&t.id)));
        let named = named.filter(|g| self.tabs.iter().all(|t| !Self::in_group(t, g) || ids.contains(&t.id)));
        let name = named.or(own).unwrap_or_else(|| {
            let taken = self.groups();
            let shell = |n: &String| self.tabs.iter().any(|t| matches!(&t.page, Page::Group(g) if g.name == *n));
            (1..).map(|n| tf!("Gruppo {}", n)).find(|n| !taken.contains(n) && !shell(n)).unwrap_or_default()
        });
        for id in &ids {
            if let Some(i) = self.index(*id)
                && let Page::Term(t) = &mut self.tabs[i].page
            {
                t.group.clone_from(&name);
            }
        }
        let dest = self.wins[w].id;
        if self.shell_id(&name).is_none() && !self.common_ready(&name) { return; }
        self.group_tab(&name);
        let shell = self.tabs[self.active].id;
        self.detach(shell);
        if let Some(w) = self.wins.iter_mut().find(|w| w.id == dest) {
            w.root.under(Node::Pane(shell), COMMON);
        }
    }

    /// Le finestre con una console di gruppo e almeno due console.
    fn pairs(&self) -> Vec<u64> {
        self.wins.iter().filter(|w| self.group_in(w).is_some() && self.terms(w) > 1).map(|w| w.id).collect()
    }

    /// Fra quelle, dove è rimasta una console sola la console di gruppo non serve più.
    fn part(&mut self, before: &[u64]) {
        for id in before {
            let Some(w) = self.wins.iter().find(|w| w.id == *id).filter(|w| self.terms(w) == 1) else { continue };
            let Some(g) = self.group_in(w) else { continue };
            let last = w.root.panes().into_iter().find(|id| self.index(*id).is_some_and(|i| matches!(self.tabs[i].page, Page::Term(_))));
            self.disband(&g, last);
        }
    }

    /// Via la console del gruppo: chi resta prende tutta la scheda e torna al gruppo che ha salvato.
    pub(super) fn disband(&mut self, g: &str, last: Option<u64>) {
        if let Some(i) = self.tabs.iter().position(|t| matches!(&t.page, Page::Group(x) if x.name == g)) {
            self.close(i);
        }
        if let Some(id) = last {
            self.go_home(id);
            if let Some(w) = self.wins.iter_mut().find(|w| w.root == Node::Pane(id)) {
                (w.fit, w.big) = (false, None);
            }
        }
    }

    fn show_pane(&mut self, id: u64) -> bool {
        if let Some(i) = self.index(id) {
            self.go(i);
            let w = self.win();
            self.wins[w].big = None;
        }
        true
    }
}

#[cfg(test)]
mod common_shell_tests {
    use super::*;
    use crate::app::tests::{empty_app, tab};

    #[test]
    fn opening_a_group_respects_grid_and_manual_shell_below_threshold() {
        let ctx = Context::default();
        for grid in [false, true] {
            let mut app = empty_app(&ctx);
            app.set.grid = grid;
            let mut agent = tab(1, "lab", Kind::Local, "");
            if let Page::Term(t) = &mut agent.page { t.s.profile.command = "agent:codex".into(); }
            app.push(agent.page);
            app.push(tab(2, "lab", Kind::Ssh, "one").page);
            app.push(tab(3, "other", Kind::Ssh, "outside").page);
            for t in &app.tabs {
                if let Page::Term(x) = &t.page { x.s.shared.set_status(crate::term::Status::Open); }
            }
            app.open_group(&ctx, "lab");
            assert!(app.shell_id("lab").is_none());
            assert!(App::in_group(&app.tabs[app.active], "lab"));
            let panes = app.wins[app.win()].root.panes();
            assert_eq!(panes.len(), if grid { 2 } else { 1 });
            assert!(!panes.contains(&3));
            app.act(&ctx, super::super::Deed::Common("lab".into()));
            assert_eq!(app.shell_id("lab"), Some(app.tabs[app.active].id));
        }
    }

    /// Scrivendo nella shell comune sale la tastiera: resta quel riquadro solo, e il campo deve tenere il
    /// fuoco, o la tastiera si chiuderebbe subito.
    #[cfg(any(handheld, feature = "phone"))]
    #[test]
    fn the_keyboard_leaves_one_pane_and_never_steals_the_focus() {
        use eframe::egui::{Event, Panel, PointerButton, RawInput};
        let ctx = Context::default();
        let mut app = empty_app(&ctx);
        for (id, host) in [(1, "one"), (2, "two")] {
            app.push(tab(id, "lab", Kind::Ssh, host).page);
        }
        app.act(&ctx, super::super::Deed::Common("lab".into()));
        app.grid(vec2(360.0, 700.0), "lab");
        let shell = app.shell_id("lab").unwrap();
        let mut time = 0.0;
        let mut frame = |app: &mut App, size: Vec2, keyboard: f32, events: Vec<Event>| {
            time += 1.0;
            let input = RawInput { time: Some(time), events, screen_rect: Some(Rect::from_min_size(Pos2::ZERO, size)), ..Default::default() };
            let mut out = ctx.run_ui(input, |ui| {
                let p = duck::window_palette(true);
                Panel::bottom("tastiera").exact_size(keyboard).show(ui, |_| {});
                egui::CentralPanel::default().show(ui, |ui| app.panes(ui, &p));
            });
            out.textures_delta.clear();
            (app.zones.panes.clone(), ctx.memory(|m| m.focused()))
        };
        let tall = vec2(360.0, 700.0);
        for id in [1, shell] {
            let i = app.index(app.wins[0].root.panes()[usize::from(id == shell) * 2]).unwrap();
            app.go(i);
            for _ in 0..40 {
                frame(&mut app, tall, 0.0, vec![]);
            }
            let (all, before) = frame(&mut app, tall, 0.0, vec![]);
            assert_eq!(all.len(), 3);
            assert!(all.windows(2).all(|w| w[0].1.bottom() < w[1].1.top()), "uno sotto l'altro");
            assert!(before.is_some());
            for _ in 0..4 {
                let (one, now) = frame(&mut app, tall, 330.0, vec![]);
                assert_eq!((one.len(), one[0].0), (1, app.tabs[app.active].id));
                assert_eq!(now, before);
            }
            assert_eq!(frame(&mut app, tall, 0.0, vec![]).0.len(), 3);
        }
        // Dalla console alla shell comune con un tocco solo, anche se intanto spariscono i tasti.
        let i = app.index(app.wins[0].root.panes()[0]).unwrap();
        app.go(i);
        for _ in 0..40 {
            frame(&mut app, tall, 0.0, vec![]);
        }
        let r = frame(&mut app, tall, 0.0, vec![]).0[2].1;
        let at = pos2(r.center().x, r.bottom() - 14.0);
        let press = |pressed| Event::PointerButton { pos: at, button: PointerButton::Primary, pressed, modifiers: Default::default() };
        frame(&mut app, tall, 0.0, vec![Event::PointerMoved(at)]);
        frame(&mut app, tall, 0.0, vec![press(true)]);
        let (_, touched) = frame(&mut app, tall, 0.0, vec![press(false), Event::PointerGone]);
        assert!(touched.is_some() && app.tabs[app.active].id == shell);
        for _ in 0..4 {
            assert_eq!(frame(&mut app, tall, 0.0, vec![]).1, touched);
        }
        // Di traverso stanno affiancati.
        for _ in 0..40 {
            frame(&mut app, vec2(780.0, 360.0), 0.0, vec![]);
        }
        let wide = frame(&mut app, vec2(780.0, 360.0), 0.0, vec![]).0;
        assert!(wide.len() == 3 && wide.windows(2).all(|w| w[0].1.right() < w[1].1.left()));
    }

    #[test]
    fn a_local_shell_dragged_from_the_start_page_opens_where_it_is_left() {
        let ctx = Context::default();
        let shell = Thing::New(Box::new(Profile { command: "/bin/sh".into(), ..Profile::of(Kind::Local) }));
        let mut app = empty_app(&ctx);
        app.push(tab(1, "lab", Kind::Ssh, "one").page);
        // Due volte: ogni shell è nuova, anche se nel gruppo ce n'è già una.
        for n in [2, 3] {
            assert!(app.drop_on(&ctx, &shell, Drop::Into("lab".into())));
            assert_eq!(app.tabs.iter().filter(|t| App::in_group(t, "lab")).count(), n);
        }
        // Accanto a una console sola: nasce un gruppo, come con le connessioni.
        let mut app = empty_app(&ctx);
        app.push(tab(1, "", Kind::Ssh, "one").page);
        let (id, pane) = (app.wins[0].id, app.tabs[0].id);
        assert_eq!(app.welcomes(id, &shell), Some(Drop::Meet(id)));
        assert!(app.drop_on(&ctx, &shell, Drop::Side(pane, Side::Right)));
        assert_eq!(app.wins.len(), 1);
        assert!(app.groups().len() == 1 && app.group_in(&app.wins[0]).is_some());
    }

    #[test]
    fn a_group_dragged_as_a_whole_opens_or_takes_in() {
        let ctx = Context::default();
        let team = Thing::Team("lab".into());
        let fresh = || {
            let mut app = empty_app(&ctx);
            app.push(tab(1, "", Kind::Ssh, "alone").page);
            for host in ["one", "two"] {
                app.closed.push(Profile { host: host.into(), group: "lab".into(), command: "sh".into(), ..Profile::of(Kind::Local) });
            }
            app
        };
        // Nella fila, davanti alla scheda indicata.
        let mut app = fresh();
        let first = app.wins[0].id;
        assert!(app.drop_on(&ctx, &team, Drop::Strip(Some(first))));
        assert_eq!(app.tabs.iter().filter(|t| App::in_group(t, "lab")).count(), 2);
        assert_eq!(app.wins.last().unwrap().id, first);
        assert!(app.group_in(&app.wins[app.win()]).as_deref() == Some("lab"));
        // Su una console sola: entra nel gruppo.
        let mut app = fresh();
        let (first, pane) = (app.wins[0].id, app.tabs[0].id);
        assert_eq!(app.welcomes(first, &team), Some(Drop::Meet(first)));
        assert!(app.drop_on(&ctx, &team, Drop::Meet(first)));
        assert!(App::in_group(&app.tabs[app.index(pane).unwrap()], "lab"));
        assert_eq!(app.tabs.iter().filter(|t| App::in_group(t, "lab")).count(), 3);
        // Un gruppo che non ha niente da aprire non cambia nulla.
        let mut app = fresh();
        assert!(!app.drop_on(&ctx, &Thing::Team("vuoto".into()), Drop::Meet(first)));
        assert!(!App::in_group(&app.tabs[0], "vuoto"));
    }

    #[test]
    fn joining_an_agent_then_a_second_connection_keeps_group_and_focus() {
        let ctx = Context::default();
        let mut app = empty_app(&ctx);
        app.push(tab(1, "", Kind::Ssh, "one").page);
        let mut agent = tab(2, "", Kind::Local, "");
        if let Page::Term(t) = &mut agent.page { t.s.profile.command = "agent:claude".into(); }
        app.push(agent.page);
        app.go(0);
        assert!(app.drop_on(&ctx, &Thing::Pane(2), Drop::Side(1, Side::Right)));
        assert_eq!(app.tabs.len(), 2);
        let name = app.groups().into_iter().next().unwrap();
        let w = &app.wins[app.win()];
        let id = w.id;
        assert_eq!(w.focus, 2);
        assert_eq!(app.face(w, &duck::window_palette(true)).unwrap().0.name, name);
        app.push(tab(3, "", Kind::Ssh, "two").page);
        let landing = app.welcomes(id, &Thing::Pane(3)).unwrap();
        assert_eq!(landing, Drop::Join(name.clone()));
        assert!(app.drop_on(&ctx, &Thing::Pane(3), landing));
        let shell = &app.tabs[app.active];
        assert!(matches!(&shell.page, Page::Group(g) if g.name == name));
        assert_eq!(app.wins.len(), 1);
        assert_eq!(app.wins[0].root.panes(), [1, 2, 3, shell.id]);
        assert_eq!(app.wins[0].focus, shell.id);
    }
}

/// I due lati della pagina iniziale in cui una connessione si apre da sola.
fn wings(page: Rect) -> [(Side, Rect); 2] {
    let wide = ((page.width() - 700.0) / 2.0 - 28.0).clamp(76.0, 190.0).min(page.width() * 0.3);
    let r = page.shrink(12.0);
    [(Side::Left, r.with_max_x(r.left() + wide)), (Side::Right, r.with_min_x(r.right() - wide))]
}

/// La linea che dice a cosa si è agganciato un confine.
fn guide(ui: &Ui, p: &Palette, area: Rect, d: &Divider, at: f32, s: Snap) {
    let paint = ui.ctx().layer_painter(LayerId::new(Order::Tooltip, Id::unique("guida")));
    // In linea con un altro riquadro si vede per tutta la finestra; a metà, solo fra i due.
    let r = if s == Snap::Line { area } else { d.rect };
    let ends = if d.stacked { [pos2(r.left(), at), pos2(r.right(), at)] } else { [pos2(at, r.top()), pos2(at, r.bottom())] };
    paint.extend(egui::Shape::dashed_line(&ends, Stroke::new(1.5_f32, p.accent), 6.0, 4.0));
    let g = paint.layout_no_wrap(if s == Snap::Half { tr("a metà") } else { tr("allineato") }.into(), FontId::proportional(duck::NOTE), p.on_accent);
    let c = if d.stacked { pos2(d.rect.center().x, at) } else { pos2(at, d.rect.center().y) };
    let r = Rect::from_center_size(c, g.size() + vec2(16.0, 6.0));
    paint.rect_filled(r, duck::CONTROL, p.accent);
    paint.galley(r.center() - g.size() / 2.0, g, p.on_accent);
}

fn drop_area(r: Option<Rect>, paint: impl Fn(Rect)) {
    if let Some(r) = r {
        paint(r);
    }
}
