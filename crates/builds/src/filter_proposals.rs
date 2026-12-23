//! Loot-filter proposal inbox — the filter domain of the §D proposal phase.
//!
//! MCP can propose a whole replacement or ordered rule operations for an
//! owner-granted app copy. There is no filesystem target. The owner approves
//! explicitly in GTK; validation checks the target handle and text cap, and
//! apply rechecks the grant identity, revision and original bytes. The managed
//! copy and its previous-text receipt share one SQLite commit.

use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use serde_json::{Value, json};

pub const SCHEMA: &str = "demon-magus-proposal-v1";
pub const MAX_BYTES: usize = 2_000_000;

pub fn inbox_dir(builds_db: &Path) -> PathBuf {
    builds_db
        .parent()
        .unwrap_or_else(|| Path::new("."))
        .join("proposals-v1")
}

fn now_unix() -> u128 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0)
}

pub(crate) fn make_id() -> String {
    // Same shape as the build proposals: p-<nanos>-<counter-ish suffix>.
    use std::sync::atomic::{AtomicU32, Ordering};
    static SEQ: AtomicU32 = AtomicU32::new(0);
    format!(
        "p-{}-{:09}",
        now_unix(),
        SEQ.fetch_add(1, Ordering::Relaxed)
    )
}

fn write_atomic(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    let tmp = path.with_extension(format!("tmp-{}-{}", std::process::id(), now_unix()));
    std::fs::write(&tmp, bytes)?;
    std::fs::rename(&tmp, path)?;
    Ok(())
}

/// Strict spec parse. Refuses unknown fields and missing payloads with the
/// exact name; never guesses a default for a required field.
pub fn parse_filter_spec(value: &Value) -> Result<Value, String> {
    let obj = value
        .as_object()
        .ok_or("A filter proposal spec must be a JSON object.".to_owned())?;
    for key in obj.keys() {
        match key.as_str() {
            "schema" | "kind" | "target" | "text" | "agent_note" | "ops" | "expected" => {}
            other => {
                return Err(format!(
                    "Unknown field \"{other}\"; a filter proposal accepts schema, kind, target, expected, text, ops and agent_note only."
                ));
            }
        }
    }
    if obj.get("schema").and_then(Value::as_str) != Some(SCHEMA) {
        return Err(format!(
            "Missing or wrong \"schema\"; expected \"{SCHEMA}\"."
        ));
    }
    if obj.get("kind").and_then(Value::as_str) != Some("filter") {
        return Err("Missing or wrong \"kind\"; expected \"filter\".".to_owned());
    }
    if obj.get("target").and_then(Value::as_str) != Some(crate::managed_filter::HANDLE) {
        return Err(
            "Only the exact managed-filter handle is permitted; paths are not accepted.".into(),
        );
    }
    let ops = parse_ops(obj.get("ops"))?;
    let text = obj
        .get("text")
        .map(|v| v.as_str().ok_or("text must be a string."))
        .transpose()?;
    if text.is_none() && ops.is_empty() {
        return Err("Supply replacement text or at least one rule operation.".into());
    }
    if text.is_some_and(|t| t.len() > MAX_BYTES || t.contains('\0')) {
        return Err("Proposed filter text exceeds the cap or contains a NUL.".into());
    }
    let note = obj
        .get("agent_note")
        .map(|v| v.as_str().ok_or("agent_note must be a string."))
        .transpose()?
        .unwrap_or("");
    if note.chars().count() > 500 {
        return Err("agent_note exceeds 500 characters.".into());
    }
    Ok(
        json!({"target": crate::managed_filter::HANDLE, "text": text, "agent_note": note, "ops": ops, "expected": obj.get("expected")}),
    )
}

fn u64_field(o: &serde_json::Map<String, Value>, key: &str, i: usize) -> Result<u64, String> {
    o.get(key)
        .and_then(Value::as_u64)
        .ok_or_else(|| format!("ops[{i}] is missing or has a non-integer \"{key}\"."))
}

fn str_field(o: &serde_json::Map<String, Value>, key: &str, i: usize) -> Result<String, String> {
    o.get(key)
        .and_then(Value::as_str)
        .filter(|s| !s.is_empty())
        .map(str::to_owned)
        .ok_or_else(|| format!("ops[{i}] is missing or has an empty \"{key}\"."))
}

/// Strict op-shape parse. Every field is required and typed; unknown ops are
/// refused with the full supported list — never guessed.
fn parse_ops(value: Option<&Value>) -> Result<Vec<Value>, String> {
    let Some(Value::Array(list)) = value else {
        return match value {
            None => Ok(Vec::new()),
            Some(_) => Err("\"ops\" must be an array of rule operations.".to_owned()),
        };
    };
    if list.len() > 64 {
        return Err("At most 64 rule operations are permitted.".into());
    }
    let mut out = Vec::new();
    for (i, op) in list.iter().enumerate() {
        let o = op
            .as_object()
            .ok_or_else(|| format!("ops[{i}] must be an object."))?;
        let kind = o
            .get("op")
            .and_then(Value::as_str)
            .ok_or_else(|| format!("ops[{i}] is missing \"op\"."))?;
        let keys: &[&str] = match kind {
            "set_action" => &["op", "rule_line", "action"],
            "set_directive" => &["op", "rule_line", "name", "value"],
            "remove_directive" => &["op", "rule_line", "name"],
            "move_rule" => &["op", "from_line", "to_line"],
            "duplicate_rule" | "delete_rule" => &["op", "rule_line"],
            "insert_base_rule" => &["op", "base_name", "action", "min_ilvl"],
            "set_overlay" => &["op", "base_names"],
            "remove_overlay" => &["op"],
            "set_continue" => &["op", "rule_line", "enabled"],
            other => return Err(format!("ops[{i}] has unknown op \"{other}\".")),
        };
        if let Some(key) = o.keys().find(|k| !keys.contains(&k.as_str())) {
            return Err(format!("ops[{i}] has unknown field \"{key}\"."));
        }
        match kind {
            "set_action" => out.push(json!({"op": kind,
                "rule_line": u64_field(o, "rule_line", i)?,
                "action": str_field(o, "action", i)?})),
            "set_directive" => {
                let name = str_field(o, "name", i)?;
                // These game directives take no arguments. An explicitly empty
                // string applies the directive; omission or null still fails.
                let value = if matches!(
                    name.as_str(),
                    "EnableDropSound"
                        | "DisableDropSound"
                        | "EnableDropSoundIfAlertSound"
                        | "DisableDropSoundIfAlertSound"
                ) && o.get("value").and_then(Value::as_str) == Some("")
                {
                    String::new()
                } else {
                    str_field(o, "value", i)?
                };
                out.push(json!({"op": kind,
                    "rule_line": u64_field(o, "rule_line", i)?,
                    "name": name, "value": value}));
            }
            "remove_directive" => out.push(json!({"op": kind,
                "rule_line": u64_field(o, "rule_line", i)?,
                "name": str_field(o, "name", i)?})),
            "move_rule" => out.push(json!({"op": kind,
                "from_line": u64_field(o, "from_line", i)?,
                "to_line": u64_field(o, "to_line", i)?})),
            "duplicate_rule" | "delete_rule" => out.push(json!({"op": kind,
                "rule_line": u64_field(o, "rule_line", i)?})),
            "insert_base_rule" => {
                let name = str_field(o, "base_name", i)?;
                let action = str_field(o, "action", i)?;
                let level = o
                    .get("min_ilvl")
                    .map(|v| {
                        v.as_u64()
                            .filter(|n| (1..=100).contains(n))
                            .ok_or("min_ilvl must be an integer from 1 to 100.")
                    })
                    .transpose()?;
                let mut normalized = json!({"op":kind,"base_name":name,"action":action});
                if let Some(level) = level {
                    normalized["min_ilvl"] = json!(level);
                }
                out.push(normalized);
            }
            "set_overlay" => {
                let names = o
                    .get("base_names")
                    .and_then(Value::as_array)
                    .filter(|v| !v.is_empty() && v.len() <= 15)
                    .ok_or("base_names must list 1–15 exact names.")?;
                if names
                    .iter()
                    .any(|v| v.as_str().is_none_or(|s| s.is_empty() || s.len() > 256))
                {
                    return Err("Invalid exact base name in overlay.".into());
                }
                out.push(json!({"op":kind,"base_names":names}));
            }
            "remove_overlay" => out.push(json!({"op":kind})),
            "set_continue" => out.push(json!({"op":kind,"rule_line":u64_field(o,"rule_line",i)?,
                "enabled":o.get("enabled").and_then(Value::as_bool).ok_or("enabled must be Boolean.")?})),
            other => {
                return Err(format!(
                    "ops[{i}] has unknown op \"{other}\"; v1.1 supports set_action, set_directive, remove_directive, move_rule, duplicate_rule, delete_rule."
                ));
            }
        }
    }
    Ok(out)
}

/// Replay rule operations over the base text, sequentially. Every failure
/// comes back with the filters crate's exact reason; nothing is guessed and
/// nothing is written.
pub fn apply_filter_ops(base: &str, ops: &Value) -> Result<String, String> {
    apply_filter_ops_catalog(base, ops, None)
}
fn apply_filter_ops_catalog(
    base: &str,
    ops: &Value,
    names: Option<&std::collections::BTreeSet<String>>,
) -> Result<String, String> {
    let mut text = base.to_owned();
    let list = parse_ops(Some(ops))?;
    for (i, op) in list.iter().enumerate() {
        let kind = op["op"].as_str().unwrap_or_default();
        let line = op["rule_line"].as_u64().unwrap_or(0) as usize;
        let doc = filters::Document::parse(&text);
        let index = |line: usize| {
            doc.blocks()
                .iter()
                .position(|b| b.line == line)
                .ok_or_else(|| {
                    format!("ops[{i}] ({kind}) was refused: no rule header on line {line}.")
                })
        };
        let result = match kind {
            "set_action" => {
                let action = match op["action"].as_str().unwrap_or_default() {
                    "Show" => filters::Action::Show,
                    "Hide" => filters::Action::Hide,
                    other => {
                        return Err(format!(
                            "ops[{i}] has unknown action \"{other}\"; use Show or Hide."
                        ));
                    }
                };
                filters::controls::set_action(&text, line, action)
            }
            "set_directive" => filters::controls::set_directive(
                &text,
                line,
                op["name"].as_str().unwrap_or_default(),
                op["value"].as_str().unwrap_or_default(),
            ),
            "remove_directive" => filters::controls::remove_directive(
                &text,
                line,
                op["name"].as_str().unwrap_or_default(),
            ),
            "move_rule" => filters::controls::move_rule(
                &text,
                index(op["from_line"].as_u64().unwrap_or(0) as usize)?,
                index(op["to_line"].as_u64().unwrap_or(0) as usize)?,
            ),
            "duplicate_rule" => filters::controls::duplicate_rule(&text, index(line)?),
            "delete_rule" => filters::controls::delete_rule(&text, index(line)?),
            "insert_base_rule" => {
                let known =
                    names.ok_or("Verified base catalog is required for inserting a rule.")?;
                let action = match op["action"].as_str() {
                    Some("Show") => filters::Action::Show,
                    Some("Hide") => filters::Action::Hide,
                    _ => return Err("Use Show or Hide for the inserted rule.".into()),
                };
                filters::controls::insert_base_rule(
                    &text,
                    op["base_name"].as_str().unwrap_or_default(),
                    |n| known.contains(n),
                    op["min_ilvl"].as_u64().map(|n| n as u16),
                    action,
                    filters::controls::Style::default(),
                )
            }
            "set_overlay" => {
                let known = names.ok_or("Verified base catalog is required for an overlay.")?;
                let selected: std::collections::BTreeSet<String> = op["base_names"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .map(|v| v.as_str().unwrap().to_owned())
                    .collect();
                if selected.iter().any(|name| !known.contains(name)) {
                    return Err(
                        "Overlay contains a base name missing from the installed catalog.".into(),
                    );
                }
                filters::overlay::derive(&text, &selected)
                    .map_err(|e| filters::controls::Error::Rejected(e.into()))
            }
            "set_continue" => filters::controls::set_continue(
                &text,
                line,
                op["enabled"].as_bool().ok_or("enabled must be Boolean.")?,
            ),
            "remove_overlay" => filters::overlay::remove(&text)
                .map_err(|e| filters::controls::Error::Rejected(e.into())),
            other => return Err(format!("ops[{i}] has unknown op \"{other}\".")),
        };
        text = result.map_err(|e| format!("ops[{i}] ({kind}) was refused: {e}"))?;
        if text.len() > MAX_BYTES || text.contains('\0') {
            return Err(format!(
                "ops[{i}] exceeded the managed filter byte limit or produced a NUL."
            ));
        }
    }
    Ok(text)
}

/// Validate proposed filter text without touching any file: parse it and
/// record honest advisory lint counts. The MCP validate_filter tool uses
/// this for a true dry run; submit_filter re-runs it through the same path.
pub fn validate_filter_text(text: &str) -> Value {
    validate_text(text, None)
}

/// Use the same exact catalog check as native Loot Filters. Diagnostics are
/// bounded in the response, but totals include every line.
fn validate_text(text: &str, names: Option<&std::collections::BTreeSet<String>>) -> Value {
    let doc = filters::Document::parse(text);
    let diagnostics = doc.lint(|n| names.is_none_or(|known| known.contains(n)));
    let errors = diagnostics
        .iter()
        .filter(|d| d.severity == filters::Severity::Error)
        .count();
    let warnings = diagnostics.len().saturating_sub(errors);
    let details: Vec<_> = diagnostics
        .iter()
        .take(32)
        .map(|d| {
            json!({
                "line":d.line,"column":d.column,"severity":format!("{:?}",d.severity),
                "message":d.message.chars().take(256).collect::<String>()
            })
        })
        .collect();
    json!({"parsed": true, "valid": errors == 0 && !doc.blocks().is_empty(),
        "lint_errors": errors, "lint_warnings": warnings, "rule_count": doc.blocks().len(),
        "catalog_checked": names.is_some(), "diagnostics":details,
        "diagnostics_truncated":diagnostics.len()>details.len(),
        "scope":"Local conservative lint; not game validation."})
}

pub fn validate_filter_catalog(text: &str, names: &std::collections::BTreeSet<String>) -> Value {
    validate_text(text, Some(names))
}

pub fn current_pin(store: &crate::Store, target: &str) -> Result<Value, String> {
    let current =
        crate::managed_filter::require_target(store, target).map_err(|e| e.to_string())?;
    Ok(pin(&current))
}
fn pin(state: &crate::managed_filter::CopyState) -> Value {
    json!({"grant":state.grant,"revision":state.revision,"sha256":state.fingerprint()})
}
pub fn read_filter_chunk(
    store: &crate::Store,
    target: &str,
    expected: Option<&Value>,
    offset: usize,
    rule_offset: usize,
) -> Result<Value, String> {
    let state = crate::managed_filter::require_target(store, target).map_err(|e| e.to_string())?;
    let actual = pin(&state);
    if expected.is_some_and(|p| p != &actual)
        || (expected.is_none() && (offset != 0 || rule_offset != 0))
    {
        return Err("Filter revision changed or missing expected pin.".into());
    }
    if offset > state.text.len() || !state.text.is_char_boundary(offset) {
        return Err("Invalid UTF-8 byte offset.".into());
    }
    let mut end = offset.saturating_add(4096).min(state.text.len());
    while !state.text.is_char_boundary(end) {
        end -= 1;
    }
    let doc = filters::Document::parse(&state.text);
    if rule_offset > doc.blocks().len() {
        return Err("Invalid rule offset.".into());
    }
    let rules: Vec<_> = doc
        .blocks()
        .iter()
        .skip(rule_offset)
        .take(64)
        .map(|b| {
            json!({
                "rule_line":b.line,"action":format!("{:?}",b.action),"continues":b.continues
            })
        })
        .collect();
    Ok(
        json!({"target":target,"expected":actual,"bytes":state.text.len(),"offset":offset,
        "text": &state.text[offset..end],"next_offset":if end<state.text.len(){Some(end)}else{None},
        "rule_count":doc.blocks().len(),"rules":rules,
        "next_rule_offset":if rule_offset+rules.len()<doc.blocks().len(){Some(rule_offset+rules.len())}else{None}}),
    )
}
pub fn pinned_text(store: &crate::Store, target: &str, expected: &Value) -> Result<String, String> {
    let state = crate::managed_filter::require_target(store, target).map_err(|e| e.to_string())?;
    if &pin(&state) != expected {
        return Err("Filter revision changed; reread the managed copy.".into());
    }
    Ok(state.text)
}

struct Prepared {
    payload: Value,
    current: crate::managed_filter::CopyState,
    text: String,
    validation: Value,
}

fn prepare(
    store: &crate::Store,
    spec: &Value,
    names: Option<&std::collections::BTreeSet<String>>,
) -> Result<Prepared, String> {
    let payload = parse_filter_spec(spec)?;
    let current = crate::managed_filter::require_target(store, crate::managed_filter::HANDLE)
        .map_err(|e| e.to_string())?;
    if !payload["expected"].is_null() && payload["expected"] != pin(&current) {
        return Err("Filter revision changed; reread the managed copy.".into());
    }
    let text = if payload["ops"].as_array().is_some_and(|v| !v.is_empty()) {
        if payload["text"]
            .as_str()
            .is_some_and(|base| base != current.text)
        {
            return Err("The supplied rule-operation base does not match the managed copy.".into());
        }
        apply_filter_ops_catalog(&current.text, &payload["ops"], names)?
    } else {
        payload["text"]
            .as_str()
            .ok_or("Replacement text is required.")?
            .to_owned()
    };
    if text.len() > MAX_BYTES || text.contains('\0') {
        return Err("Proposed filter text exceeds the cap or contains a NUL.".into());
    }
    let validation = validate_text(&text, names);
    Ok(Prepared {
        payload,
        current,
        text,
        validation,
    })
}

pub fn validate_managed_filter(store: &crate::Store, spec: &Value) -> Result<Value, String> {
    validate_managed_filter_catalog(store, spec, None)
}
pub fn validate_managed_filter_catalog(
    store: &crate::Store,
    spec: &Value,
    names: Option<&std::collections::BTreeSet<String>>,
) -> Result<Value, String> {
    let Prepared {
        current,
        validation,
        ..
    } = prepare(store, spec, names)?;
    Ok(
        json!({"target": crate::managed_filter::HANDLE, "revision": current.revision,
        "validation": validation, "note": "Dry run. Neither the managed copy nor filesystem changed."}),
    )
}

/// Submit exact reviewed bytes for the explicitly granted managed copy.
pub fn submit_filter(
    store: &crate::Store,
    dir: &Path,
    spec: &Value,
    client: &str,
) -> Result<Value, String> {
    submit_filter_catalog(store, dir, spec, client, None)
}
pub fn submit_filter_catalog(
    store: &crate::Store,
    dir: &Path,
    spec: &Value,
    client: &str,
    names: Option<&std::collections::BTreeSet<String>>,
) -> Result<Value, String> {
    let Prepared {
        payload,
        current,
        text,
        validation,
    } = prepare(store, spec, names)?;
    if validation["valid"] != true {
        return Err(format!(
            "Filter replacement must pass local syntax validation ({} errors, {} rules).",
            validation["lint_errors"], validation["rule_count"]
        ));
    }
    let id = make_id();
    let doc = json!({
        "schema": SCHEMA, "id": id, "kind": "filter", "status": "pending",
        "created_at": now_iso(), "client": client, "target": crate::managed_filter::HANDLE,
        "base_grant": current.grant, "base_revision": current.revision, "base_sha256": current.fingerprint(),
        "text": text, "ops": payload["ops"], "agent_note": payload["agent_note"],
        "current_bytes": current.text.len(), "validation": validation,
        "warnings": if validation["lint_errors"].as_u64().unwrap_or(0) > 0 {
            vec![json!(format!("The proposed text carries {} parser lint error(s); review before approving.", validation["lint_errors"]))]
        } else { Vec::new() },
    });
    std::fs::create_dir_all(dir).map_err(|e| format!("Cannot open the proposal inbox: {e}"))?;
    let bytes = serde_json::to_vec_pretty(&doc).map_err(|e| e.to_string())?;
    write_atomic(&dir.join(format!("{id}.json")), &bytes)
        .map_err(|e| format!("Cannot store the proposal: {e}"))?;
    Ok(doc)
}

fn now_iso() -> String {
    // Same informal timestamp shape the build inbox uses.
    let secs = now_unix() / 1_000_000_000;
    format!("unix:{secs}")
}

/// List proposals (optionally filtered by status). Kind-agnostic: build and
/// filter proposals share the inbox.
pub fn list(dir: &Path, status: Option<&str>) -> Result<(Vec<Value>, usize), String> {
    let entries = std::fs::read_dir(dir).map_err(|e| format!("Inbox unreadable: {e}"))?;
    let mut docs = Vec::new();
    let mut skipped = 0;
    for entry in entries.flatten() {
        let path = entry.path();
        if path.extension().and_then(|e| e.to_str()) != Some("json") {
            continue;
        }
        match std::fs::read(&path)
            .map_err(|e| e.to_string())
            .and_then(|b| serde_json::from_slice::<Value>(&b).map_err(|e| e.to_string()))
        {
            Ok(doc) => {
                if doc["kind"].as_str() == Some("filter")
                    && status.is_some_and(|s| doc["status"].as_str() != Some(s))
                {
                    continue;
                }
                docs.push(doc);
            }
            Err(_) => skipped += 1,
        }
    }
    docs.sort_by(|a, b| {
        a["id"]
            .as_str()
            .unwrap_or("")
            .cmp(b["id"].as_str().unwrap_or(""))
    });
    Ok((docs, skipped))
}

fn valid_id(id: &str) -> bool {
    if id.len() > 96 {
        return false;
    }
    let Some((time, suffix)) = id.strip_prefix("p-").and_then(|s| s.split_once('-')) else {
        return false;
    };
    !time.is_empty()
        && !suffix.is_empty()
        && time.bytes().all(|b| b.is_ascii_digit())
        && suffix.bytes().all(|b| b.is_ascii_digit())
}

/// Never resolves caller-supplied path components.
pub fn get(dir: &Path, id: &str) -> Result<Option<Value>, String> {
    if !valid_id(id) {
        return Err("Invalid proposal ID.".into());
    }
    let path = dir.join(format!("{id}.json"));
    match std::fs::read(path) {
        Ok(bytes) => serde_json::from_slice(&bytes)
            .map(Some)
            .map_err(|e| e.to_string()),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(e.to_string()),
    }
}

pub fn get_filter_status(
    store: &crate::Store,
    dir: &Path,
    id: &str,
) -> Result<Option<Value>, String> {
    let Some(mut doc) = get(dir, id)?.filter(|d| d["kind"] == "filter") else {
        return Ok(None);
    };
    if doc["status"] == "approved"
        && let Some(receipt) =
            crate::managed_filter::receipt(&store.db, id).map_err(|e| e.to_string())?
    {
        doc["status"] = json!("applied");
        doc["applied"] = receipt;
        if let Some(fields) = doc.as_object_mut() {
            fields.remove("last_apply_error");
        }
    }
    // Status is not a read API for the pending/revoked editor copy itself.
    if let Some(fields) = doc.as_object_mut() {
        fields.remove("text");
    }
    Ok(Some(doc))
}

/// Approve or reject. Works on any kind (shared with the build proposals).
pub fn decide_filter(
    dir: &Path,
    id: &str,
    approve: bool,
    note: Option<&str>,
) -> Result<Value, String> {
    let mut doc = get(dir, id)?.ok_or_else(|| format!("Proposal \"{id}\" does not exist."))?;
    if doc["status"].as_str() != Some("pending") {
        return Err(format!(
            "Proposal \"{id}\" is already {}.",
            doc["status"].as_str().unwrap_or("decided")
        ));
    }
    doc["status"] = json!(if approve { "approved" } else { "rejected" });
    doc["decided_at"] = json!(now_iso());
    if let Some(n) = note {
        doc["decision_note"] = json!(n);
    }
    write_atomic(
        &dir.join(format!("{id}.json")),
        serde_json::to_vec_pretty(&doc)
            .map_err(|e| e.to_string())?
            .as_slice(),
    )
    .map_err(|e| e.to_string())?;
    Ok(doc)
}

/// Update only the owner-granted app copy; export is a separate manual action.
pub fn apply_filter(store: &crate::Store, dir: &Path, id: &str) -> Result<Value, String> {
    apply_filter_with_projection(store, dir, id, |doc| {
        let bytes = serde_json::to_vec_pretty(doc).map_err(|e| e.to_string())?;
        write_atomic(&dir.join(format!("{id}.json")), &bytes).map_err(|e| e.to_string())
    })
}

fn apply_filter_with_projection(
    store: &crate::Store,
    dir: &Path,
    id: &str,
    persist_status: impl FnOnce(&Value) -> Result<(), String>,
) -> Result<Value, String> {
    let mut doc = get(dir, id)?.ok_or_else(|| format!("Proposal \"{id}\" does not exist."))?;
    if doc["kind"] != "filter" || doc["status"] != "approved" {
        return Err("The filter proposal must be approved before applying.".into());
    }
    let summary = match crate::managed_filter::apply_approved(store, id, &doc) {
        Ok(summary) => summary,
        Err(e) => {
            let reason = e.to_string();
            doc["last_apply_error"] = json!(reason);
            let _ = persist_status(&doc);
            // Preserve the owner's existing approval for a safe same-ID
            // retry. A stale grant or revision will still be refused.
            return Err(reason);
        }
    };
    doc["status"] = json!("applied");
    doc["decided_at"] = json!(now_iso());
    doc["applied"] = summary.clone();
    if let Some(fields) = doc.as_object_mut() {
        fields.remove("last_apply_error");
    }
    // SQLite already committed the copy, previous bytes and outcome in one
    // transaction. The inbox copy cannot turn that success into a failure.
    let _ = persist_status(&doc);
    Ok(summary)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Store, managed_filter};
    const ORIGINAL: &str = "Show\r\n    Class \"Ring\"\r\n";
    const REPLACEMENT: &str = "Hide\n    Class \"Amulet\"\n";
    fn setup() -> (Store, PathBuf) {
        let path = std::env::temp_dir().join(format!("managed-filter-tests-{}", now_unix()));
        std::fs::create_dir_all(&path).unwrap();
        (Store::open(&path.join("db.sqlite")).unwrap(), path)
    }
    fn spec(target: &str, text: &str) -> Value {
        json!({"schema":SCHEMA, "kind":"filter", "target":target, "text":text})
    }

    #[test]
    fn exact_handle_denies_paths_canonical_spellings_and_symlink_parents() {
        let (store, dir) = setup();
        let correct = spec(managed_filter::HANDLE, REPLACEMENT);
        assert!(
            submit_filter(&store, &dir, &correct, "fixture")
                .unwrap_err()
                .contains("No MCP filter copy")
        );
        let outside = dir.join("other");
        std::fs::create_dir(&outside).unwrap();
        let original = outside.join("real.filter");
        std::fs::write(&original, ORIGINAL).unwrap();
        std::os::unix::fs::symlink(&outside, dir.join("redirect")).unwrap();
        managed_filter::grant_copy(&store, ORIGINAL).unwrap();
        for path in [
            "Managed-filter",
            " managed-filter",
            "./managed-filter",
            original.to_str().unwrap(),
            dir.join("redirect/real.filter").to_str().unwrap(),
        ] {
            assert!(validate_managed_filter(&store, &spec(path, REPLACEMENT)).is_err());
            assert!(submit_filter(&store, &dir, &spec(path, REPLACEMENT), "fixture").is_err());
        }
        assert!(get_filter_status(&store, &dir, "not-a-proposal-id").is_err());
        assert_eq!(std::fs::read_to_string(original).unwrap(), ORIGINAL);
        assert!(submit_filter(&store, &dir, &correct, "fixture").is_ok());
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn rule_ops_replay_exact_granted_bytes_and_refuse_invalid_ops() {
        let (store, dir) = setup();
        managed_filter::grant_copy(&store, ORIGINAL).unwrap();
        let mut s = spec(managed_filter::HANDLE, ORIGINAL);
        s["ops"] = json!([{"op":"set_action","rule_line":1,"action":"Hide"}]);
        let valid = validate_managed_filter(&store, &s).unwrap();
        assert_eq!(valid["revision"], 1);
        let doc = submit_filter(&store, &dir, &s, "fixture").unwrap();
        assert_eq!(doc["text"], ORIGINAL.replacen("Show", "Hide", 1));
        s["text"] = json!(REPLACEMENT);
        assert!(
            submit_filter(&store, &dir, &s, "fixture")
                .unwrap_err()
                .contains("does not match")
        );
        s.as_object_mut().unwrap().remove("text");
        for (op, expected) in [
            (
                json!({"op":"set_action","rule_line":99,"action":"Hide"}),
                "refused",
            ),
            (
                json!({"op":"set_action","rule_line":1,"action":"Wear"}),
                "unknown action",
            ),
            (json!({"op":"teleport","rule_line":1}), "unknown op"),
        ] {
            s["ops"] = json!([op]);
            assert!(
                submit_filter(&store, &dir, &s, "fixture")
                    .unwrap_err()
                    .contains(expected)
            );
        }
        assert!(
            submit_filter(
                &store,
                &dir,
                &spec(managed_filter::HANDLE, &"S".repeat(MAX_BYTES + 1)),
                "fixture"
            )
            .is_err()
        );
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn owner_approval_receipt_and_copy_commit_once_or_not_at_all() {
        let (store, dir) = setup();
        managed_filter::grant_copy(&store, ORIGINAL).unwrap();
        let input = spec(managed_filter::HANDLE, REPLACEMENT);
        let before = submit_filter(&store, &dir, &input, "fixture").unwrap();
        let id = before["id"].as_str().unwrap();
        assert!(apply_filter(&store, &dir, id).is_err());
        assert_eq!(
            managed_filter::editor_copy(&store).unwrap().as_deref(),
            Some(ORIGINAL)
        );
        decide_filter(&dir, id, true, None).unwrap();
        store
            .db
            .execute_batch(
                "CREATE TEMP TRIGGER fail_filter_receipt
            BEFORE INSERT ON managed_filter_receipts
            BEGIN SELECT RAISE(ABORT, 'fixture receipt failure'); END;",
            )
            .unwrap();
        assert!(
            apply_filter(&store, &dir, id)
                .unwrap_err()
                .contains("fixture receipt failure")
        );
        assert_eq!(
            managed_filter::editor_copy(&store).unwrap().as_deref(),
            Some(ORIGINAL)
        );
        assert!(managed_filter::receipt(&store.db, id).unwrap().is_none());
        let failed = get_filter_status(&store, &dir, id).unwrap().unwrap();
        assert_eq!(failed["status"], "approved");
        assert!(
            failed["last_apply_error"]
                .as_str()
                .unwrap()
                .contains("fixture receipt failure")
        );
        store
            .db
            .execute_batch("DROP TRIGGER fail_filter_receipt")
            .unwrap();
        let first = apply_filter_with_projection(&store, &dir, id, |_| {
            Err("fixture: inbox projection could not be written".into())
        })
        .unwrap();
        assert_eq!(get(&dir, id).unwrap().unwrap()["status"], "approved");
        let result = get_filter_status(&store, &dir, id).unwrap().unwrap();
        assert_eq!(result["status"], "applied");
        assert_eq!(result["applied"], first);
        assert!(result["last_apply_error"].is_null());
        assert_eq!(apply_filter(&store, &dir, id).unwrap(), first);
        assert!(apply_filter(&store, &dir, id).is_err());
        assert_eq!(first["revision"], 2);
        assert_eq!(
            managed_filter::editor_copy(&store).unwrap().as_deref(),
            Some(REPLACEMENT)
        );
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn pending_rejected_revoked_regranted_and_stale_proposals_do_not_write() {
        let (store, dir) = setup();
        managed_filter::grant_copy(&store, ORIGINAL).unwrap();
        let enqueue = || {
            submit_filter(
                &store,
                &dir,
                &spec(managed_filter::HANDLE, REPLACEMENT),
                "fixture",
            )
            .unwrap()
        };
        let p = enqueue();
        let id = p["id"].as_str().unwrap();
        decide_filter(&dir, id, false, None).unwrap();
        assert!(apply_filter(&store, &dir, id).is_err());
        let approved = enqueue();
        let id = approved["id"].as_str().unwrap();
        decide_filter(&dir, id, true, None).unwrap();
        managed_filter::revoke_copy(&store).unwrap();
        assert!(apply_filter(&store, &dir, id).is_err());
        managed_filter::grant_copy(&store, ORIGINAL).unwrap();
        assert!(
            apply_filter(&store, &dir, id)
                .unwrap_err()
                .contains("stale")
        );
        let p = enqueue();
        let id = p["id"].as_str().unwrap();
        decide_filter(&dir, id, true, None).unwrap();
        store
            .db
            .execute(
                "UPDATE managed_filter_copy SET source='Show' WHERE singleton=0",
                [],
            )
            .unwrap();
        assert!(
            apply_filter(&store, &dir, id)
                .unwrap_err()
                .contains("stale")
        );
        assert_eq!(
            managed_filter::editor_copy(&store).unwrap().as_deref(),
            Some("Show")
        );
        std::fs::remove_dir_all(dir).unwrap();
    }
}
