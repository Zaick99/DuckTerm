//! Telnet (RFC 854/855, NAWS 1073, TERMINAL-TYPE 1091), un byte alla volta.
//!
//! In Tabby la negoziazione viene tagliata per pacchetto: una sequenza IAC a cavallo di due
//! letture va persa. Qui lo stato sopravvive fra una chiamata e l'altra.

use alacritty_terminal::event::WindowSize;

const IAC: u8 = 255;
const DONT: u8 = 254;
const DO: u8 = 253;
const WONT: u8 = 252;
const WILL: u8 = 251;
const SB: u8 = 250;
const SE: u8 = 240;

const ECHO: u8 = 1;
const SGA: u8 = 3;
const TTYPE: u8 = 24;
const NAWS: u8 = 31;

enum State {
    Data,
    Iac,
    Verb(u8),
    Sub(Vec<u8>),
    SubIac(Vec<u8>),
}

pub struct Telnet {
    state: State,
    size: WindowSize,
    /// Opzioni attive da parte del server (WILL) e nostra (DO): si risponde solo ai cambi,
    /// altrimenti due estremi gentili si rispondono all'infinito.
    remote: [bool; 256],
    local: [bool; 256],
    negotiated: bool,
    last_cr: bool,
}

impl Telnet {
    pub fn new(size: WindowSize) -> Self {
        Self { state: State::Data, size, remote: [false; 256], local: [false; 256], negotiated: false, last_cr: false }
    }

    pub fn local_echo(&self) -> bool {
        self.negotiated && !self.remote[ECHO as usize]
    }

    pub fn resize(&mut self, s: WindowSize) -> Vec<u8> {
        self.size = s;
        if self.local[NAWS as usize] { self.naws() } else { vec![] }
    }

    fn naws(&self) -> Vec<u8> {
        let mut o = vec![IAC, SB, NAWS];
        let mut dims = self.size.num_cols.to_be_bytes().to_vec();
        dims.extend(self.size.num_lines.to_be_bytes());
        o.extend(escape_iac(&dims));
        o.extend([IAC, SE]);
        o
    }

    pub fn receive(&mut self, data: &[u8], out: &mut Vec<u8>, reply: &mut Vec<u8>) {
        for &b in data {
            self.state = match std::mem::replace(&mut self.state, State::Data) {
                State::Data if b == IAC => State::Iac,
                State::Data => {
                    // CR NUL è un ritorno a capo nudo: il NUL non fa parte dei dati.
                    if !(b == 0 && self.last_cr) {
                        out.push(b);
                    }
                    self.last_cr = b == b'\r';
                    State::Data
                }
                State::Iac => match b {
                    IAC => {
                        out.push(IAC);
                        State::Data
                    }
                    DO | DONT | WILL | WONT => State::Verb(b),
                    SB => State::Sub(vec![]),
                    _ => State::Data,
                },
                State::Verb(v) => {
                    self.negotiate(v, b, reply);
                    State::Data
                }
                State::Sub(s) if b == IAC => State::SubIac(s),
                State::Sub(mut s) => {
                    if s.len() < 1024 {
                        s.push(b);
                    }
                    State::Sub(s)
                }
                State::SubIac(mut s) => match b {
                    SE => {
                        if s == [TTYPE, 1] {
                            reply.extend([IAC, SB, TTYPE, 0]);
                            reply.extend(b"XTERM-256COLOR");
                            reply.extend([IAC, SE]);
                        }
                        State::Data
                    }
                    IAC => {
                        s.push(IAC);
                        State::Sub(s)
                    }
                    _ => State::Data,
                },
            };
        }
    }

    fn negotiate(&mut self, verb: u8, opt: u8, reply: &mut Vec<u8>) {
        self.negotiated = true;
        let i = opt as usize;
        match verb {
            WILL if matches!(opt, ECHO | SGA) => {
                if !std::mem::replace(&mut self.remote[i], true) {
                    reply.extend([IAC, DO, opt]);
                }
            }
            WILL => reply.extend([IAC, DONT, opt]),
            WONT => {
                if std::mem::replace(&mut self.remote[i], false) {
                    reply.extend([IAC, DONT, opt]);
                }
            }
            DO if matches!(opt, SGA | TTYPE | NAWS) => {
                if !std::mem::replace(&mut self.local[i], true) {
                    reply.extend([IAC, WILL, opt]);
                    if opt == NAWS {
                        reply.extend(self.naws());
                    }
                }
            }
            DO => reply.extend([IAC, WONT, opt]),
            _ => {
                if std::mem::replace(&mut self.local[i], false) {
                    reply.extend([IAC, WONT, opt]);
                }
            }
        }
    }
}

fn escape_iac(b: &[u8]) -> Vec<u8> {
    let mut o = Vec::with_capacity(b.len());
    for &c in b {
        o.push(c);
        if c == IAC {
            o.push(IAC);
        }
    }
    o
}

/// Verso il server: IAC raddoppiato e Invio come CR NUL (RFC 854).
pub fn escape(b: &[u8]) -> Vec<u8> {
    let mut o = Vec::with_capacity(b.len() + 2);
    for &c in b {
        o.push(c);
        match c {
            IAC => o.push(IAC),
            b'\r' => o.push(0),
            _ => {}
        }
    }
    o
}

#[cfg(test)]
mod tests {
    use super::*;

    fn t() -> Telnet {
        Telnet::new(WindowSize { num_lines: 24, num_cols: 255, cell_width: 1, cell_height: 1 })
    }

    #[test]
    fn negotiation_split_byte_by_byte() {
        let input = [b'a', IAC, WILL, ECHO, IAC, DO, NAWS, IAC, SB, TTYPE, 1, IAC, SE, IAC, IAC, b'b', b'\r', 0, b'\n'];
        let (mut o1, mut r1) = (vec![], vec![]);
        t().receive(&input, &mut o1, &mut r1);
        let (mut o2, mut r2) = (vec![], vec![]);
        let mut x = t();
        for b in input {
            x.receive(&[b], &mut o2, &mut r2);
        }
        assert_eq!(o1, [b'a', IAC, b'b', b'\r', b'\n']);
        assert_eq!((&o1, &r1), (&o2, &r2));
        // 255 colonne: il byte 0xFF va raddoppiato.
        assert!(r1.windows(9).any(|w| w == [IAC, SB, NAWS, 0, IAC, IAC, 0, 24, IAC]));
        assert!(!x.local_echo());
    }

    #[test]
    fn no_negotiation_loops() {
        let mut x = t();
        let (mut o, mut r) = (vec![], vec![]);
        x.receive(&[IAC, WILL, ECHO], &mut o, &mut r);
        r.clear();
        x.receive(&[IAC, WILL, ECHO], &mut o, &mut r);
        assert!(r.is_empty());
    }
}
