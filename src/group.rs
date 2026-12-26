//! La shell comune di un gruppo: un comando a tutte le macchine, le risposte in un posto solo.

use std::collections::HashSet;
use std::sync::Arc;
use std::time::{Duration, Instant};

use alacritty_terminal::vte::ansi::Rgb;
use eframe::egui::text::{LayoutJob, TextFormat};
use eframe::egui::{self, Align, CentralPanel, Color32, FontId, Frame, Key, Layout, Margin, Panel, RichText, ScrollArea, TextEdit, Ui};

use crate::capture::{self, Outcome, Step};
use crate::duck::{self, Palette};
use crate::history::History;
use crate::schemes::Scheme;
use crate::session::Session;
use crate::term::{Shared, Status};
use crate::tint;

/// Un'esecuzione vecchia si può sempre ripetere; tenerle tutte no.
const KEEP: usize = 30;

/// Una sessione del gruppo, come la vede la shell comune.
pub struct Member<'a> {
    pub tab: u64,
    pub name: String,
    pub s: &'a Session,
    /// Sta mostrando (o ha in coda) una domanda: password, impronta.
    pub asking: bool,
}

pub enum State {
    Running,
    Waiting(String),
    Done(Outcome),
    /// Non eseguito, o sessione caduta a metà.
    Failed(String),
}

pub struct Machine {
    pub tab: u64,
    pub name: String,
    pub state: State,
    pub text: String,
    /// Dove comincia ogni riga, e quali righe segnalano un errore.
    starts: Vec<usize>,
    errors: Vec<usize>,
    shared: Arc<Shared>,
}

impl Machine {
    pub fn busy(&self) -> bool {
        matches!(self.state, State::Running | State::Waiting(_))
    }

    fn set(&mut self, text: String) {
        self.starts.clear();
        self.errors.clear();
        let mut at = 0;
        for (i, l) in text.split_inclusive('\n').enumerate() {
            self.starts.push(at);
            if capture::is_error(l.trim_end()) || tint::alarm(l) {
                self.errors.push(i);
            }
            at += l.len();
        }
        self.text = text;
    }

    fn line(&self, i: usize) -> &str {
        let to = self.starts.get(i + 1).copied().unwrap_or(self.text.len());
        self.text[self.starts[i]..to].trim_end_matches(['\n', '\r'])
    }

    /// Cosa dire della macchina oltre al suo testo.
    fn note(&self) -> Option<String> {
        match &self.state {
            State::Running => Some("… in corso".into()),
            State::Waiting(w) => Some(format!("… aspetta: {w}")),
            State::Failed(e) => Some(e.clone()),
            State::Done(Outcome::Nothing) => Some("nessun riscontro".into()),
            State::Done(_) if self.starts.is_empty() => Some("fatto".into()),
            State::Done(_) => None,
        }
    }

    /// Quante righe di testo e quante di nota mostra con questo filtro.
    fn shown(&self, f: Filter) -> (usize, bool) {
        let nothing = matches!(self.state, State::Done(Outcome::Nothing));
        match f {
            Filter::Useful if nothing => (0, false),
            Filter::All if nothing => (0, true),
            Filter::Errors => (self.errors.len(), matches!(self.state, State::Failed(_))),
            _ => (self.starts.len(), self.note().is_some()),
        }
    }
}

pub struct Run {
    pub command: String,
    pub machines: Vec<Machine>,
    started: Instant,
    took: Option<Duration>,
}

#[derive(Clone, Copy, PartialEq, Default)]
enum Filter {
    #[default]
    Useful,
    All,
    /// Le sole righe di errore, di tutte le macchine, una dopo l'altra.
    Errors,
}

#[derive(Default)]
pub struct Group {
    pub name: String,
    pub runs: Vec<Run>,
    input: String,
    history: Vec<String>,
    recall: usize,
    filter: Filter,
    off: HashSet<u64>,
    /// L'ultimo comando dato, da ricordare.
    pub ran: Option<String>,
}

pub enum Ask {
    /// Un comando rischioso: l'applicazione chiede conferma e poi chiama `run`.
    Confirm(String, usize),
    Go(u64),
    Disconnect,
    Connect,
    /// Tutte le console del gruppo in una finestra, e ritorno.
    Grid,
    Apart,
}

/// Quello che serve per disegnare la console.
pub struct Look<'a> {
    pub p: &'a Palette,
    pub scheme: &'a Scheme,
    pub hist: &'a History,
    pub size: f32,
    pub tint: bool,
    pub suggest: bool,
    /// Le console del gruppo sono già tutte in questa finestra.
    pub grid: bool,
}

impl Group {
    pub fn new(name: String) -> Self {
        Group { name, ..Default::default() }
    }

    pub fn busy(&self) -> bool {
        self.runs.last().is_some_and(|r| r.machines.iter().any(Machine::busy))
    }

    pub fn run(&mut self, command: &str, members: &[Member]) {
        let machines = members
            .iter()
            .filter(|m| !self.off.contains(&m.tab))
            .map(|m| {
                let shared = m.s.shared.clone();
                let full = m.s.screen.lock().mode().contains(alacritty_terminal::term::TermMode::ALT_SCREEN);
                let state = match shared.status() {
                    Status::Open if full => State::Failed("Occupata da un programma a tutto schermo".into()),
                    Status::Open => {
                        shared.run(&m.s.screen, command);
                        State::Running
                    }
                    Status::Connecting => State::Failed("Non ancora connessa".into()),
                    Status::Closed(_) => State::Failed("Sessione chiusa".into()),
                };
                Machine { tab: m.tab, name: m.name.clone(), state, text: String::new(), starts: vec![], errors: vec![], shared }
            })
            .collect();
        self.ran = Some(command.into());
        self.runs.push(Run { command: command.into(), machines, started: Instant::now(), took: None });
        if self.runs.len() > KEEP {
            self.runs.remove(0);
        }
        if self.history.last().is_none_or(|h| h != command) {
            self.history.push(command.into());
        }
        self.recall = self.history.len();
    }

    /// Fa avanzare le catture. Va chiamata anche quando la scheda non è visibile: i paginatori
    /// vanno fatti scorrere lo stesso.
    pub fn poll(&mut self) {
        let Some(run) = self.runs.last_mut() else { return };
        for m in run.machines.iter_mut().filter(|m| m.busy()) {
            let closed = matches!(m.shared.status(), Status::Closed(_));
            let step = m.shared.with_capture(|c| {
                let s = c.step();
                let text = if s == Step::Done || closed { c.text(s == Step::Done) } else { c.tail() };
                if s == Step::Pager {
                    c.touch();
                }
                (s, text)
            });
            let Some((step, text)) = step else {
                m.state = State::Failed("Interrotta da un altro comando".into());
                continue;
            };
            m.set(text);
            m.state = match step {
                Step::Done => State::Done(capture::judge(&run.command, &m.text)),
                _ if closed => State::Failed("La sessione si è chiusa durante il comando".into()),
                Step::Waiting(w) => State::Waiting(w),
                Step::Pager => {
                    m.shared.input(*b" ");
                    State::Running
                }
                Step::Running => State::Running,
            };
            if !m.busy() {
                m.shared.end_capture();
            }
        }
        if run.took.is_none() && !run.machines.iter().any(Machine::busy) {
            run.took = Some(run.started.elapsed());
        }
    }

    /// Una riga alle sole macchine ancora in corso: la password di sudo, una conferma.
    pub fn reply(&mut self, text: &str) {
        let Some(run) = self.runs.last_mut() else { return };
        for m in run.machines.iter_mut().filter(|m| m.busy()) {
            m.shared.with_capture(|c| c.touch());
            m.shared.input(format!("{text}\r"));
            m.state = State::Running;
        }
    }

    fn interrupt(&mut self) {
        if let Some(run) = self.runs.last_mut() {
            for m in run.machines.iter_mut().filter(|m| m.busy()) {
                m.shared.input(*b"\x03");
            }
        }
    }

    /// Smette di aspettare senza toccare le macchine.
    fn abandon(&mut self) {
        if let Some(run) = self.runs.last_mut() {
            for m in run.machines.iter_mut().filter(|m| m.busy()) {
                m.shared.end_capture();
                m.state = State::Failed("Non più seguita da qui: il comando può essere ancora in corso".into());
            }
        }
    }

    /// `unopened`: connessioni salvate del gruppo che non hanno ancora una scheda.
    pub fn show(&mut self, ui: &mut Ui, k: &Look, id: u64, members: &[Member], unopened: usize, grab: bool) -> Option<Ask> {
        let mut out = None;
        let p = k.p;
        // Sotto le console, che hanno già nome e stato nella testata, resta la sola riga dei comandi.
        let low = ui.available_height() < 330.0;
        let bar = Frame::new().fill(p.bg_sidebar).inner_margin(Margin::symmetric(14, if low { 4 } else { 8 }));
        Panel::top(egui::Id::unique(("macchine", id))).frame(bar).show(ui, |ui| {
            let title = if self.name.is_empty() { "Tutte le sessioni aperte" } else { &self.name };
            let n = members.iter().filter(|m| !self.off.contains(&m.tab)).count();
            let head = |ui: &mut Ui| {
                ui.label(RichText::new(title).size(14.0).strong());
                duck::caption(ui, p, &format!("il comando va a {n} di {}", members.len()));
            };
            let off = members.iter().filter(|m| matches!(m.s.shared.status(), Status::Closed(_))).count();
            let live = members.len() - off;
            let filter = &mut self.filter;
            let connect = |ui: &mut Ui, out: &mut Option<Ask>| {
                if live > 0 && ui.button(format!("Disconnetti ({live})")).on_hover_text("Chiude i collegamenti; il gruppo e le schede restano").clicked() {
                    *out = Some(Ask::Disconnect);
                }
                if live + off > 1 {
                    let (l, tip, a) = if k.grid { ("Schede", "Ogni console torna nella sua scheda", Ask::Apart) } else { ("Griglia", "Tutte le console insieme, in questa finestra", Ask::Grid) };
                    if ui.button(l).on_hover_text(tip).clicked() {
                        *out = Some(a);
                    }
                }
                if off + unopened > 0 {
                    let l = if off > 0 { "Ricollega" } else { "Apri" };
                    if ui.button(format!("{l} ({})", off + unopened)).on_hover_text("Collega tutte le macchine del gruppo che non lo sono").clicked() {
                        *out = Some(Ask::Connect);
                    }
                }
            };
            if ui.available_width() >= 760.0 {
                ui.horizontal(|ui| {
                    head(ui);
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        ui.selectable_value(filter, Filter::Errors, "Solo errori");
                        ui.selectable_value(filter, Filter::All, "Tutte");
                        ui.selectable_value(filter, Filter::Useful, "Solo con riscontro");
                        ui.separator();
                        connect(ui, &mut out);
                    });
                });
            } else {
                // In un riquadro stretto, o su un telefono, i comandi vanno a capo.
                ui.horizontal_wrapped(head);
                ui.horizontal_wrapped(|ui| {
                    ui.selectable_value(filter, Filter::Useful, "Solo con riscontro");
                    ui.selectable_value(filter, Filter::All, "Tutte");
                    ui.selectable_value(filter, Filter::Errors, "Solo errori");
                    connect(ui, &mut out);
                });
            }
            if low {
                return;
            }
            ScrollArea::vertical().max_height(92.0).show(ui, |ui| {
                ui.horizontal_wrapped(|ui| {
                    for m in members {
                        let on = !self.off.contains(&m.tab);
                        let (tone, tip) = match m.s.shared.status() {
                            _ if m.asking => (p.accent, "Aspetta una risposta"),
                            Status::Open => (p.green, "Connessa"),
                            Status::Connecting => (p.accent, "In connessione"),
                            Status::Closed(None) => (p.label_3, "Scollegata"),
                            Status::Closed(Some(_)) => (p.red, "Caduta"),
                        };
                        let tone = if on { tone } else { p.label_3 };
                        let r = duck::chip(ui, &if on { m.name.clone() } else { format!("{} (esclusa)", m.name) }, tone);
                        let r = r.interact(egui::Sense::click()).on_hover_text(format!("{tip}. Clic: includi o escludi. Doppio clic: apri la sua scheda."));
                        if r.double_clicked() {
                            out = Some(Ask::Go(m.tab));
                        } else if r.clicked() && !self.off.remove(&m.tab) {
                            self.off.insert(m.tab);
                        }
                    }
                });
            });
        });

        let busy = self.busy();
        let waiting: Vec<String> = match self.runs.last() {
            Some(r) => r.machines.iter().filter_map(|m| if let State::Waiting(w) = &m.state { Some(w.clone()) } else { None }).collect(),
            None => vec![],
        };
        let line = Frame::new().fill(p.bg_sidebar).inner_margin(Margin::symmetric(14, if low { 5 } else { 10 }));
        Panel::bottom(egui::Id::unique(("comando", id))).frame(line).show(ui, |ui| {
            ui.horizontal(|ui| {
                let secret = waiting.iter().any(|w| ["passw", "passphrase", "pin"].iter().any(|k| w.to_lowercase().contains(k)));
                let hint = if !waiting.is_empty() {
                    format!("Rispondi a chi aspetta ({}): {}", waiting.len(), waiting[0])
                } else if busy {
                    "In corso: quello che scrivi va alle macchine non ancora finite".into()
                } else {
                    "Comando per tutte le macchine".into()
                };
                ui.label(RichText::new(if busy { "…" } else { "❯" }).size(15.0).color(p.accent));
                let room = ui.available_width() - if busy { 236.0 } else { 116.0 };
                let edit = TextEdit::singleline(&mut self.input).hint_text(hint).password(secret).desired_width(room).margin(Margin::symmetric(8, 6)).font(egui::TextStyle::Monospace);
                let o = edit.show(ui);
                let r = o.response.response.clone();
                if k.suggest && !busy {
                    self.suggest(ui, k, &o, &r);
                }
                if grab {
                    r.request_focus();
                }
                let enter = r.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter));
                if r.has_focus() && !busy {
                    self.walk_history(ui);
                }
                let sent = duck::primary(ui, p, if busy { "Rispondi" } else { "Esegui" }).clicked() || enter;
                if sent {
                    r.request_focus();
                    // Una risposta può essere vuota (un Invio); un comando no.
                    if busy {
                        let t = zeroize::Zeroizing::new(std::mem::take(&mut self.input));
                        self.reply(&t);
                    } else if wipes(&self.input) {
                        self.input.clear();
                        self.runs.clear();
                    } else if !self.input.trim().is_empty() && !members.is_empty() {
                        let t = std::mem::take(&mut self.input);
                        if capture::risky(&t) {
                            out = Some(Ask::Confirm(t, members.iter().filter(|m| !self.off.contains(&m.tab)).count()));
                        } else {
                            self.run(&t, members);
                        }
                    }
                }
                if busy {
                    if ui.button("Ctrl+C").on_hover_text("Interrompe il comando sulle macchine non ancora finite").clicked() {
                        self.interrupt();
                    }
                    if ui.button("Lascia").on_hover_text("Smette di aspettare senza interrompere il comando").clicked() {
                        self.abandon();
                    }
                }
            });
        });

        let ground = rgb(k.scheme.bg);
        CentralPanel::default().frame(Frame::new().fill(ground).inner_margin(Margin::symmetric(14, 6))).show(ui, |ui| {
            if members.is_empty() && unopened == 0 {
                ui.add_space(30.0);
                ui.vertical_centered(|ui| {
                    ui.label("Nessuna sessione aperta in questo gruppo.");
                    duck::caption(ui, p, "Apri il gruppo dal menu Gruppi, oppure fai clic destro sulla linguetta di una sessione per aggiungerla.");
                });
            }
            self.console(ui, k, &mut out);
        });
        out
    }

    /// Una console sola: ogni riga dice prima da quale macchina arriva.
    fn console(&self, ui: &mut Ui, k: &Look, out: &mut Option<Ask>) {
        let font = FontId::monospace(k.size);
        let h = ui.ctx().fonts_mut(|f| f.row_height(&font));
        let f = self.filter;
        let sizes: Vec<usize> = self.runs.iter().map(|r| 3 + r.machines.iter().map(|m| m.shown(f)).map(|(n, note)| n + usize::from(note)).sum::<usize>()).collect();
        ui.spacing_mut().item_spacing.y = 0.0;
        let area = ScrollArea::both().auto_shrink(false).stick_to_bottom(true).show_rows(ui, h, sizes.iter().sum::<usize>().saturating_sub(1), |ui, seen| {
            let mut first = 0;
            for (r, n) in self.runs.iter().zip(&sizes) {
                for at in seen.start.max(first)..seen.end.min(first + n) {
                    row(ui, k, &font, r, at - first, *n, f, out);
                }
                first += n;
            }
        });
        if let Some(r) = self.runs.last() {
            let at = ui.interact(area.inner_rect, ui.scope_id().with("menu"), egui::Sense::hover());
            at.context_menu(|ui| {
                if ui.button("Copia le risposte").clicked() {
                    ui.ctx().copy_text(as_text(r));
                }
            });
        }
    }

    /// Il resto del comando dalla storia: freccia destra, o un clic.
    fn suggest(&mut self, ui: &Ui, k: &Look, o: &egui::text_edit::TextEditOutput, r: &egui::Response) {
        let place = format!("❯ {}", self.name);
        let Some(rest) = k.hist.complete(&place, &self.name, &self.input).map(str::to_string) else { return };
        let end = self.input.chars().count();
        if !r.has_focus() || o.cursor_range.is_some_and(|c| c.primary.index.0 != end) {
            return;
        }
        let at = o.galley_pos + egui::vec2(o.galley.size().x, 0.0);
        let g = ui.painter().layout_no_wrap(format!("{rest}  →"), egui::TextStyle::Monospace.resolve(ui.style()), k.p.label_3);
        let zone = egui::Rect::from_min_max(at, r.rect.max);
        ui.painter().with_clip_rect(zone.intersect(ui.clip_rect())).galley(at, g, k.p.label_3);
        let tapped = r.clicked() && r.interact_pointer_pos().is_some_and(|q| zone.contains(q));
        if tapped || ui.input(|i| i.key_pressed(Key::ArrowRight) || i.key_pressed(Key::End)) {
            self.input.push_str(&rest);
            let mut state = o.state.clone();
            let c = egui::text::CCursor::new(self.input.chars().count());
            state.cursor.set_char_range(Some(egui::text::CCursorRange::one(c)));
            state.store(ui.ctx(), r.id);
            ui.ctx().request_repaint();
        }
    }

    fn walk_history(&mut self, ui: &Ui) {
        let (up, down) = ui.input(|i| (i.key_pressed(Key::ArrowUp), i.key_pressed(Key::ArrowDown)));
        if up && self.recall > 0 {
            self.recall -= 1;
        } else if down && self.recall < self.history.len() {
            self.recall += 1;
        } else {
            return;
        }
        self.input = self.history.get(self.recall).cloned().unwrap_or_default();
    }
}

/// `clear` riguarda questa console: alle macchine non arriva, e su uno switch sarebbe un altro comando.
fn wipes(command: &str) -> bool {
    matches!(command.trim().to_ascii_lowercase().as_str(), "clear" | "cls")
}

fn tally(r: &Run) -> [usize; 4] {
    let mut n = [0; 4];
    for m in &r.machines {
        n[match m.state {
            State::Done(Outcome::Hit) => 0,
            State::Done(Outcome::Nothing) => 1,
            State::Done(Outcome::Error) | State::Failed(_) => 2,
            _ => 3,
        }] += 1;
    }
    n
}

fn rgb(c: Rgb) -> Color32 {
    Color32::from_rgb(c.r, c.g, c.b)
}

/// Un colore per macchina, lontano dal rosso degli errori.
fn own(s: &Scheme, i: usize) -> Color32 {
    rgb(s.ansi[[6, 5, 2, 4, 3, 14, 13, 10, 12, 11][i % 10]])
}

const NAME: usize = 18;

/// La riga `at` delle `n` di un'esecuzione: comando, risposte, riassunto, una riga vuota.
#[allow(clippy::too_many_arguments)]
fn row(ui: &mut Ui, k: &Look, font: &FontId, r: &Run, at: usize, n: usize, f: Filter, out: &mut Option<Ask>) {
    let mut job = LayoutJob::default();
    job.wrap.max_width = f32::INFINITY;
    let mut put = |t: &str, c: Color32| job.append(t, 0.0, TextFormat { font_id: font.clone(), color: c, ..Default::default() });
    let (fg, bg) = (rgb(k.scheme.fg), rgb(k.scheme.bg));
    let dim = bg.lerp_to_gamma(fg, 0.55);
    let mut owner = None;
    if at == 0 {
        put(&format!("❯ {}", r.command), k.p.accent_text);
    } else if at == n - 2 {
        let [hit, none, bad, run] = tally(r);
        let mut sep = "";
        for (n, l, c) in [(hit, "con riscontro", rgb(k.scheme.ansi[2])), (none, "senza", dim), (bad, "con errori", rgb(k.scheme.ansi[1])), (run, "in corso", k.p.accent_text)] {
            if n > 0 {
                put(sep, dim);
                put(&format!("{n} {l}"), c);
                sep = " · ";
            }
        }
        if let Some(t) = r.took {
            put(&format!("{sep}{:.1} s", t.as_secs_f32()), dim);
        }
    } else if at < n - 2 {
        let pad = r.machines.iter().map(|m| m.name.chars().count()).max().unwrap_or(0).min(NAME);
        let mut left = at - 1;
        for (i, m) in r.machines.iter().enumerate() {
            let (lines, note) = m.shown(f);
            let all = lines + usize::from(note);
            if left >= all {
                left -= all;
                continue;
            }
            let name: String = m.name.chars().take(NAME).collect();
            put(&format!("{name:pad$}"), own(k.scheme, i));
            put(" │ ", dim);
            if left < lines {
                let l = m.line(if f == Filter::Errors { m.errors[left] } else { left });
                let chars: Vec<char> = l.chars().collect();
                let mut spans = vec![];
                if k.tint {
                    tint::scan(&chars, &mut spans);
                }
                let mut from = 0;
                for (s, tone) in spans {
                    put(&chars[from..s.start].iter().collect::<String>(), fg);
                    put(&chars[s.clone()].iter().collect::<String>(), rgb(tone.of(k.scheme)));
                    from = s.end;
                }
                put(&chars[from..].iter().collect::<String>(), fg);
            } else {
                let c = match m.state {
                    State::Failed(_) => rgb(k.scheme.ansi[1]),
                    State::Running | State::Waiting(_) => k.p.accent_text,
                    State::Done(_) => dim,
                };
                put(&m.note().unwrap_or_default(), c);
            }
            owner = Some((m.tab, pad));
            break;
        }
    }
    let line = ui.add(egui::Label::new(job).wrap_mode(egui::TextWrapMode::Extend).selectable(true));
    if let Some((tab, pad)) = owner {
        let w = ui.ctx().fonts_mut(|f| f.glyph_width(font, 'M')) * pad as f32;
        let zone = egui::Rect::from_min_size(line.rect.min, egui::vec2(w, line.rect.height()));
        let name = ui.interact(zone, line.id.with("vai"), egui::Sense::click()).on_hover_cursor(egui::CursorIcon::PointingHand);
        if name.on_hover_text("Vai alla sua console").clicked() {
            *out = Some(Ask::Go(tab));
        }
    }
}

/// Per gli appunti: nome della macchina e sua risposta.
pub fn as_text(r: &Run) -> String {
    let mut s = format!("❯ {}\n", r.command);
    for m in &r.machines {
        let (lines, note) = m.shown(Filter::Useful);
        for i in 0..lines {
            s += &format!("{} │ {}\n", m.name, m.line(i));
        }
        if note {
            s += &format!("{} │ {}\n", m.name, m.note().unwrap_or_default());
        }
    }
    s
}

#[cfg(test)]
mod tests {
    use super::wipes;

    #[test]
    fn clear_wipes_only_alone() {
        assert!(wipes("clear") && wipes(" CLS "));
        assert!(!wipes("clear mac address-table") && !wipes("clear counters"));
    }
}
