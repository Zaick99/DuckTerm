//! Un comando lungo che finisce mentre si guarda altro: la sua scheda lo dice.

use std::time::Duration;

use eframe::egui::{Context, UserAttentionType, ViewportCommand};

use super::{App, Page, Tab};
use crate::{lang::tr, tf};

/// Sotto a questo tempo lo si è aspettato guardando.
const LONG: Duration = Duration::from_secs(10);

pub struct Done {
    command: String,
    took: Duration,
    /// Le ultime righe parlano di un errore.
    pub bad: bool,
    /// Quando si è visto: ogni segno compare una volta.
    pub at: f64,
}

impl Done {
    pub fn text(&self) -> String {
        let how = if self.bad { tf!("Possibili errori dopo {}", span(self.took)) } else { tf!("Finito in {}", span(self.took)) };
        format!("{how} · {}\n{}", tr("Esito non verificato"), super::panes::cut(&self.command, 60))
    }
}

fn span(d: Duration) -> String {
    match d.as_secs() {
        s @ 0..60 => format!("{s} s"),
        s @ 60..3600 => format!("{} min {:02} s", s / 60, s % 60),
        s => format!("{} h {:02} min", s / 3600, s / 60 % 60),
    }
}

impl App {
    /// Una volta per fotogramma, visibili o no.
    pub(super) fn watch_jobs(&mut self, ctx: &Context) {
        let (here, now) = ctx.input(|i| (i.viewport().focused.unwrap_or(true), i.time));
        let win = self.wins.get(self.win());
        let seen: Vec<u64> = win.filter(|_| here && !self.preferring).map(|w| w.big.map_or_else(|| w.root.panes(), |b| vec![b])).unwrap_or_default();
        let mut call = false;
        for Tab { id, page, done } in &mut self.tabs {
            let hidden = !seen.contains(id);
            let end = match page {
                Page::Term(t) => {
                    let end = t.v.finished(&t.s);
                    if let Some(age) = t.v.job_age().filter(|_| hidden) {
                        // Più dura, meno serve accorgersene al secondo.
                        ctx.request_repaint_after(Duration::from_secs(1) + (age / 60).min(Duration::from_secs(4)));
                    }
                    end
                }
                Page::Group(g) => g.finished(),
                Page::Start => None,
            };
            if !hidden {
                *done = None;
            } else if let Some((command, took, bad)) = end.filter(|e| e.1 >= LONG) {
                *done = Some(Done { command, took, bad, at: now });
                call = true;
            }
        }
        // La finestra è dietro alle altre, o ridotta: lo dice anche la barra del sistema.
        if call && !here {
            ctx.send_viewport_cmd(ViewportCommand::RequestUserAttention(UserAttentionType::Informational));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn spans() {
        assert_eq!([12, 133, 3900].map(|s| span(Duration::from_secs(s))), ["12 s", "2 min 13 s", "1 h 05 min"]);
    }
}
