//! Exact Time-Lost affix subset cross-checked against the runtime pool and
//! native game Mods.RadiusJewelType. Special scaling uses exact source proof.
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
    min: i16,
    max: i16,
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
    min: i16,
    max: i16,
    stat: &'static str,
) -> Affix {
    Affix {
        pool_family,
        ..rule(id, side, group, min, max, stat)
    }
}

const AFFIXES: [Affix; 9] = [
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
    rule_with_pool(
        "JewelRadiusLargeSize",
        Side::Prefix,
        "JewelRadiusLargerRadius",
        "JewelRadiusLargerRadiusTwo",
        300,
        300,
        "local_jewel_effect_base_radius",
    ),
    rule(
        "JewelRadiusSmallNodeEffect",
        Side::Suffix,
        "JewelRadiusSmallNodeEffect",
        16,
        24,
        "local_jewel_small_passive_in_radius_effect_+%",
    ),
    rule(
        "JewelRadiusNotableEffectNew",
        Side::Suffix,
        "JewelRadiusNotableEffect",
        16,
        24,
        "local_jewel_notable_passive_in_radius_effect_+%",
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
    // All remaining additive rows: exact local Mods.RadiusJewelType, pinned catalog.
    extra(
        rule_with_pool(
            "JewelRadiusAccuracy",
            Side::Prefix,
            "IncreasedAccuracyPercent",
            "IncreasedAccuracyPercent",
            1,
            2,
            "accuracy_rating_+%",
        ),
        0b1010,
        NodeKind::Small,
        "Small passives: X% increased Accuracy Rating",
        "{n}% increased Accuracy Rating",
    ),
    extra(
        rule_with_pool(
            "JewelRadiusAilmentThreshold",
            Side::Suffix,
            "AilmentThreshold",
            "IncreasedAilmentThreshold",
            2,
            3,
            "ailment_threshold_+%",
        ),
        0b1010,
        NodeKind::Small,
        "Small passives: X% increased Elemental Ailment Threshold",
        "{n}% increased Elemental Ailment Threshold",
    ),
    extra(
        rule_with_pool(
            "JewelRadiusAilmentThresholdfromEnergyShield",
            Side::Suffix,
            "AilmentThresholdfromEnergyShield",
            "AilmentThresholdfromEnergyShield",
            1,
            2,
            "add_%_maximum_energy_shield_to_ailment_threshold",
        ),
        0b1100,
        NodeKind::Small,
        "Small passives: Add X% of maximum Energy Shield to your Ailment Threshold",
        "Add {n}% of maximum Energy Shield to your Ailment Threshold",
    ),
    extra(
        rule_with_pool(
            "JewelRadiusAmbushDamage",
            Side::Prefix,
            "AmbushDamage",
            "AmbushDamage",
            2,
            3,
            "ambushing_skill_damage_+%",
        ),
        0b1010,
        NodeKind::Small,
        "Small passives: X% increased Damage with Ambushing Skills",
        "{n}% increased Damage with Ambushing Skills",
    ),
    extra(
        rule_with_pool(
            "JewelRadiusAreaofEffect",
            Side::Prefix,
            "AreaOfEffect",
            "AreaOfEffect",
            2,
            3,
            "base_skill_area_of_effect_+%",
        ),
        0b1101,
        NodeKind::Notable,
        "Notables: X% increased Area of Effect",
        "{n}% increased Area of Effect",
    ),
    extra(
        rule_with_pool(
            "JewelRadiusBannerArea",
            Side::Prefix,
            "BannerArea",
            "BannerArea",
            2,
            3,
            "banner_area_of_effect_+%",
        ),
        0b1001,
        NodeKind::Small,
        "Small passives: Banner Skills have X% increased Area of Effect",
        "Banner Skills have {n}% increased Area of Effect",
    ),
    extra(
        rule_with_pool(
            "JewelRadiusBannerDuration",
            Side::Suffix,
            "BannerDuration",
            "BannerDuration",
            3,
            4,
            "banner_duration_+%",
        ),
        0b1001,
        NodeKind::Small,
        "Small passives: Banner Skills have X% increased Duration",
        "Banner Skills have {n}% increased Duration",
    ),
    extra(
        rule_with_pool(
            "JewelRadiusBannerValourGained",
            Side::Suffix,
            "BannerValourGained",
            "BannerValourGained",
            8,
            12,
            "glory_generation_+%_for_banners",
        ),
        0b1001,
        NodeKind::Notable,
        "Notables: X% increased Glory generation for Banner Skills",
        "{n}% increased Glory generation for Banner Skills",
    ),
    extra(
        rule_with_pool(
            "JewelRadiusBlindEffect",
            Side::Prefix,
            "BlindEffect",
            "BlindEffect",
            3,
            5,
            "blind_effect_+%",
        ),
        0b1010,
        NodeKind::Notable,
        "Notables: X% increased Blind Effect",
        "{n}% increased Blind Effect",
    ),
    extra(
        rule_with_pool(
            "JewelRadiusBlock",
            Side::Prefix,
            "IncreasedBlockChance",
            "IncreasedBlockChance",
            1,
            3,
            "block_chance_+%",
        ),
        0b1001,
        NodeKind::Notable,
        "Notables: X% increased Block chance",
        "{n}% increased Block chance",
    ),
    extra(
        rule_with_pool(
            "JewelRadiusBowAccuracyRating",
            Side::Prefix,
            "SpecificWeaponAccuracy",
            "BowIncreasedAccuracyRating",
            1,
            2,
            "bow_accuracy_rating_+%",
        ),
        0b1010,
        NodeKind::Small,
        "Small passives: X% increased Accuracy Rating with Bows",
        "{n}% increased Accuracy Rating with Bows",
    ),
    extra(
        rule_with_pool(
            "JewelRadiusBowDamage",
            Side::Prefix,
            "SpecificWeaponDamage",
            "IncreasedBowDamageForJewel",
            1,
            2,
            "bow_damage_+%",
        ),
        0b1010,
        NodeKind::Small,
        "Small passives: X% increased Damage with Bows",
        "{n}% increased Damage with Bows",
    ),
    extra(
        rule_with_pool(
            "JewelRadiusChainFromTerrain",
            Side::Suffix,
            "ChainFromTerrain",
            "ChainFromTerrain",
            1,
            2,
            "projectile_chance_to_chain_1_extra_time_from_terrain_%",
        ),
        0b1010,
        NodeKind::Notable,
        "Notables: Projectiles have X% chance to Chain an additional time from terrain",
        "Projectiles have {n}% chance to Chain an additional time from terrain",
    ),
    extra(
        rule_with_pool(
            "JewelRadiusCharmChargesGained",
            Side::Suffix,
            "CharmChargesGained",
            "CharmChargesGained",
            4,
            6,
            "charm_charges_gained_+%",
        ),
        0b1010,
        NodeKind::Notable,
        "Notables: X% increased Charm Charges gained",
        "{n}% increased Charm Charges gained",
    ),
    extra(
        rule_with_pool(
            "JewelRadiusCharmDamageWhileUsing",
            Side::Prefix,
            "CharmDamageWhileUsing",
            "CharmDamageWhileUsing",
            2,
            3,
            "damage_+%_while_using_charm",
        ),
        0b1010,
        NodeKind::Small,
        "Small passives: X% increased Damage while you have an active Charm",
        "{n}% increased Damage while you have an active Charm",
    ),
    extra(
        rule_with_pool(
            "JewelRadiusCharmDuration",
            Side::Suffix,
            "CharmDuration",
            "CharmDuration",
            1,
            2,
            "charm_duration_+%",
        ),
        0b1010,
        NodeKind::Small,
        "Small passives: X% increased Charm Effect Duration",
        "{n}% increased Charm Effect Duration",
    ),
    extra(
        rule_with_pool(
            "JewelRadiusColdPenetration",
            Side::Prefix,
            "ColdResistancePenetration",
            "ColdResistancePenetration",
            1,
            2,
            "base_reduce_enemy_cold_resistance_%",
        ),
        0b1100,
        NodeKind::Small,
        "Small passives: Damage Penetrates X% Cold Resistance",
        "Damage Penetrates {n}% Cold Resistance",
    ),
    extra(
        rule_with_pool(
            "JewelRadiusCompanionDamage",
            Side::Prefix,
            "CompanionDamage",
            "CompanionDamage",
            2,
            3,
            "companion_damage_+%",
        ),
        0b1010,
        NodeKind::Small,
        "Small passives: Companions deal X% increased Damage",
        "Companions deal {n}% increased Damage",
    ),
    extra(
        rule_with_pool(
            "JewelRadiusCompanionLife",
            Side::Prefix,
            "CompanionLife",
            "CompanionLife",
            2,
            3,
            "companion_maximum_life_+%",
        ),
        0b1010,
        NodeKind::Small,
        "Small passives: Companions have X% increased maximum Life",
        "Companions have {n}% increased maximum Life",
    ),
    extra(
        rule_with_pool(
            "JewelRadiusCooldownSpeed",
            Side::Suffix,
            "CooldownRecovery",
            "GlobalCooldownRecovery",
            1,
            3,
            "base_cooldown_speed_+%",
        ),
        0b1010,
        NodeKind::Notable,
        "Notables: X% increased Cooldown Recovery Rate",
        "{n}% increased Cooldown Recovery Rate",
    ),
    extra(
        rule_with_pool(
            "JewelRadiusCorpses",
            Side::Prefix,
            "AllDamage",
            "DamageIfConsumedCorpse",
            2,
            3,
            "damage_+%_if_you_have_consumed_a_corpse_recently",
        ),
        0b1100,
        NodeKind::Small,
        "Small passives: X% increased Damage if you have Consumed a Corpse Recently",
        "{n}% increased Damage if you have Consumed a Corpse Recently",
    ),
    extra(
        rule_with_pool(
            "JewelRadiusCriticalAilmentEffect",
            Side::Prefix,
            "CriticalAilmentEffect",
            "CriticalAilmentEffect",
            6,
            9,
            "critical_hit_damaging_ailment_effect_+%",
        ),
        0b1111,
        NodeKind::Notable,
        "Notables: X% increased Magnitude of Damaging Ailments you inflict with Critical Hits",
        "{n}% increased Magnitude of Damaging Ailments you inflict with Critical Hits",
    ),
    extra(
        rule_with_pool(
            "JewelRadiusCrossbowDamage",
            Side::Prefix,
            "CrossbowDamage",
            "CrossbowDamage",
            1,
            2,
            "crossbow_damage_+%",
        ),
        0b1010,
        NodeKind::Small,
        "Small passives: X% increased Damage with Crossbows",
        "{n}% increased Damage with Crossbows",
    ),
    extra(
        rule_with_pool(
            "JewelRadiusCrossbowReloadSpeed",
            Side::Suffix,
            "CrossbowReloadSpeed",
            "CrossbowReloadSpeed",
            5,
            7,
            "reload_speed_+%",
        ),
        0b1010,
        NodeKind::Notable,
        "Notables: X% increased Crossbow Reload speed",
        "{n}% increased Crossbow Reload speed",
    ),
    extra(
        rule_with_pool(
            "JewelRadiusCurseArea",
            Side::Prefix,
            "CurseAreaOfEffect",
            "CurseAreaOfEffect",
            4,
            6,
            "curse_area_of_effect_+%",
        ),
        0b1100,
        NodeKind::Notable,
        "Notables: X% increased Area of Effect of Curses",
        "{n}% increased Area of Effect of Curses",
    ),
    extra(
        rule_with_pool(
            "JewelRadiusDaggerDamage",
            Side::Prefix,
            "SpecificWeaponDamage",
            "IncreasedDaggerDamageForJewel",
            1,
            2,
            "dagger_damage_+%",
        ),
        0b1100,
        NodeKind::Small,
        "Small passives: X% increased Damage with Daggers",
        "{n}% increased Damage with Daggers",
    ),
    extra(
        rule_with_pool(
            "JewelRadiusDamageVsRareOrUnique",
            Side::Prefix,
            "DamageVsRareOrUnique",
            "DamageVsRareOrUnique",
            2,
            3,
            "damage_+%_to_rare_and_unique_enemies",
        ),
        0b1010,
        NodeKind::Small,
        "Small passives: X% increased Damage with Hits against Rare and Unique Enemies",
        "{n}% increased Damage with Hits against Rare and Unique Enemies",
    ),
    extra(
        rule_with_pool(
            "JewelRadiusDamagefromMana",
            Side::Suffix,
            "DamageRemovedFromManaBeforeLife",
            "DamageRemovedFromManaBeforeLife",
            1,
            1,
            "base_damage_removed_from_mana_before_life_%",
        ),
        0b1100,
        NodeKind::Notable,
        "Notables: X% of Damage is taken from Mana before Life",
        "{n}% of Damage is taken from Mana before Life",
    ),
    extra(
        rule_with_pool(
            "JewelRadiusDamagevsArmourBrokenEnemies",
            Side::Prefix,
            "DamagevsArmourBrokenEnemies",
            "DamagevsArmourBrokenEnemies",
            3,
            4,
            "damage_+%_against_enemies_with_fully_broken_armour",
        ),
        0b1001,
        NodeKind::Small,
        "Small passives: X% increased Damage against Enemies with Fully Broken Armour",
        "{n}% increased Damage against Enemies with Fully Broken Armour",
    ),
    extra(
        rule_with_pool(
            "JewelRadiusDebuffExpiry",
            Side::Suffix,
            "DebuffTime",
            "DebuffTimePassed",
            3,
            5,
            "debuff_time_passed_+%",
        ),
        0b1110,
        NodeKind::Notable,
        "Notables: Debuffs on you expire X% faster",
        "Debuffs on you expire {n}% faster",
    ),
    extra(
        rule_with_pool(
            "JewelRadiusEmpoweredAttackDamage",
            Side::Prefix,
            "ExertedAttackDamage",
            "ExertedAttackDamage",
            2,
            3,
            "empowered_attack_damage_+%",
        ),
        0b1001,
        NodeKind::Small,
        "Small passives: Empowered Attacks deal X% increased Damage",
        "Empowered Attacks deal {n}% increased Damage",
    ),
    extra(
        rule_with_pool(
            "JewelRadiusEnergy",
            Side::Suffix,
            "Energy",
            "EnergyGeneration",
            2,
            4,
            "energy_generated_+%",
        ),
        0b1100,
        NodeKind::Notable,
        "Notables: Meta Skills gain X% increased Energy",
        "Meta Skills gain {n}% increased Energy",
    ),
    extra(
        rule_with_pool(
            "JewelRadiusFirePenetration",
            Side::Prefix,
            "FireResistancePenetration",
            "FireResistancePenetration",
            1,
            2,
            "base_reduce_enemy_fire_resistance_%",
        ),
        0b1001,
        NodeKind::Small,
        "Small passives: Damage Penetrates X% Fire Resistance",
        "Damage Penetrates {n}% Fire Resistance",
    ),
    extra(
        rule_with_pool(
            "JewelRadiusFlaskChargesGained",
            Side::Suffix,
            "BeltFlaskChargesGained",
            "IncreasedFlaskChargesGained",
            3,
            5,
            "flask_charges_gained_+%",
        ),
        0b1010,
        NodeKind::Notable,
        "Notables: X% increased Flask Charges gained",
        "{n}% increased Flask Charges gained",
    ),
    extra(
        rule_with_pool(
            "JewelRadiusFlaskDuration",
            Side::Suffix,
            "FlaskDuration",
            "FlaskDuration",
            1,
            2,
            "flask_duration_+%",
        ),
        0b1010,
        NodeKind::Small,
        "Small passives: X% increased Flask Effect Duration",
        "{n}% increased Flask Effect Duration",
    ),
    extra(
        rule_with_pool(
            "JewelRadiusFocusEnergyShield",
            Side::Prefix,
            "FocusEnergyShield",
            "FocusEnergyShield",
            16,
            24,
            "energy_shield_from_focus_+%",
        ),
        0b1100,
        NodeKind::Notable,
        "Notables: X% increased Energy Shield from Equipped Focus",
        "{n}% increased Energy Shield from Equipped Focus",
    ),
    extra(
        rule_with_pool(
            "JewelRadiusForkingProjectiles",
            Side::Suffix,
            "ForkingProjectiles",
            "ForkingProjectiles",
            5,
            7,
            "chance_to_fork_extra_projectile_%",
        ),
        0b1010,
        NodeKind::Notable,
        "Notables: Projectiles have X% chance for an additional Projectile when Forking",
        "Projectiles have {n}% chance for an additional Projectile when Forking",
    ),
    extra(
        rule_with_pool(
            "JewelRadiusFragmentDamage",
            Side::Prefix,
            "HazardRearmChance",
            "FragmentDamage",
            2,
            3,
            "fragment_skill_damage_+%",
        ),
        0b1110,
        NodeKind::Small,
        "Small passives: Fragment Skills deal X% increased Damage",
        "Fragment Skills deal {n}% increased Damage",
    ),
    extra(
        rule_with_pool(
            "JewelRadiusHazardDamage",
            Side::Prefix,
            "HazardDamage",
            "HazardDamage",
            2,
            3,
            "hazard_damage_+%",
        ),
        0b1010,
        NodeKind::Small,
        "Small passives: X% increased Hazard Damage",
        "{n}% increased Hazard Damage",
    ),
    extra(
        rule_with_pool(
            "JewelRadiusHazardRearmChance",
            Side::Suffix,
            "HazardRearmChance",
            "HazardRearmChance",
            3,
            5,
            "hazard_rearm_surpassing_%_chance",
        ),
        0b1110,
        NodeKind::Notable,
        "Notables: Hazards have X% Surpassing Chance to Rearm",
        "Hazards have {n}% Surpassing Chance to Rearm",
    ),
    extra(
        rule_with_pool(
            "JewelRadiusHeraldDamage",
            Side::Prefix,
            "HeraldDamage",
            "HeraldDamage",
            2,
            4,
            "damage_+%_with_herald_skills",
        ),
        0b1010,
        NodeKind::Small,
        "Small passives: Herald Skills deal X% increased Damage",
        "Herald Skills deal {n}% increased Damage",
    ),
    extra(
        rule_with_pool(
            "JewelRadiusKnockback",
            Side::Suffix,
            "Knockback",
            "KnockbackDistance",
            4,
            6,
            "knockback_distance_+%",
        ),
        0b1001,
        NodeKind::Notable,
        "Notables: X% increased Knockback Distance",
        "{n}% increased Knockback Distance",
    ),
    extra(
        rule_with_pool(
            "JewelRadiusLifeCost",
            Side::Suffix,
            "LifeCost",
            "LifeCost",
            2,
            3,
            "base_skill_cost_life_instead_of_mana_%",
        ),
        0b1001,
        NodeKind::Notable,
        "Notables: X% of Skill Mana Costs Converted to Life Costs",
        "{n}% of Skill Mana Costs Converted to Life Costs",
    ),
    extra(
        rule_with_pool(
            "JewelRadiusLifeFlaskChargeGen",
            Side::Suffix,
            "FlaskChargeGenerationPercent",
            "LifeFlaskChargePercentGeneration",
            6,
            9,
            "life_flask_charges_gained_+%",
        ),
        0b1010,
        NodeKind::Notable,
        "Notables: X% increased Life Flask Charges gained",
        "{n}% increased Life Flask Charges gained",
    ),
    extra(
        rule_with_pool(
            "JewelRadiusLifeFlaskRecovery",
            Side::Suffix,
            "FlaskLifeRecovery",
            "GlobalFlaskLifeRecovery",
            2,
            3,
            "flask_life_to_recover_+%",
        ),
        0b1010,
        NodeKind::Small,
        "Small passives: X% increased Life Recovery from Flasks",
        "{n}% increased Life Recovery from Flasks",
    ),
    extra(
        rule_with_pool(
            "JewelRadiusLifeLeech",
            Side::Suffix,
            "LifeLeech",
            "LifeLeechAmount",
            2,
            3,
            "base_life_leech_amount_+%",
        ),
        0b1001,
        NodeKind::Small,
        "Small passives: X% increased amount of Life Leeched",
        "{n}% increased amount of Life Leeched",
    ),
    extra(
        rule_with_pool(
            "JewelRadiusLifeRegeneration",
            Side::Suffix,
            "LifeRegenerationRate",
            "LifeRegenerationRate",
            3,
            5,
            "life_regeneration_rate_+%",
        ),
        0b1001,
        NodeKind::Notable,
        "Notables: X% increased Life Regeneration rate",
        "{n}% increased Life Regeneration rate",
    ),
    extra(
        rule_with_pool(
            "JewelRadiusLifeonKill",
            Side::Suffix,
            "MaximumLifeOnKillPercent",
            "MaximumLifeOnKillPercent",
            1,
            1,
            "recover_%_maximum_life_on_kill",
        ),
        0b1100,
        NodeKind::Notable,
        "Notables: Recover X% of maximum Life on Kill",
        "Recover {n}% of maximum Life on Kill",
    ),
    extra(
        rule_with_pool(
            "JewelRadiusLightningPenetration",
            Side::Prefix,
            "LightningResistancePenetration",
            "LightningResistancePenetration",
            1,
            2,
            "base_reduce_enemy_lightning_resistance_%",
        ),
        0b1010,
        NodeKind::Small,
        "Small passives: Damage Penetrates X% Lightning Resistance",
        "Damage Penetrates {n}% Lightning Resistance",
    ),
    extra(
        rule_with_pool(
            "JewelRadiusMaceDamage",
            Side::Prefix,
            "SpecificWeaponDamage",
            "IncreasedMaceDamageForJewel",
            1,
            2,
            "mace_damage_+%",
        ),
        0b1001,
        NodeKind::Small,
        "Small passives: X% increased Damage with Maces",
        "{n}% increased Damage with Maces",
    ),
    extra(
        rule_with_pool(
            "JewelRadiusMaceStun",
            Side::Suffix,
            "MaceStun",
            "MaceStun",
            8,
            12,
            "mace_hit_damage_stun_multiplier_+%",
        ),
        0b1001,
        NodeKind::Notable,
        "Notables: X% increased Stun Buildup with Maces",
        "{n}% increased Stun Buildup with Maces",
    ),
    extra(
        rule_with_pool(
            "JewelRadiusManaFlaskChargeGen",
            Side::Suffix,
            "FlaskChargeGenerationPercent",
            "ManaFlaskChargePercentGeneration",
            6,
            9,
            "mana_flask_charges_gained_+%",
        ),
        0b1010,
        NodeKind::Notable,
        "Notables: X% increased Mana Flask Charges gained",
        "{n}% increased Mana Flask Charges gained",
    ),
    extra(
        rule_with_pool(
            "JewelRadiusManaFlaskRecovery",
            Side::Suffix,
            "FlaskManaRecovery",
            "FlaskManaRecovery",
            1,
            2,
            "flask_mana_to_recover_+%",
        ),
        0b1010,
        NodeKind::Small,
        "Small passives: X% increased Mana Recovery from Flasks",
        "{n}% increased Mana Recovery from Flasks",
    ),
    extra(
        rule_with_pool(
            "JewelRadiusManaLeech",
            Side::Suffix,
            "ManaLeechAmount",
            "ManaLeechAmount",
            1,
            2,
            "base_mana_leech_amount_+%",
        ),
        0b1010,
        NodeKind::Small,
        "Small passives: X% increased amount of Mana Leeched",
        "{n}% increased amount of Mana Leeched",
    ),
    extra(
        rule_with_pool(
            "JewelRadiusManaonKill",
            Side::Suffix,
            "ManaGainedOnKillPercentage",
            "ManaGainedOnKillPercentage",
            1,
            1,
            "maximum_mana_%_gained_on_kill",
        ),
        0b1100,
        NodeKind::Notable,
        "Notables: Recover X% of maximum Mana on Kill",
        "Recover {n}% of maximum Mana on Kill",
    ),
    extra(
        rule_with_pool(
            "JewelRadiusMarkCastSpeed",
            Side::Suffix,
            "CurseCastSpeed",
            "MarkCastSpeed",
            2,
            3,
            "mark_use_speed_+%",
        ),
        0b1010,
        NodeKind::Small,
        "Small passives: Mark Skills have X% increased Use Speed",
        "Mark Skills have {n}% increased Use Speed",
    ),
    extra(
        rule_with_pool(
            "JewelRadiusMaximumRage",
            Side::Prefix,
            "MaximumRage",
            "MaximumRage",
            1,
            1,
            "maximum_rage",
        ),
        0b1001,
        NodeKind::Notable,
        "Notables: +X to Maximum Rage",
        "+{n} to Maximum Rage",
    ),
    extra(
        rule_with_pool(
            "JewelRadiusMeleeDamageIfProjectileHitRecently",
            Side::Prefix,
            "MeleeDamageIfProjectileHitRecently",
            "MeleeDamageIfProjectileHitRecently",
            2,
            3,
            "melee_damage_+%_if_youve_dealt_projectile_attack_hit_recently",
        ),
        0b1010,
        NodeKind::Small,
        "Small passives: X% increased Melee Damage if you've dealt a Projectile Attack Hit in the past eight seconds",
        "{n}% increased Melee Damage if you've dealt a Projectile Attack Hit in the past eight seconds",
    ),
    extra(
        rule_with_pool(
            "JewelRadiusMinionArea",
            Side::Prefix,
            "MinionAreaOfEffect",
            "MinionAreaOfEffect",
            3,
            5,
            "minion_skill_area_of_effect_+%",
        ),
        0b1001,
        NodeKind::Notable,
        "Notables: Minions have X% increased Area of Effect",
        "Minions have {n}% increased Area of Effect",
    ),
    extra(
        rule_with_pool(
            "JewelRadiusMinionChaosResistance",
            Side::Suffix,
            "MinionChaosResistance",
            "MinionChaosResistance",
            1,
            2,
            "minion_chaos_resistance_%",
        ),
        0b1100,
        NodeKind::Small,
        "Small passives: Minions have +X% to Chaos Resistance",
        "Minions have +{n}% to Chaos Resistance",
    ),
    extra(
        rule_with_pool(
            "JewelRadiusMinionPhysicalDamageReduction",
            Side::Suffix,
            "MinionPhysicalDamageReduction",
            "MinionPhysicalDamageReduction",
            1,
            2,
            "minion_additional_physical_damage_reduction_%",
        ),
        0b1001,
        NodeKind::Small,
        "Small passives: Minions have X% additional Physical Damage Reduction",
        "Minions have {n}% additional Physical Damage Reduction",
    ),
    extra(
        rule_with_pool(
            "JewelRadiusMovementSpeed",
            Side::Suffix,
            "MovementVelocity",
            "MovementVelocity",
            1,
            1,
            "base_movement_velocity_+%",
        ),
        0b1010,
        NodeKind::Notable,
        "Notables: X% increased Movement Speed",
        "{n}% increased Movement Speed",
    ),
    extra(
        rule_with_pool(
            "JewelRadiusOfferingDuration",
            Side::Suffix,
            "OfferingDuration",
            "OfferingDuration",
            8,
            12,
            "offering_duration_+%",
        ),
        0b1100,
        NodeKind::Notable,
        "Notables: Offering Skills have X% increased Duration",
        "Offering Skills have {n}% increased Duration",
    ),
    extra(
        rule_with_pool(
            "JewelRadiusOfferingLife",
            Side::Prefix,
            "OfferingLife",
            "OfferingLife",
            2,
            3,
            "offering_life_+%",
        ),
        0b1100,
        NodeKind::Small,
        "Small passives: Offerings have X% increased Maximum Life",
        "Offerings have {n}% increased Maximum Life",
    ),
    extra(
        rule_with_pool(
            "JewelRadiusParriedDebuffDuration",
            Side::Suffix,
            "ParriedDebuff",
            "ParriedDebuffDuration",
            6,
            9,
            "parry_skill_effect_duration_+%",
        ),
        0b1010,
        NodeKind::Notable,
        "Notables: X% increased Parried Debuff Duration",
        "{n}% increased Parried Debuff Duration",
    ),
    extra(
        rule_with_pool(
            "JewelRadiusParryDamage",
            Side::Prefix,
            "AllDamage",
            "ParryDamage",
            2,
            3,
            "parry_damage_+%",
        ),
        0b1010,
        NodeKind::Small,
        "Small passives: X% increased Parry Damage",
        "{n}% increased Parry Damage",
    ),
    extra(
        rule_with_pool(
            "JewelRadiusPiercingProjectiles",
            Side::Suffix,
            "ChanceToPierce",
            "ChanceToPierce",
            6,
            9,
            "base_chance_to_pierce_%",
        ),
        0b1010,
        NodeKind::Notable,
        "Notables: +X% Surpassing chance to Pierce a target",
        "+{n}% Surpassing chance to Pierce a target",
    ),
    extra(
        rule_with_pool(
            "JewelRadiusProjectileDamage",
            Side::Prefix,
            "ProjectileDamage",
            "ProjectileDamage",
            1,
            2,
            "projectile_damage_+%",
        ),
        0b1010,
        NodeKind::Small,
        "Small passives: X% increased Projectile Damage",
        "{n}% increased Projectile Damage",
    ),
    extra(
        rule_with_pool(
            "JewelRadiusProjectileDamageIfMeleeHitRecently",
            Side::Prefix,
            "ProjectileDamageIfMeleeHitRecently",
            "ProjectileDamageIfMeleeHitRecently",
            2,
            3,
            "projectile_damage_+%_if_youve_dealt_melee_hit_recently",
        ),
        0b1010,
        NodeKind::Small,
        "Small passives: X% increased Projectile Damage if you've dealt a Melee Hit in the past eight seconds",
        "{n}% increased Projectile Damage if you've dealt a Melee Hit in the past eight seconds",
    ),
    extra(
        rule_with_pool(
            "JewelRadiusProjectileSpeed",
            Side::Prefix,
            "ProjectileSpeed",
            "ProjectileSpeed",
            2,
            3,
            "base_projectile_speed_+%",
        ),
        0b1010,
        NodeKind::Notable,
        "Notables: X% increased Projectile Speed",
        "{n}% increased Projectile Speed",
    ),
    extra(
        rule_with_pool(
            "JewelRadiusQuarterstaffDamage",
            Side::Prefix,
            "SpecificWeaponDamage",
            "IncreasedStaffDamageForJewel",
            1,
            2,
            "quarterstaff_damage_+%",
        ),
        0b1010,
        NodeKind::Small,
        "Small passives: X% increased Damage with Quarterstaves",
        "{n}% increased Damage with Quarterstaves",
    ),
    extra(
        rule_with_pool(
            "JewelRadiusQuarterstaffFreezeBuildup",
            Side::Suffix,
            "QuarterstaffFreezeBuildup",
            "QuarterstaffFreezeBuildup",
            6,
            9,
            "quarterstaff_hit_damage_freeze_multiplier_+%",
        ),
        0b1110,
        NodeKind::Notable,
        "Notables: X% increased Freeze Buildup with Quarterstaves",
        "{n}% increased Freeze Buildup with Quarterstaves",
    ),
    extra(
        rule_with_pool(
            "JewelRadiusQuiverEffect",
            Side::Prefix,
            "EquipmentModifierEffect",
            "QuiverModifierEffect",
            2,
            3,
            "quiver_mod_effect_+%",
        ),
        0b1010,
        NodeKind::Notable,
        "Notables: X% increased bonuses gained from Equipped Quiver",
        "{n}% increased bonuses gained from Equipped Quiver",
    ),
    extra(
        rule_with_pool(
            "JewelRadiusRageonHit",
            Side::Suffix,
            "RageOnHit",
            "RageOnHit",
            1,
            1,
            "gain_x_rage_on_melee_hit",
        ),
        0b1001,
        NodeKind::Notable,
        "Notables: Gain X Rage on Melee Hit",
        "Gain {n} Rage on Melee Hit",
    ),
    extra(
        rule_with_pool(
            "JewelRadiusRagewhenHit",
            Side::Suffix,
            "GainRage",
            "GainRageWhenHit",
            1,
            2,
            "gain_x_rage_when_hit",
        ),
        0b1001,
        NodeKind::Notable,
        "Notables: Gain X Rage when Hit by an Enemy",
        "Gain {n} Rage when Hit by an Enemy",
    ),
    extra(
        rule_with_pool(
            "JewelRadiusSanddiskArea",
            Side::Suffix,
            "SanddiskArea",
            "SanddiskArea",
            3,
            4,
            "sand_disk_area_of_effect_+%",
        ),
        0b1011,
        NodeKind::Notable,
        "Notables: Sand Disks have X% increased Area of Effect",
        "Sand Disks have {n}% increased Area of Effect",
    ),
    extra(
        rule_with_pool(
            "JewelRadiusSanddiskTravelDistance",
            Side::Suffix,
            "SanddiskTravelDistance",
            "SanddiskTravelDistance",
            3,
            4,
            "sand_disk_movement_speed_+%",
        ),
        0b1011,
        NodeKind::Notable,
        "Notables: X% increased Sand Disk Travel Distance",
        "{n}% increased Sand Disk Travel Distance",
    ),
    extra(
        rule_with_pool(
            "JewelRadiusShadeDuration",
            Side::Suffix,
            "ShadeDuration",
            "ShadeDuration",
            2,
            3,
            "shade_duration_+%",
        ),
        0b1110,
        NodeKind::Small,
        "Small passives: X% increased Shade duration",
        "{n}% increased Shade duration",
    ),
    extra(
        rule_with_pool(
            "JewelRadiusShadeLife",
            Side::Suffix,
            "ShadeLife",
            "ShadeLife",
            2,
            3,
            "shade_maximum_life_+%",
        ),
        0b1110,
        NodeKind::Small,
        "Small passives: Shades have X% increased maximum Life",
        "Shades have {n}% increased maximum Life",
    ),
    extra(
        rule_with_pool(
            "JewelRadiusShapeshiftDamage",
            Side::Prefix,
            "DamageForm",
            "ShapeshiftDamageForJewel",
            1,
            2,
            "damage_+%_while_shapeshifted",
        ),
        0b1101,
        NodeKind::Small,
        "Small passives: X% increased Damage while Shapeshifted",
        "{n}% increased Damage while Shapeshifted",
    ),
    extra(
        rule_with_pool(
            "JewelRadiusShieldDefences",
            Side::Prefix,
            "ShieldArmourIncrease",
            "ShieldArmourIncrease",
            9,
            14,
            "shield_armour_evasion_energy_shield_+%",
        ),
        0b1001,
        NodeKind::Notable,
        "Notables: X% increased Armour, Evasion and Energy Shield from Equipped Shield",
        "{n}% increased Armour, Evasion and Energy Shield from Equipped Shield",
    ),
    extra(
        rule_with_pool(
            "JewelRadiusSlowEffectOnSelf",
            Side::Suffix,
            "SlowPotency",
            "SlowPotency",
            -5,
            -2,
            "base_slow_potency_+%",
        ),
        0b1010,
        NodeKind::Notable,
        "Notables: X% reduced Slowing Potency of Debuffs on You (signed roll)",
        "{n}% reduced Slowing Potency of Debuffs on You",
    ),
    extra(
        rule_with_pool(
            "JewelRadiusSpearDamage",
            Side::Prefix,
            "SpearDamage",
            "SpearDamage",
            1,
            2,
            "spear_damage_+%",
        ),
        0b1010,
        NodeKind::Small,
        "Small passives: X% increased Damage with Spears",
        "{n}% increased Damage with Spears",
    ),
    extra(
        rule_with_pool(
            "JewelRadiusStunThresholdDuringParry",
            Side::Suffix,
            "StunThresholdDuringParry",
            "StunThresholdDuringParry",
            8,
            12,
            "parry_stun_threshold_+%_during_parry",
        ),
        0b1010,
        NodeKind::Notable,
        "Notables: X% increased Stun Threshold while Parrying",
        "{n}% increased Stun Threshold while Parrying",
    ),
    extra(
        rule_with_pool(
            "JewelRadiusStunThresholdIfNotStunnedRecently",
            Side::Suffix,
            "IncreasedStunThresholdIfNoRecentStun",
            "IncreasedStunThresholdIfNoRecentStun",
            2,
            3,
            "stun_threshold_+%_when_not_stunned_recently",
        ),
        0b1010,
        NodeKind::Small,
        "Small passives: X% increased Stun Threshold if you haven't been Stunned Recently",
        "{n}% increased Stun Threshold if you haven't been Stunned Recently",
    ),
    extra(
        rule_with_pool(
            "JewelRadiusStunThresholdfromEnergyShield",
            Side::Suffix,
            "StunThresholdfromEnergyShield",
            "StunThresholdfromEnergyShield",
            1,
            2,
            "add_%_maximum_energy_shield_to_stun_threshold",
        ),
        0b1100,
        NodeKind::Small,
        "Small passives: Add X% of maximum Energy Shield to your Stun Threshold",
        "Add {n}% of maximum Energy Shield to your Stun Threshold",
    ),
    extra(
        rule_with_pool(
            "JewelRadiusSurpassingFissure",
            Side::Suffix,
            "SurpassingChanceFissure",
            "SurpassingChanceFissure",
            3,
            4,
            "surpassing_chance_%_to_create_an_additional_fissure",
        ),
        0b1001,
        NodeKind::Notable,
        "Notables: X% Surpassing Chance to create an additional Fissure",
        "{n}% Surpassing Chance to create an additional Fissure",
    ),
    extra(
        rule_with_pool(
            "JewelRadiusSwordDamage",
            Side::Prefix,
            "SpecificWeaponDamage",
            "IncreasedSwordDamageForJewel",
            1,
            2,
            "sword_damage_+%",
        ),
        0b1001,
        NodeKind::Small,
        "Small passives: X% increased Damage with Swords",
        "{n}% increased Damage with Swords",
    ),
    extra(
        rule_with_pool(
            "JewelRadiusThorns",
            Side::Prefix,
            "Thorns",
            "ThornsDamageIncrease",
            2,
            3,
            "thorns_damage_+%",
        ),
        0b1001,
        NodeKind::Small,
        "Small passives: X% increased Thorns damage",
        "{n}% increased Thorns damage",
    ),
    extra(
        rule_with_pool(
            "JewelRadiusTotemDamage",
            Side::Prefix,
            "TotemDamage",
            "TotemDamageForJewel",
            2,
            3,
            "totem_damage_+%",
        ),
        0b1001,
        NodeKind::Small,
        "Small passives: X% increased Totem Damage",
        "{n}% increased Totem Damage",
    ),
    extra(
        rule_with_pool(
            "JewelRadiusTotemLife",
            Side::Prefix,
            "IncreasedTotemLife",
            "IncreasedTotemLife",
            2,
            3,
            "totem_life_+%",
        ),
        0b1001,
        NodeKind::Small,
        "Small passives: X% increased Totem Life",
        "{n}% increased Totem Life",
    ),
    extra(
        rule_with_pool(
            "JewelRadiusTotemPlacementSpeed",
            Side::Suffix,
            "SummonTotemCastSpeed",
            "SummonTotemCastSpeed",
            2,
            3,
            "summon_totem_cast_speed_+%",
        ),
        0b1001,
        NodeKind::Small,
        "Small passives: X% increased Totem Placement speed",
        "{n}% increased Totem Placement speed",
    ),
    extra(
        rule_with_pool(
            "JewelRadiusTrapCooldownRecovery",
            Side::Suffix,
            "TrapCooldownRecovery",
            "TrapCooldownRecovery",
            3,
            4,
            "placing_traps_cooldown_recovery_+%",
        ),
        0b1110,
        NodeKind::Notable,
        "Notables: X% increased Cooldown Recovery Rate for throwing Traps",
        "{n}% increased Cooldown Recovery Rate for throwing Traps",
    ),
    extra(
        rule_with_pool(
            "JewelRadiusTrapDamage",
            Side::Prefix,
            "TrapDamage",
            "TrapDamage",
            1,
            2,
            "trap_damage_+%",
        ),
        0b1100,
        NodeKind::Small,
        "Small passives: X% increased Trap Damage",
        "{n}% increased Trap Damage",
    ),
    extra(
        rule_with_pool(
            "JewelRadiusTriggeredSpellDamage",
            Side::Prefix,
            "DamageWithTriggeredSpells",
            "DamageWithTriggeredSpells",
            2,
            3,
            "triggered_spell_spell_damage_+%",
        ),
        0b1100,
        NodeKind::Small,
        "Small passives: Triggered Spells deal X% increased Spell Damage",
        "Triggered Spells deal {n}% increased Spell Damage",
    ),
    extra(
        rule_with_pool(
            "JewelRadiusWarcryCooldown",
            Side::Suffix,
            "WarcryCooldownSpeed",
            "WarcryCooldownSpeed",
            4,
            6,
            "warcry_cooldown_speed_+%",
        ),
        0b1001,
        NodeKind::Notable,
        "Notables: X% increased Warcry Cooldown Recovery Rate",
        "{n}% increased Warcry Cooldown Recovery Rate",
    ),
    extra(
        rule_with_pool(
            "JewelRadiusWarcryDamage",
            Side::Prefix,
            "WarcryDamage",
            "WarcryDamage",
            2,
            3,
            "warcry_damage_+%",
        ),
        0b1001,
        NodeKind::Small,
        "Small passives: X% increased Damage with Warcries",
        "{n}% increased Damage with Warcries",
    ),
    extra(
        rule_with_pool(
            "JewelRadiusWarcrySpeed",
            Side::Suffix,
            "WarcrySpeed",
            "WarcrySpeed",
            2,
            3,
            "warcry_speed_+%",
        ),
        0b1001,
        NodeKind::Small,
        "Small passives: X% increased Warcry Speed",
        "{n}% increased Warcry Speed",
    ),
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
        "Time-Lost Ruby" => (&[0, 5, 6, 7, 8], 1),
        "Time-Lost Emerald" => (&[1, 5, 6, 7, 8], 2),
        "Time-Lost Sapphire" => (&[2, 3, 4, 5, 6, 7, 8], 4),
        "Time-Lost Diamond" => (&[0, 1, 2, 3, 4, 5, 6, 7, 8], 8),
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
        "JewelRadiusLargeSize" => "Upgrades radius to Large · 25% reduced Small Passive effect",
        "JewelRadiusSmallNodeEffect" => "Increased effect of Small Passives in radius",
        "JewelRadiusNotableEffectNew" => "Increased effect of Notable Passives in radius",
        _ => return EXTRA.iter().find(|r| r.affix.id == id).map(|r| r.title),
    })
}

pub(super) fn roll_is_percent(id: &str) -> Option<bool> {
    if matches!(id, "JewelRadiusMediumSize" | "JewelRadiusLargeSize") {
        return Some(false);
    }
    if AFFIXES.iter().any(|a| a.id == id) {
        return Some(true);
    }
    EXTRA
        .iter()
        .find(|r| r.affix.id == id)
        .map(|r| r.template.contains("{n}%"))
}
pub(super) fn size(jewel: &Jewel) -> Size {
    if jewel.mods().iter().any(|r| r.id == "JewelRadiusLargeSize") {
        Size::Large
    } else if jewel.mods().iter().any(|r| r.id == "JewelRadiusMediumSize") {
        Size::Medium
    } else {
        Size::Small
    }
}

/// Effect increased/reduced modifiers share the same additive bucket.
pub(super) fn factor(jewel: &Jewel, kind: NodeKind) -> u16 {
    let mut percent = 100i16;
    for roll in jewel.mods() {
        percent += match (roll.id.as_str(), kind) {
            ("JewelRadiusLargeSize", NodeKind::Small) => -25,
            ("JewelRadiusSmallNodeEffect", NodeKind::Small)
            | ("JewelRadiusNotableEffectNew", NodeKind::Notable) => roll.roll,
            _ => 0,
        };
    }
    percent as u16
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
                .map(|r| r.template.replace("{n}", &n.unsigned_abs().to_string()));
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
        let has_stat = |id: &str, min: i16, max: i16| {
            stats.iter().any(|v| {
                v["id"] == id
                    && v["min"].as_i64() == Some(i64::from(min))
                    && v["max"].as_i64() == Some(i64::from(max))
            })
        };
        let good = has_stat(rule.stat_id, rule.min, rule.max)
            && if rule.id == "JewelRadiusMediumSize" {
                stats.len() == 2 && has_stat("local_jewel_display_radius_change", 1, 1)
            } else if rule.id == "JewelRadiusLargeSize" {
                stats.len() == 3
                    && has_stat("local_jewel_display_radius_change", 2, 2)
                    && has_stat("local_jewel_small_passive_in_radius_effect_+%", -25, -25)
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
                if !matches!(
                    a.id,
                    "JewelRadiusMediumSize"
                        | "JewelRadiusLargeSize"
                        | "JewelRadiusSmallNodeEffect"
                        | "JewelRadiusNotableEffectNew"
                ) {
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
