//! Exact Time-Lost affix subset cross-checked against the runtime pool and
//! PoB2 v0.26.0 Data/ModJewel.lua node types. Unmodeled modifiers are refused.
use super::{Affix, Error, Jewel, Roll, Side};
use crate::radius_jewels::{self as radius, NodeKind, Size};
use catalog::Module;
use serde_json::Value;
use std::path::Path;

pub(super) fn family(id: &str) -> Option<&'static radius::Family> {
    radius::FAMILIES
        .iter()
        .find(|f| f.id == id && f.kind == radius::Kind::TimeLost)
}

const fn rule(
    id: &'static str,
    side: Side,
    group: &'static str,
    min: u16,
    max: u16,
    stat: &'static str,
) -> Affix {
    Affix {
        id,
        side,
        group,
        pool_family: group,
        min,
        max,
        stat_id: stat,
        effects: &[],
    }
}

// The affix exclusion group and weighted pool family are distinct identities.
const fn rule_with_pool(
    id: &'static str,
    side: Side,
    group: &'static str,
    pool_family: &'static str,
    min: u16,
    max: u16,
    stat: &'static str,
) -> Affix {
    Affix {
        pool_family,
        ..rule(id, side, group, min, max, stat)
    }
}

const AFFIXES: [Affix; 6] = [
    rule(
        "JewelRadiusPhysicalDamage",
        Side::Prefix,
        "PhysicalDamagePercent",
        1,
        2,
        "physical_damage_+%",
    ),
    rule(
        "JewelRadiusAttackSpeed",
        Side::Suffix,
        "IncreasedAttackSpeed",
        1,
        2,
        "attack_speed_+%",
    ),
    rule(
        "JewelRadiusMinionDamage",
        Side::Prefix,
        "MinionDamage",
        1,
        2,
        "minion_damage_+%",
    ),
    rule_with_pool(
        "JewelRadiusEnergyShield",
        Side::Prefix,
        "EnergyShieldPercent",
        "GlobalEnergyShieldPercent",
        2,
        3,
        "maximum_energy_shield_+%",
    ),
    rule(
        "JewelRadiusCastSpeed",
        Side::Suffix,
        "IncreasedCastSpeed",
        1,
        2,
        "base_cast_speed_+%",
    ),
    rule(
        "JewelRadiusMediumSize",
        Side::Prefix,
        "JewelRadiusLargerRadius",
        150,
        150,
        "local_jewel_effect_base_radius",
    ),
];

// Each additional node kind was independently checked against the current
// PoE2DB Time-Lost_Jewels table (2026-12-23); exact text, modifier identity,
// pool membership and numeric range come from our pinned native catalog.
// Mask bits correspond to Ruby, Emerald, Sapphire, Diamond (403–406).
struct Extra {
    affix: Affix,
    mask: u8,
    kind: NodeKind,
    title: &'static str,
    template: &'static str,
}
const fn extra(
    affix: Affix,
    mask: u8,
    kind: NodeKind,
    title: &'static str,
    template: &'static str,
) -> Extra {
    Extra {
        affix,
        mask,
        kind,
        title,
        template,
    }
}
const EXTRA: &[Extra] = &[
    extra(
        rule_with_pool(
            "JewelRadiusArmour",
            Side::Prefix,
            "IncreasedPhysicalDamageReductionRatingPercent",
            "GlobalPhysicalDamageReductionRatingPercent",
            2,
            3,
            "physical_damage_reduction_rating_+%",
        ),
        0b1001,
        NodeKind::Small,
        "Small passives: increased Armour",
        "{n}% increased Armour",
    ),
    extra(
        rule_with_pool(
            "JewelRadiusEvasion",
            Side::Prefix,
            "EvasionRatingPercent",
            "GlobalEvasionRatingPercent",
            2,
            3,
            "evasion_rating_+%",
        ),
        0b1010,
        NodeKind::Small,
        "Small passives: increased Evasion Rating",
        "{n}% increased Evasion Rating",
    ),
    extra(
        rule(
            "JewelRadiusAttackDamage",
            Side::Prefix,
            "AttackDamage",
            1,
            2,
            "attack_damage_+%",
        ),
        0b1011,
        NodeKind::Small,
        "Small passives: increased Attack Damage",
        "{n}% increased Attack Damage",
    ),
    extra(
        rule(
            "JewelRadiusElementalDamage",
            Side::Prefix,
            "ElementalDamagePercent",
            1,
            2,
            "elemental_damage_+%",
        ),
        0b1111,
        NodeKind::Small,
        "Small passives: increased Elemental Damage",
        "{n}% increased Elemental Damage",
    ),
    extra(
        rule(
            "JewelRadiusFireDamage",
            Side::Prefix,
            "FireDamagePercentage",
            1,
            2,
            "fire_damage_+%",
        ),
        0b1001,
        NodeKind::Small,
        "Small passives: increased Fire Damage",
        "{n}% increased Fire Damage",
    ),
    extra(
        rule(
            "JewelRadiusColdDamage",
            Side::Prefix,
            "ColdDamagePercentage",
            1,
            2,
            "cold_damage_+%",
        ),
        0b1100,
        NodeKind::Small,
        "Small passives: increased Cold Damage",
        "{n}% increased Cold Damage",
    ),
    extra(
        rule(
            "JewelRadiusLightningDamage",
            Side::Prefix,
            "LightningDamagePercentage",
            1,
            2,
            "lightning_damage_+%",
        ),
        0b1010,
        NodeKind::Small,
        "Small passives: increased Lightning Damage",
        "{n}% increased Lightning Damage",
    ),
    extra(
        rule(
            "JewelRadiusChaosDamage",
            Side::Prefix,
            "IncreasedChaosDamage",
            1,
            2,
            "chaos_damage_+%",
        ),
        0b1100,
        NodeKind::Small,
        "Small passives: increased Chaos Damage",
        "{n}% increased Chaos Damage",
    ),
    extra(
        rule_with_pool(
            "JewelRadiusSpellDamage",
            Side::Prefix,
            "WeaponCasterDamagePrefix",
            "WeaponSpellDamage",
            1,
            2,
            "spell_damage_+%",
        ),
        0b1100,
        NodeKind::Small,
        "Small passives: increased Spell Damage",
        "{n}% increased Spell Damage",
    ),
    extra(
        rule(
            "JewelRadiusMeleeDamage",
            Side::Prefix,
            "MeleeDamage",
            1,
            2,
            "melee_damage_+%",
        ),
        0b1001,
        NodeKind::Small,
        "Small passives: increased Melee Damage",
        "{n}% increased Melee Damage",
    ),
    extra(
        rule_with_pool(
            "JewelRadiusPlantDamage",
            Side::Prefix,
            "DamageForm",
            "PlantDamageForJewel",
            1,
            2,
            "plant_skill_damage_+%",
        ),
        0b1111,
        NodeKind::Small,
        "Small passives: increased Damage with Plant Skills",
        "{n}% increased Damage with Plant Skills",
    ),
    extra(
        rule(
            "JewelRadiusCriticalDamage",
            Side::Suffix,
            "CriticalStrikeMultiplier",
            6,
            9,
            "base_critical_strike_multiplier_+",
        ),
        0b1111,
        NodeKind::Notable,
        "Notables: increased Critical Damage Bonus",
        "{n}% increased Critical Damage Bonus",
    ),
    extra(
        rule_with_pool(
            "JewelRadiusLifeRecoup",
            Side::Suffix,
            "DamageTakenGainedAsLife",
            "LifeRecoupForJewel",
            1,
            1,
            "damage_taken_goes_to_life_over_4_seconds_%",
        ),
        0b1100,
        NodeKind::Notable,
        "Notables: Damage taken Recouped as Life",
        "{n}% of Damage taken Recouped as Life",
    ),
    extra(
        rule(
            "JewelRadiusMinionLife",
            Side::Prefix,
            "MinionLife",
            1,
            2,
            "minion_maximum_life_+%",
        ),
        0b1001,
        NodeKind::Small,
        "Small passives: Minions have increased maximum Life",
        "Minions have {n}% increased maximum Life",
    ),
    extra(
        rule_with_pool(
            "JewelRadiusMinionResistances",
            Side::Suffix,
            "MinionElementalResistances",
            "MinionElementalResistance",
            1,
            2,
            "minion_elemental_resistance_%",
        ),
        0b1100,
        NodeKind::Small,
        "Small passives: Minion Elemental Resistances",
        "Minions have +{n}% to all Elemental Resistances",
    ),
    extra(
        rule(
            "JewelRadiusPresenceRadius",
            Side::Prefix,
            "PresenceRadius",
            8,
            12,
            "presence_area_+%",
        ),
        0b1101,
        NodeKind::Notable,
        "Notables: increased Presence Area of Effect",
        "{n}% increased Presence Area of Effect",
    ),
    extra(
        rule(
            "JewelRadiusArmourBreak",
            Side::Prefix,
            "ArmourBreak",
            1,
            2,
            "armour_break_amount_+%",
        ),
        0b1001,
        NodeKind::Small,
        "Small passives: increased Armour Break",
        "Break {n}% increased Armour",
    ),
    extra(
        rule(
            "JewelRadiusAilmentEffect",
            Side::Prefix,
            "AilmentEffect",
            4,
            6,
            "ailment_effect_+%",
        ),
        0b1110,
        NodeKind::Notable,
        "Notables: increased Magnitude of Ailments you inflict",
        "{n}% increased Magnitude of Ailments you inflict",
    ),
    extra(
        rule(
            "JewelRadiusEnergyShieldDelay",
            Side::Prefix,
            "EnergyShieldDelay",
            5,
            7,
            "energy_shield_delay_-%",
        ),
        0b1100,
        NodeKind::Notable,
        "Notables: faster start of Energy Shield Recharge",
        "{n}% faster start of Energy Shield Recharge",
    ),
    extra(
        rule(
            "JewelRadiusImpaleSurpassingExtract",
            Side::Suffix,
            "ImpaleSurpassingChanceExtraction",
            3,
            4,
            "surpassing_chance_%_to_extract_up_to_an_additional_impale_stack",
        ),
        0b1010,
        NodeKind::Notable,
        "Notables: Surpassing chance to extract an additional Impale",
        "{n}% Surpassing chance to extract an additional Impale",
    ),
    extra(
        rule(
            "JewelRadiusImpaleMagnitude",
            Side::Prefix,
            "ImpaleEffect",
            2,
            3,
            "impale_magnitude_+%",
        ),
        0b1010,
        NodeKind::Small,
        "Small passives: increased Impale Magnitude",
        "{n}% increased Impale Magnitude",
    ),
    extra(
        rule_with_pool(
            "JewelRadiusBleedingEffect",
            Side::Prefix,
            "BleedingDamage",
            "BleedDotMultiplier",
            4,
            6,
            "base_bleeding_effect_+%",
        ),
        0b1001,
        NodeKind::Notable,
        "Notables: increased Magnitude of Bleeding you inflict",
        "{n}% increased Magnitude of Bleeding you inflict",
    ),
    extra(
        rule(
            "JewelRadiusIgniteEffect",
            Side::Prefix,
            "IgniteEffect",
            4,
            6,
            "base_ignite_effect_+%",
        ),
        0b1101,
        NodeKind::Notable,
        "Notables: increased Ignite Magnitude",
        "{n}% increased Ignite Magnitude",
    ),
    extra(
        rule_with_pool(
            "JewelRadiusCurseEffect",
            Side::Prefix,
            "CurseEffectiveness",
            "CurseEffectivenessForJewel",
            1,
            1,
            "curse_effect_+%",
        ),
        0b1100,
        NodeKind::Notable,
        "Notables: increased Curse Magnitudes",
        "{n}% increased Curse Magnitudes",
    ),
    extra(
        rule(
            "JewelRadiusPoisonDamage",
            Side::Prefix,
            "PoisonEffect",
            4,
            6,
            "base_poison_effect_+%",
        ),
        0b1010,
        NodeKind::Notable,
        "Notables: increased Magnitude of Poison you inflict",
        "{n}% increased Magnitude of Poison you inflict",
    ),
    extra(
        rule(
            "JewelRadiusShockEffect",
            Side::Prefix,
            "ShockEffect",
            5,
            7,
            "shock_effect_+%",
        ),
        0b1110,
        NodeKind::Notable,
        "Notables: increased Magnitude of Shock you inflict",
        "{n}% increased Magnitude of Shock you inflict",
    ),
    extra(
        rule(
            "JewelRadiusAilmentChance",
            Side::Suffix,
            "AilmentChance",
            4,
            6,
            "ailment_chance_+%",
        ),
        0b1110,
        NodeKind::Notable,
        "Notables: increased chance to inflict Ailments",
        "{n}% increased chance to inflict Ailments",
    ),
    extra(
        rule(
            "JewelRadiusArmourBreakDuration",
            Side::Suffix,
            "ArmourBreakDuration",
            6,
            9,
            "armour_break_and_sundered_armour_duration_+%",
        ),
        0b1001,
        NodeKind::Notable,
        "Notables: increased Armour Break Duration",
        "{n}% increased Armour Break Duration",
    ),
    extra(
        rule(
            "JewelRadiusBleedingDuration",
            Side::Suffix,
            "BleedDuration",
            4,
            6,
            "base_bleed_duration_+%",
        ),
        0b1001,
        NodeKind::Notable,
        "Notables: increased Bleeding Duration",
        "{n}% increased Bleeding Duration",
    ),
    extra(
        rule(
            "JewelRadiusChillDuration",
            Side::Suffix,
            "IncreasedChillDuration",
            8,
            12,
            "chill_duration_+%",
        ),
        0b1100,
        NodeKind::Notable,
        "Notables: increased Chill Duration on Enemies",
        "{n}% increased Chill Duration on Enemies",
    ),
    extra(
        rule(
            "JewelRadiusCurseDuration",
            Side::Suffix,
            "BaseCurseDuration",
            2,
            4,
            "base_curse_duration_+%",
        ),
        0b1100,
        NodeKind::Small,
        "Small passives: increased Curse Duration",
        "{n}% increased Curse Duration",
    ),
    extra(
        rule(
            "JewelRadiusDamagingAilmentDuration",
            Side::Suffix,
            "DamagingAilmentDuration",
            4,
            5,
            "damaging_ailment_duration_+%",
        ),
        0b1110,
        NodeKind::Notable,
        "Notables: increased Duration of Damaging Ailments on Enemies",
        "{n}% increased Duration of Damaging Ailments on Enemies",
    ),
    extra(
        rule(
            "JewelRadiusElementalAilmentDuration",
            Side::Suffix,
            "ElementalAilmentDuration",
            3,
            5,
            "ignite_shock_chill_duration_+%",
        ),
        0b1010,
        NodeKind::Notable,
        "Notables: increased Duration of Ignite, Shock and Chill on Enemies",
        "{n}% increased Duration of Ignite, Shock and Chill on Enemies",
    ),
    extra(
        rule_with_pool(
            "JewelRadiusFasterAilments",
            Side::Suffix,
            "FasterAilmentDamage",
            "FasterAilmentDamageForJewel",
            2,
            3,
            "damaging_ailments_deal_damage_+%_faster",
        ),
        0b1110,
        NodeKind::Notable,
        "Notables: Damaging Ailments deal damage faster",
        "Damaging Ailments deal damage {n}% faster",
    ),
    extra(
        rule(
            "JewelRadiusFreezeAmount",
            Side::Suffix,
            "FreezeDamageIncrease",
            6,
            9,
            "hit_damage_freeze_multiplier_+%",
        ),
        0b1100,
        NodeKind::Notable,
        "Notables: increased Freeze Buildup",
        "{n}% increased Freeze Buildup",
    ),
    extra(
        rule(
            "JewelRadiusIgniteChance",
            Side::Suffix,
            "IgniteChanceIncrease",
            2,
            3,
            "ignite_chance_+%",
        ),
        0b1101,
        NodeKind::Small,
        "Small passives: increased Flammability Magnitude",
        "{n}% increased Flammability Magnitude",
    ),
    extra(
        rule(
            "JewelRadiusIncreasedDuration",
            Side::Suffix,
            "SkillEffectDuration",
            3,
            5,
            "skill_effect_duration_+%",
        ),
        0b1101,
        NodeKind::Notable,
        "Notables: increased Skill Effect Duration",
        "{n}% increased Skill Effect Duration",
    ),
    extra(
        rule(
            "JewelRadiusMinionAttackandCastSpeed",
            Side::Suffix,
            "MinionAttackSpeedAndCastSpeed",
            1,
            2,
            "minion_attack_and_cast_speed_+%",
        ),
        0b1100,
        NodeKind::Notable,
        "Notables: Minions have increased Attack and Cast Speed",
        "Minions have {n}% increased Attack and Cast Speed",
    ),
    extra(
        rule_with_pool(
            "JewelRadiusMinionCriticalChance",
            Side::Suffix,
            "MinionCriticalStrikeChance",
            "MinionCriticalStrikeChanceIncrease",
            6,
            9,
            "minion_critical_strike_chance_+%",
        ),
        0b1100,
        NodeKind::Notable,
        "Notables: Minions have increased Critical Hit Chance",
        "Minions have {n}% increased Critical Hit Chance",
    ),
    extra(
        rule(
            "JewelRadiusMinionCriticalMultiplier",
            Side::Suffix,
            "MinionCriticalStrikeMultiplier",
            8,
            12,
            "minion_critical_strike_multiplier_+",
        ),
        0b1100,
        NodeKind::Notable,
        "Notables: Minions have increased Critical Damage Bonus",
        "Minions have {n}% increased Critical Damage Bonus",
    ),
    extra(
        rule(
            "JewelRadiusPinBuildup",
            Side::Suffix,
            "PinBuildup",
            6,
            9,
            "hit_damage_pin_multiplier_+%",
        ),
        0b1010,
        NodeKind::Notable,
        "Notables: increased Pin Buildup",
        "{n}% increased Pin Buildup",
    ),
    extra(
        rule(
            "JewelRadiusPoisonDuration",
            Side::Suffix,
            "PoisonDuration",
            4,
            6,
            "base_poison_duration_+%",
        ),
        0b1010,
        NodeKind::Notable,
        "Notables: increased Poison Duration",
        "{n}% increased Poison Duration",
    ),
    extra(
        rule(
            "JewelRadiusShockChance",
            Side::Suffix,
            "ShockChanceIncrease",
            2,
            3,
            "shock_chance_+%",
        ),
        0b1110,
        NodeKind::Small,
        "Small passives: increased chance to Shock",
        "{n}% increased chance to Shock",
    ),
    extra(
        rule(
            "JewelRadiusShockDuration",
            Side::Suffix,
            "ShockDuration",
            2,
            3,
            "shock_duration_+%",
        ),
        0b1110,
        NodeKind::Small,
        "Small passives: increased Shock Duration",
        "{n}% increased Shock Duration",
    ),
    extra(
        rule(
            "JewelRadiusStunBuildup",
            Side::Suffix,
            "StunDamageIncrease",
            6,
            9,
            "hit_damage_stun_multiplier_+%",
        ),
        0b1001,
        NodeKind::Notable,
        "Notables: increased Stun Buildup",
        "{n}% increased Stun Buildup",
    ),
    extra(
        rule(
            "JewelRadiusManaRegeneration",
            Side::Suffix,
            "ManaRegeneration",
            1,
            2,
            "mana_regeneration_rate_+%",
        ),
        0b1100,
        NodeKind::Small,
        "Small passives: increased Mana Regeneration Rate",
        "{n}% increased Mana Regeneration Rate",
    ),
    extra(
        rule(
            "JewelRadiusWitheredEffect",
            Side::Prefix,
            "WitheredEffect",
            3,
            5,
            "withered_magnitude_+%",
        ),
        0b1100,
        NodeKind::Notable,
        "Notables: increased Withered Magnitude",
        "{n}% increased Withered Magnitude",
    ),
    extra(
        rule_with_pool(
            "JewelRadiusMarkEffect",
            Side::Prefix,
            "CurseEffectiveness",
            "MarkEffect",
            2,
            3,
            "mark_effect_+%",
        ),
        0b1010,
        NodeKind::Notable,
        "Notables: increased Effect of your Mark Skills",
        "{n}% increased Effect of your Mark Skills",
    ),
    extra(
        rule(
            "JewelRadiusMarkDuration",
            Side::Suffix,
            "MarkDuration",
            3,
            4,
            "mark_skill_duration_+%",
        ),
        0b1010,
        NodeKind::Small,
        "Small passives: Mark Skills have increased Skill Effect Duration",
        "Mark Skills have {n}% increased Skill Effect Duration",
    ),
    extra(
        rule(
            "JewelRadiusFreezeThreshold",
            Side::Suffix,
            "FreezeThreshold",
            2,
            4,
            "freeze_threshold_+%",
        ),
        0b1100,
        NodeKind::Small,
        "Small passives: increased Freeze Threshold",
        "{n}% increased Freeze Threshold",
    ),
    extra(
        rule(
            "JewelRadiusStunThreshold",
            Side::Suffix,
            "IncreasedStunThreshold",
            1,
            2,
            "stun_threshold_+%",
        ),
        0b1001,
        NodeKind::Small,
        "Small passives: increased Stun Threshold",
        "{n}% increased Stun Threshold",
    ),
];

pub(super) fn affixes(id: &str) -> Option<impl Iterator<Item = &'static Affix>> {
    let f = family(id)?;
    let (allowed, bit): (&[usize], u8) = match f.name {
        "Time-Lost Ruby" => (&[0, 5], 1),
        "Time-Lost Emerald" => (&[1, 5], 2),
        "Time-Lost Sapphire" => (&[2, 3, 4, 5], 4),
        "Time-Lost Diamond" => (&[0, 1, 2, 3, 4, 5], 8),
        _ => return None,
    };
    Some(
        allowed.iter().map(|&index| &AFFIXES[index]).chain(
            EXTRA
                .iter()
                .filter(move |r| r.mask & bit != 0)
                .map(|r| &r.affix),
        ),
    )
}

pub fn title(id: &str) -> Option<&'static str> {
    Some(match id {
        "JewelRadiusPhysicalDamage" => "Small passives also grant increased Global Physical Damage",
        "JewelRadiusAttackSpeed" => "Notables also grant increased Attack Speed",
        "JewelRadiusMinionDamage" => "Small passives also grant increased Minion Damage",
        "JewelRadiusEnergyShield" => "Small passives also grant increased Maximum Energy Shield",
        "JewelRadiusCastSpeed" => "Notables also grant increased Cast Speed",
        "JewelRadiusMediumSize" => "Upgrades radius to Medium",
        _ => return EXTRA.iter().find(|r| r.affix.id == id).map(|r| r.title),
    })
}

pub(super) fn size(jewel: &Jewel) -> Size {
    if jewel.mods().iter().any(|r| r.id == "JewelRadiusMediumSize") {
        Size::Medium
    } else {
        Size::Small
    }
}

pub(super) fn line(roll: &Roll, kind: NodeKind) -> Option<String> {
    let n = roll.roll;
    Some(match (roll.id.as_str(), kind) {
        ("JewelRadiusPhysicalDamage", NodeKind::Small) => format!("{n}% increased Physical Damage"),
        ("JewelRadiusAttackSpeed", NodeKind::Notable) => format!("{n}% increased Attack Speed"),
        ("JewelRadiusMinionDamage", NodeKind::Small) => {
            format!("Minions deal {n}% increased Damage")
        }
        ("JewelRadiusEnergyShield", NodeKind::Small) => {
            format!("{n}% increased maximum Energy Shield")
        }
        ("JewelRadiusCastSpeed", NodeKind::Notable) => format!("{n}% increased Cast Speed"),
        _ => {
            return EXTRA
                .iter()
                .find(|r| r.affix.id == roll.id && r.kind == kind)
                .map(|r| r.template.replace("{n}", &n.to_string()));
        }
    })
}

pub(super) fn verify(release: &Path, jewel: &Jewel) -> Result<(), Error> {
    let data_err = |e: &dyn std::fmt::Display| Error::Catalog(e.to_string());
    let fail = || {
        Error::Catalog(format!(
            "Time-Lost item {} or its modifier pool differs from the checked rules.",
            jewel.id()
        ))
    };
    let base = catalog::exact(release, Module::Bases, jewel.id())
        .map_err(|e| data_err(&e))?
        .ok_or_else(fail)?;
    let raw: Value = serde_json::from_str(&base.detail).map_err(|e| data_err(&e))?;
    if base.category != "Jewels"
        || raw["state"] != "released"
        || raw["implicits"] != serde_json::json!(["JewelRadiusImplicit"])
    {
        return Err(fail());
    }
    let pool = catalog::pool_candidates(release, jewel.id(), 1).map_err(|e| data_err(&e))?;
    for roll in jewel.mods() {
        let rule = affixes(jewel.id())
            .and_then(|mut rules| rules.find(|a| a.id == roll.id))
            .ok_or_else(fail)?;
        let id = format!("mod:{}", rule.id);
        if pool
            .iter()
            .filter(|(candidate, _, side, gate)| {
                candidate == &id && side == rule.side.key() && *gate == 1
            })
            .count()
            != 1
        {
            return Err(fail());
        }
        let row = catalog::exact(release, rule.side.module(), &id)
            .map_err(|e| data_err(&e))?
            .ok_or_else(fail)?;
        let raw: Value = serde_json::from_str(&row.detail).map_err(|e| data_err(&e))?;
        let stats = raw["stats"].as_array().ok_or_else(fail)?;
        let has_stat = |id: &str, min: u16, max: u16| {
            stats.iter().any(|v| {
                v["id"] == id
                    && v["min"].as_u64() == Some(u64::from(min))
                    && v["max"].as_u64() == Some(u64::from(max))
            })
        };
        let good = has_stat(rule.stat_id, rule.min, rule.max)
            && if rule.id == "JewelRadiusMediumSize" {
                stats.len() == 2 && has_stat("local_jewel_display_radius_change", 1, 1)
            } else {
                stats.len() == 1
            };
        if raw["domain"] != "misc"
            || raw["generation"] != rule.side.key()
            || raw["groups"] != serde_json::json!([rule.group])
            || !good
        {
            return Err(fail());
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::jewels::Rarity;
    #[test]
    fn exact_current_radius_affixes_have_pinned_pool_and_node_kind() {
        let release = catalog::default_release();
        for row in EXTRA {
            for (i, family) in radius::FAMILIES.iter().take(4).enumerate() {
                let allowed = row.mask & (1 << i) != 0;
                let candidate = Jewel::new(
                    family.id,
                    Rarity::Magic,
                    vec![Roll {
                        id: row.affix.id.into(),
                        roll: row.affix.min,
                    }],
                );
                assert_eq!(candidate.is_ok(), allowed, "{} {}", family.id, row.affix.id);
                if let Ok(jewel) = candidate {
                    verify(&release, &jewel)
                        .unwrap_or_else(|e| panic!("{} {}: {e}", family.id, row.affix.id));
                }
            }
            for kind in [
                NodeKind::Small,
                NodeKind::Notable,
                NodeKind::Attribute,
                NodeKind::Keystone,
                NodeKind::Socket,
            ] {
                let roll = Roll {
                    id: row.affix.id.into(),
                    roll: row.affix.max,
                };
                assert_eq!(
                    line(&roll, kind).is_some(),
                    kind == row.kind,
                    "{} {kind:?}",
                    row.affix.id
                );
            }
        }
    }
}

#[cfg(test)]
mod additive_tests {
    use super::*;
    use crate::jewels::{Jewel, Rarity, Roll};
    #[test]
    fn exact_additive_radius_rules_match_all_four_pools() {
        let release = catalog::default_release();
        for f in radius::FAMILIES
            .iter()
            .filter(|f| f.kind == radius::Kind::TimeLost)
        {
            for a in affixes(f.id).unwrap() {
                let selected = Roll {
                    id: a.id.into(),
                    roll: a.max,
                };
                let jewel = Jewel::new(f.id, Rarity::Magic, vec![selected.clone()]).unwrap();
                verify(&release, &jewel).unwrap_or_else(|e| panic!("{} {} {e}", f.name, a.id));
                if a.id != "JewelRadiusMediumSize" {
                    assert_ne!(
                        line(&selected, NodeKind::Small).is_some(),
                        line(&selected, NodeKind::Notable).is_some(),
                        "{}",
                        a.id
                    );
                }
                assert!(line(&selected, NodeKind::Attribute).is_none());
            }
        }
    }
}
