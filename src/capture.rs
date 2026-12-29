//! Cattura di un comando dentro una sessione interattiva, e lettura del risultato.
//!
//! Non si usa un canale `exec`: uno switch perderebbe `enable`, un server perderebbe `sudo` e
//! la cartella corrente. Si osserva invece la sessione: la risposta è completa quando torna
//! il prompt che c'era prima (stima) o quando arriva OSC 133 D (dichiarazione non autenticata).

use std::time::{Duration, Instant};

use alacritty_terminal::event::VoidListener;
use alacritty_terminal::grid::Dimensions;
use alacritty_terminal::index::{Column, Line};
use alacritty_terminal::term::cell::Flags;
use alacritty_terminal::term::{Config, Term, TermMode};
use alacritty_terminal::vte::ansi::{Processor, StdSyncHandler};

use crate::term::Size;

/// Oltre, si tengono le ultime: basta per leggere e non per riempire la memoria con 50 host.
const HISTORY: usize = 5000;
const PROMPT_ENDS: &str = "#$>%❯»";

pub struct Capture {
    term: Term<VoidListener>,
    parser: Processor<StdSyncHandler>,
    prompt: String,
    /// La riga piena sopra al prompt: bash, se è lungo, lo spezza con un a capo vero.
    pub above: String,
    last: Instant,
    marker: Vec<u8>,
    ended: bool,
    exit: Option<i32>,
}

#[derive(Debug, PartialEq, Clone)]
pub enum Step {
    Running,
    /// Ferma su una riga che non è il prompt: probabilmente aspetta una risposta.
    Waiting(String),
    /// Un paginatore (`--More--`): serve uno spazio per proseguire.
    Pager,
    Done,
}

pub fn is_prompt(line: &str) -> bool {
    line.trim_end().ends_with(|c| PROMPT_ENDS.contains(c))
}

/// Risalendo dal cursore, l'ultima riga che comincia con `prompt` e finisce con `tail`: un
/// comando la cui eco è arrivata dopo l'Invio.
pub fn echoed<T>(t: &Term<T>, prompt: &str, tail: &str) -> Option<String> {
    let mut l = t.grid().cursor.point.line;
    let top = t.topmost_line().max(l - 300);
    while l >= top {
        let mut from = l;
        while from > top && wraps(t, from - 1) {
            from -= 1;
        }
        let mut s = String::new();
        let mut k = from;
        while k <= l {
            push(t, k, t.columns(), &mut s);
            k += 1;
        }
        if let Some(c) = s.trim_end().strip_prefix(prompt).filter(|c| c.ends_with(tail)) {
            return Some(c.into());
        }
        l = from - 1;
    }
    None
}

/// La riga su cui sta il cursore, fino al cursore, e tutto ciò che la precede sullo stesso
/// a capo automatico.
pub fn cursor_line<T>(t: &Term<T>) -> String {
    let at = t.grid().cursor.point;
    let mut top = at.line;
    while top > t.topmost_line() && wraps(t, top - 1) {
        top -= 1;
    }
    let mut s = String::new();
    let mut l = top;
    while l <= at.line {
        // Al margine destro il cursore resta sull’ultimo carattere già scritto.
        let end = if l == at.line && !t.grid().cursor.input_needs_wrap { at.column.0 } else { t.columns() };
        push(t, l, end, &mut s);
        l += 1;
    }
    s
}

/// La riga sopra a `cursor_line`, se arriva fino al bordo.
pub fn full_above<T>(t: &Term<T>) -> String {
    let mut l = t.grid().cursor.point.line;
    while l > t.topmost_line() && wraps(t, l - 1) {
        l -= 1;
    }
    let mut s = String::new();
    if l > t.topmost_line() && t.grid()[l - 1_i32][t.last_column()].c != ' ' {
        push(t, l - 1_i32, t.columns(), &mut s);
    }
    s
}

/// Le ultime `n` righe scritte, con quelle a capo automatico riunite.
pub fn last_lines<T>(t: &Term<T>, n: usize) -> String {
    let (mut out, mut line) = (vec![], String::new());
    let mut l = t.topmost_line().max(t.bottommost_line() - (n + t.screen_lines()));
    while l <= t.bottommost_line() {
        push(t, l, t.columns(), &mut line);
        if !wraps(t, l) || l == t.bottommost_line() {
            out.push(line.trim_end().to_string());
            line.clear();
        }
        l += 1;
    }
    while out.last().is_some_and(String::is_empty) {
        out.pop();
    }
    out.split_off(out.len().saturating_sub(n)).join("\n")
}

fn wraps<T>(t: &Term<T>, l: Line) -> bool {
    t.grid()[l][t.last_column()].flags.contains(Flags::WRAPLINE)
}

fn push<T>(t: &Term<T>, l: Line, end: usize, s: &mut String) {
    for c in 0..end {
        let cell = &t.grid()[l][Column(c)];
        if !cell.flags.intersects(Flags::WIDE_CHAR_SPACER | Flags::LEADING_WIDE_CHAR_SPACER) {
            s.push(if cell.c.is_control() { ' ' } else { cell.c });
            s.extend(cell.zerowidth().unwrap_or_default());
        }
    }
}

impl Capture {
    /// `prompt`: la riga del cursore prima di inviare il comando. Si riscrive all'inizio, così
    /// l'eco va a capo negli stessi punti in cui ci va sullo schermo vero.
    pub fn new(prompt: String, cols: usize) -> Self {
        let size = Size { cols: cols.max(2), rows: 24 };
        let mut c = Capture {
            term: Term::new(Config { scrolling_history: HISTORY, ..Default::default() }, &size, VoidListener),
            parser: Processor::new(),
            prompt,
            above: String::new(),
            last: Instant::now(),
            marker: Vec::new(),
            ended: false,
            exit: None,
        };
        let p = c.prompt.clone();
        c.parser.advance(&mut c.term, p.as_bytes());
        c
    }

    pub fn feed(&mut self, bytes: &[u8]) {
        if self.ended {
            return;
        }
        // OSC 133;D[;status] termina con BEL o ST, anche a cavallo di due letture.
        // Solo la copia di cattura si ferma qui: il terminale continua a ricevere il prompt.
        self.last = Instant::now();
        const PREFIX: &[u8] = b"\x1b]133;D";
        let mut end = bytes.len();
        for (i, &b) in bytes.iter().enumerate() {
            if self.marker.is_empty() && b != 27 {
                continue;
            }
            // ESC ricomincia la ricerca anche dopo CSI o un altro OSC.
            let pending = self.marker.len() > 1 && self.marker.last() == Some(&27);
            if pending && b != b'\\' {
                self.marker.clear();
                self.marker.push(27);
            }
            if b == 7 || (pending && b == b'\\') {
                if pending {
                    self.marker.pop();
                }
                if let Some(tail) = self.marker.strip_prefix(PREFIX) {
                    self.exit = tail.strip_prefix(b";")
                        .filter(|s| s.iter().all(u8::is_ascii_digit))
                        .and_then(|s| std::str::from_utf8(s).ok()?.parse().ok());
                    if tail.is_empty() || self.exit.is_some() {
                        self.ended = true;
                        end = i + 1;
                        break;
                    }
                }
                self.marker.clear();
            } else if b == 27 && !self.marker.starts_with(PREFIX) {
                self.marker.clear();
                self.marker.push(b);
            } else {
                self.marker.push(b);
                if self.marker.len() > 32 || !(PREFIX.starts_with(&self.marker) || self.marker.starts_with(PREFIX)) {
                    self.marker.clear();
                }
            }
        }
        self.parser.advance(&mut self.term, &bytes[..end]);
    }

    /// Il terminale può simulare OSC 133 D: mai usarlo per autorizzare azioni.
    pub fn osc_ended(&self) -> bool {
        self.ended
    }

    pub fn exit_code(&self) -> Option<i32> {
        self.exit
    }

    /// Dopo una risposta il silenzio ricomincia da zero.
    pub fn touch(&mut self) {
        self.last = Instant::now();
    }

    pub fn quiet(&self) -> Duration {
        self.last.elapsed()
    }

    pub fn step(&self) -> Step {
        self.step_after(self.quiet())
    }

    fn step_after(&self, quiet: Duration) -> Step {
        if self.ended {
            return Step::Done;
        }
        let line = cursor_line(&self.term);
        let now = line.trim();
        if self.term.mode().contains(TermMode::ALT_SCREEN) {
            return if quiet > Duration::from_secs(2) { Step::Waiting("programma a tutto schermo".into()) } else { Step::Running };
        }
        if quiet < Duration::from_millis(60) {
            return Step::Running;
        }
        let low = now.to_lowercase();
        if low.len() < 60 && (low.contains("--more--") || low.contains("-- more --") || low.contains("<--- more --->") || low.contains("---(more")) {
            return Step::Pager;
        }
        // Finché il cursore sta sulla riga del comando, la risposta non è cominciata.
        let started = self.term.history_size() > 0 || self.echo_end() < self.term.grid().cursor.point.line;
        let before = self.prompt.trim();
        if started && !before.is_empty() && now == before {
            return Step::Done;
        }
        // Il prompt può cambiare: `cd`, `configure terminal`, un orologio.
        let end = now.chars().next_back();
        let alike = end.is_some_and(|c| PROMPT_ENDS.contains(c) && before.ends_with(c));
        if started && alike && quiet > Duration::from_millis(1200) {
            return Step::Done;
        }
        if quiet > Duration::from_secs(2) {
            if started && before.is_empty() {
                return Step::Done;
            }
            if started && !now.is_empty() {
                return Step::Waiting(now.to_owned());
            }
        }
        Step::Running
    }

    /// L'ultima riga occupata dall'eco del comando.
    fn echo_end(&self) -> Line {
        let mut l = self.term.topmost_line();
        while l < self.term.bottommost_line() && wraps(&self.term, l) {
            l += 1;
        }
        l
    }

    /// Le ultime righe, a comando ancora in corso.
    pub fn tail(&self) -> String {
        let t = &self.term;
        let cursor = t.grid().cursor.point.line;
        let mut l: Line = (cursor - 6_i32).max(self.echo_end() + 1);
        let mut out = vec![];
        while l <= cursor {
            let mut s = String::new();
            push(t, l, t.columns(), &mut s);
            if !s.trim().is_empty() {
                out.push(s.trim_end().to_string());
            }
            l += 1;
        }
        out.split_off(out.len().saturating_sub(4)).join("\n")
    }

    /// La risposta, senza l'eco del comando e senza il prompt finale.
    pub fn text(&self, done: bool) -> String {
        let t = &self.term;
        let cursor = t.grid().cursor.point.line;
        let cut = t.history_size() >= HISTORY;
        let mut l = if cut { t.topmost_line() } else { self.echo_end() + 1 };
        let (mut out, mut line): (Vec<String>, _) = (vec![], String::new());
        while l <= cursor {
            push(t, l, t.columns(), &mut line);
            if !wraps(t, l) || l == cursor {
                out.push(line.trim_end().to_string());
                line.clear();
            }
            l += 1;
        }
        if done && !self.ended {
            out.pop();
            // La prima metà di un prompt spezzato comincia come prima: `utente@host`.
            let start = |s: &str| s.chars().take(4).collect::<String>();
            if !self.above.is_empty() && out.last().is_some_and(|l| l.chars().count() >= t.columns() && start(l) == start(&self.above)) {
                out.pop();
            }
            // Un prompt di due righe: sopra a `❯` c'è il percorso, preceduto da una riga vuota.
            if self.prompt.trim() == "❯" && out.len() > 1 && out[out.len() - 2].is_empty() {
                out.pop();
            }
        }
        while out.last().is_some_and(String::is_empty) {
            out.pop();
        }
        let skip = out.iter().take_while(|l| l.is_empty()).count();
        let mut s = out.split_off(skip).join("\n");
        if cut {
            s.insert_str(0, crate::lang::tr("… (solo le ultime 5000 righe)\n"));
        }
        s
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Outcome {
    Hit,
    Nothing,
    Error,
}

/// Una risposta contiene qualcosa, o solo l'intestazione di una tabella vuota?
pub fn judge(command: &str, text: &str) -> Outcome {
    let lines: Vec<&str> = text.lines().map(str::trim).filter(|l| !l.is_empty()).collect();
    // Il silenzio non è prova di riuscita, nemmeno per un comando di modifica.
    if lines.is_empty() {
        return Outcome::Nothing;
    }
    if crate::digest::acts(command) {
        let warns = |l: &str| ["w:", "warning", "avviso"].iter().any(|k| l.to_lowercase().starts_with(k));
        return if lines.iter().any(|l| is_error(l) && !warns(l)) { Outcome::Error } else { Outcome::Hit };
    }
    let reader = reads(command);
    let is_error = |l: &str| is_error(l) && reader.is_none_or(|c| l.contains(c) && l.contains(": ") && !l.starts_with(|d: char| d.is_ascii_digit()) || l.starts_with("% "));
    let error = lines.iter().any(|l| is_error(l));
    let useful: Vec<&&str> = lines.iter().filter(|l| !is_error(l) && !is_none(l)).collect();
    let rule = |l: &str| l.chars().all(|c| "-=+| ".contains(c));
    // Dopo l'ultima riga di trattini cominciano i dati: se non ce ne sono, la tabella è vuota.
    let rows = match useful.iter().rposition(|l| rule(l)) {
        Some(i) => &useful[i + 1..],
        None => &useful[..],
    };
    let hit = match address(command) {
        // Si è cercato un indirizzo: conta solo chi lo nomina, qualunque sia il formato.
        Some(a) => rows.iter().any(|l| mentions(l, &a)),
        None => !rows.is_empty(),
    };
    // Un gestore di pacchetti scrive molto anche quando fallisce: lì il testo non è un successo.
    // Un singolo «permesso negato» in mezzo a una ricerca riuscita, invece, non la annulla.
    let last = lines.len().saturating_sub(3);
    if reader.is_none() && address(command).is_none() && lines.iter().enumerate().any(|(i, l)| fatal(l, i >= last)) {
        return Outcome::Error;
    }
    match (hit, error) {
        (true, _) => Outcome::Hit,
        (false, true) => Outcome::Error,
        (false, false) => Outcome::Nothing,
    }
}

/// Chi mostra un file o un registro: gli errori scritti lì dentro non sono suoi.
fn reads(command: &str) -> Option<&str> {
    let first = command.split_whitespace().find(|w| !["sudo", "doas"].contains(w))?;
    ["grep", "zgrep", "journalctl", "dmesg", "tail", "head", "cat", "zcat"].contains(&first).then_some(first)
}

fn fatal(l: &str, at_end: bool) -> bool {
    if is_none(l) {
        return false;
    }
    let start = |k: &[&str]| k.iter().any(|s| l.starts_with(s));
    start(&["E: ", "Err:", "% ", "fatal: ", "dpkg: error"])
        || (at_end && start(&["error:", "Error:", "ERROR:", "Errore:", "FAILED", "Failed to "]))
}

pub fn is_error(l: &str) -> bool {
    let t = l.trim().to_lowercase();
    let start = ["% ", "%error", "error:", "error ", "e: ", "err:", "fatal:", "fatal error", "errore:", "failed", "syntax error",
        "dpkg: error", "errors were encountered", "npm err!", "sub-process "];
    let inside = [
        "command not found", "comando non trovato", "permission denied", "permesso negato", "no such file or directory", "file o directory non esistente",
        "invalid input detected", "unknown command", "incomplete command", "ambiguous command", "operation not permitted", ": not found",
        "connection refused", "no space left on device", "could not get lock", "unable to locate package", "failed because", "could not resolve", "temporary failure",
        "no route to host", "read-only file system", "cannot allocate memory", "unmet dependencies", "port is already allocated", "address already in use", "is not recognized as", "non è riconosciuto come",
    ];
    (start.iter().any(|s| t.starts_with(s)) || inside.iter().any(|s| t.contains(s))) && !is_none(l)
}

fn is_none(l: &str) -> bool {
    let t = l.trim().trim_start_matches('%').trim().to_lowercase();
    let start = [
        "no entries", "no matching", "no match", "no results", "no mac address", "no such entry", "no entry", "not found", "nothing found", "nessun",
        "address not found", "unable to locate mac",
    ];
    start.iter().any(|s| t.starts_with(s))
        || (t.starts_with("total") && t.rsplit([':', '=', ' ']).next() == Some("0"))
        || ["0 matches", "0 entries", "0 results", "0 rows"].iter().any(|s| t.starts_with(s))
}

#[derive(Debug, PartialEq)]
enum Address {
    Mac(String),
    Ip(String),
}

fn hex_only(s: &str) -> String {
    s.chars().filter(char::is_ascii_hexdigit).collect::<String>().to_lowercase()
}

fn mac(token: &str) -> Option<String> {
    let sep = token.contains(['.', ':', '-']);
    let clean = token.chars().all(|c| c.is_ascii_hexdigit() || ".:-".contains(c));
    let hex = hex_only(token);
    (sep && clean && hex.len() == 12 && token.len() <= 17).then_some(hex)
}

fn tokens(s: &str) -> impl Iterator<Item = &str> {
    s.split(|c: char| c.is_whitespace() || "\"'(),;[]|=".contains(c)).filter(|t| !t.is_empty())
}

fn address(command: &str) -> Option<Address> {
    tokens(command).find_map(|t| mac(t).map(Address::Mac).or_else(|| t.parse::<std::net::IpAddr>().ok().map(|_| Address::Ip(t.to_lowercase()))))
}

fn mentions(line: &str, a: &Address) -> bool {
    match a {
        Address::Mac(m) => tokens(line).any(|t| mac(t).as_ref() == Some(m)),
        Address::Ip(ip) => {
            // 10.0.0.1 non deve combaciare con 10.0.0.12 o 110.0.0.1.
            let l = line.to_lowercase();
            l.match_indices(ip.as_str()).any(|(i, _)| {
                let part = |c: char| c.is_ascii_digit();
                !l[..i].ends_with(part) && !l[i + ip.len()..].starts_with(part)
            })
        }
    }
}

/// Comandi che su molte macchine insieme meritano una conferma.
pub fn risky(command: &str) -> bool {
    let words: Vec<String> = command.split(|c: char| c.is_whitespace() || ";|&".contains(c)).filter(|w| !w.is_empty()).map(str::to_lowercase).collect();
    let bare = |w: &String| w.rsplit('/').next().unwrap_or("").to_string();
    words.iter().enumerate().any(|(i, w)| {
        let b = bare(w);
        ["reload", "reboot", "shutdown", "poweroff", "halt", "mkfs", "dd", "rm", "del", "erase", "format", "write", "wipefs", "init"].contains(&b.as_str())
            && (b != "init" || words.get(i + 1).is_some_and(|n| n == "0" || n == "6"))
            && (b != "write" || words.get(i + 1).is_some_and(|n| n == "erase"))
            || b.starts_with("mkfs.")
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    const HEAD: &str = "          Mac Address Table\n-------------------------------------------\n\nVlan    Mac Address       Type        Ports\n----    -----------       --------    -----\n";
    const CMD: &str = "show mac address-table address 0011.22aa.bbcc";

    #[test]
    fn osc_after_color_keeps_last_line_and_first_status() {
        let mut c = Capture::new("$ ".into(), 80);
        for b in b"cmd\r\nlast\x1b[0m\x1b]133;D;17\x07prompt\x1b]133;D;0\x07" {
            c.feed(&[*b]);
        }
        assert_eq!(c.exit_code(), Some(17));
        assert_eq!(c.text(true), "last");
    }

    #[test]
    fn osc_without_status_is_distinct_from_prompt_and_bad_codes() {
        let mut c = Capture::new("$ ".into(), 80);
        c.feed(b"cmd\r\n\x1b]133;D;bad\x07\x1b]133;D;99999999999\x07");
        assert!(!c.osc_ended());
        c.feed(b"last\x1b]133;D\x07$ ");
        assert!(c.osc_ended());
        assert_eq!(c.exit_code(), None);
        assert_eq!(c.text(true), "last");
    }

    #[test]
    fn osc_end_without_prompt() {
        let mut c = Capture::new("$ ".into(), 80);
        c.feed(b"false\r\noutput\r\n\x1b]133;D;1\x1b");
        assert_eq!(c.step_after(Duration::from_millis(100)), Step::Running);
        c.feed(b"\\");
        assert_eq!(c.exit_code(), Some(1));
        assert_eq!(c.step_after(Duration::from_millis(100)), Step::Done);
        assert_eq!(c.text(true), "output");
    }

    #[test]
    fn two_line_prompt_is_not_an_answer() {
        let run = |answer: &str| {
            let mut c = Capture::new("❯ ".into(), 80);
            c.feed(format!("comando\r\n{answer}\r\n~/dir\r\n❯ ").as_bytes());
            assert_eq!(c.step_after(Duration::from_millis(100)), Step::Done);
            c.text(true)
        };
        assert_eq!(run(""), "");
        assert_eq!(run("uno\r\ndue\r\n"), "uno\ndue");
    }

    #[test]
    fn cisco_mac_lookup() {
        assert_eq!(judge(CMD, HEAD), Outcome::Nothing);
        assert_eq!(judge(CMD, &format!("{HEAD}Total Mac Addresses for this criterion: 0")), Outcome::Nothing);
        let row = format!("{HEAD}  20    0011.22aa.bbcc    DYNAMIC     Gi1/0/7\nTotal Mac Addresses for this criterion: 1");
        assert_eq!(judge(CMD, &row), Outcome::Hit);
        // Stesso indirizzo scritto come vuole un altro produttore.
        assert_eq!(judge(CMD, "00:11:22:AA:BB:CC  port 7"), Outcome::Hit);
        assert_eq!(judge(CMD, "% Invalid input detected at '^' marker."), Outcome::Error);
        assert_eq!(judge(CMD, "% MAC address not in table"), Outcome::Error);
    }

    #[test]
    fn files_and_updates() {
        assert_eq!(judge("find / -name x.conf", ""), Outcome::Nothing);
        assert_eq!(judge("find / -name x.conf", "find: '/root': Permission denied\n/etc/x.conf"), Outcome::Hit);
        assert_eq!(judge("ls x", "ls: cannot access 'x': No such file or directory"), Outcome::Error);
        assert_eq!(judge("apt update", "E: Could not get lock /var/lib/apt/lists/lock"), Outcome::Error);
        let half = "Reading package lists... Done\nE: Could not get lock /var/lib/apt/lists/lock\nN: Be aware";
        assert_eq!(judge("apt update", half), Outcome::Error);
        assert_eq!(judge("grep -r error /var/log", "error: a\nriga\nriga\nriga"), Outcome::Hit);
        assert_eq!(judge("apt update", "Hit:1 http://archive.ubuntu.com noble InRelease\nAll packages are up to date."), Outcome::Hit);
        assert_eq!(judge("show arp 10.0.0.1", "Internet 10.0.0.12 - 0011.2233.4455"), Outcome::Nothing);
    }

    #[test]
    fn commands_that_act() {
        assert_eq!(judge("systemctl restart nginx", ""), Outcome::Nothing);
        let job = "Job for nginx.service failed because the control process exited with error code.\nSee \"systemctl status nginx.service\" for details.";
        assert_eq!(judge("systemctl restart nginx", job), Outcome::Error);
        assert_eq!(judge("apt upgrade -y", "Unpacking x\ndpkg: error processing archive x.deb\n cannot copy extracted data: No space left on device"), Outcome::Error);
        assert_eq!(judge("apt update", "W: Failed to fetch http://x Could not resolve 'x'\nAll packages are up to date."), Outcome::Hit);
        // Un errore scritto in un registro non è un errore di chi lo legge.
        assert_eq!(judge("grep refused /var/log/x", "12:00 app: connection refused"), Outcome::Hit);
        assert_eq!(judge("journalctl -n 1", "Dec 27 web app[1]: fatal: connection refused"), Outcome::Hit);
        assert_eq!(judge("cat /x", "cat: /x: No such file or directory"), Outcome::Error);
    }

    #[test]
    fn dangerous_commands() {
        for c in ["sudo rm -rf /tmp/x", "reload", "write erase", "init 0", "/sbin/reboot", "mkfs.ext4 /dev/sdb"] {
            assert!(risky(c), "{c}");
        }
        for c in ["show version", "write memory", "apt update", "grep form x", "systemctl status init"] {
            assert!(!risky(c), "{c}");
        }
    }

    fn cap(prompt: &str, cols: usize, out: &str) -> Capture {
        let mut c = Capture::new(prompt.into(), cols);
        c.feed(out.as_bytes());
        c
    }

    #[test]
    fn waiting_keeps_the_whole_wrapped_question_only() {
        let prefix = "a".repeat(86);
        for suffix in ["Password:", "Password:A", "Password: B"] {
            let question = format!("{prefix}{suffix}");
            let c = cap("$ ", 16, &format!("cmd\r\noutput\r\n{question}"));
            assert_eq!(c.step_after(Duration::from_secs(3)), Step::Waiting(question.trim_end().into()));
        }
    }

    #[test]
    fn prompt_ends_the_capture() {
        let ms = Duration::from_millis;
        let c = cap("sw1#", 20, "show something very long here\r\nriga uno\r\nriga due\r\nsw1#");
        assert_eq!(c.step_after(ms(100)), Step::Done);
        assert_eq!(c.text(true), "riga uno\nriga due");
        // Solo l'eco, anche a capo: non è finita.
        assert_eq!(cap("sw1#", 20, "show something very long here").step_after(ms(100)), Step::Running);
        assert_eq!(cap("sw1#", 80, "").step_after(ms(500)), Step::Running);
        assert_eq!(cap("sw1#", 80, "show run\r\na\r\n --More-- ").step_after(ms(100)), Step::Pager);
        assert_eq!(cap("u@h:~$ ", 80, "sudo x\r\n[sudo] password for u: ").step_after(ms(2500)), Step::Waiting("[sudo] password for u:".into()));
        let cd = cap("u@h:~$ ", 80, "cd /etc\r\nu@h:/etc$ ");
        assert_eq!((cd.step_after(ms(100)), cd.step_after(ms(1300))), (Step::Running, Step::Done));
        assert_eq!(cd.text(true), "");
    }

    #[test]
    fn a_prompt_longer_than_the_window_is_not_an_answer() {
        let mut t = Term::new(Config::default(), &Size { cols: 12, rows: 6 }, VoidListener);
        Processor::<StdSyncHandler>::new().advance(&mut t, b"u@h:/var/log\r\n/apt# ");
        assert_eq!((cursor_line(&t).as_str(), full_above(&t).as_str()), ("/apt# ", "u@h:/var/log"));
        let mut c = cap(&cursor_line(&t), 12, "ls\r\nterm.log.xyz\r\nu@h:/var/log\r\n/apt# ");
        c.above = full_above(&t);
        assert_eq!(c.text(true), "term.log.xyz");
    }

    #[test]
    fn progress_bars_and_pagers_leave_no_trace() {
        let c = cap("$ ", 80, "apt\r\n10%\r50%\r100% fatto\r\n --More-- \r          \rfine\r\n$ ");
        assert_eq!(c.text(true), "100% fatto\nfine");
    }
}
