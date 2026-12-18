//! Shared Energy Shield scoring for verified planned bases and recorded final
//! item headers. Recharge and regeneration are distinct recovery channels.
use serde_json::Value;

pub const BEIDATS_HAND_PASSIVE: &str = "24039";

fn factor(percent: f64) -> f64 {
    (1.0 + percent / 100.0).max(0.0)
}
fn floor(value: f64) -> f64 {
    (value + 1e-8).floor().max(0.0)
}
fn round(value: f64, scale: f64) -> f64 {
    ((value + 1e-8) * scale).round() / scale
}

fn property(value: &Value, high: bool) -> Result<Option<f64>, &'static str> {
    if value.is_null() {
        return Ok(None);
    }
    let quantity = |value: &Value| value.as_u64().filter(|n| *n <= 1_000_000);
    if let Some(exact) = quantity(value) {
        return Ok(Some(exact as f64));
    }
    let low = quantity(&value["min"]).ok_or("Malformed Energy Shield base minimum.")?;
    let max = quantity(&value["max"]).ok_or("Malformed Energy Shield base maximum.")?;
    if max < low {
        return Err("Reversed Energy Shield base range.");
    }
    Ok(Some(if high { max } else { low } as f64))
}

#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct ItemShield {
    base: f64,
    increased: f64,
    quality: u8,
    captured: bool,
}
impl ItemShield {
    pub(crate) fn from_item(item: &Value, high: bool) -> Result<Self, &'static str> {
        let p = &item["properties"];
        let base = property(&p["energy_shield"], high)?;
        let captured = property(&p["Energy Shield"], high)?;
        if captured.is_some() && (base.is_some() || !item["quality"].is_null()) {
            return Err(
                "A recorded final Energy Shield header cannot be combined with a base or quality.",
            );
        }
        let quality = if item["quality"].is_null() {
            0
        } else {
            item["quality"]
                .as_u64()
                .filter(|q| *q <= 30)
                .ok_or("Unverified Energy Shield quality.")? as u8
        };
        Ok(Self {
            base: base.or(captured).unwrap_or_default(),
            increased: 0.0,
            quality,
            captured: captured.is_some(),
        })
    }

    pub(crate) fn apply(&mut self, key: &str, value: f64) -> Result<bool, &'static str> {
        let target = match key {
            "local_energy_shield" => &mut self.base,
            "local_energy_shield_+%"
            | "local_armour_and_energy_shield_+%"
            | "local_evasion_and_energy_shield_+%"
            | "local_armour_and_evasion_and_energy_shield_+%" => &mut self.increased,
            _ => return Ok(false),
        };
        if self.captured {
            return Err(
                "A recorded final Energy Shield header cannot be combined with local rolls.",
            );
        }
        if !(-1_000_000.0..=1_000_000.0).contains(&value) {
            return Err("Unverified local Energy Shield roll.");
        }
        *target += value;
        Ok(true)
    }

    pub(crate) fn total(self) -> f64 {
        // Recorded headers already contain local rolls and quality.
        if self.captured {
            self.base
        } else {
            floor(self.base * factor(self.increased) * factor(f64::from(self.quality)))
        }
    }
}

#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct Modifiers {
    pub item_total_and_flat: f64,
    increased: f64,
    recharge: f64,
    recovery: f64,
    regen_inc: f64,
    regen_pct: f64,
    regen_flat: f64,
    delay_speed: f64,
    delay_flat: f64,
    no_recharge: bool,
    no_regen: bool,
    cannot_gain: bool,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Rating {
    pub maximum: f64,
    pub recharge: f64,
    pub delay: Option<f64>,
    pub regeneration: f64,
}

impl Modifiers {
    pub(crate) fn typed(&mut self, key: &str, value: f64) -> bool {
        if !(-1_000_000.0..=1_000_000.0).contains(&value) {
            return false;
        }
        let target = match key {
            "base_maximum_energy_shield" => &mut self.item_total_and_flat,
            "maximum_energy_shield_+%" | "global_armour_evasion_energy_shield_+%" => {
                &mut self.increased
            }
            "energy_shield_recharge_rate_+%" => &mut self.recharge,
            "energy_shield_recovery_rate_+%" => &mut self.recovery,
            "energy_shield_regeneration_rate_+%" => &mut self.regen_inc,
            "energy_shield_delay_-%" => &mut self.delay_speed,
            "base_energy_shield_regeneration_rate_per_minute" => {
                self.regen_flat += value / 60.0;
                return true;
            }
            "base_energy_shield_regeneration_rate_per_minute_%" => {
                self.regen_pct += value / 60.0;
                return true;
            }
            _ => return false,
        };
        *target += value;
        true
    }

    pub(crate) fn passive(&mut self, line: &str) -> bool {
        let text = line.trim().to_ascii_lowercase();
        match text.as_str() {
            "energy shield does not recharge" | "life recharges instead of energy shield" => {
                self.no_recharge = true;
                return true;
            }
            "you cannot gain energy shield" => {
                self.cannot_gain = true;
                return true;
            }
            "you cannot recover energy shield from regeneration"
            | "you cannot regenerate energy shield" => {
                self.no_regen = true;
                return true;
            }
            _ => {}
        }
        if let Some((number, effect)) = text.split_once("% ") {
            let Ok(value) = number.parse::<f64>() else {
                return false;
            };
            if effect == "faster start of energy shield recharge" {
                return self.typed("energy_shield_delay_-%", value);
            }
            let term = effect
                .strip_prefix("increased ")
                .map(|e| (e, value))
                .or_else(|| effect.strip_prefix("reduced ").map(|e| (e, -value)));
            let Some((effect, value)) = term else {
                return false;
            };
            let key = match effect {
                "maximum energy shield" | "energy shield" => "maximum_energy_shield_+%",
                "energy shield recharge rate" => "energy_shield_recharge_rate_+%",
                "energy shield recovery rate" => "energy_shield_recovery_rate_+%",
                "energy shield regeneration rate" => "energy_shield_regeneration_rate_+%",
                _ => return false,
            };
            return self.typed(key, value);
        }
        if let Some(n) = text
            .strip_suffix(" to maximum energy shield")
            .and_then(|v| v.parse().ok())
        {
            return self.typed("base_maximum_energy_shield", n);
        }
        if let Some(n) = text
            .strip_suffix(" seconds to base energy shield recharge delay")
            .and_then(|v| v.parse::<f64>().ok())
            && (-1000.0..=1000.0).contains(&n)
        {
            self.delay_flat += n;
            return true;
        }
        false
    }

    pub(crate) fn evaluate(self, life_conversion: Option<f64>) -> Option<Rating> {
        if self.cannot_gain {
            return Some(Rating {
                maximum: 0.0,
                recharge: 0.0,
                delay: None,
                regeneration: 0.0,
            });
        }
        let from_life = life_conversion?;
        let maximum = floor((self.item_total_and_flat + from_life) * factor(self.increased));
        let recharge_active = !self.no_recharge && maximum > 0.0;
        Some(Rating {
            maximum,
            recharge: if recharge_active {
                round(
                    maximum * 0.125 * factor(self.recharge) * factor(self.recovery),
                    10.0,
                )
            } else {
                0.0
            },
            delay: (recharge_active && factor(self.delay_speed) > 0.0).then(|| {
                round(
                    (4.0 + self.delay_flat).max(0.0) / factor(self.delay_speed),
                    100.0,
                )
            }),
            regeneration: if self.no_regen {
                0.0
            } else {
                round(
                    (maximum * self.regen_pct / 100.0 + self.regen_flat)
                        * factor(self.regen_inc)
                        * factor(self.recovery),
                    10.0,
                )
            },
        })
    }
}

pub(crate) fn life_conversion(active: bool, maximum_life: Option<f64>) -> Option<f64> {
    if active {
        maximum_life.map(|life| floor(life / 8.0))
    } else {
        Some(0.0)
    }
}

pub(crate) fn life_conversion_line(id: &str, line: &str) -> bool {
    id == BEIDATS_HAND_PASSIVE
        && matches!(
            line.trim().to_ascii_lowercase().as_str(),
            "+1 to maximum energy shield per 8 maximum life"
                | "+1 to maximum [energyshield|energy shield] per 8 maximum life"
        )
}

pub(crate) fn is_typed_key(key: &str) -> bool {
    ItemShield::default().apply(key, 0.0).unwrap_or(false) || Modifiers::default().typed(key, 0.0)
}

#[derive(Debug)]
pub struct DraftReport {
    pub maximum: Option<[f64; 2]>,
    pub recharge: Option<[f64; 2]>,
    pub delay: Option<[f64; 2]>,
    pub regeneration: Option<[f64; 2]>,
    pub sources: Vec<String>,
    pub notes: Vec<String>,
    pub applied_passives: crate::passive_coverage::Applied,
}

pub(crate) fn evaluate_draft(
    gear: &[Value],
    passive_rows: &[crate::draft_sheet::PassiveInput],
    maximum_life: Option<f64>,
) -> Result<DraftReport, &'static str> {
    let mut modifiers = [Modifiers::default(); 2];
    let mut sources = Vec::new();
    let mut notes = Vec::new();
    let mut unknown_contribution = false;
    let mut applied_passives = crate::passive_coverage::Applied::new();
    let beidat_active = passive_rows
        .iter()
        .any(|row| row.id == BEIDATS_HAND_PASSIVE);
    let from_life = life_conversion(beidat_active, maximum_life);
    for node in passive_rows {
        for line in node
            .stats
            .iter()
            .flat_map(|text| text.lines())
            .map(str::trim)
        {
            let from_life_applied = from_life.is_some() && life_conversion_line(&node.id, line);
            if from_life_applied || modifiers[0].passive(line) {
                modifiers[1].passive(line);
                crate::passive_coverage::record(&mut applied_passives, &node.id, line);
                sources.push(format!("{} · #{}: {line}", node.name, node.id));
            }
        }
    }

    let mut seen = std::collections::BTreeSet::new();
    for item in gear {
        let name = item["name"].as_str().unwrap_or("Equipment");
        let Some(slot) = item["slot"].as_str() else {
            unknown_contribution = true;
            notes.push(format!(
                "{name}: no verified equipment slot for Energy Shield."
            ));
            continue;
        };
        if !seen.insert(slot) {
            return Err("Duplicate equipment slot in Energy Shield inputs.");
        }
        if matches!(slot, "life" | "mana") || slot.starts_with("charm") {
            continue;
        }
        if item["catalog_base_units"] != true {
            unknown_contribution = true;
            notes.push(format!("{name}: no verified planned base properties."));
            continue;
        }
        let mut local = [
            ItemShield::from_item(item, false)?,
            ItemShield::from_item(item, true)?,
        ];
        for field in ["fixed_implicit_stats", "craft_stats", "socket_stats"] {
            if field == "craft_stats" && item["craft_exact"] != true {
                continue;
            }
            for entry in item[field].as_array().into_iter().flatten() {
                let key = entry[0].as_str().ok_or("Malformed draft item stat ID.")?;
                let Some(value) = entry[1].as_f64() else {
                    if key.contains("energy_shield") {
                        unknown_contribution = true;
                        notes.push(format!("{name}: unselected Energy Shield roll {key}."));
                    }
                    continue;
                };
                if local[0].apply(key, value)? {
                    local[1].apply(key, value)?;
                    sources.push(format!(
                        "{name}: {} ({value:+})",
                        entry[2].as_str().unwrap_or(key)
                    ));
                } else if modifiers[0].typed(key, value) {
                    modifiers[1].typed(key, value);
                    sources.push(format!(
                        "{name}: {} ({value:+})",
                        entry[2].as_str().unwrap_or(key)
                    ));
                } else if key.contains("energy_shield") {
                    unknown_contribution = true;
                    notes.push(format!("{name}: unmodeled Energy Shield stat {key}."));
                }
            }
        }
        let values = local.map(ItemShield::total);
        for (m, amount) in modifiers.iter_mut().zip(values) {
            m.item_total_and_flat += amount;
        }
        if values != [0.0; 2] {
            let [low, high] = values;
            let rating = if low == high {
                format!("{low:.0}")
            } else {
                format!("{low:.0}–{high:.0}")
            };
            sources.push(format!(
                "{name}: {rating} Energy Shield after known local modifiers."
            ));
            if !local[0].captured && item["quality"].is_null() {
                notes.push(format!("{name}: no quality added; no quality is recorded."));
            }
        }
        if item["rarity"] == "Unique"
            && item["lines"].as_array().is_none_or(|lines| {
                lines
                    .iter()
                    .filter_map(Value::as_str)
                    .any(|line| line.to_ascii_lowercase().contains("energy shield"))
            })
        {
            unknown_contribution = true;
            notes.push(format!(
                "{name}: unselected unique Energy Shield effects are not included."
            ));
        }
    }
    let results = modifiers.map(|m| {
        let rating = m.evaluate(from_life)?;
        if rating.maximum == 0.0 && unknown_contribution && !m.cannot_gain {
            None
        } else {
            Some(rating)
        }
    });
    let pair = |f: fn(Rating) -> f64| {
        let [a, b] = results;
        let (a, b) = (f(a?), f(b?));
        Some([a.min(b), a.max(b)])
    };
    let delay = match results {
        [Some(a), Some(b)] => a.delay.zip(b.delay).map(|(a, b)| [a.min(b), a.max(b)]),
        _ => None,
    };
    if from_life.is_none() && results[0].is_none() {
        notes.push(
            "Record a level to calculate maximum Life for the active Energy Shield conversion."
                .into(),
        );
    }
    sources.push("Base recharge: 12.5% of maximum Energy Shield per second after a 4-second delay, before modifiers.".into());
    Ok(DraftReport {
        maximum: pair(|r| r.maximum),
        recharge: pair(|r| r.recharge),
        delay,
        regeneration: pair(|r| r.regeneration),
        sources,
        notes,
        applied_passives,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{draft_sheet::PassiveInput, recovery};
    use serde_json::json;

    #[test]
    fn exact_energy_shield_and_recharge_agree_across_formats() {
        let base = json!({"energy_shield":{"min":100,"max":120}});
        let rolls = json!([
            ["local_energy_shield", 20, "Selected local ES"],
            ["local_energy_shield_+%", 50, "Selected local ES increase"],
            ["base_maximum_energy_shield", 10, "Selected global flat ES"],
            [
                "energy_shield_recharge_rate_+%",
                40,
                "Selected recharge rate"
            ],
            [
                "energy_shield_recovery_rate_+%",
                20,
                "Selected recovery rate"
            ],
            [
                "base_energy_shield_regeneration_rate_per_minute",
                120,
                "Selected flat ES regeneration"
            ],
            [
                "base_energy_shield_regeneration_rate_per_minute_%",
                60,
                "Selected percent ES regeneration"
            ]
        ]);
        let id = "Metadata/Items/Armours/Helmets/FourHelmetInt8Endgame";
        let mut snapshot = crate::planned();
        snapshot["gems"] = json!([]);
        snapshot["instill"] = Value::Null;
        snapshot["items"] = json!([
            {"id":id,"slot":"head","properties":base,"stats":rolls,"quality":20},
            {"id":"unique:110","slot":"boots","properties":{"Energy Shield":41},"stats":[]}
        ]);
        let nodes = [PassiveInput {
            id: "training".into(),
            name: "Training".into(),
            stats: vec![
                "25% increased maximum Energy Shield".into(),
                "25% faster start of Energy Shield Recharge".into(),
            ],
        }];
        snapshot["tree"] = json!([{"id":"training","name":"Training", "stats":nodes[0].stats}]);
        let gear = [
            json!({"id":id,"slot":"head","properties":base,"craft_stats":rolls,"quality":20,"craft_exact":true,"catalog_base_units":true}),
            json!({"id":"unique:110","slot":"boots","properties":{"Energy Shield":41},"craft_stats":[],"craft_exact":true,"catalog_base_units":true}),
        ];
        let saved = recovery::evaluate(&snapshot, Default::default()).unwrap();
        let draft = evaluate_draft(&gear, &nodes, None).unwrap();
        assert_eq!(draft.maximum, Some([333., 378.]));
        assert_eq!(draft.recharge, Some([69.9, 79.4]));
        assert_eq!(draft.delay, Some([3.2; 2]));
        assert_eq!(draft.regeneration, Some([6.4, 6.9]));
        assert_eq!(draft.maximum, Some(saved.maximum_es));
        assert_eq!(draft.recharge, Some(saved.es_recharge));
        assert_eq!(draft.delay, saved.es_recharge_delay);
        assert_eq!(draft.regeneration, Some(saved.es_regen));
        assert_eq!(draft.applied_passives, saved.applied_passives);
    }

    #[test]
    fn captured_headers_and_unknown_or_suppressed_shield_stay_distinct() {
        let capture = json!({"slot":"head","properties":{"Energy Shield":41}});
        let mut final_header = ItemShield::from_item(&capture, false).unwrap();
        assert_eq!(final_header.total(), 41.0);
        assert!(final_header.apply("local_energy_shield_+%", 100.0).is_err());
        assert_eq!(final_header.total(), 41.0);
        let invalid = json!({"properties":{"energy_shield":100,"Energy Shield":180}});
        assert!(ItemShield::from_item(&invalid, false).is_err());

        let mut rows = vec![PassiveInput {
            id: BEIDATS_HAND_PASSIVE.into(),
            name: "Beidat's Hand".into(),
            stats: vec!["+1 to Maximum Energy Shield per 8 Maximum Life".into()],
        }];
        let unknown = evaluate_draft(&[], &rows, None).unwrap();
        assert_eq!(
            (unknown.maximum, unknown.recharge, unknown.delay),
            (None, None, None)
        );
        let known = evaluate_draft(&[], &rows, Some(800.0)).unwrap();
        assert_eq!(
            (known.maximum, known.recharge, known.delay),
            (Some([100.; 2]), Some([12.5; 2]), Some([4.; 2]))
        );
        rows.push(PassiveInput {
            id: "disabled".into(),
            name: "No recharge".into(),
            stats: vec!["Energy Shield does not Recharge".into()],
        });
        let disabled = evaluate_draft(&[], &rows, Some(800.0)).unwrap();
        assert_eq!(
            (disabled.maximum, disabled.recharge, disabled.delay),
            (Some([100.; 2]), Some([0.; 2]), None)
        );
        rows[1].stats = vec!["You cannot gain Energy Shield".into()];
        let prohibited = evaluate_draft(&[], &rows, None).unwrap();
        assert_eq!(
            (prohibited.maximum, prohibited.recharge),
            (Some([0.; 2]), Some([0.; 2]))
        );
        let unknown_item =
            evaluate_draft(&[json!({"slot":"head","name":"Unknown item"})], &[], None).unwrap();
        assert_eq!(unknown_item.maximum, None);
    }
}
