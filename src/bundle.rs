//! Tutta la configurazione in un file solo, chiuso con la password della cassaforte da cui viene.

use std::collections::BTreeMap;
use std::path::Path;

use serde::{Deserialize, Serialize};
use zeroize::Zeroizing;

use crate::lang::tr;
use crate::model::{Kind, Profile, Settings};
use crate::vault::{self, Contents};

pub const EXT: &str = "duckterm";

#[derive(Serialize, Deserialize, Default)]
struct Bundle {
    #[serde(default)]
    schema: u32,
    #[serde(default)]
    shared: Option<Vec<Shared>>,
    #[serde(default)]
    version: String,
    contents: Contents,
    settings: Option<Settings>,
    /// I file delle chiavi private a cui le connessioni puntano: percorso e testo.
    #[serde(default)]
    files: BTreeMap<String, String>,
    /// Le impronte già accettate dei server: host, porta, impronta.
    #[serde(default)]
    hosts: Vec<(String, u16, String)>,
}

/// Cosa è arrivato, da dire a chi ha importato.
#[derive(Default, PartialEq, Debug)]
pub struct Count {
    pub new: usize,
    pub replaced: usize,
    pub kept: usize,
}

#[derive(Debug, PartialEq, Clone, Copy)]
pub enum KeyState {
    LocalIdentity,
    Inline,
    Attached,
    Missing,
    External,
    Excluded,
}

pub type Prepared = (Vec<u8>, Vec<(String, KeyState)>);

fn text_of(key: &str) -> Result<String, KeyState> {
    use std::io::Read;
    if key.trim().is_empty() || key.contains("-----BEGIN") || key.trim_start().starts_with("PuTTY-User-Key-File") {
        return Err(KeyState::Inline);
    }
    let path = crate::session::expand(key.trim());
    let classify = |e: std::io::Error| {
        if e.kind() == std::io::ErrorKind::NotFound {
            KeyState::Missing
        } else {
            KeyState::External
        }
    };
    let meta = path.metadata().map_err(classify)?;
    if !meta.is_file() || meta.len() >= 65536 {
        return Err(KeyState::Excluded);
    }
    let mut text = String::new();
    std::fs::File::open(path)
        .map_err(classify)?
        .take(65536)
        .read_to_string(&mut text)
        .map_err(classify)?;
    if text.trim().is_empty() || text.len() >= 65536 {
        return Err(KeyState::Excluded);
    }
    Ok(text)
}

/// `password` va già controllata: è quella che servirà per riaprire il file.
pub fn write(contents: &Contents, settings: &Settings, password: &str) -> Result<Vec<u8>, vault::Error> {
    prepare(contents, settings, password).map(|(raw, _)| raw)
}

/// Il riepilogo descrive esattamente i byte da confermare, senza rileggere i file dopo.
pub fn prepare(contents: &Contents, settings: &Settings, password: &str) -> Result<Prepared, vault::Error> {
    let all = contents
        .profiles
        .iter()
        .map(|p| (&p.name, p))
        .chain(contents.teams.iter().map(|(name, t)| (name, &t.base)));
    let mut files = BTreeMap::new();
    let mut states = BTreeMap::new();
    let mut inventory = Vec::new();
    for (name, p) in all {
        let key = p.key.trim();
        if key.is_empty() {
            continue;
        }
        let state = states.entry(key).or_insert_with(|| match text_of(key) {
            Ok(text) => {
                files.insert(key.to_owned(), text);
                KeyState::Attached
            }
            Err(state) => state,
        });
        inventory.push((name.clone(), *state));
    }
    let mut hosts: Vec<_> = contents
        .profiles
        .iter()
        .filter_map(|p| Some((p.host.trim().to_string(), p.port, crate::store::trusted(p.host.trim(), p.port)?)))
        .collect();
    hosts.sort();
    hosts.dedup();
    let b = Bundle {
        schema: BUNDLE_SCHEMA,
        shared: None,
        version: env!("CARGO_PKG_VERSION").into(),
        contents: contents.clone(),
        settings: Some(settings.clone()),
        files,
        hosts,
    };
    let plain = Zeroizing::new(serde_json::to_vec(&b).map_err(|e| vault::Error::Io(e.to_string()))?);
    Ok((vault::pack(password, &plain)?, inventory))
}

const BUNDLE_SCHEMA: u32 = 1;

// Schema chiuso, distinto da Profile: anche i nuovi campi restano privati per default.
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Shared {
    name: String,
    host: String,
    port: u16,
    group: String,
    icon: String,
    tags: Vec<String>,
    environment: String,
    cwd: String,
}

impl Shared {
    fn profile(self) -> Profile {
        Profile {
            name: self.name,
            host: self.host,
            port: self.port,
            group: self.group,
            icon: self.icon,
            tags: self.tags,
            environment: self.environment,
            cwd: self.cwd,
            alone: true,
            ..Default::default()
        }
    }
}

fn shared_label(p: &Profile) -> String {
    format!(
        "{} — {}:{} · {} · {} · {} · {} · {}",
        p.name,
        p.host,
        p.port,
        p.group,
        p.icon,
        p.tags.join(", "),
        p.environment,
        p.cwd
    )
}

pub fn prepare_shared(contents: &Contents, password: &str) -> Result<Prepared, vault::Error> {
    let mut list = Vec::new();
    let mut inventory = Vec::new();
    for p in &contents.profiles {
        if p.kind != Kind::Ssh
            || p.host.trim().is_empty()
            || p.host.contains(['@', '/', '\\'])
            || p.host.contains(char::is_whitespace)
            || p.name.trim().is_empty()
        {
            continue;
        }
        list.push(Shared {
            name: p.name.clone(),
            host: p.host.clone(),
            port: p.port,
            group: p.group.clone(),
            icon: p.icon.clone(),
            tags: p.tags.clone(),
            environment: p.environment.clone(),
            cwd: p.cwd.clone(),
        });
        inventory.push((shared_label(p), KeyState::LocalIdentity));
    }
    if list.is_empty() {
        return Err(vault::Error::Io(tr("Nessun profilo SSH condivisibile").into()));
    }
    let b = Bundle {
        schema: BUNDLE_SCHEMA,
        version: env!("CARGO_PKG_VERSION").into(),
        shared: Some(list),
        ..Default::default()
    };
    let plain = Zeroizing::new(serde_json::to_vec(&b).map_err(|e| vault::Error::Io(e.to_string()))?);
    Ok((vault::pack(password, &plain)?, inventory))
}

type Hosts = Vec<(String, u16, String)>;

#[derive(Clone)]
pub struct Open {
    pub shared: bool,
    pub inventory: Vec<(String, KeyState)>,
    contents: Contents,
    pub settings: Option<Settings>,
    hosts: Vec<(String, u16, String)>,
    /// Prendere anche ciò che si esegue su questo computer: lo decide chi importa, dopo averlo letto.
    pub run: bool,
}

pub fn read(raw: &[u8], password: &str) -> Result<Open, vault::Error> {
    read_with_consent(raw, password, false)
}

pub(crate) fn read_with_consent(raw: &[u8], password: &str, trust: bool) -> Result<Open, vault::Error> {
    let plain = vault::unpack(password, raw)?;
    let mut b: Bundle = serde_json::from_slice(&plain).map_err(|_| vault::Error::Damaged("DuckTerm"))?;
    // Schema 0: bundle applicativo precedente, con gli stessi dati e senza profili condivisi.
    if b.schema > BUNDLE_SCHEMA {
        return Err(vault::Error::Damaged("DuckTerm"));
    }
    if let Some(list) = b.shared {
        if b.schema == 0 || b.contents != Contents::default() || !b.files.is_empty() || !b.hosts.is_empty() || b.settings.is_some() || list.is_empty() {
            return Err(vault::Error::Damaged("DuckTerm"));
        }
        let profiles: Vec<_> = list.into_iter().map(Shared::profile).collect();
        let inventory = profiles.iter().map(|p| (shared_label(p), KeyState::LocalIdentity)).collect();
        return Ok(Open {
            shared: true,
            inventory,
            contents: Contents {
                profiles,
                ..Default::default()
            },
            settings: None,
            hosts: vec![],
            run: false,
        });
    }
    let Bundle { contents, files, .. } = &mut b;
    let mut inventory = Vec::new();
    let profiles = contents.profiles.iter_mut().map(|p| (format!("{} — {}:{}", p.name, p.host, p.port), p));
    let teams = contents.teams.iter_mut().map(|(name, t)| (name.clone(), &mut t.base));
    for (name, p) in profiles.chain(teams) {
        let key = p.key.trim();
        let state = if key.is_empty() {
            if p.password.is_empty() { KeyState::LocalIdentity } else { KeyState::Inline }
        } else if files.contains_key(key) {
            KeyState::Attached
        } else if key.contains("-----BEGIN") || key.starts_with("PuTTY-User-Key-File") {
            KeyState::Inline
        } else {
            match crate::session::expand(key).try_exists() {
                Ok(false) => KeyState::Missing,
                _ => KeyState::External,
            }
        };
        inventory.push((name, state));
        // Il consenso alle impronte non è consenso a eseguire codice sulla macchina locale.
        p.startup.enabled = false;
        p.startup.restore = false;
        p.exit_script.clear();
        if let Some(t) = files.get(p.key.trim())
            && text_of(&p.key).ok().as_ref() != Some(t)
        {
            p.key.clone_from(t);
        }
    }
    Ok(Open {
        shared: false,
        inventory,
        contents: b.contents,
        settings: b.settings,
        hosts: if trust { b.hosts } else { Vec::new() },
        run: false,
    })
}

/// Il comando che quella connessione avvia su questo computer. Una shell o un agente conosciuto non contano.
fn runs(p: &Profile) -> Option<&str> {
    let c = match p.kind {
        Kind::Local if !crate::agents::is_agent(&p.command) => p.command.trim(),
        Kind::Ssh if !p.proxy.command.trim().is_empty() => p.proxy.command.trim(),
        _ => "",
    };
    Some(c).filter(|c| !c.is_empty())
}

fn disarm(p: &mut Profile) {
    if runs(p).is_some() {
        if p.kind == Kind::Local { p.command.clear() } else { p.proxy.command.clear() }
    }
}

impl Open {
    /// Ciò che arriverebbe e agisce su questo computer: di chi è, e il testo. Quello che c'è già non si ripete.
    pub fn local(&self, mine: &Contents) -> Vec<(String, String)> {
        let c = &self.contents;
        let profiles = c.profiles.iter().filter(|p| !mine.profiles.contains(p)).map(|p| (&p.name, p));
        let teams = c.teams.iter().filter(|(n, t)| mine.teams.get(*n).is_none_or(|m| m.base != t.base)).map(|(n, t)| (n, &t.base));
        let commands = profiles.chain(teams).filter_map(|(n, p)| Some((n.clone(), runs(p)?.to_string())));
        // Del valore si tace: di solito è una chiave.
        let keys = c.keys.iter().filter(|(k, v)| mine.keys.get(*k) != Some(v)).map(|(k, _)| (tr("Chiavi degli agenti").to_string(), k.clone()));
        commands.chain(keys).collect()
    }

    pub fn trial(&self, mine: &Contents, over: bool) -> Count {
        self.clone().into(&mut mine.clone(), over)
    }

    /// Le impronte escono solo dopo il salvataggio, e solo per profili SSH del file
    /// effettivamente presenti nella cassaforte (non quelli scartati per conflitto).
    pub fn commit(mut self, v: &mut vault::Vault, over: bool) -> Result<(Count, Hosts), vault::Error> {
        let before = v.data.clone();
        let mut hosts = std::mem::take(&mut self.hosts);
        let existing: BTreeMap<_, _> = before.profiles.iter().map(|p| (&p.name, p)).collect();
        let imported: std::collections::BTreeSet<_> = self
            .contents
            .profiles
            .iter()
            .filter(|p| over || existing.get(&p.name).is_none_or(|old| old == p))
            .filter(|p| p.kind == crate::model::Kind::Ssh && !p.host.trim().is_empty())
            .map(|p| (p.name.clone(), p.host.trim().to_lowercase(), p.port))
            .collect();
        let count = self.into(&mut v.data, over);
        if let Err(e) = v.save() {
            v.data = before;
            return Err(e);
        }
        let allowed: std::collections::BTreeSet<_> = v
            .data
            .profiles
            .iter()
            .filter(|p| p.kind == crate::model::Kind::Ssh)
            .map(|p| (p.name.clone(), p.host.trim().to_lowercase(), p.port))
            .filter(|p| imported.contains(p))
            .map(|(_, h, port)| (h, port))
            .collect();
        hosts.retain(|(h, port, f)| !f.is_empty() && allowed.contains(&(h.to_lowercase(), *port)));
        Ok((count, hosts))
    }

    /// Aggiunge ciò che manca; ciò che ha lo stesso nome si sostituisce solo se `over`.
    pub fn into(self, mine: &mut Contents, over: bool) -> Count {
        let mut n = Count::default();
        let mut teams = self.contents.teams;
        for mut p in self.contents.profiles {
            if !self.shared && !mine.profiles.contains(&p) {
                // Un gruppo di qui che non è quello del file ha le sue password: non vanno a un indirizzo arrivato da fuori.
                let theirs = teams.get(&p.group);
                if mine.teams.get(&p.group).is_some_and(|m| theirs.is_none_or(|t| !over && t.base != m.base)) {
                    p.alone = true;
                }
                if !self.run {
                    disarm(&mut p);
                }
            }
            match mine.profiles.iter_mut().find(|q| q.name == p.name) {
                Some(q) if self.shared => {
                    // Non trasferire mai credenziali locali a un nuovo indirizzo.
                    if (q.kind, q.host.as_str(), q.port) != (p.kind, p.host.as_str(), p.port) {
                        n.kept += 1;
                        continue;
                    }
                    let mut merged = q.clone();
                    for tag in p.tags {
                        if !merged.tags.contains(&tag) {
                            merged.tags.push(tag);
                        }
                    }
                    if merged.environment.is_empty() {
                        merged.environment = p.environment;
                    }
                    if merged.icon.is_empty() {
                        merged.icon = p.icon;
                    }
                    if merged.cwd.is_empty() {
                        merged.cwd = p.cwd;
                    }
                    if merged.group.is_empty() && merged.alone {
                        merged.group = p.group;
                    }
                    if merged != *q {
                        if over {
                            *q = merged;
                            n.replaced += 1;
                        } else {
                            n.kept += 1;
                        }
                    }
                }
                Some(q) if *q == p => {}
                Some(q) if over => {
                    *q = p;
                    n.replaced += 1;
                }
                Some(_) => n.kept += 1,
                None => {
                    mine.profiles.push(p);
                    n.new += 1;
                }
            }
        }
        mine.profiles.sort_by_key(|p| p.name.to_lowercase());
        fn join<T>(mine: &mut BTreeMap<String, T>, from: BTreeMap<String, T>, over: bool) {
            for (k, v) in from {
                if over || !mine.contains_key(&k) {
                    mine.insert(k, v);
                }
            }
        }
        join(&mut mine.filters, self.contents.filters, over);
        join(&mut mine.places, self.contents.places, over);
        mine.folded.extend(self.contents.folded);
        for f in self.contents.favorites {
            if !mine.favorites.contains(&f) {
                mine.favorites.push(f);
            }
        }
        join(&mut mine.groups, self.contents.groups, over);
        // Importing connections must not grant an agent access on this machine.
        for (name, team) in &mut teams {
            if !self.run && mine.teams.get(name).is_none_or(|m| m.base != team.base) {
                disarm(&mut team.base);
            }
            team.agents = mine.teams.get(name).map_or(crate::model::Reach::Never, |local| local.agents);
        }
        join(&mut mine.teams, teams, over);
        join(&mut mine.folders, self.contents.folders, over);
        if self.run {
            join(&mut mine.keys, self.contents.keys, over);
        }
        n
    }
}

/// Legge il file, ma non uno che non può essere il nostro.
pub fn load(path: &Path) -> Result<Vec<u8>, String> {
    let e = |e: std::io::Error| format!("{}: {e}", path.display());
    if std::fs::metadata(path).map_err(e)?.len() > 64 * 1024 * 1024 {
        return Err(tr("Non è una configurazione di DuckTerm").into());
    }
    std::fs::read(path).map_err(e)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{Profile, Reach, Team};

    #[test]
    fn backup_migration_round_trip() {
        let old = br#"{"version":"0.3.15","contents":{"profiles":[{"name":"db","host":"server"}],"folded":["blue"],"places":{"db":["/data"]}}}"#;
        let mut mine = Contents::default();
        read(&vault::pack("pw", old).unwrap(), "pw").unwrap().into(&mut mine, false);
        assert!(mine.folded.contains("blue"));
        assert_eq!(mine.places["db"], ["/data"]);
        mine.filters.insert("prod".into(), "db".into());
        mine.star((vault::Fav::Saved, "db".into()));
        let raw = write(&mine, &Settings::default(), "pw").unwrap();
        let mut again = Contents::default();
        read(&raw, "pw").unwrap().into(&mut again, false);
        assert!(again == mine);
        assert!(read(&vault::pack("pw", br#"{"schema":999,"contents":{}}"#).unwrap(), "pw").is_err());
    }

    #[test]
    fn what_runs_here_arrives_only_if_asked() {
        let mut far = Profile { name: "far".into(), host: "far.test".into(), way: crate::model::Way::Command, ..Default::default() };
        far.proxy.command = "nc %h %p".into();
        let shell = Profile { name: "job".into(), command: "tool --start".into(), ..Profile::of(Kind::Local) };
        let agent = Profile { name: "ai".into(), command: "agent:claude".into(), ..Profile::of(Kind::Local) };
        let mut c = Contents { profiles: vec![far.clone(), shell.clone(), agent.clone()], ..Default::default() };
        c.keys.insert("SOME_API_KEY".into(), "NOT-SHOWN".into());
        let raw = write(&c, &Settings::default(), "pw").unwrap();
        let mut o = read(&raw, "pw").unwrap();
        let told = o.local(&Contents::default());
        assert_eq!(told.iter().map(|x| x.1.as_str()).collect::<Vec<_>>(), ["nc %h %p", "tool --start", "SOME_API_KEY"]);
        let mut mine = Contents::default();
        o.clone().into(&mut mine, false);
        let get = |m: &Contents, n: &str| m.profiles.iter().find(|p| p.name == n).unwrap().clone();
        assert!(get(&mine, "far").proxy.command.is_empty() && get(&mine, "far").problem().is_some(), "si vede che manca");
        assert!(get(&mine, "job").command.is_empty() && mine.keys.is_empty());
        assert_eq!(get(&mine, "ai"), agent);
        o.run = true;
        let mut mine = Contents::default();
        o.clone().into(&mut mine, false);
        assert!(get(&mine, "far") == far && get(&mine, "job") == shell && mine.keys.len() == 1);
        // Reimportare i propri dati non chiede e non toglie niente.
        o.run = false;
        assert!(o.local(&mine).is_empty());
        let before = mine.clone();
        o.into(&mut mine, true);
        assert!(mine == before);
    }

    #[test]
    fn an_imported_connection_never_gets_the_password_of_a_local_group() {
        let base = Profile { user: "root".into(), password: "LOCAL".into(), ..Default::default() };
        let mut mine = Contents::default();
        mine.teams.insert("prod".into(), Team { base: base.clone(), ..Default::default() });
        let new = Profile { name: "new".into(), host: "elsewhere.test".into(), group: "prod".into(), ..Default::default() };
        for theirs in [None, Some(Profile { user: "x".into(), ..Default::default() })] {
            let mut c = Contents { profiles: vec![new.clone()], ..Default::default() };
            c.teams.extend(theirs.map(|base| ("prod".to_string(), Team { base, ..Default::default() })));
            let mut here = mine.clone();
            read(&write(&c, &Settings::default(), "pw").unwrap(), "pw").unwrap().into(&mut here, false);
            let p = here.profiles[0].clone();
            assert!(p.under(&here.teams["prod"].base).password.is_empty());
        }
        // Lo stesso gruppo, dal proprio backup: resta com'era.
        let mut c = mine.clone();
        c.profiles.push(new.clone());
        read(&write(&c, &Settings::default(), "pw").unwrap(), "pw").unwrap().into(&mut mine, false);
        assert!(!mine.profiles[0].alone);
    }

    #[test]
    fn backup_shared_allowlist_and_trial() {
        let secret = "NOT-SHARED".to_string();
        let mut profile = Profile {
            name: "db".into(),
            host: "db.test".into(),
            group: "blue".into(),
            environment: "prod".into(),
            tags: vec!["db".into()],
            password: secret.clone(),
            key: secret.clone(),
            key_pass: secret.clone(),
            user: secret.clone(),
            jump: secret.clone(),
            command: secret.clone(),
            env: secret.clone(),
            script: secret.clone(),
            ..Default::default()
        };
        profile.startup.lines = secret.clone();
        let mut c = Contents {
            profiles: vec![profile.clone()],
            ..Default::default()
        };
        c.keys.insert("api".into(), secret.clone());
        c.filters.insert("filter".into(), secret.clone());
        c.teams.insert(
            "blue".into(),
            Team {
                base: profile,
                ..Default::default()
            },
        );
        let (raw, _) = prepare_shared(&c, "share").unwrap();
        let plain = vault::unpack("share", &raw).unwrap();
        assert!(!std::str::from_utf8(&plain).unwrap().contains(&secret));
        let o = read(&raw, "share").unwrap();
        assert!(o.settings.is_none() && o.hosts.is_empty());
        let mut mine = Contents::default();
        assert_eq!(o.trial(&mine, false).new, 1);
        assert!(mine == Contents::default());
        o.into(&mut mine, false);
        assert_eq!(mine.profiles[0].environment, "prod");
        assert!(mine.profiles[0].key.is_empty() && mine.profiles[0].alone);
        mine.profiles[0].password = "local".into();
        mine.profiles[0].tags = vec!["private".into()];
        mine.profiles[0].environment.clear();
        assert_eq!(read(&raw, "share").unwrap().into(&mut mine, false).kept, 1);
        assert_eq!(read(&raw, "share").unwrap().into(&mut mine, true).replaced, 1);
        assert_eq!(mine.profiles[0].tags, ["private", "db"]);
        assert_eq!(mine.profiles[0].password, "local");
        mine.profiles[0].host = "other".into();
        assert_eq!(read(&raw, "share").unwrap().into(&mut mine, true).kept, 1);
        assert_eq!(mine.profiles[0].host, "other");
    }

    #[test]
    fn imported_local_scripts_require_review() {
        let mut p = Profile::of(crate::model::Kind::Local);
        p.startup.lines = "echo saved".into();
        p.exit_script = "echo imported".into();
        p.startup.enabled = true;
        p.startup.restore = true;
        let b = Bundle {
            contents: Contents {
                profiles: vec![p],
                ..Default::default()
            },
            ..Default::default()
        };
        let raw = vault::pack("pw", &serde_json::to_vec(&b).unwrap()).unwrap();
        let o = read_with_consent(&raw, "pw", true).unwrap();
        assert!(o.contents.profiles[0].exit_script.is_empty());
        let script = &o.contents.profiles[0].startup;
        assert_eq!(script.lines, "echo saved");
        assert!(!script.enabled && !script.restore);
    }

    #[test]
    fn impronte_disattivate_per_default() {
        let b = Bundle {
            hosts: vec![("web".into(), 22, "fp".into())],
            ..Default::default()
        };
        let raw = vault::pack("pw", &serde_json::to_vec(&b).unwrap()).unwrap();
        assert!(read(&raw, "pw").unwrap().hosts.is_empty());
        assert_eq!(read_with_consent(&raw, "pw", true).unwrap().hosts, b.hosts);
    }

    #[test]
    fn impronte_solo_dopo_salvataggio() {
        let make = || Open {
            inventory: vec![],
            shared: false,
            contents: Contents {
                profiles: vec![Profile {
                    host: "web".into(),
                    ..Default::default()
                }],
                ..Default::default()
            },
            settings: None,
            run: false,
            hosts: vec![("web".into(), 22, "fp".into()), ("altro".into(), 22, "fp".into())],
        };
        let dir = std::env::temp_dir().join(format!("duckterm-impronte-{}", std::process::id()));
        std::fs::create_dir(&dir).unwrap();
        let mut mine = vault::Vault::create(&dir, "pw").unwrap();
        let path = dir.join("vault.duck");
        std::fs::rename(&path, dir.join("old")).unwrap();
        std::fs::create_dir(&path).unwrap();
        assert!(make().commit(&mut mine, false).is_err());
        assert!(mine.data.profiles.is_empty());
        std::fs::remove_dir(&path).unwrap();
        std::fs::rename(dir.join("old"), &path).unwrap();
        let (_, hosts) = make().commit(&mut mine, false).unwrap();
        mine.data.profiles[0].user = "locale".into();
        let (counts, discarded) = make().commit(&mut mine, false).unwrap();
        std::fs::remove_dir_all(dir).unwrap();
        assert_eq!(counts.kept, 1);
        assert!(discarded.is_empty());
        assert_eq!(hosts, vec![("web".into(), 22, "fp".into())]);
    }

    #[test]
    fn inventario_distingue_allegati_e_riferimenti() {
        let dir = std::env::temp_dir().join(format!("duckterm-inventario-{}", std::process::id()));
        std::fs::create_dir(&dir).unwrap();
        std::fs::write(dir.join("ok"), "file").unwrap();
        std::fs::write(dir.join("big"), vec![0; 65536]).unwrap();
        let mut c = Contents::default();
        for name in ["ok", "big", "missing"] {
            c.profiles.push(Profile {
                name: name.into(),
                key: dir.join(name).display().to_string(),
                ..Default::default()
            });
        }
        let mut team = Team::default();
        team.base.key = "-----BEGIN segreto".into();
        c.teams.insert("team".into(), team);
        let (raw, list) = prepare(&c, &Settings::default(), "pw").unwrap();
        std::fs::remove_dir_all(dir).unwrap();
        assert_eq!(
            list,
            [
                ("ok".into(), KeyState::Attached),
                ("big".into(), KeyState::Excluded),
                ("missing".into(), KeyState::Missing),
                ("team".into(), KeyState::Inline)
            ]
        );
        let trial = read(&raw, "pw").unwrap();
        let states: Vec<_> = trial.inventory.iter().map(|(_, state)| *state).collect();
        assert_eq!(states, [KeyState::Attached, KeyState::Missing, KeyState::Missing, KeyState::Inline]);
        let b: Bundle = serde_json::from_slice(&vault::unpack("pw", &raw).unwrap()).unwrap();
        assert_eq!(b.files.len(), 1);
        assert_eq!(b.files[&c.profiles[0].key], "file");
    }

    #[test]
    fn everything_travels_and_only_the_password_opens_it() {
        let key = std::env::temp_dir().join(format!("duckterm-chiave-{}", std::process::id()));
        std::fs::write(&key, "-----BEGIN segreto").unwrap();
        let named = |n: &str, host: &str| Profile {
            name: n.into(),
            host: host.into(),
            ..Profile::default()
        };
        let mut c = Contents {
            profiles: vec![
                Profile {
                    password: "pw".into(),
                    key: key.display().to_string(),
                    ..named("web", "nuovo")
                },
                named("db", "x"),
            ],
            ..Default::default()
        };
        c.teams.insert(
            "casa".into(),
            Team {
                agents: Reach::Read,
                ..Default::default()
            },
        );
        c.keys.insert("ANTHROPIC_API_KEY".into(), "k".into());
        let raw = write(
            &c,
            &Settings {
                scrollback: 77,
                ..Default::default()
            },
            "papera",
        )
        .unwrap();
        for hidden in ["segreto", "nuovo", "papera", "casa"] {
            assert!(!raw.windows(hidden.len()).any(|w| w == hidden.as_bytes()));
        }
        assert!(read(&raw, "sbagliata").is_err_and(|e| e == vault::Error::WrongPassword));
        let mut bent = raw.clone();
        bent[9] ^= 1;
        assert!(read(&bent, "papera").is_err() && read(&raw[..50], "papera").is_err() && read(b"", "").is_err());

        // Su un altro computer il file della chiave non c'è.
        std::fs::remove_file(&key).unwrap();
        let mut mine = Contents {
            profiles: vec![named("web", "vecchio")],
            ..Default::default()
        };
        let o = read(&raw, "papera").unwrap();
        assert_eq!(o.settings.as_ref().unwrap().scrollback, 77);
        assert_eq!(o.into(&mut mine, false), Count { new: 1, replaced: 0, kept: 1 });
        assert_eq!((mine.profiles.len(), mine.profiles[1].host.as_str()), (2, "vecchio"));
        assert_eq!((mine.teams["casa"].agents, mine.keys.len()), (Reach::Never, 0), "le chiavi degli agenti solo se richieste");
        mine.teams.get_mut("casa").unwrap().agents = Reach::Ask;
        assert_eq!(read(&raw, "papera").unwrap().into(&mut mine, true).replaced, 1);
        assert_eq!(mine.teams["casa"].agents, Reach::Ask);
        assert_eq!((mine.profiles[1].host.as_str(), mine.profiles[1].key.as_str()), ("nuovo", "-----BEGIN segreto"));
    }
}
