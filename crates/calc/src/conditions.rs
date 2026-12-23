//! Outgoing conditions: exact, actor-scoped modifier subtotals. Damage type,
//! proc chance, buildup, magnitude and duration are deliberately distinct.
//! No target threshold, resistance, uptime, or simultaneous skill use is assumed.
use serde::Serialize;
use serde_json::Value;
use std::collections::BTreeMap;
pub mod application;
pub mod conditional;
pub mod corrupted_blood;
pub mod eligibility;
pub mod impale;
pub mod lifecycle;
pub mod poison_pool;
pub mod scenario;
pub mod target;

#[derive(Clone, Copy, Debug, Eq, PartialEq, Ord, PartialOrd, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Condition {
    Freeze,
    Chill,
    Stun,
    Pin,
    Shock,
    Electrocute,
    Poison,
    NecroticPoison,
    Bleeding,
    Ignite,
    Daze,
    ArmourBreak,
    ArmourReduction,
    Flammability,
    Exposure,
    Wither,
    Blind,
    Maim,
    Hinder,
    Intimidate,
    Taunt,
    CorruptedBlood,
    Impale,
    Ailment,
    Curse,
    Mark,
    Unnerve,
    Debilitate,
    Crushed,
    Incision,
    Drenched,
}
impl Condition {
    pub fn label(self) -> &'static str {
        match self {
            Self::Freeze => "Freeze",
            Self::Chill => "Chill",
            Self::Stun => "Stun",
            Self::Pin => "Pin",
            Self::Shock => "Shock",
            Self::Electrocute => "Electrocution",
            Self::Poison => "Poison",
            Self::NecroticPoison => "Necrotic Poison",
            Self::Bleeding => "Bleeding",
            Self::Ignite => "Ignite",
            Self::Daze => "Daze",
            Self::ArmourBreak => "Armour Break",
            Self::ArmourReduction => "Curse flat armour reduction",
            Self::Flammability => "Flammability",
            Self::Exposure => "Exposure",
            Self::Wither => "Withered",
            Self::Blind => "Blind",
            Self::Maim => "Maim",
            Self::Hinder => "Hinder",
            Self::Intimidate => "Intimidate",
            Self::Taunt => "Taunt",
            Self::CorruptedBlood => "Corrupted Blood",
            Self::Impale => "Impale",
            Self::Ailment => "Ailment",
            Self::Curse => "Curse",
            Self::Mark => "Mark",
            Self::Unnerve => "Unnerve",
            Self::Debilitate => "Debilitate",
            Self::Crushed => "Crushed",
            Self::Incision => "Incision",
            Self::Drenched => "Drenched",
        }
    }
}
#[derive(Clone, Copy, Debug, Eq, PartialEq, Ord, PartialOrd, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Metric {
    Buildup,
    Chance,
    Magnitude,
    Duration,
    FasterDamage,
    PhysicalDamageAsArmourBreak,
    FireDamageAsArmourBreak,
    PoisonDamageAsArmourBreak,
    MaxStacks,
    EnemyThreshold,
    FlatArmourReduction,
    ArmourBreakWhilePinnedBySkill,
    HitDamage,
    PhysicalHitDamage,
    Damage,
    CriticalChance,
    CriticalDamageBonus,
    DamageGainAsPhysical,
    CriticalDamageBonusPerPersonallyPinned,
    CorruptedBloodDamageDealt,
    ImpalesPerHit,
    ImpaleAdditionalExtraction,
    ImpaleSurpassingExtractionChance,
    ImpaleCannotExtract,
    ImpaleCanExtract,
    SpectralImpale,
    ImpaleColdAsPhysical,
    AdditionalResistanceReduction,
    ChaosDamageAsArmourBreak,
    OwnThreshold,
    AvoidChance,
    SelfDuration,
    Immunity,
    Unaffected,
    ActivationSpeed,
    BaseDuration,
    BuildupCapExclusive,
}
impl Metric {
    pub fn label(self) -> &'static str {
        match self {
            Self::Buildup => "Buildup",
            Self::Chance => "Chance",
            Self::Magnitude => "Magnitude",
            Self::Duration => "Duration",
            Self::FasterDamage => "Damage faster",
            Self::PhysicalDamageAsArmourBreak => "Physical damage as armour break",
            Self::FireDamageAsArmourBreak => "Fire damage as armour break",
            Self::PoisonDamageAsArmourBreak => "Poison damage as armour break",
            Self::MaxStacks => "Additional stacks",
            Self::EnemyThreshold => "Enemy threshold while in presence",
            Self::FlatArmourReduction => "Armour while cursed",
            Self::ArmourBreakWhilePinnedBySkill => {
                "Armour break per hit while pinned by this skill"
            }
            Self::HitDamage => "Conditional hit damage",
            Self::PhysicalHitDamage => "Conditional physical hit damage",
            Self::Damage => "Conditional damage",
            Self::CriticalChance => "Conditional critical chance",
            Self::CriticalDamageBonus => "Conditional critical damage bonus",
            Self::CorruptedBloodDamageDealt => "Corrupted Blood from damage dealt",
            Self::ImpalesPerHit => "Impales per inflicting hit",
            Self::ImpaleSurpassingExtractionChance => {
                "Surpassing chance to extract an additional Impale"
            }
            Self::ImpaleAdditionalExtraction => "Additional Impales extracted per hit",
            Self::ImpaleCannotExtract => "Cannot extract Impale",
            Self::ImpaleCanExtract => "Can extract Impale",
            Self::SpectralImpale => "Spectral Impales",
            Self::ImpaleColdAsPhysical => "Cold contributes to Impale magnitude",
            Self::DamageGainAsPhysical => "Damage gained as extra Physical",
            Self::CriticalDamageBonusPerPersonallyPinned => {
                "Increased critical damage bonus per enemy personally pinned in the last 8s (up to 50%)"
            }
            Self::AdditionalResistanceReduction => "Additional resistance reduction (pp)",
            Self::ChaosDamageAsArmourBreak => "Chaos damage as armour break",
            Self::OwnThreshold => "Own threshold (defensive)",
            Self::AvoidChance => "Avoidance chance (defensive)",
            Self::SelfDuration => "Duration on self (defensive)",
            Self::Immunity => "Immune (defensive)",
            Self::Unaffected => "Unaffected (defensive)",
            Self::ActivationSpeed => "Activation speed",
            Self::BaseDuration => "Base duration seconds",
            Self::BuildupCapExclusive => "Exclusive buildup cap (%)",
        }
    }
}
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Modifier {
    pub condition: Condition,
    pub metric: Metric,
    pub increased: f64,
    pub more: f64,
    pub added: f64,
    pub sources: Vec<String>,
}
impl Modifier {
    pub fn multiplier(&self) -> f64 {
        (1. + self.increased / 100.).max(0.) * self.more
    }
    pub fn description(&self) -> String {
        match self.metric {
            Metric::Chance | Metric::AvoidChance | Metric::ImpaleSurpassingExtractionChance => {
                format!(
                    "{:+.1} percentage points added · {:.3}× chance modifier",
                    self.added,
                    self.multiplier()
                )
            }
            Metric::CorruptedBloodDamageDealt
            | Metric::PhysicalDamageAsArmourBreak
            | Metric::FireDamageAsArmourBreak
            | Metric::PoisonDamageAsArmourBreak
            | Metric::ChaosDamageAsArmourBreak => {
                format!("{:.1}% of qualifying damage dealt", self.added)
            }
            Metric::DamageGainAsPhysical => format!("{:.1}% of converted base damage", self.added),
            Metric::CriticalDamageBonusPerPersonallyPinned => {
                format!(
                    "{:.1}% increased per personally pinned enemy, up to 50%",
                    self.added
                )
            }
            Metric::ImpalesPerHit | Metric::ImpaleAdditionalExtraction => {
                format!("{:.0}", self.added)
            }
            Metric::ImpaleCannotExtract | Metric::ImpaleCanExtract | Metric::SpectralImpale => {
                "Yes".into()
            }
            Metric::MaxStacks => format!(
                "{:+.0} additional · ×{:.2} limit multiplier",
                self.added,
                self.multiplier()
            ),
            Metric::FlatArmourReduction
            | Metric::AdditionalResistanceReduction
            | Metric::ArmourBreakWhilePinnedBySkill => {
                format!("{:+.0}", self.added)
            }
            Metric::BaseDuration => format!("{:.1} s", self.added),
            Metric::BuildupCapExclusive => format!("below {:.0}%", self.added),
            Metric::Immunity | Metric::Unaffected => "Yes".into(),
            Metric::FasterDamage => format!("{:+.1}%", self.increased),
            _ => format!(
                "{:.3}× ({:+.1}% increased, {:+.1}% more)",
                self.multiplier(),
                self.increased,
                (self.more - 1.) * 100.
            ),
        }
    }
}
#[derive(Clone, Copy, Debug)]
enum Operation {
    Increased,
    More,
    Added,
}
#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct Effects {
    #[serde(skip)]
    totals: BTreeMap<(Condition, Metric), Modifier>,
    pub disabled: Vec<Condition>,
    pub rules: Vec<String>,
    pub unresolved: Vec<String>,
    pub conditional: Vec<conditional::Rule>,
    pub applications: Vec<application::Application>,
    pub eligibility: Vec<eligibility::Rule>,
    #[serde(skip)]
    redirect_stun: bool,
}
impl Effects {
    pub fn modifiers(&self) -> impl Iterator<Item = &Modifier> {
        self.totals.values()
    }
    pub fn modifier(&self, c: Condition, m: Metric) -> Option<&Modifier> {
        self.totals.get(&(c, m))
    }
    pub fn is_empty(&self) -> bool {
        self.totals.is_empty()
            && self.disabled.is_empty()
            && self.rules.is_empty()
            && self.unresolved.is_empty()
            && self.conditional.is_empty()
            && self.applications.is_empty()
            && self.eligibility.is_empty()
    }
    fn add(&mut self, c: Condition, m: Metric, op: Operation, n: f64, source: String) {
        let bound = if m == Metric::FlatArmourReduction {
            1e9
        } else {
            10_000.
        };
        if !n.is_finite() || n.abs() > bound {
            return;
        }
        let row = self.totals.entry((c, m)).or_insert(Modifier {
            condition: c,
            metric: m,
            increased: 0.,
            more: 1.,
            added: 0.,
            sources: vec![],
        });
        match op {
            Operation::Increased => row.increased += n,
            Operation::More => row.more *= (1. + n / 100.).max(0.),
            Operation::Added => row.added += n,
        }
        row.sources.push(source);
    }
    pub fn merge(&mut self, other: &Self) {
        for ((c, m), x) in &other.totals {
            let row = self.totals.entry((*c, *m)).or_insert(Modifier {
                condition: *c,
                metric: *m,
                increased: 0.,
                more: 1.,
                added: 0.,
                sources: vec![],
            });
            row.increased += x.increased;
            row.more *= x.more;
            row.added += x.added;
            row.sources.extend(x.sources.clone());
        }
        for c in &other.disabled {
            if !self.disabled.contains(c) {
                self.disabled.push(*c);
            }
        }
        self.rules.extend(other.rules.clone());
        self.unresolved.extend(other.unresolved.clone());
        self.conditional.extend(other.conditional.clone());
        self.applications.extend(other.applications.clone());
        self.eligibility.extend(other.eligibility.clone());
        self.redirect_stun |= other.redirect_stun;
    }
    pub fn finish(&mut self) {
        if self.redirect_stun {
            if let Some(mut r) = self.totals.remove(&(Condition::Stun, Metric::Buildup)) {
                r.condition = Condition::Pin;
                let mut redirected = Self::default();
                redirected
                    .totals
                    .insert((Condition::Pin, Metric::Buildup), r);
                self.merge(&redirected);
            }
            if !self.disabled.contains(&Condition::Stun) {
                self.disabled.push(Condition::Stun);
            }
            // Keep the redirect proof available for later explicit scenario modifiers.
        }
    }
    /// Compute only an explicit hypothetical context; baseline is never mutated.
    pub fn scenario(&self, facts: &[conditional::Fact]) -> Result<Self, &'static str> {
        conditional::validate_facts(facts)?;
        let mut r = self.clone();
        r.conditional.clear();
        r.eligibility.retain_mut(|rule| {
            if rule.requires.iter().all(|f| facts.contains(f)) {
                rule.requires.clear();
                true
            } else {
                false
            }
        });
        for rule in &self.conditional {
            if rule.requires.iter().all(|f| facts.contains(f)) {
                r.add(
                    rule.condition,
                    rule.metric,
                    rule.operation.into(),
                    rule.value,
                    rule.source.clone(),
                );
            }
        }
        r.finish();
        Ok(r)
    }
    pub fn json(&self) -> Value {
        serde_json::json!({"modifiers":self.modifiers().map(|m|serde_json::json!({
            "condition":m.condition,"metric":m.metric,"increased":m.increased,"more_multiplier":m.more,
            "added":m.added,"multiplier":m.multiplier(),"sources":m.sources
        })).collect::<Vec<_>>(),"disabled":self.disabled,"rules":self.rules,"unresolved":self.unresolved,"conditional":self.conditional,"applications":self.applications,"damage_eligibility":self.eligibility,"target_effect_references":target::standard(self)})
    }
}
#[derive(Default, Clone, Debug)]
pub struct ActorEffects {
    pub player: Effects,
    pub minion: Effects,
}

fn relevant(s: &str) -> bool {
    let l = s.to_ascii_lowercase();
    if [
        "your stun threshold",
        "your freeze threshold",
        "your ailment threshold",
        "stun recovery",
        "on you",
        "taken",
        "being frozen",
        "chance to avoid",
    ]
    .iter()
    .any(|term| l.contains(term))
    {
        return false;
    }
    [
        "freeze",
        "frozen",
        "chill",
        "stun",
        "pin buildup",
        "chance to inflict ailments",
        "curse",
        "mark",
        "unnerve",
        "debilitate",
        "crushed",
        "incision",
        "pin duration",
        "pinned",
        "shock",
        "poison",
        "bleed",
        "ignite",
        "flammability",
        "electrocut",
        "daze",
        "armour break",
        "total armour",
        "drench",
        "exposure",
        "wither",
        "maim",
        "blind",
        "immobilisation",
        "taunt",
        "hinder",
        "intimidate",
        "impale",
        "corrupted blood",
        "ailment application",
        "duration of ailments",
        "break armour",
        "breaks armour",
    ]
    .iter()
    .any(|key| l.contains(key))
        && !l.contains("aftershock")
}
fn numeric(s: &str) -> Option<(f64, &str)> {
    let (a, b) = s.split_once("% ")?;
    let n = a.parse::<f64>().ok()?;
    (n.is_finite() && n.abs() <= 10000.).then_some((n, b))
}
fn modifier_term(term: &str) -> Option<(Condition, Metric)> {
    use Condition::*;
    use Metric::*;
    Some(match term {
        "freeze buildup" => (Freeze, Buildup),
        "stun buildup" => (Stun, Buildup),
        "pin buildup" => (Pin, Buildup),
        "electrocute buildup" | "electrocution buildup" => (Electrocute, Buildup),
        "chance to shock" => (Shock, Chance),
        "chance to poison" | "chance to poison on hit" => (Poison, Chance),
        "chance to inflict bleeding" => (Bleeding, Chance),
        "chance to ignite" => (Ignite, Chance),
        "magnitude of chill you inflict" | "chill magnitude" => (Chill, Magnitude),
        "magnitude of shock you inflict" | "shock magnitude" => (Shock, Magnitude),
        "magnitude of poison you inflict" | "poison magnitude" => (Poison, Magnitude),
        "magnitude of bleeding you inflict" | "bleeding magnitude" => (Bleeding, Magnitude),
        "ignite magnitude" | "magnitude of ignite you inflict" => (Ignite, Magnitude),
        "impale magnitude" | "magnitude of impales" => (Impale, Magnitude),
        "flammability magnitude" => (Flammability, Magnitude),
        "magnitude of daze" | "daze magnitude" => (Daze, Magnitude),
        "freeze duration on enemies" | "freeze duration" => (Freeze, Duration),
        "chill duration on enemies" | "chill duration" => (Chill, Duration),
        "stun duration on enemies" | "stun duration" => (Stun, Duration),
        "pin duration" => (Pin, Duration),
        "shock duration" | "shock duration on enemies" => (Shock, Duration),
        "electrocution duration" => (Electrocute, Duration),
        "poison duration" => (Poison, Duration),
        "bleeding duration" => (Bleeding, Duration),
        "ignite duration on enemies" | "ignite duration" => (Ignite, Duration),
        "armour break duration" => (ArmourBreak, Duration),
        "exposure effect" => (Exposure, Magnitude),
        "withered magnitude" | "wither magnitude" => (Wither, Magnitude),
        "blind effect" => (Blind, Magnitude),
        "maim effect" => (Maim, Magnitude),
        "hinder effect" => (Hinder, Magnitude),
        "hinder duration" => (Hinder, Duration),
        "chance to inflict bleeding on hit" => (Bleeding, Chance),
        "effect of chill you inflict" => (Chill, Magnitude),
        "daze duration" => (Daze, Duration),
        "curse duration" => (Curse, Duration),
        "curse magnitude" | "curse magnitudes" => (Curse, Magnitude),
        "mark duration" => (Mark, Duration),
        "mark magnitude" => (Mark, Magnitude),
        "withered duration" | "wither duration" => (Wither, Duration),
        "exposure duration" => (Exposure, Duration),
        "blind duration" => (Blind, Duration),
        "maim duration" => (Maim, Duration),
        "chance to inflict withered on hit" | "chance to wither on hit" => (Wither, Chance),
        "chance to maim on hit" => (Maim, Chance),
        "chance to blind on hit" => (Blind, Chance),
        "chance to daze on hit" => (Daze, Chance),
        _ => return None,
    })
}
fn parse_numeric(out: &mut Effects, line: &str, source: &str) -> bool {
    use Condition::*;
    use Metric::*;
    use Operation::*;
    let Some((n, term)) = numeric(line) else {
        return false;
    };
    let (n, op, term) = if let Some(s) = term.strip_prefix("increased ") {
        (n, Increased, s)
    } else if let Some(s) = term.strip_prefix("reduced ") {
        (-n, Increased, s)
    } else if let Some(s) = term.strip_prefix("more ") {
        (n, More, s)
    } else if let Some(s) = term.strip_prefix("less ") {
        (-n, More, s)
    } else {
        (n, Added, term)
    };
    if let Some((c, m)) = modifier_term(term) {
        if matches!(op, Added) && m != Chance {
            return false;
        }
        out.add(c, m, op, n, source.into());
        return true;
    }
    if conditional::expand_unconditional(out, term, op, n, source) {
        return true;
    }
    // Two exact multi-effect descriptions in the pinned passive catalogue.
    if matches!(op, Increased | More) {
        let cs: &[Condition] = match term {
            "duration of ignite, shock and chill on enemies" => &[Ignite, Shock, Chill],
            "chill and freeze duration on enemies" => &[Chill, Freeze],
            _ => &[],
        };
        if !cs.is_empty() {
            for c in cs {
                out.add(*c, Duration, op, n, source.into());
            }
            return true;
        }
    }
    false
}
fn add_unresolved(out: &mut Effects, line: &str, source: &str) {
    if relevant(line) && !out.unresolved.iter().any(|s| s == source) {
        out.unresolved.push(source.into());
    }
}
/// Exact allocated passive text, with player vs minion owner kept separate.
pub fn passive(out: &mut ActorEffects, name: &str, line: &str) {
    let l = line.trim().to_ascii_lowercase();
    let src = format!("{name}: {line}");
    // Current installed game: the exact stat on passive #5284 has a fixed
    // +50% cap in its stat-description template. The pinned GGG graph's
    // earlier wording omitted the cap, so accept both exact descriptions.
    if let Some((n, term)) = numeric(&l)
        && matches!(
            term,
            "increased critical damage bonus for each enemy you've pinned in the past 8 seconds"
                | "increased critical damage bonus for each enemy you've pinned in the past 8 seconds, up to 50%"
        )
        && (0. ..=100.).contains(&n)
    {
        out.player.add(
            Condition::Pin,
            Metric::CriticalDamageBonusPerPersonallyPinned,
            Operation::Added,
            n,
            src,
        );
        return;
    }

    if let Some(n) = l
        .strip_prefix("you can apply +")
        .and_then(|v| v.strip_suffix(" maximum impales on targets"))
        .and_then(|v| v.parse::<f64>().ok())
        .filter(|n| (0. ..=128.).contains(n) && n.fract() == 0.)
    {
        out.player.add(
            Condition::Impale,
            Metric::MaxStacks,
            Operation::Added,
            n,
            src,
        );
        return;
    }
    if application::defense(&mut out.player, line, &src) {
        return;
    }
    let (effects, term) = if let Some(s) = l
        .strip_prefix("minions cause ")
        .or_else(|| l.strip_prefix("minions have "))
    {
        (&mut out.minion, s)
    } else {
        (&mut out.player, l.as_str())
    };
    if eligibility::parse(effects, line, &src) || application::special(effects, name, line, &src) {
        return;
    }
    if parse_numeric(effects, term, &src) {
        return;
    }
    if let Some(t) = term.strip_prefix("break armour equal to ")
        && let Some((n, kind)) = numeric(t)
    {
        let metric = match kind {
            "of physical damage dealt" => Some(Metric::PhysicalDamageAsArmourBreak),
            "of fire damage dealt" => Some(Metric::FireDamageAsArmourBreak),
            _ => None,
        };
        if let Some(m) = metric {
            effects.add(Condition::ArmourBreak, m, Operation::Added, n, src);
            return;
        }
    }
    if let Some((n, "faster")) = l
        .strip_prefix("damaging ailments deal damage ")
        .and_then(numeric)
    {
        for c in [Condition::Poison, Condition::Bleeding, Condition::Ignite] {
            effects.add(
                c,
                Metric::FasterDamage,
                Operation::Increased,
                n,
                src.clone(),
            );
        }
        return;
    }
    for (prefix, c) in [
        ("poisons you inflict deal damage ", Condition::Poison),
        ("bleeding you inflict deals damage ", Condition::Bleeding),
        ("ignites you inflict deal damage ", Condition::Ignite),
    ] {
        if let Some((n, "faster")) = term.strip_prefix(prefix).and_then(numeric) {
            effects.add(c, Metric::FasterDamage, Operation::Increased, n, src);
            return;
        }
    }
    if term == "targets can be affected by +1 of your poisons at the same time" {
        effects.add(
            Condition::Poison,
            Metric::MaxStacks,
            Operation::Added,
            1.,
            src,
        );
        return;
    }
    if let Some(t) = l.strip_prefix("minions break armour equal to ")
        && let Some((n, "of physical damage dealt")) = numeric(t)
    {
        out.minion.add(
            Condition::ArmourBreak,
            Metric::PhysicalDamageAsArmourBreak,
            Operation::Added,
            n,
            src,
        );
        return;
    }
    let effects = if l.starts_with("minions ") {
        &mut out.minion
    } else {
        &mut out.player
    };
    if conditional::parse(effects, &l, &src) {
        return;
    }
    add_unresolved(effects, line, &src);
}
/// Exact global stat IDs from the pinned native affix/augment tables. Local
/// weapon, conditional, enemy and recipient-specific effects never match.
pub fn equipment(out: &mut ActorEffects, rows: &[Value]) {
    use Condition::*;
    use Metric::*;
    use Operation::*;
    for row in rows {
        if row["catalog_base_units"] != true {
            continue;
        }
        let name = row["name"].as_str().unwrap_or("Equipped item");
        for field in ["fixed_implicit_stats", "craft_stats", "socket_stats"] {
            if field == "craft_stats" && row["craft_exact"] != true {
                continue;
            }
            for stat in row[field].as_array().into_iter().flatten() {
                let (Some(id), Some(n)) = (stat[0].as_str(), stat[1].as_f64()) else {
                    continue;
                };
                let source = format!("{name}: {} ({id}, {n})", stat[2].as_str().unwrap_or(id));
                let (c, m, op, minion) = match id {
                    "hit_damage_freeze_multiplier_+%" => (Freeze, Buildup, Increased, false),
                    "hit_damage_stun_multiplier_+%" => (Stun, Buildup, Increased, false),
                    "hit_damage_pin_multiplier_+%" => (Pin, Buildup, Increased, false),
                    "hit_damage_electrocute_multiplier_+%" => {
                        (Electrocute, Buildup, Increased, false)
                    }
                    "minion_hit_damage_stun_multiplier_+%" => (Stun, Buildup, Increased, true),
                    "base_chance_to_poison_on_hit_%" => (Poison, Chance, Added, false),
                    "minions_chance_to_poison_on_hit_%" => (Poison, Chance, Added, true),
                    "base_chance_to_inflict_bleeding_%" => (Bleeding, Chance, Added, false),
                    "exposure_effect_+%" => (Exposure, Magnitude, Increased, false),
                    "impale_magnitude_+%" => (Impale, Magnitude, Increased, false),
                    "number_of_additional_maximum_impale_stacks" => {
                        (Impale, MaxStacks, Added, false)
                    }
                    "base_cold_damage_can_impale" => (Impale, ImpaleColdAsPhysical, Added, false),

                    "withered_magnitude_+%" => (Wither, Magnitude, Increased, false),
                    "blind_effect_+%" => (Blind, Magnitude, Increased, false),
                    "curse_effect_+%" => (Curse, Magnitude, Increased, false),
                    "base_curse_duration_+%" | "curse_skill_effect_duration_+%" => {
                        (Curse, Duration, Increased, false)
                    }
                    "mark_effect_+%" => (Mark, Magnitude, Increased, false),
                    "mark_skill_duration_+%" => (Mark, Duration, Increased, false),
                    "global_chance_to_blind_on_hit_%" => (Blind, Chance, Added, false),
                    "minions_%_chance_to_blind_on_hit" => (Blind, Chance, Added, true),
                    "base_chance_to_daze_%" => (Daze, Chance, Added, false),
                    "shock_chance_+%" => (Shock, Chance, Increased, false),
                    "poison_chance_+%" => (Poison, Chance, Increased, false),
                    "bleed_chance_+%" => (Bleeding, Chance, Increased, false),
                    "base_bleeding_effect_+%" => (Bleeding, Magnitude, Increased, false),
                    "base_poison_effect_+%" => (Poison, Magnitude, Increased, false),
                    "base_ignite_effect_+%" => (Ignite, Magnitude, Increased, false),
                    "chill_effect_+%" => (Chill, Magnitude, Increased, false),
                    "shock_effect_+%" => (Shock, Magnitude, Increased, false),
                    "faster_bleed_%" => (Bleeding, FasterDamage, Increased, false),
                    "base_bleed_duration_+%" => (Bleeding, Duration, Increased, false),
                    "base_poison_duration_+%" => (Poison, Duration, Increased, false),
                    "chill_duration_+%" => (Chill, Duration, Increased, false),
                    "freeze_duration_+%" => (Freeze, Duration, Increased, false),
                    "base_stun_duration_+%" => (Stun, Duration, Increased, false),
                    "pin_duration_+%" => (Pin, Duration, Increased, false),
                    "shock_duration_+%" => (Shock, Duration, Increased, false),
                    "ignite_duration_+%" => (Ignite, Duration, Increased, false),
                    "electrocute_duration_+%" => (Electrocute, Duration, Increased, false),
                    "armour_break_and_sundered_armour_duration_+%" => {
                        (ArmourBreak, Duration, Increased, false)
                    }
                    "armour_break_physical_damage_%_dealt_as_armour_break" => {
                        (ArmourBreak, PhysicalDamageAsArmourBreak, Added, false)
                    }
                    "armour_break_fire_damage_%_dealt_as_armour_break" => {
                        (ArmourBreak, FireDamageAsArmourBreak, Added, false)
                    }
                    "minion_armour_break_physical_damage_%_dealt_as_armour_break" => {
                        (ArmourBreak, PhysicalDamageAsArmourBreak, Added, true)
                    }
                    _ => {
                        if id == "minion_hit_damage_immobilisation_multiplier_+%" {
                            for c in [Freeze, Stun, Pin, Electrocute] {
                                out.minion.add(c, Buildup, Increased, n, source.clone());
                            }
                        } else if id == "attacks_chance_to_blind_on_hit_%"
                            || id == "maim_on_hit_%"
                            || id == "spells_have_x%_chance_inflict_withered_on_hit"
                        {
                            let (condition, fact) = match id {
                                "attacks_chance_to_blind_on_hit_%" => {
                                    (Blind, conditional::Fact::Attack)
                                }
                                "maim_on_hit_%" => (Maim, conditional::Fact::Attack),
                                _ => (Wither, conditional::Fact::Spell),
                            };
                            out.player.conditional.push(conditional::Rule {
                                requires: vec![fact],
                                condition,
                                metric: Chance,
                                operation: conditional::Mode::Added,
                                value: n,
                                source: source.clone(),
                            });
                        } else if matches!(
                            id,
                            "base_inflict_cold_exposure_on_hit_%_chance"
                                | "base_inflict_fire_exposure_on_hit_%_chance"
                                | "base_inflict_lightning_exposure_on_hit_%_chance"
                        ) {
                            let element = match id {
                                "base_inflict_cold_exposure_on_hit_%_chance" => {
                                    application::Element::Cold
                                }
                                "base_inflict_fire_exposure_on_hit_%_chance" => {
                                    application::Element::Fire
                                }
                                _ => application::Element::Lightning,
                            };
                            out.player.applications.push(application::Application {
                                condition: Exposure,
                                event: application::Event::Hit,
                                element: Some(element),
                                chance_percent: Some(n),
                                duration_seconds: None,
                                requires: vec![],
                                source: source.clone(),
                            });
                        } else if id == "withered_on_hit_for_4_seconds_%_chance" {
                            out.player.applications.push(application::Application {
                                condition: Wither,
                                event: application::Event::Hit,
                                element: None,
                                chance_percent: Some(n),
                                duration_seconds: Some(4.),
                                requires: vec![],
                                source: source.clone(),
                            });
                        } else if id == "chill_and_freeze_duration_+%" {
                            for c in [Chill, Freeze] {
                                out.player.add(c, Duration, Increased, n, source.clone());
                            }
                        } else if id == "ignite_shock_chill_duration_+%" {
                            for c in [Ignite, Shock, Chill] {
                                out.player.add(c, Duration, Increased, n, source.clone());
                            }
                        } else {
                            let effects = if id.starts_with("minion") {
                                &mut out.minion
                            } else {
                                &mut out.player
                            };
                            add_unresolved(effects, &source, &source);
                        }
                        continue;
                    }
                };
                let effects = if minion {
                    &mut out.minion
                } else {
                    &mut out.player
                };
                effects.add(c, m, op, n, source);
            }
        }
    }
}
/// Catalog-verified support's primary modifier lines, never its triggered
/// child action. The caller must attest that the exact link group is legal.
pub fn support(out: &mut Effects, name: &str, line: &str) {
    use Condition::*;
    use Metric::*;
    use Operation::*;
    let normalized = line
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .to_ascii_lowercase();
    let src = format!("{name}: {line}");
    if let Some(amount) = normalized
        .strip_prefix(
            "pinned inflicted by supported skills also causes hits against enemies to break ",
        )
        .and_then(|v| v.strip_suffix(" armour"))
        .and_then(|v| v.parse::<f64>().ok())
        .filter(|v| (0. ..=10_000.).contains(v))
    {
        out.add(
            ArmourBreak,
            ArmourBreakWhilePinnedBySkill,
            Added,
            amount,
            src.clone(),
        );
        out.rules.push(format!("{src}. Requires a Pin inflicted by this supported action; any hit against that enemy can break armour while that Pin remains. Not an unconditional per-hit effect."));
        return;
    }
    if eligibility::parse(out, line, &src)
        || application::defense(out, line, &src)
        || application::special(out, name, line, &src)
    {
        return;
    }
    if !relevant(&normalized) {
        return;
    }
    let l = normalized.as_str();
    if let Some(t) = l
        .strip_prefix("supported skills cause ")
        .or_else(|| l.strip_prefix("supported skills have "))
        .or_else(|| l.strip_prefix("hits with supported skills cause "))
        && parse_numeric(out, t, &src)
    {
        return;
    }
    if let Some(t) = l.strip_prefix("supported skills cannot ") {
        let cs: &[Condition] = match t {
            "cause freeze buildup" | "freeze" => &[Freeze],
            "cause stun buildup" => &[Stun],
            "cause pin buildup" => &[Pin],
            "ignite" | "inflict ignite" => &[Ignite],
            "inflict shock" => &[Shock],
            "inflict bleeding" => &[Bleeding],
            "inflict daze" => &[Daze],
            "inflict blind" => &[Blind],
            "inflict maim" => &[Maim],
            "inflict poison" => &[Poison],
            "inflict exposure" => &[Exposure],
            "break armour" => &[ArmourBreak],
            "inflict freeze, shock or ignite" => &[Freeze, Shock, Ignite],
            _ => &[],
        };
        if !cs.is_empty() {
            for c in cs {
                if !out.disabled.contains(c) {
                    out.disabled.push(*c);
                }
            }
            out.rules.push(src);
            return;
        }
    }
    if l == "modifiers to stun buildup for supported skills instead apply to pin buildup supported skills cannot cause stun buildup"
    {
        out.redirect_stun = true;
        out.rules.push(src);
        return;
    }
    if l == "physical damage from supported skill is pinning"
        || l == "lightning damage from supported skills contributes to electrocution buildup"
        || l == "physical damage from hits also contributes to freeze buildup"
        || l == "chaos damage from hits with supported skills also contributes to freeze buildup"
    {
        out.rules.push(src);
        return;
    }
    if l == "poison applied by supported skills also breaks armour equal to 30% of poison damage" {
        out.add(ArmourBreak, PoisonDamageAsArmourBreak, Added, 30., src);
        return;
    }
    if let Some((n, "more duration")) = l
        .strip_prefix("pin caused by supported skills has ")
        .and_then(numeric)
    {
        out.add(Pin, Duration, More, n, src);
        return;
    }
    if let Some((n, t)) = numeric(l) {
        for (c, target) in [
            (Poison, "poison"),
            (Bleeding, "bleeding"),
            (Ignite, "ignite"),
        ] {
            if t == format!("more magnitude of {target} inflicted with supported skills") {
                out.add(c, Magnitude, More, n, src);
                return;
            }
        }
        if t == "increased magnitude of shocks inflicted with supported skills" {
            out.add(Shock, Magnitude, Increased, n, src);
            return;
        }
    }
    for (prefix, c) in [
        ("ignites from supported skills deal damage ", Ignite),
        ("poisons from supported skills deal damage ", Poison),
        ("bleeding from supported skills deals damage ", Bleeding),
    ] {
        if let Some((n, "faster")) = l.strip_prefix(prefix).and_then(numeric) {
            out.add(c, FasterDamage, Increased, n, src);
            return;
        }
    }
    if conditional::parse(out, l, &src) {
        return;
    }
    add_unresolved(out, line, &src);
}
/// Exact intrinsic action/stat-set modifiers. Caller keeps each stat set
/// separate; a conditional line never silently becomes a global modifier.
pub fn intrinsic(out: &mut Effects, source: &str, line: &str) {
    let l = line
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .to_ascii_lowercase();
    let src = format!("{source}: {line}");
    if eligibility::parse(out, line, &src) || application::special(out, source, line, &src) {
        return;
    }
    if let Some((n, "more damage")) = l
        .strip_prefix("pins enemies as though dealing ")
        .and_then(numeric)
    {
        out.add(Condition::Pin, Metric::Buildup, Operation::More, n, src);
        return;
    }
    if let Some((n, "less freeze threshold")) = l
        .strip_prefix("enemies in your presence have ")
        .and_then(numeric)
    {
        out.add(
            Condition::Freeze,
            Metric::EnemyThreshold,
            Operation::More,
            -n,
            src.clone(),
        );
        out.rules.push("Conditional on the enemy remaining in the aura's presence. Not applied to the other skills' baseline.".into());
        return;
    }
    if let Some(n) = l
        .strip_prefix("curse inflicts ")
        .and_then(|v| v.strip_suffix(" to total armour"))
        .and_then(|n| n.parse::<f64>().ok())
        .filter(|n| *n <= 0.)
    {
        out.add(
            Condition::ArmourReduction,
            Metric::FlatArmourReduction,
            Operation::Added,
            n,
            src.clone(),
        );
        out.rules
            .push("Rank-specific curse armour effect; separate from armour break. Curse magnitude, stacking and uptime are not assumed.".into());
        return;
    }
    if parse_numeric(out, &l, &src) {
        return;
    }
    if let Some(t) = l.strip_suffix(" from hits with this skill")
        && parse_numeric(out, t, &src)
    {
        return;
    }
    if let Some(t) = l.strip_prefix("break armour equal to ")
        && let Some((n, kind)) = numeric(t)
    {
        let metric = match kind {
            "of physical damage dealt" => Some(Metric::PhysicalDamageAsArmourBreak),
            "of fire damage dealt" => Some(Metric::FireDamageAsArmourBreak),
            _ => None,
        };
        if let Some(m) = metric {
            out.add(Condition::ArmourBreak, m, Operation::Added, n, src);
            return;
        }
    }
    let ds: &[Condition] = match l.as_str() {
        "cannot cause freeze buildup" => &[Condition::Freeze],
        "cannot cause freeze buildup or inflict chill" => &[Condition::Freeze, Condition::Chill],
        "cannot cause stun buildup" => &[Condition::Stun],
        "cannot cause pin buildup" => &[Condition::Pin],
        "cannot inflict bleeding" => &[Condition::Bleeding],
        "cannot ignite" => &[Condition::Ignite],
        _ => &[],
    };
    if !ds.is_empty() {
        for c in ds {
            if !out.disabled.contains(c) {
                out.disabled.push(*c);
            }
        }
        out.rules.push(src);
        return;
    }
    if conditional::parse(out, &l, &src) {
        return;
    }
    if relevant(&l) {
        out.rules.push(src);
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn player_minion_and_support_modifiers_do_not_leak() {
        let mut a = ActorEffects::default();
        passive(&mut a, "Shattering", "75% increased Freeze Buildup");
        passive(
            &mut a,
            "Minion node",
            "Minions cause 15% increased Stun Buildup",
        );
        let mut player = a.player.clone();
        support(
            &mut player,
            "Freeze",
            "Supported Skills cause 50% more Freeze Buildup",
        );
        let mut minion = a.minion.clone();
        support(
            &mut minion,
            "Freeze",
            "Supported Skills cause 50% more Freeze Buildup",
        );
        assert_eq!(
            player.totals[&(Condition::Freeze, Metric::Buildup)].multiplier(),
            2.625
        );
        assert_eq!(
            minion.totals[&(Condition::Freeze, Metric::Buildup)].multiplier(),
            1.5
        );
        assert!(
            !player
                .totals
                .contains_key(&(Condition::Stun, Metric::Buildup))
        );
        assert_eq!(
            minion.totals[&(Condition::Stun, Metric::Buildup)].multiplier(),
            1.15
        );
    }
    #[test]
    fn conversion_chance_and_conditional_armour_break_are_distinct() {
        let mut a = ActorEffects::default();
        passive(&mut a, "Stun", "30% increased Stun Buildup");
        passive(&mut a, "Pin", "20% increased Pin Buildup");
        support(
            &mut a.player,
            "Pin",
            "Modifiers to Stun Buildup for Supported Skills instead apply to Pin Buildup\nSupported Skills cannot cause Stun Buildup",
        );
        support(
            &mut a.player,
            "Pin III",
            "Hits with Supported Skills cause 60% less Pin buildup",
        );
        support(
            &mut a.player,
            "Poison II",
            "Supported Skills have 60% chance to Poison on Hit",
        );
        support(
            &mut a.player,
            "Corrosion",
            "Poison applied by supported Skills also\nBreaks Armour equal to 30% of Poison damage",
        );
        support(
            &mut a.player,
            "Chance",
            "Supported Skills have 100% more chance to Shock against frozen enemies",
        );
        a.player.finish();
        assert!(
            (a.player.totals[&(Condition::Pin, Metric::Buildup)].multiplier() - 0.6).abs() < 1e-12
        );
        assert!(a.player.disabled.contains(&Condition::Stun));
        assert_eq!(
            a.player.totals[&(Condition::Poison, Metric::Chance)].added,
            60.
        );
        assert_eq!(
            a.player.totals[&(Condition::ArmourBreak, Metric::PoisonDamageAsArmourBreak)].added,
            30.
        );
        assert!(
            !a.player
                .totals
                .contains_key(&(Condition::Shock, Metric::Chance))
        );
        assert_eq!(a.player.conditional.len(), 1);
    }
}

/// Pre-mitigation, non-critical references for a single verified hit. Exact
/// base constants and default eligible damage types are cross-checked against
/// PathOfBuilding-PoE2 v0.26.0 Data/Misc.lua and Modules/Data.lua, formula
/// attribution CalcOffence.lua poise and per-ailment calculations.
/// These are not sustained DPS, actual enemy buildup %, or proc predictions.
#[derive(Clone, Debug, Serialize)]
pub struct HitCondition {
    pub condition: Condition,
    pub quantity: &'static str,
    pub range: [f64; 2],
    pub known_chance_percent: Option<f64>,
    pub duration_seconds: Option<f64>,
}
impl HitCondition {
    /// Explicit non-mitigating reference enemy. Different conditions can have
    /// different effective thresholds; no level/rarity/cap is guessed.
    pub fn reference_buildup_percent(&self, threshold: f64) -> Option<[f64; 2]> {
        (self.quantity == "poise_numerator" && threshold.is_finite() && threshold > 0.)
            .then(|| self.range.map(|v| v * 100. / threshold))
    }
    pub fn drenched_reference_percent(&self, threshold: f64) -> Option<[f64; 2]> {
        if self.condition != Condition::Freeze {
            return None;
        }
        self.reference_buildup_percent(threshold)
            .map(|p| p.map(|v| v * 1.25))
    }
}
pub fn hit_references(
    e: &Effects,
    parts: &[crate::damage::TypedDamage],
    minion: bool,
    melee: bool,
) -> Vec<HitCondition> {
    use crate::skill_modifiers::DamageType::*;
    use Condition::*;
    let sum = |kinds: &[crate::skill_modifiers::DamageType]| {
        parts
            .iter()
            .filter(|p| kinds.contains(&p.kind))
            .fold([0., 0.], |[a, z], p| [a + p.bounds[0], z + p.bounds[1]])
    };
    let mult = |c, m| e.modifier(c, m).map_or(1., |m| m.multiplier());
    let mut out = Vec::new();
    let mut poise = |c,
                     types: &[crate::skill_modifiers::DamageType],
                     scale: f64,
                     base_duration: Option<f64>| {
        if e.disabled.contains(&c) {
            return;
        }
        let range = sum(types).map(|v| v * scale * mult(c, Metric::Buildup));
        if range[1] > 0. && range.iter().all(|v| v.is_finite()) {
            out.push(HitCondition {
                condition: c,
                quantity: "poise_numerator",
                range,
                known_chance_percent: None,
                duration_seconds: base_duration.map(|d: f64| d * mult(c, Metric::Duration)),
            });
        }
    };
    poise(Freeze, &eligibility::types(e, Freeze), 2.1, Some(4.));
    poise(Pin, &eligibility::types(e, Pin), 4.2, Some(3.));
    poise(
        Electrocute,
        &eligibility::types(e, Electrocute),
        1.7,
        Some(5.),
    );
    // PoB's setup adds a ColdCannotHeavyStun flag and distinct physical/
    // melee multipliers from character and monster constants. Never count
    // cold damage as stun; unknown melee classification uses only the known
    // physical/type subtotal, not an asserted exact total.
    if !e.disabled.contains(&Stun) {
        let p = sum(&[Physical]);
        let other = sum(&[Fire, Lightning, Chaos]);
        let phys_mult = if minion { 2. } else { 1.5 };
        let melee_mult = if melee {
            if minion { 1.33 } else { 1.5 }
        } else {
            1.
        };
        let range = [p[0] * phys_mult + other[0], p[1] * phys_mult + other[1]]
            .map(|v| v * 0.58 * melee_mult * mult(Stun, Metric::Buildup));
        if range[1] > 0. && range.iter().all(|v| v.is_finite()) {
            out.push(HitCondition {
                condition: Stun,
                quantity: "poise_numerator",
                range,
                known_chance_percent: None,
                duration_seconds: None,
            });
        }
    }
    for (c, ratio, duration) in [(Poison, 0.2, 4.), (Bleeding, 0.3, 8.)] {
        if e.disabled.contains(&c) {
            continue;
        }
        let Some(chance) = e.modifier(c, Metric::Chance).filter(|m| m.added > 0.) else {
            continue;
        };
        let faster = e
            .modifier(c, Metric::FasterDamage)
            .map_or(1., |m| m.multiplier());
        if faster <= 0. {
            continue;
        }
        let range =
            sum(&eligibility::types(e, c)).map(|v| v * ratio * mult(c, Metric::Magnitude) * faster);
        if range[1] > 0. && range.iter().all(|v| v.is_finite()) {
            out.push(HitCondition {
                condition: c,
                quantity: "per_application_damage_per_second",
                range,
                known_chance_percent: Some((chance.added * chance.multiplier()).clamp(0., 100.)),
                duration_seconds: Some(duration * mult(c, Metric::Duration) / faster),
            });
        }
    }
    // Damage-dealt coefficients, applied to this explicit unmitigated reference.
    if !e.disabled.contains(&ArmourBreak) {
        let mut range = [0., 0.];
        for (ty, metric) in [
            (Physical, Metric::PhysicalDamageAsArmourBreak),
            (Fire, Metric::FireDamageAsArmourBreak),
            (Chaos, Metric::ChaosDamageAsArmourBreak),
        ] {
            if let Some(m) = e.modifier(ArmourBreak, metric) {
                let [a, z] = sum(&[ty]);
                range[0] += a * m.added / 100.;
                range[1] += z * m.added / 100.;
            }
        }
        if range[1] > 0. && range.iter().all(|v| v.is_finite()) {
            out.push(HitCondition {
                condition: ArmourBreak,
                quantity: "unmitigated_break_per_hit",
                range,
                known_chance_percent: None,
                duration_seconds: None,
            });
        }
    }
    out
}

#[cfg(test)]
mod reference_tests {
    use super::*;
    use crate::{damage::TypedDamage, skill_modifiers::DamageType};
    #[test]
    fn exact_condition_reference_math_and_distinct_damage_owners() {
        let mut e = Effects::default();
        support(
            &mut e,
            "Freeze",
            "Supported Skills cause 50% more Freeze Buildup",
        );
        support(
            &mut e,
            "Poison II",
            "Supported Skills have 60% chance to Poison on Hit",
        );
        support(
            &mut e,
            "Deadly Poison",
            "100% more Magnitude of Poison inflicted with Supported Skills",
        );
        let p = [
            TypedDamage {
                kind: DamageType::Cold,
                bounds: [100., 200.],
                share_bps: None,
            },
            TypedDamage {
                kind: DamageType::Physical,
                bounds: [300., 400.],
                share_bps: None,
            },
        ];
        let r = hit_references(&e, &p, false, false);
        let f = r.iter().find(|r| r.condition == Condition::Freeze).unwrap();
        assert_eq!(f.reference_buildup_percent(1000.), Some([31.5, 63.]));
        assert_eq!(f.reference_buildup_percent(0.), None);
        let stun = r.iter().find(|r| r.condition == Condition::Stun).unwrap();
        assert!((stun.range[0] - 261.).abs() < 1e-10);
        let minion = hit_references(&e, &p, true, false);
        assert!(
            (minion
                .iter()
                .find(|r| r.condition == Condition::Stun)
                .unwrap()
                .range[0]
                - 348.)
                .abs()
                < 1e-10
        );
        let poison = r.iter().find(|r| r.condition == Condition::Poison).unwrap();
        assert_eq!(poison.range, [120., 160.]);
        assert_eq!(poison.known_chance_percent, Some(60.));
        assert_eq!(poison.duration_seconds, Some(4.));
        assert!(
            !r.iter()
                .any(|r| r.condition == Condition::Pin || r.condition == Condition::Electrocute)
        );
    }
    #[test]
    fn large_ranked_curse_armour_and_presence_threshold_do_not_disappear() {
        let mut e = Effects::default();
        intrinsic(
            &mut e,
            "Vulnerability",
            "Curse inflicts -19210 to Total Armour",
        );
        intrinsic(
            &mut e,
            "Heart of Ice",
            "Enemies in your Presence have 16% less Freeze Threshold",
        );
        assert_eq!(
            e.modifier(Condition::ArmourReduction, Metric::FlatArmourReduction)
                .unwrap()
                .added,
            -19210.
        );
        assert_eq!(
            e.modifier(Condition::Freeze, Metric::EnemyThreshold)
                .unwrap()
                .multiplier(),
            0.84
        );
        assert!(
            e.modifier(Condition::ArmourBreak, Metric::PhysicalDamageAsArmourBreak)
                .is_none()
        );
    }
}

#[cfg(test)]
#[test]
fn exact_damaging_ailment_duration_and_faster_radius_text_is_shared() {
    let mut effects = ActorEffects::default();
    passive(
        &mut effects,
        "Verified radius jewel",
        "5% increased Duration of Damaging Ailments on Enemies",
    );
    passive(
        &mut effects,
        "Verified radius jewel",
        "Damaging Ailments deal damage 3% faster",
    );
    for c in [Condition::Poison, Condition::Bleeding, Condition::Ignite] {
        assert_eq!(
            effects
                .player
                .modifier(c, Metric::Duration)
                .unwrap()
                .increased,
            5.
        );
        assert_eq!(
            effects
                .player
                .modifier(c, Metric::FasterDamage)
                .unwrap()
                .increased,
            3.
        );
        assert!(effects.minion.modifier(c, Metric::FasterDamage).is_none());
    }
    assert!(
        effects
            .player
            .modifier(Condition::Freeze, Metric::Duration)
            .is_none()
    );
    assert!(
        effects
            .player
            .modifier(Condition::Shock, Metric::FasterDamage)
            .is_none()
    );
}
