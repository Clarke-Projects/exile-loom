//! Additive MCP reads. Tool arguments are data, never filesystem paths.
use serde_json::{Value, json};
use std::io::Read;
use std::path::Path;

pub fn unavailable(code: &str, message: &str) -> Value {
    json!({"status":"unavailable","reason":{"code":code,"message":message}})
}

pub fn snapshot_id(verified_path: &Path) -> Option<String> {
    let mut bytes = Vec::new();
    std::fs::File::open(verified_path.join("manifest.json"))
        .ok()?
        .take(65_537)
        .read_to_end(&mut bytes)
        .ok()?;
    if bytes.len() > 65_536 {
        return None;
    }
    let manifest: Value = serde_json::from_slice(&bytes).ok()?;
    let id = manifest["id"].as_str()?;
    [
        catalog::DATASET,
        catalog::PATCH_100C_SNAPSHOT,
        catalog::PATCH_100C_V3_SNAPSHOT,
    ]
    .contains(&id)
    .then(|| id.to_owned())
}

pub fn patch_diff(
    baseline: Option<&Path>,
    active: Option<&Path>,
    requested_from: &str,
    requested_to: &str,
) -> Value {
    let Some(baseline) = baseline else {
        return unavailable(
            "patch_baseline_not_configured",
            "The operator must configure the verified packaged baseline with --patch-baseline; no client-supplied paths are accepted.",
        );
    };
    let Some(active) = active else {
        return unavailable(
            "patch_snapshot_not_configured",
            "No verified active catalog was configured.",
        );
    };
    let Some(active_id) = snapshot_id(active) else {
        return unavailable(
            "patch_snapshot_identity_unavailable",
            "The active catalog manifest could not be read.",
        );
    };
    if requested_from != catalog::DATASET
        || requested_to != active_id
        || active_id == catalog::DATASET
    {
        return json!({
            "status":"unavailable",
            "reason":{"code":"exact_patch_pair_unavailable",
                "message":"Only the configured packaged baseline and distinct active supported snapshot can be compared."},
            "verifiedBaseline":catalog::DATASET,
            "activeSnapshot":active_id
        });
    }
    let verified = match active_id.as_str() {
        catalog::PATCH_100C_SNAPSHOT => catalog::verify_supported_100c(active),
        catalog::PATCH_100C_V3_SNAPSHOT => catalog::verify_supported_100c_v3(active),
        _ => {
            return unavailable(
                "patch_snapshot_identity_unavailable",
                "The active catalog is not a supported patch snapshot.",
            );
        }
    };
    if verified.is_err() || catalog::verify_base(baseline).is_err() {
        return unavailable(
            "patch_snapshot_verification_failed",
            "One of the configured catalog snapshots did not pass its compiled integrity checks.",
        );
    }
    let Ok(report) = catalog::candidate::compare(baseline, active) else {
        return unavailable(
            "patch_diff_comparison_failed",
            "The native catalog comparison could not read the verified pair.",
        );
    };
    if !report.reviewable || report.candidate_id.as_deref() != Some(&active_id) {
        return unavailable(
            "patch_diff_comparison_blocked",
            "The native catalog comparison found a blocked table or snapshot identity mismatch.",
        );
    }
    let tables: Vec<_> = report.tables.into_iter().map(|t| {
        json!({"module":t.module,"table":t.table, "fromRows":t.baseline_count,"toRows":t.candidate_count,
               "added":t.added,"removed":t.removed,"changed":t.changed,
               "addedExamples":t.added_examples,"removedExamples":t.removed_examples,"changedExamples":t.changed_examples})
    }).collect();
    json!({"status":"available","fromSnapshot":catalog::DATASET,"toSnapshot":active_id,
           "scope":"Canonical rows in two verified local catalogs; not a full game patch or publication history.",
           "examplesPerChangeTypeAtMost":8,"tables":tables})
}
