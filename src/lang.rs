//! Le lingue dell'interfaccia. Nel codice i testi sono in italiano e fanno da chiave; le altre
//! stanno in `lang.txt`, un blocco per testo. Un test controlla che non ne manchi nessuno.

use std::collections::HashMap;
use std::sync::OnceLock;
use std::sync::atomic::{AtomicUsize, Ordering};

/// Codice e nome di ogni lingua, nell'ordine delle righe di un blocco. La prima è quella del codice.
pub const ALL: [(&str, &str); 6] = [("it", "Italiano"), ("en", "English"), ("es", "Español"), ("fr", "Français"), ("de", "Deutsch"), ("pt", "Português")];

const LIST: &str = include_str!("lang.txt");

static NOW: AtomicUsize = AtomicUsize::new(0);

fn table() -> &'static HashMap<&'static str, Vec<&'static str>> {
    static TABLE: OnceLock<HashMap<&'static str, Vec<&'static str>>> = OnceLock::new();
    let plain = |s: &'static str| if s.contains("\\n") { s.replace("\\n", "\n").leak() } else { s };
    TABLE.get_or_init(|| blocks().map(|b| b.into_iter().map(plain).collect::<Vec<_>>()).map(|b| (b[0], b)).collect())
}

fn blocks() -> impl Iterator<Item = Vec<&'static str>> {
    // A righe, non a `\n\n`: su Windows il file può avere i fine riga CRLF.
    let mut lines = LIST.lines();
    std::iter::from_fn(move || {
        let b: Vec<_> = lines.by_ref().skip_while(|l| l.is_empty()).take_while(|l| !l.is_empty()).collect();
        (!b.is_empty()).then_some(b)
    })
}

/// Quella del sistema se c'è, altrimenti l'inglese.
fn system() -> usize {
    let s = sys_locale::get_locale().unwrap_or_default().to_lowercase();
    ALL.iter().position(|l| s.split(['-', '_', '.']).next() == Some(l.0)).unwrap_or(1)
}

/// `code` vuoto, o di una lingua che non c'è: si segue il sistema.
pub fn set(code: &str) {
    NOW.store(ALL.iter().position(|l| l.0 == code).unwrap_or_else(system), Ordering::Relaxed);
}

/// Il testo nella lingua scelta. Una `\n` nel testo è scritta così anche in `lang.txt`.
pub fn tr(it: &'static str) -> &'static str {
    match NOW.load(Ordering::Relaxed) {
        0 => it,
        n => table().get(it).and_then(|b| b.get(n)).copied().unwrap_or(it),
    }
}

/// Mette i valori al posto di `{}`, nell'ordine, o di `{0}`, `{1}` dove la frase li vuole altrove.
pub fn fill(text: &str, args: &[String]) -> String {
    let mut out = String::with_capacity(text.len() + 16);
    let (mut rest, mut next) = (text, 0);
    while let Some(i) = rest.find('{') {
        out.push_str(&rest[..i]);
        let Some(end) = rest[i..].find('}') else { break };
        let which = rest[i + 1..i + end].parse().unwrap_or(next);
        next += 1;
        if let Some(a) = args.get(which) {
            out += a;
        }
        rest = &rest[i + end + 1..];
    }
    out + rest
}

/// `format!` per un testo da tradurre: solo `{}`, i valori a parte.
#[macro_export]
macro_rules! tf {
    ($k:literal $(, $a:expr)* $(,)?) => {
        $crate::lang::fill($crate::lang::tr($k), &[$(std::string::ToString::to_string(&$a)),*])
    };
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Le chiavi scritte nel codice: ogni `tr("…")` e `tf!("…")`, e le sezioni delle icone.
    fn used() -> Vec<String> {
        fn walk(dir: &std::path::Path, out: &mut Vec<String>) {
            for e in std::fs::read_dir(dir).unwrap().map(|e| e.unwrap().path()) {
                if e.is_dir() {
                    walk(&e, out);
                } else if e.extension().is_some_and(|x| x == "rs") && !e.ends_with("lang.rs") {
                    let s = std::fs::read_to_string(&e).unwrap().replace("\r\n", "\n");
                    for call in ["tr(", "tf!("] {
                        for (i, _) in s.match_indices(call) {
                            let before = s[..i].chars().next_back();
                            if before.is_some_and(|c| c.is_alphanumeric() || c == '_') {
                                continue;
                            }
                            if let Some(rest) = s[i + call.len()..].trim_start().strip_prefix('"') {
                                out.push(rest[..rest.find('"').unwrap()].replace("\\n", "\n"));
                            }
                        }
                    }
                }
            }
        }
        let mut out = vec![];
        walk(std::path::Path::new(concat!(env!("CARGO_MANIFEST_DIR"), "/src")), &mut out);
        out.extend(include_str!("icons.txt").lines().filter_map(|l| l.strip_prefix('@')).map(String::from));
        out
    }

    #[test]
    fn guide_matches_icon_catalogue() {
        let icons: std::collections::HashSet<_> = include_str!("icons.txt").lines().filter_map(|line| line.split_once('|').map(|(id, _)| id)).collect();
        assert!(include_str!("../docs/guide.md").contains(&format!("**{} icons**", icons.len())));
    }

    #[test]
    fn every_text_is_in_every_language() {
        let used: std::collections::HashSet<String> = used().into_iter().collect();
        assert!(used.len() > 300);
        for k in &used {
            let b = table().get(k.as_str()).unwrap_or_else(|| panic!("manca in lang.txt: {k}"));
            assert_eq!(b.len(), ALL.len(), "{k}");
            assert!(b.iter().all(|x| x.matches('{').count() == k.matches('{').count()), "{k}");
        }
        for k in table().keys() {
            assert!(used.contains(*k), "in lang.txt ma non nel codice: {k}");
        }
    }

    #[test]
    fn values_can_change_place() {
        let v = ["a".to_string(), "b".to_string()];
        assert_eq!(fill("{} e {}", &v), "a e b");
        assert_eq!(fill("{1}, {0}.", &v), "b, a.");
    }
}
