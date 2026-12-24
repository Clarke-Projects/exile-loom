//! Official GGG passive-tree export discovery independent of tag publication.
//! The tag may lag the actual versioned data commit on main. Only the public
//! fixed GGG repository is consulted; commit/blob IDs are typed hex strings.
use serde_json::{Value, json};
use sha1::Sha1;
use sha2::{Digest, Sha256};
use std::io::Write;
use std::path::Path;

const API: &str = "https://api.github.com/repos/grindinggear/poe2-skilltree-export";
const RAW: &str = "https://raw.githubusercontent.com/grindinggear/poe2-skilltree-export";
const MAX_TREE: usize = 16 * 1024 * 1024;

#[derive(Debug)]
pub struct OfficialTree {
    pub version: String,
    pub commit: String,
    pub blob: String,
    pub sha256: String,
    pub tree: Value,
}
fn sha(s: &str) -> bool {
    s.len() == 40
        && s.bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}
fn public_version(version: &str) -> Result<String, String> {
    let parts = version.split('.').collect::<Vec<_>>();
    if !(4..=5).contains(&parts.len())
        || parts
            .iter()
            .any(|p| p.is_empty() || !p.bytes().all(|b| b.is_ascii_digit()))
    {
        return Err("Invalid exact client version for official tree.".into());
    }
    Ok(parts[..3].join("."))
}
fn commit_identity(version: &str, meta: &Value) -> Result<(String, String), String> {
    let public = public_version(version)?;
    let commit = meta["sha"]
        .as_str()
        .filter(|s| sha(s))
        .ok_or("Invalid official tree commit identity.")?;
    let message = meta["commit"]["message"]
        .as_str()
        .ok_or("Missing official tree release label.")?;
    // The actual commit message is the release label; tags are optional.
    // The physical graph is independently reconciled against the exact
    // client source before it may be staged as an applicable graph.
    if message.lines().next().map(str::trim) != Some(public.as_str()) {
        return Err(format!("GGG official tree main is not labelled {public}."));
    }
    let mut files = meta["files"]
        .as_array()
        .ok_or("Missing official export file inventory.")?
        .iter()
        .filter(|f| f["filename"] == "data.json");
    let file = files
        .next()
        .filter(|_| files.next().is_none())
        .ok_or("Official release commit has no unique data.json blob.")?;
    let blob = file["sha"]
        .as_str()
        .filter(|s| sha(s))
        .ok_or("Invalid official planner data blob ID.")?;
    if file["status"] == "removed" {
        return Err("Official planner export was removed.".into());
    }
    Ok((commit.into(), blob.into()))
}
fn validate(version: &str, meta: &Value, raw: &[u8]) -> Result<OfficialTree, String> {
    let (commit, blob) = commit_identity(version, meta)?;
    if raw.is_empty() || raw.len() > MAX_TREE {
        return Err("Official passive tree exceeds bounds.".into());
    }
    let mut git = Sha1::new();
    git.update(format!("blob {}\0", raw.len()).as_bytes());
    git.update(raw);
    if format!("{:x}", git.finalize()) != blob {
        return Err("Official tree data does not match the pinned Git object.".into());
    }
    let tree: Value = serde_json::from_slice(raw).map_err(|e| e.to_string())?;
    if !tree["nodes"].is_object()
        || !tree["skillOverrides"].is_object()
        || !tree["classes"].is_array()
    {
        return Err("Official planner tree required schema missing.".into());
    }
    Ok(OfficialTree {
        version: version.into(),
        commit,
        blob,
        sha256: format!("{:x}", Sha256::digest(raw)),
        tree,
    })
}
fn store_exact(path: &Path, raw: &[u8]) -> Result<(), String> {
    if path.exists() {
        let m = std::fs::symlink_metadata(path).map_err(|e| e.to_string())?;
        if !m.is_file()
            || m.len() != raw.len() as u64
            || std::fs::read(path).map_err(|e| e.to_string())? != raw
        {
            return Err("Cached official export changed.".into());
        }
        return Ok(());
    }
    let parent = path
        .parent()
        .ok_or("Missing official tree staging folder.")?;
    let tmp = parent.join(format!(
        ".{}-{}.tmp",
        path.file_name()
            .ok_or("Missing official file name.")?
            .to_string_lossy(),
        std::process::id()
    ));
    let mut f = std::fs::OpenOptions::new()
        .create_new(true)
        .write(true)
        .open(&tmp)
        .map_err(|e| e.to_string())?;
    let result = (|| {
        f.write_all(raw)?;
        f.sync_all()?;
        std::fs::hard_link(&tmp, path)
    })();
    let _ = std::fs::remove_file(tmp);
    result.map_err(|e| e.to_string())
}
pub fn discover_and_stage(version: &str, root: &Path) -> Result<OfficialTree, String> {
    public_version(version)?;
    let meta_bytes =
        crate::discovery::fetch_fixed(&format!("{API}/commits/main"), "application/json")
            .map_err(|e| e.to_string())?;
    let meta: Value = serde_json::from_slice(&meta_bytes).map_err(|e| e.to_string())?;
    let (commit, _) = commit_identity(version, &meta)?;
    let dir = root.join("official-tree").join(&commit);
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let path = dir.join("data.json");
    let raw = if path.exists() {
        let m = std::fs::symlink_metadata(&path).map_err(|e| e.to_string())?;
        if !m.is_file() || m.len() > MAX_TREE as u64 {
            return Err("Invalid cached official tree file.".into());
        }
        std::fs::read(&path).map_err(|e| e.to_string())?
    } else {
        crate::discovery::fetch_fixed_bounded(
            &format!("{RAW}/{commit}/data.json"),
            "text/plain",
            MAX_TREE,
        )
        .map_err(|e| e.to_string())?
    };
    let tree = validate(version, &meta, &raw)?;
    store_exact(&path, &raw)?;
    // Store only stable metadata, not API response fields that can vary.
    let receipt =
        json!({"version":tree.version,"commit":tree.commit,"blob":tree.blob,"sha256":tree.sha256});
    store_exact(
        &dir.join("receipt.json"),
        &serde_json::to_vec_pretty(&receipt).map_err(|e| e.to_string())?,
    )?;
    Ok(tree)
}

/// Reopen an acquired historical official tree from its immutable version
/// receipt. The source composition identity pins the expected SHA-256; the
/// recorded Git object must also match the actual bytes.
pub fn replay(dir: &Path, version: &str, expected_sha: &str) -> Result<OfficialTree, String> {
    let read = |name: &str, max: u64| -> Result<Vec<u8>, String> {
        let p = dir.join(name);
        let m = std::fs::symlink_metadata(&p).map_err(|e| e.to_string())?;
        if !m.is_file() || m.len() > max {
            return Err("Invalid acquired official tree artifact.".into());
        }
        let b = std::fs::read(p).map_err(|e| e.to_string())?;
        if b.len() as u64 != m.len() {
            return Err("Acquired official tree changed.".into());
        }
        Ok(b)
    };
    let receipt: Value =
        serde_json::from_slice(&read("receipt.json", 8192)?).map_err(|e| e.to_string())?;
    if receipt["version"] != version || receipt["sha256"] != expected_sha {
        return Err("Acquired official tree source identity mismatch.".into());
    }
    let meta = json!({"sha":receipt["commit"],"commit":{"message":public_version(version)?},"files":[{"filename":"data.json","sha":receipt["blob"],"status":"modified"}]});
    let tree = validate(version, &meta, &read("data.json", MAX_TREE as u64)?)?;
    if tree.sha256 != expected_sha {
        return Err("Acquired official tree SHA-256 changed.".into());
    }
    Ok(tree)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn exact_release_commit_and_git_blob_required() {
        let raw = br#"{"nodes":{},"skillOverrides":{},"classes":[]}"#;
        let mut h = Sha1::new();
        h.update(format!("blob {}\0", raw.len()).as_bytes());
        h.update(raw);
        let meta = json!({"sha":"a".repeat(40),"commit":{"message":"1.0.1"},"files":[{"filename":"data.json","sha":format!("{:x}",h.finalize()),"status":"modified"}]});
        assert!(validate("1.0.1.1", &meta, raw).is_ok());
        assert!(validate("1.0.2.1", &meta, raw).is_err());
        assert!(validate("1.0.1.1", &meta, b"{}").is_err());
    }
    #[test]
    #[ignore = "requires verified versioned official tree fixture"]
    fn actual_official_tree_exact_release() {
        let dir = std::path::PathBuf::from(std::env::var_os("EXILE_VERIFIED_GGG_TREE").unwrap());
        let meta: Value =
            serde_json::from_slice(&std::fs::read(dir.join("commit.json")).unwrap()).unwrap();
        let tree = validate(
            "1.0.1.1",
            &meta,
            &std::fs::read(dir.join("data.json")).unwrap(),
        )
        .unwrap();
        assert_eq!(tree.tree["nodes"].as_object().unwrap().len(), 5630);
        assert_eq!(tree.tree["skillOverrides"].as_object().unwrap().len(), 337);
    }
}
