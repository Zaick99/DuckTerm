//! L'emulatore: `alacritty_terminal` più il ponte fra la sessione e l'interfaccia.
//!
//! I dati arrivano e vengono interpretati fuori dal thread dell'interfaccia; questa viene
//! svegliata una volta sola per fotogramma, qualunque sia il numero di pacchetti.

use crate::lang::tr;
use crate::tf;
use std::collections::VecDeque;
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::{Duration, Instant};

use alacritty_terminal::event::{Event, EventListener, WindowSize};
use alacritty_terminal::grid::Dimensions;
use alacritty_terminal::sync::FairMutex;
use alacritty_terminal::term::{Config, Osc52, Term};
use alacritty_terminal::vte::ansi::{CursorShape, CursorStyle, Processor, StdSyncHandler};
use eframe::egui;
use tokio::sync::oneshot;

use crate::capture::{Capture, cursor_line, full_above};
use crate::files::{Move, Remote};
use crate::journal::Journal;
use crate::schemes::Scheme;
use crate::session::tunnel::Tunnels;

/// Mai più di ~250 fotogrammi al secondo: sotto i 4 ms si scalda la CPU senza che si veda.
const FRAME: Duration = Duration::from_millis(4);

pub enum Cmd {
    Input(Vec<u8>),
    Resize(WindowSize),
    Close,
}

#[derive(Clone, PartialEq, Debug)]
pub enum Status {
    Connecting,
    Open,
    Closed(Option<String>),
}

/// Una domanda della sessione all'utente: password, impronta, codice OTP.
enum PromptKind {
    Normal,
    Easy,
    Command,
    /// Un comando rischioso: si può scegliere di non chiederlo più.
    Risky,
    Choice(Vec<(String, String)>),
}

/// Nella risposta a una scelta: solo per ciò che c'è adesso.
pub const ONLY: &str = "only";

pub struct Ask {
    /// Valore e testo delle alternative, al posto dei campi liberi.
    pub choices: Vec<(String, String)>,
    /// Dando accesso a un gruppo: se vale anche per ciò che ci si aggiunge dopo.
    pub wide: Option<bool>,
    pub literal: bool,
    pub title: String,
    pub text: String,
    pub danger: bool,
    /// Invio vale come il pulsante.
    pub easy: bool,
    /// Etichetta e se il testo si può mostrare mentre si scrive.
    pub fields: Vec<(String, bool)>,
    pub ok: &'static str,
    /// Se si può non chiederlo più, e se lo si è scelto.
    pub mute: Option<bool>,
    /// Perché lo si chiede di nuovo: la risposta di prima non andava bene.
    pub wrong: Option<&'static str>,
    pub reply: oneshot::Sender<Option<Vec<String>>>,
}

#[derive(Clone, PartialEq)]
pub struct Kex {
    pub name: String,
    pub cipher: String,
    pub post_quantum: bool,
}

fn next_generation() -> u64 {
    static NEXT: AtomicU64 = AtomicU64::new(1);
    NEXT.fetch_add(1, Ordering::Relaxed)
}

pub struct Shared {
    generation: AtomicU64,
    ctx: egui::Context,
    pending: AtomicBool,
    last_frame: Mutex<Instant>,
    writer: Mutex<Option<Arc<dyn Fn(Cmd) + Send + Sync>>>,
    status: Mutex<Status>,
    title: Mutex<Option<String>>,
    kex: Mutex<Option<Kex>>,
    asks: Mutex<VecDeque<Ask>>,
    wrong: Mutex<Option<&'static str>>,
    size: Mutex<WindowSize>,
    scheme: Mutex<Arc<Scheme>>,
    clipboard: Mutex<Option<String>>,
    bell: AtomicBool,
    claimed: AtomicBool,
    capturing: AtomicBool,
    capture: Mutex<Option<Capture>>,
    /// I file della macchina, finché è collegata in SSH.
    remote: Mutex<Option<Arc<Remote>>>,
    /// I tunnel del collegamento, finché è aperto.
    tunnels: Mutex<Option<Arc<Tunnels>>>,
    /// La cartella della shell dall'altra parte, l'ultima volta che la si è saputa.
    far: Mutex<Option<String>>,
    /// Il gettone di chi ci gira dentro, se è una shell di questo computer.
    token: Mutex<Option<String>>,
    /// Il blocco della scheda e la versione del permesso per le richieste in corso.
    pub(crate) agent_blocked: AtomicBool,
    pub(crate) agent_epoch: AtomicU64,
    /// L'ultima volta che ci ha scritto un agente.
    guest: Mutex<Option<Instant>>,
    /// Quante volte ci si è scritto.
    typed: AtomicU64,
    pub(crate) exit: crate::session::exit::Exit,
    /// Quante domande aspettano una risposta.
    asked: AtomicUsize,
    moves: Mutex<Vec<Arc<Move>>>,
    /// Il processo della shell locale.
    pub pid: Mutex<Option<u32>>,
    /// La cartella che ha detto il prompt, dove il sistema non la sa dire.
    said: Mutex<Option<std::path::PathBuf>>,
    /// L'accesso è stato rifiutato: riprovare da soli bloccherebbe l'account.
    refused: AtomicBool,
    journal: Mutex<Option<Journal>>,
    writing: AtomicBool,
    /// È arrivato qualcosa da quando si è salvato il testo.
    news: AtomicBool,
    /// Si è voluto cancellare ciò che c'era: anche da ciò che si ricorda.
    wiped: AtomicBool,
    /// Ci si è scritto dentro: una sessione solo aperta non ha niente da ricordare.
    touched: AtomicBool,
}

pub(crate) fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

/// L'esclusiva sopravvive a una riconnessione finché il vecchio proprietario non la rilascia.
pub struct Claim(Arc<Shared>);

impl Drop for Claim {
    fn drop(&mut self) {
        self.0.end_capture();
        self.0.claimed.store(false, Ordering::Release);
    }
}

impl Shared {
    pub fn fresh(&self) -> bool {
        self.news.load(Ordering::Relaxed)
    }
    pub fn touched(&self) -> bool {
        self.touched.load(Ordering::Relaxed)
    }
    pub fn wipe(&self) {
        self.wiped.store(true, Ordering::Relaxed);
        self.wake();
    }
    pub fn take_wiped(&self) -> bool {
        self.wiped.swap(false, Ordering::Relaxed)
    }
    pub fn read(&self) {
        self.news.store(false, Ordering::Relaxed);
    }
    pub fn wake(&self) {
        self.news.store(true, Ordering::Relaxed);
        if !self.pending.swap(true, Ordering::AcqRel) {
            let since = lock(&self.last_frame).elapsed();
            if since >= FRAME {
                self.ctx.request_repaint();
            } else {
                self.ctx.request_repaint_after(FRAME - since);
            }
        }
    }
    /// Per ciò che si vede anche da una scheda in secondo piano: stato e domande. I dati di
    /// una scheda nascosta, invece, non fanno ridisegnare nulla.
    pub(crate) fn notify(&self) {
        self.ctx.request_repaint();
    }
    /// L'interfaccia sta per leggere: da qui in poi un nuovo dato deve svegliarla di nuovo.
    pub fn frame_begins(&self) {
        *lock(&self.last_frame) = Instant::now();
        self.pending.store(false, Ordering::Release);
    }
    pub fn send(&self, cmd: Cmd) {
        let w = lock(&self.writer).clone();
        if let Some(w) = w {
            w(cmd);
        }
    }
    pub fn input(&self, bytes: impl Into<Vec<u8>>) {
        self.touched.store(true, Ordering::Relaxed);
        self.typed.fetch_add(1, Ordering::Relaxed);
        if !self.exit.active() { self.send(Cmd::Input(bytes.into())); }
    }
    pub fn set_writer(&self, w: impl Fn(Cmd) + Send + Sync + 'static) {
        *lock(&self.writer) = Some(Arc::new(w));
    }
    pub fn status(&self) -> Status {
        lock(&self.status).clone()
    }
    pub fn set_status(&self, s: Status) {
        *lock(&self.status) = s;
        self.notify();
    }
    /// Partita, a meno che non sia già finita: una shell che esce subito può arrivare prima di qui.
    pub fn opened(&self) {
        let mut st = lock(&self.status);
        if *st == Status::Connecting {
            *st = Status::Open;
        }
        drop(st);
        self.notify();
    }
    pub fn title(&self) -> Option<String> {
        lock(&self.title).clone()
    }
    pub fn kex(&self) -> Option<Kex> {
        lock(&self.kex).clone()
    }
    pub fn set_kex(&self, k: Kex) {
        *lock(&self.kex) = Some(k);
        self.notify();
    }
    pub fn remote(&self) -> Option<Arc<Remote>> {
        lock(&self.remote).clone()
    }
    pub fn set_remote(&self, r: Option<Arc<Remote>>) {
        *lock(&self.remote) = r;
        self.notify();
    }
    pub fn tunnels(&self) -> Option<Arc<Tunnels>> {
        lock(&self.tunnels).clone()
    }
    pub(crate) fn set_tunnels(&self, t: Option<Arc<Tunnels>>) {
        *lock(&self.tunnels) = t;
        self.notify();
    }
    pub(crate) fn context(&self) -> egui::Context {
        self.ctx.clone()
    }
    pub fn token(&self) -> Option<String> {
        lock(&self.token).clone()
    }
    pub(crate) fn set_token(&self, t: String) {
        *lock(&self.token) = Some(t);
    }
    /// Un solo comando attivo per sessione, anche se il futuro viene annullato.
    pub fn claim(self: &Arc<Self>) -> Option<Claim> {
        (!self.claimed.swap(true, Ordering::AcqRel)).then(|| Claim(self.clone()))
    }
    pub(crate) fn claimed(&self) -> bool {
        self.claimed.load(Ordering::Acquire)
    }
    pub fn generation(&self) -> u64 {
        self.generation.load(Ordering::Acquire)
    }
    pub fn typed(&self) -> u64 {
        self.typed.load(Ordering::Relaxed)
    }
    pub(crate) fn set_far(&self, d: String) {
        *lock(&self.far) = Some(d);
        self.notify();
    }
    pub fn far(&self) -> Option<String> {
        lock(&self.far).clone()
    }
    /// Finisce dopo `t` in cui non si stava aspettando chi usa l'app.
    pub(crate) async fn idle_for(&self, t: Duration) {
        const STEP: Duration = Duration::from_millis(100);
        let mut left = t;
        while !left.is_zero() {
            tokio::time::sleep(STEP).await;
            if self.asked.load(Ordering::Relaxed) == 0 {
                left = left.saturating_sub(STEP);
            }
        }
    }
    /// La cartella in cui sta la shell locale.
    pub fn folder(&self) -> Option<std::path::PathBuf> {
        (*lock(&self.pid)).and_then(crate::files::folder_of).or_else(|| lock(&self.said).clone())
    }
    /// Il percorso scritto sopra il prompt, con `~` per la cartella personale.
    pub fn say_folder(&self, text: &str) {
        let home = crate::files::here::home();
        let p = match text.strip_prefix('~') {
            Some(r) => home.join(r.trim_start_matches(['/', '\\'])),
            None => text.into(),
        };
        let mut s = lock(&self.said);
        if s.as_ref() != Some(&p) && p.is_absolute() && p.is_dir() {
            *s = Some(p);
        }
    }
    pub fn moving(&self, m: Arc<Move>) {
        lock(&self.moves).push(m);
        self.notify();
    }
    /// Le copie da mostrare; quelle per cui `keep` è falso si dimenticano.
    pub fn moves(&self, keep: impl Fn(&Move) -> bool) -> Vec<Arc<Move>> {
        let mut m = lock(&self.moves);
        m.retain(|x| keep(x));
        m.clone()
    }
    pub fn size(&self) -> WindowSize {
        *lock(&self.size)
    }
    pub fn set_size(&self, s: WindowSize) {
        *lock(&self.size) = s;
        self.send(Cmd::Resize(s));
    }
    pub fn set_scheme(&self, s: Arc<Scheme>) {
        *lock(&self.scheme) = s;
    }
    pub fn take_clipboard(&self) -> Option<String> {
        lock(&self.clipboard).take()
    }
    pub fn take_bell(&self) -> bool {
        self.bell.swap(false, Ordering::AcqRel)
    }
    pub fn next_ask(&self) -> Option<Ask> {
        let mut q = lock(&self.asks);
        q.retain(|a| !a.reply.is_closed());
        q.pop_front()
    }
    pub fn has_ask(&self) -> bool {
        lock(&self.asks).iter().any(|a| !a.reply.is_closed())
    }
    /// Ogni byte ricevuto passa di qui; costa una lettura atomica se nessuno sta catturando.
    pub fn tap(&self, bytes: &[u8]) {
        self.exit.feed(bytes);
        if self.capturing.load(Ordering::Acquire)
            && let Some(c) = &mut *lock(&self.capture)
        {
            c.feed(bytes);
        }
        if self.writing.load(Ordering::Acquire)
            && let Some(j) = &mut *lock(&self.journal)
        {
            j.feed(bytes);
        }
    }
    /// Comincia a registrare, o smette.
    pub fn record(&self, j: Option<Journal>) {
        self.writing.store(j.is_some(), Ordering::Release);
        *lock(&self.journal) = j;
    }
    /// Il file in cui si sta registrando.
    pub fn recording(&self) -> Option<std::path::PathBuf> {
        lock(&self.journal).as_ref().map(|j| j.path.clone())
    }
    /// La prossima domanda dirà cosa non andava nella risposta.
    pub fn wrong(&self, why: &'static str) {
        *lock(&self.wrong) = Some(why);
    }
    /// Ritira le domande in coda: chi le ha fatte riceve un no.
    pub(crate) fn drop_asks(&self) {
        lock(&self.asks).clear();
    }
    pub fn refuse(&self) {
        self.refused.store(true, Ordering::Release);
    }
    pub fn refused(&self) -> bool {
        self.refused.load(Ordering::Acquire)
    }
    /// Pronta per un altro collegamento, con lo stesso schermo e lo stesso registro.
    pub(crate) fn renew(&self) {
        self.generation.store(next_generation(), Ordering::Release);
        self.end_capture();
        self.refused.store(false, Ordering::Release);
        *lock(&self.kex) = None;
        *lock(&self.title) = None;
        *lock(&self.writer) = None;
        lock(&self.asks).clear();
        *lock(&self.wrong) = None;
        self.set_status(Status::Connecting);
    }
    /// Invia un comando catturandone la risposta. Va chiamata senza tenere bloccato `screen`.
    pub fn run(&self, screen: &Screen, command: &str) {
        let (prompt, above) = {
            let t = screen.lock();
            (cursor_line(&t), full_above(&t))
        };
        let mut c = Capture::new(prompt, self.size().num_cols.into());
        c.above = above;
        *lock(&self.capture) = Some(c);
        self.capturing.store(true, Ordering::Release);
        self.input(format!("{command}\r"));
    }
    /// Segna che adesso scrive un agente.
    pub(crate) fn hosted(&self) {
        *lock(&self.guest) = Some(Instant::now());
    }
    fn hosting(&self) -> bool {
        lock(&self.guest).is_some_and(|t| t.elapsed() < Duration::from_secs(2))
    }
    /// Una riga sopra al prompt, che resta nel testo della console con ciò che segue.
    pub(crate) fn sign(&self, screen: &Screen, who: &str) {
        // ConPTY ridisegna da sé il suo schermo: una riga in più lo sfaserebbe.
        if cfg!(windows) && self.token().is_some() {
            return;
        }
        let who: String = who.chars().filter(|c| !c.is_control()).take(60).collect();
        // Scende e risale, così in fondo allo schermo c'è posto; poi apre una riga sopra al prompt.
        let line = format!("\x1bD\x1b[A\x1b7\x1b[L\r\x1b[0;38;5;208m● {who}\x1b[0m\x1b8\x1b[B");
        Processor::<alacritty_terminal::vte::ansi::StdSyncHandler>::new().advance(&mut *screen.lock(), line.as_bytes());
        self.notify();
    }
    pub fn with_capture<R>(&self, f: impl FnOnce(&mut Capture) -> R) -> Option<R> {
        lock(&self.capture).as_mut().map(f)
    }
    pub fn end_capture(&self) {
        self.capturing.store(false, Ordering::Release);
        *lock(&self.capture) = None;
    }
    /// `None` se l'utente annulla o chiude la scheda.
    pub async fn ask(
        &self,
        title: impl Into<String>,
        text: impl Into<String>,
        fields: Vec<(String, bool)>,
        ok: &'static str,
        danger: bool,
    ) -> Option<Vec<String>> {
        self.pose(title.into(), text.into(), fields, ok, danger, PromptKind::Normal).await
    }

    pub(crate) async fn choose(&self, title: String, text: String, choices: Vec<(String, String)>, ok: &'static str) -> Option<(String, bool)> {
        let said = self.pose(title, text, vec![], ok, false, PromptKind::Choice(choices)).await?;
        let wide = !said.iter().skip(1).any(|x| x == ONLY);
        Some((said.into_iter().next()?, wide))
    }

    /// Una domanda senza rischi: basta Invio.
    pub async fn agree(&self, title: String, text: &str, ok: &'static str) -> bool {
        self.pose(title, text.into(), vec![], ok, false, PromptKind::Easy).await.is_some()
    }

    pub(crate) async fn confirm_command(&self, title: &str, text: String, ok: &'static str) -> bool {
        self.pose(title.into(), text, vec![], ok, true, PromptKind::Command).await.is_some()
    }

    pub(crate) async fn confirm_risky(&self, title: &str, text: String, ok: &'static str) -> bool {
        self.pose(title.into(), text, vec![], ok, true, PromptKind::Risky).await.is_some()
    }

    async fn pose(&self, title: String, text: String, fields: Vec<(String, bool)>, ok: &'static str, danger: bool, kind: PromptKind) -> Option<Vec<String>> {
        let easy = matches!(kind, PromptKind::Easy);
        let literal = matches!(kind, PromptKind::Command | PromptKind::Risky);
        let mute = matches!(kind, PromptKind::Risky).then_some(false);
        let wide = matches!(kind, PromptKind::Choice(_)).then_some(true);
        let choices = if let PromptKind::Choice(items) = kind { items } else { vec![] };
        let (reply, answer) = oneshot::channel();
        let wrong = lock(&self.wrong).take();
        lock(&self.asks).push_back(Ask { choices, wide, title, text, literal, danger, easy, fields, ok, mute, wrong, reply });
        self.notify();
        struct Out<'a>(&'a AtomicUsize);
        impl Drop for Out<'_> {
            fn drop(&mut self) {
                self.0.fetch_sub(1, Ordering::Relaxed);
            }
        }
        self.asked.fetch_add(1, Ordering::Relaxed);
        let _out = Out(&self.asked);
        answer.await.ok().flatten()
    }
}

#[derive(Clone)]
pub struct Proxy(pub Arc<Shared>);

impl EventListener for Proxy {
    // Chiamata con il terminale già bloccato: qui non si tocca mai `term`.
    fn send_event(&self, event: Event) {
        let s = &self.0;
        match event {
            // Risponde il terminale, non chi scrive.
            Event::PtyWrite(t) => s.send(Cmd::Input(t.into_bytes())),
            Event::Title(t) => {
                let t: String = t.chars().filter(|c| !c.is_control()).collect();
                *lock(&s.title) = Some(crate::session::local::plain_title(&t).chars().take(120).collect());
                s.wake();
            }
            Event::ResetTitle => *lock(&s.title) = None,
            // Di più non è una riga da copiare: è qualcuno che vuole riempire la memoria.
            Event::ClipboardStore(_, t) if t.len() > 1024 * 1024 => {}
            Event::ClipboardStore(_, t) => {
                *lock(&s.clipboard) = Some(t);
                s.wake();
            }
            Event::ColorRequest(i, f) => {
                let c = lock(&s.scheme).index(i);
                s.send(Cmd::Input(f(c).into_bytes()));
            }
            Event::TextAreaSizeRequest(f) => s.send(Cmd::Input(f(s.size()).into_bytes())),
            Event::Bell => {
                s.bell.store(true, Ordering::Release);
                s.wake();
            }
            Event::ChildExit(code) => {
                s.set_status(Status::Closed((!code.success()).then(|| match code.code() {
                    Some(c) => tf!("Terminato con codice {}", c),
                    None => tr("Terminato da un segnale").into(),
                })));
            }
            Event::Exit => {
                let mut st = lock(&s.status);
                if !matches!(*st, Status::Closed(_)) {
                    *st = Status::Closed(None);
                }
                drop(st);
                s.notify();
            }
            Event::Wakeup | Event::MouseCursorDirty | Event::CursorBlinkingChange => s.wake(),
            // Leggere gli appunti a richiesta del server li regalerebbe a chiunque.
            Event::ClipboardLoad(..) => {}
        }
    }
}

pub struct Size {
    pub cols: usize,
    pub rows: usize,
}

impl Dimensions for Size {
    fn total_lines(&self) -> usize {
        self.rows
    }
    fn screen_lines(&self) -> usize {
        self.rows
    }
    fn columns(&self) -> usize {
        self.cols
    }
}

pub type Screen = Arc<FairMutex<Term<Proxy>>>;

pub fn config(scrollback: usize) -> Config {
    Config { scrolling_history: scrollback, osc52: Osc52::OnlyCopy, default_cursor_style: CursorStyle { shape: CursorShape::Beam, blinking: false }, ..Default::default() }
}

pub fn new(ctx: &egui::Context, scrollback: usize, scheme: Arc<Scheme>) -> (Screen, Arc<Shared>) {
    let size = WindowSize { num_lines: 24, num_cols: 80, cell_width: 8, cell_height: 16 };
    let shared = Arc::new(Shared {
        ctx: ctx.clone(),
        pending: AtomicBool::new(false),
        last_frame: Mutex::new(Instant::now()),
        writer: Mutex::new(None),
        status: Mutex::new(Status::Connecting),
        title: Mutex::new(None),
        kex: Mutex::new(None),
        asks: Mutex::default(),
        wrong: Mutex::default(),
        size: Mutex::new(size),
        scheme: Mutex::new(scheme),
        clipboard: Mutex::new(None),
        bell: AtomicBool::new(false),
        claimed: AtomicBool::new(false),
        capturing: AtomicBool::new(false),
        capture: Mutex::new(None),
        remote: Mutex::new(None),
        tunnels: Mutex::new(None),
        far: Mutex::new(None),
        agent_blocked: AtomicBool::new(false),
        agent_epoch: AtomicU64::new(0),
        token: Mutex::new(None),
        guest: Mutex::new(None),
        generation: AtomicU64::new(next_generation()),
        typed: AtomicU64::new(0),
        exit: Default::default(),
        asked: AtomicUsize::new(0),
        moves: Mutex::default(),
        pid: Mutex::default(),
        said: Mutex::default(),
        refused: AtomicBool::new(false),
        journal: Mutex::new(None),
        writing: AtomicBool::new(false),
        news: AtomicBool::new(false),
        wiped: AtomicBool::new(false),
        touched: AtomicBool::new(false),
    });
    let term = Term::new(config(scrollback), &Size { cols: 80, rows: 24 }, Proxy(shared.clone()));
    (Arc::new(FairMutex::new(term)), shared)
}

/// Una sequenza OSC mai chiusa (un server ostile, un file binario) resterebbe tutta in memoria:
/// oltre un tetto la si annulla, e si scarta fino alla sua fine.
#[derive(Default)]
pub(crate) struct Guard {
    state: Seq,
    long: usize,
}

#[derive(Default, PartialEq, Clone, Copy)]
enum Seq {
    #[default]
    Ground,
    Esc,
    Osc,
}

impl Guard {
    const MOST: usize = 1024 * 1024;

    /// Quanti byte restano, spostati all'inizio.
    pub fn pass(&mut self, b: &mut [u8]) -> usize {
        // Quasi sempre non c'è niente da togliere.
        if self.state == Seq::Ground && !b.contains(&0x1b) {
            return b.len();
        }
        let mut n = 0;
        for i in 0..b.len() {
            let c = b[i];
            let mut keep = Some(c);
            self.state = match (self.state, c) {
                (_, 0x1b) => Seq::Esc,
                (_, 0x18 | 0x1a) => Seq::Ground,
                (Seq::Esc, b']') => {
                    self.long = 0;
                    Seq::Osc
                }
                // Dentro una sequenza i caratteri di controllo non la interrompono.
                (Seq::Esc, 0..0x20 | 0x7f) => Seq::Esc,
                (Seq::Osc, 0x07) => Seq::Ground,
                (Seq::Osc, _) => {
                    self.long += 1;
                    // CAN annulla la sequenza; dopo, niente.
                    keep = (self.long <= Self::MOST).then_some(if self.long == Self::MOST { 0x18 } else { c });
                    Seq::Osc
                }
                _ => Seq::Ground,
            };
            if let Some(c) = keep {
                b[n] = c;
                n += 1;
            }
        }
        n
    }
}

/// Solo all'avvio della shell. Conserva colori, titolo e modalità anche se
/// spezzati tra letture; al primo testo o movimento esplicito non interviene più.
#[derive(Default, PartialEq)]
pub(crate) enum FirstRow {
    #[default]
    Done,
    Start,
    Escape,
    CsiStart,
    Csi,
    Title,
    TitleEscape,
}

impl FirstRow {
    pub(crate) fn pass(&mut self, data: &mut [u8]) -> usize {
        use FirstRow::*;
        let mut out = 0;
        for i in 0..data.len() {
            if *self == Done {
                if i != out { data.copy_within(i.., out); }
                return out + data.len() - i;
            }
            let byte = data[i];
            *self = match (&*self, byte) {
                (Start, b'\r' | b'\n') => continue,
                (Start, 0x1b) => Escape,
                (Start, 0 | 7) => Start,
                (Escape, b'[') => CsiStart,
                (Escape, b']') => Title,
                (Title, 7) | (TitleEscape, b'\\') => Start,
                (Title, 0x1b) => TitleEscape,
                (Title, _) => Title,
                // `clear` torna all'origine prima di cancellare lo schermo.
                (CsiStart, b'H' | b'f') => Start,
                (CsiStart | Csi, 0x20..=0x3f) => Csi,
                (CsiStart | Csi, b'm' | b'h' | b'l' | b'K' | b'J') => Start,
                _ => Done,
            };
            data[out] = byte;
            out += 1;
        }
        out
    }
}

/// Dove le sessioni di rete versano ciò che ricevono.
pub struct Sink {
    screen: Screen,
    pub shared: Arc<Shared>,
    parser: Processor<StdSyncHandler>,
    guard: Guard,
    pub(crate) first: FirstRow,
    last: Instant,
}

impl Sink {
    pub fn new(screen: Screen, shared: Arc<Shared>) -> Self {
        Self { screen, shared, parser: Processor::new(), guard: Guard::default(), first: FirstRow::Done, last: Instant::now() }
    }
    /// Da quanto non arriva niente.
    pub(crate) fn quiet(&self) -> Duration {
        self.last.elapsed()
    }
    /// La riga su cui sta il cursore.
    pub(crate) fn line(&self) -> String {
        cursor_line(&*self.screen.lock())
    }
    /// Porta in cima la riga del cursore: ciò che c'era sopra scorre, e lì si ritrova.
    pub(crate) fn lift(&mut self) {
        let at = self.screen.lock().grid().cursor.point;
        if at.line.0 > 0 {
            self.feed(format!("\x1b[{}S\x1b[1;{}H", at.line.0, at.column.0 + 1).as_bytes());
        }
    }
    pub fn feed(&mut self, bytes: &[u8]) {
        self.last = Instant::now();
        let mut own = bytes.to_vec();
        let n = self.guard.pass(&mut own);
        own.truncate(n);
        // Ciò che ha fatto un agente deve restare: il suo `clear` non cancella lo storico.
        const WIPE: &[u8] = b"\x1b[3J";
        if self.shared.hosting() {
            while let Some(i) = own.windows(WIPE.len()).position(|w| w == WIPE) {
                own.drain(i..i + WIPE.len());
            }
        }
        if self.first != FirstRow::Done && self.shared.typed() != 0 {
            self.first = FirstRow::Done;
        }
        let len = self.first.pass(&mut own);
        let bytes = &own[..len];
        // A pezzi, per restituire il blocco all'interfaccia anche sotto un `cat` enorme.
        for part in bytes.chunks(16 * 1024) {
            self.parser.advance(&mut *self.screen.lock(), part);
        }
        self.shared.tap(bytes);
        self.shared.wake();
    }
    /// Un messaggio di DuckTerm dentro il terminale, distinto da ciò che scrive il server.
    pub fn note(&mut self, text: &str) {
        let clean: String = text.chars().filter(|c| !c.is_control()).collect();
        self.feed(format!("\x1b[33m• {clean}\x1b[0m\r\n").as_bytes());
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn first_row_is_only_trimmed_once() {
        let input = b"\x1b]0;title\x1b\\\x1b[?2004h\r\n\x1b[32m\n  hello\r\n\r\nworld";
        for size in 1..=input.len() {
            let mut first = FirstRow::Start;
            let mut out = Vec::new();
            for part in input.to_vec().chunks_mut(size) {
                let n = first.pass(part);
                out.extend_from_slice(&part[..n]);
            }
            assert_eq!(out, b"\x1b]0;title\x1b\\\x1b[?2004h\x1b[32m  hello\r\n\r\nworld");
        }
    }

    #[test]
    fn an_endless_sequence_is_cut() {
        let mut g = Guard::default();
        let mut all = vec![];
        let mut go = |g: &mut Guard, b: &[u8]| {
            let mut b = b.to_vec();
            let n = g.pass(&mut b);
            all.extend_from_slice(&b[..n]);
        };
        go(&mut g, b"a\x1b]0;titolo\x07b\x1b");
        go(&mut g, b"]52;c;");
        for _ in 0..300 {
            go(&mut g, &[b'x'; 10_000]);
        }
        go(&mut g, b"\x1b\\fine\x1b[1mok");
        assert!(all.starts_with(b"a\x1b]0;titolo\x07b\x1b]52;c;xxx"));
        assert!(all.ends_with(b"xx\x18\x1b\\fine\x1b[1mok"));
        assert!(all.len() < Guard::MOST + 60);
    }

    #[test]
    fn a_shell_that_ends_at_once_does_not_look_open() {
        let (_, s) = new(&egui::Context::default(), 10, crate::schemes::pick("", true));
        s.opened();
        assert!(s.status() == Status::Open);
        s.set_status(Status::Closed(None));
        s.opened();
        assert!(s.status() == Status::Closed(None));
    }
}
