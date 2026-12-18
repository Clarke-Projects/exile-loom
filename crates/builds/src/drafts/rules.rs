//! Pinned active/effect tags and PoB support families. Passing this tag
//! gate proves socket eligibility on the recorded base gem, not damage scope.
use serde_json::Value;
use std::{collections::BTreeSet, sync::LazyLock};
static DATA: LazyLock<Value> = LazyLock::new(|| {
    serde_json::from_str(include_str!(
        "../../../../assets/preview/gem-layout-rules.json"
    ))
    .expect("pinned gem layout rules")
});
pub fn row(id: &str) -> Option<&'static Value> {
    let out = &DATA["rows"][id];
    out.is_object().then_some(out)
}
/// The 1.0.0c notes explicitly grant this one support to these two exact
/// pinned skill IDs. Do not propagate a new tag to unrelated support rules.
const CASCADE_100C_SKILLS: [&str; 2] = [
    "Metadata/Items/Gem/SkillGemLivingBombPlayer",
    "Metadata/Items/Gem/SkillGemAbyssalLivingBomb", // Untether
];
const SPELL_CASCADE: &str = "Metadata/Items/Gem/SupportGemSpellCascade";
fn reviewed_spell_cascade(skill: &Value, support: &Value) -> bool {
    // Official 1.0.0c: https://pathofexile2.com/en/community/post/12865
    row(SPELL_CASCADE).is_some_and(|known| std::ptr::eq(support, known))
        && CASCADE_100C_SKILLS
            .iter()
            .any(|id| row(id).is_some_and(|known| std::ptr::eq(skill, known)))
}
pub fn families(id: &str) -> Vec<String> {
    row(id)
        .and_then(|v| v["f"].as_array())
        .into_iter()
        .flatten()
        .filter_map(Value::as_str)
        .map(str::to_owned)
        .collect()
}
fn expression(seq: &Value, tags: &BTreeSet<&str>) -> Option<bool> {
    let parts = seq.as_array()?;
    if parts.len() > 80 {
        return None;
    }
    let mut stack = Vec::new();
    for token in parts {
        match token.as_str()? {
            "NOT" => {
                let v: bool = stack.pop()?;
                stack.push(!v);
            }
            op @ ("AND" | "OR" | "XOR") => {
                let (right, left) = (stack.pop()?, stack.pop()?);
                stack.push(match op {
                    "AND" => left && right,
                    "OR" => left || right,
                    _ => left != right,
                });
            }
            value => stack.push(tags.contains(value)),
        }
    }
    Some(stack.into_iter().any(|b| b))
}
fn active_row(detail: &Value) -> Option<&Value> {
    if detail["state"] != "released" {
        return None;
    }
    let mut list = detail["effects"]
        .as_array()?
        .iter()
        .filter(|row| row["types"].is_array());
    let one = list.next()?;
    list.next().is_none().then_some(one)
}

fn host_rule(parent: &Value) -> Option<(&Value, loadout::LinkedRole)> {
    use loadout::LinkedRole;
    if !active_row(parent)?["types"]
        .as_array()?
        .iter()
        .any(|tag| tag == "Meta")
    {
        return None;
    }
    let mut effects = parent["effects"]
        .as_array()?
        .iter()
        .filter_map(|row| row.get("supportRules").filter(|v| v.is_object()));
    let rule = effects.next()?;
    if effects.next().is_some() {
        return None;
    }
    let added = rule["added_types"].as_array()?;
    let role = match (
        added.iter().any(|t| t == "Triggered"),
        added
            .iter()
            .any(|t| t == "UsedByProxy" || t == "UsedByTotem"),
    ) {
        (true, false) => LinkedRole::Triggered,
        (false, true) => LinkedRole::Proxy,
        _ => return None,
    };
    Some((rule, role))
}

pub(crate) fn linked_skill_host(parent: &Value) -> Option<loadout::LinkedRole> {
    host_rule(parent).map(|(_, role)| role)
}

/// One unambiguous active host and one linking effect from the native data.
/// This authorizes one layer of skill sockets, not nested controllers or DPS.
pub(crate) fn linked_skill_role(parent: &Value, child: &Value) -> Option<loadout::LinkedRole> {
    let (rule, role) = host_rule(parent)?;
    let tags = active_row(child)?["types"]
        .as_array()?
        .iter()
        .map(Value::as_str)
        .collect::<Option<BTreeSet<_>>>()?;
    if [
        "Meta",
        "HasReservation",
        "InbuiltTrigger",
        "Triggered",
        "UsedByProxy",
        "UsedByTotem",
    ]
    .into_iter()
    .any(|tag| tags.contains(tag))
    {
        return None;
    }
    let allowed =
        !rule["allowed_types"].as_array()?.is_empty() && expression(&rule["allowed_types"], &tags)?;
    let blocked = expression(&rule["excluded_types"], &tags)?;
    (allowed && !blocked).then_some(role)
}

pub(crate) fn type_compatibility(skill: &Value, support: &Value) -> Option<bool> {
    if skill["refOnly"] == true || support["refOnly"] == true {
        return None;
    }
    let tags = skill["tags"]
        .as_array()?
        .iter()
        .map(Value::as_str)
        .collect::<Option<BTreeSet<_>>>()?;
    type_compatibility_for_tags(skill, support, &tags)
}
pub(crate) fn type_compatibility_for_tags(
    skill: &Value,
    support: &Value,
    tags: &BTreeSet<&str>,
) -> Option<bool> {
    type_compatibility_for_context(skill, support, tags, tags)
}
pub(crate) fn type_compatibility_for_context(
    skill: &Value,
    support: &Value,
    allowed_tags: &BTreeSet<&str>,
    excluded_tags: &BTreeSet<&str>,
) -> Option<bool> {
    if skill["refOnly"] == true || support["refOnly"] == true {
        return None;
    }
    if !excluded_tags.contains("SupportedByDemonMagus") && reviewed_spell_cascade(skill, support) {
        return Some(true);
    }
    let rule = &support["rule"];
    let allowed = rule["allowed_types"].as_array()?;
    let any = allowed.is_empty() || expression(&rule["allowed_types"], allowed_tags)?;
    let excluded = expression(&rule["excluded_types"], excluded_tags)?;
    let type_gate = any && !excluded && !(rule["onlyGem"] == true && skill["role"] == "item");
    // Active skills socketed into a Meta gem may use a different applicable
    // support context. Do not prohibit a possible child link by parent tags.
    if !type_gate && (skill["meta"] == true || skill["role"] == "companion") {
        None
    } else {
        Some(type_gate)
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn reviewed_100c_cascade_grants_do_not_broaden_other_pinned_rules() {
        use super::{CASCADE_100C_SKILLS, SPELL_CASCADE, row, type_compatibility};
        let cascade = row(SPELL_CASCADE).unwrap();
        for skill in CASCADE_100C_SKILLS {
            assert_eq!(type_compatibility(row(skill).unwrap(), cascade), Some(true));
        }
        use loadout::{Compatibility, Draft, Resolver};
        let root = catalog::default_release();
        let resolver = super::super::Catalog::new(&root);
        let support = resolver.gem(SPELL_CASCADE).unwrap();
        for skill in CASCADE_100C_SKILLS {
            assert_eq!(
                resolver.compatibility(&resolver.gem(skill).unwrap(), &support),
                Compatibility::Verified
            );
            let draft = Draft::default()
                .set_skill_group(0, skill, &resolver)
                .unwrap();
            assert!(draft.add_support(0, SPELL_CASCADE, &resolver).is_ok());
            assert!(crate::gem_picker::compatible_slot(
                skill,
                &[],
                SPELL_CASCADE
            ));
        }
        let unpatched = row("Metadata/Items/Gem/SkillGemEntangle").unwrap();
        assert_eq!(type_compatibility(unpatched, cascade), Some(false));
        let unrelated = row("Metadata/Items/Gems/SupportGemElementalArmy").unwrap();
        assert_eq!(
            type_compatibility(row(CASCADE_100C_SKILLS[0]).unwrap(), unrelated),
            Some(false)
        );
    }
    #[test]
    fn postfix_with_implicit_or() {
        let tags = ["Hit", "Spell"].into_iter().collect();
        let x = serde_json::json!(["Spell", "Hit", "AND", "Area"]);
        assert_eq!(super::expression(&x, &tags), Some(true));
        assert_eq!(
            super::expression(&serde_json::json!(["Hit", "NOT"]), &tags),
            Some(false)
        );
        assert_eq!(super::expression(&serde_json::json!(["AND"]), &tags), None);
    }
}
