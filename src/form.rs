//! Creazione guidata in tre passaggi; le connessioni salvate si modificano in un'unica pagina.

use crate::lang::tr;
use crate::tf;
use eframe::egui::{self, Align, CentralPanel, DragValue, Frame, Key, Layout, Margin, Panel, RichText, ScrollArea, Sense, TextEdit, Ui, vec2};

use crate::app::{Safe, Want};
use crate::duck::{self, Palette};
use crate::glyphs;
use crate::motion;
use crate::probe::{Probe, Verdict};
use crate::model::{Auth, Forward, ForwardKind, Kind, Profile, Step, Way};

#[derive(Clone, Copy, PartialEq, Eq)]
enum Stage {
    Protocol,
    Details,
    Review,
    Edit,
}

pub struct Form {
    stage: Stage,
    live: bool,
    pub p: Profile,
    custom_shell: bool,
    filter: String,
    tags: String,
    more: bool,
    /// Quale pagina delle altre opzioni.
    page: usize,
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
        Form { stage: Stage::Protocol, live: false, custom_shell: false, tags: p.tags.join(", "), p, filter: String::new(), more: false, page: 0, keep: false, ports: None, error: None, copied: None, tried: None, from: None, focus: false, open: false }
    }

    /// Una connessione già fatta come modello: stessi campi, nome nuovo.
    fn copy(&mut self, q: &Profile, all: &[Profile]) {
        self.tags = q.tags.join(", ");
        self.stage = Stage::Edit;
        self.live = false;
        self.custom_shell = false;
        self.p = Profile { name: copy_name(&q.name, all), ..q.clone() };
        self.p.startup.enabled = false;
        self.p.startup.restore = false;
        self.p.exit_script.clear();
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

    /// Salva una copia senza riaprire la sessione né sovrascrivere un profilo omonimo.
    pub fn capture(&mut self, mut q: Profile) {
        q.dressed = false;
        self.show(q);
        self.from = None;
        self.live = true;
        self.stage = Stage::Review;
    }

    /// Mostra una connessione salvata.
    pub fn show(&mut self, q: Profile) {
        self.stage = Stage::Edit;
        self.live = false;
        self.keep = false;
        self.from = Some(q.name.clone());
        self.tags = q.tags.join(", ");
        self.custom_shell = false;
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
        if self.p.kind == Kind::Local && (self.custom_shell || !self.p.command.is_empty())
            && crate::session::local::split(&self.p.command).first().is_none_or(|s| s.trim().is_empty())
        {
            self.error = Some(tr("Inserisci un percorso o un comando."));
            return false;
        }
        self.error = self.p.problem();
        self.error.is_none()
    }

    fn details_ready(&mut self) -> bool {
        if self.p.kind == Kind::Local {
            return self.ready();
        }
        if self.p.kind != Kind::Serial {
            self.p.split_host();
        }
        // Proxy, salti e script remoti si correggono nella pagina successiva.
        let mut target = Profile::of(self.p.kind);
        target.host.clone_from(&self.p.host);
        target.port = self.p.port;
        target.device.clone_from(&self.p.device);
        self.error = target.problem();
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
    pub default_shell: &'a str,
    /// Le icone scelte per i gruppi.
    pub icons: std::collections::BTreeMap<String, String>,
    /// Le impostazioni dei gruppi.
    pub teams: std::collections::BTreeMap<String, crate::model::Team>,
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
        ui.add(duck::field(&mut f.filter).hint_text(tr("Filtra")).desired_width(f32::INFINITY));
    }
    let needle = f.filter.to_lowercase();
    let mut list: Vec<&Profile> = k.profiles.iter().filter(|q| q.matches_inventory(&needle)).collect();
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
        // In colonna con gli interruttori delle righe sotto.
        ui.add_space(8.0);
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
    let high = (duck::HEIGHT - 30.0) / 2.0;
    let mut text = r.shrink2(vec2(9.0, 4.0 + high));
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
        let at = egui::pos2(text.min.x + 3.5, r.top() + 13.0 + high);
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
    at.add(egui::Label::new(RichText::new(q.inventory_label()).size(12.5)).truncate().selectable(false));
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

pub fn line(ui: &mut Ui, p: &Palette, label: &str, add: impl FnOnce(&mut Ui)) {
    ui.vertical(|ui| {
        ui.spacing_mut().item_spacing.y = 3.0;
        duck::caption(ui, p, label);
        add(ui);
    });
}

pub fn edit<'a>(s: &'a mut String, hint: &'a str) -> TextEdit<'a> {
    duck::field(s).hint_text(hint).desired_width(f32::INFINITY).margin(Margin::symmetric(8, 6))
}

/// Chi entra, e con cosa. Vero se si è premuto Invio.
pub fn access(ui: &mut Ui, p: &Palette, q: &mut Profile) -> bool {
    let mut enter = false;
    ui.columns(2, |c| {
        line(&mut c[0], p, tr("Utente"), |ui| {
            let r = ui.add(edit(&mut q.user, tr("chiesto alla connessione")));
            enter |= r.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter));
        });
        line(&mut c[1], p, tr("Autenticazione"), |ui| {
            duck::combo("auth").width(ui.available_width()).selected_text(q.auth.label()).show_ui(ui, |ui| {
                for a in Auth::ALL {
                    duck::choice(ui, &mut q.auth, *a, a.label());
                }
            });
        });
    });
    if matches!(q.auth, Auth::Auto | Auth::Password) {
        line(ui, p, tr("Password"), |ui| {
            let r = duck::secret(ui, edit(&mut q.password, tr("chiesta alla connessione")));
            enter |= r.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter));
        });
    }
    if q.auth == Auth::Key {
        line(ui, p, tr("Chiave privata: percorso del file, o il testo della chiave"), |ui| {
            ui.add(TextEdit::multiline(&mut q.key).hint_text("~/.ssh/id_ed25519").desired_rows(2).desired_width(f32::INFINITY).font(egui::TextStyle::Monospace));
        });
        line(ui, p, tr("Passphrase della chiave"), |ui| drop(duck::secret(ui, edit(&mut q.key_pass, tr("chiesta se serve")))));
    }
    enter
}

fn protocol(ui: &mut Ui, f: &mut Form, p: &Palette) {
    let labels: Vec<&str> = Kind::ALL.iter().map(|k| k.label()).collect();
    let mut i = Kind::ALL.iter().position(|k| *k == f.p.kind).unwrap_or(0);
    let before = f.p.kind;
    if duck::pills(ui, p, &labels, &mut i) {
        f.p.kind = Kind::ALL[i];
        if f.p.kind != before {
            f.p.startup.enabled = false;
            f.p.startup.restore = false;
            f.p.exit_script.clear();
        }
        if f.p.port == before.default_port() || f.p.port == 0 {
            f.p.port = f.p.kind.default_port();
        }
        f.error = None;
    }
}

fn details(ui: &mut Ui, f: &mut Form, p: &Palette, grab: bool, default_shell: &str) -> bool {
    let mut enter = false;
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
            let shells = crate::session::local::shells();
            let found = shells.iter().position(|s| s.1 == f.p.command);
            f.custom_shell |= !f.p.command.is_empty() && found.is_none();
            let auto = tr("Predefinito");
            let other = tr("Altro…");
            line(ui, p, tr("Shell locale"), |ui| {
                let selected = if f.custom_shell { other } else { found.map_or(auto, |i| shells[i].0.as_str()) };
                duck::combo("local_shell").width(ui.available_width()).selected_text(selected).show_ui(ui, |ui| {
                    let hint = if default_shell.is_empty() { tr("Programma (vuoto: la shell più veloce)") } else { default_shell };
                    if duck::option(ui, !f.custom_shell && found.is_none(), auto).on_hover_text(hint).clicked() {
                        f.custom_shell = false;
                        f.p.command.clear();
                    }
                    for (i, (name, command)) in shells.iter().enumerate() {
                        if duck::option(ui, !f.custom_shell && found == Some(i), name).on_hover_text(command).clicked() {
                            f.custom_shell = false;
                            f.p.command.clone_from(command);
                        }
                    }
                    if duck::option(ui, f.custom_shell, other).clicked() && !f.custom_shell {
                        f.custom_shell = true;
                        f.p.command.clear();
                        f.focus = true;
                    }
                });
            });
            if f.custom_shell {
                line(ui, p, tr("Percorso o comando"), |ui| {
                    let hint = if cfg!(windows) { r#""C:\Program Files\PowerShell\7\pwsh.exe" -NoLogo"# } else { "/bin/bash -l" };
                    let r = ui.add(edit(&mut f.p.command, hint));
                    if std::mem::take(&mut f.focus) {
                        r.request_focus();
                    }
                    enter |= r.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter));
                });
            }
            line(ui, p, tr("Cartella iniziale"), |ui| drop(ui.add(edit(&mut f.p.cwd, tr("la tua cartella personale")))));
            let a = &mut f.p.startup;
            if ui.checkbox(&mut a.enabled, tr("Script all’avvio")).changed() && !a.enabled {
                a.restore = false;
            }
            if a.enabled || !a.lines.is_empty() {
                line(ui, p, tr("Un comando per riga. Non inserire segreti: la shell può registrarli."), |ui| {
                    ui.add(TextEdit::multiline(&mut a.lines).hint_text("pwd\ngit status").desired_rows(4).desired_width(f32::INFINITY).font(egui::TextStyle::Monospace));
                });
                ui.add_enabled_ui(a.enabled, |ui| {
                    line(ui, p, tr("Fine del prompt (vuoto: automatica)"), |ui| drop(ui.add(edit(&mut a.prompt, "❯"))));
                    ui.horizontal_wrapped(|ui| {
                        ui.label(tr("Ritardo iniziale"));
                        ui.add(DragValue::new(&mut a.delay_ms).range(0..=60_000).suffix(" ms").speed(25));
                    });
                    ui.checkbox(&mut a.restore, tr("Esegui anche al ripristino delle schede salvate"));
                    ui.label(tr("Attende il prompt prima di ogni riga. Se digiti, le righe successive vengono annullate."));
                });
            }
            exit_script(ui, p, &mut f.p);
        }
    }

    if matches!(f.p.kind, Kind::Telnet | Kind::Raw) {
        ui.label(RichText::new(format!("⚠ {} · {}", tr("Non cifrato"), tr("Comandi e credenziali sono leggibili in rete."))).color(p.label));
    }
    if f.p.kind == Kind::Ssh {
        enter |= access(ui, p, &mut f.p);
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

    enter
}

fn heading(ui: &mut Ui, f: &Form, p: &Palette) {
    let (step, title) = match f.stage {
        Stage::Protocol => (1, tr("Tipo di connessione")),
        Stage::Details => (2, tr("Dettagli della connessione")),
        Stage::Review => (3, tr("Riepilogo")),
        Stage::Edit => return,
    };
    ui.horizontal_wrapped(|ui| {
        ui.label(RichText::new(format!("{step} / 3")).color(p.accent_text).strong());
        ui.label(RichText::new(title).size(18.0).strong());
    });
    let (bar, _) = ui.allocate_exact_size(vec2(ui.available_width(), 4.0), Sense::hover());
    let width = (bar.width() + 5.0) / 3.0;
    for i in 0..3 {
        let r = egui::Rect::from_min_size(bar.min + vec2(i as f32 * width, 0.0), vec2(width - 5.0, bar.height()));
        ui.painter().rect_filled(r, 2, if i < step { p.accent } else { p.separator });
    }
    if f.stage != Stage::Protocol {
        Frame::new().fill(p.accent_soft).corner_radius(duck::CONTROL).inner_margin(10).show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.label(RichText::new(f.p.kind.label()).strong().color(p.accent_text));
            if f.stage == Stage::Review {
                let target = match f.p.kind {
                    Kind::Local if f.p.command.is_empty() => tr("Predefinito").to_owned(),
                    Kind::Local => f.p.command.clone(),
                    Kind::Serial => format!("{} · {}", f.p.device, f.p.baud),
                    _ => format!("{} · {} {}", f.p.host, tr("Porta"), f.p.port),
                };
                ui.add(egui::Label::new(target).wrap());
                if f.live {
                    duck::caption(ui, p, tr("La sessione resta aperta."));
                }
            }
        });
    }
}

fn fields(ui: &mut Ui, f: &mut Form, k: &mut Look, grab: bool) -> Option<Want> {
    let p = k.p;
    let mut want = None;
    let was = f.p.clone();
    ui.spacing_mut().item_spacing.y = 10.0;
    if f.from.is_some() && k.profiles.contains(&f.p) {
        f.stage = Stage::Edit;
        f.live = false;
    }
    heading(ui, f, p);
    if f.stage == Stage::Protocol {
        for &kind in Kind::ALL {
            let selected = kind == f.p.kind;
            let button = egui::Button::new(RichText::new(kind.label()).strong())
                .fill(if selected { p.accent_soft } else { p.bg_field_alt })
                .stroke(egui::Stroke::new(1.0, if selected { p.accent } else { p.border }))
                .selected(selected).min_size(vec2(ui.available_width(), duck::HEIGHT + 6.0));
            if ui.add(button).clicked() && !selected {
                // Non trascinare credenziali o script da un protocollo all'altro.
                f.blank();
                f.p = Profile::of(kind);
            }
        }
        if duck::primary(ui, p, tr("Continua")).clicked() {
            f.stage = Stage::Details;
            f.focus = true;
        }
        return None;
    }
    if f.stage == Stage::Edit {
        protocol(ui, f, p);
    }
    let enter = f.stage != Stage::Review && details(ui, f, p, grab, k.default_shell);
    if f.stage == Stage::Details {
        if f.p != was {
            f.error = None;
        }
        ui.horizontal_wrapped(|ui| {
            if !f.live && duck::soft(ui, tr("Indietro")).clicked() {
                f.stage = Stage::Protocol;
                f.error = None;
            } else if (duck::primary(ui, p, tr("Continua")).clicked() || enter) && f.details_ready() {
                f.stage = Stage::Review;
                f.focus = true;
            }
        });
        if let Some(e) = f.error {
            ui.label(RichText::new(e).color(p.red));
        }
        return None;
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
            line(&mut c[0], p, tr("Nome per salvarla"), |ui| {
                let hint = if f.stage == Stage::Review { f.p.title() } else { tr("facoltativo").to_owned() };
                let r = ui.add(edit(&mut f.p.name, &hint));
                if f.stage == Stage::Review && std::mem::take(&mut f.focus) {
                    r.request_focus();
                }
            });
            line(&mut c[1], p, tr("Gruppo"), |ui| drop(ui.add(edit(&mut f.p.group, tr("per comandarle insieme")))));
        });
    });

    ui.columns(2, |c| {
        line(&mut c[0], p, tr("Ambiente"), |ui| {
            if ui.add(edit(&mut f.p.environment, "prod")).changed() {
                f.p.environment.retain(|c| !c.is_whitespace() && !c.is_control());
            }
        });
        line(&mut c[1], p, tr("Tag separati da virgole"), |ui| {
            if ui.add(edit(&mut f.tags, "roma, edge")).changed() {
                let mut seen = std::collections::BTreeSet::new();
                f.p.tags = f.tags.split([',', ';']).flat_map(str::split_whitespace).map(|t| t.trim_start_matches('#'))
                    .filter(|t| !t.is_empty() && seen.insert(t.to_lowercase())).map(str::to_owned).collect();
            }
        });
    });

    if f.p.kind != Kind::Local {
        let turn = duck::more(ui, p, tr("Altre opzioni"), &mut f.more);
        let team = k.teams.get(&f.p.group);
        duck::reveal(ui, ui.scope_id().with("altre opzioni"), turn, |ui| {
            if team.is_some() {
                let mut uses = !f.p.alone;
                toggle(ui, p, &mut uses, None, &tf!("Usa le impostazioni del gruppo «{}»", f.p.group), tr("Dove qui non hai scelto niente, vale quello che dice il gruppo"));
                f.p.alone = !uses;
            }
            let group = f.p.group.clone();
            let base = team.filter(|_| !f.p.alone).map(|t| (group.as_str(), &t.base));
            let jumps = k.profiles.iter().filter(|s| s.kind == Kind::Ssh).map(|s| s.name.clone()).collect();
            options(ui, p, &mut f.p, &mut Options { page: &mut f.page, jumps, base });
            ui.collapsing(tr("Impostazioni effettive"), |ui| effective(ui, &mut f.p, base.map(|(_, b)| b)));
        });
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
    if f.stage == Stage::Review {
        duck::caption(ui, p, note);
    } else if saved {
        ui.add_enabled(false, egui::Checkbox::new(&mut true, tr("Salvata nella cassaforte")));
    } else {
        ui.checkbox(&mut f.keep, note).on_hover_text(tr("Aprendola resta nella cassaforte cifrata: la prossima volta basta un clic."));
    }
    // Su uno schermo stretto i tasti vanno a capo, invece di uscirne.
    ui.horizontal_wrapped(|ui| {
        let review = f.stage == Stage::Review;
        if review && duck::soft(ui, tr("Indietro")).clicked() {
            f.stage = Stage::Details;
            f.error = None;
        }
        if !review && (duck::primary(ui, p, tr("Apri")).clicked() || enter) {
            want = f.try_open();
        }
        let save = if review { duck::primary(ui, p, tr("Salva")) } else { duck::soft(ui, tr("Salva")) };
        if save.clicked() && f.ready() {
            f.p.name = f.p.title();
            want = Some(Want::Save(f.p.clone()));
        }
        if review && !f.live {
            if duck::soft(ui, tr("Salva e apri")).clicked() && f.ready() {
                f.p.name = f.p.title();
                want = Some(Want::SaveOpen(f.p.clone()));
            }
            if duck::soft(ui, tr("Apri")).clicked() {
                want = f.try_open();
            }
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
    #[cfg(not(handheld))]
    let ports = f.ports.get_or_insert_with(crate::session::serial::ports).clone();
    #[cfg(handheld)]
    let ports: Vec<(String, String)> = vec![];
    ui.horizontal_top(|ui| {
        let room = ui.available_width();
        ui.allocate_ui(vec2(room - 240.0, 0.0), |ui| {
            line(ui, p, tr("Porta"), |ui| drop(ui.add(edit(&mut f.p.device, if cfg!(windows) { "COM3" } else { "/dev/ttyUSB0" }))));
        });
        line(ui, p, tr("Trovate"), |ui| {
            duck::combo("porte").width(110.0).selected_text(if ports.is_empty() { tr("nessuna") } else { tr("scegli") }).show_ui(ui, |ui| {
                for (n, d) in &ports {
                    if duck::option(ui, f.p.device == *n, &if d.is_empty() { n.clone() } else { format!("{n} — {d}") }).clicked() {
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
            line(ui, p, label, |ui| drop(duck::combo(id).width(84.0).selected_text(text).show_ui(ui, add)));
        };
        let q = &mut f.p;
        combo("baud", tr("Velocità"), q.baud.to_string(), &mut |ui| {
            for b in [300, 1200, 2400, 4800, 9600, 19200, 38400, 57600, 115200, 230400, 460800, 921600] {
                duck::choice(ui, &mut q.baud, b, b.to_string());
            }
        });
        combo("bit", tr("Bit di dati"), q.data_bits.to_string(), &mut |ui| {
            for b in 5..=8 {
                duck::choice(ui, &mut q.data_bits, b, b.to_string());
            }
        });
        let parity = |c| match c { 'E' => tr("Pari"), 'O' => tr("Dispari"), _ => tr("Nessuna") };
        combo("par", tr("Parità"), parity(q.parity).into(), &mut |ui| {
            for c in ['N', 'E', 'O'] {
                duck::choice(ui, &mut q.parity, c, parity(c));
            }
        });
        combo("stop", tr("Bit di stop"), q.stop_bits.to_string(), &mut |ui| {
            for b in 1..=2 {
                duck::choice(ui, &mut q.stop_bits, b, b.to_string());
            }
        });
        let flow = |c| match c { 'H' => "RTS/CTS", 'S' => "XON/XOFF", _ => tr("Nessuno") };
        combo("flow", tr("Flusso"), flow(q.flow).into(), &mut |ui| {
            for c in ['N', 'H', 'S'] {
                duck::choice(ui, &mut q.flow, c, flow(c));
            }
        });
    });
}

/// Le opzioni di una connessione, o quelle che un gruppo dà alle sue.
pub struct Options<'a> {
    pub page: &'a mut usize,
    /// Le connessioni da cui si può passare.
    pub jumps: Vec<String>,
    /// Il gruppo e ciò che ne arriva.
    pub base: Option<(&'a str, &'a Profile)>,
}

/// Nome e interruttore. Acceso dal gruppo si vede acceso, e si dice da dove viene.
fn toggle(ui: &mut Ui, p: &Palette, on: &mut bool, from: Option<&str>, name: &str, note: &str) {
    let given = from.filter(|_| !*on);
    ui.horizontal_top(|ui| {
        let room = ui.available_width() - 48.0;
        ui.allocate_ui(vec2(room, 0.0), |ui| {
            ui.vertical(|ui| {
                ui.set_width(room);
                ui.spacing_mut().item_spacing.y = 2.0;
                ui.label(name);
                match given {
                    Some(g) => drop(duck::caption(ui, p, &tf!("dal gruppo «{}»", g))),
                    None if note.is_empty() => {}
                    None => drop(duck::caption(ui, p, note)),
                }
            })
        });
        ui.with_layout(Layout::right_to_left(Align::TOP), |ui| {
            if ui.add_enabled_ui(given.is_none(), |ui| duck::switch(ui, p, *on || given.is_some(), 18.0, name)).inner.clicked() {
                *on = !*on;
            }
        });
    });
}

fn number(ui: &mut Ui, name: &str, n: &mut u32, range: std::ops::RangeInclusive<u32>, unit: &str) {
    ui.horizontal(|ui| {
        ui.label(name);
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| drop(ui.add(DragValue::new(n).range(range).suffix(unit))));
    });
}

pub fn options(ui: &mut Ui, p: &Palette, q: &mut Profile, o: &mut Options) {
    let frame = Frame::new().fill(p.bg_sidebar).stroke(egui::Stroke::new(1.0_f32, p.separator)).corner_radius(duck::PANEL).inner_margin(Margin::symmetric(14, 12));
    frame.show(ui, |ui| {
        ui.set_width(ui.available_width());
        if q.kind != Kind::Ssh {
            toggle(ui, p, &mut q.backspace_h, None, tr("Backspace invia Ctrl+H"), "");
            if matches!(q.kind, Kind::Telnet | Kind::Raw) {
                toggle(ui, p, &mut q.clear, None, tr("Pulisci lo schermo dopo l'accesso"), "");
            }
            return login(ui, p, q);
        }
        let labels = [tr("Strada"), tr("Sessione"), tr("Login"), tr("Algoritmi"), tr("Tunnel")];
        duck::pills(ui, p, &labels, o.page);
        ui.add_space(4.0);
        // Una alla volta, ognuna alta quanto le serve.
        let page = *o.page;
        ui.push_id(("pagina", page), |ui| match page {
            0 => road(ui, p, q, o),
            1 => session(ui, p, q, o),
            2 => login(ui, p, q),
            3 => algorithms(ui, p, q),
            _ => forwards(ui, p, &mut q.forwards),
        });
    });
}

fn effective(ui: &mut Ui, q: &mut Profile, base: Option<&Profile>) {
    let actual = base.map_or_else(|| q.clone(), |g| q.clone().under(g));
    let blank = Profile::default();
    macro_rules! field {
        ($label:expr, $field:ident) => {{
            let inherited = base.is_some_and(|g| q.$field == blank.$field && g.$field != blank.$field);
            let source = if inherited { tr("Gruppo") } else if q.$field == blank.$field { tr("Predefinito") } else { tr("Profilo") };
            ui.horizontal_wrapped(|ui| {
                ui.label(format!("{}: {} · {}", $label, actual.$field, source));
                if q.$field != blank.$field && ui.small_button(tr("Ripristina")).clicked() { q.$field = blank.$field; }
            });
        }};
    }
    if matches!(q.kind, Kind::Ssh | Kind::Telnet | Kind::Raw) {
        ui.label(format!("{} · {}:{}", q.kind.label(), q.host, q.port));
        field!(tr("Utente"), user);
        field!(tr("Attesa massima perché il server risponda"), patience);
        field!("Keepalive (s)", keepalive);
    }
    if q.kind == Kind::Ssh {
        field!(tr("Nome del terminale"), term);
        let way = match actual.way() {
            Way::Jump => tr("Salto"), Way::Direct => tr("Diretta"), Way::Command => tr("Comando"),
            Way::Socks => "SOCKS5", Way::Http => "HTTP",
        };
        ui.label(format!("{}: {way} · {}: {}", tr("Strada"), tr("Autenticazione"), actual.auth.label()));
        ui.label(format!("{}: {}", tr("Tunnel"), actual.forwards.len()));
    }
}

fn road(ui: &mut Ui, p: &Palette, q: &mut Profile, o: &Options) {
    let way = q.way();
    let mut i = Way::ALL.iter().position(|w| *w == way).unwrap_or(0);
    let names = [tr("Diretta"), tr("Salto"), tr("Comando"), "SOCKS5", "HTTP"];
    let items: Vec<(String, &str)> = names.iter().zip(Way::ALL).map(|(n, w)| (n.to_string(), w.label())).collect();
    duck::segments(ui, p, &items, &mut i);
    if Way::ALL[i] != way {
        q.way = Way::ALL[i];
        // Con un salto scritto la strada sarebbe ancora quella.
        if q.way != Way::Jump {
            q.jump.clear();
        }
        if matches!(q.way, Way::Socks | Way::Http) && q.proxy.port == 0 {
            q.proxy.port = if q.way == Way::Socks { 1080 } else { 3128 };
        }
    }
    match q.way() {
        Way::Direct => {
            if let Some((g, b)) = o.base.filter(|b| b.1.way() != Way::Direct) {
                duck::caption(ui, p, &tf!("Passa da dove passa il gruppo «{}»: {}", g, b.way().label()));
            }
        }
        Way::Jump => line(ui, p, tr("Passa da (connessione salvata o utente@host:porta)"), |ui| {
            ui.horizontal(|ui| {
                let room = ui.available_width() - 100.0;
                ui.add_sized([room, 28.0], edit(&mut q.jump, tr("bastion, oppure io@bastion:22")));
                duck::combo("salti").width(72.0).selected_text(tr("scegli")).show_ui(ui, |ui| {
                    for s in o.jumps.iter().filter(|s| **s != q.name) {
                        if duck::option(ui, q.jump == *s, s).clicked() {
                            q.jump.clone_from(s);
                        }
                    }
                });
            });
        }),
        Way::Command => {
            line(ui, p, tr("Comando che porta al server"), |ui| drop(ui.add(edit(&mut q.proxy.command, "cloudflared access ssh --hostname %h").font(egui::TextStyle::Monospace))));
            duck::caption(ui, p, tr("%h è l'host, %p la porta, %r l'utente. Gira su questo computer, con i tuoi permessi."));
        }
        Way::Socks | Way::Http => {
            ui.horizontal_top(|ui| {
                let room = ui.available_width();
                ui.allocate_ui(vec2(room - 94.0, 0.0), |ui| line(ui, p, tr("Proxy"), |ui| drop(ui.add(edit(&mut q.proxy.host, "proxy.lan")))));
                line(ui, p, tr("Porta"), |ui| drop(ui.add_sized([86.0, 28.0], DragValue::new(&mut q.proxy.port).range(0..=65535).speed(0.1))));
            });
            ui.columns(2, |c| {
                line(&mut c[0], p, tr("Utente"), |ui| drop(ui.add(edit(&mut q.proxy.user, tr("facoltativo")))));
                line(&mut c[1], p, tr("Password"), |ui| drop(duck::secret(ui, edit(&mut q.proxy.password, tr("facoltativa")))));
            });
        }
    }
    ui.separator();
    number(ui, tr("Attesa massima perché il server risponda"), &mut q.patience, 1..=600, " s");
    number(ui, tr("Segnale di vita ogni (0 lo spegne)"), &mut q.keepalive, 0..=3600, " s");
    number(ui, tr("Segnali senza risposta prima di chiudere"), &mut q.keepalive_max, 1..=100, "");
}

fn session(ui: &mut Ui, p: &Palette, q: &mut Profile, o: &Options) {
    let from = |f: fn(&Profile) -> bool| o.base.filter(|b| f(b.1)).map(|b| b.0);
    toggle(ui, p, &mut q.clear, from(|b| b.clear), tr("Pulisci lo schermo dopo l'accesso"), "");
    toggle(ui, p, &mut q.quiet, from(|b| b.quiet), tr("Salta il messaggio di benvenuto"), tr("Avvisi e messaggio del giorno: si vede solo il prompt"));
    toggle(ui, p, &mut q.reuse, from(|b| b.reuse), tr("Un solo collegamento per più schede"), tr("La seconda scheda si apre subito, senza un altro accesso"));
    toggle(ui, p, &mut q.stay, from(|b| b.stay), tr("Riparti dall'ultima cartella"), "");
    toggle(ui, p, &mut q.x11, from(|b| b.x11), tr("Finestre X11 su questo computer"), tr("Serve un server X acceso: XQuartz su macOS, VcXsrv su Windows. Solo dove ti fidi."));
    toggle(ui, p, &mut q.agent, from(|b| b.agent), tr("Presta l'agente SSH al server"), tr("Da lì puoi collegarti ad altre macchine con le chiavi di questo computer. Chi amministra quel server può usarle finché sei collegato: solo dove ti fidi."));
    toggle(ui, p, &mut q.backspace_h, None, tr("Backspace invia Ctrl+H"), "");
    ui.separator();
    line(ui, p, tr("Nome del terminale"), |ui| drop(ui.add(edit(&mut q.term, "xterm-256color"))));
    line(ui, p, tr("Variabili d'ambiente, una per riga: il server deve accettarle"), |ui| {
        ui.add(TextEdit::multiline(&mut q.env).hint_text("LANG=it_IT.UTF-8").desired_rows(2).desired_width(f32::INFINITY).font(egui::TextStyle::Monospace));
    });
}

fn login(ui: &mut Ui, p: &Palette, q: &mut Profile) {
    line(ui, p, tr("Script all'accesso: ogni riga parte quando torna il prompt"), |ui| {
        ui.add(TextEdit::multiline(&mut q.script).hint_text("sudo -i\ncd /var/log").desired_rows(4).desired_width(f32::INFINITY).font(egui::TextStyle::Monospace));
    });
    if matches!(q.kind, Kind::Ssh | Kind::Telnet) { exit_script(ui, p, q); }
    steps(ui, p, &mut q.steps);
}

fn exit_script(ui: &mut Ui, p: &Palette, q: &mut Profile) {
    line(ui, p, tr("Script all’uscita (facoltativo)"), |ui| {
        ui.add(TextEdit::multiline(&mut q.exit_script).desired_rows(2).desired_width(f32::INFINITY).font(egui::TextStyle::Monospace));
    });
    if !q.exit_script.trim().is_empty() {
        ui.label(tr("Alla chiusura invia Ctrl+C. Senza un nuovo prompt riconosciuto salta lo script. Solo su shell fidate, senza segreti."));
    }
}

/// Buoni solo per apparati che non sanno fare di meglio.
fn weak(n: &str) -> bool {
    n.contains("cbc") || n.contains("sha1") || matches!(n, "ssh-rsa" | "ssh-dss")
}

fn algorithms(ui: &mut Ui, p: &Palette, q: &mut Profile) {
    toggle(ui, p, &mut q.pq_only, None, tr("Pretendi lo scambio di chiavi post-quantum"), tr("Senza, DuckTerm lo propone comunque per primo ma accetta anche quelli classici."));
    if !q.pq_only {
        toggle(ui, p, &mut q.legacy, None, tr("Algoritmi obsoleti, per apparati vecchi"), tr("Aggiunge SHA-1, CBC e 3DES. Solo su reti di cui ti fidi."));
    }
    ui.separator();
    let (all, now) = (crate::session::known(), crate::session::offered(q));
    let usual = crate::session::offered(&Profile { algs: Default::default(), ..q.clone() });
    let strict = q.pq_only;
    let a = &mut q.algs;
    let rows = [
        (tr("Scambio di chiavi"), all.kex, now.kex, usual.kex, &mut a.kex),
        (tr("Cifrari"), all.cipher, now.cipher, usual.cipher, &mut a.cipher),
        (tr("Controllo di integrità"), all.mac, now.mac, usual.mac, &mut a.mac),
        (tr("Chiave del server"), all.key, now.key, usual.key, &mut a.key),
        (tr("Compressione"), all.zip, now.zip, usual.zip, &mut a.zip),
    ];
    for (k, (title, all, now, usual, mine)) in rows.into_iter().enumerate() {
        ui.horizontal(|ui| {
            duck::caption(ui, p, title);
            if !mine.is_empty() && duck::small(ui, tr("Come sceglie DuckTerm")).clicked() {
                mine.clear();
            }
        });
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing = vec2(5.0, 5.0);
            for n in all.iter().filter(|n| k != 0 || !strict || now.contains(n) || usual.contains(n)) {
                let on = now.contains(n);
                let short = n.split('@').next().unwrap_or(n);
                let short = if all.iter().filter(|x| x.split('@').next() == Some(short)).count() > 1 { n } else { short };
                let c = if on { p.accent_text } else { p.label_3 };
                let b = egui::Button::new(RichText::new(short).monospace().size(10.5).color(c)).fill(if on { p.accent_soft } else { egui::Color32::TRANSPARENT }).stroke(egui::Stroke::new(1.0_f32, if on { p.accent } else { p.border })).corner_radius(duck::CONTROL);
                let mut r = ui.add(b);
                r.widget_info(|| egui::WidgetInfo::selected(egui::Role::CheckBox, true, on, n));
                if weak(n) {
                    r = r.on_hover_text(tr("Debole: solo per apparati vecchi"));
                }
                if r.clicked() {
                    let mut v: Vec<String> = all.iter().filter(|x| now.contains(x) != (*x == n)).cloned().collect();
                    // Tolto l'ultimo non resterebbe niente da proporre: si torna alla scelta solita.
                    if v.len() == usual.len() && v.iter().all(|x| usual.contains(x)) {
                        v.clear();
                    }
                    *mine = v;
                }
            }
        });
    }
}

pub fn kind_name(k: ForwardKind) -> &'static str {
    match k {
        ForwardKind::Local => tr("Locale"),
        ForwardKind::Remote => tr("Remoto"),
        ForwardKind::Dynamic => "SOCKS5",
    }
}

fn forwards(ui: &mut Ui, p: &Palette, list: &mut Vec<Forward>) {
    ui.horizontal(|ui| {
        ui.label(tr("Tunnel che si aprono con la connessione"));
        if duck::small(ui, tr("Aggiungi")).clicked() {
            list.push(Forward::default());
        }
    });
    if list.is_empty() {
        duck::caption(ui, p, tr("Nessuno. Si possono aprire anche a sessione avviata, dal tasto destro sulla scheda."));
    }
    let mut gone = None;
    for (i, f) in list.iter_mut().enumerate() {
        ui.horizontal_wrapped(|ui| {
            duck::combo(("inoltro", i)).width(70.0).selected_text(kind_name(f.kind)).show_ui(ui, |ui| {
                for k in [ForwardKind::Local, ForwardKind::Remote, ForwardKind::Dynamic] {
                    duck::choice(ui, &mut f.kind, k, kind_name(k));
                }
            });
            ui.add(duck::field(&mut f.bind).desired_width(82.0));
            ui.add(DragValue::new(&mut f.port).range(1..=65535).speed(0.1));
            if f.kind != ForwardKind::Dynamic {
                ui.label("→");
                ui.add(duck::field(&mut f.target).desired_width(100.0));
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
        ui.label(tr("Attendi un testo, poi scrivi"));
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
            ui.add(duck::field(&mut s.expect).hint_text(tr("aspetta")).desired_width(w));
            ui.add(duck::field(&mut s.send).hint_text(tr("invia")).desired_width(w));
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

    fn frame(f: &mut Form, ctx: &egui::Context, click: Option<egui::Pos2>) -> (Vec<(String, egui::Pos2)>, Option<Want>) {
        let mut want = None;
        let mut input = egui::RawInput::default();
        if let Some(pos) = click {
            input.events.push(egui::Event::PointerMoved(pos));
            for pressed in [true, false] {
                input.events.push(egui::Event::PointerButton { pos, button: egui::PointerButton::Primary, pressed, modifiers: Default::default() });
            }
        }
        let mut output = ctx.run_ui(input, |ui| {
            ui.set_width(390.0);
            want = fields(ui, f, &mut Look {
                p: &duck::palette(true), profiles: &[], default_shell: "", icons: Default::default(), teams: Default::default(), safe: &Safe::None,
                unlock_error: &None, folded: Default::default(), probes: &Default::default(), zones: &mut vec![],
            }, false);
        });
        output.textures_delta.clear();
        let labels = output.shapes.into_iter().filter_map(|s| match s.shape {
            egui::Shape::Text(t) => Some((t.galley.text().to_owned(), t.pos + t.galley.size() / 2.0)),
            _ => None,
        }).collect();
        (labels, want)
    }

    #[test]
    fn wizard_local_save() {
        let mut f = Form::new(Profile::default());
        f.blank();
        let ctx = egui::Context::default();
        for name in [tr("Locale"), tr("Continua"), tr("Continua"), tr("Salva")] {
            let (labels, _) = frame(&mut f, &ctx, None);
            let pos = labels.iter().find(|l| l.0 == name).unwrap_or_else(|| panic!("{name}: {labels:?}")).1;
            let (_, want) = frame(&mut f, &ctx, Some(pos));
            if name == tr("Salva") {
                assert!(matches!(want, Some(Want::Save(q)) if q.kind == Kind::Local && q.name == tr("Locale")));
            } else {
                assert!(want.is_none());
            }
        }
    }

    #[test]
    fn live_session_save_does_not_open_another_terminal() {
        let ctx = egui::Context::default();
        let mut f = Form::new(Profile::default());
        for kind in [Kind::Local, Kind::Ssh] {
            let mut q = Profile::of(kind);
            q.tags = vec!["lab".into()];
            if kind == Kind::Local {
                q.command = "/bin/bash -l".into();
                q.cwd = "/work".into();
                q.dressed = true;
            } else {
                q.host = "example.org".into();
            }
            f.blank();
            f.capture(q.clone());
            assert_eq!(f.tags, "lab");
            assert!(f.from.is_none());
            let (labels, _) = frame(&mut f, &ctx, None);
            assert!(!labels.iter().any(|l| l.0 == tr("Apri") || l.0 == tr("Salva e apri")));
            let pos = labels.iter().find(|l| l.0 == tr("Salva")).unwrap().1;
            let (_, want) = frame(&mut f, &ctx, Some(pos));
            q.dressed = false;
            q.name = q.title();
            assert!(matches!(want, Some(Want::Save(saved)) if saved == q));
        }
    }

    #[test]
    fn wizard_checks_host_before_review_and_keeps_details_on_back() {
        let ctx = egui::Context::default();
        let mut f = Form::new(Profile::default());
        let click = |f: &mut Form, label: &str| {
            let (labels, _) = frame(f, &ctx, None);
            let pos = labels.iter().find(|l| l.0 == label).unwrap().1;
            frame(f, &ctx, Some(pos)).1
        };
        click(&mut f, tr("Continua"));
        click(&mut f, tr("Continua"));
        assert!(f.stage == Stage::Details && f.error.is_some());
        f.p.host = "alice@example.org:2222".into();
        click(&mut f, tr("Continua"));
        assert!(f.stage == Stage::Review);
        f.p.way = Way::Jump;
        click(&mut f, tr("Indietro"));
        assert_eq!((f.p.user.as_str(), f.p.host.as_str(), f.p.port), ("alice", "example.org", 2222));
        click(&mut f, tr("Continua"));
        assert!(f.stage == Stage::Review);
        assert!(click(&mut f, tr("Salva e apri")).is_none());
        f.p.jump = "gateway".into();
        assert!(matches!(click(&mut f, tr("Salva e apri")), Some(Want::SaveOpen(q)) if q.name == "alice@example.org:2222"));
    }

    #[test]
    fn wizard_shell_picker_uses_detected_command_or_custom_path() {
        let ctx = egui::Context::default();
        let mut f = Form::new(Profile::of(Kind::Local));
        f.stage = Stage::Details;
        let click = |f: &mut Form, label: &str| {
            frame(f, &ctx, None);
            let (labels, _) = frame(f, &ctx, None);
            let pos = labels.iter().find(|l| l.0 == label).unwrap_or_else(|| panic!("{label}: {labels:?}")).1;
            frame(f, &ctx, Some(pos)).1
        };
        click(&mut f, tr("Predefinito"));
        if let Some((name, command)) = crate::session::local::shells().first() {
            click(&mut f, name);
            assert_eq!(&f.p.command, command);
            click(&mut f, name);
        }
        click(&mut f, tr("Altro…"));
        click(&mut f, tr("Continua"));
        assert!(f.stage == Stage::Details && f.error.is_some());
        f.p.command = "/bin/bash -l".into();
        click(&mut f, tr("Continua"));
        assert!(matches!(click(&mut f, tr("Salva")), Some(Want::Save(q)) if q.command == "/bin/bash -l"));
    }

    #[test]
    fn custom_shell_needs_an_executable() {
        let mut f = Form::new(Profile::of(Kind::Local));
        assert!(f.ready()); // shell predefinita
        f.p.command = "\"\" -l".into();
        assert!(!f.ready());
        f.p.command = "\"/my shell/bin/sh\" -l".into();
        assert!(f.ready());
    }

    #[test]
    fn local_startup_validation_and_copy() {
        let mut f = Form::new(Profile::of(Kind::Local));
        f.p.startup.enabled = true;
        assert!(!f.ready());
        f.p.startup.lines = "echo ok\necho \x1b".into();
        assert!(!f.ready());
        f.p.startup.lines = "pwd".into();
        f.p.command = "bash -c date".into();
        assert!(!f.ready());
        f.p.command = "/bin/bash -l".into();
        f.p.startup.restore = true;
        assert!(f.ready());
        f.copy(&f.p.clone(), &[]);
        assert_eq!(f.p.startup.lines, "pwd");
        assert!(!f.p.startup.restore && !f.p.startup.enabled);
    }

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
