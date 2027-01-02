//! Il terminale sullo schermo: disegno, tastiera, mouse, ricerca.

use std::collections::HashMap;
use std::hash::{Hash, Hasher};
use std::sync::Arc;
use std::time::{Duration, Instant};

use alacritty_terminal::event::{EventListener, WindowSize};
use alacritty_terminal::grid::{Dimensions, Scroll};
use alacritty_terminal::index::{Column, Line, Point, Side};
use alacritty_terminal::selection::{Selection, SelectionType};
use alacritty_terminal::term::cell::Flags;
use alacritty_terminal::term::search::Match;
use alacritty_terminal::term::{Term, TermMode, viewport_to_point};
use alacritty_terminal::vte::ansi::{Color, CursorShape, NamedColor, Rgb};
use eframe::egui::text::{LayoutJob, TextFormat};
use eframe::egui::{self, Color32, CornerRadius, Event, FontFamily, FontId, Id, ImeEvent, Key, MouseWheelUnit, PointerButton, Pos2, Rect, Sense, Stroke, StrokeKind, Ui, pos2, vec2};

use crate::sight::{Found, Place, Sight};
use crate::keys;
use crate::model::{Kind, Settings};
use crate::schemes::{self, Scheme};
use crate::capture;
use crate::duck;
use crate::lang::tr;
use crate::history::{self, History};
use crate::session::Session;
use crate::term::{Size, Status};
use crate::tint;

mod text;
#[cfg(not(any(target_os = "android", target_os = "ios")))]
mod reader;

const PAD: f32 = 6.0;

#[derive(Clone, Copy, PartialEq)]
struct Look {
    fg: Color32,
    bg: Color32,
    underline: bool,
    strike: bool,
    bold: bool,
    italic: bool,
}

struct Cell {
    c: char,
    rest: Option<Box<str>>,
    spacer: bool,
    wide: bool,
    /// Il programma non le ha dato un colore: si può colorare per significato.
    plain: bool,
    look: Look,
}

impl Cell {
    fn chars(&self) -> impl Iterator<Item = char> + '_ {
        std::iter::once(self.c).chain(self.rest.as_deref().unwrap_or_default().chars())
    }
}

/// Larghezza e altezza di una cella per un certo font, misurate una volta.
#[derive(Default)]
struct Metrics {
    key: (u32, u32),
    cell: egui::Vec2,
    fits: HashMap<char, bool>,
}

#[derive(Default)]
pub struct View {
    size: (usize, usize),
    /// L'ultima misura detta alla sessione.
    told: (usize, usize),
    cells: Vec<Cell>,
    metrics: Metrics,
    wheel: f32,
    /// Pulsante del mouse segnalato al programma remoto e ultima cella comunicata.
    reported: Option<(u8, Point<usize>)>,
    selecting: bool,
    /// I file premuti: portati fuori dal terminale si copiano.
    pub held: Option<Found>,
    /// Il tasto destro su un nome: dove, cosa c'è sotto, e da quando si cerca.
    menu: Option<(egui::Pos2, Found, Instant)>,
    pub session_menu: Option<Pos2>,
    /// La misura che servirebbe, e da quando.
    want: ((usize, usize), f64),
    /// Li si sta portando fuori: la selezione resta ferma.
    pub carried: bool,
    pub find: Option<Find>,
    /// Mentre i riquadri si spostano le sessioni non sanno nulla: si ridimensiona una volta, alla fine.
    pub still: bool,
    /// Col dito si scorre; dopo una pressione lunga si allarga la selezione.
    touch_select: bool,
    pub sticky_alt: bool,
    /// Si sta toccando la barra dei tasti: chi aveva la tastiera la tiene.
    pub hold: bool,
    typed: bool,
    /// Righe al secondo che restano dopo aver lasciato lo schermo.
    fling: f32,
    /// Il carattere quando le due dita si sono posate, e quanto si sono allargate.
    pinch: Option<(f32, f32)>,
    /// Ctrl dalla barra dei tasti Android: vale per il prossimo carattere.
    pub sticky_ctrl: bool,
    /// Le righe che continuano in quella dopo.
    wraps: Vec<bool>,
    continued: bool,
    input_row: Option<usize>,
    spans: Vec<(std::ops::Range<usize>, tint::Tone)>,
    typing: Option<Typing>,
    /// Comando inviato prima che la sua eco arrivasse: prompt, ultime lettere, scadenza.
    late: Option<(String, String, Instant)>,
    /// Il comando che sta girando.
    job: Option<Job>,
    ghost: String,
    ghost_at: Option<Rect>,
}

/// La riga di comando in corso: cosa c'era prima che si cominciasse a scrivere, e le ultime
/// lettere battute, per sapere se l'eco è arrivata.
struct Typing {
    prompt: String,
    tail: String,
}

/// Un comando dato dal prompt: è finito quando il prompt torna.
struct Job {
    prompt: String,
    command: String,
    since: Instant,
    /// Un prompt diverso da quello di prima (`cd`), e da quando sta fermo lì.
    other: Option<(String, Instant)>,
}

#[derive(Default)]
pub struct Find {
    pub text: String,
    pub focus: bool,
    /// Dove compare, dall'alto in basso, e quale si sta guardando.
    all: Vec<Match>,
    at: usize,
    /// Per quale testo e quale contenuto si è cercato, con quanto storico, e quando.
    was: Option<(String, u64, usize, Instant)>,
}

impl Find {
    /// Mentre scorre altro testo non si ricerca a ogni riga.
    const REST: Duration = Duration::from_millis(250);

    /// Quale si guarda e quante sono; nulla se non si cerca niente.
    pub fn count(&self) -> Option<(usize, usize)> {
        let n = self.all.len();
        (!self.text.is_empty()).then_some((if n == 0 { 0 } else { self.at + 1 }, n))
    }

    /// Ricerca se il testo o lo schermo sono cambiati. Torna quanto aspettare, se è presto.
    fn refresh<T: EventListener>(&mut self, t: &mut Term<T>) -> Option<Duration> {
        let mut h = std::hash::DefaultHasher::new();
        t.columns().hash(&mut h);
        t.history_size().hash(&mut h);
        for l in 0..t.screen_lines() as i32 {
            for c in &t.grid()[Line(l)][..] {
                c.c.hash(&mut h);
                c.zerowidth().hash(&mut h);
                c.flags.bits().hash(&mut h);
            }
        }
        let key = h.finish();
        let typed = self.was.as_ref().is_none_or(|w| w.0 != self.text);
        if let Some((_, k, hist, since)) = &mut self.was
            && !typed
        {
            // Ciò che è scorso in su, nel frattempo, si segue.
            let by = t.history_size() as i32 - *hist as i32;
            if by != 0 {
                self.all.iter_mut().for_each(|m| *m = Point::new(m.start().line - by, m.start().column)..=Point::new(m.end().line - by, m.end().column));
                *hist = t.history_size();
            }
            if *k == key {
                return None;
            }
            if let Some(left) = Self::REST.checked_sub(since.elapsed()).filter(|d| !d.is_zero()) {
                return Some(left);
            }
        }
        self.all.clear();
        if !self.text.is_empty() {
            text::find(t, &self.text, &mut self.all);
        }
        self.was = Some((self.text.clone(), key, t.history_size(), Instant::now()));
        if typed {
            // La più vicina risalendo da ciò che si sta guardando.
            let low = Line(t.screen_lines() as i32 - 1 - t.grid().display_offset() as i32);
            self.at = self.all.partition_point(|m| m.start().line <= low).saturating_sub(1);
            self.reveal(t);
        }
        self.at = self.at.min(self.all.len().saturating_sub(1));
        None
    }

    /// Porta in vista quella che si guarda, con del testo attorno.
    fn reveal<T: EventListener>(&self, t: &mut Term<T>) {
        let Some(m) = self.all.get(self.at) else { return };
        let (rows, off) = (t.screen_lines() as i32, t.grid().display_offset() as i32);
        let y = m.start().line.0 + off;
        if !(1..rows - 1).contains(&y) {
            t.scroll_display(Scroll::Delta(rows / 2 - y));
        }
    }
}

/// Cosa chiede la vista all'applicazione.
pub enum Out {
    Paste(String),
    /// Incollare ciò che c'è negli appunti, testo o file.
    Clip,
    /// Dei file della sessione, da mettere nella cartella Download.
    Fetch(Vec<String>),
    /// Dei file della sessione, da aprire col loro programma.
    Open(Vec<String>),
    /// Due dita: il carattere nuovo.
    Zoom(f32),
    Reconnect,
    /// Un comando dato dal prompt, da ricordare.
    Ran(String),
}

fn color(c: Rgb) -> Color32 {
    Color32::from_rgb(c.r, c.g, c.b)
}

pub fn focus_id(tab: u64) -> Id {
    Id::unique(("terminale", tab))
}

/// Una riga come la si è stampata, anche se lo schermo l'ha spezzata; e dove comincia.
fn whole_line<T>(t: &Term<T>, mut l: Line) -> (Line, String) {
    use alacritty_terminal::grid::Dimensions;
    use alacritty_terminal::term::cell::Flags;
    let last = t.last_column();
    let wraps = |l: Line| t.grid()[l][last].flags.contains(Flags::WRAPLINE);
    while l > t.topmost_line() && wraps(l - 1) {
        l -= 1_i32;
    }
    let (first, mut out) = (l, String::new());
    loop {
        // Una lettera per cella, anche per quelle larghe: così le colonne tornano.
        out.extend((0..=last.0).map(|c| t.grid()[l][Column(c)].c));
        if !wraps(l) || l >= t.bottommost_line() || out.len() > 16_384 {
            return (first, out.trim_end().to_string());
        }
        l += 1;
    }
}

/// Cerca i file sotto al puntatore, sulla macchina della sessione.
fn sight<T>(t: &Term<T>, at: Point, chosen: bool, s: &Session) -> Option<Found>
where
    T: EventListener,
{
    use alacritty_terminal::grid::Dimensions;
    if t.mode().contains(TermMode::ALT_SCREEN) {
        return None;
    }
    let place = match s.shared.remote() {
        Some(r) => Place::There(r),
        None if s.profile.kind == Kind::Local => Place::Here(s.shared.folder()?),
        None => return None,
    };
    let (mut first, line) = whole_line(t, at.line);
    let mut x = Sight::default();
    if chosen {
        x.lines = t.selection_to_string()?.lines().take(2000).map(String::from).collect();
        first = whole_line(t, t.selection.as_ref()?.to_range(t)?.start.line).0;
    } else {
        x.at = Some((at.line.0 - first.0) as usize * t.columns() + at.column.0);
        x.lines = vec![line];
    }
    while first > t.topmost_line() && x.above.len() < 3000 {
        let (l, text) = whole_line(t, first - 1);
        first = l;
        x.above.push(text);
    }
    let mut last = at.line.0 + 1;
    while last <= t.bottommost_line().0 && x.below.len() < 3000 {
        x.below.push((0..t.columns()).map(|c| t.grid()[Line(last)][Column(c)].c).collect::<String>().trim_end().into());
        last += 1;
    }
    Some(crate::sight::find(place, x))
}

/// Un programma a tutto schermo si ridisegna da sé: non si tocca.
fn wipe<T: EventListener>(t: &mut Term<T>) {
    if t.mode().contains(TermMode::ALT_SCREEN) {
        return;
    }
    roll(t);
    t.grid_mut().clear_history();
}

/// Il prompt torna in cima, con il percorso che gli sta sopra: il resto sale nello storico.
fn roll<T: EventListener>(t: &mut Term<T>) {
    use alacritty_terminal::term::cell::Flags;
    if t.mode().contains(TermMode::ALT_SCREEN) {
        return;
    }
    t.selection = None;
    t.scroll_display(Scroll::Bottom);
    let (mut up, rows, last) = (t.grid().cursor.point.line.0, t.screen_lines() as i32, t.last_column());
    let first = |mut l: i32| {
        while l > 0 && t.grid()[Line(l - 1)][last].flags.contains(Flags::WRAPLINE) {
            l -= 1;
        }
        l
    };
    up = first(up);
    if up > 0 && t.grid()[Line(up)][Column(0)].c == '❯' {
        up = first(up - 1);
    }
    let g = t.grid_mut();
    if up > 0 {
        g.scroll_up(&(Line(0)..Line(rows)), up as usize);
        g.cursor.point.line -= up;
    }
}

/// Cambia misura. Andando a capo le righe lunghe spingono in su le altre: se sotto c'è posto
/// vuoto si usa prima quello, e ciò che si leggeva resta. `apart`: chi scrive tiene un suo schermo.
fn fit<T: alacritty_terminal::event::EventListener>(t: &mut Term<T>, cols: usize, rows: usize, apart: bool) {
    let before = t.history_size();
    t.resize(Size { cols, rows });
    if apart || t.mode().contains(TermMode::ALT_SCREEN) {
        return;
    }
    let at = t.grid().cursor.point.line.0;
    let empty = |l: i32| (0..cols).all(|c| t.grid()[Line(l)][Column(c)].c == ' ');
    let free = (at + 1..rows as i32).rev().take_while(|l| empty(*l)).count();
    let back = free.min(t.history_size().saturating_sub(before));
    if back > 0 && back < rows {
        t.resize(Size { cols, rows: rows - back });
        t.resize(Size { cols, rows });
    }
}

impl Job {
    fn new(prompt: &str, command: &str) -> Self {
        Job { prompt: prompt.into(), command: command.trim().into(), since: Instant::now(), other: None }
    }

    /// Se il prompt è tornato.
    fn over<T>(&mut self, t: &Term<T>) -> bool {
        if t.mode().contains(TermMode::ALT_SCREEN) {
            return false;
        }
        let (now, was) = (capture::cursor_line(t), self.prompt.trim());
        let now = now.trim();
        if now == was {
            return true;
        }
        // Una riga che finisce per caso con `#` o `%` non resta lì.
        if !capture::is_prompt(now) || now.chars().next_back() != was.chars().next_back() || now.starts_with(was) {
            self.other = None;
            return false;
        }
        match &self.other {
            Some((l, since)) if l == now => since.elapsed() > Duration::from_millis(1500),
            _ => {
                self.other = Some((now.into(), Instant::now()));
                false
            }
        }
    }
}

/// Le ultime righe sopra al prompt parlano di un errore.
fn sour<T>(t: &Term<T>) -> bool {
    let mut l: Line = t.grid().cursor.point.line - 1_i32;
    let mut left = 4;
    while l >= t.topmost_line() && left > 0 {
        let s: String = t.grid()[l][..].iter().map(|c| c.c).collect();
        if !s.trim().is_empty() {
            if capture::is_error(&s) {
                return true;
            }
            left -= 1;
        }
        l -= 1_i32;
    }
    false
}

impl View {
    /// Il comando appena finito, quanto è durato e se è andato male. Una volta sola.
    pub fn finished(&mut self, s: &Session) -> Option<(String, Duration, bool)> {
        let job = self.job.as_mut()?;
        if s.shared.status() != Status::Open {
            self.job = None;
            return None;
        }
        let bad = {
            let t = s.screen.lock();
            if !job.over(&*t) {
                return None;
            }
            sour(&*t)
        };
        self.job.take().map(|j| (j.command, j.since.elapsed(), bad))
    }

    /// Da quanto gira il comando in corso.
    pub fn job_age(&self) -> Option<Duration> {
        self.job.as_ref().map(|j| j.since.elapsed())
    }

    /// Porta la griglia a `rows` righe senza toccare le colonne. A schermo intero no: lì ridisegna il programma.
    fn follow<T: EventListener>(&mut self, t: &mut Term<T>, rows: usize) {
        if self.size.0 > 0 && self.size.1 != rows && !t.mode().contains(TermMode::ALT_SCREEN) {
            fit(t, self.size.0, rows, false);
            self.size.1 = rows;
        }
    }

    #[allow(clippy::too_many_arguments)]
    pub fn show(&mut self, ui: &mut Ui, tab: u64, s: &Session, group: &str, set: &Settings, scheme: &Arc<Scheme>, hist: &History, grab: bool) -> Vec<Out> {
        let mut out = vec![];
        let id = focus_id(tab);
        let rect = ui.available_rect_before_wrap();
        // Toccando la barra dei tasti la console non deve perdere il fuoco neppure per un istante:
        // riprenderlo subito dopo vale come cambiarlo, e il telefono chiude e riapre la tastiera.
        let hold = std::mem::take(&mut self.hold) && self.typed;
        let usual = ui.options(|o| o.input_options.surrender_focus_on);
        if hold {
            ui.options_mut(|o| o.input_options.surrender_focus_on = egui::SurrenderFocusOn::Never);
        }
        let resp = ui.interact(rect, id, Sense::click_and_drag());
        if hold {
            ui.options_mut(|o| o.input_options.surrender_focus_on = usual);
        }
        ui.advance_cursor_after_rect(rect);
        if grab || resp.clicked() || resp.drag_started() {
            resp.request_focus();
        }
        let focused = resp.has_focus();
        self.typed = focused;
        if focused {
            let filter = egui::EventFilter { tab: true, horizontal_arrows: true, vertical_arrows: true, escape: true };
            ui.memory_mut(|m| m.set_focus_lock_filter(id, filter));
        }

        let font = FontId::monospace(set.font_size);
        self.measure(ui, &font);
        let cell = self.metrics.cell;
        let area = rect.shrink(PAD);
        let cols = ((area.width() / cell.x) as usize).clamp(2, 1000);
        let rows = ((area.height() / cell.y) as usize).clamp(1, 500);
        // Tirando il bordo della finestra si aspetta che si fermi: a ogni misura la shell riscrive
        // il suo prompt, e ne resterebbero i pezzi.
        let now = ui.input(|i| i.time);
        if self.want.0 != (cols, rows) {
            self.want = ((cols, rows), now);
        }
        let settled = self.size.0 == 0 || now - self.want.1 >= 0.1;
        let apart = cfg!(windows) && s.profile.kind == crate::model::Kind::Local;
        if !settled && !self.still && !apart {
            // L'altezza però segue subito il bordo, o il prompt resterebbe fuori finché non ci si ferma.
            // La sessione lo saprà una volta sola, alla fine.
            self.follow(&mut s.screen.lock(), rows);
        }
        let late = self.size != (cols, rows) || self.told != (cols, rows);
        if late && !settled {
            ui.ctx().request_repaint_after(std::time::Duration::from_millis(100));
        }
        if late && settled && !(self.still && self.size.0 > 0) {
            if self.size != (cols, rows) {
                self.size = (cols, rows);
                fit(&mut s.screen.lock(), cols, rows, apart);
            }
            self.told = (cols, rows);
            let ppp = ui.ctx().pixels_per_point();
            s.shared.set_size(WindowSize {
                num_cols: cols as u16,
                num_lines: rows as u16,
                cell_width: (cell.x * ppp).round() as u16,
                cell_height: (cell.y * ppp).round() as u16,
            });
        }

        if crate::duck::PHONE {
            self.fingers(ui, &resp, area, s, set, &mut out);
        }
        self.pointer(ui, &resp, area, s, set, &mut out);
        // Il suggerimento si accetta anche con un clic, o col dito.
        let on_ghost = |at: Option<Pos2>| !self.ghost.is_empty() && at.is_some_and(|at| self.ghost_at.is_some_and(|r| r.contains(at)));
        if resp.hovered() && on_ghost(resp.hover_pos()) {
            ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
        }
        if resp.clicked() && on_ghost(resp.interact_pointer_pos()) {
            let g = std::mem::take(&mut self.ghost);
            self.wrote(&g);
            self.type_bytes(s, g.into_bytes());
        }
        if focused {
            self.keyboard(ui, s, &mut out);
        }
        self.file_menu(ui, &resp, set, &mut out);
        self.catch_up(ui, s, &mut out);

        s.shared.frame_begins();
        if let Some(wait) = self.find.as_mut().and_then(|f| f.refresh(&mut s.screen.lock())) {
            ui.ctx().request_repaint_after(wait);
        }
        let accent = duck::window_palette(ui.visuals().dark_mode).accent;
        let cursor = self.snapshot(s, scheme);
        #[cfg(not(any(target_os = "android", target_os = "ios")))]
        self.reader(&resp, &s.profile, focused);
        if set.tint && !s.screen.lock().mode().contains(TermMode::ALT_SCREEN) {
            self.colour(scheme);
        }
        self.mark_found(s, accent);
        self.ghost.clear();
        if set.suggest && focused && s.shared.status() == Status::Open {
            self.suggest(s, group, hist);
        }
        // Più basso delle sue righe, nell'anteprima: resta in vista quella del cursore.
        let area = match &cursor {
            Some((_, at, ..)) if self.still => area.translate(vec2(0.0, (area.height() - (at.line + 1) as f32 * cell.y).min(0.0))),
            _ => area,
        };
        self.paint(ui, s, rect, area, &font, scheme);
        let mut caret = Rect::from_min_size(area.min, cell);
        if let Some((shape, at, wide, c)) = cursor {
            let r = Rect::from_min_size(
                area.min + vec2(at.column.0 as f32 * cell.x, at.line as f32 * cell.y),
                vec2(cell.x * if wide { 2.0 } else { 1.0 }, cell.y),
            );
            let live = focused && s.shared.status() == Status::Open;
            self.paint_cursor(ui, r, shape, live, c, &font, at, scheme);
            self.paint_ghost(ui, area, r, shape, &font, scheme);
            caret = r;
        }
        if focused {
            // Dice al sistema dove aprire la finestra di composizione, e sul telefono tiene aperta la
            // tastiera: anche quando un programma nasconde il cursore.
            ui.output_mut(|o| {
                o.ime = Some(egui::output::IMEOutput { purpose: egui::IMEPurpose::Terminal, rect, cursor_rect: caret, should_interrupt_composition: false });
            });
        }
        self.paint_found(ui, rect, s, accent);
        if s.shared.take_bell() {
            ui.ctx().animate_bool_with_time(id.with("bell"), true, 0.0);
        }
        let bell = ui.ctx().animate_bool_with_time(id.with("bell"), false, 0.2);
        if bell > 0.0 {
            let c = color(scheme.cursor).gamma_multiply(bell);
            ui.painter().rect_stroke(rect, CornerRadius::ZERO, Stroke::new(2.0_f32, c), StrokeKind::Inside);
        }
        out
    }

    /// Colora per significato le righe intere, anche quando vanno a capo a metà di un indirizzo.
    fn colour(&mut self, scheme: &Scheme) {
        let cols = self.size.0;
        let rows = self.cells.len() / cols;
        let mut chars: Vec<char> = Vec::with_capacity(cols);
        let mut y = 0;
        while y < rows {
            let from = y;
            while y + 1 < rows && self.wraps[y] {
                y += 1;
            }
            y += 1;
            let line = &mut self.cells[from * cols..y * cols];
            chars.clear();
            chars.extend(line.iter().map(|c| c.c));
            self.spans.clear();
            tint::scan(&chars, &mut self.spans);
            for (r, tone) in self.spans.drain(..) {
                let c = color(tone.of(scheme));
                for cell in &mut line[r] {
                    if cell.plain {
                        cell.look.fg = c;
                    }
                }
            }
        }
    }

    /// Il comando scritto finora, se la sua eco è completa.
    fn command(&self, s: &Session) -> Option<String> {
        let t = self.typing.as_ref()?;
        let line = capture::cursor_line(&*s.screen.lock());
        line.strip_prefix(&t.prompt).filter(|c| c.ends_with(&t.tail)).map(Into::into)
    }

    /// La fine del comando più recente che comincia come quello che si sta scrivendo.
    fn suggest(&mut self, s: &Session, group: &str, hist: &History) {
        let Some(cmd) = self.command(s) else { return };
        let Some(rest) = hist.complete(&history::place(&s.profile), group, &cmd) else { return };
        let t = s.screen.lock();
        let at = t.grid().cursor.point;
        // Testo dopo il cursore: si sta correggendo a metà riga, o la shell suggerisce già da sé.
        let row = &t.grid()[at.line];
        let free = (at.column.0..t.columns().min(at.column.0 + 3)).all(|c| row[Column(c)].c == ' ');
        if free && t.grid().display_offset() == 0 && !t.mode().contains(TermMode::ALT_SCREEN) {
            self.ghost.push_str(rest);
        }
    }

    fn paint_ghost(&mut self, ui: &Ui, area: Rect, cursor: Rect, shape: CursorShape, font: &FontId, scheme: &Scheme) {
        if self.ghost.is_empty() {
            return;
        }
        let room = ((area.right() - cursor.left()) / self.metrics.cell.x) as usize;
        let text: String = self.ghost.chars().take(room).collect();
        let (fg, bg) = (color(scheme.fg), color(scheme.bg));
        let dim = bg.lerp_to_gamma(fg, 0.45);
        let mut job = LayoutJob::default();
        job.wrap.max_width = f32::INFINITY;
        let first = text.chars().next().map_or(0, char::len_utf8);
        let part = |c: Color32| TextFormat { font_id: font.clone(), color: c, ..Default::default() };
        // La prima lettera sta sotto il cursore.
        job.append(&text[..first], 0.0, part(if shape == CursorShape::Block { bg } else { dim }));
        job.append(&text[first..], 0.0, part(dim));
        let n = text.chars().count();
        if n + 3 < room {
            job.append("  →", 0.0, part(bg.lerp_to_gamma(fg, 0.25)));
        }
        let p = ui.painter().with_clip_rect(area);
        let g = p.layout_job(job);
        self.ghost_at = Some(Rect::from_min_size(cursor.min, vec2(n as f32 * self.metrics.cell.x, cursor.height())));
        p.galley(cursor.min, g, dim);
    }

    /// Ricorda come era la riga prima della prima lettera: tutto ciò che viene dopo è il comando,
    /// anche se lo completa la shell con Tab o lo richiama con le frecce.
    fn begin(&mut self, s: &Session) {
        if self.typing.is_some() {
            return;
        }
        let t = s.screen.lock();
        if t.mode().contains(TermMode::ALT_SCREEN) {
            return;
        }
        let prompt = capture::cursor_line(&*t);
        if capture::is_prompt(&prompt) {
            self.typing = Some(Typing { prompt, tail: String::new() });
        }
    }

    fn wrote(&mut self, text: &str) {
        if let Some(t) = &mut self.typing {
            t.tail.push_str(text);
            let n = t.tail.chars().count();
            if n > 12 {
                t.tail = t.tail.chars().skip(n - 12).collect();
            }
        }
    }

    fn entered(&mut self, s: &Session, out: &mut Vec<Out>) {
        match self.command(s) {
            Some(c) => {
                self.job = self.typing.as_ref().map(|t| Job::new(&t.prompt, &c));
                out.push(Out::Ran(c));
            }
            None => {
                if let Some(t) = self.typing.take().filter(|t| !t.tail.is_empty()) {
                    self.late = Some((t.prompt, t.tail, Instant::now() + Duration::from_secs(3)));
                }
            }
        }
        self.typing = None;
    }

    fn catch_up(&mut self, ui: &Ui, s: &Session, out: &mut Vec<Out>) {
        let Some((prompt, tail, until)) = &self.late else { return };
        if let Some(c) = capture::echoed(&*s.screen.lock(), prompt, tail) {
            self.job = Some(Job::new(prompt, &c));
            out.push(Out::Ran(c));
        } else if Instant::now() < *until {
            ui.ctx().request_repaint_after(Duration::from_millis(100));
            return;
        }
        self.late = None;
    }

    fn measure(&mut self, ui: &Ui, font: &FontId) {
        let ppp = ui.ctx().pixels_per_point();
        let key = (font.size.to_bits(), ppp.to_bits());
        if self.metrics.key == key {
            return;
        }
        // Su cento caratteri: la larghezza che conta è quella con cui il testo avanza davvero.
        let w = ui.painter().layout_no_wrap("M".repeat(100), font.clone(), Color32::WHITE).size().x / 100.0;
        let h = ui.ctx().fonts_mut(|f| f.row_height(font));
        self.metrics = Metrics { key, cell: vec2(w, (h * ppp).round() / ppp), fits: HashMap::new() };
    }

    /// Copia ciò che serve e lascia subito il terminale alla sessione.
    fn snapshot(&mut self, s: &Session, scheme: &Scheme) -> Option<(CursorShape, Point<usize>, bool, Color32)> {
        self.cells.clear();
        self.wraps.clear();
        let t = s.screen.lock();
        let content = t.renderable_content();
        let (colors, mode, off, sel) = (content.colors, content.mode, content.display_offset, content.selection);
        let top = Line(-(off as i32));
        self.continued = top > t.topmost_line() && t.grid()[top - 1_i32][t.last_column()].flags.contains(Flags::WRAPLINE);
        self.input_row = (self.typing.is_some() || self.late.is_some()).then_some((t.grid().cursor.point.line.0 + off as i32) as usize);
        let (selected, over) = (color(scheme.cursor), color(schemes::on(scheme.cursor)));
        for ind in content.display_iter {
            let c = ind.cell;
            let bold = c.flags.contains(Flags::BOLD);
            let fg = match c.fg {
                Color::Named(n) if bold && (n as usize) < 8 => Color::Named(n.to_bright()),
                Color::Indexed(i) if bold && i < 8 => Color::Indexed(i + 8),
                fg => fg,
            };
            let mut fg = scheme.resolve(fg, colors);
            let mut bg = scheme.resolve(c.bg, colors);
            if c.flags.contains(Flags::DIM) {
                fg = schemes::dim(fg);
            }
            if c.flags.contains(Flags::INVERSE) {
                std::mem::swap(&mut fg, &mut bg);
            }
            if c.flags.contains(Flags::HIDDEN) {
                fg = bg;
            }
            let mut look = Look {
                fg: color(fg),
                bg: color(bg),
                underline: c.flags.intersects(Flags::ALL_UNDERLINES) || c.hyperlink().is_some(),
                strike: c.flags.contains(Flags::STRIKEOUT),
                bold,
                italic: c.flags.contains(Flags::ITALIC),
            };
            if c.c == '❯' && ind.point.column.0 == 0 && s.profile.dressed && duck::current_accent() != 0
                && matches!(c.fg, Color::Indexed(208) | Color::Spec(Rgb { r: 255, g: 140, b: 26 }))
                && !c.flags.intersects(Flags::HIDDEN | Flags::INVERSE)
            {
                look.fg = duck::palette(scheme.bg.r < 128).accent_text;
            }
            if sel.is_some_and(|r| r.contains(ind.point)) {
                look.bg = selected;
                look.fg = over;
            }
            if ind.point.column.0 + 1 == self.size.0 {
                self.wraps.push(c.flags.contains(Flags::WRAPLINE));
            }
            let plain = c.fg == Color::Named(NamedColor::Foreground) && !c.flags.intersects(Flags::INVERSE | Flags::HIDDEN | Flags::DIM) && !sel.is_some_and(|r| r.contains(ind.point));
            let hole = c.flags.intersects(Flags::WIDE_CHAR_SPACER | Flags::LEADING_WIDE_CHAR_SPACER);
            let (base, rest) = if fg == bg { (' ', None) } else { text::glyph(c) };
            self.cells.push(Cell {
                c: base,
                rest,
                spacer: hole,
                wide: c.flags.contains(Flags::WIDE_CHAR),
                plain,
                look,
            });
        }
        let cur = content.cursor;
        if cur.shape == CursorShape::Hidden || !mode.contains(TermMode::SHOW_CURSOR) {
            return None;
        }
        let line = usize::try_from(cur.point.line.0 + off as i32).ok().filter(|l| *l < self.size.1)?;
        let at = Point::new(line, cur.point.column);
        let wide = self.cells.get(line * self.size.0 + at.column.0).is_some_and(|c| c.wide);
        let c = scheme.resolve(Color::Named(NamedColor::Cursor), colors);
        Some((cur.shape, at, wide, color(c)))
    }

    fn paint(&mut self, ui: &Ui, s: &Session, rect: Rect, area: Rect, font: &FontId, scheme: &Scheme) {
        let p = ui.painter().with_clip_rect(rect);
        let ground = color(scheme.bg);
        p.rect_filled(rect, CornerRadius::ZERO, duck::ground(ui, ground));
        let cell = self.metrics.cell;
        let cols = self.size.0;
        // Prima tutti gli sfondi: una lettera che sporge non viene tagliata dalla riga dopo.
        for (y, row) in self.cells.chunks(cols).enumerate() {
            let mut x = 0;
            while x < row.len() {
                let bg = row[x].look.bg;
                let start = x;
                while x < row.len() && row[x].look.bg == bg {
                    x += 1;
                }
                if bg != ground {
                    let top = area.min + vec2(start as f32 * cell.x, y as f32 * cell.y);
                    p.rect_filled(Rect::from_min_size(top, vec2((x - start) as f32 * cell.x, cell.y)), CornerRadius::ZERO, bg);
                }
            }
        }
        let path = color(schemes::dim(scheme.ansi[NamedColor::Cyan as usize]));
        let fits = &mut self.metrics.fits;
        let mut regular = |c: char| {
            (' '..='~').contains(&c)
                || *fits.entry(c).or_insert_with(|| ui.ctx().fonts_mut(|f| (f.glyph_width(font, c) - cell.x).abs() < 0.02))
        };
        let format = |l: Look| TextFormat {
            font_id: if l.bold { FontId::new(font.size, FontFamily::Name(duck::BOLD.into())) } else { font.clone() },
            color: l.fg,
            italics: l.italic,
            underline: if l.underline { Stroke::new(1.0_f32, l.fg) } else { Stroke::NONE },
            strikethrough: if l.strike { Stroke::new(1.0_f32, l.fg) } else { Stroke::NONE },
            ..Default::default()
        };
        let blank = |c: &Cell| c.c == ' ' && c.rest.is_none() && !c.look.underline && !c.look.strike;
        // Il percorso sopra il prompt, anche quando è andato a capo.
        let rows: Vec<&[Cell]> = self.cells.chunks(cols).collect();
        let mut above = vec![false; rows.len()];
        for y in (0..rows.len().saturating_sub(1)).rev() {
            let next = rows[y + 1].first().is_some_and(|c| c.c == '❯') || above[y + 1] && rows[y].last().is_some_and(|c| !blank(c));
            above[y] = next && rows[y].iter().all(|c| blank(c) || c.look.fg == path);
        }
        // Windows non sa in che cartella sta una shell, PowerShell men che meno: lo dice il prompt.
        if cfg!(windows) && s.profile.kind == Kind::Local
            && let Some(y) = rows.iter().rposition(|r| r.first().is_some_and(|c| c.c == '❯'))
        {
            let from = above[..y].iter().rposition(|a| !a).map_or(0, |i| i + 1);
            let text: String = rows[from..y].iter().flat_map(|r| r.iter().filter(|c| !c.spacer).flat_map(Cell::chars)).collect();
            if !text.trim().is_empty() {
                s.shared.say_folder(text.trim());
            }
        }
        for (y, row) in rows.into_iter().enumerate() {
            let pos = |x: usize| area.min + vec2(x as f32 * cell.x, y as f32 * cell.y);
            if above[y] {
                // In piccolo, appoggiato in basso.
                let text: String = row.iter().filter(|c| !c.spacer).flat_map(Cell::chars).collect();
                let g = p.layout_no_wrap(text.trim_end().into(), FontId::monospace(font.size * 0.8), path);
                p.galley(pos(0) + vec2(0.0, cell.y - g.size().y), g, path);
                continue;
            }
            let mut x = 0;
            while x < row.len() {
                if blank(&row[x]) {
                    x += 1;
                    continue;
                }
                let c = &row[x];
                if let Some(shapes) = blocks(c.c, Rect::from_min_size(pos(x), cell), c.look.fg, ui.ctx().pixels_per_point()) {
                    p.extend(shapes);
                    x += 1;
                    continue;
                }
                if c.wide || c.rest.is_some() || !regular(c.c) {
                    // Glifo di un altro font: sta nella sua cella, senza spostare la riga.
                    let mut look = format(c.look);
                    let mut g = p.layout_job(LayoutJob::single_section(c.chars().collect(), look.clone()));
                    // Un'icona è più larga di una lettera: se dopo c'è uno spazio usa anche quello.
                    let icon = ('\u{e000}'..='\u{f8ff}').contains(&c.c) || c.c >= '\u{f0000}';
                    let two = c.wide || (icon && row.get(x + 1).is_some_and(blank));
                    let room = cell.x * if two { 2.0 } else { 1.0 };
                    if icon && g.size().x > room * 0.88 {
                        look.font_id.size *= room * 0.88 / g.size().x;
                        g = p.layout_job(LayoutJob::single_section(c.chars().collect(), look));
                    }
                    let at = pos(x) + vec2(((room - g.size().x) / 2.0).max(0.0), (cell.y - g.size().y) / 2.0);
                    p.galley(at, g, c.look.fg);
                    x += 1;
                    continue;
                }
                let start = x;
                let mut job = LayoutJob::default();
                job.wrap.max_width = f32::INFINITY;
                while x < row.len() && !row[x].wide && row[x].rest.is_none() && regular(row[x].c) && !drawn(row[x].c) {
                    let look = row[x].look;
                    let mut text = String::new();
                    while x < row.len()
                        && !row[x].wide
                        && row[x].rest.is_none()
                        && regular(row[x].c)
                        && !drawn(row[x].c)
                        && (Look { bg: look.bg, ..row[x].look }) == look
                    {
                        text.push(row[x].c);
                        x += 1;
                    }
                    // Uno spazio non mostra il suo colore: la coda vuota della riga non si compone.
                    if row[x..].iter().all(blank) && !look.underline && !look.strike {
                        text.truncate(text.trim_end().len());
                    }
                    job.append(&text, 0.0, format(look));
                    if row[x..].iter().all(blank) {
                        break;
                    }
                }
                let g = p.layout_job(job);
                p.galley(pos(start), g, Color32::WHITE);
            }
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn paint_cursor(&self, ui: &Ui, r: Rect, shape: CursorShape, live: bool, c: Color32, font: &FontId, at: Point<usize>, scheme: &Scheme) {
        let p = ui.painter();
        match shape {
            _ if !live => drop(p.rect_stroke(r, CornerRadius::ZERO, Stroke::new(1.0_f32, c), StrokeKind::Inside)),
            CursorShape::Beam => drop(p.rect_filled(Rect::from_min_size(r.min, vec2(2.0, r.height())), 0, c)),
            CursorShape::Underline => drop(p.rect_filled(Rect::from_min_max(pos2(r.min.x, r.max.y - 2.0), r.max), 0, c)),
            CursorShape::HollowBlock => drop(p.rect_stroke(r, 0, Stroke::new(1.0_f32, c), StrokeKind::Inside)),
            _ => {
                p.rect_filled(r, 0, c);
                if let Some(cell) = self.cells.get(at.line * self.size.0 + at.column.0).filter(|c| c.c != ' ') {
                    let fg = color(scheme.bg);
                    let g = p.layout_no_wrap(cell.chars().collect(), font.clone(), fg);
                    p.galley(r.min + vec2(0.0, (r.height() - g.size().y) / 2.0), g, fg);
                }
            }
        }
    }

    fn cell_at(&self, area: Rect, at: Pos2) -> (Point<usize>, Side) {
        let v = (at - area.min).max(egui::Vec2::ZERO);
        let x = v.x / self.metrics.cell.x;
        let col = (x as usize).min(self.size.0 - 1);
        let line = ((v.y / self.metrics.cell.y) as usize).min(self.size.1 - 1);
        let side = if x.fract() > 0.5 || x as usize > col { Side::Right } else { Side::Left };
        (Point::new(line, Column(col)), side)
    }

    fn pointer(&mut self, ui: &Ui, resp: &egui::Response, area: Rect, s: &Session, set: &Settings, out: &mut Vec<Out>) {
        let events = ui.input(|i| i.events.clone());
        let mut t = s.screen.lock();
        let mode = *t.mode();
        let touch = crate::duck::PHONE && !self.touch_select;
        let mods = ui.input(|i| i.modifiers);
        let mouse = mode.intersects(TermMode::MOUSE_MODE) && !mods.shift && !touch;
        if resp.hovered() {
            ui.ctx().set_cursor_icon(if mouse { egui::CursorIcon::Default } else { egui::CursorIcon::Text });
        }

        if touch && resp.dragged() && self.pinch.is_none() {
            self.wheel += resp.drag_delta().y / self.metrics.cell.y;
        }
        // Lasciato in corsa continua, e rallenta.
        if touch && resp.drag_stopped() {
            self.fling = ui.input(|i| i.pointer.velocity().y) / self.metrics.cell.y;
        } else if resp.is_pointer_button_down_on() {
            self.fling = 0.0;
        }
        if self.fling.abs() > 2.0 {
            let dt = ui.input(|i| i.stable_dt).min(0.05);
            self.wheel += self.fling * dt;
            self.fling *= (-3.0 * dt).exp();
            ui.ctx().request_repaint();
        }
        let mut ticks = 0.0;
        for e in &events {
            match e {
                Event::MouseWheel { unit, delta, .. } if resp.hovered() => {
                    ticks += match unit {
                        MouseWheelUnit::Line => delta.y * 3.0,
                        MouseWheelUnit::Point => delta.y / self.metrics.cell.y,
                        MouseWheelUnit::Page => delta.y * self.size.1 as f32,
                    }
                }
                Event::PointerButton { pos, button, pressed, .. } if mouse || self.reported.is_some() => {
                    let code = match button {
                        PointerButton::Primary => 0,
                        PointerButton::Middle => 1,
                        PointerButton::Secondary => 2,
                        _ => continue,
                    };
                    let (at, _) = self.cell_at(area, *pos);
                    if *pressed && resp.contains_pointer() {
                        self.reported = Some((code, at));
                        s.shared.input(report(mode, code, at, true));
                    } else if !pressed && self.reported.take().is_some() {
                        s.shared.input(report(mode, code, at, false));
                    }
                }
                Event::PointerMoved(pos) if mouse => {
                    let (at, _) = self.cell_at(area, *pos);
                    match &mut self.reported {
                        Some((code, last)) if *last != at && mode.intersects(TermMode::MOUSE_DRAG | TermMode::MOUSE_MOTION) => {
                            *last = at;
                            s.shared.input(report(mode, *code + 32, at, true));
                        }
                        None if mode.contains(TermMode::MOUSE_MOTION) && resp.hovered() => {
                            s.shared.input(report(mode, 35, at, true));
                        }
                        _ => {}
                    }
                }
                _ => {}
            }
        }
        self.wheel += ticks;
        let lines = self.wheel.trunc();
        self.wheel -= lines;
        let lines = lines as i32;
        if lines != 0 {
            let at = ui.input(|i| i.pointer.latest_pos()).map(|p| self.cell_at(area, p).0).unwrap_or(Point::new(0, Column(0)));
            if mouse {
                for _ in 0..(lines.unsigned_abs() / 3).max(1) {
                    s.shared.input(report(mode, if lines > 0 { 64 } else { 65 }, at, true));
                }
            } else if mode.contains(TermMode::ALT_SCREEN | TermMode::ALTERNATE_SCROLL) {
                let key: &[u8] = match (lines > 0, mode.contains(TermMode::APP_CURSOR)) {
                    (true, true) => b"\x1bOA",
                    (true, false) => b"\x1b[A",
                    (false, true) => b"\x1bOB",
                    (false, false) => b"\x1b[B",
                };
                s.shared.input(key.repeat(lines.unsigned_abs() as usize));
            } else {
                t.scroll_display(Scroll::Delta(lines));
            }
        }
        if mouse || crate::duck::PHONE {
            return;
        }

        let off = t.grid().display_offset();
        // Il testo di un collegamento lo sceglie il server: prima di aprirlo si legge dove porta.
        if mods.command
            && let Some(pos) = resp.hover_pos()
            && let Some(url) = link_at(&t, viewport_to_point(off, self.cell_at(area, pos).0))
        {
            let host = host_of(&url);
            ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
            egui::Tooltip::for_widget(&resp).at_pointer().show(|ui| {
                ui.set_max_width(420.0);
                ui.label(egui::RichText::new(host).font(duck::display(duck::BODY)));
                ui.label(egui::RichText::new(&url).monospace().size(duck::NOTE));
            });
        }
        if let Some(pos) = resp.interact_pointer_pos() {
            let (at, side) = self.cell_at(area, pos);
            let point = viewport_to_point(off, at);
            if resp.triple_clicked() {
                t.selection = Some(Selection::new(SelectionType::Lines, point, side));
            } else if resp.double_clicked() {
                t.selection = Some(Selection::new(SelectionType::Semantic, point, side));
            } else if resp.clicked() {
                t.selection = None;
                if mods.command && let Some(url) = link_at(&t, point) {
                    ui.ctx().open_url(egui::OpenUrl::new_tab(url));
                }
            } else if resp.drag_started_by(PointerButton::Primary) {
                // Dal punto della pressione: quando egui dichiara il trascinamento il puntatore
                // ha già fatto qualche pixel, e si perderebbe la prima lettera.
                let from = ui.input(|i| i.pointer.press_origin()).unwrap_or(pos);
                let (at, side) = self.cell_at(area, from);
                let point = viewport_to_point(off, at);
                // Premere su ciò che è selezionato lo prende, non comincia da capo.
                let chosen = t.selection.as_ref().and_then(|s| s.to_range(&*t)).is_some_and(|r| r.contains(point));
                self.held = sight(&t, point, chosen, s);
                self.carried = false;
                self.selecting = !chosen;
                let kind = if mods.alt { SelectionType::Block } else { SelectionType::Simple };
                if !chosen {
                    t.selection = Some(Selection::new(kind, point, side));
                }
            }
            if self.selecting && self.carried {
                // Si porta un file, non si seleziona più; tornando dentro si riprende da dove era.
                t.selection = None;
            } else if self.selecting && t.selection.is_none() && let Some(from) = ui.input(|i| i.pointer.press_origin()) {
                let (at, side) = self.cell_at(area, from);
                t.selection = Some(Selection::new(SelectionType::Simple, viewport_to_point(off, at), side));
            }
            if self.selecting && !self.carried && resp.dragged_by(PointerButton::Primary) {
                // Oltre il bordo si scorre, così la selezione può superare lo schermo.
                let over = if pos.y < area.top() { 1 } else if pos.y > area.bottom() { -1 } else { 0 };
                if over != 0 {
                    t.scroll_display(Scroll::Delta(over));
                    ui.ctx().request_repaint_after(Duration::from_millis(40));
                }
                let point = viewport_to_point(t.grid().display_offset(), at);
                if let Some(sel) = &mut t.selection {
                    sel.update(point, side);
                }
            }
        }
        // Il tasto destro copia la selezione; senza, sul nome di un file apre il suo menu e sul resto incolla.
        let taken = (resp.secondary_clicked() && set.right_click_paste).then(|| t.selection_to_string().filter(|t| !t.is_empty())).flatten();
        if let Some(text) = &taken {
            ui.ctx().copy_text(text.clone());
            t.selection = None;
        }
        let name = resp.interact_pointer_pos().filter(|_| resp.secondary_clicked() && taken.is_none()).and_then(|pos| {
            let point = viewport_to_point(off, self.cell_at(area, pos).0);
            let chosen = t.selection.as_ref().and_then(|s| s.to_range(&*t)).is_some_and(|r| r.contains(point));
            if !chosen && t.grid()[point].c == ' ' {
                return None;
            }
            Some((pos, sight(&t, point, chosen, s)?))
        });
        let ended = self.selecting && resp.drag_stopped();
        self.selecting &= !ended && resp.dragged();
        if set.copy_on_select
            && ((ended && !self.carried) || resp.double_clicked() || resp.triple_clicked())
            && let Some(text) = t.selection_to_string().filter(|t| !t.is_empty())
        {
            ui.ctx().copy_text(text);
        }
        drop(t);
        if resp.secondary_clicked() {
            self.menu = name.map(|(pos, f)| (pos, f, Instant::now()));
            self.session_menu = None;
            if self.menu.is_none() && taken.is_none() {
                if set.right_click_paste {
                    out.push(Out::Clip);
                } else {
                    self.session_menu = resp.interact_pointer_pos();
                    ui.ctx().request_repaint();
                }
            }
        }
        // Su X11 il tasto centrale incolla la selezione primaria.
        for e in events {
            if let Event::MiddleClickPaste { pos, text } = e
                && area.contains(pos)
            {
                out.push(Out::Paste(text));
            }
        }
    }

    /// Il menu dei file sotto al tasto destro, appena si sa che lo sono davvero.
    fn file_menu(&mut self, ui: &Ui, resp: &egui::Response, set: &Settings, out: &mut Vec<Out>) {
        let Some((pos, found, since)) = &self.menu else { return };
        // Il clic che lo apre non è un clic fuori.
        if resp.secondary_clicked() {
            return ui.ctx().request_repaint();
        }
        let files = match found.get() {
            None if since.elapsed() < Duration::from_millis(1500) => return ui.ctx().request_repaint_after(Duration::from_millis(30)),
            Some(f) if !f.is_empty() => f,
            _ => {
                if set.right_click_paste {
                    out.push(Out::Clip);
                } else {
                    self.session_menu = Some(*pos);
                }
                self.menu = None;
                return;
            }
        };
        let open = duck::menu_at(ui.ctx(), resp.id.with("menu dei file"), resp.layer_id, *pos, |ui| {
            let what = match files.as_slice() {
                [one] => one.trim_end_matches(['/', '\\']).rsplit(['/', '\\']).next().unwrap_or(one).to_string(),
                all => crate::tf!("{} elementi", all.len()),
            };
            duck::menu_title(ui, &what);
            let hit = duck::quick(ui, &[('\u{ea7b}', tr("Apri"), "", !duck::PHONE), ('\u{eac2}', tr("Scarica"), "", true), ('\u{eac0}', tr("Incolla"), "", true)]);
            match hit {
                Some(0) => out.push(Out::Open(files.clone())),
                Some(1) => out.push(Out::Fetch(files.clone())),
                Some(_) => out.push(Out::Clip),
                None => {}
            }
        });
        if !open {
            self.menu = None;
        }
    }

    /// Pressione lunga: prende la parola e la si allarga; sopra, Copia e Incolla. Due dita: il carattere.
    fn fingers(&mut self, ui: &mut Ui, resp: &egui::Response, area: Rect, s: &Session, set: &Settings, out: &mut Vec<Out>) {
        #[cfg(handheld)]
        if resp.clicked() {
            #[cfg(target_os = "android")]
            crate::handset::show_keyboard();
            #[cfg(target_os = "ios")]
            crate::handset::toggle_keyboard();
        }
        match (ui.input(|i| i.multi_touch()), &mut self.pinch) {
            (Some(m), None) => self.pinch = Some((set.font_size, m.zoom_delta)),
            (Some(m), Some((from, zoom))) => {
                *zoom *= m.zoom_delta;
                // A mezzi punti: ogni misura nuova ridimensiona la sessione.
                let size = ((*from * *zoom * 2.0).round() / 2.0).clamp(7.0, 40.0);
                if size != set.font_size {
                    out.push(Out::Zoom(size));
                }
            }
            (None, _) => self.pinch = None,
        }
        let mut t = s.screen.lock();
        let off = t.grid().display_offset();
        // Il tempo della pressione lunga scade anche se il dito sta fermo e non succede nulla.
        if resp.is_pointer_button_down_on() {
            ui.ctx().request_repaint_after(Duration::from_millis(100));
        }
        if resp.long_touched() && self.pinch.is_none()
            && let Some(pos) = resp.interact_pointer_pos().or(ui.input(|i| i.pointer.latest_pos()))
        {
            let (at, side) = self.cell_at(area, pos);
            t.selection = Some(Selection::new(SelectionType::Semantic, viewport_to_point(off, at), side));
            self.touch_select = true;
        } else if self.touch_select && resp.clicked() {
            t.selection = None;
            self.touch_select = false;
        }
        if !self.touch_select {
            return;
        }
        if resp.dragged()
            && let Some(pos) = resp.interact_pointer_pos()
        {
            let (at, side) = self.cell_at(area, pos);
            if let Some(x) = &mut t.selection {
                x.update(viewport_to_point(off, at), side);
            }
        }
        let text = t.selection_to_string().filter(|x| !x.trim().is_empty());
        let top = t.selection.as_ref().and_then(|x| x.to_range(&*t)).map_or(0.0, |r| (r.start.line.0 + off as i32).max(0) as f32 * self.metrics.cell.y);
        let all = Selection::new(SelectionType::Lines, Point::new(t.topmost_line(), Column(0)), Side::Left);
        let last = Point::new(t.bottommost_line(), t.last_column());
        drop(t);
        if resp.is_pointer_button_down_on() {
            return;
        }
        // Sopra alla selezione, o sotto se non c'è posto.
        let y = if top > 52.0 { area.top() + top - 50.0 } else { area.top() + top + self.metrics.cell.y * 2.0 };
        let mut done = false;
        egui::Area::new(resp.id.with("dita")).order(egui::Order::Foreground).fixed_pos(egui::pos2(area.left() + 8.0, y)).constrain_to(area).show(ui.ctx(), |ui| {
            egui::Frame::popup(ui.style()).show(ui, |ui| {
                ui.horizontal(|ui| {
                    if let Some(x) = text
                        && ui.button(tr("Copia")).clicked()
                    {
                        ui.ctx().copy_text(x);
                        done = true;
                    }
                    if ui.button(tr("Incolla")).clicked() {
                        out.push(Out::Clip);
                        done = true;
                    }
                    if ui.button(tr("Seleziona tutto")).clicked() {
                        let mut x = all;
                        x.update(last, Side::Right);
                        s.screen.lock().selection = Some(x);
                    }
                });
            });
        });
        if done {
            s.screen.lock().selection = None;
            self.touch_select = false;
        }
    }

    fn keyboard(&mut self, ui: &Ui, s: &Session, out: &mut Vec<Out>) {
        let mode = *s.screen.lock().mode();
        let open = s.shared.status() == Status::Open;
        let mut bytes: Vec<u8> = vec![];
        let events = ui.input(|i| i.events.clone());
        let alt = ui.input(|i| i.modifiers.alt) && !cfg!(target_os = "macos");
        for e in events {
            match e {
                // Chiude il menu, e la shell non ne sa nulla.
                Event::Key { key: Key::Escape, .. } if self.menu.is_some() || egui::Popup::is_any_open(ui.ctx()) => {}
                Event::Key { key, pressed: true, modifiers: m, .. } => {
                    let clip = if cfg!(target_os = "macos") { m.mac_cmd && !m.shift } else { m.ctrl && !m.alt };
                    if clip && key == Key::C {
                        // Solo Ctrl+C senza selezione deve arrivare alla shell.
                        if self.copy_selection(ui.ctx(), s) || m.shift || m.mac_cmd {
                            continue;
                        }
                    }
                    if clip && key == Key::V {
                        out.push(Out::Clip);
                        continue;
                    }
                    if !open {
                        if key == Key::Enter && matches!(s.shared.status(), Status::Closed(_)) {
                            out.push(Out::Reconnect);
                            return;
                        }
                        continue;
                    }
                    if m.shift && matches!(key, Key::PageUp | Key::PageDown) && !mode.contains(TermMode::ALT_SCREEN) {
                        s.screen.lock().scroll_display(if key == Key::PageUp { Scroll::PageUp } else { Scroll::PageDown });
                        continue;
                    }
                    if m.mac_cmd {
                        continue;
                    }
                    if m.is_none() && matches!(key, Key::ArrowRight | Key::End) && !self.ghost.is_empty() {
                        let g = std::mem::take(&mut self.ghost);
                        self.wrote(&g);
                        bytes.extend(g.bytes());
                        continue;
                    }
                    if let Some(b) = keys::encode(key, m, mode, s.profile.backspace_h) {
                        match key {
                            // Non è un comando della shell: la riga si toglie, e non le arriva.
                            Key::Enter if self.command(s).as_deref().map(str::trim) == Some("clean") => {
                                self.typing = None;
                                self.ghost.clear();
                                Self::roll(s);
                                let here = cfg!(windows) && s.profile.kind == Kind::Local;
                                bytes.push(if here { 0x1b } else { 0x15 });
                                continue;
                            }
                            Key::Enter => self.entered(s, out),
                            // Riga abbandonata o cancellata: la prossima ricomincia dal prompt.
                            Key::C | Key::D | Key::G | Key::L if m.ctrl => self.typing = None,
                            // Da qui la riga la cambia la shell: vale quello che mostra.
                            _ => {
                                self.begin(s);
                                if let Some(t) = &mut self.typing {
                                    t.tail.clear();
                                }
                            }
                        }
                        bytes.extend(b);
                    }
                }
                Event::Text(t) | Event::Ime(ImeEvent::Commit(t)) if open => {
                    if std::mem::take(&mut self.sticky_ctrl)
                        && let Some(b) = t.chars().next().map(|c| c.to_ascii_uppercase().to_string()).and_then(|c| Key::from_name(&c)).and_then(keys::control)
                    {
                        bytes.push(b);
                        continue;
                    }
                    if alt || std::mem::take(&mut self.sticky_alt) {
                        bytes.push(0x1b);
                    } else {
                        self.begin(s);
                        self.wrote(t.as_str());
                    }
                    bytes.extend(t.replace('\n', "\r").bytes());
                }
                Event::Copy | Event::Cut => self.copy(ui.ctx(), s),
                Event::Paste(t) => out.push(Out::Paste(t)),
                Event::WindowFocused(on) if mode.contains(TermMode::FOCUS_IN_OUT) => {
                    bytes.extend(if on { b"\x1b[I" } else { b"\x1b[O" });
                }
                _ => {}
            }
        }
        if !bytes.is_empty() {
            self.type_bytes(s, bytes);
        }
    }

    /// Scrivere riporta in fondo e toglie la selezione, come in ogni terminale.
    pub fn type_bytes(&mut self, s: &Session, bytes: Vec<u8>) {
        {
            let mut t = s.screen.lock();
            t.scroll_display(Scroll::Bottom);
            t.selection = None;
        }
        s.shared.input(bytes);
    }

    pub fn copy(&self, ctx: &egui::Context, s: &Session) {
        self.copy_selection(ctx, s);
    }

    fn copy_selection(&self, ctx: &egui::Context, s: &Session) -> bool {
        let Some(t) = s.screen.lock().selection_to_string().filter(|t| !t.is_empty()) else { return false };
        ctx.copy_text(t);
        true
    }

    pub fn select_all(&self, s: &Session) {
        let mut t = s.screen.lock();
        let (top, bottom, last) = (t.topmost_line(), t.bottommost_line(), t.last_column());
        let mut sel = Selection::new(SelectionType::Simple, Point::new(top, Column(0)), Side::Left);
        sel.update(Point::new(bottom, last), Side::Right);
        t.selection = Some(sel);
    }

    pub fn clear_history(&self, s: &Session) {
        s.screen.lock().grid_mut().clear_history();
        s.shared.wipe();
    }

    /// Una console vuota: resta la sola riga del cursore, in cima. Alla macchina non arriva nulla,
    /// perché su un apparato `clear` sarebbe un altro comando.
    pub fn wipe(s: &Session) {
        // ConPTY tiene un suo schermo: spostare solo il nostro li metterebbe in disaccordo.
        if cfg!(windows) && s.profile.kind == Kind::Local {
            s.shared.input(*b"\x0c");
        } else {
            wipe(&mut s.screen.lock());
        }
        s.shared.wipe();
    }

    /// `clean`: come `clear`, ma ciò che c'era resta, più su.
    pub fn roll(s: &Session) {
        if cfg!(windows) && s.profile.kind == Kind::Local {
            s.shared.input(*b"\x0c");
        } else {
            roll(&mut s.screen.lock());
        }
    }

    pub fn cursor_row(s: &Session) -> i32 {
        s.screen.lock().grid().cursor.point.line.0
    }

    /// Lo storico che la shell ha appena spinto via. `all`: anche da ciò che si ricorda.
    pub fn forget_above(&self, s: &Session, all: bool) {
        use alacritty_terminal::grid::Dimensions;
        let some = s.screen.lock().history_size() > 0;
        if some || all {
            self.clear_history(s);
        }
    }

    /// Alla corrispondenza sopra, o sotto, ricominciando dall'altro capo.
    pub fn step(&mut self, s: &Session, up: bool) {
        let Some(f) = self.find.as_mut().filter(|f| !f.all.is_empty()) else { return };
        let n = f.all.len();
        f.at = if up { f.at + n - 1 } else { f.at + 1 } % n;
        f.reveal(&mut s.screen.lock());
    }

    /// Apre la ricerca, su ciò che è selezionato se sta in una riga.
    pub fn seek(&mut self, s: &Session) {
        let f = self.find.get_or_insert_with(Find::default);
        f.focus = true;
        if let Some(x) = s.screen.lock().selection_to_string().filter(|x| !x.trim().is_empty() && !x.trim_end().contains('\n') && x.len() < 200) {
            f.text = x.trim().into();
        }
    }

    /// Le corrispondenze in vista, evidenziate; quella che si guarda è piena.
    fn mark_found(&mut self, s: &Session, accent: Color32) {
        let Some(f) = &self.find else { return };
        let off = s.screen.lock().grid().display_offset() as i32;
        let (cols, rows) = (self.size.0, self.size.1 as i32);
        let from = f.all.partition_point(|m| m.end().line.0 + off < 0);
        for (i, m) in f.all.iter().enumerate().skip(from).take_while(|(_, m)| m.start().line.0 + off < rows) {
            let at = |p: &Point| (p.line.0 + off) * cols as i32 + p.column.0 as i32;
            for k in at(m.start()).max(0)..=at(m.end()) {
                let Some(c) = self.cells.get_mut(k as usize) else { break };
                if i == f.at {
                    (c.look.bg, c.look.fg) = (accent, Color32::from_rgb(0x1A, 0x1A, 0x1A));
                } else {
                    c.look.bg = c.look.bg.lerp_to_gamma(accent, 0.38);
                }
            }
        }
    }

    /// Lungo il bordo, dove stanno in tutto lo storico, e la parte che si vede.
    fn paint_found(&self, ui: &Ui, rect: Rect, s: &Session, accent: Color32) {
        let Some(f) = self.find.as_ref().filter(|f| !f.all.is_empty()) else { return };
        let (hist, off) = {
            let t = s.screen.lock();
            (t.history_size() as f32, t.grid().display_offset() as f32)
        };
        let all = hist + self.size.1 as f32;
        let y = |line: f32| rect.top() + 2.0 + (line + hist) / all * (rect.height() - 4.0);
        let p = ui.painter().with_clip_rect(rect);
        let bar = |a: f32, b: f32| Rect::from_min_max(pos2(rect.right() - 5.0, a), pos2(rect.right() - 1.0, b));
        if hist > 0.0 {
            p.rect_filled(bar(y(-off), y(self.size.1 as f32 - off)), 2, duck::alpha(accent, 0x30));
        }
        let mut last = f32::MIN;
        for (i, m) in f.all.iter().enumerate() {
            let at = y(m.start().line.0 as f32);
            if i == f.at || at - last >= 1.0 {
                last = at;
                p.rect_filled(bar(at, at + if i == f.at { 3.0 } else { 1.5 }), 0, if i == f.at { accent } else { duck::alpha(accent, 0x90) });
            }
        }
    }
}

fn report(mode: TermMode, code: u8, at: Point<usize>, pressed: bool) -> Vec<u8> {
    let (x, y) = (at.column.0 + 1, at.line + 1);
    if mode.contains(TermMode::SGR_MOUSE) {
        return format!("\x1b[<{code};{x};{y}{}", if pressed { 'M' } else { 'm' }).into_bytes();
    }
    // Il vecchio formato non sa descrivere le celle oltre la 223.
    if x > 223 || y > 223 {
        return vec![];
    }
    vec![0x1b, b'[', b'M', 32 + if pressed { code } else { 3 }, 32 + x as u8, 32 + y as u8]
}

/// Il server a cui porta un indirizzo, senza ciò che gli si può mettere davanti per confondere:
/// `https://banca.it@altro.example/` porta ad altro.example.
fn host_of(url: &str) -> &str {
    let rest = url.split_once("://").map_or(url, |x| x.1);
    let rest = &rest[..rest.find(['/', '?', '#', '\\']).unwrap_or(rest.len())];
    rest.rsplit('@').next().unwrap_or(rest)
}

fn link_at(t: &alacritty_terminal::Term<crate::term::Proxy>, at: Point) -> Option<String> {
    let web = |u: &str| u.starts_with("https://") || u.starts_with("http://");
    if let Some(h) = t.grid()[at].hyperlink() {
        return Some(h.uri().to_string()).filter(|u| web(u));
    }
    // Un indirizzo lungo continua sulle righe a capo automatico.
    let (from, to): (Point, Point) = (t.line_search_left(at), t.line_search_right(at));
    let (mut text, mut index, mut p) = (String::new(), None, from);
    while p <= to {
        if p == at {
            index = Some(text.len());
        }
        text.push(t.grid()[p].c);
        if p.column >= t.last_column() {
            p = Point::new(p.line + 1, Column(0));
        } else {
            p.column += 1;
        }
        if p.line > Line(t.screen_lines() as i32 - 1) {
            break;
        }
    }
    find_url(&text, index?)
}

fn find_url(text: &str, index: usize) -> Option<String> {
    let stop = |c: char| c.is_whitespace() || c.is_control() || "\"'<>`|{}\\^".contains(c);
    for (start, _) in text.match_indices("http") {
        let rest = &text[start..];
        if !(rest.starts_with("http://") || rest.starts_with("https://")) {
            continue;
        }
        let mut url = &rest[..rest.find(stop).unwrap_or(rest.len())];
        // La punteggiatura in coda è della frase; una parentesi chiusa è dell'URL solo se lì si è aperta.
        while let Some(c) = url.chars().next_back() {
            let extra = |open: char| url.matches(c).count() > url.matches(open).count();
            if ".,;:!?".contains(c) || (c == ')' && extra('(')) || (c == ']' && extra('[')) {
                url = &url[..url.len() - c.len_utf8()];
            } else {
                break;
            }
        }
        if (start..start + url.len()).contains(&index) {
            return Some(url.into());
        }
    }
    None
}

/// Blocchi e linee dei riquadri si disegnano: così combaciano fra una riga e l'altra.
fn drawn(c: char) -> bool {
    ('\u{2580}'..='\u{2590}').contains(&c) || arms(c).is_some()
}

/// Braccia di una linea: sinistra, destra, su, giù. 1 sottile, 2 spessa.
fn arms(c: char) -> Option<[u8; 4]> {
    Some(match c {
        '─' => [1, 1, 0, 0],
        '━' => [2, 2, 0, 0],
        '│' => [0, 0, 1, 1],
        '┃' => [0, 0, 2, 2],
        '┌' | '╭' => [0, 1, 0, 1],
        '┐' | '╮' => [1, 0, 0, 1],
        '└' | '╰' => [0, 1, 1, 0],
        '┘' | '╯' => [1, 0, 1, 0],
        '├' => [0, 1, 1, 1],
        '┤' => [1, 0, 1, 1],
        '┬' => [1, 1, 0, 1],
        '┴' => [1, 1, 1, 0],
        '┼' => [1, 1, 1, 1],
        _ => return None,
    })
}

fn blocks(c: char, r: Rect, fg: Color32, ppp: f32) -> Option<Vec<egui::Shape>> {
    let fill = |r: Rect, c: Color32| egui::Shape::rect_filled(r, CornerRadius::ZERO, c);
    let part = |x0: f32, y0: f32, x1: f32, y1: f32| {
        Rect::from_min_max(r.min + vec2(r.width() * x0, r.height() * y0), r.min + vec2(r.width() * x1, r.height() * y1))
    };
    if let Some([l, rt, u, d]) = arms(c) {
        let snap = |v: f32| (v * ppp).round() / ppp;
        let thin = (r.width() * ppp / 8.0).round().max(1.0) / ppp;
        let w = |a: u8| thin * f32::from(a);
        let mid = pos2(snap(r.center().x - thin / 2.0), snap(r.center().y - thin / 2.0));
        let mut v = vec![];
        if l + rt > 0 {
            let t = w(l.max(rt));
            let x0 = if l > 0 { r.left() } else { mid.x };
            let x1 = if rt > 0 { r.right() } else { mid.x + thin };
            v.push(fill(Rect::from_min_max(pos2(x0, mid.y), pos2(x1, mid.y + t)), fg));
        }
        if u + d > 0 {
            let t = w(u.max(d));
            let y0 = if u > 0 { r.top() } else { mid.y };
            let y1 = if d > 0 { r.bottom() } else { mid.y + thin };
            v.push(fill(Rect::from_min_max(pos2(mid.x, y0), pos2(mid.x + t, y1)), fg));
        }
        return Some(v);
    }
    let n = c as u32;
    let area = match n {
        0x2580 => part(0.0, 0.0, 1.0, 0.5),
        0x2581..=0x2588 => part(0.0, 1.0 - (n - 0x2580) as f32 / 8.0, 1.0, 1.0),
        0x2589..=0x258F => part(0.0, 0.0, 1.0 - (n - 0x2588) as f32 / 8.0, 1.0),
        0x2590 => part(0.5, 0.0, 1.0, 1.0),
        _ => return None,
    };
    Some(vec![fill(area, fg)])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_link_says_where_it_really_goes() {
        for (url, host) in [
            ("https://example.org/a?b=@c", "example.org"),
            ("https://bank.example@other.test/login", "other.test"),
            ("https://bank.example:443@other.test:8443", "other.test:8443"),
            ("http://[::1]:80/x", "[::1]:80"),
            ("https://other.test\\@bank.example/", "other.test"),
        ] {
            assert_eq!(host_of(url), host, "{url}");
        }
    }

    #[test]
    fn terminal_clipboard_keys() {
        let ctx = egui::Context::default();
        let (screen, shared) = crate::term::new(&ctx, 10, schemes::pick("", true));
        let s = Session { screen, shared, profile: crate::model::Profile::of(Kind::Local) };
        let (tx, rx) = std::sync::mpsc::channel();
        s.shared.set_writer(move |cmd| {
            if let crate::term::Cmd::Input(b) = cmd { tx.send(b).unwrap(); }
        });
        s.shared.set_status(Status::Open);
        let mut v = View::default();
        let mut sel = Selection::new(SelectionType::Simple, Point::new(Line(0), Column(0)), Side::Left);
        sel.update(Point::new(Line(0), Column(0)), Side::Right);
        s.screen.lock().grid_mut()[Line(0)][Column(0)].c = 'A';
        s.screen.lock().selection = Some(sel);
        let mut press = |key, modifiers| {
            let events = vec![Event::Key { key, modifiers, pressed: true, repeat: false, physical_key: None }];
            let mut out = vec![];
            let mut frame = ctx.run_ui(egui::RawInput { events, ..Default::default() }, |ui| v.keyboard(ui, &s, &mut out));
            frame.textures_delta.clear();
            (frame.platform_output.commands, out)
        };
        let cmd = if cfg!(target_os = "macos") { egui::Modifiers::MAC_CMD } else { egui::Modifiers::CTRL };
        assert!(matches!(press(Key::C, cmd).0.as_slice(), [egui::OutputCommand::CopyText(t)] if t == "A"));
        assert!(matches!(press(Key::V, cmd).1.as_slice(), [Out::Clip]));
        assert!(rx.try_recv().is_err());
        s.screen.lock().selection = None;
        press(Key::C, egui::Modifiers::CTRL);
        assert_eq!(rx.try_recv().unwrap(), [3]);
    }

    #[test]
    fn urls() {
        let t = "vedi (https://zaick.net/a_(b)?q=1). fine";
        assert_eq!(find_url(t, 10).as_deref(), Some("https://zaick.net/a_(b)?q=1"));
        assert_eq!(find_url(t, 0), None);
        assert_eq!(find_url("https://a.it, x", 3).as_deref(), Some("https://a.it"));
        assert_eq!(find_url("file:///etc/passwd", 3), None);
    }

    #[test]
    fn mouse_reports() {
        let at = Point::new(4, Column(9));
        assert_eq!(report(TermMode::SGR_MOUSE, 0, at, false), b"\x1b[<0;10;5m");
        assert_eq!(report(TermMode::empty(), 0, at, true), [0x1b, b'[', b'M', 32, 42, 37]);
        assert!(report(TermMode::empty(), 0, Point::new(4, Column(300)), true).is_empty());
    }

    #[test]
    fn wipe_leaves_only_the_prompt() {
        let size = alacritty_terminal::term::test::TermSize::new(20, 5);
        let mut t = Term::new(alacritty_terminal::term::Config::default(), &size, alacritty_terminal::event::VoidListener);
        let feed = |t: &mut Term<_>, b: &[u8]| alacritty_terminal::vte::ansi::Processor::<alacritty_terminal::vte::ansi::StdSyncHandler>::new().advance(t, b);
        feed(&mut t, b"1\r\n2\r\n3\r\n4\r\n5\r\n6\r\nsw-01#");
        assert!(t.grid().history_size() > 0);
        wipe(&mut t);
        assert_eq!((t.grid().history_size(), t.grid().cursor.point), (0, Point::new(Line(0), Column(6))));
        let all = |t: &Term<_>| t.bounds_to_string(Point::new(Line(0), Column(0)), Point::new(Line(4), Column(19)));
        assert_eq!(all(&t).trim_end(), "sw-01#");
        feed(&mut t, b"\x1b[?1049hvim");
        wipe(&mut t);
        assert!(all(&t).contains("vim"));
    }

    #[test]
    fn clean_keeps_what_was_there() {
        let size = alacritty_terminal::term::test::TermSize::new(20, 6);
        let mut t = Term::new(alacritty_terminal::term::Config::default(), &size, alacritty_terminal::event::VoidListener);
        alacritty_terminal::vte::ansi::Processor::<alacritty_terminal::vte::ansi::StdSyncHandler>::new().advance(&mut t, "uno\r\ndue\r\n\r\n~/casa\r\n❯ clean".as_bytes());
        roll(&mut t);
        assert_eq!((t.grid().history_size(), t.grid().cursor.point.line), (3, Line(1)));
        assert_eq!((t.grid()[Line(0)][Column(0)].c, t.grid()[Line(-3)][Column(0)].c), ('~', 'u'));
    }

    #[test]
    fn find_starts_at_the_bottom_after_ten_thousand_hits() {
        let mut t = Term::new(crate::term::config(15_000), &Size { cols: 16, rows: 4 }, alacritty_terminal::event::VoidListener);
        let mut feed = alacritty_terminal::vte::ansi::Processor::<alacritty_terminal::vte::ansi::StdSyncHandler>::new();
        feed.advance(&mut t, &b"errore\r\n".repeat(14_000));
        feed.advance(&mut t, b"errore ULTIMO");
        let mut f = Find { text: "errore".into(), ..Default::default() };
        f.refresh(&mut t);
        assert_eq!(f.all[f.at].start().line, t.bottommost_line());
        assert_eq!(f.count(), Some((14_001, 14_001)));
        assert_eq!(t.grid().display_offset(), 0);
    }

    #[test]
    fn find_normalizes_visible_cells_and_keeps_columns() {
        let mut t = Term::new(crate::term::config(10), &Size { cols: 6, rows: 4 }, alacritty_terminal::event::VoidListener);
        let mut feed = alacritty_terminal::vte::ansi::Processor::<alacritty_terminal::vte::ansi::StdSyncHandler>::new();
        feed.advance(&mut t, "界 CAFE\u{301}!\r\ncafé!\r\n\x1b[8mcafé!".as_bytes());
        for query in ["café!", "cafe\u{301}!"] {
            let mut f = Find { text: query.into(), ..Default::default() };
            f.refresh(&mut t);
            assert_eq!(f.count(), Some((2, 2)));
            assert_eq!(f.all[0], Point::new(Line(0), Column(3))..=Point::new(Line(1), Column(1)));
            assert_eq!(f.all[1], Point::new(Line(2), Column(0))..=Point::new(Line(2), Column(4)));
        }
    }

    #[test]
    fn find_counts_everything_and_follows_the_scroll() {
        let mut t = Term::new(alacritty_terminal::term::Config::default(), &Size { cols: 20, rows: 4 }, alacritty_terminal::event::VoidListener);
        let feed = |t: &mut Term<_>, b: &[u8]| alacritty_terminal::vte::ansi::Processor::<alacritty_terminal::vte::ansi::StdSyncHandler>::new().advance(t, b);
        for i in 0..20 {
            feed(&mut t, format!("riga {i} a.b\r\n").as_bytes());
        }
        let mut f = Find { text: "A.B".to_lowercase(), ..Default::default() };
        f.refresh(&mut t);
        assert_eq!(f.count(), Some((20, 20)));
        let line = f.all[19].start().line;
        feed(&mut t, b"axb\r\n");
        // Presto per ricercare: intanto si sposta con il testo.
        assert!(f.refresh(&mut t).is_some());
        assert_eq!(f.all[19].start().line, line - 1);
        f.at = 0;
        f.reveal(&mut t);
        assert!(t.grid().display_offset() > 10);
        f.text = "A.B".into();
        f.refresh(&mut t);
        assert_eq!(f.count(), Some((0, 0)));
        assert_eq!(Find::default().count(), None);
    }

    #[test]
    fn a_command_ends_when_the_prompt_is_back() {
        let mut t = Term::new(alacritty_terminal::term::Config::default(), &Size { cols: 40, rows: 6 }, alacritty_terminal::event::VoidListener);
        let feed = |t: &mut Term<_>, b: &[u8]| alacritty_terminal::vte::ansi::Processor::<alacritty_terminal::vte::ansi::StdSyncHandler>::new().advance(t, b);
        let mut j = Job::new("root@a:~# ", "make");
        feed(&mut t, b"root@a:~# make");
        assert!(!j.over(&t));
        feed(&mut t, b"\r\nstep #");
        assert!(!j.over(&t));
        feed(&mut t, b"1\r\nmake: command not found\r\nroot@a:~# ");
        assert!(j.over(&t) && sour(&t));
        // Un prompt nuovo vale se resta fermo.
        feed(&mut t, b"\r\nroot@a:/etc# ");
        assert!(!j.over(&t));
        j.other.as_mut().unwrap().1 -= Duration::from_secs(2);
        assert!(j.over(&t));
    }

    /// Tirando il bordo il prompt resta in vista, e tornando su si ritrova tutto com'era.
    #[test]
    fn the_height_follows_the_edge_at_once() {
        use alacritty_terminal::event::VoidListener;
        let mut t = Term::new(alacritty_terminal::term::Config::default(), &Size { cols: 20, rows: 10 }, VoidListener);
        let feed = |t: &mut Term<_>, b: &[u8]| alacritty_terminal::vte::ansi::Processor::<alacritty_terminal::vte::ansi::StdSyncHandler>::new().advance(t, b);
        for i in 0..12 {
            feed(&mut t, format!("riga {i}\r\n").as_bytes());
        }
        feed(&mut t, b"$ ");
        let mut v = View { size: (20, 10), told: (20, 10), ..Default::default() };
        let seen = |t: &Term<_>, rows: i32| t.bounds_to_string(Point::new(Line(0), Column(0)), Point::new(Line(rows - 1), Column(19)));
        let before = seen(&t, 10);
        for rows in [8, 5, 3] {
            v.follow(&mut t, rows);
            assert_eq!((t.screen_lines(), t.grid().cursor.point.line), (rows, Line(rows as i32 - 1)));
        }
        // Alla sessione non si è ancora detto nulla.
        assert_eq!((v.size, v.told), ((20, 3), (20, 10)));
        v.follow(&mut t, 10);
        assert_eq!(seen(&t, 10), before);
        // Un programma a schermo intero aspetta la misura vera.
        feed(&mut t, b"\x1b[?1049h");
        v.follow(&mut t, 6);
        assert_eq!((v.size, t.screen_lines()), ((20, 10), 10));
    }

    #[test]
    fn narrowing_uses_the_empty_rows_first() {
        use alacritty_terminal::event::VoidListener;
        let mut t = Term::new(alacritty_terminal::term::Config::default(), &Size { cols: 40, rows: 10 }, VoidListener);
        let text = format!("prima\r\n{}\r\n$ ", "x".repeat(38));
        alacritty_terminal::vte::ansi::Processor::<alacritty_terminal::vte::ansi::StdSyncHandler>::new().advance(&mut t, text.as_bytes());
        fit(&mut t, 20, 10, false);
        assert_eq!((t.history_size(), t.grid()[Line(0)][Column(0)].c, t.grid().cursor.point.line), (0, 'p', Line(3)));
    }
}
