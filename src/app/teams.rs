//! La pagina dei gruppi: chi c'è dentro, ciò che il gruppo dà alle sue connessioni, e cosa ci
//! possono fare gli agenti.

use eframe::egui::{self, Align, CentralPanel, Frame, Key, Layout, Margin, Panel, RichText, ScrollArea, Sense, Ui, Vec2, vec2};

use super::settings::Do;
use super::{App, Deed, Page, Safe, Whose};
use crate::duck::{self, Palette};
use crate::form::{self, Options};
use crate::glyphs;
use crate::lang::tr;
use crate::model::{Kind, Profile, Reach, Team};
use crate::tf;

#[derive(Default)]
pub struct Teams {
    /// Il gruppo che si guarda; vuoto: ciò che vale per tutti.
    pub at: String,
    /// Le sue impostazioni mentre si cambiano.
    draft: Option<(String, Team)>,
    page: usize,
    /// Il nome nuovo, mentre lo si scrive.
    name: Option<String>,
    fresh: String,
}

impl Teams {
    /// Smette di rinominare; dice se lo stava facendo.
    pub fn calm(&mut self) -> bool {
        self.name.take().is_some()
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

    pub(super) fn rename_group(&mut self, was: &str, now: &str) {
        let now = now.trim().to_string();
        if now.is_empty() || now == was {
            return;
        }
        if self.groups().contains(&now) {
            return self.info(tr("Nome già usato"), tf!("C'è già un gruppo «{}».", now));
        }
        self.amend(|v| {
            v.profiles.iter_mut().filter(|p| p.group == was).for_each(|p| p.group.clone_from(&now));
            if let Some(x) = v.groups.remove(was) {
                v.groups.insert(now.clone(), x);
            }
            let t = v.teams.remove(was).unwrap_or_default();
            v.teams.insert(now.clone(), t);
            if v.folded.remove(was) {
                v.folded.insert(now.clone());
            }
        });
        if !matches!(&self.safe, Safe::Open(v) if v.data.teams.contains_key(&now)) {
            return;
        }
        self.regroup(was, &now);
        self.teams = Teams { at: now, ..Default::default() };
    }

    /// Le schede aperte seguono il gruppo che ha cambiato nome, o che non c'è più.
    fn regroup(&mut self, was: &str, now: &str) {
        crate::agents::revoke_group(was);
        for t in &mut self.tabs {
            match &mut t.page {
                Page::Term(t) => {
                    for g in [&mut t.group, &mut t.s.profile.group] {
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
        });
        if self.profiles().iter().any(|p| p.group == g) {
            return;
        }
        if let Some(i) = self.tabs.iter().position(|t| matches!(&t.page, Page::Group(x) if x.name == g)) {
            self.close(i);
        }
        self.regroup(g, "");
        self.teams = Teams::default();
    }

    pub(super) fn teams_page(&mut self, ui: &mut Ui, p: &Palette, act: &mut Option<Do>, general: General) {
        let wide = ui.available_width() >= 640.0;
        let all = self.groups();
        if !self.teams.at.is_empty() && !all.contains(&self.teams.at) {
            self.teams = Teams::default();
        }
        if wide {
            let frame = Frame::new().fill(p.bg_sidebar).inner_margin(Margin::same(12));
            Panel::left(egui::Id::unique("gruppi")).exact_size(210.0).resizable(false).frame(frame).show(ui, |ui| self.team_list(ui, p, &all));
        }
        CentralPanel::default().frame(Frame::new().fill(p.bg_content).inner_margin(Margin { left: if wide { 22 } else { 14 }, right: 6, top: 8, bottom: 8 })).show(ui, |ui| {
            ScrollArea::vertical().id_salt(("gruppo", self.teams.at.clone())).auto_shrink(false).show(ui, |ui| {
                // La barra di scorrimento ha il suo posto, a destra dei riquadri.
                ui.set_max_width((ui.available_width() - 14.0).min(640.0));
                if !wide {
                    if self.teams.at.is_empty() {
                        self.team_list(ui, p, &all);
                        ui.add_space(12.0);
                    } else if duck::back(ui, p) {
                        self.teams = Teams::default();
                        return;
                    }
                }
                if self.teams.at.is_empty() { general(self, ui, act) } else { self.team_page(ui, p, act) }
                ui.add_space(24.0);
            });
        });
    }

    fn team_list(&mut self, ui: &mut Ui, p: &Palette, all: &std::collections::BTreeSet<String>) {
        ui.spacing_mut().item_spacing.y = 3.0;
        let saved = self.profiles();
        let mut pick = None;
        for g in std::iter::once("").chain(all.iter().map(String::as_str)) {
            let (r, resp) = ui.allocate_exact_size(vec2(ui.available_width(), 40.0), Sense::click());
            let name = if g.is_empty() { tr("Tutti i gruppi") } else { g };
            let on = self.teams.at == g;
            resp.widget_info(|| egui::WidgetInfo::selected(egui::Role::Button, true, on, name));
            let bg = if on { p.chosen } else if resp.hovered() || resp.has_focus() { p.bg_hover } else { egui::Color32::TRANSPARENT };
            ui.painter().rect_filled(r, duck::ROW, bg);
            let at = egui::Rect::from_center_size(r.left_center() + vec2(20.0, 0.0), Vec2::splat(18.0));
            if g.is_empty() || !glyphs::paint(ui, &self.group_icon(g), at) {
                ui.painter().text(at.center(), egui::Align2::CENTER_CENTER, if g.is_empty() { '\u{f013}' } else { '\u{f009}' }, egui::FontId::proportional(14.0), p.accent);
            }
            let note = if g.is_empty() { tr("Come si aprono").to_string() } else {
                let n = saved.iter().filter(|q| q.group == g).count();
                let (live, _) = self.group_state(g);
                if live > 0 { tf!("{}, aperte {}", count(n), live) } else { count(n) }
            };
            let mut t = ui.new_child(egui::UiBuilder::new().id_salt(("gruppo", g)).max_rect(r.with_min_x(r.left() + 38.0).shrink2(vec2(2.0, 4.0))).layout(Layout::top_down(Align::Min)));
            t.spacing_mut().item_spacing.y = 0.0;
            t.add(egui::Label::new(RichText::new(name).size(12.5)).truncate().selectable(false));
            t.add(egui::Label::new(RichText::new(note).size(11.0).color(p.label_2)).truncate().selectable(false));
            if resp.clicked() {
                pick = Some(g.to_string());
            }
        }
        if let Some(g) = pick {
            self.teams = Teams { at: g, ..Default::default() };
        }
        ui.add_space(8.0);
        if matches!(self.safe, Safe::Open(_)) {
            let r = ui.add(duck::field(&mut self.teams.fresh).hint_text(tr("Nuovo gruppo")).desired_width(f32::INFINITY));
            let enter = r.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter));
            let name = self.teams.fresh.trim().to_string();
            if !name.is_empty() && (duck::soft(ui, tr("Crea")).clicked() || enter) {
                if !all.contains(&name) {
                    self.save_team(&name, Team::default());
                }
                self.teams = Teams { at: name, ..Default::default() };
            }
        }
    }

    fn team_page(&mut self, ui: &mut Ui, p: &Palette, act: &mut Option<Do>) {
        let g = self.teams.at.clone();
        ui.spacing_mut().item_spacing.y = 8.0;
        let open = matches!(self.safe, Safe::Open(_));
        // Nome e azioni
        let mut rename = None;
        match &mut self.teams.name {
            Some(n) => drop(ui.horizontal(|ui| {
                let r = ui.add(duck::field(n).desired_width(200.0));
                let enter = r.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter));
                if duck::primary(ui, p, tr("Rinomina")).clicked() || enter {
                    rename = Some(Some(n.clone()));
                }
                if duck::soft(ui, tr("Annulla")).clicked() {
                    rename = Some(None);
                }
            })),
            None => {
                ui.label(RichText::new(&g).size(17.0));
                let (live, off) = self.group_state(&g);
                let rest = off + self.unopened(&g).len();
                ui.horizontal_wrapped(|ui| {
                    if rest > 0 && duck::primary(ui, p, tr("Apri tutte")).clicked() {
                        *act = Some(Do::Tab(Deed::Gather(g.clone())));
                    }
                    if duck::soft(ui, tr("Shell comune")).clicked() {
                        *act = Some(Do::Tab(Deed::Common(g.clone())));
                    }
                    if live > 0 && duck::soft(ui, tr("Disconnetti")).clicked() {
                        *act = Some(Do::Tab(Deed::Disconnect(g.clone())));
                    }
                    if duck::soft(ui, tr("Icona…")).clicked() {
                        *act = Some(Do::Icon(Whose::Group(g.clone())));
                    }
                    if open && duck::soft(ui, tr("Rinomina…")).clicked() {
                        self.teams.name = Some(g.clone());
                    }
                    if open && duck::soft(ui, tr("Elimina…")).clicked() {
                        self.dialog = Some(super::Dialog::DropGroup(g.clone()));
                    }
                });
            }
        }
        match rename {
            Some(Some(n)) => {
                self.teams.name = None;
                return self.rename_group(&g, &n);
            }
            Some(None) => self.teams.name = None,
            None => {}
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
        if self.teams.draft.as_ref().is_none_or(|d| d.0 != g) {
            self.teams.draft = Some((g.clone(), saved.clone()));
        }
        let Teams { draft: Some((_, t)), page, .. } = &mut self.teams else { return };
        // Ciò che si sceglie altrove nella pagina non deve tornare com'era salvando.
        t.agents = saved.agents;
        form::access(ui, p, &mut t.base);
        form::options(ui, p, &mut t.base, &mut Options { page, jumps, base: None });
        let dirty = *t != saved;
        let next = t.clone();
        let bad = next.base.way() != crate::model::Way::Direct && Profile { host: "x".into(), ..next.base.clone() }.problem().is_some();
        ui.horizontal(|ui| {
            if ui.add_enabled_ui(dirty && !bad, |ui| duck::primary(ui, p, tr("Salva"))).inner.clicked() {
                self.save_team(&g, next);
            }
            if dirty && duck::soft(ui, tr("Annulla")).clicked() {
                self.teams.draft = None;
            }
            if bad {
                ui.label(RichText::new(tr("Completa la strada: manca da dove passare")).color(p.red));
            } else if dirty {
                duck::caption(ui, p, tr("Non ancora salvate"));
            }
        });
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
                            ui.add(egui::Label::new(RichText::new(q.place()).size(11.0).color(p.label_2)).truncate());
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
        let mut t = self.team(g);
        let mut i = Reach::ALL.iter().position(|r| *r == t.agents).unwrap_or(0);
        let notes = [
            tr("Scegli la durata a ogni richiesta. Il consenso vale solo per l’azione e le sessioni indicate."),
            tr("Gli agenti leggono gli schermi, ma non scrivono e non eseguono."),
            tr("Gli agenti leggono ed eseguono senza chiedere. I comandi che cancellano o spengono si confermano comunque."),
            tr("Nessun agente può usare questo gruppo."),
        ];
        let items: Vec<(String, &str)> = Reach::ALL.iter().zip(notes).map(|(r, n)| (r.label().to_string(), n)).collect();
        duck::segments(ui, p, &items, &mut i);
        duck::caption(ui, p, notes[i]);
        if t.agents == Reach::Ask && duck::soft(ui, tr("Revoca i permessi degli agenti")).clicked() {
            crate::agents::revoke_group(g);
        }
        if Reach::ALL[i] != t.agents {
            crate::agents::revoke_group(g);
            t.agents = Reach::ALL[i];
            self.save_team(g, t);
        }
    }
}

fn title(ui: &mut Ui, p: &Palette, text: &str) {
    ui.add_space(10.0);
    ui.label(RichText::new(text.to_uppercase()).size(11.0).color(p.label_3));
}

fn card(ui: &mut Ui, p: &Palette, add: impl FnOnce(&mut Ui)) {
    Frame::new().fill(p.bg_field_alt).stroke(egui::Stroke::new(1.0_f32, p.separator)).corner_radius(duck::PANEL).inner_margin(Margin::symmetric(14, 10)).show(ui, |ui| {
        ui.set_width(ui.available_width());
        add(ui);
    });
}
