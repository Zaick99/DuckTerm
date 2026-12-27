//! La pagina delle impostazioni: tutto ciò che si può scegliere, in un posto solo.

use crate::lang::{self, tr};
use crate::tf;
use eframe::egui::{self, Align, CentralPanel, Color32, ComboBox, DragValue, Frame, Key, Layout, Margin, RichText, ScrollArea, Sense, Stroke, TextEdit, Ui, Vec2, pos2, vec2};

use super::{App, Dialog, Page, Safe};
use crate::duck::{self, Palette};
use crate::model::ThemeChoice;
use crate::schemes::{self, Scheme};
use crate::session::local;
use crate::store;
use crate::update::State;

/// Cosa chiede la pagina che non sia una semplice preferenza.
enum Do {
    Forget,
    Create,
    Change,
    Lock,
    Unlock,
    #[cfg(not(target_os = "android"))]
    Import,
}

/// Una rotellina in una cella alta quanto la barra.
pub fn gear(ui: &mut Ui, p: &Palette, on: bool) -> egui::Response {
    let size = if cfg!(target_os = "android") { 40.0 } else { 22.0 };
    let (r, resp) = ui.allocate_exact_size(vec2(size + 4.0, size), Sense::click());
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, tr("Impostazioni")));
    if on || resp.hovered() {
        ui.painter().rect_filled(r, duck::CONTROL, if on { p.bg_pressed } else { p.bg_hover });
    }
    let s = Stroke::new(1.3_f32, p.label);
    let c = r.center();
    for k in 0..8 {
        let d = Vec2::angled(std::f32::consts::TAU * (k as f32 + 0.5) / 8.0);
        ui.painter().line_segment([c + d * 3.8, c + d * 6.0], Stroke::new(2.0_f32, s.color));
    }
    ui.painter().circle_stroke(c, 3.8, s);
    ui.painter().circle_filled(c, 1.2, s.color);
    resp.on_hover_text(tr("Impostazioni")).on_hover_cursor(egui::CursorIcon::PointingHand)
}

/// Il `+`: l'unico tasto arancione della barra, perché è da lì che si comincia.
pub fn plus(ui: &mut Ui, p: &Palette) -> egui::Response {
    let size = if cfg!(target_os = "android") { 32.0 } else { 22.0 };
    let (r, resp) = ui.allocate_exact_size(vec2(size + 14.0, duck::BAR), Sense::click());
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, tr("Nuova connessione")));
    let fill = if resp.is_pointer_button_down_on() { p.accent_dark } else { p.accent };
    let c = r.center();
    ui.painter().rect_filled(egui::Rect::from_center_size(c, Vec2::splat(if resp.hovered() { size + 2.0 } else { size })), 4, fill);
    let s = Stroke::new(1.8_f32, p.on_accent);
    ui.painter().line_segment([c - vec2(5.0, 0.0), c + vec2(5.0, 0.0)], s);
    ui.painter().line_segment([c - vec2(0.0, 5.0), c + vec2(0.0, 5.0)], s);
    resp.on_hover_text(tr("Nuova connessione")).on_hover_cursor(egui::CursorIcon::PointingHand)
}

fn title(ui: &mut Ui, p: &Palette, text: &str) {
    ui.add_space(20.0);
    ui.label(RichText::new(text).size(14.0).strong().color(p.accent_text));
    ui.add_space(2.0);
}

/// Una riga: cosa si sceglie, una spiegazione se serve, e il controllo a destra.
fn row(ui: &mut Ui, p: &Palette, name: &str, note: &str, add: impl FnOnce(&mut Ui)) {
    let line = ui.cursor().top();
    ui.painter().hline(ui.max_rect().x_range(), line, Stroke::new(1.0_f32, p.separator));
    ui.add_space(8.0);
    let text = |ui: &mut Ui| {
        ui.vertical(|ui| {
            ui.spacing_mut().item_spacing.y = 1.0;
            ui.label(name);
            if !note.is_empty() {
                duck::caption(ui, p, note);
            }
        });
    };
    if ui.available_width() < 460.0 {
        text(ui);
        ui.horizontal_wrapped(add);
    } else {
        ui.horizontal(|ui| {
            let half = ui.available_width() * 0.52;
            ui.scope(|ui| {
                ui.set_width(half);
                text(ui);
            });
            ui.with_layout(Layout::right_to_left(Align::Center), add);
        });
    }
    ui.add_space(8.0);
}

fn check(ui: &mut Ui, p: &Palette, on: &mut bool, name: &str, note: &str) {
    row(ui, p, name, note, |ui| {
        let (r, resp) = ui.allocate_exact_size(vec2(40.0, 20.0), Sense::click());
        if resp.clicked() {
            *on = !*on;
        }
        resp.widget_info(|| egui::WidgetInfo::selected(egui::Role::Switch, true, *on, name));
        let k = ui.ctx().animate_bool_with_time(resp.id, *on, 0.12);
        ui.painter().rect_filled(r, 10, if *on { p.accent } else { p.bg_pressed });
        if resp.has_focus() {
            ui.painter().rect_stroke(r.expand(2.0), 12, Stroke::new(1.0_f32, p.accent), egui::StrokeKind::Outside);
        }
        let knob = pos2(egui::lerp(r.left() + 10.0..=r.right() - 10.0, k), r.center().y);
        ui.painter().circle_filled(knob, 7.0, if *on { p.on_accent } else { p.label_2 });
        resp.on_hover_cursor(egui::CursorIcon::PointingHand);
    });
}

fn swatch(ui: &mut Ui, x: &Scheme) {
    let (r, _) = ui.allocate_exact_size(vec2(62.0, 16.0), Sense::hover());
    let c = |c: alacritty_terminal::vte::ansi::Rgb| Color32::from_rgb(c.r, c.g, c.b);
    ui.painter().rect_filled(r, 0, c(x.bg));
    for (i, k) in [1usize, 3, 2, 6, 4, 5].iter().enumerate() {
        duck::mark(ui, r.left_center() + vec2(8.0 + 9.0 * i as f32, 0.0), 6.0, c(x.ansi[*k]));
    }
}

impl App {
    pub(super) fn settings_tab(&mut self) {
        match self.tabs.iter().position(|t| matches!(t.page, Page::Settings)) {
            Some(i) => self.go(i),
            None => self.push(Page::Settings),
        }
    }

    pub(super) fn settings_page(&mut self, ui: &mut Ui, p: &Palette) {
        let before = self.set.clone();
        let mut act = None;
        CentralPanel::default().frame(Frame::new().fill(p.bg_content).inner_margin(Margin::symmetric(24, 4))).show(ui, |ui| {
            ScrollArea::vertical().auto_shrink(false).show(ui, |ui| {
                ui.set_max_width(ui.available_width().min(680.0));
                self.appearance(ui, p);
                self.behaviour(ui, p, &mut act);
                self.vault_rows(ui, p, &mut act);
                title(ui, p, tr("Informazioni"));
                row(ui, p, concat!("DuckTerm ", env!("CARGO_PKG_VERSION")), tr("Preferenze, cassaforte e storia stanno in questa cartella"), |ui| {
                    ui.add(egui::Label::new(RichText::new(store::dir().display().to_string()).monospace().color(p.label_2)).truncate());
                });
                check(ui, p, &mut self.set.update, tr("Aggiornamenti automatici"), tr("Una volta al giorno chiede a GitHub se c'è una versione nuova, la scarica e la installa quando chiudi DuckTerm"));
                self.update_row(ui, p);
                ui.add_space(24.0);
            });
        });
        if self.set != before {
            if self.set.theme != before.theme {
                self.apply_theme(ui.ctx());
            }
            // Trascinando un numero cambia a ogni pixel: su disco ci va quando il mouse si ferma.
            self.settle = true;
        }
        if self.settle && !ui.input(|i| i.pointer.any_down()) {
            self.settle = false;
            self.save_settings();
        }
        let ctx = ui.ctx().clone();
        match act {
            Some(Do::Forget) => {
                self.hist.clear();
                self.save_history();
            }
            Some(Do::Create) => self.dialog = Some(Dialog::Create { a: String::new(), b: String::new(), then: None, focus: true }),
            Some(Do::Change) => self.dialog = Some(Dialog::ChangePassword { a: String::new(), b: String::new(), focus: true }),
            Some(Do::Lock) => self.lock(),
            Some(Do::Unlock) => self.unlock(&ctx),
            #[cfg(not(target_os = "android"))]
            Some(Do::Import) => self.import(),
            None => {}
        }
    }

    fn update_row(&mut self, ui: &mut Ui, p: &Palette) {
        let s = self.updater.state();
        let note = match &s {
            State::Idle => String::new(),
            State::Checking => tr("Controllo…").into(),
            State::Latest => tr("Hai già l'ultima").into(),
            State::Downloading(v) => tf!("Scarico la {}…", v),
            State::Ready(v, ..) => tf!("La {} è pronta: si installa quando chiudi DuckTerm", v),
            State::ByHand(v, why) => tf!("C'è la {}. {}", v, why),
            State::Failed(e) => tf!("Non riuscito: {}", e),
        };
        row(ui, p, tr("Versione nuova"), &note, |ui| {
            let busy = matches!(s, State::Checking | State::Downloading(_) | State::Ready(..));
            if ui.add_enabled(!busy, egui::Button::new(tr("Controlla ora"))).clicked() {
                let ctx = ui.ctx().clone();
                self.updater.check(&ctx);
            }
        });
    }

    fn appearance(&mut self, ui: &mut Ui, p: &Palette) {
        let s = &mut self.set;
        title(ui, p, tr("Aspetto"));
        // Il titolo resta anche in inglese: chi non capisce la lingua di adesso deve trovarla.
        let title = if tr("Lingua") == "Language" { "Language".to_string() } else { format!("{} · Language", tr("Lingua")) };
        row(ui, p, &title, "", |ui| {
            let name = |c: &str| lang::ALL.iter().find(|l| l.0 == c).map_or(tr("Come il sistema"), |l| l.1);
            let was = s.language.clone();
            ComboBox::from_id_salt("lingua").width(220.0).height(380.0).selected_text(name(&s.language)).show_ui(ui, |ui| {
                ui.selectable_value(&mut s.language, String::new(), tr("Come il sistema"));
                for (code, l) in lang::ALL {
                    ui.selectable_value(&mut s.language, code.into(), l);
                }
            });
            if s.language != was {
                lang::set(&s.language);
            }
        });
        row(ui, p, tr("Tema"), "", |ui| {
            // Da destra a sinistra, come la riga.
            let all = [(ThemeChoice::Dark, tr("Scuro")), (ThemeChoice::Light, tr("Chiaro")), (ThemeChoice::System, tr("Come il sistema"))];
            for (t, l) in all {
                ui.selectable_value(&mut s.theme, t, l);
            }
        });
        row(ui, p, tr("Colori del terminale"), tr("Quello di Duck segue il tema"), |ui| {
            let auto = tr("Duck, segue il tema");
            // Il nome salvato è quello italiano: a cambiare è solo come si legge.
            let shown = |n: &str| match n {
                "Duck scuro" => tr("Duck scuro").to_string(),
                "Duck chiaro" => tr("Duck chiaro").to_string(),
                _ => n.to_string(),
            };
            let now = if s.scheme.is_empty() { auto.to_string() } else { shown(&s.scheme) };
            ComboBox::from_id_salt("schema").width(220.0).height(380.0).selected_text(now).show_ui(ui, |ui| {
                ui.selectable_value(&mut s.scheme, String::new(), auto);
                for x in schemes::all() {
                    ui.horizontal(|ui| {
                        swatch(ui, x);
                        ui.selectable_value(&mut s.scheme, x.name.clone(), shown(&x.name));
                    });
                }
            });
            swatch(ui, &schemes::pick(&s.scheme, ui.visuals().dark_mode));
        });
        row(ui, p, tr("Dimensione del carattere"), tr("Nella griglia di un gruppo si stringe da sola"), |ui| {
            if ui.button("+").clicked() {
                s.font_size = (s.font_size + 1.0).min(40.0);
            }
            ui.add(DragValue::new(&mut s.font_size).range(7.0..=40.0).speed(0.1).max_decimals(1));
            if ui.button("−").clicked() {
                s.font_size = (s.font_size - 1.0).max(7.0);
            }
        });
        check(ui, p, &mut s.sounds, tr("Suoni"), tr("Una goccia d'acqua quando si apre una scheda e quando ci si collega"));
        check(ui, p, &mut s.tint, tr("Colora il testo"), tr("Indirizzi IP e MAC, interfacce, percorsi, esiti ed errori"));
    }

    fn behaviour(&mut self, ui: &mut Ui, p: &Palette, act: &mut Option<Do>) {
        let empty = self.hist.is_empty();
        let s = &mut self.set;
        title(ui, p, tr("Terminale"));
        let shells = local::shells();
        if shells.len() > 1 {
            row(ui, p, tr("Shell locale"), tr("Vale per le prossime che si aprono"), |ui| {
                let auto = tf!("La più veloce ({})", shells[0].0);
                let now = shells.iter().find(|x| x.1 == s.shell).map_or_else(|| auto.clone(), |x| x.0.clone());
                ComboBox::from_id_salt("shell").width(220.0).selected_text(now).show_ui(ui, |ui| {
                    ui.selectable_value(&mut s.shell, String::new(), auto);
                    for (name, command) in shells {
                        ui.selectable_value(&mut s.shell, command.clone(), name);
                    }
                });
            });
        }
        check(ui, p, &mut s.dress, tr("Prompt e file con le icone"), tr("Nelle shell di questo computer, dalla prossima che si apre. I tuoi file di configurazione restano come sono"));
        row(ui, p, tr("Righe di storico"), tr("Quante righe si possono scorrere all'indietro, nelle prossime sessioni"), |ui| {
            ui.add(DragValue::new(&mut s.scrollback).range(0..=200_000).speed(100));
        });
        check(ui, p, &mut s.suggest, tr("Suggerisci i comandi già usati"), tr("Freccia destra o un clic accettano. Un comando che comincia con uno spazio non si ricorda"));
        row(ui, p, tr("Comandi ricordati"), tr("Cifrati nella cassaforte; a cassaforte chiusa non si scrivono"), |ui| {
            if ui.add_enabled(!empty, egui::Button::new(tr("Dimentica tutti"))).clicked() {
                *act = Some(Do::Forget);
            }
        });
        title(ui, p, tr("Gruppi"));
        check(ui, p, &mut s.grid, tr("Apri i gruppi a griglia"), tr("Tutte le console in una finestra, con la shell comune sotto"));
        title(ui, p, tr("Copia e incolla"));
        check(ui, p, &mut s.copy_on_select, tr("Selezionare copia"), "");
        check(ui, p, &mut s.right_click_paste, tr("Il clic destro incolla"), "");
        check(ui, p, &mut s.warn_multiline_paste, tr("Chiedi prima di incollare più righe"), tr("Ogni riga incollata viene eseguita"));
    }

    fn vault_rows(&mut self, ui: &mut Ui, p: &Palette, act: &mut Option<Do>) {
        title(ui, p, tr("Cassaforte"));
        match &self.safe {
            Safe::None => row(ui, p, tr("Non c'è ancora"), tr("Serve per salvare le connessioni, cifrate con una password"), |ui| {
                if duck::primary(ui, p, tr("Crea")).clicked() {
                    *act = Some(Do::Create);
                }
            }),
            Safe::Working(_) => row(ui, p, tr("Un momento…"), "", |ui| drop(ui.spinner())),
            Safe::Locked => {
                let error = self.unlock_error.clone().unwrap_or_default();
                row(ui, p, tr("Chiusa"), &error, |ui| {
                    let go = duck::primary(ui, p, tr("Sblocca")).clicked();
                    let r = ui.add(TextEdit::singleline(&mut self.unlock).password(true).hint_text(tr("Password")).desired_width(180.0));
                    if go || (r.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter))) {
                        *act = Some(Do::Unlock);
                    }
                });
            }
            Safe::Open(v) => {
                let n = v.data.profiles.len();
                row(ui, p, tr("Aperta"), &tf!("Connessioni salvate: {}. ML-KEM-1024 e X25519, password con Argon2id", n), |ui| {
                    if ui.button(tr("Chiudi")).clicked() {
                        *act = Some(Do::Lock);
                    }
                    if ui.button(tr("Cambia password…")).clicked() {
                        *act = Some(Do::Change);
                    }
                });
                #[cfg(not(target_os = "android"))]
                row(ui, p, tr("Importa da ~/.ssh/config"), tr("Aggiunge gli host che non ci sono già"), |ui| {
                    if ui.button(tr("Importa")).clicked() {
                        *act = Some(Do::Import);
                    }
                });
            }
        }
    }
}
