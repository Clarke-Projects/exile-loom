//! Offline importer for GGG planner-guide .build JSON exports.
//! Parsed notes are display data, never calculator inputs or executable markup.
use serde_core::de::{Deserialize, Deserializer, Error, MapAccess, SeqAccess, Visitor};
use serde_json::{Map, Value};
use std::fmt;

pub const MAX_BYTES: usize = 2 * 1024 * 1024;
const MAX_STRING: usize = 64 * 1024;
const MAX_ID: usize = 256;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Resolution<T> {
    Missing,
    Exact(T),
    Ambiguous(Vec<T>),
}

fn resolved<T: Ord>(mut matches: Vec<T>) -> Resolution<T> {
    matches.sort_unstable();
    matches.dedup();
    match matches.len() {
        0 => Resolution::Missing,
        1 => Resolution::Exact(matches.remove(0)),
        _ => Resolution::Ambiguous(matches),
    }
}

/// Supply exact IDs found in the pinned catalog. Never guess or first-match a candidate.
pub trait Resolver {
    fn passive_ids(&self, _source_id: &str) -> Vec<u32> {
        Vec::new()
    }
    fn gem_ids(&self, _source_id: &str, _support: bool) -> Vec<String> {
        Vec::new()
    }
}
impl Resolver for () {}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ReferenceBuild {
    pub name: String,
    pub author: Option<String>,
    /// Untrusted source metadata. Do not fetch or open automatically.
    pub link: Option<String>,
    pub description: Option<String>,
    pub class: Option<&'static str>,
    pub ascendancy: Option<&'static str>,
    pub ascendancy_id: Option<String>,
    /// None means absent in export, not an equipped empty set.
    pub equipment: Option<Vec<EquipmentNote>>,
    pub skills: Option<Vec<Skill>>,
    pub passives: Option<Vec<Passive>>,
}

/// Character-level progression interval, not gem level or item's required level.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub struct LevelInterval(pub u16, pub u16);

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EquipmentNote {
    pub inventory_id: String,
    pub unique_name: Option<String>,
    pub additional_text: Option<String>,
    pub slot_x: Option<u16>,
    pub slot_y: Option<u16>,
    pub level_interval: Option<LevelInterval>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Gem {
    pub source_id: String,
    pub catalog_id: Resolution<String>,
    pub level_interval: Option<LevelInterval>,
    pub additional_text: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Skill {
    pub gem: Gem,
    /// None means links were not recorded. An explicit empty array remains empty.
    pub supports: Option<Vec<Gem>>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Passive {
    pub source_id: String,
    pub node_id: Resolution<u32>,
    pub level_interval: Option<LevelInterval>,
    pub additional_text: Option<String>,
    /// Official BuildPassive.weapon_set (0-2 inclusive); None = not recorded.
    pub weapon_set: Option<u8>,
}

#[derive(Debug)]
pub struct ImportError {
    pub path: String,
    pub reason: String,
}

impl fmt::Display for ImportError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}: {}", self.path, self.reason)
    }
}
impl std::error::Error for ImportError {}

fn fail(path: &str, reason: impl Into<String>) -> ImportError {
    ImportError {
        path: path.to_owned(),
        reason: reason.into(),
    }
}

// Deserialize while rejecting duplicate keys at every level. Plain Value would
// silently discard the earlier key, possibly changing an item's recorded data.
struct StrictJson(Value);

impl<'de> Deserialize<'de> for StrictJson {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        struct JsonVisitor;
        impl<'de> Visitor<'de> for JsonVisitor {
            type Value = StrictJson;

            fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                f.write_str("JSON without duplicate keys")
            }

            fn visit_bool<E: Error>(self, v: bool) -> Result<Self::Value, E> {
                Ok(StrictJson(Value::Bool(v)))
            }
            fn visit_i64<E: Error>(self, v: i64) -> Result<Self::Value, E> {
                Ok(StrictJson(Value::from(v)))
            }
            fn visit_u64<E: Error>(self, v: u64) -> Result<Self::Value, E> {
                Ok(StrictJson(Value::from(v)))
            }
            fn visit_f64<E: Error>(self, v: f64) -> Result<Self::Value, E> {
                let v =
                    serde_json::Number::from_f64(v).ok_or_else(|| E::custom("nonfinite number"))?;
                Ok(StrictJson(Value::Number(v)))
            }
            fn visit_str<E: Error>(self, v: &str) -> Result<Self::Value, E> {
                Ok(StrictJson(Value::String(v.to_owned())))
            }
            fn visit_string<E: Error>(self, v: String) -> Result<Self::Value, E> {
                Ok(StrictJson(Value::String(v)))
            }
            fn visit_unit<E: Error>(self) -> Result<Self::Value, E> {
                Ok(StrictJson(Value::Null))
            }

            fn visit_seq<A: SeqAccess<'de>>(self, mut a: A) -> Result<Self::Value, A::Error> {
                let mut out = Vec::new();
                while let Some(StrictJson(v)) = a.next_element()? {
                    if out.len() >= 8192 {
                        return Err(A::Error::custom("JSON array exceeds limit"));
                    }
                    out.push(v);
                }
                Ok(StrictJson(Value::Array(out)))
            }

            fn visit_map<A: MapAccess<'de>>(self, mut a: A) -> Result<Self::Value, A::Error> {
                let mut out = Map::new();
                while let Some((key, StrictJson(v))) = a.next_entry::<String, StrictJson>()? {
                    if out.contains_key(&key) {
                        return Err(A::Error::custom("duplicate JSON object key"));
                    }
                    if out.len() >= 4096 {
                        return Err(A::Error::custom("JSON object exceeds limit"));
                    }
                    out.insert(key, v);
                }
                Ok(StrictJson(Value::Object(out)))
            }
        }
        d.deserialize_any(JsonVisitor)
    }
}

type Obj = Map<String, Value>;

fn object<'a>(v: &'a Value, path: &str) -> Result<&'a Obj, ImportError> {
    v.as_object().ok_or_else(|| fail(path, "expected object"))
}

fn bounded(value: &Value, path: &str, max: usize) -> Result<String, ImportError> {
    let s = value.as_str().ok_or_else(|| fail(path, "expected text"))?;
    if s.len() > max || s.contains('\0') {
        return Err(fail(path, "text too long or contains NUL"));
    }
    Ok(s.to_owned())
}

fn opt_str(o: &Obj, key: &str, path: &str, max: usize) -> Result<Option<String>, ImportError> {
    o.get(key)
        .filter(|v| !v.is_null())
        .map(|v| bounded(v, &format!("{path}.{key}"), max))
        .transpose()
}

fn required(o: &Obj, key: &str, path: &str, max: usize) -> Result<String, ImportError> {
    opt_str(o, key, path, max)?
        .filter(|s| !s.trim().is_empty())
        .ok_or_else(|| fail(&format!("{path}.{key}"), "missing nonempty text"))
}

fn number(v: &Value, path: &str, max: u16) -> Result<u16, ImportError> {
    v.as_u64()
        .and_then(|n| u16::try_from(n).ok())
        .filter(|n| *n <= max)
        .ok_or_else(|| fail(path, format!("expected integer in 0..={max}")))
}

fn coord(o: &Obj, key: &str, path: &str) -> Result<Option<u16>, ImportError> {
    o.get(key)
        .filter(|v| !v.is_null())
        .map(|v| number(v, &format!("{path}.{key}"), 1024))
        .transpose()
}

fn interval(o: &Obj, path: &str) -> Result<Option<LevelInterval>, ImportError> {
    let Some(v) = o.get("level_interval").filter(|v| !v.is_null()) else {
        return Ok(None);
    };
    let path = format!("{path}.level_interval");
    let a = v
        .as_array()
        .filter(|a| a.len() == 2)
        .ok_or_else(|| fail(&path, "expected exactly two character levels"))?;
    let lo = number(&a[0], &path, 100)?;
    let hi = number(&a[1], &path, 100)?;
    if lo > hi {
        return Err(fail(&path, "interval endpoints reversed"));
    }
    Ok(Some(LevelInterval(lo, hi)))
}

fn list<T>(
    o: &Obj,
    key: &str,
    parent: &str,
    max: usize,
    mut parse: impl FnMut(&Value, &str) -> Result<T, ImportError>,
) -> Result<Option<Vec<T>>, ImportError> {
    let Some(v) = o.get(key).filter(|v| !v.is_null()) else {
        return Ok(None);
    };
    let path = format!("{parent}.{key}");
    let a = v.as_array().ok_or_else(|| fail(&path, "expected array"))?;
    if a.len() > max {
        return Err(fail(&path, format!("more than {max} entries")));
    }
    a.iter()
        .enumerate()
        .map(|(i, v)| parse(v, &format!("{path}[{i}]")))
        .collect::<Result<Vec<_>, _>>()
        .map(Some)
}

fn gem(v: &Value, path: &str, support: bool, resolver: &impl Resolver) -> Result<Gem, ImportError> {
    let (source_id, level_interval, additional_text) = if support && v.is_string() {
        let id = bounded(v, path, MAX_ID)?;
        if id.trim().is_empty() {
            return Err(fail(path, "missing nonempty support ID"));
        }
        (id, None, None)
    } else {
        let o = object(v, path)?;
        (
            required(o, "id", path, MAX_ID)?,
            interval(o, path)?,
            opt_str(o, "additional_text", path, MAX_STRING)?,
        )
    };
    let catalog_id = resolved(resolver.gem_ids(&source_id, support));
    Ok(Gem {
        source_id,
        catalog_id,
        level_interval,
        additional_text,
    })
}

fn identity(raw: &str) -> (Option<&'static str>, Option<&'static str>) {
    // Mappings established by the bundled public reference exports. Unknown
    // ascendancies are not inferred from a title/description or assigned index.
    let known = match raw {
        "Witch1" => Some(("Witch", "Infernalist")),
        "Druid1" => Some(("Druid", "Oracle")),
        _ => None,
    };
    if let Some((class, asc)) = known {
        return (Some(class), Some(asc));
    }
    let class = [
        "Witch",
        "Druid",
        "Ranger",
        "Duelist",
        "Shadow",
        "Warrior",
        "Sorceress",
        "Huntress",
        "Mercenary",
        "Monk",
    ]
    .into_iter()
    .find(|class| {
        raw.strip_prefix(class)
            .is_some_and(|tail| tail.len() <= 3 && tail.bytes().all(|b| b.is_ascii_digit()))
    });
    (class, None)
}

/// Parse bounded UTF-8 JSON with no external reads, network access, link execution,
/// registered writes, item-roll inference, or synthetic gem/node allocation.
pub fn parse_ggg(bytes: &[u8], resolver: &impl Resolver) -> Result<ReferenceBuild, ImportError> {
    if bytes.len() > MAX_BYTES {
        return Err(fail("$", "file exceeds 2 MiB limit"));
    }
    let bytes = bytes.strip_prefix(&[0xEF, 0xBB, 0xBF]).unwrap_or(bytes);
    let StrictJson(doc) = serde_json::from_slice(bytes).map_err(|e| fail("$", e.to_string()))?;
    let o = object(&doc, "$")?;
    let name = required(o, "name", "$", 512)?;
    let ascendancy_id = opt_str(o, "ascendancy", "$", MAX_ID)?;
    let (class, ascendancy) = ascendancy_id.as_deref().map(identity).unwrap_or_default();
    let equipment = list(o, "inventory_slots", "$", 128, |v, p| {
        let v = object(v, p)?;
        Ok(EquipmentNote {
            inventory_id: required(v, "inventory_id", p, MAX_ID)?,
            unique_name: opt_str(v, "unique_name", p, 512)?,
            additional_text: opt_str(v, "additional_text", p, MAX_STRING)?,
            slot_x: coord(v, "slot_x", p)?,
            slot_y: coord(v, "slot_y", p)?,
            level_interval: interval(v, p)?,
        })
    })?;
    let skills = list(o, "skills", "$", 128, |v, p| {
        let o = object(v, p)?;
        Ok(Skill {
            gem: gem(v, p, false, resolver)?,
            supports: list(o, "support_skills", p, 12, |v, p| gem(v, p, true, resolver))?,
        })
    })?;
    let passives = list(o, "passives", "$", 4096, |v, p| {
        // Official spec: a passive entry is a PassiveSkills id string OR a
        // BuildPassive object (developer docs, Build->passives).
        let (source_id, level_interval, additional_text, weapon_set) = if v.is_string() {
            let id = bounded(v, p, MAX_ID)?;
            if id.trim().is_empty() {
                return Err(fail(p, "missing nonempty passive ID"));
            }
            (id, None, None, None)
        } else {
            let o = object(v, p)?;
            // Official spec: weapon_set is a uint between 0 and 2 inclusive.
            let weapon_set = match o.get("weapon_set").filter(|w| !w.is_null()) {
                Some(w) => Some(number(w, &format!("{p}.weapon_set"), 2)? as u8),
                None => None,
            };
            (
                required(o, "id", p, MAX_ID)?,
                interval(o, p)?,
                opt_str(o, "additional_text", p, MAX_STRING)?,
                weapon_set,
            )
        };
        let node_id = resolved(resolver.passive_ids(&source_id));
        Ok(Passive {
            source_id,
            node_id,
            level_interval,
            additional_text,
            weapon_set,
        })
    })?;
    Ok(ReferenceBuild {
        name,
        class,
        ascendancy,
        ascendancy_id,
        equipment,
        skills,
        passives,
        author: opt_str(o, "author", "$", 512)?,
        link: opt_str(o, "link", "$", MAX_STRING)?,
        description: opt_str(o, "description", "$", MAX_STRING)?,
    })
}

impl<T: serde_core::Serialize> Resolution<T> {
    fn status(&self) -> &'static str {
        match self {
            Self::Missing => "unresolved",
            Self::Exact(_) => "exact",
            Self::Ambiguous(_) => "ambiguous",
        }
    }
    fn exact_json(&self) -> Value {
        if let Self::Exact(v) = self {
            serde_json::json!(v)
        } else {
            Value::Null
        }
    }
    fn candidates_json(&self) -> Value {
        if let Self::Ambiguous(v) = self {
            serde_json::json!(v)
        } else {
            serde_json::json!([])
        }
    }
    fn not_exact(&self) -> bool {
        !matches!(self, Self::Exact(_))
    }
}

fn interval_json(v: Option<LevelInterval>) -> Value {
    serde_json::json!(v.map(|LevelInterval(lo, hi)| [lo, hi]))
}

fn gem_json(g: &Gem) -> Value {
    serde_json::json!({
        "source_id": g.source_id, "catalog_id": g.catalog_id.exact_json(),
        "resolution": g.catalog_id.status(), "candidate_ids": g.catalog_id.candidates_json(),
        "level_interval": interval_json(g.level_interval), "additional_text": g.additional_text,
    })
}

impl ReferenceBuild {
    /// Stable reference-only persistence shape. Its gear text is not calculator input.
    /// Missing groups are JSON null; present groups are arrays, including empty arrays.
    pub fn to_json(&self) -> Value {
        use serde_json::json;
        let equipment = self.equipment.as_ref().map(|records| {
            records.iter().map(|r| json!({
            "inventory_id": r.inventory_id, "unique_name": r.unique_name,
            "additional_text": r.additional_text, "slot_x": r.slot_x, "slot_y": r.slot_y,
            "level_interval": interval_json(r.level_interval),
        })).collect::<Vec<_>>()
        });
        let skills = self.skills.as_ref().map(|records| {
            records
                .iter()
                .map(|r| {
                    let mut out = gem_json(&r.gem);
                    out["supports"] = json!(
                        r.supports
                            .as_ref()
                            .map(|supports| supports.iter().map(gem_json).collect::<Vec<_>>())
                    );
                    out
                })
                .collect::<Vec<_>>()
        });
        let passives = self.passives.as_ref().map(|records| {
            records.iter().map(|r| json!({
            "source_id": r.source_id, "node_id": r.node_id.exact_json(),
            "resolution": r.node_id.status(), "candidate_ids": r.node_id.candidates_json(),
            "additional_text": r.additional_text, "level_interval": interval_json(r.level_interval),
            "weapon_set": r.weapon_set,
        })).collect::<Vec<_>>()
        });
        let unresolved_gems = self
            .skills
            .iter()
            .flatten()
            .map(|r| {
                usize::from(r.gem.catalog_id.not_exact())
                    + r.supports
                        .iter()
                        .flatten()
                        .filter(|s| s.catalog_id.not_exact())
                        .count()
            })
            .sum::<usize>();
        let unresolved_nodes = self
            .passives
            .iter()
            .flatten()
            .filter(|r| r.node_id.not_exact())
            .count();
        let mut warnings = Vec::new();
        if self.class.is_none() {
            warnings.push("Character class is not verified.".to_owned());
        }
        if self.ascendancy.is_none() && self.ascendancy_id.is_some() {
            warnings.push("Ascendancy ID has no verified display mapping.".to_owned());
        }
        if equipment
            .as_ref()
            .is_some_and(|records| !records.is_empty())
        {
            warnings.push(
                "Gear notes are reference text, not calculator-validated item rolls.".to_owned(),
            );
        }
        if unresolved_gems != 0 {
            warnings.push(format!(
                "{unresolved_gems} gem IDs were not resolved uniquely."
            ));
        }
        if unresolved_nodes != 0 {
            warnings.push(format!(
                "{unresolved_nodes} passive IDs were not resolved uniquely."
            ));
        }
        json!({
            "schema": 1, "format": "ggg-guide-build", "name": self.name, "title": self.name,
            "class": self.class, "ascendancy": self.ascendancy, "ascendancy_id": self.ascendancy_id,
            "author": self.author, "link": self.link, "description": self.description,
            "equipment": equipment, "skills": skills, "passives": passives, "warnings": warnings,
            "unresolved_gems": unresolved_gems, "unresolved_nodes": unresolved_nodes,
        })
    }
}

mod ggg_export;
pub use ggg_export::{ModelExportReport, model_to_ggg, reference_record_to_ggg};
mod pob;
pub use pob::{MAX_POB_XML_BYTES, PobBuild, parse_pob};

pub mod character;
pub mod jewel_schema;
pub mod maxroll;
pub mod origin;
pub mod pobcodes;
pub mod tree_url;
pub use origin::ShareOrigin;

/// Validate the curl `\n<http_code>\t<content_type>` trailer and return the
/// provider's raw bytes. Fail-closed: HTTP 200 only, plain text only, within
/// the 2 MiB cap, and the body must be an exported-PoB-code charset. Shared
/// by every public share provider so response validation has one source.
pub(crate) fn decode_public_code_response(
    mut output: Vec<u8>,
    source: &'static str,
) -> Result<Vec<u8>, ImportError> {
    let bad = |msg| fail(source, msg);
    let at = output
        .iter()
        .rposition(|b| *b == b'\n')
        .ok_or_else(|| bad("Missing HTTPS response metadata."))?;
    let (code, media) = std::str::from_utf8(&output[at + 1..])
        .ok()
        .and_then(|line| line.split_once('\t'))
        .ok_or_else(|| bad("Invalid HTTPS response metadata."))?;
    if code != "200" {
        return Err(bad("The public download did not return HTTP 200."));
    }
    if !media
        .split(';')
        .next()
        .is_some_and(|s| s.trim().eq_ignore_ascii_case("text/plain"))
    {
        return Err(bad(
            "The public download did not return a plain-text PoB code.",
        ));
    }
    if at > MAX_BYTES {
        return Err(bad("Response exceeds 2 MiB."));
    }
    output.truncate(at);
    if output.trim_ascii().is_empty()
        || !output
            .iter()
            .all(|b| b.is_ascii_alphanumeric() || b.is_ascii_whitespace() || b"-_=".contains(b))
    {
        return Err(bad("The public download is not an exported PoB code."));
    }
    // Preserve bytes so duplicate detection is identical to file import.
    Ok(output)
}
