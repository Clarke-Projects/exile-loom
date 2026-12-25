use crate::{content, heading, label, scrolled, vertical};
use builds::{
    Build, Store,
    drafts::{Catalog, Workspace},
};
use catalog::Module;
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
mod default_weapon_view;
mod gem_board;
pub mod socket_editor;
pub(crate) use gem_board::ViewState as SkillViewState;
pub use gem_board::gem_board;
type Changed = Rc<dyn Fn(&Workspace)>;
type WorkspaceListeners = Rc<RefCell<Vec<Weak<dyn Fn()>>>>;
type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;

thread_local! {
    static TREES: RefCell<BTreeMap<(PathBuf,String,String),Weak<catalog::Tree>>> = const { RefCell::new(BTreeMap::new()) };
}
/// Class-resolved trees are cached by release AND class/ascendancy identity:
/// a same-process Witch → Sorceress → Witch switch must never reuse a cached
/// tree resolved for another class (the physical tree is shared, the resolved
/// effects are not).
fn tree_for(release: &Path, class: &str, ascendancy: &str) -> Result<Rc<catalog::Tree>> {
    let key = (
        release.to_path_buf(),
        class.to_owned(),
        ascendancy.to_owned(),
    );
    if let Some(tree) = TREES.with_borrow(|c| c.get(&key).and_then(Weak::upgrade)) {
        return Ok(tree);
    }
    let tree = Rc::new(catalog::tree_for(release, class, Some(ascendancy))?);
    TREES.with_borrow_mut(|c| {
        c.retain(|_, v| v.strong_count() > 0);
        c.insert(key, Rc::downgrade(&tree));
    });
    Ok(tree)
}
#[derive(Default)]
struct WorkspaceTree {
    data: OnceCell<Rc<catalog::Tree>>,
    ordinary_graph: OnceCell<Rc<passives::RouteGraph>>,
    weapon_graph: OnceCell<Rc<passives::weapon_sets::WeaponGraph>>,
    jewel_context: OnceCell<Rc<passives::jewels::JewelContext>>,
    class_attributes: OnceCell<[i64; 3]>,
}

#[derive(Clone)]
pub struct Controller {
    workspace: Rc<RefCell<Workspace>>,
    revision: Rc<Cell<i64>>,
    store: Rc<Store>,
    release: PathBuf,
    class: Rc<str>,
    ascendancy: Rc<str>,
    tree: Rc<WorkspaceTree>,
    id: i64,
    changed: Changed,
    workspace_listeners: WorkspaceListeners,
    gem_view: Rc<gem_board::ViewState>,
    equipment_parent: Option<(Rc<Controller>, usize)>,
}
impl Controller {
    pub fn open(build: &Build, release: &Path, store: Rc<Store>, changed: Changed) -> Result<Self> {
        Self::open_with_view(build, release, store, changed, Default::default())
    }
    pub(crate) fn open_with_view(
        build: &Build,
        release: &Path,
        store: Rc<Store>,
        changed: Changed,
        gem_view: Rc<SkillViewState>,
    ) -> Result<Self> {
        let (revision, workspace) = store.load_workspace(build.id, release)?.unwrap_or_default();
        Ok(Self {
            workspace: Rc::new(RefCell::new(workspace)),
            revision: Rc::new(Cell::new(revision)),
            store,
            release: release.to_owned(),
            class: Rc::from(build.class.as_str()),
            ascendancy: Rc::from(build.ascendancy.as_str()),
            tree: Rc::new(WorkspaceTree::default()),
            id: build.id,
            changed,
            workspace_listeners: Default::default(),
            gem_view,
            equipment_parent: None,
        })
    }
    fn for_equipment(&self, source: usize, initial: &Workspace) -> Self {
        let mut gear = self.clone();
        let workspace = self.snapshot().equipment_edits[source]
            .as_deref()
            .cloned()
            .unwrap_or_else(|| initial.clone());
        gear.workspace = Rc::new(RefCell::new(workspace));
        gear.changed = Rc::new(|_| {});
        gear.workspace_listeners = Default::default();
        gear.equipment_parent = Some((Rc::new(self.clone()), source));
        gear
    }
    pub(crate) fn edit(
        &self,
        apply: impl FnOnce(&mut Workspace, &Catalog<'_>) -> Result<()>,
    ) -> Result<()> {
        let c = Catalog::new(&self.release);
        let mut next = self.workspace.borrow().clone();
        apply(&mut next, &c)?;
        self.commit(next)
    }
    fn commit(&self, next: Workspace) -> Result<()> {
        if let Some((parent, source)) = &self.equipment_parent {
            let mut root = parent.snapshot();
            root.equipment_edits[*source] = Some(Box::new(next.clone()));
            parent.commit(root)?;
        } else {
            let rev =
                self.store
                    .save_workspace(self.id, self.revision.get(), &next, &self.release)?;
            self.revision.set(rev);
        }
        self.workspace.replace(next);
        (self.changed)(&self.workspace.borrow());
        let mut listeners = self.workspace_listeners.borrow_mut();
        listeners.retain(|listener| {
            if listener.strong_count() == 0 {
                return false;
            }
            let listener = listener.clone();
            gtk::glib::idle_add_local_once(move || {
                if let Some(redraw) = listener.upgrade() {
                    redraw();
                }
            });
            true
        });
        Ok(())
    }
    fn on_workspace_edit(&self, refresh: &Rc<dyn Fn()>) {
        let mut listeners = self.workspace_listeners.borrow_mut();
        listeners.retain(|listener| listener.strong_count() != 0);
        listeners.push(Rc::downgrade(refresh));
    }
    pub fn release(&self) -> &Path {
        &self.release
    }
    pub(crate) fn tree_data(&self) -> Result<Rc<catalog::Tree>> {
        if let Some(t) = self.tree.data.get() {
            return Ok(t.clone());
        }
        let t = tree_for(&self.release, &self.class, &self.ascendancy)?;
        let _ = self.tree.data.set(t.clone());
        Ok(t)
    }
    pub(crate) fn route_graph(&self) -> Result<Rc<passives::RouteGraph>> {
        if let Some(g) = self.tree.ordinary_graph.get() {
            return Ok(g.clone());
        }
        let data = self.tree_data()?;
        let g = Rc::new(
            passives::RouteGraph::with_ascendancy(&data, &self.class, &self.ascendancy)
                .map_err(|e| e.note())?,
        );
        let _ = self.tree.ordinary_graph.set(g.clone());
        Ok(g)
    }
    pub(crate) fn weapon_graph(&self) -> Result<Rc<passives::weapon_sets::WeaponGraph>> {
        self.weapon_graph_for(&self.snapshot())
    }
    pub(crate) fn weapon_graph_for(
        &self,
        draft: &Workspace,
    ) -> Result<Rc<passives::weapon_sets::WeaponGraph>> {
        if passives::jewels::JewelContext::requires_grants(draft.jewels.as_ref()) {
            let context = self
                .jewel_context(draft)?
                .ok_or("Missing verified jewel geometry")?;
            return Ok(Rc::new(context.graph_for(draft.jewels.as_ref())?));
        }
        if let Some(g) = self.tree.weapon_graph.get() {
            return Ok(g.clone());
        }
        let data = self.tree_data()?;
        let g = Rc::new(passives::weapon_sets::WeaponGraph::new(&data, &self.class)?);
        let _ = self.tree.weapon_graph.set(g.clone());
        Ok(g)
    }
    fn jewel_context(
        &self,
        workspace: &Workspace,
    ) -> Result<Option<Rc<passives::jewels::JewelContext>>> {
        if workspace.jewels.is_none() {
            return Ok(None);
        }
        if let Some(context) = self.tree.jewel_context.get() {
            return Ok(Some(context.clone()));
        }
        let context = Rc::new(passives::jewels::JewelContext::open(
            self.release(),
            &self.class,
        )?);
        let _ = self.tree.jewel_context.set(context.clone());
        Ok(Some(context))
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
    pub(crate) fn active_passives(
        &self,
        draft: &Workspace,
        saved: &passives::RouteState,
    ) -> Result<std::collections::BTreeSet<String>> {
        let graph = draft
            .weapon_scope
            .as_ref()
            .map(|_| self.weapon_graph_for(draft))
            .transpose()?;
        app_core::saved_calculation::active_passives(draft, saved, graph.as_deref())
    }

    pub(crate) fn calculation_equipment(
        &self,
        draft: &Workspace,
    ) -> Result<app_core::workspace_equipment::WorkspaceEquipment> {
        let saved = self.ordinary()?;
        self.route_graph()?
            .validate(&saved)
            .map_err(|error| error.note())?;
        let active = self.active_passives(draft, &saved)?;
        Ok(app_core::workspace_equipment::project(
            draft,
            self.release(),
            self.tree_data()?.as_ref(),
            &active,
        )?)
    }
    pub(crate) fn effective_passive_views(&self, draft: &Workspace) -> Result<Value> {
        let saved = self.ordinary()?;
        self.route_graph()?
            .validate(&saved)
            .map_err(|error| error.note())?;
        let graph = draft
            .weapon_scope
            .as_ref()
            .map(|_| self.weapon_graph_for(draft))
            .transpose()?;
        let active = app_core::saved_calculation::active_passives(draft, &saved, graph.as_deref())?;
        let context = self.jewel_context(draft)?;
        let projection = app_core::saved_calculation::effective_passives(
            draft,
            self.release(),
            self.tree_data()?.as_ref(),
            graph.as_deref(),
            &active,
            context.as_deref(),
        )?;
        Ok(json!(projection.changed_node_views()))
    }
    pub(crate) fn skill_modifiers(
        &self,
        draft: &Workspace,
    ) -> Result<calc::skill_modifiers::HitModifiers> {
        let route = self.ordinary()?;
        self.route_graph()?
            .validate(&route)
            .map_err(|error| error.note())?;
        let graph = draft
            .weapon_scope
            .as_ref()
            .map(|_| self.weapon_graph_for(draft))
            .transpose()?;
        let active = app_core::saved_calculation::active_passives(draft, &route, graph.as_deref())?;
        let jewel_context = self.jewel_context(draft)?;
        app_core::skills::workspace_hit_modifiers(
            draft,
            self.release(),
            self.tree_data()?.as_ref(),
            &active,
            graph.as_deref(),
            jewel_context.as_deref(),
        )
    }
    pub fn snapshot(&self) -> Workspace {
        self.workspace.borrow().clone()
    }
}
pub fn target_items(w: &Workspace, release: &Path) -> Value {
    json!({"items":w.items(release)})
}
/// Preserve current overlay behavior while supplying both exact planned sets to the wizard.
pub fn filter_target_items(w: &Workspace, release: &Path, build_id: i64) -> Value {
    let sets = [1, 2].map(|set| {
        builds::reference_equipment::planned(&json!({"items": w.items_for_set(release,set)}))
    });
    json!({"items":w.items(release),"_filter_planned_sets":sets,"_filter_build_id":build_id,"_filter_checked_crafts":true})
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
        Slot::Charm1 => "Charm 1",
        Slot::Charm2 => "Charm 2",
        Slot::Charm3 => "Charm 3",
    }
}

fn draft_report(
    build: &Build,
    ctrl: &Controller,
    set: Option<u8>,
) -> Result<calc::draft_sheet::Sheet> {
    draft_character(build, ctrl, set).map(|(sheet, _)| sheet)
}

fn draft_character(
    build: &Build,
    ctrl: &Controller,
    set: Option<u8>,
) -> Result<(calc::draft_sheet::Sheet, app_core::spirit_budget::Budget)> {
    let mut workspace = ctrl.snapshot();
    if let Some(set) = set {
        workspace.weapon_view = set;
    }
    let tree = ctrl.tree_data()?;
    let route_graph = ctrl.route_graph()?;
    let weapon_graph = workspace
        .weapon_scope
        .as_ref()
        .map(|_| ctrl.weapon_graph())
        .transpose()?;
    let jewel_context = ctrl.jewel_context(&workspace)?;
    let saved_route = ctrl.ordinary()?;
    let campaign = ctrl
        .store
        .load_campaign(build.id)?
        .map(|(_, v)| calc::campaign::evaluate(&v).map(|p| p.totals))
        .transpose()?
        .unwrap_or_default();
    app_core::saved_calculation::evaluate_workspace(app_core::saved_calculation::WorkspaceInput {
        workspace: &workspace,
        release: &ctrl.release,
        tree: &tree,
        route_graph: &route_graph,
        weapon_graph: weapon_graph.as_deref(),
        jewel_context: jewel_context.as_deref(),
        saved_route: &saved_route,
        base_attributes: ctrl.base_attributes()?,
        campaign,
    })
}

mod draft_overview;
pub mod inline_equipment;
mod inline_rolls;
#[cfg(test)]
mod item_editor;
#[cfg(test)]
use draft_overview::known_sheet;
pub use draft_overview::overview;
/// Show both existing weapon pairs. Does not select a set, create a
/// hypothetical substitution or re-use the protected build's DPS model.
pub fn gear_diff(build: Build, ctrl: Controller) -> gtk::Box {
    let b = vertical(0);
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
/// Entry point from the read-only planned build. Edits go to a new native
/// lineup; the measured/evidence profile and original plan stay untouched.
#[cfg(test)]
pub fn gem_draft_action(
    build: &Build,
    release: &Path,
    store: Rc<Store>,
    on_open: Rc<dyn Fn(Build)>,
) -> gtk::Box {
    let line = content();
    let action = gtk::Button::with_label("Create editable gem draft");
    action.set_halign(gtk::Align::Start);
    action.set_widget_name("fork-editable-gems");
    action.add_css_class("suggested-action");
    line.append(&action);
    line.append(&note("This plan stays read-only. The new draft starts with the plan’s socketable skill gems, base levels and verified support links. Gear, passives, and item- or ascendancy-granted skills stay in this plan."));
    let message = note("");
    line.append(&message);
    let id = build.id;
    let release = release.to_owned();
    action.connect_clicked(move |b| {
        b.set_sensitive(false);
        match store.fork_gems(id, &release) {
            Ok(build) => on_open(build),
            Err(error) => {
                b.set_sensitive(true);
                message.set_text(&error.to_string());
            }
        }
    });
    line
}

fn armory_slot(slot: Slot) -> &'static str {
    match slot {
        Slot::MainHand => "main",
        Slot::OffHand => "off",
        Slot::Helmet => "head",
        Slot::Body => "body",
        Slot::Gloves => "gloves",
        Slot::Boots => "boots",
        Slot::Belt => "belt",
        Slot::Amulet => "amulet",
        Slot::RingLeft => "ring1",
        Slot::RingRight => "ring2",
        Slot::LifeFlask => "life",
        Slot::ManaFlask => "mana",
        Slot::Charm1 => "charm1",
        Slot::Charm2 => "charm2",
        Slot::Charm3 => "charm3",
    }
}
fn equipped_id(ctrl: &Controller, slot: Slot) -> Option<String> {
    let w = ctrl.snapshot();
    let draft = if w.weapon_view == 2 && matches!(slot, Slot::MainHand | Slot::OffHand) {
        w.swap_gear.as_ref()?
    } else {
        &w.loadout
    };
    draft.equipped(slot).map(str::to_owned)
}
fn supported_ordinary(ctrl: &Controller, id: &str) -> bool {
    id.starts_with("Metadata/Items/")
        && Catalog::new(ctrl.release())
            .entry(Module::Bases, id)
            .is_some_and(|x| crafting::workbench::ordinary_planning_category(&x.category))
}
#[cfg(test)]
pub fn gear(ctrl: Controller) -> gtk::Box {
    let b = content();
    b.append(&heading("Equipment"));
    b.append(&note("Select a slot, then equip a base or edit its exact rolls and sockets. Unique templates and unsupported rolls stay labeled, not guessed."));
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
    apply.set_widget_name("equip-catalogue-base");
    let equip_craft = gtk::Button::with_label("Equip saved craft…");
    equip_craft.set_tooltip_text(Some(
        "Equip a saved exact workbench item in the selected slot of this native draft.",
    ));
    let remove = gtk::Button::with_label("Clear slot");
    let edit_item = gtk::Button::with_label("Edit item rolls…");
    edit_item.set_widget_name("edit-equipped-rolls");
    let edit_sockets = gtk::Button::with_label("Edit item sockets…");
    edit_sockets.set_widget_name("edit-equipped-sockets");
    let edit_search = gtk::Button::with_label("Plan rolls and equip…");
    edit_search.set_widget_name("edit-found-item-rolls");
    edit_search.set_sensitive(false);
    let status = note("");
    let line = gtk::Box::new(gtk::Orientation::Horizontal, 7);
    for w in [
        slots.upcast_ref::<gtk::Widget>(),
        search.upcast_ref(),
        apply.upcast_ref(),
        edit_search.upcast_ref(),
    ] {
        line.append(w);
    }
    b.append(&line);
    b.append(&results);
    let commands = crate::skill_layout::Rows::wrap(false);
    for button in [&edit_item, &edit_sockets, &equip_craft, &remove] {
        commands.add(button);
    }
    b.append(&commands);
    b.append(&status);
    let board = vertical(6);
    board.set_vexpand(true);
    b.append(&board);
    let entries = Rc::new(RefCell::new(Vec::<catalog::Entry>::new()));
    let repaint_slot: Rc<dyn Fn()> = {
        let (ctrl, slots, edit_item, edit_sockets) = (
            ctrl.clone(),
            slots.downgrade(),
            edit_item.downgrade(),
            edit_sockets.downgrade(),
        );
        Rc::new(move || {
            let (Some(slots), Some(rolls), Some(sockets)) =
                (slots.upgrade(), edit_item.upgrade(), edit_sockets.upgrade())
            else {
                return;
            };
            let Some(slot) = Slot::ALL.get(slots.selected() as usize).copied() else {
                return;
            };
            let current = equipped_id(&ctrl, slot);
            let modifiable = current
                .as_deref()
                .is_some_and(|id| supported_ordinary(&ctrl, id));
            rolls.set_sensitive(modifiable);
            rolls.set_tooltip_text(Some(if modifiable {
                "Add or replace verified prefixes and suffixes"
            } else {
                "No editable ordinary item in this slot"
            }));
            sockets.set_sensitive(socket_editor::available(&ctrl, slot));
        })
    };
    let active_card = Rc::new(Cell::new(0));
    let refresh_board: Rc<dyn Fn()> = {
        let (board, slots, c, after, active_card) = (
            board.downgrade(),
            slots.downgrade(),
            ctrl.clone(),
            repaint_slot.clone(),
            active_card.clone(),
        );
        Rc::new(move || {
            let (Some(board), Some(slots)) = (board.upgrade(), slots.upgrade()) else {
                return;
            };
            active_card.set(slots.selected());
            let display = crate::armory::view_pick(
                &crate::armory::planned(&target_items(&c.snapshot(), c.release())),
                Slot::ALL
                    .get(slots.selected() as usize)
                    .map_or("main", |s| armory_slot(*s)),
                Rc::new({
                    let (slots, active_card) = (slots.downgrade(), active_card.clone());
                    move |id| {
                        if let (Some(i), Some(slots)) = (
                            Slot::ALL.iter().position(|s| armory_slot(*s) == id),
                            slots.upgrade(),
                        ) {
                            active_card.set(i as u32);
                            slots.set_selected(i as u32);
                        }
                    }
                }),
            );
            replace(&board, &display.widget);
            after();
        })
    };
    let match_items: Rc<dyn Fn()> = {
        let (s, q, r, e, a, p, c, h) = (
            slots.downgrade(),
            search.downgrade(),
            results.downgrade(),
            entries.clone(),
            apply.downgrade(),
            edit_search.downgrade(),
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
                if let Some(p) = p.upgrade() {
                    p.set_sensitive(false);
                }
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
                        if let Some(p) = p.upgrade() {
                            p.set_sensitive(false);
                        }
                        return;
                    }
                }
            }
            found.sort_by(|x, y| {
                (!x.name.eq_ignore_ascii_case(search.trim()))
                    .cmp(&(!y.name.eq_ignore_ascii_case(search.trim())))
                    .then_with(|| x.name.cmp(&y.name))
                    .then_with(|| x.id.cmp(&y.id))
            });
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
            if let Some(p) = p.upgrade() {
                p.set_sensitive(
                    e.borrow()
                        .get(r.selected() as usize)
                        .is_some_and(|x| supported_ordinary(&c, &x.id)),
                );
            }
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
        let (paint, refresh) = (repaint_slot.clone(), refresh_board.clone());
        slots.connect_selected_notify(move |q| {
            if q.selected() != active_card.get() {
                refresh()
            } else {
                paint()
            }
        });
        let (c, e, p) = (ctrl.clone(), entries.clone(), edit_search.downgrade());
        results.connect_selected_notify(move |q| {
            if let Some(p) = p.upgrade() {
                p.set_sensitive(
                    e.borrow()
                        .get(q.selected() as usize)
                        .is_some_and(|x| supported_ordinary(&c, &x.id)),
                );
            }
        });
        let p = edit_search.downgrade();
        search.connect_changed(move |_| {
            if let Some(p) = p.upgrade() {
                p.set_sensitive(false);
            }
        });
    }
    {
        let (s, r, e, c, status, rf) = (
            slots.clone(),
            results.clone(),
            entries.clone(),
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
            if equipped_id(&c, slot).as_deref() == Some(id.as_str()) {
                status.set_text("This base is already equipped. Its rolls and sockets were kept.");
                return;
            }
            let result = c.edit(|w, db| w.equip_base(slot, Some(&id), db));
            success(&status, result, || rf());
        });
    }
    refresh_board();
    {
        let (c, s, r, e, refresh) = (
            ctrl.clone(),
            slots.clone(),
            results.clone(),
            entries.clone(),
            refresh_board.clone(),
        );
        edit_search.connect_clicked(move |b| {
            let Some(slot) = Slot::ALL.get(s.selected() as usize).copied() else {
                return;
            };
            let Some(id) = e.borrow().get(r.selected() as usize).map(|x| x.id.clone()) else {
                return;
            };
            if let Some(parent) = b.root().and_downcast::<gtk::Window>() {
                item_editor::present(&parent, &c, slot, id, slot_name(slot), refresh.clone());
            }
        });
    }
    {
        let (c, s, refresh) = (ctrl.clone(), slots.clone(), refresh_board.clone());
        edit_item.connect_clicked(move |b| {
            let Some(slot) = Slot::ALL.get(s.selected() as usize).copied() else {
                return;
            };
            let Some(id) = equipped_id(&c, slot) else {
                return;
            };
            if let Some(parent) = b.root().and_downcast::<gtk::Window>() {
                item_editor::present(&parent, &c, slot, id, slot_name(slot), refresh.clone());
            }
        });
    }
    {
        let (c, s, refresh) = (ctrl.clone(), slots.clone(), refresh_board.clone());
        edit_sockets.connect_clicked(move |b| {
            let Some(slot) = Slot::ALL.get(s.selected() as usize).copied() else {
                return;
            };
            if let Some(parent) = b.root().and_downcast::<gtk::Window>() {
                socket_editor::present(&parent, c.clone(), slot, refresh.clone());
            }
        });
    }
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

pub fn minions(ctrl: Controller) -> gtk::Notebook {
    let source = ctrl.clone();
    crate::minions_view::shared_page(
        app_core::skills::source_minion_rage_cap(&ctrl.release),
        app_core::skills::source_ice_armour_available(&ctrl.release),
        Rc::new(move |options| {
            let route = source.ordinary().map_err(|e| e.to_string())?.to_json();
            let campaign = source
                .store
                .load_campaign(source.id)
                .map_err(|e| e.to_string())?
                .map(|(_, v)| v);
            app_core::skills::evaluate_workspace_groups_with_campaign(
                &source.snapshot(),
                &source.release,
                &source.class,
                &source.ascendancy,
                Some(&route),
                campaign.as_ref(),
                options,
            )
            .map_err(|e| e.to_string())
        }),
        |refresh| ctrl.on_workspace_edit(refresh),
    )
}

pub fn skills(ctrl: Controller) -> gtk::Box {
    let b = content();
    b.append(&heading("Skill Gems"));
    b.append(&gem_board(ctrl));
    let panel = vertical(0);
    panel.append(&scrolled(&b));
    panel
}

/// An alternate control for the same workspace board, embedded identically
/// on both surfaces. It never mounts or rebuilds a separate board.
fn skill_list(ctrl: Controller) -> gtk::Expander {
    let advanced = gtk::Expander::new(Some("List editor"));
    advanced.set_widget_name("draft-list-editor");
    let fields = vertical(7);
    advanced.set_child(Some(&fields));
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
    let replace_gem = gtk::Button::with_label("Replace selected skill");
    replace_gem.set_sensitive(false);
    let remove_group = gtk::Button::with_label("Remove selected group");
    let links = gtk::DropDown::from_strings(&[]);
    links.update_property(&[gtk::accessible::Property::Label("Support socket to edit")]);
    groups.set_widget_name("draft-gem-group");
    links.set_widget_name("draft-gem-link");
    results.set_widget_name("draft-gem-results");
    let remove_link = gtk::Button::with_label("Remove selected support");
    let row = gtk::Box::new(gtk::Orientation::Horizontal, 7);
    for w in [
        search.upcast_ref::<gtk::Widget>(),
        support.upcast_ref(),
        apply.upcast_ref(),
        replace_gem.upcast_ref(),
    ] {
        row.append(w);
    }
    fields.append(&row);
    fields.append(&results);
    let row = gtk::Box::new(gtk::Orientation::Horizontal, 7);
    for w in [
        groups.upcast_ref::<gtk::Widget>(),
        remove_group.upcast_ref(),
        links.upcast_ref(),
        remove_link.upcast_ref(),
    ] {
        row.append(w);
    }
    fields.append(&row);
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
    fields.append(&lr);
    let matches_status = note("Search by gem name.");
    fields.append(&matches_status);
    let status = note("");
    fields.append(&status);
    let entries = Rc::new(RefCell::new(Vec::<catalog::GemMatch>::new()));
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
            let previous = w.selected();
            w.set_model(Some(&gtk::StringList::new(
                &names.iter().map(String::as_str).collect::<Vec<_>>(),
            )));
            w.set_selected(if names.is_empty() {
                gtk::INVALID_LIST_POSITION
            } else if previous == gtk::INVALID_LIST_POSITION {
                0
            } else {
                previous.min((names.len() - 1) as u32)
            });
            a.set_sensitive(!names.is_empty());
        })
    };
    let repaint: Rc<dyn Fn()> = {
        let (g, c, after, rm) = (
            groups.downgrade(),
            ctrl.clone(),
            paint_links.clone(),
            remove_group.downgrade(),
        );
        Rc::new(move || {
            let (Some(g), Some(rm)) = (g.upgrade(), rm.upgrade()) else {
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
            } else if index == gtk::INVALID_LIST_POSITION as usize {
                0
            } else {
                index.min(tags.len() - 1) as u32
            });
            rm.set_sensitive(!tags.is_empty());
            after();
        })
    };
    {
        let a = paint_links.clone();
        groups.connect_selected_notify(move |_| a());
    }
    let search_gems: Rc<dyn Fn()> = {
        let (q, s, a, replace, r, e, c, groups, links, msg) = (
            search.downgrade(),
            support.downgrade(),
            apply.downgrade(),
            replace_gem.downgrade(),
            results.downgrade(),
            entries.clone(),
            ctrl.clone(),
            groups.downgrade(),
            links.downgrade(),
            matches_status.downgrade(),
        );
        Rc::new(move || {
            let (
                Some(q),
                Some(s),
                Some(a),
                Some(replace),
                Some(r),
                Some(groups),
                Some(links),
                Some(msg),
            ) = (
                q.upgrade(),
                s.upgrade(),
                a.upgrade(),
                replace.upgrade(),
                r.upgrade(),
                groups.upgrade(),
                links.upgrade(),
                msg.upgrade(),
            )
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
            let db = Catalog::new(&c.release);
            let draft = c.snapshot();
            let group = draft.loadout.groups().get(groups.selected() as usize);
            let linked_skill = group.and_then(|g| db.gem(g.gem()));
            let preferred = e
                .borrow()
                .get(r.selected() as usize)
                .map(|row| row.id.clone());
            let mut matches = if t.trim().is_empty() && (!as_support || linked_skill.is_none()) {
                vec![]
            } else {
                catalog::search_gems(&c.release, m, &t)
                    .unwrap_or_default()
                    .into_iter()
                    .filter(|e| {
                        if as_support {
                            linked_skill.as_ref().is_some_and(|skill| {
                                db.gem(&e.id).is_some_and(|gem| {
                                    gem.kind == GemKind::Support
                                        && db.compatibility_with_links(
                                            skill,
                                            &gem,
                                            group.map_or(&[], |g| g.supports()),
                                        ) == Compatibility::Verified
                                })
                            })
                        } else {
                            db.socketable_skill(&e.id).is_some()
                        }
                    })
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
                matches
                    .iter()
                    .position(|row| preferred.as_deref() == Some(row.id.as_str()))
                    .unwrap_or(0) as u32
            });
            a.set_label(if as_support {
                "Add support"
            } else {
                "Add to draft"
            });
            replace.set_label(if as_support {
                "Replace selected support"
            } else {
                "Replace selected skill"
            });
            a.set_sensitive(!matches.is_empty());
            replace.set_sensitive(
                !matches.is_empty()
                    && if as_support {
                        links.selected() != gtk::INVALID_LIST_POSITION
                    } else {
                        group.is_some()
                    },
            );
            msg.set_text(if as_support && linked_skill.is_none() {
                "Select a skill group before searching for supports."
            } else if t.trim().is_empty() && !as_support {
                "Search by gem name."
            } else if matches.is_empty() {
                if as_support {
                    "No verified compatible supports match."
                } else {
                    "No socketable skills match."
                }
            } else {
                ""
            });
            e.replace(matches);
        })
    };
    {
        let f = search_gems.clone();
        search.connect_search_changed(move |_| f());
        let refresh = search_gems.clone();
        search.connect_activate(move |_| refresh());
        let b = apply.downgrade();
        let other = replace_gem.downgrade();
        search.connect_changed(move |_| {
            for button in [b.upgrade(), other.upgrade()].into_iter().flatten() {
                button.set_sensitive(false);
            }
        });
    }
    for field in [&groups, &links] {
        let refresh = search_gems.clone();
        field.connect_selected_notify(move |_| refresh());
    }
    {
        let refresh = search_gems.clone();
        support.connect_toggled(move |_| refresh());
    }
    {
        for (button, replace) in [(&apply, false), (&replace_gem, true)] {
            let (g, l, c, s, support, rf, results, entries, refresh) = (
                groups.clone(),
                links.clone(),
                ctrl.clone(),
                status.clone(),
                support.clone(),
                repaint.clone(),
                results.clone(),
                entries.clone(),
                search_gems.clone(),
            );
            button.connect_clicked(move |_| {
                let Some(id) = entries
                    .borrow()
                    .get(results.selected() as usize)
                    .map(|x| x.id.clone())
                else {
                    return;
                };
                let group = g.selected() as usize;
                let result = c.edit(|w, r| {
                    if (support.is_active() || replace)
                        && w.loadout
                            .groups()
                            .get(group)
                            .is_some_and(|g| builds::drafts::hound_grant::is_hound(g.gem()))
                    {
                        return Err(
                            "Use the allocated class-grant card to edit its support links.".into(),
                        );
                    }
                    w.loadout = match (support.is_active(), replace) {
                        (true, false) => w.loadout.add_support(group, &id, r)?,
                        (true, true) => {
                            w.loadout
                                .replace_support(group, l.selected() as usize, &id, r)?
                        }
                        (false, _) => {
                            let index = if replace {
                                group
                            } else {
                                w.loadout.groups().len()
                            };
                            return w.place_skill(index, &id, r);
                        }
                    };
                    Ok(())
                });
                success(&s, result, || {
                    rf();
                    if !replace && !support.is_active() {
                        g.set_selected((c.snapshot().loadout.groups().len() - 1) as u32);
                    }
                    refresh();
                });
            });
        }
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
                let i = g.selected() as usize;
                if w.loadout
                    .groups()
                    .get(i)
                    .is_some_and(|g| builds::drafts::hound_grant::is_hound(g.gem()))
                {
                    return Err("Use the class-grant card to clear its links and count.".into());
                }
                w.remove_skill(i, r)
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
                if w.loadout
                    .groups()
                    .get(ix)
                    .is_some_and(|g| builds::drafts::hound_grant::is_hound(g.gem()))
                {
                    return Err("Use the class-grant card to clear its links.".into());
                }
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
                w.set_planned_gem_level(g.selected() as usize, (n > 0).then_some(n), r)
            });
            success(&s, next, || repaint());
        });
    }
    ctrl.on_workspace_edit(&repaint);
    repaint();
    advanced.connect_map(move |_| {
        repaint();
        search_gems();
    });
    advanced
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
    fn open_list_editor(panel: &gtk::Box) {
        find::<gtk::Expander>(panel.upcast_ref(), |e| {
            e.widget_name() == "draft-list-editor"
        })
        .unwrap()
        .set_expanded(true);
    }
    use gtk::glib;
    #[test]
    fn native_radius_jewel_modifiers_match_saved_sheet_for_each_weapon_set() {
        let db = Rc::new(Store::memory().unwrap());
        let build = db
            .create("Radius calculation QA", "Witch", "Infernalist", false)
            .unwrap();
        let release = catalog::default_release();
        let mut workspace = Workspace::default();
        workspace.weapon_scope = Some(json!({
            "schema":1,"class":"Witch","sharedPool":15,"perSetCap":1,
            "shared":["44871","56216","9485","60685","1826","39037","57710","40783","15358","10320","14548","3443","55180","28544"],
            "set1":["63545"],"set2":["41905"],
        }));
        let original_rev = db
            .save_workspace(build.id, 0, &workspace, &release)
            .unwrap();
        let baseline = Controller::open(&build, &release, db.clone(), Rc::new(|_| {})).unwrap();
        workspace.jewels = Some(json!({
            "schema": 1, "catalog": catalog::DATASET,
            "socketed": {"28544": {
                "id":"Metadata/Items/Jewels/JewelRadiusInt", "rarity":"Magic",
                "mods":[{"id":"JewelRadiusCastSpeed","roll":2}]
            }}
        }));
        db.save_workspace(build.id, original_rev, &workspace, &release)
            .unwrap();
        let ctrl = Controller::open(&build, &release, db.clone(), Rc::new(|_| {})).unwrap();
        assert!(
            baseline
                .jewel_context(&baseline.snapshot())
                .unwrap()
                .is_none()
        );
        let checked = ctrl.jewel_context(&ctrl.snapshot()).unwrap().unwrap();
        let reused = ctrl.jewel_context(&ctrl.snapshot()).unwrap().unwrap();
        assert!(Rc::ptr_eq(&checked, &reused));
        for (index, set, count) in [
            (1, calc::skill_system::ActiveWeaponSet::I, 1),
            (2, calc::skill_system::ActiveWeaponSet::II, 2),
        ] {
            let mut selected = ctrl.snapshot();
            selected.weapon_view = index;
            let modifiers = ctrl.skill_modifiers(&selected).unwrap();
            let matches = modifiers
                .sources()
                .iter()
                .filter(|source| {
                    source.starts_with("Radius jewel in socket #28544")
                        && source.ends_with("2% increased Cast Speed")
                })
                .count();
            assert_eq!(matches, count);
            let baseline_sheet = draft_report(&build, &baseline, Some(index)).unwrap();
            let app_core::saved_calculation::Calculation::Workspace(reopened) =
                app_core::saved_calculation::calculate_build(&db, &release, build.id, set).unwrap()
            else {
                panic!("expected the saved native build");
            };
            assert_eq!(
                reopened.sheet.cast_speed_increased - baseline_sheet.cast_speed_increased,
                2 * count as i64
            );
        }
    }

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
            stat_value(sheet.upcast_ref(), "strength")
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
    fn native_fork_and_replace_active_skill_and_support() {
        gtk::init().unwrap();
        let data = catalog::default_release();
        let options = Rc::new(RefCell::new(None));
        let path = std::env::temp_dir().join(format!("magus-gem-fork-test-{}", std::process::id()));
        std::fs::create_dir(&path).unwrap();
        let file = path.join("builds.sqlite");
        {
            let store = Rc::new(Store::open(&file).unwrap());
            let original = Build::original();
            let saved = original.model(calc::planned());
            let entry = gem_draft_action(&original, &data, store.clone(), {
                let options = options.clone();
                Rc::new(move |build| {
                    options.replace(Some(build));
                })
            });
            let window = gtk::Window::builder()
                .default_width(1180)
                .default_height(800)
                .child(&entry)
                .build();
            window.present();
            find::<gtk::Button>(entry.upcast_ref(), |b| {
                b.widget_name() == "fork-editable-gems"
            })
            .unwrap()
            .emit_clicked();
            let draft = options.borrow_mut().take().expect("native gem draft");
            assert!(!draft.snapshot);
            assert_eq!(store.active().unwrap(), draft.id);
            let ctrl = Controller::open(&draft, &data, store.clone(), Rc::new(|_| {})).unwrap();
            let first = ctrl.snapshot();
            assert_eq!(first.loadout.groups().len(), 6);
            assert_eq!(first.loadout.groups()[0].level(), Some(20));
            assert_eq!(first.loadout.groups()[0].supports().len(), 5);
            assert!(first.loadout.groups().iter().all(
                |g| !g.gem().ends_with("SkillGemDemonMagus")
                    && !g.gem().ends_with("SkillGemHeartOfIce")
                    && !g.gem().ends_with("SummonInfernalHound")
            ));
            let editor = skills(ctrl.clone());
            window.set_child(Some(&editor));
            open_list_editor(&editor);
            let search = find::<gtk::SearchEntry>(editor.upcast_ref(), |f| {
                f.widget_name() == "draft-gem-search"
            })
            .unwrap();
            let groups = find::<gtk::DropDown>(editor.upcast_ref(), |f| {
                f.widget_name() == "draft-gem-group"
            })
            .unwrap();
            let links =
                find::<gtk::DropDown>(editor.upcast_ref(), |f| f.widget_name() == "draft-gem-link")
                    .unwrap();
            let support = find::<gtk::CheckButton>(editor.upcast_ref(), |c| {
                c.label().as_deref() == Some("Search support gems")
            })
            .unwrap();
            support.set_active(true);
            search.set_text("Efficiency II");
            search.emit_by_name::<()>("activate", &[]);
            links.set_selected(4);
            let replace_support = find::<gtk::Button>(editor.upcast_ref(), |b| {
                b.label().as_deref() == Some("Replace selected support")
            })
            .unwrap();
            assert!(replace_support.is_sensitive());
            replace_support.emit_clicked();
            let read = ctrl.snapshot();
            assert_eq!(
                &read.loadout.groups()[0].supports()[..4],
                &first.loadout.groups()[0].supports()[..4]
            );
            assert!(read.loadout.groups()[0].supports()[4].ends_with("SupportGemInspirationTwo"));
            assert_eq!(read.loadout.groups()[0].level(), Some(20));
            support.set_active(false);
            groups.set_selected(1);
            search.set_text("Thunderstorm");
            search.emit_by_name::<()>("activate", &[]);
            let replace = find::<gtk::Button>(editor.upcast_ref(), |b| {
                b.label().as_deref() == Some("Replace selected skill")
            })
            .unwrap();
            assert!(replace.is_sensitive());
            replace.emit_clicked();
            // The seeded draft already has Thunderstorm in a different
            // socket; attempting the duplicate must leave the saved gem alone.
            assert_eq!(
                ctrl.snapshot().loadout.groups()[1],
                read.loadout.groups()[1]
            );
            assert!(
                find::<gtk::Label>(editor.upcast_ref(), |l| l
                    .label()
                    .contains("already occupies a main skill slot"))
                .is_some()
            );
            search.set_text("Spark");
            search.emit_by_name::<()>("activate", &[]);
            assert!(replace.is_sensitive());
            replace.emit_clicked();
            let changed = ctrl.snapshot();
            assert_eq!(changed.loadout.groups().len(), first.loadout.groups().len());
            assert_eq!(
                changed.loadout.groups()[1].gem(),
                "Metadata/Items/Gems/SkillGemSpark"
            );
            assert_eq!(changed.loadout.groups()[1].level(), Some(1));
            assert!(changed.loadout.groups()[1].supports().is_empty());
            assert_eq!(original.model(calc::planned()), saved);
            assert!(store.load_workspace(original.id, &data).unwrap().is_none());
            assert_eq!(
                Store::open(&file)
                    .unwrap()
                    .load_workspace(draft.id, &data)
                    .unwrap()
                    .unwrap()
                    .1,
                changed
            );
            window.close();
        }
        std::fs::remove_dir_all(path).unwrap();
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
            assert_eq!(stat_value(panel.upcast_ref(), "spirit"), value);
        };
        spirit("100");
        ctrl.edit(|w, _| {
            w.weapon_view = 2;
            Ok(())
        })
        .unwrap();
        spirit("0");
        assert!(ctrl.snapshot().items(&path).is_empty());
        ctrl.edit(|w, _| {
            w.weapon_view = 1;
            Ok(())
        })
        .unwrap();
        spirit("100");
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
        open_list_editor(&panel);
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
    #[test]
    #[ignore = "requires a local GTK display"]
    fn native_skill_slots_and_spark_picker() {
        gtk::init().unwrap();
        let db = Rc::new(Store::memory().unwrap());
        let build = db.create("Slot QA", "Witch", "Infernalist", false).unwrap();
        let path = catalog::default_release();
        let ctrl = Controller::open(&build, &path, db.clone(), Rc::new(|_| {})).unwrap();
        let panel = skills(ctrl.clone());
        let win = gtk::Window::builder().child(&panel).build();
        // Match the shipped window's scoped scrollbar geometry on Breeze.
        crate::build_view::install_theme(&win);
        win.present();
        open_list_editor(&panel);
        let field = find::<gtk::SearchEntry>(panel.upcast_ref(), |w| {
            w.widget_name() == "draft-gem-search"
        })
        .unwrap();
        let add = find::<gtk::Button>(panel.upcast_ref(), |b| {
            b.label().as_deref() == Some("Add to draft")
        })
        .unwrap();
        let enter = |name: &str| {
            field.set_text(name);
            field.emit_by_name::<()>("activate", &[]);
            assert!(add.is_sensitive(), "search: {name}");
            add.emit_clicked();
        };
        let meter = || {
            // Both surfaces subscribe to the same idle redraw after a save.
            let context = glib::MainContext::default();
            for _ in 0..50 {
                if !context.pending() {
                    break;
                }
                context.iteration(false);
            }
            find::<gtk::Label>(panel.upcast_ref(), |w| {
                w.widget_name() == "draft-gem-capacity"
            })
            .unwrap()
            .label()
        };
        assert_eq!(meter(), "Skill gem slots: 0 / 9 used");
        for name in [
            "Spark",
            "Entangle",
            "Fireball",
            "Frostbolt",
            "Arc",
            "Flameblast",
            "Comet",
            "Incinerate",
            "Frost Wall",
        ] {
            enter(name);
        }
        assert_eq!(meter(), "Skill gem slots: 9 / 9 used");
        assert_eq!(
            ctrl.snapshot().loadout.groups()[0].gem(),
            "Metadata/Items/Gems/SkillGemSpark"
        );
        enter("Spark");
        enter("Orb of Storms");
        assert_eq!(ctrl.snapshot().loadout.groups().len(), 9);
        let ring = builds::drafts::skill_slots::UNSET_RING;
        ctrl.edit(|w, r| w.equip_base(Slot::RingLeft, Some(ring), r))
            .unwrap();
        win.set_child(gtk::Widget::NONE);
        win.set_child(Some(&panel));
        assert_eq!(meter(), "Skill gem slots: 9 / 10 used");
        enter("Orb of Storms");
        assert_eq!(meter(), "Skill gem slots: 10 / 10 used");
        ctrl.edit(|w, r| w.equip_base(Slot::RingLeft, None, r))
            .unwrap();
        let (_, read) = db.load_workspace(build.id, &path).unwrap().unwrap();
        assert_eq!(read.loadout.groups().len(), 10);
        assert_eq!(
            read.skill_slots(&Catalog::new(&path)).rows[9],
            builds::drafts::skill_slots::SlotState::Overflow
        );
        win.close();
    }

    fn stat_value(root: &gtk::Widget, key: &str) -> String {
        let row =
            find::<gtk::Box>(root, |w| w.widget_name() == format!("overview-stat-{key}")).unwrap();
        find::<gtk::Label>(row.upcast_ref(), |l| l.has_css_class("overview-stat-value"))
            .unwrap()
            .label()
            .to_string()
    }
    #[test]
    #[ignore = "requires an isolated native GTK display"]
    fn native_workspace_and_explicit_saved_calculation_share_values() {
        use app_core::{
            saved_calculation::calculate_build,
            stat_explanation::{Stat, Unavailable, Value, explain_stat},
        };
        use calc::skill_system::ActiveWeaponSet;
        gtk::init().unwrap();
        let db = Rc::new(Store::memory().unwrap());
        let build = db
            .create("Native parity", "Witch", "Infernalist", false)
            .unwrap();
        let release = catalog::default_release();
        let ctrl = Controller::open(&build, &release, db.clone(), Rc::new(|_| {})).unwrap();
        let gem = "Metadata/Items/Gem/SkillGemWindDancer";
        ctrl.edit(|w, c| {
            w.level = Some(60);
            w.equip_base(
                Slot::MainHand,
                Some("Metadata/Items/Weapons/OneHandWeapons/Sceptres/FourSceptre8"),
                c,
            )?;
            w.place_skill(0, gem, c)?;
            w.record_reservation(1, gem, Some(1), c)?;
            w.weapon_view = 2;
            Ok(())
        })
        .unwrap();
        let read = |key| {
            let outer = known_sheet(&build, &ctrl);
            if key == "spirit-available" {
                let row = find::<gtk::Box>(outer.upcast_ref(), |w| {
                    w.widget_name() == "overview-spirit-available"
                })
                .expect("native Spirit availability row");
                find::<gtk::Label>(row.upcast_ref(), |w| w.has_css_class("overview-stat-value"))
                    .expect("native Spirit availability value")
                    .label()
                    .to_string()
            } else {
                stat_value(outer.upcast_ref(), key)
            }
        };
        let report = calculate_build(&db, &release, build.id, ActiveWeaponSet::II).unwrap();
        assert_eq!(read("spirit-available"), "—");
        assert_eq!(
            explain_stat(&report, Stat::AvailableSpirit).value,
            Err(Unavailable::UnverifiedReservation)
        );
        ctrl.edit(|w, _| {
            w.weapon_view = 1;
            Ok(())
        })
        .unwrap();
        let report = calculate_build(&db, &release, build.id, ActiveWeaponSet::I).unwrap();
        assert_eq!(read("spirit-available"), "70");
        assert!(
            matches!(explain_stat(&report,Stat::AvailableSpirit).value,Ok((Value::Number(n),_)) if n==70.0)
        );
        assert!(
            matches!(explain_stat(&report,Stat::Strength).value,Ok((Value::Integer(n),_)) if n.to_string()==read("strength"))
        );
    }

    #[test]
    #[ignore = "requires a local GTK display"]
    fn native_fresh_overview_shows_equipment_stats_gems_and_passive_windows() {
        gtk::init().unwrap();
        let db = Rc::new(Store::memory().unwrap());
        let build = db
            .create("Overview QA", "Witch", "Infernalist", false)
            .unwrap();
        let path = catalog::default_release();
        let ctrl = Controller::open(&build, &path, db.clone(), Rc::new(|_| {})).unwrap();
        let win = gtk::Window::builder()
            .default_width(1350)
            .default_height(900)
            .build();
        crate::build_view::install_theme(&win);
        let links = std::array::from_fn(|i| gtk::Button::with_label(&format!("jump {i}")));
        let page = overview(
            &build,
            ctrl.clone(),
            links,
            Rc::new(|_| {}),
            crate::passive_view::HubAccess {
                store: ctrl.store.clone(),
                build: build.clone(),
                changed: Rc::new(|_| {}),
            },
            &OnceCell::new(),
            Rc::default(),
        );
        win.set_child(Some(&page));
        win.present();
        while gtk::glib::MainContext::default().pending() {
            gtk::glib::MainContext::default().iteration(false);
        }
        // Every acceptance window must be visible with useful empty states.
        for title in [
            "Equipment",
            "Character Stats",
            "Skill Gems",
            "Passive Tree",
            "On this page",
        ] {
            assert!(
                find::<gtk::Label>(page.upcast_ref(), |l| l.text() == title).is_some(),
                "fresh Overview must show the {title} window"
            );
        }
        assert!(
            find::<gtk::ToggleButton>(page.upcast_ref(), |b| b
                .widget_name()
                .starts_with("overview-slot-"))
            .is_some(),
            "fresh Overview must show the equipment silhouette"
        );
        assert!(
            find::<gtk::Label>(page.upcast_ref(), |l| l
                .text()
                .starts_with("0 planned items"))
            .is_some()
        );
        let sources = find::<gtk::Expander>(page.upcast_ref(), |e| {
            e.label().as_deref() == Some("Attribute and resistance sources")
        })
        .expect("fresh stats expose the same Sources section as the planned build");
        sources.set_expanded(true);
        assert!(
            find::<gtk::Label>(&sources.child().unwrap(), |l| {
                l.label().contains("Verified character subtotals")
            })
            .is_some()
        );
        sources.set_expanded(false);
        let columns = find::<crate::overview_layout::Layout>(page.upcast_ref(), |w| {
            w.widget_name() == "overview-equipment-columns"
        })
        .unwrap();
        let board = columns.first_child().unwrap();
        let right = board.next_sibling().unwrap();
        let a = board.compute_bounds(&columns).unwrap();
        let b = right.compute_bounds(&columns).unwrap();
        assert!(b.x() >= a.x() + a.width() && b.y() == a.y());
        let inventory = find::<crate::armory::InventoryBoard>(page.upcast_ref(), |_| true).unwrap();
        assert!(
            inventory.width() < 850,
            "equipment must not stretch across the screen"
        );
        let anchor = find::<gtk::Button>(page.upcast_ref(), |w| {
            w.widget_name() == "overview-jump-equipment"
        })
        .unwrap();
        let scroller = find::<gtk::ScrolledWindow>(page.upcast_ref(), |w| {
            w.widget_name() == "overview-scroll"
        })
        .unwrap();
        anchor.emit_clicked();
        assert!(scroller.vadjustment().value() > 0.);
        assert!(
            find::<gtk::Label>(page.upcast_ref(), |l| l
                .text()
                .starts_with("0 points allocated"))
            .is_some()
        );
        assert!(
            find::<gtk::Label>(page.upcast_ref(), |l| l
                .text()
                .starts_with("No points spent yet"))
            .is_some()
        );
        // The mounted header follows the actual shared skill editor state.
        assert!(
            find::<gtk::Label>(page.upcast_ref(), |l| l.has_css_class("skill-pill")
                || l.has_css_class("skill-pill-cold"))
            .is_none()
        );
        ctrl.edit(|w, repo| w.place_skill(0, "Metadata/Items/Gem/SkillGemFireball", repo))
            .unwrap();
        while gtk::glib::MainContext::default().pending() {
            gtk::glib::MainContext::default().iteration(false);
        }
        assert!(
            find::<gtk::Label>(page.upcast_ref(), |l| l.text() == "Fireball"
                && l.has_css_class("skill-pill"))
            .is_some()
        );
        // Equip exact gear and record a level: counts and stats must follow.
        ctrl.edit(|w, repo| {
            let sceptre = "Metadata/Items/Weapons/OneHandWeapons/Sceptres/FourSceptre8";
            w.loadout = w.loadout.equip(Slot::OffHand, Some(sceptre), repo)?;
            w.level = Some(60);
            Ok(())
        })
        .unwrap();
        while gtk::glib::MainContext::default().pending() {
            gtk::glib::MainContext::default().iteration(false);
        }
        assert!(
            find::<gtk::Label>(page.upcast_ref(), |l| l.text() == "Heart of Ice"
                && l.has_css_class("skill-pill-cold"))
            .is_some()
        );
        let links2 = std::array::from_fn(|i| gtk::Button::with_label(&format!("jump2 {i}")));
        let page2 = overview(
            &build,
            ctrl.clone(),
            links2,
            Rc::new(|_| {}),
            crate::passive_view::HubAccess {
                store: ctrl.store.clone(),
                build: build.clone(),
                changed: Rc::new(|_| {}),
            },
            &OnceCell::new(),
            Rc::default(),
        );
        assert!(
            find::<gtk::Label>(page2.upcast_ref(), |l| l
                .text()
                .starts_with("1 planned item "))
            .is_some()
        );
        // The Overview must expose the loadout-search regex as visible text.
        let regex = find::<gtk::Label>(page2.upcast_ref(), |l| {
            l.widget_name() == "overview-loadout-regex"
        })
        .expect("Overview equipment must expose the loadout-search regex");
        let regex_text = regex.text();
        assert!(
            !regex_text.is_empty()
                && !regex_text.starts_with("No equipped items")
                && !regex_text.starts_with("Loadout search unavailable"),
            "equipped gear must produce a visible loadout search, got {regex_text:?}"
        );
        assert_eq!(stat_value(page2.upcast_ref(), "spirit"), "100");
        assert!(
            find::<gtk::Label>(page2.upcast_ref(), |l| l
                .text()
                .starts_with("0 points allocated"))
            .is_some()
        );
        assert!(
            find::<gtk::Label>(page2.upcast_ref(), |l| l
                .text()
                .contains("tree points available at this level"))
            .is_some(),
            "level 60 must expose the campaign point budget"
        );
        // Narrow-width smoke: the stacked windows must lay out without breaking.
        let narrow = gtk::Window::builder()
            .default_width(420)
            .default_height(800)
            .build();
        crate::build_view::install_theme(&narrow);
        narrow.set_child(Some(&page2));
        narrow.present();
        while gtk::glib::MainContext::default().pending() {
            gtk::glib::MainContext::default().iteration(false);
        }
        let columns = find::<crate::overview_layout::Layout>(page2.upcast_ref(), |w| {
            w.widget_name() == "overview-equipment-columns"
        })
        .unwrap();
        let board = columns.first_child().unwrap();
        let right = board.next_sibling().unwrap();
        let a = board.compute_bounds(&columns).unwrap();
        let b = right.compute_bounds(&columns).unwrap();
        assert!(b.y() >= a.y() + a.height() && b.x() == a.x());
        narrow.close();
        win.close();
    }

    #[test]
    #[ignore = "requires a local GTK display"]
    fn native_overview_loadout_search_copies_full_set_in_one_click() {
        gtk::init().unwrap();
        let db = Rc::new(Store::memory().unwrap());
        let build = db
            .create("Loadout single-copy QA", "Witch", "Infernalist", false)
            .unwrap();
        let path = catalog::default_release();
        let ctrl = Controller::open(&build, &path, db.clone(), Rc::new(|_| {})).unwrap();
        // A full 15-slot catalog-only loadout: identical ring bases collapse,
        // but the single clipboard payload must still cover every slot.
        ctrl.edit(|w, repo| {
            for (slot, id) in [
                (
                    Slot::MainHand,
                    "Metadata/Items/Weapons/OneHandWeapons/Wands/FourWand4",
                ),
                (
                    Slot::OffHand,
                    "Metadata/Items/Weapons/OneHandWeapons/Sceptres/FourSceptre8",
                ),
                (
                    Slot::Helmet,
                    "Metadata/Items/Armours/Helmets/FourHelmetInt8Endgame",
                ),
                (
                    Slot::Body,
                    "Metadata/Items/Armours/BodyArmours/FourBodyInt8Endgame",
                ),
                (
                    Slot::Gloves,
                    "Metadata/Items/Armours/Gloves/FourGlovesInt6Endgame",
                ),
                (Slot::Boots, "unique:110"),
                (Slot::Belt, "Metadata/Items/Belts/FourBelt10"),
                (Slot::Amulet, "Metadata/Items/Amulets/FourAmulet6"),
                (Slot::RingLeft, "Metadata/Items/Rings/FourRing6"),
                (Slot::RingRight, "Metadata/Items/Rings/FourRing6"),
                (Slot::LifeFlask, "Metadata/Items/Flasks/FourFlaskLife9"),
                (Slot::ManaFlask, "Metadata/Items/Flasks/FourFlaskMana9"),
                (Slot::Charm1, "Metadata/Items/Flasks/FourCharm6"),
                (Slot::Charm2, "Metadata/Items/Flasks/FourCharm1"),
                (Slot::Charm3, "Metadata/Items/Flasks/FourCharm2"),
            ] {
                w.loadout = w.loadout.equip(slot, Some(id), repo)?;
            }
            Ok(())
        })
        .unwrap();
        let links = std::array::from_fn(|i| gtk::Button::with_label(&format!("jump {i}")));
        let page = overview(
            &build,
            ctrl.clone(),
            links,
            Rc::new(|_| {}),
            crate::passive_view::HubAccess {
                store: ctrl.store.clone(),
                build: build.clone(),
                changed: Rc::new(|_| {}),
            },
            &OnceCell::new(),
            Rc::default(),
        );
        let win = gtk::Window::builder()
            .default_width(1350)
            .default_height(900)
            .build();
        crate::build_view::install_theme(&win);
        win.set_child(Some(&page));
        win.present();
        while gtk::glib::MainContext::default().pending() {
            gtk::glib::MainContext::default().iteration(false);
        }
        let label = |name: &str| find::<gtk::Label>(page.upcast_ref(), |l| l.widget_name() == name);
        let button =
            |name: &str| find::<gtk::Button>(page.upcast_ref(), |b| b.widget_name() == name);
        let expected = label("overview-loadout-regex").unwrap().text();
        assert!(
            expected.starts_with('"') && expected.ends_with('"'),
            "{expected}"
        );
        assert!(!expected.contains('\n') && expected.encode_utf16().count() <= 250);
        assert!(button("overview-copy-loadout-part-1").is_none());
        let copy = button("overview-copy-loadout-search").unwrap();
        let before = db.export_backup(build.id).unwrap();
        copy.emit_clicked();
        let actual = gtk::glib::MainContext::default()
            .block_on(copy.clipboard().read_text_future())
            .unwrap()
            .unwrap();
        assert_eq!(actual, expected);
        for term in [
            "Siphoning Wand",
            "Clasped Sceptre",
            "Bones of Ullr",
            "Amethyst Ring",
        ] {
            assert!(actual.contains(term), "{term}: {actual}");
        }
        assert_eq!(db.export_backup(build.id).unwrap(), before);
        win.close();
    }
}
