use builds::drafts::{Catalog, Workspace};
use loadout::Slot;

#[test]
fn character_stats_are_independent_of_build_and_slot_count() {
    let path = catalog::default_release();
    let catalog = Catalog::new(&path);
    let mut workspace = Workspace::default();
    for (slot, id) in [
        (
            Slot::MainHand,
            "Metadata/Items/Weapons/TwoHandWeapons/Bows/FourBow9",
        ),
        (Slot::OffHand, "unique:138"),
        (Slot::Helmet, "unique:54"),
        (
            Slot::Body,
            "Metadata/Items/Armours/BodyArmours/FourBodyStr15",
        ),
        (Slot::Gloves, "Metadata/Items/Armours/Gloves/FourGlovesInt8"),
        (
            Slot::Boots,
            "Metadata/Items/Armours/Boots/FourBootsStrIntUnique1",
        ),
        (Slot::Amulet, "Metadata/Items/Amulets/FourAmulet3"),
        (Slot::Belt, "unique:184"),
        (Slot::RingLeft, "unique:177"),
        (Slot::RingRight, "Metadata/Items/Rings/FourRing12"),
        (Slot::LifeFlask, "Metadata/Items/Flasks/FourFlaskLife7"),
        (Slot::ManaFlask, "Metadata/Items/Flasks/FourFlaskMana7"),
        (Slot::Charm1, "unique:357"),
        (Slot::Charm2, "unique:356"),
        (Slot::Charm3, "Metadata/Items/Flasks/FourCharm11"),
    ] {
        workspace.equip_base(slot, Some(id), &catalog).unwrap();
    }
    workspace.weapon_view = 2;
    workspace
        .equip_base(Slot::OffHand, Some("unique:138"), &catalog)
        .unwrap();
    assert_eq!(
        workspace
            .items(&path)
            .into_iter()
            .filter(|i| i["category"] == "Quivers")
            .count(),
        1
    );
    assert!(
        !workspace
            .calculation_items(&path)
            .iter()
            .any(|i| i["category"] == "Quivers")
    );
    workspace
        .equip_base(
            Slot::MainHand,
            Some("Metadata/Items/Weapons/OneHandWeapons/Wands/FourWand1"),
            &catalog,
        )
        .unwrap();
    assert_eq!(
        Workspace::from_json(&workspace.to_json(), &path).unwrap(),
        workspace
    );
    for set in [1, 2] {
        workspace.weapon_view = set;
        let displayed = workspace.items(&path);
        let gear = workspace.calculation_items(&path);
        assert_eq!(displayed.len(), 15);
        assert_eq!(gear.len(), if set == 1 { 15 } else { 14 });
        for class in catalog::layouts::CLASSES {
            let attributes = catalog::class_attributes(&path, class).unwrap();
            let campaign = calc::campaign::Totals::default();
            for level in [None, Some(1), Some(37), Some(90), Some(100)] {
                for n in 0..=displayed.len() {
                    let gear: Vec<_> = displayed[..n]
                        .iter()
                        .filter(|item| set == 1 || item["category"] != "Quivers")
                        .cloned()
                        .collect();
                    let sheet = calc::draft_sheet::evaluate(calc::draft_sheet::Input {
                        class: attributes,
                        level,
                        chosen: [0; 3],
                        unassigned: 0,
                        ordinary: &[],
                        campaign,
                        mana_from_one_sixth_of_life: false,
                        gear: calc::skill_system::GearContext::from_recorded(&gear),
                    })
                    .unwrap_or_else(|e| {
                        panic!("{class} level {level:?} Set {set}, {n} slots: {e}")
                    });
                    if n == 0 {
                        assert_eq!(sheet.attributes, attributes);
                        assert_eq!(
                            sheet.known_life,
                            level.map(|l| 16 + 12 * i64::from(l) + 2 * attributes[0])
                        );
                        assert_eq!(
                            sheet.known_mana,
                            level.map(|l| 30 + 4 * i64::from(l) + 2 * attributes[2])
                        );
                    }
                    if n == displayed.len() {
                        assert_eq!(sheet.known_spirit, 60);
                        assert_eq!(
                            sheet.attributes,
                            [attributes[0], attributes[1] + 10, attributes[2]]
                        );
                        assert_eq!(sheet.resistance_contributions, [-20, -20, -20, 0]);
                    }
                    assert_eq!(
                        sheet.known_life.is_some() && sheet.known_mana.is_some(),
                        level.is_some()
                    );
                }
            }
        }
    }
}
