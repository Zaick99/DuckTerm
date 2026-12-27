//! La cassaforte delle connessioni.
//!
//! Due file, separati apposta:
//!
//! * `key.duck`   l'identità: i semi ML-KEM-1024 e X25519, chiusi con
//!   XChaCha20-Poly1305 sotto una chiave Argon2id ricavata dalla password;
//! * `vault.duck` le connessioni, chiuse con una chiave nuova a ogni salvataggio, ottenuta
//!   dall'incapsulamento ibrido ML-KEM-1024 + X25519 verso quell'identità.
//!
//! `vault.duck` da solo non contiene nulla che dipenda dalla password: chi ne copia uno oggi
//! per attaccarlo domani deve rompere sia ML-KEM-1024 sia X25519. Chi ha *entrambi* i file
//! deve invece indovinare la password, e lì conta Argon2id.

use crate::lang::tr;
use crate::tf;
use std::path::{Path, PathBuf};

use argon2::{Algorithm, Argon2, Params, Version};
use chacha20poly1305::{
    XChaCha20Poly1305, XNonce,
    aead::{Aead, KeyInit, Payload},
};
use ml_kem::{
    EncapsulationKey, KeyExport, MlKem1024, Seed,
    kem::Decapsulate,
};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha512};
use x25519_dalek::{PublicKey, StaticSecret};
use zeroize::Zeroizing;

use crate::model::Profile;

const KEY_MAGIC: &[u8; 8] = b"DUCKKEY1";
const VAULT_MAGIC: &[u8; 8] = b"DUCKVLT1";
const HISTORY_MAGIC: &[u8; 8] = b"DUCKHIS1";
const CONSOLE_MAGIC: &[u8; 8] = b"DUCKCON1";
const EK_LEN: usize = 1568;
const CT_LEN: usize = 1568;
const SEEDS: usize = 64 + 32;
const TAG: usize = 16;
/// Tetti per i parametri letti dal file: un file manomesso non deve poter esaurire la RAM.
const MAX_MEM_KIB: u32 = 1024 * 1024;
const MAX_PASSES: u32 = 16;
const MAX_LANES: u32 = 16;

#[cfg(not(test))]
const KDF: (u32, u32, u32) = if cfg!(target_os = "android") { (64 * 1024, 3, 1) } else { (256 * 1024, 3, 4) };
#[cfg(test)]
const KDF: (u32, u32, u32) = (64, 1, 1);

#[derive(Default, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Contents {
    pub profiles: Vec<Profile>,
    /// L'icona scelta per un gruppo: nome del gruppo, nome dell'icona.
    pub groups: std::collections::BTreeMap<String, String>,
    /// I gruppi chiusi nell'elenco delle connessioni.
    #[serde(default)]
    pub folded: std::collections::BTreeSet<String>,
}

#[derive(Debug, PartialEq)]
pub enum Error {
    WrongPassword,
    Mismatch,
    Damaged(&'static str),
    Io(String),
}

impl std::fmt::Display for Error {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Error::WrongPassword => f.write_str(tr("Password errata, oppure key.duck è stato alterato")),
            Error::Mismatch => f.write_str(tr("vault.duck è stato chiuso con un'altra chiave: serve il suo key.duck")),
            Error::Damaged(what) => f.write_str(&tf!("{} è danneggiato", what)),
            Error::Io(e) => f.write_str(e),
        }
    }
}

impl From<std::io::Error> for Error {
    fn from(e: std::io::Error) -> Self {
        Error::Io(e.to_string())
    }
}

type Dk = ml_kem::DecapsulationKey<MlKem1024>;
type Ek = EncapsulationKey<MlKem1024>;

struct Identity {
    kem: Dk,
    x: StaticSecret,
    seeds: Zeroizing<[u8; SEEDS]>,
}

impl Identity {
    fn from_seeds(seeds: Zeroizing<[u8; SEEDS]>) -> Self {
        let kem_seed = Seed::try_from(&seeds[..64]).expect("64 byte");
        let x: [u8; 32] = seeds[64..].try_into().expect("32 byte");
        Self { kem: Dk::from_seed(kem_seed), x: StaticSecret::from(x), seeds }
    }

    fn ek(&self) -> &Ek {
        self.kem.encapsulation_key()
    }

    /// Impronta della parte pubblica: dice a quale chiave appartiene un `vault.duck`.
    fn id(&self) -> [u8; 32] {
        whose(self.ek(), &PublicKey::from(&self.x))
    }
}

/// La sola parte pubblica dell'identità: chi ce l'ha può chiudere qualcosa, non aprirla.
pub struct Lid {
    ek: Ek,
    x: PublicKey,
    id: [u8; 32],
}

impl Lid {
    fn of(i: &Identity) -> Self {
        Self { ek: i.ek().clone(), x: PublicKey::from(&i.x), id: i.id() }
    }

    /// Quella dell'ultima cassaforte aperta qui.
    pub fn load(dir: &Path) -> Option<Self> {
        let raw = std::fs::read(dir.join("public.duck")).ok().filter(|r| r.len() == EK_LEN + 32)?;
        let ek = Ek::new((&raw[..EK_LEN]).try_into().ok()?).ok()?;
        let x: [u8; 32] = raw[EK_LEN..].try_into().ok()?;
        let x = PublicKey::from(x);
        // Il file delle connessioni dice di chi è: una chiave d'altri non serve.
        let id = whose(&ek, &x);
        let vault = std::fs::read(vault_path(dir)).ok()?;
        (vault.get(8..40)? == id).then_some(Self { ek, x, id })
    }

    pub fn seal(&self, plain: &[u8]) -> Result<Vec<u8>, Error> {
        encrypt_as(CONSOLE_MAGIC, self, plain)
    }
}

fn whose(ek: &Ek, x: &PublicKey) -> [u8; 32] {
    let mut h = Sha512::new();
    h.update(b"DuckTerm identity v1");
    h.update(ek.to_bytes());
    h.update(x.as_bytes());
    h.finalize()[..32].try_into().expect("32 byte")
}

pub struct Vault {
    dir: PathBuf,
    identity: Identity,
    pub data: Contents,
    /// Il file e il suo contenuto all'ultima lettura o scrittura: se è cambiato, un'altra finestra
    /// ha salvato qualcosa.
    base: (u64, Contents),
}

fn mark(raw: &[u8]) -> u64 {
    use std::hash::{BuildHasher, RandomState};
    static S: std::sync::OnceLock<RandomState> = std::sync::OnceLock::new();
    S.get_or_init(RandomState::new).hash_one(raw)
}

/// Le modifiche fatte qui, sopra a quelle fatte altrove dopo `base`.
fn merge(base: &Contents, mine: &Contents, other: Contents) -> Contents {
    let named = |c: &Contents, n: &str| c.profiles.iter().find(|p| p.name == n).cloned();
    let mut out = other;
    for p in &mine.profiles {
        if named(base, &p.name).as_ref() != Some(p) {
            out.profiles.retain(|x| x.name != p.name);
            out.profiles.push(p.clone());
        }
    }
    out.profiles.retain(|x| named(base, &x.name).is_none() || named(mine, &x.name).is_some());
    out.profiles.sort_by_key(|p| p.name.to_lowercase());
    for k in base.groups.keys().chain(mine.groups.keys()) {
        match mine.groups.get(k) {
            v if v == base.groups.get(k) => {}
            Some(v) => drop(out.groups.insert(k.clone(), v.clone())),
            None => drop(out.groups.remove(k)),
        }
    }
    out.folded.clone_from(&mine.folded);
    out
}

fn key_path(dir: &Path) -> PathBuf {
    dir.join("key.duck")
}
fn vault_path(dir: &Path) -> PathBuf {
    dir.join("vault.duck")
}

fn random<const N: usize>() -> Result<[u8; N], Error> {
    let mut b = [0u8; N];
    getrandom::fill(&mut b).map_err(|e| Error::Io(tf!("Generatore casuale non disponibile: {}", e)))?;
    Ok(b)
}

fn derive(password: &str, salt: &[u8], (m, t, p): (u32, u32, u32)) -> Result<Zeroizing<[u8; 32]>, Error> {
    let params = Params::new(m, t, p, Some(32)).map_err(|_| Error::Damaged("key.duck"))?;
    let mut key = Zeroizing::new([0u8; 32]);
    Argon2::new(Algorithm::Argon2id, Version::V0x13, params)
        .hash_password_into(password.as_bytes(), salt, key.as_mut())
        .map_err(|e| Error::Io(format!("Argon2id: {e}")))?;
    Ok(key)
}

/// Combina i due segreti legandoli a tutto ciò che è pubblico nello scambio, così la chiave
/// resta al sicuro finché *uno* dei due schemi regge.
fn combine(ss_kem: &[u8], ss_x: &[u8], ct: &[u8], eph: &[u8], id: &[u8]) -> Zeroizing<[u8; 32]> {
    let mut h = Sha512::new();
    h.update(b"DuckTerm hybrid ML-KEM-1024+X25519 v1");
    for part in [ss_kem, ss_x, ct, eph, id] {
        h.update(part);
    }
    let mut full = h.finalize();
    let mut key = Zeroizing::new([0u8; 32]);
    key.copy_from_slice(&full[..32]);
    zeroize::Zeroize::zeroize(full.as_mut_slice());
    key
}

fn seal(key: &[u8; 32], nonce: &[u8; 24], aad: &[u8], msg: &[u8]) -> Vec<u8> {
    XChaCha20Poly1305::new(key.into())
        .encrypt(&XNonce::from(*nonce), Payload { msg, aad })
        .expect("messaggio entro i limiti")
}

fn open(key: &[u8; 32], nonce: &[u8; 24], aad: &[u8], ct: &[u8]) -> Option<Zeroizing<Vec<u8>>> {
    XChaCha20Poly1305::new(key.into()).decrypt(&XNonce::from(*nonce), Payload { msg: ct, aad }).ok().map(Zeroizing::new)
}

/// Scrive accanto e poi rinomina: un'interruzione lascia il file vecchio, mai mezzo file.
pub fn write_atomic(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    use std::io::Write;
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    let tmp = path.with_extension("tmp");
    let _ = std::fs::remove_file(&tmp);
    let mut opt = std::fs::OpenOptions::new();
    opt.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        opt.mode(0o600);
    }
    let mut f = opt.open(&tmp)?;
    f.write_all(bytes)?;
    f.sync_all()?;
    drop(f);
    std::fs::rename(&tmp, path)
}

impl Vault {
    pub fn exists(dir: &Path) -> bool {
        key_path(dir).exists() || vault_path(dir).exists()
    }

    pub fn create(dir: &Path, password: &str) -> Result<Vault, Error> {
        if Self::exists(dir) {
            return Err(Error::Io(tr("La cassaforte esiste già").into()));
        }
        let mut v = Vault {
            dir: dir.into(),
            identity: Identity::from_seeds(Zeroizing::new(random::<SEEDS>()?)),
            data: Contents::default(),
            base: Default::default(),
        };
        v.write_key(password)?;
        v.save()?;
        Ok(v)
    }

    pub fn unlock(dir: &Path, password: &str) -> Result<Vault, Error> {
        let raw = std::fs::read(key_path(dir)).map_err(|e| Error::Io(format!("key.duck: {e}")))?;
        const HEAD: usize = 8 + 12 + 16 + 24;
        if raw.len() != HEAD + SEEDS + TAG || &raw[..8] != KEY_MAGIC {
            return Err(Error::Damaged("key.duck"));
        }
        let n = |at: usize| u32::from_le_bytes(raw[at..at + 4].try_into().expect("4 byte"));
        let kdf = (n(8), n(12), n(16));
        if kdf.0 > MAX_MEM_KIB || kdf.1 > MAX_PASSES || kdf.2 > MAX_LANES {
            return Err(Error::Damaged("key.duck"));
        }
        let kek = derive(password, &raw[20..36], kdf)?;
        let nonce = raw[36..HEAD].try_into().expect("24 byte");
        let plain = open(&kek, &nonce, &raw[..36], &raw[HEAD..]).ok_or(Error::WrongPassword)?;
        let mut seeds = Zeroizing::new([0u8; SEEDS]);
        seeds.copy_from_slice(&plain);
        let identity = Identity::from_seeds(seeds);
        let mut seen = 0;
        let data = match std::fs::read(vault_path(dir)) {
            Ok(raw) => {
                seen = mark(&raw);
                decrypt(&identity, &raw)?
            }
            // Creazione interrotta fra i due file: l'identità c'è, le connessioni non ancora.
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Contents::default(),
            Err(e) => return Err(e.into()),
        };
        Ok(Vault { dir: dir.into(), identity, base: (seen, data.clone()), data })
    }

    pub fn save(&mut self) -> Result<(), Error> {
        // Due finestre che salvano insieme aspettano il loro turno.
        let turn = std::fs::File::create(self.dir.join("vault.lock"));
        let _turn = turn.as_ref().is_ok_and(|f| f.lock().is_ok());
        if let Ok(raw) = std::fs::read(vault_path(&self.dir))
            && self.base.0 != 0
            && mark(&raw) != self.base.0
        {
            self.data = merge(&self.base.1, &self.data, decrypt(&self.identity, &raw)?);
        }
        let raw = encrypt(&self.identity, &self.data)?;
        write_atomic(&vault_path(&self.dir), &raw)?;
        self.base = (mark(&raw), self.data.clone());
        Ok(())
    }

    /// I comandi ricordati, chiusi con la stessa chiave delle connessioni.
    pub fn save_history(&self, plain: &[u8]) -> Result<(), Error> {
        write_atomic(&self.dir.join("history.duck"), &encrypt_as(HISTORY_MAGIC, &Lid::of(&self.identity), plain)?)?;
        Ok(())
    }

    /// Persa o illeggibile, la storia ricomincia: non deve impedire di aprire la cassaforte.
    /// La parte pubblica, lasciata anche su disco per chi scrive a cassaforte chiusa.
    pub fn lid(&self) -> Lid {
        let l = Lid::of(&self.identity);
        let raw = [l.ek.to_bytes().as_slice(), l.x.as_bytes()].concat();
        if std::fs::read(self.dir.join("public.duck")).ok().as_ref() != Some(&raw) {
            let _ = write_atomic(&self.dir.join("public.duck"), &raw);
        }
        l
    }

    pub fn unseal(&self, raw: &[u8]) -> Option<Zeroizing<Vec<u8>>> {
        decrypt_as(CONSOLE_MAGIC, "console", &self.identity, raw).ok()
    }

    pub fn load_history(&self) -> Option<Zeroizing<Vec<u8>>> {
        let raw = std::fs::read(self.dir.join("history.duck")).ok()?;
        decrypt_as(HISTORY_MAGIC, "history.duck", &self.identity, &raw).ok()
    }

    /// Richiude la stessa identità sotto una password nuova: `vault.duck` non cambia.
    pub fn change_password(&self, password: &str) -> Result<(), Error> {
        self.write_key(password)
    }

    fn write_key(&self, password: &str) -> Result<(), Error> {
        let mut out = Vec::with_capacity(172);
        out.extend_from_slice(KEY_MAGIC);
        for n in [KDF.0, KDF.1, KDF.2] {
            out.extend_from_slice(&n.to_le_bytes());
        }
        out.extend_from_slice(&random::<16>()?);
        let kek = derive(password, &out[20..36], KDF)?;
        let nonce = random::<24>()?;
        let ct = seal(&kek, &nonce, &out, self.identity.seeds.as_ref());
        out.extend_from_slice(&nonce);
        out.extend_from_slice(&ct);
        write_atomic(&key_path(&self.dir), &out)?;
        Ok(())
    }
}

fn encrypt(to: &Identity, data: &Contents) -> Result<Vec<u8>, Error> {
    let plain = Zeroizing::new(serde_json::to_vec(data).map_err(|e| Error::Io(e.to_string()))?);
    encrypt_as(VAULT_MAGIC, &Lid::of(to), &plain)
}

/// `magic` è autenticato: un file non può passare per un altro.
fn encrypt_as(magic: &[u8; 8], to: &Lid, plain: &[u8]) -> Result<Vec<u8>, Error> {
    let m = Zeroizing::new(random::<32>()?);
    let (ct, ss_kem) = to.ek.encapsulate_deterministic(&(*m).into());
    let eph = StaticSecret::from(random::<32>()?);
    let eph_pub = PublicKey::from(&eph);
    let ss_x = eph.diffie_hellman(&to.x);
    let key = combine(&ss_kem, ss_x.as_bytes(), &ct, eph_pub.as_bytes(), &to.id);

    let nonce = random::<24>()?;
    let mut out = Vec::with_capacity(8 + 32 + CT_LEN + 32 + 24 + plain.len() + TAG);
    out.extend_from_slice(magic);
    out.extend_from_slice(&to.id);
    out.extend_from_slice(&ct);
    out.extend_from_slice(eph_pub.as_bytes());
    let body = seal(&key, &nonce, &out, plain);
    out.extend_from_slice(&nonce);
    out.extend_from_slice(&body);
    Ok(out)
}

fn decrypt(me: &Identity, raw: &[u8]) -> Result<Contents, Error> {
    let plain = decrypt_as(VAULT_MAGIC, "vault.duck", me, raw)?;
    serde_json::from_slice(&plain).map_err(|_| Error::Damaged("vault.duck"))
}

fn decrypt_as(magic: &[u8; 8], name: &'static str, me: &Identity, raw: &[u8]) -> Result<Zeroizing<Vec<u8>>, Error> {
    let bad = || Error::Damaged(name);
    const HEAD: usize = 8 + 32 + CT_LEN + 32;
    if raw.len() < HEAD + 24 + TAG || &raw[..8] != magic {
        return Err(bad());
    }
    let id = me.id();
    if raw[8..40] != id {
        return Err(Error::Mismatch);
    }
    let ct = &raw[40..40 + CT_LEN];
    let eph: [u8; 32] = raw[40 + CT_LEN..HEAD].try_into().expect("32 byte");
    let ss_kem = me.kem.decapsulate_slice(ct).map_err(|_| bad())?;
    let ss_x = me.x.diffie_hellman(&PublicKey::from(eph));
    let key = combine(&ss_kem, ss_x.as_bytes(), ct, &eph, &id);
    let nonce = raw[HEAD..HEAD + 24].try_into().expect("24 byte");
    open(&key, &nonce, &raw[..HEAD], &raw[HEAD + 24..]).ok_or_else(bad)
}

const _: () = assert!(EK_LEN == CT_LEN);

#[cfg(test)]
mod tests {
    use super::*;

    fn dir(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("duckterm-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        d
    }

    fn sample() -> Profile {
        Profile { name: "nas".into(), host: "nas.example.local".into(), password: "hunter2".into(), ..Default::default() }
    }

    #[test]
    fn round_trip_and_nothing_in_clear() {
        let d = dir("rt");
        let mut v = Vault::create(&d, "papera").unwrap();
        v.data.profiles.push(sample());
        v.save().unwrap();
        for f in ["key.duck", "vault.duck"] {
            let raw = std::fs::read(d.join(f)).unwrap();
            for s in ["hunter2", "nas.example", "papera"] {
                assert!(!raw.windows(s.len()).any(|w| w == s.as_bytes()), "{s} in {f}");
            }
        }
        assert!(Vault::unlock(&d, "papera").unwrap().data == v.data);
        assert_eq!(Vault::unlock(&d, "Papera").err(), Some(Error::WrongPassword));
        assert!(Vault::create(&d, "x").is_err(), "non deve sovrascrivere");
    }

    #[test]
    fn closed_with_the_lid_opened_with_the_vault() {
        let d = dir("lid");
        let v = Vault::create(&d, "a").unwrap();
        assert!(Lid::load(&d).is_none());
        v.lid();
        let raw = Lid::load(&d).unwrap().seal(b"ls -l").unwrap();
        assert_eq!(v.unseal(&raw).unwrap().as_slice(), b"ls -l");
        assert!(Vault::create(&dir("lid2"), "a").unwrap().unseal(&raw).is_none());
    }

    #[test]
    fn two_windows_keep_both_changes() {
        let d = dir("due");
        let named = |n: &str| Profile { name: n.into(), ..sample() };
        let mut a = Vault::create(&d, "x").unwrap();
        a.data.profiles.extend([named("tolta"), named("cambiata")]);
        a.save().unwrap();
        let mut b = Vault::unlock(&d, "x").unwrap();
        a.data.profiles.push(named("di a"));
        a.data.profiles.iter_mut().find(|p| p.name == "cambiata").unwrap().port = 2222;
        a.save().unwrap();
        b.data.profiles.retain(|p| p.name != "tolta");
        b.data.profiles.push(named("di b"));
        b.save().unwrap();
        let names: Vec<_> = b.data.profiles.iter().map(|p| (p.name.as_str(), p.port)).collect();
        assert_eq!(names, [("cambiata", 2222), ("di a", 22), ("di b", 22)]);
        assert!(Vault::unlock(&d, "x").unwrap().data == b.data);
    }

    #[test]
    fn every_save_uses_a_new_key() {
        let d = dir("fresh");
        let mut v = Vault::create(&d, "a").unwrap();
        let a = std::fs::read(d.join("vault.duck")).unwrap();
        v.save().unwrap();
        let b = std::fs::read(d.join("vault.duck")).unwrap();
        assert_eq!(a[..40], b[..40]);
        assert_ne!(a[40..40 + CT_LEN], b[40..40 + CT_LEN]);
    }

    #[test]
    fn any_flipped_byte_is_refused() {
        let d = dir("tamper");
        let v = Vault::create(&d, "a").unwrap();
        let good = encrypt(&v.identity, &v.data).unwrap();
        for at in [0, 20, 100, 1600, 1620, 1650, good.len() - 1] {
            let mut bad = good.clone();
            bad[at] ^= 1;
            assert!(decrypt(&v.identity, &bad).is_err(), "byte {at}");
        }
        for len in [0, 7, 40, 1700] {
            assert!(decrypt(&v.identity, &good[..len.min(good.len() - 1)]).is_err());
        }
        // I parametri Argon2 sono autenticati e hanno un tetto.
        let k = d.join("key.duck");
        let mut raw = std::fs::read(&k).unwrap();
        raw[8..12].copy_from_slice(&u32::MAX.to_le_bytes());
        std::fs::write(&k, raw).unwrap();
        assert_eq!(Vault::unlock(&d, "a").err(), Some(Error::Damaged("key.duck")));
    }

    #[test]
    fn change_password_keeps_the_vault() {
        let d = dir("pw");
        let mut v = Vault::create(&d, "vecchia").unwrap();
        v.data.profiles.push(sample());
        v.save().unwrap();
        let before = std::fs::read(d.join("vault.duck")).unwrap();
        v.change_password("nuova").unwrap();
        assert_eq!(before, std::fs::read(d.join("vault.duck")).unwrap());
        assert_eq!(Vault::unlock(&d, "vecchia").err(), Some(Error::WrongPassword));
        assert_eq!(Vault::unlock(&d, "nuova").unwrap().data.profiles.len(), 1);
    }

    #[test]
    fn foreign_key_is_named() {
        let (a, b) = (dir("ka"), dir("kb"));
        Vault::create(&a, "a").unwrap();
        Vault::create(&b, "b").unwrap();
        std::fs::copy(a.join("vault.duck"), b.join("vault.duck")).unwrap();
        assert_eq!(Vault::unlock(&b, "b").err(), Some(Error::Mismatch));
    }

    #[test]
    fn history_is_sealed_and_is_not_a_vault() {
        let d = dir("history");
        let v = Vault::create(&d, "papera gialla").unwrap();
        v.save_history(b"[\"mysql -psegreta\"]").unwrap();
        let raw = std::fs::read(d.join("history.duck")).unwrap();
        assert!(!raw.windows(7).any(|w| w == b"segreta"));
        let v = Vault::unlock(&d, "papera gialla").unwrap();
        assert_eq!(v.load_history().unwrap().as_slice(), b"[\"mysql -psegreta\"]");
        std::fs::copy(d.join("history.duck"), d.join("vault.duck")).unwrap();
        assert!(Vault::unlock(&d, "papera gialla").is_err());
        std::fs::remove_dir_all(d).unwrap();
    }
}
