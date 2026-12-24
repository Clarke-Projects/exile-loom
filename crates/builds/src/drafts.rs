//! Exact pinned catalog adapter for new native loadout drafts.
use catalog::{Entry, Module};
use loadout::{Compatibility, Draft, GearClass, GearSpec, GemKind, GemSpec, ItemKind, Resolver};
use serde_json::{Value, json};
use std::{
    cell::{OnceCell, RefCell},
    collections::BTreeMap,
    path::Path,
};

pub mod equipped_companion;
pub mod granted_command;
pub mod hound_grant;
pub mod item_grants;
pub mod item_sockets;
pub mod patched_skill;
pub mod rules;
pub mod skill_slots;
pub mod spirit_plan;
pub mod unique_rolls;

const BASE_EXTENSIONS: &str = include_str!("../../../assets/preview/draft-base-extensions.json");
fn verified_base_properties(base: &Entry, details: &Value) -> Value {
    static EXTENSIONS: std::sync::LazyLock<Value> = std::sync::LazyLock::new(|| {
        serde_json::from_str(BASE_EXTENSIONS).expect("pinned item bases")
    });
    let mut properties = details["properties"]
        .as_object()
        .cloned()
        .unwrap_or_default();
    if details.get("sourceItemSchema").is_none()
        && let Some(ext) = EXTENSIONS["items"][&base.id].as_object()
    {
        for (key, value) in ext {
            // The snapshot only fills missing fields, never overrides a
            // property in the verified catalog.
            properties.entry(key).or_insert_with(|| value.clone());
        }
    }
    Value::Object(properties)
}

pub struct Catalog<'a> {
    root: &'a Path,
    by_id: RefCell<BTreeMap<(u8, String), Option<Entry>>>,
    socket_catalog: OnceCell<std::result::Result<item_sockets::Augments, String>>,
}
impl<'a> Catalog<'a> {
    pub fn new(root: &'a Path) -> Self {
        Self {
            root,
            by_id: RefCell::new(BTreeMap::new()),
            socket_catalog: OnceCell::new(),
        }
    }
    pub fn entry(&self, m: Module, id: &str) -> Option<Entry> {
        let key = (m as u8, id.to_owned());
        if let Some(value) = self.by_id.borrow().get(&key) {
            return value.clone();
        }
        let value = catalog::exact(self.root, m, id).ok().flatten();
        self.by_id.borrow_mut().insert(key, value.clone());
        value
    }
    fn single_unique_template(details: &Value) -> Option<&Value> {
        let [template] = details["templates"].as_array()?.as_slice() else {
            return None;
        };
        let lines = template["lines"].as_array()?;
        if lines.is_empty()
            || lines.iter().any(|s| {
                s.as_str()
                    .is_none_or(|s| s.starts_with("Variant:") || s.contains("{variant:"))
            })
        {
            return None;
        }
        Some(template)
    }
    fn gear_info(&self, id: &str) -> Option<(Entry, Entry, ItemKind)> {
        if id.starts_with("unique:") {
            let item = self.entry(Module::Uniques, id)?;
            let d: Value = serde_json::from_str(&item.detail).ok()?;
            let base = d["currentTemplate"]["base"]
                .as_str()
                .or_else(|| Self::single_unique_template(&d).and_then(|t| t["base"].as_str()))?;
            if d.get("sourceUniqueTemplateSchema").is_some() {
                let base_id = d["currentTemplate"]["sourceBaseId"].as_str()?;
                let row = self.entry(Module::Bases, base_id)?;
                if row.name != base || row.category != item.category {
                    return None;
                }
                return Some((item, row, ItemKind::Unique));
            }
            let base = catalog::named(self.root, Module::Bases, base).ok()?;
            let [base] = base.as_slice() else { return None };
            return Some((item, base.clone(), ItemKind::Unique));
        }
        let item = self.entry(Module::Bases, id)?;
        let d: Value = serde_json::from_str(&item.detail).ok()?;
        (d["state"] == "released").then(|| (item.clone(), item, ItemKind::Base))
    }
    /// Update derived display/evaluation metadata, never captured stats,
    /// names, or modifier rolls. Only the exact equipped identity qualifies.
    pub fn annotate_igniferis(&self, item: &mut Value) {
        use calc::draft_sheet::{IGNIFERIS_ID, PeriodicLifeRecovery};
        let Some(fields) = item.as_object_mut() else {
            return;
        };
        fields.remove("verified_periodic_life_recovery");
        if item["id"] != IGNIFERIS_ID || item["slot"] != "amulet" {
            return;
        }
        let Some(row) = self.entry(Module::Uniques, IGNIFERIS_ID) else {
            return;
        };
        let Ok(d) = serde_json::from_str::<Value>(&row.detail) else {
            return;
        };
        // Igniferis's reviewed patch mutates its pinned single template.
        // Reference-only/current external rows do not establish this rule.
        let template = Self::single_unique_template(&d).filter(|t| {
            t["source"].as_str().is_some_and(|url| {
                url.starts_with(
                    "https://github.com/PathOfBuildingCommunity/PathOfBuilding-PoE2/blob/v0.26.0/",
                )
            })
        });
        if let Some(rule) = template
            .and_then(|t| t["lines"].as_array())
            .and_then(|lines| PeriodicLifeRecovery::from_catalog_lines(lines))
        {
            item["verified_periodic_life_recovery"] = json!(rule.exact_line());
        }
    }
    /// Only the equipped item owns its grants. A unique may replace the base's
    /// skills entirely. Fixed current reference lines are accepted only from a
    /// correlated single template and a unique, released exact catalog label.
    /// Ambiguous labels are retained as unresolved, never resolved by substring.
    pub fn item_grant_ids(&self, id: &str) -> (Vec<String>, Vec<String>) {
        let Some((item, base, kind)) = self.gear_info(id) else {
            return (Vec::new(), Vec::new());
        };
        let Ok(base_d) = serde_json::from_str::<Value>(&base.detail) else {
            return (Vec::new(), Vec::new());
        };
        if kind == ItemKind::Base {
            return (
                base_d["grants"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .filter_map(Value::as_str)
                    .map(str::to_owned)
                    .collect(),
                Vec::new(),
            );
        }
        let Ok(detail) = serde_json::from_str::<Value>(&item.detail) else {
            return (Vec::new(), Vec::new());
        };
        let mut ids = std::collections::BTreeSet::new();
        let mut unresolved = std::collections::BTreeSet::new();
        let current = &detail["currentTemplate"];
        let verified = detail["sourceUniqueTemplateSchema"] == 1
            && detail["referenceVisualMatches"] == true
            && current["referenceAvailability"] == "listed_reference"
            && current["sourceBaseId"] == base.id
            && current["variant"] == 1
            && Self::single_unique_template(&detail).is_some_and(|template| {
                template["source"] == current["source"]
                    && template["base"] == current["base"]
                    && template["lines"].as_array().is_some_and(|lines| {
                        lines.iter().eq(current["implicit"]
                            .as_array()
                            .into_iter()
                            .flatten()
                            .chain(current["explicit"].as_array().into_iter().flatten()))
                    })
            });
        // The pinned historical PoB single, non-variant template is also
        // sufficient to establish identity, not a rolled/effective rank.
        let historical = detail.get("sourceUniqueTemplateSchema").is_none()
            && current["variant"] == 1
            && current["base"] == base.name
            && Self::single_unique_template(&detail).is_some_and(|template| {
                template["source"] == current["source"]
                    && template["base"] == current["base"]
                    && template["source"].as_str().is_some_and(|url| url.starts_with(
                        "https://github.com/PathOfBuildingCommunity/PathOfBuilding-PoE2/blob/v0.26.0/"
                    ))
                    && template["lines"].as_array().is_some_and(|lines| {
                        current["implicit"].as_array().into_iter().flatten()
                            .chain(current["explicit"].as_array().into_iter().flatten())
                            .filter(|line| line.as_str().is_some_and(|line|line.starts_with("Grants Skill: ")))
                            .all(|line| lines.contains(line))
                    })
            });
        if verified || historical {
            for line in current["implicit"]
                .as_array()
                .into_iter()
                .flatten()
                .chain(current["explicit"].as_array().into_iter().flatten())
                .filter_map(Value::as_str)
                .filter_map(|line| line.strip_prefix("Grants Skill: "))
            {
                let name = line.strip_prefix("Level ").map_or(Some(line), |rest| {
                    let (rank, name) = rest.split_once(' ')?;
                    (rank
                        .parse::<u8>()
                        .ok()
                        .is_some_and(|rank| (1..=40).contains(&rank))
                        || (historical && rank == "(1-20)"))
                        .then_some(name)
                });
                let row = name.and_then(|name| {
                    let rows = catalog::named(self.root, Module::Skills, name).ok()?;
                    let [row] = rows.as_slice() else { return None };
                    let d = serde_json::from_str::<Value>(&row.detail).ok()?;
                    (d["state"] == "released").then(|| row.id.clone())
                });
                if let Some(id) = row {
                    ids.insert(id);
                } else {
                    unresolved.insert(line.to_owned());
                }
            }
        } else {
            // Historical/unverified variants must not silently borrow base skills.
            // Report the unresolved identity only when grant evidence is visible.
            for line in detail["templates"]
                .as_array()
                .into_iter()
                .flatten()
                .flat_map(|template| template["lines"].as_array().into_iter().flatten())
                .filter_map(Value::as_str)
                .filter(|line| line.contains("Grants Skill:"))
            {
                unresolved.insert(line.to_owned());
            }
            if base_d["grants"]
                .as_array()
                .is_some_and(|grants| !grants.is_empty())
            {
                unresolved.insert(
                    "Unique grant not verified; base grants are not inherited automatically".into(),
                );
            }
        }
        (ids.into_iter().collect(), unresolved.into_iter().collect())
    }

    pub fn gear_record(&self, slot: loadout::Slot, id: &str) -> Option<Value> {
        let (item, base, kind) = self.gear_info(id)?;
        let base_d: Value = serde_json::from_str(&base.detail).ok()?;
        let item_d: Value = serde_json::from_str(&item.detail).ok()?;
        let slot = slot.calculation_key();
        let external_unique = kind == ItemKind::Unique
            && item_d["currentTemplate"]["source"]
                .as_str()
                .is_some_and(|url| url.starts_with("https://poe2db.tw/"));
        let (lines, rarity, evidence) = match kind {
            ItemKind::Unique => (
                item_d["currentTemplate"]["explicit"]
                    .as_array()
                    .map(|_| &item_d["currentTemplate"]["explicit"])
                    .or_else(|| Self::single_unique_template(&item_d).map(|t| &t["lines"]))
                    .unwrap_or(&Value::Null),
                "Unique",
                if external_unique {
                    "Poe2DB reference template. Modifier lines are shown, not used as equipped rolls in calculations."
                } else {
                    "Published unique template. Ranges, variants and socket contents are not selected."
                },
            ),
            ItemKind::Base => (
                &Value::Null,
                "Base target",
                "Exact item base. No rarity rolls, crafted affixes, quality or sockets were chosen.",
            ),
        };
        let properties = verified_base_properties(&base, &base_d);
        let innate = if kind == ItemKind::Unique {
            &item_d["currentTemplate"]["implicit"]
        } else {
            &base_d["implicits"]
        };
        let (grant_ids, unresolved_grants) = self.item_grant_ids(id);
        let grants = grant_ids
            .iter()
            .filter_map(|id| self.gem_label(id, false))
            .collect::<Vec<_>>();
        let mut outcome = json!({
            "slot":slot,"id":item.id,"name":item.name,"baseName":base.name,
            "rarity":rarity,"category":base.category,"evidence":evidence,
            "properties":properties,"catalog_base_units":true,"source_item_class":base_d["sourceClass"],"source_item_schema":base_d["sourceItemSchema"],"requirements":base_d["requirements"],"catalog_art":item_d["art"],
            "innate":innate,"lines":lines,"granted_skill_ids":grant_ids,"unresolved_item_grants":unresolved_grants
        });
        if let Some(policy) = base_d.get("sourceHandPolicy") {
            outcome["source_hand_policy"] = policy.clone();
        }
        match kind {
            ItemKind::Unique => {
                // A reference can supply fresher display lines without
                // suppressing known calculations from the prior PoB template.
                // Never promote newly imported reference lines to equipped rolls.
                let pinned_display = if external_unique {
                    Self::single_unique_template(&item_d)
                        .filter(|t| t["base"].as_str() == Some(base.name.as_str()))
                        .filter(|t| t["source"].as_str().is_some_and(|url| {
                            url.starts_with("https://github.com/PathOfBuildingCommunity/PathOfBuilding-PoE2/blob/v0.26.0/")
                        }))
                        .map(|t| &t["lines"])
                        .unwrap_or(&Value::Null)
                } else {
                    lines
                };
                let explicit = pinned_display.as_array().into_iter().flatten();
                let implicit = (!external_unique)
                    .then(|| innate.as_array())
                    .flatten()
                    .into_iter()
                    .flatten();
                let current = implicit.chain(explicit).filter_map(Value::as_str);
                let lines = current
                    .filter_map(|line| {
                        if let Some(tag) = line.strip_prefix("{tags:") {
                            Some(tag.split_once('}')?.1)
                        } else {
                            Some(line)
                        }
                    })
                    .filter(|line| !line.contains(['{', '}']))
                    .collect::<Vec<_>>();
                if !external_unique || !lines.is_empty() {
                    outcome["verified_template_lines"] = json!(lines);
                }
            }
            ItemKind::Base => {
                let mut fixed = Vec::new();
                for id in innate
                    .as_array()
                    .into_iter()
                    .flatten()
                    .filter_map(Value::as_str)
                {
                    let Some(record) = self.entry(Module::Specials, &format!("mod:{id}")) else {
                        continue;
                    };
                    let Ok(detail) = serde_json::from_str::<Value>(&record.detail) else {
                        continue;
                    };
                    for stat in detail["stats"].as_array().into_iter().flatten() {
                        if let (Some(key), Some(min), Some(max)) = (
                            stat["id"].as_str(),
                            stat["min"].as_i64(),
                            stat["max"].as_i64(),
                        ) && min == max
                        {
                            fixed.push(json!([key, min, record.name]));
                        }
                    }
                }
                outcome["fixed_implicit_stats"] = json!(fixed);
            }
        }
        if !grants.is_empty() {
            outcome["granted"] = json!(format!("Item grants: {}", grants.join(", ")));
        }
        self.annotate_igniferis(&mut outcome);
        Some(outcome)
    }
    /// A gem that can be put into a general draft skill socket. Granted skills
    /// require the granting item/ascendancy and do not belong in this picker.
    pub fn socketable_skill(&self, id: &str) -> Option<GemSpec> {
        let row = rules::row(id)?;
        if row["role"] != "skill" || row["refOnly"] == true {
            return None;
        }
        let detail = self.skill_detail(id)?;
        (detail["state"] == "released" && skill_slots::cutting_tier(&detail).is_some()).then(|| {
            GemSpec {
                id: id.into(),
                kind: GemKind::Skill,
            }
        })
    }
    pub fn patched_skill_lines(&self, id: &str) -> Vec<String> {
        self.skill_detail(id)
            .map(|detail| patched_skill::lines(id, &detail))
            .unwrap_or_default()
    }

    pub fn granted_command_gem_ids(&self) -> crate::Result<Vec<String>> {
        catalog::granted_command_gem_ids(self.root)
    }

    pub fn skill_detail(&self, id: &str) -> Option<Value> {
        let entry = self.entry(Module::Skills, id)?;
        serde_json::from_str(&entry.detail).ok()
    }

    pub fn linked_skill_host(&self, id: &str) -> Option<loadout::LinkedRole> {
        rules::linked_skill_host(&self.skill_detail(id)?)
    }

    pub fn support_detail(&self, id: &str) -> Option<Value> {
        let entry = self.entry(Module::Supports, id)?;
        serde_json::from_str(&entry.detail).ok()
    }

    pub fn gem_label(&self, id: &str, support: bool) -> Option<String> {
        self.entry(
            if support {
                Module::Supports
            } else {
                Module::Skills
            },
            id,
        )
        .map(|e| e.name)
    }
}
impl Resolver for Catalog<'_> {
    fn gear(&self, id: &str) -> Option<GearSpec> {
        let (x, b, kind) = self.gear_info(id)?;
        Some(GearSpec {
            id: x.id,
            class: GearClass::from_base_category(&b.category)?,
            kind,
        })
    }
    fn hand_policy(&self, gear: &GearSpec) -> loadout::HandPolicy {
        let Some((_, base, _)) = self.gear_info(&gear.id) else {
            return loadout::HandPolicy::Unverified;
        };
        let Ok(detail) = serde_json::from_str::<Value>(&base.detail) else {
            return loadout::HandPolicy::Unverified;
        };
        loadout::HandPolicy::from_source(detail.get("sourceHandPolicy"), gear.class)
    }
    fn gem(&self, id: &str) -> Option<GemSpec> {
        for (m, kind) in [
            (Module::Skills, GemKind::Skill),
            (Module::Supports, GemKind::Support),
        ] {
            if let Some(e) = self.entry(m, id) {
                let details: Value = serde_json::from_str(&e.detail).ok()?;
                if !matches!(details["state"].as_str(), Some("released"))
                    || rules::row(id).is_some_and(|r| r["refOnly"] == true || r["role"] == "item")
                {
                    return None;
                }
                return Some(GemSpec { id: e.id, kind });
            }
        }
        None
    }
    fn linked_skill_role(
        &self,
        parent: &GemSpec,
        child: &GemSpec,
        level: u8,
    ) -> Option<loadout::LinkedRole> {
        if parent.kind != GemKind::Skill
            || child.kind != GemKind::Skill
            || level < self.planned_gem_minimum(&child.id)?
            || level > 20
        {
            return None;
        }
        rules::linked_skill_role(
            &self.skill_detail(&parent.id)?,
            &self.skill_detail(&child.id)?,
        )
    }

    fn linked_skill_placement_allowed(&self, parent: &GemSpec, child: &GemSpec) -> bool {
        parent.id != calc::damage::ANCESTRAL_MACE_HOST
            || self.skill_detail(&child.id).is_none_or(|detail| {
                !calc::damage::ruled_out_ancestral_mace_child(&parent.id, &child.id, &detail)
            })
    }

    fn support_placement_allowed(&self, id: &str) -> bool {
        crate::gem_picker::support_placement_allowed(id)
    }

    fn support_categories(&self, id: &str) -> Vec<String> {
        rules::families(id)
    }
    fn compatibility(&self, skill: &GemSpec, support: &GemSpec) -> Compatibility {
        if skill.kind == GemKind::Skill
            && support.kind == GemKind::Support
            && support.id == patched_skill::SPELL_CASCADE
            && self
                .skill_detail(&skill.id)
                .is_some_and(|detail| patched_skill::spell_cascade(&skill.id, &detail))
        {
            return Compatibility::Verified;
        }
        // Keep the shipped exact 1.0.0c pinned rule as a fallback so older
        // sessions and recorded layouts can still resolve the verified pair.
        // A small number of documented exceptions (e.g. observed Freeze links)
        // require trusting the reviewed actual native fixture first.
        static SEED: std::sync::LazyLock<Value> =
            std::sync::LazyLock::new(|| serde_json::from_str(super::BUNDLED).expect("native seed"));
        if SEED["gems"].as_array().into_iter().flatten().any(|g| {
            g["id"].as_str() == Some(skill.id.as_str())
                && g["links"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .any(|l| l["id"].as_str() == Some(support.id.as_str()))
        }) {
            return Compatibility::Verified;
        }
        let (Some(a), Some(b)) = (rules::row(&skill.id), rules::row(&support.id)) else {
            return Compatibility::Unverified;
        };
        match rules::type_compatibility(a, b) {
            Some(false) => Compatibility::Incompatible,
            Some(true) => Compatibility::Verified,
            None => Compatibility::Unverified,
        }
    }
    fn compatibility_with_links(
        &self,
        skill: &GemSpec,
        support: &GemSpec,
        siblings: &[String],
    ) -> Compatibility {
        let baseline = self.compatibility(skill, support);
        if baseline == Compatibility::Verified
            || skill.kind != GemKind::Skill
            || support.kind != GemKind::Support
        {
            return baseline;
        }
        let links = siblings
            .iter()
            .filter(|id| *id != &support.id)
            .map(|id| json!(id))
            .collect::<Vec<_>>();
        if crate::gem_picker::compatible_slot(&skill.id, &links, &support.id) {
            Compatibility::Verified
        } else {
            baseline
        }
    }
}
pub(crate) fn checked(value: &Value, root: &Path) -> super::Result<Draft> {
    if value.to_string().len() > 65_536 {
        return Err("Native loadout exceeds 64 KiB.".into());
    }
    Ok(Draft::from_json(value, &Catalog::new(root))?)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn exact_meta_links_roundtrip_and_do_not_spend_top_level_slots() {
        let path = catalog::default_release();
        let data = Catalog::new(&path);
        let id = |name| {
            catalog::search_gems(&path, Module::Skills, name)
                .unwrap()
                .into_iter()
                .find(|e| e.name == name && data.planned_gem_minimum(&e.id).is_some())
                .unwrap()
                .id
        };
        let parent = id("Cast on Critical");
        let proxy = id("Spell Totem");
        let child = id("Fireball");
        let wrong = id("Sunder");
        assert_eq!(
            data.linked_skill_role(&data.gem(&parent).unwrap(), &data.gem(&child).unwrap(), 20),
            Some(loadout::LinkedRole::Triggered)
        );
        assert_eq!(
            data.linked_skill_role(&data.gem(&proxy).unwrap(), &data.gem(&child).unwrap(), 20),
            Some(loadout::LinkedRole::Proxy)
        );
        let mut workspace = Workspace::default();
        workspace.place_skill(0, &parent, &data).unwrap();
        assert_eq!(workspace.loadout.to_json()["schema"], 1);
        assert!(
            workspace
                .loadout
                .set_linked_skill(0, 0, &wrong, 20, &data)
                .is_err()
        );
        assert!(
            workspace
                .loadout
                .set_linked_skill(0, 0, &child, 1, &data)
                .is_err()
        );
        workspace.loadout = workspace
            .loadout
            .set_linked_skill(0, 0, &child, 20, &data)
            .unwrap();
        assert!(
            workspace
                .loadout
                .set_linked_skill(0, 1, &child, 20, &data)
                .is_err()
        );
        assert_eq!(workspace.loadout.to_json()["schema"], 2);
        let saved = Workspace::from_json(&workspace.to_json(), &path).unwrap();
        assert_eq!(saved.loadout.groups()[0].linked_skills()[0].gem, child);
        assert_eq!(saved.skill_slots(&data).used, 1);
        let mut invalid = saved.loadout.to_json();
        invalid["schema"] = json!(1);
        assert!(Draft::from_json(&invalid, &data).is_err());
        let cleaned = saved.loadout.remove_linked_skill(0, 0, &data).unwrap();
        assert_eq!(cleaned.to_json()["schema"], 1);
        let replaced = saved.loadout.set_skill_group(0, &child, &data).unwrap();
        assert!(replaced.groups()[0].linked_skills().is_empty());
    }

    #[test]
    fn current_support_edits_refuse_retired_actions_and_preserve_saved_links() {
        let path = catalog::default_release();
        let data = Catalog::new(&path);
        let fireball = "Metadata/Items/Gem/SkillGemFireball";
        let volatility = "Metadata/Items/Gem/SupportGemVolatility";
        let current = "Metadata/Items/Gems/SupportGemElementalPenetration";
        let base = Draft::default()
            .set_skill_group(0, fireball, &data)
            .unwrap();
        assert!(base.add_support(0, volatility, &data).is_err());
        let installed = base.add_support(0, current, &data).unwrap();
        for old in [
            volatility,
            "Metadata/Items/Gem/SupportGemCatharsis",
            "Metadata/Items/Gems/SupportGemColdPenetration",
            "Metadata/Items/Gems/SupportGemFirePenetration",
            "Metadata/Items/Gems/SupportGemLightningPenetration",
        ] {
            assert!(data.gem(old).is_some());
            assert!(
                installed.replace_support(0, 0, old, &data).is_err(),
                "{old}"
            );
        }
        let target = crate::gem_picker::Target {
            group: 0,
            socket: Some(0),
        };
        let row = crate::gem_picker::record(fireball).unwrap();
        let mut model = json!({"gems":[row]});
        model["gems"][0]["lv"] = json!(20);
        assert!(crate::gem_picker::candidates(&model, target, "Volatility").is_empty());
        let piercing = crate::gem_picker::candidates(&model, target, "Elemental Penetration");
        assert_eq!(
            piercing
                .iter()
                .map(|gem| gem.id.as_str())
                .collect::<Vec<_>>(),
            vec![current]
        );
        let before = model.clone();
        assert!(crate::gem_picker::apply(&mut model, target, Some(volatility), 20).is_err());
        assert_eq!(model, before);
        let mut legacy = base.to_json();
        legacy["skills"][0]["supports"] = json!([volatility]);
        let reopened = Draft::from_json(&legacy, &data).unwrap();
        assert_eq!(legacy, reopened.to_json());
        assert_eq!(reopened.remove_support(0, volatility, &data).unwrap(), base);
    }

    #[test]
    fn exact_support_category_exclusion_and_socket_type() {
        let root = catalog::default_release();
        let data = Catalog::new(&root);
        let id = "Metadata/Items/Gem/SkillGemEntangle";
        let a = "Metadata/Items/Gems/SupportGemArcaneTempo";
        let b = "Metadata/Items/Gems/SupportGemArcaneTempoTwo";
        let c = "Metadata/Items/Gems/SupportGemElementalArmy";
        let g = Draft::default().set_skill_group(0, id, &data).unwrap();
        assert!(matches!(
            g.add_support(0, c, &data),
            Err(loadout::Error::IncompatibleSupport { .. })
        ));
        let allowed = g.add_support(0, a, &data).unwrap();
        assert!(matches!(
            allowed.add_support(0, b, &data),
            Err(loadout::Error::DuplicateCategory(_))
        ));
        assert!(data.gem("Metadata/Items/Gem/SkillGemHeartOfIce").is_none());
    }
    #[test]
    fn exact_charm_plan_positions_are_not_flask_slots() {
        use loadout::Slot;
        let root = catalog::default_release();
        let data = Catalog::new(&root);
        let mut w = Workspace::default();
        for (slot, id) in [
            (Slot::Charm1, "FourCharm6"),
            (Slot::Charm2, "FourCharm1"),
            (Slot::Charm3, "FourCharm2"),
        ] {
            assert_eq!(slot.key().parse::<Slot>().unwrap(), slot);
            let id = format!("Metadata/Items/Flasks/{id}");
            assert!(w.loadout.equip(Slot::ManaFlask, Some(&id), &data).is_err());
            w.equip_base(slot, Some(&id), &data).unwrap();
        }
        assert!(
            w.loadout
                .equip(Slot::Charm1, Some("unique:392"), &data)
                .is_err()
        );
        assert_eq!(Workspace::from_json(&w.to_json(), &root).unwrap(), w);
        let items = w.items(&root);
        assert!(
            items
                .iter()
                .all(|i| i["category"] == "Charms" && i["stats"].is_null())
        );
        assert_eq!(
            items
                .iter()
                .map(|i| i["slot"].as_str().unwrap())
                .collect::<Vec<_>>(),
            ["charm1", "charm2", "charm3"]
        );
        assert!(w.loadout.equipped(Slot::Belt).is_none());
    }
    #[test]
    fn exact_bow_quiver_talisman_and_unique_flask() {
        let root = catalog::default_release();
        let data = Catalog::new(&root);
        let mut w = Workspace::default();
        w.equip_base(
            loadout::Slot::MainHand,
            Some("Metadata/Items/Weapons/TwoHandWeapons/Bows/FourBow1"),
            &data,
        )
        .unwrap();
        w.equip_base(
            loadout::Slot::OffHand,
            Some("Metadata/Items/Quivers/FourQuiver1"),
            &data,
        )
        .unwrap();
        w.equip_base(loadout::Slot::ManaFlask, Some("unique:392"), &data)
            .unwrap();
        let gear = w.items(&root);
        assert!(
            gear.iter()
                .any(|item| item["name"] == "Broadhead Quiver" && item["slot"] == "off")
        );
        assert!(
            w.calculation_items(&root)
                .iter()
                .any(|i| i["category"] == "Quivers")
        );
        let flask = gear.iter().find(|item| item["slot"] == "mana").unwrap();
        assert_eq!(flask["name"], "Lavianga's Spirits");
        assert!(
            flask["lines"]
                .as_array()
                .unwrap()
                .iter()
                .any(|l| l == "This Flask cannot be Used but applies its Effect constantly")
        );
        let talisman = "Metadata/Items/Weapons/TwoHandWeapons/Talismans/Talisman1";
        w.equip_base(loadout::Slot::MainHand, Some(talisman), &data)
            .unwrap();
        assert_eq!(Workspace::from_json(&w.to_json(), &root).unwrap(), w);
        assert_eq!(
            w.loadout.equipped(loadout::Slot::OffHand),
            Some("Metadata/Items/Quivers/FourQuiver1")
        );
        assert!(
            !w.calculation_items(&root)
                .iter()
                .any(|i| i["category"] == "Quivers")
        );
        assert!(
            w.items(&root)
                .iter()
                .any(|item| item["name"] == "Changeling Talisman")
        );
    }

    #[test]
    fn exact_unique_and_active_record() {
        let p = catalog::default_release();
        let data = Catalog::new(&p);
        assert!(
            data.gear("unique:110")
                .is_some_and(|g| g.class == GearClass::Boots)
        );
        assert!(data.gear("Bones of Ullr").is_none());
        let w = "Metadata/Items/Weapons/OneHandWeapons/Wands/FourWand2";
        assert!(
            data.gear(w)
                .is_some_and(|g| g.class == GearClass::OneHandWeapon)
        );
        let g = "Metadata/Items/Gem/SkillGemEntangle";
        assert!(data.gem(g).is_some_and(|g| g.kind == GemKind::Skill));
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct EquippedOrdinary {
    slot: loadout::Slot,
    /// 0 is shared non-weapon equipment; 1 and 2 are separate weapon pairs.
    set: u8,
    document: Value,
    rolls: Vec<crafting::workbench::portable::VerifiedRoll>,
}
fn equip_scope(slot: loadout::Slot, active: u8) -> u8 {
    if matches!(slot, loadout::Slot::MainHand | loadout::Slot::OffHand) {
        active.clamp(1, 2)
    } else {
        0
    }
}
/// Exact current cuttable Bind Spectre gem. The captured/reference skill is
/// separate; a workspace binding always belongs to this planned gem.
pub const BIND_SPECTRE: &str = "Metadata/Items/Gems/SkillGemBindSpectre";

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Workspace {
    pub level: Option<u8>,
    pub loadout: Draft,
    pub weapon_scope: Option<Value>,
    pub weapon_view: u8,
    pub swap_gear: Option<Draft>,
    pub jewels: Option<Value>,
    /// Explicit inherited/new attribute choices for a scoped route. None
    /// preserves the older ordinary draft choices on pre-migration workspaces.
    pub scope_attributes: Option<BTreeMap<String, passives::Attribute>>,
    pub(crate) ordinary_items: Vec<EquippedOrdinary>,
    pub(crate) item_sockets: Vec<item_sockets::Record>,
    pub(crate) bound_spectre: Option<String>,
    pub(crate) spirit_plan: spirit_plan::Plan,
    pub(crate) unique_rolls: Vec<unique_rolls::Record>,
    pub(crate) item_grants: Vec<item_grants::Record>,
    pub(crate) companion_plans: Vec<equipped_companion::Plan>,
    pub equipment_edits: [Option<Box<Workspace>>; 2],
}
impl Default for Workspace {
    fn default() -> Self {
        Self {
            level: None,
            loadout: Draft::default(),
            weapon_scope: None,
            weapon_view: 1,
            swap_gear: None,
            jewels: None,
            scope_attributes: None,
            ordinary_items: Vec::new(),
            item_sockets: Vec::new(),
            bound_spectre: None,
            spirit_plan: Default::default(),
            unique_rolls: Vec::new(),
            item_grants: Vec::new(),
            companion_plans: Vec::new(),
            equipment_edits: Default::default(),
        }
    }
}
pub fn scoped_weapon_graph(
    release: &Path,
    tree: &catalog::Tree,
    class: &str,
    jewels: Option<&Value>,
) -> super::Result<passives::weapon_sets::WeaponGraph> {
    if passives::jewels::JewelContext::requires_grants(jewels) {
        let context = passives::jewels::JewelContext::open(release, class)?;
        Ok(context.graph_for(jewels)?)
    } else {
        Ok(passives::weapon_sets::WeaponGraph::new(tree, class)?)
    }
}

pub fn direct_jewel_targets(
    release: &Path,
    tree: &catalog::Tree,
    class: &str,
    workspace: &Workspace,
) -> super::Result<Option<std::collections::BTreeSet<String>>> {
    let Some(scope) = workspace.weapon_scope.as_ref() else {
        return Ok(None);
    };
    let graph = scoped_weapon_graph(release, tree, class, workspace.jewels.as_ref())?;
    let routes = passives::weapon_sets::WeaponRoutes::from_json(scope, &graph)?;
    Ok(Some(routes.direct_jewel_targets(&graph)?))
}

impl Workspace {
    /// Snapshot My loadout stores independently validated equipment and level.
    /// No part of this draft is substituted into the protected calculations.
    pub(super) fn validate_snapshot_equipment(&self) -> super::Result<()> {
        if !self.item_grants.is_empty()
            || !self.companion_plans.is_empty()
            || !self.spirit_plan.is_empty()
            || self.bound_spectre.is_some()
            || self.weapon_scope.is_some()
            || self.jewels.is_some()
            || self.scope_attributes.is_some()
            || !self.loadout.groups().is_empty()
            || self
                .swap_gear
                .as_ref()
                .is_some_and(|d| !d.groups().is_empty())
        {
            return Err("Snapshot My loadout supports equipment and character level, not skills, passive allocation, or jewels.".into());
        }
        Ok(())
    }
    pub fn to_json(&self) -> Value {
        if !self.companion_plans.is_empty() {
            let mut plain = self.clone();
            plain.companion_plans.clear();
            return json!({"schema":11,"workspace":plain.to_json(),
                "companion_plans":self.companion_plans.iter().map(equipped_companion::Plan::to_json).collect::<Vec<_>>()});
        }
        if !self.item_grants.is_empty() {
            let mut plain = self.clone();
            plain.item_grants.clear();
            return json!({"schema":10,"workspace":plain.to_json(),"item_grants":self.item_grants.iter().map(item_grants::Record::json).collect::<Vec<_>>()});
        }
        if self.equipment_edits.iter().any(Option::is_some) {
            let mut plain = self.clone();
            plain.equipment_edits = Default::default();
            return json!({"schema": 9, "workspace":plain.to_json(),
                "equipment":self.equipment_edits.iter().map(|w| w.as_ref().map(|w| w.to_json())).collect::<Vec<_>>()});
        }
        if !self.ordinary_items.is_empty()
            || self.scope_attributes.is_some()
            || !self.item_sockets.is_empty()
            || self.bound_spectre.is_some()
            || !self.spirit_plan.is_empty()
            || !self.unique_rolls.is_empty()
        {
            let mut doc = json!({"schema":4,"level":self.level,"loadout":self.loadout.to_json(),
            "scope_attributes":self.scope_attributes.as_ref().map(|attrs|attrs.iter().map(|(id,a)|(id,a.name())).collect::<BTreeMap<_,_>>()),
            "weapon_scope":self.weapon_scope,"weapon_view":self.weapon_view.max(1),
            "swap_gear":self.swap_gear.as_ref().map(Draft::to_json),"jewels":self.jewels,
            "ordinary_items":self.ordinary_items.iter().map(|r|json!({"slot":r.slot.key(),"set":r.set,"item":r.document})).collect::<Vec<_>>()});
            if !self.item_sockets.is_empty()
                || self.bound_spectre.is_some()
                || !self.spirit_plan.is_empty()
                || !self.unique_rolls.is_empty()
            {
                doc["schema"] = json!(5);
                doc["item_sockets"] = json!(
                    self.item_sockets
                        .iter()
                        .map(item_sockets::Record::to_json)
                        .collect::<Vec<_>>()
                );
            }
            if let Some(id) = &self.bound_spectre {
                doc["schema"] = json!(6);
                doc["bound_spectre"] = json!(id);
            }
            if !self.spirit_plan.is_empty() || !self.unique_rolls.is_empty() {
                doc["schema"] = json!(7);
                doc["bound_spectre"] = json!(self.bound_spectre);
                doc["spirit_plan"] = spirit_plan::encode(&self.spirit_plan);
            }
            if !self.unique_rolls.is_empty() {
                doc["schema"] = json!(8);
                doc["unique_rolls"] = json!(
                    self.unique_rolls
                        .iter()
                        .map(unique_rolls::Record::json)
                        .collect::<Vec<_>>()
                );
            }
            return doc;
        }
        if self.swap_gear.is_some() || self.jewels.is_some() || self.weapon_view == 2 {
            return json!({"schema":3,"level":self.level,"loadout":self.loadout.to_json(),
            "weapon_scope":self.weapon_scope,"weapon_view":self.weapon_view.max(1),
            "swap_gear":self.swap_gear.as_ref().map(Draft::to_json),"jewels":self.jewels});
        }
        if let Some(scope) = self.weapon_scope.as_ref() {
            json!({"schema":2,"level":self.level,"loadout":self.loadout.to_json(),"weapon_scope":scope,"weapon_view":self.weapon_view.max(1)})
        } else {
            json!({"schema":1,"level":self.level,"loadout":self.loadout.to_json()})
        }
    }
    pub fn from_json(v: &Value, p: &Path) -> super::Result<Self> {
        let schema = v["schema"].as_i64().unwrap_or_default();
        if schema == 11 {
            if v.as_object().is_none_or(|o| o.len() != 3)
                || !matches!(v["workspace"]["schema"].as_i64(), Some(1..=10))
            {
                return Err("Malformed separate companion workspace.".into());
            }
            let mut w = Self::from_json(&v["workspace"], p)?;
            w.decode_companion_plans(&v["companion_plans"])?;
            return Ok(w);
        }
        if schema == 10 {
            if v.as_object().is_none_or(|o| o.len() != 3)
                || !matches!(v["workspace"]["schema"].as_i64(), Some(1..=9))
            {
                return Err("Malformed item grant workspace.".into());
            }
            let mut w = Self::from_json(&v["workspace"], p)?;
            w.decode_item_grants(&v["item_grants"], &Catalog::new(p))?;
            return Ok(w);
        }
        if schema == 9 {
            if v.as_object().is_none_or(|o| o.len() != 3)
                || !matches!(v["workspace"]["schema"].as_i64(), Some(1..=8))
            {
                return Err("Malformed equipment loadout workspace.".into());
            }
            let entries = v["equipment"]
                .as_array()
                .filter(|a| a.len() == 2)
                .ok_or("Expected planned and in-game gear records.")?;
            let mut root = Self::from_json(&v["workspace"], p)?;
            for (dest, entry) in root.equipment_edits.iter_mut().zip(entries) {
                if entry.is_null() {
                    continue;
                }
                if !matches!(entry["schema"].as_i64(), Some(1..=8)) {
                    return Err("Invalid nested equipment loadout.".into());
                }
                let gear = Self::from_json(entry, p)?;
                gear.validate_snapshot_equipment()?;
                *dest = Some(Box::new(gear));
            }
            return Ok(root);
        }
        let fields = match schema {
            1 => 3,
            2 => 5,
            3 => 7,
            4 => 9,
            5 => 10,
            6 => 11,
            7 => 12,
            8 => 13,
            _ => return Err("Invalid loadout schema.".into()),
        };
        let keys = [
            "schema",
            "level",
            "loadout",
            "weapon_scope",
            "weapon_view",
            "swap_gear",
            "jewels",
            "ordinary_items",
            "scope_attributes",
            "item_sockets",
            "bound_spectre",
            "spirit_plan",
            "unique_rolls",
        ];
        if v.as_object()
            .is_none_or(|o| o.len() != fields || keys[..fields].iter().any(|k| !o.contains_key(*k)))
        {
            return Err("Invalid native workspace data.".into());
        }
        let level = if v["level"].is_null() {
            None
        } else {
            Some(
                v["level"]
                    .as_u64()
                    .and_then(|n| u8::try_from(n).ok())
                    .filter(|n| (1..=100).contains(n))
                    .ok_or("Character level must be between 1 and 100.")?,
            )
        };
        let raw_jewels = (schema >= 3 && !v["jewels"].is_null()).then_some(&v["jewels"]);
        let (scoped_routes, jewels) = if schema >= 2 && !v["weapon_scope"].is_null() {
            let scope = &v["weapon_scope"];
            let class = scope["class"]
                .as_str()
                .ok_or("Scoped draft is missing its player class.")?;
            if let Some(raw) = raw_jewels {
                let ctx = passives::jewels::JewelContext::open(p, class)?;
                let (routes, jewels) = ctx.checked_state(scope, Some(raw))?;
                (Some(routes), Some(jewels.to_json()))
            } else {
                let data = catalog::tree(p)?;
                let graph = passives::weapon_sets::WeaponGraph::new(&data, class)?;
                (
                    Some(passives::weapon_sets::WeaponRoutes::from_json(
                        scope, &graph,
                    )?),
                    None,
                )
            }
        } else {
            if raw_jewels.is_some() {
                return Err("Allocate a common socket before saving a jewel.".into());
            }
            (None, None)
        };
        let weapon_scope = scoped_routes
            .as_ref()
            .map(passives::weapon_sets::WeaponRoutes::to_json);
        let weapon_view = if schema >= 2 {
            v["weapon_view"]
                .as_u64()
                .filter(|n| matches!(n, 1 | 2))
                .ok_or("Invalid route weapon view.")? as u8
        } else {
            1
        };
        let swap_gear = if schema >= 3 && !v["swap_gear"].is_null() {
            let draft = checked(&v["swap_gear"], p)?;
            if !draft.groups().is_empty()
                || loadout::Slot::ALL.into_iter().any(|s| {
                    !matches!(s, loadout::Slot::MainHand | loadout::Slot::OffHand)
                        && draft.equipped(s).is_some()
                })
            {
                return Err(
                    "The alternate weapon set may contain only a main hand and off hand.".into(),
                );
            }
            Some(draft)
        } else {
            None
        };
        let scope_attributes = if schema >= 4 && !v["scope_attributes"].is_null() {
            let input = v["scope_attributes"]
                .as_object()
                .filter(|o| o.len() <= 256)
                .ok_or("Malformed scoped attribute choices.")?;
            let scope = weapon_scope
                .as_ref()
                .ok_or("A scoped layout is required for weapon-route attributes.")?;
            let class = scope["class"]
                .as_str()
                .ok_or("A scoped layout requires its class.")?;
            let data = catalog::tree(p)?;
            let routes = scoped_routes
                .as_ref()
                .ok_or("A scoped layout is required for weapon-route attributes.")?;
            let ordinary = passives::RouteGraph::new(&data, class).map_err(|e| e.note())?;
            let both = [
                passives::weapon_sets::Set::I,
                passives::weapon_sets::Set::II,
            ]
            .map(|set| routes.active(set));
            let out = input
                .iter()
                .map(|(key, value)| {
                    if ordinary.attribute_point_value(key).is_none()
                        || !both.iter().any(|ids| ids.contains(key.as_str()))
                    {
                        return Err(
                            "Only an allocated generic attribute passive can have a scoped choice."
                                .into(),
                        );
                    }
                    let attr = passives::Attribute::ALL
                        .into_iter()
                        .find(|a| Some(a.name()) == value.as_str())
                        .ok_or("Invalid scoped attribute choice.")?;
                    Ok((key.to_owned(), attr))
                })
                .collect::<super::Result<BTreeMap<_, _>>>()?;
            Some(out)
        } else {
            None
        };
        let loadout = checked(&v["loadout"], p)?;
        let mut ordinary_items = Vec::new();
        if schema >= 4 {
            let entries = v["ordinary_items"]
                .as_array()
                .filter(|a| a.len() <= 12)
                .ok_or("Malformed recording of crafted items.")?;
            let sources = (!entries.is_empty())
                .then(|| crafting::workbench::VerifiedSources::open(p))
                .transpose()
                .map_err(|e| e.to_string())?;
            for row in entries {
                use loadout::Slot;
                if row.as_object().is_none_or(|o| o.len() != 3) {
                    return Err("Invalid equipment slot recording.".into());
                }
                let slot: Slot = row["slot"]
                    .as_str()
                    .ok_or("Missing equipment slot.")?
                    .parse()?;
                let set = row["set"]
                    .as_u64()
                    .and_then(|n| u8::try_from(n).ok())
                    .filter(|&n| n == equip_scope(slot, n))
                    .ok_or("Invalid equipment weapon scope.")?;
                if ordinary_items
                    .iter()
                    .any(|r: &EquippedOrdinary| r.slot == slot && r.set == set)
                {
                    return Err("Duplicate exact item in one equipment slot.".into());
                }
                let Some(draft) = (if set == 2 {
                    swap_gear.as_ref()
                } else {
                    Some(&loadout)
                }) else {
                    return Err("No active weapon draft for the recorded item.".into());
                };
                let record = verified_ordinary(
                    slot,
                    set,
                    &row["item"],
                    sources
                        .as_ref()
                        .ok_or("Verified crafting data unavailable.")?,
                )?;
                if draft.equipped(slot)
                    != Some(
                        record.document["item"]["base"]
                            .as_str()
                            .ok_or("Missing item identity")?,
                    )
                {
                    return Err("Saved exact item does not match the equipped base.".into());
                }
                ordinary_items.push(record);
            }
        }
        let mut workspace = Self {
            level,
            loadout,
            weapon_scope,
            weapon_view,
            swap_gear,
            jewels,
            scope_attributes,
            ordinary_items,
            item_sockets: Vec::new(),
            bound_spectre: None,
            spirit_plan: Default::default(),
            unique_rolls: Vec::new(),
            item_grants: Vec::new(),
            companion_plans: Vec::new(),
            equipment_edits: Default::default(),
        };
        if schema >= 5 {
            let rows = v["item_sockets"]
                .as_array()
                .filter(|rows| rows.len() <= 9 && (schema >= 6 || !rows.is_empty()))
                .ok_or("Malformed saved item socket groups.")?
                .iter()
                .map(item_sockets::Record::parse)
                .collect::<super::Result<Vec<_>>>()?;
            workspace.validate_item_sockets(&rows, &Catalog::new(p))?;
            workspace.item_sockets = rows;
        }
        if schema == 6 || (schema >= 7 && !v["bound_spectre"].is_null()) {
            let id = v["bound_spectre"]
                .as_str()
                .ok_or("Malformed bound Spectre ID.")?;
            workspace.set_bound_spectre(Some(id))?;
        }
        if schema >= 7
            && (schema == 7
                || v["spirit_plan"]
                    .as_array()
                    .is_none_or(|rows| !rows.is_empty()))
        {
            workspace.spirit_plan =
                spirit_plan::decode(&v["spirit_plan"], &workspace, &Catalog::new(p))?;
        }
        if schema >= 8 {
            workspace.decode_unique_rolls(&v["unique_rolls"], &Catalog::new(p))?;
        }
        Ok(workspace)
    }
    pub fn bound_spectre(&self) -> Option<&str> {
        self.bound_spectre.as_deref()
    }
    pub fn set_bound_spectre(&mut self, candidate: Option<&str>) -> super::Result<()> {
        if let Some(id) = candidate {
            if !self
                .loadout
                .groups()
                .iter()
                .any(|g| g.gem() == BIND_SPECTRE)
            {
                return Err("Place a Bind Spectre gem before binding a monster.".into());
            }
            if catalog::spectres::load()?.lookup(id).is_none() {
                return Err("This exact monster ID is not in the pinned Spectre catalogue.".into());
            }
        }
        if self.bound_spectre.as_deref() != candidate {
            self.spirit_plan.retain(|(_, id), _| id != BIND_SPECTRE);
        }
        self.bound_spectre = candidate.map(str::to_owned);
        Ok(())
    }
    pub fn remove_skill(&mut self, index: usize, r: &Catalog<'_>) -> super::Result<()> {
        if self
            .loadout
            .groups()
            .get(index)
            .is_some_and(|g| granted_command::is_grant(g.gem(), r))
        {
            return Err("Use the allocated class-grant editor.".into());
        }
        self.loadout = self.loadout.remove_skill_group(index, r)?;
        self.clear_orphan_spectre();
        self.clear_orphan_reservations();
        Ok(())
    }
    fn clear_orphan_spectre(&mut self) {
        if self.bound_spectre.is_some()
            && !self
                .loadout
                .groups()
                .iter()
                .any(|g| g.gem() == BIND_SPECTRE)
        {
            self.bound_spectre = None;
        }
    }
    pub fn equipped_craft(&self, slot: loadout::Slot, set: u8) -> Option<&Value> {
        let set = equip_scope(slot, set);
        self.ordinary_items
            .iter()
            .find(|r| r.slot == slot && r.set == set)
            .map(|r| &r.document)
    }
    pub fn equip_base(
        &mut self,
        slot: loadout::Slot,
        id: Option<&str>,
        r: &Catalog<'_>,
    ) -> super::Result<()> {
        let set = equip_scope(slot, self.weapon_view);
        let old = if set == 2 {
            self.swap_gear.as_ref().and_then(|d| d.equipped(slot))
        } else {
            self.loadout.equipped(slot)
        };
        let changed = old != id;
        if set == 2 {
            let alt = self.swap_gear.clone().unwrap_or_default();
            self.swap_gear = Some(alt.equip(slot, id, r)?);
        } else {
            self.loadout = self.loadout.equip(slot, id, r)?;
        }
        if changed {
            self.item_sockets.retain(|r| r.slot != slot || r.set != set);
            self.unique_rolls.retain(|r| r.slot != slot || r.set != set);
            self.item_grants
                .retain(|r| r.owner.slot != slot || r.owner.set != set);
        }
        self.ordinary_items
            .retain(|record| record.slot != slot || record.set != set);
        Ok(())
    }
    pub fn equip_craft(
        &mut self,
        slot: loadout::Slot,
        document: &Value,
        r: &Catalog<'_>,
    ) -> super::Result<()> {
        let set = equip_scope(slot, self.weapon_view);
        let sources =
            crafting::workbench::VerifiedSources::open(r.root).map_err(|e| e.to_string())?;
        let rec = verified_ordinary(slot, set, document, &sources)?;
        self.equip_base(slot, rec.document["item"]["base"].as_str(), r)?;
        self.item_grants
            .retain(|r| r.owner.slot != slot || r.owner.set != set);
        self.ordinary_items.push(rec);
        self.ordinary_items.sort_by_key(|r| (r.set, r.slot));
        Ok(())
    }
    pub fn items(&self, p: &Path) -> Vec<Value> {
        self.items_for_set(p, self.weapon_view)
    }
    pub fn validate_hand_policy(&self, set: u8, r: &Catalog<'_>) -> super::Result<()> {
        match set {
            1 => self.loadout.validate_hand_policy(r)?,
            2 => {
                if let Some(draft) = &self.swap_gear {
                    draft.validate_hand_policy(r)?
                }
            }
            _ => return Err("Unknown equipment weapon set.".into()),
        }
        Ok(())
    }
    pub fn hand_identities(&self, set: u8) -> [Option<&str>; 2] {
        let d = if set == 2 {
            self.swap_gear.as_ref()
        } else if set == 1 {
            Some(&self.loadout)
        } else {
            None
        };
        [loadout::Slot::MainHand, loadout::Slot::OffHand]
            .map(|slot| d.and_then(|d| d.equipped(slot)))
    }
    pub fn calculation_items(&self, p: &Path) -> Vec<Value> {
        let mut items = self.items(p);
        if !items
            .iter()
            .any(|i| i["slot"] == "main" && i["category"] == "Bows")
        {
            items.retain(|i| !(i["slot"] == "off" && i["category"] == "Quivers"));
        }
        items
    }
    pub fn items_for_set(&self, p: &Path, set: u8) -> Vec<Value> {
        let r = Catalog::new(p);
        loadout::Slot::ALL
            .into_iter()
            .filter_map(|s| {
                let d = if set == 2 && matches!(s, loadout::Slot::MainHand | loadout::Slot::OffHand)
                {
                    self.swap_gear.as_ref()?
                } else {
                    &self.loadout
                };
                let mut view=r.gear_record(s, d.equipped(s)?)?;
                let k=equip_scope(s,set);
                if let Some(record)=self.ordinary_items.iter().find(|r|r.set==k&&r.slot==s) {
                    let source=&record.document["item"];
                    if source["base"].as_str()==d.equipped(s) {
                        view["craft_exact"]=json!(true);
                        view["ilvl"]=source["itemLevel"].clone();
                        view["rarity"]=json!(match source["rarity"].as_str() {
                            Some("magic")=>"Magic",Some("rare")=>"Rare",_=>"Normal"
                        });
                        view["evidence"]=json!("Validated ordinary workbench result for this build. Quality, sockets and unrecorded conditions are not assumed.");
                        view["lines"]=json!(record.rolls.iter().map(|r| {
                            let values=r.stats.iter().map(|(_,n)|n.to_string()).collect::<Vec<_>>().join(", ");
                            format!("{} · exact roll {values}",r.text)
                        }).collect::<Vec<_>>());
                        view["craft_stats"]=json!(record.rolls.iter().flat_map(|r|r.stats.iter().map(move |(k,v)|json!([k,v,r.modifier]))).collect::<Vec<_>>());
                    }
                }
                self.project_unique_rolls(s, k, &r, &mut view);
                self.project_sockets(s, set, &r, &mut view);
                Some(view)
            })
            .collect()
    }
}
#[cfg(test)]
mod crafted_tests {
    use super::*;
    use crafting::workbench::{self as bench, Item, Pool, Rarity, RecordedAffix};
    use loadout::Slot;
    #[test]
    fn exact_craft_is_scoped_restored_and_rechecked_in_backup() {
        let path = catalog::default_release();
        let db = super::super::Store::memory().unwrap();
        let b = db
            .create("Craft QA", "Witch", "Infernalist", false)
            .unwrap();
        let base = "Metadata/Items/Weapons/OneHandWeapons/Sceptres/FourSceptre8";
        let pool = Pool::load(&path, base).unwrap();
        let item = Item::ordinary(
            base,
            84,
            Rarity::Rare,
            vec![RecordedAffix {
                id: "mod:LocalIncreasedSpiritAndMana7".into(),
                rolls: vec![38, 45],
            }],
        );
        let doc = bench::portable::encode(&item, &pool).unwrap();
        let repo = Catalog::new(&path);
        let mut w = Workspace::default();
        w.equip_craft(Slot::OffHand, &doc, &repo).unwrap();
        w.level = Some(60);
        let active = w.items(&path);
        let spirit = |gear: &[Value]| {
            calc::draft_sheet::evaluate(calc::draft_sheet::Input {
                class: [7, 7, 15],
                level: Some(60),
                chosen: [0; 3],
                unassigned: 0,
                ordinary: &[],
                campaign: Default::default(),
                mana_from_one_sixth_of_life: false,
                gear: calc::skill_system::GearContext::from_recorded(gear),
            })
            .unwrap()
        };
        assert_eq!(spirit(&active).known_spirit, 138);
        assert_eq!(spirit(&active).known_mana, Some(345));
        assert_eq!(spirit(&w.items_for_set(&path, 2)).known_spirit, 0);
        let mut banned = doc.clone();
        banned["item"]["explicits"][0]["rolls"][0] = 67.into();
        let before = w.clone();
        assert!(w.equip_craft(Slot::OffHand, &banned, &repo).is_err());
        assert_eq!(w, before);
        assert!(w.equip_craft(Slot::Helmet, &doc, &repo).is_err());
        assert_eq!(w, before);
        let rev = db.save_workspace(b.id, 0, &w, &path).unwrap();
        let bytes = db.export_backup(b.id).unwrap();
        let copy = db.import_backup_at(&bytes, &path).unwrap();
        assert!(copy.id != b.id);
        assert_eq!(db.load_workspace(copy.id, &path).unwrap().unwrap().1, w);
        w.equip_base(Slot::OffHand, Some(base), &repo).unwrap();
        assert_eq!(spirit(&w.items(&path)).known_spirit, 100);
        assert!(w.ordinary_items.is_empty());
        db.save_workspace(b.id, rev, &w, &path).unwrap();
        assert_eq!(
            spirit(
                &db.load_workspace(copy.id, &path)
                    .unwrap()
                    .unwrap()
                    .1
                    .items(&path)
            )
            .known_spirit,
            138
        );
        let mut forged = before.to_json();
        forged["ordinary_items"][0]["set"] = 2.into();
        assert!(Workspace::from_json(&forged, &path).is_err());
    }
}

fn verified_ordinary(
    slot: loadout::Slot,
    set: u8,
    doc: &Value,
    sources: &crafting::workbench::VerifiedSources<'_>,
) -> super::Result<EquippedOrdinary> {
    use crafting::workbench::portable;
    let (item, pool) = portable::validate_from(doc, sources).map_err(|e| e.to_string())?;
    let rolls = portable::rows(&item, &pool).map_err(|e| e.to_string())?;
    let document = portable::encode(&item, &pool).map_err(|e| e.to_string())?;
    Ok(EquippedOrdinary {
        slot,
        set,
        document,
        rolls,
    })
}
