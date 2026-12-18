//! Exact ordinary socket resources verified against the pinned 1.0.0.4
//! native augment rows (their checksums live in seed-row-fingerprints.json).
//! Numeric effects are checked metadata, not parsed from tooltip text.
//! Selecting a target, maintaining per-set limits, and proving an occupied
//! ordinary socket are the caller's responsibility.
use super::{AUGMENT_PREFIX, plain};
use serde_json::Value;

#[derive(Clone, Copy)]
pub(super) struct Effect {
    pub key: &'static str,
    pub label: &'static str,
    pub amount: i64,
    pub local: bool,
    pub required_level: u8,
}

struct Row {
    id: &'static str,
    required: Option<u8>,
    scope: &'static str,
    kind: &'static str,
    limited: bool,
    key: &'static str,
    label: &'static str,
    amount: i64,
    local: bool,
}

const MANA: &str = "mana_regeneration_rate_+%";
const MINION: &str = "reservation_efficiency_+%_of_minion_skills";

const fn mana(
    id: &'static str,
    required: Option<u8>,
    scope: &'static str,
    label: &'static str,
    amount: i64,
) -> Row {
    Row {
        id,
        required,
        scope,
        kind: "Rune",
        limited: false,
        key: MANA,
        label,
        amount,
        local: false,
    }
}
const ARMOUR: &str = "Armour";
const CASTER: &str = "Wand or Staff";
const ROWS: &[Row] = &[
    mana(
        "RuneManaRecoveryLesser",
        None,
        ARMOUR,
        "12% increased Mana Regeneration Rate",
        12,
    ),
    mana(
        "RuneManaRecoveryLesser",
        None,
        CASTER,
        "20% increased Mana Regeneration Rate",
        20,
    ),
    mana(
        "RuneManaRecovery",
        Some(15),
        ARMOUR,
        "15% increased Mana Regeneration Rate",
        15,
    ),
    mana(
        "RuneManaRecovery",
        Some(15),
        CASTER,
        "25% increased Mana Regeneration Rate",
        25,
    ),
    mana(
        "RuneManaRecoveryGreater",
        Some(30),
        ARMOUR,
        "18% increased Mana Regeneration Rate",
        18,
    ),
    mana(
        "RuneManaRecoveryGreater",
        Some(30),
        CASTER,
        "30% increased Mana Regeneration Rate",
        30,
    ),
    mana(
        "RuneManaRecoveryPerfect",
        Some(50),
        ARMOUR,
        "21% increased Mana Regeneration Rate",
        21,
    ),
    mana(
        "RuneManaRecoveryPerfect",
        Some(50),
        CASTER,
        "35% increased Mana Regeneration Rate",
        35,
    ),
    Row {
        id: "TalismanSpecial7",
        required: Some(50),
        scope: "Helmets",
        kind: "Idol",
        limited: true,
        key: MINION,
        label: "8% increased Reservation Efficiency of Minion Skills",
        amount: 8,
        local: false,
    },
    Row {
        id: "TalismanRabbit",
        required: None,
        scope: "Sceptres",
        kind: "Idol",
        limited: true,
        key: "local_spirit_+%",
        label: "15% increased Spirit",
        amount: 15,
        local: true,
    },
];

pub(super) fn checked(entry: &catalog::Entry, record: &Value, target: &Value) -> Option<Effect> {
    let identity = entry.id.strip_prefix(AUGMENT_PREFIX)?;
    let augment = &record["augment"];
    let scope = target["target"].as_str().or_else(|| {
        let scopes = target["target"].as_array()?;
        if scopes.len() != 1 {
            return None;
        }
        scopes[0].as_str()
    })?;
    let row = ROWS
        .iter()
        .find(|row| row.id == identity && scope == row.scope)?;
    let [typed] = target["stats"].as_array()?.as_slice() else {
        return None;
    };
    let [line] = target["stat_text"].as_array()?.as_slice() else {
        return None;
    };
    if record["state"] != "released"
        || augment["type_id"] != row.kind
        || augment["required_level"].as_u64() != row.required.map(u64::from)
        || (row.limited && augment["limit"] != "1")
        || (!row.limited && !augment["limit"].is_null())
        || typed["id"] != row.key
        || typed["local"] != row.local
        || plain(line.as_str()?) != row.label
    {
        return None;
    }
    Some(Effect {
        key: row.key,
        label: row.label,
        amount: row.amount,
        local: row.local,
        // Some released rows have no augment level gate; character level
        // itself must still be recorded before any projection.
        required_level: row.required.unwrap_or(1),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    use std::collections::BTreeMap;

    #[test]
    fn resource_table_matches_every_pinned_numeric_and_typed_source_row() {
        let root = catalog::default_release();
        let data = catalog::recorded_augments(&root)
            .unwrap()
            .into_iter()
            .map(|r| (r.id.clone(), r))
            .collect::<BTreeMap<_, _>>();
        for row in ROWS {
            let item = &data[&format!("{AUGMENT_PREFIX}{}", row.id)];
            let recorded: Value = serde_json::from_str(&item.detail).unwrap();
            let effects = recorded["augment"]["categories"].as_object().unwrap();
            let target = effects
                .values()
                .find(|candidate| {
                    candidate["target"] == row.scope || candidate["target"] == json!([row.scope])
                })
                .unwrap();
            let found = checked(item, &recorded, target).unwrap();
            assert_eq!(found.label, row.label);
            assert_eq!(found.amount, row.amount);
            assert_eq!(found.key, row.key);
            assert_eq!(found.local, row.local);
            assert_eq!(found.required_level, row.required.unwrap_or(1));
            let mut local = target.clone();
            local["stats"][0]["local"] = json!(!row.local);
            assert!(checked(item, &recorded, &local).is_none());
            let mut prose_only = target.clone();
            prose_only["stats"] = json!([]);
            assert!(checked(item, &recorded, &prose_only).is_none());
            let mut different_magnitude = target.clone();
            different_magnitude["stat_text"][0] = json!("99% increased Mana Regeneration Rate");
            assert!(checked(item, &recorded, &different_magnitude).is_none());
        }
    }
}
