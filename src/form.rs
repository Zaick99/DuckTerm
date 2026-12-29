//! L'elenco delle connessioni salvate, la creazione guidata in tre passaggi e la pagina con cui si
//! modificano. Una cosa alla volta: passando dall'una all'altra la pagina scorre di lato.

use crate::lang::tr;
use crate::tf;
use eframe::egui::{self, Align, CentralPanel, DragValue, Frame, Key, Layout, Margin, Panel, RichText, ScrollArea, Sense, TextEdit, Ui, vec2};

use crate::app::{Safe, Want, pics};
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
    ports: Option<Vec<(String, String)>>,
    error: Option<&'static str>,
    /// La connessione da cui si è copiata questa, finché non la si salva.
    copied: Option<String>,
    /// I dati dell'ultima prova del modulo: cambiati quelli, l'esito non vale più.
    tried: Option<Profile>,
    /// La connessione salvata che si sta modificando.
    pub from: Option<String>,
    focus: bool,
    /// Si vede il modulo, e non l'elenco.
    pub open: bool,
    /// La pagina vista per ultima, e da che lato è arrivata.
    turn: (u8, f32),
}

/// Un nome libero per la copia: «web1 (copia)», poi «web1 (copia 2)».
fn copy_name(name: &str, taken: &[Profile]) -> String {
    let base = name.rsplit_once(tr(" (copia")).filter(|x| x.1.ends_with(')')).map_or(name, |x| x.0);
    let nth = |n: usize| if n == 1 { tf!("{} (copia)", base) } else { tf!("{} (copia {})", base, n) };
    (1..).map(nth).find(|n| taken.iter().all(|q| q.name != *n)).unwrap_or_default()
}

impl Form {
    pub fn new(p: Profile) -> Self {
        Form { stage: Stage::Protocol, live: false, custom_shell: false, tags: p.tags.join(", "), p, filter: String::new(), more: false, page: 0, ports: None, error: None, copied: None, tried: None, from: None, focus: false, open: false, turn: (0, 1.0) }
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
        *self = Form { filter, focus: true, open: true, turn: self.turn, ..Form::new(Profile::default()) };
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

    /// Ci si sposta di pagina: torna quale, e da che lato arriva.
    fn turned(&mut self) -> (u8, f32) {
        let now = match self.stage {
            _ if !self.open => 0,
            Stage::Protocol => 1,
            Stage::Details => 2,
            Stage::Review => 3,
            Stage::Edit => 4,
        };
        if now != self.turn.0 {
            self.turn = (now, if now > self.turn.0 { 1.0 } else { -1.0 });
        }
        self.turn
    }

    /// Una pagina indietro; dalla prima si torna all'elenco.
    pub fn back(&mut self) {
        self.error = None;
        match self.stage {
            Stage::Details if !self.live => self.stage = Stage::Protocol,
            Stage::Review if !self.live => self.stage = Stage::Details,
            _ => self.open = false,
        }
    }

    /// Salvarla, ed eventualmente aprirla.
    fn try_save(&mut self, open: bool) -> Option<Want> {
        if !self.ready() {
            return None;
        }
        self.p.name = self.p.title();
        Some(if open { Want::SaveOpen(self.p.clone()) } else { Want::Save(self.p.clone()) })
    }

    fn try_open(&mut self) -> Option<Want> {
        if !self.ready() {
            return None;
        }
        // Aprendola dalla creazione guidata non resta un modulo a metà.
        self.open = self.stage == Stage::Edit;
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
    /// Tutti i gruppi, con la loro icona: sono quelli della pagina Gruppi.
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
    let (page, side) = f.turned();
    let pad = if ui.available_width() < 520.0 { 12.0 } else { 24.0 };
    let pad = ((ui.available_width() - 720.0) / 2.0).max(pad);
    // Le azioni restano in vista mentre i campi scorrono.
    if page > 1 {
        let frame = Frame::new().fill(k.p.bg_content).inner_margin(Margin::symmetric(0, 10));
        Panel::bottom(egui::Id::unique("azioni")).frame(frame).show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.add_space(pad);
                ui.vertical(|ui| {
                    ui.set_width((ui.available_width() - pad).max(120.0));
                    want = actions(ui, f, k);
                });
            });
        });
    }
    CentralPanel::default().frame(Frame::new().fill(k.p.bg_content)).show(ui, |ui| {
        ScrollArea::vertical().id_salt(("pagina", page)).auto_shrink(false).show(ui, |ui| {
            ui.horizontal_top(|ui| {
                ui.spacing_mut().item_spacing.x = 0.0;
                ui.add_space(pad);
                ui.vertical(|ui| {
                    ui.set_width((ui.available_width() - pad).max(120.0));
                    ui.spacing_mut().item_spacing = vec2(8.0, 6.0);
                    ui.add_space(10.0);
                    let from = motion::mark(ui);
                    let w = if page == 0 { saved(ui, f, k) } else { fields(ui, f, k, grab) };
                    want = want.take().or(w);
                    motion::enter(ui, egui::Id::unique("pagina delle connessioni"), u64::from(page), from, vec2(36.0 * side, 0.0), 0.0);
                    ui.add_space(24.0);
                });
            });
        });
    });
    want
}

fn tone(p: &Palette, v: Verdict) -> egui::Color32 {
    match v {
        Verdict::Good => p.green,
        Verdict::Asks => p.accent,
        Verdict::Bad => p.red,
    }
}

/// L'elenco: in cima la ricerca e il tasto per aggiungerne, sotto le connessioni in righe da due.
fn saved(ui: &mut Ui, f: &mut Form, k: &mut Look) -> Option<Want> {
    let p = k.p;
    let mut want = None;
    if !matches!(k.safe, Safe::Open(_)) || k.profiles.is_empty() {
        empty(ui, f, k);
        return None;
    }
    let count = k.profiles.iter().filter(|q| !q.off && q.kind != Kind::Local).count();
    let narrow = ui.available_width() < 560.0;
    let search = |ui: &mut Ui, f: &mut Form| {
        let wide = ui.available_width() - if narrow { 0.0 } else { 16.0 };
        ui.add(edit(&mut f.filter, tr("Cerca per nome, host o tag")).desired_width(wide));
    };
    if narrow {
        search(ui, f);
    }
    ui.horizontal(|ui| {
        ui.set_min_height(duck::HEIGHT);
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            if duck::primary_with(ui, p, Some('\u{ea60}'), tr("Nuova connessione")).clicked() {
                f.blank();
            }
            if count > 1 && duck::soft_with(ui, Some('\u{ea79}'), tr("Prova tutte")).on_hover_text(tr("Si collega a ognuna, guarda se risponde e chiude. Non esegue nulla")).clicked() {
                want = Some(Want::TestAll);
            }
            if !narrow {
                ui.with_layout(Layout::left_to_right(Align::Center), |ui| search(ui, f));
            }
        });
    });
    ui.add_space(6.0);
    let needle = f.filter.to_lowercase();
    let mut list: Vec<&Profile> = k.profiles.iter().filter(|q| q.matches_inventory(&needle)).collect();
    list.sort_by_key(|q| (q.group.is_empty(), q.group.to_lowercase(), q.group.clone()));
    if list.is_empty() {
        duck::caption(ui, p, tr("Nessun risultato"));
    }
    let named = list.iter().any(|q| !q.group.is_empty());
    let mut n = 0;
    for part in list.chunk_by(|a, b| a.group == b.group) {
        let group = part[0].group.as_str();
        // Cercando si vede tutto quello che si trova, anche nei gruppi chiusi.
        let open = !k.folded.contains(group) || !needle.is_empty();
        let turn = if named { head(ui, k, group, part.len(), open, &mut want) } else { 1.0 };
        duck::reveal(ui, ui.scope_id().with(("dentro", group)), turn, |ui| {
            // Lo spazio in cui la prima fila si solleva sotto il mouse.
            ui.add_space(4.0);
            duck::pairs(ui, |ui, wide| {
                for q in part {
                    let from = motion::mark(ui);
                    let w = entry(ui, f, k, q, wide);
                    motion::enter(ui, egui::Id::unique(("connessione", &q.name)), 0, from, vec2(0.0, 14.0), 0.03 * f64::from(n.min(10)));
                    n += 1;
                    want = w.or(want.take());
                }
            });
            ui.add_space(8.0);
        });
    }
    want
}

/// Ancora nessuna connessione: cosa sono, e il tasto per farne una.
fn empty(ui: &mut Ui, f: &mut Form, k: &Look) {
    let p = k.p;
    ui.vertical_centered(|ui| {
        ui.add_space(26.0);
        let wide = 5.0 * 54.0;
        let (r, _) = ui.allocate_exact_size(vec2(wide, 58.0), Sense::hover());
        for (n, kind) in [Kind::Telnet, Kind::Ssh, Kind::Local, Kind::Serial, Kind::Raw].into_iter().enumerate() {
            let from = motion::mark(ui);
            let at = egui::Rect::from_center_size(r.left_center() + vec2(54.0 * (n as f32 + 0.5), 0.0), egui::Vec2::splat(if n == 2 { 56.0 } else { 44.0 }));
            pics::art(ui, p, pics::kind(kind), at);
            motion::enter(ui, egui::Id::unique(("vuoto", n)), 0, from, vec2(0.0, 22.0), 0.06 * n as f64);
        }
        ui.add_space(12.0);
        ui.label(RichText::new(tr("Ancora nessuna connessione")).font(duck::display(17.0)));
        duck::caption(ui, p, if matches!(k.safe, Safe::Open(_)) { tr("Server, apparati di rete, porte seriali: una volta salvati si aprono con un clic.") } else { tr("La cassaforte cifrata si crea al primo salvataggio.") });
        if let Some(e) = k.unlock_error {
            ui.label(RichText::new(e).size(11.0).color(p.red));
        }
        ui.add_space(10.0);
        if duck::primary_with(ui, p, Some('\u{ea60}'), tr("Nuova connessione")).clicked() {
            f.blank();
        }
    });
}

/// La riga di un gruppo: un clic lo apre o lo chiude. Torna quanto è aperto adesso.
fn head(ui: &mut Ui, k: &mut Look, group: &str, count: usize, open: bool, want: &mut Option<Want>) -> f32 {
    let p = k.p;
    let id = ui.scope_id().with(("gruppo", group));
    let (r, resp) = ui.allocate_exact_size(vec2(ui.available_width(), duck::HEIGHT - 2.0), Sense::click());
    let name = if group.is_empty() { tr("Senza gruppo") } else { group };
    resp.widget_info(|| egui::WidgetInfo::selected(egui::Role::Button, true, open, name));
    ui.painter().rect_filled(r, duck::PANEL, p.bg_hover.gamma_multiply(duck::hover(ui, &resp)));
    let turn = motion::slide(ui.ctx(), id, f32::from(u8::from(open)), f32::from(u8::from(open)), 0.22, motion::out);
    duck::arrow(ui, r.left_center() + vec2(9.0, 0.0), turn, p.label_2);
    let mut in_ui = ui.new_child(egui::UiBuilder::new().max_rect(r.with_min_x(r.left() + 20.0)).layout(Layout::left_to_right(Align::Center)));
    if let Some(icon) = k.icons.get(group).filter(|i| !i.is_empty()) {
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
            ui.add(egui::Label::new(RichText::new(format!("{name}  {count}")).size(12.5).color(p.label_2)).truncate().selectable(false));
        });
    });
    if resp.clicked() {
        *want = Some(Want::Fold(group.into()));
    }
    duck::context(&resp, |ui| {
        if duck::item(ui, if open { '\u{eae7}' } else { '\u{ea70}' }, if open { tr("Chiudi nell'elenco") } else { tr("Mostra nell'elenco") }, "").clicked() {
            *want = Some(Want::Fold(group.into()));
        }
        if !group.is_empty() {
            if duck::item(ui, '\u{eb9e}', tr("Apri tutte"), "").clicked() {
                *want = Some(Want::OpenGroup(group.into()));
            }
            if duck::item(ui, '\u{eb2a}', tr("Icona del gruppo…"), "").clicked() {
                *want = Some(Want::GroupIcon(group.into()));
            }
        }
    });
    k.zones.push((group.into(), r.intersect(ui.clip_rect())));
    turn
}

fn entry(ui: &mut Ui, f: &mut Form, k: &mut Look, q: &Profile, wide: f32) -> Option<Want> {
    let p = k.p;
    let mut want = None;
    // Col dito trascinare l'elenco lo scorre.
    let sense = if duck::PHONE { Sense::click() } else { Sense::click_and_drag() };
    let (r, mut resp, over) = duck::card(ui, p, vec2(wide, 70.0), f.from.as_ref() == Some(&q.name) && f.open, &q.name, sense);
    k.zones.push((q.group.clone(), r.intersect(ui.clip_rect())));
    if resp.drag_started() {
        want = Some(Want::Drag(q.name.clone()));
    }
    let knob = egui::Rect::from_center_size(r.right_center() - vec2(28.0, 0.0), vec2(32.0, 16.0));
    let mut side = ui.new_child(egui::UiBuilder::new().id_salt(("acceso", &q.name)).max_rect(knob));
    side.spacing_mut().interact_size = knob.size();
    let tip = if q.off { tr("Spenta: il gruppo si apre senza di lei") } else { tr("Spegnila per lasciarla fuori dal gruppo senza cancellarla") };
    if duck::switch(&mut side, p, !q.off, 16.0, &q.name).on_hover_text(tip).clicked() {
        want = Some(Want::Switch(q.name.clone()));
    }
    let go = egui::Rect::from_center_size(knob.left_center() - vec2(24.0, 0.0), egui::Vec2::splat(30.0));
    let play = ui.interact(go, ui.scope_id().with(("avvia", &q.name)), Sense::click()).on_hover_cursor(egui::CursorIcon::PointingHand);
    play.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, format!("{} {}", tr("Apri"), q.name)));
    let hot = duck::hover(ui, &play);
    ui.painter().circle_filled(go.center(), 14.0 + hot, p.bg_pressed.gamma_multiply(over.max(hot)).lerp_to_gamma(p.accent, hot));
    ui.painter().text(go.center() + vec2(1.0, 0.0), egui::Align2::CENTER_CENTER, '\u{eb2c}', duck::glyph(14.0), p.label_3.lerp_to_gamma(p.accent, over).lerp_to_gamma(p.on_accent, hot));
    if play.on_hover_text(tr("Apri")).clicked() {
        want = Some(Want::Open(q.clone()));
    }
    let mut dim = ui.new_child(egui::UiBuilder::new().id_salt(("riga", &q.name)).max_rect(r));
    if q.off {
        dim.set_opacity(0.45);
    }
    let tile = egui::Rect::from_center_size(r.left_center() + vec2(35.0, 0.0), egui::Vec2::splat(42.0 + 2.0 * over));
    face(&dim, p, q, tile);
    let mut text = egui::Rect::from_min_max(egui::pos2(tile.right() + 12.0, r.top() + 17.0), egui::pos2(go.left() - 6.0, r.bottom() - 8.0));
    if let Some(x) = k.probes.get(&q.name) {
        let at = egui::pos2(text.min.x + 4.0, r.top() + 26.0);
        match &x.end {
            Some((v, say)) => {
                duck::mark(ui, at, 8.0, tone(p, *v));
                resp = resp.on_hover_text(say);
            }
            // Dipinta soltanto: messa come elemento riporterebbe qui la riga dopo.
            None => egui::Spinner::new().paint_at(ui, egui::Rect::from_center_size(at, vec2(10.0, 10.0))),
        }
        text.min.x += 14.0;
    }
    let mut at = dim.new_child(egui::UiBuilder::new().max_rect(text).layout(Layout::top_down(Align::Min)));
    at.spacing_mut().item_spacing.y = 3.0;
    at.add(egui::Label::new(RichText::new(q.inventory_label()).size(13.5)).truncate().selectable(false));
    at.add(egui::Label::new(RichText::new(format!("{} · {}", q.kind.label(), q.place())).size(11.0).color(p.label_2)).truncate().selectable(false));
    if resp.clicked() {
        f.show(q.clone());
    }
    duck::context(&resp, |ui| {
        let (off, remote) = (q.off, q.kind != Kind::Local);
        let hit = duck::quick(ui, &[
            ('\u{eb2c}', tr("Apri"), "", true),
            ('\u{ea73}', tr("Modifica"), "", true),
            ('\u{ebcc}', tr("Copia"), "", true),
            ('\u{ea79}', tr("Prova"), "", remote),
        ]);
        match hit {
            Some(0) => want = Some(Want::Open(q.clone())),
            Some(1) => f.show(q.clone()),
            Some(2) => f.copy(q, k.profiles),
            Some(_) => want = Some(Want::Test(q.clone(), q.name.clone())),
            None => {}
        }
        if duck::item(ui, '\u{f0425}', if off { tr("Accendi") } else { tr("Spegni") }, "").clicked() {
            want = Some(Want::Switch(q.name.clone()));
        }
        ui.separator();
        if duck::item_danger(ui, '\u{ea81}', tr("Elimina…"), "").clicked() {
            want = Some(Want::Delete(q.name.clone()));
        }
    });
    want
}

/// La faccia di una connessione: la sua icona, o l'illustrazione del suo tipo.
fn face(ui: &Ui, p: &Palette, q: &Profile, r: egui::Rect) {
    if glyphs::tone(ui.ctx(), &q.icon).is_some() {
        ui.painter().rect_filled(r, r.height() * 0.24, p.over);
        glyphs::paint(ui, &q.icon, r.shrink(r.height() * 0.2));
    } else {
        pics::art(ui, p, pics::kind(q.kind), r);
    }
}

pub fn line(ui: &mut Ui, p: &Palette, label: &str, add: impl FnOnce(&mut Ui)) {
    ui.vertical(|ui| {
        ui.spacing_mut().item_spacing.y = 3.0;
        duck::caption(ui, p, label);
        add(ui);
    });
}

pub fn edit<'a>(s: &'a mut String, hint: &'a str) -> TextEdit<'a> {
    duck::field(s).hint_text(hint).desired_width(f32::INFINITY).margin(Margin::symmetric(10, 8))
}

/// Chi entra, e con cosa. Vero se si è premuto Invio.
pub fn access(ui: &mut Ui, p: &Palette, q: &mut Profile) -> bool {
    // Le tendine alte quanto i campi che hanno accanto.
    ui.spacing_mut().interact_size.y = duck::HEIGHT + 3.0;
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
    // Le tendine alte quanto i campi che hanno accanto.
    ui.spacing_mut().interact_size.y = duck::HEIGHT + 3.0;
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
                        ui.add_sized([86.0, 32.0], DragValue::new(&mut f.p.port).range(0..=65535).speed(0.1));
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

/// In testa al modulo: la freccia per tornare e a che punto si è, o di quale connessione si parla.
fn heading(ui: &mut Ui, f: &mut Form, p: &Palette) {
    ui.horizontal(|ui| {
        let (r, resp) = ui.allocate_exact_size(egui::Vec2::splat(36.0), Sense::click());
        resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, tr("Indietro")));
        let k = duck::hover(ui, &resp);
        ui.painter().circle_filled(r.center(), 16.0, p.bg_pressed.gamma_multiply(0.5 + 0.5 * k));
        let c = r.center() - vec2(1.0 + 2.0 * k, 0.0);
        ui.painter().line(vec![c + vec2(3.0, -5.0), c - vec2(2.0, 0.0), c + vec2(3.0, 5.0)], egui::Stroke::new(1.8_f32, p.label.lerp_to_gamma(p.accent, k)));
        if resp.on_hover_text(tr("Indietro")).on_hover_cursor(egui::CursorIcon::PointingHand).clicked() {
            f.back();
        }
        if f.stage == Stage::Edit {
            let (r, _) = ui.allocate_exact_size(egui::Vec2::splat(48.0), Sense::hover());
            face(ui, p, &f.p, r);
            ui.add_space(4.0);
            ui.vertical(|ui| {
                ui.spacing_mut().item_spacing.y = 3.0;
                ui.add_space(5.0);
                let name = if f.p.name.is_empty() { tr("Senza nome").to_owned() } else { f.p.name.clone() };
                ui.add(egui::Label::new(RichText::new(name).font(duck::display(17.0))).truncate());
                ui.add(egui::Label::new(RichText::new(format!("{} · {}", f.p.kind.label(), f.p.place())).size(11.5).color(p.label_2)).truncate());
            });
            return;
        }
        let title = match f.stage {
            Stage::Protocol => tr("Che cosa vuoi collegare?"),
            Stage::Details => tr("Dettagli della connessione"),
            _ => tr("Dai un nome e salvala"),
        };
        ui.add(egui::Label::new(RichText::new(title).font(duck::display(17.0))).wrap());
    });
    let at = match f.stage {
        Stage::Protocol => 0,
        Stage::Details => 1,
        Stage::Review => 2,
        Stage::Edit => return,
    };
    ui.add_space(6.0);
    ui.vertical_centered(|ui| duck::steps(ui, p, &[tr("Tipo"), tr("Dettagli"), tr("Nome e gruppo")], at));
    ui.add_space(6.0);
}

/// Cosa fa un tipo di connessione, in poche parole.
fn about(k: Kind) -> &'static str {
    match k {
        Kind::Ssh => tr("Server Linux e apparati, su un canale cifrato"),
        Kind::Telnet => tr("Switch e router di una volta, senza cifratura"),
        Kind::Serial => tr("La porta console, via USB o COM"),
        Kind::Raw => tr("Una porta TCP qualsiasi, così com'è"),
        Kind::Local => tr("Una shell su questo computer"),
    }
}

/// Il primo passo: i tipi a riquadri, in righe da due. Sceglierne uno porta avanti.
fn kinds(ui: &mut Ui, f: &mut Form, p: &Palette) {
    let mut pick = None;
    ui.add_space(4.0);
    duck::pairs(ui, |ui, wide| {
        let last = Kind::ALL.len() - 1;
        for (n, &kind) in Kind::ALL.iter().enumerate() {
            // L'ultima, se è da sola nella riga, la prende tutta.
            let wide = if n == last && n % 2 == 0 && ui.max_rect().width() > wide { 2.0 * wide + duck::GAP } else { wide };
            let from = motion::mark(ui);
            let (r, resp, k) = duck::card(ui, p, vec2(wide, 96.0), kind == f.p.kind, kind.label(), Sense::click());
            let art = egui::Rect::from_center_size(r.left_center() + vec2(48.0, 0.0), egui::Vec2::splat(64.0 + 5.0 * k));
            pics::art(ui, p, pics::kind(kind), art);
            let room = r.right() - art.right() - 38.0;
            ui.painter().text(egui::pos2(r.left() + 96.0, r.center().y - 13.0), egui::Align2::LEFT_CENTER, kind.label(), duck::display(15.0), p.label);
            let mut job = egui::text::LayoutJob::simple(about(kind).into(), egui::FontId::proportional(11.5), p.label_2, room);
            job.wrap.max_rows = 2;
            let g = ui.painter().layout_job(job);
            ui.painter().galley(egui::pos2(r.left() + 96.0, r.center().y + 1.0), g, p.label_2);
            let c = r.right_center() - vec2(18.0 - 4.0 * k, 0.0);
            ui.painter().line(vec![c + vec2(-2.5, -5.0), c + vec2(2.5, 0.0), c + vec2(-2.5, 5.0)], egui::Stroke::new(1.8_f32, p.label_3.lerp_to_gamma(p.accent, k)));
            motion::enter(ui, egui::Id::unique(("tipo", n)), 0, from, vec2(0.0, 18.0), 0.05 * n as f64);
            if resp.clicked() {
                pick = Some(kind);
            }
        }
    });
    if let Some(kind) = pick {
        if kind != f.p.kind {
            // Non trascinare credenziali o script da un protocollo all'altro.
            f.blank();
            f.p = Profile::of(kind);
        }
        f.stage = Stage::Details;
        f.focus = true;
    }
}

/// Il gruppo si sceglie fra quelli che ci sono; uno nuovo si crea nella pagina Gruppi e si torna qui.
fn group_pick(ui: &mut Ui, f: &mut Form, k: &Look) -> Option<Want> {
    let mut want = None;
    let shown = if f.p.group.is_empty() { tr("Nessun gruppo") } else { f.p.group.as_str() }.to_owned();
    ui.scope(|ui| {
        ui.spacing_mut().interact_size.y = duck::HEIGHT + 2.0;
        duck::combo("gruppo").width(ui.available_width()).height(320.0).selected_text(shown).show_ui(ui, |ui| {
            duck::menu_padding(ui);
            if duck::option_with(ui, f.p.group.is_empty(), tr("Nessun gruppo"), Some(&duck::sign('\u{f00ad}'))).clicked() {
                f.p.group.clear();
            }
            for (g, icon) in &k.icons {
                let lead = |ui: &Ui, r: egui::Rect| {
                    if !glyphs::paint(ui, icon, r) {
                        duck::sign('\u{ebd2}')(ui, r);
                    }
                };
                let r = duck::option_with(ui, f.p.group == *g, g, Some(&lead));
                let r = match k.teams.get(g).filter(|t| !t.about.is_empty()) {
                    Some(t) => r.on_hover_text(&t.about),
                    None => r,
                };
                if r.clicked() {
                    f.p.group.clone_from(g);
                }
            }
            ui.separator();
            if duck::item(ui, '\u{ea60}', tr("Nuovo gruppo…"), "").clicked() {
                want = Some(Want::NewGroup);
            }
        });
    });
    want
}

/// Icona, nome, gruppo, ambiente e tag.
fn identity(ui: &mut Ui, f: &mut Form, k: &Look) -> Option<Want> {
    let p = k.p;
    let mut want = None;
    ui.horizontal_top(|ui| {
        line(ui, p, tr("Icona"), |ui| {
            let (r, resp) = ui.allocate_exact_size(egui::Vec2::splat(duck::HEIGHT + 4.0), Sense::click());
            resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, tr("Icona")));
            let over = duck::hover(ui, &resp);
            ui.painter().rect(r, duck::PANEL, p.bg_field, egui::Stroke::new(1.0_f32, p.border.lerp_to_gamma(p.accent, over)), egui::StrokeKind::Inside);
            if !glyphs::paint(ui, &f.p.icon, r.shrink(8.0 - over)) {
                ui.painter().text(r.center(), egui::Align2::CENTER_CENTER, '\u{ea60}', duck::glyph(15.0), p.label_2.lerp_to_gamma(p.accent, over));
            }
            if resp.on_hover_text(tr("L'icona all'inizio della scheda")).on_hover_cursor(egui::CursorIcon::PointingHand).clicked() {
                want = Some(Want::Icon);
            }
        });
        line(ui, p, tr("Nome per salvarla"), |ui| {
            let hint = f.p.title();
            let r = ui.add(edit(&mut f.p.name, &hint));
            if f.stage == Stage::Review && std::mem::take(&mut f.focus) {
                r.request_focus();
            }
        });
    });
    line(ui, p, tr("Gruppo"), |ui| want = group_pick(ui, f, k).or(want.take()));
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
    want
}

fn fields(ui: &mut Ui, f: &mut Form, k: &mut Look, grab: bool) -> Option<Want> {
    let p = k.p;
    let was = f.p.clone();
    ui.spacing_mut().item_spacing.y = 10.0;
    if f.from.is_some() && k.profiles.contains(&f.p) {
        f.stage = Stage::Edit;
        f.live = false;
    }
    let stage = f.stage;
    heading(ui, f, p);
    // Con un clic si è già altrove: la pagina di prima non va più disegnata.
    if f.stage != stage || !f.open {
        ui.ctx().request_repaint();
        return None;
    }
    if stage == Stage::Protocol {
        kinds(ui, f, p);
        return None;
    }
    let mut want = None;
    if stage != Stage::Review {
        let enter = duck::section(ui, p, '\u{eb2d}', if stage == Stage::Edit { tr("Collegamento") } else { f.p.kind.label() }, |ui| {
            if stage == Stage::Edit {
                protocol(ui, f, p);
            }
            details(ui, f, p, grab, k.default_shell)
        });
        if enter && stage == Stage::Edit {
            want = f.try_open();
        } else if enter && f.details_ready() {
            f.stage = Stage::Review;
            f.focus = true;
        }
    } else {
        // Cosa si sta per salvare.
        let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 84.0), Sense::hover());
        ui.painter().rect(r, duck::CARD, p.accent_soft, egui::Stroke::new(1.0_f32, duck::alpha(p.accent, 0x60)), egui::StrokeKind::Inside);
        let tile = egui::Rect::from_center_size(r.left_center() + vec2(44.0, 0.0), egui::Vec2::splat(56.0));
        face(ui, p, &f.p, tile);
        let target = match f.p.kind {
            Kind::Local if f.p.command.is_empty() => tr("Predefinito").to_owned(),
            Kind::Local => f.p.command.clone(),
            Kind::Serial => format!("{} · {}", f.p.device, f.p.baud),
            _ => format!("{} · {} {}", f.p.host, tr("Porta"), f.p.port),
        };
        let note = if f.live { tr("La sessione resta aperta.") } else { f.p.kind.label() };
        for (text, size, y, c) in [(target.as_str(), 14.5, -10.0, p.label), (note, 11.5, 11.0, p.label_2)] {
            let g = duck::line(ui, text, size, c, r.right() - tile.right() - 28.0);
            ui.painter().galley(tile.right_center() + vec2(14.0, y - g.size().y / 2.0), g, c);
        }
    }
    if stage != Stage::Details {
        let w = duck::section(ui, p, '\u{ea66}', tr("Nome e gruppo"), |ui| identity(ui, f, k));
        want = want.or(w);
    }
    if stage != Stage::Details && f.p.kind != Kind::Local {
        duck::section(ui, p, '\u{eb51}', tr("Avanzate"), |ui| {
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
        });
    }
    if f.p != was {
        f.error = None;
    }
    want
}

/// In fondo alla pagina, sempre in vista: cosa farne, e com'è andata la prova.
fn actions(ui: &mut Ui, f: &mut Form, k: &mut Look) -> Option<Want> {
    let p = k.p;
    let mut want = None;
    let (review, details) = (f.stage == Stage::Review, f.stage == Stage::Details);
    // Quella salvata che si sta modificando, anche mentre le si cambia nome.
    let mine = f.from.clone().filter(|n| k.profiles.iter().any(|q| q.name == *n));
    if mine.is_some() {
        f.copied = None;
    }
    let same = k.profiles.contains(&f.p);
    if let Some(e) = f.error {
        let from = motion::mark(ui);
        ui.label(RichText::new(e).color(p.red));
        motion::enter(ui, ui.scope_id().with("errore"), 0, from, vec2(-10.0, 0.0), 0.0);
    } else if let Some(from) = &f.copied {
        duck::caption(ui, p, &tf!("Copia di «{}», non ancora salvata: cambia quello che serve e premi Salva.", from));
    }
    want = probe(ui, f, k, same).or(want);
    // Su uno schermo stretto i tasti vanno a capo, invece di uscirne.
    ui.horizontal_wrapped(|ui| {
        if details && f.live {
            if duck::primary(ui, p, tr("Continua")).clicked() && f.details_ready() {
                f.stage = Stage::Review;
                f.focus = true;
            }
            return;
        }
        if details {
            // Adesso e basta, o da ritrovare anche la prossima volta.
            if duck::primary_with(ui, p, Some('\u{eb4b}'), tr("Salva e avvia…")).on_hover_text(tr("Prima scegli nome e gruppo, poi si apre")).clicked() && f.details_ready() {
                f.stage = Stage::Review;
                f.focus = true;
            }
            if duck::soft_with(ui, Some('\u{eb2c}'), tr("Avvia subito")).on_hover_text(tr("Apre la finestra senza salvare la connessione")).clicked() {
                want = f.try_open();
            }
        } else if review {
            if !f.live && duck::primary_with(ui, p, Some('\u{eb2c}'), tr("Salva e avvia")).clicked() {
                want = f.try_save(true);
            }
            let save = if f.live { duck::primary_with(ui, p, Some('\u{eb4b}'), tr("Salva")) } else { duck::soft_with(ui, Some('\u{eb4b}'), tr("Salva")) };
            if save.clicked() {
                want = f.try_save(false);
            }
        } else {
            // Il tasto pieno è ciò che manca: salvare se si è cambiato qualcosa, se no aprirla.
            if same {
                if duck::primary_with(ui, p, Some('\u{eb2c}'), tr("Apri")).clicked() {
                    want = f.try_open();
                }
            } else {
                if duck::primary_with(ui, p, Some('\u{eb4b}'), tr("Salva")).clicked() {
                    want = f.try_save(false);
                }
                if duck::soft_with(ui, Some('\u{eb2c}'), tr("Salva e avvia")).clicked() {
                    want = f.try_save(true);
                }
            }
        }
        if f.p.kind != Kind::Local && duck::soft_with(ui, Some('\u{ea79}'), tr("Prova")).on_hover_text(tr("Si collega con questi dati, guarda se funziona e chiude. Non esegue nulla")).clicked()
            && f.ready()
        {
            let saved = k.profiles.contains(&f.p);
            f.tried = Some(f.p.clone());
            want = Some(Want::Test(f.p.clone(), if saved { f.p.name.clone() } else { String::new() }));
        }
        if let Some(name) = &mine {
            if duck::soft_with(ui, Some('\u{ebcc}'), tr("Copia")).on_hover_text(tr("Riempie un modulo nuovo con questi dati: cambi quello che serve e lo salvi")).clicked() {
                let q = f.p.clone();
                f.copy(&q, k.profiles);
            }
            if duck::danger_with(ui, p, Some('\u{ea81}'), tr("Elimina…")).clicked() {
                want = Some(Want::Delete(name.clone()));
            }
            if !same {
                duck::chip(ui, tr("Non ancora salvate"), p.accent);
            }
        }
    });
    want
}

/// L'esito dell'ultima prova, o l'impronta da guardare.
fn probe(ui: &mut Ui, f: &Form, k: &Look, saved: bool) -> Option<Want> {
    let p = k.p;
    let mut want = None;
    let x = if saved { k.probes.get(&f.p.name) } else { k.probes.get("").filter(|_| f.tried.as_ref().is_some_and(|q| same_door(q, &f.p))) }?;
    if let Some(a) = &x.ask {
        Frame::new().fill(p.bg_field_alt).stroke(egui::Stroke::new(1.0_f32, if a.danger { p.red } else { p.separator })).corner_radius(duck::CARD).inner_margin(12).show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.label(RichText::new(&a.title).size(13.5).strong());
            let most = ui.ctx().content_rect().height() * 0.35;
            ScrollArea::vertical().id_salt("impronta").max_height(most).show(ui, |ui| duck::ask_text(ui, &a.text));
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
        let from = motion::mark(ui);
        ui.push_id(("pagina", page), |ui| match page {
            0 => road(ui, p, q, o),
            1 => session(ui, p, q, o),
            2 => login(ui, p, q),
            3 => algorithms(ui, p, q),
            _ => forwards(ui, p, &mut q.forwards),
        });
        motion::enter(ui, ui.scope_id().with("opzioni"), page as u64, from, vec2(18.0, 0.0), 0.0);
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
        // Un secondo dopo: le animazioni sono finite e ogni cosa è al suo posto.
        let now = ctx.input(|i| i.time) + 1.0;
        let mut input = egui::RawInput { time: Some(now), screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, vec2(600.0, 2000.0))), ..Default::default() };
        if let Some(pos) = click {
            input.events.push(egui::Event::PointerMoved(pos));
            for pressed in [true, false] {
                input.events.push(egui::Event::PointerButton { pos, button: egui::PointerButton::Primary, pressed, modifiers: Default::default() });
            }
        }
        let mut output = ctx.run_ui(input, |ui| {
            want = show(ui, f, &mut Look {
                p: &duck::palette(true), profiles: &[], default_shell: "", icons: [("lab".to_owned(), String::new())].into(), teams: Default::default(), safe: &Safe::None,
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

    fn context() -> egui::Context {
        let ctx = egui::Context::default();
        duck::install(&ctx);
        ctx
    }

    fn click(f: &mut Form, ctx: &egui::Context, label: &str) -> Option<Want> {
        frame(f, ctx, None);
        let (labels, _) = frame(f, ctx, None);
        let pos = labels.iter().rev().find(|l| l.0 == label).unwrap_or_else(|| panic!("{label}: {labels:?}")).1;
        frame(f, ctx, Some(pos)).1
    }

    #[test]
    fn the_list_opens_the_wizard_and_back_returns() {
        let (ctx, mut f) = (context(), Form::new(Profile::default()));
        assert!(click(&mut f, &ctx, tr("Nuova connessione")).is_none());
        assert!(f.open && f.stage == Stage::Protocol);
        click(&mut f, &ctx, "Telnet");
        assert!(f.stage == Stage::Details && f.p.kind == Kind::Telnet && f.p.port == 23);
        f.p.host = "switch".into();
        f.back();
        // Lo stesso tipo di prima non butta ciò che si è scritto.
        click(&mut f, &ctx, "Telnet");
        assert_eq!(f.p.host, "switch");
        f.back();
        f.back();
        assert!(!f.open);
    }

    #[test]
    fn details_offer_to_start_now_or_to_save_first() {
        let (ctx, mut f) = (context(), Form::new(Profile::default()));
        f.blank();
        click(&mut f, &ctx, "SSH");
        assert!(click(&mut f, &ctx, tr("Avvia subito")).is_none() && f.error.is_some());
        f.p.host = "example.org".into();
        assert!(matches!(click(&mut f, &ctx, tr("Avvia subito")), Some(Want::Open(q)) if q.host == "example.org"));
        // Avviata: tornando alle connessioni si trova l'elenco.
        assert!(!f.open);
        f.open = true;
        assert!(click(&mut f, &ctx, tr("Salva e avvia…")).is_none());
        assert!(f.stage == Stage::Review);
        assert!(matches!(click(&mut f, &ctx, tr("Salva e avvia")), Some(Want::SaveOpen(q)) if q.name == q.title()));
    }

    #[test]
    fn the_group_comes_from_the_groups_page() {
        let (ctx, mut f) = (context(), Form::new(Profile::default()));
        f.blank();
        f.stage = Stage::Review;
        f.p.host = "example.org".into();
        click(&mut f, &ctx, tr("Nessun gruppo"));
        click(&mut f, &ctx, "lab");
        assert_eq!(f.p.group, "lab");
        click(&mut f, &ctx, "lab");
        assert!(matches!(click(&mut f, &ctx, tr("Nuovo gruppo…")), Some(Want::NewGroup)));
    }

    #[test]
    fn wizard_local_save() {
        let (ctx, mut f) = (context(), Form::new(Profile::default()));
        f.blank();
        assert!(click(&mut f, &ctx, tr("Locale")).is_none());
        assert!(click(&mut f, &ctx, tr("Salva e avvia…")).is_none());
        assert!(matches!(click(&mut f, &ctx, tr("Salva")), Some(Want::Save(q)) if q.kind == Kind::Local && q.name == tr("Locale")));
    }

    #[test]
    fn live_session_save_does_not_open_another_terminal() {
        let ctx = context();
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
            assert!(!labels.iter().any(|l| [tr("Apri"), tr("Avvia subito"), tr("Salva e avvia")].contains(&l.0.as_str())));
            let want = click(&mut f, &ctx, tr("Salva"));
            q.dressed = false;
            q.name = q.title();
            assert!(matches!(want, Some(Want::Save(saved)) if saved == q));
        }
    }

    #[test]
    fn wizard_checks_host_before_review_and_keeps_details_on_back() {
        let (ctx, mut f) = (context(), Form::new(Profile::default()));
        f.blank();
        click(&mut f, &ctx, "SSH");
        click(&mut f, &ctx, tr("Salva e avvia…"));
        assert!(f.stage == Stage::Details && f.error.is_some());
        f.p.host = "alice@example.org:2222".into();
        click(&mut f, &ctx, tr("Salva e avvia…"));
        assert!(f.stage == Stage::Review);
        f.p.way = Way::Jump;
        f.back();
        assert_eq!((f.p.user.as_str(), f.p.host.as_str(), f.p.port), ("alice", "example.org", 2222));
        click(&mut f, &ctx, tr("Salva e avvia…"));
        assert!(f.stage == Stage::Review);
        assert!(click(&mut f, &ctx, tr("Salva e avvia")).is_none());
        f.p.jump = "gateway".into();
        assert!(matches!(click(&mut f, &ctx, tr("Salva e avvia")), Some(Want::SaveOpen(q)) if q.name == "alice@example.org:2222"));
    }

    #[test]
    fn wizard_shell_picker_uses_detected_command_or_custom_path() {
        let ctx = context();
        let mut f = Form::new(Profile::of(Kind::Local));
        (f.stage, f.open) = (Stage::Details, true);
        click(&mut f, &ctx, tr("Predefinito"));
        if let Some((name, command)) = crate::session::local::shells().first() {
            click(&mut f, &ctx, name);
            assert_eq!(&f.p.command, command);
            click(&mut f, &ctx, name);
        }
        click(&mut f, &ctx, tr("Altro…"));
        click(&mut f, &ctx, tr("Salva e avvia…"));
        assert!(f.stage == Stage::Details && f.error.is_some());
        f.p.command = "/bin/bash -l".into();
        click(&mut f, &ctx, tr("Salva e avvia…"));
        assert!(matches!(click(&mut f, &ctx, tr("Salva")), Some(Want::Save(q)) if q.command == "/bin/bash -l"));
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
