//! Le finestre dei programmi del server sullo schermo di questo computer.
//!
//! Al server va un biscotto inventato; quello vero si mette qui, solo se torna l'inventato.

use tokio::io::{AsyncReadExt, AsyncWriteExt};

use super::road::{Road, Wire};

const PROTOCOL: &str = "MIT-MAGIC-COOKIE-1";

#[derive(Clone)]
pub(crate) struct Screen {
    at: String,
    num: u16,
    pub screen: u32,
    pub fake: [u8; 16],
}

/// `[dove]:numero[.schermo]`.
fn parse(d: &str) -> Option<(String, u16, u32)> {
    let (at, n) = d.rsplit_once(':')?;
    let (num, screen) = n.split_once('.').unwrap_or((n, "0"));
    Some((at.into(), num.parse().ok()?, screen.parse().ok()?))
}

impl Screen {
    pub fn find() -> Option<Self> {
        let d = std::env::var("DISPLAY").ok().filter(|d| !d.is_empty());
        // Su Windows un server X c'è solo se lo si avvia, e nessuno lo annuncia.
        let d = d.or_else(|| cfg!(windows).then(|| "127.0.0.1:0".into()))?;
        let (at, num, screen) = parse(&d)?;
        let mut fake = [0; 16];
        getrandom::fill(&mut fake).ok()?;
        Some(Self { at, num, screen, fake })
    }

    pub fn protocol(&self) -> &'static str {
        PROTOCOL
    }

    pub fn cookie(&self) -> String {
        self.fake.iter().map(|b| format!("{b:02x}")).collect()
    }

    async fn connect(&self) -> std::io::Result<Road> {
        #[cfg(unix)]
        if self.at.is_empty() || self.at.starts_with('/') || self.at == "unix" {
            let path = if self.at.starts_with('/') { format!("{}:{}", self.at, self.num) } else { format!("/tmp/.X11-unix/X{}", self.num) };
            return Ok(Box::new(tokio::net::UnixStream::connect(path).await?));
        }
        let host = if self.at.is_empty() { "127.0.0.1" } else { &self.at };
        Ok(Box::new(tokio::net::TcpStream::connect((host, 6000 + self.num)).await?))
    }

    /// Porta una finestra dal canale allo schermo, se chi la apre conosce il biscotto.
    pub async fn serve<S: Wire>(&self, mut far: S) -> std::io::Result<()> {
        let mut head = [0; 12];
        far.read_exact(&mut head).await?;
        let big = head[0] == b'B';
        let len = |a, b| usize::from(if big { u16::from_be_bytes([a, b]) } else { u16::from_le_bytes([a, b]) });
        let (n, d) = (len(head[6], head[7]), len(head[8], head[9]));
        let pad = |n: usize| n.next_multiple_of(4);
        if n > 256 || d > 256 {
            return Err(std::io::ErrorKind::InvalidData.into());
        }
        let mut auth = vec![0; pad(n) + pad(d)];
        far.read_exact(&mut auth).await?;
        // Senza fermarsi al primo byte diverso.
        let same = d == 16 && auth[pad(n)..][..16].iter().zip(&self.fake).fold(0, |x, (a, b)| x | (a ^ b)) == 0;
        if !same || &auth[..n] != PROTOCOL.as_bytes() {
            return Err(std::io::ErrorKind::PermissionDenied.into());
        }
        let real = cookie(self.num);
        let mut near = self.connect().await?;
        let (name, data) = if real.is_empty() { (&b""[..], &b""[..]) } else { (PROTOCOL.as_bytes(), &real[..]) };
        let put = |v: usize| if big { (v as u16).to_be_bytes() } else { (v as u16).to_le_bytes() };
        head[6..8].copy_from_slice(&put(name.len()));
        head[8..10].copy_from_slice(&put(data.len()));
        let mut out = head.to_vec();
        for part in [name, data] {
            out.extend(part);
            out.resize(out.len().next_multiple_of(4), 0);
        }
        near.write_all(&out).await?;
        tokio::io::copy_bidirectional(&mut near, &mut far).await?;
        Ok(())
    }
}

/// Il biscotto vero di quello schermo, da `~/.Xauthority`. Vuoto se non c'è.
fn cookie(num: u16) -> Vec<u8> {
    let home = std::env::var_os(if cfg!(windows) { "USERPROFILE" } else { "HOME" }).map(std::path::PathBuf::from).unwrap_or_default();
    let path = std::env::var_os("XAUTHORITY").map_or_else(|| home.join(".Xauthority"), Into::into);
    std::fs::read(path).ok().and_then(|b| pick(&b, num)).unwrap_or_default()
}

fn pick(mut b: &[u8], num: u16) -> Option<Vec<u8>> {
    fn field<'a>(b: &mut &'a [u8]) -> Option<&'a [u8]> {
        let n = usize::from(u16::from_be_bytes([*b.first()?, *b.get(1)?]));
        let f = b.get(2..2 + n)?;
        *b = &b[2 + n..];
        Some(f)
    }
    let want = num.to_string();
    while b.len() > 2 {
        b = &b[2..];
        let (_, n, name, data) = (field(&mut b)?, field(&mut b)?, field(&mut b)?, field(&mut b)?);
        if (n.is_empty() || n == want.as_bytes()) && name == PROTOCOL.as_bytes() {
            return Some(data.into());
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn displays_and_cookies() {
        assert_eq!(parse(":0"), Some((String::new(), 0, 0)));
        assert_eq!(parse("localhost:10.1"), Some(("localhost".into(), 10, 1)));
        assert_eq!(parse("/private/tmp/x/org.xquartz:0"), Some(("/private/tmp/x/org.xquartz".into(), 0, 0)));
        let mut f = vec![];
        for (num, data) in [("7", b"no"), ("12", b"si")] {
            f.extend([1, 0]);
            for part in [&b"host"[..], num.as_bytes(), PROTOCOL.as_bytes(), data] {
                f.extend((part.len() as u16).to_be_bytes());
                f.extend(part);
            }
        }
        assert_eq!(pick(&f, 12).unwrap(), b"si");
        assert!(pick(&f, 3).is_none() && pick(&f[..9], 12).is_none());
    }
}
