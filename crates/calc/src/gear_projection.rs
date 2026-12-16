//! Rebuild audited item records from exact editable roll coordinates and checked ordinary runes.
use crate::socket_effects::{self, ConfirmedSockets, SocketState};
use serde_json::{Value, json};
use std::collections::{BTreeMap, BTreeSet};
use std::sync::LazyLock;

const RAW_SOCKET: &str = "socket_projection";
const APPLIED_SOCKET: &str = "_checked_socket_effect_projection";
type R<T> = Result<T, &'static str>;
static RULES: LazyLock<Value> = LazyLock::new(|| {
    serde_json::from_str(include_str!("../../../assets/preview/gear-roll-rules.json"))
        .expect("pinned item rules")
});

pub(super) struct VerifiedGear {
    pub items: Vec<Value>,
    pub changes: usize,
    pub sockets: Vec<socket_effects::Effect>,
}
fn source_items(v: &Value) -> R<&Vec<Value>> {
    v["items"].as_array().ok_or("Missing exact equipment")
}
fn roll_group(item: &Value, rule: &Value) -> R<Vec<i64>> {
    let a = item["stats"]
        .as_array()
        .ok_or("Malformed reviewed item stats")?;
    let ix = rule["stat_index"]
        .as_u64()
        .ok_or("Malformed pinned stat coordinate")? as usize;
    let fields = rule["fields"]
        .as_array()
        .ok_or("Malformed pinned roll fields")?;
    let mut out = Vec::with_capacity(fields.len());
    for (j, f) in fields.iter().enumerate() {
        let stat = a
            .get(ix + j)
            .filter(|r| r.as_array().is_some_and(|x| x.len() == 3))
            .ok_or("Missing exact reviewed gear stat coordinate")?;
        if stat[0] != f["id"] {
            return Err("Reviewed gear stat ID changed");
        }
        let n = stat[1]
            .as_i64()
            .ok_or("Reviewed gear roll must be an exact whole number")?;
        let lo = f["min"].as_i64().ok_or("Invalid pinned gear bound")?;
        let hi = f["max"].as_i64().ok_or("Invalid pinned gear bound")?;
        if !(lo..=hi).contains(&n) {
            return Err("Selected item roll is outside its pinned tier bounds");
        }
        out.push(n);
    }
    Ok(out)
}
fn write(item: &mut Value, rule: &Value, values: &[i64]) -> R<()> {
    let ix = rule["stat_index"]
        .as_u64()
        .ok_or("Malformed pinned stat coordinate")? as usize;
    let li = rule["line_index"]
        .as_u64()
        .ok_or("Malformed pinned tooltip coordinate")? as usize;
    let parts = rule["parts"]
        .as_array()
        .filter(|a| a.len() == values.len() + 1)
        .ok_or("Invalid pinned tooltip parts")?;
    let mut text = String::new();
    for (i, p) in parts.iter().enumerate() {
        text.push_str(p.as_str().ok_or("Invalid pinned tooltip part")?);
        if let Some(n) = values.get(i) {
            text.push_str(&n.to_string());
        }
    }
    let display = Value::String(text);
    let lines = item["lines"]
        .as_array_mut()
        .ok_or("Missing exact gear text")?;
    *lines
        .get_mut(li)
        .ok_or("Missing reviewed gear tooltip coordinate")? = display.clone();
    for (i, n) in values.iter().enumerate() {
        item["stats"][ix + i][1] = Value::from(*n);
        item["stats"][ix + i][2] = display.clone();
    }
    Ok(())
}
fn socket(slot: &str, id: &str, rune: &str) -> ConfirmedSockets {
    ConfirmedSockets {
        slot: slot.into(),
        item_id: id.into(),
        capacity: 1,
        sockets: vec![SocketState::Filled(rune.into())],
    }
}
fn saved(v: &Value) -> R<Vec<ConfirmedSockets>> {
    if v.as_object().is_none_or(|o| o.len() != 2) || v["schema"] != 1 {
        return Err("Malformed saved ordinary socket projection");
    }
    let rows = v["placements"]
        .as_array()
        .filter(|a| (1..=6).contains(&a.len()))
        .ok_or("Malformed saved ordinary socket placements")?;
    rows.iter()
        .map(|r| {
            if r.as_object().is_none_or(|m| m.len() != 3) {
                return Err("Malformed saved ordinary socket placement");
            }
            let get = |k: &str| {
                r[k].as_str()
                    .filter(|s| !s.is_empty() && s.len() <= 250)
                    .ok_or("Missing stable saved socket ID")
            };
            Ok(socket(get("slot")?, get("item")?, get("augment")?))
        })
        .collect()
}
fn infer_applied(v: &Value, raw: &Value) -> R<Vec<ConfirmedSockets>> {
    // A caller's marker is not authority. Match the single appended typed row against an
    // exact eligible native rune in the pinned catalog. Rebuild and compare the entire item
    // independently below so complete text, stat order/length, and metadata must agree.
    let pin = socket_effects::catalog();
    if v[APPLIED_SOCKET] != pin["native_dataset"] {
        return Err("Unreviewed socket-effect projection marker");
    }
    let mut rows = Vec::new();
    for (actual, base) in source_items(v)?.iter().zip(source_items(raw)?) {
        let Some(stats) = actual["stats"].as_array() else {
            return Err("Missing projected typed gear stats");
        };
        let raw_len = base["stats"]
            .as_array()
            .ok_or("Missing base gear stats")?
            .len();
        if stats.len() == raw_len {
            continue;
        }
        if stats.len() != raw_len + 1 {
            return Err("Projected item has unverified additional gear stats");
        }
        let slot = base["slot"]
            .as_str()
            .ok_or("Missing projected equipment slot")?;
        let target = pin["bases"][slot]["target"]
            .as_str()
            .ok_or("Projected slot is outside ordinary rune scope")?;
        let base_id = base["id"].as_str().ok_or("Missing projected item ID")?;
        let mut choices = pin["runes"]
            .as_object()
            .ok_or("Missing verified rune catalog")?
            .iter()
            .filter(|(_, r)| {
                let effect = &r["targets"][target];
                effect.is_object()
                    && stats[raw_len]
                        == json!([effect["stat_id"], effect["amount"], effect["label"]])
            });
        let (rune, _) = choices
            .next()
            .ok_or("Projected stat is not a checked normal rune effect")?;
        if choices.next().is_some() {
            return Err("Projected rune effect cannot be uniquely verified");
        }
        rows.push(socket(slot, base_id, rune));
    }
    if rows.is_empty() {
        return Err("Projection marker without a checked rune effect");
    }
    Ok(rows)
}

pub(super) fn verify(v: &Value, seed: &Value) -> R<VerifiedGear> {
    let actual = source_items(v)?;
    let source = source_items(seed)?;
    if actual.len() != source.len() {
        return Err("Reviewed equipment slots changed");
    }
    let mut slot_indices = BTreeMap::new();
    for (i, (a, b)) in actual.iter().zip(source).enumerate() {
        let slot = b["slot"].as_str().ok_or("Missing pinned gear slot")?;
        if slot_indices.insert(slot, i).is_some() || a["slot"] != slot || a["id"] != b["id"] {
            return Err("Reviewed equipment identity or slot order changed");
        }
    }
    let mut expected = seed.clone();
    expected["level"] = v["level"].clone();
    let mut handled = BTreeSet::new();
    let mut changes = 0;
    for rule in RULES.as_array().ok_or("Malformed pinned roll rules")? {
        let slot = rule["slot"].as_str().ok_or("Missing pinned roll slot")?;
        let i = *slot_indices
            .get(slot)
            .ok_or("Reviewed equipment slot absent")?;
        if rule["item"] != source[i]["id"] {
            return Err("Item does not match pinned gear roll rule");
        }
        let wanted = roll_group(&actual[i], rule)?;
        let old = roll_group(&source[i], rule)?;
        let first = rule["stat_index"]
            .as_u64()
            .ok_or("Invalid pinned stat offset")? as usize;
        for j in 0..wanted.len() {
            if !handled.insert((slot, first + j)) {
                return Err("Overlapping pinned gear roll coordinates");
            }
            if wanted[j] != old[j] {
                changes += 1;
            }
        }
        if wanted != old {
            write(&mut expected["items"][i], rule, &wanted)?;
        }
    }
    let raw = v.get(RAW_SOCKET);
    let applied = v.get(APPLIED_SOCKET).is_some();
    if raw.is_some() && applied {
        return Err("Raw and applied socket projections must not be mixed");
    }
    if !applied && expected["items"] != v["items"] {
        return Err(
            "Equipment differs outside verified item roll coordinates or matching gear tooltip text",
        );
    }
    let placements = if applied {
        infer_applied(v, &expected)?
    } else if let Some(raw) = raw {
        saved(raw)?
    } else {
        Vec::new()
    };
    if placements.is_empty() {
        return Ok(VerifiedGear {
            items: source_items(&expected)?.clone(),
            changes,
            sockets: vec![],
        });
    }
    let mapped = socket_effects::apply(&expected, &placements)
        .map_err(|_| "Socket-effect projection failed independent pinned validation")?;
    if applied
        && (mapped.fixture["items"] != v["items"]
            || mapped.fixture[APPLIED_SOCKET] != v[APPLIED_SOCKET])
    {
        return Err("Projected items differ from independently rebuilt ordinary rune effects");
    }
    Ok(VerifiedGear {
        items: source_items(&mapped.fixture)?.clone(),
        changes,
        sockets: mapped.effects,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::spell_parts::{self, PlayerSpell};
    const RUNE: &str = "Metadata/Items/SoulCores/RuneEnhanceGreater";
    fn change(input: &mut Value, slot: &str, id: &str, values: &[i64]) {
        let rule = RULES
            .as_array()
            .unwrap()
            .iter()
            .find(|r| r["slot"] == slot && r["mod"] == id)
            .unwrap();
        let item = input["items"]
            .as_array_mut()
            .unwrap()
            .iter_mut()
            .find(|a| a["slot"] == slot)
            .unwrap();
        write(item, rule, values).unwrap();
    }
    fn with_rolls() -> Value {
        let mut b = crate::planned();
        change(&mut b, "main", "MoreSpellDamageOnWeapon8", &[52]);
        change(&mut b, "off", "LocalIncreasedSpiritAndMana7", &[35, 42]);
        b
    }
    #[test]
    fn exact_rolls_reach_both_player_spells_and_unrelated_edited_rolls_stay_scoped() {
        let seed = crate::planned();
        let edited = with_rolls();
        let verified = verify(&edited, &seed).unwrap();
        assert_eq!(verified.changes, 3);
        assert_eq!(verified.items, source_items(&edited).unwrap().to_owned());
        for spell in [PlayerSpell::ThrashingVines, PlayerSpell::Thunderstorm] {
            let a = spell_parts::evaluate(&seed, spell).unwrap();
            let b = spell_parts::evaluate(&edited, spell).unwrap();
            assert!(b.normal.expected_average < a.normal.expected_average);
            assert_eq!(b.effective_level, a.effective_level);
            assert_eq!(b.mana_per_use, a.mana_per_use);
            assert_eq!(b.crit_chance, a.crit_chance);
            assert!(
                b.sources
                    .iter()
                    .any(|s| s.contains("52% more Spell Damage"))
            );
            let mut unrelated = seed.clone();
            change(
                &mut unrelated,
                "off",
                "LocalIncreasedSpiritAndMana7",
                &[35, 42],
            );
            let unchanged = spell_parts::evaluate(&unrelated, spell).unwrap();
            assert_eq!(unchanged.normal.expected_average, a.normal.expected_average);
            assert_eq!(unchanged.mana_per_use, a.mana_per_use);
            let (lo, hi, avg) = match spell {
                PlayerSpell::ThrashingVines => (8176., 15211., 15294.396390),
                PlayerSpell::Thunderstorm => (77., 2982., 1953.394807),
            };
            assert_eq!((b.normal.total.low, b.normal.total.high), (lo, hi));
            assert!((b.normal.expected_average - avg).abs() < 1e-8);
        }
    }
    #[test]
    fn effective_and_saved_rune_match_single_projection_and_keep_edited_rolls() {
        let b = with_rolls();
        let id = b["items"][0]["id"].as_str().unwrap();
        let mut saved = b.clone();
        saved[RAW_SOCKET] =
            json!({"schema":1,"placements":[{"slot":"main","item":id,"augment":RUNE}]});
        let p = socket_effects::apply(&b, &[socket("main", id, RUNE)]).unwrap();
        for spell in [PlayerSpell::ThrashingVines, PlayerSpell::Thunderstorm] {
            let base = spell_parts::evaluate(&b, spell).unwrap();
            let raw = spell_parts::evaluate(&saved, spell).unwrap();
            let applied = spell_parts::evaluate(&p.fixture, spell).unwrap();
            assert_eq!(raw.normal.total, applied.normal.total);
            assert_eq!(raw.normal.expected_average, applied.normal.expected_average);
            assert!(applied.normal.expected_average > base.normal.expected_average);
            assert_eq!(applied.mana_per_use, base.mana_per_use);
            assert!(
                applied
                    .sources
                    .iter()
                    .any(|s| s.contains("Greater Iron Rune"))
            );
            let (lo, hi, avg) = match spell {
                PlayerSpell::ThrashingVines => (9029., 16793., 16886.813340),
                PlayerSpell::Thunderstorm => (89., 3430., 2247.138387),
            };
            assert_eq!(
                (applied.normal.total.low, applied.normal.total.high),
                (lo, hi)
            );
            assert!((applied.normal.expected_average - avg).abs() < 1e-8);
        }
    }
    #[test]
    fn rejects_forged_or_unreviewed_coordinates_static_fields_and_socket_projections() {
        fn rejects(b: &Value) {
            for spell in [PlayerSpell::ThrashingVines, PlayerSpell::Thunderstorm] {
                assert!(spell_parts::evaluate(b, spell).is_err());
            }
        }
        let b = with_rolls();
        let mut bad = b.clone();
        change(&mut bad, "main", "MoreSpellDamageOnWeapon8", &[51]);
        rejects(&bad);
        let mut bad = b.clone();
        bad["items"][0]["stats"][1][1] = json!(54); // display disagrees
        rejects(&bad);
        let mut bad = b.clone();
        bad["items"][0]["lines"][1] = json!("58% more Spell Damage"); // stats disagree
        rejects(&bad);
        let mut bad = b.clone();
        bad["items"][0]["stats"][0][1] = json!(5); // fixed +4 native Physical Spell level
        rejects(&bad);
        let mut bad = b.clone();
        bad["items"][0]["ilvl"] = json!(79); // cannot attach selected affix tier to different base ilvl
        rejects(&bad);
        let mut bad = b.clone();
        bad["items"][1]["properties"]["spirit"] = json!(500); // static property
        rejects(&bad);
        let mut bad = b.clone();
        bad["items"].as_array_mut().unwrap().swap(0, 1);
        rejects(&bad);
        let mut bad = b.clone();
        bad[APPLIED_SOCKET] = json!("poe2-1.0.0.4-native-seed-v1"); // marker only
        rejects(&bad);
        let id = b["items"][0]["id"].as_str().unwrap();
        let p = socket_effects::apply(&b, &[socket("main", id, RUNE)])
            .unwrap()
            .fixture;
        let mut forged = p.clone();
        forged["items"][0]["stats"]
            .as_array_mut()
            .unwrap()
            .last_mut()
            .unwrap()[1] = json!(51);
        rejects(&forged);
        let mut double = p.clone();
        let rune = double["items"][0]["stats"]
            .as_array()
            .unwrap()
            .last()
            .unwrap()
            .clone();
        double["items"][0]["stats"]
            .as_array_mut()
            .unwrap()
            .push(rune);
        rejects(&double);
        let mut forged = p.clone();
        forged["items"][0]["lines"].as_array_mut().unwrap().pop();
        rejects(&forged);
        let mut forged = p.clone();
        forged.as_object_mut().unwrap().remove(APPLIED_SOCKET);
        rejects(&forged);
        let mut forged = p;
        forged[RAW_SOCKET] =
            json!({"schema":1,"placements":[{"slot":"main","item":id,"augment":RUNE}]});
        rejects(&forged);
        let mut bad = b.clone();
        bad["level"] = json!(29);
        bad[RAW_SOCKET] =
            json!({"schema":1,"placements":[{"slot":"main","item":id,"augment":RUNE}]});
        rejects(&bad);
    }
}
