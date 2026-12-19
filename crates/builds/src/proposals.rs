//! Agent proposal inbox — the INTEGRATIONS.md §D proposal phase, v1.
//!
//! Safety model: an MCP agent never mutates a build. It submits a validated
//! proposal to this file-backed inbox; the owner approves or rejects each one
//! in the GTK app; only an approved proposal is applied, and applying
//! re-checks the pinned dataset, the expected revisions and every operation
//! against the pinned catalog and tree before anything is written. Unknown
//! values, unknown items, unknown nodes and stale revisions are refused with
//! a reason — never guessed, never silently zeroed.
//!
//! Storage: one JSON document per proposal in `<builds-db dir>/proposals-v1/`,
//! written atomically (temp file + rename). The database itself is only
//! touched by `apply` through the same revision-checked store paths within
//! one SQLite transaction. Build creation rolls back if either draft write
//! fails. A durable approved-ID receipt shares that transaction so a retry
//! can repair the file-backed inbox without applying the mutation again.

use std::{
    fs,
    path::{Path, PathBuf},
    time::{SystemTime, UNIX_EPOCH},
};

use serde_json::{Map, Value, json};

use crate::{Result, Store, drafts};
use catalog::{self, Module};
use loadout::Slot;
use passives::{RouteGraph, RouteState};

pub const SCHEMA: &str = "exile-loom-build-proposal-v1";
pub const KINDS: [&str; 2] = ["new_build", "edit_build"];
/// The v1 operation vocabulary. Gem-socket and crafting operations are
/// deliberately absent: gem editing is owned elsewhere and will be routed
/// through its own API in a later version instead of being duplicated here.
pub const OPS: [&str; 5] = [
    "equip",
    "allocate_passive",
    "set_level",
    "set_budget",
    "clear_equipment",
];
const MAX_OPS: usize = 64;
const MAX_NOTE: usize = 2_000;
const MAX_ITEM_ID: usize = 256;
const MAX_NODE_ID: usize = 64;
const MAX_NAME: usize = 64;
const MAX_CLIENT: usize = 128;
const MAX_BUDGET: u16 = 999;

/// The inbox directory that belongs to a builds database file.
pub fn inbox_dir(db: &Path) -> PathBuf {
    db.parent()
        .unwrap_or_else(|| Path::new("."))
        .join("proposals-v1")
}

fn now_secs() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

/// Days since 1970-01-01 -> (year, month, day); Howard Hinnant's civil
/// algorithm. No date dependency for one timestamp.
fn civil(z: i64) -> (i64, u32, u32) {
    let z = z + 719468;
    let era = if z >= 0 { z } else { z - 146096 } / 146097;
    let doe = (z - era * 146097) as u64;
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146096) / 365;
    let y = yoe as i64 + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = (doy - (153 * mp + 2) / 5 + 1) as u32;
    let m = if mp < 10 { mp + 3 } else { mp - 9 } as u32;
    (if m <= 2 { y + 1 } else { y }, m, d)
}

fn iso_utc(secs: u64) -> String {
    let (y, m, d) = civil((secs / 86400) as i64);
    let rem = secs % 86400;
    format!(
        "{y:04}-{m:02}-{d:02}T{:02}:{:02}:{:02}Z",
        rem / 3600,
        (rem % 3600) / 60,
        rem % 60
    )
}

fn now_iso() -> String {
    iso_utc(now_secs())
}

/// The slot vocabulary of the rule/tool layers: the exact keys the loadout
/// draft serialises. Kept in sync by `slot_keys_roundtrips_every_slot`.
fn slot_of(key: &str) -> Option<Slot> {
    Some(match key {
        "mainHand" => Slot::MainHand,
        "offHand" => Slot::OffHand,
        "helmet" => Slot::Helmet,
        "body" => Slot::Body,
        "gloves" => Slot::Gloves,
        "boots" => Slot::Boots,
        "belt" => Slot::Belt,
        "amulet" => Slot::Amulet,
        "ringLeft" => Slot::RingLeft,
        "ringRight" => Slot::RingRight,
        "lifeFlask" => Slot::LifeFlask,
        "manaFlask" => Slot::ManaFlask,
        "charm1" => Slot::Charm1,
        "charm2" => Slot::Charm2,
        "charm3" => Slot::Charm3,
        _ => return None,
    })
}

/// Every slot key the `equip`/`clear_equipment` operations accept.
pub fn slot_keys() -> Vec<&'static str> {
    Slot::ALL.into_iter().map(Slot::key).collect()
}

fn bounded_str(v: &Value, max: usize) -> Option<&str> {
    v.as_str()
        .map(str::trim)
        .filter(|s| !s.is_empty() && s.len() <= max && !s.chars().any(char::is_control))
}

fn str_field<'a>(m: &'a Map<String, Value>, key: &str, max: usize) -> Option<&'a str> {
    bounded_str(m.get(key)?, max)
}

fn ops_field(m: &Map<String, Value>) -> Result<&Vec<Value>> {
    let ops = m
        .get("ops")
        .and_then(Value::as_array)
        .ok_or("Missing \"ops\" array.")?;
    if ops.len() > MAX_OPS {
        return Err(format!(
            "A proposal carries at most {MAX_OPS} operations; this one has {}.",
            ops.len()
        )
        .into());
    }
    Ok(ops)
}

fn note_field(m: &Map<String, Value>) -> Result<Option<String>> {
    match m.get("note") {
        None | Some(Value::Null) => Ok(None),
        Some(v @ Value::String(_)) => {
            let s = bounded_str(v, MAX_NOTE)
                .ok_or("\"note\" must be 1..=2000 characters without control characters.")?;
            Ok(Some(s.to_owned()))
        }
        Some(_) => Err("\"note\" must be a string when present.".into()),
    }
}

/// Parse and canonicalise the raw tool arguments into a spec document.
/// `tool` selects the shape: `propose_build` (new build), `propose_build_edits`
/// (edit an existing build) or `validate_build` (either, discriminated by an
/// explicit `kind` field). Everything unrecognised is refused here — the
/// fail-closed rule, at the schema layer.
pub fn parse_spec(tool: &str, a: &Value) -> Result<Value> {
    let Some(a) = a.as_object() else {
        return Err("\"arguments\" must be a JSON object.".into());
    };
    for key in a.keys() {
        if !matches!(
            key.as_str(),
            "kind"
                | "name"
                | "class"
                | "ascendancy"
                | "copy_source"
                | "budget"
                | "build_id"
                | "expected"
                | "ops"
                | "note"
        ) {
            return Err(format!(
                "Unknown field \"{key}\"; the proposal schema accepts kind, name, class, ascendancy, copy_source, budget, build_id, expected, ops, note."
            )
            .into());
        }
    }
    let kind = match tool {
        "propose_build" => "new_build",
        "propose_build_edits" => "edit_build",
        "validate_build" => str_field(a, "kind", 16)
            .filter(|k| KINDS.contains(k))
            .ok_or("\"validate_build\" needs an explicit \"kind\": new_build or edit_build.")?,
        other => return Err(format!("Unknown proposal tool \"{other}\".").into()),
    };
    let mut spec = json!({"schema": SCHEMA, "kind": kind});
    match kind {
        "new_build" => {
            let name = str_field(a, "name", MAX_NAME)
                .ok_or("\"name\" is required (1..=64 characters, no control characters).")?;
            let class = str_field(a, "class", 32)
                .ok_or("\"class\" is required and must be one of the pinned classes.")?;
            let ascendancy = match a.get("ascendancy") {
                None | Some(Value::Null) => String::new(),
                Some(v) => bounded_str(v, 32)
                    .ok_or("\"ascendancy\" must be empty, null or a pinned ascendancy name.")?
                    .to_owned(),
            };
            let copy_source = match a.get("copy_source") {
                None | Some(Value::Null) => false,
                Some(v) => v
                    .as_bool()
                    .ok_or("\"copy_source\" must be a boolean when present.")?,
            };
            let budget = match a.get("budget") {
                None | Some(Value::Null) => None,
                Some(v) => {
                    let n = v
                        .as_u64()
                        .and_then(|n| u16::try_from(n).ok())
                        .filter(|n| *n <= MAX_BUDGET)
                        .ok_or("\"budget\" must be an integer in 0..=999 when present.")?;
                    Some(n)
                }
            };
            spec["build"] = json!({"name": name, "class": class, "ascendancy": ascendancy,
                "copy_source": copy_source, "budget": budget});
        }
        _ => {
            let build_id = a
                .get("build_id")
                .and_then(Value::as_i64)
                .filter(|n| *n >= 0)
                .ok_or("\"build_id\" is required and must be a non-negative integer.")?;
            let expected = a
                .get("expected")
                .and_then(Value::as_object)
                .ok_or("\"expected\" is required: {\"workspace_rev\": n, \"route_rev\": n}.")?;
            for key in expected.keys() {
                if key != "workspace_rev" && key != "route_rev" {
                    return Err(format!(
                        "Unknown field \"expected.{key}\"; expected carries workspace_rev and route_rev."
                    )
                    .into());
                }
            }
            let rev = |key: &str| -> Result<i64> {
                expected
                    .get(key)
                    .and_then(Value::as_i64)
                    .filter(|n| *n >= 0)
                    .ok_or_else(|| -> Box<dyn std::error::Error> {
                        format!("\"expected.{key}\" is required and must be a non-negative integer (read the current revision with get_build).").into()
                    })
            };
            spec["build_id"] = json!(build_id);
            spec["expected"] = json!({"workspace_rev": rev("workspace_rev")?,
                "route_rev": rev("route_rev")?});
        }
    }
    let mut ops = Vec::new();
    for op in ops_field(a)? {
        ops.push(parse_op(op)?);
    }
    spec["ops"] = Value::Array(ops);
    if let Some(note) = note_field(a)? {
        spec["note"] = json!(note);
    }
    Ok(spec)
}

fn parse_op(op: &Value) -> Result<Value> {
    let Some(op) = op.as_object() else {
        return Err("Every operation must be a JSON object.".into());
    };
    let name = str_field(op, "op", 32)
        .ok_or("Every operation needs an \"op\" name.")?
        .to_owned();
    if !OPS.contains(&name.as_str()) {
        return Err(format!(
            "Unknown operation \"{name}\"; v1 supports {}.",
            OPS.join(", ")
        )
        .into());
    }
    let allowed: &[&str] = match name.as_str() {
        "equip" => &["op", "slot", "item_id"],
        "allocate_passive" => &["op", "node_id"],
        "set_level" => &["op", "level"],
        "set_budget" => &["op", "points"],
        "clear_equipment" => &["op", "slot"],
        _ => &[],
    };
    for key in op.keys() {
        if !allowed.contains(&key.as_str()) {
            return Err(format!(
                "Unknown field \"{key}\" on operation \"{name}\"; it accepts {}.",
                allowed.join(", ")
            )
            .into());
        }
    }
    Ok(match name.as_str() {
        "equip" => {
            let slot = str_field(op, "slot", 16)
                .and_then(slot_of)
                .ok_or("\"equip\" needs a \"slot\" from the slot vocabulary.")?;
            let item_id = str_field(op, "item_id", MAX_ITEM_ID).ok_or(
                "\"equip\" needs an \"item_id\" — the exact catalog ID (catalog_lookup, mode \"id\" or \"name\" finds it).",
            )?;
            json!({"op": "equip", "slot": slot.key(), "item_id": item_id})
        }
        "allocate_passive" => {
            let node_id = str_field(op, "node_id", MAX_NODE_ID)
                .ok_or("\"allocate_passive\" needs a \"node_id\" from the pinned tree.")?;
            json!({"op": "allocate_passive", "node_id": node_id})
        }
        "set_level" => {
            let level = op
                .get("level")
                .and_then(Value::as_u64)
                .and_then(|n| u8::try_from(n).ok())
                .filter(|n| (1..=100).contains(n))
                .ok_or("\"set_level\" needs an integer \"level\" in 1..=100.")?;
            json!({"op": "set_level", "level": level})
        }
        "set_budget" => {
            let points = op
                .get("points")
                .and_then(Value::as_u64)
                .and_then(|n| u16::try_from(n).ok())
                .filter(|n| *n <= MAX_BUDGET)
                .ok_or("\"set_budget\" needs an integer \"points\" in 0..=999 (the planning point budget).")?;
            json!({"op": "set_budget", "points": points})
        }
        _ => {
            let slot = match op.get("slot") {
                None | Some(Value::Null) => None,
                Some(v) => {
                    let key = bounded_str(v, 16)
                        .ok_or("\"clear_equipment\" slot must be a known slot key.")?;
                    Some(slot_of(key).ok_or_else(|| format!("Unknown slot \"{key}\"."))?)
                }
            };
            match slot {
                Some(s) => json!({"op": "clear_equipment", "slot": s.key()}),
                None => json!({"op": "clear_equipment"}),
            }
        }
    })
}

fn workspace_op(op: &Value) -> bool {
    matches!(
        op["op"].as_str(),
        Some("equip" | "set_level" | "clear_equipment")
    )
}

fn replay_workspace(
    op: &Value,
    ws: &mut drafts::Workspace,
    cat: &drafts::Catalog<'_>,
) -> Result<()> {
    match op["op"].as_str() {
        Some("equip") => {
            let key = op["slot"].as_str().ok_or("Equipment slot is required.")?;
            let slot = slot_of(key).ok_or_else(|| format!("Unknown slot \"{key}\"."))?;
            let item = op["item_id"].as_str().ok_or("Exact item ID is required.")?;
            ws.equip_base(slot, Some(item), cat)
                .map_err(|e| format!("Item \"{item}\" does not fit slot \"{key}\": {e}.").into())
        }
        Some("clear_equipment") => {
            if let Some(key) = op["slot"].as_str() {
                let slot = slot_of(key).ok_or_else(|| format!("Unknown slot \"{key}\"."))?;
                ws.equip_base(slot, None, cat)?;
            } else {
                for slot in Slot::ALL {
                    ws.equip_base(slot, None, cat)?;
                }
            }
            Ok(())
        }
        Some("set_level") => {
            let level = op["level"]
                .as_u64()
                .and_then(|n| u8::try_from(n).ok())
                .filter(|n| (1..=100).contains(n))
                .ok_or("Level must be an integer in 1..=100.")?;
            ws.level = Some(level);
            Ok(())
        }
        _ => Err("Unknown workspace operation.".into()),
    }
}

/// Validate a canonical spec against the store, the pinned catalog and the
/// pinned tree. Pure: nothing is written. Errors refuse the proposal;
/// warnings are informational (shown to the owner at approval time).
pub fn validate(store: &Store, release: &Path, spec: &Value) -> (Vec<String>, Vec<String>) {
    let mut errors = Vec::new();
    let mut warnings = Vec::new();
    if spec.get("schema").and_then(Value::as_str) != Some(SCHEMA) {
        errors.push(format!("Unknown proposal schema; expected {SCHEMA}."));
        return (errors, warnings);
    }
    if let Some(dataset) = spec.get("dataset").and_then(Value::as_str)
        && dataset != catalog::DATASET
    {
        errors.push(format!(
            "This proposal was written for dataset \"{dataset}\"; the installed pinned dataset is \"{}\".",
            catalog::DATASET
        ));
    }
    if let Some(release_name) = spec.get("release").and_then(Value::as_str) {
        let current = release
            .file_name()
            .map(|n| n.to_string_lossy().to_string())
            .unwrap_or_default();
        if release_name != current {
            errors.push(format!(
                "This proposal was written for catalog release \"{release_name}\"; the active release is \"{current}\"."
            ));
        }
    }
    let kind = spec.get("kind").and_then(Value::as_str).unwrap_or_default();
    // Resolve the target build's class/ascendancy and current revisions.
    let (class, ascendancy, current_ws_rev, current_route_rev, target) = match kind {
        "new_build" => {
            let build = &spec["build"];
            let class = build["class"].as_str().unwrap_or_default().to_owned();
            let ascendancy = build["ascendancy"].as_str().unwrap_or_default().to_owned();
            if !crate::CLASSES_BY_NAME.contains_key(class.as_str()) {
                errors.push(format!(
                    "Unknown class \"{class}\"; the pinned classes are {}.",
                    crate::CLASSES_BY_NAME
                        .keys()
                        .cloned()
                        .collect::<Vec<_>>()
                        .join(", ")
                ));
            } else if !ascendancy.is_empty()
                && !crate::CLASSES_BY_NAME[&class]
                    .iter()
                    .any(|a| a == &ascendancy)
            {
                errors.push(format!(
                    "Unknown ascendancy \"{ascendancy}\" for class \"{class}\"."
                ));
            }
            (class, ascendancy, 0, 0, None)
        }
        "edit_build" => {
            let id = spec["build_id"].as_i64().unwrap_or(-1);
            match store.list().ok().and_then(|l| {
                l.into_iter()
                    .find(|b| b.id == id && !b.archived)
                    .map(|b| (b.class, b.ascendancy))
            }) {
                Some((class, asc)) => {
                    let ws = store.load_workspace(id, release).ok().flatten();
                    let route = store.load_route(id).ok().flatten();
                    (
                        class.clone(),
                        asc.clone(),
                        ws.as_ref().map(|(r, _)| *r).unwrap_or(0),
                        route.as_ref().map(|(r, _)| *r).unwrap_or(0),
                        Some((id, class.clone(), asc.clone())),
                    )
                }
                None => {
                    errors.push(format!(
                        "Build {id} does not exist (or is archived); re-read the build list with list_builds."
                    ));
                    (String::new(), String::new(), 0, 0, None)
                }
            }
        }
        _ => {
            errors.push(format!("Unknown proposal kind \"{kind}\"."));
            (String::new(), String::new(), 0, 0, None)
        }
    };
    if kind == "edit_build" && target.is_some() {
        let expected = &spec["expected"];
        let want_ws = expected["workspace_rev"].as_i64().unwrap_or(-1);
        let want_route = expected["route_rev"].as_i64().unwrap_or(-1);
        if want_ws != current_ws_rev {
            errors.push(format!(
                "Workspace revision is {current_ws_rev}, but the proposal expects {want_ws} — the build changed since; re-read it with get_build and re-propose."
            ));
        }
        if want_route != current_route_rev {
            errors.push(format!(
                "Route revision is {current_route_rev}, but the proposal expects {want_route} — the tree changed since; re-read it with get_build and re-propose."
            ));
        }
    }
    // Operation checks, simulated in order so later operations see earlier effects.
    let tree = catalog::tree(release);
    let graph = tree.as_ref().ok().and_then(|tree| {
        RouteGraph::with_ascendancy(tree, &class, &ascendancy)
            .map_err(|e| e.note().to_owned())
            .ok()
    });
    if !class.is_empty() && tree.is_err() {
        errors.push(format!(
            "The pinned tree could not be loaded: {}",
            tree.as_ref()
                .err()
                .map(|e| e.to_string())
                .unwrap_or_default()
        ));
    }
    let mut state = match kind {
        "edit_build" => store
            .load_route(spec["build_id"].as_i64().unwrap_or(-1))
            .ok()
            .flatten()
            .and_then(|(_, v)| RouteState::from_json(&v).ok())
            .unwrap_or_default(),
        _ => RouteState {
            budget: spec["build"]["budget"]
                .as_u64()
                .and_then(|n| u16::try_from(n).ok()),
            ..Default::default()
        },
    };
    let cat = drafts::Catalog::new(release);
    let ops = spec["ops"].as_array();
    let mut ws = drafts::Workspace::default();
    if let Some((id, _, _)) = &target
        && ops.is_some_and(|ops| ops.iter().any(workspace_op))
    {
        match store.load_workspace(*id, release) {
            Ok(Some((_, working))) => ws = working,
            Ok(None) => {}
            Err(e) => errors.push(format!("The current workspace could not be checked: {e}.")),
        }
    }
    for op in ops.into_iter().flatten() {
        if let Err(e) = parse_op(op) {
            errors.push(e.to_string());
            continue;
        }
        let name = op["op"].as_str().unwrap_or_default();
        match name {
            "equip" | "clear_equipment" | "set_level" => {
                if name == "equip" {
                    let item_id = op["item_id"].as_str().unwrap_or_default();
                    if ![Module::Bases, Module::Uniques].iter().any(|m| {
                        catalog::exact(release, *m, item_id)
                            .ok()
                            .flatten()
                            .is_some()
                    }) {
                        errors.push(format!(
                            "Item \"{item_id}\" is not in the pinned bases/uniques catalog; find the exact ID with catalog_lookup."
                        ));
                        continue;
                    }
                }
                if let Err(e) = replay_workspace(op, &mut ws, &cat) {
                    errors.push(e.to_string());
                }
            }
            "allocate_passive" => {
                let node_id = op["node_id"].as_str().unwrap_or_default();
                let Some(graph) = &graph else {
                    errors.push(format!(
                        "Passive \"{node_id}\" cannot be validated: the pinned tree or the class graph for \"{class}\" / \"{ascendancy}\" did not load."
                    ));
                    continue;
                };
                if state.main_budget().is_none() {
                    errors.push(format!(
                        "Passive \"{node_id}\": a planning budget is required — a new build has no budget until one is stated (a set_budget operation, or \"budget\" on the proposal). Points are never guessed."
                    ));
                    continue;
                }
                match graph.toggle(&state, node_id) {
                    Ok(next) => state = next,
                    Err(e) => errors.push(format!("Passive \"{node_id}\": {}", e.note())),
                }
            }
            "set_budget" => {
                if let Some(points) = op["points"].as_u64().and_then(|n| u16::try_from(n).ok()) {
                    state.budget = Some(points);
                }
            }
            _ => errors.push(format!("Unknown operation \"{name}\".")),
        }
    }
    if kind == "new_build"
        && spec["ops"]
            .as_array()
            .is_some_and(|ops| ops.iter().any(|o| o["op"] == "allocate_passive"))
        && state.main_budget().is_none()
    {
        warnings.push(
            "Passive allocations on a new build were not budget-validated; state a planning budget (set_budget or \"budget\") if you want the points checked.".into(),
        );
    }
    (errors, warnings)
}

fn write_atomic(dir: &Path, id: &str, doc: &Value) -> Result<()> {
    fs::create_dir_all(dir)?;
    let final_path = dir.join(format!("{id}.json"));
    let tmp = dir.join(format!(".{id}.tmp"));
    let text = serde_json::to_string_pretty(doc)?;
    fs::write(&tmp, text)?;
    fs::rename(&tmp, &final_path)?;
    Ok(())
}

fn read_doc(dir: &Path, id: &str) -> Result<Option<Value>> {
    if !id
        .chars()
        .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-' || c == '_')
        || id.is_empty()
        || id.len() > 96
    {
        return Err(format!("Unknown proposal ID \"{id}\".").into());
    }
    let path = dir.join(format!("{id}.json"));
    if !path.exists() {
        return Ok(None);
    }
    let text = fs::read_to_string(&path)?;
    Ok(Some(serde_json::from_str(&text)?))
}

/// Validate and store a proposal. Invalid specs are refused here — the agent
/// gets the reasons immediately; only valid proposals enter the inbox.
pub fn submit(
    store: &Store,
    db: &Path,
    release: &Path,
    spec: &Value,
    client: &str,
) -> Result<Value> {
    let client = client
        .trim()
        .chars()
        .filter(|c| !c.is_control())
        .take(MAX_CLIENT)
        .collect::<String>();
    if client.is_empty() {
        return Err("A client name is required (MCP clientInfo.name).".into());
    }
    let (errors, warnings) = validate(store, release, spec);
    if !errors.is_empty() {
        return Err(format!("Proposal refused: {}", errors.join(" ")).into());
    }
    let mut doc = spec.clone();
    let secs = now_secs();
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.subsec_nanos())
        .unwrap_or(0);
    let mut id = format!("p-{secs}-{nanos:09}");
    let dir = inbox_dir(db);
    for _ in 0..64 {
        if read_doc(&dir, &id)?.is_none() {
            break;
        }
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.subsec_nanos())
            .unwrap_or(0);
        id = format!("p-{secs}-{nanos:09}");
    }
    doc["id"] = json!(id);
    doc["created_at"] = json!(iso_utc(secs));
    doc["client"] = json!(client);
    doc["status"] = json!("pending");
    doc["decided_at"] = json!(null);
    doc["decision_note"] = json!(null);
    doc["dataset"] = json!(catalog::DATASET);
    doc["release"] = json!(
        release
            .file_name()
            .map(|n| n.to_string_lossy().to_string())
            .unwrap_or_default()
    );
    doc["validation"] = json!({"errors": [], "warnings": warnings});
    write_atomic(&dir, &id, &doc)?;
    Ok(doc)
}

/// List proposals, optionally filtered by status. Malformed files are skipped
/// and reported, so one corrupt document never hides the rest of the inbox.
pub fn list(dir: &Path, status: Option<&str>) -> Result<(Vec<Value>, Vec<String>)> {
    let mut out = Vec::new();
    let mut skipped = Vec::new();
    let entries = match fs::read_dir(dir) {
        Ok(entries) => entries,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok((out, skipped)),
        Err(e) => return Err(e.into()),
    };
    let mut paths: Vec<PathBuf> = entries
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.extension().is_some_and(|x| x == "json"))
        .collect();
    paths.sort();
    for path in paths {
        let Some(name) = path.file_stem().and_then(|s| s.to_str()).map(str::to_owned) else {
            continue;
        };
        match read_doc(dir, &name) {
            Ok(Some(doc)) => {
                if status.is_none_or(|s| doc["status"].as_str() == Some(s)) {
                    out.push(doc);
                }
            }
            _ => skipped.push(name),
        }
    }
    Ok((out, skipped))
}

pub fn get(dir: &Path, id: &str) -> Result<Option<Value>> {
    read_doc(dir, id)
}

/// Report the committed status even when a crash interrupted the inbox update.
pub fn get_with_receipt(store: &Store, dir: &Path, id: &str) -> Result<Option<Value>> {
    let Some(mut doc) = get(dir, id)? else {
        return Ok(None);
    };
    if doc["status"] == "approved"
        && matches!(doc["kind"].as_str(), Some("new_build" | "edit_build"))
    {
        let has_table: bool = store.db.query_row(
            "SELECT EXISTS(SELECT 1 FROM sqlite_schema WHERE type='table' AND name='applied_build_proposals')",
            [], |r| r.get(0),
        )?;
        if has_table && let Some(receipt) = applied_receipt(&store.db, id)? {
            doc["status"] = json!("applied");
            doc["applied"] = receipt;
        }
    }
    Ok(Some(doc))
}

/// The owner's decision. Only a pending proposal can be decided; the outcome
/// and an optional note are recorded verbatim.
pub fn decide(dir: &Path, id: &str, approve: bool, note: Option<&str>) -> Result<Value> {
    let Some(mut doc) = read_doc(dir, id)? else {
        return Err(format!("Proposal \"{id}\" does not exist.").into());
    };
    let status = doc["status"].as_str().unwrap_or_default();
    if status != "pending" {
        return Err(format!(
            "Proposal \"{id}\" is already {status}; only pending proposals can be decided."
        )
        .into());
    }
    doc["status"] = json!(if approve { "approved" } else { "rejected" });
    doc["decided_at"] = json!(now_iso());
    doc["decision_note"] = json!(note);
    write_atomic(dir, id, &doc)?;
    Ok(doc)
}

/// Apply an approved proposal through the owned, revision-checked store
/// paths. Every check that ran at proposal time runs again here; a stale
/// revision, a dataset change or an invalid operation fails the proposal and
/// records the exact reason — the build is left untouched unless every write
/// succeeded.
pub fn apply(store: &Store, db: &Path, release: &Path, id: &str) -> Result<Value> {
    apply_with_projection(store, db, release, id, write_atomic)
}

fn apply_with_projection(
    store: &Store,
    db: &Path,
    release: &Path,
    id: &str,
    persist_applied: impl FnOnce(&Path, &str, &Value) -> Result<()>,
) -> Result<Value> {
    let dir = inbox_dir(db);
    let Some(mut doc) = read_doc(&dir, id)? else {
        return Err(format!("Proposal \"{id}\" does not exist.").into());
    };
    let status = doc["status"].as_str().unwrap_or_default().to_owned();
    if status != "approved" {
        return Err(
            format!("Only an approved proposal can be applied; \"{id}\" is {status}.").into(),
        );
    }
    let fail = |doc: &mut Value, reason: String| -> Result<Value> {
        doc["status"] = json!("failed");
        doc["decided_at"] = json!(now_iso());
        doc["decision_note"] = json!(reason);
        let _ = write_atomic(&dir, id, doc);
        Err(reason.into())
    };
    let tx =
        rusqlite::Transaction::new_unchecked(&store.db, rusqlite::TransactionBehavior::Immediate)?;
    // Check an approved ID under the same writer lock as all database writes.
    // The pinned ID is not a request-wide dedupe key; separate submissions
    // receive separate IDs.
    let applied = apply_approved_once(store, &tx, release, id, &doc);
    let summary = match applied {
        Ok(summary) => {
            tx.commit()?;
            summary
        }
        Err(e) => {
            tx.rollback()?;
            return fail(
                &mut doc,
                format!("Apply refused; no build changes committed: {e}"),
            );
        }
    };
    doc["status"] = json!("applied");
    doc["decided_at"] = json!(now_iso());
    doc["applied"] = summary.clone();
    // The change and its receipt are already durable in the same commit.
    // The inbox JSON is a projection; failure here cannot undo the build
    // and must not be reported as a failed mutation. Readers can use the
    // receipt and retrying an approved ID repairs the projection only.
    let _ = persist_applied(&dir, id, &doc);
    Ok(summary)
}

fn applied_receipt(db: &rusqlite::Connection, id: &str) -> Result<Option<Value>> {
    use rusqlite::OptionalExtension;
    let summary: Option<String> = db
        .query_row(
            "SELECT summary FROM applied_build_proposals WHERE proposal_id=?1",
            [id],
            |r| r.get(0),
        )
        .optional()?;
    summary
        .map(|data| Ok(serde_json::from_str(&data)?))
        .transpose()
}

fn apply_approved_once(
    store: &Store,
    tx: &rusqlite::Transaction<'_>,
    release: &Path,
    id: &str,
    doc: &Value,
) -> Result<Value> {
    // Additive and lazy: no owner DB migration from merely opening the app,
    // and older releases can still open this database schema.
    tx.execute_batch(
        "CREATE TABLE IF NOT EXISTS applied_build_proposals (
            proposal_id TEXT PRIMARY KEY NOT NULL,
            summary TEXT NOT NULL
        )",
    )?;
    if let Some(receipt) = applied_receipt(tx, id)? {
        return Ok(receipt);
    }
    let summary = apply_in_transaction(store, tx, release, doc)?;
    tx.execute(
        "INSERT INTO applied_build_proposals(proposal_id,summary) VALUES(?1,?2)",
        rusqlite::params![id, summary.to_string()],
    )?;
    Ok(summary)
}

fn apply_in_transaction(
    store: &Store,
    tx: &rusqlite::Transaction<'_>,
    release: &Path,
    doc: &Value,
) -> Result<Value> {
    let (errors, _) = validate(store, release, doc);
    if !errors.is_empty() {
        return Err(errors.join(" ").into());
    }
    let kind = doc["kind"].as_str().unwrap_or_default();
    let cat = drafts::Catalog::new(release);
    let ws_ops: Vec<_> = doc["ops"]
        .as_array()
        .into_iter()
        .flatten()
        .filter(|op| workspace_op(op))
        .collect();
    let route_ops: Vec<&Value> = doc["ops"]
        .as_array()
        .into_iter()
        .flatten()
        .filter(|o| {
            matches!(
                o["op"].as_str(),
                Some("allocate_passive") | Some("set_budget")
            )
        })
        .collect();
    let (build, expected_ws) = if kind == "new_build" {
        let b = doc["build"].clone();
        let payload = if b["copy_source"] == true {
            Some(crate::current_plan_payload()?)
        } else {
            None
        };
        let build = Store::insert_on(
            tx,
            b["name"].as_str().unwrap_or_default(),
            b["class"].as_str().unwrap_or_default(),
            b["ascendancy"].as_str().unwrap_or_default(),
            payload,
        )?;
        (build, 0)
    } else {
        let id = doc["build_id"].as_i64().unwrap_or(-1);
        let build = store
            .list()?
            .into_iter()
            .find(|b| b.id == id && !b.archived)
            .ok_or("The target build vanished or was archived; the proposal was not applied.")?;
        (
            build,
            doc["expected"]["workspace_rev"].as_i64().unwrap_or(0),
        )
    };
    let mut summary = json!({"build_id": build.id, "build_name": build.name});
    let ws_pending = if ws_ops.is_empty() {
        None
    } else {
        let mut ws = store
            .load_workspace(build.id, release)?
            .map(|(_, w)| w)
            .unwrap_or_default();
        for op in ws_ops {
            replay_workspace(op, &mut ws, &cat)?;
        }
        Some(ws)
    };
    let mut route_pending = None;
    if !route_ops.is_empty() {
        let expected_route = if kind == "new_build" {
            0
        } else {
            doc["expected"]["route_rev"].as_i64().unwrap_or(0)
        };
        let mut state = store
            .load_route(build.id)?
            .and_then(|(_, v)| RouteState::from_json(&v).ok())
            .unwrap_or_default();
        if kind == "new_build" {
            state.budget = doc["build"]["budget"]
                .as_u64()
                .and_then(|n| u16::try_from(n).ok());
        }
        let tree = catalog::tree(release)?;
        let graph = RouteGraph::with_ascendancy(&tree, &build.class, &build.ascendancy)
            .map_err(|e| e.note().to_owned())?;
        for op in &route_ops {
            match op["op"].as_str().unwrap_or_default() {
                "set_budget" => {
                    state.budget = op["points"].as_u64().and_then(|n| u16::try_from(n).ok());
                }
                "allocate_passive" => {
                    if state.main_budget().is_none() {
                        return Err("A planning budget is required for allocations.".into());
                    }
                    state = graph
                        .toggle(&state, op["node_id"].as_str().unwrap_or_default())
                        .map_err(|e| e.note().to_owned())?;
                }
                _ => {}
            }
        }
        route_pending = Some((state.to_json(), expected_route));
    }
    if ws_pending.is_some() || route_pending.is_some() {
        let (ws_rev, route_rev) = store.save_build_edit_on(
            tx,
            build.id,
            ws_pending.as_ref().map(|w| (w, expected_ws)),
            route_pending.as_ref().map(|(r, e)| (r, *e)),
            release,
        )?;
        if let Some(rev) = ws_rev {
            summary["workspace_rev"] = json!(rev);
        }
        if let Some(rev) = route_rev {
            summary["route_rev"] = json!(rev);
        }
    }
    Ok(summary)
}

/// A compact, honest summary of one build for the MCP read tools: current
/// revisions, level, equipped base IDs and route counts. Read-only.
pub fn build_summary(
    store: &Store,
    release: &Path,
    build: &crate::Build,
    active: i64,
) -> std::result::Result<Value, String> {
    let mut equipment = Map::new();
    let (workspace_rev, level) = match store
        .load_workspace(build.id, release)
        .map_err(|e| e.to_string())?
    {
        Some((rev, ws)) => {
            for slot in Slot::ALL {
                if let Some(id) = ws.loadout.equipped(slot) {
                    equipment.insert(slot.key().to_owned(), json!(id));
                }
            }
            (json!(rev), json!(ws.level))
        }
        None => (json!(0), Value::Null),
    };
    let route = match store.load_route(build.id).map_err(|e| e.to_string())? {
        Some((rev, v)) => {
            let state = RouteState::from_json(&v)?;
            json!({"rev": rev, "allocated": state.allocated.len(),
                "ascendancy": state.ascendancy.len(), "marks": state.marks.len(),
                "budget": state.budget})
        }
        None => json!({"rev": 0, "allocated": 0, "ascendancy": 0, "marks": 0, "budget": null}),
    };
    Ok(
        json!({"id": build.id, "name": build.name, "class": build.class,
        "ascendancy": build.ascendancy, "active": build.id == active,
        "snapshot": build.snapshot, "archived": build.archived,
        "workspace_rev": workspace_rev, "level": level,
        "equipment": equipment, "route": route}),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_store(name: &str) -> (Store, PathBuf) {
        let dir = std::env::temp_dir().join(format!(
            "exile-loom-proposals-{name}-{}-{:09}",
            std::process::id(),
            now_secs() as u32
        ));
        fs::create_dir_all(&dir).unwrap();
        let db = dir.join("builds-v1.sqlite");
        let store = Store::open(&db).unwrap();
        (store, db)
    }

    fn release() -> PathBuf {
        catalog::default_release()
    }

    fn base_id() -> String {
        // A real pinned base ID; the Codex capture verified this record.
        let id = "Metadata/Items/Weapons/OneHandWeapons/Wands/FourWand2";
        assert!(
            catalog::exact(&release(), Module::Bases, id)
                .unwrap()
                .is_some()
        );
        id.to_owned()
    }

    fn frontier_node() -> String {
        let tree = catalog::tree(&release()).unwrap();
        let g = RouteGraph::with_ascendancy(&tree, "Witch", "Infernalist").unwrap();
        g.allocatable_frontier(&RouteState::default())
            .first()
            .cloned()
            .expect("the tree has an allocatable frontier")
    }

    fn spec_new(ops: Value) -> Value {
        json!({"schema": SCHEMA, "kind": "new_build",
            "build": {"name": "Agent Test", "class": "Witch", "ascendancy": "Infernalist",
                "copy_source": false, "budget": null},
            "ops": ops})
    }

    #[test]
    fn dry_run_checks_combined_gear_and_cannot_create_failed_shell() {
        let (store, db) = temp_store("impossible-hands");
        let release = release();
        let spec = spec_new(json!([
            {"op":"equip","slot":"mainHand","item_id":"Metadata/Items/Weapons/TwoHandWeapons/Bows/FourBow2"},
            {"op":"equip","slot":"offHand","item_id":"Metadata/Items/Weapons/OneHandWeapons/Sceptres/FourSceptre1"}
        ]));
        let errors = validate(&store, &release, &spec).0.join(" ");
        assert!(errors.contains("two-handed weapon"), "{errors}");
        assert!(submit(&store, &db, &release, &spec, "gear-conflict").is_err());
        assert!(!store.list().unwrap().iter().any(|b| b.name == "Agent Test"));
        fs::remove_dir_all(db.parent().unwrap()).unwrap();
    }

    #[test]
    fn native_planned_gems_use_the_existing_revision_checked_workspace_transaction() {
        let (store, db) = temp_store("v11-planned-gem-fixture");
        let release = release();
        let cat = drafts::Catalog::new(&release);
        let build = store.create("Gem fixture", "Ranger", "", false).unwrap();
        let other = store.create("Gem fixture", "Ranger", "", false).unwrap();
        let mut next = drafts::Workspace::default();
        const ENTANGLE: &str = "Metadata/Items/Gem/SkillGemEntangle";
        const PLUNGE: &str = "Metadata/Items/Gems/SkillGemBladePlunge";
        const HEFT: &str = "Metadata/Items/Gem/SupportGemHeft";

        next.place_skill(0, ENTANGLE, &cat).unwrap();
        next.set_planned_gem_level(0, Some(5), &cat).unwrap();
        next.loadout = next.loadout.add_support(0, HEFT, &cat).unwrap();
        assert!(
            !next
                .loadout
                .validate(&cat)
                .unwrap()
                .iter()
                .any(|d| d.group == 0 && d.support == HEFT)
        );
        assert!(next.place_skill(1, ENTANGLE, &cat).is_err());
        assert!(next.loadout.add_support(0, HEFT, &cat).is_err());
        next.place_skill(1, PLUNGE, &cat).unwrap();
        assert_eq!(next.loadout.groups()[1].level(), Some(5));
        assert!(next.set_planned_gem_level(1, Some(4), &cat).is_err());

        let write = |expected| {
            let tx = rusqlite::Transaction::new_unchecked(
                &store.db,
                rusqlite::TransactionBehavior::Immediate,
            )
            .unwrap();
            let saved =
                store.save_build_edit_on(&tx, build.id, Some((&next, expected)), None, &release)?;
            tx.commit()?;
            Ok::<_, Box<dyn std::error::Error>>(saved)
        };
        assert_eq!(write(0).unwrap(), (Some(1), None));
        assert!(write(0).is_err());
        drop(store);

        let reopened = Store::open(&db).unwrap();
        let (rev, saved) = reopened
            .load_workspace(build.id, &release)
            .unwrap()
            .unwrap();
        assert_eq!(rev, 1);
        assert_eq!(saved.to_json(), next.to_json());
        assert!(reopened.load_route(build.id).unwrap().is_none());
        assert!(
            reopened
                .load_workspace(other.id, &release)
                .unwrap()
                .is_none()
        );
        drop(reopened);
        fs::remove_dir_all(db.parent().unwrap()).unwrap();
    }

    #[test]
    fn late_route_failure_rolls_back_mixed_edit_and_new_build() {
        let (store, db) = temp_store("late-route-write");
        let release = release();
        let original = store
            .create("Existing Build", "Witch", "Infernalist", false)
            .unwrap();
        let mut baseline = drafts::Workspace::default();
        baseline
            .equip_base(
                Slot::MainHand,
                Some(&base_id()),
                &drafts::Catalog::new(&release),
            )
            .unwrap();
        store
            .save_workspace(original.id, 0, &baseline, &release)
            .unwrap();
        let ops = json!([
            {"op":"set_level","level":65},
            {"op":"equip","slot":"mainHand","item_id":base_id()},
            {"op":"set_budget","points":60},
            {"op":"allocate_passive","node_id":frontier_node()}
        ]);
        let mut clear_then_fail = ops.clone();
        clear_then_fail[1] = json!({"op":"clear_equipment","slot":"mainHand"});
        let existing = parse_spec(
            "propose_build_edits",
            &json!({
                "build_id": original.id, "expected": {"workspace_rev":1,"route_rev":0}, "ops": clear_then_fail
            }),
        )
        .unwrap();
        let new = spec_new(ops);
        for spec in [existing, new] {
            let item = submit(&store, &db, &release, &spec, "rollback").unwrap();
            let id = item["id"].as_str().unwrap();
            decide(&inbox_dir(&db), id, true, None).unwrap();
            store
                .db
                .execute_batch(
                    "CREATE TEMP TRIGGER reject_route BEFORE INSERT ON route_drafts
                 BEGIN SELECT RAISE(ABORT, 'fixture: route write failed'); END;",
                )
                .unwrap();
            let err = apply(&store, &db, &release, id).unwrap_err().to_string();
            assert!(err.contains("fixture: route write failed"), "{err}");
            let (rev, kept) = store
                .load_workspace(original.id, &release)
                .unwrap()
                .unwrap();
            assert_eq!(rev, 1);
            assert_eq!(kept.to_json(), baseline.to_json());
            assert!(store.load_route(original.id).unwrap().is_none());
            assert!(!store.list().unwrap().iter().any(|b| b.name == "Agent Test"));
            assert_eq!(
                get(&inbox_dir(&db), id).unwrap().unwrap()["status"],
                "failed"
            );
            store.db.execute_batch("DROP TRIGGER reject_route").unwrap();
        }
        fs::remove_dir_all(db.parent().unwrap()).unwrap();
    }

    #[test]
    fn approved_id_replays_after_database_commit_without_a_second_write() {
        let (store, db) = temp_store("receipt-replay");
        let release = release();
        let spec = spec_new(json!([
            {"op":"set_level","level":65},
            {"op":"set_budget","points":60},
            {"op":"allocate_passive","node_id":frontier_node()}
        ]));
        let queued = submit(&store, &db, &release, &spec, "receipt").unwrap();
        let id = queued["id"].as_str().unwrap();
        assert!(apply(&store, &db, &release, id).is_err());
        let approved = decide(&inbox_dir(&db), id, true, None).unwrap();
        // Simulate process stop after the SQLite commit and before the inbox
        // JSON can record "applied".
        let tx = rusqlite::Transaction::new_unchecked(
            &store.db,
            rusqlite::TransactionBehavior::Immediate,
        )
        .unwrap();
        let first = apply_approved_once(&store, &tx, &release, id, &approved).unwrap();
        tx.commit().unwrap();
        drop(store);
        let reopened = Store::open(&db).unwrap();
        assert_eq!(
            get(&inbox_dir(&db), id).unwrap().unwrap()["status"],
            "approved"
        );
        let visible = get_with_receipt(&reopened, &inbox_dir(&db), id)
            .unwrap()
            .unwrap();
        assert_eq!(visible["status"], "applied");
        assert_eq!(visible["applied"], first);
        assert_eq!(
            get(&inbox_dir(&db), id).unwrap().unwrap()["status"],
            "approved"
        );
        assert_eq!(apply(&reopened, &db, &release, id).unwrap(), first);
        assert!(apply(&reopened, &db, &release, id).is_err());
        assert_eq!(
            get(&inbox_dir(&db), id).unwrap().unwrap()["status"],
            "applied"
        );
        let id = first["build_id"].as_i64().unwrap();
        assert_eq!(
            reopened
                .list()
                .unwrap()
                .iter()
                .filter(|b| b.name == "Agent Test")
                .count(),
            1
        );
        assert_eq!(reopened.load_workspace(id, &release).unwrap().unwrap().0, 1);
        assert_eq!(reopened.load_route(id).unwrap().unwrap().0, 1);
        fs::remove_dir_all(db.parent().unwrap()).unwrap();
    }

    #[test]
    fn inbox_projection_failure_reports_committed_new_build_and_repairs_only_once() {
        let (store, db) = temp_store("receipt-projection-failure");
        let release = release();
        let spec = spec_new(json!([{"op":"set_level","level":65}]));
        let queued = submit(&store, &db, &release, &spec, "receipt").unwrap();
        let id = queued["id"].as_str().unwrap();
        let dir = inbox_dir(&db);
        decide(&dir, id, true, None).unwrap();
        let summary = apply_with_projection(&store, &db, &release, id, |_, _, _| {
            Err("fixture: inbox projection could not be written".into())
        })
        .unwrap();
        assert_eq!(get(&dir, id).unwrap().unwrap()["status"], "approved");
        let visible = get_with_receipt(&store, &dir, id).unwrap().unwrap();
        assert_eq!(visible["status"], "applied");
        assert_eq!(visible["applied"], summary);
        assert_eq!(apply(&store, &db, &release, id).unwrap(), summary);
        assert_eq!(get(&dir, id).unwrap().unwrap()["status"], "applied");
        assert_eq!(
            store
                .list()
                .unwrap()
                .iter()
                .filter(|b| b.name == "Agent Test")
                .count(),
            1
        );
        fs::remove_dir_all(db.parent().unwrap()).unwrap();
    }

    #[test]
    fn edit_validation_uses_current_hands_and_can_clear_before_equipping() {
        let (store, db) = temp_store("current-hands");
        let release = release();
        let target = store.create("Hands", "Witch", "", false).unwrap();
        let cat = drafts::Catalog::new(&release);
        let bow = "Metadata/Items/Weapons/TwoHandWeapons/Bows/FourBow2";
        let sc = "Metadata/Items/Weapons/OneHandWeapons/Sceptres/FourSceptre1";
        let mut ws = drafts::Workspace::default();
        ws.equip_base(Slot::OffHand, Some(sc), &cat).unwrap();
        store.save_workspace(target.id, 0, &ws, &release).unwrap();
        let edit =
            |ops| {
                parse_spec("propose_build_edits", &json!({
            "build_id":target.id, "expected":{"workspace_rev":1,"route_rev":0}, "ops":ops
        })).unwrap()
            };
        let equip = json!({"op":"equip","slot":"mainHand","item_id":bow});
        let bad = edit(json!([{"op":"set_level","level":65},equip]));
        assert!(!validate(&store, &release, &bad).0.is_empty());
        assert!(submit(&store, &db, &release, &bad, "invalid-edit").is_err());
        assert_eq!(
            store
                .load_workspace(target.id, &release)
                .unwrap()
                .unwrap()
                .1
                .to_json(),
            ws.to_json()
        );
        let good = edit(json!([{"op":"clear_equipment","slot":"offHand"},equip]));
        let queued = submit(&store, &db, &release, &good, "valid-edit").unwrap();
        let id = queued["id"].as_str().unwrap();
        decide(&inbox_dir(&db), id, true, None).unwrap();
        assert_eq!(
            apply(&store, &db, &release, id).unwrap()["workspace_rev"],
            2
        );
        let (_, new) = store.load_workspace(target.id, &release).unwrap().unwrap();
        assert_eq!(new.loadout.equipped(Slot::MainHand), Some(bow));
        assert_eq!(new.loadout.equipped(Slot::OffHand), None);
        fs::remove_dir_all(db.parent().unwrap()).unwrap();
    }

    #[test]
    fn slot_keys_roundtrip_every_slot() {
        for slot in Slot::ALL {
            assert_eq!(slot_of(slot.key()), Some(slot));
        }
        assert_eq!(slot_keys().len(), 15);
        assert_eq!(slot_of("main_hand"), None);
        assert_eq!(slot_of(""), None);
    }

    #[test]
    fn parse_refuses_unknown_fields_and_ops() {
        let err = parse_spec(
            "propose_build",
            &json!({"name": "x", "class": "Witch", "ops": [], "bogus": 1}),
        )
        .unwrap_err()
        .to_string();
        assert!(err.contains("Unknown field \"bogus\""), "{err}");
        let err = parse_spec(
            "propose_build",
            &json!({"name": "x", "class": "Witch",
            "ops": [{"op": "teleport", "to": "here"}]}),
        )
        .unwrap_err()
        .to_string();
        assert!(err.contains("Unknown operation \"teleport\""), "{err}");
        assert!(err.contains("equip"), "{err}");
        let err = parse_spec(
            "propose_build",
            &json!({"name": "x", "class": "Witch",
            "ops": [{"op": "equip", "slot": "main_hand", "item_id": "x"}]}),
        )
        .unwrap_err()
        .to_string();
        assert!(err.contains("slot"), "{err}");
        let err = parse_spec("validate_build", &json!({"ops": []}))
            .unwrap_err()
            .to_string();
        assert!(err.contains("explicit \"kind\""), "{err}");
    }

    #[test]
    fn validate_refuses_unknown_class_item_and_missing_budget() {
        let (store, db) = temp_store("validate");
        let rel = release();
        let mut spec =
            spec_new(json!([{"op": "equip", "slot": "mainHand", "item_id": "Metadata/Nope"}]));
        spec["build"]["class"] = json!("Necromancer");
        let (errors, _) = validate(&store, &rel, &spec);
        assert!(
            errors.iter().any(|e| e.contains("Unknown class")),
            "{errors:?}"
        );

        let spec = spec_new(json!([
            {"op": "allocate_passive", "node_id": "1"},
            {"op": "equip", "slot": "mainHand", "item_id": "Metadata/Nope"}
        ]));
        let (errors, _) = validate(&store, &rel, &spec);
        assert!(
            errors.iter().any(|e| e.contains("planning budget")),
            "{errors:?}"
        );
        assert!(
            errors
                .iter()
                .any(|e| e.contains("not in the pinned bases/uniques catalog")),
            "{errors:?}"
        );

        let spec = spec_new(json!([
            {"op": "set_budget", "points": 60},
            {"op": "allocate_passive", "node_id": "999999"}
        ]));
        let (errors, _) = validate(&store, &rel, &spec);
        assert!(errors.iter().any(|e| e.contains("999999")), "{errors:?}");
        let _ = fs::remove_dir_all(db.parent().unwrap());
    }

    #[test]
    fn submit_list_decide_roundtrip() {
        let (store, db) = temp_store("roundtrip");
        let rel = release();
        let spec = spec_new(json!([{"op": "equip", "slot": "mainHand", "item_id": base_id()}]));
        let doc = submit(&store, &db, &rel, &spec, "codex-test").unwrap();
        let id = doc["id"].as_str().unwrap().to_owned();
        assert_eq!(doc["status"], json!("pending"));
        assert_eq!(doc["dataset"], json!(catalog::DATASET));
        let (all, skipped) = list(&inbox_dir(&db), None).unwrap();
        assert!(skipped.is_empty());
        assert_eq!(all.len(), 1);
        let (pending, _) = list(&inbox_dir(&db), Some("pending")).unwrap();
        assert_eq!(pending.len(), 1);
        let got = get(&inbox_dir(&db), &id).unwrap().unwrap();
        assert_eq!(got["id"], doc["id"]);
        let decided = decide(&inbox_dir(&db), &id, false, Some("not now")).unwrap();
        assert_eq!(decided["status"], json!("rejected"));
        let err = decide(&inbox_dir(&db), &id, true, None)
            .unwrap_err()
            .to_string();
        assert!(err.contains("already rejected"), "{err}");
        let _ = fs::remove_dir_all(db.parent().unwrap());
    }

    #[test]
    fn apply_requires_approval_and_writes_through_owned_paths() {
        let (store, db) = temp_store("apply");
        let rel = release();
        let node = frontier_node();
        let spec = spec_new(json!([
            {"op": "set_level", "level": 65},
            {"op": "equip", "slot": "mainHand", "item_id": base_id()},
            {"op": "set_budget", "points": 60},
            {"op": "allocate_passive", "node_id": node}
        ]));
        let doc = submit(&store, &db, &rel, &spec, "claude-test").unwrap();
        let id = doc["id"].as_str().unwrap().to_owned();
        let err = apply(&store, &db, &rel, &id).unwrap_err().to_string();
        assert!(err.contains("Only an approved proposal"), "{err}");
        decide(&inbox_dir(&db), &id, true, None).unwrap();
        let summary = apply(&store, &db, &rel, &id).unwrap();
        let build_id = summary["build_id"].as_i64().unwrap();
        assert!(summary["workspace_rev"].as_i64().unwrap() >= 1);
        assert!(summary["route_rev"].as_i64().unwrap() >= 1);
        let builds = store.list().unwrap();
        assert!(
            builds
                .iter()
                .any(|b| b.id == build_id && b.name == "Agent Test")
        );
        let ws = store.load_workspace(build_id, &rel).unwrap().unwrap().1;
        assert_eq!(ws.level, Some(65));
        assert_eq!(
            ws.loadout
                .equipped(loadout::Slot::MainHand)
                .map(str::to_owned),
            Some(base_id())
        );
        let route = store.load_route(build_id).unwrap().unwrap().1;
        let state = RouteState::from_json(&route).unwrap();
        assert!(state.allocated.contains(&node) || state.ascendancy.contains(&node));
        let applied = get(&inbox_dir(&db), &id).unwrap().unwrap();
        assert_eq!(applied["status"], json!("applied"));
        let err = apply(&store, &db, &rel, &id).unwrap_err().to_string();
        assert!(err.contains("is applied"), "{err}");
        let _ = fs::remove_dir_all(db.parent().unwrap());
    }

    #[test]
    fn mixed_proposal_is_all_or_nothing_when_the_route_goes_stale() {
        let (store, db) = temp_store("mixed-atomic");
        let rel = release();
        let build = store
            .create("Mixed", "Witch", "Infernalist", false)
            .unwrap();
        let spec = json!({"schema": SCHEMA, "kind": "edit_build", "build_id": build.id,
            "expected": {"workspace_rev": 0, "route_rev": 0},
            "ops": [{"op": "set_level", "level": 10}, {"op": "set_budget", "points": 50}]});
        let doc = submit(&store, &db, &rel, &spec, "codex-test").unwrap();
        let id = doc["id"].as_str().unwrap().to_owned();
        // Simulate a concurrent editor landing after submit: the route moves
        // to rev 1 while the pinned proposal still expects rev 0.
        let draft = RouteState::default().to_json();
        store.save_route_at(build.id, 0, &draft, &rel).unwrap();
        let err = apply(&store, &db, &rel, &id).unwrap_err().to_string();
        assert!(
            store.load_workspace(build.id, &rel).unwrap().is_none(),
            "the workspace write must roll back when the route save fails: {err}"
        );
        let route = store
            .load_route(build.id)
            .unwrap()
            .map(|(r, _)| r)
            .unwrap_or(0);
        assert_eq!(route, 1, "the concurrent route edit must survive");
        let _ = std::fs::remove_dir_all(db.parent().unwrap());
    }

    #[test]
    fn stale_revision_is_refused_at_submit_and_at_apply() {
        let (store, db) = temp_store("stale");
        let rel = release();
        let build = store
            .create("Existing", "Witch", "Infernalist", false)
            .unwrap();
        // A fresh build has no workspace row until its first save; rev 0 is
        // the revision save_workspace expects in that state.
        let rev = store
            .load_workspace(build.id, &rel)
            .unwrap()
            .map(|(r, _)| r)
            .unwrap_or(0);
        let spec = json!({"schema": SCHEMA, "kind": "edit_build", "build_id": build.id,
            "expected": {"workspace_rev": rev + 5, "route_rev": 0},
            "ops": [{"op": "set_level", "level": 10}]});
        let err = submit(&store, &db, &rel, &spec, "codex-test")
            .unwrap_err()
            .to_string();
        assert!(err.contains("Workspace revision is"), "{err}");
        // A proposal that was valid at submit time but goes stale before approval.
        let spec = json!({"schema": SCHEMA, "kind": "edit_build", "build_id": build.id,
            "expected": {"workspace_rev": rev, "route_rev": 0},
            "ops": [{"op": "set_level", "level": 10}]});
        let doc = submit(&store, &db, &rel, &spec, "codex-test").unwrap();
        let id = doc["id"].as_str().unwrap().to_owned();
        // Emulate a concurrent owner edit: no workspace row exists yet, so
        // start from the default draft — save_workspace upserts at rev 0.
        let mut ws = store
            .load_workspace(build.id, &rel)
            .unwrap()
            .map(|(_, w)| w)
            .unwrap_or_default();
        ws.level = Some(3);
        store.save_workspace(build.id, rev, &ws, &rel).unwrap();
        decide(&inbox_dir(&db), &id, true, None).unwrap();
        let err = apply(&store, &db, &rel, &id).unwrap_err().to_string();
        assert!(err.contains("Apply refused"), "{err}");
        let failed = get(&inbox_dir(&db), &id).unwrap().unwrap();
        assert_eq!(failed["status"], json!("failed"));
        let ws = store.load_workspace(build.id, &rel).unwrap().unwrap().1;
        assert_eq!(ws.level, Some(3), "the concurrent edit must survive");
        let _ = fs::remove_dir_all(db.parent().unwrap());
    }

    #[test]
    fn dataset_change_refuses_apply() {
        let (store, db) = temp_store("dataset");
        let rel = release();
        let spec = spec_new(json!([]));
        let doc = submit(&store, &db, &rel, &spec, "codex-test").unwrap();
        let id = doc["id"].as_str().unwrap().to_owned();
        let mut doc = doc;
        doc["dataset"] = json!("some-other-dataset");
        write_atomic(&inbox_dir(&db), &id, &doc).unwrap();
        decide(&inbox_dir(&db), &id, true, None).unwrap();
        let err = apply(&store, &db, &rel, &id).unwrap_err().to_string();
        assert!(err.contains("dataset"), "{err}");
        let failed = get(&inbox_dir(&db), &id).unwrap().unwrap();
        assert_eq!(failed["status"], json!("failed"));
        let _ = fs::remove_dir_all(db.parent().unwrap());
    }

    #[test]
    fn edit_build_ops_apply_to_the_existing_build() {
        let (store, db) = temp_store("edit");
        let rel = release();
        let build = store
            .create("Target", "Witch", "Infernalist", false)
            .unwrap();
        let node = frontier_node();
        let spec = json!({"schema": SCHEMA, "kind": "edit_build", "build_id": build.id,
        "expected": {"workspace_rev": 0, "route_rev": 0},
        "ops": [
            {"op": "set_budget", "points": 50},
            {"op": "allocate_passive", "node_id": node},
            {"op": "equip", "slot": "mainHand", "item_id": base_id()}
        ]});
        let doc = submit(&store, &db, &rel, &spec, "codex-test").unwrap();
        let id = doc["id"].as_str().unwrap().to_owned();
        decide(&inbox_dir(&db), &id, true, None).unwrap();
        let summary = apply(&store, &db, &rel, &id).unwrap();
        assert_eq!(summary["build_id"], json!(build.id));
        let ws = store.load_workspace(build.id, &rel).unwrap().unwrap().1;
        assert_eq!(
            ws.loadout
                .equipped(loadout::Slot::MainHand)
                .map(str::to_owned),
            Some(base_id())
        );
        let _ = fs::remove_dir_all(db.parent().unwrap());
    }

    #[test]
    fn category_incompatible_item_is_refused_at_submit() {
        let (store, db) = temp_store("incompatible");
        let rel = release();
        let build = store
            .create("Target2", "Witch", "Infernalist", false)
            .unwrap();
        // A wand is not a helmet: the trial equip must refuse it before the
        // proposal can enter the inbox.
        let spec = json!({"schema": SCHEMA, "kind": "edit_build", "build_id": build.id,
            "expected": {"workspace_rev": 0, "route_rev": 0},
            "ops": [{"op": "equip", "slot": "helmet", "item_id": base_id()}]});
        let err = submit(&store, &db, &rel, &spec, "codex-test")
            .unwrap_err()
            .to_string();
        assert!(err.contains("does not fit slot"), "{err}");
        let (all, _) = list(&inbox_dir(&db), None).unwrap();
        assert!(all.is_empty());
        let _ = fs::remove_dir_all(db.parent().unwrap());
    }
}
