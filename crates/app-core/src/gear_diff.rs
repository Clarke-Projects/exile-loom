use serde_json::Value;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Slot<'a>(&'a str);

impl<'a> TryFrom<&'a str> for Slot<'a> {
    type Error = &'static str;
    fn try_from(value: &'a str) -> Result<Self, Self::Error> {
        match value {
            "main" | "off" | "head" | "body" | "amulet" | "ring1" | "ring2" | "gloves"
            | "boots" | "belt" | "life" | "mana" | "charm1" | "charm2" | "charm3" => {
                Ok(Self(value))
            }
            _ => Err("Unknown equipment slot"),
        }
    }
}

pub struct Impact {
    pub player: [Vec<calc::damage::SkillReport>; 2],
    pub resources: [Result<calc::recovery::ResourceReport, &'static str>; 2],
    pub resistances: Result<[[calc::requirements::Resistance; 4]; 2], &'static str>,
}

/// Compare one verified target item against the source build, retaining the
/// source tree, skill links and every other slot. These inputs are already
/// composed, not captures or arbitrary imported gear rows.
pub fn compare_slot(
    before: &Value,
    after: &Value,
    slot: Slot<'_>,
    catalog_root: &std::path::Path,
) -> Result<Option<Impact>, String> {
    builds::rolls::verify_model(before).map_err(|e| e.to_string())?;
    builds::rolls::verify_model(after).map_err(|e| e.to_string())?;
    let Slot(slot) = slot;
    let target = after["items"]
        .as_array()
        .and_then(|items| items.iter().find(|i| i["slot"] == slot))
        .ok_or("No target item in this slot.")?;
    let mut candidate = before.clone();
    let src = candidate["items"]
        .as_array_mut()
        .and_then(|items| items.iter_mut().find(|i| i["slot"] == slot))
        .ok_or("No source item in this slot.")?;
    let same_rune = builds::socket_projection::slot_record(before, slot)
        == builds::socket_projection::slot_record(after, slot);
    if src == target && same_rune {
        return Ok(None);
    }
    *src = target.clone();
    builds::socket_projection::swap_slot_overlay(&mut candidate, after, slot);
    builds::rolls::verify_model(&candidate).map_err(|e| e.to_string())?;
    let a = builds::socket_projection::evaluate(before)
        .map_err(|e| e.to_string())?
        .fixture;
    let b = builds::socket_projection::evaluate(&candidate)
        .map_err(|e| e.to_string())?
        .fixture;
    if same_rune && a == b {
        return Ok(None);
    }
    let options = calc::recovery::RecoveryOptions::default();
    let resistances = (|| {
        let options = calc::requirements::Options::default();
        Ok([
            calc::requirements::evaluate(&a, options)?.resistances,
            calc::requirements::evaluate(&b, options)?.resistances,
        ])
    })();
    let player = [before, &candidate].map(|model| {
        crate::skills::evaluate_snapshot_groups(model, catalog_root, Default::default())
            .into_iter()
            .filter(|report| report.actor == calc::damage::Actor::Player)
            .collect()
    });
    Ok(Some(Impact {
        player,
        resources: [
            calc::recovery::evaluate(&a, options),
            calc::recovery::evaluate(&b, options),
        ],
        resistances,
    }))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn one_slot_player_groups_use_shared_adapter_and_only_source_skills() {
        let root = catalog::default_release();
        let store = builds::Store::memory().unwrap();
        let base = store
            .create("Source", "Witch", "Infernalist", true)
            .unwrap();
        let change = store
            .gear_options(&base)
            .unwrap()
            .into_iter()
            .find(|f| f.stat == "wand_mod_all_spell_damage_+%_final")
            .unwrap();
        let rolled = store
            .set_roll(&base, &change.slot, &change.modifier, change.field, 52)
            .unwrap();
        let volcano = "Metadata/Items/Gems/SkillGemVolcano";
        let target = builds::gem_picker::Target {
            group: 0,
            socket: None,
        };
        let target_only = store.edit_gem(&rolled, target, Some(volcano), 20).unwrap();
        let left = base.model(calc::planned());
        let target_only = target_only.model(calc::planned());
        let normal = compare_slot(&left, &target_only, Slot::try_from("main").unwrap(), &root)
            .unwrap()
            .unwrap();
        let [before, after] = &normal.player;
        assert!(before.iter().chain(after).all(|r| r.group_id != volcano));
        let fissure = |reports: &[calc::damage::SkillReport]| {
            reports
                .iter()
                .find(|r| r.group_id == "Metadata/Items/Gem/SkillGemEntangle")
                .unwrap()
                .parts
                .iter()
                .find(|p| p.name == "Fissure")
                .unwrap()
                .dps
                .unwrap()
        };
        assert!(fissure(after) < fissure(before));
        let custom_source = store
            .create("Source volcano", "Witch", "Infernalist", true)
            .unwrap();
        let left_volcano = store
            .edit_gem(&custom_source, target, Some(volcano), 20)
            .unwrap()
            .model(calc::planned());
        let rolls_only = rolled.model(calc::planned());
        let custom = compare_slot(
            &left_volcano,
            &rolls_only,
            Slot::try_from("main").unwrap(),
            &root,
        )
        .unwrap()
        .unwrap();
        let [a, b] = custom.player;
        for side in [&a, &b] {
            assert!(side.iter().all(|r| r.name != "Entangle"));
            let report = side.iter().find(|r| r.group_id == volcano).unwrap();
            assert!(
                report
                    .parts
                    .iter()
                    .any(|p| p.name.contains("Eruption") && p.maximum > 0.)
            );
        }
        let mut invalid = rolls_only.clone();
        invalid["gems"][0]["lv"] = json!(1000);
        assert!(
            compare_slot(
                &left_volcano,
                &invalid,
                Slot::try_from("main").unwrap(),
                &root
            )
            .is_err()
        );
    }

    #[test]
    fn one_slot_resistance_comparison_keeps_caps_and_inputs_separate() {
        let base = calc::planned();
        let mut target = base.clone();
        let id = base["items"]
            .as_array()
            .unwrap()
            .iter()
            .find(|i| i["slot"] == "body")
            .unwrap()["id"]
            .clone();
        target["socket_projection"] = json!({"schema":1,"placements":[
            {"slot":"body","item":id,"augment":"Metadata/Items/SoulCores/RuneFireGreater"}
        ]});
        let root = catalog::default_release();
        let original = base.clone();
        let after = target.clone();
        let off = Slot::try_from("off").unwrap();
        assert!(compare_slot(&base, &target, off, &root).unwrap().is_none());
        let report = compare_slot(&base, &target, Slot::try_from("body").unwrap(), &root)
            .unwrap()
            .unwrap();
        let [a, b] = report.resistances.unwrap();
        assert_eq!(b[0].uncapped, a[0].uncapped.map(|x| x + 18));
        assert_eq!(b[0].effective, a[0].effective);
        assert_eq!(b[0].cap, a[0].cap);
        assert_eq!(b[1].uncapped, a[1].uncapped);
        let mut two = target.clone();
        let rune = two["socket_projection"]["placements"][0]["augment"].take();
        two["socket_projection"]["placements"][0]
            .as_object_mut()
            .unwrap()
            .remove("augment");
        two["socket_projection"]["placements"][0]["sockets"] = json!([rune, rune]);
        let both = compare_slot(&base, &two, Slot::try_from("body").unwrap(), &root)
            .unwrap()
            .unwrap();
        let [left, right] = both.resistances.unwrap();
        assert_eq!(right[0].uncapped, left[0].uncapped.map(|x| x + 36));
        assert_eq!(right[0].effective, left[0].effective);

        assert_eq!(base, original);
        assert_eq!(target, after);
        assert!(Slot::try_from("unknown").is_err());
    }
}
