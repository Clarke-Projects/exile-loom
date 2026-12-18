//! Bounded comparison of two exact saved planned equipment sets.
use crate::saved_reads;
use app_core::saved_calculation::SavedRevisions;
use builds::calculation_snapshot::{GearInput, GearRead};
use calc::skill_system::ActiveWeaponSet;
use serde_json::{Map, Value, json};
use std::path::Path;

pub fn schema() -> Value {
    let pin = saved_reads::schema(false)["expected"].clone();
    let side = json!({"type":"object","additionalProperties":false,
        "properties":{"build_id":{"type":"integer","minimum":0},"expected":pin},
        "required":["build_id","expected"]});
    json!({"from":side,"to":side,"weapon_set":{"type":"string","enum":["I","II"]}})
}
fn side<'a>(
    value: Option<&'a Value>,
    release: &Path,
) -> Result<(i64, &'a Map<String, Value>), String> {
    let side = value
        .and_then(Value::as_object)
        .filter(|m| m.len() == 2)
        .ok_or("Both sides need only build_id and expected pins.")?;
    let id = side
        .get("build_id")
        .and_then(Value::as_i64)
        .filter(|n| *n >= 0)
        .ok_or("Each side needs an explicit nonnegative build ID.")?;
    Ok((
        id,
        saved_reads::expected_pin(side.get("expected"), release)?,
    ))
}
fn actual(r: &GearInput, release: &Path) -> Result<Value, String> {
    saved_reads::pins(
        SavedRevisions {
            workspace: Some(r.workspace_rev),
            route: r.route_rev,
            campaign: r.campaign_rev,
        },
        release,
    )
}

pub fn compare(
    store: &builds::Store,
    release: &Path,
    args: &Map<String, Value>,
) -> Result<Value, String> {
    if args.len() != 3 {
        return Err("Supply only from, to, and weapon_set.".into());
    }
    let from = side(args.get("from"), release)?;
    let to = side(args.get("to"), release)?;
    if from.0 == to.0 {
        return Err("Choose two distinct saved builds.".into());
    }
    let (set, name) = match args.get("weapon_set").and_then(Value::as_str) {
        Some("I") => (ActiveWeaponSet::I, "I"),
        Some("II") => (ActiveWeaponSet::II, "II"),
        _ => return Err("Both sides must use the same explicit weapon set I or II.".into()),
    };
    catalog::verify(release).map_err(|_| "The pinned catalog could not be verified.")?;
    let [a, b] = store
        .planned_gear_snapshot_pair([from.0, to.0], release)
        .map_err(|_| "The selected planned equipment could not be read.")?;
    let (a, b) = match (a, b) {
        (GearRead::Unavailable(reason), _) => {
            return Ok(json!({"status":"unavailable","side":"from","reason":reason}));
        }
        (_, GearRead::Unavailable(reason)) => {
            return Ok(json!({"status":"unavailable","side":"to","reason":reason}));
        }
        (GearRead::Planned(a), GearRead::Planned(b)) => (a, b),
    };
    let (a_pin, b_pin) = (actual(&a, release)?, actual(&b, release)?);
    let stale: Vec<_> = [("from", &a_pin, from.1), ("to", &b_pin, to.1)]
        .iter()
        .filter_map(|(name, pin, expected)| (pin.as_object() != Some(*expected)).then_some(*name))
        .collect();
    if !stale.is_empty() {
        return Ok(
            json!({"status":"stale","sides":stale,"reason":"Re-read get_build for current calculation pins."}),
        );
    }
    let section =
        app_core::build_diff::compare_workspace_gear(&a.workspace, &b.workspace, release, set);
    let count = section.changes.len();
    let mut cut_fields = false;
    let mut clip = |s: String| {
        let short: String = s.chars().take(240).collect();
        cut_fields |= short.len() != s.len();
        short
    };
    let changes: Vec<_> = section.changes.into_iter().take(40).map(|d| json!({
        "slot":clip(d.row),"field":clip(d.field),"before":clip(d.before),"after":clip(d.after)
    })).collect();
    Ok(
        json!({"status":"compared","weapon_set":name,"scope":"planned equipment and shared slots, not captured gear or DPS",
        "from":{"build_id":from.0,"pins":a_pin},"to":{"build_id":to.0,"pins":b_pin},
        "change_count":count,"changes":changes,"truncated":cut_fields || count > 40}),
    )
}
