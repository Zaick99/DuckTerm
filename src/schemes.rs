//! Gli schemi di colore: i due Duck più la raccolta che arriva con Tabby.

use std::sync::{Arc, OnceLock};

use alacritty_terminal::term::color::Colors;
use alacritty_terminal::vte::ansi::{Color, NamedColor, Rgb};

#[derive(Clone, PartialEq, Debug)]
pub struct Scheme {
    pub name: String,
    pub fg: Rgb,
    pub bg: Rgb,
    pub cursor: Rgb,
    pub ansi: [Rgb; 16],
}

const fn hex(v: u32) -> Rgb {
    Rgb { r: (v >> 16) as u8, g: (v >> 8) as u8, b: v as u8 }
}

fn duck(dark: bool) -> Scheme {
    let (name, fg, bg, cursor, ansi) = if dark {
        ("Duck scuro", 0xEDEDED, 0x000000, 0xF2F2F2, [
            0x2E2E2E, 0xFF5C7A, 0x4ADE9C, 0xFFCB47, 0x86B4F0, 0xF07AB8, 0x7FDBE6, 0xD0D0D0,
            0x7A7A7A, 0xFF8AA0, 0x86F0C0, 0xFFDD85, 0xAACDFF, 0xF7A6D2, 0xA9ECF3, 0xFFFFFF,
        ])
    } else {
        ("Duck chiaro", 0x0A0A0A, 0xFFFFFF, 0x0A0A0A, [
            0x0A0A0A, 0xD6204A, 0x008057, 0x8F5B00, 0x1F5EDB, 0xB0287A, 0x007A94, 0x666666,
            0x595959, 0xE8476B, 0x009E6B, 0xB87600, 0x4B80FF, 0xCC4C97, 0x0095B3, 0x8C8C8C,
        ])
    };
    Scheme { name: name.into(), fg: hex(fg), bg: hex(bg), cursor: hex(cursor), ansi: ansi.map(hex) }
}

pub fn all() -> &'static [Arc<Scheme>] {
    static ALL: OnceLock<Vec<Arc<Scheme>>> = OnceLock::new();
    ALL.get_or_init(|| {
        let extra = include_str!("schemes.txt").lines().filter_map(|l| {
            let (name, colors) = l.split_once('|')?;
            let c: Vec<Rgb> = colors.split(' ').filter_map(|h| u32::from_str_radix(h, 16).ok()).map(hex).collect();
            let ansi = c.get(3..19)?.try_into().ok()?;
            Some(Scheme { name: name.into(), fg: c[0], bg: c[1], cursor: c[2], ansi })
        });
        [duck(true), duck(false)].into_iter().chain(extra).map(Arc::new).collect()
    })
}

/// Nome vuoto o sconosciuto: lo schema Duck che va con il tema.
pub fn pick(name: &str, dark: bool) -> Arc<Scheme> {
    let all = all();
    all.iter().find(|s| s.name == name).unwrap_or(&all[usize::from(!dark)]).clone()
}

impl Scheme {
    pub fn index(&self, i: usize) -> Rgb {
        match i {
            0..16 => self.ansi[i],
            16..232 => {
                let i = i - 16;
                let v = |n: usize| if n == 0 { 0 } else { (55 + 40 * n) as u8 };
                Rgb { r: v(i / 36), g: v(i / 6 % 6), b: v(i % 6) }
            }
            232..256 => {
                let v = (8 + 10 * (i - 232)) as u8;
                Rgb { r: v, g: v, b: v }
            }
            _ if i == NamedColor::Background as usize => self.bg,
            _ if i == NamedColor::Cursor as usize => self.cursor,
            _ if (NamedColor::DimBlack as usize..=NamedColor::DimWhite as usize).contains(&i) => {
                dim(self.ansi[i - NamedColor::DimBlack as usize])
            }
            _ if i == NamedColor::DimForeground as usize => dim(self.fg),
            _ => self.fg,
        }
    }

    pub fn resolve(&self, c: Color, over: &Colors) -> Rgb {
        let i = match c {
            Color::Spec(c) => return c,
            Color::Named(n) => n as usize,
            Color::Indexed(i) => i.into(),
        };
        over[i].unwrap_or_else(|| self.index(i))
    }
}

/// Luminanza relativa, più lo 0,05 con cui si misura il contrasto.
fn light(c: Rgb) -> f32 {
    let f = |v: u8| (f32::from(v) / 255.0).powf(2.2);
    0.2126 * f(c.r) + 0.7152 * f(c.g) + 0.0722 * f(c.b) + 0.05
}

/// Il testo che si legge sopra a questo sfondo: quasi nero o bianco, quello che stacca di più.
pub fn on(c: Rgb) -> Rgb {
    let (dark, white) = (hex(0x1a1a1a), hex(0xffffff));
    if light(c) / light(dark) > light(white) / light(c) { dark } else { white }
}

pub fn dim(c: Rgb) -> Rgb {
    let f = |v: u8| (u16::from(v) * 2 / 3) as u8;
    Rgb { r: f(c.r), g: f(c.g), b: f(c.b) }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn selected_text_reads_in_every_scheme() {
        for s in all() {
            let (a, b) = (light(s.cursor), light(on(s.cursor)));
            assert!(a.max(b) / a.min(b) > 4.0, "{}", s.name);
        }
    }

    #[test]
    fn schemes_load() {
        assert_eq!(all().len(), 2 + include_str!("schemes.txt").lines().count());
        assert_eq!(pick("Dracula", true).bg, hex(0x1e1f29));
        assert_eq!(pick("", false).name, "Duck chiaro");
        assert_eq!(all()[0].index(16 + 36 + 6 + 1), hex(0x5f5f5f));
    }
}
