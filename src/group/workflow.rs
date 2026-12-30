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

impl Group {
    pub(super) fn workflow_ui(&mut self, ui: &mut Ui, members: &[Member]) {
        let routes = self.routes();
        if !routes.is_empty() {
            ScrollArea::vertical()
                .id_salt("questions")
                .max_height(90.)
                .show(ui, |ui| {
                    for r in &routes {
                        let selected = routes.len() == 1 || self.choice.as_ref() == Some(r);
                        if ui
                            .selectable_label(selected, self.question_label(r))
                            .on_hover_text(&r.context)
                            .clicked()
                        {
                            self.choice = Some(r.clone());
                        }
                    }
                });
        }
        if self.workflow.stopped {
            ui.label(tr("Procedura interrotta"));
        }
        ui.collapsing(tr("Lotti e procedure"), |ui| {
            ScrollArea::vertical()
                .id_salt("procedures")
                .max_height(220.)
                .show(ui, |ui| {
                    if !self.runs.is_empty() {
                        ui.horizontal_wrapped(|ui| {
                            for (label, kind) in [
                                (tr("Solo falliti"), Selection::Failed),
                                (tr("Solo non raggiunti"), Selection::Unreached),
                                (tr("Solo diverse"), Selection::Different),
                            ] {
                                if ui.button(label).clicked() {
                                    self.prepare_selection(kind, members);
                                }
                            }
                        });
                        if self.workflow.confirm_selection {
                            let names = members
                                .iter()
                                .filter(|m| !self.excluded(m.tab, m.agent))
                                .map(|m| m.name.as_str())
                                .collect::<Vec<_>>();
                            ui.label(format!("{} · {}", names.len(), names.join(", ")));
                            if !self.busy() && ui.button(tr("Prepara comando")).clicked() {
                                self.input = self.runs.last().unwrap().command.clone();
                            }
                        }
                    }
                    let w = &self.workflow;
                    if !w.untouched.is_empty() {
                        let names = w
                            .snapshot
                            .iter()
                            .filter(|t| w.untouched.contains(&t.tab))
                            .map(|t| t.label.as_str())
                            .collect::<Vec<_>>();
                        ui.label(format!(
                            "{} ({}): {}",
                            tr("Non toccate"),
                            names.len(),
                            names.join(", ")
                        ));
                    }
                    if !self.busy()
                        && let Some(next) = w.queue.front()
                    {
                        let names = w
                            .snapshot
                            .iter()
                            .filter(|t| next.tabs.contains(&t.tab))
                            .map(|t| t.label.as_str())
                            .collect::<Vec<_>>();
                        ui.strong(format!(
                            "{} ({}): {}",
                            tr(next.phase),
                            names.len(),
                            names.join(", ")
                        ));
                        ui.monospace(&next.command);
                        ui.horizontal(|ui| {
                            if ui.button(tr("Conferma passo")).clicked() {
                                self.advance(members);
                            }
                            if ui.button(tr("Annulla")).clicked() {
                                self.workflow.stop();
                            }
                        });
                    } else if !self.busy() {
                        if !self.workflow.recovery.is_empty()
                            && !self.workflow.acted.is_empty()
                            && ui.button(tr("Prepara recupero")).clicked()
                        {
                            self.input = self.workflow.recovery.clone();
                            self.off = members
                                .iter()
                                .filter(|m| !self.workflow.acted.contains(&m.tab))
                                .map(|m| m.tab)
                                .collect();
                            self.workflow.confirm_selection = true;
                        }
                        let p = &mut self.workflow.draft;
                        ui.label(tr("Campione: 1 · poi lotti, ultimo ripetuto"));
                        ui.horizontal_wrapped(|ui| {
                            ui.add(TextEdit::singleline(&mut p.sizes).desired_width(90.));
                            ui.label(tr("Limite per jump host"));
                            ui.add(egui::DragValue::new(&mut p.per_jump).range(1..=999));
                            ui.label("{word} [a-zA-Z0-9_]");
                            ui.add(TextEdit::singleline(&mut p.word).desired_width(85.));
                            ui.label("{n}");
                            ui.add(egui::DragValue::new(&mut p.number));
                        });
                        for (label, value) in [
                            (tr("Prerequisiti"), &mut p.pre),
                            (tr("Azione"), &mut p.action),
                            (tr("Verifica finale"), &mut p.verify),
                            (tr("Recupero"), &mut p.recovery),
                        ] {
                            ui.horizontal(|ui| {
                                ui.label(label);
                                ui.text_edit_singleline(value);
                            });
                        }
                        ui.horizontal_wrapped(|ui| {
                            ui.label(tr("Riga attesa nei controlli"));
                            ui.text_edit_singleline(&mut p.expected);
                            ui.label(tr("Occorrenze minime"));
                            ui.add(egui::DragValue::new(&mut p.minimum).range(1..=999));
                        });
                        if ui.button(tr("Prepara lotti")).clicked() {
                            let plan = p.clone();
                            self.workflow.notice = !self.prepare_plan(&plan, members);
                        }
                        if self.workflow.notice {
                            ui.label(tr(
                                "Controlla parametri, destinatari e coppia prerequisiti/verifica",
                            ));
                        }
                    }
                    for (i, report) in self.workflow.reports.iter().enumerate().rev() {
                        ui.collapsing(format!("{} #{}", tr("Rapporto"), i + 1), |ui| {
                            ui.monospace(report);
                        });
                    }
                });
        });
    }
}
