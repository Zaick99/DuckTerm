//! Le risposte di tante macchine messe a confronto: quelle uguali una volta sola, delle altre solo
//! ciò che cambia.

use std::collections::HashMap;

/// Oltre, le due risposte si confrontano come insiemi di righe: l'ordine non conta più.
const CELLS: usize = 1_000_000;

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Kind {
    /// Le macchine che hanno dato questa risposta.
    Names,
    Text,
    /// Non è una differenza: dice in quale sezione sta quella che segue.
    Under,
    /// Ce l'hanno le altre, questa no.
    Less,
    /// Ce l'ha solo questa.
    More,
}

pub struct Row {
    /// Di quale blocco è, nell'ordine di `Compared::blocks`.
    pub block: usize,
    pub kind: Kind,
    pub text: String,
    /// Quanti caratteri ha.
    pub long: usize,
}

pub struct Block {
    /// I posti delle macchine nell'elenco di partenza.
    pub who: Vec<usize>,
    /// Si mostrano solo le differenze dal primo blocco.
    pub apart: bool,
}

#[derive(Clone, Copy, PartialEq, Eq, Default)]
pub enum Mode {
    #[default]
    Table,
    Exact,
    Fields,
}

pub struct Compared {
    pub approximate: bool,
    pub mode: Mode,
    /// La risposta più comune sta per prima.
    pub blocks: Vec<Block>,
    pub rows: Vec<Row>,
}

impl Compared {
    /// Quante macchine non hanno risposto come le altre: tutte, se non ce ne sono due uguali.
    pub fn odd(&self) -> usize {
        if self.blocks.len() > 1 && self.blocks[0].who.len() == 1 {
            return self.blocks.len();
        }
        self.blocks.iter().skip(1).map(|b| b.who.len()).sum()
    }
}

/// Le colonne si allargano col contenuto: gli spazi in mezzo non sono una differenza, il rientro sì.
fn key(l: &str) -> String {
    let lead = l.len() - l.trim_start().len();
    let mut out = l[..lead].to_string();
    for (i, w) in l.split_whitespace().enumerate() {
        if i > 0 {
            out.push(' ');
        }
        out.push_str(w);
    }
    out
}

struct Answer<'a> {
    lines: Vec<&'a str>,
    keys: std::sync::Arc<Vec<String>>,
    who: Vec<usize>,
}

/// `list`: il nome e la risposta di ognuna.
#[cfg(test)]
pub fn compare(list: &[(&str, &str)]) -> Compared {
    using(list, Mode::Table)
}

fn fields(line: &str) -> String {
    let mut parts: Vec<_> = line.split_whitespace().collect();
    let mut names = std::collections::HashSet::new();
    // Non riordinare assegnazioni ripetute, espressioni o testo tra virgolette.
    if parts.len() > 1 && parts.iter().all(|p| p.split_once('=').is_some_and(|(k, v)| {
        !k.is_empty() && !v.is_empty() && names.insert(k) && p.chars().all(|c| c.is_alphanumeric() || "_-.=:/".contains(c))
    })) {
        parts.sort_unstable();
        parts.join(" ")
    } else { line.into() }
}

pub fn using(list: &[(&str, &str)], mode: Mode) -> Compared {
    let mut all: Vec<Answer> = vec![];
    let mut seen = HashMap::new();
    for (i, (_, text)) in list.iter().enumerate() {
        let lines: Vec<&str> = match mode {
            Mode::Table => text.lines().map(str::trim_end).collect(),
            _ => text.split('\n').collect(),
        };
        let keys = std::sync::Arc::new(lines.iter().map(|l| match mode {
            Mode::Exact => (*l).to_owned(), Mode::Table => key(l), Mode::Fields => fields(l),
        }).collect::<Vec<_>>());
        let at = *seen.entry(keys.clone()).or_insert_with(|| {
            all.push(Answer { lines, keys, who: vec![] });
            all.len() - 1
        });
        all[at].who.push(i);
    }
    drop(seen);
    // Fra due risposte ugualmente comuni fa da metro quella con le righe più condivise.
    let mut shared: HashMap<&str, usize> = HashMap::new();
    for a in &all {
        for k in a.keys.iter().collect::<std::collections::HashSet<_>>() {
            *shared.entry(k).or_default() += a.who.len();
        }
    }
    let rank = |a: &Answer| (a.who.len(), a.keys.iter().map(|k| shared[k.as_str()]).sum::<usize>() / a.keys.len().max(1));
    let first = (0..all.len()).rev().max_by_key(|i| rank(&all[*i])).unwrap_or(0);
    let mut order: Vec<usize> = (0..all.len()).filter(|i| *i != first).collect();
    order.sort_by_key(|i| std::cmp::Reverse(all[*i].who.len()));
    let mut out = Compared { mode, approximate: false, blocks: vec![], rows: vec![] };
    for i in std::iter::once(first).chain(order).filter(|i| *i < all.len()) {
        let a = &all[i];
        let block = out.blocks.len();
        let mut put = |kind, text: &str| out.rows.push(Row { block, kind, text: text.into(), long: text.chars().count() });
        if a.who.len() > 1 {
            put(Kind::Names, &a.who.iter().map(|w| list[*w].0).collect::<Vec<_>>().join(", "));
        }
        let changes = if i == first { None } else { changes(&all[first], a, &mut out.approximate) };
        match &changes {
            Some(c) => c.iter().for_each(|(k, l)| put(*k, l)),
            None => a.lines.iter().for_each(|l| put(Kind::Text, l)),
        }
        // Senza una riga il blocco non si vedrebbe.
        if a.lines.is_empty() && changes.is_none() {
            put(Kind::Text, "");
        }
        out.blocks.push(Block { who: a.who.clone(), apart: changes.is_some() });
    }
    out
}

/// Cosa cambia in `b` rispetto ad `a`. Nulla se hanno poco in comune: allora si legge meglio intera.
fn changes<'a>(a: &Answer<'a>, b: &Answer<'a>, approximate: &mut bool) -> Option<Vec<(Kind, &'a str)>> {
    let pairs = common(&a.keys, &b.keys, approximate);
    // Una riga vuota ce l'hanno tutti: non fa somigliare niente.
    let full = |k: &[String]| k.iter().filter(|k| !k.is_empty()).count();
    let same = pairs.iter().filter(|x| !a.keys[x.0].is_empty()).count();
    if same == 0 || same * 3 < full(&a.keys).max(full(&b.keys)) {
        return None;
    }
    let mut out: Vec<(Kind, &str)> = vec![];
    let (mut x, mut y, mut under) = (0, 0, None);
    for (i, j) in pairs.into_iter().chain([(a.keys.len(), b.keys.len())]) {
        if x < i || y < j {
            // Di un `vlan 20` in una configurazione serve sapere di quale interfaccia.
            let (lines, at) = if y < j { (&b.lines, y) } else { (&a.lines, x) };
            let owner = section(lines, at);
            if owner.is_some() && owner != under {
                out.extend(owner.map(|l| (Kind::Under, l)));
            }
            under = owner;
            out.extend(a.lines[x..i].iter().map(|l| (Kind::Less, *l)));
            out.extend(b.lines[y..j].iter().map(|l| (Kind::More, *l)));
        }
        (x, y) = (i + 1, j + 1);
    }
    Some(out)
}

/// La riga meno rientrata che sta sopra a questa.
fn section<'a>(lines: &[&'a str], at: usize) -> Option<&'a str> {
    let deep = |l: &str| l.len() - l.trim_start().len();
    let own = deep(lines[at]);
    lines[..at].iter().rev().find(|l| !l.trim().is_empty() && deep(l) < own).copied()
}

/// Le righe in comune, a coppie di posti e nell'ordine.
fn common(a: &[String], b: &[String], approximate: &mut bool) -> Vec<(usize, usize)> {
    let head = a.iter().zip(b).take_while(|(x, y)| x == y).count();
    let tail = a[head..].iter().rev().zip(b[head..].iter().rev()).take_while(|(x, y)| x == y).count();
    let (ma, mb) = (&a[head..a.len() - tail], &b[head..b.len() - tail]);
    let mut out: Vec<_> = (0..head).map(|i| (i, i)).collect();
    if ma.len().saturating_mul(mb.len()) > CELLS {
        *approximate = true;
        // Ogni riga si accoppia con la prima uguale che viene dopo l'ultima presa.
        let mut at: HashMap<&str, Vec<usize>> = HashMap::new();
        mb.iter().enumerate().for_each(|(j, k)| at.entry(k).or_default().push(j));
        let mut from = 0;
        for (i, k) in ma.iter().enumerate() {
            let next = at.get(k.as_str()).and_then(|v| v.get(v.partition_point(|j| *j < from)));
            if let Some(j) = next.filter(|j| **j < from + 200) {
                out.push((head + i, head + j));
                from = j + 1;
            }
        }
    } else {
        let w = mb.len() + 1;
        let mut t = vec![0_u32; (ma.len() + 1) * w];
        for i in (0..ma.len()).rev() {
            for j in (0..mb.len()).rev() {
                t[i * w + j] = if ma[i] == mb[j] { t[(i + 1) * w + j + 1] + 1 } else { t[(i + 1) * w + j].max(t[i * w + j + 1]) };
            }
        }
        let (mut i, mut j) = (0, 0);
        while i < ma.len() && j < mb.len() {
            if ma[i] == mb[j] {
                out.push((head + i, head + j));
                (i, j) = (i + 1, j + 1);
            } else if t[(i + 1) * w + j] >= t[i * w + j + 1] {
                i += 1;
            } else {
                j += 1;
            }
        }
    }
    out.extend((0..tail).map(|k| (a.len() - tail + k, b.len() - tail + k)));
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn comparison_modes_keep_original_and_signal_approximation() {
        let answer = [("a", "up   4"), ("b", "up 4")];
        assert_eq!(compare(&answer).blocks.len(), 1);
        assert_eq!(using(&answer, Mode::Exact).blocks.len(), 2);
        assert_eq!(using(&[("a", "left=1  right=2"), ("b", "right=2 left=1")], Mode::Fields).blocks.len(), 1);
        assert_eq!(using(&[("a", "a b"), ("b", "b a")], Mode::Fields).blocks.len(), 2);
        let c = using(&[("a", "test "), ("b", "test")], Mode::Exact);
        assert_eq!(c.blocks.len(), 2);
        assert!(c.rows.iter().any(|r| r.text == "test "));
        let big = "a\n".repeat(1010);
        let other = "b\n".repeat(1010);
        assert!(compare(&[("a", &big), ("b", &other)]).approximate);
    }

    fn rows(c: &Compared) -> Vec<(usize, Kind, &str)> {
        c.rows.iter().map(|r| (r.block, r.kind, r.text.as_str())).collect()
    }

    #[test]
    fn equal_answers_are_told_once() {
        let c = compare(&[("a", "x  1\ny"), ("b", "x 1\ny"), ("c", "x 1\ny")]);
        assert_eq!(rows(&c), [(0, Kind::Names, "a, b, c"), (0, Kind::Text, "x  1"), (0, Kind::Text, "y")]);
        assert_eq!(c.odd(), 0);
    }

    #[test]
    fn the_odd_one_shows_only_what_changes_and_where() {
        let cfg = |v: u8| format!("interface Gi1/0/1\n switchport mode access\n switchport access vlan 20\n!\ninterface Gi1/0/2\n switchport mode access\n switchport access vlan {v}\nend");
        let (ok, ko) = (cfg(30), cfg(99));
        let c = compare(&[("sw1", &ko), ("sw2", &ok), ("sw3", &ok)]);
        assert_eq!((c.blocks[0].who.as_slice(), c.blocks[1].who.as_slice(), c.odd()), (&[1, 2][..], &[0][..], 1));
        let odd: Vec<_> = rows(&c).into_iter().filter(|r| r.0 == 1).collect();
        assert_eq!(odd, [(1, Kind::Under, "interface Gi1/0/2"), (1, Kind::Less, " switchport access vlan 30"), (1, Kind::More, " switchport access vlan 99")]);
    }

    #[test]
    fn answers_with_nothing_in_common_stay_whole() {
        let c = compare(&[("a", "up 3 days"), ("b", "up 9 days"), ("c", "")]);
        assert!(c.rows.iter().all(|r| r.kind == Kind::Text) && c.blocks.iter().all(|b| !b.apart));
        assert_eq!((c.blocks.len(), c.odd()), (3, 3));
        assert!(compare(&[]).rows.is_empty());
    }

    #[test]
    fn long_answers_too() {
        let long = |n: usize| (0..3000).map(|i| if i % n == 0 { format!("riga {n} {i}") } else { format!("riga {i}") }).collect::<Vec<_>>().join("\n");
        let c = compare(&[("a", &long(100)), ("b", &long(100)), ("c", &long(150))]);
        assert!(c.blocks[1].apart);
        assert_eq!(c.rows.iter().filter(|r| r.block == 1 && r.kind == Kind::More).count(), 40);
    }

    #[test]
    fn a_blank_line_is_nothing_in_common() {
        let c = compare(&[("a", "18291\n"), ("b", "\n1136"), ("c", "\n20615")]);
        assert!(c.rows.iter().all(|r| r.kind == Kind::Text));
        assert_eq!(c.odd(), 3);
    }
}
