//! Narrow gear editor: modify exact roll coordinates in reviewed base/mod groups.
//! Never change bases, socket effects, tags, or calculator context.
use super::{BUNDLED, Result, pinned_payload};
use serde_json::{Value, json};
use std::sync::LazyLock;
static RULES: LazyLock<Value> = LazyLock::new(|| {
    serde_json::from_str(include_str!("../../../assets/preview/gear-roll-rules.json"))
        .expect("pinned item rules")
});

#[derive(Clone, Debug)]
pub struct Choice {
    pub slot: String,
    pub item: String,
    pub modifier: String,
    pub label: String,
    pub field: usize,
    pub stat: String,
    pub current: i64,
    pub min: i64,
    pub max: i64,
}
fn list() -> &'static [Value] {
    RULES.as_array().expect("pinned roll rule list")
}
fn item<'a>(v: &'a Value, slot: &Value, id: &Value) -> Option<&'a Value> {
    v["items"]
        .as_array()?
        .iter()
        .find(|i| i["slot"] == *slot && i["id"] == *id)
}
fn item_mut<'a>(v: &'a mut Value, slot: &Value, id: &Value) -> Option<&'a mut Value> {
    v["items"]
        .as_array_mut()?
        .iter_mut()
        .find(|i| i["slot"] == *slot && i["id"] == *id)
}
fn bounds(field: &Value) -> Result<(i64, i64)> {
    Ok((
        field["min"].as_i64().ok_or("Unusable affix minimum")?,
        field["max"].as_i64().ok_or("Unusable affix maximum")?,
    ))
}
fn group(v: &Value, r: &Value) -> Result<Vec<i64>> {
    let item = item(v, &r["slot"], &r["item"])
        .ok_or("Item base changed; this roll editor cannot modify the slot.")?;
    let fields = r["fields"].as_array().ok_or("Missing affix fields")?;
    let ix = r["stat_index"].as_u64().ok_or("Missing stat offset")? as usize;
    let stats = item["stats"].as_array().ok_or("Missing item stats")?;
    (0..fields.len())
        .map(|i| {
            let entry = stats.get(ix + i).ok_or("Missing affix stat")?;
            if entry[0] != fields[i]["id"] {
                return Err("Affix stat identity changed.".into());
            }
            let n = entry[1].as_i64().ok_or("Roll must be a whole number.")?;
            let (lo, hi) = bounds(&fields[i])?;
            if !(lo..=hi).contains(&n) {
                return Err("Roll is outside its pinned range.".into());
            }
            Ok(n)
        })
        .collect()
}
fn write(v: &mut Value, r: &Value, values: &[i64]) -> Result<()> {
    let ix = r["stat_index"].as_u64().ok_or("Missing stat offset")? as usize;
    let li = r["line_index"].as_u64().ok_or("Missing display line")? as usize;
    let parts = r["parts"]
        .as_array()
        .ok_or("Missing affix display template")?;
    if parts.len() != values.len() + 1 {
        return Err("Invalid affix display template".into());
    }
    let mut label = String::new();
    for (i, p) in parts.iter().enumerate() {
        label.push_str(p.as_str().ok_or("Invalid affix text")?);
        if let Some(n) = values.get(i) {
            label.push_str(&n.to_string());
        }
    }
    let item = item_mut(v, &r["slot"], &r["item"]).ok_or("Expected item base not found.")?;
    let lines = item["lines"].as_array_mut().ok_or("Missing item text")?;
    *lines.get_mut(li).ok_or("Unverified display line")? = json!(label);
    let stats = item["stats"].as_array_mut().ok_or("Missing item stats")?;
    for (i, n) in values.iter().enumerate() {
        let stat = stats.get_mut(ix + i).ok_or("Missing affix stat")?;
        stat[1] = json!(n);
        stat[2] = json!(label);
    }
    Ok(())
}
pub(crate) fn validate(v: &Value) -> Result<()> {
    let mut baseline = pinned_payload(BUNDLED)?;
    for r in list() {
        let wanted = group(v, r)?;
        if group(&baseline, r)? != wanted {
            write(&mut baseline, r, &wanted)?;
        }
    }
    if super::planned_hound::contains(v) {
        super::planned_hound::add(&mut baseline)?;
    }
    super::skill_edits::rebuild_into(v, &mut baseline)?;
    super::gem_picker::rebuild_into(v, &mut baseline)?;
    super::socket_projection::rebuild_into(v, &mut baseline)?;
    if baseline != *v {
        return Err(
            "Snapshot contains changes outside the reviewed roll and skill editor fields.".into(),
        );
    }
    Ok(())
}
/// Compare two evaluated representations only if each reconstructs from the
/// same reviewed fixture and allowed roll ranges.
pub fn verify_model(v: &Value) -> Result<()> {
    let mut normalized = v.clone();
    let mut baseline = pinned_payload(BUNDLED)?;
    let obj = normalized
        .as_object_mut()
        .ok_or("Malformed native build model")?;
    obj.remove("workspace_id");
    normalized["name"] = baseline["name"].take();
    super::gem_picker::unproject(&mut normalized)?;
    validate(&normalized)
}
/// Return only reviewed modifier IDs whose exact slot, base, stat coordinates,
/// bounds and display line still match the pinned snapshot roll contract.
/// The caller must establish that this is a native reviewed snapshot row.
pub fn reviewed_item_modifiers(row: &Value, slot: &str) -> Vec<String> {
    let model = json!({"items":[row]});
    let mut ids = Vec::new();
    for r in list()
        .iter()
        .filter(|r| r["slot"] == slot && r["item"] == row["id"])
    {
        let Ok(values) = group(&model, r) else {
            continue;
        };
        let mut reconstructed = model.clone();
        if write(&mut reconstructed, r, &values).is_err() {
            continue;
        }
        let Some(index) = r["line_index"]
            .as_u64()
            .and_then(|n| usize::try_from(n).ok())
        else {
            continue;
        };
        if reconstructed["items"][0]["lines"][index] != row["lines"][index]
            || !row["lines"][index].is_string()
        {
            continue;
        }
        if let Some(id) = r["mod"].as_str() {
            ids.push(format!("mod:{id}"));
        }
    }
    ids.sort();
    ids.dedup();
    ids
}

pub fn options(v: &Value) -> Result<Vec<Choice>> {
    validate(v)?;
    let mut out = Vec::new();
    for r in list() {
        let vals = group(v, r)?;
        let item = item(v, &r["slot"], &r["item"]).ok_or("Item missing")?;
        for (i, field) in r["fields"].as_array().unwrap().iter().enumerate() {
            let (min, max) = bounds(field)?;
            if min == max {
                continue;
            }
            out.push(Choice {
                slot: r["slot"].as_str().unwrap_or("").into(),
                item: item["name"].as_str().unwrap_or("").into(),
                modifier: r["mod"].as_str().unwrap_or("").into(),
                label: r["label"].as_str().unwrap_or("").into(),
                field: i,
                stat: field["id"].as_str().unwrap_or("").into(),
                current: vals[i],
                min,
                max,
            });
        }
    }
    Ok(out)
}
pub(crate) fn change(
    old: &Value,
    slot: &str,
    modifier: &str,
    field: usize,
    value: i64,
) -> Result<Value> {
    validate(old)?;
    let rule = list()
        .iter()
        .find(|r| r["slot"] == slot && r["mod"] == modifier)
        .ok_or("No verified range for that modifier in this slot.")?;
    let spec = rule["fields"].get(field).ok_or("Affix field not found.")?;
    let (lo, hi) = bounds(spec)?;
    if !(lo..=hi).contains(&value) {
        return Err(format!("Enter a roll from {lo} to {hi}.").into());
    }
    let mut vals = group(old, rule)?;
    if vals[field] == value {
        return Err("This roll is already selected.".into());
    }
    vals[field] = value;
    let mut out = old.clone();
    write(&mut out, rule, &vals)?;
    validate(&out)?;
    Ok(out)
}
