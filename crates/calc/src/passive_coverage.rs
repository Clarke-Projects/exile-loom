//! Evidence for allocated lines included in the Character Stats sheet.
//! Reporting is independent of whether other game systems model the line.
use serde_json::Value;
use std::collections::BTreeSet;

pub type Applied = BTreeSet<(String, String)>;
pub const NECROMANTIC_TALISMAN: &str = "39935";

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct OmittedLine {
    pub id: String,
    pub name: String,
    pub text: String,
}

impl OmittedLine {
    /// Official pinned tree #39935, including the native display text after
    /// the editor removes game markup. This identifies the omission only.
    pub fn is_necromantic_talisman_ownership(&self) -> bool {
        self.id == NECROMANTIC_TALISMAN
            && self.name == "Necromantic Talisman"
            && matches!(
                self.text.trim(),
                "All bonuses from [Equipped] Amulet apply to your [Minion|Minions] instead of you"
                    | "All bonuses from Equipped Amulet apply to your Minions instead of you"
            )
    }
}

pub(crate) fn record(applied: &mut Applied, id: &str, text: &str) {
    applied.insert((id.into(), text.trim().into()));
}

pub fn snapshot_omissions(snapshot: &Value, applied: &[&Applied]) -> Vec<OmittedLine> {
    let mut seen = Applied::new();
    let mut omitted = Vec::new();
    for node in snapshot["tree"].as_array().into_iter().flatten() {
        let Some(id) = node["id"].as_str() else {
            continue;
        };
        let name = node["name"].as_str().unwrap_or(id);
        for text in node["stats"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(Value::as_str)
            .flat_map(str::lines)
            .map(str::trim)
            .filter(|s| !s.is_empty())
        {
            let key = (id.to_owned(), text.to_owned());
            if !applied.iter().any(|rows| rows.contains(&key)) && seen.insert(key.clone()) {
                omitted.push(OmittedLine {
                    id: key.0,
                    name: name.into(),
                    text: key.1,
                });
            }
        }
    }
    omitted
}

pub(crate) fn mana_from_life_line(id: &str, text: &str) -> bool {
    id == crate::BEIDATS_GAZE_PASSIVE
        && text
            .trim()
            .eq_ignore_ascii_case("+1 to Maximum Mana per 6 Maximum Life")
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn necromantic_talisman_is_listed_not_inferred_from_another_node() {
        let line =
            "All bonuses from [Equipped] Amulet apply to your [Minion|Minions] instead of you";
        let snapshot = json!({"tree":[
            {"id": NECROMANTIC_TALISMAN, "name":"Necromantic Talisman","stats":[line]},
            {"id":"another","name":"Other node","stats":[line]},
        ]});
        let mut applied = Applied::new();
        record(&mut applied, "another", line);
        let omissions = snapshot_omissions(&snapshot, &[&applied]);
        assert_eq!(
            omissions,
            [OmittedLine {
                id: NECROMANTIC_TALISMAN.into(),
                name: "Necromantic Talisman".into(),
                text: line.into()
            }]
        );
        assert!(omissions[0].is_necromantic_talisman_ownership());
        for (id, name, text) in [
            ("40000", "Necromantic Talisman", line),
            (NECROMANTIC_TALISMAN, "Different node", line),
            (
                NECROMANTIC_TALISMAN,
                "Necromantic Talisman",
                "Other amulet effect",
            ),
        ] {
            assert!(
                !OmittedLine {
                    id: id.into(),
                    name: name.into(),
                    text: text.into()
                }
                .is_necromantic_talisman_ownership()
            );
        }
        let mut actual = crate::planned();
        actual["tree"]
            .as_array_mut()
            .unwrap()
            .push(snapshot["tree"][0].clone());
        let ordinary = crate::requirements::evaluate(&actual, Default::default()).unwrap();
        let recovery = crate::recovery::evaluate(&actual, Default::default()).unwrap();
        let defence = crate::defences::evaluate(&actual, Default::default()).unwrap();
        let real_notes = snapshot_omissions(
            &actual,
            &[
                &ordinary.applied_passives,
                &recovery.applied_passives,
                &defence.applied_passives,
            ],
        );
        assert!(real_notes.iter().any(|row| row.id == NECROMANTIC_TALISMAN));
        assert!(
            !real_notes
                .iter()
                .any(|row| mana_from_life_line(&row.id, &row.text))
        );
    }
}
