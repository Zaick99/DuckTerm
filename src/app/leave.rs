//! Prima che il programma finisca: per chiudersi, per riaprirsi aggiornato, o perché il telefono sta per
//! sostituirlo. L'ordine è uno solo: si scrive, si fermano le copie, si lasciano le macchine, si aggiorna.

use std::collections::HashSet;
use std::time::{Duration, Instant};

use super::{App, Page, stay};
use crate::store;
use crate::term::Status;
use crate::update::{self, How, State};

impl App {
    /// Le copie si fermano dove possono; una sostituzione già cominciata va portata in fondo, o il file di
    /// prima resterebbe con un altro nome. Una macchina che non risponde impiega 30 secondi per ogni passo:
    /// si aspetta che provi a sostituire e a rimettere a posto.
    fn halt_moves(&self) {
        let moves: Vec<_> = self.moves();
        moves.iter().for_each(|m| m.stop());
        let since = Instant::now();
        let wait = || {
            Duration::from_secs(if moves.iter().any(|m| m.firm()) {
                65
            } else {
                2
            })
        };
        while moves.iter().any(|m| m.end().is_none()) && since.elapsed() < wait() {
            std::thread::sleep(Duration::from_millis(20));
        }
    }

    /// Le copie in corso, di tutte le schede.
    fn moves(&self) -> Vec<std::sync::Arc<crate::files::Move>> {
        let all = self.tabs.iter().filter_map(|t| {
            if let Page::Term(t) = &t.page {
                Some(t.s.shared.moves(|_| true))
            } else {
                None
            }
        });
        all.flatten().filter(|m| m.end().is_none()).collect()
    }

    /// La finestra si chiude.
    pub(super) fn wind_down(&mut self) {
        self.save_history();
        self.settle_memory();
        stay::done();
        self.halt_moves();
        for tab in &self.tabs {
            if let Page::Term(t) = &tab.page {
                t.s.disconnect();
            }
        }
        crate::session::exit::settle();
        if let Some(how) = self.reopen.take() {
            return update::restart(&how);
        }
        if let State::Ready(v, how, next) = self.updater.state() {
            // Il pacchetto di sistema chiede una password: solo se lo si è chiesto.
            // Una che non è partita, solo se la si può provare subito.
            if self.restart || !matches!(how, How::Deb(_)) && !self.updater.on_trial(v) {
                update::finish(store::dir(), v, &how, &next, self.restart);
            }
        }
    }

    /// Si è cambiata idea: chiudendo più tardi non ci si riapre da soli.
    pub(super) fn stay_open(&mut self) {
        self.restart = false;
        self.reopen = None;
    }

    pub(super) fn copying(&self) -> bool {
        !self.moves().is_empty()
    }

    /// Ciò che si interromperebbe chiudendo adesso: le sessioni aperte.
    fn running(&self) -> HashSet<u64> {
        self
            .tabs
            .iter()
            .filter(|t| matches!(&t.page, Page::Term(x) if x.s.shared.status() == Status::Open))
            .map(|t| t.id)
            .collect()
    }

    /// Sul telefono: si accetta di chiudere ciò che è aperto adesso.
    pub(super) fn agree_update(&mut self) {
        self.agreed = Some(self.running());
    }

    /// Scaricando può essere cominciato altro: se c'è, quel sì non basta più.
    #[cfg_attr(not(target_os = "android"), allow(dead_code))]
    pub(super) fn update_agreed(&mut self) -> Option<bool> {
        // Una copia si lascia finire, e un dialogo aperto non si copre: il sì aspetta.
        if self.copying() || self.dialog.is_some() {
            return None;
        }
        let said = self.agreed.take()?;
        Some(self.running().is_subset(&said))
    }

    /// Il sistema chiuderà l'app senza avvisare: ciò che è in memoria si scrive adesso.
    #[cfg(target_os = "android")]
    pub(super) fn hand_over(&mut self, ctx: &eframe::egui::Context) {
        if !matches!(self.updater.state(), State::Ready(..)) {
            return;
        }
        match self.update_agreed() {
            None => {}
            Some(true) => {
                self.save_history();
                self.save_memory();
                self.updater.install(ctx);
            }
            Some(false) => {
                if let State::Ready(v, ..) = self.updater.state() {
                    self.dialog = Some(super::Dialog::Update {
                        version: v.to_string(),
                        admin: false,
                    });
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::super::tests::{empty_app, tab};
    use super::*;
    use crate::model::Kind;

    /// «Riavvia ora», poi «Annulla» alla domanda sulle copie: chiudendo più tardi non ci si riapre.
    #[test]
    fn changing_your_mind_forgets_the_restart() {
        use eframe::egui::{Context, Event, Key, Modifiers, RawInput};
        let ctx = Context::default();
        let mut app = empty_app(&ctx);
        (app.restart, app.reopen) = (true, Some(How::Deb(String::new())));
        app.dialog = Some(super::super::Dialog::Close {
            target: super::super::Closing::App,
            live: 1,
            copies: 1,
            active: false,
        });
        let p = crate::duck::palette(true);
        for events in [
            vec![],
            vec![],
            vec![Event::Key {
                key: Key::Escape,
                physical_key: None,
                pressed: true,
                repeat: false,
                modifiers: Modifiers::NONE,
            }],
        ] {
            let input = RawInput {
                events,
                ..Default::default()
            };
            let mut out = ctx.run_ui(input, |ui| app.dialogs(&ui.ctx().clone(), &p));
            out.textures_delta.clear();
        }
        assert!(app.dialog.is_none() && !app.restart && app.reopen.is_none());
    }

    #[test]
    fn a_yes_to_update_covers_only_what_was_open() {
        let mut app = empty_app(&eframe::egui::Context::default());
        assert_eq!(app.update_agreed(), None, "senza un sì non si installa");
        let open = |app: &mut App, id| {
            app.push(tab(id, "", Kind::Ssh, "one").page);
            if let Some(Page::Term(t)) = app.tabs.last().map(|t| &t.page) {
                t.s.shared.set_status(Status::Open);
            }
        };
        open(&mut app, 1);
        app.agree_update();
        assert_eq!(app.update_agreed(), Some(true));
        assert_eq!(app.update_agreed(), None, "vale una volta");
        app.agree_update();
        app.info("altro", "");
        assert_eq!(app.update_agreed(), None, "aspetta che si chiuda il dialogo");
        app.dialog = None;
        assert_eq!(app.update_agreed(), Some(true));
        app.agree_update();
        open(&mut app, 2);
        assert_eq!(app.update_agreed(), Some(false));
    }
}
