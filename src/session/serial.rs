//! Porte seriali. Lettura e scrittura su due thread: la libreria è bloccante.

use crate::lang::tr;
use crate::tf;
use std::io::{ErrorKind, Read, Write};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc;
use std::time::Duration;

use serialport::{DataBits, FlowControl, Parity, SerialPortType, StopBits};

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
    sink.shared.set_writer(move |c| drop(tx.send(c)));
    std::thread::Builder::new()
        .name("duck-serial".into())
        .spawn(move || {
            let shared = sink.shared.clone();
            let end = run(&p, &mut sink, rx).err();
            sink.note(end.as_deref().unwrap_or(tr("Porta chiusa")));
            shared.set_status(Status::Closed(end));
        })
        .expect("thread seriale");
}

fn run(p: &Profile, sink: &mut Sink, rx: mpsc::Receiver<Cmd>) -> Result<(), String> {
    let mut port = serialport::new(p.device.trim(), p.baud)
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
        .open()
        .map_err(|e| format!("{}: {e}", p.device))?;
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
    let writer = std::thread::spawn(move || {
        for c in rx {
            match c {
                Cmd::Input(b) if write_all(&mut *out, &b).is_ok() => {}
                Cmd::Resize(_) => {}
                _ => break,
            }
        }
        flag.store(true, Ordering::Release);
    });
    let mut buf = [0u8; 4096];
    let end = loop {
        if stop.load(Ordering::Acquire) {
            break Ok(());
        }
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
            Err(e) if matches!(e.kind(), ErrorKind::TimedOut | ErrorKind::Interrupted) => {}
            Err(e) => break Err(tf!("Porta persa: {}", e)),
        }
    };
    sink.shared.send(Cmd::Close);
    let _ = writer.join();
    end
}

/// Con il controllo di flusso attivo la scrittura può scadere: si riprende da dove era.
fn write_all(w: &mut dyn Write, mut b: &[u8]) -> std::io::Result<()> {
    while !b.is_empty() {
        match w.write(b) {
            Ok(0) => return Err(ErrorKind::WriteZero.into()),
            Ok(n) => b = &b[n..],
            Err(e) if matches!(e.kind(), ErrorKind::TimedOut | ErrorKind::Interrupted) => {}
            Err(e) => return Err(e),
        }
    }
    Ok(())
}
