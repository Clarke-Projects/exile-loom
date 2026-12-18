//! Strict planning-only ownership resolution from authoritative route and
//! item evidence. No live calculator enables the redirect yet.
use crate::{
    equipment_effects::{self, Condition, Owner, Route, Unavailable},
    passive_coverage::{NECROMANTIC_TALISMAN, OmittedLine},
    skill_system::{ActiveWeaponSet, GearScope},
};
use loadout::Slot;
use std::collections::BTreeSet;

#[derive(Clone, Copy)]
pub enum AllocationScope {
    Shared,
    Weapon(ActiveWeaponSet),
}

pub struct ScopedAllocation<'a> {
    pub scope: AllocationScope,
    pub node: &'a OmittedLine,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Evidence<'a> {
    Global {
        code: &'a str,
        value: i32,
    },
    /// Independently checked intrinsic/local header; no global stat is inferred.
    SpiritHeader {
        exact_value: u32,
    },
    LocalCraftingLimit {
        exact_value: i32,
    },
    Instill {
        node_id: &'a str,
    },
    SkillGrant {
        skill_id: &'a str,
    },
    UnknownOrInexact,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Effect<'a> {
    /// Stable source-instance ID, not merely a stat code if repeated on one item.
    pub id: &'a str,
    pub evidence: Evidence<'a>,
}

pub enum Equipment<'a> {
    Unrecorded,
    Empty {
        slot: Slot,
        scope: GearScope,
    },
    Equipped {
        slot: Slot,
        scope: GearScope,
        item_id: &'a str,
        /// Must be set only after checking the whole modifier set and structural
        /// effects. A tooltip, aggregate, or incomplete capture cannot supply it.
        complete: bool,
        effects: &'a [Effect<'a>],
    },
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum EffectBlock {
    InvalidOrRepeatedId,
    NumericBounds,
    ResourceNotProjected,
    RankNotProjected,
    UnverifiedRecipient,
    InstillNotResolved,
    SkillGrantNotResolved,
    UnknownOrInexact,
}

#[derive(Debug, Eq, PartialEq)]
pub enum Block<'a> {
    UnverifiedRule,
    UnknownWeaponScope,
    MultipleActiveRules,
    SlotNotVerified,
    WrongItemScope,
    IncompleteItem(&'a str),
    Effect { id: &'a str, reason: EffectBlock },
}

/// Projection from a successfully validated ownership plan. Scope and
/// routes cannot be relabelled through this read-only value.
#[derive(Clone, Debug)]
pub struct RecipientMods {
    scope: GearScope,
    rows: Vec<(String, i32, Route)>,
}
impl RecipientMods {
    pub fn scope(&self) -> GearScope {
        self.scope
    }

    pub(crate) fn rows(&self) -> &[(String, i32, Route)] {
        &self.rows
    }
}
#[derive(Debug)]
pub struct Plan<'a> {
    scope: GearScope,
    slot: Slot,
    item_id: &'a str,
    retained: Vec<&'a Effect<'a>>,
    transferred: Vec<(&'a Effect<'a>, Route)>,
}

impl<'a> Plan<'a> {
    pub fn location(&self) -> (Slot, GearScope, &'a str) {
        (self.slot, self.scope, self.item_id)
    }

    pub fn retained_wearer_evidence(&self) -> &[&'a Effect<'a>] {
        &self.retained
    }

    pub fn transferred_minion_effects(&self) -> &[(&'a Effect<'a>, Route)] {
        &self.transferred
    }

    pub fn recipient_mods(&self) -> RecipientMods {
        let rows = self
            .transferred
            .iter()
            .filter_map(|(effect, route)| {
                let Evidence::Global { value, .. } = effect.evidence else {
                    return None;
                };
                Some((effect.id.to_owned(), value, *route))
            })
            .collect();
        RecipientMods {
            scope: self.scope,
            rows,
        }
    }
}

#[derive(Debug)]
pub enum Resolution<'a> {
    Unchanged,
    Checked(Plan<'a>),
    /// No partial actor views escape when any input is unavailable.
    Unavailable(Vec<Block<'a>>),
}

fn governs(scope: GearScope, route: AllocationScope) -> Option<bool> {
    match (scope, route) {
        (_, AllocationScope::Shared) => Some(true),
        (GearScope::SetI, AllocationScope::Weapon(set)) => Some(set == ActiveWeaponSet::I),
        (GearScope::SetII, AllocationScope::Weapon(set)) => Some(set == ActiveWeaponSet::II),
        (GearScope::Recorded, AllocationScope::Weapon(_)) => None,
    }
}

fn active_rule(
    scope: GearScope,
    allocations: &[ScopedAllocation<'_>],
) -> Result<Option<(Slot, Owner)>, Block<'static>> {
    let mut rule = None;
    for allocation in allocations
        .iter()
        .filter(|x| x.node.id == NECROMANTIC_TALISMAN)
    {
        if !governs(scope, allocation.scope).ok_or(Block::UnknownWeaponScope)? {
            continue;
        }
        // Only this rule is reviewed; the projection below is item/actor scoped,
        // not tied to this node, class, build or amulet name.
        if !allocation.node.is_necromantic_talisman_ownership() {
            return Err(Block::UnverifiedRule);
        }
        if rule.replace((Slot::Amulet, Owner::Minion)).is_some() {
            return Err(Block::MultipleActiveRules);
        }
    }
    Ok(rule)
}

pub fn resolve<'a>(
    scope: GearScope,
    allocations: &[ScopedAllocation<'_>],
    equipment: Equipment<'a>,
) -> Resolution<'a> {
    let (slot, recipient) = match active_rule(scope, allocations) {
        Ok(Some(rule)) => rule,
        Ok(None) => return Resolution::Unchanged,
        Err(block) => return Resolution::Unavailable(vec![block]),
    };
    let (item_id, complete, effects) = match equipment {
        Equipment::Empty {
            slot: actual,
            scope: proven,
        } if actual == slot && proven == scope => return Resolution::Unchanged,
        Equipment::Equipped {
            slot: actual,
            scope: proven,
            item_id,
            complete,
            effects,
        } if actual == slot && proven == scope => (item_id, complete, effects),
        Equipment::Unrecorded => return Resolution::Unavailable(vec![Block::SlotNotVerified]),
        _ => return Resolution::Unavailable(vec![Block::WrongItemScope]),
    };
    let mut blocks = Vec::new();
    if item_id.is_empty() || !complete {
        blocks.push(Block::IncompleteItem(item_id));
    }
    let mut retained = Vec::new();
    let mut transferred = Vec::new();
    let mut seen = BTreeSet::new();
    for effect in effects {
        let id = effect.id;
        let reason = if id.is_empty() || !seen.insert(id) {
            EffectBlock::InvalidOrRepeatedId
        } else {
            match effect.evidence {
                Evidence::SpiritHeader { .. } | Evidence::LocalCraftingLimit { .. } => {
                    retained.push(effect);
                    continue;
                }
                Evidence::Global { code, value } => {
                    if !(-1000..=10000).contains(&value) {
                        EffectBlock::NumericBounds
                    } else {
                        match equipment_effects::route_minion(recipient, code) {
                            route @ Route::Apply {
                                when: Condition::Always,
                                ..
                            } => {
                                transferred.push((effect, route));
                                continue;
                            }
                            Route::Unavailable(Unavailable::ActorResource) => {
                                EffectBlock::ResourceNotProjected
                            }
                            Route::Unavailable(Unavailable::PlayerGemRank) => {
                                EffectBlock::RankNotProjected
                            }
                            _ => EffectBlock::UnverifiedRecipient,
                        }
                    }
                }
                Evidence::Instill { .. } => EffectBlock::InstillNotResolved,
                Evidence::SkillGrant { .. } => EffectBlock::SkillGrantNotResolved,
                Evidence::UnknownOrInexact => EffectBlock::UnknownOrInexact,
            }
        };
        blocks.push(Block::Effect { id, reason });
    }
    if blocks.is_empty() {
        Resolution::Checked(Plan {
            scope,
            slot,
            item_id,
            retained,
            transferred,
        })
    } else {
        Resolution::Unavailable(blocks)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn node() -> OmittedLine {
        OmittedLine {
            id: NECROMANTIC_TALISMAN.into(),
            name: "Necromantic Talisman".into(),
            text:
                "All bonuses from [Equipped] Amulet apply to your [Minion|Minions] instead of you"
                    .into(),
        }
    }

    fn item<'a>(scope: GearScope, effects: &'a [Effect<'a>], complete: bool) -> Equipment<'a> {
        Equipment::Equipped {
            slot: Slot::Amulet,
            scope,
            item_id: "verified-test-item",
            complete,
            effects,
        }
    }

    #[test]
    fn exact_scope_has_no_alternate_route_or_unrecorded_slot_fallback() {
        let n = node();
        let scoped = [ScopedAllocation {
            scope: AllocationScope::Weapon(ActiveWeaponSet::II),
            node: &n,
        }];
        assert!(matches!(
            resolve(GearScope::SetI, &scoped, Equipment::Unrecorded),
            Resolution::Unchanged
        ));
        assert!(
            matches!(resolve(GearScope::SetII, &scoped, Equipment::Unrecorded),
            Resolution::Unavailable(v) if v == [Block::SlotNotVerified])
        );
        assert!(
            matches!(resolve(GearScope::Recorded, &scoped, Equipment::Unrecorded),
            Resolution::Unavailable(v) if v == [Block::UnknownWeaponScope])
        );
        assert!(
            matches!(resolve(GearScope::SetII, &scoped, item(GearScope::SetI, &[], true)),
            Resolution::Unavailable(v) if v == [Block::WrongItemScope])
        );
        assert!(matches!(
            resolve(
                GearScope::SetII,
                &scoped,
                Equipment::Empty {
                    slot: Slot::Amulet,
                    scope: GearScope::SetII
                }
            ),
            Resolution::Unchanged
        ));
        let bad = OmittedLine {
            text: "Different effect".into(),
            ..node()
        };
        let fake = [ScopedAllocation {
            scope: AllocationScope::Shared,
            node: &bad,
        }];
        assert!(
            matches!(resolve(GearScope::SetII, &fake, Equipment::Unrecorded),
            Resolution::Unavailable(v) if v == [Block::UnverifiedRule])
        );
        let double = [
            ScopedAllocation {
                scope: AllocationScope::Shared,
                node: &n,
            },
            ScopedAllocation {
                scope: AllocationScope::Weapon(ActiveWeaponSet::II),
                node: &n,
            },
        ];
        assert!(
            matches!(resolve(GearScope::SetII, &double, Equipment::Unrecorded),
            Resolution::Unavailable(v) if v == [Block::MultipleActiveRules])
        );
    }

    #[test]
    fn exact_distinct_instances_of_the_same_code_route_once_each() {
        let n = node();
        let active = [ScopedAllocation {
            scope: AllocationScope::Shared,
            node: &n,
        }];
        let effects = [
            Effect {
                id: "local-header",
                evidence: Evidence::SpiritHeader { exact_value: 138 },
            },
            Effect {
                id: "specific-prefix-stat",
                evidence: Evidence::Global {
                    code: "spell_damage_+%",
                    value: 45,
                },
            },
            Effect {
                id: "specific-suffix-stat",
                evidence: Evidence::Global {
                    code: "spell_damage_+%",
                    value: 5,
                },
            },
        ];
        let Resolution::Checked(plan) = resolve(
            GearScope::SetI,
            &active,
            item(GearScope::SetI, &effects, true),
        ) else {
            panic!("all fixture rows are exact")
        };
        assert_eq!(
            plan.location(),
            (Slot::Amulet, GearScope::SetI, "verified-test-item")
        );
        assert_eq!(plan.retained_wearer_evidence(), [&effects[0]]);
        assert_eq!(
            plan.transferred_minion_effects()
                .iter()
                .map(|(effect, _)| *effect)
                .collect::<Vec<_>>(),
            [&effects[1], &effects[2]]
        );
        assert!(
            matches!(resolve(GearScope::SetI, &active, item(GearScope::SetI, &effects, false)),
            Resolution::Unavailable(v) if v == [Block::IncompleteItem("verified-test-item")])
        );
    }

    #[test]
    fn canonical_global_rows_and_structural_effects_block_both_partial_actor_views() {
        let n = node();
        let active = [ScopedAllocation {
            scope: AllocationScope::Shared,
            node: &n,
        }];
        let snapshot = crate::planned();
        let amulet = snapshot["items"]
            .as_array()
            .unwrap()
            .iter()
            .find(|row| row["slot"] == "amulet")
            .unwrap();
        assert!(amulet["properties"]["spirit"].is_null());
        let mut effects = amulet["stats"]
            .as_array()
            .unwrap()
            .iter()
            .map(|row| {
                let code = row[0].as_str().unwrap();
                Effect {
                    id: code,
                    evidence: Evidence::Global {
                        code,
                        value: row[1].as_i64().unwrap() as i32,
                    },
                }
            })
            .collect::<Vec<_>>();
        let Resolution::Unavailable(blocks) = resolve(
            GearScope::Recorded,
            &active,
            item(GearScope::Recorded, &effects, true),
        ) else {
            panic!("resource and rank effects cannot be transferred as a partial report")
        };
        assert_eq!(
            blocks,
            [
                Block::Effect {
                    id: "base_spirit_from_equipment",
                    reason: EffectBlock::ResourceNotProjected
                },
                Block::Effect {
                    id: "spell_skill_gem_level_+",
                    reason: EffectBlock::RankNotProjected
                },
                Block::Effect {
                    id: "base_maximum_mana",
                    reason: EffectBlock::ResourceNotProjected
                },
            ]
        );
        effects.extend([
            Effect {
                id: "fixture-instilled-passive",
                evidence: Evidence::Instill { node_id: "50562" },
            },
            Effect {
                id: "fixture-item-skill",
                evidence: Evidence::SkillGrant {
                    skill_id: "fixture-grant-id",
                },
            },
            Effect {
                id: "unclear-roll",
                evidence: Evidence::UnknownOrInexact,
            },
            Effect {
                id: "base_spirit_from_equipment",
                evidence: Evidence::Global {
                    code: "base_spirit_from_equipment",
                    value: 50,
                },
            },
        ]);
        let Resolution::Unavailable(blocks) = resolve(
            GearScope::Recorded,
            &active,
            item(GearScope::Recorded, &effects, false),
        ) else {
            panic!("unresolved structural effects must not produce either actor's plan")
        };
        assert_eq!(blocks[0], Block::IncompleteItem("verified-test-item"));
        assert_eq!(
            &blocks[4..],
            &[
                Block::Effect {
                    id: "fixture-instilled-passive",
                    reason: EffectBlock::InstillNotResolved
                },
                Block::Effect {
                    id: "fixture-item-skill",
                    reason: EffectBlock::SkillGrantNotResolved
                },
                Block::Effect {
                    id: "unclear-roll",
                    reason: EffectBlock::UnknownOrInexact
                },
                Block::Effect {
                    id: "base_spirit_from_equipment",
                    reason: EffectBlock::InvalidOrRepeatedId
                },
            ]
        );
    }
}
