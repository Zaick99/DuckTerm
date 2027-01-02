//! La pagina dietro al `+`: le aperture rapide. A cassaforte chiusa, la papera e la password; le
//! shell di questo computer si aprono comunque.

use std::borrow::Cow;
use std::collections::{BTreeMap, BTreeSet};

use eframe::egui::{self, Align, FontId, Id, Key, Layout, Margin, Rect, RichText, ScrollArea, Sense, Stroke, StrokeKind, TextEdit, Ui, Vec2, pos2, vec2};

use super::panes::{self, Thing};
use super::teams::count;
use super::{App, Deed, Page, Safe};
use crate::agents;
use crate::duck::{self, Palette};
use crate::glyphs;
use crate::lang::tr;
use crate::model::{Kind, Profile};
use crate::motion;
use crate::session::local;
use crate::term::Status;
use crate::tf;
use crate::vault::{Fav, Star};

/// Una cosa da aprire con un clic: l'icona, o un segno se non ne ha, il nome e cos'è.
struct Tile<'a> {
    icon: Cow<'a, str>,
    sign: char,
    name: String,
    note: String,
    opens: Opens<'a>,
    /// Quella che apre Invio.
    first: bool,
}

/// Cosa c'è dietro a una tessera.
enum Opens<'a> {
    Saved(&'a Profile),
    Group(String),
    /// Una shell, un agente o un indirizzo: non è fra le connessioni salvate.
    New(Box<Profile>),
}

/// Un pezzo della pagina: il titolo e le sue tessere.
struct Section<'a> {
    head: Head<'a>,
    tiles: Vec<Tile<'a>>,
}

enum Head<'a> {
    Favorites,
    Recent,
    Here,
    Agents,
    /// Un indirizzo ancora da salvare.
    Address,
    Group {
        tile: Tile<'a>,
        /// Le sue connessioni ci sono tutte: cercando può essercene solo una parte.
        whole: bool,
        /// Si cercava proprio lui, più delle sue connessioni.
        named: bool,
        folded: bool,
    },
    /// Le connessioni senza gruppo, quando altre ne hanno uno.
    Loose { folded: bool },
    /// Tutte, se di gruppi non ce ne sono.
    Saved,
}

/// Ciò che serve a disegnare le tessere, uguale per tutte.
struct Look<'a> {
    p: &'a Palette,
    /// Le parole cercate, da accendere dove compaiono.
    words: Vec<String>,
    /// Le connessioni che hanno già una scheda collegata.
    live: BTreeSet<&'a str>,
    /// Falso mentre la pagina scivola sotto un puntatore fermo: quel clic non era per ciò che ci è arrivato.
    still: bool,
}

/// Cosa si è chiesto alla pagina in questo fotogramma.
#[derive(Default)]
struct Pick {
    deed: Option<Deed>,
    drag: Option<Thing>,
    edit: Option<Profile>,
    delete: Option<String>,
    /// Dove si lascia ciò che entra in un gruppo.
    zones: Vec<crate::form::GroupZone>,
    /// I preferiti che si vedono, e tutto il loro spazio.
    stars: Vec<(Star, Rect)>,
    top: Option<Rect>,
}

/// Cosa apre Invio con ciò che si è scritto.
#[derive(PartialEq)]
enum Goal {
    Address(Box<Profile>),
    Saved(String),
    Group(String),
    /// Vuoto: la console locale.
    Shell(String),
    /// Un agente di questo computer, per programma.
    Agent(&'static str),
}

/// Gli agenti installati: programma, nome e icona.
type Agents = [(&'static str, &'static str, &'static str)];

/// Quante stanno in una fila, e quanto è larga ognuna.
fn columns(room: f32) -> (usize, f32) {
    let n = ((room + GAP) / (200.0 + GAP)).floor().max(1.0);
    (n as usize, ((room - GAP * (n - 1.0)) / n).floor())
}

const GAP: f32 = 8.0;
const SIDE: f32 = 24.0;
const SECTION: f32 = 32.0;
/// Il titolo di un gruppo è alto quanto il suo tasto: così nemmeno lui tocca le tessere.
const TITLE: f32 = if duck::PHONE { 32.0 } else { 24.0 };
const ROW: f32 = 48.0;
/// Dove comincia il testo di una tessera, dopo l'icona.
const TEXT: f32 = 54.0;
/// La ricerca e il tasto accanto.
const BAR: f32 = 40.0;
/// La stella, col posto che prende a destra del nome. Sul telefono è grande quanto un dito.
const STAR: f32 = if duck::PHONE { 48.0 } else { 24.0 };

/// Il margine ai due lati: la colonna sta al centro, larga 700.
fn side(room: f32) -> f32 {
    ((room - 700.0) / 2.0).floor().max(SIDE)
}

/// Con meno connessioni di così si vedono tutte: le recenti sarebbero un doppione.
const MANY: usize = 7;

impl<'a> Tile<'a> {
    /// In mezzo alle altre del suo gruppo, il nome del gruppo è già nel titolo.
    fn saved(q: &'a Profile, group: bool) -> Self {
        Self { icon: Cow::Borrowed(&q.icon), sign: '\u{f0c1}', name: q.inventory_label(), note: place(q, group), opens: Opens::Saved(q), first: false }
    }

    fn shell(sign: char, name: &str, note: &str, command: &str) -> Self {
        let q = Profile { command: command.into(), ..Profile::of(Kind::Local) };
        Self { icon: Cow::Borrowed(""), sign, name: name.into(), note: note.into(), opens: Opens::New(Box::new(q)), first: false }
    }

    fn agent(&(program, name, icon): &(&str, &str, &'a str)) -> Self {
        let q = Profile { name: name.into(), icon: icon.into(), command: format!("{}{program}", agents::SCHEME), ..Profile::of(Kind::Local) };
        Self { icon: Cow::Borrowed(icon), sign: '\u{f120}', name: name.into(), note: tr("Usa le schede del suo gruppo").into(), opens: Opens::New(Box::new(q)), first: false }
    }

    fn deed(&self) -> Deed {
        match &self.opens {
            Opens::Saved(q) => Deed::Open((*q).clone()),
            Opens::New(q) => Deed::Open((**q).clone()),
            Opens::Group(g) => Deed::Gather(g.clone()),
        }
    }

    fn thing(&self) -> Thing {
        match &self.opens {
            Opens::Saved(q) => Thing::Saved(q.name.clone()),
            Opens::Group(g) => Thing::Team(g.clone()),
            Opens::New(q) => Thing::New(q.clone()),
        }
    }

    fn star(&self) -> Option<Star> {
        self.thing().star()
    }

    /// Alta quanto serve a ciò che c'è scritto.
    fn tall(&self) -> f32 {
        if self.note.lines().count() > 1 { 80.0 } else { 64.0 }
    }

    /// Torna anche se si è premuta la stella. `star`: se è fra i preferiti, e se lo dice anche senza mouse
    /// sopra; niente se non ci può stare.
    fn show(&self, ui: &mut Ui, k: &Look, size: Vec2, star: Option<(bool, bool)>) -> (egui::Response, bool) {
        let p = k.p;
        // Col dito trascinare la pagina la scorre.
        let (r, resp) = ui.allocate_exact_size(size, if duck::PHONE { Sense::click() } else { Sense::click_and_drag() });
        let live = matches!(&self.opens, Opens::Saved(q) if k.live.contains(q.name.as_str()));
        resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, if live { format!("{}, {}", self.name, tr("già aperta")) } else { self.name.clone() }));
        claim(ui, &resp);
        if resp.gained_focus() {
            resp.scroll_to_me(None);
        }
        // Fuori vista non si dipinge: con mille connessioni sarebbe quasi tutto il lavoro.
        if !ui.is_rect_visible(r) {
            return (resp, false);
        }
        let over = k.still && pointed(ui, &resp);
        let hot = over || k.still && resp.hovered() || resp.has_focus();
        let line = Stroke::new(1.0_f32, if hot || self.first { p.accent } else { p.separator });
        let fill = if hot { p.bg_hover } else { p.bg_field_alt.gamma_multiply(duck::cover()) };
        ui.painter().rect(r, duck::PANEL, fill, line, StrokeKind::Inside);
        let at = Rect::from_center_size(r.left_center() + vec2(28.0, 0.0), Vec2::splat(32.0));
        if !glyphs::paint(ui, &self.icon, at) {
            ui.painter().text(at.center(), egui::Align2::CENTER_CENTER, self.sign, FontId::proportional(18.0), p.accent);
        }
        if live {
            // Lo stesso punto verde delle schede collegate.
            let c = at.right_bottom() - vec2(3.0, 3.0);
            ui.painter().circle_filled(c, 6.0, if hot { p.bg_hover } else { p.bg_field_alt });
            ui.painter().circle_filled(c, 4.0, p.green);
        }
        let star = star.and_then(|(on, tell)| {
            let c = if duck::PHONE { r.right_center() - vec2(STAR / 2.0, 0.0) } else { r.right_top() + vec2(-19.0, 20.0) };
            if over || duck::PHONE {
                return Some(Some(star_mark(ui, p, c, resp.id, on)));
            }
            (on && tell).then(|| {
                ui.painter().text(c, egui::Align2::CENTER_CENTER, '\u{eb59}', duck::glyph(13.0), p.label_3);
                None
            })
        });
        let beside = if star.is_some() && duck::PHONE { STAR } else { 0.0 };
        if self.first {
            enter_key(ui, p, r.right_center() - vec2(16.0 + beside, 0.0));
        }
        let width = size.x - TEXT - beside - if self.first { SECTION } else { 12.0 };
        let name_color = if self.first { p.accent_text } else { p.label };
        let mut notes = self.note.lines();
        let (first, second) = (notes.next().unwrap_or_default(), notes.next().unwrap_or_default());
        let name_width = if star.is_some() { width.min(size.x - TEXT - 34.0) } else { width };
        let lines = [(self.name.as_str(), duck::BODY, name_color, 22.0, name_width), (first, duck::NOTE, p.label_2, 42.0, width), (second, duck::NOTE, p.label_2, 59.0, width)];
        // Accanto a una più alta il testo resta nel mezzo.
        let down = (size.y - self.tall()) / 2.0;
        let mut cut = false;
        for (text, size, color, y, width) in lines {
            let line = duck::found(ui, text, &k.words, size, color, p.accent_text, width);
            cut |= line.elided;
            ui.painter().galley(r.min + vec2(TEXT, down + y - line.size().y / 2.0), line, color);
        }
        let resp = resp.on_hover_cursor(egui::CursorIcon::PointingHand);
        match star.flatten() {
            // Un doppio clic la metterebbe e la toglierebbe subito.
            Some(s) if s.hovered() || s.clicked() => (resp, s.clicked() && !s.double_clicked()),
            // Per intero, solo ciò che qui non ci sta.
            _ if cut => (resp.on_hover_text(format!("{}\n{}", self.name, self.note)), false),
            _ => (resp, false),
        }
    }
}

/// Il tasto Invio, disegnato: quale si apre si vede prima di premerlo.
fn enter_key(ui: &Ui, p: &Palette, c: egui::Pos2) {
    let s = Stroke::new(1.4_f32, p.accent);
    ui.painter().line(vec![c + vec2(5.0, -5.0), c + vec2(5.0, 2.0), c + vec2(-5.0, 2.0)], s);
    ui.painter().line(vec![c + vec2(-1.5, -1.5), c + vec2(-5.0, 2.0), c + vec2(-1.5, 5.5)], s);
}

/// Il mouse è sopra, o sulla sua stella: nel momento del clic egui vede solo lei.
fn pointed(ui: &Ui, r: &egui::Response) -> bool {
    // Col dito non c'è un sopra: la stella sta nel menu.
    !duck::PHONE && !r.dragged() && (r.hovered() || ui.ctx().read_response(r.id.with("stella")).is_some_and(|s| s.hovered()))
}

/// La stella, piena su ciò che è fra i preferiti. Non prende la tastiera: le frecce vanno da una tessera all'altra.
fn star_mark(ui: &Ui, p: &Palette, at: egui::Pos2, of: Id, on: bool) -> egui::Response {
    let r = ui.interact(Rect::from_center_size(at, Vec2::splat(STAR)), of.with("stella"), Sense::CLICK);
    let say = if on { tr("Togli dai preferiti") } else { tr("Aggiungi ai preferiti") };
    r.widget_info(|| egui::WidgetInfo::selected(egui::Role::Button, true, on, say));
    let tone = if on || r.hovered() { p.accent } else { p.label_2 };
    // Riempiendosi cresce un attimo: si vede che il clic è arrivato.
    let pop = ui.ctx().animate_bool_with_time(of.with("piena"), on, 0.24);
    let size = 15.0 + if on { 5.0 * (pop * std::f32::consts::PI).sin() } else { 0.0 };
    ui.painter().text(at, egui::Align2::CENTER_CENTER, if on { '\u{eb59}' } else { '\u{ea6a}' }, duck::glyph(size), tone);
    r.on_hover_cursor(egui::CursorIcon::PointingHand).on_hover_text(say)
}

/// Chi cerca ha chiesto la prima, e questa è la prima che si disegna.
fn claim(ui: &Ui, r: &egui::Response) {
    let wanted = ui.data_mut(|d| d.remove_temp::<u64>(first_tile()));
    if wanted == Some(ui.ctx().cumulative_pass_nr()) {
        r.request_focus();
    }
}

/// Dove si segna, per questo disegno soltanto, che la prima tessera vuole la tastiera.
fn first_tile() -> egui::Id {
    egui::Id::unique("prima tessera")
}

/// Lo spazio prima di un pezzo della pagina, e il filo che lo divide da quello sopra.
fn apart(ui: &mut Ui, p: &Palette, line: bool) {
    let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), SECTION), Sense::hover());
    if line {
        ui.painter().hline(r.x_range(), ui.painter().round_to_pixel_center(r.center().y), Stroke::new(1.0_f32, p.border.gamma_multiply(0.7)));
    }
}

/// Un titoletto: solo il testo.
fn title(ui: &mut Ui, p: &Palette, text: &str) {
    ui.allocate_ui_with_layout(vec2(ui.available_width(), 16.0), Layout::left_to_right(Align::Center), |ui| {
        ui.add(egui::Label::new(RichText::new(text.to_uppercase()).size(duck::NOTE).color(p.label_3)).truncate());
    });
}

/// Il titolo di un gruppo di connessioni, che si preme per chiuderlo e riaprirlo.
struct Banner<'a> {
    icon: Option<(&'a str, char)>,
    name: &'a str,
    /// Quante ce ne sono sotto.
    n: usize,
    /// Niente mentre si cerca: lì si vede sempre ciò che si è trovato.
    folded: Option<bool>,
    /// Il tasto che le apre tutte, e se è quello di Invio.
    all: Option<bool>,
    /// Il tasto prende la tastiera se si cercava lui.
    named: bool,
    star: Option<bool>,
}

/// Cosa si è premuto di un titolo.
struct Pressed {
    resp: egui::Response,
    all: bool,
    star: bool,
}

impl Banner<'_> {
    fn show(&self, ui: &mut Ui, k: &Look) -> Pressed {
        let p = k.p;
        // Si prende e si porta altrove come una tessera. Col dito trascinare la pagina la scorre.
        let sense = if self.folded.is_some() { Sense::click() } else { Sense::CLICK };
        let sense = if duck::PHONE || self.icon.is_none() { sense } else { sense | Sense::DRAG };
        let (r, resp) = ui.allocate_exact_size(vec2(ui.available_width(), TITLE), sense);
        let say = format!("{}, {}", self.name, count(self.n));
        resp.widget_info(|| match self.folded {
            Some(folded) => egui::WidgetInfo::selected(egui::Role::Button, true, !folded, &say),
            None => egui::WidgetInfo::labeled(egui::Role::Label, true, &say),
        });
        if resp.gained_focus() {
            resp.scroll_to_me(None);
        }
        let mut out = Pressed { resp, all: false, star: false };
        let mut right = r.right();
        if let Some(first) = self.all {
            let mut side = ui.new_child(egui::UiBuilder::new().max_rect(r).layout(Layout::right_to_left(Align::Center)));
            let b = duck::small(&mut side, tr("Apri tutte"));
            if self.named {
                claim(ui, &b);
            }
            if b.gained_focus() {
                b.scroll_to_me(None);
            }
            right = b.rect.left() - GAP;
            if first {
                ui.painter().rect_stroke(b.rect, duck::FIELD, Stroke::new(1.0_f32, p.accent), StrokeKind::Inside);
                enter_key(ui, p, pos2(right - 5.0, r.center().y));
                right -= 16.0;
            }
            out.all = b.clicked();
        }
        if !ui.is_rect_visible(r) {
            return out;
        }
        let over = k.still && pointed(ui, &out.resp);
        let hot = self.folded.is_some() && (over || k.still && out.resp.hovered() || out.resp.has_focus());
        let mut left = r.left();
        if let Some((icon, sign)) = self.icon {
            let at = Rect::from_center_size(r.left_center() + vec2(8.0, 0.0), Vec2::splat(16.0));
            if !glyphs::paint(ui, icon, at) {
                ui.painter().text(at.center(), egui::Align2::CENTER_CENTER, sign, FontId::proportional(13.0), p.label_3);
            }
            left = at.right() + GAP;
        }
        let tone = if hot { p.label } else if self.icon.is_some() { p.label_2 } else { p.label_3 };
        let name = if self.icon.is_some() { self.name.to_owned() } else { self.name.to_uppercase() };
        let n = ui.painter().layout_no_wrap(self.n.to_string(), FontId::proportional(duck::NOTE), p.label_3);
        let text = duck::found(ui, &name, &k.words, duck::NOTE, tone, p.accent_text, right - left - n.size().x - 56.0);
        let mut end = left + text.size().x;
        ui.painter().galley(pos2(left, r.center().y - text.size().y / 2.0), text, tone);
        ui.painter().galley(pos2(end + GAP, r.center().y - n.size().y / 2.0), n.clone(), p.label_3);
        end += GAP + n.size().x;
        if let Some(folded) = self.folded {
            let to = f32::from(u8::from(!folded));
            let turn = motion::slide(ui.ctx(), out.resp.id.with("freccia"), to, to, 0.22, motion::out);
            duck::arrow(ui, pos2(end + 12.0, r.center().y), turn, tone);
            end += 16.0;
        }
        if out.resp.has_focus() {
            ui.painter().rect_stroke(Rect::from_min_max(r.min, pos2(end + 4.0, r.bottom())).expand2(vec2(4.0, 0.0)), duck::FIELD, Stroke::new(1.0_f32, p.accent), StrokeKind::Inside);
        }
        if let Some(on) = self.star {
            let c = pos2(end + 8.0 + STAR / 2.0, r.center().y);
            if over || duck::PHONE {
                let s = star_mark(ui, p, c, out.resp.id, on);
                out.star = s.clicked() && !s.double_clicked();
            } else if on {
                ui.painter().text(c, egui::Align2::CENTER_CENTER, '\u{eb59}', duck::glyph(13.0), p.label_3);
            }
        }
        if self.folded.is_some() {
            out.resp = out.resp.on_hover_cursor(egui::CursorIcon::PointingHand);
        }
        out
    }
}

/// Quanto un nome somiglia a ciò che si cerca: comincia così, comincia così una sua parola, lo contiene, no.
fn rank(name: &str, words: &[String]) -> u8 {
    let name = name.to_lowercase();
    let one = |w: &String| match name.find(w.as_str()) {
        Some(0) => 0,
        Some(_) if name.split(|c: char| !c.is_alphanumeric()).any(|x| x.starts_with(w.as_str())) => 1,
        Some(_) => 2,
        None => 3,
    };
    words.iter().map(one).min().unwrap_or(0)
}

/// Vero se è un indirizzo scritto per intero, e non un pezzo di nome da cercare.
fn whole(needle: &str) -> bool {
    needle.contains('@') || Profile::parse_target(needle).is_some_and(|t| t.port != 22 || t.host.parse::<std::net::IpAddr>().is_ok())
}

fn place(q: &Profile, group: bool) -> String {
    let tags = q.tags.iter().map(|t| format!(" #{t}")).collect::<String>();
    let security = if matches!(q.kind, Kind::Raw | Kind::Telnet) { format!("{} · ", tr("Non cifrato")) } else { String::new() };
    let group = if q.group.is_empty() || !group { String::new() } else { format!(" · {}", q.group) };
    let address = match q.kind {
        Kind::Local => panes::cut(q.place(), 48),
        _ => q.endpoint(),
    };
    format!("{}\n{security}{}{group}{tags}", address.replace(['\r', '\n'], " "), q.kind.label())
}

fn inventory_query(needle: &str) -> bool {
    needle.split_whitespace().any(|w| w.starts_with('#') || w.to_lowercase().starts_with("env:"))
}

fn near(q: &Profile, needle: &str) -> bool {
    q.matches_inventory(needle)
}

/// Una shell si cerca col suo nome o con quello del programma: `pwsh` trova PowerShell.
fn known((name, command): &(String, String), needle: &str) -> bool {
    let program = local::split(command).into_iter().next().unwrap_or_default().to_lowercase();
    name.to_lowercase().contains(needle) || program.rsplit(['/', '\\']).next().is_some_and(|p| p.contains(needle))
}

/// Le parole da trovare nei nomi: i filtri dell'inventario non lo sono.
fn words(typed: &str) -> Vec<String> {
    typed.split_whitespace().map(str::to_lowercase).filter(|w| !inventory_query(w)).collect()
}

/// Le cose a cui somiglia ciò che si è scritto.
fn alike(needle: &str, all: &[Profile], shells: &[(String, String)], agents: &Agents, first: impl Fn(&(String, String)) -> bool) -> Vec<Goal> {
    let mut out: Vec<Goal> = all.iter().filter(|q| !q.off && near(q, needle)).map(|q| Goal::Saved(q.name.clone())).collect();
    let mut groups: Vec<&String> = all.iter().filter(|q| !q.off && q.group.to_lowercase().contains(needle)).map(|q| &q.group).filter(|g| !g.is_empty()).collect();
    groups.sort();
    groups.dedup();
    out.extend(groups.into_iter().map(|g| Goal::Group(g.clone())));
    if tr("Console locale").to_lowercase().contains(needle) {
        out.push(Goal::Shell(String::new()));
    }
    for s in shells.iter().filter(|s| known(s, needle)) {
        let g = Goal::Shell(if first(s) { String::new() } else { s.1.clone() });
        if !out.contains(&g) {
            out.push(g);
        }
    }
    out.extend(agents.iter().filter(|a| called(a, needle)).map(|a| Goal::Agent(a.0)));
    out
}

/// Un agente si cerca col suo nome o con quello del programma.
fn called(a: &(&str, &str, &str), needle: &str) -> bool {
    a.1.to_lowercase().contains(needle) || a.0.contains(needle)
}

/// Cosa apre Invio: un nome intero, o un indirizzo scritto per intero; altrimenti l'unica cosa che gli
/// somiglia. Se sono di più si sceglie: aprire la macchina sbagliata è peggio di un tasto in più.
fn pick(typed: &str, locked: bool, all: &[Profile], shells: &[(String, String)], agents: &Agents, first: impl Fn(&(String, String)) -> bool) -> Option<Goal> {
    let needle = typed.trim().to_lowercase();
    // Un filtro non è un indirizzo.
    if needle.is_empty() || locked || inventory_query(&needle) {
        return None;
    }
    let same = |s: &str| s.to_lowercase() == needle;
    let on = || all.iter().filter(|q| !q.off);
    let saved = |q: &Profile| Goal::Saved(q.name.clone());
    if let Some(q) = on().find(|q| same(&q.name)) {
        return Some(saved(q));
    }
    let mut team = on().filter(|q| !q.group.is_empty() && same(&q.group));
    if let Some(q) = team.next() {
        // Un gruppo di una sola è quella.
        return Some(if team.next().is_some() { Goal::Group(q.group.clone()) } else { saved(q) });
    }
    if let Some(a) = agents.iter().find(|a| same(a.0) || same(a.1)) {
        return Some(Goal::Agent(a.0));
    }
    let typed = Profile::parse_target(typed);
    // Scritta per intero, una macchina già salvata si apre con la sua chiave e nel suo gruppo.
    let there = |q: &&Profile| same(&q.host) || typed.as_ref().is_some_and(|t| q.kind == Kind::Ssh && !t.user.is_empty() && q.user == t.user && q.port == t.port && q.host.eq_ignore_ascii_case(&t.host));
    let mut there = on().filter(there);
    if let Some(q) = there.next() {
        // Due connessioni alla stessa macchina, forse con utenti diversi.
        return there.next().is_none().then(|| saved(q));
    }
    let address = typed.map(|q| Goal::Address(Box::new(q)));
    if whole(&needle) {
        return address;
    }
    let mut like = alike(&needle, all, shells, agents, first);
    match like.len() {
        0 => address,
        // `web.example.com` non è «web.example.com.backup»: può essere una macchina nuova.
        1 if !(needle.contains('.') && address.is_some()) => like.pop(),
        _ => None,
    }
}

/// Dove deve trovarsi la pagina al prossimo disegno.
fn scrolled() -> Id {
    Id::unique("pagina iniziale, scorsa a")
}

/// Di quanto è ancora fuori posto ciò che sta sotto a preferiti e recenti quando loro cambiano: ci scivola.
/// Se cambiano fuori vista scorre la pagina, che ora è a `offset`, e sotto il puntatore non si muove niente.
fn rest(ui: &Ui, begin: f32, offset: f32) -> Vec2 {
    let (ctx, id) = (ui.ctx(), Id::unique("sotto ai preferiti"));
    let (wide, tall) = (ui.available_width(), (ui.next_widget_position().y - begin).round());
    let last = id.with("quanto sono alti");
    let was = ctx.data_mut(|d| {
        let was = d.get_temp::<(f32, f32)>(last);
        d.insert_temp(last, (wide, tall));
        was
    });
    let Some((_, t)) = was.filter(|w| w.0 == wide) else {
        motion::settle(ctx, id);
        return Vec2::ZERO;
    };
    if t != tall && begin + t.min(tall) < ui.clip_rect().top() {
        motion::settle(ctx, id);
        // Subito, prima che si veda: egui lo farebbe al fotogramma dopo.
        ctx.data_mut(|d| d.insert_temp(scrolled(), offset + tall - t));
        ctx.request_discard("i preferiti sono cambiati fuori vista");
        return Vec2::ZERO;
    }
    motion::travel(ctx, id, vec2(0.0, tall))
}

impl App {
    pub(super) fn locked(&self) -> bool {
        matches!(self.safe, Safe::Locked | Safe::Working(_))
    }

    /// La papera e, sotto, la password che apre la cassaforte.
    pub(super) fn lock_face(&mut self, ui: &mut Ui, p: &Palette, grab: bool) {
        let ctx = ui.ctx().clone();
        ui.vertical_centered(|ui| {
            // In una finestra bassa la papera si fa piccola: campo e tasto devono starci.
            let low = !duck::PHONE && ui.clip_rect().height() < 360.0;
            let (r, _) = ui.allocate_exact_size(Vec2::splat(if low { 72.0 } else { 112.0 }), Sense::hover());
            egui::Image::new(&self.logo[usize::from(ui.visuals().dark_mode)]).paint_at(ui, r);
            ui.add_space(GAP);
            duck::wordmark(ui, p, duck::BODY);
            // Mentre si apre, e quando la password è sbagliata, ogni cosa resta al suo posto.
            let busy = matches!(self.safe, Safe::Working(_));
            match &self.unlock_error {
                _ if busy => duck::caption(ui, p, tr("Apro la cassaforte…")),
                Some(e) => ui.label(RichText::new(e).size(duck::NOTE).color(p.red)),
                None => duck::caption(ui, p, tr("Le connessioni sono cifrate. Scrivi la password per aprirle.")),
            };
            if let Some(n) = self.waiting.filter(|n| *n > 0) {
                duck::caption(ui, p, &tf!("Tornano anche le connessioni rimaste aperte: {}", n));
            }
            ui.add_space(16.0);
            let wrong = Id::unique("password sbagliata");
            let field = TextEdit::singleline(&mut self.unlock).password(true).hint_text(if busy { "" } else { tr("Password") }).desired_width(264.0).margin(Margin::symmetric(8, 8));
            let room = ui.available_rect_before_wrap();
            let away = motion::shake(&ctx, wrong, !busy && self.unlock_error.is_some());
            let r = ui.add_enabled_ui(!busy, |ui| ui.place(Rect::from_center_size(egui::pos2(room.center().x + away, room.top() + 16.0), vec2(280.0, 32.0)), field)).inner;
            ui.allocate_rect(Rect::from_center_size(egui::pos2(room.center().x, room.top() + 16.0), vec2(280.0, 32.0)), Sense::hover());
            duck::forget_undo(&ctx, r.id);
            if grab && !busy {
                r.request_focus();
            }
            let enter = r.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter));
            if r.changed() {
                self.unlock_error = None;
            }
            ui.add_space(GAP);
            let go = ui.add_enabled_ui(!busy, |ui| duck::start_button(ui, p, None, if busy { "" } else { tr("Sblocca") }, true, 32.0)).inner;
            if busy {
                egui::Spinner::new().size(16.0).color(p.on_accent).paint_at(ui, Rect::from_center_size(go.rect.center(), Vec2::splat(16.0)));
            } else if (go.clicked() || enter) && !self.unlock.is_empty() {
                self.unlock(&ctx);
                self.grab = true;
            }
        });
    }

    pub(super) fn start_page(&mut self, ui: &mut Ui, p: &Palette, i: usize) {
        let grab = self.take_grab(i);
        let ctx = ui.ctx().clone();
        // Esc, o un clic ai lati, ci ripensa: la pagina si chiude e si torna da dove si era. Da sola resta.
        let mut leave = false;
        if i == self.active && self.tabs.len() > 1 && !self.preferring && self.dialog.is_none() && !egui::Popup::is_any_open(&ctx) {
            let page = ui.available_rect_before_wrap();
            // Evita la barra di scorrimento e i tocchi accidentali sul telefono.
            let side = side(page.width());
            let beside = |at: egui::Pos2| side > 40.0 && page.shrink2(vec2(14.0, 0.0)).contains(at) && !page.shrink2(vec2(side - 6.0, 0.0)).contains(at);
            leave = ui.input(|i| i.key_pressed(Key::Escape) || i.pointer.primary_clicked() && i.pointer.interact_pos().is_some_and(beside));
        }
        let (mut pick, mut fresh) = (Pick::default(), false);
        let mut batch = Vec::new();
        // La ricerca sta ferma in cima; scorre solo quello che c'è sotto.
        ui.spacing_mut().item_spacing = vec2(GAP, 0.0);
        let open = !self.locked();
        if open {
            let area = ui.available_rect_before_wrap();
            let area = area.shrink2(vec2(side(area.width()), 0.0)).with_min_y(area.top() + SIDE);
            ui.scope_builder(egui::UiBuilder::new().max_rect(area), |ui| {
                ui.allocate_ui_with_layout(vec2(ui.available_width(), BAR), Layout::right_to_left(Align::Center), |ui| {
                    let new = tr("Nuova connessione…");
                    let primary = !matches!(&self.safe, Safe::Open(v) if !v.data.profiles.is_empty());
                    fresh = duck::start_button(ui, p, Some('\u{ea60}'), new, primary, BAR).clicked();
                    self.ask_bar(ui, grab, i == self.active, &mut pick.deed);
                });
            });
        }
        let mut scroll = ScrollArea::vertical().auto_shrink(false);
        if let Some(y) = ctx.data_mut(|d| d.remove_temp::<f32>(scrolled())) {
            scroll = scroll.vertical_scroll_offset(y);
        }
        scroll.show_viewport(ui, |ui, seen| {
            // Portando qualcosa verso un bordo si arriva anche ai gruppi che non si vedono.
            if self.drag.is_some()
                && let Some(at) = ui.input(|i| i.pointer.latest_pos()).filter(|at| ui.clip_rect().contains(*at))
            {
                let c = ui.clip_rect();
                let by = if at.y < c.top() + 36.0 { 9.0 } else if at.y > c.bottom() - 36.0 { -9.0 } else { 0.0 };
                if by != 0.0 {
                    ui.scroll_with_delta(vec2(0.0, by));
                }
            }
            let side = side(ui.available_width());
            let view = ui.clip_rect().height();
            let area = ui.available_rect_before_wrap();
            let area = Rect::from_min_max(area.min + vec2(side, if open { 0.0 } else { SIDE }), area.max - vec2(side, 0.0));
            ui.scope_builder(egui::UiBuilder::new().max_rect(area), |ui| {
                if self.locked() {
                    // Il blocco è alto circa 400: poco sopra il centro, dove l'occhio lo mette nel mezzo.
                    ui.add_space(if duck::PHONE { SIDE } else { ((view - 400.0) / 24.0).floor().max(2.0) * GAP });
                    self.lock_face(ui, p, grab);
                    ui.add_space(16.0);
                }
                let goal = self.goal();
                if open {
                    self.inventory(ui, p, &mut batch);
                }
                let several = self.several(&goal);
                if several {
                    ui.add_space(8.0);
                    duck::caption(ui, p, tr("Più risultati: Invio va al primo, le frecce agli altri."));
                }
                // Fra più risultati può esserci anche una macchina non ancora salvata.
                let new = match &goal {
                    Some(Goal::Address(q)) => Some((**q).clone()),
                    _ if several => Profile::parse_target(&self.quick),
                    _ => None,
                };
                let page = self.sections(&goal, new, several, columns(ui.available_width()).0);
                let mut look = Look { p, words: if open { words(&self.quick) } else { vec![] }, live: self.live(), still: true };
                let top = page.iter().take_while(|s| matches!(s.head, Head::Favorites | Head::Recent)).count();
                let begin = ui.next_widget_position().y;
                for (i, s) in page[..top].iter().enumerate() {
                    self.shelf(ui, s, i > 0, &look, &mut pick);
                }
                let away = if open && self.quick.trim().is_empty() { rest(ui, begin, seen.top()) } else { Vec2::ZERO };
                look.still = away == Vec2::ZERO;
                let from = motion::mark(ui);
                for (i, s) in page[top..].iter().enumerate() {
                    self.shelf(ui, s, top + i > 0, &look, &mut pick);
                }
                motion::nudge(ui, from, away);
                // Portando qualcosa che non lo è, il posto dei preferiti c'è anche se non se ne vede nessuno.
                let new = |d: &super::panes::Drag| d.thing.star().is_some_and(|s| self.safe.starred(&s) == Some(false));
                if pick.top.is_none() && self.drag.as_ref().is_some_and(new) {
                    let c = ui.clip_rect();
                    pick.top = Some(Rect::from_min_size(pos2(ui.max_rect().left(), c.top() + GAP), vec2(ui.available_width(), 56.0)));
                }
                if page.is_empty() && !self.locked() && !self.quick.trim().is_empty() {
                    ui.add_space(SECTION);
                    duck::caption(ui, p, tr("Nessun risultato"));
                }
                ui.add_space(SIDE);
            });
        });
        self.zones.tiles = pick.zones;
        self.zones.stars = pick.stars;
        self.zones.top = pick.top;
        if let Some(name) = pick.delete {
            self.dialog = Some(super::Dialog::Delete(name));
        }
        if let Some(q) = pick.edit {
            self.edit_connection(q);
        }
        if let Some(thing) = pick.drag {
            self.start_drag(thing, None, p, &ctx);
        }
        // Solo ora: una pagina che non si dipinge più lascerebbe un fotogramma vuoto, e niente da far svanire.
        if leave {
            self.close(i);
            if let Some(i) = self.back.take().and_then(|id| self.index(id)) {
                self.go(i);
            }
            return ctx.request_repaint();
        }
        if !batch.is_empty() && self.dialog.is_none() {
            self.open_selection(&ctx, batch);
            self.quick.clear();
            return;
        }
        match pick.deed {
            // Chi mette in ordine la pagina ci resta, con ciò che cercava.
            Some(d @ (Deed::Star(_) | Deed::Place(..) | Deed::Fold(_))) => self.act(&ctx, d),
            // Come con Esc: la pagina si chiude, e si va alla scheda.
            Some(d @ Deed::Visit(_)) => {
                self.quick.clear();
                self.close(i);
                self.act(&ctx, d);
            }
            // La pagina diventa la console: non resta indietro vuota.
            Some(Deed::Open(q)) => {
                self.used(&q);
                self.quick.clear();
                self.open(&ctx, q, Some(i));
            }
            Some(d) => {
                let (id, wins) = (self.tabs[i].id, self.wins.len());
                self.quick.clear();
                self.act(&ctx, d);
                if self.wins.len() > wins
                    && let Some(i) = self.index(id)
                {
                    self.close(i);
                }
            }
            None if fresh => self.add_connection(),
            None => {}
        }
    }

    /// Un campo solo: filtra mentre si scrive, e Invio apre quella segnata. Con le frecce si passa alle tessere.
    fn ask_bar(&mut self, ui: &mut Ui, grab: bool, active: bool, deed: &mut Option<Deed>) {
        let id = egui::Id::unique("cerca o scrivi");
        // Scrivendo da una tessera si torna qui, senza perdere la lettera.
        let typed: String = ui.input(|i| i.events.iter().filter_map(|e| if let egui::Event::Text(t) = e { Some(t.as_str()) } else { None }).collect());
        let away = active && self.dialog.is_none() && ui.memory(|m| m.focused()).is_some_and(|f| f != id);
        if away && !typed.trim().is_empty() {
            self.quick.push_str(&typed);
            // Presa qui: il campo, appena a fuoco, la scriverebbe di nuovo.
            ui.input_mut(|i| i.events.retain(|e| !matches!(e, egui::Event::Text(_))));
            let mut state = egui::text_edit::TextEditState::load(ui.ctx(), id).unwrap_or_default();
            let end = egui::text::CCursor::new(self.quick.chars().count());
            state.cursor.set_char_range(Some(egui::text::CCursorRange::one(end)));
            state.store(ui.ctx(), id);
            ui.memory_mut(|m| m.request_focus(id));
        }
        let field = TextEdit::singleline(&mut self.quick).id(id).hint_text(tr("Cerca, o scrivi utente@host")).desired_width(f32::INFINITY).margin(Margin::symmetric(16, 8)).min_size(vec2(0.0, BAR)).align(egui::Align2::LEFT_CENTER);
        let r = ui.add(field);
        if grab && !duck::PHONE {
            r.request_focus();
        }
        if r.has_focus() && ui.input(|i| i.key_pressed(Key::ArrowDown)) {
            ui.memory_mut(|m| m.move_focus(egui::FocusDirection::Down));
        }
        if !(r.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter))) {
            return;
        }
        *deed = match self.goal() {
            Some(Goal::Address(q)) => Some(Deed::Open(*q)),
            Some(Goal::Saved(n)) => self.stored().iter().find(|q| q.name == n).cloned().map(Deed::Open),
            Some(Goal::Group(g)) => Some(Deed::Gather(g)),
            Some(Goal::Agent(a)) => agents_here().iter().find(|x| x.0 == a).map(|a| Tile::agent(a).deed()),
            Some(Goal::Shell(command)) => Some(Deed::Open(Profile { command, ..Profile::of(Kind::Local) })),
            None => None,
        };
        if deed.is_none() {
            r.request_focus();
            // Più d'una: la prima si segna, e la apre un altro Invio.
            if self.several(&None) {
                let now = ui.ctx().cumulative_pass_nr();
                ui.data_mut(|d| d.insert_temp(first_tile(), now));
            }
        }
    }

    /// Le connessioni salvate, senza copiarle.
    fn stored(&self) -> &[Profile] {
        if let Safe::Open(v) = &self.safe { &v.data.profiles } else { &[] }
    }

    /// Quelle che hanno già una scheda collegata.
    fn live(&self) -> BTreeSet<&str> {
        let open = |t: &super::Tab| matches!(&t.page, Page::Term(t) if t.s.shared.status() == Status::Open);
        self.tabs.iter().filter(|t| open(t)).filter_map(|t| if let Page::Term(t) = &t.page { Some(t.s.profile.name.as_str()) } else { None }).filter(|n| !n.is_empty()).collect()
    }

    fn goal(&self) -> Option<Goal> {
        let first = self.first_shell();
        pick(&self.quick, self.locked(), self.stored(), local::shells(), agents_here(), |s| first == Some(s))
    }

    /// Ciò che si è scritto somiglia a più cose, o a una sola che però non è detto sia quella.
    fn several(&self, goal: &Option<Goal>) -> bool {
        let needle = self.quick.trim().to_lowercase();
        !needle.is_empty() && !self.locked() && goal.is_none() && !inventory_query(&needle) && !alike(&needle, self.stored(), local::shells(), agents_here(), |_| false).is_empty()
    }

    fn inventory(&mut self, ui: &mut Ui, p: &Palette, batch: &mut Vec<Profile>) {
        let Safe::Open(v) = &self.safe else { return };
        let filter = self.quick.trim().to_owned();
        if filter.is_empty() {
            if !v.data.filters.is_empty() {
                ui.add_space(GAP);
                ui.horizontal_wrapped(|ui| {
                    for (title, query) in &v.data.filters {
                        if duck::start_button(ui, p, None, title, false, 32.0).clicked() { self.quick.clone_from(query); }
                    }
                });
            }
            return;
        }
        if !inventory_query(&filter) { return; }
        ui.add_space(GAP);
        let saved = v.data.filters.contains_key(&filter);
        let mut change = false;
        let chosen: Vec<_> = v.data.profiles.iter().filter(|q| !q.off && q.matches_inventory(&filter)).collect();
        ui.horizontal_wrapped(|ui| {
            change = duck::start_button(ui, p, None, if saved { tr("Rimuovi filtro") } else { tr("Salva filtro") }, false, 32.0).clicked();
            ui.label(count(chosen.len()));
        });
        if chosen.len() > 1 {
            let identity: Vec<_> = chosen.iter().map(|q| (&q.name, &q.environment, &q.user, &q.host, q.port)).collect();
            ui.push_id((&filter, identity), |ui| {
                ui.collapsing(tr("Anteprima del gruppo temporaneo"), |ui| {
                    for q in &chosen {
                        ui.label(format!("{} · {}", q.inventory_label(), place(q, true).replace('\n', " · ")));
                    }
                    ui.label(tr("L’apertura avvia anche gli script dei profili selezionati."));
                    if duck::start_button(ui, p, None, tr("Apri gruppo temporaneo"), false, ROW).clicked() {
                        batch.extend(chosen.iter().map(|q| (*q).clone()));
                    }
                });
            });
        }
        if change {
            self.amend(|c| {
                if saved { c.filters.remove(&filter); } else { c.filters.insert(filter.clone(), filter); }
            });
        }
    }

    fn open_selection(&mut self, ctx: &egui::Context, profiles: Vec<Profile>) {
        let mut used = self.groups();
        used.extend(self.tabs.iter().filter_map(|t| match &t.page { super::Page::Group(g) => Some(g.name.clone()), _ => None }));
        used.extend(self.closed.iter().map(|q| q.group.clone()));
        let Some(name) = (1..).map(|i| format!("{} {i}", tr("Gruppo temporaneo"))).find(|s| !used.contains(s)) else { return };
        let mut ids = Vec::new();
        for q in profiles {
            let before = self.next;
            self.open(ctx, q, None);
            if self.next != before { ids.push(self.next); }
            if self.dialog.is_some() { break; }
        }
        if !ids.is_empty() {
            self.join(ctx.content_rect().size(), &name, &ids);
        }
    }

    fn first_shell(&self) -> Option<&'static (String, String)> {
        let all = local::shells();
        all.iter().find(|s| s.1 == self.set.shell).or(all.first())
    }

    /// Cosa c'è nella pagina, dall'alto: i preferiti, le ultime aperte, questo computer, i suoi agenti e poi
    /// le connessioni, un gruppo alla volta. Cercando resta ciò che somiglia. `row`: quante in una fila.
    fn sections(&self, goal: &Option<Goal>, new: Option<Profile>, several: bool, row: usize) -> Vec<Section<'_>> {
        let section = |head, tiles| Section { head, tiles };
        let needle = if self.locked() { String::new() } else { self.quick.trim().to_lowercase() };
        let here = section(Head::Here, self.shell_tiles(&needle, goal));
        let mut out = vec![];
        if self.locked() {
            out.push(here);
        } else {
            let all: Vec<&Profile> = self.stored().iter().filter(|q| !q.off).collect();
            let address = new.map(|q| {
                let name = tf!("Connetti a {}", q.title());
                let tile = Tile { icon: Cow::Borrowed(""), sign: '\u{f0c1}', name, note: tr("Connessione SSH").into(), opens: Opens::New(Box::new(q)), first: goal.is_some() };
                section(Head::Address, vec![tile])
            });
            let (before, after) = if several { (None, address) } else { (address, None) };
            out.extend(before);
            if needle.is_empty() {
                out.push(section(Head::Favorites, self.favorite_tiles(&all)));
                out.push(section(Head::Recent, self.recent_tiles(&all, row)));
            }
            out.push(here);
            let agents = agents_here().iter().filter(|a| called(a, &needle));
            out.push(section(Head::Agents, agents.map(|a| Tile { first: matches!(goal, Some(Goal::Agent(x)) if *x == a.0), ..Tile::agent(a) }).collect()));
            out.extend(self.saved_sections(&all, &needle, goal));
            out.extend(after);
        }
        out.retain(|s| !s.tiles.is_empty());
        out
    }

    /// I preferiti di questo computer che ci sono ancora, e accesi.
    fn favorite_tiles<'a>(&'a self, all: &[&'a Profile]) -> Vec<Tile<'a>> {
        let Safe::Open(v) = &self.safe else { return vec![] };
        let find = |(what, name): &Star| match what {
            Fav::Saved => all.iter().find(|q| q.name == *name).map(|q| Tile::saved(q, true)),
            Fav::Group => self.group_tile(name, all),
            Fav::Local if name.is_empty() => self.console_tile(),
            Fav::Local => {
                let agent = || agents_here().iter().find(|a| name.strip_prefix(agents::SCHEME) == Some(a.0)).map(Tile::agent);
                local::shells().iter().find(|s| s.1 == *name).map(shell_tile).or_else(agent)
            }
            Fav::Unknown => None,
        };
        v.data.favorites.iter().filter_map(find).collect()
    }

    /// Ciò che si è aperto per ultimo, connessioni e gruppi: una fila sola, e solo se serve. I preferiti
    /// sono già lì sopra.
    fn recent_tiles<'a>(&'a self, all: &[&'a Profile], row: usize) -> Vec<Tile<'a>> {
        let find = |(place_, opened): (&str, bool)| {
            if let Some(g) = place_.strip_prefix("❯ ") {
                return self.group_tile(g, all);
            }
            // Un indirizzo scritto a mano non è salvato: si ritrova da com'era scritto.
            let typed = || Profile::parse_target(place_).filter(|_| opened && place_.contains('@'));
            let written = |q: Profile| Tile { icon: Cow::Borrowed(""), sign: '\u{f0c1}', name: q.title(), note: place(&q, true), opens: Opens::New(Box::new(q)), first: false };
            all.iter().find(|q| q.name == place_).map(|q| Tile::saved(q, true)).or_else(|| typed().map(written))
        };
        let starred = |t: &Tile| t.star().is_some_and(|s| self.safe.starred(&s) == Some(true));
        let list: Vec<Tile> = self.hist.recent().into_iter().filter_map(find).filter(|t| !starred(t)).take(row.max(2)).collect();
        if all.len() < MANY && !list.iter().any(|t| matches!(t.opens, Opens::New(_))) { vec![] } else { list }
    }

    /// Un gruppo intero, se ha connessioni accese.
    fn group_tile(&self, g: &str, all: &[&Profile]) -> Option<Tile<'static>> {
        let n = all.iter().filter(|q| q.group == g).count();
        (n > 0).then(|| self.whole_group(g, n))
    }

    fn whole_group(&self, g: &str, n: usize) -> Tile<'static> {
        Tile { icon: Cow::Owned(self.group_icon(g)), sign: '\u{f009}', name: g.into(), note: count(n), opens: Opens::Group(g.into()), first: false }
    }

    /// Quella che si apre senza sceglierne una.
    fn console_tile(&self) -> Option<Tile<'static>> {
        (!cfg!(target_os = "ios")).then(|| Tile::shell('\u{f120}', tr("Console locale"), self.first_shell().map_or("", |s| s.0.as_str()), ""))
    }

    /// La shell scelta nelle impostazioni, poi le altre trovate. Cercando, solo quelle che c'entrano.
    fn shell_tiles(&self, needle: &str, goal: &Option<Goal>) -> Vec<Tile<'static>> {
        let first = self.first_shell();
        let wanted = tr("Console locale").to_lowercase().contains(needle) || first.is_some_and(|s| known(s, needle));
        let others = local::shells().iter().filter(|s| Some(*s) != first && known(s, needle)).map(shell_tile);
        let is = |t: &Tile| matches!((goal, &t.opens), (Some(Goal::Shell(x)), Opens::New(q)) if *x == q.command);
        self.console_tile().filter(|_| wanted).into_iter().chain(others).map(|t| Tile { first: is(&t), ..t }).collect()
    }

    /// Le connessioni salvate, un gruppo alla volta; in fondo quelle che non ne hanno uno. Cercando viene
    /// prima ciò che somiglia di più: è lì che va Invio.
    fn saved_sections<'a>(&'a self, all: &[&'a Profile], needle: &str, goal: &Option<Goal>) -> Vec<Section<'a>> {
        let words = words(needle);
        let shut = |g: &str| needle.is_empty() && matches!(&self.safe, Safe::Open(v) if v.data.folded.contains(g));
        // Quante sono in tutto, e quelle trovate.
        let mut groups: BTreeMap<&str, (usize, Vec<(u8, &Profile)>)> = BTreeMap::new();
        for q in all {
            let g = groups.entry(&q.group).or_default();
            g.0 += 1;
            if near(q, needle) {
                g.1.push((rank(&q.name, &words), q));
            }
        }
        let grouped = groups.keys().any(|g| !g.is_empty());
        let mut list: Vec<_> = groups.into_iter().filter(|(_, g)| !g.1.is_empty()).map(|(g, (n, mut found))| {
            found.sort_by_key(|q| q.0);
            // A pari somiglianza una connessione viene prima di un gruppo intero.
            let (best, own) = (2 * found[0].0, if g.is_empty() || words.is_empty() { u8::MAX } else { 2 * rank(g, &words) + 1 });
            (best.min(own), g, n, own < best, found)
        }).collect();
        list.sort_by_key(|x| (x.0, x.1.is_empty(), x.1.to_lowercase(), x.1));
        let section = |(_, g, n, named, found): (u8, &str, usize, bool, Vec<(u8, &'a Profile)>)| {
            let whole = found.len() == n;
            let tiles = found.into_iter().map(|(_, q)| Tile { first: matches!(goal, Some(Goal::Saved(x)) if *x == q.name), ..Tile::saved(q, false) }).collect();
            let head = match g {
                "" if grouped => Head::Loose { folded: shut(g) },
                "" => Head::Saved,
                _ => Head::Group { tile: Tile { first: matches!(goal, Some(Goal::Group(x)) if x == g), ..self.whole_group(g, n) }, whole, named, folded: shut(g) },
            };
            Section { head, tiles }
        };
        list.into_iter().map(section).collect()
    }

    fn shelf(&self, ui: &mut Ui, s: &Section, line: bool, k: &Look, out: &mut Pick) {
        let p = k.p;
        let starred = |t: &Tile| t.star().and_then(|s| self.safe.starred(&s));
        // Cercando si vede sempre tutto ciò che si è trovato.
        let searching = !self.locked() && !self.quick.trim().is_empty();
        let n = s.tiles.len();
        apart(ui, p, line);
        let begin = ui.next_widget_position();
        let (mut group, mut shut) = (None, false);
        match &s.head {
            Head::Favorites => title(ui, p, tr("Preferiti")),
            Head::Recent => title(ui, p, tr("Recenti")),
            Head::Here => title(ui, p, if duck::PHONE { tr("Su questo telefono") } else { tr("Su questo computer") }),
            Head::Agents => title(ui, p, tr("Agenti AI")),
            Head::Address => title(ui, p, tr("Nuovo indirizzo")),
            Head::Saved => title(ui, p, tr("Connessioni")),
            Head::Loose { folded } => {
                let hit = Banner { icon: None, name: tr("Senza gruppo"), n, folded: (!searching).then_some(*folded), all: None, named: false, star: None }.show(ui, k);
                if hit.resp.clicked() && k.still {
                    out.deed = Some(Deed::Fold(String::new()));
                }
                shut = *folded;
            }
            Head::Group { tile, whole, named, folded } => {
                // Una sola si apre da sé: «tutte» non direbbe niente.
                let all = (*whole && n > 1).then_some(tile.first);
                let hit = Banner { icon: Some((&tile.icon, tile.sign)), name: &tile.name, n, folded: (!searching).then_some(*folded), all, named: *named, star: starred(tile) }.show(ui, k);
                if hit.all {
                    out.deed = Some(tile.deed());
                } else if hit.resp.clicked() && k.still && !searching {
                    out.deed = Some(Deed::Fold(tile.name.clone()));
                }
                self.tile_extras(&hit.resp, tile, hit.star && k.still, &[], k, out);
                group = Some((tile.name.clone(), hit.resp.rect));
                shut = *folded;
            }
        }
        let wide = columns(ui.available_width()).1;
        // Larga il doppio: a chi ci si collega si deve leggere per intero.
        let wide = if matches!(s.head, Head::Address) { (2.0 * wide + GAP).min(ui.available_width()) } else { wide };
        let tall = s.tiles.iter().map(Tile::tall).fold(0.0, f32::max);
        let top = matches!(s.head, Head::Favorites);
        if !shut {
            ui.add_space(GAP);
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing = Vec2::splat(GAP);
                for (i, t) in s.tiles.iter().enumerate() {
                    let (from, seen) = (motion::mark(ui), ui.opacity());
                    // Quello che si sta portando altrove, qui si vede appena.
                    if top && self.drag.as_ref().is_some_and(|d| d.thing == t.thing()) {
                        ui.set_opacity(seen * 0.35);
                    }
                    let (r, star) = t.show(ui, k, vec2(wide, tall), starred(t).map(|on| (on, !top)));
                    ui.set_opacity(seen);
                    if r.clicked() && k.still {
                        out.deed = Some(t.deed());
                    }
                    self.tile_extras(&r, t, star && k.still, if top { &s.tiles[i.saturating_sub(1)..] } else { &[] }, k, out);
                    let r = if t.star().is_some_and(|s| s.0 == Fav::Local && s.1.starts_with(agents::SCHEME)) { r.on_hover_text(tr("Trascinalo in un gruppo: potrà usare quelle connessioni, finché resta lì.")) } else { r };
                    if let Opens::Group(g) = &t.opens {
                        out.zones.push((g.clone(), r.rect.intersect(ui.clip_rect())));
                    }
                    if let Some((_, all)) = &mut group {
                        *all = all.union(r.rect);
                    }
                    if top && let Some(it) = t.star() {
                        // Cambiando posto ci scivola.
                        let away = motion::travel(ui.ctx(), Id::unique(("preferito", &it)), (r.rect.min - begin).round());
                        motion::nudge(ui, from, away);
                        out.stars.push((it, r.rect));
                    }
                }
            });
        }
        if top {
            let all = Rect::from_min_max(begin, pos2(begin.x + ui.available_width(), ui.min_rect().bottom()));
            out.top = Some(all.expand(GAP).intersect(ui.clip_rect()));
        }
        // Si lascia ovunque nel gruppo, non solo sul titolo. Il suo non accoglie ciò che ne viene.
        let from = |name: &str| s.tiles.iter().any(|t| matches!(&t.opens, Opens::Saved(q) if q.name == name));
        let own = self.drag.as_ref().is_some_and(|d| matches!(&d.thing, Thing::Saved(name) if from(name)));
        out.zones.extend(group.filter(|_| !own).map(|(g, r)| (g, r.expand(GAP).intersect(ui.clip_rect()))));
    }

    /// Ciò che tessere e titoli dei gruppi hanno in comune: la stella, il menu e il trascinamento. `near`:
    /// fra i preferiti, quello prima (o lui, se è il primo) e quelli che seguono.
    fn tile_extras(&self, r: &egui::Response, t: &Tile, star: bool, near: &[Tile], k: &Look, out: &mut Pick) {
        if star {
            out.deed = t.star().map(Deed::Star);
        }
        if r.drag_started() && !duck::PHONE {
            out.drag = Some(t.thing());
        }
        // Un indirizzo non salvato si apre e basta.
        let on = t.star().and_then(|s| self.safe.starred(&s));
        if on.is_none() && matches!(t.opens, Opens::New(_)) {
            return;
        }
        duck::context(r, |ui| {
            if let Opens::Group(g) = &t.opens {
                out.deed = self.group_menu(ui, g).or(out.deed.take());
                place_items(ui, t, near, out);
                return;
            }
            if let Opens::Saved(q) = &t.opens
                && k.live.contains(q.name.as_str())
                && duck::item(ui, '\u{ea9c}', tr("Vai alla scheda aperta"), "").clicked()
            {
                out.deed = Some(Deed::Visit(q.name.clone()));
            }
            if duck::item(ui, '\u{eb2c}', tr("Apri"), "").clicked() {
                out.deed = Some(t.deed());
            }
            if let Opens::Saved(q) = &t.opens
                && duck::item(ui, '\u{ea73}', tr("Modifica"), "").clicked()
            {
                out.edit = Some((*q).clone());
            }
            if on.is_some_and(|on| duck::star_item(ui, on).clicked()) {
                out.deed = t.star().map(Deed::Star);
            }
            place_items(ui, t, near, out);
            if let Opens::Saved(q) = &t.opens
                && duck::item_danger(ui, '\u{ea81}', tr("Elimina…"), "").clicked()
            {
                out.delete = Some(q.name.clone());
            }
        });
    }
}

/// Cambiare posto a un preferito senza trascinarlo: sul telefono, e da tastiera.
fn place_items(ui: &mut Ui, t: &Tile, near: &[Tile], out: &mut Pick) {
    let Some(it) = t.star() else { return };
    let list: Vec<Star> = near.iter().filter_map(Tile::star).collect();
    let Some(at) = list.iter().position(|s| *s == it) else { return };
    if at > 0 && duck::item(ui, '\u{eaa1}', tr("Sposta prima"), "").clicked() {
        out.deed = Some(Deed::Place(it.clone(), Some(list[at - 1].clone())));
    }
    if at + 1 < list.len() && duck::item(ui, '\u{ea9a}', tr("Sposta dopo"), "").clicked() {
        out.deed = Some(Deed::Place(it, list.get(at + 2).cloned()));
    }
}

fn shell_tile((name, command): &(String, String)) -> Tile<'static> {
    Tile::shell('\u{f489}', name, tr("Shell locale"), command)
}

/// Gli agenti installati qui: si aprono già in grado di usare le altre schede del loro gruppo.
fn agents_here() -> &'static Agents {
    if duck::PHONE { &[] } else { agents::found() }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn look(p: &Palette) -> Look<'_> {
        Look { p, words: vec![], live: BTreeSet::new(), still: true }
    }

    #[test]
    fn start_grid_keeps_rows_and_sections_aligned() {
        let ctx = egui::Context::default();
        let app = crate::app::tests::empty_app(&ctx);
        let p = duck::palette(true);
        let tile = |name: &str, note: &str| Tile { icon: Cow::Borrowed(""), sign: '+', name: name.into(), note: note.into(), opens: Opens::Group(name.into()), first: false };
        for width in [390.0, 1300.0] {
            let input = egui::RawInput { screen_rect: Some(Rect::from_min_size(egui::Pos2::ZERO, vec2(width, 800.0))), ..Default::default() };
            let mut lines = vec![];
            let mut out = ctx.run_ui(input, |ui| {
                ui.spacing_mut().item_spacing = vec2(GAP, 0.0);
                let top = ui.next_widget_position().y;
                ui.set_width(width - 2.0 * side(width));
                let mut pick = Pick::default();
                for (i, head) in [Head::Here, Head::Group { tile: tile("B", "2"), whole: true, named: false, folded: false }].into_iter().enumerate() {
                    app.shelf(ui, &Section { head, tiles: vec![tile("1", "SSH"), tile("2", "host\nSSH")] }, i > 0, &look(&p), &mut pick);
                }
                let rows: Vec<Rect> = pick.zones.iter().map(|z| z.1).collect();
                let [a, b, c, d, group] = rows[..] else { panic!("{rows:?}") };
                assert!([a, b, c, d].iter().all(|r| r.height() == 80.0), "una fila ha un'altezza sola");
                assert!(side(width) >= 24.0 && width - 2.0 * side(width) <= 700.0);
                assert_eq!(a.top() - top, 32.0 + 16.0 + 8.0);
                assert_eq!(c.top() - b.bottom(), 32.0 + TITLE + 8.0);
                // «Apri tutte» è l'unico tasto fra le due file, a destra.
                let keys: Vec<Rect> = ui.ctx().viewport(|v| v.this_pass.widgets.get_layer(ui.layer_id()).filter(|w| w.sense == Sense::click() && w.rect.width() < 200.0 && w.rect.top() >= b.bottom() && w.rect.bottom() <= c.top()).map(|w| w.rect).collect());
                let [key] = keys[..] else { panic!("{keys:?}") };
                assert_eq!((key.top() - b.bottom(), c.top() - key.bottom()), (32.0, 8.0), "il tasto del gruppo non tocca le tessere");
                assert_eq!(a.left(), c.left());
                assert!(group.top() < c.top() && group.contains_rect(c) && group.contains_rect(d) && !group.intersects(b));
                if width < 400.0 {
                    assert_eq!(b.top() - a.bottom(), 8.0);
                } else {
                    assert_eq!(b.left() - a.right(), 8.0);
                }
                lines = vec![(a.top() + b.bottom()) / 2.0, b.bottom() + 16.0];
            });
            // Un filo solo, largo quanto la pagina, a metà fra i due pezzi: sopra al primo non c'è niente da dividere.
            let wide = width - 2.0 * side(width);
            let found: Vec<f32> = out.shapes.iter().filter_map(|c| match &c.shape {
                egui::Shape::LineSegment { points: [a, b], .. } if a.y == b.y && (b.x - a.x - wide).abs() < 1.0 => Some(a.y),
                _ => None,
            }).collect();
            assert!(matches!(found[..], [y] if (y - lines[1]).abs() <= 1.0), "{found:?} {lines:?}");
            out.textures_delta.clear();
        }
    }

    /// Una pagina con una cassaforte aperta e queste connessioni, in ordine di nome come le tiene lei.
    fn page(ctx: &egui::Context, name: &str, list: &[(&str, &str)]) -> (App, std::path::PathBuf) {
        let dir = std::env::temp_dir().join(format!("duck-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let mut app = crate::app::tests::empty_app(ctx);
        let mut v = crate::vault::Vault::create(&dir, "a").unwrap();
        v.data.profiles = list.iter().map(|(name, group)| Profile { name: (*name).into(), group: (*group).into(), host: format!("{name}.test"), ..Profile::default() }).collect();
        app.safe = Safe::Open(Box::new(v));
        app.push(crate::app::Page::Start);
        (app, dir)
    }

    fn favorites(app: &App) -> Vec<Star> {
        if let Safe::Open(v) = &app.safe { v.data.favorites.clone() } else { panic!() }
    }

    /// Titoli e nomi delle tessere, dall'alto. Gli agenti dipendono da cosa c'è sul computer.
    fn shown(app: &App) -> Vec<(String, Vec<String>)> {
        let name = |h: &Head| match h {
            Head::Favorites => "Preferiti".into(),
            Head::Recent => "Recenti".into(),
            Head::Here => "Qui".into(),
            Head::Agents => "Agenti".into(),
            Head::Address => "@".into(),
            Head::Saved => "Connessioni".into(),
            Head::Loose { folded } => format!("Senza gruppo{}", if *folded { " chiuso" } else { "" }),
            Head::Group { tile, whole, named, folded } => format!("{}{}{}{}{}", tile.name, if *whole { "" } else { " in parte" }, if *named { " cercato" } else { "" }, if tile.first { " ⏎" } else { "" }, if *folded { " chiuso" } else { "" }),
        };
        let goal = app.goal();
        let all = app.sections(&goal, None, app.several(&goal), 3);
        all.iter().map(|s| (name(&s.head), s.tiles.iter().map(|t| format!("{}{}", t.name, if t.first { " ⏎" } else { "" })).collect())).filter(|s: &(String, _)| s.0 != "Agenti").collect()
    }

    #[test]
    fn favorites_then_this_computer_then_one_group_at_a_time() {
        let ctx = egui::Context::default();
        let (mut app, dir) = page(&ctx, "ordine", &[("a1", ""), ("a2", ""), ("db", "archivio"), ("nas", ""), ("web-1", "Prod"), ("web-2", "Prod"), ("zoo", "Zeta")]);
        let here = "Qui";
        let titles = |app: &App| shown(app).into_iter().map(|s| s.0).collect::<Vec<_>>();
        assert_eq!(titles(&app), [here, "archivio", "Prod", "Zeta", "Senza gruppo"], "senza preferiti né recenti non restano titoli vuoti");
        for name in ["web-1", "nas", "❯ Prod"] {
            app.hist.opened(name);
        }
        if let Safe::Open(v) = &mut app.safe {
            v.data.favorites = [(Fav::Saved, "web-1"), (Fav::Group, "Prod"), (Fav::Local, ""), (Fav::Saved, "sparita"), (Fav::Local, "/non/installata"), (Fav::Unknown, "x")].map(|(f, n)| (f, n.to_string())).to_vec();
        }
        assert_eq!(titles(&app), ["Preferiti", "Recenti", here, "archivio", "Prod", "Zeta", "Senza gruppo"]);
        let all = shown(&app);
        assert_eq!(all[0].1, ["web-1", "Prod", "Console locale"], "nell'ordine in cui si sono messi, e solo ciò che c'è ancora");
        assert_eq!(all[1].1, ["nas"], "un preferito non si ripete fra i recenti");
        assert_eq!((&all[4].1[..], &all[6].1[..]), (&["web-1".to_string(), "web-2".into()][..], &["a1".to_string(), "a2".into(), "nas".into()][..]));
        // Cercando: niente scorciatoie, e «Apri tutte» solo se il gruppo si vede intero.
        let search = |app: &mut App, text: &str| {
            app.quick = text.into();
            shown(app).into_iter().map(|s| (s.0, s.1.join(" "))).collect::<Vec<_>>()
        };
        let of = |head: &str, tiles: &str| (head.to_string(), tiles.to_string());
        assert_eq!(search(&mut app, "web"), [of("Prod", "web-1 web-2")]);
        // Un gruppo chiuso mostra solo il titolo, ma cercando le sue connessioni ci sono.
        app.act(&ctx, Deed::Fold("Prod".into()));
        app.act(&ctx, Deed::Fold(String::new()));
        assert_eq!(search(&mut app, "web"), [of("Prod", "web-1 web-2")]);
        app.quick.clear();
        assert!(titles(&app).ends_with(&["Prod chiuso".into(), "Zeta".into(), "Senza gruppo chiuso".into()]), "{:?}", titles(&app));
        app.act(&ctx, Deed::Fold("Prod".into()));
        app.act(&ctx, Deed::Fold(String::new()));
        assert_eq!(search(&mut app, "web-1"), [of("Prod in parte", "web-1 ⏎")]);
        assert_eq!(search(&mut app, "prod"), [of("Prod cercato ⏎", "web-1 web-2")]);
        // Un gruppo di una sola connessione è quella.
        assert_eq!(search(&mut app, "zeta"), [of("Zeta cercato", "zoo ⏎")]);
        app.quick.clear();
        app.safe = Safe::Locked;
        assert_eq!(titles(&app), [here], "a cassaforte chiusa niente nomi");
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn a_favorite_follows_its_connection() {
        let ctx = egui::Context::default();
        let (mut app, dir) = page(&ctx, "segue", &[("nas", "casa"), ("web", "casa")]);
        for s in [(Fav::Saved, "web"), (Fav::Group, "casa"), (Fav::Saved, "nas")] {
            app.act(&ctx, Deed::Star((s.0, s.1.into())));
        }
        let q = app.profiles().into_iter().find(|q| q.name == "web").unwrap();
        app.save_profile(Profile { name: "sito".into(), ..q }, Some("web".into()));
        assert_eq!(shown(&app)[0].1, ["sito", "casa", "nas"]);
        // Spenta non si vede, ma torna al suo posto riaccendendola.
        let off = |app: &mut App, off| app.amend(|v| v.profiles.iter_mut().filter(|q| q.name == "sito").for_each(|q| q.off = off));
        off(&mut app, true);
        assert_eq!(shown(&app)[0].1, ["casa", "nas"]);
        off(&mut app, false);
        app.delete_profile("nas");
        app.delete_group("casa");
        assert_eq!(favorites(&app), [(Fav::Saved, "sito".to_string())]);
        std::fs::remove_dir_all(dir).unwrap();
    }

    /// La pagina disegnata davvero, un fotogramma alla volta. Torna quante forme ha dipinto.
    fn drive(ctx: &egui::Context, size: Vec2) -> impl FnMut(&mut App, Vec<egui::Event>) -> usize {
        let (ctx, mut time) = (ctx.clone(), 0.0);
        move |app, events| {
            time += 0.1;
            let p = duck::palette(true);
            let input = egui::RawInput { time: Some(time), events, max_texture_side: Some(8192), screen_rect: Some(Rect::from_min_size(egui::Pos2::ZERO, size)), ..Default::default() };
            let show = |ui: &mut Ui| {
                egui::CentralPanel::default().show(ui, |ui| {
                    let i = app.active;
                    if matches!(app.tabs[i].page, Page::Start) {
                        app.start_page(ui, &p, i);
                    }
                });
                app.fills(Rect::from_min_size(egui::Pos2::ZERO, size));
                app.drag_step(ui.ctx(), &p);
            };
            let mut out = ctx.run_ui(input, show);
            out.textures_delta.clear();
            out.shapes.len()
        }
    }

    fn button(at: egui::Pos2, pressed: bool) -> Vec<egui::Event> {
        vec![egui::Event::PointerButton { pos: at, button: egui::PointerButton::Primary, pressed, modifiers: egui::Modifiers::NONE }]
    }

    /// Dove sta la stella della prima tessera di un gruppo.
    #[cfg(not(any(handheld, feature = "phone")))]
    fn star_of(app: &App, group: &str) -> egui::Pos2 {
        let r = app.zones.tiles.iter().rfind(|z| z.0 == group).unwrap().1.shrink(GAP);
        r.left_top() + vec2(columns(r.width()).1 - 19.0, TITLE + GAP + 20.0)
    }

    /// La stella si preme sulla tessera: la mette fra i preferiti, non la apre e non tocca la ricerca.
    #[cfg(not(any(handheld, feature = "phone")))]
    #[test]
    fn the_star_does_not_open_the_connection() {
        use eframe::egui::Event;
        let ctx = egui::Context::default();
        let (mut app, dir) = page(&ctx, "stella", &[("web-1", "prod"), ("web-2", "prod")]);
        app.quick = "web".into();
        let mut frame = drive(&ctx, vec2(1000.0, 700.0));
        frame(&mut app, vec![]);
        frame(&mut app, vec![]);
        let star = star_of(&app, "prod");
        for on in [true, false] {
            frame(&mut app, vec![Event::PointerMoved(star)]);
            frame(&mut app, vec![]);
            for pressed in [true, false] {
                frame(&mut app, button(star, pressed));
            }
            // Un secondo clic subito dopo sarebbe un doppio clic, che non conta.
            (0..8).for_each(|_| drop(frame(&mut app, vec![])));
            assert_eq!(favorites(&app), if on { vec![(Fav::Saved, "web-1".to_string())] } else { vec![] });
        }
        for pressed in [true, false, true, false] {
            frame(&mut app, button(star, pressed));
        }
        assert_eq!(favorites(&app), [(Fav::Saved, "web-1".to_string())], "un doppio clic la mette e basta");
        assert_eq!((app.tabs.len(), app.quick.as_str()), (1, "web"));
        std::fs::remove_dir_all(dir).unwrap();
    }

    /// Il primo preferito fa scendere la pagina: il clic dopo, a mouse fermo, non deve aprire la macchina che
    /// è arrivata sotto al puntatore. Se i preferiti sono fuori vista, la pagina non si muove proprio.
    #[cfg(not(any(handheld, feature = "phone")))]
    #[test]
    fn a_star_never_moves_another_machine_under_the_pointer() {
        use eframe::egui::{Event, Modifiers, MouseWheelUnit, TouchPhase};
        let names: Vec<(String, String)> = (0..40).map(|n| (format!("host-{n:02}"), format!("gruppo {:02}", n / 2))).collect();
        let list: Vec<(&str, &str)> = names.iter().map(|(a, b)| (a.as_str(), b.as_str())).collect();
        for scrolled in [false, true] {
            let ctx = egui::Context::default();
            let (mut app, dir) = page(&ctx, &format!("ferma-{scrolled}"), &list);
            let mut frame = drive(&ctx, vec2(1000.0, 700.0));
            (0..3).for_each(|_| drop(frame(&mut app, vec![])));
            if scrolled {
                frame(&mut app, vec![Event::PointerMoved(pos2(500.0, 400.0))]);
                frame(&mut app, vec![Event::MouseWheel { unit: MouseWheelUnit::Point, delta: vec2(0.0, -900.0), phase: TouchPhase::Move, modifiers: Modifiers::NONE, source: egui::MouseWheelSource::Unknown }]);
                (0..20).for_each(|_| drop(frame(&mut app, vec![])));
            }
            let group = app.zones.tiles.iter().find(|z| z.1.top() > 300.0 && z.1.bottom() < 690.0).unwrap().0.clone();
            let (star, was) = (star_of(&app, &group), app.zones.tiles.iter().find(|z| z.0 == group).unwrap().1);
            frame(&mut app, vec![Event::PointerMoved(star)]);
            frame(&mut app, vec![]);
            for pressed in [true, false] {
                frame(&mut app, button(star, pressed));
            }
            frame(&mut app, vec![]);
            assert_eq!(favorites(&app).len(), 1);
            let now = app.zones.tiles.iter().find(|z| z.0 == group).unwrap().1;
            if scrolled {
                assert!((now.top() - was.top()).abs() < 1.0, "fuori vista non si muove niente: {was:?} {now:?}");
            } else {
                assert!(now.top() - was.top() > 100.0, "in vista ci scivola: {was:?} {now:?}");
                // Subito dopo, sulla tessera che è arrivata qui.
                let at = star - vec2(60.0, 0.0);
                for pressed in [true, false] {
                    frame(&mut app, button(at, pressed));
                }
                assert_eq!((app.tabs.len(), favorites(&app).len()), (1, 1), "quel clic non era per lei");
            }
            std::fs::remove_dir_all(dir).unwrap();
        }
    }

    /// Si trascina fra i preferiti, in cima se non ce n'è, e da un posto all'altro.
    #[cfg(not(any(handheld, feature = "phone")))]
    #[test]
    fn favorites_are_dragged_into_place() {
        use eframe::egui::Event;
        let ctx = egui::Context::default();
        let (mut app, dir) = page(&ctx, "posto", &[("a", "uno"), ("b", "uno"), ("c", "due"), ("d", "due")]);
        let mut frame = drive(&ctx, vec2(1300.0, 900.0));
        (0..3).for_each(|_| drop(frame(&mut app, vec![])));
        let mut carry = |app: &mut App, from: egui::Pos2, to: &dyn Fn(&App) -> egui::Pos2| {
            frame(app, vec![Event::PointerMoved(from)]);
            frame(app, button(from, true));
            frame(app, vec![Event::PointerMoved(from + vec2(0.0, -30.0))]);
            (0..6).for_each(|_| drop(frame(app, vec![])));
            let at = to(app);
            frame(app, vec![Event::PointerMoved(at)]);
            (0..3).for_each(|_| drop(frame(app, vec![])));
            frame(app, button(at, false));
            (0..6).for_each(|_| drop(frame(app, vec![])));
        };
        let names = |app: &App| favorites(app).into_iter().map(|f| f.1).collect::<Vec<_>>().join(" ");
        let strip = |app: &App| app.zones.top.unwrap().center();
        let tile = |app: &App, group: &str| star_of(app, group) + vec2(-80.0, 20.0);
        let from = tile(&app, "uno");
        carry(&mut app, from, &strip);
        assert_eq!(names(&app), "a", "senza preferiti c'è la striscia in cima");
        let beside = |k: usize, side: f32| move |app: &App| { let r = app.zones.stars[k].1; r.center() + vec2(r.width() * side, 0.0) };
        let from = tile(&app, "due");
        carry(&mut app, from, &beside(0, -0.4));
        assert_eq!(names(&app), "c a", "prima di quello indicato");
        // Il titolo di un gruppo porta il gruppo intero.
        let title = app.zones.tiles.iter().rfind(|z| z.0 == "due").unwrap().1.left_top() + vec2(60.0, GAP + 12.0);
        carry(&mut app, title, &beside(1, 0.4));
        assert_eq!(names(&app), "c a due");
        // Cambiare posto; lasciato dov'era non cambia niente.
        let first = app.zones.stars[0].1.center();
        carry(&mut app, first, &beside(1, 0.4));
        assert_eq!(names(&app), "a c due");
        let first = app.zones.stars[0].1.center();
        carry(&mut app, first, &beside(0, 0.3));
        assert_eq!(names(&app), "a c due");
        assert_eq!(app.tabs.len(), 1, "niente si è aperto");
        // Nel mezzo di un gruppo preferito, invece, ci si apre dentro come prima.
        let middle = app.zones.stars[2].1.center();
        assert!(app.slot(middle, &Thing::Saved("a".into())).is_none());
        assert!(app.slot(middle, &Thing::Team("due".into())).is_some_and(|s| s.same));
        // Un indirizzo non salvato non può starci.
        assert!(app.slot(app.zones.stars[0].1.center(), &Thing::New(Box::new(Profile { host: "x".into(), ..Profile::default() }))).is_none());
        std::fs::remove_dir_all(dir).unwrap();
    }

    /// Premere il titolo chiude il gruppo, e da tastiera si arriva a ogni voce del menu.
    #[cfg(not(any(handheld, feature = "phone")))]
    #[test]
    fn groups_fold_and_the_menu_opens_from_the_keyboard() {
        use eframe::egui::{Event, Modifiers};
        let ctx = egui::Context::default();
        let (mut app, dir) = page(&ctx, "tastiera", &[("a", "uno"), ("b", "uno"), ("c", "")]);
        let mut frame = drive(&ctx, vec2(1300.0, 900.0));
        (0..3).for_each(|_| drop(frame(&mut app, vec![])));
        let zone = |app: &App| app.zones.tiles.iter().find(|z| z.0 == "uno").unwrap().1;
        let (open, title) = (zone(&app).height(), zone(&app).left_top() + vec2(60.0, GAP + 12.0));
        for folded in [true, false] {
            frame(&mut app, vec![Event::PointerMoved(title)]);
            for pressed in [true, false] {
                frame(&mut app, button(title, pressed));
            }
            (0..6).for_each(|_| drop(frame(&mut app, vec![])));
            assert_eq!(zone(&app).height() < open, folded);
        }
        let key = |key, pressed| vec![Event::Key { key, physical_key: None, pressed, repeat: false, modifiers: Modifiers::NONE }];
        let mut press = |app: &mut App, k| {
            frame(app, key(k, true));
            frame(app, key(k, false));
            (0..4).for_each(|_| drop(frame(app, vec![])));
        };
        // Due volte giù dalla ricerca: il titolo di «Su questo computer» non si ferma, la console sì.
        app.grab = true;
        press(&mut app, Key::F35);
        press(&mut app, Key::ArrowDown);
        assert!(!egui::Popup::is_any_open(&ctx));
        press(&mut app, Key::Menu);
        assert!(egui::Popup::is_any_open(&ctx), "il tasto Menu apre il menu della tessera a fuoco");
        // Apri, poi la stella.
        press(&mut app, Key::ArrowDown);
        press(&mut app, Key::Enter);
        assert_eq!(favorites(&app), [(Fav::Local, String::new())]);
        assert_eq!(app.tabs.len(), 1);
        std::fs::remove_dir_all(dir).unwrap();
    }

    /// Con centinaia di connessioni si dipinge solo ciò che si vede.
    #[test]
    fn only_what_is_visible_is_painted() {
        let paint = |n: usize| {
            let ctx = egui::Context::default();
            let names: Vec<String> = (0..n).map(|i| format!("host-{i:04}")).collect();
            let (mut app, dir) = page(&ctx, &format!("tante-{n}"), &names.iter().map(|n| (n.as_str(), "prod")).collect::<Vec<_>>());
            let mut frame = drive(&ctx, vec2(1300.0, 900.0));
            (0..3).for_each(|_| drop(frame(&mut app, vec![])));
            let shapes = frame(&mut app, vec![]);
            std::fs::remove_dir_all(dir).unwrap();
            shapes
        };
        let (some, many) = (paint(60), paint(600));
        assert!(many <= some + 10, "{some} con 60, {many} con 600");
    }

    /// Sul telefono la pagina è quasi tutta tessere: se una tenesse per sé il dito, non scorrerebbe.
    #[cfg(feature = "phone")]
    #[test]
    fn a_finger_on_a_tile_scrolls_the_page() {
        use eframe::egui::{Event, Modifiers, PointerButton, Pos2, RawInput, TouchDeviceId, TouchId, TouchPhase, pos2};
        let ctx = egui::Context::default();
        let names: Vec<String> = (0..12).map(|n| format!("host-{n:02}")).collect();
        let (mut app, dir) = page(&ctx, "dito", &names.iter().map(|n| (n.as_str(), "prod")).collect::<Vec<_>>());
        let p = duck::palette(true);
        let mut time = 0.0;
        let mut frame = |app: &mut App, events: Vec<Event>| {
            time += 0.05;
            let input = RawInput { time: Some(time), events, screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(390.0, 800.0))), ..Default::default() };
            let show = |ui: &mut Ui| drop(egui::CentralPanel::default().show(ui, |ui| app.start_page(ui, &p, app.active)));
            ctx.run_ui(input, show).textures_delta.clear();
        };
        // Come li manda il telefono: il tocco, e il puntatore che lo segue.
        let touch = |phase, y| Event::Touch { device_id: TouchDeviceId(0), id: TouchId(1), phase, pos: pos2(200.0, y), force: None };
        let press = |y, pressed| Event::PointerButton { pos: pos2(200.0, y), button: PointerButton::Primary, pressed, modifiers: Modifiers::NONE };
        // Il primo tocco dice a egui che lo schermo si tocca.
        frame(&mut app, vec![touch(TouchPhase::Start, 790.0)]);
        frame(&mut app, vec![touch(TouchPhase::End, 790.0)]);
        (0..3).for_each(|_| frame(&mut app, vec![]));
        let top = |app: &App| app.zones.tiles.iter().find(|z| z.0 == "prod").unwrap().1.top();
        let was = top(&app);
        frame(&mut app, vec![touch(TouchPhase::Start, 600.0), Event::PointerMoved(pos2(200.0, 600.0)), press(600.0, true)]);
        for y in [560.0, 520.0, 480.0, 440.0] {
            frame(&mut app, vec![touch(TouchPhase::Move, y), Event::PointerMoved(pos2(200.0, y))]);
        }
        frame(&mut app, vec![touch(TouchPhase::End, 440.0), press(440.0, false), Event::PointerGone]);
        frame(&mut app, vec![]);
        assert!(was - top(&app) > 100.0, "da {was} a {}", top(&app));
        assert!(app.tabs.len() == 1 && matches!(app.tabs[0].page, crate::app::Page::Start), "scorrere non apre niente");
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn inventory_tile_identifies_endpoint_and_scope() {
        let q = Profile { name: "Web".into(), group: "Roma".into(), user: "ops".into(), host: "::1".into(), port: 2222, environment: "Prod".into(), ..Profile::default() };
        assert!(place(&q, true).contains("ops@[::1]:2222"));
        assert!(place(&q, true).contains("Roma") && !place(&q, false).contains("Roma"));
        assert!(q.inventory_label().contains("Prod"));
    }

    #[test]
    fn inventory_filters_are_exact_and_intersect() {
        let mut p = Profile { name: "Web".into(), group: "Sistemi".into(), tags: vec!["Roma".into(), "edge".into()], environment: "Prod".into(), ..Profile::default() };
        assert!(near(&p, "#roma #edge env:prod web"));
        assert!(!near(&p, "#rom"));
        assert!(!near(&p, "env:pro"));
        assert!(!near(&p, "#"));
        assert!(!near(&p, "env:"));
        assert!(near(&p, "sistemi"));
        p.tags.clear();
        assert!(!near(&p, "#roma"));
    }

    /// Con molti risultati, in più file, il secondo Invio apre proprio il primo.
    #[cfg(not(any(handheld, feature = "phone")))]
    #[test]
    fn the_second_enter_opens_the_first_result() {
        use eframe::egui::{Event, Modifiers, Pos2, RawInput};
        let dir = std::env::temp_dir().join(format!("duck-primo-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let mut wrong = vec![];
        for (n, salt) in [3usize, 6, 9].into_iter().flat_map(|n| (0..8).map(move |salt| (n, salt))) {
            let ctx = egui::Context::default();
            let mut app = crate::app::tests::empty_app(&ctx);
            let mut v = crate::vault::Vault::create(&dir.join(format!("{n}-{salt}")), "a").unwrap();
            v.data.profiles = (0..n).map(|i| Profile { name: format!("prod-{i}"), host: format!("10.0.0.{i}"), ..Profile::default() }).collect();
            app.safe = Safe::Open(Box::new(v));
            app.push(crate::app::Page::Start);
            app.quick = "prod".into();
            let p = duck::palette(true);
            let mut time = 0.0;
            let mut seen = None;
            for step in 0..12 {
                time += 0.1;
                let enter = |pressed| Event::Key { key: Key::Enter, physical_key: None, pressed, repeat: false, modifiers: Modifiers::NONE };
                let events = match step {
                    3 | 6 => vec![enter(true)],
                    4 | 7 => vec![enter(false)],
                    _ => vec![],
                };
                let input = RawInput { time: Some(time), events, screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(1000.0, 700.0))), ..Default::default() };
                let mut out = ctx.run_ui(input, |ui| {
                    egui::CentralPanel::default().show(ui, |ui| {
                        let i = app.active;
                        if matches!(app.tabs[i].page, crate::app::Page::Start) {
                            // A parità di distanza egui sceglie secondo gli id: se ne provano diversi.
                            ui.push_id(salt, |ui| app.start_page(ui, &p, i));
                        }
                    });
                });
                out.textures_delta.clear();
                seen = app.tabs.iter().find_map(|t| if let crate::app::Page::Term(t) = &t.page { Some(t.s.profile.name.clone()) } else { None });
                assert!(step > 5 || seen.is_none(), "un Invio solo non apre niente");
            }
            if seen.as_deref() != Some("prod-0") {
                wrong.push((n, salt, seen));
            }
        }
        assert!(wrong.is_empty(), "{wrong:?}");
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn enter_opens_only_what_is_certain() {
        let host = |name: &str, host: &str| Profile { name: name.into(), host: host.into(), ..Profile::default() };
        let mut all = vec![host("prod-db", "10.0.0.1"), host("prod-web", "10.0.0.2"), host("mail", "mail.example.com.backup")];
        let shells = [("bash".to_string(), "/bin/bash".to_string())];
        let agents = [("claude", "Claude Code", ""), ("codex", "Codex", "")];
        let go = |typed: &str, all: &[Profile]| pick(typed, false, all, &shells, &agents, |_| true);
        let saved = |n: &str| Some(Goal::Saved(n.into()));
        assert!(go("prod", &all).is_none(), "due che somigliano");
        assert!(go("prod-w", &all) == saved("prod-web"));
        assert!(go("10.0.0.1", &all) == saved("prod-db"));
        // Un indirizzo nuovo non apre quello salvato che gli somiglia.
        assert!(go("mail.example.com", &all).is_none());
        assert!(go("mail", &all) == saved("mail"));
        assert!(matches!(go("nuova.example.com", &all), Some(Goal::Address(q)) if q.host == "nuova.example.com"));
        assert!(matches!(go("root@prod", &all), Some(Goal::Address(q)) if q.host == "prod" && q.user == "root"));
        assert!(go("bash", &all) == Some(Goal::Shell(String::new())));
        // Un agente che si vede non è una macchina da cercare in rete.
        assert!(go("claude", &all) == Some(Goal::Agent("claude")));
        assert!(go("codex", &all) == Some(Goal::Agent("codex")) && go("claude c", &all) == Some(Goal::Agent("claude")));
        assert!(go("cod", &all).is_none(), "anche Claude Code ha «cod» nel nome");
        // Il nome intero vince anche se altri lo contengono.
        all.push(host("prod", "10.0.0.3"));
        assert!(go("prod", &all) == saved("prod"));
        all.push(host("prod-root", "10.0.0.1"));
        assert!(go("10.0.0.1", &all).is_none(), "due connessioni alla stessa macchina");
        assert!(go("#roma", &all).is_none());
    }

    /// Ciò che si legge su una tessera si trova; e scritta per intero, è quella salvata.
    #[test]
    fn what_a_tile_says_can_be_searched() {
        let q = Profile { name: "media".into(), user: "pi".into(), host: "10.0.0.5".into(), port: 2222, group: "casa".into(), ..Profile::default() };
        for text in ["pi", "2222", "pi@10.0", "pi@10.0.0.5:2222", "ssh", "casa 2222"] {
            assert!(near(&q, text), "{text}");
        }
        assert!(!near(&q, "telnet"));
        let all = [q];
        let go = |typed: &str| pick(typed, false, &all, &[], &[], |_| true);
        assert!(go("pi") == Some(Goal::Saved("media".into())), "non una macchina che si chiama pi");
        assert!(go("pi@10.0.0.5:2222") == Some(Goal::Saved("media".into())));
        assert!(matches!(go("pi@10.0.0.5"), Some(Goal::Address(q)) if q.port == 22), "un'altra porta è un'altra macchina");
        assert!(matches!(go("root@10.0.0.5:2222"), Some(Goal::Address(q)) if q.user == "root"));
    }

    /// Cercando viene prima chi comincia così, poi chi ha una parola che comincia così, poi un gruppo.
    #[test]
    fn the_best_match_comes_first() {
        let ctx = egui::Context::default();
        let (mut app, dir) = page(&ctx, "migliore", &[("my-web", "Alfa"), ("backup", "Beta"), ("web-2", "Gamma"), ("xweb", "Gamma"), ("z1", "Web farm"), ("z2", "Web farm")]);
        app.quick = "web".into();
        let found: Vec<String> = shown(&app).into_iter().map(|s| format!("{}: {}", s.0, s.1.join(" "))).collect();
        assert_eq!(found, ["Gamma: web-2 xweb", "Web farm cercato: z1 z2", "Alfa: my-web"]);
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn a_whole_address_is_not_a_search() {
        assert!(["10.0.0.1", "root@web", "web:2222"].iter().all(|s| whole(s)));
        assert!(!["web", "10.0.0", "bash"].iter().any(|s| whole(s)));
    }
}