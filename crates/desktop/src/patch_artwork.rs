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

fn current_snapshot(release: &Path) -> bool {
    release
        .file_name()
        .and_then(|p| p.to_str())
        .is_some_and(|v| {
            matches!(
                v,
                "poe2-1.0.0.4-supported-1.0.0c-v2" | "poe2-1.0.0.4-supported-1.0.0c-v3"
            )
        })
}
fn matches_installed(release: &Path, art: SanguarArt) -> bool {
    let Ok(Some(row)) = catalog::exact(release, Module::Bases, art.id()) else {
        return false;
    };
    row.name == art.name()
        && row.category == "Stackable Currency"
        && serde_json::from_str::<serde_json::Value>(&row.detail).is_ok_and(|d| {
            d["art"].is_null()
                && d["patchArtStatus"] == "Changed in source; replacement asset not verified"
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

pub(crate) fn cached_art(release: &Path, module: Module, id: &str) -> Option<VerifiedArt> {
    let art = SanguarArt::from_id(id)?;
    if module != Module::Bases || !current_snapshot(release) || !matches_installed(release, art) {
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
        if !matches_installed(release, art) {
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
