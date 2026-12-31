use super::*;
use std::collections::{HashMap, VecDeque};

#[derive(Clone, Copy, PartialEq)]
pub enum Selection {
    Failed,
    Unreached,
    Different,
}

#[derive(Clone)]
pub struct Procedure {
    pub pre: String,
    pub action: String,
    pub verify: String,
    pub recovery: String,
    pub sizes: String,
    pub per_jump: usize,
    pub word: String,
    pub number: u32,
    pub expected: String,
    pub minimum: usize,
}
impl Default for Procedure {
    fn default() -> Self {
        Self {
            pre: String::new(),
            action: String::new(),
            verify: String::new(),
            recovery: String::new(),
            sizes: "4,15".into(),
            per_jump: 4,
            word: String::new(),
            number: 1,
            expected: String::new(),
            minimum: 1,
        }
    }
}

impl Procedure {
    fn expand(&self, s: &str) -> Option<String> {
        if s.chars().any(char::is_control)
            || (s.contains("{word}")
                && (self.word.is_empty()
                    || !self
                        .word
                        .bytes()
                        .all(|b| b.is_ascii_alphanumeric() || b == b'_')))
        {
            return None;
        }
        Some(
            s.replace("{word}", &self.word)
                .replace("{n}", &self.number.to_string()),
        )
    }
}

struct Batch {
    tabs: Vec<u64>,
    phase: &'static str,
    command: String,
    check: bool,
}
#[derive(Default)]
pub(super) struct Workflow {
    pub(super) confirm_selection: bool,
    pub(super) open: bool,
    /// Il dialogo si è appena chiuso: la tastiera torna alla riga dei comandi.
    pub(super) back: bool,
    /// Appena aperto: si comincia dall'azione.
    fresh: bool,
    /// Il rapporto che si sta leggendo.
    reading: Option<usize>,
    draft: Procedure,
    queue: VecDeque<Batch>,
    snapshot: Vec<Target>,
    untouched: Vec<u64>,
    current: Option<Batch>,
    stopped: bool,
    expected: String,
    minimum: usize,
    recovery: String,
    acted: HashSet<u64>,
    reports: Vec<String>,
    notice: bool,
    recorded: HashSet<u64>,
}
impl Workflow {
    pub(super) fn toggle(&mut self) {
        self.open = !self.open;
        self.fresh = self.open;
    }
    pub(super) fn reset_run(&mut self) {
        self.stop();
        self.confirm_selection = false;
        self.untouched.clear();
        self.acted.clear();
        self.current = None;
        self.stopped = false;
    }
    pub(super) fn stop(&mut self) {
        if self.current.is_some() || !self.queue.is_empty() {
            self.stopped = true;
            self.queue.clear();
        }
    }
    pub(super) fn record(&mut self, run: &Run) {
        let Some(batch) = &self.current else { return };
        let mut lines = String::new();
        let mut stop = false;
        let mut pending = false;
        for m in &run.machines {
            if self.recorded.contains(&m.tab) {
                continue;
            }
            let status = match &m.state {
                State::Waiting(_) | State::Running => {
                    pending = true;
                    continue;
                }
                State::Done(Outcome::Hit | Outcome::Nothing) => {
                    // A declared check may use a literal threshold on a device without OSC.
                    // Ordinary output by itself must never authorize the next step.
                    if batch.check && !self.expected.trim().is_empty() {
                        if m.text
                            .lines()
                            .filter(|l| l.trim() == self.expected.trim())
                            .count()
                            >= self.minimum.max(1)
                        {
                            tr("Riscontri")
                        } else {
                            stop = true;
                            tr("Verifica fallita")
                        }
                    } else if m.completion == Some(Completion::Osc133D(Some(0))) {
                        "OSC 133 D · 0"
                    } else {
                        stop = true;
                        tr("Esito non verificato")
                    }
                }
                State::Uncertain => {
                    stop = true;
                    tr("Tempo scaduto · esito incerto")
                }
                State::Failed(reason) => {
                    stop = true;
                    reason.as_str()
                }
                _ => {
                    stop = true;
                    tr("Verifica fallita")
                }
            };
            self.recorded.insert(m.tab);
            lines.push_str(&format!(
                "{} · {} · {} · {}\n",
                tr(batch.phase),
                batch.command,
                m.name,
                status
            ));
        }
        if stop {
            self.stop();
        }
        if let Some(report) = self.reports.last_mut() {
            report.push_str(&lines);
        }
        if !pending {
            self.current = None;
        }
    }
}

impl Group {
    pub fn prepare_selection(&mut self, kind: Selection, members: &[Member]) -> usize {
        let Some(run) = self.runs.last() else {
            return 0;
        };
        let mut selected = HashSet::new();
        for (i, m) in run.machines.iter().enumerate() {
            let include = match kind {
                Selection::Failed => matches!(m.state, State::Done(Outcome::Error)),
                Selection::Unreached => !m.sent,
                Selection::Different => run.set.as_ref().is_some_and(|(c, done)| {
                    c.blocks
                        .iter()
                        .skip(usize::from(c.odd() != done.len()))
                        .any(|b| b.who.iter().any(|&j| done[j] == i))
                }),
            };
            if include {
                selected.insert(m.tab);
            }
        }
        if kind == Selection::Unreached {
            selected.extend(self.untouched());
        }
        self.workflow.stop();
        self.workflow.confirm_selection = true;
        self.off = members
            .iter()
            .filter(|m| !selected.contains(&m.tab))
            .map(|m| m.tab)
            .collect();
        members.iter().filter(|m| selected.contains(&m.tab)).count()
    }
    pub fn untouched(&self) -> &[u64] {
        &self.workflow.untouched
    }
    pub fn report(&self) -> &str {
        self.workflow.reports.last().map_or("", String::as_str)
    }

    pub fn prepare_plan(&mut self, p: &Procedure, members: &[Member]) -> bool {
        if self.busy()
            || p.action.trim().is_empty()
            || p.per_jump == 0
            || p.minimum == 0
            || p.pre.trim().is_empty() != p.verify.trim().is_empty()
        {
            return false;
        }
        let Ok(sizes) = p
            .sizes
            .split(',')
            .map(|v| v.trim().parse::<usize>())
            .collect::<Result<Vec<_>, _>>()
        else {
            return false;
        };
        if sizes.contains(&0) || sizes.is_empty() {
            return false;
        }
        let (Some(pre), Some(action), Some(verify), Some(recovery), Some(expected)) = (
            p.expand(&p.pre),
            p.expand(&p.action),
            p.expand(&p.verify),
            p.expand(&p.recovery),
            p.expand(&p.expected),
        ) else {
            return false;
        };
        let mut remaining: Vec<_> = members.iter().filter(|m| !self.excluded(m.tab, m.agent)).collect();
        if remaining.is_empty() {
            return false;
        }
        let mut queue = VecDeque::new();
        let untouched = remaining.iter().map(|m| m.tab).collect();
        let mut sizes = std::iter::once(1)
            .chain(sizes.iter().copied())
            .chain(std::iter::repeat(*sizes.last().unwrap()));
        while !remaining.is_empty() {
            let limit = sizes.next().unwrap();
            let mut tabs = vec![];
            let mut counts = HashMap::new();
            remaining.retain(|m| {
                let jump = m.s.profile.jump.trim();
                let n = counts.entry(jump.to_string()).or_insert(0);
                if tabs.len() >= limit || (!jump.is_empty() && *n >= p.per_jump) {
                    return true;
                }
                *n += 1;
                tabs.push(m.tab);
                false
            });
            for (phase, command, check) in [
                ("Prerequisiti", &pre, true),
                ("Azione", &action, false),
                ("Verifica finale", &verify, true),
            ] {
                if !command.trim().is_empty() {
                    queue.push_back(Batch {
                        tabs: tabs.clone(),
                        phase,
                        command: command.clone(),
                        check,
                    });
                }
            }
        }
        let snapshot = self.targets(members);
        let w = &mut self.workflow;
        w.queue = queue;
        w.snapshot = snapshot;
        w.untouched = untouched;
        w.current = None;
        w.stopped = false;
        w.expected = expected;
        w.minimum = p.minimum;
        w.recovery = recovery;
        w.acted.clear();
        if w.reports.len() >= KEEP {
            w.reports.remove(0);
        }
        w.reports.push(String::new());
        true
    }
    // Ogni transizione richiede un clic sulla singola anteprima, anche fra due lotti.
    pub fn advance(&mut self, members: &[Member]) -> bool {
        if self.busy() || self.workflow.current.is_some() || self.workflow.stopped {
            return false;
        }
        let Some(batch) = self.workflow.queue.pop_front() else {
            return false;
        };
        let now = self.targets(members);
        if now != self.workflow.snapshot
            || now.iter().any(|t| batch.tabs.contains(&t.tab) && !t.ready)
        {
            self.workflow.stopped = true;
            self.workflow.queue.clear();
            return false;
        }
        self.dispatch(&batch.command, members, Some(&batch.tabs));
        let w = &mut self.workflow;
        for m in &self.runs.last().unwrap().machines {
            if m.sent {
                w.untouched.retain(|&t| t != m.tab);
                if !batch.check {
                    w.acted.insert(m.tab);
                }
            }
        }
        for t in &mut w.snapshot {
            if batch.tabs.contains(&t.tab) {
                t.typed = t.typed.wrapping_add(1);
            }
        }
        w.recorded.clear();
        w.current = Some(batch);
        true
    }
}

#[cfg(test)]
impl Group {
    pub(crate) fn typed(&self) -> &str {
        &self.input
    }
    pub(crate) fn action(&self) -> &str {
        &self.workflow.draft.action
    }
    pub(crate) fn open_procedures(&mut self) {
        self.workflow.toggle();
    }
}

impl Group {
    pub(super) fn workflow_ui(&mut self, ui: &mut Ui, p: &Palette, members: &[Member]) {
        let routes = self.routes();
        if !routes.is_empty() {
            ScrollArea::vertical().id_salt("questions").max_height(90.).show(ui, |ui| {
                ui.spacing_mut().interact_size.y = 26.0;
                for r in &routes {
                    let selected = routes.len() == 1 || self.choice.as_ref() == Some(r);
                    if duck::option(ui, selected, &self.question_label(r)).on_hover_text(&r.context).clicked() {
                        self.choice = Some(r.clone());
                    }
                }
            });
        }
        if self.workflow.stopped {
            duck::chip(ui, tr("Procedura interrotta"), p.red);
        }
        if !self.busy() && !self.workflow.queue.is_empty() {
            self.step(ui, p, members);
        }
        if self.workflow.open {
            self.procedures(ui, p, members);
        }
    }

    /// Un dialogo come gli altri: nella console coprirebbe le risposte.
    fn procedures(&mut self, ui: &Ui, p: &Palette, members: &[Member]) {
        let ctx = ui.ctx().clone();
        let mut open = true;
        let r = duck::modal("procedure").frame(pics::dialog_frame(&ctx.global_style())).show(&ctx, |ui| {
            let room = ctx.content_rect().size();
            ui.set_width((room.x - 60.0).clamp(240.0, 620.0));
            ui.spacing_mut().item_spacing.y = 10.0;
            pics::hero(ui, p, pics::Art::Many, tr("Lotti e procedure"), tr("Un comando alla volta, prima su una macchina e poi a gruppi: ogni passo lo confermi tu."));
            ScrollArea::vertical().id_salt("procedures").max_height((room.y - 250.0).max(140.0)).show(ui, |ui| {
                ui.spacing_mut().item_spacing = egui::vec2(duck::GAP, duck::GAP);
                ui.spacing_mut().interact_size.y = duck::HEIGHT;
                if self.busy() {
                    duck::chip(ui, tr("in corso"), p.accent);
                } else {
                    if !self.runs.is_empty() {
                        open &= !self.again(ui, p, members);
                    }
                    open &= !self.plan(ui, p, members);
                }
                let w = &mut self.workflow;
                for (i, report) in w.reports.iter().enumerate().rev().filter(|(_, r)| !r.is_empty()) {
                    let mut shown = w.reading == Some(i);
                    let was = shown;
                    let title = format!("{} #{}", tr("Rapporto"), i + 1);
                    duck::fold_section(ui, p, '\u{ea85}', &title, report.lines().last().unwrap_or_default(), &mut shown, |ui| duck::code(ui, p, report.trim_end(), false, 160.0));
                    if shown != was {
                        w.reading = shown.then_some(i);
                    }
                }
            });
            duck::answers(ui, |ui| open &= !duck::soft(ui, tr("Chiudi")).clicked());
        });
        self.workflow.open = open && !r.should_close();
        self.workflow.back = !self.workflow.open;
        self.workflow.fresh = !self.workflow.open;
    }

    /// Ripetere l'ultimo comando solo su alcune.
    fn again(&mut self, ui: &mut Ui, p: &Palette, members: &[Member]) -> bool {
        let mut done = false;
        duck::section(ui, p, '\u{eb37}', tr("Ripeti l'ultimo comando"), |ui| {
            ui.horizontal_wrapped(|ui| {
                for (label, kind) in [(tr("Solo falliti"), Selection::Failed), (tr("Solo non raggiunti"), Selection::Unreached), (tr("Solo diverse"), Selection::Different)] {
                    if duck::soft(ui, label).clicked() {
                        self.prepare_selection(kind, members);
                    }
                }
            });
            if self.workflow.confirm_selection {
                let names = members.iter().filter(|m| !self.excluded(m.tab, m.agent)).map(|m| m.name.as_str()).collect::<Vec<_>>();
                duck::caption(ui, p, &format!("{} · {}", names.len(), names.join(", ")));
                if !self.busy() && !names.is_empty() {
                    duck::answers(ui, |ui| {
                        if duck::primary(ui, p, tr("Prepara comando")).clicked() {
                            self.input = self.runs.last().map(|r| r.command.clone()).unwrap_or_default();
                            done = true;
                        }
                    });
                }
            }
        });
        done
    }

    /// Il prossimo passo: cosa parte, dove, e un clic per ognuno.
    fn step(&mut self, ui: &mut Ui, p: &Palette, members: &[Member]) {
        let w = &self.workflow;
        let Some(next) = w.queue.front() else { return };
        let names = |tabs: &[u64]| {
            let l = w.snapshot.iter().filter(|t| tabs.contains(&t.tab)).map(|t| t.label.as_str()).collect::<Vec<_>>();
            (l.len(), l.join(", "))
        };
        let ((n, to), (left, rest)) = (names(&next.tabs), names(&w.untouched));
        let (mut go, mut stop) = (false, false);
        ui.add_space(4.0);
        ui.horizontal(|ui| {
            duck::chip(ui, &format!("{} ({n})", tr(next.phase)), p.accent).on_hover_text(&to);
            if left > 0 {
                duck::caption(ui, p, &format!("{}: {left}", tr("Non toccate"))).on_hover_text(rest);
            }
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                go = duck::small_primary(ui, p, tr("Conferma passo")).clicked();
                stop = duck::small(ui, tr("Annulla")).clicked();
                ui.add(egui::Label::new(RichText::new(&to).size(11.5).color(p.label_2)).truncate());
            });
        });
        duck::code(ui, p, &next.command, true, 56.0);
        ui.add_space(4.0);
        if go {
            self.advance(members);
        } else if stop {
            self.workflow.stop();
        }
    }

    /// Vero se c'è qualcosa di pronto, da confermare nella console.
    fn plan(&mut self, ui: &mut Ui, p: &Palette, members: &[Member]) -> bool {
        let w = &mut self.workflow;
        let (mut recover, mut prepare) = (false, false);
        duck::section(ui, p, '\u{ea85}', tr("Nuova procedura"), |ui| {
            let line = |ui: &mut Ui, wide: f32, label: &str, add: &mut dyn FnMut(&mut Ui)| {
                ui.allocate_ui(egui::vec2(wide, 0.0), |ui| {
                    ui.vertical(|ui| {
                        ui.set_width(wide);
                        ui.spacing_mut().item_spacing.y = 4.0;
                        duck::caption(ui, p, label);
                        add(ui);
                    });
                });
            };
            let text = |ui: &mut Ui, s: &mut String| ui.add(duck::field(s).font(egui::TextStyle::Monospace).desired_width(f32::INFINITY));
            let fresh = &mut w.fresh;
            let d = &mut w.draft;
            let mut fields = [
                (tr("Prerequisiti"), &mut d.pre),
                (tr("Azione"), &mut d.action),
                (tr("Verifica finale"), &mut d.verify),
                (tr("Recupero"), &mut d.recovery),
                (tr("Riga attesa nei controlli"), &mut d.expected),
                (tr("Campione: 1 · poi lotti, ultimo ripetuto"), &mut d.sizes),
            ];
            let each = if ui.available_width() < 430.0 { 1 } else { 2 };
            for pair in fields.chunks_mut(each) {
                ui.columns(each, |c| {
                    for (ui, (label, value)) in c.iter_mut().zip(pair) {
                        line(ui, ui.available_width(), label, &mut |ui| {
                            let r = text(ui, value);
                            if label == &tr("Azione") && std::mem::take(fresh) {
                                r.request_focus();
                            }
                        });
                    }
                });
            }
            let number = |ui: &mut Ui, v: egui::DragValue| drop(ui.add_sized([84.0, duck::HEIGHT], v));
            ui.add_space(4.0);
            ui.with_layout(Layout::left_to_right(Align::Min).with_main_wrap(true), |ui| {
                line(ui, 130.0, tr("Occorrenze minime"), &mut |ui| number(ui, egui::DragValue::new(&mut d.minimum).range(1..=999)));
                line(ui, 150.0, tr("Limite per jump host"), &mut |ui| number(ui, egui::DragValue::new(&mut d.per_jump).range(1..=999)));
                line(ui, 150.0, "{word} [a-zA-Z0-9_]", &mut |ui| drop(text(ui, &mut d.word)));
                line(ui, 90.0, "{n}", &mut |ui| number(ui, egui::DragValue::new(&mut d.number)));
            });
            if w.notice {
                duck::warning(ui, p, tr("Controlla parametri, destinatari e coppia prerequisiti/verifica"));
            }
            duck::answers(ui, |ui| {
                prepare = duck::primary(ui, p, tr("Prepara lotti")).clicked();
                if !w.recovery.is_empty() && !w.acted.is_empty() {
                    recover = duck::soft(ui, tr("Prepara recupero")).clicked();
                }
            });
        });
        if recover {
            self.input = self.workflow.recovery.clone();
            self.off = members.iter().filter(|m| !self.workflow.acted.contains(&m.tab)).map(|m| m.tab).collect();
            self.workflow.confirm_selection = true;
        }
        if prepare {
            let plan = self.workflow.draft.clone();
            self.workflow.notice = !self.prepare_plan(&plan, members);
        }
        recover || prepare && !self.workflow.notice
    }
}
