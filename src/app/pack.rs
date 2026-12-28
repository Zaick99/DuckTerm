//! Esportare e importare tutta la configurazione, in un file che si apre con la password.

use std::path::{Path, PathBuf};
use std::sync::mpsc::{Receiver, TryRecvError, channel};

use eframe::egui::{Context, Key, RichText, Ui};
use zeroize::Zeroizing;

use super::{App, Safe};
use crate::bundle::{self, Count};
use crate::duck::{self, Palette};
use crate::lang::tr;
use crate::vault::{self, Vault};
use crate::{store, tf};

/// Un lavoro che la finestra non aspetta ferma: la password si allunga apposta lentamente.
type Job<T> = Option<Receiver<Result<T, String>>>;

pub struct Export {
    pw: String,
    focus: bool,
    job: Job<PathBuf>,
    error: Option<String>,
}

pub struct Import {
    path: String,
    pw: String,
    over: bool,
    prefs: bool,
    focus: bool,
    job: Job<bundle::Open>,
    error: Option<String>,
}

fn start<T: Send + 'static>(ctx: &Context, f: impl FnOnce() -> Result<T, String> + Send + 'static) -> Job<T> {
    let (tx, rx) = channel();
    let ctx = ctx.clone();
    std::thread::spawn(move || {
        let _ = tx.send(f());
        ctx.request_repaint();
    });
    Some(rx)
}

fn done<T>(job: &mut Job<T>) -> Option<Result<T, String>> {
    let r = match job.as_ref()?.try_recv() {
        Err(TryRecvError::Empty) => return None,
        Err(TryRecvError::Disconnected) => Err(tr("Non riuscito").to_string()),
        Ok(r) => r,
    };
    *job = None;
    Some(r)
}

/// Un nome libero nella cartella degli scaricati: un'esportazione non ne copre un'altra.
fn free(dir: &Path) -> PathBuf {
    let nth = |n: u32| dir.join(if n == 1 { format!("DuckTerm.{}", bundle::EXT) } else { format!("DuckTerm {n}.{}", bundle::EXT) });
    (1..).map(nth).find(|p| !p.exists()).unwrap_or_else(|| nth(1))
}

pub fn is_ours(p: &Path) -> bool {
    p.extension().is_some_and(|e| e.eq_ignore_ascii_case(bundle::EXT))
}

impl Export {
    pub fn new() -> Self {
        Self { pw: String::new(), focus: true, job: None, error: None }
    }
}

impl Import {
    /// Senza un file detto, propone l'ultimo esportato che si trova.
    pub fn new(path: Option<PathBuf>) -> Self {
        let last = || {
            let all = std::fs::read_dir(crate::files::downloads()).ok()?.flatten().map(|e| e.path()).filter(|p| is_ours(p));
            all.max_by_key(|p| p.metadata().and_then(|m| m.modified()).ok())
        };
        let path = path.or_else(last).map(|p| p.display().to_string()).unwrap_or_default();
        Self { path, pw: String::new(), over: false, prefs: true, focus: true, job: None, error: None }
    }
}

/// Il campo della password; vero se si è premuto Invio.
fn password(ui: &mut Ui, pw: &mut String, focus: &mut bool) -> bool {
    let r = duck::secret(ui, duck::field(pw).desired_width(f32::INFINITY));
    if std::mem::take(focus) {
        r.request_focus();
    }
    r.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter))
}

impl App {
    /// Falso quando il dialogo ha finito.
    pub(super) fn export_dialog(&mut self, ui: &mut Ui, p: &Palette, d: &mut Export) -> bool {
        ui.heading(tr("Esporta la configurazione"));
        ui.label(tr("Connessioni, gruppi, password, chiavi private, chiavi degli agenti e preferenze in un file cifrato. Per aprirlo servirà la password che questa cassaforte ha adesso: se la perdi non c'è recupero."));
        duck::caption(ui, p, tr("Password della cassaforte"));
        ui.add_space(-6.0);
        let enter = password(ui, &mut d.pw, &mut d.focus);
        if let Some(e) = &d.error {
            ui.label(RichText::new(e).color(p.red));
        }
        match done(&mut d.job) {
            Some(Ok(at)) => {
                if !cfg!(handheld)
                    && let Some(d) = at.parent()
                {
                    crate::opened::launch(d);
                }
                self.info(tr("Configurazione esportata"), tf!("Il file è {}.\n\nSu un altro computer: Impostazioni, Cassaforte, Importa.", at.display()));
                return false;
            }
            Some(Err(e)) => {
                d.error = Some(e);
                d.focus = true;
            }
            None => {}
        }
        let mut keep = true;
        ui.horizontal(|ui| {
            if d.job.is_some() {
                ui.spinner();
            } else if (duck::primary(ui, p, tr("Esporta")).clicked() || enter) && !d.pw.is_empty() {
                let Safe::Open(v) = &self.safe else {
                    keep = false;
                    return;
                };
                let (data, set, pw) = (v.data.clone(), self.set.clone(), Zeroizing::new(std::mem::take(&mut d.pw)));
                d.error = None;
                d.job = start(ui.ctx(), move || {
                    Vault::check(store::dir(), &pw).map_err(|e| e.to_string())?;
                    let raw = bundle::write(&data, &set, &pw).map_err(|e| e.to_string())?;
                    let at = free(&crate::files::downloads());
                    vault::write_atomic(&at, &raw).map_err(|e| format!("{}: {e}", at.display()))?;
                    Ok(at)
                });
            }
            if duck::soft(ui, tr("Annulla")).clicked() {
                keep = false;
            }
        });
        keep
    }

    pub(super) fn import_dialog(&mut self, ui: &mut Ui, p: &Palette, d: &mut Import) -> bool {
        ui.heading(tr("Importa una configurazione"));
        duck::caption(ui, p, tr("Il file .duckterm: scrivi il percorso, o trascinalo sulla finestra"));
        ui.add_space(-6.0);
        ui.add(duck::field(&mut d.path).desired_width(f32::INFINITY));
        duck::caption(ui, p, tr("Password della cassaforte da cui viene"));
        ui.add_space(-6.0);
        let enter = password(ui, &mut d.pw, &mut d.focus);
        ui.checkbox(&mut d.over, tr("Sostituisci le connessioni e i gruppi con lo stesso nome"));
        ui.checkbox(&mut d.prefs, tr("Prendi anche le preferenze"));
        if matches!(self.safe, Safe::None) {
            duck::caption(ui, p, tr("Qui non c'è ancora una cassaforte: nascerà con questa stessa password."));
        }
        if let Some(e) = &d.error {
            ui.label(RichText::new(e).color(p.red));
        }
        match done(&mut d.job) {
            Some(Ok(o)) => {
                let prefs = d.prefs.then(|| o.settings.clone()).flatten();
                match self.safe {
                    Safe::Open(_) => self.unpack(ui.ctx(), o, d.over, prefs),
                    // La password ha appena aperto il file: va bene anche per la cassaforte nuova.
                    Safe::None => {
                        self.unpacked = Some((o, d.over, prefs));
                        let pw = Zeroizing::new(std::mem::take(&mut d.pw));
                        self.work(ui.ctx(), move || Vault::create(store::dir(), &pw));
                    }
                    _ => self.info(tr("Cassaforte chiusa"), tr("Sblocca o crea la cassaforte prima di importare: le connessioni finiscono lì.")),
                }
                return false;
            }
            Some(Err(e)) => {
                d.error = Some(e);
                d.focus = true;
            }
            None => {}
        }
        let mut keep = true;
        ui.horizontal(|ui| {
            if d.job.is_some() {
                ui.spinner();
            } else if (duck::primary(ui, p, tr("Importa")).clicked() || enter) && !d.pw.is_empty() && !d.path.trim().is_empty() {
                let (path, pw) = (crate::session::expand(d.path.trim()), Zeroizing::new(d.pw.clone()));
                d.error = None;
                d.job = start(ui.ctx(), move || {
                    let raw = bundle::load(&path)?;
                    bundle::read(&raw, &pw).map_err(|e| match e {
                        vault::Error::WrongPassword => tr("Password errata, oppure il file è stato alterato").into(),
                        vault::Error::Damaged(_) => tr("Non è una configurazione di DuckTerm").into(),
                        e => e.to_string(),
                    })
                });
            }
            if duck::soft(ui, tr("Annulla")).clicked() {
                keep = false;
            }
        });
        keep
    }

    /// Mette nella cassaforte aperta ciò che è arrivato.
    pub(super) fn unpack(&mut self, ctx: &Context, o: bundle::Open, over: bool, prefs: Option<crate::model::Settings>) {
        let Safe::Open(v) = &mut self.safe else { return };
        let before = v.data.clone();
        o.trust();
        let n: Count = o.into(&mut v.data, over);
        if let Err(e) = v.save() {
            v.data = before;
            return self.info(tr("Importazione non riuscita"), e.to_string());
        }
        if let Some(s) = prefs {
            // La shell scelta là può non esserci qui.
            self.set = crate::model::Settings { shell: self.set.shell.clone(), ..s };
            crate::lang::set(&self.set.language);
            duck::set_glass(self.set.transparency);
            self.apply_theme(ctx);
            self.save_settings();
        }
        self.info(tr("Configurazione importata"), tf!("Connessioni nuove: {}\nSostituite: {}\nLasciate com'erano: {}", n.new, n.replaced, n.kept));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_export_never_covers_another() {
        let d = std::env::temp_dir().join(format!("duckterm-export-{}", std::process::id()));
        std::fs::create_dir_all(&d).unwrap();
        let a = free(&d);
        std::fs::write(&a, "x").unwrap();
        assert!(a.ends_with("DuckTerm.duckterm") && free(&d).ends_with("DuckTerm 2.duckterm"));
        assert!(is_ours(&a) && !is_ours(Path::new("/x/a.txt")));
    }
}
