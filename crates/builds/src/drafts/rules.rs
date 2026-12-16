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
