//! Versioned exact hand restrictions from official glossary and item-class
//! evidence. Old derived records remain immutable. A changed definition is
//! not interpreted heuristically; the affected pairing is unavailable.
use crate::{Module, source_items::SourceItems};
use serde_json::{Value, json};
use std::collections::BTreeMap;

const RULES: &[(&str, &str, &str)] = &[
    (
        "Flail",
        "Flails cannot be [DualWield|Dual Wielded].",
        "noDualWield",
    ),
    (
        "Spear",
        "Spears cannot be [DualWield|Dual Wielded].",
        "noDualWield",
    ),
    (
        "Claw",
        "Claws can be [DualWield|Dual Wielded] with another Claw, but cannot be combined with other equipped items in the off hand.",
        "onlyClaw",
    ),
];

fn proof(tables: &BTreeMap<String, Value>, class: &str, sentence: &str) -> bool {
    let Some(keywords) = tables.get("keywords.min.json") else {
        return false;
    };
    let Some(classes) = tables
        .get("raw-tables/ItemClasses.min.json")
        .and_then(Value::as_array)
    else {
        return false;
    };
    let Some(wieldables) = tables
        .get("raw-tables/WieldableClasses.min.json")
        .and_then(Value::as_array)
    else {
        return false;
    };
    let mut rows = classes.iter().filter(|row| row["Id"] == class);
    if rows.next().is_none() || rows.next().is_some() {
        return false;
    }
    let mut rows = wieldables.iter().filter(|row| {
        row["ItemClass"]["TableName"] == "ItemClasses" && row["ItemClass"]["Id"] == class
    });
    if rows.next().is_none_or(|row| row["TwoWeaponSlots"] != false) || rows.next().is_some() {
        return false;
    }
    let Some(definition) = keywords[class]["definition"].as_str() else {
        return false;
    };
    // Require the entire exact first-paragraph rule, not a keyword/name match.
    // The sentence must end the paragraph; no changed qualifications allowed.
    definition
        .split("\r\n\r\n")
        .next()
        .is_some_and(|p| p.ends_with(sentence) && p.contains("[One-Handed] [Melee]"))
}

pub(crate) fn apply(items: &mut SourceItems, tables: &BTreeMap<String, Value>) -> usize {
    let policies=RULES.iter().map(|&(class,sentence,rule)| {
        let detail=if proof(tables,class,sentence) {
            json!({"schema":1,"class":class,"rule":rule,"source":"official keyword glossary and exact ItemClasses/WieldableClasses"})
        }else{
            json!({"schema":1,"class":class,"rule":"unverified"})
        };
        (class,detail)
    }).collect::<BTreeMap<_,_>>();
    let mut count = 0;
    for row in items
        .rows
        .values_mut()
        .filter(|row| row.module == Module::Bases && row.detail["state"] == "released")
    {
        if let Some(policy) = row.detail["sourceClass"]
            .as_str()
            .and_then(|class| policies.get(class))
        {
            row.detail["sourceHandPolicy"] = policy.clone();
            count += 1;
        }
    }
    count
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn exact_clause_and_raw_class_required() {
        let (class, sentence, _) = RULES[2];
        let mut t = BTreeMap::from([
            (
                "keywords.min.json".into(),
                json!({class:{"definition":format!("Claws are [One-Handed] [Melee] weapons. {sentence}\r\n\r\nOther text.")}}),
            ),
            (
                "raw-tables/ItemClasses.min.json".into(),
                json!([{"Id":class}]),
            ),
            (
                "raw-tables/WieldableClasses.min.json".into(),
                json!([{"ItemClass":{"TableName":"ItemClasses","Id":class},"TwoWeaponSlots":false}]),
            ),
        ]);
        assert!(proof(&t, class, sentence));
        t.get_mut("keywords.min.json").unwrap()[class]["definition"] = json!(format!(
            "[One-Handed] [Melee]. {sentence} Except for shields."
        ));
        assert!(!proof(&t, class, sentence));
        t.get_mut("keywords.min.json").unwrap()[class]["definition"] =
            json!(format!("[One-Handed] [Melee]. {sentence}"));
        t.get_mut("raw-tables/WieldableClasses.min.json").unwrap()[0]["TwoWeaponSlots"] =
            json!(true);
        assert!(!proof(&t, class, sentence));
    }
}
