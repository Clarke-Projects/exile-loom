use crate::{content, heading, label, scrolled, vertical, workspace_view::Controller};
use gtk::prelude::*;
use gtk4 as gtk;
use passives::{
    jewels::{
        AGAINST_DARKNESS_ID, CONTROLLED, DisconnectedSelection, Effect, FROM_NOTHING, Jewel,
        JewelContext, Jewels, ORDINARY_BASES, Rarity, Roll, radius_affix_roll_is_percent,
        radius_affix_title,
    },
    radius_jewels::{FAMILIES, Kind},
    weapon_sets::{Scope, Set},
};
use std::{
    cell::{Cell, RefCell},
    rc::Rc,
};
mod radius_preview;

type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;
fn name(e: Effect) -> &'static str {
    match e {
        Effect::PresenceArea => "Presence area",
        Effect::FreezeBuildup => "Freeze buildup",
        Effect::MaximumEnergyShield => "Maximum Energy Shield",
        Effect::PlayerCastSpeed => "Player cast speed",
        Effect::MinionDamage => "Minion damage",
        Effect::MinionAttackSpeed => "Minion attack speed",
        Effect::MinionCastSpeed => "Minion cast speed",
        Effect::SurpassingImpale => "Surpassing chance to extract an additional Impale",
    }
}
pub fn page(ctrl: Controller, class: &str) -> gtk::ScrolledWindow {
    let b = content();
    b.append(&heading("Passive-tree jewels"));
    b.append(&label("Use an allocated shared jewel socket. Record exact ordinary, Time-Lost and Against the Darkness rolls; From Nothing and Controlled Metamorphosis require a recorded variant. The preview is read-only and does not equip a jewel. Modifier identities and roll bounds are checked; unmodeled calculation effects are reported separately."));
    let start = gtk::Button::with_label("Open jewel editor");
    start.set_widget_name("tree-jewel-editor-open");
    let status = label("Enable a scoped route and allocate a shared jewel socket first.");
    status.add_css_class("planner-note");
    b.append(&start);
    b.append(&status);
    let editor_host = vertical(6);
    b.append(&editor_host);
    b.append(&radius_preview::page(ctrl.clone(), class));
    let (class, down) = (class.to_owned(), editor_host.downgrade());
    start.connect_clicked(move |_| {
        let Some(host) = down.upgrade() else { return };
        if ctrl.snapshot().weapon_scope.is_none() {
            status.set_text("Enable a scoped route first.");
            return;
        }
        match JewelContext::open(ctrl.release(), &class) {
            Ok(ctx) => {
                while let Some(w) = host.first_child() {
                    host.remove(&w);
                }
                host.append(&editor(ctrl.clone(), Rc::new(ctx), status.clone()));
            }
            Err(e) => status.set_text(&e.to_string()),
        }
    });
    scrolled(&b)
}
fn editor(ctrl: Controller, ctx: Rc<JewelContext>, status: gtk::Label) -> gtk::Box {
    let b = vertical(7);
    let picker = gtk::DropDown::from_strings(&[]);
    picker.set_hexpand(true);
    picker.update_property(&[gtk::accessible::Property::Label("Allocated shared socket")]);
    let types = Rc::new(
        ORDINARY_BASES
            .iter()
            .map(|&(id, name, _)| (id, name))
            .chain(
                FAMILIES
                    .iter()
                    .filter(|f| {
                        matches!(
                            f.kind,
                            Kind::TimeLost
                                | Kind::AgainstDarkness
                                | Kind::FromNothing
                                | Kind::ControlledMetamorphosis
                        )
                    })
                    .map(|f| (f.id, f.name)),
            )
            .collect::<Vec<_>>(),
    );
    let base_picker =
        gtk::DropDown::from_strings(&types.iter().map(|(_, name)| *name).collect::<Vec<_>>());
    base_picker.set_widget_name("tree-jewel-base");
    base_picker.update_property(&[gtk::accessible::Property::Label("Jewel base")]);
    let rarity = gtk::DropDown::from_strings(&["Magic", "Rare", "Unique"]);
    rarity.set_widget_name("tree-jewel-rarity");
    let row = gtk::Box::new(gtk::Orientation::Horizontal, 7);
    row.append(&label("Socket"));
    row.append(&picker);
    row.append(&label("Jewel base"));
    row.append(&base_picker);
    row.append(&label("Jewel rarity"));
    row.append(&rarity);
    b.append(&row);
    let keys = Rc::new(match ctx.keystone_choices() {
        Ok(v) => v,
        Err(e) => {
            status.set_text(&e.to_string());
            Vec::new()
        }
    });
    let selector = gtk::DropDown::from_strings(&["Select variant…"]);
    selector.set_widget_name("tree-jewel-variant");
    let penalty = gtk::SpinButton::with_range(-20., -5., 1.);
    penalty.set_widget_name("tree-jewel-resistance-penalty");
    penalty.set_numeric(true);
    let recorded = gtk::CheckButton::with_label("Record exact elemental resistance roll");
    recorded.set_widget_name("tree-jewel-resistance-recorded");
    let variant_row = gtk::Box::new(gtk::Orientation::Horizontal, 7);
    variant_row.append(&label("Exact variant"));
    variant_row.append(&selector);
    variant_row.append(&recorded);
    variant_row.append(&penalty);
    variant_row.set_visible(false);
    b.append(&variant_row);
    let search = gtk::SearchEntry::new();
    search.set_placeholder_text(Some("Find a modifier by name or stat ID"));
    search.set_widget_name("tree-jewel-affix-search");
    b.append(&search);
    let rows = vertical(5);
    b.append(&rows);
    let result = vertical(4);
    let total = gtk::Expander::new(Some("Exact effects from allocated jewels"));
    total.set_child(Some(&result));
    b.append(&total);
    let button = gtk::Box::new(gtk::Orientation::Horizontal, 7);
    let apply = gtk::Button::with_label("Save jewel in selected socket");
    apply.set_widget_name("tree-jewel-save");
    let remove = gtk::Button::with_label("Remove jewel from selected socket");
    remove.set_widget_name("tree-jewel-remove");
    button.append(&apply);
    button.append(&remove);
    b.append(&button);
    let available = Rc::new(RefCell::new(Vec::<String>::new()));
    let fields = Rc::new(RefCell::new(Vec::<(
        &'static str,
        gtk::CheckButton,
        gtk::SpinButton,
    )>::new()));
    let filter: Rc<dyn Fn()> = {
        let fields = fields.clone();
        let search = search.downgrade();
        Rc::new(move || {
            let Some(search) = search.upgrade() else {
                return;
            };
            let query = search.text().to_lowercase();
            for (id, check, _) in fields.borrow().iter() {
                let text = check.label().unwrap_or_default().to_lowercase();
                if let Some(row) = check.parent() {
                    row.set_visible(
                        check.is_active()
                            || text.contains(&query)
                            || id.to_lowercase().contains(&query),
                    );
                }
            }
        })
    };
    {
        let filter = filter.clone();
        search.connect_search_changed(move |_| filter());
    }
    let guard = Rc::new(Cell::new(false));
    let refresh: Rc<dyn Fn(bool)> = {
        let (p, r, bp, types, total, s, apply, remove, st, c, ctx, ids, forms, busy) = (
            picker.downgrade(),
            rarity.downgrade(),
            base_picker.downgrade(),
            types.clone(),
            result.downgrade(),
            rows.downgrade(),
            apply.downgrade(),
            remove.downgrade(),
            status.downgrade(),
            ctrl.clone(),
            ctx.clone(),
            available.clone(),
            fields.clone(),
            guard.clone(),
        );
        let (selector, penalty, recorded, variant_row, keys) = (
            selector.downgrade(),
            penalty.downgrade(),
            recorded.downgrade(),
            variant_row.downgrade(),
            keys.clone(),
        );
        let filter = filter.clone();
        Rc::new(move |reset_base| {
            let (Some(selector), Some(penalty), Some(recorded), Some(variant_row)) = (
                selector.upgrade(),
                penalty.upgrade(),
                recorded.upgrade(),
                variant_row.upgrade(),
            ) else {
                return;
            };
            let (Some(p), Some(r), Some(bp), Some(t), Some(s), Some(apply), Some(remove), Some(st)) = (
                p.upgrade(),
                r.upgrade(),
                bp.upgrade(),
                total.upgrade(),
                s.upgrade(),
                apply.upgrade(),
                remove.upgrade(),
                st.upgrade(),
            ) else {
                return;
            };
            let result = (|| -> Result<()> {
                let base = c.snapshot();
                let route = ctx.routes_for(
                    base.weapon_scope.as_ref().ok_or("No saved scoped route.")?,
                    base.jewels.as_ref(),
                )?;
                let jewels = base
                    .jewels
                    .as_ref()
                    .map(|j| Jewels::from_json(j, &ctx, &route))
                    .transpose()?
                    .unwrap_or_default();
                let saved = ids.borrow().get(p.selected() as usize).cloned();
                let sockets = route
                    .allocated(Scope::Shared)
                    .iter()
                    .filter(|id| ctx.is_ordinary_socket(id))
                    .cloned()
                    .collect::<Vec<_>>();
                let state = saved
                    .and_then(|id| sockets.iter().position(|x| *x == id))
                    .unwrap_or(0);
                if sockets != *ids.borrow() {
                    busy.set(true);
                    p.set_model(Some(&gtk::StringList::new(
                        &sockets.iter().map(String::as_str).collect::<Vec<_>>(),
                    )));
                    p.set_selected(if sockets.is_empty() {
                        gtk::INVALID_LIST_POSITION
                    } else {
                        state as u32
                    });
                    busy.set(false);
                    ids.replace(sockets);
                }
                let location = ids.borrow().get(p.selected() as usize).cloned();
                let live = location.as_deref().and_then(|id| jewels.socketed().get(id));
                apply.set_sensitive(location.is_some());
                remove.set_sensitive(live.is_some());
                if reset_base {
                    let pick = live
                        .and_then(|j| types.iter().position(|(id, _)| *id == j.id()))
                        .unwrap_or(0);
                    busy.set(true);
                    bp.set_selected(pick as u32);
                    r.set_selected(u32::from(live.is_some_and(|j| j.rarity() == Rarity::Rare)));
                    busy.set(false);
                }
                let &(chosen_base, _) = types
                    .get(bp.selected() as usize)
                    .ok_or("Select a jewel base.")?;
                if matches!(chosen_base, AGAINST_DARKNESS_ID | FROM_NOTHING | CONTROLLED) {
                    r.set_selected(2);
                    r.set_sensitive(false);
                } else {
                    if r.selected() > 1 {
                        r.set_selected(0);
                    }
                    r.set_sensitive(true);
                }
                let live = live.filter(|j| j.id() == chosen_base);
                let is_disconnected = matches!(chosen_base, FROM_NOTHING | CONTROLLED);
                variant_row.set_visible(is_disconnected);
                recorded.set_visible(chosen_base == CONTROLLED);
                penalty.set_visible(chosen_base == CONTROLLED);
                if is_disconnected {
                    let mut options = vec!["Select variant…".to_owned()];
                    if chosen_base == FROM_NOTHING {
                        options.extend(keys.iter().map(|(id, name)| format!("{name} · #{id}")));
                    } else {
                        options.extend(
                            passives::radius_jewels::RINGS
                                .iter()
                                .map(|r| format!("{} Ring", r.name())),
                        );
                    }
                    selector.set_model(Some(&gtk::StringList::new(
                        &options.iter().map(String::as_str).collect::<Vec<_>>(),
                    )));
                    selector.set_selected(0);
                    recorded.set_active(false);
                    if let Some(chosen) = live.and_then(Jewel::selection) {
                        match chosen {
                            DisconnectedSelection::Keystone(id) => selector.set_selected(
                                keys.iter()
                                    .position(|(key, _)| key == id)
                                    .map_or(0, |i| i as u32 + 1),
                            ),
                            DisconnectedSelection::Ring {
                                index,
                                elemental_resistance,
                            } => {
                                selector.set_selected(u32::from(*index));
                                penalty.set_value(f64::from(*elemental_resistance));
                                recorded.set_active(true);
                            }
                        }
                    }
                }
                while let Some(w) = s.first_child() {
                    s.remove(&w);
                }
                while let Some(w) = t.first_child() {
                    t.remove(&w);
                }
                forms.borrow_mut().clear();
                if let Some(id) = location {
                    st.set_text(&format!("Selected shared socket #{id}."));
                    if let Some(j) = live.filter(|j| j.selection().is_some()) {
                        let candidates = ctx.allocation_targets(&id, j)?;
                        s.append(&label(&format!("{} directly eligible passive nodes. Allocate them using ordinary points in Weapon-set routes. They cannot start new paths.",candidates.len())));
                        let detail = gtk::Expander::new(Some("Exact eligible passive IDs"));
                        let list =
                            label(&candidates.iter().cloned().collect::<Vec<_>>().join(", "));
                        list.set_selectable(true);
                        detail.set_child(Some(&list));
                        s.append(&detail);
                    }
                    for a in ctx.affixes_for(chosen_base) {
                        let row = gtk::Box::new(gtk::Orientation::Horizontal, 6);
                        let title =
                            radius_affix_title(a.id)
                                .map(str::to_owned)
                                .unwrap_or_else(|| {
                                    a.effects
                                        .iter()
                                        .map(|&e| name(e))
                                        .collect::<Vec<_>>()
                                        .join(" and ")
                                });
                        let unit = if radius_affix_roll_is_percent(a.id).unwrap_or_else(|| {
                            a.stat_id.ends_with('%')
                                || a.effects.contains(&Effect::SurpassingImpale)
                                || matches!(
                                    a.id,
                                    "JewelMinionCriticalMultiplier" | "JewelCriticalDamage"
                                )
                        }) {
                            "%"
                        } else {
                            ""
                        };
                        let row_title = if a.id == "JewelRadiusMediumSize" {
                            format!("{title} · {:?}", a.side)
                        } else if a.min == a.max {
                            format!("{title} · {}{unit} · {:?}", a.min, a.side)
                        } else {
                            format!("{title} · {}–{}{unit} · {:?}", a.min, a.max, a.side)
                        };
                        let check = gtk::CheckButton::with_label(&row_title);
                        check.set_widget_name(&format!("tree-jewel-mod-{}", a.id));
                        let spin =
                            gtk::SpinButton::with_range(f64::from(a.min), f64::from(a.max), 1.);
                        spin.set_widget_name(&format!("tree-jewel-roll-{}", a.id));
                        spin.set_numeric(true);
                        spin.set_visible(a.min != a.max);
                        spin.update_property(&[gtk::accessible::Property::Label(&format!(
                            "{title} exact roll"
                        ))]);
                        if let Some(old) = live.and_then(|j| j.mods().iter().find(|f| f.id == a.id))
                        {
                            check.set_active(true);
                            spin.set_value(f64::from(old.roll));
                        }
                        row.append(&check);
                        row.append(&spin);
                        s.append(&row);
                        forms.borrow_mut().push((a.id, check, spin));
                    }
                } else {
                    st.set_text("No ordinary socket is allocated in the shared route.");
                }
                filter();
                let set = if base.weapon_view == 2 {
                    Set::II
                } else {
                    Set::I
                };
                let ordinary = c.ordinary()?;
                c.route_graph()?.validate(&ordinary).map_err(|e| e.note())?;
                let active = route
                    .active(set)
                    .into_iter()
                    .chain(ordinary.ascendancy.iter().map(String::as_str))
                    .map(str::to_owned)
                    .collect();
                match ctx.allocated_effects(base.jewels.as_ref(), &route, &active) {
                    Ok(effects) => {
                        if effects.lines.is_empty() && effects.scales.is_empty() {
                            t.append(&label(
                                "No verified jewel contributions for the active set.",
                            ));
                        }
                        for (node, factor) in effects.scales {
                            t.append(&label(&format!(
                                "Passive #{node} · {factor}% effective passive modifiers"
                            )));
                        }
                        for line in effects.lines {
                            let source = if line.socket == line.node {
                                format!("Socket #{} · jewel", line.socket)
                            } else {
                                format!("Socket #{} · passive #{}", line.socket, line.node)
                            };
                            t.append(&label(&format!("{source}: {}", line.description)));
                        }
                    }
                    Err(e) => t.append(&label(&format!("Jewel effects unavailable: {e}"))),
                }
                Ok(())
            })();
            if let Err(e) = result {
                st.set_text(&e.to_string());
                apply.set_sensitive(false);
                remove.set_sensitive(false);
            }
        })
    };
    {
        let (r, g) = (refresh.clone(), guard.clone());
        picker.connect_selected_notify(move |_| {
            if !g.get() {
                r(true);
            }
        });
    }
    {
        let (refresh, guard) = (refresh.clone(), guard.clone());
        base_picker.connect_selected_notify(move |_| {
            if !guard.get() {
                refresh(false);
            }
        });
    }
    for (button, clear) in [(apply, false), (remove, true)] {
        let (c, p, ids, ctx, fields, refresh, status, rarity, base, types) = (
            ctrl.clone(),
            picker.clone(),
            available.clone(),
            ctx.clone(),
            fields.clone(),
            refresh.clone(),
            status.clone(),
            rarity.clone(),
            base_picker.clone(),
            types.clone(),
        );
        let (selector, penalty, recorded, keys) = (
            selector.clone(),
            penalty.clone(),
            recorded.clone(),
            keys.clone(),
        );
        button.connect_clicked(move |_| {
            let Some(id) = ids.borrow().get(p.selected() as usize).cloned() else {
                return;
            };
            let proposal = (|| -> Result<Option<Jewel>> {
                if clear {
                    return Ok(None);
                }
                let roll = fields
                    .borrow()
                    .iter()
                    .filter(|(_, r, _)| r.is_active())
                    .map(|(id, _, v)| {
                        v.update();
                        Roll {
                            id: (*id).to_owned(),
                            roll: v.value_as_int() as i16,
                        }
                    })
                    .collect::<Vec<_>>();
                let &(base, _) = types
                    .get(base.selected() as usize)
                    .ok_or("Select a jewel base.")?;
                if base == FROM_NOTHING {
                    let i = selector
                        .selected()
                        .checked_sub(1)
                        .ok_or("Select an exact keystone.")?;
                    let (id, _) = keys.get(i as usize).ok_or("Select an exact keystone.")?;
                    return Ok(Some(Jewel::disconnected(
                        base,
                        DisconnectedSelection::Keystone(id.clone()),
                    )?));
                }
                if base == CONTROLLED {
                    let index = u8::try_from(selector.selected())
                        .ok()
                        .filter(|n| (1..=8).contains(n))
                        .ok_or("Select an exact ring.")?;
                    if !recorded.is_active() {
                        return Err("Record the exact elemental resistance roll.".into());
                    }
                    penalty.update();
                    return Ok(Some(Jewel::disconnected(
                        base,
                        DisconnectedSelection::Ring {
                            index,
                            elemental_resistance: penalty.value_as_int() as i8,
                        },
                    )?));
                }
                let r = if base == AGAINST_DARKNESS_ID {
                    Rarity::Unique
                } else if rarity.selected() == 1 {
                    Rarity::Rare
                } else {
                    Rarity::Magic
                };
                Ok(Some(Jewel::new(base, r, roll)?))
            })();
            let update = proposal.and_then(|planned| {
                c.edit(|w, _| {
                    let route = ctx.routes_for(
                        w.weapon_scope.as_ref().ok_or("No saved scoped route")?,
                        w.jewels.as_ref(),
                    )?;
                    let current = w
                        .jewels
                        .as_ref()
                        .map(|j| Jewels::from_json(j, &ctx, &route))
                        .transpose()?
                        .unwrap_or_default();
                    let next = current.equip(&id, planned, &ctx, &route)?;
                    w.jewels = (!next.socketed().is_empty()).then(|| next.to_json());
                    Ok(())
                })
            });
            match update {
                Ok(()) => {
                    refresh(true);
                    status.set_text("Jewel saved. Only its verified allocated effects are shown.");
                }
                Err(e) => status.set_text(&e.to_string()),
            }
        });
    }
    b.connect_map({
        let r = refresh.clone();
        move |_| r(true)
    });
    refresh(true);
    b
}

#[cfg(test)]
mod tests {
    use super::*;
    use builds::Store;
    use serde_json::json;

    fn find(root: &gtk::Widget, name: &str) -> Option<gtk::Widget> {
        if root.widget_name() == name {
            return Some(root.clone());
        }
        let mut child = root.first_child();
        while let Some(node) = child {
            if let Some(found) = find(&node, name) {
                return Some(found);
            }
            child = node.next_sibling();
        }
        None
    }

    #[test]
    #[ignore = "requires an isolated native GTK display"]
    fn native_disconnected_jewel_editor_requires_variant_and_protects_dependent_passives() {
        gtk::init().unwrap();
        let db = Rc::new(Store::memory().unwrap());
        let build = db
            .create("Disconnected jewel fixture", "Witch", "Infernalist", false)
            .unwrap();
        let release = catalog::default_release();
        let ctrl = Controller::open(&build, &release, db.clone(), Rc::new(|_| {})).unwrap();
        ctrl.edit(|w,_|{w.weapon_scope=Some(json!({"schema":1,"class":"Witch","sharedPool":20,"perSetCap":3,
            "shared":["44871","56216","9485","60685","1826","39037","57710","40783","15358","10320","14548","3443","55180","28544"],
            "set1":[],"set2":[]}));Ok(())}).unwrap();
        let view = page(ctrl.clone(), "Witch");
        let window = gtk::Window::builder().child(&view).build();
        window.present();
        let named = |name: &str| find(view.upcast_ref(), name).unwrap();
        let click = |name| {
            named(name)
                .downcast::<gtk::Button>()
                .unwrap()
                .emit_clicked()
        };
        click("tree-jewel-editor-open");
        let base = named("tree-jewel-base")
            .downcast::<gtk::DropDown>()
            .unwrap();
        let model = base.model().unwrap();
        let index = (0..model.n_items())
            .find(|&i| {
                model
                    .item(i)
                    .unwrap()
                    .downcast::<gtk::StringObject>()
                    .unwrap()
                    .string()
                    == "Controlled Metamorphosis"
            })
            .unwrap();
        base.set_selected(index);
        click("tree-jewel-save");
        assert!(ctrl.snapshot().jewels.is_none());
        named("tree-jewel-variant")
            .downcast::<gtk::DropDown>()
            .unwrap()
            .set_selected(4);
        named("tree-jewel-resistance-penalty")
            .downcast::<gtk::SpinButton>()
            .unwrap()
            .set_value(-15.);
        click("tree-jewel-save");
        assert!(ctrl.snapshot().jewels.is_none());
        named("tree-jewel-resistance-recorded")
            .downcast::<gtk::CheckButton>()
            .unwrap()
            .set_active(true);
        click("tree-jewel-save");
        let saved = ctrl.snapshot();
        assert_eq!(
            saved.jewels.as_ref().unwrap()["socketed"]["28544"]["variant"],
            json!({"ring":4,"elemental_resistance":-15})
        );
        let graph = ctrl.weapon_graph_for(&saved).unwrap();
        let routes = passives::weapon_sets::WeaponRoutes::from_json(
            saved.weapon_scope.as_ref().unwrap(),
            &graph,
        )
        .unwrap();
        let next = routes.assign("18913", Some(Scope::Set1), &graph).unwrap();
        ctrl.edit(|w, _| {
            w.weapon_scope = Some(next.to_json());
            Ok(())
        })
        .unwrap();
        click("tree-jewel-remove");
        assert!(ctrl.snapshot().jewels.is_some());
        let next = next.assign("18913", None, &graph).unwrap();
        ctrl.edit(|w, _| {
            w.weapon_scope = Some(next.to_json());
            Ok(())
        })
        .unwrap();
        click("tree-jewel-remove");
        assert!(ctrl.snapshot().jewels.is_none());
        let (_, saved) = db.load_workspace(build.id, &release).unwrap().unwrap();
        assert!(saved.jewels.is_none());
        window.close();
    }

    #[test]
    #[ignore = "requires an isolated native GTK display"]
    fn native_radius_affix_search_preserves_signed_roll_and_saved_identity() {
        gtk::init().unwrap();
        let db = Rc::new(Store::memory().unwrap());
        let build = db
            .create("Signed radius fixture", "Witch", "Infernalist", false)
            .unwrap();
        let release = catalog::default_release();
        let ctrl = Controller::open(&build, &release, db.clone(), Rc::new(|_| {})).unwrap();
        ctrl.edit(|w,_| {
            w.weapon_scope=Some(json!({"schema":1,"class":"Witch","sharedPool":15,"perSetCap":1,
                "shared":["44871","56216","9485","60685","1826","39037","57710","40783","15358","10320","14548","3443","55180","28544"],
                "set1":["53975"],"set2":["41905"]}));
            w.weapon_view=2;Ok(())
        }).unwrap();
        let view = page(ctrl.clone(), "Witch");
        let window = gtk::Window::builder().child(&view).build();
        window.present();
        let named = |name: &str| find(view.upcast_ref(), name).unwrap();
        let click = |name: &str| {
            named(name)
                .downcast::<gtk::Button>()
                .unwrap()
                .emit_clicked()
        };
        click("tree-jewel-editor-open");
        let base = named("tree-jewel-base")
            .downcast::<gtk::DropDown>()
            .unwrap();
        let model = base.model().unwrap();
        let index = (0..model.n_items())
            .find(|&i| {
                model
                    .item(i)
                    .unwrap()
                    .downcast::<gtk::StringObject>()
                    .unwrap()
                    .string()
                    == "Time-Lost Diamond"
            })
            .unwrap();
        base.set_selected(index);
        let search = named("tree-jewel-affix-search")
            .downcast::<gtk::SearchEntry>()
            .unwrap();
        search.set_text("slowing potency");
        search.emit_by_name::<()>("search-changed", &[]);
        let check = named("tree-jewel-mod-JewelRadiusSlowEffectOnSelf")
            .downcast::<gtk::CheckButton>()
            .unwrap();
        assert!(check.parent().unwrap().is_visible());
        assert!(
            !named("tree-jewel-mod-JewelRadiusMinionDamage")
                .parent()
                .unwrap()
                .is_visible()
        );
        check.set_active(true);
        let spin = named("tree-jewel-roll-JewelRadiusSlowEffectOnSelf")
            .downcast::<gtk::SpinButton>()
            .unwrap();
        assert_eq!(
            (spin.adjustment().lower(), spin.adjustment().upper()),
            (-5., -2.)
        );
        spin.set_value(-4.);
        search.set_text("minion");
        search.emit_by_name::<()>("search-changed", &[]);
        assert!(check.parent().unwrap().is_visible());
        assert_eq!(spin.value_as_int(), -4);
        click("tree-jewel-save");
        let (_, saved) = db.load_workspace(build.id, &release).unwrap().unwrap();
        let j = saved.jewels.unwrap();
        assert_eq!(
            j["socketed"]["28544"]["mods"],
            json!([{"id":"JewelRadiusSlowEffectOnSelf","roll":-4}])
        );
        window.close();
    }

    #[test]
    #[ignore = "requires an isolated native GTK display"]
    fn native_tree_jewel_editor_saves_exact_unique_rolls_and_removes_them() {
        gtk::init().unwrap();
        let db = Rc::new(Store::memory().unwrap());
        let build = db
            .create("Radius editor fixture", "Witch", "Infernalist", false)
            .unwrap();
        let release = catalog::default_release();
        let ctrl = Controller::open(&build, &release, db.clone(), Rc::new(|_| {})).unwrap();
        ctrl.edit(|w, _| {
            w.weapon_scope = Some(json!({
                "schema":1,"class":"Witch","sharedPool":15,"perSetCap":1,
                "shared":["44871","56216","9485","60685","1826","39037","57710","40783","15358","10320","14548","3443","55180","28544"],
                "set1":["53975"],"set2":["41905"],
            }));
            w.weapon_view = 2;
            Ok(())
        }).unwrap();
        let view = page(ctrl.clone(), "Witch");
        let window = gtk::Window::builder().child(&view).build();
        window.present();
        let find_named = |name: &str| find(view.upcast_ref(), name).unwrap();
        let click = |name| {
            find_named(name)
                .downcast::<gtk::Button>()
                .unwrap()
                .emit_clicked()
        };
        click("tree-jewel-editor-open");
        let base = find_named("tree-jewel-base")
            .downcast::<gtk::DropDown>()
            .unwrap();
        let model = base.model().unwrap();
        let index = (0..model.n_items())
            .find(|&i| {
                model
                    .item(i)
                    .unwrap()
                    .downcast::<gtk::StringObject>()
                    .unwrap()
                    .string()
                    == "Against the Darkness"
            })
            .unwrap();
        base.set_selected(index);
        let rarity = find_named("tree-jewel-rarity")
            .downcast::<gtk::DropDown>()
            .unwrap();
        assert_eq!(rarity.selected(), 2);
        assert!(!rarity.is_sensitive());
        let toggle = |id| {
            find_named(&format!("tree-jewel-mod-{id}"))
                .downcast::<gtk::CheckButton>()
                .unwrap()
                .set_active(true);
        };
        toggle("UniqueJewelRadiusIncreasedLife");
        click("tree-jewel-save");
        assert!(ctrl.snapshot().jewels.is_none()); // one roll must not silently equip
        toggle("UniqueJewelRadiusSpirit");
        find_named("tree-jewel-roll-UniqueJewelRadiusSpirit")
            .downcast::<gtk::SpinButton>()
            .unwrap()
            .set_value(8.);
        click("tree-jewel-save");
        let saved = db.load_workspace(build.id, &release).unwrap().unwrap().1;
        assert_eq!(
            saved.jewels.unwrap()["socketed"]["28544"],
            json!({
                "id":AGAINST_DARKNESS_ID,"rarity":"Unique","mods":[
                    {"id":"UniqueJewelRadiusIncreasedLife","roll":8},
                    {"id":"UniqueJewelRadiusSpirit","roll":8}
                ]
            })
        );
        click("tree-jewel-remove");
        let saved = db.load_workspace(build.id, &release).unwrap().unwrap().1;
        assert!(saved.jewels.is_none());
        assert_eq!(saved.weapon_view, 2);
        let emerald = (0..model.n_items())
            .find(|&i| {
                model
                    .item(i)
                    .unwrap()
                    .downcast::<gtk::StringObject>()
                    .unwrap()
                    .string()
                    == "Emerald"
            })
            .unwrap();
        base.set_selected(emerald);
        assert!(rarity.is_sensitive());
        toggle("JewelImpaleSurpassingExtract");
        find_named("tree-jewel-roll-JewelImpaleSurpassingExtract")
            .downcast::<gtk::SpinButton>()
            .unwrap()
            .set_value(10.);
        click("tree-jewel-save");
        let saved = ctrl.snapshot();
        assert_eq!(
            saved.jewels.as_ref().unwrap()["socketed"]["28544"]["mods"][0]["roll"],
            10
        );
        let report =
            app_core::condition_report::workspace(&saved, &release, "Witch", "Infernalist", None)
                .unwrap();
        use calc::conditions::{Condition, Metric};
        assert_eq!(
            report
                .global
                .player
                .modifier(Condition::Impale, Metric::ImpaleSurpassingExtractionChance)
                .unwrap()
                .added,
            10.
        );
        click("tree-jewel-remove");
        assert!(ctrl.snapshot().jewels.is_none());
        window.close();
    }
}
