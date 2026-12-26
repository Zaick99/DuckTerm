//! Riconosce in una riga ciò che l'occhio cerca: indirizzi, interfacce, percorsi, esiti.
//! Gira a ogni fotogramma sulle righe visibili: niente espressioni regolari.

use std::ops::Range;

use alacritty_terminal::vte::ansi::Rgb;

use crate::schemes::Scheme;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Tone {
    Ip,
    Mac,
    Port,
    Path,
    Bad,
    Good,
    Warn,
}

impl Tone {
    pub fn of(self, s: &Scheme) -> Rgb {
        s.ansi[match self {
            Tone::Bad => 1,
            Tone::Good => 2,
            Tone::Warn => 3,
            Tone::Port => 4,
            Tone::Mac => 5,
            Tone::Ip | Tone::Path => 6,
        }]
    }
}

const BAD: &[&str] = &[
    "abort", "aborted", "crit", "critical", "dead", "denied", "down", "emerg", "err", "err-disabled", "error", "errore", "errors", "fail",
    "failed", "failure", "fatal", "invalid", "killed", "offline", "panic", "refused", "timeout", "unable", "unreachable",
];
const GOOD: &[&str] = &[
    "active", "connected", "done", "enabled", "established", "ok", "online", "passed", "reachable", "running", "succeeded", "success",
    "successful", "successfully", "up",
];
const WARN: &[&str] = &[
    "blocked", "blocking", "degraded", "deprecated", "disabled", "inactive", "notconnect", "pending", "stopped", "suspended", "warn", "warning",
    "warnings",
];
/// Seguite solo da cifre, barre e punti.
const PORTS: &[&str] = &[
    "ae", "bond", "br", "bridge-aggregation", "bundle-ether", "eno", "ens", "et", "eth", "ethernet", "fa", "fastethernet", "fo",
    "fortygigabitethernet", "ge", "ge-", "gi", "gigabitethernet", "hu", "hundredgige", "lo", "loopback", "mgmt", "po", "port-channel", "se", "serial",
    "te", "ten-gigabitethernet", "tengigabitethernet", "tu", "tun", "tunnel", "tap", "twe", "twentyfivegige", "vl", "vlan", "vlan-interface", "wg", "wlan",
    "xe", "xe-",
];
/// Seguite da qualunque sigla con almeno una cifra.
const NAMES: &[&str] = &["enp", "enx", "ens", "veth", "wlp", "wlx", "br-"];

pub fn scan(line: &[char], out: &mut Vec<(Range<usize>, Tone)>) {
    let split = |c: char| c.is_whitespace() || matches!(c, '(' | ')' | '[' | ']' | '{' | '}' | '<' | '>' | '"' | '\'' | '`' | '|' | ',' | ';' | '=' | '│');
    let (mut i, mut word, mut before) = (0, String::new(), String::new());
    while i < line.len() {
        if split(line[i]) {
            i += 1;
            continue;
        }
        let mut from = i;
        while i < line.len() && !split(line[i]) {
            i += 1;
        }
        let mut to = i;
        while to > from && matches!(line[to - 1], '.' | ':' | '!' | '?' | '-') {
            to -= 1;
        }
        while from < to && matches!(line[from], '.' | ':' | '!' | '*' | '@') && !(line[from] == '.' && line.get(from + 1) == Some(&'/')) {
            from += 1;
        }
        if to - from < 2 || to - from > 300 {
            before.clear();
            before.extend(&line[from..to]);
            continue;
        }
        word.clear();
        word.extend(&line[from..to]);
        if let Some(t) = whole(&word) {
            // «0 errors», «no failures», «up to date» non sono notizie.
            let zero = t == Tone::Bad && matches!(before.as_str(), "0" | "no" | "No" | "zero");
            let idiom = word == "up" && line[to..].iter().skip_while(|c| **c == ' ').take(3).collect::<String>().starts_with("to");
            // `OK?` è l'intestazione di una colonna.
            let asks = line.get(to) == Some(&'?');
            if !zero && !idiom && !asks {
                out.push((from..to, t));
            }
        } else if let Some(k) = line[from..to].iter().position(|c| matches!(c, '@' | ':')) {
            // `utente@10.0.0.1`, `addr:10.0.0.1`, `host:/percorso`.
            word.clear();
            word.extend(&line[from + k + 1..to]);
            if let Some(t) = whole(&word).filter(|t| matches!(t, Tone::Ip | Tone::Mac | Tone::Path)) {
                out.push((from + k + 1..to, t));
            }
        }
        before.clear();
        before.extend(&line[from..to]);
    }
}

/// Una riga da mostrare fra gli errori. `down` da solo no: una porta spenta è normale.
pub fn alarm(line: &str) -> bool {
    let chars: Vec<char> = line.chars().collect();
    let mut spans = vec![];
    scan(&chars, &mut spans);
    spans.into_iter().any(|(r, t)| t == Tone::Bad && !chars[r].iter().collect::<String>().eq_ignore_ascii_case("down"))
}

/// La gravità di un messaggio Cisco: `%LINK-3-UPDOWN`. Da 0 a 3 sono errori, 4 è un avviso.
fn syslog(w: &str) -> Option<Tone> {
    let mut parts = w.strip_prefix('%')?.rsplit('-');
    let (_, n, _) = (parts.next()?, parts.next()?, parts.next()?);
    match n {
        "0" | "1" | "2" | "3" => Some(Tone::Bad),
        "4" => Some(Tone::Warn),
        _ => None,
    }
}

fn whole(w: &str) -> Option<Tone> {
    if is_ip(w) {
        return Some(Tone::Ip);
    }
    if is_mac(w) {
        return Some(Tone::Mac);
    }
    if is_path(w) {
        return Some(Tone::Path);
    }
    if w.len() > 40 || !w.is_ascii() {
        return None;
    }
    if w.starts_with('%') {
        return syslog(w);
    }
    let l = w.to_ascii_lowercase();
    if is_port(&l) {
        return Some(Tone::Port);
    }
    [(BAD, Tone::Bad), (GOOD, Tone::Good), (WARN, Tone::Warn)].into_iter().find(|(list, _)| list.binary_search(&l.as_str()).is_ok()).map(|x| x.1)
}

fn is_ip(w: &str) -> bool {
    let (host, tail) = w.split_once('/').unwrap_or((w, "0"));
    let mask = tail.parse::<u8>().is_ok_and(|n| n <= 128) || four(tail);
    if !mask {
        return false;
    }
    if four(host) || host.rsplit_once(':').is_some_and(|(h, p)| four(h) && p.parse::<u16>().is_ok()) {
        return true;
    }
    let host = host.split('%').next().unwrap_or(host);
    host.len() > 2 && host.matches(':').count() >= 2 && host.parse::<std::net::Ipv6Addr>().is_ok()
}

fn four(w: &str) -> bool {
    w.len() <= 15 && w.parse::<std::net::Ipv4Addr>().is_ok()
}

fn is_mac(w: &str) -> bool {
    let shape = |sep: char, n: usize, each: usize| w.split(sep).count() == n && w.split(sep).all(|x| x.len() == each && x.bytes().all(|b| b.is_ascii_hexdigit()));
    shape(':', 6, 2) || shape('-', 6, 2) || shape('.', 3, 4) || shape('-', 3, 4)
}

fn is_path(w: &str) -> bool {
    if w.contains("://") {
        return w.split("://").next().is_some_and(|s| !s.is_empty() && s.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'+'));
    }
    let b = w.as_bytes();
    let drive = b.len() > 3 && b[0].is_ascii_alphabetic() && b[1] == b':' && b[2] == b'\\';
    let unix = ["/", "~/", "./", "../"].iter().any(|p| w.strip_prefix(p).is_some_and(|r| r.starts_with(|c: char| c.is_alphanumeric() || c == '.' || c == '_')));
    drive || w.starts_with("\\\\") || (unix && w.len() > 2)
}

fn is_port(l: &str) -> bool {
    let Some(k) = l.find(|c: char| c.is_ascii_digit()) else { return false };
    let (name, rest) = l.split_at(k);
    if PORTS.contains(&name) && rest.bytes().all(|b| b.is_ascii_digit() || matches!(b, b'/' | b'.' | b':')) {
        return true;
    }
    NAMES.iter().any(|n| l.strip_prefix(n).is_some_and(|r| r.len() < 16 && r.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'.')))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn found(s: &str) -> Vec<(String, Tone)> {
        let line: Vec<char> = s.chars().collect();
        let mut out = vec![];
        scan(&line, &mut out);
        out.into_iter().map(|(r, t)| (line[r].iter().collect(), t)).collect()
    }
    fn one(s: &str, w: &str, t: Tone) {
        assert_eq!(found(s), [(w.to_string(), t)], "{s}");
    }

    #[test]
    fn lists_are_sorted() {
        for l in [BAD, GOOD, WARN] {
            assert!(l.is_sorted(), "{l:?}");
        }
    }

    #[test]
    fn addresses() {
        one("inet 192.168.1.10/24 brd", "192.168.1.10/24", Tone::Ip);
        one("from 10.0.0.1:22.", "10.0.0.1:22", Tone::Ip);
        one("root@10.0.0.7", "10.0.0.7", Tone::Ip);
        one("inet6 fe80::1%x/64", "fe80::1%x/64", Tone::Ip);
        one("src=2001:db8::5,", "2001:db8::5", Tone::Ip);
        for m in ["0011.22aa.bbcc", "00:11:22:aa:bb:cc", "00-11-22-AA-BB-CC", "0011-22aa-bbcc"] {
            one(&format!("  20    {m}    x"), m, Tone::Mac);
        }
        for no in ["12:34:56", "1.2.3", "999.1.1.1", "2026-12-26", "a.b.c.d", "std::fmt", "::"] {
            assert_eq!(found(no), [], "{no}");
        }
    }

    #[test]
    fn interfaces_and_paths() {
        for i in ["Gi1/0/7", "GigabitEthernet0/1.20", "Po2", "Vlan20", "eth0", "enp3s0", "ge-0/0/1", "docker"] {
            assert_eq!(found(i).len(), usize::from(i != "docker"), "{i}");
        }
        for p in ["/etc/ssh/sshd_config", "~/x", "./run.sh", "https://example.com/a", r"C:\Windows\x"] {
            one(p, p, Tone::Path);
        }
        assert_eq!(found("e/o  and/or  7/8  /"), []);
    }

    #[test]
    fn outcomes() {
        one("Status: FAILED!", "FAILED", Tone::Bad);
        one("Error: x", "Error", Tone::Bad);
        one("sshd is running", "running", Tone::Good);
        one("Gi: notconnect", "notconnect", Tone::Warn);
        one("09:14 %LINK-3-UPDOWN: changed", "%LINK-3-UPDOWN", Tone::Bad);
        assert_eq!(found("%SYS-5-CONFIG_I: x  OK? Method"), []);
        assert!(alarm("%PM-4-ERR_DISABLE: error on x") && alarm("a: Permission denied"));
        assert!(!alarm("Vlan1 down down") && !alarm("0 errors"));
        assert_eq!(found("0 errors, 0 failed. All packages are up to date."), []);
    }
}
