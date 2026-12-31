//! Regole OpenSSH applicate prima della fiducia locale di DuckTerm.
use crate::lang::tr;
use hmac::{Hmac, KeyInit, Mac};
use russh::keys::{Algorithm, HashAlg, PublicKey, PublicKeyOrCertificate, ssh_key::Fingerprint, ssh_key::known_hosts::HostPatterns};
use std::{
    fs,
    io::{self, Error},
};

#[derive(Default)]
pub(super) struct Rules {
    keys: Vec<PublicKey>,
    authorities: Vec<Fingerprint>,
    revoked: Vec<Fingerprint>,
}

/// Cosa dice `known_hosts` di ciò che il server ha presentato.
#[derive(Debug, PartialEq)]
pub(super) enum Said {
    /// Certificato firmato da un'autorità accettata per questo host.
    Certified,
    Known,
    /// Dello stesso tipo ne era nota un'altra: la sua impronta.
    Changed(String),
    Nothing,
}

fn print(k: &PublicKey) -> Fingerprint {
    k.fingerprint(HashAlg::Sha256)
}

/// RSA è la stessa chiave con qualunque firma.
fn family(a: &Algorithm) -> String {
    if matches!(a, Algorithm::Rsa { .. }) { "rsa".into() } else { a.to_string() }
}

impl Rules {
    pub(super) fn load(host: &str, port: u16) -> io::Result<Self> {
        let Some(home) = super::home() else {
            return Ok(Self::default());
        };
        let raw = match fs::read(home.join(".ssh/known_hosts")) {
            Ok(raw) => raw,
            Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(Self::default()),
            Err(e) => return Err(e),
        };
        let name = if port == 22 { host.to_owned() } else { format!("[{host}]:{port}") };
        Self::parse(&String::from_utf8_lossy(&raw), &name.to_ascii_lowercase())
    }

    /// Una riga che non si capisce si salta, come fa OpenSSH; non però una revoca, che potrebbe riguardare
    /// proprio questo server.
    fn parse(text: &str, name: &str) -> io::Result<Self> {
        let mut rules = Self::default();
        for (i, line) in text.lines().enumerate() {
            let mut fields = line.split_ascii_whitespace().peekable();
            let marker = fields.next_if(|f| f.starts_with('@')).unwrap_or_default();
            let Some(pattern) = fields.next().filter(|p| !p.starts_with('#')) else { continue };
            let mine = if pattern.starts_with('|') { hashed(pattern, name) } else { Some(matches_name(pattern, name)) };
            if mine == Some(false) {
                continue;
            }
            let key = match (mine, fields.next(), fields.next()) {
                (Some(true), Some(alg), Some(data)) => PublicKey::from_openssh(&format!("{alg} {data}")).ok(),
                _ => None,
            };
            match (marker, key) {
                ("", Some(k)) => rules.keys.push(k),
                ("@cert-authority", Some(k)) => rules.authorities.push(print(&k)),
                ("@revoked", Some(k)) => rules.revoked.push(print(&k)),
                ("@revoked", None) => return Err(Error::other(format!("known_hosts:{}: {}", i + 1, tr("Voce non valida")))),
                _ => {}
            }
        }
        Ok(rules)
    }

    pub(super) fn certificates(&self) -> bool {
        !self.authorities.is_empty()
    }

    /// Prima i tipi di chiave già noti: altrimenti il server presenta quella nuova, che nessuno conosce.
    pub(super) fn prefer(&self, algs: &mut [Algorithm]) {
        algs.sort_by_key(|a| !self.keys.iter().any(|k| family(&k.algorithm()) == family(a)));
    }

    pub(super) fn check(&self, host: &str, presented: &PublicKeyOrCertificate) -> io::Result<(PublicKey, Said)> {
        let revoked = || Error::other(tr("Chiave SSH revocata in known_hosts"));
        let (key, certified) = match presented {
            PublicKeyOrCertificate::PublicKey { key, .. } => (key.clone(), false),
            PublicKeyOrCertificate::Certificate(cert) => {
                if self.revoked.contains(&cert.signature_key().fingerprint(HashAlg::Sha256)) {
                    return Err(revoked());
                }
                if !cert.cert_type().is_host()
                    || !cert.critical_options().is_empty()
                    || !cert.valid_principals().iter().any(|p| p.eq_ignore_ascii_case(host))
                    || cert.validate(&self.authorities).is_err()
                {
                    return Err(Error::other(tr("Certificato host SSH non valido o non attendibile")));
                }
                (PublicKey::new(cert.public_key().clone(), ""), true)
            }
        };
        let fp = print(&key);
        if self.revoked.contains(&fp) {
            return Err(revoked());
        }
        let same = || self.keys.iter().filter(|k| family(&k.algorithm()) == family(&key.algorithm()));
        let said = if certified {
            Said::Certified
        } else if self.keys.iter().any(|k| print(k) == fp) {
            Said::Known
        } else {
            same().next().map_or(Said::Nothing, |k| Said::Changed(print(k).to_string()))
        };
        Ok((key, said))
    }
}

/// Un nome cifrato, `|1|sale|impronta`. `None` se è scritto male.
fn hashed(pattern: &str, name: &str) -> Option<bool> {
    let Ok(HostPatterns::HashedName { salt, hash }) = pattern.parse() else { return None };
    let mut mac = Hmac::<sha1::Sha1>::new_from_slice(&salt).ok()?;
    mac.update(name.as_bytes());
    Some(mac.verify_slice(&hash).is_ok())
}

fn matches_name(patterns: &str, name: &str) -> bool {
    let mut matched = false;
    for pattern in patterns.split(',') {
        let negative = pattern.starts_with('!');
        let pattern = pattern.strip_prefix('!').unwrap_or(pattern);
        let mut row = vec![false; name.len() + 1];
        row[0] = true;
        for c in pattern.bytes() {
            if c == b'*' {
                for j in 1..row.len() {
                    row[j] |= row[j - 1];
                }
            } else {
                for (j, b) in name.bytes().enumerate().rev() {
                    row[j + 1] = row[j] && (c == b'?' || c.eq_ignore_ascii_case(&b));
                }
                row[0] = false;
            }
        }
        if row[name.len()] {
            if negative {
                return false;
            }
            matched = true;
        }
    }
    matched
}

#[cfg(test)]
mod tests {
    use super::*;

    const PUBLIC: &str = "ssh-ed25519 AAAAC3NzaC1lZDI1NTE5AAAAIB9dG4kjRhQTtWTVzd2t27+t0DEHBPW7iOD23TUiYLio";

    #[test]
    fn patterns_ports_markers_and_revocations() {
        let key = PublicKey::from_openssh(PUBLIC).unwrap().into();
        let text = format!("# comment\n  other,[*.EXAMPLE]:2222,![no.example]:2222\t{PUBLIC} comment\n@revoked [x?.example]:2222 {PUBLIC}");
        let check = |name| Rules::parse(&text, name).unwrap().check(name, &key).map(|(_, said)| said);
        assert_eq!(check("[db.example]:2222").unwrap(), Said::Known);
        assert_eq!(check("[no.example]:2222").unwrap(), Said::Nothing);
        assert_eq!(check("db.example").unwrap(), Said::Nothing);
        assert!(check("[xy.example]:2222").is_err());
        assert!(Rules::parse("@revoked * bad data", "db").is_err());
        assert!(Rules::parse("@revoked |1|bad|hash bad data", "db").is_err());
        assert!(Rules::parse("@revoked altro bad data", "db").is_ok(), "riguarda un altro");
    }

    /// Ciò con cui `ssh` si collega non deve fermare DuckTerm.
    #[test]
    fn what_openssh_accepts_is_not_refused() {
        const RSA: &str = "ssh-rsa AAAAB3NzaC1yc2EAAAADAQABAAAAIQDHF2q2q2q2q2q2q2q2q2q2q2q2q2q2q2q2q2q2q2q2qw==";
        const OTHER: &str = "ssh-ed25519 AAAAC3NzaC1lZDI1NTE5AAAAILM+rvN+ot98qgEN796jTiQfZfG1KaT0PtFDJ/XFSqti";
        let key = PublicKey::from_openssh(PUBLIC).unwrap().into();
        let said = |text: &str| Rules::parse(text, "db").unwrap().check("db", &key).unwrap().1;
        // Righe rovinate, o di un tipo che non si conosce.
        assert_eq!(said(&format!("db\ndb ssh-boh AAAA\n|1|rotto rotto rotto\n@boh db x y\ndb {PUBLIC}")), Said::Known);
        // Un'autorità per tutti, e un server che non ha certificati: si chiede, come sempre.
        assert_eq!(said(&format!("@cert-authority * {OTHER}")), Said::Nothing);
        // Cambiata è solo quella dello stesso tipo.
        assert!(matches!(said(&format!("db {OTHER}")), Said::Changed(_)));
        let rsa = Rules::parse(&format!("db {RSA}"), "db").unwrap();
        assert_eq!(rsa.keys.len(), 1);
        assert_eq!(rsa.check("db", &key).unwrap().1, Said::Nothing);
        // E si chiede prima quella che si conosce, senza togliere le altre.
        let mut algs = vec![Algorithm::Ed25519, Algorithm::Rsa { hash: Some(HashAlg::Sha512) }, Algorithm::Rsa { hash: Some(HashAlg::Sha256) }];
        rsa.prefer(&mut algs);
        assert_eq!(algs, [Algorithm::Rsa { hash: Some(HashAlg::Sha512) }, Algorithm::Rsa { hash: Some(HashAlg::Sha256) }, Algorithm::Ed25519]);
    }

    #[cfg(unix)]
    #[test]
    fn host_certificate_requires_signature_time_principal_and_trusted_unrevoked_keys() {
        use russh::keys::Certificate;
        use std::process::Command;
        let dir = std::env::temp_dir().join(format!("duckterm-host-cert-{}", std::process::id()));
        fs::create_dir(&dir).unwrap();
        let generate = |args: &[&str]| {
            assert!(Command::new("ssh-keygen").current_dir(&dir).arg("-q").args(args).status().unwrap().success());
        };
        for name in ["ca", "server"] {
            generate(&["-t", "ed25519", "-N", "", "-f", name]);
        }
        let ca = fs::read_to_string(dir.join("ca.pub")).unwrap();
        let host = fs::read_to_string(dir.join("server.pub")).unwrap();
        let issue = |options: &[&str]| {
            let mut args = vec!["-s", "ca", "-I", "test", "-n", "db.example"];
            args.extend_from_slice(options);
            args.push("server.pub");
            generate(&args);
            Certificate::read_file(&dir.join("server-cert.pub")).unwrap()
        };
        let valid = issue(&["-h", "-V", "-1m:+1h"]);
        let mut tampered = valid.to_bytes().unwrap();
        *tampered.last_mut().unwrap() ^= 1;
        let invalid = [Certificate::from_bytes(&tampered).unwrap(), issue(&["-h", "-V", "-2h:-1h"]), issue(&["-h", "-O", "critical:test=1"]), issue(&[])];
        fs::remove_dir_all(&dir).unwrap();
        let text = format!("@cert-authority *.example {ca}");
        let rules = Rules::parse(&text, "db.example").unwrap();
        for cert in invalid {
            assert!(rules.check("db.example", &cert.into()).is_err());
        }
        let cert = valid.into();
        assert_eq!(rules.check("db.example", &cert).unwrap().1, Said::Certified);
        assert!(rules.check("other.example", &cert).is_err());
        assert!(Rules::parse(&format!("@cert-authority * {PUBLIC}"), "db.example").unwrap().check("db.example", &cert).is_err());
        for key in [host, ca] {
            let rules = Rules::parse(&format!("{text}@revoked * {key}"), "db.example").unwrap();
            assert!(rules.check("db.example", &cert).is_err());
        }
    }
}
