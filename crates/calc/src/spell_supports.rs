//! Strictly parsed, scoped support effects. Only already-verified links
//! contribute. Companion effects (extra projectiles, echo cadence, target
//! conditions) never become a multiplier merely because prose mentions one.
use crate::skill_resources::{Support, support_effect};

pub(crate) struct Modifiers {
    pub hit_more: f64,
    pub area_more: f64,
    pub physical_maximum_more: f64,
    pub cast_increased: f64,
    pub cast_more: f64,
    pub can_crit: bool,
    pub verified_cast_rate: bool,
    pub sources: Vec<String>,
    pub modeled_links: Vec<String>,
}

impl Default for Modifiers {
    fn default() -> Self {
        Self {
            hit_more: 1.,
            area_more: 1.,
            physical_maximum_more: 1.,
            cast_increased: 0.,
            cast_more: 1.,
            can_crit: true,
            verified_cast_rate: true,
            sources: Vec::new(),
            modeled_links: Vec::new(),
        }
    }
}

fn modifier(line: &str) -> Option<(f64, &str, &str)> {
    let line = [
        "Supported Skills ",
        "Supported Spells ",
        "Supported Spell Skills ",
    ]
    .into_iter()
    .find_map(|prefix| line.strip_prefix(prefix))?;
    let line = line
        .strip_prefix("deal ")
        .or_else(|| line.strip_prefix("have "))?;
    let (n, tail) = line.split_once("% ")?;
    let value = n
        .parse::<f64>()
        .ok()
        .filter(|n| (0. ..=1000.).contains(n))?;
    let (kind, stat) = tail.split_once(' ')?;
    Some((value, kind, stat))
}

impl Modifiers {
    pub fn from_verified_links(links: Option<&[Support<'_>]>, already_modeled: &[&str]) -> Self {
        let mut out = Self::default();
        let Some(links) = links else {
            // Unknown links may change cadence, damage, or eligibility.
            out.verified_cast_rate = false;
            return out;
        };
        let mut seen = std::collections::BTreeSet::new();
        for link in links {
            if already_modeled.contains(&link.id) {
                continue;
            }
            let Some(effect) = support_effect(link).filter(|_| seen.insert(link.id)) else {
                out.verified_cast_rate = false;
                continue;
            };
            let lines = effect["always"]
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(serde_json::Value::as_str)
                .map(|line| line.split_whitespace().collect::<Vec<_>>().join(" "))
                .collect::<Vec<_>>();
            if lines.iter().any(|line| {
                let t = line.to_ascii_lowercase();
                [
                    "cooldown",
                    " echo",
                    "repeat",
                    "cascade",
                    "skill speed",
                    "require",
                    "additional projectile",
                    "multicast",
                ]
                .into_iter()
                .any(|indicator| t.contains(indicator))
            }) {
                out.verified_cast_rate = false;
            }
            // An unrecorded resource/condition shouldn't be silently granted.
            if lines.iter().any(|line| {
                line.to_ascii_lowercase().contains("required")
                    || line.to_ascii_lowercase().contains(" require ")
            }) {
                continue;
            }
            let mut modeled = false;
            for line in &lines {
                let used = if line == "Supported Skills cannot deal Critical Hits" {
                    out.can_crit = false;
                    true
                } else if let Some((n, kind, stat)) = modifier(line) {
                    let mult = match kind {
                        "more" => Some(1. + n / 100.),
                        "less" if n <= 100. => Some(1. - n / 100.),
                        _ => None,
                    };
                    match (stat, mult, kind) {
                        ("Damage" | "Hit Damage" | "Spell Damage", Some(v), _) => {
                            out.hit_more *= v;
                            true
                        }
                        ("Area Damage", Some(v), _) => {
                            out.area_more *= v;
                            true
                        }
                        ("Maximum Physical Hit Damage", Some(v), _) => {
                            out.physical_maximum_more *= v;
                            true
                        }
                        ("Cast Speed", Some(v), _) => {
                            out.cast_more *= v;
                            true
                        }
                        ("Cast Speed", None, "increased" | "reduced") => {
                            out.cast_increased += if kind == "increased" { n } else { -n };
                            true
                        }
                        _ => false,
                    }
                } else {
                    false
                };
                if used {
                    modeled = true;
                    out.sources.push(format!("{}: {line}", link.name));
                } else {
                    out.sources
                        .push(format!("{}: not modeled here: {line}", link.name));
                }
            }
            if modeled {
                out.modeled_links.push(link.id.into());
            }
        }
        out
    }
}
