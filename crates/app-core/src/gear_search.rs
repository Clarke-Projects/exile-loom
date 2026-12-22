//! Copy-only searches for the English PoE 2 vendor/stash textbox, not trade
//! site URLs. Quoted terms intersect; alternatives within a term are ORed.
//! GGG 0.5.0 increased the textbox to 250 characters and matches advanced
//! item descriptions: https://www.pathofexile.com/forum/view-thread/3932540
use loadout::{GearClass, Slot};
use serde_json::Value;
use std::{collections::BTreeSet, fmt};

pub const QUERY_LIMIT: usize = 250;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Kind {
    Bases,
    Unique,
    Affixes,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Query {
    pub text: String,
    pub kind: Kind,
    /// Recorded lines not represented by the single slot search.
    pub omitted_affixes: usize,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum Error {
    NoItem,
    NoLoadout,
    NoAffixes,
    MissingIdentity,
    UnsearchableText,
    UnsearchableSlot(Slot),
    TooLong,
}

impl fmt::Display for Error {
    fn fmt(&self, out: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NoItem => out.write_str("Equip or select an item first."),
            Self::NoLoadout => out.write_str("No equipment is recorded in this loadout."),
            Self::NoAffixes => {
                out.write_str("No searchable ordinary affixes are recorded in this loadout.")
            }
            Self::MissingIdentity => {
                out.write_str("This item has no exact base or unique name recorded.")
            }
            Self::UnsearchableText => out
                .write_str("The recorded name cannot be safely quoted for the game's search box."),
            Self::UnsearchableSlot(slot) => write!(
                out,
                "The {} slot has no searchable modifier or item name.",
                slot.calculation_key()
            ),
            Self::TooLong => write!(
                out,
                "This search does not fit the {QUERY_LIMIT}-character game textbox."
            ),
        }
    }
}

impl std::error::Error for Error {}

fn len(s: &str) -> usize {
    // Conservatively respect both code-point and UTF-16 counts.
    s.encode_utf16().count()
}

fn searchable(s: &str) -> bool {
    !s.is_empty()
        && !s
            .chars()
            .any(|c| c.is_control() || matches!(c, '"' | '\u{2028}' | '\u{2029}'))
}

fn push_literal(out: &mut String, c: char) {
    if matches!(
        c,
        '\\' | '^' | '$' | '.' | '|' | '?' | '*' | '+' | '(' | ')' | '[' | ']' | '{' | '}'
    ) {
        out.push('\\');
    }
    out.push(c);
}

fn literal(s: &str) -> String {
    let mut out = String::new();
    for c in s.chars() {
        push_literal(&mut out, c);
    }
    out
}

fn term(pattern: &str) -> String {
    format!("\"{pattern}\"")
}

fn or_term(parts: &[String]) -> String {
    term(&parts.join("|"))
}

fn unique(row: &Value) -> bool {
    row["rarity"]
        .as_str()
        .is_some_and(|v| v.eq_ignore_ascii_case("unique"))
        || row["id"].as_str().is_some_and(|v| v.starts_with("unique:"))
}

/// Enrich a search-only projection from an item's exact pinned catalog ID.
/// A rare item's generated display name is never treated as its base. Existing
/// names, recorded rolls, sockets and other evidence are not changed.
pub fn with_catalog_identity(
    row: &Value,
    slot: Slot,
    catalog: &builds::drafts::Catalog<'_>,
) -> Value {
    let mut result = row.clone();
    let is_unique = unique(row);
    let name_field = if is_unique { "name" } else { "baseName" };
    let needs_name = row[name_field]
        .as_str()
        .is_none_or(|name| name.trim().is_empty());
    let needs_category = row["category"]
        .as_str()
        .is_none_or(|name| name.trim().is_empty());
    if !needs_name && !needs_category {
        return result;
    }

    let Some(id) = row["id"].as_str().filter(|id| {
        if is_unique {
            id.starts_with("unique:")
        } else {
            id.starts_with("Metadata/Items/")
        }
    }) else {
        return result;
    };
    let Some(record) = catalog.gear_record(slot, id) else {
        return result;
    };
    let Some(category) = record["category"].as_str().filter(|category| {
        GearClass::from_base_category(category).is_some_and(|class| class.fits(slot))
    }) else {
        return result;
    };
    if record["id"] != id
        || unique(&record) != is_unique
        || (!needs_category && row["category"] != category)
    {
        return result;
    }
    let Some(name) = record[name_field]
        .as_str()
        .filter(|name| searchable(name.trim()) && catalog::player_equipment_name(name))
    else {
        return result;
    };

    if needs_name {
        result[name_field] = Value::from(name);
    }
    if needs_category {
        result["category"] = Value::from(category);
    }
    result
}

/// Project the selected loadout for search without changing displayed or saved
/// item data. The slot-map shape and the existing search grammar are preserved.
pub fn with_catalog_identities(items: &Value, catalog: &builds::drafts::Catalog<'_>) -> Value {
    let mut result = items.clone();
    for slot in Slot::ALL {
        let key = slot.calculation_key();
        if let Some(row) = items.get(key).filter(|row| row.is_object()) {
            result[key] = with_catalog_identity(row, slot, catalog);
        }
    }
    result
}

fn identity(row: &Value) -> Result<(Kind, String), Error> {
    let kind = if unique(row) {
        Kind::Unique
    } else {
        Kind::Bases
    };
    let name = match kind {
        Kind::Unique => row["name"].as_str(),
        // Keep a crafted or captured rare item's base independent of its
        // generated name. Canonical base-only rows explicitly identify as such.
        Kind::Bases => row["baseName"]
            .as_str()
            .filter(|s| !s.trim().is_empty())
            .or_else(|| {
                (row["rarity"] == "Base target"
                    && row["id"]
                        .as_str()
                        .is_some_and(|id| id.starts_with("Metadata/Items/")))
                .then(|| row["name"].as_str())
                .flatten()
            }),
        Kind::Affixes => unreachable!("identity only describes exact items"),
    }
    .map(str::trim)
    .filter(|s| !s.is_empty())
    .ok_or(Error::MissingIdentity)?;
    if !searchable(name) {
        return Err(Error::UnsearchableText);
    }
    let name = literal(name);
    Ok((
        kind,
        match kind {
            // Unique names are whole lines. Use word boundaries for bases so a
            // Magic item with a generated prefix or suffix can also be found.
            Kind::Unique => format!("^{name}$"),
            Kind::Bases => format!(r"\b{name}\b"),
            Kind::Affixes => unreachable!("identity only describes exact items"),
        },
    ))
}

fn category(row: &Value) -> Option<&str> {
    let name = row["category"].as_str()?;
    GearClass::from_base_category(name)?;
    Some(name)
}

fn category_term(row: &Value) -> Option<String> {
    category(row).map(|name| term(&format!("^item class: {}$", literal(name))))
}

fn endpoint(s: &str) -> bool {
    let s = s.strip_prefix(['+', '-']).unwrap_or(s);
    let mut pieces = s.split('.');
    let digits = |part: &str| !part.is_empty() && part.bytes().all(|c| c.is_ascii_digit());
    pieces.next().is_some_and(digits) && pieces.next().is_none_or(digits) && pieces.next().is_none()
}

fn tooltip_range(s: &str) -> Option<bool> {
    for (i, c) in s.char_indices().skip(1) {
        if matches!(c, '-' | '–' | '—') && endpoint(&s[..i]) && endpoint(&s[i + c.len_utf8()..])
        {
            // Certain resistance rolls have negative endpoints; retain that
            // sign instead of advertising a penalty as a positive match.
            if s[..i].starts_with('-') != s[i + c.len_utf8()..].starts_with('-') {
                return None;
            }
            return Some(s[..i].starts_with('-'));
        }
    }
    None
}

fn affix_pattern(raw: &str, from_workbench: bool) -> Option<String> {
    let raw = raw
        .split_once(" · exact roll ")
        .map_or(raw, |(s, _)| s)
        .trim();
    if !searchable(raw)
        || raw.len() > QUERY_LIMIT * 4
        || !raw.bytes().any(|c| c.is_ascii_digit())
        || raw.ends_with("(implicit)")
        || raw.ends_with("(enchant)")
        || raw.ends_with("(rune)")
        || raw.ends_with("(bonded)")
        || [
            "Requires ",
            "Item Level:",
            "Quality:",
            "Sockets:",
            "Armour:",
            "Evasion Rating:",
            "Energy Shield:",
            "Physical Damage:",
            "Attack Speed:",
            "Grants Skill:",
            "Note:",
            "Source:",
        ]
        .iter()
        .any(|prefix| raw.starts_with(prefix))
    {
        return None;
    }
    let cleaned = if from_workbench {
        crate::game_text::clean_game_text(raw)
    } else {
        raw.to_owned()
    };
    if !searchable(&cleaned) {
        return None;
    }
    let mut out = "^".to_owned();
    let mut rest = cleaned.as_str();
    while let Some(c) = rest.chars().next() {
        if c == '('
            && let Some((inside, after)) = rest[1..].split_once(')')
            && let Some(negative) = tooltip_range(inside)
        {
            if negative {
                out.push('-');
            }
            out.push_str(r"\d+");
            if inside.contains('.') {
                out.push_str(r"(\.\d+)?");
            }
            rest = after;
            continue;
        }
        if c.is_ascii_digit() {
            let digits = rest.bytes().take_while(|c| c.is_ascii_digit()).count();
            out.push_str(r"\d+");
            rest = &rest[digits..];
            if let Some(after_dot) = rest.strip_prefix('.') {
                let fraction = after_dot.bytes().take_while(|c| c.is_ascii_digit()).count();
                if fraction > 0 {
                    out.push_str(r"(\.\d+)?");
                    rest = &after_dot[fraction..];
                }
            }
        } else {
            push_literal(&mut out, c);
            rest = &rest[c.len_utf8()..];
        }
    }
    out.push('$');
    Some(out)
}

fn candidates(row: &Value) -> &[Value] {
    // Validated draft rows and captured equipment have an explicit lines
    // array. An item known only from a base does not acquire imagined affixes.
    row["lines"]
        .as_array()
        .map(Vec::as_slice)
        .unwrap_or_default()
}

pub fn slot_query(row: &Value) -> Result<Query, Error> {
    if !row.is_object() {
        return Err(Error::NoItem);
    }
    let class = category_term(row);
    let mut omitted_affixes = 0;
    let mut clauses = Vec::new();
    let from_workbench = row["craft_exact"] == true;
    if !unique(row)
        && let Some(class) = &class
    {
        let rarity = term("^rarity: (magic|rare)$");
        for line in candidates(row) {
            let Some(pattern) = line.as_str().and_then(|s| affix_pattern(s, from_workbench)) else {
                omitted_affixes += 1;
                continue;
            };
            if clauses.contains(&pattern) {
                continue;
            }
            let used = len(class)
                + len(&rarity)
                + 2
                + 2
                + clauses.iter().map(|s: &String| len(s) + 1).sum::<usize>();
            if used + len(&pattern) > QUERY_LIMIT {
                omitted_affixes += 1;
                continue;
            }
            clauses.push(pattern);
        }
        if !clauses.is_empty() {
            return Ok(Query {
                text: format!("{class} {rarity} {}", or_term(&clauses)),
                kind: Kind::Affixes,
                omitted_affixes,
            });
        }
    } else if !unique(row) {
        omitted_affixes = candidates(row).len();
    }
    let (kind, identity) = identity(row)?;
    let identity = term(&identity);
    let text = match (class, kind) {
        (Some(class), Kind::Unique) => format!("{class} \"^rarity: unique$\" {identity}"),
        (None, Kind::Unique) => format!("\"^rarity: unique$\" {identity}"),
        (Some(class), _) => format!("{class} {identity}"),
        (None, _) => identity,
    };
    if len(&text) > QUERY_LIMIT {
        return Err(Error::TooLong);
    }
    Ok(Query {
        text,
        kind,
        omitted_affixes,
    })
}

/// One vendor/stash paste for the whole selected loadout. Like a guide's
/// broad search, this matches ANY wanted stat, exact unique, or base-only
/// target. Quoted terms are ANDed by the game, so concatenating complete
/// slot queries would make incompatible item classes mutually exclude.
pub fn loadout_query(items: &Value) -> Result<Query, Error> {
    let items = items.as_object().ok_or(Error::NoLoadout)?;
    let mut groups = Vec::new();
    let mut classes = BTreeSet::new();
    let mut ordinary_stats_only = true;
    let mut all_affixes = BTreeSet::new();
    let mut unsupported = 0;
    for slot in Slot::ALL {
        let Some(row) = items
            .get(slot.calculation_key())
            .filter(|row| !row.is_null())
        else {
            continue;
        };
        let mut choices = BTreeSet::new();
        if !unique(row) {
            for line in candidates(row) {
                let Some(line) = line.as_str() else {
                    unsupported += 1;
                    continue;
                };
                for line in line.lines() {
                    let Some(pattern) = affix_pattern(line, row["craft_exact"] == true) else {
                        unsupported += 1;
                        continue;
                    };
                    // Strip a positive magnitude only where the rest of the
                    // line still identifies the operation and stat. Keep
                    // full patterns for negative, embedded and other rolls.
                    let fragment = [r"^\+\d+ to ", r"^\+\d+% to ", r"^\d+% increased "]
                        .iter()
                        .find_map(|prefix| {
                            let tail = pattern.strip_prefix(prefix)?;
                            let phrase = if prefix.ends_with("increased ") {
                                "increased "
                            } else {
                                "to "
                            };
                            Some(format!("{phrase}{tail}"))
                        })
                        .unwrap_or(pattern);
                    all_affixes.insert(fragment.clone());
                    choices.insert(fragment);
                }
            }
        }
        let stat_class = (!choices.is_empty()).then(|| category(row)).flatten();
        if let Some(class) = stat_class {
            classes.insert(literal(class));
        } else {
            ordinary_stats_only = false;
        }
        if choices.is_empty() {
            let (kind, pattern) = identity(row).map_err(|_| Error::UnsearchableSlot(slot))?;
            let pattern = if kind == Kind::Bases {
                // Plain base text also finds generated magic names. A
                // broad search need not depend on word-boundary support.
                pattern[2..pattern.len() - 2].to_owned()
            } else {
                pattern
            };
            choices.insert(pattern);
        }
        groups.push(choices);
    }
    if groups.is_empty() {
        return Err(Error::NoLoadout);
    }
    // Cover every populated slot before adding optional modifiers. A
    // shared alternative covers every slot that requested it.
    let mut selected = BTreeSet::new();
    for choices in &groups {
        if choices.is_disjoint(&selected) {
            let pick = choices
                .iter()
                .min_by_key(|s| {
                    (
                        len(s),
                        std::cmp::Reverse(groups.iter().filter(|g| g.contains(*s)).count()),
                        *s,
                    )
                })
                .expect("every slot contributed a modifier or identity");
            selected.insert(pick.clone());
        }
    }
    let size = |parts: &BTreeSet<String>| 1 + parts.iter().map(|s| len(s) + 1).sum::<usize>();
    // A guide-style rarity and class intersection is valid for an
    // all-ordinary wishlist. A mixed wishlist must not AND those guards
    // with an exact unique or an unmodified base.
    let prefix = if ordinary_stats_only {
        format!(
            r#""^rarity: (r|m)" "^item class: ({})$" "#,
            classes.into_iter().collect::<Vec<_>>().join("|")
        )
    } else {
        String::new()
    };
    let mut used = len(&prefix) + size(&selected);
    if used > QUERY_LIMIT {
        return Err(Error::TooLong);
    }
    // Owner reference 2026-12-22: keep ALL stats per occupied slot as the
    // box allows — deepen every slot round-robin (each slot's next
    // alternative before any slot advances twice) instead of flooding with
    // globally shortest fragments. Shared fragments are never duplicated.
    let mut rank = 0;
    loop {
        let mut any = false;
        for choices in &groups {
            let Some(fragment) = choices.iter().nth(rank) else {
                continue;
            };
            any = true;
            if !selected.contains(fragment) && used + len(fragment) < QUERY_LIMIT {
                selected.insert(fragment.clone());
                used += len(fragment) + 1;
            }
        }
        if !any {
            break;
        }
        rank += 1;
    }
    let omitted_affixes = unsupported + all_affixes.difference(&selected).count();
    Ok(Query {
        text: prefix + &or_term(&selected.into_iter().collect::<Vec<_>>()),
        kind: if all_affixes.is_empty() {
            Kind::Bases
        } else {
            Kind::Affixes
        },
        omitted_affixes,
    })
}

/// A broad vendor scan like a guide's leveling search: an eligible item
/// class AND any of the recorded wanted modifiers. Cross-matches between
/// classes are allowed by design. Use per-slot search for stricter targeting.
pub fn loadout_stat_queries(items: &Value) -> Result<Vec<Query>, Error> {
    let items = items.as_object().ok_or(Error::NoLoadout)?;
    let mut batches = Vec::new();
    let mut classes = BTreeSet::new();
    let mut patterns = BTreeSet::new();
    let mut omitted_affixes = 0;
    let build = |classes: &BTreeSet<&str>, patterns: &BTreeSet<String>| {
        let classes = classes
            .iter()
            .map(|name| literal(name))
            .collect::<Vec<_>>()
            .join("|");
        let mods = patterns
            .iter()
            .map(String::as_str)
            .collect::<Vec<_>>()
            .join("|");
        format!("\"^item class: ({classes})$\" \"^rarity: (magic|rare)$\" \"{mods}\"")
    };
    for slot in Slot::ALL {
        let Some(row) = items
            .get(slot.calculation_key())
            .filter(|row| row.is_object() && !unique(row))
        else {
            continue;
        };
        let Some(class) = category(row) else {
            omitted_affixes += candidates(row).len();
            continue;
        };
        for line in candidates(row) {
            let Some(pattern) = line
                .as_str()
                .and_then(|text| affix_pattern(text, row["craft_exact"] == true))
            else {
                omitted_affixes += 1;
                continue;
            };
            let single_classes = BTreeSet::from([class]);
            let single_patterns = BTreeSet::from([pattern.clone()]);
            if len(&build(&single_classes, &single_patterns)) > QUERY_LIMIT {
                omitted_affixes += 1;
                continue;
            }
            let mut next_classes = classes.clone();
            let mut next_patterns = patterns.clone();
            next_classes.insert(class);
            next_patterns.insert(pattern);
            if len(&build(&next_classes, &next_patterns)) > QUERY_LIMIT {
                batches.push(Query {
                    text: build(&classes, &patterns),
                    kind: Kind::Affixes,
                    omitted_affixes: 0,
                });
                classes = single_classes;
                patterns = single_patterns;
            } else {
                classes = next_classes;
                patterns = next_patterns;
            }
        }
    }
    if !patterns.is_empty() {
        batches.push(Query {
            text: build(&classes, &patterns),
            kind: Kind::Affixes,
            omitted_affixes: 0,
        });
    }
    if batches.is_empty() {
        return Err(Error::NoAffixes);
    }
    for q in &mut batches {
        q.omitted_affixes = omitted_affixes;
    }
    Ok(batches)
}

#[cfg(test)]
mod tests {
    use super::*;
    use regex::RegexBuilder;
    use serde_json::json;

    // Offline emulation of the quoted AND / alternatives / tooltip line
    // matching demonstrated in the guide, not the live game engine.
    fn highlights(query: &Query, tooltip: &str) -> bool {
        query.text.split('"').skip(1).step_by(2).all(|p| {
            RegexBuilder::new(p)
                .case_insensitive(true)
                .multi_line(true)
                .build()
                .unwrap()
                .is_match(tooltip)
        })
    }

    #[test]
    fn exact_catalog_identity_restores_the_original_planned_wand_search() {
        let plan: Value =
            serde_json::from_str(include_str!("../../../assets/preview/planned-input.json"))
                .unwrap();
        let source = Value::Object(
            plan["items"]
                .as_array()
                .unwrap()
                .iter()
                .map(|item| (item["slot"].as_str().unwrap().to_owned(), item.clone()))
                .collect(),
        );
        let release = catalog::default_release();
        let catalog = builds::drafts::Catalog::new(&release);
        let projected = with_catalog_identities(&source, &catalog);
        assert!(source["main"].get("baseName").is_none());
        assert_eq!(projected["main"]["name"], "Bone Wand");
        assert_eq!(projected["main"]["baseName"], "Bone Wand");
        assert_eq!(projected["main"]["lines"], source["main"]["lines"]);
        let q = loadout_query(&projected).unwrap();
        assert!(highlights(&q, "Bones of Ullr"));
        assert!(len(&q.text) <= QUERY_LIMIT, "{}", q.text);
        assert!(q.text.contains('|'));
    }

    #[test]
    fn captured_accessories_work_in_the_same_search_builder() {
        let captured: Value = serde_json::from_str(include_str!(
            "../../../assets/preview/in-game-equipment.json"
        ))
        .unwrap();
        let data = Value::Object(captured["current"]["slots"].as_object().unwrap().clone());
        let release = catalog::default_release();
        let search = with_catalog_identities(&data, &builds::drafts::Catalog::new(&release));
        let query = loadout_query(&search).unwrap();
        for (slot, base) in [
            ("amulet", "Crimson Amulet"),
            ("ring1", "Unset Ring"),
            ("ring2", "Amethyst Ring"),
        ] {
            assert!(
                highlights(&query, base)
                    || candidates(&search[slot])
                        .iter()
                        .any(|line| { line.as_str().is_some_and(|text| highlights(&query, text)) }),
                "{slot}: {base}, {}",
                query.text
            );
            assert!(slot_query(&search[slot]).is_ok());
            assert_eq!(search[slot]["lines"], data[slot]["lines"]);
        }
    }

    #[test]
    fn catalog_projection_never_guesses_or_changes_recorded_identity() {
        let release = catalog::default_release();
        let catalog = builds::drafts::Catalog::new(&release);
        let mut row = json!({
            "name": "Eagle Cry", "rarity": "Rare",
            "id": "Metadata/Items/Weapons/OneHandWeapons/Wands/FourWand4",
            "lines": ["+27 to maximum Mana"], "sockets": ["RuneFireGreater"]
        });
        let result = with_catalog_identity(&row, Slot::MainHand, &catalog);
        assert_eq!(result["name"], "Eagle Cry");
        assert_eq!(result["baseName"], "Siphoning Wand");
        assert_eq!(result["category"], "Wands");
        assert_eq!(result["lines"], row["lines"]);
        assert_eq!(result["sockets"], row["sockets"]);
        assert_eq!(with_catalog_identity(&row, Slot::Boots, &catalog), row);
        row["category"] = json!("Boots");
        assert_eq!(with_catalog_identity(&row, Slot::MainHand, &catalog), row);
        row["category"] = Value::Null;
        row["baseName"] = json!("Recorded base");
        assert_eq!(
            with_catalog_identity(&row, Slot::MainHand, &catalog)["baseName"],
            "Recorded base"
        );
        row["baseName"] = Value::Null;
        row["id"] = json!("Metadata/Items/Weapons/Unknown");
        assert_eq!(with_catalog_identity(&row, Slot::MainHand, &catalog), row);
        assert_eq!(slot_query(&row), Err(Error::MissingIdentity));
    }

    #[test]
    fn exact_craft_search_targets_the_slot_and_either_stat_not_the_recorded_roll() {
        let row = json!({"rarity":"Rare","name":"Real record","baseName":"Ancestral Tiara","category":"Helmets",
            "craft_exact":true, "lines":["+(170-185) to maximum [Life] · exact roll 182",
                "+(28-30)% to [Cold] Resistance · exact roll 29",
                "Requires Level 75", "Adds 4 to 7 Fire Damage (rune)"]});
        let q = slot_query(&row).unwrap();
        assert_eq!(q.kind, Kind::Affixes);
        assert_eq!(q.omitted_affixes, 2);
        for stat in ["+50 to maximum Life", "+31% to Cold Resistance"] {
            assert!(highlights(
                &q,
                &format!("Item Class: Helmets\nRarity: Magic\n{stat}")
            ));
            assert!(!highlights(
                &q,
                &format!("Item Class: Gloves\nRarity: Rare\n{stat}")
            ));
        }
        assert!(!highlights(
            &q,
            "Item Class: Helmets\nRarity: Rare\n+31% to Fire Resistance"
        ));
        assert!(!highlights(
            &q,
            "Item Class: Helmets\nRarity: Unique\n+100 to maximum Life"
        ));
    }

    #[test]
    fn in_memory_saved_craft_yields_a_slot_search_without_rewriting_the_build() {
        use builds::{
            Store,
            drafts::{Catalog, Workspace},
        };
        use crafting::workbench::{self, Item, Pool, Rarity, RecordedAffix};
        let release = catalog::default_release();
        let db = Store::memory().unwrap();
        let b = db
            .create("Helmet shopping fixture", "Witch", "", false)
            .unwrap();
        let base = "Metadata/Items/Armours/Helmets/FourHelmetInt8Endgame";
        let pool = Pool::load(&release, base).unwrap();
        let item = Item::ordinary(
            base,
            84,
            Rarity::Rare,
            vec![RecordedAffix {
                id: "mod:IncreasedLife1".into(),
                rolls: vec![18],
            }],
        );
        let document = workbench::portable::encode(&item, &pool).unwrap();
        let mut workspace = Workspace::default();
        workspace
            .equip_craft(Slot::Helmet, &document, &Catalog::new(&release))
            .unwrap();
        db.save_workspace(b.id, 0, &workspace, &release).unwrap();
        let before = db.export_backup(b.id).unwrap();
        let saved = db.load_workspace(b.id, &release).unwrap().unwrap().1;
        let item = saved
            .items(&release)
            .into_iter()
            .find(|row| row["slot"] == "head")
            .unwrap();
        let query = slot_query(&item).unwrap();
        assert_eq!(
            query.text,
            r#""^item class: Helmets$" "^rarity: (magic|rare)$" "^\+\d+ to maximum Life$""#
        );
        assert!(highlights(
            &query,
            "Item Class: Helmets\nRarity: Rare\n+121 to maximum Life"
        ));
        assert!(!highlights(
            &query,
            "Item Class: Body Armours\nRarity: Rare\n+121 to maximum Life"
        ));
        assert_eq!(db.export_backup(b.id).unwrap(), before);
    }

    #[test]
    fn exact_unique_name_and_base_union_are_distinct_and_escaped() {
        let boots = json!({"rarity":"Unique","name":"Bones of Ullr","baseName":"Lattice Sandals","category":"Boots"});
        let ring = json!({"rarity":"Rare","name":"Vile Grasp","baseName":"Amethyst Ring","category":"Rings"});
        let q = slot_query(&boots).unwrap();
        assert!(highlights(
            &q,
            "Item Class: Boots\nRarity: Unique\nBones of Ullr\nLattice Sandals"
        ));
        assert!(!highlights(
            &q,
            "Item Class: Boots\nRarity: Normal\nLattice Sandals"
        ));
        let q = loadout_query(&json!({"boots":boots,"ring1":ring,"ring2":ring})).unwrap();
        assert_eq!(q.text.matches("Amethyst Ring").count(), 1);
        assert!(highlights(
            &q,
            "Item Class: Rings\nRarity: Magic\nStalwart Amethyst Ring of the Owl"
        ));
        assert!(highlights(
            &q,
            "Item Class: Boots\nRarity: Unique\nBones of Ullr"
        ));
        assert!(!highlights(&q, "Rarity: Rare\nVile Grasp\nGold Ring"));
        let escaped =
            slot_query(&json!({"rarity":"Unique","name":"Example (1)+.*","category":"Rings"}))
                .unwrap();
        assert!(highlights(
            &escaped,
            "Item Class: Rings\nRarity: Unique\nExample (1)+.*"
        ));
        assert!(!highlights(&escaped, "Item Class: Rings\nExample 111stuff"));
    }

    #[test]
    fn broad_loadout_scan_uses_any_wanted_affix_but_only_ordinary_target_classes() {
        let items = json!({
            "head":{"category":"Helmets","rarity":"Rare","lines":["+30 to maximum Life"]},
            "boots":{"category":"Boots","rarity":"Rare","lines":["20% increased Movement Speed"]},
            "main":{"category":"Wands","rarity":"Base target","lines":[]},
            "ring1":{"category":"Rings","rarity":"Unique","name":"Example","lines":["+30 to Spirit"]},
        });
        let result = loadout_stat_queries(&items).unwrap();
        assert_eq!(result.len(), 1);
        let q = &result[0];
        assert!(highlights(
            q,
            "Item Class: Boots\nRarity: Magic\n25% increased Movement Speed"
        ));
        assert!(highlights(
            q,
            "Item Class: Helmets\nRarity: Rare\n+15 to maximum Life"
        ));
        assert!(highlights(
            q,
            "Item Class: Boots\nRarity: Rare\n+15 to maximum Life"
        ));
        assert!(!highlights(
            q,
            "Item Class: Wands\nRarity: Magic\n+15 to maximum Life"
        ));
        assert!(!highlights(
            q,
            "Item Class: Rings\nRarity: Rare\n+30 to Spirit"
        ));
        assert_eq!(
            loadout_stat_queries(&json!({"head":{"baseName":"Tiara","category":"Helmets"}})),
            Err(Error::NoAffixes)
        );
    }

    #[test]
    fn single_loadout_search_combines_similar_stats_unique_and_base() {
        let items = json!({
            "head": {"category": "Helmets", "rarity": "Rare", "baseName": "Ancestral Tiara",
                     "lines": ["+(170-185) to maximum Life\n100% increased Energy Shield"]},
            "boots": {"rarity": "Unique", "name": "Bones of Ullr", "category": "Boots"},
            "amulet": {"baseName": "Crimson Amulet"},
        });
        let q = loadout_query(&items).unwrap();
        assert_eq!(q.text.matches('"').count(), 2);
        assert!(!q.text.contains('\n'));
        for tooltip in [
            "Other Tiara\n+181 to maximum Life",
            "Different Helmet\n33% increased Energy Shield",
            "Bones of Ullr",
            "Crimson Amulet",
        ] {
            assert!(highlights(&q, tooltip), "{tooltip}: {}", q.text);
        }
        assert!(!highlights(
            &q,
            "Replica Bones of Ullr\n30% increased Armour"
        ));
        assert!(!highlights(&q, "Some unrelated item\n+22 to Spirit"));
        assert_eq!(q.omitted_affixes, 0);
    }

    #[test]
    fn ordinary_loadout_search_keeps_guards_like_the_guide() {
        let q = loadout_query(&json!({
            "head": {"category":"Helmets", "lines":["33% increased Energy Shield"]},
            "amulet": {"category":"Amulets", "lines":["+33 to Spirit"]},
        }))
        .unwrap();
        assert!(highlights(
            &q,
            "Item Class: Helmets\nRarity: Rare\n40% increased Energy Shield"
        ));
        assert!(highlights(
            &q,
            "Item Class: Amulets\nRarity: Magic\n+28 to Spirit"
        ));
        assert!(!highlights(
            &q,
            "Item Class: Sceptres\nRarity: Rare\n+28 to Spirit"
        ));
        assert!(!highlights(
            &q,
            "Item Class: Amulets\nRarity: Unique\n+28 to Spirit"
        ));
    }

    #[test]
    fn loadout_depth_deepens_every_slot_before_dropping() {
        let fragment = |c: char| format!("to {}$", c.to_string().repeat(55));
        let line = |c: char, n: u8| format!("+{n} to {}", c.to_string().repeat(55));
        let items = json!({
            "head": {"rarity": "Rare", "lines": [line('a', 1), line('b', 2), line('c', 3), line('d', 4)]},
            "body": {"rarity": "Rare", "lines": [line('e', 5)]},
        });
        let q = loadout_query(&items).unwrap();
        // Coverage picks one fragment per slot; the depth pass then gives
        // head its second and third stats (b, c) before dropping the fourth
        // (d) when the 250-character box is exhausted — and reports the
        // dropped line honestly instead of pretending everything fit.
        assert!(q.text.contains(fragment('a').as_str()));
        assert!(q.text.contains(fragment('b').as_str()));
        assert!(q.text.contains(fragment('c').as_str()));
        assert!(q.text.contains(fragment('e').as_str()));
        assert!(!q.text.contains(fragment('d').as_str()));
        assert!(len(&q.text) <= QUERY_LIMIT);
        assert_eq!(q.omitted_affixes, 1);
        assert_eq!(q.kind, Kind::Affixes);
    }

    #[test]
    fn bounds_include_quotes_and_never_cut_an_alternative() {
        let value = |n| json!({"baseName": format!("Base {n} {}", "Extended".repeat(12)), "category":"Helmets"});
        let rows = json!({"head": value(1), "body":value(2), "gloves":value(3), "boots":value(4), "ring1":value(5)});
        assert_eq!(loadout_query(&rows), Err(Error::TooLong));
        let huge = json!({"head":{"baseName":"X".repeat(249)}});
        assert_eq!(loadout_query(&huge), Err(Error::TooLong));
        let exactly = json!({"head":{"baseName":"X".repeat(248)}});
        assert_eq!(len(&loadout_query(&exactly).unwrap().text), QUERY_LIMIT);
    }

    #[test]
    fn missing_or_unquotable_records_never_emit_a_miscellaneous_query() {
        assert_eq!(slot_query(&Value::Null), Err(Error::NoItem));
        assert_eq!(loadout_query(&json!({})), Err(Error::NoLoadout));
        assert_eq!(
            slot_query(&json!({"rarity":"Rare","name":"Rare generated name"})),
            Err(Error::MissingIdentity)
        );
        assert_eq!(
            slot_query(&json!({"rarity":"Unique","name":"Bad\"|.*"})),
            Err(Error::UnsearchableText)
        );
        assert_eq!(
            loadout_query(&json!({"head":{"rarity":"Unique","name":"Bad\nname"}})),
            Err(Error::UnsearchableSlot(Slot::Helmet))
        );
        assert_eq!(
            affix_pattern("(-20--5)% to all Elemental Resistances", false).as_deref(),
            Some(r"^-\d+% to all Elemental Resistances$")
        );
        assert_eq!(
            affix_pattern("Adds 3.2 to 7.5 Fire Damage", false).as_deref(),
            Some(r"^Adds \d+(\.\d+)? to \d+(\.\d+)? Fire Damage$")
        );
    }
}
