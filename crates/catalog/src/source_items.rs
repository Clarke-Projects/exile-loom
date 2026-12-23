//! Version-independent item, affix and crafting-pool source projection.
//! A unique identity/flavour record is not an authoritative modifier template.
use crate::Module;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::collections::{BTreeMap, BTreeSet};

#[derive(Debug)]
pub struct ItemRow {
    pub id: String,
    pub name: String,
    pub module: Module,
    pub category: String,
    pub detail: Value,
    pub icon_dds_file: Option<String>,
}
#[derive(Debug)]
pub struct PoolMember {
    pub pool_id: String,
    pub mod_id: String,
    pub generation: String,
    pub family: String,
    pub required_level: u64,
}
#[derive(Debug, Default)]
pub struct SourceItems {
    pub rows: BTreeMap<String, ItemRow>,
    pub base_pool: BTreeMap<String, String>,
    pub pool_members: Vec<PoolMember>,
    pub unique_identities: usize,
}
fn object<'a>(v: &'a Value, what: &str) -> Result<&'a serde_json::Map<String, Value>, String> {
    v.as_object()
        .ok_or_else(|| format!("{what} is not a source object."))
}
fn text<'a>(v: &'a Value, what: &str) -> Result<&'a str, String> {
    v.as_str()
        .ok_or_else(|| format!("{what} is not a source string."))
}
fn value_or(v: &Value, key: &str, default: Value) -> Value {
    v.get(key)
        .filter(|v| !v.is_null())
        .cloned()
        .unwrap_or(default)
}
fn clean(s: &str) -> String {
    let mut out = String::new();
    let mut tail = s;
    while let Some((before, rest)) = tail.split_once('[') {
        out.push_str(before);
        if let Some((tag, after)) = rest.split_once(']') {
            out.push_str(tag.rsplit('|').next().unwrap_or(tag));
            tail = after;
        } else {
            out.push('[');
            out.push_str(rest);
            return out;
        }
    }
    out.push_str(tail);
    out
}
fn title_words(s: &str) -> String {
    s.split('_')
        .map(|w| {
            let mut ch = w.chars();
            match ch.next() {
                None => String::new(),
                Some(c) => c.to_uppercase().collect::<String>() + ch.as_str(),
            }
        })
        .collect::<Vec<_>>()
        .join(" ")
}

/// A deterministic stable ID from exact source class+tag group; previous
/// snapshots retain their historical pool IDs. Never use iteration position.
fn pool_id(class: &str, tags: &str) -> String {
    let mut h = Sha256::new();
    h.update(b"exile-loom-source-pool-v1\0");
    h.update(class.as_bytes());
    h.update(b"\0");
    h.update(tags.as_bytes());
    format!("pool:{:x}", h.finalize())
}
pub struct Inputs<'a> {
    pub bases: &'a Value,
    pub classes: &'a Value,
    pub gems: &'a Value,
    pub mods: &'a Value,
    pub pools: &'a Value,
    pub augments: &'a Value,
    pub uniques: &'a Value,
    pub unique_details: &'a Value,
}
pub fn normalize(i: Inputs<'_>) -> Result<SourceItems, String> {
    let bases = object(i.bases, "base items")?;
    let classes = object(i.classes, "item classes")?;
    let gems = object(i.gems, "gems")?;
    let mods = object(i.mods, "modifiers")?;
    let augments = object(i.augments, "augments")?;
    let mut out = SourceItems::default();
    for (class, groups) in object(i.pools, "modifier pool groups")? {
        for (tags, record) in object(groups, "tag groups")? {
            let id = pool_id(class, tags);
            let mut rows = vec![];
            let mut identities = BTreeSet::new();
            for (generation, families) in object(&record["mods"], "pool modifier generations")? {
                for (family, entries) in object(families, "pool family entries")? {
                    for (mod_id, level) in object(entries, "pool modifier IDs")? {
                        if !mods.contains_key(mod_id) || !identities.insert((mod_id, generation)) {
                            return Err(format!(
                                "Missing or duplicate exact modifier {mod_id} in a source pool."
                            ));
                        }
                        let required_level = level
                            .as_u64()
                            .ok_or("Invalid pool item-level requirement.")?;
                        rows.push(PoolMember {
                            pool_id: id.clone(),
                            mod_id: format!("mod:{mod_id}"),
                            generation: generation.clone(),
                            family: family.clone(),
                            required_level,
                        });
                    }
                }
            }
            if rows.is_empty() {
                continue;
            }
            for base in record["bases"]
                .as_array()
                .ok_or("Missing source pool base IDs.")?
            {
                let base = text(base, "pool base ID")?;
                if !bases.contains_key(base)
                    || gems.contains_key(base)
                    || out.base_pool.insert(base.into(), id.clone()).is_some()
                {
                    return Err(format!(
                        "Unknown, gem, or multiply mapped pool base {base}."
                    ));
                }
            }
            out.pool_members.extend(rows);
        }
    }
    for (id, b) in bases {
        if gems.contains_key(id) {
            continue;
        }
        let name = text(&b["name"], "base item name")?;
        if name.is_empty() {
            continue;
        } // Unnamed internal records have no item identity.
        let class = text(&b["item_class"], "base item class")?;
        let class_row = classes
            .get(class)
            .ok_or_else(|| format!("Unknown item class {class}."))?;
        let category = class_row["name"]
            .as_str()
            .filter(|n| !n.is_empty())
            .unwrap_or(class);
        let state = text(&b["release_state"], "base release state")?;
        let module = if matches!(class, "HiddenItem" | "InstanceLocalItem" | "HeistObjective")
            || !matches!(state, "released" | "unique_only")
            || class.contains("Gem")
        {
            Module::Other
        } else if augments.contains_key(id) {
            Module::Augments
        } else {
            Module::Bases
        };
        let mut d = json!({"sourceItemSchema":1,"sourceClass":class,"state":state,"requirements":value_or(b,"requirements",json!({})),"dropLevel":b["drop_level"],"properties":value_or(b,"properties",json!({})),"tags":value_or(b,"tags",json!([])),"size":[b["inventory_width"],b["inventory_height"]],"implicits":value_or(b,"implicits",json!([])),"grants":value_or(b,"skills_granted",json!([]))});
        if let Some(pool) = out.base_pool.get(id) {
            d["pool"] = json!(pool);
        }
        if let Some(augment) = augments.get(id) {
            d["augment"] = augment.clone();
        }
        if let Some(implicit) = b.get("implicit_text") {
            d["implicitText"] = implicit.clone();
        }
        out.rows.insert(
            id.clone(),
            ItemRow {
                id: id.clone(),
                name: name.into(),
                module,
                category: category.into(),
                detail: d,
                icon_dds_file: b["visual_identity"]["dds_file"].as_str().map(str::to_owned),
            },
        );
    }
    for (id, m) in mods {
        let generation = text(&m["generation_type"], "modifier generation")?;
        let lines = clean(m["text"].as_str().unwrap_or(""));
        let name = lines
            .lines()
            .next()
            .filter(|s| !s.is_empty())
            .or_else(|| m["name"].as_str().filter(|s| !s.is_empty()))
            .unwrap_or(id);
        let module = match generation {
            "prefix" => Module::Prefixes,
            "suffix" => Module::Suffixes,
            _ => Module::Specials,
        };
        let key = format!("mod:{id}");
        let d = json!({"affix":m["name"],"generation":generation,"domain":m["domain"],"itemLevel":m["required_level"],"groups":value_or(m,"groups",json!([])),"stats":value_or(m,"stats",json!([])),"text":lines,"tags":value_or(m,"implicit_tags",json!([])),"weights":value_or(m,"spawn_weights",json!([])),"generationWeights":value_or(m,"generation_weights",json!([])),"grantedEffects":value_or(m,"grants_effects",json!([]))});
        if out
            .rows
            .insert(
                key.clone(),
                ItemRow {
                    id: key,
                    name: name.into(),
                    module,
                    category: title_words(generation),
                    detail: d,
                    icon_dds_file: None,
                },
            )
            .is_some()
        {
            return Err("Duplicate modifier row identity.".into());
        }
    }
    let details = object(i.unique_details, "unique details")?;
    for (id, u) in object(i.uniques, "unique identities")? {
        if u["is_alternate_art"] == true {
            continue;
        }
        let name = text(&u["name"], "unique name")?;
        let class = text(&u["item_class"], "unique class")?;
        let info = details
            .get(id)
            .ok_or_else(|| format!("Missing unique details for {id}."))?;
        if info["name"] != name {
            return Err(format!("Unique identity mismatch {id}."));
        }
        let category = classes
            .get(class)
            .and_then(|c| c["name"].as_str())
            .filter(|n| !n.is_empty())
            .unwrap_or(class);
        let row_id = format!("unique:{id}");
        let d = json!({"sourceId":u["id"],"visualId":u["visual_identity"]["id"],"sourceDetails":info,"sourceUniqueTemplateSchema":1,"templates":[],"modifierTemplateState":"unverified in this source; unique modifiers require an exact current source"});
        if out
            .rows
            .insert(
                row_id.clone(),
                ItemRow {
                    id: row_id,
                    name: name.into(),
                    module: Module::Uniques,
                    category: category.into(),
                    detail: d,
                    icon_dds_file: u["visual_identity"]["dds_file"].as_str().map(str::to_owned),
                },
            )
            .is_some()
        {
            return Err("Duplicate unique identity.".into());
        }
        out.unique_identities += 1;
    }
    for (base, pool) in &out.base_pool {
        if !out.rows.contains_key(base) || !out.pool_members.iter().any(|r| &r.pool_id == pool) {
            return Err("Unresolved base/pool reference.".into());
        }
    }
    Ok(out)
}

/// Correlate independently acquired current unique display cards with the
/// exact game identity inventory. A broad source unique class is narrowed
/// only by a matching current base name and the exact supported class family.
fn compatible_unique_class(unique: &str, base: &str) -> bool {
    unique == base
        || matches!(
            (unique, base),
            ("Sword", "One Hand Sword" | "Two Hand Sword")
                | ("Mace", "One Hand Mace" | "Two Hand Mace")
                | ("Axe", "One Hand Axe" | "Two Hand Axe")
                | ("Flask", "LifeFlask" | "ManaFlask")
                | ("Charm", "UtilityFlask")
                | ("Focii", "Focus")
                | (
                    "Shield",
                    "TowerShield" | "Buckler" | "Targe" | "CrestShield"
                )
        )
}

pub fn apply_unique_references(
    items: &mut SourceItems,
    cards: &Value,
    reference_sha: &str,
) -> Result<Value, String> {
    if reference_sha.len() != 64
        || !reference_sha
            .bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
    {
        return Err("Missing unique reference document identity.".into());
    }
    let cards = cards.as_array().ok_or("Malformed current unique cards.")?;
    let mut matches = BTreeMap::new();
    let mut ignored = vec![];
    for card in cards {
        let name = text(&card["name"], "reference unique name")?;
        let base = text(&card["base"], "reference base name")?;
        let source = text(&card["source"], "reference source")?;
        if !source.starts_with("https://poe2db.tw/us/")
            || !card["explicit"].is_array()
            || !card["implicit"].is_array()
        {
            return Err("Invalid current unique source template.".into());
        }
        let mut candidates = items
            .rows
            .values()
            .filter(|r| r.module == Module::Uniques && r.name == name)
            .collect::<Vec<_>>();
        if candidates.len() > 1 {
            candidates.retain(|r| {
                card["visual"]
                    .as_str()
                    .zip(r.icon_dds_file.as_deref())
                    .is_some_and(|(a, b)| a.eq_ignore_ascii_case(b))
            });
        }
        let [unique] = candidates.as_slice() else {
            ignored.push(name.to_owned());
            continue;
        };
        let class = unique.detail["sourceDetails"]["item_class"]
            .as_str()
            .ok_or("Missing source unique item class.")?;
        let bases = items
            .rows
            .values()
            .filter(|r| {
                r.module == Module::Bases
                    && r.name == base
                    && compatible_unique_class(
                        class,
                        r.detail["sourceClass"].as_str().unwrap_or(""),
                    )
            })
            .collect::<Vec<_>>();
        if bases.is_empty() {
            ignored.push(name.to_owned());
            continue;
        }
        let base_id = if let [one] = bases.as_slice() {
            Some(one.id.clone())
        } else {
            None
        };
        let category = if let [one] = bases.as_slice() {
            Some(one.category.clone())
        } else {
            None
        };
        let mut lines = card["implicit"].as_array().unwrap().clone();
        lines.extend(card["explicit"].as_array().unwrap().iter().cloned());
        if lines.is_empty()
            || lines
                .iter()
                .any(|l| !l.as_str().is_some_and(|s| !s.trim().is_empty()))
        {
            return Err("Malformed unique reference modifier lines.".into());
        }
        let current = json!({"base":base,"variant":1,"implicit":card["implicit"],"explicit":card["explicit"],"overridesBaseImplicit":card["implicit"].as_array().is_some_and(|v|!v.is_empty()),"source":source,"sourceBaseId":base_id,"referenceAvailability":card["availability"]});
        let template = json!({"base":base,"lines":lines,"source":source});
        let visual = card["visual"]
            .as_str()
            .zip(unique.icon_dds_file.as_deref())
            .is_some_and(|(a, b)| a.eq_ignore_ascii_case(b));
        if matches
            .insert(unique.id.clone(), (current, template, category, visual))
            .is_some()
        {
            return Err("Duplicate unique reference identity.".into());
        }
    }
    let mut exact_bases = 0;
    for (id, (current, template, category, visual)) in &matches {
        let r = items
            .rows
            .get_mut(id)
            .ok_or("Missing correlated unique identity.")?;
        r.detail["currentTemplate"] = current.clone();
        r.detail["templates"] = json!([template]);
        r.detail["referenceSourceSha256"] = json!(reference_sha);
        r.detail["referenceVisualMatches"] = json!(visual);
        r.detail["modifierTemplateState"] =
            json!("current external reference; modifier rolls are not inferred");
        if let Some(category) = category {
            r.category = category.clone();
            exact_bases += 1;
        }
    }
    let unresolved = items
        .rows
        .values()
        .filter(|r| r.module == Module::Uniques && !matches.contains_key(&r.id))
        .map(|r| json!({"id":r.id,"name":r.name}))
        .collect::<Vec<_>>();
    Ok(
        json!({"reference_sha256":reference_sha,"cards":cards.len(),"matched_templates":matches.len(),"exact_base_identities":exact_bases,"unresolved_unique_identities":unresolved,"unmatched_cards":ignored}),
    )
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    #[ignore = "requires validated new source normalization input files"]
    fn actual_item_affix_pool_ids_match_new_game_data() {
        let root = std::env::var("EXILE_VERIFIED_SOURCE_INPUTS").unwrap();
        let p = std::path::Path::new(&root);
        let load = |name: &str| {
            serde_json::from_slice::<Value>(&std::fs::read(p.join(format!("rep-{name}"))).unwrap())
                .unwrap()
        };
        let b = load("base_items.json");
        let c = load("item_classes.json");
        let g = load("skill_gems.min.json");
        let m = load("mods.min.json");
        let pools = load("mods_by_base.min.json");
        let a = load("augments.min.json");
        let u = load("uniques.min.json");
        // The extra verified source table was captured from the same
        // manifest, not from stale PoB unique templates.
        let d = load("unique_details.min.json");
        let mut o = normalize(Inputs {
            bases: &b,
            classes: &c,
            gems: &g,
            mods: &m,
            pools: &pools,
            augments: &a,
            uniques: &u,
            unique_details: &d,
        })
        .unwrap();
        let amulet = &o.rows["Metadata/Items/Amulets/FourAmuletVampire1"];
        assert_eq!(amulet.name, "Enriched Crimson Amulet");
        assert_eq!(o.pool_members.len(), 104641);
        assert!(o.rows["unique:493"].detail["currentTemplate"].is_null());
        if let Some(path) = std::env::var_os("EXILE_VERIFIED_UNIQUE_CARDS") {
            let cards = serde_json::from_slice::<Value>(&std::fs::read(path).unwrap()).unwrap();
            let coverage = apply_unique_references(&mut o, &cards, &"a".repeat(64)).unwrap();
            println!("Current unique templates: {coverage}");
            assert!(coverage["matched_templates"].as_u64().unwrap() > 485);
            let bite = o.rows.values().find(|r| r.name == "Winter's Bite").unwrap();
            assert!(
                bite.detail["currentTemplate"]["explicit"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .any(|v| v.as_str().unwrap().contains("no more than once per enemy"))
            );
            assert!(o.rows["unique:517"].detail["currentTemplate"]["sourceBaseId"].is_string());
        }

        println!(
            "{} projected rows, {} exact base-pool links, {} unique identities; unique modifiers separately unresolved",
            o.rows.len(),
            o.base_pool.len(),
            o.unique_identities
        );
    }
}
