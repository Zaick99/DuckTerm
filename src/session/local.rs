//! La shell del computer: pty su Unix e Android, ConPTY su Windows.

use crate::tf;
use crate::lang::tr;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Mutex;
use std::time::{Duration, Instant};
use crate::term::lock;
use crate::model::Startup;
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
    let startup = (p.startup.enabled && p.problem().is_none())
        .then(|| Arc::new(Pending::default()));
    match spawn(p, screen.clone(), shared.size(), Proxy(shared.clone()), startup.as_ref().map(Arc::downgrade)) {
        Ok(tx) => {
            let tx = Arc::new(tx);
            let sender = tx.clone();
            let cancel = startup.as_ref().map(Arc::downgrade);
            let terminal = Arc::downgrade(&shared);
            shared.set_writer(move |c| {
                if let Some(s) = cancel.as_ref().and_then(|w| w.upgrade())
                    && (matches!(c, Cmd::Close) || terminal.upgrade().is_none_or(|t| t.typed() != 0 || t.exit.active()))
                {
                    *lock(&s.cancelled) = true;
                }
                let _ = tx.send(match c {
                    Cmd::Input(b) => Msg::Input(b.into()),
                    Cmd::Resize(s) => Msg::Resize(s),
                    Cmd::Close => Msg::Shutdown,
                });
            });
            shared.opened();
            if let Some(pending) = startup && let Some(claim) = shared.claim() {
                let script = p.startup.clone();
                super::runtime().spawn(async move {
                    let _claim = claim;
                    pending.run(script, screen, shared, sender).await;
                });
            }
        }
        Err(e) => {
            sink.note(&e);
            shared.set_status(Status::Closed(Some(e)));
        }
    }
}

/// Se in primo piano c'è la shell stessa, e non un programma avviato da lei. `None` dove il sistema non lo dice.
pub(crate) fn in_front(shared: &Shared) -> Option<bool> {
    let pid = (*lock(&shared.pid))?;
    front(pid).map(|f| f == i64::from(pid))
}

#[cfg(any(target_os = "linux", target_os = "android"))]
fn front(pid: u32) -> Option<i64> {
    let stat = std::fs::read_to_string(format!("/proc/{pid}/stat")).ok()?;
    stat.rsplit_once(") ")?.1.split_whitespace().nth(5)?.parse().ok()
}

#[cfg(target_os = "macos")]
fn front(pid: u32) -> Option<i64> {
    // SAFETY: tutti zeri è un valore valido, e il sistema scrive al più la misura che gli si passa.
    unsafe {
        let mut info: libc::proc_bsdinfo = std::mem::zeroed();
        let size = size_of::<libc::proc_bsdinfo>() as libc::c_int;
        let got = libc::proc_pidinfo(pid as libc::c_int, libc::PROC_PIDTBSDINFO, 0, (&raw mut info).cast(), size);
        (got == size).then(|| i64::from(info.e_tpgid))
    }
}

#[cfg(not(any(target_os = "linux", target_os = "android", target_os = "macos")))]
fn front(_: u32) -> Option<i64> {
    None
}

/// La shell aspetta un comando, qualunque sia la fine del suo prompt: zsh, fish e bash accendono l'incolla
/// protetto solo mentre si scrive la riga. Una riga che finisce con `>` può essere la richiesta di
/// completare un comando lasciato a metà: quella la giudica solo chi conosce il prompt.
pub(crate) fn editing(shared: &Shared, bracketed: bool, prompt: &str) -> bool {
    bracketed && !prompt.trim_end().ends_with('>') && in_front(shared) == Some(true)
}

// Niente script su editor, agenti o comandi non interattivi, nemmeno se stampano un prompt.
pub(crate) fn interactive(command: &str) -> bool {
    let args = split(command);
    let Some(program) = args.first() else { return true };
    let file = std::path::Path::new(program).file_name().and_then(|n| n.to_str()).unwrap_or_default().to_ascii_lowercase();
    let shell = file.strip_suffix(".exe").unwrap_or(&file);
    matches!(shell, "bash" | "sh" | "dash" | "zsh" | "fish" | "ksh" | "nu" | "cmd" | "powershell" | "pwsh" | "wsl")
        && args[1..].iter().all(|arg| matches!(arg.as_str(), "-i" | "-l" | "-il" | "-li" | "--login" | "--norc" | "--noprofile" | "-NoLogo" | "-NoProfile"))
}

#[derive(Default)]
struct Pending {
    revision: AtomicU64,
    cancelled: Mutex<bool>,
}

impl Pending {
    async fn run(&self, script: Startup, screen: Screen, shared: Arc<Shared>, tx: Arc<alacritty_terminal::event_loop::EventLoopSender>) {
        use alacritty_terminal::term::TermMode;
        let born = Instant::now();
        let delay = Duration::from_millis(u64::from(script.delay_ms));
        let suffix = script.prompt.trim_end();
        let mut seen = 0;
        let mut lines = script.lines.lines().filter(|l| !l.trim().is_empty());
        let mut automatic = None;
        // Anche dopo l'ultima riga la sessione resta occupata fino al prossimo prompt.
        loop {
            let next = lines.next();
            let start = Instant::now();
            let mut last = start;
            let mut rev = seen;
            loop {
                tokio::time::sleep(Duration::from_millis(50)).await;
                if *lock(&self.cancelled) || shared.status() != Status::Open { return; }
                if next.is_some() && start.elapsed() > Duration::from_secs(30) + delay.saturating_sub(start.duration_since(born)) {
                    // Rinunciare in silenzio sembrerebbe un comando perso.
                    if shared.typed() == 0 && !screen.lock().mode().contains(TermMode::ALT_SCREEN) {
                        shared.sign(&screen, tr("Script all’avvio fermo: prompt non riconosciuto"));
                    }
                    return;
                }
                let current = self.revision.load(Ordering::Acquire);
                if current != rev {
                    rev = current;
                    last = Instant::now();
                }
                if seen == rev || born.elapsed() < delay || last.elapsed() < Duration::from_millis(250) { continue; }
                let t = screen.lock();
                if t.mode().contains(TermMode::ALT_SCREEN) { return; }
                let prompt = crate::capture::cursor_line(&t);
                let prompt = prompt.trim_end();
                let ready = if suffix.is_empty() {
                    editing(&shared, t.mode().contains(TermMode::BRACKETED_PASTE), prompt)
                        || prompt != ">" && crate::capture::is_prompt(prompt)
                            && automatic.is_none_or(|end| prompt.ends_with(end))
                } else {
                    prompt.ends_with(suffix)
                };
                if !ready { continue; }
                let Some(line) = next else { return };
                automatic = prompt.chars().next_back();
                let cancelled = lock(&self.cancelled);
                if *cancelled || shared.typed() != 0 { return; }
                if self.revision.load(Ordering::Acquire) != rev { continue; }
                if tx.send(Msg::Input(format!("{line}\r").into_bytes().into())).is_err() { return; }
                seen = rev;
                break;
            }
        }
    }
}

fn spawn(
    p: &Profile,
    screen: Screen,
    size: WindowSize,
    proxy: Proxy,
    startup: Option<std::sync::Weak<Pending>>,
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
    let first = if interactive(&p.command) { crate::term::FirstRow::Start } else { crate::term::FirstRow::Done };
    let pty = Tap { pty, shared: proxy.0.clone(), guard: Guard::default(), startup, first };
    let l = EventLoop::new(screen, proxy, pty, true, false).map_err(|e| e.to_string())?;
    let tx = l.channel();
    l.spawn();
    Ok(tx)
}

/// La pty, che lascia vedere ciò che legge a chi sta catturando un comando.
struct Tap {
    first: crate::term::FirstRow,
    startup: Option<std::sync::Weak<Pending>>,
    pty: Pty,
    shared: Arc<Shared>,
    guard: Guard,
}

impl Read for Tap {
    fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
        loop {
            let got = self.pty.reader().read(buf)?;
            let n = self.guard.pass(&mut buf[..got]);
            if self.first != crate::term::FirstRow::Done && self.shared.typed() != 0 {
                self.first = crate::term::FirstRow::Done;
            }
            let n = self.first.pass(&mut buf[..n]);
            // Zero vorrebbe dire che la shell è finita.
            if n > 0 || got == 0 {
                if let Some(w) = &self.startup {
                    if let Some(pending) = w.upgrade() {
                        pending.revision.fetch_add(1, Ordering::Release);
                    } else {
                        self.startup = None;
                    }
                }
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
        names.iter().filter_map(|(n, args)| find(n).map(|f| (called(n, &f), format!("\"{}\"{args}", f.display())))).collect()
    })
}

/// Il nome con cui si mostra una shell: di PowerShell anche la versione, perché spesso ce n'è più d'una.
fn called(name: &str, _file: &std::path::Path) -> String {
    #[cfg(windows)]
    if matches!(name, "powershell" | "pwsh") {
        let real = version::target(_file).unwrap_or_else(|| _file.into());
        let title = plain_title(&real.to_string_lossy()).into_owned();
        let v = if name == "pwsh" { stored(&real.to_string_lossy()).or_else(|| version::of(&real)) } else { version::windows() };
        return with_version(&title, v.as_deref());
    }
    name.into()
}

/// `PowerShell 7` e `7.5.4` fanno `PowerShell 7.5.4`; `Preview` resta in fondo.
#[cfg(any(windows, test))]
fn with_version(title: &str, v: Option<&str>) -> String {
    let Some(v) = v else { return title.into() };
    match title.strip_suffix(" Preview") {
        Some(t) => format!("{t} {v} Preview"),
        None => format!("{} {v}", title.strip_suffix(" 7").unwrap_or(title)),
    }
}

/// La versione nel nome della cartella di un programma dello Store.
#[cfg(any(windows, test))]
fn stored(path: &str) -> Option<String> {
    let v = path.split_once("Microsoft.PowerShell")?.1.split('_').nth(1)?;
    let n: Vec<&str> = v.split('.').take(3).collect();
    (n.len() == 3 && n.iter().all(|x| x.parse::<u32>().is_ok())).then(|| n.join("."))
}

/// Dove porta un collegamento dello Store: nei suoi dati, dopo 12 byte, ci sono pacchetto, voce e programma.
#[cfg(any(windows, test))]
fn alias(raw: &[u8]) -> Option<String> {
    if raw.get(..4)? != 0x8000_001Bu32.to_le_bytes() {
        return None;
    }
    let wide: Vec<u16> = raw.get(12..)?.chunks_exact(2).map(|b| u16::from_le_bytes([b[0], b[1]])).collect();
    wide.split(|c| *c == 0).nth(2).map(String::from_utf16_lossy).filter(|s| !s.is_empty())
}

#[cfg(windows)]
mod version {
    use std::os::windows::{fs::OpenOptionsExt, io::AsRawHandle};
    use std::path::{Path, PathBuf};
    use windows::Win32::Foundation::HANDLE;
    use windows::Win32::Storage::FileSystem::{FILE_FLAG_BACKUP_SEMANTICS, FILE_FLAG_OPEN_REPARSE_POINT, GetFileVersionInfoSizeW, GetFileVersionInfoW, VS_FIXEDFILEINFO, VerQueryValueW};
    use windows::Win32::System::IO::DeviceIoControl;
    use windows::Win32::System::Ioctl::FSCTL_GET_REPARSE_POINT;
    use windows::Win32::System::Registry::{HKEY_LOCAL_MACHINE, RRF_RT_REG_SZ, RegGetValueW};
    use windows::core::{HSTRING, w};

    pub fn target(file: &Path) -> Option<PathBuf> {
        let f = std::fs::OpenOptions::new().access_mode(0).custom_flags(FILE_FLAG_OPEN_REPARSE_POINT.0 | FILE_FLAG_BACKUP_SEMANTICS.0).open(file).ok()?;
        let (mut raw, mut n) = (vec![0u8; 16 * 1024], 0u32);
        // SAFETY: il file resta aperto e `raw` è lungo quanto dichiarato per tutta la chiamata.
        unsafe { DeviceIoControl(HANDLE(f.as_raw_handle()), FSCTL_GET_REPARSE_POINT, None, 0, Some(raw.as_mut_ptr().cast()), raw.len() as u32, Some(&mut n), None) }.ok()?;
        super::alias(raw.get(..n as usize)?).map(PathBuf::from)
    }

    /// La versione scritta nel programma.
    pub fn of(file: &Path) -> Option<String> {
        let name = HSTRING::from(file);
        // SAFETY: `raw` è lungo quanto chiesto dal sistema, e `info` punta dentro `raw` finché serve.
        unsafe {
            let n = GetFileVersionInfoSizeW(&name, None);
            if n == 0 {
                return None;
            }
            let mut raw = vec![0u8; n as usize];
            GetFileVersionInfoW(&name, None, n, raw.as_mut_ptr().cast()).ok()?;
            let (mut at, mut len) = (std::ptr::null_mut(), 0u32);
            if !VerQueryValueW(raw.as_ptr().cast(), w!("\\"), &mut at, &mut len).as_bool() || (len as usize) < size_of::<VS_FIXEDFILEINFO>() {
                return None;
            }
            let i = at.cast::<VS_FIXEDFILEINFO>().read_unaligned();
            Some(format!("{}.{}.{}", i.dwFileVersionMS >> 16, i.dwFileVersionMS & 0xffff, i.dwFileVersionLS >> 16))
        }
    }

    /// Quella di Windows PowerShell: il suo programma porta la versione di Windows, non la propria.
    pub fn windows() -> Option<String> {
        let mut raw = [0u16; 64];
        let mut n = size_of_val(&raw) as u32;
        // SAFETY: `n` dice quanti byte ha `raw`, e torna quanti ne sono stati scritti.
        unsafe { RegGetValueW(HKEY_LOCAL_MACHINE, w!("SOFTWARE\\Microsoft\\PowerShell\\3\\PowerShellEngine"), w!("PowerShellVersion"), RRF_RT_REG_SZ, None, Some(raw.as_mut_ptr().cast()), Some(&mut n)) }.ok().ok()?;
        let s = String::from_utf16_lossy(&raw);
        let v: Vec<&str> = s.trim_end_matches('\0').split('.').take(2).collect();
        (v.len() == 2).then(|| v.join("."))
    }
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
    fn powershell_says_its_version() {
        use super::*;
        let store = r"C:\Program Files\WindowsApps\Microsoft.PowerShell_7.5.4.0_x64__8wekyb3d8bbwe\pwsh.exe";
        assert_eq!(stored(store).as_deref(), Some("7.5.4"));
        assert_eq!(stored(r"C:\Program Files\WindowsApps\Microsoft.PowerShellPreview_7.6.0.4_x64__8wekyb3d8bbwe\pwsh.exe").as_deref(), Some("7.6.0"));
        assert_eq!(stored(r"C:\Program Files\PowerShell\7\pwsh.exe"), None);
        for (title, v, name) in [
            ("PowerShell 7", Some("7.5.4"), "PowerShell 7.5.4"),
            ("PowerShell Preview", Some("7.6.0"), "PowerShell 7.6.0 Preview"),
            ("PowerShell", Some("7.4.1"), "PowerShell 7.4.1"),
            ("Windows PowerShell", Some("5.1"), "Windows PowerShell 5.1"),
            ("PowerShell 7", None, "PowerShell 7"),
        ] {
            assert_eq!(with_version(title, v), name);
        }
        let mut raw = [0x8000_001Bu32.to_le_bytes(), [0; 4], 3u32.to_le_bytes()].concat();
        raw.extend(format!("pacchetto\0voce\0{store}\00\0").encode_utf16().flat_map(u16::to_le_bytes));
        assert_eq!(alias(&raw).as_deref(), Some(store));
        assert_eq!(alias(&raw[4..]), None);
    }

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
