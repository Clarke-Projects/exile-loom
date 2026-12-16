//! Exact ordinary result transport. No imported modifiers are trusted until
//! they are checked against the base-specific pool of the active release.
use super::{Item, Pool, Rarity, RecordedAffix};
use serde_json::{Value, json};
use std::path::Path;
type R<T> = Result<T, Box<dyn std::error::Error + Send + Sync>>;
const FORMAT: &str = "demon-magus-ordinary-item";
pub const MAX_BYTES: usize = 32768;

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct VerifiedRoll {
    pub modifier: String,
    pub text: String,
    pub stats: Vec<(String, i64)>,
}

pub fn decode(v: &Value) -> R<Item> {
    let o = v.as_object().ok_or("Malformed saved item")?;
    if o.len() != 6
        || v["kind"] != FORMAT
        || v["schema"] != 1
        || v["dataset"] != catalog::DATASET
        || v["scope"] != "ordinary"
        || v["origin"] != "native-workbench"
    {
        return Err("Not a saved ordinary item for this verified catalog release".into());
    }
    let item = v["item"]
        .as_object()
        .filter(|o| o.len() == 4)
        .ok_or("Malformed exact item body")?;
    let base = item
        .get("base")
        .and_then(Value::as_str)
        .filter(|s| {
            s.starts_with("Metadata/Items/")
                && s.len() <= 250
                && s.bytes()
                    .all(|c| c.is_ascii_alphanumeric() || matches!(c, b'_' | b'/'))
        })
        .ok_or("Missing or invalid native base ID")?;
    let ilvl = item
        .get("itemLevel")
        .and_then(Value::as_u64)
        .filter(|n| (1..=100).contains(n))
        .ok_or("Invalid item level")? as u16;
    let rarity = match item.get("rarity").and_then(Value::as_str) {
        Some("normal") => Rarity::Normal,
        Some("magic") => Rarity::Magic,
        Some("rare") => Rarity::Rare,
        _ => return Err("Only normal, magic and rare ordinary items can be saved here".into()),
    };
    let affixes = item
        .get("explicits")
        .and_then(Value::as_array)
        .filter(|a| a.len() <= 6)
        .ok_or("Invalid ordinary explicit count")?;
    let mut explicits = Vec::new();
    for row in affixes {
        let obj = row
            .as_object()
            .filter(|x| x.len() == 2)
            .ok_or("Invalid explicit record")?;
        let id = obj
            .get("id")
            .and_then(Value::as_str)
            .filter(|s| {
                s.starts_with("mod:")
                    && s.len() <= 250
                    && s.bytes().all(|c| {
                        c.is_ascii_alphanumeric() || matches!(c, b'_' | b'/' | b'-' | b':')
                    })
            })
            .ok_or("Invalid native modifier ID")?;
        let rolls = obj
            .get("rolls")
            .and_then(Value::as_array)
            .filter(|a| (1..=16).contains(&a.len()))
            .ok_or("Missing exact native roll vector")?;
        let v = rolls
            .iter()
            .map(|n| {
                n.as_i64()
                    .filter(|n| (-1_000_000..=1_000_000).contains(n))
                    .ok_or("Invalid native roll number")
            })
            .collect::<Result<Vec<_>, _>>()?;
        explicits.push(RecordedAffix {
            id: id.to_owned(),
            rolls: v,
        });
    }
    Ok(Item::ordinary(base, ilvl, rarity, explicits))
}
pub fn encode(item: &Item, pool: &Pool) -> R<Value> {
    rows(item, pool)?;
    let v = json!({"kind":FORMAT,"schema":1,"dataset":catalog::DATASET,"scope":"ordinary","origin":"native-workbench",
        "item":{"base":item.base_id,"itemLevel":item.item_level,"rarity":match item.rarity {
            Rarity::Normal=>"normal",Rarity::Magic=>"magic",Rarity::Rare=>"rare",Rarity::Unique=>unreachable!()
        },"explicits":item.explicits.iter().map(|a|json!({"id":a.id,"rolls":a.rolls})).collect::<Vec<_>>()}});
    if decode(&v)? != *item {
        return Err("Saved item would not round trip".into());
    }
    Ok(v)
}
pub fn rows(item: &Item, pool: &Pool) -> R<Vec<VerifiedRoll>> {
    super::validate_base(pool, item)?;
    super::occupation(pool, item)?;
    item.explicits
        .iter()
        .map(|roll| {
            let a = &pool
                .entries
                .get(&roll.id)
                .ok_or("Exact modifier is absent")?
                .affix;
            let stats = a
                .rolls
                .as_ref()
                .ok_or("Exact roll definition is absent")?
                .iter()
                .zip(roll.rolls.iter())
                .map(|(bound, &v)| (bound.stat_id.clone(), v))
                .collect();
            Ok(VerifiedRoll {
                modifier: roll.id.clone(),
                text: a.text.clone(),
                stats,
            })
        })
        .collect()
}
pub fn validate(v: &Value, release: &Path) -> R<(Item, Pool)> {
    let sources = super::VerifiedSources::open(release)?;
    validate_from(v, &sources)
}
pub fn validate_from(v: &Value, sources: &super::VerifiedSources<'_>) -> R<(Item, Pool)> {
    let item = decode(v)?;
    let pool = sources.pool(&item.base_id)?;
    rows(&item, &pool)?;
    Ok((item, pool))
}
pub fn read(path: &Path) -> R<Value> {
    use std::io::Read;
    if !path.metadata()?.is_file() {
        return Err("Saved item is not a regular file".into());
    }
    let mut raw = Vec::new();
    std::fs::File::open(path)?
        .take(MAX_BYTES as u64 + 1)
        .read_to_end(&mut raw)?;
    if raw.len() > MAX_BYTES {
        return Err("Saved item exceeds 32 KiB".into());
    }
    Ok(serde_json::from_slice(&raw)?)
}
pub fn write_new(path: &Path, v: &Value) -> R<()> {
    use std::io::Write;
    let raw = serde_json::to_vec_pretty(v)?;
    if raw.len() > MAX_BYTES {
        return Err("Saved item exceeds 32 KiB".into());
    }
    // Commit finished bytes with a no-replace link, never truncate a previous export.
    let folder = path
        .parent()
        .filter(|p| p.is_dir())
        .ok_or("Missing export folder")?;
    let unique = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)?
        .as_nanos();
    let tmp = folder.join(format!(".demon-craft-{}-{unique}.tmp", std::process::id()));
    let mut create = std::fs::OpenOptions::new();
    create.create_new(true).write(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        create.mode(0o600);
    }
    let mut f = create.open(&tmp)?;
    let result = (|| -> R<()> {
        f.write_all(&raw)?;
        f.sync_all()?;
        drop(f);
        std::fs::hard_link(&tmp, path)?;
        Ok(())
    })();
    let _ = std::fs::remove_file(tmp);
    result
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn exact_saved_item_and_invalid_fixture_do_not_roundtrip() {
        let release = catalog::default_release();
        let base = "Metadata/Items/Weapons/OneHandWeapons/Wands/FourWand2";
        let pool = Pool::load(&release, base).unwrap();
        let a = pool
            .natural_affixes()
            .find(|a| a.text.contains("(25-27)% increased Cast Speed"))
            .unwrap();
        let roll = a.rolls.as_ref().unwrap();
        let item = Item::ordinary(
            base,
            84,
            Rarity::Magic,
            vec![RecordedAffix {
                id: a.id.clone(),
                rolls: roll.iter().map(|x| x.max).collect(),
            }],
        );
        let good = encode(&item, &pool).unwrap();
        assert_eq!(decode(&good).unwrap(), item);
        assert!(
            rows(&item, &pool).unwrap()[0]
                .stats
                .iter()
                .any(|(s, v)| s.contains("cast_speed") && *v == 27)
        );
        let mut bad = good.clone();
        bad["item"]["explicits"][0]["rolls"][0] = 900.into();
        assert!(rows(&decode(&bad).unwrap(), &pool).is_err());
        bad = good.clone();
        bad["item"]["rarity"] = "normal".into();
        assert!(rows(&decode(&bad).unwrap(), &pool).is_err());
        bad = good.clone();
        bad["dataset"] = "other".into();
        assert!(decode(&bad).is_err());
        let mut corrupted = item;
        corrupted.corrupted = true;
        assert!(encode(&corrupted, &pool).is_err());
        let folder =
            std::env::temp_dir().join(format!("demon-craft-share-test-{}", std::process::id()));
        std::fs::create_dir(&folder).unwrap();
        let path = folder.join("wand.json");
        write_new(&path, &good).unwrap();
        assert_eq!(read(&path).unwrap(), good);
        assert!(write_new(&path, &bad).is_err());
        assert_eq!(read(&path).unwrap(), good);
        std::fs::remove_dir_all(&folder).unwrap();
    }
}
