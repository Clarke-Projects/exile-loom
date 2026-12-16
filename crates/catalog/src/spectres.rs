//! Patch-pinned Spectre records. Game binding and action cadence are never
//! inferred from display names, companion values, or a later patch.
use flate2::read::GzDecoder;
use serde::Deserialize;
use sha2::{Digest, Sha256};
use std::collections::{BTreeMap, BTreeSet};
use std::io::Read;
use std::sync::LazyLock;

pub const SOURCE_RELEASE: &str = "Path of Building Community PoE2 v0.26.0";
pub const SOURCE_SHA: &str = "60dbf6517f8845868090d148e38ea3f858c8a1e368a7230c6cae4cb6b906c89d";
const ACTIONS_SHA: &str = "1fe29d11a5339c4a1ee13289794fe04fcf0ac078697efd7672b356f48498dbb3";
const REPOE_SHA: &str = "39ca1cded54ea2d097faceb079451169d8ddfdbcd13c4f19d9a7c81806ad267b";
const PROJECTION_SHA: &str = "1f7d0405059991960dacf74582dc607da09aa8363648a8533a855d5682077236";
const PACKED: &[u8] = include_bytes!("../../../sources/spectres-v0.26.0.json.gz");

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Spectre {
    pub id: String,
    pub name: String,
    pub family: String,
    pub locations: Vec<String>,
    pub tags: Vec<String>,
    pub actions: Vec<String>,
    pub spirit: u16,
    pub life_multiplier: f64,
    pub damage_multiplier: f64,
    pub damage_spread: f64,
    pub attack_time_s: f64,
    pub crit_chance_percent: f64,
    /// Fire, cold, lightning, chaos. These are bound Spectre values, not the
    /// monster or companion resistances.
    pub resists: [i16; 4],
    pub armour_multiplier: Option<f64>,
    pub evasion_multiplier: Option<f64>,
    pub energy_shield_life_fraction: Option<f64>,
    pub accuracy_multiplier: Option<f64>,
    pub movement_speed_raw: Option<f64>,
    pub attack_range_raw: Option<f64>,
    pub weapon_type_1: Option<String>,
    pub weapon_type_2: Option<String>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Action {
    pub pob_name: Option<String>,
    pub game_name: Option<String>,
    pub classified_types: Vec<String>,
    /// Positive, explicit damage stats grouped by their recorded damage type.
    pub damage_evidence: BTreeMap<DamageType, Vec<String>>,
    /// Raw pinned RePoE timing. Not an actual use rate or animation duration.
    pub cast_time_ms: u32,
    pub cooldown_ms: Option<u32>,
    pub stored_uses: Option<u16>,
    pub uses_animation_length: bool,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Duplicate {
    pub id: String,
    pub definitions: usize,
    /// False means definitions varied in fields outside the published view.
    pub raw_identical: bool,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Coverage {
    pub source_definitions: usize,
    pub unique_native_ids: usize,
    pub unresolved_native_ids: usize,
    pub duplicate_definitions: Vec<Duplicate>,
    pub distinct_action_ids: usize,
    pub resolved_action_ids: usize,
    pub action_ids_with_damage_evidence: usize,
    pub pob_named_action_ids: usize,
    pub named_action_ids: usize,
    pub action_ids_with_cooldown: usize,
    pub unresolved_action_ids: usize,
    pub conflicting_action_ids: Vec<String>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Catalog {
    schema: u16,
    catalog_release: String,
    pub source_release: String,
    pub source_url: String,
    source_sha256: String,
    pub actions_url: String,
    actions_sha256: String,
    pub repoe_url: String,
    repoe_sha256: String,
    pub coverage: Coverage,
    rows: Vec<Spectre>,
    action_details: BTreeMap<String, Action>,
}

fn invalid(message: impl std::fmt::Display) -> String {
    format!("Spectre data unavailable: {message}")
}

fn decode() -> std::result::Result<Catalog, String> {
    let mut bytes = Vec::new();
    GzDecoder::new(PACKED)
        .take(2 * 1024 * 1024)
        .read_to_end(&mut bytes)
        .map_err(invalid)?;
    if format!("{:x}", Sha256::digest(&bytes)) != PROJECTION_SHA {
        return Err(invalid(
            "projection fingerprint differs from the native pin",
        ));
    }
    let catalog: Catalog = serde_json::from_slice(&bytes).map_err(invalid)?;
    let coverage = &catalog.coverage;
    let refs = catalog
        .rows
        .iter()
        .flat_map(|r| r.actions.iter().map(String::as_str))
        .collect::<BTreeSet<_>>();
    if catalog.schema != 2
        || catalog.catalog_release != crate::DATASET
        || catalog.source_release != SOURCE_RELEASE
        || catalog.source_sha256 != SOURCE_SHA
        || catalog.actions_sha256 != ACTIONS_SHA
        || catalog.repoe_sha256 != REPOE_SHA
        || catalog.rows.len() != coverage.unique_native_ids
        || coverage.unresolved_native_ids != 0
        || catalog.rows.iter().any(|r| {
            !r.id.starts_with("Metadata/Monsters/")
                || r.name.is_empty()
                || r.family.is_empty()
                || r.spirit == 0
                || r.attack_time_s < 0.0
                || r.life_multiplier <= 0.0
        })
        || catalog.rows.windows(2).any(|x| x[0].id >= x[1].id)
        || coverage.source_definitions
            != catalog.rows.len()
                + coverage
                    .duplicate_definitions
                    .iter()
                    .map(|r| r.definitions.saturating_sub(1))
                    .sum::<usize>()
        || coverage
            .duplicate_definitions
            .iter()
            .any(|r| r.definitions < 2 || catalog.lookup(&r.id).is_none())
        || refs.len() != coverage.distinct_action_ids
        || catalog.action_details.len() != coverage.resolved_action_ids
        || catalog
            .action_details
            .values()
            .filter(|a| !a.damage_evidence.is_empty())
            .count()
            != coverage.action_ids_with_damage_evidence
        || catalog
            .action_details
            .values()
            .any(|a| a.damage_evidence.values().any(Vec::is_empty))
        || refs.len() != coverage.resolved_action_ids + coverage.unresolved_action_ids
        || catalog
            .action_details
            .values()
            .filter(|a| a.pob_name.is_some())
            .count()
            != coverage.pob_named_action_ids
        || catalog
            .action_details
            .values()
            .filter(|a| a.pob_name.is_some() || a.game_name.is_some())
            .count()
            != coverage.named_action_ids
        || catalog
            .action_details
            .values()
            .filter(|a| a.cooldown_ms.is_some())
            .count()
            != coverage.action_ids_with_cooldown
        || catalog
            .action_details
            .keys()
            .any(|k| !refs.contains(k.as_str()))
        || coverage
            .conflicting_action_ids
            .iter()
            .any(|k| !refs.contains(k.as_str()) || catalog.action_details.contains_key(k))
    {
        return Err(invalid(
            "unrecognised scope, invalid rows, or inconsistent coverage",
        ));
    }
    Ok(catalog)
}

static CATALOG: LazyLock<std::result::Result<Catalog, String>> = LazyLock::new(decode);

pub fn load() -> std::result::Result<&'static Catalog, &'static str> {
    CATALOG.as_ref().map_err(String::as_str)
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Order {
    Name,
    LeastSpirit,
    MostSpirit,
}

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Debug, Deserialize)]
#[serde(rename_all = "lowercase")]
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

    pub const fn label(self) -> &'static str {
        match self {
            Self::Physical => "Physical",
            Self::Fire => "Fire",
            Self::Cold => "Cold",
            Self::Lightning => "Lightning",
            Self::Chaos => "Chaos",
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum ActionKind {
    Attack,
    Spell,
    Unclassified,
}

impl ActionKind {
    fn matches(self, action: &Action) -> bool {
        let has = |needle| action.classified_types.iter().any(|t| t == needle);
        match self {
            Self::Attack => has("Attack"),
            Self::Spell => has("Spell"),
            Self::Unclassified => !has("Attack") && !has("Spell"),
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum DamageFilter {
    Recorded(DamageType),
    Unrecorded,
}

#[derive(Clone, Copy, Default)]
pub struct ActionFilter {
    pub kind: Option<ActionKind>,
    pub damage: Option<DamageFilter>,
}

impl ActionFilter {
    pub fn matches(self, action: &Action) -> bool {
        self.kind.is_none_or(|k| k.matches(action))
            && match self.damage {
                None => true,
                Some(DamageFilter::Recorded(element)) => {
                    action.damage_evidence.contains_key(&element)
                }
                Some(DamageFilter::Unrecorded) => action.damage_evidence.is_empty(),
            }
    }

    pub fn is_active(self) -> bool {
        self.kind.is_some() || self.damage.is_some()
    }
}

impl Catalog {
    pub fn lookup(&self, native_id: &str) -> Option<&Spectre> {
        self.rows
            .binary_search_by_key(&native_id, |r| r.id.as_str())
            .ok()
            .map(|i| &self.rows[i])
    }

    pub fn families(&self) -> BTreeSet<&str> {
        self.rows.iter().map(|r| r.family.as_str()).collect()
    }

    pub fn action(&self, native_id: &str) -> Option<&Action> {
        self.action_details.get(native_id)
    }

    pub fn search(&self, query: &str, family: Option<&str>, order: Order) -> Vec<&Spectre> {
        self.search_actions(query, family, order, ActionFilter::default())
    }

    pub fn search_actions(
        &self,
        query: &str,
        family: Option<&str>,
        order: Order,
        filter: ActionFilter,
    ) -> Vec<&Spectre> {
        let q = query.to_lowercase();
        let terms = q.split_whitespace().collect::<Vec<_>>();
        let mut rows = self
            .rows
            .iter()
            .filter(|r| {
                family.is_none_or(|f| f == r.family)
                    && (!filter.is_active()
                        || r.actions
                            .iter()
                            .any(|id| self.action(id).is_some_and(|action| filter.matches(action))))
                    && (terms.is_empty()
                        || terms.iter().all(|term| {
                            [r.name.as_str(), r.id.as_str(), r.family.as_str()]
                                .into_iter()
                                .chain(r.locations.iter().map(String::as_str))
                                .chain(r.tags.iter().map(String::as_str))
                                .any(|v| v.to_lowercase().contains(term))
                        }))
            })
            .collect::<Vec<_>>();
        rows.sort_by(|a, b| {
            match order {
                Order::Name => std::cmp::Ordering::Equal,
                Order::LeastSpirit => a.spirit.cmp(&b.spirit),
                Order::MostSpirit => b.spirit.cmp(&a.spirit),
            }
            .then_with(|| a.name.to_lowercase().cmp(&b.name.to_lowercase()))
            .then_with(|| a.id.cmp(&b.id))
        });
        rows
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn exact_spectre_pin_coverage_and_bound_plague_harvester() {
        let c = load().unwrap();
        assert_eq!(c.coverage.source_definitions, 611);
        assert_eq!(c.search("", None, Order::Name).len(), 609);
        assert_eq!(c.coverage.duplicate_definitions.len(), 2);
        assert_eq!(c.coverage.distinct_action_ids, 1565);
        assert_eq!(c.coverage.resolved_action_ids, 1565);
        assert_eq!(c.coverage.unresolved_action_ids, 0);
        assert_eq!(c.coverage.pob_named_action_ids, 252);
        assert_eq!(c.coverage.named_action_ids, 391);
        assert_eq!(c.coverage.action_ids_with_cooldown, 519);
        let id = "Metadata/Monsters/PlagueBringer/PlagueBringer";
        let r = c.lookup(id).unwrap();
        assert_eq!(r.name, "Plague Harvester");
        assert_eq!(r.spirit, 84);
        assert_eq!(r.life_multiplier, 2.);
        assert_eq!(r.damage_multiplier, 2.);
        assert_eq!(r.attack_time_s, 1.755);
        assert_eq!(r.resists, [-30, 0, 0, 0]);
        assert!(r.locations.iter().any(|x| x == "Mawdun Quarry (Act 2)"));
        assert_eq!(
            c.action(&r.actions[0]).unwrap().pob_name.as_deref(),
            Some("Basic Attack")
        );
        let dash = c.action("DTTPlagueBringerDash").unwrap();
        assert_eq!(dash.cooldown_ms, Some(12_000));
        assert_eq!(dash.stored_uses, Some(1));
        assert!(dash.uses_animation_length);
        assert!(dash.game_name.is_none());
        assert_eq!(
            c.search("plague harvester mawdun", Some("Beast"), Order::Name)[0].id,
            id
        );
        assert!(
            c.search("plague harvester", Some("Humanoid"), Order::Name)
                .is_empty()
        );
    }

    #[test]
    fn damage_and_action_kind_must_match_the_same_exact_action() {
        let c = load().unwrap();
        assert_eq!(c.coverage.action_ids_with_damage_evidence, 423);
        let example = "Metadata/Monsters/CrazedCannibalPicts/PictFemaleBow";
        let chaos = DamageFilter::Recorded(DamageType::Chaos);
        let att = ActionFilter {
            kind: Some(ActionKind::Attack),
            damage: Some(chaos),
        };
        let spell = ActionFilter {
            kind: Some(ActionKind::Spell),
            damage: Some(chaos),
        };
        assert_eq!(
            c.search_actions(example, None, Order::Name, att)[0].id,
            example
        );
        assert_eq!(
            c.search_actions(example, None, Order::Name, spell)[0].id,
            example, // Cultist also has a separately recorded Chaos spell.
        );
        assert_eq!(
            c.action("AzmeriPictBowRainOfSpores")
                .unwrap()
                .damage_evidence[&DamageType::Chaos],
            ["active_skill_base_physical_damage_%_to_convert_to_chaos"]
        );
        let caster = "Metadata/Monsters/BloodClan/BloodClanCaster";
        let cold = DamageFilter::Recorded(DamageType::Cold);
        let cold_attack = ActionFilter {
            damage: Some(cold),
            ..att
        };
        let cold_spell = ActionFilter {
            damage: Some(cold),
            ..spell
        };
        assert!(
            !c.search_actions(caster, None, Order::Name, cold_spell)
                .is_empty()
        );
        assert!(
            c.search_actions(caster, None, Order::Name, cold_attack)
                .is_empty()
        );
        assert!(
            c.action("MeleeSpiderViperStrike")
                .unwrap()
                .damage_evidence
                .is_empty(),
            "poison and hit-effect color must not imply chaos hit damage"
        );
        assert!(
            c.action("DeliriumDemonColdSpear")
                .unwrap()
                .damage_evidence
                .is_empty(),
            "a stat set explicitly marked no damage must not qualify"
        );
    }

    #[test]
    fn stable_variant_ids_and_spirit_order_do_not_merge_same_names() {
        let c = load().unwrap();
        let same = c.search("Chaos Zealot", None, Order::LeastSpirit);
        let ids = same
            .iter()
            .filter(|r| r.name == "Chaos Zealot")
            .map(|r| r.id.as_str())
            .collect::<BTreeSet<_>>();
        assert_eq!(ids.len(), 11);
        assert!(same.windows(2).all(|rows| rows[0].spirit <= rows[1].spirit));
        let high = c.search("", None, Order::MostSpirit);
        assert!(high.windows(2).all(|rows| rows[0].spirit >= rows[1].spirit));
    }
}
