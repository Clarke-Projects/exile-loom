//! Per-character campaign ledger: claims apply only from explicit saved choices.
use serde_json::{Value, json};
use std::collections::BTreeMap;
use std::sync::OnceLock;

pub const RULESET: &str = "1.0.0.4";
pub const MAX_DOCUMENT: usize = 16 * 1024;
pub const HUB_SLOTS: usize = 16;
type R<T> = Result<T, &'static str>;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum State<'a> {
    Unknown,
    Unclaimed,
    Claimed(&'a str),
}
#[derive(Clone, Copy, Default, Debug, PartialEq, Eq)]
pub struct Totals {
    pub spirit: i64,
    pub maximum_life_flat: i64,
    pub maximum_life_increased: i64,
    pub maximum_mana_increased: i64,
    pub mana_regeneration_increased: i64,
    /// Strength / Dexterity / Intelligence.
    pub attributes: [i64; 3],
    /// Fire / Cold / Lightning / Chaos, before caps and any user-entered penalty.
    pub resistances: [i64; 4],
    pub campaign_weapon_set_points: u16,
    pub expedition_weapon_set_points: u16,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Budget {
    pub level_points: u16,
    pub shared_tree_points: u16,
    pub per_weapon_set_limit: u16,
    /// Additional possible weapon-set points across the *catalogued* unknown rows, not a game cap.
    pub unknown_weapon_set_points: u16,
}
#[derive(Debug)]
pub struct Row {
    pub id: &'static str,
    pub name: &'static str,
    pub chapter: u8,
    pub location: &'static str,
    pub state: State<'static>,
    pub label: Option<&'static str>,
    pub evidence_url: Option<&'static str>,
    pub totals: Totals,
    pub unmodeled: bool,
}
#[derive(Debug)]
pub struct Report {
    pub character_id: String,
    pub totals: Totals,
    pub rows: Vec<Row>,
    pub unknown_weapon_set_points: u16,
}
impl Report {
    /// Level contributes ordinary points only. It never asserts that any campaign reward was claimed.
    /// Weapon allocation spends the shared budget; the per-set limit is not a second pool of points.
    pub fn budget(&self, level: u16) -> R<Budget> {
        if !(1..=100).contains(&level) {
            return Err("Character level must be between 1 and 100.");
        }
        let set = self
            .totals
            .campaign_weapon_set_points
            .checked_add(self.totals.expedition_weapon_set_points)
            .ok_or("Campaign weapon-set points overflow.")?;
        let shared_tree_points = (level - 1)
            .checked_add(set)
            .ok_or("Shared passive-tree budget overflow.")?;
        Ok(Budget {
            level_points: level - 1,
            shared_tree_points,
            per_weapon_set_limit: set,
            unknown_weapon_set_points: self.unknown_weapon_set_points,
        })
    }
}
pub fn catalog() -> &'static Value {
    static DATA: OnceLock<Value> = OnceLock::new();
    DATA.get_or_init(|| {
        serde_json::from_str(include_str!("../../../assets/preview/campaign-inputs.json"))
            .expect("pinned campaign source")
    })
}
fn defs() -> impl Iterator<Item = &'static Value> {
    catalog()["rows"].as_array().expect("pinned rows").iter()
}
fn txt<'a>(x: &'a Value, k: &str) -> &'a str {
    x[k].as_str().expect("pinned campaign field")
}
fn total(opt: &Value) -> Totals {
    let n = |s: &str| opt[s].as_i64().expect("pinned bonus");
    let a = |s: &str, i| opt[s][i].as_i64().expect("pinned bonus array");
    Totals {
        spirit: n("spirit"),
        maximum_life_flat: opt["maximum_life_flat"].as_i64().unwrap_or(0),
        maximum_life_increased: opt["maximum_life_increased"].as_i64().unwrap_or(0),
        maximum_mana_increased: opt["maximum_mana_increased"].as_i64().unwrap_or(0),
        mana_regeneration_increased: opt["mana_regeneration_increased"].as_i64().unwrap_or(0),
        attributes: std::array::from_fn(|i| a("attributes", i)),
        resistances: std::array::from_fn(|i| a("resistances", i)),
        campaign_weapon_set_points: n("campaign_weapon_set_points")
            .try_into()
            .expect("weapon-set points"),
        expedition_weapon_set_points: n("expedition_weapon_set_points")
            .try_into()
            .expect("expedition weapon-set points"),
    }
}
fn add(t: &mut Totals, r: Totals) {
    t.spirit += r.spirit;
    t.maximum_life_flat += r.maximum_life_flat;
    t.maximum_life_increased += r.maximum_life_increased;
    t.maximum_mana_increased += r.maximum_mana_increased;
    t.mana_regeneration_increased += r.mana_regeneration_increased;
    for i in 0..3 {
        t.attributes[i] += r.attributes[i];
    }
    for i in 0..4 {
        t.resistances[i] += r.resistances[i];
    }
    t.campaign_weapon_set_points += r.campaign_weapon_set_points;
    t.expedition_weapon_set_points += r.expedition_weapon_set_points;
}
fn id_ok(s: &str) -> bool {
    !s.is_empty()
        && s.len() <= 96
        && s.bytes()
            .all(|c| c.is_ascii_alphanumeric() || b"_.-".contains(&c))
        && s != "."
        && s != ".."
}
pub fn empty(character_id: &str) -> R<Value> {
    if !id_ok(character_id) {
        return Err("Expected a stable, opaque character identifier.");
    }
    Ok(json!({"schema":1,"ruleset":RULESET,"character_id":character_id,"claims":[]}))
}
/// Parse a bounded on-disk exchange document. The caller owns persistence and identity binding.
pub fn parse(input: &[u8], expected_character: &str) -> R<Value> {
    if input.len() > MAX_DOCUMENT {
        return Err("Campaign document exceeds 16 KiB.");
    }
    let v: Value = serde_json::from_slice(input).map_err(|_| "Invalid campaign JSON.")?;
    if evaluate(&v)?.character_id != expected_character {
        return Err("Campaign claims belong to a different character.");
    }
    Ok(v)
}
pub fn evaluate(v: &Value) -> R<Report> {
    let map = v
        .as_object()
        .ok_or("Campaign ledger must be a JSON object.")?;
    if !map.keys().all(|k| {
        matches!(
            k.as_str(),
            "schema" | "ruleset" | "character_id" | "claims" | "hub_markers"
        )
    }) || v["schema"] != 1
        || v["ruleset"] != RULESET
    {
        return Err("Unknown campaign ledger schema or ruleset.");
    }
    marker_links(v)?;
    let id = v["character_id"]
        .as_str()
        .filter(|s| id_ok(s))
        .ok_or("Invalid campaign character identifier.")?;
    let list = v["claims"]
        .as_array()
        .ok_or("Campaign claims must be an array.")?;
    if list.len() > defs().count() {
        return Err("Too many campaign claim records.");
    }
    let mut claims: BTreeMap<&str, State<'_>> = BTreeMap::new();
    for row in list {
        let map = row.as_object().ok_or("Invalid campaign claim record.")?;
        let key = row["reward_id"].as_str().ok_or("Reward ID is missing.")?;
        if defs().all(|d| txt(d, "id") != key) {
            return Err("Unknown campaign reward.");
        }
        let state = match row["state"].as_str() {
            Some("unknown") if map.len() == 2 => State::Unknown,
            Some("unclaimed") if map.len() == 2 => State::Unclaimed,
            Some("claimed") if map.len() == 3 => State::Claimed(
                row["choice_id"]
                    .as_str()
                    .ok_or("A claim needs a known explicit choice.")?,
            ),
            _ => return Err("Invalid campaign claim state or fields."),
        };
        if claims.insert(key, state).is_some() {
            return Err("A reward can have at most one claim or choice.");
        }
    }

    let mut totals = Totals::default();
    let mut unknown_weapon_set_points = 0;
    let mut rows = Vec::new();
    for row in defs() {
        let id = txt(row, "id");
        let choices = row["options"].as_array().expect("pinned options");
        let mut r = Row {
            id,
            name: txt(row, "name"),
            chapter: row["chapter"].as_u64().unwrap() as u8,
            location: txt(row, "location"),
            state: State::Unknown,
            label: None,
            evidence_url: None,
            totals: Totals::default(),
            unmodeled: false,
        };
        match claims.get(id).copied().unwrap_or(State::Unknown) {
            State::Unknown => {
                unknown_weapon_set_points += choices
                    .iter()
                    .map(|opt| {
                        let x = total(opt);
                        x.campaign_weapon_set_points + x.expedition_weapon_set_points
                    })
                    .max()
                    .unwrap_or(0);
            }
            State::Unclaimed => r.state = State::Unclaimed,
            State::Claimed(c) => {
                let opt = choices
                    .iter()
                    .find(|x| txt(x, "id") == c)
                    .ok_or("Choice does not belong to this reward.")?;
                r.state = State::Claimed(txt(opt, "id"));
                r.label = Some(txt(opt, "label"));
                r.evidence_url = Some(txt(opt, "source"));
                r.totals = total(opt);
                r.unmodeled = opt["unmodeled"].as_bool().expect("pinned scope");
                add(&mut totals, r.totals);
            }
        }
        rows.push(r);
    }
    Ok(Report {
        character_id: id.into(),
        totals,
        rows,
        unknown_weapon_set_points,
    })
}
#[derive(Debug)]
pub struct HubChoice {
    pub id: String,
    pub lines: Vec<String>,
}
#[derive(Debug)]
pub struct HubReward {
    pub slot: usize,
    pub id: String,
    pub title: String,
    pub options: Vec<HubChoice>,
    pub unmodeled: bool,
}
pub fn verified_hub_rewards() -> &'static [HubReward] {
    static REWARDS: OnceLock<Vec<HubReward>> = OnceLock::new();
    REWARDS.get_or_init(|| {
        let data: Value = serde_json::from_str(include_str!(
            "../../../assets/passive-tree/hub-rewards.json"
        ))
        .expect("bundled hub evidence");
        assert_eq!(data["schema"], 1);
        let mut ids = std::collections::BTreeSet::new();
        let mut slots = std::collections::BTreeSet::new();
        data["slots"]
            .as_array()
            .expect("verified socket rows")
            .iter()
            .map(|row| {
                let slot = usize::try_from(row["slot"].as_u64().expect("socket index"))
                    .expect("socket index");
                let id = txt(row, "id");
                let title = txt(row, "title");
                assert!(
                    slot < HUB_SLOTS && slots.insert(slot) && ids.insert(id) && !title.is_empty()
                );
                let definition = defs()
                    .find(|def| txt(def, "id") == id)
                    .expect("known reward");
                let def_options = definition["options"]
                    .as_array()
                    .expect("known reward options");
                let options = row["options"]
                    .as_array()
                    .expect("verified options")
                    .iter()
                    .map(|o| {
                        let lines = o["lines"]
                            .as_array()
                            .expect("verified tooltip lines")
                            .iter()
                            .map(|s| {
                                s.as_str()
                                    .filter(|s| !s.is_empty())
                                    .expect("verified tooltip line")
                                    .to_owned()
                            })
                            .collect::<Vec<_>>();
                        assert!(!lines.is_empty());
                        HubChoice {
                            id: txt(o, "id").to_owned(),
                            lines,
                        }
                    })
                    .collect::<Vec<_>>();
                assert_eq!(
                    def_options.iter().map(|o| txt(o, "id")).collect::<Vec<_>>(),
                    options.iter().map(|o| o.id.as_str()).collect::<Vec<_>>()
                );
                let unmodeled = def_options.iter().any(|o| o["unmodeled"] == true);
                HubReward {
                    slot,
                    id: id.to_owned(),
                    title: title.to_owned(),
                    options,
                    unmodeled,
                }
            })
            .collect()
    })
}
pub fn hub_reward(slot: usize) -> Option<&'static HubReward> {
    verified_hub_rewards().iter().find(|r| r.slot == slot)
}
/// Screenshot evidence overrides stale guesses for display only. Do not rewrite
/// legacy links and do not infer a campaign claim or character bonus.
pub fn effective_hub_links(v: &Value) -> R<BTreeMap<usize, &str>> {
    let mut links = marker_links(v)?;
    let verified = verified_hub_rewards();
    links.retain(|&slot, id| !verified.iter().any(|r| r.slot == slot || r.id == *id));
    links.extend(verified.iter().map(|r| (r.slot, r.id.as_str())));
    Ok(links)
}

/// Marker identity is optional visual metadata, never evidence of a claim.
pub fn marker_links(v: &Value) -> R<BTreeMap<usize, &str>> {
    let Some(value) = v.get("hub_markers") else {
        return Ok(BTreeMap::new());
    };
    let markers = value.as_object().ok_or("Hub markers must be an object.")?;
    let mut links = BTreeMap::new();
    for (key, value) in markers {
        let slot: usize = key.parse().map_err(|_| "Invalid campaign marker number.")?;
        if slot >= HUB_SLOTS || slot.to_string() != *key {
            return Err("Invalid campaign marker number.");
        }
        let reward = value.as_str().ok_or("Invalid campaign marker reward.")?;
        if defs().all(|d| txt(d, "id") != reward) || links.values().any(|&v| v == reward) {
            return Err("A marker needs a known reward not linked elsewhere.");
        }
        links.insert(slot, reward);
    }
    Ok(links)
}
pub fn link_marker(v: &Value, slot: usize, reward: Option<&str>) -> R<Value> {
    evaluate(v)?;
    if slot >= HUB_SLOTS {
        return Err("Invalid campaign marker number.");
    }
    if hub_reward(slot).is_some()
        || reward.is_some_and(|id| verified_hub_rewards().iter().any(|r| r.id == id))
    {
        return Err("This reward has a screenshot-verified socket.");
    }
    let mut links = marker_links(v)?;
    if let Some(reward) = reward {
        links.insert(slot, reward);
    } else {
        links.remove(&slot);
    }
    let mut out = v.clone();
    if links.is_empty() {
        out.as_object_mut()
            .expect("validated ledger")
            .remove("hub_markers");
    } else {
        out["hub_markers"] = json!(links);
    }
    evaluate(&out)?;
    Ok(out)
}

/// Return a new validated ledger; existing state remains intact if the edit fails.
pub fn set(v: &Value, reward: &str, state: State<'_>) -> R<Value> {
    evaluate(v)?;
    if defs().all(|d| txt(d, "id") != reward) {
        return Err("Unknown campaign reward.");
    }
    let mut out = v.clone();
    let claims = out["claims"].as_array_mut().expect("validated claim array");
    claims.retain(|row| row["reward_id"] != reward);
    match state {
        State::Unknown => {}
        State::Unclaimed => claims.push(json!({"reward_id":reward,"state":"unclaimed"})),
        State::Claimed(c) => {
            claims.push(json!({"reward_id":reward,"state":"claimed","choice_id":c}))
        }
    }
    claims.sort_by(|a, b| a["reward_id"].as_str().cmp(&b["reward_id"].as_str()));
    evaluate(&out)?;
    Ok(out)
}
/// Read the previous offline planner's explicitly saved choices. Marker links are not claims.
/// No character level, screenshot markers or reconstructed Spirit can assert a claim here.
pub fn import_web_v1(character_id: &str, legacy: &Value) -> R<Value> {
    if legacy["schema"] != 1 {
        return Err("Unknown offline campaign ledger schema.");
    }
    let choices = legacy["choices"]
        .as_object()
        .ok_or("No explicit offline campaign choices.")?;
    if choices.len() > defs().count() {
        return Err("Too many offline campaign claims.");
    }
    let mut out = empty(character_id)?;
    for (id, c) in choices {
        let c = c.as_str().ok_or("Invalid offline campaign choice.")?;
        out = set(
            &out,
            id,
            match c {
                "none" => State::Unclaimed,
                "" => State::Unknown,
                _ => State::Claimed(c),
            },
        )?;
    }
    Ok(out)
}
#[cfg(test)]
mod tests {
    #[test]
    fn budget_rejects_overflow_from_external_aggregate_inputs() {
        let mut report = super::Report {
            character_id: "fixture".into(),
            totals: super::Totals {
                campaign_weapon_set_points: u16::MAX,
                expedition_weapon_set_points: 1,
                ..Default::default()
            },
            rows: vec![],
            unknown_weapon_set_points: 0,
        };
        assert_eq!(
            report.budget(1),
            Err("Campaign weapon-set points overflow.")
        );
        report.totals.expedition_weapon_set_points = 0;
        assert_eq!(
            report.budget(100),
            Err("Shared passive-tree budget overflow.")
        );
    }

    use super::*;
    #[test]
    fn verified_hub_evidence_uses_canonical_options_without_inferring_claims() {
        let mut document = empty("example").unwrap();
        document["hub_markers"] = json!({"4":"gemrot","7":"una","15":"crowbell"});
        let effective = effective_hub_links(&document).unwrap();
        assert_eq!(verified_hub_rewards().len(), HUB_SLOTS);
        assert_eq!(effective.get(&7), Some(&"gemrot"));
        assert_eq!(effective.get(&13), Some(&"ngamahu"));
        assert_eq!(effective.get(&15), Some(&"gemcrust"));
        assert_eq!(marker_links(&document).unwrap().get(&15), Some(&"crowbell"));
        assert_eq!(hub_reward(15).unwrap().options[0].lines, ["+40 to Spirit"]);
        assert_eq!(effective.get(&4), Some(&"garukhan"));
        assert_eq!(effective.get(&0), Some(&"beira"));
        assert_eq!(effective.get(&3), Some(&"clans"));
        assert_eq!(effective.get(&6), Some(&"flame"));
        assert_eq!(marker_links(&document).unwrap().get(&7), Some(&"una"));
        assert_eq!(evaluate(&document).unwrap().totals, Totals::default());
        assert!(link_marker(&document, 7, None).is_err());
        assert!(link_marker(&document, 4, Some("tawhoa")).is_err());
        let after = set(&document, "gemrot", State::Claimed("claim")).unwrap();
        assert_eq!(evaluate(&after).unwrap().totals.spirit, 30);
        assert_eq!(
            marker_links(&after).unwrap(),
            marker_links(&document).unwrap()
        );
    }
    #[test]
    fn vial_is_fixed_and_venom_and_clan_choices_do_not_stack() {
        let start = empty("hub-audit").unwrap();
        assert_eq!(evaluate(&start).unwrap().totals, Totals::default());
        let vial = hub_reward(14).unwrap();
        assert_eq!(vial.id, "vial");
        assert_eq!(vial.options.len(), 1);
        assert!(set(&start, "vial", State::Claimed("clarity")).is_err());
        let selected = set(&start, "vial", State::Claimed("claim")).unwrap();
        let selected = set(&selected, "candlemass", State::Claimed("claim")).unwrap();
        let selected = set(&selected, "navali", State::Claimed("claim")).unwrap();
        let selected = set(&selected, "draught", State::Claimed("clarity")).unwrap();
        let selected = set(&selected, "clans", State::Claimed("kabala")).unwrap();
        let totals = evaluate(&selected).unwrap().totals;
        assert_eq!(totals.maximum_life_flat, 20);
        assert_eq!(totals.maximum_life_increased, 5);
        assert_eq!(totals.maximum_mana_increased, 5);
        assert_eq!(totals.mana_regeneration_increased, 25);
        assert_eq!(totals.campaign_weapon_set_points, 0);
        let selected = set(&selected, "draught", State::Claimed("veil")).unwrap();
        let selected = set(&selected, "clans", State::Claimed("sun")).unwrap();
        let report = evaluate(&selected).unwrap();
        assert_eq!(report.totals.mana_regeneration_increased, 0);
        assert_eq!(
            report
                .rows
                .iter()
                .find(|row| row.id == "clans")
                .unwrap()
                .state,
            State::Claimed("sun")
        );
        assert_eq!(
            report
                .rows
                .iter()
                .find(|row| row.id == "draught")
                .unwrap()
                .state,
            State::Claimed("veil")
        );
        assert_eq!(report.totals.maximum_life_increased, 5);
    }
    #[test]
    fn hub_links_validate_and_never_grant_stats_or_points() {
        let original = empty("build-12").unwrap();
        let reward = "crowbell";
        let mut linked = original.clone();
        linked["hub_markers"] = json!({"4":reward});
        assert_eq!(marker_links(&linked).unwrap().get(&4), Some(&reward));
        assert_eq!(evaluate(&linked).unwrap().totals, Totals::default());
        assert_eq!(linked["claims"], original["claims"]);
        assert!(link_marker(&linked, 14, Some(reward)).is_err());
        assert!(link_marker(&linked, HUB_SLOTS, Some(reward)).is_err());
        assert!(link_marker(&linked, 14, Some("not-in-catalog")).is_err());
        assert!(link_marker(&linked, 4, None).is_err());
        assert_eq!(
            effective_hub_links(&linked).unwrap().get(&4),
            Some(&"garukhan")
        );
        assert_eq!(marker_links(&linked).unwrap().get(&4), Some(&reward));
    }
    #[test]
    fn unknown_never_inferred_and_scope_roundtrips() {
        let a = empty("aldur").unwrap();
        let r = evaluate(&a).unwrap();
        assert_eq!(r.rows.len(), 33);
        assert!(r.rows.iter().all(|r| r.state == State::Unknown));
        assert_eq!(r.totals, Totals::default());
        let cap = r.budget(90).unwrap();
        assert_eq!(
            (
                cap.shared_tree_points,
                cap.per_weapon_set_limit,
                cap.unknown_weapon_set_points
            ),
            (89, 0, 25)
        );
        assert!(r.budget(101).is_err());
        assert_eq!(parse(a.to_string().as_bytes(), "aldur").unwrap(), a);
        assert!(parse(a.to_string().as_bytes(), "alt").is_err());
        assert!(parse(&[b' '; MAX_DOCUMENT + 1], "aldur").is_err());
    }
    #[test]
    fn choices_replace_instead_of_stacking_and_scope_traces_stay_separate() {
        let a = empty("aldur").unwrap();
        let a = set(&a, "tawhoa", State::Claimed("dex")).unwrap();
        assert_eq!(evaluate(&a).unwrap().totals.attributes, [0, 5, 0]);
        let a = set(&a, "tawhoa", State::Claimed("res")).unwrap();
        let a = set(&a, "ngamahu", State::Claimed("str")).unwrap();
        let a = set(&a, "gembloom", State::Claimed("claim")).unwrap();
        let a = set(&a, "lesson", State::Claimed("rakiata")).unwrap();
        assert!(set(&a, "tasalio", State::Claimed("str")).is_err());
        let r = evaluate(&a).unwrap();
        assert_eq!(r.totals.attributes, [5, 0, 0]);
        assert_eq!(r.totals.resistances, [0, 0, 5, 0]);
        assert_eq!(r.totals.spirit, 30);
        assert!(
            r.rows
                .iter()
                .any(|r| r.id == "lesson" && r.unmodeled && r.evidence_url.is_some())
        );
        let mut duplicate = a.clone();
        let entry = a["claims"][0].clone();
        duplicate["claims"].as_array_mut().unwrap().push(entry);
        assert!(evaluate(&duplicate).is_err());
    }
    #[test]
    fn highlighted_old_marker_is_not_a_claim_and_points_share_a_budget() {
        let a=import_web_v1("aldur",&json!({"schema":1,"choices":{
            "beira":"none","gembloom":"claim","gemrot":"claim","gemcrust":"claim","uhtred":"claim","vorana":"claim","olroth":"claim"
        },"markers":{"1":"crowbell","2":"beira"},"inferredSpiritRewardIds":["gembloom","gemrot"]})).unwrap();
        let r = evaluate(&a).unwrap();
        assert_eq!(r.totals.spirit, 110);
        assert_eq!(r.totals.resistances, [5, 5, 5, 0]);
        assert_eq!(
            r.rows.iter().find(|r| r.id == "beira").unwrap().state,
            State::Unclaimed
        );
        assert_eq!(
            r.rows.iter().find(|r| r.id == "crowbell").unwrap().state,
            State::Unknown
        );
        let mut full = a;
        for row in defs() {
            if row["options"][0]["campaign_weapon_set_points"] == 2 {
                full = set(&full, txt(row, "id"), State::Claimed("claim")).unwrap();
            }
        }
        let r = evaluate(&full).unwrap();
        assert_eq!(r.totals.campaign_weapon_set_points, 24);
        assert_eq!(r.totals.expedition_weapon_set_points, 1);
        let b = r.budget(100).unwrap();
        assert_eq!(
            (
                b.level_points,
                b.shared_tree_points,
                b.per_weapon_set_limit,
                b.unknown_weapon_set_points
            ),
            (99, 124, 25, 0)
        );
    }
}
