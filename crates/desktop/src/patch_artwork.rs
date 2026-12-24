//! A small, content-addressed user cache for optional verified patch artwork.
//! No DB rows, packaged assets, or old loadouts are written.
use catalog::Module;
use patches::discovery::artwork::{MAX_WEBP, SanguarArt};
use std::{
    fs,
    io::{Read, Write},
    path::{Path, PathBuf},
};

pub(crate) struct VerifiedArt {
    pub(crate) path: PathBuf,
    pub(crate) source: &'static str,
}

#[derive(Default, Debug)]
pub(crate) struct ArtReport {
    pub(crate) downloaded: usize,
    pub(crate) cached: usize,
    pub(crate) failures: Vec<String>,
}
impl ArtReport {
    pub(crate) fn summary(&self) -> String {
        let status = format!(
            "Patch artwork: {} downloaded, {} already cached.",
            self.downloaded, self.cached
        );
        if self.failures.is_empty() {
            status
        } else {
            format!("{status} {}", self.failures.join(" "))
        }
    }
}

fn cache_root() -> Option<PathBuf> {
    let dir = std::env::var_os("XDG_CACHE_HOME")
        .map(PathBuf::from)
        .filter(|p| p.is_absolute())
        .or_else(|| {
            std::env::var_os("HOME")
                .map(PathBuf::from)
                .filter(|p| p.is_absolute())
                .map(|p| p.join(".cache"))
        })?;
    Some(dir.join("demon-magus").join("verified-patch-art-v1"))
}

fn versioned_source(release: &Path) -> bool {
    release
        .file_name()
        .and_then(|p| p.to_str())
        .is_some_and(|v| v.starts_with("poe2-") && v.contains("-native-source-"))
}
fn current_snapshot(release: &Path) -> bool {
    versioned_source(release)
        || release
            .file_name()
            .and_then(|p| p.to_str())
            .is_some_and(|v| {
                matches!(
                    v,
                    "poe2-1.0.0.4-supported-1.0.0c-v2" | "poe2-1.0.0.4-supported-1.0.0c-v3"
                )
            })
}
fn matches_installed(release: &Path, art: SanguarArt, id: &str) -> bool {
    let Ok(Some(row)) = catalog::exact(release, Module::Bases, id) else {
        return false;
    };
    row.name == art.name()
        && serde_json::from_str::<serde_json::Value>(&row.detail).is_ok_and(|d| {
            d["art"].is_null()
                && if versioned_source(release) {
                    d["sourceArtIdentity"] == art.source_dds_path()
                } else {
                    id == art.id()
                        && row.category == "Stackable Currency"
                        && d["patchArtStatus"]
                            == "Changed in source; replacement asset not verified"
                }
        })
}
fn cache_path(root: &Path, art: SanguarArt) -> PathBuf {
    root.join(format!("{}.webp", art.sha256()))
}
fn verified_cache_file(path: &Path, art: SanguarArt) -> bool {
    let Ok(metadata) = fs::symlink_metadata(path) else {
        return false;
    };
    if !metadata.file_type().is_file() || metadata.len() > MAX_WEBP as u64 {
        return false;
    }
    let Ok(file) = fs::File::open(path) else {
        return false;
    };
    let mut buffer = Vec::new();
    file.take((MAX_WEBP + 1) as u64)
        .read_to_end(&mut buffer)
        .is_ok()
        && art.verify_image(&buffer)
}

fn sha(bytes: &[u8]) -> String {
    use sha2::{Digest, Sha256};
    format!("{:x}", Sha256::digest(bytes))
}

fn read_exact(path: &Path, max: u64) -> Option<Vec<u8>> {
    let meta = fs::symlink_metadata(path).ok()?;
    if !meta.file_type().is_file() || meta.len() > max {
        return None;
    }
    let mut bytes = Vec::new();
    fs::File::open(path)
        .ok()?
        .take(max + 1)
        .read_to_end(&mut bytes)
        .ok()?;
    (bytes.len() as u64 == meta.len()).then_some(bytes)
}

fn source_art_directory(release: &Path) -> Option<PathBuf> {
    versioned_source(release).then_some(())?;
    Some(
        cache_root()?
            .join("official-source")
            .join(release.file_name()?),
    )
}

fn dds_record(release: &Path, module: Module, id: &str) -> Option<String> {
    let row = catalog::exact(release, module, id).ok()??;
    let v: serde_json::Value = serde_json::from_str(&row.detail).ok()?;
    if !v["art"].is_null() {
        return None;
    }
    Some(v["sourceArtIdentity"].as_str()?.to_owned())
}

fn source_cached_path(release: &Path, dds: &str) -> Option<PathBuf> {
    let root = source_art_directory(release)?;
    let key = sha(dds.as_bytes());
    let receipt: serde_json::Value =
        serde_json::from_slice(&read_exact(&root.join(format!("{key}.json")), 16384)?).ok()?;
    if receipt["snapshot"].as_str()? != release.file_name()?.to_str()?
        || receipt["dds"].as_str()? != dds
    {
        return None;
    }
    let digest = receipt["sha256"].as_str()?;
    if digest.len() != 64 || !digest.bytes().all(|b| b.is_ascii_hexdigit()) {
        return None;
    }
    let path = root.join(format!("{key}-{digest}.webp"));
    let bytes = read_exact(&path, 8 * 1024 * 1024)?;
    (sha(&bytes) == digest && receipt["bytes"].as_u64() == Some(bytes.len() as u64)).then_some(path)
}

fn source_store(release: &Path, dds: &str, bytes: &[u8]) -> Result<(), String> {
    let root = source_art_directory(release).ok_or("Missing source artwork cache.")?;
    fs::create_dir_all(&root).map_err(|e| e.to_string())?;
    let key = sha(dds.as_bytes());
    let digest = sha(bytes);
    let path = root.join(format!("{key}-{digest}.webp"));
    let receipt=serde_json::to_vec(&serde_json::json!({"snapshot":release.file_name().and_then(|n|n.to_str()).ok_or("Missing snapshot identity.")?,
        "dds":dds,"sha256":digest,"bytes":bytes.len(),"source":"official versioned CDN DDS"})).map_err(|e|e.to_string())?;
    // The receipt is promoted last, and never refers to an incomplete image.
    for (target, data) in [
        (path, bytes),
        (root.join(format!("{key}.json")), receipt.as_slice()),
    ] {
        let stamp = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_err(|e| e.to_string())?
            .as_nanos();
        let temp = root.join(format!(".{key}-{}-{stamp}.partial", std::process::id()));
        let mut file = fs::OpenOptions::new()
            .create_new(true)
            .write(true)
            .open(&temp)
            .map_err(|e| e.to_string())?;
        let result = file
            .write_all(data)
            .and_then(|()| file.sync_all())
            .and_then(|()| fs::rename(&temp, &target));
        if result.is_err() {
            let _ = fs::remove_file(temp);
        }
        result.map_err(|e| e.to_string())?;
    }
    source_cached_path(release, dds)
        .ok_or_else(|| "Promoted official source artwork failed its receipt.".to_owned())
        .map(|_| ())
}

pub(crate) fn source_art_counts(release: &Path) -> Option<(usize, usize)> {
    versioned_source(release).then_some(())?;
    let paths = catalog::source_art::missing_runtime_paths(release).ok()?;
    Some((
        paths
            .iter()
            .filter(|dds| source_cached_path(release, dds).is_some())
            .count(),
        paths.len(),
    ))
}

fn fetch_source_art(release: &Path, cancel: &dyn Fn() -> bool) -> ArtReport {
    let mut report = ArtReport::default();
    let result = (|| -> Result<(), String> {
        let paths =
            catalog::source_art::missing_runtime_paths(release).map_err(|e| e.to_string())?;
        let missing = paths
            .into_iter()
            .filter(|dds| {
                if source_cached_path(release, dds).is_some() {
                    report.cached += 1;
                    false
                } else {
                    true
                }
            })
            .collect::<Vec<_>>();
        if missing.is_empty() {
            return Ok(());
        }
        let raw = read_exact(&release.join("source/raw/manifest.json"), 2 * 1024 * 1024)
            .ok_or("Missing verified source artwork index pin.")?;
        let manifest: serde_json::Value =
            serde_json::from_slice(&raw).map_err(|e| e.to_string())?;
        let version = manifest["gameVersion"]
            .as_str()
            .ok_or("No verified current client version.")?;
        let root = patches::store::path()
            .and_then(|p| p.parent().map(|d| d.join("patch-source-data")))
            .ok_or("No private patch source cache.")?;
        for batch in missing.chunks(64) {
            for result in patches::direct_source::exact_art_batch(
                &root,
                version,
                &manifest["source"]["index"],
                batch,
                cancel,
            )? {
                match result
                    .result
                    .and_then(|bytes| source_store(release, &result.dds, &bytes))
                {
                    Ok(()) => report.downloaded += 1,
                    Err(e) => report.failures.push(format!("{}: {e}", result.dds)),
                }
            }
        }
        Ok(())
    })();
    if let Err(e) = result {
        report.failures.push(e);
    }
    report
}

pub(crate) fn cached_art(release: &Path, module: Module, id: &str) -> Option<VerifiedArt> {
    if versioned_source(release) {
        let dds = dds_record(release, module, id)?;
        return source_cached_path(release, &dds).map(|path| VerifiedArt {
            path,
            source: "Official GGG CDN · exact version and DDS identity",
        });
    }
    let art = SanguarArt::from_id(id).or_else(|| {
        (versioned_source(release)
            && matches!(
                id,
                "Metadata/Items/Currency/ConquerorsReforgeWeaponLowQuest"
                    | "Metadata/Items/QuestItems/Gallows/Conquerors/CrimsonIron"
            ))
        .then_some(SanguarArt::Resin)
    })?;
    if module != Module::Bases || !current_snapshot(release) || !matches_installed(release, art, id)
    {
        return None;
    }
    let path = cache_path(&cache_root()?, art);
    verified_cache_file(&path, art).then_some(VerifiedArt {
        path,
        source: art.page(),
    })
}

pub(crate) fn cached_count(release: &Path) -> usize {
    SanguarArt::ALL
        .into_iter()
        .filter(|art| cached_art(release, Module::Bases, art.id()).is_some())
        .count()
}

fn write_verified(root: &Path, art: SanguarArt, body: &[u8]) -> std::io::Result<()> {
    if !art.verify_image(body) {
        return Err(std::io::Error::new(
            std::io::ErrorKind::InvalidData,
            "Unverified artwork bytes",
        ));
    }
    fs::create_dir_all(root)?;
    let path = cache_path(root, art);
    let stamp = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_err(std::io::Error::other)?
        .as_nanos();
    let scratch = root.join(format!(
        ".{}-{}-{stamp}.partial",
        art.sha256(),
        std::process::id()
    ));
    let mut out = fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&scratch)?;
    let result = out
        .write_all(body)
        .and_then(|_| out.sync_all())
        .and_then(|_| fs::rename(&scratch, &path));
    if result.is_err() {
        let _ = fs::remove_file(scratch);
    }
    result
}

pub(crate) fn fetch_missing(release: &Path, cancel: impl Fn() -> bool) -> ArtReport {
    let mut report = ArtReport::default();
    if !current_snapshot(release) || catalog::verify(release).is_err() {
        report
            .failures
            .push("The active catalog could not be verified for patch artwork.".into());
        return report;
    }
    if versioned_source(release) {
        return fetch_source_art(release, &cancel);
    }
    let Some(root) = cache_root() else {
        report
            .failures
            .push("No local artwork cache location is available.".into());
        return report;
    };
    for art in SanguarArt::ALL {
        if cancel() {
            break;
        }
        if !matches_installed(release, art, art.id()) {
            report.failures.push(format!(
                "{}: the exact patched catalog record was not found.",
                art.name()
            ));
            continue;
        }
        if verified_cache_file(&cache_path(&root, art), art) {
            report.cached += 1;
            continue;
        }
        match art.download() {
            Ok(bytes) if !cancel() => match write_verified(&root, art, &bytes) {
                Ok(()) => report.downloaded += 1,
                Err(e) => report
                    .failures
                    .push(format!("{}: cache write failed: {e}.", art.name())),
            },
            Ok(_) => break,
            Err(e) => report.failures.push(format!("{}: {e}", art.name())),
        }
    }
    report
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn unknown_assets_and_baseline_do_not_resolve() {
        let base = catalog::default_release();
        for art in SanguarArt::ALL {
            assert!(cached_art(&base, Module::Bases, art.id()).is_none());
        }
        assert!(
            cached_art(
                &base,
                Module::Bases,
                "Metadata/Items/Currency/ConquerorsReforgeWeaponLowQuest"
            )
            .is_none()
        );
    }
    #[test]
    fn downloaded_corrupt_bytes_cannot_be_written() {
        let path =
            std::env::temp_dir().join(format!("exile-corrupt-patch-art-{}", std::process::id()));
        assert!(write_verified(&path, SanguarArt::Resin, b"RIFF0000WEBPfake").is_err());
        assert!(!path.exists());
    }
}
