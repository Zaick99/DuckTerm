//! Il posto dell'esplora file accanto al terminale, e tutto ciò che si copia trascinando, dal computer, da una macchina all'altra o su un gruppo intero.

use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use eframe::egui::{
    self, Align2, Context, CursorIcon, FontId, Id, Key, LayerId, Order, Pos2, Rect, Sense, Stroke, StrokeKind, Ui, UiBuilder, Vec2, pos2, vec2,
};

use super::explorer::{Ask, Host};
use super::panes::cut;
use super::{App, Dialog, Page, Tab, Term};
use crate::duck::{self, Palette};
use crate::files::here::native;
use crate::files::{self, Dest, End, Machine, Move, Remote, Spot, join, leaf, parent};
use crate::lang::tr;
use crate::model::{Kind, Profile};
use crate::motion;
use crate::term::Shared;
use crate::tf;

/// Ciò che si sta portando.
#[derive(Clone)]
pub enum Load {
    /// File di questo computer, presi fuori da DuckTerm.
    Here(Vec<PathBuf>),
    /// Percorsi della macchina di quella scheda, che può essere questo computer.
    There(u64, Vec<String>),
}

#[derive(Clone, PartialEq, Debug)]
pub enum Haven {
    /// La cartella in cui sta la shell di quella scheda.
    Shell(u64),
    /// La scheda che lo mostra, la macchina e la cartella.
    Folder(u64, u64, String),
    Group(u64),
    /// Una shell locale: se ne scrive il percorso.
    Type(u64),
    Downloads,
    Desktop,
}

/// Questo computer, quando non è la macchina di una scheda ma si apre accanto a una.
pub const HERE: u64 = u64::MAX;

/// Una cartella che si vede, e in cui si può lasciare qualcosa.
pub struct Perch {
    /// La macchina.
    pub on: u64,
    pub rect: Rect,
    pub path: String,
}

/// Le zone in cui si può lasciare qualcosa, dal fotogramma appena disegnato.
pub type Spots = Vec<Perch>;

/// Ciò che si è copiato o tagliato nell'esplora file.
pub struct Clip {
    load: Load,
    cut: bool,
    /// Finché resta aperto, su Linux, gli altri programmi possono prendere i file da qui.
    #[cfg(not(handheld))]
    board: Option<arboard::Clipboard>,
    /// I file di una macchina, mentre arrivano qui; e poi dove sono.
    stage: Option<crate::opened::Stage>,
    near: Vec<PathBuf>,
}

/// Il tasto che apre il cassetto: una cartella, dello stesso colore della rotellina.
pub fn button(ui: &mut Ui, p: &Palette, on: bool) -> egui::Response {
    let (c, resp) = super::settings::bar_button(ui, p, on, tr("File"));
    folder(ui, p, c, &resp, on, 12.0);
    resp
}

pub(super) fn folder(ui: &Ui, p: &Palette, c: egui::Pos2, resp: &egui::Response, on: bool, width: f32) {
    let k = ui.ctx().animate_bool_with_time(resp.id.with("aperto"), on, 0.25);
    let scale = width / 12.0;
    let s = Stroke::new((1.4 * scale).max(1.1), p.label.lerp_to_gamma(p.accent, k));
    let v = |x: f32, y: f32| c + vec2(x, y) * scale;
    ui.painter().add(egui::Shape::closed_line(vec![v(-6.0, -4.5), v(-1.5, -4.5), v(0.5, -2.5), v(6.0, -2.5), v(6.0, 5.0), v(-6.0, 5.0)], s));
}

/// Un segno su cui premere, grande quanto una riga.
pub(super) fn sign(ui: &mut Ui, p: &Palette, glyph: char, name: &str) -> egui::Response {
    let (r, resp) = ui.allocate_exact_size(vec2(24.0, 22.0), Sense::click());
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, name));
    if resp.hovered() {
        ui.painter().rect_filled(r, duck::CONTROL, p.bg_hover);
    }
    ui.painter().text(r.center(), Align2::CENTER_CENTER, glyph, FontId::proportional(12.0), if resp.hovered() { p.label } else { p.label_2 });
    resp.on_hover_cursor(CursorIcon::PointingHand).on_hover_text(name)
}

// ---- copie in corso ----

/// Una copia, o la stessa su più macchine.
pub struct Strip {
    pub moves: Vec<(String, Arc<Move>)>,
}

/// Ciò che si legge sull'etichetta di quello che si trascina.
#[derive(Clone, PartialEq)]
struct Tag {
    text: String,
    size: Vec2,
    dir: bool,
}

/// Finita bene sparisce da sé; un errore resta finché non lo si chiude.
pub fn keep(m: &Move) -> bool {
    match m.end() {
        Some((End::Done | End::Stopped, _)) => !left(m).is_some_and(|t| t.is_zero()),
        _ => true,
    }
}

/// Quanto resta ancora una copia finita; una in corso o fallita non ha fretta.
fn left(m: &Move) -> Option<Duration> {
    let (life, at) = match m.end()? {
        (End::Done, at) => (5000, at),
        // Se dice perché, si lascia il tempo di leggerlo.
        (End::Stopped, at) => (if crate::term::lock(&m.note).is_empty() { 1200 } else { 6000 }, at),
        (End::Failed(_), _) => return None,
    };
    Some(Duration::from_millis(life).saturating_sub(at.elapsed()))
}

/// Le copie a destra, in alto o (`low`) in basso, sopra al terminale: spostarlo farebbe ridisegnare ciò che ci gira.
/// Torna quelle da dimenticare.
pub fn strips(ui: &mut Ui, p: &Palette, area: Rect, low: bool, all: Vec<Strip>) -> Vec<Arc<Move>> {
    let mut gone = vec![];
    if all.is_empty() {
        return gone;
    }
    // Le finite spariscono a tempo; una fallita resta ferma lì, e non fa ridisegnare niente.
    let ends = || all.iter().flat_map(|s| &s.moves).map(|m| m.1.end().map(|e| e.0));
    if ends().any(|e| e.is_none()) {
        ui.ctx().request_repaint_after(Duration::from_millis(80));
    }
    const FADE: Duration = Duration::from_millis(200);
    let wide = 300.0_f32.min(area.width() - 16.0);
    for (n, s) in all.iter().enumerate() {
        let me = Id::unique(("copia", s.moves[0].1.batch, area.min.x.to_bits(), area.min.y.to_bits()));
        // Entra da destra, se ne va sfumando, e quella sotto prende il suo posto scorrendo.
        let come = motion::slide(ui.ctx(), me.with("entra"), 0.0, 1.0, 0.24, motion::out);
        let stay = s.moves.iter().map(|m| left(&m.1)).try_fold(Duration::ZERO, |a, b| Some(a.max(b?)));
        let go = stay.map_or(1.0, |t| {
            ui.ctx().request_repaint_after(t.saturating_sub(FADE));
            (t.as_secs_f32() / FADE.as_secs_f32()).min(1.0)
        });
        let ui = &mut ui.new_child(UiBuilder::new().id_salt(me));
        ui.set_opacity(come * go);
        let n = motion::slide(ui.ctx(), me.with("posto"), n as f32, n as f32, 0.2, motion::out);
        let y = if low { area.bottom() - 48.0 - 46.0 * n } else { area.top() + 8.0 + 46.0 * n };
        let r = Rect::from_min_size(pos2(area.right() - wide - 8.0 + 24.0 * (1.0 - come), y), vec2(wide, 40.0));
        let ends: Vec<_> = s.moves.iter().map(|m| m.1.end().map(|e| e.0)).collect();
        let bad: Vec<String> = s
            .moves
            .iter()
            .zip(&ends)
            .filter_map(|(m, e)| if let Some(End::Failed(why)) = e { Some(if m.0.is_empty() { why.clone() } else { format!("{}: {why}", m.0) }) } else { None })
            .collect();
        let running = ends.iter().any(Option::is_none);
        let one = &s.moves[0].1;
        let (done, total) = s.moves.iter().map(|m| m.1.bytes()).fold((0, 0), |a, b| (a.0 + b.0, a.1 + b.1));
        let resp = ui.interact(r, me, Sense::click());
        let paint = ui.painter().with_clip_rect(area);
        paint.rect(r, 4, p.solid, Stroke::new(1.0_f32, if bad.is_empty() { p.separator } else { p.red }), StrokeKind::Inside);
        let halted = !running && bad.is_empty() && ends.contains(&Some(End::Stopped));
        let tone = if !bad.is_empty() { p.red } else if running { p.accent } else if halted { p.label_2 } else { p.green };
        let mark = if !bad.is_empty() { '\u{f071}' } else if halted { '\u{f04d}' } else if !running { '\u{f00c}' } else if one.up { '\u{f062}' } else { '\u{f063}' };
        paint.text(r.left_top() + vec2(16.0, 14.0), Align2::CENTER_CENTER, mark, FontId::proportional(12.0), tone);
        let say = if let Some(b) = bad.first() {
            if bad.len() > 1 { format!("{b} (+{})", bad.len() - 1) } else { b.clone() }
        } else if s.moves.iter().any(|m| m.1.halting()) {
            if s.moves.iter().any(|m| m.1.firm()) { tr("Finisco ciò che non si può lasciare a metà…").into() } else { tr("Mi fermo…").into() }
        } else if running {
            let speed: f64 = s.moves.iter().map(|m| if m.1.end().is_none() { m.1.speed() } else { 0.0 }).sum();
            let of = if s.moves.len() > 1 { format!("{}/{} · ", ends.iter().filter(|e| e.is_some()).count(), s.moves.len()) } else { String::new() };
            let whole = if total > 0 { format!(" / {}", files::size(total)) } else { String::new() };
            format!("{of}{}{whole} · {}/s", files::size(done), files::size(speed as u64))
        } else if halted {
            Some(crate::term::lock(&one.note).clone()).filter(|n| !n.is_empty()).unwrap_or_else(|| tr("Fermata").into())
        } else {
            Some(crate::term::lock(&one.note).clone()).filter(|n| !n.is_empty()).unwrap_or_else(|| tail(&one.place(), 42))
        };
        let text = paint.with_clip_rect(Rect::from_min_max(r.min + vec2(28.0, 0.0), r.max - vec2(28.0, 0.0)).intersect(area));
        text.text(r.left_top() + vec2(28.0, 13.0), Align2::LEFT_CENTER, cut(&one.label, 34), FontId::proportional(duck::NOTE), p.label);
        text.text(r.left_top() + vec2(28.0, 27.0), Align2::LEFT_CENTER, say, FontId::proportional(duck::NOTE), if bad.is_empty() { p.label_2 } else { p.red });
        let k = if running || halted { if total > 0 { done as f32 / total as f32 } else { 0.0 } } else { 1.0 };
        paint.rect_filled(Rect::from_min_max(pos2(r.left() + 1.0, r.bottom() - 2.5), pos2(r.left() + 1.0 + (r.width() - 2.0) * k.min(1.0), r.bottom() - 1.0)), 0, tone);
        let x = Rect::from_center_size(r.right_top() + vec2(-15.0, 14.0), Vec2::splat(22.0));
        let q = ui.interact(x, resp.id.with("ferma"), Sense::click()).on_hover_text(if running { tr("Ferma") } else { tr("Chiudi") });
        super::panes::cross(ui, x.center(), 3.0, if q.hovered() { p.red } else { p.label_2 });
        if q.clicked() {
            for m in &s.moves {
                m.1.stop();
                if !running {
                    gone.push(m.1.clone());
                }
            }
        }
        let resp = if bad.is_empty() { resp } else { resp.on_hover_text(bad.join("\n")) };
        // Ciò che è arrivato qui si apre nel gestore di file.
        if !running && !halted && bad.is_empty() && !one.up && resp.on_hover_cursor(CursorIcon::PointingHand).clicked() {
            crate::opened::launch(std::path::Path::new(&one.place()));
        }
    }
    gone
}

/// Due schede nello stesso gruppo; senza un gruppo ognuna sta per conto suo.
fn together(a: &str, b: &str) -> bool {
    !a.is_empty() && a == b
}

impl App {
    /// La sessione attiva ha file da mostrare.
    pub(super) fn has_files(&self, i: usize) -> bool {
        // Su Android un'app non ha una cartella dove mettere quello che si scarica.
        !duck::PHONE && matches!(self.tabs.get(i).map(|t| &t.page), Some(Page::Term(t)) if t.files.open || t.s.profile.kind == Kind::Local || t.s.shared.remote().is_some())
    }

    pub(super) fn toggle_files(&mut self, i: usize) {
        if let Some(Page::Term(t)) = self.tabs.get_mut(i).map(|t| &mut t.page) {
            t.files.open = !t.files.open;
            t.links.open &= !t.files.open;
            if t.files.open {
                t.files.reopened();
            }
            self.grab = true;
        }
    }

    /// Le macchine di cui l'esplora file di una scheda può mostrare i file: questo computer, la sua, e le altre
    /// solo se stanno nello stesso gruppo.
    fn hosts(&self, i: usize) -> Vec<Host> {
        let Page::Term(own) = &self.tabs[i].page else { return vec![] };
        let host = |id: u64, t: &Term| {
            let places = match &self.safe {
                super::Safe::Open(v) => v.data.places.get(&t.s.profile.door_name()).cloned().unwrap_or_default(),
                _ => vec![],
            };
            Host { id, name: t.s.profile.title(), machine: t.s.shared.remote().map(Machine::There), shared: t.s.shared.clone(), places }
        };
        let local = own.s.profile.kind == Kind::Local;
        let here = Host {
            id: if local { self.tabs[i].id } else { HERE },
            name: tr("Questo computer").into(),
            machine: Some(Machine::Here(own.s.shared.clone())),
            shared: own.s.shared.clone(),
            places: self.set.places.clone(),
        };
        let mut out = if local { vec![here] } else { vec![host(self.tabs[i].id, own), here] };
        for t in self.tabs.iter().filter(|t| t.id != self.tabs[i].id) {
            if let Page::Term(x) = &t.page
                && together(&own.group, &x.group)
                && x.s.shared.remote().is_some_and(|r| !out.iter().any(|h| matches!(&h.machine, Some(Machine::There(q)) if Arc::ptr_eq(q, &r))))
            {
                out.push(host(t.id, x));
            }
        }
        out
    }

    /// L'esplora file accanto al terminale, largo quanto lo si è lasciato. Torna lo spazio che resta.
    pub(super) fn drawer(&mut self, ui: &mut Ui, p: &Palette, i: usize) -> Rect {
        /// Quanto resta sempre al terminale.
        const KEEP: f32 = 160.0;
        let area = ui.available_rect_before_wrap();
        let id = self.tabs[i].id;
        let hosts = self.hosts(i);
        let Page::Term(t) = &mut self.tabs[i].page else { return area };
        let k = ui.ctx().animate_bool_with_time_and_easing(Id::unique(("cassetto", id)), t.files.open, 0.2, motion::out);
        if k <= 0.0 {
            return area;
        }
        let two = t.files.beside();
        let kept = if two { &mut self.set.drawer_two } else { &mut self.set.drawer };
        let least: f32 = if two { 420.0 } else { 200.0 };
        let want = if t.files.full { area.width() } else { kept.min(area.width() - KEEP).max(least.min(area.width() * 0.6)).round() };
        let grip = Id::unique(("bordo-cassetto", id));
        let held = ui.ctx().is_being_dragged(grip);
        let wide = motion::slide(ui.ctx(), grip.with("largo"), want, want, if held { 0.0 } else { 0.2 }, motion::out).round();
        let edge = area.right() - (wide * k).round();
        // Scorrendo, il terminale cambia misura una volta sola: alla fine.
        t.v.still |= k < 1.0 || wide != want || t.files.full;
        let whole = Rect::from_min_size(pos2(edge, area.top()), vec2(wide, area.height()));
        let mut clip = ui.new_child(UiBuilder::new().max_rect(area));
        clip.set_clip_rect(area.intersect(ui.clip_rect()));
        let mut spots = vec![];
        t.files.tiles = self.set.file_tiles;
        let asks = t.files.show(&mut clip, p, id, &hosts, whole, area.width(), &mut spots);
        let flipped = t.files.tiles != self.set.file_tiles;
        self.set.file_tiles = t.files.tiles;
        if !t.files.full {
            let r = Rect::from_center_size(pos2(edge, area.center().y), vec2(7.0, area.height()));
            let g = ui.interact(r, grip, Sense::drag()).on_hover_and_drag_cursor(CursorIcon::ResizeHorizontal);
            if g.hovered() || g.dragged() {
                ui.painter().vline(edge, area.y_range(), Stroke::new(2.0_f32, p.accent));
            }
            if g.dragged()
                && let Some(at) = g.interact_pointer_pos()
            {
                *kept = (area.right() - at.x).clamp(least, (area.width() - KEEP).max(least));
                t.v.still = true;
            }
            if g.drag_stopped() {
                self.save_settings();
            }
        }
        if flipped {
            self.save_settings();
        }
        self.zones.files.extend(spots.into_iter().map(|s| (id, s)));
        for a in asks {
            self.explore(ui.ctx(), id, a);
        }
        Rect::from_min_max(area.min, pos2(edge, area.bottom()))
    }

    /// Ciò che si è chiesto nell'esplora file di una scheda.
    fn explore(&mut self, ctx: &Context, tab: u64, a: Ask) {
        match a {
            Ask::Drag(on, paths) => self.cargo = Some(Load::There(on, paths)),
            Ask::Open(path) => crate::opened::launch(&native(&path)),
            Ask::Edit(on, paths) => {
                if let Some((s, _)) = self.remote_of(on) {
                    paths.into_iter().for_each(|x| crate::opened::remote(&s, x));
                }
            }
            Ask::Download(on, paths) => self.land(ctx, Load::There(on, paths), Haven::Downloads, false),
            Ask::Remove { at, dir, entries, forever } => self.dialog = Some(Dialog::Remove { at, dir, entries, forever }),
            Ask::Leave => self.grab = true,
            Ask::Put { from, paths, on, dir } => self.land(ctx, Load::There(from, paths), Haven::Folder(tab, on, dir), true),
            Ask::Twin(on, paths, dir) => self.land(ctx, Load::There(on, paths), Haven::Folder(tab, on, dir), false),
            Ask::Clip(on, paths, cut) => {
                #[cfg(not(handheld))]
                let board = {
                    let mut b = arboard::Clipboard::new().ok();
                    if let Some(b) = &mut b {
                        // Quelli di qui valgono anche per gli altri programmi; degli altri si lascia il percorso.
                        let _ = if self.is_local(on) { b.set().file_list(&paths.iter().map(|x| native(x)).collect::<Vec<_>>()) } else { b.set_text(paths.join("\n")) };
                    }
                    b
                };
                if let Some(s) = self.clip.as_ref().and_then(|c| c.stage.as_ref()) {
                    s.stop();
                }
                let stage = self.end_of(on).filter(|_| !cut).and_then(|(s, r)| crate::opened::Stage::new(&s, &r?, &paths));
                self.clip = Some(Clip {
                    load: Load::There(on, paths),
                    cut,
                    #[cfg(not(handheld))]
                    board,
                    stage,
                    near: vec![],
                });
            }
            Ask::Paste(on, dir) => self.paste_in(ctx, tab, on, dir),
            Ask::Console(on, path) => {
                let far = if self.is_local(on) { None } else { self.index(on).map(|i| &self.tabs[i].page) };
                let q = match far {
                    Some(Page::Term(t)) => Profile { cwd: path, stay: true, ..t.s.profile.clone() },
                    _ => {
                        // La stessa shell di questa scheda, se è di qui.
                        let own = self.index(tab).and_then(|i| if let Page::Term(t) = &self.tabs[i].page { Some(t.s.profile.clone()) } else { None }).filter(|p| p.kind == Kind::Local);
                        Profile { cwd: native(&path).to_string_lossy().into_owned(), ..own.unwrap_or(Profile { kind: Kind::Local, ..Default::default() }) }
                    }
                };
                self.open(ctx, q, None);
            }
            Ask::Star(on, path) => {
                let turn = |v: &mut Vec<String>| match v.iter().position(|x| *x == path) {
                    Some(i) => drop(v.remove(i)),
                    None => v.push(path.clone()),
                };
                if self.is_local(on) {
                    turn(&mut self.set.places);
                    return self.save_settings();
                }
                // I nomi delle cartelle di una macchina non si scrivono in chiaro.
                if self.locked() {
                    return self.tell(super::pics::Art::Vault, tr("Cassaforte chiusa"), tr("I preferiti di una macchina stanno nella cassaforte: sbloccala e riprova."));
                }
                let door = self.index(on).and_then(|i| if let Page::Term(t) = &self.tabs[i].page { Some(t.s.profile.door_name()) } else { None });
                if let Some(d) = door {
                    self.amend(|v| {
                        turn(v.places.entry(d).or_default());
                        v.places.retain(|_, x| !x.is_empty());
                    });
                }
            }
        }
    }

    /// Incolla in una cartella: vale ciò che si è copiato per ultimo, qui o in un altro programma.
    fn paste_in(&mut self, ctx: &Context, tab: u64, on: u64, dir: String) {
        #[cfg(handheld)]
        let system: Vec<PathBuf> = vec![];
        #[cfg(not(handheld))]
        let system = arboard::Clipboard::new().and_then(|mut c| c.get().file_list()).unwrap_or_default();
        let ours = match &self.clip {
            Some(Clip { load: Load::There(on, f), .. }) if self.is_local(*on) => system.is_empty() || f.iter().map(|x| native(x)).eq(system.iter().cloned()),
            Some(c) => system.is_empty() || (!c.near.is_empty() && c.near == system),
            None => false,
        };
        let (load, cut) = match &self.clip {
            Some(c) if ours => (c.load.clone(), c.cut),
            _ if !system.is_empty() => (Load::Here(system), false),
            _ => return,
        };
        // Tagliato e incollato dov'era, o dentro sé stesso: non c'è niente da fare.
        let load = match load {
            Load::There(from, mut f) => {
                if self.alike(from, on) {
                    f.retain(|x| *x != dir && !dir.starts_with(&format!("{x}/")) && !(cut && parent(x) == dir));
                }
                Load::There(from, f)
            }
            x => x,
        };
        if cut {
            self.clip = None;
        }
        if !matches!(&load, Load::There(_, f) if f.is_empty()) {
            self.land(ctx, load, Haven::Folder(tab, on, dir), cut);
        }
    }

    /// Le due macchine sono la stessa.
    fn alike(&self, a: u64, b: u64) -> bool {
        a == b
            || match (self.end_of(a), self.end_of(b)) {
                (Some((_, None)), Some((_, None))) => true,
                (Some((_, Some(a))), Some((_, Some(b)))) => Arc::ptr_eq(&a, &b),
                _ => false,
            }
    }

    fn haven(&self, screen: Rect, at: Pos2, load: &Load) -> Option<(Haven, Option<Rect>)> {
        if self.preferring || self.dialog.is_some() {
            return None;
        }
        if !screen.contains(at) {
            return matches!(load, Load::There(..)).then_some((Haven::Desktop, None));
        }
        let from = match load {
            Load::There(tab, paths) => Some((*tab, paths)),
            Load::Here(_) => None,
        };
        // Le cartelle stanno dopo il cassetto che le contiene.
        if let Some((tab, s)) = self.zones.files.iter().rev().find(|x| x.1.rect.contains(at)) {
            let path = &s.path;
            let same = match load {
                Load::There(t, paths) => self.alike(*t, s.on) && paths.iter().any(|x| x == path || parent(x) == path || path.starts_with(&format!("{x}/"))),
                Load::Here(f) => self.is_local(s.on) && f.iter().any(|x| x.parent() == Some(&native(path))),
            };
            return (!same).then(|| (Haven::Folder(*tab, s.on, path.clone()), Some(s.rect)));
        }
        let (id, r) = *self.zones.panes().iter().find(|x| x.1.contains(at))?;
        let h = match &self.tabs[self.index(id)?].page {
            Page::Term(_) if from.is_some_and(|f| self.alike(f.0, id)) && !self.is_local(id) => return None,
            Page::Term(t) if t.s.shared.remote().is_some() => Haven::Shell(id),
            Page::Term(t) if t.s.profile.kind == Kind::Local => if from.is_some_and(|f| !self.is_local(f.0)) { Haven::Shell(id) } else { Haven::Type(id) },
            Page::Group(_) => Haven::Group(id),
            _ => return None,
        };
        Some((h, Some(r)))
    }

    /// I file presi dal testo di un terminale, una volta portati fuori di lì. Finché si resta
    /// dentro, o appena oltre il bordo, si sta solo selezionando.
    fn seen(&mut self, ctx: &Context) -> Option<(Load, bool)> {
        let (down, at) = ctx.input(|i| (i.pointer.primary_down(), i.pointer.latest_pos()));
        let at = at.or_else(|| self.frame.pointer(ctx));
        let screen = ctx.content_rect();
        let i = self.tabs.iter().position(|t| matches!(&t.page, Page::Term(t) if t.v.held.is_some()))?;
        let id = self.tabs[i].id;
        let load = {
            let Page::Term(t) = &self.tabs[i].page else { return None };
            let found = t.v.held.as_ref()?.get().filter(|f| !f.is_empty()).cloned();
            found.map(|f| if t.s.profile.kind == Kind::Local { Load::Here(f.into_iter().map(PathBuf::from).collect()) } else { Load::There(id, f) })
        };
        let out = at.is_some_and(|at| {
            let far = |r: &Rect, d: f32| !r.expand(d).contains(at);
            let own = self.zones.panes().iter().find(|x| x.0 == id).is_none_or(|x| far(&x.1, 40.0));
            // Sulla barra in cima la selezione scorre ancora lo storico.
            own && if screen.contains(at) { self.zones.panes().iter().any(|x| x.0 != id && x.1.contains(at)) } else { far(&screen, 20.0) }
        });
        let ready = load.filter(|l| out && at.is_some_and(|at| self.haven(screen, at, l).is_some()));
        let Page::Term(t) = &mut self.tabs[i].page else { return None };
        t.v.carried = ready.is_some();
        if !down {
            t.v.held = None;
        }
        ready.map(|l| (l, !down))
    }

    /// Incollare dei file: vanno dove andrebbero trascinandoli sul riquadro attivo.
    pub(super) fn paste_files(&mut self, ctx: &Context) -> bool {
        #[cfg(handheld)]
        {
            let _ = ctx;
            false
        }
        #[cfg(not(handheld))]
        {
            if self.preferring || self.dialog.is_some() {
                return false;
            }
            let Some(tab) = self.tabs.get(self.active) else { return false };
            if let Page::Term(t) = &tab.page
                && let Some((on, dir)) = t.files.focused(ctx)
            {
                let id = tab.id;
                self.paste_in(ctx, id, on, dir);
                return true;
            }
            let to = match &tab.page {
                Page::Group(_) => Haven::Group(tab.id),
                // In una casella si scrive del testo.
                Page::Term(t) if t.ask.is_some() || ctx.text_edit_focused() => return false,
                Page::Term(t) if t.s.shared.remote().is_some() => Haven::Shell(tab.id),
                Page::Term(t) if t.s.profile.kind == Kind::Local => Haven::Type(tab.id),
                _ => return false,
            };
            let files = arboard::Clipboard::new().and_then(|mut c| c.get().file_list()).unwrap_or_default();
            if files.is_empty() {
                return false;
            }
            self.land(ctx, Load::Here(files), to, false);
            true
        }
    }

    /// Una volta per fotogramma: segue ciò che si porta, da dentro o da fuori, e lo lascia.
    pub(super) fn cargo_step(&mut self, ctx: &Context, p: &Palette) {
        self.choose(ctx);
        let (over, dropped) = ctx.input(|i| {
            let over: Vec<PathBuf> = i.raw.hovered_files.iter().filter_map(|f| f.path.clone()).collect();
            let dropped: Vec<PathBuf> = i.raw.dropped_files.iter().map(|f| f.path().to_path_buf()).collect();
            (over, dropped)
        });
        if let [one] = &dropped[..]
            && super::pack::is_ours(one)
            && !self.locked()
            && (self.preferring || matches!(self.dialog, Some(Dialog::Import(_))) || matches!(self.tabs.get(self.active).map(|t| &t.page), Some(Page::Start)))
        {
            self.dialog = Some(Dialog::Import(super::pack::Import::new(Some(one.clone()))));
            return;
        }
        let (dropped_none, over_none) = (dropped.is_empty(), over.is_empty());
        let (load, drop) = if !dropped.is_empty() {
            (Load::Here(dropped), true)
        } else if !over.is_empty() {
            (Load::Here(over), false)
        } else if let Some(c) = &self.cargo {
            (c.clone(), !ctx.input(|i| i.pointer.any_down()))
        } else if let Some(x) = self.seen(ctx) {
            x
        } else {
            return;
        };
        let outside = matches!(load, Load::Here(_));
        // Mentre si trascina da un'altra finestra il sistema non dice dov'è il puntatore: si chiede.
        let known = ctx.input(|i| i.pointer.latest_pos());
        let at = if outside { self.frame.pointer(ctx).or(known) } else { known.or_else(|| self.frame.pointer(ctx)) };
        let mine = dropped_none && over_none;
        if mine && ctx.input(|i| i.key_pressed(Key::Escape)) {
            ctx.stop_dragging();
            // Anche il nome preso dal testo: altrimenti al prossimo fotogramma si ripresenta.
            for t in &mut self.tabs {
                if let Page::Term(t) = &mut t.page {
                    (t.v.held, t.v.carried) = (None, false);
                }
            }
            self.cargo = None;
            return;
        }
        let screen = ctx.content_rect();
        // Se proprio non si sa dov'è, vale il riquadro attivo.
        let spot = match at {
            Some(at) => self.haven(screen, at, &load),
            None => self.zones.panes().iter().find(|x| Some(x.0) == self.tabs.get(self.active).map(|t| t.id)).and_then(|x| self.haven(screen, x.1.center(), &load)),
        };
        if drop {
            self.cargo = None;
            if let Some((h, _)) = spot {
                match (at, self.take(ctx, &load, &h)) {
                    (Some(at), None) => self.choice = Some((at, load, h)),
                    (_, take) => self.land(ctx, load, h, take.unwrap_or(false)),
                }
            }
            ctx.request_repaint();
            return;
        }
        if outside || at.is_none_or(|at| !screen.contains(at)) {
            ctx.request_repaint_after(Duration::from_millis(8));
        }
        // Fermi su un'altra scheda la si apre, come trascinando un riquadro.
        if let Some(at) = at {
            let tab = self.zones.strip.iter().find(|x| x.1.contains(at)).map(|x| x.0);
            self.dwell_on(ctx, tab);
        }
        ctx.set_cursor_icon(if spot.is_some() { CursorIcon::Grabbing } else { CursorIcon::NoDrop });
        self.cargo_preview(ctx, p, at.unwrap_or(screen.center()), &load, spot);
    }

    /// Lasciando lì, l'originale se ne va? Nella stessa macchina sì, con Ctrl si copia. Fra due macchine
    /// lo si chiede (`None`), a meno che i tasti non lo dicano già.
    fn take(&self, ctx: &Context, load: &Load, to: &Haven) -> Option<bool> {
        let m = ctx.input(|i| i.modifiers);
        let copy = if cfg!(target_os = "macos") { m.alt } else { m.ctrl };
        match (load, to) {
            (Load::There(a, _), Haven::Folder(_, b, _)) if self.alike(*a, *b) => Some(!copy),
            (Load::There(..), Haven::Shell(_) | Haven::Folder(..)) => if copy { Some(false) } else if m.shift { Some(true) } else { None },
            _ => Some(false),
        }
    }

    fn choose(&mut self, ctx: &Context) {
        let Some((at, load, to)) = &self.choice else { return };
        let mut take = None;
        let open = duck::menu_at(ctx, Id::unique("sposta o copia"), LayerId::background(), *at, |ui| {
            if let Load::There(_, f) = load {
                let what = if let [one] = f.as_slice() { leaf(one).to_string() } else { tf!("{} elementi", f.len()) };
                duck::menu_title(ui, &what);
            }
            if duck::item(ui, '\u{f01be}', tr("Sposta qui"), "").clicked() {
                take = Some(true);
            }
            if duck::item(ui, '\u{ebcc}', tr("Copia qui"), "").clicked() {
                take = Some(false);
            }
            ui.separator();
            duck::item(ui, '\u{ea76}', tr("Annulla"), "Esc");
        });
        if let Some(take) = take {
            let (load, to) = (load.clone(), to.clone());
            self.choice = None;
            self.land(ctx, load, to, take);
        } else if !open {
            self.choice = None;
        }
    }

    fn cargo_preview(&self, ctx: &Context, p: &Palette, at: Pos2, load: &Load, spot: Option<(Haven, Option<Rect>)>) {
        let paint = ctx.layer_painter(LayerId::new(Order::Tooltip, Id::unique("carico")));
        let inside = ctx.content_rect().contains(at);
        let what = match load {
            Load::Here(f) if f.len() == 1 => f[0].file_name().map_or_else(String::new, |n| n.to_string_lossy().into_owned()),
            // Il nome da solo non dice da quale cartella viene.
            Load::There(_, f) if f.len() == 1 && (!inside || matches!(spot, Some((Haven::Folder(..), _)))) => leaf(&f[0]).to_string(),
            Load::There(_, f) if f.len() == 1 => format!("{} ({})", cut(leaf(&f[0]), 32), tail(parent(&f[0]), 28)),
            Load::Here(f) => tf!("{} elementi", f.len()),
            Load::There(_, f) => tf!("{} elementi", f.len()),
        };
        let mut text = cut(&what, 64);
        if let Some((h, r)) = &spot {
            if let Some(r) = r {
                paint.rect(*r, 4, duck::alpha(p.accent, 0x28), Stroke::new(2.0_f32, p.accent), StrokeKind::Inside);
            }
            let name = |id: u64| if self.is_local(id) { tr("Questo computer").into() } else { self.index(id).map_or_else(String::new, |i| super::panes::describe(&self.tabs[i], p).0) };
            let to = match h {
                Haven::Shell(id) => tf!("dove sta {}", cut(&name(*id), 28)),
                Haven::Folder(_, on, path) => {
                    let dir = if matches!(load, Load::There(t, _) if self.alike(*t, *on)) { cut(if path == "/" { path } else { leaf(path) }, 34) } else { format!("{}: {}", cut(&name(*on), 20), tail(path, 28)) };
                    let key = if cfg!(target_os = "macos") { "⌥" } else { "Ctrl" };
                    match (self.take(ctx, load, h), load) {
                        (Some(true), _) => tf!("sposta in {} ({}: copia)", dir, key),
                        (Some(false), _) => tf!("copia in {}", dir),
                        _ => dir,
                    }
                }
                Haven::Group(id) => tf!("su tutte: {}", cut(&name(*id), 28)),
                Haven::Type(_) => tr("scrivi il percorso").into(),
                Haven::Downloads => tr("nei download").into(),
                Haven::Desktop => tr("sulla scrivania").into(),
            };
            text = format!("{text} · {to}");
        }
        let g = paint.layout_no_wrap(text.clone(), FontId::proportional(duck::NOTE), p.label);
        let size = g.size() + vec2(38.0, 12.0);
        let screen = ctx.content_rect();
        let dir = self.is_folder(load);
        let tag = Tag { text, size, dir };
        let draw = move |paint: &egui::Painter, min: Pos2, p: &Palette| {
            let r = Rect::from_min_size(min, size);
            paint.rect(r, 4, p.solid, Stroke::new(1.0_f32, p.accent), StrokeKind::Inside);
            paint.text(r.left_center() + vec2(16.0, 0.0), Align2::CENTER_CENTER, if dir { '\u{f07b}' } else { '\u{f15b}' }, FontId::proportional(12.5), if dir { p.accent } else { p.label_2 });
            paint.galley(r.min + vec2(28.0, 6.0), g.clone(), p.label);
        };
        // L'etichetta sta sempre alla stessa distanza dal puntatore: appena non entra più nella
        // finestra passa a quella sua, già pronta, e chi guarda non se ne accorge.
        let min = at + vec2(14.0, 12.0);
        let out = !screen.contains_rect(Rect::from_min_size(min, size));
        if self.outside_label(ctx, p, out.then_some(min), tag, draw.clone()) && out {
            return;
        }
        let min = pos2(min.x.min(screen.right() - size.x).max(screen.left()), min.y.min(screen.bottom() - size.y).max(screen.top()));
        draw(&paint, min, p);
    }

    /// La finestra dell'etichetta: c'è per tutto il trascinamento, perché crearla sul bordo si
    /// vedrebbe, e finché non serve aspetta fuori dallo schermo. Si ridisegna solo se cambia ciò che
    /// dice: spostarla e basta non rallenta la finestra principale. Non riceve clic.
    /// Falso dove il sistema non dice dov'è il puntatore, come in Wayland.
    fn outside_label(&self, ctx: &Context, p: &Palette, at: Option<Pos2>, tag: Tag, draw: impl Fn(&egui::Painter, Pos2, &Palette) + Send + Sync + 'static) -> bool {
        let Some(win) = ctx.input(|i| i.viewport().inner_rect) else { return false };
        if cfg!(handheld) || ctx.embed_viewports() {
            return false;
        }
        let look = egui::ViewportBuilder::default()
            .with_title("DuckTerm")
            .with_position(at.map_or(pos2(-9000.0, -9000.0), |at| win.min + at.to_vec2()))
            .with_inner_size(tag.size)
            .with_decorations(false)
            .with_resizable(false)
            .with_active(false)
            .with_taskbar(false)
            .with_has_shadow(false)
            .with_always_on_top()
            .with_mouse_passthrough(true)
            .with_window_type(egui::X11WindowType::Dnd)
            .with_override_redirect(true);
        let (id, p) = (egui::ViewportId::from_hash_of("carico fuori"), p.clone());
        let key = Id::unique("etichetta del carico");
        if ctx.data_mut(|d| d.get_temp::<Tag>(key).as_ref() != Some(&tag)) {
            ctx.data_mut(|d| d.insert_temp(key, tag));
            ctx.request_repaint_of(id);
        }
        ctx.show_viewport_deferred(id, look, move |ui, _| draw(ui.painter(), Pos2::ZERO, &p));
        true
    }

    fn is_folder(&self, load: &Load) -> bool {
        match load {
            Load::Here(f) => matches!(&f[..], [one] if one.is_dir()),
            Load::There(tab, f) => {
                let [one] = &f[..] else { return false };
                self.tabs.iter().any(|t| matches!(&t.page, Page::Term(t) if t.files.is_dir(*tab, one)))
            }
        }
    }

    fn title_of(&self, tab: u64) -> Option<String> {
        match &self.tabs[self.index(tab)?].page {
            Page::Term(t) => Some(t.s.profile.title()),
            _ => None,
        }
    }

    fn is_local(&self, tab: u64) -> bool {
        tab == HERE || self.index(tab).is_some_and(|i| matches!(&self.tabs[i].page, Page::Term(t) if t.s.profile.kind == Kind::Local))
    }

    /// La sessione di una scheda, e la sua macchina; `None` è questo computer.
    fn end_of(&self, tab: u64) -> Option<(Arc<Shared>, Option<Arc<Remote>>)> {
        if tab == HERE {
            // Le copie si raccontano nella scheda in cui si è.
            let mut all = self.tabs.get(self.active).into_iter().chain(&self.tabs);
            return all.find_map(|t| if let Page::Term(t) = &t.page { Some((t.s.shared.clone(), None)) } else { None });
        }
        match &self.tabs[self.index(tab)?].page {
            Page::Term(t) if t.s.profile.kind == Kind::Local => Some((t.s.shared.clone(), None)),
            Page::Term(t) => Some((t.s.shared.clone(), Some(t.s.shared.remote()?))),
            _ => None,
        }
    }

    fn remote_of(&self, tab: u64) -> Option<(Arc<Shared>, Arc<Remote>)> {
        match &self.tabs[self.index(tab)?].page {
            Page::Term(t) => Some((t.s.shared.clone(), t.s.shared.remote()?)),
            _ => None,
        }
    }

    /// Dei nomi letti nel terminale, ognuno col suo programma.
    pub(super) fn open_names(&mut self, tab: u64, paths: Vec<String>) {
        match self.end_of(tab) {
            Some((_, None)) => paths.iter().for_each(|x| crate::opened::launch(std::path::Path::new(x))),
            Some((s, Some(_))) => paths.into_iter().for_each(|x| crate::opened::remote(&s, x)),
            None => self.info(tr("File"), tr("La sessione non è collegata.")),
        }
    }

    /// Ciò che è successo ai file aperti con un altro programma.
    pub(super) fn opened_news(&mut self) {
        if let Some(c) = &mut self.clip
            && let Some(near) = c.stage.as_ref().and_then(|s| s.ready())
        {
            c.stage = None;
            c.near = near;
            // Se intanto si è copiato altro, altrove, non lo si tocca.
            #[cfg(not(handheld))]
            if !c.near.is_empty()
                && let (Some(b), Load::There(_, f)) = (&mut c.board, &c.load)
                && b.get_text().is_ok_and(|t| t.replace('\r', "") == f.join("\n"))
            {
                let _ = b.set().file_list(&c.near);
            }
        }
        for n in crate::opened::news() {
            match n {
                crate::opened::News::Say(title, text) => self.info(&title, text),
                crate::opened::News::Folder(s, path) => {
                    let tab = self.tabs.iter_mut().find_map(|t| match &mut t.page {
                        Page::Term(x) if Arc::ptr_eq(&x.s.shared, &s) => Some((t.id, x)),
                        _ => None,
                    });
                    if let Some((id, t)) = tab {
                        t.links.open = false;
                        t.files.visit(id, path);
                    }
                }
            }
        }
    }

    /// Dei file della sessione, nella cartella Download di questo computer.
    pub(super) fn fetch(&mut self, ctx: &Context, tab: u64, paths: Vec<String>) {
        match self.index(tab).map(|i| &self.tabs[i].page) {
            Some(Page::Term(t)) if t.s.profile.kind == Kind::Local => {
                self.next += 1;
                files::copy(&t.s.shared, self.next, paths.into_iter().map(|x| Spot::Here(x.into())).collect(), Dest::Here(files::downloads()), Default::default());
            }
            _ => self.land(ctx, Load::There(tab, paths), Haven::Downloads, false),
        }
    }

    /// `take`: si sposta, l'originale se ne va a copia finita.
    fn land(&mut self, ctx: &Context, load: Load, to: Haven, take: bool) {
        self.next += 1;
        let batch = self.next;
        let spots: Vec<Spot> = match &load {
            Load::Here(f) => f.iter().cloned().map(Spot::Here).collect(),
            Load::There(tab, f) => match self.end_of(*tab) {
                Some((_, None)) => f.iter().map(|x| Spot::Here(native(x))).collect(),
                Some((_, Some(r))) => f.iter().map(|x| Spot::There(r.clone(), x.clone())).collect(),
                None => return self.info(tr("File"), tr("La sessione non è collegata.")),
            },
        };
        let send = |s: &Arc<Shared>, spots, to| {
            if take {
                files::shift(s, batch, spots, to);
            } else {
                files::copy(s, batch, spots, to, Default::default());
            }
        };
        match to {
            Haven::Folder(tab, on, dir) => {
                let Some(Page::Term(t)) = self.index(tab).map(|i| &self.tabs[i].page) else { return };
                let far = self.end_of(on).and_then(|x| x.1);
                if let Load::There(from, paths) = &load
                    && take
                    && self.alike(*from, on)
                    // Da un disco all'altro non basta cambiare nome.
                    && (far.is_some() || paths.iter().all(|x| files::here::same_disk(&native(x), &native(&dir))))
                    && let Some(b) = t.files.browser(on)
                {
                    b.rename(paths.iter().map(|x| (x.clone(), join(&dir, leaf(x)))).collect());
                    return;
                }
                // Domande e avanzamento compaiono nella scheda in cui si è lasciato, anche se la macchina è un'altra.
                let to = match far {
                    Some(r) => Dest::There(r, Some(dir)),
                    None => Dest::Here(native(&dir)),
                };
                send(&t.s.shared, spots, to);
            }
            Haven::Shell(tab) => {
                if let Some((s, r)) = self.remote_of(tab) {
                    send(&s, spots, Dest::There(r, None));
                } else if let Some(Page::Term(t)) = self.tabs.iter().find(|t| t.id == tab).map(|t| &t.page) {
                    let dir = t.s.shared.folder().unwrap_or_else(files::downloads);
                    send(&t.s.shared, spots, Dest::Here(dir));
                }
            }
            Haven::Group(tab) => {
                let Some(Page::Group(g)) = self.tabs.iter().find(|t| t.id == tab).map(|t| &t.page) else { return };
                let from = if let Load::There(t, _) = &load { Some(*t) } else { None };
                // Chi è escluso dai comandi lo è anche dai file.
                let to: Vec<u64> = Self::members(&self.tabs, &g.name).iter().filter(|m| Some(m.tab) != from && !g.excluded(m.tab, m.agent)).map(|m| m.tab).collect();
                // Una domanda sola, con una risposta per tutte.
                let to: Vec<_> = to.into_iter().filter_map(|t| Some((self.remote_of(t)?, self.title_of(t)?))).collect();
                if to.is_empty() {
                    return self.info(tr("File"), tr("Nessuna macchina del gruppo è collegata in SSH."));
                }
                let answers = files::Answer::all(to.iter().map(|t| t.1.clone()).collect());
                for (((s, r), _), answer) in to.into_iter().zip(answers) {
                    files::copy(&s, batch, spots.clone(), Dest::There(r, None), answer);
                }
            }
            Haven::Type(tab) => {
                let f = match load {
                    Load::Here(f) => f,
                    Load::There(_, f) => f.iter().map(|x| native(x)).collect(),
                };
                let shell = self.tabs.iter().find(|t| t.id == tab).and_then(|t| if let Page::Term(t) = &t.page { Some(program(&t.s.profile.command)) } else { None }).unwrap_or_default();
                let text = f.iter().map(|p| quote(&p.to_string_lossy(), &shell)).collect::<Vec<_>>().join(" ") + " ";
                self.paste(tab, text, true);
                if let Some(i) = self.index(tab) {
                    self.go(i);
                }
            }
            Haven::Downloads | Haven::Desktop => {
                let dir = if to == Haven::Desktop { files::desktop() } else { files::downloads() };
                if let Load::There(tab, _) = &load
                    && let Some((s, _)) = self.end_of(*tab)
                {
                    files::copy(&s, batch, spots, Dest::Here(dir), Default::default());
                }
            }
        }
        ctx.request_repaint();
    }

    /// Le copie delle macchine del gruppo, quelle partite insieme in una riga sola.
    pub(super) fn group_strips(tabs: &[Tab], name: &str) -> Vec<Strip> {
        let mut by: std::collections::BTreeMap<u64, Strip> = Default::default();
        for t in tabs.iter().filter(|t| Self::in_group(t, name)) {
            let Page::Term(t) = &t.page else { continue };
            for m in t.s.shared.moves(keep) {
                by.entry(m.batch).or_insert_with(|| Strip { moves: vec![] }).moves.push((t.s.profile.title(), m));
            }
        }
        by.into_values().collect()
    }

    pub(super) fn forget_moves(tabs: &[Tab], gone: &[Arc<Move>]) {
        for t in tabs {
            if let Page::Term(t) = &t.page {
                t.s.shared.moves(|m| !gone.iter().any(|g| std::ptr::eq(&**g, m)));
            }
        }
    }
}

pub fn term_strips(t: &Term) -> Vec<Strip> {
    t.s.shared.moves(keep).into_iter().map(|m| Strip { moves: vec![(String::new(), m)] }).collect()
}

/// Di un percorso lungo, la fine.
fn tail(s: &str, n: usize) -> String {
    match s.chars().count() {
        c if c > n => format!("…{}", s.chars().skip(c - n + 1).collect::<String>()),
        _ => s.into(),
    }
}

/// Il nome della shell di una scheda: `pwsh`, `cmd`, `bash`.
fn program(command: &str) -> String {
    let mut parts = crate::session::local::split(command);
    if parts.is_empty() {
        parts = crate::session::local::shells().first().map(|s| crate::session::local::split(&s.1)).unwrap_or_default();
    }
    let name = parts.first().map(|p| p.rsplit(['/', '\\']).next().unwrap_or(p).to_lowercase()).unwrap_or_default();
    name.strip_suffix(".exe").unwrap_or(&name).to_string()
}

/// Un percorso come lo vuole la shell: una parola sola, dove niente viene eseguito.
fn quote(s: &str, shell: &str) -> String {
    let posix = |s: &str| format!("'{}'", s.replace('\'', r"'\''"));
    let safe = |more: &str| s.chars().all(|c| c.is_alphanumeric() || "/._-+:=".contains(c) || more.contains(c));
    match shell {
        "powershell" | "pwsh" if safe("\\") => s.into(),
        // Per PowerShell anche gli apici tipografici chiudono la stringa.
        "powershell" | "pwsh" => format!("'{}'", s.chars().flat_map(|c| if "'‘’‚‛".contains(c) { vec![c, c] } else { vec![c] }).collect::<String>()),
        "cmd" if safe("\\") => s.into(),
        "cmd" => format!("\"{s}\""),
        _ if safe("@%,") => s.into(),
        _ => posix(s),
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn other_machines_only_from_the_same_group() {
        assert!(super::together("web", "web"));
        assert!(!super::together("web", "db") && !super::together("", "") && !super::together("", "web"));
    }

    #[test]
    fn a_dropped_name_is_one_word() {
        use super::{program, quote};
        assert_eq!(quote("/tmp/a.txt", "bash"), "/tmp/a.txt");
        assert_eq!(quote("/tmp/l'altro file", "zsh"), r"'/tmp/l'\''altro file'");
        assert_eq!(quote("/tmp/$(id)", ""), "'/tmp/$(id)'");
        assert_eq!(quote(r"C:\a\$(calc).txt", "pwsh"), r"'C:\a\$(calc).txt'");
        assert_eq!(quote(r"C:\l'a", "powershell"), r"'C:\l''a'");
        assert_eq!(quote(r"C:\a b", "cmd"), r#""C:\a b""#);
        assert_eq!(quote(r"C:\a$(calc)", "bash"), r"'C:\a$(calc)'");
        assert_eq!(program(r#""C:\Program Files\PowerShell\7\pwsh.exe" -NoLogo"#), "pwsh");
    }
}
