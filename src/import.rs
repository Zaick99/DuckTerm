//! Le connessioni degli altri programmi su questo computer: OpenSSH, PuTTY e Tabby. Le password
//! no: ognuno le tiene chiuse a modo suo.

use std::collections::BTreeMap;
use std::path::PathBuf;

use yaml_rust2::{Yaml, YamlLoader};

use crate::model::{Auth, Forward, ForwardKind, Kind, Profile, Step};
use crate::sshconfig;

/// Da dove vengono, e cosa c'è.
pub fn all() -> Vec<(&'static str, Vec<Profile>)> {
    review().0
}

pub type Sources = Vec<(&'static str, Vec<Profile>)>;

pub fn review() -> (Sources, Vec<String>) {
    let (ssh, skipped) = sshconfig::review();
    let sources = [("~/.ssh/config", ssh), ("PuTTY", putty()), ("Tabby", tabby_file().map(|t| tabby(&t)).unwrap_or_default())]
        .into_iter()
        .filter(|x| !x.1.is_empty())
        .collect();
    (sources, skipped)
}

fn var(k: &str) -> Option<PathBuf> {
    std::env::var_os(k).filter(|v| !v.is_empty()).map(PathBuf::from)
}

type Keys = BTreeMap<String, String>;

#[cfg(windows)]
fn putty() -> Vec<Profile> {
    use std::os::windows::process::CommandExt;
    const NO_WINDOW: u32 = 0x0800_0000;
    let key = r"HKCU\Software\SimonTatham\PuTTY\Sessions";
    let out = std::process::Command::new(crate::files::system(r"System32\reg.exe")).args(["query", key, "/s"]).creation_flags(NO_WINDOW).output();
    out.map(|o| registry(&String::from_utf8_lossy(&o.stdout))).unwrap_or_default().into_iter().filter_map(|(n, k)| session(&n, &k)).collect()
}

#[cfg(not(windows))]
fn putty() -> Vec<Profile> {
    let Some(home) = var("HOME") else { return vec![] };
    let mut out = vec![];
    for dir in [home.join(".putty/sessions"), var("XDG_CONFIG_HOME").unwrap_or_else(|| home.join(".config")).join("putty/sessions")] {
        for e in std::fs::read_dir(dir).into_iter().flatten().flatten() {
            let Ok(b) = std::fs::read(e.path()) else { continue };
            let keys = String::from_utf8_lossy(&b).lines().filter_map(|l| l.split_once('=')).map(|(k, v)| (k.into(), v.into())).collect();
            out.extend(session(&e.file_name().to_string_lossy(), &keys));
        }
    }
    out
}

/// L'uscita di `reg query /s`: una riga per chiave, e sotto i suoi valori rientrati.
#[cfg_attr(not(windows), allow(dead_code))]
fn registry(text: &str) -> Vec<(String, Keys)> {
    let mut out: Vec<(String, Keys)> = vec![];
    for l in text.lines() {
        if l.starts_with("HKEY_") {
            out.push((l.trim_end().rsplit('\\').next().unwrap_or_default().into(), Keys::new()));
        } else if let Some((_, keys)) = out.last_mut() {
            let mut it = l.trim().splitn(3, "    ").map(str::trim);
            if let (Some(k), Some(t)) = (it.next(), it.next()) {
                let v = it.next().unwrap_or_default();
                let v = match v.strip_prefix("0x").filter(|_| t == "REG_DWORD") {
                    Some(h) => u32::from_str_radix(h, 16).unwrap_or(0).to_string(),
                    None => v.into(),
                };
                keys.insert(k.into(), v);
            }
        }
    }
    out
}

/// Una sessione di PuTTY: gli stessi nomi nel registro di Windows e nei file altrove.
fn session(name: &str, k: &Keys) -> Option<Profile> {
    let get = |n: &str| k.get(n).map_or("", |v| v.trim());
    let name = percent(name);
    if name == "Default Settings" {
        return None;
    }
    let kind = match get("Protocol") {
        "ssh" | "" => Kind::Ssh,
        "telnet" => Kind::Telnet,
        "raw" => Kind::Raw,
        "serial" => Kind::Serial,
        _ => return None,
    };
    let mut p = Profile { name, ..Profile::of(kind) };
    if kind == Kind::Serial {
        p.device = get("SerialLine").into();
        p.baud = get("SerialSpeed").parse().unwrap_or(9600);
        return Some(p).filter(|p| !p.device.is_empty());
    }
    let host = get("HostName");
    let (user, host) = host.rsplit_once('@').unwrap_or(("", host));
    p.host = host.into();
    p.user = if user.is_empty() { get("UserName") } else { user }.into();
    p.port = get("PortNumber").parse().unwrap_or(p.port);
    p.key = get("PublicKeyFile").into();
    p.agent = get("AgentFwd") == "1";
    if let Some(s) = get("PingIntervalSecs").parse().ok().filter(|s| *s > 0) {
        p.keepalive = s;
    }
    // `L8080=host:80`, `4D1080=`: famiglia, verso e porta, poi la destinazione.
    for f in get("PortForwardings").split(',').filter(|f| !f.is_empty()) {
        let (from, to) = f.split_once('=').unwrap_or((f, ""));
        let from = from.trim_start_matches(['4', '6', 'A']);
        let kind = match from.chars().next() {
            Some('L') => ForwardKind::Local,
            Some('R') => ForwardKind::Remote,
            Some('D') => ForwardKind::Dynamic,
            _ => continue,
        };
        let (bind, port) = from[1..].rsplit_once(':').unwrap_or(("127.0.0.1", &from[1..]));
        let (target, target_port) = to.rsplit_once(':').unwrap_or(("", "0"));
        if let (Ok(port), Ok(target_port)) = (port.parse(), target_port.parse()) {
            p.forwards.push(Forward { kind, bind: bind.into(), port, target: target.into(), target_port });
        }
    }
    Some(p).filter(|p| !p.host.is_empty())
}

fn percent(s: &str) -> String {
    let (b, mut out, mut i) = (s.as_bytes(), vec![], 0);
    while i < b.len() {
        let hex = (b[i] == b'%').then(|| b.get(i + 1..i + 3)).flatten().and_then(|h| std::str::from_utf8(h).ok()).and_then(|h| u8::from_str_radix(h, 16).ok());
        out.push(hex.unwrap_or(b[i]));
        i += if hex.is_some() { 3 } else { 1 };
    }
    String::from_utf8_lossy(&out).into_owned()
}

fn tabby_file() -> Option<String> {
    let base = if cfg!(windows) {
        var("APPDATA")?
    } else if cfg!(target_os = "macos") {
        var("HOME")?.join("Library/Application Support")
    } else {
        var("XDG_CONFIG_HOME").or_else(|| Some(var("HOME")?.join(".config")))?
    };
    std::fs::read_to_string(base.join("tabby/config.yaml")).ok()
}

pub fn tabby(text: &str) -> Vec<Profile> {
    let Ok(docs) = YamlLoader::load_from_str(text) else { return vec![] };
    let Some(root) = docs.first() else { return vec![] };
    let list = |y: &Yaml| y.as_vec().cloned().unwrap_or_default();
    let text = |y: &Yaml| match y {
        Yaml::String(s) => s.clone(),
        Yaml::Integer(n) => n.to_string(),
        _ => String::new(),
    };
    let port = |y: &Yaml| y.as_i64().and_then(|n| u16::try_from(n).ok());
    let named: BTreeMap<String, String> = list(&root["groups"]).iter().map(|g| (text(&g["id"]), text(&g["name"]))).collect();
    let profiles = list(&root["profiles"]);
    let ids: BTreeMap<String, String> = profiles.iter().map(|p| (text(&p["id"]), text(&p["name"]))).collect();
    let mut out = vec![];
    for y in &profiles {
        let o = &y["options"];
        let kind = match y["type"].as_str().unwrap_or("") {
            "ssh" => Kind::Ssh,
            "telnet" => Kind::Telnet,
            "serial" => Kind::Serial,
            _ => continue,
        };
        let group = text(&y["group"]);
        let mut p = Profile { name: text(&y["name"]), group: named.get(&group).cloned().unwrap_or(group), ..Profile::of(kind) };
        if kind == Kind::Serial {
            p.device = text(&o["port"]);
            p.baud = o["baudrate"].as_i64().and_then(|n| u32::try_from(n).ok()).unwrap_or(9600);
        } else {
            p.host = text(&o["host"]);
            p.user = text(&o["user"]);
            p.port = port(&o["port"]).unwrap_or(p.port);
        }
        if kind == Kind::Ssh {
            p.auth = match o["auth"].as_str().unwrap_or("") {
                "password" => Auth::Password,
                "publicKey" => Auth::Key,
                "agent" => Auth::Agent,
                _ => Auth::Auto,
            };
            let key = list(&o["privateKeys"]).first().map(&text).unwrap_or_default();
            p.key = key.strip_prefix("file://").unwrap_or(&key).into();
            // Con «chiave» e nessuna chiave indicata Tabby prova quelle solite, come fa Automatica.
            if p.auth == Auth::Key && p.key.is_empty() {
                p.auth = Auth::Auto;
            }
            p.jump = ids.get(&text(&o["jumpHost"])).cloned().unwrap_or_default();
            p.agent = o["agentForward"].as_bool().unwrap_or(false);
            if let Some(ms) = o["keepaliveInterval"].as_i64().filter(|n| *n >= 1000) {
                p.keepalive = (ms / 1000).min(3600) as u32;
            }
            for f in list(&o["forwardedPorts"]) {
                let kind = match f["type"].as_str().unwrap_or("") {
                    "Local" => ForwardKind::Local,
                    "Remote" => ForwardKind::Remote,
                    "Dynamic" => ForwardKind::Dynamic,
                    _ => continue,
                };
                let Some(from) = port(&f["port"]) else { continue };
                let bind = Some(text(&f["host"])).filter(|h| !h.is_empty()).unwrap_or_else(|| "127.0.0.1".into());
                p.forwards.push(Forward { kind, bind, port: from, target: text(&f["targetAddress"]), target_port: port(&f["targetPort"]).unwrap_or(0) });
            }
        }
        for s in list(&o["scripts"]) {
            // Le espressioni regolari qui non ci sono: aspettare la cosa sbagliata è peggio che niente.
            if !s["isRegex"].as_bool().unwrap_or(false) {
                p.steps.push(Step { expect: text(&s["expect"]), send: text(&s["send"]) });
            }
        }
        if p.problem().is_none() {
            p.name = p.title();
            out.push(p);
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn putty_from_the_registry() {
        let text = "\r\nHKEY_CURRENT_USER\\Software\\SimonTatham\\PuTTY\\Sessions\\Default%20Settings\r\n    HostName    REG_SZ    \r\n\r\nHKEY_CURRENT_USER\\Software\\SimonTatham\\PuTTY\\Sessions\\Switch%20sede\r\n    HostName    REG_SZ    admin@192.0.2.9\r\n    Protocol    REG_SZ    ssh\r\n    PortNumber    REG_DWORD    0x8ae\r\n    AgentFwd    REG_DWORD    0x1\r\n    PortForwardings    REG_SZ    L8080=intranet:80,4D1080=,R0.0.0.0:9000=127.0.0.1:22\r\n\r\nHKEY_CURRENT_USER\\Software\\SimonTatham\\PuTTY\\Sessions\\console\r\n    Protocol    REG_SZ    serial\r\n    SerialLine    REG_SZ    COM3\r\n    SerialSpeed    REG_DWORD    0x1c200\r\n";
        let v: Vec<Profile> = registry(text).into_iter().filter_map(|(n, k)| session(&n, &k)).collect();
        assert_eq!(v.len(), 2);
        assert_eq!((v[0].name.as_str(), v[0].user.as_str(), v[0].host.as_str(), v[0].port, v[0].agent), ("Switch sede", "admin", "192.0.2.9", 2222, true));
        let f: Vec<_> = v[0].forwards.iter().map(|f| (f.kind, f.bind.as_str(), f.port, f.target_port)).collect();
        assert_eq!(f, [(ForwardKind::Local, "127.0.0.1", 8080, 80), (ForwardKind::Dynamic, "127.0.0.1", 1080, 0), (ForwardKind::Remote, "0.0.0.0", 9000, 22)]);
        assert_eq!((v[1].device.as_str(), v[1].baud), ("COM3", 115_200));
    }

    #[test]
    fn tabby_profiles() {
        let v = tabby(
            "groups:\n  - id: g1\n    name: Web\nprofiles:\n  - type: local\n    name: zsh\n  - id: ssh:custom:ponte\n    type: ssh\n    name: ponte\n    options:\n      host: 192.0.2.1\n      user: root\n  - id: ssh:custom:web\n    type: ssh\n    name: web01\n    group: g1\n    options:\n      host: 10.0.0.5\n      port: 2222\n      auth: publicKey\n      privateKeys:\n        - file:///home/x/.ssh/web\n      jumpHost: ssh:custom:ponte\n      keepaliveInterval: 5000\n      forwardedPorts:\n        - type: Local\n          host: 127.0.0.1\n          port: 8080\n          targetAddress: localhost\n          targetPort: 80\n      scripts:\n        - expect: 'login:'\n          send: root\n        - expect: '.*'\n          isRegex: true\n          send: x\n  - type: serial\n    name: com\n    options:\n      port: /dev/ttyUSB0\n      baudrate: 115200\n",
        );
        assert_eq!(v.iter().map(|p| p.name.as_str()).collect::<Vec<_>>(), ["ponte", "web01", "com"]);
        let w = &v[1];
        assert_eq!((w.group.as_str(), w.port, w.auth, w.key.as_str(), w.jump.as_str(), w.keepalive), ("Web", 2222, Auth::Key, "/home/x/.ssh/web", "ponte", 5));
        assert_eq!((w.forwards[0].target_port, w.steps.len()), (80, 1));
        assert_eq!(v[2].baud, 115_200);
        assert!(tabby("a: [").is_empty());
    }
}
