//! User-maintained in-game notes. These overrides never enter a planned
//! build's calculator inputs or rewrite the observed screenshot fixture.
use super::{Result, Store, drafts::rules, gem_picker};
use rusqlite::{Connection, OptionalExtension, Transaction, TransactionBehavior, params};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::collections::BTreeSet;
use std::sync::LazyLock;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum WeaponSet {
    I,
    II,
}
impl WeaponSet {
    pub const ALL: [Self; 2] = [Self::I, Self::II];
    pub fn label(self) -> &'static str {
        match self {
            Self::I => "I",
            Self::II => "II",
        }
    }
    pub fn from_label(s: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|set| set.label() == s)
    }
}
const SOURCE: &str = include_str!("../../../assets/preview/skills-observed.json");
static SOURCE_SHA: LazyLock<String> =
    LazyLock::new(|| format!("{:x}", Sha256::digest(SOURCE.as_bytes())));
static CAPTURE: LazyLock<Value> =
    LazyLock::new(|| serde_json::from_str(SOURCE).expect("pinned skill capture"));
fn baseline(set: WeaponSet) -> &'static [Value] {
    CAPTURE["views"][set.label()]["groups"]
        .as_array()
        .expect("pinned weapon-set groups")
}
fn id(v: &Value) -> &str {
    v["id"].as_str().unwrap_or("")
}
fn exact(v: &Value) -> bool {
    v["unknown"] != true && !id(v).is_empty()
}
/// Give the normal catalog picker a role-aware copy of the captured rows.
/// Unknown support names are not guessed or passed to type checks. This
/// transient model is NEVER routed through the damage or Spirit calculators.
pub fn picker_model(groups: &[Value]) -> Value {
    let gems: Vec<_> = groups
        .iter()
        .cloned()
        .map(|mut row| {
            if let Some(links) = row["links"].as_array_mut() {
                for link in links {
                    let key = id(link);
                    if exact(link)
                        && let Some(r) = gem_picker::record(key)
                    {
                        // A visible ID and kind are independent of its level.
                        link["mult"] = r["mult"].clone();
                    }
                }
            }
            row
        })
        .collect();
    json!({"gems":gems})
}
fn level(v: &Value) -> Result<u64> {
    v["lv"]
        .as_u64()
        .filter(|l| (1..=100).contains(l))
        .ok_or_else(|| "Record a displayed gem level from 1 to 100.".into())
}
fn object_keys(v: &Value, keys: &[&str]) -> bool {
    v.as_object()
        .is_some_and(|o| o.len() == keys.len() && keys.iter().all(|k| o.contains_key(*k)))
}
fn index(key: &str) -> Result<usize> {
    key.parse::<usize>()
        .ok()
        .filter(|n| n.to_string() == key)
        .ok_or("Malformed captured gem position.".into())
}
fn render(set: WeaponSet, edits: &Value) -> Result<Vec<Value>> {
    let mut groups = baseline(set).to_vec();
    let changes = edits
        .as_object()
        .filter(|m| m.len() <= groups.len())
        .ok_or("Malformed captured gem edits.")?;
    for (group, edit) in changes {
        let row = groups
            .get_mut(index(group)?)
            .ok_or("Unknown captured skill group.")?;
        if !object_keys(edit, &["source", "active", "sockets"]) || edit["source"] != row["id"] {
            return Err("The capture revision has changed for this gem edit.".into());
        }
        let source = row.clone();
        let sockets = edit["sockets"]
            .as_object()
            .ok_or("Missing captured socket edits.")?;
        if !edit["active"].is_null() {
            let new = id(&edit["active"]);
            if !object_keys(&edit["active"], &["id", "lv"])
                || !gem_picker::active(id(&source))
                || !gem_picker::active(new)
            {
                return Err("That displayed skill comes from its item or ascendancy.".into());
            }
            if new != id(&source) {
                let mut next = gem_picker::record(new)
                    .ok_or("Missing exact active gem.")?
                    .clone();
                // Reusing the visible rows only as user-edit positions never
                // declares that a replacement had those sockets in the capture.
                next["links"] = json!(vec![
                    Value::Null;
                    source["cap"].as_u64().unwrap_or_default() as usize
                ]);
                next["cap"] = source["cap"].clone();
                next["capacityKnown"] = source["capacityKnown"].clone();
                next["origin"] = json!("gem");
                *row = next;
            }
            row["lv"] = json!(level(&edit["active"])?);
            row["levelKind"] = json!("user_entered_displayed");
        }
        let parent = id(row).to_owned();
        let mixed = parent == "Metadata/Items/Gems/SkillGemDemonMagus";
        let cap = row["cap"].as_u64().unwrap_or_default() as usize;
        let links = row["links"]
            .as_array_mut()
            .ok_or("Missing captured link grid.")?;
        for (position, choice) in sockets {
            let pos = index(position)?;
            if pos >= cap || pos >= links.len() {
                return Err("This socket was not visible in the capture.".into());
            }
            if choice.is_null() {
                links[pos] = Value::Null;
                continue;
            }
            let key = id(choice);
            let support = gem_picker::support(key);
            if !object_keys(choice, &["id", "lv"])
                || (!support && !(mixed && gem_picker::magus_spell(key)))
                || (support && !choice["lv"].is_null())
            {
                return Err("Choose an exact eligible support or Demon Magus spell.".into());
            }
            let mut selected = gem_picker::record(key)
                .ok_or("Missing pinned gem record.")?
                .clone();
            if support {
                selected["kind"] = json!("support");
            } else {
                selected["kind"] = json!("socketed_spell");
                selected["lv"] = json!(level(choice)?);
                selected["levelKind"] = json!("user_entered_displayed");
            }
            selected["evidence"] = json!("User-entered in-game socket. Not a screenshot reading.");
            links[pos] = selected;
        }
        let mut used = BTreeSet::new();
        let mut families = BTreeSet::new();
        let mut spells = BTreeSet::new();
        for (i, link) in links.iter().enumerate() {
            if !exact(link) {
                continue;
            }
            let chosen = id(link);
            if (link["kind"] == "support" || link["mult"].is_u64())
                && (!used.insert(chosen)
                    || rules::families(chosen)
                        .into_iter()
                        .any(|f| !families.insert(f)))
            {
                return Err("Two known supports in this skill belong to the same family.".into());
            }
            if mixed && link["kind"] == "socketed_spell" && !spells.insert(chosen) {
                return Err("Demon Magus socketed spells must be distinct.".into());
            }
            if sockets.contains_key(&i.to_string()) && gem_picker::support(chosen) {
                let context: Vec<_> = links
                    .iter()
                    .enumerate()
                    .filter(|(j, l)| *j != i && exact(l))
                    .map(|(_, l)| l.clone())
                    .collect();
                if !gem_picker::compatible_slot(&parent, &context, chosen) {
                    return Err("The support is not verified for this recorded skill setup.".into());
                }
            }
        }
        row["userEditedCapture"] = json!(true);
        row["evidence"] = json!(
            "User-edited in-game record. The original screenshot is kept separately; its damage reading does not apply to this row."
        );
        row["socketEvidence"] = Value::Null;
        row["inheritedSockets"] = json!(false);
        row["recordedOutsideSet"] = json!(false);
        row["captureSet"] = json!(set.label());
    }
    Ok(groups)
}
fn stored(db: &Connection, build: i64, set: WeaponSet) -> Result<Value> {
    let value: Option<String> = db
        .query_row(
            "SELECT payload FROM captured_gem_edits WHERE build_id=?1 AND weapon_set=?2",
            params![build, set.label()],
            |row| row.get(0),
        )
        .optional()?;
    match value {
        Some(s) if s.len() <= 64_000 => Ok(serde_json::from_str(&s)?),
        Some(_) => Err("Captured gem edits exceed the storage limit.".into()),
        None => Ok(json!({})),
    }
}
/// Portable notes are bound to the exact observed dataset; they are not
/// a calculator input or an unverified replacement for the source capture.
pub(super) fn portable_export(db: &Connection, build: i64) -> Result<Option<Value>> {
    let a = stored(db, build, WeaponSet::I)?;
    let b = stored(db, build, WeaponSet::II)?;
    if build == 0 && a == json!({}) && b == json!({}) {
        return Ok(None);
    }
    if build != 0 && !restored(db, build)? {
        return Ok(None);
    }
    let record = json!({"source_sha256": &*SOURCE_SHA, "I": a, "II": b});
    validate_portable(&record)?;
    Ok(Some(record))
}
pub(super) fn validate_portable(record: &Value) -> Result<()> {
    if !object_keys(record, &["source_sha256", "I", "II"])
        || record["source_sha256"] != SOURCE_SHA.as_str()
    {
        return Err("The captured gem backup uses an unavailable capture revision.".into());
    }
    for set in WeaponSet::ALL {
        let edits = &record[set.label()];
        if edits.to_string().len() > 64_000 {
            return Err("Captured gem edits exceed the storage limit.".into());
        }
        render(set, edits)?;
    }
    Ok(())
}
pub(super) fn write_portable(db: &Connection, build: i64, capture: Option<&Value>) -> Result<()> {
    if let Some(record) = capture {
        for set in WeaponSet::ALL {
            db.execute(
                "INSERT INTO captured_gem_edits(build_id,weapon_set,payload) VALUES(?1,?2,?3)",
                params![build, set.label(), record[set.label()].to_string()],
            )?;
        }
    }
    Ok(())
}
fn restored(db: &Connection, build: i64) -> Result<bool> {
    Ok(db.query_row(
        "SELECT count(*)=2 FROM captured_gem_edits c JOIN builds b ON b.id=c.build_id WHERE c.build_id=?1 AND b.snapshot=1",
        [build], |row| row.get(0),
    )?)
}
/// A field retains its provenance; inherited rows are never exact observations.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum CaptureField<T> {
    Unrecorded,
    Displayed(T),
    Entered(T),
}
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ScopedCaptureGroup {
    pub original_id: String,
    pub skill: CaptureField<String>,
    pub level: CaptureField<u64>,
    pub sockets: Vec<CaptureField<Option<String>>>,
}
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ScopedGemCapture {
    pub source_sha256: String,
    pub set: WeaponSet,
    pub groups: Vec<ScopedCaptureGroup>,
}

impl Store {
    /// Only the bundled plan and explicit copies/restores of its edited in-game record.
    pub fn captured_gem_groups(&self, build: i64, set: WeaponSet) -> Result<Vec<Value>> {
        if (build == 0 && !self.example_visible()?) || (build != 0 && !restored(&self.db, build)?) {
            return Err("This build has no in-game gem record.".into());
        }
        render(set, &stored(&self.db, build, set)?)
    }
    pub fn scoped_gem_capture(&self, build: i64, set: WeaponSet) -> Result<ScopedGemCapture> {
        if (build == 0 && !self.example_visible()?) || (build != 0 && !restored(&self.db, build)?) {
            return Err("This build has no in-game gem record.".into());
        }
        let edits = stored(&self.db, build, set)?;
        let rows = render(set, &edits)?;
        let groups = baseline(set)
            .iter()
            .zip(rows)
            .enumerate()
            .map(|(i, (source, row))| {
                use CaptureField::{Displayed, Entered, Unrecorded};
                let edit = &edits[i.to_string()];
                let local = source["captureSet"] == set.label()
                    && source["recordedOutsideSet"] != true
                    && exact(source);
                let changed = !edit["active"].is_null();
                let skill = if changed {
                    Entered(id(&row).to_owned())
                } else if local {
                    Displayed(id(source).to_owned())
                } else {
                    Unrecorded
                };
                let level = match row["lv"].as_u64() {
                    Some(lv) if changed => Entered(lv),
                    Some(lv) if local && row["levelKind"] == "displayed_effective" => Displayed(lv),
                    _ => Unrecorded,
                };
                let local_sockets = id(&row) == id(source)
                    && local
                    && source["socketCaptureSet"] == set.label()
                    && source["inheritedSockets"] != true;
                let rows = row["links"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .enumerate()
                    .map(|(j, link)| {
                        let socket_edit = edit["sockets"].get(j.to_string());
                        match socket_edit {
                            Some(v) if v.is_null() => Entered(None),
                            Some(_) if exact(link) => Entered(Some(id(link).to_owned())),
                            _ if local_sockets && exact(link) => {
                                Displayed(Some(id(link).to_owned()))
                            }
                            _ if local_sockets
                                && link.is_null()
                                && source["capacityKnown"] == true =>
                            {
                                Displayed(None)
                            }
                            _ => Unrecorded,
                        }
                    })
                    .collect::<Vec<_>>();
                let mut sockets = rows;
                if source["capacityKnown"] == true
                    && let Some(cap) = source["cap"].as_u64().filter(|n| *n <= 10)
                {
                    sockets.resize(sockets.len().max(cap as usize), Unrecorded);
                }
                ScopedCaptureGroup {
                    original_id: id(source).to_owned(),
                    skill,
                    level,
                    sockets,
                }
            })
            .collect();
        Ok(ScopedGemCapture {
            source_sha256: SOURCE_SHA.clone(),
            set,
            groups,
        })
    }
    /// Read the exact captured notes for both sets without modifying the store.
    /// A native snapshot alone is not evidence that an in-game record exists.
    pub fn capture_edit_draft(&self, build: i64) -> Result<CaptureDraft> {
        self.capture_edit_draft_on(&self.db, build)
    }

    fn capture_edit_draft_on(&self, db: &Connection, build: i64) -> Result<CaptureDraft> {
        if (build == 0 && !self.example_visible()?)
            || (build != 0
                && (!restored(db, build)?
                    || db.query_row(
                        "SELECT archived FROM builds WHERE id=?1",
                        [build],
                        |row| row.get::<_, bool>(0),
                    )?))
        {
            return Err("This build has no editable in-game gem record.".into());
        }
        // Read both sets in one SQLite statement; no mixed two-read revision.
        let mut edits = [json!({}), json!({})];
        let mut stmt =
            db.prepare("SELECT weapon_set,payload FROM captured_gem_edits WHERE build_id=?1")?;
        let rows = stmt.query_map([build], |row| {
            Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?))
        })?;
        for row in rows {
            let (set, payload) = row?;
            let set = WeaponSet::from_label(&set).ok_or("Unknown captured weapon set.")?;
            if payload.len() > 64_000 {
                return Err("Captured gem edits exceed the storage limit.".into());
            }
            edits[set_index(set)] = serde_json::from_str(&payload)?;
        }
        for set in WeaponSet::ALL {
            render(set, &edits[set_index(set)])?;
        }
        Ok(CaptureDraft { build, edits })
    }

    /// Persist the exact reviewed candidate inside the caller's transaction.
    /// Both set revisions must still match, even for an edit of one set only.
    pub fn save_capture_edit_on(
        &self,
        tx: &Transaction<'_>,
        build: i64,
        expected_capture_sha: &str,
        draft: &CaptureDraft,
    ) -> Result<String> {
        let current = self.capture_edit_draft_on(tx, build)?;
        if draft.build != build || current.revision() != expected_capture_sha {
            return Err(
                "The in-game record changed in another window. Reopen this view to edit.".into(),
            );
        }
        let payloads = [draft.edits[0].to_string(), draft.edits[1].to_string()];
        for set in WeaponSet::ALL {
            let i = set_index(set);
            render(set, &draft.edits[i])?;
            if payloads[i].len() > 64_000 {
                return Err("Captured gem edits exceed the storage limit.".into());
            }
        }
        for set in WeaponSet::ALL {
            let i = set_index(set);
            if draft.edits[i] == current.edits[i] {
                continue;
            }
            tx.execute(
                "INSERT INTO captured_gem_edits(build_id,weapon_set,payload) VALUES(?1,?2,?3)
                 ON CONFLICT(build_id,weapon_set) DO UPDATE SET payload=excluded.payload",
                params![build, set.label(), payloads[i]],
            )?;
        }
        Ok(draft.revision())
    }

    pub fn edit_captured_gem(
        &self,
        build: i64,
        set: WeaponSet,
        expected_rows: &[Value],
        target: gem_picker::Target,
        selected: Option<&str>,
        displayed_level: u8,
    ) -> Result<()> {
        let tx = Transaction::new_unchecked(&self.db, TransactionBehavior::Immediate)?;
        let mut draft = self.capture_edit_draft_on(&tx, build)?;
        if draft.groups(set)? != expected_rows {
            return Err(
                "The in-game record changed in another window. Reopen this view to edit.".into(),
            );
        }
        let revision = draft.revision();
        draft.edit(set, target, selected, displayed_level)?;
        self.save_capture_edit_on(&tx, build, &revision, &draft)?;
        tx.commit()?;
        Ok(())
    }
}

/// An immutable-source, build-specific candidate. This is separate from all
/// planned calculator inputs and can only be persisted with an exact pin.
#[derive(Clone, Debug)]
pub struct CaptureDraft {
    build: i64,
    edits: [Value; 2],
}
fn set_index(set: WeaponSet) -> usize {
    usize::from(set == WeaponSet::II)
}
impl CaptureDraft {
    pub fn revision(&self) -> String {
        let identity = json!({"build_id":self.build,"source_sha256":&*SOURCE_SHA,
                              "I":self.edits[0],"II":self.edits[1]});
        format!("{:x}", Sha256::digest(identity.to_string().as_bytes()))
    }
    pub fn groups(&self, set: WeaponSet) -> Result<Vec<Value>> {
        render(set, &self.edits[set_index(set)])
    }
    pub fn edit(
        &mut self,
        set: WeaponSet,
        target: gem_picker::Target,
        selected: Option<&str>,
        displayed_level: u8,
    ) -> Result<()> {
        let mut edits = self.edits[set_index(set)].clone();
        let current = render(set, &edits)?;
        let base = baseline(set)
            .get(target.group)
            .ok_or("Unknown captured skill group.")?;
        let row = current
            .get(target.group)
            .ok_or("Unknown captured skill group.")?;
        let mode = gem_picker::kind(&picker_model(&current), target)
            .ok_or("This captured position isn't editable.")?;
        let edit_key = target.group.to_string();
        let entry = edits
            .as_object_mut()
            .ok_or("Malformed captured gem edits.")?
            .entry(edit_key)
            .or_insert_with(|| json!({"source":base["id"],"active":null,"sockets":{}}));
        match target.socket {
            Some(i) => {
                let old = row["links"]
                    .get(i)
                    .ok_or("This socket was not visible in the capture.")?;
                let key = selected.unwrap_or("");
                if (selected.is_none() && old.is_null())
                    || (key == id(old)
                        && (gem_picker::support(key)
                            || old["lv"].as_u64() == Some(displayed_level as u64)))
                {
                    return Err("This captured socket is unchanged.".into());
                }
                if selected.is_some_and(|id| !gem_picker::support_placement_allowed(id)) {
                    return Err("This gem is no longer available for new support links.".into());
                }
                entry["sockets"][i.to_string()]=selected.map_or(Value::Null, |k|
                    json!({"id":k,"lv": if gem_picker::support(k) {Value::Null} else {json!(displayed_level)}}));
            }
            None => {
                if mode != gem_picker::SlotKind::Active {
                    return Err("This active skill isn't directly socketed.".into());
                }
                let chosen = selected.ok_or("Choose a skill gem.")?;
                if chosen == id(row) && row["lv"] == displayed_level {
                    return Err("This captured skill is unchanged.".into());
                }
                if chosen != id(row) {
                    if chosen == id(base) {
                        // Returning to the original skill still clears the
                        // replaced layout; it does not fabricate old links.
                        let positions = base["links"]
                            .as_array()
                            .into_iter()
                            .flatten()
                            .enumerate()
                            .map(|(i, _)| (i.to_string(), Value::Null))
                            .collect::<serde_json::Map<String, Value>>();
                        entry["sockets"] = Value::Object(positions);
                    } else {
                        entry["sockets"] = json!({});
                    }
                }
                entry["active"] = json!({"id":chosen,"lv":displayed_level});
            }
        }
        render(set, &edits)?;
        if edits.to_string().len() > 64_000 {
            return Err("Captured gem edits exceed the storage limit.".into());
        }
        self.edits[set_index(set)] = edits;
        Ok(())
    }
    pub fn replay(&mut self, op: &Value) -> Result<()> {
        let (set, target, selected, level) = parse_operation(op)?;
        self.edit(set, target, selected, level)
    }
}

/// The captured editor has its own vocabulary: displayed levels are not
/// planned base levels, and a visible socket cannot be invented from capacity.
pub const OPS: &[&str] = &["set_captured_gem"];
pub fn is_operation(op: &Value) -> bool {
    op["op"].as_str().is_some_and(|s| OPS.contains(&s))
}
fn parse_operation(op: &Value) -> Result<(WeaponSet, gem_picker::Target, Option<&str>, u8)> {
    if !object_keys(
        op,
        &[
            "op",
            "source",
            "weapon_set",
            "group",
            "socket",
            "gem_id",
            "displayed_level",
        ],
    ) || !is_operation(op)
        || op["source"] != "in_game"
    {
        return Err("Captured gem operation requires explicit in_game source, weapon_set, group, socket, gem_id and displayed_level.".into());
    }
    let set = match op["weapon_set"].as_u64() {
        Some(1) => WeaponSet::I,
        Some(2) => WeaponSet::II,
        _ => return Err("Expected weapon_set 1 or 2.".into()),
    };
    let pos = |v: &Value| {
        v.as_u64()
            .and_then(|n| usize::try_from(n).ok())
            .filter(|n| *n <= 1000)
    };
    let group = pos(&op["group"]).ok_or("Invalid captured group index.")?;
    let socket = if op["socket"].is_null() {
        None
    } else {
        Some(pos(&op["socket"]).ok_or("Invalid captured socket index.")?)
    };
    let selected = if op["gem_id"].is_null() && socket.is_some() {
        None
    } else {
        Some(
            op["gem_id"]
                .as_str()
                .filter(|s| !s.is_empty() && s.len() <= 512 && !s.chars().any(char::is_control))
                .ok_or("Expected an exact gem ID; null only clears a captured socket.")?,
        )
    };
    let level = op["displayed_level"]
        .as_u64()
        .filter(|n| (1..=100).contains(n))
        .ok_or("Displayed gem level must be 1..=100.")? as u8;
    Ok((set, gem_picker::Target { group, socket }, selected, level))
}
pub fn parse(op: &Value) -> Result<Value> {
    parse_operation(op)?;
    Ok(op.clone())
}

#[cfg(test)]
mod tests {
    use super::*;
    use gem_picker::Target;

    #[test]
    fn captured_draft_requires_exact_scope_and_preserves_original_model() {
        let store = Store::memory().unwrap();
        let original_model = store.builtin_plan().unwrap().model(calc::planned());
        let draft = store.capture_edit_draft(0).unwrap();
        let orig_i = draft.groups(WeaponSet::I).unwrap();
        let orig_ii = draft.groups(WeaponSet::II).unwrap();
        let target = Target {
            group: 0,
            socket: Some(0),
        };
        let candidate = gem_picker::candidates(&picker_model(&orig_i), target, "Rapid Attacks II")
            .into_iter()
            .find(|r| r.name == "Rapid Attacks II")
            .unwrap();
        let op = json!({"op":"set_captured_gem","source":"in_game","weapon_set":1,
            "group":0,"socket":0,"gem_id":candidate.id,"displayed_level":1});
        let mut next = draft.clone();
        let mut invalid = op.clone();
        invalid["source"] = json!("planned");
        assert!(next.replay(&invalid).is_err());
        let mut invalid = op.clone();
        invalid["socket"] = json!(1000);
        assert!(next.replay(&invalid).is_err());
        let mut invalid = op.clone();
        invalid["extraneous"] = json!(1);
        assert!(next.replay(&invalid).is_err());
        assert_eq!(next.revision(), draft.revision());
        next.replay(&op).unwrap();
        assert_ne!(next.revision(), draft.revision());
        assert_eq!(
            store.capture_edit_draft(0).unwrap().revision(),
            draft.revision()
        );
        assert_eq!(next.groups(WeaponSet::II).unwrap(), orig_ii);
        // A separate Set II edit invalidates the combined revision despite Set I being untouched.
        let other = gem_picker::candidates(&picker_model(&orig_ii), target, "Rapid Attacks I")
            .into_iter()
            .find(|r| r.name == "Rapid Attacks I")
            .unwrap();
        store
            .edit_captured_gem(0, WeaponSet::II, &orig_ii, target, Some(&other.id), 1)
            .unwrap();
        let tx = Transaction::new_unchecked(&store.db, TransactionBehavior::Immediate).unwrap();
        assert!(
            store
                .save_capture_edit_on(&tx, 0, &draft.revision(), &next)
                .is_err()
        );
        tx.rollback().unwrap();
        assert_eq!(store.captured_gem_groups(0, WeaponSet::I).unwrap(), orig_i);
        let mut reviewed = store.capture_edit_draft(0).unwrap();
        let rev = reviewed.revision();
        let kept_ii = reviewed.groups(WeaponSet::II).unwrap();
        reviewed.replay(&op).unwrap();
        let tx = Transaction::new_unchecked(&store.db, TransactionBehavior::Immediate).unwrap();
        let committed = store.save_capture_edit_on(&tx, 0, &rev, &reviewed).unwrap();
        tx.commit().unwrap();
        let after = store.capture_edit_draft(0).unwrap();
        assert_eq!(after.revision(), committed);
        assert_eq!(
            after.groups(WeaponSet::I).unwrap()[0]["links"][0]["id"],
            candidate.id
        );
        assert_eq!(after.groups(WeaponSet::II).unwrap(), kept_ii);
        assert_eq!(
            store.builtin_plan().unwrap().model(calc::planned()),
            original_model
        );
        assert!(store.capture_edit_draft(42).is_err());
        let plain = store
            .create("No capture", "Witch", "Infernalist", true)
            .unwrap();
        assert!(store.capture_edit_draft(plain.id).is_err());
        let copy = store
            .duplicate(&store.builtin_plan().unwrap(), "Captured copy")
            .unwrap();
        assert_ne!(
            store.capture_edit_draft(copy.id).unwrap().revision(),
            after.revision()
        );
        let tx = Transaction::new_unchecked(&store.db, TransactionBehavior::Immediate).unwrap();
        assert!(
            store
                .save_capture_edit_on(&tx, copy.id, &after.revision(), &after)
                .is_err()
        );
        tx.rollback().unwrap();
        store.archive(copy.id, true).unwrap();
        assert!(store.capture_edit_draft(copy.id).is_err());
    }

    #[test]
    fn captured_backup_restores_two_sets_without_changing_calculation_inputs() {
        let source = Store::memory().unwrap();
        let target = Target {
            group: 0,
            socket: Some(0),
        };
        let mut expected = Vec::new();
        for (set, query) in [
            (WeaponSet::I, "Rapid Attacks II"),
            (WeaponSet::II, "Rapid Attacks I"),
        ] {
            let rows = source.captured_gem_groups(0, set).unwrap();
            let candidate = gem_picker::candidates(&picker_model(&rows), target, query)
                .into_iter()
                .find(|r| r.name == query)
                .unwrap();
            source
                .edit_captured_gem(0, set, &rows, target, Some(&candidate.id), 1)
                .unwrap();
            expected.push(source.captured_gem_groups(0, set).unwrap());
        }
        let backup = source.export_backup(0).unwrap();
        let mut corrupt: Value = serde_json::from_slice(&backup).unwrap();
        assert_eq!(corrupt["schema"], 7);
        let dest = Store::memory().unwrap();
        let plain = dest.export_backup(0).unwrap();
        let imported = dest.import_backup(&backup).unwrap();
        let original = dest.import_backup(&plain).unwrap();
        assert_ne!(imported.id, 0);
        assert_eq!(dest.active().unwrap(), 0);
        for (idx, set) in WeaponSet::ALL.into_iter().enumerate() {
            assert_eq!(
                dest.captured_gem_groups(imported.id, set).unwrap(),
                expected[idx]
            );
            assert_eq!(dest.captured_gem_groups(0, set).unwrap(), baseline(set));
            assert!(dest.captured_gem_groups(original.id, set).is_err());
        }
        let model_without_id = |build: super::super::Build| {
            let mut model = build.model(calc::planned());
            model.as_object_mut().unwrap().remove("workspace_id");
            model
        };
        assert_eq!(
            model_without_id(imported.clone()),
            model_without_id(original)
        );
        let copy = dest
            .duplicate(&imported, "Independent captured copy")
            .unwrap();
        dest.edit_captured_gem(copy.id, WeaponSet::I, &expected[0], target, None, 1)
            .unwrap();
        assert_eq!(
            dest.captured_gem_groups(imported.id, WeaponSet::I).unwrap(),
            expected[0]
        );
        let reexport = dest.export_backup(imported.id).unwrap();
        assert_eq!(backup, reexport);
        corrupt["profile"]["captured_gem_edits"]["source_sha256"] = json!("invalid");
        let before = dest.list().unwrap().len();
        assert!(
            dest.import_backup(&serde_json::to_vec(&corrupt).unwrap())
                .is_err()
        );
        assert_eq!(dest.list().unwrap().len(), before);
    }

    #[test]
    fn captured_edits_are_exact_set_scoped_and_never_calc_inputs() {
        let s = Store::memory().unwrap();
        let seed = s.builtin_plan().unwrap().model(calc::planned());
        let set_i = s.captured_gem_groups(0, WeaponSet::I).unwrap();
        let set_ii = s.captured_gem_groups(0, WeaponSet::II).unwrap();
        let hound = Target {
            group: 0,
            socket: Some(0),
        };
        assert!(gem_picker::editable(&picker_model(&set_i), hound));
        let support = gem_picker::candidates(&picker_model(&set_i), hound, "Rapid Attacks II")
            .into_iter()
            .find(|r| r.name == "Rapid Attacks II")
            .unwrap();
        s.edit_captured_gem(0, WeaponSet::I, &set_i, hound, Some(&support.id), 1)
            .unwrap();
        let edited = s.captured_gem_groups(0, WeaponSet::I).unwrap();
        assert_eq!(edited[0]["links"][0]["id"], support.id);
        assert!(edited[0]["userEditedCapture"] == true);
        assert_eq!(edited[0]["links"][1], set_i[0]["links"][1]);
        assert_eq!(s.captured_gem_groups(0, WeaponSet::II).unwrap(), set_ii);
        assert_eq!(s.builtin_plan().unwrap().model(calc::planned()), seed);
        assert_eq!(baseline(WeaponSet::I), set_i);
        assert!(
            s.edit_captured_gem(0, WeaponSet::I, &set_i, hound, None, 1)
                .is_err()
        );
        let obscured = Target {
            group: 11,
            socket: Some(0),
        };
        assert!(
            s.edit_captured_gem(0, WeaponSet::II, &set_ii, obscured, None, 1)
                .is_err()
        );
        assert!(
            s.edit_captured_gem(42, WeaponSet::II, &set_ii, hound, None, 1)
                .is_err()
        );
        let active = Target {
            group: 8,
            socket: None,
        };
        let spark = gem_picker::candidates(&picker_model(&set_ii), active, "Spark")
            .into_iter()
            .find(|r| r.name == "Spark")
            .unwrap();
        s.edit_captured_gem(0, WeaponSet::II, &set_ii, active, Some(&spark.id), 24)
            .unwrap();
        let row = s.captured_gem_groups(0, WeaponSet::II).unwrap();
        assert_eq!(row[8]["lv"], 24);
        assert!(
            row[8]["links"]
                .as_array()
                .unwrap()
                .iter()
                .all(Value::is_null)
        );
        assert_eq!(row[7], set_ii[7]);
        let original = set_ii[8]["id"].as_str().unwrap();
        s.edit_captured_gem(0, WeaponSet::II, &row, active, Some(original), 17)
            .unwrap();
        assert!(
            s.captured_gem_groups(0, WeaponSet::II).unwrap()[8]["links"]
                .as_array()
                .unwrap()
                .iter()
                .all(Value::is_null)
        );
        let unknown = Target {
            group: 0,
            socket: Some(1),
        };
        s.edit_captured_gem(0, WeaponSet::I, &edited, unknown, None, 1)
            .unwrap();
        assert!(s.captured_gem_groups(0, WeaponSet::I).unwrap()[0]["links"][1].is_null());
        assert_eq!(s.list().unwrap().len(), 1);
    }
}
