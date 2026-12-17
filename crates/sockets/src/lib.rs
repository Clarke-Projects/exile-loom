//! Socket worksheet evidence and compatibility, independent of GTK and storage.
use catalog::Module;
use serde_json::{Value, json};
use std::{collections::BTreeMap, path::Path};
const PREFIX: &str = "Metadata/Items/SoulCores/";
const AUGMENTS: &[(&str, &str)] = &[
    ("RuneEnhance", "Iron Rune"),
    ("RuneEnhanceGreater", "Greater Iron Rune"),
    ("RuneColdGreater", "Greater Glacial Rune"),
    ("RuneFireGreater", "Greater Desert Rune"),
    ("TalismanSpecial7", "Idol of Ralakesh"),
    ("TalismanMonkey", "Primate Idol"),
    ("TalismanRabbit", "Rabbit Idol"),
];
#[derive(Clone, Copy)]
pub struct Item {
    pub slot: &'static str,
    pub name: &'static str,
    pub category: &'static str,
    pub worksheet_limit: usize,
}

pub const ITEMS: &[Item] = &[
    Item {
        slot: "main",
        name: "Bone Wand",
        category: "Wand or Staff",
        worksheet_limit: 3,
    },
    Item {
        slot: "off",
        name: "Clasped Sceptre",
        category: "Sceptre",
        worksheet_limit: 3,
    },
    Item {
        slot: "head",
        name: "Ancestral Tiara",
        category: "Helmet",
        worksheet_limit: 3,
    },
    Item {
        slot: "body",
        name: "Sacramental Robe",
        category: "Body Armour",
        worksheet_limit: 4,
    },
    Item {
        slot: "gloves",
        name: "Sirenscale Gloves",
        category: "Gloves",
        worksheet_limit: 3,
    },
    Item {
        slot: "boots",
        name: "Bones of Ullr",
        category: "Boots",
        worksheet_limit: 3,
    },
];

#[derive(Clone)]
pub struct Augment {
    pub name: String,
    categories: BTreeMap<String, Vec<String>>,
    limited: bool,
}
impl Augment {
    pub fn limited_to_one(&self) -> bool {
        self.limited
    }
}
pub type Catalog = BTreeMap<String, Augment>;
// An absent item is unrecorded in the worksheet. An explicit None is a
// user-declared open socket, not an inferred capacity from the source build.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Socket {
    Unknown,
    Empty,
    Filled(String),
}
impl Socket {
    pub fn id(&self) -> Option<&str> {
        if let Self::Filled(id) = self {
            Some(id)
        } else {
            None
        }
    }
    pub fn as_json(&self) -> Value {
        match self {
            Self::Unknown => json!({"state":"unknown"}),
            Self::Empty => json!({"state":"empty"}),
            Self::Filled(id) => json!({"state":"filled","id":format!("{PREFIX}{id}")}),
        }
    }
    pub fn from_json(v: &Value) -> Result<Self, String> {
        let fields = v.as_object().ok_or("Malformed socket record")?.len();
        match v["state"].as_str() {
            Some("unknown") if fields == 1 => Ok(Self::Unknown),
            Some("empty") if fields == 1 => Ok(Self::Empty),
            Some("filled") if fields == 2 => v["id"]
                .as_str()
                .and_then(|id| id.strip_prefix(PREFIX))
                .filter(|id| !id.is_empty())
                .map(|id| Self::Filled(id.into()))
                .ok_or_else(|| "Invalid native augment ID".into()),
            _ => Err("Unknown socket state".into()),
        }
    }
}
pub type Sheet = BTreeMap<String, Vec<Socket>>;

fn plain(text: &str) -> String {
    let mut result = String::new();
    let mut rest = text;
    while let Some((before, after)) = rest.split_once('[') {
        result.push_str(before);
        if let Some((inside, tail)) = after.split_once(']') {
            result.push_str(inside.rsplit('|').next().unwrap_or(inside));
            rest = tail;
        } else {
            result.push('[');
            result.push_str(after);
            return result;
        }
    }
    result.push_str(rest);
    result
}

pub fn read_catalog(release: &Path) -> catalog::Result<Catalog> {
    let mut out = BTreeMap::new();
    for &(short_id, name) in AUGMENTS {
        let id = format!("{PREFIX}{short_id}");
        let e = catalog::search(release, Module::Augments, name)?
            .into_iter()
            .find(|e| e.id == id)
            .ok_or_else(|| format!("pinned augment {id} not found"))?;
        let data: Value = serde_json::from_str(&e.detail)?;
        let aug = &data["augment"];
        let categories = aug["categories"]
            .as_object()
            .ok_or_else(|| format!("pinned augment {id} has no compatibility data"))?;
        let categories = categories
            .iter()
            .map(|(key, group)| {
                let text = group["stat_text"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .filter_map(Value::as_str)
                    .map(plain)
                    .collect();
                (key.clone(), text)
            })
            .collect();
        let limited = aug
            .get("limit")
            .and_then(Value::as_str)
            .is_some_and(|s| !s.is_empty());
        out.insert(
            short_id.into(),
            Augment {
                name: e.name,
                categories,
                limited,
            },
        );
    }
    Ok(out)
}

pub fn effect<'a>(item: Item, aug: &'a Augment) -> Option<&'a [String]> {
    aug.categories
        .get(item.category)
        .or_else(|| {
            if matches!(
                item.category,
                "Body Armour" | "Helmet" | "Gloves" | "Boots" | "Focus" | "Shield"
            ) {
                aug.categories.get("Armour")
            } else {
                None
            }
        })
        .filter(|v| !v.is_empty())
        .map(Vec::as_slice)
}

pub fn validate(sheet: &Sheet, catalog: &Catalog) -> Result<(), String> {
    let mut used = BTreeMap::new();
    for (slot, slots) in sheet {
        let item = ITEMS
            .iter()
            .find(|i| i.slot == slot)
            .ok_or("Unknown worksheet item")?;
        if slots.len() > item.worksheet_limit {
            return Err("Pinned worksheet socket ceiling exceeded".into());
        }
        for id in slots.iter().filter_map(Socket::id) {
            let a = catalog.get(id).ok_or("Unknown augment ID")?;
            if effect(*item, a).is_none() {
                return Err(format!("{} is not verified for {}", a.name, item.name));
            }
            if a.limited && used.insert(id, ()).is_some() {
                return Err(format!("{} is limited to one in this worksheet", a.name));
            }
        }
    }
    Ok(())
}

pub fn decode(raw: &Value, catalog: &Catalog) -> Result<Sheet, String> {
    if raw["schema"].as_u64() != Some(1) || raw.as_object().is_none_or(|o| o.len() != 2) {
        return Err("Unknown worksheet schema".into());
    }
    let sheet: Sheet = raw["slots"]
        .as_object()
        .ok_or("Missing worksheet slots")?
        .iter()
        .map(|(key, value)| {
            let entries = value
                .as_array()
                .ok_or("Invalid worksheet slot list")?
                .iter()
                .map(Socket::from_json)
                .collect::<Result<Vec<_>, _>>()?;
            Ok((key.clone(), entries))
        })
        .collect::<Result<_, String>>()?;
    validate(&sheet, catalog)?;
    Ok(sheet)
}
pub fn encode(sheet: &Sheet) -> Value {
    json!({"schema":1,"slots":sheet.iter().map(|(key,v)|(key,v.iter().map(Socket::as_json).collect::<Vec<_>>())).collect::<BTreeMap<_,_>>()})
}
