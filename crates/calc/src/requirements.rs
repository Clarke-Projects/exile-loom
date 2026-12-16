//! Checked player requirement and sheet inputs for the native planned Witch build.
//! Damage-effective levels never determine gem equipping requirements.
use serde_json::Value;

#[derive(Clone, Copy, Debug, Default)]
pub struct Options {
    /// Explicit nonpositive campaign penalty; do not infer it from level.
    pub elemental_penalty: i64,
    /// Explicit user-confirmed campaign bonuses, Str/Dex/Int and Fire/Cold/Lightning/Chaos.
    pub campaign_attributes: [i64; 3],
    pub campaign_resistances: [i64; 4],
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum State {
    Met,
    Unmet,
    Uncertain,
    Unknown,
    ItemGranted,
}
#[derive(Debug)]
pub struct GemCheck {
    pub name: String,
    pub parent: Option<String>,
    pub base_level: Option<u64>,
    pub character_level_required: Option<i64>,
    pub attribute_requirements: Option<[i64; 3]>,
    pub state: State,
    pub reason: &'static str,
}
#[derive(Debug)]
pub struct Capacity {
    pub used: [usize; 3],
    pub available: [[i64; 2]; 3],
    pub state: State,
}
#[derive(Debug)]
pub struct Resistance {
    pub uncapped: [i64; 2],
    pub cap: [i64; 2],
    pub effective: [i64; 2],
}
#[derive(Debug)]
pub struct Report {
    pub character_level: i64,
    pub attributes: [[i64; 2]; 3],
    pub resistances: [Resistance; 4],
    pub gems: Vec<GemCheck>,
    pub support_capacity: Capacity,
    pub notes: Vec<String>,
    pub sources: Vec<String>,
}
const ATTRS: [&str; 3] = ["strength", "dexterity", "intelligence"];
const ELEMENTS: [&str; 4] = ["fire", "cold", "lightning", "chaos"];
#[derive(Default)]
struct Mods {
    flat: [i64; 3],
    inc: [i64; 3],
    res: [i64; 4],
    cap: [i64; 4],
}
fn attr(s: &str) -> Option<usize> {
    ATTRS.iter().position(|a| *a == s)
}
fn resistance(m: &mut Mods, s: &str, max: bool, v: i64) -> bool {
    let dst = if max { &mut m.cap } else { &mut m.res };
    if matches!(s, "all elemental" | "all_elements") {
        dst[..3].iter_mut().for_each(|n| *n += v);
    } else if let Some(i) = ELEMENTS.iter().position(|e| *e == s) {
        dst[i] += v;
    } else {
        return false;
    }
    true
}
fn item_id(m: &mut Mods, id: &str, v: i64) -> bool {
    if id == "additional_all_attributes" {
        m.flat.iter_mut().for_each(|n| *n += v);
        return true;
    }
    if let Some(i) = id.strip_prefix("additional_").and_then(attr) {
        m.flat[i] += v;
        return true;
    }
    if let Some(i) = id.strip_suffix("_+%").and_then(attr) {
        m.inc[i] += v;
        return true;
    }
    if id == "base_resist_all_elements_%" {
        return resistance(m, "all elemental", false, v);
    }
    if id == "additional_maximum_all_elemental_resistances_%" {
        return resistance(m, "all elemental", true, v);
    }
    if let Some(k) = id
        .strip_prefix("base_")
        .and_then(|s| s.strip_suffix("_damage_resistance_%"))
    {
        return resistance(
            m,
            k.trim_start_matches("maximum_"),
            k.starts_with("maximum_"),
            v,
        );
    }
    false
}
fn passive_line(m: &mut Mods, s: &str) -> bool {
    let l = s.trim().to_ascii_lowercase();
    let Some((num, body)) = l.split_once(' ') else {
        return false;
    };
    let pct = num.ends_with('%');
    let Ok(v) = num.trim_end_matches('%').parse::<i64>() else {
        return false;
    };
    if let Some(k) = body.strip_prefix("to ") {
        if !pct && k == "all attributes" {
            m.flat.iter_mut().for_each(|x| *x += v);
            return true;
        }
        if !pct && k.split(" and ").all(|x| attr(x).is_some()) {
            for x in k.split(" and ") {
                m.flat[attr(x).unwrap()] += v;
            }
            return true;
        }
        let max = k.starts_with("maximum ") || k.starts_with("all maximum ");
        let k = k.trim_start_matches("maximum ");
        if pct {
            if let Some(r) = k
                .strip_suffix(" resistances")
                .or_else(|| k.strip_suffix(" resistance"))
            {
                return resistance(
                    m,
                    if r == "all maximum elemental" {
                        "all elemental"
                    } else {
                        r
                    },
                    max,
                    v,
                );
            }
        }
    }
    if pct {
        let op = body
            .strip_prefix("increased ")
            .map(|s| (s, v))
            .or_else(|| body.strip_prefix("reduced ").map(|s| (s, -v)));
        if let Some((s, v)) = op {
            if s == "all attributes" {
                m.inc.iter_mut().for_each(|n| *n += v);
                return true;
            }
            if s.split(" and ").all(|x| attr(x).is_some()) {
                for x in s.split(" and ") {
                    m.inc[attr(x).unwrap()] += v;
                }
                return true;
            }
        }
    }
    false
}
fn relevant(s: &str) -> bool {
    let s = s.to_ascii_lowercase();
    !s.starts_with("allies ")
        && !s.starts_with("allies_")
        && !s.starts_with("minions ")
        && !s.starts_with("minion_")
        && ([
            "strength",
            "dexterity",
            "intelligence",
            "attributes",
            "resist",
        ]
        .iter()
        .any(|k| s.contains(k)))
}
fn affects_attr(s: &str) -> bool {
    let s = s.to_ascii_lowercase();
    relevant(&s)
        && ["strength", "dexterity", "intelligence", "attribute"]
            .iter()
            .any(|k| s.contains(k))
}
fn typed_interval(v: &Value) -> Option<[i64; 2]> {
    v.as_i64().map(|n| [n, n]).or_else(|| {
        let lo = v["min"].as_i64()?;
        let hi = v["max"].as_i64()?;
        (lo <= hi).then_some([lo, hi])
    })
}
fn verdict(
    level: i64,
    attrs: [[i64; 2]; 3],
    lev_req: i64,
    req: [i64; 3],
    unknown_attr: bool,
) -> State {
    if level < lev_req {
        return State::Unmet;
    }
    if unknown_attr && req.iter().any(|r| *r > 0) {
        return State::Unknown;
    }
    if (0..3).any(|i| attrs[i][1] < req[i]) {
        State::Unmet
    } else if (0..3).any(|i| attrs[i][0] < req[i]) {
        State::Uncertain
    } else {
        State::Met
    }
}
pub fn evaluate(b: &Value, options: Options) -> Result<Report, &'static str> {
    let t: Value = serde_json::from_str(include_str!(
        "../../../assets/preview/requirement-inputs.json"
    ))
    .expect("pinned requirements");
    if b["schema"] != 1
        || b["catalog"] != t["catalog"]
        || b["tree_revision"] != t["tree_revision"]
        || b["character_class"] != "Witch"
        || b["ascendancy"] != "Infernalist"
    {
        return Err("Checked requirements need the pinned Witch/Infernalist input");
    }
    let level = b["level"]
        .as_i64()
        .filter(|n| (1..=100).contains(n))
        .ok_or("Unknown character level")?;
    if !(-100..=0).contains(&options.elemental_penalty) {
        return Err("Elemental penalty must be between -100 and 0");
    }
    // Campaign bonuses come from user-confirmed records. Reject impossible
    // values fail-closed instead of silently distorting the sheet; the range
    // mirrors the penalty check so a typo can never enter the totals.
    for value in options.campaign_attributes {
        if !(-100..=100).contains(&value) {
            return Err("Campaign attribute bonus must be between -100 and 100");
        }
    }
    for value in options.campaign_resistances {
        if !(-100..=100).contains(&value) {
            return Err("Campaign resistance bonus must be between -100 and 100");
        }
    }
    let tree = b["tree"].as_array().ok_or("Missing tree allocation")?;
    let items = b["items"].as_array().ok_or("Missing equipment")?;
    let gs = b["gems"].as_array().ok_or("Missing gems")?;
    let mut m = [Mods::default(), Mods::default()];
    for side in &mut m {
        for (i, key) in ["str", "dex", "int"].iter().enumerate() {
            side.flat[i] = t["base_attributes"][key]
                .as_i64()
                .ok_or("Missing class start")?
                + options.campaign_attributes[i];
        }
        side.res = options.campaign_resistances;
        for i in 0..3 {
            side.res[i] += options.elemental_penalty;
        }
        side.cap = [75; 4];
    }
    let mut notes = Vec::new();
    let mut sources = vec!["Pinned Witch class start and 75% base maximum resistances".into()];
    // Indexed loops over the const name lists: labels and the applied totals
    // share one index space, so a future Options change cannot silently
    // label only a subset of the applied campaign values.
    const ATTRIBUTE_NAMES: [&str; 3] = ["Strength", "Dexterity", "Intelligence"];
    const RESISTANCE_NAMES: [&str; 4] = ["Fire", "Cold", "Lightning", "Chaos"];
    for (i, name) in ATTRIBUTE_NAMES.into_iter().enumerate() {
        let value = options.campaign_attributes[i];
        if value != 0 {
            sources.push(format!("Recorded campaign reward: {value:+} {name}"));
        }
    }
    for (i, name) in RESISTANCE_NAMES.into_iter().enumerate() {
        let value = options.campaign_resistances[i];
        if value != 0 {
            sources.push(format!(
                "Recorded campaign reward: {value:+}% {name} resistance"
            ));
        }
        if i < 3 && options.elemental_penalty != 0 {
            sources.push(format!(
                "Recorded campaign penalty: {:+}% {name} resistance",
                options.elemental_penalty
            ));
        }
    }
    if options.elemental_penalty == 0 {
        notes.push(
            "No elemental penalty entered; do not infer campaign progress from level.".into(),
        );
    }
    let mut unknown_attr = false;
    let mut seen = std::collections::BTreeSet::new();
    for n in tree
        .iter()
        .chain(Some(&b["instill"]).filter(|n| !n.is_null()))
    {
        let id = n["id"].as_str().ok_or("Passive without native ID")?;
        if !seen.insert(id) {
            continue;
        } // Equipment instill cannot duplicate an allocated passive.
        let name = n["name"].as_str().unwrap_or(id);
        if n["kind"] == "attribute" {
            let selected = n["attribute"]
                .as_str()
                .or_else(|| {
                    (b["passive_route_edited"] != true)
                        .then(|| t["attributes"][id].as_str())
                        .flatten()
                })
                .map(str::to_ascii_lowercase);
            let qty = n["stats"][0]
                .as_str()
                .and_then(|s| s.strip_prefix('+'))
                .and_then(|s| s.strip_suffix(" to any Attribute"))
                .and_then(|s| s.parse::<i64>().ok());
            if let (Some(k), Some(q)) = (selected.as_deref().and_then(attr), qty) {
                for side in &mut m {
                    side.flat[k] += q;
                }
                sources.push(format!("{name} #{id}: +{q} {}", ATTRS[k]));
            } else {
                unknown_attr = true;
                notes.push(format!("Attribute choice not recorded at passive #{id}."));
            }
            continue;
        }
        for line in n["stats"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(Value::as_str)
            .flat_map(str::lines)
        {
            let [lo, hi] = &mut m;
            if passive_line(lo, line) {
                passive_line(hi, line);
                sources.push(format!("{name}: {line}"));
            } else if relevant(line) {
                unknown_attr |= affects_attr(line);
                notes.push(format!("Not applied from {name}: {line}"));
            }
        }
    }
    let mut slots = std::collections::BTreeSet::new();
    for item in items {
        let id = item["id"].as_str().ok_or("Equipment without native ID")?;
        let slot = item["slot"].as_str().ok_or("Equipment without slot")?;
        if !slots.insert(slot) {
            return Err("Duplicate equipment slot");
        }
        let name = item["name"].as_str().unwrap_or(id);
        if ["life", "mana"].contains(&slot) || slot.starts_with("charm") {
            continue;
        }
        let Some(implicit) = t["base_implicits"][id].as_array() else {
            unknown_attr = true;
            notes.push(format!("No checked base implicits for {name}."));
            continue;
        };
        let stats = item["stats"]
            .as_array()
            .ok_or("Equipment without typed stats")?;
        for entry in implicit {
            let key = entry[2].as_str().ok_or("Malformed base implicit")?;
            let [lo, hi] = &mut m;
            if item_id(
                lo,
                key,
                entry[0].as_i64().ok_or("Malformed base implicit minimum")?,
            ) {
                item_id(
                    hi,
                    key,
                    entry[1].as_i64().ok_or("Malformed base implicit maximum")?,
                );
                sources.push(format!("{name} ({slot}) base implicit: {key}"));
            }
        }
        for e in stats {
            let key = e[0].as_str().ok_or("Malformed equipment stat ID")?;
            let label = e[2].as_str().unwrap_or(key);
            let Some([a, b]) = typed_interval(&e[1]) else {
                if relevant(key) || relevant(label) {
                    unknown_attr |= affects_attr(key) || affects_attr(label);
                    notes.push(format!("Unmodeled roll on {name}: {label}"));
                }
                continue;
            };
            let [lo, hi] = &mut m;
            if item_id(lo, key, a) {
                item_id(hi, key, b);
                sources.push(format!("{name} ({slot}): {label}"));
            } else if relevant(key) || relevant(label) {
                unknown_attr |= affects_attr(key) || affects_attr(label);
                notes.push(format!("Not applied from {name}: {label}"));
            }
        }
        for s in item["sockets"].as_array().into_iter().flatten() {
            if s["state"] != "empty" {
                notes.push(format!("{name}: socket augment is outside this calculation; only verified item modifiers are included."));
            }
        }
    }
    let attrs = std::array::from_fn(|i| {
        let a = m[0].flat[i].max(0) * (100 + m[0].inc[i]).max(0) / 100;
        let b = m[1].flat[i].max(0) * (100 + m[1].inc[i]).max(0) / 100;
        [a.min(b), a.max(b)]
    });
    let resistances = std::array::from_fn(|i| {
        let uncapped = [m[0].res[i], m[1].res[i]];
        let cap = [m[0].cap[i].min(90), m[1].cap[i].min(90)];
        Resistance {
            uncapped,
            cap,
            effective: [uncapped[0].min(cap[0]), uncapped[1].min(cap[1])],
        }
    });
    let mut gems = Vec::new();
    let mut used = [0; 3];
    let mut capacity_unknown = unknown_attr;
    let mut gem = |g: &Value, parent: Option<&str>| {
        let id = g["id"].as_str().unwrap_or("");
        let row = &t["skills"][id];
        let name = g["name"].as_str().unwrap_or(id);
        if row["role"] == "support" {
            match row["color"].as_str() {
                Some("r") => used[0] += 1,
                Some("g") => used[1] += 1,
                Some("b") => used[2] += 1,
                _ => capacity_unknown = true,
            }
            return;
        }
        if row.is_null() {
            capacity_unknown = true;
        }
        let mut r = GemCheck {
            name: name.into(),
            parent: parent.map(str::to_owned),
            base_level: None,
            character_level_required: None,
            attribute_requirements: None,
            state: State::Unknown,
            reason: "No verified gem equip requirements for this source or level.",
        };
        if row["role"] == "item" {
            if items.iter().any(|i| {
                i["granted"]
                    .as_array()
                    .is_some_and(|a| a.iter().any(|v| v == name))
            }) {
                r.state = State::ItemGranted;
                r.reason =
                    "Granted by selected equipment; not an independently equipped skill gem.";
            } else {
                r.reason = "No selected equipment provides this granted skill.";
            }
        } else {
            let lv = g["lv"].as_u64().filter(|n| (1..=20).contains(n));
            r.base_level = lv;
            if let Some(c) = lv.and_then(|n| row["levels"][n.to_string()].as_i64()) {
                r.character_level_required = Some(c);
                if let Some(w) = row["weights"].as_object() {
                    let a: Vec<i64> = ATTRS.iter().filter_map(|k| w[*k].as_i64()).collect();
                    if let Ok(a) = <[i64; 3]>::try_from(a) {
                        let req = a.map(|weight| {
                            if weight == 0 {
                                0
                            } else {
                                let n = ((5. + (c as f64 - 3.) * 1.7)
                                    * (weight as f64 / 100.).powf(0.9))
                                .round() as i64
                                    + 4;
                                if n < 8 { 0 } else { n }
                            }
                        });
                        r.attribute_requirements = Some(req);
                        r.state = verdict(level, attrs, c, req, unknown_attr);
                        r.reason = if r.state == State::Unknown {
                            "An attribute source is unknown."
                        } else {
                            "Pinned base gem requirement (PoB2 weighted attribute rule)."
                        };
                    }
                } else if level < c {
                    r.state = State::Unmet;
                    r.reason = "Character level is below the pinned level; attribute requirements are unverified.";
                }
            }
        }
        gems.push(r);
    };
    for g in gs {
        gem(g, None);
        for l in g["links"].as_array().into_iter().flatten() {
            gem(l, g["name"].as_str());
        }
    }
    let available = attrs.map(|[a, b]| [a / 5, b / 5]);
    let state = if capacity_unknown {
        State::Unknown
    } else if (0..3).any(|i| used[i] as i64 > available[i][1]) {
        State::Unmet
    } else if (0..3).any(|i| used[i] as i64 > available[i][0]) {
        State::Uncertain
    } else {
        State::Met
    };
    Ok(Report {
        character_level: level,
        attributes: attrs,
        resistances,
        gems,
        support_capacity: Capacity {
            used,
            available,
            state,
        },
        notes,
        sources,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    #[test]
    fn native_plants_use_base_requirement_and_nesting() {
        let mut b = crate::planned();
        let r = evaluate(&b, Options::default()).unwrap();
        assert_eq!(r.attributes, [[87, 87], [7, 7], [195, 195]]);
        for row in r
            .gems
            .iter()
            .filter(|r| ["Entangle", "Thrashing Vines", "Thunderstorm"].contains(&r.name.as_str()))
        {
            assert_eq!(row.base_level, Some(20));
            assert_eq!(row.character_level_required, Some(90));
            assert_eq!(row.attribute_requirements, Some([86, 0, 86]));
            assert_eq!(row.state, State::Met);
        }
        assert_eq!(
            r.gems
                .iter()
                .filter(|r| r.parent.as_deref() == Some("Demon Magus"))
                .count(),
            3
        );
        assert!(r.gems.iter().any(|r| r.name == "Heart of Ice"
            && r.state == State::ItemGranted
            && r.base_level.is_none()));
        assert!(
            r.gems
                .iter()
                .any(|r| r.name == "Demon Magus" && r.state == State::Unknown)
        );
        b["level"] = json!(89);
        b["gems"][0]["effective"] = json!(30);
        assert_eq!(
            evaluate(&b, Options::default()).unwrap().gems[0].state,
            State::Unmet
        );
        b["level"] = json!(90);
        b["tree"]
            .as_array_mut()
            .unwrap()
            .retain(|n| n["id"] != "11248");
        assert_eq!(
            evaluate(&b, Options::default()).unwrap().gems[0].state,
            State::Unmet
        );
    }
    #[test]
    fn native_resistance_uncapped_and_player_scope() {
        let mut b = crate::planned();
        let r = evaluate(
            &b,
            Options {
                elemental_penalty: -60,
                ..Options::default()
            },
        )
        .unwrap();
        assert_eq!(
            r.resistances.map(|r| r.uncapped),
            [[96, 96], [75, 75], [75, 75], [103, 115]]
        );
        b["items"][0]["stats"].as_array_mut().unwrap().push(json!([
            "base_maximum_fire_damage_resistance_%",
            30,
            "+30% to maximum Fire Resistance"
        ]));
        let r = evaluate(&b, Options::default()).unwrap();
        assert_eq!(r.resistances[0].effective, [90, 90]);
        assert_eq!(r.resistances[1].cap, [75, 75]); // ally/minion maximum lines do not leak
        assert_eq!(r.support_capacity.available, [[17, 17], [1, 1], [39, 39]]);
        assert_eq!(r.support_capacity.used, [7, 0, 17]);
        assert_eq!(r.support_capacity.state, State::Met);
        assert!(r.notes.iter().any(|n| n.contains("socket augment")));
        for _ in 0..24 {
            b["gems"][0]["links"].as_array_mut().unwrap().push(json!({
                "id":"Metadata/Items/Gems/SupportGemGlaciation","name":"Freeze"
            }));
        }
        let r = evaluate(&b, Options::default()).unwrap();
        assert_eq!(r.support_capacity.state, State::Unmet);
        assert_eq!(r.gems[0].state, State::Met); // capacity is independent of this skill's own requirements
        b["gems"][0]["links"][1]["id"] = json!("unrecognized-support");
        assert_eq!(
            evaluate(&b, Options::default())
                .unwrap()
                .support_capacity
                .state,
            State::Unknown
        );
    }
}

#[cfg(test)]
mod campaign_trace_test {
    use super::*;
    #[test]
    fn campaign_options_are_in_totals_and_exact_stat_sources() {
        let b = crate::planned();
        let base = evaluate(&b, Options::default()).unwrap();
        // Every entry non-zero: if a future Options change silently dropped
        // a label, the missing-string assertion below fails (truncation guard).
        let changed = evaluate(
            &b,
            Options {
                campaign_attributes: [5, 7, 9],
                campaign_resistances: [10, 20, 30, 2],
                elemental_penalty: -20,
            },
        )
        .unwrap();
        assert_eq!(changed.attributes[0][0], base.attributes[0][0] + 5);
        assert_eq!(changed.attributes[1][0], base.attributes[1][0] + 7);
        assert_eq!(changed.attributes[2][0], base.attributes[2][0] + 9);
        assert_eq!(
            changed.resistances[0].uncapped[0],
            base.resistances[0].uncapped[0] - 10
        );
        assert_eq!(
            changed.resistances[1].uncapped[0],
            base.resistances[1].uncapped[0]
        );
        assert_eq!(
            changed.resistances[2].uncapped[0],
            base.resistances[2].uncapped[0] + 10
        );
        assert_eq!(
            changed.resistances[3].uncapped[0],
            base.resistances[3].uncapped[0] + 2
        );
        for expected in [
            "Recorded campaign reward: +5 Strength",
            "Recorded campaign reward: +7 Dexterity",
            "Recorded campaign reward: +9 Intelligence",
            "Recorded campaign reward: +10% Fire resistance",
            "Recorded campaign reward: +20% Cold resistance",
            "Recorded campaign reward: +30% Lightning resistance",
            "Recorded campaign reward: +2% Chaos resistance",
            "Recorded campaign penalty: -20% Fire resistance",
            "Recorded campaign penalty: -20% Cold resistance",
            "Recorded campaign penalty: -20% Lightning resistance",
        ] {
            assert!(
                changed.sources.iter().any(|source| source == expected),
                "{expected}"
            );
        }
        assert!(
            !changed
                .sources
                .iter()
                .any(|source| source.contains("penalty") && source.contains("Chaos"))
        );
    }
    #[test]
    fn campaign_bonus_out_of_range_is_rejected() {
        let b = crate::planned();
        let rejected = |attrs: [i64; 3], res: [i64; 4]| {
            evaluate(
                &b,
                Options {
                    campaign_attributes: attrs,
                    campaign_resistances: res,
                    ..Default::default()
                },
            )
            .is_err()
        };
        assert!(rejected([101, 0, 0], [0; 4]));
        assert!(rejected([0, -101, 0], [0; 4]));
        assert!(rejected([0, 0, 0], [0, 0, 0, 101]));
        assert!(rejected([0, 0, 0], [-101, 0, 0, 0]));
        // The documented boundaries stay accepted.
        assert!(
            evaluate(
                &b,
                Options {
                    campaign_attributes: [100, -100, 0],
                    campaign_resistances: [100, -100, 0, 0],
                    ..Default::default()
                },
            )
            .is_ok()
        );
    }
}
