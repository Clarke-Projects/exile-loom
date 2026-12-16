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
    pub player: [calc::Report; 2],
    pub resources: [calc::recovery::ResourceReport; 2],
    pub resistances: Result<[[calc::requirements::Resistance; 4]; 2], &'static str>,
}

/// Compare one verified target item against the source build, retaining the
/// source tree, skill links and every other slot. These inputs are already
/// composed, not captures or arbitrary imported gear rows.
pub fn compare_slot(
    before: &Value,
    after: &Value,
    slot: Slot<'_>,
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
    Ok(Some(Impact {
        player: [calc::evaluate(&a)?, calc::evaluate(&b)?],
        resources: [
            calc::recovery::evaluate(&a, options)?,
            calc::recovery::evaluate(&b, options)?,
        ],
        resistances,
    }))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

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
        let original = base.clone();
        let after = target.clone();
        let off = Slot::try_from("off").unwrap();
        assert!(compare_slot(&base, &target, off).unwrap().is_none());
        let report = compare_slot(&base, &target, Slot::try_from("body").unwrap())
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
        let both = compare_slot(&base, &two, Slot::try_from("body").unwrap())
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
