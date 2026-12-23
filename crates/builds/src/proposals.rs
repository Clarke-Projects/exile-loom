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

use crate::{
    Build, Result, Store, drafts, proposal_campaign, proposal_jewel, proposal_route,
    proposal_workspace,
};
use crate::{captured_gems, proposal_lifecycle};
use catalog::{self, Module};
use loadout::Slot;
#[cfg(test)]
use passives::RouteGraph;
use passives::RouteState;
use sha2::{Digest, Sha256};

pub const SCHEMA: &str = "exile-loom-build-proposal-v1";
pub const KINDS: [&str; 2] = ["new_build", "edit_build"];
/// The v1 operation vocabulary. Gem-socket and crafting operations are
/// deliberately absent: gem editing is owned elsewhere and will be routed
/// through its own API in a later version instead of being duplicated here.
pub fn operation_names() -> Vec<&'static str> {
    proposal_workspace::OPS
        .iter()
        .chain(proposal_route::OPS)
        .chain(proposal_campaign::OPS)
        .chain(proposal_jewel::OPS)
        .chain(proposal_lifecycle::OPS)
        .chain(captured_gems::OPS)
        .copied()
        .chain(["rename_build", "select_build", "import_native_backup"])
        .collect()
}
const MAX_OPS: usize = 64;
const MAX_NOTE: usize = 2_000;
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
#[cfg(test)]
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
    let raw_ops = ops_field(a)?;
    if kind == "new_build" && raw_ops.len() == 1 && raw_ops[0]["op"] == "import_native_backup" {
        let op = proposal_lifecycle::parse_import(&raw_ops[0])?;
        let profile = &op["backup"]["profile"];
        for k in ["name", "class", "ascendancy"] {
            if let Some(v) = a.get(k)
                && v != &profile[k]
            {
                return Err(format!("Import {k} must match the backup.").into());
            }
        }
        if a.contains_key("copy_source")
            || a.contains_key("budget")
            || a.contains_key("expected")
            || a.contains_key("build_id")
        {
            return Err(
                "Import accepts only backup content and optional matching profile labels.".into(),
            );
        }
        spec["build"] = json!({"name":profile["name"],"class":profile["class"],"ascendancy":profile["ascendancy"]});
        spec["ops"] = json!([op]);
        if let Some(note) = note_field(a)? {
            spec["note"] = json!(note);
        }
        return Ok(spec);
    }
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
                if !matches!(
                    key.as_str(),
                    "workspace_rev"
                        | "route_rev"
                        | "snapshot_sha"
                        | "campaign_rev"
                        | "worksheet_rev"
                        | "metadata_sha"
                        | "capture_sha"
                ) {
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
            for k in ["campaign_rev", "worksheet_rev"] {
                if expected.contains_key(k) {
                    spec["expected"][k] = json!(rev(k)?);
                }
            }
            for k in ["snapshot_sha", "metadata_sha", "capture_sha"] {
                if let Some(v) = expected.get(k) {
                    let hash = v
                        .as_str()
                        .filter(|s| s.len() == 64 && s.bytes().all(|b| b.is_ascii_hexdigit()))
                        .ok_or("Expected a 64-digit revision SHA256.")?;
                    spec["expected"][k] = json!(hash);
                }
            }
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
    if captured_gems::is_operation(op) {
        return captured_gems::parse(op);
    }
    if proposal_workspace::is_operation(op) {
        return proposal_workspace::parse(op);
    }
    if proposal_route::is_operation(op) {
        return proposal_route::parse(op);
    }
    if proposal_campaign::is_operation(op) {
        return proposal_campaign::parse(op);
    }
    if proposal_jewel::is_operation(op) {
        return proposal_jewel::parse(op);
    }
    if proposal_lifecycle::is_operation(op) {
        return proposal_lifecycle::parse(op);
    }
    if op["op"] == "import_native_backup" {
        return proposal_lifecycle::parse_import(op);
    }
    if op["op"] == "rename_build" {
        if op.as_object().is_none_or(|o| o.len() != 2) {
            return Err("rename_build requires only op and name.".into());
        }
        return Ok(
            json!({"op":"rename_build","name":crate::clean_name(op["name"].as_str().ok_or("Missing build name.")?)?}),
        );
    }
    if op["op"] == "select_build" && op.as_object().is_some_and(|o| o.len() == 1) {
        return Ok(op.clone());
    }
    Err(format!(
        "Unknown operation \"{}\"; supports {}.",
        op["op"].as_str().unwrap_or("?"),
        operation_names().join(", ")
    )
    .into())
}
fn snapshot_sha(build: &Build) -> Result<String> {
    let payload = if build.id == 0 && build.payload.is_none() {
        Some(crate::current_plan_payload()?)
    } else {
        build.payload.clone()
    };
    Ok(format!(
        "{:x}",
        Sha256::digest(serde_json::to_vec(&payload)?)
    ))
}
fn metadata_sha(build: &Build) -> String {
    format!(
        "{:x}",
        Sha256::digest(
            json!([
                build.name,
                build.class,
                build.ascendancy,
                build.archived,
                build.snapshot
            ])
            .to_string()
        )
    )
}
pub fn edit_expectation(store: &Store, build: &Build, summary: &Value) -> Result<Value> {
    let mut result = json!({"workspace_rev":summary["workspace_rev"],"route_rev":summary["route"]["rev"],
        "campaign_rev":store.load_campaign(build.id)?.map_or(0,|(r,_)|r),
        "worksheet_rev":store.load_worksheet(build.id)?.map_or(0,|(r,_)|r), "metadata_sha":metadata_sha(build)});
    if build.snapshot {
        result["snapshot_sha"] = json!(snapshot_sha(build)?);
    }
    if let Ok(capture) = store.capture_edit_draft(build.id) {
        result["capture_sha"] = json!(capture.revision());
    }
    Ok(result)
}
struct Candidate {
    build: Build,
    workspace: drafts::Workspace,
    ws_rev: i64,
    route: RouteState,
    route_rev: i64,
    campaign: Value,
    campaign_rev: i64,
    payload: Option<Value>,
    ws_changed: bool,
    route_changed: bool,
    campaign_changed: bool,
    payload_changed: bool,
    rename: Option<String>,
    select: bool,
    capture: Option<captured_gems::CaptureDraft>,
    capture_sha: Option<String>,
}
fn prepare(
    store: &Store,
    release: &Path,
    spec: &Value,
) -> std::result::Result<Candidate, Vec<String>> {
    let one = |e: Box<dyn std::error::Error>| vec![e.to_string()];
    let mut errors = Vec::new();
    if spec["schema"] != SCHEMA {
        return Err(vec![format!("Unknown proposal schema; expected {SCHEMA}.")]);
    }
    if spec["dataset"]
        .as_str()
        .is_some_and(|v| v != catalog::DATASET)
    {
        return Err(vec![
            "Proposal dataset differs from the pinned dataset.".into(),
        ]);
    }
    if spec["release"]
        .as_str()
        .is_some_and(|v| release.file_name().and_then(|n| n.to_str()) != Some(v))
    {
        return Err(vec![
            "Proposal catalog release differs from active release.".into(),
        ]);
    }
    let new = spec["kind"] == "new_build";
    let build = if new {
        let b = &spec["build"];
        let class = b["class"].as_str().unwrap_or_default();
        let asc = b["ascendancy"].as_str().unwrap_or_default();
        if !crate::CLASSES_BY_NAME.contains_key(class) {
            return Err(vec![format!("Unknown class \"{class}\".")]);
        }
        if !asc.is_empty() && !crate::CLASSES_BY_NAME[class].iter().any(|a| a == asc) {
            return Err(vec![format!(
                "Unknown ascendancy \"{asc}\" for class \"{class}\"."
            )]);
        }
        let payload = if b["copy_source"] == true {
            if class != "Witch" || asc != "Infernalist" {
                return Err(vec!["Bundled plan copy requires Witch/Infernalist.".into()]);
            }
            Some(crate::current_plan_payload().map_err(one)?)
        } else {
            None
        };
        Build {
            id: -2,
            name: crate::clean_name(b["name"].as_str().unwrap_or_default()).map_err(one)?,
            class: class.into(),
            ascendancy: asc.into(),
            snapshot: payload.is_some(),
            archived: false,
            payload,
        }
    } else if spec["kind"] == "edit_build" {
        let id = spec["build_id"].as_i64().unwrap_or(-1);
        store
            .list()
            .map_err(one)?
            .into_iter()
            .find(|b| b.id == id && !b.archived)
            .ok_or_else(|| vec![format!("Build {id} does not exist (or is archived).")])?
    } else {
        return Err(vec!["Unknown proposal kind.".into()]);
    };
    if build.is_reference() {
        return Err(vec!["Imported reference is read-only.".into()]);
    }
    let (ws_rev, workspace) = if new {
        (0, drafts::Workspace::default())
    } else {
        store
            .load_workspace(build.id, release)
            .map_err(one)?
            .unwrap_or_default()
    };
    let (route_rev, mut route) = if new && !build.snapshot {
        (0, RouteState::default())
    } else if !build.snapshot {
        match store.load_route(build.id).map_err(one)? {
            Some((r, v)) => (r, RouteState::from_json(&v).map_err(|e| vec![e])?),
            None => (0, RouteState::default()),
        }
    } else {
        store
            .passive_plan(&build, release, &build.model(calc::planned()))
            .map_err(one)?
    };
    if new && let Some(n) = spec["build"]["budget"].as_u64() {
        route.budget = Some(n as u16);
    }
    let (campaign_rev, campaign) = store.load_campaign(build.id).map_err(one)?.map_or_else(
        || {
            calc::campaign::empty(&Store::campaign_id(build.id))
                .map(|v| (0, v))
                .map_err(|e| vec![e.into()])
        },
        Ok,
    )?;
    let worksheet_rev = store
        .load_worksheet(build.id)
        .map_err(one)?
        .map_or(0, |(r, _)| r);
    let ops = spec["ops"]
        .as_array()
        .ok_or_else(|| vec!["Missing ops array.".into()])?;
    if ops.len() > MAX_OPS {
        return Err(vec!["Too many proposal operations.".into()]);
    }
    if !new {
        let expected = &spec["expected"];
        if expected["workspace_rev"].as_i64() != Some(ws_rev) {
            errors.push(format!(
                "Workspace revision is {ws_rev}, but proposal expects {}; re-read get_build.",
                expected["workspace_rev"]
            ));
        }
        if expected["route_rev"].as_i64() != Some(route_rev) {
            errors.push(format!(
                "Route revision is {route_rev}, but proposal expects {}; re-read get_build.",
                expected["route_rev"]
            ));
        }
        if build.snapshot
            && expected["snapshot_sha"].as_str()
                != Some(snapshot_sha(&build).map_err(one)?.as_str())
        {
            errors.push(
                "Snapshot source changed or snapshot_sha not pinned; re-read get_build.".into(),
            );
        }
        if (build.snapshot || expected.get("worksheet_rev").is_some())
            && expected["worksheet_rev"].as_i64() != Some(worksheet_rev)
        {
            errors.push("Socket worksheet changed or unpinned; re-read get_build.".into());
        }
        if (build.snapshot
            || ops.iter().any(proposal_campaign::is_operation)
            || expected.get("campaign_rev").is_some())
            && expected["campaign_rev"].as_i64() != Some(campaign_rev)
        {
            errors.push("Campaign ledger changed or unpinned; re-read get_build.".into());
        }
        if (expected.get("metadata_sha").is_some() || ops.iter().any(|o| o["op"] == "rename_build"))
            && expected["metadata_sha"].as_str() != Some(metadata_sha(&build).as_str())
        {
            errors.push("Build metadata changed or unpinned; re-read get_build.".into());
        }
    }
    if !errors.is_empty() {
        return Err(errors);
    }
    let capture = if ops.iter().any(captured_gems::is_operation) {
        let draft = store.capture_edit_draft(build.id).map_err(one)?;
        if spec["expected"]["capture_sha"].as_str() != Some(draft.revision().as_str()) {
            return Err(vec![
                "Captured gem sets changed or capture_sha not pinned; re-read get_build.".into(),
            ]);
        }
        Some(draft)
    } else {
        None
    };
    let capture_sha = capture.as_ref().map(|d| d.revision());
    let original_ws = workspace.clone();
    let original_route = route.clone();
    let original_campaign = campaign.clone();
    let original_payload = if build.id == 0 && build.snapshot && build.payload.is_none() {
        Some(crate::current_plan_payload().map_err(one)?)
    } else {
        build.payload.clone()
    };
    let mut candidate = Candidate {
        build,
        workspace,
        ws_rev,
        route,
        route_rev,
        campaign,
        campaign_rev,
        payload: original_payload.clone(),
        ws_changed: false,
        route_changed: false,
        campaign_changed: false,
        payload_changed: false,
        rename: None,
        select: false,
        capture,
        capture_sha,
    };
    let tree = if ops.iter().any(proposal_route::is_operation) {
        Some(
            catalog::tree_for(
                release,
                &candidate.build.class,
                Some(&candidate.build.ascendancy),
            )
            .map_err(|e| vec![e.to_string()])?,
        )
    } else {
        None
    };
    for op in ops {
        let parsed = match parse_op(op) {
            Ok(v) => v,
            Err(e) => {
                errors.push(e.to_string());
                continue;
            }
        };
        let res = if captured_gems::is_operation(&parsed) {
            if let Some(draft) = candidate.capture.as_mut() {
                draft.replay(&parsed)
            } else {
                Err("No captured skill record.".into())
            }
        } else if proposal_workspace::is_operation(&parsed) {
            if parsed["op"] == "equip"
                && ![Module::Bases, Module::Uniques].iter().any(|m| {
                    catalog::exact(release, *m, parsed["item_id"].as_str().unwrap_or(""))
                        .ok()
                        .flatten()
                        .is_some()
                })
            {
                Err("Item not in the pinned bases/uniques catalog.".into())
            } else {
                proposal_workspace::replay(
                    &parsed,
                    &candidate.build,
                    &mut candidate.workspace,
                    &mut candidate.payload,
                    release,
                    &candidate.route,
                )
            }
        } else if proposal_route::is_operation(&parsed) {
            if parsed["op"] == "allocate_passive" && candidate.route.main_budget().is_none() {
                Err("A planning budget is required before allocating.".into())
            } else if let Some(tree) = tree.as_ref() {
                proposal_route::replay(
                    &parsed,
                    &mut candidate.route,
                    &mut candidate.workspace,
                    tree,
                    &candidate.build.class,
                    &candidate.build.ascendancy,
                    release,
                )
            } else {
                Err("Missing pinned route graph.".into())
            }
        } else if proposal_campaign::is_operation(&parsed) {
            proposal_campaign::replay(&parsed, &mut candidate.campaign)
        } else if proposal_jewel::is_operation(&parsed) {
            proposal_jewel::replay(
                &parsed,
                &mut candidate.workspace,
                release,
                &candidate.build.class,
            )
        } else if parsed["op"] == "rename_build" {
            if candidate.build.id == 0 {
                Err("The bundled build cannot be renamed.".into())
            } else {
                candidate.rename = parsed["name"].as_str().map(str::to_owned);
                Ok(())
            }
        } else {
            candidate.select = true;
            Ok(())
        };
        if let Err(e) = res {
            errors.push(format!(
                "{} {}: {e}",
                parsed["op"].as_str().unwrap_or("operation"),
                parsed["node_id"].as_str().unwrap_or("")
            ));
        }
    }
    candidate.ws_changed = candidate.workspace != original_ws;
    candidate.route_changed = candidate.route.to_json() != original_route.to_json();
    // Explicit creation budget is a real route state, even absent route ops.
    if new && spec["build"]["budget"].is_number() {
        candidate.route_changed = true;
    }
    candidate.campaign_changed = candidate.campaign != original_campaign;
    candidate.payload_changed = candidate.payload != original_payload;
    if candidate.build.snapshot
        && candidate.ws_changed
        && let Err(e) = candidate.workspace.validate_snapshot_equipment()
    {
        errors.push(e.to_string());
    }
    if let Err(e) = drafts::Workspace::from_json(&candidate.workspace.to_json(), release) {
        errors.push(e.to_string());
    }
    if errors.is_empty() {
        Ok(candidate)
    } else {
        Err(errors)
    }
}
fn exclusive_operation(spec: &Value) -> Result<Option<&Value>> {
    let ops = spec["ops"].as_array().ok_or("Missing ops array.")?;
    let count = ops
        .iter()
        .filter(|o| proposal_lifecycle::is_operation(o) || o["op"] == "import_native_backup")
        .count();
    if count == 0 {
        return Ok(None);
    }
    if ops.len() != 1 {
        return Err("Lifecycle and backup import operations must be exclusive proposals.".into());
    }
    Ok(ops.first())
}
fn lifecycle_target(store: &Store, spec: &Value) -> Result<Build> {
    if spec["kind"] != "edit_build" {
        return Err("Lifecycle edit requires edit_build.".into());
    }
    let id = spec["build_id"].as_i64().ok_or("Missing build ID.")?;
    store
        .list()?
        .into_iter()
        .find(|b| b.id == id)
        .ok_or_else(|| "Build not found.".into())
}
/// Archive/import are explicitly reviewed even when ordinary build auto-approval is enabled.
pub fn requires_explicit_approval(spec: &Value) -> bool {
    spec["ops"].as_array().is_some_and(|ops| {
        ops.iter().any(|o| {
            matches!(
                o["op"].as_str(),
                Some("archive_build" | "restore_build" | "import_native_backup")
            )
        })
    })
}
fn validate_exclusive(store: &Store, release: &Path, spec: &Value, op: &Value) -> Result<()> {
    if spec["schema"] != SCHEMA
        || spec["dataset"]
            .as_str()
            .is_some_and(|d| d != catalog::DATASET)
        || spec["release"]
            .as_str()
            .is_some_and(|r| release.file_name().and_then(|n| n.to_str()) != Some(r))
    {
        return Err("Proposal schema, dataset or release changed.".into());
    }
    if op["op"] == "import_native_backup" {
        if spec["kind"] != "new_build" {
            return Err("Native import must create a new build.".into());
        }
        proposal_lifecycle::preview_import(release, op)?;
        Ok(())
    } else {
        proposal_lifecycle::validate(store, release, &lifecycle_target(store, spec)?, op)
    }
}
/// Validate by replaying the identical candidate that the approved writer uses.
pub fn validate(store: &Store, release: &Path, spec: &Value) -> (Vec<String>, Vec<String>) {
    match exclusive_operation(spec) {
        Ok(Some(op)) => {
            return match validate_exclusive(store, release, spec, op) {
                Ok(()) => (vec![], vec![]),
                Err(e) => (vec![e.to_string()], vec![]),
            };
        }
        Err(e) => return (vec![e.to_string()], vec![]),
        Ok(None) => {}
    }
    match prepare(store, release, spec) {
        Ok(_) => (vec![], vec![]),
        Err(e) => (e, vec![]),
    }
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
    if let Some(op) = exclusive_operation(doc)? {
        validate_exclusive(store, release, doc, op)?;
        if op["op"] == "import_native_backup" {
            return store.apply_native_backup_on(tx, release, op);
        }
        return proposal_lifecycle::apply(store, tx, release, &lifecycle_target(store, doc)?, op);
    }
    let mut c = prepare(store, release, doc).map_err(|e| e.join(" "))?;
    let new = doc["kind"] == "new_build";
    if new {
        c.build = Store::insert_on(
            tx,
            c.rename.as_deref().unwrap_or(&c.build.name),
            &c.build.class,
            &c.build.ascendancy,
            c.payload.clone(),
        )?;
    }
    let id = c.build.id;
    let mut summary = json!({"build_id":id,"build_name":c.rename.as_deref().unwrap_or(&c.build.name),"workspace_rev":c.ws_rev,"route_rev":c.route_rev,"campaign_rev":c.campaign_rev});
    if c.ws_changed || c.route_changed {
        let (w, r) = store.save_build_edit_on(
            tx,
            id,
            c.ws_changed.then_some((&c.workspace, c.ws_rev)),
            c.route_changed.then_some((&c.route.to_json(), c.route_rev)),
            release,
            true,
        )?;
        if let Some(rev) = w {
            summary["workspace_rev"] = json!(rev);
        }
        if let Some(rev) = r {
            summary["route_rev"] = json!(rev);
        }
    }
    if !new && c.payload_changed {
        let payload = c.payload.as_ref().ok_or("Missing candidate snapshot.")?;
        if id == 0 {
            if let Some(edits) = payload.get(crate::gem_picker::KEY) {
                tx.execute("INSERT INTO builtin_gem_edits(singleton,payload) VALUES(0,?1) ON CONFLICT(singleton) DO UPDATE SET payload=excluded.payload",[edits.to_string()])?;
            } else {
                tx.execute("DELETE FROM builtin_gem_edits WHERE singleton=0", [])?;
            }
        } else {
            let old = c
                .build
                .payload
                .as_ref()
                .ok_or("Missing original snapshot.")?;
            if tx.execute(
                "UPDATE builds SET payload=?1 WHERE id=?2 AND payload=?3 AND archived=0",
                rusqlite::params![payload.to_string(), id, old.to_string()],
            )? != 1
            {
                return Err("Snapshot changed since review.".into());
            }
            if doc["ops"]
                .as_array()
                .is_some_and(|ops| ops.iter().any(|o| o["op"] == "set_snapshot_roll"))
            {
                tx.execute(
                    "INSERT INTO gear_history(build_id,payload) VALUES(?1,?2)",
                    rusqlite::params![id, old.to_string()],
                )?;
            }
            if doc["ops"].as_array().is_some_and(|ops| {
                ops.iter()
                    .any(|o| o["op"] != "set_snapshot_roll" && proposal_workspace::is_operation(o))
            }) {
                tx.execute(
                    "INSERT INTO skill_history(build_id,payload) VALUES(?1,?2)",
                    rusqlite::params![id, old.to_string()],
                )?;
            }
        }
        summary["snapshot_changed"] = json!(true);
    }
    if let (Some(draft), Some(pin)) = (c.capture.as_ref(), c.capture_sha.as_deref()) {
        summary["capture_sha"] = json!(store.save_capture_edit_on(tx, id, pin, draft)?);
    }
    if c.campaign_changed {
        c.campaign["character_id"] = json!(Store::campaign_id(id));
        let rev = store.save_campaign_on(tx, &c.build, c.campaign_rev, &c.campaign)?;
        summary["campaign_rev"] = json!(rev);
    }
    if !new
        && let Some(name) = c.rename
        && tx.execute(
            "UPDATE builds SET name=?1 WHERE id=?2 AND archived=0",
            rusqlite::params![name, id],
        )? != 1
    {
        return Err("Build rename failed.".into());
    }
    if c.select {
        tx.execute("UPDATE preferences SET active=?1 WHERE id=1", [id])?;
        summary["selected"] = json!(true);
    }
    Ok(summary)
}

/// Replay an already validated proposal in an isolated in-memory native store.
/// The result is calculated through the exact same saved-build path as a real
/// approval. The actual user's database and proposal inbox are never written.
pub fn preview_store(store: &Store, release: &Path, spec: &Value) -> Result<(Store, i64)> {
    let (errors, _) = validate(store, release, spec);
    if !errors.is_empty() {
        return Err(errors.join(" ").into());
    }
    if exclusive_operation(spec)?.is_some() {
        return Err("Lifecycle operations do not have a combat preview.".into());
    }
    let scratch = Store::memory()?;
    let mut staged = spec.clone();
    if spec["kind"] == "edit_build" {
        let source = spec["build_id"].as_i64().ok_or("Missing build ID.")?;
        let backup = store.export_backup(source)?;
        // Re-run full validation after the portable read: stale owner input does
        // not become a fresh preview under a new revision.
        let (errors, _) = validate(store, release, spec);
        if !errors.is_empty() {
            return Err(errors.join(" ").into());
        }
        let copied = scratch.import_backup_at(&backup, release)?;
        scratch.select(copied.id)?;
        let summary =
            build_summary(&scratch, release, &copied, copied.id).map_err(|e| e.to_string())?;
        staged["build_id"] = json!(copied.id);
        staged["expected"] = edit_expectation(&scratch, &copied, &summary)?;
    }
    let tx = rusqlite::Transaction::new_unchecked(
        &scratch.db,
        rusqlite::TransactionBehavior::Immediate,
    )?;
    let applied = apply_in_transaction(&scratch, &tx, release, &staged)?;
    tx.commit()?;
    let id = applied["build_id"]
        .as_i64()
        .ok_or("Missing preview build ID.")?;
    Ok((scratch, id))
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
    let (workspace_rev, mut level) = match store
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
    if build.snapshot && !build.is_reference() {
        let mut model = build.model(calc::planned());
        let workspace = store
            .load_workspace(build.id, release)
            .map_err(|e| e.to_string())?
            .map(|(_, w)| w)
            .unwrap_or_default();
        crate::reference_equipment::project_planned(release, &mut model, &workspace);
        equipment.clear();
        let sets = crate::reference_equipment::planned_sets(&model);
        for slot in Slot::ALL {
            if let Some(id) = sets[0][slot.calculation_key()]["id"].as_str() {
                equipment.insert(slot.key().into(), json!(id));
            }
        }
        level = model["level"].clone();
    }
    let route = match store.load_route(build.id).map_err(|e| e.to_string())? {
        Some((rev, v)) => {
            let state = RouteState::from_json(&v)?;
            json!({"rev": rev, "allocated": state.allocated.len(),
                "ascendancy": state.ascendancy.len(), "marks": state.marks.len(),
                "budget": state.budget})
        }
        None if build.snapshot && !build.is_reference() => {
            let (_, state) = store
                .passive_plan(build, release, &build.model(calc::planned()))
                .map_err(|e| e.to_string())?;
            json!({"rev":0,"allocated":state.allocated.len(),"ascendancy":state.ascendancy.len(),"marks":state.marks.len(),"budget":state.budget})
        }
        None => json!({"rev": 0, "allocated": 0, "ascendancy": 0, "marks": 0, "budget": null}),
    };
    Ok(
        json!({"id": build.id, "name": build.name, "class": build.class,
        "ascendancy": build.ascendancy, "active": build.id == active,
        "snapshot": build.snapshot, "archived": build.archived,
        "workspace_rev": workspace_rev, "level": level,
        "equipment": equipment, "route": route, "lifecycle_sha":proposal_lifecycle::state_sha(store,build.id).map_err(|e|e.to_string())?}),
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
    fn snapshot_proposal_updates_rendered_gear_gems_and_keeps_other_source() {
        let (store, db) = temp_store("snapshot-parity");
        let release = release();
        let build = store
            .create("Snapshot parity", "Witch", "Infernalist", true)
            .unwrap();
        store.select(build.id).unwrap();
        let summary = build_summary(&store, &release, &build, build.id).unwrap();
        assert_eq!(summary["equipment"].as_object().unwrap().len(), 15);
        let expected = edit_expectation(&store, &build, &summary).unwrap();
        let model = build.model(calc::planned());
        let target = crate::gem_picker::Target {
            group: 2,
            socket: Some(3),
        };
        let gem = crate::gem_picker::candidates(&model, target, "Shock Conduction II")
            .into_iter()
            .find(|r| r.name == "Shock Conduction II")
            .unwrap();
        let ops = json!([
            {"op":"set_support","source":"planned","group":2,"socket":3,"support_id":gem.id},
            {"op":"set_item_sockets","source":"planned","weapon_set":1,"slot":"mainHand","sockets":[{"state":"filled","id":"Metadata/Items/SoulCores/RuneEnhanceGreater"}]},
            {"op":"set_item_sockets","source":"planned","weapon_set":1,"slot":"offHand","sockets":[{"state":"filled","id":"Metadata/Items/SoulCores/TalismanRabbit"}]},
            {"op":"equip","source":"in_game","weapon_set":2,"slot":"mainHand","item_id":base_id()}
        ]);
        let spec = parse_spec(
            "propose_build_edits",
            &json!({"build_id":build.id,"expected":expected,"ops":ops}),
        )
        .unwrap();
        assert!(
            validate(&store, &release, &spec).0.is_empty(),
            "{:?}",
            validate(&store, &release, &spec)
        );
        let doc = submit(&store, &db, &release, &spec, "snapshot-test").unwrap();
        let id = doc["id"].as_str().unwrap();
        decide(&inbox_dir(&db), id, true, None).unwrap();
        apply(&store, &db, &release, id).unwrap();
        let after = store
            .list()
            .unwrap()
            .into_iter()
            .find(|b| b.id == build.id)
            .unwrap();
        let (_, ws) = store.load_workspace(build.id, &release).unwrap().unwrap();
        assert!(ws.loadout.equipped(Slot::MainHand).is_none());
        let mut after_model = after.model(calc::planned());
        assert_eq!(after_model["gems"][2]["links"][3]["id"], gem.id);
        crate::reference_equipment::project_planned(&release, &mut after_model, &ws);
        let main = after_model["items"]
            .as_array()
            .unwrap()
            .iter()
            .find(|i| i["slot"] == "main")
            .unwrap();
        assert_eq!(
            main["sockets"][0]["id"],
            "Metadata/Items/SoulCores/RuneEnhanceGreater"
        );
        assert_eq!(
            ws.equipment_edits[1]
                .as_deref()
                .unwrap()
                .items_for_set(&release, 2)[0]["id"],
            base_id()
        );
        let before_resources = calc::recovery::evaluate(&model, Default::default()).unwrap();
        let checked = crate::socket_projection::evaluate(&after_model).unwrap();
        let after_resources =
            calc::recovery::evaluate(&checked.fixture, Default::default()).unwrap();
        assert_eq!(
            after_resources.spirit_total - before_resources.spirit_total,
            15.0
        );
        assert!(
            checked.fixture["items"]
                .as_array()
                .unwrap()
                .iter()
                .find(|r| r["slot"] == "main")
                .unwrap()["stats"]
                .as_array()
                .unwrap()
                .iter()
                .any(|r| r[0] == "spell_damage_+%" && r[1] == 50)
        );
        assert!(!validate(&store, &release, &spec).0.is_empty());
        fs::remove_dir_all(db.parent().unwrap()).unwrap();
    }

    #[test]
    fn repeated_allocation_does_not_refund_and_explicit_refund_does() {
        let (store, db) = temp_store("explicit-allocate");
        let release = release();
        let b = store
            .create("Idempotent", "Witch", "Infernalist", false)
            .unwrap();
        let node = frontier_node();
        let edit = |ops| {
            let summary = build_summary(&store, &release, &b, b.id).unwrap();
            let spec=parse_spec("propose_build_edits",&json!({"build_id":b.id,"expected":edit_expectation(&store,&b,&summary).unwrap(),"ops":ops})).unwrap();
            let doc = submit(&store, &db, &release, &spec, "test").unwrap();
            let id = doc["id"].as_str().unwrap();
            decide(&inbox_dir(&db), id, true, None).unwrap();
            apply(&store, &db, &release, id).unwrap();
        };
        edit(json!([{"op":"set_budget","points":60},{"op":"allocate_passive","node_id":node}]));
        let before = store.load_route(b.id).unwrap().unwrap();
        edit(json!([{"op":"allocate_passive","node_id":node}]));
        assert_eq!(store.load_route(b.id).unwrap().unwrap(), before);
        edit(json!([{"op":"refund_passive","node_id":node}]));
        let state = RouteState::from_json(&store.load_route(b.id).unwrap().unwrap().1).unwrap();
        assert!(!state.allocated.contains(&node));
        fs::remove_dir_all(db.parent().unwrap()).unwrap();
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
            let saved = store.save_build_edit_on(
                &tx,
                build.id,
                Some((&next, expected)),
                None,
                &release,
                false,
            )?;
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
