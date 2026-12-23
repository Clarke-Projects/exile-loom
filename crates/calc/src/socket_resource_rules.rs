//! Pinned ordinary socket resource and skill-rank effects; validated by the native catalog adapter.
pub struct Row {
    pub id: &'static str,
    pub required: Option<u8>,
    pub scope: &'static str,
    pub kind: &'static str,
    pub limited: bool,
    pub key: &'static str,
    pub label: &'static str,
    pub amount: i64,
    pub local: bool,
}

const MANA: &str = "mana_regeneration_rate_+%";
const MINION: &str = "reservation_efficiency_+%_of_minion_skills";

const fn mana(
    id: &'static str,
    required: Option<u8>,
    scope: &'static str,
    label: &'static str,
    amount: i64,
) -> Row {
    Row {
        id,
        required,
        scope,
        kind: "Rune",
        limited: false,
        key: MANA,
        label,
        amount,
        local: false,
    }
}
const fn tagged_weapon_rank(id: &'static str, key: &'static str, label: &'static str) -> Row {
    Row {
        id,
        required: Some(50),
        scope: "Weapon",
        kind: "SoulCore",
        limited: true,
        key,
        label,
        amount: 1,
        local: false,
    }
}
const ARMOUR: &str = "Armour";
const CASTER: &str = "Wand or Staff";
pub const ROWS: &[Row] = &[
    mana(
        "RuneManaRecoveryLesser",
        None,
        ARMOUR,
        "12% increased Mana Regeneration Rate",
        12,
    ),
    mana(
        "RuneManaRecoveryLesser",
        None,
        CASTER,
        "20% increased Mana Regeneration Rate",
        20,
    ),
    mana(
        "RuneManaRecovery",
        Some(15),
        ARMOUR,
        "15% increased Mana Regeneration Rate",
        15,
    ),
    mana(
        "RuneManaRecovery",
        Some(15),
        CASTER,
        "25% increased Mana Regeneration Rate",
        25,
    ),
    mana(
        "RuneManaRecoveryGreater",
        Some(30),
        ARMOUR,
        "18% increased Mana Regeneration Rate",
        18,
    ),
    mana(
        "RuneManaRecoveryGreater",
        Some(30),
        CASTER,
        "30% increased Mana Regeneration Rate",
        30,
    ),
    mana(
        "RuneManaRecoveryPerfect",
        Some(50),
        ARMOUR,
        "21% increased Mana Regeneration Rate",
        21,
    ),
    mana(
        "RuneManaRecoveryPerfect",
        Some(50),
        CASTER,
        "35% increased Mana Regeneration Rate",
        35,
    ),
    // Exact released Jiquani Soul Core entries in the pinned augment catalog.
    tagged_weapon_rank(
        "SoulCoreSpecial16",
        "totem_skill_gem_level_+",
        "+1 to Level of all Totem Skill Gems",
    ),
    tagged_weapon_rank(
        "SoulCoreSpecial17",
        "curse_skill_gem_level_+",
        "+1 to Level of all Curse Skills",
    ),
    tagged_weapon_rank(
        "SoulCoreSpecial18",
        "mark_skill_gem_level_+",
        "+1 to Level of all Mark Skills",
    ),
    tagged_weapon_rank(
        "SoulCoreSpecial19",
        "warcry_skill_gem_level_+",
        "+1 to Level of all Warcry Skill Gems",
    ),
    tagged_weapon_rank(
        "SoulCoreSpecial20",
        "herald_skill_gem_level_+",
        "+1 to Level of all Herald Skill Gems",
    ),
    tagged_weapon_rank(
        "SoulCoreSpecial21",
        "strike_skill_gem_level_+",
        "+1 to Level of all Strike Skill Gems",
    ),
    tagged_weapon_rank(
        "SoulCoreSpecial22",
        "nova_skill_gem_level_+",
        "+1 to Level of all Nova Skill Gems",
    ),
    tagged_weapon_rank(
        "SoulCoreSpecial23",
        "slam_skill_gem_level_+",
        "+1 to Level of all Slam Skill Gems",
    ),
    tagged_weapon_rank(
        "SoulCoreSpecial24",
        "grenade_skill_gem_level_+",
        "+1 to Level of all Grenade Skill Gems",
    ),
    tagged_weapon_rank(
        "SoulCoreSpecial25",
        "hazard_skill_gem_level_+",
        "+1 to Level of all Hazard Skill Gems",
    ),
    tagged_weapon_rank(
        "SoulCoreSpecial26",
        "plant_skill_gem_level_+",
        "+1 to Level of all Plant Skill Gems",
    ),
    tagged_weapon_rank(
        "SoulCoreSpecial27",
        "wind_skill_gem_level_+",
        "+1 to Level of all Wind Skill Gems",
    ),
    tagged_weapon_rank(
        "SoulCoreSpecial28",
        "storm_skill_gem_level_+",
        "+1 to Level of all Storm Skill Gems",
    ),
    Row {
        id: "TalismanSpecial7",
        required: Some(50),
        scope: "Helmets",
        kind: "Idol",
        limited: true,
        key: MINION,
        label: "8% increased Reservation Efficiency of Minion Skills",
        amount: 8,
        local: false,
    },
    Row {
        id: "TalismanRabbit",
        required: None,
        scope: "Sceptres",
        kind: "Idol",
        limited: true,
        key: "local_spirit_+%",
        label: "15% increased Spirit",
        amount: 15,
        local: true,
    },
];
