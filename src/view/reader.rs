//! Solo la griglia visibile del terminale attivo. Mai la tastiera, i suggerimenti,
//! i collegamenti OSC o il contenuto dello storico fuori dallo schermo.
use super::{View, egui, tr};
use crate::model::Profile;
use unicode_normalization::UnicodeNormalization;

impl View {
    pub(super) fn reader(&self, resp: &egui::Response, profile: &Profile, active: bool) {
        resp.ctx.accesskit_node_builder(resp.id, |node| {
            node.set_role(egui::accesskit::Role::Terminal);
            node.set_label(tr("Terminale"));
            if active && !self.still {
                node.set_value(self.readable(profile));
            }
        });
    }

    fn readable(&self, profile: &Profile) -> String {
        let secrets: Vec<zeroize::Zeroizing<String>> = [&profile.password, &profile.key_pass, &profile.proxy.password]
            .into_iter()
            .chain(profile.steps.iter().map(|step| &step.send))
            .filter(|s| !s.is_empty())
            .map(|s| zeroize::Zeroizing::new(s.nfc().collect()))
            .collect();
        let mut out = String::new();
        let mut line = String::new();
        let mut private = false;
        let mut omit = self.continued;
        for (y, row) in self.cells.chunks(self.size.0).enumerate() {
            omit |= self.input_row == Some(y);
            for cell in row {
                if !cell.spacer {
                    line.push(cell.c);
                    line.push_str(cell.rest.as_deref().unwrap_or_default());
                }
            }
            // Prima di filtrare, riunire anche una parola divisa fra due righe.
            if self.wraps[y] {
                continue;
            }
            let lower = line.to_ascii_lowercase();
            private |= lower.contains("-----begin") && lower.contains("private key");
            if !omit && !private && !sensitive(&lower) && !secrets.iter().any(|s| line.contains(s.as_str())) {
                out.push_str(line.trim_end());
            } else {
                out.push('…');
            }
            out.push('\n');
            if lower.contains("-----end") && lower.contains("private key") {
                private = false;
            }
            line.clear();
            omit = false;
        }
        out.truncate(out.trim_end().len());
        out
    }
}

fn sensitive(line: &str) -> bool {
    [
        "token",
        "password",
        "passwd",
        "passphrase",
        "secret",
        "api_key",
        "apikey",
        "api-key",
        "authorization:",
        "bearer ",
        "cookie:",
        "private key",
        "contraseña",
        "mot de passe",
        "passwort",
        "senha",
        "otp=",
        "pwd=",
    ]
    .iter()
    .any(|key| line.contains(key))
        || line.split_whitespace().any(|word| {
            word.split_once("://").is_some_and(|(_, url)| url.contains('@'))
                || (word.len() >= 32 && word.bytes().all(|b| b.is_ascii_alphanumeric() || b"+/=_-".contains(&b)) && word.matches('/').count() < 2)
        })
}
#[cfg(test)]
mod tests {
    use super::*;
    use crate::{schemes, session::Session, term};

    #[test]
    fn accesskit_only_reads_visible_public_output_when_active() {
        let ctx = egui::Context::default();
        ctx.enable_accesskit();
        let scheme = schemes::pick("", true);
        let (screen, shared) = term::new(&ctx, 50, scheme.clone());
        let profile = Profile {
            password: "conosciuta".into(),
            ..Default::default()
        };
        let session = Session { screen, shared, profile };
        let mut view = View {
            size: (12, 10),
            ..Default::default()
        };
        {
            let mut t = session.screen.lock();
            t.resize(term::Size { cols: 12, rows: 10 });
            let mut feed = alacritty_terminal::vte::ansi::Processor::<alacritty_terminal::vte::ansi::StdSyncHandler>::new();
            feed.advance(&mut *t, "storico\r\n\r\n\r\n\r\n\r\n\r\n\r\n\r\n\r\n\r\n\r\n界citta\u{300} q\u{301}\r\n\x1b[8minvisibile\x1b[0m\r\nconosciuta\r\n123456789token=valore\r\nfinito".as_bytes());
        }
        view.snapshot(&session, &scheme);
        for active in [true, false] {
            let mut output = ctx.run_ui(Default::default(), |ui| {
                let resp = ui.interact(ui.max_rect(), super::super::focus_id(1), egui::Sense::click_and_drag());
                view.reader(&resp, &session.profile, active);
            });
            output.textures_delta.clear();
            let tree = output.platform_output.accesskit_update.unwrap();
            let (_, node) = tree.nodes.iter().find(|(_, n)| n.role() == egui::Role::Terminal).unwrap();
            assert_eq!(node.label(), Some(tr("Terminale")));
            if active {
                let text = node.value().unwrap().trim();
                assert_eq!(text, "界città q\u{301}\n\n…\n…\nfinito");
            } else {
                assert_eq!(node.value(), None);
            }
        }
    }
}
