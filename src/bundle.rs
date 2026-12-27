//! Tutta la configurazione in un file solo, chiuso con la password della cassaforte da cui viene.

use std::collections::BTreeMap;
use std::path::Path;

use serde::{Deserialize, Serialize};
use zeroize::Zeroizing;

use crate::lang::tr;
use crate::model::Settings;
use crate::vault::{self, Contents};

pub const EXT: &str = "duckterm";

#[derive(Serialize, Deserialize, Default)]
#[serde(default)]
struct Bundle {
    version: String,
    contents: Contents,
    settings: Option<Settings>,
    /// I file delle chiavi private a cui le connessioni puntano: percorso e testo.
    files: BTreeMap<String, String>,
    /// Le impronte già accettate dei server: host, porta, impronta.
    hosts: Vec<(String, u16, String)>,
}

/// Cosa è arrivato, da dire a chi ha importato.
#[derive(Default, PartialEq, Debug)]
pub struct Count {
    pub new: usize,
    pub replaced: usize,
    pub kept: usize,
}

fn text_of(key: &str) -> Option<String> {
    if key.trim().is_empty() || key.contains("-----BEGIN") || key.trim_start().starts_with("PuTTY-User-Key-File") {
        return None;
    }
    std::fs::read_to_string(crate::session::expand(key.trim())).ok().filter(|t| t.len() < 64 * 1024)
}

/// `password` va già controllata: è quella che servirà per riaprire il file.
pub fn write(contents: &Contents, settings: &Settings, password: &str) -> Result<Vec<u8>, vault::Error> {
    let all = contents.profiles.iter().chain(contents.teams.values().map(|t| &t.base));
    let files = all.filter_map(|p| Some((p.key.trim().to_string(), text_of(&p.key)?))).collect();
    let mut hosts: Vec<_> = contents.profiles.iter().filter_map(|p| Some((p.host.trim().to_string(), p.port, crate::store::trusted(p.host.trim(), p.port)?))).collect();
    hosts.sort();
    hosts.dedup();
    let b = Bundle { version: env!("CARGO_PKG_VERSION").into(), contents: contents.clone(), settings: Some(settings.clone()), files, hosts };
    let plain = Zeroizing::new(serde_json::to_vec(&b).map_err(|e| vault::Error::Io(e.to_string()))?);
    vault::pack(password, &plain)
}

pub struct Open {
    contents: Contents,
    pub settings: Option<Settings>,
    hosts: Vec<(String, u16, String)>,
}

pub fn read(raw: &[u8], password: &str) -> Result<Open, vault::Error> {
    let plain = vault::unpack(password, raw)?;
    let mut b: Bundle = serde_json::from_slice(&plain).map_err(|_| vault::Error::Damaged("DuckTerm"))?;
    let Bundle { contents, files, .. } = &mut b;
    // Una chiave che su questo computer non c'è entra nella connessione, e quindi nella cassaforte.
    for p in contents.profiles.iter_mut().chain(contents.teams.values_mut().map(|t| &mut t.base)) {
        if let Some(t) = files.get(p.key.trim())
            && text_of(&p.key).as_ref() != Some(t)
        {
            p.key.clone_from(t);
        }
    }
    Ok(Open { contents: b.contents, settings: b.settings, hosts: b.hosts })
}

impl Open {
    /// Le impronte dei server mai visti qui. Una diversa da quella nota non passa: la si chiede.
    pub fn trust(&self) {
        for (h, port, f) in &self.hosts {
            if crate::store::trusted(h, *port).is_none() {
                let _ = crate::store::trust_host(h, *port, f);
            }
        }
    }

    /// Aggiunge ciò che manca; ciò che ha lo stesso nome si sostituisce solo se `over`.
    pub fn into(self, mine: &mut Contents, over: bool) -> Count {
        let mut n = Count::default();
        for p in self.contents.profiles {
            match mine.profiles.iter_mut().find(|q| q.name == p.name) {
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
        join(&mut mine.groups, self.contents.groups, over);
        join(&mut mine.teams, self.contents.teams, over);
        join(&mut mine.folders, self.contents.folders, over);
        join(&mut mine.keys, self.contents.keys, over);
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
    fn everything_travels_and_only_the_password_opens_it() {
        let key = std::env::temp_dir().join(format!("duckterm-chiave-{}", std::process::id()));
        std::fs::write(&key, "-----BEGIN segreto").unwrap();
        let named = |n: &str, host: &str| Profile { name: n.into(), host: host.into(), ..Profile::default() };
        let mut c = Contents { profiles: vec![Profile { password: "pw".into(), key: key.display().to_string(), ..named("web", "nuovo") }, named("db", "x")], ..Default::default() };
        c.teams.insert("casa".into(), Team { agents: Reach::Read, ..Default::default() });
        c.keys.insert("ANTHROPIC_API_KEY".into(), "k".into());
        let raw = write(&c, &Settings { scrollback: 77, ..Default::default() }, "papera").unwrap();
        for hidden in ["segreto", "nuovo", "papera", "casa"] {
            assert!(!raw.windows(hidden.len()).any(|w| w == hidden.as_bytes()));
        }
        assert!(read(&raw, "sbagliata").is_err_and(|e| e == vault::Error::WrongPassword));
        let mut bent = raw.clone();
        bent[9] ^= 1;
        assert!(read(&bent, "papera").is_err() && read(&raw[..50], "papera").is_err() && read(b"", "").is_err());

        // Su un altro computer il file della chiave non c'è.
        std::fs::remove_file(&key).unwrap();
        let mut mine = Contents { profiles: vec![named("web", "vecchio")], ..Default::default() };
        let o = read(&raw, "papera").unwrap();
        assert_eq!(o.settings.as_ref().unwrap().scrollback, 77);
        assert_eq!(o.into(&mut mine, false), Count { new: 1, replaced: 0, kept: 1 });
        assert_eq!((mine.profiles.len(), mine.profiles[1].host.as_str()), (2, "vecchio"));
        assert_eq!((mine.teams["casa"].agents, mine.keys.len()), (Reach::Read, 1));
        assert_eq!(read(&raw, "papera").unwrap().into(&mut mine, true).replaced, 1);
        assert_eq!((mine.profiles[1].host.as_str(), mine.profiles[1].key.as_str()), ("nuovo", "-----BEGIN segreto"));
    }
}
