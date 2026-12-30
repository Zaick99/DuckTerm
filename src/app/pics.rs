//! Le figure delle impostazioni: le illustrazioni in testa alle sezioni, i tasti della tastiera e i
//! disegnini che mostrano cosa fa una riga.

use eframe::egui::{self, Align2, Color32, FontId, Rect, Sense, Shape, Stroke, StrokeKind, TextureHandle, Ui, Vec2, pos2, vec2};

use crate::duck::{self, Palette};
use crate::model::Kind;

macro_rules! arts {
    ($($id:ident $file:literal),* $(,)?) => {
        /// Un'illustrazione.
        #[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
        pub enum Art { $($id),* }
        impl Art {
            fn png(self) -> &'static [u8] {
                match self { $(Art::$id => include_bytes!(concat!("../../assets/settings/", $file, ".png"))),* }
            }
        }
    };
}

arts! {
    Info "info", Look "look", Connections "connections", Groups "groups", Shell "shell", Hints "hints", Edit "edit",
    Vault "vault", VaultOpen "vault_open", VaultNew "vault_new", Updates "updates", Permits "permits",
    Ssh "kind_ssh", Telnet "kind_telnet", Serial "kind_serial", Tcp "kind_tcp", Local "kind_local",
}

/// L'illustrazione di un tipo di connessione.
pub fn kind(k: Kind) -> Art {
    match k {
        Kind::Ssh => Art::Ssh,
        Kind::Telnet => Art::Telnet,
        Kind::Serial => Art::Serial,
        Kind::Raw => Art::Tcp,
        Kind::Local => Art::Local,
    }
}

/// Tessera nera e simbolo bianco e arancio come nel logo.
pub fn art(ui: &Ui, _p: &Palette, a: Art, r: Rect) {
    let id = duck::current_accent();
    let key = egui::Id::unique(("illustrazione", a, id));
    let ctx = ui.ctx();
    let known = ctx.data(|d| d.get_temp::<TextureHandle>(key));
    let t = known.unwrap_or_else(|| {
        let i = duck::artwork(a.png(), id);
        let opt = egui::TextureOptions { mipmap_mode: Some(egui::TextureFilter::Linear), ..egui::TextureOptions::LINEAR };
        let t = ctx.load_texture("illustrazione", i, opt);
        ctx.data_mut(|d| d.insert_temp(key, t.clone()));
        t
    });
    egui::Image::new(&t).paint_at(ui, r);
}

/// Un tasto: il bordo sotto è più alto, come il lato di uno vero.
pub fn cap(ui: &Ui, p: &Palette, key: Rect, text: &str, size: f32) {
    ui.painter().rect_filled(key.translate(vec2(0.0, 2.0)), duck::CONTROL, p.label_3);
    ui.painter().rect(key, duck::CONTROL, p.solid, Stroke::new(1.0_f32, p.label_3), StrokeKind::Inside);
    ui.painter().text(key.center(), Align2::CENTER_CENTER, text, FontId::proportional(size), p.label);
}

/// «Ctrl+Maiusc+C» o «⌘C», un tasto per volta.
fn split(keys: &str) -> Vec<&str> {
    match keys.strip_prefix('⌘') {
        Some(rest) => vec!["⌘", rest],
        // «Ctrl++»: l'ultimo è il tasto, non un separatore.
        None => match keys.strip_suffix("++") {
            Some(rest) => rest.split('+').chain(["+"]).collect(),
            None => keys.split('+').collect(),
        },
    }
}

/// Una combinazione disegnata; non si preme.
pub fn keys(ui: &mut Ui, p: &Palette, combo: &str) {
    const TALL: f32 = 24.0;
    let caps: Vec<(&str, f32)> = split(combo).into_iter().map(|k| (k, (ui.painter().layout_no_wrap(k.into(), FontId::proportional(11.5), p.label).size().x + 14.0).max(TALL))).collect();
    let wide = caps.iter().map(|c| c.1 + 5.0).sum::<f32>() - 5.0;
    let (r, resp) = ui.allocate_exact_size(vec2(wide, TALL + 4.0), Sense::hover());
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Label, true, combo));
    let mut x = r.left();
    for (k, w) in caps {
        let key = Rect::from_min_size(pos2(x, r.top() + 1.0), vec2(w, TALL));
        if k == "→" {
            cap(ui, p, key, "", 1.0);
            let (c, s) = (key.center(), Stroke::new(1.4_f32, p.label));
            ui.painter().line_segment([c - vec2(5.0, 0.0), c + vec2(5.0, 0.0)], s);
            ui.painter().line(vec![c + vec2(1.5, -3.5), c + vec2(5.0, 0.0), c + vec2(1.5, 3.5)], s);
        } else {
            cap(ui, p, key, k, 11.5);
        }
        x += w + 5.0;
    }
}

/// Cosa fa una riga, disegnato.
#[derive(Clone, Copy)]
pub enum Pic {
    /// Una finestra davanti a un'altra, che si intravede.
    Glass,
    /// Righe di testo coi colori.
    Tint,
    Drop,
    /// Le console di un gruppo e la loro shell.
    Grid,
    Revive,
    Tabs,
    /// Il testo di prima, sopra a quello di adesso.
    Recall,
    Prompt,
    Scroll,
    /// Un comando finito in grigio.
    Ghost,
    Select,
    RightClick,
    Lines,
    /// Un comando che cancella, fermato da una domanda.
    Risk,
    /// Lo stesso, dato da un agente.
    RiskAgent,
    /// Righe che non si ricordano.
    Private,
}

pub const SIZE: Vec2 = vec2(64.0, 42.0);

pub fn pic(ui: &mut Ui, p: &Palette, what: Pic) {
    let (r, _) = ui.allocate_exact_size(SIZE, Sense::hover());
    let g = ui.painter().with_clip_rect(r.expand(1.0).intersect(ui.clip_rect()));
    let edge = Stroke::new(1.0_f32, p.border);
    let blue = if ui.visuals().dark_mode { Color32::from_rgb(0x6F, 0xB1, 0xFF) } else { Color32::from_rgb(0x2E, 0x6B, 0xE6) };
    let bar = |x: f32, y: f32, w: f32, c: Color32| {
        g.rect_filled(Rect::from_min_size(r.min + vec2(x, y), vec2(w, 3.0)), 1, c);
    };
    let frame = || {
        g.rect(r, 4, p.solid, edge, StrokeKind::Inside);
    };
    // Il segno del prompt.
    let mark = |x: f32, y: f32| {
        let c = r.min + vec2(x, y);
        g.line(vec![c, c + vec2(3.0, 3.0), c + vec2(0.0, 6.0)], Stroke::new(1.5_f32, p.accent));
    };
    match what {
        Pic::Glass => {
            let back = Rect::from_min_size(r.min + vec2(1.0, 1.0), vec2(42.0, 28.0));
            g.rect(back, 4, p.accent, Stroke::NONE, StrokeKind::Inside);
            let front = Rect::from_min_size(r.min + vec2(20.0, 12.0), vec2(43.0, 29.0));
            g.rect(front, 4, duck::alpha(p.solid, 0xB4), Stroke::new(1.0_f32, p.label_3), StrokeKind::Inside);
            bar(26.0, 20.0, 26.0, p.label);
            bar(26.0, 27.0, 18.0, p.label);
        }
        Pic::Tint => {
            frame();
            for (y, row) in [[(14.0, blue), (24.0, p.label_3)], [(24.0, p.label_3), (12.0, p.green)], [(10.0, p.red), (28.0, p.label_3)]].into_iter().enumerate() {
                let mut x = 8.0;
                for (w, c) in row {
                    bar(x, 10.0 + 9.0 * y as f32, w, c);
                    x += w + 5.0;
                }
            }
        }
        Pic::Drop => {
            let c = r.center() + vec2(0.0, 1.0);
            let ring = |w: f32, a: u8| g.add(Shape::ellipse_stroke(c + vec2(0.0, 13.0), vec2(w, w * 0.24), Stroke::new(1.4_f32, duck::alpha(blue, a))));
            ring(25.0, 0x50);
            ring(14.0, 0xA0);
            g.add(Shape::convex_polygon(vec![c + vec2(0.0, -20.0), c + vec2(6.6, -5.6), c + vec2(-6.6, -5.6)], blue, Stroke::NONE));
            g.circle_filled(c + vec2(0.0, -2.5), 7.3, blue);
            g.circle_filled(c + vec2(-2.6, -1.0), 1.7, Color32::from_white_alpha(0xC0));
        }
        Pic::Grid => {
            for k in 0..4 {
                let at = r.min + vec2(33.0 * (k % 2) as f32, 14.5 * (k / 2) as f32);
                g.rect(Rect::from_min_size(at, vec2(31.0, 12.5)), 2, p.solid, edge, StrokeKind::Inside);
                g.rect_filled(Rect::from_min_size(at + vec2(4.0, 5.0), vec2(14.0, 2.5)), 1, p.label_3);
            }
            g.rect(Rect::from_min_size(r.min + vec2(0.0, 29.0), vec2(64.0, 13.0)), 2, p.solid, Stroke::new(1.0_f32, p.accent), StrokeKind::Inside);
            mark(5.0, 32.5);
            bar(12.0, 34.0, 24.0, p.label);
        }
        Pic::Revive => {
            frame();
            let c = r.center();
            for (a, tone) in [(0.0, p.green), (std::f32::consts::PI, p.accent)] {
                let arc: Vec<_> = (0..=14).map(|k| c + Vec2::angled(a + 0.35 + k as f32 * 0.16) * 11.0).collect();
                let (tip, way) = (arc[14], Vec2::angled(a + 0.35 + 14.0 * 0.16 + std::f32::consts::FRAC_PI_2));
                g.line(arc, Stroke::new(2.0_f32, tone));
                g.add(Shape::convex_polygon(vec![tip + way * 5.0, tip + way.rot90() * 4.0, tip - way.rot90() * 4.0], tone, Stroke::NONE));
            }
        }
        Pic::Tabs => {
            frame();
            for k in 0..3 {
                let t = Rect::from_min_size(r.min + vec2(5.0 + 18.5 * k as f32, 5.0), vec2(16.5, 8.0));
                g.rect_filled(t, 2, p.bg_pressed);
                if k == 0 {
                    g.rect_filled(Rect::from_min_size(t.left_bottom(), vec2(16.5, 1.5)), 0, p.accent);
                }
            }
            bar(8.0, 21.0, 34.0, p.label_2);
            bar(8.0, 29.0, 24.0, p.label_2);
        }
        Pic::Recall => {
            frame();
            bar(8.0, 7.0, 38.0, duck::alpha(p.label_3, 0x70));
            bar(8.0, 14.0, 26.0, duck::alpha(p.label_3, 0xB0));
            g.hline(r.x_range().shrink(6.0), r.top() + 21.5, Stroke::new(1.0_f32, p.border));
            mark(8.0, 27.0);
            bar(15.0, 28.5, 30.0, p.label);
        }
        Pic::Prompt => {
            frame();
            g.text(r.min + vec2(7.0, 13.0), Align2::LEFT_CENTER, '\u{f07b}', FontId::proportional(11.0), blue);
            bar(22.0, 11.5, 30.0, blue);
            mark(8.0, 25.0);
            bar(15.0, 26.5, 22.0, p.label);
        }
        Pic::Scroll => {
            frame();
            for k in 0..4 {
                bar(8.0, 7.0 + 8.0 * k as f32, [36.0, 26.0, 40.0, 20.0][k], p.label_2);
            }
            g.rect_filled(Rect::from_min_size(r.min + vec2(56.0, 5.0), vec2(3.0, 32.0)), 1, p.bg_pressed);
            g.rect_filled(Rect::from_min_size(r.min + vec2(56.0, 9.0), vec2(3.0, 12.0)), 1, p.accent);
        }
        Pic::Ghost => {
            frame();
            mark(8.0, 18.0);
            let f = FontId::monospace(9.5);
            let typed = g.text(r.min + vec2(15.0, 21.0), Align2::LEFT_CENTER, "apt", f.clone(), p.label);
            g.text(pos2(typed.right() + 1.0, typed.center().y), Align2::LEFT_CENTER, " upd…", f, p.label_3);
        }
        Pic::Select => {
            frame();
            bar(8.0, 11.0, 40.0, p.label_3);
            g.rect_filled(Rect::from_min_size(r.min + vec2(6.0, 17.5), vec2(34.0, 9.0)), 1, duck::alpha(p.accent, 0x60));
            bar(8.0, 20.5, 30.0, p.label);
            bar(8.0, 30.0, 22.0, p.label_3);
            let c = r.min + vec2(40.0, 22.0);
            let arrow = [(0.0, 0.0), (0.0, 13.0), (3.2, 10.0), (5.6, 14.6), (7.8, 13.5), (5.5, 9.2), (9.6, 9.0)].map(|(x, y)| c + vec2(x, y));
            // Concava: a pezzi.
            for t in [[0, 1, 2], [0, 2, 5], [0, 5, 6], [2, 3, 4], [2, 4, 5]] {
                g.add(Shape::convex_polygon(t.map(|k| arrow[k]).to_vec(), p.label, Stroke::NONE));
            }
        }
        Pic::RightClick => {
            let m = Rect::from_center_size(r.center(), vec2(27.0, 40.0));
            g.rect(m, 13, p.solid, Stroke::NONE, StrokeKind::Inside);
            let right = Rect::from_min_max(pos2(m.center().x, m.top()), pos2(m.right(), m.top() + 17.0));
            g.rect_filled(right, egui::CornerRadius { ne: 13, ..Default::default() }, p.accent);
            let s = Stroke::new(1.4_f32, p.label_2);
            g.rect_stroke(m, 13, s, StrokeKind::Inside);
            g.vline(m.center().x, m.top()..=m.top() + 17.0, s);
            g.hline(m.x_range(), m.top() + 17.0, s);
        }
        Pic::Lines => {
            frame();
            for k in 0..3 {
                mark(8.0, 6.0 + 11.0 * k as f32);
                bar(15.0, 7.5 + 11.0 * k as f32, [28.0, 20.0, 24.0][k], if k == 0 { p.label } else { p.label_3 });
            }
            g.text(r.min + vec2(53.0, 21.0), Align2::CENTER_CENTER, "?", FontId::proportional(16.0), p.accent);
        }
        Pic::Risk | Pic::RiskAgent => {
            frame();
            if matches!(what, Pic::Risk) {
                mark(8.0, 18.0);
            } else {
                g.text(r.min + vec2(11.0, 20.5), Align2::CENTER_CENTER, '\u{f06a9}', duck::glyph(11.0), p.accent);
            }
            g.text(r.min + vec2(20.0, 21.0), Align2::LEFT_CENTER, "rm", FontId::monospace(9.5), p.label);
            g.text(r.min + vec2(50.0, 21.0), Align2::CENTER_CENTER, '\u{ea6c}', duck::glyph(14.0), p.red);
        }
        Pic::Private => {
            frame();
            for k in 0..3 {
                bar(8.0, 9.0 + 10.0 * k as f32, [30.0, 20.0, 26.0][k], duck::alpha(p.label_3, 0x60));
            }
            g.text(r.min + vec2(50.0, 21.0), Align2::CENTER_CENTER, '\u{f05f9}', duck::glyph(16.0), p.accent);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_combination_becomes_its_keys() {
        assert_eq!(split("Ctrl+Maiusc+C"), ["Ctrl", "Maiusc", "C"]);
        assert_eq!(split("⌘F"), ["⌘", "F"]);
        assert_eq!(split("Ctrl++"), ["Ctrl", "+"]);
        assert_eq!(split("→"), ["→"]);
    }

    #[test]
    fn every_art_is_a_picture() {
        for a in [Art::Info, Art::Look, Art::Connections, Art::Groups, Art::Shell, Art::Hints, Art::Edit, Art::Vault, Art::VaultOpen, Art::VaultNew, Art::Updates, Art::Permits, Art::Ssh, Art::Telnet, Art::Serial, Art::Tcp, Art::Local] {
            assert!(eframe::icon_data::from_png_bytes(a.png()).is_ok());
        }
    }
}
