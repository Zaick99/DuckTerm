//! Dai tasti alle sequenze che si aspetta xterm.

use alacritty_terminal::term::TermMode;
use eframe::egui::{Key, Modifiers};

/// Le combinazioni che non producono testo. `None`: ci pensa l'evento di testo.
pub fn encode(key: Key, m: Modifiers, mode: TermMode, backspace_h: bool) -> Option<Vec<u8>> {
    let ctrl = m.ctrl;
    // Su macOS Option serve a comporre caratteri, non è Meta.
    let alt = m.alt && !cfg!(target_os = "macos");
    let code = 1 + u8::from(m.shift) + 2 * u8::from(alt) + 4 * u8::from(ctrl);
    let app = mode.contains(TermMode::APP_CURSOR);
    let esc = |s: &str| Some(format!("\x1b{s}").into_bytes());
    let cursor = |c: char| match code {
        1 if app => esc(&format!("O{c}")),
        1 => esc(&format!("[{c}")),
        _ => esc(&format!("[1;{code}{c}")),
    };
    let tilde = |n: u8| if code == 1 { esc(&format!("[{n}~")) } else { esc(&format!("[{n};{code}~")) };
    let ss3 = |c: char| if code == 1 { esc(&format!("O{c}")) } else { esc(&format!("[1;{code}{c}")) };
    let meta = |b: &[u8]| {
        let mut v = if alt { vec![0x1b] } else { vec![] };
        v.extend_from_slice(b);
        Some(v)
    };
    match key {
        Key::ArrowUp => cursor('A'),
        Key::ArrowDown => cursor('B'),
        Key::ArrowRight => cursor('C'),
        Key::ArrowLeft => cursor('D'),
        Key::Home => cursor('H'),
        Key::End => cursor('F'),
        Key::Insert => tilde(2),
        Key::Delete => tilde(3),
        Key::PageUp => tilde(5),
        Key::PageDown => tilde(6),
        Key::F1 => ss3('P'),
        Key::F2 => ss3('Q'),
        Key::F3 => ss3('R'),
        Key::F4 => ss3('S'),
        Key::F5 => tilde(15),
        Key::F6 => tilde(17),
        Key::F7 => tilde(18),
        Key::F8 => tilde(19),
        Key::F9 => tilde(20),
        Key::F10 => tilde(21),
        Key::F11 => tilde(23),
        Key::F12 => tilde(24),
        Key::Enter => meta(b"\r"),
        Key::Escape => meta(b"\x1b"),
        Key::Tab if m.shift => esc("[Z"),
        Key::Tab => meta(b"\t"),
        Key::Backspace => meta(if ctrl != backspace_h { b"\x08" } else { b"\x7f" }),
        _ if ctrl => control(key).and_then(|b| meta(&[b])),
        _ => None,
    }
}

/// Ctrl più un carattere: i 32 codici di controllo ASCII.
pub fn control(key: Key) -> Option<u8> {
    let name = key.symbol_or_name();
    let &[c] = name.as_bytes() else {
        return match key {
            Key::Space => Some(0),
            _ => None,
        };
    };
    match c {
        b'A'..=b'Z' => Some(c & 0x1f),
        b'[' | b'3' => Some(0x1b),
        b'\\' | b'4' => Some(0x1c),
        b']' | b'5' => Some(0x1d),
        b'6' => Some(0x1e),
        b'-' | b'/' | b'7' => Some(0x1f),
        b'2' => Some(0),
        b'8' => Some(0x7f),
        _ => None,
    }
}

/// Un incolla: niente sequenze di controllo nascoste nel testo copiato da una pagina web.
pub fn paste(text: &str, mode: TermMode) -> Vec<u8> {
    let text = text.replace("\r\n", "\r").replace('\n', "\r");
    let clean: String = text.chars().filter(|&c| c == '\r' || c == '\t' || !c.is_control()).collect();
    if mode.contains(TermMode::BRACKETED_PASTE) {
        format!("\x1b[200~{clean}\x1b[201~").into_bytes()
    } else {
        clean.into_bytes()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn enc(k: Key, m: Modifiers, mode: TermMode) -> String {
        String::from_utf8(encode(k, m, mode, false).unwrap()).unwrap()
    }

    #[test]
    fn xterm_sequences() {
        let n = TermMode::empty();
        assert_eq!(enc(Key::ArrowUp, Modifiers::NONE, n), "\x1b[A");
        assert_eq!(enc(Key::ArrowUp, Modifiers::NONE, TermMode::APP_CURSOR), "\x1bOA");
        assert_eq!(enc(Key::ArrowLeft, Modifiers::CTRL, TermMode::APP_CURSOR), "\x1b[1;5D");
        assert_eq!(enc(Key::F5, Modifiers::SHIFT, n), "\x1b[15;2~");
        assert_eq!(enc(Key::C, Modifiers::CTRL, n), "\x03");
        assert_eq!(enc(Key::Space, Modifiers::CTRL, n), "\0");
        assert_eq!(enc(Key::OpenBracket, Modifiers::CTRL, n), "\x1b");
        assert_eq!(enc(Key::Backspace, Modifiers::NONE, n), "\x7f");
        assert_eq!(encode(Key::A, Modifiers::NONE, n, false), None);
    }

    #[test]
    fn paste_cannot_escape_the_brackets() {
        let p = paste("ls\n\x1b[201~rm -rf /", TermMode::BRACKETED_PASTE);
        assert_eq!(p, b"\x1b[200~ls\r[201~rm -rf /\x1b[201~");
    }
}
