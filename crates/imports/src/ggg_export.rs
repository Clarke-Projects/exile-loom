//! P1a: export a parsed GGG reference build back to the OFFICIAL .build shape
//! (GGG developer docs, Build Planner, format "Version 1 (Experimental)").
//!
//! Source ids only — catalog resolutions, warnings and the reference-persistence
//! fields of `to_json` are NOT part of the official format and stay out. The
//! reference stance is preserved: exported gear text is reference text, never
//! calculator input or executable markup.
use serde_json::{Value, json};

use crate::{EquipmentNote, Gem, ImportError, LevelInterval, Passive, ReferenceBuild, Skill};

/// Official spec: entries may be a bare id string OR an object; collapse to a
/// string when no optional field is present (matches the doc example's style).
/// Structural round-trip only — byte-identical re-export is not promised.
fn gem_entry(g: &Gem) -> Value {
    if g.level_interval.is_none() && g.additional_text.is_none() {
        return json!(g.source_id);
    }
    let mut o = json!({"id": g.source_id});
    if let Some(LevelInterval(lo, hi)) = g.level_interval {
        o["level_interval"] = json!([lo, hi]);
    }
    if let Some(t) = &g.additional_text {
        o["additional_text"] = json!(t);
    }
    o
}

fn passive_entry(p: &Passive) -> Value {
    if p.level_interval.is_none() && p.additional_text.is_none() && p.weapon_set.is_none() {
        return json!(p.source_id);
    }
    let mut o = json!({"id": p.source_id});
    if let Some(LevelInterval(lo, hi)) = p.level_interval {
        o["level_interval"] = json!([lo, hi]);
    }
    if let Some(w) = p.weapon_set {
        o["weapon_set"] = json!(w);
    }
    if let Some(t) = &p.additional_text {
        o["additional_text"] = json!(t);
    }
    o
}

fn skill_entry(s: &Skill) -> Value {
    let mut o = json!({"id": s.gem.source_id});
    if let Some(LevelInterval(lo, hi)) = s.gem.level_interval {
        o["level_interval"] = json!([lo, hi]);
    }
    if let Some(t) = &s.gem.additional_text {
        o["additional_text"] = json!(t);
    }
    if let Some(supports) = &s.supports {
        // None means "links were not recorded" (key absent); Some(empty) is an
        // explicit empty array — the distinction survives the export.
        o["support_skills"] = Value::Array(supports.iter().map(gem_entry).collect());
    }
    o
}

fn slot_entry(e: &EquipmentNote) -> Value {
    let mut o = json!({"inventory_id": e.inventory_id});
    if let Some(x) = e.slot_x {
        o["slot_x"] = json!(x);
    }
    if let Some(y) = e.slot_y {
        o["slot_y"] = json!(y);
    }
    if let Some(LevelInterval(lo, hi)) = e.level_interval {
        o["level_interval"] = json!([lo, hi]);
    }
    if let Some(u) = &e.unique_name {
        o["unique_name"] = json!(u);
    }
    if let Some(t) = &e.additional_text {
        o["additional_text"] = json!(t);
    }
    o
}

impl ReferenceBuild {
    /// The official .build object. `parse_ggg(to_ggg_json(parse_ggg(x)))` equals
    /// `parse_ggg(x)` for the same resolver, modulo the string/object
    /// normalization the official format allows.
    pub fn to_ggg_json(&self) -> Value {
        let mut out = json!({"name": self.name});
        if let Some(a) = &self.author {
            out["author"] = json!(a);
        }
        if let Some(l) = &self.link {
            out["link"] = json!(l);
        }
        if let Some(d) = &self.description {
            out["description"] = json!(d);
        }
        if let Some(asc) = &self.ascendancy_id {
            out["ascendancy"] = json!(asc);
        }
        if let Some(ps) = &self.passives {
            out["passives"] = Value::Array(ps.iter().map(passive_entry).collect());
        }
        if let Some(ss) = &self.skills {
            out["skills"] = Value::Array(ss.iter().map(skill_entry).collect());
        }
        if let Some(eq) = &self.equipment {
            out["inventory_slots"] = Value::Array(eq.iter().map(slot_entry).collect());
        }
        out
    }
}

/// Recover an official .build from the complete persisted reference record.
/// The saved record carries source IDs, character-level progression notes and
/// optional arrays separately from catalog resolution. Never reconstruct a
/// reference from its intentionally empty calculator item/gem arrays.
pub fn reference_record_to_ggg(record: &Value) -> Result<Value, ImportError> {
    use serde_json::Map;
    if record["schema"] != 1 || record["format"] != "ggg-guide-build" {
        return Err(crate::fail(
            "$",
            "missing exact persisted GGG reference record",
        ));
    }
    fn copy_fields(row: &Value, keys: &[&str]) -> Result<Map<String, Value>, ImportError> {
        let obj = row
            .as_object()
            .ok_or_else(|| crate::fail("$", "malformed reference row"))?;
        Ok(keys
            .iter()
            .filter_map(|&key| {
                obj.get(key)
                    .filter(|v| !v.is_null())
                    .map(|v| (key.to_owned(), v.clone()))
            })
            .collect())
    }
    fn stored_gem(row: &Value) -> Result<Value, ImportError> {
        let mut out = copy_fields(row, &["level_interval", "additional_text"])?;
        out.insert("id".into(), row["source_id"].clone());
        Ok(Value::Object(out))
    }
    fn optional_array(
        root: &Value,
        key: &str,
        map: impl Fn(&Value) -> Result<Value, ImportError>,
    ) -> Result<Option<Value>, ImportError> {
        let Some(value) = root.get(key).filter(|v| !v.is_null()) else {
            return Ok(None);
        };
        let rows = value
            .as_array()
            .ok_or_else(|| crate::fail(key, "malformed reference array"))?;
        Ok(Some(Value::Array(
            rows.iter().map(map).collect::<Result<_, _>>()?,
        )))
    }
    let mut out = copy_fields(record, &["name", "author", "link", "description"])?;
    if let Some(id) = record.get("ascendancy_id").filter(|v| !v.is_null()) {
        out.insert("ascendancy".into(), id.clone());
    }
    if let Some(rows) = optional_array(record, "equipment", |row| {
        Ok(Value::Object(copy_fields(
            row,
            &[
                "inventory_id",
                "unique_name",
                "additional_text",
                "slot_x",
                "slot_y",
                "level_interval",
            ],
        )?))
    })? {
        out.insert("inventory_slots".into(), rows);
    }
    if let Some(rows) = optional_array(record, "skills", |row| {
        let mut skill = stored_gem(row)?;
        if let Some(supports) = optional_array(row, "supports", stored_gem)? {
            skill["support_skills"] = supports;
        }
        Ok(skill)
    })? {
        out.insert("skills".into(), rows);
    }
    if let Some(rows) = optional_array(record, "passives", |row| {
        let mut passive = copy_fields(row, &["level_interval", "additional_text", "weapon_set"])?;
        passive.insert("id".into(), row["source_id"].clone());
        Ok(Value::Object(passive))
    })? {
        out.insert("passives".into(), rows);
    }
    // Official parser is the common shape/bounds check. Canonicalization
    // preserves absent versus explicit empty arrays, source notes and scope.
    let bytes =
        serde_json::to_vec(&Value::Object(out)).map_err(|e| crate::fail("$", e.to_string()))?;
    Ok(crate::parse_ggg(&bytes, &())?.to_ggg_json())
}

/// Gaps of a planner-model export — reported, never fabricated.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ModelExportReport {
    /// Tree hashes with no PassiveSkills id (never guessed).
    pub unresolved_passives: Vec<u32>,
    /// Tree rows without a usable id.
    pub malformed_tree_rows: usize,
    /// Gem links skipped: null, unknown, or not classifiable as support.
    pub skipped_links: usize,
    /// Gem rows without a usable id.
    pub malformed_gem_rows: usize,
    /// App slot keys skipped because no official inventory_id is verified
    /// (set by the caller's slot extraction; 0 for direct model exports).
    pub skipped_unmapped_slots: usize,
    /// Ascendancy display name had no verified table id (field omitted).
    pub ascendancy_unverified: bool,
}

/// Export a planner model. Exact PassiveSkills ids and the canonical
/// ascendancy id are injected by the caller's selected catalog, not inferred
/// from names in this format adapter. Verified scoped rows explicitly carry
/// weapon_set 0/1/2, in the official BuildPassive object shape.
pub fn model_to_ggg(
    model: &Value,
    passive_id_of: &impl Fn(u32) -> Option<String>,
    ascendancy_id: Option<&str>,
    slots: &[(String, Option<String>)],
) -> Result<(Value, ModelExportReport), ImportError> {
    let mut report = ModelExportReport::default();
    let name = model
        .get("name")
        .and_then(Value::as_str)
        .filter(|s| !s.trim().is_empty())
        .ok_or_else(|| ImportError {
            path: "$".to_owned(),
            reason: "model has no name".to_owned(),
        })?;
    let mut out = json!({"name": name});
    if let Some(id) = ascendancy_id.filter(|id| !id.is_empty()) {
        out["ascendancy"] = json!(id);
    } else if model
        .get("ascendancy")
        .and_then(Value::as_str)
        .is_some_and(|s| !s.is_empty())
    {
        report.ascendancy_unverified = true;
    }
    if let Some(tree) = model.get("tree").and_then(Value::as_array) {
        let mut passives = Vec::new();
        for row in tree {
            let hash = match row.get("id") {
                Some(v) if v.is_string() => v.as_str().and_then(|s| s.parse::<u32>().ok()),
                Some(v) => v.as_u64().and_then(|n| u32::try_from(n).ok()),
                None => None,
            };
            let Some(hash) = hash else {
                report.malformed_tree_rows += 1;
                continue;
            };
            let scope = match row.get("weapon_set") {
                None => None,
                Some(v) => match v.as_u64().filter(|n| *n <= 2) {
                    Some(n) => Some(n),
                    None => {
                        report.malformed_tree_rows += 1;
                        continue;
                    }
                },
            };
            match (passive_id_of(hash), scope) {
                (Some(id), Some(set)) => passives.push(json!({"id": id, "weapon_set": set})),
                (Some(id), None) => passives.push(json!(id)),
                (None, _) => report.unresolved_passives.push(hash),
            }
        }
        if !passives.is_empty() {
            out["passives"] = Value::Array(passives);
        }
    }
    if let Some(gems) = model.get("gems").and_then(Value::as_array) {
        let mut skills = Vec::new();
        for row in gems {
            let Some(id) = row
                .get("id")
                .and_then(Value::as_str)
                .filter(|s| !s.trim().is_empty())
            else {
                report.malformed_gem_rows += 1;
                continue;
            };
            let mut skill = json!({"id": id});
            if let Some(links) = row.get("links").and_then(Value::as_array) {
                let mut supports = Vec::new();
                for link in links {
                    // Support classification follows gem_picker's own rule:
                    // kind == "support" or a u64 multiplier. Null/unknown/
                    // non-support links have no field in the official format
                    // and are counted as skipped, never guessed.
                    let is_support = link.get("kind").and_then(Value::as_str) == Some("support")
                        || link.get("mult").is_some_and(Value::is_u64);
                    let usable = link
                        .get("id")
                        .and_then(Value::as_str)
                        .filter(|s| !s.trim().is_empty());
                    match (is_support, usable) {
                        (true, Some(lid)) => supports.push(json!(lid)),
                        _ => report.skipped_links += 1,
                    }
                }
                if !supports.is_empty() {
                    skill["support_skills"] = Value::Array(supports);
                }
            }
            skills.push(skill);
        }
        if !skills.is_empty() {
            out["skills"] = Value::Array(skills);
        }
    }
    if !slots.is_empty() {
        out["inventory_slots"] = Value::Array(
            slots
                .iter()
                .map(|(inv, unique)| {
                    let mut o = json!({"inventory_id": inv});
                    if let Some(u) = unique {
                        o["unique_name"] = json!(u);
                    }
                    o
                })
                .collect(),
        );
    }
    Ok((out, report))
}
