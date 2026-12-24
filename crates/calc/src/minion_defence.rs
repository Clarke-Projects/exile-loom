//! Verified ordinary minion base defences and explicitly modeled modifiers.
use serde_json::Value;
use std::sync::LazyLock;

static DATA: LazyLock<Value> = LazyLock::new(|| {
    serde_json::from_str(include_str!(
        "../../../assets/preview/minion-defence-inputs.json"
    ))
    .expect("pinned minion defences")
});
pub const RESISTANCES: [&str; 4] = ["Fire", "Cold", "Lightning", "Chaos"];

#[derive(Clone, Debug, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Resistance {
    pub base: f64,
    pub uncapped: f64,
    pub cap: f64,
    pub effective: f64,
}

#[derive(Clone, Debug, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Defences {
    pub monster_level: Option<u64>,
    pub base_max_life: Option<f64>,
    pub max_life: Option<f64>,
    pub inc_max_life: f64,
    pub life_regen_per_second: Option<f64>,
    pub armour: Option<f64>,
    pub evasion: Option<f64>,
    pub energy_shield: Option<f64>,
    pub resistances: Option<[Resistance; 4]>,
    pub damage_taken_multiplier: f64,
    pub sources: Vec<String>,
}

#[derive(Clone, Debug)]
pub(super) struct Modifiers {
    inc_life: f64,
    regen_flat: f64,
    regen_percent: f64,
    res: [f64; 4],
    max_res: [f64; 4],
    taken: f64,
    sources: Vec<String>,
}
impl Default for Modifiers {
    fn default() -> Self {
        Self {
            inc_life: 0.,
            regen_flat: 0.,
            regen_percent: 0.,
            res: [0.; 4],
            max_res: [0.; 4],
            taken: 1.,
            sources: Vec::new(),
        }
    }
}

impl Modifiers {
    fn record(&mut self, src: &str, label: &str, active: bool) {
        self.sources.push(format!(
            "{src}: {label}{}",
            if active {
                ""
            } else {
                " (requires minion in your Presence; not active)"
            }
        ));
    }
    pub(super) fn item(&mut self, code: &str, v: f64, label: &str, src: &str, presence: bool) {
        let active = match code {
            "minion_maximum_life_+%" => {
                self.inc_life += v;
                true
            }
            "allies_in_presence_resist_all_elements_%" => {
                if presence {
                    for r in &mut self.res[..3] {
                        *r += v;
                    }
                }
                presence
            }
            "allies_in_presence_life_regeneration_rate_per_minute" => {
                if presence {
                    self.regen_flat += v / 60.;
                }
                presence
            }
            "allies_in_presence_life_regeneration_rate_per_minute_equal_to_their_maximum_life_%" => {
                if presence {
                    self.regen_percent += v / 60.;
                }
                presence
            }
            _ => return,
        };
        self.record(src, label, active);
    }
    pub(super) fn passive(&mut self, raw: &str, src: &str) {
        let Some(s) = raw.strip_prefix("Minions have ") else {
            return;
        };
        if let Some(v) = s
            .strip_suffix("% increased maximum Life")
            .and_then(|v| v.parse::<f64>().ok())
        {
            self.inc_life += v;
        } else if let Some(v) = s
            .strip_suffix("% to all Elemental Resistances")
            .and_then(|v| v.parse::<f64>().ok())
        {
            for r in &mut self.res[..3] {
                *r += v;
            }
        } else if let Some(v) = s
            .strip_suffix("% to all Maximum Elemental Resistances")
            .and_then(|v| v.parse::<f64>().ok())
        {
            for r in &mut self.max_res[..3] {
                *r += v;
            }
        } else {
            return;
        }
        self.record(src, raw, true);
    }
    pub(super) fn support(&mut self, name: &str) {
        match name {
            "Elemental Army" => {
                for r in &mut self.res[..3] {
                    *r += 30.;
                }
                self.record(name, "+30% to elemental resistances", true);
            }
            "Meat Shield II" => {
                self.taken *= 0.6;
                self.record(name, "40% less damage taken", true);
            }
            _ => {}
        }
    }
    pub(super) fn current_support(&mut self, id: &str, amount: f64, source: &str) -> bool {
        match id {
            "minion_elemental_resistance_%" => {
                for r in &mut self.res[..3] {
                    *r += amount;
                }
            }
            "feeding_frenzy_minion_damage_taken_+%_final"
            | "support_minion_defensive_stance_minion_damage_taken_+%_final"
                if amount >= -100. =>
            {
                self.taken *= 1. + amount / 100.
            }
            _ => return false,
        }
        self.record(source, &format!("{id}: {amount:+}"), true);
        true
    }

    /// An exact current actor grant and rank, never a historical fallback.
    /// Unknown regeneration and changed maximum-resistance ceilings remain
    /// unknown rather than being populated with old constants.
    pub(super) fn evaluate_current(&self, detail: &Value, rank: u64) -> Option<Defences> {
        let basic = &detail["sourceMinionBasic"];
        let actor = basic["actor"].as_str()?;
        let entry = &detail["sourceMinionActors"]["actors"][actor];
        if entry["grant"] != basic["grant"] || entry["source"]["actor"] != actor {
            return None;
        }
        let base = &entry["source"]["baseDefence"];
        let row = &base["rankBases"][rank.to_string()];
        let lvl = row["actorLevel"].as_u64()?;
        let n = |v: &Value| v.as_f64().filter(|v| v.is_finite() && *v >= 0.);
        let convert = n(&base["lifeToEs"]).filter(|v| *v <= 1.)?;
        let life = (n(&row["allyLife"])? * n(&base["lifeFactor"])?).floor();
        let life_after = life * (1. - convert);
        let max_life = (life_after * (1. + self.inc_life / 100.)).round().max(1.);
        let mut sources = self.sources.clone();
        sources.insert(
            0,
            format!("Current official source: {actor}, exact actor level {lvl}."),
        );
        if convert != 0. {
            sources.push(format!(
                "{:.0}% of base Life converted to Energy Shield before Life increases.",
                convert * 100.
            ));
        }
        sources.push("Intrinsic life regeneration is not verified for this current actor; known conditional sources remain listed.".into());
        let res = base["resistances"].as_array();
        let cap = n(&base["baseResistanceCap"]);
        let resistances = match (res, cap) {
            (Some(values), Some(cap))
                if values.len() == 4 && self.max_res.iter().all(|v| *v <= 0.) =>
            {
                let mut out = Vec::new();
                for (i, v) in values.iter().enumerate() {
                    let Some(base) = v.as_f64().filter(|n| n.is_finite()) else {
                        break;
                    };
                    let uncapped = base + self.res[i];
                    let cap = cap + self.max_res[i];
                    out.push(Resistance {
                        base,
                        uncapped,
                        cap,
                        effective: uncapped.min(cap),
                    });
                }
                out.try_into().ok()
            }
            _ => None,
        };
        if resistances.is_none() {
            sources.push("Current resistance curve or raised maximum cap not verified.".into());
        }
        Some(Defences {
            monster_level: Some(lvl),
            base_max_life: Some(life_after.round()),
            max_life: Some(max_life),
            inc_max_life: self.inc_life,
            life_regen_per_second: None,
            armour: Some((n(&row["armour"])? * n(&base["armourFactor"])?).round()),
            evasion: Some((n(&row["evasion"])? * n(&base["evasionFactor"])?).round()),
            energy_shield: Some((life * convert).round()),
            resistances,
            damage_taken_multiplier: self.taken,
            sources,
        })
    }

    pub(super) fn evaluate(&self, id: &str, effective_level: u64) -> Defences {
        let mut out = Defences {
            monster_level: None,
            base_max_life: None,
            max_life: None,
            inc_max_life: self.inc_life,
            life_regen_per_second: None,
            armour: None,
            evasion: None,
            energy_shield: None,
            resistances: None,
            damage_taken_multiplier: self.taken,
            sources: self.sources.clone(),
        };
        let Some(index) = effective_level
            .checked_sub(1)
            .and_then(|x| usize::try_from(x).ok())
            .filter(|&x| x < 40)
        else {
            return out;
        };
        let id = id.replace("/Items/Gems/", "/Items/Gem/");
        let row = &DATA["actors"][&id];
        let (Some(actor), Some(factor), Some(convert)) = (
            row["id"].as_str(),
            row["life_factor"].as_f64(),
            row["life_to_es"].as_f64(),
        ) else {
            out.sources.push("No verified base defence template for this minion; known modifiers are shown separately.".into());
            return out;
        };
        let scalar = |name| DATA[name][index].as_f64().expect("pinned defence table");
        let typed = |name| row[name].as_f64().expect("pinned minion base stat");
        let life = (scalar("ally_life") * factor).floor();
        // PoB CalcDefence: conversion uses the base first; Life increases do
        // not increase ES. The game level is independent of skill effective level.
        let life_after_conversion = life * (1. - convert);
        let max_life = (life_after_conversion * (1. + self.inc_life / 100.))
            .round()
            .max(1.);
        out.monster_level = DATA["actor_levels"][index].as_u64();
        out.base_max_life = Some(life_after_conversion.round());
        out.max_life = Some(max_life);
        out.life_regen_per_second =
            Some(typed("base_life_regen") + self.regen_flat + max_life * self.regen_percent / 100.);
        out.armour = Some((scalar("armour") * typed("armour_factor")).round());
        out.evasion = Some((scalar("evasion") * typed("evasion_factor")).round());
        out.energy_shield = Some((life * convert).round());
        let base_cap = DATA["base_resistance_cap"]
            .as_f64()
            .expect("pinned base cap");
        let max_cap = DATA["maximum_resistance_cap"]
            .as_f64()
            .expect("pinned max cap");
        out.resistances = Some(std::array::from_fn(|i| {
            let base = row["base_resistances"][i]
                .as_f64()
                .expect("pinned minion resistance");
            let uncapped = base + self.res[i];
            let cap = (base_cap + self.max_res[i]).min(max_cap);
            Resistance {
                base,
                uncapped,
                cap,
                effective: uncapped.min(cap),
            }
        }));
        out.sources.insert(
            0,
            format!(
                "PoB2 v0.26.0: {actor} and allied-monster tables at actor level {}",
                out.monster_level.expect("pinned monster level")
            ),
        );
        if convert != 0. {
            out.sources.push(format!(
                "{:.0}% of base Life converted to Energy Shield before Life increases.",
                convert * 100.
            ));
        }
        out
    }
}
