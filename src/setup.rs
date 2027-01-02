//! L'installazione su Windows. L'installer è DuckTerm stesso: un file con «Setup» nel nome, invece di
//! aprire una console, si copia fra i programmi dell'utente. Lì può scrivere, e così si aggiorna da solo.

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::Instant;

use eframe::egui::{self, Color32, Frame, Id, Key, Margin, Rect, RichText, Sense, Stroke, Ui, ViewportCommand, pos2, vec2};
use windows::Win32::System::Com::{CLSCTX_INPROC_SERVER, COINIT_APARTMENTTHREADED, CoCreateInstance, CoInitializeEx, CoUninitialize, IPersistFile};
use windows::Win32::System::Registry::{HKEY_CURRENT_USER, REG_DWORD, REG_SZ, REG_VALUE_TYPE, RRF_RT_REG_SZ, RegDeleteTreeW, RegGetValueW, RegSetKeyValueW};
use windows::Win32::UI::Shell::{IShellLinkW, ShellLink};
use windows::core::{HSTRING, Interface};

use crate::duck::{self, Palette};
use crate::lang::tr;
use crate::motion;
use crate::tf;
use crate::update::Version;

const VERSION: &str = env!("CARGO_PKG_VERSION");
/// Dove Windows tiene l'elenco delle app installate.
const KEY: &str = r"Software\Microsoft\Windows\CurrentVersion\Uninstall\DuckTerm";
const SIZE: egui::Vec2 = vec2(480.0, 452.0);

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Task {
    Install,
    Remove,
}

/// Cosa deve fare questo programma, se non aprire un terminale; `true`: senza finestra.
pub fn task(args: &[String], stem: &str) -> Option<(Task, bool)> {
    let quiet = |a: &String| matches!(a.to_lowercase().as_str(), "/s" | "--silent");
    match args {
        [a, rest @ ..] if a == "--uninstall" && rest.iter().all(quiet) => Some((Task::Remove, !rest.is_empty())),
        _ if stem.to_lowercase().contains("setup") && args.iter().all(quiet) => Some((Task::Install, !args.is_empty())),
        _ => None,
    }
}

/// Torna il codice d'uscita.
pub fn run(task: Task, quiet: bool) -> i32 {
    // Ciò che si toglie si toglie solo dopo la conferma, e il file aperto dopo l'uscita.
    let removed = if quiet {
        let r = match task {
            Task::Install => install(desk_link().exists() || !target().exists()),
            Task::Remove => remove(),
        };
        if r.is_err() {
            return 1;
        }
        task == Task::Remove
    } else {
        let state = Arc::new(Mutex::new(Stage::Ask));
        let seen = state.clone();
        let options = eframe::NativeOptions {
            viewport: crate::app::frame::undecorated(
                egui::ViewportBuilder::default().with_title(if task == Task::Install { "DuckTerm Setup" } else { "DuckTerm" }).with_icon(crate::app::icon()).with_inner_size(SIZE).with_resizable(false),
            ),
            centered: true,
            ..Default::default()
        };
        if eframe::run_native("DuckTerm Setup", options, Box::new(move |cc| Ok(Box::new(Face::new(cc, task, state))))).is_err() {
            return 1;
        }
        let done = *seen.lock().unwrap_or_else(|e| e.into_inner()) == Stage::Done;
        task == Task::Remove && done
    };
    if removed {
        sweep();
    }
    0
}

fn var(k: &str) -> PathBuf {
    std::env::var_os(k).filter(|v| !v.is_empty()).map(PathBuf::from).unwrap_or_default()
}

fn folder() -> PathBuf {
    var("LOCALAPPDATA").join(r"Programs\DuckTerm")
}

fn target() -> PathBuf {
    folder().join("DuckTerm.exe")
}

fn menu_link() -> PathBuf {
    var("APPDATA").join(r"Microsoft\Windows\Start Menu\Programs\DuckTerm.lnk")
}

fn desk_link() -> PathBuf {
    crate::files::desktop().join("DuckTerm.lnk")
}

fn install(desk: bool) -> Result<(), String> {
    let err = |e: std::io::Error| e.to_string();
    if var("LOCALAPPDATA").as_os_str().is_empty() {
        return Err(tr("Windows non dice qual è la cartella dei programmi").into());
    }
    let (dir, to) = (folder(), target());
    std::fs::create_dir_all(&dir).map_err(err)?;
    // Si riscrive invece di copiare: con la copia verrebbe anche il segno «scaricato da Internet».
    let bytes = std::fs::read(std::env::current_exe().map_err(err)?).map_err(err)?;
    let next = dir.join("DuckTerm.new.exe");
    std::fs::write(&next, &bytes).map_err(err)?;
    if to.exists() {
        // Quella aperta si può rinominare; la toglie la nuova al primo avvio.
        let old = dir.join(format!("DuckTerm.old-{}.exe", std::process::id()));
        std::fs::rename(&to, &old).map_err(err)?;
        if let Err(e) = std::fs::rename(&next, &to) {
            let _ = std::fs::rename(&old, &to);
            return Err(e.to_string());
        }
        let _ = std::fs::remove_file(old);
    } else {
        std::fs::rename(&next, &to).map_err(err)?;
    }
    link(&menu_link(), &to)?;
    if desk {
        link(&desk_link(), &to)?;
    } else {
        let _ = std::fs::remove_file(desk_link());
    }
    let quoted = format!("\"{}\"", to.display());
    for (name, v) in [
        ("DisplayName", "DuckTerm"),
        ("DisplayVersion", VERSION),
        ("Publisher", "Zaick"),
        ("DisplayIcon", &to.display().to_string()),
        ("InstallLocation", &dir.display().to_string()),
        ("UninstallString", &format!("{quoted} --uninstall")),
        ("QuietUninstallString", &format!("{quoted} --uninstall /S")),
        ("URLInfoAbout", env!("CARGO_PKG_REPOSITORY")),
    ] {
        set(name, v)?;
    }
    for (name, n) in [("NoModify", 1), ("NoRepair", 1), ("EstimatedSize", bytes.len() as u32 / 1024)] {
        put(name, REG_DWORD, &n.to_le_bytes())?;
    }
    Ok(())
}

/// Collegamenti e voce nell'elenco; il programma, che è in uso, se ne va con `sweep`.
fn remove() -> Result<(), String> {
    for l in [menu_link(), desk_link()] {
        match std::fs::remove_file(l) {
            Err(e) if e.kind() != std::io::ErrorKind::NotFound => return Err(e.to_string()),
            _ => {}
        }
    }
    // SAFETY: il nome della chiave è una stringa terminata da zero che vive quanto la chiamata.
    let _ = unsafe { RegDeleteTreeW(HKEY_CURRENT_USER, &HSTRING::from(KEY)) };
    Ok(())
}

/// Windows non cancella un programma in uso: lo fa un comando che aspetta la sua chiusura. Toglie solo
/// i file di DuckTerm, e la cartella se resta vuota.
fn sweep() {
    use std::os::windows::process::CommandExt;
    const NO_WINDOW: u32 = 0x0800_0000;
    let dir = folder();
    let line = concat!(
        r#"/d /c for /l %i in (1,1,60) do (ping -n 2 127.0.0.1 >nul & del /f /q "%DUCK%\DuckTerm.exe" "%DUCK%\DuckTerm.new.exe" "%DUCK%\DuckTerm.old-*.exe" "#,
        r#"& if not exist "%DUCK%\DuckTerm.exe" (rmdir "%DUCK%" & exit))"#
    );
    let _ = std::process::Command::new(crate::files::system(r"System32\cmd.exe"))
        .raw_arg(line)
        .env("DUCK", dir)
        .current_dir(std::env::temp_dir())
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .creation_flags(NO_WINDOW)
        .spawn();
}

/// Dopo un aggiornamento fatto da sé, l'elenco delle app deve dire la versione vera.
pub fn refresh() {
    let here = std::env::current_exe().is_ok_and(|e| e == target());
    if here && installed().is_some_and(|v| v != VERSION) {
        let _ = set("DisplayVersion", VERSION);
    }
}

fn put(name: &str, kind: REG_VALUE_TYPE, bytes: &[u8]) -> Result<(), String> {
    // SAFETY: le stringhe e i dati vivono quanto la chiamata, e la lunghezza è la loro.
    unsafe { RegSetKeyValueW(HKEY_CURRENT_USER, &HSTRING::from(KEY), &HSTRING::from(name), kind.0, Some(bytes.as_ptr().cast()), bytes.len() as u32) }.ok().map_err(|e| e.message())
}

fn set(name: &str, v: &str) -> Result<(), String> {
    let wide: Vec<u8> = v.encode_utf16().chain([0]).flat_map(u16::to_le_bytes).collect();
    put(name, REG_SZ, &wide)
}

/// La versione installata, se c'è.
fn installed() -> Option<String> {
    let mut buf = [0u16; 64];
    let mut n = size_of_val(&buf) as u32;
    // SAFETY: il sistema scrive al più `n` byte in `buf`, e termina la stringa.
    unsafe { RegGetValueW(HKEY_CURRENT_USER, &HSTRING::from(KEY), &HSTRING::from("DisplayVersion"), RRF_RT_REG_SZ, None, Some(buf.as_mut_ptr().cast()), Some(&mut n)) }.ok().ok()?;
    Some(String::from_utf16_lossy(buf.split(|c| *c == 0).next()?))
}

fn link(at: &Path, to: &Path) -> Result<(), String> {
    let make = || -> windows::core::Result<()> {
        // SAFETY: COM è avviato in questo thread da chi chiama, e le stringhe vivono quanto le chiamate.
        unsafe {
            let l: IShellLinkW = CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER)?;
            l.SetPath(&HSTRING::from(to))?;
            l.SetIconLocation(&HSTRING::from(to), 0)?;
            l.SetWorkingDirectory(&HSTRING::from(var("USERPROFILE").as_path()))?;
            l.SetDescription(&HSTRING::from("SSH, Telnet, SFTP"))?;
            l.cast::<IPersistFile>()?.Save(&HSTRING::from(at), true)
        }
    };
    if let Some(d) = at.parent() {
        std::fs::create_dir_all(d).map_err(|e| e.to_string())?;
    }
    // SAFETY: ogni avvio riuscito ha la sua chiusura, nello stesso thread.
    let up = unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) }.is_ok();
    let r = make().map_err(|e| e.message());
    if up {
        unsafe { CoUninitialize() };
    }
    r
}

#[derive(Clone, PartialEq)]
enum Stage {
    Ask,
    Working,
    Done,
    Failed(String),
}

struct Face {
    task: Task,
    stage: Arc<Mutex<Stage>>,
    logo: [egui::TextureHandle; 2],
    desk: bool,
    had: Option<String>,
    since: Option<Instant>,
}

/// Quanto dura, almeno, il lavoro sullo schermo: finirebbe prima di vederlo.
const WORK: f32 = 1.1;

impl Face {
    fn new(cc: &eframe::CreationContext<'_>, task: Task, stage: Arc<Mutex<Stage>>) -> Self {
        duck::install(&cc.egui_ctx);
        cc.egui_ctx.set_theme(egui::ThemePreference::System);
        let load = |name: &str, b: &[u8]| {
            let i = eframe::icon_data::from_png_bytes(b).expect("papera nell'eseguibile");
            let i = egui::ColorImage::from_rgba_unmultiplied([i.width as usize, i.height as usize], &i.rgba);
            cc.egui_ctx.load_texture(name, i, egui::TextureOptions { mipmap_mode: Some(egui::TextureFilter::Linear), ..egui::TextureOptions::LINEAR })
        };
        let had = installed().filter(|_| target().exists());
        Face {
            task,
            stage,
            logo: [load("nera", include_bytes!("../assets/duck-black.png")), load("bianca", include_bytes!("../assets/duck-white.png"))],
            desk: had.is_none() || desk_link().exists(),
            had,
            since: None,
        }
    }

    fn start(&mut self, ctx: &egui::Context) {
        self.since = Some(Instant::now());
        *self.stage.lock().unwrap_or_else(|e| e.into_inner()) = Stage::Working;
        let (task, desk, stage, ctx) = (self.task, self.desk, self.stage.clone(), ctx.clone());
        std::thread::spawn(move || {
            let r = match task {
                Task::Install => install(desk),
                Task::Remove => remove(),
            };
            std::thread::sleep(std::time::Duration::from_secs_f32(WORK));
            *stage.lock().unwrap_or_else(|e| e.into_inner()) = match r {
                Ok(()) => Stage::Done,
                Err(e) => Stage::Failed(e),
            };
            ctx.request_repaint();
        });
    }

    fn say(&self, stage: &Stage) -> (String, String) {
        let data = crate::store::dir().display().to_string();
        match (self.task, stage) {
            (_, Stage::Failed(e)) => (tr("Non è riuscito").into(), e.clone()),
            (Task::Install, Stage::Done) => (tr("DuckTerm è pronto").into(), tr("Lo trovi nel menu Start. Da qui in poi si aggiorna da solo.").into()),
            (Task::Install, Stage::Working) => (tr("Installo…").into(), String::new()),
            (Task::Install, Stage::Ask) => {
                let newer = |v: &String| Version::parse(v) > Version::parse(VERSION);
                match &self.had {
                    Some(v) if newer(v) => (tf!("È già installata la {}, più nuova", v), tr("Se continui torni a una versione precedente, che potrebbe non aprire la tua cassaforte.").into()),
                    Some(v) if v == VERSION => (tf!("La {} è già installata", v), tr("Puoi reinstallarla: le connessioni restano come sono.").into()),
                    Some(v) => (tf!("Dalla {} alla {}", v, VERSION), tr("Le connessioni e le impostazioni restano come sono.").into()),
                    None => (tr("Pronto da installare").into(), tr("Solo per il tuo utente, senza password di amministratore.").into()),
                }
            }
            (Task::Remove, Stage::Done) => (tr("DuckTerm è stato rimosso").into(), tf!("Le connessioni e la cassaforte sono ancora in {}", data)),
            (Task::Remove, Stage::Working) => (tr("Rimuovo…").into(), String::new()),
            (Task::Remove, Stage::Ask) => (tr("Vuoi rimuovere DuckTerm?").into(), tf!("Le connessioni e la cassaforte restano in {}: se lo reinstalli le ritrovi.", data)),
        }
    }
}

/// Lo stagno su cui galleggia la papera: l'acqua si colora man mano che il lavoro avanza.
fn pond(ui: &Ui, p: &Palette, r: Rect, t: f32, done: f32) {
    let y = |x: f32| r.center().y + ((x - r.left()) * 0.055 + t * 2.2).sin() * 2.6;
    let edge = r.left() + r.width() * done;
    for (from, to, c, w) in [(edge, r.right(), p.border, 1.5_f32), (r.left(), edge, p.accent, 2.5)] {
        if to - from > 1.0 {
            let n = ((to - from) / 4.0).ceil().max(1.0);
            let line = (0..=n as usize).map(|i| from + (to - from) * i as f32 / n).map(|x| pos2(x, y(x))).collect();
            ui.painter().line(line, Stroke::new(w, c));
        }
    }
}

impl eframe::App for Face {
    fn ui(&mut self, ui: &mut Ui, _: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        let p = duck::palette(ui.visuals().dark_mode);
        let stage = self.stage.lock().unwrap_or_else(|e| e.into_inner()).clone();
        let all = ui.max_rect();
        ui.painter().rect_filled(all, 0.0, p.solid);
        ui.painter().rect_stroke(all, 0.0, Stroke::new(1.0_f32, p.border), egui::StrokeKind::Inside);
        // Si sposta da qualunque punto vuoto.
        if ui.interact(all, Id::unique("sposta"), Sense::drag()).drag_started() {
            ctx.send_viewport_cmd(ViewportCommand::StartDrag);
        }
        let busy = stage == Stage::Working;
        let mut close = !busy && ui.input(|i| i.key_pressed(Key::Escape));
        if !busy {
            let x = Rect::from_center_size(pos2(all.right() - 22.0, all.top() + 20.0), vec2(28.0, 28.0));
            let r = ui.interact(x, Id::unique("chiudi"), Sense::click()).on_hover_cursor(egui::CursorIcon::PointingHand);
            r.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, tr("Chiudi")));
            if r.hovered() {
                ui.painter().rect_filled(x, duck::CONTROL, p.bg_hover);
            }
            crate::app::cross(ui, x.center(), 4.0, p.label_2);
            close |= r.clicked();
        }
        let t = ui.input(|i| i.time) as f32;
        ctx.request_repaint();
        let k = match (&stage, self.since) {
            (Stage::Done, _) => 1.0,
            (Stage::Working, Some(s)) => motion::out(s.elapsed().as_secs_f32() / WORK),
            _ => 0.0,
        };
        // La papera se ne va quando si rimuove; altrimenti galleggia.
        let gone = if self.task == Task::Remove { k } else { 0.0 };
        let size = 124.0;
        let duck = Rect::from_center_size(pos2(all.center().x + gone * 60.0, all.top() + 100.0 + (t * 1.7).sin() * 2.5), vec2(size, size));
        egui::Image::new(&self.logo[usize::from(ui.visuals().dark_mode)]).tint(Color32::WHITE.gamma_multiply(1.0 - gone)).paint_at(ui, duck);
        pond(ui, &p, Rect::from_min_max(pos2(all.left() + 60.0, all.top() + 150.0), pos2(all.right() - 60.0, all.top() + 170.0)), t, k);

        let body = Rect::from_min_max(pos2(all.left() + 40.0, all.top() + 180.0), all.max - vec2(40.0, 24.0));
        ui.scope_builder(egui::UiBuilder::new().max_rect(body), |ui| {
            ui.vertical_centered(|ui| {
                duck::wordmark(ui, &p, duck::BODY);
                ui.label(RichText::new(tf!("Versione {}", VERSION)).size(duck::NOTE).color(p.label_3));
                ui.add_space(10.0);
                let (head, text) = self.say(&stage);
                let bad = matches!(stage, Stage::Failed(_));
                ui.label(RichText::new(head).size(duck::BODY).color(if bad { p.red } else { p.label }));
                ui.label(RichText::new(text).size(duck::BODY).color(p.label_2));
                if stage == Stage::Ask && self.task == Task::Install {
                    ui.add_space(12.0);
                    Frame::new().fill(p.bg_field_alt).stroke(Stroke::new(1.0_f32, p.separator)).corner_radius(duck::PANEL).inner_margin(Margin::symmetric(14, 9)).show(ui, |ui| {
                        ui.horizontal(|ui| {
                            let name = tr("Collegamento sul desktop");
                            ui.label(RichText::new(name).size(duck::NOTE));
                            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                if duck::switch(ui, &p, self.desk, 18.0, name).clicked() {
                                    self.desk = !self.desk;
                                }
                            });
                        });
                    });
                }
            });
        });
        // I tasti stanno sempre alla stessa altezza.
        let foot = Rect::from_min_max(pos2(all.left(), all.bottom() - 58.0), pos2(all.right(), all.bottom() - 24.0));
        let mut go = false;
        let first = match (&stage, self.task) {
            (Stage::Working, _) => return,
            (Stage::Ask, Task::Install) => match self.had.as_deref() {
                Some(VERSION) => tr("Reinstalla"),
                Some(v) if Version::parse(v) < Version::parse(VERSION) => tr("Aggiorna"),
                _ => tr("Installa"),
            },
            (Stage::Ask, Task::Remove) => tr("Rimuovi"),
            (Stage::Done, Task::Install) => tr("Apri DuckTerm"),
            (Stage::Done, Task::Remove) => tr("Chiudi"),
            (Stage::Failed(_), _) => tr("Riprova"),
        };
        let row = Id::unique("larghezza dei tasti");
        let wide = ctx.data(|d| d.get_temp::<f32>(row)).unwrap_or(120.0);
        ui.scope_builder(egui::UiBuilder::new().max_rect(Rect::from_center_size(foot.center(), vec2(wide, foot.height()))).layout(egui::Layout::left_to_right(egui::Align::Center)), |ui| {
            if (self.task, &stage) == (Task::Remove, &Stage::Ask) {
                close |= duck::soft(ui, tr("Annulla")).clicked();
                go = duck::danger(ui, &p, first).clicked();
            } else {
                go = duck::primary(ui, &p, first).clicked() || ui.input(|i| i.key_pressed(Key::Enter));
            }
            ctx.data_mut(|d| d.insert_temp(row, ui.min_rect().width()));
        });
        if go {
            match (stage, self.task) {
                (Stage::Done, Task::Install) => {
                    let _ = std::process::Command::new(target()).current_dir(var("USERPROFILE")).spawn();
                    close = true;
                }
                (Stage::Done, Task::Remove) => close = true,
                _ => self.start(&ctx),
            }
        }
        if close {
            ctx.send_viewport_cmd(ViewportCommand::Close);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_name_makes_the_installer() {
        let t = |a: &[&str], s| task(&a.iter().map(|x| x.to_string()).collect::<Vec<_>>(), s);
        assert_eq!(t(&[], "DuckTerm-Setup"), Some((Task::Install, false)));
        assert_eq!(t(&["/S"], "DuckTerm-Setup-arm64 (1)"), Some((Task::Install, true)));
        assert_eq!(t(&["--uninstall"], "DuckTerm"), Some((Task::Remove, false)));
        assert_eq!(t(&["--uninstall", "/S"], "DuckTerm"), Some((Task::Remove, true)));
        for a in [&[][..], &["root@srv"], &["/S"], &["--uninstall", "x"]] {
            assert_eq!(t(a, "DuckTerm"), None);
        }
        assert_eq!(t(&["-V"], "DuckTerm-Setup"), None);
    }
}
