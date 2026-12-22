//! Campaign proposal operations use the native campaign ledger evaluator, including
//! the exact pinned reward/choice IDs and exclusive choice replacement semantics.
use crate::{Build, Result, Store};
use calc::campaign::{self, State};
use serde_json::Value;

pub const OPS: &[&str] = &["set_campaign_reward"];
pub fn is_operation(op: &Value) -> bool {
    op["op"].as_str().is_some_and(|name| OPS.contains(&name))
}

fn fields(op: &Value) -> Result<(&str, State<'_>)> {
    let obj = op
        .as_object()
        .ok_or("Expected a campaign operation object.")?;
    if op["op"] != "set_campaign_reward" {
        return Err("Unknown campaign operation.".into());
    }
    let reward = op["reward_id"]
        .as_str()
        .ok_or("Expected exact campaign reward ID.")?;
    let state = match op["state"].as_str() {
        Some("unknown") => State::Unknown,
        Some("unclaimed") => State::Unclaimed,
        Some("claimed") => State::Claimed(
            op["choice_id"]
                .as_str()
                .ok_or("A claim requires an explicit exact choice ID.")?,
        ),
        _ => return Err("Expected state unknown, unclaimed or claimed.".into()),
    };
    let required = if matches!(state, State::Claimed(_)) {
        &["op", "reward_id", "state", "choice_id"][..]
    } else {
        &["op", "reward_id", "state"][..]
    };
    if obj.len() != required.len() || !required.iter().all(|k| obj.contains_key(*k)) {
        return Err("Unexpected campaign operation fields.".into());
    }
    Ok((reward, state))
}
pub fn parse(op: &Value) -> Result<Value> {
    let (reward, state) = fields(op)?;
    campaign::set(&campaign::empty("validation")?, reward, state)?;
    Ok(op.clone())
}
pub fn replay(op: &Value, ledger: &mut Value) -> Result<()> {
    let (reward, state) = fields(op)?;
    *ledger = campaign::set(ledger, reward, state)?;
    Ok(())
}

impl Store {
    /// Identical revision and character-ownership checks as the GTK save path,
    /// without opening a nested transaction. The proposal's writer owns commit.
    pub(crate) fn save_campaign_on(
        &self,
        tx: &rusqlite::Connection,
        build: &Build,
        expected_rev: i64,
        next: &Value,
    ) -> Result<i64> {
        use rusqlite::{OptionalExtension, params};
        if build.id < 0 || build.is_reference() || build.archived {
            return Err("Choose an editable local build to record campaign claims.".into());
        }
        let text = next.to_string();
        campaign::parse(text.as_bytes(), &Self::campaign_id(build.id))?;
        let editable = if build.id == 0 {
            tx.query_row(
                "SELECT builtin_visible=1 FROM preferences WHERE id=1",
                [],
                |r| r.get::<_, bool>(0),
            )?
        } else {
            tx.query_row(
                "SELECT archived=0 FROM builds WHERE id=?1",
                [build.id],
                |r| r.get::<_, bool>(0),
            )
            .optional()?
                == Some(true)
        };
        if !editable {
            return Err("This workspace is no longer editable.".into());
        }
        let rev = tx
            .query_row(
                "SELECT rev FROM campaign_ledgers WHERE build_id=?1",
                [build.id],
                |r| r.get::<_, i64>(0),
            )
            .optional()?
            .unwrap_or(0);
        if rev != expected_rev {
            return Err(
                "Campaign claims changed in another window. Reopen this build before editing."
                    .into(),
            );
        }
        let next = rev
            .checked_add(1)
            .ok_or("Campaign ledger revision exhausted.")?;
        tx.execute("INSERT INTO campaign_ledgers(build_id,rev,payload) VALUES(?1,?2,?3) ON CONFLICT(build_id) DO UPDATE SET rev=excluded.rev,payload=excluded.payload", params![build.id,next,text])?;
        Ok(next)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    #[test]
    fn exclusive_reward_choice_and_revision_are_native() {
        let store = Store::memory().unwrap();
        let build = store
            .create("Campaign QA", "Witch", "Infernalist", false)
            .unwrap();
        let other = store.create("Other QA", "Witch", "Lich", false).unwrap();
        let mut ledger = campaign::empty(&Store::campaign_id(build.id)).unwrap();
        let def = campaign::catalog()["rows"]
            .as_array()
            .unwrap()
            .iter()
            .find(|row| row["options"].as_array().is_some_and(|ops| ops.len() >= 2))
            .unwrap();
        let reward = def["id"].as_str().unwrap();
        let choices = def["options"].as_array().unwrap();
        for choice in choices.iter().take(2) {
            let op = json!({"op":"set_campaign_reward","reward_id":reward,"state":"claimed","choice_id":choice["id"]});
            parse(&op).unwrap();
            replay(&op, &mut ledger).unwrap();
            assert_eq!(ledger["claims"].as_array().unwrap().len(), 1);
            assert_eq!(ledger["claims"][0]["choice_id"], choice["id"]);
        }
        assert!(parse(&json!({"op":"set_campaign_reward","reward_id":reward,"state":"claimed","choice_id":"invented"})).is_err());
        assert!(parse(&json!({"op":"set_campaign_reward","reward_id":reward,"state":"unknown","choice_id":null})).is_err());
        let tx = rusqlite::Transaction::new_unchecked(
            &store.db,
            rusqlite::TransactionBehavior::Immediate,
        )
        .unwrap();
        assert_eq!(store.save_campaign_on(&tx, &build, 0, &ledger).unwrap(), 1);
        tx.rollback().unwrap();
        assert!(store.load_campaign(build.id).unwrap().is_none());
        assert_eq!(store.save_campaign(&build, 0, &ledger).unwrap(), 1);
        assert!(store.save_campaign(&build, 0, &ledger).is_err());
        assert!(store.save_campaign(&other, 0, &ledger).is_err());
        assert!(store.load_campaign(other.id).unwrap().is_none());
        replay(
            &json!({"op":"set_campaign_reward","reward_id":reward,"state":"unclaimed"}),
            &mut ledger,
        )
        .unwrap();
        assert_eq!(ledger["claims"][0]["state"], "unclaimed");
        replay(
            &json!({"op":"set_campaign_reward","reward_id":reward,"state":"unknown"}),
            &mut ledger,
        )
        .unwrap();
        assert!(ledger["claims"].as_array().unwrap().is_empty());
    }
}
