//! PoE2 1.0.0.4.3 exact game keyword export at
//! https://github.com/repoe-fork/poe2/blob/56a32ad5592b0867e89889d3e572b340333e0482/data/keywords.json
//! SHA256 3c8119882f203a0a386903b7984d41d13658efb006422e169b9dc833e9185e52.
//! Deposition and extraction are distinct events. Preview never mutates a
//! target or assumes proc uptime, stack replacement ordering, or extra hits.
use super::{Condition, Effects, Metric, application::Event, conditional::Fact};
use crate::{damage::TypedDamage, skill_modifiers::DamageType};
use serde::{Deserialize, Serialize};

const MAX_INPUT: usize = 128;
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Kind {
    #[default]
    Physical,
    Spectral,
}
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Stored {
    pub kind: Kind,
    pub magnitude: f64,
}
/// Explicit surviving deposits across all actors. A missing pool is
/// unknown, not an empty pool. Input bound is a validation limit, not a game cap.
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
            || v.iter()
                .any(|s| !s.magnitude.is_finite() || !(0. ..=1e12).contains(&s.magnitude))
        {
            return Err("Supply at most 128 finite nonnegative stored Impales.");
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
            let (kind, n) = term
                .trim()
                .split_once(':')
                .ok_or("Use physical:1000, spectral:800 or [] for no Impales.")?;
            let kind = match kind.trim() {
                "physical" => Kind::Physical,
                "spectral" => Kind::Spectral,
                _ => return Err("Use physical or spectral."),
            };
            let magnitude = n
                .trim()
                .parse::<f64>()
                .map_err(|_| "Invalid stored Impale magnitude.")?;
            v.push(Stored { kind, magnitude });
        }
        Ok(Some(v.try_into()?))
    }
}
#[derive(Clone, Debug, Serialize)]
pub struct Deposit {
    pub kind: Kind,
    pub stored_per_impale: [f64; 2],
    pub chance_percent: f64,
    pub count_on_success: u32,
    pub source_maximum: u32,
}
#[derive(Clone, Debug, Serialize)]
pub struct Extraction {
    pub consumed: Vec<Stored>,
    pub remaining: Vec<Stored>,
    pub physical_added: f64,
    pub chaos_added: f64,
    pub poisoned_secondary_physical: f64,
    pub spectral_secondary_chaos: f64,
    pub spectral_poison_overlap_unresolved: bool,
    pub festering_wounds_applications: u32,
}
#[derive(Clone, Debug, Default, Serialize)]
pub struct EventPreview {
    pub deposit: Option<Deposit>,
    pub extraction: Option<Extraction>,
    pub extraction_outcomes: Vec<ExtractionOutcome>,
    pub unresolved: bool,
}
#[derive(Clone, Debug, Serialize)]
pub struct ExtractionOutcome {
    pub probability_percent: f64,
    pub extraction: Extraction,
}
fn modifier(e: &Effects, m: Metric) -> Option<&super::Modifier> {
    e.modifier(Condition::Impale, m)
}
fn flag(e: &Effects, m: Metric) -> bool {
    modifier(e, m).is_some_and(|r| r.added > 0.)
}
fn count(e: &Effects, m: Metric, default: u32) -> Option<u32> {
    let v = modifier(e, m).map_or(f64::from(default), |r| r.added);
    (v.is_finite() && v.fract() == 0. && (0. ..=128.).contains(&v)).then_some(v as u32)
}
/// Only exact hit-support or action-local declarations qualify. Unresolved
/// Impale-specific mechanics block the numeric event, not unrelated reports.
pub fn preview(
    e: &Effects,
    facts: &[Fact],
    parts: &[TypedDamage],
    pool: Option<Pool>,
) -> EventPreview {
    let mut out = EventPreview::default();
    if e.unresolved.iter().any(|l| {
        l.to_ascii_lowercase().contains("impale")
            || l.contains("Support group could not be verified")
    }) {
        out.unresolved = true;
        return out;
    }
    let always = e.applications.iter().any(|a| {
        a.condition == Condition::Impale
            && a.event == Event::Hit
            && a.chance_percent == Some(100.)
            && a.requires.iter().all(|f| facts.contains(f))
    });
    let count_override = modifier(e, Metric::ImpalesPerHit);
    let chance = if always || count_override.is_some() {
        100.
    } else {
        modifier(e, Metric::Chance).map_or(0., |m| (m.added * m.multiplier()).clamp(0., 100.))
    };
    if !e.disabled.contains(&Condition::Impale) && chance > 0. {
        if count_override.is_some_and(|m| m.sources.len() != 1) {
            out.unresolved = true;
            return out;
        }

        // An inflicting-capable hit cannot extract even if its chance fails.
        let Some(count) = count(e, Metric::ImpalesPerHit, 1).filter(|n| *n > 0) else {
            out.unresolved = true;
            return out;
        };
        let max = 20. + modifier(e, Metric::MaxStacks).map_or(0., |m| m.added);
        if !(1. ..=10000.).contains(&max) || max.fract() != 0. {
            out.unresolved = true;
            return out;
        }
        let physical = parts
            .iter()
            .filter(|p| {
                p.kind == DamageType::Physical
                    || p.kind == DamageType::Cold && flag(e, Metric::ImpaleColdAsPhysical)
            })
            .fold([0., 0.], |[a, b], p| [a + p.bounds[0], b + p.bounds[1]]);
        let mult = modifier(e, Metric::Magnitude).map_or(1., |m| m.multiplier());
        let stored = physical.map(|v| v * 0.3 * mult);
        if stored.iter().any(|v| !v.is_finite() || *v < 0.) {
            out.unresolved = true;
            return out;
        }
        if stored[1] > 0. {
            out.deposit = Some(Deposit {
                kind: if flag(e, Metric::SpectralImpale) {
                    Kind::Spectral
                } else {
                    Kind::Physical
                },
                stored_per_impale: stored,
                chance_percent: chance,
                count_on_success: count,
                source_maximum: max as u32,
            });
        }
        return out;
    }
    if flag(e, Metric::ImpaleCannotExtract)
        || !(facts.contains(&Fact::Attack) || flag(e, Metric::ImpaleCanExtract))
    {
        return out;
    }
    let Some(pool) = pool else {
        return out;
    };
    let Some(extra) = count(e, Metric::ImpaleAdditionalExtraction, 0) else {
        out.unresolved = true;
        return out;
    };
    let mut remaining: Vec<Stored> = pool.into();
    remaining.sort_by(|a, b| b.magnitude.total_cmp(&a.magnitude));
    // Exact 1.0 Surpassing: one guaranteed additional event per 100%,
    // then a single fractional chance, capped by the actual surviving pool.
    let surpass = modifier(e, Metric::ImpaleSurpassingExtractionChance).map_or(0., |m| m.added);
    if !surpass.is_finite() || !(0. ..=10000.).contains(&surpass) {
        out.unresolved = true;
        return out;
    }
    let take = (1 + extra as usize + (surpass / 100.).floor() as usize).min(remaining.len());
    let fraction = surpass % 100.;
    if fraction > 0. && take < remaining.len() {
        let Some(base) = extract(remaining.clone(), take, facts) else {
            out.unresolved = true;
            return out;
        };
        let Some(additional) = extract(remaining, take + 1, facts) else {
            out.unresolved = true;
            return out;
        };
        out.extraction_outcomes = vec![
            ExtractionOutcome {
                probability_percent: 100. - fraction,
                extraction: base,
            },
            ExtractionOutcome {
                probability_percent: fraction,
                extraction: additional,
            },
        ];
    } else if let Some(result) = extract(remaining, take, facts) {
        out.extraction = Some(result);
    } else {
        out.unresolved = true;
    }
    out
}
fn extract(mut remaining: Vec<Stored>, take: usize, facts: &[Fact]) -> Option<Extraction> {
    // If equal-strength different types straddle the extraction boundary,
    // the game ordering is not established by the keyword text.
    if take > 0
        && take < remaining.len()
        && remaining[take - 1].magnitude == remaining[take].magnitude
    {
        let v = remaining[take].magnitude;
        let mut types = remaining
            .iter()
            .filter(|s| s.magnitude == v)
            .map(|s| s.kind);
        if let Some(first) = types.next()
            && types.any(|k| k != first)
        {
            return None;
        }
    }
    let consumed = remaining.drain(..take).collect::<Vec<_>>();
    let physical: f64 = consumed
        .iter()
        .filter(|s| s.kind == Kind::Physical)
        .map(|s| s.magnitude)
        .sum();
    let chaos: f64 = consumed
        .iter()
        .filter(|s| s.kind == Kind::Spectral)
        .map(|s| s.magnitude)
        .sum();
    let poisoned = facts.contains(&Fact::EnemyPoisoned);
    let overlap = poisoned && consumed.iter().any(|s| s.kind == Kind::Spectral);
    // Spectral explosion is explicit; whether it also creates the ordinary
    // poison eruption and Festering Wounds is not inferred.
    Some(Extraction {
        festering_wounds_applications: if poisoned {
            consumed.iter().filter(|s| s.kind == Kind::Physical).count() as u32
        } else {
            0
        },
        consumed,
        remaining,
        physical_added: physical,
        chaos_added: chaos,
        poisoned_secondary_physical: if poisoned { 0.2 * physical } else { 0. },
        spectral_secondary_chaos: 0.6 * chaos,
        spectral_poison_overlap_unresolved: overlap,
    })
}
pub fn with_extracted(parts: &[TypedDamage], event: &EventPreview) -> Vec<TypedDamage> {
    with_extraction(parts, event.extraction.as_ref())
}
pub fn with_extraction(parts: &[TypedDamage], extraction: Option<&Extraction>) -> Vec<TypedDamage> {
    let mut p = parts.to_vec();
    if let Some(x) = extraction {
        for (kind, amount) in [
            (DamageType::Physical, x.physical_added),
            (DamageType::Chaos, x.chaos_added),
        ] {
            if amount == 0. {
                continue;
            }
            if let Some(row) = p.iter_mut().find(|r| r.kind == kind) {
                row.bounds = row.bounds.map(|v| v + amount);
            } else {
                p.push(TypedDamage {
                    kind,
                    bounds: [amount; 2],
                    share_bps: None,
                });
            }
        }
        p.sort_by_key(|r| r.kind as usize);
    }
    p
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn exact_global_gear_stats_modify_deposit_not_extraction() {
        let mut a = super::super::ActorEffects::default();
        super::super::equipment(
            &mut a,
            &[
                serde_json::json!({"catalog_base_units":true,"name":"exact fixture",
            "fixed_implicit_stats":[["impale_magnitude_+%",20],["number_of_additional_maximum_impale_stacks",2],["base_cold_damage_can_impale",1]]}),
            ],
        );
        super::super::support(&mut a.player, "Impale", "Supported Skills Impale on Hit");
        let p = [
            TypedDamage {
                kind: DamageType::Physical,
                bounds: [100., 100.],
                share_bps: None,
            },
            TypedDamage {
                kind: DamageType::Cold,
                bounds: [100., 100.],
                share_bps: None,
            },
        ];
        let event = preview(&a.player, &[Fact::Attack], &p, None);
        let d = event.deposit.unwrap();
        assert_eq!(d.stored_per_impale, [72., 72.]);
        assert_eq!(d.source_maximum, 22);
        assert!(a.minion.is_empty());
    }
    #[test]
    fn exact_deposit_and_strongest_extraction_are_mutually_exclusive() {
        let mut e = Effects::default();
        super::super::support(&mut e, "Impale", "Supported Skills Impale on Hit");
        super::super::intrinsic(&mut e, "spell", "200% more Impale Magnitude");
        let p = [TypedDamage {
            kind: DamageType::Physical,
            bounds: [100., 200.],
            share_bps: None,
        }];
        let pool = Pool::parse_user("physical:100, spectral:300, physical:200").unwrap();
        let event = preview(&e, &[Fact::Attack, Fact::EnemyPoisoned], &p, pool);
        assert_eq!(event.deposit.unwrap().stored_per_impale, [90., 180.]);
        assert!(event.extraction.is_none());
        let event = preview(
            &Effects::default(),
            &[Fact::Attack, Fact::EnemyPoisoned],
            &p,
            pool,
        );
        let x = event.extraction.as_ref().unwrap();
        assert_eq!(x.chaos_added, 300.);
        assert_eq!(x.spectral_secondary_chaos, 180.);
        assert!(x.spectral_poison_overlap_unresolved);
        assert_eq!(x.remaining.len(), 2);
        let p2 = with_extracted(&p, &event);
        assert_eq!(p2[0].bounds, [100., 200.]);
        assert_eq!(p2[1].bounds, [300., 300.]);
        assert!(
            preview(&Effects::default(), &[Fact::Spell], &p, pool)
                .extraction
                .is_none()
        );
        assert!(
            preview(&Effects::default(), &[Fact::Attack], &p, None)
                .extraction
                .is_none()
        );
        assert!(
            preview(
                &Effects::default(),
                &[Fact::Attack],
                &p,
                Pool::parse_user("physical:10,spectral:10").unwrap()
            )
            .unresolved
        );
    }
}
