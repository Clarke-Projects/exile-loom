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

static NATIVE_SOCKET_CAPS: LazyLock<Value> = LazyLock::new(|| {
    serde_json::from_str(include_str!(
        "../../../assets/preview/item-socket-caps.json"
    ))
    .expect("pinned item socket capacities")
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
#[cfg(test)]
fn socket(slot: &str, item: &str, rune: &str) -> ConfirmedSockets {
    ConfirmedSockets {
        slot: slot.into(),
        item_id: item.into(),
        capacity: 1,
        sockets: vec![SocketState::Filled(rune.into())],
    }
}
fn infer_applied(v: &Value, raw: &Value) -> R<Vec<ConfirmedSockets>> {
    // A caller's marker is not authority. Match each appended typed row against an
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
        if stats.len() <= raw_len || stats.len() > raw_len + 2 {
            return Err("Projected item has unverified additional gear stats");
        }
        let slot = base["slot"]
            .as_str()
            .ok_or("Missing projected equipment slot")?;
        let target = pin["bases"][slot]["target"]
            .as_str()
            .ok_or("Projected slot is outside ordinary rune scope")?;
        let base_id = base["id"].as_str().ok_or("Missing projected item ID")?;
        let mut sockets = Vec::new();
        for stat in &stats[raw_len..] {
            let mut choices = pin["runes"]
                .as_object()
                .ok_or("Missing verified rune catalog")?
                .iter()
                .filter(|(_, r)| {
                    let effect = &r["targets"][target];
                    effect.is_object()
                        && *stat == json!([effect["stat_id"], effect["amount"], effect["label"]])
                });
            let (rune, _) = choices
                .next()
                .ok_or("Projected stat is not a checked normal rune effect")?;
            if choices.next().is_some() {
                return Err("Projected rune effect cannot be uniquely verified");
            }
            sockets.push(SocketState::Filled(rune.clone()));
        }
        rows.push(ConfirmedSockets {
            slot: slot.into(),
            item_id: base_id.into(),
            capacity: sockets.len() as u8,
            sockets,
        });
    }
    if rows.is_empty() {
        return Err("Projection marker without a checked rune effect");
    }
    Ok(rows)
}

// The native item editor supplies exact occupied socket IDs with a separate
// typed projection. Rebuild the suffix from the same pinned rune/resource
// tables, rather than trusting a marker, prose or arbitrary appended rolls.
// Presentation fields never substitute for the original item evidence.
fn native_socket_suffix(
    item: &Value,
    seed: &Value,
    level: u64,
    limited: &mut BTreeSet<String>,
) -> R<Vec<Value>> {
    let rows = item["sockets"]
        .as_array()
        .ok_or("Missing native socket records")?;
    let details = item["socket_details"]
        .as_array()
        .ok_or("Missing native socket details")?;
    if rows.len() != details.len() || item.get("socket_stats").is_some() {
        return Err("Unnormalized or mismatched native socket evidence");
    }
    let category = seed["category"]
        .as_str()
        .ok_or("Missing pinned item category")?;
    let slot = seed["slot"].as_str().ok_or("Missing pinned slot")?;
    let id = seed["id"].as_str().ok_or("Missing pinned item identity")?;
    let pin = socket_effects::catalog();
    let (target, ordinary) = if category == "Sceptres" && slot == "off" {
        ("Sceptres", 1usize)
    } else {
        let base = &pin["bases"][slot];
        if base["id"] != id || base["native_category"] != category {
            return Err("Native socket target does not match the reviewed base");
        }
        (
            base["target"].as_str().ok_or("Unverified socket target")?,
            base["checked_ordinary_scope"]
                .as_u64()
                .ok_or("Missing ordinary capacity")? as usize,
        )
    };
    if !matches!(seed["rarity"].as_str(), Some("Normal" | "Magic" | "Rare"))
        || seed["sockets"]
            .as_array()
            .is_some_and(|s| s.iter().any(|r| r["state"] != "empty"))
        || rows.len() as u64
            > NATIVE_SOCKET_CAPS["caps"][id]
                .as_u64()
                .ok_or("Unknown socket ceiling")?
    {
        return Err("Native socket evidence exceeds reviewed ordinary item scope");
    }
    let mut suffix = Vec::new();
    for (number, (row, detail)) in rows.iter().zip(details).enumerate() {
        let fields = row.as_object().ok_or("Malformed native socket record")?;
        if row["state"] != detail["state"] || row["id"] != detail["id"] {
            return Err("Native socket detail does not match recorded identity");
        }
        match row["state"].as_str() {
            Some("empty" | "unknown") if fields.len() == 1 => continue,
            Some("filled") if fields.len() == 2 => {}
            _ => return Err("Invalid native socket state"),
        }
        let full = row["id"].as_str().ok_or("Missing native augment ID")?;
        let short = full
            .strip_prefix("Metadata/Items/SoulCores/")
            .ok_or("Invalid native augment ID")?;
        let resource = crate::socket_resource_rules::ROWS.iter().find(|r| {
            r.id == short
                && (r.scope == category
                        || r.scope == target
                        // Only the pinned reviewed weapon categories reach this
                        // proof. Never generalise an armour or unknown target.
                        || (r.scope == "Weapon" && matches!(target, "Wand or Staff" | "Sceptres")))
        });
        if let Some(r) = resource {
            if r.limited && !limited.insert(short.to_owned()) {
                return Err("Repeated limited socket augment");
            }
            if number < ordinary && level >= u64::from(r.required.unwrap_or(1)) {
                let desc = json!({"key":r.key,"line":r.label,"amount":r.amount,"local":r.local});
                if detail["checked_resource_effect"] != desc {
                    return Err("Native resource socket evidence disagrees with pinned rule");
                }
                let name = detail["name"].as_str().ok_or("Missing augment label")?;
                suffix.push(json!([
                    r.key,
                    r.amount,
                    format!("{name} · socket {}", number + 1)
                ]));
            }
            continue;
        }
        let rune = &pin["runes"][full];
        let effect = &rune["targets"][target];
        if number < ordinary
            && !effect.is_null()
            && rune["required_level"].as_u64().is_some_and(|n| level >= n)
        {
            let name = rune["name"].as_str().ok_or("Missing pinned rune name")?;
            if detail["name"] != name {
                return Err("Native rune label disagrees with pinned identity");
            }
            suffix.push(json!([
                effect["stat_id"],
                effect["amount"],
                format!("{name} · socket {}", number + 1)
            ]));
        }
    }
    let base_len = seed["stats"]
        .as_array()
        .ok_or("Missing original typed rolls")?
        .len();
    let stats = item["stats"]
        .as_array()
        .ok_or("Missing projected typed rolls")?;
    if stats.get(base_len..) != Some(suffix.as_slice()) {
        return Err("Native socket stat projection disagrees with pinned effects");
    }
    Ok(suffix)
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
    // Strip only independently verified native socket presentation/suffixes
    // before comparing the original item rolls. Legacy overlays on other slots
    // still follow the existing independent proof; never stack on a native slot.
    let mut check = v.clone();
    let mut native = BTreeMap::new();
    // Limited weapon augments are unique per equipped set, never per slot.
    let mut limited = BTreeSet::new();
    for (i, item) in actual.iter().enumerate() {
        if item.get("socket_details").is_none() {
            continue;
        }
        let slot = source[i]["slot"].as_str().ok_or("Missing pinned slot")?;
        let rows = native_socket_suffix(
            item,
            &expected["items"][i],
            v["level"].as_u64().ok_or("Missing character level")?,
            &mut limited,
        )?;
        let stripped = check["items"][i]
            .as_object_mut()
            .ok_or("Malformed native item")?;
        for field in ["socket_details", "socket_notes"] {
            stripped.remove(field);
        }
        stripped.insert("sockets".into(), expected["items"][i]["sockets"].clone());
        stripped
            .get_mut("stats")
            .and_then(Value::as_array_mut)
            .ok_or("Missing item stats")?
            .truncate(
                expected["items"][i]["stats"]
                    .as_array()
                    .ok_or("Missing original rolls")?
                    .len(),
            );
        native.insert(slot.to_owned(), (i, rows));
    }
    let raw = check.get(RAW_SOCKET);
    let applied = check.get(APPLIED_SOCKET).is_some();
    if raw.is_some() && applied {
        return Err("Raw and applied socket projections must not be mixed");
    }
    if !applied && expected["items"] != check["items"] {
        return Err(
            "Equipment differs outside verified item roll coordinates or matching gear tooltip text",
        );
    }
    let placements = if applied {
        infer_applied(&check, &expected)?
    } else if let Some(raw) = raw {
        socket_effects::decode_projection(raw)?
    } else {
        Vec::new()
    };
    if placements.iter().any(|r| native.contains_key(&r.slot)) {
        return Err("Native and legacy socket projections overlap");
    }
    let (mut items, sockets) = if placements.is_empty() {
        (source_items(&expected)?.clone(), vec![])
    } else {
        let mapped = socket_effects::apply(&expected, &placements)
            .map_err(|_| "Socket-effect projection failed independent pinned validation")?;
        if applied
            && (mapped.fixture["items"] != check["items"]
                || mapped.fixture[APPLIED_SOCKET] != check[APPLIED_SOCKET])
        {
            return Err("Projected items differ from independently rebuilt ordinary rune effects");
        }
        (source_items(&mapped.fixture)?.clone(), mapped.effects)
    };
    for (_, (i, rows)) in native {
        items[i]["stats"]
            .as_array_mut()
            .ok_or("Missing original typed rolls")?
            .extend(rows);
    }
    Ok(VerifiedGear {
        items,
        changes,
        sockets,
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
    fn native_socket_proof_counts_exact_rune_once_and_rejects_forged_rows() {
        let base = with_rolls();
        let mut edited = base.clone();
        let main = &mut edited["items"][0];
        main["sockets"] = json!([{"state":"filled","id":RUNE}]);
        main["socket_details"] = json!([{"state":"filled","id":RUNE,"name":"Greater Iron Rune"}]);
        main["socket_notes"] = json!([]);
        main["stats"].as_array_mut().unwrap().push(json!([
            "spell_damage_+%",
            50,
            "Greater Iron Rune · socket 1"
        ]));
        let checked = verify(&edited, &crate::planned()).unwrap();
        assert_eq!(
            checked.items[0]["stats"]
                .as_array()
                .unwrap()
                .last()
                .unwrap()[1],
            50
        );
        assert_eq!(
            checked.items[0]["stats"].as_array().unwrap().len(),
            base["items"][0]["stats"].as_array().unwrap().len() + 1
        );
        let v = spell_parts::evaluate(&edited, PlayerSpell::ThrashingVines).unwrap();
        let raw = spell_parts::evaluate(&base, PlayerSpell::ThrashingVines).unwrap();
        assert!(v.normal.expected_average > raw.normal.expected_average);
        let mut bad = edited.clone();
        bad["items"][0]["stats"]
            .as_array_mut()
            .unwrap()
            .last_mut()
            .unwrap()[1] = json!(500);
        assert!(verify(&bad, &crate::planned()).is_err());
        let mut bad = edited.clone();
        bad["items"][0]["sockets"][0]["id"] = json!("Metadata/Items/SoulCores/TalismanRabbit");
        assert!(verify(&bad, &crate::planned()).is_err());
        let mut bad = edited;
        bad["level"] = json!(29);
        assert!(verify(&bad, &crate::planned()).is_err());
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
