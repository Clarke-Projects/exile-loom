//! Verified unconditional additive hit modifiers. This deliberately does not
//! promote conditional passives, unique template ranges, or ordinary attack
//! local weapon stats to global effects.
#[derive(Clone, Debug, Default)]
pub struct HitModifiers {
    global: f64,
    spell: f64,
    damage_over_time: f64,
    attack: f64,
    typed: [f64; 5],
    elemental: f64,
    cast_speed: f64,
    effect_duration: f64,
    attack_speed: f64,
    plant: f64,
    area: f64,
    area_attack: f64,
    melee_attack: f64,
    generic_area_attack: f64,
    melee_area_sources: Vec<String>,
    critical_chance: f64,
    critical_bonus: f64,
    mana_efficiency: f64,
    extra_physical: f64,
    wildsurge: bool,
    sources: Vec<String>,
    dot_sources: Vec<String>,
    minion_lines: Vec<(String, String)>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize)]
#[serde(rename_all = "snake_case")]
pub enum DamageType {
    Physical,
    Fire,
    Cold,
    Lightning,
    Chaos,
}

impl DamageType {
    pub const ALL: [Self; 5] = [
        Self::Physical,
        Self::Fire,
        Self::Cold,
        Self::Lightning,
        Self::Chaos,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Self::Physical => "Physical",
            Self::Fire => "Fire",
            Self::Cold => "Cold",
            Self::Lightning => "Lightning",
            Self::Chaos => "Chaos",
        }
    }
}

impl HitModifiers {
    pub fn from_passives(rows: &[(String, Vec<String>)]) -> Self {
        Self::from_allocated(
            rows.iter()
                .map(|(name, lines)| ("", name.as_str(), lines.as_slice())),
        )
    }

    pub fn from_allocated<'a>(
        rows: impl IntoIterator<Item = (&'a str, &'a str, &'a [String])>,
    ) -> Self {
        let mut out = Self::default();
        for (id, name, lines) in rows {
            for line in lines {
                if line.starts_with("Minions ") || line.ends_with(" to Level of all Minion Skills")
                {
                    out.minion_lines.push((name.into(), line.clone()));
                }
                if id == "49363"
                    && line.split_whitespace().collect::<Vec<_>>().join(" ")
                        == "Storm and Plant Spells: • deal 50% more damage • cost 50% less • have 75% less duration"
                {
                    out.wildsurge = true;
                    out.sources
                        .push(format!("{name}: {}", line.replace('\n', " ")));
                    continue;
                }
                if let Some(n) = line
                    .strip_prefix("Gain ")
                    .and_then(|s| s.strip_suffix("% of Damage as Extra Physical Damage"))
                    .and_then(|s| s.parse::<f64>().ok())
                    .filter(|n| (0. ..=100.).contains(n))
                {
                    out.extra_physical += n;
                    out.sources.push(format!("{name}: {line}"));
                    continue;
                }
                let Some((number, effect)) = line.trim().split_once("% ") else {
                    continue;
                };
                let Ok(mut n) = number.parse::<f64>() else {
                    continue;
                };
                if !(-1000. ..=1000.).contains(&n) {
                    continue;
                }
                let effect = if let Some(effect) = effect.strip_prefix("increased ") {
                    effect
                } else if let Some(effect) = effect.strip_prefix("reduced ") {
                    n = -n;
                    effect
                } else {
                    continue;
                };
                let destination = match effect {
                    "Damage" => &mut out.global,
                    "Spell Damage" => &mut out.spell,
                    "Damage over Time" => &mut out.damage_over_time,
                    "Damage with Plant Skills" => &mut out.plant,
                    "Area Damage" => {
                        out.generic_area_attack += n;
                        out.melee_area_sources.push(format!("{name}: {line}"));
                        &mut out.area
                    }
                    "Spell Area Damage" => &mut out.area,
                    "Attack Area Damage" | "[Attack] Area Damage" => {
                        out.melee_area_sources.push(format!("{name}: {line}"));
                        out.area_attack += n;
                        continue;
                    }
                    "Melee Damage" | "[Melee] Damage" => {
                        out.melee_area_sources.push(format!("{name}: {line}"));
                        out.melee_attack += n;
                        continue;
                    }
                    "Critical Hit Chance" | "Critical Hit Chance for Spells" => {
                        &mut out.critical_chance
                    }
                    "Critical Damage Bonus" | "Critical Spell Damage Bonus" => {
                        &mut out.critical_bonus
                    }
                    "Mana Cost Efficiency" => &mut out.mana_efficiency,
                    "Cast Speed" => &mut out.cast_speed,
                    "Skill Effect Duration" => &mut out.effect_duration,
                    "Attack Speed" => &mut out.attack_speed,
                    "Attack and Cast Speed" => {
                        out.attack_speed += n;
                        &mut out.cast_speed
                    }
                    "Attack Damage" => &mut out.attack,
                    "Elemental Damage" => &mut out.elemental,
                    "Physical Damage" => &mut out.typed[DamageType::Physical as usize],
                    "Fire Damage" => &mut out.typed[DamageType::Fire as usize],
                    "Cold Damage" => &mut out.typed[DamageType::Cold as usize],
                    "Lightning Damage" => &mut out.typed[DamageType::Lightning as usize],
                    "Chaos Damage" => &mut out.typed[DamageType::Chaos as usize],
                    _ => continue,
                };
                *destination += n;
                let source = format!("{name}: {line}");
                if matches!(
                    effect,
                    "Damage"
                        | "Damage over Time"
                        | "Elemental Damage"
                        | "Physical Damage"
                        | "Fire Damage"
                        | "Cold Damage"
                        | "Lightning Damage"
                        | "Chaos Damage"
                ) {
                    out.dot_sources.push(source.clone());
                }
                out.sources.push(source);
            }
        }
        out
    }

    pub fn sources(&self) -> &[String] {
        &self.sources
    }

    pub(crate) fn minion_lines(&self) -> &[(String, String)] {
        &self.minion_lines
    }

    pub(crate) fn critical_chance(&self) -> f64 {
        self.critical_chance
    }

    pub(crate) fn critical_bonus(&self) -> f64 {
        self.critical_bonus
    }

    pub(crate) fn attack_speed(&self) -> f64 {
        self.attack_speed
    }

    pub(crate) fn effect_duration(&self) -> f64 {
        self.effect_duration
    }

    pub(crate) fn cast_speed(&self) -> f64 {
        self.cast_speed
    }

    pub fn spell_multiplier(&self, damage: DamageType) -> f64 {
        self.scoped_spell_multiplier(damage, false, false, 0.)
    }

    pub(crate) fn scoped_spell_multiplier(
        &self,
        damage: DamageType,
        plant: bool,
        area: bool,
        gear: f64,
    ) -> f64 {
        let inc =
            self.spell + if plant { self.plant } else { 0. } + if area { self.area } else { 0. };
        self.multiplier(inc + gear, damage)
    }

    pub(crate) fn wildsurge(&self, plant_or_storm: bool) -> bool {
        self.wildsurge && plant_or_storm
    }

    pub(crate) fn mana_efficiency(&self) -> f64 {
        self.mana_efficiency
    }

    pub(crate) fn extra_physical(&self) -> f64 {
        self.extra_physical
    }

    pub(crate) fn dot_sources(&self) -> &[String] {
        &self.dot_sources
    }

    pub(crate) fn dot_multiplier(&self, damage: DamageType, gear: f64, spell_scales: bool) -> f64 {
        self.multiplier(
            self.damage_over_time + gear + if spell_scales { self.spell } else { 0. },
            damage,
        )
    }

    pub fn attack_wide_multiplier(&self) -> f64 {
        (1. + (self.global + self.attack) / 100.).max(0.)
    }

    pub fn physical_attack_multiplier(&self) -> f64 {
        self.multiplier(self.attack, DamageType::Physical)
    }

    pub(crate) fn primary_melee_area_attack_effects(&self) -> (f64, &[String]) {
        (
            self.area_attack + self.generic_area_attack + self.melee_attack,
            &self.melee_area_sources,
        )
    }

    pub(crate) fn attack_wide_multiplier_with(&self, gear: f64) -> f64 {
        (1. + (self.global + self.attack + gear) / 100.).max(0.)
    }

    pub(crate) fn typed_attack_multiplier(&self, damage: DamageType, gear: f64) -> f64 {
        self.multiplier(self.attack + gear, damage)
    }

    fn multiplier(&self, action: f64, damage: DamageType) -> f64 {
        let elemental = match damage {
            DamageType::Fire | DamageType::Cold | DamageType::Lightning => self.elemental,
            _ => 0.,
        };
        (1. + (self.global + action + self.typed[damage as usize] + elemental) / 100.).max(0.)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn exact_unconditional_rows_apply_once_and_respect_action_and_element() {
        let rows = [(
            "Test route".into(),
            [
                "10% increased Damage",
                "15% increased Spell Damage",
                "30% increased Attack Damage",
                "20% increased Physical Damage",
                "9% increased Elemental Damage",
                "8% reduced Cold Damage",
                "50% increased Damage while on Low Life",
                "20% more Spell Damage",
                "NaN% increased Damage",
                "7% increased Minion Damage",
            ]
            .into_iter()
            .map(str::to_owned)
            .collect(),
        )];
        let evidence = HitModifiers::from_passives(&rows);
        assert_eq!(evidence.sources().len(), 6);
        assert!((evidence.spell_multiplier(DamageType::Physical) - 1.45).abs() < 1e-8);
        assert!((evidence.spell_multiplier(DamageType::Cold) - 1.26).abs() < 1e-8);
        assert!((evidence.physical_attack_multiplier() - 1.60).abs() < 1e-8);
    }
}
