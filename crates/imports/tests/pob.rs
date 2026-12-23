use base64::{
    Engine as _,
    engine::general_purpose::{URL_SAFE, URL_SAFE_NO_PAD},
};
use flate2::{Compression, write::ZlibEncoder};
use imports::{MAX_BYTES, MAX_POB_XML_BYTES, Resolver, parse_pob};
use std::io::Write;

// Synthetic format fixture, built from tagged v0.26.0 serializer field names.
const XML: &str = r#"<?xml version="1.0" encoding="UTF-8"?>
<PathOfBuilding2>
  <Build level="90" className="Witch" ascendClassName="Infernalist" targetVersion="0_1">
    <PlayerStat stat="FullDPS" value="9000000"/>
  </Build>
  <Items activeItemSet="4" weaponSet="2">
    <Item id="17" variant="2">
Rarity: RARE
A &amp; B Wand
Bone Wand
57% more Spell Damage
<ModRange id="1" range="0.5"/>
    </Item>
    <ItemSet id="4" title="Endgame" weaponSet="2">
      <Slot name="Weapon 1 Swap" itemId="17" note="Keep &lt;exact&gt; text"/>
      <RuneSlot slotName="Helmet Rune 1" runeName="Iron Rune"/>
    </ItemSet>
  </Items>
  <Skills activeSkillSet="5">
    <SkillSet id="5" title="Freeze">
      <Skill label="Plants" enabled="true" set1="false" set2="true">
        <Gem gemId="Metadata/Items/Gem/SkillGemEntangle" skillId="entangle" nameSpec="Entangle" level="20" quality="20" enabled="true"/>
        <Gem gemId="Metadata/Items/Gem/SupportGemZenithTwo" nameSpec="Zenith II" level="1" note="Above 90% Mana"/>
        <Gem skillId="unmapped" nameSpec="Unknown" level="nil"/>
      </Skill>
    </SkillSet>
  </Skills>
  <Tree activeSpec="2">
    <Spec title="Leveling" treeVersion="0_3" nodes=""/>
    <Spec title="Endgame" treeVersion="0_4" nodes="49363,18348,90001">
      <WeaponSet2 nodes="49363"/>
      <Sockets><Socket nodeId="18348" itemId="17"/></Sockets>
      <Notes><Note nodeId="49363">Plant &#x26; storm&#10;next line</Note></Notes>
    </Spec>
  </Tree>
  <Notes><![CDATA[Literal <script> is plain text]]></Notes>
  <Import importLink="https://invalid.example/never-fetch"/>
</PathOfBuilding2>"#;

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
            ("SkillGemEntangle", false) => vec!["entangle-catalog".into()],
            ("SupportGemZenithTwo", true) => vec!["zenith-a".into(), "zenith-b".into()],
            _ => vec![],
        }
    }
}

fn compress(xml: &[u8]) -> Vec<u8> {
    let mut enc = ZlibEncoder::new(Vec::new(), Compression::default());
    enc.write_all(xml).unwrap();
    enc.finish().unwrap()
}

#[test]
fn raw_xml_and_export_codes_extract_same_exact_reference() {
    let result = parse_pob(XML.as_bytes(), &FixtureCatalog).unwrap();
    assert_eq!(result.class.as_deref(), Some("Witch"));
    assert_eq!(result.ascendancy.as_deref(), Some("Infernalist"));
    assert_eq!(result.level, Some(90));
    let out = result.to_json();
    let code = compress(XML.as_bytes());
    assert_eq!(
        out,
        parse_pob(URL_SAFE.encode(&code).as_bytes(), &FixtureCatalog)
            .unwrap()
            .to_json()
    );
    let wrapping = URL_SAFE_NO_PAD
        .encode(&code)
        .as_bytes()
        .chunks(70)
        .map(|s| std::str::from_utf8(s).unwrap())
        .collect::<Vec<_>>()
        .join("\r\n");
    assert_eq!(
        out,
        parse_pob(wrapping.as_bytes(), &FixtureCatalog)
            .unwrap()
            .to_json()
    );
    assert!(out["title"].is_null());
    assert_eq!(out["equipment"]["items"][0]["item_id"], 17);
    assert!(
        out["equipment"]["items"][0]["note"]
            .as_str()
            .unwrap()
            .contains("A & B Wand")
    );
    assert!(out["equipment"]["items"][0]["stats"].is_null());
    assert_eq!(
        out["equipment"]["items"][0]["mod_ranges"][0]["range"],
        "0.5"
    );
    assert_eq!(
        out["equipment"]["item_sets"][0]["slots"][0]["note"],
        "Keep <exact> text"
    );
    assert_eq!(
        out["equipment"]["item_sets"][0]["rune_slots"][0]["rune_name"],
        "Iron Rune"
    );
    let g = &out["skills"]["skill_sets"][0]["skill_groups"][0]["gems"];
    assert_eq!(g[0]["level"], 20);
    assert_eq!(g[0]["catalog_id"], "entangle-catalog");
    assert_eq!(g[1]["resolution"], "ambiguous");
    assert_eq!(g[2]["resolution"], "unresolved");
    assert!(g[2]["level"].is_null());
    assert_eq!(out["passives"]["active_spec"], 2);
    let s = &out["passives"]["specs"][1];
    assert_eq!(s["nodes"][0]["node_id"], 49363);
    assert!(s["nodes"][1]["node_id"].is_null());
    assert_eq!(s["sockets"][0]["item_id"], 17);
    assert_eq!(s["weapon_sets"][0]["set"], 2);
    assert_eq!(s["notes"][0]["note"], "Plant & storm\nnext line");
    assert_eq!(out["notes"], "Literal <script> is plain text");
    assert_eq!(out["unresolved_nodes"], 2);
    assert_eq!(out["unresolved_gems"], 2);
    assert!(!out.to_string().contains("9000000"));
    assert!(!out.to_string().contains("invalid.example"));
}

#[test]
fn unsupported_legacy_url_does_not_invent_tree_or_level() {
    let out = parse_pob(
        b"<PathOfBuilding2><Build/><Spec><URL>data</URL></Spec></PathOfBuilding2>",
        &(),
    )
    .unwrap()
    .to_json();
    assert!(out["level"].is_null());
    assert!(out["class"].is_null());
    assert_eq!(out["passives"]["specs"][0]["has_legacy_url"], true);
    assert!(out["passives"]["specs"][0]["nodes"].is_null());
}

#[test]
fn malformed_xml_and_external_entities_are_refused() {
    for case in [
        "<PathOfBuilding><Build/></PathOfBuilding>",
        "<PathOfBuilding2><Build/><Build/></PathOfBuilding2>",
        "<PathOfBuilding2><Build/></PathOfBuilding2><abc/>",
        "<PathOfBuilding2><Build level=\"101\"/></PathOfBuilding2>",
        "<PathOfBuilding2><Build level=\"90\" level=\"60\"/></PathOfBuilding2>",
        "<PathOfBuilding2><Build></PathOfBuilding2>",
        "<PathOfBuilding2><Build/>",
        "<PathOfBuilding2><Build/><Notes>&custom;</Notes></PathOfBuilding2>",
        "<PathOfBuilding2><Build className=\"&custom;\"/></PathOfBuilding2>",
        "<PathOfBuilding2><Build/><Notes>&#1;</Notes></PathOfBuilding2>",
        "<PathOfBuilding2><Build/><Tree><Spec nodes=\"1abc,2\"/></Tree></PathOfBuilding2>",
        "<?xml version=\"1.0\" encoding=\"UTF-16\"?><PathOfBuilding2><Build/></PathOfBuilding2>",
        "<!DOCTYPE PathOfBuilding2 SYSTEM \"file:///etc/passwd\"><PathOfBuilding2><Build/></PathOfBuilding2>",
        "<!DOCTYPE PathOfBuilding2 [<!ENTITY x \"replacement\">]><PathOfBuilding2><Build/><Notes>&x;</Notes></PathOfBuilding2>",
        "<?xml-stylesheet href=\"file:///etc/passwd\"?><PathOfBuilding2><Build/></PathOfBuilding2>",
        "https://example.test/a-pob-code",
    ] {
        assert!(parse_pob(case.as_bytes(), &()).is_err(), "accepted {case}");
    }
}

#[test]
fn rejects_bombs_truncation_trailing_bytes_and_excess_depth() {
    let encoded = URL_SAFE.encode(compress(&vec![b'a'; MAX_POB_XML_BYTES + 1]));
    assert!(
        parse_pob(encoded.as_bytes(), &())
            .unwrap_err()
            .reason
            .contains("inflated")
    );
    let encoded = vec![b'a'; MAX_BYTES + 1];
    assert!(
        parse_pob(&encoded, &())
            .unwrap_err()
            .reason
            .contains("encoded")
    );
    let mut code = compress(XML.as_bytes());
    let short = URL_SAFE.encode(&code[..code.len() - 2]);
    assert!(parse_pob(short.as_bytes(), &()).is_err());
    code.extend_from_slice(b"trailing");
    assert!(
        parse_pob(URL_SAFE.encode(&code).as_bytes(), &())
            .unwrap_err()
            .reason
            .contains("trailing")
    );
    let deep = format!(
        "<PathOfBuilding2><Build/>{}{}</PathOfBuilding2>",
        "<a>".repeat(35),
        "</a>".repeat(35)
    );
    assert!(
        parse_pob(deep.as_bytes(), &())
            .unwrap_err()
            .reason
            .contains("nesting")
    );
}

#[test]
fn variant_choices_stay_with_each_spec_in_pob_reference() {
    // Official 1.0.0.4 Infernal Covenant parent and two distinct effects.
    let xml = br#"<PathOfBuilding2><Build className="Witch" ascendClassName="Infernalist"/>
        <Tree activeSpec="2">
          <Spec nodes="18158"><Overrides><VariantOverride nodeId="18158" effectId="60556"/></Overrides></Spec>
          <Spec nodes="18158"><Overrides><VariantOverride nodeId="18158" effectId="14424"/></Overrides></Spec>
        </Tree></PathOfBuilding2>"#;
    let out = parse_pob(xml, &()).unwrap().to_json();
    let specs = &out["passives"]["specs"];
    assert_eq!(
        specs[0]["variant_overrides"],
        serde_json::json!([{"node_id":18158,"effect_id":60556}])
    );
    assert_eq!(
        specs[1]["variant_overrides"],
        serde_json::json!([{"node_id":18158,"effect_id":14424}])
    );
    assert_eq!(specs[1]["nodes"][0]["source_id"], 18158);
}

#[test]
fn rejects_missing_or_duplicate_variant_choice_ids() {
    for choices in [
        r#"<VariantOverride nodeId="18158"/>"#,
        r#"<VariantOverride nodeId="0" effectId="60556"/>"#,
        r#"<VariantOverride nodeId="18158" effectId="60556"/><VariantOverride nodeId="18158" effectId="14424"/>"#,
    ] {
        let xml = format!(
            "<PathOfBuilding2><Build/><Tree><Spec nodes=\"18158\"><Overrides>{choices}</Overrides></Spec></Tree></PathOfBuilding2>"
        );
        assert!(parse_pob(xml.as_bytes(), &()).is_err());
    }
}

#[test]
fn attribute_limit_remains_bounded_after_xml_parser_upgrade() {
    let xml = |n| {
        let attrs = (0..n).map(|i| format!(" a{i}=\"v\"")).collect::<String>();
        format!("<PathOfBuilding2><Build{attrs}/></PathOfBuilding2>")
    };
    assert!(parse_pob(xml(128).as_bytes(), &()).is_ok());
    for count in [129, 10_000] {
        let err = parse_pob(xml(count).as_bytes(), &()).unwrap_err();
        assert!(
            err.reason.contains("XML attribute exceeds limit"),
            "{err:?}"
        );
    }
    let repeated = xml(100).replace(" a99=", " a0=");
    assert!(
        parse_pob(repeated.as_bytes(), &())
            .unwrap_err()
            .reason
            .contains("duplicate XML attribute")
    );
}
