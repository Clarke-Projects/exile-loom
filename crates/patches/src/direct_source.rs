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
const COMPANION_TABLE_NAMES: &str = "GrantedEffects,MonsterVarieties,MonsterTypes,MinionType,MercenaryCompanionVarieties,Inventories,WieldableClasses,ItemClasses";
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
// The upstream binary contains third-party compression sources with
// separate restrictions. Do not redistribute it in Exile Loom packages:
// acquire the exact upstream release directly into the user's private cache.
const PACKAGE_SHA: &str = "a9e0e093a7b8ba3a63d2f78e69947fb9eda583056f3f29d432c273b24c9beb0c";
const PACKAGE_URL: &str = "https://github.com/juddisjudd/ggpk-explorer/releases/download/v1.17.5/ggpk-explorer-v1.17.5-linux-x64.deb";
const SCHEMA_ASSET: &[u8] =
    include_bytes!("../../../assets/patch-provider/dat-schema/schema.min.json.gz");

fn embedded_schema() -> Result<Vec<u8>, String> {
    use std::io::Read;
    let mut bytes = Vec::new();
    flate2::read::GzDecoder::new(SCHEMA_ASSET)
        .take(8 * 1024 * 1024 + 1)
        .read_to_end(&mut bytes)
        .map_err(|e| e.to_string())?;
    if bytes.len() > 8 * 1024 * 1024 || sha(&bytes) != SCHEMA_SHA {
        return Err("The embedded DAT schema failed its reviewed source pin.".into());
    }
    Ok(bytes)
}

fn ar_data(package: &[u8]) -> Result<&[u8], String> {
    let mut remaining = package
        .strip_prefix(b"!<arch>\n")
        .ok_or("Invalid upstream package signature.")?;
    let mut data = None;
    while !remaining.is_empty() {
        let header = remaining
            .get(..60)
            .ok_or("Truncated upstream package header.")?;
        if &header[58..60] != b"`\n" {
            return Err("Invalid upstream package member header.".into());
        }
        let name = std::str::from_utf8(&header[..16])
            .map_err(|e| e.to_string())?
            .trim()
            .trim_end_matches('/');
        let size = std::str::from_utf8(&header[48..58])
            .map_err(|e| e.to_string())?
            .trim()
            .parse::<usize>()
            .map_err(|e| e.to_string())?;
        let body = remaining
            .get(60..)
            .ok_or("Missing upstream package body.")?;
        let bytes = body
            .get(..size)
            .ok_or("Truncated upstream package member.")?;
        if name == "data.tar.xz" && data.replace(bytes).is_some() {
            return Err("Duplicate upstream package data member.".into());
        }
        let padded = size
            .checked_add(size % 2)
            .ok_or("Upstream package member size overflow.")?;
        remaining = body
            .get(padded..)
            .ok_or("Truncated upstream package padding.")?;
    }
    data.ok_or_else(|| "Exact upstream package data member missing.".into())
}

fn download_pinned(url: &str, path: &Path, digest: &str, limit: u64) -> Result<(), String> {
    let status = Command::new("/usr/bin/curl")
        .args([
            "-q",
            "--fail",
            "--silent",
            "--show-error",
            "--location",
            "--proto",
            "=https",
            "--proto-redir",
            "=https",
            "--max-redirs",
            "4",
            "--connect-timeout",
            "10",
            "--max-time",
            "90",
            "--max-filesize",
        ])
        .arg(limit.to_string())
        .arg("--output")
        .arg(path)
        .arg("--url")
        .arg(url)
        .stdin(Stdio::null())
        .status()
        .map_err(|e| e.to_string())?;
    if !status.success() || sha(&regular_read(path, limit)?) != digest {
        return Err(
            "The upstream direct-source companion download failed its exact SHA-256 pin.".into(),
        );
    }
    Ok(())
}

pub fn private_companion(root: &Path, cancel: &AtomicBool) -> Result<Companion, String> {
    use std::os::unix::fs::{DirBuilderExt, PermissionsExt};
    if let Some(companion) = bundled_companion()? {
        return Ok(companion);
    }
    if !cfg!(target_arch = "x86_64") {
        return Err(
            "The reviewed direct-source companion currently supports Linux x86_64 only.".into(),
        );
    }
    let dir = root.join("direct-provider-v1.17.5");
    if dir.exists() {
        return companion_at(&dir)?.ok_or("The private companion cache is incomplete.".into());
    }
    if cancel.load(Ordering::Relaxed) {
        return Err("Direct source acquisition cancelled.".into());
    }
    std::fs::create_dir_all(root).map_err(|e| e.to_string())?;
    let tmp = root.join(format!(
        ".direct-provider-{}-{}",
        std::process::id(),
        RUN_ID.fetch_add(1, Ordering::Relaxed)
    ));
    std::fs::DirBuilder::new()
        .mode(0o700)
        .create(&tmp)
        .map_err(|e| e.to_string())?;
    let result = (|| {
        let package = tmp.join("upstream.deb");
        download_pinned(PACKAGE_URL, &package, PACKAGE_SHA, 16 * 1024 * 1024)?;
        if cancel.load(Ordering::Relaxed) {
            return Err("Direct source acquisition cancelled.".into());
        }
        let schema = tmp.join("exile-loom-dat-schema.json");
        std::fs::write(&schema, embedded_schema()?).map_err(|e| e.to_string())?;
        let bytes = regular_read(&package, 16 * 1024 * 1024)?;
        let payload = tmp.join("data.tar.xz");
        std::fs::write(&payload, ar_data(&bytes)?).map_err(|e| e.to_string())?;
        for (member, file, mode) in [
            ("./usr/bin/ggpk-explorer", "ggpk-explorer", 0o700),
            (
                "./usr/share/doc/ggpk-explorer/copyright",
                "UPSTREAM-COPYRIGHT",
                0o600,
            ),
        ] {
            let output = Command::new("/usr/bin/tar")
                .arg("-xJOf")
                .arg(&payload)
                .arg(member)
                .stdin(Stdio::null())
                .output()
                .map_err(|e| e.to_string())?;
            if !output.status.success() || output.stdout.len() as u64 > MAX_FILE {
                return Err("Exact upstream companion extraction failed.".into());
            }
            let target = tmp.join(file);
            std::fs::write(&target, output.stdout).map_err(|e| e.to_string())?;
            std::fs::set_permissions(&target, std::fs::Permissions::from_mode(mode))
                .map_err(|e| e.to_string())?;
        }
        companion_at(&tmp)?.ok_or("Extracted companion missing.")?;
        std::fs::remove_file(package).map_err(|e| e.to_string())?;
        std::fs::remove_file(payload).map_err(|e| e.to_string())?;
        if cancel.load(Ordering::Relaxed) {
            return Err("Direct source acquisition cancelled.".into());
        }
        std::fs::rename(&tmp, &dir).map_err(|e| e.to_string())?;
        companion_at(&dir)?.ok_or("Private companion missing after promotion.".into())
    })();
    if result.is_err() {
        let _ = std::fs::remove_dir_all(&tmp);
    }
    result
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
/// Convert the pinned exporter's full raw JSON tables to minified archive
/// members without changing any values or foreign identities. The exact
/// raw-table report and cross-references must pass before packaging.
fn companion_tables(root: &Path, output: &Path, version: &str) -> Result<Value, String> {
    let report: Value = serde_json::from_slice(&regular_read(
        &root.join("export_report.json"),
        2 * 1024 * 1024,
    )?)
    .map_err(|e| e.to_string())?;
    if !crate::source_tables::checked_companion_report(&report, version) {
        return Err("Official raw companion table export is incomplete or wrong-version.".into());
    }
    let mut tables = BTreeMap::new();
    for name in crate::source_tables::companion_table_names(&report) {
        let stem = name
            .strip_prefix("raw-tables/")
            .and_then(|n| n.strip_suffix(".min.json"))
            .ok_or("Invalid raw table filename.")?;
        let data = regular_read(&root.join(format!("{stem}.json")), MAX_FILE)?;
        let value: Value = serde_json::from_slice(&data).map_err(|e| e.to_string())?;
        tables.insert(name.to_owned(), value);
    }
    crate::source_tables::verify_companion_tables(&tables)?;
    std::fs::create_dir(output.join("raw-tables")).map_err(|e| e.to_string())?;
    for (name, value) in tables {
        let bytes = serde_json::to_vec(&value).map_err(|e| e.to_string())?;
        std::fs::write(output.join(name), bytes).map_err(|e| e.to_string())?;
    }
    Ok(report)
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
    companion_tables_report: Option<&Value>,
    index: Option<&Value>,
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
    let raw_manifest=serde_json::to_vec(&json!({"game":"poe2","gameVersion":version,"source":{"provider":"official_cdn","exporter":"ggpk-explorer-v1.17.5","binary_sha256":BINARY_SHA,"schema_sha256":SCHEMA_SHA,"report":report,"calculator_report":calculator_report,"companion_tables_report":companion_tables_report,"index":index},"archive":{"path":format!("poe2-{version}.zip"),"bytes":archive.len(),"sha256":sha(&archive)},"files":all})).map_err(|e|e.to_string())?;
    let release = manifest(version, &raw_manifest)?;
    // Independently parse all member pins and the actual consumer inputs before publishing.
    let checked = crate::source_tables::read_verified(&release, &raw_manifest, &archive)?;
    let dir = source_directory(root, &release)?;
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let path = dir.join(&release.archive);
    write_immutable(&path, &archive)?;
    write_immutable(&dir.join("manifest.json"), &raw_manifest)?;
    if let Some(index) = index {
        let receipt = json!({"schema":1,"version":version,"archive_sha256":release.sha256,
            "manifest_sha256":release.manifest_sha256,"archive_bytes":release.bytes,
            "index_sha256":index["sha256"],"binary_sha256":BINARY_SHA,"schema_sha256":SCHEMA_SHA});
        save_acquisition(root, version, &receipt)?;
    }
    Ok(staged(release, path, &checked, "Direct official CDN"))
}

fn staged(
    release: crate::client_source::SourceRelease,
    path: PathBuf,
    checked: &crate::source_tables::VerifiedSourceTables,
    provider: &'static str,
) -> StagedSource {
    StagedSource {
        release,
        provider,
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
        activation_source: None,
    }
}
// The direct exporter writes pretty and minified tables, an index/cache,
/// then the independently generated calculator output. Keep a conservative
/// working-space budget before launching and a low-water reserve during it.
/// This is storage protection, not an estimate of the size of game data.
const EXPORT_START_FREE: u64 = 2 * 1024 * 1024 * 1024;
const EXPORT_LOW_WATER: u64 = 128 * 1024 * 1024;

#[cfg(unix)]
fn available_bytes(path: &Path) -> Result<u128, String> {
    use std::os::unix::ffi::OsStrExt;
    let path = std::ffi::CString::new(path.as_os_str().as_bytes())
        .map_err(|_| "Invalid direct source directory path.")?;
    let mut stat = std::mem::MaybeUninit::<libc::statvfs>::uninit();
    // SAFETY: the C string is terminated and the output points to writable,
    // correctly aligned storage. statvfs initializes it on success.
    if unsafe { libc::statvfs(path.as_ptr(), stat.as_mut_ptr()) } != 0 {
        return Err(format!(
            "Cannot check patch staging free space: {}",
            std::io::Error::last_os_error()
        ));
    }
    let stat = unsafe { stat.assume_init() };
    Ok(u128::from(stat.f_bavail) * u128::from(stat.f_frsize))
}

#[cfg(not(unix))]
fn available_bytes(_path: &Path) -> Result<u128, String> {
    Err("Direct CDN export requires a supported filesystem capacity check.".into())
}

fn require_space(available: u128, minimum: u64) -> Result<(), String> {
    if available < u128::from(minimum) {
        return Err(format!(
            "Not enough free space for patch staging: {} MiB available; at least {} MiB required. Free space and retry Pull. The active catalog is unchanged.",
            available / (1024 * 1024),
            minimum / (1024 * 1024)
        ));
    }
    Ok(())
}

fn wait_export(
    child: &mut std::process::Child,
    cancel: &AtomicBool,
    deadline: Instant,
    mut space: impl FnMut() -> Result<(), String>,
) -> Result<(), String> {
    let result = loop {
        if cancel.load(Ordering::Relaxed) || Instant::now() >= deadline {
            break Err("Direct official CDN export cancelled or timed out.".into());
        }
        match child.try_wait() {
            Ok(Some(status)) if status.success() => break Ok(()),
            Ok(Some(_)) => {
                break Err("Direct official CDN exporter did not complete successfully.".into());
            }
            Ok(None) => {}
            Err(e) => break Err(e.to_string()),
        }
        if let Err(e) = space() {
            break Err(e);
        }
        std::thread::sleep(Duration::from_millis(100));
    };
    if result.is_err() {
        // A failed capacity check or cancellation must not leave the exporter
        // running on exhausted storage. Reap only our own child process.
        let _ = child.kill();
        let _ = child.wait();
    }
    result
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
    require_space(available_bytes(dir)?, EXPORT_LOW_WATER)?;
    crate::resource_guard::before_heavy_phase()?;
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
    }
    if only.is_none() || mode == "export-tables" {
        command.arg("--strip-null");
    }
    crate::resource_guard::background_export(&mut command);
    let mut child = command
        .arg("-o")
        .arg(output)
        .stdin(Stdio::null())
        .stdout(Stdio::from(log.try_clone().map_err(|e| e.to_string())?))
        .stderr(Stdio::from(log))
        .spawn()
        .map_err(|e| e.to_string())?;
    let deadline = Instant::now() + Duration::from_secs(720);
    let mut pressure = crate::resource_guard::ExportPressure::new();
    wait_export(&mut child, cancel, deadline, || {
        pressure.check()?;
        require_space(available_bytes(dir)?, EXPORT_LOW_WATER)
    })?;
    require_space(available_bytes(dir)?, EXPORT_LOW_WATER)
}
// The official compressed index is currently ~143 MB. Preload it in
// bounded, independently checked HTTPS ranges instead of relying on the
// upstream process's single whole-body transfer. All ranges must refer to
// the same strong ETag and exact version; no partially downloaded index is
// ever visible to the exporter.
const INDEX_LIMIT: u64 = 512 * 1024 * 1024;

fn index_headers(raw: &[u8], code: &str) -> Result<BTreeMap<String, String>, String> {
    let text = std::str::from_utf8(raw).map_err(|e| e.to_string())?;
    let final_block = text
        .rfind("HTTP/")
        .map(|i| &text[i..])
        .ok_or("Missing official CDN HTTP status.")?;
    let mut lines = final_block.lines();
    let status = lines.next().ok_or("Missing official CDN HTTP status.")?;
    if status.split_whitespace().nth(1) != Some(code) || !status.starts_with("HTTP/") {
        return Err(format!("Unexpected official CDN status: {status}"));
    }
    let mut out = BTreeMap::new();
    for line in lines {
        if line.is_empty() {
            break;
        }
        let (key, value) = line
            .split_once(':')
            .ok_or("Malformed CDN response header.")?;
        let key = key.to_ascii_lowercase();
        if matches!(key.as_str(), "etag" | "content-length" | "content-range")
            && out.insert(key, value.trim().to_owned()).is_some()
        {
            return Err("Duplicate critical CDN index header.".into());
        }
    }
    Ok(out)
}

fn index_command(url: &str, cancel: &AtomicBool, args: &[&str]) -> Result<(), String> {
    let mut child = Command::new("/usr/bin/curl")
        .args([
            "-q",
            "--fail",
            "--silent",
            "--show-error",
            "--noproxy",
            "*",
            "--proto",
            "=https",
            "--no-location",
            "--connect-timeout",
            "20",
            "--max-time",
            "100",
            "--retry",
            "2",
            "--retry-all-errors",
            "--retry-delay",
            "1",
            "--retry-max-time",
            "320",
        ])
        .args(args)
        .arg("--url")
        .arg(url)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|e| e.to_string())?;
    loop {
        if cancel.load(Ordering::Relaxed) {
            let _ = child.kill();
            let _ = child.wait();
            return Err("Official CDN index download cancelled.".into());
        }
        if let Some(status) = child.try_wait().map_err(|e| e.to_string())? {
            return if status.success() {
                Ok(())
            } else {
                Err("Official CDN index request failed.".into())
            };
        }
        std::thread::sleep(Duration::from_millis(100));
    }
}

fn prefetch_index(dir: &Path, version: &str, cancel: &AtomicBool) -> Result<Value, String> {
    let url = format!("https://patch-poe2.poecdn.com/{version}/Bundles2/_.index.bin");
    let headers = dir.join("official-index.head");
    index_command(
        &url,
        cancel,
        &[
            "--head",
            "--output",
            headers.to_str().ok_or("Invalid index scratch path.")?,
        ],
    )?;
    let head = index_headers(&regular_read(&headers, 65536)?, "200")?;
    let length = head
        .get("content-length")
        .and_then(|s| s.parse::<u64>().ok())
        .filter(|n| (1..=INDEX_LIMIT).contains(n))
        .ok_or("Official CDN index size outside budget.")?;
    let etag = head
        .get("etag")
        .filter(|s| {
            (3..=128).contains(&s.len())
                && s.starts_with('"')
                && s.ends_with('"')
                && !s.chars().any(char::is_control)
                && !s[1..s.len() - 1].contains('"')
        })
        .ok_or("Official CDN index requires a strong ETag.")?
        .clone();
    // CDN connections can close after ~120 s even though the body is
    // valid. Small ranges and bounded waves avoid restarting a large body.
    let chunk = 4 * 1024 * 1024;
    let spans = (0..length)
        .step_by(chunk as usize)
        .map(|start| (start, (start + chunk).min(length) - 1))
        .collect::<Vec<_>>();
    let mut files = Vec::new();
    for (wave, batch) in spans.chunks(6).enumerate() {
        let completed = std::thread::scope(|scope| {
            let etag = &etag;
            let url = &url;
            let tasks = batch
                .iter()
                .enumerate()
                .map(|(i, &(start, end))| {
                    scope.spawn(move || {
                        let i = wave * 6 + i;
                        let part = dir.join(format!("index-part-{i}"));
                        let hdr = dir.join(format!("index-headers-{i}"));
                        let range = format!("{start}-{end}");
                        let length_limit = (end - start + 1).to_string();
                        let condition = format!("If-Match: {etag}");
                        index_command(
                            url,
                            cancel,
                            &[
                                "--range",
                                &range,
                                "--header",
                                &condition,
                                "--max-filesize",
                                &length_limit,
                                "--dump-header",
                                hdr.to_str().ok_or("Invalid index header path.")?,
                                "--output",
                                part.to_str().ok_or("Invalid index part path.")?,
                            ],
                        )?;
                        let got = index_headers(&regular_read(&hdr, 65536)?, "206")?;
                        if got.get("etag") != Some(etag)
                            || got.get("content-range") != Some(&format!("bytes {range}/{length}"))
                            || std::fs::metadata(&part).map_err(|e| e.to_string())?.len()
                                != end - start + 1
                        {
                            return Err(
                                "Official CDN index chunk identity or length mismatch.".into()
                            );
                        }
                        Ok(part)
                    })
                })
                .collect::<Vec<_>>();
            tasks
                .into_iter()
                .map(|t| {
                    t.join()
                        .map_err(|_| "Official CDN range task failed.".to_owned())?
                })
                .collect::<Result<Vec<PathBuf>, String>>()
        })?;
        files.extend(completed);
    }
    if cancel.load(Ordering::Relaxed) {
        return Err("Official CDN index download cancelled.".into());
    }
    let cache = dir.join("cache/Bundles2").join(version);
    std::fs::create_dir_all(&cache).map_err(|e| e.to_string())?;
    let temporary = cache.join(".index.partial");
    let mut out = std::fs::OpenOptions::new()
        .create_new(true)
        .write(true)
        .open(&temporary)
        .map_err(|e| e.to_string())?;
    let mut digest = Sha256::new();
    let mut written = 0u64;
    for part in &files {
        let bytes = regular_read(part, INDEX_LIMIT)?;
        digest.update(&bytes);
        written += bytes.len() as u64;
        out.write_all(&bytes).map_err(|e| e.to_string())?;
    }
    if written != length {
        return Err("Official CDN index assembly length mismatch.".into());
    }
    out.sync_all().map_err(|e| e.to_string())?;
    drop(out);
    std::fs::rename(temporary, cache.join("_.index.bin")).map_err(|e| e.to_string())?;
    for part in files {
        std::fs::remove_file(part).map_err(|e| e.to_string())?;
    }
    Ok(
        json!({"version":version,"bytes":length,"etag":etag,"sha256":format!("{:x}",digest.finalize())}),
    )
}

fn index_identity<'a>(version: &str, pin: &'a Value) -> Result<(&'a str, u64), String> {
    let digest = pin["sha256"]
        .as_str()
        .filter(|s| s.len() == 64 && s.bytes().all(|b| b.is_ascii_hexdigit()))
        .ok_or("Missing exact CDN index hash.")?;
    let size = pin["bytes"]
        .as_u64()
        .filter(|n| (1..=INDEX_LIMIT).contains(n))
        .ok_or("Missing exact CDN index size.")?;
    if pin["version"] != version
        || version.is_empty()
        || version.len() > 40
        || !version.bytes().all(|b| b.is_ascii_digit() || b == b'.')
        || version.split('.').any(str::is_empty)
    {
        return Err("Invalid exact CDN index version.".into());
    }
    Ok((digest, size))
}

fn checked_index(root: &Path, version: &str, pin: &Value) -> Result<PathBuf, String> {
    let (digest, size) = index_identity(version, pin)?;
    let path = root
        .join("art-index-cache")
        .join(version)
        .join(format!("{digest}.bin"));
    let bytes = regular_read(&path, INDEX_LIMIT)?;
    if bytes.len() as u64 != size || sha(&bytes) != digest {
        return Err(
            "Cached official CDN index differs from the verified source archive pin.".into(),
        );
    }
    Ok(path)
}

fn retain_index(root: &Path, work: &Path, version: &str, pin: &Value) -> Result<(), String> {
    let (digest, size) = index_identity(version, pin)?;
    let target = root
        .join("art-index-cache")
        .join(version)
        .join(format!("{digest}.bin"));
    if !target.exists() {
        let path = work
            .join("cache/Bundles2")
            .join(version)
            .join("_.index.bin");
        let bytes = regular_read(&path, INDEX_LIMIT)?;
        if bytes.len() as u64 != size || sha(&bytes) != digest {
            return Err("Official CDN index changed during export.".into());
        }
        std::fs::create_dir_all(target.parent().ok_or("Missing index destination.")?)
            .map_err(|e| e.to_string())?;
        std::fs::hard_link(path, &target).map_err(|e| e.to_string())?;
    }
    checked_index(root, version, pin).map(|_| ())
}

fn art_output_path(dds: &str) -> Option<String> {
    if !dds.starts_with("Art/")
        || !dds.ends_with(".dds")
        || dds.len() > 512
        || dds.contains('\\')
        || dds.chars().any(char::is_control)
        || dds
            .split('/')
            .any(|p| p.is_empty() || p == "." || p == "..")
    {
        return None;
    }
    Some(format!(
        "{}.webp",
        dds.strip_suffix(".dds")?.to_ascii_lowercase()
    ))
}

#[derive(Debug)]
pub struct ExactArt {
    pub dds: String,
    pub result: Result<Vec<u8>, String>,
}

/// Extract only catalog-attested DDS image identities. One sealed index
/// is reused across image requests; never extract audio or arbitrary files.
pub fn exact_art_batch(
    root: &Path,
    version: &str,
    index: &Value,
    paths: &[String],
    cancel: &dyn Fn() -> bool,
) -> Result<Vec<ExactArt>, String> {
    if paths.len() > 64 || paths.iter().any(|p| art_output_path(p).is_none()) {
        return Err("Artwork request outside the exact DDS scope.".into());
    }
    if official_version()? != version {
        return Err(
            "Official client version changed; activate the newer source before retrieving artwork."
                .into(),
        );
    }
    let companion = private_companion(root, &AtomicBool::new(cancel()))?;
    let cached = checked_index(root, version, index)?;
    let work = root.join(format!(
        ".direct-art-{}-{}",
        std::process::id(),
        RUN_ID.fetch_add(1, Ordering::Relaxed)
    ));
    std::fs::create_dir(&work).map_err(|e| e.to_string())?;
    let result = (|| {
        for name in ["home", "config", "cache", "data", "state", "out"] {
            std::fs::create_dir(work.join(name)).map_err(|e| e.to_string())?;
        }
        let cache = work.join("cache/Bundles2").join(version);
        std::fs::create_dir_all(&cache).map_err(|e| e.to_string())?;
        std::fs::hard_link(cached, cache.join("_.index.bin")).map_err(|e| e.to_string())?;
        let mut results = Vec::new();
        let mut total_bytes = 0usize;
        for dds in paths {
            if cancel() {
                return Err("Official artwork retrieval cancelled.".into());
            }
            let res = (|| {
                let output = work
                    .join("out")
                    .join(art_output_path(dds).ok_or("Invalid DDS identity.")?);
                crate::resource_guard::before_heavy_phase()?;
                let mut command = Command::new(&companion.binary);
                command
                    .env_clear()
                    .env("HOME", work.join("home"))
                    .env("XDG_CONFIG_HOME", work.join("config"))
                    .env("XDG_CACHE_HOME", work.join("cache"))
                    .env("XDG_DATA_HOME", work.join("data"))
                    .env("XDG_STATE_HOME", work.join("state"))
                    .env("PATH", "/usr/bin")
                    .current_dir(&work)
                    .args(["export", dds, "--poe2", "--cdn", version, "--schema"])
                    .arg(&companion.schema)
                    .args(["--textures", "webp", "-o"])
                    .arg(work.join("out"))
                    .stdin(Stdio::null())
                    .stdout(Stdio::null())
                    .stderr(Stdio::null());
                crate::resource_guard::background_export(&mut command);
                let mut child = command.spawn().map_err(|e| e.to_string())?;
                let deadline = Instant::now() + Duration::from_secs(120);
                let mut pressure = crate::resource_guard::ExportPressure::new();
                loop {
                    if cancel() || Instant::now() >= deadline {
                        let _ = child.kill();
                        let _ = child.wait();
                        return Err("Exact DDS transfer cancelled or timed out.".into());
                    }
                    if let Some(status) = child.try_wait().map_err(|e| e.to_string())? {
                        if !status.success() {
                            return Err("Official DDS export did not complete.".into());
                        }
                        break;
                    }
                    if let Err(e) = pressure.check() {
                        let _ = child.kill();
                        let _ = child.wait();
                        return Err(e);
                    }
                    std::thread::sleep(Duration::from_millis(100));
                }
                let bytes = regular_read(&output, 8 * 1024 * 1024)?;
                total_bytes = total_bytes
                    .checked_add(bytes.len())
                    .filter(|n| *n <= 32 * 1024 * 1024)
                    .ok_or("Official artwork size budget exceeded.")?;
                if bytes.len() < 16
                    || &bytes[..4] != b"RIFF"
                    || &bytes[8..12] != b"WEBP"
                    || u32::from_le_bytes(bytes[4..8].try_into().unwrap()) as usize + 8
                        != bytes.len()
                {
                    return Err(
                        "Exact extracted DDS does not contain a complete WebP image.".into(),
                    );
                }
                Ok(bytes)
            })();
            results.push(ExactArt {
                dds: dds.clone(),
                result: res,
            });
        }
        if official_version()? != version {
            return Err("Official client changed during artwork extraction.".into());
        }
        Ok(results)
    })();
    let _ = std::fs::remove_dir_all(&work);
    result
}

fn receipt_path(root: &Path, version: &str) -> PathBuf {
    root.join("direct-acquisition-receipts")
        .join(format!("{version}.json"))
}

fn save_acquisition(root: &Path, version: &str, receipt: &Value) -> Result<(), String> {
    let target = receipt_path(root, version);
    let parent = target
        .parent()
        .ok_or("Missing acquisition receipt parent.")?;
    std::fs::create_dir_all(parent).map_err(|e| e.to_string())?;
    let temp = parent.join(format!(
        ".{}-{}.tmp",
        std::process::id(),
        RUN_ID.fetch_add(1, Ordering::Relaxed)
    ));
    let mut f = std::fs::OpenOptions::new()
        .create_new(true)
        .write(true)
        .open(&temp)
        .map_err(|e| e.to_string())?;
    let b = serde_json::to_vec(receipt).map_err(|e| e.to_string())?;
    let result = f
        .write_all(&b)
        .and_then(|()| f.sync_all())
        .and_then(|()| std::fs::rename(&temp, &target))
        .and_then(|()| std::fs::File::open(parent)?.sync_all());
    if result.is_err() {
        let _ = std::fs::remove_file(temp);
    }
    result.map_err(|e| e.to_string())
}

enum SourceResume {
    Complete(Box<StagedSource>),
    Enrich {
        release: crate::client_source::SourceRelease,
        archive: PathBuf,
        raw_manifest: Vec<u8>,
        manifest: Value,
    },
}
/// Resume only a completed, independently recorded direct acquisition of
/// precisely the current official version. Every manifest/ZIP member and
/// the acquired index are rechecked. A changed CDN index triggers a new
/// acquisition; a corrupt local receipt fails closed instead of being used.
fn resume(root: &Path, version: &str, cancel: &AtomicBool) -> Result<Option<SourceResume>, String> {
    let rpath = receipt_path(root, version);
    if !rpath.exists() {
        return Ok(None);
    }
    let raw = regular_read(&rpath, 8192)?;
    let receipt: Value = serde_json::from_slice(&raw).map_err(|e| e.to_string())?;
    if receipt["schema"] != 1
        || receipt["version"] != version
        || receipt["binary_sha256"] != BINARY_SHA
        || receipt["schema_sha256"] != SCHEMA_SHA
    {
        return Err("Direct acquisition receipt does not match the reviewed provider.".into());
    }
    let digest = |key: &str| {
        receipt[key]
            .as_str()
            .filter(|s| s.len() == 64 && s.bytes().all(|b| b.is_ascii_hexdigit()))
            .map(str::to_owned)
            .ok_or("Missing exact direct acquisition receipt hash.".to_owned())
    };
    let release = crate::client_source::SourceRelease {
        version: version.into(),
        archive: format!("poe2-{version}.zip"),
        bytes: receipt["archive_bytes"]
            .as_u64()
            .filter(|n| (1..=128 * 1024 * 1024).contains(n))
            .ok_or("Invalid acquisition archive size.")?,
        sha256: digest("archive_sha256")?,
        manifest_sha256: digest("manifest_sha256")?,
    };
    let dir = source_directory(root, &release)?;
    let raw_manifest = regular_read(&dir.join("manifest.json"), 2 * 1024 * 1024)?;
    if manifest(version, &raw_manifest)? != release {
        return Err("Direct acquisition manifest pin differs.".into());
    }
    let m: Value = serde_json::from_slice(&raw_manifest).map_err(|e| e.to_string())?;
    if m["source"]["provider"] != "official_cdn"
        || m["source"]["binary_sha256"] != BINARY_SHA
        || m["source"]["schema_sha256"] != SCHEMA_SHA
        || m["source"]["index"]["sha256"] != digest("index_sha256")?
    {
        return Err("Direct acquisition source identity differs.".into());
    }
    checked_index(root, version, &m["source"]["index"])?;
    let probe = dir.join(format!(
        ".index-head-{}-{}",
        std::process::id(),
        RUN_ID.fetch_add(1, Ordering::Relaxed)
    ));
    let status = index_command(
        &format!("https://patch-poe2.poecdn.com/{version}/Bundles2/_.index.bin"),
        cancel,
        &[
            "--head",
            "--output",
            probe.to_str().ok_or("Invalid index HEAD path.")?,
        ],
    )
    .and_then(|()| index_headers(&regular_read(&probe, 65536)?, "200"));
    let _ = std::fs::remove_file(probe);
    let current = status?;
    if current.get("etag").map(String::as_str) != m["source"]["index"]["etag"].as_str()
        || current
            .get("content-length")
            .and_then(|v| v.parse::<u64>().ok())
            != m["source"]["index"]["bytes"].as_u64()
    {
        return Ok(None);
    }
    let path = dir.join(&release.archive);
    let archive = regular_read(&path, 128 * 1024 * 1024)?;
    let checked = crate::source_tables::read_verified(&release, &raw_manifest, &archive)?;
    if official_version()? != version {
        return Err("Official client changed during verified source resume.".into());
    }
    // A previous five-table acquisition is a verified same-version source,
    // not missing game data. Enrich only the newly required inventory tables
    // instead of repeating the high-memory semantic/calculator exports.
    let count =
        crate::source_tables::companion_table_names(&m["source"]["companion_tables_report"]).len();
    let expected = crate::source_tables::COMPANION_RAW_TABLES.len()
        + crate::source_tables::COMPANION_INVENTORY_TABLES.len();
    if count != expected {
        if crate::source_tables::checked_companion_report(
            &m["source"]["companion_tables_report"],
            version,
        ) && count == crate::source_tables::COMPANION_RAW_TABLES.len()
            && m["source"]["calculator_report"].is_object()
            && m["source"]["report"].is_object()
        {
            return Ok(Some(SourceResume::Enrich {
                release,
                archive: path,
                raw_manifest,
                manifest: m,
            }));
        }
        return Ok(None);
    }
    Ok(Some(SourceResume::Complete(Box::new(staged(
        release,
        path,
        &checked,
        "Direct official CDN (reverified acquired source)",
    )))))
}

/// Only remove the staging directory created for this invocation. Verified
/// promoted archives, receipts and the active catalog are siblings.
fn finish_acquisition<T>(
    dir: &Path,
    version: &str,
    result: Result<T, String>,
) -> Result<T, String> {
    let cleanup = std::fs::remove_dir_all(dir);
    match (result, cleanup) {
        (Ok(staged), Ok(())) => Ok(staged),
        (Ok(staged), Err(cleanup)) => {
            eprintln!("Verified source staged, but temporary export cleanup failed: {cleanup}");
            Ok(staged)
        }
        (Err(e), Ok(())) => Err(format!("GGG live client {version}: {e}")),
        (Err(e), Err(cleanup)) => Err(format!(
            "GGG live client {version}: {e}; temporary export cleanup failed: {cleanup}"
        )),
    }
}

pub fn acquire(
    root: &Path,
    companion: &Companion,
    cancel: &AtomicBool,
) -> Result<StagedSource, String> {
    crate::resource_guard::before_heavy_phase()?;
    let version = official_version()?;
    let resume =
        resume(root, &version, cancel).map_err(|e| format!("GGG live client {version}: {e}"))?;
    let enrich = match resume {
        Some(SourceResume::Complete(source)) => return Ok(*source),
        Some(SourceResume::Enrich {
            release,
            archive,
            raw_manifest,
            manifest,
        }) => Some((release, archive, raw_manifest, manifest)),
        None => None,
    };
    std::fs::create_dir_all(root).map_err(|e| e.to_string())?;
    require_space(available_bytes(root)?, EXPORT_START_FREE)?;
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
        if let Some((release, archive, raw_manifest, old)) = enrich {
            let index = &old["source"]["index"];
            let cached = checked_index(root, &version, index)?;
            let index_dir = dir.join("cache/Bundles2").join(&version);
            std::fs::create_dir_all(&index_dir).map_err(|e| e.to_string())?;
            // Private copy rather than a hardlink: the exporter cannot mutate
            // the immutable cached index. No network download of the index.
            std::fs::copy(&cached, index_dir.join("_.index.bin")).map_err(|e| e.to_string())?;
            let output = dir.join("output");
            let bytes = regular_read(&archive, 128 * 1024 * 1024)?;
            crate::source_tables::copy_verified_members(&release, &raw_manifest, &bytes, &output)?;
            drop(bytes);
            let fresh = dir.join("raw-companion-tables");
            let compared = dir.join("raw-companion-minified");
            std::fs::create_dir(&fresh).map_err(|e| e.to_string())?;
            std::fs::create_dir(&compared).map_err(|e| e.to_string())?;
            run_export(
                companion,
                &dir,
                &version,
                "export-tables",
                &fresh,
                Some(COMPANION_TABLE_NAMES),
                cancel,
            )?;
            let report = companion_tables(&fresh, &compared, &version)?;
            // Independently re-export all eight raw tables. Old five must
            // match exactly; only the additional three may be inserted.
            let mut inserted = 0;
            for name in crate::source_tables::companion_table_names(&report) {
                let current = regular_read(&compared.join(name), MAX_FILE)?;
                let dest = output.join(name);
                if dest.exists() {
                    if regular_read(&dest, MAX_FILE)? != current {
                        return Err(format!(
                            "Same-version raw table changed during source enrichment: {name}."
                        ));
                    }
                } else {
                    if !crate::source_tables::COMPANION_INVENTORY_TABLES.contains(&name) {
                        return Err(format!("Unexpected absent historical table: {name}."));
                    }
                    std::fs::write(&dest, current).map_err(|e| e.to_string())?;
                    inserted += 1;
                }
            }
            if inserted != crate::source_tables::COMPANION_INVENTORY_TABLES.len() {
                return Err(
                    "Source enrichment did not add exactly the required inventory tables.".into(),
                );
            }
            if official_version()? != version {
                return Err("Official client changed during verified source enrichment.".into());
            }
            let private = regular_read(&index_dir.join("_.index.bin"), INDEX_LIMIT)?;
            if sha(&private) != index["sha256"].as_str().ok_or("Missing index digest.")? {
                return Err("Private CDN index changed during source enrichment.".into());
            }
            drop(private);
            require_space(available_bytes(&dir)?, EXPORT_LOW_WATER)?;
            let mut staged = package(
                root,
                &output,
                &version,
                &old["source"]["report"],
                Some(&old["source"]["calculator_report"]),
                Some(&report),
                Some(index),
            )?;
            staged.provider = "Direct official CDN (same-version source enriched; semantic/calculator exports reused)";
            return Ok(staged);
        }
        let index = prefetch_index(&dir, &version, cancel)?;
        std::fs::write(
            dir.join("official-index-receipt.json"),
            serde_json::to_vec(&index).map_err(|e| e.to_string())?,
        )
        .map_err(|e| e.to_string())?;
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
        let raw_tables = dir.join("raw-companion-tables");
        std::fs::create_dir(&raw_tables).map_err(|e| e.to_string())?;
        run_export(
            companion,
            &dir,
            &version,
            "export-tables",
            &raw_tables,
            Some(COMPANION_TABLE_NAMES),
            cancel,
        )?;
        let companion_tables_report = companion_tables(&raw_tables, &output, &version)?;
        if official_version()? != version {
            return Err(
                "GGG client version changed during direct export. Pull the new version.".into(),
            );
        }
        require_space(available_bytes(&dir)?, EXPORT_LOW_WATER)?;
        retain_index(root, &dir, &version, &index)?;
        package(
            root,
            &output,
            &version,
            &report,
            Some(&calculator_report),
            Some(&companion_tables_report),
            Some(&index),
        )
    })();
    // The verified archive and acquisition receipt are promoted separately.
    // Failed or cancelled exports are private disposable staging, too;
    // retaining a partial folder would worsen a disk-full retry.
    finish_acquisition(&dir, &version, result)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    #[ignore = "requires live official CDN and existing pinned exporter"]
    fn actual_direct_acquisition_includes_raw_companion_tables_and_resumes() {
        let path = PathBuf::from(std::env::var_os("EXILE_QA_DIRECT_COMPANION").unwrap());
        let companion = companion_at(&path)
            .unwrap()
            .expect("verified exact companion");
        let existing = std::env::var_os("EXILE_QA_ENRICH_ROOT").map(PathBuf::from);
        let root = existing.clone().unwrap_or_else(|| {
            std::env::temp_dir().join(format!(
                "eloom-raw-companion-source-{}-{}",
                std::process::id(),
                RUN_ID.fetch_add(1, Ordering::Relaxed)
            ))
        });
        let old = if existing.is_some() {
            assert!(
                root.file_name()
                    .unwrap()
                    .to_string_lossy()
                    .starts_with("private-enrichment-qa")
            );
            let version = official_version().unwrap();
            let receipt: Value =
                serde_json::from_slice(&std::fs::read(receipt_path(&root, &version)).unwrap())
                    .unwrap();
            let archive_id = receipt["archive_sha256"].as_str().unwrap();
            let manifest_id = receipt["manifest_sha256"].as_str().unwrap();
            let dir = root.join(&version).join(archive_id).join(manifest_id);
            let archive = dir.join(format!("poe2-{version}.zip"));
            let manifest: Value =
                serde_json::from_slice(&std::fs::read(dir.join("manifest.json")).unwrap()).unwrap();
            assert_eq!(
                manifest["source"]["companion_tables_report"]["tables_written"],
                5
            );
            Some((archive, archive_id.to_owned(), manifest))
        } else {
            std::fs::create_dir(&root).unwrap();
            None
        };
        let cancel = AtomicBool::new(false);
        let started = Instant::now();
        let first = acquire(&root, &companion, &cancel).unwrap();
        println!(
            "DIRECT_ACQUISITION_SECONDS={:.2}",
            started.elapsed().as_secs_f64()
        );
        if let Some((old_archive, old_sha, old_manifest)) = old {
            assert!(first.provider.contains("enriched"), "{}", first.provider);
            assert_eq!(sha(&std::fs::read(old_archive).unwrap()), old_sha);
            let new_manifest: Value = serde_json::from_slice(
                &std::fs::read(first.archive.parent().unwrap().join("manifest.json")).unwrap(),
            )
            .unwrap();
            let rows = |m: &Value| {
                m["files"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .map(|r| {
                        (
                            r["min"]["path"].as_str().unwrap().to_owned(),
                            r["min"]["sha256"].as_str().unwrap().to_owned(),
                        )
                    })
                    .collect::<BTreeMap<_, _>>()
            };
            let before = rows(&old_manifest);
            let after = rows(&new_manifest);
            assert!(
                before
                    .iter()
                    .all(|(name, digest)| after.get(name) == Some(digest))
            );
            let added = after
                .keys()
                .filter(|name| !before.contains_key(*name))
                .map(String::as_str)
                .collect::<std::collections::BTreeSet<_>>();
            assert_eq!(
                added,
                crate::source_tables::COMPANION_INVENTORY_TABLES
                    .iter()
                    .copied()
                    .collect()
            );
            println!(
                "ENRICHMENT_VERIFIED_ALL_OLD_MEMBERS={} ADDED={}",
                before.len(),
                added.len()
            );
        }
        let verified = crate::source_tables::load_staged(&first).unwrap();
        for name in crate::source_tables::COMPANION_RAW_TABLES
            .iter()
            .chain(crate::source_tables::COMPANION_INVENTORY_TABLES)
        {
            assert!(verified.tables.contains_key(*name), "missing {name}");
        }
        let second = acquire(&root, &companion, &cancel).unwrap();
        assert_eq!(first.release, second.release);
        assert!(second.provider.contains("reverified"));
        assert!(!std::fs::read_dir(&root).unwrap().any(|entry| {
            entry
                .unwrap()
                .file_name()
                .to_string_lossy()
                .starts_with(".direct-export-")
        }));
        println!("RAW_COMPANION_ACQUIRED_ROOT={}", root.display());
        println!("RAW_COMPANION_SOURCE_ARCHIVE={}", first.archive.display());
        println!(
            "RAW_COMPANION_SOURCE_VERIFIED_TABLES={}",
            verified.tables.len()
        );
        // Retain this actual independently verified acquisition for activation
        // tests rather than deleting it or altering any selected owner data.
    }

    #[test]
    #[ignore = "requires actual pinned exporter raw companion tables"]
    fn actual_companion_table_export_is_lossless_and_checks_stable_refs() {
        let root = PathBuf::from(std::env::var_os("EXILE_QA_COMPANION_TABLE_EXPORT").unwrap());
        let version = std::env::var("EXILE_QA_COMPANION_TABLE_VERSION").unwrap();
        let out = std::env::temp_dir().join(format!(
            "eloom-raw-companion-{}-{}",
            std::process::id(),
            RUN_ID.fetch_add(1, Ordering::Relaxed)
        ));
        std::fs::create_dir(&out).unwrap();
        let report = companion_tables(&root, &out, &version).unwrap();
        assert!(crate::source_tables::checked_companion_report(
            &report, &version
        ));
        for name in crate::source_tables::companion_table_names(&report) {
            let stem = name
                .strip_prefix("raw-tables/")
                .unwrap()
                .strip_suffix(".min.json")
                .unwrap();
            let original: Value =
                serde_json::from_slice(&std::fs::read(root.join(format!("{stem}.json"))).unwrap())
                    .unwrap();
            let minified: Value =
                serde_json::from_slice(&std::fs::read(out.join(name)).unwrap()).unwrap();
            assert_eq!(original, minified);
        }
        std::fs::remove_dir_all(&out).unwrap();
    }
    #[test]
    fn patch_export_space_refuses_before_writing_and_reaps_only_owned_child() {
        assert!(require_space(u128::from(EXPORT_START_FREE), EXPORT_START_FREE).is_ok());
        let err = require_space(u128::from(EXPORT_START_FREE - 1), EXPORT_START_FREE).unwrap_err();
        assert!(err.contains("The active catalog is unchanged."));
        assert!(available_bytes(std::env::temp_dir().as_path()).is_ok());
        let mut child = Command::new("/usr/bin/sleep").arg("60").spawn().unwrap();
        let start = Instant::now();
        let err = wait_export(
            &mut child,
            &AtomicBool::new(false),
            start + Duration::from_secs(60),
            || require_space(0, EXPORT_LOW_WATER),
        )
        .unwrap_err();
        assert!(err.contains("Not enough free space"));
        assert!(child.try_wait().unwrap().is_some());
        assert!(start.elapsed() < Duration::from_secs(5));

        let mut cancelled = Command::new("/usr/bin/sleep").arg("60").spawn().unwrap();
        let err = wait_export(
            &mut cancelled,
            &AtomicBool::new(true),
            Instant::now() + Duration::from_secs(60),
            || Ok(()),
        )
        .unwrap_err();
        assert!(err.contains("cancelled"));
        assert!(cancelled.try_wait().unwrap().is_some());
    }

    #[test]
    fn patch_export_cleans_failed_staging_not_verified_sibling() {
        let root = std::env::temp_dir().join(format!(
            "eloom-space-qa-{}-{}",
            std::process::id(),
            RUN_ID.fetch_add(1, Ordering::Relaxed)
        ));
        std::fs::create_dir(&root).unwrap();
        let verified = root.join("verified-source");
        std::fs::create_dir(&verified).unwrap();
        let receipt = verified.join("receipt.json");
        std::fs::write(&receipt, b"immutable test receipt").unwrap();
        for success in [false, true] {
            let staging = root.join(if success {
                ".direct-test-complete"
            } else {
                ".direct-test-failed"
            });
            std::fs::create_dir(&staging).unwrap();
            std::fs::write(staging.join("output.min.json"), b"disposable test output").unwrap();
            let result = if success {
                Ok(42)
            } else {
                Err("capacity guard refused".into())
            };
            let result = finish_acquisition(&staging, "test", result);
            if success {
                assert_eq!(result.unwrap(), 42);
            } else {
                assert!(result.unwrap_err().contains("capacity guard refused"));
            }
            assert!(
                !staging.exists(),
                "staging must be disposable on both outcomes"
            );
            assert_eq!(std::fs::read(&receipt).unwrap(), b"immutable test receipt");
        }
        std::fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn exact_index_response_headers_refuse_wrong_status_and_duplicate_identity() {
        let good = b"HTTP/2 206 \r\nETag: \"abc\"\r\nContent-Range: bytes 0-3/8\r\n\r\n";
        assert_eq!(
            index_headers(good, "206").unwrap()["content-range"],
            "bytes 0-3/8"
        );
        assert!(index_headers(good, "200").is_err());
        assert!(index_headers(b"HTTP/2 206\r\nETag: a\r\nETag: b\r\n\r\n", "206").is_err());
    }

    #[test]
    #[ignore = "requires official live CDN index network transfer and independent receipt"]
    fn actual_parallel_index_matches_independent_current_receipt() {
        let version = official_version().unwrap();
        let expected = std::env::var("EXILE_EXPECT_INDEX_SHA").unwrap();
        let expected_version = std::env::var("EXILE_EXPECT_INDEX_VERSION").unwrap();
        assert_eq!(version, expected_version);
        let dir = std::env::temp_dir().join(format!("eloom-index-proof-{}", std::process::id()));
        std::fs::create_dir(&dir).unwrap();
        let start = Instant::now();
        let pin = prefetch_index(&dir, &version, &AtomicBool::new(false)).unwrap();
        assert_eq!(pin["sha256"], expected);
        assert_eq!(official_version().unwrap(), version);
        println!(
            "Current independently checked exact index: {pin}, {:.2}s",
            start.elapsed().as_secs_f64()
        );
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn refuses_bad_debian_archive_members() {
        assert!(ar_data(b"invalid").is_err());
        assert!(ar_data(b"!<arch>\ntruncated").is_err());
        assert!(ar_data(b"!<arch>\n").is_err());
        assert_eq!(sha(&embedded_schema().unwrap()), SCHEMA_SHA);
    }

    #[test]
    #[ignore = "requires live upstream pinned companion downloads"]
    fn private_direct_companion_is_installed_and_verified_without_redistribution() {
        let dir =
            std::env::temp_dir().join(format!("eloom-private-provider-{}", std::process::id()));
        std::fs::create_dir(&dir).unwrap();
        let companion = private_companion(&dir, &AtomicBool::new(false)).unwrap();
        assert_eq!(
            companion.binary,
            dir.join("direct-provider-v1.17.5/ggpk-explorer")
        );
        assert_eq!(
            sha(&regular_read(&companion.binary, MAX_FILE).unwrap()),
            BINARY_SHA
        );
        assert!(
            Command::new(&companion.binary)
                .arg("--help")
                .output()
                .unwrap()
                .status
                .success()
        );
        assert!(private_companion(&dir, &AtomicBool::new(false)).is_ok());
        std::fs::write(&companion.schema, b"tampered").unwrap();
        assert!(private_companion(&dir, &AtomicBool::new(false)).is_err());
        std::fs::remove_dir_all(&dir).unwrap();
    }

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
        assert!(package(&dir, &dir, "1.0.1.1.2", &bad, None, None, None).is_err());
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
