//! La pagina dietro al `+`: le aperture rapide. A cassaforte chiusa, la papera e la password; le
//! shell di questo computer si aprono comunque.

use eframe::egui::{self, Align, FontId, Id, Key, Layout, Margin, Rect, RichText, ScrollArea, Sense, Stroke, StrokeKind, TextEdit, Ui, Vec2, vec2};

use super::panes::{self, Thing};
use super::teams::count;
use super::{App, Deed, Safe};
use crate::duck::{self, Palette};
use crate::glyphs;
use crate::lang::tr;
use crate::model::{Kind, Profile};
use crate::motion;
use crate::session::local;
use crate::tf;

/// Una cosa da aprire con un clic: l'icona, o un segno se non ne ha, il nome e cos'è.
struct Tile<'a> {
    icon: &'a str,
    sign: char,
    name: &'a str,
    note: &'a str,
    /// Quella che apre Invio.
    first: bool,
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

impl Tile<'_> {
    fn show(&self, ui: &mut Ui, p: &Palette, wide: f32) -> egui::Response {
        let mut notes = self.note.lines();
        let (first, second) = (notes.next().unwrap_or_default(), notes.next());
        let (r, resp) = ui.allocate_exact_size(vec2(wide, if second.is_some() { 80.0 } else { 64.0 }), Sense::click_and_drag());
        resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, self.name));
        // Chi cerca ha chiesto la prima, e questa è la prima che si disegna.
        let wanted = ui.data_mut(|d| d.remove_temp::<u64>(first_tile()));
        if wanted == Some(ui.ctx().cumulative_pass_nr()) {
            resp.request_focus();
        }
        let hot = resp.hovered() || resp.has_focus();
        let line = Stroke::new(1.0_f32, if hot || self.first { p.accent } else { p.separator });
        if resp.gained_focus() {
            resp.scroll_to_me(None);
        }
        ui.painter().rect(r, duck::PANEL, if hot { p.bg_hover } else { p.bg_field_alt.gamma_multiply(duck::cover()) }, line, StrokeKind::Inside);
        let at = Rect::from_center_size(r.left_center() + vec2(28.0, 0.0), Vec2::splat(32.0));
        if !glyphs::paint(ui, self.icon, at) {
            ui.painter().text(at.center(), egui::Align2::CENTER_CENTER, self.sign, FontId::proportional(18.0), p.accent);
        }
        if self.first {
            // Il tasto Invio, disegnato: quale si apre si vede prima di premerlo.
            let c = r.right_center() - vec2(16.0, 0.0);
            let s = Stroke::new(1.4_f32, p.accent);
            ui.painter().line(vec![c + vec2(5.0, -5.0), c + vec2(5.0, 2.0), c + vec2(-5.0, 2.0)], s);
            ui.painter().line(vec![c + vec2(-1.5, -1.5), c + vec2(-5.0, 2.0), c + vec2(-1.5, 5.5)], s);
        }
        let width = wide - TEXT - if self.first { SECTION } else { 12.0 };
        let name_color = if self.first { p.accent_text } else { p.label };
        let lines = [(self.name, duck::BODY, name_color, 22.0), (first, duck::NOTE, p.label_2, 42.0), (second.unwrap_or_default(), duck::NOTE, p.label_2, 59.0)];
        for (text, size, color, y) in lines {
            let line = duck::line(ui, text, size, color, width);
            ui.painter().galley(r.min + vec2(TEXT, y - line.size().y / 2.0), line, color);
        }
        resp.on_hover_cursor(egui::CursorIcon::PointingHand).on_hover_text(format!("{}\n{}", self.name, self.note))
    }
}

/// Dove si segna, per questo disegno soltanto, che la prima tessera vuole la tastiera.
fn first_tile() -> egui::Id {
    egui::Id::unique("prima tessera")
}

/// Un clic la apre; presa e portata altrove, si apre dove la si lascia.
fn take(r: &egui::Response, drag: &mut Option<Thing>, thing: impl FnOnce() -> Thing) -> bool {
    if r.drag_started() && !duck::PHONE {
        *drag = Some(thing());
        return false;
    }
    r.clicked()
}

/// Un titoletto, e sotto le tessere in fila, larghe tutte uguali.
fn shelf(ui: &mut Ui, p: &Palette, title: &str, add: impl FnOnce(&mut Ui, f32)) {
    ui.add_space(SECTION);
    ui.allocate_ui_with_layout(vec2(ui.available_width(), 16.0), Layout::left_to_right(Align::Center), |ui| {
        ui.add(egui::Label::new(RichText::new(title.to_uppercase()).size(duck::NOTE).color(p.label_3)).truncate());
    });
    ui.add_space(GAP);
    let wide = columns(ui.available_width()).1;
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing = Vec2::splat(GAP);
        add(ui, wide);
    });
}

/// Vero se è un indirizzo scritto per intero, e non un pezzo di nome da cercare.
fn whole(needle: &str) -> bool {
    needle.contains('@') || Profile::parse_target(needle).is_some_and(|t| t.port != 22 || t.host.parse::<std::net::IpAddr>().is_ok())
}

fn place(q: &Profile) -> String {
    let tags = q.tags.iter().map(|t| format!(" #{t}")).collect::<String>();
    let security = if matches!(q.kind, Kind::Raw | Kind::Telnet) { format!("{} · ", tr("Non cifrato")) } else { String::new() };
    let group = if q.group.is_empty() { String::new() } else { format!(" · {}", q.group) };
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
        let (mut deed, mut fresh, mut drag) = (None, false, None);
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
                    self.ask_bar(ui, grab, i == self.active, &mut deed);
                });
            });
        }
        self.zones.tiles.clear();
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
                let address = |ui: &mut Ui, deed: &mut Option<Deed>, drag: &mut Option<Thing>| {
                    let Some(q) = &new else { return };
                    shelf(ui, p, tr("Nuovo indirizzo"), |ui, wide| {
                        // Larga il doppio: a chi ci si collega si deve leggere per intero.
                        let wide = (2.0 * wide + GAP).min(ui.available_width());
                        let note = tr("Connessione SSH");
                        let r = Tile { icon: "", sign: '\u{f0c1}', name: &tf!("Connetti a {}", q.title()), note, first: goal.is_some() }.show(ui, p, wide);
                        if take(&r, drag, || Thing::New(Box::new(q.clone()))) {
                            *deed = Some(Deed::Open(q.clone()));
                        }
                    });
                };
                let results_top = ui.next_widget_position().y;
                if !several {
                    address(ui, &mut deed, &mut drag);
                }
                if !self.locked() && self.quick.trim().is_empty() {
                    self.recent_tiles(ui, p, &mut deed, &mut drag);
                }
                if !self.locked() {
                    self.saved_tiles(ui, p, &goal, &mut deed, &mut drag);
                }
                self.shells(ui, p, &goal, &mut deed, &mut drag);
                if self.locked() {
                    return;
                }
                if !duck::PHONE {
                    self.agent_tiles(ui, p, &mut deed, &mut drag);
                }
                if several {
                    address(ui, &mut deed, &mut drag);
                }
                if !self.quick.trim().is_empty() && ui.next_widget_position().y == results_top {
                    ui.add_space(SECTION);
                    duck::caption(ui, p, tr("Nessun risultato"));
                }
                ui.add_space(SIDE);
            });
        });
        if let Some(thing) = drag {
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
        match deed {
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
                        ui.label(format!("{} · {}", q.inventory_label(), place(q).replace('\n', " · ")));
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

    /// Ciò che si è aperto per ultimo, connessioni e gruppi: una fila sola, e solo se serve.
    fn recent_tiles(&mut self, ui: &mut Ui, p: &Palette, deed: &mut Option<Deed>, drag: &mut Option<Thing>) {
        let all: Vec<Profile> = self.profiles().into_iter().filter(|q| !q.off).collect();
        let list: Vec<(Option<String>, Profile)> = self
            .hist
            .recent()
            .into_iter()
            .filter_map(|(place, opened)| {
                if let Some(g) = place.strip_prefix("❯ ") {
                    return all.iter().any(|q| q.group == g).then(|| (Some(g.to_string()), Profile::default()));
                }
                let q = all.iter().find(|q| q.name == place).cloned();
                // Un indirizzo scritto a mano non è salvato: si ritrova da com'era scritto.
                q.or_else(|| Profile::parse_target(place).filter(|_| opened && place.contains('@'))).map(|q| (None, q))
            })
            .take(columns(ui.available_width()).0.max(2))
            .collect();
        if list.is_empty() || (all.len() < MANY && list.iter().all(|x| x.0.is_some() || !x.1.name.is_empty())) {
            return;
        }
        shelf(ui, p, tr("Recenti"), |ui, wide| {
            for (group, q) in list {
                if let Some(g) = group {
                    let n = all.iter().filter(|q| q.group == g).count();
                    let r = Tile { icon: &self.group_icon(&g), sign: '\u{f009}', name: &g, note: &count(n), first: false }.show(ui, p, wide);
                    if take(&r, drag, || Thing::Team(g.clone())) {
                        *deed = Some(Deed::Gather(g));
                    }
                } else {
                    let r = Tile { icon: &q.icon, sign: '\u{f0c1}', name: &if q.name.is_empty() { q.title() } else { q.inventory_label() }, note: &place(&q), first: false }.show(ui, p, wide);
                    if take(&r, drag, || if q.name.is_empty() { Thing::New(Box::new(q.clone())) } else { Thing::Saved(q.name.clone()) }) {
                        *deed = Some(Deed::Open(q));
                    }
                }
            }
        });
    }

    /// La shell scelta nelle impostazioni, poi le altre trovate.
    fn shells(&self, ui: &mut Ui, p: &Palette, goal: &Option<Goal>, deed: &mut Option<Deed>, drag: &mut Option<Thing>) {
        if cfg!(target_os = "ios") {
            return;
        }
        let all = local::shells();
        let first = self.first_shell();
        let is = |c: &str| matches!(goal, Some(Goal::Shell(x)) if x == c);
        // Cercando, restano solo quelle che c'entrano.
        let needle = if self.locked() { String::new() } else { self.quick.trim().to_lowercase() };
        let hit = |name: &str| name.to_lowercase().contains(&needle);
        let local = hit(tr("Console locale")) || first.is_some_and(|s| known(s, &needle));
        if !local && !all.iter().any(|s| known(s, &needle)) {
            return;
        }
        shelf(ui, p, if duck::PHONE { tr("Su questo telefono") } else { tr("Su questo computer") }, |ui, wide| {
            let name = first.map_or("", |s| s.0.as_str());
            let mut tile = |sign, name, note, command: &str| {
                let r = Tile { icon: "", sign, name, note, first: is(command) }.show(ui, p, wide);
                let q = || Profile { command: command.into(), ..Profile::of(Kind::Local) };
                if take(&r, drag, || Thing::New(Box::new(q()))) {
                    *deed = Some(Deed::Open(q()));
                }
            };
            if local {
                tile('\u{f120}', tr("Console locale"), name, "");
            }
            for (name, command) in all.iter().filter(|s| Some(*s) != first && known(s, &needle)) {
                tile('\u{f489}', name, tr("Shell locale"), command);
            }
        });
    }

    /// Gli agenti installati qui: si aprono già in grado di usare le altre schede del loro gruppo.
    fn agent_tiles(&self, ui: &mut Ui, p: &Palette, deed: &mut Option<Deed>, drag: &mut Option<Thing>) {
        let needle = self.quick.trim().to_lowercase();
        let all: Vec<_> = if cfg!(handheld) { vec![] } else { crate::agents::found().iter().filter(|a| a.1.to_lowercase().contains(&needle)).collect() };
        if all.is_empty() {
            return;
        }
        shelf(ui, p, tr("Agenti AI"), |ui, wide| {
            for (program, name, icon) in all {
                let r = Tile { icon, sign: '\u{f120}', name, note: tr("Usa le schede del suo gruppo"), first: false }.show(ui, p, wide);
                let r = r.on_hover_text(tr("Trascinalo in un gruppo: potrà usare quelle connessioni, finché resta lì."));
                let q = || Profile { name: name.to_string(), icon: icon.to_string(), command: format!("{}{program}", crate::agents::SCHEME), ..Profile::of(Kind::Local) };
                if take(&r, drag, || Thing::New(Box::new(q()))) {
                    *deed = Some(Deed::Open(q()));
                }
            }
        });
    }

    fn saved_tiles(&mut self, ui: &mut Ui, p: &Palette, goal: &Option<Goal>, deed: &mut Option<Deed>, drag: &mut Option<Thing>) {
        let mut all: Vec<Profile> = self.profiles().into_iter().filter(|q| !q.off).collect();
        let needle = self.quick.trim().to_lowercase();
        let mut groups = std::collections::BTreeMap::<String, usize>::new();
        for q in all.iter().filter(|q| !q.group.is_empty()) {
            *groups.entry(q.group.clone()).or_default() += 1;
        }
        groups.retain(|g, _| !inventory_query(&needle) && g.to_lowercase().contains(&needle));
        all.retain(|q| near(q, &needle));
        if !groups.is_empty() {
            shelf(ui, p, tr("Gruppi"), |ui, wide| {
                for (g, n) in &groups {
                    let first = matches!(goal, Some(Goal::Group(x)) if x == g);
                    let r = Tile { icon: &self.group_icon(g), sign: '\u{f009}', name: g, note: &count(*n), first }.show(ui, p, wide);
                    self.zones.tiles.push((g.clone(), r.rect.intersect(ui.clip_rect())));
                    if take(&r, drag, || Thing::Team(g.clone())) {
                        *deed = Some(Deed::Gather(g.clone()));
                    }
                    duck::context(&r, |ui| *deed = self.group_menu(ui, g).or(deed.take()));
                }
            });
        }
        if all.is_empty() {
            return;
        }
        let mut edit = None;
        shelf(ui, p, tr("Connessioni"), |ui, wide| {
            for q in all {
                let first = matches!(goal, Some(Goal::Saved(x)) if *x == q.name);
                let r = Tile { icon: &q.icon, sign: '\u{f0c1}', name: &q.inventory_label(), note: &place(&q), first }.show(ui, p, wide);
                duck::context(&r, |ui| {
                    if duck::item(ui, '\u{eb2c}', tr("Apri"), "").clicked() {
                        *deed = Some(Deed::Open(q.clone()));
                    }
                    if duck::item(ui, '\u{ea73}', tr("Modifica"), "").clicked() {
                        edit = Some(q.clone());
                    }
                    if duck::item_danger(ui, '\u{ea81}', tr("Elimina…"), "").clicked() {
                        self.dialog = Some(super::Dialog::Delete(q.name.clone()));
                    }
                });
                if take(&r, drag, || Thing::Saved(q.name.clone())) {
                    *deed = Some(Deed::Open(q));
                }
            }
        });
        if let Some(q) = edit {
            self.edit_connection(q);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn start_grid_keeps_rows_and_sections_aligned() {
        let ctx = egui::Context::default();
        let p = duck::palette(true);
        for width in [390.0, 1300.0] {
            let input = egui::RawInput { screen_rect: Some(Rect::from_min_size(egui::Pos2::ZERO, vec2(width, 800.0))), ..Default::default() };
            let mut out = ctx.run_ui(input, |ui| {
                ui.spacing_mut().item_spacing = vec2(GAP, 0.0);
                let mut rows = Vec::new();
                let top = ui.next_widget_position().y;
                ui.set_width(width - 2.0 * side(width));
                for title in ["A", "B"] {
                    shelf(ui, &p, title, |ui, wide| {
                        for note in ["SSH", "host\nSSH"] {
                            let tile = Tile { icon: "", sign: '+', name: title, note, first: false };
                            rows.push(tile.show(ui, &p, wide).rect);
                        }
                    });
                }
                assert!(rows.chunks(2).all(|r| r[0].height() == 64.0 && r[1].height() == 80.0));
                assert!(side(width) >= 24.0 && width - 2.0 * side(width) <= 700.0);
                assert_eq!(rows[0].top() - top, 32.0 + 16.0 + 8.0);
                assert_eq!(rows[2].top() - rows[1].bottom(), 32.0 + 16.0 + 8.0);
                assert_eq!(rows[0].left(), rows[2].left());
                if width < 400.0 {
                    assert_eq!(rows[1].top() - rows[0].bottom(), 8.0);
                } else {
                    assert_eq!(rows[1].left() - rows[0].right(), 8.0);
                }
            });
            out.textures_delta.clear();
        }
    }

    #[test]
    fn inventory_tile_identifies_endpoint_and_scope() {
        let q = Profile { name: "Web".into(), group: "Roma".into(), user: "ops".into(), host: "::1".into(), port: 2222, environment: "Prod".into(), ..Profile::default() };
        assert!(place(&q).contains("ops@[::1]:2222"));
        assert!(place(&q).contains("Roma"));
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