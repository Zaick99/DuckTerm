//! I suoni dell'interfaccia: un «bop» morbido, calcolato e non registrato. Li riproduce il
//! sistema; se non può, si resta in silenzio.

use std::sync::OnceLock;

const RATE: u32 = 48_000;

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Debug)]
pub enum Sound {
    Click,
    Close,
    Open,
    Connected,
}

impl Sound {
    /// Le note: quando comincia, da che frequenza a che frequenza scivola, quanto è forte.
    fn notes(self) -> &'static [(f32, f32, f32, f32)] {
        match self {
            Sound::Click => &[(0.0, 390.0, 290.0, 0.10)],
            Sound::Close => &[(0.0, 330.0, 196.0, 0.14)],
            Sound::Open => &[(0.0, 330.0, 440.0, 0.14)],
            Sound::Connected => &[(0.0, 392.0, 392.0, 0.12), (0.09, 587.0, 587.0, 0.12)],
        }
    }

    fn samples(self) -> Vec<i16> {
        let notes = self.notes();
        let long = notes.iter().map(|n| n.0).fold(0.0, f32::max) + 0.24;
        let mut out = vec![0f32; (long * RATE as f32) as usize];
        for &(at, from, to, loud) in notes {
            let mut phase = 0.0f32;
            for (i, s) in out[(at * RATE as f32) as usize..].iter_mut().enumerate() {
                let t = i as f32 / RATE as f32;
                // Entra in 4 ms e svanisce: niente scatti all'inizio né alla fine.
                let shape = (t / 0.004).min(1.0) * (-t * 26.0).exp() * ((0.24 - t) / 0.02).clamp(0.0, 1.0);
                phase += std::f32::consts::TAU * (to + (from - to) * (-t * 30.0).exp()) / RATE as f32;
                *s += loud * shape * (phase.sin() + 0.18 * (phase * 2.0).sin());
            }
        }
        out.iter().map(|s| (s.clamp(-1.0, 1.0) * 32767.0) as i16).collect()
    }

    #[cfg(not(target_os = "android"))]
    fn wav(self) -> Vec<u8> {
        let data: Vec<u8> = self.samples().iter().flat_map(|s| s.to_le_bytes()).collect();
        let mut out = b"RIFF".to_vec();
        out.extend((36 + data.len() as u32).to_le_bytes());
        out.extend(b"WAVEfmt ");
        out.extend(16u32.to_le_bytes());
        out.extend([1, 0, 1, 0]);
        out.extend(RATE.to_le_bytes());
        out.extend((RATE * 2).to_le_bytes());
        out.extend([2, 0, 16, 0]);
        out.extend(b"data");
        out.extend((data.len() as u32).to_le_bytes());
        out.extend(data);
        out
    }
}

/// Suona senza far aspettare la finestra.
pub fn play(s: Sound) {
    static QUEUE: OnceLock<std::sync::mpsc::Sender<Sound>> = OnceLock::new();
    let q = QUEUE.get_or_init(|| {
        let (tx, rx) = std::sync::mpsc::channel::<Sound>();
        let _ = std::thread::Builder::new().name("suoni".into()).spawn(move || {
            while let Ok(mut s) = rx.recv() {
                // Se ne sono arrivati altri nel frattempo conta l'ultimo: in ritardo disturbano.
                while let Ok(next) = rx.try_recv() {
                    s = next;
                }
                system::play(s);
            }
        });
        tx
    });
    let _ = q.send(s);
}

#[cfg(windows)]
mod system {
    use super::Sound;
    use std::sync::OnceLock;

    #[link(name = "winmm")]
    unsafe extern "system" {
        fn PlaySoundW(sound: *const u8, module: *mut core::ffi::c_void, flags: u32) -> i32;
    }

    pub fn play(s: Sound) {
        // Con SND_ASYNC Windows legge la memoria mentre suona: deve restare lì per sempre.
        static ALL: OnceLock<[Vec<u8>; 4]> = OnceLock::new();
        let all = ALL.get_or_init(|| [Sound::Click, Sound::Close, Sound::Open, Sound::Connected].map(Sound::wav));
        const ASYNC_NODEFAULT_MEMORY: u32 = 0x1 | 0x2 | 0x4;
        // SAFETY: il puntatore è a un WAV completo e statico, come vuole SND_MEMORY.
        unsafe { PlaySoundW(all[s as usize].as_ptr(), std::ptr::null_mut(), ASYNC_NODEFAULT_MEMORY) };
    }
}

/// Il file del suono, scritto la prima volta.
#[cfg(all(unix, not(target_os = "android")))]
fn file(s: Sound) -> Option<std::path::PathBuf> {
    let at = crate::store::dir().join("sounds").join(format!("{s:?}.wav").to_lowercase());
    let wav = s.wav();
    if !std::fs::read(&at).is_ok_and(|old| old == wav) {
        std::fs::create_dir_all(at.parent()?).ok()?;
        std::fs::write(&at, wav).ok()?;
    }
    Some(at)
}

#[cfg(target_os = "macos")]
mod system {
    use super::Sound;
    use core::ffi::c_void;
    use std::os::unix::ffi::OsStrExt;

    #[link(name = "CoreFoundation", kind = "framework")]
    unsafe extern "C" {
        fn CFURLCreateFromFileSystemRepresentation(alloc: *const c_void, path: *const u8, len: isize, dir: u8) -> *const c_void;
        fn CFRelease(x: *const c_void);
    }
    #[link(name = "AudioToolbox", kind = "framework")]
    unsafe extern "C" {
        fn AudioServicesCreateSystemSoundID(url: *const c_void, id: *mut u32) -> i32;
        fn AudioServicesPlaySystemSound(id: u32);
    }

    pub fn play(s: Sound) {
        use std::cell::RefCell;
        // Un solo filo riproduce: l'elenco dei suoni già caricati è suo.
        thread_local!(static IDS: RefCell<[u32; 4]> = const { RefCell::new([0; 4]) });
        IDS.with_borrow_mut(|ids| {
            let id = &mut ids[s as usize];
            if *id == 0 {
                let Some(f) = super::file(s) else { return };
                let b = f.as_os_str().as_bytes();
                // SAFETY: percorso valido con la sua lunghezza; l'URL si rilascia dopo l'uso.
                unsafe {
                    let url = CFURLCreateFromFileSystemRepresentation(std::ptr::null(), b.as_ptr(), b.len() as isize, 0);
                    if url.is_null() {
                        return;
                    }
                    if AudioServicesCreateSystemSoundID(url, id) != 0 {
                        *id = 0;
                    }
                    CFRelease(url);
                }
            }
            if *id != 0 {
                // SAFETY: identificativo appena ottenuto dal sistema.
                unsafe { AudioServicesPlaySystemSound(*id) };
            }
        });
    }
}

#[cfg(all(unix, not(any(target_os = "macos", target_os = "android"))))]
mod system {
    use super::Sound;
    use std::process::{Command, Stdio};

    /// Legarsi ad ALSA impedirebbe l'avvio dove manca: si usa il lettore che c'è.
    pub fn play(s: Sound) {
        let Some(f) = super::file(s) else { return };
        for (p, args) in [("pw-play", &[][..]), ("paplay", &[]), ("aplay", &["-q"])] {
            let run = Command::new(p).args(args).arg(&f).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).status();
            if run.is_ok_and(|r| r.success()) {
                return;
            }
        }
    }
}

#[cfg(target_os = "android")]
mod system {
    use super::{RATE, Sound};
    use core::ffi::c_void;

    #[link(name = "aaudio")]
    unsafe extern "C" {
        fn AAudio_createStreamBuilder(b: *mut *mut c_void) -> i32;
        fn AAudioStreamBuilder_setFormat(b: *mut c_void, format: i32);
        fn AAudioStreamBuilder_setChannelCount(b: *mut c_void, n: i32);
        fn AAudioStreamBuilder_setSampleRate(b: *mut c_void, rate: i32);
        fn AAudioStreamBuilder_openStream(b: *mut c_void, s: *mut *mut c_void) -> i32;
        fn AAudioStreamBuilder_delete(b: *mut c_void) -> i32;
        fn AAudioStream_requestStart(s: *mut c_void) -> i32;
        fn AAudioStream_write(s: *mut c_void, data: *const i16, frames: i32, timeout: i64) -> i32;
        fn AAudioStream_close(s: *mut c_void) -> i32;
    }

    pub fn play(s: Sound) {
        let mut pcm = s.samples();
        // Un po' di silenzio in coda: chiudendo si perde ciò che è ancora nel buffer.
        pcm.resize(pcm.len() + RATE as usize / 5, 0);
        // SAFETY: ogni oggetto si usa solo se creato e si libera una volta; la scrittura è
        // bloccante e legge tanti campioni quanti ce ne sono.
        unsafe {
            let (mut b, mut out) = (std::ptr::null_mut(), std::ptr::null_mut());
            if AAudio_createStreamBuilder(&mut b) != 0 {
                return;
            }
            AAudioStreamBuilder_setFormat(b, 1);
            AAudioStreamBuilder_setChannelCount(b, 1);
            AAudioStreamBuilder_setSampleRate(b, RATE as i32);
            if AAudioStreamBuilder_openStream(b, &mut out) == 0 {
                if AAudioStream_requestStart(out) == 0 {
                    AAudioStream_write(out, pcm.as_ptr(), pcm.len() as i32, 1_000_000_000);
                }
                AAudioStream_close(out);
            }
            AAudioStreamBuilder_delete(b);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn soft_and_without_snaps() {
        for s in [Sound::Click, Sound::Close, Sound::Open, Sound::Connected] {
            let x = s.samples();
            let peak = x.iter().map(|v| v.unsigned_abs()).max().unwrap();
            assert!((2000..7000).contains(&peak), "{s:?} {peak}");
            assert!(x[0].abs() < 50 && x[x.len() - 1].abs() < 50, "{s:?}");
            assert!(x.windows(2).all(|w| (i32::from(w[1]) - i32::from(w[0])).abs() < 900), "{s:?}");
            assert_eq!(s.wav().len(), 44 + 2 * x.len());
        }
    }
}
