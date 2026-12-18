//! HTML-style separate prefix/suffix panels backed by the existing exact
//! ordinary item/pool schema. Never infer rolls from a captured item.
use super::{Controller, note, replace, styled};
use crate::{label, vertical};
use crafting::workbench::{Affix, Item, Pool, Rarity, RecordedAffix, Side, portable};
use gtk::prelude::*;
use gtk4 as gtk;
use loadout::Slot;
use std::{
    cell::RefCell,
    collections::BTreeMap,
    rc::{Rc, Weak},
    sync::mpsc,
    time::Duration,
};

pub(super) type Pools = Rc<RefCell<BTreeMap<String, Rc<Pool>>>>;
pub(super) fn pane(
    ctrl: Controller,
    slot: Slot,
    id: String,
    pools: Pools,
    changed: Rc<dyn Fn()>,
) -> gtk::Box {
    let host = vertical(7);
    if id.starts_with("unique:") {
        return unique_pane(&host, ctrl, slot, id, changed);
    }
    if !super::supported_ordinary(&ctrl, &id) {
        host.append(&note("No verified ordinary affix pool for this item."));
        return host;
    }
    let set = ctrl.snapshot().weapon_view;
    let seed = ctrl
        .snapshot()
        .equipped_craft(slot, set)
        .map(portable::decode)
        .transpose();
    let item = match seed {
        Ok(Some(item)) => item,
        Ok(None) => Item::ordinary(&id, 75, Rarity::Rare, Vec::new()),
        Err(e) => {
            host.append(&note(&format!("Saved item could not be opened: {e}")));
            return host;
        }
    };
    let configure = {
        let (host, ctrl, id, cache, changed) = (
            host.downgrade(),
            ctrl.clone(),
            id.clone(),
            pools.clone(),
            changed.clone(),
        );
        move |pool: Rc<Pool>| {
            cache.borrow_mut().insert(id.clone(), pool.clone());
            if let Some(host) = host.upgrade() {
                build_form(
                    &host,
                    ctrl.clone(),
                    slot,
                    set,
                    item.clone(),
                    pool,
                    changed.clone(),
                );
            }
        }
    };
    let cached = pools.borrow().get(&id).cloned();
    if let Some(pool) = cached {
        configure(pool);
    } else {
        let wait = note("Loading verified prefixes and suffixes…");
        host.append(&wait);
        let release = ctrl.release().to_owned();
        let (tx, rx) = mpsc::channel();
        std::thread::spawn(move || {
            let _ = tx.send(Pool::load(&release, &id).map_err(|e| e.to_string()));
        });
        let (host, wait) = (host.downgrade(), wait.downgrade());
        gtk::glib::timeout_add_local(Duration::from_millis(32), move || {
            if host.upgrade().is_none() {
                return gtk::glib::ControlFlow::Break;
            }
            match rx.try_recv() {
                Ok(Ok(pool)) => configure(Rc::new(pool)),
                Ok(Err(e)) => {
                    if let Some(wait) = wait.upgrade() {
                        wait.set_text(&format!("No verified ordinary rolls for this item: {e}"));
                    }
                }
                Err(mpsc::TryRecvError::Empty) => return gtk::glib::ControlFlow::Continue,
                Err(mpsc::TryRecvError::Disconnected) => {
                    if let Some(wait) = wait.upgrade() {
                        wait.set_text("The item pool could not be loaded.");
                    }
                }
            }
            gtk::glib::ControlFlow::Break
        });
    }
    host
}

fn unique_pane(
    host: &gtk::Box,
    ctrl: Controller,
    slot: Slot,
    id: String,
    changed: Rc<dyn Fn()>,
) -> gtk::Box {
    let source = super::Catalog::new(ctrl.release());
    let workspace = ctrl.snapshot();
    let set = workspace.weapon_view;
    let fields = workspace.unique_roll_fields(slot, &source);
    if fields.is_empty() {
        host.append(&note(
            "No verified editable rolls for this unique. The preview shows only its template.",
        ));
        return host.clone();
    }
    host.append(&styled("Current unique rolls", "panel-title"));
    host.append(&note("Enter the exact roll shown on your current-version item. Leave legacy or unknown rolls unrecorded."));
    for (field, selected) in fields {
        let form = vertical(5);
        form.append(&label(field.line));
        let row = crate::skill_layout::Rows::wrap(false);
        let value = gtk::Entry::new();
        value.set_widget_name("inline-unique-roll-value");
        value.set_width_chars(10);
        value.set_input_purpose(gtk::InputPurpose::Digits);
        let range = format!("{}–{}", field.min, field.max);
        value.set_placeholder_text(Some(&range));
        value.update_property(&[gtk::accessible::Property::Label(field.line)]);
        if let Some(selected) = selected {
            value.set_text(&selected.to_string());
        }
        let save = gtk::Button::with_label("Save current roll");
        save.set_widget_name("inline-unique-roll-save");
        let clear = gtk::Button::with_label("Clear recorded roll");
        clear.set_widget_name("inline-unique-roll-clear");
        clear.set_sensitive(selected.is_some());
        let status = note(if selected.is_some() {
            "Exact roll recorded."
        } else {
            "Roll not recorded."
        });
        let parse = move |e: &gtk::Entry| {
            e.text()
                .trim()
                .parse::<i64>()
                .ok()
                .filter(|n| (field.min..=field.max).contains(n))
        };
        save.set_sensitive(parse(&value).is_some());
        value.connect_changed({
            let save = save.downgrade();
            move |entry| {
                if let Some(save) = save.upgrade() {
                    save.set_sensitive(parse(entry).is_some());
                }
            }
        });
        let commit = {
            let (ctrl, id, changed, status, value, clear) = (
                ctrl.clone(),
                id.clone(),
                changed.clone(),
                status.downgrade(),
                value.downgrade(),
                clear.downgrade(),
            );
            move |amount| {
                if super::equipped_id(&ctrl, slot).as_deref() != Some(&id)
                    || (matches!(slot, Slot::MainHand | Slot::OffHand)
                        && ctrl.snapshot().weapon_view != set)
                {
                    if let Some(status) = status.upgrade() {
                        status.set_text("The item or weapon set changed. Select the slot again.");
                    }
                    return;
                }
                match ctrl
                    .edit(|w, r| w.set_unique_roll(slot, field.variant, field.modifier, amount, r))
                {
                    Ok(()) => {
                        if let Some(status) = status.upgrade() {
                            status.set_text(if amount.is_some() {
                                "Exact roll recorded."
                            } else {
                                "Roll not recorded."
                            });
                        }
                        if let Some(clear) = clear.upgrade() {
                            clear.set_sensitive(amount.is_some());
                        }
                        if amount.is_none()
                            && let Some(value) = value.upgrade()
                        {
                            value.set_text("");
                        }
                        changed();
                    }
                    Err(e) => {
                        if let Some(status) = status.upgrade() {
                            status.set_text(&e.to_string());
                        }
                    }
                }
            }
        };
        save.connect_clicked({
            let commit = commit.clone();
            let value = value.downgrade();
            move |_| {
                if let Some(value) = value.upgrade()
                    && let Some(n) = parse(&value)
                {
                    commit(Some(n));
                }
            }
        });
        clear.connect_clicked(move |_| commit(None));
        row.add(&value);
        row.add(&save);
        row.add(&clear);
        form.append(&row);
        form.append(&status);
        host.append(&form);
    }
    host.clone()
}

struct Editor {
    ctrl: Controller,
    slot: Slot,
    set: u8,
    pool: Rc<Pool>,
    item: RefCell<Item>,
    changed: Rc<dyn Fn()>,
    rarity: gtk::DropDown,
    level: gtk::SpinButton,
    panes: [gtk::Box; 2],
    hint: gtk::Label,
    queries: [RefCell<String>; 2],
}
fn rarity(i: u32) -> Rarity {
    match i {
        0 => Rarity::Normal,
        1 => Rarity::Magic,
        _ => Rarity::Rare,
    }
}
fn rarity_index(r: Rarity) -> u32 {
    match r {
        Rarity::Normal => 0,
        Rarity::Magic => 1,
        _ => 2,
    }
}
fn build_form(
    host: &gtk::Box,
    ctrl: Controller,
    slot: Slot,
    set: u8,
    item: Item,
    pool: Rc<Pool>,
    changed: Rc<dyn Fn()>,
) {
    let form = vertical(8);
    form.set_widget_name("inline-equipped-rolls");
    let row = crate::skill_layout::Rows::wrap(false);
    let rarity = gtk::DropDown::from_strings(&["Normal", "Magic", "Rare"]);
    rarity.set_widget_name("inline-item-rarity");
    rarity.set_selected(rarity_index(item.rarity));
    let level = gtk::SpinButton::with_range(1., 100., 1.);
    level.set_widget_name("inline-item-level");
    level.set_numeric(true);
    level.set_value(f64::from(item.item_level));
    let update = gtk::Button::with_label("Apply item details");
    update.set_widget_name("inline-apply-item");
    row.add(&label("Rarity"));
    row.add(&rarity);
    row.add(&label("Item level"));
    row.add(&level);
    row.add(&update);
    form.append(&row);
    let hint = note(if ctrl.snapshot().equipped_craft(slot, set).is_some() {
        "Exact values shown below are saved on this build."
    } else {
        "Rare at item level 75 is the starting plan, not an observed item. Set item details or add a modifier to save."
    });
    form.append(&hint);
    let panes = [vertical(6), vertical(6)];
    for p in &panes {
        form.append(p);
    }
    let editor = Rc::new(Editor {
        ctrl,
        slot,
        set,
        pool,
        item: RefCell::new(item),
        changed,
        rarity,
        level,
        panes,
        hint,
        queries: Default::default(),
    });
    editor.redraw();
    let e = Rc::downgrade(&editor);
    update.connect_clicked(move |_| {
        if let Some(e) = e.upgrade() {
            e.level.update();
            let next = e.params();
            e.commit(next);
        }
    });
    let keep = editor.clone();
    form.connect_map(move |_| {
        let _ = &keep;
    });
    replace(host, &form);
}

impl Editor {
    fn params(&self) -> Item {
        let mut i = self.item.borrow().clone();
        i.item_level = self.level.value_as_int() as u16;
        i.rarity = rarity(self.rarity.selected());
        i
    }
    fn commit(self: &Rc<Self>, next: Item) {
        if super::equipped_id(&self.ctrl, self.slot).as_deref() != Some(next.base_id.as_str())
            || (matches!(self.slot, Slot::MainHand | Slot::OffHand)
                && self.ctrl.snapshot().weapon_view != self.set)
        {
            self.hint
                .set_text("The item or weapon set changed. Select the slot again.");
            return;
        }
        let doc = match portable::encode(&next, &self.pool) {
            Ok(doc) => doc,
            Err(e) => {
                self.hint.set_text(&format!("Nothing changed: {e}"));
                return;
            }
        };
        match self.ctrl.edit(|w, r| w.equip_craft(self.slot, &doc, r)) {
            Ok(()) => {
                self.item.replace(next);
                self.hint
                    .set_text("Saved to this item. Its socket plan was kept.");
                self.redraw();
                (self.changed)();
            }
            Err(e) => self.hint.set_text(&e.to_string()),
        }
    }
    fn redraw(self: &Rc<Self>) {
        for (i, side) in [Side::Prefix, Side::Suffix].into_iter().enumerate() {
            let widget = self.section(i, side);
            replace(&self.panes[i], &widget);
        }
    }
    fn section(self: &Rc<Self>, which: usize, side: Side) -> gtk::Box {
        let b = vertical(6);
        b.add_css_class("overview-inventory-panel");
        let s = if side == Side::Prefix {
            "prefix"
        } else {
            "suffix"
        };
        let title = if side == Side::Prefix {
            "Prefixes"
        } else {
            "Suffixes"
        };
        let item = self.item.borrow().clone();
        let current = item
            .explicits
            .iter()
            .filter_map(|roll| {
                self.pool
                    .natural_affixes()
                    .find(|a| a.id == roll.id && a.side == side)
                    .map(|a| (roll, a))
            })
            .collect::<Vec<_>>();
        let count = current.len();
        let cap = match item.rarity {
            Rarity::Magic => 1,
            Rarity::Rare => 3,
            _ => 0,
        };
        b.append(&styled(&format!("{title} · {count}/{cap}"), "title-3"));
        for (roll, a) in current {
            let block = vertical(5);
            block.add_css_class("overview-stat");
            block.append(&label(&a.text));
            let (fields, widgets) = fields(a, Some(roll));
            if let Some((fields, save_fields)) = fields.zip(widgets) {
                block.append(&fields);
                let update = gtk::Button::with_label("Save roll values");
                update.set_widget_name(&format!("inline-save-{s}-roll"));
                update.set_halign(gtk::Align::Start);
                let (e, id) = (Rc::downgrade(self), roll.id.clone());
                update.connect_clicked(move |_| {
                    if let Some(e) = e.upgrade() {
                        let Some(values) = values(&save_fields, &e.hint) else {
                            return;
                        };
                        let mut next = e.params();
                        if let Some(r) = next.explicits.iter_mut().find(|r| r.id == id) {
                            r.rolls = values;
                            e.commit(next);
                        }
                    }
                });
                block.append(&update);
            }
            let remove = gtk::Button::with_label(&format!("Remove {s}"));
            remove.set_halign(gtk::Align::Start);
            let (e, id) = (Rc::downgrade(self), roll.id.clone());
            remove.connect_clicked(move |_| {
                if let Some(e) = e.upgrade() {
                    let mut next = e.params();
                    next.explicits.retain(|r| r.id != id);
                    e.commit(next);
                }
            });
            block.append(&remove);
            b.append(&block);
        }
        let search = gtk::SearchEntry::builder()
            .placeholder_text(format!("Filter {s}…"))
            .build();
        search.set_widget_name(&format!("inline-filter-{s}"));
        search.set_text(&self.queries[which].borrow());
        let list = gtk::DropDown::from_strings(&[]);
        list.set_widget_name(&format!("inline-available-{s}"));
        list.set_enable_search(true);
        list.set_expression(Some(gtk::PropertyExpression::new(
            gtk::StringObject::static_type(),
            gtk::Expression::NONE,
            "string",
        )));
        let factory = gtk::SignalListItemFactory::new();
        factory.connect_setup(|_, object| {
            if let Some(item) = object.downcast_ref::<gtk::ListItem>() {
                let l = gtk::Label::builder()
                    .max_width_chars(40)
                    .width_chars(2)
                    .ellipsize(gtk::pango::EllipsizeMode::End)
                    .xalign(0.)
                    .build();
                item.set_child(Some(&l));
            }
        });
        factory.connect_bind(|_, object| {
            let Some(item) = object.downcast_ref::<gtk::ListItem>() else {
                return;
            };
            let (Some(text), Some(label)) = (
                item.item().and_downcast::<gtk::StringObject>(),
                item.child().and_downcast::<gtk::Label>(),
            ) else {
                return;
            };
            label.set_label(&text.string());
            label.set_tooltip_text(Some(&text.string()));
        });
        list.set_factory(Some(&factory));
        list.set_list_factory(Some(&factory));

        let add = gtk::Button::with_label(&format!("Add {s}"));
        add.set_widget_name(&format!("inline-add-{s}"));
        add.set_halign(gtk::Align::Start);
        let holder = vertical(0);
        let status = note("");
        b.append(&search);
        b.append(&label(&format!("Available {s}")));
        b.append(&list);
        b.append(&holder);
        b.append(&status);
        b.append(&add);
        wire_candidates(
            Rc::downgrade(self),
            which,
            side,
            Picker {
                search,
                list,
                add,
                holder,
                status,
            },
        );
        b
    }
}
type RollFields = Vec<gtk::Entry>;
fn fields(a: &Affix, selected: Option<&RecordedAffix>) -> (Option<gtk::Box>, Option<RollFields>) {
    let Some(bounds) = a.rolls.as_ref() else {
        return (None, None);
    };
    let b = vertical(3);
    let mut fields = Vec::new();
    for (i, bound) in bounds.iter().enumerate() {
        let row = gtk::Box::new(gtk::Orientation::Horizontal, 5);
        let caption = label(&format!("Roll {} ({}–{})", i + 1, bound.min, bound.max));
        caption.set_hexpand(true);
        let entry = gtk::Entry::builder()
            .input_purpose(gtk::InputPurpose::Number)
            .width_chars(7)
            .build();
        entry.set_widget_name(&format!("inline-roll-{i}"));
        entry.set_tooltip_text(Some(&bound.stat_id));
        entry.set_editable(bound.min != bound.max);
        entry.set_text(
            &selected
                .and_then(|r| r.rolls.get(i).copied())
                .unwrap_or(bound.min)
                .to_string(),
        );
        row.append(&caption);
        row.append(&entry);
        b.append(&row);
        fields.push(entry);
    }
    (Some(b), Some(fields))
}
fn values(fields: &RollFields, hint: &gtk::Label) -> Option<Vec<i64>> {
    match fields
        .iter()
        .map(|w| w.text().trim().parse::<i64>())
        .collect::<Result<Vec<_>, _>>()
    {
        Ok(v) => Some(v),
        Err(_) => {
            hint.set_text("Enter a whole number for each roll.");
            None
        }
    }
}
struct Picker {
    search: gtk::SearchEntry,
    list: gtk::DropDown,
    add: gtk::Button,
    holder: gtk::Box,
    status: gtk::Label,
}
fn wire_candidates(e: Weak<Editor>, which: usize, side: Side, w: Picker) {
    let shown = Rc::new(RefCell::new(Vec::<Affix>::new()));
    let form = Rc::new(RefCell::new(Vec::<gtk::Entry>::new()));
    let update: Rc<dyn Fn()> = {
        let (l, b, h, shown, form) = (
            w.list.downgrade(),
            w.add.downgrade(),
            w.holder.downgrade(),
            shown.clone(),
            form.clone(),
        );
        Rc::new(move || {
            let (Some(l), Some(b), Some(h)) = (l.upgrade(), b.upgrade(), h.upgrade()) else {
                return;
            };
            let blank = vertical(0);
            let selected = shown.borrow().get(l.selected() as usize).cloned();
            let (panel, entries) = selected.as_ref().map_or((None, None), |a| fields(a, None));
            replace(&h, &panel.unwrap_or(blank));
            form.replace(entries.unwrap_or_default());
            b.set_sensitive(selected.is_some());
        })
    };
    let refresh: Rc<dyn Fn()> = {
        let (e, q, l, status, shown, update) = (
            e.clone(),
            w.search.downgrade(),
            w.list.downgrade(),
            w.status.downgrade(),
            shown.clone(),
            update.clone(),
        );
        Rc::new(move || {
            let (Some(e), Some(q), Some(l), Some(status)) =
                (e.upgrade(), q.upgrade(), l.upgrade(), status.upgrade())
            else {
                return;
            };
            e.queries[which].replace(q.text().to_string());
            let term = q.text().trim().to_lowercase();
            let base = e.params();
            let mut legal = e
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
                    portable::rows(&probe, &e.pool).is_ok()
                })
                .cloned()
                .collect::<Vec<_>>();
            legal.sort_by(|a, b| {
                a.text
                    .cmp(&b.text)
                    .then(a.item_level.cmp(&b.item_level))
                    .then(a.id.cmp(&b.id))
            });
            let names = legal
                .iter()
                .map(|a| format!("{} · ilvl {}", a.text.replace('\n', " / "), a.item_level))
                .collect::<Vec<_>>();
            status.set_text(if names.is_empty() {
                "No eligible modifiers at these settings."
            } else {
                "New rows start at the verified minimum; change the values before adding if needed."
            });
            let count = names.len();
            shown.replace(legal);
            l.set_model(Some(&gtk::StringList::new(
                &names.iter().map(String::as_str).collect::<Vec<_>>(),
            )));
            l.set_selected(if count == 0 {
                gtk::INVALID_LIST_POSITION
            } else {
                0
            });
            update();
        })
    };
    w.list.connect_selected_notify(move |_| update());
    w.search.connect_search_changed({
        let f = refresh.clone();
        move |_| f()
    });
    w.search.connect_activate({
        let f = refresh.clone();
        move |_| f()
    });
    let (list, shown) = (w.list.downgrade(), shown.clone());
    w.add.connect_clicked(move |_| {
        let (Some(e), Some(list)) = (e.upgrade(), list.upgrade()) else {
            return;
        };
        let Some(a) = shown.borrow().get(list.selected() as usize).cloned() else {
            return;
        };
        let Some(values) = values(&form.borrow(), &e.hint) else {
            return;
        };
        let mut next = e.params();
        next.explicits.push(RecordedAffix {
            id: a.id,
            rolls: values,
        });
        e.commit(next);
    });
    refresh();
}
