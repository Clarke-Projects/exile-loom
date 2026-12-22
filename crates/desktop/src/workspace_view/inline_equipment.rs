//! Slot-first native Equipment: shared doll on the left and the selected slot
//! editor and item evidence on the right, matching the offline HTML workflow.
use super::{
    Catalog, Controller, armory_slot, draft_report, equipped_id, note, replace, slot_name, styled,
    target_items,
};
use crate::{armory, build_view, heading, label, overview_layout::Layout, vertical};
use builds::Build;
use catalog::Module;
use gtk::{glib, prelude::*};
use gtk4 as gtk;
use loadout::{GearClass, Resolver, Slot};
use serde_json::Value;
use std::{
    cell::{Cell, RefCell},
    collections::BTreeSet,
    rc::{Rc, Weak},
    sync::mpsc,
    time::Duration,
};

#[derive(Clone, Copy, PartialEq, Eq)]
enum Source {
    Planned,
    Capture,
}
impl Source {
    fn index(self) -> usize {
        if self == Self::Planned { 0 } else { 1 }
    }
    fn label(self) -> &'static str {
        match self {
            Self::Planned => "Planned gear",
            Self::Capture => "In-game gear",
        }
    }
}
struct GearView {
    ctrl: Controller,
    seed: super::Workspace,
    rows: [Value; 2],
}
fn weapon(slot: Slot) -> bool {
    matches!(slot, Slot::MainHand | Slot::OffHand)
}
impl GearView {
    fn open(root: &Controller, source: Source, rows: [Value; 2], level: Option<u8>) -> Self {
        let c = Catalog::new(root.release());
        let mut seed = super::Workspace::default();
        seed.level = level.filter(|n| (1..=100).contains(n));
        for (i, data) in rows.iter().enumerate() {
            seed.weapon_view = i as u8 + 1;
            for slot in Slot::ALL {
                if i == 1 && !weapon(slot) {
                    continue;
                }
                let row = &data[armory_slot(slot)];
                let Some(id) = row["id"].as_str() else {
                    continue;
                };
                if seed.equip_base(slot, Some(id), &c).is_err() {
                    continue;
                }
                let sockets = row["sockets"]
                    .as_array()
                    .and_then(|rows| {
                        rows.iter()
                            .map(|v| sockets::Socket::from_json(v).ok())
                            .collect::<Option<Vec<_>>>()
                    })
                    .or_else(|| {
                        row["applied_sockets"].as_array().map(|rows| {
                            rows.iter()
                                .map(|v| match v.as_str() {
                                    Some("unknown") => sockets::Socket::Unknown,
                                    Some(id) => sockets::Socket::Filled(id.into()),
                                    None => sockets::Socket::Empty,
                                })
                                .collect()
                        })
                    });
                if sockets.is_some() {
                    // Unsupported historical socket evidence stays on the original card.
                    let _ = seed.set_item_sockets(slot, sockets, &c);
                }
            }
        }
        seed.weapon_view = 1;
        let ctrl = root.for_equipment(source.index(), &seed);
        Self { ctrl, seed, rows }
    }
    fn items(&self, set: u8) -> Value {
        let current = self.ctrl.snapshot();
        if current == self.seed {
            return self.rows[usize::from(set - 1)].clone();
        }
        let base = armory::planned(
            &serde_json::json!({"items":self.seed.items_for_set(self.ctrl.release(),set)}),
        );
        let edited = armory::planned(
            &serde_json::json!({"items":current.items_for_set(self.ctrl.release(),set)}),
        );
        let mut out = self.rows[usize::from(set - 1)].clone();
        for slot in Slot::ALL {
            let k = armory_slot(slot);
            if base[k] == edited[k] {
                continue;
            }
            if edited[k].is_null() {
                if let Some(rows) = out.as_object_mut() {
                    rows.remove(k);
                }
            } else if out[k].is_object()
                && base[k]["id"] == edited[k]["id"]
                && out[k]["id"] == edited[k]["id"]
                && !edited[k]["craft_exact"].is_boolean()
                && !edited[k]["checked_unique_rolls"].is_array()
            {
                // Socket-only edits keep the original tooltip and affixes.
                let Some(row) = out[k].as_object_mut() else {
                    continue;
                };
                for field in [
                    "sockets",
                    "socket_details",
                    "socket_stats",
                    "socket_notes",
                    "applied_sockets",
                    "applied_socket",
                ] {
                    if let Some(value) = edited[k].get(field) {
                        row.insert(field.into(), value.clone());
                    } else {
                        row.remove(field);
                    }
                }
            } else {
                out[k] = edited[k].clone();
            }
        }
        out
    }
}
pub struct References {
    pub plan: Value,
    pub capture: Option<Value>,
}
#[derive(Clone)]
struct OptionRow {
    id: String,
    name: String,
    category: String,
    class: GearClass,
    unique: bool,
    base_name: String,
    base_level: Option<u64>,
}

const STAT_SCAN_SCOPE: &str = "Find magic or rare candidates in the searched item classes with any wanted modifier. Modifiers can match across classes; no minimum rolls or exact item names are required.";

fn omitted_stat_scan_affixes(count: usize) -> String {
    if count == 0 {
        String::new()
    } else {
        format!(" Unsearchable modifier lines omitted: {count}.")
    }
}

struct Screen {
    ctrl: Controller,
    build: Build,
    references: Option<References>,
    planned: Option<GearView>,
    capture: GearView,
    source: Cell<Source>,
    slot: Cell<&'static str>,
    board: gtk::Box,
    editor: gtk::Box,
    preview: gtk::Box,
    stats: gtk::Box,
    counts: gtk::Label,
    live: RefCell<Option<gtk::Label>>,
    stats_jump: gtk::Button,
    copy_stat_scan: gtk::Button,
    catalog: RefCell<Option<Result<Vec<OptionRow>, String>>>,
    pools: super::inline_rolls::Pools,
    sources: [gtk::ToggleButton; 2],
    first: gtk::ToggleButton,
    second: gtk::ToggleButton,
    updating: Cell<bool>,
    search_hint: RefCell<Option<String>>,
    action_status: gtk::Label,
    request: Cell<u64>,
    editing: Cell<bool>,
    edit_item: gtk::Button,
}
fn pick_catalog(release: &std::path::Path) -> Result<Vec<OptionRow>, String> {
    let c = Catalog::new(release);
    let mut out = Vec::new();
    for module in [Module::Bases, Module::Uniques] {
        let rows = catalog::equipment_picker_entries(release, module).map_err(|e| e.to_string())?;
        for entry in rows {
            let unique = module == Module::Uniques;
            let (category, base_name, base_level) = if unique {
                let Some(record) = c.gear_record(Slot::MainHand, &entry.id) else {
                    continue;
                };
                (
                    record["category"]
                        .as_str()
                        .unwrap_or(&entry.category)
                        .to_owned(),
                    record["baseName"]
                        .as_str()
                        .unwrap_or(&entry.name)
                        .to_owned(),
                    record["requirements"]["level"].as_u64(),
                )
            } else {
                let Ok(detail) = serde_json::from_str::<Value>(&entry.detail) else {
                    continue;
                };
                if detail["state"] != "released" {
                    continue;
                }
                (
                    entry.category,
                    entry.name.clone(),
                    detail["requirements"]["level"].as_u64(),
                )
            };
            if let Some(class) = GearClass::from_base_category(&category)
                && catalog::player_equipment_name(&base_name)
            {
                out.push(OptionRow {
                    id: entry.id,
                    name: entry.name,
                    category,
                    class,
                    unique,
                    base_name,
                    base_level,
                });
            }
        }
    }
    out.sort_by(|a, b| {
        a.name
            .to_lowercase()
            .cmp(&b.name.to_lowercase())
            .then(a.id.cmp(&b.id))
    });
    Ok(out)
}

fn gear_views(ctrl: &Controller, references: Option<&References>) -> (Option<GearView>, GearView) {
    let empty = || Value::Object(Default::default());
    let planned_view = references.map(|r| {
        let first = armory::planned(&r.plan);
        let mut second = first.clone();
        if let Some(items) = second.as_object_mut() {
            items.remove("main");
            items.remove("off");
        }
        GearView::open(
            ctrl,
            Source::Planned,
            [first, second],
            r.plan["level"].as_u64().and_then(|n| n.try_into().ok()),
        )
    });
    let capture_view = references
        .and_then(|r| {
            let source = r.capture.as_ref()?;
            let plan = armory::planned(&r.plan);
            let mut sets = ["I", "II"]
                .map(|set| build_view::captured_gear(ctrl.release(), source, &plan, set));
            let recorded = if source["current"]["weaponSet"] == "II" {
                1
            } else {
                0
            };
            let other = 1 - recorded;
            for slot in Slot::ALL.into_iter().filter(|s| !weapon(*s)) {
                let k = armory_slot(slot);
                if sets[recorded][k].is_object() {
                    sets[other][k] = sets[recorded][k].clone();
                } else if let Some(items) = sets[other].as_object_mut() {
                    items.remove(k);
                }
            }
            Some(GearView::open(
                ctrl,
                Source::Capture,
                sets,
                source["sheet"]["stats"]["level"]
                    .as_u64()
                    .and_then(|n| n.try_into().ok()),
            ))
        })
        .unwrap_or_else(|| GearView::open(ctrl, Source::Capture, [empty(), empty()], None));
    (planned_view, capture_view)
}

pub(crate) fn reference_model(
    ctrl: &Controller,
    references: &References,
) -> (Value, Option<Value>) {
    let mut model = references.plan.clone();
    let mut capture = references.capture.clone();
    let saved = ctrl.snapshot();
    if saved.equipment_edits.iter().all(Option::is_none) {
        return (model, capture);
    }
    let (planned, observed) = gear_views(ctrl, Some(references));
    if let Some(view) = planned.filter(|_| saved.equipment_edits[Source::Planned.index()].is_some())
    {
        let first = view.items(1);
        let second = view.items(2);
        // Existing worksheet effects still run on untouched slots; changed
        // placements come exclusively from the shared equipment editor.
        let key = builds::socket_projection::KEY;
        if let Some(placements) = model[key]["placements"].as_array_mut() {
            placements.retain(|p| {
                p["slot"].as_str().is_some_and(|k| {
                    first[k]["id"] == view.rows[0][k]["id"]
                        && first[k]["sockets"] == view.rows[0][k]["sockets"]
                        && first[k]["applied_sockets"] == view.rows[0][k]["applied_sockets"]
                })
            });
        }
        model["items"] = Value::Array(
            first
                .as_object()
                .into_iter()
                .flat_map(|m| m.iter())
                .map(|(slot, item)| {
                    let mut row = item.clone();
                    row["slot"] = serde_json::json!(slot);
                    row
                })
                .collect(),
        );
        model["_equipment_plan_set_ii"] = second;
    }
    if saved.equipment_edits[Source::Capture.index()].is_some()
        && let Some(record) = capture.as_mut()
    {
        record["_equipment_capture_sets"] =
            serde_json::json!([observed.items(1), observed.items(2)]);
        model["_equipment_capture_sets"] = record["_equipment_capture_sets"].clone();
    }
    (model, capture)
}

pub fn page(
    build: Build,
    ctrl: Controller,
    references: Option<References>,
    legacy: Option<gtk::Box>,
) -> gtk::Widget {
    let doc = vertical(13);
    doc.set_margin_start(20);
    doc.set_margin_end(20);
    doc.set_margin_top(18);
    doc.set_margin_bottom(20);
    let scroll = gtk::ScrolledWindow::builder()
        .child(&doc)
        .hscrollbar_policy(gtk::PolicyType::Never)
        .vscrollbar_policy(gtk::PolicyType::Automatic)
        .vexpand(true)
        .hexpand(true)
        .build();
    scroll.set_widget_name("inline-equipment");
    let title = vertical(4);
    title.append(&styled("EXILE LOOM  /  LOADOUT", "kicker"));
    title.append(&heading("Equipment"));
    let commands = crate::skill_layout::Rows::wrap(true);
    let capture = gtk::ToggleButton::with_label("In-game gear");
    let planned = gtk::ToggleButton::with_label("Planned gear");
    for w in [&capture, &planned] {
        w.add_css_class("overview-gear-mode");
        commands.add(w);
    }
    capture.set_widget_name("inline-source-capture");
    planned.set_widget_name("inline-source-plan");
    capture.set_group(Some(&planned));
    planned.set_active(true);
    let copy_loadout = gtk::Button::with_label("Copy loadout search");
    copy_loadout.set_widget_name("inline-copy-loadout-search");
    copy_loadout.set_tooltip_text(Some("Copy one English PoE2 vendor or stash search for the displayed source and weapon set. Finds similar gear by stat, exact uniques, and base-only targets."));
    commands.add(&copy_loadout);
    let copy_stat_scan = gtk::Button::with_label("Copy loadout stat scan");
    copy_stat_scan.set_widget_name("inline-copy-loadout-stat-scan");
    commands.add(&copy_stat_scan);
    let deck = gtk::Stack::new();
    deck.set_hhomogeneous(false);
    deck.set_vhomogeneous(false);
    deck.set_vexpand(true);
    deck.add_named(&scroll, Some("inline"));
    if let Some(legacy) = legacy {
        deck.add_named(&legacy, Some("legacy"));
        let legacy_button = gtk::Button::with_label("Reference tools");
        let s = deck.downgrade();
        legacy_button.connect_clicked(move |_| {
            if let Some(s) = s.upgrade() {
                s.set_visible_child_name("legacy");
            }
        });
        commands.add(&legacy_button);
    }
    deck.set_visible_child_name("inline");
    doc.append(&Layout::columns(&title, &commands, 775, 42));
    let left = vertical(11);
    left.add_css_class("overview-inventory-panel");
    let counts = note("");
    left.append(&counts);
    let sets = crate::skill_layout::Rows::wrap(false);
    let first = gtk::ToggleButton::with_label("Set I");
    let second = gtk::ToggleButton::with_label("Set II");
    second.set_group(Some(&first));
    for set in [&first, &second] {
        set.add_css_class("overview-gear-mode");
        sets.add(set);
    }
    left.append(&sets);
    let board = vertical(0);
    left.append(&board);

    let right = vertical(12);
    let edit_area = vertical(10);
    edit_area.add_css_class("overview-inventory-panel");
    edit_area.set_widget_name("equipment-inline-editor-pane");
    let editor = vertical(8);
    let preview = vertical(0);
    let edit_item = gtk::Button::with_label("Edit item");
    edit_item.set_widget_name("inline-edit-item");
    edit_item.set_halign(gtk::Align::Start);
    let action_status = note("");
    action_status.set_widget_name("inline-item-action-status");
    action_status.set_visible(false);
    edit_area.append(&action_status);
    edit_area.append(&editor);
    edit_area.append(&preview);
    edit_area.append(&edit_item);
    right.append(&edit_area);
    let stats = vertical(0);
    right.append(&stats);
    let stats_jump = gtk::Button::with_label("View all Character Stats");
    stats_jump.set_halign(gtk::Align::Start);
    build_view::connect_anchor(&stats_jump, &scroll, &doc, &stats);
    // The same button moves with the editor when a slot is chosen.
    let columns = Layout::columns(&left, &right, 790, 58);
    columns.set_widget_name("equipment-inline-columns");
    doc.append(&columns);

    let (planned_view, capture_view) = gear_views(&ctrl, references.as_ref());
    let s = Rc::new(Screen {
        ctrl,
        build,
        references,
        planned: planned_view,
        capture: capture_view,
        source: Cell::new(Source::Planned),
        slot: Cell::new("main"),
        board,
        editor,
        preview,
        stats,
        counts,
        live: RefCell::default(),
        stats_jump,
        copy_stat_scan: copy_stat_scan.clone(),
        catalog: RefCell::default(),
        pools: Rc::default(),
        sources: [planned.clone(), capture.clone()],
        first: first.clone(),
        second: second.clone(),
        updating: Cell::new(false),
        search_hint: RefCell::default(),
        action_status,
        request: Cell::new(0),
        editing: Cell::new(false),
        edit_item,
    });
    {
        let weak = Rc::downgrade(&s);
        s.edit_item.connect_clicked(move |_| {
            if let Some(s) = weak.upgrade() {
                s.editing.set(true);
                s.redraw_editor();
                s.update_edit_visibility();
            }
        });
    }
    s.update_edit_visibility();
    for (copy, stat_scan) in [(copy_loadout, false), (copy_stat_scan, true)] {
        let weak = Rc::downgrade(&s);
        copy.connect_clicked(move |button| {
            let Some(s) = weak.upgrade() else { return };
            let items = s.search_items();
            if !stat_scan {
                match app_core::gear_search::loadout_query(&items) {
                    Ok(query) => {
                        button.clipboard().set_text(&query.text);
                        s.show_item_action(&format!(
                            "Loadout search copied. Paste it with the quotes into an English PoE2 vendor or stash search box.{}",
                            if query.omitted_affixes == 0 {
                                String::new()
                            } else {
                                format!(" All slots covered; {} modifier lines not included.", query.omitted_affixes)
                            }
                        ));
                    }
                    Err(e) => s.show_item_action(&format!("Loadout search unavailable: {e}")),
                }
                return;
            }
            let queries = app_core::gear_search::loadout_stat_queries(&items);
            let name = "Loadout stat scan";
            match queries {
                Ok(queries) if queries.len() == 1 => {
                    let query = &queries[0];
                    button.clipboard().set_text(&query.text);
                    s.show_item_action(&format!("{name} copied. Paste it, including the quotes, into an English PoE2 vendor or stash search box.{}",
                        omitted_stat_scan_affixes(query.omitted_affixes)));
                }
                Ok(queries) if !queries.is_empty() => s.show_loadout_searches(button, queries),
                Ok(_) => s.show_item_action("There are no equipped items to search for in this loadout."),
                Err(e) => s.show_item_action(&format!("{name} unavailable: {e}")),
            }
        });
    }
    deck.set_widget_name("inline-equipment-deck");
    let actions = gtk::gio::SimpleActionGroup::new();
    let edit_slot = gtk::gio::SimpleAction::new(
        "edit-slot",
        Some(<(String, u8, String)>::static_variant_type().as_ref()),
    );
    let (screen, deck_weak, viewport) = (Rc::downgrade(&s), deck.downgrade(), scroll.downgrade());
    edit_slot.connect_activate(move |_, arg| {
        let (Some(s), Some(d), Some((source, set, slot))) = (
            screen.upgrade(),
            deck_weak.upgrade(),
            arg.and_then(|v| v.get::<(String, u8, String)>()),
        ) else {
            return;
        };
        let Some(key) = slot_key(&slot) else { return };
        let source = if source == "capture" {
            Source::Capture
        } else {
            Source::Planned
        };
        s.slot.set(key);
        s.editing.set(true);
        s.search_hint.take();
        d.set_visible_child_name("inline");
        s.sources[source.index()].set_active(true);
        s.set_source(source);
        if matches!(set, 1 | 2) {
            s.set_weapon_view(set);
        }
        s.redraw();
        if let Some(scroll) = viewport.upgrade() {
            scroll.vadjustment().set_value(0.);
            if s.current_slot()
                .is_some_and(|slot| equipped_id(s.gear(), slot).is_none())
            {
                reveal_item_search(&scroll, &s.editor);
            }
        }
    });
    actions.add_action(&edit_slot);
    deck.insert_action_group("equipment", Some(&actions));
    let keep = s.clone();
    scroll.connect_map(move |_| {
        keep.redraw();
    });
    for (button, mode) in [(capture, Source::Capture), (planned, Source::Planned)] {
        let weak = Rc::downgrade(&s);
        button.connect_toggled(move |w| {
            if w.is_active()
                && let Some(s) = weak.upgrade()
            {
                s.set_source(mode);
            }
        });
    }
    for (button, set) in [(first, 1), (second, 2)] {
        let weak = Rc::downgrade(&s);
        button.connect_toggled(move |w| {
            if w.is_active() {
                let Some(s) = weak.upgrade() else { return };
                if s.updating.get() {
                    return;
                }
                s.set_weapon_view(set);
                s.redraw();
            }
        });
    }
    // Reference tools remain reachable but separate from borrowed observations.
    let legacy_tab = deck.child_by_name("legacy");
    if let Some(legacy_tab) = legacy_tab.and_downcast::<gtk::Box>() {
        let back = gtk::Button::with_label("Back to Equipment");
        back.set_halign(gtk::Align::Start);
        let d = deck.downgrade();
        back.connect_clicked(move |_| {
            if let Some(d) = d.upgrade() {
                d.set_visible_child_name("inline");
            }
        });
        legacy_tab.prepend(&back);
    }
    s.redraw();
    let release = s.ctrl.release().to_owned();
    let (tx, rx) = mpsc::channel();
    std::thread::spawn(move || {
        let _ = tx.send(pick_catalog(&release));
    });
    let weak = Rc::downgrade(&s);
    gtk::glib::timeout_add_local(Duration::from_millis(40), move || {
        let Some(s) = weak.upgrade() else {
            return gtk::glib::ControlFlow::Break;
        };
        match rx.try_recv() {
            Ok(result) => {
                s.catalog.replace(Some(result));
                s.redraw_editor();
            }
            Err(mpsc::TryRecvError::Disconnected) => {
                s.catalog
                    .replace(Some(Err("Item catalogue could not be opened.".into())));
                s.redraw_editor();
            }
            Err(mpsc::TryRecvError::Empty) => return gtk::glib::ControlFlow::Continue,
        }
        gtk::glib::ControlFlow::Break
    });
    // This widget is a child of a vertical GtkBox in window_session.
    // The custom width cap does not inherit GtkStack's expand property.
    let frame = Layout::center(&deck, 1460);
    frame.set_vexpand(true);
    frame.upcast()
}

impl Screen {
    fn gear(&self) -> &Controller {
        match self.source.get() {
            Source::Capture => &self.capture.ctrl,
            Source::Planned => self.planned.as_ref().map_or(&self.ctrl, |v| &v.ctrl),
        }
    }
    fn set_name(&self) -> &'static str {
        if self.gear().snapshot().weapon_view == 2 {
            "II"
        } else {
            "I"
        }
    }
    fn set_weapon_view(&self, set: u8) {
        let ctrl = self.gear();
        if ctrl.snapshot().weapon_view == set {
            return;
        }
        if ctrl.equipment_parent.is_some() {
            ctrl.workspace.borrow_mut().weapon_view = set;
        } else if let Err(e) = ctrl.edit(|w, _| {
            w.weapon_view = set;
            Ok(())
        }) {
            self.show_item_action(&e.to_string());
        }
    }
    fn current_slot(&self) -> Option<Slot> {
        Slot::ALL
            .into_iter()
            .find(|&s| armory_slot(s) == self.slot.get())
    }
    fn equip(
        self: &Rc<Self>,
        slot: Slot,
        id: String,
        hint: Option<String>,
        status: &gtk::Label,
        button: &gtk::Button,
    ) {
        if equipped_id(self.gear(), slot).as_deref() == Some(id.as_str()) {
            return;
        }
        let source = self.source.get();
        let before = equipped_id(self.gear(), slot);
        let set = self.gear().snapshot().weapon_view;
        let token = self.request.get().wrapping_add(1);
        self.request.set(token);
        let apply = {
            let (this, b, status, id) = (
                Rc::downgrade(self),
                button.downgrade(),
                status.downgrade(),
                id.clone(),
            );
            move |loaded: Option<Result<Rc<crafting::workbench::Pool>, String>>| {
                let Some(s) = this.upgrade() else { return };
                if s.request.get() != token
                    || s.source.get() != source
                    || s.current_slot() != Some(slot)
                    || s.gear().snapshot().weapon_view != set
                    || equipped_id(s.gear(), slot) != before
                {
                    if s.request.get() == token {
                        s.show_item_action(
                            "Item not equipped: slot, set or item changed while checking.",
                        );
                    }
                    return;
                }
                let doc = match &loaded {
                    Some(Ok(pool)) => {
                        let item = crafting::workbench::Item::ordinary(
                            &id,
                            75,
                            crafting::workbench::Rarity::Rare,
                            Vec::new(),
                        );
                        match crafting::workbench::portable::encode(&item, pool) {
                            Ok(doc) => {
                                s.pools.borrow_mut().insert(id.clone(), pool.clone());
                                Some(doc)
                            }
                            Err(e) => {
                                if let Some(status) = status.upgrade() {
                                    status.set_text(&e.to_string());
                                    s.show_item_action(&format!("Item not equipped: {e}"));
                                }
                                if let Some(b) = b.upgrade() {
                                    b.set_sensitive(true);
                                }
                                return;
                            }
                        }
                    }
                    _ => None,
                };
                match s.gear().edit(|w, r| match doc.as_ref() {
                    Some(doc) => w.equip_craft(slot, doc, r),
                    None => w.equip_base(slot, Some(&id), r),
                }) {
                    Ok(()) => {
                        let name = Catalog::new(s.ctrl.release())
                            .gear_record(slot, &id)
                            .and_then(|r| r["name"].as_str().map(str::to_owned))
                            .unwrap_or_else(|| id.clone());
                        let readback = equipped_id(s.gear(), slot).as_deref() == Some(id.as_str());
                        if readback {
                            let context = if matches!(slot, Slot::MainHand | Slot::OffHand) {
                                format!(" · Set {}", if set == 2 { "II" } else { "I" })
                            } else {
                                String::new()
                            };
                            let suffix = if matches!(&loaded, Some(Err(_))) {
                                " · base saved; the modifier pool could not be loaded."
                            } else {
                                "."
                            };
                            s.show_item_action(&format!(
                                "Equipped {name} in {}{context}{suffix}",
                                slot_name(slot)
                            ));
                        } else {
                            s.show_item_action("Save returned without the expected item. Reopen this build before editing.");
                        }
                        s.search_hint.replace(hint.clone());
                        s.redraw();
                    }
                    Err(error) => {
                        if let Some(status) = status.upgrade() {
                            status.set_text(&error.to_string());
                            s.show_item_action(&format!("Item not equipped: {error}"));
                        }
                        if let Some(b) = b.upgrade() {
                            b.set_sensitive(true);
                        }
                    }
                }
            }
        };
        if !super::supported_ordinary(&self.ctrl, &id) {
            apply(None);
            return;
        }
        let cached = self.pools.borrow().get(&id).cloned();
        if let Some(pool) = cached {
            apply(Some(Ok(pool)));
            return;
        }
        self.show_item_action("Checking the selected item’s prefix and suffix pool…");
        status.set_text("Checking the item's prefix and suffix pool…");
        button.set_sensitive(false);
        let (tx, rx) = mpsc::channel();
        let release = self.ctrl.release().to_owned();
        std::thread::spawn(move || {
            let _ =
                tx.send(crafting::workbench::Pool::load(&release, &id).map_err(|e| e.to_string()));
        });
        let screen = Rc::downgrade(self);
        gtk::glib::timeout_add_local(Duration::from_millis(32), move || {
            if screen.upgrade().is_none() {
                return gtk::glib::ControlFlow::Break;
            }
            match rx.try_recv() {
                Ok(value) => apply(Some(value.map(Rc::new))),
                Err(mpsc::TryRecvError::Disconnected) => {
                    apply(Some(Err("Equipment verification worker stopped.".into())))
                }
                Err(mpsc::TryRecvError::Empty) => return gtk::glib::ControlFlow::Continue,
            }
            gtk::glib::ControlFlow::Break
        });
    }
    fn current_items(&self) -> Value {
        let set = self.gear().snapshot().weapon_view;
        match self.source.get() {
            Source::Capture => self.capture.items(set),
            Source::Planned => self.planned.as_ref().map_or_else(
                || armory::planned(&target_items(&self.ctrl.snapshot(), self.ctrl.release())),
                |v| v.items(set),
            ),
        }
    }
    fn set_source(self: &Rc<Self>, source: Source) {
        if self.source.replace(source) != source {
            self.request.set(self.request.get().wrapping_add(1));
            self.search_hint.take();
            self.show_item_action("");
            self.redraw();
        }
    }
    fn redraw(self: &Rc<Self>) {
        self.updating.set(true);
        let set = self.gear().snapshot().weapon_view;
        if set == 2 {
            self.second.set_active(true)
        } else {
            self.first.set_active(true)
        }
        self.updating.set(false);
        self.render_data();
        self.redraw_editor();
        self.update_edit_visibility();
    }
    fn search_items(&self) -> Value {
        app_core::gear_search::with_catalog_identities(
            &self.current_items(),
            &Catalog::new(self.ctrl.release()),
        )
    }
    fn render_data(self: &Rc<Self>) {
        let data = self.current_items();
        let stat_scan = app_core::gear_search::loadout_stat_queries(&self.search_items());
        self.copy_stat_scan.set_sensitive(stat_scan.is_ok());
        match stat_scan {
            Ok(_) => self.copy_stat_scan.set_tooltip_text(Some(STAT_SCAN_SCOPE)),
            Err(e) => self.copy_stat_scan.set_tooltip_text(Some(&e.to_string())),
        }
        let n = data
            .as_object()
            .map_or(0, |m| m.values().filter(|v| v.is_object()).count());
        self.counts.set_text(&format!(
            "{n} items · {} · Set {}",
            self.source.get().label(),
            self.set_name()
        ));
        let weak = Rc::downgrade(self);
        let board = armory::silhouette(
            &data,
            Some(self.slot.get()),
            Rc::new(move |id| {
                if let Some(s) = weak.upgrade()
                    && let Some(key) = slot_key(id)
                {
                    s.slot.set(key);
                    s.editing.set(false);
                    s.redraw_editor();
                    s.redraw_preview();
                    s.update_edit_visibility();
                }
            }),
        );
        replace(&self.board, &board);
        self.redraw_preview();
    }
    fn show_loadout_searches(
        &self,
        button: &gtk::Button,
        queries: Vec<app_core::gear_search::Query>,
    ) {
        let window = gtk::Window::builder()
            .title("Loadout stat scan")
            .modal(true)
            .default_width(620)
            .default_height(440)
            .build();
        if let Some(parent) = button.root().and_downcast::<gtk::Window>() {
            window.set_transient_for(Some(&parent));
            window.set_destroy_with_parent(true);
        }
        let card = vertical(10);
        card.set_margin_start(16);
        card.set_margin_end(16);
        card.set_margin_top(16);
        card.set_margin_bottom(16);
        let details = label(&format!(
            "Paste one part at a time, including the quotes, into an English PoE2 vendor or stash search box. {STAT_SCAN_SCOPE}{}",
            omitted_stat_scan_affixes(queries.first().map_or(0, |q| q.omitted_affixes))
        ));
        details.set_wrap(true);
        card.append(&details);
        let status = note("");
        card.append(&status);
        let total = queries.len();
        for (index, query) in queries.into_iter().enumerate() {
            let n = index + 1;
            let controls = vertical(5);
            let text = label(&query.text);
            text.set_selectable(true);
            text.set_wrap(true);
            text.set_wrap_mode(gtk::pango::WrapMode::WordChar);
            controls.append(&text);
            let copy = gtk::Button::with_label(&format!("Copy part {n} of {total}"));
            copy.set_halign(gtk::Align::Start);
            copy.set_widget_name(&format!("inline-copy-loadout-part-{n}"));
            let status = status.downgrade();
            copy.connect_clicked(move |copy| {
                copy.clipboard().set_text(&query.text);
                if let Some(status) = status.upgrade() {
                    status.set_text(&format!("Part {n} copied."));
                }
            });
            controls.append(&copy);
            card.append(&controls);
        }
        let done = gtk::Button::with_label("Done");
        done.set_halign(gtk::Align::Start);
        let close = window.downgrade();
        done.connect_clicked(move |_| {
            if let Some(window) = close.upgrade() {
                window.close();
            }
        });
        card.append(&done);
        let scroll = gtk::ScrolledWindow::builder()
            .child(&card)
            .hscrollbar_policy(gtk::PolicyType::Never)
            .build();
        window.set_child(Some(&scroll));
        window.present();
    }
    fn redraw_preview(&self) {
        let data = self.current_items();
        let row: armory::SocketPanel = Rc::new({
            let (goto, data, status, release) = (
                self.stats_jump.downgrade(),
                data.clone(),
                self.action_status.downgrade(),
                self.ctrl.release().to_owned(),
            );
            move |slot| {
                let b = vertical(6);
                if data[slot].is_null() {
                    return None;
                }
                let controls = crate::skill_layout::Rows::wrap(false);
                let stats = gtk::Button::with_label("See stat contributions");
                let goto = goto.clone();
                stats.connect_clicked(move |_| {
                    if let Some(goto) = goto.upgrade() {
                        goto.emit_clicked();
                    }
                });
                controls.add(&stats);
                let typed_slot = Slot::ALL.into_iter().find(|&s| armory_slot(s) == slot)?;
                let name = if typed_slot == Slot::Helmet {
                    "Helm"
                } else {
                    slot_name(typed_slot)
                };
                let copy = gtk::Button::with_label(&format!("Copy {name} search"));
                copy.set_widget_name("inline-copy-slot-search");
                copy.set_tooltip_text(Some("English PoE2 vendor or stash search. This finds candidates, not minimum roll values or guaranteed upgrades."));
                let row = app_core::gear_search::with_catalog_identity(
                    &data[slot],
                    typed_slot,
                    &Catalog::new(&release),
                );
                let status = status.clone();
                copy.connect_clicked(move |copy| {
                    let Some(status) = status.upgrade() else { return };
                    match app_core::gear_search::slot_query(&row) {
                        Ok(query) => {
                            copy.clipboard().set_text(&query.text);
                            let scope = match query.kind {
                                app_core::gear_search::Kind::Bases => "item base",
                                app_core::gear_search::Kind::Unique => "named unique",
                                app_core::gear_search::Kind::Affixes => "wanted modifier types",
                            };
                            let omitted = match query.omitted_affixes {
                                0 => String::new(),
                                1 => " One recorded modifier could not be included.".to_owned(),
                                n => format!(" {n} recorded modifiers could not be included."),
                            };
                            status.set_text(&format!("{name} search copied ({scope}).{omitted} Paste it with the quotes into an English PoE2 vendor or stash search box."));
                        }
                        Err(e) => status.set_text(&format!("{name} search unavailable: {e}")),
                    }
                    status.set_visible(true);
                });
                controls.add(&copy);
                if let Some(id) = data[slot]["id"]
                    .as_str()
                    .filter(|s| s.starts_with("Metadata/Items/") || s.starts_with("unique:"))
                {
                    let id = id.to_owned();
                    let codex = gtk::Button::with_label("Database record");
                    codex.connect_clicked(move |button| {
                        crate::codex_view::open_item_from_widget(button.upcast_ref(), &id)
                    });
                    controls.add(&codex);
                }
                b.append(&controls);
                Some(b)
            }
        });
        replace(
            &self.preview,
            &armory::selected_item_card(&data, self.slot.get(), Some(&row), false),
        );
        if let (Source::Capture, Some(source)) = (
            self.source.get(),
            self.references.as_ref().and_then(|r| r.capture.as_ref()),
        ) {
            let panel = vertical(5);
            panel.append(&note(
                "Original game capture. These recorded totals do not change with manual edits.",
            ));
            panel.append(&build_view::captured_sheet(source, self.set_name()));
            replace(&self.stats, &panel);
        } else if let (Source::Planned, Some(reference)) =
            (self.source.get(), self.references.as_ref())
        {
            replace(
                &self.stats,
                &build_view::planned_reference_sheet(&{
                    let mut model = reference.plan.clone();
                    model["items"] = Value::Array(
                        data.as_object()
                            .into_iter()
                            .flat_map(|rows| rows.values())
                            .cloned()
                            .collect(),
                    );
                    model
                }),
            );
        } else {
            replace(
                &self.stats,
                &super::draft_overview::known_sheet(&self.build, self.gear()),
            );
        }
        if let Some(l) = self.live.borrow().as_ref() {
            let w = self.gear().snapshot();
            l.set_text(&match draft_report(&self.build,self.gear(),None){
                Ok(r)=>format!(
                    "{} · Set {} · verified editor subtotals · Life {} · Mana {} · known Spirit {} · recorded resistances {:+}% Fire / {:+}% Cold / {:+}% Lightning / {:+}% Chaos",
                    self.source.get().label(),if w.weapon_view==2{"II"}else{"I"},r.known_life.map_or("—".into(),|n|n.to_string()),
                    r.known_mana.map_or("—".into(),|n|n.to_string()),r.known_spirit,r.resistance_contributions[0],
                    r.resistance_contributions[1],r.resistance_contributions[2],r.resistance_contributions[3]),
                Err(e)=>format!("Character subtotals unavailable: {e}"),
            });
        }
    }
    fn update_edit_visibility(self: &Rc<Self>) {
        let editing = self.editing.get();
        self.editor.set_visible(editing);
        self.preview.set_visible(!editing);
        self.edit_item.set_visible(!editing);
    }
    fn redraw_editor(self: &Rc<Self>) {
        // The heading and actions remain in the selected slot pane; only its
        // controls are replaced. Editing a roll/socket refreshes just data.
        let b = vertical(8);
        self.live.take();
        if self.stats_jump.parent().is_some()
            && let Some(old) = self.stats_jump.parent().and_downcast::<gtk::Box>()
        {
            old.remove(&self.stats_jump);
        }
        let Some(slot) = self.current_slot() else {
            b.append(&styled("Selected slot", "title-2"));
            b.append(&note("Ordinary charm planning is not modeled here."));
            replace(&self.editor, &b);
            return;
        };
        let name = slot_name(slot);
        let back = gtk::Button::with_label("Back to item info");
        back.set_widget_name("inline-back-to-info");
        back.set_halign(gtk::Align::Start);
        let weak_back = Rc::downgrade(self);
        back.connect_clicked(move |_| {
            if let Some(s) = weak_back.upgrade() {
                s.editing.set(false);
                s.redraw_editor();
                s.update_edit_visibility();
            }
        });
        b.append(&back);
        b.append(&styled(&format!("Edit {name}"), "title-2"));
        if matches!(slot, Slot::Charm1 | Slot::Charm2 | Slot::Charm3) {
            b.append(&note("Planned charm position. The belt and other modifiers determine which positions are available in-game."));
        }

        let live = note("");
        live.add_css_class("overview-stat");
        b.append(&live);
        b.append(&self.stats_jump);
        self.live.replace(Some(live));
        let row = crate::skill_layout::Rows::wrap(false);
        row.add(&label("Character level"));
        let lvl = gtk::SpinButton::with_range(1., 100., 1.);
        lvl.set_numeric(true);
        lvl.set_widget_name("equipment-planner-level");
        lvl.set_value(f64::from(self.gear().snapshot().level.unwrap_or(1)));
        row.add(&lvl);
        let save = gtk::Button::with_label("Save level");
        save.set_widget_name("equipment-save-level");
        row.add(&save);
        let status = note(if self.gear().snapshot().level.is_none() {
            "Level not recorded. Level-dependent socket effects are not counted."
        } else {
            "Updates this gear source only."
        });
        b.append(&row);
        b.append(&status);
        let weak = Rc::downgrade(self);
        save.connect_clicked(move |_| {
            if let Some(s) = weak.upgrade() {
                lvl.update();
                match s.gear().edit(|w, _| {
                    w.level = Some(lvl.value_as_int() as u8);
                    Ok(())
                }) {
                    Ok(()) => {
                        status.set_text("Saved character level.");
                        s.render_data();
                    }
                    Err(e) => status.set_text(&e.to_string()),
                }
            }
        });
        if let Some(id) = equipped_id(self.gear(), slot) {
            if Catalog::new(self.ctrl.release())
                .gear_record(slot, &id)
                .is_some_and(|r| {
                    r["name"]
                        .as_str()
                        .is_some_and(|n| !catalog::player_equipment_name(n))
                        || r["baseName"]
                            .as_str()
                            .is_some_and(|n| !catalog::player_equipment_name(n))
                })
            {
                b.append(&note("This saved item has an internal catalog name. It is retained for review but is not offered for new equipment choices."));
            }
            let changed: Rc<dyn Fn()> = {
                let e = Rc::downgrade(self);
                Rc::new(move || {
                    if let Some(s) = e.upgrade() {
                        s.render_data();
                    }
                })
            };
            b.append(&super::socket_editor::inline(
                self.gear().clone(),
                slot,
                changed.clone(),
            ));
            let baseline = self.current_items();
            let item = &baseline[self.slot.get()];
            if item["craft_exact"] == true
                || !item["lines"].as_array().is_some_and(|v| !v.is_empty())
                || item["rarity"] == "Unique"
            {
                b.append(&super::inline_rolls::pane(
                    self.gear().clone(),
                    slot,
                    id,
                    self.pools.clone(),
                    changed,
                ));
            } else {
                b.append(&note("Recorded affixes are preserved. Choose a replacement base or equip a saved craft to replace them."));
            }
        }
        self.picker(&b, slot);
        replace(&self.editor, &b);
        self.redraw_preview();
    }
    fn show_item_action(&self, message: &str) {
        self.action_status.set_text(message);
        self.action_status.set_visible(!message.is_empty());
    }
    fn has_bow(&self) -> bool {
        equipped_id(self.gear(), Slot::MainHand)
            .and_then(|id| Catalog::new(self.ctrl.release()).gear(&id))
            .is_some_and(|g| g.class == GearClass::Bow)
    }
    fn picker(self: &Rc<Self>, b: &gtk::Box, slot: Slot) {
        let catalog = self.catalog.borrow();
        let Some(loaded) = catalog.as_ref() else {
            b.append(&note("Loading eligible items…"));
            return;
        };
        let rows = match loaded {
            Ok(rows) => rows
                .iter()
                .filter(|r| r.class.fits(slot))
                .cloned()
                .collect::<Vec<_>>(),
            Err(e) => {
                b.append(&note(e));
                return;
            }
        };
        let types = rows
            .iter()
            .map(|r| r.category.clone())
            .collect::<BTreeSet<_>>();
        let mut types = types.into_iter().collect::<Vec<_>>();
        types.insert(0, "All eligible types".into());
        let refs = types.iter().map(String::as_str).collect::<Vec<_>>();
        let kind = gtk::DropDown::from_strings(&refs);
        kind.set_widget_name("inline-item-type");
        let rarity =
            gtk::DropDown::from_strings(&["All rarities", "Base items", "Unique templates"]);
        rarity.set_widget_name("inline-item-rarity-filter");
        rarity.set_tooltip_text(Some(
            "Bases can be configured after equipping. Unique templates have a fixed rarity.",
        ));
        let level = gtk::SpinButton::with_range(0., 100., 1.);
        level.set_widget_name("inline-item-level-filter");
        level.set_tooltip_text(Some(
            "0 shows all items. A level filter excludes entries with an unknown base requirement.",
        ));
        let query = gtk::SearchEntry::builder()
            .placeholder_text("Search name, base, type or ID…")
            .build();
        query.set_widget_name("inline-item-search");
        if let Some(hint) = self.search_hint.take() {
            query.set_text(&hint);
        }
        let results = gtk::ListBox::new();
        results.set_widget_name("inline-item-results");
        results.add_css_class("boxed-list");
        results.set_selection_mode(gtk::SelectionMode::Single);
        let view = crate::scrolled(&results);
        view.set_min_content_height(105);
        view.set_max_content_height(132);
        view.set_propagate_natural_height(true);
        view.set_vexpand(false);
        let count = note("");
        let status = note("");
        let actions = crate::skill_layout::Rows::wrap(false);
        let use_item = gtk::Button::with_label("Use item");
        use_item.set_widget_name("inline-use-item");
        actions.add(&use_item);
        let current = equipped_id(self.gear(), slot);
        let clear = gtk::Button::with_label("Clear slot");
        clear.set_widget_name("inline-clear-slot");
        if current.is_some() {
            actions.add(&clear);
        }
        let attach = gtk::Button::with_label("Equip saved craft…");
        actions.add(&attach);
        b.append(&label("Item type"));
        b.append(&kind);
        let filters = crate::skill_layout::Rows::wrap(true);
        filters.add(&label("Rarity"));
        filters.add(&rarity);
        filters.add(&label("Max base level (0 = any)"));
        filters.add(&level);
        b.append(&filters);
        b.append(&label("Search"));
        b.append(&query);
        b.append(&label("Item"));
        b.append(&view);
        b.append(&count);
        b.append(&actions);
        b.append(&status);
        bind_picker(
            Rc::downgrade(self),
            slot,
            rows,
            types,
            current,
            ItemPicker {
                kind,
                rarity,
                level,
                query,
                results,
                count,
                status,
                use_item,
                clear,
                attach,
            },
        );
    }
}
// Opening a slot from Overview should leave its search reachable immediately,
// even after the asynchronously loaded picker changes the GTK allocation.
fn reveal_item_search(scroll: &gtk::ScrolledWindow, editor: &gtk::Box) {
    fn search(w: &gtk::Widget) -> Option<gtk::Widget> {
        if w.widget_name() == "inline-item-search" {
            return Some(w.clone());
        }
        let mut next = w.first_child();
        while let Some(w) = next {
            if let Some(search) = search(&w) {
                return Some(search);
            }
            next = w.next_sibling();
        }
        None
    }

    let (scroll, editor) = (scroll.downgrade(), editor.downgrade());
    let mut retries = 0;
    glib::timeout_add_local(Duration::from_millis(16), move || {
        use glib::ControlFlow::{Break, Continue};
        let (Some(scroll), Some(editor)) = (scroll.upgrade(), editor.upgrade()) else {
            return Break;
        };
        retries += 1;
        if !scroll.is_mapped() || retries > 180 {
            return Break;
        }
        let Some(bounds) = search(editor.upcast_ref())
            .filter(|w| w.is_mapped() && w.height() > 0)
            .and_then(|w| w.compute_bounds(&scroll))
        else {
            return Continue;
        };
        let height = scroll.height() as f32;
        let y = bounds.y();
        let bottom = y + bounds.height();
        let delta = if y >= height {
            y - 64.
        } else if bottom > height - 12. {
            bottom - height + 12.
        } else if y < 0. {
            y - 12.
        } else {
            0.
        };
        if delta != 0. {
            let a = scroll.vadjustment();
            a.set_value(a.value() + f64::from(delta));
        }
        Break
    });
}

pub(crate) fn edit_from_overview(stack: &gtk::Stack, source: &str, set: u8, slot: &str) {
    fn find(node: &gtk::Widget) -> Option<gtk::Widget> {
        if node.widget_name() == "inline-equipment-deck" {
            return Some(node.clone());
        }
        let mut next = node.first_child();
        while let Some(w) = next {
            if let Some(found) = find(&w) {
                return Some(found);
            }
            next = w.next_sibling();
        }
        None
    }
    let open = || -> Result<(), String> {
        if slot_key(slot).is_none() {
            return Err("This gear slot has no matching loadout editor.".into());
        }
        let deck = stack
            .child_by_name("equipment")
            .as_ref()
            .and_then(find)
            .ok_or("The equipment editor could not be opened for this build.")?;
        let previous = stack.visible_child_name();
        stack.set_visible_child_name("equipment");
        if let Err(e) = deck.activate_action(
            "equipment.edit-slot",
            Some(&(source, set, slot).to_variant()),
        ) {
            if let Some(name) = previous {
                stack.set_visible_child_name(&name);
            }
            return Err(format!("The slot editor could not open: {e}"));
        }
        Ok(())
    };
    if let Err(reason) = open() {
        let w = gtk::Window::builder()
            .title("Equipment editor unavailable")
            .modal(true)
            .default_width(400)
            .build();
        if let Some(root) = stack.root().and_downcast::<gtk::Window>() {
            w.set_transient_for(Some(&root));
            w.set_destroy_with_parent(true);
        }
        let body = crate::content();
        body.append(&crate::label(&reason));
        let done = gtk::Button::with_label("Done");
        let window = w.downgrade();
        done.connect_clicked(move |_| {
            if let Some(w) = window.upgrade() {
                w.close();
            }
        });
        body.append(&done);
        w.set_child(Some(&body));
        w.present();
    }
}

pub(super) fn slot_key(id: &str) -> Option<&'static str> {
    Slot::ALL.into_iter().map(armory_slot).find(|k| *k == id)
}
struct ItemPicker {
    kind: gtk::DropDown,
    rarity: gtk::DropDown,
    level: gtk::SpinButton,
    query: gtk::SearchEntry,
    results: gtk::ListBox,
    count: gtk::Label,
    status: gtk::Label,
    use_item: gtk::Button,
    clear: gtk::Button,
    attach: gtk::Button,
}
fn bind_picker(
    e: Weak<Screen>,
    slot: Slot,
    rows: Vec<OptionRow>,
    types: Vec<String>,
    current: Option<String>,
    p: ItemPicker,
) {
    let shown = Rc::new(RefCell::new(Vec::<OptionRow>::new()));
    let refresh: Rc<dyn Fn()> = {
        let (current, k, rarity, level, q, list, count, shown) = (
            current.clone(),
            p.kind.downgrade(),
            p.rarity.downgrade(),
            p.level.downgrade(),
            p.query.downgrade(),
            p.results.downgrade(),
            p.count.downgrade(),
            shown.clone(),
        );
        Rc::new(move || {
            let (Some(k), Some(rarity), Some(level), Some(q), Some(list), Some(count)) = (
                k.upgrade(),
                rarity.upgrade(),
                level.upgrade(),
                q.upgrade(),
                list.upgrade(),
                count.upgrade(),
            ) else {
                return;
            };
            let kind = types
                .get(k.selected() as usize)
                .map(String::as_str)
                .filter(|_| k.selected() != 0);
            let term = q.text().trim().to_lowercase();
            let max_level = level.value_as_int() as u64;
            let mut hits = rows
                .iter()
                .filter(|r| {
                    kind.is_none_or(|k| r.category == k)
                        && match rarity.selected() {
                            1 => !r.unique,
                            2 => r.unique,
                            _ => true,
                        }
                        && (max_level == 0 || r.base_level.is_some_and(|n| n <= max_level))
                        && (term.is_empty()
                            || [&r.name, &r.id, &r.base_name, &r.category]
                                .iter()
                                .any(|s| s.to_lowercase().contains(&term)))
                })
                .collect::<Vec<_>>();
            let count_all = hits.len();
            hits.sort_by_key(|r| {
                if r.id.eq_ignore_ascii_case(&term) || r.name.eq_ignore_ascii_case(&term) {
                    0
                } else if r.name.to_lowercase().starts_with(&term) {
                    1
                } else {
                    2
                }
            });
            let rows = hits.into_iter().take(200).cloned().collect::<Vec<_>>();
            let index = current
                .as_deref()
                .filter(|_| term.is_empty())
                .and_then(|id| rows.iter().position(|r| r.id == id))
                .unwrap_or(0);
            crate::clear(&list);
            shown.replace(rows);
            for row in shown.borrow().iter() {
                let l = label(&format!(
                    "{} · {} · {}{}",
                    row.name,
                    row.category,
                    if row.unique { "Unique" } else { "Base" },
                    row.base_level
                        .map_or_else(String::new, |n| format!(" · base lvl {n}")),
                ));
                l.set_tooltip_text(Some(&format!("{}\n{}", row.base_name, row.id)));
                l.set_margin_start(7);
                l.set_margin_end(7);
                l.set_margin_top(4);
                l.set_margin_bottom(4);
                list.append(&l);
            }
            list.select_row(list.row_at_index(index as i32).as_ref());
            count.set_text(&format!(
                "{count_all} eligible{}",
                if count_all > 200 {
                    " · first 200 shown"
                } else {
                    ""
                }
            ));
        })
    };
    {
        let (shown, e, button, status) = (
            shown.clone(),
            e.clone(),
            p.use_item.downgrade(),
            p.status.downgrade(),
        );
        let has_bow = slot == Slot::OffHand && e.upgrade().is_some_and(|s| s.has_bow());
        p.results.connect_row_selected(move |_, row| {
            let item = row.and_then(|r| shown.borrow().get(r.index() as usize).cloned());
            let live = e.upgrade().and_then(|s| equipped_id(s.gear(), slot));
            let already = item.as_ref().is_some_and(|r| live.as_ref() == Some(&r.id));
            if let Some(status) = status.upgrade() {
                status.set_text(if already {
                    "This item is already equipped in the selected slot."
                } else if slot == Slot::OffHand && !has_bow && item.as_ref().is_some_and(|i| i.class == GearClass::Quiver) {
                    "You can equip this quiver now. Its stats aren’t counted until this set has a bow."
                } else if item.is_none() {
                    "Choose an eligible item first."
                } else {
                    ""
                });
            }
            if let Some(b) = button.upgrade() {
                let live = e.upgrade().and_then(|s| equipped_id(s.gear(), slot));
                b.set_sensitive(item.is_some_and(|r| Some(r.id) != live));
            }
        });
    }
    {
        let (e, l, q, status) = (
            e.clone(),
            p.results.downgrade(),
            p.query.downgrade(),
            p.status.downgrade(),
        );
        p.use_item.connect_clicked(move |button| {
            let (Some(s), Some(l)) = (e.upgrade(), l.upgrade()) else {
                return;
            };
            let Some(row) = l.selected_row() else {
                s.show_item_action("Choose an eligible item first.");
                return;
            };
            let Some(id) = shown
                .borrow()
                .get(row.index() as usize)
                .map(|x| x.id.clone())
            else {
                s.show_item_action("That item is no longer available. Choose it again.");
                return;
            };
            if equipped_id(s.gear(), slot).as_deref() == Some(id.as_str()) {
                s.show_item_action("That item is already equipped in this slot.");
                return;
            }
            if let Some(status) = status.upgrade() {
                s.equip(
                    slot,
                    id,
                    q.upgrade().map(|q| q.text().to_string()),
                    &status,
                    button,
                );
            }
        });
    }
    {
        let (e, status) = (e.clone(), p.status.downgrade());
        let query = p.query.downgrade();
        p.clear.connect_clicked(move |_| {
            if let Some(s) = e.upgrade() {
                match s.gear().edit(|w, r| w.equip_base(slot, None, r)) {
                    Ok(()) => {
                        s.search_hint
                            .replace(query.upgrade().map(|q| q.text().to_string()));
                        s.redraw();
                    }
                    Err(error) => {
                        if let Some(status) = status.upgrade() {
                            status.set_text(&error.to_string());
                        }
                    }
                }
            }
        });
    }
    {
        let (e, status) = (e.clone(), p.status.downgrade());
        p.attach.connect_clicked(move |b| {
            let Some(s) = e.upgrade() else { return };
            let source = s.source.get();
            let set = s.gear().snapshot().weapon_view;
            let active = s.slot.get();
            let Some(parent) = b.root().and_downcast::<gtk::Window>() else {
                return;
            };
            let d = gtk::FileDialog::builder()
                .title("Equip saved workbench item")
                .modal(true)
                .build();
            let (e, status) = (e.clone(), status.clone());
            d.open(
                Some(&parent),
                None::<&gtk::gio::Cancellable>,
                move |result| {
                    let (Some(s), Ok(file)) = (e.upgrade(), result) else {
                        return;
                    };
                    let Some(path) = file.path() else { return };
                    if s.source.get() != source
                        || s.slot.get() != active
                        || s.gear().snapshot().weapon_view != set
                    {
                        if let Some(status) = status.upgrade() {
                            status.set_text("Slot or set changed. Choose the saved craft again.");
                        }
                        return;
                    }
                    let result = crafting::workbench::portable::read(&path)
                        .map_err(|e| e.to_string())
                        .and_then(|v| {
                            if v["item"]["base"]
                                .as_str()
                                .and_then(|id| Catalog::new(s.ctrl.release()).gear_record(slot, id))
                                .is_some_and(|r| {
                                    r["name"]
                                        .as_str()
                                        .is_some_and(|n| !catalog::player_equipment_name(n))
                                })
                            {
                                return Err(
                                    "Internal catalog bases cannot be newly equipped.".into()
                                );
                            }
                            s.gear()
                                .edit(|w, r| w.equip_craft(slot, &v, r))
                                .map_err(|e| e.to_string())
                        });
                    match result {
                        Ok(()) => s.redraw(),
                        Err(error) => {
                            if let Some(status) = status.upgrade() {
                                status.set_text(&error);
                            }
                        }
                    }
                },
            );
        });
    }
    p.use_item.set_sensitive(false);
    p.kind.connect_selected_notify({
        let r = refresh.clone();
        move |_| r()
    });
    p.rarity.connect_selected_notify({
        let r = refresh.clone();
        move |_| r()
    });
    p.level.connect_value_changed({
        let r = refresh.clone();
        move |_| r()
    });
    p.query.connect_search_changed({
        let r = refresh.clone();
        move |_| r()
    });
    p.query.connect_activate({
        let r = refresh.clone();
        move |_| r()
    });
    refresh();
}

#[cfg(test)]
mod tests {
    use super::*;
    use builds::Store;
    use gtk::glib;
    fn find<W: IsA<gtk::Widget>>(root: &gtk::Widget, id: &str) -> Option<W> {
        if root.widget_name() == id {
            return root.clone().downcast::<W>().ok();
        }
        let mut next = root.first_child();
        while let Some(w) = next {
            if let Some(found) = find(&w, id) {
                return Some(found);
            }
            next = w.next_sibling();
        }
        None
    }
    fn has_text(root: &gtk::Widget, s: &str) -> bool {
        if root
            .downcast_ref::<gtk::Label>()
            .is_some_and(|l| l.text().contains(s))
        {
            return true;
        }
        let mut next = root.first_child();
        while let Some(w) = next {
            if has_text(&w, s) {
                return true;
            }
            next = w.next_sibling();
        }
        false
    }
    fn wait<W: IsA<gtk::Widget>>(root: &gtk::Widget, id: &str) -> W {
        let start = std::time::Instant::now();
        loop {
            while glib::MainContext::default().pending() {
                glib::MainContext::default().iteration(false);
            }
            if let Some(w) = find(root, id) {
                return w;
            }
            assert!(start.elapsed() < Duration::from_secs(30), "missing {id}");
            std::thread::sleep(Duration::from_millis(18));
        }
    }

    fn capture(win: &gtk::Window, name: &str) {
        let Some(dir) = std::env::var_os("EXILE_EQUIPMENT_QA_OUT") else {
            return;
        };
        let paint = gtk::WidgetPaintable::new(Some(win));
        let start = std::time::Instant::now();
        let texture = loop {
            while glib::MainContext::default().pending() {
                glib::MainContext::default().iteration(false);
            }
            let s = gtk::Snapshot::new();
            if win.width() > 0 && win.height() > 0 {
                paint.snapshot(&s, f64::from(win.width()), f64::from(win.height()));
            }
            if let (Some(node), Some(r)) = (s.to_node(), win.renderer()) {
                break r.render_texture(&node, None);
            }
            assert!(
                start.elapsed() < Duration::from_secs(3),
                "Couldn't capture native equipment pane"
            );
            std::thread::sleep(Duration::from_millis(18));
        };
        std::fs::create_dir_all(&dir).unwrap();
        texture
            .save_to_png(std::path::Path::new(&dir).join(format!("{name}.png")))
            .unwrap();
    }
    #[test]
    fn player_picker_excludes_internal_names_but_raw_catalog_retains_them() {
        let path = catalog::default_release();
        for module in [Module::Bases, Module::Uniques] {
            assert!(
                catalog::equipment_picker_entries(&path, module)
                    .unwrap()
                    .iter()
                    .all(|e| catalog::player_equipment_name(&e.name))
            );
        }
        let hidden = catalog::search(&path, Module::Bases, "[DNT]").unwrap();
        assert!(
            hidden
                .iter()
                .any(|e| !catalog::player_equipment_name(&e.name))
        );
        assert!(
            pick_catalog(&path)
                .unwrap()
                .iter()
                .any(|row| row.name == "Bone Wand")
        );
    }

    #[test]
    #[ignore = "requires a local GTK display"]
    fn native_equipment_search_copies_exact_active_set_without_saving() {
        gtk::init().unwrap();
        let store = Rc::new(Store::memory().unwrap());
        let build = store
            .create("Equipment search QA", "Witch", "", false)
            .unwrap();
        let release = catalog::default_release();
        let ctrl = Controller::open(&build, &release, store.clone(), Rc::new(|_| {})).unwrap();
        ctrl.edit(|w, c| {
            w.equip_base(
                Slot::MainHand,
                Some("Metadata/Items/Weapons/OneHandWeapons/Wands/FourWand2"),
                c,
            )?;
            w.weapon_view = 2;
            w.equip_base(
                Slot::MainHand,
                Some("Metadata/Items/Weapons/OneHandWeapons/Sceptres/FourSceptre8"),
                c,
            )?;
            Ok(())
        })
        .unwrap();
        let view = page(build.clone(), ctrl.clone(), None, None);
        let win = gtk::Window::builder()
            .child(&view)
            .default_width(1350)
            .default_height(920)
            .build();
        crate::build_view::install_theme(&win);
        win.present();
        let data = armory::planned(&target_items(&ctrl.snapshot(), &release));
        assert_eq!(data["main"]["baseName"], "Clasped Sceptre");
        let stat_scan = wait::<gtk::Button>(&view, "inline-copy-loadout-stat-scan");
        assert!(stat_scan.is_mapped());
        assert!(!stat_scan.is_sensitive());
        let slot_query = app_core::gear_search::slot_query(&data["main"]).unwrap();
        let loadout = app_core::gear_search::loadout_query(&data).unwrap();
        let before = store.export_backup(build.id).unwrap();
        for (id, expected) in [
            ("inline-copy-slot-search", &slot_query.text),
            ("inline-copy-loadout-search", &loadout.text),
        ] {
            let copy = wait::<gtk::Button>(&view, id);
            assert!(copy.is_mapped());
            copy.emit_clicked();
            let text = glib::MainContext::default()
                .block_on(copy.clipboard().read_text_future())
                .unwrap()
                .unwrap();
            assert_eq!(text.as_str(), expected);
        }
        assert_eq!(store.export_backup(build.id).unwrap(), before);
        assert_eq!(ctrl.snapshot().weapon_view, 2);
        win.close();
    }

    #[test]
    #[ignore = "requires a local GTK display"]
    fn native_use_item_reports_saved_selection_after_redraw() {
        gtk::init().unwrap();
        let store = Rc::new(Store::memory().unwrap());
        let build = store
            .create("Equipment notice QA", "Witch", "", false)
            .unwrap();
        let release = catalog::default_release();
        let ctrl = Controller::open(&build, &release, store.clone(), Rc::new(|_| {})).unwrap();
        let p = page(build.clone(), ctrl, None, None);
        let win = gtk::Window::builder()
            .child(&p)
            .default_width(1280)
            .default_height(900)
            .build();
        crate::build_view::install_theme(&win);
        win.present();
        let query = wait::<gtk::SearchEntry>(&p, "inline-item-search");
        query.set_text("[DNT]");
        query.emit_by_name::<()>("activate", &[]);
        let choose = wait::<gtk::Button>(&p, "inline-use-item");
        assert!(!choose.is_sensitive());
        assert!(has_text(&p, "0 eligible"));
        query.set_text("Bone Wand");
        query.emit_by_name::<()>("activate", &[]);
        assert!(choose.is_sensitive());
        choose.emit_clicked();
        let start = std::time::Instant::now();
        loop {
            while glib::MainContext::default().pending() {
                glib::MainContext::default().iteration(false);
            }
            if has_text(&p, "Equipped Bone Wand in Main hand · Set I.") {
                break;
            }
            assert!(start.elapsed() < Duration::from_secs(30));
            std::thread::sleep(Duration::from_millis(12));
        }
        let status = wait::<gtk::Label>(&p, "inline-item-action-status");
        assert!(status.is_mapped());
        let (_, workspace) = store.load_workspace(build.id, &release).unwrap().unwrap();
        assert_eq!(
            workspace.loadout.equipped(Slot::MainHand),
            Some("Metadata/Items/Weapons/OneHandWeapons/Wands/FourWand2")
        );
        assert!(!wait::<gtk::Button>(&p, "inline-use-item").is_sensitive());
        capture(&win, "equipment-action-feedback");
        win.close();
    }

    #[test]
    #[ignore = "requires a local GTK display"]
    fn native_unique_roll_starts_empty_saves_exact_value_and_clears_after_reopen() {
        gtk::init().unwrap();
        let db = Rc::new(Store::memory().unwrap());
        let build = db
            .create("Independent unique QA", "Monk", "Invoker", false)
            .unwrap();
        let path = catalog::default_release();
        let open = || {
            let ctrl = Controller::open(&build, &path, db.clone(), Rc::new(|_| {})).unwrap();
            let p = page(build.clone(), ctrl, None, None);
            let win = gtk::Window::builder()
                .child(&p)
                .default_width(1280)
                .default_height(900)
                .build();
            crate::build_view::install_theme(&win);
            win.present();
            wait::<gtk::ToggleButton>(&p, "overview-slot-boots").emit_clicked();
            (p, win)
        };
        let (p, win) = open();
        let query = wait::<gtk::SearchEntry>(&p, "inline-item-search");
        query.set_text("Bones of Ullr");
        query.emit_by_name::<()>("activate", &[]);
        let choose = wait::<gtk::Button>(&p, "inline-use-item");
        assert!(choose.is_sensitive());
        choose.emit_clicked();
        let entry = wait::<gtk::Entry>(&p, "inline-unique-roll-value");
        assert_eq!(entry.text(), "");
        let save = wait::<gtk::Button>(&p, "inline-unique-roll-save");
        assert!(!save.is_sensitive());
        entry.set_text("31");
        assert!(!save.is_sensitive());
        entry.set_text("23");
        assert!(save.is_sensitive());
        save.emit_clicked();
        let (_, workspace) = db.load_workspace(build.id, &path).unwrap().unwrap();
        assert_eq!(workspace.to_json()["unique_rolls"][0]["value"], 23);
        assert!(has_text(&p, "Exact roll recorded."));
        capture(&win, "current-unique-roll");
        win.close();

        let (p, win) = open();
        assert_eq!(
            wait::<gtk::Entry>(&p, "inline-unique-roll-value").text(),
            "23"
        );
        wait::<gtk::Button>(&p, "inline-unique-roll-clear").emit_clicked();
        let (_, workspace) = db.load_workspace(build.id, &path).unwrap().unwrap();
        assert!(workspace.to_json().get("unique_rolls").is_none());
        assert_eq!(
            wait::<gtk::Entry>(&p, "inline-unique-roll-value").text(),
            ""
        );
        win.close();
    }

    #[test]
    #[ignore = "requires a local GTK display"]
    fn native_equipment_keeps_source_weapon_set_and_original_rolls() {
        gtk::init().unwrap();
        let db = Rc::new(Store::memory().unwrap());
        let build = Build::original();
        let path = catalog::default_release();
        let ctrl = Controller::open(&build, &path, db.clone(), Rc::new(|_| {})).unwrap();
        let refs = || References {
            plan: build.model(calc::planned()),
            capture: Some(
                serde_json::from_str(include_str!(
                    "../../../../assets/preview/in-game-equipment.json"
                ))
                .unwrap(),
            ),
        };
        let page = page(build.clone(), ctrl.clone(), Some(refs()), None);
        let win = gtk::Window::builder()
            .default_width(1350)
            .default_height(920)
            .child(&page)
            .build();
        win.present();
        let nav = wait::<gtk::Stack>(&page, "inline-equipment-deck");
        let open = |source: &str, set: u8, slot: &str| {
            nav.activate_action(
                "equipment.edit-slot",
                Some(&(source, set, slot).to_variant()),
            )
            .unwrap();
        };
        open("capture", 1, "main");
        assert!(has_text(&page, "Eagle Cry"));
        let capture_copy = wait::<gtk::Button>(&page, "inline-copy-loadout-search");
        capture_copy.emit_clicked();
        if let Some(first) = gtk::Window::list_toplevels()
            .iter()
            .find_map(|w| find::<gtk::Button>(w, "inline-copy-loadout-part-1"))
        {
            first.emit_clicked();
        }
        let pasted = glib::MainContext::default()
            .block_on(capture_copy.clipboard().read_text_future())
            .unwrap()
            .unwrap();
        assert!(!pasted.is_empty());
        open("planned", 1, "head");
        assert!(has_text(&page, "Ancestral Tiara"));
        let count = wait::<gtk::DropDown>(&page, "draft-item-socket-count");
        count.set_selected(2);
        wait::<gtk::Button>(&page, "draft-item-socket-save").emit_clicked();
        assert!(has_text(&page, "Ancestral Tiara"));
        let (model, _) = reference_model(&ctrl, &refs());
        let first = armory::planned(&model);
        assert_eq!(
            first["head"]["lines"],
            armory::planned(&refs().plan)["head"]["lines"]
        );
        assert_eq!(first["head"]["sockets"][0]["state"], "empty");
        assert_eq!(
            model["_equipment_plan_set_ii"]["head"]["sockets"][0]["state"],
            "empty"
        );
        assert!(model["_equipment_plan_set_ii"]["main"].is_null());
        open("planned", 2, "main");
        let search = wait::<gtk::SearchEntry>(&page, "inline-item-search");
        search.set_text("Bone Wand");
        search.emit_by_name::<()>("activate", &[]);
        wait::<gtk::Button>(&page, "inline-use-item").emit_clicked();
        for _ in 0..250 {
            while glib::MainContext::default().pending() {
                glib::MainContext::default().iteration(false);
            }
            if ctrl.snapshot().equipment_edits[0]
                .as_deref()
                .is_some_and(|w| {
                    w.swap_gear
                        .as_ref()
                        .and_then(|d| d.equipped(Slot::MainHand))
                        .is_some()
                })
            {
                break;
            }
            std::thread::sleep(Duration::from_millis(10));
        }
        let reopened = Controller::open(&build, &path, db, Rc::new(|_| {})).unwrap();
        let (model, _) = reference_model(&reopened, &refs());
        assert_eq!(model["_equipment_plan_set_ii"]["main"]["name"], "Bone Wand");
        assert_eq!(
            armory::planned(&model)["main"]["lines"],
            armory::planned(&refs().plan)["main"]["lines"]
        );
        assert!(reopened.snapshot().equipment_edits[1].is_none());
        win.close();
    }

    #[test]
    #[ignore = "requires a local GTK display"]
    fn native_runeforged_inline_equipment_matches_html_actions() {
        gtk::init().unwrap();
        let db = Rc::new(Store::memory().unwrap());
        let build = Build::original();
        let path = catalog::default_release();
        let ctrl = Controller::open(&build, &path, db.clone(), Rc::new(|_| {})).unwrap();
        let plan = build.model(calc::planned());
        let source: Value = serde_json::from_str(include_str!(
            "../../../../assets/preview/in-game-equipment.json"
        ))
        .unwrap();
        let capture_before =
            build_view::captured_gear(&path, &source, &armory::planned(&plan), "I");
        let p = page(
            build,
            ctrl.clone(),
            Some(References {
                plan: plan.clone(),
                capture: Some(source.clone()),
            }),
            None,
        );
        let win = gtk::Window::builder()
            .default_width(1350)
            .default_height(920)
            .child(&p)
            .build();
        crate::build_view::install_theme(&win);
        win.present();
        wait::<gtk::ToggleButton>(&p, "inline-source-capture").set_active(true);
        wait::<gtk::ToggleButton>(&p, "overview-slot-gloves").emit_clicked();
        capture(&win, "equipment-info-first-selected-slot");
        wait::<gtk::Button>(&p, "inline-edit-item").emit_clicked();
        assert!(has_text(&p, "Tempest Knuckle"));
        assert!(has_text(&p, "Socket count not recorded"));
        let columns = wait::<crate::overview_layout::Layout>(&p, "equipment-inline-columns");
        let a = columns.first_child().unwrap();
        let b = a.next_sibling().unwrap();
        assert!(b.compute_bounds(&columns).unwrap().x() >= a.width() as f32);
        assert!(find::<gtk::ToggleButton>(&p, "inline-source-my-loadout").is_none());
        let count = wait::<gtk::DropDown>(&p, "draft-item-socket-count");
        count.set_selected(2);
        wait::<gtk::Button>(&p, "draft-item-socket-save").emit_clicked();
        assert!(has_text(&p, "Tempest Knuckle"));
        let saved = db.load_workspace(0, &path).unwrap().unwrap().1;
        assert!(saved.equipment_edits[0].is_none());
        assert_eq!(
            saved.equipment_edits[1]
                .as_deref()
                .unwrap()
                .socket_plan(Slot::Gloves, &Catalog::new(&path))
                .unwrap()
                .unwrap()
                .sockets,
            Some(vec![sockets::Socket::Empty])
        );
        wait::<gtk::ToggleButton>(&p, "inline-source-plan").set_active(true);
        let query = wait::<gtk::SearchEntry>(&p, "inline-item-search");
        query.set_text("Runeforged Ringmail Gauntlets");
        query.emit_by_name::<()>("activate", &[]);
        let choose = wait::<gtk::Button>(&p, "inline-use-item");
        assert!(choose.is_sensitive());
        choose.emit_clicked();
        let level = wait::<gtk::SpinButton>(&p, "equipment-planner-level");
        level.set_value(60.);
        wait::<gtk::Button>(&p, "equipment-save-level").emit_clicked();
        wait::<gtk::SpinButton>(&p, "inline-item-level").set_value(71.);
        wait::<gtk::Button>(&p, "inline-apply-item").emit_clicked();
        let suffix = wait::<gtk::SearchEntry>(&p, "inline-filter-suffix");
        suffix.set_text("mod:FireResist8");
        suffix.emit_by_name::<()>("activate", &[]);
        assert!(!wait::<gtk::Button>(&p, "inline-add-suffix").is_sensitive());
        suffix.set_text("mod:FireResist7");
        suffix.emit_by_name::<()>("activate", &[]);
        wait::<gtk::Button>(&p, "inline-add-suffix").emit_clicked();
        assert!(has_text(&p, "Suffixes · 1/3"));
        assert!(has_text(&p, "+36% Fire"));
        let before_scan = db.export_backup(0).unwrap();
        let data = armory::planned(&target_items(
            ctrl.snapshot().equipment_edits[0].as_deref().unwrap(),
            &path,
        ));
        let stat_scan = wait::<gtk::Button>(&p, "inline-copy-loadout-stat-scan");
        assert!(stat_scan.is_sensitive());
        let queries = app_core::gear_search::loadout_stat_queries(&data).unwrap();
        assert!(
            queries
                .iter()
                .any(|q| q.text.to_ascii_lowercase().contains("fire resistance"))
        );
        assert_eq!(db.export_backup(0).unwrap(), before_scan);

        let count = wait::<gtk::DropDown>(&p, "draft-item-socket-count");
        assert_eq!(count.model().unwrap().n_items(), 5);
        assert_eq!(count.selected(), 0);
        count.set_selected(2); // 1 recorded
        let pos = wait::<gtk::DropDown>(&p, "draft-item-socket-position-0");
        let model = pos.model().unwrap();
        let i = (2..model.n_items())
            .find(|&i| {
                model
                    .item(i)
                    .and_downcast::<gtk::StringObject>()
                    .is_some_and(|v| v.string().starts_with("Greater Desert Rune"))
            })
            .unwrap();
        pos.set_selected(i);
        wait::<gtk::Button>(&p, "draft-item-socket-save").emit_clicked();
        assert!(has_text(&p, "+54% Fire"));
        capture(&win, "editable-Runeforged-54-Fire");
        if std::env::var_os("EXILE_EQUIPMENT_QA_OUT").is_some() {
            let scroll = wait::<gtk::ScrolledWindow>(&p, "inline-equipment");
            let rolls = wait::<gtk::Box>(&p, "inline-equipped-rolls");
            let doc = scroll
                .child()
                .and_downcast::<gtk::Viewport>()
                .and_then(|v| v.child())
                .unwrap();
            let y = rolls.compute_bounds(&doc).unwrap().y();
            scroll.vadjustment().set_value(f64::from(y) - 110.);
            capture(&win, "editable-Runeforged-prefixes-suffixes");
        }
        count.set_selected(1); // occupied marked row refuses a shrink
        assert_eq!(count.selected(), 2);
        let (_, root) = db.load_workspace(0, &path).unwrap().unwrap();
        let read = root.equipment_edits[0].as_deref().unwrap();
        assert_eq!(
            read.equipped_craft(Slot::Gloves, 1).unwrap()["item"]["explicits"][0]["rolls"],
            serde_json::json!([36])
        );
        let plan_after = db.builtin_plan().unwrap().model(calc::planned());
        assert_eq!(plan_after, plan);
        assert_eq!(
            build_view::captured_gear(&path, &source, &armory::planned(&plan_after), "I"),
            capture_before
        );
        assert_eq!(
            read.socket_plan(Slot::Gloves, &Catalog::new(&path))
                .unwrap()
                .unwrap()
                .sockets,
            Some(vec![sockets::Socket::Filled("RuneFireGreater".into())])
        );
        // The open editor offers an explicit way back; returning restores the
        // info-first controls (Edit item is hidden while editing, visible after).
        assert!(
            !wait::<gtk::Button>(&p, "inline-edit-item").is_visible(),
            "Edit item must be hidden while the editor is open"
        );
        wait::<gtk::Button>(&p, "inline-back-to-info").emit_clicked();
        assert!(
            wait::<gtk::Button>(&p, "inline-edit-item").is_visible(),
            "Back to item info must restore the info-first view"
        );
        win.close();
    }
}
