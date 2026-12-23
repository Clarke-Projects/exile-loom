//! Bounded protocol projections of the same saved workspace sheet as GTK.
//! No fixture substitution, raw workspace serialization or DPS inference.
use app_core::{
    saved_calculation::{self, Calculation, SavedRevisions},
    stat_explanation::{
        Basis, EvidenceScope, Explanation, Stat, Unavailable, Unit, Value as StatValue,
    },
};
use builds::calculation_snapshot::{Read, RecordedScope};
use calc::skill_system::ActiveWeaponSet;
use serde_json::{Map, Value, json};
use std::path::Path;

pub const SECTIONS: &[&str] = &[
    "attributes",
    "resources",
    "defences",
    "resistances",
    "spirit",
];
const ROWS: &[(&str, Stat, &str)] = &[
    ("strength", Stat::Strength, "attributes"),
    ("dexterity", Stat::Dexterity, "attributes"),
    ("intelligence", Stat::Intelligence, "attributes"),
    ("maximum_life", Stat::MaximumLife, "resources"),
    ("maximum_mana", Stat::MaximumMana, "resources"),
    ("mana_regeneration", Stat::ManaRegeneration, "resources"),
    ("mana_flask_recovery", Stat::ManaFlaskRecovery, "resources"),
    ("life_recoup", Stat::LifeRecoup, "resources"),
    (
        "elemental_life_recoup",
        Stat::ElementalLifeRecoup,
        "resources",
    ),
    ("recoup_speed", Stat::RecoupSpeed, "resources"),
    (
        "fire_resistance_contribution",
        Stat::FireResistanceContribution,
        "resistances",
    ),
    (
        "cold_resistance_contribution",
        Stat::ColdResistanceContribution,
        "resistances",
    ),
    (
        "lightning_resistance_contribution",
        Stat::LightningResistanceContribution,
        "resistances",
    ),
    (
        "chaos_resistance_contribution",
        Stat::ChaosResistanceContribution,
        "resistances",
    ),
    ("armour", Stat::Armour, "defences"),
    ("evasion", Stat::Evasion, "defences"),
    ("energy_shield", Stat::EnergyShield, "defences"),
    ("runic_ward", Stat::RunicWard, "defences"),
    (
        "runic_ward_regeneration",
        Stat::RunicWardRegeneration,
        "defences",
    ),
    (
        "energy_shield_recharge",
        Stat::EnergyShieldRecharge,
        "defences",
    ),
    (
        "energy_shield_recharge_delay",
        Stat::EnergyShieldRechargeDelay,
        "defences",
    ),
    (
        "energy_shield_regeneration",
        Stat::EnergyShieldRegeneration,
        "defences",
    ),
    ("spirit_pool", Stat::SpiritPool, "spirit"),
    (
        "recorded_spirit_subtotal",
        Stat::RecordedSpiritSubtotal,
        "spirit",
    ),
    (
        "known_spirit_reservation",
        Stat::KnownSpiritReservation,
        "spirit",
    ),
    ("available_spirit", Stat::AvailableSpirit, "spirit"),
];

pub fn schema(detail: bool) -> Value {
    let pick = if detail { "stat" } else { "section" };
    let allowed: Vec<&str> = if detail {
        ROWS.iter().map(|r| r.0).collect()
    } else {
        SECTIONS.to_vec()
    };
    json!({
        "build_id":{"type":"integer","minimum":0},
        "weapon_set":{"type":"string","enum":["I","II"]},
        "expected":{"type":"object","additionalProperties":false,
          "properties":{
            "workspace_rev":{"type":"integer","minimum":0},
            "route_rev":{"type":"integer","minimum":0},
            "campaign_rev":{"type":"integer","minimum":0},
            "dataset":{"type":"string","const":catalog::DATASET},
            "catalog_release":{"type":"string","minLength":1,"maxLength":160}
          }, "required":["workspace_rev","route_rev","campaign_rev","dataset","catalog_release"]},
        (pick): {"type":"string","enum":allowed},
    })
}
fn release_name(release: &Path) -> Result<&str, String> {
    release
        .file_name()
        .and_then(|n| n.to_str())
        .filter(|n| !n.is_empty() && n.len() <= 160)
        .ok_or_else(|| "The verified catalog has no bounded release identity.".into())
}
pub(super) fn pins(rev: SavedRevisions, release: &Path) -> Result<Value, String> {
    Ok(
        json!({"workspace_rev":rev.workspace.unwrap_or(0), "route_rev":rev.route.unwrap_or(0),
        "campaign_rev":rev.campaign.unwrap_or(0), "dataset":catalog::DATASET, "catalog_release":release_name(release)?}),
    )
}
pub fn pin_for_build(
    store: &builds::Store,
    release: &Path,
    id: i64,
) -> Result<Option<Value>, String> {
    match store
        .calculation_snapshot(id, release)
        .map_err(|_| "Cannot read the selected saved scope.")?
    {
        Some(Read::Workspace(s)) if !s.build.archived => Ok(Some(pins(
            SavedRevisions {
                workspace: s.workspace.as_ref().map(|r| r.0),
                route: s.route.as_ref().map(|r| r.0),
                campaign: s.campaign.as_ref().map(|r| r.0),
            },
            release,
        )?)),
        _ => Ok(None),
    }
}
pub(super) fn scope(s: RecordedScope) -> &'static str {
    match s {
        RecordedScope::Workspace => "workspace",
        RecordedScope::BuiltinPlan => "builtin_plan",
        RecordedScope::NativeSnapshot => "native_snapshot",
        RecordedScope::ImportedReference => "imported_reference",
    }
}
fn limited(input: &[String]) -> (Vec<String>, bool) {
    let mut truncated = input.len() > 16;
    let rows = input
        .iter()
        .take(16)
        .map(|s| {
            let shortened: String = s.chars().take(240).collect();
            truncated |= shortened.len() != s.len();
            shortened
        })
        .collect();
    (rows, truncated)
}
fn stat_json(e: Explanation, describe: bool) -> Value {
    let unit = match e.unit {
        Unit::Points => "points",
        Unit::PerSecond => "per_second",
        Unit::Seconds => "seconds",
        Unit::PercentagePoints => "percentage_points",
    };
    let mut row = match e.value {
        Ok((v, basis)) => {
            let value = match v {
                StatValue::Integer(n) => json!(n),
                StatValue::Number(n) => json!(n),
                StatValue::IntegerRange(r) => json!(r),
                StatValue::NumberRange(r) => json!(r),
            };
            let basis = match basis {
                Basis::VerifiedSubtotal => "verified_subtotal",
                Basis::BeforeAreaPenaltiesAndCaps => "before_area_penalties_and_caps",
                Basis::KnownActiveReservationSubtotal => "known_active_reservation_subtotal",
                Basis::AvailableAfterVerifiedReservation => "available_after_verified_reservation",
            };
            json!({"status":"verified_subtotal","unit":unit,"value":value,"basis":basis})
        }
        Err(reason) => {
            let reason = match reason {
                Unavailable::MissingBuild(_) => "missing_build",
                Unavailable::RecordedScope(s) => scope(s),
                Unavailable::MissingLevel => "missing_level",
                Unavailable::UnverifiedEnergyShield => "unverified_energy_shield",
                Unavailable::UnverifiedRunicWard => "unverified_runic_ward",
                Unavailable::UnrecordedRecoup => "unrecorded_recoup",
                Unavailable::UnverifiedSpiritPool => "unverified_spirit_pool",
                Unavailable::UnverifiedReservation => "unverified_reservation",
                Unavailable::UnsupportedWorkspaceStat => "unsupported_workspace_stat",
                Unavailable::Engine(_) => "engine_unavailable",
            };
            json!({"status":"unavailable","unit":unit,"reason":reason})
        }
    };
    if describe {
        let (sources, cut_sources) = limited(&e.sources);
        let (limits, cut_limits) = limited(&e.limits);
        row["sources"] = json!(sources);
        row["limits"] = json!(limits);
        row["truncated"] = json!(cut_sources || cut_limits);
        row["evidence_scope"] = json!(match e.evidence_scope {
            EvidenceScope::SharedSheet => "shared_sheet",
            EvidenceScope::ArmourAndEvasion => "armour_and_evasion",
            EvidenceScope::EnergyShieldSection => "energy_shield_section",
            EvidenceScope::RunicWardSection => "runic_ward_section",
            EvidenceScope::LifeRecoupSection => "life_recoup_section",
            EvidenceScope::SpiritBudget => "spirit_budget",
            EvidenceScope::None => "none",
        });
    }
    row
}
pub(super) fn expected_pin<'a>(
    value: Option<&'a Value>,
    release: &Path,
) -> Result<&'a Map<String, Value>, String> {
    let expected = value
        .and_then(Value::as_object)
        .ok_or("Supply exact expected calculation pins from get_build.")?;
    if expected.len() != 5
        || expected.get("dataset").and_then(Value::as_str) != Some(catalog::DATASET)
        || expected.get("catalog_release").and_then(Value::as_str) != Some(release_name(release)?)
        || ["workspace_rev", "route_rev", "campaign_rev"]
            .iter()
            .any(|k| {
                expected
                    .get(*k)
                    .and_then(Value::as_i64)
                    .is_none_or(|n| n < 0)
            })
    {
        return Err("Supply exact dataset, catalog release, and nonnegative workspace/route/campaign revisions.".into());
    }
    Ok(expected)
}

pub fn read(
    store: &builds::Store,
    release: &Path,
    args: &Map<String, Value>,
    detail: bool,
) -> Result<Value, String> {
    let key = if detail { "stat" } else { "section" };
    if args.len() != 4
        || !args
            .keys()
            .all(|k| matches!(k.as_str(), "build_id" | "weapon_set" | "expected") || k == key)
    {
        return Err(format!(
            "Expected only build_id, weapon_set, expected, and {key}."
        ));
    }
    let id = args
        .get("build_id")
        .and_then(Value::as_i64)
        .filter(|n| *n >= 0)
        .ok_or("Select a nonnegative saved build ID.")?;
    let (set, set_name) = match args.get("weapon_set").and_then(Value::as_str) {
        Some("I") => (ActiveWeaponSet::I, "I"),
        Some("II") => (ActiveWeaponSet::II, "II"),
        _ => return Err("Select weapon set I or II explicitly.".into()),
    };
    let selected = args
        .get(key)
        .and_then(Value::as_str)
        .ok_or("Select a supported calculation output.")?;
    let selected_stat = ROWS.iter().find(|row| row.0 == selected);
    if detail && selected_stat.is_none() || !detail && !SECTIONS.contains(&selected) {
        return Err(
            "That stat or section is not supported. Whole-build DPS is not produced by this sheet."
                .into(),
        );
    }
    let expected = expected_pin(args.get("expected"), release)?;
    let calc = saved_calculation::calculate_build(store, release, id, set)
        .map_err(|_| "The selected workspace could not be calculated from verified saved data.")?;
    let actual = match &calc {
        Calculation::MissingBuild(_) => {
            return Ok(
                json!({"status":"unavailable","reason":"missing_build", "build_id":id, "weapon_set":set_name}),
            );
        }
        Calculation::Unavailable { scope: s, .. } => {
            return Ok(
                json!({"status":"unavailable","reason":scope(*s), "build_id":id, "weapon_set":set_name}),
            );
        }
        Calculation::Workspace(r) => pins(r.revisions, release)?,
    };
    if actual.as_object() != Some(expected) {
        return Ok(
            json!({"status":"stale","reason":"Re-read get_build for current calculation pins."}),
        );
    }
    let output = project_calculation(&calc, selected, detail)?;
    Ok(
        json!({"status":"calculated","build_id":id,"weapon_set":set_name,"pins":actual,(key):selected,
        "output":output,"scope":"typed native saved workspace sheet; whole-build DPS not modeled here"}),
    )
}

/// Serialize the same native stat explanation for an in-memory saved or candidate report.
pub(super) fn project_calculation(
    calc: &Calculation,
    selected: &str,
    detail: bool,
) -> Result<Value, String> {
    let selected_stat = ROWS.iter().find(|row| row.0 == selected);
    if detail && selected_stat.is_none() || !detail && !SECTIONS.contains(&selected) {
        return Err("Unknown workspace stat scope".into());
    }
    Ok(
        if let Some((_, stat, _)) = selected_stat.filter(|_| detail) {
            stat_json(saved_calculation::explain_stat(calc, *stat), true)
        } else {
            Value::Object(
                ROWS.iter()
                    .filter(|row| row.2 == selected)
                    .map(|(name, stat, _)| {
                        (
                            (*name).into(),
                            stat_json(saved_calculation::explain_stat(calc, *stat), false),
                        )
                    })
                    .collect(),
            )
        },
    )
}
