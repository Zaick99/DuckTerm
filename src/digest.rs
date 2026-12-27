//! Le risposte lunghe dette in poche righe: di `ip a` gli indirizzi, di una tabella di porte quelle
//! collegate. Ciò che non si riconosce resta com'è, e ciò che si mette da parte si conta sempre.

use std::net::{IpAddr, Ipv4Addr};

use unicode_width::UnicodeWidthStr;

use crate::lang::tr;
use crate::tf;

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Ink {
    /// Il testo della macchina, con i colori della console.
    Text,
    Dim,
    Good,
    Bad,
    Warn,
}

pub type Row = Vec<(Ink, String)>;

#[derive(Debug)]
pub struct Digest {
    pub rows: Vec<Row>,
    /// Le righe messe da parte, e come chiamarle.
    pub more: Option<(String, Vec<Row>)>,
    /// Non manca niente: il testo intero non direbbe altro.
    pub whole: bool,
}

pub fn digest(command: &str, text: &str) -> Option<Digest> {
    let words = plain(command)?;
    let w: Vec<&str> = words.iter().map(String::as_str).collect();
    let lines: Vec<&str> = text.lines().map(str::trim_end).collect();
    match w[0] {
        "ip" if !w.iter().any(|x| x.starts_with("-br") || x.starts_with("-j") || x.starts_with("-o")) => {
            w[1..].iter().find(|x| !x.starts_with('-')).filter(|x| "address".starts_with(**x) || **x == "addr")?;
            links(from_ip(&lines))
        }
        "ifconfig" => links(from_ifconfig(&lines)),
        "ipconfig" => links(from_ipconfig(&lines)),
        "ping" => ping(&lines),
        "systemctl" if w.contains(&"status") => units(&lines),
        "ss" | "netstat" if w[1..].iter().any(|x| x.starts_with('-') && !x.starts_with("--") && x.contains('l')) => listening(&lines),
        "docker" | "podman" if containers(&w[1..]) => docker(&lines),
        _ if says(&w, "show version") => facts(&lines),
        _ if says(&w, "show ip route") || says(&w, "show ipv6 route") => routes(&lines),
        // Il dettaglio di un vicino non è una tabella.
        "show" | "sh" if w.iter().any(|x| x.starts_with("det")) && !says(&w, "show switch") => None,
        _ => TABLES.iter().filter(|t| t.on.iter().any(|on| says(&w, on))).find_map(|t| table(t, &lines)),
    }
}

/// Le parole del comando, senza `sudo` e senza percorso. Un comando composto non si riassume:
/// chi lo scrive ha già scelto cosa vedere.
fn plain(command: &str) -> Option<Vec<String>> {
    if command.contains(['|', ';', '&', '>', '<', '`', '$', '\n']) {
        return None;
    }
    let all: Vec<String> = command.split_whitespace().map(str::to_string).collect();
    let at = all.iter().position(|w| !["sudo", "doas", "do"].contains(&w.as_str()))?;
    let mut w = all[at..].to_vec();
    w[0] = bare(&w[0]);
    Some(w)
}

fn bare(w: &str) -> String {
    let w = w.rsplit(['/', '\\']).next().unwrap_or(w).to_lowercase();
    w.strip_suffix(".exe").map(str::to_string).unwrap_or(w)
}

/// `sh ip int br` è `show ip interface brief`: gli apparati accettano le parole tronche.
fn says(w: &[&str], full: &str) -> bool {
    // Con il punto in fondo il comando deve finire lì.
    let end = full.ends_with('.');
    let full: Vec<&str> = full.trim_end_matches('.').split(' ').collect();
    let short = full[0] == "show";
    (w.len() == full.len() || !end && w.len() > full.len())
        && w.iter().zip(&full).all(|(a, b)| {
            let a = a.to_lowercase();
            a == *b || short && a.len() > 1 && b.starts_with(&a)
        })
}

/// Installa, avvia, copia: di questi conta l'esito, non ogni riga.
pub fn acts(command: &str) -> bool {
    let c = command.replace("&&", ";").replace("||", ";");
    if c.contains(['|', '\n', '`']) || c.contains("$(") {
        return false;
    }
    let mut one = false;
    for part in c.split(';').filter(|p| !p.trim().is_empty()) {
        let w: Vec<&str> = part.split_whitespace().skip_while(|w| ["sudo", "doas", "nohup", "env", "-E", "-n"].contains(w) || w.contains('=') && !w.starts_with('-')).collect();
        let Some(first) = w.first() else { return false };
        let sub = |all: &[&str]| w[1..].iter().any(|x| all.contains(x));
        let verb = w[1..].iter().find(|x| !x.starts_with('-')).copied().unwrap_or("");
        let run = match bare(first).as_str() {
            "cd" | "export" | "sleep" | "true" | "set" => continue,
            "apt" | "apt-get" | "dnf" | "yum" | "zypper" | "apk" | "snap" | "flatpak" | "brew" | "pip" | "pip3" | "npm" | "winget" | "choco" => [
                "update", "upgrade", "full-upgrade", "dist-upgrade", "install", "reinstall", "remove", "purge", "autoremove", "autoclean", "clean", "refresh", "add", "del", "ci",
                "uninstall", "dup", "distro-sync", "makecache",
            ]
            .contains(&verb),
            "pacman" => w.get(1).is_some_and(|x| x.starts_with("-S") && !x.contains(['s', 'i', 'l']) || x.starts_with("-R") || x.starts_with("-U")),
            "dpkg" => sub(&["-i", "--configure", "-r", "-P"]),
            "systemctl" | "service" | "rc-service" => {
                sub(&["start", "stop", "restart", "reload", "enable", "disable", "daemon-reload", "mask", "unmask", "try-restart", "reload-or-restart", "reset-failed"])
            }
            "docker" | "podman" | "docker-compose" => sub(&["pull", "push", "start", "stop", "restart", "rm", "rmi", "build", "up", "down", "prune", "kill"]),
            "qm" | "pct" => ["start", "stop", "shutdown", "reboot", "reset", "suspend", "resume", "migrate", "clone", "snapshot", "delsnapshot", "rollback", "set", "destroy"].contains(&verb),
            "git" => ["pull", "push", "clone", "fetch", "checkout", "switch", "merge", "reset"].contains(&verb),
            "kubectl" | "helm" => ["apply", "delete", "scale", "rollout", "cordon", "uncordon", "drain", "upgrade", "install", "uninstall"].contains(&verb),
            "write" | "wr" => true,
            "copy" => w.len() > 2,
            "make" | "rsync" | "wget" | "update-grub" | "update-initramfs" | "pveupgrade" | "mkdir" | "chmod" | "chown" | "cp" | "mv" | "rm" | "ln" | "touch" | "useradd"
            | "usermod" | "userdel" | "groupadd" | "reload" | "reboot" => true,
            _ => false,
        };
        if !run {
            return false;
        }
        one = true;
    }
    one
}

/// La riga che dice com'è andata: quella dei pacchetti, o l'ultima.
pub fn result(lines: &[&str]) -> Option<usize> {
    const SAYS: &[&str] = &[
        " upgraded, ", "can be upgraded", "up to date", " aggiornati, ", "possibile aggiornare", "sono aggiornati", " actualizados, ", " mis à jour, ", " aktualisiert, ", " atualizados, ",
        "complete!", "completato!", "nothing to do", "nessuna operazione", "there is nothing to do", "successfully installed", "requirement already satisfied", "already up to date",
        "[ok]", "copy completed", "total size is",
    ];
    const NOISE: &[&str] = &["processing triggers", "elaborazione dei trigger", "n: ", "w: ", "no services need", "no containers need", "no user sessions", "no vm guests", "running kernel", "scanning "];
    let low: Vec<String> = lines.iter().map(|l| l.trim().to_lowercase()).collect();
    let full = |i: &usize| !low[*i].is_empty();
    (0..low.len())
        .rev()
        .find(|i| SAYS.iter().any(|s| low[*i].contains(s)))
        .or_else(|| (0..low.len()).rev().filter(full).find(|i| !NOISE.iter().any(|s| low[*i].starts_with(s))))
        .or_else(|| (0..low.len()).rev().find(full))
}

/// Fra le righe di errore, quella che dice il perché.
pub fn reason(lines: &[&str], errors: &[usize]) -> Option<usize> {
    const WHY: &[&str] = &[
        "no space left", "could not get lock", "permission denied", "permesso negato", "not permitted", "no such file", "file o directory non", "not found", "non trovato", "unable to locate package",
        "could not resolve", "name resolution", "refused", "timed out", "no route to host", "read-only file system", "out of memory", "cannot allocate", "unmet dependencies", "invalid input",
        "incomplete command", "ambiguous command", "failed because", "port is already allocated", "address already in use",
    ];
    let why = |i: &&usize| lines.get(**i).is_some_and(|l| WHY.iter().any(|w| l.to_lowercase().contains(w)));
    errors.iter().find(why).or(errors.first()).copied()
}

fn dot(ink: Ink) -> (Ink, String) {
    (ink, "● ".into())
}

fn fit(t: &str, n: usize) -> String {
    format!("{t}{}", " ".repeat(n.saturating_sub(t.width())))
}

// ---- interfacce e indirizzi ----

#[derive(Default)]
struct Link {
    name: String,
    up: bool,
    ips: Vec<String>,
    /// Il ponte o il gruppo di cui fa parte.
    master: String,
    note: String,
}

fn own(ip: &str) -> bool {
    match ip.split(['/', '%']).next().unwrap_or("").parse::<IpAddr>() {
        Ok(IpAddr::V4(a)) => !a.is_loopback() && !a.is_unspecified(),
        Ok(IpAddr::V6(a)) => !a.is_loopback() && a.segments()[0] & 0xffc0 != 0xfe80,
        Err(_) => false,
    }
}

/// Le interfacce che sul nodo esistono solo per le macchine virtuali.
fn guest(name: &str) -> bool {
    ["tap", "veth", "fwbr", "fwpr", "fwln", "vnet"].iter().any(|p| name.starts_with(p))
}

fn links(list: Vec<Link>) -> Option<Digest> {
    if list.is_empty() {
        return None;
    }
    let (with, without): (Vec<&Link>, Vec<&Link>) = list.iter().partition(|l| l.ips.iter().any(|i| own(i)));
    let wide = with.iter().map(|l| l.name.width()).max().unwrap_or(0).min(24) + 2;
    let wip = with.iter().flat_map(|l| &l.ips).filter(|i| own(i)).map(|i| i.width()).max().unwrap_or(0).min(28) + 2;
    let mut rows = vec![];
    for l in &with {
        let ports: Vec<&str> = list.iter().filter(|p| p.master == l.name && !guest(&p.name)).map(|p| p.name.as_str()).collect();
        let vlan = l.name.rsplit_once('.').filter(|(_, n)| !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit())).map(|(_, n)| format!("vlan {n}"));
        let mut note: Vec<String> = [Some(l.note.clone()), vlan, Some(ports.join(" ")), (!l.up).then(|| tr("giù").to_string())].into_iter().flatten().collect();
        note.retain(|n| !n.is_empty());
        for (i, ip) in l.ips.iter().filter(|i| own(i)).enumerate() {
            let mut r = if i == 0 { vec![dot(if l.up { Ink::Good } else { Ink::Bad }), (Ink::Text, fit(&l.name, wide))] } else { vec![(Ink::Text, " ".repeat(wide + 2))] };
            r.push((Ink::Text, fit(ip, if i == 0 && !note.is_empty() { wip } else { 0 })));
            if i == 0 && !note.is_empty() {
                r.push((Ink::Dim, note.join(" · ")));
            }
            rows.push(r);
        }
    }
    let wide = without.iter().map(|l| l.name.width()).max().unwrap_or(0) + 2;
    let rest = without.iter().map(|l| {
        let tail = [l.ips.join(" "), l.master.clone()].into_iter().filter(|t| !t.is_empty()).collect::<Vec<_>>().join(" · ");
        vec![dot(if l.up { Ink::Good } else { Ink::Dim }), (Ink::Text, fit(&l.name, wide)), (Ink::Dim, tail)]
    });
    let more = (!without.is_empty()).then(|| (tf!("{} senza IP: {}", without.len(), kinds(&without)), rest.collect()));
    Some(Digest { rows, more, whole: false })
}

/// `21 tap, 14 veth, lo`.
fn kinds(list: &[&Link]) -> String {
    let mut all: Vec<(String, usize, &str)> = vec![];
    for l in list {
        let k: String = if l.name.starts_with("fw") && guest(&l.name) { "fwbr/fwpr/fwln".into() } else { l.name.chars().take_while(|c| c.is_alphabetic()).collect() };
        match all.iter_mut().find(|a| a.0 == k) {
            Some(a) => a.1 += 1,
            None => all.push((k, 1, &l.name)),
        }
    }
    all.sort_by_key(|a| std::cmp::Reverse(a.1));
    let mut out: Vec<String> = all.iter().take(5).map(|(k, n, name)| if *n == 1 { name.to_string() } else { format!("{n} {k}") }).collect();
    if all.len() > 5 {
        out.push("…".into());
    }
    out.join(", ")
}

fn after<'a>(l: &'a str, key: &str) -> Option<&'a str> {
    let mut w = l.split_whitespace();
    w.find(|x| *x == key)?;
    w.next()
}

/// `2: vmbr0: <BROADCAST,UP,LOWER_UP> mtu 1500 …`, poi le righe rientrate.
fn from_ip(lines: &[&str]) -> Vec<Link> {
    let mut out: Vec<Link> = vec![];
    for l in lines {
        if let Some((n, rest)) = l.split_once(": ").filter(|(n, r)| !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit()) && r.contains('<')) {
            let _ = n;
            let name = rest.split([':', '@']).next().unwrap_or("").to_string();
            let flags: Vec<&str> = rest.split(['<', '>']).nth(1).unwrap_or("").split(',').collect();
            let up = flags.contains(&"UP") && !flags.contains(&"NO-CARRIER") && after(rest, "state") != Some("DOWN");
            out.push(Link { name, up, master: after(rest, "master").unwrap_or("").into(), ..Default::default() });
        } else if let Some(k) = out.last_mut() {
            if let Some(ip) = after(l, "inet").or_else(|| after(l, "inet6")) {
                k.ips.push(ip.into());
            }
        }
    }
    out
}

fn prefix(mask: &str) -> Option<u32> {
    let m = match mask.strip_prefix("0x") {
        Some(h) => u32::from_str_radix(h, 16).ok()?,
        None => mask.parse::<Ipv4Addr>().ok()?.into(),
    };
    (m.leading_ones() + m.trailing_zeros() >= 32).then(|| m.leading_ones())
}

/// Linux vecchio e nuovo, macOS, BusyBox.
fn from_ifconfig(lines: &[&str]) -> Vec<Link> {
    let mut out: Vec<Link> = vec![];
    for l in lines.iter().filter(|l| !l.is_empty()) {
        if !l.starts_with([' ', '\t']) {
            let name = l.split_whitespace().next().unwrap_or("").trim_end_matches(':').to_string();
            let flags = l.split(['<', '>']).nth(1).unwrap_or("");
            out.push(Link { name, up: flags.split(',').any(|f| f == "RUNNING"), ..Default::default() });
            continue;
        }
        let Some(k) = out.last_mut() else { return vec![] };
        let t = l.trim();
        if t.split_whitespace().any(|w| w == "RUNNING") && t.contains("MTU") {
            k.up = true;
        }
        if t == "status: inactive" {
            k.up = false;
        }
        if let Some(rest) = t.strip_prefix("inet6 ") {
            let ip = rest.trim_start_matches("addr:").split_whitespace().next().unwrap_or("");
            let len = after(rest, "prefixlen").map(|n| format!("/{n}")).unwrap_or_default();
            k.ips.push(format!("{ip}{len}"));
        } else if let Some(rest) = t.strip_prefix("inet ") {
            let ip = rest.trim_start_matches("addr:").split_whitespace().next().unwrap_or("");
            let mask = after(rest, "netmask").or_else(|| rest.split("Mask:").nth(1).map(str::trim)).and_then(prefix);
            k.ips.push(format!("{ip}{}", mask.map(|n| format!("/{n}")).unwrap_or_default()));
        }
    }
    out
}

/// Windows, in qualunque lingua: contano la forma e i valori.
fn from_ipconfig(lines: &[&str]) -> Vec<Link> {
    let mut out: Vec<Link> = vec![];
    let mut route = false;
    for l in lines.iter().filter(|l| !l.trim().is_empty()) {
        if !l.starts_with(' ') {
            if let Some(n) = l.strip_suffix(':') {
                out.push(Link { name: n.trim().into(), up: true, ..Default::default() });
            }
            continue;
        }
        let Some(k) = out.last_mut() else { continue };
        let (key, value) = l.split_once(" : ").or_else(|| l.split_once(". :")).unwrap_or(("", l));
        let key = key.to_lowercase();
        let ip = value.trim().split(['(', '%']).next().unwrap_or("").trim();
        if !key.is_empty() {
            route = key.contains("gateway") || key.contains("passerelle") || key.contains("puerta de enlace");
        }
        if key.contains("ipv4") || key.contains("ipv6") {
            k.ips.push(ip.into());
        } else if key.contains("mas") && let Some(n) = prefix(ip) {
            if let Some(last) = k.ips.last_mut().filter(|i| !i.contains('/')) {
                *last += &format!("/{n}");
            }
        } else if route && ip.parse::<Ipv4Addr>().is_ok() {
            k.note = format!("gw {ip}");
        }
    }
    // La prima sezione di `/all` è il computer, non una scheda.
    out.retain(|l| !l.name.is_empty());
    out
}

// ---- un comando, una forma ----

/// Le righe scelte così come sono, senza rientro.
fn picked(lines: &[&str], which: &[usize]) -> Option<Digest> {
    let rows: Vec<Row> = which.iter().map(|i| vec![(Ink::Text, lines[*i].trim().to_string())]).collect();
    (!rows.is_empty()).then_some(Digest { rows, more: None, whole: false })
}

fn ping(lines: &[&str]) -> Option<Digest> {
    let low: Vec<String> = lines.iter().map(|l| l.to_lowercase()).collect();
    let end = low.iter().position(|l| l.contains("packet loss") || l.contains("success rate is") || l.contains("% loss") || l.contains("% persi") || l.contains("(0%"))?;
    let time = (end..low.len()).find(|i| *i > end && (low[*i].contains("min/avg") || low[*i].contains("average =") || low[*i].contains("medio =")));
    let number = |l: &str| -> Option<u32> {
        let at = l.find('%').or_else(|| l.find(" percent"))?;
        let d: String = l[..at].chars().rev().take_while(|c| c.is_ascii_digit() || *c == '.').collect::<Vec<_>>().into_iter().rev().collect();
        d.parse::<f32>().ok().map(|n| n as u32)
    };
    let lost = number(&low[end]).map(|n| if low[end].contains("success") { 100 - n.min(100) } else { n })?;
    let ink = match lost {
        0 => Ink::Good,
        100.. => Ink::Bad,
        _ => Ink::Warn,
    };
    let mut d = picked(lines, &[Some(end), time].into_iter().flatten().collect::<Vec<_>>())?;
    d.rows[0].insert(0, dot(ink));
    if let Some(r) = d.rows.get_mut(1) {
        r.insert(0, (Ink::Text, "  ".into()));
    }
    Some(d)
}

/// `systemctl status`: ogni servizio, come sta, e se non va le sue ultime parole.
fn units(lines: &[&str]) -> Option<Digest> {
    let mut rows = vec![];
    let heads: Vec<usize> = (0..lines.len()).filter(|i| lines[*i].starts_with(['●', '○', '×', '*', '↻'])).collect();
    for (n, h) in heads.iter().enumerate() {
        let part = &lines[*h..heads.get(n + 1).copied().unwrap_or(lines.len())];
        let Some(state) = part.iter().find_map(|l| l.trim().strip_prefix("Active: ")) else { continue };
        let name = lines[*h].split_whitespace().nth(1).unwrap_or("");
        let ink = match state.split_whitespace().next() {
            Some("active") => Ink::Good,
            Some("failed") => Ink::Bad,
            Some("inactive") => Ink::Dim,
            _ => Ink::Warn,
        };
        rows.push(vec![dot(ink), (Ink::Text, format!("{name}  {state}"))]);
        if ink == Ink::Bad || ink == Ink::Warn {
            let log: Vec<&&str> = part.iter().filter(|l| l.contains("]: ")).collect();
            rows.extend(log.iter().rev().take(4).rev().map(|l| vec![(Ink::Text, format!("  {l}"))]));
        }
    }
    (!rows.is_empty()).then_some(Digest { rows, more: None, whole: false })
}

/// Porte in ascolto: protocollo, indirizzo, programma.
fn listening(lines: &[&str]) -> Option<Digest> {
    let ss = lines.iter().any(|l| l.contains("Recv-Q") && !l.contains("Proto"));
    let mut list: Vec<[String; 3]> = vec![];
    for l in lines {
        let w: Vec<&str> = l.split_whitespace().collect();
        let proto = w.first().copied().unwrap_or("");
        if !["tcp", "udp", "tcp6", "udp6"].contains(&proto) || w.len() < 5 {
            // Una colonna in meno se si è chiesto un protocollo solo: allora si lascia com'è.
            if ss && proto == "LISTEN" {
                return None;
            }
            continue;
        }
        let program = if ss {
            l.split("((\"").nth(1).and_then(|t| t.split('"').next()).unwrap_or("")
        } else {
            w.iter().skip(5).find_map(|x| x.split_once('/').filter(|(p, _)| p.bytes().all(|b| b.is_ascii_digit())).map(|(_, n)| n.trim_end_matches(':'))).unwrap_or("")
        };
        let row = [proto.to_string(), w[if ss { 4 } else { 3 }].to_string(), program.to_string()];
        if !list.contains(&row) {
            list.push(row);
        }
    }
    let wide = list.iter().map(|r| r[1].width()).max()? + 2;
    let rows = list.into_iter().map(|[p, a, n]| vec![(Ink::Dim, fit(&p, 6)), (Ink::Text, fit(&a, wide)), (Ink::Text, n)]).collect();
    Some(Digest { rows, more: None, whole: false })
}

fn containers(w: &[&str]) -> bool {
    let w: Vec<&&str> = w.iter().filter(|x| **x != "container" && **x != "compose").collect();
    w.first().is_some_and(|x| **x == "ps" || **x == "ls") && !w.iter().any(|x| x.starts_with("--format") || **x == "-q" || **x == "-aq")
}

fn docker(lines: &[&str]) -> Option<Digest> {
    let at = lines.iter().position(|l| l.contains("IMAGE") && l.contains("STATUS"))?;
    let head = lines[at];
    let of = |l: &str, k: &str| cell(l, head, k).map(|c| c.trim().to_string()).unwrap_or_default();
    let name = if head.contains("NAMES") { "NAMES" } else { "NAME" };
    let list: Vec<[String; 4]> = lines[at + 1..].iter().filter(|l| !l.is_empty()).map(|l| [of(l, name), of(l, "STATUS"), of(l, "IMAGE"), of(l, "PORTS")]).collect();
    let wide = |i: usize| list.iter().map(|r| r[i].width()).max().unwrap_or(0) + 2;
    let (a, b, c) = (wide(0), wide(1), wide(2));
    let rows = list
        .iter()
        .map(|[name, state, image, ports]| {
            let ink = match state.as_str() {
                s if s.contains("unhealthy") => Ink::Bad,
                s if s.starts_with("Exited") => if ["(0)", "(137)", "(143)"].iter().any(|k| s.contains(k)) { Ink::Dim } else { Ink::Bad },
                s if s.contains("Paused") || s.contains("starting") => Ink::Warn,
                s => health(s).unwrap_or(Ink::Dim),
            };
            // Le stesse porte su IPv6 non aggiungono niente.
            let ports: Vec<&str> = ports.split(", ").filter(|p| !p.starts_with("[::]") && !p.starts_with(":::")).collect();
            vec![dot(ink), (Ink::Text, fit(name, a)), (Ink::Text, fit(state, b)), (Ink::Dim, fit(image, c)), (Ink::Text, ports.join(", "))]
        })
        .collect::<Vec<_>>();
    (!rows.is_empty()).then_some(Digest { rows, more: None, whole: false })
}

/// `show version`: cos'è, che versione, da quanto è acceso, il numero di serie.
fn facts(lines: &[&str]) -> Option<Digest> {
    let low: Vec<String> = lines.iter().map(|l| l.trim().to_lowercase()).collect();
    let one = |f: &dyn Fn(&str) -> bool| low.iter().position(|l| f(l));
    let mut at: Vec<usize> = [
        one(&|l| l.contains("version") && !l.contains("rom") && !l.contains("license") && l.bytes().any(|b| b.is_ascii_digit())),
        one(&|l| l.starts_with("nxos: version") || l.starts_with("software version") || l.starts_with("system: ")),
        one(&|l| l.starts_with("cisco ") && (l.contains("processor") || l.contains("chassis"))),
        one(&|l| l.starts_with("machine model") || l.starts_with("model num") || l.starts_with("hw model")),
        one(&|l| l.contains("uptime is") || l.starts_with("up time") || l.starts_with("uptime")),
        one(&|l| l.contains("returned to rom by") || l.starts_with("last reload reason") || l.starts_with("reboot time and cause")),
        one(&|l| l.contains("serial n") || l.starts_with("processor board id") || l.starts_with("hw s/n")),
    ]
    .into_iter()
    .flatten()
    .collect();
    at.sort_unstable();
    at.dedup();
    if at.len() < 2 { None } else { picked(lines, &at) }
}

/// La tabella delle rotte senza la legenda delle sigle.
fn routes(lines: &[&str]) -> Option<Digest> {
    let mut legend = false;
    let mut rows: Vec<Row> = vec![];
    let mut found = false;
    for l in lines {
        legend = !l.trim().is_empty() && (legend || l.trim_start().starts_with("Codes:"));
        found |= legend;
        if !legend && !l.trim().is_empty() {
            rows.push(vec![(Ink::Text, l.to_string())]);
        }
    }
    (found && !rows.is_empty()).then_some(Digest { rows, more: None, whole: false })
}

// ---- tabelle ----

/// Cosa fare di una riga: il suo punto, e se si può mettere da parte.
type Judge = fn(&str, &str) -> (Option<Ink>, bool);

struct Table {
    on: &'static [&'static str],
    /// Le parole che l'intestazione deve avere.
    head: &'static [&'static str],
    judge: Judge,
    /// Come si chiamano, contate, le righe da parte.
    rest: fn(usize) -> String,
    /// Da una riga che comincia così in poi c'è una legenda, o un'altra tabella.
    stop: &'static [&'static str],
}

const NONE: (Option<Ink>, bool) = (None, false);

const TABLES: &[Table] = &[
    Table { on: &["show ip interface brief", "show interfaces."], head: &["Interface", "IP"], judge: address, rest: |n| tf!("{} senza IP", n), stop: &[] },
    Table {
        on: &["show interfaces status", "show interface brief", "show interfaces brief", "show interface status", "show interfaces description", "show interface description"],
        head: &["Port", "Status"],
        judge: port,
        rest: |n| tf!("{} senza collegamento", n),
        stop: &[],
    },
    Table { on: &["show interfaces description", "show interface description", "show interfaces status"], head: &["Interface", "Status"], judge: port, rest: |n| tf!("{} senza collegamento", n), stop: &[] },
    Table { on: &["show interfaces status"], head: &["Port", "State"], judge: port, rest: |n| tf!("{} senza collegamento", n), stop: &[] },
    Table { on: &["swctrl port show"], head: &["Port", "Link", "Rate"], judge: unifi, rest: |n| tf!("{} senza collegamento", n), stop: &[] },
    Table { on: &["show vlan"], head: &["VLAN", "Name"], judge: vlan, rest: |n| tf!("{} non usate", n), stop: &["VLAN Type", "Remote SPAN", "Primary"] },
    Table { on: &["show mac address-table", "show mac-address-table", "show mac-address", "show mac-addr-table"], head: &["Mac Address", "Type"], judge: mac, rest: |n| tf!("{} di sistema", n), stop: &[] },
    Table { on: &["show mac-address", "swctrl mac show"], head: &["Mac", "Port"], judge: |_, _| NONE, rest: |_| String::new(), stop: &[] },
    Table { on: &["show cdp neighbors"], head: &["Device ID", "Port ID"], judge: |_, _| NONE, rest: |_| String::new(), stop: &[] },
    Table { on: &["show lldp neighbors"], head: &["Device ID", "Port ID"], judge: |_, _| NONE, rest: |_| String::new(), stop: &[] },
    Table { on: &["show lldp neighbor-info", "show lldp neighbors"], head: &["LOCAL-PORT", "CHASSIS-ID"], judge: |_, _| NONE, rest: |_| String::new(), stop: &[] },
    Table { on: &["show lldp info remote-device"], head: &["LocalPort", "ChassisId"], judge: |_, _| NONE, rest: |_| String::new(), stop: &[] },
    Table { on: &["show power inline"], head: &["Interface", "Oper"], judge: power, rest: |n| tf!("{} senza alimentazione", n), stop: &[] },
    Table { on: &["show etherchannel summary", "show port-channel summary"], head: &["Group", "Ports"], judge: channel, rest: |_| String::new(), stop: &[] },
    Table { on: &["show ip bgp summary", "show bgp summary", "show bgp ipv4 unicast summary"], head: &["Neighbor", "State"], judge: bgp, rest: |_| String::new(), stop: &[] },
    Table { on: &["show ip ospf neighbor"], head: &["Neighbor ID", "State"], judge: ospf, rest: |_| String::new(), stop: &[] },
    Table { on: &["show switch"], head: &["State"], judge: |l, h| (cell(l, h, "State").and_then(health), false), rest: |_| String::new(), stop: &[] },
    Table { on: &["show ap database"], head: &["Status", "AP Type"], judge: status, rest: |_| String::new(), stop: &["Flags:"] },
    Table { on: &["df"], head: &["Filesystem", "%"], judge: disk, rest: |n| tf!("{} di sistema", n), stop: &[] },
    Table { on: &["df"], head: &["File system", "%"], judge: disk, rest: |n| tf!("{} di sistema", n), stop: &[] },
    Table { on: &["lsblk"], head: &["NAME", "SIZE"], judge: |l, _| (None, l.starts_with("loop")), rest: |n| tf!("{} di sistema", n), stop: &[] },
    Table { on: &["qm list", "pct list", "pvesm status", "vzlist", "kubectl get"], head: &["STATUS"], judge: status, rest: |_| String::new(), stop: &[] },
    Table { on: &["zpool list"], head: &["NAME", "HEALTH"], judge: |l, h| (cell(l, h, "HEALTH").and_then(health), false), rest: |_| String::new(), stop: &[] },
    Table { on: &["virsh list", "nmcli device"], head: &["STATE"], judge: |l, h| (cell(l, h, "STATE").and_then(health), false), rest: |_| String::new(), stop: &[] },
    Table { on: &["systemctl list-units", "systemctl --failed", "systemctl"], head: &["UNIT", "ACTIVE", "SUB"], judge: unit, rest: |n| tf!("{} non in esecuzione", n), stop: &["LOAD ", "Legend:"] },
];

/// Il pezzo di riga sotto una colonna; le parole a cavallo del bordo restano intere.
fn cell<'a>(line: &'a str, head: &str, name: &str) -> Option<&'a str> {
    let from = head.to_ascii_lowercase().find(&name.to_ascii_lowercase())?;
    let col = head[..from].chars().count();
    // Dall'inizio della parola: `Oper` può stare dentro altro solo se la colonna è quella.
    let rest = &head[from..];
    let word = rest.find("  ").unwrap_or_else(|| name.len() + rest[name.len()..].find(' ').unwrap_or(rest.len() - name.len()));
    let word = word.max(name.len());
    let next = rest[word..].find(|c: char| c != ' ').map(|n| col + rest[..word + n].chars().count());
    let at = |n: usize| line.char_indices().nth(n).map_or(line.len(), |(i, _)| i);
    let (mut a, mut b) = (at(col), next.map_or(line.len(), at));
    while a > 0 && a < line.len() && !line[..a].ends_with(' ') && !line[a..].starts_with(' ') {
        a = line[..a].char_indices().last().map_or(0, |(i, _)| i);
    }
    while b > a && b < line.len() && !line[..b].ends_with(' ') && !line[b..].starts_with(' ') {
        b = line[..b].char_indices().last().map_or(a, |(i, _)| i);
    }
    Some(line[a.min(b)..b].trim()).filter(|c| !c.is_empty())
}

/// Come sta, da una parola.
fn health(state: &str) -> Option<Ink> {
    let s = state.trim().to_lowercase();
    let any = |k: &[&str]| k.iter().any(|w| s.contains(w));
    let start = |k: &[&str]| k.iter().any(|w| s.starts_with(w));
    if any(&["err", "fail", "crash", "unhealthy", "fault", "suspend", "evicted", "oom", "degraded", "offline", "unavail", "backoff", "notready", "mismatch"]) {
        Some(Ink::Bad)
    } else if start(&["up", "connected", "active", "running", "ready", "online", "ok", "on", "healthy", "full", "bound", "act/", "available", "powered-up", "standby", "ha-standby"]) {
        Some(Ink::Good)
    } else if start(&["pending", "restarting", "paused", "containercreating", "init", "terminating", "progressing", "waiting"]) {
        Some(Ink::Warn)
    } else if start(&["down", "notconn", "disabled", "stopped", "exited", "inactive", "off", "xcvr", "sfp", "admin", "deleted", "shut", "created", "completed", "succeeded", "disconnected", "unmanaged", "detach"]) {
        Some(Ink::Dim)
    } else {
        None
    }
}

fn status(l: &str, head: &str) -> (Option<Ink>, bool) {
    (cell(l, head, "Status").and_then(health), false)
}

fn port(l: &str, head: &str) -> (Option<Ink>, bool) {
    let key = if head.contains("Status") { "Status" } else { "State" };
    let of = |k| cell(l, head, k).and_then(health);
    // `up` con il protocollo giù non è collegata.
    let ink = match (of(key), head.contains("Protocol").then(|| of("Protocol")).flatten()) {
        (Some(Ink::Good), Some(Ink::Dim)) => Some(Ink::Warn),
        (ink, _) => ink,
    };
    (ink, ink == Some(Ink::Dim))
}

fn unifi(l: &str, _: &str) -> (Option<Ink>, bool) {
    match l.split_whitespace().find(|w| w.len() == 3 && w.as_bytes()[1] == b'/') {
        Some("U/U") if l.contains("blocking") || l.contains("discarding") => (Some(Ink::Warn), false),
        Some("U/U") => (Some(Ink::Good), false),
        Some("U/D" | "D/D" | "D/U") => (Some(Ink::Dim), true),
        _ => NONE,
    }
}

fn address(l: &str, _: &str) -> (Option<Ink>, bool) {
    if !l.split_whitespace().any(|w| own(w)) {
        return (None, true);
    }
    let down = l.split([' ', '/', '-']).any(|w| ["down", "D", "A"].contains(&w));
    (Some(if down { Ink::Bad } else { Ink::Good }), false)
}

fn vlan(l: &str, _: &str) -> (Option<Ink>, bool) {
    if l.contains("act/unsup") { (None, true) } else if l.contains(" suspended") { (Some(Ink::Warn), false) } else { NONE }
}

fn mac(l: &str, _: &str) -> (Option<Ink>, bool) {
    (None, l.split_whitespace().any(|w| ["cpu", "router", "switch", "sup-eth1(r)"].contains(&w.to_lowercase().as_str())))
}

fn power(l: &str, head: &str) -> (Option<Ink>, bool) {
    if !l.split_whitespace().next().unwrap_or("").contains('/') {
        return NONE;
    }
    let ink = cell(l, head, "Oper").and_then(health);
    (ink, ink == Some(Ink::Dim))
}

fn channel(l: &str, _: &str) -> (Option<Ink>, bool) {
    // `Po1(SU)`: in uso. `(SD)` è giù, e fra le porte `(P)` è l'unica che lavora.
    let mut flags = l.split('(').skip(1).filter_map(|t| t.split(')').next());
    let Some(po) = flags.next() else { return NONE };
    let bad = flags.any(|f| f.chars().any(|c| "DsIuf".contains(c)));
    (Some(if po.contains('D') { Ink::Bad } else if bad { Ink::Warn } else { Ink::Good }), false)
}

fn peer(l: &str) -> bool {
    l.split_whitespace().next().is_some_and(|w| w.trim_start_matches('*').parse::<IpAddr>().is_ok())
}

fn bgp(l: &str, _: &str) -> (Option<Ink>, bool) {
    let last = l.split_whitespace().last().unwrap_or("");
    if !peer(l) {
        return NONE;
    }
    let ink = if last.bytes().all(|b| b.is_ascii_digit()) || last == "Established" { Ink::Good } else if l.contains("Admin") { Ink::Dim } else { Ink::Bad };
    (Some(ink), false)
}

fn ospf(l: &str, _: &str) -> (Option<Ink>, bool) {
    if !peer(l) {
        return NONE;
    }
    (Some(if l.contains("FULL") || l.contains("2WAY") { Ink::Good } else { Ink::Warn }), false)
}

fn disk(l: &str, _: &str) -> (Option<Ink>, bool) {
    if ["tmpfs", "devtmpfs", "udev", "overlay", "shm", "/dev/loop", "efivarfs", "none", "devfs", "map "].iter().any(|k| l.starts_with(k)) {
        return (None, true);
    }
    let used = l.split_whitespace().find_map(|w| w.strip_suffix('%')).and_then(|n| n.parse::<u32>().ok());
    (used.map(|n| if n >= 90 { Ink::Bad } else if n >= 80 { Ink::Warn } else { Ink::Good }), false)
}

fn unit(l: &str, _: &str) -> (Option<Ink>, bool) {
    let w: Vec<&str> = l.split_whitespace().collect();
    if w.contains(&"failed") {
        return (Some(Ink::Bad), false);
    }
    if w.contains(&"running") { (Some(Ink::Good), false) } else { (Some(Ink::Dim), true) }
}

fn rule(l: &str) -> bool {
    let t = l.trim();
    t.len() > 2 && t.chars().all(|c| "-=+|_ ".contains(c)) && t.contains(['-', '=', '_'])
}

/// La seconda colonna comincia dove dice l'intestazione.
fn lined(l: &str, head: &str) -> bool {
    let h = head.trim_start();
    let first = head.len() - h.len();
    let Some(n) = h.find("  ").map(|n| first + n) else { return false };
    let col = n + head[n..].len() - head[n..].trim_start().len();
    l.is_char_boundary(col.min(l.len())) && l.len() > col && l[..col].ends_with(' ') && !l[col..].starts_with(' ')
}

fn table(t: &Table, lines: &[&str]) -> Option<Digest> {
    let is_head = |l: &str| {
        let low = l.to_ascii_lowercase();
        // Più colonne: una frase che nomina le stesse parole non è l'intestazione.
        l.trim().contains("  ") && t.head.iter().all(|h| low.contains(&h.to_ascii_lowercase()))
    };
    let start = lines.iter().position(|l| is_head(l) && !l.contains(": ") && !l.ends_with(':'))?;
    let mut out: Vec<(bool, Option<Ink>, &str, bool)> = vec![];
    let (mut head, mut skip, mut aside, mut gap) = (lines[start], 0, false, false);
    let mut dropped = lines[..start].iter().any(|l| !l.trim().is_empty() && !rule(l));
    for i in start..lines.len() {
        let l = lines[i];
        if l.trim().is_empty() || rule(l) {
            gap |= l.trim().is_empty() && i > start + 1;
            continue;
        }
        if t.stop.iter().any(|s| l.trim_start().starts_with(s)) {
            dropped = true;
            break;
        }
        if i < skip {
            continue;
        }
        if is_head(l) {
            // Un'intestazione può avere una seconda riga, fino al tratteggio.
            head = l;
            if let Some(n) = (1..3).find(|n| lines.get(i + n).is_some_and(|l| rule(l))) {
                skip = i + n;
            }
            if out.last().is_some_and(|r| r.0) {
                out.pop();
            }
            out.push((true, None, l, false));
            (aside, gap) = (false, false);
            continue;
        }
        // La seconda riga di una voce comincia ben oltre la prima colonna, e ne segue la sorte.
        let lead = |l: &str| l.len() - l.trim_start().len();
        if lead(l) > lead(head) + 12 {
            out.push((false, None, l, aside));
            continue;
        }
        // Dopo una riga vuota può venire un discorso: è ancora tabella se le colonne combaciano.
        if gap && !lined(l, head) {
            aside = false;
            out.push((false, None, l, false));
            continue;
        }
        gap = false;
        let (ink, off) = (t.judge)(l, head);
        aside = off;
        out.push((false, ink, l, off));
    }
    if !out.iter().any(|r| !r.0) {
        return None;
    }
    let dots = out.iter().any(|r| r.1.is_some());
    let trim = out.iter().map(|r| r.2.len() - r.2.trim_start_matches(' ').len()).min().unwrap_or(0);
    let row = |(top, ink, l, _): &(bool, Option<Ink>, &str, bool)| -> Row {
        let mut r = vec![];
        if dots {
            r.push(ink.map_or((Ink::Text, "  ".into()), dot));
        }
        r.push((if *top { Ink::Dim } else { Ink::Text }, l[trim..].to_string()));
        r
    };
    // Per una o due righe non vale la pena.
    let aside: Vec<Row> = out.iter().filter(|r| r.3).map(row).collect();
    let few = aside.len() < 3;
    let rows: Vec<Row> = out.iter().filter(|r| few || !r.3).map(row).collect();
    let whole = few && !dropped;
    let more = (!few).then(|| ((t.rest)(aside.len()), aside));
    Some(Digest { rows, more, whole })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn show(d: &Digest) -> String {
        let row = |r: &Row| r.iter().map(|(i, t)| if t == "● " { format!("{i:?} ") } else { t.clone() }).collect::<String>().trim_end().to_string();
        let mut s = d.rows.iter().map(row).collect::<Vec<_>>().join("\n");
        if let Some((l, r)) = &d.more {
            s += &format!("\n› {l} [{}]", r.len());
        }
        s
    }

    fn of(cmd: &str, text: &str) -> String {
        show(&digest(cmd, text).unwrap_or_else(|| panic!("{cmd}")))
    }

    #[test]
    fn addresses_of_a_node_full_of_guests() {
        let ip = "1: lo: <LOOPBACK,UP,LOWER_UP> mtu 65536 qdisc noqueue state UNKNOWN\n    inet 127.0.0.1/8 scope host lo\n\
2: eno1: <BROADCAST,MULTICAST,UP,LOWER_UP> mtu 1500 qdisc mq master vmbr0 state UP\n    link/ether bc:24:11:0a:5f:31 brd ff:ff:ff:ff:ff:ff\n\
3: vmbr0: <BROADCAST,MULTICAST,UP,LOWER_UP> mtu 1500 state UP\n    inet 10.0.10.11/24 brd 10.0.10.255 scope global vmbr0\n    inet 10.0.10.50/24 scope global secondary vmbr0\n    inet6 fe80::1/64 scope link\n\
4: vmbr0.20@vmbr0: <BROADCAST,MULTICAST,UP,LOWER_UP> mtu 1500 state UP\n    inet 10.0.20.11/24 scope global vmbr0.20\n\
5: bond1: <NO-CARRIER,BROADCAST,MULTICAST,UP> mtu 1500 state DOWN\n    inet 10.10.10.11/24 scope global bond1\n\
6: tap101i0: <BROADCAST,UP,LOWER_UP> mtu 1500 master vmbr0 state UNKNOWN\n7: tap102i0: <BROADCAST,UP,LOWER_UP> mtu 1500 master fwbr102i0 state UNKNOWN\n8: fwbr102i0: <BROADCAST,UP,LOWER_UP> mtu 1500 state UP\n";
        let want = "Good vmbr0     10.0.10.11/24   eno1\n            10.0.10.50/24\nGood vmbr0.20  10.0.20.11/24   vlan 20\nBad bond1     10.10.10.11/24  giù\n› 5 senza IP: 2 tap, lo, eno1, fwbr102i0 [5]";
        assert_eq!(of("ip a", ip), want);
        assert_eq!(of("sudo ip addr show", ip), want);
        for c in ["ip a | grep inet", "ip -br a", "ip route", "ip link"] {
            assert!(digest(c, ip).is_none(), "{c}");
        }
    }

    #[test]
    fn addresses_elsewhere() {
        let mac = "lo0: flags=8049<UP,LOOPBACK,RUNNING,MULTICAST> mtu 16384\n\tinet 127.0.0.1 netmask 0xff000000\nen0: flags=8863<UP,BROADCAST,RUNNING> mtu 1500\n\tinet6 fe80::1%en0 prefixlen 64 secured\n\tinet 192.168.1.20 netmask 0xffffff00 broadcast 192.168.1.255\n\tstatus: active\n";
        assert_eq!(of("ifconfig", mac), "Good en0  192.168.1.20/24\n› 1 senza IP: lo0 [1]");
        let old = "br0       Link encap:Ethernet  HWaddr 00:11:22:33:44:55\n          inet addr:10.0.0.2  Bcast:10.0.0.255  Mask:255.255.255.0\n          UP BROADCAST RUNNING MULTICAST  MTU:1500  Metric:1\n";
        assert_eq!(of("ifconfig", old), "Good br0  10.0.0.2/24");
        let win = "\nConfigurazione IP di Windows\n\n\nScheda Ethernet Ethernet:\n\n   Suffisso DNS specifico per connessione: lab\n   Indirizzo IPv6 locale rispetto al collegamento . : fe80::1%12\n   Indirizzo IPv4. . . . . . . . . . . . : 192.168.1.5\n   Subnet mask . . . . . . . . . . . . . : 255.255.255.0\n   Gateway predefinito . . . . . . . . . : 192.168.1.1\n\nScheda LAN wireless Wi-Fi:\n\n   Stato supporto. . . . . . . . . . . . : Supporto disconnesso\n";
        assert_eq!(of("ipconfig /all", win), "Good Scheda Ethernet Ethernet  192.168.1.5/24  gw 192.168.1.1\n› 1 senza IP: Scheda LAN wireless Wi-Fi [1]");
    }

    #[test]
    fn switch_ports() {
        let cisco = "\nPort      Name               Status       Vlan       Duplex  Speed Type\nGi1/0/1                      notconnect   1            auto   auto 10/100/1000BaseTX\nGi1/0/2   uplink down        connected    trunk      a-full a-1000 10/100/1000BaseTX\nGi1/0/3                      disabled     1            auto   auto 10/100/1000BaseTX\nGi1/0/4   AP                 err-disabled 8            auto   auto 10/100/1000BaseTX\nGi1/0/5                      notconnect   1            auto   auto 10/100/1000BaseTX\n";
        let d = of("sh int status", cisco);
        assert!(d.contains("Good Gi1/0/2") && d.contains("Bad Gi1/0/4") && d.ends_with("› 3 senza collegamento [3]") && !d.contains("Gi1/0/1 "), "{d}");
        let cx = "----------------------------------------------------------------------------\nPort      Native  Mode   Type           Enabled Status  Reason                  Speed\n          VLAN                                                                  (Mb/s)\n----------------------------------------------------------------------------\n1/1/1     1       access 1GbT           yes     up                              1000\n1/1/2     20      access 1GbT           yes     down    Waiting for link        --\n1/1/3     20      access 1GbT           no      down    Administratively down   --\n1/1/4     20      access 1GbT           yes     down    Waiting for link        --\n";
        let d = of("show interface brief", cx);
        assert!(d.contains("Good 1/1/1") && d.ends_with("› 3 senza collegamento [3]") && !d.contains("(Mb/s)"), "{d}");
        let unifi = "                             Packets                  Bytes\nPort  Link  Rate    Receive   Transmit     Receive     Transmit   state    STP\n----  ---- ------ ---------- ---------- ------------ ------------ ----- ----------\n   1  U/U  10000F   94178966   87651127  17674367305  33333228102     J forwarding\n   2  U/D      0H          0          0            0            0  N  J disabled\n   3  D/D      0H          0          0            0            0  N  J disabled\n   4  U/D      0H          0          0            0            0  N  J disabled\n";
        let d = of("swctrl port show", unifi);
        assert!(d.contains("Good    1  U/U") && d.ends_with("› 3 senza collegamento [3]"), "{d}");
    }

    #[test]
    fn switch_addresses_and_vlans() {
        let ip = "Interface                  IP-Address      OK? Method Status                Protocol\nVlan1                      unassigned      YES NVRAM  administratively down down\nVlan10                     10.0.10.1       YES NVRAM  up                    up\nVlan20                     10.0.20.1       YES NVRAM  down                  down\nGi1/0/1                    unassigned      YES unset  up                    up\nGi1/0/2                    unassigned      YES unset  down                  down\n";
        let d = of("sh ip int br", ip);
        assert!(d.contains("Good Vlan10") && d.contains("Bad Vlan20") && d.ends_with("› 3 senza IP [3]"), "{d}");
        let vlan = "VLAN Name                             Status    Ports\n---- -------------------------------- --------- -------------------------------\n1    default                          active    Gi0/1\n50   uffici                           active    Fa0/1, Fa0/2\n                                                Fa0/10, Fa0/11\n1002 fddi-default                     act/unsup\n1003 token-ring-default               act/unsup\n1004 fddinet-default                  act/unsup\n\nVLAN Type  SAID       MTU\n---- ----- ---------- -----\n1    enet  100001     1500\n";
        let d = of("show vlan", vlan);
        assert!(d.contains("Fa0/10") && !d.contains("enet") && d.ends_with("› 3 non usate [3]"), "{d}");
    }

    #[test]
    fn servers() {
        let df = "Filesystem      Size  Used Avail Use% Mounted on\nudev             16G     0   16G   0% /dev\ntmpfs           3.2G  1.1M  3.2G   1% /run\n/dev/sda1        98G   92G  1.1G  99% /\ntmpfs            16G     0   16G   0% /dev/shm\n/dev/sdb1       1.8T  400G  1.3T  24% /srv\n";
        let d = of("df -h", df);
        assert!(d.contains("Bad /dev/sda1") && d.contains("Good /dev/sdb1") && d.ends_with("› 3 di sistema [3]"), "{d}");
        let docker = "CONTAINER ID   IMAGE          COMMAND                  CREATED       STATUS                      PORTS                                     NAMES\n3f2a1b4c5d6e   nginx:latest   \"/docker-entrypoint.…\"   2 weeks ago   Up 3 days (healthy)         0.0.0.0:80->80/tcp, [::]:80->80/tcp       web\n9a8b7c6d5e4f   redis:7        \"docker-entrypoint.s…\"   2 weeks ago   Exited (1) 5 minutes ago                                              cache\n";
        assert_eq!(of("docker ps -a", docker), "Good web    Up 3 days (healthy)       nginx:latest  0.0.0.0:80->80/tcp\nBad cache  Exited (1) 5 minutes ago  redis:7");
        let unit = "× nginx.service - A high performance web server\n     Loaded: loaded (/usr/lib/systemd/system/nginx.service; enabled)\n     Active: failed (Result: exit-code) since Sun 2026-12-27 10:00:00 UTC; 5min ago\n\nDec 27 10:00:00 web nginx[1]: bind() to 0.0.0.0:80 failed (98: Address already in use)\n";
        assert!(of("systemctl status nginx", unit).starts_with("Bad nginx.service  failed (Result: exit-code)"));
        let ss = "Netid State  Recv-Q Send-Q Local Address:Port Peer Address:PortProcess\ntcp   LISTEN 0      128          0.0.0.0:22        0.0.0.0:*    users:((\"sshd\",pid=700,fd=3))\n";
        assert_eq!(of("ss -tulpn", ss), "tcp   0.0.0.0:22  sshd");
        let ping = "PING 10.0.0.1 (10.0.0.1) 56(84) bytes of data.\n64 bytes from 10.0.0.1: icmp_seq=1 ttl=64 time=0.3 ms\n\n--- 10.0.0.1 ping statistics ---\n3 packets transmitted, 3 received, 0% packet loss, time 2003ms\nrtt min/avg/max/mdev = 0.3/0.4/0.5/0.1 ms\n";
        assert!(of("ping -c3 10.0.0.1", ping).starts_with("Good 3 packets"));
        // Un formato sconosciuto resta com'è.
        assert!(digest("show interfaces status", "niente di noto\n").is_none() && digest("cat x", ip_like()).is_none());
    }

    fn ip_like() -> &'static str {
        "Port  Status\n1  up\n"
    }

    #[test]
    fn what_a_command_does() {
        for c in ["apt update", "sudo apt-get install -y nginx", "apt update && apt upgrade -y", "systemctl restart nginx", "docker compose up -d", "cd /srv && git pull", "write memory", "DEBIAN_FRONTEND=noninteractive apt upgrade -y"] {
            assert!(acts(c), "{c}");
        }
        for c in ["apt list --upgradable", "systemctl status nginx", "docker ps", "cat x", "apt update | tail", "ls && apt update", "git log", "show version", "pacman -Ss x", "qm list"] {
            assert!(!acts(c), "{c}");
        }
        let up = ["Unpacking nginx", "12 upgraded, 0 newly installed, 0 to remove and 3 not upgraded.", "Setting up nginx", "Processing triggers for man-db"];
        assert_eq!((result(&up), result(&up[2..]), result(&[])), (Some(1), Some(0), None));
        let bad = ["dpkg: error processing archive x.deb (--unpack):", " cannot copy extracted data: No space left on device", "Errors were encountered while processing:"];
        assert_eq!(reason(&bad, &[0, 1, 2]), Some(1));
    }

    /// `CORPUS=cartella`: stampa come diventano le uscite raccolte altrove.
    #[test]
    #[ignore]
    fn corpus() {
        let dir = std::env::var("CORPUS").unwrap();
        for e in std::fs::read_dir(dir).unwrap().flatten() {
            let cmd = e.file_name().to_string_lossy().replace('_', " ");
            for f in std::fs::read_dir(e.path()).unwrap().flatten().filter(|f| f.path().extension().is_some_and(|x| x == "raw")) {
                let text = String::from_utf8_lossy(&std::fs::read(f.path()).unwrap()).into_owned();
                if let Some(d) = digest(&cmd, &text) {
                    println!("### {cmd} · {} · {} → {}", f.file_name().to_string_lossy(), text.lines().count(), d.rows.len());
                    println!("{}", show(&d).lines().take(9).map(|l| l.chars().take(118).collect::<String>()).collect::<Vec<_>>().join("\n"));
                    if d.more.is_some() {
                        println!("{}", show(&d).lines().last().unwrap());
                    }
                }
            }
        }
    }
}
