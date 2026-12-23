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

impl Catalog<'_> {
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
        for &set in sets {
            self.spirit_plan.insert((set, id.to_owned()), count);
        }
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
