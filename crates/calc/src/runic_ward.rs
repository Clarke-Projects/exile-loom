//! Runic Ward capacity and unconditional regeneration. Source: game 1.0.0.4.3
//! keyword export (56a32ad5592b0867e89889d3e572b340333e0482), checked against
//! PoB2 v0.27.0 Item.lua and CalcDefence.lua. Ward is not Energy Shield.
use crate::{draft_sheet::PassiveInput, passive_coverage, skill_system::GearContext};
use serde_json::Value;
use std::collections::BTreeSet;

type Range = [i64; 2];
type R<T> = Result<T, &'static str>;

#[derive(Debug)]
pub struct Report {
    pub maximum: Option<Range>,
    pub regeneration: Option<[f64; 2]>,
    pub sources: Vec<String>,
    pub notes: Vec<String>,
    pub applied_passives: passive_coverage::Applied,
}

#[derive(Default)]
struct Totals {
    base: Range,
    increase: Range,
    regeneration: Range,
    // These are independent: a regeneration-only effect cannot hide capacity.
    unknown_maximum: bool,
    unknown_regeneration: bool,
    sources: Vec<String>,
    notes: Vec<String>,
    applied_passives: passive_coverage::Applied,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Stat {
    LocalFlat,
    LocalIncrease,
    Flat,
    Increase,
    Regeneration,
}

fn typed(key: &str) -> Option<Stat> {
    Some(match key {
        "local_ward" => Stat::LocalFlat,
        "local_ward_+%" | "local_defences_+%" => Stat::LocalIncrease,
        "base_maximum_ward" => Stat::Flat,
        "maximum_ward_+%" | "defences_+%" => Stat::Increase,
        "ward_regeneration_rate_+%" => Stat::Regeneration,
        _ => return None,
    })
}

fn passive(line: &str) -> Option<(Stat, i64)> {
    let lowercase = line.to_ascii_lowercase();
    let (n, rest) = lowercase.trim().split_once(' ')?;
    if let Some(n) = n.strip_suffix('%') {
        let n = n
            .parse::<i64>()
            .ok()
            .filter(|n| (-1000..=1000).contains(n))?;
        let (n, kind) = match rest.strip_prefix("increased ") {
            Some(kind) => (n, kind),
            None => (-n, rest.strip_prefix("reduced ")?),
        };
        let stat = match kind {
            "maximum runic ward" | "runic ward" | "defences" | "global defences" => Stat::Increase,
            "runic ward regeneration rate" => Stat::Regeneration,
            _ => return None,
        };
        Some((stat, n))
    } else {
        (rest == "to maximum runic ward").then_some((Stat::Flat, n.parse().ok()?))
    }
}

fn range(v: &Value) -> R<Range> {
    let [a, b] = if let Some(n) = v.as_i64() {
        [n, n]
    } else {
        [
            v["min"].as_i64().ok_or("Ward minimum is not recorded.")?,
            v["max"].as_i64().ok_or("Ward maximum is not recorded.")?,
        ]
    };
    if a > b || !(-1_000_000..=1_000_000).contains(&a) || !(-1_000_000..=1_000_000).contains(&b) {
        return Err("Invalid Ward modifier range.");
    }
    Ok([a, b])
}

fn add(dest: &mut Range, values: Range) -> R<()> {
    for (x, v) in dest.iter_mut().zip(values) {
        *x = x.checked_add(v).ok_or("Ward arithmetic overflow.")?;
        if !(-10_000_000..=10_000_000).contains(x) {
            return Err("Ward modifier aggregate outside numeric bounds.");
        }
    }
    Ok(())
}

fn scale(base: i64, inc: i64, quality: i64) -> R<i64> {
    let numerator =
        i128::from(base.max(0)) * i128::from((100 + inc).max(0)) * i128::from(100 + quality);
    i64::try_from((numerator + 5000) / 10000).map_err(|_| "Ward arithmetic overflow.")
}

// Do not treat effect triggers, costs, or damage based on Ward as capacity.
fn unknown_scope(line: &str) -> (bool, bool) {
    let l = line.to_ascii_lowercase();
    let ward = l.contains("runic ward") || l.contains("maximum_ward") || l.contains("local_ward");
    let regeneration = l.contains("ward_regeneration") || (ward && l.contains("regenerat"));
    let maximum = (ward
        && (l.contains("maximum")
            || l.contains("local_ward")
            || l.ends_with("increased runic ward")
            || l.ends_with("reduced runic ward"))
        && !l.contains("cost")
        && !l.contains("spend")
        && !l.contains("recover")
        && !l.contains("damage equal")
        && !l.contains("break armour"))
        || l.contains("local_defences_")
        || l.contains("cannot gain runic ward")
        || l.contains("you have no runic ward")
        || (l.contains("defences")
            && (l.contains("double") || l.contains("converted") || l.contains("instead")));
    (maximum && !regeneration, regeneration)
}

impl Totals {
    fn record_unknown(&mut self, source: &str, line: &str) {
        let (maximum, regeneration) = unknown_scope(line);
        self.unknown_maximum |= maximum;
        self.unknown_regeneration |= regeneration;
        if maximum || regeneration {
            self.notes
                .push(format!("{source}: unmodeled Ward effect: {line}"));
        }
    }

    fn global(&mut self, stat: Stat, amount: Range) -> R<()> {
        let dest = match stat {
            Stat::Flat => &mut self.base,
            Stat::Increase => &mut self.increase,
            Stat::Regeneration => &mut self.regeneration,
            _ => return Err("Local Ward modifier has no item owner."),
        };
        add(dest, amount)
    }

    fn finish(mut self) -> R<Report> {
        let maximum = if self.unknown_maximum {
            None
        } else {
            Some([
                scale(self.base[0], self.increase[0], 0)?,
                scale(self.base[1], self.increase[1], 0)?,
            ])
        };
        let regeneration = maximum
            .filter(|_| !self.unknown_regeneration)
            .map(|[a, b]| {
                [
                    a as f64 * 0.05 * (100 + self.regeneration[0]).max(0) as f64 / 100.,
                    b as f64 * 0.05 * (100 + self.regeneration[1]).max(0) as f64 / 100.,
                ]
            });
        self.sources.push(
            "Game Ward: regenerates 5% of maximum per second before regeneration-rate modifiers."
                .into(),
        );
        self.notes.push("Unconditional pool and regeneration only; not fatal-hit survival, Ward expenditure or event-based recovery.".into());
        Ok(Report {
            maximum,
            regeneration,
            sources: self.sources,
            notes: self.notes,
            applied_passives: self.applied_passives,
        })
    }
}

fn armour(slot: &str) -> bool {
    matches!(slot, "head" | "body" | "gloves" | "boots" | "off" | "third")
}

fn evaluate(gear: GearContext<'_>, passives: &[PassiveInput], snapshot: bool) -> R<Report> {
    gear.validate_slots()?;
    let mut total = Totals::default();
    for node in passives {
        let source = format!("{} · #{}", node.name, node.id);
        for line in node.stats.iter().flat_map(|text| text.lines()) {
            if let Some((stat, n)) = passive(line) {
                total.global(stat, [n; 2])?;
                passive_coverage::record(&mut total.applied_passives, &node.id, line);
                total.sources.push(format!("{source}: {line}"));
            } else {
                total.record_unknown(&source, line);
            }
        }
    }
    let implicits: Value = serde_json::from_str(include_str!(
        "../../../assets/preview/requirement-inputs.json"
    ))
    .map_err(|_| "Invalid pinned base implicits.")?;
    for item in gear.wearer_rows() {
        let slot = item["slot"].as_str().ok_or("Missing Ward item slot.")?;
        let name = item["name"].as_str().unwrap_or(slot);
        if matches!(slot, "life" | "mana") || slot.starts_with("charm") {
            continue;
        }
        let properties = item["properties"]
            .as_object()
            .ok_or("Missing Ward item properties.")?;
        if properties.contains_key("Runic Ward")
            || (!snapshot && item["catalog_base_units"] != true)
        {
            // An observed final item header is never a scalable planned base.
            total.unknown_maximum = true;
            total
                .notes
                .push(format!("{name}: no verified planned base properties."));
            continue;
        }
        let mut base = properties
            .get("ward")
            .map(range)
            .transpose()?
            .unwrap_or([0; 2]);
        let mut increase = [0; 2];
        let mut labels = BTreeSet::new();
        let mut apply = |key: &str, value: &Value, label: &str| -> R<()> {
            let Some(stat) = typed(key) else {
                total.record_unknown(name, key);
                total.record_unknown(name, label);
                return Ok(());
            };
            let amount = range(value)?;
            match stat {
                Stat::LocalFlat | Stat::LocalIncrease => {
                    if !armour(slot) {
                        return Err("Local Ward modifier on non-armour item.");
                    }
                    add(
                        if stat == Stat::LocalFlat {
                            &mut base
                        } else {
                            &mut increase
                        },
                        amount,
                    )?;
                }
                _ => total.global(stat, amount)?,
            }
            labels.insert(label.to_ascii_lowercase());
            total.sources.push(format!(
                "{name}: {label} ({:+} to {:+})",
                amount[0], amount[1]
            ));
            Ok(())
        };
        if snapshot {
            let id = item["id"].as_str().ok_or("Missing Ward item identity.")?;
            for row in implicits["base_implicits"][id]
                .as_array()
                .ok_or("Base implicits not reviewed for snapshot item.")?
            {
                let key = row[2].as_str().ok_or("Malformed base implicit.")?;
                let a = range(&row[0])?[0];
                let b = range(&row[1])?[1];
                apply(key, &serde_json::json!({"min":a,"max":b}), key)?;
            }
        }
        let fields: &[&str] = if snapshot {
            &["stats"]
        } else {
            &["fixed_implicit_stats", "craft_stats", "socket_stats"]
        };
        for field in fields {
            if *field == "craft_stats" && item["craft_exact"] != true {
                continue;
            }
            for entry in item[*field].as_array().into_iter().flatten() {
                let key = entry[0].as_str().ok_or("Malformed Ward modifier ID.")?;
                apply(key, &entry[1], entry[2].as_str().unwrap_or(key))?;
            }
        }
        for line in item["lines"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(Value::as_str)
            .flat_map(str::lines)
        {
            if !labels.contains(&line.to_ascii_lowercase()) {
                // Unique templates and unsupported conditional lines cannot
                // be turned into verified exact rolled capacity.
                total.record_unknown(name, line);
            }
        }
        for line in item["socket_details"].as_array().into_iter().flatten() {
            if line["checked_resource_effect"].is_object() {
                continue; // already represented exactly once in socket_stats
            }
            for text in line["effects"]
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(Value::as_str)
            {
                total.record_unknown(name, text);
            }
        }
        if item["sockets"]
            .as_array()
            .is_some_and(|sockets| sockets.iter().any(|row| row["state"] == "unknown"))
        {
            total.notes.push(format!("{name}: unrecorded sockets are not assumed to contribute Ward; selected known subtotal only."));
        }
        let quality = item["quality"].as_i64().unwrap_or(0);
        if !(0..=30).contains(&quality) || (!item["quality"].is_null() && !item["quality"].is_i64())
        {
            return Err("Invalid Ward item quality.");
        }
        if base != [0; 2] {
            if !armour(slot) {
                return Err("Ward base on non-armour item.");
            }
            let scaled = [
                scale(base[0], increase[0], quality)?,
                scale(base[1], increase[1], quality)?,
            ];
            add(&mut total.base, scaled)?;
            total.sources.push(format!(
                "{name}: {}–{} local Ward after increases and quality.",
                scaled[0], scaled[1]
            ));
            if item["quality"].is_null() {
                total.notes.push(format!(
                    "{name}: quality is unrecorded; no quality bonus included."
                ));
            }
        }
    }
    total.finish()
}

pub(crate) fn workspace(gear: GearContext<'_>, passives: &[PassiveInput]) -> R<Report> {
    evaluate(gear, passives, false)
}

/// The legacy snapshot requires the existing exact roll/gear proof. Recorded
/// character Ward and captured final item headers are not used in this adapter.
pub fn snapshot(model: &Value) -> R<Report> {
    let gear = crate::checked_snapshot_equipment(model)?;
    let passives = model["tree"]
        .as_array()
        .ok_or("Missing allocated tree.")?
        .iter()
        .chain(Some(&model["instill"]).filter(|n| !n.is_null()))
        .map(|node| {
            Ok(PassiveInput {
                id: node["id"]
                    .as_str()
                    .ok_or("Missing Ward passive ID.")?
                    .into(),
                name: node["name"].as_str().unwrap_or("Passive").into(),
                stats: node["stats"]
                    .as_array()
                    .ok_or("Missing passive stat lines.")?
                    .iter()
                    .filter_map(Value::as_str)
                    .map(str::to_owned)
                    .collect(),
            })
        })
        .collect::<R<Vec<_>>>()?;
    let mut seen = BTreeSet::new();
    if passives.iter().any(|node| !seen.insert(&node.id)) {
        return Err("Duplicate snapshot passive for Ward.");
    }
    evaluate(GearContext::from_recorded(&gear), &passives, true)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::skill_system::ActiveWeaponSet;
    use serde_json::json;

    #[test]
    fn local_ward_quality_then_global_capacity_and_regeneration() {
        let body = json!({"slot":"body","name":"Runeforged Corsair Coat","catalog_base_units":true,
            "properties":{"ward":107},"craft_exact":true,"quality":20,
            "craft_stats":[["local_ward_+%",30,"30% increased Runic Ward"]],
            "socket_stats":[["ward_regeneration_rate_+%",16,"Greater Charging Rune · socket 1"]]});
        let amulet = json!({"slot":"amulet","name":"Amulet","catalog_base_units":true,"properties":{},
            "craft_exact":true,"craft_stats":[["base_maximum_ward",40,"+40 to maximum Runic Ward"],
            ["maximum_ward_+%",10,"10% increased maximum Runic Ward"]]});
        let rows = [body.clone(), amulet];
        let r = workspace(
            GearContext::from_selected_set(ActiveWeaponSet::I, &rows),
            &[],
        )
        .unwrap();
        assert_eq!(r.maximum, Some([228, 228]));
        assert!((r.regeneration.unwrap()[0] - 13.224).abs() < 1e-8);
        let mut bad = body;
        bad["lines"] = json!(["Gain 10% of maximum Life as Extra maximum Runic Ward"]);
        let r = workspace(
            GearContext::from_selected_set(ActiveWeaponSet::II, &[bad]),
            &[],
        )
        .unwrap();
        assert_eq!(r.maximum, None);
        assert_eq!(r.regeneration, None);
    }

    #[test]
    fn known_zero_and_recorded_header_are_not_the_same() {
        let r = workspace(GearContext::from_selected_set(ActiveWeaponSet::I, &[]), &[]).unwrap();
        assert_eq!(r.maximum, Some([0, 0]));
        let item = json!({"slot":"body","catalog_base_units":true,"properties":{"Runic Ward":78}});
        let r = workspace(
            GearContext::from_selected_set(ActiveWeaponSet::I, &[item]),
            &[],
        )
        .unwrap();
        assert_eq!(r.maximum, None);
    }
}
