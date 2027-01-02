//! Le animazioni, con i tempi e le curve di DuckNote. Il contenuto si dipinge sempre al suo posto
//! definitivo, e tastiera e mouse lo trovano lì da subito: a muoversi è solo ciò che è già dipinto.
//! Di ciò che si chiude resta l'ultima immagine, che svanisce da sola.

use std::collections::HashMap;

use eframe::egui::emath::TSTransform;
use eframe::egui::epaint::ClippedShape;
use eframe::egui::layers::ShapeIdx;
use eframe::egui::{Context, Id, LayerId, Order, Pos2, Rect, Shape, Ui, Vec2, vec2};

/// Uscita cubica: la curva di tutto, da veloce a ferma.
pub fn out(t: f32) -> f32 {
    1.0 - (1.0 - t.clamp(0.0, 1.0)).powi(3)
}

/// Come `out`, ma passa di poco il segno e torna: per l'evidenza che scivola da una voce all'altra.
pub fn back(t: f32) -> f32 {
    let u = 1.0 - t.clamp(0.0, 1.0);
    1.0 - (u.powi(3) - u * 0.28 * (u * std::f32::consts::PI).sin())
}

/// Un numero che va verso `to` in `secs`; la prima volta parte da `first`.
pub fn slide(ctx: &Context, id: Id, first: f32, to: f32, secs: f64, ease: fn(f32) -> f32) -> f32 {
    let now = ctx.input(|i| i.time);
    let at = |(from, to, since): (f32, f32, f64)| from + (to - from) * ease(((now - since) / secs) as f32);
    let seen = ctx.data(|d| d.get_temp(id));
    let mut s = seen.unwrap_or((first, first, now - secs));
    // Anche da ferma va ricordata: è da qui che partirà il primo movimento.
    if seen.is_none() {
        ctx.data_mut(|d| d.insert_temp(id, s));
    }
    if s.1 != to {
        s = (at(s), to, now);
        ctx.data_mut(|d| d.insert_temp(id, s));
    }
    if now - s.2 < secs {
        ctx.request_repaint();
        at(s)
    } else {
        to
    }
}

/// Di quanto si sposta di lato un campo respinto: un «no» con la testa, una volta sola quando `on` si accende.
pub fn shake(ctx: &Context, id: Id, on: bool) -> f32 {
    const STEPS: [f32; 6] = [0.0, -9.0, 8.0, -5.0, 3.0, 0.0];
    const SECS: f64 = 0.32;
    let now = ctx.input(|i| i.time);
    let since: Option<f64> = ctx.data(|d| d.get_temp(id));
    if !on {
        if since.is_some() {
            ctx.data_mut(|d| d.remove::<f64>(id));
        }
        return 0.0;
    }
    let since = since.unwrap_or_else(|| {
        ctx.data_mut(|d| d.insert_temp(id, now));
        now
    });
    let at = ((now - since) / SECS) as f32 * (STEPS.len() - 1) as f32;
    let k = at as usize;
    if k + 1 >= STEPS.len() {
        return 0.0;
    }
    ctx.request_repaint();
    STEPS[k] + (STEPS[k + 1] - STEPS[k]) * at.fract()
}

/// Ciò che è dipinto da `from` in poi arriva da `by`, `after` secondi dopo essere comparso. Ricomincia se
/// cambia `key`, o se per un po' non lo si è visto.
pub fn enter(ui: &Ui, id: Id, key: u64, from: ShapeIdx, by: Vec2, after: f64) {
    const SECS: f64 = 0.26;
    let ctx = ui.ctx();
    let (now, pass) = (ctx.input(|i| i.time), ctx.cumulative_pass_nr());
    let seen = ctx.data(|d| d.get_temp::<(u64, f64, u64)>(id)).filter(|s| s.0 == key && s.2 + 1 >= pass);
    let since = seen.map_or(now, |s| s.1);
    ctx.data_mut(|d| d.insert_temp(id, (key, since, pass)));
    let k = out(((now - since - after) / SECS) as f32);
    if k >= 1.0 || ctx.will_discard() {
        return;
    }
    let layer = ui.layer_id();
    ctx.graphics_mut(|g| {
        let list = g.entry(layer);
        for i in from.0..list.next_idx().0 {
            list.mutate_shape(ShapeIdx(i), |c| act(c, Rect::EVERYTHING, by * (1.0 - k), 1.0, Pos2::ZERO, k));
        }
    });
    ctx.request_repaint();
}

/// Di quanto va dipinto fuori posto ciò che ora sta in `at` e un attimo fa stava altrove: ci arriva
/// scivolando. Zero da fermo, e per ciò che si vede ora per la prima volta.
pub fn travel(ctx: &Context, id: Id, at: Vec2) -> Vec2 {
    const SECS: f64 = 0.26;
    let (now, pass) = (ctx.input(|i| i.time), ctx.cumulative_pass_nr());
    // Dove sta, da dove viene, da quando, e l'ultima volta che si è visto.
    let seen = ctx.data(|d| d.get_temp::<(Vec2, Vec2, f64, u64)>(id)).filter(|s| s.3 + 1 >= pass);
    let (mut to, mut from, mut since, _) = seen.unwrap_or((at, at, now - SECS, pass));
    if to != at {
        from += (to - from) * out(((now - since) / SECS) as f32);
        (to, since) = (at, now);
    }
    ctx.data_mut(|d| d.insert_temp(id, (to, from, since, pass)));
    let left = 1.0 - out(((now - since) / SECS) as f32);
    if left <= 0.0 {
        return Vec2::ZERO;
    }
    ctx.request_repaint();
    (from - to) * left
}

/// Il prossimo posto non si raggiunge scivolando: ci si sta già.
pub fn settle(ctx: &Context, id: Id) {
    ctx.data_mut(|d| d.remove::<(Vec2, Vec2, f64, u64)>(id));
}

/// Sposta ciò che è dipinto da `from` in poi, senza farlo uscire da dov'è ritagliato.
pub fn nudge(ui: &Ui, from: ShapeIdx, by: Vec2) {
    if by == Vec2::ZERO || ui.ctx().will_discard() {
        return;
    }
    let layer = ui.layer_id();
    ui.ctx().graphics_mut(|g| {
        let list = g.entry(layer);
        for i in from.0..list.next_idx().0 {
            list.mutate_shape(ShapeIdx(i), |c| shift(&mut c.shape, by));
        }
    });
}

/// Come arriva una cosa.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Style {
    /// Un menu esce dal suo pulsante.
    Menu,
    /// Una finestra di dialogo cresce, e il velo dietro compare.
    Dialog,
    /// Un riquadro cresce al suo posto.
    Pane,
    /// Un'altra scheda arriva dal suo lato: +1 da destra, -1 da sinistra.
    Side(f32),
    /// Una sezione sale, o scende se era più in su.
    Rise(f32),
}

impl Style {
    /// Spostamento, scala, quanto dura il movimento e quanto la comparsa.
    fn enter(self) -> (Vec2, f32, f64, f64) {
        match self {
            Style::Menu => (vec2(0.0, -10.0), 1.0, 0.2, 0.14),
            Style::Dialog => (vec2(0.0, 12.0), 0.96, 0.26, 0.2),
            Style::Pane => (Vec2::ZERO, 0.96, 0.26, 0.2),
            Style::Side(k) => (vec2(24.0 * k, 0.0), 1.0, 0.3, 0.22),
            Style::Rise(k) => (vec2(0.0, 18.0 * k), 1.0, 0.28, 0.28),
        }
    }
}

/// Quanto dura l'uscita.
const LEAVE: f64 = 0.15;

struct Seen {
    since: f64,
    pass: u64,
    style: Style,
    layer: LayerId,
    /// Com'era nell'ultimo fotogramma; vuoto se se ne va senza svanire.
    shapes: Vec<ClippedShape>,
}

#[derive(Default)]
pub struct Motion {
    seen: HashMap<Id, Seen>,
    gone: Vec<Seen>,
}

/// Il punto da cui comincia ciò che si sta per dipingere.
pub fn mark(ui: &Ui) -> ShapeIdx {
    let layer = ui.layer_id();
    ui.ctx().graphics_mut(|g| g.entry(layer).next_idx())
}

fn fade(s: &mut Shape, k: f32) {
    match s {
        Shape::Vec(v) => v.iter_mut().for_each(|s| fade(s, k)),
        // Cambiare i colori di un testo lo ricopierebbe tutto.
        Shape::Text(t) => t.opacity_factor *= k,
        s => eframe::egui::epaint::shape_transform::adjust_colors(s, move |c| *c = c.gamma_multiply(k)),
    }
}

fn shift(s: &mut Shape, by: Vec2) {
    match s {
        Shape::Vec(v) => v.iter_mut().for_each(|s| shift(s, by)),
        Shape::Text(t) => t.pos += by,
        s => s.transform(TSTransform::from_translation(by)),
    }
}

/// Il velo dietro a un dialogo: copre tutto lo schermo e sta fermo.
fn veil(c: &ClippedShape, screen: Rect) -> bool {
    matches!(&c.shape, Shape::Rect(r) if r.rect.contains_rect(screen))
}

fn act(c: &mut ClippedShape, screen: Rect, by: Vec2, scale: f32, about: Pos2, alpha: f32) {
    if alpha < 1.0 {
        fade(&mut c.shape, alpha);
    }
    if veil(c, screen) {
        return;
    }
    if scale == 1.0 {
        shift(&mut c.shape, by);
        c.clip_rect = c.clip_rect.translate(by);
    } else {
        let t = TSTransform::from_translation(by + about.to_vec2() * (1.0 - scale)) * TSTransform::from_scaling(scale);
        c.shape.transform(t);
        c.clip_rect = t * c.clip_rect;
    }
}

/// Il centro di ciò che si vede, escluso il velo.
fn middle(shapes: &[ClippedShape], screen: Rect) -> Pos2 {
    let all = shapes.iter().filter(|c| !veil(c, screen)).map(|c| c.shape.visual_bounding_rect().intersect(c.clip_rect)).filter(|r| r.is_positive());
    all.reduce(|a, b| a.union(b)).unwrap_or(screen).center()
}

impl Motion {
    /// Ciò che è stato dipinto da `from` in poi è la cosa `id`: se è nuova arriva, e quando non
    /// passa più di qui se ne va (`leaves`).
    pub fn track(&mut self, ui: &Ui, id: Id, from: ShapeIdx, style: Style, leaves: bool) {
        self.watch(ui.ctx(), id, ui.layer_id(), from, style, leaves);
    }

    fn watch(&mut self, ctx: &Context, id: Id, layer: LayerId, from: ShapeIdx, style: Style, leaves: bool) {
        if ctx.will_discard() {
            return;
        }
        let (now, screen, pass) = (ctx.input(|i| i.time), ctx.content_rect(), ctx.cumulative_pass_nr());
        let s = self.seen.entry(id).or_insert_with(|| Seen { since: now, pass, style, layer, shapes: vec![] });
        s.pass = pass;
        let age = now - s.since;
        let (by, scale, move_for, fade_for) = s.style.enter();
        ctx.graphics_mut(|g| {
            let list = g.entry(layer);
            if leaves {
                s.shapes.clear();
                s.shapes.extend(list.all_entries().skip(from.0).cloned());
            }
            if age < move_for.max(fade_for) {
                let (k, alpha) = (out((age / move_for) as f32), out((age / fade_for) as f32));
                let about = if scale == 1.0 { Pos2::ZERO } else { middle(&s.shapes, screen) };
                for i in from.0..list.next_idx().0 {
                    list.mutate_shape(ShapeIdx(i), |c| act(c, screen, by * (1.0 - k), scale + (1.0 - scale) * k, about, alpha));
                }
            }
        });
        // Non lì dentro: il contesto è già preso, e si aspetterebbe da solo.
        if age < move_for.max(fade_for) {
            ctx.request_repaint();
        }
    }

    /// A fine fotogramma: menu, tendine, suggerimenti e dialoghi si trovano da sé, ognuno ha il suo
    /// strato; e svanisce ciò che non c'è più.
    pub fn finish(&mut self, ctx: &Context) {
        if ctx.will_discard() {
            return;
        }
        let (now, screen, pass) = (ctx.input(|i| i.time), ctx.content_rect(), ctx.cumulative_pass_nr());
        let layers: Vec<LayerId> = ctx.memory(|m| m.layer_ids().filter(|l| matches!(l.order, Order::Middle | Order::Foreground | Order::Tooltip)).collect());
        for l in layers {
            let style = ctx.graphics(|g| {
                let mut all = g.get(l)?.all_entries().filter(|c| !matches!(c.shape, Shape::Noop)).peekable();
                all.peek()?;
                Some(if all.any(|c| veil(c, screen)) { Style::Dialog } else { Style::Menu })
            });
            if let Some(style) = style {
                self.watch(ctx, l.id, l, ShapeIdx(0), style, true);
            }
        }
        let gone: Vec<Id> = self.seen.iter().filter(|(_, s)| s.pass != pass).map(|(id, _)| *id).collect();
        for mut s in gone.into_iter().filter_map(|id| self.seen.remove(&id)).filter(|s| !s.shapes.is_empty()) {
            s.since = now;
            self.gone.push(s);
        }
        self.gone.retain(|s| now - s.since < LEAVE);
        for s in &self.gone {
            let t = ((now - s.since) / LEAVE) as f32;
            let k = t * t * t;
            let (by, scale) = match s.style {
                Style::Menu => (vec2(0.0, -4.0), 1.0),
                Style::Dialog | Style::Pane => (Vec2::ZERO, 0.97),
                Style::Side(_) | Style::Rise(_) => (Vec2::ZERO, 1.0),
            };
            let about = if scale == 1.0 { Pos2::ZERO } else { middle(&s.shapes, screen) };
            // Uno strato già chiuso non si dipinge più: quello che svanisce sta sopra a tutti.
            let layer = if s.layer.order == Order::Background { s.layer } else { LayerId::new(Order::Foreground, Id::unique("svanisce")) };
            ctx.graphics_mut(|g| {
                let list = g.entry(layer);
                for c in &s.shapes {
                    let mut c = c.clone();
                    act(&mut c, screen, by * k, 1.0 + (scale - 1.0) * k, about, 1.0 - k);
                    list.add(c.clip_rect, c.shape);
                }
            });
            ctx.request_repaint();
        }
    }

    /// I riquadri che se ne vanno per lasciare il posto a un'altra scheda svaniscono e basta.
    pub fn switched(&mut self) {
        for s in self.seen.values_mut().filter(|s| s.style == Style::Pane) {
            s.style = Style::Side(0.0);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn curves_start_and_stop_in_place() {
        for f in [out, back] {
            assert!(f(0.0).abs() < 1e-5 && (f(1.0) - 1.0).abs() < 1e-5);
        }
        assert!((0..100).any(|i| back(i as f32 / 100.0) > 1.0));
        assert!((0..100).all(|i| out(i as f32 / 100.0) <= 1.0));
    }

    /// Ciò che cambia posto parte da dov'era e arriva; da fermo, o visto per la prima volta, sta dov'è.
    #[test]
    fn travel_starts_where_it_was_and_stops() {
        let ctx = Context::default();
        let mut time = 0.0;
        let mut at = |y: Option<f32>| {
            time += 0.1;
            let mut by = Vec2::ZERO;
            let input = eframe::egui::RawInput { time: Some(time), ..Default::default() };
            ctx.run_ui(input, |ui| if let Some(y) = y { by = travel(ui.ctx(), Id::unique("prova"), vec2(0.0, y)) }).textures_delta.clear();
            by.y
        };
        assert_eq!((at(Some(10.0)), at(Some(10.0))), (0.0, 0.0));
        let first = at(Some(50.0));
        assert_eq!(first, -40.0, "ancora dov'era");
        let next = at(Some(50.0));
        assert!(next > -40.0 && next < 0.0);
        at(Some(50.0));
        assert_eq!(at(Some(50.0)), 0.0);
        at(None);
        assert_eq!(at(Some(90.0)), 0.0, "tornata dopo, è già al suo posto");
    }
}
