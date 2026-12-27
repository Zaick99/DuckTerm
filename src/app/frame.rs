//! La finestra senza la barra del titolo del sistema: la nostra barra la sposta e la ingrandisce.
//! Su macOS i tre pulsanti restano quelli veri; altrove si disegnano qui, a destra.

use crate::lang::tr;
use eframe::egui::{self, Context, Event, PointerButton, ResizeDirection, Sense, Stroke, StrokeKind, Ui, ViewportCommand, vec2};

use super::App;
use crate::duck::{self, Palette};

const EDGE: f32 = 5.0;
const CORNER: f32 = 14.0;

#[derive(Default)]
pub struct Win {
    /// Com'era la finestra al primo dei due clic.
    was_big: bool,
    #[cfg(target_os = "macos")]
    native: mac::Native,
}

impl Win {
    #[cfg_attr(not(target_os = "macos"), allow(unused_variables))]
    pub fn new(cc: &eframe::CreationContext<'_>) -> Self {
        Self {
            #[cfg(target_os = "macos")]
            native: mac::Native::new(cc),
            ..Self::default()
        }
    }
}

/// Le scelte sulla cornice, da fare quando la finestra nasce.
/// Dice al sistema se la finestra è piena o lascia vedere dietro.
pub fn glass(ctx: &egui::Context) {
    if !cfg!(target_os = "android") {
        ctx.send_viewport_cmd(egui::ViewportCommand::Transparent(crate::duck::cover() < 1.0));
    }
}

pub fn undecorated(v: egui::ViewportBuilder) -> egui::ViewportBuilder {
    if cfg!(target_os = "macos") {
        v.with_fullsize_content_view(true).with_titlebar_shown(false).with_title_shown(false)
    } else if cfg!(target_os = "android") {
        v
    } else {
        v.with_decorations(false)
    }
}

fn big(ctx: &Context) -> bool {
    ctx.input(|i| i.viewport().maximized.unwrap_or(false) || i.viewport().fullscreen.unwrap_or(false))
}

/// Il bordo sotto il puntatore, dove il sistema non ne mette uno suo.
fn edge(ctx: &Context, at: egui::Pos2) -> Option<ResizeDirection> {
    if cfg!(any(target_os = "macos", target_os = "android")) || big(ctx) {
        return None;
    }
    hit(ctx.content_rect(), at)
}

fn hit(r: egui::Rect, at: egui::Pos2) -> Option<ResizeDirection> {
    if !r.contains(at) {
        return None;
    }
    let (l, t, right, b) = (at.x - r.left(), at.y - r.top(), r.right() - at.x, r.bottom() - at.y);
    if l.min(t).min(right).min(b) > EDGE {
        return None;
    }
    Some(match (l < CORNER, right < CORNER, t < CORNER, b < CORNER) {
        (true, _, true, _) => ResizeDirection::NorthWest,
        (true, _, _, true) => ResizeDirection::SouthWest,
        (_, true, true, _) => ResizeDirection::NorthEast,
        (_, true, _, true) => ResizeDirection::SouthEast,
        _ if l <= EDGE => ResizeDirection::West,
        _ if right <= EDGE => ResizeDirection::East,
        _ if t <= EDGE => ResizeDirection::North,
        _ => ResizeDirection::South,
    })
}

/// Un clic sul bordo ridimensiona e non arriva a ciò che c'è sotto.
pub fn grab_edges(ctx: &Context, raw: &mut egui::RawInput) {
    let mut dir = None;
    raw.events.retain(|e| match e {
        Event::PointerButton { pos, button: PointerButton::Primary, pressed: true, .. } => {
            let d = edge(ctx, *pos);
            dir = dir.or(d);
            d.is_none()
        }
        _ => true,
    });
    if let Some(d) = dir {
        ctx.send_viewport_cmd(ViewportCommand::BeginResize(d));
    }
}

pub fn edge_cursor(ctx: &Context) {
    use egui::CursorIcon as C;
    if ctx.input(|i| i.pointer.any_down()) {
        return;
    }
    if let Some(d) = ctx.pointer_hover_pos().and_then(|at| edge(ctx, at)) {
        ctx.set_cursor_icon(match d {
            ResizeDirection::North | ResizeDirection::South => C::ResizeVertical,
            ResizeDirection::East | ResizeDirection::West => C::ResizeHorizontal,
            ResizeDirection::NorthEast | ResizeDirection::SouthWest => C::ResizeNeSw,
            ResizeDirection::NorthWest | ResizeDirection::SouthEast => C::ResizeNwSe,
        });
    }
}

impl App {
    /// La parte vuota della barra. Va chiamata per prima: schede e tasti le stanno sopra.
    pub(super) fn grip(&mut self, ui: &Ui) {
        if cfg!(target_os = "android") {
            return;
        }
        let ctx = ui.ctx();
        let r = ui.interact(ui.max_rect(), ui.scope_id().with("presa"), Sense::click_and_drag());
        #[cfg(target_os = "macos")]
        self.frame.native.movable(false);
        if r.double_clicked() {
            // macOS può averla già ingrandita da sé: si chiede uno stato, non un'inversione.
            ctx.send_viewport_cmd(ViewportCommand::Maximized(!self.frame.was_big));
        } else if r.clicked() {
            self.frame.was_big = big(ctx);
        } else if r.drag_started_by(PointerButton::Primary) {
            #[cfg(target_os = "macos")]
            self.frame.native.movable(true);
            ctx.send_viewport_cmd(ViewportCommand::StartDrag);
        }
    }

    /// Lo spazio dei tre pulsanti di macOS; a schermo intero non ci sono.
    pub(super) fn lights(&self, ui: &mut Ui) {
        #[cfg(target_os = "macos")]
        if !ui.input(|i| i.viewport().fullscreen.unwrap_or(false)) {
            ui.add_space(82.0);
        }
        #[cfg(not(target_os = "macos"))]
        let _ = ui;
    }

    /// Chiudi, ingrandisci e riduci, da destra.
    pub(super) fn window_buttons(&self, ui: &mut Ui, p: &Palette) {
        if cfg!(any(target_os = "macos", target_os = "android")) {
            return;
        }
        let full = big(ui.ctx());
        for (n, name) in [tr("Chiudi"), if full { tr("Ripristina") } else { tr("Ingrandisci") }, tr("Riduci")].into_iter().enumerate() {
            let (r, resp) = ui.allocate_exact_size(vec2(38.0, duck::BAR), Sense::click());
            resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, name));
            let red = n == 0 && resp.hovered();
            if resp.hovered() {
                ui.painter().rect_filled(r.shrink2(vec2(3.0, 5.0)), duck::CONTROL, if red { p.red } else { p.bg_hover });
            }
            let s = Stroke::new(1.2_f32, if red { p.on_accent } else if resp.hovered() { p.label } else { p.label_2 });
            let (c, draw) = (r.center(), ui.painter());
            match n {
                0 => {
                    draw.line_segment([c + vec2(-4.5, -4.5), c + vec2(4.5, 4.5)], s);
                    draw.line_segment([c + vec2(-4.5, 4.5), c + vec2(4.5, -4.5)], s);
                }
                1 if full => {
                    draw.rect_stroke(egui::Rect::from_center_size(c + vec2(-1.0, 1.0), vec2(8.0, 8.0)), 2, s, StrokeKind::Middle);
                    draw.line_segment([c + vec2(-2.0, -5.0), c + vec2(5.0, -5.0)], s);
                    draw.line_segment([c + vec2(5.0, -5.0), c + vec2(5.0, 2.0)], s);
                }
                1 => drop(draw.rect_stroke(egui::Rect::from_center_size(c, vec2(9.0, 9.0)), 2, s, StrokeKind::Middle)),
                _ => drop(draw.line_segment([c + vec2(-5.0, 0.0), c + vec2(5.0, 0.0)], s)),
            }
            if resp.on_hover_text(name).clicked() {
                let ctx = ui.ctx();
                match n {
                    0 => ctx.send_viewport_cmd(ViewportCommand::Close),
                    1 => {
                        ctx.send_viewport_cmd(ViewportCommand::Fullscreen(false));
                        ctx.send_viewport_cmd(ViewportCommand::Maximized(!full));
                    }
                    _ => ctx.send_viewport_cmd(ViewportCommand::Minimized(true)),
                }
            }
        }
        ui.add_space(4.0);
    }
}

#[cfg(target_os = "macos")]
mod mac {
    use objc2::msg_send;
    use objc2::rc::Retained;
    use objc2::runtime::AnyObject;
    use raw_window_handle::{HasWindowHandle, RawWindowHandle};

    #[derive(Default)]
    pub struct Native {
        window: Option<Retained<AnyObject>>,
        movable: Option<bool>,
    }

    impl Native {
        pub fn new(cc: &eframe::CreationContext<'_>) -> Self {
            let window = cc.window_handle().ok().and_then(|h| match h.as_raw() {
                // SAFETY: la vista è viva finché dura il prestito, e siamo sul filo principale.
                RawWindowHandle::AppKit(h) => unsafe {
                    let view: &AnyObject = h.ns_view.cast().as_ref();
                    msg_send![view, window]
                },
                _ => None,
            });
            Self { window, ..Self::default() }
        }

        /// Ferma, la finestra non segue una scheda trascinata: lì macOS vede la barra del titolo.
        pub fn movable(&mut self, yes: bool) {
            if self.movable == Some(yes) {
                return;
            }
            if let Some(w) = &self.window {
                // SAFETY: `setMovable:` di NSWindow prende un BOOL; eframe disegna sul filo principale.
                let () = unsafe { msg_send![&**w, setMovable: yes] };
                self.movable = Some(yes);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui::{Rect, pos2};

    #[test]
    fn edges() {
        let r = Rect::from_min_size(pos2(0.0, 0.0), vec2(900.0, 600.0));
        for (at, want) in [
            ((2.0, 300.0), Some(ResizeDirection::West)),
            ((898.0, 300.0), Some(ResizeDirection::East)),
            ((400.0, 1.0), Some(ResizeDirection::North)),
            ((400.0, 599.0), Some(ResizeDirection::South)),
            ((10.0, 2.0), Some(ResizeDirection::NorthWest)),
            ((897.0, 590.0), Some(ResizeDirection::SouthEast)),
            ((880.0, 17.0), None),
            ((400.0, 300.0), None),
        ] {
            assert_eq!(hit(r, pos2(at.0, at.1)), want, "{at:?}");
        }
    }
}
