//! Manual, per-build game observations. Never returned to the stats engine.
use super::{Connection, OptionalExtension, Result, Store, Value, json, params};
pub const LIMIT: usize = 200;

#[derive(Clone, Copy, Eq, PartialEq, Debug)]
pub enum Metric {
    TooltipDps,
    AverageHit,
    DisplayedDamage,
}
impl Metric {
    pub const ALL: [Self; 3] = [Self::TooltipDps, Self::AverageHit, Self::DisplayedDamage];
    pub fn label(self) -> &'static str {
        match self {
            Self::TooltipDps => "Tooltip DPS",
            Self::AverageHit => "Average damage per hit",
            Self::DisplayedDamage => "Displayed damage (unspecified)",
        }
    }
    fn key(self) -> &'static str {
        match self {
            Self::TooltipDps => "tooltip_dps",
            Self::AverageHit => "average_hit",
            Self::DisplayedDamage => "displayed_damage",
        }
    }
}
#[derive(Clone, PartialEq, Debug)]
pub struct Reading {
    pub actor: &'static str,
    pub skill: String,
    pub part: String,
    pub metric: Metric,
    pub value: f64,
    pub level: u8,
    pub set: u8,
    pub note: String,
    pub recorded: u64,
}
impl Reading {
    pub const ACTORS: [&str; 3] = ["Player", "Demon Magus", "Other minion"];
    pub fn from_json(v: &Value) -> Result<Self> {
        if v.as_object().is_none_or(|o| o.len() != 9) {
            return Err("Malformed manual reading.".into());
        }
        let clean = |key: &str, limit: usize, required: bool| -> Result<String> {
            let text = v[key].as_str().ok_or("Missing reading text field.")?.trim();
            if text.chars().count() > limit
                || (required && text.is_empty())
                || text.chars().any(|c| c.is_control())
            {
                return Err("Skill, component, or note length is invalid.".into());
            }
            Ok(text.to_owned())
        };
        let actor = Self::ACTORS
            .into_iter()
            .find(|a| v["actor"] == *a)
            .ok_or("Select a known source actor.")?;
        let metric = Metric::ALL
            .into_iter()
            .find(|m| v["metric"] == m.key())
            .ok_or("Select the exact damage readout.")?;
        let value = v["value"]
            .as_f64()
            .filter(|n| n.is_finite() && (0.0..=1.0e15).contains(n))
            .ok_or("Enter a nonnegative finite damage number.")?;
        let level = v["level"]
            .as_u64()
            .filter(|n| (1..=100).contains(n))
            .ok_or("Record the shown skill level.")? as u8;
        let set = v["set"]
            .as_u64()
            .filter(|n| matches!(n, 1 | 2))
            .ok_or("Select the recorded weapon set.")? as u8;
        let recorded = v["recorded"]
            .as_u64()
            .filter(|n| (946684800..=4102444800).contains(n))
            .ok_or("Reading timestamp is invalid.")?;
        Ok(Self {
            actor,
            skill: clean("skill", 80, true)?,
            part: clean("part", 80, true)?,
            metric,
            value,
            level,
            set,
            note: clean("note", 360, false)?,
            recorded,
        })
    }
    pub fn to_json(&self) -> Value {
        json!({"actor":self.actor,"skill":self.skill,"part":self.part,"metric":self.metric.key(),"value":self.value,"level":self.level,"set":self.set,"note":self.note,"recorded":self.recorded})
    }
}
pub(super) fn portable(input: &Value) -> Result<Vec<Reading>> {
    input
        .as_array()
        .filter(|rows| rows.len() <= LIMIT)
        .ok_or("Invalid number of saved readings.")?
        .iter()
        .map(Reading::from_json)
        .collect()
}
pub(super) fn write_to(tx: &Connection, id: i64, rows: &[Reading]) -> Result<()> {
    for record in rows {
        tx.execute(
            "INSERT INTO observations(build_id,payload) VALUES(?1,?2)",
            params![id, record.to_json().to_string()],
        )?;
    }
    Ok(())
}
impl Store {
    pub fn readings(&self, id: i64) -> Result<Vec<Reading>> {
        let mut query = self.db.prepare(
            "SELECT payload FROM observations WHERE build_id=?1 ORDER BY id ASC LIMIT 201",
        )?;
        let mut out = Vec::new();
        for row in query.query_map([id], |r| r.get::<_, String>(0))? {
            let row = row?;
            if row.len() > 8192 || out.len() >= LIMIT {
                return Err("Saved reading exceeds local limits.".into());
            }
            out.push(Reading::from_json(&serde_json::from_str(&row)?)?);
        }
        Ok(out)
    }
    pub fn append_reading(&self, id: i64, record: &Reading) -> Result<()> {
        let safe = Reading::from_json(&record.to_json())?;
        let tx = self.db.unchecked_transaction()?;
        if id == 0 && !self.example_visible()? {
            return Err("The Demon Magus example was removed.".into());
        }
        if id != 0 {
            let row: Option<(bool, Option<String>)> = tx
                .query_row(
                    "SELECT archived,payload FROM builds WHERE id=?1",
                    [id],
                    |r| Ok((r.get(0)?, r.get(1)?)),
                )
                .optional()?;
            let Some((false, payload)) = row else {
                return Err("Open an active native build to record a reading.".into());
            };
            if payload
                .as_deref()
                .map(serde_json::from_str::<Value>)
                .transpose()?
                .is_some_and(|p| p["kind"] == "external-reference")
            {
                return Err("Manual readings are not added to published guide references.".into());
            }
        }
        let count: i64 = tx.query_row(
            "SELECT count(*) FROM observations WHERE build_id=?1",
            [id],
            |r| r.get(0),
        )?;
        if count >= LIMIT as i64 {
            return Err("This build already has 200 recorded readings.".into());
        }
        write_to(&tx, id, &[safe])?;
        tx.commit()?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn exact_reading_is_portable_and_does_not_change_any_build_inputs() {
        let db = Store::memory().unwrap();
        let a = db
            .create("Readings QA", "Witch", "Infernalist", false)
            .unwrap();
        let b = db
            .create("Other build", "Witch", "Infernalist", false)
            .unwrap();
        let v = Reading {
            actor: "Demon Magus",
            skill: "Thrashing Vines".into(),
            part: "Overgrown hit".into(),
            metric: Metric::AverageHit,
            value: 1472.54,
            level: 16,
            set: 2,
            note: "Unbuffed capture, read from skill panel".into(),
            recorded: 1797426900,
        };
        db.append_reading(a.id, &v).unwrap();
        assert_eq!(db.readings(a.id).unwrap(), std::slice::from_ref(&v));
        assert!(db.readings(b.id).unwrap().is_empty());
        assert_eq!(db.active().unwrap(), 0);
        let before = a.model(calc::planned());
        assert_eq!(
            db.list()
                .unwrap()
                .into_iter()
                .find(|x| x.id == a.id)
                .unwrap()
                .model(calc::planned()),
            before
        );
        let bytes = db.export_backup(a.id).unwrap();
        let c = db.import_backup(&bytes).unwrap();
        assert_eq!(db.readings(c.id).unwrap(), std::slice::from_ref(&v));
        assert_eq!(db.readings(a.id).unwrap(), [v]);
        let mut bad: Value = serde_json::from_slice(&bytes).unwrap();
        bad["profile"]["readings"][0]["metric"] = "fabricated_boss_dps".into();
        assert!(
            db.import_backup(&serde_json::to_vec(&bad).unwrap())
                .is_err()
        );
        assert_eq!(db.list().unwrap().len(), 4);
    }
}
