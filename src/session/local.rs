//! La shell del computer: pty su Unix e Android, ConPTY su Windows.

use crate::tf;
use std::io::Read;
use std::sync::Arc;

use alacritty_terminal::event::{OnResize, WindowSize};
use alacritty_terminal::event_loop::{EventLoop, Msg};
use alacritty_terminal::tty::{self, ChildEvent, EventedPty, EventedReadWrite, Pty};
use polling::{Event, PollMode, Poller};

use crate::model::Profile;
use crate::term::{Cmd, Guard, Proxy, Screen, Shared, Sink, Status};

pub fn start(p: &Profile, screen: Screen, mut sink: Sink) {
    let shared = sink.shared.clone();
    match spawn(p, screen, shared.size(), Proxy(shared.clone())) {
        Ok(tx) => {
            shared.set_writer(move |c| {
                let _ = tx.send(match c {
                    Cmd::Input(b) => Msg::Input(b.into()),
                    Cmd::Resize(s) => Msg::Resize(s),
                    Cmd::Close => Msg::Shutdown,
                });
            });
            shared.opened();
        }
        Err(e) => {
            sink.note(&e);
            shared.set_status(Status::Closed(Some(e)));
        }
    }
}

fn spawn(
    p: &Profile,
    screen: Screen,
    size: WindowSize,
    proxy: Proxy,
) -> Result<alacritty_terminal::event_loop::EventLoopSender, String> {
    let mut parts = crate::agents::argv(&p.command).unwrap_or_else(|| split(&p.command));
    if parts.is_empty() {
        parts = shells().first().map(|s| split(&s.1)).unwrap_or_default();
    }
    let mut env = std::collections::HashMap::new();
    if p.dressed {
        super::dress::dress(&mut parts, &mut env);
    }
    let shell = if parts.is_empty() {
        None
    } else {
        let program = parts.remove(0);
        Some(tty::Shell::new(program, parts))
    };
    let home = std::env::var_os(if cfg!(windows) { "USERPROFILE" } else { "HOME" });
    let mut opt = tty::Options {
        shell,
        working_directory: if p.cwd.trim().is_empty() { home } else { Some(p.cwd.trim().into()) }.map(Into::into),
        drain_on_exit: true,
        env,
        #[cfg(windows)]
        escape_args: false,
    };
    for (k, v) in [("TERM", "xterm-256color"), ("COLORTERM", "truecolor"), ("TERM_PROGRAM", "DuckTerm")] {
        opt.env.insert(k.into(), v.into());
    }
    for (k, v) in p.env.lines().filter_map(|l| l.split_once('=')) {
        opt.env.insert(k.trim().into(), v.trim().into());
    }
    if let Some((at, token)) = crate::agents::seat() {
        crate::agents::wire(&mut opt.env, crate::agents::card(&at, &token));
        opt.env.insert(crate::agents::VAR.into(), at);
        proxy.0.set_token(token);
    }
    // Aperto da un'icona, macOS non dice in che lingua si scrive: senza, i caratteri non ASCII si rompono.
    if cfg!(target_os = "macos") && ["LC_ALL", "LC_CTYPE", "LANG"].iter().all(|k| std::env::var_os(k).is_none()) {
        opt.env.insert("LC_CTYPE".into(), "UTF-8".into());
    }
    let pty = tty::new(&opt, size, 0).map_err(|e| tf!("Shell non avviata: {}", e))?;
    #[cfg(unix)]
    {
        *crate::term::lock(&proxy.0.pid) = Some(pty.child().id());
    }
    let pty = Tap { pty, shared: proxy.0.clone(), guard: Guard::default() };
    let l = EventLoop::new(screen, proxy, pty, true, false).map_err(|e| e.to_string())?;
    let tx = l.channel();
    l.spawn();
    Ok(tx)
}

/// La pty, che lascia vedere ciò che legge a chi sta catturando un comando.
struct Tap {
    pty: Pty,
    shared: Arc<Shared>,
    guard: Guard,
}

impl Read for Tap {
    fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
        loop {
            let got = self.pty.reader().read(buf)?;
            let n = self.guard.pass(&mut buf[..got]);
            // Zero vorrebbe dire che la shell è finita.
            if n > 0 || got == 0 {
                self.shared.tap(&buf[..n]);
                return Ok(n);
            }
        }
    }
}

impl EventedReadWrite for Tap {
    type Reader = Self;
    type Writer = <Pty as EventedReadWrite>::Writer;

    unsafe fn register(&mut self, p: &Arc<Poller>, e: Event, m: PollMode) -> std::io::Result<()> {
        // SAFETY: stesse garanzie richieste a chi chiama questa funzione.
        unsafe { self.pty.register(p, e, m) }
    }
    fn reregister(&mut self, p: &Arc<Poller>, e: Event, m: PollMode) -> std::io::Result<()> {
        self.pty.reregister(p, e, m)
    }
    fn deregister(&mut self, p: &Arc<Poller>) -> std::io::Result<()> {
        self.pty.deregister(p)
    }
    fn reader(&mut self) -> &mut Self {
        self
    }
    fn writer(&mut self) -> &mut Self::Writer {
        self.pty.writer()
    }
}

impl EventedPty for Tap {
    fn next_child_event(&mut self) -> Option<ChildEvent> {
        self.pty.next_child_event()
    }
}

impl OnResize for Tap {
    fn on_resize(&mut self, s: WindowSize) {
        self.pty.on_resize(s);
    }
}

/// Le shell di questo computer, nome e comando. La prima è quella usata se non se ne sceglie
/// una: la più svelta ad aprirsi fra quelle che sanno correggere la riga e ricordare i comandi.
pub fn shells() -> &'static [(String, String)] {
    static FOUND: std::sync::OnceLock<Vec<(String, String)>> = std::sync::OnceLock::new();
    FOUND.get_or_init(|| {
        if cfg!(target_os = "ios") {
            return vec![];
        }
        if cfg!(target_os = "android") {
            return vec![("sh".into(), "/system/bin/sh".into())];
        }
        let path = std::env::var_os("PATH").unwrap_or_default();
        let mut dirs: Vec<std::path::PathBuf> = std::env::split_paths(&path).collect();
        // Aperta da un'icona, su macOS la variabile PATH ha solo le cartelle di sistema.
        if cfg!(unix) {
            dirs.extend(["/bin", "/usr/bin", "/usr/local/bin", "/opt/homebrew/bin"].map(Into::into));
        } else if let Some(p) = std::env::var_os("ProgramFiles") {
            dirs.push(std::path::PathBuf::from(p).join(r"Git\bin"));
        }
        // Su macOS la shell deve essere di login: è lì che si completa PATH.
        let names: &[(&str, &str)] = if cfg!(windows) {
            &[("cmd", ""), ("powershell", " -NoLogo"), ("pwsh", " -NoLogo"), ("wsl", ""), ("bash", " -i")]
        } else if cfg!(target_os = "macos") {
            &[("zsh", " -l"), ("bash", " -l"), ("fish", " -l"), ("nu", " -l")]
        } else {
            &[("bash", ""), ("zsh", ""), ("fish", ""), ("nu", ""), ("ksh", "")]
        };
        let find = |n: &str| dirs.iter().map(|d| d.join(format!("{n}{}", std::env::consts::EXE_SUFFIX))).find(|f| f.is_file());
        names.iter().filter_map(|(n, args)| find(n).map(|f| (n.to_string(), format!("\"{}\"{args}", f.display())))).collect()
    })
}

/// Windows intitola una shell col percorso del suo programma: qui diventa il nome con cui la si
/// conosce. Ciò che sta prima ("Amministratore: ") e dopo (" - ping") resta.
pub fn plain_title(t: &str) -> std::borrow::Cow<'_, str> {
    let low = t.to_ascii_lowercase();
    let (Some(colon), Some(end)) = (low.find(":\\"), low.find(".exe")) else { return t.into() };
    let rest = &t[end + 4..];
    if colon == 0 || end < colon || !low.as_bytes()[colon - 1].is_ascii_alphabetic() || !(rest.is_empty() || rest.starts_with(" - ")) {
        return t.into();
    }
    let path = &low[colon - 1..end];
    let stem = path.rsplit('\\').next().unwrap_or_default();
    let name = match stem {
        "powershell" => "Windows PowerShell",
        "pwsh" if path.contains("preview") => "PowerShell Preview",
        "pwsh" if path.contains("\\powershell\\7\\") || path.contains("microsoft.powershell_7") => "PowerShell 7",
        "pwsh" => "PowerShell",
        _ => &t[end - stem.len()..end],
    };
    format!("{}{name}{rest}", &t[..colon - 1]).into()
}

/// Divide un comando rispettando le virgolette. I backslash restano: su Windows sono percorsi.
pub fn split(s: &str) -> Vec<String> {
    let (mut out, mut cur, mut quote, mut any) = (vec![], String::new(), None, false);
    for c in s.chars() {
        match quote {
            Some(q) if c == q => quote = None,
            Some(_) => cur.push(c),
            None if c == '"' || c == '\'' => {
                quote = Some(c);
                any = true;
            }
            None if c.is_whitespace() => {
                if any || !cur.is_empty() {
                    out.push(std::mem::take(&mut cur));
                }
                any = false;
            }
            None => cur.push(c),
        }
    }
    if any || !cur.is_empty() {
        out.push(cur);
    }
    out
}

#[cfg(test)]
mod tests {
    #[test]
    fn windows_shells_have_a_name() {
        for (t, name) in [
            (r"C:\WINDOWS\System32\WindowsPowerShell\v1.0\powershell.exe", "Windows PowerShell"),
            (r"C:\Program Files\PowerShell\7\pwsh.exe", "PowerShell 7"),
            (r"C:\Program Files\WindowsApps\Microsoft.PowerShell_7.5.4.0_x64__8wekyb3d8bbwe\pwsh.exe", "PowerShell 7"),
            (r"C:\Program Files\PowerShell\7-preview\pwsh.exe", "PowerShell Preview"),
            (r"C:\Program Files\WindowsApps\Microsoft.PowerShellPreview_7.6.0.4_x64__8wekyb3d8bbwe\pwsh.exe", "PowerShell Preview"),
            (r"D:\strumenti\pwsh.exe", "PowerShell"),
            (r"Amministratore: C:\Windows\System32\cmd.exe - ping 10.0.0.1", "Amministratore: cmd - ping 10.0.0.1"),
            // Tutto il resto è di chi l'ha scritto.
            (r"C:\Users\papera", r"C:\Users\papera"),
            ("root@web-01: ~", "root@web-01: ~"),
            (r"vim C:\a.exe.txt", r"vim C:\a.exe.txt"),
            ("però: è.exe", "però: è.exe"),
        ] {
            assert_eq!(super::plain_title(t), name);
        }
    }

    #[test]
    fn split_quotes() {
        assert_eq!(super::split(r#""C:\Program Files\x.exe" -a 'b c' """#), [r"C:\Program Files\x.exe", "-a", "b c", ""]);
        assert!(super::split("  ").is_empty());
    }
}
