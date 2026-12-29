//! Solo chiusure esplicite: Drop, cadute di rete e prove non eseguono comandi.
use super::{Session, runtime};
use crate::model::{Kind, Profile};
use crate::term::{Cmd, Shared, Status, lock};
use alacritty_terminal::term::TermMode;
use std::sync::{
    Mutex,
    atomic::{AtomicBool, AtomicUsize, Ordering},
};
use std::time::{Duration, Instant};

const LIMIT: Duration = Duration::from_secs(4);
static PENDING: AtomicUsize = AtomicUsize::new(0);

/// Solo all'uscita dall'app. Una scadenza per tutte le schede, anche quelle appena rimosse.
pub(crate) fn settle() {
    let since = Instant::now();
    while PENDING.load(Ordering::Acquire) != 0
        && since.elapsed() < LIMIT + Duration::from_millis(100)
    {
        std::thread::sleep(Duration::from_millis(20));
    }
}

#[derive(Default)]
pub(crate) struct Exit {
    script: Mutex<String>,
    active: AtomicBool,
    feeding: AtomicUsize,
    output: Mutex<(Vec<u8>, Option<Instant>)>,
}

impl Exit {
    pub(super) fn configure(&self, p: &Profile) {
        // Conserva il valore effettivo, anche quando viene dal gruppo.
        let supported = matches!(p.kind, Kind::Ssh | Kind::Telnet)
            || (p.kind == Kind::Local && super::local::interactive(&p.command));
        *lock(&self.script) = if supported && p.valid_exit_script() {
            p.exit_script.clone()
        } else {
            String::new()
        };
        *lock(&self.output) = Default::default();
        self.active.store(false, Ordering::Release);
    }

    pub(crate) fn active(&self) -> bool {
        self.active.load(Ordering::Acquire)
    }

    pub(crate) fn feed(&self, bytes: &[u8]) {
        if !self.active() || bytes.is_empty() {
            return;
        }
        // Segnala anche i byte già letti ma ancora in attesa del blocco.
        self.feeding.fetch_add(1, Ordering::AcqRel);
        let mut out = lock(&self.output);
        self.feeding.fetch_sub(1, Ordering::AcqRel);
        let tail = &bytes[bytes.len().saturating_sub(2048)..];
        let cut = (out.0.len() + tail.len()).saturating_sub(2048);
        out.0.drain(..cut);
        out.0.extend_from_slice(tail);
        out.1 = Some(Instant::now());
    }
}

// I marcatori non autenticano un host: configurare script solo su macchine fidate.
// Da remoto richiediamo inizio e fine prompt. Su Linux possiamo verificare anche
// il gruppo in primo piano e riconoscere readline che riattiva il bracketed paste.
fn ready(bytes: &[u8], shared: &Shared, local: bool, mode: TermMode) -> bool {
    let has = |s: &[u8]| bytes.windows(s.len()).any(|w| w == s);
    let marked = (has(b"\x1b]133;A\x07") || has(b"\x1b]133;A\x1b\\"))
        && (bytes.ends_with(b"\x1b]133;B\x07") || bytes.ends_with(b"\x1b]133;B\x1b\\"));
    #[cfg(target_os = "linux")]
    if local {
        let Some(pid) = *lock(&shared.pid) else {
            return false;
        };
        // Con `exec` un editor potrebbe conservare PID e gruppo della shell.
        let Ok(exe) = std::fs::read_link(format!("/proc/{pid}/exe")) else {
            return false;
        };
        if !exe
            .file_name()
            .and_then(|n| n.to_str())
            .is_some_and(super::local::interactive)
        {
            return false;
        }
        let Ok(stat) = std::fs::read_to_string(format!("/proc/{pid}/stat")) else {
            return false;
        };
        let Some((_, rest)) = stat.rsplit_once(") ") else {
            return false;
        };
        let mut fields = rest.split_whitespace();
        if fields.nth(2).and_then(|v| v.parse().ok()) != Some(pid)
            || fields.nth(2).and_then(|v| v.parse().ok()) != Some(pid)
        {
            return false;
        }
        return marked || (mode.contains(TermMode::BRACKETED_PASTE) && has(b"\x1b[?2004h"));
    }
    #[cfg(not(target_os = "linux"))]
    let _ = (shared, local, mode);
    marked
}

fn close(shared: &Shared, local: bool) {
    shared.send(Cmd::Close);
    if local && shared.status() == Status::Open {
        shared.set_status(Status::Closed(None));
    }
}

impl Session {
    pub(crate) fn stop(&self) {
        self.finish(true);
    }

    pub(super) fn finish(&self, interrupt: bool) {
        let shared = self.shared.clone();
        let local = self.profile.kind == Kind::Local;
        let mut configured = lock(&shared.exit.script);
        if shared.exit.active() {
            return;
        }
        let script = std::mem::take(&mut *configured);
        if shared.status() != Status::Open
            || shared.has_ask()
            || (!interrupt && script.trim().is_empty())
        {
            close(&shared, local);
            return;
        }
        let typed = shared.typed();
        let start = Instant::now();
        shared.exit.active.store(true, Ordering::Release);
        drop(configured);
        let screen = self.screen.clone();
        let claim = shared.claim();
        // Non riutilizzare nemmeno un prompt arrivato tra la richiesta e Ctrl+C.
        let mut out = lock(&shared.exit.output);
        shared.send(Cmd::Input(vec![3]));
        *out = Default::default();
        drop(out);
        PENDING.fetch_add(1, Ordering::AcqRel);
        runtime().spawn(async move {
            let cancelled = || {
                shared.status() != Status::Open
                    || shared.has_ask()
                    || shared.typed() != typed
                    || start.elapsed() >= LIMIT
            };
            let mut lines = script.lines().filter(|l| !l.trim().is_empty());
            loop {
                tokio::time::sleep(Duration::from_millis(50)).await;
                if claim.is_none() || script.trim().is_empty() || cancelled() {
                    break;
                }
                let t = screen.lock();
                let mut out = lock(&shared.exit.output);
                if !out
                    .1
                    .is_some_and(|last| last.elapsed() >= Duration::from_millis(250))
                {
                    continue;
                }
                if t.mode().contains(TermMode::ALT_SCREEN) {
                    break;
                }
                let prompt = crate::capture::cursor_line(&t);
                if prompt.trim() == ">"
                    || !crate::capture::is_prompt(&prompt)
                    || !ready(&out.0, &shared, local, *t.mode())
                {
                    continue;
                }
                let Some(line) = lines.next() else { break };
                let cmd = Cmd::Input(format!("{line}\r").into_bytes());
                // L'attesa dei blocchi e la verifica del prompt possono aver cambiato lo stato.
                if cancelled() || shared.exit.feeding.load(Ordering::Acquire) != 0 {
                    break;
                }
                *out = Default::default();
                shared.send(cmd);
            }
            drop(claim);
            close(&shared, local);
            shared.exit.active.store(false, Ordering::Release);
            PENDING.fetch_sub(1, Ordering::AcqRel);
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::term::{self, Sink};
    use std::sync::mpsc::{Receiver, channel};

    fn fixture(script: &str) -> (Session, Sink, Receiver<Vec<u8>>) {
        let (screen, shared) = term::new(&Default::default(), 100, crate::schemes::pick("", true));
        let sink = Sink::new(screen.clone(), shared.clone());
        let (tx, rx) = channel();
        shared.set_writer(move |c| match c {
            Cmd::Input(b) => tx.send(b).unwrap(),
            Cmd::Close => {
                let _ = tx.send(vec![]);
            }
            _ => (),
        });
        shared.opened();
        let mut profile = Profile::of(Kind::Ssh);
        profile.exit_script = script.into();
        shared.exit.configure(&profile);
        (
            Session {
                profile,
                shared,
                screen,
            },
            sink,
            rx,
        )
    }

    #[test]
    fn stop_interrupts_then_waits_for_each_fresh_prompt_even_after_drop() {
        let (s, mut sink, rx) = fixture("one\ntwo");
        sink.feed(b"\x1b[?2004h$ ");
        s.stop();
        s.disconnect();
        drop(s);
        let recv = || rx.recv_timeout(Duration::from_secs(2)).unwrap();
        assert_eq!(recv(), [3]);
        sink.feed(b"\r\n$ ");
        assert!(rx.recv_timeout(Duration::from_millis(400)).is_err());
        sink.feed(b"\r\n\x1b]133;A\x07$ \x1b]13");
        sink.feed(b"3;B\x07");
        assert_eq!(recv(), b"one\r");
        assert!(rx.recv_timeout(Duration::from_millis(400)).is_err());
        sink.feed(b"\r\n\x1b]133;A\x07$ \x1b]133;B\x07");
        assert_eq!(recv(), b"two\r");
        sink.feed(b"\r\n\x1b]133;A\x07$ \x1b]133;B\x07");
        assert!(recv().is_empty());
    }

    #[test]
    fn timeout_without_shell_markers_only_closes() {
        let (s, mut sink, rx) = fixture("skip");
        s.disconnect();
        assert_eq!(rx.recv().unwrap(), [3]);
        sink.feed(b"\r\n\x1b[?2004h$ ");
        assert!(rx.recv_timeout(Duration::from_secs(6)).unwrap().is_empty());
    }

    #[test]
    fn normal_close_without_script_does_not_interrupt() {
        let (s, _, rx) = fixture("");
        s.disconnect();
        assert!(rx.recv().unwrap().is_empty());
    }

    #[test]
    fn typing_cancels_exit_script() {
        let (s, mut sink, rx) = fixture("skip");
        s.stop();
        assert_eq!(rx.recv().unwrap(), [3]);
        sink.feed(b"\r\n\x1b]133;A\x07$ \x1b]133;B\x07");
        s.shared.input(b"x".to_vec());
        assert!(rx.recv_timeout(Duration::from_secs(2)).unwrap().is_empty());
    }

    #[test]
    fn typing_while_waiting_for_output_lock_cancels_dispatch() {
        let (s, mut sink, rx) = fixture("skip");
        s.stop();
        assert_eq!(rx.recv().unwrap(), [3]);
        sink.feed(b"\r\n\x1b]133;A\x07$ \x1b]133;B\x07");
        let mut out = lock(&s.shared.exit.output);
        out.1 = Some(Instant::now() - Duration::from_secs(1));
        // Il worker ha superato i controlli iniziali quando trattiene lo schermo.
        let start = Instant::now();
        while s.screen.try_lock_unfair().is_some() {
            assert!(start.elapsed() < Duration::from_secs(2));
            std::thread::yield_now();
        }
        s.shared.input(b"x".to_vec());
        drop(out);
        assert!(rx.recv_timeout(Duration::from_secs(2)).unwrap().is_empty());
    }

    #[test]
    fn uncertain_program_never_gets_script() {
        let (s, mut sink, rx) = fixture("not for editor");
        s.disconnect();
        assert_eq!(rx.recv().unwrap(), [3]);
        sink.feed(b"\x1b[?1049h\x1b[?2004h$ ");
        assert!(rx.recv_timeout(Duration::from_secs(6)).unwrap().is_empty());
    }

    #[test]
    #[cfg(target_os = "linux")]
    fn real_bash_interrupts_sleep_before_exit_script() {
        bash_close(true);
    }

    #[test]
    #[cfg(target_os = "linux")]
    fn real_bash_idle_close() {
        bash_close(false);
    }

    #[cfg(target_os = "linux")]
    fn bash_close(busy: bool) {
        let mut p = Profile::of(Kind::Local);
        p.command = "/bin/bash --noprofile --norc -i".into();
        p.exit_script = "printf 'done:%s' WORKED".into();
        let s = Session::open(
            &Default::default(),
            p,
            vec![],
            100,
            crate::schemes::pick("", true),
        );
        let wait = |check: &dyn Fn() -> bool| {
            let start = Instant::now();
            while !check() && start.elapsed() < Duration::from_secs(6) {
                std::thread::sleep(Duration::from_millis(30));
            }
            assert!(check(), "{}", crate::capture::cursor_line(&s.screen.lock()));
        };
        let paste = || s.screen.lock().mode().contains(TermMode::BRACKETED_PASTE);
        wait(&paste);
        if busy {
            s.shared.input(b"sleep 20\r".to_vec());
            wait(&|| !paste());
            s.stop();
        } else {
            s.disconnect();
        }
        wait(&|| !s.shared.exit.active());
        assert_eq!(s.shared.status(), Status::Closed(None));
        assert!(crate::capture::cursor_line(&s.screen.lock()).contains("done:WORKED"));
    }

    #[test]
    fn exit_script_profile() {
        let old: crate::model::Profile = serde_json::from_str("{}").unwrap();
        assert!(old.exit_script.is_empty());
        let mut p = old;
        p.exit_script = "pwd\necho ok".into();
        assert!(p.valid_exit_script());
        p.exit_script = "pwd\rfoo".into();
        assert!(!p.valid_exit_script());
    }
}
