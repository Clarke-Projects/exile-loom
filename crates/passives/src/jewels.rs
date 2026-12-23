//! Exact ordinary and selected Time-Lost jewel rolls.
//! Unique, corruption and cluster effects are not inferred.
//! Backup schema 1: `{"schema":1,"catalog":"<pinned release>","socketed":{`
//! `"<numeric node ID>":{"id":"Metadata/Items/Jewels/JewelInt",`
//! `"rarity":"Rare","mods":[{"id":"JewelPresenceRadius","roll":24}]}}}`.
//! A route refund/repoint refuses old effects until the caller explicitly
//! reconciles or restores the previous route with Undo.
use super::radius_jewels::{self as radius, NodeKind, Variant};
use super::weapon_sets::{Scope, WeaponGraph, WeaponRoutes};
use super::{MAX_BUDGET, flag, special};
mod against_darkness;
mod disconnected;
pub use disconnected::{CONTROLLED, FROM_NOTHING, Selection as DisconnectedSelection};
mod ordinary_extra;
pub mod scaling;
mod time_lost;
pub use against_darkness::ID as AGAINST_DARKNESS_ID;
use catalog::Module;
use serde_json::{Value, json};
use std::collections::{BTreeMap, BTreeSet};
use std::{
    fmt,
    path::{Path, PathBuf},
    sync::OnceLock,
};

pub const SAPPHIRE_ID: &str = "Metadata/Items/Jewels/JewelInt";
pub const SAPPHIRE_POOL: &str = "401";
pub const ORDINARY_BASES: &[(&str, &str, &str)] = &[
    (SAPPHIRE_ID, "Sapphire", SAPPHIRE_POOL),
    ("Metadata/Items/Jewels/JewelStr", "Ruby", "399"),
    ("Metadata/Items/Jewels/JewelDex", "Emerald", "400"),
    ("Metadata/Items/Jewels/JewelDiamond", "Diamond", "402"),
];
#[derive(Clone, Copy, Debug, Eq, PartialEq, Ord, PartialOrd)]
pub enum Effect {
    PresenceArea,
    FreezeBuildup,
    MaximumEnergyShield,
    PlayerCastSpeed,
    MinionDamage,
    MinionAttackSpeed,
    MinionCastSpeed,
    SurpassingImpale,
}
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Side {
    Prefix,
    Suffix,
    Unique,
}
impl Side {
    fn key(self) -> &'static str {
        match self {
            Self::Prefix => "prefix",
            Self::Suffix => "suffix",
            Self::Unique => "unique",
        }
    }
    fn idx(self) -> usize {
        match self {
            Self::Prefix => 0,
            Self::Suffix => 1,
            Self::Unique => 2,
        }
    }
    fn module(self) -> Module {
        match self {
            Self::Prefix => Module::Prefixes,
            Self::Suffix => Module::Suffixes,
            Self::Unique => Module::Specials,
        }
    }
    fn category(self) -> &'static str {
        match self {
            Self::Prefix => "Prefix",
            Self::Suffix => "Suffix",
            Self::Unique => "Unique",
        }
    }
}
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Rarity {
    Magic,
    Rare,
    Unique,
}
impl Rarity {
    fn key(self) -> &'static str {
        match self {
            Self::Magic => "Magic",
            Self::Rare => "Rare",
            Self::Unique => "Unique",
        }
    }
    fn cap(self) -> usize {
        match self {
            Self::Magic => 1,
            Self::Rare | Self::Unique => 2,
        }
    }
}
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Affix {
    /// Official modifier key, without the catalog's `mod:` index prefix.
    pub id: &'static str,
    pub side: Side,
    pub group: &'static str,
    pub pool_family: &'static str,
    pub min: i16,
    pub max: i16,
    pub stat_id: &'static str,
    pub effects: &'static [Effect],
}
const AFF: [Affix; 7] = [
    Affix {
        id: "JewelPresenceRadius",
        side: Side::Prefix,
        group: "PresenceRadius",
        pool_family: "PresenceRadius",
        min: 16,
        max: 24,
        stat_id: "presence_area_+%",
        effects: &[Effect::PresenceArea],
    },
    Affix {
        id: "JewelFreezeAmount",
        side: Side::Suffix,
        group: "FreezeDamageIncrease",
        pool_family: "FreezeDamageIncrease",
        min: 12,
        max: 18,
        stat_id: "hit_damage_freeze_multiplier_+%",
        effects: &[Effect::FreezeBuildup],
    },
    Affix {
        id: "JewelEnergyShield",
        side: Side::Prefix,
        group: "EnergyShieldPercent",
        pool_family: "GlobalEnergyShieldPercent",
        min: 12,
        max: 18,
        stat_id: "maximum_energy_shield_+%",
        effects: &[Effect::MaximumEnergyShield],
    },
    Affix {
        id: "JewelCastSpeed",
        side: Side::Suffix,
        group: "IncreasedCastSpeed",
        pool_family: "IncreasedCastSpeed",
        min: 2,
        max: 4,
        stat_id: "base_cast_speed_+%",
        effects: &[Effect::PlayerCastSpeed],
    },
    Affix {
        id: "JewelMinionDamage",
        side: Side::Prefix,
        group: "MinionDamage",
        pool_family: "MinionDamage",
        min: 8,
        max: 12,
        stat_id: "minion_damage_+%",
        effects: &[Effect::MinionDamage],
    },
    Affix {
        id: "JewelMinionAttackandCastSpeed",
        side: Side::Suffix,
        group: "MinionAttackSpeedAndCastSpeed",
        pool_family: "MinionAttackSpeedAndCastSpeed",
        min: 2,
        max: 4,
        stat_id: "minion_attack_and_cast_speed_+%",
        effects: &[Effect::MinionAttackSpeed, Effect::MinionCastSpeed],
    },
    Affix {
        id: "JewelImpaleSurpassingExtract",
        side: Side::Prefix,
        group: "ImpaleSurpassingChanceExtraction",
        pool_family: "ImpaleSurpassingChanceExtraction",
        min: 6,
        max: 10,
        stat_id: "surpassing_chance_%_to_extract_up_to_an_additional_impale_stack",
        effects: &[Effect::SurpassingImpale],
    },
];

/// Original shared modifier families plus the expanded source-checked
/// rules. Per-base membership is verified against the pinned pool.
fn ordinary_affixes(id: &str) -> Option<impl Iterator<Item = &'static Affix>> {
    let (allowed, bit): (&[usize], u8) = match id {
        SAPPHIRE_ID => (&[0, 1, 2, 3, 4, 5], 1),
        "Metadata/Items/Jewels/JewelStr" => (&[0], 2),
        "Metadata/Items/Jewels/JewelDex" => (&[6], 4),
        "Metadata/Items/Jewels/JewelDiamond" => (&[0, 1, 2, 3, 4, 5, 6], 8),
        _ => return None,
    };
    Some(
        allowed
            .iter()
            .map(|&i| &AFF[i])
            .chain(ordinary_extra::affixes(bit)),
    )
}

fn ordinary_line(roll: &Roll) -> Option<String> {
    let n = roll.roll;
    Some(match roll.id.as_str() {
        "JewelPresenceRadius" => format!("{n}% increased Presence Area of Effect"),
        "JewelFreezeAmount" => format!("{n}% increased Freeze Buildup"),
        "JewelEnergyShield" => format!("{n}% increased maximum Energy Shield"),
        "JewelCastSpeed" => format!("{n}% increased Cast Speed"),
        "JewelMinionDamage" => format!("Minions deal {n}% increased Damage"),
        "JewelMinionAttackandCastSpeed" => {
            format!("Minions have {n}% increased Attack and Cast Speed")
        }
        "JewelImpaleSurpassingExtract" => {
            format!("{n}% Surpassing chance to extract an additional Impale")
        }
        _ => return ordinary_extra::line(roll),
    })
}
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum Error {
    Catalog(String),
    Route(super::weapon_sets::Error),
    SocketNotShared(String),
    UnsupportedSocket(String),
    UnsupportedBase(String),
    InvalidDocument,
    Empty,
    TooMany(Side),
    UnknownAffix(String),
    RollRange {
        id: String,
        min: i16,
        max: i16,
        actual: i16,
    },
    ConflictingAffix(String),
    Overlap(String),
    UniqueRolls,
    UniqueLimit,
    Geometry(radius::Error),
}
impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        use Error::*;
        match self {
            Catalog(s) => write!(f, "Unverified jewel catalog: {s}"),
            Route(r) => write!(f, "{r}"),
            SocketNotShared(socket) => {
                write!(f, "Allocated shared passive socket #{socket} is required.")
            }
            UnsupportedSocket(socket) => write!(
                f,
                "Passive #{socket} is not an ordinary supported jewel socket."
            ),
            UnsupportedBase(id) => write!(f, "Unsupported jewel base: {id}."),
            InvalidDocument => write!(f, "Malformed or unsupported native jewel draft schema."),
            Empty => write!(
                f,
                "A Magic or Rare jewel needs at least one audited modifier."
            ),
            TooMany(s) => write!(f, "Too many {} modifiers for this rarity.", s.key()),
            UnknownAffix(id) => write!(f, "Unverified modifier for this jewel base: {id}."),
            RollRange {
                id,
                min,
                max,
                actual,
            } => write!(f, "{id} roll {actual} is outside verified {min}–{max}."),
            ConflictingAffix(id) => {
                write!(f, "Duplicate or overlapping jewel modifier family: {id}.")
            }
            Overlap(id) => write!(
                f,
                "Jewel effects overlap at passive #{id}; their interaction is not verified."
            ),
            Geometry(err) => err.fmt(f),
            UniqueRolls => write!(
                f,
                "Against the Darkness requires exactly two distinct verified Unique rolls."
            ),
            UniqueLimit => write!(f, "Only one of each limited unique jewel can be socketed."),
        }
    }
}
impl std::error::Error for Error {}

/// Owns the graph and socket definitions from the same verified release as
/// the supported affix definitions. Open once (database/file verification is I/O).
pub struct JewelContext {
    graph: WeaponGraph,
    sockets: BTreeSet<String>,
    release: PathBuf,
    geometry: OnceLock<Result<radius::Geometry, Error>>,
}
impl JewelContext {
    pub fn open(release: &Path, class: &str) -> Result<Self, Error> {
        fn data_err(e: impl ToString) -> Error {
            Error::Catalog(e.to_string())
        }
        catalog::verify(release).map_err(data_err)?;
        let mut attested = BTreeSet::new();
        for &(base_id, name, pool_id) in ORDINARY_BASES {
            let base = catalog::exact(release, Module::Bases, base_id)
                .map_err(data_err)?
                .ok_or_else(|| data_err(format!("missing {name} base")))?;
            let detail: Value = serde_json::from_str(&base.detail).map_err(data_err)?;
            if base.id != base_id
                || base.category != "Jewels"
                || detail["state"] != "released"
                || detail["pool"] != pool_id
            {
                return Err(data_err(format!("{name} identity/pool changed")));
            }
            let pool = catalog::pool_candidates(release, base_id, 1).map_err(data_err)?;
            for rule in ordinary_affixes(base_id).expect("known ordinary base") {
                let id = format!("mod:{}", rule.id);
                let mut candidates = pool.iter().filter(|(candidate, _, side, gate)| {
                    candidate == &id && side == rule.side.key() && *gate == 1
                });
                if candidates.next().is_none() || candidates.next().is_some() {
                    return Err(data_err(format!(
                        "missing or ambiguous pool {pool_id} entry {id}"
                    )));
                }
                if !attested.insert(rule.id) {
                    continue;
                }
                let row = catalog::exact(release, rule.side.module(), &id)
                    .map_err(data_err)?
                    .ok_or_else(|| data_err(format!("missing catalog modifier {id}")))?;
                let raw: Value = serde_json::from_str(&row.detail).map_err(data_err)?;
                let expected = [json!(rule.group)];
                if row.id != id
                    || row.category != rule.side.category()
                    || raw["generation"] != rule.side.key()
                    || raw["domain"] != "misc"
                    || raw["itemLevel"].as_u64() != Some(1)
                    || raw["groups"].as_array().map(Vec::as_slice) != Some(expected.as_slice())
                    || !raw["stats"].as_array().is_some_and(|s| {
                        s.len() == 1
                            && s[0]["id"] == rule.stat_id
                            && s[0]["min"].as_i64() == Some(i64::from(rule.min))
                            && s[0]["max"].as_i64() == Some(i64::from(rule.max))
                    })
                {
                    return Err(data_err(format!(
                        "unverified modifier family/stats for {id}"
                    )));
                }
            }
        }
        let tree = catalog::tree(release).map_err(data_err)?;
        let graph = WeaponGraph::new(&tree, class).map_err(Error::Route)?;
        let sockets = tree
            .nodes
            .iter()
            .filter_map(|n| {
                let mut r: Value = serde_json::from_str(&n.raw).ok()?;
                if n.kind != "socket"
                    || r["isJewelSocket"] != true
                    || n.ascendancy.is_some()
                    || flag(&r, "classStartIndex")
                    || !r["out"].is_array()
                    || !r["in"].is_array()
                    || !r["skill"].as_u64().is_some_and(|id| id.to_string() == n.id)
                    || !graph.allows(&n.id, Scope::Shared)
                {
                    return None;
                }
                r.as_object_mut()?.remove("isJewelSocket");
                (!special(&r)).then(|| n.id.clone())
            })
            .collect();
        Ok(Self {
            graph,
            sockets,
            release: release.to_owned(),
            geometry: OnceLock::new(),
        })
    }
    pub fn release(&self) -> &Path {
        &self.release
    }
    pub fn graph(&self) -> &WeaponGraph {
        &self.graph
    }
    pub fn graph_for(&self, raw: Option<&Value>) -> Result<WeaponGraph, Error> {
        raw.map(Jewels::decode)
            .transpose()?
            .unwrap_or_default()
            .verified_graph(self)
    }
    pub fn routes_for(&self, scope: &Value, raw: Option<&Value>) -> Result<WeaponRoutes, Error> {
        self.checked_state(scope, raw).map(|(route, _)| route)
    }
    /// Jointly validate the saved route and jewel ownership against a single
    /// proof. Callers saving or reading the pair need not attest the catalog
    /// and parse the documents a second time.
    pub fn checked_state(
        &self,
        scope: &Value,
        raw: Option<&Value>,
    ) -> Result<(WeaponRoutes, Jewels), Error> {
        let jewels = raw.map(Jewels::decode).transpose()?.unwrap_or_default();
        let graph = jewels.verified_graph(self)?;
        let route = WeaponRoutes::from_json(scope, &graph).map_err(Error::Route)?;
        jewels.validate_owners(self, &route)?;
        Ok((route, jewels))
    }
    /// Only these families change route topology; ordinary jewel callers may
    /// retain the verified cached physical graph.
    pub fn requires_grants(raw: Option<&Value>) -> bool {
        raw.and_then(|v| v["socketed"].as_object())
            .is_some_and(|o| {
                o.values()
                    .any(|j| j["id"].as_str().is_some_and(disconnected::is_family))
            })
    }
    pub fn keystone_choices(&self) -> Result<Vec<(String, String)>, Error> {
        let mut choices = self
            .geometry()?
            .keystones()
            .map(|(id, name)| (id.to_owned(), name.to_owned()))
            .collect::<Vec<_>>();
        choices.sort_by(|a, b| a.1.cmp(&b.1).then(a.0.cmp(&b.0)));
        Ok(choices)
    }
    pub fn allocation_targets(
        &self,
        socket: &str,
        jewel: &Jewel,
    ) -> Result<BTreeSet<String>, Error> {
        let selection = jewel.selection().ok_or(Error::InvalidDocument)?;
        disconnected::verify(&self.release, jewel)?;
        selection.targets(self.geometry()?, socket, jewel.id())
    }
    pub fn is_ordinary_socket(&self, id: &str) -> bool {
        self.sockets.contains(id)
    }
    pub fn affixes_for(&self, id: &str) -> Vec<&'static Affix> {
        if let Some(affixes) = ordinary_affixes(id) {
            affixes.collect()
        } else if id == AGAINST_DARKNESS_ID {
            against_darkness::AFFIXES.iter().collect()
        } else {
            time_lost::affixes(id).into_iter().flatten().collect()
        }
    }

    fn geometry(&self) -> Result<&radius::Geometry, Error> {
        self.geometry
            .get_or_init(|| {
                let tree = catalog::tree_for(&self.release, self.graph.class(), None)
                    .map_err(|e| Error::Catalog(e.to_string()))?;
                radius::Geometry::new(&tree).map_err(Error::Geometry)
            })
            .as_ref()
            .map_err(Clone::clone)
    }

    /// Ordinary jewels affect the wearer once per allocated shared socket,
    /// regardless of adjacent radius nodes. Keep combined minion speed as one
    /// exact line instead of expanding it twice through the display trace.
    pub fn allocated_lines(
        &self,
        raw: Option<&Value>,
        route: &WeaponRoutes,
        active: &BTreeSet<String>,
    ) -> Result<Vec<RadiusLine>, Error> {
        Ok(self.allocated_effects(raw, route, active)?.lines)
    }
    /// Project scaling and additive contributions from one checked jewel
    /// record. Every consumer gets the same active-set radius and factors.
    pub fn allocated_effects(
        &self,
        raw: Option<&Value>,
        route: &WeaponRoutes,
        active: &BTreeSet<String>,
    ) -> Result<RadiusEffects, Error> {
        let Some(raw) = raw else {
            return Ok(RadiusEffects::default());
        };
        let jewels = Jewels::from_json(raw, self, route)?;
        let mut effects = self.radius_lines_checked(&jewels, active)?;
        effects
            .lines
            .extend(Self::ordinary_lines_checked(&jewels, active)?);
        Ok(effects)
    }
    fn ordinary_lines_checked(
        jewels: &Jewels,
        active: &BTreeSet<String>,
    ) -> Result<Vec<RadiusLine>, Error> {
        let mut lines = vec![];
        for (socket, jewel) in jewels.socketed() {
            if let Some(selection) = jewel.selection() {
                if let Some(description) = selection.penalty() {
                    if !active.contains(socket) {
                        return Err(Error::SocketNotShared(socket.clone()));
                    }
                    lines.push(RadiusLine {
                        node: socket.clone(),
                        socket: socket.clone(),
                        description,
                    });
                }
                continue;
            }
            if ordinary_affixes(jewel.id()).is_none() {
                continue;
            }
            if !active.contains(socket) {
                return Err(Error::SocketNotShared(socket.clone()));
            }
            for roll in jewel.mods() {
                let description =
                    ordinary_line(roll).ok_or_else(|| Error::UnknownAffix(roll.id.clone()))?;
                lines.push(RadiusLine {
                    node: socket.clone(),
                    socket: socket.clone(),
                    description,
                });
            }
        }
        Ok(lines)
    }

    /// One authoritative set of exact, source-labeled lines for the active
    /// weapon set. No blanket application to unallocated or attribute nodes.
    pub fn radius_lines(
        &self,
        raw: Option<&Value>,
        route: &WeaponRoutes,
        active: &BTreeSet<String>,
    ) -> Result<Vec<RadiusLine>, Error> {
        let Some(raw) = raw else {
            return Ok(Vec::new());
        };
        let jewels = Jewels::from_json(raw, self, route)?;
        Ok(self.radius_lines_checked(&jewels, active)?.lines)
    }
    fn radius_lines_checked(
        &self,
        jewels: &Jewels,
        active: &BTreeSet<String>,
    ) -> Result<RadiusEffects, Error> {
        let mut effects = RadiusEffects::default();
        let mut checked_nodes = BTreeSet::new();
        for (socket, jewel) in jewels.socketed() {
            let variant = if time_lost::family(jewel.id()).is_some() {
                Variant::Size(time_lost::size(jewel))
            } else if jewel.id() == AGAINST_DARKNESS_ID {
                Variant::Fixed
            } else {
                continue;
            };
            let coverage = self
                .geometry()?
                .coverage_with_leylines(socket, jewel.id(), variant, active.contains("36891"))
                .map_err(Error::Geometry)?;
            for node in coverage.nodes {
                if !active.contains(&node.id)
                    || !matches!(node.kind, NodeKind::Small | NodeKind::Notable)
                {
                    continue;
                }
                if !checked_nodes.insert(node.id.clone()) {
                    return Err(Error::Overlap(node.id));
                }
                let factor = if jewel.id() == AGAINST_DARKNESS_ID {
                    100
                } else {
                    time_lost::factor(jewel, node.kind)
                };
                if factor != 100 {
                    effects.scales.insert(node.id.clone(), factor);
                }
                effects.lines.extend(jewel.mods().iter().filter_map(|m| {
                    let description = if jewel.id() == AGAINST_DARKNESS_ID {
                        against_darkness::line(m, node.kind)
                    } else {
                        // Each added raw modifier is scaled independently, not
                        // the sum of an entire node or an unrelated tooltip.
                        let applied = i32::from(m.roll) * i32::from(factor) / 100;
                        let scaled = Roll {
                            id: m.id.clone(),
                            roll: i16::try_from(applied).ok()?,
                        };
                        if scaled.roll == 0 {
                            return None;
                        }
                        time_lost::line(&scaled, node.kind)
                    }?;
                    Some(RadiusLine {
                        node: node.id.clone(),
                        socket: socket.clone(),
                        description,
                    })
                }));
            }
        }
        Ok(effects)
    }
}
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Roll {
    pub id: String,
    pub roll: i16,
}
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Jewel {
    id: String,
    rarity: Rarity,
    mods: Vec<Roll>,
    disconnected: Option<DisconnectedSelection>,
}
impl Jewel {
    pub fn new(id: &str, rarity: Rarity, mut mods: Vec<Roll>) -> Result<Self, Error> {
        mods.sort_by(|a, b| a.id.cmp(&b.id));
        let j = Self {
            id: id.into(),
            rarity,
            mods,
            disconnected: None,
        };
        j.validate()?;
        Ok(j)
    }
    pub fn disconnected(id: &str, selection: DisconnectedSelection) -> Result<Self, Error> {
        let j = Self {
            id: id.into(),
            rarity: Rarity::Unique,
            mods: vec![],
            disconnected: Some(selection),
        };
        j.validate()?;
        Ok(j)
    }
    pub fn from_json(j: &Value) -> Result<Self, Error> {
        let id = j["id"].as_str().ok_or(Error::InvalidDocument)?;
        let obj = j.as_object().ok_or(Error::InvalidDocument)?;
        if disconnected::is_family(id) {
            if obj.len() != 4
                || j["rarity"] != "Unique"
                || !j["mods"].as_array().is_some_and(Vec::is_empty)
            {
                return Err(Error::InvalidDocument);
            }
            return Self::disconnected(id, DisconnectedSelection::from_json(id, &j["variant"])?);
        }
        if obj.len() != 3 {
            return Err(Error::InvalidDocument);
        }
        let rarity = match j["rarity"].as_str() {
            Some("Magic") => Rarity::Magic,
            Some("Rare") => Rarity::Rare,
            Some("Unique") if id == AGAINST_DARKNESS_ID => Rarity::Unique,
            _ => return Err(Error::InvalidDocument),
        };
        let raw = j["mods"]
            .as_array()
            .filter(|a| a.len() <= 4)
            .ok_or(Error::InvalidDocument)?;
        let mut m = Vec::new();
        for row in raw {
            if !row.as_object().is_some_and(|o| o.len() == 2) {
                return Err(Error::InvalidDocument);
            }
            let id = row["id"]
                .as_str()
                .filter(|s| s.len() <= 96)
                .ok_or(Error::InvalidDocument)?;
            let roll = row["roll"]
                .as_i64()
                .and_then(|n| i16::try_from(n).ok())
                .ok_or(Error::InvalidDocument)?;
            m.push(Roll {
                id: id.into(),
                roll,
            });
        }
        Jewel::new(id, rarity, m)
    }
    pub fn selection(&self) -> Option<&DisconnectedSelection> {
        self.disconnected.as_ref()
    }
    pub fn id(&self) -> &str {
        &self.id
    }
    pub fn rarity(&self) -> Rarity {
        self.rarity
    }
    pub fn mods(&self) -> &[Roll] {
        &self.mods
    }
    fn validate(&self) -> Result<(), Error> {
        if let Some(selection) = &self.disconnected {
            if self.rarity != Rarity::Unique || !self.mods.is_empty() {
                return Err(Error::InvalidDocument);
            }
            return selection.validate(&self.id);
        }
        let unique = self.id == AGAINST_DARKNESS_ID;
        if unique != (self.rarity == Rarity::Unique) || (unique && self.mods.len() != 2) {
            return Err(Error::UniqueRolls);
        }
        if ordinary_affixes(&self.id).is_none() && !unique && time_lost::family(&self.id).is_none()
        {
            return Err(Error::UnsupportedBase(self.id.clone()));
        }
        if self.mods.is_empty() {
            return Err(Error::Empty);
        }
        let mut sides = [0; 3];
        let mut groups = BTreeSet::new();
        let mut families = BTreeSet::new();
        for m in &self.mods {
            let rule = if let Some(mut affixes) = ordinary_affixes(&self.id) {
                affixes.find(|r| r.id == m.id)
            } else if unique {
                against_darkness::AFFIXES.iter().find(|r| r.id == m.id)
            } else {
                time_lost::affixes(&self.id).and_then(|mut rules| rules.find(|r| r.id == m.id))
            };
            let Some(rule) = rule else {
                return Err(Error::UnknownAffix(m.id.clone()));
            };
            if !(rule.min..=rule.max).contains(&m.roll) {
                return Err(Error::RollRange {
                    id: m.id.clone(),
                    min: rule.min,
                    max: rule.max,
                    actual: m.roll,
                });
            }
            if !groups.insert(rule.group) || !families.insert(rule.pool_family) {
                return Err(Error::ConflictingAffix(m.id.clone()));
            }
            sides[rule.side.idx()] += 1;
            if sides[rule.side.idx()] > self.rarity.cap() {
                return Err(Error::TooMany(rule.side));
            }
        }
        Ok(())
    }
}
pub fn radius_affix_title(id: &str) -> Option<&'static str> {
    time_lost::title(id)
        .or_else(|| against_darkness::title(id))
        .or_else(|| ordinary_extra::title(id))
}

pub fn radius_affix_roll_is_percent(id: &str) -> Option<bool> {
    time_lost::roll_is_percent(id).or_else(|| {
        against_darkness::AFFIXES
            .iter()
            .find(|a| a.id == id)
            .map(|a| {
                !matches!(
                    a.stat_id,
                    "base_maximum_life" | "base_maximum_mana" | "base_spirit"
                )
            })
    })
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct RadiusLine {
    pub node: String,
    pub socket: String,
    pub description: String,
}

#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct RadiusEffects {
    pub lines: Vec<RadiusLine>,
    /// Effective percentage per existing physical passive in the active set.
    pub scales: BTreeMap<String, u16>,
}

#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct Jewels {
    socketed: BTreeMap<String, Jewel>,
}
impl Jewels {
    pub fn socketed(&self) -> &BTreeMap<String, Jewel> {
        &self.socketed
    }
    pub fn validate(&self, ctx: &JewelContext, route: &WeaponRoutes) -> Result<(), Error> {
        let graph = self.verified_graph(ctx)?;
        route.validate(&graph).map_err(Error::Route)?;
        self.validate_owners(ctx, route)
    }
    fn validate_owners(&self, ctx: &JewelContext, route: &WeaponRoutes) -> Result<(), Error> {
        for id in self.socketed.keys() {
            if !ctx.is_ordinary_socket(id) {
                return Err(Error::UnsupportedSocket(id.clone()));
            }
            if !route.allocated(Scope::Shared).contains(id) {
                return Err(Error::SocketNotShared(id.clone()));
            }
        }
        Ok(())
    }
    fn verified_graph(&self, ctx: &JewelContext) -> Result<WeaponGraph, Error> {
        let mut graph = ctx.graph.clone();
        let mut unique_seen = BTreeSet::new();
        for (socket, jewel) in &self.socketed {
            if !ctx.is_ordinary_socket(socket) {
                return Err(Error::UnsupportedSocket(socket.clone()));
            }
            jewel.validate()?;
            if jewel.rarity == Rarity::Unique && !unique_seen.insert(jewel.id()) {
                return Err(Error::UniqueLimit);
            }
            if time_lost::family(jewel.id()).is_some() {
                time_lost::verify(&ctx.release, jewel)?;
            } else if jewel.id() == AGAINST_DARKNESS_ID {
                against_darkness::verify(&ctx.release, jewel)?;
            } else if let Some(selection) = jewel.selection() {
                disconnected::verify(&ctx.release, jewel)?;
                graph.add_grant(
                    socket,
                    selection.targets(ctx.geometry()?, socket, jewel.id())?,
                );
            }
        }
        Ok(graph)
    }
    pub fn equip(
        &self,
        socket: &str,
        jewel: Option<Jewel>,
        ctx: &JewelContext,
        route: &WeaponRoutes,
    ) -> Result<Self, Error> {
        let mut s = self.clone();
        if let Some(j) = jewel {
            s.socketed.insert(socket.into(), j);
        } else {
            s.socketed.remove(socket);
        }
        s.validate(ctx, route)?;
        Ok(s)
    }
    /// Explicit refund cleanup; no silent preservation of ghost effect.
    /// Returned IDs identify removed jewel records for a UI notice or Undo.
    pub fn reconcile(
        &self,
        ctx: &JewelContext,
        route: &WeaponRoutes,
    ) -> Result<(Self, Vec<String>), Error> {
        let mut s = self.clone();
        let mut removed = Vec::new();
        s.socketed.retain(|id, _| {
            let keep = ctx.is_ordinary_socket(id) && route.allocated(Scope::Shared).contains(id);
            if !keep {
                removed.push(id.clone());
            }
            keep
        });
        s.validate(ctx, route)?;
        Ok((s, removed))
    }
    pub fn to_json(&self) -> Value {
        let socketed=self.socketed.iter().map(|(id,j)|
            {
                let mut value=json!({"id":j.id,"rarity":j.rarity.key(),
                "mods":j.mods.iter().map(|r|json!({"id":r.id,"roll":r.roll})).collect::<Vec<_>>() });
                if let Some(selection)=&j.disconnected {value["variant"]=selection.to_json();}
                (id.clone(),value)
            })
            .collect::<BTreeMap<_,_>>();
        json!({"schema":1,"catalog":catalog::DATASET,"socketed":socketed})
    }
    pub fn from_json(v: &Value, ctx: &JewelContext, route: &WeaponRoutes) -> Result<Self, Error> {
        let state = Self::decode(v)?;
        state.validate(ctx, route)?;
        Ok(state)
    }
    fn decode(v: &Value) -> Result<Self, Error> {
        if !v.as_object().is_some_and(|o| o.len() == 3)
            || v["schema"].as_u64() != Some(1)
            || v["catalog"] != catalog::DATASET
        {
            return Err(Error::InvalidDocument);
        }
        let raw = v["socketed"]
            .as_object()
            .filter(|o| o.len() <= usize::from(MAX_BUDGET))
            .ok_or(Error::InvalidDocument)?;
        let mut socketed = BTreeMap::new();
        for (socket, j) in raw {
            if socket.len() > 10
                || !socket
                    .parse::<u32>()
                    .is_ok_and(|n| n.to_string() == *socket)
            {
                return Err(Error::InvalidDocument);
            }
            socketed.insert(socket.clone(), Jewel::from_json(j)?);
        }
        Ok(Self { socketed })
    }
}

#[cfg(test)]
mod tests {
    use super::super::weapon_sets::{Budget, Set};
    use super::*;
    fn roll(id: &str, n: i16) -> Roll {
        Roll {
            id: id.into(),
            roll: n,
        }
    }
    fn path(ctx: &JewelContext) -> WeaponRoutes {
        let v = json!({"schema":1,"class":"Witch","sharedPool":15,"perSetCap":1,
            "shared":["44871","56216","9485","60685","1826","39037","57710","40783","15358","10320","14548","3443","55180","28544"],
            "set1":["53975"],"set2":["30346"]});
        WeaponRoutes::from_json(&v, ctx.graph()).unwrap()
    }
    #[test]
    fn exact_disconnects_never_propagate_and_removal_requires_refund() {
        let ctx = JewelContext::open(&catalog::default_release(), "Witch").unwrap();
        let base = path(&ctx)
            .set_budget(
                Budget {
                    shared_pool: 20,
                    per_set_cap: 3,
                },
                ctx.graph(),
            )
            .unwrap();
        for (family, selection, target, outside) in [
            (
                FROM_NOTHING,
                DisconnectedSelection::Keystone("45202".into()),
                "47420",
                "11048",
            ),
            (
                CONTROLLED,
                DisconnectedSelection::Ring {
                    index: 4,
                    elemental_resistance: -15,
                },
                "18913",
                "12419",
            ),
        ] {
            let item = Jewel::disconnected(family, selection).unwrap();
            let candidates = ctx.allocation_targets("28544", &item).unwrap();
            assert!(candidates.contains(target));
            assert!(!candidates.contains(outside));
            assert!(!candidates.contains("28544"));
            assert!(!candidates.contains("45202"));
            assert!(base.assign(target, Some(Scope::Set1), ctx.graph()).is_err());
            let saved = Jewels::default()
                .equip("28544", Some(item), &ctx, &base)
                .unwrap();
            let doc = saved.to_json();
            let graph = ctx.graph_for(Some(&doc)).unwrap();
            let one = base.assign(target, Some(Scope::Set1), &graph).unwrap();
            assert_eq!(one.active(Set::I).len(), base.active(Set::I).len() + 1);
            assert!(!one.active(Set::II).contains(target));
            assert!(
                base.assign(outside, Some(Scope::Set1), ctx.graph())
                    .is_err()
            );
            assert!(
                one.assign(outside, Some(Scope::Set1), &graph).is_err(),
                "{family} cannot propagate"
            );
            if family == CONTROLLED {
                // Node 34520 physically touches existing #14548. When both
                // it and Madness in the Bones are allocated the latter no
                // longer depends on the ring; removing the jewel is legal.
                let connected = base
                    .assign("34520", Some(Scope::Set1), &graph)
                    .unwrap()
                    .assign("23738", Some(Scope::Set1), &graph)
                    .unwrap();
                assert!(saved.equip("28544", None, &ctx, &connected).is_ok());
            }

            assert!(one.assign("28544", None, &graph).is_err());
            assert!(saved.equip("28544", None, &ctx, &one).is_err());
            assert_eq!(ctx.routes_for(&one.to_json(), Some(&doc)).unwrap(), one);
            let two = one.assign(target, Some(Scope::Set2), &graph).unwrap();
            assert!(!two.active(Set::I).contains(target));
            assert!(two.active(Set::II).contains(target));
            let shared = two.assign(target, Some(Scope::Shared), &graph).unwrap();
            assert!(shared.active(Set::I).contains(target));
            assert!(shared.active(Set::II).contains(target));
            let lines = ctx
                .allocated_lines(
                    Some(&doc),
                    &shared,
                    &shared
                        .active(Set::I)
                        .into_iter()
                        .map(str::to_owned)
                        .collect(),
                )
                .unwrap();
            if family == CONTROLLED {
                assert_eq!(
                    lines,
                    vec![RadiusLine {
                        node: "28544".into(),
                        socket: "28544".into(),
                        description: "-15% to all Elemental Resistances".into()
                    }]
                );
            } else {
                assert!(lines.is_empty());
            }
            let restored = shared.assign(target, None, &graph).unwrap();
            assert!(saved.equip("28544", None, &ctx, &restored).is_ok());
            let mut bad = doc.clone();
            bad["socketed"]["28544"]["variant"] = if family == CONTROLLED {
                json!({"ring":9,"elemental_resistance":-15})
            } else {
                json!({"keystone":"999999"})
            };
            assert!(ctx.graph_for(Some(&bad)).is_err());
        }
    }

    #[test]
    fn exact_against_the_darkness_has_distinct_current_rolls_and_notable_scope() {
        let ctx = JewelContext::open(&catalog::default_release(), "Witch").unwrap();
        let routes = path(&ctx)
            .assign("30346", None, ctx.graph())
            .unwrap()
            .assign("41905", Some(Scope::Set2), ctx.graph())
            .unwrap();
        let spirit = roll("UniqueJewelRadiusSpirit", 8);
        let life = roll("UniqueJewelRadiusIncreasedLife", 8);
        let jewel = Jewel::new(
            AGAINST_DARKNESS_ID,
            Rarity::Unique,
            vec![life, spirit.clone()],
        )
        .unwrap();
        let saved = Jewels::default()
            .equip("28544", Some(jewel), &ctx, &routes)
            .unwrap();
        let as_json = saved.to_json();
        assert_eq!(Jewels::from_json(&as_json, &ctx, &routes).unwrap(), saved);
        let for_set = |set| {
            let active = routes.active(set).into_iter().map(str::to_owned).collect();
            ctx.radius_lines(Some(&as_json), &routes, &active).unwrap()
        };
        let one = for_set(Set::I);
        let two = for_set(Set::II);
        assert!(one.iter().all(|l| l.socket == "28544"));
        assert!(!one.iter().any(|l| l.node == "41905"));
        assert_eq!(
            two.iter().find(|l| l.node == "41905").unwrap().description,
            "+8 to Spirit"
        );
        assert!(two.iter().any(|l| l.description == "+8 to maximum Life"));
        assert!(
            Jewel::new(
                AGAINST_DARKNESS_ID,
                Rarity::Unique,
                vec![spirit.clone(), spirit]
            )
            .is_err()
        );
        assert!(
            Jewel::new(
                AGAINST_DARKNESS_ID,
                Rarity::Unique,
                vec![
                    roll("UniqueJewelRadiusLife", 1),
                    roll("UniqueJewelRadiusSpirit", 8),
                ]
            )
            .is_err()
        );
    }

    #[test]
    fn exact_all_additive_radius_identities_and_signed_roll_roundtrip() {
        let ctx = JewelContext::open(&catalog::default_release(), "Witch").unwrap();
        let routes = path(&ctx)
            .assign("30346", None, ctx.graph())
            .unwrap()
            .assign("41905", Some(Scope::Set2), ctx.graph())
            .unwrap();
        let all: BTreeSet<_> = radius::FAMILIES
            .iter()
            .take(4)
            .flat_map(|f| ctx.affixes_for(f.id).into_iter().map(|r| r.id))
            .collect();
        assert_eq!(
            all.len(),
            158,
            "154 additive rolls plus two geometry modifiers and two scaling modifiers"
        );
        for id in [
            "JewelRadiusLargeSize",
            "JewelRadiusSmallNodeEffect",
            "JewelRadiusNotableEffectNew",
        ] {
            assert!(all.contains(id));
        }
        let base = radius::FAMILIES[3].id;
        assert!(
            Jewel::new(
                base,
                Rarity::Rare,
                vec![
                    Roll {
                        id: "JewelRadiusLargeSize".into(),
                        roll: 300
                    },
                    Roll {
                        id: "JewelRadiusMediumSize".into(),
                        roll: 150
                    },
                ]
            )
            .is_err(),
            "two radius size modifiers cannot coexist"
        );
        let key = "JewelRadiusSlowEffectOnSelf";
        let item =
            Jewel::from_json(&json!({"id":base,"rarity":"Magic","mods":[{"id":key,"roll":-5}]}))
                .unwrap();
        let saved = Jewels::default()
            .equip("28544", Some(item), &ctx, &routes)
            .unwrap();
        let as_json = saved.to_json();
        assert_eq!(as_json["socketed"]["28544"]["mods"][0]["roll"], -5);
        assert_eq!(Jewels::from_json(&as_json, &ctx, &routes).unwrap(), saved);
        let active = routes
            .active(Set::II)
            .into_iter()
            .map(str::to_owned)
            .collect();
        let stats = ctx
            .allocated_lines(Some(&as_json), &routes, &active)
            .unwrap();
        assert!(stats.iter().any(|r| r.node == "41905"
            && r.description == "5% reduced Slowing Potency of Debuffs on You"));
        for bad in [-6, -1, 0, 5, 32768, -32769] {
            assert!(
                Jewel::from_json(
                    &json!({"id":base,"rarity":"Magic","mods":[{"id":key,"roll":bad}]})
                )
                .is_err()
            );
        }
        assert!(Jewel::from_json(&json!({"id":SAPPHIRE_ID,"rarity":"Magic","mods":[{"id":"JewelEnergyShield","roll":-12}]})).is_err());
        assert_eq!(
            radius_affix_roll_is_percent("JewelRadiusMaximumRage"),
            Some(false)
        );
        assert_eq!(
            radius_affix_roll_is_percent("JewelRadiusCriticalDamage"),
            Some(true)
        );
    }

    #[test]
    fn medium_time_lost_roll_is_checked_in_each_exact_pool() {
        let ctx = JewelContext::open(&catalog::default_release(), "Witch").unwrap();
        let routes = path(&ctx);
        for (i, chosen) in [
            roll("JewelRadiusPhysicalDamage", 1),
            roll("JewelRadiusAttackSpeed", 2),
            roll("JewelRadiusEnergyShield", 3),
            roll("JewelRadiusCastSpeed", 2),
        ]
        .into_iter()
        .enumerate()
        {
            let base = radius::FAMILIES[i].id;
            let jewel = Jewel::new(
                base,
                Rarity::Rare,
                vec![chosen, roll("JewelRadiusMediumSize", 150)],
            )
            .unwrap();
            let saved = Jewels::default()
                .equip("28544", Some(jewel), &ctx, &routes)
                .unwrap();
            assert_eq!(
                Jewels::from_json(&saved.to_json(), &ctx, &routes).unwrap(),
                saved
            );
        }
        let ruby = radius::FAMILIES[0].id;
        assert!(Jewel::new(ruby, Rarity::Rare, vec![roll("JewelRadiusCastSpeed", 2)]).is_err());
    }

    #[test]
    fn ordinary_jewel_pool_and_single_shared_owner_are_exact() {
        let ctx = JewelContext::open(&catalog::default_release(), "Witch").unwrap();
        let routes = path(&ctx);
        let impale = roll("JewelImpaleSurpassingExtract", 10);
        let emerald = ORDINARY_BASES[2].0;
        let ruby = ORDINARY_BASES[1].0;
        let diamond = ORDINARY_BASES[3].0;
        for forbidden in [SAPPHIRE_ID, ruby] {
            assert!(Jewel::new(forbidden, Rarity::Magic, vec![impale.clone()]).is_err());
        }
        let speed = roll("JewelMinionAttackandCastSpeed", 4);
        assert!(Jewel::new(emerald, Rarity::Magic, vec![speed.clone()]).is_err());
        let x = Jewel::new(diamond, Rarity::Rare, vec![impale, speed]).unwrap();
        let saved = Jewels::default()
            .equip("28544", Some(x), &ctx, &routes)
            .unwrap();
        for set in [Set::I, Set::II] {
            let active = routes.active(set).into_iter().map(str::to_owned).collect();
            let lines = ctx
                .allocated_lines(Some(&saved.to_json()), &routes, &active)
                .unwrap();
            assert_eq!(lines.len(), 2);
            assert!(
                lines
                    .iter()
                    .all(|l| l.node == "28544" && l.socket == "28544")
            );
            assert!(
                lines
                    .iter()
                    .any(|l| l.description
                        == "10% Surpassing chance to extract an additional Impale")
            );
            assert!(
                lines
                    .iter()
                    .any(|l| l.description == "Minions have 4% increased Attack and Cast Speed")
            );
        }
        assert!(
            ctx.allocated_lines(Some(&saved.to_json()), &routes, &BTreeSet::new())
                .is_err()
        );
    }

    #[test]
    fn actual_sapphire_pool_witch_shared_socket_and_refund_fail_closed() {
        let ctx = JewelContext::open(&catalog::default_release(), "Witch").unwrap();
        assert!(ctx.affixes_for(SAPPHIRE_ID).len() > 6);
        for id in [
            "JewelPresenceRadius",
            "JewelFreezeAmount",
            "JewelEnergyShield",
            "JewelCastSpeed",
            "JewelMinionDamage",
            "JewelMinionAttackandCastSpeed",
        ] {
            assert!(ctx.affixes_for(SAPPHIRE_ID).iter().any(|r| r.id == id));
        }
        assert!(ctx.is_ordinary_socket("28544"));
        assert!(!ctx.is_ordinary_socket("53975"));
        let route = path(&ctx);
        assert!(route.active(Set::I).contains("28544"));
        assert!(route.active(Set::II).contains("28544"));
        let mods = vec![
            roll("JewelPresenceRadius", 24),
            roll("JewelEnergyShield", 18),
            roll("JewelFreezeAmount", 18),
            roll("JewelCastSpeed", 4),
        ];
        let j = Jewel::new(SAPPHIRE_ID, Rarity::Rare, mods.clone()).unwrap();
        let s = Jewels::default()
            .equip("28544", Some(j.clone()), &ctx, &route)
            .unwrap();
        let active = route
            .active(Set::I)
            .into_iter()
            .map(str::to_owned)
            .collect();
        let lines = ctx
            .allocated_lines(Some(&s.to_json()), &route, &active)
            .unwrap();
        assert_eq!(lines.len(), 4);
        assert!(
            lines
                .iter()
                .all(|l| l.node == "28544" && l.socket == "28544")
        );
        for exact in [
            "24% increased Presence Area of Effect",
            "18% increased maximum Energy Shield",
            "18% increased Freeze Buildup",
            "4% increased Cast Speed",
        ] {
            assert!(lines.iter().any(|l| l.description == exact));
        }
        let reversed =
            Jewel::new(SAPPHIRE_ID, Rarity::Rare, mods.into_iter().rev().collect()).unwrap();
        assert_eq!(j, reversed);
        assert_eq!(Jewels::from_json(&s.to_json(), &ctx, &route).unwrap(), s);
        let mut tampered = s.to_json();
        tampered["socketed"]["28544"]["corrupted"] = json!(true);
        assert_eq!(
            Jewels::from_json(&tampered, &ctx, &route),
            Err(Error::InvalidDocument)
        );
        let mut tampered = s.to_json();
        tampered["socketed"]["28544"]["rarity"] = json!("Unique");
        assert_eq!(
            Jewels::from_json(&tampered, &ctx, &route),
            Err(Error::InvalidDocument)
        );
        let mut tampered = s.to_json();
        tampered["catalog"] = json!("different-unverified-release");
        assert_eq!(
            Jewels::from_json(&tampered, &ctx, &route),
            Err(Error::InvalidDocument)
        );
        let reduced = route.assign("28544", None, ctx.graph()).unwrap();
        assert_eq!(
            ctx.allocated_lines(Some(&s.to_json()), &reduced, &active),
            Err(Error::SocketNotShared("28544".into()))
        );
        assert_eq!(
            Jewels::from_json(&s.to_json(), &ctx, &reduced),
            Err(Error::SocketNotShared("28544".into()))
        );
        assert_eq!(
            route.assign("28544", Some(Scope::Set1), ctx.graph()),
            Err(super::super::weapon_sets::Error::SharedOnly("28544".into()))
        );
        let (reconciled, removed) = s.reconcile(&ctx, &reduced).unwrap();
        assert_eq!(removed, ["28544"]);
        assert!(
            ctx.allocated_lines(Some(&reconciled.to_json()), &reduced, &active)
                .unwrap()
                .is_empty()
        );
        let empty_route = WeaponRoutes::new(
            ctx.graph(),
            Budget {
                shared_pool: 15,
                per_set_cap: 1,
            },
        )
        .unwrap();
        assert_eq!(
            Jewels::default().equip("28544", Some(j.clone()), &ctx, &empty_route),
            Err(Error::SocketNotShared("28544".into()))
        );
        assert_eq!(
            Jewels::default().equip("53975", Some(j), &ctx, &route),
            Err(Error::UnsupportedSocket("53975".into()))
        );
        let alt = Jewel::new(
            SAPPHIRE_ID,
            Rarity::Magic,
            vec![
                roll("JewelMinionDamage", 8),
                roll("JewelMinionAttackandCastSpeed", 2),
            ],
        )
        .unwrap();
        let saved = s.equip("28544", Some(alt), &ctx, &route).unwrap();
        let lines = ctx
            .allocated_lines(Some(&saved.to_json()), &route, &active)
            .unwrap();
        assert_eq!(lines.len(), 2);
        assert!(
            lines
                .iter()
                .any(|l| l.description == "Minions deal 8% increased Damage")
        );
        assert_eq!(
            lines
                .iter()
                .filter(|l| l.description == "Minions have 2% increased Attack and Cast Speed")
                .count(),
            1
        );
    }
    #[test]
    fn invalid_roll_family_rarity_and_type_are_rejected() {
        fn make(rarity: Rarity, mods: Vec<Roll>) -> Result<Jewel, Error> {
            Jewel::new(SAPPHIRE_ID, rarity, mods)
        }
        assert_eq!(
            make(
                Rarity::Rare,
                vec![roll("JewelCastSpeed", 2), roll("JewelCastSpeed", 4)]
            ),
            Err(Error::ConflictingAffix("JewelCastSpeed".into()))
        );
        assert_eq!(
            make(
                Rarity::Rare,
                vec![
                    roll("JewelPresenceRadius", 16),
                    roll("JewelEnergyShield", 12),
                    roll("JewelMinionDamage", 8)
                ]
            ),
            Err(Error::TooMany(Side::Prefix))
        );
        assert_eq!(
            make(
                Rarity::Magic,
                vec![roll("JewelCastSpeed", 2), roll("JewelFreezeAmount", 12)]
            ),
            Err(Error::TooMany(Side::Suffix))
        );
        assert_eq!(
            make(Rarity::Rare, vec![roll("JewelMinionAttackandCastSpeed", 5)]),
            Err(Error::RollRange {
                id: "JewelMinionAttackandCastSpeed".into(),
                min: 2,
                max: 4,
                actual: 5
            })
        );
        assert_eq!(
            make(Rarity::Rare, vec![roll("EnergyShieldJewel", 17)]),
            Err(Error::UnknownAffix("EnergyShieldJewel".into()))
        );
        assert_eq!(
            Jewel::new(
                "Metadata/Items/Jewels/JewelDex",
                Rarity::Magic,
                vec![roll("JewelFreezeAmount", 12)]
            ),
            Err(Error::UnknownAffix("JewelFreezeAmount".into()))
        );
    }
}
