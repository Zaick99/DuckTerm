//! Finestre divise in riquadri, e tutto quello che si fa trascinando: riordinare le schede,
//! dividere, spostare, scambiare, staccare, ridimensionare, mettere in un gruppo.

use eframe::egui::{
    self, Color32, Context, CursorIcon, FontId, Frame, Id, Key, LayerId, Margin, Order, Panel, Pos2, Rect, Sense, Stroke, StrokeKind, Ui, UiBuilder, Vec2, pos2, vec2,
};

use super::{App, Page, Tab, Want};
use crate::duck::{self, Palette};
use crate::form::{self, GroupZone};
use crate::glyphs;
use crate::layout::{Node, Side};
use crate::term::Status;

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

/// Cosa si sta trascinando.
#[derive(Clone, PartialEq)]
pub enum Thing {
    Win(u64),
    Pane(u64),
    /// Una connessione dell'elenco, per nome.
    Saved(String),
}

pub struct Drag {
    pub thing: Thing,
    label: String,
    icon: String,
    /// Col dito, finché si resta sulla barra si scorrono le schede.
    left_bar: bool,
}

#[derive(Clone, PartialEq, Debug)]
enum Drop {
    /// Una scheda propria, prima di quella indicata o in fondo.
    Strip(Option<u64>),
    Side(u64, Side),
    Edge(Side),
    Swap(u64),
    Group(String),
}

/// Dove sono finite le cose nell'ultimo fotogramma: serve a capire dove si lascia.
#[derive(Default)]
pub struct Zones {
    pub bar: Option<Rect>,
    pub strip: Vec<(u64, Rect)>,
    content: Option<Rect>,
    panes: Vec<(u64, Rect)>,
    groups: Vec<GroupZone>,
}

const HEAD: f32 = if cfg!(target_os = "android") { 28.0 } else { 22.0 };

/// Nome, stato e icona di una scheda o di un riquadro.
pub fn describe(t: &Tab, p: &Palette) -> (String, Option<Color32>, String) {
    match &t.page {
        Page::Settings => ("Impostazioni".into(), None, String::new()),
        Page::Connect(_) => ("Nuova connessione".into(), None, String::new()),
        Page::Group(g) => (
            if g.name.is_empty() { "❯ Tutte".into() } else { format!("❯ {}", g.name) },
            g.busy().then_some(p.accent),
            String::new(),
        ),
        Page::Term(t) => {
            let q = &t.s.profile;
            let name = if q.name.is_empty() { t.s.shared.title().unwrap_or_else(|| q.title()) } else { q.name.clone() };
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

pub fn cross(ui: &Ui, c: Pos2, color: Color32) {
    let s = Stroke::new(1.5_f32, color);
    ui.painter().line_segment([c + vec2(-3.5, -3.5), c + vec2(3.5, 3.5)], s);
    ui.painter().line_segment([c + vec2(-3.5, 3.5), c + vec2(3.5, -3.5)], s);
}

impl App {
    /// La finestra che contiene la scheda attiva.
    pub(super) fn win(&self) -> usize {
        let id = self.tabs.get(self.active).map_or(0, |t| t.id);
        self.wins.iter().position(|w| w.root.has(id)).unwrap_or(0)
    }

    /// Una finestra con la sola pagina per collegarsi.
    pub(super) fn blank(&self, w: &Win) -> bool {
        w.root.panes().into_iter().all(|id| self.index(id).is_some_and(|i| matches!(self.tabs[i].page, Page::Connect(_))))
    }

    pub(super) fn index(&self, id: u64) -> Option<usize> {
        self.tabs.iter().position(|t| t.id == id)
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

    pub(super) fn start_drag(&mut self, thing: Thing, p: &Palette) {
        let one = |id: u64| self.tabs.iter().find(|t| t.id == id).map(|t| describe(t, p));
        let (label, icon) = match &thing {
            Thing::Win(w) => {
                let Some(w) = self.wins.iter().find(|x| x.id == *w) else { return };
                let Some((name, _, icon)) = one(w.focus) else { return };
                let n = w.root.panes().len();
                (if n > 1 { format!("{name} +{}", n - 1) } else { name }, icon)
            }
            Thing::Pane(id) => {
                let Some((name, _, icon)) = one(*id) else { return };
                (name, icon)
            }
            Thing::Saved(name) => (name.clone(), self.profiles().into_iter().find(|p| p.name == *name).map(|p| p.icon).unwrap_or_default()),
        };
        let left_bar = !cfg!(target_os = "android") || !matches!(thing, Thing::Win(_));
        self.drag = Some(Drag { thing, label, icon, left_bar });
    }

    // ---- riquadri ----

    pub(super) fn panes(&mut self, ui: &mut Ui, p: &Palette) {
        let area = ui.available_rect_before_wrap();
        let w = self.win();
        let mut panes = vec![];
        let mut dividers = vec![];
        let many = self.wins[w].root.panes().len() > 1;
        match self.wins[w].big {
            Some(id) if many => panes.push((id, area)),
            _ => self.wins[w].root.place(area, &mut panes, &mut dividers),
        }
        self.zones.content = Some(area);
        self.zones.panes.clone_from(&panes);
        self.zones.groups.clear();
        for (id, r) in panes {
            // Premere dentro un riquadro lo rende quello attivo; i menu aperti sopra non contano.
            if many && ui.input(|i| i.pointer.any_pressed()) && ui.rect_contains_pointer(r) && self.dialog.is_none()
                && let Some(i) = self.index(id)
            {
                self.active = i;
                self.wins[w].focus = id;
                // Sulla testata non c'è niente che prenda la tastiera da sé.
                self.grab |= ui.input(|i| i.pointer.latest_pos()).is_some_and(|at| at.y < r.top() + HEAD);
            }
            // Disegnando il riquadro di prima la sua scheda può essere stata chiusa.
            if self.index(id).is_none() {
                continue;
            }
            let mut child = ui.new_child(UiBuilder::new().id_salt(("riquadro", id)).max_rect(r));
            child.set_clip_rect(r.intersect(ui.clip_rect()));
            if many {
                self.head(&mut child, p, id);
            }
            if let Some(i) = self.index(id) {
                self.page(&mut child, p, i);
            }
        }
        for d in dividers {
            let reach = if cfg!(target_os = "android") { 12.0 } else { 4.0 };
            let zone = d.rect.expand2(if d.stacked { vec2(0.0, reach) } else { vec2(reach, 0.0) });
            let id = ui.scope_id().with(("confine", self.wins[w].id, &d.path, d.at));
            let r = ui.interact(zone, id, Sense::click_and_drag()).on_hover_and_drag_cursor(if d.stacked { CursorIcon::ResizeVertical } else { CursorIcon::ResizeHorizontal });
            let hot = r.hovered() || r.dragged();
            ui.painter().rect_filled(if hot { d.rect.expand(1.0) } else { d.rect }, 0, if hot { p.accent } else { p.separator });
            if r.double_clicked() {
                self.wins[w].root.shift(&d, None);
            } else if r.dragged()
                && let Some(at) = r.interact_pointer_pos()
            {
                // Sulla posizione e non sullo spostamento: arrivati al minimo, il confine aspetta il puntatore.
                let by = if d.stacked { at.y - d.rect.center().y } else { at.x - d.rect.center().x };
                self.wins[w].root.shift(&d, Some(by));
                ui.ctx().request_repaint();
            }
        }
    }

    /// La testata di un riquadro: si prende per spostarlo.
    fn head(&mut self, ui: &mut Ui, p: &Palette, id: u64) {
        let Some(i) = self.index(id) else { return };
        let w = self.win();
        let on = i == self.active;
        let (name, dot, icon) = describe(&self.tabs[i], p);
        let (mut drag, mut close, mut big) = (false, false, false);
        Panel::top(Id::unique(("testata", id))).exact_size(HEAD).frame(Frame::new().fill(p.bg_toolbar).inner_margin(Margin::ZERO)).show(ui, |ui| {
            let r = ui.max_rect();
            let resp = ui.interact(r, Id::unique(("prendi", id)), Sense::click_and_drag()).on_hover_cursor(CursorIcon::Grab);
            resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, &name));
            duck::lit(ui, p, r, on, resp.hovered());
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
            let room = (r.right() - 60.0 - x).max(0.0);
            let g = ui.painter().layout_no_wrap(cut(&name, 40), FontId::proportional(12.0), fg);
            let clip = Rect::from_min_size(pos2(x, r.top()), vec2(room, r.height()));
            ui.painter().with_clip_rect(clip.intersect(ui.clip_rect())).galley(pos2(x, r.center().y - g.size().y / 2.0), g, fg);
            let button = |k: f32, what: &str, tip: &str| {
                let b = Rect::from_center_size(pos2(r.right() - k, r.center().y), vec2(24.0, HEAD));
                let q = ui.interact(b, Id::unique((what, id)), Sense::click()).on_hover_text(tip);
                q.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, tip));
                if q.hovered() {
                    ui.painter().rect_filled(b.shrink(1.0), 5, p.bg_pressed);
                }
                (b.center(), q.clicked())
            };
            let full = self.wins[w].big == Some(id);
            let (c, hit) = button(38.0, "ingrandisci", if full { "Torna ai riquadri" } else { "Ingrandisci" });
            big = hit || resp.double_clicked();
            let s = Stroke::new(1.2_f32, fg);
            if full {
                ui.painter().rect_stroke(Rect::from_center_size(c + vec2(1.5, -1.5), Vec2::splat(6.0)), 0, s, StrokeKind::Middle);
                ui.painter().rect(Rect::from_center_size(c + vec2(-1.5, 1.5), Vec2::splat(6.0)), 0, p.bg_toolbar, s, StrokeKind::Middle);
            } else {
                ui.painter().rect_stroke(Rect::from_center_size(c, Vec2::splat(8.0)), 0, s, StrokeKind::Middle);
            }
            let (c, hit) = button(14.0, "chiudi", "Chiudi");
            cross(ui, c, fg);
            close = hit;
            if resp.clicked() {
                self.grab = true;
            }
            drag = resp.drag_started();
        });
        if big {
            let win = &mut self.wins[w];
            win.big = if win.big == Some(id) { None } else { Some(id) };
            self.go(i);
        }
        if drag {
            self.start_drag(Thing::Pane(id), p);
        }
        if close {
            self.close(i);
        }
    }

    fn page(&mut self, ui: &mut Ui, p: &Palette, i: usize) {
        match &self.tabs[i].page {
            Page::Term(_) => self.terminal(ui, p, i),
            Page::Group(_) => self.group_page(ui, p, i),
            Page::Connect(_) => self.connect_page(ui, p, i),
            Page::Settings => self.settings_page(ui, p),
        }
    }

    fn connect_page(&mut self, ui: &mut Ui, p: &Palette, i: usize) {
        let ctx = ui.ctx().clone();
        let all = self.profiles();
        let grab = self.take_grab(i);
        let id = self.tabs[i].id;
        let mut look = form::Look {
            p,
            id,
            profiles: &all,
            safe: &self.safe,
            unlock: &mut self.unlock,
            unlock_error: &self.unlock_error,
            zones: &mut self.zones.groups,
        };
        let Page::Connect(f) = &mut self.tabs[i].page else { return };
        match form::show(ui, f, &mut look, grab) {
            Some(Want::Open(q)) => self.open(&ctx, q, Some(i)),
            Some(Want::Save(q)) => self.save_profile(q),
            Some(Want::SaveOpen(q)) => {
                self.save_profile(q.clone());
                if matches!(self.safe, super::Safe::Open(_) | super::Safe::None) {
                    self.open(&ctx, q, Some(i));
                }
            }
            Some(Want::Delete(n)) => self.dialog = Some(super::Dialog::Delete(n)),
            Some(Want::OpenGroup(g)) => self.open_group(&ctx, &g),
            Some(Want::Icon) => self.dialog = Some(super::Dialog::Icon { tab: id, filter: String::new(), focus: true }),
            Some(Want::Unlock) => self.unlock(&ctx),
            Some(Want::Drag(n)) => self.start_drag(Thing::Saved(n), p),
            None => {}
        }
    }

    /// La tastiera va una volta sola, al riquadro attivo.
    pub(super) fn take_grab(&mut self, i: usize) -> bool {
        i == self.active && std::mem::take(&mut self.grab) && self.dialog.is_none()
    }

    // ---- griglia di un gruppo ----

    /// Le console del gruppo e la sua shell comune sono già in una finestra sola.
    pub(super) fn gridded(&self, group: u64, name: &str) -> bool {
        let Some(w) = self.wins.iter().find(|w| w.root.has(group)) else { return false };
        let mut m = self.tabs.iter().filter(|t| Self::in_group(t, name)).peekable();
        m.peek().is_some() && m.all(|t| w.root.has(t.id))
    }

    /// Tutte le console insieme, con la shell comune sotto.
    pub(super) fn grid(&mut self, area: Vec2, name: &str) {
        let Some(group) = self.tabs.iter().find(|t| matches!(&t.page, Page::Group(g) if g.name == name)).map(|t| t.id) else { return };
        let ids: Vec<u64> = self.tabs.iter().filter(|t| Self::in_group(t, name)).map(|t| t.id).collect();
        if ids.is_empty() {
            return;
        }
        let at = self.wins.iter().position(|w| w.root.has(group)).unwrap_or(self.wins.len());
        const COMMON: f32 = 0.34;
        let rows = match Node::grid(&ids, vec2(area.x, area.y * (1.0 - COMMON))) {
            Node::Split { stacked: true, kids } => kids.into_iter().map(|k| k.0).collect(),
            one => vec![one],
        };
        let each = (1.0 - COMMON) / rows.len() as f32;
        let kids = rows.into_iter().map(|r| (r, each)).chain([(Node::Pane(group), COMMON)]).collect();
        for id in ids.into_iter().chain([group]) {
            self.detach(id);
        }
        let win = Win { id: group, root: Node::Split { stacked: true, kids }, focus: group, big: None, fit: true };
        self.wins.insert(at.min(self.wins.len()), win);
        if let Some(i) = self.index(group) {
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
        self.wins.splice(at..at, ids.into_iter().map(Win::one));
        if let Some(w) = self.wins.iter_mut().find(|w| w.root.has(group)) {
            w.fit = false;
        }
    }

    /// Il carattere per un riquadro largo `width`.
    pub(super) fn font_for(&self, id: u64, width: f32) -> f32 {
        let full = self.set.font_size;
        match self.wins.iter().find(|w| w.root.has(id)) {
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
            Thing::Saved(_) => vec![],
        };
        ids.into_iter().filter(|id| self.index(*id).is_some_and(|i| matches!(self.tabs[i].page, Page::Term(_)))).collect()
    }

    fn group_of(&self, tab: u64) -> Option<String> {
        match &self.tabs[self.index(tab)?].page {
            Page::Group(g) if !g.name.is_empty() => Some(g.name.clone()),
            _ => None,
        }
    }

    fn target(&self, at: Pos2, thing: &Thing) -> Option<Drop> {
        let z = &self.zones;
        let groupable = matches!(thing, Thing::Saved(_)) || !self.dragged_terms(thing).is_empty();
        if z.bar.is_some_and(|b| b.contains(at)) {
            for (w, r) in &z.strip {
                let win = self.wins.iter().find(|x| x.id == *w)?;
                // Il centro della scheda di un gruppo accoglie; i bordi servono a riordinare.
                if let Node::Pane(id) = win.root
                    && groupable
                    && (at.x - r.center().x).abs() < r.width() * 0.3
                    && let Some(g) = self.group_of(id)
                {
                    return Some(Drop::Group(g));
                }
            }
            let next = z.strip.iter().find(|(_, r)| at.x < r.center().x).map(|x| x.0);
            return Some(Drop::Strip(next));
        }
        if let Thing::Saved(name) = thing
            && let Some((g, _)) = z.groups.iter().find(|x| x.1.contains(at))
        {
            // Lasciarla nel suo gruppo non cambia nulla.
            return self.profiles().iter().any(|p| p.name == *name && p.group != *g).then(|| Drop::Group(g.clone()));
        }
        let area = z.content.filter(|c| c.contains(at))?;
        let inside = |id: u64| match thing {
            Thing::Win(w) => self.wins.iter().any(|x| x.id == *w && x.root.has(id)),
            Thing::Pane(p) => *p == id,
            Thing::Saved(_) => false,
        };
        let here = &self.wins[self.win()];
        if here.big.is_none() && z.panes.len() > 1 && !z.panes.iter().all(|x| inside(x.0)) {
            let near = [(at.x - area.left(), Side::Left), (area.right() - at.x, Side::Right), (at.y - area.top(), Side::Top), (area.bottom() - at.y, Side::Bottom)];
            if let Some((_, side)) = near.into_iter().find(|x| x.0 < 18.0) {
                return Some(Drop::Edge(side));
            }
        }
        let (id, r) = *z.panes.iter().find(|x| x.1.contains(at))?;
        if inside(id) {
            return None;
        }
        let middle = (at.x - r.center().x).abs() < r.width() * 0.2 && (at.y - r.center().y).abs() < r.height() * 0.2;
        if middle {
            if groupable && let Some(g) = self.group_of(id) {
                return Some(Drop::Group(g));
            }
            if matches!(thing, Thing::Pane(p) if here.root.has(*p)) {
                return Some(Drop::Swap(id));
            }
        }
        Some(Drop::Side(id, Side::nearest(r, at)))
    }

    /// Una volta per fotogramma, a cose disegnate: mostra dove si finirebbe e, al rilascio, lo fa.
    pub(super) fn drag_step(&mut self, ctx: &Context, p: &Palette) {
        let Some(d) = &mut self.drag else { return };
        let (at, down, esc) = ctx.input(|i| (i.pointer.latest_pos(), i.pointer.any_down(), i.key_pressed(Key::Escape)));
        let Some(at) = at else { return drop(self.drag.take()) };
        if esc {
            ctx.stop_dragging();
            return drop(self.drag.take());
        }
        let on_bar = self.zones.bar.is_some_and(|b| b.contains(at));
        d.left_bar |= !on_bar;
        let thing = d.thing.clone();
        if !d.left_bar {
            if !down {
                self.drag = None;
            }
            return;
        }
        // La scheda visibile portata giù lascia vedere quella accanto, per poterle unire.
        if let Thing::Win(w) = thing
            && !on_bar
            && self.wins.len() > 1
            && self.wins[self.win()].id == w
        {
            let k = self.win();
            self.go_win(if k > 0 { k - 1 } else { 1 });
            ctx.request_repaint();
            return;
        }
        let drop = self.target(at, &thing);
        if !down {
            let done = drop.is_some_and(|x| self.drop_on(ctx, &thing, x));
            // Lasciata dove non succede nulla: si torna a guardare quello che si era preso.
            if !done
                && let Thing::Win(w) = thing
                && let Some(k) = self.wins.iter().position(|x| x.id == w)
            {
                self.go_win(k);
            }
            self.drag = None;
            ctx.request_repaint();
            return;
        }
        self.preview(ctx, p, at, drop.as_ref());
        // Fermi su un'altra scheda per un attimo, la si apre: si può lasciare dentro.
        let over = self.zones.strip.iter().find(|x| x.1.contains(at)).map(|x| x.0);
        let now = ctx.input(|i| i.time);
        if over != self.dwell.map(|x| x.0) {
            self.dwell = over.map(|w| (w, now));
        }
        if let Some((w, since)) = self.dwell
            && thing != Thing::Win(w)
            && self.wins[self.win()].id != w
        {
            if now - since > 0.5
                && let Some(k) = self.wins.iter().position(|x| x.id == w)
            {
                self.go_win(k);
            }
            ctx.request_repaint_after(std::time::Duration::from_millis(100));
        }
        ctx.set_cursor_icon(if drop.is_some() { CursorIcon::Grabbing } else { CursorIcon::NoDrop });
    }

    fn preview(&self, ctx: &Context, p: &Palette, at: Pos2, drop: Option<&Drop>) {
        let paint = ctx.layer_painter(LayerId::new(Order::Tooltip, Id::unique("trascina")));
        let z = &self.zones;
        let pane = |id: u64| z.panes.iter().find(|x| x.0 == id).map(|x| x.1);
        let area = |r: Rect| {
            paint.rect(r, 0, duck::alpha(p.accent, 0x48), Stroke::new(2.0_f32, p.accent), StrokeKind::Inside);
        };
        let mut say = None;
        match drop {
            Some(Drop::Strip(next)) => {
                let x = match next {
                    Some(w) => z.strip.iter().find(|x| x.0 == *w).map(|x| x.1.left()),
                    None => z.strip.last().map(|x| x.1.right()),
                };
                if let (Some(x), Some(b)) = (x, z.bar) {
                    paint.rect_filled(Rect::from_center_size(pos2(x.clamp(b.left() + 1.5, b.right() - 1.5), b.center().y), vec2(3.0, b.height())), 0, p.accent);
                }
            }
            Some(Drop::Side(id, side)) => drop_area(pane(*id).map(|r| side.part(r, 0.5)), area),
            Some(Drop::Edge(side)) => drop_area(z.content.map(|r| side.part(r, 1.0 / 3.0)), area),
            Some(Drop::Swap(id)) => {
                drop_area(pane(*id), area);
                say = Some("scambia".to_string());
            }
            Some(Drop::Group(g)) => {
                let tab = |id: u64| self.group_of(id).as_deref() == Some(g);
                for (_, r) in z.groups.iter().filter(|x| x.0 == *g) {
                    paint.rect_filled(*r, 0, duck::alpha(p.accent, 0x48));
                }
                for (w, r) in &z.strip {
                    if self.wins.iter().any(|x| x.id == *w && matches!(x.root, Node::Pane(id) if tab(id))) {
                        area(*r);
                    }
                }
                drop_area(z.panes.iter().find(|x| tab(x.0)).map(|x| x.1), area);
                say = Some(if g.is_empty() { "togli dal gruppo".into() } else { format!("nel gruppo {g}") });
            }
            None => {}
        }
        let Some(d) = &self.drag else { return };
        let mut text = cut(&d.label, 32);
        if let Some(s) = say {
            text = format!("{text} · {s}");
        }
        let g = paint.layout_no_wrap(text, FontId::proportional(12.5), p.label);
        let lead = if d.icon.is_empty() { 0.0 } else { 22.0 };
        let size = g.size() + vec2(20.0 + lead, 12.0);
        let screen = ctx.content_rect();
        let min = pos2((at.x + 14.0).min(screen.right() - size.x), (at.y + 12.0).min(screen.bottom() - size.y));
        let r = Rect::from_min_size(min, size);
        paint.rect(r, 0, p.bg_content, Stroke::new(1.0_f32, p.accent), StrokeKind::Inside);
        glyphs::paint_on(&paint, &d.icon, Rect::from_center_size(r.left_center() + vec2(17.0, 0.0), Vec2::splat(14.0)));
        paint.galley(r.min + vec2(10.0 + lead, 6.0), g, p.label);
    }

    /// Vero se qualcosa è cambiato.
    fn drop_on(&mut self, ctx: &Context, thing: &Thing, drop: Drop) -> bool {
        if let Drop::Group(g) = drop {
            match thing {
                Thing::Saved(name) => {
                    if let Some(q) = self.profiles().into_iter().find(|p| p.name == *name) {
                        self.save_profile(crate::model::Profile { group: g, ..q });
                    }
                }
                _ => {
                    for id in self.dragged_terms(thing) {
                        if let Some(i) = self.index(id)
                            && let Page::Term(t) = &mut self.tabs[i].page
                        {
                            t.group.clone_from(&g);
                        }
                    }
                }
            }
            return true;
        }
        if let (Drop::Swap(b), Thing::Pane(a)) = (&drop, thing) {
            let w = self.win();
            self.wins[w].root.swap(*a, *b);
            return self.show_pane(*a);
        }
        // Dove si va, prima di staccare: la finestra d'arrivo può cambiare posto nell'elenco.
        let dest = self.wins[self.win()].id;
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
            Thing::Saved(name) => {
                let Some(q) = self.profiles().into_iter().find(|p| p.name == *name) else { return false };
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
        match (drop, win) {
            (Drop::Side(at, side), Some(w)) if self.wins[w].root.has(at) => self.wins[w].root.split(at, side, root),
            (Drop::Edge(side), Some(w)) => self.wins[w].root.beside(side, root),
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
        self.show_pane(focus)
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

fn drop_area(r: Option<Rect>, paint: impl Fn(Rect)) {
    if let Some(r) = r {
        paint(r);
    }
}
