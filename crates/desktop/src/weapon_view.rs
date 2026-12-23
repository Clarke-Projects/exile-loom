use crate::{content, heading, label, scrolled, vertical, workspace_view::Controller};
use gtk::prelude::*;
use gtk4 as gtk;
use passives::weapon_sets::{Budget, Scope, Set, WeaponRoutes};
use serde_json::{Value, json};
use std::{cell::RefCell, rc::Rc};

fn label_scope(scope: Scope) -> &'static str {
    match scope {
        Scope::Shared => "Shared",
        Scope::Set1 => "Set I",
        Scope::Set2 => "Set II",
    }
}
fn view(n: u8) -> Set {
    if n == 2 { Set::II } else { Set::I }
}
pub fn projection(model: &Value, r: &WeaponRoutes, set: Set) -> Value {
    let mut m = model.clone();
    m["tree"] = Value::Array(
        r.active(set)
            .into_iter()
            .map(|id| json!({"id":id}))
            .collect(),
    );
    m["name"] = json!(format!(
        "{} · {} active route",
        m["name"].as_str().unwrap_or("Native draft"),
        label_scope(set.scope())
    ));
    m
}
pub fn page(ctrl: Controller) -> gtk::ScrolledWindow {
    let b = content();
    b.append(&heading("Weapon-set routes"));
    b.append(&label("Shared nodes require a physical connection or an equipped jewel granting direct eligibility. Disconnected nodes cannot create new paths. Each set uses only its own nodes and the shared route; its cap is part of the point pool."));
    let (data, ordinary) = match (ctrl.tree_data(), ctrl.ordinary()) {
        (Ok(data), Ok(state)) => (data, state),
        _ => {
            b.append(&label(
                "The verified graph or previous draft did not open. Nothing was changed.",
            ));
            return scrolled(&b);
        }
    };
    let graph = match ctrl.weapon_graph() {
        Ok(graph) => graph,
        Err(e) => {
            b.append(&label(&e.to_string()));
            return scrolled(&b);
        }
    };
    let attr_graph = match ctrl.route_graph() {
        Ok(v) => v,
        Err(e) => {
            b.append(&label(&e.to_string()));
            return scrolled(&b);
        }
    };
    let state = ctrl.snapshot();
    let current = match state
        .weapon_scope
        .as_ref()
        .map(|v| WeaponRoutes::from_json(v, &graph))
        .transpose()
    {
        Ok(v) => v,
        Err(e) => {
            b.append(&label(&e.to_string()));
            return scrolled(&b);
        }
    };
    let suggested = ctrl.campaign_points();
    let n = ordinary.budget.unwrap_or(0);
    let status = label("");
    status.add_css_class("planner-note");
    b.append(&status);
    if let Some((pool, cap)) = suggested {
        b.append(&label(&format!("From recorded level and campaign: {pool} shared points · {cap} per-set cap. The planner won't assume or grant those automatically.")));
    }
    let pool = gtk::SpinButton::with_range(0., f64::from(passives::MAX_BUDGET), 1.);
    let cap = gtk::SpinButton::with_range(0., f64::from(passives::MAX_BUDGET), 1.);
    pool.set_numeric(true);
    cap.set_numeric(true);
    pool.set_value(f64::from(
        current.as_ref().map_or(n, |x| x.budget().shared_pool),
    ));
    cap.set_value(f64::from(
        current.as_ref().map_or(0, |x| x.budget().per_set_cap),
    ));
    pool.update_property(&[gtk::accessible::Property::Label("Shared passive pool")]);
    cap.update_property(&[gtk::accessible::Property::Label("Per weapon-set point cap")]);
    let budget = gtk::Box::new(gtk::Orientation::Horizontal, 7);
    let save_budget = gtk::Button::with_label(if current.is_some() {
        "Save route budget"
    } else {
        "Enable scoped layout"
    });
    budget.append(&label("Shared pool"));
    budget.append(&pool);
    budget.append(&label("Per-set cap"));
    budget.append(&cap);
    budget.append(&save_budget);
    b.append(&budget);
    let summary = label("");
    summary.add_css_class("plan-ice");
    b.append(&summary);
    let filter = gtk::SearchEntry::builder()
        .placeholder_text("Find node by name or exact game ID")
        .hexpand(true)
        .build();
    filter.set_widget_name("weapon-node-search");
    let candidate = gtk::DropDown::from_strings(&[]);
    candidate.set_hexpand(true);
    candidate.update_property(&[gtk::accessible::Property::Label(
        "Node to allocate or refund",
    )]);
    let scope = gtk::DropDown::from_strings(&Scope::ALL.map(label_scope));
    scope.update_property(&[gtk::accessible::Property::Label("Allocation scope")]);
    scope.set_selected(0);
    let assign = gtk::Button::with_label("Allocate or move selected node");
    let clear = gtk::Button::with_label("Refund selected node");
    let edit = gtk::Box::new(gtk::Orientation::Horizontal, 7);
    edit.append(&scope);
    edit.append(&assign);
    edit.append(&clear);
    b.append(&filter);
    b.append(&candidate);
    b.append(&edit);
    let attr =
        gtk::DropDown::from_strings(&["Not chosen", "Strength", "Dexterity", "Intelligence"]);
    attr.set_widget_name("weapon-attribute-select");
    attr.update_property(&[gtk::accessible::Property::Label(
        "Attribute for selected node",
    )]);
    let save_attr = gtk::Button::with_label("Save attribute choice");
    let attr_row = gtk::Box::new(gtk::Orientation::Horizontal, 7);
    attr_row.append(&label("Selected attribute node"));
    attr_row.append(&attr);
    attr_row.append(&save_attr);
    attr_row.set_visible(false);
    b.append(&attr_row);
    let mode = gtk::DropDown::from_strings(&["Set I active", "Set II active"]);
    mode.update_property(&[gtk::accessible::Property::Label(
        "Active scoped route to show",
    )]);
    let set_default = state.weapon_view.clamp(1, 2);
    mode.set_selected(u32::from(set_default - 1));
    let display = gtk::Box::new(gtk::Orientation::Horizontal, 6);
    display.append(&label("Route shown on the passive graph"));
    display.append(&mode);
    b.append(&display);
    let detail = vertical(6);
    b.append(&detail);
    let list = Rc::new(RefCell::new(Vec::<String>::new()));
    let refresh: Rc<dyn Fn()> = {
        let (c, q, p, a, z, m, h, out, ids) = (
            ctrl.clone(),
            filter.downgrade(),
            candidate.downgrade(),
            assign.downgrade(),
            clear.downgrade(),
            mode.downgrade(),
            summary.downgrade(),
            detail.downgrade(),
            list.clone(),
        );
        Rc::new(move || {
            let (Some(q), Some(p), Some(a), Some(z), Some(m), Some(h), Some(out)) = (
                q.upgrade(),
                p.upgrade(),
                a.upgrade(),
                z.upgrade(),
                m.upgrade(),
                h.upgrade(),
                out.upgrade(),
            ) else {
                return;
            };
            let state = c.snapshot();
            let g = match c.weapon_graph_for(&state) {
                Ok(g) => g,
                Err(e) => {
                    h.set_text(&e.to_string());
                    return;
                }
            };
            let current = state
                .weapon_scope
                .as_ref()
                .and_then(|v| WeaponRoutes::from_json(v, &g).ok());
            let active = current.is_some();
            for w in [
                q.upcast_ref::<gtk::Widget>(),
                p.upcast_ref(),
                a.upcast_ref(),
                z.upcast_ref(),
                m.upcast_ref(),
            ] {
                w.set_sensitive(active);
            }
            while let Some(w) = out.first_child() {
                out.remove(&w);
            }
            if let Some(v) = current.as_ref() {
                let k = v.budget();
                let shared = v.allocated(Scope::Shared).len();
                let one = v.allocated(Scope::Set1).len();
                let two = v.allocated(Scope::Set2).len();
                h.set_text(&format!("{shared} shared · Set I {} / {} total ({one} / {} scoped) · Set II {} / {} total ({two} / {} scoped).",
                    shared+one,k.shared_pool,k.per_set_cap,shared+two,k.shared_pool,k.per_set_cap));
            } else {
                h.set_text("Not enabled. Your ordinary route remains the active tree; enabling keeps all its allocated IDs as shared.");
            }
            let direct = current
                .as_ref()
                .and_then(|r| r.direct_jewel_targets(&g).ok())
                .unwrap_or_default();
            let prior = ids.borrow().get(p.selected() as usize).cloned();
            let term = q.text().trim().to_lowercase();
            let rows = data
                .nodes
                .iter()
                .filter(|n| {
                    g.allows(&n.id, Scope::Shared)
                        && (if term.is_empty() {
                            current.as_ref().is_some_and(|r| {
                                Scope::ALL.iter().any(|s| r.allocated(*s).contains(&n.id))
                                    || direct.contains(&n.id)
                            })
                        } else {
                            n.id == term || n.name.to_lowercase().contains(&term)
                        })
                })
                .take(160)
                .map(|n| {
                    let scope = current.as_ref().and_then(|r| {
                        Scope::ALL
                            .into_iter()
                            .find(|k| r.allocated(*k).contains(&n.id))
                    });
                    (
                        n.id.clone(),
                        format!(
                            "#{} · {} · {}{}",
                            n.id,
                            n.name,
                            scope.map_or("unallocated", label_scope),
                            if direct.contains(&n.id) {
                                " · jewel eligible"
                            } else {
                                ""
                            }
                        ),
                    )
                })
                .collect::<Vec<_>>();
            let names = rows.iter().map(|r| r.1.as_str()).collect::<Vec<_>>();
            ids.replace(rows.iter().map(|r| r.0.clone()).collect::<Vec<_>>());
            p.set_model(Some(&gtk::StringList::new(&names)));
            let selection = prior
                .and_then(|id| ids.borrow().iter().position(|k| k == &id))
                .unwrap_or(0);
            p.set_selected(if rows.is_empty() {
                gtk::INVALID_LIST_POSITION
            } else {
                selection as u32
            });
            if let Some(scope) = state.weapon_scope.as_ref()
                && let Ok(route) = WeaponRoutes::from_json(scope, &g)
            {
                let how = view(state.weapon_view);
                let mut listing = route.active(how).into_iter().collect::<Vec<_>>();
                listing.sort_unstable();
                let muted = label(&format!(
                    "{} active IDs: {}",
                    label_scope(how.scope()),
                    listing.join(", ")
                ));
                muted.set_selectable(true);
                out.append(&muted);
            }
        })
    };
    let refresh_attribute: Rc<dyn Fn()> = {
        let (c, form, repo, ids, picker, attr) = (
            ctrl.clone(),
            attr_row.downgrade(),
            attr_graph.clone(),
            list.clone(),
            candidate.downgrade(),
            attr.downgrade(),
        );
        Rc::new(move || {
            let (Some(form), Some(picker), Some(attr)) =
                (form.upgrade(), picker.upgrade(), attr.upgrade())
            else {
                return;
            };
            let w = c.snapshot();
            let Ok(graph) = c.weapon_graph_for(&w) else {
                form.set_visible(false);
                return;
            };
            let id = ids.borrow().get(picker.selected() as usize).cloned();
            let Some(id) = id.filter(|id| repo.attribute_point_value(id).is_some()) else {
                form.set_visible(false);
                return;
            };
            let Some(routes) = w
                .weapon_scope
                .as_ref()
                .and_then(|v| WeaponRoutes::from_json(v, &graph).ok())
            else {
                form.set_visible(false);
                return;
            };
            if !Scope::ALL
                .iter()
                .any(|s| routes.allocated(*s).contains(&id))
            {
                form.set_visible(false);
                return;
            }
            let legacy = c.ordinary().ok().map(|r| r.attributes);
            let current = w
                .scope_attributes
                .as_ref()
                .or(legacy.as_ref())
                .and_then(|map| map.get(&id));
            attr.set_selected(
                current
                    .and_then(|a| passives::Attribute::ALL.iter().position(|k| k == a))
                    .map_or(0, |i| i as u32 + 1),
            );
            form.set_visible(true);
        })
    };
    {
        let refresh = refresh_attribute.clone();
        candidate.connect_selected_notify(move |_| refresh());
    }
    {
        let (c, repo, ids, picker, attr, status, redraw) = (
            ctrl.clone(),
            attr_graph.clone(),
            list.clone(),
            candidate.clone(),
            attr.clone(),
            status.clone(),
            refresh_attribute.clone(),
        );
        save_attr.connect_clicked(move |_| {
            let Some(id) = ids.borrow().get(picker.selected() as usize).cloned() else {
                return;
            };
            let pick = attr.selected();
            if pick > 3 {
                return;
            }
            let legacy = c.ordinary().ok().map(|r| r.attributes).unwrap_or_default();
            let result = c.edit(|w, _| {
                let v = w
                    .weapon_scope
                    .as_ref()
                    .ok_or("Enable a scoped layout before assigning attributes.")?;
                let r = WeaponRoutes::from_json(v, c.weapon_graph_for(w)?.as_ref())?;
                if repo.attribute_point_value(&id).is_none()
                    || !Scope::ALL.iter().any(|s| r.allocated(*s).contains(&id))
                {
                    return Err("Select an allocated attribute node.".into());
                }
                let mut next = w.scope_attributes.clone().unwrap_or(legacy);
                next.retain(|k, _| Scope::ALL.iter().any(|s| r.allocated(*s).contains(k)));
                if pick == 0 {
                    next.remove(&id);
                } else {
                    next.insert(id, passives::Attribute::ALL[(pick - 1) as usize]);
                }
                w.scope_attributes = Some(next);
                Ok(())
            });
            match result {
                Ok(()) => {
                    status.set_text("Saved this scoped route’s attribute choice.");
                    redraw();
                }
                Err(e) => status.set_text(&e.to_string()),
            }
        });
    }
    let commit: Rc<dyn Fn(WeaponRoutes, Option<u8>)> = {
        let (c, s, refresh, refresh_attribute) = (
            ctrl.clone(),
            status.clone(),
            refresh.clone(),
            refresh_attribute.clone(),
        );
        Rc::new(move |r, n| {
            let applied = c.edit(|w, _| {
                let set = n.unwrap_or_else(|| w.weapon_view.max(1));
                if let Some(attrs) = w.scope_attributes.as_mut() {
                    attrs.retain(|id, _| Scope::ALL.iter().any(|s| r.allocated(*s).contains(id)));
                }
                w.weapon_scope = Some(r.to_json());
                w.weapon_view = set;
                Ok(())
            });
            match applied {
                Ok(()) => {
                    s.set_text("Saved this build’s scoped route.");
                    refresh();
                    refresh_attribute();
                }
                Err(e) => s.set_text(&e.to_string()),
            }
        })
    };
    {
        let (ctrl, c, status) = (ctrl.clone(), commit.clone(), status.clone());
        let ordinary = ordinary.clone();
        save_budget.connect_clicked(move |button|{
            pool.update();cap.update();
            let values=Budget{shared_pool:pool.value_as_int() as u16,per_set_cap:cap.value_as_int() as u16};
            let w=ctrl.snapshot();
            let graph=match ctrl.weapon_graph_for(&w) { Ok(g)=>g,Err(e)=>{status.set_text(&e.to_string());return;} };
            let v=if let Some(current)=w.weapon_scope.as_ref(){
                WeaponRoutes::from_json(current,&graph).and_then(|r|r.set_budget(values,&graph))
            }else{
                WeaponRoutes::from_json(&json!({"schema":1,"class":graph.class(),
                    "sharedPool":values.shared_pool,"perSetCap":values.per_set_cap,"shared":ordinary.allocated,"set1":[],"set2":[]}),&graph)
            };
            match v {
                Ok(v)=>{c(v,None);if ctrl.snapshot().weapon_scope.is_some(){button.set_label("Save route budget");}},
                Err(e)=>status.set_text(&e.to_string()),
            }
        });
    }
    {
        let r = refresh.clone();
        filter.connect_search_changed(move |_| r());
    }
    for (button, refund) in [(assign, false), (clear, true)] {
        let (c, p, ids, s, status, commit) = (
            ctrl.clone(),
            candidate.clone(),
            list.clone(),
            scope.clone(),
            status.clone(),
            commit.clone(),
        );
        button.connect_clicked(move |_| {
            let d = c.snapshot();
            let g = match c.weapon_graph_for(&d) {
                Ok(g) => g,
                Err(e) => {
                    status.set_text(&e.to_string());
                    return;
                }
            };
            let Some(v) = d.weapon_scope.as_ref() else {
                return;
            };
            let Some(id) = ids.borrow().get(p.selected() as usize).cloned() else {
                status.set_text("Choose an exact node first.");
                return;
            };
            let to = if refund {
                None
            } else if let Some(value) = Scope::ALL.get(s.selected() as usize).copied() {
                Some(value)
            } else {
                status.set_text("Select a valid allocation scope.");
                return;
            };
            match WeaponRoutes::from_json(v, &g).and_then(|r| r.assign(&id, to, &g)) {
                Ok(next) => commit(next, None),
                Err(e) => status.set_text(&e.to_string()),
            }
        });
    }
    {
        let (c, picker, repaint, repaint_attr) = (
            ctrl.clone(),
            mode.downgrade(),
            refresh.clone(),
            refresh_attribute.clone(),
        );
        b.connect_map(move |_| {
            if let Some(p) = picker.upgrade() {
                p.set_selected(u32::from(c.snapshot().weapon_view.clamp(1, 2) - 1));
            }
            repaint();
            repaint_attr();
        });
    }
    mode.connect_selected_notify(move |q| {
        let setting = if q.selected() == 1 { 2 } else { 1 };
        let d = ctrl.snapshot();
        if d.weapon_view == setting {
            return;
        }
        let Ok(graph) = ctrl.weapon_graph_for(&d) else {
            return;
        };
        if let Some(r) = d
            .weapon_scope
            .as_ref()
            .and_then(|v| WeaponRoutes::from_json(v, &graph).ok())
        {
            commit(r, Some(setting));
            let actual = u32::from(ctrl.snapshot().weapon_view.clamp(1, 2) - 1);
            if actual != q.selected() {
                // Protect against retry loops if an outside window moved the revision.
                q.set_selected(actual);
            }
        }
    });
    refresh();
    refresh_attribute();
    scrolled(&b)
}
