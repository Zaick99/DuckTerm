//! Le icone da mettere davanti a una scheda: un atlante solo. Quelle bianche si
//! colorano mentre si disegnano; le altre hanno già i colori del marchio.

use crate::lang::tr;
use std::sync::OnceLock;

use eframe::egui::{self, Color32, Rect, ScrollArea, Sense, TextureHandle, Ui, pos2, vec2};

use crate::duck::{self, Palette};

/// Le figure di `assets/icons.png`, nello stesso ordine.
const LIST: &str = include_str!("icons.txt");
const COLS: usize = 16;

pub struct Glyph {
    pub id: &'static str,
    pub title: &'static str,
    /// Nessuno: il disegno ha già i suoi.
    colour: Option<Color32>,
    section: &'static str,
}

pub fn all() -> &'static [Glyph] {
    static ALL: OnceLock<Vec<Glyph>> = OnceLock::new();
    ALL.get_or_init(|| {
        let mut section = "";
        let mut out = vec![];
        for l in LIST.lines() {
            if let Some(s) = l.strip_prefix('@') {
                section = s;
            } else if let [id, title, hex] = l.split('|').collect::<Vec<_>>()[..] {
                let colour = u32::from_str_radix(hex, 16).ok().map(|v| Color32::from_rgb((v >> 16) as u8, (v >> 8) as u8, v as u8));
                out.push(Glyph { id, title, colour, section });
            }
        }
        out
    })
}

static TONES: OnceLock<Vec<Color32>> = OnceLock::new();

/// Il colore che si nota di più in un disegno: la tinta con più superficie, o la media se è grigio.
fn main_tone(px: impl Iterator<Item = [u8; 4]>) -> Color32 {
    let mut bins = [[0f32; 4]; 13];
    for [r, g, b, a] in px {
        let (rgb, a) = ([r, g, b].map(f32::from), f32::from(a) / 255.0);
        let (max, min) = (rgb[0].max(rgb[1]).max(rgb[2]), rgb[0].min(rgb[1]).min(rgb[2]));
        let hue = egui::ecolor::Hsva::from(Color32::from_rgb(r, g, b)).h;
        let vivid = (max - min) / 255.0;
        for (bin, w) in [((hue * 12.0) as usize % 12, a * vivid), (12, a * 0.12)] {
            for (sum, v) in bins[bin].iter_mut().zip([rgb[0] * w, rgb[1] * w, rgb[2] * w, w]) {
                *sum += v;
            }
        }
    }
    let best = bins.into_iter().max_by(|a, b| a[3].total_cmp(&b[3])).unwrap_or_default();
    let [r, g, b] = [0, 1, 2].map(|i| (best[i] / best[3].max(0.001)) as u8);
    Color32::from_rgb(r, g, b)
}

/// Il colore principale di un'icona, leggibile sul tema in uso.
pub fn tone(ctx: &egui::Context, id: &str) -> Option<Color32> {
    let i = all().iter().position(|g| g.id == id)?;
    sheet(ctx);
    let c = all()[i].colour.or_else(|| TONES.get()?.get(i).copied())?;
    Some(readable(c, ctx.global_style().visuals.dark_mode))
}

fn sheet(ctx: &egui::Context) -> &'static TextureHandle {
    static SHEET: OnceLock<TextureHandle> = OnceLock::new();
    SHEET.get_or_init(|| {
        let i = eframe::icon_data::from_png_bytes(include_bytes!("../assets/icons.png")).expect("atlante nell'eseguibile");
        TONES.get_or_init(|| tones(&i.rgba, i.width as usize));
        let img = egui::ColorImage::from_rgba_unmultiplied([i.width as usize, i.height as usize], &i.rgba);
        let opt = egui::TextureOptions { mipmap_mode: Some(egui::TextureFilter::Linear), ..egui::TextureOptions::LINEAR };
        ctx.load_texture("icone", img, opt)
    })
}

/// Uno per icona; per quelle bianche, che hanno il colore nell'elenco, non serve.
fn tones(rgba: &[u8], width: usize) -> Vec<Color32> {
    let side = width / COLS;
    let one = |(i, g): (usize, &Glyph)| {
        if g.colour.is_some() {
            return Color32::WHITE;
        }
        let (x, y) = (i % COLS * side, i / COLS * side);
        main_tone((0..side * side).step_by(3).map(|k| {
            let at = ((y + k / side) * width + x + k % side) * 4;
            [rgba[at], rgba[at + 1], rgba[at + 2], rgba[at + 3]]
        }))
    };
    all().iter().enumerate().map(one).collect()
}

/// Il colore del marchio, schiarito o scurito quanto basta per leggersi sul tema in uso.
fn readable(c: Color32, dark: bool) -> Color32 {
    let luma = (0.299 * f32::from(c.r()) + 0.587 * f32::from(c.g()) + 0.114 * f32::from(c.b())) / 255.0;
    let (to, t) = if dark { (Color32::WHITE, (0.52 - luma) / (1.0 - luma).max(0.01)) } else { (Color32::BLACK, 1.0 - 0.5 / luma.max(0.01)) };
    c.lerp_to_gamma(to, t.clamp(0.0, 1.0))
}

/// Disegna l'icona; `false` se il nome non esiste (più) o è vuoto.
pub fn paint(ui: &Ui, id: &str, r: Rect) -> bool {
    paint_on(ui.painter(), id, r)
}

pub fn paint_on(on: &egui::Painter, id: &str, r: Rect) -> bool {
    let Some(i) = all().iter().position(|g| g.id == id) else { return false };
    let rows = all().len().div_ceil(COLS);
    let (w, h) = (1.0 / COLS as f32, 1.0 / rows as f32);
    let uv = Rect::from_min_size(pos2((i % COLS) as f32 * w, (i / COLS) as f32 * h), vec2(w, h));
    let dark = on.ctx().global_style().visuals.dark_mode;
    on.image(sheet(on.ctx()).id(), r, uv, all()[i].colour.map_or(Color32::WHITE, |c| readable(c, dark)));
    true
}

/// La griglia con cui sceglierla, alta `tall`. Torna l'icona premuta; vuota è «nessuna».
pub fn pick(ui: &mut Ui, p: &Palette, filter: &str, current: &str, tall: f32) -> Option<&'static str> {
    let mut chosen = None;
    let needle = filter.trim().to_lowercase();
    let hits: Vec<&Glyph> =
        all().iter().filter(|g| [g.id, g.title, tr(g.section)].iter().any(|s| s.to_lowercase().contains(&needle))).collect();
    ScrollArea::vertical().max_height(tall).auto_shrink(false).show(ui, |ui| {
        if hits.is_empty() {
            duck::caption(ui, p, tr("Nessuna icona con questo nome."));
        }
        for part in hits.chunk_by(|a, b| a.section == b.section) {
            duck::caption(ui, p, tr(part[0].section));
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing = vec2(8.0, 8.0);
                for g in part {
                    let (r, resp) = ui.allocate_exact_size(vec2(48.0, 48.0), Sense::click());
                    resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, g.title));
                    let k = duck::hover(ui, &resp);
                    let on = ui.ctx().animate_bool_with_time(resp.id.with("scelta"), g.id == current, 0.16);
                    ui.painter().rect(r, duck::PANEL, p.over.gamma_multiply(k * (1.0 - on)), egui::Stroke::new(1.5_f32, p.accent.gamma_multiply(on)), egui::StrokeKind::Inside);
                    ui.painter().rect_filled(r, duck::PANEL, p.accent_soft.gamma_multiply(on));
                    paint(ui, g.id, r.shrink(8.0 - 2.0 * k));
                    if resp.on_hover_cursor(egui::CursorIcon::PointingHand).on_hover_text(g.title).clicked() {
                        chosen = Some(g.id);
                    }
                }
            });
            ui.add_space(24.0);
        }
    });
    chosen
}

#[cfg(test)]
mod tests {
    #[test]
    fn atlas_matches_the_list() {
        let i = eframe::icon_data::from_png_bytes(include_bytes!("../assets/icons.png")).unwrap();
        let n = super::all().len();
        assert_eq!((i.width as usize, i.height as usize), (super::COLS * 64, n.div_ceil(super::COLS) * 64));
        let ids: std::collections::HashSet<_> = super::all().iter().map(|g| g.id).collect();
        assert_eq!(ids.len(), n);
        // Zabbix è rosso, Grafana arancione: il colore principale è quello che si vede.
        let tones = super::tones(&i.rgba, i.width as usize);
        for g in ["zabbix", "grafana"] {
            let k = super::all().iter().position(|x| x.id == g).unwrap();
            let c = super::all()[k].colour.unwrap_or(tones[k]);
            assert!(c.r() > 180 && c.b() < 90, "{g} {c:?}");
        }
    }
}
