use crate::{label, vertical};
use builds::{Build, Store};
use gtk::prelude::*;
use gtk4 as gtk;
use std::cell::RefCell;
use std::rc::Rc;

pub type Recalculate = Rc<dyn Fn(Build) -> Result<(), String>>;

pub struct Edit {
    pub store: Rc<Store>,
    pub build: Rc<RefCell<Build>>,
    pub updated: Recalculate,
}

pub fn page(edit: Edit) -> gtk::Box {
    let b = vertical(9);
    b.append(&label("Edit existing affix rolls on this copy. The catalog range is enforced; the original build and in-game capture aren't changed."));
    let picker = gtk::DropDown::from_strings(&[]);
    picker.set_hexpand(true);
    let status = label("");
    let selection = label("");
    let source = label("");
    source.add_css_class("planner-note");
    let spin = gtk::SpinButton::with_range(0., 1., 1.);
    let controls = gtk::Box::new(gtk::Orientation::Horizontal, 8);
    let apply = gtk::Button::with_label("Save roll");
    apply.add_css_class("suggested-action");
    let undo = gtk::Button::with_label("Undo last gear roll");
    controls.append(&label("Roll"));
    controls.append(&spin);
    controls.append(&apply);
    controls.append(&undo);
    b.append(&label("Affix"));
    b.append(&picker);
    b.append(&selection);
    b.append(&source);
    b.append(&controls);
    b.append(&status);
    let build = edit.build;
    let choices = Rc::new(RefCell::new(Vec::<builds::rolls::Choice>::new()));
    let refresh_field: Rc<dyn Fn()> = {
        let choices = choices.clone();
        let picker = picker.downgrade();
        let spin = spin.downgrade();
        let selection = selection.downgrade();
        let source = source.downgrade();
        let apply = apply.downgrade();
        Rc::new(move || {
            let (Some(p), Some(v), Some(l), Some(note), Some(button)) = (
                picker.upgrade(),
                spin.upgrade(),
                selection.upgrade(),
                source.upgrade(),
                apply.upgrade(),
            ) else {
                return;
            };
            let choices = choices.borrow();
            if let Some(c) = choices.get(p.selected() as usize) {
                v.set_range(c.min as f64, c.max as f64);
                v.set_value(c.current as f64);
                v.set_sensitive(true);
                button.set_sensitive(true);
                l.set_text(&format!("{} · {}\n{}", c.item, c.slot, c.label));
                note.set_text(&format!(
                    "Exact permitted range {}–{} · {}",
                    c.min, c.max, c.stat
                ));
            } else {
                v.set_sensitive(false);
                button.set_sensitive(false);
                l.set_text("No editable affix selected.");
                note.set_text("");
            }
        })
    };
    let refresh: Rc<dyn Fn()> = {
        let choices = choices.clone();
        let build = build.clone();
        let store = edit.store.clone();
        let picker = picker.downgrade();
        let refresh_field = refresh_field.clone();
        let status = status.downgrade();
        Rc::new(move || {
            let Some(p) = picker.upgrade() else {
                return;
            };
            let pos = p.selected();
            match store.gear_options(&build.borrow()) {
                Ok(list) => {
                    let names = list
                        .iter()
                        .map(|f| format!("{} · {}", f.item, f.label))
                        .collect::<Vec<_>>();
                    *choices.borrow_mut() = list;
                    p.set_model(Some(&gtk::StringList::new(
                        &names.iter().map(String::as_str).collect::<Vec<_>>(),
                    )));
                    p.set_selected(if (pos as usize) < names.len() { pos } else { 0 });
                    refresh_field();
                }
                Err(e) => {
                    if let Some(s) = status.upgrade() {
                        s.set_text(&e.to_string());
                    }
                }
            }
        })
    };
    {
        let f = refresh_field.clone();
        picker.connect_selected_notify(move |_| f());
    }
    {
        let (choices, picker, spin, store, build, refresh, updated, status) = (
            choices,
            picker.downgrade(),
            spin.downgrade(),
            edit.store.clone(),
            build.clone(),
            refresh.clone(),
            edit.updated.clone(),
            status.clone(),
        );
        apply.connect_clicked(move |_| {
            let (Some(p), Some(v)) = (picker.upgrade(), spin.upgrade()) else {
                return;
            };
            let field = choices.borrow().get(p.selected() as usize).cloned();
            let Some(field) = field else {
                return;
            };
            v.update();
            let result = store.set_roll(
                &build.borrow(),
                &field.slot,
                &field.modifier,
                field.field,
                v.value_as_int() as i64,
            );
            match result {
                Ok(next) => {
                    build.replace(next.clone());
                    let report = updated(next);
                    refresh();
                    status.set_text(&report.err().unwrap_or_else(|| {
                        "Roll saved. Overview and Gear Diff now use the new input.".into()
                    }));
                }
                Err(e) => status.set_text(&e.to_string()),
            }
        });
    }
    {
        let (store, build, updated, refresh, status) =
            (edit.store, build, edit.updated, refresh.clone(), status);
        undo.connect_clicked(move |_| {
            let result = store.undo_roll(&build.borrow());
            match result {
                Ok(next) => {
                    build.replace(next.clone());
                    let report = updated(next);
                    refresh();
                    status.set_text(
                        &report
                            .err()
                            .unwrap_or_else(|| "Previous gear roll restored.".into()),
                    );
                }
                Err(e) => status.set_text(&e.to_string()),
            }
        });
    }
    b.connect_map({
        let r = refresh.clone();
        move |_| r()
    });
    refresh();
    b
}
