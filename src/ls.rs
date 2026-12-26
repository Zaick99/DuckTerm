//! L'elenco dei file con le icone: `DuckTerm --ls`, chiamato dalle shell locali al posto di `ls`
//! quando si scrive a schermo. Tutto il resto lo fa il vero `ls`.

use std::io::Write;
use std::path::Path;

use unicode_width::UnicodeWidthStr;

struct Entry {
    name: String,
    icon: char,
    colour: &'static str,
}

const DIR: char = '\u{f07c}';
const LINK: char = '\u{f0c1}';
const EXE: char = '\u{f489}';
const FILE: char = '\u{f016}';
const CONFIG: char = '\u{f013}';

fn icon(name: &str) -> char {
    let low = name.to_lowercase();
    match low.as_str() {
        "dockerfile" | "containerfile" | "compose.yml" | "docker-compose.yml" => return '\u{e7b0}',
        "makefile" | "justfile" => return CONFIG,
        "license" | "copying" => return '\u{f0e3}',
        "id_rsa" | "id_ed25519" | "id_ecdsa" | "authorized_keys" | "known_hosts" => return '\u{f084}',
        _ if low.starts_with(".git") => return '\u{e702}',
        _ => {}
    }
    match low.rsplit_once('.').map_or("", |x| x.1) {
        "toml" => '\u{e6b2}',
        "list" => '\u{f03a}',
        "rs" => '\u{e7a8}',
        "py" => '\u{e73c}',
        "js" | "mjs" | "cjs" => '\u{e74e}',
        "ts" | "tsx" => '\u{e628}',
        "go" => '\u{e627}',
        "c" | "h" => '\u{e61e}',
        "cpp" | "cc" | "hpp" => '\u{e61d}',
        "java" | "jar" => '\u{e738}',
        "php" => '\u{e73d}',
        "rb" => '\u{e739}',
        "lua" => '\u{e620}',
        "json" => '\u{e60b}',
        "md" => '\u{e73e}',
        "html" | "htm" => '\u{e736}',
        "css" => '\u{e749}',
        "sh" | "bash" | "zsh" | "fish" | "ps1" | "bat" | "cmd" | "exe" => EXE,
        "conf" | "cfg" | "ini" | "yml" | "yaml" | "env" | "service" | "desktop" | "dirs" => CONFIG,
        "txt" | "log" | "csv" => '\u{f15c}',
        "png" | "jpg" | "jpeg" | "gif" | "webp" | "svg" | "ico" | "bmp" => '\u{f1c5}',
        "zip" | "gz" | "xz" | "bz2" | "zst" | "tar" | "tgz" | "7z" | "rar" | "deb" | "rpm" | "dmg" | "iso" => '\u{f1c6}',
        "mp3" | "flac" | "wav" | "ogg" | "m4a" => '\u{f1c7}',
        "mp4" | "mkv" | "avi" | "mov" | "webm" => '\u{f1c8}',
        "pdf" => '\u{f1c1}',
        "doc" | "docx" | "odt" => '\u{f1c2}',
        "xls" | "xlsx" | "ods" => '\u{f1c3}',
        "ppt" | "pptx" | "odp" => '\u{f1c4}',
        "db" | "sqlite" | "sql" => '\u{f1c0}',
        "pem" | "key" | "crt" | "pub" => '\u{f084}',
        "lock" => '\u{f023}',
        _ if low.ends_with("rc") => CONFIG,
        _ => FILE,
    }
}

/// Il nome come lo mostra `ls`: fra apici se la shell lo spezzerebbe, senza caratteri di controllo,
/// che nel nome di un file potrebbero comandare il terminale.
fn shown(name: &str) -> String {
    let clean: String = name.chars().map(|c| if c.is_control() { '?' } else { c }).collect();
    let plain = |c: char| c.is_alphanumeric() || "._-+,@%:/~".contains(c);
    if !clean.is_empty() && clean.chars().all(plain) {
        clean
    } else if clean.contains('\'') {
        format!("\"{clean}\"")
    } else {
        format!("'{clean}'")
    }
}

fn entry(name: String, path: &Path) -> Entry {
    let meta = std::fs::symlink_metadata(path);
    #[cfg(unix)]
    let runs = |m: &std::fs::Metadata| std::os::unix::fs::PermissionsExt::mode(&m.permissions()) & 0o111 != 0;
    #[cfg(not(unix))]
    let runs = |_: &std::fs::Metadata| false;
    let (icon, colour) = match &meta {
        Ok(m) if m.is_symlink() => (if path.is_dir() { DIR } else { LINK }, "36"),
        Ok(m) if m.is_dir() => (DIR, "1;34"),
        Ok(m) if m.is_file() && runs(m) => (Some(icon(&name)).filter(|c| *c != FILE).unwrap_or(EXE), "32"),
        _ => (icon(&name), ""),
    };
    Entry { name: shown(&name), icon, colour }
}

/// In colonne, dall'alto in basso, nel minor numero di righe che sta nella larghezza.
fn columns(list: &[Entry], cols: usize) -> String {
    let wide: Vec<usize> = list.iter().map(|e| e.name.width() + 2).collect();
    let fit = |rows: usize| -> Option<Vec<usize>> {
        let w: Vec<usize> = wide.chunks(rows).map(|c| c.iter().copied().max().unwrap_or(0)).collect();
        (w.iter().sum::<usize>() + 2 * (w.len() - 1) < cols.max(2)).then_some(w)
    };
    if list.is_empty() {
        return String::new();
    }
    let (rows, w) = (1..list.len()).find_map(|r| fit(r).map(|w| (r, w))).unwrap_or_else(|| (list.len(), vec![0]));
    let mut out = String::new();
    for r in 0..rows {
        for (c, w) in w.iter().enumerate() {
            let Some(e) = list.get(c * rows + r) else { break };
            if e.colour.is_empty() {
                out.push_str(&format!("{} {}", e.icon, e.name));
            } else {
                out.push_str(&format!("\x1b[{}m{} {}\x1b[0m", e.colour, e.icon, e.name));
            }
            if (c + 1) * rows + r < list.len() {
                out.push_str(&" ".repeat(w - wide[c * rows + r] + 2));
            }
        }
        out.push('\n');
    }
    out
}

fn width() -> usize {
    #[cfg(unix)]
    {
        // SAFETY: TIOCGWINSZ scrive soltanto nella struttura che gli si passa.
        let mut w: libc::winsize = unsafe { std::mem::zeroed() };
        if unsafe { libc::ioctl(1, libc::TIOCGWINSZ, &mut w) } == 0 && w.ws_col > 0 {
            return w.ws_col.into();
        }
    }
    80
}

/// L'errore del sistema, senza il numero che Rust ci mette in coda.
fn why(e: &std::io::Error) -> String {
    let s = e.to_string();
    s.split(" (os error").next().unwrap_or_default().into()
}

/// Restituisce il codice d'uscita, gli stessi di `ls`.
pub fn run(args: &[String]) -> i32 {
    let (mut hidden, mut dots, mut single, mut end) = (false, false, false, false);
    let mut paths = vec![];
    for a in args {
        match a.as_str() {
            "--" if !end => end = true,
            "-a" if !end => (hidden, dots) = (true, true),
            "-A" if !end => hidden = true,
            "-1" if !end => single = true,
            _ => paths.push(a.clone()),
        }
    }
    if paths.is_empty() {
        paths.push(".".into());
    }
    let cols = if single { 0 } else { width() };
    let (mut files, mut dirs, mut code) = (vec![], vec![], 0);
    for p in &paths {
        match std::fs::symlink_metadata(p) {
            Ok(_) if Path::new(p).is_dir() => dirs.push(p),
            Ok(_) => files.push(entry(p.clone(), Path::new(p))),
            Err(e) => {
                eprintln!("ls: {}: {}", shown(p), why(&e));
                code = 2;
            }
        }
    }
    let mut out = columns(&files, cols);
    for (i, d) in dirs.iter().enumerate() {
        if paths.len() > 1 {
            out.push_str(&format!("{}{}:\n", if i > 0 || !files.is_empty() { "\n" } else { "" }, shown(d)));
        }
        let root = Path::new(d.as_str());
        match std::fs::read_dir(root) {
            Ok(r) => {
                let mut names: Vec<String> = r.flatten().map(|e| e.file_name().to_string_lossy().into_owned()).filter(|n| hidden || !n.starts_with('.')).collect();
                names.sort_by_cached_key(|n| (n.trim_start_matches('.').to_lowercase(), n.clone()));
                if dots {
                    names.splice(0..0, [".".to_string(), "..".into()]);
                }
                let list: Vec<Entry> = names.into_iter().map(|n| { let p = root.join(&n); entry(n, &p) }).collect();
                out.push_str(&columns(&list, cols));
            }
            Err(e) => {
                eprintln!("ls: {}: {}", shown(d), why(&e));
                code = 2;
            }
        }
    }
    let _ = std::io::stdout().write_all(out.as_bytes());
    code
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn columns_go_down_first() {
        let list: Vec<Entry> = ["aa", "b", "c", "d", "e"].iter().map(|n| Entry { name: n.to_string(), icon: '*', colour: "" }).collect();
        assert_eq!(columns(&list, 12), "* aa  * d\n* b   * e\n* c\n");
        assert_eq!(columns(&list, 0).lines().count(), 5);
        assert_eq!(columns(&list, 80).lines().count(), 1);
        assert_eq!(columns(&[], 80), "");
    }

    #[test]
    fn names_cannot_drive_the_terminal() {
        assert_eq!(shown("a\x1b]0;x\x07b"), "'a?]0;x?b'");
        assert_eq!(shown("Bitwarden CLI"), "'Bitwarden CLI'");
        assert_eq!(shown("città.txt"), "città.txt");
    }
}
