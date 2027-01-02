use super::*;
use crate::agents::journal::{self, Agent, Event, Operation, Outcome};

#[derive(Default)]
pub(super) struct Log {
    rows: Option<Vec<Event>>,
    page: usize,
    message: Option<String>,
}

impl Log {
    fn refresh(&mut self) {
        self.page = 0;
        self.rows = journal::snapshot().ok();
        self.message = self
            .rows
            .is_none()
            .then(|| tr("Errore di lettura o scrittura del registro.").into());
    }

    pub(super) fn show(&mut self, ui: &mut Ui, sheet: &mut Sheet) {
        let title = tr("Registro degli agenti");
        let note = tr(
            "Ultimi 1000 eventi: chi, dove, cosa e com'è andata. Mai i comandi né le risposte.",
        );
        sheet.card(ui, "", |ui, sheet| {
            sheet.put(ui, title, note, true, |ui| {
                if self.rows.is_none() {
                    if duck::soft(ui, tr("Apri registro")).clicked() {
                        self.refresh();
                    }
                } else {
                    if duck::soft(ui, tr("Chiudi registro")).clicked() {
                        *self = Self::default();
                        return;
                    }
                    if duck::soft(ui, tr("Aggiorna")).clicked() {
                        self.refresh();
                    }
                    if let Some(rows) = self.rows.as_ref().filter(|r| !r.is_empty()) {
                        if duck::soft(ui, tr("Esporta JSON")).clicked() {
                            self.message = Some(
                                journal::export(rows)
                                    .map(|p| p.display().to_string())
                                    .unwrap_or_else(|_| {
                                        tr("Errore di lettura o scrittura del registro.").into()
                                    }),
                            );
                        }
                    }
                }
            });
            if sheet.hits.is_some() {
                return;
            }
            Frame::new()
                .inner_margin(Margin::symmetric(16, 0))
                .show(ui, |ui| {
                    ui.spacing_mut().item_spacing.y = 6.0;
                    if journal::failed() {
                        ui.colored_label(
                            sheet.p.red,
                            tr("Errore di lettura o scrittura del registro."),
                        );
                    }
                    if let Some(msg) = &self.message {
                        ui.add(egui::Label::new(msg).wrap().selectable(true));
                    }
                    let Some(rows) = &self.rows else { return };
                    if rows.is_empty() {
                        ui.label(tr("Nessuna attività registrata."));
                        return;
                    }
                    const PAGE: usize = 10;
                    let pages = rows.len().div_ceil(PAGE);
                    if pages > 1 {
                        ui.horizontal(|ui| {
                            if ui.add_enabled_ui(self.page > 0, |ui| duck::small(ui, "←")).inner.clicked()
                            {
                                self.page -= 1;
                            }
                            ui.label(format!("{} / {pages}", self.page + 1));
                            if ui.add_enabled_ui(self.page + 1 < pages, |ui| duck::small(ui, "→")).inner.clicked()
                            {
                                self.page += 1;
                            }
                        });
                    }
                    duck::caption(
                        ui,
                        sheet.p,
                        tr("Ora · Agente → Destinazione · Operazione · Esito"),
                    );
                    for row in rows.iter().rev().skip(self.page * PAGE).take(PAGE) {
                        ui.add(egui::Label::new(line(row)).wrap());
                    }
                    ui.add_space(6.0);
                });
        });
    }
}

fn line(event: &Event) -> String {
    let secs = (event.time_ms / 1000) as i64;
    let time = crate::clock::local(secs).map_or_else(
        || secs.to_string(),
        |t| {
            format!(
                "{} {:02}:{:02}:{:02}",
                crate::clock::date(secs),
                t.hour,
                t.minute,
                secs % 60
            )
        },
    );
    let agent = match event.agent {
        Agent::Known(name) => format!("{name:?}"),
        Agent::Tab(_) => tr("Agente").to_owned(),
    };
    let dest = event.destination.as_deref().unwrap_or("—");
    let op = match event.operation {
        Operation::List => tr("Elenco"),
        Operation::Run => tr("Esecuzione"),
        Operation::Send => tr("Invio"),
        Operation::Read => tr("Lettura"),
        Operation::Ask => tr("Messaggio"),
        Operation::Propose => tr("Proposta"),
        Operation::Link => tr("Collegamento"),
    };
    let outcome = match event.outcome {
        Outcome::Done => tr("Completata"),
        Outcome::Sent => tr("Inviato"),
        Outcome::Busy => tr("Occupato"),
        Outcome::Denied => tr("Negato"),
        Outcome::Failed => tr("Errore"),
        Outcome::Pending => tr("In attesa"),
        Outcome::Discarded => tr("Scartata"),
        Outcome::Reviewed => tr("Rivista"),
        Outcome::Edited => tr("Modificata"),
        Outcome::Missing => tr("Non trovata"),
        Outcome::Skipped => tr("Saltata"),
        Outcome::Interrupted => tr("Interrotta"),
        Outcome::Unverified => tr("Esito non verificato"),
    };
    format!("{time} · {agent} → {dest} · {op} · {outcome}")
}
