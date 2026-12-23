//! LF-G1 increment 2: the catalog bridge for the filter generator.
//!
//! Builds the generator's `CatalogView` from the pinned catalog release and
//! maps the captured item-class vocabulary onto the generator's coverage
//! categories. Fail-closed rules:
//! - Only catalog-confirmed categories are mapped. Every catalog category is
//!   either mapped here or explicitly listed in
//!   [`UNMAPPED_CATALOG_CATEGORIES`] with its evidence; the exhaustive-matrix
//!   test fails when the catalog gains an undocumented category, forcing
//!   re-review instead of silent hiding.
//! - Unmapped categories stay in the view's confirmed class set but are never
//!   assigned to a hideable category: the coverage report lists them and the
//!   generator's tail Show guard keeps them visible.
//! - Gem class names use the game vocabulary proven by the project-approved
//!   exports ("Skill Gems", "Support Gems"); the catalog's gem taxonomy
//!   (Active, Spirit, Support, Lineage support) is a different vocabulary.
//!   Game class names for Spirit and Lineage-support gems are unproven and
//!   are not emitted (see [`GEM_VOCABULARY_NOTE`]).
//!
//! Mapping evidence was checked against the pinned release
//! (`data/poe2-1.0.0.4-native-seed-v1/base-items.sqlite`, read-only) and the
//! project-approved `My build/Demon Magus - Semi-Strict.filter` /
//! `Campaign and Early Maps.filter` exports.

use std::collections::BTreeSet;
use std::path::Path;

use catalog::Module;
use filters::generator::{CatalogView, Category};

/// Catalog categories deliberately left unmapped: (catalog category,
/// evidence). They remain catalog-confirmed (visible through the tail guard,
/// never hide targets) until the owner/HAL adjudicates them. Keeping this
/// list exhaustive is what makes "unknown new patch entries are never hidden"
/// auditable instead of aspirational.
pub const UNMAPPED_CATALOG_CATEGORIES: &[(&str, &str)] = &[
    ("Archnemesis Mods", "legacy PoE1 mechanic name; 1 entry"),
    ("Coin", "Prospero's Coin; role unconfirmed; 1 entry"),
    (
        "Divination Cards",
        "1 entry (Brother's Gift); PoE2 role unconfirmed",
    ),
    ("Fishing Rods", "1 entry; slot/role unconfirmed"),
    (
        "GiftBox",
        "Wrapped Gift; event/gift family; role unconfirmed",
    ),
    ("Microtransactions", "emote cosmetics; not loot"),
    (
        "Pantheon Souls",
        "Captured Soul items; valuable; adjudicate before any policy",
    ),
    (
        "Pieces",
        "equipment pieces (Cloth Belt Piece); crafting role unconfirmed",
    ),
    (
        "PinnacleKey_OLD",
        "legacy duplicate naming of Pinnacle Keys; superseded",
    ),
    ("Relics", "Urn/Amphora/Vase Relic; league role unconfirmed"),
    ("Sanctified Relics", "as Relics; league role unconfirmed"),
    ("Sentinels", "Verisium Sentry; 1 entry; role unconfirmed"),
    (
        "Transcendent Arm",
        "Guarding/Combat/Caster Arm; endgame role unconfirmed",
    ),
    (
        "Transcendent Leg",
        "as Transcendent Arm; endgame role unconfirmed",
    ),
    (
        "Trial Coins",
        "Test of Strength/Will/Cunning Barya; challenge family; role unconfirmed",
    ),
];

/// The gem vocabulary gap, for the wizard preview and coverage display.
pub const GEM_VOCABULARY_NOTE: &str = "Gem class names use the game vocabulary proven by the approved exports (Skill Gems, Support Gems); the catalog gem taxonomy (Active, Spirit, Support, Lineage support) differs. Game class names for Spirit and Lineage-support gems are unproven and are not emitted.";

/// Why the bridge refused to build a view. Every message is actionable and
/// carries the underlying catalog error text.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum BridgeError {
    /// A catalog read failed.
    Catalog(String),
}

impl std::fmt::Display for BridgeError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Catalog(m) => write!(f, "Catalog bridge: {m}"),
        }
    }
}
impl std::error::Error for BridgeError {}

pub type Result<T> = std::result::Result<T, BridgeError>;

/// Map one captured catalog category onto a generator coverage category.
/// `None` means "confirmed but unmapped" — the fail-closed default.
pub fn map_catalog_category(catalog_category: &str) -> Option<Category> {
    Some(match catalog_category {
        // Currency: all families including crafting (brief). "Currency" holds
        // the crafting essence (Coalesced Essence); "Stackable Currency" is
        // the game class proven by the approved exports.
        "Stackable Currency" | "Currency" => Category::Currency,
        // Quest / always-shown (brief): 392 catalog-confirmed quest entries
        // ("Contract: A Matter of Honour", ...).
        "Quest Items" => Category::QuestAlwaysShow,
        // Gear: the 27 approved-export classes plus catalog-confirmed weapon
        // classes the owner build never used (evidence: Crude Claw, Dull
        // Hatchet, Splintered Flail bases).
        "Amulets" | "Belts" | "Body Armours" | "Boots" | "Bows" | "Bucklers" | "Claws"
        | "Crest Shields" | "Crossbows" | "Daggers" | "Foci" | "Flails" | "Gloves" | "Helmets"
        | "One Hand Axes" | "One Hand Maces" | "One Hand Swords" | "Quarterstaves" | "Quivers"
        | "Rings" | "Sceptres" | "Spears" | "Staves" | "Talismans" | "Targes" | "Tower Shields"
        | "Traps" | "Two Hand Axes" | "Two Hand Maces" | "Two Hand Swords" | "Wands" => {
            Category::Gear
        }
        // Flasks / charms (approved-export proven).
        "Charms" | "Life Flasks" | "Mana Flasks" => Category::FlasksCharms,
        // Socketables: Jewels (approved export) + the Delve resonators —
        // socketable by name and evidence (Primitive Chaotic Resonator).
        // Runes/Soul Cores are not catalog-confirmed classes in the pinned
        // release and are therefore not emitted (coverage reports the gap).
        "Delve Socketable Currency" | "Delve Stackable Socketable Currency" | "Jewels" => {
            Category::Socketables
        }
        // Waystones / tablets and endgame map-related items (brief): league
        // tablets (Abyss/Breach/Delirium), map fragments and invitations
        // (Kulemak's Invitation, Maven's Invitation), Atlas watchstones,
        // misc map items, pinnacle signets, vault/reliquary keys.
        "Atlas Upgrade Items"
        | "Map Fragments"
        | "Misc Map Items"
        | "Pinnacle Keys"
        | "Tablet"
        | "Vault Keys"
        | "Waystones" => Category::WaystonesTablets,
        // League / mechanic items (brief): Breach stones, the Heist
        // tool/gear/brooch/cloak family, Incursion, Ultimatum, Expedition
        // logbooks (both captured spellings), convention treasure, memories,
        // contracts/blueprints, plus the approved-export trio.
        "Blueprints"
        | "Breachstones"
        | "ConventionTreasure"
        | "Contracts"
        | "Expedition Logbook"
        | "Expedition Logbooks"
        | "Heist Brooches"
        | "Heist Cloaks"
        | "Heist Gear"
        | "Heist Tools"
        | "Incubators"
        | "Incursion Items"
        | "Inscribed Ultimatum"
        | "Memories"
        | "Omen"
        | "Wombgifts" => Category::LeagueMechanic,
        _ => return None,
    })
}

/// Build the generator's catalog view from a pinned catalog release.
pub fn build_catalog_view(release: &Path) -> Result<CatalogView> {
    let mut view = CatalogView::default();
    let categories = catalog::item_categories(release)
        .map_err(|e| BridgeError::Catalog(format!("base-item categories: {e}")))?;
    for cat in &categories {
        view.classes.insert(cat.clone());
        if let Some(generator_category) = map_catalog_category(cat) {
            view.category_classes
                .entry(generator_category)
                .or_default()
                .insert(cat.clone());
        }
        // Unmapped categories stay confirmed-but-unmapped: visible via the
        // tail guard, reported by the coverage matrix, never hide targets.
    }
    // Gems: module-confirmed populations with export-proven game class names.
    let mut gems = BTreeSet::new();
    if catalog::entry_count(release, Module::Skills)
        .map_err(|e| BridgeError::Catalog(format!("skill-gem module: {e}")))?
        > 0
    {
        gems.insert("Skill Gems".to_owned());
    }
    if catalog::entry_count(release, Module::Supports)
        .map_err(|e| BridgeError::Catalog(format!("support-gem module: {e}")))?
        > 0
    {
        gems.insert("Support Gems".to_owned());
    }
    if !gems.is_empty() {
        view.classes.extend(gems.iter().cloned());
        view.category_classes
            .entry(Category::Gems)
            .or_default()
            .extend(gems);
    }
    view.base_types = catalog::base_names(release)
        .map_err(|e| BridgeError::Catalog(format!("base names: {e}")))?;
    for module in Module::ALL {
        if release.join(module.file()).is_file() {
            view.domains.insert(module.label().to_owned());
        }
    }
    Ok(view)
}

/// Exact base candidates derived from the current planned equipment
/// projection. A unique-base candidate is not the unique's exact identity.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BuildTarget {
    pub slot: String,
    pub item: String,
    pub base: String,
    pub unique: bool,
}
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct BuildTargets {
    pub found: Vec<BuildTarget>,
    pub held: Vec<String>,
    pub identified: Vec<filters::generator::IdentifiedTarget>,
    pub held_affixes: Vec<String>,
}
impl BuildTargets {
    pub fn apply_to(&self, config: &mut filters::generator::GeneratorConfig) {
        config.protection.identified_targets = self.identified.clone();
        config.protection.planned_base_types = self
            .found
            .iter()
            .filter(|t| !t.unique)
            .map(|t| t.base.clone())
            .collect::<BTreeSet<_>>()
            .into_iter()
            .collect();
        config.protection.planned_unique_base_types = self
            .found
            .iter()
            .filter(|t| t.unique)
            .map(|t| t.base.clone())
            .collect::<BTreeSet<_>>()
            .into_iter()
            .collect();
    }
}

/// Explicit planned source selection. A missing set is not an empty set.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum PlannedScope {
    I,
    II,
    Both,
}
impl PlannedScope {
    pub const ALL: [Self; 3] = [Self::I, Self::II, Self::Both];
    pub const fn label(self) -> &'static str {
        match self {
            Self::I => "I",
            Self::II => "II",
            Self::Both => "Both",
        }
    }
}
/// Derive filter target input from the exact set maps also used by equipment and MCP.
/// Shared base identities are deduplicated, while divergent weapon sets retain provenance.
pub fn planned_scope_model(
    sets: &[serde_json::Value],
    scope: PlannedScope,
) -> Result<serde_json::Value> {
    planned_scope_model_with_proof(sets, scope, false, false)
}
pub fn planned_scope_model_with_proof(
    sets: &[serde_json::Value],
    scope: PlannedScope,
    reviewed_snapshot: bool,
    checked_crafts: bool,
) -> Result<serde_json::Value> {
    use serde_json::{Value, json};
    let mut items: Vec<Value> = Vec::new();
    let selected: &[usize] = match scope {
        PlannedScope::I => &[0],
        PlannedScope::II => &[1],
        PlannedScope::Both => &[0, 1],
    };
    for &set in selected {
        let label = if set == 0 { "I" } else { "II" };
        let rows = sets.get(set).and_then(Value::as_object).ok_or_else(|| {
            BridgeError::Catalog(format!("Planned weapon set {label} is not available"))
        })?;
        for (slot, row) in rows {
            if !row.is_object() {
                return Err(BridgeError::Catalog(format!(
                    "Invalid planned row {slot} in {label}"
                )));
            }
            // Matching is identity and rarity only: rolls do not imply an unidentified item has the affix.
            let mut original = row.clone();
            original["slot"] = json!(slot);
            let builtin = if reviewed_snapshot && row["craft_exact"] != true {
                builds::rolls::reviewed_item_modifiers(&original, slot)
            } else {
                Vec::new()
            };
            let craft_exact = checked_crafts && row["craft_exact"] == true;
            let craft_stats = if craft_exact {
                row["craft_stats"].clone()
            } else {
                Value::Null
            };
            let projected = json!({"slot":slot,"id":row["id"],"rarity":row["rarity"],"ilvl":row["ilvl"],"weapon_set":label,"reviewed_mod_ids":builtin,"craft_exact":craft_exact,"craft_stats":craft_stats});
            if row["id"].is_string()
                && row["rarity"].is_string()
                && let Some(existing) = items.iter_mut().find(|r| {
                    r["slot"] == projected["slot"]
                        && r["id"] == projected["id"]
                        && r["rarity"] == projected["rarity"]
                        && r["ilvl"] == projected["ilvl"]
                        && r["reviewed_mod_ids"] == projected["reviewed_mod_ids"]
                        && r["craft_exact"] == projected["craft_exact"]
                        && r["craft_stats"] == projected["craft_stats"]
                })
            {
                existing["weapon_set"] = json!("I + II");
            } else {
                items.push(projected);
            }
        }
    }
    Ok(json!({"items":items,"planned_scope":scope.label()}))
}

/// Resolve only catalog-eligible, source-verified ordinary named modifiers.
/// A candidate's matching names must be distinct and non-ambiguous in the base pool.
fn identified_affix_names(
    release: &Path,
    row: &serde_json::Value,
    base_id: &str,
) -> Result<(Vec<String>, Vec<String>)> {
    use std::collections::BTreeMap;
    let mut wanted: BTreeMap<String, Vec<(String, i64)>> = BTreeMap::new();
    let craft = row["craft_exact"] == true;
    if craft {
        let Some(stats) = row["craft_stats"].as_array() else {
            return Ok((vec![], vec!["No checked craft stat rows".into()]));
        };
        for stat in stats {
            let Some((key, value, id)) = stat[0]
                .as_str()
                .zip(stat[1].as_i64())
                .zip(stat[2].as_str())
                .map(|((k, v), id)| (k, v, id))
            else {
                return Ok((vec![], vec!["Invalid checked craft stat row".into()]));
            };
            wanted
                .entry(id.into())
                .or_default()
                .push((key.into(), value));
        }
    } else if let Some(ids) = row["reviewed_mod_ids"].as_array() {
        for id in ids.iter().filter_map(serde_json::Value::as_str) {
            wanted.entry(id.into()).or_default();
        }
    }
    if wanted.is_empty() {
        return Ok((vec![], vec![]));
    }
    let Some(ilvl) = row["ilvl"].as_u64().and_then(|n| u16::try_from(n).ok()) else {
        return Ok((vec![], vec!["Item level missing".into()]));
    };
    let pool = catalog::pool_filter_affixes(release, base_id)
        .map_err(|e| BridgeError::Catalog(e.to_string()))?;
    let mut rows = Vec::new();
    for (entry, level) in pool {
        let d: serde_json::Value =
            serde_json::from_str(&entry.detail).map_err(|e| BridgeError::Catalog(e.to_string()))?;
        let Some(name) = d["affix"].as_str().filter(|n| !n.is_empty()) else {
            continue;
        };
        rows.push((entry.id, level, name.to_owned(), d));
    }
    let mut names = Vec::new();
    let mut held = Vec::new();
    for (id, stats) in wanted {
        let matching = rows
            .iter()
            .filter(|r| r.0 == id && r.1 <= ilvl && r.3["domain"] == "item")
            .collect::<Vec<_>>();
        let [r] = matching.as_slice() else {
            held.push(format!("{id}: no unique ordinary eligible mod"));
            continue;
        };
        let name = &r.2;
        // Filter names may match substrings; no ambiguous names across the eligible base pool.
        if rows
            .iter()
            .any(|other| other.0 != id && other.2.to_lowercase().contains(&name.to_lowercase()))
        {
            held.push(format!("{id}: ambiguous affix wording {name}"));
            continue;
        }
        if craft {
            let Some(source) = r.3["stats"].as_array() else {
                held.push(format!("{id}: missing exact stats"));
                continue;
            };
            if source.len() != stats.len()
                || !source.iter().zip(&stats).all(|(s, (key, value))| {
                    s["id"] == *key
                        && s["min"]
                            .as_i64()
                            .zip(s["max"].as_i64())
                            .is_some_and(|(lo, hi)| (lo..=hi).contains(value))
                })
            {
                held.push(format!(
                    "{id}: checked stats do not match exact modifier rows"
                ));
                continue;
            }
        }
        names.push(name.clone());
    }
    names.sort();
    names.dedup();
    held.sort();
    if names.len() > 6 {
        return Ok((
            vec![],
            vec!["More than six ordinary affix candidates; not modeled".into()],
        ));
    }
    Ok((names, held))
}

pub fn planned_build_targets(
    release: &Path,
    model: &serde_json::Value,
    view: &CatalogView,
) -> Result<BuildTargets> {
    let mut result = BuildTargets::default();
    let Some(items) = model["items"].as_array() else {
        return Err(BridgeError::Catalog(
            "No active planned equipment is available.".into(),
        ));
    };
    for row in items {
        let slot = row["slot"].as_str().unwrap_or("unknown slot");
        if !matches!(
            slot,
            "main"
                | "off"
                | "head"
                | "body"
                | "amulet"
                | "ring1"
                | "ring2"
                | "gloves"
                | "boots"
                | "belt"
                | "life"
                | "mana"
                | "charm1"
                | "charm2"
                | "charm3"
        ) {
            result
                .held
                .push(format!("{slot}: unsupported equipment slot"));
            continue;
        }
        let Some(id) = row["id"].as_str() else {
            result
                .held
                .push(format!("{slot}: no exact catalog item identity"));
            continue;
        };
        let rarity = row["rarity"].as_str();
        let unique = rarity == Some("Unique");
        if !unique
            && !matches!(
                rarity,
                Some("Normal" | "Magic" | "Rare" | "Base target" | "Base")
            )
        {
            result
                .held
                .push(format!("{slot}: unverified equipment rarity"));
            continue;
        }
        let module = if unique {
            Module::Uniques
        } else {
            Module::Bases
        };
        let entry = catalog::exact(release, module, id)
            .map_err(|e| BridgeError::Catalog(format!("{slot}: {e}")))?;
        let Some(entry) = entry else {
            result.held.push(format!("{slot}: exact item {id} missing"));
            continue;
        };
        let base = if unique {
            let detail: serde_json::Value = serde_json::from_str(&entry.detail)
                .map_err(|e| BridgeError::Catalog(format!("{id}: {e}")))?;
            detail["currentTemplate"]["base"]
                .as_str()
                .map(str::to_owned)
        } else {
            Some(entry.name.clone())
        };
        let Some(base) = base.filter(|base| view.base_types.contains(base)) else {
            result.held.push(format!(
                "{slot}: {} has no confirmed current filter BaseType",
                entry.name
            ));
            continue;
        };
        let slot = row["weapon_set"]
            .as_str()
            .filter(|s| matches!(*s, "I" | "II" | "I + II"))
            .map_or_else(|| slot.to_owned(), |set| format!("{slot} · set {set}"));
        if !unique && matches!(rarity, Some("Rare" | "Magic")) {
            let (names, held) = identified_affix_names(release, row, id)?;
            result
                .held_affixes
                .extend(held.into_iter().map(|message| format!("{slot}: {message}")));
            if names.is_empty() {
                result.held_affixes.push(format!(
                    "{slot}: no verified ordinary affix-name target; base candidate only"
                ));
            }
            if !names.is_empty() {
                result
                    .identified
                    .push(filters::generator::IdentifiedTarget {
                        base: base.clone(),
                        names,
                    });
            }
        }
        result.found.push(BuildTarget {
            slot,
            item: entry.name,
            base,
            unique,
        });
    }
    result
        .found
        .sort_by(|a, b| (&a.slot, &a.item).cmp(&(&b.slot, &b.item)));
    result.held.sort();
    result.identified.sort();
    result.identified.dedup();
    result.held_affixes.sort();
    Ok(result)
}

/// Deterministic validated draft and coverage text shared by GTK and MCP.
pub fn generate_preview(
    release: &Path,
    mut config: filters::generator::GeneratorConfig,
    build: Option<&serde_json::Value>,
    max_bytes: usize,
) -> std::result::Result<(String, String), String> {
    let view = build_catalog_view(release).map_err(|e| e.to_string())?;
    use filters::generator;
    let mut notes = Vec::new();
    if let Some(model) = build {
        let targets = planned_build_targets(release, model, &view).map_err(|e| e.to_string())?;
        targets.apply_to(&mut config);
        for target in &targets.identified {
            notes.push(format!(
                "Identified candidate: {} matches {} verified affix names; rolls not checked",
                target.base,
                target.names.len()
            ));
        }
        notes.extend(
            targets
                .held_affixes
                .iter()
                .map(|s| format!("Held modifier: {s}")),
        );
        for t in targets.found {
            notes.push(format!(
                "{} · {} → {}{}",
                t.slot,
                t.item,
                t.base,
                if t.unique {
                    " (unique-base candidate)"
                } else {
                    ""
                }
            ));
        }
        notes.extend(
            targets
                .held
                .into_iter()
                .map(|message| format!("Held: {message}")),
        );
    }
    let text = generator::emit(&config, &view).map_err(|e| e.to_string())?;
    if text.len() > max_bytes {
        return Err("Generated draft exceeds editor size limit.".into());
    }
    let report = generator::coverage(&config, &view);
    let doc = filters::Document::parse(&text);
    let diagnostics = doc.lint(|name| view.base_types.contains(name));
    if diagnostics
        .iter()
        .any(|d| d.severity == filters::Severity::Error)
    {
        return Err("Generated filter has a local lint error.".into());
    }
    let mut summary = vec![format!(
        "{} rules · {} local warnings · game reload still required.",
        doc.blocks().len(),
        diagnostics.len()
    )];
    summary.extend(
        report
            .categories
            .iter()
            .map(|x| format!("{}: {}", x.category.label(), x.emission)),
    );
    if let Some(scope) = build.and_then(|m| m["planned_scope"].as_str()) {
        summary.push(format!("Planned equipment scope: {scope}"));
    }
    if !notes.is_empty() {
        summary.push("Planned equipment targets:".into());
        summary.extend(notes);
    }
    if !report.unmapped_catalog_classes.is_empty() {
        summary.push(format!(
            "Unmapped classes kept visible: {}",
            report.unmapped_catalog_classes.join(", ")
        ));
    }
    if !report.unmapped_domains.is_empty() {
        summary.push(format!(
            "Unmapped domains: {}",
            report.unmapped_domains.join(", ")
        ));
    }
    summary.extend(report.notes);
    summary.push(GEM_VOCABULARY_NOTE.into());
    Ok((text, summary.join("\n")))
}

#[cfg(test)]
mod tests {
    use super::*;
    use filters::generator::{GeneratorConfig, Strictness, coverage, emit};
    use filters::{Action, Document, Severity};

    #[test]
    fn reviewed_builtin_and_checked_craft_generate_only_eligible_identified_affix_names() {
        let release = catalog::default_release();
        let view = build_catalog_view(&release).unwrap();
        let sets = builds::reference_equipment::planned_sets(&calc::planned());
        let model = planned_scope_model_with_proof(&sets, PlannedScope::Both, true, true).unwrap();
        let targets = planned_build_targets(&release, &model, &view).unwrap();
        assert!(
            targets
                .identified
                .iter()
                .any(|r| r.base == "Bone Wand" && r.names.contains(&"Runic".into()))
        );
        assert!(
            targets
                .identified
                .iter()
                .all(|r| !r.names.iter().any(|n| n == "Amanamu's"))
        );
        assert!(!targets.held_affixes.is_empty());
        let mut no_proof = GeneratorConfig::new("Unverified reference");
        planned_build_targets(
            &release,
            &planned_scope_model(&sets, PlannedScope::Both).unwrap(),
            &view,
        )
        .unwrap()
        .apply_to(&mut no_proof);
        assert!(no_proof.protection.identified_targets.is_empty());
        let craft = serde_json::json!({"items":[{"slot":"off","id":"Metadata/Items/Weapons/OneHandWeapons/Sceptres/FourSceptre8","rarity":"Rare","ilvl":84,"craft_exact":true,"craft_stats":[["local_spirit_+%",38,"mod:LocalIncreasedSpiritAndMana7"],["base_maximum_mana",45,"mod:LocalIncreasedSpiritAndMana7"]]}]});
        let result = planned_build_targets(&release, &craft, &view).unwrap();
        let external = [
            builds::reference_equipment::planned(&craft),
            serde_json::json!({}),
        ];
        let stripped =
            planned_scope_model_with_proof(&external, PlannedScope::I, false, false).unwrap();
        assert!(
            planned_build_targets(&release, &stripped, &view)
                .unwrap()
                .identified
                .is_empty()
        );
        let checked =
            planned_scope_model_with_proof(&external, PlannedScope::I, false, true).unwrap();
        assert_eq!(
            planned_build_targets(&release, &checked, &view)
                .unwrap()
                .identified,
            result.identified
        );

        assert_eq!(
            result.identified,
            vec![filters::generator::IdentifiedTarget {
                base: "Clasped Sceptre".into(),
                names: vec!["Chancellor's".into()]
            }]
        );
        let mut invalid = craft.clone();
        invalid["items"][0]["craft_stats"][1][1] = serde_json::json!(99);
        assert!(
            planned_build_targets(&release, &invalid, &view)
                .unwrap()
                .identified
                .is_empty()
        );
        let mut cfg = GeneratorConfig::new("Identified QA");
        targets.apply_to(&mut cfg);
        let text = emit(&cfg, &view).unwrap();
        let first = text
            .find("Identified planned affix-name candidate: Bone Wand")
            .unwrap();
        let base = text
            .find("Planned craft/base candidate: Bone Wand")
            .unwrap();
        assert!(first < base);
        assert!(text.contains("HasExplicitMod >="));
        assert!(text.contains("Identified True"));
    }

    #[test]
    fn builtin_exact_fifteen_planned_slots_and_both_scope_without_invented_items() {
        let release = catalog::default_release();
        let view = build_catalog_view(&release).unwrap();
        let builtin = calc::planned();
        let sets = builds::reference_equipment::planned_sets(&builtin);
        let one = planned_scope_model(&sets, PlannedScope::I).unwrap();
        let both = planned_scope_model(&sets, PlannedScope::Both).unwrap();
        let two = planned_scope_model(&sets, PlannedScope::II).unwrap();
        assert_eq!(one["items"].as_array().unwrap().len(), 15);
        assert_eq!(both["items"].as_array().unwrap().len(), 15);
        assert_eq!(two["items"].as_array().unwrap().len(), 13);
        let targets = planned_build_targets(&release, &both, &view).unwrap();
        assert_eq!(targets.found.len() + targets.held.len(), 15);
        assert!(targets.held.is_empty(), "{:?}", targets.held);
        assert!(targets.found.iter().any(|t| t.base == "Bone Wand"));
        assert!(
            targets
                .found
                .iter()
                .any(|t| t.item == "Bones of Ullr" && t.unique)
        );
        assert!(
            targets
                .found
                .iter()
                .any(|t| t.item == "Lavianga's Spirits" && t.unique)
        );
        let mut config = GeneratorConfig::new("Built-in exact planned targets");
        targets.apply_to(&mut config);
        assert!(
            config
                .protection
                .planned_base_types
                .contains(&"Amethyst Ring".into())
        );
        assert!(
            config
                .protection
                .planned_unique_base_types
                .contains(&"Lattice Sandals".into())
        );
        let filter = emit(&config, &view).unwrap();
        assert!(filter.contains("Planned craft/base candidate: Bone Wand"));
        let missing = [sets[0].clone(), serde_json::Value::Null];
        assert!(planned_scope_model(&missing, PlannedScope::Both).is_err());
        assert!(planned_scope_model(&missing, PlannedScope::II).is_err());
    }

    #[test]
    fn planned_targets_resolve_exact_base_and_unique_catalog_identity() {
        let release = catalog::default_release();
        let view = build_catalog_view(&release).unwrap();
        let model = serde_json::json!({"items":[
            {"id":"Metadata/Items/Weapons/OneHandWeapons/Wands/FourWand2","name":"Crafted name","slot":"main","rarity":"Rare"},
            {"id":"unique:110","slot":"boots","name":"Bones of Ullr","rarity":"Unique"},
            {"id":"not-a-real-item","slot":"head","name":"Bone Wand","rarity":"Rare"}
        ]});
        let targets = planned_build_targets(&release, &model, &view).unwrap();
        assert_eq!(targets.found.len(), 2);
        assert_eq!(targets.held.len(), 1);
        let mut config = GeneratorConfig::new("Reviewed targets");
        targets.apply_to(&mut config);
        assert_eq!(config.protection.planned_base_types, ["Bone Wand"]);
        assert_eq!(
            config.protection.planned_unique_base_types,
            ["Lattice Sandals"]
        );
        let text = emit(&config, &view).unwrap();
        assert!(text.contains("Planned craft/base candidate: Bone Wand"));
        assert!(
            text.contains("Planned unique-base candidate (identity unconfirmed): Lattice Sandals")
        );
        assert!(!text.contains("Crafted name"));
    }
    #[test]
    fn mapping_matrix_is_exhaustive_and_honest() {
        let categories = catalog::item_categories(&catalog::default_release()).expect("categories");
        let listed: BTreeSet<&str> = UNMAPPED_CATALOG_CATEGORIES
            .iter()
            .map(|(n, _)| *n)
            .collect();
        for cat in &categories {
            if map_catalog_category(cat).is_none() {
                assert!(
                    listed.contains(cat.as_str()),
                    "undocumented unmapped category {cat:?} — add it with evidence and re-review"
                );
            }
        }
        // No stale rows: every documented entry must still exist in the catalog.
        for name in &listed {
            assert!(
                categories.contains(*name),
                "stale unmapped entry {name:?} — the catalog changed; re-review"
            );
        }
    }

    #[test]
    fn from_scratch_generation_over_the_real_pinned_catalog() {
        let view = build_catalog_view(&catalog::default_release()).expect("pinned catalog");
        // Confirmed classes flow into the view with the right vocabulary.
        assert!(view.classes.contains("Stackable Currency"));
        assert!(view.classes.contains("Quest Items"));
        assert!(
            view.classes.contains("Omen"),
            "singular, per export+catalog"
        );
        assert!(!view.classes.contains("Omens"));
        assert!(view.base_types.contains("Clasped Sceptre"));
        // All nine module domains present in the pinned release.
        assert_eq!(view.domains.len(), 9, "{:?}", view.domains);
        // Gem classes are module-confirmed with export-proven names.
        assert!(view.category_classes[&Category::Gems].contains("Skill Gems"));
        assert!(view.category_classes[&Category::Gems].contains("Support Gems"));

        let mut config = GeneratorConfig::new("Real From-Scratch");
        config.strictness = Strictness::UberEndgame;
        let out = emit(&config, &view).expect("emit");
        // Byte-stable on real data too.
        assert_eq!(out, emit(&config, &view).expect("emit"));
        // Lint-clean: every emitted directive is modeled and well-formed.
        let doc = Document::parse(&out);
        let diagnostics = doc.lint(|_| true);
        let errors: Vec<_> = diagnostics
            .iter()
            .filter(|d| d.severity == Severity::Error)
            .collect();
        assert!(errors.is_empty(), "{errors:?}");
        // Every mapped class appears in the document.
        for (cat, classes) in &view.category_classes {
            for c in classes {
                assert!(
                    out.contains(&format!("\"{c}\"")),
                    "missing class {c:?} for {cat:?}"
                );
            }
        }
        // Quest protection is present, ordered, and never a hide target.
        assert!(out.contains("AlwaysShow True"));
        assert!(out.contains("Class == \"Quest Items\""));
        // The coverage matrix on real data: exactly the documented unmapped
        // set, all domains mapped, and no unmapped class hidden anywhere.
        let report = coverage(&config, &view);
        assert!(
            report.unmapped_domains.is_empty(),
            "{:?}",
            report.unmapped_domains
        );
        let mut expected: Vec<String> = UNMAPPED_CATALOG_CATEGORIES
            .iter()
            .map(|(n, _)| n.to_string())
            .collect();
        expected.sort();
        assert_eq!(report.unmapped_catalog_classes, expected);
        for b in doc.blocks() {
            if b.action == Action::Hide {
                for d in &b.directives {
                    if d.name == "Class" {
                        for t in &d.args {
                            assert!(
                                !report.unmapped_catalog_classes.contains(&t.text),
                                "unmapped {:?} must never be a hide target",
                                t.text
                            );
                        }
                    }
                }
            }
        }
    }
}
