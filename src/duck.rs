//! La grafica: un solo accento, l'arancio Duck, acceso, su neutri freddi. Angoli vivi, filetti al
//! posto delle ombre, marcatori quadrati; ciò che è attivo ha un filo di luce.

use eframe::egui::{
    self, Align2, Color32, CornerRadius, CursorIcon, FontFamily, FontId, Margin, Response, RichText, Sense, Stroke, TextStyle, Theme, Ui, Vec2, vec2,
};

#[derive(Clone, Copy)]
pub struct Palette {
    pub accent: Color32,
    pub accent_dark: Color32,
    /// L'altro capo della sfumatura dell'accento.
    pub accent_far: Color32,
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

pub fn palette(dark: bool) -> Palette {
    if dark {
        Palette {
            accent: rgb(0xFF7A1A),
            accent_dark: rgb(0xE8640A),
            accent_far: rgb(0xFFB224),
            accent_text: rgb(0xFF9340),
            chosen: rgb(0x1E2738),
            accent_soft: alpha(rgb(0xFF7A1A), 0x26),
            on_accent: rgb(0x0A0D13),
            label: rgb(0xEAF0FA),
            label_2: rgb(0x9AA7BD),
            label_3: rgb(0x6E7B92),
            bg_content: rgb(0x0B0E14),
            bg_sidebar: rgb(0x0F131B),
            bg_toolbar: rgb(0x07090E),
            bg_field: rgb(0x131924),
            bg_field_alt: rgb(0x0F131B),
            bg_hover: rgb(0x1A2230),
            bg_pressed: rgb(0x242E40),
            separator: rgb(0x1D2534),
            border: rgb(0x2F3B50),
            green: rgb(0x2EE6A6),
            red: rgb(0xFF5C7A),
        }
    } else {
        Palette {
            accent: rgb(0xFF6A00),
            accent_dark: rgb(0xE65C00),
            accent_far: rgb(0xFF9D1F),
            accent_text: rgb(0xC24A00),
            chosen: rgb(0xE4EAF5),
            accent_soft: alpha(rgb(0xFF6A00), 0x1C),
            on_accent: rgb(0x0A0D13),
            label: rgb(0x0B1120),
            label_2: rgb(0x4F5D75),
            label_3: rgb(0x75829A),
            bg_content: rgb(0xFFFFFF),
            bg_sidebar: rgb(0xF6F8FC),
            bg_toolbar: rgb(0xFFFFFF),
            bg_field: rgb(0xFFFFFF),
            bg_field_alt: rgb(0xF1F4F9),
            bg_hover: rgb(0xEEF2F8),
            bg_pressed: rgb(0xDEE5F0),
            separator: rgb(0xE2E7F0),
            border: rgb(0xC3CCDB),
            green: rgb(0x00A36C),
            red: rgb(0xE0244F),
        }
    }
}

pub const CONTROL: CornerRadius = CornerRadius::ZERO;
pub const ROW: CornerRadius = CornerRadius::ZERO;
pub const FIELD: CornerRadius = CornerRadius::ZERO;
pub const PANEL: CornerRadius = CornerRadius::ZERO;

/// La barra in alto: celle alte quanto lei, divise da filetti.
/// Sul telefono resta alta quanto serve al dito.
pub const BAR: f32 = if cfg!(target_os = "android") { 46.0 } else { 34.0 };

/// Sul telefono il dito vuole bersagli più alti del mouse.
pub const HEIGHT: f32 = if cfg!(target_os = "android") { 40.0 } else { 30.0 };

pub fn install(ctx: &egui::Context) {
    fonts(ctx);
    for (theme, dark) in [(Theme::Dark, true), (Theme::Light, false)] {
        let p = palette(dark);
        ctx.style_mut_of(theme, |s| style(s, &p));
    }
    ctx.options_mut(|o| o.zoom_with_keyboard = false);
}

fn style(s: &mut egui::Style, p: &Palette) {
    let v = &mut s.visuals;
    v.override_text_color = Some(p.label);
    v.panel_fill = p.bg_content;
    v.window_fill = p.bg_content;
    v.window_stroke = Stroke::new(1.0_f32, p.border);
    v.window_corner_radius = PANEL;
    v.menu_corner_radius = CornerRadius::ZERO;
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
    s.spacing.interact_size.y = if cfg!(target_os = "android") { 36.0 } else { 26.0 };
    s.spacing.menu_margin = Margin::same(6);
    // La rotella scorre anche ciò che va solo di lato, come la fila delle schede.
    s.always_scroll_the_only_direction = true;
}

/// Il testo dell'interfaccia usa il font del sistema; il terminale tiene Hack, che è dentro
/// il binario e ha i caratteri per riquadri e prompt.
fn fonts(ctx: &egui::Context) {
    const TEXT: &[&str] = &[
        r"C:\Windows\Fonts\segoeui.ttf",
        "/System/Library/Fonts/SFNS.ttf",
        "/system/fonts/Roboto-Regular.ttf",
        "/usr/share/fonts/opentype/inter/Inter-Regular.otf",
        "/usr/share/fonts/truetype/noto/NotoSans-Regular.ttf",
        "/usr/share/fonts/truetype/dejavu/DejaVuSans.ttf",
    ];
    let mut f = egui::FontDefinitions::default();
    if let Some(b) = TEXT.iter().find_map(|p| std::fs::read(p).ok()) {
        f.font_data.insert("duck-text".into(), std::sync::Arc::new(egui::FontData::from_owned(b)));
        f.families.entry(FontFamily::Proportional).or_default().insert(0, "duck-text".into());
    }
    ctx.set_fonts(f);
}

/// Bottone pieno, uno per schermata.
pub fn primary(ui: &mut Ui, p: &Palette, text: &str) -> Response {
    solid(ui, text, [p.accent, p.accent_far], p.accent_dark, p.on_accent)
}

pub fn danger(ui: &mut Ui, p: &Palette, text: &str) -> Response {
    let c = alpha(p.red, 0x2B);
    solid(ui, text, [c, c], alpha(p.red, 0x59), p.red)
}

fn solid(ui: &mut Ui, text: &str, fill: [Color32; 2], down: Color32, fg: Color32) -> Response {
    let g = ui.painter().layout_no_wrap(text.into(), FontId::proportional(13.0), fg);
    let enabled = ui.is_enabled();
    let (rect, r) = ui.allocate_exact_size(vec2((g.size().x + 28.0).max(96.0), HEIGHT), Sense::click());
    r.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, enabled, text));
    let [a, b] = if r.is_pointer_button_down_on() { [down; 2] } else { fill };
    blend(ui, rect, [a, b, b, a]);
    if r.has_focus() {
        ui.painter().rect_stroke(rect, CONTROL, Stroke::new(2.0_f32, fg), egui::StrokeKind::Inside);
    }
    ui.painter().galley(rect.center() - g.size() / 2.0, g, fg);
    r.on_hover_cursor(CursorIcon::PointingHand)
}

pub fn soft(ui: &mut Ui, text: &str) -> Response {
    ui.add(egui::Button::new(text).min_size(Vec2::new(0.0, HEIGHT)))
}

/// Rettangolo sfumato: i colori dei quattro angoli, in senso orario da in alto a sinistra.
fn blend(ui: &Ui, r: egui::Rect, c: [Color32; 4]) {
    let mut m = egui::Mesh::default();
    for (at, c) in [r.left_top(), r.right_top(), r.right_bottom(), r.left_bottom()].into_iter().zip(c) {
        m.colored_vertex(at, c);
    }
    m.add_triangle(0, 1, 2);
    m.add_triangle(0, 2, 3);
    ui.painter().add(m);
}

/// Rettangolo che sfuma dall'alto al basso.
pub fn fade(ui: &Ui, r: egui::Rect, top: Color32, bottom: Color32) {
    blend(ui, r, [top, top, bottom, bottom]);
}

/// Una scheda o una testata: quella attiva ha in basso un filo acceso e il suo alone.
pub fn lit(ui: &Ui, p: &Palette, r: egui::Rect, on: bool, hover: bool) {
    let base = if on { p.chosen } else { p.bg_hover };
    fade(ui, r, alpha(base, 0), if on || hover { base } else { alpha(base, 0x90) });
    if on {
        let glow = r.with_min_y(r.bottom() - 12.0);
        blend(ui, glow, [alpha(p.accent, 0), alpha(p.accent_far, 0), alpha(p.accent_far, 0x3C), alpha(p.accent, 0x3C)]);
        blend(ui, r.with_min_y(r.bottom() - 2.0), [p.accent, p.accent_far, p.accent_far, p.accent]);
    }
}

/// Il marcatore di stato: un quadratino pieno.
pub fn mark(ui: &Ui, at: egui::Pos2, size: f32, c: Color32) {
    ui.painter().rect_filled(egui::Rect::from_center_size(at, Vec2::splat(size)), 0, c);
}

/// Il filetto che chiude una cella della barra.
pub fn rule(ui: &Ui, p: &Palette, x: f32, y: egui::Rangef) {
    ui.painter().vline(x, y, Stroke::new(1.0_f32, p.separator));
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
    let at = ui.ctx().animate_value_with_time(id, *chosen as f32, 0.2);
    let pill = egui::Rect::from_min_size(rect.min + vec2(at * step, 0.0), vec2(step, HEIGHT));
    blend(ui, pill, [p.accent, p.accent_far, p.accent_far, p.accent]);
    let mut changed = false;
    for (i, l) in labels.iter().enumerate() {
        let cell = egui::Rect::from_min_size(rect.min + vec2(step * i as f32, 0.0), vec2(step, HEIGHT));
        let r = ui.interact(cell, id.with(i), Sense::click()).on_hover_cursor(CursorIcon::PointingHand);
        r.widget_info(|| egui::WidgetInfo::selected(egui::Role::RadioButton, true, i == *chosen, *l));
        if r.clicked() && *chosen != i {
            *chosen = i;
            changed = true;
        }
        let c = if *chosen == i { p.on_accent } else { p.label_2 };
        ui.painter().text(cell.center(), Align2::CENTER_CENTER, l, FontId::proportional(13.0), c);
        if i > 0 {
            rule(ui, p, cell.left(), cell.y_range());
        }
    }
    ui.painter().rect_stroke(rect, FIELD, Stroke::new(1.0_f32, p.border), egui::StrokeKind::Inside);
    changed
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
