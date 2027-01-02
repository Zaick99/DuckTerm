//! Il pannello dei tunnel accanto a una sessione aperta: si aprono e si chiudono mentre si lavora.

use eframe::egui::{self, Align, DragValue, Frame, Id, Layout, Margin, Rect, RichText, ScrollArea, Sense, Stroke, Ui, UiBuilder, pos2, vec2};

use super::{App, Page, Safe};
use crate::duck::{self, Palette};
use crate::form::{edit, kind_name, line};
use crate::lang::tr;
use crate::model::{Forward, ForwardKind};
use crate::motion;
use crate::session::tunnel::State;
use crate::tf;

#[derive(Default)]
pub struct Links {
    pub open: bool,
    new: Forward,
    /// La porta proposta è già stata scelta fra quelle libere.
    ready: bool,
    /// Tenerlo anche nella connessione salvata.
    keep: bool,
    /// Quelli spenti da qui: si possono riaccendere.
    off: Vec<Forward>,
}

const WIDE: f32 = 380.0;

/// Con chi parla, in una riga.
fn route(f: &Forward) -> String {
    match f.kind {
        ForwardKind::Local => format!("{}:{} → {}:{}", f.bind, f.port, f.target, f.target_port),
        ForwardKind::Remote => tf!("sul server {}:{} → {}:{}", f.bind, f.port, f.target, f.target_port),
        ForwardKind::Dynamic => format!("{}:{}", f.bind, f.port),
    }
}

#[derive(Clone)]
enum Act {
    Open(Forward, bool),
    Shut(u64),
    Forget(usize),
    /// Metterlo o toglierlo dalla connessione salvata.
    Keep(Forward, bool),
}

impl App {
    /// Torna lo spazio che resta al terminale.
    pub(super) fn links(&mut self, ui: &mut Ui, p: &Palette, i: usize, area: Rect) -> Rect {
        let id = self.tabs[i].id;
        let Page::Term(t) = &mut self.tabs[i].page else { return area };
        let tunnels = t.s.shared.tunnels();
        if tunnels.is_none() {
            t.links.open = false;
            t.links.off.clear();
        }
        let k = ui.ctx().animate_bool_with_time_and_easing(Id::unique(("tunnel", id)), t.links.open, 0.2, motion::out);
        if k <= 0.0 {
            return area;
        }
        let wide = if duck::PHONE { area.width() } else { WIDE.min(area.width() * 0.7).round() };
        let edge = area.right() - (wide * k).round();
        t.v.still |= k < 1.0;
        let name = t.s.profile.name.clone();
        let saved: Option<Vec<Forward>> = match &self.safe {
            Safe::Open(v) => v.data.profiles.iter().find(|q| !name.is_empty() && q.name == name).map(|q| q.forwards.clone()),
            _ => None,
        };
        let mut act = None;
        let whole = Rect::from_min_size(pos2(edge, area.top()), vec2(wide, area.height()));
        let mut clip = ui.new_child(UiBuilder::new().id_salt(("tunnel", id)).max_rect(whole));
        clip.set_clip_rect(area.intersect(ui.clip_rect()));
        let ui = &mut clip;
        ui.painter().rect_filled(whole, 0, p.bg_sidebar);
        ui.painter().vline(edge, area.y_range(), Stroke::new(1.0_f32, p.separator));
        let title = t.s.profile.title();
        let l = &mut t.links;
        Frame::new().inner_margin(Margin::symmetric(14, 10)).show(ui, |ui| {
            ui.set_width(wide - 28.0);
            ui.horizontal(|ui| {
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    let (r, x) = ui.allocate_exact_size(vec2(22.0, 22.0), Sense::click());
                    x.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, tr("Chiudi")));
                    super::panes::cross(ui, r.center(), 3.5, if x.hovered() { p.red } else { p.label_2 });
                    if x.clicked() {
                        l.open = false;
                    }
                    ui.with_layout(Layout::left_to_right(Align::Center), |ui| {
                        ui.add(egui::Label::new(RichText::new(tf!("Tunnel di {}", title)).size(duck::BODY)).truncate());
                    });
                });
            });
            ui.add_space(6.0);
            ScrollArea::vertical().auto_shrink([false, true]).show(ui, |ui| {
                let list = tunnels.as_ref().map(|t| t.list()).unwrap_or_default();
                if list.is_empty() && l.off.is_empty() {
                    duck::caption(ui, p, tr("Nessun tunnel aperto."));
                }
                for x in &list {
                    let state = x.state();
                    let (tone, note) = match &state {
                        State::Starting => (p.accent, tr("Mi collego…").to_string()),
                        State::Up => {
                            let (now, all) = x.used();
                            (p.green, if now == 0 { tf!("nessuno lo sta usando, {} in tutto", all) } else { tf!("{} in uso, {} in tutto", now, all) })
                        }
                        State::Failed(e) => (p.red, e.clone()),
                    };
                    let bad = matches!(state, State::Failed(_));
                    row(ui, p, &x.f, tone, &note, bad, true, saved.as_deref(), &mut act, Act::Shut(x.id));
                }
                for (n, f) in l.off.iter().enumerate() {
                    row(ui, p, f, p.label_3, tr("spento"), false, false, saved.as_deref(), &mut act, Act::Forget(n));
                }
                ui.add_space(8.0);
                ui.separator();
                ui.add_space(4.0);
                let kinds = [ForwardKind::Local, ForwardKind::Remote, ForwardKind::Dynamic];
                let mut at = kinds.iter().position(|k| *k == l.new.kind).unwrap_or(0);
                let tips = [tr("Una porta qui che porta a una macchina vista dal server"), tr("Una porta sul server che porta a una macchina vista da qui"), tr("Un proxy SOCKS5 qui: si esce dal server")];
                let items: Vec<(String, &str)> = kinds.iter().zip(tips).map(|(k, t)| (kind_name(*k).to_string(), t)).collect();
                duck::segments(ui, p, &items, &mut at);
                if l.new.kind != kinds[at] {
                    l.new.kind = kinds[at];
                    l.ready = false;
                }
                if !l.ready {
                    let there = |k: ForwardKind| k == ForwardKind::Remote;
                    let from = if l.new.kind == ForwardKind::Dynamic { 1080 } else { 8080 };
                    let taken = |n: u16| list.iter().map(|x| &x.f).chain(&l.off).any(|f| there(f.kind) == there(l.new.kind) && f.port == n);
                    l.new.port = (from..=u16::MAX).find(|n| !taken(*n)).unwrap_or(from);
                    l.ready = true;
                }
                duck::caption(ui, p, tips[at]);
                ui.horizontal_top(|ui| {
                    let there = l.new.kind == ForwardKind::Remote;
                    line(ui, p, if there { tr("Porta sul server") } else { tr("Porta qui") }, |ui| drop(ui.add_sized([86.0, 28.0], DragValue::new(&mut l.new.port).range(1..=65535).speed(0.1))));
                    if l.new.kind != ForwardKind::Dynamic {
                        let room = ui.available_width() - 94.0;
                        ui.allocate_ui(vec2(room, 0.0), |ui| line(ui, p, if there { tr("Verso, visto da qui") } else { tr("Verso, visto dal server") }, |ui| drop(ui.add(edit(&mut l.new.target, "10.0.0.5")))));
                        line(ui, p, tr("Porta"), |ui| drop(ui.add_sized([80.0, 28.0], DragValue::new(&mut l.new.target_port).range(1..=65535).speed(0.1))));
                    }
                });
                if saved.is_some() {
                    duck::check(ui, p, &mut l.keep, tr("Tienilo anche nella connessione salvata"));
                }
                if duck::primary(ui, p, tr("Apri")).clicked() && (l.new.kind == ForwardKind::Dynamic || !l.new.target.trim().is_empty()) {
                    act = Some(Act::Open(l.new.clone(), l.keep && saved.is_some()));
                }
            });
        });
        match act {
            Some(Act::Open(f, keep)) => {
                l.off.retain(|x| *x != f);
                l.ready = false;
                // Uno identico e già aperto basta.
                let up = |t: &crate::session::tunnel::Tunnels| t.list().iter().any(|x| x.f == f && !matches!(x.state(), State::Failed(_)));
                if let Some(t) = tunnels.as_ref().filter(|t| !up(t)) {
                    t.open(f.clone(), |_| ());
                }
                if keep {
                    self.keep_tunnel(&name, f, true);
                }
            }
            Some(Act::Shut(n)) => {
                if let Some(t) = &tunnels {
                    // Uno mai partito non ha niente da riaccendere.
                    if let Some(x) = t.list().iter().find(|x| x.id == n && !l.off.contains(&x.f)) {
                        l.off.push(x.f.clone());
                    }
                    t.shut(n);
                }
            }
            Some(Act::Forget(n)) => drop(l.off.remove(n)),
            Some(Act::Keep(f, on)) => self.keep_tunnel(&name, f, on),
            None => {}
        }
        Rect::from_min_max(area.min, pos2(edge, area.bottom()))
    }

    fn keep_tunnel(&mut self, name: &str, f: Forward, on: bool) {
        self.amend(|v| {
            for q in v.profiles.iter_mut().filter(|q| q.name == name) {
                q.forwards.retain(|x| *x != f);
                if on {
                    q.forwards.push(f.clone());
                }
            }
        });
    }
}

#[expect(clippy::too_many_arguments)]
fn row(ui: &mut Ui, p: &Palette, f: &Forward, tone: egui::Color32, note: &str, bad: bool, on: bool, saved: Option<&[Forward]>, act: &mut Option<Act>, gone: Act) {
    ui.push_id((f.kind == ForwardKind::Remote, f.port, on, &f.target), |ui| {
        ui.horizontal_top(|ui| {
            let room = ui.available_width() - 44.0;
            ui.allocate_ui(vec2(room, 0.0), |ui| {
                ui.vertical(|ui| {
                    ui.set_width(room);
                    ui.spacing_mut().item_spacing.y = 2.0;
                    ui.horizontal(|ui| {
                        let (r, _) = ui.allocate_exact_size(vec2(9.0, 14.0), Sense::hover());
                        duck::mark(ui, r.center(), 8.0, tone);
                        ui.label(kind_name(f.kind));
                    });
                    ui.add(egui::Label::new(RichText::new(route(f)).monospace().size(duck::NOTE)).wrap());
                    ui.label(RichText::new(note).size(duck::NOTE).color(if bad { p.red } else { p.label_2 }));
                    ui.horizontal(|ui| {
                        if let Some(s) = saved {
                            let kept = s.contains(f);
                            if duck::small(ui, if kept { tr("Togli dalla connessione salvata") } else { tr("Salva nella connessione") }).clicked() {
                                *act = Some(Act::Keep(f.clone(), !kept));
                            }
                        }
                        if !on && duck::small(ui, tr("Togli")).clicked() {
                            *act = Some(gone.clone());
                        }
                    });
                })
            });
            ui.with_layout(Layout::right_to_left(Align::TOP), |ui| {
                if duck::switch(ui, p, on, 18.0, &route(f)).clicked() {
                    *act = Some(if on { gone } else { Act::Open(f.clone(), false) });
                }
            });
        });
    });
    ui.add_space(4.0);
}
