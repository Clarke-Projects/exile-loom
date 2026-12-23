//! Evidence-backed applications and defender-side effects. An available
//! application is not the same thing as an active enemy condition.
use super::{Condition, Effects, Metric, Operation, numeric};
use serde::Serialize;

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Event {
    Hit,
    AttackHit,
    SpellHit,
    Freeze,
    Ignite,
    Shock,
    Immobilise,
    FullyBreakArmour,
    HeavyStun,
    EnterPresence,
    SkillEffect,
    Unpin,
    CriticalPhysicalHit,
}
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Element {
    Fire,
    Cold,
    Lightning,
    All,
    Unspecified,
}
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Application {
    pub condition: Condition,
    pub event: Event,
    pub element: Option<Element>,
    pub chance_percent: Option<f64>,
    pub duration_seconds: Option<f64>,
    pub requires: Vec<super::conditional::Fact>,
    pub source: String,
}
fn condition_term(s: &str) -> Option<Condition> {
    use Condition::*;
    Some(match s {
        "freeze" | "frozen" => Freeze,
        "chill" | "chilled" => Chill,
        "shock" | "shocked" => Shock,
        "stun" | "stunned" => Stun,
        "pin" | "pinned" => Pin,
        "electrocution" | "electrocuted" | "electrocute" => Electrocute,
        "poison" | "poisoned" => Poison,
        "bleeding" => Bleeding,
        "ignite" | "ignited" => Ignite,
        "daze" | "dazed" => Daze,
        "blind" | "blinded" => Blind,
        "maim" | "maimed" => Maim,
        "wither" | "withered" => Wither,
        "hinder" | "hindered" => Hinder,
        "intimidate" | "intimidated" => Intimidate,
        "exposure" => Exposure,
        "taunt" | "taunted" => Taunt,
        "ailment" | "ailments" => Ailment,
        "corrupted blood" => CorruptedBlood,
        "impale" => Impale,
        "unnerved" | "unnerve" => Unnerve,
        "debilitate" | "debilitated" => Debilitate,
        "crushed" => Crushed,
        "incision" => Incision,
        "drenched" => Drenched,
        "curse" | "curses" => Curse,
        "mark" | "marks" => Mark,
        _ => return None,
    })
}
pub(super) fn defense(out: &mut Effects, line: &str, source: &str) -> bool {
    let l = line
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .to_ascii_lowercase();
    use Metric::*;
    use Operation::*;
    for (prefix, metric) in [
        ("immune to ", Immunity),
        ("unaffected by ", Unaffected),
        ("cannot be ", Immunity),
    ] {
        if let Some(t) = l.strip_prefix(prefix) {
            let cs = t
                .split(" and ")
                .map(condition_term)
                .collect::<Option<Vec<_>>>();
            if let Some(cs) = cs {
                for c in cs {
                    out.add(c, metric, Added, 1., source.into());
                }
                return true;
            }
        }
    }
    let Some((n, t)) = numeric(&l) else {
        return false;
    };
    if let Some(t) = t
        .strip_prefix("increased ")
        .and_then(|t| t.strip_suffix(" threshold"))
    {
        let t = t.strip_prefix("your ").unwrap_or(t);
        if let Some(c) = condition_term(t) {
            out.add(c, OwnThreshold, Increased, n, source.into());
            return true;
        }
    }
    if let Some(t) = t.strip_prefix("chance to avoid being ")
        && let Some(c) = condition_term(t)
    {
        out.add(c, AvoidChance, Added, n, source.into());
        return true;
    }
    for (intro, sign) in [("increased ", 1.), ("reduced ", -1.)] {
        if let Some(t) = t
            .strip_prefix(intro)
            .and_then(|t| t.strip_suffix(" duration on you"))
            && let Some(c) = condition_term(t)
        {
            out.add(c, SelfDuration, Increased, n * sign, source.into());
            return true;
        }
    }
    false
}
pub(super) fn special(out: &mut Effects, name: &str, line: &str, source: &str) -> bool {
    use super::conditional::Fact;
    use Condition::*;
    use Element::*;
    use Event::{
        AttackHit, CriticalPhysicalHit, EnterPresence, FullyBreakArmour, Hit, SkillEffect,
        SpellHit, Unpin,
    };
    use Metric::*;
    use Operation::*;
    let l = line
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .to_ascii_lowercase();
    let mut add = |c, event, element, chance, duration, requires: Vec<Fact>| {
        out.applications.push(Application {
            condition: c,
            event,
            element,
            chance_percent: chance,
            duration_seconds: duration,
            requires,
            source: source.into(),
        });
        true
    };
    match l.as_str() {
        "inflicts necrotic poison on targets within the cloud as though hitting them"
        | "inflicts necrotic poison on targets within the cloud as though dealing chaos damage equal to 10% of corpse's maximum life"
        | "spreads strongest poison on target to enemies in the cloud as necrotic poison" => {
            // Exact source evidence; no cloud damage, rate, or conversion from
            // the ordinary explosion/projectile hit is assumed.
            return add(NecroticPoison, SkillEffect, None, None, None, vec![]);
        }
        "supported skills impale on hit" | "impales on hit" => {
            return add(Impale, Hit, None, Some(100.), None, vec![]);
        }
        _ => {}
    }
    if let Some(n) = l
        .strip_prefix("inflicts corrupted blood on hit equal to ")
        .or_else(|| l.strip_prefix("supported skills inflict corrupted blood on hit equal to "))
        .and_then(|v| v.strip_suffix("% of damage dealt"))
        .and_then(|v| v.parse::<f64>().ok())
        .filter(|v| (0. ..=10000.).contains(v))
    {
        out.add(
            CorruptedBlood,
            CorruptedBloodDamageDealt,
            Added,
            n,
            source.into(),
        );
        return true;
    }
    if let Some((n, "surpassing chance to extract an additional impale")) = numeric(&l)
        && (0. ..=10000.).contains(&n)
    {
        out.add(
            Impale,
            ImpaleSurpassingExtractionChance,
            Added,
            n,
            source.into(),
        );
        return true;
    }
    let flag = match l.as_str() {
        "cannot impale" => {
            if !out.disabled.contains(&Impale) {
                out.disabled.push(Impale);
            }
            return true;
        }
        "cannot inflict or extract impale" => {
            if !out.disabled.contains(&Impale) {
                out.disabled.push(Impale);
            }
            Some(ImpaleCannotExtract)
        }
        "cannot extract impale" | "supported skills cannot extract impale" => {
            Some(ImpaleCannotExtract)
        }
        "can extract impale" => Some(ImpaleCanExtract),
        "impales inflicted are spectral" => Some(SpectralImpale),
        "treat cold damage as though it was physical for determining impale magnitude" => {
            Some(ImpaleColdAsPhysical)
        }
        _ => None,
    };
    if let Some(metric) = flag {
        out.add(Impale, metric, Added, 1., source.into());
        return true;
    }
    for (prefix, suffix, metric) in [
        ("impales ", " times on hit", ImpalesPerHit),
        (
            "supported skills extract ",
            " additional impale on hit",
            ImpaleAdditionalExtraction,
        ),
        (
            "extracts up to ",
            " additional impales on hit",
            ImpaleAdditionalExtraction,
        ),
        (
            "extracts an additional impale on hit",
            "",
            ImpaleAdditionalExtraction,
        ),
    ] {
        if let Some(n) = l
            .strip_prefix(prefix)
            .and_then(|v| v.strip_suffix(suffix))
            .and_then(|v| {
                if v.is_empty() && suffix.is_empty() {
                    Some(1.)
                } else {
                    v.parse::<f64>().ok()
                }
            })
            .filter(|n| (1. ..=128.).contains(n) && n.fract() == 0.)
        {
            out.add(Impale, metric, Added, n, source.into());
            return true;
        }
    }
    // Recreate the push closure after the intervening mutable effects edits.
    let mut add = |c, event, element, chance, duration, requires: Vec<Fact>| {
        out.applications.push(Application {
            condition: c,
            event,
            element,
            chance_percent: chance,
            duration_seconds: duration,
            requires,
            source: source.into(),
        });
        true
    };
    match l.as_str() {
        "supported attacks always maim on hit" => {
            return add(Maim, AttackHit, None, Some(100.), None, vec![]);
        }
        "supported skills blind full life enemies on hit" => {
            return add(
                Blind,
                Hit,
                None,
                Some(100.),
                None,
                vec![Fact::EnemyFullLife],
            );
        }
        "supported skills daze when hitting enemies that are on full life" => {
            return add(Daze, Hit, None, Some(100.), None, vec![Fact::EnemyFullLife]);
        }
        "supported skills daze on critically hitting enemies with physical damage" => {
            return add(Daze, CriticalPhysicalHit, None, Some(100.), None, vec![]);
        }
        "supported skills daze enemies" => return add(Daze, SkillEffect, None, None, None, vec![]),
        "supported skills apply daze when fully breaking armour" => {
            return add(Daze, FullyBreakArmour, None, Some(100.), None, vec![]);
        }
        "hits from supported skills always shock drenched targets" => {
            return add(
                Shock,
                Hit,
                None,
                Some(100.),
                None,
                vec![Fact::EnemyDrenched],
            );
        }
        "supported skills electrocute primed enemies on hit" => {
            return add(
                Electrocute,
                Hit,
                None,
                Some(100.),
                None,
                vec![Fact::EnemyPrimedElectrocution],
            );
        }
        "enemies you fully armour break are maimed" => {
            return add(Maim, FullyBreakArmour, None, Some(100.), None, vec![]);
        }
        "enemies are maimed for 4 seconds after becoming unpinned" => {
            return add(Maim, Unpin, None, Some(100.), Some(4.), vec![]);
        }
        "enemies in your presence have exposure" => {
            return add(
                Exposure,
                EnterPresence,
                Some(Unspecified),
                None,
                None,
                vec![],
            );
        }
        "unwithered enemies are withered for 8 seconds when they enter your presence" => {
            return add(
                Wither,
                EnterPresence,
                None,
                Some(100.),
                Some(8.),
                vec![Fact::EnemyNotWithered],
            );
        }
        "supported skills inflict exposure for 8 seconds on inflicting freeze" => {
            return add(
                Exposure,
                Event::Freeze,
                Some(Cold),
                Some(100.),
                Some(8.),
                vec![],
            );
        }
        "supported skills inflict exposure for 8 seconds on igniting a target" => {
            return add(
                Exposure,
                Event::Ignite,
                Some(Fire),
                Some(100.),
                Some(8.),
                vec![],
            );
        }
        "supported skills inflict exposure for 8 seconds on shocking a target" => {
            return add(
                Exposure,
                Event::Shock,
                Some(Lightning),
                Some(100.),
                Some(8.),
                vec![],
            );
        }
        "supported skills apply exposure on hit for 5 seconds" => {
            return add(
                Exposure,
                Hit,
                Some(Unspecified),
                Some(100.),
                Some(5.),
                vec![],
            );
        }
        _ => {}
    }
    if let Some((n, t)) = numeric(&l) {
        if t == "increased effect of intimidate" {
            out.add(Intimidate, Magnitude, Increased, n, source.into());
            return true;
        }
        if t == "less effect of chill inflicted by supported skills" {
            out.add(Chill, Magnitude, More, -n, source.into());
            return true;
        }
        if t == "faster curse activation" {
            out.add(Curse, ActivationSpeed, Increased, n, source.into());
            return true;
        }
        if t == "increased effect of your mark skills" {
            out.add(Mark, Magnitude, Increased, n, source.into());
            return true;
        }
        if t == "chance to hinder on hit with spells" {
            return add(Hinder, SpellHit, None, Some(n), None, vec![]);
        }
    }
    if let Some((n, "chance to maim on hit")) = l.strip_prefix("attacks have ").and_then(numeric) {
        return add(Maim, AttackHit, None, Some(n), None, vec![]);
    }
    for (prefix, term, ev, c) in [
        (
            "minions have ",
            "chance to inflict withered on hit",
            Hit,
            Wither,
        ),
        (
            "supported skills have ",
            "chance to inflict withered on hit",
            Hit,
            Wither,
        ),
    ] {
        if let Some((n, t)) = l.strip_prefix(prefix).and_then(numeric)
            && t == term
        {
            return add(
                c,
                ev,
                None,
                Some(n),
                None,
                if prefix.starts_with("minions") {
                    vec![Fact::MinionAction]
                } else {
                    vec![]
                },
            );
        }
    }
    // Exact duration and magnitude templates, no activation assumed.
    for (prefix, c, metric) in [
        (
            "exposure applied by supported skills has ",
            Exposure,
            Magnitude,
        ),
        (
            "blind inflicted with supported skills has ",
            Blind,
            Magnitude,
        ),
        ("supported curses have ", Curse, Magnitude),
        ("mark skills have ", Mark, Duration),
        ("curse skills have ", Curse, Duration),
    ] {
        if let Some((n, t)) = l.strip_prefix(prefix).and_then(numeric)
            && matches!(
                t,
                "increased effect" | "increased magnitudes" | "increased skill effect duration"
            )
        {
            out.add(c, metric, Increased, n, source.into());
            return true;
        }
    }
    if let Some((n, t)) = l.strip_prefix("supported skills have ").and_then(numeric)
        && t == "less curse duration"
    {
        out.add(Curse, Duration, More, -n, source.into());
        return true;
    }
    if let Some(n) = l
        .strip_prefix("exposure you inflict lowers resistances by an additional ")
        .and_then(|v| v.strip_suffix('%'))
        .and_then(|v| v.parse::<f64>().ok())
    {
        out.add(
            Exposure,
            AdditionalResistanceReduction,
            Added,
            n,
            source.into(),
        );
        return true;
    }
    if l == "you can apply an additional curse" {
        out.add(Curse, MaxStacks, Added, 1., source.into());
        return true;
    }
    if l == "targets can be affected by two of your shocks at the same time" {
        out.add(Shock, MaxStacks, Added, 1., source.into());
        return true;
    }
    if l == "targets can be affected by +1 poisons from supported skills at the same time" {
        out.add(Poison, MaxStacks, Added, 1., source.into());
        return true;
    }
    if l == "double the number of your poisons that targets can be affected by at the same time" {
        out.add(Poison, MaxStacks, More, 100., source.into());
        return true;
    }
    for (prefix, c) in [("daze lasts for ", Daze), ("withered lasts ", Wither)] {
        if let Some(n) = l
            .strip_prefix(prefix)
            .and_then(|t| t.strip_suffix(" seconds"))
            .and_then(|n| n.parse::<f64>().ok())
        {
            out.add(c, BaseDuration, Added, n, source.into());
            return true;
        }
    }
    if l == "stun buildup caused by supported skills cannot reach 100%" {
        out.add(Stun, BuildupCapExclusive, Added, 100., source.into());
        return true;
    }
    // Exact support chaos damage qualification is a separate armour-break coefficient.
    if let Some((n, "of chaos damage dealt by supported skills")) =
        l.strip_prefix("break armour equal to ").and_then(numeric)
    {
        out.add(
            ArmourBreak,
            ChaosDamageAsArmourBreak,
            Added,
            n,
            source.into(),
        );
        return true;
    }
    if let Some((n, "chance to intimidate on hit for 4 seconds")) = numeric(&l) {
        return add(Intimidate, Hit, None, Some(n), Some(4.), vec![]);
    }
    if l == "enemies you immobilise are intimidated for 4 seconds" {
        return add(
            Intimidate,
            Event::Immobilise,
            None,
            Some(100.),
            Some(4.),
            vec![],
        );
    }
    if l == "enemies you heavy stun while shapeshifted are intimidated for 6 seconds" {
        return add(
            Intimidate,
            Event::HeavyStun,
            None,
            Some(100.),
            Some(6.),
            vec![Fact::PlayerShapeshifted],
        );
    }
    // Named knowledge not used as a fallback; exact catalog text is required.
    let _ = name;
    false
}
