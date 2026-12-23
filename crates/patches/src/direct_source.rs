//! Independent direct CDN provider. GGPK Explorer is invoked as a separately
//! distributed executable (GPL-3.0); no GPL code is linked into this crate.
//! Exact executable/schema pins, an isolated profile, bounded completion,
//! official version recheck and complete export report precede normalization.
use crate::client_source::{StagedSource, manifest, official_version, source_directory};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::collections::BTreeMap;
use std::io::{Cursor, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::time::{Duration, Instant};

// Release v1.17.5, exact Linux package published by juddisjudd/ggpk-explorer.
const BINARY_SHA: &str = "4aa23d8d0d1036a9bc6ada5770114f1cea5c9867c2c894b38e6e960afe476bc3";
const SCHEMA_SHA: &str = "6f25e6da3117e96baa476754546331263607fbd37a42a84478ca1733282c32eb";
const MAX_FILE: u64 = 64 * 1024 * 1024;
const MAX_TOTAL: u64 = 512 * 1024 * 1024;
const MAX_FILES: usize = 8192;
const SEMANTIC_MODULES: &[&str] = &[
    "active_skill_types",
    "characters",
    "cost_types",
    "default_monster_stats",
    "flavour",
    "gem_tags",
    "item_classes",
    "keywords",
    "tags",
    "game_constants",
    "damage_calculation_types",
    "character_constants",
    "stats",
    "minion_stats",
    "attack_damage_scaling",
    "monsters",
    "level_scaling",
    "stat_translations",
    "base_items",
    "uniques",
    "unique_details",
    "augments",
    "mods",
    "mods_by_base",
    "skills",
    "skill_gems",
    "ascendancies",
    "buffs",
    "buff_visuals",
    "audio",
    "passives",
    "timeless_jewels",
    "jewel_slots",
    "world_areas",
    "endgame_maps",
    "essences",
    "liquid_emotions",
];

const CALCULATOR_MODULES: &[&str] = &[
    "skills",
    "minions",
    "costs",
    "misc",
    "bases",
    "stat_descriptions",
    "mods",
];
static RUN_ID: AtomicU64 = AtomicU64::new(0);

pub struct Companion {
    binary: PathBuf,
    schema: PathBuf,
}
fn sha(bytes: &[u8]) -> String {
    format!("{:x}", Sha256::digest(bytes))
}
fn regular_read(path: &Path, max: u64) -> Result<Vec<u8>, String> {
    let m = std::fs::symlink_metadata(path).map_err(|e| e.to_string())?;
    if !m.is_file() || m.len() > max {
        return Err("Invalid direct source file size or type.".into());
    }
    let b = std::fs::read(path).map_err(|e| e.to_string())?;
    if b.len() as u64 != m.len() {
        return Err("Direct source file changed while reading.".into());
    }
    Ok(b)
}
fn companion_at(dir: &Path) -> Result<Option<Companion>, String> {
    let binary = dir.join("ggpk-explorer");
    let schema = dir.join("exile-loom-dat-schema.json");
    if !binary.exists() && !schema.exists() {
        return Ok(None);
    }
    if sha(&regular_read(&binary, MAX_FILE)?) != BINARY_SHA
        || sha(&regular_read(&schema, MAX_FILE)?) != SCHEMA_SHA
    {
        return Err(
            "The direct CDN exporter or DAT schema differs from its reviewed pinned companion."
                .into(),
        );
    }
    Ok(Some(Companion { binary, schema }))
}
pub fn bundled_companion() -> Result<Option<Companion>, String> {
    let exe = std::env::current_exe().map_err(|e| e.to_string())?;
    companion_at(exe.parent().ok_or("Missing companion directory.")?)
}
fn collect(
    root: &Path,
    current: &Path,
    files: &mut BTreeMap<String, PathBuf>,
    depth: usize,
) -> Result<(), String> {
    if depth > 16 {
        return Err("Direct source nesting exceeds budget.".into());
    }
    for entry in std::fs::read_dir(current).map_err(|e| e.to_string())? {
        let entry = entry.map_err(|e| e.to_string())?;
        let ty = entry.file_type().map_err(|e| e.to_string())?;
        let file = entry.path();
        if ty.is_dir() {
            collect(root, &file, files, depth + 1)?;
        } else if ty.is_file() {
            let rel = file
                .strip_prefix(root)
                .map_err(|e| e.to_string())?
                .to_str()
                .ok_or("Non-UTF8 direct source filename.")?
                .to_owned();
            if !rel.ends_with(".min.json") {
                continue;
            }
            if !crate::source_tables::safe_name(&rel)
                || files.insert(rel, file).is_some()
                || files.len() > MAX_FILES
            {
                return Err("Invalid direct source inventory.".into());
            }
        } else {
            return Err("Unexpected nonregular direct source output.".into());
        }
    }
    Ok(())
}
fn report_for(root: &Path, version: &str, required_modules: &[&str]) -> Result<Value, String> {
    let r: Value = serde_json::from_slice(&regular_read(
        &root.join("export_report.json"),
        2 * 1024 * 1024,
    )?)
    .map_err(|e| e.to_string())?;
    if r["game"] != "PoE 2"
        || r["version"] != version
        || !r["modules_failed"]
            .as_object()
            .is_some_and(|o| o.is_empty())
        || !r["modules_run"].as_array().is_some_and(|rows| {
            let set = rows
                .iter()
                .filter_map(Value::as_str)
                .collect::<std::collections::BTreeSet<_>>();
            set.len() == rows.len()
                && required_modules
                    .iter()
                    .all(|required| set.contains(required))
        })
    {
        return Err(
            "Direct CDN exporter report is incomplete, wrong version or contains failed modules."
                .into(),
        );
    }
    Ok(r)
}
fn export_report(root: &Path, version: &str) -> Result<Value, String> {
    report_for(root, version, SEMANTIC_MODULES)
}
fn write_immutable(path: &Path, bytes: &[u8]) -> Result<(), String> {
    if path.exists() {
        return if regular_read(path, 128 * 1024 * 1024)? == bytes {
            Ok(())
        } else {
            Err("Direct source immutable artifact differs from input.".into())
        };
    }
    let tmp = path.with_extension(format!(
        "tmp-{}-{}",
        std::process::id(),
        RUN_ID.fetch_add(1, Ordering::Relaxed)
    ));
    let mut f = std::fs::OpenOptions::new()
        .create_new(true)
        .write(true)
        .open(&tmp)
        .map_err(|e| e.to_string())?;
    let result = (|| {
        f.write_all(bytes)?;
        f.sync_all()?;
        std::fs::hard_link(&tmp, path)
    })();
    let _ = std::fs::remove_file(tmp);
    result.map_err(|e| e.to_string())
}
fn package(
    root: &Path,
    output: &Path,
    version: &str,
    report: &Value,
    calculator_report: Option<&Value>,
) -> Result<StagedSource, String> {
    let mut files = BTreeMap::new();
    collect(output, output, &mut files, 0)?;
    if crate::source_tables::TABLES
        .iter()
        .any(|name| !files.contains_key(*name))
    {
        return Err("Required direct source normalization table is absent.".into());
    }
    let mut all = Vec::new();
    let mut total = 0_u64;
    let mut zip = zip::ZipWriter::new(Cursor::new(Vec::new()));
    let options = zip::write::SimpleFileOptions::default()
        .compression_method(zip::CompressionMethod::Deflated);
    for (name, path) in files {
        let bytes = regular_read(&path, MAX_FILE)?;
        total = total
            .checked_add(bytes.len() as u64)
            .filter(|n| *n <= MAX_TOTAL)
            .ok_or("Direct source uncompressed budget exceeded.")?;
        zip.start_file(format!("poe2-{version}/{name}"), options)
            .map_err(|e| e.to_string())?;
        zip.write_all(&bytes).map_err(|e| e.to_string())?;
        all.push(json!({"min":{"path":name,"bytes":bytes.len(),"sha256":sha(&bytes)}}));
    }
    let archive = zip.finish().map_err(|e| e.to_string())?.into_inner();
    let raw_manifest=serde_json::to_vec(&json!({"game":"poe2","gameVersion":version,"source":{"provider":"official_cdn","exporter":"ggpk-explorer-v1.17.5","binary_sha256":BINARY_SHA,"schema_sha256":SCHEMA_SHA,"report":report,"calculator_report":calculator_report},"archive":{"path":format!("poe2-{version}.zip"),"bytes":archive.len(),"sha256":sha(&archive)},"files":all})).map_err(|e|e.to_string())?;
    let release = manifest(version, &raw_manifest)?;
    // Independently parse all member pins and the actual consumer inputs before publishing.
    let checked = crate::source_tables::read_verified(&release, &raw_manifest, &archive)?;
    let dir = source_directory(root, &release)?;
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let path = dir.join(&release.archive);
    write_immutable(&path, &archive)?;
    write_immutable(&dir.join("manifest.json"), &raw_manifest)?;
    Ok(StagedSource {
        release,
        provider: "Direct official CDN",
        archive: path,
        verified_members: checked.verified_members,
        verified_tables: checked.tables.len(),
        normalized_gems: None,
        normalized_items: None,
        normalized_nodes: None,
        official_tree_nodes: None,
        official_tree_error: None,
        unique_templates: None,
        unique_base_identities: None,
        unique_reference_error: None,
    })
}
fn run_export(
    companion: &Companion,
    dir: &Path,
    version: &str,
    mode: &str,
    output: &Path,
    only: Option<&str>,
    cancel: &AtomicBool,
) -> Result<(), String> {
    let log = std::fs::File::create(dir.join(format!("{mode}.log"))).map_err(|e| e.to_string())?;
    let mut command = Command::new(&companion.binary);
    command
        .env_clear()
        .env("HOME", dir.join("home"))
        .env("XDG_CONFIG_HOME", dir.join("config"))
        .env("XDG_CACHE_HOME", dir.join("cache"))
        .env("XDG_DATA_HOME", dir.join("data"))
        .env("XDG_STATE_HOME", dir.join("state"))
        .env(
            "GGPK_EXPLORER_OVERRIDES",
            dir.join("config/schema_overrides.json"),
        )
        .env("PATH", "/usr/bin")
        .current_dir(dir)
        .args([
            mode,
            "--poe2",
            "--cdn",
            version,
            "--version",
            version,
            "--schema",
        ])
        .arg(&companion.schema)
        .arg("--flat");
    if let Some(modules) = only {
        command.args(["--only", modules]);
    } else {
        command.arg("--strip-null");
    }
    let mut child = command
        .arg("-o")
        .arg(output)
        .stdin(Stdio::null())
        .stdout(Stdio::from(log.try_clone().map_err(|e| e.to_string())?))
        .stderr(Stdio::from(log))
        .spawn()
        .map_err(|e| e.to_string())?;
    let deadline = Instant::now() + Duration::from_secs(360);
    loop {
        if cancel.load(Ordering::Relaxed) || Instant::now() >= deadline {
            let _ = child.kill();
            let _ = child.wait();
            return Err("Direct official CDN export cancelled or timed out.".into());
        }
        if let Some(status) = child.try_wait().map_err(|e| e.to_string())? {
            if !status.success() {
                return Err("Direct official CDN exporter did not complete successfully.".into());
            }
            break;
        }
        std::thread::sleep(Duration::from_millis(100));
    }
    Ok(())
}
pub fn acquire(
    root: &Path,
    companion: &Companion,
    cancel: &AtomicBool,
) -> Result<StagedSource, String> {
    let version = official_version()?;
    std::fs::create_dir_all(root).map_err(|e| e.to_string())?;
    let dir = root.join(format!(
        ".direct-export-{}-{}",
        std::process::id(),
        RUN_ID.fetch_add(1, Ordering::Relaxed)
    ));
    std::fs::create_dir(&dir).map_err(|e| e.to_string())?;
    let result = (|| {
        for name in ["home", "config", "cache", "data", "state", "output"] {
            std::fs::create_dir(dir.join(name)).map_err(|e| e.to_string())?;
        }
        let output = dir.join("output");
        run_export(
            companion,
            &dir,
            &version,
            "export-data",
            &output,
            None,
            cancel,
        )?;
        let report = export_report(&output, &version)?;
        let calculator = output.join("calculator");
        std::fs::create_dir(&calculator).map_err(|e| e.to_string())?;
        let modules = CALCULATOR_MODULES.join(",");
        run_export(
            companion,
            &dir,
            &version,
            "export-pob",
            &calculator,
            Some(&modules),
            cancel,
        )?;
        let calculator_report = report_for(&calculator, &version, CALCULATOR_MODULES)?;
        if official_version()? != version {
            return Err(
                "GGG client version changed during direct export. Pull the new version.".into(),
            );
        }
        package(root, &output, &version, &report, Some(&calculator_report))
    })();
    if result.is_ok() || cancel.load(Ordering::Relaxed) {
        let _ = std::fs::remove_dir_all(&dir);
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn direct_provider_refuses_missing_or_changed_companion_and_bad_reports() {
        let dir = std::env::temp_dir().join(format!(
            "eloom-direct-tests-{}-{}",
            std::process::id(),
            RUN_ID.fetch_add(1, Ordering::Relaxed)
        ));
        std::fs::create_dir(&dir).unwrap();
        assert!(companion_at(&dir).unwrap().is_none());
        std::fs::write(dir.join("ggpk-explorer"), b"forged").unwrap();
        assert!(companion_at(&dir).is_err());
        std::fs::write(dir.join("exile-loom-dat-schema.json"), b"forged schema").unwrap();
        assert!(companion_at(&dir).is_err());
        let report = json!({"game":"PoE 2","version":"1.0.1.1.2","modules_failed":{},"modules_run":SEMANTIC_MODULES});
        let path = dir.join("export_report.json");
        std::fs::write(&path, serde_json::to_vec(&report).unwrap()).unwrap();
        assert!(export_report(&dir, "1.0.1.1.2").is_ok());
        assert!(export_report(&dir, "1.0.1.1").is_err());
        let mut bad = report;
        bad["modules_failed"] = json!({"skills":"unsupported schema"});
        std::fs::write(&path, serde_json::to_vec(&bad).unwrap()).unwrap();
        assert!(export_report(&dir, "1.0.1.1.2").is_err());
        assert!(package(&dir, &dir, "1.0.1.1.2", &bad, None).is_err());
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
