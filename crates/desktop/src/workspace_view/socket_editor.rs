use super::*;
use sockets::Socket;

#[cfg(test)]
pub fn available(ctrl: &Controller, slot: Slot) -> bool {
    ctrl.snapshot()
        .socket_plan(slot, &Catalog::new(ctrl.release()))
        .is_ok_and(|plan| plan.is_some())
}

/// Native inline worksheet for the selected item. Save changes explicitly;
/// the maximum exposed by the picker is a ceiling rather than observed sockets.
pub fn inline(ctrl: Controller, slot: Slot, after: Rc<dyn Fn()>) -> gtk::Box {
    let source = ctrl.snapshot();
    let body = vertical(8);
    body.set_widget_name("draft-item-inline-sockets");
    let Ok(Some(plan)) = source.socket_plan(slot, &Catalog::new(ctrl.release())) else {
        body.append(&note(
            "This slot has no equipped item with a pinned socket ceiling.",
        ));
        return body;
    };
    body.add_css_class("overview-inventory-panel");
    let title = label("Edit item sockets");
    title.add_css_class("title-3");
    body.append(&title);
    body.append(&note(&format!(
        "{} · pinned base ceiling: {}. This is not the number of sockets currently unlocked. Record the observed count or plan a different count.",
        plan.name, plan.limit,
    )));
    let item_id = plan.item_id;
    let active_set = source.weapon_view;
    let saved = Rc::new(RefCell::new(plan.sockets.clone()));
    let options = std::iter::once("Count not recorded".to_owned())
        .chain(
            (0..=plan.limit)
                .map(|n| format!("{n} recorded socket{}", if n == 1 { "" } else { "s" })),
        )
        .collect::<Vec<_>>();
    let counts =
        gtk::DropDown::from_strings(&options.iter().map(String::as_str).collect::<Vec<_>>());
    counts.set_widget_name("draft-item-socket-count");
    counts.update_property(&[gtk::accessible::Property::Label(
        "Recorded item socket count",
    )]);
    counts.set_selected(
        plan.sockets
            .as_ref()
            .map(|s| s.len() as u32 + 1)
            .unwrap_or(0),
    );
    body.append(&counts);
    let mut controls = Vec::new();
    for i in 0..plan.limit {
        let row = vertical(4);
        row.set_visible(counts.selected() > i as u32 + 1);
        row.append(&label(&format!("Socket {}", i + 1)));
        let current = plan.sockets.as_ref().and_then(|v| v.get(i));
        let choices = Rc::new(
            plan.choices
                .iter()
                .filter(|choice| {
                    !choice.existing_only
                        || current.and_then(Socket::id) == Some(choice.id.as_str())
                })
                .cloned()
                .collect::<Vec<_>>(),
        );
        let mut names = vec![
            "Empty socket".to_owned(),
            "Occupied · augment unknown".to_owned(),
        ];
        names.extend(choices.iter().map(|c| {
            format!(
                "{}{}{}",
                c.name,
                if c.existing_only {
                    " · existing only"
                } else {
                    ""
                },
                c.required_level
                    .map(|level| format!(" · requires level {level}"))
                    .unwrap_or_default()
            )
        }));
        let names = names.iter().map(String::as_str).collect::<Vec<_>>();
        let combo = gtk::DropDown::from_strings(&names);
        combo.set_enable_search(true);
        combo.set_expression(Some(gtk::PropertyExpression::new(
            gtk::StringObject::static_type(),
            gtk::Expression::NONE,
            "string",
        )));
        combo.update_property(&[gtk::accessible::Property::Label(
            "Search compatible augments",
        )]);
        combo.set_widget_name(&format!("draft-item-socket-position-{i}"));
        let selected = match plan.sockets.as_ref().and_then(|v| v.get(i)) {
            Some(Socket::Unknown) => 1,
            Some(Socket::Filled(id)) => choices
                .iter()
                .position(|choice| &choice.id == id)
                .map(|n| n as u32 + 2)
                .unwrap_or(1),
            _ => 0,
        };
        combo.set_selected(selected);
        row.append(&combo);
        let detail = vertical(4);
        row.append(&detail);
        body.append(&row);
        let repaint = {
            let (detail, choices) = (detail.downgrade(), choices.clone());
            move |combo: &gtk::DropDown| {
                let Some(detail) = detail.upgrade() else {
                    return;
                };
                let group = gtk::Box::new(gtk::Orientation::Horizontal, 8);
                if let Some(choice) = combo
                    .selected()
                    .checked_sub(2)
                    .and_then(|n| choices.get(n as usize))
                {
                    if let Some(icon) = choice
                        .art
                        .as_deref()
                        .and_then(|path| {
                            crate::catalog_art::picture_scaled(path, &choice.name, 28, 56)
                        })
                        .or_else(|| crate::equipment::socket_icon(&choice.id, 28))
                    {
                        group.append(&icon);
                    }
                    let lines = vertical(2);
                    if let Some(kind) = &choice.kind {
                        lines.append(&note(kind));
                    }
                    for line in &choice.lines {
                        lines.append(&note(line));
                    }
                    if !choice.bonded.is_empty() {
                        lines.append(&note(&format!(
                            "Bonded (not applied): {}",
                            choice.bonded.join(" · ")
                        )));
                    }
                    group.append(&lines);
                }
                replace(&detail, &group);
            }
        };
        repaint(&combo);
        combo.connect_selected_notify(repaint);
        controls.push((row.downgrade(), combo, choices));
    }
    let status = note("");
    {
        let previous = Cell::new(counts.selected());
        let updating = Cell::new(false);
        let rows = controls
            .iter()
            .map(|(row, combo, _)| (row.clone(), combo.downgrade()))
            .collect::<Vec<_>>();
        let msg = status.downgrade();
        counts.connect_selected_notify(move |n| {
            if updating.get() {
                return;
            }
            let selected = n.selected();
            let count = selected.saturating_sub(1) as usize;
            let old = previous.get().saturating_sub(1) as usize;
            if count < old
                && rows
                    .iter()
                    .skip(count)
                    .take(old - count)
                    .any(|(_, combo)| combo.upgrade().is_some_and(|c| c.selected() != 0))
            {
                if let Some(msg) = msg.upgrade() {
                    msg.set_text("Clear occupied sockets before reducing the recorded count.");
                }
                updating.set(true);
                n.set_selected(previous.get());
                updating.set(false);
                return;
            }
            previous.set(selected);
            if let Some(msg) = msg.upgrade() {
                msg.set_text("");
            }
            for (i, (row, _)) in rows.iter().enumerate() {
                if let Some(row) = row.upgrade() {
                    row.set_visible(i < count);
                }
            }
        });
    }
    body.append(&status);
    let save = gtk::Button::with_label("Save item sockets");
    save.set_halign(gtk::Align::Start);
    save.set_widget_name("draft-item-socket-save");
    save.add_css_class("suggested-action");
    body.append(&save);
    body.append(&note("Only verified, level-eligible ordinary effects are included. Extra, bonded and unsupported effects are shown without guessing."));
    save.connect_clicked(move |_| {
        let selected = counts.selected();
        if selected == gtk::INVALID_LIST_POSITION {
            return;
        }
        let count = selected.saturating_sub(1) as usize;
        let sockets = (selected != 0).then(|| {
            controls
                .iter()
                .take(count)
                .map(|(_, choice, choices)| match choice.selected() {
                    0 => Socket::Empty,
                    1 => Socket::Unknown,
                    n => choices
                        .get(n as usize - 2)
                        .map(|c| Socket::Filled(c.id.clone()))
                        .unwrap_or(Socket::Unknown),
                })
                .collect()
        });
        let current = ctrl.snapshot();
        if (matches!(slot, Slot::MainHand | Slot::OffHand) && current.weapon_view != active_set)
            || current
                .socket_plan(slot, &Catalog::new(ctrl.release()))
                .ok()
                .flatten()
                .is_none_or(|p| p.item_id != item_id || p.sockets != *saved.borrow())
        {
            status.set_text("The selected item or socket record changed. Reopen this item.");
            return;
        }
        if *saved.borrow() == sockets {
            status.set_text("This socket record is already saved.");
            after();
            return;
        }
        match ctrl.edit(|w, catalog| w.set_item_sockets(slot, sockets.clone(), catalog)) {
            Ok(()) => {
                saved.replace(sockets);
                status.set_text("Saved to this item.");
                after();
            }
            Err(e) => status.set_text(&e.to_string()),
        }
    });
    body
}

#[cfg(test)]
pub fn present(host: &gtk::Window, ctrl: Controller, slot: Slot, after: Rc<dyn Fn()>) {
    if !available(&ctrl, slot) {
        return;
    }
    let dlg = gtk::Window::builder()
        .title("Edit item sockets")
        .transient_for(host)
        .modal(true)
        .default_width(510)
        .default_height(550)
        .build();
    dlg.add_css_class("planner-app");
    dlg.set_widget_name("draft-item-socket-editor");
    let body = content();
    let weak = dlg.downgrade();
    body.append(&inline(
        ctrl,
        slot,
        Rc::new(move || {
            if let Some(d) = weak.upgrade() {
                d.close();
            }
            after();
        }),
    ));
    let cancel = gtk::Button::with_label("Cancel");
    cancel.set_halign(gtk::Align::Start);
    let weak = dlg.downgrade();
    cancel.connect_clicked(move |_| {
        if let Some(d) = weak.upgrade() {
            d.close();
        }
    });
    body.append(&cancel);
    dlg.set_child(Some(&scrolled(&body)));
    let weak = dlg.downgrade();
    let escape = gtk::EventControllerKey::new();
    escape.connect_key_pressed(move |_, key, _, _| {
        if key == gtk::gdk::Key::Escape {
            if let Some(d) = weak.upgrade() {
                d.close();
            }
            return gtk::glib::Propagation::Stop;
        }
        gtk::glib::Propagation::Proceed
    });
    dlg.add_controller(escape);
    dlg.present();
}

#[cfg(test)]
mod tests {
    use super::*;
    fn find(w: &gtk::Widget, name: &str) -> Option<gtk::Widget> {
        if w.widget_name() == name {
            return Some(w.clone());
        }
        let mut next = w.first_child();
        while let Some(w) = next {
            if let Some(found) = find(&w, name) {
                return Some(found);
            }
            next = w.next_sibling();
        }
        None
    }

    #[test]
    #[ignore = "requires a local GTK display"]
    fn native_inline_runeforged_socket_count_is_not_an_unlock_and_keeps_filled_rows() {
        gtk::init().unwrap();
        let db = Rc::new(Store::memory().unwrap());
        let build = db.create("Inline socket QA", "Witch", "", false).unwrap();
        let release = catalog::default_release();
        let ctrl = Controller::open(&build, &release, db.clone(), Rc::new(|_| {})).unwrap();
        ctrl.edit(|w, c| {
            w.equip_base(
                Slot::Gloves,
                Some("Metadata/Items/Armours/Gloves/FourGlovesStrDex1Verisium"),
                c,
            )
        })
        .unwrap();
        let win = gtk::Window::builder()
            .default_width(680)
            .default_height(590)
            .build();
        let panel = inline(ctrl.clone(), Slot::Gloves, Rc::new(|| {}));
        win.set_child(Some(&scrolled(&panel)));
        win.present();
        let count = find(panel.upcast_ref(), "draft-item-socket-count")
            .unwrap()
            .downcast::<gtk::DropDown>()
            .unwrap();
        assert_eq!(count.model().unwrap().n_items(), 5);
        assert_eq!(count.selected(), 0);
        count.set_selected(4);
        let third = find(panel.upcast_ref(), "draft-item-socket-position-2")
            .unwrap()
            .downcast::<gtk::DropDown>()
            .unwrap();
        assert!(third.property::<bool>("enable-search"));
        let model = third.model().unwrap();
        let rune = (2..model.n_items())
            .find(|&i| {
                model
                    .item(i)
                    .and_downcast::<gtk::StringObject>()
                    .is_some_and(|s| s.string().starts_with("Greater Glacial Rune"))
            })
            .unwrap();
        third.set_selected(rune);
        count.set_selected(3);
        assert_eq!(
            count.selected(),
            4,
            "cannot silently remove a filled socket"
        );
        let save = find(panel.upcast_ref(), "draft-item-socket-save")
            .unwrap()
            .downcast::<gtk::Button>()
            .unwrap();
        save.emit_clicked();
        let get = || {
            db.load_workspace(build.id, &release)
                .unwrap()
                .unwrap()
                .1
                .socket_plan(Slot::Gloves, &Catalog::new(&release))
                .unwrap()
                .unwrap()
                .sockets
        };
        assert_eq!(get().unwrap()[2], Socket::Filled("RuneColdGreater".into()));
        third.set_selected(0);
        count.set_selected(1);
        save.emit_clicked();
        assert_eq!(get(), Some(vec![]));
        count.set_selected(0);
        save.emit_clicked();
        assert_eq!(get(), None);
        win.close();
    }

    #[test]
    #[ignore = "requires a local GTK display"]
    fn native_resource_socket_editor_updates_mana_and_reservation_across_classes() {
        use crate::workspace_view::{draft_character, draft_overview};
        const BRUTE: &str = "Metadata/Items/Gems/SkillGemSkeletalBrute";
        const BODY: &str = "Metadata/Items/Armours/BodyArmours/FourBodyInt8Endgame";
        const HELMET: &str = "Metadata/Items/Armours/Helmets/FourHelmetInt8Endgame";
        const SCEPTRE: &str = "Metadata/Items/Weapons/OneHandWeapons/Sceptres/FourSceptre8";
        gtk::init().unwrap();
        let db = Rc::new(Store::memory().unwrap());
        let release = catalog::default_release();
        let win = gtk::Window::builder()
            .default_width(850)
            .default_height(720)
            .build();
        crate::build_view::install_theme(&win);
        win.present();
        let select = |ctrl: &Controller, slot: Slot, name: &str| {
            present(&win, ctrl.clone(), slot, Rc::new(|| {}));
            let dlg = gtk::Window::list_toplevels()
                .into_iter()
                .find(|window| {
                    window.widget_name() == "draft-item-socket-editor" && window.is_visible()
                })
                .unwrap();
            let dropdown = |id| find(&dlg, id).unwrap().downcast::<gtk::DropDown>().unwrap();
            dropdown("draft-item-socket-count").set_selected(2); // one recorded socket
            let choice = dropdown("draft-item-socket-position-0");
            let model = choice.model().unwrap();
            let option = (0..model.n_items())
                .find(|&i| {
                    model
                        .item(i)
                        .and_downcast::<gtk::StringObject>()
                        .is_some_and(|s| s.string().starts_with(name))
                })
                .unwrap();
            choice.set_selected(option);
            find(&dlg, "draft-item-socket-save")
                .unwrap()
                .downcast::<gtk::Button>()
                .unwrap()
                .emit_clicked();
            assert!(!dlg.is_visible());
        };
        fn shows(w: &gtk::Widget, literal: &str) -> bool {
            if w.downcast_ref::<gtk::Label>()
                .is_some_and(|label| label.label() == literal)
            {
                return true;
            }
            let mut child = w.first_child();
            while let Some(w) = child {
                if shows(&w, literal) {
                    return true;
                }
                child = w.next_sibling();
            }
            false
        }
        for class in ["Sorceress", "Monk"] {
            let build = db.create(class, class, "", false).unwrap();
            let ctrl = Controller::open(&build, &release, db.clone(), Rc::new(|_| {})).unwrap();
            ctrl.edit(|w, c| {
                w.level = Some(90);
                w.equip_base(Slot::Body, Some(BODY), c)?;
                w.equip_base(Slot::Helmet, Some(HELMET), c)?;
                w.equip_base(Slot::OffHand, Some(SCEPTRE), c)?;
                w.place_skill(0, BRUTE, c)?;
                w.set_planned_gem_level(0, Some(20), c)?;
                w.record_reservation(1, BRUTE, Some(2), c)?;
                Ok(())
            })
            .unwrap();
            let (before, budget) = draft_character(&build, &ctrl, Some(1)).unwrap();
            assert_eq!(budget.known_reserved, Some(96.));
            select(&ctrl, Slot::Body, "Greater Inspiration Rune");
            select(&ctrl, Slot::Helmet, "Idol of Ralakesh");
            let (after, budget) = draft_character(&build, &ctrl, Some(1)).unwrap();
            assert_eq!(after.known_mana, before.known_mana);
            assert_eq!(
                after.known_mana_regen,
                Some(
                    ((0.04 * before.known_mana.unwrap() as f64 * 1.18 + 1e-8) * 10.).round() / 10.
                )
            );
            assert_eq!(budget.known_reserved, Some(88.));
            assert_eq!(budget.available, Some(12.));
            select(&ctrl, Slot::OffHand, "Rabbit Idol");
            let (rabbit_sheet, rabbit_budget) = draft_character(&build, &ctrl, Some(1)).unwrap();
            assert_eq!(rabbit_sheet.spirit_pool, Some(115.));
            assert_eq!(rabbit_budget.known_reserved, Some(88.));
            assert_eq!(rabbit_budget.available, Some(27.));
            assert!(
                rabbit_sheet
                    .sources
                    .iter()
                    .any(|source| source.contains("+15% local Spirit · Rabbit Idol · socket 1"))
            );

            let sheet = draft_overview::known_sheet(&build, &ctrl);
            assert!(shows(
                sheet.upcast_ref(),
                &format!("{:.1}/s", after.known_mana_regen.unwrap())
            ));
            assert!(shows(sheet.upcast_ref(), "115"));
            assert!(shows(sheet.upcast_ref(), "27"));
            let bytes = db.export_backup(build.id).unwrap();
            let fresh = Store::memory().unwrap();
            let restored = fresh.import_backup_at(&bytes, &release).unwrap();
            assert_eq!(
                fresh
                    .load_workspace(restored.id, &release)
                    .unwrap()
                    .unwrap()
                    .1,
                ctrl.snapshot()
            );
        }
        win.close();
    }

    #[test]
    #[ignore = "requires a local GTK display"]
    fn native_fresh_item_socket_editor_saves_exact_ordinary_augment() {
        gtk::init().unwrap();
        let db = Rc::new(Store::memory().unwrap());
        let build = db.create("Socket QA", "Witch", "", false).unwrap();
        let release = catalog::default_release();
        let ctrl = Controller::open(&build, &release, db.clone(), Rc::new(|_| {})).unwrap();
        ctrl.edit(|w, c| {
            w.equip_base(
                Slot::Body,
                Some("Metadata/Items/Armours/BodyArmours/FourBodyInt8Endgame"),
                c,
            )
        })
        .unwrap();
        assert!(available(&ctrl, Slot::Body));
        assert!(!available(&ctrl, Slot::RingLeft));
        let win = gtk::Window::builder()
            .default_width(700)
            .default_height(520)
            .build();
        crate::build_view::install_theme(&win);
        win.present();
        present(&win, ctrl.clone(), Slot::Body, Rc::new(|| {}));
        let dlg = gtk::Window::list_toplevels()
            .into_iter()
            .find(|window| {
                window.widget_name() == "draft-item-socket-editor" && window.is_visible()
            })
            .unwrap();
        let count = find(&dlg, "draft-item-socket-count")
            .unwrap()
            .downcast::<gtk::DropDown>()
            .unwrap();
        assert_eq!(count.selected(), 0);
        count.set_selected(3);
        let combo = find(&dlg, "draft-item-socket-position-0")
            .unwrap()
            .downcast::<gtk::DropDown>()
            .unwrap();
        let model = combo.model().unwrap();
        let desert = (0..model.n_items())
            .find(|&i| {
                model
                    .item(i)
                    .and_downcast::<gtk::StringObject>()
                    .is_some_and(|s| s.string().starts_with("Greater Desert Rune"))
            })
            .unwrap();
        combo.set_selected(desert);
        let second = find(&dlg, "draft-item-socket-position-1")
            .unwrap()
            .downcast::<gtk::DropDown>()
            .unwrap();
        second.set_selected(1);
        find(&dlg, "draft-item-socket-save")
            .unwrap()
            .downcast::<gtk::Button>()
            .unwrap()
            .emit_clicked();
        assert!(!dlg.is_visible());
        let (_, workspace) = db.load_workspace(build.id, &release).unwrap().unwrap();
        let plan = workspace
            .socket_plan(Slot::Body, &Catalog::new(&release))
            .unwrap()
            .unwrap();
        assert_eq!(
            plan.sockets,
            Some(vec![
                Socket::Filled("RuneFireGreater".into()),
                Socket::Unknown
            ])
        );
        let row = workspace
            .items(&release)
            .into_iter()
            .find(|item| item["slot"] == "body")
            .unwrap();
        assert_eq!(
            row["socket_details"][0]["effects"][0],
            "+18% to Fire Resistance"
        );
        assert!(row["socket_stats"].as_array().unwrap().is_empty()); // no character level recorded
        win.close();
    }
}
