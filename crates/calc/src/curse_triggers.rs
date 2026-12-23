//! Shared curse-removal and Cursed Ground source-rate rules. Source-rate
//! estimates are not observed explosion hits or a combined combat DPS value.
//! PoB2 PR #2923, CalcTriggers.lua doomBlastRate/frogRate; diff SHA-256:
//! 49516a232a16cde95e15af8b4e61b503d90a7e082e9af3a19752cf36f35c7758.
use serde::Serialize;

pub const SOURCE: &str = "PoB2 PR #2923, curse removal and Cursed Ground source rates";

pub const IMMINENT_DOOM: &str = "Metadata/Items/Gems/SupportGemImpendingDoomTwo";
pub const DOEDRES_UNDOING: &str = "Metadata/Items/Gem/SupportGemDoedresUndoing";
const CURSED_GROUND: &str = "Metadata/Items/Gem/SupportGemCursedGround";

/// Exact source evidence for one validated ordinary attached support. A
/// child rank or scaled hit is deliberately absent: the upstream support
/// grant inherits the parent effect level *minus corruption* and then applies
/// its own modifiers (v0.27.0 CalcActiveSkill.lua lines 464–485, 831–860).
/// The current recorded base rank does not distinguish corruption, and must
/// not be silently reused as the final rank of a granted spell.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct LinkedCurseEvidence {
    pub parent_action: String,
    pub parent_rank: u64,
    pub base_cast_ms: f64,
    pub base_duration_seconds: f64,
    pub base_application_delay_seconds: f64,
    pub curse_zone: bool,
    pub effects: Vec<LinkedEffect>,
}
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(tag = "mechanic", rename_all = "snake_case")]
pub enum LinkedEffect {
    CurseRemoval {
        support_id: &'static str,
        child_action_id: &'static str,
        less_curse_duration_pct: u32,
        max_trigger_delay_ms: u32,
    },
    GroundSpawn {
        support_id: &'static str,
        child_action_id: &'static str,
        base_ground_area_limit: u32,
        displayed_toads_per_area_limit: u32,
        spawn_interval_ms: u32,
    },
}

fn exact_seconds(line: &str, prefix: &str, suffix: &str) -> Option<f64> {
    line.strip_prefix(prefix)?
        .strip_suffix(suffix)?
        .parse::<f64>()
        .ok()
        .filter(|x| positive(*x))
}
fn one_number<'a>(lines: impl Iterator<Item = &'a str>, prefix: &str, suffix: &str) -> Option<f64> {
    let mut found = lines.filter_map(|line| exact_seconds(line, prefix, suffix));
    let value = found.next()?;
    found.next().is_none().then_some(value)
}

fn exact_support<'a>(
    support: &'a crate::skill_resources::Support<'_>,
    wrapper: &str,
    child: &str,
    required_lines: &[&str],
) -> Option<&'a serde_json::Value> {
    let detail = support.detail.filter(|d| d["state"] == "released")?;
    let effect = crate::skill_resources::support_effect(support)?;
    if effect["id"] != wrapper
        || !effect["supportRules"]["allowed_types"]
            .as_array()?
            .iter()
            .any(|t| t == "AppliesCurse")
    {
        return None;
    }
    let always = effect["always"].as_array()?;
    if !required_lines
        .iter()
        .all(|text| always.iter().any(|line| line == *text))
    {
        return None;
    }
    let mut children = detail["effects"]
        .as_array()?
        .iter()
        .filter(|e| e["id"] == child);
    let action = children.next()?;
    if children.next().is_some()
        || ![
            "Triggered",
            "InbuiltTrigger",
            "SkillGrantedBySupport",
            "Spell",
            "Hit",
            "Chaos",
        ]
        .iter()
        .all(|t| {
            action["types"]
                .as_array()
                .is_some_and(|x| x.iter().any(|a| a == *t))
        })
    {
        return None;
    }
    Some(action)
}

/// Validate the exact support instance and direct curse owner against the
/// supplied group, not another same-named gem or a different socket group.
/// Absent link evidence is unverified and does not create an action.
pub fn linked_curse_evidence(
    input: &crate::skill_system::Input<'_>,
) -> Option<LinkedCurseEvidence> {
    linked_curse_evidence_at_rank(
        input.detail,
        crate::skill_system::rank(input).effective,
        input.links,
    )
}

/// A caller with the already evaluated parent rank must not apply gear or
/// mastery bonuses again. This is the same checked group evidence path.
pub fn linked_curse_evidence_at_rank(
    detail: &serde_json::Value,
    rank: u64,
    links: Option<&[crate::skill_resources::Support<'_>]>,
) -> Option<LinkedCurseEvidence> {
    use crate::catalog_skill;
    let links = links?;
    if !links
        .iter()
        .any(|l| matches!(l.id, IMMINENT_DOOM | DOEDRES_UNDOING))
    {
        return None;
    }
    if detail["state"] != "released" {
        return None;
    }
    let catalog = catalog_skill::evaluate(detail, rank).ok()?;
    let [parent] = catalog.actions.as_slice() else {
        return None;
    };
    if !parent.has_exact_level
        || !parent.is_direct_player_spell()
        || !parent.has_type("AppliesCurse")
        || ["Persistent", "Aura", "UsedByProxy", "Triggered"]
            .iter()
            .any(|t| parent.has_type(t))
    {
        return None;
    }
    let duration = one_number(
        parent
            .components
            .iter()
            .flat_map(|x| x.lines.iter().map(String::as_str)),
        "Curse duration is ",
        " seconds",
    )?;
    let delay = one_number(
        parent.always.iter().map(String::as_str),
        "Curse applies after ",
        " seconds delay",
    )?;
    let mut effects = vec![];
    let mut curse_zone = false;
    let mut seen = std::collections::BTreeSet::new();
    for support in links {
        let effect = crate::skill_resources::support_effect(support)?;
        if !seen.insert(support.id) {
            return None;
        }
        if effect["supportRules"]["added_types"]
            .as_array()
            .is_some_and(|a| {
                a.iter().any(|t| {
                    matches!(
                        t.as_str(),
                        Some(
                            "Persistent"
                                | "Aura"
                                | "UsedByProxy"
                                | "Triggered"
                                | "UsedByTotem"
                                | "TriggeredByTrap"
                        )
                    )
                })
            })
        {
            return None;
        }
        match support.id {
            IMMINENT_DOOM => {
                exact_support(
                    support,
                    "SupportImpendingDoomTwoPlayer",
                    "DoomBlastPlayerTwo",
                    &[
                        "Supported Skills have 60% less Curse Duration",
                        "Trigger Doom Blast when Curses from Supported Skills are removed",
                        "Doom Blast Trigger has up to 0.4 seconds delay",
                    ],
                )?;
                effects.push(LinkedEffect::CurseRemoval {
                    support_id: IMMINENT_DOOM,
                    child_action_id: "DoomBlastPlayerTwo",
                    less_curse_duration_pct: 60,
                    max_trigger_delay_ms: 400,
                });
            }
            DOEDRES_UNDOING => {
                exact_support(
                    support,
                    "SupportDoedresUndoingPlayer",
                    "ChaosFrogExplosionPlayer",
                    &[
                        "Supported Skills create Cursed Ground\nEnemies on the Cursed Ground from a Supported Skill are Cursed while within it",
                        "Each Cursed Ground area from Supported Skills spawns a Witchtoad every 0.25 seconds, up to a Limit of 4",
                        "Limit 2 areas of Cursed Ground",
                    ],
                )?;
                curse_zone = true;
                effects.push(LinkedEffect::GroundSpawn {
                    support_id: DOEDRES_UNDOING,
                    child_action_id: "ChaosFrogExplosionPlayer",
                    base_ground_area_limit: 2,
                    displayed_toads_per_area_limit: 4,
                    spawn_interval_ms: 250,
                });
            }
            CURSED_GROUND => {
                if effect["id"] != "SupportCursedGroundPlayer" || !effect["always"].as_array()?.iter().any(|s|s=="Supported Skills create Cursed Ground\nEnemies on the Cursed Ground from a Supported Skill are Cursed while within it") {return None;}
                curse_zone = true;
            }
            _ => {}
        }
    }
    if effects.is_empty() {
        return None;
    }
    Some(LinkedCurseEvidence {
        parent_action: parent.id.clone(),
        parent_rank: rank,
        base_cast_ms: parent.listed_cast_ms?,
        base_duration_seconds: duration,
        base_application_delay_seconds: delay,
        curse_zone,
        effects,
    })
}

/// The caller must know how the curse was removed. Cursed Ground replacement
/// is distinct: overlapping cascade areas do not remove the curse again.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Removal {
    GroundReplacement,
    Expiration {
        final_duration_seconds: f64,
        overlaps: u32,
    },
    Replacement {
        overlaps: u32,
    },
    Hexblast {
        hexblast_casts_per_second: f64,
        final_curse_delay_seconds: f64,
    },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum RemovalBasis {
    NoCasting,
    GroundReplacement,
    Expiration,
    Replacement,
    ExpirationEquivalentToReplacement,
    Hexblast,
}
#[derive(Debug, Clone, Copy, PartialEq, Serialize)]
pub struct RemovalRate {
    pub rate: f64,
    pub basis: RemovalBasis,
}

fn nonnegative(v: f64) -> bool {
    v.is_finite() && v >= 0.
}
fn positive(v: f64) -> bool {
    v.is_finite() && v > 0.
}

pub fn curse_removals_per_second(
    curse_casts_per_second: f64,
    removal: Removal,
) -> Result<RemovalRate, &'static str> {
    let cast = curse_casts_per_second;
    if !nonnegative(cast) {
        return Err("Supply a finite nonnegative curse cast rate.");
    }
    let (rate, basis) = match removal {
        Removal::GroundReplacement => (cast, RemovalBasis::GroundReplacement),
        Removal::Replacement { overlaps } => {
            (cast * f64::from(overlaps.max(1)), RemovalBasis::Replacement)
        }
        Removal::Expiration {
            final_duration_seconds,
            overlaps,
        } => {
            if !positive(final_duration_seconds) {
                return Err("Supply the confirmed positive final curse duration.");
            }
            let expiration = final_duration_seconds.recip();
            if expiration < cast {
                (expiration, RemovalBasis::Expiration)
            } else {
                (
                    cast * f64::from(overlaps.max(1)),
                    RemovalBasis::ExpirationEquivalentToReplacement,
                )
            }
        }
        Removal::Hexblast {
            hexblast_casts_per_second,
            final_curse_delay_seconds,
        } => {
            if !positive(hexblast_casts_per_second) || !nonnegative(final_curse_delay_seconds) {
                return Err(
                    "Supply a positive Hexblast cast rate and nonnegative final curse delay.",
                );
            }
            if cast == 0. {
                (0., RemovalBasis::NoCasting)
            } else {
                let wait = hexblast_casts_per_second
                    .recip()
                    .max(final_curse_delay_seconds);
                let cycle = cast.recip() + wait;
                if !positive(cycle) {
                    return Err("Invalid combined curse/Hexblast cycle.");
                }
                (cycle.recip(), RemovalBasis::Hexblast)
            }
        }
    };
    if !nonnegative(rate) {
        return Err("Invalid curse removal rate.");
    }
    Ok(RemovalRate {
        rate,
        basis: if cast == 0. {
            RemovalBasis::NoCasting
        } else {
            basis
        },
    })
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct GroundSource {
    pub curse_casts_per_second: f64,
    pub final_duration_seconds: f64,
    pub cascade_areas_per_side: u32,
    pub repeats: u32,
    /// Exact limit before other flat SkillLimit modifiers.
    pub base_ground_area_limit: u32,
    pub added_ground_area_limit: i32,
    /// Zero is an explicitly inactive spawning effect, not missing data.
    pub spawn_interval_ms: u32,
}
#[derive(Debug, Clone, Copy, PartialEq, Serialize)]
pub struct GroundRate {
    pub areas_per_cast: f64,
    pub effective_area_limit: u32,
    pub averaged_active_areas: f64,
    pub spawns_per_second: f64,
    pub inactive: bool,
}
/// Apply the emitter's own ground area limit before dividing by its spawn
/// interval. A spawn is not proof of a witchtoad leap or a hit on any enemy.
pub fn ground_spawns_per_second(i: GroundSource) -> Result<GroundRate, &'static str> {
    if !nonnegative(i.curse_casts_per_second)
        || !nonnegative(i.final_duration_seconds)
        || i.repeats == 0
    {
        return Err("Supply finite nonnegative cast rate/duration and at least one repeat.");
    }
    let effective_area_limit =
        u32::try_from(i64::from(i.base_ground_area_limit) + i64::from(i.added_ground_area_limit))
            .map_err(|_| "Invalid effective Cursed Ground limit.")?;
    let areas_per_cast = (1. + 2. * f64::from(i.cascade_areas_per_side)) * f64::from(i.repeats);
    let uncapped = i.curse_casts_per_second * areas_per_cast * i.final_duration_seconds;
    if !nonnegative(uncapped) {
        return Err("Invalid Cursed Ground area generation.");
    }
    let averaged_active_areas = uncapped.min(f64::from(effective_area_limit));
    let spawns_per_second = if i.spawn_interval_ms == 0 {
        0.
    } else {
        averaged_active_areas / (f64::from(i.spawn_interval_ms) / 1000.)
    };
    if !nonnegative(spawns_per_second) {
        return Err("Invalid Cursed Ground spawn rate.");
    }
    Ok(GroundRate {
        areas_per_cast,
        effective_area_limit,
        averaged_active_areas,
        spawns_per_second,
        inactive: i.spawn_interval_ms == 0,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    fn near(a: f64, b: f64) {
        assert!((a - b).abs() < 1e-10, "{a} != {b}");
    }
    #[test]
    fn curse_expiration_replacement_and_hexblast_match_pinned_cases() {
        for (cast, mode, expected, basis) in [
            (
                2.,
                Removal::Expiration {
                    final_duration_seconds: 1.5,
                    overlaps: 1,
                },
                2. / 3.,
                RemovalBasis::Expiration,
            ),
            (
                0.5,
                Removal::Expiration {
                    final_duration_seconds: 1.5,
                    overlaps: 1,
                },
                0.5,
                RemovalBasis::ExpirationEquivalentToReplacement,
            ),
            (
                0.5,
                Removal::Replacement { overlaps: 3 },
                1.5,
                RemovalBasis::Replacement,
            ),
            (
                2.,
                Removal::Hexblast {
                    hexblast_casts_per_second: 3.,
                    final_curse_delay_seconds: 0.2,
                },
                1.2,
                RemovalBasis::Hexblast,
            ),
            (
                2.,
                Removal::Hexblast {
                    hexblast_casts_per_second: 4.,
                    final_curse_delay_seconds: 0.5,
                },
                1.,
                RemovalBasis::Hexblast,
            ),
            (
                2.,
                Removal::GroundReplacement,
                2.,
                RemovalBasis::GroundReplacement,
            ),
            (
                2.,
                Removal::Expiration {
                    final_duration_seconds: 0.5,
                    overlaps: 3,
                },
                6.,
                RemovalBasis::ExpirationEquivalentToReplacement,
            ),
            (0., Removal::GroundReplacement, 0., RemovalBasis::NoCasting),
        ] {
            let r = curse_removals_per_second(cast, mode).unwrap();
            near(r.rate, expected);
            assert_eq!(r.basis, basis);
        }
        for (cast, mode) in [
            (-1., Removal::GroundReplacement),
            (f64::NAN, Removal::Replacement { overlaps: 1 }),
            (
                1.,
                Removal::Expiration {
                    final_duration_seconds: 0.,
                    overlaps: 1,
                },
            ),
            (
                1.,
                Removal::Hexblast {
                    hexblast_casts_per_second: 0.,
                    final_curse_delay_seconds: 0.,
                },
            ),
            (
                1.,
                Removal::Hexblast {
                    hexblast_casts_per_second: 1.,
                    final_curse_delay_seconds: -1.,
                },
            ),
        ] {
            assert!(curse_removals_per_second(cast, mode).is_err());
        }
    }
    #[test]
    fn ground_own_limit_and_interval_control_spawn_rate_not_player_casts() {
        let base = GroundSource {
            curse_casts_per_second: 2.,
            final_duration_seconds: 2.,
            cascade_areas_per_side: 0,
            repeats: 1,
            base_ground_area_limit: 1,
            added_ground_area_limit: 0,
            spawn_interval_ms: 500,
        };
        near(
            ground_spawns_per_second(base).unwrap().spawns_per_second,
            2.,
        );
        let cascade = GroundSource {
            cascade_areas_per_side: 1,
            ..base
        };
        let r = ground_spawns_per_second(cascade).unwrap();
        near(r.areas_per_cast, 3.);
        near(r.averaged_active_areas, 1.);
        near(r.spawns_per_second, 2.);
        let high = GroundSource {
            base_ground_area_limit: 4,
            added_ground_area_limit: 2,
            ..cascade
        };
        let r = ground_spawns_per_second(high).unwrap();
        near(r.spawns_per_second, 12.);
        assert_eq!(r.effective_area_limit, 6);
        let inactive = ground_spawns_per_second(GroundSource {
            spawn_interval_ms: 0,
            ..cascade
        })
        .unwrap();
        assert!(inactive.inactive);
        near(inactive.spawns_per_second, 0.);
        for bad in [
            GroundSource { repeats: 0, ..base },
            GroundSource {
                added_ground_area_limit: -2,
                ..base
            },
            GroundSource {
                final_duration_seconds: f64::INFINITY,
                ..base
            },
        ] {
            assert!(ground_spawns_per_second(bad).is_err());
        }
    }
}
