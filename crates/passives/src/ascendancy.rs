//! Pinned ascendancy topology. This graph has a separate root and budget.
use super::{Error, declares, flag};
use catalog::Tree;
use serde_json::Value;
use std::collections::{BTreeMap, BTreeSet};

pub(super) struct AscendancyGraph {
    pub(super) root: String,
    pub(super) adjacency: BTreeMap<String, BTreeSet<String>>,
    pub(super) variants: BTreeMap<String, BTreeSet<u32>>,
    pub(super) free: BTreeSet<String>,
}

impl AscendancyGraph {
    pub(super) fn verified(
        data: &Tree,
        raw: &[Value],
        class: &str,
        choice: &str,
    ) -> Result<Self, Error> {
        let owned = data.class_ascendancies.get(class).ok_or(Error::Start)?;
        let canonical = owned
            .get(choice)
            .or_else(|| owned.values().find(|id| *id == choice));
        let candidates = || {
            data.nodes.iter().zip(raw).filter(|(node, row)| {
                row["isAscendancyStart"] == true
                    && node
                        .ascendancy
                        .as_ref()
                        .is_some_and(|id| owned.values().any(|v| v == id))
            })
        };
        // Resolve canonical labels and exact IDs before historic start text.
        // Old exact labels select only a uniquely owned ID, never one of two roots.
        let id = if let Some(id) = canonical {
            id
        } else {
            let mut rows = candidates().filter(|(node, _)| node.name == choice);
            let id = rows
                .next()
                .and_then(|(node, _)| node.ascendancy.as_ref())
                .ok_or(Error::Start)?;
            if rows.next().is_some() {
                return Err(Error::Start);
            }
            id
        };
        let mut starts = candidates().filter(|(node, _)| node.ascendancy.as_ref() == Some(id));
        let (start, start_raw) = starts.next().ok_or(Error::Start)?;
        if starts.next().is_some()
            || start_raw["ascendancyId"].as_str() != Some(id)
            || !start_raw["skill"]
                .as_u64()
                .is_some_and(|n| n.to_string() == start.id)
        {
            return Err(Error::Start);
        }
        let mut adjacency: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
        let mut variants = BTreeMap::new();
        let mut free = BTreeSet::new();
        for (n, r) in data.nodes.iter().zip(raw) {
            if n.ascendancy != start.ascendancy {
                continue;
            }
            let allowed = ![
                "isAscendancyStart",
                "isMastery",
                "isJewelSocket",
                "isBlighted",
                "unlockConstraint",
                "hideConnection",
                "isMultipleChoice",
                "isMultipleChoiceOption",
                "multipleChoiceParent",
            ]
            .iter()
            .any(|key| flag(r, key));
            let variant = match (
                flag(r, "isMultipleChoiceVariant"),
                flag(r, "variantEffects"),
            ) {
                (false, false) => None,
                (true, true)
                    if r["isMultipleChoiceVariant"] == true
                        && r["ascendancyId"].as_str() == start.ascendancy.as_deref() =>
                {
                    let Some(effects) = variant_effects(r) else {
                        continue;
                    };
                    Some(effects)
                }
                _ => continue,
            };
            if n.id == start.id
                || (allowed
                    && matches!(n.kind.as_str(), "other" | "notable" | "keystone")
                    && r["skill"].as_u64().is_some_and(|id| id.to_string() == n.id)
                    && r["in"].is_array()
                    && r["out"].is_array())
            {
                adjacency.insert(n.id.clone(), BTreeSet::new());
                if n.id != start.id
                    && let Some(effects) = variant
                {
                    variants.insert(n.id.clone(), effects);
                }
                if r["isFree"] == true {
                    free.insert(n.id.clone());
                }
            }
        }
        for &(ai, bi) in &data.edges {
            let Some((a, b)) = data.nodes.get(ai).zip(data.nodes.get(bi)) else {
                continue;
            };
            if a.id == b.id || !adjacency.contains_key(&a.id) || !adjacency.contains_key(&b.id) {
                continue;
            }
            let (ar, br) = (&raw[ai], &raw[bi]);
            if (declares(ar, "out", &b.id) && declares(br, "in", &a.id))
                || (declares(ar, "in", &b.id) && declares(br, "out", &a.id))
            {
                adjacency.get_mut(&a.id).unwrap().insert(b.id.clone());
                adjacency.get_mut(&b.id).unwrap().insert(a.id.clone());
            }
        }
        Ok(Self {
            root: start.id.clone(),
            adjacency,
            variants,
            free,
        })
    }
}

// The official export embeds these IDs on the parent. They are not node IDs
// or skill IDs. Reject the entire topology exception if any entry is malformed.
fn variant_effects(node: &Value) -> Option<BTreeSet<u32>> {
    let rows = node["variantEffects"].as_array()?;
    let mut effects = BTreeSet::new();
    for row in rows {
        let id = row["effect"].as_u64().and_then(|n| u32::try_from(n).ok())?;
        if id == 0 || !effects.insert(id) {
            return None;
        }
    }
    (effects.len() >= 2).then_some(effects)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{RouteGraph, RouteState};
    use serde_json::json;

    #[test]
    fn every_advertised_ascendancy_has_one_verified_root_or_fails_closed() {
        let release = catalog::default_release();
        catalog::verify(&release).unwrap();
        let data = catalog::tree(&release).unwrap();
        let advertised: BTreeMap<String, Vec<String>> =
            serde_json::from_str(include_str!("../../../assets/preview/classes.json")).unwrap();
        let known_roots = BTreeMap::from([
            ("Witch1", "32699"),
            ("Witch2", "59822"),
            ("Witch3", "23710"),
            ("Ranger1", "46990"),
            ("Ranger3", "1583"),
            ("Duelist1", "62386"),
            ("Duelist2", "39383"),
            ("Shadow1", "5162"),
            ("Shadow2", "45406"),
            ("Warrior1", "32534"),
            ("Warrior2", "33812"),
            ("Warrior3", "5852"),
            ("Sorceress1", "40721"),
            ("Sorceress2", "22147"),
            ("Sorceress3", "8305"),
            ("Huntress1", "41736"),
            ("Huntress2", "63493"),
            ("Huntress3", "36365"),
            ("Mercenary1", "36252"),
            ("Mercenary2", "7120"),
            ("Mercenary3", "55536"),
            ("Monk1", "11495"),
            ("Monk2", "9994"),
            ("Monk3", "74"),
            ("Druid1", "42761"),
            ("Druid2", "35535"),
        ]);
        let mut verified = BTreeSet::new();
        let mut unavailable = vec![];
        for (class, names) in advertised {
            let metadata = &data.class_ascendancies[&class];
            assert_eq!(
                names.iter().collect::<BTreeSet<_>>(),
                metadata.keys().collect()
            );
            for label in names {
                let id = &metadata[&label];
                let named = RouteGraph::with_ascendancy(&data, &class, &label);
                let exact = RouteGraph::with_ascendancy(&data, &class, id);
                let Some(&root) = known_roots.get(id.as_str()) else {
                    assert!(matches!(named, Err(Error::Start)));
                    assert!(matches!(exact, Err(Error::Start)));
                    unavailable.push((class.clone(), label.clone(), id.clone()));
                    continue;
                };
                verified.insert(id.clone());
                let (named, exact) = (named.unwrap(), exact.unwrap());
                assert_eq!(named.ascendancy_root(), Some(root));
                assert_eq!(exact.ascendancy_root(), Some(root));
                let old_name = &data.nodes.iter().find(|row| row.id == root).unwrap().name;
                let historical = RouteGraph::with_ascendancy(&data, &class, old_name).unwrap();
                assert_eq!(historical.ascendancy_root(), Some(root));
                let state = RouteState::default();
                let frontier = named.allocatable_frontier(&state);
                assert!(!frontier.is_empty(), "{id} has no verified route");
                assert_eq!(frontier, exact.allocatable_frontier(&state));
                assert_eq!(frontier, historical.allocatable_frontier(&state));
                let target = frontier.first().unwrap();
                let next = named.toggle(&state, target).unwrap();
                assert!(next.ascendancy.contains(target));
                assert!(next.allocated.is_empty());
                assert_eq!(next, exact.toggle(&state, target).unwrap());
                assert_eq!(next, historical.toggle(&state, target).unwrap());
            }
        }
        assert_eq!(
            verified.iter().map(String::as_str).collect::<BTreeSet<_>>(),
            known_roots.keys().copied().collect()
        );
        assert_eq!(
            unavailable,
            [("Witch".into(), "Abyssal Lich".into(), "Witch3b".into())]
        );
    }

    #[test]
    fn exact_metadata_never_falls_through_to_a_foreign_or_duplicate_start() {
        let mut data = catalog::tree(&catalog::default_release()).unwrap();
        assert!(RouteGraph::with_ascendancy(&data, "Witch", "Brute").is_err());
        assert!(RouteGraph::with_ascendancy(&data, "Warrior", "Master of the Elements").is_err());
        assert!(RouteGraph::with_ascendancy(&data, "Witch", "Warrior2").is_err());
        let index = data.nodes.iter().position(|row| row.id == "33812").unwrap();
        let mut duplicate = data.nodes[index].clone();
        duplicate.id = "999999".into();
        duplicate.name = "Unexpected second start".into();
        let mut raw: Value = serde_json::from_str(&duplicate.raw).unwrap();
        raw["skill"] = json!(999999);
        duplicate.raw = raw.to_string();
        data.nodes.push(duplicate);
        for spelling in ["Warbringer", "Warrior2", "Brute"] {
            assert!(matches!(
                RouteGraph::with_ascendancy(&data, "Warrior", spelling),
                Err(Error::Start)
            ));
        }
        data.nodes.pop();
        let mut edited: Value = serde_json::from_str(&data.nodes[index].raw).unwrap();
        edited["ascendancyId"] = json!("Monk2");
        data.nodes[index].raw = edited.to_string();
        assert!(matches!(
            RouteGraph::with_ascendancy(&data, "Warrior", "Warbringer"),
            Err(Error::Start)
        ));
    }

    #[test]
    fn canonical_lich_matches_the_exact_legacy_witch_start_and_route() {
        let release = catalog::default_release();
        catalog::verify(&release).unwrap();
        assert_eq!(
            catalog::ascendancy_id(&release, "Witch", "Lich")
                .unwrap()
                .as_deref(),
            Some("Witch3")
        );
        let data = catalog::tree(&release).unwrap();
        let route = [
            "58751", "39241", "33141", "33570", "62797", "23352", "8611", "59",
        ];
        let plan = |asc| {
            let g = RouteGraph::with_ascendancy(&data, "Witch", asc).unwrap();
            assert_eq!(g.ascendancy_root(), Some("23710"));
            let mut s = RouteState::default();
            for node in route {
                s = g.toggle(&s, node).unwrap();
            }
            assert_eq!(g.ascendancy_spent(&s), 8);
            assert!(s.allocated.is_empty());
            s
        };
        assert_eq!(plan("Lich"), plan("Witch3"));
        assert_eq!(plan("Lich"), plan("Necromancer"));
        assert!(RouteGraph::with_ascendancy(&data, "Sorceress", "Lich").is_err());
        assert!(RouteGraph::with_ascendancy(&data, "Witch", "lich").is_err());
    }

    #[test]
    fn exact_pinned_variant_parents_are_reachable_and_effects_are_exclusive() {
        let data = catalog::tree(&catalog::default_release()).unwrap();
        let routes: [(&str, &str, &[&str], &[u32]); 15] = [
            (
                "Mercenary",
                "Mercenary3",
                &["34882", "11641", "55582", "60287"],
                &[32952, 63259, 37397],
            ),
            (
                "Duelist",
                "Duelist2",
                &["3731", "36189", "30474", "52121"],
                &[48839, 996],
            ),
            (
                "Duelist",
                "Duelist2",
                &["3731", "36189"],
                &[20710, 21650, 44073, 55212, 4106],
            ),
            (
                "Witch",
                "Witch1",
                &["63484", "18158"],
                &[60556, 14424, 10155],
            ),
            (
                "Duelist",
                "Duelist1",
                &["42459", "635"],
                &[19007, 19993, 20051],
            ),
            (
                "Duelist",
                "Duelist1",
                &["45394", "30726", "1276", "57008"],
                &[60964, 14514, 25284],
            ),
            (
                "Duelist",
                "Duelist1",
                &["45394", "30726"],
                &[19496, 49529, 52303],
            ),
            (
                "Shadow",
                "Shadow2",
                &["56451", "38263", "43555", "42151"],
                &[15108, 42117, 54955],
            ),
            (
                "Shadow",
                "Shadow2",
                &["13317", "15622"],
                &[53147, 51605, 9043, 53928],
            ),
            ("Shadow", "Shadow1", &["25344", "11312"], &[176, 7897]),
            ("Ranger", "Ranger1", &["61461", "42416"], &[59542, 41875]),
            (
                "Ranger",
                "Ranger3",
                &["49503", "57141"],
                &[38004, 18940, 56618, 58379, 9710],
            ),
            ("Ranger", "Ranger3", &["12183", "16433"], &[12795, 57253]),
            (
                "Monk",
                "Monk3",
                &["1347", "50098", "47344", "3781"],
                &[63530, 48096, 53592, 42427],
            ),
            (
                "Monk",
                "Monk3",
                &["1347", "50098", "11771", "52395"],
                &[664, 26283, 56331],
            ),
        ];
        let exact_ids: BTreeSet<_> = data
            .nodes
            .iter()
            .filter(|n| {
                serde_json::from_str::<Value>(&n.raw).unwrap()["isMultipleChoiceVariant"] == true
            })
            .map(|n| n.id.as_str())
            .collect();
        assert_eq!(
            routes
                .iter()
                .map(|(_, _, ids, _)| *ids.last().unwrap())
                .collect::<BTreeSet<_>>(),
            exact_ids
        );
        for (class, asc, path, effects) in routes {
            let g = RouteGraph::with_ascendancy(&data, class, asc).unwrap();
            let parent = path.last().unwrap();
            assert_eq!(
                g.ascendancy_effect_options(parent),
                Some(&effects.iter().copied().collect())
            );
            let mut s = RouteState::default();
            assert_eq!(
                g.set_ascendancy_effect(&s, parent, Some(effects[0])),
                Err(Error::AscendancyVariant)
            );
            for id in path {
                s = g
                    .toggle(&s, id)
                    .unwrap_or_else(|e| panic!("{asc} {id}: {e:?}"));
            }
            // No implicit default, including legacy JSON omitting the new field.
            assert!(s.to_json().get("ascendancy_variants").is_none());
            assert!(
                g.selected_ascendancy_effects(&RouteState::from_json(&s.to_json()).unwrap())
                    .unwrap()
                    .is_empty()
            );
            let spent = g.ascendancy_spent(&s);
            assert!(spent <= path.len());
            assert!(s.allocated.is_empty());
            for &effect in effects {
                s = g.set_ascendancy_effect(&s, parent, Some(effect)).unwrap();
                assert_eq!(
                    g.selected_ascendancy_effects(&s).unwrap(),
                    &BTreeMap::from([(parent.to_string(), effect)])
                );
                assert_eq!(g.ascendancy_spent(&s), spent);
                assert_eq!(RouteState::from_json(&s.to_json()).unwrap(), s);
                assert_eq!(g.toggle(&s, &effect.to_string()), Err(Error::Blocked));
            }
            assert_eq!(
                g.set_ascendancy_effect(&s, parent, Some(999_999)),
                Err(Error::AscendancyVariant)
            );
            let refunded = g.toggle(&s, parent).unwrap();
            assert_eq!(g.ascendancy_spent(&refunded), spent - 1);
            let reallocated = g.toggle(&refunded, parent).unwrap();
            assert!(
                g.selected_ascendancy_effects(&reallocated)
                    .unwrap()
                    .is_empty()
            );
            assert_eq!(g.set_ascendancy_effect(&s, parent, None), Ok(reallocated));
        }
    }

    #[test]
    fn malformed_inactive_or_foreign_variant_ownership_refuses_to_load() {
        let base = json!({"budget":null,"allocated":[],"ascendancy":["49503","57141"]});
        let data = catalog::tree(&catalog::default_release()).unwrap();
        let pathfinder = RouteGraph::with_ascendancy(&data, "Ranger", "Ranger3").unwrap();
        let deadeye = RouteGraph::with_ascendancy(&data, "Ranger", "Ranger1").unwrap();
        for choices in [
            json!([{"node":"57141","effect":38004},{"node":"57141","effect":18940}]),
            json!([{"node":"57141","effect":0}]),
            json!([{"node":"57141","effect":"38004"}]),
            json!([{"node":"57141","effect":38004,"extra":false}]),
            json!([{"node":"055","effect":38004}]),
            json!({"57141":38004}),
        ] {
            let mut doc = base.clone();
            doc["ascendancy_variants"] = choices;
            assert!(RouteState::from_json(&doc).is_err());
        }
        for (parent, effect) in [("49503", 38004), ("57141", 12795), ("57141", 20710)] {
            let mut doc = base.clone();
            doc["ascendancy_variants"] = json!([{"node":parent,"effect":effect}]);
            assert_eq!(
                pathfinder.selected_ascendancy_effects(&RouteState::from_json(&doc).unwrap()),
                Err(Error::AscendancyVariant)
            );
        }
        let mut doc = base;
        doc["ascendancy_variants"] = json!([{"node":"57141","effect":38004}]);
        let s = RouteState::from_json(&doc).unwrap();
        assert!(deadeye.selected_ascendancy_effects(&s).is_err());

        for invalid in [
            ("variantEffects", json!([{"effect":38004},{"effect":38004}])),
            ("isMultipleChoiceVariant", json!("truthy")),
            ("isMultipleChoiceOption", json!(true)),
            ("ascendancyId", json!("Witch1")),
            ("in", json!(["00000"])),
        ] {
            let mut tampered = data.clone();
            let row = tampered.nodes.iter_mut().find(|r| r.id == "57141").unwrap();
            let mut raw: Value = serde_json::from_str(&row.raw).unwrap();
            raw[invalid.0] = invalid.1;
            row.raw = raw.to_string();
            let graph = RouteGraph::with_ascendancy(&tampered, "Ranger", "Ranger3").unwrap();
            assert!(graph.selected_ascendancy_effects(&s).is_err());
        }
    }
}
