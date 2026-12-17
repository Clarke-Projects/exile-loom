use super::*;
use sockets::Socket;

pub fn available(ctrl: &Controller, slot: Slot) -> bool {
    ctrl.snapshot()
        .socket_plan(slot, &Catalog::new(ctrl.release()))
        .is_ok_and(|plan| plan.is_some())
}

/// Plan the ordinary item exactly as observed/selected. There is deliberately
/// no Artificer's Orb simulation; the explicit number is part of the record.
pub fn present(host: &gtk::Window, ctrl: Controller, slot: Slot, after: Rc<dyn Fn()>) {
    let source = ctrl.snapshot();
    let Ok(Some(plan)) = source.socket_plan(slot, &Catalog::new(ctrl.release())) else {
        return;
    };
    let dlg = gtk::Window::builder()
        .title("Edit item sockets")
        .transient_for(host)
        .modal(true)
        .default_width(510)
        .resizable(false)
        .build();
    dlg.add_css_class("planner-app");
    dlg.set_widget_name("draft-item-socket-editor");
    let body = content();
    body.append(&heading(&format!("{} · item sockets", plan.name)));
    body.append(&note(
        "Record the socket count and contents for this ordinary item. Socket-bonded, unique and special item rules are not assumed. Catalog effects are shown; only supported, level-eligible effects enter the character sheet.",
    ));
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
    let choices = Rc::new(plan.choices);
    let mut names = vec!["Empty", "Occupied · augment unknown"];
    names.extend(choices.iter().map(|c| c.name.as_str()));
    let mut controls = Vec::new();
    for i in 0..plan.limit {
        let row = vertical(4);
        row.set_visible(counts.selected() > i as u32 + 1);
        row.append(&label(&format!("Socket {}", i + 1)));
        let combo = gtk::DropDown::from_strings(&names);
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
                    if let Some(icon) = crate::equipment::socket_icon(&choice.id, 28) {
                        group.append(&icon);
                    }
                    let lines = vertical(2);
                    for line in &choice.lines {
                        lines.append(&note(line));
                    }
                    group.append(&lines);
                }
                replace(&detail, &group);
            }
        };
        repaint(&combo);
        combo.connect_selected_notify(repaint);
        controls.push((row.downgrade(), combo));
    }
    {
        let rows = controls
            .iter()
            .map(|(row, _)| row.clone())
            .collect::<Vec<_>>();
        counts.connect_selected_notify(move |n| {
            for (i, row) in rows.iter().enumerate() {
                if let Some(row) = row.upgrade() {
                    row.set_visible(n.selected() > i as u32 + 1);
                }
            }
        });
    }
    let status = note("");
    body.append(&status);
    let buttons = gtk::Box::new(gtk::Orientation::Horizontal, 7);
    let cancel = gtk::Button::with_label("Cancel");
    let save = gtk::Button::with_label("Save item sockets");
    save.set_widget_name("draft-item-socket-save");
    save.add_css_class("suggested-action");
    buttons.append(&save);
    buttons.append(&cancel);
    body.append(&buttons);
    dlg.set_child(Some(&body));
    dlg.set_default_widget(Some(&save));
    let weak = dlg.downgrade();
    cancel.connect_clicked(move |_| {
        if let Some(d) = weak.upgrade() {
            d.close();
        }
    });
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
    let weak = dlg.downgrade();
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
                .map(|(_, choice)| match choice.selected() {
                    0 => Socket::Empty,
                    1 => Socket::Unknown,
                    n => choices
                        .get(n as usize - 2)
                        .map(|c| Socket::Filled(c.id.clone()))
                        .unwrap_or(Socket::Unknown),
                })
                .collect()
        });
        if ctrl.snapshot() != source {
            status.set_text(
                "This workspace changed while the socket editor was open. Reopen this item.",
            );
            return;
        }
        match ctrl.edit(|w, catalog| w.set_item_sockets(slot, sockets, catalog)) {
            Ok(()) => {
                if let Some(d) = weak.upgrade() {
                    d.close();
                }
                after();
            }
            Err(e) => status.set_text(&e.to_string()),
        }
    });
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
                    .is_some_and(|s| s.string() == "Greater Desert Rune")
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
