//! Exact editable support/level coordinates for the reviewed Entangle plan.
use super::{BUNDLED, Result, pinned_payload};
use serde_json::{Value, json};
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum EntangleSupport {
    ConsideredCasting,
    EfficiencyTwo,
}
impl EntangleSupport {
    pub const ALL: [Self; 2] = [Self::ConsideredCasting, Self::EfficiencyTwo];
    pub fn name(self) -> &'static str {
        match self {
            Self::ConsideredCasting => "Considered Casting",
            Self::EfficiencyTwo => "Efficiency II",
        }
    }
}
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Settings {
    pub level: u8,
    pub support: EntangleSupport,
}
fn primary(v: &Value) -> Result<&Value> {
    let rows = v["gems"].as_array().ok_or("Missing skill groups.")?;
    let Some(g) = rows.first() else {
        return Err("Missing Entangle skill group.".into());
    };
    if g["id"] != "Metadata/Items/Gem/SkillGemEntangle" {
        return Err("Entangle group changed.".into());
    }
    Ok(g)
}
fn support(v: &Value, k: EntangleSupport) -> Result<Value> {
    let reference = match k {
        EntangleSupport::ConsideredCasting => &primary(v)?["links"],
        EntangleSupport::EfficiencyTwo => &v["gems"]
            .as_array()
            .ok_or("Missing skill groups.")?
            .iter()
            .find(|x| x["id"] == "Metadata/Items/Gem/SkillGemThrashingVines")
            .ok_or("Missing reference link.")?["links"],
    };
    reference
        .as_array()
        .and_then(|a| a.iter().find(|r| r["name"] == k.name()))
        .cloned()
        .ok_or("Missing pinned support record.".into())
}
pub fn options(v: &Value) -> Result<Settings> {
    let main = primary(v)?;
    let base = main["lv"]
        .as_u64()
        .and_then(|n| u8::try_from(n).ok())
        .filter(|n| (1..=20).contains(n))
        .ok_or("Entangle base level must be between 1 and 20.")?;
    let level = main["links"]
        .as_array()
        .filter(|l| l.len() == 5)
        .ok_or("Missing pinned support slots.")?;
    let name = level[4]["name"]
        .as_str()
        .ok_or("Unknown fifth Entangle support.")?;
    let mode = EntangleSupport::ALL
        .into_iter()
        .find(|s| s.name() == name)
        .ok_or("Unsupported fifth Entangle support.")?;
    Ok(Settings {
        level: base,
        support: mode,
    })
}
pub(super) fn set(v: &mut Value, settings: Settings) -> Result<()> {
    if !(1..=20).contains(&settings.level) {
        return Err("Entangle base level must be between 1 and 20.".into());
    }
    primary(v)?;
    let seed = pinned_payload(BUNDLED)?;
    v["gems"][0]["lv"] = json!(settings.level);
    v["gems"][0]["links"][4] = support(&seed, settings.support)?;
    Ok(())
}
pub(super) fn rebuild_into(source: &Value, baseline: &mut Value) -> Result<()> {
    let s = options(source)?;
    set(baseline, s)
}
