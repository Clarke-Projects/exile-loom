//! User route overlays are revisioned separately from immutable source models.
use super::{Build, Result, Store};
use passives::{MAX_BUDGET, RouteGraph, RouteState};
use serde_json::{Value, json};
use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

impl Build {
    pub fn allows_passive_edit(&self) -> bool {
        self.id >= 0 && !self.archived
    }
}

impl Store {
    pub fn passive_plan(
        &self,
        build: &Build,
        release: &Path,
        model: &Value,
    ) -> Result<(i64, RouteState)> {
        let data = catalog::tree(release)?;
        let graph = RouteGraph::with_ascendancy(&data, &build.class, &build.ascendancy)
            .map_err(|e| e.note())?;
        if let Some((rev, value)) = self.load_route(build.id)? {
            let state = super::route_shape(&value)?;
            graph.validate(&state).map_err(|e| e.note())?;
            return Ok((rev, state));
        }
        let state = if build.snapshot {
            let mut rows = model["tree"].clone();
            let known: Value = serde_json::from_str(include_str!(
                "../../../assets/preview/requirement-inputs.json"
            ))?;
            let key = "passive-tree/Demon-Magus-Endgame-Plant-Magus.json";
            if model["source_sha256"][key].is_string()
                && model["source_sha256"][key] == known["source_sha256"][key]
                && let Some(rows) = rows.as_array_mut()
            {
                for row in rows {
                    if row["attribute"].is_null()
                        && let Some(choice) = row["id"]
                            .as_str()
                            .and_then(|id| known["attributes"][id].as_str())
                        && let Some(amount) = row["id"]
                            .as_str()
                            .and_then(|id| graph.attribute_point_value(id))
                    {
                        row["attribute"] = json!(choice);
                        row["stats"] = json!([format!("+{amount} to {choice}")]);
                    }
                }
            }
            graph.seed_snapshot(&rows).map_err(|e| e.note())?
        } else {
            RouteState {
                budget: Some(MAX_BUDGET),
                ..RouteState::default()
            }
        };
        Ok((0, state))
    }

    /// Use the saved route for calculated build views without mutating source
    /// snapshots, reported in-game values, or published reference history.
    pub fn overlay_passives(&self, build: &Build, release: &Path, model: &mut Value) -> Result<()> {
        let Some((_, value)) = self.load_route(build.id)? else {
            return Ok(());
        };
        let state = super::route_shape(&value)?;
        let data = catalog::tree(release)?;
        let graph = RouteGraph::with_ascendancy(&data, &build.class, &build.ascendancy)
            .map_err(|e| e.note())?;
        graph.validate(&state).map_err(|e| e.note())?;
        let source: BTreeMap<_, _> = model["tree"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|row| row["id"].as_str().map(|id| (id, row)))
            .collect();
        let wanted: BTreeSet<_> = state
            .allocated
            .union(&state.ascendancy)
            .map(String::as_str)
            .collect();
        let by_id: BTreeMap<_, _> = data
            .nodes
            .iter()
            .map(|node| (node.id.as_str(), node))
            .collect();
        let mut order: Vec<_> = model["tree"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|row| row["id"].as_str())
            .filter(|id| wanted.contains(id))
            .collect();
        let old_ids: BTreeSet<_> = order.iter().copied().collect();
        order.extend(wanted.difference(&old_ids).copied());
        let mut projected = Vec::with_capacity(order.len());
        for id in order {
            let n = by_id
                .get(id)
                .ok_or("Saved passive ID missing from pinned graph.")?;
            let raw: Value = serde_json::from_str(&n.raw)?;
            let baseline = source.get(id).copied();
            let mut item = baseline.cloned().unwrap_or_else(|| {
                json!({"id":id,"name":n.name,"kind":n.kind,
                    "allocation":if state.ascendancy.contains(id) {"asc"} else {"main"},
                    "stats":raw["stats"].as_array().cloned().unwrap_or_default()})
            });
            if let Some(amount) = graph.attribute_point_value(id) {
                item["kind"] = json!("attribute");
                item["attribute"] = json!(state.attributes.get(id).map(|a| a.name()));
                item["stats"] = json!([format!("+{amount} to any Attribute")]);
            } else if let Some(lines) = item["stats"].as_array() {
                item["stats"] = json!(
                    lines
                        .iter()
                        .filter_map(Value::as_str)
                        .map(strip_game_links)
                        .collect::<Vec<_>>()
                );
            } else {
                item["stats"] = json!(
                    raw["stats"]
                        .as_array()
                        .into_iter()
                        .flatten()
                        .filter_map(Value::as_str)
                        .map(strip_game_links)
                        .collect::<Vec<_>>()
                );
            }
            projected.push(item);
        }
        model["tree"] = json!(projected);
        model["passive_route_edited"] = json!(true);
        Ok(())
    }
}

fn strip_game_links(s: &str) -> String {
    let (mut out, mut tail) = (String::new(), s);
    while let Some((before, rest)) = tail.split_once('[') {
        out.push_str(before);
        let Some((link, after)) = rest.split_once(']') else {
            out.push('[');
            out.push_str(rest);
            return out;
        };
        out.push_str(link.rsplit('|').next().unwrap_or(link));
        tail = after;
    }
    out.push_str(tail);
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn exact_seed_choices_survive_mark_only_and_unassigned_is_not_reinferred() {
        let store = Store::memory().unwrap();
        let data = catalog::default_release();
        let build = store.builtin_plan().unwrap();
        let source = build.model(calc::planned());
        let (_, mut route) = store.passive_plan(&build, &data, &source).unwrap();
        route.marks.insert("4739".into());
        store.save_route_at(0, 0, &route.to_json(), &data).unwrap();
        let mut projected = source.clone();
        store
            .overlay_passives(&build, &data, &mut projected)
            .unwrap();
        let req = |m| {
            calc::requirements::evaluate(m, Default::default())
                .unwrap()
                .attributes
        };
        let rec = |m| {
            calc::recovery::evaluate(m, Default::default())
                .unwrap()
                .maximum_mana
        };
        assert_eq!(req(&projected), req(&source));
        assert_eq!(rec(&projected), rec(&source));
        let id = route
            .attributes
            .iter()
            .find(|(_, a)| **a == passives::Attribute::Strength)
            .unwrap()
            .0
            .clone();
        route.attributes.remove(&id);
        store.save_route_at(0, 1, &route.to_json(), &data).unwrap();
        let mut unassigned = source.clone();
        store
            .overlay_passives(&build, &data, &mut unassigned)
            .unwrap();
        assert_eq!(req(&unassigned)[0][0], req(&source)[0][0] - 5);
        assert!(calc::recovery::evaluate(&unassigned, Default::default()).is_err());
    }

    #[test]
    fn builtin_overlay_stays_on_id_zero_and_roundtrips_with_source() {
        let store = Store::memory().unwrap();
        let data = catalog::default_release();
        let build = store.builtin_plan().unwrap();
        let source = build.model(calc::planned());
        let (rev, route) = store.passive_plan(&build, &data, &source).unwrap();
        assert_eq!(
            (rev, route.allocated.len(), route.ascendancy.len()),
            (0, 120, 8)
        );
        let tree = catalog::tree(&data).unwrap();
        let g = RouteGraph::with_ascendancy(&tree, "Witch", "Infernalist").unwrap();
        assert_eq!(g.ascendancy_spent(&route), 8);
        assert_eq!(route.attributes.len(), 32);
        let id = g
            .allocatable_frontier(&route)
            .into_iter()
            .find(|id| !route.contains(id))
            .unwrap();
        let changed = g.toggle(&route, &id).unwrap();
        store
            .save_route_at(0, rev, &changed.to_json(), &data)
            .unwrap();
        assert!(
            store
                .save_route_at(0, rev, &route.to_json(), &data)
                .is_err()
        );
        assert_eq!(store.active().unwrap(), 0);
        assert_eq!(store.list().unwrap().len(), 1);
        assert_eq!(store.builtin_plan().unwrap().model(calc::planned()), source);
        let mut projected = source.clone();
        store
            .overlay_passives(&build, &data, &mut projected)
            .unwrap();
        assert_eq!(projected["tree"].as_array().unwrap().len(), 129);
        assert_eq!(projected["gems"], source["gems"]);
        assert_eq!(projected["items"], source["items"]);
        let restored = store
            .import_backup(&store.export_backup(0).unwrap())
            .unwrap();
        assert_eq!(
            store.load_route(restored.id).unwrap().unwrap().1,
            changed.to_json()
        );
    }
}
