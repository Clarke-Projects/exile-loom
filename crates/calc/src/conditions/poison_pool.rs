//! Pinned PoE2 1.0.0.4.3 NecroticPoison keyword.
//! Explicit currently active applications, not a projected rotation.
//! Regular capacity excludes Necrotic Poison; a single gas-cloud Necrotic
//! application can affect a target. Necrotic applications cannot Spread.
use serde::{Deserialize, Serialize};
const MAX_INPUT: usize = 64;
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Kind {
    #[default]
    Regular,
    Necrotic,
    Gas,
}
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Stored {
    pub kind: Kind,
    /// Already established source Poison damage/s, before target effects.
    pub source_dps: f64,
    pub remaining_seconds: f64,
}
#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
#[serde(try_from = "Vec<Stored>", into = "Vec<Stored>")]
pub struct Pool {
    entries: [Stored; MAX_INPUT],
    len: usize,
}
impl TryFrom<Vec<Stored>> for Pool {
    type Error = &'static str;
    fn try_from(v: Vec<Stored>) -> Result<Self, Self::Error> {
        if v.len() > MAX_INPUT
            || v.iter().any(|s| {
                !s.source_dps.is_finite()
                    || !(0. ..=1e12).contains(&s.source_dps)
                    || !s.remaining_seconds.is_finite()
                    || s.remaining_seconds <= 0.
                    || s.remaining_seconds > 1e6
            })
        {
            return Err(
                "Supply up to 64 active Poisons with finite nonnegative DPS and positive remaining duration.",
            );
        }
        if v.iter().filter(|s| s.kind == Kind::Gas).count() > 1 {
            return Err(
                "Only one gas-cloud Necrotic Poison can affect a target at a time; enter the active one.",
            );
        }
        let mut entries = [Stored::default(); MAX_INPUT];
        entries[..v.len()].copy_from_slice(&v);
        Ok(Self {
            entries,
            len: v.len(),
        })
    }
}
impl From<Pool> for Vec<Stored> {
    fn from(p: Pool) -> Self {
        p.entries[..p.len].to_vec()
    }
}
#[derive(Clone, Copy, Debug, Serialize)]
pub struct Preview {
    pub regular_count: usize,
    pub necrotic_count: usize,
    pub gas_count: usize,
    pub regular_capacity: Option<u32>,
    pub regular_source_dps: f64,
    pub necrotic_source_dps: f64,
    pub gas_source_dps: f64,
    pub combined_source_dps: f64,
    pub combined_current_effect_dps: Option<f64>,
    pub source_remaining_damage_without_refresh: f64,
    pub necrotic_can_spread: bool,
}
impl Pool {
    pub fn parse_user(text: &str) -> Result<Option<Self>, &'static str> {
        let t = text.trim();
        if t.is_empty() {
            return Ok(None);
        }
        if t == "[]" {
            return Ok(Some(Vec::new().try_into()?));
        }
        let mut v = vec![];
        for term in t.split(',') {
            let mut fields = term.trim().split(':');
            let kind = match fields.next() {
                Some("regular") => Kind::Regular,
                Some("necrotic") => Kind::Necrotic,
                Some("gas") => Kind::Gas,
                _ => {
                    return Err(
                        "Use regular:DPS:seconds, necrotic:DPS:seconds, gas:DPS:seconds, or [].",
                    );
                }
            };
            let mut next = || {
                fields
                    .next()
                    .and_then(|v| v.trim().parse::<f64>().ok())
                    .ok_or("Enter numeric source DPS and remaining seconds.")
            };
            let source_dps = next()?;
            let remaining_seconds = next()?;
            if fields.next().is_some() {
                return Err("Each Poison has kind, source DPS and remaining seconds.");
            }
            v.push(Stored {
                kind,
                source_dps,
                remaining_seconds,
            });
        }
        Ok(Some(v.try_into()?))
    }
    pub fn preview(
        self,
        cap: Option<u32>,
        festering: Option<u32>,
    ) -> Result<Preview, &'static str> {
        let entries = &self.entries[..self.len];
        let count = |kind| entries.iter().filter(|s| s.kind == kind).count();
        let sum = |kind| {
            entries
                .iter()
                .filter(|s| s.kind == kind)
                .map(|s| s.source_dps)
                .sum::<f64>()
        };
        let regular_count = count(Kind::Regular);
        if cap.is_some_and(|n| regular_count > n as usize) {
            return Err("Supplied active regular Poisons exceed the declared regular capacity.");
        }
        let regular_source_dps = sum(Kind::Regular);
        let necrotic_source_dps = sum(Kind::Necrotic);
        let gas_source_dps = sum(Kind::Gas);
        let combined_source_dps = regular_source_dps + necrotic_source_dps + gas_source_dps;
        Ok(Preview {
            regular_count,
            necrotic_count: count(Kind::Necrotic),
            gas_count: count(Kind::Gas),
            regular_capacity: cap,
            regular_source_dps,
            necrotic_source_dps,
            gas_source_dps,
            combined_source_dps,
            combined_current_effect_dps: festering
                .map(|n| combined_source_dps * (1. + f64::from(n) * 0.02)),
            source_remaining_damage_without_refresh: entries
                .iter()
                .map(|s| s.source_dps * s.remaining_seconds)
                .sum(),
            necrotic_can_spread: false,
        })
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn necrotic_bypasses_regular_cap_and_gas_is_single() {
        let pool = Pool::parse_user("regular:100:4,necrotic:20:3,necrotic:30:2,gas:15:1")
            .unwrap()
            .unwrap();
        let r = pool.preview(Some(1), Some(20)).unwrap();
        assert_eq!((r.regular_count, r.necrotic_count, r.gas_count), (1, 2, 1));
        assert_eq!(r.combined_source_dps, 165.);
        assert!((r.combined_current_effect_dps.unwrap() - 231.).abs() < 1e-10);
        assert_eq!(r.source_remaining_damage_without_refresh, 535.);
        assert!(!r.necrotic_can_spread);
        assert!(pool.preview(Some(0), None).is_err());
        assert!(Pool::parse_user("gas:10:2,gas:20:3").is_err());
        assert!(Pool::parse_user("regular:10:0").is_err());
        assert!(Pool::parse_user("").unwrap().is_none());
        assert_eq!(
            Pool::parse_user("[]")
                .unwrap()
                .unwrap()
                .preview(Some(1), None)
                .unwrap()
                .combined_source_dps,
            0.
        );
    }
}
