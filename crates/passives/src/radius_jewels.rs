//! Geometry for patch-pinned PoE2 passive-tree jewels. Raw GGG coordinates
//! are preserved; reconstructed orbits and viewport coordinates are not inputs.
//!
//! Radius classes and multiplier: PoB2 v0.26.0 Modules/Data.lua, Data/Misc.lua
//! (PassiveTreeJewelDistanceMultiplier). Coordinates: GGG release 73854d1.
//! Membership is not a grant or a route edit. Each item's effects must pass
//! separate validation before they can use the coverage list.
use catalog::Tree;
use serde_json::Value;
use std::{collections::BTreeMap, fmt};

const DISTANCE_SCALE: f64 = 0.84;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Kind {
    TimeLost,
    AgainstDarkness,
    FromNothing,
    ControlledMetamorphosis,
    Timeless,
}

#[derive(Clone, Copy, Debug)]
pub struct Family {
    pub id: &'static str,
    pub name: &'static str,
    pub kind: Kind,
}

pub const FAMILIES: &[Family] = &[
    Family {
        id: "Metadata/Items/Jewels/JewelRadiusStr",
        name: "Time-Lost Ruby",
        kind: Kind::TimeLost,
    },
    Family {
        id: "Metadata/Items/Jewels/JewelRadiusDex",
        name: "Time-Lost Emerald",
        kind: Kind::TimeLost,
    },
    Family {
        id: "Metadata/Items/Jewels/JewelRadiusInt",
        name: "Time-Lost Sapphire",
        kind: Kind::TimeLost,
    },
    Family {
        id: "Metadata/Items/Jewels/JewelRadiusDiamond",
        name: "Time-Lost Diamond",
        kind: Kind::TimeLost,
    },
    Family {
        id: "unique:267",
        name: "Against the Darkness",
        kind: Kind::AgainstDarkness,
    },
    Family {
        id: "unique:263",
        name: "From Nothing",
        kind: Kind::FromNothing,
    },
    Family {
        id: "unique:264",
        name: "Controlled Metamorphosis",
        kind: Kind::ControlledMetamorphosis,
    },
    Family {
        id: "unique:262",
        name: "Heroic Tragedy",
        kind: Kind::Timeless,
    },
    Family {
        id: "unique:389",
        name: "Undying Hate",
        kind: Kind::Timeless,
    },
];

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Size {
    Small,
    Medium,
    Large,
    VeryLarge,
}
pub const SIZES: [Size; 4] = [Size::Small, Size::Medium, Size::Large, Size::VeryLarge];
impl Size {
    pub fn name(self) -> &'static str {
        match self {
            Self::Small => "Small",
            Self::Medium => "Medium",
            Self::Large => "Large",
            Self::VeryLarge => "Very Large",
        }
    }

    fn width(self) -> f64 {
        match self {
            Self::Small => 1_000.0,
            Self::Medium => 1_150.0,
            Self::Large => 1_300.0,
            Self::VeryLarge => 1_500.0,
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Ring {
    VerySmall,
    Small,
    MediumSmall,
    Medium,
    MediumLarge,
    Large,
    VeryLarge,
    Massive,
}
pub const RINGS: [Ring; 8] = [
    Ring::VerySmall,
    Ring::Small,
    Ring::MediumSmall,
    Ring::Medium,
    Ring::MediumLarge,
    Ring::Large,
    Ring::VeryLarge,
    Ring::Massive,
];
impl Ring {
    pub fn name(self) -> &'static str {
        match self {
            Self::VerySmall => "Very Small",
            Self::Small => "Small",
            Self::MediumSmall => "Medium-Small",
            Self::Medium => "Medium",
            Self::MediumLarge => "Medium-Large",
            Self::Large => "Large",
            Self::VeryLarge => "Very Large",
            Self::Massive => "Massive",
        }
    }

    fn bounds(self) -> (f64, f64) {
        match self {
            Self::VerySmall => (650., 950.),
            Self::Small => (800., 1_100.),
            Self::MediumSmall => (950., 1_250.),
            Self::Medium => (1_100., 1_400.),
            Self::MediumLarge => (1_250., 1_550.),
            Self::Large => (1_400., 1_700.),
            Self::VeryLarge => (1_650., 1_950.),
            Self::Massive => (1_800., 2_100.),
        }
    }
}

#[derive(Clone, Debug)]
pub enum Variant {
    Fixed,
    Size(Size),
    Ring(Ring),
    Keystone(String),
}
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum NodeKind {
    Small,
    Attribute,
    Notable,
    Keystone,
    Socket,
}
impl NodeKind {
    pub fn name(self) -> &'static str {
        match self {
            Self::Small => "Small passive",
            Self::Attribute => "Attribute passive",
            Self::Notable => "Notable",
            Self::Keystone => "Keystone",
            Self::Socket => "Jewel socket",
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Member {
    pub id: String,
    pub name: String,
    pub kind: NodeKind,
    pub position: [f64; 2],
}
#[derive(Clone, Debug, PartialEq)]
pub struct Coverage {
    pub center: String,
    pub origin: [f64; 2],
    pub inner: f64,
    pub outer: f64,
    pub nodes: Vec<Member>,
}
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum Error {
    InvalidGraph(String),
    UnsupportedSocket(String),
    UnsupportedJewel(String),
    UnsupportedKeystone(String),
    WrongVariant,
}
impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::InvalidGraph(id) => {
                write!(f, "Passive #{id} has no verified physical tree record.")
            }
            Self::UnsupportedSocket(id) => {
                write!(f, "Passive #{id} is not a supported jewel socket.")
            }
            Self::UnsupportedJewel(id) => write!(f, "Unknown radius jewel: {id}."),
            Self::UnsupportedKeystone(id) => {
                write!(f, "Passive #{id} is not a verified From Nothing target.")
            }
            Self::WrongVariant => write!(f, "Select a valid variant for this radius jewel."),
        }
    }
}
impl std::error::Error for Error {}

pub struct Geometry {
    nodes: BTreeMap<String, Member>,
}
impl Geometry {
    pub fn new(tree: &Tree) -> Result<Self, Error> {
        let mut nodes = BTreeMap::new();
        for n in &tree.nodes {
            let raw: Value =
                serde_json::from_str(&n.raw).map_err(|_| Error::InvalidGraph(n.id.clone()))?;
            if n.ascendancy.is_some()
                || raw["classStartIndex"].is_array()
                || [
                    "isAscendancyStart",
                    "isMastery",
                    "isBlighted",
                    "isProxy",
                    "OnlyImage",
                    "noRadius",
                    "containJewelSocket",
                    "sinister",
                    "isFree",
                    "isMultipleChoice",
                    "isMultipleChoiceOption",
                    "isMultipleChoiceVariant",
                    "multipleChoiceParent",
                    "unlockConstraint",
                    "grantedPassivePoints",
                    "passivePointsGranted",
                    "weaponPassivePointsGranted",
                ]
                .iter()
                .any(|key| super::flag(&raw, key))
                || !raw["group"].is_u64()
            {
                continue;
            }
            if !n.x.is_finite()
                || !n.y.is_finite()
                || !raw["skill"]
                    .as_u64()
                    .is_some_and(|id| id.to_string() == n.id)
            {
                return Err(Error::InvalidGraph(n.id.clone()));
            }
            let kind = match n.kind.as_str() {
                "notable" => NodeKind::Notable,
                "keystone" => NodeKind::Keystone,
                "socket" if raw["isJewelSocket"] == true => NodeKind::Socket,
                "other" if raw["isGenericAttribute"] == true => NodeKind::Attribute,
                "other" => NodeKind::Small,
                _ => continue,
            };
            let row = Member {
                id: n.id.clone(),
                name: n.name.clone(),
                kind,
                position: [n.x, n.y],
            };
            if nodes.insert(n.id.clone(), row).is_some() {
                return Err(Error::InvalidGraph(n.id.clone()));
            }
        }
        Ok(Self { nodes })
    }

    pub fn socket_ids(&self) -> impl Iterator<Item = &str> {
        self.nodes
            .values()
            .filter(|n| n.kind == NodeKind::Socket)
            .map(|n| n.id.as_str())
    }

    pub fn keystones(&self) -> impl Iterator<Item = (&str, &str)> {
        // Pinned PoB2 Data.lua keystone option list, intersected with GGG's
        // physical keystones. A tree node is not evidence that the item rolls it.
        const TARGETS: &[&str] = &[
            "45202", "18684", "42680", "51749", "56605", "56349", "33979", "9085", "57513",
            "46742", "33404", "32349", "19288", "34497", "64601", "28492", "61942", "45918",
            "39935", "25100", "55048", "37484", "44017", "25520", "11230", "49547", "33420",
            "41861", "14540", "33369", "47759", "49363", "52",
        ];
        self.nodes
            .values()
            .filter(|n| n.kind == NodeKind::Keystone && TARGETS.contains(&n.id.as_str()))
            .map(|n| (n.id.as_str(), n.name.as_str()))
    }

    pub fn coverage(
        &self,
        socket: &str,
        family: &str,
        variant: Variant,
    ) -> Result<Coverage, Error> {
        self.coverage_with_leylines(socket, family, variant, false)
    }

    /// The caller must pass the exact active Baryanic Leylines allocation.
    /// This modifier changes non-unique Time-Lost geometry only.
    pub fn coverage_with_leylines(
        &self,
        socket: &str,
        family: &str,
        variant: Variant,
        leylines: bool,
    ) -> Result<Coverage, Error> {
        let socket = self
            .nodes
            .get(socket)
            .filter(|n| n.kind == NodeKind::Socket)
            .ok_or_else(|| Error::UnsupportedSocket(socket.into()))?;
        let kind = FAMILIES
            .iter()
            .find(|f| f.id == family)
            .ok_or_else(|| Error::UnsupportedJewel(family.into()))?
            .kind;
        let (center, (inner, outer)) = match (kind, variant) {
            (Kind::TimeLost, Variant::Size(size)) => (socket, (0., size.width())),
            (Kind::AgainstDarkness, Variant::Fixed) => (socket, (0., Size::Small.width())),
            (Kind::Timeless, Variant::Fixed) => (socket, (0., Size::VeryLarge.width())),
            (Kind::ControlledMetamorphosis, Variant::Ring(ring)) => (socket, ring.bounds()),
            (Kind::FromNothing, Variant::Keystone(id)) => {
                if !self.keystones().any(|(target, _)| target == id) {
                    return Err(Error::UnsupportedKeystone(id));
                }
                (
                    self.nodes.get(&id).ok_or(Error::UnsupportedKeystone(id))?,
                    (0., Size::Small.width()),
                )
            }
            _ => return Err(Error::WrongVariant),
        };
        let multiplier = DISTANCE_SCALE
            * if kind == Kind::TimeLost && leylines {
                1.4
            } else {
                1.0
            };
        let (inner, outer) = (inner * multiplier, outer * multiplier);
        let nodes = self
            .nodes
            .values()
            .filter(|node| {
                node.id != center.id
                    && !(kind == Kind::FromNothing && node.kind == NodeKind::Socket)
                    && in_band(node.position, center.position, inner, outer)
            })
            .cloned()
            .collect();
        Ok(Coverage {
            center: center.id.clone(),
            origin: center.position,
            inner,
            outer,
            nodes,
        })
    }
}

fn in_band([x, y]: [f64; 2], [cx, cy]: [f64; 2], inner: f64, outer: f64) -> bool {
    let (dx, dy) = (x - cx, y - cy);
    let distance = dx * dx + dy * dy;
    inner * inner <= distance && distance <= outer * outer
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ring_includes_both_edges_but_not_its_hole_or_outside() {
        let origin = [12., -26.];
        assert!(!in_band([12., -26.], origin, 3., 5.));
        assert!(!in_band([12., -23.00001], origin, 3., 5.));
        assert!(in_band([12., -23.], origin, 3., 5.));
        assert!(in_band([15., -22.], origin, 3., 5.));
        assert!(!in_band([15., -21.99999], origin, 3., 5.));
    }

    #[test]
    fn real_tree_uses_pinned_export_positions_and_rejects_missing_socket() {
        let tree = catalog::tree(&catalog::default_release()).unwrap();
        let geometry = Geometry::new(&tree).unwrap();
        let socket = "26725";
        let small = geometry
            .coverage(socket, "unique:267", Variant::Fixed)
            .unwrap();
        assert_eq!(small.origin, [-10481.6, 4698.46]);
        assert_eq!(small.outer, 840.);
        assert!(!small.nodes.is_empty());
        assert!(small.nodes.iter().all(|n| n.id != socket));
        let disk = geometry
            .coverage(socket, FAMILIES[0].id, Variant::Size(Size::Small))
            .unwrap();
        assert_eq!(disk, small);
        let ring = geometry
            .coverage(socket, "unique:264", Variant::Ring(Ring::Medium))
            .unwrap();
        assert_eq!((ring.inner, ring.outer), (924., 1176.));
        assert!(!ring.nodes.is_empty());
        assert!(
            ring.nodes
                .iter()
                .all(|n| !small.nodes.iter().any(|a| a.id == n.id))
        );
        assert_eq!(
            geometry.coverage("43398", "unique:267", Variant::Fixed),
            Err(Error::UnsupportedSocket("43398".into()))
        );
        assert_eq!(
            geometry.coverage(socket, "unique:264", Variant::Fixed),
            Err(Error::WrongVariant)
        );
    }

    #[test]
    fn real_keystone_center_excludes_edge_outside_the_small_disk() {
        let tree = catalog::tree(&catalog::default_release()).unwrap();
        let g = Geometry::new(&tree).unwrap();
        assert_eq!(g.keystones().count(), 33);
        let from = g
            .coverage("28544", "unique:263", Variant::Keystone("18684".into()))
            .unwrap();
        assert_eq!(from.center, "18684");
        assert!(from.nodes.iter().any(|n| n.id == "59589"));
        assert!(
            !from
                .nodes
                .iter()
                .any(|n| n.id == "44753" || n.id == "18684" || n.kind == NodeKind::Socket)
        );
        assert!(
            g.coverage("28544", "unique:263", Variant::Keystone("55208".into()))
                .is_err()
        );
        let lost = g
            .coverage_with_leylines("28544", FAMILIES[0].id, Variant::Size(Size::Small), true)
            .unwrap();
        assert!((lost.outer - 1176.).abs() < 1e-8);
        let unique = g
            .coverage_with_leylines("28544", "unique:267", Variant::Fixed, true)
            .unwrap();
        assert_eq!(unique.outer, 840.);
    }
}
