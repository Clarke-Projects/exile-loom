//! Comparison of independent saved in-game notes against their exact capture
//! revision. Planned and My loadout gear are never used as capture evidence.
use builds::{
    Store,
    captured_gems::{CaptureField, ScopedGemCapture, WeaponSet},
};

#[derive(Debug, PartialEq, Eq)]
pub struct Delta<T> {
    pub before: CaptureField<T>,
    pub after: CaptureField<T>,
}

impl<T: Clone + Eq> Delta<T> {
    fn between(a: &CaptureField<T>, b: &CaptureField<T>) -> Option<Self> {
        use CaptureField::{Displayed, Entered, Unrecorded};
        let value = |x: &CaptureField<T>| match x {
            Displayed(v) | Entered(v) => Some(v.clone()),
            Unrecorded => None,
        };
        (value(a)? != value(b)?).then(|| Self {
            before: a.clone(),
            after: b.clone(),
        })
    }
}

#[derive(Debug, PartialEq, Eq)]
pub struct GroupDelta {
    /// Zero-based row of the exact source capture; not a planned group index.
    pub position: usize,
    pub original_id: String,
    pub skill: Option<Delta<String>>,
    /// Displayed or entered gem levels, never compared with planned base ranks.
    pub displayed_level: Option<Delta<u64>>,
    /// One-based observed socket position. None inside a field is recorded empty.
    pub sockets: Vec<(usize, Delta<Option<String>>)>,
}

#[derive(Debug, PartialEq, Eq)]
pub struct RecordedGemDiff {
    pub source_sha256: String,
    pub set: WeaponSet,
    pub groups: Vec<GroupDelta>,
    pub matched_fields: usize,
    pub unverified_fields: usize,
}

pub const RECORDED_GEAR_LIMIT: &str = "No two independent saved equipment captures are available; bundled in-game gear is a shared reference.";

pub fn compare_recorded_gems(
    store: &Store,
    selections: [i64; 2],
    set: WeaponSet,
) -> Result<RecordedGemDiff, String> {
    if selections[0] == selections[1] {
        return Err("Choose two independently saved in-game gem records.".into());
    }
    let a = store
        .scoped_gem_capture(selections[0], set)
        .map_err(|e| format!("From: {e}"))?;
    let b = store
        .scoped_gem_capture(selections[1], set)
        .map_err(|e| format!("To: {e}"))?;
    compare(a, b)
}

fn known<T>(a: &CaptureField<T>, b: &CaptureField<T>) -> bool {
    !matches!(a, CaptureField::Unrecorded) && !matches!(b, CaptureField::Unrecorded)
}

fn compare(a: ScopedGemCapture, b: ScopedGemCapture) -> Result<RecordedGemDiff, String> {
    if a.source_sha256 != b.source_sha256 || a.set != b.set || a.groups.len() != b.groups.len() {
        return Err(
            "The captured gem records do not share an exact source revision and weapon set.".into(),
        );
    }
    let mut result = RecordedGemDiff {
        source_sha256: a.source_sha256,
        set: a.set,
        groups: Vec::new(),
        matched_fields: 0,
        unverified_fields: 0,
    };
    for (position, (a, b)) in a.groups.iter().zip(&b.groups).enumerate() {
        if a.original_id.is_empty() || a.original_id != b.original_id {
            return Err("The captured gem records do not share exact group identities.".into());
        }
        let same_skill = known(&a.skill, &b.skill) && Delta::between(&a.skill, &b.skill).is_none();
        let scoped_level = same_skill && known(&a.level, &b.level);
        let mut count = |exact| {
            if exact {
                result.matched_fields += 1;
            } else {
                result.unverified_fields += 1;
            }
        };
        count(known(&a.skill, &b.skill));
        count(scoped_level);
        let skill = Delta::between(&a.skill, &b.skill);
        let displayed_level = scoped_level
            .then(|| Delta::between(&a.level, &b.level))
            .flatten();
        let mut sockets = Vec::new();
        for j in 0..a.sockets.len().max(b.sockets.len()) {
            let pair = a
                .sockets
                .get(j)
                .zip(b.sockets.get(j))
                .filter(|(l, r)| same_skill && known(l, r));
            count(pair.is_some());
            if let Some((l, r)) = pair
                && let Some(delta) = Delta::between(l, r)
            {
                sockets.push((j + 1, delta));
            }
        }
        if skill.is_some() || displayed_level.is_some() || !sockets.is_empty() {
            result.groups.push(GroupDelta {
                position,
                original_id: a.original_id.clone(),
                skill,
                displayed_level,
                sockets,
            });
        }
    }
    if result.matched_fields == 0 {
        return Err("No exact in-game fields are comparable for this weapon set.".into());
    }
    Ok(result)
}

#[cfg(test)]
mod tests {
    use super::*;
    use builds::{captured_gems::picker_model, gem_picker};
    use serde_json::Value;

    #[test]
    fn same_named_saved_plan_is_not_capture_and_inherited_links_never_look_removed() {
        let source = Store::memory().unwrap();
        let plain = source.export_backup(0).unwrap();
        let group = 8; // pinned Entangle position in both sets
        let target = gem_picker::Target {
            group,
            socket: Some(0),
        };
        let row = source.captured_gem_groups(0, WeaponSet::I).unwrap();
        assert_eq!(row[group]["name"], "Entangle");
        assert_eq!(row[group]["socketCaptureSet"], "II");
        source
            .edit_captured_gem(0, WeaponSet::I, &row, target, None, 1)
            .unwrap();
        let row2 = source.captured_gem_groups(0, WeaponSet::II).unwrap();
        assert_eq!(row2[group]["socketCaptureSet"], "II");
        source
            .edit_captured_gem(0, WeaponSet::II, &row2, target, None, 1)
            .unwrap();
        let imported = source
            .import_backup(&source.export_backup(0).unwrap())
            .unwrap();
        let plan = source.import_backup(&plain).unwrap();
        assert_eq!(imported.name, plan.name);
        assert!(
            compare_recorded_gems(&source, [plan.id, imported.id], WeaponSet::II)
                .unwrap_err()
                .contains("no in-game gem record")
        );

        // An imported capture baseline is shared, but its explicit overlays are not.
        let unedited = Store::memory().unwrap();
        let b = unedited
            .import_backup(&source.export_backup(0).unwrap())
            .unwrap();
        let ids = [0, b.id];
        let before = unedited.export_backup(b.id).unwrap();
        let i = compare_recorded_gems(&unedited, ids, WeaponSet::I).unwrap();
        assert!(i.groups.is_empty());
        assert!(i.unverified_fields > 0);
        let ii = compare_recorded_gems(&unedited, ids, WeaponSet::II).unwrap();
        assert_eq!(ii.groups.len(), 1);
        assert_eq!(ii.groups[0].position, group);
        assert_eq!(
            ii.groups[0].sockets,
            vec![(
                1,
                Delta {
                    before: CaptureField::Displayed(Some(
                        row2[group]["links"][0]["id"].as_str().unwrap().into()
                    )),
                    after: CaptureField::Entered(None),
                }
            )]
        );
        assert_eq!(before, unedited.export_backup(b.id).unwrap());
    }

    #[test]
    fn exact_current_set_notes_change_rank_not_planned_base_and_recheck_pin() {
        let source = Store::memory().unwrap();
        let set = WeaponSet::I;
        let group = 8;
        let target = gem_picker::Target {
            group,
            socket: None,
        };
        let row = source.captured_gem_groups(0, set).unwrap();
        let selected = row[group]["id"].as_str().unwrap();
        assert!(
            gem_picker::candidates(&picker_model(&row), target, "Entangle")
                .iter()
                .any(|r| r.id == selected)
        );
        source
            .edit_captured_gem(0, set, &row, target, Some(selected), 24)
            .unwrap();
        let other = Store::memory().unwrap();
        let b = other
            .import_backup(&source.export_backup(0).unwrap())
            .unwrap();
        let report = compare_recorded_gems(&other, [0, b.id], set).unwrap();
        assert_eq!(
            report.groups[0].displayed_level,
            Some(Delta {
                before: CaptureField::Displayed(21),
                after: CaptureField::Entered(24)
            })
        );
        assert!(report.groups[0].sockets.is_empty());
        let a = other.scoped_gem_capture(0, set).unwrap();
        let mut b = other.scoped_gem_capture(b.id, set).unwrap();
        b.source_sha256.push('0');
        assert!(compare(a, b).is_err());
        let raw: Value = serde_json::from_slice(&source.export_backup(0).unwrap()).unwrap();
        assert_eq!(raw["schema"], 7);
    }
}
