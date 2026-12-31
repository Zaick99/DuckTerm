//! Porte seriali. Lettura e scrittura su due thread: la libreria è bloccante.

use crate::lang::tr;
use crate::tf;
use std::io::{ErrorKind, Read, Write};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc;
use std::time::{Duration, Instant};

use serialport::{ClearBuffer, DataBits, FlowControl, Parity, SerialPort, SerialPortType, StopBits};

use super::{Login, Script};
use crate::model::Profile;
use crate::term::{Cmd, Sink, Status};

/// Nome della porta e descrizione leggibile.
pub fn ports() -> Vec<(String, String)> {
    let mut v: Vec<_> = serialport::available_ports()
        .unwrap_or_default()
        .into_iter()
        .map(|p| {
            let d = match p.port_type {
                SerialPortType::UsbPort(u) => u.product.unwrap_or_else(|| "USB".into()),
                SerialPortType::BluetoothPort => "Bluetooth".into(),
                _ => String::new(),
            };
            (p.port_name, d)
        })
        .collect();
    v.sort();
    v
}

pub fn start(p: Profile, mut sink: Sink) {
    let (tx, rx) = mpsc::channel();
    let pipe = Pipe::default();
    let quit = pipe.quit.clone();
    sink.shared.set_writer(move |c| {
        // La chiusura non aspetta il suo turno: davanti può esserci una scrittura che non finisce mai.
        if matches!(c, Cmd::Close) {
            quit.store(true, Ordering::Release);
        }
        drop(tx.send(c));
    });
    std::thread::Builder::new()
        .name("duck-serial".into())
        .spawn(move || {
            let shared = sink.shared.clone();
            let end = run(&p, &mut sink, rx, pipe).err();
            sink.note(end.as_deref().unwrap_or(tr("Porta chiusa")));
            shared.set_status(Status::Closed(end));
        })
        .expect("thread seriale");
}

fn run(p: &Profile, sink: &mut Sink, rx: mpsc::Receiver<Cmd>, pipe: Pipe) -> Result<(), String> {
    let port = serialport::new(p.device.trim(), p.baud)
        .data_bits(match p.data_bits {
            5 => DataBits::Five,
            6 => DataBits::Six,
            7 => DataBits::Seven,
            _ => DataBits::Eight,
        })
        .stop_bits(if p.stop_bits == 2 { StopBits::Two } else { StopBits::One })
        .parity(match p.parity {
            'E' => Parity::Even,
            'O' => Parity::Odd,
            _ => Parity::None,
        })
        .flow_control(match p.flow {
            'H' => FlowControl::Hardware,
            'S' => FlowControl::Software,
            _ => FlowControl::None,
        })
        .timeout(Duration::from_millis(50))
        .open_native()
        .map_err(|e| format!("{}: {e}", p.device))?;
    // Una scrittura più grande del posto rimasto si fermerebbe nel sistema, dove nessuno la può interrompere.
    #[cfg(unix)]
    {
        use std::os::fd::AsRawFd;
        let fd = port.as_raw_fd();
        // SAFETY: il descrittore è di `port`, che è ancora aperta; si cambia solo una sua opzione.
        let done = unsafe {
            let now = libc::fcntl(fd, libc::F_GETFL);
            now >= 0 && libc::fcntl(fd, libc::F_SETFL, now | libc::O_NONBLOCK) >= 0
        };
        if !done {
            return Err(format!("{}: {}", p.device, std::io::Error::last_os_error()));
        }
    }
    let mut port: Box<dyn SerialPort> = Box::new(port);
    let mut out = port.try_clone().map_err(|e| e.to_string())?;
    sink.note(&tf!("{} aperta a {} baud", p.device, p.baud));
    sink.shared.set_status(Status::Open);

    let mut script = Script::new(&p.steps);
    let mut login = Login::new(p);
    if let Some(b) = script.start() {
        sink.shared.input(b);
    }
    let stop = Arc::new(AtomicBool::new(false));
    let flag = stop.clone();
    let held = pipe.held.clone();
    let writer = std::thread::spawn(move || {
        let mut end = Ok(());
        for c in rx {
            match c {
                Cmd::Input(b) => match pipe.write_all(&mut *out, &b) {
                    Ok(true) => {}
                    Ok(false) => break,
                    Err(e) => {
                        end = Err(tf!("Scrittura sulla porta non riuscita: {}", e));
                        break;
                    }
                },
                Cmd::Resize(_) => {}
                Cmd::Close => break,
            }
        }
        flag.store(true, Ordering::Release);
        end
    });
    let mut said = false;
    let mut buf = [0u8; 4096];
    let end = loop {
        if stop.load(Ordering::Acquire) {
            break Ok(());
        }
        let stuck = held.load(Ordering::Acquire);
        if stuck && !said {
            sink.note(tr("La porta non accetta dati: il controllo di flusso li tiene fermi"));
        }
        said = stuck;
        match port.read(&mut buf) {
            Ok(0) => break Ok(()),
            Ok(n) => {
                sink.feed(&buf[..n]);
                let mut r = script.feed(&buf[..n]);
                r.extend(login.feed(&buf[..n]));
                if !r.is_empty() {
                    sink.shared.input(r);
                }
            }
            Err(e) if matches!(e.kind(), ErrorKind::TimedOut | ErrorKind::Interrupted | ErrorKind::WouldBlock) => {}
            Err(e) => break Err(tf!("Porta persa: {}", e)),
        }
    };
    sink.shared.send(Cmd::Close);
    let wrote = writer.join().unwrap_or(Ok(()));
    drain(&*port);
    end.and(wrote)
}

/// Prima di chiudere lascia partire ciò che il sistema ha ancora in coda, finché scende; ciò che è fermo si
/// butta, altrimenti la chiusura aspetterebbe lei, anche mezzo minuto.
fn drain(port: &dyn SerialPort) {
    let begun = Instant::now();
    let (mut left, mut moved) = (u32::MAX, begun);
    loop {
        match port.bytes_to_write() {
            Ok(n) if n > 0 => {
                if n < left {
                    (left, moved) = (n, Instant::now());
                }
            }
            _ => return,
        }
        if moved.elapsed() > Pipe::LAST || begun.elapsed() > Duration::from_secs(3) {
            let _ = port.clear(ClearBuffer::Output);
            return;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
}

/// Ciò che chi scrive e chi legge sanno l'uno dell'altro, fuori dalla coda dei comandi.
#[derive(Clone, Default)]
struct Pipe {
    /// Si vuole chiudere.
    quit: Arc<AtomicBool>,
    /// Da un po' la porta non prende niente.
    held: Arc<AtomicBool>,
}

impl Pipe {
    /// Dopo quanto dire che la porta non prende dati.
    const HELD: Duration = Duration::from_secs(2);
    /// Quanto si aspetta ancora, chiudendo, ciò che era già in partenza.
    const LAST: Duration = Duration::from_millis(400);

    /// Con il controllo di flusso attivo la scrittura può scadere: si riprende da dove era, finché non si
    /// chiude. Falso se si è chiuso prima della fine.
    fn write_all(&self, w: &mut dyn Write, mut b: &[u8]) -> std::io::Result<bool> {
        let (mut moved, mut closing) = (Instant::now(), None);
        while !b.is_empty() {
            match w.write(b) {
                Ok(0) => return Err(ErrorKind::WriteZero.into()),
                Ok(n) => {
                    b = &b[n..];
                    moved = Instant::now();
                    self.held.store(false, Ordering::Release);
                }
                Err(e) if matches!(e.kind(), ErrorKind::TimedOut | ErrorKind::Interrupted | ErrorKind::WouldBlock) => {
                    if e.kind() == ErrorKind::WouldBlock {
                        std::thread::sleep(Duration::from_millis(5));
                    }
                    self.held.store(moved.elapsed() >= Self::HELD, Ordering::Release);
                }
                Err(e) => return Err(e),
            }
            if !b.is_empty() && self.quit.load(Ordering::Acquire) && closing.get_or_insert_with(Instant::now).elapsed() >= Self::LAST {
                return Ok(false);
            }
        }
        Ok(true)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Prende pochi byte per volta, poi scade sempre o si rompe.
    struct Port {
        took: Vec<u8>,
        room: usize,
        then: ErrorKind,
        turn: usize,
    }

    impl Write for Port {
        fn write(&mut self, b: &[u8]) -> std::io::Result<usize> {
            self.turn += 1;
            std::thread::sleep(Duration::from_millis(2));
            if self.took.len() >= self.room {
                return Err(self.then.into());
            }
            if self.turn.is_multiple_of(2) {
                return Err(ErrorKind::TimedOut.into());
            }
            let n = b.len().min(3).min(self.room - self.took.len());
            self.took.extend(&b[..n]);
            Ok(n)
        }
        fn flush(&mut self) -> std::io::Result<()> {
            Ok(())
        }
    }

    /// Una porta vera, anche se finta: dall'altra parte non legge nessuno.
    #[cfg(target_os = "linux")]
    #[test]
    fn a_big_paste_nobody_reads_does_not_keep_the_port() {
        use std::os::fd::{AsRawFd, FromRawFd, OwnedFd};
        // SAFETY: chiamate di libc su un descrittore appena creato, che passa subito a `OwnedFd`.
        let (master, name) = unsafe {
            let fd = libc::posix_openpt(libc::O_RDWR | libc::O_NOCTTY);
            assert!(fd >= 0);
            let master = OwnedFd::from_raw_fd(fd);
            assert_eq!((libc::grantpt(master.as_raw_fd()), libc::unlockpt(master.as_raw_fd())), (0, 0));
            let mut name = [0; 128];
            assert_eq!(libc::ptsname_r(master.as_raw_fd(), name.as_mut_ptr(), name.len()), 0);
            (master, std::ffi::CStr::from_ptr(name.as_ptr()).to_str().unwrap().to_owned())
        };
        for size in [20, 200_000] {
            let (screen, shared) = crate::term::new(&eframe::egui::Context::default(), 50, crate::schemes::pick("", true));
            let mut p = Profile::of(crate::model::Kind::Serial);
            p.device.clone_from(&name);
            start(p, Sink::new(screen, shared.clone()));
            let until = |what: &str, ok: &dyn Fn(&Status) -> bool| {
                let since = Instant::now();
                while !ok(&shared.status()) {
                    assert!(since.elapsed() < Duration::from_secs(5), "{size}: {what}");
                    std::thread::sleep(Duration::from_millis(5));
                }
            };
            until("non si apre", &|s| *s == Status::Open);
            shared.input(vec![b'x'; size]);
            std::thread::sleep(Duration::from_millis(300));
            shared.send(Cmd::Close);
            until("non si chiude", &|s| *s == Status::Closed(None));
        }
        drop(master);
    }

    fn port(room: usize, then: ErrorKind) -> Port {
        Port { took: vec![], room, then, turn: 0 }
    }

    #[test]
    fn timeouts_neither_lose_nor_repeat_bytes() {
        let mut w = port(100, ErrorKind::TimedOut);
        assert!(Pipe::default().write_all(&mut w, b"show running-config\r").unwrap());
        assert_eq!(w.took, b"show running-config\r");
    }

    #[test]
    fn a_held_port_still_closes_and_a_broken_one_says_why() {
        let pipe = Pipe::default();
        let quit = pipe.quit.clone();
        std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(100));
            quit.store(true, Ordering::Release);
        });
        let since = Instant::now();
        let mut w = port(5, ErrorKind::TimedOut);
        assert!(!pipe.write_all(&mut w, b"reload in 5\r").unwrap());
        assert!(since.elapsed() < Duration::from_secs(2));
        assert_eq!(w.took, b"reloa");
        let e = Pipe::default().write_all(&mut port(5, ErrorKind::BrokenPipe), b"reload in 5\r").unwrap_err();
        assert_eq!(e.kind(), ErrorKind::BrokenPipe);
    }
}
