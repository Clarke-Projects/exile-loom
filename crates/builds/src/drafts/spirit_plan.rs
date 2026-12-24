//! An explicit user-recorded Spirit roster, scoped to one weapon set.
//! Missing does not mean inactive. Zero is recorded inactive.
use super::{BIND_SPECTRE, Catalog, Workspace, skill_slots::SlotState};
use serde_json::{Value, json};
use std::collections::BTreeMap;

pub const MAX_RECORDED_COPIES: u16 = 99;
pub(super) type Plan = BTreeMap<(u8, String), u16>;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Mode {
    Single,
    PerEntity,
    Ambiguous,
}

/// A verified both-set constraint is separate from cost/actor mode.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Scope {
    PerSet,
    BothSets,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Rule {
    pub mode: Mode,
    pub scope: Scope,
}

/// The exact source describes one capacity unit per activated companion or
/// pack. This does not assert how many members of a pack survive or attack.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct CompanionCapacity {
    pub minion_type: String,
    pub pack: bool,
}
impl Catalog<'_> {
    pub fn companion_capacity(&self, id: &str) -> Result<Option<CompanionCapacity>, &'static str> {
        let Some(detail) = self.skill_detail(id) else {
            return Ok(None);
        };
        let Some(rule) = detail.get("sourceCompanionCapacity") else {
            return Ok(None);
        };
        let action = &rule["action"];
        if rule["schema"] != 1
            || rule["status"] != "verified"
            || rule["default_capacity"] != 1
            || action["capacity_units"] != 1
            || !detail["effects"].as_array().is_some_and(|rows| {
                rows.iter()
                    .filter(|e| {
                        e["id"] == action["action"]
                            && e["types"]
                                .as_array()
                                .is_some_and(|t| t.iter().any(|tag| tag == "CreatesCompanion"))
                    })
                    .count()
                    == 1
            })
        {
            return Err("Companion capacity rule is not verified for the selected source.");
        }
        let minion_type = action["minion_type"]
            .as_str()
            .filter(|s| !s.is_empty())
            .ok_or("Companion type is unverified.")?;
        let pack = action["pack"]
            .as_bool()
            .ok_or("Companion pack identity is unverified.")?;
        Ok(Some(CompanionCapacity {
            minion_type: minion_type.into(),
            pack,
        }))
    }
    fn companion_exemption(&self, id: &str) -> bool {
        let Some((item, _, kind)) = self.gear_info(id) else {
            return false;
        };
        if kind != loadout::ItemKind::Unique {
            return false;
        }
        let Ok(d) = serde_json::from_str::<Value>(&item.detail) else {
            return false;
        };
        let rule = &d["sourceCompanionCapacityExemption"];
        rule["schema"] == 1
            && rule["rule"] == "different_types"
            && rule["mod_id"] == "UniqueUnlimitedCompanionsOfDifferentTypes1"
    }
    pub fn reservation_mode(&self, id: &str) -> Option<Mode> {
        self.reservation_rule(id).map(|rule| rule.mode)
    }

    pub fn reservation_rule(&self, id: &str) -> Option<Rule> {
        if id == BIND_SPECTRE {
            return Some(Rule {
                mode: Mode::PerEntity,
                scope: Scope::PerSet,
            });
        }
        let detail = self.skill_detail(id)?;
        let mut effects = detail["effects"]
            .as_array()?
            .iter()
            .filter(|effect| calc::skill_resources::reserves_spirit(effect));
        let first = effects.next()?;
        if effects.next().is_some() {
            return Some(Rule {
                mode: Mode::Ambiguous,
                scope: Scope::PerSet,
            });
        }
        let tagged = |tag: &str| {
            first["types"]
                .as_array()
                .is_some_and(|tags| tags.iter().any(|entry| entry == tag))
        };
        let both_tooltip = first["always"].as_array().is_some_and(|lines| {
            lines
                .iter()
                .any(|line| line == "Must be active in both Weapon Sets")
        });
        Some(Rule {
            mode: if tagged("MultipleReservation") {
                Mode::PerEntity
            } else {
                Mode::Single
            },
            scope: if tagged("ReserveInAllSets") && both_tooltip {
                Scope::BothSets
            } else {
                Scope::PerSet
            },
        })
    }
}

impl Workspace {
    pub fn bound_spectre_reservation(&self) -> Option<(String, u16)> {
        let id = self.bound_spectre()?;
        let row = catalog::spectres::load().ok()?.lookup(id)?;
        Some((row.name.clone(), row.spirit))
    }
    pub fn reservation_count(&self, set: u8, id: &str) -> Option<u16> {
        self.spirit_plan.get(&(set, id.into())).copied()
    }

    /// Legacy saves are readable without being rewritten. A one-sided or
    /// conflicting both-set record is not a verified active or inactive state.
    pub fn checked_reservation_count(
        &self,
        set: u8,
        id: &str,
        scope: Scope,
    ) -> Result<Option<u16>, &'static str> {
        if scope == Scope::PerSet {
            return Ok(self.reservation_count(set, id));
        }
        let first = self.reservation_count(1, id);
        let second = self.reservation_count(2, id);
        if first != second {
            return Err(
                "Both weapon sets must match. Review and save the shared Spirit activation.",
            );
        }
        Ok(first)
    }

    /// Only explicitly recorded active ordinary reserving groups contribute.
    /// Class and item grants with unknown activation are reported separately
    /// by the shared Spirit budget, never silently counted as summoned.
    pub fn companion_roster_conflict(
        &self,
        set: u8,
        catalog: &Catalog<'_>,
    ) -> Option<&'static str> {
        if !matches!(set, 1 | 2) {
            return Some("Invalid companion weapon set.");
        }
        let slots = self.skill_slots(catalog);
        let mut active = std::collections::BTreeSet::new();
        let mut units = 0usize;
        for (i, g) in self.loadout.groups().iter().enumerate() {
            if slots.rows.get(i) != Some(&SlotState::Equipped) {
                continue;
            }
            let Some(rule) = catalog.reservation_rule(g.gem()) else {
                continue;
            };
            let count = match self.checked_reservation_count(set, g.gem(), rule.scope) {
                Ok(Some(n)) if n > 0 => n,
                _ => continue,
            };
            let cap = match catalog.companion_capacity(g.gem()) {
                Ok(Some(cap)) => cap,
                Ok(None) => continue,
                Err(reason) => return Some(reason),
            };
            if count != 1 {
                return Some("A Companion or Pack uses one activation, not a minion member count.");
            }
            units += 1;
            active.insert(cap.minion_type);
        }
        if units <= 1 {
            return None;
        }
        let exemption = loadout::Slot::ALL.into_iter().any(|slot| {
            let d = if set == 2 && matches!(slot, loadout::Slot::MainHand | loadout::Slot::OffHand)
            {
                self.swap_gear.as_ref()
            } else {
                Some(&self.loadout)
            };
            d.and_then(|d| d.equipped(slot))
                .is_some_and(|id| catalog.companion_exemption(id))
        });
        if !exemption {
            Some(
                "Companion capacity exceeded: only one active Companion or Pack is verified without the different-types exemption.",
            )
        } else if active.len() != units {
            Some(
                "Companion capacity exceeded: the exemption does not permit multiple active Companions of the same verified type.",
            )
        } else {
            None
        }
    }

    pub fn record_reservation(
        &mut self,
        set: u8,
        id: &str,
        count: Option<u16>,
        catalog: &Catalog<'_>,
    ) -> crate::Result<()> {
        if !matches!(set, 1 | 2) {
            return Err("Select Weapon Set I or II.".into());
        }
        let rule = catalog.reservation_rule(id);
        let sets: &[u8] = if rule.is_some_and(|r| r.scope == Scope::BothSets) {
            &[1, 2]
        } else {
            std::slice::from_ref(&set)
        };
        let Some(count) = count else {
            for &set in sets {
                self.spirit_plan.remove(&(set, id.to_owned()));
            }
            return Ok(());
        };
        let index = self.loadout.groups().iter().position(|g| g.gem() == id);
        if !index.is_some_and(|i| self.skill_slots(catalog).rows[i] == SlotState::Equipped) {
            return Err("Equip the exact gem before recording its reservation.".into());
        }
        validate_count(rule.map(|rule| rule.mode), count)?;
        if id == BIND_SPECTRE && count > 0 && self.bound_spectre().is_none() {
            return Err("Bind a Spectre before recording active copies.".into());
        }
        let mut next = self.clone();
        let cap = catalog.companion_capacity(id);
        if count > 0
            && let Err(reason) = &cap
        {
            return Err((*reason).into());
        }
        // Both-set activation is applied to the candidate before checking
        // either set, so neither sees a partially recorded activation.
        for &set in sets {
            next.spirit_plan.insert((set, id.to_owned()), count);
        }
        for &set in sets {
            if count > 0
                && cap.as_ref().is_ok_and(Option::is_some)
                && self.reservation_count(set, id) != Some(count)
                && let Some(reason) = next.companion_roster_conflict(set, catalog)
            {
                return Err(reason.into());
            }
        }
        self.spirit_plan = next.spirit_plan;
        Ok(())
    }

    pub(super) fn clear_orphan_reservations(&mut self) {
        self.spirit_plan
            .retain(|(_, id), _| self.loadout.groups().iter().any(|g| g.gem() == id));
    }
}

fn validate_count(mode: Option<Mode>, count: u16) -> crate::Result<()> {
    let allowed = match mode {
        Some(Mode::Single) => count <= 1,
        Some(Mode::PerEntity) => count <= MAX_RECORDED_COPIES,
        Some(Mode::Ambiguous) => count == 0,
        None => false,
    };
    if !allowed {
        return Err("This Spirit reservation count is not supported for the exact gem.".into());
    }
    Ok(())
}

pub(super) fn encode(plan: &Plan) -> Value {
    Value::Array(
        plan.iter()
            .map(|((set, gem), count)| json!({"set":set,"gem":gem,"count":count}))
            .collect(),
    )
}

pub(super) fn decode(value: &Value, w: &Workspace, catalog: &Catalog<'_>) -> crate::Result<Plan> {
    let mut plan = Plan::new();
    let rows = value
        .as_array()
        .filter(|r| (1..=24).contains(&r.len()))
        .ok_or("Malformed saved Spirit plan.")?;
    for row in rows {
        if !row.as_object().is_some_and(|r| r.len() == 3) {
            return Err("Malformed saved Spirit row.".into());
        }
        let set = row["set"]
            .as_u64()
            .filter(|s| matches!(s, 1 | 2))
            .ok_or("Invalid reservation weapon set.")? as u8;
        let id = row["gem"]
            .as_str()
            .filter(|id| w.loadout.groups().iter().any(|g| g.gem() == *id))
            .ok_or("Reservation gem is absent from the saved plan.")?;
        let count = row["count"]
            .as_u64()
            .and_then(|n| u16::try_from(n).ok())
            .ok_or("Invalid saved active copy count.")?;
        if id == super::hound_grant::HOUND_GEM {
            // Route validity is checked at edit and scoring time. Keep a
            // dormant saved roster (e.g. after refund) without rewriting it.
            if count > 3 {
                return Err("Invalid saved Hound count.".into());
            }
        } else {
            validate_count(catalog.reservation_mode(id), count)?;
        }
        if id == BIND_SPECTRE && count > 0 && w.bound_spectre().is_none() {
            return Err("A saved active Spectre roster has no bound monster.".into());
        }
        if plan.insert((set, id.into()), count).is_some() {
            return Err("Duplicate saved Spirit row.".into());
        }
    }
    Ok(plan)
}
