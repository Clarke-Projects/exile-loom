//! Typed projection of the bonuses that a minion recipient can interpret.
//! This does not resolve who owns an equipped item's modifiers. In live views
//! all item records are still wearer-owned; only explicit minion grants flow.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Owner {
    Wearer,
    Minion,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Condition {
    Always,
    InWearerPresence,
    WearerHitRecently,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Kind {
    Damage,
    SpellDamage,
    PhysicalDamage,
    AttackSpeed,
    CastSpeed,
    AttackAndCastSpeed,
    CritChance,
    CritBonus,
    MinionGemLevel,
    PhysicalAsCold,
    Added {
        kind: usize,
        upper: bool,
        attacks_only: bool,
    },
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Unavailable {
    ActorResource,
    PlayerGemRank,
    UnverifiedEffect,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Route {
    Apply {
        kind: Kind,
        when: Condition,
    },
    /// No checked benefit for this recipient in the normal wearer projection.
    NoBenefit,
    /// Already recipient-owned but no reviewed projection is available.
    Unavailable(Unavailable),
}

const TYPES: [&str; 5] = ["physical", "cold", "fire", "lightning", "chaos"];

fn added(code: &str) -> Option<Kind> {
    let (attacks_only, code) = if let Some(rest) = code.strip_prefix("attack_") {
        (true, rest)
    } else {
        (false, code)
    };
    let (bound, element) = code.split_once("_added_")?;
    let upper = match bound {
        "minimum" => false,
        "maximum" => true,
        _ => return None,
    };
    let kind = TYPES
        .iter()
        .position(|t| Some(*t) == element.strip_suffix("_damage"))?;
    Some(Kind::Added {
        kind,
        upper,
        attacks_only,
    })
}

/// Route a pinned stat code, never a tooltip string or a synthesized minion
/// prefix. `Owner::Minion` does not itself assign an item's ownership; callers
/// must establish that separately before reporting a recipient number.
pub fn route_minion(owner: Owner, code: &str) -> Route {
    use Condition::*;
    use Kind::*;
    let (kind, when) = match owner {
        Owner::Wearer => match code {
            "minion_damage_+%" => (Damage, Always),
            "minion_damage_+%_if_enemy_hit_recently" => (Damage, WearerHitRecently),
            "minion_attack_speed_+%" => (AttackSpeed, Always),
            "minion_cast_speed_+%" => (CastSpeed, Always),
            "minion_attack_and_cast_speed_+%" => (AttackAndCastSpeed, Always),
            "minion_skill_gem_level_+" => (MinionGemLevel, Always),
            "minion_physical_damage_%_to_gain_as_cold" => (PhysicalAsCold, Always),
            "minion_critical_strike_chance_+%" => (CritChance, Always),
            "minion_critical_strike_multiplier_+" => (CritBonus, Always),
            "allies_in_presence_damage_+%" | "you_and_allies_in_presence_damage_+%" => {
                (Damage, InWearerPresence)
            }
            "allies_in_presence_attack_speed_+%" | "you_and_allies_in_presence_attack_speed_+%" => {
                (AttackSpeed, InWearerPresence)
            }
            "allies_in_presence_cast_speed_+%" | "you_and_allies_in_presence_cast_speed_+%" => {
                (CastSpeed, InWearerPresence)
            }
            "allies_in_presence_critical_strike_chance_+%"
            | "you_and_allies_in_presence_critical_strike_chance_+%" => {
                (CritChance, InWearerPresence)
            }
            "allies_in_presence_critical_strike_multiplier_+"
            | "you_and_allies_in_presence_critical_strike_multiplier_+" => {
                (CritBonus, InWearerPresence)
            }
            _ => {
                if let Some(kind) = code
                    .strip_prefix("player_and_minion_global_")
                    .and_then(added)
                {
                    (kind, Always)
                } else if let Some(kind) = code.strip_prefix("allies_in_presence_").and_then(added)
                {
                    (kind, InWearerPresence)
                } else {
                    return Route::NoBenefit;
                }
            }
        },
        Owner::Minion => (
            match code {
                "damage_+%" => Damage,
                "spell_damage_+%" => SpellDamage,
                "physical_damage_+%" => PhysicalDamage,
                "base_cast_speed_+%" => CastSpeed,
                "attack_and_cast_speed_+%" => AttackAndCastSpeed,
                "critical_strike_chance_+%" => CritChance,
                "base_critical_strike_multiplier_+" => CritBonus,
                "base_maximum_mana" | "base_maximum_life" | "base_spirit_from_equipment" => {
                    return Route::Unavailable(Unavailable::ActorResource);
                }
                "minion_skill_gem_level_+" | "spell_skill_gem_level_+" => {
                    return Route::Unavailable(Unavailable::PlayerGemRank);
                }
                _ => return Route::Unavailable(Unavailable::UnverifiedEffect),
            },
            Always,
        ),
    };
    Route::Apply { kind, when }
}
