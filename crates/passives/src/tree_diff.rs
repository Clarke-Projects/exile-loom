//! A read-only comparison of selected saved passive routes.
use crate::Attribute;
use catalog::Tree;
use std::collections::BTreeMap;

pub struct Snapshot {
    pub class: String,
    pub revision: String,
    pub allocations: BTreeMap<String, Option<Attribute>>,
}

#[derive(Debug, PartialEq, Eq)]
pub enum Change {
    Removed,
    Added,
    Attribute {
        before: Option<Attribute>,
        after: Option<Attribute>,
    },
}

#[derive(Debug, PartialEq, Eq)]
pub struct Row {
    pub id: String,
    pub name: Option<String>,
    pub change: Change,
}

pub fn compare(tree: &Tree, from: &Snapshot, to: &Snapshot) -> Result<Vec<Row>, &'static str> {
    if from.class.is_empty() || from.class != to.class {
        return Err("The selected routes must use the same class.");
    }
    if from.revision.is_empty() || from.revision != to.revision {
        return Err(
            "Tree revisions differ or were not recorded. No allocation delta was inferred.",
        );
    }
    let names = tree
        .nodes
        .iter()
        .map(|node| (node.id.as_str(), node.name.as_str()))
        .collect::<BTreeMap<_, _>>();
    let mut changes = BTreeMap::new();
    for (id, before) in &from.allocations {
        let change = match to.allocations.get(id) {
            None => Change::Removed,
            Some(after) if before != after => Change::Attribute {
                before: *before,
                after: *after,
            },
            _ => continue,
        };
        changes.insert(id, change);
    }
    for id in to.allocations.keys() {
        if !from.allocations.contains_key(id) {
            changes.insert(id, Change::Added);
        }
    }
    Ok(changes
        .into_iter()
        .map(|(id, change)| Row {
            id: id.clone(),
            name: names
                .get(id.as_str())
                .filter(|n| !n.is_empty())
                .map(|n| (*n).to_owned()),
            change,
        })
        .collect())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn exact_delta_preserves_unknown_and_rejects_mixed_pins() {
        let tree = Tree {
            class_ascendancies: Default::default(),
            nodes: vec![],
            edges: vec![],
        };
        let build = |allocations| Snapshot {
            class: "Witch".into(),
            revision: "pinned".into(),
            allocations: BTreeMap::from(allocations),
        };
        let from = build([("1".into(), Some(Attribute::Strength)), ("2".into(), None)]);
        let mut to = build([("1".into(), None), ("3".into(), None)]);
        let out = compare(&tree, &from, &to).unwrap();
        assert_eq!(
            out.iter().map(|r| r.id.as_str()).collect::<Vec<_>>(),
            ["1", "2", "3"]
        );
        assert!(out.iter().all(|r| r.name.is_none()));
        assert_eq!(
            out[0].change,
            Change::Attribute {
                before: Some(Attribute::Strength),
                after: None
            }
        );
        assert_eq!(out[1].change, Change::Removed);
        assert_eq!(out[2].change, Change::Added);
        to.revision = "other".into();
        assert!(compare(&tree, &from, &to).is_err());
    }
}
