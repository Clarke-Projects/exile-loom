//! Bounded route previews use the same validated graph and budget as GTK.
use passives::{Error, RouteGraph, RouteState};
use serde_json::{Value, json};
use std::path::Path;

pub fn preview(
    release: &Path,
    class: &str,
    ascendancy: &str,
    saved: &Value,
    target: &str,
) -> Result<Value, String> {
    let source = catalog::tree(release).map_err(|_| "The pinned passive tree is unavailable.")?;
    if !source.nodes.iter().any(|n| n.id == target) {
        return Ok(json!({"status":"unavailable","reason":"unknown_node"}));
    }
    let graph =
        RouteGraph::with_ascendancy(&source, class, ascendancy).map_err(|e| e.note().to_owned())?;
    let state =
        RouteState::from_json(saved).map_err(|_| "The saved passive route is not valid.")?;
    graph.validate(&state).map_err(|e| e.note().to_owned())?;
    if state.contains(target) {
        return Ok(json!({"status":"already_allocated","cost":0,"nodes":[]}));
    }
    let Some(budget) = state.main_budget() else {
        return Ok(json!({"status":"unavailable","reason":"missing_planning_budget"}));
    };
    let Some(route) = graph
        .shortest_route(&state, target)
        .map_err(|e| e.note().to_owned())?
    else {
        return Ok(json!({"status":"unavailable","reason":"unreachable_in_ordinary_route"}));
    };
    if route.nodes.len() > 64 {
        return Ok(json!({"status":"unavailable","reason":"route_exceeds_preview_bound"}));
    }
    let cost = graph.route_cost(&route);
    let next = match graph.apply_route(&state, &route) {
        Ok(next) => next,
        Err(e @ (Error::NoBudget | Error::Budget | Error::AscendancyBudget)) => {
            return Ok(json!({"status":"unaffordable","cost":cost,"limit":e.note()}));
        }
        Err(e) => {
            return Ok(
                json!({"status":"unavailable","reason":"route_not_verified","limit":e.note()}),
            );
        }
    };
    Ok(
        json!({"status":"preview","from":route.from,"nodes":route.nodes,
        "cost":cost, "main_used_before":state.allocated.len(), "main_used_after":next.allocated.len(),
        "ascendancy_used_before":graph.ascendancy_spent(&state),
        "ascendancy_used_after":graph.ascendancy_spent(&next), "main_budget":budget}),
    )
}
