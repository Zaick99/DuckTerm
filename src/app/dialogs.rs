use super::*;

impl App {
    pub(super) fn dialogs(&mut self, ctx: &Context, p: &Palette) {
        let Some(mut d) = self.dialog.take() else {
            return;
        };
        let mut keep = true;
        let r = duck::modal("dialogo").frame(pics::dialog_frame(&ctx.global_style())).show(ctx, |ui| pics::fit(ui, |ui| {
            ui.set_width(dialog_width(ui));
            ui.spacing_mut().item_spacing.y = duck::GAP;
            match &mut d {
                Dialog::Welcome => {
                    pics::hero(ui, p, Art::Hello, tr("Proteggi i tuoi dati"), tr("Scegli come salvare le connessioni."));
                    let wide = ui.available_width();
                    let size = vec2(wide, if wide < 400.0 { 88.0 } else { 72.0 });
                    let new = || Dialog::Create { a: String::new(), b: String::new(), then: None, focus: true };
                    let mut n = 0;
                    let mut entry = |ui: &mut Ui, art, title: &str, note: &str| {
                        n += 1;
                        pics::entry(ui, p, art, title, note, size, n == 1, n).clicked()
                    };
                    if entry(ui, Art::VaultNew, tr("Crea la cassaforte"), tr("Cifra connessioni e password.")) {
                        self.dialog = Some(new());
                        keep = false;
                    }
                    if !cfg!(handheld) && entry(ui, Art::Connections, tr("Importa profili"), tr("Da OpenSSH, PuTTY o Tabby nella nuova cassaforte.")) {
                        self.bring = true;
                        self.dialog = Some(new());
                        keep = false;
                    }
                    if entry(ui, Art::Import, tr("Importa backup"), tr("Connessioni, gruppi e preferenze da un altro computer.")) {
                        self.dialog = Some(Dialog::Import(pack::Import::new(None)));
                        keep = false;
                    }
                    if entry(ui, Art::Private, tr("Sessione privata"), tr("Testo e cronologia delle console non si salvano.")) {
                        self.set.private_new = true;
                        self.save_settings();
                        keep = false;
                    }
                    duck::caption(ui, p, tr("Senza cassaforte il testo delle console si salva in chiaro su questo computer."));
                    pics::foot(ui, p, |ui| {
                        if duck::soft(ui, tr("Continua senza cassaforte")).clicked() {
                            keep = false;
                        }
                    });
                }
                Dialog::Create { a, b, then, focus } => {
                    pics::hero(ui, p, Art::VaultNew, tr("Crea la cassaforte"), tr("Le connessioni salvate, password comprese, stanno in un file cifrato. Scegli la password che lo apre: se la perdi non c'è modo di recuperarle."));
                    if let Some(ok) = two_passwords(ui, p, a, b, focus, tr("Crea")) {
                        keep = false;
                        self.bring &= ok;
                        if ok {
                            self.pending_save = then.take();
                            let pw = zeroize::Zeroizing::new(std::mem::take(a));
                            self.work(ctx, move || Vault::create(store::dir(), &pw));
                        }
                    }
                }
                Dialog::ChangePassword { a, b, focus } => {
                    pics::hero(ui, p, Art::Vault, tr("Cambia password"), tr("La password di prima non aprirà ciò che salvi da adesso. Le copie già fatte della cassaforte restano apribili con quella."));
                    if let Some(ok) = two_passwords(ui, p, a, b, focus, tr("Cambia")) {
                        keep = false;
                        if ok && matches!(self.safe, Safe::Open(_)) {
                            let Safe::Open(mut v) = std::mem::replace(&mut self.safe, Safe::Locked) else { return };
                            let pw = zeroize::Zeroizing::new(std::mem::take(a));
                            self.work(ctx, move || v.change_password(&pw).map(|()| *v));
                        }
                    }
                }
                Dialog::Paste { tab, text } => {
                    let n = text.trim_end().lines().count();
                    pics::hero(ui, p, Art::Paste, &tf!("Incollare {} righe?", n), tr("Il programma in ascolto le eseguirà una dopo l'altra."));
                    let head: String = text.trim_end().chars().take(4000).collect();
                    duck::code(ui, p, &head, false, 200.0);
                    pics::foot(ui, p, |ui| {
                        if duck::primary(ui, p, tr("Incolla")).clicked() || ui.input(|i| i.key_pressed(Key::Enter)) {
                            keep = false;
                            let (tab, text) = (*tab, std::mem::take(text));
                            self.paste(tab, text, false);
                        }
                        if duck::soft(ui, tr("Annulla")).clicked() {
                            keep = false;
                        }
                    });
                }
                Dialog::Delete(name) => {
                    pics::hero(ui, p, Art::Delete, &tf!("Eliminare «{}»?", name), tr("La connessione e la sua password spariscono dalla cassaforte."));
                    pics::foot(ui, p, |ui| {
                        if duck::danger(ui, p, tr("Elimina")).clicked() {
                            keep = false;
                            self.delete_profile(name);
                            self.form.open = false;
                        }
                        if duck::soft(ui, tr("Annulla")).clicked() {
                            keep = false;
                        }
                    });
                }
                Dialog::DropGroup(g) => {
                    pics::hero(ui, p, Art::Delete, &tf!("Eliminare il gruppo «{}»?", g), tr("Le sue connessioni restano salvate, senza gruppo. Spariscono le impostazioni del gruppo."));
                    pics::foot(ui, p, |ui| {
                        if duck::danger(ui, p, tr("Elimina")).clicked() {
                            keep = false;
                            self.delete_group(g);
                        }
                        if duck::soft(ui, tr("Annulla")).clicked() {
                            keep = false;
                        }
                    });
                }
                Dialog::Export(d) => keep = self.export_dialog(ui, p, d),
                Dialog::Import(d) => keep = self.import_dialog(ui, p, d),
                Dialog::Keys { known, more } => {
                    pics::hero(ui, p, Art::Key, tr("Chiavi degli agenti"), tr("Stanno nella cassaforte, e arrivano solo agli agenti aperti dalla pagina del +. Vuote: l'agente usa l'accesso che ha già."));
                    for (name, value) in known.iter_mut() {
                        duck::caption(ui, p, name);
                        duck::secret(ui, duck::field(value).desired_width(f32::INFINITY));
                    }
                    duck::caption(ui, p, tr("Altre variabili, una per riga: NOME=valore"));
                    ui.add(egui::TextEdit::multiline(more).hint_text("OLLAMA_HOST=127.0.0.1:11434").desired_rows(2).desired_width(f32::INFINITY).font(egui::TextStyle::Monospace));
                    pics::foot(ui, p, |ui| {
                        if duck::primary(ui, p, tr("Salva")).clicked() {
                            keep = false;
                            let typed = known.iter().map(|(k, v)| (k.to_string(), v.trim().to_string()));
                            let rest = more.lines().filter_map(|l| l.split_once('=')).map(|(k, v)| (k.trim().to_string(), v.trim().to_string()));
                            let all = typed.chain(rest).filter(|(k, v)| !k.is_empty() && !v.is_empty()).collect();
                            self.amend(|v| v.keys = all);
                        }
                        if duck::soft(ui, tr("Annulla")).clicked() {
                            keep = false;
                        }
                    });
                }
                Dialog::Close { target, live, copies, active } => {
                    let note = if *active { tr("Un’attività potrebbe interrompersi. Riaprire le schede non ripristina i processi.") } else if *live > 1 { tr("Quello che sta girando si interrompe.") } else { "" };
                    pics::hero(ui, p, Art::Close, &if *live > 1 { tf!("Chiudere {} sessioni?", live) } else { tr("Chiudere?").into() }, note);
                    if *copies > 0 {
                        duck::warning(ui, p, tr("Ci sono copie di file in corso: si fermano a metà, e ciò che è incompleto viene tolto."));
                    }
                    self.going(ui, p, target);
                    pics::foot(ui, p, |ui| {
                        if duck::danger(ui, p, tr("Chiudi")).clicked() {
                            keep = false;
                            match target {
                                Closing::Pane(id) => if let Some(i) = self.index(*id) { self.close(i); },
                                Closing::Window(id) => if let Some(w) = self.wins.iter().position(|w| w.id == *id) { self.close_win(w); },
                                Closing::App => {
                                    self.leaving = true;
                                    ctx.send_viewport_cmd(ViewportCommand::Close);
                                }
                            }
                        }
                        if duck::soft(ui, tr("Annulla")).clicked() {
                            keep = false;
                        }
                    });
                }
                Dialog::Broadcast { tab, command, targets, mute } => {
                    let count = targets.iter().filter(|t| t.selected).count();
                    let unit = if count == 1 { tr("macchina") } else { tr("macchine") };
                    let mut head = egui::text::LayoutJob::default();
                    head.append(&count.to_string(), 0.0, egui::TextFormat::simple(duck::display(duck::VALUE), p.accent_text));
                    head.append(unit, duck::GAP, egui::TextFormat {
                        line_height: Some(48.0),
                        ..egui::TextFormat::simple(duck::display(duck::UNIT), p.label)
                    });
                    ui.add(egui::Label::new(head).wrap());
                    ui.label(tr("Eseguire questo comando?"));
                    let tall = ctx.content_rect().height();
                    duck::code(ui, p, command, true, tall * 0.25);
                    pics::panel(ui, p, |ui| {
                    ScrollArea::vertical().id_salt("destinatari").max_height(tall * 0.25).show(ui, |ui| {
                        ui.spacing_mut().item_spacing.y = duck::GAP;
                        for target in targets.iter() {
                            let (name, place) = target.label.split_once(" · ").unwrap_or((&target.label, ""));
                            let (r, resp) = ui.allocate_exact_size(vec2(ui.available_width(), 32.0), Sense::hover());
                            resp.widget_info(|| egui::WidgetInfo::selected(egui::Role::Label, true, target.selected, &target.label));
                            let c = if target.selected { p.label } else { p.label_3 };
                            if target.selected {
                                duck::mark(ui, r.left_center() + vec2(12.0, 0.0), 6.0, p.accent);
                            } else {
                                panes::cross(ui, r.left_center() + vec2(12.0, 0.0), 2.75, c);
                            }
                            let g = duck::line(ui, name, duck::BODY, c, r.width() * 0.45);
                            let x = r.left() + 24.0 + g.size().x + 8.0;
                            ui.painter().galley(egui::pos2(r.left() + 24.0, r.center().y - g.size().y / 2.0), g, c);
                            let g = duck::line(ui, place, duck::NOTE, p.label_2, r.right() - x);
                            ui.painter().galley(egui::pos2(x, r.center().y - g.size().y / 2.0), g, p.label_2);
                        }
                    });
                    });
                    if crate::capture::risky(command) && self.set.warn_risky {
                        duck::warning(ui, p, tr("Questo comando può cancellare dati o spegnere le macchine, e parte su tutte insieme."));
                        duck::check(ui, p, mute, tr("Non chiedere più per i comandi rischiosi"));
                    }
                    pics::foot(ui, p, |ui| {
                        if duck::danger(ui, p, tr("Esegui su tutte")).clicked() {
                            keep = false;
                            if *mute {
                                self.set.warn_risky = false;
                                self.save_settings();
                            }
                            self.broadcast(*tab, command, targets);
                        }
                        if duck::soft(ui, tr("Annulla")).clicked() {
                            keep = false;
                        }
                    });
                }
                Dialog::Icon { of, filter, focus } => {
                    let title = match of {
                        Whose::Tab(_) | Whose::Form => tr("Icona della scheda").to_owned(),
                        Whose::Group(g) => tf!("Icona del gruppo {}", g),
                    };
                    pics::hero(ui, p, Art::Look, &title, "");
                    if matches!(of, Whose::Group(_)) && !matches!(self.safe, Safe::Open(_)) {
                        duck::caption(ui, p, tr("Senza una cassaforte aperta vale fino alla chiusura di DuckTerm."));
                    }
                    let r = ui.add(duck::field(filter).hint_text(tr("Cerca: ubuntu, cisco, database…")).desired_width(f32::INFINITY));
                    if std::mem::take(focus) {
                        r.request_focus();
                    }
                    let now = match of {
                        Whose::Group(g) => self.group_icons().get(g).cloned(),
                        Whose::Tab(tab) => self.tabs.iter().find(|t| t.id == *tab).map(|t| match &t.page {
                            Page::Term(t) => t.s.profile.icon.clone(),
                            Page::Group(_) | Page::Start => String::new(),
                        }),
                        Whose::Form => Some(self.form.p.icon.clone()),
                    };
                    let mut pick = glyphs::pick(ui, p, filter, &now.unwrap_or_default(), 336.0);
                    pics::foot(ui, p, |ui| {
                        if duck::soft(ui, tr("Annulla")).clicked() {
                            keep = false;
                        }
                        if duck::soft(ui, if matches!(of, Whose::Group(_)) { tr("Automatica") } else { tr("Nessuna icona") }).clicked() {
                            pick = Some("");
                        }
                    });
                    if let Some(id) = pick {
                        keep = false;
                        match of {
                            Whose::Tab(tab) => self.set_icon(*tab, id),
                            Whose::Group(g) => self.set_group_icon(g, id),
                            Whose::Form => self.form.p.icon = id.into(),
                        }
                    }
                }
                Dialog::Disconnect(name) => {
                    pics::hero(ui, p, Art::Close, tr("Disconnettere con un comando in corso?"), tr("Il comando si interrompe a metà sulle macchine che non hanno finito, a meno che non giri in tmux o screen."));
                    pics::foot(ui, p, |ui| {
                        if duck::danger(ui, p, tr("Disconnetti")).clicked() {
                            keep = false;
                            self.disconnect_group(name);
                        }
                        if duck::soft(ui, tr("Annulla")).clicked() {
                            keep = false;
                        }
                    });
                }
                Dialog::NewGroup { tab, name, focus } => {
                    pics::hero(ui, p, Art::Groups, tr("Gruppo della sessione"), tr("Nome, nuovo o esistente. Se la connessione è salvata, resta in questo gruppo."));
                    let r = ui.add(duck::field(name).hint_text(tr("Switch di accesso")).desired_width(f32::INFINITY));
                    if std::mem::take(focus) {
                        r.request_focus();
                    }
                    let enter = r.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter));
                    pics::foot(ui, p, |ui| {
                        if (duck::primary(ui, p, tr("Aggiungi")).clicked() || enter) && !name.trim().is_empty() {
                            keep = false;
                            self.set_group(*tab, name.trim());
                        }
                        if duck::soft(ui, tr("Annulla")).clicked() {
                            keep = false;
                        }
                    });
                }
                Dialog::Update { version, admin } => {
                    let state = self.updater.state();
                    let offer = matches!(state, State::Offer(_));
                    let trial = matches!(state, State::Offer(v) | State::Ready(v, ..) if self.updater.on_trial(v));
                    let phone = cfg!(target_os = "android") || offer && !trial;
                    pics::hero(ui, p, Art::Updates, &if phone { tf!("C'è DuckTerm {}", version) } else { tf!("DuckTerm {} è pronto", version) }, "");
                    let open = self.tabs.iter().filter(|t| matches!(&t.page, Page::Term(x) if x.s.shared.status() == Status::Open)).count();
                    if open > 0 {
                        pics::say(ui, p, &if phone { tf!("Installandola si chiudono le sessioni aperte ({}), con ciò che sta girando.", open) } else { tf!("Riavviando si chiudono le sessioni aperte ({}), con ciò che sta girando.", open) });
                    }
                    if phone && matches!(self.updater.state(), State::Ready(..)) {
                        pics::say(ui, p, tr("Nel frattempo hai aperto altre sessioni."));
                    }
                    if phone && self.copying() {
                        pics::say(ui, p, tr("Le copie in corso finiscono, poi parte l'installazione."));
                    }
                    duck::caption(ui, p, if trial { tr("Questa versione l'altra volta non è partita. Se succede ancora, torna quella di prima.") } else if phone { tr("La scarica, ne controlla la firma e la installa sopra a questa: connessioni e cassaforte restano. Alla fine DuckTerm si chiude, e lo riapri tu. Android può chiederti una conferma.") } else if *admin { tr("È un pacchetto di sistema: chiederà la password di amministratore.") } else { tr("Se aspetti, si installa da solo quando chiudi DuckTerm.") });
                    pics::foot(ui, p, |ui| {
                        if phone || offer {
                            if duck::primary(ui, p, tr("Aggiorna")).clicked() {
                                keep = false;
                                self.agree_update();
                                self.updater.fetch(ctx);
                            }
                        } else if duck::primary(ui, p, tr("Riavvia ora")).clicked() {
                            keep = false;
                            // La password si chiede con la finestra ancora aperta: annullando non si perde nulla.
                            let ok = match self.updater.state() {
                                State::Ready(v, how @ How::Deb(_), next) => match update::apply(&how, &next) {
                                    Ok(_) => {
                                        self.updater.installed(v);
                                        // Si apre la nuova quando questa ha finito di salvare.
                                        self.reopen = Some(how);
                                        true
                                    }
                                    Err(e) => {
                                        self.info(tr("Aggiornamento non installato"), e);
                                        false
                                    }
                                },
                                _ => {
                                    self.restart = true;
                                    true
                                }
                            };
                            if ok {
                                ctx.send_viewport_cmd(ViewportCommand::Close);
                            }
                        }
                        if duck::soft(ui, tr("Più tardi")).clicked() {
                            keep = false;
                        }
                    });
                }
                Dialog::Remove { at, dir, entries, forever } => {
                    let one = entries.len() == 1;
                    pics::hero(ui, p, Art::Delete, &if one { tf!("Eliminare «{}»?", entries[0].name) } else { tf!("Eliminare {} elementi?", entries.len()) }, dir);
                    let here = matches!(at.end, crate::files::Machine::Here(_));
                    let file = one && !entries[0].dir;
                    pics::say(ui, p, if !*forever && here {
                        tr("Gli elementi andranno nel cestino. Puoi annullare per 6 secondi.")
                    } else if !*forever {
                        tr("Dopo 6 secondi i file remoti e il contenuto delle cartelle verranno eliminati senza cestino.")
                    } else if file && here {
                        tr("Sparisce da questo computer. Non passa dal cestino.")
                    } else if file {
                        tr("Sparisce dalla macchina remota. Non c'è un cestino.")
                    } else if here {
                        tr("Spariscono da questo computer, le cartelle con tutto il contenuto. Non passano dal cestino.")
                    } else if entries.iter().any(|e| e.dir && !e.link) {
                        tr("Spariscono dalla macchina remota, le cartelle con tutto il contenuto. Non c'è un cestino.")
                    } else {
                        tr("Spariscono dalla macchina remota. Non c'è un cestino.")
                    });
                    pics::foot(ui, p, |ui| {
                        if duck::danger(ui, p, tr("Elimina")).clicked() || ui.input(|i| i.key_pressed(Key::Enter)) {
                            keep = false;
                            if *forever {
                                at.remove(std::mem::take(dir), std::mem::take(entries));
                            } else {
                                at.discard(std::mem::take(dir), std::mem::take(entries));
                            }
                        }
                        if duck::soft(ui, tr("Annulla")).clicked() {
                            keep = false;
                        }
                    });
                }
                Dialog::Imported(parts) => keep = parts.show(ui, p, &self.set),
                Dialog::Info { art, title, text, counts } => {
                    pics::hero(ui, p, *art, title, "");
                    if let Some([new, replaced, kept]) = counts {
                        pics::tally(ui, p, &[(*new, tr("Nuove")), (*replaced, tr("Sostituite")), (*kept, tr("Lasciate com'erano"))]);
                    }
                    if !text.is_empty() {
                        ScrollArea::vertical().max_height(ctx.content_rect().height() * 0.5).show(ui, |ui| pics::say(ui, p, text));
                    }
                    pics::foot(ui, p, |ui| {
                        if duck::primary(ui, p, tr("Va bene")).clicked() || ui.input(|i| i.key_pressed(Key::Enter)) {
                            keep = false;
                        }
                    });
                }
            }
        }));
        if keep && !r.should_close() {
            // Un'azione può aver aperto un dialogo nuovo: quello ha la precedenza.
            self.dialog.get_or_insert(d);
        } else {
            // Lasciata a metà: più tardi non si importa da sé.
            if matches!(d, Dialog::Create { .. }) && keep {
                self.bring = false;
            }
            if matches!(
                d,
                Dialog::Close {
                    target: Closing::App,
                    ..
                }
            ) && !self.leaving
            {
                self.stay_open();
            }
            self.grab = true;
        }
    }

    /// Le sessioni che una chiusura porta via, con un segno su quelle che stanno lavorando.
    fn going(&self, ui: &mut Ui, p: &Palette, target: &Closing) {
        let among = |id: u64| match target {
            Closing::Pane(x) => *x == id,
            Closing::Window(x) => self.wins.iter().any(|w| w.id == *x && w.root.has(id)),
            Closing::App => true,
        };
        let list: Vec<_> = self.tabs.iter().filter(|t| among(t.id)).filter_map(|t| match &t.page {
            Page::Term(x) if x.s.shared.status() == Status::Open && (x.s.profile.kind != Kind::Local || Self::at_risk(t)) => Some((&x.s.profile, Self::at_risk(t))),
            _ => None,
        }).collect();
        if list.is_empty() {
            return;
        }
        pics::panel(ui, p, |ui| {
            ScrollArea::vertical().id_salt("sessioni che si chiudono").max_height((ui.ctx().content_rect().height() * 0.35).min(192.0)).show(ui, |ui| {
                ui.spacing_mut().item_spacing.y = 0.0;
                for (q, busy) in list {
                    let (r, resp) = ui.allocate_exact_size(vec2(ui.available_width() - duck::GAP, 32.0), Sense::hover());
                    let name = q.title();
                    resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Label, true, &name));
                    let at = egui::Rect::from_center_size(r.left_center() + vec2(10.0, 0.0), egui::Vec2::splat(20.0));
                    if !glyphs::paint(ui, &q.icon, at) {
                        pics::art(ui, p, pics::kind(q.kind), at);
                    }
                    let (mut right, y) = (r.right(), r.center().y);
                    if busy {
                        let g = duck::line(ui, tr("in corso"), duck::NOTE, p.accent_text, 120.0);
                        right -= g.size().x;
                        ui.painter().galley(egui::pos2(right, y - g.size().y / 2.0), g, p.accent_text);
                        right -= 16.0;
                    }
                    let g = duck::line(ui, &name, duck::BODY, p.label, (right - r.left() - 32.0) * 0.6);
                    let x = r.left() + 32.0 + g.size().x + 12.0;
                    ui.painter().galley(egui::pos2(r.left() + 32.0, y - g.size().y / 2.0), g, p.label);
                    let place = if q.kind == Kind::Local { q.kind.label().to_string() } else { q.endpoint() };
                    if place != name {
                        let g = duck::line(ui, &place, duck::NOTE, p.label_2, (right - x).max(1.0));
                        ui.painter().galley(egui::pos2(x, y - g.size().y / 2.0), g, p.label_2);
                    }
                }
            });
        });
    }
}
