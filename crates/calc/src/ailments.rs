//! Verified native Entangle freeze and chill modifiers. No target, ailment
//! threshold, proc uptime, Overgrowth, duration stack, or freeze success inferred.
use serde_json::Value;

#[derive(Debug)]
pub struct Report {
    pub freeze_increased: f64,
    pub freeze_more: f64,
    pub freeze_multiplier: f64,
    pub chill_duration_increased: f64,
    pub chill_magnitude_increased: f64,
    pub sources: Vec<String>,
}
pub fn entangle(b: &Value) -> Result<Report, &'static str> {
    if b.get("gem_overrides").is_some() {
        return Err("Freeze and chill calculations require the audited active gem setup.");
    }

    if b["catalog"] != "1.0.0.4"
        || b["character_class"] != "Witch"
        || b["ascendancy"] != "Infernalist"
    {
        return Err("Freeze preview requires the reviewed native Witch/Infernalist build.");
    }
    let seed = super::planned();
    let tree = b["tree"].as_array().ok_or("Missing passive tree")?;
    let equipment = crate::skill_system::GearContext::from_snapshot(b)?;
    let gear = equipment.wearer_rows();
    let pinned_items = seed["items"].as_array().ok_or("Missing pinned items")?;
    for (a, o) in gear.iter().zip(pinned_items) {
        if a["id"] != o["id"] || a["slot"] != o["slot"] || a["sockets"] != o["sockets"] {
            return Err("Unknown item or socket changes; freeze sources cannot be checked.");
        }
    }
    if gear.len() != pinned_items.len() {
        return Err("Missing pinned item slots.");
    }
    let g = b["gems"]
        .as_array()
        .ok_or("Missing skills")?
        .iter()
        .find(|x| x["name"] == "Entangle")
        .ok_or("This build has no player-cast Entangle.")?;
    let mut inc = 0.;
    let mut more = 1.;
    let mut duration = 0.;
    let mut magnitude = 0.;
    let mut sources = Vec::new();
    let mut seen = std::collections::BTreeSet::new();
    for n in tree {
        let id = n["id"].as_str().ok_or("Unusable passive ID.")?;
        if !seen.insert(id) {
            return Err("Duplicate passive.");
        }
        let name = n["name"].as_str().unwrap_or(id);
        for l in n["stats"]
            .as_array()
            .ok_or("Missing passive source.")?
            .iter()
            .filter_map(Value::as_str)
        {
            for (ending, value) in [
                ("Freeze Buildup", &mut inc),
                ("Chill Duration on Enemies", &mut duration),
                ("Magnitude of Chill you inflict", &mut magnitude),
            ] {
                if let Some(q) = super::increase(l, ending) {
                    *value += q;
                    sources.push(format!("{name}: {l}"));
                } else if l.trim().ends_with(ending)
                    && (l.contains("% more") || l.contains("% less"))
                {
                    return Err("An unsupported conditional freeze or chill passive is active.");
                }
            }
        }
    }
    for i in gear {
        for stat in i["stats"]
            .as_array()
            .ok_or("Missing exact item modifiers")?
        {
            let key = stat[0].as_str().ok_or("Item modifier has no exact ID.")?;
            if key.contains("freeze") || key.contains("chill") {
                return Err("An unaudited item freeze or chill modifier is in use.");
            }
        }
    }
    for s in g["links"].as_array().ok_or("Missing exact skill links")? {
        let stat = s["stat"].as_array().ok_or("Missing support effect text.")?;
        for l in stat.iter().filter_map(Value::as_str) {
            if l == "Supported Skills cause 50% more Freeze Buildup" && s["name"] == "Freeze" {
                more *= 1.5;
                sources.push(format!("Freeze support: {l}"));
            } else if l.contains("Freeze") || l.contains("Chill") {
                return Err("An unaudited freeze or chill support is in use.");
            }
        }
    }
    Ok(Report {
        freeze_increased: inc,
        freeze_more: (more - 1.) * 100.,
        freeze_multiplier: (1. + inc / 100.) * more,
        chill_duration_increased: duration,
        chill_magnitude_increased: magnitude,
        sources,
    })
}

#[cfg(test)]
mod tests {
    #[test]
    fn exact_shattering_and_freeze_source_stacks() {
        let mut b = crate::planned();
        let r = super::entangle(&b).unwrap();
        assert_eq!((r.freeze_increased, r.freeze_multiplier), (75., 2.625));
        assert_eq!(
            (r.chill_duration_increased, r.chill_magnitude_increased),
            (20., 20.)
        );
        b["tree"]
            .as_array_mut()
            .unwrap()
            .retain(|n| n["id"] != "48658");
        let p = super::entangle(&b).unwrap();
        assert_eq!((p.freeze_increased, p.freeze_multiplier), (45., 2.175));
        b["gems"][0]["links"][2]["stat"][0] =
            serde_json::json!("Supported Skills cannot cause Freeze Buildup");
        assert!(super::entangle(&b).is_err());
    }
}
