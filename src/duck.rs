//! La grafica: nero, o bianco, e un solo accento, l'arancio Duck. Tasti arrotondati, ombra solo ai menu,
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
    /// Menu, tendine e dialoghi: un gradino sopra alla pagina.
    pub raised: Color32,
    /// Una voce di `raised` sotto il mouse.
    pub over: Color32,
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
            raised: rgb(0x161616),
            over: rgb(0x2A2A2A),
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
            raised: rgb(0xFBFBFB),
            over: rgb(0xEAEAEA),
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
pub const PANEL: CornerRadius = CornerRadius::same(8);
/// Le schede da scegliere e i menu.
pub const CARD: CornerRadius = CornerRadius::same(10);
/// Lo spazio fra una scheda e l'altra.
pub const GAP: f32 = 8.0;

pub fn grid(value: f32) -> f32 {
    (value / GAP).ceil() * GAP
}

/// La barra in alto: celle alte quanto lei, divise da filetti.
/// Sul telefono resta alta quanto serve al dito.
/// Schermo piccolo e dita al posto del mouse. `--features phone` lo mostra anche su un computer.
pub const PHONE: bool = cfg!(any(handheld, feature = "phone"));
pub const BAR: f32 = if PHONE { 48.0 } else { 40.0 };

/// Sul telefono il dito vuole bersagli più alti del mouse.
pub const HEIGHT: f32 = if PHONE { 40.0 } else { 32.0 };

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
    v.window_fill = p.raised;
    v.window_stroke = Stroke::new(1.0_f32, p.border);
    v.window_corner_radius = PANEL;
    v.menu_corner_radius = CARD;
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
    // Solo ciò che galleggia sopra alla pagina fa ombra.
    v.popup_shadow = egui::epaint::Shadow { offset: [0, 8], blur: 24, spread: 0, color: Color32::from_black_alpha(if v.dark_mode { 0x90 } else { 0x30 }) };
    v.window_shadow = v.popup_shadow;
    for (t, size) in [(TextStyle::Heading, BODY), (TextStyle::Body, BODY), (TextStyle::Button, NOTE), (TextStyle::Small, NOTE)] {
        let font = if t == TextStyle::Heading { display(size) } else { FontId::proportional(size) };
        s.text_styles.insert(t, font);
    }
    // Percorsi, comandi e chiavi: il carattere del terminale è largo, e a 17 sembra un titolo.
    s.text_styles.insert(TextStyle::Monospace, FontId::monospace(NOTE));
    s.spacing.item_spacing = Vec2::splat(GAP);
    s.spacing.button_padding = vec2(8.0, 8.0);
    s.spacing.interact_size.y = HEIGHT;
    s.spacing.menu_margin = Margin::same(8);
    // La rotella scorre anche ciò che va solo di lato, come la fila delle schede.
    s.always_scroll_the_only_direction = true;
}

/// Il margine ai lati di una pagina: la colonna sta al centro, larga quanto si legge bene.
pub fn margin(room: f32) -> f32 {
    ((room - 720.0) / 2.0).max(if room < 520.0 { 12.0 } else { 24.0 })
}

/// Scala tipografica dell'interfaccia, in punti logici. Il terminale usa il font del profilo.
pub const NOTE: f32 = 13.0;
pub const BODY: f32 = 17.0;
pub const UNIT: f32 = 28.0;
pub const VALUE: f32 = 72.0;

/// Il grassetto del terminale.
pub const BOLD: &str = "mono-bold";
const NAME: &str = "semibold";
const ICONS: &str = "icone";

/// Special Gothic per l'interfaccia e Martian Mono per il terminale; i simboli dei prompt e dei
/// file vengono da Nerd Fonts. Sono dentro l'eseguibile, uguali ovunque.
fn fonts(ctx: &egui::Context) {
    let mut f = egui::FontDefinitions::default();
    let all: [(&str, &'static [u8]); 5] = [
        ("text", include_bytes!("../assets/fonts/SpecialGothic-Regular.ttf")),
        ("mono", include_bytes!("../assets/fonts/MartianMono-Regular.ttf")),
        (BOLD, include_bytes!("../assets/fonts/MartianMono-Bold.ttf")),
        (NAME, include_bytes!("../assets/fonts/Archivo-SemiBold.ttf")),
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
    f.families.insert(FontFamily::Name(ICONS.into()), vec!["symbols".into(), "text".into()]);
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

/// Il carattere delle icone: i simboli vengono prima, nessuna lettera ne prende il posto.
pub fn glyph(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name(ICONS.into()))
}

/// Quanto è acceso ciò che sta sotto il mouse, o ha la tastiera.
pub fn hover(ui: &Ui, r: &Response) -> f32 {
    ui.ctx().animate_bool_with_time_and_easing(r.id.with("sopra"), r.enabled() && (r.hovered() || r.has_focus()), 0.14, motion::out)
}

/// Quanto è premuto.
fn pressed(ui: &Ui, r: &Response) -> f32 {
    ui.ctx().animate_bool_with_time_and_easing(r.id.with("premuto"), r.is_pointer_button_down_on(), 0.09, motion::out)
}

/// Com'è fatto un tasto: misure e colori.
struct Look {
    size: f32,
    pad: f32,
    tall: f32,
    least: f32,
    fill: Color32,
    down: Color32,
    line: Color32,
    fg: Color32,
}

/// Bottone pieno, uno per schermata.
pub fn primary(ui: &mut Ui, p: &Palette, text: &str) -> Response {
    primary_with(ui, p, None, text)
}

pub fn primary_with(ui: &mut Ui, p: &Palette, icon: Option<char>, text: &str) -> Response {
    push(ui, icon, text, Look { size: NOTE, pad: 16.0, tall: HEIGHT, least: 96.0, fill: p.accent, down: p.accent_dark, line: Color32::TRANSPARENT, fg: p.on_accent })
}

pub fn start_button(ui: &mut Ui, p: &Palette, icon: Option<char>, text: &str, primary: bool, tall: f32) -> Response {
    let (fill, down, line, fg) = if primary {
        (p.accent, p.accent_dark, Color32::TRANSPARENT, p.on_accent)
    } else {
        (p.bg_field_alt, p.over, p.border, p.label)
    };
    if let Some(c) = icon && ui.available_width() < 480.0 {
        let r = push(ui, None, "", Look { size: NOTE, pad: 0.0, tall, least: tall, fill, down, line, fg });
        ui.painter().text(r.rect.center(), egui::Align2::CENTER_CENTER, c, glyph(16.0), fg);
        r.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, ui.is_enabled(), text));
        return r.on_hover_text(text);
    }
    push(ui, icon, text, Look { size: NOTE, pad: 16.0, tall, least: if primary { 96.0 } else { 0.0 }, fill, down, line, fg })
}

pub fn danger(ui: &mut Ui, p: &Palette, text: &str) -> Response {
    danger_with(ui, p, None, text)
}

pub fn danger_with(ui: &mut Ui, p: &Palette, icon: Option<char>, text: &str) -> Response {
    push(ui, icon, text, Look { size: NOTE, pad: 16.0, tall: HEIGHT, least: if icon.is_some() { 0.0 } else { 96.0 }, fill: alpha(p.red, 0x2B), down: alpha(p.red, 0x59), line: Color32::TRANSPARENT, fg: p.red })
}

/// Un tasto: si accende sotto il mouse e si abbassa quando lo si preme.
fn push(ui: &mut Ui, icon: Option<char>, text: &str, k: Look) -> Response {
    let g = ui.painter().layout_no_wrap(text.into(), FontId::proportional(k.size), k.fg);
    let mark = icon.map(|c| ui.painter().layout_no_wrap(c.into(), glyph(k.size + 2.0), k.fg));
    let lead = if mark.is_some() { k.size + 9.0 } else { 0.0 };
    let enabled = ui.is_enabled();
    let (rect, r) = ui.allocate_exact_size(vec2((g.size().x + lead + 2.0 * k.pad).max(k.least), k.tall), Sense::click());
    r.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, enabled, text));
    let (over, low) = (hover(ui, &r), pressed(ui, &r));
    let at = rect.shrink(1.5 * low);
    ui.painter().rect(at, FIELD, k.fill.lerp_to_gamma(k.down, (over * 0.6 + low * 0.4).min(1.0)), Stroke::new(1.0_f32, k.line), egui::StrokeKind::Inside);
    if r.has_focus() {
        ui.painter().rect_stroke(rect, FIELD, Stroke::new(2.0_f32, k.fg), egui::StrokeKind::Inside);
    }
    let x = rect.center().x - (g.size().x + lead) / 2.0;
    if let Some(m) = mark {
        ui.painter().galley(egui::pos2(x, rect.center().y - m.size().y / 2.0), m, k.fg);
    }
    ui.painter().galley(egui::pos2(x + lead, rect.center().y - g.size().y / 2.0), g, k.fg);
    r.on_hover_cursor(CursorIcon::PointingHand)
}

/// Lo stesso, per la barra.
pub fn small_primary(ui: &mut Ui, p: &Palette, text: &str) -> Response {
    let b = egui::Button::new(RichText::new(text).size(NOTE).color(p.on_accent)).stroke(Stroke::NONE).min_size(vec2(0.0, 22.0));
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
    soft_with(ui, None, text)
}

pub fn soft_with(ui: &mut Ui, icon: Option<char>, text: &str) -> Response {
    let p = palette(ui.visuals().dark_mode);
    push(ui, icon, text, Look { size: NOTE, pad: 16.0, tall: HEIGHT, least: 0.0, fill: p.bg_field_alt, down: p.over, line: p.border, fg: p.label })
}

/// Un tasto di sola icona; il nome compare fermandocisi sopra.
pub fn icon_button(ui: &mut Ui, p: &Palette, icon: char, name: &str, bad: bool) -> Response {
    let enabled = ui.is_enabled();
    let (r, resp) = ui.allocate_exact_size(Vec2::splat(HEIGHT), Sense::click());
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, enabled, name));
    let (k, low) = (hover(ui, &resp), pressed(ui, &resp));
    let hot = if bad { p.red } else { p.accent };
    ui.painter().rect(r.shrink(1.5 * low), FIELD, p.bg_field_alt.lerp_to_gamma(p.over, k), Stroke::new(1.0_f32, p.border.lerp_to_gamma(hot, k)), egui::StrokeKind::Inside);
    ui.painter().text(r.center(), Align2::CENTER_CENTER, icon, glyph(15.0), p.label.lerp_to_gamma(hot, k));
    resp.on_hover_text(name).on_hover_cursor(CursorIcon::PointingHand)
}

/// Un comando, com'è: nel suo riquadro, col carattere del terminale e le parti distinte dal colore. Senza
/// `shell` è testo qualunque, e non si colora.
pub fn code(ui: &mut Ui, p: &Palette, text: &str, shell: bool, most: f32) {
    let frame = egui::Frame::new().fill(p.bg_field_alt).stroke(Stroke::new(1.0_f32, p.border)).corner_radius(PANEL).inner_margin(Margin::symmetric(16, 8));
    frame.show(ui, |ui| {
        ui.set_width(ui.available_width());
        egui::ScrollArea::vertical().id_salt("codice").max_height(most).auto_shrink([false, true]).show(ui, |ui| {
            ui.horizontal_top(|ui| {
                ui.spacing_mut().item_spacing.x = 8.0;
                if shell {
                    ui.add(egui::Label::new(RichText::new("❯").monospace().size(NOTE).color(p.accent)).selectable(false));
                }
                let job = if shell { shell_job(text, p) } else { egui::text::LayoutJob::simple(text.into(), FontId::monospace(NOTE), p.label, 0.0) };
                ui.add(egui::Label::new(job).wrap().selectable(true));
            });
        });
    });
}

/// I colori di un comando. Il testo resta identico: chi conferma deve leggere ciò che parte davvero.
fn shell_job(text: &str, p: &Palette) -> egui::text::LayoutJob {
    let mut job = egui::text::LayoutJob::default();
    let mut put = |s: &str, c: Color32| job.append(s, 0.0, egui::TextFormat::simple(FontId::monospace(NOTE), c));
    let mut first = true;
    let mut rest = text;
    while let Some(c) = rest.chars().next() {
        let len = |f: &dyn Fn(char) -> bool| rest.find(|c| !f(c)).unwrap_or(rest.len());
        let (n, tone) = if c.is_whitespace() {
            (len(&char::is_whitespace), p.label)
        } else if "|;&()".contains(c) {
            first = true;
            (len(&|c| "|;&()".contains(c)), p.label_3)
        } else if "<>".contains(c) {
            (len(&|c| "<>".contains(c)), p.label_3)
        } else if c == '"' || c == '\'' {
            first = false;
            (rest[1..].find(c).map_or(rest.len(), |i| i + 2), p.label_2)
        } else {
            let n = len(&|c| !c.is_whitespace() && !"|;&()<>\"'".contains(c));
            let word = &rest[..n];
            let tone = if c == '-' {
                p.label_2
            } else if c == '$' {
                p.accent_text
            } else if first && !word.contains('=') {
                first = false;
                p.accent_text
            } else {
                p.label
            };
            (n, tone)
        };
        put(&rest[..n], tone);
        rest = &rest[n..];
    }
    job
}

/// Un tasto basso che resta premuto finché ciò che mostra è aperto.
pub fn toggle(ui: &mut Ui, text: &str, on: bool) -> Response {
    let p = palette(ui.visuals().dark_mode);
    let look = Look { size: NOTE, pad: 8.0, tall: if PHONE { 32.0 } else { 24.0 }, least: 0.0, fill: if on { p.chosen } else { p.bg_field_alt }, down: p.over, line: if on { p.accent } else { p.border }, fg: if on { p.accent_text } else { p.label } };
    let r = push(ui, None, text, look);
    r.widget_info(|| egui::WidgetInfo::selected(egui::Role::Button, true, on, text));
    r
}

/// Un tasto basso che apre un menu, con la freccia in fondo; `dot` è lo stato di ciò che contiene. Con
/// `stay` il menu resta aperto scegliendo, per chi ne cambia più d'una.
pub fn drop(ui: &mut Ui, text: &str, dot: Option<Color32>, stay: bool, add: impl FnOnce(&mut Ui)) -> Response {
    let p = palette(ui.visuals().dark_mode);
    let g = ui.painter().layout_no_wrap(text.into(), FontId::proportional(NOTE), p.label);
    let lead = if dot.is_some() { 13.0 } else { 0.0 };
    let (r, resp) = ui.allocate_exact_size(vec2(g.size().x + lead + 33.0, if PHONE { 32.0 } else { 24.0 }), Sense::click());
    let popup = egui::Popup::menu(&resp).close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside);
    let open = popup.is_open();
    resp.widget_info(|| egui::WidgetInfo::selected(egui::Role::Button, true, open, text));
    let k = hover(ui, &resp).max(f32::from(u8::from(open)));
    ui.painter().rect(r, FIELD, p.bg_field_alt.lerp_to_gamma(p.over, k), Stroke::new(1.0_f32, if open || resp.has_focus() { p.accent } else { p.border }), egui::StrokeKind::Inside);
    if let Some(c) = dot {
        mark(ui, r.left_center() + vec2(12.0, 0.0), 6.0, c);
    }
    ui.painter().galley(egui::pos2(r.left() + 9.0 + lead, r.center().y - g.size().y / 2.0), g, p.label);
    arrow(ui, r.right_center() - vec2(12.0, 0.0), 1.0, p.label_2.lerp_to_gamma(p.accent, k));
    popup.show(|ui| {
        if stay {
            // `menu` si chiude a ogni scelta, tranne quando si apre una sua sezione.
            ui.data_mut(|d| d.insert_temp(folded(), true));
        }
        menu(ui, add);
    });
    resp.on_hover_cursor(CursorIcon::PointingHand)
}

/// I tasti di una risposta, da destra: per primo quello pieno, poi le alternative.
pub fn answers<R>(ui: &mut Ui, add: impl FnOnce(&mut Ui) -> R) -> R {
    ui.allocate_ui_with_layout(vec2(ui.available_width(), HEIGHT), egui::Layout::right_to_left(egui::Align::Center), add).inner
}

/// Una riga che mette in guardia.
pub fn warning(ui: &mut Ui, p: &Palette, text: &str) {
    let frame = egui::Frame::new().fill(alpha(p.red, 0x14)).stroke(Stroke::new(1.0_f32, alpha(p.red, 0x50))).corner_radius(PANEL).inner_margin(Margin::symmetric(16, 8));
    frame.show(ui, |ui| {
        ui.set_width(ui.available_width());
        ui.horizontal_top(|ui| {
            ui.label(RichText::new('\u{ea6c}').font(glyph(14.0)).color(p.red));
            ui.vertical(|ui| ui.label(RichText::new(text).size(BODY)));
        });
    });
}

/// Una scheda da scegliere: sotto il mouse si solleva e il bordo prende colore. Torna dove è dipinta.
pub fn card(ui: &mut Ui, p: &Palette, size: Vec2, on: bool, name: &str, sense: Sense) -> (egui::Rect, Response, f32) {
    let (r, resp) = ui.allocate_exact_size(size, sense);
    resp.widget_info(|| egui::WidgetInfo::selected(egui::Role::Button, true, on, name));
    if resp.gained_focus() {
        resp.scroll_to_me(None);
    }
    let (k, low) = (hover(ui, &resp), pressed(ui, &resp));
    let chosen = ui.ctx().animate_bool_with_time_and_easing(resp.id.with("scelta"), on, 0.2, motion::out);
    let at = r.translate(vec2(0.0, -2.0 * k * (1.0 - low))).shrink(1.5 * low);
    let line = p.border.lerp_to_gamma(p.accent, if resp.has_focus() { 1.0 } else { chosen.max(k * 0.75) });
    let fill = p.bg_field_alt.gamma_multiply(cover()).lerp_to_gamma(p.bg_hover, k);
    ui.painter().rect(at, CARD, fill, Stroke::new(1.0 + 0.5 * chosen, line), egui::StrokeKind::Inside);

    (at, resp.on_hover_cursor(CursorIcon::PointingHand), k)
}

/// Quanto è larga una di due schede affiancate; con poco posto stanno una sotto l'altra.
pub fn half(ui: &Ui) -> f32 {
    let w = ui.available_width();
    if w < 430.0 { w } else { ((w - GAP) / 2.0).floor() }
}

/// Le schede, in righe da due.
pub fn pairs(ui: &mut Ui, add: impl FnOnce(&mut Ui, f32)) {
    let w = half(ui);
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing = Vec2::splat(GAP);
        add(ui, w);
    });
}

/// Un'icona sul suo fondo.
pub fn plate(ui: &Ui, p: &Palette, r: egui::Rect, icon: char) {
    ui.painter().text(r.center(), Align2::CENTER_CENTER, icon, glyph(r.height() * 0.5), p.label_2);
}

/// Un riquadro di campi, col suo segno e il suo titolo.
pub fn section<R>(ui: &mut Ui, p: &Palette, icon: char, title: &str, add: impl FnOnce(&mut Ui) -> R) -> R {
    let frame = egui::Frame::new().fill(p.bg_field_alt.gamma_multiply(cover())).stroke(Stroke::new(1.0_f32, p.separator)).corner_radius(CARD).inner_margin(Margin::symmetric(16, 16));
    frame.show(ui, |ui| {
        ui.set_width(ui.available_width());
        ui.horizontal(|ui| {
            let (r, _) = ui.allocate_exact_size(Vec2::splat(26.0), Sense::hover());
            plate(ui, p, r, icon);
            ui.label(RichText::new(title).font(display(NOTE)));
        });
        ui.add_space(GAP);
        add(ui)
    })
    .inner
}

/// Un riquadro che si apre premendo la sua testata; chiuso, dice cosa c'è dentro.
pub fn fold_section(ui: &mut Ui, p: &Palette, icon: char, title: &str, about: &str, open: &mut bool, add: impl FnOnce(&mut Ui)) {
    let frame = egui::Frame::new().fill(p.bg_field_alt.gamma_multiply(cover())).stroke(Stroke::new(1.0_f32, p.separator)).corner_radius(CARD).inner_margin(Margin::symmetric(16, 16));
    frame.show(ui, |ui| {
        ui.set_width(ui.available_width());
        let (r, resp) = ui.allocate_exact_size(vec2(ui.available_width(), 32.0), Sense::click());
        resp.widget_info(|| egui::WidgetInfo::selected(egui::Role::Button, true, *open, title));
        let k = hover(ui, &resp);
        if resp.on_hover_cursor(CursorIcon::PointingHand).clicked() {
            *open = !*open;
        }
        let to = f32::from(u8::from(*open));
        let me = ui.scope_id().with(("riquadro", title));
        let turn = motion::slide(ui.ctx(), me, to, to, 0.22, motion::out);
        ui.painter().rect_filled(r.expand2(vec2(8.0, 5.0)), PANEL, p.bg_hover.gamma_multiply(k));
        plate(ui, p, egui::Rect::from_center_size(r.left_center() + vec2(13.0, 0.0), Vec2::splat(26.0)), icon);
        for (text, font, y, c) in [(title, display(NOTE), -8.0, p.label), (about, FontId::proportional(NOTE), 9.0, p.label_2)] {
            let mut job = egui::text::LayoutJob::simple_singleline(text.into(), font, c);
            job.wrap = egui::text::TextWrapping::truncate_at_width((r.width() - 64.0).max(0.0));
            let g = ui.painter().layout_job(job);
            ui.painter().galley(r.left_center() + vec2(36.0, y - g.size().y / 2.0), g, c);
        }
        arrow(ui, r.right_center() - vec2(8.0, 0.0), turn, p.label_2.lerp_to_gamma(p.accent, k.max(turn)));
        reveal(ui, me.with("dentro"), turn, |ui| {
            ui.add_space(GAP);
            add(ui);
        });
    });
}

/// I passi di una creazione guidata: quelli fatti hanno la spunta, e la linea si riempie andando avanti.
pub fn steps(ui: &mut Ui, p: &Palette, names: &[&str], at: usize) {
    const ROUND: f32 = 13.0;
    let (r, resp) = ui.allocate_exact_size(vec2(ui.available_width().min(170.0 * names.len() as f32), 48.0), Sense::hover());
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Label, true, format!("{} / {}: {}", at + 1, names.len(), names[at])));
    let go = motion::slide(ui.ctx(), ui.scope_id().with("passi"), at as f32, at as f32, 0.36, motion::out);
    let step = r.width() / names.len() as f32;
    let center = |i: f32| egui::pos2(r.left() + step * (i + 0.5), r.top() + ROUND + 1.0);
    let (first, last, y) = (center(0.0).x, center(names.len() as f32 - 1.0).x, center(0.0).y);
    ui.painter().hline(first..=last, y, Stroke::new(2.0_f32, p.separator));
    ui.painter().hline(first..=center(go).x, y, Stroke::new(2.0_f32, p.accent));
    for (i, name) in names.iter().enumerate() {
        let c = center(i as f32);
        let k = (go - i as f32 + 1.0).clamp(0.0, 1.0);
        let now = 1.0 - (go - i as f32).abs().min(1.0);
        ui.painter().circle_filled(c, ROUND + 4.0 * now, alpha(p.accent, (0x30 as f32 * now) as u8));
        ui.painter().circle(c, ROUND, p.bg_pressed.lerp_to_gamma(p.accent, k), Stroke::NONE);
        if i < at {
            let v = [vec2(-4.5, 0.0), vec2(-1.5, 3.0), vec2(4.5, -3.5)].map(|d| c + d);
            ui.painter().line(v.to_vec(), Stroke::new(2.0_f32, p.on_accent));
        } else {
            ui.painter().text(c, Align2::CENTER_CENTER, i + 1, FontId::proportional(NOTE), p.label_2.lerp_to_gamma(p.on_accent, k));
        }
        let tone = p.label_2.lerp_to_gamma(p.label, now);
        let g = line(ui, name, NOTE, tone, step - 6.0);
        ui.painter().galley(egui::pos2(c.x - g.size().x / 2.0, r.bottom() - g.size().y), g, tone);
    }
}

/// Una sola linea sotto la scheda attiva.
pub fn lit(ui: &Ui, p: &Palette, r: egui::Rect, tone: Color32, on: bool, hover: bool) {
    const ROUND: f32 = 4.0;
    if on {
        ui.painter().rect_filled(r, CONTROL, p.bg_field_alt);
        let line = egui::Rect::from_min_max(r.left_bottom() + vec2(ROUND, -2.0), r.right_bottom() - vec2(ROUND, 0.0));
        ui.painter().rect_filled(line, 1, tone);
    } else if hover {
        ui.painter().rect_filled(r, CONTROL, p.bg_hover);
    }
}

/// Un interruttore; `tall` è la sua altezza.
pub fn switch(ui: &mut Ui, p: &Palette, on: bool, tall: f32, name: &str) -> Response {
    let (r, resp) = ui.allocate_exact_size(vec2(tall * 2.0, tall), Sense::click());
    resp.widget_info(|| egui::WidgetInfo::selected(egui::Role::Switch, true, on, name));
    knob(ui, p, r, resp.id, on);
    if resp.has_focus() {
        ui.painter().rect_stroke(r.expand(2.0), tall / 2.0 + 2.0, Stroke::new(1.0_f32, p.accent), egui::StrokeKind::Outside);
    }
    resp.on_hover_cursor(CursorIcon::PointingHand)
}

/// Un interruttore col suo testo accanto, premibile anche sul testo. Vero se è cambiato.
pub fn check(ui: &mut Ui, p: &Palette, on: &mut bool, label: &str) -> bool {
    let mut hit = false;
    ui.horizontal(|ui| {
        hit = switch(ui, p, *on, 16.0, label).clicked();
        hit |= ui.add(egui::Label::new(label).wrap().selectable(false).sense(Sense::click())).on_hover_cursor(CursorIcon::PointingHand).clicked();
    });
    *on ^= hit;
    hit
}

/// Il disegno di un interruttore. A metà corsa il pomello si allunga.
pub fn knob(ui: &Ui, p: &Palette, r: egui::Rect, id: egui::Id, on: bool) {
    let k = ui.ctx().animate_bool_with_time_and_easing(id, on, 0.2, motion::out);
    let tall = r.height();
    ui.painter().rect_filled(r, tall / 2.0, p.over.lerp_to_gamma(p.accent, k));
    let c = egui::pos2(egui::lerp(r.left() + tall / 2.0..=r.right() - tall / 2.0, k), r.center().y);
    let size = vec2(tall * (0.7 + 0.5 * (k * std::f32::consts::PI).sin()), tall * 0.7);
    ui.painter().rect_filled(egui::Rect::from_center_size(c, size), tall * 0.35, p.label_2.lerp_to_gamma(p.on_accent, k));
}

/// La freccia di ciò che si apre e si chiude: `turn` va da 0, chiuso, a 1.
pub fn arrow(ui: &Ui, at: egui::Pos2, turn: f32, c: Color32) {
    let v = |x: f32, y: f32| at + egui::emath::Rot2::from_angle(turn * std::f32::consts::FRAC_PI_2) * vec2(x, y);
    ui.painter().line(vec![v(-2.0, -4.0), v(2.0, 0.0), v(-2.0, 4.0)], Stroke::new(1.5_f32, c));
}

/// Le voci dei menu condividono la stessa altezza su desktop e telefono.
pub fn menu_padding(ui: &mut Ui) {
    ui.spacing_mut().interact_size.y = 48.0;
    ui.spacing_mut().button_padding = vec2(8.0, 0.0);
}

/// Le voci arrivano una dopo l'altra, dall'alto.
fn cascade(ui: &Ui, id: egui::Id, from: egui::layers::ShapeIdx, r: egui::Rect) {
    let late = (r.top() - ui.max_rect().top()).clamp(0.0, 420.0) / 3500.0;
    motion::enter(ui, id.with("arriva"), 0, from, vec2(0.0, -7.0), f64::from(late));
}

/// In cima a un menu: di cosa parla.
pub fn menu_title(ui: &mut Ui, text: &str) {
    let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 24.0), Sense::hover());
    let c = palette(ui.visuals().dark_mode).label_2;
    let g = line(ui, text, NOTE, c, r.width() - 20.0);
    ui.painter().galley(r.left_center() + vec2(8.0, -g.size().y / 2.0), g, c);
}

/// Una voce di menu: l'icona, il nome e i tasti che fanno lo stesso.
pub fn item(ui: &mut Ui, icon: char, label: &str, keys: &str) -> Response {
    row(ui, icon, label, keys, false)
}

/// La voce che mette fra i preferiti, o toglie.
pub fn star_item(ui: &mut Ui, on: bool) -> Response {
    item(ui, '\u{ea6a}', if on { crate::lang::tr("Togli dai preferiti") } else { crate::lang::tr("Aggiungi ai preferiti") }, "")
}

/// Come `item`, per ciò che toglie o chiude: sotto il mouse è rossa.
pub fn item_danger(ui: &mut Ui, icon: char, label: &str, keys: &str) -> Response {
    row(ui, icon, label, keys, true)
}

fn row(ui: &mut Ui, icon: char, label: &str, keys: &str, bad: bool) -> Response {
    let p = palette(ui.visuals().dark_mode);
    let enabled = ui.is_enabled();
    let (r, resp) = ui.allocate_exact_size(vec2(ui.available_width(), ui.spacing().interact_size.y), Sense::click());
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, enabled, label));
    if ui.data_mut(|d| d.remove_temp::<bool>(wanted())).is_some() {
        resp.request_focus();
    }
    let from = motion::mark(ui);
    let (k, low) = (hover(ui, &resp), pressed(ui, &resp));
    let (fill, hot) = if bad { (alpha(p.red, 0x26), p.red) } else { (p.over, p.accent) };
    ui.painter().rect_filled(r.shrink(low), FIELD, fill.gamma_multiply(k));
    ui.painter().text(r.left_center() + vec2(16.0, 0.0), Align2::CENTER_CENTER, icon, glyph(15.0), p.label_2.lerp_to_gamma(hot, k));
    let g = ui.painter().layout_no_wrap(keys.into(), FontId::proportional(NOTE), p.label_3);
    let end = g.size().x + if keys.is_empty() { 8.0 } else { 20.0 };
    ui.painter().galley(r.right_center() - vec2(g.size().x + 8.0, g.size().y / 2.0), g, p.label_3);
    let c = if bad { p.label.lerp_to_gamma(p.red, k) } else { p.label };
    let g = line(ui, label, NOTE, c, r.width() - 40.0 - end);
    ui.painter().galley(r.left_center() + vec2(40.0, -g.size().y / 2.0), g, c);
    cascade(ui, ui.scope_id().with(label), from, r);
    resp
}

/// Un tasto dei riquadri in cima a un menu: icona, nome, tasti, e se adesso serve.
pub type Quick<'a> = (char, &'a str, &'a str, bool);

/// I comandi di tutti i giorni in cima al menu, uno accanto all'altro con l'icona grande. Torna quello premuto.
pub fn quick(ui: &mut Ui, all: &[Quick]) -> Option<usize> {
    let p = palette(ui.visuals().dark_mode);
    let mut hit = None;
    let tall = if PHONE { 64.0 } else { 56.0 };
    let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), tall), Sense::hover());
    let wide = r.width() / all.len() as f32;
    for (i, (icon, name, keys, on)) in all.iter().enumerate() {
        let cell = egui::Rect::from_min_size(r.min + vec2(wide * i as f32, 0.0), vec2(wide, tall)).shrink2(vec2(1.5, 0.0));
        let id = ui.scope_id().with(("riquadro", i));
        let resp = ui.interact(cell, id, Sense::click());
        resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, *on, *name));
        let from = motion::mark(ui);
        let (k, low) = if *on { (hover(ui, &resp), pressed(ui, &resp)) } else { (0.0, 0.0) };
        ui.painter().rect_filled(cell.shrink(1.5 * low), PANEL, p.over.gamma_multiply(k));
        let dim = if *on { 1.0 } else { 0.38 };
        ui.painter().text(cell.center() - vec2(0.0, 8.0 + k), Align2::CENTER_CENTER, icon, glyph(18.0 - 1.5 * low), p.label.lerp_to_gamma(p.accent, k).gamma_multiply(dim));
        let c = p.label_2.lerp_to_gamma(p.label, k).gamma_multiply(dim);
        let g = line(ui, name, NOTE, c, cell.width() - 4.0);
        ui.painter().galley(egui::pos2(cell.center().x - g.size().x / 2.0, cell.bottom() - 7.0 - g.size().y), g, c);
        motion::enter(ui, id.with("arriva"), 0, from, vec2(0.0, 8.0), 0.025 * i as f64);
        if resp.clicked() {
            if *on {
                hit = Some(i);
            } else {
                // Un riquadro spento non fa niente, neppure chiudere il menu.
                ui.data_mut(|d| d.insert_temp(folded(), true));
            }
        }
        resp.on_hover_text(if keys.is_empty() { (*name).to_string() } else { format!("{name}  {keys}") });
    }
    ui.separator();
    hit
}

/// Una voce che si accende e si spegne, o una fra tante: la spunta sta a destra e i nomi restano in fila
/// con le altre voci.
pub fn option(ui: &mut Ui, on: bool, label: &str) -> Response {
    option_with(ui, on, label, None)
}

/// Lo stesso, con qualcosa dipinto davanti al nome.
pub fn option_with(ui: &mut Ui, on: bool, label: &str, lead: Option<&dyn Fn(&Ui, egui::Rect)>) -> Response {
    let p = palette(ui.visuals().dark_mode);
    let left = if lead.is_some() { 40.0 } else { 8.0 };
    // Dentro un elenco stretto è la voce più lunga a dire quanto è largo.
    let need = if ui.wrap_mode() == egui::TextWrapMode::Extend { ui.painter().layout_no_wrap(label.into(), FontId::proportional(NOTE), p.label).size().x + left + 32.0 } else { 0.0 };
    let (r, resp) = ui.allocate_exact_size(vec2(ui.available_width().max(need), ui.spacing().interact_size.y), Sense::click());
    resp.widget_info(|| egui::WidgetInfo::selected(egui::Role::CheckBox, true, on, label));
    let (k, low) = (hover(ui, &resp), pressed(ui, &resp));
    ui.painter().rect_filled(r.shrink(low), FIELD, p.over.gamma_multiply(k));
    if let Some(paint) = lead {
        paint(ui, egui::Rect::from_center_size(r.left_center() + vec2(16.0, 0.0), Vec2::splat(16.0)));
    }
    let g = line(ui, label, NOTE, p.label, r.width() - left - 32.0);
    ui.painter().galley(r.left_center() + vec2(left, -g.size().y / 2.0), g, p.label);
    tick(ui, r, on);
    resp
}

/// Un simbolo da dipingere davanti a un'`option_with`.
pub fn sign(icon: char) -> impl Fn(&Ui, egui::Rect) {
    move |ui, r| {
        ui.painter().text(r.center(), Align2::CENTER_CENTER, icon, glyph(15.0), palette(ui.visuals().dark_mode).label_2);
    }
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
        s.spacing.interact_size.y = 48.0;
        s.spacing.item_spacing = Vec2::splat(GAP);
        s.spacing.button_padding = vec2(8.0, 0.0);
    };
    // L'altezza di serie taglia l'ultima voce già con sette righe, e niente dice che si scorre.
    egui::ComboBox::from_id_salt(id).height(400.0).popup_style(style.into()).icon(|ui, r, w, _| arrow(ui, r.center(), 1.0, w.fg_stroke.color))
}

fn folded() -> egui::Id {
    egui::Id::unique("voce aperta o chiusa ora")
}

/// Il contenuto di ogni menu: un pannello solo, largo sempre uguale. Le sezioni si aprono qui dentro
/// con `fold`; scegliere qualunque altra voce lo chiude.
pub fn menu<R>(ui: &mut Ui, add: impl FnOnce(&mut Ui) -> R) -> R {
    menu_padding(ui);
    ui.set_width((ui.ctx().content_rect().width() - 48.0).clamp(120.0, 288.0));
    ui.spacing_mut().item_spacing.y = GAP;
    let most = (ui.ctx().content_rect().height() - 72.0).max(120.0);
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
    let ctx = &resp.ctx;
    // Il tasto Menu, o Maiusc+F10, su ciò che è a fuoco: si apre lì, non dove sta il mouse.
    let keys = resp.has_focus() && ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Menu) || i.consume_key(egui::Modifiers::SHIFT, egui::Key::F10));
    let typed = resp.id.with("menu da tastiera");
    if keys || resp.secondary_clicked() {
        ctx.data_mut(|d| d.insert_temp(typed, keys));
    }
    let mut popup = egui::Popup::context_menu(resp);
    if ctx.data(|d| d.get_temp(typed)) == Some(true) {
        popup = popup.at_position(resp.rect.left_bottom() + vec2(16.0, -8.0));
    }
    if keys {
        popup = popup.open_memory(Some(egui::SetOpenCommand::Bool(true)));
        ctx.data_mut(|d| d.insert_temp(wanted(), true));
    }
    popup.close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside).show(|ui| menu(ui, add));
}

/// Il menu aperto da tastiera aspetta che la prima voce prenda il fuoco.
fn wanted() -> egui::Id {
    egui::Id::unique("prima voce del menu")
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

/// Una voce che ne contiene altre: si aprono sotto, nello stesso pannello, e chiudono la sorella.
pub fn fold(ui: &mut Ui, icon: char, label: &str, add: impl FnOnce(&mut Ui)) {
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
    let turn = motion::slide(ui.ctx(), me.with("aperta"), if open { 1.0 } else { 0.0 }, if open { 1.0 } else { 0.0 }, 0.22, motion::out);
    let from = motion::mark(ui);
    let k = hover(ui, &resp);
    ui.painter().rect_filled(r, FIELD, p.over.gamma_multiply(k.max(turn * 0.5)));
    ui.painter().text(r.left_center() + vec2(16.0, 0.0), Align2::CENTER_CENTER, icon, glyph(15.0), p.label_2.lerp_to_gamma(p.accent, k.max(turn)));
    let g = line(ui, label, NOTE, p.label, r.width() - 66.0);
    ui.painter().galley(r.left_center() + vec2(40.0, -g.size().y / 2.0), g, p.label);
    arrow(ui, r.right_center() - vec2(14.0, 0.0), turn, p.label_2.lerp_to_gamma(p.accent, turn));
    cascade(ui, me, from, r);
    reveal(ui, me, turn, |ui| {
        let body = egui::Frame::new().inner_margin(Margin { left: 16, ..Margin::ZERO }).show(ui, |ui| {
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

/// Come `line`, con le parole cercate accese dove compaiono. `words` è già in minuscolo.
pub fn found(ui: &Ui, text: &str, words: &[String], size: f32, c: Color32, hot: Color32, room: f32) -> std::sync::Arc<egui::Galley> {
    let spots = spots(text, words);
    if spots.is_empty() {
        return line(ui, text, size, c, room);
    }
    let mut job = egui::text::LayoutJob::default();
    let mut at = 0;
    for r in spots.into_iter().chain([text.len()..text.len()]) {
        for (part, tone) in [(&text[at..r.start], c), (&text[r.clone()], hot)] {
            if !part.is_empty() {
                job.append(part, 0.0, egui::TextFormat::simple(FontId::proportional(size), tone));
            }
        }
        at = r.end;
    }
    job.break_on_newline = false;
    job.wrap = egui::text::TextWrapping::truncate_at_width(room.max(0.0));
    ui.painter().layout_job(job)
}

/// Dove compaiono le parole nel testo, in ordine e senza accavallarsi; maiuscole e minuscole sono uguali.
fn spots(text: &str, words: &[String]) -> Vec<std::ops::Range<usize>> {
    let mut on = vec![false; text.len()];
    for w in words.iter().filter(|w| !w.is_empty()) {
        for (i, _) in text.char_indices() {
            let mut left = w.as_str();
            let mut end = i;
            for c in text[i..].chars() {
                let low: String = c.to_lowercase().collect();
                let Some(rest) = left.strip_prefix(low.as_str()) else { break };
                (left, end) = (rest, end + c.len_utf8());
                if left.is_empty() {
                    on[i..end].fill(true);
                    break;
                }
            }
        }
    }
    let mut out: Vec<std::ops::Range<usize>> = vec![];
    for i in (0..text.len()).filter(|i| on[*i]) {
        match out.last_mut() {
            Some(r) if r.end == i => r.end = i + 1,
            _ => out.push(i..i + 1),
        }
    }
    out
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
    let p = palette(ui.visuals().dark_mode);
    push(ui, None, text, Look { size: NOTE, pad: 8.0, tall: if PHONE { 32.0 } else { 24.0 }, least: 0.0, fill: p.bg_field_alt, down: p.over, line: p.border, fg: p.label })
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
        ui.painter().text(cell.center(), Align2::CENTER_CENTER, l, FontId::proportional(NOTE), c);
    }
    changed
}

/// Una scelta fra poche, a riquadri con l'icona: la pastiglia scivola su quella nuova. Torna vero se è cambiata.
pub fn choose(ui: &mut Ui, p: &Palette, id: &str, items: &[(char, &str)], chosen: &mut usize) -> bool {
    const TALL: f32 = 58.0;
    let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), TALL), Sense::hover());
    let id = ui.scope_id().with(id);
    let step = r.width() / items.len() as f32;
    ui.painter().rect(r, CARD, p.bg_field, Stroke::new(1.0_f32, p.separator), egui::StrokeKind::Inside);
    let at = motion::slide(ui.ctx(), id, *chosen as f32, *chosen as f32, 0.34, motion::back);
    let pill = egui::Rect::from_min_size(r.min + vec2(at * step, 0.0), vec2(step, TALL)).intersect(r).shrink(3.0);
    ui.painter().rect(pill, PANEL, p.chosen, Stroke::new(1.0_f32, p.accent), egui::StrokeKind::Inside);
    let mut changed = false;
    for (i, (icon, name)) in items.iter().enumerate() {
        let cell = egui::Rect::from_min_size(r.min + vec2(step * i as f32, 0.0), vec2(step, TALL));
        let resp = ui.interact(cell, id.with(i), Sense::click()).on_hover_cursor(CursorIcon::PointingHand);
        resp.widget_info(|| egui::WidgetInfo::selected(egui::Role::RadioButton, true, i == *chosen, *name));
        if resp.clicked() && *chosen != i {
            *chosen = i;
            changed = true;
        }
        let (on, k) = (under(at, i), hover(ui, &resp));
        ui.painter().text(cell.center() - vec2(0.0, 9.0 + k), Align2::CENTER_CENTER, icon, glyph(17.0), p.label_2.lerp_to_gamma(p.label, k).lerp_to_gamma(p.accent, on));
        let c = p.label_2.lerp_to_gamma(p.label, k.max(on));
        let g = line(ui, name, NOTE, c, step - 8.0);
        ui.painter().galley(egui::pos2(cell.center().x - g.size().x / 2.0, cell.bottom() - 9.0 - g.size().y), g, c);
    }
    changed
}

/// Una voce di menu con l'interruttore in fondo.
pub fn item_switch(ui: &mut Ui, p: &Palette, icon: char, label: &str, on: bool) -> Response {
    let r = item(ui, icon, label, "");
    r.widget_info(|| egui::WidgetInfo::selected(egui::Role::Switch, true, on, label));
    knob(ui, p, egui::Rect::from_center_size(r.rect.right_center() - vec2(25.0, 0.0), vec2(32.0, 16.0)), r.id.with("acceso"), on);
    r.on_hover_cursor(CursorIcon::PointingHand)
}

/// Quanto la pastiglia, che è in `at`, sta sotto alla voce `i`.
fn under(at: f32, i: usize) -> f32 {
    (1.0 - (at - i as f32).abs()).clamp(0.0, 1.0)
}

/// Una scelta fra poche in una riga bassa: larga quanto le parole.
pub fn segments(ui: &mut Ui, p: &Palette, items: &[(String, &str)], chosen: &mut usize) {
    let h = if PHONE { 30.0 } else { 20.0 };
    let texts: Vec<_> = items.iter().map(|x| ui.painter().layout_no_wrap(x.0.clone(), FontId::proportional(NOTE), Color32::PLACEHOLDER)).collect();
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
    let g = ui.painter().layout_no_wrap(text.into(), FontId::proportional(NOTE), fg);
    let (r, resp) = ui.allocate_exact_size(g.size() + vec2(27.0, 6.0), Sense::hover());
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Label, true, text));
    ui.painter().rect_filled(r, CONTROL, palette(ui.visuals().dark_mode).bg_field_alt);
    mark(ui, r.left_center() + vec2(11.0, 0.0), 6.0, tone);
    ui.painter().galley(r.left_top() + vec2(20.0, 3.0), g, fg);
    resp
}

pub fn caption(ui: &mut Ui, p: &Palette, text: &str) -> Response {
    ui.label(RichText::new(text).size(NOTE).color(p.label_2))
}

/// Il testo di una domanda della sessione; un'impronta si legge a gruppi di quattro, nel carattere
/// del terminale, e un clic la copia.
pub fn ask_text(ui: &mut Ui, text: &str) {
    for part in text.split('\n') {
        let Some(at) = part.find("SHA256:") else {
            if part.is_empty() {
                ui.add_space(GAP);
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
        let l = egui::Label::new(egui::RichText::new(format!("SHA256: {groups}")).monospace().size(NOTE)).wrap().selectable(false).sense(Sense::click());
        if ui.add(l).on_hover_text(crate::lang::tr("Clic per copiarla")).on_hover_cursor(CursorIcon::PointingHand).clicked() {
            ui.ctx().copy_text(print.into());
        }
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn searched_words_are_found_whole_and_in_any_case() {
        let on = |text: &str, words: &[&str]| {
            let words: Vec<String> = words.iter().map(|w| w.to_string()).collect();
            super::spots(text, &words).into_iter().map(|r| text[r].to_string()).collect::<Vec<_>>()
        };
        assert_eq!(on("Web-1", &["web"]), ["Web"]);
        assert_eq!(on("web web", &["web"]), ["web", "web"]);
        // Parole che si toccano o si accavallano sono un tratto solo.
        assert_eq!(on("prodweb", &["prod", "dweb"]), ["prodweb"]);
        assert_eq!(on("CAFFÈ İzmir ß", &["è", "i\u{307}z", "ß"]), ["È", "İz", "ß"]);
        assert!(on("nas", &["web", ""]).is_empty() && on("", &["x"]).is_empty());
    }

    #[test]
    fn a_page_stays_as_wide_as_it_reads_well() {
        for (room, margin) in [(1300.0, 290.0), (740.0, 24.0), (600.0, 24.0), (390.0, 12.0)] {
            assert_eq!(super::margin(room), margin);
        }
    }

    #[test]
    fn colours_never_change_the_command() {
        let p = super::palette(true);
        for c in ["find /tmp -name '*.log' -delete", "bash -c \"rm -f /x\" ⏎", "a|b&&c;d>e 2>&1", "\"aperta", "'", "", "  X=1 pkill città", "é'è'$HOME $(rm x)"] {
            let job = super::shell_job(c, &p);
            assert_eq!(job.text, c);
            assert_eq!(job.sections.iter().map(|s| s.byte_range.end.0 - s.byte_range.start.0).sum::<usize>(), c.len());
        }
        let job = super::shell_job("sudo rm -f 'x'", &p);
        assert!(job.sections[0].format.color == p.accent_text && job.sections.last().unwrap().format.color == p.label_2);
    }
}
