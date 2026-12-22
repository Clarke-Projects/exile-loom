//! Pinned socket resource effects; validated by the native catalog adapter.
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
