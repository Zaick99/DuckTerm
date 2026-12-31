//! Esportare e importare tutta la configurazione, in un file che si apre con la password.

use super::pics::{self, Art};
use std::path::{Path, PathBuf};
use std::sync::mpsc::{Receiver, TryRecvError, channel};

use eframe::egui::{Context, Key, RichText, Ui};
use zeroize::Zeroizing;

use super::{App, Safe};
use crate::bundle;
use crate::duck::{self, Palette};
use crate::lang::tr;
use crate::vault::{self, Vault};
use crate::{store, tf};

#[cfg(any(test, target_os = "android"))]
mod document;

#[cfg(target_os = "android")]
const MAX_DOCUMENT: u64 = 64 * 1024 * 1024;

#[cfg(target_os = "android")]
type Destination = ();
#[cfg(not(target_os = "android"))]
type Destination = PathBuf;

/// Un lavoro che la finestra non aspetta ferma: la password si allunga apposta lentamente.
type Job<T> = Option<Receiver<Result<T, String>>>;

pub struct Export {
    shared: bool,
    pw: String,
    focus: bool,
    preparing: Job<bundle::Prepared>,
    ready: Option<bundle::Prepared>,
    job: Job<Option<Destination>>,
    error: Option<String>,
}

pub struct Import {
    preview: Option<(bundle::Open, [bundle::Count; 2], Vec<(String, String)>)>,
    path: String,
    #[cfg(target_os = "android")]
    picker: Job<Option<Vec<u8>>>,
    #[cfg(target_os = "android")]
    external: Option<std::sync::Arc<Vec<u8>>>,
    pw: String,
    over: bool,
    prefs: bool,
    trust: bool,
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
#[cfg(any(test, not(target_os = "android")))]
fn free(dir: &Path) -> PathBuf {
    let nth = |n: u32| {
        dir.join(if n == 1 {
            format!("DuckTerm.{}", bundle::EXT)
        } else {
            format!("DuckTerm {n}.{}", bundle::EXT)
        })
    };
    (1..).map(nth).find(|p| !p.exists()).unwrap_or_else(|| nth(1))
}

pub fn is_ours(p: &Path) -> bool {
    p.extension().is_some_and(|e| e.eq_ignore_ascii_case(bundle::EXT))
}

impl Export {
    pub fn new() -> Self {
        Self {
            shared: false,
            pw: String::new(),
            focus: true,
            preparing: None,
            ready: None,
            job: None,
            error: None,
        }
    }
}

impl Import {
    /// Senza un file detto, propone l'ultimo esportato che si trova.
    pub fn new(path: Option<PathBuf>) -> Self {
        #[cfg(not(target_os = "android"))]
        let path = path.or_else(|| {
            let all = std::fs::read_dir(crate::files::downloads())
                .ok()?
                .flatten()
                .map(|e| e.path())
                .filter(|p| is_ours(p));
            all.max_by_key(|p| p.metadata().and_then(|m| m.modified()).ok())
        });
        let path = path.map(|p| p.display().to_string()).unwrap_or_default();
        Self {
            #[cfg(target_os = "android")]
            picker: None,
            #[cfg(target_os = "android")]
            external: None,
            preview: None,
            path,
            pw: String::new(),
            over: false,
            prefs: true,
            trust: false,
            focus: !cfg!(target_os = "android"),
            job: None,
            error: None,
        }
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
        pics::hero(ui, p, Art::Export, tr("Esporta la configurazione"), tr("Un file cifrato, da portare su un altro computer."));
        ui.add_enabled_ui(d.ready.is_none() && d.preparing.is_none() && d.job.is_none(), |ui| {
            if duck::check(ui, p, &mut d.shared, tr("Squadra: solo profili SSH senza credenziali")) {
                d.pw.clear();
                d.error = None;
                d.focus = true;
            }
        });
        if d.shared {
            ui.label(tr(
                "Controlla alias, host, gruppi, icone, tag, ambienti e percorsi. Usa una nuova password da condividere, non quella della cassaforte.",
            ));
        } else {
            ui.label(tr("Connessioni, gruppi, password, chiavi private, chiavi degli agenti e preferenze in un file cifrato. Per aprirlo servirà la password che questa cassaforte ha adesso: se la perdi non c'è recupero."));
        }
        if !matches!(self.safe, Safe::Open(_)) {
            return false;
        }
        if let Some(result) = done(&mut d.preparing) {
            match result {
                Ok(plan) => d.ready = Some(plan),
                Err(e) => {
                    d.error = Some(e);
                    d.focus = true;
                }
            }
        }
        let mut enter = false;
        if let Some((_, inventory)) = &d.ready {
            use bundle::KeyState::*;
            if !d.shared {
                ui.label(tf!("Chiavi dei profili e dei gruppi: {}", inventory.len()));
            }
            eframe::egui::ScrollArea::vertical().max_height(160.0).show(ui, |ui| {
                for (name, state) in inventory {
                    let label = match state {
                        LocalIdentity => tr("Identità locale"),
                        Inline => tr("Chiave incorporata"),
                        Attached => tr("File allegato"),
                        Missing => tr("File assente: solo riferimento"),
                        External => tr("File illeggibile: solo riferimento"),
                        Excluded => tr("File escluso (vuoto, non regolare o ≥ 64 KiB): solo riferimento"),
                    };
                    let text = RichText::new(format!("{name}: {label}"));
                    ui.label(if matches!(state, Inline | Attached | LocalIdentity) {
                        text
                    } else {
                        text.color(p.red)
                    });
                }
            });
        } else if d.preparing.is_none() && d.job.is_none() {
            duck::caption(
                ui,
                p,
                if d.shared {
                    tr("Password del pacchetto")
                } else {
                    tr("Password della cassaforte")
                },
            );
            ui.add_space(-6.0);
            enter = password(ui, &mut d.pw, &mut d.focus);
        }
        if let Some(e) = &d.error {
            ui.label(RichText::new(e).color(p.red));
        }
        match done(&mut d.job) {
            Some(Ok(None)) => d.focus = true,
            #[cfg(target_os = "android")]
            Some(Ok(Some(()))) => {
                self.tell(
                    Art::Done, tr("Configurazione esportata"),
                    tr("File riletto e verificato. Prima di rimuovere l’app, prova l’importazione su un altro profilo o dispositivo."),
                );
                return false;
            }
            #[cfg(not(target_os = "android"))]
            Some(Ok(Some(at))) => {
                if !cfg!(handheld)
                    && let Some(d) = at.parent()
                {
                    crate::opened::launch(d);
                }
                self.tell(
                    Art::Done, tr("Configurazione esportata"),
                    tf!("Il file è {}.\n\nSu un altro computer: Impostazioni, Cassaforte, Importa.", at.display()),
                );
                return false;
            }
            Some(Err(e)) => {
                d.error = Some(e);
                d.focus = true;
                ui.ctx().request_repaint();
            }
            None => {}
        }
        let mut keep = true;
        duck::answers(ui, |ui| {
            if d.job.is_some() || d.preparing.is_some() {
                ui.spinner();
            } else if d.ready.is_none() {
                if (duck::primary(ui, p, tr("Continua")).clicked() || enter) && !d.pw.is_empty() {
                    let Safe::Open(v) = &self.safe else { return };
                    let (data, set, pw) = (v.data.clone(), self.set.clone(), Zeroizing::new(std::mem::take(&mut d.pw)));
                    d.error = None;
                    let shared = d.shared;
                    d.preparing = start(ui.ctx(), move || {
                        if shared {
                            match Vault::check(store::dir(), &pw) {
                                Err(vault::Error::WrongPassword) => {}
                                Err(e) => return Err(e.to_string()),
                                Ok(()) => {
                                    return Err(tr("Scegli una password diversa da quella della cassaforte").into());
                                }
                            }
                            return bundle::prepare_shared(&data, &pw).map_err(|e| e.to_string());
                        }
                        Vault::check(store::dir(), &pw).map_err(|e| e.to_string())?;
                        bundle::prepare(&data, &set, &pw).map_err(|e| e.to_string())
                    });
                }
            } else if duck::primary(ui, p, tr("Esporta")).clicked()
                && let Some((raw, _)) = d.ready.take()
            {
                d.job = start(ui.ctx(), move || {
                    #[cfg(target_os = "android")]
                    {
                        if raw.len() as u64 > MAX_DOCUMENT {
                            return Err(tr("File troppo grande (massimo 64 MiB)").into());
                        }
                        let Some(doc) = crate::handset::Document::pick(true)? else {
                            return Ok(None);
                        };
                        doc.open(true)
                            .and_then(|file| document::write_verified(file, &raw, || doc.open(false)))
                            .map_err(|_| tr("Scrittura o verifica non riuscita. Non usare questa copia."))?;
                        Ok(Some(()))
                    }
                    #[cfg(not(target_os = "android"))]
                    {
                        let at = free(&crate::files::downloads());
                        vault::write_atomic(&at, &raw).map_err(|e| format!("{}: {e}", at.display()))?;
                        Ok(Some(at))
                    }
                });
            }
            if (!cfg!(target_os = "android") || d.job.is_none()) && duck::soft(ui, tr("Annulla")).clicked() {
                keep = false;
            }
        });
        keep
    }

    pub(super) fn import_dialog(&mut self, ui: &mut Ui, p: &Palette, d: &mut Import) -> bool {
        let second = d.preview.is_some();
        let note = if second { tr("Controlla cosa arriva: finché non premi Importa non cambia niente.") } else { tr("Connessioni, gruppi e preferenze da un altro computer.") };
        pics::hero(ui, p, Art::Import, tr("Importa una configurazione"), note);
        ui.vertical_centered(|ui| duck::steps(ui, p, &[tr("File e password"), tr("Controllo")], usize::from(second)));
        ui.add_space(2.0);
        if let Some((o, counts, local)) = &mut d.preview {
            let n = &counts[usize::from(d.over)];
            pics::tally(ui, p, &[(n.new, tr("Nuove")), (n.replaced, tr("Sostituite")), (n.kept, tr("Lasciate com'erano"))]);
            let room = (ui.ctx().content_rect().height() - 400.0).max(120.0);
            eframe::egui::ScrollArea::vertical().max_height(room).show(ui, |ui| {
                ui.spacing_mut().item_spacing.y = 10.0;
                if o.shared {
                    ui.label(tr("Squadra: solo profili SSH senza credenziali"));
                    duck::check(ui, p, &mut d.over, tr("Aggiungi tag e completa i campi vuoti solo a parità di host e porta"));
                } else {
                    duck::check(ui, p, &mut d.over, tr("Sostituisci le connessioni e i gruppi con lo stesso nome"));
                    if o.settings.is_some() {
                        duck::check(ui, p, &mut d.prefs, tr("Prendi anche le preferenze"));
                    }
                }
                // Chi usa le chiavi di questo computer non porta niente: non c'è nulla da leggere.
                for (name, state) in o.inventory.iter().filter(|x| x.1 != bundle::KeyState::LocalIdentity) {
                    use bundle::KeyState::*;
                    let label = match state {
                        Inline | Attached => tr("Credenziali incluse"),
                        Missing => tr("File assente: solo riferimento"),
                        LocalIdentity | External | Excluded => tr("Riferimento esterno"),
                    };
                    duck::caption(ui, p, &format!("{name}: {label}"));
                }
                if !local.is_empty() {
                    duck::warning(ui, p, tr("Questi dati agiscono su questo computer: comandi che partono aprendo una connessione, e variabili date agli agenti."));
                    pics::acts(ui, p, local, tr("Chiavi degli agenti"));
                    duck::check(ui, p, &mut o.run, tr("Importa anche questi, li ho letti"));
                }
            });
            let mut go = false;
            let mut keep = true;
            let mut back = false;
            let can = !(o.shared && matches!(self.safe, Safe::None));
            if !can {
                ui.label(tr("Crea una cassaforte personale prima di importare profili di squadra."));
            }
            ui.horizontal(|ui| {
                ui.set_min_height(duck::HEIGHT);
                back = duck::soft_with(ui, Some('\u{ea9b}'), tr("Indietro")).clicked();
                ui.with_layout(eframe::egui::Layout::right_to_left(eframe::egui::Align::Center), |ui| {
                    go = can && duck::primary(ui, p, tr("Importa")).clicked();
                    keep = !duck::soft(ui, tr("Annulla")).clicked();
                });
            });
            if back {
                d.preview = None;
                d.focus = true;
                return true;
            }
            if go
                && let Some((o, ..)) = d.preview.take()
            {
                let prefs = d.prefs.then(|| o.settings.clone()).flatten();
                match self.safe {
                    Safe::Open(_) => self.unpack(ui.ctx(), o, d.over, prefs),
                    // La password ha appena aperto il file: va bene anche per la cassaforte nuova.
                    Safe::None => {
                        self.unpacked = Some((o, d.over, prefs));
                        let pw = Zeroizing::new(std::mem::take(&mut d.pw));
                        self.work(ui.ctx(), move || Vault::create(store::dir(), &pw));
                    }
                    _ => self.tell(
                        Art::Vault, tr("Cassaforte chiusa"),
                        tr("Sblocca o crea la cassaforte prima di importare: le connessioni finiscono lì."),
                    ),
                }
                return false;
            }
            return keep;
        }
        #[cfg(not(target_os = "android"))]
        {
            let at = crate::session::expand(d.path.trim());
            let at = Path::new(&at);
            let found = is_ours(at) && at.is_file();
            let (name, place) = (at.file_name().unwrap_or_default().to_string_lossy(), at.parent().unwrap_or(at).display().to_string());
            let over = ui.ctx().input(|i| !i.raw.hovered_files.is_empty());
            let zone = pics::landing(ui, p, found.then_some((&*name, &*place)), tr("Trascina qui il file .duckterm"), over);
            duck::caption(ui, p, tr("Oppure scrivi il percorso"));
            ui.add_space(-6.0);
            let field = ui.add_enabled(d.job.is_none(), duck::field(&mut d.path).desired_width(f32::INFINITY));
            if zone.clicked() {
                field.request_focus();
            }
        }
        #[cfg(target_os = "android")]
        {
            if let Some(result) = done(&mut d.picker) {
                match result {
                    Ok(Some(raw)) => {
                        d.external = Some(std::sync::Arc::new(raw));
                        d.focus = true;
                    }
                    Ok(None) => {}
                    Err(e) => d.error = Some(e),
                }
            }
            ui.horizontal(|ui| {
                ui.label(if d.external.is_some() {
                    "✓ .duckterm"
                } else if d.path.is_empty() {
                    ".duckterm"
                } else {
                    &d.path
                });
                if d.picker.is_some() {
                    ui.spinner();
                } else if d.job.is_none() && ui.button(tr("Scegli…")).clicked() {
                    d.error = None;
                    d.external = None;
                    d.path.clear();
                    d.picker = start(ui.ctx(), || {
                        let Some(doc) = crate::handset::Document::pick(false)? else {
                            return Ok(None);
                        };
                        document::read_limited(doc.open(false).map_err(|e| e.to_string())?, MAX_DOCUMENT)
                            .map(Some)
                            .map_err(|_| tr("File illeggibile, vuoto o più grande di 64 MiB").into())
                    });
                }
            });
        }
        duck::caption(ui, p, tr("Password del pacchetto"));
        ui.add_space(-6.0);
        let enter = ui.add_enabled_ui(d.job.is_none(), |ui| password(ui, &mut d.pw, &mut d.focus)).inner;
        let ready = !d.path.trim().is_empty();
        #[cfg(target_os = "android")]
        let ready = ready || d.external.is_some();
        ui.add_enabled_ui(d.job.is_none(), |ui| {
            duck::check(ui, p, &mut d.trust, tr("Accetta le impronte SSH sconosciute solo se ti fidi della fonte"));
        });
        if matches!(self.safe, Safe::None) {
            duck::caption(ui, p, tr("Qui non c'è ancora una cassaforte: nascerà con questa stessa password."));
        }
        if let Some(e) = &d.error {
            ui.label(RichText::new(e).color(p.red));
        }
        match done(&mut d.job) {
            Some(Ok(o)) => {
                let empty = vault::Contents::default();
                let mine = match &self.safe {
                    Safe::Open(v) => &v.data,
                    _ => &empty,
                };
                let counts = [o.trial(mine, false), o.trial(mine, true)];
                let local = o.local(mine);
                d.preview = Some((o, counts, local));
                ui.ctx().request_repaint();
                return true;
            }
            Some(Err(e)) => {
                d.error = Some(e);
                d.focus = true;
                ui.ctx().request_repaint();
            }
            None => {}
        }
        let mut keep = true;
        duck::answers(ui, |ui| {
            if d.job.is_some() {
                ui.spinner();
            } else if (ui.add_enabled_ui(ready, |ui| duck::primary(ui, p, tr("Prova importazione"))).inner.clicked() || enter) && !d.pw.is_empty() && ready {
                #[cfg(target_os = "android")]
                let external = d.external.clone();
                let (path, pw) = (crate::session::expand(d.path.trim()), Zeroizing::new(d.pw.clone()));
                d.error = None;
                let trust = std::mem::take(&mut d.trust);
                d.job = start(ui.ctx(), move || {
                    #[cfg(target_os = "android")]
                    let raw = match external {
                        Some(bytes) => bytes,
                        None => std::sync::Arc::new(bundle::load(&path)?),
                    };
                    #[cfg(not(target_os = "android"))]
                    let raw = bundle::load(&path)?;
                    bundle::read_with_consent(&raw, &pw, trust).map_err(|e| match e {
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
        let Safe::Open(v) = &mut self.safe else {
            return;
        };
        let (n, hosts) = match o.commit(v, over) {
            Ok(result) => result,
            Err(e) => return self.info(tr("Importazione non riuscita"), e.to_string()),
        };
        let mut parts = Parts { hosts, prefs: prefs.is_some(), counts: [n.new, n.replaced, n.kept], done: vec![], left: vec![] };
        if let Some(s) = prefs {
            // La shell scelta là può non esserci qui.
            self.set = crate::model::Settings {
                shell: self.set.shell.clone(),
                // Importare non toglie mai la riservatezza e le conferme scelte qui.
                private_new: self.set.private_new || s.private_new,
                stay: self.set.stay,
                lock_after: self.set.lock_after,
                warn_multiline_paste: self.set.warn_multiline_paste || s.warn_multiline_paste,
                warn_risky: self.set.warn_risky || s.warn_risky,
                warn_risky_agents: self.set.warn_risky_agents || s.warn_risky_agents,
                safe_mode: self.set.safe_mode || s.safe_mode,
                ..s
            };
            crate::lang::set(&self.set.language);
            duck::set_glass(self.set.transparency);
            self.logo = Self::logos(ctx, self.set.accent);
            self.apply_theme(ctx);
        }
        parts.go(store::import_hosts, || store::save_settings(&self.set));
        self.dialog = Some(super::Dialog::Imported(parts));
    }
}

/// Ciò che si importa dopo la cassaforte: ogni parte può non riuscire per conto suo, e si riprova da sola.
pub(super) struct Parts {
    hosts: Vec<(String, u16, String)>,
    prefs: bool,
    counts: [usize; 3],
    done: Vec<&'static str>,
    left: Vec<(&'static str, String)>,
}

impl Parts {
    fn go(&mut self, hosts: impl FnOnce(&[(String, u16, String)]) -> std::io::Result<()>, prefs: impl FnOnce() -> std::io::Result<()>) {
        self.left.clear();
        let mut note = |name, r: std::io::Result<()>| match r {
            Ok(()) => {
                self.done.push(name);
                true
            }
            Err(e) => {
                self.left.push((name, e.to_string()));
                false
            }
        };
        if !self.hosts.is_empty() && note(tr("Impronte SSH"), hosts(&self.hosts)) {
            self.hosts.clear();
        }
        if self.prefs && note(tr("Preferenze"), prefs()) {
            self.prefs = false;
        }
    }

    /// Il riepilogo. Falso quando si chiude.
    pub(super) fn show(&mut self, ui: &mut Ui, p: &Palette, set: &crate::model::Settings) -> bool {
        let part = !self.left.is_empty();
        let title = if part { tr("Importata solo in parte") } else { tr("Configurazione importata") };
        pics::hero(ui, p, if part { Art::Warn } else { Art::Done }, title, "");
        let [new, replaced, kept] = self.counts;
        pics::tally(ui, p, &[(new, tr("Nuove")), (replaced, tr("Sostituite")), (kept, tr("Lasciate com'erano"))]);
        if part || !self.done.is_empty() {
            for name in [tr("Connessioni")].iter().chain(&self.done) {
                ui.label(RichText::new(format!("✔ {name}")).color(p.green));
            }
        }
        for (name, e) in &self.left {
            ui.label(RichText::new(format!("✖ {name}: {e}")).color(p.red));
        }
        if self.prefs && part {
            duck::caption(ui, p, tr("Le preferenze valgono adesso, ma riaprendo DuckTerm tornerebbero quelle di prima."));
        }
        let mut keep = true;
        duck::answers(ui, |ui| {
            if part && duck::primary(ui, p, tr("Riprova ciò che manca")).clicked() {
                self.go(store::import_hosts, || store::save_settings(set));
            }
            let close = if part { duck::soft(ui, tr("Chiudi")) } else { duck::primary(ui, p, tr("Va bene")) };
            if close.clicked() || !part && ui.input(|i| i.key_pressed(Key::Enter)) {
                keep = false;
            }
        });
        keep
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_part_that_fails_is_told_and_retried_alone() {
        let bad = || Err(std::io::Error::other("disco pieno"));
        let mut p = Parts { hosts: vec![("web".into(), 22, "SHA256:x".into())], prefs: true, counts: [1, 0, 0], done: vec![], left: vec![] };
        p.go(|_| Ok(()), bad);
        assert_eq!((p.done.len(), p.left.len(), p.hosts.len(), p.prefs), (1, 1, 0, true));
        assert!(p.left[0].1.contains("disco pieno"));
        p.go(|_| panic!("già fatta"), || Ok(()));
        assert!(p.left.is_empty() && !p.prefs && p.done.len() == 2);
        let mut p = Parts { hosts: vec![("web".into(), 22, "SHA256:x".into())], prefs: false, counts: [1, 0, 0], done: vec![], left: vec![] };
        p.go(|_| bad(), || panic!("non chieste"));
        assert_eq!((p.done.len(), p.left.len(), p.hosts.len()), (0, 1, 1));
    }

    #[test]
    fn impronte_solo_con_consenso() {
        let d = Import::new(Some("file.duckterm".into()));
        assert!(!d.trust);
    }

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
