use imports::{LevelInterval, MAX_BYTES, Resolution, Resolver, parse_ggg};

const RAXX: &[u8] = include_bytes!("fixtures/raxx-cheap-excerpt.json");
const VAULT: &[u8] = include_bytes!("fixtures/poe-vault-endgame-excerpt.json");

#[test]
fn raxx_object_links_and_progression_are_not_item_rolls() {
    let b = parse_ggg(RAXX, &()).unwrap();
    assert_eq!(b.class, Some("Druid"));
    assert_eq!(b.ascendancy, Some("Oracle"));
    assert_eq!(b.author.as_deref(), Some("Raxxanterax"));
    let skills = b.skills.unwrap();
    let skills = &skills[0];
    assert!(skills.gem.source_id.ends_with("SkillGemEntangle"));
    assert_eq!(skills.supports.as_ref().unwrap().len(), 5);
    assert_eq!(skills.gem.catalog_id, Resolution::Missing);
    let gear = b.equipment.unwrap();
    assert_eq!(gear[0].level_interval, Some(LevelInterval(11, 100)));
    assert!(
        gear[0]
            .additional_text
            .as_ref()
            .unwrap()
            .contains("88% more Spell Damage")
    );
    assert_eq!(gear[0].inventory_id, "Weapon1");
}

#[test]
fn vault_string_links_and_markup_are_preserved_verbatim() {
    let b = parse_ggg(VAULT, &()).unwrap();
    assert_eq!(b.ascendancy_id.as_deref(), Some("Witch1"));
    assert_eq!(b.class, Some("Witch"));
    assert_eq!(b.ascendancy, Some("Infernalist"));
    let links = b.skills.unwrap()[0].supports.clone().unwrap();
    assert_eq!(links.len(), 4);
    assert!(links[0].source_id.ends_with("SupportGemBrutalityTwo"));
    assert_eq!(links[0].level_interval, None);
    assert!(
        b.passives.unwrap()[0]
            .additional_text
            .as_ref()
            .unwrap()
            .contains("Next node:")
    );
    assert!(
        b.equipment.unwrap()[0]
            .additional_text
            .as_ref()
            .unwrap()
            .starts_with("<m>{")
    );
}

struct TestCatalog;
impl Resolver for TestCatalog {
    fn passive_ids(&self, source_id: &str) -> Vec<u32> {
        match source_id {
            "one" => vec![7, 7],
            "many" => vec![99, 22],
            _ => vec![],
        }
    }
    fn gem_ids(&self, _: &str, support: bool) -> Vec<String> {
        if support {
            vec!["known_support".into()]
        } else {
            Vec::new()
        }
    }
}

#[test]
fn only_resolver_matches_produce_exact_ids() {
    let b = parse_ggg(
        br#"{"name":"Sample", "ascendancy":"Witch99",
        "passives":[{"id":"one"},{"id":"many"},{"id":"1234"}],
        "skills":[{"id":"unknown","support_skills":[{"id":"sup","level_interval":[8,100]}]}]}"#,
        &TestCatalog,
    )
    .unwrap();
    assert_eq!(b.class, Some("Witch"));
    assert_eq!(b.ascendancy, None);
    let p = b.passives.unwrap();
    assert_eq!(p[0].node_id, Resolution::Exact(7));
    assert_eq!(p[1].node_id, Resolution::Ambiguous(vec![22, 99]));
    assert_eq!(p[2].node_id, Resolution::Missing);
    let sup = b.skills.unwrap()[0].supports.clone().unwrap();
    assert_eq!(
        sup[0].catalog_id,
        Resolution::Exact("known_support".to_string())
    );
    assert_eq!(sup[0].level_interval, Some(LevelInterval(8, 100)));
}

#[test]
fn missing_and_explicit_empty_links_remain_distinct() {
    let b = parse_ggg(
        br#"{"name":"Sample","skills":[{"id":"one"},{"id":"two","support_skills":[]}]}"#,
        &(),
    )
    .unwrap();
    let skills = b.skills.unwrap();
    assert_eq!(skills[0].supports, None);
    assert_eq!(skills[1].supports, Some(vec![]));
    assert_eq!(b.equipment, None);
}

#[test]
fn rejects_bad_and_oversized_input() {
    for case in [
        &b"not a .build"[..],
        &b"{}"[..],
        &b"{\"name\":\"sample\",\"skills\":\"broken\"}"[..],
        &b"{\"name\":\"sample\",\"skills\":[{\"id\":\"a\",\"level_interval\":[20,2]}]}"[..],
        &b"{\"name\":\"sample\",\"passives\":[{\"id\":4}]}"[..],
        &b"{\"name\":\"sample\",\"skills\":[{\"id\":\"a\",\"support_skills\":[\"\"]}]}"[..],
        &b"{\"name\":\"sample\",\"inventory_slots\":[{\"inventory_id\":\"Weapon1\",\"slot_x\":-1}]}"[..],
        &b"{\"name\":\"sample\"} garbage"[..],
    ] {
        assert!(parse_ggg(case, &()).is_err(), "{:?}", case);
    }
    assert!(parse_ggg(&vec![0; MAX_BYTES + 1], &()).is_err());
    let over_limit =
        serde_json::json!({"name":"name","passives":vec![serde_json::json!({"id":"one"});4097]});
    let msg = parse_ggg(&serde_json::to_vec(&over_limit).unwrap(), &()).unwrap_err();
    assert_eq!(msg.path, "$.passives");
}

#[test]
fn link_is_inert_metadata_even_with_unsupported_scheme() {
    let b = parse_ggg(br#"{"name":"Test","link":"javascript:2+2"}"#, &()).unwrap();
    assert_eq!(b.link.as_deref(), Some("javascript:2+2"));
}

#[test]
fn rejects_duplicate_keys_and_excessive_depth() {
    for case in [
        br#"{"name":"First","name":"Second"}"#.as_slice(),
        br#"{"name":"Sample","skills":[{"id":"one","\u0069d":"two"}]}"#.as_slice(),
    ] {
        assert!(
            parse_ggg(case, &())
                .unwrap_err()
                .reason
                .contains("duplicate JSON")
        );
    }
    let deep = format!(
        r#"{{"name":"sample","unknown":{}null{}}}"#,
        "[".repeat(150),
        "]".repeat(150)
    );
    assert!(parse_ggg(deep.as_bytes(), &()).is_err());
}

#[test]
fn persistence_distinguishes_exact_ambiguous_and_missing() {
    let v = parse_ggg(
        br#"{"name":"Sample", "passives":[{"id":"one"},{"id":"many"},{"id":"unknown"}],
      "skills":[{"id":"unknown","support_skills":[{"id":"sup"}]}]}"#,
        &TestCatalog,
    )
    .unwrap()
    .to_json();
    assert_eq!(v["format"], "ggg-guide-build");
    assert_eq!(v["title"], "Sample");
    assert!(v["equipment"].is_null());
    assert_eq!(v["passives"][0]["node_id"], 7);
    assert_eq!(
        v["passives"][1]["candidate_ids"],
        serde_json::json!([22, 99])
    );
    assert_eq!(v["passives"][2]["resolution"], "unresolved");
    assert_eq!(v["unresolved_nodes"], 2);
    assert_eq!(v["unresolved_gems"], 1);
    assert_eq!(v["skills"][0]["supports"][0]["catalog_id"], "known_support");
}
