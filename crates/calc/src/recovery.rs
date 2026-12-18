//! Checked resource calculation for the pinned native Witch/Infernalist input format.
//! Rolls, allocation and reservation curves are inputs. Browser readings live only in tests.
use serde_json::Value;

#[derive(Clone, Copy, Debug)]
pub struct RecoveryOptions {
    /// None evaluates the supported range from no minions to the node's cap.
    pub nearby_minions: Option<u32>,
    pub clarity_active: bool,
}
impl Default for RecoveryOptions {
    fn default() -> Self {
        Self {
            nearby_minions: None,
            clarity_active: true,
        }
    }
}
#[derive(Debug)]
pub struct Reservation {
    pub name: String,
    pub level: u64,
    pub count: u64,
    pub base_each: f64,
    pub reserved_each: f64,
}
#[derive(Debug)]
pub struct ResourceReport {
    pub maximum_mana: f64,
    pub maximum_es: [f64; 2],
    pub maximum_life: f64,
    pub intelligence: f64,
    pub spirit_total: f64,
    pub spirit_reserved: f64,
    pub spirit_unreserved: f64,
    pub known_base_reservation: f64,
    pub mana_regen: [f64; 2],
    pub mana_flask: Option<[f64; 2]>,
    pub es_recharge: [f64; 2],
    pub es_recharge_delay: Option<[f64; 2]>,
    pub es_regen: [f64; 2],
    pub reservations: Vec<Reservation>,
    pub sources: Vec<String>,
}
#[derive(Default)]
struct Mods {
    str_: f64,
    int: f64,
    str_inc: f64,
    int_inc: f64,
    mana: f64,
    mana_inc: f64,
    life: f64,
    life_inc: f64,
    es: f64,
    es_inc: f64,
    spirit: f64,
    spirit_inc: f64,
    mana_regen_inc: f64,
    mana_regen_pct: f64,
    mana_regen_flat: f64,
    mana_from_life: f64,
    mana_recovery: f64,
    es_recharge: f64,
    es_recovery: f64,
    es_regen_inc: f64,
    es_regen_pct: f64,
    es_regen_flat: f64,
    es_delay: f64,
    es_delay_flat: f64,
    flask_amount: f64,
    flask_rate: f64,
    flask_mana_rate: f64,
    flask_effect: f64,
    regen_from_minions: Option<(f64, f64)>,
    minion_levels: f64,
    minion_eff: f64,
    undead_eff: f64,
    all_eff: f64,
    no_mana_base: bool,
    no_mana_regen: bool,
    no_es_recharge: bool,
    no_es_regen: bool,
    no_spirit: bool,
    no_int: bool,
    beidat: [bool; 3],
}
#[derive(Default)]
struct Local {
    es: f64,
    es_inc: f64,
    spirit: f64,
    spirit_inc: f64,
}
#[derive(Default)]
struct Rates {
    int: f64,
    life: f64,
    mana: f64,
    es: f64,
    spirit: f64,
    mana_regen: f64,
    es_recharge: f64,
    es_delay: Option<f64>,
    es_regen: f64,
    flask: Option<f64>,
    minion_levels: f64,
    minion_eff: f64,
    undead_eff: f64,
    all_eff: f64,
    sources: Vec<String>,
}
fn text<'a>(v: &'a Value, k: &str) -> &'a str {
    v[k].as_str().unwrap_or("")
}
fn tag(v: &Value, t: &str) -> bool {
    v["tags"]
        .as_array()
        .is_some_and(|a| a.iter().any(|x| x == t))
}
fn factor(v: f64) -> f64 {
    (1. + v / 100.).max(0.)
}
fn floor(v: f64) -> f64 {
    (v + 1e-8).floor().max(0.)
}
fn round(v: f64, n: i32) -> f64 {
    let x = 10_f64.powi(n);
    ((v + 1e-8) * x).round() / x
}
fn prop(p: &Value, k: &str, high: bool) -> f64 {
    p[k].as_f64()
        .or_else(|| p[k][if high { "max" } else { "min" }].as_f64())
        .unwrap_or(0.)
}
fn signed_inc(line: &str, suffix: &str) -> Option<f64> {
    let p = line.strip_suffix(suffix)?;
    if let Some(v) = p.strip_suffix("% increased ") {
        v.parse().ok()
    } else {
        p.strip_suffix("% reduced ")?
            .parse::<f64>()
            .ok()
            .map(|x| -x)
    }
}
fn flat(line: &str, suffix: &str) -> Option<f64> {
    line.strip_suffix(suffix)?.parse().ok()
}
fn inc(line: &str, suffix: &str, out: &mut f64) -> bool {
    if let Some(v) = signed_inc(line, suffix) {
        *out += v;
        true
    } else {
        false
    }
}
fn add(line: &str, suffix: &str, out: &mut f64) -> bool {
    if let Some(v) = flat(line, suffix) {
        *out += v;
        true
    } else {
        false
    }
}
fn stat(m: &mut Mods, local: &mut Local, k: &str, v: f64) -> bool {
    let out = match k {
        "additional_strength" => &mut m.str_,
        "additional_intelligence" => &mut m.int,
        "additional_all_attributes" => {
            m.str_ += v;
            m.int += v;
            return true;
        }
        "base_maximum_mana" => &mut m.mana,
        "base_maximum_life" => &mut m.life,
        "base_maximum_energy_shield" => &mut m.es,
        "maximum_mana_+%" => &mut m.mana_inc,
        "maximum_life_+%" => &mut m.life_inc,
        "maximum_energy_shield_+%" => &mut m.es_inc,
        "base_spirit_from_equipment" | "base_maximum_spirit" | "base_spirit" => &mut m.spirit,
        "spirit_+%" => &mut m.spirit_inc,
        "local_energy_shield" => &mut local.es,
        "local_energy_shield_+%"
        | "local_armour_and_energy_shield_+%"
        | "local_evasion_and_energy_shield_+%"
        | "local_armour_and_evasion_and_energy_shield_+%" => &mut local.es_inc,
        "local_spirit_+%" => &mut local.spirit_inc,
        "global_armour_evasion_energy_shield_+%" => &mut m.es_inc,
        "mana_regeneration_rate_+%"
        | "life_and_mana_regeneration_rate_+%"
        | "player_and_minion_mana_regeneration_rate_+%" => &mut m.mana_regen_inc,
        "base_mana_regeneration_rate_per_minute" => {
            m.mana_regen_flat += v / 60.;
            return true;
        }
        "base_mana_regeneration_rate_per_minute_%" => {
            m.mana_regen_pct += v / 60.;
            return true;
        }
        "base_energy_shield_regeneration_rate_per_minute" => {
            m.es_regen_flat += v / 60.;
            return true;
        }
        "base_energy_shield_regeneration_rate_per_minute_%" => {
            m.es_regen_pct += v / 60.;
            return true;
        }
        "mana_recovery_rate_+%" => &mut m.mana_recovery,
        "energy_shield_recharge_rate_+%" => &mut m.es_recharge,
        "energy_shield_recovery_rate_+%" => &mut m.es_recovery,
        "energy_shield_regeneration_rate_+%" => &mut m.es_regen_inc,
        "energy_shield_delay_-%" => &mut m.es_delay,
        "minion_skill_gem_level_+" => &mut m.minion_levels,
        "flask_mana_to_recover_+%" | "flask_life_and_mana_to_recover_+%" => &mut m.flask_amount,
        "flask_mana_recovery_rate_+%" => &mut m.flask_mana_rate,
        "flask_recovery_rate_+%" => &mut m.flask_rate,
        "flask_effect_+%" | "flask_effect_on_you_+%" => &mut m.flask_effect,
        "reservation_efficiency_+%_of_minion_skills" => &mut m.minion_eff,
        "base_spirit_reservation_efficiency_+%" => &mut m.all_eff,
        _ => return false,
    };
    *out += v;
    true
}
fn passive(m: &mut Mods, line: &str) -> bool {
    let flags = match line {
        "No inherent Mana Regeneration" => Some(&mut m.no_mana_base),
        "You cannot Regenerate Mana" | "Cannot Regenerate Mana" => Some(&mut m.no_mana_regen),
        "Energy Shield does not Recharge"
        | "Life Recharges instead of Energy Shield"
        | "You cannot gain Energy Shield" => Some(&mut m.no_es_recharge),
        "You cannot Recover Energy Shield from Regeneration"
        | "You cannot Regenerate Energy Shield" => Some(&mut m.no_es_regen),
        "You have no Spirit" => Some(&mut m.no_spirit),
        "Gain no inherent bonus from Intelligence" => Some(&mut m.no_int),
        _ => None,
    };
    if let Some(x) = flags {
        *x = true;
        return true;
    }
    if let Some((a,b))=line.split_once("% increased Life and Mana Regeneration Rate for each Minion in your Presence, up to a maximum of ")&&
       let (Ok(a),Some(b))=(a.parse::<f64>(),b.strip_suffix('%').and_then(|b|b.parse::<f64>().ok())){
        m.regen_from_minions=Some((a,b));return true;
    }
    if inc(line, "Mana Regeneration Rate", &mut m.mana_regen_inc)
        || inc(
            line,
            "Life and Mana Regeneration Rate",
            &mut m.mana_regen_inc,
        )
    {
        return true;
    }
    inc(line, "maximum Energy Shield", &mut m.es_inc)
        || inc(line, "maximum Mana", &mut m.mana_inc)
        || inc(line, "maximum Life", &mut m.life_inc)
        || inc(line, "Strength", &mut m.str_inc)
        || inc(line, "Intelligence", &mut m.int_inc)
        || inc(line, "Spirit", &mut m.spirit_inc)
        || inc(
            line,
            "Reservation Efficiency of Minion Skills",
            &mut m.minion_eff,
        )
        || inc(
            line,
            "Reservation Efficiency of Skills which create Undead Minions",
            &mut m.undead_eff,
        )
        || inc(line, "Reservation Efficiency of Skills", &mut m.all_eff)
        || inc(line, "Energy Shield Recharge Rate", &mut m.es_recharge)
        || inc(line, "Energy Shield Recovery Rate", &mut m.es_recovery)
        || inc(line, "Energy Shield Regeneration Rate", &mut m.es_regen_inc)
        || inc(line, "Mana Recovery Rate", &mut m.mana_recovery)
        || add(
            line,
            "% faster start of Energy Shield Recharge",
            &mut m.es_delay,
        )
        || add(
            line,
            " seconds to base Energy Shield Recharge Delay",
            &mut m.es_delay_flat,
        )
        || add(line, " to Intelligence", &mut m.int)
        || add(line, " to Strength", &mut m.str_)
        || add(line, " to maximum Life", &mut m.life)
        || add(line, " to maximum Mana", &mut m.mana)
        || add(line, " to maximum Energy Shield", &mut m.es)
        || add(line, " to Spirit", &mut m.spirit)
        || add(line, " to Level of all Minion Skills", &mut m.minion_levels)
}
fn gem_id(id: &str) -> String {
    id.replace("/Items/Gem/", "/Items/Gems/")
}
fn lvgem(g: &Value) -> Result<u64, &'static str> {
    g["lv"].as_u64().ok_or("Missing effective base gem level")
}
fn clarity(b: &Value, tables: &Value) -> f64 {
    b["gems"]
        .as_array()
        .into_iter()
        .flatten()
        .filter(|g| tag(g, "Persistent") && tag(g, "Buff") && !tag(g, "Minion"))
        .flat_map(|g| g["links"].as_array().into_iter().flatten())
        .filter_map(|l| tables["supports"][&gem_id(text(l, "id"))]["mana_regen_increased"].as_f64())
        .fold(0., f64::max)
}
fn flask_recovery(m: &Mods, item: &Value, high: bool) -> Option<f64> {
    if item["id"] != "unique:392" {
        return None;
    }
    let lines = item["lines"].as_array()?;
    if !lines.iter().any(|l| {
        l.as_str()
            .is_some_and(|l| l.contains("applies its Effect constantly"))
    }) {
        return None;
    }
    let reduced = lines.iter().filter_map(Value::as_str).find_map(|s| {
        let p = s.strip_suffix("% reduced Amount Recovered")?;
        if let Ok(v) = p.parse::<f64>() {
            Some(v)
        } else {
            let (a, b) = p
                .strip_prefix('(')?
                .strip_suffix(')')?
                .split_once(['-', '–'])?;
            (if high { a } else { b }).parse::<f64>().ok()
        }
    })?;
    let duration = item["properties"]["duration"].as_f64()? / 10.;
    if duration <= 0. {
        return None;
    }
    let amount = floor(item["properties"]["mana_per_use"].as_f64()? * factor(-reduced));
    Some(round(
        amount / duration
            * factor(m.flask_amount)
            * factor(m.flask_rate)
            * factor(m.flask_mana_rate)
            * factor(m.flask_effect)
            * factor(m.mana_recovery),
        1,
    ))
}
pub(crate) fn campaign_resource_sources(campaign: super::campaign::Totals) -> Vec<String> {
    [
        (campaign.maximum_life_flat, " to maximum Life"),
        (campaign.maximum_life_increased, "% increased maximum Life"),
        (campaign.maximum_mana_increased, "% increased maximum Mana"),
        (
            campaign.mana_regeneration_increased,
            "% increased Mana regeneration rate",
        ),
    ]
    .into_iter()
    .filter(|(value, _)| *value != 0)
    .map(|(value, stat)| format!("Recorded campaign reward: {value:+}{stat}"))
    .collect()
}

fn rates(
    b: &Value,
    tables: &Value,
    o: RecoveryOptions,
    campaign: super::campaign::Totals,
    high: bool,
) -> Result<Rates, &'static str> {
    let base = b["level"]
        .as_u64()
        .and_then(|n| u8::try_from(n).ok())
        .and_then(crate::character_level::base_pools)
        .ok_or("Enter a character level from 1 to 100")?;
    let items = b["items"].as_array().ok_or("Missing equipment")?;
    let tree = b["tree"].as_array().ok_or("Missing passive tree")?;
    let mut m = Mods {
        str_: 7.,
        int: 15.,
        mana: base.mana as f64,
        life: base.life as f64 + campaign.maximum_life_flat as f64,
        life_inc: campaign.maximum_life_increased as f64,
        mana_inc: campaign.maximum_mana_increased as f64,
        mana_regen_inc: campaign.mana_regeneration_increased as f64,
        ..Mods::default()
    };
    m.str_ += campaign.attributes[0] as f64;
    m.int += campaign.attributes[2] as f64;
    m.spirit += campaign.spirit as f64;
    let mut sources = campaign_resource_sources(campaign);
    if campaign.spirit != 0 || campaign.attributes != [0; 3] {
        sources.push(format!(
            "Recorded campaign claims: {:+} Spirit, {:+} Str, {:+} Int",
            campaign.spirit, campaign.attributes[0], campaign.attributes[2]
        ));
    }
    let mut seen = BTreeSet::new();
    let attr_source = "passive-tree/Demon-Magus-Endgame-Plant-Magus.json";
    let confirmed_attribute_source = b["passive_route_edited"] != true
        && b["source_sha256"][attr_source].is_string()
        && b["source_sha256"][attr_source] == tables["source_sha256"][attr_source];
    for n in tree {
        let id = text(n, "id");
        if !seen.insert(id) {
            return Err("Duplicate passive in resource input");
        }
        if n["kind"] == "attribute" {
            let a = n["attribute"]
                .as_str()
                .or_else(|| {
                    confirmed_attribute_source
                        .then(|| tables["attributes"][id].as_str())
                        .flatten()
                })
                .ok_or("Unassigned attribute choice in recovery input")?;
            let value = n["stats"]
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(Value::as_str)
                .find_map(|l| flat(l, " to any Attribute"))
                .ok_or("Missing generic attribute stat")?;
            match a {
                "Strength" => m.str_ += value,
                "Intelligence" => m.int += value,
                "Dexterity" => {}
                _ => return Err("Unknown attribute choice"),
            };
        }
        match id {
            "36564" => m.beidat[0] = true,
            "24039" => m.beidat[1] = true,
            "46644" => m.beidat[2] = true,
            _ => {}
        }
        for l in n["stats"]
            .as_array()
            .ok_or("Missing passive stats")?
            .iter()
            .filter_map(Value::as_str)
            .flat_map(str::lines)
        {
            if passive(&mut m, l) {
                sources.push(format!("{}: {l}", text(n, "name")));
            }
        }
    }
    let mut worn_slots = BTreeSet::new();
    for item in items {
        let slot = text(item, "slot");
        if slot.is_empty() || !worn_slots.insert(slot) {
            return Err("Missing or repeated equipment slot in resource input");
        }
        let p = &item["properties"];
        let mut local = Local {
            es: prop(p, "energy_shield", high) + prop(p, "Energy Shield", high),
            spirit: prop(p, "spirit", high),
            ..Local::default()
        };
        let id = text(item, "id");
        let name = text(item, "name");
        for s in tables["base_implicit_stats"][id]
            .as_array()
            .into_iter()
            .flatten()
        {
            if let Some(code) = s[2].as_str()
                && let Some(n) = s[usize::from(high)].as_f64()
                && stat(&mut m, &mut local, code, n)
            {
                sources.push(format!("{name}: base implicit {code} {n}"));
            }
        }
        for s in item["stats"]
            .as_array()
            .ok_or("Missing item resource rolls")?
        {
            let k = s[0].as_str().ok_or("Invalid item stat ID")?;
            let v = s[1].as_f64().ok_or("Invalid item stat roll")?;
            if stat(&mut m, &mut local, k, v) {
                sources.push(format!("{name}: {}", s[2].as_str().unwrap_or(k)));
            }
        }
        m.es += floor(local.es * factor(local.es_inc));
        m.spirit += floor(local.spirit * factor(local.spirit_inc));
        // Ullr's exact captured header already includes local ES from affixes and sockets.
        // Only read its reservation modifier here: its Life/Mana are structured rolls above.
        if id == "unique:110" {
            for l in item["lines"]
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(Value::as_str)
            {
                if inc(
                    l,
                    "Reservation Efficiency of Skills which create Undead Minions",
                    &mut m.undead_eff,
                ) {
                    sources.push(format!("{name}: {l}"));
                }
            }
        }
        let instill = &b["instill"];
        if item["slot"] == "amulet"
            && let Some(n) = instill["name"].as_str()
            && !seen.contains(text(instill, "id"))
            && item["lines"].as_array().is_some_and(|lines| {
                lines.iter().any(|l| {
                    l.as_str()
                        .is_some_and(|l| l.strip_prefix("Allocates ") == Some(n))
                })
            })
        {
            for l in instill["stats"]
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(Value::as_str)
            {
                if passive(&mut m, l) {
                    sources.push(format!("{name} · {n}: {l}"));
                }
            }
        }
    }
    let int = floor(m.int * factor(m.int_inc));
    let life = floor((m.life + floor(m.str_ * factor(m.str_inc)) * 2.) * factor(m.life_inc));
    let mana = floor(
        (m.mana
            + if m.no_int { 0. } else { int * 2. }
            + if m.beidat[0] { floor(life / 6.) } else { 0. })
            * factor(m.mana_inc),
    );
    let es = floor((m.es + if m.beidat[1] { floor(life / 8.) } else { 0. }) * factor(m.es_inc));
    let spirit = if m.no_spirit {
        0.
    } else {
        floor((m.spirit + if m.beidat[2] { floor(life / 25.) } else { 0. }) * factor(m.spirit_inc))
    };
    let presence = m.regen_from_minions.map_or(0., |(each, cap)| {
        o.nearby_minions
            .map_or(if high { cap } else { 0. }, |n| (n as f64 * each).min(cap))
    });
    if presence > 0. {
        sources.push(format!(
            "Licking Wounds: +{presence}% conditional Mana regeneration"
        ));
    }
    let clarity = if o.clarity_active {
        clarity(b, tables)
    } else {
        0.
    };
    if clarity > 0. {
        sources.push(format!(
            "Selected Clarity active: +{clarity}% Mana regeneration"
        ));
    }
    let mana_base = (mana * ((if m.no_mana_base { 0. } else { 4. }) + m.mana_regen_pct) / 100.
        + m.mana_regen_flat
        + life * m.mana_from_life / 100.)
        .max(0.);
    let mana_regen = if m.no_mana_regen {
        0.
    } else {
        round(
            mana_base * factor(m.mana_regen_inc + presence + clarity) * factor(m.mana_recovery),
            1,
        )
    };
    let es_recharge = if m.no_es_recharge {
        0.
    } else {
        round(
            es * 0.125 * factor(m.es_recharge) * factor(m.es_recovery),
            1,
        )
    };
    let es_delay = (!m.no_es_recharge && es > 0. && factor(m.es_delay) > 0.)
        .then(|| round((4. + m.es_delay_flat).max(0.) / factor(m.es_delay), 2));
    let es_regen = if m.no_es_regen {
        0.
    } else {
        round(
            (es * m.es_regen_pct / 100. + m.es_regen_flat)
                * factor(m.es_regen_inc)
                * factor(m.es_recovery),
            1,
        )
    };
    let flask = items
        .iter()
        .find(|i| i["slot"] == "mana")
        .and_then(|i| flask_recovery(&m, i, high));
    Ok(Rates {
        int,
        life,
        mana,
        es,
        spirit,
        mana_regen,
        es_recharge,
        es_delay,
        es_regen,
        flask,
        minion_levels: m.minion_levels,
        minion_eff: m.minion_eff,
        undead_eff: m.undead_eff,
        all_eff: m.all_eff,
        sources,
    })
}
use std::collections::BTreeSet;

pub fn evaluate(b: &Value, o: RecoveryOptions) -> Result<ResourceReport, &'static str> {
    evaluate_with_campaign(b, o, super::campaign::Totals::default())
}
pub fn evaluate_with_campaign(
    b: &Value,
    o: RecoveryOptions,
    campaign: super::campaign::Totals,
) -> Result<ResourceReport, &'static str> {
    if b["schema"] != 1
        || b["catalog"] != "1.0.0.4"
        || b["character_class"] != "Witch"
        || b["ascendancy"] != "Infernalist"
    {
        return Err("Resources require the checked Witch/Infernalist input schema");
    }
    let tables: Value =
        serde_json::from_str(include_str!("../../../assets/preview/recovery-inputs.json"))
            .expect("bundled resource tables");
    if b["tree_revision"] != tables["tree_revision"] {
        return Err("Resource table tree revision mismatch");
    }
    let lo = rates(b, &tables, o, campaign, false)?;
    let hi = rates(b, &tables, o, campaign, true)?;
    let mut reservations = Vec::new();
    let mut base_total = 0.;
    let mut spent = 0.;
    let items = b["items"].as_array().ok_or("Missing equipment")?;
    for (index, g) in b["gems"]
        .as_array()
        .ok_or("Missing skills")?
        .iter()
        .enumerate()
    {
        if !tag(g, "HasReservation") {
            continue;
        }
        if tag(g, "Minion") && crate::new_gem_without_roster_count(b, index, g) {
            return Err("Spirit reservation is unknown until the new minion count is selected.");
        }
        let key = gem_id(text(g, "id"));
        let row = &tables["skills"][&key];
        let hound = crate::minions::is_infernal_hound(g);
        if row["model"].is_null() && !hound {
            return Err("Unmodeled reservation skill");
        }
        let name = text(g, "name");
        let (mut level, mut base) = if hound {
            crate::minions::infernal_hound_base(b, g)?
        } else {
            (lvgem(g)?, 0.)
        };
        let lv = level;
        if !hound {
            base = match row["model"].as_str() {
                Some("item_granted") => {
                    if !items.iter().any(|i| {
                        i["granted"]
                            .as_array()
                            .is_some_and(|a| a.iter().any(|x| x == name))
                    }) {
                        return Err("Item-granted reservation skill has no equipped source");
                    }
                    0.
                }
                Some("base") | Some("effective") => {
                    if row["model"] == "effective" {
                        let mastery = usize::from(g["links"].as_array().is_some_and(|a| {
                            a.iter()
                                .any(|l| text(l, "id").ends_with("/SupportGemMinionMastery"))
                        }));
                        level = (lv as i64 + lo.minion_levels as i64 + mastery as i64)
                            .try_into()
                            .map_err(|_| "Invalid effective minion level")?;
                    }
                    row["by_level"][&level.to_string()]
                        .as_f64()
                        .ok_or("No pinned reservation at this gem level")?
                }
                _ => return Err("Unmodeled reservation skill"),
            };
        }
        for l in g["links"].as_array().into_iter().flatten() {
            let id = gem_id(text(l, "id"));
            if id.contains("/SupportGem") {
                let v = &tables["supports"][&id];
                base += v
                    .as_f64()
                    .or_else(|| v["spirit"].as_f64())
                    .or_else(|| {
                        hound
                            .then(|| crate::minions::infernal_hound_support_reservation(&id))
                            .flatten()
                    })
                    .ok_or("Unknown Spirit reservation on a linked support")?;
            }
        }
        let count = g["count"]
            .as_u64()
            .or_else(|| row["count"].as_u64())
            .unwrap_or(1);
        let eff = lo.all_eff
            + if tag(g, "Minion") { lo.minion_eff } else { 0. }
            + if tag(g, "CreatesUndeadMinion") {
                lo.undead_eff
            } else {
                0.
            };
        let reserved_each = round(base * 100. / (100. + eff.max(-99.)), 0).max(0.);
        base_total += base * count as f64;
        spent += reserved_each * count as f64;
        reservations.push(Reservation {
            name: name.into(),
            level,
            count,
            base_each: base,
            reserved_each,
        });
    }
    if lo.mana != hi.mana
        || lo.spirit != hi.spirit
        || lo.all_eff != hi.all_eff
        || lo.minion_eff != hi.minion_eff
        || lo.undead_eff != hi.undead_eff
    {
        return Err(
            "Variable Mana/Spirit pools or reservation efficiency are outside the checked layer",
        );
    }
    let ordered = |a: f64, b: f64| [a.min(b), a.max(b)];
    Ok(ResourceReport {
        maximum_mana: lo.mana,
        maximum_es: ordered(lo.es, hi.es),
        maximum_life: lo.life,
        intelligence: lo.int,
        spirit_total: lo.spirit,
        spirit_reserved: spent,
        spirit_unreserved: lo.spirit - spent,
        known_base_reservation: base_total,
        mana_regen: ordered(lo.mana_regen, hi.mana_regen),
        mana_flask: lo.flask.zip(hi.flask).map(|(a, b)| ordered(a, b)),
        es_recharge: ordered(lo.es_recharge, hi.es_recharge),
        es_recharge_delay: lo.es_delay.zip(hi.es_delay).map(|(a, b)| ordered(a, b)),
        es_regen: ordered(lo.es_regen, hi.es_regen),
        reservations,
        sources: lo.sources,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn newly_replaced_minion_with_no_count_never_infers_reservation_or_roster() {
        let mut b = crate::planned();
        b["gem_editor_base"] = b["gems"].clone();
        b["gems"][6] = b["gems"][7].clone();
        assert_eq!(
            evaluate(&b, RecoveryOptions::default()).unwrap_err(),
            "Spirit reservation is unknown until the new minion count is selected."
        );
        assert_eq!(
            crate::minions::evaluate(&b, Default::default()).unwrap_err(),
            "The new minion gem has no selected roster count."
        );
    }

    #[test]
    fn exact_90_browser_oracle() {
        let r = evaluate(&crate::planned(), RecoveryOptions::default()).unwrap();
        assert_eq!(
            (r.maximum_life, r.intelligence, r.maximum_mana),
            (1910., 195., 1677.)
        );
        assert_eq!(r.maximum_es, [2152., 2176.]);
        assert_eq!(r.es_recharge, [322.8, 340.]);
        assert_eq!(r.es_recharge_delay, Some([3.23, 3.23]));
        assert_eq!(r.mana_regen, [197.2, 224.]);
        assert_eq!(r.es_regen, [0., 0.]);
        assert_eq!(r.mana_flask, Some([33.7, 53.9]));
        assert_eq!(
            (
                r.spirit_total,
                r.known_base_reservation,
                r.spirit_reserved,
                r.spirit_unreserved
            ),
            (249., 182., 147., 102.)
        );
        assert_eq!(
            r.reservations
                .iter()
                .map(|g| g.reserved_each)
                .collect::<Vec<_>>(),
            vec![89., 0., 26., 32.]
        );
    }
    #[test]
    fn explicit_claimed_spirit_applies_once_and_does_not_change_reservation() {
        let m = crate::planned();
        let seed = evaluate(&m, RecoveryOptions::default()).unwrap();
        let with = evaluate_with_campaign(
            &m,
            RecoveryOptions::default(),
            crate::campaign::Totals {
                spirit: 30,
                ..Default::default()
            },
        )
        .unwrap();
        assert_eq!(with.spirit_total - seed.spirit_total, 30.);
        assert_eq!(with.spirit_reserved, seed.spirit_reserved);
    }
    #[test]
    fn claimed_campaign_pools_and_regeneration_apply_in_the_right_order() {
        let mut b = crate::planned();
        b["level"] = serde_json::json!(60);
        for key in ["tree", "items", "gems"] {
            b[key] = serde_json::json!([]);
        }
        let base = evaluate(&b, RecoveryOptions::default()).unwrap();
        assert_eq!(
            (base.maximum_life, base.maximum_mana, base.mana_regen),
            (750., 300., [12., 12.])
        );
        assert!(
            base.sources
                .iter()
                .all(|s| !s.starts_with("Recorded campaign reward:"))
        );
        let partial = evaluate_with_campaign(
            &b,
            RecoveryOptions::default(),
            crate::campaign::Totals {
                maximum_life_flat: 20,
                ..Default::default()
            },
        )
        .unwrap();
        assert_eq!(
            (
                partial.maximum_life,
                partial.maximum_mana,
                partial.mana_regen
            ),
            (770., 300., [12., 12.])
        );
        let all = evaluate_with_campaign(
            &b,
            RecoveryOptions::default(),
            crate::campaign::Totals {
                maximum_life_flat: 20,
                maximum_life_increased: 5,
                maximum_mana_increased: 5,
                mana_regeneration_increased: 25,
                ..Default::default()
            },
        )
        .unwrap();
        assert_eq!(
            (all.maximum_life, all.maximum_mana, all.mana_regen),
            (808., 315., [15.8, 15.8])
        );
        for expected in [
            "+20 to maximum Life",
            "+5% increased maximum Life",
            "+5% increased maximum Mana",
            "+25% increased Mana regeneration rate",
        ] {
            assert_eq!(
                all.sources.iter().filter(|s| s.ends_with(expected)).count(),
                1
            );
        }
    }

    #[test]
    fn changes_follow_real_inputs() {
        let mut b = crate::planned();
        let o = RecoveryOptions {
            nearby_minions: Some(3),
            clarity_active: true,
        };
        assert_eq!(evaluate(&b, o).unwrap().mana_regen, [207.3, 207.3]);
        b["level"] = serde_json::json!(60);
        assert_eq!(evaluate(&b, o).unwrap().maximum_mana, 1493.);
        let boots = b["items"]
            .as_array_mut()
            .unwrap()
            .iter_mut()
            .find(|i| i["id"] == "unique:110")
            .unwrap();
        boots["lines"] = serde_json::json!([]);
        let r = evaluate(&b, o).unwrap();
        assert_eq!(r.spirit_reserved, 162.);
        assert_eq!(r.reservations[0].reserved_each, 89.);
        let h = b["gems"]
            .as_array_mut()
            .unwrap()
            .iter_mut()
            .find(|g| g["name"] == "Heart of Ice")
            .unwrap();
        h["links"] = serde_json::json!([{"id":"Metadata/Items/Gems/SupportGemClarity"}]);
        let active = evaluate(&b, o).unwrap();
        let off = evaluate(
            &b,
            RecoveryOptions {
                clarity_active: false,
                ..o
            },
        )
        .unwrap();
        assert_eq!(active.spirit_reserved, 172.);
        assert!(active.mana_regen[0] > off.mana_regen[0]);
        assert_eq!(active.spirit_reserved, off.spirit_reserved);
        b["gems"]
            .as_array_mut()
            .unwrap()
            .push(serde_json::json!({"id":"unknown","name":"unknown","tags":["HasReservation"]}));
        assert_eq!(evaluate(&b, o).unwrap_err(), "Unmodeled reservation skill");
    }
}
