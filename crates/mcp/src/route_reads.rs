use crate::saved_reads;
use app_core::saved_calculation::SavedRevisions;
use builds::calculation_snapshot::RoutePreviewRead;
use serde_json::{Map, Value, json};
use std::path::Path;

pub fn schema() -> Value {
    json!({"build_id":{"type":"integer","minimum":0},
        "target_node_id":{"type":"string","pattern":"^[0-9]{1,10}$"},
        "expected":saved_reads::schema(false)["expected"]})
}
pub fn read(
    store: &builds::Store,
    release: &Path,
    args: &Map<String, Value>,
) -> Result<Value, String> {
    if args.len() != 3 {
        return Err("Supply only build_id, expected, and target_node_id.".into());
    }
    let id = args
        .get("build_id")
        .and_then(Value::as_i64)
        .filter(|n| *n >= 0)
        .ok_or("Select an explicit nonnegative saved build ID.")?;
    let goal = args
        .get("target_node_id")
        .and_then(Value::as_str)
        .filter(|s| !s.is_empty() && s.len() <= 10 && s.bytes().all(|b| b.is_ascii_digit()))
        .ok_or("Use an exact numeric passive ID, not a display name.")?;
    let expected = saved_reads::expected_pin(args.get("expected"), release)?;
    catalog::verify(release).map_err(|_| "The pinned catalog could not be verified.")?;
    let selected = store
        .route_preview_snapshot(id)
        .map_err(|_| "The selected route could not be checked.")?;
    let route = match selected {
        RoutePreviewRead::Saved(route) => route,
        RoutePreviewRead::Unavailable(reason) => {
            return Ok(json!({"status":"unavailable","reason":reason}));
        }
    };
    let pins = saved_reads::pins(
        SavedRevisions {
            workspace: route.workspace_rev,
            route: Some(route.route_rev),
            campaign: route.campaign_rev,
        },
        release,
    )?;
    if pins.as_object() != Some(expected) {
        return Ok(
            json!({"status":"stale","reason":"Re-read get_build for current calculation pins."}),
        );
    }
    let mut result = app_core::route_preview::preview(
        release,
        &route.class,
        &route.ascendancy,
        &route.route,
        goal,
    )?;
    result["target_node_id"] = json!(goal);
    result["build_id"] = json!(id);
    result["pins"] = pins;
    result["scope"] = json!("ordinary saved route preview; no allocation written");
    Ok(result)
}
