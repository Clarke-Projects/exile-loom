//! Strict native Sapphire support for six audited pool-401 modifiers.
//! No character conversion, unique/corruption/cluster behavior or radius effects.
//! Backup schema 1: `{"schema":1,"catalog":"<pinned release>","socketed":{`
//! `"<numeric node ID>":{"id":"Metadata/Items/Jewels/JewelInt",`
//! `"rarity":"Rare","mods":[{"id":"JewelPresenceRadius","roll":24}]}}}`.
//! A route refund/repoint refuses old effects until the caller explicitly
//! reconciles or restores the previous route with Undo.
use super::weapon_sets::{Scope, WeaponGraph, WeaponRoutes};
use super::{MAX_BUDGET, flag, special};
use catalog::Module;
use serde_json::{Value, json};
use std::collections::{BTreeMap, BTreeSet};
use std::{fmt, path::Path};

pub const SAPPHIRE_ID: &str = "Metadata/Items/Jewels/JewelInt";
pub const SAPPHIRE_POOL: &str = "401";
#[derive(Clone, Copy, Debug, Eq, PartialEq, Ord, PartialOrd)]
pub enum Effect {
    PresenceArea,
    FreezeBuildup,
    MaximumEnergyShield,
    PlayerCastSpeed,
    MinionDamage,
    MinionAttackSpeed,
    MinionCastSpeed,
}
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Side {
    Prefix,
    Suffix,
}
impl Side {
    fn key(self) -> &'static str {
        match self {
            Self::Prefix => "prefix",
            Self::Suffix => "suffix",
        }
    }
    fn idx(self) -> usize {
        match self {
            Self::Prefix => 0,
            Self::Suffix => 1,
        }
    }
    fn module(self) -> Module {
        match self {
            Self::Prefix => Module::Prefixes,
            Self::Suffix => Module::Suffixes,
        }
    }
    fn category(self) -> &'static str {
        match self {
            Self::Prefix => "Prefix",
            Self::Suffix => "Suffix",
        }
    }
}
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Rarity {
    Magic,
    Rare,
}
impl Rarity {
    fn key(self) -> &'static str {
        match self {
            Self::Magic => "Magic",
            Self::Rare => "Rare",
        }
    }
    fn cap(self) -> usize {
        match self {
            Self::Magic => 1,
            Self::Rare => 2,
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
    pub min: u16,
    pub max: u16,
    pub stat_id: &'static str,
    pub effects: &'static [Effect],
}
const AFF: [Affix; 6] = [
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
];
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
        min: u16,
        max: u16,
        actual: u16,
    },
    ConflictingAffix(String),
}
impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        use Error::*;
        match self {
            Catalog(s) => write!(f, "Unverified Sapphire catalog: {s}"),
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
                "A Magic or Rare Sapphire needs at least one audited modifier."
            ),
            TooMany(s) => write!(f, "Too many {} modifiers for this rarity.", s.key()),
            UnknownAffix(id) => write!(f, "Unverified Sapphire pool-401 modifier: {id}."),
            RollRange {
                id,
                min,
                max,
                actual,
            } => write!(f, "{id} roll {actual} is outside verified {min}–{max}."),
            ConflictingAffix(id) => write!(
                f,
                "Duplicate or overlapping Sapphire modifier family: {id}."
            ),
        }
    }
}
impl std::error::Error for Error {}

/// Owns the graph and socket definitions from the same verified release as
/// the six affix definitions. Open once (database/file verification is I/O).
pub struct JewelContext {
    graph: WeaponGraph,
    sockets: BTreeSet<String>,
}
impl JewelContext {
    pub fn open(release: &Path, class: &str) -> Result<Self, Error> {
        fn data_err(e: impl ToString) -> Error {
            Error::Catalog(e.to_string())
        }
        catalog::verify(release).map_err(data_err)?;
        let base = catalog::exact(release, Module::Bases, SAPPHIRE_ID)
            .map_err(data_err)?
            .ok_or_else(|| data_err("missing Sapphire base"))?;
        let detail: Value = serde_json::from_str(&base.detail).map_err(data_err)?;
        if base.id != SAPPHIRE_ID
            || base.category != "Jewels"
            || detail["state"] != "released"
            || detail["pool"] != SAPPHIRE_POOL
        {
            return Err(data_err("Sapphire base identity/pool changed"));
        }
        let pool = catalog::pool_candidates(release, SAPPHIRE_ID, 1).map_err(data_err)?;
        for rule in &AFF {
            let id = format!("mod:{}", rule.id);
            let mut candidates = pool.iter().filter(|(candidate, _, side, gate)| {
                candidate == &id && side == rule.side.key() && *gate == 1
            });
            if candidates.next().is_none() || candidates.next().is_some() {
                return Err(data_err(format!(
                    "missing or ambiguous pool-401 entry {id}"
                )));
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
                        && s[0]["min"].as_u64() == Some(u64::from(rule.min))
                        && s[0]["max"].as_u64() == Some(u64::from(rule.max))
                })
            {
                return Err(data_err(format!(
                    "unverified modifier family/stats for {id}"
                )));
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
        Ok(Self { graph, sockets })
    }
    pub fn graph(&self) -> &WeaponGraph {
        &self.graph
    }
    pub fn is_ordinary_socket(&self, id: &str) -> bool {
        self.sockets.contains(id)
    }
    pub fn affixes(&self) -> &'static [Affix] {
        &AFF
    }
}
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Roll {
    pub id: String,
    pub roll: u16,
}
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Jewel {
    id: String,
    rarity: Rarity,
    mods: Vec<Roll>,
}
impl Jewel {
    pub fn new(id: &str, rarity: Rarity, mut mods: Vec<Roll>) -> Result<Self, Error> {
        mods.sort_by(|a, b| a.id.cmp(&b.id));
        let j = Self {
            id: id.into(),
            rarity,
            mods,
        };
        j.validate()?;
        Ok(j)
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
        if self.id != SAPPHIRE_ID {
            return Err(Error::UnsupportedBase(self.id.clone()));
        }
        if self.mods.is_empty() {
            return Err(Error::Empty);
        }
        let mut sides = [0; 2];
        let mut groups = BTreeSet::new();
        let mut families = BTreeSet::new();
        for m in &self.mods {
            let Some(rule) = AFF.iter().find(|r| r.id == m.id) else {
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
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct Jewels {
    socketed: BTreeMap<String, Jewel>,
}
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Trace {
    pub socket: String,
    pub jewel_id: String,
    pub affix_id: &'static str,
    pub catalog_mod_id: String,
    pub raw_stat_id: &'static str,
    pub effect: Effect,
    /// Increased percentage points, never a final derived stat or flat amount.
    pub increased_pct: u16,
}
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct Effects {
    pub increased_pct: BTreeMap<Effect, u32>,
    pub traces: Vec<Trace>,
}
impl Jewels {
    pub fn socketed(&self) -> &BTreeMap<String, Jewel> {
        &self.socketed
    }
    pub fn validate(&self, ctx: &JewelContext, route: &WeaponRoutes) -> Result<(), Error> {
        route.validate(&ctx.graph).map_err(Error::Route)?;
        for (id, jewel) in &self.socketed {
            if !ctx.is_ordinary_socket(id) {
                return Err(Error::UnsupportedSocket(id.clone()));
            }
            if !route.allocated(Scope::Shared).contains(id) {
                return Err(Error::SocketNotShared(id.clone()));
            }
            jewel.validate()?;
        }
        Ok(())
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
        route.validate(&ctx.graph).map_err(Error::Route)?;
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
    pub fn effects(&self, ctx: &JewelContext, route: &WeaponRoutes) -> Result<Effects, Error> {
        self.validate(ctx, route)?;
        let mut out = Effects::default();
        for (socket, j) in &self.socketed {
            for m in &j.mods {
                let rule = AFF
                    .iter()
                    .find(|r| r.id == m.id)
                    .ok_or_else(|| Error::UnknownAffix(m.id.clone()))?;
                for &effect in rule.effects {
                    *out.increased_pct.entry(effect).or_default() += u32::from(m.roll);
                    out.traces.push(Trace {
                        socket: socket.clone(),
                        jewel_id: j.id.clone(),
                        affix_id: rule.id,
                        catalog_mod_id: format!("mod:{}", rule.id),
                        raw_stat_id: rule.stat_id,
                        effect,
                        increased_pct: m.roll,
                    });
                }
            }
        }
        Ok(out)
    }
    pub fn to_json(&self) -> Value {
        let socketed=self.socketed.iter().map(|(id,j)|
            (id.clone(),json!({"id":j.id,"rarity":j.rarity.key(),
                "mods":j.mods.iter().map(|r|json!({"id":r.id,"roll":r.roll})).collect::<Vec<_>>() } )))
            .collect::<BTreeMap<_,_>>();
        json!({"schema":1,"catalog":catalog::DATASET,"socketed":socketed})
    }
    pub fn from_json(v: &Value, ctx: &JewelContext, route: &WeaponRoutes) -> Result<Self, Error> {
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
                || !j.as_object().is_some_and(|o| o.len() == 3)
            {
                return Err(Error::InvalidDocument);
            }
            let id = j["id"].as_str().ok_or(Error::InvalidDocument)?;
            let rarity = match j["rarity"].as_str() {
                Some("Magic") => Rarity::Magic,
                Some("Rare") => Rarity::Rare,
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
                    .as_u64()
                    .and_then(|n| u16::try_from(n).ok())
                    .ok_or(Error::InvalidDocument)?;
                m.push(Roll {
                    id: id.into(),
                    roll,
                });
            }
            socketed.insert(socket.clone(), Jewel::new(id, rarity, m)?);
        }
        let state = Self { socketed };
        state.validate(ctx, route)?;
        Ok(state)
    }
}

#[cfg(test)]
mod tests {
    use super::super::weapon_sets::{Budget, Set};
    use super::*;
    fn roll(id: &str, n: u16) -> Roll {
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
    fn actual_sapphire_pool_witch_shared_socket_and_refund_fail_closed() {
        let ctx = JewelContext::open(&catalog::default_release(), "Witch").unwrap();
        assert_eq!(ctx.affixes().len(), 6);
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
        let e = s.effects(&ctx, &route).unwrap();
        assert_eq!(
            e.increased_pct,
            BTreeMap::from([
                (Effect::PresenceArea, 24),
                (Effect::FreezeBuildup, 18),
                (Effect::MaximumEnergyShield, 18),
                (Effect::PlayerCastSpeed, 4)
            ])
        );
        assert_eq!(e.traces.len(), 4);
        assert!(
            e.traces
                .iter()
                .all(|t| t.socket == "28544" && t.jewel_id == SAPPHIRE_ID)
        );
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
            s.effects(&ctx, &reduced),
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
        assert_eq!(
            reconciled.effects(&ctx, &reduced).unwrap(),
            Effects::default()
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
        let e = s
            .equip("28544", Some(alt), &ctx, &route)
            .unwrap()
            .effects(&ctx, &route)
            .unwrap();
        assert_eq!(
            e.increased_pct,
            BTreeMap::from([
                (Effect::MinionDamage, 8),
                (Effect::MinionAttackSpeed, 2),
                (Effect::MinionCastSpeed, 2)
            ])
        );
        assert_eq!(
            e.traces
                .iter()
                .filter(|t| t.raw_stat_id == "minion_attack_and_cast_speed_+%")
                .count(),
            2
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
            Err(Error::UnsupportedBase(
                "Metadata/Items/Jewels/JewelDex".into()
            ))
        );
    }
}
