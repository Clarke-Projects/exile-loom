use imports::Resolution;
use imports::character::{CatalogResolver, Slot, parse_character_gear};
use serde_json::{Value, json};
use std::path::PathBuf;

// Synthetic documented schema, deliberately *not* personal/live GGG data.
const SAMPLE: &[u8] = include_bytes!("fixtures/ggg-character-synthetic.json");

#[test]
fn observed_fields_and_absence_remain_distinct() {
    let capture = parse_character_gear(SAMPLE, &()).unwrap();
    assert_eq!(capture.name, "Synthetic Character QA");
    assert_eq!(capture.source_sha256.len(), 64);
    assert_eq!(capture.unimported_domains["skills"], 0);
    assert_eq!(capture.unimported_domains["passives"], 1);
    let gear = capture.equipment.unwrap();
    assert_eq!(gear.len(), 5);
    assert_eq!(gear[0].location.slot, Some(Slot::MainHandI));
    assert_eq!(gear[2].location.slot, Some(Slot::MainHandII));
    assert_eq!(gear[3].location.slot, None);
    assert_eq!(gear[3].location.inventory_id.as_deref(), Some("Flask1"));
    assert_eq!(gear[3].location.x, Some(0));
    assert!(gear[0].true_flags.contains("corrupted"));
    assert_eq!(
        gear[0].mod_lines["explicitMods"][0].description,
        "30% increased Spell Damage"
    );
    assert!(
        gear[0].mod_lines["explicitMods"][0]
            .flags
            .as_ref()
            .unwrap()
            .contains("fractured")
    );
    assert_eq!(
        gear[0].text_mods["runeMods"],
        ["50% increased Spell Damage"]
    );
    assert_eq!(
        gear[0].text_mods["bondedMods"],
        ["15% increased Immobilisation Buildup"]
    );
    assert_eq!(
        gear[0].properties["properties"][0].values,
        [("+20%".to_owned(), 1)]
    );
    assert_eq!(
        gear[0].socketed_items.as_ref().unwrap()[0].socket_index,
        Some(0)
    );
    assert_eq!(gear[1].sockets, Some(vec![]));
    assert!(gear[2].sockets.is_none());
    assert!(gear[2].socketed_items.is_none());
    assert_eq!(gear[2].identity.base, Resolution::Missing);
}
#[test]
fn exact_catalog_identity_real_pinned_data() {
    let release = std::env::var_os("EXILE_QA_SOURCE_RELEASE")
        .map(PathBuf::from)
        .unwrap_or_else(catalog::default_release);
    let resolver = CatalogResolver::open(&release).unwrap();
    let gear = parse_character_gear(SAMPLE, &resolver)
        .unwrap()
        .equipment
        .unwrap();
    assert_eq!(
        gear[0].identity.base,
        Resolution::Exact("Metadata/Items/Weapons/OneHandWeapons/Wands/FourWand2".into())
    );
    assert_eq!(
        gear[1].identity.unique,
        Resolution::Exact("unique:110".into())
    );
    assert_eq!(
        gear[0].socketed_items.as_ref().unwrap()[0].identity.augment,
        Resolution::Exact("Metadata/Items/SoulCores/RuneEnhanceGreater".into())
    );
    assert_eq!(gear[4].identity.base, Resolution::Missing);
    let mut doc: Value = serde_json::from_slice(SAMPLE).unwrap();
    // Same exact unique name on a different base must never resolve to it.
    doc["character"]["equipment"][1]["baseType"] = json!("Bone Wand");
    let wrong = parse_character_gear(&serde_json::to_vec(&doc).unwrap(), &resolver).unwrap();
    assert_eq!(
        wrong.equipment.unwrap()[1].identity.unique,
        Resolution::Missing
    );
}
#[test]
fn malformed_and_ambiguous_documents_fail_closed() {
    let duplicate = br#"{"character":{"id":"one","id":"two"}}"#;
    assert!(
        parse_character_gear(duplicate, &())
            .unwrap_err()
            .to_string()
            .contains("duplicate")
    );
    let doc: Value = serde_json::from_slice(SAMPLE).unwrap();
    for edit in [
        (
            "/character/equipment/0/explicitMods/0/flags/fractured",
            json!(false),
        ),
        ("/character/equipment/0/ilvl", json!(1.5)),
        ("/character/equipment/0/realm", json!("pc")),
        ("/character/equipment/0/socketedItems/0/socket", json!(-1)),
        ("/character/equipment/2/inventoryId", json!("Weapon1")),
        ("/character/equipment/0/id", json!("not-an-id")),
        ("/character/level", json!(101)),
    ] {
        let mut bad = doc.clone();
        *bad.pointer_mut(edit.0).unwrap() = edit.1;
        assert!(
            parse_character_gear(&serde_json::to_vec(&bad).unwrap(), &()).is_err(),
            "{}",
            edit.0
        );
    }
    assert!(parse_character_gear(br#"{"character":null}"#, &()).is_err());
    let mut unknown = doc.clone();
    unknown["character"]["equipment"][0]["inventoryId"] = json!("future-slot");
    assert_eq!(
        parse_character_gear(&serde_json::to_vec(&unknown).unwrap(), &())
            .unwrap()
            .equipment
            .unwrap()[0]
            .location
            .slot,
        None
    );
    let mut absent = doc.clone();
    absent["character"]
        .as_object_mut()
        .unwrap()
        .remove("equipment");
    assert!(
        parse_character_gear(&serde_json::to_vec(&absent).unwrap(), &())
            .unwrap()
            .equipment
            .is_none()
    );
    absent["character"]["equipment"] = json!([]);
    assert_eq!(
        parse_character_gear(&serde_json::to_vec(&absent).unwrap(), &())
            .unwrap()
            .equipment
            .unwrap()
            .len(),
        0
    );
}
