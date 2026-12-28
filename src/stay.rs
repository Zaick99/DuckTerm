//! La cassaforte che resta aperta da un avvio all'altro, se lo si chiede.
//!
//! La chiave non finisce mai in chiaro sul disco: la custodisce il sistema, per chi ha aperto la
//! sessione. Fino al riavvio sta dove il sistema la butta da solo:
//!
//! * Windows  cifrata con DPAPI; fino al riavvio in una chiave volatile del registro, che sparisce
//!   uscendo anche con l'avvio rapido, e per sempre in `open.duck`;
//! * macOS    nel portachiavi; fino al riavvio insieme al nome dell'avvio in cui è stata messa;
//! * Linux    fino al riavvio in `XDG_RUNTIME_DIR`, che sta in memoria; per sempre nel portachiavi
//!   del desktop, se c'è `secret-tool`.
//!
//! Chi usa lo stesso account sullo stesso computer può riaverla: è ciò che si chiede scegliendolo.

use std::path::Path;

use serde::{Deserialize, Serialize};
use zeroize::Zeroizing;

/// Quando la cassaforte richiede la password.
#[derive(Clone, Copy, Default, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub enum Stay {
    /// A ogni avvio di DuckTerm.
    #[default]
    No,
    /// Dopo un riavvio del computer.
    Boot,
    /// Mai, finché non la si chiude.
    Always,
}

type Secret = Zeroizing<Vec<u8>>;

/// Se questo computer sa custodire la chiave così a lungo.
pub fn can(how: Stay) -> bool {
    how == Stay::No || (!cfg!(test) && system::can(how == Stay::Always))
}

fn keep(dir: &Path, secret: &[u8], how: Stay) -> bool {
    forget(dir);
    how != Stay::No && can(how) && system::keep(dir, &name(dir), secret, how == Stay::Always)
}

pub fn take(dir: &Path, how: Stay) -> Option<Secret> {
    (how != Stay::No && can(how)).then(|| system::take(dir, &name(dir), how == Stay::Always))?
}

type Job = Box<dyn FnOnce() + Send>;

/// Un lavoro alla volta e nell'ordine in cui lo si chiede: chi chiude subito dopo aver aperto non
/// deve ritrovarsi la chiave ancora custodita. Il portachiavi può chiedere il suo permesso, e la
/// finestra non lo aspetta.
fn later(job: Job) {
    static LINE: std::sync::OnceLock<std::sync::mpsc::Sender<Job>> = std::sync::OnceLock::new();
    let _ = LINE
        .get_or_init(|| {
            let (tx, rx) = std::sync::mpsc::channel::<Job>();
            std::thread::spawn(move || rx.into_iter().for_each(|j| j()));
            tx
        })
        .send(job);
}

/// Custodisce la chiave, o la toglie se non c'è o non si deve.
pub fn set(dir: &'static Path, key: Option<&[u8]>, how: Stay) {
    let key = key.map(|k| Zeroizing::new(k.to_vec()));
    later(Box::new(move || match key {
        Some(k) if how != Stay::No => drop(keep(dir, &k, how)),
        _ => forget(dir),
    }));
}

/// Prima di uscire: ciò che è stato chiesto si finisce, senza aspettare per sempre.
pub fn done() {
    let (tx, rx) = std::sync::mpsc::channel();
    later(Box::new(move || {
        let _ = tx.send(());
    }));
    let _ = rx.recv_timeout(std::time::Duration::from_secs(3));
}

fn forget(dir: &Path) {
    if !cfg!(test) {
        system::forget(dir, &name(dir));
    }
}

/// Cassaforti in cartelle diverse non si scambiano la chiave.
fn name(dir: &Path) -> String {
    use sha2::{Digest, Sha512};
    let full = std::fs::canonicalize(dir).unwrap_or_else(|_| dir.into());
    Sha512::digest(full.as_os_str().as_encoded_bytes()).iter().take(12).map(|b| format!("{b:02x}")).collect()
}

#[cfg(any(target_os = "macos", all(target_os = "linux", not(target_os = "android")), test))]
fn hex(b: &[u8]) -> Zeroizing<String> {
    let mut s = Zeroizing::new(String::with_capacity(b.len() * 2));
    for x in b {
        for d in [x >> 4, x & 15] {
            s.push(char::from_digit(d.into(), 16).expect("mezzo byte"));
        }
    }
    s
}

#[cfg(any(target_os = "macos", all(target_os = "linux", not(target_os = "android")), test))]
fn unhex(s: &str) -> Option<Secret> {
    let d: Zeroizing<Vec<u8>> = Zeroizing::new(s.trim().chars().map(|c| c.to_digit(16).map(|d| d as u8)).collect::<Option<_>>()?);
    (d.len() % 2 == 0 && !d.is_empty()).then(|| Zeroizing::new(d.chunks(2).map(|p| p[0] << 4 | p[1]).collect()))
}

/// Un programma del sistema, a cui i segreti passano solo da stdin: gli argomenti li vedono tutti.
#[cfg(any(target_os = "macos", all(target_os = "linux", not(target_os = "android"))))]
fn run(program: &str, args: &[&str], text: &str) -> Option<Zeroizing<String>> {
    use std::io::Write;
    use std::process::{Command, Stdio};
    let mut c = Command::new(program).args(args).stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::null()).spawn().ok()?;
    let _ = c.stdin.take()?.write_all(text.as_bytes());
    let out = c.wait_with_output().ok()?;
    let said = Zeroizing::new(out.stdout);
    out.status.success().then(|| Some(Zeroizing::new(std::str::from_utf8(&said).ok()?.to_string())))?
}

#[cfg(target_os = "linux")]
mod system {
    use super::*;
    use std::os::unix::fs::MetadataExt;
    use std::path::PathBuf;

    const TOOL: &str = "secret-tool";

    /// La cartella in memoria della sessione, purché sia davvero solo di chi usa DuckTerm.
    fn volatile(name: &str) -> Option<PathBuf> {
        let d = PathBuf::from(std::env::var_os("XDG_RUNTIME_DIR")?);
        let m = std::fs::metadata(&d).ok()?;
        // SAFETY: geteuid non ha condizioni e non fallisce.
        (m.is_dir() && m.uid() == unsafe { libc::geteuid() } && m.mode() & 0o077 == 0).then(|| d.join("duckterm").join(name))
    }

    pub fn can(always: bool) -> bool {
        if always {
            // Chiesto a ogni fotogramma delle impostazioni.
            static HAS: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
            return *HAS.get_or_init(|| std::env::split_paths(&std::env::var_os("PATH").unwrap_or_default()).any(|d| d.join(TOOL).is_file()));
        }
        volatile("").is_some()
    }

    pub fn keep(_: &Path, name: &str, secret: &[u8], always: bool) -> bool {
        if always {
            return run(TOOL, &["store", "--label=DuckTerm", "application", "duckterm", "vault", name], &hex(secret)).is_some();
        }
        volatile(name).is_some_and(|f| crate::vault::write_atomic(&f, secret).is_ok())
    }

    pub fn take(_: &Path, name: &str, always: bool) -> Option<Secret> {
        if always {
            return unhex(&run(TOOL, &["lookup", "application", "duckterm", "vault", name], "")?);
        }
        std::fs::read(volatile(name)?).ok().map(Zeroizing::new)
    }

    pub fn forget(_: &Path, name: &str) {
        if let Some(f) = volatile(name) {
            let _ = std::fs::remove_file(f);
        }
        if can(true) {
            run(TOOL, &["clear", "application", "duckterm", "vault", name], "");
        }
    }
}

#[cfg(target_os = "macos")]
mod system {
    use super::*;

    const TOOL: &str = "/usr/bin/security";
    const SERVICE: &str = "DuckTerm";

    pub fn can(_: bool) -> bool {
        true
    }

    /// Il nome di questo avvio: cambia solo riavviando, anche se l'orologio si sposta.
    fn boot() -> Option<String> {
        Some(run("/usr/sbin/sysctl", &["-n", "kern.bootsessionuuid"], "")?.trim().replace('-', "").to_lowercase()).filter(|s| !s.is_empty())
    }

    pub fn keep(dir: &Path, name: &str, secret: &[u8], always: bool) -> bool {
        let Some(when) = (if always { Some("0".into()) } else { boot() }) else { return false };
        // `-i` legge i comandi da stdin: così la chiave non passa dagli argomenti.
        let line = Zeroizing::new(format!("add-generic-password -U -s {SERVICE} -a {name} -w {when}:{}\n", *hex(secret)));
        run(TOOL, &["-i"], &line);
        take(dir, name, always).is_some_and(|s| *s == secret)
    }

    pub fn take(_: &Path, name: &str, always: bool) -> Option<Secret> {
        let said = run(TOOL, &["find-generic-password", "-s", SERVICE, "-a", name, "-w"], "")?;
        let (when, key) = said.trim().split_once(':')?;
        if !always && boot()? != when {
            return None;
        }
        unhex(key)
    }

    pub fn forget(_: &Path, name: &str) {
        run(TOOL, &["delete-generic-password", "-s", SERVICE, "-a", name], "");
    }
}

#[cfg(windows)]
mod system {
    use super::*;
    use windows::Win32::Foundation::{HLOCAL, LocalFree};
    use windows::Win32::Security::Cryptography::{CRYPT_INTEGER_BLOB, CRYPTPROTECT_UI_FORBIDDEN, CryptProtectData, CryptUnprotectData};
    use windows::Win32::System::Registry::{
        HKEY, HKEY_CURRENT_USER, KEY_WRITE, REG_BINARY, REG_OPTION_VOLATILE, RRF_RT_REG_BINARY, RegCloseKey, RegCreateKeyExW, RegDeleteTreeW, RegGetValueW, RegSetValueExW,
    };
    use windows::core::{HSTRING, PCWSTR, w};

    pub fn can(_: bool) -> bool {
        true
    }

    fn blob(b: &[u8]) -> CRYPT_INTEGER_BLOB {
        CRYPT_INTEGER_BLOB { cbData: b.len() as u32, pbData: b.as_ptr().cast_mut() }
    }

    /// Chiude o apre con la chiave dell'account.
    fn dpapi(b: &[u8], close: bool) -> Option<Secret> {
        let (from, salt) = (blob(b), blob(b"DuckTerm vault"));
        let mut out = CRYPT_INTEGER_BLOB::default();
        // SAFETY: i tre blob vivono per tutta la chiamata, e ciò che torna è lungo `cbData`; lo si copia,
        // lo si azzera e lo si restituisce al sistema.
        unsafe {
            if close {
                CryptProtectData(&from, PCWSTR::null(), Some(&salt), None, None, CRYPTPROTECT_UI_FORBIDDEN, &mut out).ok()?;
            } else {
                CryptUnprotectData(&from, None, Some(&salt), None, None, CRYPTPROTECT_UI_FORBIDDEN, &mut out).ok()?;
            }
            let got = std::slice::from_raw_parts_mut(out.pbData, out.cbData as usize);
            let all = Zeroizing::new(got.to_vec());
            zeroize::Zeroize::zeroize(got);
            LocalFree(Some(HLOCAL(out.pbData.cast())));
            Some(all)
        }
    }

    fn key(name: &str) -> HSTRING {
        HSTRING::from(format!("Software\\DuckTerm-open-{name}"))
    }

    pub fn keep(dir: &Path, name: &str, secret: &[u8], always: bool) -> bool {
        let Some(shut) = dpapi(secret, true) else { return false };
        if always {
            return crate::vault::write_atomic(&dir.join("open.duck"), &shut).is_ok();
        }
        let mut k = HKEY::default();
        // SAFETY: `k` è valida solo se la prima chiamata riesce, e si chiude una volta sola.
        unsafe {
            if RegCreateKeyExW(HKEY_CURRENT_USER, &key(name), None, PCWSTR::null(), REG_OPTION_VOLATILE, KEY_WRITE, None, &mut k, None).is_err() {
                return false;
            }
            let done = RegSetValueExW(k, w!("key"), None, REG_BINARY, Some(&shut)).is_ok();
            let _ = RegCloseKey(k);
            done
        }
    }

    pub fn take(dir: &Path, name: &str, always: bool) -> Option<Secret> {
        if always {
            return dpapi(&std::fs::read(dir.join("open.duck")).ok()?, false);
        }
        let mut raw = [0u8; 2048];
        let mut n = raw.len() as u32;
        // SAFETY: `n` dice quanto è grande `raw`, e torna quanto ne è stato scritto.
        unsafe { RegGetValueW(HKEY_CURRENT_USER, &key(name), w!("key"), RRF_RT_REG_BINARY, None, Some(raw.as_mut_ptr().cast()), Some(&mut n)) }.ok().ok()?;
        dpapi(raw.get(..n as usize)?, false)
    }

    pub fn forget(dir: &Path, name: &str) {
        let _ = std::fs::remove_file(dir.join("open.duck"));
        // SAFETY: il nome è una stringa valida per tutta la chiamata.
        let _ = unsafe { RegDeleteTreeW(HKEY_CURRENT_USER, &key(name)) };
    }
}

#[cfg(not(any(target_os = "linux", target_os = "macos", windows)))]
mod system {
    use super::*;

    pub fn can(_: bool) -> bool {
        false
    }
    pub fn keep(_: &Path, _: &str, _: &[u8], _: bool) -> bool {
        false
    }
    pub fn take(_: &Path, _: &str, _: bool) -> Option<Secret> {
        None
    }
    pub fn forget(_: &Path, _: &str) {}
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hex_and_back() {
        assert_eq!(*hex(&[0, 0x1f, 0xff]), "001fff");
        assert_eq!(unhex("001fff\n").unwrap()[..], [0, 0x1f, 0xff]);
        assert!(unhex("0").is_none() && unhex("").is_none() && unhex("xx").is_none());
    }
}
