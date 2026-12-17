//! Ordered, deterministic replay of explicitly reviewed records. Note text is evidence, never code.
use crate::{Archive, CoveragePlan, Expected, Hash, SourceTopic, Version, hash_hex};
use serde_json::Value;
use sha2::{Digest, Sha256};
use std::collections::{BTreeMap, BTreeSet};

#[derive(Clone, Copy, Debug, Eq, PartialEq, Ord, PartialOrd)]
pub struct Point {
    pub version: Version,
    pub hotfix: u16,
}
impl std::fmt::Display for Point {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}", self.version)?;
        if self.hotfix > 0 {
            write!(f, " Hotfix {}", self.hotfix)?;
        }
        Ok(())
    }
}
#[derive(Clone, Copy, Debug, Eq, PartialEq, Ord, PartialOrd)]
pub enum Domain {
    Items,
    Currency,
    Runes,
    Skills,
    Supports,
    Passives,
    Affixes,
    Crafting,
    Artwork,
}
#[derive(Clone, Debug, Eq, PartialEq, Ord, PartialOrd)]
pub struct Key(pub Domain, pub String);
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum State {
    Live(Value),
    Removed { at: Point, note: Hash },
}
#[derive(Clone, Debug)]
pub enum Edit {
    Add {
        key: Key,
        value: Value,
    },
    Replace {
        key: Key,
        before: Value,
        after: Value,
    },
    Remove {
        key: Key,
        before: Value,
    },
    Restore {
        key: Key,
        removed_at: Point,
        value: Value,
    },
}
#[derive(Clone, Debug)]
pub struct Batch {
    pub previous: Point,
    pub point: Point,
    pub source: SourceTopic,
    pub note: Hash,
    pub edits: Vec<Edit>,
}
#[derive(Debug)]
pub struct Output {
    pub point: Point,
    pub snapshot: BTreeMap<Key, State>,
    pub manifest_sha256: String,
}
fn err(s: impl Into<String>) -> Box<dyn std::error::Error> {
    s.into().into()
}
type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;

/// Rebuild from immutable anchor data on every replay. The authoritative plan
/// is explicit, and must enumerate every batch included in this replay. A
/// coverage manifest alone does not assert worldwide history or game coverage.
pub fn run(
    archive: &Archive,
    baseline: Point,
    original: &BTreeMap<Key, State>,
    expected: &[(Point, SourceTopic)],
    batches: &[Batch],
) -> Result<Output> {
    if expected.len() != batches.len()
        || expected.is_empty()
        || expected.len() > crate::MAX_ARCHIVE_ENTRIES
    {
        return Err(err("Missing or unexpected patch batches."));
    }
    let coverage_plan = CoveragePlan::new(
        expected
            .iter()
            .map(|(p, s)| Expected {
                version: p.version,
                source: Some(*s),
            })
            .collect(),
        None,
    )?;
    let coverage = archive.coverage(&coverage_plan);
    let manifest = coverage.manifest().ok_or_else(|| {
        let blocked = coverage
            .rows()
            .iter()
            .filter(|r| r.status != crate::CoverageStatus::Covered)
            .map(|r| {
                format!(
                    "{} {:?}: {:?}",
                    r.expected.version, r.expected.source, r.status
                )
            })
            .collect::<Vec<_>>();
        err(format!(
            "Patch evidence is not ready: {}",
            blocked.join("; ")
        ))
    })?;
    let mut previous = baseline;
    let mut snapshot = original.clone();
    let mut digest = Sha256::new();
    crate::field(&mut digest, "exile-loom-typed-patch-replay-v1");
    crate::field(&mut digest, &baseline.to_string());
    crate::field(&mut digest, &hash_hex(&manifest.digest));
    for (key, value) in original {
        crate::field(&mut digest, &format!("{key:?}"));
        crate::field(&mut digest, &format!("{value:?}"));
    }
    for ((batch, (point, source)), note) in
        batches.iter().zip(expected).zip(&manifest.ordered_notes)
    {
        if batch.previous != previous
            || batch.point <= previous
            || batch.point != *point
            || batch.source != *source
            || batch.note != *note
        {
            return Err(err(format!(
                "Reordered, missing or different evidence at {}.",
                batch.point
            )));
        }
        let mut keys = BTreeSet::new();
        crate::field(&mut digest, &batch.point.to_string());
        for edit in &batch.edits {
            let key = match edit {
                Edit::Add { key, .. }
                | Edit::Replace { key, .. }
                | Edit::Remove { key, .. }
                | Edit::Restore { key, .. } => key,
            };
            if key.1.is_empty()
                || key.1.len() > 512
                || key.1.chars().any(|c| c.is_control())
                || !keys.insert(key)
            {
                return Err(err(format!(
                    "Invalid or duplicate record key at {}.",
                    batch.point
                )));
            }
            crate::field(&mut digest, &format!("{edit:?}"));
            let new = match (edit, snapshot.get(key)) {
                (Edit::Add { value, .. }, None) => State::Live(value.clone()),
                (Edit::Replace { before, after, .. }, Some(State::Live(old)))
                    if old == before && before != after =>
                {
                    State::Live(after.clone())
                }
                (Edit::Remove { before, .. }, Some(State::Live(old))) if old == before => {
                    State::Removed {
                        at: batch.point,
                        note: batch.note,
                    }
                }
                (
                    Edit::Restore {
                        removed_at, value, ..
                    },
                    Some(State::Removed { at, .. }),
                ) if removed_at == at => State::Live(value.clone()),
                _ => {
                    return Err(err(format!(
                        "{}: prior value or removal history does not match for {:?}.",
                        batch.point, key
                    )));
                }
            };
            snapshot.insert(key.clone(), new);
        }
        previous = batch.point;
    }
    Ok(Output {
        point: previous,
        snapshot,
        manifest_sha256: hash_hex(&digest.finalize().into()),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Decision, Note, Review};
    use serde_json::json;
    #[test]
    fn replay_checks_order_evidence_values_and_preserves_a_removal() {
        let pt = |p: &str, h| Point {
            version: p.parse().unwrap(),
            hotfix: h,
        };
        let anchor = pt("0.1.0", 0);
        let mut archive = Archive::default();
        let k = Key(Domain::Runes, "stable-rune-id".into());
        let original = BTreeMap::from([(k.clone(), State::Live(json!({"power":1})))]);
        let mut prior = anchor;
        let mut expected = Vec::new();
        let mut batches = Vec::new();
        for (i, p) in [
            pt("0.1.0", 2),
            pt("1.0.0", 0),
            pt("1.5.0", 0),
            pt("1.10.0", 0),
        ]
        .into_iter()
        .enumerate()
        {
            let source = SourceTopic::LegacyForum(12345 + i as u64);
            let date = format!("2026-01-{:02}", i + 1).parse().unwrap();
            let note =
                Note::new(p.version, date, source, "Synthetic reviewed note.".into()).unwrap();
            let hash = note.canonical_hash();
            archive.stage(note).unwrap();
            archive
                .review(
                    &hash,
                    Review {
                        decision: Decision::Accept,
                        reviewer: "Test".into(),
                        rationale: "Fixture evidence".into(),
                        reviewed_on: date,
                    },
                )
                .unwrap();
            expected.push((p, source));
            let edits = match i {
                0 => vec![Edit::Replace {
                    key: k.clone(),
                    before: json!({"power":1}),
                    after: json!({"power":2}),
                }],
                2 => vec![Edit::Remove {
                    key: k.clone(),
                    before: json!({"power":2}),
                }],
                _ => vec![],
            };
            batches.push(Batch {
                previous: prior,
                point: p,
                source,
                note: hash,
                edits,
            });
            prior = p;
        }
        let result = run(&archive, anchor, &original, &expected, &batches).unwrap();
        assert_eq!(result.point, pt("1.10.0", 0));
        assert_eq!(
            result.snapshot[&k],
            State::Removed {
                at: pt("1.5.0", 0),
                note: batches[2].note
            }
        );
        assert_eq!(
            result.manifest_sha256,
            run(&archive, anchor, &original, &expected, &batches)
                .unwrap()
                .manifest_sha256
        );
        assert!(run(&archive, anchor, &original, &expected, &batches[..3]).is_err());
        let mut wrong = batches.clone();
        wrong.swap(0, 1);
        assert!(run(&archive, anchor, &original, &expected, &wrong).is_err());
        wrong = batches.clone();
        wrong[0].note = [0; 32];
        assert!(run(&archive, anchor, &original, &expected, &wrong).is_err());
        wrong = batches.clone();
        wrong[0].edits = vec![Edit::Remove {
            key: k.clone(),
            before: json!({"power":99}),
        }];
        assert!(run(&archive, anchor, &original, &expected, &wrong).is_err());
        batches[3].edits = vec![Edit::Add {
            key: k.clone(),
            value: json!({"power":3}),
        }];
        assert!(run(&archive, anchor, &original, &expected, &batches).is_err());
        batches[3].edits = vec![Edit::Restore {
            key: k.clone(),
            removed_at: pt("1.5.0", 0),
            value: json!({"power":3}),
        }];
        assert_eq!(
            run(&archive, anchor, &original, &expected, &batches)
                .unwrap()
                .snapshot[&k],
            State::Live(json!({"power":3}))
        );
    }
}
