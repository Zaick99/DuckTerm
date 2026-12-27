//! La pagina dietro al `+`: le aperture rapide. A cassaforte chiusa, la papera e la password; le
//! shell di questo computer si aprono comunque.

use eframe::egui::{self, Align, FontId, Key, Layout, Margin, Rect, RichText, ScrollArea, Sense, Stroke, StrokeKind, TextEdit, Ui, Vec2, vec2};

use super::panes::{self, Thing};
use super::{App, Deed, Safe};
use crate::duck::{self, Palette};
use crate::glyphs;
use crate::lang::tr;
use crate::model::{Kind, Profile};
use crate::session::local;
use crate::tf;

/// Una cosa da aprire con un clic: l'icona, o un segno se non ne ha, il nome e cos'è.
struct Tile<'a> {
    icon: &'a str,
    sign: char,
    name: &'a str,
    note: &'a str,
}

impl Tile<'_> {
    fn show(&self, ui: &mut Ui, p: &Palette, wide: f32) -> egui::Response {
        let (r, resp) = ui.allocate_exact_size(vec2(wide, 52.0), Sense::click_and_drag());
        resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, self.name));
        let hot = resp.hovered() || resp.has_focus();
        let line = Stroke::new(1.0_f32, if hot { p.accent } else { p.separator });
        ui.painter().rect(r, duck::PANEL, if hot { p.bg_hover } else { p.bg_field_alt.gamma_multiply(duck::cover()) }, line, StrokeKind::Inside);
        let at = Rect::from_center_size(r.left_center() + vec2(27.0, 0.0), Vec2::splat(24.0));
        if !glyphs::paint(ui, self.icon, at) {
            ui.painter().text(at.center(), egui::Align2::CENTER_CENTER, self.sign, FontId::proportional(18.0), p.accent);
        }
        let text = Rect::from_min_max(r.min + vec2(50.0, 9.0), r.max - vec2(10.0, 4.0));
        let mut ui = ui.new_child(egui::UiBuilder::new().max_rect(text).layout(Layout::top_down(Align::Min)));
        ui.spacing_mut().item_spacing.y = 2.0;
        ui.add(egui::Label::new(RichText::new(self.name).size(13.0)).truncate().selectable(false));
        ui.add(egui::Label::new(RichText::new(self.note).size(11.0).color(p.label_2)).truncate().selectable(false));
        resp.on_hover_cursor(egui::CursorIcon::PointingHand)
    }
}

/// Un titoletto, e sotto le tessere in fila, larghe tutte uguali.
fn shelf(ui: &mut Ui, p: &Palette, title: &str, add: impl FnOnce(&mut Ui, f32)) {
    ui.add_space(14.0);
    ui.label(RichText::new(title.to_uppercase()).size(11.0).color(p.label_3));
    ui.add_space(2.0);
    const GAP: f32 = 8.0;
    let room = ui.available_width();
    let n = ((room + GAP) / (200.0 + GAP)).floor().max(1.0);
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing = Vec2::splat(GAP);
        add(ui, ((room - GAP * (n - 1.0)) / n).floor());
    });
}

/// Il margine ai due lati della pagina.
fn side(room: f32) -> f32 {
    ((room - 700.0) / 2.0).max(18.0)
}

impl App {
    pub(super) fn locked(&self) -> bool {
        matches!(self.safe, Safe::Locked | Safe::Working(_))
    }

    /// La papera e, sotto, la password che apre la cassaforte.
    pub(super) fn lock_face(&mut self, ui: &mut Ui, p: &Palette, grab: bool) {
        let ctx = ui.ctx().clone();
        ui.vertical_centered(|ui| {
            let (r, _) = ui.allocate_exact_size(Vec2::splat(112.0), Sense::hover());
            egui::Image::new(&self.logo[usize::from(ui.visuals().dark_mode)]).paint_at(ui, r);
            ui.add_space(6.0);
            ui.label(RichText::new("DuckTerm").size(20.0));
            if matches!(self.safe, Safe::Working(_)) {
                ui.add_space(14.0);
                ui.spinner();
                duck::caption(ui, p, tr("Apro la cassaforte…"));
                return;
            }
            duck::caption(ui, p, tr("Le connessioni sono cifrate. Scrivi la password per aprirle."));
            if let Some(n) = self.waiting.filter(|n| *n > 0) {
                duck::caption(ui, p, &tf!("Tornano anche le connessioni rimaste aperte: {}", n));
            }
            ui.add_space(10.0);
            let field = TextEdit::singleline(&mut self.unlock).password(true).hint_text(tr("Password")).desired_width(260.0).margin(Margin::symmetric(10, 8));
            let r = ui.add(field);
            if grab {
                r.request_focus();
            }
            let enter = r.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter));
            if let Some(e) = &self.unlock_error {
                ui.label(RichText::new(e).size(11.5).color(p.red));
            }
            ui.add_space(6.0);
            if (duck::primary(ui, p, tr("Sblocca")).clicked() || enter) && !self.unlock.is_empty() {
                self.unlock(&ctx);
                self.grab = true;
            }
        });
    }

    pub(super) fn start_page(&mut self, ui: &mut Ui, p: &Palette, i: usize) {
        let grab = self.take_grab(i);
        let ctx = ui.ctx().clone();
        // Esc, o un clic ai lati, ci ripensa: la pagina si chiude e si torna da dove si era. Da sola resta.
        if i == self.active && self.tabs.len() > 1 && !self.preferring && self.dialog.is_none() && !egui::Popup::is_any_open(&ctx) {
            let page = ui.available_rect_before_wrap();
            let side = side(page.width());
            // Stretti come sul telefono si toccano per sbaglio; a destra c'è la barra di scorrimento.
            let beside = |at: egui::Pos2| side > 40.0 && page.shrink2(vec2(14.0, 0.0)).contains(at) && !page.shrink2(vec2(side - 6.0, 0.0)).contains(at);
            if ui.input(|i| i.key_pressed(Key::Escape) || i.pointer.primary_clicked() && i.pointer.interact_pos().is_some_and(beside)) {
                self.close(i);
                if let Some(i) = self.back.take().and_then(|id| self.index(id)) {
                    self.go(i);
                }
                return ctx.request_repaint();
            }
        }
        let (mut deed, mut fresh) = (None, false);
        // La ricerca sta ferma in cima; scorre solo quello che c'è sotto.
        let open = !self.locked();
        if open {
            let area = ui.available_rect_before_wrap();
            let area = area.shrink2(vec2(side(area.width()), 0.0)).with_min_y(area.top() + 14.0);
            ui.scope_builder(egui::UiBuilder::new().max_rect(area), |ui| self.ask_bar(ui, grab, &mut deed));
            ui.add_space(4.0);
        }
        ScrollArea::vertical().auto_shrink(false).show(ui, |ui| {
            let side = side(ui.available_width());
            let area = ui.available_rect_before_wrap();
            let area = Rect::from_min_max(area.min + vec2(side, if open { 0.0 } else { 14.0 }), area.max - vec2(side, 0.0));
            ui.scope_builder(egui::UiBuilder::new().max_rect(area), |ui| {
                if self.locked() {
                    ui.add_space(26.0);
                    self.lock_face(ui, p, grab);
                    ui.add_space(12.0);
                }
                // Dal telefono si va altrove: la sua shell sta in fondo.
                if duck::PHONE && !self.locked() {
                    self.saved_tiles(ui, p, &mut deed);
                }
                self.shells(ui, p, &mut deed);
                if self.locked() {
                    return;
                }
                if !duck::PHONE {
                    self.saved_tiles(ui, p, &mut deed);
                }
                ui.add_space(16.0);
                fresh = duck::soft(ui, tr("Nuova connessione…")).clicked();
                ui.add_space(20.0);
            });
        });
        match deed {
            // La pagina diventa la console: non resta indietro vuota.
            Some(Deed::Open(q)) => self.open(&ctx, q, Some(i)),
            Some(d) => {
                let (id, wins) = (self.tabs[i].id, self.wins.len());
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

    /// Un campo solo: filtra mentre si scrive, e Invio apre la prima trovata, o l'host scritto.
    fn ask_bar(&mut self, ui: &mut Ui, grab: bool, deed: &mut Option<Deed>) {
        let field = TextEdit::singleline(&mut self.quick).hint_text(tr("Cerca, o scrivi utente@host")).desired_width(f32::INFINITY).margin(Margin::symmetric(10, 8));
        let r = ui.add(field);
        if grab && !duck::PHONE {
            r.request_focus();
        }
        if !(r.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter))) || self.quick.trim().is_empty() {
            return;
        }
        let needle = self.quick.trim().to_lowercase();
        let all: Vec<Profile> = self.profiles().into_iter().filter(|q| !q.off).collect();
        let target = Profile::parse_target(&self.quick);
        // Chi scrive un indirizzo intero vuole quello, non la prima che gli somiglia.
        let exact = |q: &&Profile| q.name.to_lowercase() == needle || q.host.to_lowercase() == needle;
        let near = |q: &&Profile| format!("{} {} {}", q.name, q.host, q.group).to_lowercase().contains(&needle);
        let found = all.iter().find(exact).or_else(|| if needle.contains('@') { None } else { all.iter().find(near) }).cloned();
        if let Some(q) = found.or(target) {
            self.quick.clear();
            *deed = Some(Deed::Open(q));
        }
    }

    /// La shell scelta nelle impostazioni, poi le altre trovate.
    fn shells(&self, ui: &mut Ui, p: &Palette, deed: &mut Option<Deed>) {
        let all = local::shells();
        let first = all.iter().find(|s| s.1 == self.set.shell).or(all.first());
        // Cercando, restano solo quelle che c'entrano.
        let needle = if self.locked() { String::new() } else { self.quick.trim().to_lowercase() };
        let hit = |name: &str| name.to_lowercase().contains(&needle);
        let local = hit(tr("Console locale")) || first.is_some_and(|s| hit(&s.0));
        if !local && !all.iter().any(|s| hit(&s.0)) {
            return;
        }
        shelf(ui, p, if duck::PHONE { tr("Su questo telefono") } else { tr("Su questo computer") }, |ui, wide| {
            let name = first.map_or("", |s| s.0.as_str());
            if local && (Tile { icon: "", sign: '\u{f120}', name: tr("Console locale"), note: name }).show(ui, p, wide).clicked() {
                *deed = Some(Deed::Open(Profile::of(Kind::Local)));
            }
            for (name, command) in all.iter().filter(|s| Some(*s) != first && hit(&s.0)) {
                if (Tile { icon: "", sign: '\u{f489}', name, note: tr("Shell locale") }).show(ui, p, wide).clicked() {
                    *deed = Some(Deed::Open(Profile { command: command.clone(), ..Profile::of(Kind::Local) }));
                }
            }
        });
    }

    fn saved_tiles(&mut self, ui: &mut Ui, p: &Palette, deed: &mut Option<Deed>) {
        let mut all: Vec<Profile> = self.profiles().into_iter().filter(|q| !q.off).collect();
        let needle = self.quick.trim().to_lowercase();
        let mut groups = std::collections::BTreeMap::<String, usize>::new();
        for q in all.iter().filter(|q| !q.group.is_empty()) {
            *groups.entry(q.group.clone()).or_default() += 1;
        }
        groups.retain(|g, _| g.to_lowercase().contains(&needle));
        all.retain(|q| format!("{} {} {}", q.name, q.host, q.group).to_lowercase().contains(&needle));
        if !groups.is_empty() {
            shelf(ui, p, tr("Gruppi"), |ui, wide| {
                for (g, n) in &groups {
                    let note = if *n == 1 { tr("1 connessione").to_string() } else { tf!("{} connessioni", n) };
                    let r = Tile { icon: &self.group_icon(g), sign: '\u{f009}', name: g, note: &note }.show(ui, p, wide);
                    if r.clicked() {
                        *deed = Some(Deed::Gather(g.clone()));
                    }
                    duck::context(&r, |ui| *deed = self.group_menu(ui, g).or(deed.take()));
                }
            });
        }
        if all.is_empty() {
            return;
        }
        let (mut drag, mut edit) = (None, None);
        shelf(ui, p, tr("Connessioni"), |ui, wide| {
            for q in all {
                let note = format!("{} · {}", q.kind.label(), panes::cut(q.place(), 48));
                let r = Tile { icon: &q.icon, sign: '\u{f0c1}', name: &q.name, note: &note }.show(ui, p, wide);
                duck::context(&r, |ui| {
                    if ui.button(tr("Apri")).clicked() {
                        *deed = Some(Deed::Open(q.clone()));
                    }
                    if ui.button(tr("Modifica")).clicked() {
                        edit = Some(q.clone());
                    }
                    if ui.button(tr("Elimina…")).clicked() {
                        self.dialog = Some(super::Dialog::Delete(q.name.clone()));
                    }
                });
                if r.drag_started() && !duck::PHONE {
                    drag = Some(q.name.clone());
                } else if r.clicked() {
                    *deed = Some(Deed::Open(q));
                }
            }
        });
        if let Some(n) = drag {
            self.start_drag(Thing::Saved(n), None, p, ui.ctx());
        }
        if let Some(q) = edit {
            self.edit_connection(q);
        }
    }
}
