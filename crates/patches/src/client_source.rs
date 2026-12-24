//! Versioned public game-data source discovery, independent of Steam or patch
//! note titles. A source receipt is NOT an authorized active catalog.
use serde_json::Value;
use sha2::{Digest, Sha256};
use std::io::{Read, Write};
use std::net::{TcpStream, ToSocketAddrs};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::Duration;

const PATCH_HOST: &str = "patch.pathofexile2.com";
const CDN_ROOT: &str = "https://patch-poe2.poecdn.com/";
const MIRROR: &str = "https://data.exiledata.dev/poe2";
const MAX_ARCHIVE: u64 = 128 * 1024 * 1024;

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct SourceRelease {
    pub version: String,
    pub archive: String,
    pub bytes: u64,
    pub sha256: String,
    pub manifest_sha256: String,
}
fn version_from_url(url: &str) -> Result<String, String> {
    let v = url
        .strip_prefix(CDN_ROOT)
        .and_then(|v| v.strip_suffix('/'))
        .ok_or("Unexpected official patch CDN host or path.")?;
    if v.len() > 40
        || !(4..=5).contains(&v.split('.').count())
        || !v
            .split('.')
            .all(|c| !c.is_empty() && c.bytes().all(|b| b.is_ascii_digit()))
    {
        return Err("Invalid version from official patch server.".into());
    }
    Ok(v.into())
}

/// Decode only the first length-prefixed UTF-16LE official CDN URL. Ignore
/// the other endpoint fields, never contact a host supplied by the packet.
fn frame_version(reader: &mut impl Read) -> Result<String, String> {
    let mut head = [0; 35];
    reader.read_exact(&mut head).map_err(|e| e.to_string())?;
    if head[0] != 2 || !(1..=128).contains(&head[34]) {
        return Err("Unrecognized GGG patch-version response.".into());
    }
    let mut bytes = vec![0; usize::from(head[34]) * 2];
    reader.read_exact(&mut bytes).map_err(|e| e.to_string())?;
    let units = bytes
        .as_chunks::<2>()
        .0
        .iter()
        .map(|p| u16::from_le_bytes([p[0], p[1]]))
        .collect::<Vec<_>>();
    let url = String::from_utf16(&units).map_err(|_| "Invalid UTF-16 GGG patch URL.")?;
    version_from_url(&url)
}

pub fn official_version() -> Result<String, String> {
    let timeout = Duration::from_secs(5);
    let mut stream = None;
    for addr in (PATCH_HOST, 13060)
        .to_socket_addrs()
        .map_err(|e| e.to_string())?
        .take(4)
    {
        if let Ok(s) = TcpStream::connect_timeout(&addr, timeout) {
            stream = Some(s);
            break;
        }
    }
    let mut s = stream.ok_or("Official patch-version server could not be reached.")?;
    s.set_read_timeout(Some(timeout))
        .map_err(|e| e.to_string())?;
    s.set_write_timeout(Some(timeout))
        .map_err(|e| e.to_string())?;
    s.write_all(&[1, 7]).map_err(|e| e.to_string())?;
    frame_version(&mut s)
}

pub(crate) fn manifest(official: &str, raw: &[u8]) -> Result<SourceRelease, String> {
    let p: Value = serde_json::from_slice(raw).map_err(|e| e.to_string())?;
    // Public mirror metadata can lag the live official server. Require an
    // exact version and constrained path, bounded size and complete digest.
    let path = format!("poe2-{official}.zip");
    let a = &p["archive"];
    let bytes = a["bytes"]
        .as_u64()
        .filter(|n| (1..=MAX_ARCHIVE).contains(n))
        .ok_or("Unavailable or oversized source data archive.")?;
    let hash = a["sha256"]
        .as_str()
        .filter(|s| {
            s.len() == 64
                && s.bytes()
                    .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
        })
        .ok_or("Missing source archive SHA-256.")?;
    if p["game"] != "poe2"
        || p["gameVersion"] != official
        || a["path"] != path
        || !p["files"].as_array().is_some_and(|f| !f.is_empty())
    {
        return Err(
            "The mirror manifest does not describe the exact official client version.".into(),
        );
    }
    Ok(SourceRelease {
        version: official.into(),
        archive: path,
        bytes,
        sha256: hash.into(),
        manifest_sha256: format!("{:x}", Sha256::digest(raw)),
    })
}

#[derive(Clone, Debug)]
pub struct SourceCandidatePaths {
    pub candidate: PathBuf,
    pub archive_dir: PathBuf,
    pub official_dir: PathBuf,
    pub unique_dir: PathBuf,
}

#[derive(Clone, Debug)]
pub struct StagedSource {
    pub release: SourceRelease,
    pub provider: &'static str,
    pub archive: PathBuf,
    pub verified_members: usize,
    pub verified_tables: usize,
    /// Optional later-stage normalization receipt. A skill projection is
    /// not proof of a complete catalog or calculation engine migration.
    pub normalized_gems: Option<usize>,
    pub normalized_items: Option<usize>,
    pub normalized_nodes: Option<usize>,
    pub official_tree_nodes: Option<usize>,
    pub official_tree_error: Option<String>,
    pub unique_templates: Option<usize>,
    pub unique_base_identities: Option<usize>,
    pub unique_reference_error: Option<String>,
    pub activation_source: Option<SourceCandidatePaths>,
}

/// User-triggered Pull acquires the exact package independently of installed
/// game data. This only stages source evidence: it never changes the active
/// catalog, immutable historical builds, or any engine's calculation tables.
pub fn discover_and_stage(cancel: &std::sync::atomic::AtomicBool) -> Result<StagedSource, String> {
    let root = crate::store::path()
        .and_then(|p| p.parent().map(|d| d.join("patch-source-data")))
        .ok_or("No local patch source staging directory.")?;
    if cfg!(target_arch = "x86_64") {
        let companion = crate::direct_source::private_companion(&root, cancel)?;
        return crate::direct_source::acquire(&root, &companion, cancel);
    }
    let release = discover()?;
    let archive = stage(&release, &root)?;
    let raw = crate::discovery::fetch_fixed(
        &format!("{MIRROR}/{}/manifest.json", release.version),
        "application/json",
    )
    .map_err(|e| e.to_string())?;
    if manifest(&release.version, &raw)? != release {
        return Err("The versioned source manifest changed during download.".into());
    }
    let dir = archive.parent().ok_or("No versioned source directory.")?;
    let path = dir.join("manifest.json");
    if path.exists() {
        let n = std::fs::symlink_metadata(&path).map_err(|e| e.to_string())?;
        if !n.is_file()
            || n.len() != raw.len() as u64
            || std::fs::read(&path).map_err(|e| e.to_string())? != raw
        {
            return Err("Existing source manifest differs from the verified receipt.".into());
        }
    } else {
        let tmp = dir.join(format!(".manifest-{}.tmp", std::process::id()));
        let mut f = std::fs::OpenOptions::new()
            .create_new(true)
            .write(true)
            .open(&tmp)
            .map_err(|e| e.to_string())?;
        let result = (|| {
            f.write_all(&raw)?;
            f.sync_all()?;
            std::fs::hard_link(&tmp, &path)
        })();
        let _ = std::fs::remove_file(&tmp);
        result.map_err(|e| e.to_string())?;
    }
    let bytes = std::fs::read(&archive).map_err(|e| e.to_string())?;
    let verified = crate::source_tables::read_verified(&release, &raw, &bytes)?;
    Ok(StagedSource {
        release,
        provider: "Exact versioned export mirror",
        archive,
        verified_members: verified.verified_members,
        verified_tables: verified.tables.len(),
        normalized_gems: None,
        normalized_items: None,
        normalized_nodes: None,
        official_tree_nodes: None,
        official_tree_error: None,
        unique_templates: None,
        unique_base_identities: None,
        unique_reference_error: None,
        activation_source: None,
    })
}

pub fn discover() -> Result<SourceRelease, String> {
    let version = official_version()?;
    let raw = crate::discovery::fetch_fixed(
        &format!("{MIRROR}/{version}/manifest.json"),
        "application/json",
    )
    .map_err(|e| {
        format!("GGG client {version} is live, but its versioned data export is unavailable: {e}")
    })?;
    manifest(&version, &raw)
}

/// A provider may correct its export without changing the GGG client
/// version. Bind cached source, derived outputs and future activation receipts
/// to the full archive AND manifest content identities, never version alone.
pub fn source_directory(root: &Path, release: &SourceRelease) -> Result<PathBuf, String> {
    let v = version_from_url(&format!("{CDN_ROOT}{}/", release.version))?;
    let hex = |s: &str| {
        s.len() == 64
            && s.bytes()
                .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
    };
    if !hex(&release.sha256) || !hex(&release.manifest_sha256) {
        return Err("Invalid source revision digest.".into());
    }
    Ok(root
        .join(v)
        .join(&release.sha256)
        .join(&release.manifest_sha256))
}

/// Stage a verified immutable archive, never overwrite active catalog data.
/// An existing file is validated against the receipt before reuse.
pub fn stage(release: &SourceRelease, root: &Path) -> Result<PathBuf, String> {
    let safe_version = version_from_url(&format!("{CDN_ROOT}{}/", release.version))?;
    let expected_archive = format!("poe2-{safe_version}.zip");
    if release.archive != expected_archive || !(1..=MAX_ARCHIVE).contains(&release.bytes) {
        return Err("Invalid versioned source receipt.".into());
    }
    let dir = source_directory(root, release)?;
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let file = dir.join(&expected_archive);
    let valid = |bytes: &[u8]| {
        bytes.len() as u64 == release.bytes
            && format!("{:x}", Sha256::digest(bytes)) == release.sha256
    };
    if file.exists() {
        let n = std::fs::symlink_metadata(&file).map_err(|e| e.to_string())?;
        if !n.is_file() || n.len() != release.bytes {
            return Err("Existing source archive is not the expected regular file.".into());
        }
        let bytes = std::fs::read(&file).map_err(|e| e.to_string())?;
        if !valid(&bytes) {
            return Err(
                "Existing source archive hash does not match the official-version receipt.".into(),
            );
        }
        return Ok(file);
    }
    let url = format!("{MIRROR}/{safe_version}/{expected_archive}");
    let mut child = Command::new("/usr/bin/curl")
        .env_clear()
        .args([
            "-q",
            "--silent",
            "--show-error",
            "--fail",
            "--proto",
            "=https",
            "--noproxy",
            "*",
            "--no-location",
            "--globoff",
            "--max-redirs",
            "0",
            "--connect-timeout",
            "10",
            "--max-time",
            "120",
            "--max-filesize",
            &release.bytes.to_string(),
            "--url",
            &url,
        ])
        .stdin(Stdio::null())
        .stderr(Stdio::null())
        .stdout(Stdio::piped())
        .spawn()
        .map_err(|e| e.to_string())?;
    let mut bytes = Vec::new();
    let result = child
        .stdout
        .take()
        .ok_or("No source archive stream.")?
        .take(release.bytes + 1)
        .read_to_end(&mut bytes);
    if result.is_err() || bytes.len() as u64 > release.bytes {
        let _ = child.kill();
        let _ = child.wait();
        return Err("Source archive stream exceeded its bound.".into());
    }
    if !child.wait().map_err(|e| e.to_string())?.success() || !valid(&bytes) {
        return Err("Downloaded source archive size or SHA-256 mismatch.".into());
    }
    let tmp = dir.join(format!(".source-{}.tmp", std::process::id()));
    let mut f = std::fs::OpenOptions::new()
        .create_new(true)
        .write(true)
        .open(&tmp)
        .map_err(|e| e.to_string())?;
    let result = (|| {
        f.write_all(&bytes)?;
        f.sync_all()?;
        // Never replace an already published immutable archive.
        std::fs::hard_link(&tmp, &file)
    })();
    let _ = std::fs::remove_file(&tmp);
    result.map_err(|e| e.to_string())?;
    Ok(file)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    #[test]
    fn corrected_same_version_provider_export_never_overwrites_prior_source() {
        let path = Path::new("/tmp/eloom-source-revisions");
        let p = SourceRelease {
            version: "1.0.1.1".into(),
            archive: "poe2-1.0.1.1.zip".into(),
            bytes: 123,
            sha256: "a".repeat(64),
            manifest_sha256: "b".repeat(64),
        };
        let mut newer = p.clone();
        newer.sha256 = "c".repeat(64);
        newer.manifest_sha256 = "d".repeat(64);
        assert_ne!(
            source_directory(path, &p).unwrap(),
            source_directory(path, &newer).unwrap()
        );
        newer.sha256 = p.sha256.clone();
        assert_ne!(
            source_directory(path, &p).unwrap(),
            source_directory(path, &newer).unwrap()
        );
        newer.manifest_sha256 = "../malicious".into();
        assert!(source_directory(path, &newer).is_err());
    }
    #[test]
    fn exact_official_version_framing_and_host() {
        let frame = |url: &str| {
            let code: Vec<_> = url.encode_utf16().collect();
            let mut r = vec![0; 35];
            r[0] = 2;
            r[34] = code.len() as u8;
            r.extend(code.into_iter().flat_map(u16::to_le_bytes));
            r
        };
        assert_eq!(
            frame_version(&mut frame("https://patch-poe2.poecdn.com/1.0.1.1/").as_slice()).unwrap(),
            "1.0.1.1"
        );
        assert!(frame_version(&mut frame("https://example.com/1.0.1.1/").as_slice()).is_err());
        assert!(
            frame_version(&mut frame("https://patch-poe2.poecdn.com/../1.0.1.1/").as_slice())
                .is_err()
        );
        assert!(
            frame_version(&mut &frame("https://patch-poe2.poecdn.com/1.0.1.1/")[..40]).is_err()
        );
    }
    #[test]
    fn mirror_manifest_must_match_live_client_and_archive_identity() {
        let mut m = json!({"game":"poe2","gameVersion":"1.0.1.1","archive":{"path":"poe2-1.0.1.1.zip","bytes":123,"sha256":"a".repeat(64)},"files":[{"path":"skills.min.json"}]});
        assert_eq!(
            manifest("1.0.1.1", &serde_json::to_vec(&m).unwrap())
                .unwrap()
                .bytes,
            123
        );
        assert!(manifest("1.0.1.2", &serde_json::to_vec(&m).unwrap()).is_err());
        m["archive"]["path"] = json!("../other.zip");
        assert!(manifest("1.0.1.1", &serde_json::to_vec(&m).unwrap()).is_err());
    }
    #[test]
    #[ignore = "requires public GGG patch-version server and current versioned mirror"]
    fn live_client_release_source_is_versioned() {
        let release = discover().unwrap();
        println!("{release:?}");
        assert_eq!(release.archive, format!("poe2-{}.zip", release.version));
        let root = std::env::temp_dir().join(format!("loom-client-source-{}", std::process::id()));
        std::fs::create_dir(&root).unwrap();
        let file = stage(&release, &root).unwrap();
        let original = std::fs::read(&file).unwrap();
        assert_eq!(original.len() as u64, release.bytes);
        assert_eq!(stage(&release, &root).unwrap(), file);
        std::fs::write(&file, b"broken").unwrap();
        assert!(stage(&release, &root).is_err());
        std::fs::remove_dir_all(&root).unwrap();
    }
}
