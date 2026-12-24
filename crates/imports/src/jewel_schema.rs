//! Official GGG character-API jewel schema (developer docs: `object
//! ItemJewelData`, `object PassiveGroup`, `object PassiveNode`, and the
//! Character `passives→jewel_data` dictionary keyed by the `x` property of
//! the jewels array).
//!
//! Verified scope notes (2026-12-24, docs pinned in
//! coordination/.../docs-extracts/game-docs-text.txt):
//! - `.build` (Build Planner v1) carries NO jewel field — Build =
//!   name/author/link/description/ascendancy/passives/skills/inventory_slots
//!   and BuildInventorySlot has no jewel data. Jewel enrichment therefore
//!   belongs to the P2 character import, NOT the .build exporter.
//! - The tree-file group format (staged official `Default.min.json`:
//!   `{flag, passives[{connections,hash,position_clockwise,radius,splines}],
//!   x, y}`) is NOT this schema. Jewel subgraphs only appear in character
//!   responses, so real-data conformance testing starts with P2; these types
//!   are the P2-ready parse layer, tested against the documented shapes
//!   (synthetic, labelled).
//!
//! Documented invariants enforced fail-closed:
//! - `isKeystone`/`isNotable`/`isMastery`/`isBlighted`/`isTattoo`/`isProxy`/
//!   `isJewelSocket`/`isAscendancyStart`/`isMultipleChoice*`: "always true if
//!   present" — a present `false` is a schema violation, not data.
//! - `recipe` strings must be one of the docs' fourteen oil names.
//! - Unknown keys are ALLOWED (forward compatibility); every documented
//!   violation is collected, not just the first.

use std::collections::BTreeMap;

use serde_json::{Map, Value};

/// The docs' complete oil list for PassiveNode `recipe`.
pub const OILS: [&str; 14] = [
    "ClearOil",
    "SepiaOil",
    "AmberOil",
    "VerdantOil",
    "TealOil",
    "AzureOil",
    "IndigoOil",
    "VioletOil",
    "CrimsonOil",
    "BlackOil",
    "OpalescentOil",
    "SilverOil",
    "GoldenOil",
    "PrismaticOil",
];

/// Official character-API jewel data (docs: `object ItemJewelData`).
#[derive(Clone, Debug, PartialEq)]
pub struct ItemJewelData {
    /// Docs key `type` (a string; the docs enumerate no values).
    pub jewel_type: String,
    pub radius: Option<u32>,
    /// Docs key `radiusMin`.
    pub radius_min: Option<u32>,
    /// Docs key `radiusVisual`.
    pub radius_visual: Option<String>,
    /// Docs: "only present on cluster jewels".
    pub subgraph: Option<JewelSubgraph>,
}

/// `ItemJewelData.subgraph` — dictionaries keyed by string ids (docs).
#[derive(Clone, Debug, PartialEq)]
pub struct JewelSubgraph {
    /// Docs: dictionary of PassiveGroup; key = string group id.
    pub groups: BTreeMap<String, PassiveGroup>,
    /// Docs: dictionary of PassiveNode; key = string node identifier.
    pub nodes: BTreeMap<String, PassiveNode>,
}

/// Official character-API passive group (docs: `object PassiveGroup`).
#[derive(Clone, Debug, PartialEq)]
pub struct PassiveGroup {
    pub x: f64,
    pub y: f64,
    pub orbits: Vec<u32>,
    /// Docs: "always true if present".
    pub is_proxy: Option<bool>,
    /// Docs: identifier of the placeholder node.
    pub proxy: Option<String>,
    /// Docs: the node identifiers associated with this group (required).
    pub nodes: Vec<String>,
}

/// Official character-API passive node (docs: `object PassiveNode`).
/// Every documented field is optional; presence is type-checked.
#[derive(Clone, Debug, PartialEq, Default)]
pub struct PassiveNode {
    pub skill: Option<u32>,
    pub name: Option<String>,
    pub icon: Option<String>,
    pub is_keystone: Option<bool>,
    pub is_notable: Option<bool>,
    pub is_mastery: Option<bool>,
    pub inactive_icon: Option<String>,
    pub active_icon: Option<String>,
    pub active_effect_image: Option<String>,
    pub mastery_effects: Option<Vec<MasteryEffect>>,
    pub is_blighted: Option<bool>,
    pub is_tattoo: Option<bool>,
    pub is_proxy: Option<bool>,
    pub is_jewel_socket: Option<bool>,
    pub expansion_jewel: Option<ExpansionJewel>,
    pub recipe: Option<Vec<String>>,
    pub granted_strength: Option<u32>,
    pub granted_dexterity: Option<u32>,
    pub granted_intelligence: Option<u32>,
    pub ascendancy_name: Option<String>,
    pub is_ascendancy_start: Option<bool>,
    pub is_multiple_choice_variant: Option<bool>,
    pub variant_effects: Option<Vec<MasteryEffect>>,
    pub is_multiple_choice: Option<bool>,
    pub is_multiple_choice_option: Option<bool>,
    pub granted_passive_points: Option<u32>,
    pub stats: Option<Vec<String>>,
    pub reminder_text: Option<Vec<String>>,
    pub flavour_text: Option<Vec<String>>,
    pub class_start_index: Option<u32>,
    /// Docs: the key value to look up in the groups table.
    pub group: Option<String>,
    pub orbit: Option<u32>,
}

/// `masteryEffects` / `variantEffects` entries (docs).
#[derive(Clone, Debug, PartialEq)]
pub struct MasteryEffect {
    pub effect: u32,
    pub stats: Vec<String>,
    pub reminder_text: Option<Vec<String>>,
}

/// `expansionJewel` (docs: cluster jewel information).
#[derive(Clone, Debug, PartialEq, Default)]
pub struct ExpansionJewel {
    pub size: Option<u32>,
    pub index: Option<u32>,
    /// Docs: the proxy node identifier.
    pub proxy: Option<u32>,
    /// Docs: the parent node identifier.
    pub parent: Option<u32>,
}

fn opt_str(o: &Map<String, Value>, key: &str, errors: &mut Vec<String>) -> Option<String> {
    match o.get(key) {
        None | Some(Value::Null) => None,
        Some(Value::String(s)) => Some(s.clone()),
        Some(_) => {
            errors.push(format!("{key} must be a string when present"));
            None
        }
    }
}

fn opt_u32(o: &Map<String, Value>, key: &str, errors: &mut Vec<String>) -> Option<u32> {
    match o.get(key) {
        None | Some(Value::Null) => None,
        Some(v) if v.as_u64().is_some_and(|n| n <= u32::MAX as u64) => {
            Some(v.as_u64().unwrap() as u32)
        }
        Some(_) => {
            errors.push(format!("{key} must be a uint when present"));
            None
        }
    }
}

/// "always true if present" fields: absent -> None, true -> Some(true),
/// false or non-bool -> violation.
fn opt_true_bool(o: &Map<String, Value>, key: &str, errors: &mut Vec<String>) -> Option<bool> {
    match o.get(key) {
        None | Some(Value::Null) => None,
        Some(Value::Bool(true)) => Some(true),
        Some(Value::Bool(false)) => {
            errors.push(format!(
                "{key} is always true if present — false is a schema violation"
            ));
            None
        }
        Some(_) => {
            errors.push(format!("{key} must be a boolean when present"));
            None
        }
    }
}

fn opt_str_array(
    o: &Map<String, Value>,
    key: &str,
    errors: &mut Vec<String>,
) -> Option<Vec<String>> {
    match o.get(key) {
        None | Some(Value::Null) => None,
        Some(Value::Array(a)) => {
            let mut out = Vec::with_capacity(a.len());
            for (i, v) in a.iter().enumerate() {
                match v {
                    Value::String(s) => out.push(s.clone()),
                    _ => errors.push(format!("{key}[{i}] must be a string")),
                }
            }
            Some(out)
        }
        Some(_) => {
            errors.push(format!("{key} must be an array of string when present"));
            None
        }
    }
}

fn parse_effect(v: &Value, path: &str, errors: &mut Vec<String>) -> Option<MasteryEffect> {
    let Some(o) = v.as_object() else {
        errors.push(format!("{path} must be an object"));
        return None;
    };
    let effect = match o.get("effect").and_then(Value::as_u64) {
        Some(n) if n <= u32::MAX as u64 => n as u32,
        _ => {
            errors.push(format!("{path}.effect must be a uint"));
            0
        }
    };
    let stats = match o.get("stats").and_then(Value::as_array) {
        Some(a) => {
            let mut out = Vec::with_capacity(a.len());
            for (i, s) in a.iter().enumerate() {
                match s {
                    Value::String(s) => out.push(s.clone()),
                    _ => errors.push(format!("{path}.stats[{i}] must be a string")),
                }
            }
            out
        }
        None => {
            errors.push(format!("{path}.stats is required (array of string)"));
            Vec::new()
        }
    };
    Some(MasteryEffect {
        effect,
        stats,
        reminder_text: opt_str_array(o, "reminderText", errors),
    })
}

/// Parse one `object PassiveNode` (docs). Fail-closed: all violations are
/// collected; unknown keys are allowed.
pub fn parse_passive_node(v: &Value) -> Result<PassiveNode, String> {
    let Some(o) = v.as_object() else {
        return Err("passive node must be a JSON object".to_owned());
    };
    let mut errors = Vec::new();
    let node = PassiveNode {
        skill: opt_u32(o, "skill", &mut errors),
        name: opt_str(o, "name", &mut errors),
        icon: opt_str(o, "icon", &mut errors),
        is_keystone: opt_true_bool(o, "isKeystone", &mut errors),
        is_notable: opt_true_bool(o, "isNotable", &mut errors),
        is_mastery: opt_true_bool(o, "isMastery", &mut errors),
        inactive_icon: opt_str(o, "inactiveIcon", &mut errors),
        active_icon: opt_str(o, "activeIcon", &mut errors),
        active_effect_image: opt_str(o, "activeEffectImage", &mut errors),
        mastery_effects: match o.get("masteryEffects") {
            None | Some(Value::Null) => None,
            Some(Value::Array(a)) => {
                let mut out = Vec::with_capacity(a.len());
                for (i, e) in a.iter().enumerate() {
                    if let Some(m) = parse_effect(e, &format!("masteryEffects[{i}]"), &mut errors) {
                        out.push(m);
                    }
                }
                Some(out)
            }
            Some(_) => {
                errors.push("masteryEffects must be an array when present".to_owned());
                None
            }
        },
        is_blighted: opt_true_bool(o, "isBlighted", &mut errors),
        is_tattoo: opt_true_bool(o, "isTattoo", &mut errors),
        is_proxy: opt_true_bool(o, "isProxy", &mut errors),
        is_jewel_socket: opt_true_bool(o, "isJewelSocket", &mut errors),
        expansion_jewel: match o.get("expansionJewel") {
            None | Some(Value::Null) => None,
            Some(Value::Object(eo)) => Some(ExpansionJewel {
                size: opt_u32(eo, "size", &mut errors),
                index: opt_u32(eo, "index", &mut errors),
                proxy: opt_u32(eo, "proxy", &mut errors),
                parent: opt_u32(eo, "parent", &mut errors),
            }),
            Some(_) => {
                errors.push("expansionJewel must be an object when present".to_owned());
                None
            }
        },
        recipe: match opt_str_array(o, "recipe", &mut errors) {
            None => None,
            Some(r) => {
                for (i, oil) in r.iter().enumerate() {
                    if !OILS.contains(&oil.as_str()) {
                        errors.push(format!(
                            "recipe[{i}] must be one of the docs' oil names, got {oil:?}"
                        ));
                    }
                }
                Some(r)
            }
        },
        granted_strength: opt_u32(o, "grantedStrength", &mut errors),
        granted_dexterity: opt_u32(o, "grantedDexterity", &mut errors),
        granted_intelligence: opt_u32(o, "grantedIntelligence", &mut errors),
        ascendancy_name: opt_str(o, "ascendancyName", &mut errors),
        is_ascendancy_start: opt_true_bool(o, "isAscendancyStart", &mut errors),
        is_multiple_choice_variant: opt_true_bool(o, "isMultipleChoiceVariant", &mut errors),
        variant_effects: match o.get("variantEffects") {
            None | Some(Value::Null) => None,
            Some(Value::Array(a)) => {
                let mut out = Vec::with_capacity(a.len());
                for (i, e) in a.iter().enumerate() {
                    if let Some(m) = parse_effect(e, &format!("variantEffects[{i}]"), &mut errors) {
                        out.push(m);
                    }
                }
                Some(out)
            }
            Some(_) => {
                errors.push("variantEffects must be an array when present".to_owned());
                None
            }
        },
        is_multiple_choice: opt_true_bool(o, "isMultipleChoice", &mut errors),
        is_multiple_choice_option: opt_true_bool(o, "isMultipleChoiceOption", &mut errors),
        granted_passive_points: opt_u32(o, "grantedPassivePoints", &mut errors),
        stats: opt_str_array(o, "stats", &mut errors),
        reminder_text: opt_str_array(o, "reminderText", &mut errors),
        flavour_text: opt_str_array(o, "flavourText", &mut errors),
        class_start_index: opt_u32(o, "classStartIndex", &mut errors),
        group: opt_str(o, "group", &mut errors),
        orbit: opt_u32(o, "orbit", &mut errors),
    };
    if errors.is_empty() {
        Ok(node)
    } else {
        Err(errors.join("; "))
    }
}

/// Parse one `object PassiveGroup` (docs). `x`/`y`/`orbits`/`nodes` are
/// required; fail-closed on every violation.
pub fn parse_passive_group(v: &Value) -> Result<PassiveGroup, String> {
    let Some(o) = v.as_object() else {
        return Err("passive group must be a JSON object".to_owned());
    };
    let mut errors = Vec::new();
    let float_field = |key: &str, errors: &mut Vec<String>| -> Option<f64> {
        match o.get(key) {
            Some(v) if v.as_f64().is_some() => v.as_f64(),
            Some(_) => {
                errors.push(format!("{key} must be a float"));
                None
            }
            None => {
                errors.push(format!("{key} is required"));
                None
            }
        }
    };
    let x = float_field("x", &mut errors);
    let y = float_field("y", &mut errors);
    let orbits = match o.get("orbits") {
        Some(Value::Array(a)) => {
            let mut out = Vec::with_capacity(a.len());
            for (i, v) in a.iter().enumerate() {
                match v.as_u64() {
                    Some(n) if n <= u32::MAX as u64 => out.push(n as u32),
                    _ => errors.push(format!("orbits[{i}] must be a uint")),
                }
            }
            out
        }
        Some(_) => {
            errors.push("orbits is required (array of uint)".to_owned());
            Vec::new()
        }
        None => {
            errors.push("orbits is required (array of uint)".to_owned());
            Vec::new()
        }
    };
    let nodes = match opt_str_array(o, "nodes", &mut errors) {
        Some(n) => n,
        None => {
            errors.push("nodes is required (array of string)".to_owned());
            Vec::new()
        }
    };
    let group = PassiveGroup {
        x: x.unwrap_or(0.0),
        y: y.unwrap_or(0.0),
        orbits,
        is_proxy: opt_true_bool(o, "isProxy", &mut errors),
        proxy: opt_str(o, "proxy", &mut errors),
        nodes,
    };
    if errors.is_empty() {
        Ok(group)
    } else {
        Err(errors.join("; "))
    }
}

/// Parse one `object ItemJewelData` (docs). `type` is required; `subgraph`
/// (cluster jewels only) carries required `groups`/`nodes` dictionaries.
pub fn parse_item_jewel_data(v: &Value) -> Result<ItemJewelData, String> {
    let Some(o) = v.as_object() else {
        return Err("jewel data must be a JSON object".to_owned());
    };
    let mut errors = Vec::new();
    let jewel_type = match o.get("type") {
        Some(Value::String(s)) if !s.trim().is_empty() => s.clone(),
        Some(Value::String(_)) => {
            errors.push("type must be a non-empty string".to_owned());
            String::new()
        }
        Some(_) => {
            errors.push("type is required (string)".to_owned());
            String::new()
        }
        None => {
            errors.push("type is required (string)".to_owned());
            String::new()
        }
    };
    let subgraph = match o.get("subgraph") {
        None | Some(Value::Null) => None,
        Some(Value::Object(so)) => {
            let mut groups = BTreeMap::new();
            let mut nodes = BTreeMap::new();
            match so.get("groups") {
                Some(Value::Object(dict)) => {
                    for (key, value) in dict {
                        match parse_passive_group(value) {
                            Ok(g) => {
                                groups.insert(key.clone(), g);
                            }
                            Err(e) => errors.push(format!("subgraph.groups[{key}]: {e}")),
                        }
                    }
                }
                Some(_) => errors.push("subgraph.groups must be an object".to_owned()),
                None => errors.push("subgraph.groups is required".to_owned()),
            }
            match so.get("nodes") {
                Some(Value::Object(dict)) => {
                    for (key, value) in dict {
                        match parse_passive_node(value) {
                            Ok(n) => {
                                nodes.insert(key.clone(), n);
                            }
                            Err(e) => errors.push(format!("subgraph.nodes[{key}]: {e}")),
                        }
                    }
                }
                Some(_) => errors.push("subgraph.nodes must be an object".to_owned()),
                None => errors.push("subgraph.nodes is required".to_owned()),
            }
            Some(JewelSubgraph { groups, nodes })
        }
        Some(_) => {
            errors.push("subgraph must be an object when present".to_owned());
            None
        }
    };
    let jewel = ItemJewelData {
        jewel_type,
        radius: opt_u32(o, "radius", &mut errors),
        radius_min: opt_u32(o, "radiusMin", &mut errors),
        radius_visual: opt_str(o, "radiusVisual", &mut errors),
        subgraph,
    };
    if errors.is_empty() {
        Ok(jewel)
    } else {
        Err(errors.join("; "))
    }
}

/// Parse a Character `passives→jewel_data` dictionary: ItemJewelData values
/// keyed by the string `x` property of the jewels array (docs). Fail-closed
/// per entry with keyed error paths.
pub fn parse_jewel_data_map(v: &Value) -> Result<BTreeMap<String, ItemJewelData>, String> {
    let Some(o) = v.as_object() else {
        return Err("jewel_data must be a JSON object (dictionary)".to_owned());
    };
    let mut out = BTreeMap::new();
    let mut errors = Vec::new();
    for (key, value) in o {
        match parse_item_jewel_data(value) {
            Ok(jewel) => {
                out.insert(key.clone(), jewel);
            }
            Err(e) => errors.push(format!("jewel_data[{key}]: {e}")),
        }
    }
    if errors.is_empty() {
        Ok(out)
    } else {
        Err(errors.join("; "))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    // Synthetic (labelled): shapes follow the docs verbatim (ItemJewelData /
    // PassiveGroup / PassiveNode / jewel_data); real character data only
    // exists behind P2 auth, so conformance against live payloads starts there.

    fn cluster_jewel() -> Value {
        json!({
            "type": "Medium",
            "radius": 4,
            "radiusMin": 2,
            "radiusVisual": "Art/2DArt/UIImages/InGame/ClusterJewel/Medium.png",
            "subgraph": {
                "groups": {
                    "g1": {"x": 12.5, "y": -3.0, "orbits": [1, 2], "nodes": ["n1", "n2"]}
                },
                "nodes": {
                    "n1": {"skill": 4739, "name": "Test Notable", "isNotable": true,
                           "stats": ["10% increased Damage"], "group": "g1", "orbit": 1},
                    "n2": {"isMastery": true,
                           "masteryEffects": [{"effect": 59013, "stats": ["+1 to Level"],
                                               "reminderText": ["Reminder"]}],
                           "recipe": ["AmberOil", "SilverOil"],
                           "expansionJewel": {"size": 2, "index": 0, "proxy": 7, "parent": 3}}
                }
            }
        })
    }

    #[test]
    fn documented_cluster_jewel_parses_completely() {
        let jewel = parse_item_jewel_data(&cluster_jewel()).unwrap();
        assert_eq!(jewel.jewel_type, "Medium");
        assert_eq!(jewel.radius, Some(4));
        assert_eq!(jewel.radius_min, Some(2));
        let sub = jewel.subgraph.unwrap();
        assert_eq!(sub.groups.len(), 1);
        let g = &sub.groups["g1"];
        assert_eq!(g.x, 12.5);
        assert_eq!(g.y, -3.0);
        assert_eq!(g.orbits, vec![1, 2]);
        assert_eq!(g.nodes, vec!["n1", "n2"]);
        assert_eq!(sub.nodes.len(), 2);
        let n1 = &sub.nodes["n1"];
        assert_eq!(n1.skill, Some(4739));
        assert_eq!(n1.is_notable, Some(true));
        assert_eq!(n1.group.as_deref(), Some("g1"));
        let n2 = &sub.nodes["n2"];
        assert_eq!(n2.is_mastery, Some(true));
        let effects = n2.mastery_effects.as_ref().unwrap();
        assert_eq!(effects[0].effect, 59013);
        assert_eq!(effects[0].reminder_text.as_ref().unwrap()[0], "Reminder");
        assert_eq!(
            n2.recipe.as_ref().unwrap(),
            &vec!["AmberOil".to_owned(), "SilverOil".to_owned()]
        );
        let ej = n2.expansion_jewel.as_ref().unwrap();
        assert_eq!(
            (ej.size, ej.index, ej.proxy, ej.parent),
            (Some(2), Some(0), Some(7), Some(3))
        );
    }

    #[test]
    fn plain_jewel_without_subgraph_parses() {
        let jewel = parse_item_jewel_data(&json!({"type": "Small"})).unwrap();
        assert_eq!(jewel.jewel_type, "Small");
        assert!(jewel.subgraph.is_none() && jewel.radius.is_none());
    }

    #[test]
    fn jewel_data_map_parses_keyed_by_x_property() {
        let map = json!({
            "100.5": {"type": "Small"},
            "250.25": {"type": "Medium", "radius": 3}
        });
        let parsed = parse_jewel_data_map(&map).unwrap();
        assert_eq!(parsed.len(), 2);
        assert_eq!(parsed["100.5"].jewel_type, "Small");
        assert_eq!(parsed["250.25"].radius, Some(3));
        // A bad entry fails the whole map with its key path (fail-closed).
        let bad = json!({"100.5": {"type": 5}});
        let err = parse_jewel_data_map(&bad).unwrap_err();
        assert!(err.contains("jewel_data[100.5]"), "{err}");
    }

    #[test]
    fn parsing_fails_closed_on_documented_invariants() {
        // "always true if present" — false is a violation.
        let err = parse_passive_node(&json!({"isNotable": false})).unwrap_err();
        assert!(err.contains("always true if present"), "{err}");
        // Oil enum enforced.
        let err = parse_passive_node(&json!({"recipe": ["GreenOil"]})).unwrap_err();
        assert!(err.contains("oil names"), "{err}");
        // masteryEffects entry requires effect + stats.
        let err = parse_passive_node(&json!({"masteryEffects": [{"stats": []}]})).unwrap_err();
        assert!(err.contains("effect"), "{err}");
        // PassiveGroup required fields.
        let err = parse_passive_group(&json!({"x": 1.0})).unwrap_err();
        assert!(err.contains("y is required"), "{err}");
        assert!(err.contains("orbits is required"), "{err}");
        assert!(err.contains("nodes is required"), "{err}");
        // ItemJewelData type required; subgraph dictionaries required.
        assert!(parse_item_jewel_data(&json!({"radius": 2})).is_err());
        let err = parse_item_jewel_data(&json!({"type": "X", "subgraph": {}})).unwrap_err();
        assert!(err.contains("groups is required"), "{err}");
        assert!(err.contains("nodes is required"), "{err}");
        // Non-objects.
        assert!(parse_item_jewel_data(&json!([])).is_err());
        assert!(parse_passive_node(&json!("x")).is_err());
        assert!(parse_jewel_data_map(&json!([])).is_err());
    }

    #[test]
    fn unknown_keys_are_allowed_for_forward_compatibility() {
        let node = parse_passive_node(&json!({"name": "X", "futureField": {"a": 1}})).unwrap();
        assert_eq!(node.name.as_deref(), Some("X"));
    }
}
