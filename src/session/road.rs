//! La strada fino al server: diretta, da un comando, da un proxy SOCKS5 o HTTP.

use crate::lang::tr;
use crate::model::{Profile, Way};
use crate::tf;
use std::pin::Pin;
use std::task::{Context, Poll};
use std::time::Duration;

use tokio::io::{AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt, ReadBuf};

pub(crate) trait Wire: AsyncRead + AsyncWrite + Unpin + Send {}
impl<T: AsyncRead + AsyncWrite + Unpin + Send> Wire for T {}
pub(crate) type Road = Box<dyn Wire>;

pub(crate) async fn take(p: &Profile) -> Result<Road, String> {
    let wait = Duration::from_secs(p.patience.clamp(1, 600).into());
    let late = || tf!("{}:{} non risponde ({} s)", p.host, p.port, wait.as_secs());
    match p.way() {
        // Il salto l'ha già fatto chi chiama.
        Way::Direct | Way::Jump => Ok(Box::new(super::dial_in(&p.host, p.port, wait).await?)),
        Way::Command => command(p),
        w => {
            let x = &p.proxy;
            let mut s = super::dial_in(&x.host, x.port, wait).await.map_err(|e| tf!("Proxy: {}", e))?;
            let host = p.host.trim();
            let ask = async {
                if w == Way::Socks { socks(&mut s, host, p.port, &x.user, &x.password).await } else { http(&mut s, host, p.port, &x.user, &x.password).await }
            };
            tokio::time::timeout(wait, ask).await.map_err(|_| late())?.map_err(|e| tf!("Proxy: {}", e))?;
            Ok(Box::new(s))
        }
    }
}

/// Un nome che si può scrivere dentro a un comando senza che la shell ci legga altro.
fn plain(s: &str) -> bool {
    !s.starts_with('-') && s.chars().all(|c| c.is_alphanumeric() || matches!(c, '.' | '-' | '_' | ':' | '@' | '\\'))
}

fn fill(p: &Profile) -> Result<String, String> {
    let (host, user) = (p.host.trim(), p.user.trim());
    let (mut out, mut it) = (String::new(), p.proxy.command.trim().chars());
    while let Some(c) = it.next() {
        if c != '%' {
            out.push(c);
            continue;
        }
        match it.next() {
            Some('h' | 'n') if plain(host) => out.push_str(host),
            Some('r') if plain(user) && !user.contains('\\') => out.push_str(user),
            Some('h' | 'n' | 'r') => return Err(tr("Host o utente con caratteri che nel comando proxy non si possono scrivere").into()),
            Some('p') => out.push_str(&p.port.to_string()),
            Some('%') => out.push('%'),
            c => {
                out.push('%');
                out.extend(c);
            }
        }
    }
    Ok(out)
}

#[cfg(target_os = "ios")]
fn command(_: &Profile) -> Result<Road, String> {
    Err(tr("iOS non lascia avviare altri programmi").into())
}

#[cfg(not(target_os = "ios"))]
fn command(p: &Profile) -> Result<Road, String> {
    use std::process::Stdio;
    let line = fill(p)?;
    #[cfg(windows)]
    let mut c = {
        let mut c = tokio::process::Command::new("cmd");
        c.raw_arg("/d /s /c \"").raw_arg(&line).raw_arg("\"").creation_flags(0x0800_0000);
        c
    };
    #[cfg(not(windows))]
    let mut c = {
        let mut c = tokio::process::Command::new(if cfg!(target_os = "android") { "/system/bin/sh" } else { "/bin/sh" });
        // `exec`: chiudendo si ferma il programma, non la shell che lo ha avviato.
        c.arg("-c").arg(format!("exec {line}"));
        c
    };
    let mut child = c.stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::null()).kill_on_drop(true).spawn().map_err(|e| tf!("Comando proxy non avviato: {}", e))?;
    let (r, w) = (child.stdout.take().expect("richiesto"), child.stdin.take().expect("richiesto"));
    Ok(Box::new(Pipe { s: tokio::io::join(r, w), _child: child }))
}

/// I flussi del comando; il programma vive quanto loro.
#[cfg(not(target_os = "ios"))]
struct Pipe {
    s: tokio::io::Join<tokio::process::ChildStdout, tokio::process::ChildStdin>,
    _child: tokio::process::Child,
}

#[cfg(not(target_os = "ios"))]
impl AsyncRead for Pipe {
    fn poll_read(mut self: Pin<&mut Self>, cx: &mut Context<'_>, b: &mut ReadBuf<'_>) -> Poll<std::io::Result<()>> {
        Pin::new(&mut self.s).poll_read(cx, b)
    }
}

#[cfg(not(target_os = "ios"))]
impl AsyncWrite for Pipe {
    fn poll_write(mut self: Pin<&mut Self>, cx: &mut Context<'_>, b: &[u8]) -> Poll<std::io::Result<usize>> {
        Pin::new(&mut self.s).poll_write(cx, b)
    }
    fn poll_flush(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<std::io::Result<()>> {
        Pin::new(&mut self.s).poll_flush(cx)
    }
    fn poll_shutdown(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<std::io::Result<()>> {
        Pin::new(&mut self.s).poll_shutdown(cx)
    }
}

/// SOCKS5 (RFC 1928 e 1929). Il nome lo risolve il proxy.
async fn socks<S: Wire>(s: &mut S, host: &str, port: u16, user: &str, password: &str) -> Result<(), String> {
    let io = |e: std::io::Error| super::fault(&e);
    let auth = !user.is_empty();
    s.write_all(if auth { &[5, 2, 0, 2] } else { &[5, 1, 0] }).await.map_err(io)?;
    let mut b = [0; 2];
    s.read_exact(&mut b).await.map_err(io)?;
    match b {
        [5, 0] => {}
        [5, 2] if auth => {
            let (Ok(u), Ok(p)) = (u8::try_from(user.len()), u8::try_from(password.len())) else { return Err(tr("utente o password troppo lunghi").into()) };
            let m = [&[1, u], user.as_bytes(), &[p], password.as_bytes()].concat();
            s.write_all(&zeroize::Zeroizing::new(m)).await.map_err(io)?;
            s.read_exact(&mut b).await.map_err(io)?;
            if b[1] != 0 {
                return Err(tr("utente o password non accettati").into());
            }
        }
        [5, _] => return Err(tr("vuole un utente e una password").into()),
        _ => return Err(tr("non è un proxy SOCKS5").into()),
    }
    let mut m = vec![5, 1, 0];
    match host.trim_matches(['[', ']']).parse::<std::net::IpAddr>() {
        Ok(std::net::IpAddr::V4(a)) => {
            m.push(1);
            m.extend(a.octets());
        }
        Ok(std::net::IpAddr::V6(a)) => {
            m.push(4);
            m.extend(a.octets());
        }
        Err(_) => {
            m.extend([3, u8::try_from(host.len()).map_err(|_| tr("nome dell'host troppo lungo"))?]);
            m.extend(host.as_bytes());
        }
    }
    m.extend(port.to_be_bytes());
    s.write_all(&m).await.map_err(io)?;
    let mut h = [0; 4];
    s.read_exact(&mut h).await.map_err(io)?;
    if h[1] != 0 {
        return Err(match h[1] {
            2 => tr("la sua regola non permette questo indirizzo").into(),
            3 | 4 => tr("non raggiunge il server").into(),
            5 => tr("il server rifiuta la connessione").into(),
            n => tf!("rifiuta (codice {})", n),
        });
    }
    let rest = match h[3] {
        1 => 4,
        4 => 16,
        _ => s.read_u8().await.map_err(io)?.into(),
    };
    s.read_exact(&mut vec![0; rest + 2]).await.map_err(io)?;
    Ok(())
}

async fn http<S: Wire>(s: &mut S, host: &str, port: u16, user: &str, password: &str) -> Result<(), String> {
    let io = |e: std::io::Error| super::fault(&e);
    let host = host.trim_matches(['[', ']']);
    if host.chars().any(|c| c.is_control() || c.is_whitespace()) {
        return Err(tr("nome dell'host non valido").into());
    }
    let at = if host.contains(':') { format!("[{host}]:{port}") } else { format!("{host}:{port}") };
    let mut m = zeroize::Zeroizing::new(format!("CONNECT {at} HTTP/1.1\r\nHost: {at}\r\n"));
    if !user.is_empty() {
        m.push_str(&format!("Proxy-Authorization: Basic {}\r\n", base64(format!("{user}:{password}").as_bytes())));
    }
    m.push_str("\r\n");
    s.write_all(m.as_bytes()).await.map_err(io)?;
    // Un byte alla volta: dopo la riga vuota comincia già a parlare il server.
    let mut head = vec![];
    while !head.ends_with(b"\r\n\r\n") {
        if head.len() > 16 * 1024 {
            return Err(tr("risposta non valida").into());
        }
        head.push(s.read_u8().await.map_err(io)?);
    }
    let first = String::from_utf8_lossy(&head).lines().next().unwrap_or_default().chars().filter(|c| !c.is_control()).take(100).collect::<String>();
    match first.split_whitespace().nth(1) {
        Some(c) if c.len() == 3 && c.starts_with('2') => Ok(()),
        Some("407") => Err(if user.is_empty() { tr("vuole un utente e una password").into() } else { tr("utente o password non accettati").into() }),
        _ => Err(tf!("rifiuta: {}", first)),
    }
}

fn base64(b: &[u8]) -> String {
    const A: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    b.chunks(3)
        .flat_map(|c| {
            let n = c.iter().fold(0u32, |n, b| n << 8 | u32::from(*b)) << (8 * (3 - c.len()));
            (0..4).map(move |i| if i <= c.len() { char::from(A[(n >> (18 - 6 * i) & 63) as usize]) } else { '=' })
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn base64_as_everyone_writes_it() {
        assert_eq!(["", "f", "fo", "foo", "Aladdin:open sesame"].map(|s| base64(s.as_bytes())), ["", "Zg==", "Zm8=", "Zm9v", "QWxhZGRpbjpvcGVuIHNlc2FtZQ=="]);
    }

    #[test]
    fn a_host_name_never_becomes_a_command() {
        let mut p = Profile { host: "srv-1.lan".into(), port: 2222, user: "io".into(), ..Profile::default() };
        p.proxy.command = "nc -X 5 %h %p # %r 100%%".into();
        assert_eq!(fill(&p).unwrap(), "nc -X 5 srv-1.lan 2222 # io 100%");
        for bad in ["a;id", "$(id)", "-oProxyCommand=x", "a|b", "`id`"] {
            p.host = bad.into();
            assert!(fill(&p).is_err(), "{bad}");
        }
    }
}
