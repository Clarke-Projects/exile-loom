//! P1 .build bridge tests — GGG developer docs (updated 18/12/2026).
//!
//! Fixture: the OFFICIAL "Titan Warrior" example from the owner-provided GGG
//! developer-docs printout (source pinned at coordination/
//! next-workstreams-20261224/ggg-devdocs-integration/PLAN_SOURCE_game-docs.odt,
//! SHA c926bb62…), extracted programmatically from content.xml — NOT synthetic.
use imports::{Resolution, Resolver, model_to_ggg, parse_ggg};
use serde_json::{Value, json};

const TITAN: &[u8] = include_bytes!("fixtures/ggg-official-titan-warrior-v1.build");

/// PassiveSkills id -> tree-node hash, extracted 2026-12-24 from the pinned
/// seed tree-graph.sqlite (`nodes.raw` `$.id`, dataset poe2-1.0.0.4-native-seed-v1).
/// The official example resolves 34/34 uniquely against that seed. Update ONLY
/// by re-extraction from the pinned seed, never by hand.
fn seed_passive_map() -> std::collections::BTreeMap<String, u32> {
    let mut m = std::collections::BTreeMap::new();
    for (k, v) in [
        ("melee17", 3936u32),
        ("melee18", 46325),
        ("melee25", 33556),
        ("melee44", 55473),
        ("melee46", 43164),
        ("marauder_brute_notable1", 5710),
        ("strength17", 38323),
        ("strength16", 6015),
        ("strength89", 35426),
        ("attributes65", 48631),
        ("duration_spells5", 59006),
        ("duration_spells1", 37956),
        ("duration_spells6", 35581),
        ("area_attacks24", 53443),
        ("area_attacks32", 59767),
        ("area_attacks25_", 20645),
        ("melee19", 64284),
        ("strength19", 27373),
        ("fire10", 51369),
        ("fire16", 56061),
        ("fire38", 6544),
        ("strength21", 16725),
        ("strength15", 54811),
        ("attributes32", 57703),
        ("warcries19_", 38130),
        ("warcries20", 53194),
        ("warcries21", 35876),
        ("slams4", 19674),
        ("slams1", 41493),
        ("slams5", 50253),
        ("jewel_slot1956", 26725),
        ("strength68", 63114),
        ("AscendancyWarrior1Small3", 13715),
        ("AscendancyWarrior1Notable4", 59372),
    ] {
        m.insert(k.to_owned(), v);
    }
    m
}

/// Mirrors the 2026-12-24 seed probe, CORRECTED same night: skill-gems.sqlite
/// carries the 4 main gems and support-gems.sqlite ALL 7 example supports —
/// the doc example uses the SINGULAR "Metadata/Items/Gem/…" shape for
/// Tireless and RagingCry, and both are exact seed ids. The PLURAL
/// "Metadata/Items/Gems/SupportGemRagingCry" shape is NOT in the seed and
/// must stay Missing (fail-closed against wrong path forms — the earlier
/// "RagingCry Missing" note was a probe artifact that assumed the plural).
struct SeedResolver(std::collections::BTreeMap<String, u32>);
impl Resolver for SeedResolver {
    fn passive_ids(&self, id: &str) -> Vec<u32> {
        self.0.get(id).copied().into_iter().collect()
    }
    fn gem_ids(&self, id: &str, support: bool) -> Vec<String> {
        const SKILLS: [&str; 4] = [
            "Metadata/Items/Gems/SkillGemEarthquake",
            "Metadata/Items/Gems/SkillGemBoneshatter",
            "Metadata/Items/Gems/SkillGemShockwaveTotem",
            "Metadata/Items/Gems/SkillGemInfernalCry",
        ];
        const SUPPORTS: [&str; 7] = [
            "Metadata/Items/Gems/SupportGemFastForward",
            "Metadata/Items/Gems/SupportGemAftershock",
            "Metadata/Items/Gems/SupportGemImpactShockwave",
            "Metadata/Items/Gems/SupportGemMagnifiedEffect",
            "Metadata/Items/Gems/SupportGemBrutalityTwo",
            "Metadata/Items/Gem/SupportGemTireless",
            "Metadata/Items/Gem/SupportGemRagingCry",
        ];
        let pool: &[&str] = if support { &SUPPORTS } else { &SKILLS };
        pool.iter()
            .filter(|g| **g == id)
            .map(|s| (*s).to_owned())
            .collect()
    }
}

#[test]
fn official_titan_warrior_example_parses() {
    let b = parse_ggg(TITAN, &()).unwrap();
    assert_eq!(b.name, "Titan Warrior");
    assert_eq!(b.author.as_deref(), Some("Grinding Gear Games"));
    assert_eq!(b.ascendancy_id.as_deref(), Some("Warrior1"));
    // class comes from the prefix rule; the DISPLAY mapping for Warrior1 is
    // unverified and stays None (fail-closed, warning emitted by to_json).
    assert_eq!(b.class, Some("Warrior"));
    assert_eq!(b.ascendancy, None);
    let ps = b.passives.unwrap();
    assert_eq!(ps.len(), 34);
    // bare string entries parse with no interval/text and stay unresolved
    let bare = ps.iter().find(|p| p.source_id == "melee17").unwrap();
    assert_eq!(bare.node_id, Resolution::Missing);
    assert!(bare.level_interval.is_none() && bare.additional_text.is_none());
    // object entries keep their markup verbatim
    let s17 = ps.iter().find(|p| p.source_id == "strength17").unwrap();
    assert!(
        s17.additional_text
            .as_ref()
            .unwrap()
            .contains("Strength +5 is recommended")
    );
    let skills = b.skills.unwrap();
    assert_eq!(skills.len(), 4);
    assert_eq!(
        skills[0].gem.source_id,
        "Metadata/Items/Gems/SkillGemEarthquake"
    );
    assert_eq!(skills[0].supports.as_ref().unwrap().len(), 2);
    // the doc example's singular "Gem/SupportGemTireless" path is preserved verbatim
    let tireless = skills[3]
        .supports
        .as_ref()
        .unwrap()
        .iter()
        .find(|g| g.source_id.contains("Tireless"))
        .unwrap();
    assert_eq!(tireless.source_id, "Metadata/Items/Gem/SupportGemTireless");
    let eq = b.equipment.unwrap();
    assert_eq!(eq.len(), 9);
    assert_eq!(eq[0].inventory_id, "Weapon1");
    assert!(
        eq[1]
            .additional_text
            .as_ref()
            .unwrap()
            .contains("Armour (Str Base)")
    );
}

#[test]
fn seed_resolver_resolves_34_passives_and_every_example_gem() {
    let r = SeedResolver(seed_passive_map());
    let b = parse_ggg(TITAN, &r).unwrap();
    let ps = b.passives.unwrap();
    assert!(ps.iter().all(|p| matches!(p.node_id, Resolution::Exact(_))));
    assert_eq!(
        ps.iter()
            .find(|p| p.source_id == "strength89")
            .unwrap()
            .node_id,
        Resolution::Exact(35426)
    );
    let skills = b.skills.unwrap();
    assert!(matches!(skills[0].gem.catalog_id, Resolution::Exact(_)));
    let sups: Vec<_> = skills
        .iter()
        .flat_map(|s| s.supports.clone().unwrap())
        .collect();
    assert_eq!(sups.len(), 8);
    // 8 exact across 7 unique supports (MagnifiedEffect appears under two
    // parents); the doc example's singular RagingCry path IS a seed id.
    assert_eq!(
        sups.iter()
            .filter(|g| matches!(g.catalog_id, Resolution::Exact(_)))
            .count(),
        8
    );
    let raging = sups
        .iter()
        .find(|g| g.source_id.ends_with("SupportGemRagingCry"))
        .unwrap();
    assert_eq!(raging.source_id, "Metadata/Items/Gem/SupportGemRagingCry");
    assert!(matches!(raging.catalog_id, Resolution::Exact(_)));
    // Fail-closed against WRONG PATH FORMS: the plural shape is not a seed
    // id; a file using it must stay Missing, never silently matched.
    let plural_doc = json!({
        "name": "Plural Form Probe",
        "skills": [{
            "id": "Metadata/Items/Gems/SkillGemEarthquake",
            "support_skills": ["Metadata/Items/Gems/SupportGemRagingCry"]
        }]
    });
    let plural_bytes = serde_json::to_vec(&plural_doc).unwrap();
    let b2 = parse_ggg(&plural_bytes, &r).unwrap();
    let plural_sup = &b2.skills.as_ref().unwrap()[0].supports.as_ref().unwrap()[0];
    assert_eq!(plural_sup.catalog_id, Resolution::Missing);
}

#[test]
fn official_example_round_trips_through_export() {
    let r = SeedResolver(seed_passive_map());
    let b1 = parse_ggg(TITAN, &r).unwrap();
    let bytes = serde_json::to_vec(&b1.to_ggg_json()).unwrap();
    let b2 = parse_ggg(&bytes, &r).unwrap();
    // Structural round-trip: identical parsed builds under the same resolver.
    assert_eq!(b1, b2);
}

#[test]
fn export_uses_official_shape_and_source_ids_only() {
    let b = parse_ggg(TITAN, &()).unwrap();
    let out = b.to_ggg_json();
    let o = out.as_object().unwrap();
    for forbidden in [
        "class",
        "warnings",
        "resolution",
        "candidate_ids",
        "unresolved_nodes",
        "unresolved_gems",
    ] {
        assert!(
            o.get(forbidden).is_none(),
            "export leaked reference-persistence field {forbidden}"
        );
    }
    assert_eq!(o["name"], "Titan Warrior");
    assert_eq!(o["ascendancy"], "Warrior1");
    let ps = o["passives"].as_array().unwrap();
    assert_eq!(ps.len(), 34);
    assert_eq!(ps[0], "melee17"); // bare id stays a bare string
    let s17 = ps
        .iter()
        .find(|v| v.get("id").and_then(Value::as_str) == Some("strength17"))
        .unwrap();
    assert!(
        s17["additional_text"]
            .as_str()
            .unwrap()
            .contains("Strength +5")
    );
    let sk = o["skills"].as_array().unwrap();
    assert_eq!(sk[0]["id"], "Metadata/Items/Gems/SkillGemEarthquake");
    assert_eq!(sk[0]["support_skills"].as_array().unwrap().len(), 2);
    let slots = o["inventory_slots"].as_array().unwrap();
    assert_eq!(slots.len(), 9);
    assert_eq!(slots[0]["inventory_id"], "Weapon1");
}

#[test]
fn weapon_set_passives_round_trip_and_fail_closed() {
    // Synthetic (labelled): the official BuildPassive.weapon_set field (0-2).
    let doc = json!({
        "name": "Weapon Set Probe",
        "ascendancy": "Witch1",
        "passives": [
            {"id": "strength17", "weapon_set": 2},
            {"id": "melee17"},
            {"id": "fire10", "weapon_set": 0, "additional_text": "<r>{set 0}"}
        ],
        "inventory_slots": []
    });
    let r = SeedResolver(seed_passive_map());
    let doc_bytes = serde_json::to_vec(&doc).unwrap();
    let b1 = parse_ggg(&doc_bytes, &r).unwrap();
    let ps = b1.passives.clone().unwrap();
    assert_eq!(ps[0].weapon_set, Some(2));
    assert_eq!(ps[1].weapon_set, None);
    assert_eq!(ps[2].weapon_set, Some(0));
    let bytes = serde_json::to_vec(&b1.to_ggg_json()).unwrap();
    let b2 = parse_ggg(&bytes, &r).unwrap();
    assert_eq!(b1, b2);
    // out-of-range weapon_set fails closed
    let bad = json!({"name": "X", "passives": [{"id": "strength17", "weapon_set": 3}]});
    let bad_bytes = serde_json::to_vec(&bad).unwrap();
    assert!(parse_ggg(&bad_bytes, &()).is_err());
}

#[test]
fn model_export_emits_official_shape_and_reports_gaps() {
    // Synthetic (labelled) planner model in the Build::model shape.
    let model = json!({
        "name": "Synthetic Planner Model",
        "character_class": "Witch",
        "ascendancy": "Infernalist",
        "tree": [{"id": "3936"}, {"id": "38323"}, {"id": "999999"}, {}],
        "gems": [
            {"id": "Metadata/Items/Gems/SkillGemEarthquake", "lv": 20,
             "links": [
                {"id": "Metadata/Items/Gems/SupportGemMagnifiedEffect", "mult": 100},
                {"id": "Metadata/Items/Gems/SupportGemBrutalityTwo", "kind": "support"},
                {"id": null},
                {"id": "Metadata/Items/Gem/SupportGemNope", "unknown": true}
             ]},
            {"lv": 1}
        ]
    });
    let rev: std::collections::BTreeMap<u32, String> = seed_passive_map()
        .into_iter()
        .map(|(id, hash)| (hash, id))
        .collect();
    let slots = vec![
        ("Weapon1".to_owned(), None),
        ("Ring1".to_owned(), Some("Kalandra's Touch".to_owned())),
    ];
    let (out, report) = model_to_ggg(
        &model,
        &|h: u32| rev.get(&h).cloned(),
        Some("Witch1"),
        &slots,
    )
    .unwrap();
    assert_eq!(out["name"], "Synthetic Planner Model");
    // verified reverse pair: Infernalist -> Witch1
    assert_eq!(out["ascendancy"], "Witch1");
    let ps = out["passives"].as_array().unwrap();
    assert_eq!(ps, &vec![json!("melee17"), json!("strength17")]);
    assert_eq!(report.unresolved_passives, vec![999999]);
    assert_eq!(report.malformed_tree_rows, 1);
    assert_eq!(report.malformed_gem_rows, 1);
    assert_eq!(report.skipped_links, 2); // null link + unknown link
    assert!(!report.ascendancy_unverified);
    assert_eq!(
        out["skills"][0]["id"],
        "Metadata/Items/Gems/SkillGemEarthquake"
    );
    assert_eq!(
        out["skills"][0]["support_skills"],
        json!([
            "Metadata/Items/Gems/SupportGemMagnifiedEffect",
            "Metadata/Items/Gems/SupportGemBrutalityTwo"
        ])
    );
    let sl = out["inventory_slots"].as_array().unwrap();
    assert_eq!(sl[0], json!({"inventory_id": "Weapon1"}));
    assert_eq!(sl[1]["unique_name"], "Kalandra's Touch");
    // unverified ascendancy is omitted + flagged; missing name is an error
    let model2 = json!({"name": "X", "ascendancy": "UnknownAscendancy"});
    let (out2, rep2) = model_to_ggg(&model2, &|_| None, None, &[]).unwrap();
    assert!(out2.get("ascendancy").is_none());
    assert!(rep2.ascendancy_unverified);
    assert!(model_to_ggg(&json!({"no_name": 1}), &|_| None, None, &[]).is_err());
}

#[test]
fn persisted_ggg_reference_recovers_official_source_fields_and_scope() {
    use imports::reference_record_to_ggg;
    let input = json!({
        "name":"Source with notes", "author":"A", "link":"https://example.invalid", "description":"Reference only",
        "ascendancy":"Witch97",
        "inventory_slots":[{"inventory_id":"Offhand2","slot_x":1,"slot_y":2,"unique_name":"Note","additional_text":"Never a roll","level_interval":[1,70]}],
        "skills":[{"id":"UnresolvedGem","support_skills":[{"id":"UnresolvedSupport","level_interval":[3,6],"additional_text":"support note"}]},{"id":"Other","support_skills":[]}],
        "passives":[{"id":"missing_shared","weapon_set":0,"level_interval":[1,10]},{"id":"missing_I","weapon_set":1},{"id":"missing_II","weapon_set":2},"no_scope"]
    });
    let parsed = parse_ggg(&serde_json::to_vec(&input).unwrap(), &()).unwrap();
    let out = reference_record_to_ggg(&parsed.to_json()).unwrap();
    assert_eq!(
        parse_ggg(&serde_json::to_vec(&out).unwrap(), &()).unwrap(),
        parsed
    );
    let absent = parse_ggg(br#"{"name":"Absent"}"#, &()).unwrap();
    assert_eq!(
        reference_record_to_ggg(&absent.to_json()).unwrap(),
        json!({"name":"Absent"})
    );
    let empty = parse_ggg(
        br#"{"name":"Empty","skills":[],"inventory_slots":[],"passives":[]}"#,
        &(),
    )
    .unwrap();
    assert_eq!(
        reference_record_to_ggg(&empty.to_json()).unwrap(),
        json!({"name":"Empty","skills":[],"inventory_slots":[],"passives":[]})
    );
}
#[test]
fn model_export_keeps_explicit_passive_weapon_scopes_and_rejects_bad_scope() {
    let model = json!({"name":"Scoped","ascendancy":"Some verified display", "tree":[
        {"id":"1","weapon_set":0},{"id":"2","weapon_set":1},{"id":"3","weapon_set":2},{"id":"4","weapon_set":3}]});
    let (out, report) =
        model_to_ggg(&model, &|h| Some(format!("node{h}")), Some("Duelist2"), &[]).unwrap();
    assert_eq!(
        out["passives"],
        json!([{"id":"node1","weapon_set":0},{"id":"node2","weapon_set":1},{"id":"node3","weapon_set":2}])
    );
    assert_eq!(report.malformed_tree_rows, 1);
    let parsed = parse_ggg(&serde_json::to_vec(&out).unwrap(), &()).unwrap();
    assert_eq!(
        parsed
            .passives
            .unwrap()
            .iter()
            .map(|p| p.weapon_set)
            .collect::<Vec<_>>(),
        vec![Some(0), Some(1), Some(2)]
    );
}
