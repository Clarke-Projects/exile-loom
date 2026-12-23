//! Known additive Life recoup stats, not an incoming damage or recovery model.

use crate::skill_system::GearContext;
use serde_json::Value;
use std::collections::BTreeSet;

const GENERAL_KEY: &str = "damage_taken_goes_to_life_over_4_seconds_%";
const ELEMENTAL_KEY: &str = "elemental_damage_taken_%_recouped_as_life";
const SPEED_KEY: &str = "recoup_speed_+%";

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Recipient {
    Wearer,
    Minions,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Kind {
    GeneralLife,
    AdditionalElementalLife,
    IncreasedRecoupSpeed,
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct Subtotal {
    pub general_life_pct: i64,
    pub additional_elemental_life_pct: i64,
    pub increased_speed_pct: i64,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum EquipmentEvidence {
    CheckedOrdinaryRoll,
    FixedImplicit,
    CheckedSocket,
    VerifiedSnapshotStat,
    TooltipOnly,
}

#[derive(Debug, Eq, PartialEq)]
pub enum Source {
    Passive {
        node: String,
        name: String,
        text: String,
    },
    Item {
        slot: String,
        id: Option<String>,
        name: String,
        stat: String,
        evidence: EquipmentEvidence,
    },
}

#[derive(Debug, Eq, PartialEq)]
pub struct Contribution {
    pub recipient: Recipient,
    pub kind: Kind,
    pub percent: i64,
    pub source: Source,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Reason {
    UncheckedUnique,
    UnverifiedItemRoll,
    UnverifiedOwnershipTransfer,
    ConditionalOrUnsupported,
}

#[derive(Debug, Eq, PartialEq)]
pub struct Excluded {
    pub source: Source,
    pub reason: Reason,
}

/// Known amounts only. Excluded effects are not zero and are not assumed
/// active. This does not estimate recovery timing, rate, location or uptime.
#[derive(Debug, Default, Eq, PartialEq)]
pub struct Report {
    pub wearer: Subtotal,
    pub minions: Subtotal,
    pub sources: Vec<Contribution>,
    pub excluded: Vec<Excluded>,
}

impl Report {
    pub fn known(&self, recipient: Recipient, kind: Kind) -> Option<i64> {
        self.sources
            .iter()
            .any(|entry| entry.recipient == recipient && entry.kind == kind)
            .then(|| {
                let v = match recipient {
                    Recipient::Wearer => self.wearer,
                    Recipient::Minions => self.minions,
                };
                match kind {
                    Kind::GeneralLife => v.general_life_pct,
                    Kind::AdditionalElementalLife => v.additional_elemental_life_pct,
                    Kind::IncreasedRecoupSpeed => v.increased_speed_pct,
                }
            })
    }
}
impl Source {
    pub fn explanation(&self) -> String {
        match self {
            Self::Passive { node, name, text } => format!("{name} · #{node}: {text}"),
            Self::Item {
                name,
                slot,
                stat,
                evidence,
                ..
            } => format!("{name} · {slot}: {stat} ({evidence:?})"),
        }
    }
}

pub struct Passive<'a> {
    pub id: &'a str,
    pub name: &'a str,
    /// Exact allocated tree rows, optionally already stripped of game markup.
    pub lines: &'a [String],
}

fn normalize(line: &str) -> String {
    const MARKUP: [(&str, &str); 7] = [
        ("[recoup|recouped]", "recouped"),
        ("[recoup]", "recoup"),
        ("[minion|minions]", "minions"),
        ("[elementaldamage|elemental damage]", "elemental damage"),
        ("[energyshield|energy shield]", "energy shield"),
        ("[physical]", "physical"),
        ("[equipped]", "equipped"),
    ];
    let mut line = line.trim().to_ascii_lowercase();
    for (token, text) in MARKUP {
        line = line.replace(token, text);
    }
    line.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn bounded(n: i64) -> Option<i64> {
    (0..=1000).contains(&n).then_some(n)
}

fn passive(line: &str) -> Option<(Recipient, Kind, i64)> {
    if let Some(value) = line
        .strip_prefix("minions recoup ")
        .and_then(|line| line.strip_suffix("% of damage taken as life"))
    {
        return Some((
            Recipient::Minions,
            Kind::GeneralLife,
            bounded(value.parse().ok()?)?,
        ));
    }
    let (value, effect) = line.split_once("% ")?;
    let value = bounded(value.parse().ok()?)?;
    let kind = match effect {
        "of damage taken recouped as life"
        | "of damage taken recouped as life, mana and energy shield" => Kind::GeneralLife,
        "of elemental damage taken recouped as life" => Kind::AdditionalElementalLife,
        "increased speed of recoup effects" => Kind::IncreasedRecoupSpeed,
        _ => return None,
    };
    Some((Recipient::Wearer, kind, value))
}

fn stat_kind(key: &str) -> Option<Kind> {
    Some(match key {
        GENERAL_KEY => Kind::GeneralLife,
        ELEMENTAL_KEY => Kind::AdditionalElementalLife,
        SPEED_KEY => Kind::IncreasedRecoupSpeed,
        _ => return None,
    })
}

fn is_relevant(line: &str) -> bool {
    line.contains("recoup") && (line.contains("life") || line.contains("speed"))
}

impl Report {
    fn push(&mut self, recipient: Recipient, kind: Kind, percent: i64, source: Source) {
        let target = match recipient {
            Recipient::Wearer => &mut self.wearer,
            Recipient::Minions => &mut self.minions,
        };
        let value = match kind {
            Kind::GeneralLife => &mut target.general_life_pct,
            Kind::AdditionalElementalLife => &mut target.additional_elemental_life_pct,
            Kind::IncreasedRecoupSpeed => &mut target.increased_speed_pct,
        };
        *value += percent;
        self.sources.push(Contribution {
            recipient,
            kind,
            percent,
            source,
        });
    }
}

fn wearable(slot: &str) -> bool {
    matches!(
        slot,
        "main"
            | "off"
            | "head"
            | "body"
            | "gloves"
            | "boots"
            | "belt"
            | "amulet"
            | "ring1"
            | "ring2"
    )
}

fn evaluate_inner(
    passives: &[Passive<'_>],
    gear: GearContext<'_>,
    verified_snapshot: bool,
) -> Result<Report, &'static str> {
    gear.validate_slots()?;
    let mut report = Report::default();
    let mut seen = BTreeSet::new();
    let talisman = passives.iter().any(|node| {
        node.id == crate::passive_coverage::NECROMANTIC_TALISMAN
            && node.name == "Necromantic Talisman"
            && node.lines.iter().any(|line| {
                normalize(line)
                    == "all bonuses from equipped amulet apply to your minions instead of you"
            })
    });
    for node in passives {
        for raw in node.lines.iter().flat_map(|text| text.lines()) {
            let line = normalize(raw);
            if !seen.insert((node.id, line.clone())) || !is_relevant(&line) {
                continue;
            }
            let source = Source::Passive {
                node: node.id.to_owned(),
                name: node.name.to_owned(),
                text: raw.trim().to_owned(),
            };
            if let Some((recipient, kind, percent)) = passive(&line) {
                report.push(recipient, kind, percent, source);
            } else {
                report.excluded.push(Excluded {
                    source,
                    reason: Reason::ConditionalOrUnsupported,
                });
            }
        }
    }

    for item in gear.wearer_rows() {
        let slot = item["slot"].as_str().unwrap_or_default();
        let unique = item["rarity"] == "Unique";
        let checked = item["catalog_base_units"] == true;
        let ordinary = !unique && checked && item["craft_exact"] == true;
        let source = |stat: &str, evidence| Source::Item {
            slot: slot.to_owned(),
            id: item["id"].as_str().map(str::to_owned),
            name: item["name"]
                .as_str()
                .unwrap_or("Unnamed equipment")
                .to_owned(),
            stat: stat.to_owned(),
            evidence,
        };
        let fields = if verified_snapshot {
            &[("stats", EquipmentEvidence::VerifiedSnapshotStat, true)][..]
        } else {
            &[
                (
                    "fixed_implicit_stats",
                    EquipmentEvidence::FixedImplicit,
                    checked,
                ),
                (
                    "craft_stats",
                    EquipmentEvidence::CheckedOrdinaryRoll,
                    ordinary,
                ),
                ("socket_stats", EquipmentEvidence::CheckedSocket, checked),
            ][..]
        };
        for &(field, evidence, is_checked) in fields {
            for stat in item[field].as_array().into_iter().flatten() {
                let Some(key) = stat[0].as_str() else {
                    continue;
                };
                let Some(kind) = stat_kind(key) else {
                    if is_relevant(&normalize(stat[2].as_str().unwrap_or_default()))
                        || (key.contains("recoup")
                            && (key.contains("life") || key.contains("speed")))
                        || key.contains("goes_to_life_over_4_seconds")
                    {
                        report.excluded.push(Excluded {
                            source: source(key, evidence),
                            reason: Reason::ConditionalOrUnsupported,
                        });
                    }
                    continue;
                };
                let source = source(key, evidence);
                let value = stat[1].as_i64().and_then(bounded);
                // A flask/charm row does not establish that its effect is active.
                let reason = if !wearable(slot) {
                    Some(Reason::ConditionalOrUnsupported)
                } else if talisman && slot == "amulet" {
                    Some(Reason::UnverifiedOwnershipTransfer)
                } else if !is_checked || value.is_none() {
                    Some(if unique {
                        Reason::UncheckedUnique
                    } else {
                        Reason::UnverifiedItemRoll
                    })
                } else {
                    None
                };
                if let Some(reason) = reason {
                    report.excluded.push(Excluded { source, reason });
                } else if let Some(percent) = value {
                    report.push(Recipient::Wearer, kind, percent, source);
                }
            }
        }
        // Never derive a numeric stat from tooltip strings. Preserve possible
        // recoup lines of unchecked items for both stat views to explain.
        if !verified_snapshot && !ordinary {
            for line in item["lines"]
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(Value::as_str)
                .flat_map(str::lines)
            {
                if is_relevant(&normalize(line)) {
                    report.excluded.push(Excluded {
                        source: source(line, EquipmentEvidence::TooltipOnly),
                        reason: if unique {
                            Reason::UncheckedUnique
                        } else {
                            Reason::UnverifiedItemRoll
                        },
                    });
                }
            }
        }
    }
    Ok(report)
}

pub fn evaluate(passives: &[Passive<'_>], gear: GearContext<'_>) -> Result<Report, &'static str> {
    evaluate_inner(passives, gear, false)
}

/// The bundled snapshot is independently verified against its pinned gear
/// projection before any native stat rows can contribute. Other captures and
/// imports are not exact item evidence.
pub fn evaluate_snapshot(
    passives: &[Passive<'_>],
    snapshot: &Value,
) -> Result<Report, &'static str> {
    let checked = crate::checked_snapshot_equipment(snapshot)?;
    evaluate_inner(passives, GearContext::checked_recorded(&checked)?, true)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::skill_system::ActiveWeaponSet;
    use serde_json::json;

    #[test]
    fn exact_frostguard_route_and_lunar_roll_keep_wearer_and_minion_separate() {
        let fixture: Value =
            serde_json::from_str(include_str!("../test-data/frostguard-lich-recoup.json")).unwrap();
        let routes = fixture
            .as_array()
            .unwrap()
            .iter()
            .map(|row| {
                let lines = row["stats"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .map(|v| v.as_str().unwrap().to_owned())
                    .collect::<Vec<_>>();
                (
                    row["id"].as_str().unwrap(),
                    row["name"].as_str().unwrap(),
                    lines,
                )
            })
            .collect::<Vec<_>>();
        let passives = routes
            .iter()
            .map(|(id, name, lines)| Passive { id, name, lines })
            .collect::<Vec<_>>();
        let gear = [
            json!({"id":"Metadata/Items/Amulets/FourAmulet6","name":"Lunar Amulet","slot":"amulet",
                "rarity":"Rare","catalog_base_units":true,"craft_exact":true,
                "craft_stats":[[GENERAL_KEY,24,"(22-24)% of Damage taken Recouped as Life"]]
            }),
        ];
        let tree = evaluate(
            &passives,
            GearContext::from_selected_set(ActiveWeaponSet::I, &[]),
        )
        .unwrap();
        assert_eq!(tree.wearer.general_life_pct, 60);
        let all = evaluate(
            &passives,
            GearContext::from_selected_set(ActiveWeaponSet::I, &gear),
        )
        .unwrap();
        assert_eq!(
            all.wearer,
            Subtotal {
                general_life_pct: 84,
                additional_elemental_life_pct: 20,
                increased_speed_pct: 61
            }
        );
        assert_eq!(
            all.minions,
            Subtotal {
                general_life_pct: 15,
                ..Default::default()
            }
        );
        assert!(all.excluded.is_empty());
        assert!(all.sources.iter().any(|entry| matches!(&entry.source,Source::Item{slot,stat,evidence:EquipmentEvidence::CheckedOrdinaryRoll,..} if slot=="amulet" && stat==GENERAL_KEY)));
    }

    #[test]
    fn only_checked_typed_gear_contributes_in_the_selected_set() {
        let known = json!({"slot":"amulet","catalog_base_units":true,"craft_exact":true,"rarity":"Rare",
            "craft_stats":[[GENERAL_KEY,24],[ELEMENTAL_KEY,18],[SPEED_KEY,10]]});
        let unique = json!({"slot":"belt","catalog_base_units":true,"craft_exact":true,"rarity":"Unique",
            "craft_stats":[[GENERAL_KEY,100]],
            "lines":["(35-100)% of Damage taken Recouped as Life","40% increased speed of Recoup Effects"]});
        let unknown = json!({"slot":"ring1","catalog_base_units":true,"craft_exact":false,"rarity":"Rare",
            "craft_stats":[[GENERAL_KEY,24]]});
        let malformed = json!({"slot":"ring2","catalog_base_units":true,"craft_exact":true,"rarity":"Rare",
            "craft_stats":[[GENERAL_KEY,[22,24]],[SPEED_KEY,-50]]});
        let flask = json!({"slot":"life","catalog_base_units":true,"craft_exact":true,"rarity":"Rare",
            "craft_stats":[[GENERAL_KEY,200]]});
        let set_i = [known.clone(), unique.clone(), unknown, malformed, flask];
        let set_ii = [unique];
        let i = evaluate(
            &[],
            GearContext::from_selected_set(ActiveWeaponSet::I, &set_i),
        )
        .unwrap();
        let ii = evaluate(
            &[],
            GearContext::from_selected_set(ActiveWeaponSet::II, &set_ii),
        )
        .unwrap();
        assert_eq!(
            i.wearer,
            Subtotal {
                general_life_pct: 24,
                additional_elemental_life_pct: 18,
                increased_speed_pct: 10
            }
        );
        assert_eq!(ii.wearer, Subtotal::default());
        assert!(
            i.excluded
                .iter()
                .any(|v| v.reason == Reason::UncheckedUnique)
        );
        assert!(
            i.excluded
                .iter()
                .any(|v| v.reason == Reason::UnverifiedItemRoll)
        );
        assert!(
            i.excluded
                .iter()
                .any(|v| v.reason == Reason::ConditionalOrUnsupported)
        );
        let duplicate = [known.clone(), known];
        assert!(
            evaluate(
                &[],
                GearContext::from_selected_set(ActiveWeaponSet::I, &duplicate)
            )
            .is_err()
        );
    }

    #[test]
    fn conditions_damage_prevention_and_unrouted_amulet_ownership_do_not_change_wearer() {
        let conditional = [
            "30% of Damage taken Recouped as Life while Channelling",
            "5% of Physical Damage prevented Recouped as Life",
            "20% of Damage taken from Deflected Hits Recouped as Life",
            "25% increased speed of Recoup Effects while you are on Full Life",
            "10% of Elemental Damage taken Recouped as Energy Shield",
        ]
        .map(str::to_owned);
        let talisman = [
            "All bonuses from [Equipped] Amulet apply to your [Minion|Minions] instead of you"
                .to_owned(),
        ];
        let amulet = [
            json!({"slot":"amulet","catalog_base_units":true,"craft_exact":true,"rarity":"Rare",
            "craft_stats":[[GENERAL_KEY,24]]}),
        ];
        let p = [
            Passive {
                id: "34940",
                name: "Conditional test",
                lines: &conditional,
            },
            Passive {
                id: crate::passive_coverage::NECROMANTIC_TALISMAN,
                name: "Necromantic Talisman",
                lines: &talisman,
            },
        ];
        let report = evaluate(
            &p,
            GearContext::from_selected_set(ActiveWeaponSet::I, &amulet),
        )
        .unwrap();
        assert_eq!(report.wearer, Subtotal::default());
        assert_eq!(report.minions, Subtotal::default());
        assert_eq!(report.excluded.len(), 5);
        assert!(
            report
                .excluded
                .iter()
                .any(|v| v.reason == Reason::UnverifiedOwnershipTransfer)
        );
    }

    #[test]
    fn snapshot_will_not_relabel_injected_item_stats_as_verified() {
        let mut snapshot = crate::planned();
        assert!(evaluate_snapshot(&[], &snapshot).is_ok());
        snapshot["items"][0]["stats"]
            .as_array_mut()
            .unwrap()
            .push(json!([GENERAL_KEY, 99, "fake"]));
        assert!(evaluate_snapshot(&[], &snapshot).is_err());
    }
}
