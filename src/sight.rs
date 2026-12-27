//! I file che si vedono nel terminale: dal testo che `ls` ha stampato ai percorsi veri. Vale solo
//! ciò che esiste davvero nella cartella della shell o in quella elencata.

use std::path::PathBuf;
use std::sync::{Arc, OnceLock};

use crate::files::{Remote, join};
use crate::session::runtime;

/// Cosa c'è sotto al puntatore.
#[derive(Clone, Debug, Default)]
pub struct Sight {
    /// Le righe selezionate, oppure la sola riga premuta.
    pub lines: Vec<String>,
    /// La lettera premuta; `None` se si è preso ciò che era selezionato.
    pub at: Option<usize>,
    /// Le righe sopra, dalla più vicina.
    pub above: Vec<String>,
    /// Quelle sotto: un `cd` dato dopo l'elenco cambia ciò che vogliono dire i nomi.
    pub below: Vec<String>,
}

pub enum Place {
    Here(u32),
    There(Arc<Remote>),
}

/// I percorsi trovati, quando arrivano.
pub type Found = Arc<OnceLock<Vec<String>>>;

pub fn find(place: Place, s: Sight) -> Found {
    let found = Found::default();
    let out = found.clone();
    runtime().spawn(async move {
        let v = look(&place, &s).await.unwrap_or_default();
        let _ = out.set(v);
    });
    found
}

async fn look(place: &Place, s: &Sight) -> Option<Vec<String>> {
    let (cwd, home) = place.start().await?;
    let asked = listed(&s.above);
    // Se da allora la shell si è spostata, valgono solo le cartelle dette per intero.
    let moved = s.below.iter().filter_map(|l| command(l)).any(|w| w.iter().any(|x| ["cd", "pushd", "popd", "z", "j"].contains(&x.as_str())));
    let fixed = |d: &str| d.starts_with(['/', '~']) || (cfg!(windows) && d.contains(':'));
    let pick = |names: &[String]| -> Option<Vec<String>> {
        Some(match s.at {
            Some(at) => under(s.lines.first()?, at, names).into_iter().collect(),
            None => {
                let mut v: Vec<String> = s.lines.iter().flat_map(|l| all(l, names)).collect();
                v.sort();
                v.dedup();
                v
            }
        })
    };
    let mut folder = false;
    for d in asked.iter().filter(|d| !moved || fixed(d)) {
        let d = absolute(&cwd, &home, d);
        let Some(names) = place.names(&d).await else { continue };
        folder = true;
        let v = pick(&names)?;
        if !v.is_empty() {
            return Some(v.iter().map(|n| join(&d, n)).collect());
        }
    }
    // Nella cartella della shell si cerca solo se è quella elencata: un omonimo sarebbe un altro file.
    if !moved && let Some(names) = place.names(&cwd).await {
        let plain = !folder && !asked.iter().any(|d| d.contains(['/', '$', '`']));
        let v: Vec<String> = pick(&names)?.into_iter().filter(|n| plain || asked.contains(n)).collect();
        if !v.is_empty() {
            return Some(v.iter().map(|n| join(&cwd, n)).collect());
        }
    }
    if moved && !word(s.lines.first()?, s.at?).is_some_and(|w| fixed(&w)) {
        return None;
    }
    // Un percorso scritto per intero, come quelli di `find`.
    let word = word(s.lines.first()?, s.at?)?;
    let path = absolute(&cwd, &home, &word);
    (word.contains('/') && place.exists(&path).await).then(|| vec![path])
}

impl Place {
    /// La cartella della shell e quella personale.
    async fn start(&self) -> Option<(String, String)> {
        match self {
            Self::Here(pid) => {
                let home = std::env::var(if cfg!(windows) { "USERPROFILE" } else { "HOME" }).unwrap_or_default();
                Some((crate::files::folder_of(*pid)?.to_string_lossy().into_owned(), home))
            }
            Self::There(r) => r.places().await,
        }
    }

    async fn names(&self, dir: &str) -> Option<Vec<String>> {
        match self {
            Self::Here(_) => Some(std::fs::read_dir(dir).ok()?.flatten().map(|e| e.file_name().to_string_lossy().into_owned()).collect()),
            Self::There(r) => r.names(dir).await,
        }
    }

    async fn exists(&self, path: &str) -> bool {
        match self {
            Self::Here(_) => PathBuf::from(path).exists(),
            Self::There(r) => r.exists(path).await,
        }
    }
}

fn absolute(cwd: &str, home: &str, d: &str) -> String {
    if d.starts_with('/') || (cfg!(windows) && d.contains(':')) {
        d.into()
    } else if d == "~" {
        home.into()
    } else if let Some(r) = d.strip_prefix("~/") {
        join(home, r)
    } else {
        let d = d.trim_start_matches("./");
        if d.is_empty() || d == "." { cwd.into() } else { join(cwd, d) }
    }
}

/// Le parole di un comando, senza le virgolette.
fn words(s: &str) -> Vec<String> {
    let (mut out, mut cur, mut open, mut some) = (vec![], String::new(), None, false);
    let mut it = s.chars();
    while let Some(c) = it.next() {
        match (open, c) {
            (Some(q), c) if c == q => open = None,
            (None, '\'' | '"') => (open, some) = (Some(c), true),
            (None, '\\') => cur.extend(it.next()),
            (None, c) if c.is_whitespace() => {
                if some || !cur.is_empty() {
                    out.push(std::mem::take(&mut cur));
                }
                some = false;
            }
            _ => cur.push(c),
        }
    }
    if some || !cur.is_empty() {
        out.push(cur);
    }
    out
}

/// Il comando scritto su una riga, se è un prompt. In `log -> root` non c'è nessun prompt.
fn command(l: &str) -> Option<Vec<String>> {
    if long(l) {
        return None;
    }
    let i = ["$ ", "# ", "% ", "> ", "❯ ", "➜ "].iter().filter_map(|p| l.find(p).map(|i| i + p.len())).min()?;
    Some(words(&l[i..].replace("; ", " ; ")))
}

/// Le cartelle che l'elenco sopra dice di mostrare: l'intestazione di `ls -R`, o ciò che si è
/// chiesto a `ls`.
fn listed(above: &[String]) -> Vec<String> {
    let mut out: Vec<String> = vec![];
    for l in above {
        let l = l.trim();
        if let Some(w) = command(l) {
            let ls = ["ls", "ll", "la", "l", "dir", "vdir", "lsd", "eza", "exa", "du"];
            let mut any = false;
            // Più comandi sulla stessa riga: vale ogni `ls` che c'è.
            for part in w.split(|x| [";", "&&", "||", "|"].contains(&x.as_str())) {
                let mut part = part.iter().skip_while(|x| *x == "sudo" || *x == "command");
                if part.next().is_some_and(|c| ls.contains(&c.as_str())) {
                    any = true;
                    out.extend(part.take_while(|x| !x.contains('>')).filter(|x| !x.starts_with('-')).cloned());
                }
            }
            if any {
                break;
            }
            // Un altro comando: l'elenco non è di `ls`.
            if l.chars().next().is_some_and(|c| !c.is_whitespace()) {
                break;
            }
        } else if out.is_empty()
            && let Some(d) = l.strip_suffix(':').filter(|d| !d.is_empty())
        {
            out.push(d.trim_matches(['\'', '"']).into());
        }
    }
    out
}

/// In un elenco lungo il nome sta in fondo: proprietario e data non sono file.
fn long(l: &str) -> bool {
    let mode = l.trim_start().as_bytes();
    mode.len() > 10 && b"-dlcbsp".contains(&mode[0]) && mode[1..10].iter().all(|c| b"rwxsStT-".contains(c))
}

/// Dove comincia e dove finisce un nome in una riga, in lettere.
fn places(l: &[char], n: &str) -> Vec<(usize, usize)> {
    let n: Vec<char> = n.chars().collect();
    if n.is_empty() || n.len() > l.len() {
        return vec![];
    }
    let edge = |c: char| c.is_whitespace() || "'\"".contains(c);
    (0..=l.len() - n.len())
        .filter(|&i| l[i..i + n.len()] == n[..])
        .map(|i| (i, i + n.len()))
        .filter(|&(a, b)| (a == 0 || edge(l[a - 1])) && (b == l.len() || edge(l[b]) || ("*/=@|".contains(l[b]) && (b + 1 == l.len() || edge(l[b + 1])))))
        .collect()
}

/// Tutti i nomi della riga, i più lunghi prima: «a b» non è anche «a».
fn all_places(line: &str, names: &[String]) -> Vec<(usize, usize, String)> {
    let mut l: Vec<char> = line.trim_end().chars().collect();
    let tail = long(line);
    if tail && let Some(i) = line.find(" -> ") {
        l.truncate(line[..i].chars().count());
    }
    let mut hits: Vec<(usize, usize, String)> = names.iter().flat_map(|n| places(&l, n).into_iter().map(move |(a, b)| (a, b, n.clone()))).collect();
    if tail {
        hits.retain(|h| l[h.1..].iter().all(|c| "'\"*/=@|".contains(*c)));
    }
    hits.sort_by_key(|h| (std::cmp::Reverse(h.1 - h.0), h.0));
    let mut out: Vec<(usize, usize, String)> = vec![];
    for h in hits {
        if out.iter().all(|o| h.1 <= o.0 || o.1 <= h.0) {
            out.push(h);
        }
    }
    out
}

fn all(line: &str, names: &[String]) -> Vec<String> {
    all_places(line, names).into_iter().map(|h| h.2).collect()
}

fn under(line: &str, at: usize, names: &[String]) -> Option<String> {
    all_places(line, names).into_iter().find(|h| (h.0..h.1).contains(&at)).map(|h| h.2)
}

fn word(line: &str, at: usize) -> Option<String> {
    let l: Vec<char> = line.chars().collect();
    if l.get(at)?.is_whitespace() {
        return None;
    }
    let a = l[..at].iter().rposition(|c| c.is_whitespace()).map_or(0, |i| i + 1);
    let b = l[at..].iter().position(|c| c.is_whitespace()).map_or(l.len(), |i| at + i);
    let w: String = l[a..b].iter().collect();
    Some(w.trim_matches(['\'', '"', ':', ',']).trim_end_matches('/').to_string()).filter(|w| !w.is_empty())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn v(x: &[&str]) -> Vec<String> {
        x.iter().map(|s| s.to_string()).collect()
    }

    #[test]
    fn names_in_a_listing() {
        let names = v(&["app.js", "relazione finale.txt", "relazione", "root", "log"]);
        let l = "app.js  'relazione finale.txt'  log@";
        assert_eq!(under(l, 2, &names).as_deref(), Some("app.js"));
        assert_eq!(under(l, 12, &names).as_deref(), Some("relazione finale.txt"));
        assert_eq!(under(l, 33, &names).as_deref(), Some("log"));
        assert_eq!(under("myapp.js", 4, &names), None);
        // `root` è anche un file, ma qui è il proprietario.
        let l = "lrwxrwxrwx 1 root root 6 Dec 27 02:34 log -> root";
        assert_eq!(under(l, 14, &names), None);
        assert_eq!(all(l, &names), ["log"]);
    }

    #[test]
    fn which_folder_was_listed() {
        assert_eq!(listed(&v(&["a  b", "root@web:~# ls -la /var/log 'due parole'"])), ["/var/log", "due parole"]);
        assert_eq!(listed(&v(&["x", "sub/dir:", "", "y", ".:", "root@web:~# ls -R"])), ["sub/dir"]);
        assert_eq!(listed(&v(&["root@web:~# cd /; ls; ls -l ../log | head > x"])), ["../log"]);
        assert!(listed(&v(&["x", "root@web:~# cat elenco", "root@web:~# ls /etc"])).is_empty());
        let link = "lrwxrwxrwx 1 root root 6 Dec 27 02:34 log -> root";
        assert_eq!(listed(&v(&["-rw-r--r-- 1 root root 6 Dec 27 02:34 x", link, "root@web:~# ls -l /etc"])), ["/etc"]);
        assert_eq!(absolute("/srv", "/root", "~/x"), "/root/x");
        assert_eq!(absolute("/srv", "/root", "./x"), "/srv/x");
        assert_eq!(word("./a/b.txt: ok", 3).as_deref(), Some("./a/b.txt"));
    }
}
