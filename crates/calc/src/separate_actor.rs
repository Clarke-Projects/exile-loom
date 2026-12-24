//! Separate equipped-actor weapon-base references. The caller must establish
//! actor ownership and source eligibility. We do not borrow player gear,
//! rolls, passives, attributes, support links, action cadence or target state.
use crate::catalog_skill::{self, Activity};
use serde_json::{Value, json};

/// Exact pre-conversion contribution of an explicitly selected single weapon
/// target to each verified socketed melee attack stat set. This reference is
/// not a full hit: unknown local rolls, inherited actor modifiers, additional
/// elements, critical chance, action timing and condition states are absent.
pub fn weapon_base_reference(detail: &Value, rank: u8, weapon: &Value, has_offhand: bool) -> Value {
    let unavailable = |reason: &str| json!({"status":"unavailable","reason":reason,"parts":[],"action_rate":null,"dps":null});
    if has_offhand {
        return unavailable("A separate dual-wield or shield damage rule is not verified.");
    }
    if weapon["sourceItemSchema"] != 1 || weapon["state"] != "released" {
        return unavailable("No current verified weapon base target.");
    }
    let Some(class) = weapon["sourceClass"].as_str() else {
        return unavailable("Exact weapon class unavailable.");
    };
    let (Some(lo), Some(hi)) = (
        weapon["properties"]["physical_damage_min"].as_u64(),
        weapon["properties"]["physical_damage_max"].as_u64(),
    ) else {
        return unavailable("Weapon base Physical damage unavailable.");
    };
    if lo > hi || !(1..=10_000).contains(&hi) {
        return unavailable("Weapon base range invalid.");
    }
    let Ok(report) = catalog_skill::evaluate(detail, u64::from(rank)) else {
        return unavailable("Exact active gem rank unavailable.");
    };
    let mut parts = Vec::new();
    for a in report.actions {
        if a.activity != Activity::Attack
            || !a.has_exact_level
            || !a.has_type("Hit")
            || !a.has_type("Melee")
            || [
                "Minion",
                "MinionSkill",
                "SkillGrantedBySupport",
                "SummonsTotem",
                "InbuiltTrigger",
                "Triggered",
                "UsedByProxy",
                "UsedByTotem",
            ]
            .iter()
            .any(|tag| a.has_type(tag))
            || !a.weapon_restrictions.iter().any(|kind| kind == class)
        {
            continue;
        }
        for c in a.components {
            let (Some(id), Some(percent)) = (c.source_stat_set_id, c.source_weapon_damage_percent)
            else {
                continue;
            };
            if id.is_empty() || !(1..=100_000).contains(&percent) {
                continue;
            }
            let scale = percent as f64 / 100.;
            parts.push(json!({"action_id":a.id,"stat_set_id":id,"label":c.label,"weapon_damage_percent":percent,
                "physical_weapon_base_contribution":[lo as f64*scale,hi as f64*scale],"pre_conversion":true}));
        }
    }
    if parts.is_empty() {
        return unavailable(
            "No exact eligible single-weapon melee attack coefficient for this rank and base class.",
        );
    }
    json!({"status":"verified_base_reference","weapon_class":class,"weapon_base_physical":[lo,hi],"parts":parts,
        "action_rate":null,"dps":null,"scope":"Bare planned weapon base × exact individual skill stat-set coefficient, before conversion, gear rolls, actor stats, hit conditions, supports or mitigation. Do not sum alternate hits."})
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn separate_actor_base_reference_keeps_components_and_does_not_infer_dps() {
        let d = json!({"effects":[{"id":"a","types":["Attack","Hit","Melee"],"weapons":["One Hand Mace"],"levels":{"20":{"effects":[
            {"set":"Wave","sourceStatSetId":"a","sourceWeaponDamagePercent":653,"lines":[]},
            {"set":"Shockwave","sourceStatSetId":"child","sourceWeaponDamagePercent":265,"lines":[]}]}}}]});
        let w = json!({"sourceItemSchema":1,"state":"released","sourceClass":"One Hand Mace","properties":{"physical_damage_min":6,"physical_damage_max":10}});
        let r = weapon_base_reference(&d, 20, &w, false);
        assert_eq!(r["parts"].as_array().unwrap().len(), 2);
        let range = &r["parts"][0]["physical_weapon_base_contribution"];
        assert!((range[0].as_f64().unwrap() - 39.18).abs() < 1e-8);
        assert!((range[1].as_f64().unwrap() - 65.3).abs() < 1e-8);
        assert!(r["dps"].is_null() && r["action_rate"].is_null());
        assert_eq!(
            weapon_base_reference(&d, 20, &w, true)["status"],
            "unavailable"
        );
        assert_eq!(
            weapon_base_reference(&d, 19, &w, false)["status"],
            "unavailable"
        );
        let mut wrong = w.clone();
        wrong["sourceClass"] = json!("One Hand Sword");
        assert_eq!(
            weapon_base_reference(&d, 20, &wrong, false)["status"],
            "unavailable"
        );
    }
}
