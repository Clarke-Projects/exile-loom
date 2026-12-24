//! Versioned public PoE2DB unique reference cards. These are display templates
//! correlated with independently verified game identities, never chosen rolls.
use super::{Node, norm, read_html};
use base64::{Engine as _, engine::general_purpose::URL_SAFE_NO_PAD};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::io::Write;
use std::path::Path;

const URL: &str = "https://poe2db.tw/us/Unique_item";

fn clean(text: &str) -> String {
    norm(text).replace(['—', '–'], "-")
}
fn decode_percent(path: &str) -> Option<String> {
    let mut out = vec![];
    let b = path.as_bytes();
    let mut i = 0;
    while i < b.len() {
        if b[i] == b'%' {
            let code = std::str::from_utf8(b.get(i + 1..i + 3)?).ok()?;
            out.push(u8::from_str_radix(code, 16).ok()?);
            i += 3;
        } else {
            out.push(b[i]);
            i += 1;
        }
    }
    String::from_utf8(out).ok()
}
fn visual_path(src: &str) -> Option<String> {
    let path = if let Some(rest) = src.strip_prefix("https://cdn.poe2db.tw/image/Art/") {
        format!("Art/{}.dds", decode_percent(rest.strip_suffix(".webp")?)?)
    } else {
        let token = src
            .strip_prefix("https://web.poecdn.com/gen/image/")?
            .split('/')
            .next()?;
        if token.len() > 4096 {
            return None;
        }
        let raw = URL_SAFE_NO_PAD.decode(token).ok()?;
        let value: Value = serde_json::from_slice(&raw).ok()?;
        format!(
            "Art/{}.dds",
            value
                .get(2)?
                .get("k")
                .or_else(|| value.get(2)?.get("f"))?
                .as_str()?
        )
    };
    (path.starts_with("Art/2DItems/")
        && path.split('/').all(|c| {
            !c.is_empty()
                && c != "."
                && c != ".."
                && !c.contains('\\')
                && !c.chars().any(char::is_control)
        }))
    .then_some(path)
}
fn singleton<'a>(node: &'a Node, class: &str) -> Option<&'a Node> {
    let candidates = node.find(|n| n.class(class));
    let [single] = candidates.as_slice() else {
        return None;
    };
    Some(single)
}
fn parse(raw: &[u8]) -> Result<Value, String> {
    let tree = read_html(raw).map_err(|e| e.to_string())?;
    let cards = tree.find(|n| n.class("d-flex") && n.class("border-top") && n.class("rounded"));
    let mut output = vec![];
    for card in cards {
        let Some(name) = singleton(card, "uniqueName").map(|n| clean(&n.text)) else {
            continue;
        };
        let base = singleton(card, "uniqueTypeLine")
            .map(|n| clean(&n.text))
            .filter(|n| !n.is_empty())
            .ok_or("Missing unique item base.")?;
        let links = card.find(|n| {
            n.name == "a" && n.class("UniqueItem") && singleton(n, "uniqueName").is_some()
        });
        let [link] = links.as_slice() else {
            return Err("Ambiguous unique card link.".into());
        };
        let suffix = link
            .attr("href")
            .and_then(|h| h.strip_prefix("/us/"))
            .filter(|h| {
                !h.is_empty()
                    && h.len() < 256
                    && h.bytes().all(|b| {
                        b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-' | b'%' | b'.')
                    })
                    && !h.contains("..")
            })
            .ok_or("Invalid public card link.")?;
        let images = singleton(card, "flex-shrink-0")
            .map(|n| n.find(|n| n.name == "img"))
            .unwrap_or_default();
        let visual = images
            .first()
            .and_then(|n| n.attr("src"))
            .and_then(visual_path);
        let lines = |class: &str| {
            card.find(|n| n.class(class))
                .into_iter()
                .map(|n| clean(&n.text))
                .filter(|s| !s.is_empty())
                .collect::<Vec<_>>()
        };
        let implicit = lines("implicitMod");
        let explicit = lines("explicitMod");
        if implicit.is_empty() && explicit.is_empty() {
            continue;
        }
        output.push(json!({"name":name,"base":base,"implicit":implicit,"explicit":explicit,"source":format!("https://poe2db.tw/us/{suffix}"),"visual":visual}));
    }
    if output.is_empty() || output.len() > 5000 {
        return Err("Unexpected unique reference catalog inventory.".into());
    }
    Ok(Value::Array(output))
}

fn valid_page_path(source: &str) -> Option<&str> {
    source.strip_prefix("https://poe2db.tw/us/").filter(|h| {
        !h.is_empty()
            && h.len() < 256
            && h.bytes()
                .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-' | b'%' | b'.'))
            && !h.contains("..")
    })
}
fn parse_variants(raw: &[u8], source: &str, expected: &str) -> Result<Vec<Value>, String> {
    valid_page_path(source).ok_or("Invalid public variant source.")?;
    let tree = read_html(raw).map_err(|e| e.to_string())?;
    let mut result = vec![];
    for card in tree.find(|n| n.class("d-flex") && n.class("flex-wrap")) {
        let Some(popup) = singleton(card, "UniquePopup") else {
            continue;
        };
        let names = popup.find(|n| n.class("itemName") && !n.class("typeLine"));
        let [name] = names.as_slice() else {
            continue;
        };
        let name = clean(&name.text);
        if name != expected {
            continue;
        }
        let base = singleton(popup, "typeLine")
            .map(|n| clean(&n.text))
            .filter(|n| !n.is_empty())
            .ok_or("No variant base identity.")?;
        let visual = singleton(card, "itemboximage")
            .and_then(|n| {
                n.find(|n| n.name == "img")
                    .first()
                    .and_then(|i| i.attr("src"))
            })
            .and_then(visual_path)
            .ok_or("Missing variant visual identity.")?;
        let lines = |class: &str| {
            popup
                .find(|n| n.class(class))
                .into_iter()
                .map(|n| clean(&n.text))
                .filter(|s| !s.is_empty())
                .collect::<Vec<_>>()
        };
        let implicit = lines("implicitMod");
        let explicit = lines("explicitMod");
        if implicit.is_empty() && explicit.is_empty() {
            continue;
        }
        if result.iter().any(|r: &Value| r["visual"] == visual) {
            return Err("Duplicate variant visual identity.".into());
        }
        result.push(json!({"name":name,"base":base,"implicit":implicit,"explicit":explicit,"source":source,"visual":visual,"availability":"listed_reference"}));
    }
    if result.is_empty() || result.len() > 32 {
        return Err("Unexpected exact variant card inventory.".into());
    }
    Ok(result)
}
fn add_unrevealed(cards: &mut Vec<Value>, raw: &[u8]) -> Result<(), String> {
    let parsed = parse(raw)?;
    for mut c in parsed
        .as_array()
        .ok_or("Invalid unrevealed card list.")?
        .iter()
        .cloned()
    {
        c["availability"] = json!("unrevealed_reference_only");
        if !cards
            .iter()
            .any(|v| v["name"] == c["name"] && v["visual"] == c["visual"])
        {
            cards.push(c);
        }
    }
    Ok(())
}
fn store_doc(dir: &Path, name: &str, raw: &[u8]) -> Result<(), String> {
    let output = dir.join(name);
    if output.exists() {
        let meta = std::fs::symlink_metadata(&output).map_err(|e| e.to_string())?;
        if !meta.is_file()
            || meta.len() != raw.len() as u64
            || std::fs::read(&output).map_err(|e| e.to_string())? != raw
        {
            return Err("Cached unique reference differs from verified fetch.".into());
        }
    } else {
        let tmp = dir.join(format!(".unique-{}.tmp", std::process::id()));
        let mut f = std::fs::OpenOptions::new()
            .create_new(true)
            .write(true)
            .open(&tmp)
            .map_err(|e| e.to_string())?;
        let result = (|| {
            f.write_all(raw)?;
            f.sync_all()?;
            std::fs::hard_link(&tmp, &output)
        })();
        let _ = std::fs::remove_file(tmp);
        result.map_err(|e| e.to_string())?;
    }
    Ok(())
}
#[derive(Debug)]
pub struct UniqueReferences {
    pub sha256: String,
    pub cards: Value,
}
pub fn fetch_and_stage(
    root: &Path,
    variant_names: &std::collections::BTreeSet<String>,
) -> Result<UniqueReferences, String> {
    // The caller's root is the exact current version/archive/manifest
    // identity. Replay a complete previously acquired reference receipt for
    // this same source, not a document from a different patch.
    let cached = root.join("unique-references");
    if cached.exists() {
        let mut complete = Vec::new();
        for entry in std::fs::read_dir(&cached)
            .map_err(|e| e.to_string())?
            .take(64)
        {
            let entry = entry.map_err(|e| e.to_string())?;
            if !entry.file_type().map_err(|e| e.to_string())?.is_dir() {
                continue;
            }
            if entry.path().join("receipt.json").is_file() {
                let id = entry
                    .file_name()
                    .to_str()
                    .filter(|n| n.len() == 64 && n.bytes().all(|b| b.is_ascii_hexdigit()))
                    .ok_or("Malformed exact unique reference cache identity.")?
                    .to_owned();
                complete.push((entry.path(), id));
            }
        }
        match complete.as_slice() {
            [(dir, sha)] => return replay(dir, sha, variant_names),
            [] => {}
            _ => return Err(
                "Multiple independently acquired reference revisions need an explicit selection."
                    .into(),
            ),
        }
    }
    let raw = super::fetch_fixed(URL, "text/html").map_err(|e| e.to_string())?;
    let mut cards = parse(&raw)?
        .as_array()
        .cloned()
        .ok_or("Missing unique cards.")?;
    for c in &mut cards {
        c["availability"] = json!("listed_reference");
    }
    let mut docs = vec![("unique-items.html".to_owned(), URL.to_owned(), raw)];
    let unrevealed_url = "https://poe2db.tw/us/Unrevealed";
    let unrevealed = super::fetch_fixed(unrevealed_url, "text/html").map_err(|e| e.to_string())?;
    add_unrevealed(&mut cards, &unrevealed)?;
    docs.push(("unrevealed.html".into(), unrevealed_url.into(), unrevealed));
    let variants = cards
        .iter()
        .filter_map(|c| {
            let name = c["name"].as_str()?;
            if !variant_names.contains(name) {
                return None;
            }
            Some((name.to_owned(), c["source"].as_str()?.to_owned()))
        })
        .collect::<std::collections::BTreeMap<_, _>>();
    if variants.len() > 32 {
        return Err("Too many variant documents for one source pull.".into());
    }
    for (name, url) in variants {
        let slug = valid_page_path(&url).ok_or("Invalid exact variant source URL.")?;
        let raw = super::fetch_fixed(&url, "text/html").map_err(|e| e.to_string())?;
        let v = parse_variants(&raw, &url, &name)?;
        // A complete set of distinct exact art identities supersedes the
        // aggregate single variant card. Never clone one variant to another.
        cards.retain(|c| c["name"] != name);
        cards.extend(v);
        docs.push((format!("variant-{slug}.html"), url, raw));
    }
    let mut pins = vec![];
    for (name, url, raw) in &docs {
        pins.push(json!({"name":name,"url":url,"sha256":format!("{:x}",Sha256::digest(raw)),"bytes":raw.len()}));
    }
    let pin_bytes = serde_json::to_vec(&pins).map_err(|e| e.to_string())?;
    let sha256 = format!("{:x}", Sha256::digest(&pin_bytes));
    let dir = root.join("unique-references").join(&sha256);
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    for (name, _, raw) in docs {
        store_doc(&dir, &name, &raw)?;
    }
    store_doc(&dir, "receipt.json", &pin_bytes)?;
    Ok(UniqueReferences {
        sha256,
        cards: json!(cards),
    })
}

/// Reparse every exact acquired public reference document. The independently
/// pinned composite hash, fixed origins, source-derived variants and file
/// hashes must all agree; never rely on a staged list of calculated cards.
pub fn replay(
    dir: &Path,
    expected_sha: &str,
    variant_names: &std::collections::BTreeSet<String>,
) -> Result<UniqueReferences, String> {
    let read = |name: &str, max: u64| -> Result<Vec<u8>, String> {
        if name.contains('/') || name.contains('\\') || name == "." || name == ".." {
            return Err("Invalid unique reference path.".into());
        }
        let path = dir.join(name);
        let meta = std::fs::symlink_metadata(&path).map_err(|e| e.to_string())?;
        if !meta.is_file() || meta.len() > max {
            return Err("Invalid unique reference file.".into());
        }
        let raw = std::fs::read(path).map_err(|e| e.to_string())?;
        if raw.len() as u64 != meta.len() {
            return Err("Unique reference file changed.".into());
        }
        Ok(raw)
    };
    let pins = read("receipt.json", 2 * 1024 * 1024)?;
    if format!("{:x}", Sha256::digest(&pins)) != expected_sha {
        return Err("Unique reference receipt identity mismatch.".into());
    }
    let v: Value = serde_json::from_slice(&pins).map_err(|e| e.to_string())?;
    let list = v
        .as_array()
        .filter(|v| (2..=34).contains(&v.len()))
        .ok_or("Invalid unique source inventory")?;
    let mut docs = std::collections::BTreeMap::new();
    for r in list {
        let name = r["name"].as_str().ok_or("Missing source filename.")?;
        let url = r["url"].as_str().ok_or("Missing source URL.")?;
        let raw = read(name, 2 * 1024 * 1024)?;
        if raw.len() as u64 != r["bytes"].as_u64().unwrap_or(0)
            || format!("{:x}", Sha256::digest(&raw)) != r["sha256"].as_str().unwrap_or("")
            || docs.insert(name, (url, raw)).is_some()
        {
            return Err("Exact unique reference document differs from its receipt.".into());
        }
    }
    let take = |docs: &mut std::collections::BTreeMap<&str, (&str, Vec<u8>)>,
                name: &str,
                url: &str|
     -> Result<Vec<u8>, String> {
        let (got, raw) = docs.remove(name).ok_or("Unique source document missing.")?;
        if got != url {
            return Err("Unexpected unique source origin.".into());
        }
        Ok(raw)
    };
    let raw = take(&mut docs, "unique-items.html", URL)?;
    let mut cards = parse(&raw)?
        .as_array()
        .cloned()
        .ok_or("Missing unique cards.")?;
    for c in &mut cards {
        c["availability"] = json!("listed_reference");
    }
    add_unrevealed(
        &mut cards,
        &take(
            &mut docs,
            "unrevealed.html",
            "https://poe2db.tw/us/Unrevealed",
        )?,
    )?;
    let variants = cards
        .iter()
        .filter_map(|c| {
            let name = c["name"].as_str()?;
            variant_names
                .contains(name)
                .then(|| Some((name.to_owned(), c["source"].as_str()?.to_owned())))
                .flatten()
        })
        .collect::<std::collections::BTreeMap<_, _>>();
    for (name, url) in variants {
        let slug = valid_page_path(&url).ok_or("Invalid exact variant source URL.")?;
        let raw = take(&mut docs, &format!("variant-{slug}.html"), &url)?;
        let v = parse_variants(&raw, &url, &name)?;
        cards.retain(|c| c["name"] != name);
        cards.extend(v);
    }
    if !docs.is_empty() {
        return Err("Unexpected unique reference document.".into());
    }
    Ok(UniqueReferences {
        sha256: expected_sha.into(),
        cards: json!(cards),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    #[ignore = "requires current independently retrieved PoE2DB HTML fixture"]
    fn actual_current_unique_reference_cards() {
        let path =
            std::path::PathBuf::from(std::env::var_os("EXILE_VERIFIED_UNIQUE_HTML").unwrap());
        let cards = parse(&std::fs::read(&path).unwrap()).unwrap();
        let data = cards.as_array().unwrap();
        println!("{} actual unique reference templates", data.len());
        let bite = data.iter().find(|r| r["name"] == "Winter's Bite").unwrap();
        assert!(
            bite["explicit"]
                .as_array()
                .unwrap()
                .iter()
                .any(|r| r.as_str().unwrap().contains("no more than once per enemy"))
        );
        assert_eq!(
            bite["visual"],
            "Art/2DItems/Weapons/OneHandWeapons/Daggers/Uniques/Nevermelt.dds"
        );
        assert!(data.len() > 500);
        if let Some(output) = std::env::var_os("EXILE_VERIFIED_UNIQUE_CARDS_OUTPUT") {
            let parent = path.parent().unwrap();
            let mut cards = cards.as_array().unwrap().clone();
            for c in &mut cards {
                c["availability"] = json!("listed_reference");
            }
            if parent.join("unrevealed.html").exists() {
                add_unrevealed(
                    &mut cards,
                    &std::fs::read(parent.join("unrevealed.html")).unwrap(),
                )
                .unwrap();
            }
            for (name, slug, count) in [
                ("Grand Spectrum", "Grand_Spectrum", 3),
                ("Grip of Kulemak", "Grip_of_Kulemak", 5),
            ] {
                let p = parent.join(format!("{slug}.html"));
                if p.exists() {
                    let variants = parse_variants(
                        &std::fs::read(p).unwrap(),
                        &format!("https://poe2db.tw/us/{slug}"),
                        name,
                    )
                    .unwrap();
                    assert_eq!(variants.len(), count);
                    cards.retain(|c| c["name"] != name);
                    cards.extend(variants);
                }
            }
            println!("Full supplements {} cards", cards.len());
            std::fs::write(output, serde_json::to_vec_pretty(&cards).unwrap()).unwrap();
        }
    }
}
