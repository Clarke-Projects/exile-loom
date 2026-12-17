//! Edit ordinary planned gear directly. The same verified pool and portable
//! item contract as the Currency Workbench govern all rolls and equip writes.
use super::{Controller, note};
use crate::{label, vertical};
use crafting::workbench::{Affix, Item, Pool, Rarity, RecordedAffix, Side, portable};
use gtk::prelude::*;
use gtk4 as gtk;
use loadout::Slot;
use serde_json::Value;
use std::{
    cell::{Cell, RefCell},
    rc::Rc,
    sync::mpsc,
    time::Duration,
};

struct Form {
    pool: Pool,
    item: RefCell<Item>,
    level: gtk::SpinButton,
    rarity: gtk::DropDown,
    installed: gtk::DropDown,
    side: gtk::DropDown,
    filter: gtk::SearchEntry,
    candidates: gtk::DropDown,
    fields: gtk::Box,
    values: RefCell<Vec<gtk::Entry>>,
    matches: RefCell<Vec<Affix>>,
    status: gtk::Label,
    record: gtk::Button,
    remove: gtk::Button,
    updating: Cell<bool>,
    changing: Cell<bool>,
    pending: Rc<Cell<bool>>,
}

fn rarity(index: u32) -> Rarity {
    match index {
        1 => Rarity::Magic,
        2 => Rarity::Rare,
        _ => Rarity::Normal,
    }
}
impl Form {
    fn edit_index(&self) -> Option<usize> {
        (self.installed.selected() as usize)
            .checked_sub(1)
            .filter(|&i| i < self.item.borrow().explicits.len())
    }
    fn with_params(&self) -> Item {
        let mut item = self.item.borrow().clone();
        item.item_level = self.level.value_as_int() as u16;
        item.rarity = rarity(self.rarity.selected());
        item
    }
    fn redraw_installed(&self) {
        let mut names = vec!["Add a new modifier".into()];
        names.extend(self.item.borrow().explicits.iter().map(|roll| {
            let a = self.pool.natural_affixes().find(|a| a.id == roll.id);
            let name = a.map_or(roll.id.clone(), |a| format!("{:?} · {}", a.side, a.text));
            let rolls = roll
                .rolls
                .iter()
                .map(i64::to_string)
                .collect::<Vec<_>>()
                .join(", ");
            format!("{name} · {rolls}")
        }));
        self.updating.set(true);
        self.installed.set_model(Some(&gtk::StringList::new(
            &names.iter().map(String::as_str).collect::<Vec<_>>(),
        )));
        self.installed.set_selected(0);
        self.updating.set(false);
        self.rebuild_candidates(None);
    }
    fn rebuild_candidates(&self, prefer: Option<&str>) {
        if self.updating.get() {
            return;
        }
        let index = self.edit_index();
        let prior = self.item.borrow();
        let current = index
            .and_then(|i| prior.explicits.get(i))
            .map(|a| a.id.clone());
        drop(prior);
        let side = if self.side.selected() == 1 {
            Side::Suffix
        } else {
            Side::Prefix
        };
        let term = self.filter.text().trim().to_lowercase();
        let mut base = self.with_params();
        if let Some(i) = index {
            base.explicits.remove(i);
        }
        let mut options = self
            .pool
            .natural_affixes()
            .filter(|a| {
                a.side == side
                    && (term.is_empty()
                        || a.text.to_lowercase().contains(&term)
                        || a.id.to_lowercase().contains(&term))
            })
            .filter(|a| {
                let Some(bounds) = &a.rolls else { return false };
                if bounds.is_empty() {
                    return false;
                }
                let mut probe = base.clone();
                probe.explicits.push(RecordedAffix {
                    id: a.id.clone(),
                    rolls: bounds.iter().map(|r| r.min).collect(),
                });
                portable::rows(&probe, &self.pool).is_ok()
            })
            .cloned()
            .collect::<Vec<_>>();
        options.sort_by(|a, b| {
            a.text
                .cmp(&b.text)
                .then_with(|| b.item_level.cmp(&a.item_level))
                .then_with(|| a.id.cmp(&b.id))
        });
        let selected = prefer
            .or(current.as_deref())
            .and_then(|id| options.iter().position(|a| a.id == id))
            .map_or(
                if options.is_empty() {
                    gtk::INVALID_LIST_POSITION
                } else {
                    0
                },
                |i| i as u32,
            );
        let names = options
            .iter()
            .map(|a| format!("{} · item level {}", a.text, a.item_level))
            .collect::<Vec<_>>();
        self.updating.set(true);
        self.matches.replace(options);
        self.candidates.set_model(Some(&gtk::StringList::new(
            &names.iter().map(String::as_str).collect::<Vec<_>>(),
        )));
        self.candidates.set_selected(selected);
        self.remove.set_sensitive(index.is_some());
        self.record.set_label(if index.is_some() {
            "Replace modifier"
        } else {
            "Add modifier"
        });
        self.updating.set(false);
        self.rebuild_values();
    }
    fn rebuild_values(&self) {
        if self.updating.get() {
            return;
        }
        self.pending.set(false);
        while let Some(w) = self.fields.first_child() {
            self.fields.remove(&w);
        }
        let mut values = Vec::new();
        let matches = self.matches.borrow();
        let a = matches.get(self.candidates.selected() as usize);
        let selected = self
            .edit_index()
            .and_then(|i| self.item.borrow().explicits.get(i).cloned());
        if let Some(a) = a {
            for (i, bound) in a.rolls.as_ref().into_iter().flatten().enumerate() {
                let row = gtk::Box::new(gtk::Orientation::Horizontal, 7);
                let name = label(&format!("{} · {}–{}", bound.stat_id, bound.min, bound.max));
                name.set_hexpand(true);
                row.append(&name);
                let v = gtk::Entry::builder()
                    .input_purpose(gtk::InputPurpose::Number)
                    .width_chars(10)
                    .placeholder_text("Exact value")
                    .build();
                v.set_widget_name(&format!("equipped-item-roll-{i}"));
                let old = selected
                    .as_ref()
                    .filter(|x| x.id == a.id)
                    .and_then(|x| x.rolls.get(i))
                    .copied();
                if let Some(old) = old {
                    v.set_text(&old.to_string());
                } else if bound.min == bound.max {
                    v.set_text(&bound.min.to_string());
                }
                v.set_editable(bound.min != bound.max);
                let pending = self.pending.clone();
                v.connect_changed(move |_| pending.set(true));
                row.append(&v);
                self.fields.append(&row);
                values.push(v);
            }
        } else {
            self.fields.append(&note(
                "No eligible modifiers for this side, item level and rarity.",
            ));
        }
        self.record.set_sensitive(!values.is_empty());
        self.values.replace(values);
    }
    fn record_modifier(&self) {
        let Some(a) = self
            .matches
            .borrow()
            .get(self.candidates.selected() as usize)
            .cloned()
        else {
            return;
        };
        let vals = self
            .values
            .borrow()
            .iter()
            .map(|w| w.text().trim().parse::<i64>())
            .collect::<Result<Vec<_>, _>>();
        let Ok(rolls) = vals else {
            self.status
                .set_text("Enter an exact integer for every roll.");
            return;
        };
        let edit = self.edit_index();
        let mut next = self.with_params();
        let entry = RecordedAffix { id: a.id, rolls };
        if let Some(i) = edit {
            next.explicits[i] = entry;
        } else {
            next.explicits.push(entry);
        }
        match portable::rows(&next, &self.pool) {
            Ok(_) => {
                self.item.replace(next);
                self.status
                    .set_text("Verified modifier in this draft. Save to equip the item.");
                self.redraw_installed();
            }
            Err(e) => self.status.set_text(&e.to_string()),
        }
    }
}

type Save = Rc<dyn Fn(&Value) -> Result<(), String>>;

pub(super) fn present(
    host: &gtk::Window,
    ctrl: &Controller,
    slot: Slot,
    base: String,
    kind: &str,
    after: Rc<dyn Fn()>,
) {
    if !base.starts_with("Metadata/Items/") {
        return;
    }
    let w = ctrl.snapshot();
    let set = w.weapon_view;
    let saved = w
        .equipped_craft(slot, set)
        .filter(|v| v["item"]["base"].as_str() == Some(base.as_str()))
        .cloned();
    let scoped = matches!(slot, Slot::MainHand | Slot::OffHand);
    let slot_text = if scoped {
        format!("Set {} · {kind}", if set == 2 { "II" } else { "I" })
    } else {
        kind.into()
    };
    let c = ctrl.clone();
    let save: Save = Rc::new(move |v| {
        if scoped && c.snapshot().weapon_view != set {
            return Err("The active weapon set changed. Reopen this item to edit it.".into());
        }
        c.edit(|w, r| w.equip_craft(slot, v, r))
            .map_err(|e| e.to_string())?;
        after();
        Ok(())
    });
    let dlg = gtk::Window::builder()
        .transient_for(host)
        .modal(true)
        .title(format!("Edit item · {slot_text}"))
        .default_width(680)
        .default_height(610)
        .build();
    dlg.add_css_class("planner-app");
    dlg.set_widget_name("equipped-item-editor");
    let status = note("Opening the verified prefix and suffix pool…");
    dlg.set_child(Some(&status));
    let release = ctrl.release().to_owned();
    let (sender, recv) = mpsc::channel();
    std::thread::spawn(move || {
        let item = if let Some(v) = saved {
            portable::validate(&v, &release)
        } else {
            Pool::load(&release, &base)
                .map(|p| (Item::ordinary(&base, 1, Rarity::Normal, Vec::new()), p))
        };
        let _ = sender.send(item.map_err(|e| e.to_string()));
    });
    let dlg_weak = dlg.downgrade();
    gtk::glib::timeout_add_local(Duration::from_millis(35), move || {
        let Some(dlg) = dlg_weak.upgrade() else {
            return gtk::glib::ControlFlow::Break;
        };
        match recv.try_recv() {
            Ok(Ok((item, pool))) => build_form(&dlg, item, pool, save.clone()),
            Ok(Err(e)) => status.set_text(&format!("Rolls are not editable for this item: {e}")),
            Err(mpsc::TryRecvError::Empty) => return gtk::glib::ControlFlow::Continue,
            Err(mpsc::TryRecvError::Disconnected) => {
                status.set_text("Could not load the item pool. No gear changed.")
            }
        }
        gtk::glib::ControlFlow::Break
    });
    dlg.present();
}

fn build_form(dlg: &gtk::Window, item: Item, pool: Pool, save: Save) {
    let b = crate::content();
    b.append(&crate::heading(&pool.base_name));
    b.append(&note(
        "Plan exact ordinary rolls for this build. No craft or item change is sent to the game.",
    ));
    let level = gtk::SpinButton::with_range(1., 100., 1.);
    level.set_numeric(true);
    level.set_value(f64::from(item.item_level));
    level.set_widget_name("equipped-item-level");
    let rarity = gtk::DropDown::from_strings(&["Normal", "Magic", "Rare"]);
    rarity.set_widget_name("equipped-item-rarity");
    rarity.set_selected(match item.rarity {
        Rarity::Magic => 1,
        Rarity::Rare => 2,
        _ => 0,
    });
    let attrs = crate::skill_layout::Rows::wrap(false);
    attrs.add(&label("Item level"));
    attrs.add(&level);
    attrs.add(&label("Rarity"));
    attrs.add(&rarity);
    b.append(&attrs);
    let installed = gtk::DropDown::from_strings(&[]);
    installed.set_widget_name("equipped-item-affix");
    installed.set_enable_search(true);
    b.append(&label("Existing modifiers or add a new one"));
    b.append(&installed);
    let filter = gtk::SearchEntry::builder()
        .placeholder_text("Search the verified affixes")
        .hexpand(true)
        .build();
    filter.set_widget_name("equipped-item-affix-search");
    let side = gtk::DropDown::from_strings(&["Prefixes", "Suffixes"]);
    side.set_widget_name("equipped-item-side");
    let find = crate::skill_layout::Rows::wrap(false);
    find.add(&side);
    find.add(&filter);
    b.append(&find);
    let candidates = gtk::DropDown::from_strings(&[]);
    candidates.set_enable_search(true);
    candidates.set_widget_name("equipped-item-affix-candidates");
    b.append(&candidates);
    let fields = vertical(7);
    b.append(&fields);
    let actions = crate::skill_layout::Rows::wrap(false);
    let record = gtk::Button::with_label("Add modifier");
    record.set_widget_name("equipped-item-record");
    let remove = gtk::Button::with_label("Remove modifier");
    actions.add(&record);
    actions.add(&remove);
    b.append(&actions);
    let status = note("");
    b.append(&status);
    let bottom = crate::skill_layout::Rows::wrap(false);
    let submit = gtk::Button::with_label("Save and equip item");
    submit.set_widget_name("equipped-item-save");
    submit.add_css_class("suggested-action");
    let cancel = gtk::Button::with_label("Cancel");
    bottom.add(&submit);
    bottom.add(&cancel);
    // Keep Save and Cancel anchored when a long multi-stat affix scrolls.
    let shell = vertical(0);
    let viewport = crate::scrolled(&b);
    viewport.set_hscrollbar_policy(gtk::PolicyType::Never);
    shell.append(&viewport);
    bottom.set_margin_start(18);
    bottom.set_margin_end(18);
    bottom.set_margin_top(7);
    bottom.set_margin_bottom(10);
    shell.append(&bottom);
    let f = Rc::new(Form {
        pool,
        item: RefCell::new(item),
        level,
        rarity,
        installed,
        side,
        filter,
        candidates,
        fields,
        values: RefCell::default(),
        matches: RefCell::default(),
        status,
        record,
        remove,
        updating: Cell::new(false),
        changing: Cell::new(false),
        pending: Rc::new(Cell::new(false)),
    });
    macro_rules! bind {
        ($w:expr,$sig:ident,$f:expr) => {{
            let weak = Rc::downgrade(&f);
            $w.$sig(move |_| {
                if let Some(v) = weak.upgrade() {
                    ($f)(&v)
                }
            });
        }};
    }
    bind!(f.level, connect_value_changed, |s: &Form| s
        .rebuild_candidates(None));
    bind!(f.rarity, connect_selected_notify, |s: &Form| s
        .rebuild_candidates(None));
    bind!(
        f.side,
        connect_selected_notify,
        |s: &Form| if !s.changing.get() {
            s.rebuild_candidates(None)
        }
    );
    bind!(f.filter, connect_search_changed, |s: &Form| s
        .rebuild_candidates(None));
    bind!(f.filter, connect_activate, |s: &Form| s
        .rebuild_candidates(None));
    bind!(f.candidates, connect_selected_notify, |s: &Form| s
        .rebuild_values());
    bind!(f.installed, connect_selected_notify, |s: &Form| {
        if s.updating.get() {
            return;
        }
        let current = s
            .edit_index()
            .and_then(|i| s.item.borrow().explicits.get(i).map(|a| a.id.clone()));
        if let Some(id) = current.as_deref() {
            s.changing.set(true);
            s.filter.set_text("");
            if let Some(a) = s.pool.natural_affixes().find(|a| a.id == id) {
                s.side.set_selected(u32::from(a.side == Side::Suffix));
            }
            s.changing.set(false);
        }
        s.rebuild_candidates(current.as_deref());
    });
    bind!(f.record, connect_clicked, |s: &Form| s.record_modifier());
    bind!(f.remove, connect_clicked, |s: &Form| {
        if let Some(i) = s.edit_index() {
            s.item.borrow_mut().explicits.remove(i);
            s.status
                .set_text("Removed from this draft. Save to equip the item.");
            s.redraw_installed();
        }
    });
    f.redraw_installed();
    let close = dlg.downgrade();
    cancel.connect_clicked(move |_| {
        if let Some(w) = close.upgrade() {
            w.close();
        }
    });
    let close = dlg.downgrade();
    submit.connect_clicked(move |_| {
        if f.pending.get() {
            f.status
                .set_text("Add or replace the edited modifier before saving.");
            return;
        }
        f.level.update();
        match portable::encode(&f.with_params(), &f.pool)
            .map_err(|e| e.to_string())
            .and_then(|v| save(&v))
        {
            Ok(()) => {
                if let Some(w) = close.upgrade() {
                    w.close();
                }
            }
            Err(e) => f.status.set_text(&e),
        }
    });
    dlg.set_child(Some(&shell));
}

#[cfg(test)]
mod tests {
    use super::*;
    use builds::Store;
    use gtk::glib;
    fn search(root: &gtk::Widget, id: &str) -> Option<gtk::Widget> {
        if root.widget_name() == id {
            return Some(root.clone());
        }
        let mut k = root.first_child();
        while let Some(w) = k {
            if let Some(v) = search(&w, id) {
                return Some(v);
            }
            k = w.next_sibling();
        }
        None
    }
    fn find<W: IsA<gtk::Widget>>(root: &gtk::Widget, id: &str) -> W {
        search(root, id)
            .unwrap_or_else(|| panic!("missing {id}"))
            .downcast::<W>()
            .unwrap()
    }
    fn wait_form() -> gtk::Window {
        let start = std::time::Instant::now();
        loop {
            while glib::MainContext::default().pending() {
                glib::MainContext::default().iteration(false);
            }
            let shown = gtk::Window::list_toplevels()
                .into_iter()
                .find(|w| w.is_visible() && w.widget_name() == "equipped-item-editor")
                .and_downcast::<gtk::Window>();
            if let Some(win) = shown.as_ref() {
                if let Some(l) = win.child().and_downcast::<gtk::Label>() {
                    assert!(
                        !l.text().starts_with("Rolls are not editable"),
                        "{}",
                        l.text()
                    );
                }
                if search(win.upcast_ref(), "equipped-item-level").is_some() {
                    return win.clone();
                }
            }
            assert!(
                start.elapsed() < Duration::from_secs(30),
                "verified item editor did not open; visible = {}",
                shown.is_some()
            );
            std::thread::sleep(Duration::from_millis(20));
        }
    }

    #[test]
    #[ignore = "requires a local GTK display"]
    fn native_equipment_editor_saves_exact_rolls_in_place() {
        gtk::init().unwrap();
        let db = Rc::new(Store::memory().unwrap());
        let build = db.create("Item QA", "Sorceress", "", false).unwrap();
        let other = db.create("Other QA", "Sorceress", "", false).unwrap();
        let release = catalog::default_release();
        let ctrl = Controller::open(&build, &release, db.clone(), Rc::new(|_| {})).unwrap();
        let gear = super::super::gear(ctrl.clone());
        let win = gtk::Window::builder()
            .default_width(1180)
            .default_height(850)
            .child(&gear)
            .build();
        crate::build_view::install_theme(&win);
        win.present();
        let search = find::<gtk::SearchEntry>(gear.upcast_ref(), "draft-item-search");
        search.set_text("Attuned Wand");
        search.emit_by_name::<()>("activate", &[]);
        let start = find::<gtk::Button>(gear.upcast_ref(), "edit-found-item-rolls");
        assert!(start.is_sensitive());
        find::<gtk::Button>(gear.upcast_ref(), "equip-catalogue-base").emit_clicked();
        assert_eq!(
            super::super::equipped_id(&ctrl, Slot::MainHand).as_deref(),
            Some("Metadata/Items/Weapons/OneHandWeapons/Wands/FourWand3")
        );
        find::<gtk::Button>(gear.upcast_ref(), "edit-equipped-rolls").emit_clicked();
        let dialog = wait_form();
        let w = dialog.upcast_ref();
        find::<gtk::SpinButton>(w, "equipped-item-level").set_value(84.);
        find::<gtk::DropDown>(w, "equipped-item-rarity").set_selected(2);
        let filter = find::<gtk::SearchEntry>(w, "equipped-item-affix-search");
        let select = |id: &str| {
            filter.set_text(id);
            filter.emit_by_name::<()>("activate", &[]);
        };
        let record = find::<gtk::Button>(w, "equipped-item-record");
        select("mod:MoreSpellDamageOnWeapon8");
        find::<gtk::Entry>(w, "equipped-item-roll-0").set_text("99");
        record.emit_clicked();
        assert_eq!(
            find::<gtk::DropDown>(w, "equipped-item-affix")
                .model()
                .unwrap()
                .n_items(),
            1
        );
        find::<gtk::Entry>(w, "equipped-item-roll-0").set_text("57");
        record.emit_clicked();
        assert_eq!(
            find::<gtk::DropDown>(w, "equipped-item-affix")
                .model()
                .unwrap()
                .n_items(),
            2
        );
        find::<gtk::DropDown>(w, "equipped-item-side").set_selected(1);
        select("mod:IncreasedCastSpeed6");
        find::<gtk::Entry>(w, "equipped-item-roll-0").set_text("27");
        record.emit_clicked();
        assert_eq!(
            find::<gtk::DropDown>(w, "equipped-item-affix")
                .model()
                .unwrap()
                .n_items(),
            3
        );
        find::<gtk::Button>(w, "equipped-item-save").emit_clicked();
        assert!(!dialog.is_visible());
        let s = ctrl.snapshot();
        let saved = s.equipped_craft(Slot::MainHand, 1).unwrap();
        assert_eq!(
            saved["item"]["explicits"][0]["rolls"],
            serde_json::json!([57])
        );
        assert_eq!(
            saved["item"]["explicits"][1]["rolls"],
            serde_json::json!([27])
        );
        assert!(s.equipped_craft(Slot::MainHand, 2).is_none());
        // A later affix save must not overwrite this same equipped item's socket plan.
        ctrl.edit(|w, r| {
            w.set_item_sockets(
                Slot::MainHand,
                Some(vec![sockets::Socket::Filled("RuneEnhance".into())]),
                r,
            )
        })
        .unwrap();
        let edit = find::<gtk::Button>(gear.upcast_ref(), "edit-equipped-rolls");
        assert!(edit.is_sensitive());
        edit.emit_clicked();
        let dialog = wait_form();
        let w = dialog.upcast_ref();
        find::<gtk::DropDown>(w, "equipped-item-affix").set_selected(1);
        let roll = find::<gtk::Entry>(w, "equipped-item-roll-0");
        assert_eq!(roll.text(), "57");
        roll.set_text("55");
        find::<gtk::Button>(w, "equipped-item-record").emit_clicked();
        find::<gtk::Button>(w, "equipped-item-save").emit_clicked();
        assert!(!dialog.is_visible());
        let fresh = Controller::open(&build, &release, db.clone(), Rc::new(|_| {}))
            .unwrap()
            .snapshot();
        let saved = fresh.equipped_craft(Slot::MainHand, 1).unwrap();
        assert_eq!(
            saved["item"]["explicits"][0]["rolls"],
            serde_json::json!([55])
        );
        assert_eq!(
            saved["item"]["explicits"][1]["rolls"],
            serde_json::json!([27])
        );
        assert_eq!(
            fresh
                .socket_plan(Slot::MainHand, &super::super::Catalog::new(&release))
                .unwrap()
                .unwrap()
                .sockets,
            Some(vec![sockets::Socket::Filled("RuneEnhance".into())]),
        );
        assert!(db.load_workspace(other.id, &release).unwrap().is_none());
        win.close();
    }
}
