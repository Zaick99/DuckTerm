//! La pagina delle impostazioni: a sinistra le sezioni e la ricerca, a destra quella scelta, a gruppi
//! di righe col testo a sinistra e il controllo a destra. Ogni modifica vale subito.

use crate::stay::{self, Stay};
use crate::lang::{self, tr};
use crate::tf;
use eframe::egui::{self, Align, CentralPanel, Color32, DragValue, FontId, Frame, Id, Key, Layout, Margin, Panel, Rect, RichText, ScrollArea, Sense, Shape, Stroke, StrokeKind, Ui, UiBuilder, Vec2, pos2, vec2};

mod journal;

use super::frame;
use super::panes::Thing;
use super::pics::{self, Art, Pic};
use super::{App, Deed, Dialog, Edit, Page, Safe, Tab, Want, Whose};
use crate::form;
use crate::duck::{self, Palette};
use crate::motion::{self, Style};
use crate::model::{Kind, Reach, ThemeChoice};
use crate::schemes::{self, Scheme};
use crate::session::local;
use crate::store;
use crate::update::State;

/// Cosa chiede la pagina che non sia una semplice preferenza.
pub(super) enum Do {
    /// Dimentica il testo delle console.
    Blank,
    Forget,
    Create,
    Change,
    Lock,
    /// È cambiato quando richiede la password.
    Stay,
    Unlock,
    #[cfg(not(handheld))]
    Import,
    /// Ciò che si fa anche dal tasto destro delle schede.
    Tab(Deed),
    /// Installa la versione nuova, o porta dove la si scarica.
    Update,
    Export,
    Unpack,
    Keys,
    Icon(Whose),
    Gather(u64),
    /// Toglie il permesso all'agente di quella scheda.
    Revoke(u64),
    /// Le preferenze come appena installato.
    Reset,
    #[cfg(not(handheld))]
    Quit,
}

/// Lo spazio di un tasto della barra.
pub fn cell() -> Vec2 {
    Vec2::splat(if duck::PHONE { 40.0 } else { 32.0 })
}

pub(super) fn bar_button(ui: &mut Ui, p: &Palette, plain: bool, name: &str) -> (egui::Pos2, egui::Response) {
    let (r, resp) = ui.allocate_exact_size(cell(), Sense::click());
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, name));
    if resp.hovered() && !plain {
        ui.painter().rect_filled(r, duck::CONTROL, p.bg_hover);
    }
    (r.center(), resp.on_hover_text(name).on_hover_cursor(egui::CursorIcon::PointingHand))
}

/// La rotellina delle impostazioni: quando sono aperte diventa arancione, senza riquadro.
pub fn gear(ui: &mut Ui, p: &Palette, on: bool) -> egui::Response {
    let (c, resp) = bar_button(ui, p, on, tr("Impostazioni"));
    let c_on = ui.ctx().animate_bool_with_time(resp.id.with("aperte"), on, 0.25);
    let tone = p.label.lerp_to_gamma(p.accent, c_on);
    for k in 0..8 {
        let d = Vec2::angled(std::f32::consts::TAU * (k as f32 + 0.5) / 8.0);
        ui.painter().line_segment([c + d * 3.8, c + d * 6.0], Stroke::new(2.0_f32, tone));
    }
    ui.painter().circle_stroke(c, 3.8, Stroke::new(1.3_f32, tone));
    ui.painter().circle_filled(c, 1.2, tone);
    resp
}

/// Il `+`, dello stesso colore della rotellina: apre la pagina delle aperture rapide.
pub fn plus(ui: &mut Ui, p: &Palette) -> egui::Response {
    let (c, resp) = bar_button(ui, p, false, tr("Apri"));
    let s = Stroke::new(1.6_f32, p.label);
    ui.painter().line_segment([c - vec2(5.0, 0.0), c + vec2(5.0, 0.0)], s);
    ui.painter().line_segment([c - vec2(0.0, 5.0), c + vec2(0.0, 5.0)], s);
    resp
}

/// Una sezione: il gruppo dell'elenco in cui sta, il nome e cosa contiene.
struct Section {
    group: &'static str,
    title: &'static str,
    about: &'static str,
}

const NEWS: &str = "https://github.com/Zaick99/DuckTerm/blob/main/CHANGELOG.md";

const SOURCE: &str = "https://github.com/Zaick99/DuckTerm";

const LOOK: usize = 0;
const CONNECT: usize = 1;
const GROUPS: usize = 2;
const SHELL: usize = 3;
const EDIT: usize = 4;
const HINTS: usize = 5;
const VAULT: usize = 6;
const PERMITS: usize = 7;
const UPDATES: usize = 8;
const HOME: usize = 9;

/// Nell'ordine delle costanti qui sopra.
fn sections() -> [Section; 10] {
    let (duck, term, safe, app) = ("DuckTerm", tr("Terminale"), tr("Sicurezza"), tr("Programma"));
    let s = |group, title, about| Section { group, title, about };
    [
        s(duck, tr("Aspetto"), tr("La lingua, il tema, i colori del terminale e i suoni.")),
        s(duck, tr("Connessioni"), tr("Aggiungerne, provarle, accenderle e spegnerle.")),
        s(duck, tr("Gruppi"), tr("Le macchine da comandare insieme.")),
        s(term, tr("Sessioni"), tr("La shell locale, cosa si riapre e cosa si ricorda.")),
        s(term, tr("Tastiera e appunti"), tr("Le scorciatoie, copiare e incollare.")),
        s(term, tr("Suggerimenti"), tr("I comandi già usati, proposti mentre scrivi.")),
        s(safe, tr("Cassaforte"), tr("Le connessioni salvate, cifrate con una password.")),
        s(safe, tr("Permessi"), tr("Cosa chiede conferma, e cosa possono fare gli agenti.")),
        s(app, tr("Aggiornamenti"), tr("La versione in uso, e quella nuova quando c'è.")),
        s(app, tr("Informazioni"), tr("La versione, i dati e le preferenze.")),
    ]
}

/// Cosa la pagina ricorda da un fotogramma all'altro.
#[derive(Default)]
pub struct Prefs {
    journal: journal::Log,
    at: usize,
    /// Sul telefono: si è dentro a una sezione, e non nell'elenco.
    inside: bool,
    /// Da che parte arriva la sezione: +1 dal basso, -1 dall'alto, 0 ferma.
    from: f32,
    find: String,
    focus: bool,
    /// Con poco spazio l'elenco è di sole tessere, finché non si cerca.
    wide: bool,
    /// La riga da portare in vista e indicare, e da quando.
    show: Option<(String, Option<f64>)>,
    /// Si è premuto Ripristina: manca la conferma.
    reset: bool,
}

impl Prefs {
    pub fn search(&mut self) {
        self.focus = true;
        self.wide = true;
    }

    fn open(&mut self, at: usize) {
        if self.at != at {
            self.from = if at > self.at { 1.0 } else { -1.0 };
            self.at = at;
        }
        self.reset = false;
        self.inside = true;
        self.find.clear();
        self.wide = false;
    }
}

struct Hit {
    section: usize,
    name: String,
    note: String,
}

/// Le righe di una sezione. Con `hits` non disegna: le elenca, per la ricerca.
struct Sheet<'a> {
    p: &'a Palette,
    section: usize,
    hits: Option<Vec<Hit>>,
    show: Option<(String, Option<f64>)>,
    first: bool,
    /// Cosa sta a sinistra della prossima riga.
    lead: Option<Lead>,
    /// Quanto è alta almeno la prossima riga.
    tall: f32,
}

enum Lead {
    /// Il segno di un passo: a destra non c'è nulla, e il testo prende tutta la riga.
    Step(char),
}

impl Sheet<'_> {
    /// Un gruppo di righe in un riquadro, col suo titolo sopra se ne ha uno.
    fn card(&mut self, ui: &mut Ui, title: &str, add: impl FnOnce(&mut Ui, &mut Self)) {
        if self.hits.is_some() {
            let start = self.hits.as_ref().map_or(0, Vec::len);
            add(ui, self);
            if let Some(hits) = &mut self.hits {
                for hit in &mut hits[start..] {
                    hit.note.push(' ');
                    hit.note.push_str(title);
                }
            }
            return;
        }
        if !title.is_empty() {
            self.head(ui, title);
        } else {
            ui.add_space(8.0);
        }
        self.first = true;
        let frame = Frame::new().fill(self.p.bg_field_alt.gamma_multiply(duck::cover())).stroke(Stroke::new(1.0_f32, self.p.separator)).corner_radius(duck::PANEL).inner_margin(Margin::symmetric(0, 4));
        frame.show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.spacing_mut().item_spacing.y = 0.0;
            add(ui, self);
        });
        ui.add_space(8.0);
    }

    /// Cosa si sceglie, una spiegazione se serve, e il controllo: a destra, o sotto se `below`.
    fn put(&mut self, ui: &mut Ui, name: &str, note: &str, below: bool, add: impl FnOnce(&mut Ui)) {
        if let Some(h) = &mut self.hits {
            return h.push(Hit { section: self.section, name: name.into(), note: note.into() });
        }
        let (p, lead, tall) = (self.p, self.lead.take(), std::mem::replace(&mut self.tall, 32.0));
        if !std::mem::take(&mut self.first) {
            let r = ui.max_rect().shrink2(vec2(16.0, 0.0));
            ui.painter().hline(r.x_range(), ui.cursor().top(), Stroke::new(1.0_f32, p.separator));
        }
        let under = ui.painter().add(Shape::Noop);
        let done = Frame::new().inner_margin(Margin::symmetric(16, 9)).show(ui, |ui| {
            let text = |ui: &mut Ui| {
                if note.is_empty() {
                    ui.add(egui::Label::new(name).wrap());
                    return;
                }
                ui.vertical(|ui| {
                    ui.spacing_mut().item_spacing.y = 3.0;
                    ui.label(name);
                    duck::caption(ui, p, note);
                });
            };
            ui.set_width(ui.available_width());
            if below || ui.available_width() < 520.0 {
                text(ui);
                ui.add_space(8.0);
                ui.horizontal_wrapped(add);
            } else {
                ui.horizontal(|ui| {
                    ui.set_min_height(tall);
                    let step = matches!(lead, Some(Lead::Step(_)));
                    if let Some(l) = lead {
                        let (r, _) = ui.allocate_exact_size(Vec2::splat(if step { 32.0 } else { 26.0 }), Sense::hover());
                        let (glyph, size) = match l {
                            Lead::Step(g) => {
                                ui.painter().rect_filled(r, duck::CONTROL, p.accent_soft);
                                (Some(g), 15.0)
                            }
                        };
                        if let Some(g) = glyph {
                            ui.painter().text(r.center(), egui::Align2::CENTER_CENTER, g, FontId::proportional(size), p.accent);
                        }
                        ui.add_space(6.0);
                    }
                    // Il selettore dei colori con il campione richiede 220 + 62 punti più i margini.
                    let width = ui.available_width();
                    let half = if step { width } else { (width * 0.54).min(width - 304.0) };
                    ui.scope(|ui| {
                        ui.set_width(half);
                        text(ui);
                    });
                    if !step {
                        ui.with_layout(Layout::right_to_left(Align::Center).with_main_wrap(true), add);
                    }
                });
            }
        });
        let now = ui.input(|i| i.time);
        if let Some((_, since)) = self.show.as_mut().filter(|s| s.0 == name) {
            if since.is_none() {
                // Una riga più alta della pagina si mostra dal suo titolo.
                let r = done.response.rect;
                let tall = r.height() > ui.clip_rect().height() - 24.0;
                ui.scroll_to_rect(if tall { r.expand2(vec2(0.0, 24.0)) } else { r }, Some(if tall { Align::Min } else { Align::Center }));
            }
            let k = 1.0 - (now - *since.get_or_insert(now)) as f32 / 1.8;
            if k > 0.0 {
                ui.painter().set(under, Shape::rect_filled(done.response.rect, 0, p.accent_soft.gamma_multiply((k * 2.0).min(1.0))));
                ui.ctx().request_repaint();
            } else {
                self.show = None;
            }
        }
    }

    fn row(&mut self, ui: &mut Ui, name: &str, note: &str, add: impl FnOnce(&mut Ui)) {
        self.put(ui, name, note, false, add);
    }

    fn check(&mut self, ui: &mut Ui, on: &mut bool, name: &str, note: &str) {
        self.show(ui, on, name, note, None);
    }

    /// Un interruttore col disegno di cosa cambia.
    fn show(&mut self, ui: &mut Ui, on: &mut bool, name: &str, note: &str, pic: impl Into<Option<Pic>>) {
        let (p, pic) = (self.p, pic.into());
        if pic.is_some() {
            self.tall = pics::SIZE.y;
        }
        self.row(ui, name, note, |ui| {
            if duck::switch(ui, p, *on, 20.0, name).clicked() {
                *on = !*on;
            }
            if let Some(k) = pic {
                ui.add_space(8.0);
                pics::pic(ui, p, k);
            }
        });
    }

    /// Come sta qualcosa, detto anche dal colore.
    fn state(&mut self, ui: &mut Ui, name: &str, note: &str, now: &str, tone: Color32) {
        self.row(ui, name, note, |ui| drop(duck::chip(ui, now, tone)));
    }

    /// Un passo di come funziona: niente da scegliere, solo da leggere.
    fn step(&mut self, ui: &mut Ui, glyph: char, name: &str, note: &str) {
        self.lead = Some(Lead::Step(glyph));
        self.row(ui, name, note, |_| {});
    }

    /// Un riquadro da leggere, col suo segno e il suo colore.
    fn notice(&mut self, ui: &mut Ui, title: &str, glyph: char, tone: Color32, text: &str) {
        if let Some(h) = &mut self.hits {
            return h.push(Hit { section: self.section, name: title.into(), note: text.into() });
        }
        self.head(ui, title);
        let frame = Frame::new().fill(duck::alpha(tone, 0x14)).stroke(Stroke::new(1.0_f32, duck::alpha(tone, 0x50))).corner_radius(duck::PANEL).inner_margin(Margin::symmetric(16, 12));
        frame.show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal_top(|ui| {
                ui.label(RichText::new(glyph).size(15.0).color(tone));
                ui.add_space(6.0);
                ui.vertical(|ui| ui.label(text));
            });
        });
        ui.add_space(8.0);
    }

    fn head(&self, ui: &mut Ui, title: &str) {
        ui.add_space(10.0);
        ui.horizontal(|ui| {
            ui.add_space(16.0);
            ui.add(egui::Label::new(RichText::new(title.to_uppercase()).size(duck::NOTE).color(self.p.label_3)).wrap());
        });
    }
}

/// «ESC Esci», col tasto disegnato: si preme qui o sulla tastiera.
fn leave(ui: &mut Ui, p: &Palette) -> bool {
    let word = ui.painter().layout_no_wrap(tr("esci").into(), FontId::proportional(duck::NOTE), p.label_2);
    let (r, resp) = ui.allocate_exact_size(vec2(word.size().x + 64.0, 32.0), Sense::click());
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, tr("esci")));
    if resp.hovered() || resp.has_focus() {
        ui.painter().rect_filled(r, duck::CONTROL, p.bg_hover);
    }
    let key = Rect::from_min_size(r.min + vec2(8.0, 8.0), vec2(40.0, 16.0));
    pics::cap(ui, p, key, "ESC", duck::NOTE);
    let at = pos2(key.right() + 8.0, r.center().y - word.size().y / 2.0);
    ui.painter().galley(at, word, p.label_2);
    resp.on_hover_cursor(egui::CursorIcon::PointingHand).clicked()
}

fn ui_step() -> f32 {
    if duck::PHONE { 44.0 } else { 26.0 }
}

/// Minuscole e senza accenti: «Velocità» e «velocita» sono la stessa cosa.
fn plain(s: &str) -> String {
    let bare = |c: char| match c {
        'à' | 'á' | 'â' | 'ã' | 'ä' => 'a',
        'è' | 'é' | 'ê' | 'ë' => 'e',
        'ì' | 'í' | 'î' | 'ï' => 'i',
        'ò' | 'ó' | 'ô' | 'õ' | 'ö' => 'o',
        'ù' | 'ú' | 'û' | 'ü' => 'u',
        'ç' => 'c',
        'ñ' => 'n',
        c => c,
    };
    s.to_lowercase().chars().map(bare).collect()
}

/// Come si chiama la stessa cosa altrove, nelle lingue dell'app.
const ALIKE: &[&[&str]] = &[
    &["font", "carattere", "character", "caracter", "schrift", "police"],
    &["colore", "color", "couleur", "farbe", "cor", "tema", "theme", "thema", "schema", "scheme"],
    &["password", "cassaforte", "vault", "chiave", "key", "clave", "llave", "tresor", "coffre", "cofre", "passwort", "contrasena", "senha"],
    &["suono", "sound", "goccia", "gocce", "son", "sonido", "som", "ton"],
    &["storia", "history", "storico", "cronologia", "historial", "historique", "verlauf", "historico"],
];

/// Una parola di `text` comincia così, o ne comincia una che vuol dire lo stesso.
fn starts(text: &str, w: &str) -> bool {
    let any = |w: &str| text.split(|c: char| !c.is_alphanumeric()).any(|x| x.starts_with(w));
    any(w) || (w.chars().count() > 2 && ALIKE.iter().filter(|a| a.iter().any(|x| x.starts_with(w))).any(|a| a.iter().any(|x| any(x))))
}

/// Ogni parola deve stare nel nome, nella nota o nella sezione; prima chi l'ha nel nome.
fn matches(hits: Vec<Hit>, wanted: &str) -> Vec<Hit> {
    let wanted = plain(wanted);
    let words: Vec<&str> = wanted.split_whitespace().collect();
    let all = sections();
    let mut found: Vec<(u8, Hit)> = vec![];
    for h in hits {
        let (name, note, place) = (plain(&h.name), plain(&h.note), plain(all[h.section].title));
        if words.iter().all(|w| starts(&name, w) || starts(&note, w) || starts(&place, w)) {
            let rank = if words.iter().any(|w| name.starts_with(w)) {
                0
            } else if words.iter().any(|w| starts(&name, w)) {
                1
            } else {
                2
            };
            found.push((rank, h));
        }
    }
    found.sort_by_key(|f| f.0);
    found.into_iter().map(|f| f.1).collect()
}

/// Un tema scelto guardandolo: una finestra in piccolo, col nome sotto.
fn picture(ui: &mut Ui, p: &Palette, theme: ThemeChoice, name: &str, on: bool) -> bool {
    let (r, resp) = ui.allocate_exact_size(vec2(128.0, 104.0), Sense::click());
    resp.widget_info(|| egui::WidgetInfo::selected(egui::Role::RadioButton, true, on, name));
    let w = Rect::from_min_size(r.min, vec2(128.0, 78.0));
    let draw = |clip: Rect, dark: bool| {
        let (c, d) = (ui.painter().with_clip_rect(clip.intersect(ui.clip_rect())), duck::palette(dark));
        c.rect_filled(w, 4, d.bg_content);
        c.rect_filled(Rect::from_min_size(w.min + vec2(8.0, 7.0), vec2(38.0, 9.0)), 2, d.bg_pressed);
        c.rect_filled(Rect::from_min_size(w.min + vec2(8.0, 15.0), vec2(38.0, 1.5)), 0, d.accent);
        c.hline(w.x_range(), w.top() + 21.0, Stroke::new(1.0_f32, d.separator));
        for (k, (long, tone)) in [(44.0, d.accent), (78.0, d.label), (62.0, d.label_2), (70.0, d.label_2)].into_iter().enumerate() {
            c.rect_filled(Rect::from_min_size(w.min + vec2(10.0, 30.0 + 11.0 * k as f32), vec2(long, 3.0)), 1, tone);
        }
    };
    match theme {
        ThemeChoice::Light => draw(w, false),
        ThemeChoice::Dark => draw(w, true),
        ThemeChoice::System => {
            draw(w.with_max_x(w.center().x), false);
            draw(w.with_min_x(w.center().x), true);
        }
    }
    let line = if on { Stroke::new(2.0_f32, p.accent) } else { Stroke::new(1.0_f32, if resp.hovered() { p.label_3 } else { p.border }) };
    ui.painter().rect_stroke(w, 4, line, StrokeKind::Outside);
    ui.painter().text(pos2(w.center().x, r.bottom() - 9.0), egui::Align2::CENTER_CENTER, name, FontId::proportional(duck::NOTE), if on { p.label } else { p.label_2 });
    resp.on_hover_cursor(egui::CursorIcon::PointingHand).clicked()
}

fn swatch(ui: &mut Ui, x: &Scheme) {
    let (r, _) = ui.allocate_exact_size(vec2(64.0, 16.0), Sense::hover());
    let c = |c: alacritty_terminal::vte::ansi::Rgb| Color32::from_rgb(c.r, c.g, c.b);
    ui.painter().rect_filled(r, duck::CONTROL, c(x.bg));
    for (i, k) in [1usize, 3, 2, 6, 4, 5].iter().enumerate() {
        duck::mark(ui, r.left_center() + vec2(8.0 + 9.0 * i as f32, 0.0), 6.0, c(x.ansi[*k]));
    }
}

/// Come si vedrà il terminale: schema, carattere e colori del testo di adesso.
fn sample(ui: &mut Ui, p: &Palette, x: &Scheme, size: f32, tint: bool) {
    let c = |c: alacritty_terminal::vte::ansi::Rgb| Color32::from_rgb(c.r, c.g, c.b);
    let (fg, font) = (c(x.fg), FontId::monospace(size));
    let hue = |k: usize| if tint { c(x.ansi[k]) } else { fg };
    let rows: [&[(&str, Color32)]; 3] = [
        &[("❯ ", c(x.ansi[2])), ("ping -c 1 web1.lan", fg)],
        &[("64 bytes from ", fg), ("192.168.1.10", hue(6)), (": ", fg), ("time=0.4 ms", fg)],
        &[("eth0", hue(4)), (" is ", fg), ("up", hue(2)), (", wlan0 is ", fg), ("down", hue(1))],
    ];
    let step = size * 1.5;
    let (r, resp) = ui.allocate_exact_size(vec2(ui.available_width(), step * rows.len() as f32 + 20.0), Sense::hover());
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Label, true, tr("Anteprima")));
    ui.painter().rect(r, duck::PANEL, c(x.bg), Stroke::new(1.0_f32, p.border), StrokeKind::Inside);
    let inner = ui.painter().with_clip_rect(r.shrink(4.0).intersect(ui.clip_rect()));
    for (i, row) in rows.iter().enumerate() {
        let mut at = pos2(r.left() + 14.0, r.top() + 10.0 + step * (i as f32 + 0.5));
        for (text, tone) in *row {
            at.x = inner.text(at, egui::Align2::LEFT_CENTER, *text, font.clone(), *tone).right();
        }
        if i == 0 {
            inner.rect_filled(Rect::from_center_size(at + vec2(size * 0.35, 0.0), vec2(size * 0.6, size * 1.25)), 0, c(x.cursor));
        }
    }
}

impl App {
    /// Entra nelle impostazioni o ne esce, tornando a ciò che c'era sotto.
    pub(super) fn prefer(&mut self, on: bool) {
        self.prefs.inside &= !on || !duck::PHONE;
        // Il menu mostra già nome e versione: entra direttamente nelle preferenze visive.
        if on && !self.preferring {
            (self.prefs.at, self.prefs.from) = (LOOK, 0.0);
        }
        self.preferring = on;
        self.grab = !on;
    }

    /// Il modulo vuoto, nelle impostazioni.
    pub(super) fn add_connection(&mut self) {
        self.prefer(true);
        self.prefs.open(CONNECT);
        if self.form.dirty() { return; }
        self.form.blank();
        self.grab = true;
    }

    /// Una connessione salvata, da cambiare.
    pub(super) fn edit_connection(&mut self, q: crate::model::Profile) {
        self.prefer(true);
        self.prefs.open(CONNECT);
        if !self.form.dirty() { self.form.show(q); }
    }

    /// Una connessione aperta al volo, da salvare: il modulo è già pieno.
    pub(super) fn keep_connection(&mut self, q: crate::model::Profile) {
        self.prefer(true);
        self.prefs.open(CONNECT);
        if !self.form.dirty() { self.form.capture(q); }
    }

    pub(super) fn settings_page(&mut self, ui: &mut Ui, p: &Palette) {
        let before = self.set.clone();
        let mut act = None;
        let small = ui.available_width() < 640.0;
        if ui.input_mut(|i| i.consume_key(egui::Modifiers::COMMAND, Key::F)) {
            self.prefs.search();
        }
        // Esc chiude prima una tendina, un dialogo o la ricerca.
        let busy = self.dialog.is_some() || egui::Popup::is_any_open(ui.ctx()) || self.prefs.wide || !self.prefs.find.is_empty();
        let mut quit = !busy && ui.input(|i| i.key_pressed(Key::Escape));
        // Dentro a un modulo o a un gruppo, Esc torna prima all'elenco.
        if quit && self.up() {
            quit = false;
        }
        let from = motion::mark(ui);
        if duck::PHONE && small {
            self.phone_settings(ui, p, &mut act, &mut quit);
        } else {
        let narrow = small && !self.prefs.wide;
        // Cercando in una finestra stretta, accanto all'elenco alla pagina resterebbe una striscia.
        let alone = small && !narrow && ui.available_width() < 520.0;
        let side = Panel::left("sezioni").exact_size(if alone { ui.available_width() } else if narrow { 58.0 } else { 212.0 }).resizable(false);
        side.frame(Frame::new().fill(p.bg_sidebar).inner_margin(Margin { left: 10, right: 10, top: 14, bottom: 10 })).show(ui, |ui| self.side(ui, p, narrow, &mut act));
        if !alone {
            CentralPanel::default().frame(Frame::new().fill(p.bg_content)).show(ui, |ui| quit |= self.section(ui, p, &mut act));
        }
        }
        self.motion.track(ui, Id::unique("impostazioni"), from, Style::Pane, true);
        if quit {
            self.prefer(false);
        }
        if self.set != before {
            if self.set.accent != before.accent {
                self.logo = Self::logos(ui.ctx(), self.set.accent);
            }
            if self.set.theme != before.theme {
                self.apply_theme(ui.ctx());
            }
            // Trascinando un numero cambia a ogni pixel: su disco ci va quando il mouse si ferma.
            self.settle = true;
        }
        if self.settle && !ui.input(|i| i.pointer.any_down()) {
            self.settle = false;
            self.save_settings();
        }
        let ctx = ui.ctx().clone();
        match act {
            Some(Do::Blank) => {
                if let Some(k) = &self.keep {
                    k.forget(None);
                }
            }
            Some(Do::Forget) => {
                self.hist.clear();
                self.save_history();
            }
            Some(Do::Create) => self.dialog = Some(Dialog::Create { a: String::new(), b: String::new(), then: None, focus: true }),
            Some(Do::Change) => self.dialog = Some(Dialog::ChangePassword { a: String::new(), b: String::new(), focus: true }),
            Some(Do::Update) => match self.updater.state() {
                State::Offer(v) => self.dialog = Some(Dialog::Update { version: v.to_string(), admin: false }),
                State::Ready(v, how, _) => self.dialog = Some(Dialog::Update { version: v.to_string(), admin: matches!(how, crate::update::How::Deb(_)) }),
                _ => ctx.open_url(egui::OpenUrl::new_tab(crate::update::PAGE)),
            },
            Some(Do::Export) => self.dialog = Some(Dialog::Export(super::pack::Export::new())),
            Some(Do::Unpack) => self.dialog = Some(Dialog::Import(super::pack::Import::new(None))),
            Some(Do::Keys) => {
                if let Safe::Open(v) = &self.safe {
                    let names = ["ANTHROPIC_API_KEY", "OPENAI_API_KEY", "GEMINI_API_KEY"];
                    let known = names.map(|n| (n, v.data.keys.get(n).cloned().unwrap_or_default())).into();
                    let more = v.data.keys.iter().filter(|k| !names.contains(&k.0.as_str())).map(|(k, v)| format!("{k}={v}\n")).collect();
                    self.dialog = Some(Dialog::Keys { known, more });
                }
            }
            Some(Do::Revoke(tab)) => self.act(&ctx, Deed::Revoke(tab)),
            Some(Do::Reset) => self.reset_settings(&ctx),
            Some(Do::Lock) => self.lock(),
            Some(Do::Stay) => self.stay(),
            Some(Do::Unlock) => self.unlock(&ctx),
            #[cfg(not(handheld))]
            Some(Do::Import) => self.import(),
            Some(Do::Tab(d)) => self.act(&ctx, d),
            Some(Do::Icon(of)) => self.dialog = Some(Dialog::Icon { of, filter: String::new(), focus: true }),
            Some(Do::Gather(tab)) => self.dialog = Some(Dialog::NewGroup { tab, name: String::new(), focus: true }),
            #[cfg(not(handheld))]
            Some(Do::Quit) => ctx.send_viewport_cmd(egui::ViewportCommand::Close),
            None => {}
        }
    }

    /// Tutto come appena installato, tranne ciò che toglierebbe una protezione o qualcosa di scritto a mano.
    fn reset_settings(&mut self, ctx: &egui::Context) {
        let was = &self.set;
        self.set = crate::model::Settings {
            language: was.language.clone(),
            shell: was.shell.clone(),
            places: was.places.clone(),
            private_new: was.private_new,
            // Quando si chiude la cassaforte lo sa anche il sistema: si cambia solo dalla sua pagina.
            stay: was.stay,
            lock_after: was.lock_after,
            ..Default::default()
        };
        duck::set_glass(self.set.transparency);
        frame::glass(ctx);
        self.logo = Self::logos(ctx, self.set.accent);
        self.apply_theme(ctx);
        self.save_settings();
    }

    /// Una pagina indietro nella sezione che si guarda; falso se si è già alla prima.
    fn up(&mut self) -> bool {
        match self.prefs.at {
            CONNECT if self.form.open && !self.locked() => {
                self.form.back();
                true
            }
            GROUPS => self.teams.calm(),
            _ => false,
        }
    }

    pub(super) fn show_vault(&mut self) {
        self.prefs.open(VAULT);
    }

    /// Dal gruppo appena creato si torna alla connessione che lo aspettava.
    pub(super) fn group_made(&mut self, name: &str) {
        self.form.p.group = name.into();
        self.prefs.open(CONNECT);
    }

    /// Una pagina alla volta: l'elenco, la sezione, il modulo. Indietro ne risale una.
    fn phone_settings(&mut self, ui: &mut Ui, p: &Palette, act: &mut Option<Do>, quit: &mut bool) {
        let mut up = std::mem::take(quit);
        if self.prefs.inside {
            CentralPanel::default().frame(Frame::new().fill(p.bg_content)).show(ui, |ui| up |= self.section(ui, p, act));
        } else {
            let f = Frame::new().fill(p.bg_content).inner_margin(Margin { left: 14, right: 14, top: 12, bottom: 0 });
            CentralPanel::default().frame(f).show(ui, |ui| {
                ui.horizontal(|ui| {
                    up |= duck::back(ui, p);
                    ui.label(RichText::new(tr("Impostazioni")).size(duck::BODY));
                });
                ui.add_space(8.0);
                self.side(ui, p, false, act);
            });
        }
        if up && self.prefs.inside && self.up() {
        } else if up && self.prefs.inside {
            self.prefs.inside = false;
            self.prefs.from = -1.0;
        } else {
            *quit = up;
        }
    }

    /// L'elenco delle sezioni, o le impostazioni trovate.
    fn side(&mut self, ui: &mut Ui, p: &Palette, narrow: bool, act: &mut Option<Do>) {
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 9.0;
            let (r, _) = ui.allocate_exact_size(Vec2::splat(38.0), Sense::hover());
            egui::Image::new(&self.logo[usize::from(ui.visuals().dark_mode)]).paint_at(ui, r);
            if !narrow {
                ui.vertical(|ui| {
                    ui.spacing_mut().item_spacing.y = 1.0;
                    duck::wordmark(ui, p, duck::BODY);
                    duck::caption(ui, p, &tf!("Versione {}", env!("CARGO_PKG_VERSION")));
                });
            }
        });
        ui.add_space(12.0);
        if narrow {
            let (r, resp) = ui.allocate_exact_size(vec2(38.0, 30.0), Sense::click());
            resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, tr("Cerca…")));
            if resp.hovered() {
                ui.painter().rect_filled(r, duck::CONTROL, p.bg_hover);
            }
            // Disegnata: il font ha «fl» al posto di quella lente.
            let (c, s) = (r.center() - vec2(1.5, 1.5), Stroke::new(1.6_f32, p.label_2));
            ui.painter().circle_stroke(c, 5.0, s);
            ui.painter().line_segment([c + vec2(3.6, 3.6), c + vec2(8.0, 8.0)], s);
            if resp.on_hover_text(tr("Cerca…")).clicked() {
                self.prefs.search();
            }
        } else {
            let field = ui.add(duck::field(&mut self.prefs.find).id_salt("cerca").hint_text(tr("Cerca…")).desired_width(f32::INFINITY).margin(Margin::symmetric(8, 6)));
            if std::mem::take(&mut self.prefs.focus) {
                field.request_focus();
            }
            if field.lost_focus() && ui.input(|i| i.key_pressed(Key::Escape)) {
                self.prefs.find.clear();
                self.prefs.wide = false;
            }
        }
        ui.add_space(8.0);
        if let Some((index, title)) = self.tabs.iter().enumerate().find_map(|(i, tab)| match &tab.page {
            Page::Term(t) if t.ask.is_some() || t.s.shared.has_ask() => Some((i, t.s.profile.title())),
            _ => None,
        }) {
            let label = tf!("Richiesta in attesa: {}", title);
            let response = if narrow {
                duck::icon_button(ui, p, '\u{ea6c}', &label, false)
            } else {
                ui.add(egui::Button::new(RichText::new(&label).color(p.accent_text)).truncate()).on_hover_text(label)
            };
            if response.clicked() { self.go(index); }
        }
        let mut open = None;
        // Stretta, la barra di scorrimento finirebbe sulle icone.
        let bar = if narrow { egui::scroll_area::ScrollBarVisibility::AlwaysHidden } else { egui::scroll_area::ScrollBarVisibility::VisibleWhenNeeded };
        ScrollArea::vertical().auto_shrink(false).scroll_bar_visibility(bar).show(ui, |ui| {
            if self.prefs.find.trim().is_empty() {
                open = self.list(ui, p, narrow);
                return;
            }
            let hits = (0..sections().len()).flat_map(|k| {
                let mut s = Sheet { p, section: k, hits: Some(vec![]), show: None, first: true, lead: None, tall: 32.0 };
                self.rows(ui, &mut s, act);
                s.hits.unwrap_or_default()
            });
            let found = matches(hits.collect(), &self.prefs.find);
            if found.is_empty() {
                duck::caption(ui, p, tr("Nessuna impostazione con queste parole."));
            }
            for (n, h) in found.into_iter().enumerate() {
                let s = &sections()[h.section];
                let (r, resp) = ui.allocate_exact_size(vec2(ui.available_width(), 42.0), Sense::click());
                resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, &h.name));
                if resp.hovered() || resp.has_focus() {
                    ui.painter().rect_filled(r, duck::CONTROL, p.bg_hover);
                }
                self.badge(ui, p, h.section, Rect::from_center_size(r.left_center() + vec2(19.0, 0.0), Vec2::splat(26.0)));
                for (text, size, y, c) in [(h.name.as_str(), duck::NOTE, -8.0, p.label), (s.title, duck::NOTE, 9.0, p.label_3)] {
                    let g = duck::line(ui, text, size, c, r.width() - 47.0);
                    ui.painter().galley(r.left_center() + vec2(41.0, y - g.size().y / 2.0), g, c);
                }
                // Invio nella casella apre la prima.
                let enter = n == 0 && ui.input(|i| i.key_pressed(Key::Enter));
                if resp.on_hover_cursor(egui::CursorIcon::PointingHand).clicked() || enter {
                    open = Some((h.section, Some(h.name)));
                }
            }
        });
        if let Some((k, name)) = open {
            self.prefs.open(k);

            if k == CONNECT {
                self.grab = !duck::PHONE || self.locked();
                // Con delle modifiche in sospeso si torna al modulo com'era.
                if self.form.dirty() {
                    return;
                }
                self.form.open = name.is_some();
                match name.and_then(|n| self.profiles().into_iter().find(|q| q.name == n)) {
                    Some(q) => self.form.show(q),
                    None if self.form.p.name.is_empty() => {}
                    None => self.form.blank(),
                }
                return;
            }
            self.prefs.show = name.map(|n| (n, None));
        }
    }

    fn list(&mut self, ui: &mut Ui, p: &Palette, narrow: bool) -> Option<(usize, Option<String>)> {
        let mut open = None;
        let news = matches!(self.updater.state(), State::Ready(..) | State::Offer(_) | State::ByHand(..));
        ui.spacing_mut().item_spacing.y = 1.0;
        let plate = ui.painter().add(Shape::Noop);
        let top = ui.cursor().top();
        let mut group = "";
        for (k, s) in sections().iter().enumerate() {
            if s.group != group {
                if !group.is_empty() {
                    ui.add_space(if narrow { 8.0 } else { 14.0 });
                }
                if !narrow && !group.is_empty() {
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = 0.0;
                        ui.add_space(6.0);
                        ui.label(RichText::new(s.group.to_uppercase()).font(duck::display(duck::NOTE)).color(p.label_2));
                    });
                    ui.add_space(3.0);
                }
                group = s.group;
            }
            let on = k == self.prefs.at && !duck::PHONE;
            let label = (!narrow).then(|| {
                let reserved = if k == UPDATES && news { 63.0 } else { 47.0 };
                ui.painter().layout(s.title.into(), duck::display(if duck::PHONE { duck::BODY } else { duck::NOTE }), if on { p.accent_text } else { p.label_2 }, (ui.available_width() - reserved).max(1.0))
            });
            let height = label.as_ref().map_or(0.0, |g| g.size().y + 8.0).max(if duck::PHONE { 46.0 } else { 38.0 });
            let (r, resp) = ui.allocate_exact_size(vec2(ui.available_width(), height), Sense::click());
            resp.widget_info(|| egui::WidgetInfo::selected(egui::Role::Tab, true, on, s.title));
            if on {
                // L'evidenza è una sola, e scivola sulla sezione scelta.
                let y = top + motion::slide(ui.ctx(), ui.scope_id().with("evidenza"), r.top() - top, r.top() - top, 0.34, motion::back);
                let at = Rect::from_min_size(pos2(r.left(), y), r.size());
                ui.painter().set(plate, Shape::rect_filled(at, duck::CONTROL, p.chosen));
            } else if resp.hovered() || resp.has_focus() {
                ui.painter().rect_filled(r, duck::CONTROL, p.bg_hover);
            }
            self.badge(ui, p, k, Rect::from_center_size(r.left_center() + vec2(19.0, 0.0), Vec2::splat(26.0)));
            if let Some(label) = label {
                ui.painter().galley(r.left_center() + vec2(41.0, -label.size().y / 2.0), label, p.label);
            }
            if k == UPDATES && news {
                ui.painter().circle_filled(if narrow { r.right_top() + vec2(-6.0, 6.0) } else { r.right_center() - vec2(12.0, 0.0) }, 3.5, p.accent);
            }
            let resp = if narrow { resp.on_hover_text(s.title) } else { resp };
            if resp.on_hover_cursor(egui::CursorIcon::PointingHand).clicked() {
                open = Some((k, None));
            }
        }
        open
    }

    /// Dice se si è scelto di uscire.
    fn section(&mut self, ui: &mut Ui, p: &Palette, act: &mut Option<Do>) -> bool {
        let mut quit = false;
        let k = self.prefs.at;
        let all = sections();
        let s = &all[k];
        let column = |ui: &mut Ui, add: &mut dyn FnMut(&mut Ui)| {
            let r = ui.available_rect_before_wrap();
            let pad = duck::margin(r.width());
            ui.scope_builder(UiBuilder::new().max_rect(r.shrink2(vec2(pad, 0.0))), |ui| add(ui));
        };
        let from = motion::mark(ui);
        // Nel modulo la testata parla di ciò che si sta facendo, non della sezione.
        let head = if k == CONNECT && !self.locked() { self.form.headline() } else { None };
        let (kicker, title, about) = head.unwrap_or((s.group, s.title, s.about));
        let art = self.art(k);
        ui.add_space(14.0);
        column(ui, &mut |ui| {
            ui.horizontal(|ui| {
                if duck::PHONE {
                    quit = duck::back(ui, p);
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        let (r, _) = ui.allocate_exact_size(Vec2::splat(40.0), Sense::hover());
                        pics::art(ui, p, art, r);
                        ui.with_layout(Layout::left_to_right(Align::Center), |ui| {
                            ui.add(egui::Label::new(RichText::new(title).font(duck::display(duck::BODY))).wrap());
                        });
                    });
                    return;
                }
                let (r, _) = ui.allocate_exact_size(Vec2::splat(64.0), Sense::hover());
                pics::art(ui, p, art, r);
                ui.add_space(10.0);
                ui.vertical(|ui| {
                    // Il tasto per uscire ha il suo posto: la riga va a capo prima di finirci sotto.
                    ui.set_max_width((ui.available_width() - 112.0).max(120.0));
                    ui.spacing_mut().item_spacing.y = 3.0;
                    ui.add_space(4.0);
                    ui.label(RichText::new(kicker.to_uppercase()).size(duck::NOTE).color(p.label_3));
                    ui.label(RichText::new(title).font(duck::display(duck::BODY)));
                    duck::caption(ui, p, about);
                });
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| quit = leave(ui, p));
            });
        });
        ui.add_space(4.0);
        if k == CONNECT {
            self.connections(ui, p);
            self.motion.track(ui, Id::unique(("sezione", k)), from, Style::Rise(self.prefs.from), false);
            return quit;
        }
        if k == GROUPS {
            // Una riga trovata cercando sta fra quelle che valgono per tutti.
            if self.teams.dirty() {
                self.prefs.show = None;
            } else if self.prefs.show.is_some() {
                self.teams = Default::default();
            }
            self.teams_page(ui, p, act, &mut |app, ui, act| {
                let mut sheet = Sheet { p, section: k, hits: None, show: app.prefs.show.take(), first: true, lead: None, tall: 32.0 };
                app.rows(ui, &mut sheet, act);
                app.prefs.show = sheet.show;
            });
            self.motion.track(ui, Id::unique(("sezione", k)), from, Style::Rise(self.prefs.from), false);
            return quit;
        }
        let area = ScrollArea::vertical().id_salt(("sezione", k)).auto_shrink(false);
        area.show(ui, |ui| {
            column(ui, &mut |ui| {
                let mut sheet = Sheet { p, section: k, hits: None, show: self.prefs.show.take(), first: true, lead: None, tall: 32.0 };
                self.rows(ui, &mut sheet, act);
                self.prefs.show = sheet.show;
                ui.add_space(24.0);
            });
        });
        self.motion.track(ui, Id::unique(("sezione", k)), from, Style::Rise(self.prefs.from), false);
        quit
    }

    /// L'illustrazione di una sezione, in testa alla pagina e nell'elenco.
    fn badge(&self, ui: &Ui, p: &Palette, section: usize, r: Rect) {
        pics::art(ui, p, self.art(section), r);
    }

    /// Quale illustrazione. Il lucchetto dice come sta la cassaforte.
    fn art(&self, section: usize) -> Art {
        match section {
            LOOK => Art::Look,
            CONNECT => Art::Connections,
            GROUPS => Art::Groups,
            SHELL => Art::Shell,
            HINTS => Art::Hints,
            EDIT => Art::Edit,
            VAULT => match &self.safe {
                Safe::None => Art::VaultNew,
                Safe::Open(_) => Art::VaultOpen,
                _ => Art::Vault,
            },
            UPDATES => Art::Updates,
            PERMITS => Art::Permits,
            _ => Art::Info,
        }
    }

    fn rows(&mut self, ui: &mut Ui, s: &mut Sheet, act: &mut Option<Do>) {
        match s.section {
            LOOK => self.look_rows(ui, s),
            SHELL => self.shell_rows(ui, s, act),
            HINTS => self.hint_rows(ui, s, act),
            CONNECT => self.connect_rows(ui, s),
            EDIT => {
                self.edit_rows(ui, s, act);
                Self::key_rows(ui, s);
                let set = &mut self.set;
                s.card(ui, tr("Copia e incolla"), |ui, s| {
                    s.show(ui, &mut set.copy_on_select, tr("Selezionare copia"), tr("Il testo scelto col mouse va subito negli appunti"), Pic::Select);
                    if !duck::PHONE {
                        s.show(ui, &mut set.right_click_paste, tr("Il clic destro copia e incolla"), tr("Copia il testo selezionato; senza selezione incolla"), Pic::RightClick);
                    }
                    s.show(ui, &mut set.warn_multiline_paste, tr("Chiedi prima di incollare più righe"), tr("Ogni riga incollata viene eseguita"), Pic::Lines);
                });
            }
            GROUPS => {
                s.card(ui, tr("Apertura"), |ui, s| {
                    s.show(ui, &mut self.set.grid, tr("Apri i gruppi a griglia"), tr("Tutte le console in una finestra, con la shell comune sotto"), Pic::Grid);
                });
                self.group_rows(ui, s, act);
            }
            VAULT => self.vault_rows(ui, s, act),
            UPDATES => self.update_rows(ui, s, act),
            PERMITS => self.permit_rows(ui, s, act),
            HOME => self.home_rows(ui, s, act),
            _ => {}
        }
    }

    fn home_rows(&mut self, ui: &mut Ui, sheet: &mut Sheet, act: &mut Option<Do>) {
        let p = sheet.p;
        sheet.card(ui, "DuckTerm", |ui, sheet| {
            sheet.row(ui, &tf!("Versione {}", env!("CARGO_PKG_VERSION")), "By Zaick", |ui| {
                if duck::soft(ui, tr("Aggiornamenti")).clicked() {
                    self.prefs.open(UPDATES);
                }
            });
            sheet.row(ui, tr("Codice sorgente"), tr("Su GitHub, con licenza MIT"), |ui| {
                if duck::soft(ui, tr("Apri")).clicked() {
                    ui.ctx().open_url(egui::OpenUrl::new_tab(SOURCE));
                }
            });
        });
        sheet.card(ui, tr("Dati"), |ui, sheet| {
            let dir = store::dir().display().to_string();
            sheet.put(ui, tr("Cartella dei dati"), tr("Preferenze, cassaforte e storia stanno in questa cartella"), true, |ui| {
                if duck::soft(ui, tr("Copia")).clicked() {
                    ui.copy_text(dir.clone());
                }
                ui.add(egui::Label::new(RichText::new(&dir).monospace().color(p.label_2)).truncate());
            });
            let sure = self.prefs.reset;
            let note = if sure { tr("Tornano come appena installato. Lingua, shell, blocco della cassaforte e sessioni private restano come sono.") } else { tr("Aspetto, terminale, tastiera e conferme come appena installato. Connessioni e cassaforte non si toccano") };
            sheet.row(ui, tr("Ripristina le preferenze"), note, |ui| {
                if !sure {
                    self.prefs.reset = duck::soft(ui, tr("Ripristina…")).clicked();
                    return;
                }
                if duck::danger(ui, p, tr("Ripristina")).clicked() {
                    self.prefs.reset = false;
                    *act = Some(Do::Reset);
                }
                if duck::soft(ui, tr("Annulla")).clicked() {
                    self.prefs.reset = false;
                }
            });
        });
        #[cfg(not(handheld))]
        sheet.card(ui, "", |ui, sheet| {
            sheet.row(ui, tr("Esci da DuckTerm"), "", |ui| {
                if duck::soft(ui, tr("Esci")).clicked() {
                    *act = Some(Do::Quit);
                }
            });
        });
    }

    /// Le conferme, e gli agenti: chi può usare cosa, adesso e la prossima volta.
    fn permit_rows(&mut self, ui: &mut Ui, sheet: &mut Sheet, act: &mut Option<Do>) {
        if !cfg!(handheld) {
            sheet.card(ui, tr("Agenti AI"), |ui, sheet| {
                // Il disegno è già il suo interruttore; cercando, è una riga come le altre.
                if sheet.hits.is_some() {
                    return sheet.row(ui, tr("Safe mode degli agenti"), tr("Conferme e permessi degli agenti, tutti insieme"), |_| {});
                }
                sheet.first = false;
                if pics::safe_mode(ui, sheet.p, self.set.safe_mode).clicked() {
                    self.ease(super::SAFE_MODE, !self.set.safe_mode);
                }
            });
        }
        let set = &mut self.set;
        let (mine, theirs) = (set.warn_risky, set.warn_risky_agents);
        let mut wanted = theirs;
        sheet.card(ui, tr("Conferma i comandi rischiosi"), |ui, sheet| {
            sheet.show(ui, &mut set.warn_risky, tr("Comandi rischiosi nella shell comune"), if mine { tr("rm, reboot, reload, mkfs e simili, prima che partano su tutte le macchine") } else { tr("Spento: rm, reboot e simili partono subito su tutte le macchine") }, Pic::Risk);
            if !cfg!(handheld) {
                let note = if !set.safe_mode {
                    tr("Non vale adesso: con la safe mode spenta non si chiede niente")
                } else if theirs { tr("Ogni volta, anche se l'agente ha già accesso al gruppo") } else { tr("Spento: un agente con accesso al gruppo può cancellare o spegnere senza chiederlo") };
                sheet.show(ui, &mut wanted, tr("Comandi rischiosi degli agenti"), note, Pic::RiskAgent);
            }
        });
        if wanted != theirs {
            self.ease(super::AGENT_RISK, wanted);
        }
        if cfg!(handheld) {
            return;
        }
        self.prefs.journal.show(ui, sheet);
        let safe_mode = self.set.safe_mode;
        let open = matches!(self.safe, Safe::Open(_));
        sheet.card(ui, tr("Accesso degli agenti"), |ui, sheet| {
            let mut any = false;
            for tab in &self.tabs {
                let Page::Term(t) = &tab.page else { continue };
                let Some(a) = crate::agents::active(&t.s.shared) else { continue };
                any = true;
                let no = a.grant == crate::agents::Grant::No;
                let until = match a.left {
                    _ if no => tr("permesso negato").to_owned(),
                    Some(d) => {
                        // Il conto alla rovescia va avanti anche a mouse fermo.
                        ui.ctx().request_repaint_after(std::time::Duration::from_secs(5));
                        tf!("ancora {} min", d.as_secs().div_ceil(60))
                    }
                    None => tr("finché resta nel gruppo").to_owned(),
                };
                let mut note = format!("{} · {until}", t.group);
                if t.leads.is_some() {
                    note = format!("{} · {note}", tr("orchestratore"));
                }
                if let Some(n) = a.only.filter(|_| !no) {
                    note = format!("{note} · {}", tf!("solo le {} di quando hai detto sì", n));
                }
                if let Some(l) = a.last {
                    note = format!("{note} · {l}");
                }
                sheet.row(ui, &t.s.profile.title(), &note, |ui| {
                    if duck::soft(ui, if no { tr("Può richiederlo") } else if matches!(Self::allowed(&self.safe, safe_mode, &t.group), Reach::Full | Reach::Read) { tr("Blocca l'agente") } else { tr("Revoca") }).clicked() {
                        *act = Some(Do::Revoke(tab.id));
                    }
                });
            }
            if !any {
                sheet.row(ui, tr("Nessuno"), tr("Un agente lo chiede una volta sola, quando la sua scheda entra in un gruppo"), |_| {});
            }
        });
        let groups = self.groups();
        if open && !groups.is_empty() {
            let mut change = None;
            sheet.card(ui, tr("Cosa possono fare, gruppo per gruppo"), |ui, sheet| {
                for g in &groups {
                    let now = Self::reach(&self.safe, g);
                    sheet.row(ui, g, self.reach_note(now), |ui| {
                        let mut to = now;
                        duck::combo(("agenti", g)).width(190.0).selected_text(now.label()).show_ui(ui, |ui| {
                            for r in Reach::ALL {
                                duck::choice(ui, &mut to, *r, r.label());
                            }
                        });
                        if to != now {
                            change = Some((g.clone(), to));
                        }
                    });
                }
            });
            if let Some((g, to)) = change {
                self.set_reach(&g, to);
            }
        }
        sheet.card(ui, tr("Chiavi"), |ui, sheet| {
            let note = if open { tr("ANTHROPIC_API_KEY, OPENAI_API_KEY e le altre, solo per gli agenti aperti da DuckTerm") } else { tr("Stanno nella cassaforte: aprila per cambiarle") };
            sheet.row(ui, tr("Chiavi degli agenti"), note, |ui| {
                if ui.add_enabled_ui(open, |ui| duck::soft(ui, tr("Modifica…"))).inner.clicked() {
                    *act = Some(Do::Keys);
                }
            });
        });
    }

    fn update_rows(&mut self, ui: &mut Ui, sheet: &mut Sheet, act: &mut Option<Do>) {
        let s = self.updater.state();
        let p = sheet.p;
        let note = match &s {
            State::Idle => String::new(),
            State::Checking => tr("Controllo…").into(),
            State::Latest => tr("Hai già l'ultima").into(),
            State::Downloading(v) => tf!("Scarico la {}…", v),
            State::Installing(v) => tf!("Installo la {}…", v),
            State::Offer(v) => tf!("C'è la {}", v),
            State::Ready(v, ..) if self.updater.on_trial(*v) => tf!("La {} è pronta: riavvia per provarla", v),
            State::Ready(v, ..) => tf!("La {} è pronta: si installa quando chiudi DuckTerm", v),
            State::Installed(v) => tf!("La {} è installata: si usa riaprendo DuckTerm", v),
            State::ByHand(v, why) => tf!("C'è la {}. {}", v, why),
            State::Failed(e) => tf!("Non riuscito: {}", e),
        };
        sheet.card(ui, tr("Stato"), |ui, sheet| {
            sheet.row(ui, concat!("DuckTerm ", env!("CARGO_PKG_VERSION")), &note, |ui| match &s {
                State::Checking | State::Downloading(_) | State::Installing(_) => drop(ui.spinner()),
                State::Latest | State::Installed(_) => drop(duck::chip(ui, tr("Aggiornata"), p.green)),
                State::Ready(v, ..) | State::Offer(v) | State::ByHand(v, _) => drop(duck::chip(ui, &tf!("Nuova: {}", v), p.accent)),
                State::Failed(_) => drop(duck::chip(ui, tr("Non riuscito"), p.red)),
                State::Idle => {}
            });
            match &s {
                State::Ready(..) => sheet.row(ui, tr("Installa adesso"), tr("DuckTerm si chiude e si riapre con la versione nuova"), |ui| {
                    if duck::primary(ui, p, tr("Riavvia ora")).clicked() {
                        *act = Some(Do::Update);
                    }
                }),
                State::Offer(_) => sheet.row(ui, tr("Installa adesso"), tr("La scarica e la installa sopra a questa: i dati restano"), |ui| {
                    if duck::primary(ui, p, tr("Aggiorna")).clicked() {
                        *act = Some(Do::Update);
                    }
                }),
                State::ByHand(..) => sheet.row(ui, tr("Installa adesso"), tr("Apre la pagina con i file da scaricare"), |ui| {
                    if duck::primary(ui, p, tr("Aggiorna")).clicked() {
                        *act = Some(Do::Update);
                    }
                }),
                _ => sheet.row(ui, tr("Cerca una versione nuova"), "", |ui| {
                    let busy = matches!(s, State::Checking | State::Downloading(_) | State::Installing(_) | State::Installed(_));
                    if ui.add_enabled_ui(!busy, |ui| duck::soft(ui, tr("Controlla ora"))).inner.clicked() {
                        let ctx = ui.ctx().clone();
                        self.updater.check(&ctx);
                    }
                }),
            }
            sheet.row(ui, tr("Novità"), tr("Cosa è cambiato, versione per versione"), |ui| {
                if duck::soft(ui, tr("Leggi")).clicked() {
                    ui.ctx().open_url(egui::OpenUrl::new_tab(NEWS));
                }
            });
        });
        sheet.card(ui, tr("Automatici"), |ui, sheet| {
            // Sul telefono si cerca soltanto: a scaricare si comincia premendo.
            let (title, note) = if cfg!(handheld) { (tr("Cerca ogni giorno"), tr("Avvisa quando c'è una versione nuova")) } else { (tr("Aggiornamenti automatici"), tr("DuckTerm si tiene aggiornato da solo")) };
            sheet.check(ui, &mut self.set.update, title, note);
        });
        sheet.card(ui, tr("Come funziona"), |ui, sheet| {
            sheet.step(ui, '\u{f0c2}', tr("Cerca"), tr("Una volta al giorno chiede a GitHub se c'è una versione nuova. Non manda nient'altro"));
            sheet.step(ui, '\u{f019}', tr("Scarica e controlla"), tr("L'impronta SHA-256 del file deve essere quella pubblicata, altrimenti si butta"));
            if cfg!(target_os = "ios") {
                // La installa chi ha firmato l'app, da fuori.
            } else if cfg!(handheld) {
                sheet.step(ui, '\u{f011}', tr("Installa quando premi Aggiorna"), tr("Le sessioni aperte non si interrompono mai da sole"));
            } else {
                sheet.step(ui, '\u{f011}', tr("Installa quando chiudi"), tr("Le sessioni aperte non si interrompono mai da sole"));
            }
        });
    }

    fn look_rows(&mut self, ui: &mut Ui, sheet: &mut Sheet) {
        let s = &mut self.set;
        sheet.card(ui, tr("Lingua"), |ui, sheet| {
            // Il titolo resta anche in inglese: chi non capisce la lingua di adesso deve trovarla.
            let title = if tr("Lingua") == "Language" { "Language".to_string() } else { format!("{} · Language", tr("Lingua")) };
            sheet.row(ui, &title, tr("Menu, pagine e avvisi. Vale subito."), |ui| {
                let name = |c: &str| lang::ALL.iter().find(|l| l.0 == c).map_or(tr("Come il sistema"), |l| l.1);
                let was = s.language.clone();
                duck::combo("lingua").width(224.0).height(400.0).selected_text(name(&s.language)).show_ui(ui, |ui| {
                    duck::choice(ui, &mut s.language, String::new(), tr("Come il sistema"));
                    for (code, l) in lang::ALL {
                        duck::choice(ui, &mut s.language, code.into(), l);
                    }
                });
                if s.language != was {
                    lang::set(&s.language);
                }
            });
        });
        sheet.card(ui, tr("Tema"), |ui, sheet| {
            let p = sheet.p;
            sheet.put(ui, tr("Colori"), tr("Con «Come il sistema» DuckTerm cambia insieme al sistema, anche a finestra aperta."), true, |ui| {
                ui.spacing_mut().item_spacing = vec2(14.0, 10.0);
                for (t, l) in [(ThemeChoice::System, tr("Come il sistema")), (ThemeChoice::Light, tr("Chiaro")), (ThemeChoice::Dark, tr("Scuro"))] {
                    if picture(ui, p, t, l, s.theme == t) {
                        s.theme = t;
                    }
                }
            });
            let colors = [tr("Arancione (predefinito)"), tr("Rosso"), tr("Giallo"), tr("Verde"), tr("Turchese"),
                tr("Azzurro"), tr("Blu"), tr("Viola"), tr("Rosa")];
            let selected = duck::accent_id(s.accent);
            sheet.put(ui, tr("Colore principale"), colors[usize::from(selected)], true, |ui| {
                ui.spacing_mut().item_spacing = vec2(6.0, 6.0);
                for (i, label) in colors.into_iter().enumerate() {
                    let id = i as u8;
                    let (r, resp) = ui.allocate_exact_size(Vec2::splat(if duck::PHONE { 40.0 } else { 32.0 }), Sense::click());
                    let on = selected == id;
                    resp.widget_info(|| egui::WidgetInfo::selected(egui::Role::RadioButton, true, on, label));
                    let c = r.center();
                    let color = duck::palette_for(ui.visuals().dark_mode, id).accent;
                    ui.painter().circle_filled(c, 11.5, color);
                    if on || resp.has_focus() || resp.hovered() {
                        ui.painter().circle_stroke(c, 14.5, Stroke::new(1.5_f32, if on { color } else { p.label_2 }));
                    }
                    if on {
                        ui.painter().line(vec![c + vec2(-5.0, 0.0), c + vec2(-1.5, 3.5), c + vec2(5.0, -4.0)], Stroke::new(2.0_f32, p.on_accent));
                    }
                    if resp.on_hover_text(label).on_hover_cursor(egui::CursorIcon::PointingHand).clicked() {
                        s.accent = id;
                    }
                }
            });
            if !duck::PHONE {
                sheet.tall = pics::SIZE.y;
                sheet.row(ui, tr("Trasparenza della finestra"), tr("Lascia intravedere quello che c'è dietro. Il testo resta pieno."), |ui| {
                    // Nella finestra stretta la riga va da sinistra a destra: il segno resta dopo il numero.
                    let back = ui.layout().prefer_right_to_left();
                    if back {
                        duck::caption(ui, p, "%");
                    }
                    let mut moved = ui.add(DragValue::new(&mut s.transparency).range(0..=duck::CLEAREST)).changed();
                    if !back {
                        duck::caption(ui, p, "%");
                    }
                    ui.scope(|ui| {
                        ui.spacing_mut().slider_width = 150.0;
                        // Sul fondo del riquadro la barra di egui non si distinguerebbe.
                        let v = ui.visuals_mut();
                        v.selection.bg_fill = p.accent;
                        for w in [&mut v.widgets.inactive, &mut v.widgets.hovered, &mut v.widgets.active] {
                            w.bg_fill = p.label_3;
                            w.fg_stroke = Stroke::new(2.0_f32, p.label);
                        }
                        ui.spacing_mut().slider_rail_height = 5.0;
                        moved |= ui.add(egui::Slider::new(&mut s.transparency, 0..=duck::CLEAREST).show_value(false).trailing_fill(true)).changed();
                    });
                    if moved {
                        duck::set_glass(s.transparency);
                        frame::glass(ui.ctx());
                    }
                    pics::pic(ui, p, Pic::Glass);
                });
            }
        });
        sheet.card(ui, tr("Terminale"), |ui, sheet| {
            if sheet.hits.is_none() {
                Frame::new().inner_margin(Margin { left: 16, right: 16, top: 16, bottom: 16 }).show(ui, |ui| sample(ui, sheet.p, &schemes::pick(&s.scheme, ui.visuals().dark_mode), s.font_size, s.tint));
            }
            sheet.row(ui, tr("Colori del terminale"), tr("Quello di Duck segue il tema"), |ui| {
                let auto = tr("Duck, segue il tema");
                // Il nome salvato è quello italiano: a cambiare è solo come si legge.
                let shown = |n: &str| match n {
                    "Duck scuro" => tr("Duck scuro").to_string(),
                    "Duck chiaro" => tr("Duck chiaro").to_string(),
                    _ => n.to_string(),
                };
                let now = if s.scheme.is_empty() { auto.to_string() } else { shown(&s.scheme) };
                duck::combo("schema").width(224.0).height(400.0).selected_text(now).show_ui(ui, |ui| {
                    duck::choice(ui, &mut s.scheme, String::new(), auto);
                    for x in schemes::all() {
                        ui.horizontal(|ui| {
                            swatch(ui, x);
                            duck::choice(ui, &mut s.scheme, x.name.clone(), shown(&x.name));
                        });
                    }
                });
                swatch(ui, &schemes::pick(&s.scheme, ui.visuals().dark_mode));
            });
            sheet.row(ui, tr("Dimensione del carattere"), tr("Nella griglia di un gruppo si stringe da sola"), |ui| {
                // Da destra a sinistra: il + è l'ultimo.
                let step = |text: &str| egui::Button::new(text).min_size(Vec2::splat(ui_step()));
                if ui.add(step("+")).clicked() {
                    s.font_size = (s.font_size + 1.0).min(40.0);
                }
                ui.add(DragValue::new(&mut s.font_size).range(7.0..=40.0).speed(0.1).max_decimals(1));
                if ui.add(step("−")).clicked() {
                    s.font_size = (s.font_size - 1.0).max(7.0);
                }
            });
            sheet.show(ui, &mut s.tint, tr("Colora il testo"), tr("Indirizzi IP e MAC, interfacce, percorsi, esiti ed errori"), Pic::Tint);
        });
        sheet.card(ui, tr("Suoni"), |ui, sheet| {
            sheet.show(ui, &mut s.sounds, tr("Gocce d'acqua"), tr("Una goccia d'acqua quando si apre una scheda e quando ci si collega"), Pic::Drop);
        });
    }

    fn shell_rows(&mut self, ui: &mut Ui, sheet: &mut Sheet, act: &mut Option<Do>) {
        let s = &mut self.set;
        sheet.card(ui, tr("Shell locale"), |ui, sheet| {
            let shells = local::shells();
            if shells.len() > 1 {
                sheet.row(ui, tr("Quale shell"), tr("Vale per le prossime che si aprono"), |ui| {
                    let auto = tf!("La più veloce ({})", shells[0].0);
                    let now = shells.iter().find(|x| x.1 == s.shell).map_or_else(|| auto.clone(), |x| x.0.clone());
                    duck::combo("shell").width(220.0).selected_text(now).show_ui(ui, |ui| {
                        duck::choice(ui, &mut s.shell, String::new(), auto);
                        for (name, command) in shells {
                            duck::choice(ui, &mut s.shell, command.clone(), name);
                        }
                    });
                });
            }
            sheet.show(ui, &mut s.dress, tr("Prompt e file con le icone"), tr("Nelle shell locali, dalla prossima che si apre. I tuoi file di configurazione restano come sono"), Pic::Prompt);
        });
        let sheet_p = sheet.p;
        sheet.card(ui, tr("Collegamento"), |ui, sheet| {
            sheet.show(ui, &mut s.revive, tr("Ricollega ciò che cade"), tr("Da solo, sempre più di rado. Mai dopo un accesso rifiutato"), Pic::Revive);
            sheet.check(ui, &mut s.clear, tr("Pulisci lo schermo dopo l'accesso"), tr("Su ogni connessione. Si può scegliere anche solo per una, o per un gruppo"));
        });
        sheet.card(ui, tr("Cosa si ricorda"), |ui, sheet| {
            sheet.show(ui, &mut s.reopen, tr("Riapri le schede di prima"), tr("All'avvio, ricollegate e disposte com'erano"), Pic::Tabs);
            let had = s.recall;
            sheet.show(ui, &mut s.recall, tr("Ricorda il testo delle console"), tr("Riaprendo una connessione si rilegge ciò che c'era, fino a clear"), Pic::Recall);
            if had && !s.recall {
                *act = Some(Do::Blank);
            }
            sheet.tall = pics::SIZE.y;
            sheet.row(ui, tr("Righe di storico"), tr("Quante righe si possono scorrere all'indietro, nelle prossime sessioni"), |ui| {
                ui.add(DragValue::new(&mut s.scrollback).range(0..=200_000).speed(100));
                ui.add_space(8.0);
                pics::pic(ui, sheet_p, Pic::Scroll);
            });
            sheet.show(ui, &mut s.private_new, tr("Le nuove sessioni sono private"), tr("Testo, cronologia e registrazione restano fuori. La shell può conservare la propria cronologia"), Pic::Private);
        });
    }

    fn hint_rows(&mut self, ui: &mut Ui, sheet: &mut Sheet, act: &mut Option<Do>) {
        let empty = self.hist.is_empty();
        let s = &mut self.set;
        sheet.card(ui, "", |ui, sheet| {
            let p = sheet.p;
            sheet.show(ui, &mut s.suggest, tr("Suggerisci i comandi già usati"), tr("In grigio, mentre scrivi"), Pic::Ghost);
            sheet.row(ui, tr("Accettare un suggerimento"), if duck::PHONE { tr("Un tocco sul testo grigio") } else { tr("Freccia destra, Fine o un clic sul testo grigio") }, |ui| {
                if !duck::PHONE {
                    pics::keys(ui, p, tr("Fine"));
                    pics::keys(ui, p, "→");
                }
            });
        });
        let p = sheet.p;
        sheet.card(ui, tr("Fonti dei suggerimenti"), |ui, sheet| {
            sheet.put(ui, tr("Da dove vengono"), tr("Solo la stessa macchina, il suo gruppo, o tutto ciò che hai scritto"), true, |ui| self.sources(ui, p));
            let mut local = self.hist.sources.local;
            sheet.check(ui, &mut local, tr("Cronologia delle shell locali"), tr("Legge anche ciò che bash, zsh e fish ricordano per conto loro"));
            if local != self.hist.sources.local {
                self.shell_source(local);
            }
        });
        sheet.card(ui, tr("Storia dei comandi"), |ui, sheet| {
            let p = sheet.p;
            sheet.row(ui, tr("Non ricordare un comando"), tr("Fallo cominciare con uno spazio"), |ui| {
                if !duck::PHONE {
                    pics::keys(ui, p, tr("Spazio"));
                }
            });
            sheet.row(ui, tr("Comandi ricordati"), tr("Cifrati nella cassaforte; a cassaforte chiusa non si scrivono"), |ui| {
                if ui.add_enabled_ui(!empty, |ui| duck::soft(ui, tr("Dimentica tutti"))).inner.clicked() {
                    *act = Some(Do::Forget);
                }
            });
        });
    }

    /// Le connessioni si aggiungono solo qui, e solo a cassaforte aperta.
    fn connections(&mut self, ui: &mut Ui, p: &Palette) {
        let grab = std::mem::take(&mut self.grab) && self.dialog.is_none();
        self.zones.groups.clear();
        if self.locked() {
            ui.add_space(duck::grid(ui.available_height() * 0.12));
            return self.lock_face(ui, p, grab);
        }
        let ctx = ui.ctx().clone();
        let all = self.profiles();
        let mut look = form::Look {
            p,
            default_shell: &self.set.shell,
            profiles: &all,
            icons: self.groups().into_iter().map(|g| (g.clone(), self.group_icon(&g))).collect(),
            teams: if let Safe::Open(v) = &self.safe { v.data.teams.clone() } else { Default::default() },
            safe: &self.safe,
            unlock_error: &self.unlock_error,
            folded: if let Safe::Open(v) = &self.safe { v.data.folded.clone() } else { Default::default() },
            probes: &self.probes,
            zones: &mut self.zones.groups,
        };
        match form::show(ui, &mut self.form, &mut look, grab) {
            Some(Want::Open(q)) => self.act(&ctx, Deed::Open(q)),
            Some(Want::Save(q)) => {
                let (q, was) = self.own_name(q);
                self.save_profile(q, was);
            }
            Some(Want::Delete(n)) => self.dialog = Some(Dialog::Delete(n)),
            Some(Want::OpenGroup(g)) => self.act(&ctx, Deed::Gather(g)),
            Some(Want::Icon) => self.dialog = Some(Dialog::Icon { of: Whose::Form, filter: String::new(), focus: true }),
            Some(Want::GroupIcon(g)) => self.dialog = Some(Dialog::Icon { of: Whose::Group(g), filter: String::new(), focus: true }),
            // Un gruppo si ricorda nella cassaforte: se manca, prima quella.
            Some(Want::NewGroup) if matches!(self.safe, Safe::None) => self.dialog = Some(Dialog::Create { a: String::new(), b: String::new(), then: None, focus: true }),
            Some(Want::NewGroup) => {
                self.prefs.open(GROUPS);
                if !self.teams.dirty() { self.teams.begin(true); }
            }
            Some(Want::Drag(n)) => self.start_drag(Thing::Saved(n), None, p, &ctx),
            Some(Want::Test(q, key)) => {
                // Se c'è da guardare un'impronta la si vede accanto ai suoi dati.
                if !key.is_empty() && self.form.p != q {
                    self.form.show(q.clone());
                }
                self.test(&ctx, &q, key, true);
            }
            Some(Want::Trust(key, yes)) => {
                if let Some(x) = self.probes.get_mut(&key) {
                    x.answer(yes);
                }
            }
            Some(Want::TestAll) => {
                self.probes.retain(|_, x| x.running());
                self.queue = all.into_iter().filter(|q| !q.off && q.kind != Kind::Local && !self.probes.contains_key(&q.name)).collect();
            }
            Some(Want::Switch(n)) => {
                self.amend(|v| v.profiles.iter_mut().filter(|q| q.name == n).for_each(|q| q.off = !q.off));
                // Il modulo che la mostra non deve riaccenderla salvando.
                if self.form.from.as_ref() == Some(&n) {
                    self.form.p.off = self.profiles().iter().any(|q| q.name == n && q.off);
                }
            }
            Some(Want::Fold(g)) => self.amend(|v| {
                if !v.folded.remove(&g) {
                    v.folded.insert(g);
                }
            }),
            Some(Want::Star(it)) => self.amend(|v| v.star(it)),
            None => {}
        }
    }

    /// Per la ricerca: la pagina vera è un modulo, non righe.
    fn connect_rows(&mut self, ui: &mut Ui, sheet: &mut Sheet) {
        sheet.row(ui, tr("Nuova connessione"), tr("SSH, Telnet, seriale o TCP"), |_| {});
        for q in self.profiles() {
            sheet.row(ui, &q.name, &format!("{} · {}", q.kind.label(), q.endpoint()), |_| {});
        }
    }

    fn group_rows(&mut self, ui: &mut Ui, sheet: &mut Sheet, act: &mut Option<Do>) {
        sheet.card(ui, tr("Sessioni aperte"), |ui, sheet| {
            sheet.row(ui, tr("Shell comune su tutte le sessioni aperte"), "", |ui| {
                if duck::soft(ui, tr("Apri")).clicked() {
                    *act = Some(Do::Tab(Deed::Common(String::new())));
                }
            });
            if let Some(Tab { id, page: Page::Term(t), .. }) = self.tabs.get(self.active) {
                sheet.row(ui, tr("Metti questa sessione in un gruppo…"), &t.s.profile.title(), |ui| {
                    if duck::soft(ui, tr("Scegli…")).clicked() {
                        *act = Some(Do::Gather(*id));
                    }
                });
            }
        });
    }

    /// Sulla sessione che sta sotto alle impostazioni.
    fn edit_rows(&mut self, ui: &mut Ui, sheet: &mut Sheet, act: &mut Option<Do>) {
        let here = if let Some(Tab { id, page: Page::Term(t), .. }) = self.tabs.get(self.active) { Some((*id, t.s.profile.title())) } else { None };
        let p = sheet.p;
        let title = here.as_ref().map_or_else(|| tr("Nel terminale").to_string(), |h| h.1.clone());
        sheet.card(ui, &title, |ui, sheet| {
            for (e, name, keys) in Edit::list() {
                let drawn = !duck::PHONE && !keys.is_empty();
                // Senza una sessione restano solo i tasti da imparare.
                if here.is_none() && !drawn {
                    continue;
                }
                let hint = if sheet.hits.is_some() { keys.as_str() } else { "" };
                sheet.row(ui, name, hint, |ui| {
                    if let Some((id, _)) = &here
                        && duck::soft(ui, tr("Esegui")).clicked()
                    {
                        *act = Some(Do::Tab(Deed::Edit(*id, e)));
                    }
                    if drawn {
                        if here.is_some() {
                            ui.add_space(8.0);
                        }
                        pics::keys(ui, p, &keys);
                    }
                });
            }
        });
    }

    /// I tasti che valgono ovunque: non si cambiano, ma vanno trovati.
    fn key_rows(ui: &mut Ui, sheet: &mut Sheet) {
        if duck::PHONE {
            return;
        }
        let p = sheet.p;
        let cmd = if cfg!(target_os = "macos") { "⌘" } else { tr("Ctrl+Maiusc+") };
        let zoom = if cfg!(target_os = "macos") { "⌘" } else { "Ctrl+" };
        sheet.card(ui, tr("Schede e finestra"), |ui, sheet| {
            for (name, keys) in [
                (tr("Nuova scheda"), format!("{cmd}T")),
                (tr("Chiudi la scheda o le impostazioni"), format!("{cmd}W")),
                (tr("Pagina delle connessioni"), format!("{cmd}N")),
                (tr("Dividi il riquadro"), format!("{cmd}D")),
                (tr("Riquadro successivo"), format!("{cmd}O")),
                (tr("File"), format!("{cmd}E")),
                (tr("Impostazioni"), format!("{zoom},")),
                (tr("Scheda successiva"), "Ctrl+Tab".into()),
                (tr("Scheda precedente"), format!("{}Tab", tr("Ctrl+Maiusc+"))),
                (tr("Carattere più grande"), format!("{zoom}+")),
                (tr("Carattere più piccolo"), format!("{zoom}-")),
                (tr("Carattere normale"), format!("{zoom}0")),
            ] {
                let hint = if sheet.hits.is_some() { keys.as_str() } else { "" };
                sheet.row(ui, name, hint, |ui| pics::keys(ui, p, &keys));
            }
        });
    }

    /// Quando la cassaforte si richiude da sola.
    fn when_locked(ui: &mut Ui, sheet: &mut Sheet, set: &mut crate::model::Settings, act: &mut Option<Do>) {
        let now = (set.stay, set.lock_after);
        let more = match now {
            (Stay::No, 0) => tr("Finché DuckTerm è aperto la cassaforte resta aperta."),
            (Stay::No, _) => tr("Dopo un po' che non tocchi DuckTerm. Le sessioni aperte restano collegate."),
            _ => tr("La chiave resta custodita dal sistema: chi usa il tuo account su questo computer apre la cassaforte."),
        };
        let mut to = now;
        sheet.row(ui, tr("Si chiude da sola"), more, |ui| {
            let name = |how: (Stay, u32)| match how {
                (Stay::Always, _) => tr("Mai").to_string(),
                (Stay::Boot, _) => tr("Al riavvio del computer").into(),
                (Stay::No, 0) => tr("Alla chiusura di DuckTerm").into(),
                (Stay::No, m) => tf!("Dopo {} minuti", m),
            };
            duck::combo("riposo").width(210.0).height(320.0).selected_text(name(now)).show_ui(ui, |ui| {
                let all = [(Stay::No, 0), (Stay::Boot, 0)].into_iter().chain([5, 15, 30, 60].map(|m| (Stay::No, m))).chain([(Stay::Always, 0)]);
                for how in all.filter(|h| stay::can(h.0)) {
                    duck::choice(ui, &mut to, how, name(how));
                }
            });
        });
        if to != now {
            (set.stay, set.lock_after) = to;
            *act = Some(Do::Stay);
        }
    }

    fn vault_rows(&mut self, ui: &mut Ui, sheet: &mut Sheet, act: &mut Option<Do>) {
        let p = sheet.p;
        match &self.safe {
            Safe::None => sheet.card(ui, tr("Stato"), |ui, sheet| {
                sheet.row(ui, tr("Non c'è ancora"), tr("Serve per salvare le connessioni, cifrate con una password"), |ui| {
                    if duck::primary(ui, p, tr("Crea")).clicked() {
                        *act = Some(Do::Create);
                    }
                });
            }),
            Safe::Working(_) => sheet.card(ui, tr("Stato"), |ui, sheet| sheet.row(ui, tr("Un momento…"), "", |ui| drop(ui.spinner()))),
            Safe::Locked => {
                sheet.card(ui, tr("Stato"), |ui, sheet| {
                sheet.state(ui, tr("Cifrata e chiusa"), tr("Per usare le connessioni salvate serve la password."), tr("Chiusa"), p.accent);
                let error = self.unlock_error.clone().unwrap_or_default();
                sheet.row(ui, tr("Password"), &error, |ui| {
                    let go = duck::primary(ui, p, tr("Sblocca")).clicked();
                    let r = duck::secret(ui, duck::field(&mut self.unlock).hint_text(tr("Password")).desired_width(180.0));
                    if (go || (r.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter)))) && !self.unlock.is_empty() {
                        *act = Some(Do::Unlock);
                    }
                });
                });
                // Si sceglie anche da chiusa: vale dal prossimo sblocco.
                sheet.card(ui, tr("Blocco"), |ui, sheet| Self::when_locked(ui, sheet, &mut self.set, act));
            }
            Safe::Open(v) => {
                let n = v.data.profiles.len();
                sheet.card(ui, tr("Stato"), |ui, sheet| {
                    sheet.state(ui, tr("Sul disco"), tr("vault.duck, cifrata con ML-KEM-1024 e X25519; la password passa da Argon2id."), tr("Cifrata"), p.green);
                    sheet.state(ui, tr("In memoria"), tr("Si legge finché non la chiudi; poi serve di nuovo la password."), tr("Aperta"), p.accent);
                    sheet.row(ui, tr("Connessioni salvate"), "", |ui| drop(ui.label(RichText::new(n.to_string()).monospace().color(p.label_2))));
                });
                sheet.card(ui, tr("Blocco"), |ui, sheet| {
                    Self::when_locked(ui, sheet, &mut self.set, act);
                    sheet.put(ui, tr("Chiudi la cassaforte"), tr("L'elenco si chiude e per riaprirlo serve la password. Le sessioni aperte restano collegate."), true, |ui| {
                        if duck::primary(ui, p, tr("Chiudi ora")).clicked() {
                            *act = Some(Do::Lock);
                        }
                        if duck::soft(ui, tr("Cambia password…")).clicked() {
                            *act = Some(Do::Change);
                        }
                    });
                });
                #[cfg(not(handheld))]
                sheet.card(ui, tr("Da altri programmi"), |ui, sheet| {
                    sheet.row(ui, tr("Importa da altri programmi"), tr("Le connessioni di OpenSSH, PuTTY e Tabby che non ci sono già"), |ui| {
                        if duck::soft(ui, tr("Importa")).clicked() {
                            *act = Some(Do::Import);
                        }
                    });
                });
            }
        }
        if !matches!(self.safe, Safe::Locked | Safe::Working(_)) {
            let open = matches!(self.safe, Safe::Open(_));
            sheet.card(ui, tr("Tutta la configurazione, in un file"), |ui, sheet| {
                if open {
                    sheet.row(ui, tr("Esporta"), tr("Connessioni, gruppi, password, chiavi e preferenze, cifrate con la password della cassaforte"), |ui| {
                        if duck::soft(ui, tr("Esporta…")).clicked() {
                            *act = Some(Do::Export);
                        }
                    });
                }
                sheet.row(ui, tr("Importa"), tr("Da un file .duckterm, con la password della cassaforte da cui viene"), |ui| {
                    if duck::soft(ui, tr("Importa…")).clicked() {
                        *act = Some(Do::Unpack);
                    }
                });
            });
        }
        sheet.notice(ui, tr("Cosa protegge"), '\u{f00c}', p.green, tr("Connessioni, password, chiavi, storico dei comandi e testo delle console. Chi copia solo vault.duck non lo apre, nemmeno con un computer quantistico."));
        sheet.notice(ui, tr("Cosa non protegge"), '\u{f071}', p.red, tr("La cassaforte aperta: chi usa il computer la legge. Quello che copi negli appunti e i registri delle sessioni, che sono testo in chiaro. Un malware nel tuo account. Se perdi la password non c'è recupero."));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn search_ignores_accents_and_prefers_names() {
        let h = |section, name: &str, note: &str| Hit { section, name: name.into(), note: note.into() };
        let all = || vec![h(SHELL, "Righe", "quante velocità"), h(LOOK, "Più velocità", ""), h(EDIT, "Altro", "")];
        let names = |w: &str| matches(all(), w).into_iter().map(|h| h.name).collect::<Vec<_>>();
        assert_eq!(names("VELOCITA"), ["Più velocità", "Righe"]);
        assert_eq!(names("velocita quante"), ["Righe"]);
        assert!(names("niente").is_empty() && names("ighe").is_empty());
        let all = vec![h(LOOK, "Dimensione del carattere", ""), h(EDIT, "Sistema", "")];
        assert_eq!(matches(all, "font").len(), 1);
        assert!(!starts("sistema", "tema") && starts("la cassaforte", "password"));
    }
}
