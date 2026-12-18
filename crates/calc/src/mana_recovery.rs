//! Shared Mana regeneration rules for numeric contributions from either save
//! format. Callers must supply the selected maximum Mana and verified inputs.
#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct ManaRecovery {
    pub increased: f64,
    pub recovery_rate: f64,
    per_second_pct: f64,
    per_second_flat: f64,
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

    /// Percentage increases to regeneration and to recovery are separate
    /// factors. Additional Mana regenerated as a function of Life and
    /// conditional increases must be supplied explicitly by the caller.
    pub(crate) fn per_second(self, maximum_mana: f64, from_life: f64, conditional: f64) -> f64 {
        if self.cannot_regenerate {
            return 0.0;
        }
        let inherent = if self.no_inherent { 0.0 } else { 4.0 };
        let base = (maximum_mana * (inherent + self.per_second_pct) / 100.0
            + self.per_second_flat
            + from_life)
            .max(0.0);
        let factor = |percent: f64| (1.0_f64 + percent / 100.0).max(0.0);
        let per_second = base * factor(self.increased + conditional) * factor(self.recovery_rate);
        ((per_second + 1e-8) * 10.0).round() / 10.0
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
