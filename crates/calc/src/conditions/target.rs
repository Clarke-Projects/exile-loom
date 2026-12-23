//! Standard enemy effects, conditional on an actual application. These values
//! are modifiers to the enemy, not extra hit damage or assumed uptime.
//! Pinned PoB2 v0.26.0 Misc.lua; CalcSetup.lua; CalcPerform.lua.
use super::{Condition, Effects, Metric, application::Element};
use serde::Serialize;
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct TargetEffect {
    pub condition: Condition,
    pub element: Option<Element>,
    pub stat: &'static str,
    pub amount: f64,
    pub stacking: &'static str,
}
/// Only effects with a verified standard base. More than one source of
/// exposure is not summed: the strongest source per element applies.
pub fn standard(e: &Effects) -> Vec<TargetEffect> {
    let mut out = Vec::new();
    let exists = |c| {
        !e.disabled.contains(&c)
            && (e.applications.iter().any(|a| a.condition == c)
                || e.modifier(c, Metric::Chance).is_some()
                || e.modifier(c, Metric::Magnitude).is_some())
    };
    let mult = |c| {
        e.modifier(c, Metric::Magnitude)
            .map_or(1., |m| m.multiplier())
    };
    let mut add = |c, element, stat, amount: f64, stacking| {
        if amount.is_finite() {
            out.push(TargetEffect {
                condition: c,
                element,
                stat,
                amount,
                stacking,
            });
        }
    };
    for (c, rows) in [
        (
            Condition::Shock,
            &[(
                "increased damage taken (%)",
                20.,
                "standard applied shock; overlap not assumed",
            )][..],
        ),
        (
            Condition::Wither,
            &[(
                "increased damage taken over time per stack (%)",
                5.,
                "up to 10 stacks; not chaos hit damage",
            )][..],
        ),
        (
            Condition::Blind,
            &[
                ("less accuracy (%)", 20., "applied blind"),
                ("less evasion (%)", 20., "applied blind"),
            ][..],
        ),
        (
            Condition::Maim,
            &[
                ("reduced movement speed (%)", 30., "applied maim"),
                ("reduced evasion (%)", 15., "applied maim"),
            ][..],
        ),
        (
            Condition::Hinder,
            &[("reduced movement speed (%)", 30., "standard applied hinder")][..],
        ),
        (
            Condition::Intimidate,
            &[
                ("increased damage taken (%)", 10., "applied intimidate"),
                ("reduced damage dealt (%)", 10., "applied intimidate"),
            ][..],
        ),
        (
            Condition::Unnerve,
            &[("increased spell damage taken (%)", 10., "applied unnerve")][..],
        ),
        (
            Condition::Debilitate,
            &[("less damage dealt (%)", 10., "applied debilitate")][..],
        ),
        (
            Condition::Incision,
            &[(
                "additional bleed chance per stack (pp)",
                10.,
                "up to 10 stacks",
            )][..],
        ),
    ] {
        if exists(c) {
            for &(stat, base, stacking) in rows {
                add(c, None, stat, base * mult(c), stacking);
            }
        }
    }
    if !e.disabled.contains(&Condition::ArmourBreak)
        && !e.disabled.contains(&Condition::Pin)
        && let Some(m) = e.modifier(
            Condition::ArmourBreak,
            Metric::ArmourBreakWhilePinnedBySkill,
        )
    {
        add(
            Condition::ArmourBreak,
            None,
            "flat armour break per hit",
            m.added,
            "requires a Pin inflicted by this supported skill; no uptime or overlap assumed",
        );
    }
    if !e.disabled.contains(&Condition::Exposure) {
        let mut elements = Vec::new();
        for a in &e.applications {
            // Only explicit standard elemental applications, not unknown
            // magnitudes from local weapons or generic presence exposure.
            if a.condition == Condition::Exposure
                && a.duration_seconds == Some(8.)
                && let Some(element @ (Element::Cold | Element::Fire | Element::Lightning)) =
                    a.element
                && !elements.contains(&element)
            {
                elements.push(element);
                let extra = e
                    .modifier(Condition::Exposure, Metric::AdditionalResistanceReduction)
                    .map_or(0., |m| m.added);
                add(
                    Condition::Exposure,
                    Some(element),
                    "resistance reduction (pp)",
                    ((20. + extra) * mult(Condition::Exposure)).floor(),
                    "strongest source per element",
                );
            }
        }
    }
    out
}
#[cfg(test)]
mod tests {
    use super::*;
    use crate::conditions::{ActorEffects, passive, support};
    #[test]
    fn standard_effects_are_target_modifiers_and_exposure_flat_is_distinct() {
        let mut a = ActorEffects::default();
        passive(
            &mut a,
            "exposure",
            "Exposure you inflict lowers Resistances by an additional 5%",
        );
        passive(&mut a, "exposure", "30% increased Exposure Effect");
        support(
            &mut a.player,
            "Cold Exposure",
            "Supported Skills inflict Exposure for 8 seconds on inflicting Freeze",
        );
        passive(&mut a, "wither", "20% increased Withered Magnitude");
        assert!(
            standard(&a.player)
                .iter()
                .any(|r| r.condition == Condition::Exposure && r.amount == 32.)
        );
        assert!(
            standard(&a.player)
                .iter()
                .any(|r| r.condition == Condition::Wither
                    && r.amount == 6.
                    && r.stat.contains("over time"))
        );
    }
}
