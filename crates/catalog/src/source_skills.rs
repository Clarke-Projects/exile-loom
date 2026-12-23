//! Version-independent projection of checked gem/skill source tables into
//! Exile Loom's typed catalog record shape. No patch note names are used
//! for identity; all grants resolve by exact source ID.
use crate::Module;
use serde_json::{Map, Value, json};
use std::collections::{BTreeMap, BTreeSet};

#[derive(Clone, Debug)]
pub struct SourceGem {
    pub id: String,
    pub name: String,
    pub category: String,
    pub module: Module,
    pub kind: &'static str,
    pub detail: Value,
    pub icon_dds_file: Option<String>,
}

fn obj<'a>(v: &'a Value, field: &str) -> Result<&'a Map<String, Value>, String> {
    v.as_object()
        .ok_or_else(|| format!("{field} is not an object."))
}
fn array<'a>(v: &'a Value, field: &str) -> Result<&'a [Value], String> {
    v.as_array()
        .map(Vec::as_slice)
        .ok_or_else(|| format!("{field} is not an array."))
}
fn text<'a>(v: &'a Value, field: &str) -> Result<&'a str, String> {
    v.as_str()
        .filter(|s| !s.is_empty())
        .ok_or_else(|| format!("Missing {field}."))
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
fn optional_object<'a>(
    v: &'a Value,
    field: &str,
) -> Result<Option<&'a Map<String, Value>>, String> {
    if v.is_null() {
        Ok(None)
    } else {
        obj(v, field).map(Some)
    }
}
fn ordered_lines(v: &Value, order: Option<&[Value]>) -> Result<Vec<String>, String> {
    let Some(m) = optional_object(&v["stat_text"], "stat text")? else {
        return Ok(vec![]);
    };
    let mut seen = BTreeSet::new();
    let mut result = Vec::new();
    if let Some(order) = order {
        for k in order {
            let k = text(k, "tooltip stat ID")?;
            if let Some(v) = m.get(k)
                && seen.insert(k)
            {
                let t = v.as_str().ok_or("Invalid translated stat text.")?;
                if !t.is_empty() {
                    result.push(clean(t));
                }
            }
        }
    }
    for (k, v) in m {
        if seen.insert(k) {
            let t = v.as_str().ok_or("Invalid translated stat text.")?;
            if !t.is_empty() {
                result.push(clean(t));
            }
        }
    }
    Ok(result)
}
fn copy_nonempty(to: &mut Map<String, Value>, name: &str, value: &Value) {
    if !value.is_null()
        && !value.as_array().is_some_and(Vec::is_empty)
        && !value.as_object().is_some_and(Map::is_empty)
    {
        to.insert(name.into(), value.clone());
    }
}

/// Extract exact resolved stat values without interpolation or guessing
/// positional identity. Rank overrides with their own ID are authoritative;
/// unnamed values require the verified same-length static vector.
fn source_stat_values(set: &Value, rank: &Value) -> Result<Value, String> {
    let base = set["static"]["stats"]
        .as_array()
        .map(Vec::as_slice)
        .unwrap_or(&[]);
    let values = rank["stats"].as_array().map(Vec::as_slice).unwrap_or(&[]);
    let mut result = Map::new();
    for (index, row) in base.iter().enumerate() {
        let override_row = (values.len() == base.len())
            .then(|| values.get(index))
            .flatten()
            .filter(|v| !v.is_null());
        let Some(id) = row["id"].as_str() else {
            continue;
        };
        let chosen = match override_row {
            Some(v) if v["id"].as_str().is_none_or(|s| s == id) => v.get("value"),
            Some(_) => None,
            None if matches!(row["type"].as_str(), Some("constant" | "implicit")) => {
                row.get("value")
            }
            None => None,
        };
        if let Some(value) = chosen.and_then(Value::as_i64)
            && result.insert(id.into(), json!(value)).is_some()
        {
            return Err("Duplicate exact stat ID in source stat set.".into());
        }
    }
    for (index, row) in values.iter().enumerate().filter(|(_, r)| !r.is_null()) {
        if row.get("id").is_none() {
            if values.len() != base.len()
                || base.get(index).and_then(|v| v["id"].as_str()).is_none()
            {
                return Err("Ambiguous positional rank stat in source.".into());
            }
            continue;
        }
        let id = text(&row["id"], "rank stat ID")?;
        let amount = row["value"]
            .as_i64()
            .ok_or("Missing exact rank stat value.")?;
        if let Some(old) = result.insert(id.into(), json!(amount))
            && old != json!(amount)
        {
            return Err("Conflicting exact rank stat identity.".into());
        }
    }
    Ok(Value::Object(result))
}

pub fn normalize_action(id: &str, skills: &Value) -> Result<Value, String> {
    let source = obj(skills, "skill table")?
        .get(id)
        .ok_or_else(|| format!("Missing granted action {id}."))?;
    let data = obj(source, "skill action")?;
    let active = source.get("active_skill").unwrap_or(&Value::Null);
    let mut out = Map::new();
    out.insert("id".into(), json!(id));
    for (key, value) in [
        ("name", &active["display_name"]),
        ("types", &active["types"]),
        ("weapons", &active["weapon_restrictions"]),
        ("castMs", &source["cast_time"]),
        ("supportRules", &source["support_gem"]),
    ] {
        copy_nonempty(&mut out, key, value);
    }
    if let Some(attrs) = optional_object(&source["static"], "static action fields")? {
        let checked = attrs
            .iter()
            .filter(|(_, v)| v.is_number() || v.is_string() || v.is_boolean() || v.is_object())
            .map(|(k, v)| (k.clone(), v.clone()))
            .collect::<Map<_, _>>();
        copy_nonempty(&mut out, "static", &Value::Object(checked));
    }
    let per = optional_object(&source["per_level"], "action per-level table")?;
    if source["is_support"] == true {
        // The source exporter omits the neutral multiplier. A future
        // rank-varying multiplier is explicit unresolved evidence, not 100%.
        let multiplier = if per.is_some_and(|p| {
            p.values()
                .any(|r| r.get("reservation_multiplier").is_some())
        }) {
            Value::Null
        } else {
            source["static"]
                .get("reservation_multiplier")
                .cloned()
                .unwrap_or(json!(100))
        };
        if !multiplier.is_null() && !multiplier.as_u64().is_some_and(|v| v > 0 && v <= 1000) {
            return Err(format!("Invalid support reservation multiplier for {id}."));
        }
        out.insert("sourceReservationMultiplier".into(), multiplier);
    }

    let sets = data
        .get("stat_sets")
        .map(|v| array(v, "stat sets"))
        .transpose()?
        .unwrap_or(&[]);
    let mut ranks = BTreeSet::new();
    if let Some(p) = per {
        for key in p.keys() {
            ranks.insert(
                key.parse::<u32>()
                    .map_err(|_| format!("Invalid action rank {key}."))?,
            );
        }
    }
    let mut always = vec![];
    let mut labels = vec![];
    for set in sets {
        let sid = text(&set["id"], "stat set ID")?;
        let label = set["label"]
            .as_str()
            .or_else(|| {
                set["label"]
                    .as_array()
                    .and_then(|a| a.first())
                    .and_then(Value::as_str)
            })
            .unwrap_or(sid);
        let order = set["static"]["tooltip_order"].as_array().map(Vec::as_slice);
        for line in ordered_lines(&set["static"], order)? {
            if !always.contains(&line) {
                always.push(line);
            }
        }
        let levels = optional_object(&set["per_level"], "stat-set per-level table")?;
        if let Some(p) = levels {
            for key in p.keys() {
                ranks.insert(
                    key.parse::<u32>()
                        .map_err(|_| format!("Invalid stat-set rank {key}."))?,
                );
            }
        }
        labels.push((sid, label, set, levels, order));
    }
    copy_nonempty(&mut out, "always", &json!(always));
    let rank_fields = [
        "costs",
        "reservation",
        "reservations",
        "level_requirement",
        "required_level",
        "cooldown",
        "cooldown_ms",
        "crit_chance",
        "stored_uses",
        "attack_speed",
        "damage_effectiveness",
        "cost_multiplier",
        "attack_speed_multiplier",
        "attack_time",
    ];
    let mut levels = Map::new();
    for rank in ranks {
        let key = rank.to_string();
        let mut row = Map::new();
        if let Some(v) = per.and_then(|p| p.get(&key)) {
            let p = obj(v, "action rank fields")?;
            for field in rank_fields {
                if let Some(value) = p.get(field) {
                    row.insert(field.into(), value.clone());
                }
            }
        }
        let mut sections = vec![];
        for (sid, label, set, section, order) in &labels {
            if let Some(v) = section.and_then(|p| p.get(&key)) {
                let lines = ordered_lines(v, *order)?;
                let stats = source_stat_values(set, v)?;
                let crit = v
                    .get("crit_chance")
                    .unwrap_or(&set["static"]["crit_chance"])
                    .as_u64()
                    .filter(|n| *n <= 10_000)
                    .map(|n| n as f64 / 100.);
                let weapon = v
                    .get("damage_multiplier")
                    .unwrap_or(&set["static"]["damage_multiplier"])
                    .as_u64();
                sections.push(json!({"set":label,"lines":lines,"sourceStatSetId":sid,"sourceStats":stats,"sourceCritPct":crit,"sourceWeaponDamagePercent":weapon}));
            }
        }
        if !sections.is_empty() {
            row.insert("effects".into(), json!(sections));
        }
        if !row.is_empty() {
            levels.insert(key, Value::Object(row));
        }
    }
    copy_nonempty(&mut out, "levels", &Value::Object(levels));
    Ok(Value::Object(out))
}

/// Normalize every source gem, keeping unavailable/internal identities in the
/// reference module. This never borrows prior rank curves or fabricated data.
pub fn normalize_gems(gems: &Value, skills: &Value) -> Result<BTreeMap<String, SourceGem>, String> {
    let mut result = BTreeMap::new();
    for (id, g) in obj(gems, "skill gems table")? {
        let base = &g["base_item"];
        if base["id"] != *id {
            return Err(format!("Gem base identity mismatch: {id}."));
        }
        let name = text(&base["display_name"], "gem display name")?;
        let state = text(&base["release_state"], "gem release state")?;
        let ty = text(&g["gem_type"], "gem type")?;
        let (mut module, mut kind, default_category) = match ty {
            "active" => (Module::Skills, "Skills", "Active"),
            "spirit" => (Module::Skills, "Spirit gems", "Spirit"),
            "support" => (Module::Supports, "Supports", "Support"),
            _ => {
                return Err(format!(
                    "Unknown gem type {ty}; a reviewed schema adapter is required."
                ));
            }
        };
        if !matches!(state, "released" | "unique_only")
            || name.starts_with("[DNT")
            || matches!(name, "Coming Soon" | "Removed Skill")
        {
            module = Module::Other;
            kind = "Reference data";
        }
        let category = if g["is_lineage"] == true {
            "Lineage support"
        } else {
            default_category
        };
        let grants = array(&g["grants_skills"], "gem grants")?;
        if grants.is_empty() {
            return Err(format!("Gem {id} has no granted effects."));
        }
        let mut seen = BTreeSet::new();
        let mut effects = vec![];
        for grant in grants {
            let action = text(grant, "granted skill ID")?;
            if !seen.insert(action) {
                return Err(format!("Duplicate granted action for {id}."));
            }
            effects.push(normalize_action(action, skills)?);
        }
        let requirements = obj(&g["requirements"], "gem equip requirements")?;
        for (rank, row) in requirements {
            let rank: u64 = rank.parse().map_err(|_| "Invalid requirement rank.")?;
            if rank == 0
                || !row["level"].as_u64().is_some_and(|n| n <= 100)
                || obj(row, "gem requirement row")?.iter().any(|(key, value)| {
                    !matches!(
                        key.as_str(),
                        "level" | "strength" | "dexterity" | "intelligence"
                    ) || !value.as_u64().is_some_and(|n| n <= u8::MAX.into())
                })
            {
                return Err(format!("Invalid gem requirements for {id} rank {rank}."));
            }
        }
        let row = SourceGem {
            id: id.clone(),
            name: name.into(),
            module,
            kind,
            category: category.into(),
            detail: json!({"state":state,"tier":g["crafting_level"],"cutting":g.get("crafting_types").cloned().unwrap_or(json!([])),"tags":g.get("tags").cloned().unwrap_or(json!([])),"weights":g.get("requirement_weights").cloned().unwrap_or(json!({})),"sourceRequirements":requirements,"sourceMaxLevel":g["max_level"],"effects":effects,"recommended":g.get("recommended_supports").cloned().unwrap_or(json!([]))}),
            icon_dds_file: g["icon_dds_file"].as_str().map(str::to_owned),
        };
        result.insert(id.clone(), row);
    }
    if result.is_empty() {
        return Err("No normalized skill gems.".into());
    }
    Ok(result)
}

/// Persist the deterministic candidate rows with their source receipt. This
/// is an immutable staging artifact, not a catalog snapshot or Apply token.
pub fn stage_projection(
    target: &std::path::Path,
    version: &str,
    source_sha256: &str,
    rows: &BTreeMap<String, SourceGem>,
) -> Result<usize, String> {
    use std::io::Write;
    if rows.is_empty()
        || source_sha256.len() != 64
        || !source_sha256.bytes().all(|x| x.is_ascii_hexdigit())
    {
        return Err("Missing exact normalized skill source receipt.".into());
    }
    let data = json!({"schema":1,"version":version,"source_sha256":source_sha256,"scope":"normalized skill gem source only; not a complete catalog","rows":rows.values().map(|r|json!({"id":r.id,"name":r.name,"kind":r.kind,"category":r.category,"module":r.module.file(),"detail":r.detail,"icon_dds_file":r.icon_dds_file})).collect::<Vec<_>>()});
    let raw = serde_json::to_vec(&data).map_err(|e| e.to_string())?;
    if target.exists() {
        let meta = std::fs::symlink_metadata(target).map_err(|e| e.to_string())?;
        if !meta.is_file()
            || meta.len() != raw.len() as u64
            || std::fs::read(target).map_err(|e| e.to_string())? != raw
        {
            return Err("Existing skill projection differs from source receipt.".into());
        }
        return Ok(rows.len());
    }
    let dir = target
        .parent()
        .ok_or("Missing staged projection directory.")?;
    let tmp = dir.join(format!(".skill-projection-{}.tmp", std::process::id()));
    let mut f = std::fs::OpenOptions::new()
        .create_new(true)
        .write(true)
        .open(&tmp)
        .map_err(|e| e.to_string())?;
    let write = (|| {
        f.write_all(&raw)?;
        f.sync_all()?;
        std::fs::hard_link(&tmp, target)
    })();
    let _ = std::fs::remove_file(&tmp);
    write.map_err(|e| e.to_string())?;
    Ok(rows.len())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn exact_rank_stat_identity_and_labels_are_preserved() {
        let skills = json!({"a":{"active_skill":{"types":["Spell"]},"cast_time":1000,"stat_sets":[{"id":"a","label":"Projectile","static":{"crit_chance":1200,"stats":[{"id":"spell_minimum_base_cold_damage","type":"float"},{"id":"spell_maximum_base_cold_damage","type":"float"},{"id":"is_area_damage","type":"implicit","value":1}]},"per_level":{"20":{"stats":[{"value":100},{"value":150},null],"stat_text":{"cold":"Deals 100 to 150 Cold Damage"}}}}]}});
        let action = normalize_action("a", &skills).unwrap();
        let rank = &action["levels"]["20"]["effects"][0];
        assert_eq!(rank["set"], "Projectile");
        assert_eq!(rank["sourceStatSetId"], "a");
        assert_eq!(rank["sourceCritPct"], 12.0);
        assert_eq!(rank["sourceStats"]["spell_minimum_base_cold_damage"], 100);
        assert_eq!(rank["sourceStats"]["is_area_damage"], 1);
    }
    #[test]
    fn exact_action_ids_and_rank_data_are_required() {
        let g = json!({"g":{"base_item":{"id":"g","display_name":"Example","release_state":"released"},"gem_type":"active","grants_skills":["a"],"requirements":{"20":{"level":90,"strength":86,"intelligence":86}},"max_level":20}});
        let s = json!({"a":{"active_skill":{"types":["Spell"]},"cast_time":700,"per_level":{"20":{"costs":{"Mana":15}}},"stat_sets":[{"id":"a","static":{"stat_text":{"one":"[Curse] test"},"tooltip_order":["one"]},"per_level":{"20":{"stat_text":{"two":"5 [Fire] Damage"}}}}]}});
        let rows = normalize_gems(&g, &s).unwrap();
        let a = &rows["g"].detail["effects"][0];
        assert_eq!(a["id"], "a");
        assert_eq!(a["castMs"], 700);
        assert_eq!(a["always"][0], "Curse test");
        assert_eq!(a["levels"]["20"]["costs"]["Mana"], 15);
        assert_eq!(a["levels"]["20"]["effects"][0]["lines"][0], "5 Fire Damage");
        assert!(normalize_gems(&g, &json!({})).is_err());
    }
    #[test]
    #[ignore = "requires validated new source normalization input files"]
    fn actual_patch_gems_are_projected_from_exact_grant_ids() {
        let root = std::env::var("EXILE_VERIFIED_SOURCE_INPUTS").unwrap();
        let p = std::path::Path::new(&root);
        let g: Value =
            serde_json::from_slice(&std::fs::read(p.join("rep-skill_gems.min.json")).unwrap())
                .unwrap();
        let s: Value =
            serde_json::from_slice(&std::fs::read(p.join("rep-skills.min.json")).unwrap()).unwrap();
        let rows = normalize_gems(&g, &s).unwrap();
        assert_eq!(rows.len(), 1494);
        let toxic = &rows["Metadata/Items/Gem/SupportGemToxicResidue"];
        assert_eq!(toxic.name, "Toxic Residue");
        assert_eq!(
            toxic.detail["effects"][0]["id"],
            "SupportToxicResiduePlayer"
        );
        assert_eq!(toxic.detail["effects"][0]["static"]["cost_multiplier"], 120);
        let v = &rows["Metadata/Items/Gems/SkillGemVulnerability"].detail["effects"][0];
        assert_eq!(v["levels"]["20"]["costs"]["Mana"], 178);
        println!("{} exact source gem rows", rows.len());
    }
}
