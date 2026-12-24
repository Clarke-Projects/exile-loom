//! Versioned rows bind only an exact current DDS identity to a reviewed local
//! artwork source URL. No item-name match, placeholder or arbitrary path.
use crate::{Module, source_items::SourceItems, source_skills::SourceGem};
use serde_json::{Value, json};
use std::collections::BTreeMap;

pub fn bind_verified_paths(
    gems: &mut BTreeMap<String, SourceGem>,
    items: &mut SourceItems,
    source_bases: &Value,
) -> Result<Value, String> {
    let manifest: Value =
        serde_json::from_str(include_str!("../../../assets/catalog-art/manifest.json"))
            .map_err(|e| e.to_string())?;
    let rows = manifest["verified_bindings"]
        .as_object()
        .ok_or("Missing verified artwork binding inventory.")?;
    let mut by_url = BTreeMap::<String, Vec<(&str, &str, &str)>>::new();
    for (path, r) in rows {
        let Some(url) = r["source"].as_str() else {
            continue;
        };
        let Some(digest) = r["sha256"].as_str() else {
            continue;
        };
        if digest.len() != 64 || !digest.bytes().all(|b| b.is_ascii_hexdigit()) {
            return Err("Invalid reviewed artwork hash.".into());
        }
        by_url
            .entry(url.replace("%20", " "))
            .or_default()
            .push((path, digest, url));
    }
    let bind = |detail: &mut Value, dds: Option<&str>, module: Module| -> bool {
        let Some(dds) = dds.and_then(|s| s.strip_suffix(".dds")) else {
            return false;
        };
        if !dds.starts_with("Art/")
            || dds.contains("..")
            || dds.contains('\\')
            || dds.chars().any(char::is_control)
        {
            return false;
        }
        detail["sourceArtIdentity"] = json!(format!("{dds}.dds"));
        let url = format!("https://repoe-fork.github.io/poe2/{dds}.webp");
        let Some(paths) = by_url.get(url.as_str()) else {
            return false;
        };
        let preferred = match module {
            Module::Skills | Module::Supports => "poe2-gems/",
            Module::Bases | Module::Uniques => "poe2-gear/",
            _ => "poe2-codex/",
        };
        let candidate = paths
            .iter()
            .find(|(p, _, _)| p.starts_with(preferred))
            .or_else(|| paths.first());
        let Some((path, digest, source_url)) = candidate else {
            return false;
        };
        if paths.iter().any(|(_, other, _)| other != digest) {
            return false;
        }
        detail["art"] = json!(format!("assets/{path}"));
        detail["artSource"] = json!(source_url);
        detail["artSourceSha256"] = json!(digest);
        true
    };
    let mut gems_bound = 0;
    let mut item_bound = 0;
    for g in gems.values_mut() {
        // Lineage gems can have no skill-icon DDS. Their exact current base
        // record supplies the distinct item gem illustration by the same ID.
        let dds = g
            .icon_dds_file
            .as_deref()
            .or_else(|| source_bases[&g.id]["visual_identity"]["dds_file"].as_str());
        if bind(&mut g.detail, dds, g.module) {
            gems_bound += 1;
        }
    }
    for r in items.rows.values_mut() {
        if bind(&mut r.detail, r.icon_dds_file.as_deref(), r.module) {
            item_bound += 1;
        }
    }
    Ok(json!({"gems_bound":gems_bound,"items_bound":item_bound}))
}

/// Distinct exact visual identities missing from the player-facing catalog.
/// Reference/DNT records stay in Codex but are not part of this eager cache.
pub fn missing_runtime_paths(release: &std::path::Path) -> crate::Result<Vec<String>> {
    let mut paths = std::collections::BTreeSet::new();
    for module in [
        Module::Bases,
        Module::Uniques,
        Module::Skills,
        Module::Supports,
        Module::Augments,
    ] {
        let c = crate::read_only(&release.join(module.file()))?;
        let mut query = c.prepare("SELECT detail_json FROM entries WHERE json_extract(detail_json,'$.art') IS NULL AND json_type(detail_json,'$.sourceArtIdentity')='text'")?;
        for row in query.query_map([], |r| r.get::<_, String>(0))? {
            let v: Value = serde_json::from_str(&row?)?;
            if v["state"] == "unreleased"
                || v["state"] == "legacy"
                || (module == Module::Uniques && v["currentTemplate"].is_null())
            {
                // A reference-only unique with no verified item template
                // is not a player-loadout item. Retain the Codex record and
                // report its unresolved source artwork separately.
                continue;
            }
            if let Some(path) = v["sourceArtIdentity"].as_str() {
                paths.insert(path.to_owned());
            }
        }
    }
    Ok(paths.into_iter().collect())
}

pub fn unresolved_unique_reference_art(
    release: &std::path::Path,
) -> crate::Result<Vec<(String, String)>> {
    let db = crate::read_only(&release.join(Module::Uniques.file()))?;
    let mut q=db.prepare("SELECT name, json_extract(detail_json,'$.sourceArtIdentity') FROM entries WHERE json_extract(detail_json,'$.art') IS NULL AND json_type(detail_json,'$.sourceArtIdentity')='text' AND json_extract(detail_json,'$.currentTemplate') IS NULL ORDER BY id")?;
    Ok(q.query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?
        .collect::<rusqlite::Result<_>>()?)
}
