//! La pagina dietro al `+`: le aperture rapide. A cassaforte chiusa, la papera e la password; le
//! shell di questo computer si aprono comunque.

use eframe::egui::{self, Align, FontId, Id, Key, Layout, Margin, Rect, RichText, ScrollArea, Sense, Stroke, StrokeKind, TextEdit, Ui, Vec2, vec2};

use super::panes::{self, Thing};
use super::teams::count;
use super::{App, Deed, Safe};
use crate::agents;
use crate::duck::{self, Palette};
use crate::glyphs;
use crate::lang::tr;
use crate::model::{Kind, Profile};
use crate::motion;
use crate::session::local;
use crate::tf;
use crate::vault::{Fav, Star};

/// Una cosa da aprire con un clic: l'icona, o un segno se non ne ha, il nome e cos'è.
struct Tile {
    icon: String,
    sign: char,
    name: String,
    note: String,
    opens: Opens,
    /// Quella che apre Invio.
    first: bool,
}

/// Cosa c'è dietro a una tessera.
enum Opens {
    Saved(Box<Profile>),
    Group(String),
    /// Una shell, un agente o un indirizzo: non è fra le connessioni salvate.
    New(Box<Profile>),
}

/// Un pezzo della pagina: il titolo e le sue tessere.
struct Section {
    head: Head,
    tiles: Vec<Tile>,
}

enum Head {
    Text(&'static str),
    /// Un indirizzo ancora da salvare.
    Address,
    Group {
        tile: Tile,
        /// Le sue connessioni ci sono tutte: cercando può essercene solo una parte.
        whole: bool,
        /// Si cercava proprio lui.
        named: bool,
    },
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
}

/// Cosa apre Invio con ciò che si è scritto.
#[derive(PartialEq)]
enum Goal {
    Address(Box<Profile>),
    Saved(String),
    Group(String),
    /// Vuoto: la console locale.
    Shell(String),
}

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

/// Il margine ai due lati: la colonna sta al centro, larga 700.
fn side(room: f32) -> f32 {
    ((room - 700.0) / 2.0).floor().max(SIDE)
}

/// Con meno connessioni di così si vedono tutte: le recenti sarebbero un doppione.
const MANY: usize = 7;

impl Tile {
    /// In mezzo alle altre del suo gruppo, il nome del gruppo è già nel titolo.
    fn saved(q: &Profile, group: bool) -> Self {
        Self { icon: q.icon.clone(), sign: '\u{f0c1}', name: q.inventory_label(), note: place(q, group), opens: Opens::Saved(Box::new(q.clone())), first: false }
    }

    fn shell(sign: char, name: &str, note: &str, command: &str) -> Self {
        let q = Profile { command: command.into(), ..Profile::of(Kind::Local) };
        Self { icon: String::new(), sign, name: name.into(), note: note.into(), opens: Opens::New(Box::new(q)), first: false }
    }

    fn agent(&(program, name, icon): &(&str, &str, &str)) -> Self {
        let q = Profile { name: name.into(), icon: icon.into(), command: format!("{}{program}", agents::SCHEME), ..Profile::of(Kind::Local) };
        Self { icon: icon.into(), sign: '\u{f120}', name: name.into(), note: tr("Usa le schede del suo gruppo").into(), opens: Opens::New(Box::new(q)), first: false }
    }

    /// Come sta fra i preferiti. Un indirizzo scritto a mano non ci va: prima si salva.
    fn star(&self) -> Option<Star> {
        match &self.opens {
            Opens::Saved(q) => Some((Fav::Saved, q.name.clone())),
            Opens::Group(g) => Some((Fav::Group, g.clone())),
            Opens::New(q) => (q.kind == Kind::Local).then(|| (Fav::Local, q.command.clone())),
        }
    }

    fn deed(&self) -> Deed {
        match &self.opens {
            Opens::Saved(q) | Opens::New(q) => Deed::Open((**q).clone()),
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

    /// Alta quanto serve a ciò che c'è scritto.
    fn tall(&self) -> f32 {
        if self.note.lines().count() > 1 { 80.0 } else { 64.0 }
    }

    /// Torna anche se si è premuta la stella. `star`: se è fra i preferiti; niente se non ci può stare.
    fn show(&self, ui: &mut Ui, p: &Palette, size: Vec2, star: Option<bool>) -> (egui::Response, bool) {
        // Col dito trascinare la pagina la scorre.
        let (r, resp) = ui.allocate_exact_size(size, if duck::PHONE { Sense::click() } else { Sense::click_and_drag() });
        resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, &self.name));
        claim(ui, &resp);
        if resp.gained_focus() {
            resp.scroll_to_me(None);
        }
        let over = pointed(ui, &resp);
        let hot = over || resp.hovered() || resp.has_focus();
        let line = Stroke::new(1.0_f32, if hot || self.first { p.accent } else { p.separator });
        ui.painter().rect(r, duck::PANEL, if hot { p.bg_hover } else { p.bg_field_alt.gamma_multiply(duck::cover()) }, line, StrokeKind::Inside);
        let at = Rect::from_center_size(r.left_center() + vec2(28.0, 0.0), Vec2::splat(32.0));
        if !glyphs::paint(ui, &self.icon, at) {
            ui.painter().text(at.center(), egui::Align2::CENTER_CENTER, self.sign, FontId::proportional(18.0), p.accent);
        }
        if self.first {
            enter_key(ui, p, r.right_center() - vec2(16.0, 0.0));
        }
        let star = star.filter(|_| over).map(|on| star_mark(ui, p, r.right_top() + vec2(-19.0, 20.0), resp.id, on));
        let width = size.x - TEXT - if self.first { SECTION } else { 12.0 };
        let name_color = if self.first { p.accent_text } else { p.label };
        let mut notes = self.note.lines();
        let (first, second) = (notes.next().unwrap_or_default(), notes.next().unwrap_or_default());
        let name_width = if star.is_some() { width.min(size.x - TEXT - 34.0) } else { width };
        let lines = [(self.name.as_str(), duck::BODY, name_color, 22.0, name_width), (first, duck::NOTE, p.label_2, 42.0, width), (second, duck::NOTE, p.label_2, 59.0, width)];
        // Accanto a una più alta il testo resta nel mezzo.
        let down = (size.y - self.tall()) / 2.0;
        let mut cut = false;
        for (text, size, color, y, width) in lines {
            let line = duck::line(ui, text, size, color, width);
            cut |= line.elided;
            ui.painter().galley(r.min + vec2(TEXT, down + y - line.size().y / 2.0), line, color);
        }
        let resp = resp.on_hover_cursor(egui::CursorIcon::PointingHand);
        match star {
            Some(s) if s.hovered() => (resp, s.clicked()),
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
    let r = ui.interact(Rect::from_center_size(at, Vec2::splat(24.0)), of.with("stella"), Sense::CLICK);
    let say = if on { tr("Togli dai preferiti") } else { tr("Aggiungi ai preferiti") };
    r.widget_info(|| egui::WidgetInfo::selected(egui::Role::Button, true, on, say));
    let tone = if on || r.hovered() { p.accent } else { p.label_2 };
    ui.painter().text(at, egui::Align2::CENTER_CENTER, if on { '\u{eb59}' } else { '\u{ea6a}' }, duck::glyph(15.0), tone);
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

/// Un titoletto: il testo, nello spazio che stacca un pezzo della pagina da quello prima.
fn title(ui: &mut Ui, p: &Palette, text: &str) {
    ui.add_space(SECTION);
    ui.allocate_ui_with_layout(vec2(ui.available_width(), 16.0), Layout::left_to_right(Align::Center), |ui| {
        ui.add(egui::Label::new(RichText::new(text.to_uppercase()).size(duck::NOTE).color(p.label_3)).truncate());
    });
    ui.add_space(GAP);
}

/// Il titolo di un gruppo: l'icona, quante connessioni ci sono sotto e il tasto che le apre tutte.
/// Si prende e si porta altrove come una tessera. Torna anche se si è premuto il tasto, e la stella.
fn group_title(ui: &mut Ui, p: &Palette, t: &Tile, n: usize, whole: bool, named: bool, on: Option<bool>) -> (egui::Response, bool, bool) {
    ui.add_space(SECTION);
    let (r, resp) = ui.allocate_exact_size(vec2(ui.available_width(), TITLE), if duck::PHONE { Sense::CLICK } else { Sense::CLICK | Sense::DRAG });
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Label, true, format!("{}, {}", t.name, count(n))));
    let at = Rect::from_center_size(r.left_center() + vec2(8.0, 0.0), Vec2::splat(16.0));
    if !glyphs::paint(ui, &t.icon, at) {
        ui.painter().text(at.center(), egui::Align2::CENTER_CENTER, t.sign, FontId::proportional(13.0), p.label_3);
    }
    let mut right = r.right();
    let mut open = false;
    if whole {
        let mut side = ui.new_child(egui::UiBuilder::new().max_rect(r).layout(Layout::right_to_left(Align::Center)));
        let b = duck::small(&mut side, tr("Apri tutte"));
        if named {
            claim(ui, &b);
        }
        if b.gained_focus() {
            b.scroll_to_me(None);
        }
        right = b.rect.left() - GAP;
        if t.first {
            ui.painter().rect_stroke(b.rect, duck::FIELD, Stroke::new(1.0_f32, p.accent), StrokeKind::Inside);
            enter_key(ui, p, egui::pos2(right - 5.0, r.center().y));
            right -= 16.0;
        }
        open = b.clicked();
    }
    let left = at.right() + GAP;
    let text = duck::line(ui, &format!("{}  {n}", t.name), duck::NOTE, p.label_2, right - left - 28.0);
    let end = left + text.size().x;
    ui.painter().galley(egui::pos2(left, r.center().y - text.size().y / 2.0), text, p.label_2);
    let star = on.filter(|_| pointed(ui, &resp)).is_some_and(|on| star_mark(ui, p, egui::pos2(end + 16.0, r.center().y), resp.id, on).clicked());
    ui.add_space(GAP);
    (resp, open, star)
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

/// Le cose a cui somiglia ciò che si è scritto.
fn alike(needle: &str, all: &[Profile], shells: &[(String, String)], first: impl Fn(&(String, String)) -> bool) -> Vec<Goal> {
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
    out
}

/// Cosa apre Invio: un nome intero, o un indirizzo scritto per intero; altrimenti l'unica cosa che gli
/// somiglia. Se sono di più si sceglie: aprire la macchina sbagliata è peggio di un tasto in più.
fn pick(typed: &str, locked: bool, all: &[Profile], shells: &[(String, String)], first: impl Fn(&(String, String)) -> bool) -> Option<Goal> {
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
    if let Some(q) = on().find(|q| !q.group.is_empty() && same(&q.group)) {
        return Some(Goal::Group(q.group.clone()));
    }
    let mut there = on().filter(|q| same(&q.host));
    if let Some(q) = there.next() {
        // Due connessioni alla stessa macchina, forse con utenti diversi.
        return there.next().is_none().then(|| saved(q));
    }
    let address = Profile::parse_target(typed).map(|q| Goal::Address(Box::new(q)));
    if whole(&needle) {
        return address;
    }
    let mut like = alike(&needle, all, shells, first);
    match like.len() {
        0 => address,
        // `web.example.com` non è «web.example.com.backup»: può essere una macchina nuova.
        1 if !(needle.contains('.') && address.is_some()) => like.pop(),
        _ => None,
    }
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
        ScrollArea::vertical().auto_shrink(false).show(ui, |ui| {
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
                let several = self.several();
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
                for s in &page {
                    self.shelf(ui, p, s, &mut pick);
                }
                if page.is_empty() && !self.locked() && !self.quick.trim().is_empty() {
                    ui.add_space(SECTION);
                    duck::caption(ui, p, tr("Nessun risultato"));
                }
                ui.add_space(SIDE);
            });
        });
        self.zones.tiles = pick.zones;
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
            // Chi mette una stella resta dov'è, con ciò che cercava.
            Some(d @ Deed::Star(_)) => self.act(&ctx, d),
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
            Some(Goal::Saved(n)) => self.profiles().into_iter().find(|q| q.name == n).map(Deed::Open),
            Some(Goal::Group(g)) => Some(Deed::Gather(g)),
            Some(Goal::Shell(command)) => Some(Deed::Open(Profile { command, ..Profile::of(Kind::Local) })),
            None => None,
        };
        if deed.is_none() {
            r.request_focus();
            // Più d'una: la prima si segna, e la apre un altro Invio.
            if self.several() {
                let now = ui.ctx().cumulative_pass_nr();
                ui.data_mut(|d| d.insert_temp(first_tile(), now));
            }
        }
    }

    fn goal(&self) -> Option<Goal> {
        let first = self.first_shell();
        pick(&self.quick, self.locked(), &self.profiles(), local::shells(), |s| first == Some(s))
    }

    /// Ciò che si è scritto somiglia a più cose, o a una sola che però non è detto sia quella.
    fn several(&self) -> bool {
        let needle = self.quick.trim().to_lowercase();
        !needle.is_empty() && !self.locked() && self.goal().is_none() && !inventory_query(&needle) && !alike(&needle, &self.profiles(), local::shells(), |_| false).is_empty()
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
    fn sections(&self, goal: &Option<Goal>, new: Option<Profile>, several: bool, row: usize) -> Vec<Section> {
        let text = |title, tiles| Section { head: Head::Text(title), tiles };
        let needle = if self.locked() { String::new() } else { self.quick.trim().to_lowercase() };
        let here = text(if duck::PHONE { tr("Su questo telefono") } else { tr("Su questo computer") }, self.shell_tiles(&needle, goal));
        let mut out = vec![];
        if self.locked() {
            out.push(here);
        } else {
            let all: Vec<Profile> = self.profiles().into_iter().filter(|q| !q.off).collect();
            let address = new.map(|q| {
                let name = tf!("Connetti a {}", q.title());
                let tile = Tile { icon: String::new(), sign: '\u{f0c1}', name, note: tr("Connessione SSH").into(), opens: Opens::New(Box::new(q)), first: goal.is_some() };
                Section { head: Head::Address, tiles: vec![tile] }
            });
            let (before, after) = if several { (None, address) } else { (address, None) };
            out.extend(before);
            if needle.is_empty() {
                out.push(text(tr("Preferiti"), self.favorite_tiles(&all)));
                out.push(text(tr("Recenti"), self.recent_tiles(&all, row)));
            }
            out.push(here);
            out.push(text(tr("Agenti AI"), agents_here().iter().filter(|a| a.1.to_lowercase().contains(&needle)).map(Tile::agent).collect()));
            out.extend(self.saved_sections(&all, &needle, goal));
            out.extend(after);
        }
        out.retain(|s| !s.tiles.is_empty());
        out
    }

    /// I preferiti di questo computer che ci sono ancora, e accesi.
    fn favorite_tiles(&self, all: &[Profile]) -> Vec<Tile> {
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
    fn recent_tiles(&self, all: &[Profile], row: usize) -> Vec<Tile> {
        let find = |(place, opened): (&str, bool)| {
            if let Some(g) = place.strip_prefix("❯ ") {
                return self.group_tile(g, all);
            }
            // Un indirizzo scritto a mano non è salvato: si ritrova da com'era scritto.
            let typed = || Profile::parse_target(place).filter(|_| opened && place.contains('@'));
            let written = |q: Profile| Tile { name: q.title(), opens: Opens::New(Box::new(q.clone())), ..Tile::saved(&q, true) };
            all.iter().find(|q| q.name == place).map(|q| Tile::saved(q, true)).or_else(|| typed().map(written))
        };
        let starred = |t: &Tile| t.star().is_some_and(|s| self.safe.starred(&s) == Some(true));
        let list: Vec<Tile> = self.hist.recent().into_iter().filter_map(find).filter(|t| !starred(t)).take(row.max(2)).collect();
        if all.len() < MANY && !list.iter().any(|t| matches!(t.opens, Opens::New(_))) { vec![] } else { list }
    }

    /// Un gruppo intero, se ha connessioni accese.
    fn group_tile(&self, g: &str, all: &[Profile]) -> Option<Tile> {
        let n = all.iter().filter(|q| q.group == g).count();
        (n > 0).then(|| Tile { icon: self.group_icon(g), sign: '\u{f009}', name: g.into(), note: count(n), opens: Opens::Group(g.into()), first: false })
    }

    /// Quella che si apre senza sceglierne una.
    fn console_tile(&self) -> Option<Tile> {
        (!cfg!(target_os = "ios")).then(|| Tile::shell('\u{f120}', tr("Console locale"), self.first_shell().map_or("", |s| s.0.as_str()), ""))
    }

    /// La shell scelta nelle impostazioni, poi le altre trovate. Cercando, solo quelle che c'entrano.
    fn shell_tiles(&self, needle: &str, goal: &Option<Goal>) -> Vec<Tile> {
        let first = self.first_shell();
        let wanted = tr("Console locale").to_lowercase().contains(needle) || first.is_some_and(|s| known(s, needle));
        let others = local::shells().iter().filter(|s| Some(*s) != first && known(s, needle)).map(shell_tile);
        let is = |t: &Tile| matches!((goal, &t.opens), (Some(Goal::Shell(x)), Opens::New(q)) if *x == q.command);
        self.console_tile().filter(|_| wanted).into_iter().chain(others).map(|t| Tile { first: is(&t), ..t }).collect()
    }

    /// Le connessioni salvate, un gruppo alla volta; in fondo quelle che non ne hanno uno.
    fn saved_sections(&self, all: &[Profile], needle: &str, goal: &Option<Goal>) -> Vec<Section> {
        let mut list: Vec<&Profile> = all.iter().filter(|q| near(q, needle)).collect();
        list.sort_by_key(|q| (q.group.is_empty(), q.group.to_lowercase(), &q.group));
        let grouped = all.iter().any(|q| !q.group.is_empty());
        let section = |part: &[&Profile]| {
            let g = part[0].group.as_str();
            let tiles = part.iter().map(|q| Tile { first: matches!(goal, Some(Goal::Saved(x)) if *x == q.name), ..Tile::saved(q, false) }).collect();
            let head = match self.group_tile(g, all).filter(|_| !g.is_empty()) {
                Some(t) => Head::Group {
                    tile: Tile { first: matches!(goal, Some(Goal::Group(x)) if x == g), ..t },
                    whole: all.iter().filter(|q| q.group == g).count() == part.len(),
                    named: !needle.is_empty() && g.to_lowercase().contains(needle),
                },
                None => Head::Text(if grouped { tr("Senza gruppo") } else { tr("Connessioni") }),
            };
            Section { head, tiles }
        };
        list.chunk_by(|a, b| a.group == b.group).map(section).collect()
    }

    fn shelf(&self, ui: &mut Ui, p: &Palette, s: &Section, out: &mut Pick) {
        let starred = |t: &Tile| t.star().and_then(|s| self.safe.starred(&s));
        let mut group = None;
        match &s.head {
            Head::Text(text) => title(ui, p, text),
            Head::Address => title(ui, p, tr("Nuovo indirizzo")),
            Head::Group { tile, whole, named } => {
                let (r, open, star) = group_title(ui, p, tile, s.tiles.len(), *whole, *named, starred(tile));
                if open {
                    out.deed = Some(tile.deed());
                }
                self.tile_extras(&r, tile, star, out);
                group = Some((tile.name.clone(), r.rect));
            }
        }
        let wide = columns(ui.available_width()).1;
        // Larga il doppio: a chi ci si collega si deve leggere per intero.
        let wide = if matches!(s.head, Head::Address) { (2.0 * wide + GAP).min(ui.available_width()) } else { wide };
        let tall = s.tiles.iter().map(Tile::tall).fold(0.0, f32::max);
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing = Vec2::splat(GAP);
            for t in &s.tiles {
                let (r, star) = t.show(ui, p, vec2(wide, tall), starred(t));
                if r.clicked() {
                    out.deed = Some(t.deed());
                }
                self.tile_extras(&r, t, star, out);
                let r = if t.star().is_some_and(|s| s.0 == Fav::Local && s.1.starts_with(agents::SCHEME)) { r.on_hover_text(tr("Trascinalo in un gruppo: potrà usare quelle connessioni, finché resta lì.")) } else { r };
                if let Opens::Group(g) = &t.opens {
                    out.zones.push((g.clone(), r.rect.intersect(ui.clip_rect())));
                }
                if let Some((_, all)) = &mut group {
                    *all = all.union(r.rect);
                }
            }
        });
        // Si lascia ovunque nel gruppo, non solo sul titolo. Il suo non accoglie ciò che ne viene.
        let from = |name: &str| s.tiles.iter().any(|t| matches!(&t.opens, Opens::Saved(q) if q.name == name));
        let own = self.drag.as_ref().is_some_and(|d| matches!(&d.thing, Thing::Saved(name) if from(name)));
        out.zones.extend(group.filter(|_| !own).map(|(g, r)| (g, r.expand(GAP).intersect(ui.clip_rect()))));
    }

    /// Ciò che tessere e titoli dei gruppi hanno in comune: la stella, il menu e il trascinamento.
    fn tile_extras(&self, r: &egui::Response, t: &Tile, star: bool, out: &mut Pick) {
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
                return;
            }
            if duck::item(ui, '\u{eb2c}', tr("Apri"), "").clicked() {
                out.deed = Some(t.deed());
            }
            if let Opens::Saved(q) = &t.opens
                && duck::item(ui, '\u{ea73}', tr("Modifica"), "").clicked()
            {
                out.edit = Some((**q).clone());
            }
            if on.is_some_and(|on| duck::star_item(ui, on).clicked()) {
                out.deed = t.star().map(Deed::Star);
            }
            if let Opens::Saved(q) = &t.opens
                && duck::item_danger(ui, '\u{ea81}', tr("Elimina…"), "").clicked()
            {
                out.delete = Some(q.name.clone());
            }
        });
    }
}

fn shell_tile((name, command): &(String, String)) -> Tile {
    Tile::shell('\u{f489}', name, tr("Shell locale"), command)
}

/// Gli agenti installati qui: si aprono già in grado di usare le altre schede del loro gruppo.
fn agents_here() -> &'static [(&'static str, &'static str, &'static str)] {
    if duck::PHONE { &[] } else { agents::found() }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn start_grid_keeps_rows_and_sections_aligned() {
        let ctx = egui::Context::default();
        let app = crate::app::tests::empty_app(&ctx);
        let p = duck::palette(true);
        let tile = |name: &str, note: &str| Tile { icon: String::new(), sign: '+', name: name.into(), note: note.into(), opens: Opens::Group(name.into()), first: false };
        for width in [390.0, 1300.0] {
            let input = egui::RawInput { screen_rect: Some(Rect::from_min_size(egui::Pos2::ZERO, vec2(width, 800.0))), ..Default::default() };
            let mut out = ctx.run_ui(input, |ui| {
                ui.spacing_mut().item_spacing = vec2(GAP, 0.0);
                let top = ui.next_widget_position().y;
                ui.set_width(width - 2.0 * side(width));
                let mut pick = Pick::default();
                for head in [Head::Text("A"), Head::Group { tile: tile("B", "2"), whole: true, named: false }] {
                    app.shelf(ui, &p, &Section { head, tiles: vec![tile("1", "SSH"), tile("2", "host\nSSH")] }, &mut pick);
                }
                let rows: Vec<Rect> = pick.zones.iter().map(|z| z.1).collect();
                let [a, b, c, d, group] = rows[..] else { panic!("{rows:?}") };
                assert!([a, b, c, d].iter().all(|r| r.height() == 80.0), "una fila ha un'altezza sola");
                assert!(side(width) >= 24.0 && width - 2.0 * side(width) <= 700.0);
                assert_eq!(a.top() - top, 32.0 + 16.0 + 8.0);
                assert_eq!(c.top() - b.bottom(), 32.0 + TITLE + 8.0);
                // «Apri tutte» è l'unica cosa che si preme stando fra le due file, a destra.
                let keys: Vec<Rect> = ui.ctx().viewport(|v| v.this_pass.widgets.get_layer(ui.layer_id()).filter(|w| w.sense == Sense::click() && w.rect.top() >= b.bottom() && w.rect.bottom() <= c.top()).map(|w| w.rect).collect());
                let [key] = keys[..] else { panic!("{keys:?}") };
                assert_eq!((key.top() - b.bottom(), c.top() - key.bottom()), (32.0, 8.0), "il tasto del gruppo non tocca le tessere");
                assert_eq!(a.left(), c.left());
                assert!(group.top() < c.top() && group.contains_rect(c) && group.contains_rect(d) && !group.intersects(b));
                if width < 400.0 {
                    assert_eq!(b.top() - a.bottom(), 8.0);
                } else {
                    assert_eq!(b.left() - a.right(), 8.0);
                }
            });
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
            Head::Text(t) => t.to_string(),
            Head::Address => "@".into(),
            Head::Group { tile, whole, named } => format!("{}{}{}{}", tile.name, if *whole { "" } else { " in parte" }, if *named { " cercato" } else { "" }, if tile.first { " ⏎" } else { "" }),
        };
        let all = app.sections(&app.goal(), None, app.several(), 3);
        all.iter().map(|s| (name(&s.head), s.tiles.iter().map(|t| format!("{}{}", t.name, if t.first { " ⏎" } else { "" })).collect())).filter(|s: &(String, _)| s.0 != tr("Agenti AI")).collect()
    }

    #[test]
    fn favorites_then_this_computer_then_one_group_at_a_time() {
        let ctx = egui::Context::default();
        let (mut app, dir) = page(&ctx, "ordine", &[("a1", ""), ("a2", ""), ("db", "archivio"), ("nas", ""), ("web-1", "Prod"), ("web-2", "Prod"), ("zoo", "Zeta")]);
        let here = if duck::PHONE { "Su questo telefono" } else { "Su questo computer" };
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
        assert_eq!(search(&mut app, "web-1"), [of("Prod in parte", "web-1 ⏎")]);
        assert_eq!(search(&mut app, "prod"), [of("Prod cercato ⏎", "web-1 web-2")]);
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

    /// La stella si preme sulla tessera: la mette fra i preferiti, non la apre e non tocca la ricerca.
    #[cfg(not(any(handheld, feature = "phone")))]
    #[test]
    fn the_star_does_not_open_the_connection() {
        use eframe::egui::{Event, Modifiers, PointerButton, Pos2, RawInput};
        let ctx = egui::Context::default();
        let (mut app, dir) = page(&ctx, "stella", &[("web-1", "prod"), ("web-2", "prod")]);
        app.quick = "web".into();
        let p = duck::palette(true);
        let mut time = 0.0;
        let mut frame = |app: &mut App, events: Vec<Event>| {
            time += 0.1;
            let input = RawInput { time: Some(time), events, screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(1000.0, 700.0))), ..Default::default() };
            let show = |ui: &mut Ui| drop(egui::CentralPanel::default().show(ui, |ui| app.start_page(ui, &p, app.active)));
            ctx.run_ui(input, show).textures_delta.clear();
        };
        frame(&mut app, vec![]);
        frame(&mut app, vec![]);
        let group = app.zones.tiles.iter().find(|z| z.0 == "prod").unwrap().1;
        let group = group.shrink(GAP);
        let star = group.left_top() + vec2(columns(group.width()).1 - 19.0, TITLE + GAP + 20.0);
        for on in [true, false] {
            frame(&mut app, vec![Event::PointerMoved(star)]);
            frame(&mut app, vec![]);
            for pressed in [true, false] {
                frame(&mut app, vec![Event::PointerButton { pos: star, button: PointerButton::Primary, pressed, modifiers: Modifiers::NONE }]);
            }
            frame(&mut app, vec![]);
            assert_eq!(favorites(&app), if on { vec![(Fav::Saved, "web-1".to_string())] } else { vec![] });
        }
        assert_eq!((app.tabs.len(), app.quick.as_str()), (1, "web"));
        std::fs::remove_dir_all(dir).unwrap();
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
        let go = |typed: &str, all: &[Profile]| pick(typed, false, all, &shells, |_| true);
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
        // Il nome intero vince anche se altri lo contengono.
        all.push(host("prod", "10.0.0.3"));
        assert!(go("prod", &all) == saved("prod"));
        all.push(host("prod-root", "10.0.0.1"));
        assert!(go("10.0.0.1", &all).is_none(), "due connessioni alla stessa macchina");
        assert!(go("#roma", &all).is_none());
    }

    #[test]
    fn a_whole_address_is_not_a_search() {
        assert!(["10.0.0.1", "root@web", "web:2222"].iter().all(|s| whole(s)));
        assert!(!["web", "10.0.0", "bash"].iter().any(|s| whole(s)));
    }
}