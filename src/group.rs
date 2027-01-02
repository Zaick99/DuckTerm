//! La shell comune di un gruppo: un comando a tutte le macchine, le risposte in un posto solo.

use crate::lang::tr;
use crate::tf;
use std::collections::HashSet;
use std::sync::Arc;
use std::time::{Duration, Instant};

use alacritty_terminal::vte::ansi::Rgb;
use eframe::egui::text::{LayoutJob, TextFormat};
use eframe::egui::{self, Align, CentralPanel, Color32, FontId, Frame, Key, Layout, Margin, Panel, RichText, ScrollArea, TextEdit, Ui};

use crate::capture::{self, Outcome, Step};
use crate::compare::{self, Compared};
use crate::digest::{self, Digest, Ink};
use crate::app::pics;
use crate::duck::{self, Palette};
use crate::history::History;
use crate::schemes::Scheme;
use crate::session::Session;
use crate::term::{Shared, Status};
use crate::tint;
use crate::view::View;
use unicode_width::{UnicodeWidthChar, UnicodeWidthStr};

/// Un'esecuzione vecchia si può sempre ripetere; tenerle tutte no.
const KEEP: usize = 30;
mod workflow;
pub use workflow::{Procedure, Selection};

/// Una sessione del gruppo, come la vede la shell comune.
pub struct Member<'a> {
    pub tab: u64,
    pub name: String,
    pub s: &'a Session,
    /// Sta mostrando (o ha in coda) una domanda: password, impronta.
    pub asking: bool,
    /// Dentro c'è un agente.
    pub agent: bool,
}

const WATCH: Duration = Duration::from_secs(120);

pub enum State {
    /// La scadenza non implica che il programma sia terminato.
    Uncertain,
    Running,
    Waiting(String),
    Done(Outcome),
    /// Non eseguito, o sessione caduta a metà.
    Failed(String),
}

/// Indizi del terminale, non prove di successo né autorizzazioni.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Completion {
    Heuristic,
    Osc133D(Option<i32>),
}

pub struct Machine {
    agent: bool,
    sent: bool,
    context: String,
    pub completion: Option<Completion>,
    pub deadline: Instant,
    pub tab: u64,
    pub name: String,
    pub state: State,
    pub text: String,
    /// Dove comincia ogni riga, e quali righe segnalano un errore.
    starts: Vec<usize>,
    /// Quanti caratteri ha ogni riga.
    long: Vec<u32>,
    errors: Vec<usize>,
    shared: Arc<Shared>,
    claim: Option<crate::term::Claim>,
    /// Il comando esegue qualcosa: conta l'esito.
    act: bool,
    digest: Option<Digest>,
    /// Le righe da mostrare, in breve o aperte.
    rows: Vec<Row>,
    open: Open,
    /// Le righe che il riassunto mette da parte sono in vista.
    more: bool,
    /// Da quando si sta aprendo, o chiudendo (`true`).
    turn: Option<(Instant, bool)>,
}

#[derive(Clone, Copy, PartialEq, Default)]
enum Open {
    #[default]
    Shut,
    /// Le righe attorno all'errore.
    Part,
    Whole,
}

enum Body {
    /// Una riga della risposta.
    Src(usize),
    Made(digest::Row),
}

#[derive(Clone, Copy, PartialEq)]
enum Back {
    Plain,
    /// Il log aperto sotto la riga breve, e le sue righe di errore.
    Log,
    Hit,
}

struct Row {
    body: Body,
    long: u32,
    back: Back,
    tap: Option<Tap>,
}

/// Cosa si è toccato di una macchina.
#[derive(Clone, Copy, PartialEq)]
enum Tap {
    Open,
    More,
    All,
}

/// Quanto dura l'apertura del log.
const TURN: Duration = Duration::from_millis(160);
/// Quante righe si vedono prima e dopo un errore, e in tutto.
const AROUND: usize = 2;
const PART: usize = 24;

impl Machine {
    pub fn busy(&self) -> bool {
        matches!(self.state, State::Running | State::Waiting(_) | State::Uncertain)
    }

    fn set(&mut self, text: String) {
        self.starts.clear();
        self.long.clear();
        self.errors.clear();
        let mut at = 0;
        for (i, l) in text.split_inclusive('\n').enumerate() {
            self.starts.push(at);
            self.long.push(l.trim_end_matches(['\n', '\r']).chars().count() as u32);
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

    fn row(&self, i: usize, back: Back) -> Row {
        Row { body: Body::Src(i), long: self.long[i], back, tap: None }
    }

    fn made(row: digest::Row, tap: Option<Tap>) -> Row {
        let long = row.iter().map(|s| s.1.chars().count()).sum::<usize>() as u32;
        Row { body: Body::Made(row), long, back: Back::Plain, tap }
    }

    /// Appena finita: si cerca come dirla in breve.
    fn finish(&mut self, command: &str) {
        if matches!(self.state, State::Done(Outcome::Hit)) && !self.act {
            self.digest = digest::digest(command, &self.text);
        }
    }

    /// La riga che dice com'è andata, o perché no.
    fn main(&self) -> Option<usize> {
        let lines: Vec<&str> = (0..self.starts.len()).map(|i| self.line(i)).collect();
        match self.state {
            State::Done(Outcome::Error) => digest::reason(&lines, &self.errors).or_else(|| digest::result(&lines)),
            _ => digest::result(&lines),
        }
    }

    /// C'è altro da vedere oltre alla riga breve.
    fn opens(&self) -> bool {
        match self.state {
            State::Done(Outcome::Error) => self.starts.len() > 1,
            State::Done(Outcome::Hit) => self.act && self.starts.len() > 1 || self.digest.as_ref().is_some_and(|d| !d.whole),
            _ => false,
        }
    }

    fn arrange(&mut self) {
        let mut rows = vec![];
        let all = 0..self.starts.len();
        let ink = if matches!(self.state, State::Done(Outcome::Error)) { Ink::Bad } else { Ink::Text };
        match &self.state {
            State::Done(Outcome::Nothing) => {}
            State::Done(Outcome::Error) => rows.extend(self.main().map(|i| Self::made(vec![(ink, self.line(i).trim().to_string())], None))),
            State::Done(_) | State::Running | State::Waiting(_) if self.act => rows.extend(self.main().map(|i| Self::made(vec![(ink, self.line(i).trim().to_string())], None))),
            State::Done(_) if self.digest.is_some() => {
                let d = self.digest.as_ref().expect("appena visto");
                rows.extend(d.rows.iter().map(|r| Self::made(r.clone(), None)));
                if let Some((label, rest)) = &d.more {
                    rows.push(Self::made(vec![(Ink::Warn, format!("  {label}"))], Some(Tap::More)));
                    if self.more {
                        rows.extend(rest.iter().map(|r| Row { back: Back::Log, ..Self::made(r.clone(), None) }));
                    }
                }
            }
            _ => rows.extend(all.clone().map(|i| self.row(i, Back::Plain))),
        }
        let back = |i: usize| if self.errors.contains(&i) { Back::Hit } else { Back::Log };
        let bad = matches!(self.state, State::Done(Outcome::Error));
        match self.open {
            Open::Shut => {}
            Open::Part if bad => {
                let near = |i: &usize| self.errors.iter().chain(self.main().iter()).any(|e| e.abs_diff(*i) <= AROUND);
                let part: Vec<usize> = all.clone().filter(near).take(PART).collect();
                for (n, i) in part.iter().enumerate() {
                    if n > 0 && part[n - 1] + 1 != *i {
                        rows.push(Row { back: Back::Log, ..Self::made(vec![(Ink::Dim, "⋯".into())], None) });
                    }
                    rows.push(self.row(*i, back(*i)));
                }
                if part.len() < all.len() {
                    rows.push(Row { back: Back::Log, ..Self::made(vec![(Ink::Warn, tf!("tutto il log, {} righe", all.len()))], Some(Tap::All)) });
                }
            }
            _ => rows.extend(all.map(|i| self.row(i, if bad { back(i) } else { Back::Log }))),
        }
        self.rows = rows;
    }

    fn tap(&mut self, t: Tap) {
        match t {
            Tap::More => self.more = !self.more,
            Tap::All => self.open = Open::Whole,
            Tap::Open if self.open == Open::Shut => {
                self.open = Open::Part;
                self.turn = Some((Instant::now(), false));
            }
            // Le righe svaniscono prima di togliersi.
            Tap::Open => {
                self.turn = Some((Instant::now(), true));
                return;
            }
        }
        self.arrange();
    }

    /// Finita l'animazione di chiusura, toglie le righe.
    fn settle(&mut self) -> bool {
        match self.turn {
            Some((since, shut)) if since.elapsed() >= TURN => {
                self.turn = None;
                if shut {
                    self.open = Open::Shut;
                    self.arrange();
                }
                shut
            }
            _ => false,
        }
    }

    /// Si mostrano le righe preparate, non il testo com'è.
    fn brief(&self, f: Filter) -> bool {
        match f {
            Filter::Useful => true,
            Filter::Errors => matches!(self.state, State::Done(Outcome::Error)),
            _ => false,
        }
    }

    /// La riga di testo che sta al posto `i` con questo filtro.
    fn at(&self, f: Filter, i: usize) -> usize {
        if f == Filter::Errors { self.errors[i] } else { i }
    }

    /// Cosa dire della macchina oltre al suo testo.
    fn note(&self) -> Option<String> {
        match &self.state {
            State::Uncertain => Some(tr("Tempo scaduto · esito incerto").into()),
            State::Running => Some(tr("… in corso").into()),
            State::Waiting(w) => Some(tf!("… aspetta: {}", preview(w))),
            State::Failed(e) => Some(e.clone()),
            State::Done(outcome) => {
                let source = match self.completion? {
                    Completion::Osc133D(Some(n)) => format!("OSC 133 D: {n}"),
                    Completion::Osc133D(None) => tr("OSC 133 D senza codice").into(),
                    Completion::Heuristic => tr("Fine stimata").into(),
                };
                let detail = if self.text.trim().is_empty() {
                    tr("senza output")
                } else if *outcome == Outcome::Nothing {
                    tr("nessun riscontro")
                } else {
                    ""
                };
                let mut note = match (self.completion, outcome) {
                    (Some(Completion::Osc133D(Some(0))), Outcome::Error) => format!("{source} · {}", tr("con anomalie")),
                    (Some(Completion::Osc133D(Some(_))), _) => source,
                    _ => format!("{} · {source}", tr("Esito non verificato")),
                };
                if !detail.is_empty() {
                    note += " · ";
                    note += detail;
                }
                Some(note)
            }
        }
    }

    /// Quante righe occupa a schermo quella al posto `i`, larga `cols`.
    fn folds(&self, f: Filter, i: usize, cols: usize) -> usize {
        let long = if self.brief(f) { self.rows[i].long } else { self.long[self.at(f, i)] };
        (long as usize).div_ceil(cols).max(1)
    }

    /// Le righe che mostra con questo filtro, andando a capo a `cols`.
    fn tall(&self, f: Filter, cols: usize) -> usize {
        let (lines, note) = self.shown(f);
        (0..lines).map(|i| self.folds(f, i, cols)).sum::<usize>() + usize::from(note)
    }

    /// Quante righe di testo e quante di nota mostra con questo filtro.
    fn shown(&self, f: Filter) -> (usize, bool) {
        let nothing = matches!(self.state, State::Done(Outcome::Nothing));
        match f {
            Filter::Useful if nothing => (0, true),
            _ if self.brief(f) => (self.rows.len(), self.note().is_some()),
            Filter::All if nothing => (self.starts.len(), true),
            Filter::Errors => (self.errors.len(), matches!(self.state, State::Failed(_) | State::Uncertain)),
            _ => (self.starts.len(), self.note().is_some()),
        }
    }
}

pub struct Run {
    pub command: String,
    pub machines: Vec<Machine>,
    started: Instant,
    took: Option<Duration>,
    /// Le risposte a confronto, quando ci sono tutte, e di quali macchine sono.
    set: Option<(Compared, Vec<usize>)>,
}

impl Run {
    fn pad(&self) -> usize {
        self.machines.iter().map(|m| short(&m.name).width()).max().unwrap_or(0)
    }

    /// I caratteri che restano al testo, tolto il nome della macchina.
    fn cols(&self, wide: usize) -> usize {
        wide.saturating_sub(self.pad() + 5).max(16)
    }

    /// Cosa mostra davvero: a confronto ci si mette quando hanno finito tutte.
    fn filter(&self, f: Filter) -> Filter {
        if f == Filter::Compare && self.set.is_none() { Filter::All } else { f }
    }

    fn compare(&mut self, mode: compare::Mode) {
        let done: Vec<usize> = (0..self.machines.len()).filter(|i| matches!(self.machines[*i].state, State::Done(_))).collect();
        if done.len() > 1 {
            let list: Vec<(&str, &str)> = done.iter().map(|i| (self.machines[*i].name.as_str(), self.machines[*i].text.as_str())).collect();
            self.set = Some((compare::using(&list, mode), done));
        }
    }

    /// Quante righe occupa.
    fn tall(&self, f: Filter, wide: usize) -> usize {
        match (&self.set, self.filter(f)) {
            (Some((c, _)), Filter::Compare) => c.rows.iter().map(|r| lines(r.long + mark(r.kind).len(), self.set_cols(wide))).sum::<usize>() + self.machines.len(),
            (_, f) => self.machines.iter().map(|m| m.tall(f, self.cols(wide))).sum(),
        }
    }

    /// Chi parla in un blocco: la macchina, o quante.
    fn speaker(&self, b: usize) -> String {
        match &self.set {
            Some((c, done)) => match c.blocks[b].who[..] {
                [one] => self.machines[done[one]].name.chars().take(NAME).collect(),
                ref all => tf!("{} uguali", all.len()),
            },
            None => String::new(),
        }
    }

    fn set_pad(&self) -> usize {
        let blocks = self.set.as_ref().map_or(0, |s| s.0.blocks.len());
        (0..blocks).map(|b| self.speaker(b).chars().count()).chain(self.machines.iter().map(|m| m.name.chars().count())).max().unwrap_or(0).min(NAME)
    }

    fn set_cols(&self, wide: usize) -> usize {
        wide.saturating_sub(self.set_pad() + 3).max(16)
    }
}

/// Quante righe servono a un testo lungo così.
fn lines(long: usize, cols: usize) -> usize {
    long.div_ceil(cols).max(1)
}

/// Il segno davanti a ciò che cambia.
fn mark(k: compare::Kind) -> &'static str {
    match k {
        compare::Kind::Less => "- ",
        compare::Kind::More => "+ ",
        compare::Kind::Under => "  ",
        compare::Kind::Names | compare::Kind::Text => "",
    }
}

#[derive(Clone, Copy, PartialEq, Default)]
enum Filter {
    #[default]
    Useful,
    All,
    /// Le sole righe di errore, di tutte le macchine, una dopo l'altra.
    Errors,
    /// Le risposte uguali una volta sola; delle altre, solo ciò che cambia.
    Compare,
}

#[derive(Default)]
pub struct Group {
    choice: Option<Route>,
    workflow: workflow::Workflow,
    pub name: String,
    pub runs: Vec<Run>,
    /// Quanti, dal primo, `clean` ha fatto scorrere in alto.
    rolled: usize,
    /// Dov'è la console, e dove deve restare dopo aver aperto un log.
    offset: f32,
    hold: Option<f32>,
    /// Si è appena dato un comando: si torna in fondo, dove arriva la risposta.
    down: bool,
    input: String,
    // Durante la scrittura resta vincolata la destinazione mostrata prima del primo tasto.
    displayed: Option<Route>,
    stale: bool,
    history: Vec<String>,
    recall: usize,
    filter: Filter,
    off: HashSet<u64>,
    /// Solo una scelta esplicita include un agente nella scrittura multipla.
    opted_agents: HashSet<u64>,
    /// L'ultimo comando dato, da ricordare.
    pub ran: Option<String>,
    /// La riga sta raccogliendo una password.
    secret: bool,
    /// Da quando non si ascolta ciò che si scrive.
    deaf: Option<Instant>,
    /// L'ultima esecuzione è già stata detta finita.
    told: bool,
}

#[derive(Debug, PartialEq)]
pub struct Target {
    tab: u64,
    generation: u64,
    typed: u64,
    pub label: String,
    pub selected: bool,
    ready: bool,
}

pub enum Ask {
    /// Un comando rischioso: l'applicazione chiede conferma e poi chiama `run`.
    Confirm(String, Vec<Target>),
    Go(u64),
    Disconnect,
    Connect,
    /// Una sola di quelle senza scheda, per posto nell'elenco.
    Reopen(usize),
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
    /// I comandi che cancellano o spengono si confermano.
    pub careful: bool,
    /// Le console del gruppo sono già tutte in questa finestra.
    pub grid: bool,
}

const QUIET: std::time::Duration = std::time::Duration::from_millis(900);

fn preview(question: &str) -> &str {
    &question[..question.char_indices().nth(80).map_or(question.len(), |(i, _)| i)]
}

/// Chiede qualcosa che non si deve vedere.
fn hides(prompt: &str) -> bool {
    let w = prompt.to_lowercase();
    ["passw", "passphrase", "pin", "otp", "token", "secret", "verification code", "contraseña", "mot de passe", "senha"].iter().any(|k| w.contains(k))
}

#[derive(Clone, Debug, Default, PartialEq)]
struct Route {
    run: Option<Instant>,
    question: Option<String>,
    context: String,
    targets: Vec<(u64, u64)>, // scheda e contatore degli invii
}

impl Route {
    fn secret(&self) -> bool {
        self.question.as_deref().is_some_and(hides)
    }
}

impl Group {
    /// Non riceve i comandi.
    pub fn excluded(&self, tab: u64, agent: bool) -> bool {
        self.off.contains(&tab) || (agent && !self.opted_agents.contains(&tab))
    }

    pub fn select_recipient(&mut self, m: &Member, on: bool) {
        if on {
            self.off.remove(&m.tab);
            if m.agent { self.opted_agents.insert(m.tab); }
        } else {
            self.off.insert(m.tab);
            self.opted_agents.remove(&m.tab);
        }
    }

    pub fn new(name: String) -> Self {
        Group { name, ..Default::default() }
    }

    pub fn busy(&self) -> bool {
        self.runs.last().is_some_and(|r| r.machines.iter().any(Machine::busy))
    }

    pub fn targets(&self, members: &[Member]) -> Vec<Target> {
        members.iter().map(|m| {
            let p = &m.s.profile;
            let mut label = if p.host.is_empty() { m.name.clone() } else {
                format!("{} · {}", m.name, p.endpoint())
            };
            if !p.group.is_empty() {
                label.push_str(&format!(" · {}", p.group));
            }
            if !p.environment.is_empty() || !p.tags.is_empty() {
                label.push_str(&format!(" · {} [{}]", p.environment, p.tags.join(", ")));
            }
            Target {
                tab: m.tab,
                generation: m.s.shared.generation(),
                typed: m.s.shared.typed(),
                label,
                selected: !self.excluded(m.tab, m.agent),
                ready: !m.asking && m.s.shared.status() == Status::Open,
            }
        }).collect()
    }

    pub fn run(&mut self, command: &str, members: &[Member]) {
        if self.busy() {
            return;
        }
        self.workflow.reset_run();
        self.dispatch(command, members, None);
    }

    fn dispatch(&mut self, command: &str, members: &[Member], batch: Option<&[u64]>) {
        self.choice = None;
        let act = digest::acts(command);
        let machines = members
            .iter()
            .filter(|m| !self.excluded(m.tab, m.agent) && batch.is_none_or(|tabs| tabs.contains(&m.tab)))
            .map(|m| {
                let shared = m.s.shared.clone();
                let full = m.s.screen.lock().mode().contains(alacritty_terminal::term::TermMode::ALT_SCREEN);
                let mut claim = None;
                let state = match shared.status() {
                    Status::Open if m.asking => State::Failed(tr("aspetta una risposta").into()),
                    Status::Open if full => State::Failed(tr("Occupata da un programma a tutto schermo").into()),
                    Status::Open => {
                        claim = shared.claim();
                        if claim.is_some() {
                            shared.run(&m.s.screen, command);
                            State::Running
                        } else {
                            State::Failed(tr("Sessione occupata da un altro comando").into())
                        }
                    }
                    Status::Connecting => State::Failed(tr("Non ancora connessa").into()),
                    Status::Closed(_) => State::Failed(tr("Sessione chiusa").into()),
                };
                let p = &m.s.profile;
                let context = format!("{:?} · {} · {} · {:?} · {}", p.kind, p.user, p.environment, p.tags, p.jump);
                Machine { agent: m.agent, sent: claim.is_some(), context, deadline: Instant::now() + WATCH, completion: None, tab: m.tab, name: m.name.clone(), state, text: String::new(), starts: vec![], long: vec![], errors: vec![], shared, claim, act, digest: None, rows: vec![], open: Open::Shut, more: false, turn: None }
            })
            .collect();
        self.down = true;
        self.told = false;
        self.ran = Some(command.into());
        self.runs.push(Run { command: command.into(), machines, started: Instant::now(), took: None, set: None });
        if self.runs.len() > KEEP {
            self.runs.remove(0);
            self.rolled = self.rolled.saturating_sub(1);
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
            let expired = Instant::now() >= m.deadline;
            let closed = matches!(m.shared.status(), Status::Closed(_));
            let step = m.shared.with_capture(|c| {
                let s = c.step();
                let text = if s == Step::Done || closed { c.text(s == Step::Done) } else { c.tail() };
                if !expired && s == Step::Pager {
                    c.touch();
                }
                let source = if c.osc_ended() { Completion::Osc133D(c.exit_code()) } else { Completion::Heuristic };
                (s, text, source)
            });
            let Some((step, text, source)) = step else {
                m.claim = None;
                m.state = State::Failed(tr("Interrotta da un altro comando").into());
                continue;
            };
            m.set(text);
            m.state = match step {
                Step::Done => {
                    m.completion = Some(source);
                    // Un codice non nullo segnala un'anomalia anche senza testo.
                    // Zero non cancella le anomalie testuali e non certifica il successo.
                    if matches!(source, Completion::Osc133D(Some(n)) if n != 0) {
                        State::Done(Outcome::Error)
                    } else {
                        State::Done(capture::judge(&run.command, &m.text))
                    }
                }
                _ if closed => State::Failed(tr("La sessione si è chiusa durante il comando").into()),
                // Conserva cattura e prenotazione per un risultato tardivo, senza scrivere.
                _ if expired => State::Uncertain,
                Step::Waiting(w) => State::Waiting(w),
                Step::Pager => {
                    m.shared.input(*b" ");
                    State::Running
                }
                Step::Running => State::Running,
            };
            if !m.busy() {
                m.claim = None;
                m.finish(&run.command);
            }
            m.arrange();
        }
        if run.took.is_none() && !run.machines.iter().any(Machine::busy) {
            run.took = Some(run.started.elapsed());
            run.compare(compare::Mode::Table);
        }
        self.workflow.record(run);
    }

    /// Il comando appena finito, quanto è durato e se qualcuna ha avuto errori. Una volta sola.
    pub fn finished(&mut self) -> Option<(String, Duration, bool)> {
        let r = self.runs.last().filter(|_| !self.told)?;
        let took = r.took?;
        self.told = true;
        Some((r.command.clone(), took, r.results()[1] > 0))
    }

    fn routes(&self) -> Vec<Route> {
        let Some(run) = self.runs.last().filter(|_| self.busy()) else { return vec![] };
        let mut routes: Vec<Route> = vec![];
        for m in run.machines.iter().filter(|m| !self.excluded(m.tab, m.agent)) {
            let State::Waiting(w) = &m.state else {continue};
            let context = format!("{}\n{}", m.context, m.text);
            let target = (m.tab, m.shared.typed());
            if let Some(r) = routes.iter_mut().find(|r| r.question.as_ref()==Some(w) && r.context==context) {
                r.targets.push(target);
            } else {
                routes.push(Route {run:Some(run.started), question:Some(w.clone()),context,targets:vec![target]});
            }
        }
        routes
    }

    pub fn questions(&self) -> Vec<String> {
        self.routes().iter().map(|r| self.question_label(r)).collect()
    }

    fn question_label(&self, route: &Route) -> String {
        let names = self.runs.last().into_iter().flat_map(|r| &r.machines)
            .filter(|m| route.targets.iter().any(|t| t.0 == m.tab)).map(|m| m.name.as_str()).collect::<Vec<_>>().join(", ");
        let q = route.question.as_deref().unwrap_or_default();
        let kind = if hides(q) { tr("Credenziali") } else if q.ends_with('?') || q.contains("[y") { tr("Conferma") } else { "CLI" };
        format!("{kind} · {} ({names}) · {q}",route.targets.len())
    }

    pub fn choose_question(&mut self, tab: u64) -> bool {
        self.choice = self.routes().into_iter().find(|r| r.targets.iter().any(|t| t.0 == tab));
        self.choice.is_some()
    }

    fn route(&self) -> Route {
        let Some(run) = self.runs.last().filter(|_| self.busy()) else { return Route::default() };
        let routes = self.routes();
        if routes.len() == 1 {return routes[0].clone()}
        if !routes.is_empty() {
            return routes.into_iter().find(|r| self.choice.as_ref()==Some(r))
                .unwrap_or(Route {run:Some(run.started), ..Default::default()});
        }
        let targets = run.machines.iter().filter(|m| !self.excluded(m.tab, m.agent) && matches!(m.state,State::Running))
            .map(|m| (m.tab,m.shared.typed())).collect();
        Route {run:Some(run.started), targets, ..Default::default()}
    }

    /// Una risposta non diventa mai input libero se la domanda scompare.
    pub fn reply(&mut self, text: &str, secret: bool) -> bool {
        let route = self.route();
        route.question.is_some() && route.secret() == secret && self.deliver(text, &route)
    }

    fn deliver(&mut self, text: &str, expected: &Route) -> bool {
        if expected.targets.is_empty() || self.route() != *expected {
            return false;
        }
        let Some(run) = self.runs.last_mut() else { return false };
        // Ricontrolla anche le catture aggiornate dopo l'ultimo fotogramma, prima di scrivere.
        for m in run.machines.iter().filter(|m| m.busy()) {
            if matches!(m.state, State::Uncertain) {
                continue;
            }
            if Instant::now() >= m.deadline {
                return false;
            }
            let step = match &m.state {
                State::Waiting(w) => Step::Waiting(w.clone()),
                _ => Step::Running,
            };
            if m.shared.status() != Status::Open || m.shared.with_capture(|c| c.step() == step && (expected.question.is_none() || !expected.targets.iter().any(|t| t.0 == m.tab) || c.tail() == m.text)) != Some(true) {
                return false;
            }
        }
        for m in &mut run.machines {
            if expected.targets.iter().any(|&(tab, _)| tab == m.tab) {
                m.shared.with_capture(|c| c.touch());
                m.shared.input(format!("{text}\r"));
                m.state = State::Running;
            }
        }
        true
    }

    /// Prolunga solo l'osservazione della stessa cattura, senza reinviare il comando.
    pub fn observe(&mut self, tab: u64) -> bool {
        let Some(run) = self.runs.last_mut() else { return false };
        let Some(m) = run.machines.iter_mut().find(|m| m.tab == tab && matches!(m.state, State::Uncertain)) else { return false };
        m.deadline = Instant::now() + WATCH;
        m.state = State::Running;
        true
    }

    fn interrupt(&mut self) {
        self.workflow.stop();
        if let Some(run) = self.runs.last_mut() {
            for m in run.machines.iter_mut().filter(|m| m.busy()) {
                if Instant::now() < m.deadline {
                    m.shared.input(*b"\x03");
                }
            }
        }
    }

    /// Smette di aspettare senza toccare le macchine.
    fn abandon(&mut self) {
        self.workflow.stop();
        if let Some(run) = self.runs.last_mut() {
            for m in run.machines.iter_mut().filter(|m| m.busy()) {
                m.claim = None;
                m.state = State::Failed(tr("Non più seguita da qui: il comando può essere ancora in corso").into());
            }
        }
    }

    /// Un dialogo suo sta davanti a tutto.
    pub fn covered(&self) -> bool {
        self.workflow.open
    }

    /// `unopened`: i nomi delle connessioni del gruppo che non hanno una scheda.
    pub fn show(&mut self, ui: &mut Ui, k: &Look, id: u64, members: &[Member], unopened: &[String], grab: bool) -> Option<Ask> {
        let mut out = None;
        let p = k.p;
        let whole = ui.max_rect();
        // Una riga bassa sola: a chi va il comando, cosa si guarda, i collegamenti.
        let bar = Frame::new().fill(duck::ground(ui, rgb(k.scheme.bg))).inner_margin(Margin::symmetric(12, 4));
        Panel::top(egui::Id::unique(("macchine", id))).frame(bar).show_separator_line(false).show(ui, |ui| {
            ui.spacing_mut().item_spacing.x = 6.0;
            if !duck::PHONE {
                ui.spacing_mut().interact_size.y = 20.0;
                ui.spacing_mut().button_padding = egui::vec2(8.0, 2.0);
            }
            let narrow = ui.available_width() < 640.0;
            ui.horizontal(|ui| {
                // Nella griglia il nome è già nella testata del riquadro.
                if !k.grid && !narrow {
                    ui.label(RichText::new(if self.name.is_empty() { tr("Tutte") } else { &self.name }).font(duck::display(duck::NOTE)));
                }
                self.who(ui, p, members);
                let hit = self.runs.last().map_or(0, |r| r.machines.iter().filter(|m| matches!(m.state, State::Done(Outcome::Hit))).count());
                let bad = self.runs.last().map_or(0, |r| r.machines.iter().filter(|m| !m.errors.is_empty() || matches!(m.state, State::Failed(_) | State::Done(Outcome::Error) | State::Uncertain)).count());
                let count = |l: &str, n: usize| if n > 0 { format!("{l} {n}") } else { l.into() };
                let odd = self.runs.last().and_then(|r| r.set.as_ref()).map_or(0, |s| s.0.odd());
                let all = [Filter::Useful, Filter::All, Filter::Errors, Filter::Compare];
                let mut at = all.iter().position(|f| *f == self.filter).unwrap_or(0);
                let items = [
                    (count(tr("Riscontri"), hit), tr("Solo le macchine che hanno trovato qualcosa")),
                    (tr("Tutte").into(), tr("Le risposte di tutte le macchine")),
                    (count(tr("Errori"), bad), tr("Solo le righe di errore")),
                    (count(tr("Confronta"), odd), tr("Le risposte uguali una volta sola, e delle altre solo ciò che cambia")),
                ];
                if narrow {
                    // In un riquadro stretto scorrono, e il menu accanto resta raggiungibile.
                    let room = (ui.available_width() - 48.0).max(40.0);
                    ScrollArea::horizontal().id_salt("filtri").max_width(room).scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::AlwaysHidden).show(ui, |ui| duck::segments(ui, p, &items, &mut at));
                } else {
                    duck::segments(ui, p, &items, &mut at);
                }
                self.filter = all[at];
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if narrow {
                        let mut plans = false;
                        duck::drop(ui, "⋯", None, false, |ui| {
                            self.links(ui, k, members, unopened, true, &mut out);
                            plans = duck::item(ui, '\u{ea85}', tr("Lotti e procedure"), "").clicked();
                        });
                        if plans {
                            self.workflow.toggle();
                        }
                    } else {
                        self.links(ui, k, members, unopened, false, &mut out);
                        let r = duck::toggle(ui, tr("Lotti e procedure"), self.workflow.open);
                        if r.clicked() {
                            self.workflow.toggle();
                        }
                    }
                    if self.busy() {
                        if duck::small(ui, tr("Lascia")).on_hover_text(tr("Smette di aspettare senza interrompere il comando")).clicked() {
                            self.abandon();
                        }
                        if duck::small(ui, "Ctrl+C").on_hover_text(tr("Interrompe il comando sulle macchine non ancora finite")).clicked() {
                            self.interrupt();
                        }
                    }
                });
            });
            if self.filter == Filter::Compare && let Some(run) = self.runs.last_mut()
                && let Some((c, _)) = &run.set {
                let modes = [compare::Mode::Table, compare::Mode::Exact, compare::Mode::Fields];
                let mut at = modes.iter().position(|m| *m == c.mode).unwrap_or(0);
                ui.horizontal_wrapped(|ui| {
                    duck::caption(ui, p, tr("Ultimo confronto"));
                    ui.push_id("confronto", |ui| duck::segments(ui, p, &modes.map(|m| (mode_name(m).to_string(), "")), &mut at));
                    if c.approximate {
                        duck::chip(ui, tr("Allineamento approssimato"), p.accent);
                    }
                });
                let mode = modes[at];
                if mode != c.mode {
                    run.compare(mode);
                }
            }
            self.workflow_ui(ui, p, members);
            if let Some(run) = self.runs.last() && run.machines.iter().any(|m| matches!(m.state, State::Uncertain)) {
                let mut resume = None;
                ui.horizontal(|ui| {
                    duck::chip(ui, tr("Tempo scaduto · esito incerto"), p.accent);
                    duck::drop(ui, tr("Continua a osservare"), None, false, |ui| {
                        for m in run.machines.iter().filter(|m| matches!(m.state, State::Uncertain)) {
                            if duck::item(ui, '\u{ea70}', &m.name, "").clicked() {
                                resume = Some(m.tab);
                                ui.close();
                            }
                        }
                    });
                });
                if let Some(tab) = resume {
                    self.observe(tab);
                }
            }
        });

        let busy = self.busy();
        let route = self.route();
        let changed = self.displayed.as_ref().is_some_and(|last| *last != route);
        let detached = self.runs.last().is_some_and(|run| run.machines.iter().any(|m| {
            m.busy() && !self.excluded(m.tab, m.agent) && !members.iter().any(|member| member.tab == m.tab && Arc::ptr_eq(&member.s.shared, &m.shared))
        }));
        self.displayed = Some(route.clone());
        // La riga dei comandi è l'ultima della console: stesso fondo, stesso carattere, Invio la manda.
        let ground = duck::ground(ui, rgb(k.scheme.bg));
        let font = FontId::monospace(k.size);
        let line = Frame::new().fill(ground).inner_margin(Margin { left: 14, right: 14, top: 0, bottom: 8 });
        let prompt = Panel::bottom(egui::Id::unique(("comando", id))).frame(line).show_separator_line(false).show(ui, |ui| {
            ui.spacing_mut().item_spacing.x = 0.0;
            ui.spacing_mut().interact_size.y = 0.0;
            ui.horizontal(|ui| {
                let secret = route.secret();
                // Chi aspettava la password non l'aspetta più: ciò che si stava scrivendo non deve
                // diventare un comando. Finché le dita non si fermano si butta via tutto.
                if self.secret && changed {
                    self.deaf = Some(Instant::now());
                }
                self.secret = secret;
                if let Some(since) = &mut self.deaf {
                    if ui.input(|i| i.events.iter().any(|e| matches!(e, egui::Event::Text(_) | egui::Event::Key { pressed: true, .. } | egui::Event::Paste(_)))) {
                        *since = Instant::now();
                    }
                    ui.input_mut(|i| i.events.retain(|e| !matches!(e, egui::Event::Text(_) | egui::Event::Paste(_) | egui::Event::Key { key: Key::Enter, .. })));
                    zeroize::Zeroize::zeroize(&mut self.input);
                    let left = QUIET.saturating_sub(since.elapsed());
                    if left.is_zero() {
                        self.deaf = None;
                    } else {
                        ui.ctx().request_repaint_after(left);
                    }
                }
                if self.stale || detached || (changed && !self.input.is_empty()) {
                    ui.colored_label(p.red, tr("Destinatari cambiati: svuota la bozza"));
                }
                let hint = if let Some(question) = &route.question {
                    tf!("Rispondi a chi aspetta ({}): {}", route.targets.len(), preview(question))
                } else if busy && route.targets.is_empty() {
                    tr("Scegli una domanda").into()
                } else if busy {
                    tr("In corso: quello che scrivi va alle macchine non ancora finite").into()
                } else {
                    String::new()
                };
                let prefix = if busy { format!("… {} ❯ ", route.targets.len()) } else { "❯ ".into() };
                let prompt = ui.label(RichText::new(prefix).font(font.clone()).color(p.accent));
                if busy {
                    let names = members.iter().filter(|m| route.targets.iter().any(|&(tab, _)| tab == m.tab))
                        .map(|m| m.name.as_str()).collect::<Vec<_>>().join(", ");
                    prompt.on_hover_text(format!("{hint}\n{names}"));
                }
                let covered = self.covered();
                let edit = TextEdit::singleline(&mut self.input).interactive(!covered && (!busy || !route.targets.is_empty())).hint_text(RichText::new(hint).font(font.clone())).password(secret).desired_width(f32::INFINITY);
                let o = edit.frame(Frame::NONE).margin(Margin::ZERO).font(font.clone()).text_color(rgb(k.scheme.fg)).show(ui);
                let r = o.response.response.clone();
                if secret || self.deaf.is_some() {
                    duck::forget_undo(ui.ctx(), r.id);
                }
                r.widget_info(|| egui::WidgetInfo::labeled(egui::Role::TextInput, true, tr("Comando per tutte le macchine")));
                // Anche il primo tasto o incolla di questo fotogramma era per la vecchia destinazione.
                self.stale |= changed;
                let recall = !busy && !self.stale && self.deaf.is_none();
                if k.suggest && recall {
                    self.suggest(ui, k, &o, &r);
                }
                // Con il dialogo delle procedure davanti la tastiera è sua; chiuso, torna qui.
                if self.covered() {
                    r.surrender_focus();
                } else if grab || self.workflow.back {
                    self.workflow.back = false;
                    r.request_focus();
                }
                if r.has_focus() && recall {
                    self.walk_history(ui);
                }
                // Come in un terminale, se non c'è testo scelto da copiare.
                let chosen = o.cursor_range.is_some_and(|c| !c.is_empty());
                if busy && r.has_focus() && !chosen && ui.input(|i| i.events.iter().any(is_interrupt)) {
                    self.interrupt();
                }
                if !self.covered() && r.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter)) {
                    r.request_focus();
                    // Una risposta può essere vuota (un Invio); un comando no.
                    if self.stale || detached || self.deaf.is_some() {
                        self.stale = !self.input.is_empty();
                    } else if busy {
                        let mut t = std::mem::take(&mut self.input);
                        if self.deliver(&t, &route) {
                            zeroize::Zeroize::zeroize(&mut t);
                        } else {
                            self.input = t;
                            self.stale = true;
                        }
                    } else if let Some((keep, all)) = wipes(&self.input) {
                        self.input.clear();
                        if !keep {
                            self.runs.clear();
                        }
                        self.rolled = self.runs.len();
                        self.down = true;
                        if all {
                            members.iter().for_each(|m| if keep { View::roll(m.s) } else { View::wipe(m.s) });
                        }
                    } else if !self.input.trim().is_empty() && !members.is_empty() {
                        let t = std::mem::take(&mut self.input);
                        if k.careful && capture::risky(&t) || self.workflow.confirm_selection {
                            out = Some(Ask::Confirm(t, self.targets(members)));
                        } else {
                            self.run(&t, members);
                        }
                    }
                }
                if self.input.is_empty() {
                    self.stale = false;
                }
                r.id
            })
            .inner
        });

        CentralPanel::default().frame(Frame::new().fill(ground).inner_margin(Margin { left: 14, right: 14, top: 2, bottom: 0 })).show(ui, |ui| {
            // Un clic sulla console, filtri compresi, porta a scrivere, come in un terminale.
            if ui.input(|i| i.pointer.primary_clicked()) && ui.rect_contains_pointer(whole) && ui.memory(|m| m.focused().is_none()) {
                ui.memory_mut(|m| m.request_focus(prompt.inner));
            }
            if members.is_empty() && unopened.is_empty() {
                ui.add_space(30.0);
                ui.vertical_centered(|ui| {
                    ui.label(tr("Nessuna sessione aperta in questo gruppo."));
                    duck::caption(ui, p, tr("Apri il gruppo dal menu Gruppi, oppure fai clic destro sulla linguetta di una sessione per aggiungerla."));
                });
            }
            self.console(ui, k, &mut out);
        });
        out
    }

    /// A quante macchine va il comando; aprendolo si scelgono una per una.
    fn who(&mut self, ui: &mut Ui, p: &Palette, members: &[Member]) {
        let state = |m: &Member| match m.s.shared.status() {
            _ if m.asking => (p.accent, tr("aspetta una risposta")),
            Status::Open => (p.green, tr("connessa")),
            Status::Connecting => (p.accent, tr("in connessione")),
            Status::Closed(None) => (p.label_3, tr("scollegata")),
            Status::Closed(Some(_)) => (p.red, tr("caduta")),
        };
        let on = members.iter().filter(|m| !self.excluded(m.tab, m.agent)).count();
        // Il punto dice il peggio: una caduta si vede senza aprire l'elenco.
        let worst = [p.red, p.accent, p.label_3, p.green].into_iter().find(|c| members.iter().any(|m| state(m).0 == *c)).unwrap_or(p.label_3);
        let r = duck::drop(ui, &format!("{on}/{}", members.len()), Some(worst), true, |ui| {
            duck::menu_title(ui, tr("Le macchine che ricevono il comando"));
            // Il nome, come sta, e la spunta di chi riceve.
            let font = FontId::proportional(duck::NOTE);
            for m in members {
                let on = !self.excluded(m.tab, m.agent);
                let (tone, tip) = state(m);
                let (r, resp) = ui.allocate_exact_size(egui::vec2(ui.available_width(), ui.spacing().interact_size.y), egui::Sense::click());
                resp.widget_info(|| egui::WidgetInfo::selected(egui::Role::CheckBox, true, on, format!("{}, {tip}", m.name)));
                ui.painter().rect_filled(r, duck::FIELD, p.over.gamma_multiply(duck::hover(ui, &resp)));
                duck::mark(ui, r.left_center() + egui::vec2(11.0, 0.0), 6.0, tone);
                let say = ui.painter().text(r.right_center() - egui::vec2(30.0, 0.0), egui::Align2::RIGHT_CENTER, tip, font.clone(), p.label_2);
                let c = if on { p.label } else { p.label_3 };
                let g = duck::line(ui, &m.name, duck::NOTE, c, say.left() - r.left() - 30.0);
                ui.painter().galley(r.left_center() + egui::vec2(22.0, -g.size().y / 2.0), g, c);
                duck::tick(ui, r, on);
                if resp.on_hover_text(tr("Riceve i comandi")).clicked() {
                    self.select_recipient(m, !on);
                }
            }
        });
        r.on_hover_text(tr("Le macchine che ricevono il comando"));
    }

    fn links(&self, ui: &mut Ui, k: &Look, members: &[Member], unopened: &[String], narrow: bool, out: &mut Option<Ask>) {
        let off = members.iter().filter(|m| matches!(m.s.shared.status(), Status::Closed(_))).count();
        let live = members.len() - off;
        // Nel menu di una console stretta sono voci, non tasti.
        let act = |ui: &mut Ui, icon: char, label: &str| if narrow { duck::item(ui, icon, label, "") } else { duck::small(ui, label) };
        if live > 0 && act(ui, '\u{eb55}', &tf!("Disconnetti {}", live)).on_hover_text(tr("Chiude i collegamenti; il gruppo e le schede restano")).clicked() {
            *out = Some(Ask::Disconnect);
        }
        if live + off > 1 {
            let (l, tip, a) = if k.grid { (tr("Schede"), tr("Ogni console torna nella sua scheda"), Ask::Apart) } else { (tr("Griglia"), tr("Tutte le console insieme, in questa finestra"), Ask::Grid) };
            if act(ui, '\u{ebd2}', l).on_hover_text(tip).clicked() {
                *out = Some(a);
            }
        }
        if !unopened.is_empty() {
            let mut list = |ui: &mut Ui| {
                for (n, name) in unopened.iter().enumerate() {
                    if duck::item(ui, '\u{eb50}', name, "").clicked() {
                        *out = Some(Ask::Reopen(n));
                        ui.close();
                    }
                }
                if unopened.len() > 1 {
                    ui.separator();
                    if duck::item(ui, '\u{ebd2}', tr("Tutte"), "").clicked() {
                        *out = Some(Ask::Connect);
                        ui.close();
                    }
                }
            };
            let l = format!("{} {}", tr("Riapri"), unopened.len());
            if narrow {
                duck::fold(ui, '\u{eb37}', &l, list);
            } else {
                duck::drop(ui, &l, None, false, |ui| list(ui)).on_hover_text(tr("Le connessioni del gruppo senza una scheda"));
            }
        }
        if off > 0 {
            if act(ui, '\u{eb37}', &format!("{} {off}", tr("Ricollega"))).on_hover_text(tr("Collega tutte le macchine del gruppo che non lo sono")).clicked() {
                *out = Some(Ask::Connect);
            }
        }
    }

    /// Quante righe occupa ogni comando; quelle scorse via, il vuoto, le altre.
    fn measure(&self, page: &Page) -> (Vec<usize>, usize, usize, usize) {
        let sizes: Vec<usize> = self.runs.iter().map(|r| 3 + r.tall(self.filter, page.wide)).collect();
        let rolled = self.rolled.min(sizes.len());
        let old = sizes[..rolled].iter().sum::<usize>();
        let rows = sizes[rolled..].iter().sum::<usize>().saturating_sub(1);
        (sizes, old, ((page.high / page.h) as usize).saturating_sub(rows), rows)
    }

    /// A che riga comincia una macchina.
    fn place(&self, page: &Page, i: usize, j: usize) -> usize {
        let (sizes, _, above, _) = self.measure(page);
        let r = &self.runs[i];
        let f = r.filter(self.filter);
        let before = r.machines[..j].iter().map(|m| m.tall(f, r.cols(page.wide))).sum::<usize>();
        sizes[..i].iter().sum::<usize>() + if i >= self.rolled { above } else { 0 } + 1 + before
    }

    /// Cambia ciò che una macchina mostra tenendola ferma sotto il puntatore, finché ciò che si apre ci sta.
    fn change(&mut self, page: &Page, i: usize, j: usize, edit: impl FnOnce(&mut Machine) -> bool) {
        let tall = |g: &Self| g.runs[i].machines[j].tall(g.runs[i].filter(g.filter), g.runs[i].cols(page.wide));
        let (was, y) = (tall(self), self.place(page, i, j) as f32 * page.h - self.offset);
        if !edit(&mut self.runs[i].machines[j]) {
            return;
        }
        let now = tall(self);
        if now != was {
            let y = if now > was { y.min(page.high - now as f32 * page.h).max(0.0) } else { y };
            self.hold = Some((self.place(page, i, j) as f32 * page.h - y).max(0.0));
        }
    }

    /// Una console sola: ogni riga dice prima da quale macchina arriva.
    fn console(&mut self, ui: &mut Ui, k: &Look, out: &mut Option<Ask>) {
        let font = FontId::monospace(k.size);
        let (h, w) = ui.ctx().fonts_mut(|f| (f.row_height(&font), f.glyph_width(&font, 'M')));
        // Anche la barra di scorrimento vuole il suo posto.
        let wide = ((ui.available_width() - 12.0) / w) as usize;
        let f = self.filter;
        ui.spacing_mut().item_spacing.y = 0.0;
        let page = Page { h, wide, high: ui.available_height() };
        for (i, j) in self.runs.iter().enumerate().flat_map(|(i, r)| (0..r.machines.len()).map(move |j| (i, j))).collect::<Vec<_>>() {
            if self.runs[i].machines[j].turn.is_some() {
                self.change(&page, i, j, |m| m.settle());
                ui.ctx().request_repaint();
            }
        }
        // Le poche righe di una console quasi vuota stanno in basso, attaccate al prompt; sopra, il
        // vuoto, e ancora più su ciò che `clean` ha fatto scorrere.
        let rolled = self.rolled.min(self.runs.len());
        let (sizes, old, above, rows) = self.measure(&page);
        let hold = self.hold.take();
        let mut area = ScrollArea::vertical().auto_shrink(false).stick_to_bottom(hold.is_none());
        if std::mem::take(&mut self.down) {
            area = area.vertical_scroll_offset(((old + above + rows) as f32 * h - ui.available_height()).max(0.0));
        } else if let Some(at) = hold {
            area = area.vertical_scroll_offset(at);
        }
        let mut tap = None;
        let area = area.show_rows(ui, h, old + above + rows, |ui, seen| {
            let mut first = 0;
            for (i, (r, n)) in self.runs.iter().zip(&sizes).enumerate() {
                if i == rolled {
                    first += space(ui, old, above, &seen, h);
                }
                for at in seen.start.max(first)..seen.end.min(first + n) {
                    if let Some((j, t)) = row(ui, k, &font, r, at - first, *n, wide, f, out) {
                        tap = Some((i, j, t));
                    }
                }
                first += n;
            }
            if rolled == sizes.len() {
                space(ui, old, above, &seen, h);
            }
        });
        self.offset = area.state.clamped_offset().y;
        if let Some((i, j, t)) = tap {
            self.change(&page, i, j, |m| {
                m.tap(t);
                true
            });
            ui.ctx().request_repaint();
        }
        if let Some(r) = self.runs.last() {
            let at = ui.interact(area.inner_rect, ui.scope_id().with("menu"), egui::Sense::hover());
            duck::context(&at, |ui| {
                if duck::item(ui, '\u{ebcc}', tr("Copia le risposte"), "").clicked() {
                    ui.ctx().copy_text(if f == Filter::Compare && r.set.is_some() { set_text(r) } else { as_text(r) });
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
        let g = ui.painter().layout_no_wrap(format!("{rest}  →"), FontId::monospace(k.size), k.p.label_3);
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

/// Quanto è grande la console: una riga, i caratteri in larghezza, l'altezza.
struct Page {
    h: f32,
    wide: usize,
    high: f32,
}

/// `clear` cancella, `clean` fa solo scorrere in alto. Da soli riguardano questa console, con `all`
/// anche quelle delle macchine: torna se si tiene ciò che c'era, e se vale per tutte.
/// Alle macchine non arriva niente, su uno switch sarebbe un altro comando.
pub(crate) fn wipes(command: &str) -> Option<(bool, bool)> {
    let c = command.to_ascii_lowercase();
    let words = c.split_whitespace().collect::<Vec<_>>();
    let keep = match words.first()? {
        &"clear" | &"cls" => false,
        &"clean" => true,
        _ => return None,
    };
    match words[1..] {
        [] => Some((keep, false)),
        ["all"] => Some((keep, true)),
        _ => None,
    }
}

/// Le righe vuote da `from`, per la parte che si vede.
fn space(ui: &mut Ui, from: usize, n: usize, seen: &std::ops::Range<usize>, h: f32) -> usize {
    ui.add_space(seen.end.min(from + n).saturating_sub(seen.start.max(from)) as f32 * h);
    n
}

/// Ctrl+C: dove è anche il tasto per copiare arriva come «copia».
fn is_interrupt(e: &egui::Event) -> bool {
    match e {
        egui::Event::Copy => !cfg!(target_os = "macos"),
        egui::Event::Key { key: Key::C, pressed: true, modifiers, .. } => modifiers.ctrl,
        _ => false,
    }
}

impl Run {
    // Il codice riferito dalla shell non prova che l'operazione sia riuscita.
    // Un messaggio di errore prevale anche se il processo ha restituito zero.
    fn results(&self) -> [usize; 5] {
        let mut counts = [0; 5];
        for m in &self.machines {
            counts[match m.state {
                State::Done(Outcome::Error) | State::Failed(_) => 1,
                State::Done(_) if m.completion == Some(Completion::Osc133D(Some(0))) => 0,
                State::Done(_) => 2,
                State::Running | State::Waiting(_) => 3,
                State::Uncertain => 4,
            }] += 1;
        }
        counts
    }

    fn summary_parts(&self) -> impl Iterator<Item = (usize, String)> {
        let labels = [tr("Codice 0"), tr("con anomalie"), tr("Esito non verificato"), tr("in corso"), tr("Tempo scaduto · esito incerto")];
        self.results().into_iter().enumerate().filter(|(_, n)| *n > 0)
            .map(move |(i, n)| (i, format!("{}: {n}", labels[i])))
    }

    fn summary(&self) -> String {
        self.summary_parts().map(|(_, label)| label).collect::<Vec<_>>().join(" · ")
    }
}

fn rgb(c: Rgb) -> Color32 {
    Color32::from_rgb(c.r, c.g, c.b)
}

/// Un colore per macchina, lontano dal rosso degli errori.
fn own(s: &Scheme, i: usize) -> Color32 {
    rgb(s.ansi[[6, 5, 2, 4, 3, 14, 13, 10, 12, 11][i % 10]])
}

/// Ciò che di `r` sta dentro a `part`.
fn within(chars: &[char], part: &std::ops::Range<usize>, r: std::ops::Range<usize>) -> String {
    let (a, b) = (r.start.max(part.start), r.end.min(part.end));
    if a < b { chars[a..b].iter().collect() } else { String::new() }
}

const NAME: usize = 18;

/// Il nome tagliato in colonne: ideogrammi ed emoji ne occupano due.
fn short(name: &str) -> String {
    let mut wide = 0;
    let fits = |c: &char| {
        wide += c.width().unwrap_or(0);
        wide <= NAME
    };
    name.chars().take_while(fits).collect()
}

/// La riga `at` delle `n` di un'esecuzione: comando, risposte, riassunto, una riga vuota.
/// Torna la macchina toccata, e cosa.
#[allow(clippy::too_many_arguments)]
fn row(ui: &mut Ui, k: &Look, font: &FontId, r: &Run, at: usize, n: usize, wide: usize, f: Filter, out: &mut Option<Ask>) -> Option<(usize, Tap)> {
    let f = r.filter(f);
    let mut job = LayoutJob::default();
    job.wrap.max_width = f32::INFINITY;
    let mut chip = |t: &str, c: Color32, background: Color32| job.append(t, 0.0, TextFormat { font_id: font.clone(), color: c, background, ..Default::default() });
    macro_rules! put {
        ($t:expr, $c:expr) => {
            chip($t, $c, Color32::TRANSPARENT)
        };
    }
    let (fg, bg) = (rgb(k.scheme.fg), rgb(k.scheme.bg));
    let dim = bg.lerp_to_gamma(fg, 0.55);
    let (green, red) = (rgb(k.scheme.ansi[2]), rgb(k.scheme.ansi[1]));
    let (mut owner, mut names, mut sign, mut tap, mut back) = (None, None, None, None, Back::Plain);
    let (mut who, mut fade) = (usize::MAX, 1.0);
    if at == 0 {
        let [_, bad, _, run, uncertain] = r.results();
        let run = run + uncertain;
        let c = if bad > 0 && run == 0 { red } else { k.p.accent_text };
        if bad > 0 && run == 0 {
            sign = Some((usize::MAX, Sign::Cross, c));
        }
        put!(if sign.is_some() { "  " } else { "❯ " }, c);
        put!(&r.command, c);
    } else if at == n - 2 && f == Filter::Compare {
        let c = &r.set.as_ref().expect("lo dice il filtro").0;
        let (all, odd) = (c.blocks.iter().map(|b| b.who.len()).sum::<usize>(), c.odd());
        let first = if all - odd > 1 { tf!("{} uguali", all - odd) } else { tr("tutte diverse").into() };
        put!(mode_name(c.mode), dim);
        if c.approximate { put!(" ≈", k.p.accent_text); }
        put!(" · ", dim);
        put!(&first, dim);
        if odd > 0 && all - odd > 1 {
            put!(" · ", dim);
            put!(&if odd == 1 { tr("1 diversa").into() } else { tf!("{} diverse", odd) }, k.p.accent_text);
        }
        put!(" · ", dim);
        put!(&r.summary(), dim);
    } else if at == n - 2 {
        let colors = [k.p.accent_text, red, dim, k.p.accent_text, k.p.accent_text];
        let mut sep = "";
        for (i, label) in r.summary_parts() {
            put!(sep, dim);
            put!(&label, colors[i]);
            sep = " · ";
        }
        if let Some(t) = r.took {
            put!(&format!("{sep}{:.1} s", t.as_secs_f32()), dim);
        }
    } else if at < n - 2 && f == Filter::Compare {
        let (c, done) = r.set.as_ref().expect("lo dice il filtro");
        let (pad, cols, mut left) = (r.set_pad(), r.set_cols(wide), at - 1);
        let mut found = None;
        for (i, x) in c.rows.iter().enumerate() {
            let n = lines(x.long + mark(x.kind).len(), cols);
            if left < n {
                found = Some((i, x));
                break;
            }
            left -= n;
        }
        if let Some((i, x)) = found {
            let b = &c.blocks[x.block];
            // Il nome sta solo dove comincia il blocco: è lì che cambia chi parla.
            let head = left == 0 && (i == 0 || c.rows[i - 1].block != x.block);
            let who = if head { r.speaker(x.block) } else { String::new() };
            put!(&format!("{who:pad$}"), if b.apart { k.p.accent_text } else { rgb(k.scheme.ansi[6]) });
            put!(" │ ", dim);
            let text: String = mark(x.kind).chars().chain(x.text.chars()).skip(left * cols).take(cols).collect();
            let nothing = x.kind == compare::Kind::Text && x.text.is_empty() && c.rows.iter().filter(|y| y.block == x.block && y.kind == x.kind).count() == 1;
            match x.kind {
                _ if nothing => put!(tr("nessun riscontro"), dim),
                compare::Kind::Names | compare::Kind::Under => put!(&text, dim),
                compare::Kind::Text => put!(&text, fg),
                compare::Kind::Less => put!(&text, rgb(k.scheme.ansi[1])),
                compare::Kind::More => put!(&text, rgb(k.scheme.ansi[2])),
            }
            match b.who[..] {
                [one] if head => owner = Some((r.machines[done[one]].tab, pad)),
                ref all if head => names = Some((all.iter().map(|w| r.machines[done[*w]].name.as_str()).collect::<Vec<_>>().join("\n"), pad)),
                _ => {}
            }
        } else if let Some(m) = r.machines.get(left) {
            put!(&format!("{:pad$}", m.name.chars().take(NAME).collect::<String>()), k.p.accent_text);
            put!(" │ ", dim);
            let note: String = m.note().unwrap_or_default().chars().take(cols).collect();
            let bad = matches!(m.state, State::Done(Outcome::Error) | State::Failed(_));
            put!(&note, if bad { red } else { dim });
            owner = Some((m.tab, pad));
        }
    } else if at < n - 2 {
        let (pad, cols) = (r.pad(), r.cols(wide));
        let mut left = at - 1;
        for (i, m) in r.machines.iter().enumerate() {
            let (lines, note) = m.shown(f);
            let all = m.tall(f, cols);
            if left >= all {
                left -= all;
                continue;
            }
            let name = short(&m.name);
            // La riga vera, e quale dei suoi pezzi.
            let mut line = 0;
            while line < lines {
                let n = m.folds(f, line, cols);
                if left < n {
                    break;
                }
                left -= n;
                line += 1;
            }
            // Il nome sta solo dove la macchina comincia a parlare.
            let first = left == 0 && line == 0;
            let bad = matches!(m.state, State::Done(Outcome::Error) | State::Failed(_));
            if first {
                let opens = m.opens() && m.brief(f);
                sign = match m.state {
                    _ if opens => Some((i, Sign::Arrow, if bad { red } else { dim })),
                    _ if bad => Some((i, Sign::Cross, red)),
                    _ => None,
                };
                if opens {
                    tap = Some(Tap::Open);
                }
            }
            let name = if first { name } else { String::new() };
            put!("  ", dim);
            put!(&name, if bad { red } else { own(k.scheme, i) });
            put!(&format!("{:1$} │ ", "", pad - name.width()), dim);
            debug_assert!(line < lines || note);
            let part = left * cols..(left + 1) * cols;
            let mut tinted = |l: &str, base: Color32, tint: bool, from: usize| {
                let chars: Vec<char> = l.chars().collect();
                let part = part.start.max(from) - from..part.end.max(from).min(from + chars.len()) - from;
                let mut spans = vec![];
                if tint {
                    tint::scan(&chars, &mut spans);
                }
                let mut at = 0;
                for (s, tone) in spans {
                    put!(&within(&chars, &part, at..s.start), base);
                    put!(&within(&chars, &part, s.clone()), rgb(tone.of(k.scheme)));
                    at = s.end;
                }
                put!(&within(&chars, &part, at..chars.len()), base);
            };
            if line < lines {
                let r = m.brief(f).then(|| &m.rows[line]);
                if let Some(r) = r {
                    back = r.back;
                    if r.tap.is_some() {
                        tap = r.tap;
                    }
                }
                // Il log aperto appare e svanisce.
                let faint = match (m.turn, back) {
                    (_, Back::Plain) | (None, _) => 1.0,
                    (Some((since, shut)), _) => {
                        let t = crate::motion::out(since.elapsed().as_secs_f32() / TURN.as_secs_f32());
                        if shut { 1.0 - t } else { t }
                    }
                };
                fade = faint;
                match r.map(|r| &r.body) {
                    Some(Body::Made(spans)) => {
                        let mut from = 0;
                        for (ink, t) in spans {
                            let c = match ink {
                                Ink::Text => fg,
                                Ink::Dim => dim,
                                Ink::Good => green,
                                Ink::Bad => red,
                                Ink::Warn => k.p.accent_text,
                            };
                            tinted(t, c.gamma_multiply(faint), *ink == Ink::Text && k.tint && faint == 1.0, from);
                            from += t.chars().count();
                        }
                    }
                    _ => {
                        let i = match r.map(|r| &r.body) {
                            Some(Body::Src(i)) => *i,
                            _ => m.at(f, line),
                        };
                        // Nel log aperto si vede l'errore: il resto sta indietro.
                        let c = match back {
                            Back::Hit => red,
                            Back::Log if bad => dim,
                            _ => fg,
                        };
                        tinted(m.line(i), c.gamma_multiply(faint), k.tint && c == fg && faint == 1.0, 0);
                    }
                }
            } else {
                let c = match m.state {
                    State::Failed(_) | State::Done(Outcome::Error) => red,
                    State::Running | State::Waiting(_) | State::Uncertain => k.p.accent_text,
                    State::Done(_) => dim,
                };
                put!(&m.note().unwrap_or_default(), c);
            }
            who = i;
            owner = Some((m.tab, pad));
            break;
        }
    }
    if job.is_empty() {
        // Una riga senza testo sarebbe più bassa delle altre.
        job.append(" ", 0.0, TextFormat { font_id: font.clone(), ..Default::default() });
    }
    // Lo sfondo va sotto al testo, da bordo a bordo.
    let under = ui.painter().add(egui::Shape::Noop);
    let (top, across) = (ui.cursor().min, ui.available_width());
    let label = matches!(tap, Some(Tap::More | Tap::All));
    let line = ui.add(egui::Label::new(job).wrap_mode(egui::TextWrapMode::Extend).selectable(!label));
    if at == n - 2 && r.took.is_some() {
        line.clone().on_hover_text(tr("Testo e codici del terminale non sono prove per autorizzare azioni"));
    }
    if back != Back::Plain {
        let (c, a) = if back == Back::Hit { (red, 0.20) } else if sign.is_none() && matches!(r.machines.get(who).map(|m| &m.state), Some(State::Done(Outcome::Error))) { (red, 0.08) } else { (fg, 0.05) };
        let area = egui::Rect::from_min_max(top, egui::pos2(top.x + across, line.rect.bottom() + 1.0));
        ui.painter().set(under, egui::Shape::rect_filled(area, 0.0, bg.lerp_to_gamma(c, a * fade)));
    }
    let cell = ui.ctx().fonts_mut(|f| f.glyph_width(font, 'M'));
    let zone = |from: usize, n: usize| egui::Rect::from_min_size(line.rect.min + egui::vec2(cell * from as f32, 0.0), egui::vec2(cell * n as f32, line.rect.height()));
    let mut touched = None;
    let mut hot = false;
    if let Some(t) = tap {
        let area = if label { line.rect } else { zone(0, 2) };
        let q = ui.interact(area, line.id.with("apri"), egui::Sense::click()).on_hover_cursor(egui::CursorIcon::PointingHand);
        hot = q.hovered();
        let m = &r.machines[who];
        q.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, format!("{}: {}", m.name, tr("Apre il log"))));
        let q = if label { q } else { q.on_hover_text(if m.open == Open::Shut { tr("Apre il log") } else { tr("Chiude il log") }) };
        if q.clicked() {
            touched = Some((who, t));
        }
        if t == Tap::More {
            let turn = ui.ctx().animate_bool_with_time(egui::Id::unique(("altre", m.tab, r.started)), m.more, 0.16);
            duck::arrow(ui, zone(r.pad() + 5, 1).center(), turn, k.p.accent_text);
        }
    }
    if let Some((i, sign, c)) = sign {
        let at = zone(0, 1).center();
        let size = (cell * 0.5).min(5.0);
        let pen = egui::Stroke::new(1.5_f32, c);
        match sign {
            Sign::Cross => {
                let d = egui::vec2(size, size) * 0.7;
                ui.painter().line_segment([at - d, at + d], pen);
                ui.painter().line_segment([at + egui::vec2(-d.x, d.y), at + egui::vec2(d.x, -d.y)], pen);
            }
            _ => {
                let m = &r.machines[i];
                let on = m.open != Open::Shut && !m.turn.is_some_and(|t| t.1);
                let turn = ui.ctx().animate_bool_with_time(egui::Id::unique(("freccia", m.tab, r.started)), on, 0.16);
                duck::arrow(ui, at, turn, if hot { fg } else { c });
            }
        }
    }
    if let Some((all, pad)) = names {
        ui.interact(zone(0, pad), line.id.with("chi"), egui::Sense::hover()).on_hover_text(all);
    }
    if let Some((tab, pad)) = owner {
        let name = ui.interact(zone(if who == usize::MAX { 0 } else { 2 }, pad), line.id.with("vai"), egui::Sense::click()).on_hover_cursor(egui::CursorIcon::PointingHand);
        if name.on_hover_text(tr("Vai alla sua console")).clicked() {
            *out = Some(Ask::Go(tab));
        }
    }
    touched
}

#[derive(Clone, Copy)]
enum Sign {
    Cross,
    Arrow,
}

/// Per gli appunti: nome della macchina e sua risposta.
pub fn as_text(r: &Run) -> String {
    let mut s = format!("❯ {}\n", r.command);
    for m in &r.machines {
        for i in 0..if matches!(m.state, State::Done(Outcome::Nothing)) { 0 } else { m.starts.len() } {
            s += &format!("{} │ {}\n", m.name, m.line(i));
        }
        if let Some(note) = m.note() {
            s += &format!("{} │ {note}\n", m.name);
        }
    }
    s += &r.summary();
    s.push('\n');
    s
}

fn mode_name(mode: compare::Mode) -> &'static str {
    match mode {
        compare::Mode::Table => tr("Tabellare"),
        compare::Mode::Exact => tr("Letterale"),
        compare::Mode::Fields => tr("Campi chiave=valore"),
    }
}

/// Il confronto per gli appunti.
fn set_text(r: &Run) -> String {
    let mut s = format!("❯ {}\n", r.command);
    let Some((c, _)) = &r.set else { return s };
    s += mode_name(c.mode);
    if c.approximate { s += " · "; s += tr("Allineamento approssimato"); }
    s.push('\n');
    for x in &c.rows {
        s += &format!("{} │ {}{}\n", r.speaker(x.block), mark(x.kind), x.text);
    }
    // Testi uguali possono avere codici diversi.
    for m in &r.machines {
        s += &format!("{} │ {}\n", m.name, m.note().unwrap_or_default());
    }
    s += &r.summary();
    s.push('\n');
    s
}

#[cfg(test)]
mod tests {
    use super::{NAME, short, wipes};
    use unicode_width::UnicodeWidthStr;

    #[test]
    fn route_change_blocks_new_drafts_and_history() {
        use super::{Group, History, Key, Look, Route, duck, egui};
        use egui::Event;

        let mut hist = History::default();
        hist.add("❯ test", "test", "show run");
        let look = Look {
            p: &duck::palette(true), scheme: &crate::schemes::all()[0], hist: &hist,
            size: 14.0, tint: false, suggest: true, careful: true, grid: false,
        };
        let key = |key| Event::Key {
            key, physical_key: None, pressed: true, repeat: false, modifiers: Default::default(),
        };
        for (events, expected) in [
            (vec![Event::Text("s".into())], "s"),
            (vec![Event::Paste("show".into()), key(Key::ArrowRight)], "show"),
            (vec![key(Key::ArrowUp)], ""),
        ] {
            let ctx = egui::Context::default();
            let mut group = Group {
                name: "test".into(), history: vec!["ls".into()], recall: 1, ..Default::default()
            };
            let frame = |g: &mut Group, events| {
                ctx.run_ui(egui::RawInput { events, ..Default::default() }, |ui| {
                    g.show(ui, &look, 1, &[], &[], true);
                }).textures_delta.clear();
            };
            frame(&mut group, vec![]);
            group.displayed = Some(Route { question: Some("Continue?".into()), ..Default::default() });
            frame(&mut group, events);
            assert_eq!(group.input, expected);
            assert_eq!(group.stale, !expected.is_empty());
            frame(&mut group, vec![key(Key::Enter)]);
            assert_eq!(group.stale, !expected.is_empty());
        }
    }

    #[test]
    fn group_exit_reports_do_not_rewrite_input_or_count_missing_codes() {
        use super::*;
        use crate::model::{Kind, Profile};
        use crate::term::{self, Cmd};
        let sessions: Vec<_> = [Kind::Local, Kind::Ssh, Kind::Telnet, Kind::Raw, Kind::Serial].into_iter().map(|kind| {
            let (screen, shared) = term::new(&egui::Context::default(), 100, crate::schemes::all()[0].clone());
            shared.set_status(Status::Open);
            shared.set_writer(|cmd| if let Cmd::Input(bytes) = cmd { assert_eq!(bytes, b"show status\r"); });
            Session { profile: Profile::of(kind), screen, shared }
        }).collect();
        let members: Vec<_> = sessions.iter().enumerate().map(|(i, s)| Member { tab: i as u64, name: format!("lab-{i}"), s, asking: false, agent: false }).collect();
        let mut g = Group::default();
        g.run("show status", &members);
        for (s, code) in sessions.iter().zip([";0", ";17", "", "", ""]) {
            assert_eq!(s.shared.typed(), 1);
            s.shared.tap(b"show status\r\n\x1b]13");
            s.shared.tap(format!("3;D{code}\x07").as_bytes());
        }
        g.poll();
        let r = &g.runs[0];
        assert_eq!(r.results(), [1, 1, 3, 0, 0]);
        assert!(as_text(r).contains("OSC 133 D: 17"));
        assert!(!r.machines[0].note().unwrap().contains(tr("Esito non verificato")));
        assert!(r.machines[2].note().unwrap().contains(tr("Esito non verificato")));
    }

    #[test]
    fn names_are_cut_by_columns() {
        assert_eq!(short("web1"), "web1");
        assert!(short("web2 è 日本 🦆 un nome lungo").width() <= NAME);
        assert_eq!(short("日本日本日本日本日本日本"), "日本日本日本日本日");
    }

    #[test]
    fn clear_wipes_only_alone() {
        assert_eq!((wipes("clear"), wipes(" CLS ")), (Some((false, false)), Some((false, false))));
        assert_eq!((wipes("clear all"), wipes("Clear  All ")), (Some((false, true)), Some((false, true))));
        assert_eq!((wipes("clean"), wipes("clean all")), (Some((true, false)), Some((true, true))));
        for c in ["clean up", "clear mac address-table", "clear counters", "clear all sessions", ""] {
            assert_eq!(wipes(c), None);
        }
    }
}
