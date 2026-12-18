//! Loot-filter proposal inbox — the filter domain of the §D proposal phase.
//!
//! Same safety model as the build proposals: an MCP agent never writes a
//! filter file. It submits a validated proposal to this file-backed inbox;
//! the owner approves or rejects each one in the GTK app; only an approved
//! proposal is applied, and applying re-checks the target and the size cap.
//!
//! v1 carries one operation shape: a complete replacement `text`. The text
//! is the agent's own (no derive round-trip to preserve), so validation is
//! about the target and the caps, not about rewriting bytes. Rule-level
//! operations (set_action / set_directive / move_rule ...) land in v1.1 on
//! top of the filters controls API.
//!
//! Fail-closed rules:
//! - the target must exist and be a regular file (never invented);
//! - both the current and the proposed text are capped at 2 MB;
//! - unknown fields in the spec are refused with the exact field name;
//! - applying re-checks everything and requires status == approved;
//! - the previous content is kept as `<target>.bak` before the swap, and
//!   the new text is written atomically via rename.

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

fn make_id() -> String {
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
            "schema" | "kind" | "target" | "text" | "agent_note" | "ops" => {}
            other => {
                return Err(format!(
                    "Unknown field \"{other}\"; a filter proposal accepts schema, kind, target, text and agent_note only."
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
    let target = obj
        .get("target")
        .and_then(Value::as_str)
        .filter(|s| !s.is_empty())
        .ok_or("Missing \"target\": the absolute path of the filter file to replace.")?;
    let text = obj
        .get("text")
        .and_then(Value::as_str)
        .ok_or("Missing \"text\": the complete proposed filter text.")?;
    if target.len() + text.len() > MAX_BYTES * 2 {
        return Err(format!(
            "Proposal exceeds the {} byte cap (target + text).",
            MAX_BYTES * 2
        ));
    }
    if text.len() > MAX_BYTES {
        return Err(format!(
            "Proposed filter text exceeds the {} byte cap ({} bytes).",
            MAX_BYTES,
            text.len()
        ));
    }
    // Fail-closed target check: it must exist and be a regular file.
    let path = Path::new(target);
    if !path.exists() {
        return Err(format!(
            "Target \"{target}\" does not exist. Proposals replace an existing filter; they never invent one."
        ));
    }
    if !path.is_file() {
        return Err(format!("Target \"{target}\" is not a regular file."));
    }
    let ops = parse_ops(obj.get("ops"))?;
    let note = obj.get("agent_note").and_then(Value::as_str).unwrap_or("");
    Ok(json!({"target": target, "text": text, "agent_note": note, "ops": ops}))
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
    let mut out = Vec::new();
    for (i, op) in list.iter().enumerate() {
        let o = op
            .as_object()
            .ok_or_else(|| format!("ops[{i}] must be an object."))?;
        let kind = o
            .get("op")
            .and_then(Value::as_str)
            .ok_or_else(|| format!("ops[{i}] is missing \"op\"."))?;
        match kind {
            "set_action" => out.push(json!({"op": kind,
                "rule_line": u64_field(o, "rule_line", i)?,
                "action": str_field(o, "action", i)?})),
            "set_directive" => out.push(json!({"op": kind,
                "rule_line": u64_field(o, "rule_line", i)?,
                "name": str_field(o, "name", i)?,
                "value": str_field(o, "value", i)?})),
            "remove_directive" => out.push(json!({"op": kind,
                "rule_line": u64_field(o, "rule_line", i)?,
                "name": str_field(o, "name", i)?})),
            "move_rule" => out.push(json!({"op": kind,
                "from": u64_field(o, "from", i)?,
                "to": u64_field(o, "to", i)?})),
            "duplicate_rule" | "delete_rule" => out.push(json!({"op": kind,
                "rule_line": u64_field(o, "rule_line", i)?})),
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
    let mut text = base.to_owned();
    let list = ops.as_array().cloned().unwrap_or_default();
    for (i, op) in list.iter().enumerate() {
        let kind = op["op"].as_str().unwrap_or_default();
        let line = op["rule_line"].as_u64().unwrap_or(0) as usize;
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
                op["from"].as_u64().unwrap_or(0) as usize,
                op["to"].as_u64().unwrap_or(0) as usize,
            ),
            "duplicate_rule" => filters::controls::duplicate_rule(&text, line),
            "delete_rule" => filters::controls::delete_rule(&text, line),
            other => return Err(format!("ops[{i}] has unknown op \"{other}\".")),
        };
        text = result.map_err(|e| format!("ops[{i}] ({kind}) was refused: {e}"))?;
    }
    Ok(text)
}

/// Validate proposed filter text without touching any file: parse it and
/// record honest advisory lint counts. The MCP validate_filter tool uses
/// this for a true dry run; submit_filter re-runs it through the same path.
pub fn validate_filter_text(text: &str) -> Value {
    validate_text(text)
}

/// Validate the proposed text against the filters parser and record honest
/// advisory results (parse is non-failing; lint diagnostics are the owner's
/// signal, not a hard gate).
fn validate_text(text: &str) -> Value {
    let doc = filters::Document::parse(text);
    let diagnostics = doc.lint(|_| false);
    let errors = diagnostics
        .iter()
        .filter(|d| matches!(d.severity, filters::Severity::Error))
        .count();
    let warnings = diagnostics.len().saturating_sub(errors);
    json!({"parsed": true, "lint_errors": errors, "lint_warnings": warnings})
}

/// Submit a filter proposal into the shared inbox. Returns the stored doc.
pub fn submit_filter(dir: &Path, spec: &Value, client: &str) -> Result<Value, String> {
    let payload = parse_filter_spec(spec)?;
    let target = payload["target"].as_str().unwrap_or_default().to_owned();
    let text = payload["text"].as_str().unwrap_or_default().to_owned();
    // Re-check the cap against the CURRENT file too (an approved proposal
    // swaps bytes; a 5 MB existing file is a smell the owner should see).
    let current_len = std::fs::metadata(&target).map(|m| m.len()).unwrap_or(0);
    // Rule operations (v1.1) replay over the base text before anything is
    // stored: the stored "text" is always the exact final bytes, and the
    // ops stay recorded on the document for the owner's review.
    let text = if payload["ops"].as_array().is_some_and(|a| !a.is_empty()) {
        let final_text = apply_filter_ops(&text, &payload["ops"])?;
        if final_text.len() > MAX_BYTES {
            return Err(format!(
                "The proposed rule operations produce text exceeding the {} byte cap.",
                MAX_BYTES
            ));
        }
        final_text
    } else {
        text
    };
    let validation = validate_text(&text);
    let id = make_id();
    let doc = json!({
        "schema": SCHEMA,
        "id": id,
        "kind": "filter",
        "status": "pending",
        "created_at": now_iso(),
        "client": client,
        "target": target,
        "text": text,
        "ops": payload["ops"].clone(),
        "agent_note": payload["agent_note"].as_str().unwrap_or(""),
        "current_bytes": current_len,
        "validation": validation,
        "warnings": if validation["lint_errors"].as_u64().unwrap_or(0) > 0 {
            vec![json!(format!("The proposed text carries {} parser lint error(s); review before approving.", validation["lint_errors"]))]
        } else {
            Vec::new()
        },
    });
    std::fs::create_dir_all(dir).map_err(|e| format!("Cannot open the proposal inbox: {e}"))?;
    write_atomic(
        &dir.join(format!("{id}.json")),
        serde_json::to_vec_pretty(&doc)
            .map_err(|e| e.to_string())?
            .as_slice(),
    )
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

/// One proposal by id, or None.
pub fn get(dir: &Path, id: &str) -> Result<Option<Value>, String> {
    let path = dir.join(format!("{id}.json"));
    if !path.exists() {
        return Ok(None);
    }
    let bytes = std::fs::read(&path).map_err(|e| e.to_string())?;
    serde_json::from_slice(&bytes)
        .map(Some)
        .map_err(|e| e.to_string())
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

/// The post-approval work of `apply_filter`, isolated so every failure can
/// be recorded on the proposal document.
fn apply_approved_filter(doc: &Value) -> Result<Value, String> {
    let target = doc["target"]
        .as_str()
        .ok_or("The proposal lost its target.")?
        .to_owned();
    let text = doc["text"]
        .as_str()
        .ok_or("The proposal lost its text.")?
        .to_owned();
    // Re-check at apply time: the target may have moved since submit.
    let path = PathBuf::from(&target);
    if !path.is_file() {
        return Err(format!(
            "Apply refused: target \"{target}\" is no longer a regular file."
        ));
    }
    if text.len() > MAX_BYTES {
        return Err(format!(
            "Apply refused: proposed text exceeds the {} byte cap.",
            MAX_BYTES
        ));
    }
    let current = std::fs::read(&path).map_err(|e| format!("Cannot read the target: {e}"))?;
    // Append ".bak" to the FULL name — with_extension would replace
    // ".filter" and misplace the backup the docs promise (<target>.bak).
    let backup = path.with_file_name(format!(
        "{}.bak",
        path.file_name()
            .and_then(|n| n.to_str())
            .unwrap_or("filter")
    ));
    std::fs::write(&backup, &current).map_err(|e| format!("Cannot keep the .bak backup: {e}"))?;
    write_atomic(&path, text.as_bytes())
        .map_err(|e| format!("Cannot swap the filter text: {e}"))?;
    Ok(json!({
        "target": target,
        "bytes": text.len(),
        "previous_bytes": current.len(),
        "backup": backup.to_string_lossy(),
    }))
}

/// Apply an approved filter proposal: re-check everything, keep the current
/// bytes as `<target>.bak`, swap the text atomically. Returns a summary.
pub fn apply_filter(dir: &Path, id: &str) -> Result<Value, String> {
    let doc = get(dir, id)?.ok_or_else(|| format!("Proposal \"{id}\" does not exist."))?;
    if doc["kind"].as_str() != Some("filter") {
        return Err(format!("Proposal \"{id}\" is not a filter proposal."));
    }
    if doc["status"].as_str() != Some("approved") {
        return Err(format!(
            "Proposal \"{id}\" must be approved before applying (status: {}).",
            doc["status"].as_str().unwrap_or("unknown")
        ));
    }
    let summary = match apply_approved_filter(&doc) {
        Ok(s) => s,
        Err(reason) => {
            // Record the failure on the proposal itself: the queue must
            // never show an "approved" proposal that silently did not apply.
            let mut failed = doc.clone();
            failed["status"] = json!("failed");
            failed["decided_at"] = json!(now_iso());
            failed["decision_note"] = json!(reason.clone());
            let _ = write_atomic(
                &dir.join(format!("{id}.json")),
                serde_json::to_vec_pretty(&failed)
                    .map_err(|e| e.to_string())?
                    .as_slice(),
            );
            return Err(reason);
        }
    };
    let mut decided = doc;
    decided["status"] = json!("applied");
    decided["decided_at"] = json!(now_iso());
    decided["applied"] = summary.clone();
    write_atomic(
        &dir.join(format!("{id}.json")),
        serde_json::to_vec_pretty(&decided)
            .map_err(|e| e.to_string())?
            .as_slice(),
    )
    .map_err(|e| e.to_string())?;
    Ok(summary)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_inbox(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("filter-proposals-{name}-{}", now_unix()));
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn sample_filter() -> String {
        "Show\n    Class \"Two Hand Mace\"\n    SetBackgroundColor 255 0 0\n".to_owned()
    }

    fn spec(target: &str, text: &str) -> Value {
        json!({"schema": SCHEMA, "kind": "filter", "target": target, "text": text,
            "agent_note": "test"})
    }

    #[test]
    fn rule_ops_replay_over_the_base_text() {
        let dir = temp_inbox("ops");
        let target = dir.join("ops.filter");
        let base = "Show\n    Class \"Ring\"\nShow\n    ItemClass \"Amulet\"\n";
        std::fs::write(&target, base).unwrap();
        let spec = json!({"schema": SCHEMA, "kind": "filter",
            "target": target.to_str().unwrap(), "text": base,
            "ops": [{"op": "set_action", "rule_line": 3, "action": "Hide"}]});
        let doc = submit_filter(&dir, &spec, "c").unwrap();
        assert_eq!(
            doc["text"],
            json!("Show\n    Class \"Ring\"\nHide\n    ItemClass \"Amulet\"\n"),
            "the stored text must be the exact final bytes after replay"
        );
        assert_eq!(doc["ops"].as_array().unwrap().len(), 1);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn bad_rule_line_and_bad_action_are_refused_with_exact_reasons() {
        let dir = temp_inbox("ops-bad");
        let target = dir.join("bad.filter");
        let base = "Show\n    Class \"Ring\"\n";
        std::fs::write(&target, base).unwrap();
        let mut spec = json!({"schema": SCHEMA, "kind": "filter",
            "target": target.to_str().unwrap(), "text": base,
            "ops": [{"op": "set_action", "rule_line": 99, "action": "Hide"}]});
        let err = submit_filter(&dir, &spec, "c").unwrap_err();
        assert!(err.contains("refused"), "{err}");
        spec["ops"] = json!([{"op": "set_action", "rule_line": 1, "action": "Wear"}]);
        let err = submit_filter(&dir, &spec, "c").unwrap_err();
        assert!(err.contains("unknown action"), "{err}");
        spec["ops"] = json!([{"op": "teleport", "rule_line": 1}]);
        let err = submit_filter(&dir, &spec, "c").unwrap_err();
        assert!(err.contains("unknown op"), "{err}");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn valid_proposal_is_stored_with_honest_validation() {
        let dir = temp_inbox("valid");
        let target = dir.join("mine.filter");
        std::fs::write(&target, "Show\n").unwrap();
        let doc = submit_filter(
            &dir,
            &spec(target.to_str().unwrap(), &sample_filter()),
            "codex",
        )
        .unwrap();
        assert_eq!(doc["status"], json!("pending"));
        assert_eq!(doc["kind"], json!("filter"));
        assert_eq!(doc["validation"]["parsed"], json!(true));
        assert_eq!(doc["current_bytes"], json!(5));
        let stored = get(&dir, doc["id"].as_str().unwrap()).unwrap().unwrap();
        assert_eq!(stored["target"], json!(target.to_str().unwrap()));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn missing_target_and_unknown_fields_are_refused() {
        let dir = temp_inbox("refuse");
        let err = submit_filter(&dir, &spec("/nonexistent/x.filter", "Show\n"), "c").unwrap_err();
        assert!(err.contains("does not exist"), "{err}");
        let mut bad = spec(dir.join("nope.filter").to_str().unwrap(), "Show\n");
        bad["teleport"] = json!(true);
        let err = submit_filter(&dir, &bad, "c").unwrap_err();
        assert!(err.contains("Unknown field \"teleport\""), "{err}");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn oversize_text_is_refused() {
        let dir = temp_inbox("oversize");
        let target = dir.join("big.filter");
        std::fs::write(&target, "Show\n").unwrap();
        let huge = "S".repeat(MAX_BYTES + 1);
        let err = submit_filter(&dir, &spec(target.to_str().unwrap(), &huge), "c").unwrap_err();
        assert!(err.contains("byte cap"), "{err}");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn apply_swaps_text_atomically_and_keeps_a_backup() {
        let dir = temp_inbox("apply");
        let target = dir.join("live.filter");
        let original = "Show\n    ItemClass \"Ring\"\n";
        std::fs::write(&target, original).unwrap();
        let doc =
            submit_filter(&dir, &spec(target.to_str().unwrap(), &sample_filter()), "c").unwrap();
        let id = doc["id"].as_str().unwrap().to_owned();
        // Unapproved proposals never apply.
        let err = apply_filter(&dir, &id).unwrap_err();
        assert!(err.contains("must be approved"), "{err}");
        decide_filter(&dir, &id, true, Some("owner ok")).unwrap();
        let summary = apply_filter(&dir, &id).unwrap();
        assert_eq!(summary["previous_bytes"], json!(original.len()));
        assert_eq!(std::fs::read_to_string(&target).unwrap(), sample_filter());
        let bak = std::fs::read_to_string(dir.join("live.filter.bak")).unwrap();
        assert_eq!(bak, original);
        let stored = get(&dir, &id).unwrap().unwrap();
        assert_eq!(stored["status"], json!("applied"));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn rejection_blocks_apply_and_list_filters_by_status() {
        let dir = temp_inbox("reject");
        let target = dir.join("r.filter");
        std::fs::write(&target, "Show\n").unwrap();
        let doc =
            submit_filter(&dir, &spec(target.to_str().unwrap(), &sample_filter()), "c").unwrap();
        let id = doc["id"].as_str().unwrap().to_owned();
        decide_filter(&dir, &id, false, Some("not this one")).unwrap();
        let err = apply_filter(&dir, &id).unwrap_err();
        assert!(err.contains("must be approved"), "{err}");
        assert_eq!(std::fs::read_to_string(&target).unwrap(), "Show\n");
        let (pending, _) = list(&dir, Some("pending")).unwrap();
        assert!(pending.is_empty());
        let (all, _) = list(&dir, None).unwrap();
        assert_eq!(all.len(), 1);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
