//! La finestra di connessione: a sinistra le sessioni salvate, a destra l'essenziale, e il
//! resto dietro «Altre opzioni». È la finestra di PuTTY, senza l'albero.

use crate::lang::tr;
use crate::tf;
use eframe::egui::{self, Align, CentralPanel, ComboBox, DragValue, Frame, Key, Layout, Margin, Panel, RichText, ScrollArea, Sense, TextEdit, Ui, vec2};

use crate::app::{Safe, Want};
use crate::duck::{self, Palette};
use crate::glyphs;
use crate::motion;
use crate::probe::{Probe, Verdict};
use crate::model::{Auth, Forward, ForwardKind, Kind, Profile, Step};

pub struct Form {
    pub p: Profile,
    filter: String,
    more: bool,
    /// Aprendola, tenerla nella cassaforte con le sue credenziali.
    keep: bool,
    ports: Option<Vec<(String, String)>>,
    error: Option<&'static str>,
    /// La connessione da cui si è copiata questa, finché non la si salva.
    copied: Option<String>,
    /// I dati dell'ultima prova del modulo: cambiati quelli, l'esito non vale più.
    tried: Option<Profile>,
    /// La connessione salvata che si sta modificando.
    pub from: Option<String>,
    focus: bool,
    /// Sul telefono, dove il modulo e l'elenco sono due pagine: si vede il modulo.
    pub open: bool,
}

/// Un nome libero per la copia: «web1 (copia)», poi «web1 (copia 2)».
fn copy_name(name: &str, taken: &[Profile]) -> String {
    let base = name.rsplit_once(tr(" (copia")).filter(|x| x.1.ends_with(')')).map_or(name, |x| x.0);
    let nth = |n: usize| if n == 1 { tf!("{} (copia)", base) } else { tf!("{} (copia {})", base, n) };
    (1..).map(nth).find(|n| taken.iter().all(|q| q.name != *n)).unwrap_or_default()
}

impl Form {
    pub fn new(p: Profile) -> Self {
        Form { p, filter: String::new(), more: false, keep: false, ports: None, error: None, copied: None, tried: None, from: None, focus: false, open: false }
    }

    /// Una connessione già fatta come modello: stessi campi, nome nuovo.
    fn copy(&mut self, q: &Profile, all: &[Profile]) {
        self.p = Profile { name: copy_name(&q.name, all), ..q.clone() };
        self.copied = Some(q.name.clone());
        self.from = None;
        self.error = None;
        self.open = true;
    }

    /// Il modulo vuoto, senza perdere il filtro dell'elenco.
    pub fn blank(&mut self) {
        let filter = std::mem::take(&mut self.filter);
        *self = Form { filter, focus: true, open: true, ..Form::new(Profile::default()) };
    }

    /// Mostra una connessione salvata.
    pub fn show(&mut self, q: Profile) {
        self.from = Some(q.name.clone());
        self.p = q;
        self.error = None;
        self.copied = None;
        self.open = true;
    }

    /// Vero se i dati bastano per collegarsi; se no, dice cosa manca.
    fn ready(&mut self) -> bool {
        if matches!(self.p.kind, Kind::Ssh | Kind::Telnet | Kind::Raw) {
            self.p.split_host();
        }
        self.error = self.p.problem();
        self.error.is_none()
    }

    fn try_open(&mut self) -> Option<Want> {
        if !self.ready() {
            return None;
        }
        if self.keep {
            self.p.name = self.p.title();
            return Some(Want::SaveOpen(self.p.clone()));
        }
        Some(Want::Open(self.p.clone()))
    }
}

/// Un gruppo dell'elenco e una sua riga: lasciarci sopra una connessione la mette lì.
pub type GroupZone = (String, egui::Rect);

/// Quello che la finestra di connessione può leggere dell'applicazione.
pub struct Look<'a> {
    pub p: &'a Palette,
    pub profiles: &'a [Profile],
    /// Le icone scelte per i gruppi.
    pub icons: std::collections::BTreeMap<String, String>,
    pub safe: &'a Safe,
    pub unlock_error: &'a Option<String>,
    /// I gruppi chiusi nell'elenco.
    pub folded: std::collections::BTreeSet<String>,
    /// Com'è andata l'ultima prova, per nome; quella del modulo non salvato ha il nome vuoto.
    pub probes: &'a std::collections::HashMap<String, Probe>,
    pub zones: &'a mut Vec<GroupZone>,
}

pub fn show(ui: &mut Ui, f: &mut Form, k: &mut Look, grab: bool) -> Option<Want> {
    let mut want = None;
    let wide = ui.available_width() >= 700.0;
    // Sul telefono l'elenco e il modulo sono due pagine.
    if duck::PHONE && !wide && !f.open {
        let frame = Frame::new().fill(k.p.bg_content).inner_margin(Margin::symmetric(14, 8));
        Panel::bottom(egui::Id::unique("nuova")).frame(frame).show_separator_line(false).show(ui, |ui| add(ui, f, k.p));
        CentralPanel::default().frame(frame).show(ui, |ui| want = saved(ui, f, k, true));
        return want;
    }
    if wide {
        let frame = Frame::new().fill(k.p.bg_sidebar).inner_margin(Margin::same(12));
        Panel::left(egui::Id::unique("salvate")).default_size(236.0).size_range(170.0..=420.0).resizable(true).frame(frame).show(ui, |ui| {
            ui.set_min_width(ui.available_width());
            Panel::bottom(egui::Id::unique("nuova")).frame(Frame::new().inner_margin(Margin { top: 8, ..Margin::ZERO })).show_separator_line(false).show(ui, |ui| add(ui, f, k.p));
            want = saved(ui, f, k, true);
        });
    }
    CentralPanel::default().frame(Frame::new().fill(k.p.bg_content)).show(ui, |ui| {
        ScrollArea::vertical().auto_shrink(false).show(ui, |ui| {
            Frame::new().inner_margin(Margin::symmetric(if wide { 28 } else { 14 }, 18)).show(ui, |ui| {
                ui.set_max_width(ui.available_width().min(560.0));
                let w = fields(ui, f, k, grab);
                want = want.take().or(w);
                if !wide && !duck::PHONE {
                    ui.add_space(18.0);
                    let w = saved(ui, f, k, false);
                    want = want.take().or(w);
                    ui.add_space(8.0);
                    add(ui, f, k.p);
                }
            });
        });
    });
    want
}

/// Il `+` in fondo all'elenco: un modulo nuovo, da capo.
fn add(ui: &mut Ui, f: &mut Form, p: &Palette) {
    let (r, resp) = ui.allocate_exact_size(vec2(ui.available_width(), duck::HEIGHT + 2.0), Sense::click());
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, tr("Modulo nuovo")));
    let c = if resp.hovered() { p.accent } else { p.border };
    ui.painter().rect(r, duck::CONTROL, if resp.hovered() { p.accent_soft } else { egui::Color32::TRANSPARENT }, egui::Stroke::new(1.0_f32, c), egui::StrokeKind::Inside);
    let s = egui::Stroke::new(1.8_f32, p.accent);
    ui.painter().line_segment([r.center() - vec2(5.5, 0.0), r.center() + vec2(5.5, 0.0)], s);
    ui.painter().line_segment([r.center() - vec2(0.0, 5.5), r.center() + vec2(0.0, 5.5)], s);
    if resp.on_hover_text(tr("Una connessione nuova, dal modulo vuoto")).on_hover_cursor(egui::CursorIcon::PointingHand).clicked() {
        f.blank();
    }
}

fn tone(p: &Palette, v: Verdict) -> egui::Color32 {
    match v {
        Verdict::Good => p.green,
        Verdict::Asks => p.accent,
        Verdict::Bad => p.red,
    }
}

/// `own`: con una barra di scorrimento sua; dentro a una pagina che scorre già se ne vedrebbe un pezzetto.
fn saved(ui: &mut Ui, f: &mut Form, k: &mut Look, own: bool) -> Option<Want> {
    let p = k.p;
    let mut want = None;
    let real = |q: &&Profile| !q.off && q.kind != Kind::Local;
    let count = k.profiles.iter().filter(real).count();
    ui.horizontal(|ui| {
        ui.set_min_height(22.0);
        duck::caption(ui, p, tr("Connessioni salvate"));
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            if count > 1 && duck::small(ui, tr("Prova tutte")).on_hover_text(tr("Si collega a ognuna, guarda se risponde e chiude. Non esegue nulla")).clicked() {
                want = Some(Want::TestAll);
            }
        });
    });
    if !matches!(k.safe, Safe::Open(_)) {
        duck::caption(ui, p, tr("Ancora nessuna. Compila i campi e premi Salva: la cassaforte cifrata si crea al primo salvataggio."));
        if let Some(e) = k.unlock_error {
            ui.label(RichText::new(e).size(11.0).color(p.red));
        }
        return None;
    }
    if k.profiles.is_empty() {
        duck::caption(ui, p, tr("La cassaforte è vuota."));
        return None;
    }
    if k.profiles.len() > 6 {
        ui.add(TextEdit::singleline(&mut f.filter).hint_text(tr("Filtra")).desired_width(f32::INFINITY));
    }
    let needle = f.filter.to_lowercase();
    let mut list: Vec<&Profile> = k.profiles.iter().filter(|q| format!("{} {} {}", q.name, q.host, q.group).to_lowercase().contains(&needle)).collect();
    list.sort_by_key(|q| (q.group.is_empty(), q.group.to_lowercase(), q.group.clone()));
    let named = list.iter().any(|q| !q.group.is_empty());
    // La barra ha una corsia sua: sopra alle righe coprirebbe testo e interruttori.
    let bar = &mut ui.spacing_mut().scroll;
    bar.floating_allocated_width = bar.bar_width + 4.0;
    ScrollArea::vertical().id_salt("elenco").scroll([false, own]).auto_shrink([false, true]).show(ui, |ui| {
        ui.spacing_mut().item_spacing.y = 2.0;
        for part in list.chunk_by(|a, b| a.group == b.group) {
            let group = part[0].group.as_str();
            // Cercando si vede tutto quello che si trova, anche nei gruppi chiusi.
            let open = !k.folded.contains(group) || !needle.is_empty();
            let turn = if named { head(ui, k, group, part.len(), open, &mut want) } else { 1.0 };
            duck::reveal(ui, ui.scope_id().with(("dentro", group)), turn, |ui| {
                for q in part {
                    let w = entry(ui, f, k, q);
                    want = w.or(want.take());
                }
            });
        }
    });
    want
}

/// La riga di un gruppo: un clic lo apre o lo chiude. Torna quanto è aperto adesso.
fn head(ui: &mut Ui, k: &mut Look, group: &str, count: usize, open: bool, want: &mut Option<Want>) -> f32 {
    let p = k.p;
    let id = ui.scope_id().with(("gruppo", group));
    let (r, resp) = ui.allocate_exact_size(vec2(ui.available_width(), duck::HEIGHT - 2.0), Sense::click());
    let name = if group.is_empty() { tr("Senza gruppo") } else { group };
    resp.widget_info(|| egui::WidgetInfo::selected(egui::Role::Button, true, open, name));
    if resp.hovered() || resp.has_focus() {
        ui.painter().rect_filled(r, duck::ROW, p.bg_hover);
    }
    let turn = motion::slide(ui.ctx(), id, f32::from(u8::from(open)), f32::from(u8::from(open)), 0.22, motion::out);
    duck::arrow(ui, r.left_center() + vec2(9.0, 0.0), turn, p.label_2);
    let mut in_ui = ui.new_child(egui::UiBuilder::new().max_rect(r.with_min_x(r.left() + 20.0)).layout(Layout::left_to_right(Align::Center)));
    if let Some(icon) = k.icons.get(group) {
        let (r, _) = in_ui.allocate_exact_size(vec2(16.0, 16.0), Sense::hover());
        glyphs::paint(&in_ui, icon, r);
    }
    in_ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
        if !group.is_empty() && duck::small(ui, tr("Apri tutte")).clicked() {
            *want = Some(Want::OpenGroup(group.into()));
        }
        ui.with_layout(Layout::left_to_right(Align::Center), |ui| {
            ui.add(egui::Label::new(RichText::new(format!("{name}  {count}")).size(11.5).color(p.label_2)).truncate().selectable(false));
        });
    });
    if resp.clicked() {
        *want = Some(Want::Fold(group.into()));
    }
    duck::context(&resp, |ui| {
        if ui.button(if open { tr("Chiudi nell'elenco") } else { tr("Mostra nell'elenco") }).clicked() {
            *want = Some(Want::Fold(group.into()));
        }
        if !group.is_empty() {
            if ui.button(tr("Apri tutte")).clicked() {
                *want = Some(Want::OpenGroup(group.into()));
            }
            if ui.button(tr("Icona del gruppo…")).clicked() {
                *want = Some(Want::GroupIcon(group.into()));
            }
        }
    });
    k.zones.push((group.into(), r.intersect(ui.clip_rect())));
    turn
}

fn entry(ui: &mut Ui, f: &mut Form, k: &mut Look, q: &Profile) -> Option<Want> {
    let p = k.p;
    let mut want = None;
    // Col dito trascinare l'elenco lo scorre.
    let sense = if duck::PHONE { Sense::click() } else { Sense::click_and_drag() };
    let (r, resp) = ui.allocate_exact_size(vec2(ui.available_width(), duck::HEIGHT + 10.0), sense);
    k.zones.push((q.group.clone(), r.intersect(ui.clip_rect())));
    if resp.drag_started() {
        want = Some(Want::Drag(q.name.clone()));
    }
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, &q.name));
    let on = f.from.as_ref() == Some(&q.name);
    let bg = if on { p.chosen } else if resp.hovered() { p.bg_hover } else { egui::Color32::TRANSPARENT };
    ui.painter().rect_filled(r, duck::ROW, bg);
    let knob = egui::Rect::from_center_size(r.right_center() - vec2(22.0, 0.0), vec2(28.0, 14.0));
    let mut side = ui.new_child(egui::UiBuilder::new().id_salt(("acceso", &q.name)).max_rect(knob));
    side.spacing_mut().interact_size = vec2(28.0, 14.0);
    let tip = if q.off { tr("Spenta: il gruppo si apre senza di lei") } else { tr("Spegnila per lasciarla fuori dal gruppo senza cancellarla") };
    if duck::switch(&mut side, p, !q.off, 14.0, &q.name).on_hover_text(tip).clicked() {
        want = Some(Want::Switch(q.name.clone()));
    }
    let mut text = r.shrink2(vec2(9.0, 4.0));
    text.max.x = knob.left() - 6.0;
    let icon = egui::Rect::from_center_size(r.left_center() + vec2(19.0, 0.0), vec2(20.0, 20.0));
    let mut dim = ui.new_child(egui::UiBuilder::new().id_salt(("riga", &q.name)).max_rect(r));
    if q.off {
        dim.set_opacity(0.45);
    }
    if glyphs::paint(&dim, &q.icon, icon) {
        text.min.x = icon.right() + 9.0;
    }
    let mut resp = resp;
    if let Some(x) = k.probes.get(&q.name) {
        let at = egui::pos2(text.min.x + 3.5, r.top() + 13.0);
        match &x.end {
            Some((v, say)) => {
                duck::mark(ui, at, 7.0, tone(p, *v));
                resp = resp.on_hover_text(say);
            }
            // Dipinta soltanto: messa come elemento riporterebbe qui la riga dopo.
            None => egui::Spinner::new().paint_at(ui, egui::Rect::from_center_size(at, vec2(9.0, 9.0))),
        }
        text.min.x += 12.0;
    }
    let mut at = dim.new_child(egui::UiBuilder::new().max_rect(text).layout(Layout::top_down(Align::Min)));
    at.spacing_mut().item_spacing.y = 0.0;
    at.add(egui::Label::new(RichText::new(&q.name).size(12.5)).truncate().selectable(false));
    at.add(egui::Label::new(RichText::new(format!("{} · {}", q.kind.label(), q.place())).size(11.0).color(p.label_2)).truncate().selectable(false));
    // Un clic la mostra, due la aprono: come l'elenco di PuTTY. Il dito ne fa uno solo.
    if resp.clicked() {
        f.show(q.clone());
    }
    if resp.double_clicked() {
        want = Some(Want::Open(q.clone()));
    }
    duck::context(&resp, |ui| {
        if ui.button(tr("Apri")).clicked() {
            want = Some(Want::Open(q.clone()));
        }
        if q.kind != Kind::Local && ui.button(tr("Prova")).clicked() {
            want = Some(Want::Test(q.clone(), q.name.clone()));
        }
        if ui.button(if q.off { tr("Accendi") } else { tr("Spegni") }).clicked() {
            want = Some(Want::Switch(q.name.clone()));
        }
        if ui.button(tr("Copia")).clicked() {
            f.copy(q, k.profiles);
        }
        if ui.button(tr("Elimina…")).clicked() {
            want = Some(Want::Delete(q.name.clone()));
        }
    });
    want
}

fn line(ui: &mut Ui, p: &Palette, label: &str, add: impl FnOnce(&mut Ui)) {
    ui.vertical(|ui| {
        ui.spacing_mut().item_spacing.y = 3.0;
        duck::caption(ui, p, label);
        add(ui);
    });
}

fn edit<'a>(s: &'a mut String, hint: &'a str) -> TextEdit<'a> {
    TextEdit::singleline(s).hint_text(hint).desired_width(f32::INFINITY).margin(Margin::symmetric(8, 6))
}

fn fields(ui: &mut Ui, f: &mut Form, k: &mut Look, grab: bool) -> Option<Want> {
    let p = k.p;
    let mut want = None;
    let mut enter = false;
    let was = f.p.clone();
    ui.spacing_mut().item_spacing.y = 10.0;

    let labels: Vec<&str> = Kind::ALL.iter().map(|k| k.label()).collect();
    let mut i = Kind::ALL.iter().position(|k| *k == f.p.kind).unwrap_or(0);
    let before = f.p.kind;
    if duck::pills(ui, p, &labels, &mut i) {
        f.p.kind = Kind::ALL[i];
        if f.p.port == before.default_port() || f.p.port == 0 {
            f.p.port = f.p.kind.default_port();
        }
        f.error = None;
    }

    match f.p.kind {
        Kind::Ssh | Kind::Telnet | Kind::Raw => {
            ui.horizontal_top(|ui| {
                let room = ui.available_width();
                ui.allocate_ui(vec2(room - 94.0, 0.0), |ui| {
                    line(ui, p, tr("Host"), |ui| {
                        let hint = if f.p.kind == Kind::Ssh { tr("nome, indirizzo o utente@host") } else { tr("nome o indirizzo") };
                        let r = ui.add(edit(&mut f.p.host, hint));
                        if grab || std::mem::take(&mut f.focus) {
                            r.request_focus();
                        }
                        enter |= r.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter));
                    });
                });
                line(ui, p, tr("Porta"), |ui| {
                    if duck::PHONE {
                        // Un campo vero: quello che si trascina manda via la tastiera.
                        let mut t = if f.p.port == 0 { String::new() } else { f.p.port.to_string() };
                        ui.set_width(86.0);
                        if ui.add(edit(&mut t, "")).changed() {
                            t.retain(|c| c.is_ascii_digit());
                            f.p.port = if t.is_empty() { 0 } else { t.parse().unwrap_or(f.p.port) };
                        }
                    } else {
                        ui.add_sized([86.0, 28.0], DragValue::new(&mut f.p.port).range(0..=65535).speed(0.1));
                    }
                });
            });
        }
        Kind::Serial => serial(ui, f, p),
        Kind::Local => {
            line(ui, p, tr("Programma (vuoto: la shell più veloce)"), |ui| {
                let hint = if cfg!(windows) { "powershell, cmd, wsl…" } else { "bash, zsh, fish…" };
                let r = ui.add(edit(&mut f.p.command, hint));
                enter |= r.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter));
            });
            line(ui, p, tr("Cartella iniziale"), |ui| drop(ui.add(edit(&mut f.p.cwd, tr("la tua cartella personale")))));
        }
    }

    if f.p.kind == Kind::Ssh {
        ui.columns(2, |c| {
            line(&mut c[0], p, tr("Utente"), |ui| {
                let r = ui.add(edit(&mut f.p.user, tr("chiesto alla connessione")));
                enter |= r.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter));
            });
            line(&mut c[1], p, tr("Autenticazione"), |ui| {
                ComboBox::from_id_salt("auth").width(ui.available_width()).selected_text(f.p.auth.label()).show_ui(ui, |ui| {
                    for a in Auth::ALL {
                        ui.selectable_value(&mut f.p.auth, *a, a.label());
                    }
                });
            });
        });
        if matches!(f.p.auth, Auth::Auto | Auth::Password) {
            line(ui, p, tr("Password"), |ui| {
                let r = duck::secret(ui, edit(&mut f.p.password, tr("chiesta alla connessione")));
                enter |= r.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter));
            });
        }
        if f.p.auth == Auth::Key {
            line(ui, p, tr("Chiave privata: percorso del file, o il testo della chiave"), |ui| {
                ui.add(TextEdit::multiline(&mut f.p.key).hint_text("~/.ssh/id_ed25519").desired_rows(2).desired_width(f32::INFINITY).font(egui::TextStyle::Monospace));
            });
            line(ui, p, tr("Passphrase della chiave"), |ui| drop(duck::secret(ui, edit(&mut f.p.key_pass, tr("chiesta se serve")))));
        }
    }

    if matches!(f.p.kind, Kind::Telnet | Kind::Serial | Kind::Raw) {
        ui.columns(2, |c| {
            line(&mut c[0], p, tr("Utente"), |ui| {
                let r = ui.add(edit(&mut f.p.user, tr("scritto quando lo chiede")));
                enter |= r.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter));
            });
            line(&mut c[1], p, tr("Password"), |ui| {
                let r = duck::secret(ui, edit(&mut f.p.password, tr("scritta quando la chiede")));
                enter |= r.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter));
            });
        });
        if f.p.kind != Kind::Serial && !f.p.password.is_empty() {
            duck::caption(ui, p, tr("Questo collegamento non è cifrato: la password viaggia in chiaro sulla rete."));
        }
    }

    ui.horizontal_top(|ui| {
        line(ui, p, tr("Icona"), |ui| {
            let r = ui.add(egui::Button::new("").min_size(vec2(44.0, 28.0)));
            if !glyphs::paint(ui, &f.p.icon, egui::Rect::from_center_size(r.rect.center(), vec2(18.0, 18.0))) {
                ui.painter().text(r.rect.center(), egui::Align2::CENTER_CENTER, "+", egui::FontId::proportional(15.0), p.label_2);
            }
            if r.on_hover_text(tr("L'icona all'inizio della scheda")).clicked() {
                want = Some(Want::Icon);
            }
        });
        ui.columns(2, |c| {
            line(&mut c[0], p, tr("Nome per salvarla"), |ui| drop(ui.add(edit(&mut f.p.name, tr("facoltativo")))));
            line(&mut c[1], p, tr("Gruppo"), |ui| drop(ui.add(edit(&mut f.p.group, tr("per comandarle insieme")))));
        });
    });

    let arrow = if f.more { tr("⏷ Altre opzioni") } else { tr("⏵ Altre opzioni") };
    let has_more = f.p.kind != Kind::Local;
    if has_more && ui.add(egui::Button::new(RichText::new(arrow).color(p.label_2)).frame(false)).clicked() {
        f.more = !f.more;
    }
    if f.more && has_more {
        options(ui, f, k);
    }

    if f.p != was {
        f.error = None;
    }
    // Quella salvata che si sta modificando, anche mentre le si cambia nome.
    let mine = f.from.clone().filter(|n| k.profiles.iter().any(|q| q.name == *n));
    if mine.is_some() {
        f.copied = None;
    }
    let saved = k.profiles.contains(&f.p);
    let note = if f.p.kind == Kind::Local { tr("Salva la connessione") } else { tr("Salva la connessione con le credenziali") };
    // Già nella cassaforte così com'è: la spunta lo dice, e non c'è altro da scegliere.
    if saved {
        ui.add_enabled(false, egui::Checkbox::new(&mut true, tr("Salvata nella cassaforte")));
    } else {
        ui.checkbox(&mut f.keep, note).on_hover_text(tr("Aprendola resta nella cassaforte cifrata: la prossima volta basta un clic."));
    }
    // Su uno schermo stretto i tasti vanno a capo, invece di uscirne.
    ui.horizontal_wrapped(|ui| {
        if duck::primary(ui, p, tr("Apri")).clicked() || enter {
            want = f.try_open();
        }
        if duck::soft(ui, tr("Salva")).clicked() && f.ready() {
            f.p.name = f.p.title();
            want = Some(Want::Save(f.p.clone()));
        }
        if f.p.kind != Kind::Local && duck::soft(ui, tr("Prova")).on_hover_text(tr("Si collega con questi dati, guarda se funziona e chiude. Non esegue nulla")).clicked()
            && f.ready()
        {
            let saved = k.profiles.contains(&f.p);
            f.tried = Some(f.p.clone());
            want = Some(Want::Test(f.p.clone(), if saved { f.p.name.clone() } else { String::new() }));
        }
        if let Some(name) = &mine {
            if duck::soft(ui, tr("Copia")).on_hover_text(tr("Riempie un modulo nuovo con questi dati: cambi quello che serve e lo salvi")).clicked() {
                let q = f.p.clone();
                f.copy(&q, k.profiles);
            }
            if duck::soft(ui, tr("Elimina…")).clicked() {
                want = Some(Want::Delete(name.clone()));
            }
        }
    });
    // Sotto ai tasti: comparendo non li sposta da sotto al puntatore.
    if let Some(e) = f.error {
        ui.label(RichText::new(e).color(p.red));
    }
    if let Some(from) = &f.copied {
        duck::caption(ui, p, &tf!("Copia di «{}», non ancora salvata: cambia quello che serve e premi Salva.", from));
    }
    let saved = k.profiles.contains(&f.p);
    let probe = if saved { k.probes.get(&f.p.name) } else { k.probes.get("").filter(|_| f.tried.as_ref().is_some_and(|q| same_door(q, &f.p))) };
    if let Some(x) = probe {
        if let Some(a) = &x.ask {
            let r = Frame::new().fill(p.bg_field_alt).stroke(egui::Stroke::new(1.0_f32, if a.danger { p.red } else { p.separator })).corner_radius(4).inner_margin(12).show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.label(RichText::new(&a.title).size(13.5).strong());
                duck::ask_text(ui, &a.text);
                ui.horizontal(|ui| {
                    let key = if saved { f.p.name.clone() } else { String::new() };
                    let yes = if a.danger { duck::danger(ui, p, a.ok) } else { duck::primary(ui, p, a.ok) };
                    if yes.clicked() {
                        want = Some(Want::Trust(key, true));
                    } else if duck::soft(ui, tr("Annulla")).clicked() {
                        want = Some(Want::Trust(key, false));
                    }
                });
            });
            // In una finestra bassa la domanda nasce sotto al bordo.
            let shown = ui.scope_id().with("impronta");
            if ui.data_mut(|d| d.get_temp::<String>(shown)).as_ref() != Some(&a.text) {
                ui.data_mut(|d| d.insert_temp(shown, a.text.clone()));
                r.response.scroll_to_me(Some(egui::Align::Max));
            }
            return want;
        }
        // In alto: al centro, un esito su più righe salirebbe sopra ai tasti.
        ui.horizontal_top(|ui| match &x.end {
            Some((v, say)) => {
                let (r, _) = ui.allocate_exact_size(vec2(10.0, 16.0), Sense::hover());
                duck::mark(ui, r.center(), 8.0, tone(p, *v));
                ui.add(egui::Label::new(say).wrap());
            }
            None => {
                ui.spinner();
                ui.label(tr("Mi collego…"));
            }
        });
    }
    want
}

/// Vero se cambia solo ciò che non tocca il collegamento.
fn same_door(a: &Profile, b: &Profile) -> bool {
    *a == Profile { name: a.name.clone(), group: a.group.clone(), icon: a.icon.clone(), ..b.clone() }
}

fn serial(ui: &mut Ui, f: &mut Form, p: &Palette) {
    #[cfg(not(target_os = "android"))]
    let ports = f.ports.get_or_insert_with(crate::session::serial::ports).clone();
    #[cfg(target_os = "android")]
    let ports: Vec<(String, String)> = vec![];
    ui.horizontal_top(|ui| {
        let room = ui.available_width();
        ui.allocate_ui(vec2(room - 240.0, 0.0), |ui| {
            line(ui, p, tr("Porta"), |ui| drop(ui.add(edit(&mut f.p.device, if cfg!(windows) { "COM3" } else { "/dev/ttyUSB0" }))));
        });
        line(ui, p, tr("Trovate"), |ui| {
            ComboBox::from_id_salt("porte").width(110.0).selected_text(if ports.is_empty() { tr("nessuna") } else { tr("scegli") }).show_ui(ui, |ui| {
                for (n, d) in &ports {
                    if ui.selectable_label(f.p.device == *n, if d.is_empty() { n.clone() } else { format!("{n} — {d}") }).clicked() {
                        f.p.device = n.clone();
                    }
                }
            });
        });
        line(ui, p, " ", |ui| {
            if ui.button(tr("Aggiorna")).clicked() {
                f.ports = None;
            }
        });
    });
    ui.horizontal_wrapped(|ui| {
        let mut combo = |id: &str, label: &str, text: String, add: &mut dyn FnMut(&mut Ui)| {
            line(ui, p, label, |ui| drop(ComboBox::from_id_salt(id).width(84.0).selected_text(text).show_ui(ui, add)));
        };
        let q = &mut f.p;
        combo("baud", tr("Velocità"), q.baud.to_string(), &mut |ui| {
            for b in [300, 1200, 2400, 4800, 9600, 19200, 38400, 57600, 115200, 230400, 460800, 921600] {
                ui.selectable_value(&mut q.baud, b, b.to_string());
            }
        });
        combo("bit", tr("Bit di dati"), q.data_bits.to_string(), &mut |ui| {
            for b in 5..=8 {
                ui.selectable_value(&mut q.data_bits, b, b.to_string());
            }
        });
        let parity = |c| match c { 'E' => tr("Pari"), 'O' => tr("Dispari"), _ => tr("Nessuna") };
        combo("par", tr("Parità"), parity(q.parity).into(), &mut |ui| {
            for c in ['N', 'E', 'O'] {
                ui.selectable_value(&mut q.parity, c, parity(c));
            }
        });
        combo("stop", tr("Bit di stop"), q.stop_bits.to_string(), &mut |ui| {
            for b in 1..=2 {
                ui.selectable_value(&mut q.stop_bits, b, b.to_string());
            }
        });
        let flow = |c| match c { 'H' => "RTS/CTS", 'S' => "XON/XOFF", _ => tr("Nessuno") };
        combo("flow", tr("Flusso"), flow(q.flow).into(), &mut |ui| {
            for c in ['N', 'H', 'S'] {
                ui.selectable_value(&mut q.flow, c, flow(c));
            }
        });
    });
}

fn options(ui: &mut Ui, f: &mut Form, k: &Look) {
    let p = k.p;
    let frame = Frame::new().fill(p.bg_sidebar).corner_radius(duck::PANEL).inner_margin(Margin::symmetric(14, 12));
    frame.show(ui, |ui| {
        ui.set_width(ui.available_width());
        let q = &mut f.p;
        if q.kind == Kind::Ssh {
            line(ui, p, tr("Passa da (connessione salvata o utente@host:porta)"), |ui| {
                ui.horizontal(|ui| {
                    let room = ui.available_width() - 100.0;
                    ui.add_sized([room, 28.0], edit(&mut q.jump, tr("collegamento diretto")));
                    ComboBox::from_id_salt("salti").width(72.0).selected_text(tr("scegli")).show_ui(ui, |ui| {
                        for s in k.profiles.iter().filter(|s| s.kind == Kind::Ssh && s.name != q.name) {
                            if ui.selectable_label(q.jump == s.name, &s.name).clicked() {
                                q.jump = s.name.clone();
                            }
                        }
                    });
                });
            });
            ui.checkbox(&mut q.pq_only, tr("Pretendi lo scambio di chiavi post-quantum"))
                .on_hover_text(tr("Senza, DuckTerm lo propone comunque per primo ma accetta anche quelli classici."));
            ui.add_enabled_ui(!q.pq_only, |ui| {
                ui.checkbox(&mut q.legacy, tr("Algoritmi obsoleti, per apparati vecchi"))
                    .on_hover_text(tr("Aggiunge SHA-1, CBC e 3DES. Solo su reti di cui ti fidi."));
            });
            ui.checkbox(&mut q.agent, tr("Presta l'agente SSH al server"))
                .on_hover_text(tr("Da lì puoi collegarti ad altre macchine con le chiavi di questo computer. Chi amministra quel server può usarle finché sei collegato: solo dove ti fidi."));
            ui.horizontal(|ui| {
                ui.label(tr("Segnale di vita ogni"));
                ui.add(DragValue::new(&mut q.keepalive).range(0..=3600).suffix(" s"));
                duck::caption(ui, p, tr("0 lo spegne"));
            });
            forwards(ui, p, &mut q.forwards);
        }
        ui.checkbox(&mut q.backspace_h, tr("Backspace invia Ctrl+H"));
        steps(ui, p, &mut q.steps);
    });
}

fn forwards(ui: &mut Ui, p: &Palette, list: &mut Vec<Forward>) {
    ui.horizontal(|ui| {
        ui.label(tr("Porte inoltrate"));
        if duck::small(ui, tr("Aggiungi")).clicked() {
            list.push(Forward::default());
        }
    });
    let mut gone = None;
    for (i, f) in list.iter_mut().enumerate() {
        ui.horizontal_wrapped(|ui| {
            let name = |k| match k {
                ForwardKind::Local => tr("Locale"),
                ForwardKind::Remote => tr("Remota"),
                ForwardKind::Dynamic => "SOCKS5",
            };
            ComboBox::from_id_salt(("inoltro", i)).width(70.0).selected_text(name(f.kind)).show_ui(ui, |ui| {
                for k in [ForwardKind::Local, ForwardKind::Remote, ForwardKind::Dynamic] {
                    ui.selectable_value(&mut f.kind, k, name(k));
                }
            });
            ui.add(TextEdit::singleline(&mut f.bind).desired_width(82.0));
            ui.add(DragValue::new(&mut f.port).range(1..=65535).speed(0.1));
            if f.kind != ForwardKind::Dynamic {
                ui.label("→");
                ui.add(TextEdit::singleline(&mut f.target).desired_width(100.0));
                ui.add(DragValue::new(&mut f.target_port).range(1..=65535).speed(0.1));
            }
            if duck::small(ui, tr("Togli")).clicked() {
                gone = Some(i);
            }
        });
        if !matches!(f.bind.as_str(), "127.0.0.1" | "::1" | "localhost") && f.kind != ForwardKind::Remote {
            duck::caption(ui, p, tr("Aperta anche agli altri computer della rete."));
        }
    }
    if let Some(i) = gone {
        list.remove(i);
    }
}

fn steps(ui: &mut Ui, p: &Palette, list: &mut Vec<Step>) {
    ui.horizontal(|ui| {
        ui.label(tr("Comandi all'accesso"));
        if duck::small(ui, tr("Aggiungi")).clicked() {
            list.push(Step::default());
        }
    });
    if !list.is_empty() {
        duck::caption(ui, p, tr("Aspetta il primo testo, poi invia il secondo. Senza testo da aspettare parte subito."));
    }
    let mut gone = None;
    for (i, s) in list.iter_mut().enumerate() {
        ui.horizontal(|ui| {
            let w = ((ui.available_width() - 90.0) / 2.0).max(60.0);
            ui.add(TextEdit::singleline(&mut s.expect).hint_text(tr("aspetta")).desired_width(w));
            ui.add(TextEdit::singleline(&mut s.send).hint_text(tr("invia")).desired_width(w));
            if duck::small(ui, tr("Togli")).clicked() {
                gone = Some(i);
            }
        });
    }
    if let Some(i) = gone {
        list.remove(i);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_test_is_about_the_door_not_the_name() {
        let a = Profile { host: "192.0.2.1".into(), ..Profile::default() };
        assert!(same_door(&a, &Profile { name: "web".into(), group: "casa".into(), ..a.clone() }));
        assert!(!same_door(&a, &Profile { port: 2222, ..a.clone() }));
    }

    #[test]
    fn copies_never_take_a_name_in_use() {
        let q = |n: &str| Profile { name: n.into(), host: "192.0.2.1".into(), ..Profile::default() };
        let mut all = vec![q("web1")];
        let mut f = Form::new(Profile::default());
        f.copy(&all[0], &all);
        assert_eq!((f.p.name.as_str(), f.p.host.as_str()), ("web1 (copia)", "192.0.2.1"));
        all.push(f.p.clone());
        f.copy(&all[1], &all);
        assert_eq!(f.p.name, "web1 (copia 2)");
    }
}
