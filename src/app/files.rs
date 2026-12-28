//! I file delle macchine collegate: il cassetto accanto al terminale, e tutto ciò che si copia
//! trascinando, dal computer, da una macchina all'altra o su un gruppo intero.

use std::collections::BTreeSet;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, Instant, SystemTime};

use eframe::egui::{
    self, Align2, Context, CursorIcon, FontId, Id, Key, LayerId, Order, Pos2, Rect, ScrollArea, Sense, Stroke, StrokeKind, TextEdit, Ui, UiBuilder, Vec2, pos2, vec2,
};

use super::panes::cut;
use super::{App, Dialog, Page, Tab, Term};
use crate::duck::{self, Palette};
use crate::files::here::native;
use crate::files::{self, Browser, Dest, End, Entry, Machine, Move, Remote, Spot, join, leaf, parent};
use crate::lang::tr;
use crate::model::Kind;
use crate::motion;
use crate::term::Shared;
use crate::tf;

const ROW: f32 = if duck::PHONE { 36.0 } else { 24.0 };

/// Il cassetto dei file di una sessione.
#[derive(Default)]
pub struct Drawer {
    pub open: bool,
    at: Option<Browser>,
    /// Il percorso mentre lo si scrive.
    typed: String,
    typing: bool,
    turn: u64,
    pick: BTreeSet<String>,
    hidden: bool,
    edit: Option<Edit>,
    /// Ciò che si sta spostando, mentre si cerca la cartella giusta.
    moving: Option<Vec<String>>,
    /// Il nome da mostrare mentre la barra dello spostamento si richiude.
    moved: String,
    /// Le copie già finite arrivate qui: quando ne finisce un'altra si rilegge la cartella.
    landed: usize,
    /// Di una shell locale: dove stava, quando si è guardato, e com'era allora la cartella aperta.
    cwd: Option<PathBuf>,
    looked: Option<Instant>,
    stamp: Option<(Option<SystemTime>, u64)>,
}

struct Edit {
    /// Il nome di prima; `None` per una cartella nuova.
    old: Option<String>,
    text: String,
    focus: bool,
    /// La cartella in cui si sta scrivendo il nome: cambiandola non vale più.
    dir: String,
}

/// Cosa chiede il cassetto.
pub enum Ask {
    Drag(Vec<String>),
    Download(Vec<String>),
    /// Un file di questo computer, con il suo programma.
    Open(String),
    /// La cartella in cui si è scelto, e cosa.
    Remove(String, Vec<Entry>),
}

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
    Folder(u64, String),
    Group(u64),
    /// Una shell locale: se ne scrive il percorso.
    Type(u64),
    Downloads,
    Desktop,
}

/// Le zone in cui si può lasciare qualcosa, dal fotogramma appena disegnato.
pub type Spots = Vec<(u64, Rect, String)>;

/// Il tasto che apre il cassetto: una cartella, dello stesso colore della rotellina.
pub fn button(ui: &mut Ui, p: &Palette, on: bool) -> egui::Response {
    let (c, resp) = super::settings::bar_button(ui, p, on, tr("File"));
    let k = ui.ctx().animate_bool_with_time(resp.id.with("aperto"), on, 0.25);
    let s = Stroke::new(1.4_f32, p.label.lerp_to_gamma(p.accent, k));
    let v = |x: f32, y: f32| c + vec2(x, y);
    ui.painter().add(egui::Shape::closed_line(vec![v(-6.0, -4.5), v(-1.5, -4.5), v(0.5, -2.5), v(6.0, -2.5), v(6.0, 5.0), v(-6.0, 5.0)], s));
    resp
}

impl Drawer {
    /// Si apre sulla cartella della shell; dopo un ricollegamento resta dov'era.
    fn follow(&mut self, shared: &Arc<Shared>, local: bool) -> Option<Browser> {
        let now = if local { Machine::Here(shared.clone()) } else { Machine::There(shared.remote()?) };
        if self.at.as_ref().is_none_or(|b| !b.end.same(&now)) {
            let b = Browser::new(now, shared.clone());
            let was = self.at.take().map(|b| b.shelf(|s| s.path.clone())).filter(|p| !p.is_empty());
            b.go(was);
            self.at = Some(b);
            self.turn = 0;
        }
        self.at.clone()
    }

    /// Su questo computer guardare costa poco: si va dietro ai `cd`, e si rilegge ciò che cambia.
    fn keep_up(&mut self, ui: &Ui, shared: &Shared, b: &Browser) {
        const EACH: Duration = Duration::from_millis(400);
        let past = self.looked.map_or(EACH, |t| t.elapsed());
        if past < EACH {
            return ui.ctx().request_repaint_after(EACH - past);
        }
        self.looked = Some(Instant::now());
        let cwd = shared.folder();
        let (path, busy, list) = b.shelf(|s| (s.path.clone(), s.busy, s.list.clone()));
        let dir = native(&path);
        // Un file che cresce non tocca la data della cartella; di elenchi enormi si guarda solo quella.
        let sum = if list.len() > 500 { 0 } else { list.iter().filter(|e| !e.dir).filter_map(|e| dir.join(&e.name).metadata().ok()).fold(0u64, |n, m| n.rotate_left(7) ^ m.len()) };
        let stamp = Some((std::fs::metadata(&dir).and_then(|m| m.modified()).ok(), sum));
        let moved = self.cwd.is_some() && cwd != self.cwd;
        if moved {
            b.go(None);
        } else if !busy && self.stamp.as_ref().is_some_and(|_| stamp != self.stamp) {
            b.refresh();
        }
        (self.cwd, self.stamp) = (cwd, stamp);
    }

    /// Un suo campo aspetta la tastiera: non va ridata al terminale.
    pub fn writing(&self) -> bool {
        self.open && (self.typing || self.edit.is_some())
    }

    pub fn browser(&self) -> Option<&Browser> {
        self.at.as_ref()
    }

    /// Disegna il cassetto in `area`; quello che si può raggiungere trascinando va in `spots`.
    pub fn show(&mut self, ui: &mut Ui, p: &Palette, tab: u64, shared: &Arc<Shared>, local: bool, area: Rect, spots: &mut Spots) -> Option<Ask> {
        ui.painter().rect_filled(area, 0, duck::ground(ui, p.bg_sidebar));
        ui.painter().vline(area.left(), area.y_range(), Stroke::new(1.0_f32, p.separator));
        let inner = area.shrink2(vec2(8.0, 6.0));
        let mut ui = ui.new_child(UiBuilder::new().id_salt(("cassetto", tab)).max_rect(inner));
        ui.set_clip_rect(area.intersect(ui.clip_rect()));
        let ui = &mut ui;
        let Some(b) = self.follow(shared, local) else {
            duck::caption(ui, p, tr("La sessione non è collegata."));
            return None;
        };
        if local {
            self.keep_up(ui, shared, &b);
        }
        let landed = shared.moves(|_| true).iter().filter(|m| (m.up || local) && m.end().is_some()).count();
        if landed > self.landed {
            b.refresh();
        }
        self.landed = landed;

        let (path, list, error, busy, turn) = b.shelf(|s| (s.path.clone(), s.list.clone(), s.error.clone(), s.busy, s.turn));
        if turn != self.turn {
            self.turn = turn;
            self.typed = if local && cfg!(windows) { native(&path).display().to_string() } else { path.clone() };
            self.pick.retain(|n| list.iter().any(|e| e.name == *n));
            self.edit = self.edit.take().filter(|e| e.dir == path);
        }
        // Su Windows il percorso si mostra e si scrive com'è là.
        let shown_path = if local && cfg!(windows) && path != "/" { native(&path).display().to_string() } else { path.clone() };
        let mut out = None;
        ui.spacing_mut().item_spacing.y = 4.0;
        ui.allocate_ui_with_layout(vec2(ui.available_width(), 22.0), egui::Layout::left_to_right(egui::Align::Center), |ui| {
            ui.spacing_mut().item_spacing.x = 2.0;
            ui.spacing_mut().interact_size.y = 22.0;
            if sign(ui, p, '\u{f062}', tr("Cartella superiore")).clicked() && path != "/" {
                b.go(Some(parent(&path).into()));
            }
            let room = ui.available_width() - 2.0 * 26.0;
            let hint = tr("Vuoto e Invio: la cartella in cui sta la shell");
            if self.typing {
                let r = ui.add_sized([room, 22.0], TextEdit::singleline(&mut self.typed).font(FontId::proportional(12.0)).frame(egui::Frame::NONE.fill(p.bg_hover).corner_radius(duck::CONTROL).inner_margin(egui::Margin::symmetric(4, 0))).align(Align2::LEFT_CENTER));
                if r.lost_focus() {
                    if ui.input(|i| i.key_pressed(Key::Enter)) {
                        b.go(Some(self.typed.trim().to_string()).filter(|t| !t.is_empty()));
                    }
                    self.typed.clone_from(&shown_path);
                    self.typing = false;
                } else if !r.has_focus() {
                    r.request_focus();
                }
                r.on_hover_text(hint);
            } else {
                // Di un percorso lungo conta la fine.
                let (r, resp) = ui.allocate_exact_size(vec2(room, 22.0), Sense::click());
                resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::TextInput, true, &path));
                let g = duck::path_line(ui, &shown_path, 12.0, p.label, room - 8.0);
                ui.painter().galley(pos2(r.left() + 4.0, r.center().y - g.size().y * 0.5), g, p.label);
                self.typing = resp.on_hover_text(format!("{shown_path}\n{hint}")).on_hover_cursor(CursorIcon::Text).clicked();
            }
            if sign(ui, p, '\u{f067}', tr("Nuova cartella")).clicked() {
                self.edit = Some(Edit { old: None, text: String::new(), focus: true, dir: path.clone() });
            }
            if sign(ui, p, '\u{f021}', tr("Rileggi")).clicked() {
                b.refresh();
            }
        });
        if busy {
            // Una riga sottile che scorre: la cartella di prima resta leggibile.
            let line = Rect::from_min_size(ui.cursor().min - vec2(0.0, 2.0), vec2(ui.available_width(), 1.5));
            let at = (ui.input(|i| i.time) * 0.9).fract() as f32;
            let w = line.width() * 0.3;
            let x = line.left() - w + (line.width() + w) * at;
            ui.painter().with_clip_rect(line).rect_filled(Rect::from_min_size(pos2(x, line.top()), vec2(w, 1.5)), 0, p.accent);
            ui.ctx().request_repaint_after(Duration::from_millis(16));
        }
        if let Some(e) = &error {
            ui.add(egui::Label::new(egui::RichText::new(e).size(11.5).color(p.red)).wrap());
        }
        if let Some(e) = &mut self.edit {
            let r = ui.add(duck::field(&mut e.text).hint_text(tr("Nome")).desired_width(f32::INFINITY));
            if std::mem::take(&mut e.focus) {
                r.request_focus();
                // Si riscrive il nome, di rado l'estensione.
                let stem = if e.old.as_ref().is_some_and(|o| list.iter().any(|x| x.name == *o && x.dir)) { None } else { e.text.rfind('.').filter(|n| *n > 0) };
                let end = stem.map_or(e.text.chars().count(), |n| e.text[..n].chars().count());
                if let Some(mut s) = egui::text_edit::TextEditState::load(ui.ctx(), r.id) {
                    s.cursor.set_char_range(Some(egui::text::CCursorRange::two(egui::text::CCursor::new(0), egui::text::CCursor::new(end))));
                    s.store(ui.ctx(), r.id);
                }
            } else if r.lost_focus() {
                let name = e.text.trim().to_string();
                let good = !name.is_empty() && !name.contains('/') && name != "." && name != "..";
                if ui.input(|i| i.key_pressed(Key::Enter)) && good {
                    match e.old.take() {
                        Some(old) if old != name => b.rename(vec![(join(&path, &old), join(&path, &name))]),
                        Some(_) => {}
                        None => b.mkdir(join(&path, &name)),
                    }
                }
                self.edit = None;
            }
        }

        let go = ui.ctx().animate_bool_with_time_and_easing(Id::unique(("sposta", tab)), self.moving.is_some(), 0.2, motion::out);
        let shown: Vec<&Entry> = list.iter().filter(|e| self.hidden || !e.name.starts_with('.')).collect();
        let foot = 20.0 + 58.0 * go;
        let body = Rect::from_min_max(ui.cursor().min, pos2(area.right(), area.bottom() - foot));
        // Finché non si sa quale cartella è, non ci si può lasciare niente.
        if path.starts_with('/') {
            spots.push((tab, area, path.clone()));
        }
        let mut rows = ui.new_child(UiBuilder::new().max_rect(body));
        rows.set_clip_rect(body.intersect(ui.clip_rect()));
        rows.spacing_mut().item_spacing.y = 0.0;
        let clip = rows.clip_rect();
        // Lo spazio vuoto sotto l'elenco si comporta come la cartella.
        let blank = rows.interact(body, Id::unique(("vuoto", tab)), Sense::click());
        if blank.clicked() {
            self.pick.clear();
        }
        ScrollArea::vertical().id_salt("elenco").auto_shrink(false).show_rows(&mut rows, ROW, shown.len(), |ui, range| {
            for e in &shown[range] {
                let (r, resp) = ui.allocate_exact_size(vec2(ui.available_width() - 8.0, ROW), Sense::click_and_drag());
                let full = join(&path, &e.name);
                let on = self.pick.contains(&e.name);
                // Spostando si sceglie una cartella: i file restano visibili, ma in secondo piano.
                let off = self.moving.as_ref().is_some_and(|m| !e.dir || m.contains(&full));
                resp.widget_info(|| egui::WidgetInfo::selected(egui::Role::ListItem, true, on, &e.name));
                if on || (resp.hovered() && !off) {
                    ui.painter().rect_filled(r, duck::CONTROL, if on { p.chosen } else { p.bg_hover });
                }
                let paint = ui.painter();
                let dim = if off { p.label_3 } else if e.name.starts_with('.') { p.label_2 } else { p.label };
                paint.text(r.left_center() + vec2(13.0, 0.0), Align2::CENTER_CENTER, if e.dir { '\u{f07b}' } else { '\u{f15b}' }, FontId::proportional(12.0), if e.dir && !off { p.accent } else { p.label_3 });
                let size = if e.dir { String::new() } else { files::size(e.size) };
                let end = paint.text(r.right_center() - vec2(6.0, 0.0), Align2::RIGHT_CENTER, size, FontId::proportional(11.0), p.label_3);
                let name = if e.link { format!("{} ↗", e.name) } else { e.name.clone() };
                let room = Rect::from_min_max(pos2(r.left() + 25.0, r.top()), pos2(end.left() - 6.0, r.bottom()));
                let g = duck::line(ui, &name, 12.5, dim, room.width());
                let resp = if g.elided { resp.on_hover_text(&name) } else { resp };
                ui.painter().galley(room.left_center() - vec2(0.0, g.size().y * 0.5), g, dim);
                if self.moving.is_some() {
                    if resp.clicked() && !off {
                        b.go(Some(full.clone()));
                    }
                    continue;
                }
                if e.dir {
                    spots.push((tab, r.intersect(clip), full.clone()));
                }
                let chosen = |pick: &BTreeSet<String>| -> Vec<String> {
                    if pick.contains(&e.name) { pick.iter().map(|n| join(&path, n)).collect() } else { vec![full.clone()] }
                };
                if resp.drag_started() {
                    out = Some(Ask::Drag(chosen(&self.pick)));
                } else if resp.double_clicked() && !e.dir {
                    out = Some(if local { Ask::Open(full.clone()) } else { Ask::Download(vec![full.clone()]) });
                } else if resp.clicked() {
                    let more = ui.input(|i| i.modifiers.command || i.modifiers.ctrl);
                    if e.dir && !more {
                        self.pick.clear();
                        b.go(Some(full.clone()));
                    } else {
                        if !more {
                            self.pick.clear();
                        }
                        if !self.pick.remove(&e.name) {
                            self.pick.insert(e.name.clone());
                        }
                    }
                }
                duck::context(&resp, |ui| {
                    if local {
                        if ui.button(tr("Apri")).clicked() {
                            out = Some(Ask::Open(full.clone()));
                            ui.close();
                        }
                    } else if ui.button(tr("Scarica")).clicked() {
                        out = Some(Ask::Download(chosen(&self.pick)));
                        ui.close();
                    }
                    if ui.button(tr("Sposta…")).clicked() {
                        let all = chosen(&self.pick);
                        self.moved = if let [one] = all.as_slice() { leaf(one).into() } else { tf!("{} elementi", all.len()) };
                        self.moving = Some(all);
                        self.pick.clear();
                        ui.close();
                    }
                    if ui.button(tr("Rinomina…")).clicked() {
                        self.edit = Some(Edit { old: Some(e.name.clone()), text: e.name.clone(), focus: true, dir: path.clone() });
                        ui.close();
                    }
                    if ui.button(tr("Elimina…")).clicked() {
                        let all = if self.pick.contains(&e.name) { list.iter().filter(|x| self.pick.contains(&x.name)).cloned().collect() } else { vec![(*e).clone()] };
                        out = Some(Ask::Remove(path.clone(), all));
                        ui.close();
                    }
                    ui.separator();
                    if duck::option(ui, self.hidden, tr("File nascosti")).clicked() {
                        self.hidden = !self.hidden;
                    }
                });
            }
        });
        duck::context(&blank, |ui| {
            if duck::option(ui, self.hidden, tr("File nascosti")).clicked() {
                self.hidden = !self.hidden;
            }
        });
        if shown.is_empty() && !busy && error.is_none() {
            ui.painter().text(body.center(), Align2::CENTER_CENTER, tr("Cartella vuota"), FontId::proportional(12.0), p.label_3);
        }
        if go > 0.0 {
            let band = Rect::from_min_max(pos2(area.left() + 1.0, area.bottom() - foot), area.max);
            ui.painter().rect_filled(band, 0, p.accent.gamma_multiply(0.14 * go));
            ui.painter().hline(band.x_range(), band.top(), Stroke::new(1.0_f32, p.accent.gamma_multiply(go)));
            let mut ui = ui.new_child(UiBuilder::new().id_salt("barra dello spostamento").max_rect(band.shrink2(vec2(9.0, 8.0))));
            ui.set_clip_rect(band.intersect(ui.clip_rect()));
            ui.set_opacity(go);
            ui.add(egui::Label::new(egui::RichText::new(tf!("Sposta «{}»: apri la cartella giusta", self.moved)).size(12.0)).truncate());
            ui.add_space(4.0);
            // Dov'è già, o dentro sé stessa, non si va.
            let good = !busy && path.starts_with('/') && self.moving.as_ref().is_some_and(|m| m.iter().all(|x| parent(x) != path && *x != path && !path.starts_with(&format!("{x}/"))));
            ui.horizontal(|ui| {
                if ui.add_enabled_ui(good, |ui| duck::primary(ui, p, tr("Sposta qui"))).inner.clicked()
                    && let Some(all) = self.moving.take()
                {
                    self.pick = all.iter().map(|x| leaf(x).to_string()).collect();
                    b.rename(all.into_iter().map(|x| (x.clone(), join(&path, leaf(&x)))).collect());
                }
                if duck::soft(ui, tr("Annulla")).clicked() {
                    self.moving = None;
                }
            });
            return out;
        }
        let hint = match self.pick.len() {
            0 => tr("Trascina i file, dentro e fuori").into(),
            1 => tr("1 scelto").into(),
            n => tf!("{} scelti", n),
        };
        ui.painter().text(pos2(inner.left() + 2.0, area.bottom() - foot * 0.5), Align2::LEFT_CENTER, hint, FontId::proportional(11.0), p.label_3);
        out
    }
}

/// Un segno su cui premere, grande quanto una riga.
fn sign(ui: &mut Ui, p: &Palette, glyph: char, name: &str) -> egui::Response {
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
        (End::Stopped, at) => (1200, at),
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
        } else if running {
            let speed: f64 = s.moves.iter().map(|m| if m.1.end().is_none() { m.1.speed() } else { 0.0 }).sum();
            let of = if s.moves.len() > 1 { format!("{}/{} · ", ends.iter().filter(|e| e.is_some()).count(), s.moves.len()) } else { String::new() };
            let whole = if total > 0 { format!(" / {}", files::size(total)) } else { String::new() };
            format!("{of}{}{whole} · {}/s", files::size(done), files::size(speed as u64))
        } else if halted {
            tr("Fermata").into()
        } else {
            tail(&one.place(), 42)
        };
        let text = paint.with_clip_rect(Rect::from_min_max(r.min + vec2(28.0, 0.0), r.max - vec2(28.0, 0.0)).intersect(area));
        text.text(r.left_top() + vec2(28.0, 13.0), Align2::LEFT_CENTER, cut(&one.label, 34), FontId::proportional(12.5), p.label);
        text.text(r.left_top() + vec2(28.0, 27.0), Align2::LEFT_CENTER, say, FontId::proportional(11.0), if bad.is_empty() { p.label_2 } else { p.red });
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
            files::reveal(std::path::Path::new(&one.place()));
        }
    }
    gone
}

impl App {
    /// La sessione attiva ha file da mostrare.
    pub(super) fn has_files(&self) -> bool {
        // Su Android un'app non ha una cartella dove mettere quello che si scarica.
        !duck::PHONE && matches!(self.tabs.get(self.active).map(|t| &t.page), Some(Page::Term(t)) if t.files.open || t.s.profile.kind == Kind::Local || t.s.shared.remote().is_some())
    }

    pub(super) fn toggle_files(&mut self, i: usize) {
        if let Some(Page::Term(t)) = self.tabs.get_mut(i).map(|t| &mut t.page) {
            t.files.open = !t.files.open;
            t.links.open &= !t.files.open;
            // Aprirlo vuol dire «i file di dove sono adesso».
            if t.files.open
                && let Some(b) = t.files.browser()
            {
                b.go(None);
            }
            self.grab = true;
        }
    }

    /// Il cassetto accanto al terminale, largo quanto lo si è lasciato. Torna lo spazio che resta.
    pub(super) fn drawer(&mut self, ui: &mut Ui, p: &Palette, i: usize) -> Rect {
        let area = ui.available_rect_before_wrap();
        let id = self.tabs[i].id;
        let Page::Term(t) = &mut self.tabs[i].page else { return area };
        let k = ui.ctx().animate_bool_with_time_and_easing(Id::unique(("cassetto", id)), t.files.open, 0.2, motion::out);
        if k <= 0.0 {
            return area;
        }
        let wide = self.set.drawer.clamp(180.0, 900.0).min(area.width() * 0.6).round();
        let edge = area.right() - (wide * k).round();
        // Scorrendo, il terminale cambia misura una volta sola: alla fine.
        t.v.still |= k < 1.0;
        let whole = Rect::from_min_size(pos2(edge, area.top()), vec2(wide, area.height()));
        let mut clip = ui.new_child(UiBuilder::new().max_rect(area));
        clip.set_clip_rect(area.intersect(ui.clip_rect()));
        let ask = t.files.show(&mut clip, p, id, &t.s.shared, t.s.profile.kind == Kind::Local, whole, &mut self.zones.files);
        let grip = Rect::from_center_size(pos2(edge, area.center().y), vec2(7.0, area.height()));
        let g = ui.interact(grip, Id::unique(("bordo-cassetto", id)), Sense::drag()).on_hover_and_drag_cursor(CursorIcon::ResizeHorizontal);
        if g.hovered() || g.dragged() {
            ui.painter().vline(edge, area.y_range(), Stroke::new(2.0_f32, p.accent));
        }
        if g.dragged()
            && let Some(at) = g.interact_pointer_pos()
        {
            self.set.drawer = (area.right() - at.x).clamp(180.0, 900.0);
            t.v.still = true;
        }
        if g.drag_stopped() {
            self.save_settings();
        }
        match ask {
            Some(Ask::Drag(paths)) => self.cargo = Some(Load::There(id, paths)),
            Some(Ask::Open(path)) => files::reveal(&native(&path)),
            Some(Ask::Download(paths)) => self.land(ui.ctx(), Load::There(id, paths), Haven::Downloads, false),
            Some(Ask::Remove(dir, entries)) => self.dialog = Some(Dialog::Remove { tab: id, dir, entries }),
            None => {}
        }
        Rect::from_min_max(area.min, pos2(edge, area.bottom()))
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
        if let Some((tab, r, path)) = self.zones.files.iter().rev().find(|x| x.1.contains(at)) {
            let same = match load {
                Load::There(t, paths) => t == tab && paths.iter().any(|x| x == path || parent(x) == path),
                Load::Here(f) => self.is_local(*tab) && f.iter().any(|x| x.parent() == Some(&native(path))),
            };
            return (!same).then(|| (Haven::Folder(*tab, path.clone()), Some(*r)));
        }
        let (id, r) = *self.zones.panes().iter().find(|x| x.1.contains(at))?;
        let h = match &self.tabs[self.index(id)?].page {
            Page::Term(_) if from.is_some_and(|f| f.0 == id) && !self.is_local(id) => return None,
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
                // Da una macchina all'altra: si dice se l'originale deve restare.
                let across = match (&load, &h) {
                    (Load::There(a, _), Haven::Shell(b) | Haven::Folder(b, _)) => a != b,
                    _ => false,
                };
                match at {
                    Some(at) if across => self.choice = Some((at, load, h)),
                    _ => self.land(ctx, load, h, false),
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

    fn choose(&mut self, ctx: &Context) {
        let Some((at, load, to)) = &self.choice else { return };
        let mut take = None;
        let open = duck::menu_at(ctx, Id::unique("sposta o copia"), LayerId::background(), *at, |ui| {
            if let Load::There(_, f) = load {
                let what = if let [one] = f.as_slice() { leaf(one).to_string() } else { tf!("{} elementi", f.len()) };
                duck::menu_title(ui, &what);
            }
            if ui.button(tr("Sposta qui")).clicked() {
                take = Some(true);
            }
            if ui.button(tr("Copia qui")).clicked() {
                take = Some(false);
            }
            ui.separator();
            let _ = ui.button(tr("Annulla"));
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
            Load::There(_, f) if f.len() == 1 && !inside => leaf(&f[0]).to_string(),
            Load::There(_, f) if f.len() == 1 => format!("{} ({})", cut(leaf(&f[0]), 32), tail(parent(&f[0]), 28)),
            Load::Here(f) => tf!("{} elementi", f.len()),
            Load::There(_, f) => tf!("{} elementi", f.len()),
        };
        let mut text = cut(&what, 64);
        if let Some((h, r)) = &spot {
            if let Some(r) = r {
                paint.rect(*r, 4, duck::alpha(p.accent, 0x28), Stroke::new(2.0_f32, p.accent), StrokeKind::Inside);
            }
            let name = |id: u64| self.index(id).map_or_else(String::new, |i| super::panes::describe(&self.tabs[i], p).0);
            let to = match h {
                Haven::Shell(id) => tf!("dove sta {}", cut(&name(*id), 28)),
                Haven::Folder(id, path) => if matches!(load, Load::There(t, _) if t == id) { tail(path, 34) } else { format!("{}: {}", cut(&name(*id), 20), tail(path, 28)) },
                Haven::Group(id) => tf!("su tutte: {}", cut(&name(*id), 28)),
                Haven::Type(_) => tr("scrivi il percorso").into(),
                Haven::Downloads => tr("nei download").into(),
                Haven::Desktop => tr("sulla scrivania").into(),
            };
            text = format!("{text} · {to}");
        }
        let g = paint.layout_no_wrap(text, FontId::proportional(12.5), p.label);
        let size = g.size() + vec2(38.0, 12.0);
        let screen = ctx.content_rect();
        let dir = self.is_folder(load);
        let draw = move |paint: &egui::Painter, min: Pos2, p: &Palette| {
            let r = Rect::from_min_size(min, size);
            paint.rect(r, 4, p.solid, Stroke::new(1.0_f32, p.accent), StrokeKind::Inside);
            paint.text(r.left_center() + vec2(16.0, 0.0), Align2::CENTER_CENTER, if dir { '\u{f07b}' } else { '\u{f15b}' }, FontId::proportional(12.5), if dir { p.accent } else { p.label_2 });
            paint.galley(r.min + vec2(28.0, 6.0), g.clone(), p.label);
        };
        if !inside && self.outside_label(ctx, p, at, size, &draw) {
            return;
        }
        let min = pos2((at.x + 14.0).min(screen.right() - size.x).max(screen.left()), (at.y + 12.0).min(screen.bottom() - size.y).max(screen.top()));
        draw(&paint, min, p);
    }

    /// Fuori dalla finestra l'etichetta ne ha una sua, che segue il puntatore e non riceve clic.
    /// Falso dove il sistema non dice dov'è il puntatore, come in Wayland.
    fn outside_label(&self, ctx: &Context, p: &Palette, at: Pos2, size: Vec2, draw: &dyn Fn(&egui::Painter, Pos2, &Palette)) -> bool {
        let Some(win) = ctx.input(|i| i.viewport().inner_rect) else { return false };
        if cfg!(handheld) || ctx.embed_viewports() {
            return false;
        }
        let look = egui::ViewportBuilder::default()
            .with_title("DuckTerm")
            .with_position(win.min + at.to_vec2() + vec2(14.0, 12.0))
            .with_inner_size(size)
            .with_decorations(false)
            .with_resizable(false)
            .with_active(false)
            .with_taskbar(false)
            .with_has_shadow(false)
            .with_always_on_top()
            .with_mouse_passthrough(true)
            .with_window_type(egui::X11WindowType::Dnd)
            .with_override_redirect(true);
        ctx.show_viewport_immediate(egui::ViewportId::from_hash_of("carico fuori"), look, |ui, _| draw(ui.painter(), Pos2::ZERO, p));
        true
    }

    fn is_folder(&self, load: &Load) -> bool {
        match load {
            Load::Here(f) => matches!(&f[..], [one] if one.is_dir()),
            Load::There(tab, f) => {
                let [one] = &f[..] else { return false };
                let Some(Page::Term(t)) = self.index(*tab).map(|i| &self.tabs[i].page) else { return false };
                t.files.browser().is_some_and(|b| b.is_dir(one))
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
        self.index(tab).is_some_and(|i| matches!(&self.tabs[i].page, Page::Term(t) if t.s.profile.kind == Kind::Local))
    }

    /// La sessione di una scheda, e la sua macchina; `None` è questo computer.
    fn end_of(&self, tab: u64) -> Option<(Arc<Shared>, Option<Arc<Remote>>)> {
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

    /// Dei file della sessione, nella cartella Download di questo computer.
    pub(super) fn fetch(&mut self, ctx: &Context, tab: u64, paths: Vec<String>) {
        match self.tabs.iter().find(|t| t.id == tab).map(|t| &t.page) {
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
        // Di là la cartella aperta va riletta, se ne è uscito qualcosa.
        let left = if let Load::There(tab, _) = &load { self.tabs.iter().find(|t| t.id == *tab).and_then(|t| if let Page::Term(t) = &t.page { t.files.browser().cloned() } else { None }) } else { None };
        let send = |s: &Arc<Shared>, spots, to| {
            if take {
                files::shift(s, batch, spots, to, move || if let Some(b) = left { b.refresh() });
            } else {
                files::copy(s, batch, spots, to, Default::default());
            }
        };
        match to {
            Haven::Folder(tab, dir) => {
                if let Load::There(from, paths) = &load
                    && *from == tab
                {
                    // Nella stessa macchina non si copia: si sposta.
                    if let Some(Page::Term(t)) = self.tabs.iter().find(|t| t.id == tab).map(|t| &t.page)
                        && let Some(b) = t.files.browser()
                    {
                        b.rename(paths.iter().map(|x| (x.clone(), join(&dir, leaf(x)))).collect());
                    }
                    return;
                }
                if let Some((s, r)) = self.end_of(tab) {
                    let to = match r {
                        Some(r) => Dest::There(r, Some(dir)),
                        None => Dest::Here(native(&dir)),
                    };
                    send(&s, spots, to);
                }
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
                let to: Vec<u64> = self.tabs.iter().filter(|t| Self::in_group(t, &g.name) && Some(t.id) != from && !g.excluded(t.id)).map(|t| t.id).collect();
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
