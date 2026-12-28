//! La prova di una connessione: ci si collega davvero, senza scheda e senza eseguire nulla, si
//! guarda com'è andata e si chiude. A impronte e password non risponde: dice che sono state chieste.

use std::sync::Arc;
use std::time::{Duration, Instant};

use eframe::egui::Context;

use crate::lang::tr;
use crate::model::{Kind, Profile};
use crate::schemes::Scheme;
use crate::session::Session;
use crate::term::{Ask, Status};
use crate::tf;

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Verdict {
    Good,
    /// Risponde, ma aspetta qualcosa da chi si collega.
    Asks,
    Bad,
}

pub struct Probe {
    live: Option<Session>,
    since: Instant,
    pub end: Option<(Verdict, String)>,
    /// La chiave di un host mai visto, da accettare o no; solo per chi la guarda.
    pub ask: Option<Ask>,
    seen: bool,
}

const PATIENCE: Duration = Duration::from_secs(25);

/// Solo il collegamento: niente comandi all'accesso, né porte inoltrate, né password in chiaro.
fn bare(p: &Profile) -> Profile {
    let mut q = Profile { steps: vec![], script: String::new(), forwards: vec![], x11: false, agent: false, reuse: false, stay: false, clear: false, env: String::new(), ..p.clone() };
    if q.kind != Kind::Ssh {
        (q.user, q.password) = Default::default();
    }
    q
}

impl Probe {
    pub fn start(ctx: &Context, p: &Profile, chain: Vec<Profile>, scheme: Arc<Scheme>, seen: bool) -> Self {
        Probe { live: Some(Session::open(ctx, bare(p), chain, 100, scheme)), since: Instant::now(), end: None, ask: None, seen }
    }

    pub fn failed(why: String) -> Self {
        Probe { live: None, since: Instant::now(), end: Some((Verdict::Bad, why)), ask: None, seen: false }
    }

    pub fn running(&self) -> bool {
        self.live.is_some()
    }

    /// La risposta all'impronta: la prova riprende da dov'era.
    pub fn answer(&mut self, yes: bool) {
        if let Some(a) = self.ask.take() {
            let _ = a.reply.send(yes.then(Vec::new));
            self.since = Instant::now();
        }
    }

    pub fn poll(&mut self) {
        if self.ask.is_some() {
            return;
        }
        let Some(s) = &self.live else { return };
        let ms = self.since.elapsed().as_millis();
        let end = match s.shared.status() {
            Status::Open => match s.shared.kex() {
                Some(k) => {
                    let how = if k.post_quantum { tr("post-quantum") } else { tr("classico") };
                    (Verdict::Good, tf!("Funziona: accesso riuscito in {} ms, scambio {}", ms, how))
                }
                None => (Verdict::Good, tf!("Risponde in {} ms", ms)),
            },
            Status::Closed(why) => (Verdict::Bad, why.unwrap_or_else(|| tr("Connessione chiusa").into())),
            Status::Connecting => {
                if let Some(a) = s.shared.next_ask() {
                    if self.seen && a.fields.is_empty() {
                        self.ask = Some(a);
                        return;
                    }
                    let what: Vec<&str> = a.fields.iter().map(|f| f.0.trim_end_matches(':')).collect();
                    match a.wrong {
                        Some(why) => (Verdict::Bad, why.into()),
                        None => (Verdict::Asks, tf!("Risponde, ma per entrare chiede: {}", if what.is_empty() { a.title } else { what.join(", ") })),
                    }
                } else if self.since.elapsed() > PATIENCE {
                    (Verdict::Bad, tf!("Nessuna risposta in {} s", PATIENCE.as_secs()))
                } else {
                    return;
                }
            }
        };
        self.end = Some(end);
        // Lasciando la sessione si chiude anche il collegamento.
        self.live = None;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{Forward, Step};

    #[test]
    fn a_probe_runs_nothing_and_types_no_password_in_clear() {
        let p = Profile { kind: Kind::Telnet, user: "u".into(), password: "x".into(), steps: vec![Step::default()], forwards: vec![Forward::default()], ..Profile::default() };
        let q = bare(&p);
        assert!(q.steps.is_empty() && q.forwards.is_empty() && q.user.is_empty() && q.password.is_empty());
        assert_eq!(bare(&Profile { kind: Kind::Ssh, ..p }).password, "x");
    }

    #[test]
    fn a_probe_tells_an_open_port_from_a_closed_one() {
        let l = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let port = l.local_addr().unwrap().port();
        let run = || {
            let p = Profile { kind: Kind::Raw, host: "127.0.0.1".into(), port, ..Profile::default() };
            let mut x = Probe::start(&Context::default(), &p, vec![], crate::schemes::pick("", true), false);
            while x.running() {
                std::thread::sleep(Duration::from_millis(5));
                x.poll();
            }
            x.end.unwrap().0
        };
        assert_eq!(run(), Verdict::Good);
        drop(l);
        assert_eq!(run(), Verdict::Bad);
    }
}
