//! Strict verified reading of a versioned game-source ZIP. No archive member
//! is extracted to a filesystem path. Only known source tables are returned
//! for normalization, while every minified member must pass its manifest pin.
use super::client_source::{SourceRelease, manifest};
use serde_json::Value;
use sha2::{Digest, Sha256};
use std::collections::{BTreeMap, BTreeSet};
use std::io::{Cursor, Read};

const MAX_MEMBER: u64 = 64 * 1024 * 1024;
const MAX_UNCOMPRESSED: u64 = 512 * 1024 * 1024;
const MAX_MEMBERS: usize = 8192;
pub(crate) const TABLES: &[&str] = &[
    "base_items.min.json",
    "item_classes.min.json",
    "skill_gems.min.json",
    "skills.min.json",
    "uniques.min.json",
    "unique_details.min.json",
    "augments.min.json",
    "mods.min.json",
    "mods_by_base.min.json",
    "stats.min.json",
    "minion_stats.min.json",
    "monsters.min.json",
    "default_monster_stats.min.json",
    "level_scaling.min.json",
    "characters.min.json",
    "ascendancies.min.json",
    "game_constants.min.json",
    "character_constants.min.json",
    "passive_skill_trees/Default.min.json",
    "passive_skill_trees/Atlas.min.json",
];

const CALCULATOR_TABLES: &[&str] = &[
    "calculator/Minions.min.json",
    "calculator/Spectres.min.json",
    "calculator/Misc.min.json",
    "calculator/Costs.min.json",
    "calculator/Gems.min.json",
    "calculator/Skills/minion.min.json",
    "calculator/Skills/spectre.min.json",
    "calculator/Skills/act_str.min.json",
    "calculator/Skills/act_dex.min.json",
    "calculator/Skills/act_int.min.json",
    "calculator/Skills/other.min.json",
    "calculator/Skills/sup_str.min.json",
    "calculator/Skills/sup_dex.min.json",
    "calculator/Skills/sup_int.min.json",
];

/// Exact official exporter raw tables needed to resolve companion ownership
/// independently of the calculator exporter's curated actor list. The tables
/// are optional for immutable historical acquisitions, never synthesized.
pub(crate) const COMPANION_RAW_TABLES: &[&str] = &[
    "raw-tables/GrantedEffects.min.json",
    "raw-tables/MonsterVarieties.min.json",
    "raw-tables/MonsterTypes.min.json",
    "raw-tables/MinionType.min.json",
    "raw-tables/MercenaryCompanionVarieties.min.json",
];

pub(crate) const COMPANION_INVENTORY_TABLES: &[&str] = &[
    "raw-tables/Inventories.min.json",
    "raw-tables/WieldableClasses.min.json",
    "raw-tables/ItemClasses.min.json",
];

pub(crate) fn companion_table_names(report: &Value) -> Vec<&'static str> {
    let mut names = COMPANION_RAW_TABLES.to_vec();
    if report["tables_written"].as_u64()
        == Some((COMPANION_RAW_TABLES.len() + COMPANION_INVENTORY_TABLES.len()) as u64)
    {
        names.extend(COMPANION_INVENTORY_TABLES);
    }
    names
}

pub(crate) fn checked_companion_report(report: &Value, version: &str) -> bool {
    report["game"] == "PoE 2"
        && report["version"] == version
        && report["formats"] == serde_json::json!(["json"])
        && report["tables_written"].as_u64() == Some(companion_table_names(report).len() as u64)
        && report["tables_failed"]
            .as_array()
            .is_some_and(Vec::is_empty)
        && report["tables_left_out"]
            .as_array()
            .is_some_and(Vec::is_empty)
}

fn exact_rows(value: &Value, allow_empty: bool) -> Result<BTreeMap<&str, &Value>, String> {
    let rows = value
        .as_array()
        .filter(|v| allow_empty || !v.is_empty())
        .ok_or("Missing raw companion table rows.")?;
    let mut ids = BTreeMap::new();
    for row in rows {
        let id = row["Id"]
            .as_str()
            .filter(|s| !s.is_empty() && s.len() <= 512 && !s.chars().any(char::is_control))
            .ok_or("Invalid raw companion stable ID.")?;
        if ids.insert(id, row).is_some() {
            return Err("Duplicate raw companion stable ID.".into());
        }
    }
    Ok(ids)
}

fn exact_ref<'a>(value: &'a Value, table: &str) -> Result<&'a str, String> {
    if value["TableName"] != table {
        return Err("Raw companion foreign table identity differs.".into());
    }
    value["Id"]
        .as_str()
        .ok_or("Missing raw companion foreign stable ID.".into())
}

/// Validate all references across the five exact tables, variable rows
/// included. A skill name or a calculator row's similar label is not a link.
pub(crate) fn verify_companion_tables(tables: &BTreeMap<String, Value>) -> Result<(), String> {
    let get = |name| tables.get(name).ok_or("Missing raw companion table.");
    let grants = exact_rows(get(COMPANION_RAW_TABLES[0])?, false)?;
    let monsters = exact_rows(get(COMPANION_RAW_TABLES[1])?, false)?;
    let types = exact_rows(get(COMPANION_RAW_TABLES[2])?, false)?;
    let minion_types = exact_rows(get(COMPANION_RAW_TABLES[3])?, false)?;
    let varieties = exact_rows(get(COMPANION_RAW_TABLES[4])?, true)?;
    for grant in grants.values() {
        if let Some(value) = grant.get("MinionType").filter(|v| !v.is_null())
            && !minion_types.contains_key(exact_ref(value, "MinionType")?)
        {
            return Err("Raw GrantedEffects minion-type reference not found.".into());
        }
    }
    for monster in monsters.values() {
        if !types.contains_key(exact_ref(&monster["MonsterType"], "MonsterTypes")?) {
            return Err("Raw MonsterVarieties monster-type reference not found.".into());
        }
        let actions = &monster["GrantedEffects"];
        if actions.as_array().is_some_and(Vec::is_empty) {
            continue;
        }
        if actions["TableName"] != "GrantedEffects" {
            return Err("Raw actor granted-effect table identity differs.".into());
        }
        let ids = actions["Ids"]
            .as_array()
            .ok_or("Missing raw actor granted-effect IDs.")?;
        if ids
            .iter()
            .any(|id| id.as_str().is_none_or(|id| !grants.contains_key(id)))
        {
            return Err("Raw actor granted-effect reference not found.".into());
        }
    }
    for variety in varieties.values() {
        if !monsters.contains_key(exact_ref(&variety["MonsterVariety"], "MonsterVarieties")?) {
            return Err("Raw mercenary companion variety reference not found.".into());
        }
    }
    if COMPANION_INVENTORY_TABLES
        .iter()
        .any(|name| tables.contains_key(*name))
    {
        let inventories = exact_rows(get(COMPANION_INVENTORY_TABLES[0])?, false)?;
        let classes = exact_rows(get(COMPANION_INVENTORY_TABLES[2])?, false)?;
        let wieldables = get(COMPANION_INVENTORY_TABLES[1])?
            .as_array()
            .filter(|v| !v.is_empty())
            .ok_or("Missing raw wieldable class rows.")?;
        let mut seen = BTreeSet::new();
        for inv in inventories.values() {
            if inv["InventoryIdKey"].as_u64().is_none()
                || inv["InventoryTypeKey"]["TableName"] != "InventoryType"
                || inv["InventoryTypeKey"]["RowIndex"].as_u64().is_none()
            {
                return Err("Invalid raw inventory key or type identity.".into());
            }
        }
        for row in wieldables {
            let id = exact_ref(&row["ItemClass"], "ItemClasses")?;
            if !classes.contains_key(id) || !seen.insert(id) || !row["TwoWeaponSlots"].is_boolean()
            {
                return Err("Invalid raw wieldable class or duplicate identity.".into());
            }
        }
    }
    Ok(())
}

#[derive(Debug)]
pub struct VerifiedSourceTables {
    pub release: SourceRelease,
    pub verified_members: usize,
    pub tables: BTreeMap<String, Value>,
}
struct Member {
    bytes: u64,
    sha: String,
}
fn sha(raw: &[u8]) -> String {
    format!("{:x}", Sha256::digest(raw))
}
pub(crate) fn safe_name(n: &str) -> bool {
    n.ends_with(".min.json")
        && !n.contains('\\')
        && !n.contains(':')
        && n.split('/')
            .all(|c| !c.is_empty() && c != "." && c != ".." && !c.chars().any(char::is_control))
}
fn members(raw: &[u8]) -> Result<BTreeMap<String, Member>, String> {
    let v: Value = serde_json::from_slice(raw).map_err(|e| e.to_string())?;
    let list = v["files"]
        .as_array()
        .ok_or("Missing source manifest member list.")?;
    if list.len() > MAX_MEMBERS {
        return Err("Source manifest exceeds member limit.".into());
    }
    let mut expected = BTreeMap::new();
    let mut total = 0_u64;
    for file in list {
        let Some(m) = file.get("min") else {
            continue;
        };
        let name = m["path"]
            .as_str()
            .filter(|n| safe_name(n))
            .ok_or("Invalid minified source member name.")?;
        let bytes = m["bytes"]
            .as_u64()
            .filter(|n| *n <= MAX_MEMBER)
            .ok_or("Source member exceeds size limit.")?;
        let hash = m["sha256"]
            .as_str()
            .filter(|h| {
                h.len() == 64
                    && h.bytes()
                        .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
            })
            .ok_or("Invalid member SHA-256.")?;
        total = total
            .checked_add(bytes)
            .filter(|n| *n <= MAX_UNCOMPRESSED)
            .ok_or("Source manifest exceeds uncompressed size budget.")?;
        if expected
            .insert(
                name.to_owned(),
                Member {
                    bytes,
                    sha: hash.into(),
                },
            )
            .is_some()
        {
            return Err("Duplicate source manifest path.".into());
        }
    }
    if expected.is_empty() {
        return Err("No minified data files in source manifest.".into());
    }
    Ok(expected)
}
fn read_members_into(
    release: &SourceRelease,
    raw_manifest: &[u8],
    raw_archive: &[u8],
    needed: &[&str],
    destination: Option<&std::path::Path>,
) -> Result<VerifiedSourceTables, String> {
    if manifest(&release.version, raw_manifest)? != *release
        || raw_archive.len() as u64 != release.bytes
        || sha(raw_archive) != release.sha256
    {
        return Err("Source receipt or archive changed before normalization.".into());
    }
    let expected = members(raw_manifest)?;
    if needed.iter().any(|name| !expected.contains_key(*name)) {
        return Err("A required normalization table is absent in this source version.".into());
    }
    let mut zip = zip::ZipArchive::new(Cursor::new(raw_archive)).map_err(|e| e.to_string())?;
    if zip.len() != expected.len() {
        return Err("ZIP inventory differs from the exact source manifest.".into());
    }
    let prefix = format!("poe2-{}/", release.version);
    let mut seen = BTreeSet::new();
    let mut tables = BTreeMap::new();
    for i in 0..zip.len() {
        let mut f = zip.by_index(i).map_err(|e| e.to_string())?;
        let name = f
            .name()
            .map_err(|e| e.to_string())?
            .strip_prefix(&prefix)
            .filter(|n| safe_name(n))
            .ok_or("Unexpected or unsafe archive member.")?
            .to_owned();
        if !seen.insert(name.clone()) || !f.is_file() || f.enclosed_name().is_none() {
            return Err("Duplicate or non-regular source archive member.".into());
        }
        let info = expected
            .get(&name)
            .ok_or("Unlisted source archive member.")?;
        if f.size() != info.bytes {
            return Err(format!("Source member size mismatch: {name}."));
        }
        let mut raw = Vec::new();
        (&mut f)
            .take(info.bytes + 1)
            .read_to_end(&mut raw)
            .map_err(|e| e.to_string())?;
        if raw.len() as u64 != info.bytes || sha(&raw) != info.sha {
            return Err(format!("Source member SHA-256 mismatch: {name}."));
        }
        if let Some(output) = destination {
            // The caller supplies a new private scratch directory. All names
            // and lengths have already passed the exact manifest verification.
            use std::io::Write;
            let file = output.join(&name);
            std::fs::create_dir_all(file.parent().ok_or("Missing source member directory.")?)
                .map_err(|e| e.to_string())?;
            let mut out = std::fs::OpenOptions::new()
                .create_new(true)
                .write(true)
                .open(&file)
                .map_err(|e| e.to_string())?;
            out.write_all(&raw).map_err(|e| e.to_string())?;
        }
        if needed.contains(&name.as_str()) {
            let v =
                serde_json::from_slice(&raw).map_err(|e| format!("Invalid JSON in {name}: {e}"))?;
            tables.insert(name, v);
        }
    }
    if tables.len() != needed.len() || seen.len() != expected.len() {
        return Err("Incomplete verified source archive.".into());
    }
    Ok(VerifiedSourceTables {
        release: release.clone(),
        verified_members: seen.len(),
        tables,
    })
}

fn read_members(
    release: &SourceRelease,
    raw_manifest: &[u8],
    raw_archive: &[u8],
    needed: &[&str],
) -> Result<VerifiedSourceTables, String> {
    read_members_into(release, raw_manifest, raw_archive, needed, None)
}

/// Copy the exact already acquired minified files to private scratch only.
/// Recheck archive digest and every member's size and digest as it is copied.
/// No parsed table values accumulate in memory during this copy.
pub(crate) fn copy_verified_members(
    release: &SourceRelease,
    raw_manifest: &[u8],
    raw_archive: &[u8],
    destination: &std::path::Path,
) -> Result<usize, String> {
    let dir = std::fs::symlink_metadata(destination).map_err(|e| e.to_string())?;
    if !dir.is_dir()
        || dir.file_type().is_symlink()
        || std::fs::read_dir(destination)
            .map_err(|e| e.to_string())?
            .next()
            .is_some()
    {
        return Err("Source enrichment requires an empty private output directory.".into());
    }
    read_members_into(release, raw_manifest, raw_archive, &[], Some(destination))
        .map(|report| report.verified_members)
}

/// Re-open staged source using the exact same receipt; never trust the
/// existence of a cache file alone.
pub fn load_staged(
    staged: &super::client_source::StagedSource,
) -> Result<VerifiedSourceTables, String> {
    let dir = staged
        .archive
        .parent()
        .ok_or("Missing source staging directory.")?;
    let meta = std::fs::symlink_metadata(&staged.archive).map_err(|e| e.to_string())?;
    if !meta.is_file() || meta.len() != staged.release.bytes {
        return Err("Source archive changed before normalization.".into());
    }
    let path = dir.join("manifest.json");
    let meta = std::fs::symlink_metadata(&path).map_err(|e| e.to_string())?;
    if !meta.is_file() || meta.len() > 2 * 1024 * 1024 {
        return Err("Source manifest changed before normalization.".into());
    }
    let raw = std::fs::read(path).map_err(|e| e.to_string())?;
    let archive = std::fs::read(&staged.archive).map_err(|e| e.to_string())?;
    read_verified(&staged.release, &raw, &archive)
}

/// Reopen an immutable acquired source independently of the desktop session.
/// The trusted snapshot identity supplies both required digests.
pub fn open_verified_source(
    dir: &std::path::Path,
    version: &str,
    archive_sha: &str,
    manifest_sha: &str,
) -> Result<VerifiedSourceTables, String> {
    let read = |path: &std::path::Path, max: u64| -> Result<Vec<u8>, String> {
        let m = std::fs::symlink_metadata(path).map_err(|e| e.to_string())?;
        if !m.is_file() || m.len() > max {
            return Err("Invalid immutable source file.".into());
        }
        let b = std::fs::read(path).map_err(|e| e.to_string())?;
        if b.len() as u64 != m.len() {
            return Err("Immutable source file changed while reading.".into());
        }
        Ok(b)
    };
    let raw = read(&dir.join("manifest.json"), 2 * 1024 * 1024)?;
    let release = manifest(version, &raw)?;
    if release.sha256 != archive_sha || release.manifest_sha256 != manifest_sha {
        return Err("Source archive identity differs from trusted snapshot.".into());
    }
    let archive = read(&dir.join(&release.archive), 128 * 1024 * 1024)?;
    read_verified(&release, &raw, &archive)
}

pub fn read_verified(
    release: &SourceRelease,
    raw_manifest: &[u8],
    raw_archive: &[u8],
) -> Result<VerifiedSourceTables, String> {
    let m: Value = serde_json::from_slice(raw_manifest).map_err(|e| e.to_string())?;
    let mut needed = TABLES.to_vec();
    if m["source"]["calculator_report"].is_object() {
        needed.extend(CALCULATOR_TABLES);
    }
    let raw = &m["source"]["companion_tables_report"];
    let has_companion_tables = !raw.is_null();
    if has_companion_tables {
        if !checked_companion_report(raw, &release.version) {
            return Err("Incomplete or wrong-version raw companion table export.".into());
        }
        needed.extend(companion_table_names(raw));
        // The glossary was already authenticated as an archive member, but
        // earlier adapters did not retain its normalized contents. Old
        // immutable archives without this member remain replayable.
        if members(raw_manifest)?.contains_key("keywords.min.json") {
            needed.push("keywords.min.json");
        }
    } else if members(raw_manifest)?.keys().any(|n| {
        COMPANION_RAW_TABLES.contains(&n.as_str())
            || COMPANION_INVENTORY_TABLES.contains(&n.as_str())
    }) {
        return Err("Raw companion tables have no exact export report.".into());
    }
    if members(raw_manifest)?
        .keys()
        .any(|n| COMPANION_INVENTORY_TABLES.contains(&n.as_str()) && !needed.contains(&n.as_str()))
    {
        return Err("Raw inventory table members lack an expanded export report.".into());
    }
    let verified = read_members(release, raw_manifest, raw_archive, &needed)?;
    if has_companion_tables {
        verify_companion_tables(&verified.tables)?;
    }
    Ok(verified)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    use std::io::Write;
    fn fixture(
        name: &str,
        expected_name: &str,
        expected_bytes: &[u8],
        actual_bytes: &[u8],
    ) -> (SourceRelease, Vec<u8>, Vec<u8>) {
        let mut writer = zip::ZipWriter::new(Cursor::new(Vec::new()));
        writer
            .start_file(
                format!("poe2-1.0.1.1/{name}"),
                zip::write::SimpleFileOptions::default(),
            )
            .unwrap();
        writer.write_all(actual_bytes).unwrap();
        let data = writer.finish().unwrap().into_inner();
        let m=serde_json::to_vec(&json!({"game":"poe2","gameVersion":"1.0.1.1","archive":{"path":"poe2-1.0.1.1.zip","bytes":data.len(),"sha256":sha(&data)},"files":[{"min":{"path":expected_name,"bytes":expected_bytes.len(),"sha256":sha(expected_bytes)}}]})).unwrap();
        let release = manifest("1.0.1.1", &m).unwrap();
        (release, m, data)
    }
    #[test]
    fn raw_companion_foreign_identities_fail_closed() {
        let mut tables = BTreeMap::new();
        for (i, row) in [
            json!([{"Id":"summon","MinionType":{"TableName":"MinionType","Id":"fixed"}},{"Id":"hit"}]),
            json!([{"Id":"actor","MonsterType":{"TableName":"MonsterTypes","Id":"actorType"},"GrantedEffects":{"TableName":"GrantedEffects","Ids":["hit"]}}]),
            json!([{"Id":"actorType"}]),
            json!([{"Id":"fixed"}]),
            json!([{"Id":"variant","MonsterVariety":{"TableName":"MonsterVarieties","Id":"actor"}}]),
        ].into_iter().enumerate() {
            tables.insert(COMPANION_RAW_TABLES[i].into(), row);
        }
        assert!(verify_companion_tables(&tables).is_ok());
        let mut bad = tables.clone();
        bad.get_mut(COMPANION_RAW_TABLES[1]).unwrap()[0]["GrantedEffects"]["Ids"][0] =
            json!("wrong");
        assert!(verify_companion_tables(&bad).is_err());
        let mut bad = tables.clone();
        bad.get_mut(COMPANION_RAW_TABLES[0]).unwrap()[0]["MinionType"]["TableName"] =
            json!("Other");
        assert!(verify_companion_tables(&bad).is_err());
        let mut bad = tables;
        bad.get_mut(COMPANION_RAW_TABLES[3])
            .unwrap()
            .as_array_mut()
            .unwrap()
            .push(json!({"Id":"fixed"}));
        assert!(verify_companion_tables(&bad).is_err());
    }
    #[test]
    fn member_identity_hash_and_inventory_are_checked() {
        let name = "skills.min.json";
        let (r, m, z) = fixture(name, name, b"{}", b"{}");
        let o = read_members(&r, &m, &z, &[name]).unwrap();
        assert_eq!(o.verified_members, 1);
        assert_eq!(o.tables[name], json!({}));
        let (r, m, z) = fixture(name, name, b"{}", b"[]");
        assert!(read_members(&r, &m, &z, &[name]).is_err());
        let (r, m, z) = fixture("../skills.min.json", name, b"{}", b"{}");
        assert!(read_members(&r, &m, &z, &[name]).is_err());
        let (r, m, z) = fixture(name, name, b"{}", b"{}");
        assert!(read_members(&r, &m, &z, &["mods.min.json"]).is_err());
    }
    #[test]
    fn exact_verified_copy_never_overwrites_or_accepts_tampered_member() {
        let output =
            std::env::temp_dir().join(format!("eloom-verified-member-copy-{}", std::process::id()));
        std::fs::create_dir(&output).unwrap();
        let name = "raw-tables/X.min.json";
        let (r, m, z) = fixture(name, name, b"{}", b"{}");
        assert_eq!(copy_verified_members(&r, &m, &z, &output).unwrap(), 1);
        assert_eq!(std::fs::read(output.join(name)).unwrap(), b"{}");
        assert!(copy_verified_members(&r, &m, &z, &output).is_err());
        std::fs::remove_dir_all(&output).unwrap();
        std::fs::create_dir(&output).unwrap();
        let (r, m, z) = fixture(name, name, b"{}", b"[]");
        assert!(copy_verified_members(&r, &m, &z, &output).is_err());
        assert!(!output.join(name).exists());
        std::fs::remove_dir_all(&output).unwrap();
    }
    #[test]
    #[ignore = "requires exact recorded versioned source package"]
    fn actual_source_archive_all_members_and_required_tables() {
        let root = std::env::var("EXILE_VERIFIED_SOURCE_DIR").unwrap();
        let p = std::path::Path::new(&root);
        let m = std::fs::read(p.join("exiledata-manifest.json")).unwrap();
        let z = std::fs::read(p.join("exiledata-1.0.1.1.zip")).unwrap();
        let r = manifest("1.0.1.1", &m).unwrap();
        let data = read_verified(&r, &m, &z).unwrap();
        assert_eq!(data.verified_members, 989);
        assert_eq!(
            data.tables["skill_gems.min.json"]["Metadata/Items/Gem/SupportGemToxicResidue"]["base_item"]
                ["display_name"],
            "Toxic Residue"
        );
        println!(
            "{} members; {} selected tables",
            data.verified_members,
            data.tables.len()
        );
    }
}
