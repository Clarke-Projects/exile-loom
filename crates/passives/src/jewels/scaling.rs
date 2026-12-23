//! Numeric effect edits attested against the installed game's typed stat
//! records and pinned tree descriptions. The compact proof table contains
//! only original-line digests, graph/effect IDs and numeric/grammatical
//! substitutions, not the original descriptions or raw game data.
//!
//! Loaded only for a non-100% passive effect. A missing proof is an explicit
//! calculation error, never an unchanged unscaled passive.
use serde_json::Value;
use sha2::{Digest, Sha256};
use std::sync::OnceLock;

const SOURCE: &str = include_str!("scaling_proofs.json");
const SHA: &str = "e5bd316418f77a6b10f9c8b508159fccad0138beca422b722962b13ef1d411b1";
static PROOFS: OnceLock<Result<Value, String>> = OnceLock::new();

fn proofs() -> Result<&'static Value, String> {
    PROOFS
        .get_or_init(|| {
            if format!("{:x}", Sha256::digest(SOURCE.as_bytes())) != SHA {
                return Err("The passive-effect proof table has an unexpected digest.".into());
            }
            let raw: Value = serde_json::from_str(SOURCE).map_err(|e| e.to_string())?;
            if raw["schema"] != 1 {
                return Err("Unsupported passive-effect proof schema.".into());
            }
            Ok(raw)
        })
        .as_ref()
        .map_err(Clone::clone)
}

fn unresolved(node: &str, factor: u16) -> String {
    format!(
        "Passive #{node} has no verified {factor}% effect translation for its exact class and stats."
    )
}

/// Apply attested byte edits for the exact class-resolved passive. Only a
/// source-verified zero contribution is omitted. Fixed booleans and literal
/// conditions are not multiplied. UTF-8 boundaries and ranges are checked.
pub fn scale_lines(
    class: &str,
    node: &str,
    lines: &[String],
    factor: u16,
) -> Result<Vec<String>, String> {
    if factor == 100 {
        return Ok(lines.to_vec());
    }
    let raw = proofs()?;
    if !raw["factors"]
        .as_array()
        .is_some_and(|values| values.iter().any(|v| v.as_u64() == Some(u64::from(factor))))
    {
        return Err(unresolved(node, factor));
    }
    let id = raw["class_overrides"][class][node].as_str().unwrap_or(node);
    let keys = raw["nodes"][id]
        .as_array()
        .filter(|keys| keys.len() == lines.len())
        .ok_or_else(|| unresolved(node, factor))?;
    let key = factor.to_string();
    let mut output = Vec::new();
    for (line, proof_key) in lines.iter().zip(keys) {
        let recipe = &raw["recipes"][proof_key.as_str().ok_or_else(|| unresolved(node, factor))?];
        if recipe["h"].as_str() != Some(format!("{:x}", Sha256::digest(line.as_bytes())).as_str()) {
            return Err(unresolved(node, factor));
        }
        if recipe["f"] == true {
            output.push(line.clone());
            continue;
        }
        let patches = recipe["p"]
            .get(&key)
            .ok_or_else(|| unresolved(node, factor))?;
        if patches.is_null() {
            continue;
        }
        let mut current = line.clone();
        let mut bound = current.len();
        for patch in patches
            .as_array()
            .ok_or_else(|| unresolved(node, factor))?
            .iter()
            .rev()
        {
            let from = patch[0]
                .as_u64()
                .and_then(|v| usize::try_from(v).ok())
                .ok_or_else(|| unresolved(node, factor))?;
            let to = patch[1]
                .as_u64()
                .and_then(|v| usize::try_from(v).ok())
                .ok_or_else(|| unresolved(node, factor))?;
            let replacement = patch[2].as_str().ok_or_else(|| unresolved(node, factor))?;
            if from > to
                || to > bound
                || !current.is_char_boundary(from)
                || !current.is_char_boundary(to)
            {
                return Err(unresolved(node, factor));
            }
            current.replace_range(from..to, replacement);
            bound = from;
        }
        output.push(current);
    }
    Ok(output)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn class_override_is_checked_before_effect_scaling() {
        let witch = ["Minions deal 10% increased Damage".to_string()];
        let sorceress = ["10% increased Elemental Damage".to_string()];
        assert_eq!(
            scale_lines("Witch", "10192", &witch, 120).unwrap(),
            ["Minions deal 12% increased Damage"]
        );
        assert_eq!(
            scale_lines("Sorceress", "10192", &sorceress, 120).unwrap(),
            ["12% increased Elemental Damage"]
        );
        assert!(scale_lines("Witch", "10192", &sorceress, 120).is_err());
    }

    #[test]
    fn current_cap_and_pierce_wording_do_not_scale_literal_limits() {
        let pin = ["10% increased Critical Damage Bonus for each Enemy you've Pinned in the past 8 seconds".to_string()];
        assert_eq!(
            scale_lines("Witch", "5284", &pin, 120).unwrap(),
            [
                "12% increased Critical Damage Bonus for each Enemy you've Pinned in the past 8 seconds, up to 50%"
            ]
        );
        let pierce = ["15% chance to Pierce an Enemy".to_string()];
        assert_eq!(
            scale_lines("Witch", "31918", &pierce, 120).unwrap(),
            ["+18% Surpassing chance to Pierce a target"]
        );
    }
    #[test]
    fn exact_minion_effect_and_changed_text_refusal() {
        let lines = ["Minions deal 10% increased Damage".to_string()];
        assert_eq!(
            scale_lines("Witch", "63545", &lines, 120).unwrap(),
            ["Minions deal 12% increased Damage"]
        );
        assert_eq!(
            scale_lines("Witch", "63545", &lines, 75).unwrap(),
            ["Minions deal 7% increased Damage"]
        );
        assert_eq!(
            scale_lines("Witch", "63545", &lines, 95).unwrap(),
            ["Minions deal 9% increased Damage"]
        );
        assert!(
            scale_lines(
                "Witch",
                "63545",
                &["Minions deal 11% increased Damage".to_string()],
                120
            )
            .is_err()
        );
        assert!(scale_lines("Witch", "63545", &lines, 125).is_err());
    }
}
