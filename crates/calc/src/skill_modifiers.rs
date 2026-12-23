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
    gains: GainMatrix,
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

/// Additive gain-as-extra fractions, indexed by source and destination.
/// PoB2 v0.26.0 CalcOffence.lua 150–164 and 4194–4205: gains read
/// the retained and converted base damage, not previously gained damage.
/// Destination-specific increases and more multipliers apply afterwards.
#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct GainMatrix([[f64; 5]; 5]);
impl GainMatrix {
    pub(crate) fn add(&mut self, source: Option<DamageType>, destination: DamageType, pct: f64) {
        if !pct.is_finite() || !(0. ..=10000.).contains(&pct) {
            return;
        }
        for ty in DamageType::ALL {
            if source.is_none_or(|src| src == ty) {
                self.0[ty as usize][destination as usize] += pct / 100.;
            }
        }
    }
    pub(crate) fn nonzero(self) -> bool {
        self.0.iter().flatten().any(|&v| v > 0.)
    }
    pub(crate) fn gained(self, converted: [f64; 5]) -> [f64; 5] {
        std::array::from_fn(|to| {
            converted
                .iter()
                .enumerate()
                .map(|(from, base)| base * self.0[from][to])
                .sum()
        })
    }
    pub(crate) fn after_conversion(self, converted: [f64; 5]) -> [f64; 5] {
        let gained = self.gained(converted);
        std::array::from_fn(|i| converted[i] + gained[i])
    }
}

/// Recognize only the full unconditional gained-damage line, never any
/// suffix-bearing condition (e.g. against Pinned Enemies).
pub(crate) fn gain_line(line: &str) -> Option<(Option<DamageType>, DamageType, f64)> {
    let (number, text) = line.strip_prefix("Gain ")?.split_once("% of ")?;
    let pct = number
        .parse::<f64>()
        .ok()
        .filter(|n| (0. ..=100.).contains(n))?;
    let (source, dest) = text.split_once(" as ")?;
    let ty = |text: &str| {
        DamageType::ALL
            .into_iter()
            .find(|ty| text == format!("{} Damage", ty.label()))
    };
    let source = if source == "Damage" {
        None
    } else {
        Some(ty(source)?)
    };
    let destination = ty(dest
        .strip_prefix("Extra ")
        .or_else(|| dest.strip_prefix("extra "))?)?;
    Some((source, destination, pct))
}

#[cfg(test)]
mod gain_tests {
    use super::*;
    #[test]
    fn one_pass_gain_matrix_never_reconverts_or_chains_and_refuses_conditions() {
        let mut gains = GainMatrix::default();
        for line in [
            "Gain 8% of Physical Damage as extra Chaos Damage",
            "Gain 15% of Damage as Extra Physical Damage",
        ] {
            let (src, dst, pct) = gain_line(line).unwrap();
            gains.add(src, dst, pct);
        }
        let base = [20., 40., 0., 40., 0.];
        assert_eq!(gains.after_conversion(base), [35., 40., 0., 40., 1.6]);
        // Converted-away physical is gone; newly gained physical cannot
        // feed another gain on the same hit.
        assert_eq!(
            gains.after_conversion([0., 100., 0., 0., 0.]),
            [15., 100., 0., 0., 0.]
        );
        assert!(
            gain_line("Gain 15% of Damage as Extra Physical Damage against Pinned Enemies")
                .is_none()
        );
        assert!(gain_line("Minions Gain 8% of Physical Damage as extra Chaos Damage").is_none());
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
                if let Some((source, destination, pct)) = gain_line(line) {
                    out.gains.add(source, destination, pct);
                    out.sources.push(format!(
                        "{name}: {line} (converted base only; no gain chaining)"
                    ));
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
                    "Physical Damage" | "Global Physical Damage" => {
                        &mut out.typed[DamageType::Physical as usize]
                    }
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
                        | "Global Physical Damage"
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

    pub(crate) fn gains(&self) -> GainMatrix {
        self.gains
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
