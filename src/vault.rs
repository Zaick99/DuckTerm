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
//!
//! Chiudere verso una chiave pubblica può farlo chiunque: nei formati che finiscono in `2` la
//! chiave dipende anche da un segreto dell'identità, così un file fabbricato da altri non si
//! apre. Restano senza solo i testi delle console, che si scrivono anche a cassaforte chiusa.
//!
//! Cambiare password cambia anche l'identità: chi ha una vecchia `key.duck` e la vecchia
//! password non apre ciò che si salva dopo. Finché il passaggio non è completo `key.duck`
//! contiene entrambe; se si interrompe, lo finisce la prossima apertura.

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

use crate::model::{Profile, Team};

/// Con una `KEY_OLD` si accettano ancora i formati di prima: succede una volta sola.
const KEY_OLD: &[u8; 8] = b"DUCKKEY1";
const KEY_MAGIC: &[u8; 8] = b"DUCKKEY2";
const CONSOLE_MAGIC: &[u8; 8] = b"DUCKCON1";

/// Un tipo di file: come si chiama, com'è adesso e com'era.
struct Sort {
    name: &'static str,
    magic: &'static [u8; 8],
    old: &'static [u8; 8],
}
const VAULT: Sort = Sort { name: "vault.duck", magic: b"DUCKVLT2", old: b"DUCKVLT1" };
const HISTORY: Sort = Sort { name: "history.duck", magic: b"DUCKHIS2", old: b"DUCKHIS1" };
const TABS: Sort = Sort { name: "tabs.duck", magic: b"DUCKTAB2", old: CONSOLE_MAGIC };
const CONSOLE: Sort = Sort { name: "console", magic: CONSOLE_MAGIC, old: CONSOLE_MAGIC };
const EK_LEN: usize = 1568;
const CT_LEN: usize = 1568;
const SEEDS: usize = 64 + 32;
const TAG: usize = 16;
/// Tetti per i parametri letti dal file: un file manomesso non deve poter esaurire la RAM.
const MAX_MEM_KIB: u32 = 1024 * 1024;
const MAX_PASSES: u32 = 16;
const MAX_LANES: u32 = 16;

#[cfg(not(test))]
const KDF: (u32, u32, u32) = if cfg!(handheld) { (64 * 1024, 3, 1) } else { (256 * 1024, 3, 4) };
#[cfg(test)]
const KDF: (u32, u32, u32) = (64, 1, 1);

/// Di che tipo è un preferito della pagina iniziale.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug, Serialize, Deserialize)]
pub enum Fav {
    Saved,
    Group,
    /// Una shell o un agente di questo computer, col suo comando.
    Local,
    /// Di una versione più nuova: non si vede, ma la cassaforte si legge lo stesso.
    #[serde(other)]
    Unknown,
}

/// Un preferito: di che tipo è, e il suo nome o il suo comando.
pub type Star = (Fav, String);

#[derive(Default, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Contents {
    pub profiles: Vec<Profile>,
    pub filters: std::collections::BTreeMap<String, String>,
    /// L'icona scelta per un gruppo: nome del gruppo, nome dell'icona.
    pub groups: std::collections::BTreeMap<String, String>,
    /// I gruppi chiusi nell'elenco delle connessioni.
    #[serde(default)]
    pub folded: std::collections::BTreeSet<String>,
    /// Le impostazioni dei gruppi. Un gruppo vuoto esiste perché sta qui.
    pub teams: std::collections::BTreeMap<String, Team>,
    /// L'ultima cartella di ogni macchina che la ricorda.
    pub folders: std::collections::BTreeMap<String, String>,
    /// Le cartelle preferite di ogni macchina.
    pub places: std::collections::BTreeMap<String, Vec<String>>,
    /// Ciò che sta in cima alla pagina iniziale, nell'ordine in cui ci si è messo.
    pub favorites: Vec<Star>,
    /// Le variabili che riceve solo chi gira come agente: di solito la chiave della sua API.
    pub keys: std::collections::BTreeMap<String, String>,
    /// Le protezioni dagli agenti spente da qui. Le preferenze stanno in un file che anche un agente può
    /// riscrivere: senza la conferma in questa lista non valgono.
    pub eased: std::collections::BTreeSet<String>,
}

impl Contents {
    /// Mette fra i preferiti, o toglie.
    pub fn star(&mut self, it: Star) {
        if self.favorites.contains(&it) {
            self.favorites.retain(|f| *f != it);
        } else {
            self.favorites.push(it);
        }
    }

    /// Lo mette fra i preferiti prima di `before`, o in fondo; se c'era già cambia posto.
    pub fn star_at(&mut self, it: Star, before: Option<&Star>) {
        if before == Some(&it) {
            return;
        }
        self.favorites.retain(|f| *f != it);
        let at = before.and_then(|b| self.favorites.iter().position(|f| f == b)).unwrap_or(self.favorites.len());
        self.favorites.insert(at, it);
    }

    /// Chiude un gruppo nell'elenco, o lo riapre.
    pub fn fold(&mut self, group: String) {
        if !self.folded.remove(&group) {
            self.folded.insert(group);
        }
    }

    /// Un preferito segue ciò che cambia nome. `now` vuoto: non c'è più.
    pub fn restar(&mut self, what: Fav, was: &str, now: &str) {
        let it = |f: &Star| f.0 == what && f.1 == was;
        if now.is_empty() {
            self.favorites.retain(|f| !it(f));
        }
        self.favorites.iter_mut().filter(|f| it(f)).for_each(|f| f.1 = now.into());
    }
}

#[derive(Debug, PartialEq)]
pub enum Error {
    /// Non era rimasta aperta: serve la password, e non è un errore da mostrare.
    Shut,
    WrongPassword,
    Mismatch,
    Damaged(&'static str),
    Io(String),
}

impl std::fmt::Display for Error {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Error::Shut => f.write_str(tr("Cifrata e chiusa")),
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

    /// Lo sa solo chi ha aperto la cassaforte. Non serve ad aprire niente.
    fn auth(&self) -> Zeroizing<[u8; 32]> {
        let mut h = Sha512::new();
        h.update(b"DuckTerm auth v2");
        h.update(self.seeds.as_ref());
        half(h)
    }
}

fn half(h: Sha512) -> Zeroizing<[u8; 32]> {
    let mut full = h.finalize();
    let mut key = Zeroizing::new([0u8; 32]);
    key.copy_from_slice(&full[..32]);
    zeroize::Zeroize::zeroize(full.as_mut_slice());
    key
}

/// La sola parte pubblica dell'identità: chi ce l'ha può chiudere qualcosa, non aprirla.
pub struct Lid {
    ek: Ek,
    x: PublicKey,
    id: [u8; 32],
    /// Solo dopo che la cassaforte è stata aperta; mai sul disco.
    auth: Option<Zeroizing<[u8; 32]>>,
}

impl Lid {
    fn of(i: &Identity) -> Self {
        Self { ek: i.ek().clone(), x: PublicKey::from(&i.x), id: i.id(), auth: Some(i.auth()) }
    }

    /// Quella dell'ultima cassaforte aperta qui.
    pub fn load(dir: &Path) -> Option<Self> {
        let raw = std::fs::read(dir.join("public.duck")).ok().filter(|r| r.len() == EK_LEN + 32)?;
        let ek = Ek::new((&raw[..EK_LEN]).try_into().ok()?).ok()?;
        let x: [u8; 32] = raw[EK_LEN..].try_into().ok()?;
        let x = PublicKey::from(x);
        // Il file delle connessioni dice di chi è: una chiave d'altri non serve.
        let id = whose(&ek, &x);
        (owner(dir)? == id).then_some(Self { ek, x, id, auth: None })
    }

    /// È ancora la cassaforte di questa cartella? Un'altra finestra può aver cambiato password.
    pub fn fits(&self, dir: &Path) -> bool {
        owner(dir) == Some(self.id)
    }

    pub fn seal(&self, plain: &[u8]) -> Result<Vec<u8>, Error> {
        encrypt_as(CONSOLE.magic, self, plain)
    }

    /// Le schede ripartono da sole, comandi compresi: le chiude solo chi ha aperto la cassaforte.
    pub fn seal_tabs(&self, plain: &[u8]) -> Result<Vec<u8>, Error> {
        encrypt_as(TABS.magic, self, plain)
    }
}

/// A quale identità appartiene il file delle connessioni.
fn owner(dir: &Path) -> Option<[u8; 32]> {
    use std::io::Read;
    let mut head = [0u8; 40];
    std::fs::File::open(vault_path(dir)).ok()?.read_exact(&mut head).ok()?;
    head[8..].try_into().ok()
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
    /// Quella di prima, finché c'è ancora qualcosa chiuso con lei.
    old: Option<Identity>,
    /// `identity` viene da una `KEY_OLD` che non si è potuta aggiornare.
    lax: bool,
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

fn blend<T: Clone + PartialEq>(base: &std::collections::BTreeMap<String, T>, mine: &std::collections::BTreeMap<String, T>, out: &mut std::collections::BTreeMap<String, T>) {
    for k in base.keys().chain(mine.keys()) {
        match mine.get(k) {
            v if v == base.get(k) => {}
            Some(v) => drop(out.insert(k.clone(), v.clone())),
            None => drop(out.remove(k)),
        }
    }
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
    blend(&base.filters, &mine.filters, &mut out.filters);
    blend(&base.groups, &mine.groups, &mut out.groups);
    blend(&base.teams, &mine.teams, &mut out.teams);
    blend(&base.folders, &mine.folders, &mut out.folders);
    blend(&base.places, &mine.places, &mut out.places);
    blend(&base.keys, &mine.keys, &mut out.keys);
    out.favorites = blend_favorites(&base.favorites, &mine.favorites, &out.favorites);
    out.folded.clone_from(&mine.folded);
    if mine.eased != base.eased {
        out.eased.clone_from(&mine.eased);
    }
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
fn combine(ss_kem: &[u8], ss_x: &[u8], ct: &[u8], eph: &[u8], id: &[u8], auth: Option<&[u8; 32]>) -> Zeroizing<[u8; 32]> {
    let mut h = Sha512::new();
    h.update(if auth.is_some() { b"DuckTerm hybrid ML-KEM-1024+X25519 v2" } else { b"DuckTerm hybrid ML-KEM-1024+X25519 v1" });
    for part in [ss_kem, ss_x, ct, eph, id, auth.map_or(&[], |a| a.as_slice())] {
        h.update(part);
    }
    half(h)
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

const PACK: &[u8; 8] = b"DUCKPAK1";

/// Dati che si aprono solo con la password: sale, nonce e testo cifrato, con i parametri scritti
/// davanti e autenticati. La chiave è simmetrica, quindi anche un computer quantistico la deve indovinare.
pub fn pack(password: &str, plain: &[u8]) -> Result<Vec<u8>, Error> {
    let (salt, nonce) = (random::<16>()?, random::<24>()?);
    let mut out = PACK.to_vec();
    for n in [KDF.0, KDF.1, KDF.2] {
        out.extend(n.to_le_bytes());
    }
    out.extend(salt);
    out.extend(nonce);
    let key = derive(password, &salt, KDF)?;
    let body = seal(&key, &nonce, &out, plain);
    out.extend(body);
    Ok(out)
}

pub fn unpack(password: &str, raw: &[u8]) -> Result<Zeroizing<Vec<u8>>, Error> {
    const HEAD: usize = 8 + 12 + 16 + 24;
    let bad = || Error::Damaged("DuckTerm");
    if raw.len() < HEAD + TAG || &raw[..8] != PACK {
        return Err(bad());
    }
    let n = |i: usize| u32::from_le_bytes(raw[8 + 4 * i..12 + 4 * i].try_into().expect("quattro byte"));
    let kdf = (n(0), n(1), n(2));
    if kdf.0 > MAX_MEM_KIB || kdf.1 > MAX_PASSES || kdf.2 > MAX_LANES {
        return Err(bad());
    }
    let (salt, nonce) = (&raw[20..36], raw[36..60].try_into().expect("ventiquattro byte"));
    open(&*derive(password, salt, kdf)?, nonce, &raw[..HEAD], &raw[HEAD..]).ok_or(Error::WrongPassword)
}

impl Vault {
    /// Se è la password di questa cassaforte.
    pub fn check(dir: &Path, password: &str) -> Result<(), Error> {
        let raw = std::fs::read(key_path(dir)).map_err(|e| Error::Io(format!("key.duck: {e}")))?;
        Lock::open(&raw, password).map(drop)
    }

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
            old: None,
            lax: false,
            data: Contents::default(),
            base: Default::default(),
        };
        Lock::new(password)?.write(dir, &v.identity, None)?;
        v.save()?;
        Ok(v)
    }

    pub fn unlock(dir: &Path, password: &str) -> Result<Vault, Error> {
        let raw = std::fs::read(key_path(dir)).map_err(|e| Error::Io(format!("key.duck: {e}")))?;
        let (lock, plain) = Lock::open(&raw, password)?;
        let who = |at: usize| {
            let mut seeds = Zeroizing::new([0u8; SEEDS]);
            seeds.copy_from_slice(&plain[at..at + SEEDS]);
            Identity::from_seeds(seeds)
        };
        let lax = &raw[..8] == KEY_OLD;
        let old = (plain.len() > SEEDS).then(|| who(SEEDS));
        let mut v = Vault { dir: dir.into(), identity: who(0), old, lax, data: Contents::default(), base: Default::default() };
        match std::fs::read(vault_path(dir)) {
            Ok(raw) => {
                v.data = v.contents(&raw)?;
                v.base = (mark(&raw), v.data.clone());
            }
            // Creazione interrotta fra i due file: l'identità c'è, le connessioni non ancora.
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
            Err(e) => return Err(e.into()),
        }
        if v.lax || v.old.is_some() {
            let _turn = turn(dir);
            // Un'altra finestra l'ha fatto mentre si aspettava.
            if std::fs::read(key_path(dir)).is_ok_and(|now| now != raw) {
                drop(_turn);
                return Self::unlock(dir, password);
            }
            // Senza riuscirci (disco pieno, sola lettura) si lavora lo stesso, e si riprova alla prossima.
            let _ = if v.lax { v.renew(&lock) } else { v.settle(&lock) };
        }
        Ok(v)
    }

    /// Schede chiuse con la chiave di un'altra cassaforte. Un file senza la sua targhetta è solo rovinato.
    pub fn foreign_tabs(&self, raw: &[u8]) -> bool {
        let id = raw.get(8..40);
        let whole = raw.get(..8).is_some_and(|m| m == TABS.magic || m == TABS.old);
        whole && id.is_some() && id != Some(&self.identity.id()) && !self.old.as_ref().is_some_and(|o| id == Some(&o.id()))
    }

    /// La password nuova vale già, ma qualche file è ancora chiuso con la chiave di prima: si riprova riaprendola.
    pub fn unfinished(&self) -> bool {
        self.old.is_some()
    }

    /// Ciò che serve per riaprirla senza password. A metà di un cambio di password, niente.
    pub fn secret(&self) -> Option<&[u8]> {
        (self.old.is_none() && !self.lax).then_some(self.identity.seeds.as_slice())
    }

    /// Riapre una cassaforte rimasta aperta: con la chiave di adesso o niente.
    pub fn reopen(dir: &Path, secret: &[u8]) -> Result<Vault, Error> {
        if std::fs::read(key_path(dir)).map_or(true, |raw| raw.get(..8) != Some(KEY_MAGIC)) {
            return Err(Error::Shut);
        }
        let seeds: [u8; SEEDS] = secret.try_into().map_err(|_| Error::Shut)?;
        let mut v = Vault { dir: dir.into(), identity: Identity::from_seeds(Zeroizing::new(seeds)), old: None, lax: false, data: Contents::default(), base: Default::default() };
        let raw = std::fs::read(vault_path(dir)).map_err(|_| Error::Shut)?;
        v.data = v.contents(&raw).map_err(|_| Error::Shut)?;
        v.base = (mark(&raw), v.data.clone());
        Ok(v)
    }

    pub fn save(&mut self) -> Result<(), Error> {
        // Due finestre che salvano insieme aspettano il loro turno.
        let _turn = turn(&self.dir);
        self.write()
    }

    fn write(&mut self) -> Result<(), Error> {
        self.catch_up()?;
        let raw = encrypt(&self.identity, &self.data)?;
        write_atomic(&vault_path(&self.dir), &raw)?;
        self.base = (mark(&raw), self.data.clone());
        Ok(())
    }

    /// Ciò che un'altra finestra ha salvato nel frattempo.
    fn catch_up(&mut self) -> Result<(), Error> {
        if let Ok(raw) = std::fs::read(vault_path(&self.dir))
            && self.base.0 != 0
            && mark(&raw) != self.base.0
        {
            let other = self.contents(&raw).map_err(|e| if e == Error::Mismatch { Error::Io(tr("La password è stata cambiata da un'altra finestra: chiudi la cassaforte e riaprila").into()) } else { e })?;
            self.data = merge(&self.base.1, &self.data, other);
        }
        Ok(())
    }

    /// I comandi ricordati, chiusi con la stessa chiave delle connessioni.
    pub fn save_history(&self, plain: &[u8]) -> Result<(), Error> {
        let l = Lid::of(&self.identity);
        // La cassaforte ha già un'altra chiave: la storia la scrive chi ha quella.
        if owner(&self.dir).is_some_and(|o| o != l.id) && self.old.is_none() {
            return Ok(());
        }
        write_atomic(&self.dir.join(HISTORY.name), &encrypt_as(HISTORY.magic, &l, plain)?)?;
        Ok(())
    }

    /// La parte pubblica, lasciata anche su disco per chi scrive a cassaforte chiusa.
    pub fn lid(&self) -> Lid {
        let l = Lid::of(&self.identity);
        let raw = [l.ek.to_bytes().as_slice(), l.x.as_bytes()].concat();
        if std::fs::read(self.dir.join("public.duck")).ok().as_ref() != Some(&raw) {
            let _ = write_atomic(&self.dir.join("public.duck"), &raw);
        }
        l
    }

    /// Il testo di una console.
    pub fn unseal(&self, raw: &[u8]) -> Option<Zeroizing<Vec<u8>>> {
        self.read(&CONSOLE, raw).ok()
    }

    pub fn unseal_tabs(&self, raw: &[u8]) -> Option<Zeroizing<Vec<u8>>> {
        self.read(&TABS, raw).ok()
    }

    /// Persa o illeggibile, la storia ricomincia: non deve impedire di aprire la cassaforte.
    pub fn load_history(&self) -> Option<Zeroizing<Vec<u8>>> {
        let raw = std::fs::read(self.dir.join(HISTORY.name)).ok()?;
        self.read(&HISTORY, &raw).ok()
    }

    /// Una password nuova e un'identità nuova: la coppia di prima non apre ciò che si salva da ora.
    pub fn change_password(&mut self, password: &str) -> Result<(), Error> {
        let _turn = turn(&self.dir);
        self.catch_up()?;
        let lock = Lock::new(password)?;
        if self.old.is_some() {
            self.settle(&lock)?;
        }
        self.renew(&lock)
    }

    /// Prima `key.duck` con le due identità, poi tutto il resto, poi via la vecchia: in qualunque
    /// punto ci si fermi si riapre tutto.
    fn renew(&mut self, lock: &Lock) -> Result<(), Error> {
        let new = Identity::from_seeds(Zeroizing::new(random::<SEEDS>()?));
        lock.write(&self.dir, &new, Some(&self.identity))?;
        self.old = Some(std::mem::replace(&mut self.identity, new));
        self.lax = false;
        // Da qui la password nuova vale già: ciò che manca si completa anche dopo.
        let _ = self.settle(lock);
        Ok(())
    }

    fn settle(&mut self, lock: &Lock) -> Result<(), Error> {
        self.write()?;
        let to = self.lid();
        let again = |path: &Path, sort: &Sort| -> Result<(), Error> {
            let raw = match std::fs::read(path) {
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(()),
                r => r?,
            };
            // Di altri, o rotto: non lo apriva nemmeno la chiave di prima.
            if raw.get(8..40) == Some(&to.id) {
                return Ok(());
            }
            let Ok(plain) = self.read(sort, &raw) else { return Ok(()) };
            let when = std::fs::metadata(path).and_then(|m| m.modified());
            write_atomic(path, &encrypt_as(sort.magic, &to, &plain)?)?;
            // L'età dice quale testo riprendere, e quale è troppo vecchio.
            if let Ok(t) = when {
                let _ = std::fs::OpenOptions::new().write(true).open(path).and_then(|f| f.set_modified(t));
            }
            Ok(())
        };
        // Uno che non riesce non ferma gli altri; ma finché ne resta uno la chiave di prima serve ancora.
        let mut all = vec![again(&self.dir.join(HISTORY.name), &HISTORY)];
        all.extend([TABS.name, TABS_BEFORE].map(|n| again(&self.dir.join(n), &TABS)));
        match std::fs::read_dir(self.dir.join("console")) {
            Ok(files) => all.extend(files.map(|f| match f {
                Ok(f) if f.path().extension().is_some_and(|x| x == "duck") => again(&f.path(), &CONSOLE),
                Ok(_) => Ok(()),
                Err(e) => Err(e.into()),
            })),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
            Err(e) => all.push(Err(e.into())),
        }
        all.into_iter().collect::<Result<(), Error>>()?;
        lock.write(&self.dir, &self.identity, None)?;
        self.old = None;
        Ok(())
    }

    fn contents(&self, raw: &[u8]) -> Result<Contents, Error> {
        serde_json::from_slice(&self.read(&VAULT, raw)?).map_err(|_| Error::Damaged(VAULT.name))
    }

    fn read(&self, sort: &Sort, raw: &[u8]) -> Result<Zeroizing<Vec<u8>>, Error> {
        match &self.old {
            Some(o) if raw.get(8..40) == Some(&o.id()) => decrypt_as(sort, true, o, raw),
            _ => decrypt_as(sort, self.lax, &self.identity, raw),
        }
    }
}

/// Le schede dell'ultima volta che si sono riaperte bene.
pub const TABS_BEFORE: &str = "tabs.before.duck";

/// Il turno fra più finestre, finché resta in vita.
fn turn(dir: &Path) -> Option<std::fs::File> {
    let f = std::fs::File::create(dir.join("vault.lock")).ok()?;
    f.lock().ok()?;
    Some(f)
}

/// La chiave di `key.duck`, ricavata dalla password.
struct Lock {
    /// Parametri e sale.
    head: [u8; 28],
    kek: Zeroizing<[u8; 32]>,
}

impl Lock {
    fn new(password: &str) -> Result<Self, Error> {
        let mut head = [0u8; 28];
        for (at, n) in [KDF.0, KDF.1, KDF.2].into_iter().enumerate() {
            head[at * 4..at * 4 + 4].copy_from_slice(&n.to_le_bytes());
        }
        head[12..].copy_from_slice(&random::<16>()?);
        Ok(Self { kek: derive(password, &head[12..], KDF)?, head })
    }

    /// Dà anche i semi: uno, o due se un passaggio è rimasto a metà.
    fn open(raw: &[u8], password: &str) -> Result<(Self, Zeroizing<Vec<u8>>), Error> {
        const HEAD: usize = 8 + 28 + 24;
        let bad = Error::Damaged("key.duck");
        let fits = match raw.get(..8) {
            Some(m) if m == KEY_OLD => raw.len() == HEAD + SEEDS + TAG,
            Some(m) if m == KEY_MAGIC => [SEEDS, 2 * SEEDS].contains(&raw.len().saturating_sub(HEAD + TAG)),
            _ => false,
        };
        if !fits {
            return Err(bad);
        }
        let head: [u8; 28] = raw[8..36].try_into().expect("28 byte");
        let n = |at: usize| u32::from_le_bytes(head[at..at + 4].try_into().expect("4 byte"));
        let kdf = (n(0), n(4), n(8));
        if kdf.0 > MAX_MEM_KIB || kdf.1 > MAX_PASSES || kdf.2 > MAX_LANES {
            return Err(bad);
        }
        let kek = derive(password, &head[12..], kdf)?;
        let nonce = raw[36..HEAD].try_into().expect("24 byte");
        let plain = open(&kek, &nonce, &raw[..36], &raw[HEAD..]).ok_or(Error::WrongPassword)?;
        Ok((Self { head, kek }, plain))
    }

    fn write(&self, dir: &Path, new: &Identity, old: Option<&Identity>) -> Result<(), Error> {
        let mut seeds = Zeroizing::new(Vec::with_capacity(2 * SEEDS));
        seeds.extend_from_slice(new.seeds.as_ref());
        if let Some(o) = old {
            seeds.extend_from_slice(o.seeds.as_ref());
        }
        let mut out = [KEY_MAGIC.as_slice(), &self.head].concat();
        let nonce = random::<24>()?;
        let ct = seal(&self.kek, &nonce, &out, &seeds);
        out.extend_from_slice(&nonce);
        out.extend_from_slice(&ct);
        write_atomic(&key_path(dir), &out)?;
        Ok(())
    }
}

fn encrypt(to: &Identity, data: &Contents) -> Result<Vec<u8>, Error> {
    let plain = Zeroizing::new(serde_json::to_vec(data).map_err(|e| Error::Io(e.to_string()))?);
    encrypt_as(VAULT.magic, &Lid::of(to), &plain)
}

/// `magic` è autenticato: un file non può passare per un altro.
fn encrypt_as(magic: &[u8; 8], to: &Lid, plain: &[u8]) -> Result<Vec<u8>, Error> {
    let auth = match (signed(magic), &to.auth) {
        (false, _) => None,
        (true, Some(a)) => Some(&**a),
        (true, None) => return Err(Error::Io(tr("Cassaforte chiusa").into())),
    };
    let m = Zeroizing::new(random::<32>()?);
    let (ct, ss_kem) = to.ek.encapsulate_deterministic(&(*m).into());
    let eph = StaticSecret::from(random::<32>()?);
    let eph_pub = PublicKey::from(&eph);
    let ss_x = eph.diffie_hellman(&to.x);
    let key = combine(&ss_kem, ss_x.as_bytes(), &ct, eph_pub.as_bytes(), &to.id, auth);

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

fn signed(magic: &[u8]) -> bool {
    magic[7] == b'2'
}

/// `lax`: anche il formato di prima, che chiunque può fabbricare.
fn decrypt_as(sort: &Sort, lax: bool, me: &Identity, raw: &[u8]) -> Result<Zeroizing<Vec<u8>>, Error> {
    let bad = || Error::Damaged(sort.name);
    const HEAD: usize = 8 + 32 + CT_LEN + 32;
    if raw.len() < HEAD + 24 + TAG || (&raw[..8] != sort.magic && &raw[..8] != sort.old) {
        return Err(bad());
    }
    let id = me.id();
    if raw[8..40] != id {
        return Err(Error::Mismatch);
    }
    if &raw[..8] != sort.magic && !lax {
        return Err(bad());
    }
    let auth = signed(&raw[..8]).then(|| me.auth());
    let ct = &raw[40..40 + CT_LEN];
    let eph: [u8; 32] = raw[40 + CT_LEN..HEAD].try_into().expect("32 byte");
    let ss_kem = me.kem.decapsulate_slice(ct).map_err(|_| bad())?;
    let ss_x = me.x.diffie_hellman(&PublicKey::from(eph));
    let key = combine(&ss_kem, ss_x.as_bytes(), ct, &eph, &id, auth.as_deref());
    let nonce = raw[HEAD..HEAD + 24].try_into().expect("24 byte");
    open(&key, &nonce, &raw[..HEAD], &raw[HEAD + 24..]).ok_or_else(bad)
}

const _: () = assert!(EK_LEN == CT_LEN);

/// Ciò che si è tolto in una finestra non torna dall'altra, e ciò che si è aggiunto resta. L'ordine è di
/// chi l'ha cambiato; se entrambe, di questa.
fn blend_favorites(base: &[Star], mine: &[Star], other: &[Star]) -> Vec<Star> {
    let (lead, rest) = if mine == base { (other, mine) } else { (mine, other) };
    let kept = lead.iter().filter(|f| !base.contains(f) || rest.contains(f));
    let new = rest.iter().filter(|f| !base.contains(f) && !lead.contains(f));
    kept.chain(new).cloned().collect()
}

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
    fn two_windows_keep_each_others_places_and_guards() {
        let base = Contents::default();
        let (mut mine, mut other) = (base.clone(), base.clone());
        mine.places.insert("a".into(), vec!["/srv".into()]);
        mine.eased.insert("safe_mode".into());
        other.places.insert("b".into(), vec!["/etc".into()]);
        let both = merge(&base, &mine, other.clone());
        assert_eq!(both.places.len(), 2);
        assert!(both.eased.contains("safe_mode"));
        // Riaccesa nell'altra finestra: chi non l'ha toccata non la rispegne.
        assert!(merge(&mine, &mine, other).eased.is_empty());
    }

    #[test]
    fn favorites_follow_names_and_both_windows() {
        let of = |what, name: &str| (what, name.to_string());
        let mut base = Contents::default();
        for s in [of(Fav::Saved, "web"), of(Fav::Group, "web"), of(Fav::Local, ""), of(Fav::Saved, "db")] {
            base.star(s);
        }
        let mut now = base.clone();
        now.restar(Fav::Saved, "web", "web-1");
        assert_eq!(now.favorites, [of(Fav::Saved, "web-1"), of(Fav::Group, "web"), of(Fav::Local, ""), of(Fav::Saved, "db")], "al suo posto, e il gruppo omonimo resta");
        now.restar(Fav::Group, "web", "");
        now.star(of(Fav::Saved, "db"));
        assert_eq!(now.favorites, [of(Fav::Saved, "web-1"), of(Fav::Local, "")]);
        // Due finestre: ciò che si toglie e si aggiunge in una non annulla l'altra.
        let (mut mine, mut other) = (base.clone(), base.clone());
        mine.star(of(Fav::Saved, "web"));
        mine.star(of(Fav::Saved, "nas"));
        other.star(of(Fav::Saved, "db"));
        other.star(of(Fav::Saved, "proxy"));
        assert_eq!(merge(&base, &mine, other).favorites, [of(Fav::Group, "web"), of(Fav::Local, ""), of(Fav::Saved, "nas"), of(Fav::Saved, "proxy")]);
        // Cambiare posto: prima di un altro, in fondo, e anche da nuovo. L'ordine nuovo vale da qualunque finestra venga.
        let mut moved = base.clone();
        moved.star_at(of(Fav::Saved, "db"), Some(&of(Fav::Group, "web")));
        moved.star_at(of(Fav::Saved, "web"), None);
        moved.star_at(of(Fav::Saved, "nas"), Some(&of(Fav::Local, "")));
        moved.star_at(of(Fav::Local, ""), Some(&of(Fav::Local, "")));
        let order = [of(Fav::Saved, "db"), of(Fav::Group, "web"), of(Fav::Saved, "nas"), of(Fav::Local, ""), of(Fav::Saved, "web")];
        assert_eq!(moved.favorites, order);
        assert_eq!(merge(&base, &moved, base.clone()).favorites, order);
        assert_eq!(merge(&base, &base, moved).favorites, order);
        // Un tipo che questa versione non conosce non rende illeggibile la cassaforte.
        let new: Contents = serde_json::from_str(r#"{"favorites":[["Saved","web"],["Scena","x"]]}"#).unwrap();
        assert_eq!(new.favorites, [of(Fav::Saved, "web"), of(Fav::Unknown, "x")]);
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
    fn local_startup_survives_vault_reopen() {
        let d = dir("local-startup");
        let mut v = Vault::create(&d, "a").unwrap();
        let mut p = crate::model::Profile::of(crate::model::Kind::Local);
        p.name = "lab".into();
        p.startup.enabled = true;
        p.startup.lines = "echo STARTUP_SENTINEL".into();
        p.startup.prompt = "test~".into();
        p.startup.delay_ms = 700;
        v.data.profiles.push(p.clone());
        v.save().unwrap();
        drop(v);
        let raw = std::fs::read(d.join("vault.duck")).unwrap();
        assert!(!String::from_utf8_lossy(&raw).contains("STARTUP_SENTINEL"));
        let restored = Vault::unlock(&d, "a").unwrap();
        assert!(restored.data.profiles[0] == p);
        assert!(!restored.data.profiles[0].startup.restore);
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
            assert!(v.contents(&bad).is_err(), "byte {at}");
        }
        for len in [0, 7, 40, 1700] {
            assert!(v.contents(&good[..len.min(good.len() - 1)]).is_err());
        }
        // I parametri Argon2 sono autenticati e hanno un tetto.
        let k = d.join("key.duck");
        let mut raw = std::fs::read(&k).unwrap();
        raw[8..12].copy_from_slice(&u32::MAX.to_le_bytes());
        std::fs::write(&k, raw).unwrap();
        assert_eq!(Vault::unlock(&d, "a").err(), Some(Error::Damaged("key.duck")));
    }

    /// La cassaforte com'era prima dei formati `2`.
    fn as_before(d: &Path, password: &str) -> Lid {
        let mut v = Vault::create(d, password).unwrap();
        v.data.profiles.push(sample());
        let mut l = v.lid();
        l.auth = None;
        let lock = Lock::new(password).unwrap();
        let mut key = [KEY_OLD.as_slice(), &lock.head].concat();
        let ct = seal(&lock.kek, &[7; 24], &key, v.identity.seeds.as_ref());
        key.extend([7; 24]);
        key.extend(ct);
        std::fs::write(d.join("key.duck"), key).unwrap();
        std::fs::write(d.join("vault.duck"), encrypt_as(VAULT.old, &l, &serde_json::to_vec(&v.data).unwrap()).unwrap()).unwrap();
        std::fs::write(d.join("history.duck"), encrypt_as(HISTORY.old, &l, b"storia").unwrap()).unwrap();
        std::fs::write(d.join("tabs.duck"), l.seal(b"schede").unwrap()).unwrap();
        std::fs::create_dir_all(d.join("console")).unwrap();
        std::fs::write(d.join("console/a-b.0.duck"), l.seal(b"testo").unwrap()).unwrap();
        l
    }

    fn whole(v: &Vault) {
        let read = |n: &str| std::fs::read(v.dir.join(n)).unwrap();
        assert_eq!(v.data.profiles.len(), 1);
        assert_eq!(v.load_history().unwrap().as_slice(), b"storia");
        assert_eq!(v.unseal_tabs(&read("tabs.duck")).unwrap().as_slice(), b"schede");
        assert_eq!(v.unseal(&read("console/a-b.0.duck")).unwrap().as_slice(), b"testo");
    }

    #[test]
    fn an_old_vault_is_read_once_and_renewed() {
        let d = dir("v1");
        let before = as_before(&d, "a");
        whole(&Vault::unlock(&d, "a").unwrap());
        for (f, m) in [("key.duck", KEY_MAGIC), ("vault.duck", VAULT.magic), ("history.duck", HISTORY.magic), ("tabs.duck", TABS.magic)] {
            assert_eq!(&std::fs::read(d.join(f)).unwrap()[..8], m, "{f}");
        }
        assert_eq!(std::fs::read(d.join("key.duck")).unwrap().len(), 60 + SEEDS + TAG);
        whole(&Vault::unlock(&d, "a").unwrap());
        assert!(!before.fits(&d));
    }

    /// Chi può scrivere nella cartella ha la chiave pubblica: non gli basta.
    #[test]
    fn a_forged_file_is_refused() {
        let d = dir("falso");
        let v = Vault::create(&d, "a").unwrap();
        v.lid();
        let l = Lid::load(&d).unwrap();
        assert!(l.seal_tabs(b"x").is_err());
        for magic in [VAULT.old, CONSOLE_MAGIC] {
            let raw = encrypt_as(magic, &l, b"{\"profiles\":[]}").unwrap();
            assert!(v.contents(&raw).is_err() && v.unseal_tabs(&raw).is_none());
            std::fs::write(d.join("vault.duck"), &raw).unwrap();
            assert_eq!(Vault::unlock(&d, "a").err(), Some(Error::Damaged("vault.duck")));
            // Con la targhetta nuova e senza il segreto.
            let mut raw = raw;
            raw[..8].copy_from_slice(VAULT.magic);
            assert!(v.contents(&raw).is_err());
        }
    }

    #[test]
    fn the_old_password_does_not_open_what_comes_later() {
        let d = dir("pw");
        as_before(&d, "vecchia");
        let mut v = Vault::unlock(&d, "vecchia").unwrap();
        let old_key = std::fs::read(d.join("key.duck")).unwrap();
        v.change_password("nuova").unwrap();
        whole(&v);
        assert_eq!(Vault::unlock(&d, "vecchia").err(), Some(Error::WrongPassword));
        whole(&Vault::unlock(&d, "nuova").unwrap());
        std::fs::write(d.join("key.duck"), old_key).unwrap();
        assert_eq!(Vault::unlock(&d, "vecchia").err(), Some(Error::Mismatch));
    }

    #[test]
    fn an_interrupted_change_is_finished_later() {
        let d = dir("meta");
        as_before(&d, "a");
        let mut v = Vault::unlock(&d, "a").unwrap();
        let keep = |n: &str| (d.join(n), std::fs::read(d.join(n)).unwrap());
        let before = ["vault.duck", "history.duck", "tabs.duck", "console/a-b.0.duck"].map(keep);
        let lock = Lock::new("b").unwrap();
        let new = Identity::from_seeds(Zeroizing::new(random().unwrap()));
        lock.write(&d, &new, Some(&v.identity)).unwrap();
        whole(&Vault::unlock(&d, "b").unwrap());
        // E anche se si era fermata più avanti, con qualche file ancora di prima.
        for (p, raw) in &before[1..] {
            std::fs::write(p, raw).unwrap();
        }
        let mine = Vault::unlock(&d, "b").unwrap();
        lock.write(&d, &mine.identity, Some(&v.identity)).unwrap();
        whole(&Vault::unlock(&d, "b").unwrap());
        // Una finestra rimasta indietro non ci scrive sopra.
        let now = std::fs::read(d.join("vault.duck")).unwrap();
        v.data.profiles.clear();
        assert!(v.save().is_err() && v.change_password("c").is_err());
        assert_eq!(std::fs::read(d.join("vault.duck")).unwrap(), now);
    }

    /// Un testo che non si riesce a riscrivere non ferma gli altri, e la chiave di prima resta finché serve.
    #[test]
    fn a_change_that_cannot_finish_keeps_the_old_key() {
        let d = dir("resta");
        as_before(&d, "a");
        let mut v = Vault::unlock(&d, "a").unwrap();
        std::fs::write(d.join("console/z-z.0.duck"), v.lid().seal(b"ultimo").unwrap()).unwrap();
        // Al posto del file provvisorio c'è una cartella piena: scrivere lì non riesce.
        let wall = d.join("console/a-b.0.tmp");
        std::fs::create_dir_all(wall.join("x")).unwrap();
        v.change_password("b").unwrap();
        assert!(v.unfinished());
        whole(&v);
        let again = Vault::unlock(&d, "b").unwrap();
        assert!(again.unfinished());
        whole(&again);
        let id = again.lid().id;
        assert_eq!(std::fs::read(d.join("console/z-z.0.duck")).unwrap().get(8..40), Some(id.as_slice()), "gli altri sono già a posto");
        std::fs::remove_dir_all(wall).unwrap();
        let done = Vault::unlock(&d, "b").unwrap();
        assert!(!done.unfinished());
        whole(&done);
        std::fs::remove_dir_all(d).unwrap();
    }

    #[cfg(unix)]
    #[test]
    fn a_folder_that_cannot_be_listed_is_not_an_empty_one() {
        use std::os::unix::fs::PermissionsExt;
        let d = dir("muta");
        as_before(&d, "a");
        let mut v = Vault::unlock(&d, "a").unwrap();
        let console = d.join("console");
        let allow = |m| std::fs::set_permissions(&console, std::fs::Permissions::from_mode(m)).unwrap();
        allow(0o000);
        if std::fs::read_dir(&console).is_ok() {
            // Root legge comunque: qui non c'è niente da provare.
            return allow(0o700);
        }
        v.change_password("b").unwrap();
        assert!(v.unfinished());
        drop(v);
        assert!(Vault::unlock(&d, "b").unwrap().unfinished());
        allow(0o700);
        let v = Vault::unlock(&d, "b").unwrap();
        assert!(!v.unfinished());
        whole(&v);
        std::fs::remove_dir_all(d).unwrap();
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

    #[test]
    fn what_stays_open_opens_without_password() {
        let dir = std::env::temp_dir().join(format!("duckterm-stay-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let mut v = Vault::create(&dir, "una").unwrap();
        v.data.profiles.push(crate::model::Profile { name: "web".into(), ..Default::default() });
        v.save().unwrap();
        let key = v.secret().unwrap().to_vec();
        assert_eq!(Vault::reopen(&dir, &key).unwrap().data.profiles[0].name, "web");
        assert!(matches!(Vault::reopen(&dir, &key[1..]), Err(Error::Shut)));
        // Cambiata la password, la chiave rimasta in giro non apre più.
        v.change_password("due").unwrap();
        assert!(matches!(Vault::reopen(&dir, &key), Err(Error::Shut)));
        assert!(Vault::reopen(&dir, v.secret().unwrap()).is_ok());
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
