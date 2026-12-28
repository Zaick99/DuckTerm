//! Il cestino di questo computer. Dove non c'è, niente si elimina di nascosto: si torna un errore.

use std::path::Path;

#[cfg(not(handheld))]
use crate::lang::tr;

#[cfg(windows)]
pub fn put(p: &Path) -> Result<(), String> {
    use std::os::windows::ffi::OsStrExt;
    use windows::Win32::UI::Shell::{FO_DELETE, FOF_ALLOWUNDO, FOF_NOCONFIRMATION, FOF_NOERRORUI, FOF_SILENT, FOF_WANTNUKEWARNING, SHFILEOPSTRUCTW, SHFileOperationW};
    // L'elenco finisce con uno zero in più.
    let from: Vec<u16> = p.as_os_str().encode_wide().chain([0, 0]).collect();
    // Dove il cestino non c'è, come sui dischi di rete, Windows chiede prima di eliminare per sempre.
    let flags = FOF_ALLOWUNDO | FOF_NOCONFIRMATION | FOF_NOERRORUI | FOF_SILENT | FOF_WANTNUKEWARNING;
    let mut op = SHFILEOPSTRUCTW { wFunc: FO_DELETE, pFrom: windows::core::PCWSTR(from.as_ptr()), fFlags: flags.0 as u16, ..Default::default() };
    // SAFETY: `from` vive per tutta la chiamata, e gli altri puntatori sono nulli.
    let r = unsafe { SHFileOperationW(&mut op) };
    if r == 0 && !op.fAnyOperationsAborted.as_bool() { Ok(()) } else { Err(tr("non si è potuto mettere nel cestino").into()) }
}

#[cfg(target_os = "macos")]
pub fn put(p: &Path) -> Result<(), String> {
    use objc2::runtime::AnyObject;
    use objc2::{class, msg_send};
    use std::os::unix::ffi::OsStrExt;
    let path = std::ffi::CString::new(p.as_os_str().as_bytes()).map_err(|e| e.to_string())?;
    let ok = objc2::rc::autoreleasepool(|_| {
        // SAFETY: i metodi e i tipi sono quelli di NSString, NSURL e NSFileManager; gli oggetti
        // vivono fino alla fine del pool, e i due puntatori nulli sono ammessi.
        unsafe {
            let s: *mut AnyObject = msg_send![class!(NSString), stringWithUTF8String: path.as_ptr()];
            if s.is_null() {
                return false;
            }
            let url: *mut AnyObject = msg_send![class!(NSURL), fileURLWithPath: s];
            let m: *mut AnyObject = msg_send![class!(NSFileManager), defaultManager];
            let none = std::ptr::null_mut::<*mut AnyObject>();
            msg_send![m, trashItemAtURL: url, resultingItemURL: none, error: none]
        }
    });
    if ok { Ok(()) } else { Err(tr("non si è potuto mettere nel cestino").into()) }
}

/// Come vuole freedesktop: il file in `files`, da dove viene in `info`.
#[cfg(target_os = "linux")]
pub fn put(p: &Path) -> Result<(), String> {
    use std::os::unix::fs::MetadataExt;
    let var = |k: &str| std::env::var_os(k).filter(|v| !v.is_empty()).map(std::path::PathBuf::from);
    let home = var("XDG_DATA_HOME").or_else(|| var("HOME").map(|h| h.join(".local/share"))).map(|d| d.join("Trash"));
    if home.is_some_and(|t| into(&t, p, p).is_ok()) {
        return Ok(());
    }
    // Un altro disco ha il suo, in cima.
    let no = || tr("non c'è un cestino su questo disco: Maiusc+Canc elimina per sempre").to_string();
    let dev = p.symlink_metadata().map_err(|e| e.to_string())?.dev();
    let top = p.ancestors().skip(1).take_while(|a| a.metadata().is_ok_and(|m| m.dev() == dev)).last().ok_or_else(no)?;
    // SAFETY: legge soltanto un numero.
    let me = unsafe { libc::geteuid() };
    let t = top.join(format!(".Trash-{me}"));
    // Una cartella preparata da un altro raccoglierebbe i nostri file.
    if t.symlink_metadata().is_ok_and(|m| !m.is_dir() || m.uid() != me) {
        return Err(no());
    }
    into(&t, p, p.strip_prefix(top).unwrap_or(p)).map_err(|_| no())
}

#[cfg(target_os = "linux")]
fn into(trash: &Path, p: &Path, from: &Path) -> std::io::Result<()> {
    use std::io::Write;
    use std::os::unix::ffi::OsStrExt;
    use std::os::unix::fs::DirBuilderExt;
    let (files, info) = (trash.join("files"), trash.join("info"));
    for d in [&files, &info] {
        std::fs::DirBuilder::new().recursive(true).mode(0o700).create(d)?;
    }
    let name = p.file_name().ok_or(std::io::ErrorKind::InvalidInput)?;
    let safe = |b: &u8| b.is_ascii_alphanumeric() || b"/-_.~".contains(b);
    let path: String = from.as_os_str().as_bytes().iter().map(|b| if safe(b) { char::from(*b).to_string() } else { format!("%{b:02X}") }).collect();
    let t = crate::clock::now();
    let l = crate::clock::local(t).ok_or(std::io::ErrorKind::InvalidData)?;
    let text = format!("[Trash Info]\nPath={path}\nDeletionDate={}T{:02}:{:02}:{:02}\n", crate::clock::date(t), l.hour, l.minute, t.rem_euclid(60));
    for n in 1..10_000 {
        let mut to = name.to_os_string();
        if n > 1 {
            to.push(format!(".{n}"));
        }
        let mut note = to.clone();
        note.push(".trashinfo");
        let note = info.join(note);
        // Il primo che crea il foglietto si prende il nome.
        let mut f = match std::fs::OpenOptions::new().write(true).create_new(true).open(&note) {
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => continue,
            f => f?,
        };
        let to = files.join(to);
        if to.symlink_metadata().is_ok() {
            let _ = std::fs::remove_file(&note);
            continue;
        }
        let r = f.write_all(text.as_bytes()).and_then(|_| std::fs::rename(p, &to));
        if r.is_err() {
            let _ = std::fs::remove_file(&note);
        }
        return r;
    }
    Err(std::io::ErrorKind::AlreadyExists.into())
}

#[cfg(handheld)]
pub fn put(_: &Path) -> Result<(), String> {
    Err(String::new())
}

#[cfg(all(test, target_os = "linux"))]
mod tests {
    use super::*;

    #[test]
    fn what_goes_in_the_bin_can_come_back() {
        let d = std::env::temp_dir().join(format!("duck-cestino-{}", std::process::id()));
        std::fs::create_dir_all(&d).unwrap();
        let (bin, f) = (d.join("Trash"), d.join("a è.txt"));
        for text in ["uno", "due"] {
            std::fs::write(&f, text).unwrap();
            into(&bin, &f, &f).unwrap();
            assert!(!f.exists());
        }
        assert_eq!(std::fs::read_to_string(bin.join("files/a è.txt")).unwrap(), "uno");
        assert_eq!(std::fs::read_to_string(bin.join("files/a è.txt.2")).unwrap(), "due");
        let note = std::fs::read_to_string(bin.join("info/a è.txt.trashinfo")).unwrap();
        assert!(note.contains("a%20%C3%A8.txt\nDeletionDate=20"), "{note}");
        // Se il file non si sposta non resta neanche il foglietto.
        assert!(into(&bin, &f, &f).is_err());
        assert_eq!(std::fs::read_dir(bin.join("info")).unwrap().count(), 2);
        std::fs::remove_dir_all(&d).unwrap();
    }
}
