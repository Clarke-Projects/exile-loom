//! Exact gem identity + selected build inputs. No build name, class or saved
//! example is required. Each action/stat set is independently attributable.
use crate::{
    catalog_skill::{self, Activity, DamageType, IntrinsicDamage},
    skill_modifiers::{self, HitModifiers},
    skill_resources::{self, Support},
};
use serde_json::Value;

pub struct Input<'a> {
    pub detail: &'a Value,
    pub base: u64,
    pub equipment: &'a [Value],
    /// None means the editor could not verify the full link group.
    pub links: Option<&'a [Support<'a>]>,
    pub passives: &'a HitModifiers,
}

#[derive(Debug)]
pub struct SkillRank {
    pub effective: u64,
    pub sources: Vec<String>,
}

#[derive(Debug)]
pub struct IntrinsicPart {
    pub action: String,
    pub component: String,
    pub activity: Activity,
    pub amount: IntrinsicDamage,
    pub passive_hit_subtotal: Option<[f64; 2]>,
}

pub struct Report {
    pub rank: SkillRank,
    pub parts: Vec<IntrinsicPart>,
    pub resources: skill_resources::Report,
}

fn stat_applies(key: &str, has: impl Fn(&str) -> bool) -> bool {
    match key {
        "all_skill_gem_level_+" => true,
        "spell_skill_gem_level_+" => has("spell"),
        "physical_spell_skill_gem_level_+" => has("spell") && has("physical"),
        "fire_spell_skill_gem_level_+" => has("spell") && has("fire"),
        "cold_spell_skill_gem_level_+" => has("spell") && has("cold"),
        "lightning_spell_skill_gem_level_+" => has("spell") && has("lightning"),
        "chaos_spell_skill_gem_level_+" => has("spell") && has("chaos"),
        "attack_skill_gem_level_+" => has("attack"),
        "melee_skill_gem_level_+" => has("melee"),
        "minion_skill_gem_level_+" => has("minion"),
        "projectile_skill_gem_level_+" => has("projectile"),
        "fire_skill_gem_level_+" => has("fire"),
        "cold_skill_gem_level_+" => has("cold"),
        "lightning_skill_gem_level_+" => has("lightning"),
        "physical_skill_gem_level_+" => has("physical"),
        "chaos_skill_gem_level_+" => has("chaos"),
        "trap_skill_gem_level_+" => has("trap"),
        "mark_skill_gem_level_+" => has("mark"),
        "curse_skill_gem_level_+" => has("curse"),
        "warcry_skill_gem_level_+" => has("warcry"),
        "sword_skill_gem_level_+" => has("sword"),
        _ => false,
    }
}

fn mastery(link: &Support<'_>, has: impl Fn(&str) -> bool) -> Option<String> {
    let (tag, line) = match link.id {
        "Metadata/Items/Gems/SupportGemPhysicalMastery" => {
            ("physical", "+1 to Level of Supported Physical Skills")
        }
        "Metadata/Items/Gems/SupportGemMinionMastery" => {
            ("minion", "+1 to Level of Supported Minion Skills")
        }
        "Metadata/Items/Gems/SupportGemFireMastery" => {
            ("fire", "+1 to Level of Supported Fire Skills")
        }
        "Metadata/Items/Gems/SupportGemColdMastery" => {
            ("cold", "+1 to Level of Supported Cold Skills")
        }
        "Metadata/Items/Gems/SupportGemLightningMastery" => {
            ("lightning", "+1 to Level of Supported Lightning Skills")
        }
        "Metadata/Items/Gems/SupportGemChaosMastery" => {
            ("chaos", "+1 to Level of Supported Chaos Skills")
        }
        _ => return None,
    };
    let detail = link.detail.filter(|d| d["state"] == "released")?;
    let exact = detail["effects"]
        .as_array()?
        .iter()
        .filter(|e| e["supportRules"].is_object())
        .flat_map(|e| e["always"].as_array().into_iter().flatten())
        .any(|value| value == line);
    (exact && has(tag)).then(|| format!("{}: {line}", link.name))
}

pub fn rank(input: &Input<'_>) -> SkillRank {
    let tags = input.detail["tags"].as_array();
    let has = |tag: &str| tags.is_some_and(|tags| tags.iter().any(|t| t == tag));
    let mut ext = 0u64;
    let mut sources = Vec::new();
    let mut visited = std::collections::BTreeSet::new();
    for item in input.equipment {
        let Some(slot) = item["slot"].as_str() else {
            continue;
        };
        if !matches!(
            slot,
            "main"
                | "off"
                | "head"
                | "body"
                | "gloves"
                | "boots"
                | "belt"
                | "amulet"
                | "ring1"
                | "ring2"
        ) || item["catalog_base_units"] != true
        {
            continue;
        }
        // Duplicate records from a malformed caller should never double-stack.
        if !visited.insert(slot) {
            return SkillRank {
                effective: input.base,
                sources: vec!["Ambiguous equipment slot; level modifiers not applied.".into()],
            };
        }
        let name = item["name"].as_str().unwrap_or("Equipped item");
        for (field, evidence) in [
            ("craft_stats", "checked ordinary roll"),
            ("fixed_implicit_stats", "fixed base implicit"),
        ] {
            if field == "craft_stats" && item["craft_exact"] != true {
                continue;
            }
            for stat in item[field].as_array().into_iter().flatten() {
                let Some(key) = stat[0].as_str().filter(|key| stat_applies(key, has)) else {
                    continue;
                };
                if let Some(value) = stat[1].as_u64().filter(|x| (1..=20).contains(x)) {
                    ext = ext.saturating_add(value);
                    let family = key
                        .strip_suffix("_skill_gem_level_+")
                        .unwrap_or(key)
                        .replace('_', " ");
                    sources.push(format!(
                        "{name}: +{value} {family} skill levels ({evidence})."
                    ));
                }
            }
        }
    }
    let mut seen = std::collections::BTreeSet::new();
    for link in input
        .links
        .into_iter()
        .flatten()
        .filter(|l| seen.insert(l.id))
    {
        if let Some(line) = mastery(link, has) {
            ext = ext.saturating_add(1);
            sources.push(line);
        }
    }
    SkillRank {
        effective: input.base.saturating_add(ext),
        sources,
    }
}

fn damage_type(t: DamageType) -> skill_modifiers::DamageType {
    use skill_modifiers::DamageType as Out;
    match t {
        DamageType::Physical => Out::Physical,
        DamageType::Fire => Out::Fire,
        DamageType::Cold => Out::Cold,
        DamageType::Lightning => Out::Lightning,
        DamageType::Chaos => Out::Chaos,
    }
}

/// A complete calculation for one exact gem and its selected build inputs.
pub struct GroupReport {
    pub catalog: Report,
    pub damage: Result<crate::damage::SkillReport, &'static str>,
}

impl GroupReport {
    pub fn prefers_catalog(&self) -> bool {
        use crate::damage::{Actor, Basis};
        !self.catalog.parts.is_empty()
            && self.damage.as_ref().map_or_else(
                |_| true,
                |report| {
                    report.group_id != "Metadata/Items/Gems/SkillGemBladePlunge"
                        && report.actor != Actor::Minion
                        && report
                            .parts
                            .iter()
                            .all(|part| part.kind == Basis::BaseReference)
                },
            )
    }
}

pub fn evaluate_group(skill_id: &str, input: Input<'_>) -> GroupReport {
    let catalog = evaluate(Input { ..input });
    let support_ids = input
        .links
        .into_iter()
        .flatten()
        .map(|link| link.id.to_owned())
        .collect::<Vec<_>>();
    let mut damage = crate::damage::draft_with_build_effects(
        skill_id,
        Some(input.base),
        &support_ids,
        Some(input.detail),
        input.equipment,
        crate::damage::DraftEffects {
            passive_hits: input.passives,
            rank: Some(&catalog.rank),
        },
    );
    if let Ok(report) = &mut damage {
        crate::damage::apply_checked_action_costs(report, &input);
    }
    GroupReport { catalog, damage }
}

pub fn evaluate(input: Input<'_>) -> Report {
    let rank = rank(&input);
    let mut parts = Vec::new();
    if let Ok(catalog) = catalog_skill::evaluate(input.detail, rank.effective) {
        for action in catalog.actions {
            let has = |name| action.types.iter().any(|t| t == name);
            let player_spell = action.activity == Activity::Spell
                && has("Hit")
                && !has("Minion")
                && !has("SkillGrantedBySupport")
                && !has("MinionSkill");
            for component in action.components {
                for amount in component.damage {
                    let passive_hit_subtotal = match amount {
                        IntrinsicDamage::Hit { element, low, high } if player_spell => {
                            let multiplier = input.passives.scoped_spell_multiplier(
                                damage_type(element),
                                has("Plant"),
                                // An action can contain alternative components with
                                // different area scope. Do not copy its Area tag.
                                false,
                            );
                            (multiplier != 1.).then_some(
                                crate::hit_rules::Component {
                                    share: 1.,
                                    increased_multiplier: multiplier,
                                    more: 1.,
                                    maximum_only: 1.,
                                }
                                .hit([low, high]),
                            )
                        }
                        _ => None,
                    };
                    parts.push(IntrinsicPart {
                        action: action.name.clone(),
                        component: component.label.clone(),
                        activity: action.activity,
                        amount,
                        passive_hit_subtotal,
                    });
                }
            }
        }
    }
    let resources = skill_resources::evaluate(input.detail, Some(rank.effective), input.links);
    Report {
        rank,
        parts,
        resources,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn exact_rank_and_passive_modifiers_are_build_independent_and_direct_only() {
        let detail = json!({"tags":["spell","cold"],"effects":[
            {"id":"SpellPlayer","name":"Cold spell","types":["Spell","Hit"],"levels":{"11":{"effects":[
                {"set":"Base","lines":["Deals 20 to 40 Cold Damage","Deals 8 Cold damage per second"]},
                {"set":"Alternate","lines":["Deals 10 to 20 Cold Damage"]}
            ]}}},
            {"id":"Proxy","name":"Triggered proxy","types":["Spell","Hit","UsedByProxy"],"levels":{"11":{"effects":[
                {"set":"Base","lines":["Deals 7 to 9 Cold Damage"]}
            ]}}}
        ]});
        let gear = [
            json!({"slot":"main","catalog_base_units":true,"craft_exact":true,"craft_stats":[
                ["cold_spell_skill_gem_level_+",1,"cold wand"],
                ["fire_spell_skill_gem_level_+",4,"not a fire spell"],
                ["attack_skill_gem_level_+",2,"not an attack"]
            ]}),
        ];
        let passives = HitModifiers::from_passives(&[(
            "passive".into(),
            vec![
                "25% increased Spell Damage".into(),
                "20% increased Fire Damage".into(),
            ],
        )]);
        let report = evaluate(Input {
            detail: &detail,
            base: 10,
            equipment: &gear,
            links: Some(&[]),
            passives: &passives,
        });
        assert_eq!(report.rank.effective, 11);
        assert_eq!(report.parts.len(), 4);
        assert_eq!(report.parts[0].passive_hit_subtotal, Some([25., 50.]));
        assert_eq!(report.parts[1].passive_hit_subtotal, None);
        assert_eq!(report.parts[2].component, "Alternate");
        assert_eq!(report.parts[3].passive_hit_subtotal, None);
    }
}
