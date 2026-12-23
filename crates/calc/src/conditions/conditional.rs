//! Typed, explicit hypothetical conditions. A conditional modifier is never
//! merged into the unconditional sheet merely because its source is equipped.
use super::{Condition, Effects, Metric, Operation, modifier_term, numeric};
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, Eq, PartialEq, Ord, PartialOrd, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Fact {
    EnemyBleeding,
    EnemyPoisoned,
    EnemyNotPoisoned,
    EnemyFrozen,
    EnemyChilled,
    EnemyShocked,
    EnemyIgnited,
    EnemyBlinded,
    EnemyPinned,
    EnemyDazed,
    EnemyMaimed,
    EnemyHeavyStunned,
    EnemyStunned,
    EnemyExposed,
    EnemySlowed,
    EnemyFullLife,
    EnemyFullyArmourBroken,
    EnemySunderedArmour,
    EnemyOnChilledGround,
    EnemyOnShockedGround,
    EnemyOnIgnitedGround,
    EnemyOnJaggedGround,
    EnemyWithinTwoMetres,
    EnemyConstruct,
    EnemyParried,
    CriticalHit,
    Attack,
    Spell,
    FireSkill,
    Melee,
    Projectile,
    Fragment,
    EmpoweredAttack,
    Parry,
    ReadiedSkill,
    AmbushingSkill,
    Hazard,
    Ballista,
    Mace,
    Quarterstaff,
    MinionAction,
    MinionRevivedRecently,
    PlayerShapeshifted,
    PlayerShapeshiftedRecently,
    PlayerConsumedBleedingRecently,
    EveryFifthAttack,
    EnemyImmobilised,
    EnemyElectrocuted,
    EnemyDrenched,
    EnemyMoving,
    EnemyPrimedElectrocution,
    EnemyNotWithered,
    EnemyBleedingAggravated,
}
impl Fact {
    pub fn label(self) -> &'static str {
        match self {
            Self::EnemyBleeding => "Enemy bleeding",
            Self::EnemyPoisoned => "Enemy poisoned",
            Self::EnemyNotPoisoned => "Enemy not poisoned",
            Self::EnemyFrozen => "Enemy frozen",
            Self::EnemyChilled => "Enemy chilled",
            Self::EnemyShocked => "Enemy shocked",
            Self::EnemyIgnited => "Enemy ignited",
            Self::EnemyBlinded => "Enemy blinded",
            Self::EnemyPinned => "Enemy pinned",
            Self::EnemyDazed => "Enemy dazed",
            Self::EnemyMaimed => "Enemy maimed",
            Self::EnemyHeavyStunned => "Enemy heavily stunned",
            Self::EnemyStunned => "Enemy stunned",
            Self::EnemyExposed => "Enemy exposed",
            Self::EnemySlowed => "Enemy slowed",
            Self::EnemyFullLife => "Enemy at full life",
            Self::EnemyFullyArmourBroken => "Enemy fully armour broken",
            Self::EnemySunderedArmour => "Enemy sundered armour (fully broken)",
            Self::EnemyOnChilledGround => "Enemy on chilled ground",
            Self::EnemyOnShockedGround => "Enemy on shocked ground",
            Self::EnemyOnIgnitedGround => "Enemy on ignited ground",
            Self::EnemyOnJaggedGround => "Enemy on jagged ground",
            Self::EnemyWithinTwoMetres => "Enemy within two metres",
            Self::EnemyConstruct => "Enemy is a construct",
            Self::EnemyParried => "Enemy parried",
            Self::CriticalHit => "Critical hit",
            Self::Attack => "Attack",
            Self::Spell => "Spell",
            Self::FireSkill => "Fire skill",
            Self::Melee => "Melee damage",
            Self::Projectile => "Projectile",
            Self::Fragment => "Fragment skill",
            Self::EmpoweredAttack => "Empowered attack",
            Self::Parry => "Parry",
            Self::ReadiedSkill => "Used while readied",
            Self::AmbushingSkill => "Ambushing skill",
            Self::Hazard => "Hazard",
            Self::Ballista => "Ballista",
            Self::Mace => "Mace",
            Self::Quarterstaff => "Quarterstaff",
            Self::MinionAction => "Minion action",
            Self::MinionRevivedRecently => "Minion revived recently",
            Self::PlayerShapeshifted => "Player shapeshifted",
            Self::PlayerShapeshiftedRecently => "Player shapeshifted to animal recently",
            Self::PlayerConsumedBleedingRecently => "Player consumed bleeding recently",
            Self::EveryFifthAttack => "Every fifth attack",
            Self::EnemyImmobilised => "Enemy immobilised",
            Self::EnemyElectrocuted => "Enemy electrocuted",
            Self::EnemyDrenched => "Enemy drenched",
            Self::EnemyMoving => "Enemy moving",
            Self::EnemyPrimedElectrocution => "Enemy primed for electrocution",
            Self::EnemyNotWithered => "Enemy not withered",
            Self::EnemyBleedingAggravated => "Enemy bleeding aggravated",
        }
    }
    pub const USER: &'static [Self] = &[
        Self::EnemyBleeding,
        Self::EnemyPoisoned,
        Self::EnemyNotPoisoned,
        Self::EnemyFrozen,
        Self::EnemyChilled,
        Self::EnemyShocked,
        Self::EnemyIgnited,
        Self::EnemyBlinded,
        Self::EnemyPinned,
        Self::EnemyDazed,
        Self::EnemyMaimed,
        Self::EnemyHeavyStunned,
        Self::EnemyStunned,
        Self::EnemyExposed,
        Self::EnemySlowed,
        Self::EnemyFullLife,
        Self::EnemyFullyArmourBroken,
        Self::EnemySunderedArmour,
        Self::EnemyOnChilledGround,
        Self::EnemyOnShockedGround,
        Self::EnemyOnIgnitedGround,
        Self::EnemyOnJaggedGround,
        Self::EnemyWithinTwoMetres,
        Self::EnemyConstruct,
        Self::EnemyParried,
        Self::PlayerShapeshifted,
        Self::PlayerShapeshiftedRecently,
        Self::PlayerConsumedBleedingRecently,
        Self::MinionRevivedRecently,
        Self::EveryFifthAttack,
        Self::ReadiedSkill,
        Self::EnemyImmobilised,
        Self::EnemyElectrocuted,
        Self::EnemyDrenched,
        Self::EnemyMoving,
        Self::EnemyPrimedElectrocution,
        Self::EnemyNotWithered,
        Self::EnemyBleedingAggravated,
    ];
}
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Mode {
    Increased,
    More,
    Added,
}
impl From<Mode> for Operation {
    fn from(m: Mode) -> Self {
        match m {
            Mode::Increased => Self::Increased,
            Mode::More => Self::More,
            Mode::Added => Self::Added,
        }
    }
}
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Rule {
    pub requires: Vec<Fact>,
    pub condition: Condition,
    pub metric: Metric,
    pub operation: Mode,
    pub value: f64,
    pub source: String,
}
impl Rule {
    pub fn description(&self) -> String {
        let amount = match self.operation {
            Mode::Increased => format!("{:+.1}% increased", self.value),
            Mode::More => format!("{:+.1}% more", self.value),
            Mode::Added => format!("{:+.1} added", self.value),
        };
        format!(
            "{} · {} {} · {}",
            self.condition.label(),
            self.metric.label(),
            amount,
            self.requires
                .iter()
                .map(|f| f.label())
                .collect::<Vec<_>>()
                .join(" AND ")
        )
    }
}
const AILMENTS: &[Condition] = &[
    Condition::Freeze,
    Condition::Chill,
    Condition::Shock,
    Condition::Poison,
    Condition::Bleeding,
    Condition::Ignite,
];
const IMMOBILISATION: &[Condition] = &[
    Condition::Freeze,
    Condition::Stun,
    Condition::Pin,
    Condition::Electrocute,
];
fn terms(term: &str) -> Vec<(Condition, Metric)> {
    if let Some(t) = modifier_term(term) {
        return vec![t];
    }
    use Condition::*;
    use Metric::*;
    match term {
        "immobilisation buildup" => IMMOBILISATION.iter().map(|c| (*c, Buildup)).collect(),
        "duration of ailments" | "duration of ailments you inflict" => {
            AILMENTS.iter().map(|c| (*c, Duration)).collect()
        }
        "duration of elemental ailments" => [Freeze, Chill, Shock, Ignite]
            .iter()
            .map(|c| (*c, Duration))
            .collect(),
        "duration of damaging ailments" | "duration of damaging ailments on enemies" => {
            [Poison, Bleeding, Ignite]
                .iter()
                .map(|c| (*c, Duration))
                .collect()
        }
        "magnitude of damaging ailments" | "magnitude of damaging ailments you inflict" => {
            [Poison, Bleeding, Ignite]
                .iter()
                .map(|c| (*c, Magnitude))
                .collect()
        }
        "magnitude of elemental ailments you inflict" => [Ignite, Shock, Chill]
            .iter()
            .map(|c| (*c, Magnitude))
            .collect(),
        "magnitude of non-damaging ailments you inflict"
        | "effect of non-damaging ailments you inflict" => {
            vec![(Shock, Magnitude), (Chill, Magnitude), (Freeze, Buildup)]
        }
        "chance to inflict ailments" => vec![
            (Bleeding, Chance),
            (Poison, Chance),
            (Shock, Chance),
            (Ignite, Chance),
        ],
        "ailment application" => vec![
            (Bleeding, Chance),
            (Poison, Chance),
            (Shock, Chance),
            (Ignite, Chance),
            (Freeze, Buildup),
            (Electrocute, Buildup),
        ],
        "magnitude of damage" => vec![],
        _ => vec![],
    }
}
fn term_alias(t: &str) -> String {
    t.replace(" inflicted by supported skills", " you inflict")
        .replace(" inflicted with supported skills", " you inflict")
        .replace(" inflicted by you", " you inflict")
        .replace("duration of poisons you inflict", "poison duration")
        .replace("magnitude of ignite", "magnitude of ignite you inflict")
        .replace(
            "magnitude of ignite you inflict you inflict",
            "magnitude of ignite you inflict",
        )
}
fn numeric_op(s: &str) -> Option<(f64, Mode, &str)> {
    let (n, t) = numeric(s)?;
    Some(if let Some(t) = t.strip_prefix("increased ") {
        (n, Mode::Increased, t)
    } else if let Some(t) = t.strip_prefix("reduced ") {
        (-n, Mode::Increased, t)
    } else if let Some(t) = t.strip_prefix("more ") {
        (n, Mode::More, t)
    } else if let Some(t) = t.strip_prefix("less ") {
        (-n, Mode::More, t)
    } else {
        (n, Mode::Added, t)
    })
}
pub(super) fn expand_unconditional(
    out: &mut Effects,
    term: &str,
    op: Operation,
    n: f64,
    source: &str,
) -> bool {
    let rows = terms(term);
    if rows.len() < 2 || matches!(op, Operation::Added) {
        return false;
    }
    for (c, m) in rows {
        out.add(c, m, op, n, source.into());
    }
    true
}
/// Only complete grammar matches. Qualifiers never get stripped to make an
/// unsupported line look unconditional.
pub(super) fn parse(out: &mut Effects, line: &str, source: &str) -> bool {
    use Condition::*;
    use Fact::*;
    use Metric::*;
    let l = line
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .to_ascii_lowercase();
    if let Some(number) = l
        .strip_prefix("gain ")
        .and_then(|v| v.strip_suffix("% of damage as extra physical damage against pinned enemies"))
        && let Ok(value) = number.parse::<f64>()
        && (0. ..=100.).contains(&value)
    {
        out.conditional.push(Rule {
            requires: vec![EnemyPinned],
            condition: Pin,
            metric: DamageGainAsPhysical,
            operation: Mode::Added,
            value,
            source: source.into(),
        });
        return true;
    }
    let mut t = l.as_str();
    let mut facts = Vec::new();
    for (prefix, flags) in [
        ("supported minions cause ", &[MinionAction][..]),
        ("minions cause ", &[MinionAction][..]),
        ("minions have ", &[MinionAction][..]),
        ("supported attacks have ", &[Attack][..]),
        ("supported attacks cause ", &[Attack][..]),
        ("supported skills have ", &[][..]),
        ("supported skills cause ", &[][..]),
        ("hits with supported skills cause ", &[][..]),
        ("empowered attacks have ", &[Attack, EmpoweredAttack][..]),
        ("fragment skills have ", &[Fragment][..]),
        ("parry has ", &[Parry][..]),
        ("attacks have ", &[Attack][..]),
        ("skills used while readied have ", &[ReadiedSkill][..]),
        (
            "every fifth use of supported attacks causes ",
            &[Attack, EveryFifthAttack][..],
        ),
    ] {
        if let Some(rest) = t.strip_prefix(prefix) {
            facts.extend_from_slice(flags);
            t = rest;
            break;
        }
    }
    // Longest compound alternatives first; no OR is converted to AND.
    for (suffix, flags) in [
        (
            " against ignited and fully armour broken enemies",
            &[EnemyIgnited, EnemyFullyArmourBroken][..],
        ),
        (
            " against enemies that are not poisoned",
            &[EnemyNotPoisoned][..],
        ),
        (" against enemies on full life", &[EnemyFullLife][..]),
        (" against enemies with exposure", &[EnemyExposed][..]),
        (
            " against enemies within 2 metres",
            &[EnemyWithinTwoMetres][..],
        ),
        (
            " against enemies on shocked ground",
            &[EnemyOnShockedGround][..],
        ),
        (" against bleeding enemies", &[EnemyBleeding][..]),
        (" against poisoned enemies", &[EnemyPoisoned][..]),
        (" against frozen targets", &[EnemyFrozen][..]),
        (" against frozen enemies", &[EnemyFrozen][..]),
        (" against chilled enemies", &[EnemyChilled][..]),
        (" against shocked enemies", &[EnemyShocked][..]),
        (" against ignited enemies", &[EnemyIgnited][..]),
        (" against blinded enemies", &[EnemyBlinded][..]),
        (" against pinned enemies", &[EnemyPinned][..]),
        (" against dazed enemies", &[EnemyDazed][..]),
        (" against maimed enemies", &[EnemyMaimed][..]),
        (" against heavy stunned enemies", &[EnemyHeavyStunned][..]),
        (" against stunned enemies", &[EnemyStunned][..]),
        (" against slowed enemies", &[EnemySlowed][..]),
        (" against constructs", &[EnemyConstruct][..]),
        (" inflicted with spells", &[Spell][..]),
        (" with critical hits", &[CriticalHit][..]),
        (" with empowered attacks", &[Attack, EmpoweredAttack][..]),
        (" with melee damage", &[Melee][..]),
        (" with maces", &[Mace][..]),
        (" with quarterstaves", &[Quarterstaff][..]),
        (" with ambushing skills", &[AmbushingSkill][..]),
        (
            " if they have revived recently",
            &[MinionRevivedRecently][..],
        ),
        (
            " if you have consumed bleeding recently",
            &[PlayerConsumedBleedingRecently][..],
        ),
        (
            " if you have shapeshifted to an animal form recently",
            &[PlayerShapeshiftedRecently][..],
        ),
        (" while shapeshifted", &[PlayerShapeshifted][..]),
    ] {
        if let Some(rest) = t.strip_suffix(suffix) {
            facts.extend_from_slice(flags);
            t = rest;
            break;
        }
    }
    let Some((n, op, t)) = numeric_op(t) else {
        return false;
    };
    let mut t = term_alias(t);
    for (prefix, f) in [
        ("projectile ", Projectile),
        ("ballista ", Ballista),
        ("hazard ", Hazard),
    ] {
        if let Some(rest) = t.strip_prefix(prefix) {
            facts.push(f);
            t = rest.into();
            break;
        }
    }
    if facts.is_empty() {
        return false;
    }
    let mut rows = terms(&t);
    // Damage/crit modifiers remain distinct from ailment magnitude and are
    // exposed as scoped combat modifiers, not multiplied into hit references.
    if rows.is_empty() {
        let target = facts.iter().find_map(|f| match f {
            EnemyBleeding => Some(Bleeding),
            EnemyPoisoned => Some(Poison),
            EnemyFrozen => Some(Freeze),
            EnemyChilled => Some(Chill),
            EnemyShocked => Some(Shock),
            EnemyIgnited => Some(Ignite),
            EnemyBlinded => Some(Blind),
            EnemyPinned => Some(Pin),
            EnemyDazed => Some(Daze),
            EnemyMaimed => Some(Maim),
            EnemyHeavyStunned | EnemyStunned => Some(Stun),
            EnemyExposed => Some(Exposure),
            _ => None,
        });
        if let Some(c) = target {
            match t.as_str() {
                "damage with hits" => rows.push((c, HitDamage)),
                "attack damage" => {
                    facts.push(Attack);
                    rows.push((c, HitDamage));
                }
                "melee damage" => {
                    facts.push(Melee);
                    rows.push((c, HitDamage));
                }
                "melee physical damage" => {
                    facts.push(Melee);
                    rows.push((c, PhysicalHitDamage));
                }
                "damage" => rows.push((c, Damage)),
                "critical damage bonus" | "critical damage bonus with hits" => {
                    rows.push((c, CriticalDamageBonus))
                }
                "chance to critically hit" | "critical hit chance" => {
                    rows.push((c, CriticalChance))
                }
                _ => {}
            }
        }
    }
    if rows.is_empty() || (matches!(op, Mode::Added) && rows.iter().any(|(_, m)| *m != Chance)) {
        return false;
    }
    facts.sort();
    facts.dedup();
    for (c, m) in rows {
        out.conditional.push(Rule {
            requires: facts.clone(),
            condition: c,
            metric: m,
            operation: op,
            value: n,
            source: source.into(),
        });
    }
    true
}
/// Reject contradictory target assumptions, rather than silently accepting
/// both a poisoned and non-poisoned target. No condition is inferred from gear.
pub fn validate_facts(facts: &[Fact]) -> Result<(), &'static str> {
    if facts.contains(&Fact::EnemyPoisoned) && facts.contains(&Fact::EnemyNotPoisoned) {
        return Err("Enemy cannot be both poisoned and not poisoned.");
    }
    if facts.contains(&Fact::EnemySunderedArmour) && !facts.contains(&Fact::EnemyFullyArmourBroken)
    {
        return Err("Sundered Armour requires explicit Fully Broken Armour.");
    }
    Ok(())
}
#[cfg(test)]
mod tests {
    use super::*;
    use crate::conditions::{ActorEffects, passive, support};
    #[test]
    fn exact_predicates_are_separate_from_baseline_and_require_all_facts() {
        let mut a = ActorEffects::default();
        passive(&mut a, "Crit", "30% more Stun Buildup with Critical Hits");
        passive(&mut a, "Mace", "18% increased Stun Buildup with Maces");
        passive(
            &mut a,
            "Bleed",
            "15% increased Magnitude of Bleeding you inflict with Critical Hits",
        );
        support(
            &mut a.player,
            "Admixture",
            "20% more Magnitude of Poison inflicted by Supported Skills against Bleeding Enemies",
        );
        support(
            &mut a.player,
            "First Blood",
            "Supported Skills have 100% increased chance to inflict Bleeding against Enemies on full Life",
        );
        assert_eq!(a.player.conditional.len(), 5);
        assert!(a.player.modifiers().next().is_none());
        let r = a
            .player
            .scenario(&[Fact::CriticalHit, Fact::EnemyBleeding])
            .unwrap();
        assert_eq!(
            r.modifier(Condition::Stun, Metric::Buildup)
                .unwrap()
                .multiplier(),
            1.3
        );
        assert_eq!(
            r.modifier(Condition::Poison, Metric::Magnitude)
                .unwrap()
                .multiplier(),
            1.2
        );
        assert!(r.modifier(Condition::Bleeding, Metric::Chance).is_none());
        assert_eq!(
            a.player
                .scenario(&[Fact::CriticalHit, Fact::Mace])
                .unwrap()
                .modifier(Condition::Stun, Metric::Buildup)
                .unwrap()
                .multiplier(),
            1.534
        );
        assert!(
            a.player
                .scenario(&[Fact::EnemyPoisoned, Fact::EnemyNotPoisoned])
                .is_err()
        );
    }
}
