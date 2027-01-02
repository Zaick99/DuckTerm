//! La pagina dei gruppi: chi c'è dentro, ciò che il gruppo dà alle sue connessioni, e cosa ci
//! possono fare gli agenti.

use eframe::egui::{self, Align, CentralPanel, Frame, Key, Layout, Margin, Panel, RichText, ScrollArea, Sense, Ui, Vec2, vec2};

use super::settings::Do;
use super::{App, Deed, Page, Safe, Whose};
use crate::duck::{self, Palette};
use crate::form::{self, Options};
use crate::glyphs;
use crate::lang::tr;
use crate::motion;
use crate::model::{Kind, Profile, Reach, Team};
use crate::tf;

#[derive(Default)]
pub struct Teams {
    /// Il gruppo che si guarda; vuoto: ciò che vale per tutti.
    pub at: String,
    /// Le sue impostazioni mentre si cambiano.
    draft: Option<Profile>,
    leaving: bool,
    page: usize,
    /// Il nome e la descrizione nuovi, mentre li si scrive.
    name: Option<(String, String)>,
    fresh: Option<Fresh>,
    /// La pagina vista per ultima, e da che lato è arrivata.
    turn: (u8, f32),
}

/// Un gruppo che si sta creando: prima come si chiama, poi la sua icona.
#[derive(Default)]
struct Fresh {
    name: String,
    about: String,
    icon: String,
    filter: String,
    second: bool,
    focus: bool,
    error: Option<&'static str>,
    /// Lo si vuole per la connessione che si sta scrivendo: creato, si torna lì.
    then: bool,
}

impl Teams {
    pub(super) fn dirty(&self) -> bool {
        self.draft.is_some() || self.name.is_some() || self.fresh.is_some()
    }

    fn discard(&mut self) {
        *self = Teams { turn: self.turn, ..Default::default() };
    }

    /// Indietro ed Esc chiedono conferma prima di scartare le modifiche.
    pub fn calm(&mut self) -> bool {
        let dirty = self.dirty();
        match &mut self.fresh {
            Some(f) if f.second => f.second = false,
            Some(_) => self.fresh = None,
            None if self.at.is_empty() => return false,
            None if dirty => self.leaving = !self.leaving,
            None => self.discard(),
        }
        true
    }

    /// La creazione dalla pagina Connessioni non sostituisce la bozza aperta.
    pub fn begin(&mut self, then: bool) {
        self.fresh.get_or_insert_with(|| Fresh { focus: true, ..Default::default() }).then = then;
    }

    fn invalid_network(&self) -> bool {
        self.draft.as_ref().is_some_and(|base| base.way() != crate::model::Way::Direct && Profile { host: "x".into(), ..base.clone() }.problem().is_some())
    }

    fn bar(&mut self, ui: &mut Ui, p: &Palette, open: bool) -> bool {
        let dirty = self.dirty();
        self.leaving &= dirty;
        let bad = self.invalid_network();
        if self.leaving {
            ui.label(tr("Ci sono modifiche non salvate."));
        } else if bad {
            ui.label(RichText::new(tr("Completa Network: manca da dove passare")).color(p.red));
        } else if dirty {
            duck::caption(ui, p, tr("Non ancora salvate"));
        }
        let narrow = ui.available_width() < 480.0;
        let mut save = false;
        ui.horizontal(|ui| {
            ui.set_min_height(duck::HEIGHT);
            let say = if self.leaving { tr("Continua a modificare") } else { tr("Indietro") };
            let back = if narrow { duck::icon_button(ui, p, '\u{ea9b}', say, false) } else { duck::soft_with(ui, Some('\u{ea9b}'), say) };
            if back.clicked() {
                self.calm();
                return;
            }
            if open {
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    save = ui.add_enabled_ui(dirty && !bad, |ui| duck::primary_with(ui, p, Some('\u{eb4b}'), tr("Salva"))).inner.clicked();
                    if self.leaving && duck::danger_with(ui, p, Some('\u{ea81}'), if narrow { tr("Scarta") } else { tr("Scarta le modifiche") }).clicked() {
                        self.discard();
                    }
                });
            }
        });
        save
    }

    fn turned(&mut self) -> (u8, f32) {
        let now = match &self.fresh {
            Some(f) => 1 + u8::from(f.second),
            None if self.at.is_empty() => 0,
            None => 3,
        };
        if now != self.turn.0 {
            self.turn = (now, if now > self.turn.0 { 1.0 } else { -1.0 });
        }
        self.turn
    }
}

pub fn count(n: usize) -> String {
    match n {
        0 => tr("vuoto").into(),
        1 => tr("1 connessione").into(),
        n => tf!("{} connessioni", n),
    }
}

/// Le righe che valgono per tutti i gruppi.
type General<'a> = &'a mut dyn FnMut(&mut App, &mut Ui, &mut Option<Do>);

impl App {
    fn team(&self, g: &str) -> Team {
        match &self.safe {
            Safe::Open(v) => v.data.teams.get(g).cloned().unwrap_or_default(),
            _ => Team::default(),
        }
    }

    /// Scrive le impostazioni di un gruppo; quello rimasto senza connessioni resta in elenco.
    fn save_team(&mut self, g: &str, t: Team) {
        self.amend(|v| drop(v.teams.insert(g.into(), t)));
    }

    /// Nome, descrizione e accesso si salvano insieme, senza sovrascrivere i permessi già applicati.
    fn commit_team(&mut self) {
        let g = self.teams.at.clone();
        let mut team = self.team(&g);
        if let Some(base) = &self.teams.draft {
            team.base.clone_from(base);
        }
        if let Some((name, about)) = &self.teams.name {
            let now = name.trim().to_owned();
            if now.is_empty() {
                return self.info(tr("Nome e descrizione"), tr("Scrivi un nome."));
            }
            team.about = about.trim().into();
            if now != g {
                return self.rename_group(&g, now, team);
            }
        }
        self.save_team(&g, team.clone());
        if self.team(&g) == team {
            self.teams.draft = None;
            self.teams.name = None;
            self.teams.leaving = false;
        }
    }

    fn rename_group(&mut self, was: &str, now: String, team: Team) {
        if self.groups().contains(&now) {
            return self.info(tr("Nome già usato"), tf!("C'è già un gruppo «{}».", now));
        }
        self.amend(|v| {
            v.profiles.iter_mut().filter(|p| p.group == was).for_each(|p| p.group.clone_from(&now));
            if let Some(x) = v.groups.remove(was) {
                v.groups.insert(now.clone(), x);
            }
            v.teams.remove(was);
            v.teams.insert(now.clone(), team);
            if v.folded.remove(was) {
                v.folded.insert(now.clone());
            }
            v.restar(crate::vault::Fav::Group, was, &now);
        });
        if !matches!(&self.safe, Safe::Open(v) if v.data.teams.contains_key(&now)) {
            return;
        }
        crate::agents::rename_group(was, &now);
        self.regroup(was, &now);
        self.teams = Teams { at: now, turn: self.teams.turn, ..Default::default() };
    }

    /// Le schede aperte seguono il gruppo che ha cambiato nome, o che non c'è più.
    fn regroup(&mut self, was: &str, now: &str) {
        for t in &mut self.tabs {
            match &mut t.page {
                Page::Term(t) => {
                    for g in [&mut t.group, &mut t.s.profile.group].into_iter().chain(&mut t.leads) {
                        if g == was {
                            *g = now.into();
                        }
                    }
                }
                Page::Group(g) if g.name == was && !now.is_empty() => g.name = now.into(),
                _ => {}
            }
        }
        self.closed.iter_mut().filter(|p| p.group == was).for_each(|p| p.group = now.into());
        if self.form.p.group == was {
            self.form.p.group = now.into();
        }
    }

    pub(super) fn delete_group(&mut self, g: &str) {
        self.amend(|v| {
            v.profiles.iter_mut().filter(|p| p.group == g).for_each(|p| p.group.clear());
            v.groups.remove(g);
            v.teams.remove(g);
            v.folded.remove(g);
            v.restar(crate::vault::Fav::Group, g, "");
        });
        if self.profiles().iter().any(|p| p.group == g) {
            return;
        }
        if let Some(i) = self.tabs.iter().position(|t| matches!(&t.page, Page::Group(x) if x.name == g)) {
            self.close(i);
        }
        crate::agents::revoke_group(g);
        self.regroup(g, "");
        self.teams = Teams::default();
    }

    pub(super) fn teams_page(&mut self, ui: &mut Ui, p: &Palette, act: &mut Option<Do>, general: General) {
        let all = self.groups();
        if !self.teams.at.is_empty() && !all.contains(&self.teams.at) {
            self.teams = Teams { turn: self.teams.turn, ..Default::default() };
        }
        let (page, side) = self.teams.turned();
        let pad = duck::margin(ui.available_width());
        if page != 0 {
            Panel::bottom(egui::Id::unique("azioni del gruppo")).frame(Frame::new().fill(p.bg_content).inner_margin(Margin::symmetric(0, 8))).show(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.add_space(pad);
                    ui.vertical(|ui| {
                        ui.set_width((ui.available_width() - pad).max(120.0));
                        if page != 3 {
                            self.team_new_bar(ui, p, &all);
                        } else if self.teams.bar(ui, p, matches!(self.safe, Safe::Open(_))) {
                            self.commit_team();
                        }
                    });
                });
            });
        }
        if page == 3 && self.teams.at.is_empty() {
            return;
        }
        CentralPanel::default().frame(Frame::new().fill(p.bg_content)).show(ui, |ui| {
            ScrollArea::vertical().id_salt(("gruppo", page, self.teams.at.clone())).auto_shrink(false).show(ui, |ui| {
                ui.horizontal_top(|ui| {
                    ui.spacing_mut().item_spacing.x = 0.0;
                    ui.add_space(pad);
                    ui.vertical(|ui| {
                        ui.set_width((ui.available_width() - pad).max(120.0));
                        ui.spacing_mut().item_spacing = vec2(8.0, 8.0);
                        ui.add_space(8.0);
                        let from = motion::mark(ui);
                        match page {
                            0 => {
                                self.team_list(ui, p, &all, act);
                                ui.add_space(8.0);
                                general(self, ui, act);
                            }
                            1 | 2 => self.team_new(ui, p, &all),
                            _ => self.team_page(ui, p, act),
                        }
                        motion::enter(ui, egui::Id::unique("pagina dei gruppi"), u64::from(page), from, vec2(36.0 * side, 0.0), 0.0);
                        ui.add_space(24.0);
                    });
                });
            });
        });
    }

    /// I gruppi in righe da due, e il tasto per crearne.
    fn team_list(&mut self, ui: &mut Ui, p: &Palette, all: &std::collections::BTreeSet<String>, act: &mut Option<Do>) {
        let saved = self.profiles();
        let open = matches!(self.safe, Safe::Open(_));
        let mut fresh = false;
        if all.is_empty() {
            ui.vertical_centered(|ui| {
                ui.add_space(16.0);
                let (r, _) = ui.allocate_exact_size(Vec2::splat(64.0), Sense::hover());
                super::pics::art(ui, p, super::pics::Art::Groups, r);
                ui.add_space(8.0);
                if self.locked() {
                    // I gruppi possono esserci: finché è chiusa non si sa.
                    ui.label(RichText::new(tr("Cassaforte chiusa")).font(duck::display(duck::BODY)));
                    duck::caption(ui, p, tr("Per usare le connessioni salvate serve la password."));
                    ui.add_space(8.0);
                    if duck::primary_with(ui, p, Some('\u{eb74}'), tr("Sblocca")).clicked() {
                        self.show_vault();
                    }
                    return;
                }
                ui.label(RichText::new(tr("Ancora nessun gruppo")).font(duck::display(duck::BODY)));
                duck::caption(ui, p, tr("Metti insieme le macchine che comandi insieme: si aprono con un clic e ricevono gli stessi comandi."));
                ui.add_space(8.0);
                fresh = duck::primary_with(ui, p, Some('\u{ea60}'), tr("Nuovo gruppo")).clicked();
            });
        } else {
            ui.horizontal(|ui| {
                ui.set_min_height(duck::HEIGHT);
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    fresh = duck::primary_with(ui, p, Some('\u{ea60}'), tr("Nuovo gruppo")).clicked();
                    ui.with_layout(Layout::left_to_right(Align::Center), |ui| drop(duck::caption(ui, p, &if all.len() == 1 { tr("1 gruppo").to_string() } else { tf!("{} gruppi", all.len()) })));
                });
            });
        }
        if fresh {
            match self.safe {
                Safe::Open(_) => self.teams.begin(false),
                // Un gruppo si ricorda nella cassaforte: prima va creata.
                Safe::None => *act = Some(Do::Create),
                _ => self.tell(super::pics::Art::Vault, tr("Cassaforte chiusa"), tr("Sblocca o crea la cassaforte per dare impostazioni al gruppo.")),
            }
        }
        let mut pick = None;
        duck::pairs(ui, |ui, wide| {
            for (n, g) in all.iter().enumerate() {
                let from = motion::mark(ui);
                let (r, resp, k) = duck::card(ui, p, vec2(wide, 78.0), false, g, Sense::click());
                let tile = egui::Rect::from_center_size(r.left_center() + vec2(38.0, 0.0), Vec2::splat(46.0 + 3.0 * k));
                emblem(ui, p, &self.group_icon(g), tile);
                let members = count(saved.iter().filter(|q| q.group == *g).count());
                let (live, _) = self.group_state(g);
                let state = if live > 0 { tf!("{}, aperte {}", members, live) } else { members };
                let about = self.team(g).about;
                let room = r.right() - tile.right() - 46.0;
                let detail = if about.is_empty() { state } else { format!("{state} · {about}") };
                let resp = resp.on_hover_text(&detail);
                let rows = [(g.as_str(), duck::BODY, -10.0, p.label), (detail.as_str(), duck::NOTE, 11.0, p.label_2)];
                for (text, size, y, c) in rows {
                    let l = duck::line(ui, text, size, c, room);
                    ui.painter().galley(tile.right_center() + vec2(13.0, y - l.size().y / 2.0), l, c);
                }
                if live > 0 {
                    duck::mark(ui, tile.right_top() + vec2(-2.0, 2.0), 9.0, p.green);
                }
                duck::arrow(ui, r.right_center() - vec2(20.0 - 4.0 * k, 0.0), 0.0, p.label_3.lerp_to_gamma(p.accent, k));
                motion::enter(ui, egui::Id::unique(("scheda del gruppo", g)), 0, from, vec2(0.0, 14.0), 0.03 * n.min(10) as f64);
                if resp.clicked() {
                    pick = Some(g.clone());
                }
                duck::context(&resp, |ui| {
                    if let Some(d) = self.group_menu(ui, g) {
                        *act = Some(Do::Tab(d));
                    }
                    ui.separator();
                    if duck::item(ui, '\u{ea73}', tr("Modifica"), "").clicked() {
                        pick = Some(g.clone());
                    }
                    if duck::item(ui, '\u{eb2a}', tr("Icona del gruppo…"), "").clicked() {
                        *act = Some(Do::Icon(Whose::Group(g.clone())));
                    }
                    if open && duck::item_danger(ui, '\u{ea81}', tr("Elimina…"), "").clicked() {
                        self.dialog = Some(super::Dialog::DropGroup(g.clone()));
                    }
                });
            }
        });
        if let Some(g) = pick {
            self.teams = Teams { at: g, turn: self.teams.turn, ..Default::default() };
        }
    }

    /// La creazione guidata: nome e descrizione, poi l'icona. In cima si vede il gruppo prendere forma.
    fn team_new(&mut self, ui: &mut Ui, p: &Palette, all: &std::collections::BTreeSet<String>) {
        let Some(f) = &mut self.teams.fresh else { return };
        ui.spacing_mut().item_spacing.y = duck::GAP;
        ui.vertical_centered(|ui| {
            ui.label(RichText::new(tr("Nuovo gruppo")).font(duck::display(duck::BODY)));
            duck::steps(ui, p, &[tr("Nome"), tr("Icona")], usize::from(f.second));
        });
        let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 84.0), Sense::hover());
        ui.painter().rect(r, duck::CARD, p.bg_field_alt, egui::Stroke::new(1.0_f32, duck::alpha(p.accent, 0x60)), egui::StrokeKind::Inside);
        let tile = egui::Rect::from_center_size(r.left_center() + vec2(44.0, 0.0), Vec2::splat(54.0));
        let from = motion::mark(ui);
        emblem(ui, p, &f.icon, tile);
        // Un'icona nuova cade al suo posto.
        let key = f.icon.bytes().fold(7_u64, |n, b| n.wrapping_mul(31).wrapping_add(u64::from(b)));
        motion::enter(ui, egui::Id::unique("icona del gruppo nuovo"), key, from, vec2(0.0, -12.0), 0.0);
        let name = if f.name.trim().is_empty() { tr("Il tuo gruppo") } else { f.name.trim() };
        let about = if f.about.trim().is_empty() { tr("A cosa serve") } else { f.about.trim() };
        for (text, size, y, c) in [(name, duck::BODY, -10.0, p.label), (about, duck::NOTE, 11.0, p.label_2)] {
            let g = duck::line(ui, text, size, c, r.right() - tile.right() - 28.0);
            ui.painter().galley(tile.right_center() + vec2(14.0, y - g.size().y / 2.0), g, c);
        }
        let mut on = false;
        if f.second {
            // Fino alla barra dei tasti, senza far scorrere anche la pagina.
            let tall = (ui.ctx().content_rect().bottom() - ui.cursor().top() - 190.0).clamp(150.0, 420.0);
            duck::section(ui, p, '\u{eb2a}', tr("Scegli l'icona"), |ui| {
                let r = ui.add(form::edit(&mut f.filter, tr("Cerca: ubuntu, cisco, database…")));
                if std::mem::take(&mut f.focus) {
                    r.request_focus();
                }
                if let Some(id) = glyphs::pick(ui, p, &f.filter, &f.icon, tall) {
                    // Premuta di nuovo si toglie: vale quella delle sue macchine.
                    f.icon = if f.icon == id { String::new() } else { id.into() };
                }
            });
        } else {
            duck::section(ui, p, '\u{ea73}', tr("Come si chiama"), |ui| {
                let mut enter = false;
                form::line(ui, p, tr("Nome"), |ui| {
                    let r = ui.add(form::edit(&mut f.name, tr("Switch di accesso")));
                    if std::mem::take(&mut f.focus) {
                        r.request_focus();
                    }
                    if r.changed() {
                        f.error = None;
                    }
                    enter |= r.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter));
                });
                form::line(ui, p, tr("Descrizione (facoltativa)"), |ui| {
                    let r = ui.add(form::edit(&mut f.about, tr("Gli switch del secondo piano")));
                    enter |= r.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter));
                });
                on = enter;
            });
        }
        if on {
            self.next_new(all);
        }
    }

    /// La barra della creazione guidata, sempre in vista.
    fn team_new_bar(&mut self, ui: &mut Ui, p: &Palette, all: &std::collections::BTreeSet<String>) {
        let Some(f) = &self.teams.fresh else { return };
        let (second, error) = (f.second, f.error);
        if let Some(e) = error {
            ui.label(RichText::new(e).color(p.red));
        }
        ui.set_width(ui.available_width());
        ui.horizontal(|ui| {
            ui.set_min_height(duck::HEIGHT);
            if duck::soft_with(ui, Some('\u{ea9b}'), tr("Indietro")).clicked() {
                self.leave_new();
            }
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if if second { duck::primary_with(ui, p, Some('\u{eab2}'), tr("Crea gruppo")) } else { duck::primary(ui, p, tr("Continua")) }.clicked() {
                    self.next_new(all);
                }
            });
        });
    }

    /// Avanti di un passo; dall'ultimo, il gruppo c'è.
    fn next_new(&mut self, all: &std::collections::BTreeSet<String>) {
        let Some(f) = &mut self.teams.fresh else { return };
        f.error = if f.name.trim().is_empty() { Some(tr("Scrivi un nome.")) } else if all.contains(f.name.trim()) { Some(tr("Nome già usato")) } else { None };
        if f.error.is_some() {
            (f.second, f.focus) = (false, true);
        } else if f.second {
            self.create_group();
        } else {
            (f.second, f.focus) = (true, !duck::PHONE);
        }
    }

    /// Indietro di un passo; dal primo, a dove lo si era chiesto.
    fn leave_new(&mut self) {
        let then = self.teams.fresh.as_ref().is_some_and(|f| f.then && !f.second);
        self.teams.calm();
        if then {
            let group = self.form.p.group.clone();
            self.group_made(&group);
        }
    }

    fn create_group(&mut self) {
        let Some(f) = self.teams.fresh.take() else { return };
        let name = f.name.trim().to_string();
        self.amend(|v| {
            v.teams.insert(name.clone(), Team { about: f.about.trim().into(), ..Default::default() });
            if !f.icon.is_empty() {
                v.groups.insert(name.clone(), f.icon.clone());
            }
        });
        // Non scritto: si resta qui, con ciò che si era messo.
        if !matches!(&self.safe, Safe::Open(v) if v.data.teams.contains_key(&name)) {
            self.teams.fresh = Some(f);
        } else if f.then {
            self.group_made(&name);
        } else {
            self.teams.at = name;
        }
    }

    fn team_page(&mut self, ui: &mut Ui, p: &Palette, act: &mut Option<Do>) {
        let g = self.teams.at.clone();
        ui.spacing_mut().item_spacing.y = 8.0;
        let open = matches!(self.safe, Safe::Open(_));
        // Nome e azioni
        let mut enter = false;
        let mut cancel = false;
        match &mut self.teams.name {
            Some((n, about)) => duck::section(ui, p, '\u{ea73}', tr("Nome e descrizione"), |ui| {
                for (label, text, hint) in [(tr("Nome"), n, ""), (tr("Descrizione (facoltativa)"), about, tr("Gli switch del secondo piano"))] {
                    form::line(ui, p, label, |ui| {
                        let r = ui.add(form::edit(text, hint));
                        enter |= r.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter));
                    });
                }
                cancel = duck::soft(ui, tr("Annulla")).clicked();
            }),
            None => {
                let (live, off) = self.group_state(&g);
                let rest = off + self.unopened(&g).len();
                let about = self.team(&g).about;
                ui.horizontal(|ui| {
                    let (r, resp) = ui.allocate_exact_size(Vec2::splat(64.0), Sense::click());
                    resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, tr("Icona del gruppo…")));
                    let k = duck::hover(ui, &resp);
                    emblem(ui, p, &self.group_icon(&g), r.shrink(3.0 - 3.0 * k));
                    if resp.on_hover_text(tr("Icona del gruppo…")).on_hover_cursor(egui::CursorIcon::PointingHand).clicked() {
                        *act = Some(Do::Icon(Whose::Group(g.clone())));
                    }
                    ui.vertical(|ui| {
                        ui.spacing_mut().item_spacing.y = duck::GAP;
                        ui.add_space(if about.is_empty() { 16.0 } else { 8.0 });
                        ui.add(egui::Label::new(RichText::new(&g).font(duck::display(duck::BODY))).truncate());
                        if !about.is_empty() {
                            ui.label(RichText::new(&about).color(p.label_2));
                        }
                    });
                });
                ui.horizontal_wrapped(|ui| {
                    if rest > 0 && duck::primary_with(ui, p, Some('\u{eb9e}'), tr("Apri tutte")).clicked() {
                        *act = Some(Do::Tab(Deed::Gather(g.clone())));
                    }
                    if duck::soft_with(ui, Some('\u{ea85}'), tr("Shell comune")).clicked() {
                        *act = Some(Do::Tab(Deed::Common(g.clone())));
                    }
                    if live > 0 && duck::soft_with(ui, Some('\u{ead0}'), tr("Disconnetti")).clicked() {
                        *act = Some(Do::Tab(Deed::Disconnect(g.clone())));
                    }
                    if open && duck::soft_with(ui, Some('\u{ea73}'), tr("Modifica")).clicked() {
                        self.teams.name = Some((g.clone(), about));
                    }
                    if open && duck::danger_with(ui, p, Some('\u{ea81}'), tr("Elimina…")).clicked() {
                        self.dialog = Some(super::Dialog::DropGroup(g.clone()));
                    }
                });
            }
        }
        if cancel {
            self.teams.name = None;
        } else if enter && !self.teams.invalid_network() {
            return self.commit_team();
        }
        if !open {
            duck::caption(ui, p, tr("Sblocca o crea la cassaforte per dare impostazioni al gruppo."));
            return;
        }
        self.team_members(ui, p, &g);
        self.team_agents(ui, p, &g);

        title(ui, p, tr("Impostazioni del gruppo"));
        duck::caption(ui, p, tr("Valgono per tutte le sue connessioni, dove queste non hanno una scelta loro. Si applicano dalla prossima apertura."));
        let saved = self.team(&g);
        let jumps: Vec<String> = self.profiles().into_iter().filter(|q| q.kind == Kind::Ssh).map(|q| q.name).collect();
        let Teams { draft, page, .. } = &mut self.teams;
        let mut base = draft.take().unwrap_or_else(|| saved.base.clone());
        duck::section(ui, p, '\u{eb11}', tr("Accesso"), |ui| form::access(ui, p, &mut base));
        duck::section(ui, p, '\u{eb51}', tr("Avanzate"), |ui| form::options(ui, p, &mut base, &mut Options { page, jumps, base: None }));
        *draft = (base != saved.base).then_some(base);
    }

    fn team_members(&mut self, ui: &mut Ui, p: &Palette, g: &str) {
        title(ui, p, tr("Connessioni"));
        let all = self.profiles();
        let (mut change, mut drop_it, mut add): (Option<String>, Option<String>, Option<String>) = (None, None, None);
        card(ui, p, |ui| {
            for q in all.iter().filter(|q| q.group == g) {
                ui.horizontal(|ui| {
                    let (r, _) = ui.allocate_exact_size(Vec2::splat(18.0), Sense::hover());
                    if !glyphs::paint(ui, &q.icon, r) {
                        ui.painter().text(r.center(), egui::Align2::CENTER_CENTER, '\u{f0c1}', egui::FontId::proportional(12.0), p.label_2);
                    }
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if duck::small(ui, tr("Togli")).on_hover_text(tr("La connessione resta salvata, senza gruppo")).clicked() {
                            drop_it = Some(q.name.clone());
                        }
                        if q.kind != Kind::Local {
                            let tip = tr("Acceso: prende le impostazioni del gruppo. Spento: fa da sé");
                            if duck::switch(ui, p, !q.alone, 16.0, &q.name).on_hover_text(tip).clicked() {
                                change = Some(q.name.clone());
                            }
                            duck::caption(ui, p, if q.alone { tr("fa da sé") } else { tr("usa il gruppo") });
                        }
                        ui.with_layout(Layout::left_to_right(Align::Center), |ui| {
                            ui.add(egui::Label::new(&q.name).truncate());
                            ui.add(egui::Label::new(RichText::new(q.endpoint()).size(duck::NOTE).color(p.label_2)).truncate());
                        });
                    });
                });
            }
            let others: Vec<&Profile> = all.iter().filter(|q| q.group != g).collect();
            if !others.is_empty() {
                duck::combo("aggiungi al gruppo").width(200.0).selected_text(tr("Aggiungi una connessione…")).show_ui(ui, |ui| {
                    for q in others {
                        let label = if q.group.is_empty() { q.name.clone() } else { format!("{} ({})", q.name, q.group) };
                        if duck::option(ui, false, &label).clicked() {
                            add = Some(q.name.clone());
                        }
                    }
                });
            } else if all.iter().all(|q| q.group != g) {
                duck::caption(ui, p, tr("Le connessioni si aggiungono dalla pagina Connessioni."));
            }
        });
        if let Some(n) = change {
            self.amend(|v| v.profiles.iter_mut().filter(|q| q.name == n).for_each(|q| q.alone = !q.alone));
        }
        // Il gruppo resta anche se era l'ultima.
        for (n, to) in [(drop_it, ""), (add, g)] {
            let Some(n) = n else { continue };
            self.amend(|v| {
                v.teams.entry(g.into()).or_default();
                v.profiles.iter_mut().filter(|q| q.name == n).for_each(|q| q.group = to.into());
            });
            if self.form.from.as_ref() == Some(&n) {
                self.form.p.group = to.into();
            }
        }
    }

    fn team_agents(&mut self, ui: &mut Ui, p: &Palette, g: &str) {
        title(ui, p, tr("Agenti AI nelle schede di questo gruppo"));
        duck::caption(ui, p, tr("Le modifiche ai permessi degli agenti hanno effetto immediato."));
        let now = self.team(g).agents;
        let mut i = Reach::ALL.iter().position(|r| *r == now).unwrap_or(0);
        let icons = ['\u{ea6b}', '\u{ea70}', '\u{ea85}', '\u{f00ad}'];
        let items: Vec<(char, &str)> = icons.into_iter().zip(Reach::ALL.iter().map(|r| r.label())).collect();
        duck::choose(ui, p, "agenti", &items, &mut i);
        duck::caption(ui, p, self.reach_note(Reach::ALL[i]));
        if now == Reach::Ask && duck::soft(ui, tr("Revoca i permessi degli agenti")).clicked() {
            crate::agents::revoke_group(g);
        }
        self.set_reach(g, Reach::ALL[i]);
    }

    /// Cambiato ciò che possono fare gli agenti, i permessi dati prima non valgono più.
    pub(super) fn set_reach(&mut self, g: &str, to: Reach) {
        let mut t = self.team(g);
        if t.agents != to {
            crate::agents::revoke_group(g);
            t.agents = to;
            self.save_team(g, t);
        }
    }

    pub(super) fn reach_note(&self, r: Reach) -> &'static str {
        match r {
            Reach::Ask if !self.set.safe_mode => tr("Safe mode spenta: gli agenti leggono ed eseguono senza chiedere, anche i comandi rischiosi."),
            Reach::Ask => tr("Lo chiede una volta, quando l'agente entra nel gruppo: scegli se vale finché ci resta o per qualche minuto."),
            Reach::Read => tr("Gli agenti leggono gli schermi, ma non scrivono e non eseguono."),
            Reach::Full if self.set.warn_risky_agents => tr("Gli agenti leggono ed eseguono senza chiedere. I comandi che cancellano o spengono si confermano comunque."),
            Reach::Full => tr("Gli agenti leggono ed eseguono senza chiedere, anche i comandi che cancellano o spengono."),
            Reach::Never => tr("Nessun agente può usare questo gruppo."),
        }
    }
}

/// L'icona di un gruppo sul suo fondo, o il segno di tutti se non ne ha.
fn emblem(ui: &Ui, p: &Palette, icon: &str, r: egui::Rect) {
    if glyphs::tone(ui.ctx(), icon).is_some() {
        ui.painter().rect_filled(r, r.height() * 0.24, p.over);
        glyphs::paint(ui, icon, r.shrink(r.height() * 0.2));
    } else {
        duck::plate(ui, p, r, '\u{ebd2}');
    }
}

fn title(ui: &mut Ui, p: &Palette, text: &str) {
    ui.add_space(8.0);
    ui.label(RichText::new(text.to_uppercase()).size(duck::NOTE).color(p.label_3));
}

fn card(ui: &mut Ui, p: &Palette, add: impl FnOnce(&mut Ui)) {
    Frame::new().fill(p.bg_field_alt).stroke(egui::Stroke::new(1.0_f32, p.separator)).corner_radius(duck::PANEL).inner_margin(Margin::symmetric(16, 16)).show(ui, |ui| {
        ui.set_width(ui.available_width());
        add(ui);
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn group_bar_has_back_on_left_and_save_on_right() {
        let ctx = egui::Context::default();
        duck::install(&ctx);
        let mut teams = Teams { at: "web".into(), draft: Some(Profile::default()), ..Default::default() };
        let input = egui::RawInput { screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, vec2(600.0, 320.0))), ..Default::default() };
        let mut output = ctx.run_ui(input, |ui| {
            teams.bar(ui, &duck::palette(true), true);
        });
        output.textures_delta.clear();
        let pos = |text: &str| output.shapes.iter().find_map(|s| match &s.shape {
            egui::Shape::Text(t) if t.galley.text() == text => Some(t.pos.x),
            _ => None,
        }).unwrap();
        assert!(pos(tr("Indietro")) < 150.0 && pos(tr("Salva")) > 450.0);
    }

    #[test]
    fn back_keeps_group_edits_until_discarded() {
        let mut teams = Teams { at: "web".into(), ..Default::default() };
        assert!(!teams.dirty());
        teams.draft = Some(Profile { port: 2222, ..Default::default() });
        assert!(teams.dirty());
        assert!(teams.calm());
        assert!(teams.leaving && teams.at == "web");
        assert!(teams.calm());
        assert!(!teams.leaving && teams.draft.as_ref().unwrap().port == 2222);
        teams.discard();
        assert!(!teams.dirty() && teams.at.is_empty());
    }

    #[test]
    fn creating_from_connection_keeps_group_edits() {
        let mut teams = Teams { at: "web".into(), name: Some(("db".into(), String::new())), ..Default::default() };
        assert!(teams.dirty());
        teams.begin(true);
        assert!(teams.calm());
        assert!(teams.fresh.is_none() && teams.name.unwrap().0 == "db" && teams.at == "web");
        let mut teams = Teams::default();
        teams.begin(false);
        assert!(teams.dirty());
    }
}
