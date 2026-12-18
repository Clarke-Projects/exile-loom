//! Shared Spirit pool and per-entity reservation math. Activation and exact
//! action/count evidence belong to the save adapters, not these rules.

pub const BEIDATS_WILL_PASSIVE: &str = "46644";

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Efficiency {
    all: f64,
    minion: f64,
    undead: f64,
}
impl Efficiency {
    pub fn applied(self, minion: bool, undead: bool) -> f64 {
        self.all
            + if minion { self.minion } else { 0.0 }
            + if minion && undead { self.undead } else { 0.0 }
    }

    pub fn has_undead(self) -> bool {
        self.undead != 0.0
    }

    pub(crate) fn typed(&mut self, key: &str, value: f64) -> bool {
        if !(-1000.0..=1000.0).contains(&value) {
            return false;
        }
        let target = match key {
            "base_spirit_reservation_efficiency_+%" => &mut self.all,
            "reservation_efficiency_+%_of_minion_skills" => &mut self.minion,
            "reservation_efficiency_+%_of_undead_minion_skills" => &mut self.undead,
            _ => return false,
        };
        *target += value;
        true
    }

    pub(crate) fn passive(&mut self, line: &str) -> bool {
        let lower = line.trim().to_ascii_lowercase();
        let Some((number, effect)) = lower.split_once("% ") else {
            return false;
        };
        let Ok(value) = number.parse::<f64>() else {
            return false;
        };
        if !(-1000.0..=1000.0).contains(&value) {
            return false;
        }
        let Some((effect, value)) = effect
            .strip_prefix("increased ")
            .map(|s| (s, value))
            .or_else(|| effect.strip_prefix("reduced ").map(|s| (s, -value)))
        else {
            return false;
        };
        let target = match effect {
            "reservation efficiency of skills" => &mut self.all,
            "reservation efficiency of minion skills" => &mut self.minion,
            "reservation efficiency of skills which create undead minions" => &mut self.undead,
            _ => return false,
        };
        *target += value;
        true
    }
}

fn scale(base: f64, percent: f64) -> f64 {
    ((base * (1.0 + percent / 100.0).max(0.0)) + 1e-8)
        .floor()
        .max(0.0)
}

pub(crate) fn local_pool(base: f64, local_percent: f64) -> f64 {
    scale(base, local_percent)
}

pub(crate) fn total_pool(
    base: f64,
    percent: f64,
    disabled: bool,
    from_life: bool,
    maximum_life: Option<f64>,
) -> Option<f64> {
    if disabled {
        return Some(0.0);
    }
    let gained = if from_life {
        (maximum_life? / 25.0 + 1e-8).floor()
    } else {
        0.0
    };
    Some(scale(base + gained, percent))
}

pub fn reserved_each(base: f64, efficiency: f64) -> Option<f64> {
    if !(0.0..=100_000.0).contains(&base) || !(-10_000.0..=10_000.0).contains(&efficiency) {
        return None;
    }
    Some((base * 100.0 / (100.0 + efficiency.max(-99.0)) + 1e-8).round())
}

/// Only a fully supported plan may report an authoritative balance.
/// A negative remainder intentionally signals oversubscription.
pub fn remaining(pool: Option<f64>, reserved: f64, complete: bool) -> Option<f64> {
    complete.then_some(pool? - reserved)
}
