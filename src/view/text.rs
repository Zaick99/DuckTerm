//! Una cella può contenere più caratteri ma occupa sempre una o due colonne.
use alacritty_terminal::term::cell::{Cell, Flags, LineLength};
use unicode_normalization::UnicodeNormalization;

use super::{Column, Dimensions, Line, Match, Point, Term};

pub(super) fn glyph(cell: &Cell) -> (char, Option<Box<str>>) {
    if cell.c.is_control() || cell.flags.intersects(Flags::HIDDEN | Flags::WIDE_CHAR_SPACER | Flags::LEADING_WIDE_CHAR_SPACER) {
        return (' ', None);
    }
    let Some(marks) = cell.zerowidth().filter(|m| !m.is_empty()) else {
        return (cell.c, None);
    };
    let mut chars = std::iter::once(cell.c).chain(marks.iter().copied()).nfc();
    let base = chars.next().unwrap_or(cell.c);
    let rest = chars.next().map(|first| std::iter::once(first).chain(chars).collect());
    (base, rest)
}

/// Risale dal fondo. Anche con testo ripetuto e uno storico molto grande il limite
/// di memoria scarta le occorrenze più vecchie, non quelle appena stampate.
pub(super) fn find<T>(t: &Term<T>, query: &str, hits: &mut Vec<Match>) {
    const LIMIT: usize = 200_000;
    let exact = query.chars().any(char::is_uppercase);
    let mut needle: String = query.nfc().collect();
    if !exact {
        needle = needle.chars().flat_map(char::to_lowercase).collect();
    }
    let mut text = String::new();
    let mut points = Vec::new();
    // Una sola riga logica può occupare l'intero storico. Lavorare a blocchi,
    // conservando solo il prefisso che potrebbe completare un risultato a cavallo.
    let mut prefix = String::new();
    let mut positions = Vec::new();
    let mut last = t.bottommost_line();
    while last >= t.topmost_line() && hits.len() < LIMIT {
        let mut first = last;
        let wraps = |line: Line| line > t.topmost_line() && t.grid()[line - 1_i32][t.last_column()].flags.contains(Flags::WRAPLINE);
        while last.0 - first.0 < 63 && wraps(first) {
            first -= 1;
        }
        text.clear();
        points.clear();
        for y in first.0..=last.0 {
            let row = &t.grid()[Line(y)];
            for (x, cell) in row[..row.line_length()].iter().enumerate() {
                if cell.flags.intersects(Flags::WIDE_CHAR_SPACER | Flags::LEADING_WIDE_CHAR_SPACER) {
                    continue;
                }
                let (base, rest) = glyph(cell);
                for c in std::iter::once(base).chain(rest.as_deref().unwrap_or_default().chars()) {
                    if exact || c.is_ascii() {
                        text.push(if exact { c } else { c.to_ascii_lowercase() });
                    } else {
                        text.extend(c.to_lowercase());
                    }
                }
                // Gli indici delle stringhe sono byte, quelli della griglia colonne.
                points.resize(text.len(), Point::new(Line(y), Column(x)));
            }
        }
        text.push_str(&prefix);
        points.append(&mut positions);
        prefix.clear();
        let mut keep = needle.len() - 1;
        for (i, _) in text.rmatch_indices(&needle).take(LIMIT - hits.len()) {
            keep = keep.min(i);
            let mut end = points[i + needle.len() - 1];
            if t.grid()[end].flags.contains(Flags::WIDE_CHAR) && end.column < t.last_column() {
                end.column += 1;
            }
            hits.push(points[i]..=end);
        }
        if wraps(first) {
            let n = text.floor_char_boundary(keep.min(text.len()));
            prefix.push_str(&text[..n]);
            positions.extend_from_slice(&points[..n]);
        }
        last = first - 1;
    }
    hits.reverse();
}
