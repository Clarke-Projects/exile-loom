//! Versioned, offline, gear-only evidence archive. Not a native build backup.
//! Hashes detect corruption, not authenticity. The original source SHA is an
//! observation from local bytes and cannot authenticate a GGG account.
use super::*;
use serde_json::json;
use std::io::Read;

const KIND: &str = "exile-loom-official-character-gear";
const LIMIT: usize = 4 * 1024 * 1024;
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WeaponSet {
    I,
    II,
}
impl CharacterCapture {
    /// Unknown aliases remain outside both known weapon sets. Shared gear is
    /// shown in each set, never copied or interpreted as a second item.
    pub fn gear_for(&self, set: WeaponSet) -> Option<Vec<&CapturedItem>> {
        self.equipment.as_ref().map(|rows| {
            rows.iter()
                .filter(|row| match row.location.slot {
                    Some(Slot::MainHandI | Slot::OffHandI) => set == WeaponSet::I,
                    Some(Slot::MainHandII | Slot::OffHandII) => set == WeaponSet::II,
                    Some(_) => true,
                    None => false,
                })
                .collect()
        })
    }
    pub fn unmapped_gear(&self) -> impl Iterator<Item = &CapturedItem> {
        self.equipment
            .iter()
            .flatten()
            .filter(|row| row.location.slot.is_none())
    }
}
fn digest(data: &[u8]) -> String {
    format!("{:x}", Sha256::digest(data))
}
fn catalog_pin(resolver: &CatalogResolver<'_>) -> Value {
    json!({
        "snapshot": resolver.pin.snapshot(),
        "module_rows_sha256": resolver.pin.module_rows_sha256(),
        "tree_rows_sha256": resolver.pin.tree_rows_sha256(),
    })
}
fn keep(v: &Value, keys: &[&str]) -> Value {
    let mut out = serde_json::Map::new();
    if let Some(fields) = v.as_object() {
        for &key in keys {
            if let Some(value) = fields.get(key) {
                out.insert(key.to_owned(), value.clone());
            }
        }
    }
    Value::Object(out)
}
fn project_item(v: &Value) -> Value {
    // All values were validated by the strict parser first. Keep only the
    // fields it actually checks; preserve unprojected field names as null.
    let mut out = keep(v, BASIC_FIELDS);
    for keys in [PROPERTY_FIELDS, MOD_FIELDS, TEXT_MOD_FIELDS, TRUE_FLAGS] {
        for &key in keys {
            if let Some(val) = v.get(key) {
                out[key] = val.clone();
            }
        }
    }
    for &key in PROPERTY_FIELDS {
        if let Some(rows) = out.get_mut(key).and_then(Value::as_array_mut) {
            for row in rows {
                *row = keep(
                    row,
                    &[
                        "name",
                        "values",
                        "displayMode",
                        "type",
                        "suffix",
                        "progress",
                        "icon",
                    ],
                );
            }
        }
    }
    for &key in MOD_FIELDS {
        if let Some(rows) = out.get_mut(key).and_then(Value::as_array_mut) {
            for row in rows {
                *row = keep(row, &["description", "flags", "image"]);
            }
        }
    }
    if let Some(rows) = out.get_mut("sockets").and_then(Value::as_array_mut) {
        for row in rows {
            *row = keep(row, &["group", "type", "item"]);
        }
    }
    if let Some(rows) = out.get_mut("socketedItems").and_then(Value::as_array_mut) {
        for row in rows {
            *row = project_item(row);
        }
    }
    for key in v.as_object().into_iter().flatten().map(|(key, _)| key) {
        if out.get(key).is_none() {
            out[key] = Value::Null;
        }
    }
    out
}
fn checked_document(bytes: &[u8]) -> Result<Value, ImportError> {
    let bytes = bytes.strip_prefix(&[0xEF, 0xBB, 0xBF]).unwrap_or(bytes);
    let StrictJson(doc) = serde_json::from_slice(bytes).map_err(|e| fail("$", e.to_string()))?;
    Ok(doc)
}
fn project_character(input: &Value) -> Value {
    let mut character = keep(
        input,
        &[
            "id",
            "name",
            "realm",
            "class",
            "league",
            "level",
            "experience",
            "equipment",
        ],
    );
    if let Some(rows) = character.get_mut("equipment").and_then(Value::as_array_mut) {
        for row in rows {
            *row = project_item(row);
        }
    }
    character
}
fn create_with_pin(
    bytes: &[u8],
    resolver: &impl ItemResolver,
    pin: Value,
) -> Result<(CharacterCapture, Vec<u8>), ImportError> {
    let capture = parse_character_gear(bytes, resolver)?;
    let doc = checked_document(bytes)?;
    let character = project_character(&doc["character"]);
    let payload = json!({
        "kind": KIND,
        "schema": 1,
        "source": ENDPOINT,
        "source_status": "local-json-unverified",
        "original_sha256": capture.source_sha256,
        "catalog": pin,
        "unimported_domains": capture.unimported_domains,
        "gear": {"character": character}
    });
    let gear = serde_json::to_vec(&payload["gear"]).map_err(|e| fail("$", e.to_string()))?;
    if gear.len() > MAX_BYTES {
        return Err(fail("$", "projected gear exceeds parser limit"));
    }
    let encoded = serde_json::to_vec(&payload).map_err(|e| fail("$", e.to_string()))?;
    let archive = serde_json::to_vec(&json!({"payload":payload,"payload_sha256":digest(&encoded)}))
        .map_err(|e| fail("$", e.to_string()))?;
    if archive.len() > LIMIT {
        return Err(fail("$", "archive exceeds 4 MiB limit"));
    }
    Ok((capture, archive))
}
pub fn create_archive(
    bytes: &[u8],
    resolver: &CatalogResolver<'_>,
) -> Result<(CharacterCapture, Vec<u8>), ImportError> {
    create_with_pin(bytes, resolver, catalog_pin(resolver))
}
fn open_with_pin(
    bytes: &[u8],
    resolver: &impl ItemResolver,
    pin: Value,
) -> Result<CharacterCapture, ImportError> {
    if bytes.len() > LIMIT {
        return Err(fail("$", "archive exceeds 4 MiB limit"));
    }
    let doc = checked_document(bytes)?;
    if object(&doc, "$")?.len() != 2 {
        return Err(fail("$", "unexpected archive fields"));
    }
    let payload = &doc["payload"];
    if object(payload, "payload")?.len() != 8 {
        return Err(fail("payload", "unexpected archive payload fields"));
    }
    let encoded = serde_json::to_vec(payload).map_err(|e| fail("$", e.to_string()))?;
    if doc["payload_sha256"] != digest(&encoded) {
        return Err(fail("$", "archive checksum differs"));
    }
    if payload["kind"] != KIND
        || payload["schema"] != 1
        || payload["source"] != ENDPOINT
        || payload["source_status"] != "local-json-unverified"
    {
        return Err(fail(
            "$",
            "unsupported character gear archive or provenance",
        ));
    }
    if payload["catalog"] != pin {
        return Err(fail(
            "catalog",
            "archive requires its original verified catalog",
        ));
    }
    let original = hex_id(
        required(
            object(payload, "payload")?,
            "original_sha256",
            "payload",
            64,
        )?,
        "payload.original_sha256",
    )?;
    if payload["gear"] != json!({"character": project_character(&payload["gear"]["character"])}) {
        return Err(fail(
            "payload.gear",
            "archive contains noncanonical or unrelated source data",
        ));
    }
    let gear = serde_json::to_vec(&payload["gear"]).map_err(|e| fail("$", e.to_string()))?;
    let mut capture = parse_character_gear(&gear, resolver)?;
    let domains = object(&payload["unimported_domains"], "payload.unimported_domains")?;
    for (key, value) in domains {
        if !matches!(
            key.as_str(),
            "skills"
                | "jewels"
                | "squire"
                | "inventory"
                | "rucksack"
                | "guardian"
                | "wickerman"
                | "passives"
        ) {
            return Err(fail("payload.unimported_domains", "unknown domain"));
        }
        let count = value
            .as_u64()
            .filter(|n| *n <= 8192)
            .ok_or_else(|| fail("payload.unimported_domains", "invalid count"))?;
        capture
            .unimported_domains
            .insert(key.clone(), count as usize);
    }
    capture.source_sha256 = original;
    Ok(capture)
}
pub fn open_archive(
    bytes: &[u8],
    resolver: &CatalogResolver<'_>,
) -> Result<CharacterCapture, ImportError> {
    open_with_pin(bytes, resolver, catalog_pin(resolver))
}
/// Bounded local read; never open a URI, device, or FIFO.
pub fn read_file(path: &Path) -> Result<Vec<u8>, Box<dyn std::error::Error>> {
    if !std::fs::metadata(path)?.is_file() {
        return Err("Select a regular local character JSON file.".into());
    }
    let mut out = Vec::new();
    std::fs::File::open(path)?
        .take((LIMIT + 1) as u64)
        .read_to_end(&mut out)?;
    if out.len() > LIMIT {
        return Err("Character gear archive exceeds 4 MiB.".into());
    }
    Ok(out)
}
/// Atomically publish to a NEW path only. Existing gear archives are never
/// replaced; private permissions are set before the temporary file is written.
pub fn save_new_file(path: &Path, bytes: &[u8]) -> Result<(), Box<dyn std::error::Error>> {
    use std::{
        io::Write,
        os::unix::fs::OpenOptionsExt,
        sync::atomic::{AtomicU64, Ordering},
    };
    if bytes.len() > LIMIT {
        return Err("Character gear archive exceeds 4 MiB.".into());
    }
    static NEXT: AtomicU64 = AtomicU64::new(0);
    let parent = path.parent().ok_or("Missing destination directory")?;
    let temp = parent.join(format!(
        ".exile-capture-{}-{}.tmp",
        std::process::id(),
        NEXT.fetch_add(1, Ordering::Relaxed)
    ));
    let mut file = std::fs::OpenOptions::new()
        .create_new(true)
        .write(true)
        .mode(0o600)
        .open(&temp)?;
    let result = (|| -> std::io::Result<()> {
        file.write_all(bytes)?;
        file.sync_all()?;
        std::fs::hard_link(&temp, path)?;
        Ok(())
    })();
    drop(file);
    let cleanup = std::fs::remove_file(&temp);
    result?;
    cleanup?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    const SAMPLE: &[u8] = include_bytes!("../../tests/fixtures/ggg-character-synthetic.json");
    #[test]
    fn archive_survives_roundtrip_without_crossing_weapon_sets() {
        let pin = json!({"synthetic":true});
        let (original, bytes) = create_with_pin(SAMPLE, &(), pin.clone()).unwrap();
        let recovered = open_with_pin(&bytes, &(), pin.clone()).unwrap();
        assert_eq!(original, recovered);
        let one = recovered.gear_for(WeaponSet::I).unwrap();
        let two = recovered.gear_for(WeaponSet::II).unwrap();
        assert!(one.iter().any(|r| r.location.slot == Some(Slot::MainHandI)));
        assert!(
            !one.iter()
                .any(|r| r.location.slot == Some(Slot::MainHandII))
        );
        assert!(
            two.iter()
                .any(|r| r.location.slot == Some(Slot::MainHandII))
        );
        assert!(!two.iter().any(|r| r.location.slot == Some(Slot::MainHandI)));
        assert_eq!(recovered.unmapped_gear().count(), 1);
        assert!(open_with_pin(&bytes, &(), json!({})).is_err());
        let mut bad: Value = serde_json::from_slice(&bytes).unwrap();
        bad["payload"]["gear"]["character"]["level"] = json!(1);
        assert!(open_with_pin(&serde_json::to_vec(&bad).unwrap(), &(), pin.clone()).is_err());
        let mut forged: Value = serde_json::from_slice(&bytes).unwrap();
        forged["payload"]["gear"]["character"]["equipment"][0]["extraAccountData"] =
            json!("unrelated");
        forged["payload_sha256"] = json!(digest(&serde_json::to_vec(&forged["payload"]).unwrap()));
        assert!(open_with_pin(&serde_json::to_vec(&forged).unwrap(), &(), pin).is_err());
    }
    #[test]
    fn archive_excludes_irrelevant_account_fields() {
        let mut doc: Value = serde_json::from_slice(SAMPLE).unwrap();
        doc["accountName"] = json!("PRIVATE_TEST_VALUE");
        doc["character"]["skills"] = json!([{"unrelated":"PRIVATE_TEST_VALUE"}]);
        doc["character"]["equipment"][0]["futureField"] = json!("PRIVATE_TEST_VALUE");
        let (original, bytes) =
            create_with_pin(&serde_json::to_vec(&doc).unwrap(), &(), json!({})).unwrap();
        assert!(!String::from_utf8_lossy(&bytes).contains("PRIVATE_TEST_VALUE"));
        assert_eq!(open_with_pin(&bytes, &(), json!({})).unwrap(), original);
    }
    #[test]
    fn new_capture_file_does_not_replace_existing() {
        let temp = std::env::temp_dir().join(format!(
            "exile-character-archive-test-{}",
            std::process::id()
        ));
        std::fs::create_dir(&temp).unwrap();
        let file = temp.join("capture.json");
        let (_, bytes) = create_with_pin(SAMPLE, &(), json!({})).unwrap();
        save_new_file(&file, &bytes).unwrap();
        assert_eq!(read_file(&file).unwrap(), bytes);
        assert!(save_new_file(&file, b"replacement").is_err());
        assert_eq!(std::fs::read(&file).unwrap(), bytes);
        use std::os::unix::fs::PermissionsExt;
        assert_eq!(
            std::fs::metadata(&file).unwrap().permissions().mode() & 0o777,
            0o600
        );
        assert_eq!(std::fs::read_dir(&temp).unwrap().count(), 1);
        std::fs::remove_dir_all(&temp).unwrap();
    }
}
