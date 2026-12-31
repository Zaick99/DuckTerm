//! Riaprendo DuckTerm: le schede di prima, ricollegate, col testo delle loro console.

use std::collections::HashMap;
use std::time::{Duration, Instant};

use eframe::egui::Context;

use super::{App, Page, Safe, Tab, Win};
use crate::keep::{self, Keeper, Old, OldWin, Past, Saved, What};
use crate::lang::tr;
use crate::tf;
use crate::layout::Node;
use crate::model::{Kind, Profile};
use crate::vault::Vault;

#[cfg(test)]
mod common_shell_tests {
    use super::*;
    use crate::app::tests::{empty_app, tab};

    #[test]
    fn restore_checks_actual_tabs_before_restoring_shell_and_focus() {
        let ctx = Context::default();
        for connections in [1, 2] {
            let mut original = empty_app(&ctx);
            original.group_tab("lab"); // Vecchio salvataggio: la shell precede i membri.
            let mut agent = tab(2, "lab", Kind::Local, "");
            if let Page::Term(t) = &mut agent.page { t.s.profile.command = "agent:codex".into(); }
            original.push(agent.page);
            for i in 0..connections { original.push(tab(i + 3, "lab", Kind::Ssh, "one").page); }
            original.grid(eframe::egui::vec2(1000.0, 800.0), "lab");
            let mut restored = empty_app(&ctx);
            restored.restore(&ctx, original.saved(), false);
            assert_eq!(restored.wins.len(), 1);
            let w = &restored.wins[0];
            assert_eq!(w.root.panes().len(), if connections == 2 { 4 } else { 2 });
            assert_eq!(w.focus, restored.tabs[restored.active].id);
            assert_eq!(restored.shell_id("lab").is_some(), connections == 2);
            assert_eq!(matches!(restored.tabs[restored.active].page, Page::Group(_)), connections == 2);
            assert!(restored.groups().contains("lab"));
        }
    }
}

/// Ogni quanto si scrive il testo di chi ha scritto qualcosa.
const REST: Duration = Duration::from_secs(20);

/// Lo stesso schema, con le schede di adesso; i riquadri che non ci sono più si richiudono.
fn remap(n: &Node, to: &impl Fn(u64) -> Option<u64>) -> Option<Node> {
    match n {
        Node::Pane(id) => to(*id).map(Node::Pane),
        Node::Split { stacked, kids } => {
            let mut kids: Vec<(Node, f32)> = kids.iter().filter_map(|(k, w)| Some((remap(k, to)?, *w))).collect();
            match kids.len() {
                0 => None,
                1 => Some(kids.remove(0).0),
                _ => Some(Node::Split { stacked: *stacked, kids }),
            }
        }
    }
}

/// `clear` appena dato: si aspetta che la shell pulisca, poi sparisce anche ciò che ha solo fatto
/// scorrere via. `keep`: era `clean`, e lo storico resta.
pub(super) struct Wipe {
    pub since: Instant,
    /// La riga del cursore quando lo si è dato: dopo, una shell che ha pulito sta più in alto.
    pub row: i32,
    pub keep: bool,
    pub done: bool,
}

impl super::Term {
    /// Torna fra quanto riguardare.
    fn sweep(&mut self) -> Option<Duration> {
        const ANSWER: Duration = Duration::from_millis(600);
        const END: Duration = Duration::from_millis(2500);
        let w = self.wipe.as_mut()?;
        let past = w.since.elapsed();
        let cleared = crate::view::View::cursor_row(&self.s) < w.row;
        if !w.keep && cleared {
            // Subito, e finché arriva altro: la cronologia non si deve vedere salire.
            self.v.forget_above(&self.s, !w.done);
            w.done = true;
        }
        if past >= ANSWER && !w.done {
            w.done = true;
            // Un apparato non conosce `clear`: si pulisce da qui.
            if w.keep { crate::view::View::roll(&self.s) } else { crate::view::View::wipe(&self.s) }
        }
        if past >= END || (w.keep && w.done) {
            self.wipe = None;
            return None;
        }
        Some(if w.done { END - past } else { ANSWER.saturating_sub(past).max(Duration::from_millis(10)) })
    }
}

impl App {
    fn vault(&self) -> Option<&Vault> {
        if let Safe::Open(v) = &self.safe { Some(v) } else { None }
    }

    /// Il testo che spetta a una scheda che si apre su `p`.
    pub(super) fn recall(&self, p: &Profile, id: Option<&str>) -> (Option<keep::Log>, Vec<u8>) {
        let Some(k) = self.keep.as_ref().filter(|_| self.set.recall) else { return (None, vec![]) };
        let used: Vec<&str> = self.tabs.iter().filter_map(|t| if let Page::Term(t) = &t.page { Some(t.log.as_ref()?.id.as_str()) } else { None }).collect();
        let (log, text) = k.take(p, id.filter(|i| !i.is_empty()), &used, u32::MAX, self.vault());
        (Some(log), text)
    }

    fn saved(&self) -> Saved {
        let mut s = Saved::default();
        for t in &self.tabs {
            if !t.restorable() || matches!(&t.page, Page::Group(g) if Self::private_group(&self.tabs, &g.name)) {
                continue;
            }
            let page = match &t.page {
                Page::Start => continue,
                Page::Group(g) => What::Group(g.name.clone()),
                Page::Term(t) => {
                    let mut p = t.s.profile.clone();
                    if p.kind == Kind::Local
                        && p.name.is_empty()
                        && let Some(d) = t.s.shared.folder()
                    {
                        p.cwd = d.to_string_lossy().into_owned();
                    }
                    // Ciò che sta nella cassaforte torna solo aprendola.
                    s.waiting += usize::from(p.kind != Kind::Local || !p.name.is_empty());
                    What::Term { profile: Box::new(p), group: t.group.clone(), log: t.log.as_ref().map_or_else(String::new, |l| l.id.clone()), parked: t.parked }
                }
            };
            s.tabs.push(Old { id: t.id, page });
        }
        let known = |id: u64| s.tabs.iter().any(|t| t.id == id).then_some(id);
        let at = self.win();
        for (i, w) in self.wins.iter().enumerate() {
            let Some(root) = remap(&w.root, &known) else { continue };
            if i <= at {
                s.active = s.wins.len();
            }
            s.wins.push(OldWin { root, focus: w.focus, big: w.big, fit: w.fit });
        }
        s
    }

    /// All'avvio: se c'è qualcosa da riaprire subito, lo riapre.
    pub(super) fn wake_up(&mut self, ctx: &Context) {
        if self.keep.is_none() || !self.set.reopen {
            return;
        }
        if self.keep.as_ref().is_some_and(|k| k.unsaved) {
            self.later.push((tr("Le schede dell'ultima volta"), tr("DuckTerm si è chiuso prima di riuscire a salvare tutto: schede e testi delle console sono quelli dell'ultimo salvataggio riuscito.").into()));
        }
        if matches!(self.safe, Safe::None) {
            if let Some(s) = self.past() {
                self.restore(ctx, s, false);
            }
        } else if Keeper::sealed_tabs() {
            self.waiting = Some(Keeper::waiting());
        }
    }

    /// Le schede dell'ultima volta; se qualcosa non va lo si dice, invece di ricominciare da capo in silenzio.
    fn past(&mut self) -> Option<Saved> {
        let title = tr("Le schede dell'ultima volta");
        match self.keep.as_ref()?.past(self.vault()) {
            Past::Nothing => None,
            Past::Whole(s) => Some(s),
            Past::Before(s) => {
                self.later.push((title, tr("L'ultimo salvataggio era rovinato: ho riaperto quello precedente. Il file rovinato resta nella cartella dei dati, col nome che finisce in «damaged».").into()));
                Some(s)
            }
            Past::Lost => {
                self.later.push((title, tr("Il salvataggio era rovinato e non ce n'è uno precedente. Connessioni e gruppi salvati non c'entrano: ci sono tutti. Il file rovinato resta nella cartella dei dati, col nome che finisce in «damaged».").into()));
                None
            }
            Past::Unreadable(e) => {
                self.later.push((title, tf!("Ci sono ma non riesco a leggerle: {}. Per non perderle, finché non riapri DuckTerm non salvo quelle nuove.", e)));
                None
            }
        }
    }

    /// Dice che qualcosa non si salva, e intanto riprova proprio quello.
    fn heed(&mut self) {
        let Some(k) = &self.keep else { return };
        if let Some(e) = k.trouble() {
            self.later.push((tr("Schede e testi non salvati"), tf!("{}. Continuo a riprovare: se chiudi adesso, la prossima volta ritrovi l'ultimo salvataggio riuscito.", e)));
        }
        let behind = k.behind();
        if behind.is_empty() {
            self.unkept = None;
        } else if self.unkept.get_or_insert_with(Instant::now).elapsed() > Duration::from_secs(30) {
            self.unkept = Some(Instant::now());
            if behind.contains("") {
                self.look = Default::default();
            }
            for t in &self.tabs {
                if let Page::Term(t) = &t.page
                    && let Some(l) = t.log.as_ref().filter(|l| !t.private && behind.contains(&l.id))
                {
                    k.save(&t.s.screen, l);
                }
            }
        }
    }

    /// La cassaforte si è appena aperta: tornano le schede, e i testi che non si potevano leggere.
    pub(super) fn unsealed(&mut self, ctx: &Context) {
        if let Some(k) = &mut self.keep
            && let Safe::Open(v) = &self.safe
        {
            k.open(v.lid());
        }
        self.refill();
        let asked = self.waiting.take();
        if asked.is_some()
            && let Some(s) = self.past()
        {
            // Chi ha premuto `+` da sé vuole le aperture rapide, non le schede di prima.
            self.restore(ctx, s, asked == Some(0) && self.tabs.len() > 1);
        }
    }

    /// Mette sopra alle console aperte a cassaforte chiusa il testo che non si poteva leggere.
    fn refill(&mut self) {
        let Safe::Open(v) = &self.safe else { return };
        let Some(k) = &self.keep else { return };
        for t in &mut self.tabs {
            let Page::Term(t) = &mut t.page else { continue };
            let Some(log) = t.log.as_ref().filter(|l| l.sealed) else { continue };
            // `vim` copre la console: si aspetta che finisca.
            if t.s.screen.lock().mode().contains(alacritty_terminal::term::TermMode::ALT_SCREEN) {
                continue;
            }
            let (new, text) = k.take(&t.s.profile, Some(&log.id), &[], log.part(), Some(v));
            if text.is_empty() || keep::prepend(&mut t.s.screen.lock(), &text, cfg!(windows) && t.s.profile.kind == Kind::Local) {
                t.log = Some(new);
                t.s.shared.wake();
            }
        }
    }

    fn restore(&mut self, ctx: &Context, s: Saved, stay: bool) {
        let (was, prefs) = (self.tabs.get(self.active).map(|t| (t.id, matches!(t.page, Page::Start))), self.preferring);
        let mut to: HashMap<u64, u64> = HashMap::new();
        let logs: Vec<String> = s.tabs.iter().filter_map(|o| if let What::Term { log, .. } = &o.page { Some(log.clone()) } else { None }).collect();
        let mut shells = Vec::new();
        for o in s.tabs {
            match o.page {
                What::Group(name) => shells.push((o.id, name)),
                What::Term { profile, group, log, parked } => {
                    // Il riquadro riusato deve riprendere anche il gruppo temporaneo.
                    if let Some(t) = self.tabs.iter_mut().find(|x| matches!(&x.page, Page::Term(t) if
                        (!log.is_empty() && t.log.as_ref().is_some_and(|l| l.id == log))
                        || (profile.kind == Kind::Local && !to.values().any(|id| *id == x.id) && !t.private
                            && !t.log.as_ref().is_some_and(|l| logs.contains(&l.id))
                            && t.s.profile == Profile { cwd: t.s.profile.cwd.clone(), ..(*profile).clone() }))) {
                        if let Page::Term(term) = &mut t.page { term.group = group; }
                        to.insert(o.id, t.id);
                        continue;
                    }
                    // Una connessione salvata può essere cambiata, o spenta, da allora.
                    let now = self.profiles().into_iter().find(|p| !p.name.is_empty() && p.name == profile.name);
                    if now.as_ref().is_some_and(|p| p.off) {
                        continue;
                    }
                    // Un profilo omonimo modificato non eredita il consenso della vecchia scheda.
                    let startup = now.as_ref().is_some_and(|q| Self::allow_restore(&profile, std::slice::from_ref(q)));
                    let mut p = now.unwrap_or(*profile);
                    if p.kind == Kind::Local && !p.cwd.is_empty() && !std::path::Path::new(&p.cwd).is_dir() {
                        p.cwd.clear();
                    }
                    let n = self.tabs.len();
                    self.open_as(ctx, p, None, Some((log, parked, startup)));
                    if self.tabs.len() > n
                        && let Some(Tab { id, page: Page::Term(t), .. }) = self.tabs.last_mut()
                    {
                        t.group = group;
                        to.insert(o.id, *id);
                    }
                }
            }
        }
        // Valuta le connessioni effettivamente tornate, non quelle elencate nel salvataggio.
        let mut fallback = None;
        for (old, name) in shells {
            if self.shell_id(&name).is_some() || self.common_ready(&name) {
                self.group_tab(&name);
                to.insert(old, self.tabs[self.active].id);
            } else if s.wins.get(s.active).is_some_and(|w| w.focus == old) {
                fallback = self.tabs.iter().find(|t| Self::in_group(t, &name)).map(|t| t.id);
            }
        }
        if to.is_empty() {
            return;
        }
        // La pagina con la password ha finito il suo compito.
        if let Some((id, true)) = was.filter(|_| !stay)
            && let Some(i) = self.index(id)
        {
            self.close(i);
        }
        let mut wins: Vec<Win> = vec![];
        let mut active = None;
        for (i, w) in s.wins.iter().enumerate() {
            let map = |id: u64| to.get(&id).copied();
            let Some(root) = remap(&w.root, &map) else { continue };
            let focus = map(w.focus).filter(|f| root.has(*f)).unwrap_or_else(|| root.first());
            if i == s.active {
                active = Some(focus);
            }
            wins.push(Win { id: focus, root, focus, big: w.big.and_then(map), fit: w.fit });
        }
        let placed = |id: u64| to.values().any(|x| *x == id);
        for w in &self.wins {
            if let Some(root) = remap(&w.root, &|id| (!placed(id)).then_some(id)) {
                let focus = if root.has(w.focus) { w.focus } else { root.first() };
                wins.push(Win { id: w.id, big: w.big.filter(|b| root.has(*b)), fit: w.fit, focus, root });
            }
        }
        for t in &self.tabs {
            if !wins.iter().any(|w| w.root.has(t.id)) {
                wins.push(Win::one(t.id));
            }
        }
        // Il numero della finestra è solo suo.
        for (i, w) in wins.iter_mut().enumerate() {
            w.id = self.next + 1 + i as u64;
        }
        self.next += wins.len() as u64;
        self.wins = wins;
        let here = was.filter(|w| stay || !w.1).map(|w| w.0);
        if let Some(i) = here.or(active).or(fallback).and_then(|id| self.index(id)) {
            self.go(i);
        }
        self.preferring = prefs;
    }

    /// Scrive ciò che è cambiato, senza fretta.
    pub(super) fn remember(&mut self, ctx: &Context) {
        self.refill();
        self.heed();
        for t in &mut self.tabs {
            if let Page::Term(t) = &mut t.page
                && let Some(left) = t.sweep()
            {
                ctx.request_repaint_after(left);
            }
        }
        // Finché la cassaforte cambia chiave si aspetta: sarebbe chiuso con quella di prima.
        let Some(k) = self.keep.as_ref().filter(|_| !matches!(self.safe, Safe::Working(_))) else { return };
        let mut soon: Option<Duration> = self.unkept.map(|_| Duration::from_secs(5));
        let mut wait = |d: Duration| soon = Some(soon.map_or(d, |s| s.min(d)));
        for t in &mut self.tabs {
            let Page::Term(t) = &mut t.page else { continue };
            if t.private { continue; }
            if t.s.shared.take_wiped()
                && let Some(l) = &mut t.log
            {
                k.forget(Some(l));
                l.sealed = false;
            }
            if let Some(l) = t.log.as_ref().filter(|_| self.set.recall && t.s.shared.touched())
                && t.s.shared.fresh()
            {
                let left = REST.saturating_sub(t.kept.elapsed());
                if left.is_zero() {
                    t.s.shared.read();
                    t.kept = Instant::now();
                    k.save(&t.s.screen, l);
                } else {
                    wait(left);
                }
            }
        }
        if self.set.reopen && self.waiting.is_none() {
            let look = format!("{:?}{:?}{}", self.wins.iter().map(|w| (&w.root, w.focus, w.big)).collect::<Vec<_>>(), self.tabs.iter().map(|t| (t.id, matches!(t.page, Page::Term(_)), t.restorable())).collect::<Vec<_>>(), self.active);
            if look != self.look.0 {
                self.look = (look, Some(Instant::now()));
            }
            if let Some(since) = self.look.1 {
                let left = Duration::from_millis(1500).saturating_sub(since.elapsed());
                if left.is_zero() {
                    self.look.1 = None;
                    k.save_tabs(&self.saved());
                } else {
                    wait(left);
                }
            }
        }
        if let Some(d) = soon {
            ctx.request_repaint_after(d);
        }
    }

    /// Una scheda che si chiude: il suo testo resta per la prossima volta.
    pub(super) fn retire(&self, t: &super::Term) {
        if t.private { return; }
        if let (Some(k), Some(l)) = (&self.keep, &t.log)
            && self.set.recall
            && t.s.shared.touched()
        {
            // Chiusa subito dopo `clear`: quello che c'era prima se ne va lo stesso.
            if t.wipe.as_ref().is_some_and(|w| !w.keep) {
                k.forget(Some(l));
                t.v.clear_history(&t.s);
            }
            keep::uncover(&t.s.screen);
            k.save(&t.s.screen, l);
        }
    }

    /// Prima di uscire. Dopo, un'altra finestra può prendere il posto di questa.
    pub(super) fn settle_memory(&mut self) {
        self.save_memory();
        if let Some(k) = self.keep.take() {
            k.leave();
        }
    }

    /// Scrive ora ciò che serve a riprendere, senza smettere di ricordare.
    pub(super) fn save_memory(&mut self) {
        self.remember_folders();
        for t in &self.tabs {
            if let Page::Term(t) = &t.page {
                self.retire(t);
            }
        }
        if let Some(k) = &self.keep {
            if self.set.reopen && self.waiting.is_none() {
                k.save_tabs(&self.saved());
            }
            k.flush();
        }
    }
}
