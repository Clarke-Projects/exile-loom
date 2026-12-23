//! Typed projections and the original evidence from the shared native sheet.
use crate::saved_calculation::Calculation;
use builds::calculation_snapshot::RecordedScope;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Stat {
    Strength,
    Dexterity,
    Intelligence,
    MaximumLife,
    MaximumMana,
    ManaRegeneration,
    FireResistanceContribution,
    ColdResistanceContribution,
    LightningResistanceContribution,
    ChaosResistanceContribution,
    Armour,
    Evasion,
    EnergyShield,
    RunicWard,
    RunicWardRegeneration,
    EnergyShieldRecharge,
    EnergyShieldRechargeDelay,
    EnergyShieldRegeneration,
    SpiritPool,
    RecordedSpiritSubtotal,
    KnownSpiritReservation,
    AvailableSpirit,
    ManaFlaskRecovery,
    LifeRecoup,
    ElementalLifeRecoup,
    RecoupSpeed,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Unit {
    Points,
    PerSecond,
    Seconds,
    PercentagePoints,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Value {
    Integer(i64),
    Number(f64),
    IntegerRange([i64; 2]),
    NumberRange([f64; 2]),
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Unavailable {
    MissingBuild(i64),
    RecordedScope(RecordedScope),
    MissingLevel,
    UnverifiedEnergyShield,
    UnverifiedRunicWard,
    UnrecordedRecoup,
    UnverifiedSpiritPool,
    UnverifiedReservation,
    UnsupportedWorkspaceStat,
    Engine(&'static str),
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum EvidenceScope {
    SharedSheet,
    ArmourAndEvasion,
    EnergyShieldSection,
    RunicWardSection,
    LifeRecoupSection,
    SpiritBudget,
    None,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Basis {
    VerifiedSubtotal,
    BeforeAreaPenaltiesAndCaps,
    KnownActiveReservationSubtotal,
    AvailableAfterVerifiedReservation,
}

#[derive(Debug, PartialEq)]
pub struct Explanation {
    pub stat: Stat,
    pub unit: Unit,
    pub value: Result<(Value, Basis), Unavailable>,
    /// Native engine evidence scope: shared/section rows are not presented as
    /// an exact per-stat modifier ledger. Some evidence rows cover other
    /// values in the same section.
    pub evidence_scope: EvidenceScope,
    pub sources: Vec<String>,
    pub limits: Vec<String>,
}

/// Work only from the already calculated result for the chosen explicit set.
/// Never opens a store or recalculates, and never fills unavailable values
/// with zero or with figures from a different recorded scope.
pub fn explain_stat(report: &Calculation, stat: Stat) -> Explanation {
    use Stat::*;
    let unit = match stat {
        ManaRegeneration
        | EnergyShieldRecharge
        | EnergyShieldRegeneration
        | ManaFlaskRecovery
        | RunicWardRegeneration => Unit::PerSecond,
        EnergyShieldRechargeDelay => Unit::Seconds,
        FireResistanceContribution
        | ColdResistanceContribution
        | LightningResistanceContribution
        | ChaosResistanceContribution
        | LifeRecoup
        | ElementalLifeRecoup
        | RecoupSpeed => Unit::PercentagePoints,
        _ => Unit::Points,
    };
    let mut out = Explanation {
        stat,
        unit,
        value: Err(Unavailable::UnsupportedWorkspaceStat),
        evidence_scope: EvidenceScope::None,
        sources: Vec::new(),
        limits: Vec::new(),
    };
    let p = match report {
        Calculation::Workspace(p) => p,
        Calculation::MissingBuild(id) => {
            out.value = Err(Unavailable::MissingBuild(*id));
            return out;
        }
        Calculation::Unavailable { scope, .. } => {
            out.value = Err(Unavailable::RecordedScope(*scope));
            return out;
        }
    };
    let sheet = &p.sheet;
    let known = |value| Ok((value, Basis::VerifiedSubtotal));
    let scalar = |value: Option<i64>| {
        value
            .map(Value::Integer)
            .ok_or(Unavailable::MissingLevel)
            .and_then(known)
    };
    match stat {
        ManaFlaskRecovery => {
            out.limits
                .push("Mana flask recovery is not modeled for this workspace.".into());
        }
        Armour | Evasion => {
            out.evidence_scope = EvidenceScope::ArmourAndEvasion;
            match &sheet.defences {
                Ok(r) => {
                    let armour = stat == Armour;
                    let select = |a, e| if armour { a } else { e };
                    out.value = known(Value::IntegerRange(select(r.armour, r.evasion)));
                    out.sources = r
                        .sources
                        .iter()
                        .filter(|row| select(row.armour, row.evasion) != [0; 2])
                        .map(|row| format!("{}: {}", row.source, row.modifier))
                        .collect();
                    out.limits.extend(r.notes.iter().cloned());
                }
                Err(reason) => out.value = Err(Unavailable::Engine(reason)),
            }
        }
        EnergyShield
        | EnergyShieldRecharge
        | EnergyShieldRechargeDelay
        | EnergyShieldRegeneration => {
            out.evidence_scope = EvidenceScope::EnergyShieldSection;
            match &sheet.energy_shield {
                Ok(r) => {
                    let result = match stat {
                        EnergyShield => r.maximum,
                        EnergyShieldRecharge => r.recharge,
                        EnergyShieldRechargeDelay => r.delay,
                        _ => r.regeneration,
                    };
                    out.value = result
                        .map(Value::NumberRange)
                        .ok_or(Unavailable::UnverifiedEnergyShield)
                        .and_then(known);
                    out.sources.extend(r.sources.iter().cloned());
                    out.limits.extend(r.notes.iter().cloned());
                }
                Err(reason) => out.value = Err(Unavailable::Engine(reason)),
            }
        }
        RunicWard | RunicWardRegeneration => {
            out.evidence_scope = EvidenceScope::RunicWardSection;
            match &sheet.runic_ward {
                Ok(r) => {
                    let result = if stat == RunicWard {
                        r.maximum.map(Value::IntegerRange)
                    } else {
                        r.regeneration.map(Value::NumberRange)
                    };
                    out.value = result
                        .ok_or(Unavailable::UnverifiedRunicWard)
                        .and_then(known);
                    out.sources.extend(r.sources.iter().cloned());
                    out.limits.extend(r.notes.iter().cloned());
                }
                Err(reason) => out.value = Err(Unavailable::Engine(reason)),
            }
        }
        LifeRecoup | ElementalLifeRecoup | RecoupSpeed => {
            out.evidence_scope = EvidenceScope::LifeRecoupSection;
            use calc::life_recoup::{Kind, Recipient};
            let kind = match stat {
                LifeRecoup => Kind::GeneralLife,
                ElementalLifeRecoup => Kind::AdditionalElementalLife,
                _ => Kind::IncreasedRecoupSpeed,
            };
            match &sheet.life_recoup {
                Ok(r) => {
                    out.value = r
                        .known(Recipient::Wearer, kind)
                        .map(Value::Integer)
                        .ok_or(Unavailable::UnrecordedRecoup)
                        .and_then(known);
                    out.sources = r
                        .sources
                        .iter()
                        .filter(|row| row.recipient == Recipient::Wearer && row.kind == kind)
                        .map(|row| row.source.explanation())
                        .collect();
                    out.limits.push("Known player modifiers; does not estimate incoming damage, recovery rate or uptime.".into());
                    out.limits.extend(r.excluded.iter().map(|row| {
                        format!("Excluded {:?}: {}", row.reason, row.source.explanation())
                    }));
                }
                Err(reason) => out.value = Err(Unavailable::Engine(reason)),
            }
        }
        KnownSpiritReservation | AvailableSpirit => {
            out.evidence_scope = EvidenceScope::SpiritBudget;
            let (amount, basis) = if stat == KnownSpiritReservation {
                (
                    p.spirit.known_reserved,
                    Basis::KnownActiveReservationSubtotal,
                )
            } else {
                (p.spirit.available, Basis::AvailableAfterVerifiedReservation)
            };
            out.value = amount
                .map(|n| (Value::Number(n), basis))
                .ok_or(Unavailable::UnverifiedReservation);
            out.sources.extend(p.spirit.lines.iter().cloned());
            out.limits.extend(p.spirit.unresolved.iter().cloned());
        }
        _ => {
            out.evidence_scope = EvidenceScope::SharedSheet;
            out.sources.extend(sheet.sources.iter().cloned());
            out.limits.extend(sheet.omitted.iter().cloned());
            out.limits.extend(
                sheet
                    .omitted_passives
                    .iter()
                    .map(|r| format!("{} (#{}) · {}", r.name, r.id, r.text)),
            );
            out.value = match stat {
                Strength => known(Value::Integer(sheet.attributes[0])),
                Dexterity => known(Value::Integer(sheet.attributes[1])),
                Intelligence => known(Value::Integer(sheet.attributes[2])),
                MaximumLife => scalar(sheet.known_life),
                MaximumMana => scalar(sheet.known_mana),
                ManaRegeneration => sheet
                    .known_mana_regen
                    .map(Value::Number)
                    .ok_or(Unavailable::MissingLevel)
                    .and_then(known),
                SpiritPool => sheet
                    .spirit_pool
                    .map(Value::Number)
                    .ok_or(Unavailable::UnverifiedSpiritPool)
                    .and_then(known),
                RecordedSpiritSubtotal => known(Value::Integer(sheet.known_spirit)),
                FireResistanceContribution
                | ColdResistanceContribution
                | LightningResistanceContribution
                | ChaosResistanceContribution => {
                    let i = match stat {
                        FireResistanceContribution => 0,
                        ColdResistanceContribution => 1,
                        LightningResistanceContribution => 2,
                        _ => 3,
                    };
                    Ok((
                        Value::Integer(sheet.resistance_contributions[i]),
                        Basis::BeforeAreaPenaltiesAndCaps,
                    ))
                }
                _ => Err(Unavailable::UnsupportedWorkspaceStat),
            };
        }
    }
    out
}
