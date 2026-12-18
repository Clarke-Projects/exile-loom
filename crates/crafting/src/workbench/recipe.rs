//! Portable deterministic ordinary-branch recipes. Imports are evaluated on a
//! copy and return no committed result unless every chosen transition matches.
use super::{ActiveSideOmen, ExtendedOperation, Item, Operation, Pool, RecordedAffix, portable};
use serde_json::{Value, json};
use std::collections::BTreeMap;
use std::path::Path;

const FORMAT: &str = "demon-magus-ordinary-recipe";
pub const MAX_STEPS: usize = 32;
type R<T> = Result<T, Box<dyn std::error::Error + Send + Sync>>;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Action {
    Standard(Operation),
    Extended(ExtendedOperation),
    SingletonOmenAnnulment(ActiveSideOmen),
}
impl Action {
    fn id(self) -> &'static str {
        match self {
            Self::Standard(op) => op.currency_id(),
            Self::Extended(op) => op.currency_id(),
            Self::SingletonOmenAnnulment(_) => ExtendedOperation::Annulment.currency_id(),
        }
    }
    fn active_omen(self) -> Option<ActiveSideOmen> {
        match self {
            Self::SingletonOmenAnnulment(omen) => Some(omen),
            _ => None,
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
            Action::SingletonOmenAnnulment(omen) => {
                if addition.is_some() {
                    return Err("Singleton Omen Annulment cannot add a modifier".into());
                }
                let r = super::singleton_omen_annulment(pool, item, omen)?;
                if Some(&r.removed) != self.removed.as_ref() {
                    return Err("Recorded removal differs from the forced Omen target".into());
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
            Action::SingletonOmenAnnulment(ActiveSideOmen::SinistralAnnulment) => {
                "Sinistral Annulment (1 Orb + 1 Omen)"
            }
            Action::SingletonOmenAnnulment(ActiveSideOmen::DextralAnnulment) => {
                "Dextral Annulment (1 Orb + 1 Omen)"
            }
        };
        let mode = if self.action.active_omen().is_some() {
            "Forced"
        } else {
            "Selected"
        };
        let mut line = format!("{mode} {name} branch");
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
/// Simulated accounting only, not a game or local inventory change.
pub type CheckedSpend = BTreeMap<&'static str, u16>;

impl Recipe {
    fn has_side_omen(&self) -> bool {
        self.steps
            .iter()
            .any(|step| step.action.active_omen().is_some())
    }

    /// Includes the start plus one new state for each successful step.
    pub fn replay(&self, pool: &Pool) -> R<Vec<Item>> {
        self.replay_with_spend(pool).map(|(frames, _)| frames)
    }

    /// Returns spend only with a successful complete replay. No partial recipe
    /// receipt, failed currency speculation, or live inventory side effects.
    pub fn replay_with_spend(&self, pool: &Pool) -> R<(Vec<Item>, CheckedSpend)> {
        if self.steps.is_empty() || self.steps.len() > MAX_STEPS {
            return Err(format!("Recipe must have 1–{MAX_STEPS} ordinary branches").into());
        }
        portable::rows(&self.start, pool)?;
        let mut frames = vec![self.start.clone()];
        let mut next = self.start.clone();
        let mut spend = CheckedSpend::new();
        for (i, step) in self.steps.iter().enumerate() {
            next = step
                .replay(pool, &next)
                .map_err(|e| format!("Recipe step {}: {e}", i + 1))?;
            frames.push(next.clone());
            *spend.entry(step.action.id()).or_default() += 1;
            if let Some(omen) = step.action.active_omen() {
                *spend.entry(omen.native_id()).or_default() += 1;
            }
        }
        Ok((frames, spend))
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
    let uses_omen = recipe.has_side_omen();
    let v = json!({"schema":if uses_omen { 2 } else { 1 },"kind":FORMAT,"dataset":catalog::DATASET,
        "rules":rules(uses_omen),"nativePool":pool.native_pool_id,
        "start":portable::encode(&recipe.start,pool)?,
        "steps":recipe.steps.iter().map(|s| {
            let mut row = json!({"currency":s.action.id(),
                "removed":s.removed.as_ref().map(encode_affix),
                "added":s.added.as_ref().map(encode_affix)});
            if let Some(omen) = s.action.active_omen() {
                row["activeOmen"] = json!(omen.native_id());
            }
            row
        }).collect::<Vec<_>>(),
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
    pub spend: CheckedSpend,
}

fn rules(uses_omen: bool) -> Value {
    if uses_omen {
        json!([super::RULESET, super::EXTENDED_RULESET, super::OMEN_RULESET])
    } else {
        json!([super::RULESET, super::EXTENDED_RULESET])
    }
}

pub fn validate(v: &Value, release: &Path) -> R<Replayed> {
    let uses_omen = v["schema"] == 2;
    if v.as_object().is_none_or(|o| o.len() != 8)
        || v["kind"] != FORMAT
        || (!uses_omen && v["schema"] != 1)
        || v["dataset"] != catalog::DATASET
        || v["rules"] != rules(uses_omen)
    {
        return Err("Unknown or incompatible ordinary recipe format".into());
    }
    let rows = v["steps"]
        .as_array()
        .filter(|r| (1..=MAX_STEPS).contains(&r.len()))
        .ok_or("Recipe step list is missing or out of bounds")?;
    let mut steps = Vec::new();
    for row in rows {
        let o = row.as_object().ok_or("Malformed recipe step")?;
        let currency = row["currency"].as_str().ok_or("Missing exact currency")?;
        let action = match (o.len(), o.get("activeOmen")) {
            (3, None) => {
                Action::parse(currency).ok_or("Currency is outside verified ordinary recipes")?
            }
            (4, Some(omen))
                if uses_omen && currency == ExtendedOperation::Annulment.currency_id() =>
            {
                Action::SingletonOmenAnnulment(
                    omen.as_str()
                        .and_then(ActiveSideOmen::from_native_id)
                        .ok_or("Omen is outside the verified singleton side rules")?,
                )
            }
            _ => {
                return Err(
                    "Malformed recipe step or unsupported active Omen/currency pairing".into(),
                );
            }
        };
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
    if recipe.has_side_omen() != uses_omen {
        return Err("Recipe schema disagrees with active Omen actions".into());
    }
    let expected = portable::decode(&v["result"])?;
    let (frames, spend) = recipe.replay_with_spend(&pool)?;
    if frames.last() != Some(&expected) {
        return Err("Saved final item does not match the complete verified replay".into());
    }
    Ok(Replayed {
        recipe,
        pool,
        frames,
        spend,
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
    fn singleton_active_omens_replay_exact_sides_and_account_only_for_valid_recipe() {
        use crate::workbench::{Block, Rarity, singleton_omen_annulment};
        let release = catalog::default_release();
        let base = "Metadata/Items/Weapons/OneHandWeapons/Wands/FourWand2";
        let pool = Pool::load(&release, base).unwrap();
        let prefix = RecordedAffix {
            id: "mod:MoreSpellDamageOnWeapon8".into(),
            rolls: vec![57],
        };
        let suffix = RecordedAffix {
            id: "mod:IncreasedCastSpeed6".into(),
            rolls: vec![27],
        };
        let start = Item::ordinary(base, 84, Rarity::Rare, vec![prefix.clone(), suffix.clone()]);
        let left = ActiveSideOmen::SinistralAnnulment;
        let right = ActiveSideOmen::DextralAnnulment;
        let forced_left = singleton_omen_annulment(&pool, &start, left).unwrap();
        assert_eq!(forced_left.omen.native_id, left.native_id());
        assert_eq!(forced_left.removed, prefix);
        assert_eq!(
            forced_left.after.explicits.as_slice(),
            std::slice::from_ref(&suffix)
        );
        let forced_right = singleton_omen_annulment(&pool, &start, right).unwrap();
        assert_eq!(forced_right.removed, suffix);
        assert_eq!(
            forced_right.after.explicits.as_slice(),
            std::slice::from_ref(&prefix)
        );
        let recipe = Recipe {
            start: start.clone(),
            steps: vec![Step {
                action: Action::SingletonOmenAnnulment(left),
                removed: Some(prefix.clone()),
                added: None,
            }],
        };
        let doc = encode(&recipe, &pool, &forced_left.after).unwrap();
        assert_eq!(doc["schema"], 2);
        assert_eq!(doc["steps"][0]["activeOmen"], left.native_id());
        let replayed = validate(&doc, &release).unwrap();
        assert_eq!(replayed.frames, [start.clone(), forced_left.after.clone()]);
        assert_eq!(
            replayed.spend,
            CheckedSpend::from([
                (left.native_id(), 1),
                (ExtendedOperation::Annulment.currency_id(), 1)
            ])
        );
        assert_eq!(start.explicits, [prefix.clone(), suffix.clone()]);

        let mut late = recipe.clone();
        late.steps.push(late.steps[0].clone());
        assert!(
            late.replay_with_spend(&pool)
                .unwrap_err()
                .to_string()
                .contains("found 0")
        );
        let mut tampered = doc.clone();
        tampered["steps"][0]["activeOmen"] = json!(right.native_id());
        assert!(validate(&tampered, &release).is_err());
        let mut tampered = doc;
        tampered["steps"][0]["currency"] = json!(ExtendedOperation::Chaos.currency_id());
        assert!(validate(&tampered, &release).is_err());

        let extra = preview(&pool, &start, Operation::Exalted)
            .unwrap()
            .candidates
            .into_iter()
            .find(|a| a.side == Side::Prefix && a.can_choose_record())
            .unwrap();
        let mut multiple = start.clone();
        multiple.explicits.push(picked(&extra));
        assert!(matches!(
            singleton_omen_annulment(&pool, &multiple, left),
            Err(Block::OmenSideNotSingleton {
                side: Side::Prefix,
                removable: 2
            })
        ));
        let mut unknown = start.clone();
        unknown.special_or_unknown_state = true;
        assert!(matches!(
            singleton_omen_annulment(&pool, &unknown, left),
            Err(Block::SpecialOrUnknownState)
        ));
        unknown = start;
        unknown.corrupted = true;
        assert!(matches!(
            singleton_omen_annulment(&pool, &unknown, left),
            Err(Block::Corrupted)
        ));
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
        assert_eq!(doc["schema"], 1);
        assert!(doc["steps"][0].get("activeOmen").is_none());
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
