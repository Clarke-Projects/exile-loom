//! Fixture-driven acceptance tests for the PoB 2 v0.26.0 export importer.
//!
//! The fixtures under `fixtures/` are SYNTHETIC (see `fixtures/README.md`):
//! they are built from the tagged serializer field names the parser accepts,
//! never presented as captured real builds. They live on disk so the accepted
//! format is reviewable and SHA-256-pinnable, unlike inline test strings.

use base64::{
    Engine as _,
    engine::general_purpose::{URL_SAFE, URL_SAFE_NO_PAD},
};
use flate2::{Compression, write::ZlibEncoder};
use imports::{Resolver, parse_pob};
use std::io::Write;

const FULL: &[u8] = include_bytes!("fixtures/pob-export-synthetic-full-v0.26.0.xml");
const LEGACY: &[u8] = include_bytes!("fixtures/pob-export-synthetic-legacy-spec-v0.26.0.xml");

/// Exact catalog answers only — mirrors the pinned-catalog contract: never
/// guess, never first-match. 18348 deliberately answers a different id so the
/// mismatch must stay unresolved instead of borrowing the candidate.
struct FixtureCatalog;
impl Resolver for FixtureCatalog {
    fn passive_ids(&self, id: &str) -> Vec<u32> {
        match id {
            "49363" => vec![49363],
            "18348" => vec![123],
            _ => vec![],
        }
    }
    fn gem_ids(&self, id: &str, support: bool) -> Vec<String> {
        match (id.rsplit('/').next().unwrap_or(id), support) {
            ("SkillGemBrambles", false) => vec!["brambles-catalog".into()],
            ("SupportGemFewel", true) => vec!["fewel-a".into(), "fewel-b".into()],
            ("SupportGemZenithTwo", true) => vec!["zenith-a".into()],
            _ => vec![],
        }
    }
}

fn compress(xml: &[u8]) -> Vec<u8> {
    let mut enc = ZlibEncoder::new(Vec::new(), Compression::default());
    enc.write_all(xml).unwrap();
    enc.finish().unwrap()
}

fn warnings_text(out: &serde_json::Value) -> String {
    out["warnings"]
        .as_array()
        .unwrap()
        .iter()
        .map(|w| w.as_str().unwrap().to_owned())
        .collect::<Vec<_>>()
        .join("\n")
}

#[test]
fn full_synthetic_export_parses_to_the_exact_reference() {
    let out = parse_pob(FULL, &FixtureCatalog).unwrap().to_json();
    assert_eq!(out["schema"], 1);
    assert_eq!(out["format"], "pob2");
    assert_eq!(out["title"], "Synthetic Fixture Build");
    assert_eq!(out["class"], "Druid");
    assert_eq!(out["ascendancy"], "Oracle");
    assert_eq!(out["level"], 92);
    assert_eq!(out["target_version"], "1_0");
    assert_eq!(
        out["notes"],
        "Synthetic fixture - literal <not-a-tag> stays text"
    );
    // PlayerStat values and the Import link are inert: never imported, never leaked.
    let text = out.to_string();
    assert!(!text.contains("1234567"));
    assert!(!text.contains("invalid.example"));
    // The document comment is skipped, not imported.
    assert!(!text.contains("SYNTHETIC format fixture"));

    let eq = &out["equipment"];
    assert_eq!(eq["active_item_set"], 2);
    assert_eq!(eq["weapon_set"], 1);
    let items = eq["items"].as_array().unwrap();
    assert_eq!(items.len(), 2);
    assert_eq!(items[0]["item_id"], 3);
    assert_eq!(
        items[0]["variants"],
        serde_json::json!({"variant": "1", "variantAlt2": "0"})
    );
    assert_eq!(items[0]["mod_ranges"][0]["range"], "0.25");
    assert!(
        items[0]["note"]
            .as_str()
            .unwrap()
            .contains("Synthetic \"Wand\" of Testing")
    );
    assert!(
        items[1]["note"]
            .as_str()
            .unwrap()
            .contains("Rarity: UNIQUE")
    );
    // A "nil" attribute value stays null — it is never guessed into a number.
    assert!(items[1]["mod_ranges"][0]["range"].is_null());
    let sets = eq["item_sets"].as_array().unwrap();
    assert_eq!(sets.len(), 2);
    assert_eq!(sets[0]["title"], "Mapping");
    assert_eq!(sets[0]["weapon_set"], 1);
    assert_eq!(sets[0]["slots"][0]["name"], "Weapon 1");
    assert_eq!(sets[0]["slots"][0]["active"], "true");
    assert_eq!(sets[0]["rune_slots"][0]["rune_name"], "Spinwwin Rune");
    assert_eq!(sets[1]["slots"][0]["note"], "Swap <exact>");
    assert_eq!(eq["legacy_slots"][0]["name"], "Weapon 2");

    let sk = &out["skills"];
    assert_eq!(sk["active_skill_set"], 7);
    let skill_sets = sk["skill_sets"].as_array().unwrap();
    assert_eq!(skill_sets.len(), 2);
    let groups = skill_sets[0]["skill_groups"].as_array().unwrap();
    assert_eq!(groups.len(), 2);
    assert_eq!(groups[0]["label"], "Brambles");
    assert_eq!(
        groups[0]["weapon_sets"],
        serde_json::json!(["true", "false", null])
    );
    let gems = groups[0]["gems"].as_array().unwrap();
    assert_eq!(gems[0]["catalog_id"], "brambles-catalog");
    assert_eq!(gems[0]["resolution"], "exact");
    assert!(gems[0]["level"].is_null()); // level="nil" stays null
    assert_eq!(gems[1]["resolution"], "ambiguous");
    assert_eq!(
        gems[1]["candidate_ids"],
        serde_json::json!(["fewel-a", "fewel-b"])
    );
    assert_eq!(gems[1]["level"], 20);
    let unmapped = &groups[1]["gems"][0];
    assert_eq!(unmapped["resolution"], "unresolved");
    assert!(unmapped["level"].is_null());
    let alt_gems = skill_sets[1]["skill_groups"][0]["gems"].as_array().unwrap();
    assert_eq!(alt_gems[0]["resolution"], "exact");

    let pass = &out["passives"];
    assert_eq!(pass["active_spec"], 2);
    let specs = pass["specs"].as_array().unwrap();
    assert_eq!(specs.len(), 2);
    assert_eq!(specs[0]["title"], "Leveling");
    // nodes="" is an explicit empty selection, not a missing attribute.
    assert_eq!(specs[0]["nodes"], serde_json::json!([]));
    let endgame = &specs[1];
    assert_eq!(endgame["nodes"][0]["node_id"], 49363);
    assert_eq!(endgame["nodes"][0]["resolution"], "exact");
    // A resolver mismatch and an unknown id both stay null, never borrowed.
    assert!(endgame["nodes"][1]["node_id"].is_null());
    assert!(endgame["nodes"][2]["node_id"].is_null());
    assert_eq!(
        endgame["weapon_sets"],
        serde_json::json!([{"set": 1, "nodes": [49363]}, {"set": 2, "nodes": [777777]}])
    );
    assert_eq!(endgame["sockets"].as_array().unwrap().len(), 2);
    assert_eq!(endgame["sockets"][0]["item_id"], 3);
    assert_eq!(endgame["notes"][0]["note"], "Attribute fallback");
    assert_eq!(
        endgame["notes"][1]["note"],
        "Elemental & chaos\nsecond line"
    );
    assert_eq!(
        endgame["variant_overrides"],
        serde_json::json!([{"node_id": 49363, "effect_id": 60556}])
    );

    assert_eq!(out["unresolved_nodes"], 2);
    assert_eq!(out["unresolved_gems"], 2);
    let warnings = warnings_text(&out);
    assert!(warnings.contains("PoB reference only."));
    // Class and level WERE declared, so those honest warnings must not fire.
    assert!(!warnings.contains("class was not declared"));
    assert!(!warnings.contains("level was not declared"));
    assert!(warnings.contains("Some passive IDs were not verified"));
    assert!(warnings.contains("Some gem IDs were not verified uniquely"));
}

#[test]
fn bom_and_export_code_roundtrips_are_byte_identical_references() {
    let raw = parse_pob(FULL, &FixtureCatalog).unwrap().to_json();
    // A UTF-8 BOM prefix is stripped, never imported as content.
    let mut bom = vec![0xEF, 0xBB, 0xBF];
    bom.extend_from_slice(FULL);
    assert_eq!(parse_pob(&bom, &FixtureCatalog).unwrap().to_json(), raw);
    // The zlib+base64 export-code form yields the identical reference.
    let code = compress(FULL);
    assert_eq!(
        parse_pob(URL_SAFE.encode(&code).as_bytes(), &FixtureCatalog)
            .unwrap()
            .to_json(),
        raw
    );
    // CRLF-wrapped unpadded code (clipboard form) yields the identical reference.
    let wrapped = URL_SAFE_NO_PAD
        .encode(&code)
        .as_bytes()
        .chunks(70)
        .map(|s| std::str::from_utf8(s).unwrap())
        .collect::<Vec<_>>()
        .join("\r\n");
    assert_eq!(
        parse_pob(wrapped.as_bytes(), &FixtureCatalog)
            .unwrap()
            .to_json(),
        raw
    );
}

#[test]
fn legacy_root_spec_is_parsed_without_inventing_a_tree() {
    let out = parse_pob(LEGACY, &FixtureCatalog).unwrap().to_json();
    assert_eq!(out["class"], "Monk");
    assert_eq!(out["level"], 80);
    assert!(out["target_version"].is_null());
    assert!(out["equipment"].is_null());
    assert!(out["skills"].is_null());
    // No Tree section: the active spec stays unknown, never guessed to 0.
    assert!(out["passives"]["active_spec"].is_null());
    let specs = out["passives"]["specs"].as_array().unwrap();
    assert_eq!(specs.len(), 1);
    assert_eq!(specs[0]["title"], "Legacy Layout");
    assert_eq!(specs[0]["has_legacy_url"], true);
    assert_eq!(specs[0]["nodes"][0]["node_id"], 49363);
    assert_eq!(specs[0]["nodes"][0]["resolution"], "exact");
    // The legacy URL never leaves the document, and because explicit nodes
    // exist the legacy-URL warning must NOT fire.
    assert!(!out.to_string().contains("legacy-tree-never-fetched"));
    let warnings = warnings_text(&out);
    assert!(!warnings.contains("legacy URL and no explicit node IDs"));
    assert!(!warnings.contains("class was not declared"));
    assert!(!warnings.contains("level was not declared"));
}
