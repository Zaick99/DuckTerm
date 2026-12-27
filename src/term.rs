//! L'emulatore: `alacritty_terminal` più il ponte fra la sessione e l'interfaccia.
//!
//! I dati arrivano e vengono interpretati fuori dal thread dell'interfaccia; questa viene
//! svegliata una volta sola per fotogramma, qualunque sia il numero di pacchetti.

use crate::lang::tr;
use crate::tf;
use std::collections::VecDeque;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, OnceLock};
use std::time::{Duration, Instant};

use alacritty_terminal::event::{Event, EventListener, WindowSize};
use alacritty_terminal::grid::Dimensions;
use alacritty_terminal::sync::FairMutex;
use alacritty_terminal::term::{Config, Osc52, Term};
use alacritty_terminal::vte::ansi::{CursorShape, CursorStyle, Processor, StdSyncHandler};
use eframe::egui;
use tokio::sync::oneshot;

use crate::capture::{Capture, cursor_line};
use crate::schemes::Scheme;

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
pub struct Ask {
    pub title: String,
    pub text: String,
    pub danger: bool,
    /// Etichetta e se il testo si può mostrare mentre si scrive.
    pub fields: Vec<(String, bool)>,
    pub ok: &'static str,
    pub reply: oneshot::Sender<Option<Vec<String>>>,
}

#[derive(Clone, PartialEq)]
pub struct Kex {
    pub name: String,
    pub cipher: String,
    pub post_quantum: bool,
}

pub struct Shared {
    ctx: egui::Context,
    pending: AtomicBool,
    last_frame: Mutex<Instant>,
    writer: OnceLock<Box<dyn Fn(Cmd) + Send + Sync>>,
    status: Mutex<Status>,
    title: Mutex<Option<String>>,
    kex: Mutex<Option<Kex>>,
    asks: Mutex<VecDeque<Ask>>,
    size: Mutex<WindowSize>,
    scheme: Mutex<Arc<Scheme>>,
    clipboard: Mutex<Option<String>>,
    bell: AtomicBool,
    capturing: AtomicBool,
    capture: Mutex<Option<Capture>>,
}

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

impl Shared {
    pub fn wake(&self) {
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
    fn notify(&self) {
        self.ctx.request_repaint();
    }
    /// L'interfaccia sta per leggere: da qui in poi un nuovo dato deve svegliarla di nuovo.
    pub fn frame_begins(&self) {
        *lock(&self.last_frame) = Instant::now();
        self.pending.store(false, Ordering::Release);
    }
    pub fn send(&self, cmd: Cmd) {
        if let Some(w) = self.writer.get() {
            w(cmd);
        }
    }
    pub fn input(&self, bytes: impl Into<Vec<u8>>) {
        self.send(Cmd::Input(bytes.into()));
    }
    pub fn set_writer(&self, w: impl Fn(Cmd) + Send + Sync + 'static) {
        let _ = self.writer.set(Box::new(w));
    }
    pub fn status(&self) -> Status {
        lock(&self.status).clone()
    }
    pub fn set_status(&self, s: Status) {
        *lock(&self.status) = s;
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
        if self.capturing.load(Ordering::Acquire)
            && let Some(c) = &mut *lock(&self.capture)
        {
            c.feed(bytes);
        }
    }
    /// Invia un comando catturandone la risposta. Va chiamata senza tenere bloccato `screen`.
    pub fn run(&self, screen: &Screen, command: &str) {
        let prompt = cursor_line(&*screen.lock());
        *lock(&self.capture) = Some(Capture::new(prompt, self.size().num_cols.into()));
        self.capturing.store(true, Ordering::Release);
        self.input(format!("{command}\r"));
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
        let (reply, answer) = oneshot::channel();
        lock(&self.asks).push_back(Ask { title: title.into(), text: text.into(), danger, fields, ok, reply });
        self.notify();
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
            Event::PtyWrite(t) => s.input(t.into_bytes()),
            Event::Title(t) => {
                *lock(&s.title) = Some(t.chars().filter(|c| !c.is_control()).take(120).collect());
                s.wake();
            }
            Event::ResetTitle => *lock(&s.title) = None,
            Event::ClipboardStore(_, t) => {
                *lock(&s.clipboard) = Some(t);
                s.wake();
            }
            Event::ColorRequest(i, f) => {
                let c = lock(&s.scheme).index(i);
                s.input(f(c).into_bytes());
            }
            Event::TextAreaSizeRequest(f) => s.input(f(s.size()).into_bytes()),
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
        writer: OnceLock::new(),
        status: Mutex::new(Status::Connecting),
        title: Mutex::new(None),
        kex: Mutex::new(None),
        asks: Mutex::default(),
        size: Mutex::new(size),
        scheme: Mutex::new(scheme),
        clipboard: Mutex::new(None),
        bell: AtomicBool::new(false),
        capturing: AtomicBool::new(false),
        capture: Mutex::new(None),
    });
    let term = Term::new(config(scrollback), &Size { cols: 80, rows: 24 }, Proxy(shared.clone()));
    (Arc::new(FairMutex::new(term)), shared)
}

/// Dove le sessioni di rete versano ciò che ricevono.
pub struct Sink {
    screen: Screen,
    pub shared: Arc<Shared>,
    parser: Processor<StdSyncHandler>,
}

impl Sink {
    pub fn new(screen: Screen, shared: Arc<Shared>) -> Self {
        Self { screen, shared, parser: Processor::new() }
    }
    pub fn feed(&mut self, bytes: &[u8]) {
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
        self.feed(format!("\x1b[38;5;214m• {clean}\x1b[0m\r\n").as_bytes());
    }
}
