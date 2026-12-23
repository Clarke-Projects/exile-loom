use crate::{content, heading, label, scrolled};
use builds::{Build, Store};
use gtk::prelude::*;
use gtk4 as gtk;
use passives::{
    Attribute, RouteGraph, RouteState,
    tree_diff::{Change, Snapshot, compare},
    weapon_sets::{Set, WeaponRoutes},
};
use std::{collections::BTreeMap, path::Path, rc::Rc};

const TREE_REVISION: &str = "73854d1d3484e99dac5a4f82f3b6e0ab9ee45c18";

fn load(
    store: &Store,
    release: &Path,
    tree: &catalog::Tree,
    build: &Build,
    set: Set,
) -> Result<Snapshot, String> {
    let model = build.model(calc::planned());
    if model["tree_revision"].as_str() != Some(TREE_REVISION) {
        return Err("The saved route does not use this app’s pinned tree revision.".into());
    }
    let mut allocations = BTreeMap::new();
    if build.snapshot {
        for node in model["tree"]
            .as_array()
            .ok_or("No node list was recorded.")?
        {
            let id = node
                .as_str()
                .or_else(|| node["id"].as_str())
                .filter(|s| !s.is_empty())
                .ok_or("A saved node has no recorded ID.")?;
            allocations.insert(id.to_owned(), None);
        }
    } else {
        let ordinary = store
            .load_route(build.id)
            .map_err(|e| e.to_string())?
            .map(|(_, raw)| RouteState::from_json(&raw))
            .transpose()?
            .unwrap_or_default();
        let scoped = store
            .load_workspace(build.id, release)
            .map_err(|e| e.to_string())?
            .and_then(|(_, draft)| {
                draft
                    .weapon_scope
                    .clone()
                    .map(|route| (route, draft.scope_attributes, draft.jewels))
            });
        if let Some((raw, attributes, jewels)) = scoped {
            let graph =
                builds::drafts::scoped_weapon_graph(release, tree, &build.class, jewels.as_ref())
                    .map_err(|e| e.to_string())?;
            let route = WeaponRoutes::from_json(&raw, &graph).map_err(|e| e.to_string())?;
            let attributes = attributes.as_ref().unwrap_or(&ordinary.attributes);
            for id in route.active(set) {
                allocations.insert(id.to_owned(), attributes.get(id).copied());
            }
        } else {
            // The diff displays ordinary points, but the saved route also
            // contains the build's legal ascendancy allocations and choices.
            let graph = RouteGraph::with_ascendancy(tree, &build.class, &build.ascendancy)
                .map_err(|e| e.note().to_owned())?;
            graph.validate(&ordinary).map_err(|e| e.note().to_owned())?;
            for id in ordinary.allocated {
                let value = ordinary.attributes.get(&id).copied();
                allocations.insert(id, value);
            }
        }
    }
    if build.is_reference() && allocations.is_empty() {
        return Err("This imported reference has no recorded passive route.".into());
    }
    Ok(Snapshot {
        class: build.class.clone(),
        revision: TREE_REVISION.into(),
        allocations,
    })
}

fn choice(a: Option<Attribute>) -> &'static str {
    a.map(Attribute::name).unwrap_or("Not recorded")
}

/// Lazy tab: build metadata is captured on open, route data is read only when Compare is pressed.
pub(super) fn page(release: &Path, store: Rc<Store>, active_id: i64) -> gtk::ScrolledWindow {
    let page = content();
    page.append(&heading("Passive Tree Diff"));
    page.append(&label("Compare recorded allocations on the same class and tree revision. Editable routes compare ordinary passive allocations and attribute choices, not ascendancy differences. Captured snapshots use recorded node IDs. Weapon-set selectors affect scoped routes only."));
    let builds = match store.list() {
        Ok(builds) => builds,
        Err(e) => {
            page.append(&label(&format!("Saved builds could not be opened: {e}")));
            return scrolled(&page);
        }
    };
    if builds.is_empty() {
        page.append(&label("Save or import a build to compare passive routes."));
        return scrolled(&page);
    }
    let names = builds
        .iter()
        .map(|b| {
            format!(
                "{} · {}{} (#{})",
                b.name,
                b.class,
                if b.archived { " · archived" } else { "" },
                b.id
            )
        })
        .collect::<Vec<_>>();
    let names = names.iter().map(String::as_str).collect::<Vec<_>>();
    let from = gtk::DropDown::from_strings(&names);
    let to = gtk::DropDown::from_strings(&names);
    let active = builds.iter().position(|b| b.id == active_id).unwrap_or(0);
    from.set_selected(active as u32);
    to.set_selected(
        builds
            .iter()
            .position(|b| b.id != builds[active].id && b.class == builds[active].class)
            .unwrap_or(active) as u32,
    );
    let from_set = gtk::DropDown::from_strings(&["Set I", "Set II"]);
    let to_set = gtk::DropDown::from_strings(&["Set I", "Set II"]);
    if from.selected() == to.selected() {
        to_set.set_selected(1);
    }
    for (text, control) in [
        ("From build", &from),
        ("From weapon set", &from_set),
        ("To build", &to),
        ("To weapon set", &to_set),
    ] {
        control.update_property(&[gtk::accessible::Property::Label(text)]);
        page.append(&label(text));
        page.append(control);
    }
    let run = gtk::Button::with_label("Compare saved routes");
    let results = gtk::Box::new(gtk::Orientation::Vertical, 6);
    page.append(&run);
    page.append(&results);
    let weak = results.downgrade();
    let release = release.to_owned();
    run.connect_clicked(move |_| {
        let Some(results) = weak.upgrade() else { return };
        while let Some(child) = results.first_child() { results.remove(&child); }
        let check = || -> Result<_, String> {
            // Re-read to avoid comparing a stale, renamed, or deleted snapshot.
            let live = store.list().map_err(|e| e.to_string())?;
            let source = |selected: u32| -> Result<&Build, String> {
                let id = builds.get(selected as usize).ok_or("Select a saved build.")?.id;
                live.iter().find(|b| b.id == id).ok_or_else(|| "A selected build no longer exists.".into())
            };
            let (a, b) = (source(from.selected())?, source(to.selected())?);
            if a.class != b.class { return Err("The selected routes must use the same class.".into()); }
            let from_tree = catalog::tree_for(&release, &a.class, Some(&a.ascendancy))
                .map_err(|e| e.to_string())?;
            let to_tree = if a.ascendancy != b.ascendancy {
                Some(catalog::tree_for(&release, &b.class, Some(&b.ascendancy))
                    .map_err(|e| e.to_string())?)
            } else {
                None
            };
            let selected_set = |d: &gtk::DropDown| if d.selected() == 1 { Set::II } else { Set::I };
            let x = load(&store, &release, &from_tree, a, selected_set(&from_set))?;
            let y = load(&store, &release, to_tree.as_ref().unwrap_or(&from_tree), b, selected_set(&to_set))?;
            Ok((compare(&from_tree, &x, &y)?, a.is_reference() || b.is_reference()))
        };
        match check() {
            Ok((rows, reference)) => {
                if reference {
                    results.append(&label("Imported references may be partial. Deltas describe only the saved node IDs."));
                }
                if rows.is_empty() {
                    results.append(&label("No differences in the recorded allocations or attribute choices."));
                }
                for row in rows {
                    let what = match row.change {
                        Change::Added => "Added".to_owned(),
                        Change::Removed => "Removed".to_owned(),
                        Change::Attribute { before, after } => format!("Attribute: {} → {}", choice(before), choice(after)),
                    };
                    results.append(&label(&format!("{what} · {} (# {})", row.name.as_deref().unwrap_or("Unknown node"), row.id)));
                }
            }
            Err(error) => results.append(&label(&error)),
        }
    });
    scrolled(&page)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    #[ignore = "requires an isolated native GTK display"]
    fn native_passive_diff_compares_two_saved_routes_without_rewriting() {
        gtk::init().unwrap();
        let p = catalog::default_release();
        let data = catalog::tree(&p).unwrap();
        let store = Rc::new(Store::memory().unwrap());
        let a = store.create("Before", "Witch", "Lich", false).unwrap();
        let b = store
            .create("After", "Witch", "Infernalist", false)
            .unwrap();
        store.select(a.id).unwrap();
        let graph = RouteGraph::with_ascendancy(&data, "Witch", "Infernalist").unwrap();
        let empty = RouteState {
            budget: Some(40),
            ..Default::default()
        };
        let node = "4739";
        // This is a valid existing editable build with one ordinary and one
        // Infernalist point; the ordinary comparison must open it without
        // listing the separately scoped ascendancy allocation.
        let asc = "23880";
        let draft = graph
            .toggle(&graph.toggle(&empty, node).unwrap(), asc)
            .unwrap();
        assert!(draft.ascendancy.contains(asc));
        let rev = store.save_route(b.id, 0, &draft.to_json()).unwrap();

        let pane = page(&p, store.clone(), a.id);
        let win = gtk::Window::builder().child(&pane).build();
        win.present();
        fn visit(w: &gtk::Widget, f: &mut impl FnMut(&gtk::Widget)) {
            f(w);
            let mut child = w.first_child();
            while let Some(w) = child {
                child = w.next_sibling();
                visit(&w, f);
            }
        }
        let mut selectors = Vec::new();
        let mut button = None;
        visit(pane.upcast_ref(), &mut |w| {
            if let Some(d) = w.downcast_ref::<gtk::DropDown>() {
                selectors.push(d.clone());
            }
            if let Some(b) = w.downcast_ref::<gtk::Button>()
                && b.label().as_deref() == Some("Compare saved routes")
            {
                button = Some(b.clone());
            }
        });
        assert_eq!(selectors.len(), 4);
        let button = button.unwrap();
        let list = store.list().unwrap();
        let a_index = list.iter().position(|v| v.id == a.id).unwrap() as u32;
        let b_index = list.iter().position(|v| v.id == b.id).unwrap() as u32;
        for (from, to, result) in [(a_index, b_index, "Added"), (b_index, a_index, "Removed")] {
            selectors[0].set_selected(from);
            selectors[2].set_selected(to);
            button.emit_clicked();
            let mut found = false;
            visit(pane.upcast_ref(), &mut |w| {
                if let Some(l) = w.downcast_ref::<gtk::Label>() {
                    let text = l.text();
                    assert!(!text.contains("# 23880"), "{text}");
                    found |= text.starts_with(result) && text.contains(&format!("# {node}"));
                }
            });
            assert!(found, "expected {result} for node {node}");
        }
        assert_eq!(store.active().unwrap(), a.id);
        assert!(store.load_route(a.id).unwrap().is_none());
        assert_eq!(
            store.load_route(b.id).unwrap(),
            Some((rev, draft.to_json()))
        );
        win.close();
    }

    #[test]
    fn passive_diff_reads_saved_workspaces_without_mutating_them() {
        let p = catalog::default_release();
        let data = catalog::tree(&p).unwrap();
        let store = Store::memory().unwrap();
        let a = store.create("Before", "Witch", "", false).unwrap();
        let b = store.create("After", "Witch", "", false).unwrap();
        store.select(a.id).unwrap();
        let graph = RouteGraph::new(&data, "Witch").unwrap();
        let empty = RouteState {
            budget: Some(40),
            ..Default::default()
        };
        let node = graph
            .allocatable_frontier(&empty)
            .into_iter()
            .next()
            .unwrap();
        let draft = graph.toggle(&empty, &node).unwrap();
        let rev = store.save_route(b.id, 0, &draft.to_json()).unwrap();

        let before = load(&store, &p, &data, &a, Set::I).unwrap();
        let after = load(&store, &p, &data, &b, Set::II).unwrap();
        let diffs = compare(&data, &before, &after).unwrap();
        assert_eq!(diffs.len(), 1);
        assert_eq!(diffs[0].id, node);
        assert!(diffs[0].name.is_some());
        assert_eq!(diffs[0].change, Change::Added);
        assert_eq!(store.active().unwrap(), a.id);
        assert_eq!(
            store.load_route(b.id).unwrap(),
            Some((rev, draft.to_json()))
        );
        assert!(store.load_route(a.id).unwrap().is_none());
    }
}
