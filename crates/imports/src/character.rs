//! Read-only schema for the GGG `GET /character/poe2/<name>` response.
//! Local JSON is user-supplied evidence, not proof of an authenticated live
//! response. This adapter does not fetch, write saves, or calculate item rolls.
//! Schema provenance: GGG developer docs, Account Characters, Character, Item,
//! ItemProperty, ItemMod, ItemSocket (2026-12-24 pinned offline copy).
use crate::{
    ImportError, MAX_BYTES, MAX_ID, MAX_STRING, Obj, Resolution, StrictJson, bounded, fail, list,
    object, opt_str, required, resolved,
};
use serde_json::Value;
use sha2::{Digest, Sha256};
use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;
pub mod archive;

pub const ENDPOINT: &str = "GET /character/poe2/<name>";
pub const REQUIRED_SCOPE: &str = "account:characters";

/// The known native inventory IDs, independently backed by the official Build
/// Planner sample and current game Inventories table. Unknown API aliases are
/// intentionally left unmapped; a real API capture is still required to prove
/// which of these identifiers the service returns.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Slot {
    MainHandI,
    OffHandI,
    MainHandII,
    OffHandII,
    Helmet,
    Body,
    Gloves,
    Boots,
    Belt,
    Amulet,
    RingLeft,
    RingRight,
}
impl Slot {
    pub fn from_inventory_id(id: &str) -> Option<Self> {
        Some(match id {
            "Weapon1" => Self::MainHandI,
            "Offhand1" => Self::OffHandI,
            "Weapon2" => Self::MainHandII,
            "Offhand2" => Self::OffHandII,
            "Helm1" => Self::Helmet,
            "BodyArmour1" => Self::Body,
            "Gloves1" => Self::Gloves,
            "Boots1" => Self::Boots,
            "Belt1" => Self::Belt,
            "Amulet1" => Self::Amulet,
            "Ring1" => Self::RingLeft,
            "Ring2" => Self::RingRight,
            // Multi-cell Flask1 and unverified aliases/third weapon set must
            // not be silently mapped to a planner slot.
            _ => return None,
        })
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Location {
    pub inventory_id: Option<String>,
    pub x: Option<u32>,
    pub y: Option<u32>,
    pub slot: Option<Slot>,
}

/// Exact IDs resolved against a pinned catalog; descriptive strings are never
/// converted into mod IDs or numeric calculator modifiers here.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Identity {
    pub base: Resolution<String>,
    pub unique: Resolution<String>,
    pub augment: Resolution<String>,
}
impl Default for Identity {
    fn default() -> Self {
        Self {
            base: Resolution::Missing,
            unique: Resolution::Missing,
            augment: Resolution::Missing,
        }
    }
}

pub trait ItemResolver {
    fn resolve_item(
        &self,
        _base_type: &str,
        _name: &str,
        _rarity: Option<&str>,
        _socketed: bool,
    ) -> Result<Identity, ImportError> {
        Ok(Identity::default())
    }
}
impl ItemResolver for () {}

/// One exact release can be selected locally. No network lookups, namesake
/// fallback, first-candidate selection, or interpretation of unknown rolls.
pub struct CatalogResolver<'a> {
    release: &'a Path,
    pin: catalog::VerifiedRuleCatalog,
}
impl<'a> CatalogResolver<'a> {
    pub fn open(release: &'a Path) -> Result<Self, ImportError> {
        let pin =
            catalog::verify_rule_catalog(release).map_err(|e| fail("catalog", e.to_string()))?;
        Ok(Self { release, pin })
    }
    fn named(
        &self,
        module: catalog::Module,
        name: &str,
    ) -> Result<Vec<catalog::Entry>, ImportError> {
        catalog::named(self.release, module, name).map_err(|e| fail("catalog", e.to_string()))
    }
    fn released_named(
        &self,
        module: catalog::Module,
        name: &str,
    ) -> Result<Resolution<String>, ImportError> {
        let rows = self.named(module, name)?;
        // named is bounded to two: preserve ambiguity before checking a
        // candidate's state, never infer an absent third candidate.
        if rows.len() > 1 {
            return Ok(resolved(rows.into_iter().map(|r| r.id).collect()));
        }
        let Some(row) = rows.first() else {
            return Ok(Resolution::Missing);
        };
        let details: Value =
            serde_json::from_str(&row.detail).map_err(|e| fail("catalog.detail", e.to_string()))?;
        if details["state"] == "released" {
            Ok(Resolution::Exact(row.id.clone()))
        } else {
            Ok(Resolution::Missing)
        }
    }
}
impl ItemResolver for CatalogResolver<'_> {
    fn resolve_item(
        &self,
        base_type: &str,
        name: &str,
        rarity: Option<&str>,
        socketed: bool,
    ) -> Result<Identity, ImportError> {
        let base = self.released_named(catalog::Module::Bases, base_type)?;
        let augment = if socketed {
            self.released_named(catalog::Module::Augments, base_type)?
        } else {
            Resolution::Missing
        };
        // Exact unique name alone is not sufficient. Current template base
        // must independently agree with the captured baseType. Variant/roll
        // equivalence is deliberately *not* asserted.
        let unique = if rarity == Some("Unique") && !name.is_empty() {
            let rows = self.named(catalog::Module::Uniques, name)?;
            if rows.len() > 1 {
                resolved(rows.into_iter().map(|r| r.id).collect())
            } else if let Some(row) = rows.first() {
                let detail: Value = serde_json::from_str(&row.detail)
                    .map_err(|e| fail("catalog.detail", e.to_string()))?;
                if detail["currentTemplate"]["base"].as_str() == Some(base_type) {
                    Resolution::Exact(row.id.clone())
                } else {
                    Resolution::Missing
                }
            } else {
                Resolution::Missing
            }
        } else {
            Resolution::Missing
        };
        Ok(Identity {
            base,
            unique,
            augment,
        })
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ModLine {
    pub description: String,
    /// Exact flag labels, not a crafted item's validated affix record.
    pub flags: Option<BTreeSet<String>>,
    pub image: Option<String>,
}
#[derive(Clone, Debug, PartialEq)]
pub struct Property {
    pub name: String,
    pub values: Vec<(String, u32)>,
    pub display_mode: Option<u32>,
    pub value_type: Option<u32>,
    pub suffix: Option<String>,
    pub progress: Option<f64>,
    pub icon: Option<String>,
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Socket {
    /// Source descriptor only; no inferred empty/filled state.
    pub group: u32,
    pub socket_type: Option<String>,
    pub item: Option<String>,
}
#[derive(Clone, Debug, PartialEq)]
pub struct CapturedItem {
    pub item_id: Option<String>,
    pub realm: Option<String>,
    pub verified_flag: bool,
    pub identified: bool,
    pub name: String,
    pub type_line: String,
    pub base_type: String,
    pub rarity: Option<String>,
    pub ilvl: u32,
    pub display_item_level: Option<u32>,
    pub grid_width: u32,
    pub grid_height: u32,
    pub frame_type_id: String,
    pub location: Location,
    /// An API socket coordinate, not assumed zero-based or mapped to an
    /// absent socket list. Keep the index exactly as observed.
    pub socket_index: Option<u32>,
    pub identity: Identity,
    pub properties: BTreeMap<String, Vec<Property>>,
    pub mod_lines: BTreeMap<String, Vec<ModLine>>,
    pub text_mods: BTreeMap<String, Vec<String>>,
    pub true_flags: BTreeSet<String>,
    pub sockets: Option<Vec<Socket>>,
    pub socketed_items: Option<Vec<CapturedItem>>,
    /// External image identifiers are reference text only. Never fetch them.
    pub icon: String,
    pub art_filename: Option<String>,
    /// Gem-specific or other unsupported documented fields are reported, not
    /// treated as numeric stats or rendered executable markup.
    pub unprojected_fields: Vec<String>,
}
#[derive(Clone, Debug, PartialEq)]
pub struct CharacterCapture {
    pub source: &'static str,
    pub source_sha256: String,
    pub character_id: String,
    pub name: String,
    pub realm: String,
    pub class: String,
    pub league: Option<String>,
    pub level: u32,
    pub experience: u64,
    /// None means no equipment was returned, distinct from an explicit empty
    /// inventory. Unknown slot rows remain present, not silently dropped.
    pub equipment: Option<Vec<CapturedItem>>,
    /// Other domains are *not imported* by this gear-only adapter. Their
    /// presence/count is reported without exposing irrelevant account data.
    pub unimported_domains: BTreeMap<String, usize>,
}
fn uint(o: &Obj, key: &str, path: &str) -> Result<Option<u32>, ImportError> {
    o.get(key)
        .filter(|v| !v.is_null())
        .map(|v| {
            v.as_u64()
                .and_then(|n| u32::try_from(n).ok())
                .ok_or_else(|| fail(&format!("{path}.{key}"), "expected uint"))
        })
        .transpose()
}
fn required_uint(o: &Obj, key: &str, path: &str) -> Result<u32, ImportError> {
    uint(o, key, path)?.ok_or_else(|| fail(&format!("{path}.{key}"), "missing uint"))
}
fn req_bool(o: &Obj, key: &str, path: &str) -> Result<bool, ImportError> {
    o.get(key)
        .and_then(Value::as_bool)
        .ok_or_else(|| fail(&format!("{path}.{key}"), "expected boolean"))
}
fn hex_id(id: String, path: &str) -> Result<String, ImportError> {
    if id.len() == 64 && id.bytes().all(|b| b.is_ascii_hexdigit()) {
        Ok(id)
    } else {
        Err(fail(path, "expected 64-digit hexadecimal identity"))
    }
}
fn always_true_flags(o: &Obj, keys: &[&str], path: &str) -> Result<BTreeSet<String>, ImportError> {
    let mut flags = BTreeSet::new();
    for &key in keys {
        if let Some(v) = o.get(key).filter(|v| !v.is_null()) {
            if v != &Value::Bool(true) {
                return Err(fail(&format!("{path}.{key}"), "must be true when present"));
            }
            flags.insert(key.to_owned());
        }
    }
    Ok(flags)
}
fn parse_mod(v: &Value, path: &str) -> Result<ModLine, ImportError> {
    let o = object(v, path)?;
    let flags = o
        .get("flags")
        .filter(|v| !v.is_null())
        .map(|v| {
            let path = format!("{path}.flags");
            let o = object(v, &path)?;
            let keys = o.keys().map(String::as_str).collect::<Vec<_>>();
            always_true_flags(o, &keys, &path)
        })
        .transpose()?;
    Ok(ModLine {
        description: required(o, "description", path, MAX_STRING)?,
        flags,
        image: opt_str(o, "image", path, MAX_STRING)?,
    })
}
fn parse_property(v: &Value, path: &str) -> Result<Property, ImportError> {
    let o = object(v, path)?;
    let values = list(o, "values", path, 128, |v, p| {
        let a = v
            .as_array()
            .filter(|a| a.len() == 2)
            .ok_or_else(|| fail(p, "expected [text, uint]"))?;
        let n = a[1]
            .as_u64()
            .and_then(|n| u32::try_from(n).ok())
            .ok_or_else(|| fail(p, "expected value type uint"))?;
        Ok((bounded(&a[0], p, MAX_STRING)?, n))
    })?
    .ok_or_else(|| fail(&format!("{path}.values"), "missing array"))?;
    let progress = o
        .get("progress")
        .filter(|v| !v.is_null())
        .map(|v| {
            v.as_f64()
                .filter(|v| v.is_finite())
                .ok_or_else(|| fail(&format!("{path}.progress"), "expected finite double"))
        })
        .transpose()?;
    Ok(Property {
        name: opt_str(o, "name", path, MAX_STRING)?
            .ok_or_else(|| fail(path, "missing property name"))?,
        values,
        display_mode: uint(o, "displayMode", path)?,
        value_type: uint(o, "type", path)?,
        suffix: opt_str(o, "suffix", path, MAX_STRING)?,
        progress,
        icon: opt_str(o, "icon", path, MAX_STRING)?,
    })
}
fn parse_socket(v: &Value, path: &str) -> Result<Socket, ImportError> {
    let o = object(v, path)?;
    Ok(Socket {
        group: required_uint(o, "group", path)?,
        socket_type: opt_str(o, "type", path, MAX_ID)?,
        item: opt_str(o, "item", path, MAX_ID)?,
    })
}
const PROPERTY_FIELDS: &[&str] = &[
    "properties",
    "notableProperties",
    "requirements",
    "weaponRequirements",
    "supportGemRequirements",
    "additionalProperties",
    "tamedBeastProperties",
    "nextLevelRequirements",
    "grantedSkills",
];
const MOD_FIELDS: &[&str] = &["implicitMods", "explicitMods", "veiledMods"];
const TEXT_MOD_FIELDS: &[&str] = &[
    "utilityMods",
    "enchantMods",
    "runeMods",
    "bondedMods",
    "cosmeticMods",
    "scourgeMods",
    "crucibleMods",
];
const TRUE_FLAGS: &[&str] = &[
    "fractured",
    "synthesised",
    "mutated",
    "corrupted",
    "doubleCorrupted",
    "sanctified",
    "unmodifiable",
    "unmodifiableExceptChaos",
    "desecrated",
    "forgemarked",
    "veiled",
    "lockedToCharacter",
    "lockedToAccount",
    "duplicated",
    "split",
    "support",
    "memoryItem",
    "delve",
    "isRelic",
    "replica",
    "foreseeing",
];
const BASIC_FIELDS: &[&str] = &[
    "id",
    "realm",
    "verified",
    "identified",
    "name",
    "typeLine",
    "baseType",
    "rarity",
    "ilvl",
    "itemLevel",
    "w",
    "h",
    "frameTypeId",
    "inventoryId",
    "x",
    "y",
    "socket",
    "sockets",
    "socketedItems",
    "icon",
    "artFilename",
];
fn parse_item(
    v: &Value,
    path: &str,
    resolver: &impl ItemResolver,
    depth: usize,
) -> Result<CapturedItem, ImportError> {
    if depth > 3 {
        return Err(fail(path, "socketed item nesting exceeds limit"));
    }
    let o = object(v, path)?;
    let realm = opt_str(o, "realm", path, MAX_ID)?;
    if realm.as_deref().is_some_and(|r| r != "poe2") {
        return Err(fail(path, "not a PoE2 item realm"));
    }
    let name =
        opt_str(o, "name", path, MAX_STRING)?.ok_or_else(|| fail(path, "missing item name"))?;
    let base_type = required(o, "baseType", path, MAX_STRING)?;
    let rarity = opt_str(o, "rarity", path, MAX_ID)?;
    if rarity
        .as_deref()
        .is_some_and(|r| !matches!(r, "Normal" | "Magic" | "Rare" | "Unique"))
    {
        return Err(fail(path, "unrecognised documented rarity"));
    }
    let inventory_id = opt_str(o, "inventoryId", path, MAX_ID)?;
    let location = Location {
        slot: (depth == 0)
            .then(|| inventory_id.as_deref().and_then(Slot::from_inventory_id))
            .flatten(),
        inventory_id,
        x: uint(o, "x", path)?,
        y: uint(o, "y", path)?,
    };
    let mut properties = BTreeMap::new();
    for &key in PROPERTY_FIELDS {
        if let Some(rows) = list(o, key, path, 128, parse_property)? {
            properties.insert(key.to_owned(), rows);
        }
    }
    let mut mod_lines = BTreeMap::new();
    for &key in MOD_FIELDS {
        if let Some(rows) = list(o, key, path, 128, parse_mod)? {
            mod_lines.insert(key.to_owned(), rows);
        }
    }
    let mut text_mods = BTreeMap::new();
    for &key in TEXT_MOD_FIELDS {
        if let Some(rows) = list(o, key, path, 128, |v, p| bounded(v, p, MAX_STRING))? {
            text_mods.insert(key.to_owned(), rows);
        }
    }
    let unprojected_fields = o
        .keys()
        .filter(|k| {
            !BASIC_FIELDS.contains(&k.as_str())
                && !PROPERTY_FIELDS.contains(&k.as_str())
                && !MOD_FIELDS.contains(&k.as_str())
                && !TEXT_MOD_FIELDS.contains(&k.as_str())
                && !TRUE_FLAGS.contains(&k.as_str())
        })
        .cloned()
        .collect();
    let identity = resolver.resolve_item(&base_type, &name, rarity.as_deref(), depth > 0)?;
    Ok(CapturedItem {
        item_id: opt_str(o, "id", path, 64)?
            .map(|s| hex_id(s, &format!("{path}.id")))
            .transpose()?,
        realm,
        verified_flag: req_bool(o, "verified", path)?,
        identified: req_bool(o, "identified", path)?,
        name,
        base_type,
        rarity,
        type_line: required(o, "typeLine", path, MAX_STRING)?,
        ilvl: required_uint(o, "ilvl", path)?,
        display_item_level: uint(o, "itemLevel", path)?,
        grid_width: required_uint(o, "w", path)?,
        grid_height: required_uint(o, "h", path)?,
        frame_type_id: required(o, "frameTypeId", path, MAX_ID)?,
        location,
        identity,
        socket_index: uint(o, "socket", path)?,
        properties,
        mod_lines,
        text_mods,
        true_flags: always_true_flags(o, TRUE_FLAGS, path)?,
        sockets: list(o, "sockets", path, 128, parse_socket)?,
        socketed_items: list(o, "socketedItems", path, 128, |v, p| {
            parse_item(v, p, resolver, depth + 1)
        })?,
        icon: required(o, "icon", path, MAX_STRING)?,
        art_filename: opt_str(o, "artFilename", path, MAX_STRING)?,
        unprojected_fields,
    })
}

/// Parse a *local file* explicitly selected as a PoE2 character response. A
/// valid shape is not proof of server authentication or an actual capture.
pub fn parse_character_gear(
    bytes: &[u8],
    resolver: &impl ItemResolver,
) -> Result<CharacterCapture, ImportError> {
    if bytes.len() > MAX_BYTES {
        return Err(fail("$", "file exceeds 2 MiB limit"));
    }
    let source_sha256 = format!("{:x}", Sha256::digest(bytes));
    let bytes = bytes.strip_prefix(&[0xEF, 0xBB, 0xBF]).unwrap_or(bytes);
    let StrictJson(doc) = serde_json::from_slice(bytes).map_err(|e| fail("$", e.to_string()))?;
    let root = object(&doc, "$")?;
    let path = "$.character";
    let c = object(
        root.get("character")
            .ok_or_else(|| fail(path, "missing character"))?,
        path,
    )?;
    let equipment = list(c, "equipment", path, 128, |v, p| {
        parse_item(v, p, resolver, 0)
    })?;
    let mut known = BTreeSet::new();
    let mut ids = BTreeSet::new();
    for row in equipment.iter().flatten() {
        if row.location.slot.is_some_and(|s| !known.insert(s)) {
            return Err(fail(path, "duplicate mapped equipment slot"));
        }
        if row
            .item_id
            .as_ref()
            .is_some_and(|id| !ids.insert(id.to_ascii_lowercase()))
        {
            return Err(fail(path, "duplicate equipment item id"));
        }
    }
    let realm = required(c, "realm", path, MAX_ID)?;
    if !matches!(realm.as_str(), "pc" | "xbox" | "sony" | "poe2") {
        return Err(fail(path, "unrecognised character realm"));
    }
    let level = required_uint(c, "level", path)?;
    if !(1..=100).contains(&level) {
        return Err(fail(path, "character level outside 1..=100"));
    }
    let mut unimported_domains = BTreeMap::new();
    for key in [
        "skills",
        "jewels",
        "squire",
        "inventory",
        "rucksack",
        "guardian",
        "wickerman",
    ] {
        if let Some(v) = c.get(key).filter(|v| !v.is_null()) {
            let rows = v
                .as_array()
                .ok_or_else(|| fail(&format!("{path}.{key}"), "expected array"))?;
            unimported_domains.insert(key.to_owned(), rows.len());
        }
    }
    if let Some(v) = c.get("passives").filter(|v| !v.is_null()) {
        object(v, &format!("{path}.passives"))?;
        unimported_domains.insert("passives".to_owned(), 1);
    }
    Ok(CharacterCapture {
        source: ENDPOINT,
        source_sha256,
        character_id: hex_id(required(c, "id", path, 64)?, &format!("{path}.id"))?,
        name: required(c, "name", path, MAX_STRING)?,
        realm,
        class: required(c, "class", path, MAX_ID)?,
        league: opt_str(c, "league", path, MAX_STRING)?,
        level,
        experience: c
            .get("experience")
            .and_then(Value::as_u64)
            .ok_or_else(|| fail(path, "missing uint experience"))?,
        equipment,
        unimported_domains,
    })
}
