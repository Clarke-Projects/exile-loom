//! Shared Mana regeneration rules for numeric contributions from either save
//! format. Callers must supply the selected maximum Mana and verified inputs.
#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct ManaRecovery {
    pub increased: f64,
    pub recovery_rate: f64,
    per_second_pct: f64,
    per_second_flat: f64,
    per_second_max_life_pct: f64,
    no_inherent: bool,
    cannot_regenerate: bool,
}

impl ManaRecovery {
    pub(crate) fn typed(&mut self, key: &str, value: f64) -> bool {
        if !(-1_000_000.0..=1_000_000.0).contains(&value) {
            return false;
        }
        let target = match key {
            "mana_regeneration_rate_+%"
            | "life_and_mana_regeneration_rate_+%"
            | "player_and_minion_mana_regeneration_rate_+%" => &mut self.increased,
            "mana_recovery_rate_+%" => &mut self.recovery_rate,
            "base_mana_regeneration_rate_per_minute" => {
                self.per_second_flat += value / 60.0;
                return true;
            }
            "base_mana_regeneration_rate_per_minute_%" => {
                self.per_second_pct += value / 60.0;
                return true;
            }
            _ => return false,
        };
        *target += value;
        true
    }

    pub(crate) fn passive(&mut self, line: &str) -> bool {
        let lower = line.trim().to_ascii_lowercase();
        match lower.as_str() {
            "no inherent mana regeneration" => {
                self.no_inherent = true;
                return true;
            }
            "you cannot regenerate mana" | "cannot regenerate mana" => {
                self.cannot_regenerate = true;
                return true;
            }
            _ => {}
        }
        if let Some(value) = lower
            .strip_prefix("regenerate mana equal to ")
            .and_then(|line| line.strip_suffix("% of maximum life per second"))
            .and_then(|number| number.parse::<u16>().ok())
            .filter(|value| *value <= 1000)
        {
            self.per_second_max_life_pct += f64::from(value);
            return true;
        }
        let Some((number, effect)) = lower.split_once("% ") else {
            return false;
        };
        let Ok(value) = number.parse::<f64>() else {
            return false;
        };
        let Some((target, value)) = effect
            .strip_prefix("increased ")
            .map(|s| (s, value))
            .or_else(|| effect.strip_prefix("reduced ").map(|s| (s, -value)))
        else {
            return false;
        };
        let key = match target {
            "mana regeneration rate" | "life and mana regeneration rate" => {
                "mana_regeneration_rate_+%"
            }
            "mana recovery rate" => "mana_recovery_rate_+%",
            _ => return false,
        };
        self.typed(key, value)
    }

    /// Life-derived regeneration is a flat BASE term. PoB2 v0.26.0
    /// CalcDefence L1616–1633 sums Regen and RecoveryRate INC together.
    /// No-inherent suppresses only the default maximum-Mana base.
    pub(crate) fn per_second(
        self,
        maximum_mana: Option<f64>,
        maximum_life: Option<f64>,
        conditional: f64,
    ) -> Option<f64> {
        if self.cannot_regenerate {
            return Some(0.0);
        }
        let scaled_pool = |pool: Option<f64>, percent: f64| {
            if percent == 0.0 {
                Some(0.0)
            } else {
                pool.filter(|value| value.is_finite() && *value >= 0.0)
                    .map(|value| value * percent / 100.0)
            }
        };
        let inherent = if self.no_inherent { 0.0 } else { 4.0 };
        let mana = scaled_pool(maximum_mana, inherent + self.per_second_pct)?;
        let life = scaled_pool(maximum_life, self.per_second_max_life_pct)?;
        let base = (mana + self.per_second_flat + life).max(0.0);
        let factor = (1.0 + (self.increased + conditional + self.recovery_rate) / 100.0).max(0.0);
        Some(((base * factor + 1e-8) * 10.0).round() / 10.0)
    }

    pub(crate) fn life_description(self, maximum_life: Option<f64>) -> Option<String> {
        if self.per_second_max_life_pct == 0.0 || self.cannot_regenerate {
            return None;
        }
        let percent = self.per_second_max_life_pct;
        Some(match maximum_life {
            Some(life) => format!(
                "Mana regeneration from maximum Life: {:.1}/s base ({percent}% of {life} Life).",
                life * percent / 100.0
            ),
            None => {
                "Mana regeneration from maximum Life unavailable: maximum Life is unknown.".into()
            }
        })
    }

    pub(crate) fn inherent_description(self) -> &'static str {
        if self.cannot_regenerate {
            "Mana regeneration is prevented by a verified modifier."
        } else if self.no_inherent {
            "Inherent Mana regeneration is disabled by a verified modifier."
        } else {
            "Inherent Mana regeneration: 4% of maximum Mana per second."
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn exact_life_regen_is_base_not_inherent_and_adds_recovery_increases() {
        let mut regen = ManaRecovery::default();
        assert!(regen.passive("Regenerate Mana equal to 6% of maximum Life per second"));
        assert!(
            !regen.passive(
                "Regenerate Mana equal to 6% of maximum Life per second while Hit Recently"
            )
        );
        assert_eq!(regen.per_second(Some(250.), Some(1770.), 0.), Some(116.2));
        assert!(regen.passive("No inherent Mana Regeneration"));
        assert_eq!(regen.per_second(None, Some(1770.), 0.), Some(106.2));
        assert_eq!(regen.per_second(Some(250.), None, 0.), None);
        assert!(regen.typed("mana_regeneration_rate_+%", 50.));
        assert!(regen.typed("mana_recovery_rate_+%", 25.));
        assert_eq!(regen.per_second(Some(250.), Some(1770.), 0.), Some(185.9));
        assert_eq!(regen.per_second(Some(250.), Some(1770.), 10.), Some(196.5));
        assert!(regen.passive("You cannot Regenerate Mana"));
        assert_eq!(regen.per_second(None, None, 0.), Some(0.));
    }
}
