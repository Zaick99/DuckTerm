//! Dove stanno i file, le preferenze e gli host conosciuti.

use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::OnceLock;

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use crate::model::Settings;
use crate::vault::write_atomic;

static DIR: OnceLock<PathBuf> = OnceLock::new();

/// Su Android la cartella la conosce solo l'attività: la passa all'avvio.
pub fn set_dir(dir: PathBuf) {
    let _ = DIR.set(dir);
}

pub fn dir() -> &'static PathBuf {
    DIR.get_or_init(|| {
        if let Some(d) = std::env::var_os("DUCKTERM_HOME") {
            return d.into();
        }
        let var = |k: &str| std::env::var_os(k).filter(|v| !v.is_empty()).map(PathBuf::from);
        let base = if cfg!(windows) {
            var("APPDATA")
        } else if cfg!(target_os = "macos") {
            var("HOME").map(|h| h.join("Library/Application Support"))
        } else {
            var("XDG_CONFIG_HOME").or_else(|| var("HOME").map(|h| h.join(".config")))
        };
        base.unwrap_or_else(|| ".".into()).join("duck").join("DuckTerm")
    })
}

/// La cartella dei dati è solo di chi la usa.
pub fn private() {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        if std::fs::create_dir_all(dir()).is_ok() {
            let _ = std::fs::set_permissions(dir(), std::fs::Permissions::from_mode(0o700));
        }
    }
}

const SETTINGS_SCHEMA: u32 = 1;

fn read_preferences(path: &std::path::Path) -> std::io::Result<Settings> {
    use std::io::{Error, ErrorKind};
    let raw = match std::fs::read(path) {
        Ok(raw) => raw,
        Err(e) if e.kind() == ErrorKind::NotFound && !path.is_symlink() => {
            return Ok(Settings::default());
        }
        Err(e) => return Err(e),
    };
    // Schema 0: oggetto piatto senza versione. I campi introdotti dopo usano i default di Settings.
    let invalid = || {
        Error::new(
            ErrorKind::InvalidData,
            crate::lang::tr("Preferenze illeggibili o di una versione più recente. Ripara o sposta settings.json e riprova."),
        )
    };
    #[derive(Deserialize)]
    struct Header {
        #[serde(default)]
        schema: u32,
    }
    if raw.iter().find(|c| !c.is_ascii_whitespace()) != Some(&b'{') || serde_json::from_slice::<Header>(&raw).map_err(|_| invalid())?.schema > SETTINGS_SCHEMA {
        return Err(invalid());
    }
    serde_json::from_slice(&raw).map_err(|_| invalid())
}

fn write_preferences(path: &std::path::Path, s: &Settings) -> std::io::Result<()> {
    // Ricontrolla anche se l'originale è cambiato dopo l'avvio; si può riprovare dopo la riparazione.
    read_preferences(path)?;
    let mut value = serde_json::to_value(s)?;
    value["schema"] = SETTINGS_SCHEMA.into();
    let bytes = serde_json::to_vec_pretty(&value)?;
    serde_json::from_slice::<Settings>(&bytes)?;
    write_atomic(path, &bytes)
}

pub fn try_load_settings() -> std::io::Result<Settings> {
    read_preferences(&dir().join("settings.json"))
}

pub fn load_settings() -> Settings {
    try_load_settings().unwrap_or_else(|e| {
        eprintln!("settings.json: {e}");
        Settings::default()
    })
}

pub fn save_settings(s: &Settings) -> std::io::Result<()> {
    write_preferences(&dir().join("settings.json"), s)
}

/// Le impronte dei server. Fuori dalla cassaforte, perché servono anche quando è chiusa:
/// i nomi degli host sono salati e ridotti a hash, come in `HashKnownHosts` di OpenSSH.
#[derive(Default, Serialize, Deserialize)]
struct Known {
    salt: String,
    hosts: BTreeMap<String, String>,
}

#[derive(Debug, PartialEq)]
pub enum HostCheck {
    Known,
    Unknown,
    /// L'impronta salvata, diversa da quella presentata.
    Changed(String),
}

// Un salvataggio alla volta: due schede possono confermare un host nello stesso momento.
static LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());

fn known_path() -> PathBuf {
    dir().join("known_hosts.json")
}

fn load_known() -> std::io::Result<Known> {
    match std::fs::read(known_path()) {
        Ok(b) => serde_json::from_slice(&b).map_err(Into::into),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
            let mut salt = [0u8; 16];
            getrandom::fill(&mut salt).map_err(std::io::Error::other)?;
            Ok(Known {
                salt: salt.iter().map(|b| format!("{b:02x}")).collect(),
                hosts: BTreeMap::new(),
            })
        }
        Err(e) => Err(e),
    }
}

fn slot(k: &Known, host: &str, port: u16) -> String {
    let h = Sha256::digest(format!("{}|{}|{port}", k.salt, host.to_lowercase()));
    h.iter().map(|b| format!("{b:02x}")).collect()
}

pub fn check_host(host: &str, port: u16, fingerprint: &str) -> std::io::Result<HostCheck> {
    let _g = LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let k = load_known()?;
    Ok(match k.hosts.get(&slot(&k, host, port)) {
        None => HostCheck::Unknown,
        Some(f) if f == fingerprint => HostCheck::Known,
        Some(f) => HostCheck::Changed(f.clone()),
    })
}

/// L'impronta accettata per quel server.
pub fn trusted(host: &str, port: u16) -> Option<String> {
    let _g = LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let k = load_known().ok()?;
    k.hosts.get(&slot(&k, host, port)).cloned()
}

pub fn trust_host(host: &str, port: u16, fingerprint: &str) -> std::io::Result<()> {
    let _g = LOCK.lock().unwrap_or_else(|e| e.into_inner());
    // Anche fra due finestre: chi rilegge per secondo trova già l'altro.
    let _turn = known_lock()?;
    let mut k = load_known()?;
    let s = slot(&k, host, port);
    k.hosts.insert(s, fingerprint.into());
    write_atomic(&known_path(), &serde_json::to_vec_pretty(&k)?)
}

fn known_lock() -> std::io::Result<std::fs::File> {
    let file = std::fs::File::create(dir().join("known_hosts.lock"))?;
    file.lock()?;
    Ok(file)
}

/// Verifica e inserimento sotto lo stesso lock: mai sostituire una fiducia locale.
pub fn import_hosts(hosts: &[(String, u16, String)]) -> std::io::Result<()> {
    if hosts.is_empty() {
        return Ok(());
    }
    let _g = LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let _turn = known_lock()?;
    let mut k = load_known()?;
    let before = k.hosts.len();
    for (host, port, fingerprint) in hosts {
        let key = slot(&k, host, *port);
        k.hosts.entry(key).or_insert_with(|| fingerprint.clone());
    }
    if k.hosts.len() != before {
        write_atomic(&known_path(), &serde_json::to_vec_pretty(&k)?)?;
    }
    Ok(())
}

// ---- pezzi lasciati a metà ----

/// Sotto quale nome tenere ciò che riguarda una macchina: salato e ridotto a hash, come gli host.
pub fn machine(user: &str, host: &str, port: u16) -> String {
    let _g = LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let Ok(_turn) = known_lock() else {
        return String::new();
    };
    let new = !known_path().exists();
    let Ok(k) = load_known() else {
        return String::new();
    };
    if new && !serde_json::to_vec_pretty(&k).is_ok_and(|b| write_atomic(&known_path(), &b).is_ok()) {
        return String::new();
    }
    slot(&k, &format!("{user}@{host}"), port)
}

type Pieces = BTreeMap<String, Vec<String>>;

fn load_pieces() -> Pieces {
    std::fs::read(dir().join("pieces.json"))
        .ok()
        .and_then(|b| serde_json::from_slice(&b).ok())
        .unwrap_or_default()
}

/// I file non finiti lasciati su quella macchina.
pub fn pieces(key: &str) -> Vec<String> {
    let _g = LOCK.lock().unwrap_or_else(|e| e.into_inner());
    load_pieces().remove(key).unwrap_or_default()
}

/// Ne aggiunge o ne toglie uno.
pub fn piece(key: &str, path: &str, add: bool) {
    let _g = LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let mut all = load_pieces();
    let had = all.get(key).is_some_and(|l| l.iter().any(|p| p == path));
    if key.is_empty() || had == add {
        return;
    }
    let l = all.entry(key.into()).or_default();
    l.retain(|p| p != path);
    if add {
        l.push(path.into());
    }
    all.retain(|_, l| !l.is_empty());
    if let Ok(b) = serde_json::to_vec_pretty(&all) {
        let _ = write_atomic(&dir().join("pieces.json"), &b);
    }
}
#[cfg(test)]
mod backup_tests {
    use super::*;

    #[test]
    fn settings_migrate_and_protect_original() {
        let dir = std::env::temp_dir().join(format!("duck-settings-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("settings.json");
        assert_eq!(read_preferences(&file).unwrap(), Settings::default());
        for bad in ["{", "[]", r#"{"scrollback":"invalid"}"#, r#"{"schema":99}"#] {
            std::fs::write(&file, bad).unwrap();
            assert_eq!(read_preferences(&file).unwrap_err().kind(), std::io::ErrorKind::InvalidData);
            assert!(write_preferences(&file, &Settings::default()).is_err());
            assert_eq!(std::fs::read_to_string(&file).unwrap(), bad);
        }
        std::fs::write(&file, r#"{"scrollback":77,"language":"it"}"#).unwrap();
        let old = read_preferences(&file).unwrap();
        assert_eq!(old.scrollback, 77);
        write_preferences(&file, &old).unwrap();
        assert_eq!(read_preferences(&file).unwrap(), old);
        assert!(std::fs::read_to_string(&file).unwrap().contains("\"schema\""));
        let previous = std::fs::read(&file).unwrap();
        std::fs::create_dir(file.with_extension("tmp")).unwrap();
        assert!(write_preferences(&file, &Settings::default()).is_err());
        assert_eq!(std::fs::read(&file).unwrap(), previous);
        std::fs::remove_dir(file.with_extension("tmp")).unwrap();
        write_preferences(&file, &Settings::default()).unwrap();
        assert_eq!(read_preferences(&file).unwrap(), Settings::default());
        std::fs::remove_file(&file).unwrap();
        std::fs::create_dir(&file).unwrap();
        assert!(read_preferences(&file).is_err());
        std::fs::remove_dir_all(dir).unwrap();
    }
}
