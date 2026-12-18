//! Exact static remnant evidence. Never used to apply combat effects.

use serde::Deserialize;
use std::{collections::BTreeMap, sync::LazyLock};

#[derive(Deserialize)]
struct Index {
    active: Catalog,
    support: Catalog,
}

#[derive(Deserialize)]
struct Catalog {
    actions: Vec<Action>,
}

#[derive(Deserialize)]
pub struct Action {
    pub gem_id: String,
    pub action_id: String,
    pub name: String,
    pub types: Vec<String>,
    pub always: Vec<String>,
    pub ranked_matching_stat_sets: BTreeMap<u64, Vec<StatSet>>,
    pub support_rules: Rules,
}

#[derive(Deserialize)]
pub struct StatSet {
    pub set: String,
    pub lines: Vec<String>,
}

#[derive(Deserialize)]
pub struct Rules {
    #[serde(default)]
    pub allowed_types: Vec<String>,
    #[serde(default)]
    pub excluded_types: Vec<String>,
}

static EVIDENCE: LazyLock<Index> = LazyLock::new(|| {
    serde_json::from_str(include_str!("../../../docs/evidence/remnants-1.0.0.4.json"))
        .expect("checked static remnant evidence")
});

pub fn active_actions() -> &'static [Action] {
    &EVIDENCE.active.actions
}

pub fn support_actions() -> &'static [Action] {
    &EVIDENCE.support.actions
}
