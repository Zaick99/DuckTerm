//! Il registro di una sessione: ciò che compare sullo schermo, scritto in un file di testo riga
//! per riga, senza colori né sequenze di controllo.

use std::fs::File;
use std::io::{BufWriter, Write};
use std::path::PathBuf;

use alacritty_terminal::vte::{Params, Parser, Perform};

pub struct Journal {
    pub path: PathBuf,
    parser: Parser,
    page: Page,
}

/// Oltre, una riga si spezza: il server può scriverne una senza fine.
const LONG: usize = 64 * 1024;

struct Page {
    out: BufWriter<File>,
    line: Vec<char>,
    at: usize,
    /// Un programma a tutto schermo ridisegna sempre le stesse righe: non si registra.
    full: bool,
}

impl Journal {
    /// Un file nuovo in `DuckTerm`, nella cartella dei download.
    pub fn start(title: &str) -> std::io::Result<Self> {
        let dir = crate::files::downloads().join("DuckTerm");
        std::fs::create_dir_all(&dir)?;
        let name: String = title.chars().map(|c| if c.is_alphanumeric() || " -_.@".contains(c) { c } else { '_' }).take(80).collect();
        let name = name.trim_matches([' ', '.']);
        for n in 1.. {
            let path = dir.join(if n == 1 { format!("{name}.log") } else { format!("{name} ({n}).log") });
            let mut new = File::options();
            new.write(true).create_new(true);
            #[cfg(unix)]
            std::os::unix::fs::OpenOptionsExt::mode(&mut new, 0o600);
            match new.open(&path) {
                Ok(f) => return Ok(Self { path, parser: Parser::new(), page: Page { out: BufWriter::new(f), line: vec![], at: 0, full: false } }),
                Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists && n < 10_000 => {}
                Err(e) => return Err(e),
            }
        }
        unreachable!("il ciclo finisce prima")
    }

    pub fn feed(&mut self, bytes: &[u8]) {
        self.parser.advance(&mut self.page, bytes);
        let _ = self.page.out.flush();
    }
}

impl Drop for Journal {
    fn drop(&mut self) {
        self.page.end();
    }
}

impl Page {
    fn end(&mut self) {
        let s: String = self.line.drain(..).collect();
        if !s.is_empty() {
            let _ = writeln!(self.out, "{}", s.trim_end());
        }
        self.at = 0;
    }
}

impl Perform for Page {
    fn print(&mut self, c: char) {
        if self.full {
            return;
        }
        if self.at >= LONG {
            self.end();
        }
        if self.line.len() <= self.at {
            self.line.resize(self.at + 1, ' ');
        }
        self.line[self.at] = c;
        self.at += 1;
    }

    fn execute(&mut self, b: u8) {
        match b {
            _ if self.full => {}
            b'\n' if self.line.is_empty() => drop(writeln!(self.out)),
            b'\n' => self.end(),
            b'\r' => self.at = 0,
            8 => self.at = self.at.saturating_sub(1),
            b'\t' => self.at = ((self.at / 8 + 1) * 8).min(LONG),
            _ => {}
        }
    }

    fn csi_dispatch(&mut self, params: &Params, inter: &[u8], _: bool, c: char) {
        let mut all = params.iter().map(|p| usize::from(p[0]));
        let n = all.next().unwrap_or(0);
        if inter == b"?" {
            if [47, 1047, 1049].contains(&n) && (c == 'h' || c == 'l') {
                self.end();
                self.full = c == 'h';
            }
            return;
        }
        if self.full || !inter.is_empty() {
            return;
        }
        let one = n.clamp(1, 1000);
        match c {
            'C' => self.at = (self.at + one).min(10_000),
            'D' => self.at = self.at.saturating_sub(one),
            'G' => self.at = one - 1,
            'H' | 'f' => self.end(),
            'K' if n == 0 => self.line.truncate(self.at),
            'K' if n == 2 => self.line.clear(),
            'P' if self.at < self.line.len() => drop(self.line.drain(self.at..(self.at + one).min(self.line.len()))),
            '@' if self.at < self.line.len() => {
                self.line.splice(self.at..self.at, std::iter::repeat_n(' ', one));
                self.line.truncate(LONG);
            }
            _ => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn text(bytes: &[u8]) -> String {
        let path = std::env::temp_dir().join(format!("duckterm-log-{}-{}", std::process::id(), bytes.len()));
        let mut j = Journal { path: path.clone(), parser: Parser::new(), page: Page { out: BufWriter::new(File::create(&path).unwrap()), line: vec![], at: 0, full: false } };
        j.feed(bytes);
        drop(j);
        std::fs::read_to_string(path).unwrap()
    }

    #[test]
    fn what_is_seen_and_nothing_else() {
        assert_eq!(text(b"\x1b[1;32mroot\x1b[0m# ls\r\n\r\na  b\r\n"), "root# ls\n\na  b\n");
        // Corretto mentre si scriveva, e una barra di avanzamento che riscrive la sua riga.
        assert_eq!(text(b"$ lx\x08\x1b[Ks\r\n 10%\r 55%\r100%\r\n"), "$ ls\n100%\n");
        assert_eq!(text(b"prima\r\n\x1b[?1049h\x1b[Hvim\r\n\x1b[?1049ldopo\r\n"), "prima\ndopo\n");
    }

    #[test]
    fn a_line_without_end_is_split() {
        let t = std::time::Instant::now();
        let out = text(&[b"x\x1b[1G".to_vec(), b"\x1b[1000@".repeat(20_000), b"\t".repeat(1_000_000), b"y".to_vec()].concat());
        assert!(out.lines().all(|l| l.len() <= LONG) && out.trim_end().ends_with('y'));
        assert!(t.elapsed().as_secs() < 20);
    }
}
