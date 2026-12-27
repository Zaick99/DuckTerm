//! Importa `~/.ssh/config`: gli host con un nome preciso, con le opzioni che DuckTerm conosce.

use crate::model::{Auth, Forward, ForwardKind, Kind, Profile, Way};

pub fn load() -> Vec<Profile> {
    let home = std::env::var_os(if cfg!(windows) { "USERPROFILE" } else { "HOME" });
    home.and_then(|h| std::fs::read_to_string(std::path::Path::new(&h).join(".ssh/config")).ok()).map(|t| parse(&t)).unwrap_or_default()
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
            "host" => blocks.push((v.split_whitespace().map(Into::into).collect(), vec![])),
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

fn glob(p: &str, s: &str) -> bool {
    fn go(p: &[u8], s: &[u8]) -> bool {
        match (p.first(), s.first()) {
            (None, None) => true,
            (Some(b'*'), _) => go(&p[1..], s) || (!s.is_empty() && go(p, &s[1..])),
            (Some(b'?'), Some(_)) => go(&p[1..], &s[1..]),
            (Some(a), Some(b)) if a == b => go(&p[1..], &s[1..]),
            _ => false,
        }
    }
    go(p.as_bytes(), s.as_bytes())
}

#[cfg(test)]
mod tests {
    use super::*;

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
