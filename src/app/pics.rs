//! Le figure delle impostazioni: le illustrazioni in testa alle sezioni, i tasti della tastiera e i
//! disegnini che mostrano cosa fa una riga.

use eframe::egui::{self, Align2, Color32, FontId, Rect, Sense, Shape, Stroke, StrokeKind, TextureHandle, Ui, Pos2, Vec2, pos2, vec2};

use crate::duck::{self, Palette};
use crate::lang::tr;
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
    Info "info", Hello "info", Look "look", Connections "connections", Groups "groups", Shell "shell", Hints "hints", Edit "edit",
    Vault "vault", VaultOpen "vault_open", VaultNew "vault_new", Updates "updates", Permits "permits",
    Ssh "kind_ssh", Telnet "kind_telnet", Serial "kind_serial", Tcp "kind_tcp", Local "kind_local",
    Warn "say_warn", Guard "say_guard", Private "say_private", Import "say_import", Export "say_export", Done "say_done",
    Delete "say_delete", Paste "say_paste", Agent "say_agent", Key "say_key", Many "say_many", Close "say_close",
}

impl Art {
    /// Di cosa parla un dialogo con questa figura.
    fn about(self) -> &'static str {
        match self {
            Art::Vault | Art::VaultOpen | Art::VaultNew => tr("Cassaforte"),
            Art::Guard | Art::Private | Art::Permits => tr("Sicurezza"),
            Art::Import | Art::Export => tr("Configurazione"),
            Art::Agent => tr("Agenti AI"),
            Art::Key => tr("Accesso"),
            Art::Groups | Art::Many => tr("Gruppi"),
            Art::Updates => tr("Aggiornamenti"),
            Art::Look => tr("Aspetto"),
            Art::Ssh | Art::Telnet | Art::Serial | Art::Tcp | Art::Local | Art::Connections => tr("Connessioni"),
            Art::Done => tr("Fatto"),
            Art::Hello => tr("Primo avvio"),
            Art::Paste | Art::Close => tr("Sessioni"),
            _ => tr("Avviso"),
        }
    }
}

/// La cornice di un dialogo.
pub fn dialog_frame(style: &egui::Style) -> egui::Frame {
    // Lo stesso fondo delle pagine, pieno anche se la finestra è trasparente: i riquadri ci si staccano.
    let p = duck::palette(style.visuals.dark_mode);
    egui::Frame::popup(style).fill(p.bg_content).inner_margin(egui::Margin { left: 24, right: 24, top: 24, bottom: 16 }).corner_radius(16)
}

/// Un filetto da un bordo all'altro del dialogo.
fn rule(ui: &mut Ui, p: &Palette) {
    let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 1.0), Sense::hover());
    let clip = ui.clip_rect().expand2(vec2(24.0, 0.0));
    ui.painter().with_clip_rect(clip).hline(r.x_range().expand(23.0), r.center().y, Stroke::new(1.0_f32, p.separator));
}

/// Dove finisce la testata del dialogo che si sta disegnando.
fn under_head() -> egui::Id {
    egui::Id::unique("sotto la testata")
}

/// I tasti in fondo a un dialogo, staccati dal resto.
pub fn foot<R>(ui: &mut Ui, p: &Palette, add: impl FnOnce(&mut Ui) -> R) -> R {
    // Senza niente in mezzo basta il filetto della testata.
    let head = ui.data(|d| d.get_temp::<f32>(under_head()));
    if head.is_none_or(|y| (ui.cursor().top() - y).abs() > 1.0) {
        ui.add_space(8.0);
        rule(ui, p);
        ui.add_space(8.0);
    }
    duck::answers(ui, add)
}

/// Un riquadro dentro un dialogo, come quelli delle impostazioni.
pub fn panel<R>(ui: &mut Ui, p: &Palette, add: impl FnOnce(&mut Ui) -> R) -> R {
    let frame = egui::Frame::new().fill(p.bg_field_alt).stroke(Stroke::new(1.0_f32, p.separator)).corner_radius(duck::PANEL).inner_margin(egui::Margin::symmetric(16, 12));
    frame.show(ui, |ui| {
        ui.set_width(ui.available_width());
        add(ui)
    }).inner
}

/// Ciò che un dialogo ha da dire, nel suo riquadro.
pub fn say(ui: &mut Ui, p: &Palette, text: &str) {
    panel(ui, p, |ui| ui.add(egui::Label::new(text).wrap()));
}

/// La testata di un dialogo: la figura, di cosa si parla, il titolo e una riga di spiegazione. Figura e
/// testo entrano uno dopo l'altra.
pub fn hero(ui: &mut Ui, p: &Palette, a: Art, title: &str, note: &str) {
    let small = ui.available_width() < 340.0;
    let side = if small { 48.0 } else { 64.0 };
    let bad = matches!(a, Art::Warn | Art::Delete);
    let id = ui.scope_id().with(("testata", title));
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 16.0;
        let from = crate::motion::mark(ui);
        let (r, _) = ui.allocate_exact_size(Vec2::splat(side), Sense::hover());
        art(ui, p, a, r);
        crate::motion::enter(ui, id.with("figura"), 0, from, vec2(-14.0, 0.0), 0.0);
        let from = crate::motion::mark(ui);
        ui.vertical(|ui| {
            ui.spacing_mut().item_spacing.y = duck::GAP;
            let lines = ui.painter().layout(title.into(), duck::display(duck::BODY), p.label, ui.available_width()).rows.len();
            // Una riga sola sta a metà della figura.
            if note.is_empty() && lines == 1 {
                ui.add_space((side - 48.0) / 2.0);
            }
            ui.label(egui::RichText::new(a.about().to_uppercase()).size(duck::NOTE).color(if bad { p.red } else { p.label_3 }));
            ui.add(egui::Label::new(egui::RichText::new(title).font(duck::display(duck::BODY)).color(p.label)).wrap());
            if !note.is_empty() {
                ui.add(egui::Label::new(egui::RichText::new(note).size(duck::NOTE).color(p.label_2)).wrap());
            }
        });
        crate::motion::enter(ui, id.with("testo"), 0, from, vec2(12.0, 0.0), 0.06);
    });
    ui.add_space(8.0);
    rule(ui, p);
    ui.add_space(8.0);
    let y = ui.cursor().top();
    ui.data_mut(|d| d.insert_temp(under_head(), y));
}

/// Una scheda da scegliere: la figura, il nome, cosa fa e la freccia. `n` è il posto nella fila, da cui
/// dipende quando entra.
#[allow(clippy::too_many_arguments)]
pub fn entry(ui: &mut Ui, p: &Palette, a: Art, title: &str, note: &str, size: Vec2, on: bool, n: usize) -> egui::Response {
    let from = crate::motion::mark(ui);
    let (r, resp, k) = duck::card(ui, p, size, on, title, Sense::click());
    // Una scheda più alta lascia spazio al testo, non alla figura.
    let face = size.y.min(72.0);
    let side = face / 1.5;
    let at = Rect::from_center_size(r.left_center() + vec2(face / 2.0, 0.0), Vec2::splat(side + 5.0 * k));
    art(ui, p, a, at);
    let left = r.left() + face;
    let room = r.right() - left - 32.0;
    let mut job = egui::text::LayoutJob::simple_singleline(title.into(), duck::display(duck::BODY), if on { p.accent_text } else { p.label });
    job.wrap = egui::text::TextWrapping::truncate_at_width(room);
    let name = ui.painter().layout_job(job);
    let mut job = egui::text::LayoutJob::simple(note.into(), FontId::proportional(duck::NOTE), p.label_2, room);
    job.wrap.max_rows = 2;
    let about = ui.painter().layout_job(job);
    let top = r.center().y - (name.size().y + duck::GAP + about.size().y) / 2.0;
    let under = top + name.size().y + duck::GAP;
    ui.painter().galley(pos2(left, top), name, p.label);
    ui.painter().galley(pos2(left, under), about, p.label_2);
    let c = r.right_center() - vec2(18.0 - 4.0 * k, 0.0);
    ui.painter().line(vec![c + vec2(-2.5, -5.0), c + vec2(2.5, 0.0), c + vec2(-2.5, 5.0)], Stroke::new(1.8_f32, p.label_3.lerp_to_gamma(p.accent, k)));
    crate::motion::enter(ui, egui::Id::unique(("scheda", title, n)), 0, from, vec2(0.0, 18.0), 0.05 * n as f64);
    resp
}

/// Quante cose, in grande, col loro nome sotto; i numeri salgono comparendo.
pub fn tally(ui: &mut Ui, p: &Palette, items: &[(usize, &str)]) {
    let gap = 8.0;
    let wide = ((ui.available_width() - gap * (items.len() - 1) as f32) / items.len() as f32).floor();
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = gap;
        for (i, (n, label)) in items.iter().enumerate() {
            let (r, resp) = ui.allocate_exact_size(vec2(wide, 62.0), Sense::hover());
            resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Label, true, format!("{label}: {n}")));
            let k = crate::motion::slide(ui.ctx(), resp.id.with("conta"), 0.0, *n as f32, 0.5, crate::motion::out);
            let hot = *n > 0 && i == 0;
            ui.painter().rect(r, duck::CARD, p.bg_field_alt, Stroke::new(1.0_f32, if hot { duck::alpha(p.accent, 0x60) } else { p.separator }), StrokeKind::Inside);
            ui.painter().text(r.center() - vec2(0.0, 9.0), Align2::CENTER_CENTER, k.round() as usize, duck::display(duck::BODY), if hot { p.accent_text } else { p.label });
            let g = duck::line(ui, label, duck::NOTE, p.label_2, wide - 8.0);
            ui.painter().galley(pos2(r.center().x - g.size().x / 2.0, r.bottom() - 21.0), g, p.label_2);
        }
    });
}

/// Dove lasciare un file: il tratteggio scorre, e si accende quando il file ci arriva sopra.
pub fn landing(ui: &mut Ui, p: &Palette, file: Option<(&str, &str)>, empty: &str, over: bool) -> egui::Response {
    let (r, resp) = ui.allocate_exact_size(vec2(ui.available_width(), 92.0), Sense::click());
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, file.map_or(empty, |f| f.0)));
    let k = ui.ctx().animate_bool_with_time_and_easing(resp.id.with("sopra"), over, 0.18, crate::motion::out).max(0.5 * duck::hover(ui, &resp));
    let now = ui.input(|i| i.time);
    ui.painter().rect_filled(r, duck::CARD, p.bg_field_alt);
    let q = r.shrink(1.0);
    let line = Stroke::new(1.2 + 0.8 * k, p.border.lerp_to_gamma(p.accent, if file.is_some() { 0.8 } else { 0.35 + 0.65 * k }));
    if file.is_some() && !over {
        ui.painter().rect_stroke(q, duck::CARD, line, StrokeKind::Inside);
    } else {
        let edge = [q.left_top(), q.right_top(), q.right_bottom(), q.left_bottom(), q.left_top()];
        ui.painter().extend(Shape::dashed_line_with_offset(&edge, line, &[7.0], &[5.0], (now * 14.0).rem_euclid(12.0) as f32));
        ui.ctx().request_repaint_after(std::time::Duration::from_millis(33));
    }
    // Un foglio con la freccia che scende: trovato il file, la spunta.
    let c = pos2(r.left() + 48.0, r.center().y);
    let sheet = [(-15.0, -20.0), (6.0, -20.0), (15.0, -11.0), (15.0, 20.0), (-15.0, 20.0)].map(|(x, y)| c + vec2(x, y));
    ui.painter().add(Shape::convex_polygon(sheet.to_vec(), p.solid, Stroke::new(1.4_f32, p.label_3)));
    ui.painter().line(vec![c + vec2(6.0, -20.0), c + vec2(6.0, -11.0), c + vec2(15.0, -11.0)], Stroke::new(1.4_f32, p.label_3));
    let ink = Stroke::new(2.4_f32, p.accent);
    if file.is_some() {
        ui.painter().line([vec2(-6.5, 4.0), vec2(-1.5, 9.0), vec2(7.0, -1.0)].map(|v| c + v).to_vec(), ink);
    } else {
        let y = 2.5 * ((now * 2.6).sin() as f32);
        ui.painter().line_segment([c + vec2(0.0, -7.0 + y), c + vec2(0.0, 9.0 + y)], ink);
        ui.painter().line([vec2(-6.0, 3.5 + y), vec2(0.0, 9.5 + y), vec2(6.0, 3.5 + y)].map(|v| c + v).to_vec(), ink);
    }
    let (x, room) = (r.left() + 84.0, r.width() - 98.0);
    match file {
        Some((name, place)) => {
            let g = duck::line(ui, name, duck::BODY, p.label, room);
            ui.painter().galley(pos2(x, r.center().y - 19.0), g, p.label);
            let g = duck::path_line(ui, place, duck::NOTE, p.label_2, room);
            ui.painter().galley(pos2(x, r.center().y + 3.0), g, p.label_2);
        }
        None => {
            let g = ui.painter().layout(empty.into(), FontId::proportional(duck::NOTE), p.label, room);
            ui.painter().galley(pos2(x, r.center().y - g.size().y / 2.0), g, p.label);
        }
    }
    resp.on_hover_cursor(egui::CursorIcon::PointingHand)
}

/// Ciò che agirebbe su questo computer, una riga per volta: di chi è, e il testo com'è.
pub fn acts(ui: &mut Ui, p: &Palette, items: &[(String, String)], key: &str) {
    egui::Frame::new().fill(p.bg_field_alt).stroke(Stroke::new(1.0_f32, p.separator)).corner_radius(duck::PANEL).inner_margin(egui::Margin::symmetric(10, 4)).show(ui, |ui| {
        ui.spacing_mut().item_spacing.y = 0.0;
        for (i, (name, text)) in items.iter().enumerate() {
            if i > 0 {
                ui.separator();
            }
            ui.horizontal(|ui| {
                ui.set_min_height(36.0);
                let (r, _) = ui.allocate_exact_size(Vec2::splat(24.0), Sense::hover());
                duck::plate(ui, p, r, if name == key { '\u{eb11}' } else { '\u{ea85}' });
                ui.vertical(|ui| {
                    ui.add_space(3.0);
                    ui.label(egui::RichText::new(name).size(duck::NOTE).color(p.label_2));
                    let text: String = text.chars().map(|c| if c.is_control() { '·' } else { c }).collect();
                    ui.add(egui::Label::new(egui::RichText::new(text).monospace().size(duck::NOTE)).wrap());
                    ui.add_space(4.0);
                });
            });
        }
    });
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

/// Il contenuto di un dialogo. Sul telefono, con la tastiera aperta, può essere più alto dello schermo: scorre,
/// così i tasti in fondo si raggiungono sempre.
pub fn fit<R>(ui: &mut Ui, add: impl FnOnce(&mut Ui) -> R) -> R {
    ui.spacing_mut().item_spacing = Vec2::splat(duck::GAP);
    let inset = if duck::PHONE { 144.0 } else { 64.0 };
    let room = (ui.ctx().content_rect().height() - inset).max(80.0);
    egui::ScrollArea::vertical().id_salt("dialogo che scorre").max_height(room).min_scrolled_height(room).show(ui, add).inner
}

macro_rules! files {
    ($($id:ident $file:literal),* $(,)?) => {
        /// Le figure di file e cartelle: `tools/make_files.py`.
        #[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
        pub enum Sheet { $($id),* }
        impl Sheet {
            fn png(self) -> &'static [u8] {
                match self { $(Sheet::$id => include_bytes!(concat!("../../assets/files/", $file, ".png"))),* }
            }
        }
    };
}

files! {
    Folder "folder", Plain "file", Text "text", Code "code", Conf "conf", Image "image", Archive "archive", Audio "audio",
    Video "video", Disc "disc", Pdf "pdf", Doc "doc", Slides "slides", Table "table", Script "script", App "app",
}

/// La figura di un file, coi suoi colori qualunque sia quello scelto nelle impostazioni.
pub fn sheet(ui: &Ui, a: Sheet, r: Rect, tint: egui::Color32) {
    let key = egui::Id::unique(("figura di file", a));
    let ctx = ui.ctx();
    let known = ctx.data(|d| d.get_temp::<TextureHandle>(key));
    let t = known.unwrap_or_else(|| {
        let opt = egui::TextureOptions { mipmap_mode: Some(egui::TextureFilter::Linear), ..egui::TextureOptions::LINEAR };
        let t = ctx.load_texture("figura di file", duck::artwork(a.png(), 0), opt);
        ctx.data_mut(|d| d.insert_temp(key, t.clone()));
        t
    });
    egui::Image::new(&t).tint(tint).paint_at(ui, r);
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
    let caps: Vec<(&str, f32)> = split(combo).into_iter().map(|k| (k, (ui.painter().layout_no_wrap(k.into(), FontId::proportional(duck::NOTE), p.label).size().x + 14.0).max(TALL))).collect();
    let wide = caps.iter().map(|c| c.1 + 5.0).sum::<f32>() - 5.0;
    let (r, resp) = ui.allocate_exact_size(vec2(wide, TALL + 4.0), Sense::hover());
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Label, true, combo));
    let mut x = r.left();
    for (k, w) in caps {
        let key = Rect::from_min_size(pos2(x, r.top() + 1.0), vec2(w, TALL));
        if k == "→" {
            cap(ui, p, key, "", duck::NOTE);
            let (c, s) = (key.center(), Stroke::new(1.4_f32, p.label));
            ui.painter().line_segment([c - vec2(5.0, 0.0), c + vec2(5.0, 0.0)], s);
            ui.painter().line(vec![c + vec2(1.5, -3.5), c + vec2(5.0, 0.0), c + vec2(1.5, 3.5)], s);
        } else {
            cap(ui, p, key, k, duck::NOTE);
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

pub const SIZE: Vec2 = vec2(64.0, 48.0);

/// Quanto dura la caduta, coi cerchi che si allargano.
const FALL: f64 = 1.6;

/// Una goccia che cade nell'acqua. A `t` = 1 è ferma, appesa sopra ai suoi cerchi.
fn water(g: &egui::Painter, r: Rect, blue: Color32, t: f32) {
    let pool = r.center_bottom() - vec2(0.0, 7.0);
    let rest = pool - vec2(0.0, 18.0);
    let ring = |w: f32, a: f32| g.add(Shape::ellipse_stroke(pool, vec2(w, w * 0.22), Stroke::new(1.4_f32, blue.gamma_multiply(a))));
    // Prima cade, poi l'acqua si muove, poi ne nasce un'altra.
    let (fall, wave, born) = ((t / 0.28).min(1.0), ((t - 0.26) / 0.5).clamp(0.0, 1.0), ((t - 0.62) / 0.38).clamp(0.0, 1.0));
    let still = born * born;
    ring(24.0, 0.30 * still);
    ring(13.0, 0.65 * still);
    if wave > 0.0 && wave < 1.0 {
        for lag in [0.0, 0.22] {
            let k = crate::motion::out((wave - lag) / (1.0 - lag));
            if wave > lag {
                ring(4.0 + 25.0 * k, 0.9 * (1.0 - k));
            }
        }
        // Gli schizzi.
        for x in [-1.0_f32, 0.35, 1.0] {
            let up = wave * (1.0 - wave) * 4.0;
            g.circle_filled(pool + vec2(x * 13.0 * wave, -11.0 * up * (1.0 - 0.3 * x.abs())), 1.6 * (1.0 - wave), blue);
        }
    }
    if fall < 1.0 {
        drop_shape(g, rest.lerp(pool - vec2(0.0, 4.0), fall * fall), 1.0, 1.0 + 0.25 * fall, blue);
    } else if born > 0.0 {
        let k = crate::motion::back(born);
        drop_shape(g, rest - vec2(0.0, 5.0 * (1.0 - k)), k, 1.0, blue);
    }
}

/// La goccia: chiara in alto a sinistra e più scura sul fondo, col suo riflesso. `long` la allunga cadendo.
fn drop_shape(g: &egui::Painter, c: Pos2, k: f32, long: f32, blue: Color32) {
    const N: usize = 40;
    let (wide, tall) = (9.4 * k / long.sqrt(), 13.0 * k * long);
    // La punta sta in alto; i fianchi rientrano appena, come in una goccia vera.
    let at = |i: usize| {
        let a = std::f32::consts::TAU * i as f32 / N as f32;
        c + vec2(wide * 1.3 * a.sin() * (a / 2.0).sin().powf(1.5), -tall * a.cos())
    };
    let (light, deep) = (blue.lerp_to_gamma(Color32::WHITE, 0.45), blue.lerp_to_gamma(Color32::BLACK, 0.22));
    let tone = |q: Pos2| {
        let d = (q - c) / vec2(wide.max(0.1), tall.max(0.1));
        light.lerp_to_gamma(deep, (0.5_f32 + 0.34 * d.y + 0.2 * d.x).clamp(0.0, 1.0))
    };
    let mut m = egui::Mesh::default();
    m.colored_vertex(c + vec2(0.0, tall * 0.3), tone(c));
    let edge: Vec<Pos2> = (0..N).map(at).collect();
    for q in &edge {
        m.colored_vertex(*q, tone(*q));
    }
    for i in 0..N as u32 {
        m.add_triangle(0, i + 1, (i + 1) % N as u32 + 1);
    }
    g.add(m);
    g.add(Shape::closed_line(edge, Stroke::new(1.0_f32, deep)));
    // Il riflesso, una virgola sul fianco sinistro.
    let shine: Vec<Pos2> = (0..8).map(|i| { let a = 2.55 + 1.0 * i as f32 / 7.0; c + vec2(a.cos() * wide * 0.62, tall * 0.34 + a.sin() * wide * 0.62) }).collect();
    g.add(Shape::line(shine, Stroke::new(1.8 * k, Color32::from_white_alpha(0xD0))));
}

/// Una finestra col suo prompt, che si apre: `k` è quanto la si sta scegliendo.
pub fn opening(g: &egui::Painter, p: &Palette, c: Pos2, k: f32, now: f64) {
    let r = Rect::from_center_size(c, vec2(54.0, 38.0) * (1.0 + 0.12 * k));
    g.rect(r, 5, p.bg_field, Stroke::new(1.4_f32, p.label_3.lerp_to_gamma(p.accent, k)), StrokeKind::Inside);
    g.hline(r.x_range().shrink(1.0), r.top() + 9.0, Stroke::new(1.0_f32, p.separator));
    for i in 0..3 {
        g.circle_filled(r.min + vec2(6.0 + 5.0 * i as f32, 5.0), 1.3, p.label_3);
    }
    let q = r.min + vec2(9.0, 17.0);
    g.line(vec![q, q + vec2(4.0, 4.0), q + vec2(0.0, 8.0)], Stroke::new(1.7_f32, p.accent));
    if k < 0.5 || now.fract() < 0.55 {
        g.rect_filled(Rect::from_min_size(q + vec2(9.0, 7.0), vec2(4.0 + 12.0 * k, 1.8)), 1, p.label);
    }
}

/// Lo scudo della scena: acciaio in grigi, che prende il colore dato.
fn steel(ui: &Ui, g: &egui::Painter, r: Rect, tint: Color32) {
    let key = egui::Id::unique("scudo d'acciaio");
    let known = ui.ctx().data(|d| d.get_temp::<TextureHandle>(key));
    let t = known.unwrap_or_else(|| {
        let opt = egui::TextureOptions { mipmap_mode: Some(egui::TextureFilter::Linear), ..egui::TextureOptions::LINEAR };
        let t = ui.ctx().load_texture("scudo d'acciaio", duck::artwork(include_bytes!("../../assets/settings/scene_shield.png"), 0), opt);
        ui.ctx().data_mut(|d| d.insert_temp(key, t.clone()));
        t
    });
    g.image(t.id(), r, Rect::from_min_max(Pos2::ZERO, pos2(1.0, 1.0)), tint);
}

/// A che punto della strada è un comando, da 0 a 1, e quanto si vede. Con lo scudo su, quello rischioso
/// si ferma a `wall` e torna indietro; gli altri passano.
fn walk(t: f32, risky: bool, wall: f32) -> (f32, f32) {
    if !risky {
        return (t, (t * 8.0).min((1.0 - t) * 8.0).clamp(0.0, 1.0));
    }
    let x = crate::motion::out((t / 0.4).min(1.0)) * wall;
    (x, (t * 8.0).min((0.9 - t) * 6.0).clamp(0.0, 1.0))
}

/// La safe mode degli agenti: accesa, `rm` si ferma allo scudo; spenta, lo scudo si spegne e arriva
/// alla console anche quello. Si preme ovunque.
pub fn safe_mode(ui: &mut Ui, p: &Palette, on: bool) -> egui::Response {
    const SCENE: f32 = 88.0;
    let name = tr("Safe mode degli agenti");
    let note = if on { tr("Accesa: un agente chiede il permesso, e conferma i comandi rischiosi.") } else { tr("Spenta: chi entra in un gruppo legge ed esegue subito, senza conferme neppure per rm o reboot.") };
    // Alta quanto serve alla spiegazione: nel menu va a capo più volte.
    let about = ui.painter().layout(note.into(), FontId::proportional(duck::NOTE), Color32::PLACEHOLDER, (ui.available_width() - 94.0).max(80.0));
    let (r, resp) = ui.allocate_exact_size(vec2(ui.available_width(), SCENE + 46.0 + about.size().y), Sense::click());
    resp.widget_info(|| egui::WidgetInfo::selected(egui::Role::Switch, true, on, name));
    let now = ui.input(|i| i.time);
    let k = crate::motion::slide(ui.ctx(), resp.id.with("scudo"), f32::from(u8::from(on)), f32::from(u8::from(on)), 0.45, crate::motion::out);
    let tone = p.red.lerp_to_gamma(p.green, k);
    let g = ui.painter().with_clip_rect(r.intersect(ui.clip_rect()));
    let card = r.shrink2(vec2(8.0, 3.0));
    let hot = duck::hover(ui, &resp);
    g.rect(card, duck::CARD, p.bg_field.lerp_to_gamma(p.over, hot * 0.6), Stroke::new(1.0_f32, p.separator.lerp_to_gamma(tone, 0.55)), StrokeKind::Inside);
    // La scena: a sinistra l'agente, in mezzo lo scudo, a destra la console.
    let scene = Rect::from_min_size(card.min, vec2(card.width(), SCENE));
    let wide = (scene.width() - 32.0).min(400.0);
    let road = Rect::from_center_size(scene.center() + vec2(0.0, 2.0), vec2(wide, 64.0));
    let agent = Rect::from_center_size(road.left_center() + vec2(24.0, 0.0), Vec2::splat(48.0));
    let size = vec2((wide * 0.32).clamp(84.0, 120.0), 62.0);
    let console = Rect::from_min_size(pos2(road.right() - size.x, road.center().y - size.y / 2.0), size);
    let (from, to) = (agent.right() - 14.0, console.left() + 14.0);
    let mid = pos2((agent.right() + console.left()) / 2.0, road.center().y);
    g.hline(agent.right()..=console.left(), mid.y, Stroke::new(1.0_f32, p.border));
    let plate = Rect::from_center_size(mid, vec2(48.0, 55.5));
    let wall = (plate.left() - 12.0 - from) / (to - from);
    let steel_at = |down: f32| steel(ui, &g, plate, p.label_3.lerp_to_gamma(tone, k).gamma_multiply(down));
    // Spento, sta dietro a ciò che passa.
    if k < 0.5 {
        steel_at(0.35);
    }
    for (i, text) in ["ls", "rm"].into_iter().enumerate() {
        let t = (now * 0.3 + i as f64 * 0.5).fract() as f32;
        let risky = i == 1;
        let (open, shut) = (walk(t, false, wall), walk(t, risky, wall));
        let x = open.0 + (shut.0 - open.0) * k;
        let seen = open.1 + (shut.1 - open.1) * k;
        // Contro lo scudo trema, come chi bussa.
        let knock = if risky && (0.4..0.6).contains(&t) { (t * 150.0).sin() * 1.5 * k } else { 0.0 };
        let c = if risky { p.red } else { p.label_2 };
        let chip = Rect::from_center_size(pos2(from + (to - from) * x + knock, mid.y), vec2(30.0, 22.0));
        g.rect(chip, duck::CONTROL, p.solid.gamma_multiply(seen), Stroke::new(1.0_f32, c.gamma_multiply(seen)), StrokeKind::Inside);
        g.text(chip.center(), Align2::CENTER_CENTER, text, FontId::monospace(duck::NOTE), c.gamma_multiply(seen));
    }
    if k >= 0.5 {
        steel_at(1.0);
        let tick = [vec2(-8.5, 0.0), vec2(-2.5, 6.5), vec2(9.0, -7.0)].map(|v| mid + v);
        for (c, by, w) in [(Color32::from_black_alpha(0x70), 1.2, 4.0), (Color32::WHITE, 0.0, 3.4)] {
            let line = tick.map(|q| q + vec2(0.0, by));
            for q in line {
                g.circle_filled(q, w / 2.0, c);
            }
            g.line(line.to_vec(), Stroke::new(w, c));
        }
    }
    art(ui, p, Art::Agent, agent);
    // La console, con ciò che le è arrivato.
    g.rect(console, 6, p.solid, Stroke::new(1.0_f32, p.border.lerp_to_gamma(p.red, 1.0 - k)), StrokeKind::Inside);
    let bar = Rect::from_min_size(console.min, vec2(size.x, 13.0)).shrink(1.0);
    g.rect_filled(bar, egui::CornerRadius { nw: 5, ne: 5, ..Default::default() }, p.bg_pressed);
    for (n, c) in [(0xFF, 0x5F, 0x57), (0xFE, 0xBC, 0x2E), (0x28, 0xC8, 0x40)].into_iter().enumerate() {
        g.circle_filled(console.min + vec2(8.0 + 7.0 * n as f32, 6.8), 2.2, Color32::from_rgb(c.0, c.1, c.2));
    }
    for (n, (text, c)) in [("ls", p.label), ("rm -r", p.red.gamma_multiply(1.0 - k))].into_iter().enumerate() {
        let y = console.top() + 25.0 + 20.0 * n as f32;
        let q = pos2(console.left() + 9.0, y - 4.0);
        g.line(vec![q, q + vec2(4.0, 4.0), q + vec2(0.0, 8.0)], Stroke::new(1.7_f32, p.accent));
        g.text(pos2(q.x + 11.0, y), Align2::LEFT_CENTER, text, FontId::monospace(duck::NOTE), c);
        if n == 1 && now.fract() < 0.55 {
            g.rect_filled(Rect::from_min_size(pos2(q.x + 11.0, y - 6.0), vec2(6.0, 12.0)), 0, p.label.gamma_multiply(k));
        }
    }
    // Il nome, lo stato e l'interruttore.
    let low = Rect::from_min_max(pos2(card.left() + 16.0, scene.bottom() + 4.0), card.max - vec2(12.0, 6.0));
    let title = duck::line(ui, name, duck::NOTE, p.label, low.width() - 50.0);
    g.galley(low.min, title, p.label);
    g.galley(low.min + vec2(0.0, 20.0), about, p.label_2.lerp_to_gamma(p.red, 1.0 - k));
    duck::knob(ui, p, Rect::from_center_size(pos2(low.right() - 18.0, low.top() + 22.0), vec2(36.0, 18.0)), resp.id.with("acceso"), on);
    // La scena si muove finché la si guarda.
    ui.ctx().request_repaint_after(std::time::Duration::from_millis(33));
    resp.on_hover_cursor(egui::CursorIcon::PointingHand)
}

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
            // Cade una volta comparendo, e di nuovo finché ci si sta sopra.
            let now = ui.input(|i| i.time);
            let me = egui::Id::unique("goccia che cade");
            let over = ui.rect_contains_pointer(r.expand(6.0));
            let (mut since, seen) = ui.data(|d| d.get_temp::<(f64, f64)>(me)).unwrap_or((now, now));
            if now - seen > 0.5 || (over && now - since > FALL) {
                since = now;
            }
            ui.data_mut(|d| d.insert_temp(me, (since, now)));
            let t = ((now - since) / FALL) as f32;
            if t < 1.0 || over {
                ui.ctx().request_repaint();
            }
            water(&g, r, blue, t.min(1.0));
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
            for (a, tone) in [(0.0, p.label_2), (std::f32::consts::PI, p.accent)] {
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
            let f = FontId::monospace(duck::NOTE);
            let typed = g.text(r.min + vec2(15.0, 21.0), Align2::LEFT_CENTER, "apt", f.clone(), p.label);
            g.text(pos2(typed.right() + 1.0, typed.center().y), Align2::LEFT_CENTER, "…", f, p.label_3);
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
            g.text(r.min + vec2(53.0, 21.0), Align2::CENTER_CENTER, "?", FontId::proportional(duck::BODY), p.accent);
        }
        Pic::Risk | Pic::RiskAgent => {
            frame();
            if matches!(what, Pic::Risk) {
                mark(8.0, 18.0);
            } else {
                g.text(r.min + vec2(11.0, 20.5), Align2::CENTER_CENTER, '\u{f06a9}', duck::glyph(11.0), p.accent);
            }
            g.text(r.min + vec2(20.0, 21.0), Align2::LEFT_CENTER, "rm", FontId::monospace(duck::NOTE), p.label);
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
    fn a_risky_command_never_passes_the_shield() {
        for t in (0..=100).map(|n| n as f32 / 100.0) {
            assert!(walk(t, true, 0.4).0 <= 0.4);
        }
        assert_eq!(walk(1.0, false, 0.4).0, 1.0);
    }

    #[test]
    fn every_art_is_a_picture() {
        for a in [Art::Info, Art::Look, Art::Connections, Art::Groups, Art::Shell, Art::Hints, Art::Edit, Art::Vault, Art::VaultOpen, Art::VaultNew, Art::Updates, Art::Permits, Art::Ssh, Art::Telnet, Art::Serial, Art::Tcp, Art::Local] {
            assert!(eframe::icon_data::from_png_bytes(a.png()).is_ok());
        }
    }
}
