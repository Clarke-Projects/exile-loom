//! Currency eligibility and an explicit, deterministic branch for ordinary equipment.
//! No RNG or chance is inferred from native tag-level membership values.
use rusqlite::{Connection, OpenFlags, OptionalExtension};
use serde_json::Value;
use std::collections::{BTreeMap, BTreeSet};
use std::fmt;
use std::path::Path;
pub mod hazard_outcomes;
pub mod portable;
pub mod recipe;

pub const RULESET: &str = "poe2-1.0.0.4-ordinary-add-affix-v1";
pub const EXTENDED_RULESET: &str = "poe2-1.0.0.4-ordinary-explicit-branches-v1";
pub const OMEN_RULESET: &str = "poe2-1.0.0.4-singleton-side-annulment-v1";
const EXALTED: &str = "Metadata/Items/Currency/CurrencyAddModToRare";
const REGAL: &str = "Metadata/Items/Currency/CurrencyUpgradeMagicToRare";
const TRANSMUTATION: &str = "Metadata/Items/Currency/CurrencyUpgradeToMagic";
const AUGMENTATION: &str = "Metadata/Items/Currency/CurrencyAddModToMagic";
const ANNUL: &str = "Metadata/Items/Currency/CurrencyRemoveMod";
const CHAOS: &str = "Metadata/Items/Currency/CurrencyRerollRare";
const VAAL: &str = "Metadata/Items/Currency/CurrencyCorrupt";
const CHANCE: &str = "Metadata/Items/Currency/CurrencyUpgradeRandomly";
const ARCHITECT: &str = "Metadata/Items/Currency/CurrencyIncursionDoubleCorrupt";
const CURRENCIES: [&str; 9] = [
    EXALTED,
    REGAL,
    TRANSMUTATION,
    AUGMENTATION,
    ANNUL,
    CHAOS,
    VAAL,
    CHANCE,
    ARCHITECT,
];

#[derive(Clone, Copy, Debug, Eq, PartialEq, Ord, PartialOrd)]
pub enum Side {
    Prefix,
    Suffix,
}
impl Side {
    fn parse(s: &str) -> Option<Self> {
        match s {
            "prefix" => Some(Self::Prefix),
            "suffix" => Some(Self::Suffix),
            _ => None,
        }
    }
    fn file(self) -> &'static str {
        match self {
            Self::Prefix => "prefixes.sqlite",
            Self::Suffix => "suffixes.sqlite",
        }
    }
    fn ordinal(self) -> usize {
        match self {
            Self::Prefix => 0,
            Self::Suffix => 1,
        }
    }
}
/// An explicit scenario assumption: this and no other crafting Omen is active.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ActiveSideOmen {
    SinistralAnnulment,
    DextralAnnulment,
}
impl ActiveSideOmen {
    pub fn native_id(self) -> &'static str {
        match self {
            Self::SinistralAnnulment => "Metadata/Items/Currency/OmenOnAnnulRemovePrefixes",
            Self::DextralAnnulment => "Metadata/Items/Currency/OmenOnAnnulRemoveSuffixes",
        }
    }
    pub fn from_native_id(id: &str) -> Option<Self> {
        [Self::SinistralAnnulment, Self::DextralAnnulment]
            .into_iter()
            .find(|omen| omen.native_id() == id)
    }
    pub fn side(self) -> Side {
        match self {
            Self::SinistralAnnulment => Side::Prefix,
            Self::DextralAnnulment => Side::Suffix,
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Rarity {
    Normal,
    Magic,
    Rare,
    Unique,
}
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Operation {
    Exalted,
    Regal,
}
impl Operation {
    pub fn currency_id(self) -> &'static str {
        match self {
            Self::Exalted => EXALTED,
            Self::Regal => REGAL,
        }
    }
    pub fn required_rarity(self) -> Rarity {
        match self {
            Self::Exalted => Rarity::Rare,
            Self::Regal => Rarity::Magic,
        }
    }
}
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct RecordedAffix {
    pub id: String,
    /// Native stat order, not formatted tooltip numbers.
    pub rolls: Vec<i64>,
}
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Item {
    pub base_id: String,
    pub item_level: u16,
    pub rarity: Rarity,
    pub explicits: Vec<RecordedAffix>,
    /// `false` means the input source actually established the ordinary, uncorrupted state.
    pub corrupted: bool,
    pub mirrored: bool,
    /// Set when any item state can alter native capacity, selection rules or pool, or is unverified.
    pub special_or_unknown_state: bool,
}
impl Item {
    pub fn ordinary(
        base_id: impl Into<String>,
        item_level: u16,
        rarity: Rarity,
        explicits: Vec<RecordedAffix>,
    ) -> Self {
        Self {
            base_id: base_id.into(),
            item_level,
            rarity,
            explicits,
            corrupted: false,
            mirrored: false,
            special_or_unknown_state: false,
        }
    }
}
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct RollBound {
    pub stat_id: String,
    pub min: i64,
    pub max: i64,
}
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Affix {
    pub id: String,
    pub text: String,
    pub side: Side,
    pub family: String,
    pub groups: Vec<String>,
    /// Item level gate from the native base-specific pool (not character requirements).
    pub item_level: u16,
    pub rolls: Option<Vec<RollBound>>,
}
impl Affix {
    /// Bounds of more than one variable stat are not a reviewed joint distribution
    /// or proof that arbitrary tuples can be created by this currency action.
    pub fn can_choose_record(&self) -> bool {
        self.rolls
            .as_ref()
            .is_some_and(|v| !v.is_empty() && v.iter().filter(|x| x.min != x.max).count() <= 1)
    }
}
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct CurrencyEvidence {
    pub native_id: String,
    pub name: String,
    pub description: String,
    pub help: String,
}
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Provenance {
    pub ruleset: &'static str,
    pub dataset: &'static str,
    pub native_pool_id: String,
    pub currency: CurrencyEvidence,
}
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum Exclusion {
    ItemLevel { required: u16 },
    SlotsFull(Side),
    AlreadyPresent,
    ConflictingFamily(String),
    ConflictingGroup(String),
    NativeTagIneligible,
    UnverifiedNativeEligibility,
}
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Excluded {
    pub id: String,
    pub side: Side,
    pub why: Vec<Exclusion>,
}
#[derive(Clone, Debug)]
pub struct Preview {
    pub operation: Operation,
    pub provenance: Provenance,
    pub result_rarity: Rarity,
    /// Present count, before the chosen operation.
    pub prefixes: u8,
    pub suffixes: u8,
    /// One, unweighted, potential modifier per row. Order is deterministic; it is not probability.
    pub candidates: Vec<Affix>,
    pub excluded: Vec<Excluded>,
}
impl Preview {
    /// These standard operations may have non-uniform server weights, which are not pinned.
    pub fn has_verified_server_odds(&self) -> bool {
        false
    }
}
#[derive(Clone, Debug)]
pub struct Branch {
    pub before: Item,
    pub after: Item,
    pub added: RecordedAffix,
    pub affix: Affix,
    pub provenance: Provenance,
    /// Explicitly selected valid branch, never sampled.
    pub note: &'static str,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum Block {
    BaseMismatch,
    InvalidItemLevel,
    Corrupted,
    Mirrored,
    SpecialOrUnknownState,
    WrongRarity { expected: Rarity, actual: Rarity },
    InvalidStartingCount,
    StartingSideOverCap(Side),
    UnknownExistingAffix(String),
    InvalidExistingAffix(String),
    InvalidExistingRolls(String),
    DuplicateExistingAffix(String),
    GroupOrFamilyConflict(String),
    Full,
    NoKnownCandidate,
    WrongRarityForAnnulment(Rarity),
    NoRemovableAffix,
    OmenEvidenceUnavailable,
    OmenSideNotSingleton { side: Side, removable: usize },
    InvalidBranchShape,
    IneligibleChoice(String),
    UnknownRollCoupling(String),
    RollOutsideBounds(String),
}
impl fmt::Display for Block {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        use Block::*;
        match self {
            BaseMismatch => f.write_str("Starting item belongs to a different base pool"),
            InvalidItemLevel => f.write_str("Enter an item level from 1 to 100"),
            Corrupted => f.write_str("Standard currency action blocked on a corrupted item"),
            Mirrored => f.write_str("Standard currency action blocked on a mirrored item"),
            SpecialOrUnknownState => {
                f.write_str("Item has an unverified or special crafting state")
            }
            WrongRarity { expected, actual } => {
                write!(f, "Requires {expected:?}; selected {actual:?}")
            }
            InvalidStartingCount => {
                f.write_str("Starting explicit count is incompatible with ordinary rarity")
            }
            StartingSideOverCap(s) => write!(f, "Starting item exceeds the ordinary {s:?} cap"),
            UnknownExistingAffix(id) => write!(f, "Unknown native starting modifier: {id}"),
            InvalidExistingAffix(id) => write!(
                f,
                "Starting modifier cannot be verified for this base and item level: {id}"
            ),
            InvalidExistingRolls(id) => {
                write!(f, "Starting rolls do not match this native modifier: {id}")
            }
            DuplicateExistingAffix(id) => write!(f, "Starting item repeats modifier {id}"),
            GroupOrFamilyConflict(id) => write!(
                f,
                "Starting modifier conflicts with a previously occupied group/family: {id}"
            ),
            Full => f.write_str("No ordinary explicit slot is available"),
            NoKnownCandidate => f.write_str("No verified candidate is available for this item"),
            WrongRarityForAnnulment(r) => {
                write!(f, "Annulment requires Magic or Rare, selected {r:?}")
            }
            NoRemovableAffix => f.write_str("No existing ordinary explicit modifier to remove"),
            OmenEvidenceUnavailable => {
                f.write_str("The source for this exact active Annulment Omen could not be verified")
            }
            OmenSideNotSingleton { side, removable } => write!(
                f,
                "Singleton Omen replay requires exactly one removable {side:?}; found {removable}"
            ),
            InvalidBranchShape => {
                f.write_str("Selected remove/add inputs do not match this currency")
            }
            IneligibleChoice(id) => write!(f, "Selected branch is not eligible: {id}"),
            UnknownRollCoupling(id) => {
                write!(f, "This branch has unverified numeric tuple rules: {id}")
            }
            RollOutsideBounds(id) => write!(
                f,
                "Chosen native rolls are outside the verified endpoints: {id}"
            ),
        }
    }
}
impl std::error::Error for Block {}
pub type LoadError = Box<dyn std::error::Error + Send + Sync + 'static>;
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum Eligibility {
    Positive,
    Zero,
    Unknown,
}
#[derive(Clone, Debug)]
struct Entry {
    affix: Affix,
    eligible: Eligibility,
}
#[derive(Clone, Debug)]
pub struct Pool {
    corruption_sources: Result<Vec<CorruptionSource>, String>,
    chance_protection_omen: Option<CurrencyEvidence>,
    pub base_id: String,
    pub base_name: String,
    pub category: String,
    pub native_pool_id: String,
    currencies: BTreeMap<String, CurrencyEvidence>,
    annul_omens: BTreeMap<&'static str, CurrencyEvidence>,
    entries: BTreeMap<String, Entry>,
}
fn ro(path: &Path) -> Result<Connection, LoadError> {
    let c = Connection::open_with_flags(path, OpenFlags::SQLITE_OPEN_READ_ONLY)?;
    c.execute_batch("PRAGMA query_only=ON;")?;
    Ok(c)
}
pub fn supported_category(cat: &str) -> bool {
    matches!(
        cat,
        "Wands"
            | "Staves"
            | "Sceptres"
            | "Foci"
            | "Helmets"
            | "Body Armours"
            | "Gloves"
            | "Boots"
            | "Rings"
            | "Amulets"
            | "Belts"
    )
}
/// Item planning selects exact rolls already present in the pinned pool. It
/// can cover ordinary weapon/off-hand categories even when the simulator's UI
/// hasn't reviewed currency scenarios for them. Flasks and Charms have their
/// own affix-cap rules and are not ordinary rare-equipment worksheets.
pub fn ordinary_planning_category(cat: &str) -> bool {
    supported_category(cat)
        || matches!(
            cat,
            "Bows"
                | "Bucklers"
                | "Claws"
                | "Crest Shields"
                | "Crossbows"
                | "Daggers"
                | "Flails"
                | "One Hand Axes"
                | "One Hand Maces"
                | "One Hand Swords"
                | "Quarterstaves"
                | "Quivers"
                | "Spears"
                | "Talismans"
                | "Targes"
                | "Tower Shields"
                | "Two Hand Axes"
                | "Two Hand Maces"
                | "Two Hand Swords"
        )
}
fn positive_tag(d: &Value, tags: &BTreeSet<&str>) -> Eligibility {
    // RePoE stores ordered tag gates. They are used only as eligibility sentinels.
    match d["weights"]
        .as_array()
        .into_iter()
        .flatten()
        .find(|r| r["tag"].as_str().is_some_and(|tag| tags.contains(tag)))
        .and_then(|r| r["weight"].as_u64())
    {
        Some(0) => Eligibility::Zero,
        Some(_) => Eligibility::Positive,
        None => Eligibility::Unknown,
    }
}
fn bounds(d: &Value) -> Option<Vec<RollBound>> {
    d["stats"]
        .as_array()?
        .iter()
        .map(|r| {
            let stat_id = r["id"].as_str()?.to_owned();
            let min = r["min"].as_i64()?;
            let max = r["max"].as_i64()?;
            (!stat_id.is_empty() && min <= max).then_some(RollBound { stat_id, min, max })
        })
        .collect()
}
fn currency(b: &Connection, id: &str) -> Result<CurrencyEvidence, LoadError> {
    let (name, json): (String, String) = b.query_row(
        "SELECT name,detail_json FROM entries WHERE id=?1",
        [id],
        |r| Ok((r.get(0)?, r.get(1)?)),
    )?;
    let d: Value = serde_json::from_str(&json)?;
    let prop = &d["properties"];
    let description = prop["description"]
        .as_str()
        .ok_or("Currency description absent from pin")?;
    let help = prop["directions"]
        .as_str()
        .ok_or("Currency directions absent from pin")?;
    let supported = match id {
        EXALTED => {
            description.contains("item with a new random modifier")
                && help.contains("up to six random modifiers")
        }
        REGAL => {
            description.contains("item, adding 1 modifier")
                && help.contains("Current modifiers are retained")
        }
        TRANSMUTATION => description.contains("[ItemRarity|Normal] item to a [ItemRarity|Magic] item with 1 modifier")
            && help.contains("normal item"),
        AUGMENTATION => description.contains("[ItemRarity|Magic] item with a new random modifier")
            && help.contains("up to two random modifiers"),
        ANNUL => description.contains("Removes a random modifier from an item") && help.contains("magic or rare item"),
        CHAOS => description.contains("Removes a random modifier and augments a [ItemRarity|Rare] item with a new random modifier")
            && help.contains("rare item"),
        VAAL => description.contains("unpredictably") && description.contains("Corrupts") && help.contains("cannot be modified again"),
        CHANCE => description.contains("[ItemRarity|Normal] item to [ItemRarity|Unique] rarity or destroys it") && help.contains("normal item"),
        ARCHITECT => description.contains("[Corrupted] [Equipment] or [Jewel] item unpredictably or destroys it") && help.contains("on a corrupted item"),
        _ => false,
    };
    if !supported {
        return Err("Pinned currency help no longer matches reviewed behavior".into());
    }
    Ok(CurrencyEvidence {
        native_id: id.into(),
        name,
        description: description.into(),
        help: help.into(),
    })
}
fn annul_omen(c: &Connection, omen: ActiveSideOmen) -> Result<CurrencyEvidence, LoadError> {
    let id = omen.native_id();
    let (name, json): (String, String) = c.query_row(
        "SELECT name,detail_json FROM entries WHERE id=?1 AND category='Omen'",
        [id],
        |r| Ok((r.get(0)?, r.get(1)?)),
    )?;
    let detail: Value = serde_json::from_str(&json)?;
    let description = detail["properties"]["description"]
        .as_str()
        .ok_or("Missing Omen description")?;
    let help = detail["properties"]["directions"]
        .as_str()
        .ok_or("Missing Omen directions")?;
    let expected = match omen.side() {
        Side::Prefix => "Orb of Annulment will remove only prefix modifiers",
        Side::Suffix => "Orb of Annulment will remove only suffix modifiers",
    };
    if detail["state"] != "released"
        || description.split_whitespace().collect::<Vec<_>>().join(" ")
            != format!("While this item is active in your inventory your next {expected}")
        || help
            != "Right click this item in your inventory to set it to be active. This item is consumed when triggered."
    {
        return Err(
            "The pinned Omen no longer matches the reviewed activation and removal rule".into(),
        );
    }
    Ok(CurrencyEvidence {
        native_id: id.into(),
        name,
        description: description.into(),
        help: help.into(),
    })
}

/// Reuse one verified, local catalog while validating a batch of equipment slots.
/// This is scoped to the batch: open it again for a new independent import.
pub struct VerifiedSources<'a> {
    release: &'a Path,
}
impl<'a> VerifiedSources<'a> {
    pub fn open(release: &'a Path) -> Result<Self, LoadError> {
        catalog::verify(release).map_err(|e| format!("Unverified crafting data: {e}"))?;
        Ok(Self { release })
    }
    pub fn pool(&self, base_id: &str) -> Result<Pool, LoadError> {
        Pool::load_verified(self.release, base_id)
    }
}
impl Pool {
    /// Checks the seed manifest and semantic anchor. Connections are read-only.
    pub fn load(release: &Path, base_id: &str) -> Result<Self, LoadError> {
        VerifiedSources::open(release)?.pool(base_id)
    }
    fn load_verified(release: &Path, base_id: &str) -> Result<Self, LoadError> {
        let base = ro(&release.join("base-items.sqlite"))?;
        let (base_name, category, detail): (String, String, String) = base.query_row(
            "SELECT name,category,detail_json FROM entries WHERE id=?1",
            [base_id],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
        )?;
        let d: Value = serde_json::from_str(&detail)?;
        if !ordinary_planning_category(&category) || d["state"] != "released" {
            return Err(
                "Base category/release state is outside the verified ordinary-equipment scope"
                    .into(),
            );
        }
        let tags = d["tags"]
            .as_array()
            .ok_or("Missing base tags")?
            .iter()
            .filter_map(Value::as_str)
            .collect::<BTreeSet<_>>();
        let link = ro(&release.join("item-pools.sqlite"))?;
        let native_pool_id: String = link.query_row(
            "SELECT pool_id FROM base_pool WHERE base_id=?1",
            [base_id],
            |r| r.get(0),
        )?;
        let mut query=link.prepare("SELECT mod_id,generation,family,required_level FROM pool_mods WHERE pool_id=?1 AND generation IN ('prefix','suffix') ORDER BY mod_id")?;
        let mut prefixes = ro(&release.join(Side::Prefix.file()))?;
        let mut suffixes = ro(&release.join(Side::Suffix.file()))?;
        let entries = query.query_map([native_pool_id.as_str()], |r| {
            Ok((
                r.get::<_, String>(0)?,
                r.get::<_, String>(1)?,
                r.get::<_, String>(2)?,
                r.get::<_, u16>(3)?,
            ))
        })?;
        let mut out = BTreeMap::new();
        for row in entries {
            let (id, kind, family, item_level) = row?;
            let side = Side::parse(&kind).ok_or("Unsupported modifier generation")?;
            let db = if side == Side::Prefix {
                &mut prefixes
            } else {
                &mut suffixes
            };
            let rec: Option<(String, String)> = db
                .prepare_cached("SELECT name,detail_json FROM entries WHERE id=?1")?
                .query_row([id.as_str()], |r| Ok((r.get(0)?, r.get(1)?)))
                .optional()?;
            let (text, details) = rec.ok_or("Broken native pool: affix body missing")?;
            let details: Value = serde_json::from_str(&details)?;
            if details["generation"] != kind || family.is_empty() {
                return Err("Native affix generation/group metadata mismatch".into());
            }
            let groups = details["groups"]
                .as_array()
                .ok_or("Missing native affix groups")?
                .iter()
                .filter_map(Value::as_str)
                .map(str::to_owned)
                .collect();
            let affix = Affix {
                id: id.clone(),
                text,
                side,
                family,
                groups,
                item_level,
                rolls: bounds(&details),
            };
            let eligible = positive_tag(&details, &tags);
            if out.insert(id, Entry { affix, eligible }).is_some() {
                return Err("Duplicate native affix row".into());
            }
        }
        if out.is_empty() {
            return Err("No ordinary native mod pool available".into());
        }
        Ok(Self {
            corruption_sources: load_corruption_sources(release, &tags).map_err(|e| e.to_string()),
            chance_protection_omen: hazard_outcomes::load_chance_protection(&base).ok(),
            base_id: base_id.into(),
            base_name,
            category,
            native_pool_id,
            currencies: CURRENCIES
                .into_iter()
                .map(|id| Ok((id.into(), currency(&base, id)?)))
                .collect::<Result<_, LoadError>>()?,
            annul_omens: [
                ActiveSideOmen::SinistralAnnulment,
                ActiveSideOmen::DextralAnnulment,
            ]
            .into_iter()
            .filter_map(|omen| {
                annul_omen(&base, omen)
                    .ok()
                    .map(|evidence| (omen.native_id(), evidence))
            })
            .collect(),
            entries: out,
        })
    }
    pub fn natural_affixes(&self) -> impl Iterator<Item = &Affix> {
        self.entries
            .values()
            .filter(|v| v.eligible == Eligibility::Positive)
            .map(|v| &v.affix)
    }
    /// Every pool affix regardless of eligibility. Display lookups (side,
    /// title) must resolve recorded or crafted affixes that are currently
    /// ineligible for new additions; eligibility never changes an affix's
    /// native side or text.
    pub fn all_affixes(&self) -> impl Iterator<Item = &Affix> {
        self.entries.values().map(|v| &v.affix)
    }
}
fn roll_valid(rows: &Option<Vec<RollBound>>, values: &[i64]) -> bool {
    rows.as_ref().is_some_and(|a| {
        !a.is_empty()
            && a.len() == values.len()
            && a.iter()
                .zip(values)
                .all(|(q, v)| (q.min..=q.max).contains(v))
    })
}
struct Occupied<'a> {
    families: BTreeSet<&'a str>,
    groups: BTreeSet<&'a str>,
    selected: BTreeSet<&'a str>,
    counts: [u8; 2],
}
fn validate_base(pool: &Pool, item: &Item) -> Result<(), Block> {
    if pool.base_id != item.base_id {
        return Err(Block::BaseMismatch);
    }
    if !(1..=100).contains(&item.item_level) {
        return Err(Block::InvalidItemLevel);
    }
    if item.corrupted {
        return Err(Block::Corrupted);
    }
    if item.mirrored {
        return Err(Block::Mirrored);
    }
    if item.special_or_unknown_state {
        return Err(Block::SpecialOrUnknownState);
    }
    Ok(())
}
fn exact_rarity(item: &Item, expected: Rarity) -> Result<(), Block> {
    if item.rarity != expected {
        return Err(Block::WrongRarity {
            expected,
            actual: item.rarity,
        });
    }
    Ok(())
}
fn occupation<'a>(pool: &'a Pool, item: &'a Item) -> Result<Occupied<'a>, Block> {
    let (min_count, max_count, side_cap) = match item.rarity {
        Rarity::Magic => (0, 2, 1),
        Rarity::Rare => (0, 6, 3),
        Rarity::Normal => (0, 0, 0),
        Rarity::Unique => return Err(Block::InvalidStartingCount),
    };
    if !(min_count..=max_count).contains(&item.explicits.len()) {
        return Err(Block::InvalidStartingCount);
    }
    let mut families = BTreeSet::<&str>::new();
    let mut groups = BTreeSet::<&str>::new();
    let mut selected = BTreeSet::<&str>::new();
    let mut counts = [0u8; 2];
    for existing in &item.explicits {
        let id = existing.id.as_str();
        let record = pool
            .entries
            .get(id)
            .ok_or_else(|| Block::UnknownExistingAffix(existing.id.clone()))?;
        let e = &record.affix;
        if !selected.insert(id) {
            return Err(Block::DuplicateExistingAffix(existing.id.clone()));
        }
        if e.item_level > item.item_level || record.eligible != Eligibility::Positive {
            return Err(Block::InvalidExistingAffix(existing.id.clone()));
        }
        if !roll_valid(&e.rolls, &existing.rolls) {
            return Err(Block::InvalidExistingRolls(existing.id.clone()));
        }
        if !families.insert(&e.family) || e.groups.iter().any(|g| groups.contains(g.as_str())) {
            return Err(Block::GroupOrFamilyConflict(existing.id.clone()));
        }
        groups.extend(e.groups.iter().map(String::as_str));
        let count = &mut counts[e.side.ordinal()];
        *count += 1;
        if *count > side_cap {
            return Err(Block::StartingSideOverCap(e.side));
        }
    }
    Ok(Occupied {
        families,
        groups,
        selected,
        counts,
    })
}
fn build_candidates(
    pool: &Pool,
    item: &Item,
    state: &Occupied<'_>,
    cap: u8,
) -> (Vec<Affix>, Vec<Excluded>) {
    let mut candidates = Vec::new();
    let mut excluded = Vec::new();
    for record in pool.entries.values() {
        let a = &record.affix;
        let mut why = Vec::new();
        if a.item_level > item.item_level {
            why.push(Exclusion::ItemLevel {
                required: a.item_level,
            });
        }
        if state.counts[a.side.ordinal()] >= cap {
            why.push(Exclusion::SlotsFull(a.side));
        }
        if state.selected.contains(a.id.as_str()) {
            why.push(Exclusion::AlreadyPresent);
        }
        if state.families.contains(a.family.as_str()) {
            why.push(Exclusion::ConflictingFamily(a.family.clone()));
        }
        for g in &a.groups {
            if state.groups.contains(g.as_str()) {
                why.push(Exclusion::ConflictingGroup(g.clone()));
            }
        }
        match record.eligible {
            Eligibility::Positive => {}
            Eligibility::Zero => why.push(Exclusion::NativeTagIneligible),
            Eligibility::Unknown => why.push(Exclusion::UnverifiedNativeEligibility),
        }
        if why.is_empty() {
            candidates.push(a.clone());
        } else {
            excluded.push(Excluded {
                id: a.id.clone(),
                side: a.side,
                why,
            });
        }
    }
    (candidates, excluded)
}
fn provenance(pool: &Pool, id: &str) -> Provenance {
    Provenance {
        ruleset: RULESET,
        dataset: catalog::DATASET,
        native_pool_id: pool.native_pool_id.clone(),
        currency: pool.currencies[id].clone(),
    }
}
pub fn preview(pool: &Pool, item: &Item, op: Operation) -> Result<Preview, Block> {
    validate_base(pool, item)?;
    exact_rarity(item, op.required_rarity())?;
    let state = occupation(pool, item)?;
    if state.counts == [3, 3] {
        return Err(Block::Full);
    }
    let (candidates, excluded) = build_candidates(pool, item, &state, 3);
    if candidates.is_empty() {
        return Err(Block::NoKnownCandidate);
    }
    Ok(Preview {
        operation: op,
        result_rarity: Rarity::Rare,
        prefixes: state.counts[0],
        suffixes: state.counts[1],
        candidates,
        excluded,
        provenance: provenance(pool, op.currency_id()),
    })
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ExtendedOperation {
    Transmutation,
    Augmentation,
    Annulment,
    Chaos,
}
impl ExtendedOperation {
    pub fn currency_id(self) -> &'static str {
        match self {
            Self::Transmutation => TRANSMUTATION,
            Self::Augmentation => AUGMENTATION,
            Self::Annulment => ANNUL,
            Self::Chaos => CHAOS,
        }
    }
}
#[derive(Clone, Debug)]
pub struct ExtendedPreview {
    pub operation: ExtendedOperation,
    pub result_rarity: Rarity,
    pub removals: Vec<RecordedAffix>,
    pub removal_selected: Option<RecordedAffix>,
    /// Exact checked post-removal add candidates, or candidates for an add-only action.
    pub additions: Vec<Affix>,
    pub excluded: Vec<Excluded>,
    /// Removed-family/group repeats without a verified server rule are deliberately not selectable.
    pub withheld_repeat_candidates: Vec<Affix>,
    pub provenance: Provenance,
}
impl ExtendedPreview {
    pub fn has_verified_server_odds(&self) -> bool {
        false
    }
}
#[derive(Clone, Debug)]
pub struct ExtendedBranch {
    pub before: Item,
    pub after: Item,
    pub removed: Option<RecordedAffix>,
    pub added: Option<RecordedAffix>,
    pub provenance: Provenance,
    pub note: &'static str,
}
/// For Chaos, first preview without a removal to get explicit removals, then preview once
/// with a chosen explicit ID to get its exact checked replacement pool.
pub fn preview_extended(
    pool: &Pool,
    item: &Item,
    op: ExtendedOperation,
    removal: Option<&str>,
) -> Result<ExtendedPreview, Block> {
    validate_base(pool, item)?;
    let result_rarity = match op {
        ExtendedOperation::Transmutation => {
            exact_rarity(item, Rarity::Normal)?;
            Rarity::Magic
        }
        ExtendedOperation::Augmentation => {
            exact_rarity(item, Rarity::Magic)?;
            Rarity::Magic
        }
        ExtendedOperation::Annulment => {
            if !matches!(item.rarity, Rarity::Magic | Rarity::Rare) {
                return Err(Block::WrongRarityForAnnulment(item.rarity));
            }
            item.rarity
        }
        ExtendedOperation::Chaos => {
            exact_rarity(item, Rarity::Rare)?;
            Rarity::Rare
        }
    };
    let base = occupation(pool, item)?;
    let mut p = ExtendedPreview {
        operation: op,
        result_rarity,
        removals: Vec::new(),
        removal_selected: None,
        additions: Vec::new(),
        excluded: Vec::new(),
        withheld_repeat_candidates: Vec::new(),
        provenance: Provenance {
            ruleset: EXTENDED_RULESET,
            ..provenance(pool, op.currency_id())
        },
    };
    let can_remove = matches!(op, ExtendedOperation::Annulment | ExtendedOperation::Chaos);
    if !can_remove && removal.is_some() {
        return Err(Block::InvalidBranchShape);
    }
    if can_remove {
        if item.explicits.is_empty() {
            return Err(Block::NoRemovableAffix);
        }
        p.removals = item.explicits.clone();
        let Some(id) = removal else {
            return Ok(p);
        };
        let selected = item
            .explicits
            .iter()
            .find(|a| a.id == id)
            .ok_or_else(|| Block::IneligibleChoice(id.into()))?;
        p.removal_selected = Some(selected.clone());
        if op == ExtendedOperation::Annulment {
            return Ok(p);
        }
        let mut scratch = item.clone();
        scratch.explicits.retain(|a| a.id != id);
        let occupied = occupation(pool, &scratch)?;
        let (additions, excluded) = build_candidates(pool, &scratch, &occupied, 3);
        let removed = &pool.entries[id].affix;
        for a in additions {
            if a.family == removed.family
                || a.id == id
                || a.groups.iter().any(|g| removed.groups.contains(g))
            {
                p.withheld_repeat_candidates.push(a);
            } else {
                p.additions.push(a);
            }
        }
        p.excluded = excluded;
    } else {
        if base.counts == [1, 1] {
            return Err(Block::Full);
        }
        (p.additions, p.excluded) = build_candidates(pool, item, &base, 1);
        if p.additions.is_empty() {
            return Err(Block::NoKnownCandidate);
        }
    }
    Ok(p)
}
pub fn choose_extended(
    pool: &Pool,
    item: &Item,
    op: ExtendedOperation,
    removal: Option<&str>,
    addition: Option<(&str, &[i64])>,
) -> Result<ExtendedBranch, Block> {
    let needs_removal = matches!(op, ExtendedOperation::Chaos | ExtendedOperation::Annulment);
    let needs_addition = op != ExtendedOperation::Annulment;
    if needs_removal != removal.is_some() || needs_addition != addition.is_some() {
        return Err(Block::InvalidBranchShape);
    }
    let p = preview_extended(pool, item, op, removal)?;
    let mut after = item.clone();
    if let Some(id) = removal {
        after.explicits.retain(|a| a.id != id);
    }
    let added = if let Some((id, v)) = addition {
        let a = p
            .additions
            .iter()
            .find(|a| a.id == id)
            .ok_or_else(|| Block::IneligibleChoice(id.into()))?;
        if !a.can_choose_record() {
            return Err(Block::UnknownRollCoupling(id.into()));
        }
        if !roll_valid(&a.rolls, v) {
            return Err(Block::RollOutsideBounds(id.into()));
        }
        let a = RecordedAffix {
            id: id.into(),
            rolls: v.to_vec(),
        };
        after.explicits.push(a.clone());
        Some(a)
    } else {
        None
    };
    after.rarity = p.result_rarity;
    Ok(ExtendedBranch {
        before: item.clone(),
        after,
        removed: p.removal_selected,
        added,
        provenance: p.provenance,
        note: "Deliberately selected checked branch, not sampled; no server odds.",
    })
}

#[derive(Clone, Debug)]
pub struct SingletonOmenBranch {
    pub after: Item,
    pub removed: RecordedAffix,
    pub omen: CurrencyEvidence,
    pub annulment: CurrencyEvidence,
}

/// Replays the one possible ordinary removal conditional on a successful
/// application with the explicitly named sole active Omen. No game inventory is
/// read, no charges are changed, and multiple candidates are never sampled.
pub fn singleton_omen_annulment(
    pool: &Pool,
    item: &Item,
    active_omen: ActiveSideOmen,
) -> Result<SingletonOmenBranch, Block> {
    let preview = preview_extended(pool, item, ExtendedOperation::Annulment, None)?;
    let omen = pool
        .annul_omens
        .get(active_omen.native_id())
        .ok_or(Block::OmenEvidenceUnavailable)?;
    let eligible = preview
        .removals
        .iter()
        .filter(|row| {
            pool.entries
                .get(&row.id)
                .is_some_and(|e| e.affix.side == active_omen.side())
        })
        .collect::<Vec<_>>();
    let [only] = eligible.as_slice() else {
        return Err(Block::OmenSideNotSingleton {
            side: active_omen.side(),
            removable: eligible.len(),
        });
    };
    let applied = choose_extended(
        pool,
        item,
        ExtendedOperation::Annulment,
        Some(&only.id),
        None,
    )?;
    Ok(SingletonOmenBranch {
        after: applied.after,
        removed: (*only).clone(),
        omen: omen.clone(),
        annulment: preview.provenance.currency,
    })
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Hazard {
    Vaal,
    Chance,
    Architect,
}
#[derive(Clone, Debug)]
pub struct HazardEvidence {
    pub currency: CurrencyEvidence,
    pub known: &'static str,
    pub unverified: &'static str,
}
/// Evidence only: no input item changes and no invented outcome tables.
pub fn hazard_evidence(pool: &Pool, hazard: Hazard) -> HazardEvidence {
    let (id, known, unverified) = match hazard {
        Hazard::Vaal => (
            VAAL,
            "Successful application corrupts the eligible item.",
            "No exact corruption pool, branch guarantees, item-specific odds, or destruction path is modeled.",
        ),
        Hazard::Chance => (
            CHANCE,
            "The pinned currency names both eligible Normal-to-Unique upgrade and destruction.",
            "Unique target pool, eligibility for a specific base, and odds are not modeled; destruction is available only as a conditional, non-applicable what-if.",
        ),
        Hazard::Architect => (
            ARCHITECT,
            "The pinned currency requires a corrupted target and names possible destruction.",
            "No verified complete corrupted-equipment/Jewel outcomes, per-item eligibility, or odds are modeled; destruction is available only as a conditional, non-applicable what-if.",
        ),
    };
    HazardEvidence {
        currency: pool.currencies[id].clone(),
        known,
        unverified,
    }
}
/// Version-pinned modifier record, not a confirmed currency outcome.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct CorruptionSource {
    pub id: String,
    pub text: String,
    pub required_level: u16,
    pub matching_tag: String,
    pub stats: Vec<RollBound>,
}

fn load_corruption_sources(
    release: &Path,
    tags: &BTreeSet<&str>,
) -> Result<Vec<CorruptionSource>, LoadError> {
    let source = ro(&release.join("special-mods.sqlite"))?;
    let mut statement = source.prepare(
        "SELECT id,name,detail_json FROM entries WHERE category='Corrupted' ORDER BY id",
    )?;
    let mut out = Vec::new();
    for row in statement.query_map([], |r| {
        Ok((
            r.get::<_, String>(0)?,
            r.get::<_, String>(1)?,
            r.get::<_, String>(2)?,
        ))
    })? {
        let (id, text, json) = row?;
        let detail: Value = serde_json::from_str(&json)?;
        if detail["generation"] != "corrupted" {
            return Err("Corrupted source category metadata changed".into());
        }
        if detail["domain"] != "item" || positive_tag(&detail, tags) != Eligibility::Positive {
            continue;
        }
        let matching_tag = detail["weights"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|row| row["tag"].as_str())
            .find(|tag| tags.contains(tag))
            .ok_or("Missing positive tag match")?;
        // A broad default row cannot establish even a class-specific reference
        // (the pinned table includes Jewel rows with a positive default).
        if matching_tag == "default" {
            continue;
        }
        let required_level = detail["itemLevel"]
            .as_u64()
            .and_then(|n| u16::try_from(n).ok())
            .ok_or("Missing corrupted source item level")?;
        let stats = bounds(&detail)
            .filter(|b| !b.is_empty())
            .ok_or("Missing corrupted source native stat bounds")?;
        out.push(CorruptionSource {
            id,
            text,
            required_level,
            matching_tag: matching_tag.into(),
            stats,
        });
    }
    Ok(out)
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum HazardScope<'a> {
    Blocked(String),
    Unverified(&'static str),
    CorruptionReferences(Vec<&'a CorruptionSource>),
}

/// Known target restrictions and possibly relevant source rows, without
/// inferring currency applicability, branch membership, probabilities or effects.
pub fn inspect_hazard<'a>(pool: &'a Pool, item: &Item, hazard: Hazard) -> HazardScope<'a> {
    if pool.base_id != item.base_id {
        return HazardScope::Blocked(Block::BaseMismatch.to_string());
    }
    if !(1..=100).contains(&item.item_level) {
        return HazardScope::Blocked(Block::InvalidItemLevel.to_string());
    }
    if item.mirrored {
        return HazardScope::Blocked("Mirrored targets are not inspected or simulated.".into());
    }
    if item.special_or_unknown_state {
        return HazardScope::Blocked(Block::SpecialOrUnknownState.to_string());
    }
    match hazard {
        Hazard::Vaal | Hazard::Chance if item.corrupted => HazardScope::Blocked(
            "Already corrupted: this ordinary-currency scenario is blocked.".into(),
        ),
        Hazard::Chance if item.rarity != Rarity::Normal => {
            HazardScope::Blocked("Orb of Chance requires a Normal item.".into())
        }
        Hazard::Architect if !item.corrupted => HazardScope::Blocked(
            "Architect's Orb requires a corrupted equipment item or jewel.".into(),
        ),
        Hazard::Chance => match occupation(pool, item) {
            Ok(_) => HazardScope::Unverified(
                "The base-specific Chance target list and restrictions are not pinned.",
            ),
            Err(block) => HazardScope::Blocked(block.to_string()),
        },
        Hazard::Architect => HazardScope::Unverified(
            "The exact corrupted target state and permitted Architect branches are not pinned.",
        ),
        Hazard::Vaal if item.rarity == Rarity::Unique => HazardScope::Unverified(
            "The exact Unique variant and its corruption restrictions are not represented.",
        ),
        Hazard::Vaal => {
            if let Err(block) = occupation(pool, item) {
                return HazardScope::Blocked(block.to_string());
            }
            match &pool.corruption_sources {
                Ok(rows) => HazardScope::CorruptionReferences(
                    rows.iter()
                        .filter(|row| row.required_level <= item.item_level)
                        .collect(),
                ),
                Err(_) => HazardScope::Unverified(
                    "The local corruption modifier records could not be verified.",
                ),
            }
        }
    }
}

pub fn choose_branch(
    pool: &Pool,
    item: &Item,
    op: Operation,
    affix_id: &str,
    rolls: &[i64],
) -> Result<Branch, Block> {
    let p = preview(pool, item, op)?;
    let affix = p
        .candidates
        .into_iter()
        .find(|a| a.id == affix_id)
        .ok_or_else(|| Block::IneligibleChoice(affix_id.into()))?;
    if !affix.can_choose_record() {
        return Err(Block::UnknownRollCoupling(affix_id.into()));
    }
    if !roll_valid(&affix.rolls, rolls) {
        return Err(Block::RollOutsideBounds(affix_id.into()));
    }
    let added = RecordedAffix {
        id: affix_id.into(),
        rolls: rolls.to_vec(),
    };
    let mut after = item.clone();
    after.rarity = p.result_rarity;
    after.explicits.push(added.clone());
    Ok(Branch {
        before: item.clone(),
        after,
        added,
        affix,
        provenance: p.provenance,
        note: "Selected what-if branch. No random crafting result or server probability.",
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    fn affix(
        id: &str,
        side: Side,
        family: &str,
        group: &str,
        lv: u16,
        n: (i64, i64),
    ) -> (String, Entry) {
        (
            id.into(),
            Entry {
                eligible: Eligibility::Positive,
                affix: Affix {
                    id: id.into(),
                    text: id.into(),
                    side,
                    family: family.into(),
                    groups: vec![group.into()],
                    item_level: lv,
                    rolls: Some(vec![RollBound {
                        stat_id: "demo".into(),
                        min: n.0,
                        max: n.1,
                    }]),
                },
            },
        )
    }
    fn fixtures() -> Pool {
        let rows = [
            affix("p1", Side::Prefix, "family_1", "g1", 1, (1, 1)),
            affix("p2", Side::Prefix, "family_1", "g1", 30, (4, 8)),
            affix("p3", Side::Prefix, "family_3", "g1", 1, (3, 6)),
            affix("p4", Side::Prefix, "family_4", "g4", 1, (7, 7)),
            affix("p5", Side::Prefix, "family_5", "g5", 1, (5, 5)),
            affix("p6", Side::Prefix, "family_6", "g6", 40, (12, 19)),
            affix("s1", Side::Suffix, "family_7", "g7", 1, (2, 2)),
            affix("s2", Side::Suffix, "family_8", "g8", 40, (9, 10)),
            affix("s3", Side::Suffix, "family_9", "g9", 1, (11, 11)),
            affix("s4", Side::Suffix, "family_10", "g10", 1, (20, 20)),
        ];
        Pool {
            corruption_sources: Ok(Vec::new()),
            chance_protection_omen: None,
            base_id: "test".into(),
            base_name: "Test".into(),
            category: "Wands".into(),
            native_pool_id: "test".into(),
            entries: rows.into(),
            annul_omens: BTreeMap::new(),
            currencies: CURRENCIES
                .into_iter()
                .map(|id| {
                    (
                        id.into(),
                        CurrencyEvidence {
                            native_id: id.into(),
                            name: "fixture".into(),
                            description: String::new(),
                            help: String::new(),
                        },
                    )
                })
                .collect(),
        }
    }
    fn roll(id: &str, value: i64) -> RecordedAffix {
        RecordedAffix {
            id: id.into(),
            rolls: vec![value],
        }
    }
    #[test]
    fn hazard_inspection_enforces_known_locks_without_sampling_or_mutation() {
        let pool = Pool::load(
            &catalog::default_release(),
            "Metadata/Items/Weapons/OneHandWeapons/Wands/FourWand2",
        )
        .unwrap();
        let normal = Item::ordinary(&pool.base_id, 84, Rarity::Normal, vec![]);
        let before = normal.clone();
        let HazardScope::CorruptionReferences(rows) = inspect_hazard(&pool, &normal, Hazard::Vaal)
        else {
            panic!("Missing pinned corruption references")
        };
        let row = rows
            .iter()
            .find(|r| r.id == "mod:CorruptionIncreasedCastSpeed1")
            .unwrap();
        assert_eq!((row.matching_tag.as_str(), row.required_level), ("wand", 1));
        assert_eq!(
            row.stats,
            [RollBound {
                stat_id: "base_cast_speed_+%".into(),
                min: 10,
                max: 15
            }]
        );
        assert!(rows.iter().all(|r| !r.id.contains("Jewel")
            && !r.id.contains("Monster")
            && r.matching_tag != "default"));
        assert!(!rows.iter().any(|r| r.id == "mod:CorruptionAllResistances1"));
        assert_eq!(normal, before);
        assert!(matches!(
            inspect_hazard(&pool, &normal, Hazard::Chance),
            HazardScope::Unverified(_)
        ));
        assert!(matches!(
            inspect_hazard(&pool, &normal, Hazard::Architect),
            HazardScope::Blocked(_)
        ));
        let mut locked = normal.clone();
        locked.corrupted = true;
        assert!(matches!(
            inspect_hazard(&pool, &locked, Hazard::Vaal),
            HazardScope::Blocked(_)
        ));
        assert!(matches!(
            inspect_hazard(&pool, &locked, Hazard::Architect),
            HazardScope::Unverified(_)
        ));
        let mut mirrored = normal.clone();
        mirrored.mirrored = true;
        for hazard in [Hazard::Vaal, Hazard::Chance, Hazard::Architect] {
            assert!(matches!(
                inspect_hazard(&pool, &mirrored, hazard),
                HazardScope::Blocked(_)
            ));
        }
        let mut rare = normal.clone();
        rare.rarity = Rarity::Rare;
        assert!(matches!(
            inspect_hazard(&pool, &rare, Hazard::Chance),
            HazardScope::Blocked(_)
        ));
        rare.rarity = Rarity::Unique;
        assert!(matches!(
            inspect_hazard(&pool, &rare, Hazard::Vaal),
            HazardScope::Unverified(_)
        ));
    }

    #[test]
    fn regal_preserves_exact_existing_and_checks_tiers_conflicts_and_endpoints() {
        let pool = fixtures();
        let item = Item::ordinary(
            "test",
            39,
            Rarity::Magic,
            vec![roll("p1", 1), roll("s1", 2)],
        );
        let p = preview(&pool, &item, Operation::Regal).unwrap();
        assert_eq!(
            p.candidates
                .iter()
                .map(|a| a.id.as_str())
                .collect::<Vec<_>>(),
            ["p4", "p5", "s3", "s4"]
        );
        assert!(
            p.excluded
                .iter()
                .find(|a| a.id == "p3")
                .unwrap()
                .why
                .contains(&Exclusion::ConflictingGroup("g1".into()))
        );
        assert!(
            p.excluded
                .iter()
                .find(|a| a.id == "p2")
                .unwrap()
                .why
                .contains(&Exclusion::ConflictingFamily("family_1".into()))
        );
        assert!(
            p.excluded
                .iter()
                .find(|a| a.id == "s2")
                .unwrap()
                .why
                .contains(&Exclusion::ItemLevel { required: 40 })
        );
        assert!(!p.has_verified_server_odds());
        let next = choose_branch(&pool, &item, Operation::Regal, "p4", &[7]).unwrap();
        assert_eq!(next.before, item);
        assert_eq!(next.after.rarity, Rarity::Rare);
        assert_eq!(next.after.explicits[..2], item.explicits);
        assert!(matches!(
            choose_branch(&pool, &item, Operation::Regal, "p4", &[8]),
            Err(Block::RollOutsideBounds(_))
        ));
        let mut later = item.clone();
        later.item_level = 40;
        assert!(choose_branch(&pool, &later, Operation::Regal, "s2", &[10]).is_ok());
    }
    #[test]
    fn rare_side_caps_unknown_and_special_locks() {
        let mut pool = fixtures();
        pool.entries.get_mut("s2").unwrap().eligible = Eligibility::Unknown;
        let mut item = Item::ordinary(
            "test",
            40,
            Rarity::Rare,
            vec![roll("p1", 1), roll("p4", 7), roll("p5", 5), roll("s1", 2)],
        );
        let p = preview(&pool, &item, Operation::Exalted).unwrap();
        assert_eq!(
            p.candidates
                .iter()
                .map(|a| a.id.as_str())
                .collect::<Vec<_>>(),
            ["s3", "s4"]
        );
        assert!(
            p.excluded
                .iter()
                .find(|a| a.id == "s2")
                .unwrap()
                .why
                .contains(&Exclusion::UnverifiedNativeEligibility)
        );
        assert!(
            p.excluded
                .iter()
                .find(|a| a.id == "p6")
                .unwrap()
                .why
                .contains(&Exclusion::SlotsFull(Side::Prefix))
        );
        item.explicits.extend([roll("s3", 11), roll("s4", 20)]);
        assert!(matches!(
            preview(&pool, &item, Operation::Exalted),
            Err(Block::Full)
        ));
        item.corrupted = true;
        assert!(matches!(
            preview(&pool, &item, Operation::Exalted),
            Err(Block::Corrupted)
        ));
        item.corrupted = false;
        item.mirrored = true;
        assert!(matches!(
            preview(&pool, &item, Operation::Exalted),
            Err(Block::Mirrored)
        ));
        item.mirrored = false;
        item.special_or_unknown_state = true;
        assert!(matches!(
            preview(&pool, &item, Operation::Exalted),
            Err(Block::SpecialOrUnknownState)
        ));
    }
    #[test]
    fn known_rarity_is_not_inferred_from_modifier_count() {
        let pool = fixtures();
        // An existing item's rarity comes from the item, not the count after prior crafting.
        let blank_rare = Item::ordinary("test", 40, Rarity::Rare, vec![]);
        assert!(preview(&pool, &blank_rare, Operation::Exalted).is_ok());
        let blank_magic = Item::ordinary("test", 40, Rarity::Magic, vec![]);
        let upgraded = choose_branch(&pool, &blank_magic, Operation::Regal, "p1", &[1]).unwrap();
        assert_eq!(upgraded.after.explicits.len(), 1);
        assert!(preview(&pool, &upgraded.after, Operation::Exalted).is_ok());
        let normal = Item::ordinary("test", 40, Rarity::Normal, vec![]);
        assert!(matches!(
            preview(&pool, &normal, Operation::Regal),
            Err(Block::WrongRarity { .. })
        ));
    }
    #[test]
    fn extended_bone_wand_transmute_augment_chaos_annul() {
        let pool = Pool::load(
            &catalog::default_release(),
            "Metadata/Items/Weapons/OneHandWeapons/Wands/FourWand2",
        )
        .unwrap();
        assert_eq!(pool.native_pool_id, "519");
        let s = "mod:IncreasedCastSpeed6";
        let t = "mod:MoreSpellDamageOnWeapon8";
        let start = Item::ordinary(pool.base_id.clone(), 80, Rarity::Normal, Vec::new());
        let magic = choose_extended(
            &pool,
            &start,
            ExtendedOperation::Transmutation,
            None,
            Some((s, &[27])),
        )
        .unwrap();
        assert_eq!(magic.after.rarity, Rarity::Magic);
        assert!(magic.removed.is_none());
        assert_eq!(magic.after.explicits, [roll(s, 27)]);
        assert_eq!(magic.provenance.currency.native_id, TRANSMUTATION);
        let options =
            preview_extended(&pool, &magic.after, ExtendedOperation::Augmentation, None).unwrap();
        assert!(options.additions.iter().all(|a| a.side == Side::Prefix));
        assert!(
            options
                .excluded
                .iter()
                .find(|r| r.id == s)
                .unwrap()
                .why
                .contains(&Exclusion::SlotsFull(Side::Suffix))
        );
        assert!(!options.has_verified_server_odds());
        let mut too_low = magic.after.clone();
        too_low.item_level = 79;
        assert!(
            preview_extended(&pool, &too_low, ExtendedOperation::Augmentation, None)
                .unwrap()
                .excluded
                .iter()
                .find(|a| a.id == t)
                .unwrap()
                .why
                .contains(&Exclusion::ItemLevel { required: 80 })
        );
        let augmented = choose_extended(
            &pool,
            &magic.after,
            ExtendedOperation::Augmentation,
            None,
            Some((t, &[57])),
        )
        .unwrap();
        assert_eq!(augmented.after.explicits, [roll(s, 27), roll(t, 57)]);
        assert_eq!(
            preview_extended(
                &pool,
                &augmented.after,
                ExtendedOperation::Augmentation,
                None
            )
            .unwrap_err(),
            Block::Full
        );
        let first = preview(&pool, &augmented.after, Operation::Regal)
            .unwrap()
            .candidates
            .into_iter()
            .find(|a| a.can_choose_record())
            .unwrap();
        let endpoints = |a: &Affix| {
            a.rolls
                .as_ref()
                .unwrap()
                .iter()
                .map(|b| b.min)
                .collect::<Vec<_>>()
        };
        let rare = choose_branch(
            &pool,
            &augmented.after,
            Operation::Regal,
            &first.id,
            &endpoints(&first),
        )
        .unwrap()
        .after;
        let rm = preview_extended(&pool, &rare, ExtendedOperation::Chaos, None).unwrap();
        assert_eq!(rm.removals.len(), 3);
        assert!(rm.additions.is_empty());
        let repl = preview_extended(&pool, &rare, ExtendedOperation::Chaos, Some(t)).unwrap();
        assert!(repl.withheld_repeat_candidates.iter().any(|a| a.id == t));
        assert!(
            repl.excluded
                .iter()
                .find(|a| a.id == s)
                .unwrap()
                .why
                .contains(&Exclusion::AlreadyPresent)
        );
        let next = repl
            .additions
            .iter()
            .find(|a| a.can_choose_record())
            .unwrap();
        let next_values = endpoints(next);
        let after = choose_extended(
            &pool,
            &rare,
            ExtendedOperation::Chaos,
            Some(t),
            Some((&next.id, &next_values)),
        )
        .unwrap();
        assert_eq!(after.removed, Some(roll(t, 57)));
        assert_eq!(after.added.as_ref().unwrap().id, next.id);
        assert_eq!(after.after.rarity, Rarity::Rare);
        assert_eq!(after.after.explicits.len(), 3);
        assert_eq!(after.after.explicits[0], roll(s, 27));
        assert_eq!(after.after.explicits[1].id, first.id);
        assert_eq!(
            choose_extended(
                &pool,
                &rare,
                ExtendedOperation::Chaos,
                Some(t),
                Some((t, &[57]))
            )
            .unwrap_err(),
            Block::IneligibleChoice(t.into())
        );
        let annul = choose_extended(
            &pool,
            &after.after,
            ExtendedOperation::Annulment,
            Some(&next.id),
            None,
        )
        .unwrap();
        assert_eq!(
            annul.after.explicits,
            [roll(s, 27), rare.explicits[2].clone()]
        );
        assert_eq!(annul.after.rarity, Rarity::Rare);
        let zero = choose_extended(
            &pool,
            &magic.after,
            ExtendedOperation::Annulment,
            Some(s),
            None,
        )
        .unwrap();
        assert_eq!(zero.after.rarity, Rarity::Magic);
        assert!(zero.after.explicits.is_empty());
        assert_eq!(
            preview_extended(&pool, &zero.after, ExtendedOperation::Annulment, None).unwrap_err(),
            Block::NoRemovableAffix
        );
        assert_eq!(
            hazard_evidence(&pool, Hazard::Vaal).currency.native_id,
            VAAL
        );
        assert_eq!(
            hazard_evidence(&pool, Hazard::Chance).currency.native_id,
            CHANCE
        );
        assert!(
            hazard_evidence(&pool, Hazard::Architect)
                .currency
                .description
                .contains("destroys it")
        );
    }
    #[test]
    fn chaos_respects_caps_on_full_base_and_standard_locks() {
        let pool = fixtures();
        let item = Item::ordinary(
            "test",
            100,
            Rarity::Rare,
            vec![
                roll("p1", 1),
                roll("p4", 7),
                roll("p5", 5),
                roll("s1", 2),
                roll("s2", 10),
                roll("s3", 11),
            ],
        );
        let p = preview_extended(&pool, &item, ExtendedOperation::Chaos, Some("p1")).unwrap();
        assert!(p.additions.iter().all(|a| a.side == Side::Prefix));
        assert_eq!(p.withheld_repeat_candidates.len(), 3);
        assert!(
            p.excluded
                .iter()
                .find(|a| a.id == "s4")
                .unwrap()
                .why
                .contains(&Exclusion::SlotsFull(Side::Suffix))
        );
        let chosen = choose_extended(
            &pool,
            &item,
            ExtendedOperation::Chaos,
            Some("p1"),
            Some(("p6", &[19])),
        )
        .unwrap();
        assert_eq!(chosen.after.explicits.len(), 6);
        for (blocked, expect) in [
            (
                Item {
                    corrupted: true,
                    ..item.clone()
                },
                Block::Corrupted,
            ),
            (
                Item {
                    mirrored: true,
                    ..item.clone()
                },
                Block::Mirrored,
            ),
            (
                Item {
                    special_or_unknown_state: true,
                    ..item.clone()
                },
                Block::SpecialOrUnknownState,
            ),
            (
                Item {
                    base_id: "wrong".into(),
                    ..item.clone()
                },
                Block::BaseMismatch,
            ),
        ] {
            for op in [
                ExtendedOperation::Transmutation,
                ExtendedOperation::Augmentation,
                ExtendedOperation::Annulment,
                ExtendedOperation::Chaos,
            ] {
                assert_eq!(
                    preview_extended(&pool, &blocked, op, None).unwrap_err(),
                    expect
                );
            }
        }
        let illegal = Item::ordinary("test", 100, Rarity::Normal, vec![roll("p1", 1)]);
        assert_eq!(
            preview_extended(&pool, &illegal, ExtendedOperation::Transmutation, None).unwrap_err(),
            Block::InvalidStartingCount
        );
        assert_eq!(
            choose_extended(
                &pool,
                &item,
                ExtendedOperation::Chaos,
                None,
                Some(("p6", &[19]))
            )
            .unwrap_err(),
            Block::InvalidBranchShape
        );
    }
    #[test]
    fn live_seed_wand_regal_and_collision() {
        let pool = Pool::load(
            &catalog::default_release(),
            "Metadata/Items/Weapons/OneHandWeapons/Wands/FourWand2",
        )
        .unwrap();
        assert_eq!(pool.native_pool_id, "519");
        let p = "mod:MoreSpellDamageOnWeapon7";
        let t = "mod:MoreSpellDamageOnWeapon8";
        let m = Item::ordinary(
            pool.base_id.clone(),
            79,
            Rarity::Magic,
            vec![roll("mod:IncreasedCastSpeed6", 27)],
        );
        let before = preview(&pool, &m, Operation::Regal).unwrap();
        assert!(!before.candidates.iter().any(|a| a.id == t));
        assert!(before.candidates.iter().any(|a| a.id == p));
        let mut lvl = m.clone();
        lvl.item_level = 80;
        let next = choose_branch(&pool, &lvl, Operation::Regal, t, &[57]).unwrap();
        assert_eq!(next.affix.rolls.unwrap()[0].min, 52);
        assert_eq!(
            next.after.explicits,
            [lvl.explicits[0].clone(), roll(t, 57)]
        );
        let later = preview(&pool, &next.after, Operation::Exalted).unwrap();
        assert!(
            later
                .excluded
                .iter()
                .find(|a| a.id == p)
                .unwrap()
                .why
                .iter()
                .any(|x| matches!(
                    x,
                    Exclusion::ConflictingFamily(_) | Exclusion::ConflictingGroup(_)
                ))
        );
    }
    #[test]
    fn multiple_variable_stats_are_visible_but_cannot_be_fabricated() {
        let mut pool = fixtures();
        pool.entries
            .get_mut("p6")
            .unwrap()
            .affix
            .rolls
            .as_mut()
            .unwrap()
            .push(RollBound {
                stat_id: "second".into(),
                min: 1,
                max: 4,
            });
        let item = Item::ordinary("test", 40, Rarity::Rare, vec![roll("p1", 1), roll("s1", 2)]);
        assert!(
            preview(&pool, &item, Operation::Exalted)
                .unwrap()
                .candidates
                .iter()
                .any(|a| a.id == "p6" && !a.can_choose_record())
        );
        assert!(matches!(
            choose_branch(&pool, &item, Operation::Exalted, "p6", &[12, 1]),
            Err(Block::UnknownRollCoupling(_))
        ));
    }
}
