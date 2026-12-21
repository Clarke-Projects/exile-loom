//! Slot-addressed, revalidated alterations to the reviewed gem plan.
use super::{BUNDLED, Result, drafts::rules, pinned_payload};
use serde_json::{Value, json};
use std::collections::{BTreeMap, BTreeSet};
use std::sync::LazyLock;

pub(crate) const KEY: &str = "gem_overrides";
const BASE: &str = "gem_editor_base";
static RECORDS: LazyLock<Value> = LazyLock::new(|| {
    serde_json::from_str(include_str!("../../../assets/preview/gem-picker.json"))
        .expect("pinned gem picker")
});

static CUTTING: LazyLock<Value> = LazyLock::new(|| {
    serde_json::from_str(include_str!(
        "../../../assets/preview/gem-cutting-tiers.json"
    ))
    .expect("pinned player cutting tiers")
});
pub fn planned_minimum(id: &str) -> Option<u8> {
    u8::try_from(CUTTING["tiers"][id].as_u64()?).ok()
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Target {
    pub group: usize,
    /// None selects the active skill; Some selects a position in its link row.
    pub socket: Option<usize>,
}
#[derive(Clone, Debug)]
pub struct Candidate {
    pub id: String,
    pub name: String,
}
/// Artwork from the pinned gem registry, separate from gameplay properties.
pub fn artwork(id: &str) -> Option<&'static str> {
    record(id)?.get("art")?.as_str().filter(|s| !s.is_empty())
}

pub(super) fn record(id: &str) -> Option<&'static Value> {
    RECORDS["rows"].get(id)
}
fn text<'a>(v: &'a Value, k: &str) -> &'a str {
    v[k].as_str().unwrap_or("")
}
pub(super) fn active(id: &str) -> bool {
    record(id).is_some_and(|r| r["mult"].is_null())
        && rules::row(id).is_some_and(|r| matches!(r["role"].as_str(), Some("skill" | "companion")))
        && !id.contains("/SkillGemAscendancy")
        && id != MAGUS
}
pub(super) fn support(id: &str) -> bool {
    record(id).is_some_and(|r| r["mult"].is_u64())
}
/// Keep the pinned records for imports and older saves. Only refuse new
/// placements for IDs explicitly deleted or converted by GGG in 1.0.0:
/// https://pathofexile2.com/community/post/683
pub(super) fn support_placement_allowed(id: &str) -> bool {
    !matches!(
        id,
        "Metadata/Items/Gem/SupportGemCatharsis"
            | "Metadata/Items/Gem/SupportGemVolatility"
            | "Metadata/Items/Gems/SupportGemColdPenetration"
            | "Metadata/Items/Gems/SupportGemFirePenetration"
            | "Metadata/Items/Gems/SupportGemLightningPenetration"
    )
}

fn compatible(skill: &str, link: &str, siblings: &[Value], proxy: bool) -> bool {
    let (Some(a), Some(b)) = (rules::row(skill), rules::row(link)) else {
        return false;
    };
    let rec = record(skill);
    // Exact catalog recommendations cover minion attack/spell contexts.
    // They describe player use, not the added restrictions of Magus proxy casts.
    if !proxy
        && rec.is_some_and(|r| {
            r["recommended"]
                .as_array()
                .is_some_and(|ls| ls.iter().any(|x| x == link))
        })
    {
        return true;
    }
    let mut contexts = vec![&a["tags"]];
    if let Some(tags) = rec.and_then(|r| r["effect_tags"].as_array()) {
        contexts.extend(tags);
    }
    let minion = rec
        .and_then(|r| r["minion_tags"].as_array())
        .map(Vec::as_slice)
        .unwrap_or_default();
    let decide = |rule: &Value, id: &str, actual: &BTreeSet<&str>| {
        let mut allowed = actual.clone();
        if !record(id).is_some_and(|r| r["ignore_minion"] == true) {
            allowed.extend(minion.iter().filter_map(Value::as_str));
        }
        rules::type_compatibility_for_context(a, rule, &allowed, actual) == Some(true)
    };
    if contexts.into_iter().any(|tags| {
        let mut tags: BTreeSet<&str> = tags
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(Value::as_str)
            .collect();
        if proxy {
            tags.extend(["UsedByTotem", "UsedByProxy", "SupportedByDemonMagus"]);
        }
        loop {
            let before = tags.len();
            for (id, rule) in siblings
                .iter()
                .filter_map(spell_link_id)
                .filter(|s| *s != link && support(s))
                .filter_map(|id| Some((id, rules::row(id)?)))
            {
                if decide(rule, id, &tags) {
                    tags.extend(
                        rule["rule"]["added_types"]
                            .as_array()
                            .into_iter()
                            .flatten()
                            .filter_map(Value::as_str),
                    );
                }
            }
            if tags.len() == before {
                break;
            }
        }
        decide(b, link, &tags)
    }) {
        return true;
    }
    if proxy {
        return false;
    }
    static SEED: LazyLock<Value> = LazyLock::new(|| pinned_payload(BUNDLED).expect("pinned build"));
    [&*SEED, &*HOUND].into_iter().any(|seed| {
        seed["gems"].as_array().into_iter().flatten().any(|g| {
            g["id"] == skill
                && g["links"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .any(|s| s["id"] == link)
        })
    })
}
static HOUND: LazyLock<Value> = LazyLock::new(|| {
    let data: Value =
        serde_json::from_str(include_str!("../../../assets/preview/planned-hound.json"))
            .expect("pinned hound");
    json!({"gems":[data["skill"]]})
});
const MAGUS: &str = "Metadata/Items/Gems/SkillGemDemonMagus";
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum SlotKind {
    Active,
    Support,
    SocketedSpell,
}

pub(super) fn magus_spell(id: &str) -> bool {
    active(id)
        && rules::row(id).is_some_and(|r| {
            r["role"] == "skill"
                && rules::row(MAGUS).is_some_and(|m| rules::type_compatibility(r, m) == Some(true))
        })
}
fn spell_link_id(link: &Value) -> Option<&str> {
    link.as_str().or_else(|| link["id"].as_str())
}
pub(super) fn compatible_slot(skill: &str, links: &[Value], link: &str) -> bool {
    compatible(skill, link, links, false)
        || (skill == MAGUS
            && links.iter().any(|child| {
                spell_link_id(child)
                    .is_some_and(|id| magus_spell(id) && compatible(id, link, links, true))
            }))
}
/// A recorded capacity is authoritative. When a planned socketable skill has
/// none recorded, expose its prospective planning positions, not observed slots.
pub fn planned_capacity(row: &Value) -> usize {
    let filled = row["links"].as_array().map_or(0, Vec::len);
    row["cap"]
        .as_u64()
        .map(|n| n as usize)
        .unwrap_or_else(|| if active(text(row, "id")) { 5 } else { filled })
        .max(filled)
        .min(5)
}
pub fn mixed_socket(v: &Value, t: Target) -> bool {
    v["gems"]
        .get(t.group)
        .is_some_and(|g| g["id"] == MAGUS && t.socket.is_some_and(|i| i < planned_capacity(g)))
}
pub fn kind(v: &Value, t: Target) -> Option<SlotKind> {
    let row = v["gems"].get(t.group)?;
    let parent = text(row, "id");
    let Some(i) = t.socket else {
        return active(parent).then_some(SlotKind::Active);
    };
    if i >= planned_capacity(row) {
        return None;
    }
    let link = &row["links"][i];
    if link.is_null()
        || link["mult"].is_u64()
        || link["kind"] == "support"
        || link["unknown"] == true
    {
        return Some(SlotKind::Support);
    }
    (parent == MAGUS && magus_spell(text(link, "id"))).then_some(SlotKind::SocketedSpell)
}
pub fn editable(v: &Value, t: Target) -> bool {
    kind(v, t).is_some()
}
/// Filter exact pinned catalog names to options that would pass the full slot rule.
pub fn candidates(v: &Value, t: Target, query: &str) -> Vec<Candidate> {
    let Some(k) = kind(v, t) else {
        return Vec::new();
    };
    candidates_in(v, t, k, query)
}
pub fn candidates_in(v: &Value, t: Target, mode: SlotKind, query: &str) -> Vec<Candidate> {
    let Some(default) = kind(v, t) else {
        return Vec::new();
    };
    if mode != default && !(mixed_socket(v, t) && mode != SlotKind::Active) {
        return Vec::new();
    }
    let row = &v["gems"][t.group];
    let links = row["links"]
        .as_array()
        .map(Vec::as_slice)
        .unwrap_or_default();
    let context = links
        .iter()
        .enumerate()
        .filter(|(i, _)| Some(*i) != t.socket)
        .map(|(_, x)| x.clone())
        .collect::<Vec<_>>();
    let needle = query.trim().to_lowercase();
    let mut list = Vec::new();
    for (id, r) in RECORDS["rows"].as_object().into_iter().flatten() {
        let label = text(r, "name");
        if !label.to_lowercase().contains(&needle) {
            continue;
        }
        let allowed = match mode {
            SlotKind::Active => active(id) && planned_minimum(id).is_some(),
            SlotKind::SocketedSpell => {
                magus_spell(id)
                    && planned_minimum(id).is_some()
                    && links
                        .iter()
                        .enumerate()
                        .all(|(i, link)| t.socket == Some(i) || text(link, "id") != id)
            }
            SlotKind::Support => {
                support(id)
                    && support_placement_allowed(id)
                    && compatible_slot(text(row, "id"), &context, id)
                    && links
                        .iter()
                        .enumerate()
                        .filter(|(j, link)| Some(*j) != t.socket && link["mult"].is_u64())
                        .map(|(_, link)| text(link, "id"))
                        .all(|other| {
                            other != id
                                && rules::families(other)
                                    .iter()
                                    .all(|f| !rules::families(id).contains(f))
                        })
            }
        };
        if allowed {
            list.push(Candidate {
                id: id.clone(),
                name: label.into(),
            });
        }
    }
    list.sort_by_key(|r| {
        (
            r.name.to_lowercase() != needle,
            r.name.to_lowercase(),
            r.id.clone(),
        )
    });
    list
}
fn specification(row: &Value, base: &Value) -> Value {
    let links: Vec<Value> = row["links"]
        .as_array()
        .into_iter()
        .flatten()
        .enumerate()
        .map(|(i, l)| {
            if text(row, "id") == MAGUS
                && !l.is_null()
                && !l["mult"].is_u64()
                && base["links"].get(i) != Some(l)
            {
                json!({"id":l["id"], "lv":l["lv"]})
            } else {
                l["id"].clone()
            }
        })
        .collect();
    json!({"id":row["id"], "lv":row["lv"], "links":links})
}
fn render(base: &Value, spec: &Value) -> Result<Value> {
    if spec
        .as_object()
        .is_none_or(|o| o.len() != 3 || !["id", "lv", "links"].iter().all(|k| o.contains_key(*k)))
    {
        return Err("Malformed gem editor row.".into());
    }
    let old_id = text(base, "id");
    let id = text(spec, "id");
    let same = id == old_id;
    let lv = spec["lv"].as_u64();
    let socketable = active(old_id);
    if !same && !(socketable && active(id)) {
        return Err("This skill must come from its item or ascendancy.".into());
    }
    if if socketable {
        lv.is_none_or(|n| !(1..=20).contains(&n))
    } else {
        spec["lv"] != base["lv"]
    } {
        return Err("Choose a supported gem level (1–20 for socketable skills).".into());
    }
    let old_links = base["links"]
        .as_array()
        .ok_or("Missing source gem slots.")?;
    let new_links = spec["links"]
        .as_array()
        .ok_or("Missing gem editor links.")?;
    let cap = planned_capacity(base);
    if new_links.len() > cap || new_links.len() < old_links.len() {
        return Err("This gem edit exceeds the available planned socket positions.".into());
    }
    let mut row = if same {
        base.clone()
    } else {
        record(id).ok_or("Unlisted skill gem.")?.clone()
    };
    row["lv"] = spec["lv"].clone();
    if !same && let Some(cap) = base.get("cap") {
        row["cap"] = cap.clone();
    }
    let mut roster = Vec::with_capacity(cap);
    let mut used = BTreeSet::<String>::new();
    let mut families = BTreeSet::<String>::new();
    let mut spells = BTreeSet::<String>::new();
    for (i, key) in new_links.iter().enumerate() {
        let old = old_links.get(i).unwrap_or(&Value::Null);
        let old_spell = !old.is_null() && !old["mult"].is_u64();
        if id == MAGUS && same {
            if let Some(spec) = key.as_object() {
                let spell = key["id"]
                    .as_str()
                    .filter(|s| magus_spell(s))
                    .ok_or("This spell cannot be socketed in Demon Magus.")?;
                let level = key["lv"]
                    .as_u64()
                    .filter(|n| (1..=20).contains(n))
                    .ok_or("Choose a socketed spell base level from 1 to 20.")?;
                if spec.len() != 2 || !spells.insert(spell.to_owned()) {
                    return Err(
                        "Use a different eligible spell in each Demon Magus spell slot.".into(),
                    );
                }
                let mut child = record(spell).ok_or("Missing pinned spell.")?.clone();
                child["lv"] = json!(level);
                roster.push(child);
                continue;
            }
            if old_spell && *key == old["id"] {
                if !spells.insert(text(old, "id").to_owned()) {
                    return Err("Use distinct verified spells in Demon Magus.".into());
                }
                roster.push(old.clone());
                continue;
            }
        } else if old_spell {
            if *key != old["id"] || !same {
                return Err("This embedded skill cannot be replaced.".into());
            }
            roster.push(old.clone());
            continue;
        }
        if *key == Value::Null {
            roster.push(Value::Null);
            continue;
        }
        let link = key.as_str().ok_or("Missing catalog support ID.")?;
        let keep = same && *key == old["id"];
        if !keep && !(support(link) && compatible_slot(id, new_links, link)) {
            return Err("This support is not verified for the selected skill.".into());
        }
        if !used.insert(link.to_owned())
            || rules::families(link)
                .into_iter()
                .any(|f| !families.insert(f))
        {
            return Err("A support or its family is already used in this skill.".into());
        }
        roster.push(if keep {
            old.clone()
        } else {
            record(link).ok_or("Unlisted support gem.")?.clone()
        });
    }
    row["links"] = json!(roster);
    Ok(row)
}
fn overlay(v: &Value) -> Result<Vec<Value>> {
    let mut rows = v["gems"]
        .as_array()
        .ok_or("Missing pinned gem groups.")?
        .clone();
    let editor = v[KEY]
        .as_object()
        .filter(|o| !o.is_empty() && o.len() <= rows.len())
        .ok_or("Malformed gem edit list.")?;
    for (i, spec) in editor {
        let index = i
            .parse::<usize>()
            .ok()
            .filter(|n| n.to_string() == *i)
            .ok_or("Invalid skill position.")?;
        let row = rows.get_mut(index).ok_or("Unknown skill position.")?;
        *row = render(row, spec)?;
    }
    Ok(rows)
}
pub(super) fn rebuild_into(source: &Value, baseline: &mut Value) -> Result<()> {
    if source.get(KEY).is_some() {
        overlay(source)?;
        baseline[KEY] = source[KEY].clone();
    }
    Ok(())
}
pub(super) fn project(v: &mut Value) {
    if v.get(KEY).is_some()
        && let Ok(rows) = overlay(v)
    {
        v[BASE] = v["gems"].clone();
        v["gems"] = json!(rows);
    }
}
pub(super) fn unproject(v: &mut Value) -> Result<()> {
    if let Some(raw) = v.as_object_mut().and_then(|o| o.remove(BASE)) {
        let shown = std::mem::replace(&mut v["gems"], raw);
        if shown != json!(overlay(v)?) {
            return Err("The displayed gem layout does not match the saved edit.".into());
        }
    } else if v.get(KEY).is_some() {
        return Err("The custom gem layout is missing its exact source.".into());
    }
    Ok(())
}
pub(super) fn apply(raw: &mut Value, t: Target, id: Option<&str>, level: u8) -> Result<()> {
    let original = raw["gems"].get(t.group).ok_or("Unknown skill group.")?;
    let current = if raw.get(KEY).is_some() {
        overlay(raw)?[t.group].clone()
    } else {
        original.clone()
    };
    let mut view = raw.clone();
    view["gems"][t.group] = current.clone();
    kind(&view, t).ok_or("This skill or socket is not editable.")?;
    let mut spec = specification(&current, original);
    let links = spec["links"]
        .as_array_mut()
        .ok_or("Missing support slots.")?;
    if let Some(i) = t.socket {
        links.resize(links.len().max(i + 1), Value::Null);
    }
    match t.socket {
        Some(i) if mixed_socket(&view, t) && id.is_some_and(magus_spell) => {
            let id = id.ok_or("Choose a socketed spell.")?;
            if current["links"][i]["id"] != id && planned_minimum(id).is_none() {
                return Err("This spell has no verified player cutting tier.".into());
            }
            if current["links"][i]["lv"] != level
                && planned_minimum(id).is_some_and(|min| level < min)
            {
                return Err("Choose a base level at or above this gem's cutting tier.".into());
            }
            let old = &original["links"][i];
            links[i] = if old["id"] == id && old["lv"] == level {
                json!(id)
            } else {
                json!({"id":id, "lv":level})
            };
        }
        Some(i) => {
            if id
                .is_some_and(|id| current["links"][i]["id"] != id && !support_placement_allowed(id))
            {
                return Err("This gem is no longer available for new support links.".into());
            }
            links[i] = id.map_or(Value::Null, |id| json!(id));
        }
        None => {
            let id = id.ok_or("Choose a skill gem.")?;
            let replacing = *id != current["id"];
            let min = planned_minimum(id);
            if replacing && min.is_none() {
                return Err("This skill has no verified player cutting tier.".into());
            }
            if (replacing || current["lv"] != level) && min.is_some_and(|min| level < min) {
                return Err("Choose a base level at or above this gem's cutting tier.".into());
            }
            if replacing {
                for link in links {
                    if link
                        .as_str()
                        .is_some_and(|s| !support(s) || !compatible(id, s, &[], false))
                    {
                        *link = Value::Null;
                    }
                }
            }
            spec["id"] = json!(id);
            spec["lv"] = json!(level);
        }
    }
    let new = render(original, &spec)?;
    if new == current {
        return Err("This gem slot is unchanged.".into());
    }
    let key = t.group.to_string();
    let mut list: BTreeMap<String, Value> = raw[KEY]
        .as_object()
        .map(|o| o.clone().into_iter().collect())
        .unwrap_or_default();
    if new == *original {
        list.remove(&key);
    } else {
        list.insert(key, spec);
    }
    if list.is_empty() {
        raw.as_object_mut().unwrap().remove(KEY);
    } else {
        raw[KEY] = json!(list);
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    fn index(v: &Value, name: &str) -> usize {
        v["gems"]
            .as_array()
            .unwrap()
            .iter()
            .position(|g| g["name"] == name)
            .unwrap()
    }
    fn has(v: &Value, name: &str, position: usize, query: &str) -> bool {
        candidates(
            v,
            Target {
                group: index(v, name),
                socket: Some(position),
            },
            query,
        )
        .iter()
        .any(|r| r.name == query)
    }
    #[test]
    fn pinned_minion_actions_and_magus_proxy_restrictions() {
        let v = super::super::Build::original().model(calc::planned());
        assert!(has(&v, "Summon Infernal Hound", 1, "Rapid Attacks II"));
        assert!(has(&v, "Skeletal Brute", 3, "Rapid Attacks II"));
        assert!(has(&v, "Skeletal Frost Mage", 4, "Pierce II"));
        assert!(!has(&v, "Summon Infernal Hound", 1, "Loyalty"));
        assert!(!has(&v, "Summon Infernal Hound", 1, "Meat Shield I"));
        assert!(!has(&v, "Skeletal Frost Mage", 4, "Considered Casting"));
        assert!(has(&v, "Entangle", 4, "Considered Casting"));
        assert!(!has(&v, "Demon Magus", 3, "Considered Casting"));
        assert!(has(&v, "Demon Magus", 3, "Cold Attunement"));
        let all = candidates(
            &v,
            Target {
                group: index(&v, "Entangle"),
                socket: Some(4),
            },
            "",
        );
        assert!(
            all.len() > 160,
            "show the complete compatible list: {}",
            all.len()
        );
        for (id, mult) in [
            ("Metadata/Items/Gem/SupportGemVanguard", 110),
            ("Metadata/Items/Gem/SupportGemVanguardTwo", 110),
            ("Metadata/Items/Gems/SupportGemPerpetualCharge", 130),
        ] {
            assert_eq!(record(id).unwrap()["mult"], mult);
        }
    }

    #[test]
    fn magus_mixed_socket_and_supported_minion_empty_slot_roundtrip() {
        let mut v = super::super::current_plan_payload().unwrap();
        let magus = index(&v, "Demon Magus");
        let target = Target {
            group: magus,
            socket: Some(0),
        };
        let base = v["gems"][magus].clone();
        assert_eq!(kind(&v, target), Some(SlotKind::SocketedSpell));
        assert!(mixed_socket(&v, target));
        let support = candidates_in(&v, target, SlotKind::Support, "Last Gasp")
            .into_iter()
            .find(|c| c.name == "Last Gasp")
            .unwrap();
        apply(&mut v, target, Some(&support.id), 1).unwrap();
        assert_eq!(overlay(&v).unwrap()[magus]["links"][0]["name"], "Last Gasp");
        apply(&mut v, target, None, 1).unwrap();
        assert!(overlay(&v).unwrap()[magus]["links"][0].is_null());
        let frost = index(&v, "Skeletal Frost Mage");
        let empty = Target {
            group: frost,
            socket: Some(4),
        };
        let pierce = candidates(&v, empty, "Pierce II")
            .into_iter()
            .find(|c| c.name == "Pierce II")
            .unwrap();
        apply(&mut v, empty, Some(&pierce.id), 1).unwrap();
        apply(
            &mut v,
            target,
            Some(base["links"][0]["id"].as_str().unwrap()),
            20,
        )
        .unwrap();
        let shown = overlay(&v).unwrap();
        assert_eq!(shown[magus], base);
        assert_eq!(shown[frost]["links"][4]["name"], "Pierce II");
        assert!(shown[frost]["links"][3].is_null());
        super::super::rolls::validate(&v).unwrap();
    }
}
