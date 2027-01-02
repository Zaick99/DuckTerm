use super::*;

#[test]
fn remote_directories_and_bulk_removals_need_confirmation() {
    let mut e = Entry {
        name: "lab".into(),
        dir: false,
        link: false,
        size: 0,
        odd: false,
        mode: None,
        mtime: None,
    };
    assert!(!confirm_removal(false, false, std::slice::from_ref(&e)));
    assert!(confirm_removal(true, true, std::slice::from_ref(&e)));
    assert!(confirm_removal(true, false, &[e.clone(), e.clone()]));
    e.dir = true;
    assert!(confirm_removal(false, false, &[e]));
}

#[test]
fn separate_drawers_do_not_share_keyboard_focus() {
    let a = Drawer::default().folder(7, None);
    let b = Drawer::default().folder(8, None);
    assert_ne!(list_id(a.id), list_id(b.id));
}

#[test]
fn click_then_copy_uses_the_clicked_pane() {
    let ctx = egui::Context::default();
    let (_, shared) = crate::term::new(&ctx, 50, crate::schemes::pick("", true));
    let host = Host {
        id: 8,
        name: "lab".into(),
        machine: Some(Machine::Here(shared.clone())),
        shared: shared.clone(),
        places: vec![],
    };
    let b = Browser::new(Machine::Here(shared.clone()), shared);
    let mut folders = [1, 2].map(|id| Folder {
        id,
        on: host.id,
        was: format!("/lab{id}"),
        ..Default::default()
    });
    let list = ["alpha", "beta"].map(|n| Entry {
        name: n.into(),
        dir: false,
        link: false,
        size: 2,
        odd: false,
        mode: None,
        mtime: None,
    });
    let tiles = std::cell::Cell::new(false);
    let mut frame = |events: Vec<Event>| {
        let mut out = vec![];
        ctx.run_ui(
            egui::RawInput {
                events,
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(900.0, 400.0))),
                ..Default::default()
            },
            |ui| {
                for (i, f) in folders.iter_mut().enumerate() {
                    let mut d = Desk {
                        hosts: &[],
                        many: false,
                        hidden: &mut false,
                        tiles: &mut tiles.get(),
                        moving: &mut None,
                        moved: &mut String::new(),
                        recent: &[],
                        done: &Done::default(),
                        keys: &mut false,
                        out: &mut out,
                        steps: &mut vec![],
                        spots: &mut vec![],
                    };
                    let body = Rect::from_min_size(
                        pos2(10.0 + 420.0 * i as f32, 10.0),
                        vec2(400.0, 250.0),
                    );
                    let ready = ui.memory(|m| m.has_focus(list_id(f.id)));
                    f.keyboard(ui, &mut d, &b, &host, &list, &[0, 1], body, ready);
                    f.rows(
                        ui,
                        &duck::palette(true),
                        &mut d,
                        &b,
                        &host,
                        &list,
                        &[0, 1],
                        body,
                    );
                }
            },
        )
        .textures_delta
        .clear();
        out.into_iter()
            .filter_map(|a| {
                if let Ask::Clip(id, paths, cut) = a {
                    Some((id, paths, cut))
                } else {
                    None
                }
            })
            .collect::<Vec<_>>()
    };
    frame(vec![]);
    // Selezione a rettangolo dal margine della prima riga alla seconda.
    let drag = |pos, pressed| Event::PointerButton {
        pos,
        button: egui::PointerButton::Primary,
        pressed,
        modifiers: Modifiers::NONE,
    };
    let a = pos2(320.0, 40.0);
    let z = pos2(270.0, 40.0 + ROW);
    frame(vec![Event::PointerMoved(a), drag(a, true)]);
    frame(vec![Event::PointerMoved(z)]);
    frame(vec![]);
    frame(vec![drag(z, false)]);
    assert_eq!(
        frame(vec![Event::Copy]),
        vec![(8, vec!["/lab1/alpha".into(), "/lab1/beta".into()], false)]
    );
    // Le caselle aggiungono e tolgono una alla volta; il nome e lo spazio vuoto lasciano il resto.
    let mut click = |x: f32, y: f32| {
        let pos = pos2(x, y);
        frame(vec![Event::PointerMoved(pos), drag(pos, true)]);
        frame(vec![drag(pos, false)]);
        frame(vec![]);
        frame(vec![Event::Copy]).pop().map(|c| c.1).unwrap_or_default()
    };
    let (box_x, name_x, first, second) = (26.0, 80.0, 40.0, 40.0 + ROW);
    assert!(click(name_x, 200.0).is_empty(), "lo spazio vuoto deseleziona");
    assert_eq!(click(box_x, first), ["/lab1/alpha"]);
    assert_eq!(click(box_x, second), ["/lab1/alpha", "/lab1/beta"]);
    assert_eq!(click(box_x, first), ["/lab1/beta"]);
    assert_eq!(click(box_x, first), ["/lab1/alpha", "/lab1/beta"]);
    assert_eq!(click(name_x, second), ["/lab1/beta"], "il nome lascia solo il suo");
    assert_eq!(click(box_x, first), ["/lab1/alpha", "/lab1/beta"]);
    assert!(click(name_x, 200.0).is_empty(), "e toglie tutte le spunte");
    for (x, y, expected) in [
        (80.0, 40.0, "/lab1/alpha"),
        (510.0, 40.0 + ROW, "/lab2/beta"),
    ] {
        let pos = pos2(x, y);
        let button = |pressed| Event::PointerButton {
            pos,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: Modifiers::NONE,
        };
        frame(vec![Event::PointerMoved(pos), button(true)]);
        frame(vec![button(false)]);
        frame(vec![]);
        assert_eq!(
            frame(vec![Event::Copy]),
            vec![(8, vec![String::from(expected)], false)]
        );
        let ctrl = |key| Event::Key {
            key,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: Modifiers::CTRL,
        };
        assert_eq!(
            frame(vec![ctrl(Key::C)]),
            vec![(8, vec![String::from(expected)], false)]
        );
        assert_eq!(
            frame(vec![Event::Cut]),
            vec![(8, vec![String::from(expected)], true)]
        );
        assert_eq!(
            frame(vec![ctrl(Key::X)]),
            vec![(8, vec![String::from(expected)], true)]
        );
    }
    // Affiancate: il clic sceglie la casella, Ctrl aggiunge, il riquadro prende solo le colonne toccate,
    // e le frecce di lato scorrono la fila. Nessuna casella da spuntare: l'angolo è come il resto.
    tiles.set(true);
    frame(vec![]);
    let copied = |c: Vec<(u64, Vec<String>, bool)>| c.into_iter().next().map(|c| c.1).unwrap_or_default();
    let button = |pos, pressed, modifiers| Event::PointerButton { pos, button: egui::PointerButton::Primary, pressed, modifiers };
    let (one, two) = (pos2(62.0, 50.0), pos2(158.0, 50.0));
    for (at, m, want) in [
        (one, Modifiers::NONE, vec!["/lab1/alpha"]),
        (two, Modifiers::NONE, vec!["/lab1/beta"]),
        (pos2(22.0, 70.0), Modifiers::NONE, vec!["/lab1/alpha"]),
        (two, Modifiers::CTRL, vec!["/lab1/alpha", "/lab1/beta"]),
        (one, Modifiers::NONE, vec!["/lab1/alpha"]),
    ] {
        frame(vec![Event::ModifiersChanged(m), Event::PointerMoved(at), button(at, true, m)]);
        frame(vec![button(at, false, m)]);
        frame(vec![Event::ModifiersChanged(Modifiers::NONE)]);
        assert_eq!(copied(frame(vec![Event::Copy])), want, "{at:?}");
    }
    let key = |key| Event::Key { key, physical_key: None, pressed: true, repeat: false, modifiers: Modifiers::NONE };
    frame(vec![key(Key::ArrowRight)]);
    assert_eq!(copied(frame(vec![Event::Copy])), ["/lab1/beta"]);
    frame(vec![key(Key::ArrowDown)]);
    assert_eq!(copied(frame(vec![Event::Copy])), ["/lab1/beta"], "sotto non c'è niente");
    let (a, z) = (pos2(330.0, 200.0), pos2(150.0, 60.0));
    frame(vec![Event::PointerMoved(a), button(a, true, Modifiers::NONE)]);
    frame(vec![Event::PointerMoved(z)]);
    frame(vec![]);
    frame(vec![button(z, false, Modifiers::NONE)]);
    assert_eq!(copied(frame(vec![Event::Copy])), ["/lab1/beta"]);
}

#[test]
fn every_tile_is_as_wide_and_as_far_as_the_others() {
    // Nel pannello com'è di solito, e in uno un po' più stretto, sono quattro per fila.
    assert_eq!([240.0, 318.0].map(|room| Lay::of(room, true).cols), [4, 4]);
    for room in [200.0, 311.0, 640.0, 977.0] {
        let lay = Lay::of(room, true);
        let all: Vec<Rect> = (0..lay.cols * 2).map(|n| Lay::face(lay.at(n))).collect();
        assert!(all.iter().all(|r| (r.size() - all[0].size()).length() < 0.01));
        for w in all[..lay.cols].windows(2) {
            assert!((w[1].left() - w[0].left() - lay.size.x).abs() < 0.01);
        }
        assert_eq!(all[lay.cols].top() - all[0].top(), TILE.y);
    }
}

#[test]
fn chosen_icons_stay_readable_with_every_accent() {
    let part = |c: u8| { let c = f32::from(c) / 255.0; if c <= 0.04045 { c / 12.92 } else { ((c + 0.055) / 1.055).powf(2.4) } };
    for id in 0..9 {
        for dark in [true, false] {
            let p = duck::palette_for(dark, id);
            let c = picked(&p);
            assert_eq!(c.r(), c.g());
            assert_eq!(c.g(), c.b());
            let light = |x: egui::Color32| 0.2126 * part(x.r()) + 0.7152 * part(x.g()) + 0.0722 * part(x.b());
            for ink in [p.label, p.label_2] {
                let (a, b) = (light(ink), light(c));
                assert!((a.max(b) + 0.05) / (a.min(b) + 0.05) >= 4.5, "{id} {dark} {c:?}");
            }
        }
    }
}
