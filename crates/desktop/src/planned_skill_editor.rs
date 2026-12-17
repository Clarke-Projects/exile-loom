use crate::{content, heading, label};
use builds::{
    Build, Store,
    skill_edits::{EntangleSupport, Settings},
};
use gtk::prelude::*;
use gtk4 as gtk;
use std::{cell::RefCell, rc::Rc};
pub fn page(
    store: Rc<Store>,
    shared: Rc<RefCell<Build>>,
    on: crate::gear_roll_editor::Recalculate,
) -> gtk::Box {
    let b = content();
    b.append(&heading("Edit planned Entangle"));
    b.append(&label("This edits the actual selected copy. Change Entangle's base level or its verified fifth support. Other supports, Magus sockets and passive allocations stay fixed."));
    let r = match store.entangle_settings(&shared.borrow()) {
        Ok(r) => r,
        Err(e) => {
            b.append(&label(&e.to_string()));
            return b;
        }
    };
    let level = gtk::SpinButton::with_range(1., 20., 1.);
    level.set_numeric(true);
    level.set_value(f64::from(r.level));
    level.update_property(&[gtk::accessible::Property::Label("Entangle base gem level")]);
    let support = gtk::DropDown::from_strings(&EntangleSupport::ALL.map(EntangleSupport::name));
    support.set_selected(if r.support == EntangleSupport::ConsideredCasting {
        0
    } else {
        1
    });
    support.update_property(&[gtk::accessible::Property::Label("Entangle fifth support")]);
    let form = gtk::Box::new(gtk::Orientation::Horizontal, 8);
    form.append(&label("Base gem level"));
    form.append(&level);
    form.append(&label("Fifth support"));
    form.append(&support);
    b.append(&form);
    let status = label("");
    let detail = label("");
    detail.add_css_class("planner-note");
    b.append(&detail);
    {
        let detail = detail.clone();
        let show = move |s: &gtk::DropDown| {
            detail.set_text(if s.selected()==1{
                "Efficiency II: 40% less cost. No extra damage or cast speed is added."
            }else{
                "Considered Casting: 35% more spell damage, 15% less cast speed, 115% support cost multiplier."
            });
        };
        show(&support);
        support.connect_selected_notify(show);
    }
    let buttons = gtk::Box::new(gtk::Orientation::Horizontal, 7);
    let save = gtk::Button::with_label("Save skill changes");
    save.add_css_class("suggested-action");
    let undo = gtk::Button::with_label("Undo last skill change");
    buttons.append(&save);
    buttons.append(&undo);
    b.append(&buttons);
    b.append(&status);
    {
        let (level, support, status, store, shared, on) = (
            level.clone(),
            support.clone(),
            status.clone(),
            store.clone(),
            shared.clone(),
            on.clone(),
        );
        save.connect_clicked(move |_| {
            level.update();
            let index = support.selected() as usize;
            let Some(mode) = EntangleSupport::ALL.get(index).copied() else {
                return;
            };
            let result = {
                let current = shared.borrow();
                store.set_entangle(
                    &current,
                    Settings {
                        level: level.value_as_int() as u8,
                        support: mode,
                    },
                )
            };
            match result {
                Ok(next) => {
                    shared.replace(next.clone());
                    status.set_text(&on(next).err().unwrap_or_else(|| {
                        "Skill saved. The same build now uses the new hit and mana inputs.".into()
                    }));
                }
                Err(e) => status.set_text(&e.to_string()),
            }
        });
    }
    undo.connect_clicked(move |_| {
        let result = {
            let current = shared.borrow();
            store.undo_entangle(&current)
        };
        match result {
            Ok(next) => {
                if let Ok(p) = store.entangle_settings(&next) {
                    level.set_value(f64::from(p.level));
                    support.set_selected(if p.support == EntangleSupport::ConsideredCasting {
                        0
                    } else {
                        1
                    });
                }
                shared.replace(next.clone());
                status.set_text(&on(next).err().unwrap_or_else(|| {
                    "Skill restored. Gear and campaign changes were preserved.".into()
                }));
            }
            Err(e) => status.set_text(&e.to_string()),
        }
    });
    b
}
