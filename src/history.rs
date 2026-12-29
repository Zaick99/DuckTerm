//! I comandi già dati, per proporli mentre si scrive. Su disco vanno solo cifrati, con la
//! cassaforte aperta: in un comando può esserci una password.

use std::path::PathBuf;

use serde::{Deserialize, Serialize};

use crate::model::{Kind, Profile};

const KEEP: usize = 5000;
/// Dei file di storia delle shell si legge la coda: basta e non rallenta l'avvio.
const TAIL: u64 = 256 * 1024;

#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
struct Entry {
    #[serde(rename = "p")]
    place: String,
    #[serde(rename = "g", default, skip_serializing_if = "String::is_empty")]
    group: String,
    #[serde(rename = "c")]
    text: String,
}

#[derive(Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Scope {
    #[default]
    Host,
    Group,
    Global,
}

#[derive(Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Sources {
    pub scope: Scope,
    pub local: bool,
}

#[derive(Default)]
pub struct History {
    pub sources: Sources,
    /// Dal più vecchio al più recente.
    list: Vec<Entry>,
    /// La storia della shell di questo computer: si legge e basta.
    shell: Vec<String>,
    pub dirty: bool,
}

/// Il titolo non identifica la destinazione: può essere riutilizzato per un altro host.
pub fn place(p: &Profile) -> String {
    if p.kind == Kind::Local && p.name.is_empty() {
        return "locale".into();
    }
    format!("{:?}", (p.kind, &p.host, p.port, &p.user, &p.jump, &p.device, &p.name))
}

impl History {
    pub fn record(&mut self, private: bool, place: &str, group: &str, text: &str) {
        if !private {
            self.add(place, group, text);
        }
    }

    pub fn add(&mut self, place: &str, group: &str, text: &str) {
        // Uno spazio davanti è il modo solito di dire «questo non ricordarlo».
        if text.starts_with(' ') || text.trim().chars().count() < 2 || text.chars().any(char::is_control) {
            return;
        }
        let e = Entry { place: place.into(), group: group.into(), text: text.trim_end().into() };
        self.list.retain(|x| x.place != e.place || x.text != e.text);
        self.list.push(e);
        if self.list.len() > KEEP {
            self.list.drain(..self.list.len() - KEEP);
        }
        self.dirty = true;
    }

    /// Una connessione o un gruppo aperti da chi usa l'app: una riga senza comando, che non si propone mai.
    pub fn opened(&mut self, place: &str) {
        self.list.retain(|x| x.place != place || !x.text.is_empty());
        self.list.push(Entry { place: place.into(), group: String::new(), text: String::new() });
        self.dirty = true;
    }

    /// I posti usati, dall'ultimo; e se li si è aperti da qui, o solo ci si è scritto.
    pub fn recent(&self) -> Vec<(&str, bool)> {
        let mut at = std::collections::HashMap::new();
        let mut out: Vec<(&str, bool)> = vec![];
        for e in self.list.iter().rev() {
            let i = *at.entry(e.place.as_str()).or_insert_with(|| {
                out.push((&e.place, false));
                out.len() - 1
            });
            out[i].1 |= e.text.is_empty();
        }
        out
    }

    /// Come finisce il comando più recente che comincia così: prima della stessa macchina, poi
    /// del suo gruppo, poi di tutte.
    pub fn complete(&self, place: &str, group: &str, typed: &str) -> Option<&str> {
        if typed.trim().is_empty() {
            return None;
        }
        let mut best: Option<(u8, &str)> = None;
        for e in self.list.iter().rev() {
            let Some(rest) = e.text.strip_prefix(typed).filter(|r| !r.is_empty()) else { continue };
            let rank = if e.place == place { 0 } else if !group.is_empty() && e.group == group { 1 } else { 2 };
            match self.sources.scope {
                Scope::Host if rank != 0 => continue,
                Scope::Group if group.is_empty() && rank != 0 => continue,
                Scope::Group if !group.is_empty() && e.group != group => continue,
                _ => {}
            }
            if best.is_none_or(|b| rank < b.0) {
                best = Some((rank, rest));
            }
            if rank == 0 {
                break;
            }
        }
        let shell = || self.shell.iter().rev().find_map(|c| c.strip_prefix(typed).filter(|r| !r.is_empty()));
        match best {
            Some((0 | 1, r)) => Some(r),
            other => (self.sources.local && place == "locale").then(shell).flatten().or(other.map(|b| b.1)),
        }
    }

    pub fn to_bytes(&self) -> Vec<u8> {
        serde_json::to_vec(&self.list).unwrap_or_default()
    }

    /// Mette i comandi salvati prima di quelli dati a cassaforte chiusa.
    pub fn merge(&mut self, saved: &[u8]) {
        let Ok(old) = serde_json::from_slice::<Vec<Entry>>(saved) else { return };
        let new = std::mem::replace(&mut self.list, old);
        let dirty = self.dirty || !new.is_empty();
        for e in new {
            if e.text.is_empty() {
                self.opened(&e.place);
            } else {
                self.add(&e.place, &e.group, &e.text);
            }
        }
        self.dirty = dirty;
    }

    pub fn is_empty(&self) -> bool {
        self.list.is_empty()
    }

    pub fn clear(&mut self) {
        self.list.clear();
        self.dirty = true;
    }

    /// Cassaforte chiusa: ciò che era cifrato non resta in vista.
    pub fn lock(&mut self) {
        self.list.clear();
        self.dirty = false;
    }

    pub fn read_shells(&mut self) {
        self.shell.clear();
        if !self.sources.local {
            return;
        }
        let home = std::env::var_os(if cfg!(windows) { "USERPROFILE" } else { "HOME" }).map(PathBuf::from).unwrap_or_default();
        let mut files = vec![home.join(".bash_history"), home.join(".zsh_history"), home.join(".local/share/fish/fish_history")];
        if let Some(d) = std::env::var_os("APPDATA") {
            files.push(PathBuf::from(d).join(r"Microsoft\Windows\PowerShell\PSReadLine\ConsoleHost_history.txt"));
        }
        // La shell usata per ultima ha la precedenza.
        files.sort_by_key(|f| std::fs::metadata(f).and_then(|m| m.modified()).ok());
        self.shell = files.iter().filter_map(tail).flat_map(|t| t.lines().filter_map(command).collect::<Vec<_>>()).collect();
    }
}

fn tail(f: &PathBuf) -> Option<String> {
    use std::io::{Read, Seek, SeekFrom};
    let mut f = std::fs::File::open(f).ok()?;
    let len = f.metadata().ok()?.len();
    f.seek(SeekFrom::Start(len.saturating_sub(TAIL))).ok()?;
    let mut b = vec![];
    f.take(TAIL).read_to_end(&mut b).ok()?;
    let s = String::from_utf8_lossy(&b).into_owned();
    // La prima riga può essere mozza.
    Some(if len > TAIL { s.split_once('\n').map(|x| x.1.to_string()).unwrap_or_default() } else { s })
}

/// Il comando in una riga di storia di bash, zsh (`: 1700000000:0;ls`), fish (`- cmd: ls`) o PowerShell.
fn command(l: &str) -> Option<String> {
    let l = l.strip_prefix("- cmd: ").unwrap_or(l);
    let l = match l.strip_prefix(": ").and_then(|r| r.split_once(';')) {
        Some((n, c)) if n.bytes().all(|b| b.is_ascii_digit() || b == b':') => c,
        _ => l,
    };
    let time = l.strip_prefix('#').is_some_and(|n| n.bytes().all(|b| b.is_ascii_digit()));
    (l.len() > 1 && !time && !l.starts_with("  ") && !l.chars().any(char::is_control)).then(|| l.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn privato_sentinel_excluded_after_restart() {
        let mut h = History::default();
        h.record(true, "node", "prod", "echo SENTINEL");
        h.record(false, "node", "prod", "pwd");
        let saved = h.to_bytes();
        assert!(!String::from_utf8_lossy(&saved).contains("SENTINEL"));
        let mut restored = History::default();
        restored.merge(&saved);
        assert_eq!(restored.complete("node", "prod", "echo "), None);
        assert_eq!(restored.complete("node", "prod", "pw"), Some("d"));
    }

    #[test]
    fn privato_host_default() {
        let mut h = History::default();
        h.add("a", "prod", "echo SENTINEL_OTHER");
        assert_eq!(h.complete("b", "prod", "echo "), None);
        let mut p = Profile::of(Kind::Ssh);
        p.name = "same".into();
        p.host = "alpha".into();
        let first = place(&p);
        p.host = "beta".into();
        assert_ne!(place(&p), first);
    }

    #[test]
    fn privato_group_and_local_sources_are_independent() {
        let mut h = History::default();
        h.sources.scope = Scope::Group;
        h.add("a", "lab", "show secrets");
        assert_eq!(h.complete("a", "prod", "show "), None);
        assert_eq!(h.complete("b", "lab", "show "), Some("secrets"));
        h.shell.push("echo external".into());
        assert_eq!(h.complete("locale", "", "echo "), None);
        h.sources.local = true;
        assert_eq!(h.complete("locale", "", "echo "), Some("external"));
        h.sources.local = false;
        h.read_shells();
        assert!(h.shell.is_empty());
    }

    #[test]
    fn nearest_machine_wins_then_the_most_recent() {
        let mut h = History::default();
        h.sources.scope = Scope::Global;
        h.add("a", "g", "show version");
        h.add("b", "g", "show vlan");
        h.add("c", "", "show inventory");
        assert_eq!(h.complete("a", "g", "show "), Some("version"));
        assert_eq!(h.complete("d", "g", "show "), Some("vlan"));
        assert_eq!(h.complete("d", "", "show "), Some("inventory"));
        assert_eq!(h.complete("a", "g", "show v"), Some("ersion"));
        assert_eq!(h.complete("a", "g", "show version"), None);
        assert_eq!(h.complete("a", "g", " "), None);
    }

    #[test]
    fn repeats_move_up_and_secrets_with_a_space_are_skipped() {
        let mut h = History::default();
        for c in ["ls -l", "ls -a", "ls -l", " export TOKEN=x", "x", "a\x1bb"] {
            h.add("a", "", c);
        }
        assert_eq!(h.list.len(), 2);
        assert_eq!(h.complete("a", "", "ls"), Some(" -l"));
    }

    #[test]
    fn merge_keeps_order() {
        let mut old = History::default();
        old.add("a", "", "uptime");
        old.add("a", "", "up old");
        let mut h = History::default();
        h.add("a", "", "uptime");
        h.merge(&old.to_bytes());
        assert_eq!(h.list.len(), 2);
        assert_eq!(h.complete("a", "", "up"), Some("time"));
    }

    #[test]
    fn recent_places_come_first_and_never_suggest() {
        let mut old = History::default();
        old.opened("a");
        old.add("b", "", "uptime");
        old.opened("c");
        let mut h = History::default();
        h.opened("a");
        h.merge(&old.to_bytes());
        assert_eq!(h.recent(), [("a", true), ("c", true), ("b", false)]);
        assert_eq!((h.list.len(), h.complete("a", "", "x")), (3, None));
    }

    #[test]
    fn shell_files() {
        assert_eq!(command(": 1700000000:0;git status").as_deref(), Some("git status"));
        assert_eq!(command("- cmd: ls").as_deref(), Some("ls"));
        assert_eq!(command("#1700000000"), None);
        assert_eq!(command("  when: 1700000000"), None);
    }
}
