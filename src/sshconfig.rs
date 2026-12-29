//! Importa `~/.ssh/config`: gli host con un nome preciso, con le opzioni che DuckTerm conosce.

use crate::model::{Auth, Forward, ForwardKind, Kind, Profile, Way};

use std::path::{Path, PathBuf};

pub fn load() -> Vec<Profile> {
    review().0
}

pub fn review() -> (Vec<Profile>, Vec<String>) {
    let Some(home) = std::env::var_os(if cfg!(windows) { "USERPROFILE" } else { "HOME" }).filter(|s| !s.is_empty()) else { return Default::default() };
    from_dir(&Path::new(&home).join(".ssh"))
}

fn from_dir(dir: &Path) -> (Vec<Profile>, Vec<String>) {
    let Ok(root) = dir.canonicalize() else { return Default::default() };
    let mut scan = Scan { root: &root, stack: vec![], remaining: 64, bytes: 1024 * 1024, notes: vec![], text: String::new() };
    let file = root.join("config");
    if file.try_exists().unwrap_or(true) { scan.read(&file); }
    (parse(&scan.text), scan.notes)
}

struct Scan<'a> {
    root: &'a Path,
    stack: Vec<PathBuf>,
    remaining: usize,
    bytes: u64,
    notes: Vec<String>,
    text: String,
}

impl Scan<'_> {
    fn note(&mut self, line: usize, key: &str) {
        if self.notes.len() < 64 {
            let file = self.stack.last().and_then(|p| p.strip_prefix(self.root).ok()).unwrap_or(Path::new("config"));
            self.notes.push(format!("{}:{line} · {key}", file.display()));
        } else if self.notes.len() == 64 { self.notes.push("…".into()); }
    }

    fn include(&mut self, pattern: &str, line: usize) {
        if pattern.len() > 1024 || pattern.starts_with(['/', '\\']) || pattern.contains(':') || Path::new(pattern).components().any(|c| matches!(c, std::path::Component::ParentDir)) {
            return self.note(line, "Include");
        }
        let path = self.root.join(pattern.strip_prefix("~/.ssh/").unwrap_or(pattern));
        // Solo file regolari sotto .ssh; niente shell, glob di directory o espansione di variabili.
        let Some(dir) = path.parent().and_then(|d| d.canonicalize().ok()).filter(|d| d.starts_with(self.root)) else {
            return self.note(line, "Include");
        };
        let Some(name) = path.file_name().and_then(|s| s.to_str()) else { return self.note(line, "Include") };
        if !name.contains(['*', '?']) { return self.read(&path); }
        let Ok(entries) = std::fs::read_dir(dir) else { return self.note(line, "Include") };
        let mut files = vec![];
        for (i, entry) in entries.enumerate() {
            if i >= 4096 { return self.note(line, "Include (4096)"); }
            let Ok(entry) = entry else { self.note(line, "Include"); continue };
            if entry.file_name().to_str().is_some_and(|s| (!s.starts_with('.') || name.starts_with('.')) && glob(name, s)) {
                files.push(entry.path());
            }
        }
        if files.is_empty() { self.note(line, "Include"); }
        files.sort();
        for f in files { self.read(&f); }
    }

    fn read(&mut self, file: &Path) {
        use std::io::Read;
        if self.remaining == 0 || self.stack.len() >= 8 { return self.note(0, "Include (limit)"); }
        self.remaining -= 1;
        let Ok(path) = file.canonicalize() else { return self.note(0, "Include") };
        if !path.starts_with(self.root) || self.stack.contains(&path) || !path.is_file() { return self.note(0, "Include"); }
        let mut raw = String::new();
        let read = std::fs::File::open(&path).and_then(|f| f.take(self.bytes + 1).read_to_string(&mut raw));
        if read.is_err() || raw.len() as u64 > self.bytes { return self.note(0, "Include (read)"); }
        self.bytes -= raw.len() as u64;
        self.stack.push(path);
        let mut conditional = false;
        for (n, line) in raw.lines().enumerate() {
            let line = line.trim();
            if line.is_empty() || line.starts_with('#') { continue; }
            let Some((key, value)) = line.split_once(|c: char| c.is_whitespace() || c == '=') else { self.note(n+1, "?"); continue };
            let value = value.trim_start_matches(|c: char| c.is_whitespace() || c == '=');
            match key.to_ascii_lowercase().as_str() {
                "include" => {
                    if conditional { self.note(n+1, "Include (Host/Match)"); continue; }
                    let paths = crate::session::local::split(value);
                    if paths.is_empty() { self.note(n+1, "Include"); }
                    for p in paths {
                        if p.starts_with('#') { break; }
                        if self.remaining == 0 { self.note(n+1, "Include (limit)"); break; }
                        self.include(&p, n+1);
                    }
                    continue;
                }
                "host" => conditional = value != "*",
                "match" => { conditional = true; self.note(n+1, "Match"); }
                "hostname" | "port" | "user" | "proxyjump" | "proxycommand" | "identityfile" | "setenv" | "localforward"
                | "remoteforward" | "dynamicforward" | "serveraliveinterval" | "serveralivecountmax" | "connecttimeout"
                | "forwardagent" | "forwardx11" | "controlmaster" | "remotecommand" => {}
                k @ ("ciphers" | "kexalgorithms" | "macs" | "hostkeyalgorithms") => {
                    if value.starts_with(['+', '-', '^']) || value.contains('*') { self.note(n+1, k); }
                }
                k => {
                    let name = if k.len() <= 64 && k.bytes().all(|b| b.is_ascii_alphabetic()) { k } else { "?" };
                    self.note(n + 1, name);
                    continue;
                }
            }
            self.text.push_str(line);
            self.text.push('\n');
        }
        self.stack.pop();
    }
}

/// I nomi di un `Host` e le sue opzioni.
type Block = (Vec<String>, Vec<(String, String)>);

/// Come in OpenSSH vale il primo valore trovato, scorrendo tutti i blocchi che combaciano.
pub fn parse(text: &str) -> Vec<Profile> {
    let mut blocks: Vec<Block> = vec![(vec!["*".into()], vec![])];
    for l in text.lines() {
        let l = l.trim();
        if l.is_empty() || l.starts_with('#') {
            continue;
        }
        let Some((k, v)) = l.split_once(|c: char| c.is_whitespace() || c == '=') else { continue };
        let v = v.trim_start_matches(|c: char| c.is_whitespace() || c == '=').trim().trim_matches('"').to_string();
        match k.to_lowercase().as_str() {
            "host" => blocks.push((v.split_whitespace().take_while(|w| !w.starts_with('#')).map(Into::into).collect(), vec![])),
            // Le condizioni di `Match` non si possono valutare qui: il blocco si salta.
            "match" => blocks.push((vec![], vec![])),
            k => blocks.last_mut().expect("c'è sempre il primo").1.push((k.into(), v)),
        }
    }
    let mut names: Vec<&String> = vec![];
    for n in blocks.iter().flat_map(|b| &b.0) {
        if !n.contains(['*', '?', '!']) && !names.contains(&n) {
            names.push(n);
        }
    }
    names.into_iter().map(|n| build(n, &blocks)).collect()
}

fn build(name: &str, blocks: &[Block]) -> Profile {
    let hits = |pats: &[String]| {
        pats.iter().any(|p| glob(p, name)) && !pats.iter().any(|p| p.strip_prefix('!').is_some_and(|p| glob(p, name)))
    };
    let all: Vec<&(String, String)> = blocks.iter().filter(|b| hits(&b.0)).flat_map(|b| &b.1).collect();
    let get = |k: &str| all.iter().find(|x| x.0 == k).map(|x| x.1.clone());
    let mut p = Profile { name: name.into(), ..Profile::of(Kind::Ssh) };
    p.host = get("hostname").unwrap_or_else(|| name.into()).replace("%h", name);
    p.port = get("port").and_then(|v| v.parse().ok()).unwrap_or(22);
    p.user = get("user").unwrap_or_default();
    p.jump = get("proxyjump").filter(|j| !j.eq_ignore_ascii_case("none")).unwrap_or_default();
    if let Some(v) = get("serveraliveinterval").and_then(|v| v.parse().ok()) {
        p.keepalive = v;
    }
    if !p.jump.is_empty() {
        p.way = Way::Jump;
    } else if let Some(c) = get("proxycommand").filter(|c| !c.eq_ignore_ascii_case("none")) {
        p.way = Way::Command;
        p.proxy.command = c.replace("%r", &p.user).replace("%n", name);
    }
    if let Some(v) = get("serveralivecountmax").and_then(|v| v.parse().ok()) {
        p.keepalive_max = v;
    }
    if let Some(v) = get("connecttimeout").and_then(|v| v.parse().ok()) {
        p.patience = v;
    }
    let yes = |k: &str| get(k).is_some_and(|v| v.eq_ignore_ascii_case("yes"));
    p.agent = yes("forwardagent");
    p.x11 = yes("forwardx11");
    p.reuse = get("controlmaster").is_some_and(|v| ["yes", "auto"].contains(&v.to_lowercase().as_str()));
    // Un comando fisso prende il posto della shell: qui si scrive appena dentro.
    p.script = get("remotecommand").filter(|c| !c.eq_ignore_ascii_case("none")).unwrap_or_default();
    // Le liste che aggiungono o tolgono (`+`, `-`, `^`) o con `*` partono da quelle di OpenSSH: qui non dicono niente.
    let algs = |k: &str| get(k).filter(|v| !v.starts_with(['+', '-', '^']) && !v.contains('*')).map(|v| v.split(',').map(|n| n.trim().into()).collect()).unwrap_or_default();
    p.algs.cipher = algs("ciphers");
    p.algs.kex = algs("kexalgorithms");
    p.algs.mac = algs("macs");
    p.algs.key = algs("hostkeyalgorithms");
    p.env = all.iter().filter(|x| x.0 == "setenv").map(|x| x.1.replace('"', "")).collect::<Vec<_>>().join("\n");
    if let Some(k) = get("identityfile") {
        p.key = k;
        p.auth = Auth::Auto;
    }
    for (k, v) in all {
        let kind = match k.as_str() {
            "localforward" => ForwardKind::Local,
            "remoteforward" => ForwardKind::Remote,
            "dynamicforward" => ForwardKind::Dynamic,
            _ => continue,
        };
        p.forwards.extend(forward(kind, v));
    }
    p
}

fn forward(kind: ForwardKind, v: &str) -> Option<Forward> {
    let split = |s: &str| -> Option<(String, u16)> {
        let (h, p) = s.rsplit_once(':').unwrap_or(("127.0.0.1", s));
        Some((h.trim_matches(['[', ']']).to_string(), p.parse().ok()?))
    };
    let mut it = v.split_whitespace();
    let (bind, port) = split(it.next()?)?;
    let (target, target_port) = if kind == ForwardKind::Dynamic { (String::new(), 0) } else { split(it.next()?)? };
    Some(Forward { kind, bind, port, target, target_port })
}

// Iterativo: le combinazioni di asterischi non moltiplicano le chiamate ricorsive.
fn glob(p: &str, s: &str) -> bool {
    let (p, s) = (p.as_bytes(), s.as_bytes());
    let (mut i, mut j, mut star, mut retry) = (0, 0, None, 0);
    while j < s.len() {
        if p.get(i) == Some(&b'*') {
            i += 1;
            star = Some(i);
            retry = j;
        } else if p.get(i).is_some_and(|c| *c == b'?' || *c == s[j]) {
            i += 1;
            j += 1;
        } else if let Some(after) = star {
            i = after;
            retry += 1;
            j = retry;
        } else { return false; }
    }
    p[i..].iter().all(|c| *c == b'*')
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bounded_include_import_is_sorted_and_reports_unsupported_rules() {
        let d = std::env::temp_dir().join(format!("duck-include-{}", std::process::id()));
        std::fs::create_dir_all(d.join("host files")).unwrap();
        std::fs::write(d.join("config"), "Include \"host files/*.conf\"\nHost * !b\n User chosen\nMatch exec secret\n User ignored\n UnknownOption private\n").unwrap();
        std::fs::write(d.join("host files/b.conf"), "Host b\n HostName b.example\n").unwrap();
        std::fs::write(d.join("host files/a.conf"), "Include config\nHost a\n HostName a.example\n").unwrap();
        let (p, notes) = from_dir(&d);
        std::fs::remove_dir_all(d).unwrap();
        assert_eq!(p.iter().map(|q| (&*q.name, &*q.user)).collect::<Vec<_>>(), [("a", "chosen"), ("b", "")]);
        let summary = notes.join(" ");
        for k in ["Include", "Match", "unknownoption"] { assert!(summary.contains(k), "{summary}"); }
        assert!(!summary.contains("private") && !summary.contains("secret"));
    }

    #[test]
    fn first_value_wins_across_blocks() {
        let v = parse(
            "Host nas\n  HostName 192.0.2.7\n  Port=2222\n  LocalForward 8080 localhost:80\n  ProxyJump ponte\n\nHost ponte web-*\n  User root\n\nMatch host x\n  User no\n\nHost *\n  User papera\n  DynamicForward [::1]:1080\n",
        );
        assert_eq!(v.iter().map(|p| p.name.as_str()).collect::<Vec<_>>(), ["nas", "ponte"]);
        let n = &v[0];
        assert_eq!((n.host.as_str(), n.port, n.user.as_str(), n.jump.as_str()), ("192.0.2.7", 2222, "papera", "ponte"));
        assert_eq!((n.forwards[0].target_port, n.forwards[1].bind.as_str()), (80, "::1"));
        assert_eq!(v[1].user, "root");
    }

    #[test]
    fn roads_session_and_algorithms() {
        let v = parse(
            "Host a\n User u\n ProxyCommand nc -x px %h %p %r\n ServerAliveCountMax 5\n ConnectTimeout 7\n ForwardX11 yes\n ForwardAgent no\n Ciphers aes256-ctr,aes128-ctr\n MACs +hmac-sha1\n SetEnv LANG=C\nHost b\n ProxyJump a\n ProxyCommand nc %h %p\n",
        );
        let a = &v[0];
        assert_eq!((a.way, a.proxy.command.as_str(), a.keepalive_max, a.patience), (Way::Command, "nc -x px %h %p u", 5, 7));
        assert_eq!((a.x11, a.agent, a.env.as_str()), (true, false, "LANG=C"));
        assert_eq!((a.algs.cipher.len(), a.algs.mac.len()), (2, 0));
        assert_eq!((v[1].way, v[1].jump.as_str()), (Way::Jump, "a"));
    }
}
