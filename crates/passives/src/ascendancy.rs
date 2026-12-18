//! Pinned ascendancy topology. This graph has a separate root and budget.
use super::{Error, declares, flag};
use catalog::Tree;
use serde_json::Value;
use std::collections::{BTreeMap, BTreeSet};

pub(super) struct AscendancyGraph {
    pub(super) root: String,
    pub(super) adjacency: BTreeMap<String, BTreeSet<String>>,
    pub(super) free: BTreeSet<String>,
}

impl AscendancyGraph {
    pub(super) fn verified(
        data: &Tree,
        raw: &[Value],
        class: &str,
        choice: &str,
    ) -> Result<Self, Error> {
        let starts: Vec<_> = data
            .nodes
            .iter()
            .zip(raw)
            .filter(|(n, r)| {
                r["isAscendancyStart"] == true
                    && n.ascendancy.as_deref().is_some_and(|id| {
                        id.strip_prefix(class).is_some_and(|suffix| {
                            !suffix.is_empty() && suffix.as_bytes().iter().all(u8::is_ascii_digit)
                        }) && (id == choice
                            || n.name == choice
                            // Pinned Witch class metadata names Witch3 "Lich";
                            // its exact legacy start row still says Necromancer.
                            || (class == "Witch"
                                && choice == "Lich"
                                && id == "Witch3"
                                && n.id == "23710"
                                && n.name == "Necromancer"
                                && r["ascendancyId"] == "Witch3"
                                && r["skill"] == 23710))
                    })
            })
            .map(|(n, _)| n)
            .collect();
        let &[start] = starts.as_slice() else {
            return Err(Error::Start);
        };
        let mut adjacency: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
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
                "isMultipleChoiceVariant",
                "multipleChoiceParent",
                "variantEffects",
            ]
            .iter()
            .any(|key| flag(r, key));
            if n.id == start.id
                || (allowed
                    && matches!(n.kind.as_str(), "other" | "notable" | "keystone")
                    && r["skill"].as_u64().is_some_and(|id| id.to_string() == n.id)
                    && r["in"].is_array()
                    && r["out"].is_array())
            {
                adjacency.insert(n.id.clone(), BTreeSet::new());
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
            free,
        })
    }
}
