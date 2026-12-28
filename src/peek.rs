//! Un'occhiata dentro un file, senza aprirlo: testo, immagini, cartelle.

use std::sync::{Arc, Mutex};

use eframe::egui::{Color32, ColorImage, FontId, Stroke, text::LayoutJob, text::TextFormat};

use crate::duck::Palette;
use crate::files::{Browser, Entry, Inside};
use crate::lang::tr;
use crate::term::lock;

pub enum Peek {
    Text(String),
    Image(ColorImage, [u32; 2]),
    Folder(Vec<Entry>),
    /// Non c'è niente da mostrare, e perché.
    Nothing(String),
}

/// Il posto in cui arriva ciò che si è chiesto di vedere.
pub type Slot = Arc<Mutex<Option<Peek>>>;

const TEXT: u64 = 64 * 1024;
const IMAGE: u64 = 24 * 1024 * 1024;

pub fn is_image(name: &str) -> bool {
    let ext = name.rsplit('.').next().unwrap_or_default().to_lowercase();
    ["png", "jpg", "jpeg", "gif", "webp", "bmp"].contains(&ext.as_str())
}

pub fn ask(b: &Browser, path: String, e: &Entry) -> Slot {
    let slot = Slot::default();
    // Aprire un dispositivo può non finire mai.
    if e.odd {
        *lock(&slot) = Some(Peek::Nothing(tr("Non è un file da guardare").into()));
        return slot;
    }
    let image = !e.dir && is_image(&e.name) && e.size <= IMAGE;
    let to = slot.clone();
    b.peek(path, e.dir, if image { IMAGE } else { TEXT }, move |r| {
        let p = match r {
            Err(e) => Peek::Nothing(e),
            Ok(Inside::Folder(l)) => Peek::Folder(l),
            Ok(Inside::File(b)) => picture(&b).filter(|_| image).unwrap_or_else(|| text(&b)),
        };
        *lock(&to) = Some(p);
    });
    slot
}

fn picture(b: &[u8]) -> Option<Peek> {
    let mut r = image::ImageReader::new(std::io::Cursor::new(b)).with_guessed_format().ok()?;
    // Un file piccolo può dichiarare un'immagine enorme.
    let mut most = image::Limits::default();
    (most.max_image_width, most.max_image_height, most.max_alloc) = (Some(20_000), Some(20_000), Some(400 << 20));
    r.limits(most);
    let i = r.decode().ok()?;
    let real = [i.width(), i.height()];
    let i = if real[0].max(real[1]) > 1600 { i.thumbnail(1600, 1600) } else { i }.to_rgba8();
    Some(Peek::Image(ColorImage::from_rgba_unmultiplied([i.width() as usize, i.height() as usize], &i), real))
}

fn text(b: &[u8]) -> Peek {
    if b.is_empty() {
        return Peek::Nothing(tr("File vuoto").into());
    }
    let wide = b.starts_with(&[0xff, 0xfe]);
    let s = if wide {
        String::from_utf16_lossy(&b[2..].chunks_exact(2).map(|c| u16::from_le_bytes([c[0], c[1]])).collect::<Vec<_>>())
    } else if b.contains(&0) {
        return Peek::Nothing(tr("Non è testo").into());
    } else {
        String::from_utf8_lossy(b).into_owned()
    };
    // Una riga lunghissima, come un JSON compatto, bloccherebbe il disegno.
    let clean = |l: &str| l.chars().take(2000).map(|c| if c == '\t' { ' ' } else { c }).filter(|c| !c.is_control()).collect::<String>();
    Peek::Text(s.trim_start_matches('\u{feff}').lines().take(2000).map(clean).collect::<Vec<_>>().join("\n"))
}

/// Una riga di testo: i commenti restano indietro, le chiavi di un file di configurazione risaltano.
pub fn line(l: &str, kind: Kind, p: &Palette, size: f32) -> LayoutJob {
    let mut job = LayoutJob::default();
    let mut put = |t: &str, c: Color32| job.append(t, 0.0, TextFormat { font_id: FontId::monospace(size), color: c, underline: Stroke::NONE, ..Default::default() });
    let body = l.trim_start();
    if kind == Kind::Notes {
        put(l, if body.starts_with('#') { p.accent_text } else { p.label });
        return job;
    }
    if ["#", "//", ";", "--"].iter().any(|m| body.starts_with(m)) {
        put(l, p.label_3);
        return job;
    }
    let pad = l.len() - body.len();
    let end = body.find([' ', '=', ':', '{']).filter(|n| kind == Kind::Conf && *n > 0 && body.starts_with(|c: char| c.is_alphabetic() || c == '"' || c == '_')).unwrap_or(0);
    put(&l[..pad + end], p.accent_text);
    put(&l[pad + end..], p.label);
    job
}

#[derive(Clone, Copy, PartialEq)]
pub enum Kind {
    Conf,
    /// Testo in cui `#` è un titolo e non un commento.
    Notes,
    Plain,
}

pub fn kind(name: &str) -> Kind {
    let ext = name.rsplit('.').next().unwrap_or_default().to_lowercase();
    match ext.as_str() {
        "conf" | "cfg" | "cnf" | "ini" | "toml" | "yml" | "yaml" | "json" | "env" | "service" | "properties" | "list" => Kind::Conf,
        "md" | "markdown" => Kind::Notes,
        _ => Kind::Plain,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_is_inside() {
        assert!(matches!(text(b"ciao\n\x1b[31mrosso"), Peek::Text(t) if t == "ciao\n[31mrosso"));
        assert!(matches!(text(&[0xff, 0xfe, b'o', 0, b'k', 0]), Peek::Text(t) if t == "ok"));
        assert!(matches!(text(b"\x7fELF\0\0"), Peek::Nothing(_)));
        let png = include_bytes!("../assets/duck.png");
        assert!(matches!(picture(png), Some(Peek::Image(i, real)) if i.width().max(i.height()) <= 1600 && real[0] > 0));
        assert!(picture(b"non un'immagine").is_none());
        assert!(is_image("Foto.JPG") && !is_image("jpg.txt"));
    }
}
