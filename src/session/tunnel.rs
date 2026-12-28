//! I tunnel di un collegamento SSH: si aprono e si chiudono anche a sessione in corso.

use crate::model::{Forward, ForwardKind};
use crate::term::lock;
use crate::tf;
use std::collections::HashMap;
use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};

use russh::client::Handle;
use tokio::io::{AsyncReadExt, AsyncWriteExt, copy_bidirectional};
use tokio::net::{TcpListener, TcpStream};
use tokio::sync::watch;

use super::road::Wire;
use super::ssh::Client;

#[derive(Clone, PartialEq, Debug)]
pub enum State {
    Starting,
    Up,
    Failed(String),
}

pub struct Tunnel {
    pub id: u64,
    pub f: Forward,
    state: Mutex<State>,
    live: AtomicUsize,
    total: AtomicU64,
    stop: watch::Sender<bool>,
}

impl Tunnel {
    pub fn state(&self) -> State {
        lock(&self.state).clone()
    }
    /// Quanti lo stanno usando adesso, e quanti da quando è aperto.
    pub fn used(&self) -> (usize, u64) {
        (self.live.load(Ordering::Relaxed), self.total.load(Ordering::Relaxed))
    }
    async fn stopped(&self) {
        let _ = self.stop.subscribe().wait_for(|x| *x).await;
    }
    /// Lega i due capi finché uno chiude o si ferma il tunnel.
    pub(crate) async fn carry(&self, mut a: impl Wire, mut b: impl Wire) {
        self.live.fetch_add(1, Ordering::Relaxed);
        self.total.fetch_add(1, Ordering::Relaxed);
        tokio::select! {
            _ = copy_bidirectional(&mut a, &mut b) => {}
            _ = self.stopped() => {}
        }
        self.live.fetch_sub(1, Ordering::Relaxed);
    }
}

/// Le porte chieste al server, e di chi sono.
pub(crate) type Remotes = Arc<Mutex<HashMap<u32, Arc<Tunnel>>>>;

pub struct Tunnels {
    h: Arc<Handle<Client>>,
    remotes: Remotes,
    list: Mutex<Vec<Arc<Tunnel>>>,
    next: AtomicU64,
    ctx: eframe::egui::Context,
}

impl Drop for Tunnels {
    fn drop(&mut self) {
        self.close();
    }
}

impl Tunnels {
    pub(crate) fn new(h: Arc<Handle<Client>>, remotes: Remotes, ctx: eframe::egui::Context) -> Arc<Self> {
        Arc::new(Self { h, remotes, list: Mutex::default(), next: AtomicU64::new(1), ctx })
    }

    pub fn list(&self) -> Vec<Arc<Tunnel>> {
        lock(&self.list).clone()
    }

    /// Ne apre uno; com'è andata lo dice il suo stato, e `say` se c'è.
    pub fn open(&self, f: Forward, say: impl FnOnce(String) + Send + 'static) -> Arc<Tunnel> {
        let t = Arc::new(Tunnel {
            id: self.next.fetch_add(1, Ordering::Relaxed),
            f,
            state: Mutex::new(State::Starting),
            live: AtomicUsize::new(0),
            total: AtomicU64::new(0),
            stop: watch::channel(false).0,
        });
        lock(&self.list).push(t.clone());
        let (h, remotes, ctx, u) = (self.h.clone(), self.remotes.clone(), self.ctx.clone(), t.clone());
        super::runtime().spawn(async move {
            let end = tokio::select! {
                r = start(&u, &h, &remotes) => r,
                _ = u.stopped() => return,
            };
            let l = match end {
                Ok(l) => {
                    *lock(&u.state) = State::Up;
                    say(told(&u.f));
                    l
                }
                Err(e) => {
                    say(e.clone());
                    *lock(&u.state) = State::Failed(e);
                    None
                }
            };
            ctx.request_repaint();
            if let Some(l) = l {
                tokio::select! {
                    _ = listen(l, &u, h, ctx) => {}
                    _ = u.stopped() => {}
                }
            }
        });
        t
    }

    pub fn shut(&self, id: u64) {
        let mut l = lock(&self.list);
        let Some(i) = l.iter().position(|t| t.id == id) else { return };
        let t = l.remove(i);
        drop(l);
        t.stop.send_replace(true);
        if t.f.kind == ForwardKind::Remote {
            let key = u32::from(t.f.port);
            let mut r = lock(&self.remotes);
            if r.get(&key).is_some_and(|x| Arc::ptr_eq(x, &t)) {
                r.remove(&key);
                let h = self.h.clone();
                super::runtime().spawn(async move { h.cancel_tcpip_forward(t.f.bind.clone(), key).await });
            }
        }
    }

    pub(crate) fn close(&self) {
        for t in lock(&self.list).drain(..) {
            t.stop.send_replace(true);
        }
        lock(&self.remotes).clear();
    }
}

pub fn told(f: &Forward) -> String {
    match f.kind {
        ForwardKind::Local => tf!("Tunnel locale: {}:{} → {}:{}", f.bind, f.port, f.target, f.target_port),
        ForwardKind::Remote => tf!("Tunnel remoto: {}:{} sul server → {}:{}", f.bind, f.port, f.target, f.target_port),
        ForwardKind::Dynamic => tf!("Tunnel dinamico: proxy SOCKS5 su {}:{}", f.bind, f.port),
    }
}

async fn start(t: &Arc<Tunnel>, h: &Handle<Client>, remotes: &Remotes) -> Result<Option<TcpListener>, String> {
    let f = &t.f;
    if f.kind != ForwardKind::Remote {
        let l = TcpListener::bind((f.bind.trim(), f.port)).await;
        return l.map(Some).map_err(|e| tf!("Porta {}:{} non disponibile: {}", f.bind, f.port, super::busy(&e)));
    }
    // Registrata prima della richiesta: il server può usarla appena risponde.
    let key = u32::from(f.port);
    let taken = {
        let mut r = lock(remotes);
        let taken = r.contains_key(&key);
        if !taken {
            r.insert(key, t.clone());
        }
        taken
    };
    if taken {
        return Err(tf!("La porta {} del server è già di un altro tunnel", f.port));
    }
    h.tcpip_forward(f.bind.clone(), key).await.map(|_| None).map_err(|_| {
        lock(remotes).remove(&key);
        tf!("Il server ha rifiutato l'inoltro remoto della porta {}", f.port)
    })
}

async fn listen(l: TcpListener, t: &Arc<Tunnel>, h: Arc<Handle<Client>>, ctx: eframe::egui::Context) {
    loop {
        let Ok((mut s, from)) = l.accept().await else {
            // Finiti i descrittori: riprovando subito si consumerebbe solo CPU.
            tokio::time::sleep(std::time::Duration::from_millis(200)).await;
            continue;
        };
        let (h, t, ctx) = (h.clone(), t.clone(), ctx.clone());
        tokio::spawn(async move {
            let _ = s.set_nodelay(true);
            let f = &t.f;
            let dynamic = f.kind == ForwardKind::Dynamic;
            let (host, port) = if dynamic {
                match tokio::time::timeout(std::time::Duration::from_secs(20), socks(&mut s)).await {
                    Ok(Ok(to)) => to,
                    _ => return,
                }
            } else {
                (f.target.trim().to_string(), f.target_port)
            };
            let ch = h.channel_open_direct_tcpip(host, port.into(), from.ip().to_string(), from.port().into()).await;
            if dynamic && s.write_all(&[5, if ch.is_ok() { 0 } else { 5 }, 0, 1, 0, 0, 0, 0, 0, 0]).await.is_err() {
                return;
            }
            if let Ok(ch) = ch {
                ctx.request_repaint();
                t.carry(s, ch.into_stream()).await;
                ctx.request_repaint();
            }
        });
    }
}

/// SOCKS5 (RFC 1928), solo CONNECT senza autenticazione. I nomi li risolve il server SSH.
async fn socks(s: &mut TcpStream) -> std::io::Result<(String, u16)> {
    let bad = || std::io::Error::from(std::io::ErrorKind::InvalidData);
    if s.read_u8().await? != 5 {
        return Err(bad());
    }
    let mut methods = vec![0; s.read_u8().await?.into()];
    s.read_exact(&mut methods).await?;
    if !methods.contains(&0) {
        s.write_all(&[5, 0xff]).await?;
        return Err(bad());
    }
    s.write_all(&[5, 0]).await?;
    let mut head = [0; 4];
    s.read_exact(&mut head).await?;
    if head[..2] != [5, 1] {
        s.write_all(&[5, 7, 0, 1, 0, 0, 0, 0, 0, 0]).await?;
        return Err(bad());
    }
    let host = match head[3] {
        1 => std::net::Ipv4Addr::from(s.read_u32().await?).to_string(),
        4 => std::net::Ipv6Addr::from(s.read_u128().await?).to_string(),
        3 => {
            let mut name = vec![0; s.read_u8().await?.into()];
            s.read_exact(&mut name).await?;
            String::from_utf8(name).map_err(|_| bad())?
        }
        _ => return Err(bad()),
    };
    Ok((host, s.read_u16().await?))
}
