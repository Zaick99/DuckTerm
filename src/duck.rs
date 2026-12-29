//! La grafica: nero, o bianco, e un solo accento, l'arancio Duck. Tasti arrotondati, nessuna ombra,
//! pochi filetti; ciò che è attivo ha un filo di luce.

use std::sync::atomic::{AtomicU8, Ordering};

use crate::motion;
use eframe::egui::{
    self, Align2, Color32, CornerRadius, CursorIcon, FontFamily, FontId, Margin, Response, RichText, Sense, Stroke, TextStyle, Theme, Ui, Vec2, vec2,
};

#[derive(Clone, Copy)]
pub struct Palette {
    pub accent: Color32,
    pub accent_dark: Color32,
    /// L'accento quando è testo: sul bianco quello pieno non si legge.
    pub accent_text: Color32,
    /// Fondo di ciò che è scelto.
    pub chosen: Color32,
    pub accent_soft: Color32,
    /// Nero, non bianco: su arancio il bianco non passa AA.
    pub on_accent: Color32,
    pub label: Color32,
    pub label_2: Color32,
    pub label_3: Color32,
    /// Lo sfondo pieno, anche con la finestra trasparente: per ciò che copre altro.
    pub solid: Color32,
    pub bg_content: Color32,
    pub bg_sidebar: Color32,
    pub bg_toolbar: Color32,
    pub bg_field: Color32,
    pub bg_field_alt: Color32,
    pub bg_hover: Color32,
    pub bg_pressed: Color32,
    pub separator: Color32,
    pub border: Color32,
    pub green: Color32,
    pub red: Color32,
}

const fn rgb(v: u32) -> Color32 {
    Color32::from_rgb((v >> 16) as u8, (v >> 8) as u8, v as u8)
}

pub fn alpha(c: Color32, a: u8) -> Color32 {
    Color32::from_rgba_unmultiplied(c.r(), c.g(), c.b(), a)
}

static ACCENT: AtomicU8 = AtomicU8::new(0);

// Ordine persistito in settings.json: aggiungere solo in coda.
// Tema scuro, tema chiaro, testo sul bianco.
const COLORS: [(u32, u32, u32); 9] = [
    (0xFF7A1A, 0xFF6A00, 0xC24A00),
    (0xFF6363, 0xF45151, 0xBC2727),
    (0xFFCB36, 0xEBB400, 0x845C00),
    (0x49D779, 0x32C369, 0x137534),
    (0x2CD8BE, 0x1DBCA7, 0x006E62),
    (0x58CAFF, 0x27B3EB, 0x006D98),
    (0x5E9FFF, 0x508FFF, 0x2457B8),
    (0xB28AFF, 0xA178F6, 0x703DBB),
    (0xFF75B9, 0xF75BA4, 0xB5266D),
];

pub fn accent_id(id: u8) -> u8 {
    if usize::from(id) < COLORS.len() { id } else { 0 }
}

pub fn current_accent() -> u8 {
    ACCENT.load(Ordering::Relaxed)
}

pub fn palette(dark: bool) -> Palette {
    palette_for(dark, current_accent())
}

pub fn palette_for(dark: bool, id: u8) -> Palette {
    let mut p = base(dark);
    let id = accent_id(id);
    if id != 0 {
        let (night, day, text) = COLORS[usize::from(id)];
        p.accent = rgb(if dark { night } else { day });
        p.accent_dark = p.accent.lerp_to_gamma(Color32::BLACK, 0.06);
        p.accent_text = if dark { p.accent.lerp_to_gamma(Color32::WHITE, 0.18) } else { rgb(text) };
        p.accent_soft = alpha(p.accent, p.accent_soft.a());
    }
    p
}

#[test]
fn accent_defaults_and_icons() {
    let old: crate::model::Settings = serde_json::from_str("{}").unwrap();
    assert_eq!(old.accent, 0);
    let png = include_bytes!("../assets/settings/look.png");
    let original = artwork(png, 0);
    for id in 1..COLORS.len() as u8 {
        let updated = artwork(png, id);
        assert!(original.pixels() != updated.pixels());
        for (a, b) in original.pixels().iter().zip(updated.pixels()) {
            assert_eq!(a.a(), b.a());
            if a.r() == a.b() { assert_eq!(a, b); }
        }
        for dark in [true, false] {
            let p = palette_for(dark, id);
            assert_ne!(p.accent, base(dark).accent);
            assert_eq!(p.red, base(dark).red);
            assert_eq!(p.green, base(dark).green);
        }
    }
    assert_eq!(palette_for(true, 255).accent, base(true).accent);
}

fn base(dark: bool) -> Palette {
    if dark {
        Palette {
            accent: rgb(0xFF7A1A),
            accent_dark: rgb(0xE8640A),
            accent_text: rgb(0xFF9340),
            chosen: rgb(0x1F1F1F),
            accent_soft: alpha(rgb(0xFF7A1A), 0x26),
            on_accent: rgb(0x000000),
            label: rgb(0xF2F2F2),
            label_2: rgb(0xA0A0A0),
            label_3: rgb(0x858585),
            solid: rgb(0x000000),
            bg_content: rgb(0x000000),
            bg_sidebar: rgb(0x000000),
            bg_toolbar: rgb(0x000000),
            bg_field: rgb(0x0D0D0D),
            bg_field_alt: rgb(0x0D0D0D),
            bg_hover: rgb(0x181818),
            bg_pressed: rgb(0x262626),
            separator: rgb(0x1C1C1C),
            border: rgb(0x333333),
            green: rgb(0x2EE6A6),
            red: rgb(0xFF5C7A),
        }
    } else {
        Palette {
            accent: rgb(0xFF6A00),
            accent_dark: rgb(0xE65C00),
            accent_text: rgb(0xC24A00),
            chosen: rgb(0xEBEBEB),
            accent_soft: alpha(rgb(0xFF6A00), 0x1C),
            on_accent: rgb(0x000000),
            label: rgb(0x0A0A0A),
            label_2: rgb(0x595959),
            label_3: rgb(0x6B6B6B),
            solid: rgb(0xFFFFFF),
            bg_content: rgb(0xFFFFFF),
            bg_sidebar: rgb(0xFFFFFF),
            bg_toolbar: rgb(0xFFFFFF),
            bg_field: rgb(0xFFFFFF),
            bg_field_alt: rgb(0xF5F5F5),
            bg_hover: rgb(0xF2F2F2),
            bg_pressed: rgb(0xE0E0E0),
            separator: rgb(0xE8E8E8),
            border: rgb(0xC8C8C8),
            green: rgb(0x00A36C),
            red: rgb(0xE0244F),
        }
    }
}

/// Quanto è trasparente la finestra, in centesimi.
static GLASS: AtomicU8 = AtomicU8::new(0);

/// Oltre, il testo non si leggerebbe più.
pub const CLEAREST: u8 = 50;

pub fn set_glass(percent: u8) {
    GLASS.store(percent.min(CLEAREST), Ordering::Relaxed);
}

/// Quanto copre lo sfondo, da 0 a 1. Lo stende una volta sola `clear_color`, sotto a tutto.
pub fn cover() -> f32 {
    1.0 - f32::from(GLASS.load(Ordering::Relaxed)) / 100.0
}

/// Lo sfondo di un terminale. Trasparente e dello stesso colore della finestra: sotto c'è già.
pub fn ground(ui: &Ui, bg: Color32) -> Color32 {
    match cover() {
        k if k >= 1.0 => bg,
        _ if bg == ui.visuals().panel_fill => Color32::TRANSPARENT,
        k => bg.gamma_multiply(k),
    }
}

/// I colori della finestra: se è trasparente gli sfondi non si dipingono, c'è già quello di `clear_color`.
pub fn window_palette(dark: bool) -> Palette {
    let mut p = palette(dark);
    if cover() < 1.0 {
        for c in [&mut p.bg_content, &mut p.bg_sidebar, &mut p.bg_toolbar] {
            *c = Color32::TRANSPARENT;
        }
        // Dietro può esserci qualunque colore: più se ne vede, più i testi tenui si avvicinano a
        // quello pieno, e i filetti velano il fondo invece di coprirlo di un grigio che ci si perde.
        let k = (1.0 - cover()) * 100.0 / f32::from(CLEAREST);
        p.label_2 = p.label_2.lerp_to_gamma(p.label, 0.8 * k);
        p.label_3 = p.label_3.lerp_to_gamma(p.label, 0.7 * k);
        p.separator = alpha(p.label, 0x20);
    }
    p
}

pub const CONTROL: CornerRadius = CornerRadius::same(4);
pub const ROW: CornerRadius = CornerRadius::same(3);
pub const FIELD: CornerRadius = CornerRadius::same(4);
pub const PANEL: CornerRadius = CornerRadius::same(6);

/// La barra in alto: celle alte quanto lei, divise da filetti.
/// Sul telefono resta alta quanto serve al dito.
/// Schermo piccolo e dita al posto del mouse. `--features phone` lo mostra anche su un computer.
pub const PHONE: bool = cfg!(any(handheld, feature = "phone"));
pub const BAR: f32 = if PHONE { 46.0 } else { 34.0 };

/// Sul telefono il dito vuole bersagli più alti del mouse.
pub const HEIGHT: f32 = if PHONE { 40.0 } else { 30.0 };

pub fn install(ctx: &egui::Context) {
    fonts(ctx);
    ctx.options_mut(|o| o.zoom_with_keyboard = false);
    set_accent(ctx, 0);
}

pub fn set_accent(ctx: &egui::Context, id: u8) {
    ACCENT.store(accent_id(id), Ordering::Relaxed);
    for (theme, dark) in [(Theme::Dark, true), (Theme::Light, false)] {
        let p = palette(dark);
        ctx.style_mut_of(theme, |s| style(s, &p));
    }
    ctx.request_repaint();
}

/// Ricolora la parte arancio dei PNG, preservando sfondo, bianco e trasparenza.
pub fn artwork(png: &[u8], id: u8) -> egui::ColorImage {
    let mut image = eframe::icon_data::from_png_bytes(png).expect("illustrazione valida");
    if accent_id(id) != 0 {
        let color = palette_for(true, id).accent;
        for px in image.rgba.as_chunks_mut::<4>().0 {
            let chroma = px[0].saturating_sub(px[2]);
            if chroma == 0 { continue; }
            // La copertura dei bordi è proporzionale alla componente non grigia.
            let coverage = (f32::from(chroma) / 230.0).min(1.0);
            let neutral = f32::from(px[0]) - coverage * 255.0;
            for (dst, src) in px[..3].iter_mut().zip(color.to_array()) {
                *dst = (neutral + coverage * f32::from(src)).round() as u8;
            }
        }
    }
    egui::ColorImage::from_rgba_unmultiplied([image.width as usize, image.height as usize], &image.rgba)
}

fn style(s: &mut egui::Style, p: &Palette) {
    let v = &mut s.visuals;
    v.override_text_color = Some(p.label);
    v.panel_fill = p.bg_content;
    v.window_fill = p.bg_content;
    v.window_stroke = Stroke::new(1.0_f32, p.border);
    v.window_corner_radius = PANEL;
    v.menu_corner_radius = PANEL;
    v.extreme_bg_color = p.bg_field;
    v.weak_text_color = Some(p.label_3);
    v.selection.bg_fill = p.chosen;
    v.selection.stroke = Stroke::new(1.0_f32, p.accent);
    v.text_cursor.stroke = Stroke::new(2.0_f32, p.accent);
    v.hyperlink_color = p.accent_text;
    let w = &mut v.widgets;
    w.noninteractive.bg_stroke = Stroke::new(1.0_f32, p.separator);
    for (x, fill, line) in [
        (&mut w.inactive, p.bg_field, p.border),
        (&mut w.hovered, p.bg_hover, p.border),
        (&mut w.active, p.bg_pressed, p.accent),
        (&mut w.open, p.bg_hover, p.border),
    ] {
        x.corner_radius = CONTROL;
        x.bg_fill = fill;
        x.weak_bg_fill = fill;
        x.bg_stroke = Stroke::new(1.0_f32, line);
        x.fg_stroke = Stroke::new(1.0_f32, p.label);
        x.expansion = 0.0;
    }
    v.popup_shadow = egui::epaint::Shadow::NONE;
    v.window_shadow = v.popup_shadow;
    for (t, size) in [(TextStyle::Heading, 17.0), (TextStyle::Body, 13.0), (TextStyle::Button, 13.0), (TextStyle::Small, 11.0)] {
        s.text_styles.insert(t, FontId::proportional(size));
    }
    s.text_styles.insert(TextStyle::Monospace, FontId::monospace(12.0));
    s.spacing.item_spacing = vec2(8.0, 6.0);
    s.spacing.button_padding = vec2(10.0, 6.0);
    s.spacing.interact_size.y = if PHONE { 36.0 } else { 26.0 };
    s.spacing.menu_margin = Margin::same(6);
    // La rotella scorre anche ciò che va solo di lato, come la fila delle schede.
    s.always_scroll_the_only_direction = true;
}

/// Il grassetto del terminale.
pub const BOLD: &str = "mono-bold";
const NAME: &str = "nome";

/// Special Gothic per l'interfaccia e Martian Mono per il terminale; i simboli dei prompt e dei
/// file vengono da Nerd Fonts. Sono dentro l'eseguibile, uguali ovunque.
fn fonts(ctx: &egui::Context) {
    let mut f = egui::FontDefinitions::default();
    let all: [(&str, &'static [u8]); 5] = [
        ("text", include_bytes!("../assets/fonts/SpecialGothic-Regular.ttf")),
        ("mono", include_bytes!("../assets/fonts/MartianMono-Regular.ttf")),
        (BOLD, include_bytes!("../assets/fonts/MartianMono-Bold.ttf")),
        (NAME, include_bytes!("../assets/fonts/ArchivoBlack-Regular.ttf")),
        ("symbols", include_bytes!("../assets/fonts/SymbolsNerdFont-Regular.ttf")),
    ];
    for (n, b) in all {
        f.font_data.insert(n.into(), std::sync::Arc::new(egui::FontData::from_static(b)));
    }
    let mono = f.families.entry(FontFamily::Monospace).or_default();
    mono.insert(0, "mono".into());
    mono.push("symbols".into());
    let mut bold = mono.clone();
    bold[0] = BOLD.into();
    f.families.insert(FontFamily::Name(BOLD.into()), bold);
    f.families.insert(FontFamily::Name(NAME.into()), vec![NAME.into(), "text".into()]);
    let text = f.families.entry(FontFamily::Proportional).or_default();
    text.insert(0, "text".into());
    text.push("symbols".into());
    ctx.set_fonts(f);
}

pub fn display(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name(NAME.into()))
}

/// Il nome dell'app com'è nel suo logo: «Term» è arancione.
pub fn wordmark(ui: &mut Ui, p: &Palette, size: f32) {
    let mut job = egui::text::LayoutJob::default();
    let font = display(size);
    for (t, c) in [("Duck", p.label), ("Term", p.accent)] {
        job.append(t, 0.0, egui::TextFormat { font_id: font.clone(), color: c, ..Default::default() });
    }
    ui.label(job);
}

/// Un campo che nasconde ciò che si scrive. Non ricorda i passi per l'annulla: svuotato il campo,
/// Ctrl+Z ci rimetterebbe la password.
pub fn secret(ui: &mut Ui, edit: egui::TextEdit) -> Response {
    let r = ui.add(edit.password(true));
    forget_undo(ui.ctx(), r.id);
    r
}

pub fn forget_undo(ctx: &egui::Context, id: egui::Id) {
    if let Some(mut s) = egui::text_edit::TextEditState::load(ctx, id) {
        s.clear_undoer();
        s.store(ctx, id);
    }
}

/// Un campo di una riga. Sul telefono è più alto del suo testo, che sta comunque a metà.
pub fn field(s: &mut String) -> egui::TextEdit<'_> {
    egui::TextEdit::singleline(s).align(egui::Align2::LEFT_CENTER)
}

/// Bottone pieno, uno per schermata.
pub fn primary(ui: &mut Ui, p: &Palette, text: &str) -> Response {
    solid(ui, text, p.accent, p.accent_dark, p.on_accent)
}

pub fn danger(ui: &mut Ui, p: &Palette, text: &str) -> Response {
    let c = alpha(p.red, 0x2B);
    solid(ui, text, c, alpha(p.red, 0x59), p.red)
}

fn solid(ui: &mut Ui, text: &str, fill: Color32, down: Color32, fg: Color32) -> Response {
    let g = ui.painter().layout_no_wrap(text.into(), FontId::proportional(13.0), fg);
    let enabled = ui.is_enabled();
    let (rect, r) = ui.allocate_exact_size(vec2((g.size().x + 28.0).max(96.0), HEIGHT), Sense::click());
    r.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, enabled, text));
    // Sotto il mouse va a metà strada verso il colore premuto.
    let over = ui.ctx().animate_bool_with_time(r.id, enabled && r.hovered(), 0.12);
    ui.painter().rect_filled(rect, CONTROL, if r.is_pointer_button_down_on() { down } else { fill.lerp_to_gamma(down, over * 0.5) });
    if r.has_focus() {
        ui.painter().rect_stroke(rect, CONTROL, Stroke::new(2.0_f32, fg), egui::StrokeKind::Inside);
    }
    ui.painter().galley(rect.center() - g.size() / 2.0, g, fg);
    r.on_hover_cursor(CursorIcon::PointingHand)
}

/// Lo stesso, per la barra.
pub fn small_primary(ui: &mut Ui, p: &Palette, text: &str) -> Response {
    let b = egui::Button::new(RichText::new(text).size(12.0).color(p.on_accent)).stroke(Stroke::NONE).min_size(vec2(0.0, 22.0));
    ui.scope(|ui| {
        let w = &mut ui.visuals_mut().widgets;
        for (x, fill) in [(&mut w.inactive, p.accent), (&mut w.hovered, p.accent.lerp_to_gamma(p.accent_dark, 0.5)), (&mut w.active, p.accent_dark)] {
            x.weak_bg_fill = fill;
        }
        ui.spacing_mut().interact_size.y = 0.0;
        ui.spacing_mut().button_padding = vec2(10.0, 2.0);
        ui.add(b)
    })
    .inner
    .on_hover_cursor(CursorIcon::PointingHand)
}

pub fn soft(ui: &mut Ui, text: &str) -> Response {
    ui.add(egui::Button::new(text).min_size(Vec2::new(0.0, HEIGHT)))
}

/// Rettangolo dagli angoli tondi che sfuma dall'alto al basso.
fn fade(ui: &Ui, r: egui::Rect, radius: f32, top: Color32, bottom: Color32) {
    let at = |y: f32| top.lerp_to_gamma(bottom, ((y - r.top()) / r.height()).clamp(0.0, 1.0));
    let mut m = egui::Mesh::default();
    m.colored_vertex(r.center(), at(r.center().y));
    let inner = r.shrink(radius);
    const STEPS: u32 = 6;
    for (k, c) in [inner.right_bottom(), inner.left_bottom(), inner.left_top(), inner.right_top()].into_iter().enumerate() {
        for i in 0..=STEPS {
            let v = c + radius * Vec2::angled(std::f32::consts::FRAC_PI_2 * (k as f32 + i as f32 / STEPS as f32));
            m.colored_vertex(v, at(v.y));
        }
    }
    let n = 4 * (STEPS + 1);
    for i in 0..n {
        m.add_triangle(0, 1 + i, 1 + (i + 1) % n);
    }
    ui.painter().add(m);
}

/// Una scheda: quella attiva sfuma appena nel suo colore, con la sola linea sotto.
pub fn lit(ui: &Ui, p: &Palette, r: egui::Rect, tone: Color32, on: bool, hover: bool) {
    const ROUND: f32 = 3.0;
    if on {
        fade(ui, r, ROUND, alpha(tone, 0x00), alpha(tone, 0x2C));
        let line = egui::Rect::from_min_max(r.left_bottom() + vec2(ROUND + 2.0, -2.0), r.right_bottom() - vec2(ROUND + 2.0, 0.0));
        ui.painter().rect_filled(line, 1, tone);
    } else if hover {
        ui.painter().rect_filled(r, ROUND, p.bg_hover);
    }
}

/// Un interruttore; `tall` è la sua altezza.
pub fn switch(ui: &mut Ui, p: &Palette, on: bool, tall: f32, name: &str) -> Response {
    let (r, resp) = ui.allocate_exact_size(vec2(tall * 2.0, tall), Sense::click());
    resp.widget_info(|| egui::WidgetInfo::selected(egui::Role::Switch, true, on, name));
    let k = ui.ctx().animate_bool_with_time_and_easing(resp.id, on, 0.18, motion::out);
    ui.painter().rect_filled(r, tall / 2.0, p.bg_pressed.lerp_to_gamma(p.accent, k));
    if resp.has_focus() {
        ui.painter().rect_stroke(r.expand(2.0), tall / 2.0 + 2.0, Stroke::new(1.0_f32, p.accent), egui::StrokeKind::Outside);
    }
    let knob = egui::pos2(egui::lerp(r.left() + tall / 2.0..=r.right() - tall / 2.0, k), r.center().y);
    ui.painter().circle_filled(knob, tall * 0.35, p.label_2.lerp_to_gamma(p.on_accent, k));
    resp.on_hover_cursor(CursorIcon::PointingHand)
}

/// La freccia di ciò che si apre e si chiude: `turn` va da 0, chiuso, a 1.
pub fn arrow(ui: &Ui, at: egui::Pos2, turn: f32, c: Color32) {
    let v = |x: f32, y: f32| at + egui::emath::Rot2::from_angle(turn * std::f32::consts::FRAC_PI_2) * vec2(x, y);
    ui.painter().line(vec![v(-2.0, -4.0), v(2.0, 0.0), v(-2.0, 4.0)], Stroke::new(1.5_f32, c));
}

/// La barra è alta: le voci dei suoi menu no.
pub fn menu_padding(ui: &mut Ui) {
    ui.spacing_mut().interact_size.y = if PHONE { 36.0 } else { 26.0 };
    ui.spacing_mut().button_padding = vec2(8.0, 0.0);
}

/// In cima a un menu: di cosa parla.
pub fn menu_title(ui: &mut Ui, text: &str) {
    let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 22.0), Sense::hover());
    let c = palette(ui.visuals().dark_mode).label_2;
    let g = line(ui, text, 11.5, c, r.width() - 16.0);
    ui.painter().galley(r.left_center() + vec2(8.0, -g.size().y / 2.0), g, c);
}

/// Una voce che si accende e si spegne, o una fra tante: la spunta sta a destra e i nomi restano in fila
/// con le altre voci.
pub fn option(ui: &mut Ui, on: bool, label: &str) -> Response {
    let p = palette(ui.visuals().dark_mode);
    // Dentro un elenco stretto è la voce più lunga a dire quanto è largo.
    let need = if ui.wrap_mode() == egui::TextWrapMode::Extend { ui.painter().layout_no_wrap(label.into(), FontId::proportional(13.0), p.label).size().x + 37.0 } else { 0.0 };
    let (r, resp) = ui.allocate_exact_size(vec2(ui.available_width().max(need), ui.spacing().interact_size.y), Sense::click());
    resp.widget_info(|| egui::WidgetInfo::selected(egui::Role::CheckBox, true, on, label));
    if resp.hovered() || resp.has_focus() {
        ui.painter().rect_filled(r, CONTROL, if resp.is_pointer_button_down_on() { p.bg_pressed } else { p.bg_hover });
    }
    let g = line(ui, label, 13.0, p.label, r.width() - 36.0);
    ui.painter().galley(r.left_center() + vec2(8.0, -g.size().y / 2.0), g, p.label);
    tick(ui, r, on);
    resp
}

/// Una voce di un elenco: sceglierla mette `this` in `value`.
pub fn choice<T: PartialEq>(ui: &mut Ui, value: &mut T, this: T, label: impl AsRef<str>) {
    if option(ui, *value == this, label.as_ref()).clicked() {
        *value = this;
    }
}

/// La spunta in fondo a una riga.
pub fn tick(ui: &Ui, r: egui::Rect, on: bool) {
    if on {
        let c = r.right_center() - vec2(14.0, 0.0);
        let v = [vec2(-4.5, 0.0), vec2(-1.5, 3.0), vec2(4.5, -3.5)].map(|d| c + d);
        ui.painter().line(v.to_vec(), Stroke::new(1.75_f32, palette(ui.visuals().dark_mode).accent));
    }
}

/// Una scelta in un elenco che si apre, con la stessa freccia di tutto il resto.
pub fn combo(id: impl std::hash::Hash + std::fmt::Debug) -> egui::ComboBox<'static> {
    let style = |s: &mut egui::Style| {
        egui::containers::menu::menu_style(s);
        s.spacing.button_padding = vec2(8.0, 0.0);
    };
    egui::ComboBox::from_id_salt(id).popup_style(style.into()).icon(|ui, r, w, _| arrow(ui, r.center(), 1.0, w.fg_stroke.color))
}

/// Il titolo di ciò che si apre qui sotto con `reveal`: torna quanto è aperto.
pub fn more(ui: &mut Ui, p: &Palette, label: &str, open: &mut bool) -> f32 {
    let g = ui.painter().layout_no_wrap(label.into(), FontId::proportional(13.0), p.label_2);
    let (r, resp) = ui.allocate_exact_size(vec2(g.size().x + 26.0, ui.spacing().interact_size.y), Sense::click());
    resp.widget_info(|| egui::WidgetInfo::selected(egui::Role::Button, true, *open, label));
    let c = if resp.hovered() || resp.has_focus() { p.label } else { p.label_2 };
    let to = f32::from(u8::from(*open));
    let turn = motion::slide(ui.ctx(), resp.id.with("aperta"), to, to, 0.22, motion::out);
    arrow(ui, r.left_center() + vec2(5.0, 0.0), turn, c);
    ui.painter().galley_with_override_text_color(r.left_center() + vec2(16.0, -g.size().y / 2.0), g, c);
    if resp.on_hover_cursor(CursorIcon::PointingHand).clicked() {
        *open = !*open;
    }
    turn
}

fn folded() -> egui::Id {
    egui::Id::unique("voce aperta o chiusa ora")
}

/// Il contenuto di ogni menu: un pannello solo, largo sempre uguale. Le sezioni si aprono qui dentro
/// con `fold`; scegliere qualunque altra voce lo chiude.
pub fn menu<R>(ui: &mut Ui, add: impl FnOnce(&mut Ui) -> R) -> R {
    menu_padding(ui);
    ui.set_width(250.0);
    ui.spacing_mut().item_spacing.y = 2.0;
    let most = (ui.ctx().content_rect().height() - 70.0).max(120.0);
    let out = egui::ScrollArea::vertical().max_height(most).min_scrolled_height(most).show(ui, add).inner;
    let fold = ui.data_mut(|d| d.remove_temp::<bool>(folded())).is_some();
    if !fold && ui.input(|i| i.pointer.any_click()) && ui.rect_contains_pointer(ui.min_rect()) {
        ui.close();
    }
    out
}

/// Il menu del clic destro, uguale agli altri.
/// Un riquadro che ferma il resto. Sul telefono sta in alto: metà schermo è della tastiera.
pub fn modal(id: &str) -> egui::Modal {
    let id = egui::Id::unique(id);
    let m = egui::Modal::new(id);
    if PHONE { m.area(egui::Modal::default_area(id).anchor(egui::Align2::CENTER_TOP, vec2(0.0, 88.0))) } else { m }
}

/// La freccia che torna alla pagina prima, larga quanto un dito.
pub fn back(ui: &mut Ui, p: &Palette) -> bool {
    let (r, resp) = ui.allocate_exact_size(vec2(36.0, 44.0), Sense::click());
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, crate::lang::tr("Indietro")));
    let c = r.center() - vec2(6.0, 0.0);
    let s = Stroke::new(2.0_f32, p.label);
    ui.painter().add(egui::Shape::line(vec![c + vec2(5.0, -7.0), c - vec2(2.0, 0.0), c + vec2(5.0, 7.0)], s));
    resp.clicked()
}

pub fn context(resp: &Response, add: impl FnOnce(&mut Ui)) {
    egui::Popup::context_menu(resp).close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside).show(|ui| menu(ui, add));
}

/// Lo stesso menu, in un punto qualsiasi. Falso quando lo si è chiuso.
pub fn menu_at(ctx: &egui::Context, id: egui::Id, layer: egui::LayerId, at: egui::Pos2, add: impl FnOnce(&mut Ui)) -> bool {
    let mut open = true;
    egui::Popup::new(id, ctx.clone(), at, layer)
        .kind(egui::PopupKind::Menu)
        .layout(egui::Layout::top_down_justified(egui::Align::Min))
        .style(egui::containers::menu::menu_style)
        .gap(0.0)
        .close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside)
        .open_bool(&mut open)
        .show(|ui| menu(ui, add));
    open
}

pub fn menu_button(ui: &mut Ui, b: egui::Button<'_>, add: impl FnOnce(&mut Ui)) -> Response {
    let config = egui::containers::menu::MenuConfig::new().close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside);
    egui::containers::menu::MenuButton::from_button(b).config(config).ui(ui, |ui| menu(ui, add)).0
}

/// Una voce che ne contiene altre: si aprono sotto, nello stesso pannello, e chiudono la sorella.
pub fn fold(ui: &mut Ui, label: &str, add: impl FnOnce(&mut Ui)) {
    let p = palette(ui.visuals().dark_mode);
    let level = ui.scope_id().with("sezione");
    let me = level.with(label);
    let mut open = ui.data(|d| d.get_temp::<egui::Id>(level)) == Some(me);
    let (r, resp) = ui.allocate_exact_size(vec2(ui.available_width(), ui.spacing().interact_size.y), Sense::click());
    resp.widget_info(|| egui::WidgetInfo::selected(egui::Role::Button, true, open, label));
    if resp.clicked() {
        open = !open;
        ui.data_mut(|d| {
            d.insert_temp(level, if open { me } else { level });
            d.insert_temp(folded(), true);
        });
    }
    if open || resp.hovered() {
        ui.painter().rect_filled(r, ROW, if resp.hovered() { p.bg_hover } else { p.bg_field_alt });
    }
    let c = if open { p.accent } else { p.label_2 };
    ui.painter().text(r.left_center() + vec2(ui.spacing().button_padding.x, 0.0), Align2::LEFT_CENTER, label, FontId::proportional(13.0), p.label);
    let at = r.right_center() - vec2(14.0, 0.0);
    let turn = motion::slide(ui.ctx(), me.with("aperta"), if open { 1.0 } else { 0.0 }, if open { 1.0 } else { 0.0 }, 0.22, motion::out);
    arrow(ui, at, turn, c);
    reveal(ui, me, turn, |ui| {
        let body = egui::Frame::new().inner_margin(Margin { left: 14, ..Margin::ZERO }).show(ui, |ui| {
            ui.set_width(ui.available_width());
            add(ui);
        });
        let r = body.response.rect;
        ui.painter().vline(r.left() + 11.0, (r.top() + 3.0)..=(r.bottom() - 3.0), Stroke::new(1.0_f32, p.separator));
    });
}

/// Ciò che si apre si scopre dall'alto: la voce sotto scende insieme al bordo.
pub fn reveal(ui: &mut Ui, me: egui::Id, turn: f32, add: impl FnOnce(&mut Ui)) {
    if turn > 0.0 {
        let tall = me.with("alta");
        let room = ui.available_rect_before_wrap();
        let mut inner = ui.new_child(egui::UiBuilder::new().id_salt(me).max_rect(room));
        // La prima volta l'altezza non si sa ancora: quel fotogramma non mostra e non sposta niente.
        let seen = ui.data(|d| d.get_temp::<f32>(tall)).unwrap_or(0.0) * turn;
        if turn < 1.0 {
            inner.set_clip_rect(egui::Rect::from_min_size(room.min, vec2(room.width(), seen)).intersect(ui.clip_rect()));
            inner.set_opacity(turn);
        }
        add(&mut inner);
        let r = inner.min_rect();
        ui.data_mut(|d| d.insert_temp(tall, r.height()));
        ui.allocate_space(vec2(r.width(), if turn < 1.0 { seen } else { r.height() }));
    }
}

/// Una riga che, se non ci sta, finisce con «…».
pub fn line(ui: &Ui, text: &str, size: f32, c: Color32, room: f32) -> std::sync::Arc<egui::Galley> {
    let mut job = egui::text::LayoutJob::simple_singleline(text.into(), FontId::proportional(size), c);
    job.wrap = egui::text::TextWrapping::truncate_at_width(room.max(0.0));
    ui.painter().layout_job(job)
}

/// Lo stesso per un percorso, di cui conta la fine: si toglie dall'inizio, se si può una cartella intera.
pub fn path_line(ui: &Ui, path: &str, size: f32, c: Color32, room: f32) -> std::sync::Arc<egui::Galley> {
    let lay = |t: String| ui.painter().layout_no_wrap(t, FontId::proportional(size), c);
    let all = lay(path.into());
    let over = all.size().x - room;
    if over <= 0.0 {
        return all;
    }
    let dots = lay("…".into()).size().x;
    let from = all.rows.first().and_then(|r| r.glyphs.iter().position(|g| g.pos.x >= over + dots)).unwrap_or(0);
    let rest: Vec<char> = path.chars().skip(from).collect();
    let cut = rest.iter().position(|c| matches!(c, '/' | '\\')).filter(|n| *n + 1 < rest.len()).unwrap_or(0);
    lay(format!("…{}", rest[cut..].iter().collect::<String>()))
}

/// Il marcatore di stato: un punto pieno; più grande è il fondo di un'icona.
pub fn mark(ui: &Ui, at: egui::Pos2, size: f32, c: Color32) {
    ui.painter().rect_filled(egui::Rect::from_center_size(at, Vec2::splat(size)), if size > 12.0 { 3.0 } else { size / 2.0 }, c);
}

/// Per le azioni accanto a un testo, dove uno normale sposterebbe la riga.
pub fn small(ui: &mut Ui, text: &str) -> Response {
    ui.scope(|ui| {
        ui.spacing_mut().button_padding = Vec2::new(8.0, 3.0);
        ui.spacing_mut().interact_size.y = 0.0;
        ui.add(egui::Button::new(egui::RichText::new(text).size(11.5)))
    })
    .inner
}

/// Linguette con la pastiglia che scorre da quella vecchia alla nuova.
pub fn pills(ui: &mut Ui, p: &Palette, labels: &[&str], chosen: &mut usize) -> bool {
    let width = ui.available_width().min(120.0 * labels.len() as f32);
    let step = width / labels.len() as f32;
    let (rect, _) = ui.allocate_exact_size(vec2(width, HEIGHT), Sense::hover());
    ui.painter().rect_filled(rect, FIELD, p.bg_field_alt);
    let id = ui.scope_id().with("pill");
    let at = motion::slide(ui.ctx(), id, *chosen as f32, *chosen as f32, 0.34, motion::back);
    ui.painter().rect_stroke(rect, FIELD, Stroke::new(1.0_f32, p.border), egui::StrokeKind::Inside);
    // Un filo dentro al bordo, anche quando supera di slancio la prima o l'ultima.
    let pill = egui::Rect::from_min_size(rect.min + vec2(at * step, 0.0), vec2(step, HEIGHT)).intersect(rect).shrink(2.0);
    ui.painter().rect_filled(pill, ROW, p.accent);
    let mut changed = false;
    for (i, l) in labels.iter().enumerate() {
        let cell = egui::Rect::from_min_size(rect.min + vec2(step * i as f32, 0.0), vec2(step, HEIGHT));
        let r = ui.interact(cell, id.with(i), Sense::click()).on_hover_cursor(CursorIcon::PointingHand);
        r.widget_info(|| egui::WidgetInfo::selected(egui::Role::RadioButton, true, i == *chosen, *l));
        if r.clicked() && *chosen != i {
            *chosen = i;
            changed = true;
        }
        // Il testo cambia colore mentre la pastiglia ci passa sotto, non prima.
        let c = if r.hovered() { p.label } else { p.label_2 }.lerp_to_gamma(p.on_accent, under(at, i));
        ui.painter().text(cell.center(), Align2::CENTER_CENTER, l, FontId::proportional(13.0), c);
    }
    changed
}

/// Quanto la pastiglia, che è in `at`, sta sotto alla voce `i`.
fn under(at: f32, i: usize) -> f32 {
    (1.0 - (at - i as f32).abs()).clamp(0.0, 1.0)
}

/// Una scelta fra poche in una riga bassa: larga quanto le parole.
pub fn segments(ui: &mut Ui, p: &Palette, items: &[(String, &str)], chosen: &mut usize) {
    let h = if PHONE { 30.0 } else { 20.0 };
    let texts: Vec<_> = items.iter().map(|x| ui.painter().layout_no_wrap(x.0.clone(), FontId::proportional(11.5), Color32::PLACEHOLDER)).collect();
    let (all, _) = ui.allocate_exact_size(vec2(texts.iter().map(|g| g.size().x + 16.0).sum(), h), Sense::hover());
    ui.painter().rect_filled(all, CONTROL, p.bg_field_alt);
    let mut x = all.left();
    let cells: Vec<egui::Rect> = texts
        .iter()
        .map(|g| {
            let r = egui::Rect::from_min_size(egui::pos2(x, all.top()), vec2(g.size().x + 16.0, h));
            x = r.right();
            r
        })
        .collect();
    // Il posto si ricorda come numero della voce: i conteggi cambiano le larghezze senza farla scivolare.
    let at = motion::slide(ui.ctx(), ui.scope_id().with("scelta"), *chosen as f32, *chosen as f32, 0.26, motion::out);
    if let (Some(a), Some(b)) = (cells.get(at.floor() as usize), cells.get(at.ceil() as usize)) {
        let k = at.fract();
        ui.painter().rect_filled(egui::Rect::from_min_max(a.min.lerp(b.min, k), a.max.lerp(b.max, k)), CONTROL, p.accent);
    }
    for (i, (g, (label, tip))) in texts.into_iter().zip(items).enumerate() {
        let r = cells[i];
        let resp = ui.interact(r, ui.scope_id().with(("scelta", i)), Sense::click()).on_hover_cursor(CursorIcon::PointingHand).on_hover_text(*tip);
        resp.widget_info(|| egui::WidgetInfo::selected(egui::Role::RadioButton, true, i == *chosen, label));
        if resp.clicked() {
            *chosen = i;
        }
        let c = if resp.hovered() { p.label } else { p.label_2 }.lerp_to_gamma(p.on_accent, under(at, i));
        ui.painter().galley_with_override_text_color(r.center() - g.size() / 2.0, g, c);
    }
}

/// Stato: un quadratino del suo colore e il testo, su un velo dello stesso colore.
pub fn chip(ui: &mut Ui, text: &str, tone: Color32) -> Response {
    let fg = ui.visuals().text_color();
    let g = ui.painter().layout_no_wrap(text.into(), FontId::proportional(11.5), fg);
    let (r, resp) = ui.allocate_exact_size(g.size() + vec2(27.0, 6.0), Sense::hover());
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Label, true, text));
    ui.painter().rect_filled(r, CONTROL, alpha(tone, 0x1C));
    mark(ui, r.left_center() + vec2(11.0, 0.0), 6.0, tone);
    ui.painter().galley(r.left_top() + vec2(20.0, 3.0), g, fg);
    resp
}

pub fn caption(ui: &mut Ui, p: &Palette, text: &str) -> Response {
    ui.label(RichText::new(text).size(11.5).color(p.label_2))
}

/// Il testo di una domanda della sessione; un'impronta si legge a gruppi di quattro, nel carattere
/// del terminale, e un clic la copia.
pub fn ask_text(ui: &mut Ui, text: &str) {
    for part in text.split('\n') {
        let Some(at) = part.find("SHA256:") else {
            if part.is_empty() {
                ui.add_space(4.0);
            } else {
                ui.label(part);
            }
            continue;
        };
        let (before, print) = part.split_at(at);
        let (print, after) = print.split_at(print.find(' ').unwrap_or(print.len()));
        if !before.is_empty() || !after.is_empty() {
            ui.label(format!("{}{after}", before.trim_end()));
        }
        let code: Vec<char> = print["SHA256:".len()..].chars().collect();
        let groups = code.chunks(4).map(|c| c.iter().collect::<String>()).collect::<Vec<_>>().join(" ");
        let l = egui::Label::new(egui::RichText::new(format!("SHA256: {groups}")).monospace().size(11.5)).wrap().selectable(false).sense(Sense::click());
        if ui.add(l).on_hover_text(crate::lang::tr("Clic per copiarla")).on_hover_cursor(CursorIcon::PointingHand).clicked() {
            ui.ctx().copy_text(print.into());
        }
    }
}
