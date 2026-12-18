//! Portable deterministic ordinary-branch recipes. Imports are evaluated on a
//! copy and return no committed result unless every chosen transition matches.
use super::{ExtendedOperation, Item, Operation, Pool, RecordedAffix, portable};
use serde_json::{Value, json};
use std::path::Path;

const FORMAT: &str = "demon-magus-ordinary-recipe";
pub const MAX_STEPS: usize = 32;
type R<T> = Result<T, Box<dyn std::error::Error + Send + Sync>>;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Action {
    Standard(Operation),
    Extended(ExtendedOperation),
}
impl Action {
    fn id(self) -> &'static str {
        match self {
            Self::Standard(op) => op.currency_id(),
            Self::Extended(op) => op.currency_id(),
        }
    }
    fn parse(id: &str) -> Option<Self> {
        [
            Self::Standard(Operation::Exalted),
            Self::Standard(Operation::Regal),
            Self::Extended(ExtendedOperation::Transmutation),
            Self::Extended(ExtendedOperation::Augmentation),
            Self::Extended(ExtendedOperation::Annulment),
            Self::Extended(ExtendedOperation::Chaos),
        ]
        .into_iter()
        .find(|a| a.id() == id)
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Step {
    pub action: Action,
    pub removed: Option<RecordedAffix>,
    pub added: Option<RecordedAffix>,
}
impl Step {
    fn replay(&self, pool: &Pool, item: &Item) -> R<Item> {
        let addition = self
            .added
            .as_ref()
            .map(|a| (a.id.as_str(), a.rolls.as_slice()));
        let removal = self.removed.as_ref().map(|a| a.id.as_str());
        match self.action {
            Action::Standard(op) => {
                let (id, rolls) = addition.ok_or("Missing exact addition")?;
                if removal.is_some() {
                    return Err("Standard add-only recipe cannot remove an affix".into());
                }
                Ok(super::choose_branch(pool, item, op, id, rolls)?.after)
            }
            Action::Extended(op) => {
                let r = super::choose_extended(pool, item, op, removal, addition)?;
                if r.removed != self.removed {
                    return Err(
                        "Recorded removal rolls differ from the actual pre-step affix".into(),
                    );
                }
                Ok(r.after)
            }
        }
    }

    pub fn label(&self) -> String {
        let name = match self.action {
            Action::Standard(Operation::Exalted) => "Exalted",
            Action::Standard(Operation::Regal) => "Regal",
            Action::Extended(ExtendedOperation::Transmutation) => "Transmutation",
            Action::Extended(ExtendedOperation::Augmentation) => "Augmentation",
            Action::Extended(ExtendedOperation::Annulment) => "Annulment",
            Action::Extended(ExtendedOperation::Chaos) => "Chaos",
        };
        let mut line = format!("Selected {name} branch");
        if let Some(a) = &self.removed {
            line.push_str(&format!(" · removed {} {:?}", a.id, a.rolls));
        }
        if let Some(a) = &self.added {
            line.push_str(&format!(" · added {} {:?}", a.id, a.rolls));
        }
        line
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Recipe {
    pub start: Item,
    pub steps: Vec<Step>,
}
impl Recipe {
    /// Includes the start plus one new state for each successful step.
    pub fn replay(&self, pool: &Pool) -> R<Vec<Item>> {
        if self.steps.is_empty() || self.steps.len() > MAX_STEPS {
            return Err(format!("Recipe must have 1–{MAX_STEPS} ordinary branches").into());
        }
        portable::rows(&self.start, pool)?;
        let mut frames = vec![self.start.clone()];
        let mut next = self.start.clone();
        for (i, step) in self.steps.iter().enumerate() {
            next = step
                .replay(pool, &next)
                .map_err(|e| format!("Recipe step {}: {e}", i + 1))?;
            frames.push(next.clone());
        }
        Ok(frames)
    }
}

fn encode_affix(affix: &RecordedAffix) -> Value {
    json!({"id":affix.id,"rolls":affix.rolls})
}
fn decode_affix(row: &Value) -> R<Option<RecordedAffix>> {
    if row.is_null() {
        Ok(None)
    } else {
        portable::decode_affix(row).map(Some)
    }
}

pub fn encode(recipe: &Recipe, pool: &Pool, expected: &Item) -> R<Value> {
    let frames = recipe.replay(pool)?;
    if frames.last() != Some(expected) {
        return Err("Current scratch differs from the checked recipe replay".into());
    }
    let v = json!({"schema":1,"kind":FORMAT,"dataset":catalog::DATASET,
        "rules":[super::RULESET,super::EXTENDED_RULESET],"nativePool":pool.native_pool_id,
        "start":portable::encode(&recipe.start,pool)?,
        "steps":recipe.steps.iter().map(|s|json!({"currency":s.action.id(),
            "removed":s.removed.as_ref().map(encode_affix),
            "added":s.added.as_ref().map(encode_affix)})).collect::<Vec<_>>(),
        "result":portable::encode(expected,pool)?});
    if serde_json::to_vec_pretty(&v)?.len() > portable::MAX_BYTES {
        return Err("Recipe exceeds 32 KiB".into());
    }
    Ok(v)
}

pub struct Replayed {
    pub recipe: Recipe,
    pub pool: Pool,
    pub frames: Vec<Item>,
}

pub fn validate(v: &Value, release: &Path) -> R<Replayed> {
    if v.as_object().is_none_or(|o| o.len() != 8)
        || v["kind"] != FORMAT
        || v["schema"] != 1
        || v["dataset"] != catalog::DATASET
        || v["rules"] != json!([super::RULESET, super::EXTENDED_RULESET])
    {
        return Err("Unknown or incompatible ordinary recipe format".into());
    }
    let rows = v["steps"]
        .as_array()
        .filter(|r| (1..=MAX_STEPS).contains(&r.len()))
        .ok_or("Recipe step list is missing or out of bounds")?;
    let mut steps = Vec::new();
    for row in rows {
        let o = row
            .as_object()
            .filter(|o| o.len() == 3)
            .ok_or("Malformed recipe step")?;
        let action = row["currency"]
            .as_str()
            .and_then(Action::parse)
            .ok_or("Currency is outside verified ordinary recipes")?;
        steps.push(Step {
            action,
            removed: decode_affix(o.get("removed").ok_or("No removal field")?)?,
            added: decode_affix(o.get("added").ok_or("No addition field")?)?,
        });
    }
    let (start, pool) = portable::validate(&v["start"], release)?;
    if v["nativePool"] != pool.native_pool_id {
        return Err("Recipe native pool disagrees".into());
    }
    let recipe = Recipe { start, steps };
    let expected = portable::decode(&v["result"])?;
    let frames = recipe.replay(&pool)?;
    if frames.last() != Some(&expected) {
        return Err("Saved final item does not match the complete verified replay".into());
    }
    Ok(Replayed {
        recipe,
        pool,
        frames,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::workbench::{Side, preview, preview_extended};

    fn picked(a: &crate::workbench::Affix) -> RecordedAffix {
        RecordedAffix {
            id: a.id.clone(),
            rolls: a.rolls.as_ref().unwrap().iter().map(|b| b.max).collect(),
        }
    }

    #[test]
    fn exact_recipe_replays_copy_and_refuses_illegal_or_forged_stages() {
        let release = catalog::default_release();
        let base = "Metadata/Items/Weapons/OneHandWeapons/Wands/FourWand2";
        let pool = Pool::load(&release, base).unwrap();
        let start = Item::ordinary(base, 84, super::super::Rarity::Normal, vec![]);
        let a = preview_extended(&pool, &start, ExtendedOperation::Transmutation, None)
            .unwrap()
            .additions
            .into_iter()
            .find(|a| {
                a.side == Side::Suffix
                    && a.can_choose_record()
                    && a.text.contains("(25-27)% increased Cast Speed")
            })
            .unwrap();
        let transmute = Step {
            action: Action::Extended(ExtendedOperation::Transmutation),
            added: Some(picked(&a)),
            removed: None,
        };
        let next = transmute.replay(&pool, &start).unwrap();
        let exact = preview(&pool, &next, Operation::Regal)
            .unwrap()
            .candidates
            .into_iter()
            .find(|a| {
                a.side == Side::Prefix
                    && a.can_choose_record()
                    && a.text.contains("(52-57)% more Spell Damage")
            })
            .unwrap();
        let regal = Step {
            action: Action::Standard(Operation::Regal),
            added: Some(picked(&exact)),
            removed: None,
        };
        let after_regal = regal.replay(&pool, &next).unwrap();
        let remove = Step {
            action: Action::Extended(ExtendedOperation::Annulment),
            added: None,
            removed: Some(picked(&a)),
        };
        let after = remove.replay(&pool, &after_regal).unwrap();
        let recipe = Recipe {
            start: start.clone(),
            steps: vec![transmute, regal, remove],
        };
        let doc = encode(&recipe, &pool, &after).unwrap();
        let verified = validate(&doc, &release).unwrap();
        assert_eq!(verified.recipe, recipe);
        assert_eq!(
            verified.frames,
            [start.clone(), next, after_regal, after.clone()]
        );
        assert_eq!(after.explicits.len(), 1);
        assert_eq!(after.explicits[0].rolls, [57]);
        assert!(start.explicits.is_empty());

        let mut bad = doc.clone();
        bad["steps"][1]["added"]["rolls"][0] = json!(999);
        assert!(
            validate(&bad, &release)
                .err()
                .unwrap()
                .to_string()
                .contains("step 2")
        );
        let mut bad = doc.clone();
        bad["steps"][2]["removed"]["rolls"][0] = json!(25);
        assert!(
            validate(&bad, &release)
                .err()
                .unwrap()
                .to_string()
                .contains("step 3")
        );
        let mut bad = doc.clone();
        bad["result"]["item"]["explicits"][0]["rolls"][0] = json!(56);
        assert!(
            validate(&bad, &release)
                .err()
                .unwrap()
                .to_string()
                .contains("final item")
        );
        let mut bad = doc.clone();
        bad["steps"][0]["currency"] = json!("Metadata/Items/Currency/CurrencyCorrupt");
        assert!(
            validate(&bad, &release)
                .err()
                .unwrap()
                .to_string()
                .contains("outside verified")
        );
        let mut bad = doc.clone();
        bad["steps"] = Value::Array(vec![doc["steps"][0].clone(); MAX_STEPS + 1]);
        assert!(validate(&bad, &release).is_err());
        assert_eq!(encode(&recipe, &pool, &after).unwrap(), doc);
    }
}
