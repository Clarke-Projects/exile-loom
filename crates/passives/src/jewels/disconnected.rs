//! Verified disconnected-allocation unique variants. Source geometry remains
//! the official pinned physical tree, checked against PoB2 v0.27.0 Data.lua
//! (radii), PassiveSpec.lua (non-propagating direct allocation), and current
//! PoE2DB From Nothing / Controlled Metamorphosis. No virtual graph edges.
use super::{Error, Jewel};
use crate::radius_jewels::{self as radius, NodeKind, RINGS, Variant};
use catalog::Module;
use serde_json::{Value, json};
use std::collections::BTreeSet;
use std::path::Path;

pub const FROM_NOTHING: &str = "unique:263";
pub const CONTROLLED: &str = "unique:264";

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum Selection {
    Keystone(String),
    Ring { index: u8, elemental_resistance: i8 },
}
pub fn is_family(id: &str) -> bool {
    matches!(id, FROM_NOTHING | CONTROLLED)
}
impl Selection {
    pub fn from_json(id: &str, v: &Value) -> Result<Self, Error> {
        let o = v.as_object().ok_or(Error::InvalidDocument)?;
        match id {
            FROM_NOTHING if o.len() == 1 => {
                let key = v["keystone"]
                    .as_str()
                    .filter(|k| k.parse::<u32>().is_ok_and(|n| n.to_string() == *k))
                    .ok_or(Error::InvalidDocument)?;
                Ok(Self::Keystone(key.into()))
            }
            CONTROLLED if o.len() == 2 => {
                let index = v["ring"]
                    .as_u64()
                    .and_then(|n| u8::try_from(n).ok())
                    .filter(|n| (1..=8).contains(n))
                    .ok_or(Error::InvalidDocument)?;
                let elemental_resistance = v["elemental_resistance"]
                    .as_i64()
                    .and_then(|n| i8::try_from(n).ok())
                    .filter(|n| (-20..=-5).contains(n))
                    .ok_or(Error::InvalidDocument)?;
                Ok(Self::Ring {
                    index,
                    elemental_resistance,
                })
            }
            _ => Err(Error::InvalidDocument),
        }
    }
    pub fn to_json(&self) -> Value {
        match self {
            Self::Keystone(id) => json!({"keystone":id}),
            Self::Ring {
                index,
                elemental_resistance,
            } => json!({"ring":index,"elemental_resistance":elemental_resistance}),
        }
    }
    pub fn validate(&self, id: &str) -> Result<(), Error> {
        Self::from_json(id, &self.to_json()).map(|_| ())
    }
    fn geometry(&self) -> Variant {
        match self {
            Self::Keystone(id) => Variant::Keystone(id.clone()),
            Self::Ring { index, .. } => Variant::Ring(RINGS[usize::from(*index - 1)]),
        }
    }
    pub(super) fn targets(
        &self,
        geometry: &radius::Geometry,
        socket: &str,
        family: &str,
    ) -> Result<BTreeSet<String>, Error> {
        self.validate(family)?;
        Ok(geometry
            .coverage(socket, family, self.geometry())
            .map_err(Error::Geometry)?
            .nodes
            .into_iter()
            .filter(|n| n.kind != NodeKind::Socket)
            .map(|n| n.id)
            .collect())
    }
    pub(super) fn penalty(&self) -> Option<String> {
        match self {
            Self::Ring {
                elemental_resistance,
                ..
            } => Some(format!(
                "{elemental_resistance}% to all Elemental Resistances"
            )),
            Self::Keystone(_) => None,
        }
    }
}

fn exact_stat(release: &Path, id: &str, stat: &str, min: i64, max: i64) -> Result<(), Error> {
    let source = catalog::exact(release, Module::Specials, id)
        .map_err(|e| Error::Catalog(e.to_string()))?
        .ok_or_else(|| Error::Catalog(format!("Missing {id}")))?;
    let raw: Value =
        serde_json::from_str(&source.detail).map_err(|e| Error::Catalog(e.to_string()))?;
    if raw["generation"] != "unique"
        || !raw["stats"].as_array().is_some_and(|stats| {
            stats.iter().any(|s| {
                s["id"] == stat && s["min"].as_i64() == Some(min) && s["max"].as_i64() == Some(max)
            })
        })
    {
        return Err(Error::Catalog(format!(
            "Unverified disconnected jewel stat {id}/{stat}"
        )));
    }
    Ok(())
}
pub(super) fn verify(release: &Path, jewel: &Jewel) -> Result<(), Error> {
    let id = jewel.id();
    let row = catalog::exact(release, Module::Uniques, id)
        .map_err(|e| Error::Catalog(e.to_string()))?
        .ok_or_else(|| Error::Catalog(format!("Missing {id}")))?;
    let raw: Value =
        serde_json::from_str(&row.detail).map_err(|e| Error::Catalog(e.to_string()))?;
    let template = &raw["currentTemplate"];
    let lines = template["explicit"]
        .as_array()
        .ok_or(Error::InvalidDocument)?;
    let (name, source) = match id {
        FROM_NOTHING => ("From Nothing", "https://poe2db.tw/us/From_Nothing"),
        CONTROLLED => (
            "Controlled Metamorphosis",
            "https://poe2db.tw/us/Controlled_Metamorphosis",
        ),
        _ => return Err(Error::UnsupportedBase(id.into())),
    };
    if row.name != name
        || template["base"] != "Diamond"
        || template["source"] != source
        || !lines.iter().any(|v| {
            v.as_str()
                .is_some_and(|l| l.contains("without being connected to your tree"))
        })
    {
        return Err(Error::Catalog(format!("Unverified unique {id}")));
    }
    match id {
        FROM_NOTHING => {
            exact_stat(
                release,
                "mod:JewelUniqueAllocateDisconnectedPassivesAroundKeystone",
                "local_unique_jewel_disconnected_passives_can_be_allocated_around_keystone_hash",
                0,
                0,
            )?;
            exact_stat(
                release,
                "mod:JewelUniqueAllocateDisconnectedPassivesAroundKeystone",
                "local_jewel_effect_base_radius",
                1000,
                1000,
            )?;
        }
        CONTROLLED => {
            exact_stat(
                release,
                "mod:AllocateDisconnectedPassivesDonutUnique__1",
                "local_unique_jewel_nearby_disconnected_passives_can_be_allocated",
                1,
                1,
            )?;
            exact_stat(
                release,
                "mod:JewelRingRadiusValuesUnique__1",
                "local_jewel_variable_ring_radius_value",
                1,
                8,
            )?;
            exact_stat(
                release,
                "mod:UniqueAllResistances12",
                "base_resist_all_elements_%",
                -20,
                -5,
            )?;
        }
        _ => unreachable!(),
    }
    Ok(())
}
