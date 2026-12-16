use crate::{content, heading, label, scrolled, vertical};
use builds::{
    Build, Store,
    drafts::{Catalog, Workspace},
};
use catalog::{Entry, Module};
use gtk::prelude::*;
use gtk4 as gtk;
use loadout::{Compatibility, GemKind, Resolver, Slot};
use serde_json::{Value, json};
use std::{
    cell::{Cell, OnceCell, RefCell},
    collections::BTreeMap,
    path::{Path, PathBuf},
    rc::{Rc, Weak},
};
type Changed = Rc<dyn Fn(&Workspace)>;
type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;

thread_local! {
    static TREES: RefCell<BTreeMap<PathBuf,Weak<catalog::Tree>>> = const { RefCell::new(BTreeMap::new()) };
}
fn tree_for(release: &Path) -> Result<Rc<catalog::Tree>> {
    if let Some(tree) = TREES.with_borrow(|c| c.get(release).and_then(Weak::upgrade)) {
        return Ok(tree);
    }
    let tree = Rc::new(catalog::tree(release)?);
    TREES.with_borrow_mut(|c| {
        c.retain(|_, v| v.strong_count() > 0);
        c.insert(release.to_owned(), Rc::downgrade(&tree));
    });
    Ok(tree)
}
#[derive(Default)]
struct WorkspaceTree {
    data: OnceCell<Rc<catalog::Tree>>,
    ordinary_graph: OnceCell<Rc<passives::RouteGraph>>,
    weapon_graph: OnceCell<Rc<passives::weapon_sets::WeaponGraph>>,
    class_attributes: OnceCell<[i64; 3]>,
}

#[derive(Clone)]
pub struct Controller {
    workspace: Rc<RefCell<Workspace>>,
    revision: Rc<Cell<i64>>,
    store: Rc<Store>,
    release: PathBuf,
    class: Rc<str>,
    tree: Rc<WorkspaceTree>,
    id: i64,
    changed: Changed,
}
impl Controller {
    pub fn open(build: &Build, release: &Path, store: Rc<Store>, changed: Changed) -> Result<Self> {
        let (revision, workspace) = store.load_workspace(build.id, release)?.unwrap_or_default();
        Ok(Self {
            workspace: Rc::new(RefCell::new(workspace)),
            revision: Rc::new(Cell::new(revision)),
            store,
            release: release.to_owned(),
            class: Rc::from(build.class.as_str()),
            tree: Rc::new(WorkspaceTree::default()),
            id: build.id,
            changed,
        })
    }
    pub(crate) fn edit(
        &self,
        apply: impl FnOnce(&mut Workspace, &Catalog<'_>) -> Result<()>,
    ) -> Result<()> {
        let c = Catalog::new(&self.release);
        let mut next = self.workspace.borrow().clone();
        apply(&mut next, &c)?;
        let rev = self
            .store
            .save_workspace(self.id, self.revision.get(), &next, &self.release)?;
        self.revision.set(rev);
        self.workspace.replace(next);
        (self.changed)(&self.workspace.borrow());
        Ok(())
    }
    pub fn release(&self) -> &Path {
        &self.release
    }
    pub(crate) fn tree_data(&self) -> Result<Rc<catalog::Tree>> {
        if let Some(t) = self.tree.data.get() {
            return Ok(t.clone());
        }
        let t = tree_for(&self.release)?;
        let _ = self.tree.data.set(t.clone());
        Ok(t)
    }
    pub(crate) fn route_graph(&self) -> Result<Rc<passives::RouteGraph>> {
        if let Some(g) = self.tree.ordinary_graph.get() {
            return Ok(g.clone());
        }
        let data = self.tree_data()?;
        let g = Rc::new(passives::RouteGraph::new(&data, &self.class).map_err(|e| e.note())?);
        let _ = self.tree.ordinary_graph.set(g.clone());
        Ok(g)
    }
    pub(crate) fn weapon_graph(&self) -> Result<Rc<passives::weapon_sets::WeaponGraph>> {
        if let Some(g) = self.tree.weapon_graph.get() {
            return Ok(g.clone());
        }
        let data = self.tree_data()?;
        let g = Rc::new(passives::weapon_sets::WeaponGraph::new(&data, &self.class)?);
        let _ = self.tree.weapon_graph.set(g.clone());
        Ok(g)
    }
    fn base_attributes(&self) -> Result<[i64; 3]> {
        if let Some(g) = self.tree.class_attributes.get() {
            return Ok(*g);
        }
        let g = catalog::class_attributes(&self.release, &self.class)?;
        let _ = self.tree.class_attributes.set(g);
        Ok(g)
    }
    pub fn ordinary(&self) -> Result<passives::RouteState> {
        self.store
            .load_route(self.id)?
            .map(|(_, x)| passives::RouteState::from_json(&x).map_err(Into::into))
            .transpose()
            .map(|x| x.unwrap_or_default())
    }
    pub fn campaign_points(&self) -> Option<(u16, u16)> {
        let l = self.workspace.borrow().level?;
        let source = self
            .store
            .load_campaign(self.id)
            .ok()
            .flatten()
            .map(|(_, v)| v)
            .or_else(|| calc::campaign::empty(&Store::campaign_id(self.id)).ok())?;
        let b = calc::campaign::evaluate(&source)
            .ok()?
            .budget(u16::from(l))
            .ok()?;
        Some((b.shared_tree_points, b.per_weapon_set_limit))
    }
    pub fn snapshot(&self) -> Workspace {
        self.workspace.borrow().clone()
    }
}
pub fn target_items(w: &Workspace, release: &Path) -> Value {
    json!({"items":w.items(release)})
}
fn styled(s: &str, css: &str) -> gtk::Label {
    let b = label(s);
    b.add_css_class(css);
    b
}
fn note(s: &str) -> gtk::Label {
    styled(s, "planner-note")
}
fn tool(s: &str, act: impl Fn() + 'static) -> gtk::Button {
    let b = gtk::Button::with_label(s);
    b.connect_clicked(move |_| act());
    b
}
fn success(s: &gtk::Label, v: Result<()>, after: impl FnOnce()) {
    match v {
        Ok(()) => {
            s.remove_css_class("build-error");
            s.set_text("Draft saved to this build.");
            after();
        }
        Err(e) => {
            s.add_css_class("build-error");
            s.set_text(&e.to_string());
        }
    }
}
fn replace(b: &gtk::Box, w: &impl IsA<gtk::Widget>) {
    while let Some(old) = b.first_child() {
        b.remove(&old);
    }
    b.append(w);
}
fn slot_name(s: Slot) -> &'static str {
    match s {
        Slot::MainHand => "Main hand",
        Slot::OffHand => "Off hand",
        Slot::Helmet => "Helmet",
        Slot::Body => "Body",
        Slot::Gloves => "Gloves",
        Slot::Boots => "Boots",
        Slot::Belt => "Belt",
        Slot::Amulet => "Amulet",
        Slot::RingLeft => "Left ring",
        Slot::RingRight => "Right ring",
        Slot::LifeFlask => "Life flask",
        Slot::ManaFlask => "Mana flask",
    }
}

fn draft_report(
    build: &Build,
    ctrl: &Controller,
    set: Option<u8>,
) -> Result<calc::draft_sheet::Sheet> {
    let base = ctrl.base_attributes()?;
    let mut w = ctrl.snapshot();
    if let Some(set) = set {
        w.weapon_view = set.clamp(1, 2);
    }
    let data = ctrl.tree_data()?;
    let graph = ctrl.route_graph()?;
    let saved = ctrl
        .store
        .load_route(build.id)?
        .map(|(_, x)| passives::RouteState::from_json(&x))
        .transpose()?
        .unwrap_or_default();
    let (active, chosen, unassigned, route_label) = if let Some(routes) = w.weapon_scope.as_ref() {
        let wg = ctrl.weapon_graph()?;
        let paths = passives::weapon_sets::WeaponRoutes::from_json(routes, &wg)?;
        let set = if w.weapon_view == 2 {
            passives::weapon_sets::Set::II
        } else {
            passives::weapon_sets::Set::I
        };
        let ids = paths
            .active(set)
            .into_iter()
            .map(str::to_owned)
            .collect::<std::collections::BTreeSet<_>>();
        let mut selected = [0u64; 3];
        let mut blank = 0;
        for id in &ids {
            if let Some(n) = graph.attribute_point_value(id) {
                if let Some(a) = w
                    .scope_attributes
                    .as_ref()
                    .unwrap_or(&saved.attributes)
                    .get(id)
                {
                    let ix = passives::Attribute::ALL
                        .iter()
                        .position(|k| k == a)
                        .unwrap_or_default();
                    selected[ix] += u64::from(n);
                } else {
                    blank += 1;
                }
            }
        }
        (
            ids,
            selected,
            blank,
            Some(if w.weapon_view == 2 {
                "Set II"
            } else {
                "Set I"
            }),
        )
    } else {
        let (totals, unknown) = graph.attributes(&saved).map_err(|e| e.note())?;
        (saved.allocated, totals, unknown, None)
    };
    let ordinary = data
        .nodes
        .iter()
        .filter(|n| active.contains(&n.id) && graph.attribute_point_value(&n.id).is_none())
        .filter_map(|n| {
            let raw: Value = serde_json::from_str(&n.raw).ok()?;
            let rows = raw["stats"]
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(Value::as_str)
                .map(crate::clean_game_text)
                .collect::<Vec<_>>();
            Some((n.name.clone(), rows))
        })
        .collect::<Vec<_>>();
    let campaign = ctrl
        .store
        .load_campaign(build.id)?
        .map(|(_, v)| calc::campaign::evaluate(&v).map(|p| p.totals))
        .transpose()?
        .unwrap_or_default();
    let items = w.items(&ctrl.release);
    let mut result = calc::draft_sheet::evaluate(calc::draft_sheet::Input {
        class: base,
        level: w.level,
        chosen,
        unassigned,
        ordinary: &ordinary,
        campaign,
        gear: &items,
    })?;
    if let Some(scope) = route_label {
        result.sources.push(format!(
            "Active shared + {scope} route. Nodes from the other set are not counted."
        ));
    }
    Ok(result)
}

fn known_sheet(build: &Build, ctrl: &Controller) -> gtk::Box {
    let b = vertical(6);
    b.add_css_class("plan-card");
    b.append(&styled("Verified character subtotals", "title-2"));
    let result = draft_report(build, ctrl, None);
    match result {
        Ok(r) => {
            let [x, y, z] = r.attributes;
            b.append(&label(&format!(
                "{x} Strength · {y} Dexterity · {z} Intelligence"
            )));
            if let (Some(a), Some(m)) = (r.known_life, r.known_mana) {
                b.append(&label(&format!(
                    "{a} Life · {m} Mana from level and verified sources"
                )));
            } else {
                b.append(&note("Record a level to calculate Life and Mana."));
            }
            b.append(&label(&format!(
                "{} known Spirit before reservations",
                r.known_spirit
            )));
            if r.cast_speed_increased != 0 || r.minion_damage_increased != 0 {
                b.append(&label(&format!(
                    "Known modifiers: {:+}% cast speed · {:+}% minion damage",
                    r.cast_speed_increased, r.minion_damage_increased
                )));
            }

            let [fire, cold, lightning, chaos] = r.resistance_contributions;
            b.append(&label(&format!("Recorded resistance: {fire:+}% Fire · {cold:+}% Cold · {lightning:+}% Lightning · {chaos:+}% Chaos")));
            let [fire, cold, lightning, chaos] = r.max_resistance_contributions;
            if [fire, cold, lightning, chaos] != [0; 4] {
                b.append(&label(&format!("To maximum resistances: {fire:+}% Fire · {cold:+}% Cold · {lightning:+}% Lightning · {chaos:+}% Chaos")));
            }
            let ratings = r.item_bases.map(|[a, b]| {
                if a == b {
                    a.to_string()
                } else {
                    format!("{a}–{b}")
                }
            });
            if r.item_bases != [[0, 0]; 3] {
                b.append(&label(&format!(
                    "Ordinary item bases: {} Armour · {} Evasion · {} Energy Shield",
                    ratings[0], ratings[1], ratings[2]
                )));
            }
            b.append(&note("Resistances exclude area penalties; armour, evasion and shield here are unscaled item bases."));
            let exp = gtk::Expander::new(Some("Included sources and remaining unknowns"));
            let c = vertical(4);
            for l in r.sources.iter().chain(r.omitted.iter()) {
                c.append(&note(l));
            }
            exp.set_child(Some(&c));
            b.append(&exp);
        }
        Err(e) => b.append(&note(&format!("Subtotal unavailable: {e}"))),
    }
    b
}
/// Show both existing weapon pairs. Does not select a set, create a
/// hypothetical substitution or re-use the protected build's DPS model.
pub fn gear_diff(build: Build, ctrl: Controller) -> gtk::Box {
    let b = content();
    b.append(&heading("Equipment Diff"));
    b.append(&note(
        "Compare the two saved weapon sets in this build. No item or set is changed.",
    ));
    let body = vertical(0);
    body.set_vexpand(true);
    b.append(&body);
    let last = Rc::new(RefCell::new(None));
    let render: Rc<dyn Fn()> = {
        let (host, last) = (body.downgrade(), last.clone());
        Rc::new(move || {
            let w = ctrl.snapshot();
            let a = w.items_for_set(&ctrl.release, 1);
            let d = w.items_for_set(&ctrl.release, 2);
            let report = [
                draft_report(&build, &ctrl, Some(1)).map_err(|e| e.to_string()),
                draft_report(&build, &ctrl, Some(2)).map_err(|e| e.to_string()),
            ];
            let state_key = json!([
                w.to_json(),
                a,
                d,
                report.each_ref().map(|r| format!("{r:?}"))
            ]);
            if last.borrow().as_ref() == Some(&state_key) {
                return;
            }
            let Some(host) = host.upgrade() else {
                return;
            };
            last.replace(Some(state_key));
            let (left, right) = (&report[0], &report[1]);
            replace(
                &host,
                &crate::gear_diff::saved_sets(&a, &d, left.as_ref(), right.as_ref()),
            );
        })
    };
    b.connect_map({
        let r = render.clone();
        move |_| r()
    });
    b
}
pub fn overview(build: &Build, ctrl: Controller, links: [gtk::Button; 3]) -> gtk::ScrolledWindow {
    let b = content();
    let hero = vertical(7);
    hero.add_css_class("plan-hero");
    hero.append(&styled("LOCAL BUILD", "kicker"));
    hero.append(&heading(&build.name));
    let identity = if build.ascendancy.is_empty() {
        build.class.clone()
    } else {
        format!("{} · {}", build.class, build.ascendancy)
    };
    hero.append(&label(&identity));
    b.append(&hero);
    let summary = label("");
    let sheet = vertical(0);
    let redraw: Rc<dyn Fn()> = {
        let (s, c, b, summary) = (
            sheet.downgrade(),
            ctrl.clone(),
            build.clone(),
            summary.downgrade(),
        );
        Rc::new(move || {
            if let Some(s) = s.upgrade() {
                replace(&s, &known_sheet(&b, &c));
            }
            if let Some(summary) = summary.upgrade() {
                let w = c.snapshot();
                summary.set_text(&format!(
                    "Set {} · {} gear slots · {} skill groups",
                    if w.weapon_view == 2 { "II" } else { "I" },
                    w.items(&c.release).len(),
                    w.loadout.groups().len()
                ));
            }
        })
    };
    b.connect_map({
        let r = redraw.clone();
        move |_| r()
    });
    let state = ctrl.snapshot();
    let saved = note(&state.level.map_or_else(
        || "Level not recorded.".into(),
        |l| format!("Saved character level: {l}"),
    ));
    redraw();
    b.append(&summary);
    let msg = note("");
    let number = gtk::SpinButton::with_range(1., 100., 1.);
    number.set_numeric(true);
    number.set_value(f64::from(state.level.unwrap_or(1)));
    let line = gtk::Box::new(gtk::Orientation::Horizontal, 7);
    line.append(&label("Character level"));
    line.append(&number);
    let a = ctrl.clone();
    let ui = msg.clone();
    let saved_label = saved.clone();
    let refresh = redraw.clone();
    line.append(&tool("Save level", move || {
        number.update();
        let data = number.value_as_int() as u8;
        success(
            &ui,
            a.edit(|v, _| {
                v.level = Some(data);
                Ok(())
            }),
            || {
                saved_label.set_text(&format!("Saved character level: {data}"));
                refresh();
            },
        );
    }));
    let a = ctrl.clone();
    let ui = msg.clone();
    let saved_label = saved.clone();
    let refresh = redraw.clone();
    line.append(&tool("Clear recorded level", move || {
        success(
            &ui,
            a.edit(|v, _| {
                v.level = None;
                Ok(())
            }),
            || {
                saved_label.set_text("Level not recorded.");
                refresh();
            },
        )
    }));
    b.append(&line);
    b.append(&saved);
    b.append(&msg);
    let links_row = gtk::Box::new(gtk::Orientation::Horizontal, 7);
    for button in links {
        links_row.append(&button);
    }
    b.append(&links_row);
    b.append(&sheet);
    b.append(&note("This profile is separate from the Demon Magus fixture. Exact workbench rolls contribute only where the native rules are verified; missing rolls and links remain marked."));
    scrolled(&b)
}

pub fn gear(ctrl: Controller) -> gtk::Box {
    let b = content();
    b.append(&heading("Equipment draft"));
    b.append(&note("Choose exact catalogue bases and unique templates. Listed ranges are not equipped rolls. The editor checks slots and common hand combinations; character requirements, dual wielding and special off-hand rules are not assumed."));
    let sets = gtk::DropDown::from_strings(&["Set I active", "Set II active"]);
    sets.update_property(&[gtk::accessible::Property::Label("Active gear weapon set")]);
    let changing = Rc::new(Cell::new(false));
    sets.set_selected(u32::from(ctrl.snapshot().weapon_view.clamp(1, 2) - 1));
    let lane = gtk::Box::new(gtk::Orientation::Horizontal, 7);
    lane.append(&label("Weapon pair"));
    lane.append(&sets);
    b.append(&lane);
    let slots = gtk::DropDown::from_strings(&Slot::ALL.map(slot_name));
    // GTK may leave a freshly bound dropdown without an active row.
    slots.set_selected(0);
    slots.update_property(&[gtk::accessible::Property::Label("Equipment slot to edit")]);
    let search = gtk::SearchEntry::builder()
        .placeholder_text("Search item base or unique name")
        .hexpand(true)
        .build();
    search.set_widget_name("draft-item-search");
    let results = gtk::DropDown::from_strings(&[]);
    results.set_hexpand(true);
    results.update_property(&[gtk::accessible::Property::Label(
        "Matching exact catalogue items",
    )]);
    let apply = gtk::Button::with_label("Equip selected base");
    let equip_craft = gtk::Button::with_label("Equip saved craft…");
    equip_craft.set_tooltip_text(Some(
        "Equip a saved exact workbench item in the selected slot of this native draft.",
    ));
    let remove = gtk::Button::with_label("Clear slot");
    let status = note("");
    let line = gtk::Box::new(gtk::Orientation::Horizontal, 7);
    for w in [
        slots.upcast_ref::<gtk::Widget>(),
        search.upcast_ref(),
        apply.upcast_ref(),
        equip_craft.upcast_ref(),
        remove.upcast_ref(),
    ] {
        line.append(w);
    }
    b.append(&line);
    b.append(&results);
    b.append(&status);
    let board = vertical(6);
    board.set_vexpand(true);
    b.append(&board);
    let entries = Rc::new(RefCell::new(Vec::<Entry>::new()));
    let refresh_board: Rc<dyn Fn()> = {
        let (b, c) = (board.downgrade(), ctrl.clone());
        Rc::new(move || {
            if let Some(b) = b.upgrade() {
                let display = crate::armory::view(
                    &crate::armory::planned(&target_items(&c.snapshot(), &c.release)),
                    None,
                );
                replace(&b, &display.widget);
            }
        })
    };
    let match_items: Rc<dyn Fn()> = {
        let (s, q, r, e, a, c, h) = (
            slots.downgrade(),
            search.downgrade(),
            results.downgrade(),
            entries.clone(),
            apply.downgrade(),
            ctrl.clone(),
            status.downgrade(),
        );
        Rc::new(move || {
            let (Some(s), Some(q), Some(r), Some(a), Some(h)) = (
                s.upgrade(),
                q.upgrade(),
                r.upgrade(),
                a.upgrade(),
                h.upgrade(),
            ) else {
                return;
            };
            let Some(slot) = Slot::ALL.get(s.selected() as usize).copied() else {
                return;
            };
            let search = q.text();
            if search.trim().is_empty() {
                a.set_sensitive(false);
                e.borrow_mut().clear();
                r.set_model(Some(&gtk::StringList::new(&[])));
                return;
            }
            let catalog = Catalog::new(&c.release);
            let mut found = Vec::new();
            for m in [Module::Bases, Module::Uniques] {
                match catalog::search(&c.release, m, &search) {
                    Ok(rows) => found.extend(
                        rows.into_iter()
                            .filter(|x| catalog.gear(&x.id).is_some_and(|g| g.class.fits(slot))),
                    ),
                    Err(err) => {
                        h.set_text(&err.to_string());
                        a.set_sensitive(false);
                        return;
                    }
                }
            }
            found.sort_by(|x, y| x.name.cmp(&y.name).then_with(|| x.id.cmp(&y.id)));
            let names = found
                .iter()
                .map(|e| format!("{} · {}", e.name, e.category))
                .collect::<Vec<_>>();
            a.set_sensitive(!found.is_empty());
            h.set_text(&format!("{} matching visible entries", found.len()));
            e.replace(found);
            r.set_model(Some(&gtk::StringList::new(
                &names.iter().map(String::as_str).collect::<Vec<_>>(),
            )));
            r.set_selected(if names.is_empty() {
                gtk::INVALID_LIST_POSITION
            } else {
                0
            });
        })
    };
    {
        let f = match_items.clone();
        search.connect_search_changed(move |_| f());
        let refresh = match_items.clone();
        search.connect_activate(move |_| refresh());
        let b = apply.downgrade();
        search.connect_changed(move |_| {
            if let Some(b) = b.upgrade() {
                b.set_sensitive(false);
            }
        });
        slots.connect_selected_notify(move |_| match_items());
    }
    {
        let (s, r, e, c, status, rf) = (
            slots.clone(),
            results.clone(),
            entries,
            ctrl.clone(),
            status.clone(),
            refresh_board.clone(),
        );
        apply.connect_clicked(move |_| {
            let Some(slot) = Slot::ALL.get(s.selected() as usize).copied() else {
                return;
            };
            let Some(id) = e.borrow().get(r.selected() as usize).map(|e| e.id.clone()) else {
                return;
            };
            let result = c.edit(|w, db| w.equip_base(slot, Some(&id), db));
            success(&status, result, || rf());
        });
    }
    let display = crate::armory::view(
        &crate::armory::planned(&target_items(&ctrl.snapshot(), &ctrl.release)),
        None,
    );
    board.append(&display.widget);
    apply.set_sensitive(false);
    {
        let (c, s, rf, changed) = (
            ctrl.clone(),
            status.clone(),
            refresh_board.clone(),
            changing.clone(),
        );
        sets.connect_selected_notify(move |q| {
            if changed.get() {
                return;
            }
            let n = if q.selected() == 1 { 2 } else { 1 };
            let result = c.edit(|w, _| {
                w.weapon_view = n;
                Ok(())
            });
            if result.is_err() {
                changed.set(true);
                q.set_selected(u32::from(c.snapshot().weapon_view.clamp(1, 2) - 1));
                changed.set(false);
            }
            success(&s, result, || rf());
        });
    }
    {
        let (c, sets, rf, changed) = (
            ctrl.clone(),
            sets.downgrade(),
            refresh_board.clone(),
            changing.clone(),
        );
        b.connect_map(move |_| {
            if let Some(m) = sets.upgrade() {
                changed.set(true);
                m.set_selected(u32::from(c.snapshot().weapon_view.clamp(1, 2) - 1));
                changed.set(false);
            }
            rf();
        });
    }
    {
        let (ctrl, slots, status, redraw, root) = (
            ctrl.clone(),
            slots.clone(),
            status.clone(),
            refresh_board.clone(),
            b.downgrade(),
        );
        equip_craft.connect_clicked(move |button| {
            let Some(slot) = Slot::ALL.get(slots.selected() as usize).copied() else { return; };
            let active = ctrl.snapshot().weapon_view;
            let name = match (slot,active) {
                (Slot::MainHand|Slot::OffHand,2) => format!("Set II · {}", slot_name(slot)),
                (Slot::MainHand|Slot::OffHand,_) => format!("Set I · {}", slot_name(slot)),
                _ => slot_name(slot).to_owned(),
            };
            let dialog = gtk::FileDialog::builder().title(format!("Equip saved workbench item · {name}")).modal(true).build();
            let parent = button.root().and_then(|r| r.downcast::<gtk::Window>().ok());
            let (ctrl, status, redraw, root) = (ctrl.clone(), status.clone(), redraw.clone(), root.clone());
            dialog.open(parent.as_ref(), None::<&gtk::gio::Cancellable>, move |out| {
                if !root.upgrade().is_some_and(|r|r.is_mapped()) { return; }
                let Ok(file) = out else { return; };
                let Some(path) = file.path() else { status.set_text("Choose a local file."); return; };
                if ctrl.snapshot().weapon_view != active {
                    status.set_text("The active set changed. Choose the saved craft again.");
                    return;
                }
                let result = crafting::workbench::portable::read(&path).map_err(|e|e.to_string().into())
                    .and_then(|v|ctrl.edit(|w,db|w.equip_craft(slot,&v,db)));
                success(&status,result, || {
                    status.set_text("Equipped the exact ordinary item in this native build. No game gear changed.");
                    redraw();
                });
            });
        });
    }
    remove.connect_clicked(move |_| {
        let Some(slot) = Slot::ALL.get(slots.selected() as usize).copied() else {
            return;
        };
        let result = ctrl.edit(|w, db| w.equip_base(slot, None, db));
        success(&status, result, || refresh_board());
    });
    b
}

fn gem_rows(ctrl: &Controller) -> gtk::Box {
    let c = Catalog::new(&ctrl.release);
    let view = vertical(5);
    let w = ctrl.snapshot();
    let report = w.loadout.validate(&c).unwrap_or_default();
    for (i, g) in w.loadout.groups().iter().enumerate() {
        let card = vertical(5);
        card.add_css_class("plan-card");
        card.append(&styled(
            &format!(
                "{}. {}",
                i + 1,
                c.gem_label(g.gem(), false)
                    .unwrap_or_else(|| g.gem().into())
            ),
            "title-2",
        ));
        card.append(&note(
            &g.level()
                .map(|n| format!("Base gem level {n} · effective level not modeled"))
                .unwrap_or_else(|| "Base gem level not recorded".into()),
        ));
        for k in g.supports() {
            let compatibility = report
                .iter()
                .find(|r| r.group == i && r.support == *k)
                .map(|r| r.compatibility);
            let known = if compatibility == Some(Compatibility::Verified) {
                "catalogue link allowed"
            } else {
                "compatibility not verified"
            };
            card.append(&label(&format!(
                "{} · {known}",
                c.gem_label(k, true).unwrap_or_else(|| k.clone())
            )));
        }
        view.append(&card);
    }
    if w.loadout.groups().is_empty() {
        view.append(&note("No skill groups selected."));
    }
    view
}

pub fn skills(ctrl: Controller) -> gtk::Box {
    let b = content();
    b.append(&heading("Skill gem draft"));
    b.append(&note("Pick exact gem entries, then add supports. Known type and support-category restrictions are applied. A legal link does not prove which skill parts the support changes."));
    let groups = gtk::DropDown::from_strings(&[]);
    let support = gtk::CheckButton::with_label("Search support gems");
    let search = gtk::SearchEntry::builder()
        .placeholder_text("Search catalogue gems")
        .hexpand(true)
        .build();
    search.set_widget_name("draft-gem-search");
    let results = gtk::DropDown::from_strings(&[]);
    results.set_hexpand(true);
    for (widget, name) in [
        (&groups, "Skill group"),
        (&results, "Matching catalogue gems"),
    ] {
        widget.update_property(&[gtk::accessible::Property::Label(name)]);
    }
    let apply = gtk::Button::with_label("Add to draft");
    apply.set_sensitive(false);
    let remove_group = gtk::Button::with_label("Remove selected group");
    let links = gtk::DropDown::from_strings(&[]);
    let remove_link = gtk::Button::with_label("Remove selected support");
    let row = gtk::Box::new(gtk::Orientation::Horizontal, 7);
    for w in [
        search.upcast_ref::<gtk::Widget>(),
        support.upcast_ref(),
        apply.upcast_ref(),
    ] {
        row.append(w);
    }
    b.append(&row);
    b.append(&results);
    let row = gtk::Box::new(gtk::Orientation::Horizontal, 7);
    for w in [
        groups.upcast_ref::<gtk::Widget>(),
        remove_group.upcast_ref(),
        links.upcast_ref(),
        remove_link.upcast_ref(),
    ] {
        row.append(w);
    }
    b.append(&row);
    let level = gtk::SpinButton::with_range(0., 20., 1.);
    level.set_numeric(true);
    level.update_property(&[gtk::accessible::Property::Label(
        "Base gem level, zero not recorded",
    )]);
    let set_level = gtk::Button::with_label("Save base level");
    let lr = gtk::Box::new(gtk::Orientation::Horizontal, 7);
    lr.append(&label("Selected gem's base level · 0 = not recorded"));
    lr.append(&level);
    lr.append(&set_level);
    b.append(&lr);
    let status = note("");
    b.append(&status);
    let deck = vertical(0);
    b.append(&scrolled(&deck));
    let entries = Rc::new(RefCell::new(Vec::<Entry>::new()));
    let paint_links: Rc<dyn Fn()> = {
        let (g, w, c, a, ll, button) = (
            groups.downgrade(),
            links.downgrade(),
            ctrl.clone(),
            remove_link.downgrade(),
            level.downgrade(),
            set_level.downgrade(),
        );
        Rc::new(move || {
            let (Some(g), Some(w), Some(a)) = (g.upgrade(), w.upgrade(), a.upgrade()) else {
                return;
            };
            let d = c.snapshot();
            let group = d.loadout.groups().get(g.selected() as usize);
            if let Some(level) = ll.upgrade() {
                level.set_value(group.and_then(|m| m.level()).unwrap_or_default() as f64);
            }
            if let Some(b) = button.upgrade() {
                b.set_sensitive(group.is_some());
            }
            let cat = Catalog::new(&c.release);
            let names = d
                .loadout
                .groups()
                .get(g.selected() as usize)
                .map_or_else(Vec::new, |v| {
                    v.supports()
                        .iter()
                        .map(|id| cat.gem_label(id, true).unwrap_or_else(|| id.to_owned()))
                        .collect()
                });
            w.set_model(Some(&gtk::StringList::new(
                &names.iter().map(String::as_str).collect::<Vec<_>>(),
            )));
            w.set_selected(if names.is_empty() {
                gtk::INVALID_LIST_POSITION
            } else {
                0
            });
            a.set_sensitive(!names.is_empty());
        })
    };
    let repaint: Rc<dyn Fn()> = {
        let (g, d, c, after, rm) = (
            groups.downgrade(),
            deck.downgrade(),
            ctrl.clone(),
            paint_links.clone(),
            remove_group.downgrade(),
        );
        Rc::new(move || {
            let (Some(g), Some(d), Some(rm)) = (g.upgrade(), d.upgrade(), rm.upgrade()) else {
                return;
            };
            let w = c.snapshot();
            let index = g.selected() as usize;
            let db = Catalog::new(&c.release);
            let tags = w
                .loadout
                .groups()
                .iter()
                .enumerate()
                .map(|(i, x)| {
                    format!(
                        "{}. {}",
                        i + 1,
                        db.gem_label(x.gem(), false)
                            .unwrap_or_else(|| x.gem().into())
                    )
                })
                .collect::<Vec<_>>();
            g.set_model(Some(&gtk::StringList::new(
                &tags.iter().map(String::as_str).collect::<Vec<_>>(),
            )));
            g.set_selected(if tags.is_empty() {
                gtk::INVALID_LIST_POSITION
            } else {
                index.min(tags.len() - 1) as u32
            });
            rm.set_sensitive(!tags.is_empty());
            replace(&d, &gem_rows(&c));
            after();
        })
    };
    {
        let a = paint_links.clone();
        groups.connect_selected_notify(move |_| a());
    }
    let search_gems: Rc<dyn Fn()> = {
        let (q, s, a, r, e, c) = (
            search.downgrade(),
            support.downgrade(),
            apply.downgrade(),
            results.downgrade(),
            entries.clone(),
            ctrl.clone(),
        );
        Rc::new(move || {
            let (Some(q), Some(s), Some(a), Some(r)) =
                (q.upgrade(), s.upgrade(), a.upgrade(), r.upgrade())
            else {
                return;
            };
            let t = q.text();
            let as_support = s.is_active();
            let m = if as_support {
                Module::Supports
            } else {
                Module::Skills
            };
            let kind = if as_support {
                GemKind::Support
            } else {
                GemKind::Skill
            };
            let db = Catalog::new(&c.release);
            let mut matches = if t.trim().is_empty() {
                vec![]
            } else {
                catalog::search(&c.release, m, &t)
                    .unwrap_or_default()
                    .into_iter()
                    .filter(|e| db.gem(&e.id).is_some_and(|g| g.kind == kind))
                    .collect::<Vec<_>>()
            };
            matches.sort_by_key(|e| {
                if e.name.eq_ignore_ascii_case(t.trim()) {
                    0
                } else {
                    1
                }
            });
            let names = matches.iter().map(|e| e.name.as_str()).collect::<Vec<_>>();
            r.set_model(Some(&gtk::StringList::new(&names)));
            r.set_selected(if matches.is_empty() {
                gtk::INVALID_LIST_POSITION
            } else {
                0
            });
            a.set_sensitive(!matches.is_empty());
            e.replace(matches);
        })
    };
    {
        let f = search_gems.clone();
        search.connect_search_changed(move |_| f());
        let refresh = search_gems.clone();
        search.connect_activate(move |_| refresh());
        let b = apply.downgrade();
        search.connect_changed(move |_| {
            if let Some(b) = b.upgrade() {
                b.set_sensitive(false);
            }
        });
    }
    support.connect_toggled(move |_| search_gems());
    {
        let (g, c, s, support, rf) = (
            groups.clone(),
            ctrl.clone(),
            status.clone(),
            support.clone(),
            repaint.clone(),
        );
        apply.connect_clicked(move |_| {
            let Some(id) = entries
                .borrow()
                .get(results.selected() as usize)
                .map(|x| x.id.clone())
            else {
                return;
            };
            let group = g.selected() as usize;
            let result = c.edit(|w, r| {
                w.loadout = if support.is_active() {
                    w.loadout.add_support(group, &id, r)?
                } else {
                    w.loadout
                        .set_skill_group(w.loadout.groups().len(), &id, r)?
                };
                Ok(())
            });
            success(&s, result, || rf());
        });
    }
    {
        let (g, c, s, rf) = (
            groups.clone(),
            ctrl.clone(),
            status.clone(),
            repaint.clone(),
        );
        remove_group.connect_clicked(move |_| {
            let result = c.edit(|w, r| {
                w.loadout = w.loadout.remove_skill_group(g.selected() as usize, r)?;
                Ok(())
            });
            success(&s, result, || rf());
        });
    }
    {
        let (g, c, s, rf) = (
            groups.clone(),
            ctrl.clone(),
            status.clone(),
            repaint.clone(),
        );
        remove_link.connect_clicked(move |_| {
            let ix = g.selected() as usize;
            let link = links.selected() as usize;
            let result = c.edit(|w, r| {
                let id = w
                    .loadout
                    .groups()
                    .get(ix)
                    .and_then(|g| g.supports().get(link))
                    .ok_or("Select a support first.")?
                    .clone();
                w.loadout = w.loadout.remove_support(ix, &id, r)?;
                Ok(())
            });
            success(&s, result, || rf());
        });
    }
    {
        let c = ctrl.clone();
        let g = groups.clone();
        let s = status.clone();
        let repaint = repaint.clone();
        set_level.connect_clicked(move |_| {
            level.update();
            let n = level.value_as_int() as u8;
            let next = c.edit(|w, r| {
                w.loadout =
                    w.loadout
                        .set_gem_level(g.selected() as usize, (n > 0).then_some(n), r)?;
                Ok(())
            });
            success(&s, next, || repaint());
        });
    }
    repaint();
    b
}

#[cfg(test)]
mod gtk_tests {
    use super::*;
    fn find<T: IsA<gtk::Widget> + Clone + glib::types::StaticType>(
        w: &gtk::Widget,
        by: impl Fn(&T) -> bool + Copy,
    ) -> Option<T> {
        if let Some(m) = w.downcast_ref::<T>().filter(|v| by(v)) {
            return Some(m.clone());
        }
        let mut next = w.first_child();
        while let Some(w) = next {
            if let Some(t) = find::<T>(&w, by) {
                return Some(t);
            }
            next = w.next_sibling();
        }
        None
    }
    use gtk::glib;
    #[test]
    #[ignore = "requires a local GTK display"]
    fn native_scoped_attribute_choice_follows_active_weapon() {
        use passives::weapon_sets::{Budget, Scope, WeaponGraph, WeaponRoutes};
        use std::collections::{BTreeSet, VecDeque};
        gtk::init().unwrap();
        let db = Rc::new(Store::memory().unwrap());
        let build = db
            .create("Route QA", "Witch", "Infernalist", false)
            .unwrap();
        let p = catalog::default_release();
        let data = catalog::tree(&p).unwrap();
        let g = WeaponGraph::new(&data, "Witch").unwrap();
        let og = passives::RouteGraph::new(&data, "Witch").unwrap();
        let empty = WeaponRoutes::new(
            &g,
            Budget {
                shared_pool: 20,
                per_set_cap: 10,
            },
        )
        .unwrap();
        let root = data.nodes.iter().position(|n| n.id == g.root()).unwrap();
        let mut adj = vec![Vec::<usize>::new(); data.nodes.len()];
        for (a, b) in data.edges {
            adj[a].push(b);
            adj[b].push(a);
        }
        let mut queue = VecDeque::from([(root, empty)]);
        let mut been = BTreeSet::from([root]);
        let (id, route) = loop {
            let (last, path) = queue.pop_front().expect("reachable generic attribute node");
            let mut found = None;
            for &next in &adj[last] {
                if been.contains(&next) {
                    continue;
                }
                let id = &data.nodes[next].id;
                if og.attribute_point_value(id).is_some()
                    && let Ok(route) = path.assign(id, Some(Scope::Set1), &g)
                {
                    found = Some((id.clone(), route));
                    break;
                }
                if let Ok(path) = path.assign(id, Some(Scope::Shared), &g) {
                    queue.push_back((next, path));
                    been.insert(next);
                }
            }
            if let Some(found) = found {
                break found;
            }
        };
        let ctrl = Controller::open(&build, &p, db.clone(), Rc::new(|_| {})).unwrap();
        ctrl.edit(|w, _| {
            w.weapon_scope = Some(route.to_json());
            w.level = Some(60);
            Ok(())
        })
        .unwrap();
        let panel = crate::weapon_view::page(ctrl.clone());
        let win = gtk::Window::builder()
            .child(&panel)
            .default_width(1180)
            .default_height(800)
            .build();
        crate::build_view::install_theme(&win);
        win.present();
        let input = find::<gtk::SearchEntry>(panel.upcast_ref(), |f| {
            f.widget_name() == "weapon-node-search"
        })
        .unwrap();
        input.set_text(&id);
        input.emit_by_name::<()>("search-changed", &[]);
        let attr = find::<gtk::DropDown>(panel.upcast_ref(), |f| {
            f.widget_name() == "weapon-attribute-select"
        })
        .unwrap();
        assert!(attr.is_visible());
        attr.set_selected(1);
        let save = find::<gtk::Button>(panel.upcast_ref(), |b| {
            b.label().as_deref() == Some("Save attribute choice")
        })
        .unwrap();
        save.emit_clicked();
        assert_eq!(
            ctrl.snapshot()
                .scope_attributes
                .as_ref()
                .and_then(|a| a.get(&id)),
            Some(&passives::Attribute::Strength)
        );
        let get_str = || {
            let sheet = known_sheet(&build, &ctrl);
            find::<gtk::Label>(sheet.upcast_ref(), |l| l.label().contains(" Strength · "))
                .unwrap()
                .label()
                .split_once(" Strength")
                .unwrap()
                .0
                .parse::<u16>()
                .unwrap()
        };
        let a = get_str();
        ctrl.edit(|w, _| {
            w.weapon_view = 2;
            Ok(())
        })
        .unwrap();
        assert_eq!(a - get_str(), og.attribute_point_value(&id).unwrap());
        let (_, v) = db.load_workspace(build.id, &p).unwrap().unwrap();
        assert_eq!(
            v.scope_attributes.unwrap()[&id],
            passives::Attribute::Strength
        );
        win.close();
    }

    #[test]
    #[ignore = "requires a local GTK display"]
    fn native_editable_draft_gear_skill_and_base_level() {
        gtk::init().unwrap();
        let db = Rc::new(Store::memory().unwrap());
        let build = db
            .create("Interface QA", "Witch", "Infernalist", false)
            .unwrap();
        let path = catalog::default_release();
        let ctrl = Controller::open(&build, &path, db.clone(), Rc::new(|_| {})).unwrap();
        let win = gtk::Window::builder()
            .default_width(1030)
            .default_height(720)
            .build();
        crate::build_view::install_theme(&win);
        let gear = gear(ctrl.clone());
        win.set_child(Some(&gear));
        win.present();
        let field = find::<gtk::SearchEntry>(gear.upcast_ref(), |w| {
            w.widget_name() == "draft-item-search"
        })
        .unwrap();
        field.set_text("Bone Wand");
        field.emit_by_name::<()>("activate", &[]);
        let button = find::<gtk::Button>(gear.upcast_ref(), |b| {
            b.label().as_deref() == Some("Equip selected base")
        })
        .unwrap();
        assert!(
            button.is_sensitive(),
            "search: {:?}; status: {:?}; slot: {:?}",
            field.text(),
            find::<gtk::Label>(gear.upcast_ref(), |w| w.label().contains("matching"))
                .map(|l| l.label()),
            find::<gtk::DropDown>(gear.upcast_ref(), |w| w
                .model()
                .is_some_and(|m| m.n_items() == Slot::ALL.len() as u32))
            .map(|d| d.selected())
        );
        button.emit_clicked();
        assert!(
            ctrl.snapshot()
                .loadout
                .equipped(Slot::MainHand)
                .is_some_and(|id| id.ends_with("FourWand2"))
        );
        // Draft-specific weapon sets must not borrow a sceptre or Spirit
        // from the inactive set, even when both sets use the same wand base.
        ctrl.edit(|w, repo| {
            let sceptre = "Metadata/Items/Weapons/OneHandWeapons/Sceptres/FourSceptre8";
            w.loadout = w.loadout.equip(Slot::OffHand, Some(sceptre), repo)?;
            w.level = Some(60);
            Ok(())
        })
        .unwrap();
        let spirit = |value: &str| {
            let panel = known_sheet(&build, &ctrl);
            assert!(
                find::<gtk::Label>(panel.upcast_ref(), |l| l.label().starts_with(value)).is_some()
            );
        };
        spirit("100 known Spirit");
        ctrl.edit(|w, _| {
            w.weapon_view = 2;
            Ok(())
        })
        .unwrap();
        spirit("0 known Spirit");
        assert!(ctrl.snapshot().items(&path).is_empty());
        ctrl.edit(|w, _| {
            w.weapon_view = 1;
            Ok(())
        })
        .unwrap();
        spirit("100 known Spirit");
        let compare = gear_diff(build.clone(), ctrl.clone());
        win.set_child(Some(&compare));
        while gtk::glib::MainContext::default().pending() {
            gtk::glib::MainContext::default().iteration(false);
        }
        assert!(
            find::<gtk::Label>(compare.upcast_ref(), |l| l.text()
                == "Known Spirit before reservation: 100 → 0 (-100)")
            .is_some()
        );
        assert_eq!(ctrl.snapshot().weapon_view, 1);
        let panel = skills(ctrl.clone());
        win.set_child(Some(&panel));
        let field = find::<gtk::SearchEntry>(panel.upcast_ref(), |w| {
            w.widget_name() == "draft-gem-search"
        })
        .unwrap();
        let add = find::<gtk::Button>(panel.upcast_ref(), |b| {
            b.label().as_deref() == Some("Add to draft")
        })
        .unwrap();
        field.set_text("Entangle");
        field.emit_by_name::<()>("activate", &[]);
        assert!(add.is_sensitive());
        add.emit_clicked();
        let gem = ctrl.snapshot().loadout.groups()[0].gem().to_owned();
        assert!(gem.ends_with("SkillGemEntangle"));
        let check = find::<gtk::CheckButton>(panel.upcast_ref(), |c| {
            c.label().as_deref() == Some("Search support gems")
        })
        .unwrap();
        check.set_active(true);
        field.set_text("Freeze");
        field.emit_by_name::<()>("activate", &[]);
        assert!(add.is_sensitive());
        add.emit_clicked();
        let spin = find::<gtk::SpinButton>(panel.upcast_ref(), |_| true).unwrap();
        spin.set_value(20.);
        find::<gtk::Button>(panel.upcast_ref(), |b| {
            b.label().as_deref() == Some("Save base level")
        })
        .unwrap()
        .emit_clicked();
        let (_, read) = db.load_workspace(build.id, &path).unwrap().unwrap();
        assert_eq!(read.loadout.groups()[0].level(), Some(20));
        assert!(read.loadout.groups()[0].supports()[0].ends_with("SupportGemGlaciation"));
        assert_eq!(db.active().unwrap(), 0);
        win.close();
    }
}
