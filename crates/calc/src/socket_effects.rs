//! Optional ordinary-rune projection over a known planned item fixture. No worksheet or game I/O.
use serde_json::{Value, json};
use std::collections::{BTreeMap, BTreeSet};
use std::sync::OnceLock;

const MARKER: &str = "_checked_socket_effect_projection";
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum SocketState {
    Unknown,
    Empty,
    Filled(String),
}
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ConfirmedSockets {
    pub slot: String,
    pub item_id: String,
    /// Explicit ordinary item capacity independently recorded by the caller.
    /// This module caps ordinary sockets separately from the total theoretical ceiling.
    pub capacity: u8,
    /// One record per observed socket, in order. A filled ID is the full native ID.
    pub sockets: Vec<SocketState>,
}
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Effect {
    pub slot: String,
    pub socket_number: u8,
    pub item_id: String,
    pub item_name: String,
    pub rune_id: String,
    pub rune_name: String,
    pub target: String,
    pub required_level: u8,
    pub stat_id: String,
    pub amount: i64,
    pub local: bool,
    pub source_label: String,
    pub dataset: &'static str,
}
#[derive(Debug)]
pub struct Report {
    pub fixture: Value,
    pub effects: Vec<Effect>,
    pub notes: Vec<String>,
}
#[derive(Debug, Eq, PartialEq)]
pub enum Error {
    InvalidFixture,
    AlreadyProjected,
    InvalidCharacterLevel,
    DuplicateSlot(String),
    UnknownSlot(String),
    ItemMismatch(String),
    OutsideCheckedBase(String),
    CapacityMismatch(String),
    UnsupportedCapacity(String),
    UnverifiedItemState(String),
    SourceAlreadyFilled(String),
    MalformedSourceSocket(String),
    UnknownRune(String),
    IncompatibleRune {
        rune: String,
        slot: String,
    },
    LevelRequirement {
        rune: String,
        required: u8,
        actual: u8,
    },
    MissingStats(String),
}
impl std::fmt::Display for Error {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        use Error::*;
        match self {
            InvalidFixture => {
                f.write_str("Socket effects require the checked 1.0.0.4 Witch/Infernalist plan.")
            }
            AlreadyProjected => f.write_str(
                "Socket effects already projected; start from the original base inputs.",
            ),
            InvalidCharacterLevel => f.write_str("Character level required for rune eligibility."),
            DuplicateSlot(s) => write!(f, "Duplicate equipment or overlay slot: {s}"),
            UnknownSlot(s) => write!(f, "No selected equipment for {s}"),
            ItemMismatch(s) => write!(
                f,
                "Verified socket record no longer matches the selected item in {s}"
            ),
            OutsideCheckedBase(s) => write!(f, "No checked ordinary socket-effect input for {s}"),
            CapacityMismatch(s) => write!(
                f,
                "Declared actual capacity and socket records disagree for {s}"
            ),
            UnsupportedCapacity(s) => {
                write!(f, "Ordinary socket count exceeds the checked limit: {s}")
            }
            UnverifiedItemState(s) => write!(
                f,
                "Captured, special, or unverified item state in {s}; refusing to reapply item rolls"
            ),
            SourceAlreadyFilled(s) => write!(
                f,
                "Base fixture already contains a filled socket in {s}; its effect may already be included"
            ),
            MalformedSourceSocket(s) => write!(f, "Unrecognized source socket status in {s}"),
            UnknownRune(x) => write!(f, "No checked ordinary effect for augment {x}"),
            IncompatibleRune { rune, slot } => {
                write!(f, "No checked ordinary effect for {rune} on {slot}")
            }
            LevelRequirement {
                rune,
                required,
                actual,
            } => write!(
                f,
                "{rune} requires character level {required}, selected {actual}"
            ),
            MissingStats(s) => write!(f, "Malformed typed item stats in {s}"),
        }
    }
}
impl std::error::Error for Error {}
pub fn catalog() -> &'static Value {
    static DATA: OnceLock<Value> = OnceLock::new();
    DATA.get_or_init(|| {
        serde_json::from_str(include_str!(
            "../../../assets/preview/socket-effect-inputs.json"
        ))
        .expect("pinned ordinary rune data")
    })
}
fn string<'a>(v: &'a Value, k: &str) -> &'a str {
    v[k].as_str().expect("pinned rune field")
}
fn risky(item: &Value) -> bool {
    const FLAGS: &[&str] = &[
        "corrupted",
        "mirrored",
        "special_or_unknown_state",
        "bonded",
        "alternate_socket_rules",
    ];
    FLAGS.iter().any(|k| !item[k].is_null() && item[k] != false)
        || [
            "capture",
            "corruption",
            "socket_effect_applied",
            "observedFinal",
        ]
        .iter()
        .any(|k| !item[k].is_null() && item[k] != false)
        || item["properties"].as_object().is_none_or(|p| {
            [
                "Armour",
                "Evasion Rating",
                "Energy Shield",
                "Runic Ward",
                "Quality",
            ]
            .iter()
            .any(|k| p.contains_key(*k))
        })
        || item["lines"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(Value::as_str)
            .any(|l| {
                let l = l.to_ascii_lowercase();
                [
                    "socketed items",
                    "socketed augments",
                    "socketed augment items",
                    "socketed runes",
                    "socket-bonded",
                    "augment sockets",
                    "only runes can be socketed",
                    "only soul cores can be socketed",
                ]
                .iter()
                .any(|k| l.contains(k))
            })
}
/// Decode checked projection rows. Legacy single-augment rows remain readable.
pub fn decode_projection(v: &Value) -> Result<Vec<ConfirmedSockets>, &'static str> {
    if v.is_null() {
        return Ok(vec![]);
    }
    if v.as_object().is_none_or(|o| o.len() != 2) || v["schema"] != 1 {
        return Err("Malformed planned socket projection");
    }
    v["placements"]
        .as_array()
        .filter(|a| (1..=6).contains(&a.len()))
        .ok_or("Malformed saved socket placements")?
        .iter()
        .map(|r| {
            if r.as_object().is_none_or(|m| m.len() != 3) {
                return Err("Malformed saved socket placement");
            }
            let id = |v: &Value| {
                v.as_str()
                    .filter(|s| !s.is_empty() && s.len() <= 250)
                    .map(str::to_owned)
                    .ok_or("Missing stable saved socket ID")
            };
            let slot = id(&r["slot"])?;
            let item_id = id(&r["item"])?;
            let sockets = if let Some(rows) = r.get("sockets") {
                let rows = rows
                    .as_array()
                    .filter(|a| a.len() == 2)
                    .ok_or("Expected two explicitly recorded ordinary socket positions")?;
                rows.iter()
                    .map(|s| {
                        if s.is_null() {
                            Ok(SocketState::Empty)
                        } else if s == "unknown" {
                            Ok(SocketState::Unknown)
                        } else {
                            id(s).map(SocketState::Filled)
                        }
                    })
                    .collect::<Result<Vec<_>, _>>()?
            } else {
                vec![SocketState::Filled(id(&r["augment"])?)]
            };
            if sockets.iter().all(|s| !matches!(s, SocketState::Filled(_))) {
                return Err("No checked rune recorded in slot");
            }
            Ok(ConfirmedSockets {
                slot,
                item_id,
                capacity: sockets.len() as u8,
                sockets,
            })
        })
        .collect()
}

/// Apply zero or more explicitly confirmed rows to a cloned base fixture. Unknown source
/// sockets and empty sockets never emit a stat. An existing filled capture is never re-applied.
pub fn apply(base: &Value, overlay: &[ConfirmedSockets]) -> Result<Report, Error> {
    let d = catalog();
    if base["schema"] != 1
        || base["catalog"] != d["ruleset"]
        || base["tree_revision"] != d["tree_revision"]
        || base["character_class"] != "Witch"
        || base["ascendancy"] != "Infernalist"
    {
        return Err(Error::InvalidFixture);
    }
    if base.get(MARKER).is_some() {
        return Err(Error::AlreadyProjected);
    }
    let level = base["level"]
        .as_u64()
        .filter(|n| (1..=100).contains(n))
        .ok_or(Error::InvalidCharacterLevel)? as u8;
    let items = base["items"].as_array().ok_or(Error::InvalidFixture)?;
    let mut by_slot = BTreeMap::new();
    let mut notes = Vec::new();
    for (idx, item) in items.iter().enumerate() {
        let slot = item["slot"].as_str().ok_or(Error::InvalidFixture)?;
        if by_slot.insert(slot, idx).is_some() {
            return Err(Error::DuplicateSlot(slot.into()));
        }
        if item["sockets"].is_null() {
            continue;
        }
        let rows = item["sockets"]
            .as_array()
            .ok_or_else(|| Error::MalformedSourceSocket(slot.into()))?;
        for s in rows {
            if s["state"] == "filled" {
                // A distinct native-edited item is not an input to this old
                // slot-specific worksheet. Reject overlapping writes, not
                // independently checked sockets on other equipment slots.
                if overlay.iter().any(|rec| rec.slot == slot) {
                    return Err(Error::SourceAlreadyFilled(slot.into()));
                }
                if s.as_object().is_none_or(|a| a.len() != 2)
                    || s["id"]
                        .as_str()
                        .is_none_or(|id| !id.starts_with("Metadata/Items/SoulCores/"))
                {
                    return Err(Error::MalformedSourceSocket(slot.into()));
                }
                continue;
            }
            if s.as_object().is_none_or(|a| a.len() != 1) {
                return Err(Error::MalformedSourceSocket(slot.into()));
            }
            match s["state"].as_str() {
                Some("unknown") => notes.push(format!(
                    "{slot}: source socket is unrecorded; no effect applied."
                )),
                Some("empty") => {}
                _ => return Err(Error::MalformedSourceSocket(slot.into())),
            }
        }
    }
    let mut fixture = base.clone();
    let mut effects = Vec::new();
    let mut seen = BTreeSet::new();
    for rec in overlay {
        let slot = rec.slot.as_str();
        if !seen.insert(slot) {
            return Err(Error::DuplicateSlot(slot.into()));
        }
        let idx = *by_slot
            .get(slot)
            .ok_or_else(|| Error::UnknownSlot(slot.into()))?;
        let item = &items[idx];
        if item["id"] != rec.item_id {
            return Err(Error::ItemMismatch(slot.into()));
        }
        if rec.sockets.len() != rec.capacity as usize {
            return Err(Error::CapacityMismatch(slot.into()));
        }
        let row = &d["bases"][slot];
        if row.is_null() || row["id"] != rec.item_id || row["native_category"] != item["category"] {
            return Err(Error::OutsideCheckedBase(slot.into()));
        }
        let max = row["checked_ordinary_scope"]
            .as_u64()
            .expect("pinned ordinary check");
        let absolute = row["native_ceiling_including_special"]
            .as_u64()
            .expect("pinned hard ceiling");
        if u64::from(rec.capacity) > max.min(absolute) {
            return Err(Error::UnsupportedCapacity(slot.into()));
        }
        if !matches!(item["rarity"].as_str(), Some("Normal" | "Magic" | "Rare")) || risky(item) {
            return Err(Error::UnverifiedItemState(slot.into()));
        }
        if item["sockets"]
            .as_array()
            .is_some_and(|s| s.iter().any(|x| x["state"] == "unknown"))
            && rec
                .sockets
                .iter()
                .any(|s| matches!(s, SocketState::Filled(_)))
        {
            return Err(Error::UnverifiedItemState(slot.into()));
        }
        let target = string(row, "target");
        for (i, s) in rec.sockets.iter().enumerate() {
            let rune = match s {
                SocketState::Unknown => {
                    notes.push(format!(
                        "{slot}: confirmed socket exists; contents are unrecorded and add nothing."
                    ));
                    continue;
                }
                SocketState::Empty => {
                    notes.push(format!("{slot}: confirmed empty socket adds nothing."));
                    continue;
                }
                SocketState::Filled(id) => id,
            };
            let raw = &d["runes"][rune];
            if raw.is_null() {
                return Err(Error::UnknownRune(rune.clone()));
            }
            let effect = &raw["targets"][target];
            if effect.is_null() {
                return Err(Error::IncompatibleRune {
                    rune: rune.clone(),
                    slot: slot.into(),
                });
            }
            let requires = raw["required_level"]
                .as_u64()
                .expect("pinned required level") as u8;
            if level < requires {
                return Err(Error::LevelRequirement {
                    rune: rune.clone(),
                    required: requires,
                    actual: level,
                });
            }
            let stat_id = string(effect, "stat_id");
            let amount = effect["amount"]
                .as_i64()
                .expect("pinned exact effect amount");
            let local = effect["local"].as_bool().expect("pinned effect scope");
            let label = string(effect, "label");
            let after = &mut fixture["items"][idx];
            after["stats"]
                .as_array_mut()
                .ok_or_else(|| Error::MissingStats(slot.into()))?
                .push(json!([stat_id, amount, label]));
            if let Some(lines) = after["lines"].as_array_mut() {
                lines.push(Value::from(label));
            }
            effects.push(Effect {
                slot: slot.into(),
                socket_number: (i + 1) as u8,
                item_id: rec.item_id.clone(),
                item_name: item["name"].as_str().unwrap_or(&rec.item_id).into(),
                rune_id: rune.clone(),
                rune_name: string(raw, "name").into(),
                target: target.into(),
                required_level: requires,
                stat_id: stat_id.into(),
                amount,
                local,
                source_label: label.into(),
                dataset: string(d, "native_dataset"),
            });
        }
    }
    if !effects.is_empty() {
        fixture[MARKER] = Value::from(d["native_dataset"].as_str().unwrap());
    }
    Ok(Report {
        fixture,
        effects,
        notes,
    })
}
#[cfg(test)]
mod tests {
    use super::*;
    const WAND: &str = "Metadata/Items/Weapons/OneHandWeapons/Wands/FourWand2";
    const BODY: &str = "Metadata/Items/Armours/BodyArmours/FourBodyInt8Endgame";
    const HEAD: &str = "Metadata/Items/Armours/Helmets/FourHelmetInt8Endgame";
    fn row(slot: &str, id: &str, s: SocketState) -> ConfirmedSockets {
        ConfirmedSockets {
            slot: slot.into(),
            item_id: id.into(),
            capacity: 1,
            sockets: vec![s],
        }
    }
    fn rune(id: &str) -> SocketState {
        SocketState::Filled(format!("Metadata/Items/SoulCores/{id}"))
    }
    #[test]
    fn exact_wand_and_armour_stats_flow_through_native_evaluation() {
        let b = crate::planned();
        let base = crate::evaluate(&b).unwrap();
        let shield = crate::recovery::evaluate(&b, Default::default())
            .unwrap()
            .maximum_es;
        let before = crate::requirements::evaluate(&b, Default::default()).unwrap();
        let p = apply(
            &b,
            &[
                row("main", WAND, rune("RuneEnhanceGreater")),
                row("body", BODY, rune("RuneEnhance")),
                row("head", HEAD, rune("RuneColdGreater")),
            ],
        )
        .unwrap();
        assert_eq!(
            p.effects.iter().map(|x| x.amount).collect::<Vec<_>>(),
            [50, 16, 18]
        );
        assert_eq!(
            p.effects.iter().map(|x| x.local).collect::<Vec<_>>(),
            [false, true, false]
        );
        assert_eq!(p.effects[0].stat_id, "spell_damage_+%");
        assert_eq!(
            p.effects[1].stat_id,
            "local_armour_and_evasion_and_energy_shield_+%"
        );
        assert_eq!(p.effects[2].stat_id, "base_cold_damage_resistance_%");
        assert!(
            p.effects
                .iter()
                .all(|x| x.dataset == "poe2-1.0.0.4-native-seed-v1")
        );
        let mut manual = b.clone();
        manual["items"][0]["stats"]
            .as_array_mut()
            .unwrap()
            .push(json!(["spell_damage_+%", 50, "control"]));
        let out = crate::evaluate(&p.fixture).unwrap();
        assert_eq!(out.dps, crate::evaluate(&manual).unwrap().dps);
        assert!(out.dps > base.dps);
        assert_eq!(out.mana_per_cast, base.mana_per_cast);
        let es = crate::recovery::evaluate(&p.fixture, Default::default())
            .unwrap()
            .maximum_es;
        assert!(es[0] > shield[0] && es[1] > shield[1]);
        let after = crate::requirements::evaluate(&p.fixture, Default::default()).unwrap();
        assert_eq!(
            after.resistances[1].uncapped.map(|x| x - 18),
            before.resistances[1].uncapped
        );
        assert_eq!(
            after.resistances[0].uncapped,
            before.resistances[0].uncapped
        );
        assert_eq!(p.fixture["items"][8], b["items"][8]); // exact owned Ullr is not rewritten
        assert_eq!(apply(&p.fixture, &[]).unwrap_err(), Error::AlreadyProjected);
    }
    #[test]
    fn unknown_and_empty_are_separate_and_no_default_bonuses() {
        let b = crate::planned();
        let p = apply(
            &b,
            &[
                row("main", WAND, SocketState::Unknown),
                row("body", BODY, SocketState::Empty),
            ],
        )
        .unwrap();
        assert_eq!(p.fixture, b);
        assert!(p.effects.is_empty());
        assert!(
            p.notes
                .iter()
                .any(|n| n.contains("contents are unrecorded"))
        );
        assert!(p.notes.iter().any(|n| n.contains("confirmed empty")));
        assert!(
            p.notes
                .iter()
                .any(|n| n.contains("boots: source socket is unrecorded"))
        );
        assert_eq!(
            apply(&b, &[row("boots", "unique:110", rune("RuneEnhance"))]).unwrap_err(),
            Error::OutsideCheckedBase("boots".into())
        );
    }
    #[test]
    fn capacity_level_identity_and_unsupported_paths_fail_closed() {
        let mut b = crate::planned();
        let mut r = row("main", WAND, rune("RuneEnhanceGreater"));
        r.sockets.push(SocketState::Empty);
        assert_eq!(
            apply(&b, &[r.clone()]).unwrap_err(),
            Error::CapacityMismatch("main".into())
        );
        r.capacity = 2;
        assert_eq!(
            apply(&b, &[r]).unwrap_err(),
            Error::UnsupportedCapacity("main".into())
        );
        let same = row("main", WAND, rune("RuneEnhanceGreater"));
        assert_eq!(
            apply(&b, &[same.clone(), same.clone()]).unwrap_err(),
            Error::DuplicateSlot("main".into())
        );
        assert!(matches!(
            apply(&b, &[row("main", WAND, rune("RuneFireGreater"))]),
            Err(Error::IncompatibleRune { .. })
        ));
        assert!(matches!(
            apply(&b, &[row("main", WAND, rune("TalismanRabbit"))]),
            Err(Error::UnknownRune(_))
        ));
        assert_eq!(
            apply(&b, &[row("main", BODY, rune("RuneEnhanceGreater"))]).unwrap_err(),
            Error::ItemMismatch("main".into())
        );
        b["level"] = json!(29);
        assert!(matches!(
            apply(&b, std::slice::from_ref(&same)),
            Err(Error::LevelRequirement {
                required: 30,
                actual: 29,
                ..
            })
        ));
        b["level"] = json!(90);
        b["items"][0]["corrupted"] = json!(true);
        assert_eq!(
            apply(&b, std::slice::from_ref(&same)).unwrap_err(),
            Error::UnverifiedItemState("main".into())
        );
        b["items"][0]["corrupted"] = json!(false);
        b["items"][0]["sockets"] = json!([{"state":"unknown"}]);
        assert_eq!(
            apply(&b, std::slice::from_ref(&same)).unwrap_err(),
            Error::UnverifiedItemState("main".into())
        );
        b["items"][0]["sockets"] =
            json!([{"state":"filled","id":"Metadata/Items/SoulCores/RuneEnhanceGreater"}]);
        assert_eq!(
            apply(&b, &[same]).unwrap_err(),
            Error::SourceAlreadyFilled("main".into())
        );
    }
}
