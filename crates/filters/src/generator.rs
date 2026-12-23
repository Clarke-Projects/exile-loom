//! LF-G1: the single typed filter model and deterministic emitter.
//!
//! Design constraints (owner directive, FILTER_GENERATOR_BRIEF.md, 2026-12-23):
//! - One typed configuration generates any profile (strictness stage × progression
//!   × per-category overrides); the same configuration always emits byte-identical
//!   output (no timestamps, no randomness, sorted iteration everywhere).
//! - Only directives confirmed for the pinned PoE2 target are emitted. The
//!   confirmed directive set is exactly the engine's modeled kinds in
//!   `crate::directive_kind`; real-filter forms were checked against the
//!   project-approved exports (`My build/Demon Magus - Semi-Strict.filter`,
//!   `My build/Demon Magus - Campaign and Early Maps.filter`): `Class == "A" "B"`,
//!   `PlayAlertSound <1-16> <vol>`, `DisableDropSound True`,
//!   `MinimapIcon <0|1|2> <Color> <Shape>`, `PlayEffect <Color>`.
//!   `HasExplicitMod >=N` uses the identified-only conservative name-count
//!   contract; it never claims exact rolls (see `CoverageReport::notes`).
//! - Early campaign drops stay useful: junk-hide thresholds are only emitted for
//!   the selected endgame progression; other progressions downgrade them to Show
//!   and say so in the coverage report.
//! - Unknown or new patch entries are never hidden: hiding only ever targets
//!   catalog-confirmed classes supplied through [`CatalogView`], and a final
//!   bare `Show` guard keeps everything unmatched visible.
//! - Protected rules (currency, quest/always-show, uniques) are emitted ahead of
//!   every hide block; first-match-wins evaluation therefore protects them by
//!   ordering, as the brief requires.
//! - No currency value assumptions: thresholds are item/area levels and category
//!   policies only; prices never enter the model.
//!
//! The catalog/patch input comes from app-core through [`CatalogView`]; this
//! crate stays dependency-free and knows no game data beyond the confirmed
//! default class table below, whose provenance is the approved exports.

use std::{collections::BTreeMap, fmt};

/// Stable generator identity written into every emitted header.
pub const GENERATOR_ID: &str = "exile-loom-filter-generator/1";

/// The pinned catalog's domain labels (crate::catalog Module labels). The
/// coverage report enumerates any of these missing from the supplied view.
pub const REQUIRED_DOMAINS: &[&str] = &[
    "Base items",
    "Uniques",
    "Prefixes",
    "Suffixes",
    "Special modifiers",
    "Skill and Spirit gems",
    "Supports",
    "Augments",
    "Reference",
];

/// Seven transparent strictness stages. Diffs between any two stages are
/// enumerable through [`strictness_diff`]; one configuration generates any
/// profile when combined with [`ProgressionStage`] and the override maps.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Strictness {
    Soft,
    Normal,
    SemiStrict,
    Strict,
    VeryStrict,
    Endgame,
    UberEndgame,
}

impl Strictness {
    pub const ALL: [Self; 7] = [
        Self::Soft,
        Self::Normal,
        Self::SemiStrict,
        Self::Strict,
        Self::VeryStrict,
        Self::Endgame,
        Self::UberEndgame,
    ];
    pub fn label(self) -> &'static str {
        match self {
            Self::Soft => "Soft",
            Self::Normal => "Normal",
            Self::SemiStrict => "Semi-Strict",
            Self::Strict => "Strict",
            Self::VeryStrict => "Very Strict",
            Self::Endgame => "Endgame",
            Self::UberEndgame => "Uber-Endgame",
        }
    }
}

/// Character progression profile. Junk-hide thresholds are only emitted for
/// [`ProgressionStage::Endgame`]; campaign and early-map profiles keep early
/// drops useful by showing everything and only styling.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum ProgressionStage {
    Campaign,
    EarlyMaps,
    Endgame,
}

impl ProgressionStage {
    pub const ALL: [Self; 3] = [Self::Campaign, Self::EarlyMaps, Self::Endgame];
    pub fn label(self) -> &'static str {
        match self {
            Self::Campaign => "Campaign",
            Self::EarlyMaps => "Early Maps",
            Self::Endgame => "Endgame",
        }
    }
}

/// The brief's coverage categories. Declaration order is the deterministic
/// emission order.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Category {
    Currency,
    QuestAlwaysShow,
    Uniques,
    Gear,
    FlasksCharms,
    Gems,
    Socketables,
    WaystonesTablets,
    LeagueMechanic,
    Other,
}

impl Category {
    pub const ALL: [Self; 10] = [
        Self::Currency,
        Self::QuestAlwaysShow,
        Self::Uniques,
        Self::Gear,
        Self::FlasksCharms,
        Self::Gems,
        Self::Socketables,
        Self::WaystonesTablets,
        Self::LeagueMechanic,
        Self::Other,
    ];
    pub fn label(self) -> &'static str {
        match self {
            Self::Currency => "Currency",
            Self::QuestAlwaysShow => "Quest / always-shown",
            Self::Uniques => "Uniques",
            Self::Gear => "Gear (bases, rarity, defences)",
            Self::FlasksCharms => "Flasks / charms",
            Self::Gems => "Gems (skill, support, spirit)",
            Self::Socketables => "Socketables (runes, soul cores, jewels)",
            Self::WaystonesTablets => "Waystones / tablets",
            Self::LeagueMechanic => "League / mechanic items",
            Self::Other => "Other verified classes",
        }
    }
    /// Default confirmed PoE2 class names for this category. Provenance: the
    /// project-approved Semi-Strict and Campaign/Early-Maps filter exports for
    /// the pinned PoE2 target (plural in-game class names, verified against
    /// those real files). An empty table means the category is matched by a
    /// directive or rarity rather than class names, or that the catalog bridge
    /// must supply the mapping (the coverage report says which).
    pub fn default_classes(self) -> &'static [&'static str] {
        match self {
            Self::Currency => &["Stackable Currency"],
            Self::QuestAlwaysShow => &[],
            Self::Uniques => &[],
            Self::Gear => &[
                "Amulets",
                "Belts",
                "Body Armours",
                "Boots",
                "Bows",
                "Bucklers",
                "Crest Shields",
                "Crossbows",
                "Daggers",
                "Foci",
                "Gloves",
                "Helmets",
                "One Hand Maces",
                "One Hand Swords",
                "Quarterstaves",
                "Quivers",
                "Rings",
                "Sceptres",
                "Spears",
                "Staves",
                "Talismans",
                "Targes",
                "Tower Shields",
                "Traps",
                "Two Hand Maces",
                "Two Hand Swords",
                "Wands",
            ],
            Self::FlasksCharms => &["Life Flasks", "Mana Flasks", "Charms"],
            Self::Gems => &["Skill Gems", "Support Gems"],
            Self::Socketables => &["Jewels"],
            Self::WaystonesTablets => &["Waystones"],
            Self::LeagueMechanic => &["Incubators", "Omen", "Wombgifts"],
            Self::Other => &[],
        }
    }
    /// Categories that are protected by construction (ordering wins over any
    /// hide block). The protection config can add more.
    pub fn structurally_protected(self) -> bool {
        matches!(self, Self::Currency | Self::QuestAlwaysShow | Self::Uniques)
    }
}

/// Styling discipline for a category: plain visibility or a highlighted tier.
/// Hiding is a separate threshold-gated layer (see
/// [`default_junk_threshold`]) so a category can be highlighted *and* junk-gated.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Policy {
    Show,
    Highlight,
}

/// Default styling policy per stage. The table is the single source of truth;
/// [`strictness_diff`] exposes it as transparent diffs. Tuning belongs to the
/// owner/HAL design lane — this table is the original default, nothing more.
pub fn default_policy(category: Category, strictness: Strictness) -> Policy {
    use Category::*;
    use Policy::*;
    use Strictness::*;
    let styled = match strictness {
        Soft => false,
        Normal => matches!(category, Currency | QuestAlwaysShow | Uniques),
        SemiStrict => matches!(
            category,
            Currency | QuestAlwaysShow | Uniques | Gear | FlasksCharms | Gems
        ),
        Strict => matches!(
            category,
            Currency
                | QuestAlwaysShow
                | Uniques
                | Gear
                | FlasksCharms
                | Gems
                | Socketables
                | WaystonesTablets
                | LeagueMechanic
        ),
        VeryStrict | Endgame | UberEndgame => true,
    };
    if styled { Highlight } else { Show }
}

/// Default junk-hide threshold (hide this class below this item level) per
/// stage. `None` means the category is never junk-hidden at that stage. Only
/// emitted for the Endgame progression profile (brief constraint).
pub fn default_junk_threshold(category: Category, strictness: Strictness) -> Option<u32> {
    use Category::*;
    use Strictness::*;
    match strictness {
        Soft | Normal | SemiStrict => None,
        Strict => match category {
            Gear => Some(20),
            FlasksCharms => Some(10),
            _ => None,
        },
        VeryStrict => match category {
            Gear => Some(30),
            FlasksCharms => Some(20),
            Gems => Some(15),
            Socketables => Some(20),
            _ => None,
        },
        Endgame => match category {
            Gear => Some(40),
            FlasksCharms => Some(25),
            Gems => Some(20),
            Socketables => Some(30),
            WaystonesTablets => Some(30),
            LeagueMechanic => Some(20),
            _ => None,
        },
        UberEndgame => match category {
            Gear => Some(50),
            FlasksCharms => Some(35),
            Gems => Some(25),
            Socketables => Some(40),
            WaystonesTablets => Some(45),
            LeagueMechanic => Some(30),
            Other => Some(40),
            _ => None,
        },
    }
}

/// One category's behavior at one stage — the unit of transparent diffing.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct StageBehavior {
    pub policy: Policy,
    pub junk_threshold: Option<u32>,
}

pub fn stage_behavior(category: Category, strictness: Strictness) -> StageBehavior {
    StageBehavior {
        policy: default_policy(category, strictness),
        junk_threshold: default_junk_threshold(category, strictness),
    }
}

/// A per-category change between two strictness stages.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct StageDiff {
    pub category: Category,
    pub from: StageBehavior,
    pub to: StageBehavior,
}

/// Transparent diffs between two stages: exactly the categories whose policy
/// or junk threshold changes. Same stage in, same stage out => empty.
pub fn strictness_diff(from: Strictness, to: Strictness) -> Vec<StageDiff> {
    Category::ALL
        .into_iter()
        .filter_map(|category| {
            let a = stage_behavior(category, from);
            let b = stage_behavior(category, to);
            (a != b).then_some(StageDiff {
                category,
                from: a,
                to: b,
            })
        })
        .collect()
}

/// One 0–255 RGB component triple (alpha handled at emission).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Rgb {
    pub r: u8,
    pub g: u8,
    pub b: u8,
}

/// A styled tier: colors, font size and the confirmed minimap/effect tokens.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TierStyle {
    pub text: Rgb,
    pub border: Rgb,
    pub background: Rgb,
    pub font_size: u32,
    /// Confirmed form: `MinimapIcon <0|1|2> <Color> <Shape>` (e.g. "1 Cyan Triangle").
    pub minimap: String,
    /// Confirmed form: `PlayEffect <Color>` (e.g. "Cyan").
    pub effect: String,
}

/// The visual theme: one style per protected/unique/highlight tier. Defaults
/// are the original Exile Loom styles taken from the approved build overlay
/// (cyan family) plus confirmed real-filter tokens (yellow circle / red beam
/// for uniques, blue diamond / blue beam for highlights).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct VisualTheme {
    pub protected: TierStyle,
    pub unique: TierStyle,
    pub highlight: TierStyle,
    pub build_target: TierStyle,
    pub identified_target: TierStyle,
}

impl Default for VisualTheme {
    fn default() -> Self {
        Self {
            protected: TierStyle {
                text: Rgb {
                    r: 175,
                    g: 244,
                    b: 255,
                },
                border: Rgb {
                    r: 89,
                    g: 221,
                    b: 247,
                },
                background: Rgb { r: 9, g: 37, b: 53 },
                font_size: 45,
                minimap: "1 Cyan Triangle".into(),
                effect: "Cyan".into(),
            },
            unique: TierStyle {
                text: Rgb {
                    r: 255,
                    g: 180,
                    b: 0,
                },
                border: Rgb {
                    r: 255,
                    g: 120,
                    b: 0,
                },
                background: Rgb { r: 40, g: 20, b: 5 },
                font_size: 45,
                minimap: "1 Yellow Circle".into(),
                effect: "Red".into(),
            },
            build_target: TierStyle {
                text: Rgb {
                    r: 255,
                    g: 226,
                    b: 144,
                },
                border: Rgb {
                    r: 202,
                    g: 128,
                    b: 255,
                },
                background: Rgb {
                    r: 42,
                    g: 15,
                    b: 61,
                },
                font_size: 45,
                minimap: "0 Purple Star".into(),
                effect: "Purple".into(),
            },
            identified_target: TierStyle {
                text: Rgb {
                    r: 255,
                    g: 255,
                    b: 255,
                },
                border: Rgb {
                    r: 255,
                    g: 215,
                    b: 0,
                },
                background: Rgb { r: 68, g: 31, b: 0 },
                font_size: 45,
                minimap: "0 Yellow Star".into(),
                effect: "Yellow".into(),
            },
            highlight: TierStyle {
                text: Rgb {
                    r: 220,
                    g: 220,
                    b: 220,
                },
                border: Rgb {
                    r: 150,
                    g: 150,
                    b: 150,
                },
                background: Rgb {
                    r: 20,
                    g: 20,
                    b: 20,
                },
                font_size: 45,
                minimap: "0 Blue Diamond".into(),
                effect: "Blue".into(),
            },
        }
    }
}

/// The five independently styled alert tiers in every generated profile.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum SoundTier {
    Protected,
    Unique,
    Highlight,
    BuildTarget,
    IdentifiedTarget,
}
impl SoundTier {
    pub const ALL: [Self; 5] = [
        Self::Protected,
        Self::Unique,
        Self::Highlight,
        Self::BuildTarget,
        Self::IdentifiedTarget,
    ];
    pub fn key(self) -> &'static str {
        match self {
            Self::Protected => "protected",
            Self::Unique => "unique",
            Self::Highlight => "highlight",
            Self::BuildTarget => "build_target",
            Self::IdentifiedTarget => "identified_target",
        }
    }
}

/// All generation paths use the same validated directives as the rule editor.
/// Optional custom uses the numbered alert when the game cannot find the file.
/// Filenames are relative references only, never opened by the generator.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TierAlert {
    Numbered,
    Positional,
    RequiredCustom(String),
    OptionalCustom(String),
    Disabled,
}
impl TierAlert {
    pub const LABELS: [&'static str; 5] = [
        "Numbered",
        "Positional",
        "Required custom",
        "Optional custom",
        "Disabled",
    ];
    pub fn from_label(label: &str, filenames: Option<&str>) -> Result<Self, GeneratorError> {
        match (label, filenames) {
            ("Numbered", None) => Ok(Self::Numbered),
            ("Positional", None) => Ok(Self::Positional),
            ("Required custom", Some(names)) => Ok(Self::RequiredCustom(names.to_owned())),
            ("Optional custom", Some(names)) => Ok(Self::OptionalCustom(names.to_owned())),
            ("Disabled", None) => Ok(Self::Disabled),
            _ => Err(GeneratorError::InvalidAudio(
                "Choose a supported mode; only custom modes require filenames.".into(),
            )),
        }
    }
}

/// The audio theme. Alert ids are the confirmed PoE2 `PlayAlertSound` ids
/// (1–16 per GGG; 1–6 in approved exports); volume is the confirmed 0–300
/// second argument. Junk silencing uses the confirmed `DisableDropSound True`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AudioTheme {
    pub protected_alert: u8,
    pub highlight_alert: u8,
    pub unique_alert: u8,
    pub build_target_alert: u8,
    pub identified_target_alert: u8,
    pub volume: u16,
    pub silence_junk: bool,
    /// Absent means the existing numbered alert; legacy profiles remain byte-identical.
    pub tier_modes: BTreeMap<SoundTier, TierAlert>,
}

impl Default for AudioTheme {
    fn default() -> Self {
        Self {
            protected_alert: 1,
            highlight_alert: 2,
            unique_alert: 3,
            build_target_alert: 4,
            identified_target_alert: 6,
            volume: 300,
            silence_junk: true,
            tier_modes: BTreeMap::new(),
        }
    }
}

impl AudioTheme {
    fn lines(&self, tier: SoundTier) -> Result<Vec<String>, GeneratorError> {
        use crate::controls::{AlertSound, CustomSound};
        let id = match tier {
            SoundTier::Protected => self.protected_alert,
            SoundTier::Unique => self.unique_alert,
            SoundTier::Highlight => self.highlight_alert,
            SoundTier::BuildTarget => self.build_target_alert,
            SoundTier::IdentifiedTarget => self.identified_target_alert,
        };
        let alert = AlertSound::new(id, self.volume)
            .map_err(|e| GeneratorError::InvalidAudio(e.to_string()))?;
        let ordinary = format!("    PlayAlertSound {}", alert.value());
        let custom = |names: &str, optional| -> Result<String, GeneratorError> {
            let sound = CustomSound::new(names, self.volume)
                .and_then(|s| s.value(optional))
                .map_err(|e| GeneratorError::InvalidAudio(e.to_string()))?;
            let directive = if optional {
                "CustomAlertSoundOptional"
            } else {
                "CustomAlertSound"
            };
            Ok(format!("    {directive} {sound}"))
        };
        Ok(
            match self.tier_modes.get(&tier).unwrap_or(&TierAlert::Numbered) {
                TierAlert::Numbered => vec![ordinary],
                TierAlert::Positional => {
                    vec![format!("    PlayAlertSoundPositional {}", alert.value())]
                }
                TierAlert::RequiredCustom(names) => vec![custom(names, false)?],
                TierAlert::OptionalCustom(names) => vec![ordinary, custom(names, true)?],
                TierAlert::Disabled => vec!["    PlayAlertSound None".into()],
            },
        )
    }
}

/// An identified-only name-count candidate from verified planned modifiers.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub struct IdentifiedTarget {
    pub base: String,
    pub names: Vec<String>,
}
/// Protection settings on top of the structural protections. Exact base names
/// follow the build overlay's validation rules (non-empty, ≤256 bytes, no
/// quotes or control characters) and must exist in the supplied catalog view.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ProtectionConfig {
    pub extra_protected: std::collections::BTreeSet<Category>,
    pub always_show_base_types: Vec<String>,
    /// Exact base candidates for selected planned gear; not a claim that an
    /// unidentified item has the planned affixes or exact unique identity.
    pub planned_base_types: Vec<String>,
    pub planned_unique_base_types: Vec<String>,
    pub identified_targets: Vec<IdentifiedTarget>,
}

/// The single typed generator configuration.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GeneratorConfig {
    pub name: String,
    pub strictness: Strictness,
    pub progression: ProgressionStage,
    pub policy_overrides: BTreeMap<Category, Policy>,
    pub junk_threshold_overrides: BTreeMap<Category, u32>,
    pub theme: VisualTheme,
    pub audio: AudioTheme,
    pub protection: ProtectionConfig,
}

impl GeneratorConfig {
    /// A default configuration under the given name: Semi-Strict discipline,
    /// Endgame progression, original default styles/audio, structural
    /// protections only. Everything is overridable.
    pub fn new(name: impl Into<String>) -> Self {
        Self {
            name: name.into(),
            strictness: Strictness::SemiStrict,
            progression: ProgressionStage::Endgame,
            policy_overrides: BTreeMap::new(),
            junk_threshold_overrides: BTreeMap::new(),
            theme: VisualTheme::default(),
            audio: AudioTheme::default(),
            protection: ProtectionConfig::default(),
        }
    }
    fn policy(&self, category: Category) -> Policy {
        self.policy_overrides
            .get(&category)
            .copied()
            .unwrap_or_else(|| default_policy(category, self.strictness))
    }
    fn junk_threshold(&self, category: Category) -> Option<u32> {
        self.junk_threshold_overrides
            .get(&category)
            .copied()
            .or_else(|| default_junk_threshold(category, self.strictness))
    }
    fn is_protected(&self, category: Category) -> bool {
        category.structurally_protected() || self.protection.extra_protected.contains(&category)
    }
}

/// Caller-supplied, catalog-verified view of the pinned patch data. This crate
/// never reads the catalog itself; app-core builds the view from the pinned
/// release and hands it in (brief: "taking patch/catalog input from app-core").
/// Only names present here may be hidden or exact-matched; anything absent is
/// unknown to the catalog and can never be hidden.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct CatalogView {
    /// Every class name the pinned catalog confirms.
    pub classes: std::collections::BTreeSet<String>,
    /// The bridge's authoritative class→category mapping.
    pub category_classes: BTreeMap<Category, std::collections::BTreeSet<String>>,
    /// Exact base-type names the pinned catalog confirms.
    pub base_types: std::collections::BTreeSet<String>,
    /// Domain/module labels present in the pinned release.
    pub domains: std::collections::BTreeSet<String>,
}

/// Why emission or validation refused. Every message is actionable.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum GeneratorError {
    EmptyName,
    NameTooLong,
    NameHasForbiddenCharacter,
    AlertOutOfRange(u8),
    VolumeOutOfRange(u16),
    ThresholdOutOfRange(u32),
    EmptyCatalogView,
    InvalidBaseName(String),
    UnknownBaseType(String),
    InvalidStyle(String),
    InvalidAudio(String),
}

impl fmt::Display for GeneratorError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::EmptyName => write!(f, "The filter name is empty."),
            Self::NameTooLong => write!(f, "The filter name exceeds 128 characters."),
            Self::NameHasForbiddenCharacter => {
                write!(
                    f,
                    "The filter name contains a quote, hash or control character."
                )
            }
            Self::AlertOutOfRange(id) => write!(
                f,
                "Alert sound id {id} is outside the confirmed PoE2 range 1–16."
            ),
            Self::VolumeOutOfRange(v) => {
                write!(f, "Alert volume {v} is outside the confirmed range 0–300.")
            }
            Self::ThresholdOutOfRange(t) => {
                write!(
                    f,
                    "Item-level threshold {t} is outside the supported range 1–100."
                )
            }
            Self::EmptyCatalogView => write!(
                f,
                "The catalog view is empty; generation from scratch requires the pinned \
                 catalog input (no unverified names are emitted)."
            ),
            Self::InvalidBaseName(n) => {
                write!(
                    f,
                    "Invalid exact base name {n:?} (empty, over 256 bytes, or containing quotes or control characters)."
                )
            }
            Self::InvalidStyle(message) => write!(f, "Invalid filter style: {message}"),
            Self::InvalidAudio(message) => write!(f, "Invalid filter audio: {message}"),
            Self::UnknownBaseType(n) => {
                write!(
                    f,
                    "Exact BaseType {n:?} is missing from the installed catalog."
                )
            }
        }
    }
}
impl std::error::Error for GeneratorError {}

/// Per-category coverage detail for the creation preview and the coverage
/// report the brief requires ("coverage report plus present unknowns").
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CategoryCoverage {
    pub category: Category,
    /// Confirmed default-table names the catalog no longer maps (stale or renamed).
    pub stale_defaults: Vec<String>,
    /// Catalog-mapped names absent from the default table (new or renamed).
    pub catalog_only: Vec<String>,
    pub policy: Policy,
    pub junk_threshold: Option<u32>,
    /// Where the category ends up: protected section, shown, or an explicit
    /// note when a hide would be inert (protected ordering wins).
    pub emission: String,
}

/// The explicit catalog-domain matrix plus unknowns.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CoverageReport {
    pub categories: Vec<CategoryCoverage>,
    /// Catalog-confirmed classes the bridge did not map to any category. They
    /// are never hidden; the final Show guard keeps them visible.
    pub unmapped_catalog_classes: Vec<String>,
    /// Required catalog domains missing from the supplied view.
    pub unmapped_domains: Vec<String>,
    pub notes: Vec<String>,
}

fn validate_name(name: &str) -> Result<(), GeneratorError> {
    if name.is_empty() {
        return Err(GeneratorError::EmptyName);
    }
    if name.len() > 128 {
        return Err(GeneratorError::NameTooLong);
    }
    if name.chars().any(|c| c == '"' || c == '#' || c.is_control()) {
        return Err(GeneratorError::NameHasForbiddenCharacter);
    }
    Ok(())
}

fn validate_base_name(name: &str) -> Result<(), GeneratorError> {
    if name.is_empty() || name.len() > 256 || name.chars().any(|c| c == '"' || c.is_control()) {
        return Err(GeneratorError::InvalidBaseName(name.to_owned()));
    }
    Ok(())
}

fn validate_audio(audio: &AudioTheme) -> Result<(), GeneratorError> {
    use crate::controls::AlertSound;
    for id in [
        audio.protected_alert,
        audio.highlight_alert,
        audio.unique_alert,
        audio.build_target_alert,
        audio.identified_target_alert,
    ] {
        if !(AlertSound::MIN_ID..=AlertSound::MAX_ID).contains(&id) {
            return Err(GeneratorError::AlertOutOfRange(id));
        }
        // Share validation with the typed advanced rule editor and MCP edits.
        if AlertSound::new(id, audio.volume).is_err() {
            return Err(GeneratorError::VolumeOutOfRange(audio.volume));
        }
    }
    if audio.volume > AlertSound::MAX_VOLUME {
        return Err(GeneratorError::VolumeOutOfRange(audio.volume));
    }
    for tier in SoundTier::ALL {
        audio.lines(tier)?;
    }
    Ok(())
}

fn validate_thresholds(config: &GeneratorConfig) -> Result<(), GeneratorError> {
    for t in config.junk_threshold_overrides.values() {
        if !(1..=100).contains(t) {
            return Err(GeneratorError::ThresholdOutOfRange(*t));
        }
    }
    Ok(())
}

/// Full validation pass shared by [`emit`] and the preview path.
pub fn validate(config: &GeneratorConfig) -> Result<(), GeneratorError> {
    validate_name(&config.name)?;
    validate_audio(&config.audio)?;
    validate_thresholds(config)?;
    for name in config
        .protection
        .always_show_base_types
        .iter()
        .chain(&config.protection.planned_base_types)
        .chain(&config.protection.planned_unique_base_types)
    {
        validate_base_name(name)?;
    }
    for target in &config.protection.identified_targets {
        validate_base_name(&target.base)?;
        if target.names.is_empty()
            || target.names.len() > 6
            || target
                .names
                .iter()
                .collect::<std::collections::BTreeSet<_>>()
                .len()
                != target.names.len()
        {
            return Err(GeneratorError::InvalidStyle(
                "Invalid or duplicated identified affix name count".into(),
            ));
        }
        for name in &target.names {
            validate_base_name(name)?;
        }
    }
    // Same typed vocabulary as the manual rule editor, no arbitrary raw
    // style directives, newline injection, invalid tokens or font sizes.
    for style in [
        &config.theme.protected,
        &config.theme.unique,
        &config.theme.highlight,
        &config.theme.build_target,
        &config.theme.identified_target,
    ] {
        for (directive, value) in [
            ("SetFontSize", style.font_size.to_string()),
            ("MinimapIcon", style.minimap.clone()),
            ("PlayEffect", style.effect.clone()),
        ] {
            crate::controls::set_directive("Show\n", 1, directive, &value)
                .map_err(|e| GeneratorError::InvalidStyle(format!("{directive}: {e}")))?;
        }
    }
    Ok(())
}

fn quoted(names: &[String]) -> String {
    names
        .iter()
        .map(|n| format!("\"{n}\""))
        .collect::<Vec<_>>()
        .join(" ")
}

fn class_line(classes: &[String]) -> String {
    format!("    Class == {}", quoted(classes))
}

fn rgb_line(directive: &str, c: Rgb, alpha: u8) -> String {
    format!("    {directive} {} {} {} {alpha}", c.r, c.g, c.b)
}

fn style_lines(style: &TierStyle) -> Vec<String> {
    vec![
        format!("    SetFontSize {}", style.font_size),
        rgb_line("SetTextColor", style.text, 255),
        rgb_line("SetBorderColor", style.border, 255),
        rgb_line("SetBackgroundColor", style.background, 239),
        format!("    MinimapIcon {}", style.minimap),
        format!("    PlayEffect {}", style.effect),
    ]
}

/// Assemble one block: header, ordered condition/style/sound lines, blank separator.
fn block(action: &str, lines: &[String]) -> String {
    let mut out = String::from(action);
    out.push('\n');
    for l in lines {
        out.push_str(l);
        out.push('\n');
    }
    out.push('\n');
    out
}

fn sorted_classes(view: &CatalogView, category: Category) -> Vec<String> {
    view.category_classes
        .get(&category)
        .map(|set| set.iter().cloned().collect())
        .unwrap_or_default()
}

/// Deterministic emission. The same configuration and view always produce the
/// same bytes: fixed section order, sorted names, no clock, no randomness.
pub fn emit(config: &GeneratorConfig, view: &CatalogView) -> Result<String, GeneratorError> {
    validate(config)?;
    if view.classes.is_empty() && view.category_classes.is_empty() && view.base_types.is_empty() {
        return Err(GeneratorError::EmptyCatalogView);
    }
    for name in config
        .protection
        .always_show_base_types
        .iter()
        .chain(&config.protection.planned_base_types)
        .chain(&config.protection.planned_unique_base_types)
    {
        if !view.base_types.contains(name) {
            return Err(GeneratorError::UnknownBaseType(name.clone()));
        }
    }

    for target in &config.protection.identified_targets {
        if !view.base_types.contains(&target.base) {
            return Err(GeneratorError::UnknownBaseType(target.base.clone()));
        }
    }
    for class in view.category_classes.values().flatten() {
        validate_base_name(class)?;
    }
    let mut out = String::new();
    // 1. Header: identity, profile, priority legend, provenance notes.
    out.push_str(&format!("# {GENERATOR_ID}\n"));
    out.push_str(&format!("# Filter: {}\n", config.name));
    out.push_str(&format!(
        "# Strictness: {} · Progression: {}\n",
        config.strictness.label(),
        config.progression.label()
    ));
    out.push_str("# Priority legend (first match wins, top to bottom):\n");
    out.push_str("#   1. Planned equipment base candidates, then protected categories and exact always-show bases\n");
    out.push_str(
        "#   2. Junk-hide rules — only in the selected Endgame profile, item-level gated\n",
    );
    out.push_str("#   3. Category show/highlight rules\n");
    out.push_str("#   4. Final bare Show guard: anything not matched above stays visible\n");
    out.push_str(
        "# Confirmed PoE2 directives only; unknown or new patch entries are never hidden.\n",
    );
    out.push_str("# Default class names provenance: project-approved Semi-Strict and Campaign/Early-Maps exports.\n\n");

    // Planned base candidates use their own style/sound before the generic
    // unique and gear rules. They only Show and match exact bases.
    // Unknown affixes and unidentified unique identities are not inferred.
    // Identified candidates precede broad base rules, never Hide.
    let mut identified = config.protection.identified_targets.clone();
    identified.sort();
    identified.dedup();
    for target in identified {
        let mut lines = vec![
            format!("    BaseType == \"{}\"", target.base),
            "    Identified True".into(),
            "    Rarity Magic Rare".into(),
            format!(
                "    HasExplicitMod >={} {}",
                target.names.len(),
                quoted(&target.names)
            ),
        ];
        lines.extend(style_lines(&config.theme.identified_target));
        lines.extend(config.audio.lines(SoundTier::IdentifiedTarget)?);
        out.push_str(&format!(
            "# Identified planned affix-name candidate: {} ({} names; rolls not checked)\n",
            target.base,
            target.names.len()
        ));
        out.push_str(&block("Show", &lines));
    }
    for (names, rarity, caption) in [
        (
            &config.protection.planned_base_types,
            "Normal Magic Rare",
            "Planned craft/base candidate",
        ),
        (
            &config.protection.planned_unique_base_types,
            "Unique",
            "Planned unique-base candidate (identity unconfirmed)",
        ),
    ] {
        for name in names.iter().collect::<std::collections::BTreeSet<_>>() {
            let mut lines = vec![
                format!("    BaseType == \"{name}\""),
                format!("    Rarity {rarity}"),
            ];
            lines.extend(style_lines(&config.theme.build_target));
            lines.extend(config.audio.lines(SoundTier::BuildTarget)?);
            out.push_str(&format!("# {caption}: {name}\n"));
            out.push_str(&block("Show", &lines));
        }
    }
    // Protected section (structural protections + extras + always-show bases).
    for category in Category::ALL {
        if !config.is_protected(category) {
            continue;
        }
        if category == Category::QuestAlwaysShow {
            // Directive guard: items the game flags always-show stay visible.
            // Show-only by construction; worst case the game ignores the flag
            // and the tail guard still shows them. Kept bare (visibility only).
            out.push_str("# Protected: quest/always-show directive guard\n");
            out.push_str(&block("Show", &["    AlwaysShow True".to_owned()]));
            // Catalog-confirmed quest classes get their own protected block —
            // a separate Show, never an AND-condition with the guard.
            let classes = sorted_classes(view, category);
            if !classes.is_empty() {
                let mut lines = vec![class_line(&classes)];
                lines.extend(style_lines(&config.theme.protected));
                lines.extend(config.audio.lines(SoundTier::Protected)?);
                out.push_str("# Protected: quest classes\n");
                out.push_str(&block("Show", &lines));
            }
            continue;
        }
        let style = &config.theme.protected;
        let mut lines = Vec::new();
        match category {
            Category::Uniques => {
                lines.push("    Rarity Unique".to_owned());
            }
            _ => {
                let classes = sorted_classes(view, category);
                if classes.is_empty() {
                    continue; // nothing catalog-confirmed; report says so
                }
                lines.push(class_line(&classes));
            }
        }
        let tier_style = if category == Category::Uniques {
            &config.theme.unique
        } else {
            style
        };
        lines.extend(style_lines(tier_style));
        let tier = if category == Category::Uniques {
            SoundTier::Unique
        } else {
            SoundTier::Protected
        };
        lines.extend(config.audio.lines(tier)?);
        out.push_str(&format!("# Protected: {}\n", category.label()));
        out.push_str(&block("Show", &lines));
    }
    for name in config
        .protection
        .always_show_base_types
        .iter()
        .collect::<std::collections::BTreeSet<_>>()
    {
        let mut lines = vec![format!("    BaseType == \"{name}\"")];
        lines.extend(style_lines(&config.theme.protected));
        lines.extend(config.audio.lines(SoundTier::Protected)?);
        out.push_str(&format!("# Protected exact base: {name}\n"));
        out.push_str(&block("Show", &lines));
    }

    // 3. Junk-hide layer: Endgame progression only, catalog-confirmed classes
    //    only, protected categories never (ordering would make it inert anyway).
    if config.progression == ProgressionStage::Endgame {
        for category in Category::ALL {
            if config.is_protected(category) {
                continue;
            }
            let Some(threshold) = config.junk_threshold(category) else {
                continue;
            };
            let classes = sorted_classes(view, category);
            if classes.is_empty() {
                continue;
            }
            let mut lines = vec![class_line(&classes), format!("    ItemLevel < {threshold}")];
            if config.audio.silence_junk {
                lines.push("    DisableDropSound True".to_owned());
            }
            out.push_str(&format!(
                "# Junk hide: {} below item level {threshold}\n",
                category.label()
            ));
            out.push_str(&block("Hide", &lines));
        }
    }

    // 4. Category show/highlight section (deterministic enum order).
    for category in Category::ALL {
        if config.is_protected(category) {
            continue;
        }
        let classes = sorted_classes(view, category);
        if classes.is_empty() {
            continue;
        }
        let policy = config.policy(category);
        let mut lines = vec![class_line(&classes)];
        if policy == Policy::Highlight {
            lines.extend(style_lines(&config.theme.highlight));
            lines.extend(config.audio.lines(SoundTier::Highlight)?);
        }
        out.push_str(&format!("# {}\n", category.label()));
        out.push_str(&block("Show", &lines));
    }

    // 5. Tail guard: the explicit show-unknown protection.
    out.push_str("# Show-unknown guard: every entry not matched above stays visible.\n");
    out.push_str(&block("Show", &[]));
    Ok(out)
}

/// The coverage report: explicit domain matrix, stale/new class diffs,
/// unmapped unknowns and honest notes. Pure function of config + view.
pub fn coverage(config: &GeneratorConfig, view: &CatalogView) -> CoverageReport {
    let mut notes = Vec::new();
    let mut categories = Vec::new();
    let mut mapped: std::collections::BTreeSet<String> = std::collections::BTreeSet::new();

    for category in Category::ALL {
        let defaults: std::collections::BTreeSet<String> = category
            .default_classes()
            .iter()
            .map(|s| s.to_string())
            .collect();
        let catalog = view
            .category_classes
            .get(&category)
            .cloned()
            .unwrap_or_default();
        mapped.extend(catalog.iter().cloned());
        let stale_defaults: Vec<String> = defaults.difference(&catalog).cloned().collect();
        let catalog_only: Vec<String> = catalog.difference(&defaults).cloned().collect();
        let policy = config.policy(category);
        let junk = config.junk_threshold(category);
        let protected = config.is_protected(category);
        let emission = if protected {
            if junk.is_some() && config.progression == ProgressionStage::Endgame {
                "protected (a hide policy here would be inert — protection ordering wins)"
                    .to_owned()
            } else {
                "protected".to_owned()
            }
        } else if catalog.is_empty() {
            if defaults.is_empty() {
                "no catalog-confirmed classes supplied; nothing emitted for this category"
                    .to_owned()
            } else {
                "default classes not confirmed by the catalog view; nothing emitted (stale list reported)".to_owned()
            }
        } else if let Some(j) = junk
            .filter(|_| config.progression == ProgressionStage::Endgame)
            .filter(|_| !protected)
        {
            format!(
                "junk-hidden below item level {j} when confirmed; rest shown/highlighted per policy"
            )
        } else if junk.is_some() {
            format!(
                "hide thresholds downgraded to show (progression is {}); policy {}",
                config.progression.label(),
                policy_label(policy)
            )
        } else {
            policy_label(policy).to_owned()
        };
        categories.push(CategoryCoverage {
            category,
            stale_defaults,
            catalog_only,
            policy,
            junk_threshold: junk,
            emission,
        });
    }

    let unmapped_catalog_classes: Vec<String> = view.classes.difference(&mapped).cloned().collect();
    if !unmapped_catalog_classes.is_empty() {
        notes.push(format!(
            "{} catalog-confirmed class(es) are not mapped to any category; they are never \
             hidden and stay visible through the final Show guard.",
            unmapped_catalog_classes.len()
        ));
    }
    let unmapped_domains: Vec<String> = REQUIRED_DOMAINS
        .iter()
        .filter(|d| !view.domains.contains(**d))
        .map(|s| s.to_string())
        .collect();
    if config.progression != ProgressionStage::Endgame {
        notes.push(
            "Junk-hide thresholds are only emitted for the Endgame progression; campaign and \
             early-map profiles keep early drops visible."
                .into(),
        );
    }
    notes.push(
        "HasExplicitMod is emitted only for verified identified named-mod count candidates; rolls and unverified modifiers are not inferred."
            .into(),
    );
    notes.push(
        "Default class table provenance: project-approved Semi-Strict and Campaign/Early-Maps \
         filter exports for the pinned PoE2 target; the catalog view is authoritative."
            .into(),
    );
    CoverageReport {
        categories,
        unmapped_catalog_classes,
        unmapped_domains,
        notes,
    }
}

fn policy_label(policy: Policy) -> &'static str {
    match policy {
        Policy::Show => "shown",
        Policy::Highlight => "highlighted",
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Action, Document, Severity};

    /// SYNTHETIC test fixture. Invented names are marked "Synthetic"/"BrandNew";
    /// the only real strings are the confirmed PoE2 class names verified against
    /// the project-approved filter exports, plus the repo's own test base names.
    fn synthetic_view() -> CatalogView {
        let mut view = CatalogView::default();
        let fixtures: [(Category, &[&str]); 7] = [
            (Category::Currency, &["Stackable Currency"]),
            (Category::Gear, &["Body Armours", "Synthetic Gear Class"]),
            (
                Category::FlasksCharms,
                &["Life Flasks", "Mana Flasks", "Charms"],
            ),
            (Category::Gems, &["Skill Gems", "Support Gems"]),
            (Category::Socketables, &["Jewels"]),
            (Category::WaystonesTablets, &["Waystones"]),
            (
                Category::LeagueMechanic,
                &["Incubators", "Omen", "Wombgifts"],
            ),
        ];
        for (cat, classes) in fixtures {
            let entry = view.category_classes.entry(cat).or_default();
            for c in classes {
                entry.insert(c.to_string());
                view.classes.insert(c.to_string());
            }
        }
        view.base_types = ["Synthetic Base", "Clasped Sceptre"]
            .into_iter()
            .map(String::from)
            .collect();
        view.domains = REQUIRED_DOMAINS.iter().map(|s| s.to_string()).collect();
        view
    }

    fn uber_endgame() -> GeneratorConfig {
        let mut config = GeneratorConfig::new("Synthetic Uber Test");
        config.strictness = Strictness::UberEndgame;
        config
    }

    #[test]
    fn byte_stability_lint_clean_and_tail_guard() {
        let view = synthetic_view();
        let config = uber_endgame();
        let first = emit(&config, &view).expect("emit");
        let second = emit(&config, &view).expect("emit");
        assert_eq!(
            first.as_bytes(),
            second.as_bytes(),
            "same config must be byte-identical"
        );

        // Different insertion order into the same BTreeSets => same bytes.
        let mut reordered = CatalogView::default();
        let fixtures: [(Category, &[&str]); 2] = [
            (Category::Gear, &["Synthetic Gear Class", "Body Armours"]),
            (Category::Currency, &["Stackable Currency"]),
        ];
        for (cat, classes) in fixtures {
            let entry = reordered.category_classes.entry(cat).or_default();
            for c in classes {
                entry.insert(c.to_string());
                reordered.classes.insert(c.to_string());
            }
        }
        reordered.base_types = ["Clasped Sceptre", "Synthetic Base"]
            .into_iter()
            .map(String::from)
            .collect();
        reordered.domains = view.domains.clone();
        let mut cfg2 = GeneratorConfig::new("Synthetic Uber Test");
        cfg2.strictness = Strictness::UberEndgame;
        let other = emit(&cfg2, &reordered).expect("emit");
        // Not byte-equal to `first` (different view content) but deterministic:
        assert_eq!(
            other.as_bytes(),
            emit(&cfg2, &reordered).expect("emit").as_bytes()
        );

        let doc = Document::parse(&first);
        let diagnostics = doc.lint(|_| true);
        let errors: Vec<_> = diagnostics
            .iter()
            .filter(|d| d.severity == Severity::Error)
            .collect();
        assert!(
            errors.is_empty(),
            "generated document must lint clean: {errors:?}"
        );
        assert!(!doc.blocks().is_empty());
        // The last block is the bare Show guard.
        let last = doc.blocks().last().expect("blocks");
        assert_eq!(last.action, Action::Show);
        assert!(last.directives.is_empty(), "tail guard must be a bare Show");
        // Never-emitted directives.
        assert!(!first.contains("HasExplicitMod"));
        assert!(!first.contains('\r'), "generator emits clean LF");
        assert!(first.ends_with("Show\n\n"));
    }

    #[test]
    fn progression_gate_and_stage_changes() {
        let view = synthetic_view();
        let mut campaign = GeneratorConfig::new("Synthetic Campaign");
        campaign.strictness = Strictness::Strict;
        campaign.progression = ProgressionStage::Campaign;
        let out = emit(&campaign, &view).expect("emit");
        let doc = Document::parse(&out);
        assert!(
            doc.blocks().iter().all(|b| b.action == Action::Show),
            "non-endgame progressions must not emit any Hide block"
        );

        let mut strict_endgame = GeneratorConfig::new("Synthetic Strict");
        strict_endgame.strictness = Strictness::Strict;
        let out_strict = emit(&strict_endgame, &view).expect("emit");
        assert!(
            out_strict.contains("ItemLevel < 20"),
            "strict endgame hides gear junk"
        );
        assert!(
            out_strict.contains("ItemLevel < 10"),
            "strict endgame hides flask junk"
        );

        let soft = {
            let mut c = GeneratorConfig::new("Synthetic Soft");
            c.strictness = Strictness::Soft;
            emit(&c, &view).expect("emit")
        };
        assert_ne!(soft, out_strict, "stages must differ");
        assert_ne!(
            emit(&strict_endgame, &view).expect("emit"),
            emit(&uber_endgame(), &view).expect("emit"),
            "very strict vs uber endgame thresholds must differ"
        );
        // Uber thresholds are the highest of the table.
        let uber = emit(&uber_endgame(), &view).expect("emit");
        assert!(uber.contains("ItemLevel < 50"), "uber gear threshold");
        assert!(uber.contains("ItemLevel < 45"), "uber waystone threshold");
    }

    #[test]
    fn protection_wins_over_broad_hide_by_ordering() {
        let view = synthetic_view();
        let config = uber_endgame();
        let out = emit(&config, &view).expect("emit");
        let doc = Document::parse(&out);

        // No hide block may target the protected currency class at any stage.
        for b in doc.blocks() {
            if b.action == Action::Hide {
                assert!(
                    !b.directives.iter().any(|d| {
                        d.name == "Class" && d.args.iter().any(|t| t.text == "Stackable Currency")
                    }),
                    "currency must never be hide-targeted"
                );
            }
        }

        // A low-ilvl currency item still resolves to the protected Show block.
        let decision = doc.evaluate(|d| match d.name.as_str() {
            "Class" => Some(d.args.iter().any(|t| t.text == "Stackable Currency")),
            "ItemLevel" => Some(true), // the test item is far below every threshold
            _ => Some(false),
        });
        match decision {
            crate::Decision::Matched { line, action } => {
                assert_eq!(action, Action::Show);
                let first_hide = doc
                    .blocks()
                    .iter()
                    .find(|b| b.action == Action::Hide)
                    .map(|b| b.line);
                if let Some(h) = first_hide {
                    assert!(line < h, "protected block must precede hide blocks");
                }
            }
            other => panic!("currency item must match, got {other:?}"),
        }
    }

    #[test]
    fn quest_classes_get_protected_blocks_beside_the_directive_guard() {
        let mut view = synthetic_view();
        // "Quest Items" is a catalog-confirmed PoE2 class (392 entries in the
        // pinned release); mapping it here exercises the bridge path.
        view.category_classes
            .entry(Category::QuestAlwaysShow)
            .or_default()
            .insert("Quest Items".to_owned());
        view.classes.insert("Quest Items".to_owned());
        let config = uber_endgame();
        let out = emit(&config, &view).expect("emit");
        assert!(out.contains("AlwaysShow True"), "directive guard stays");
        assert!(
            out.contains("Class == \"Quest Items\""),
            "quest class block emitted beside the guard"
        );

        let doc = Document::parse(&out);
        let guard = doc
            .blocks()
            .iter()
            .find(|b| b.directives.iter().any(|d| d.name == "AlwaysShow"))
            .expect("guard block");
        let quest = doc
            .blocks()
            .iter()
            .find(|b| {
                b.action == Action::Show
                    && b.directives.iter().any(|d| {
                        d.name == "Class" && d.args.iter().any(|t| t.text == "Quest Items")
                    })
            })
            .expect("quest class block");
        assert!(guard.line < quest.line, "guard precedes the class block");
        if let Some(hide) = doc.blocks().iter().find(|b| b.action == Action::Hide) {
            assert!(quest.line < hide.line, "quest protection precedes hides");
        }
        // Quest items are never hide targets, even at Uber-Endgame.
        assert!(
            doc.blocks()
                .iter()
                .filter(|b| b.action == Action::Hide)
                .all(|b| !b
                    .directives
                    .iter()
                    .any(|d| d.name == "Class" && d.args.iter().any(|t| t.text == "Quest Items")))
        );
        // A flagged quest item resolves to a protected Show.
        let decision = doc.evaluate(|d| match d.name.as_str() {
            "Class" => Some(d.args.iter().any(|t| t.text == "Quest Items")),
            "AlwaysShow" => Some(true),
            _ => Some(false),
        });
        assert!(matches!(
            decision,
            crate::Decision::Matched {
                action: Action::Show,
                ..
            }
        ));
    }

    #[test]
    fn tier_modes_emit_exact_custom_positional_and_disabled_alerts() {
        let view = synthetic_view();
        let mut config = uber_endgame();
        config.protection.planned_base_types = vec!["Clasped Sceptre".into()];
        config.protection.identified_targets = vec![IdentifiedTarget {
            base: "Clasped Sceptre".into(),
            names: vec!["Chancellor's".into()],
        }];
        config
            .policy_overrides
            .insert(Category::Gear, Policy::Highlight);
        config.audio.volume = 222;
        config.audio.tier_modes = [
            (SoundTier::Protected, TierAlert::Positional),
            (
                SoundTier::Unique,
                TierAlert::RequiredCustom("Unique drop.wav".into()),
            ),
            (SoundTier::Highlight, TierAlert::Disabled),
            (
                SoundTier::BuildTarget,
                TierAlert::OptionalCustom("Craft.mp3;Base.wav".into()),
            ),
            (
                SoundTier::IdentifiedTarget,
                TierAlert::RequiredCustom("Perfect.wav".into()),
            ),
        ]
        .into_iter()
        .collect();
        let text = emit(&config, &view).unwrap();
        assert_eq!(text, emit(&config, &view).unwrap());
        for line in [
            "PlayAlertSoundPositional 1 222",
            "CustomAlertSound \"Unique drop.wav\" 222",
            "PlayAlertSound None",
            "PlayAlertSound 4 222\n    CustomAlertSoundOptional \"Craft.mp3;Base.wav\" 222",
            "CustomAlertSound \"Perfect.wav\" 222",
        ] {
            assert!(text.contains(line), "missing {line}");
        }
        let doc = Document::parse(&text);
        assert!(
            doc.lint(|_| true)
                .iter()
                .all(|d| d.severity != Severity::Error)
        );
        for names in ["../bad.wav", "https://example.com/a.mp3", "", "foo.wav;"] {
            config.audio.tier_modes.insert(
                SoundTier::BuildTarget,
                TierAlert::OptionalCustom(names.into()),
            );
            assert!(matches!(
                emit(&config, &view),
                Err(GeneratorError::InvalidAudio(_))
            ));
        }
    }

    #[test]
    fn planned_targets_are_distinct_protected_rules_and_unsafe_style_refused() {
        let mut view = synthetic_view();
        view.base_types.extend([
            "Synthetic Gear Base".to_owned(),
            "Synthetic Unique Base".to_owned(),
        ]);
        let mut config = uber_endgame();
        config.protection.planned_base_types = vec!["Synthetic Gear Base".into()];
        config.protection.planned_unique_base_types = vec!["Synthetic Unique Base".into()];
        config.audio.build_target_alert = 5;
        let text = emit(&config, &view).unwrap();
        assert!(text.contains("Rarity Normal Magic Rare\n"));
        assert!(text.contains("BaseType == \"Synthetic Unique Base\"\n    Rarity Unique"));
        let doc = Document::parse(&text);
        for (base, rarity) in [
            ("Synthetic Gear Base", "Rare"),
            ("Synthetic Unique Base", "Unique"),
        ] {
            let item = |d: &crate::Directive| match d.name.as_str() {
                "BaseType" => Some(d.args.iter().any(|t| t.text == base)),
                "Rarity" => Some(d.args.iter().any(|t| t.text == rarity)),
                "Class" => Some(d.args.iter().any(|t| t.text == "Synthetic Gear Class")),
                "ItemLevel" => Some(true),
                _ => Some(false),
            };
            assert!(matches!(
                doc.evaluate(item),
                crate::Decision::Matched {
                    action: Action::Show,
                    ..
                }
            ));
        }
        assert!(text.contains("PlayAlertSound 5 300"));
        assert!(text.contains("MinimapIcon 0 Purple Star"));
        config.theme.build_target.effect = "Purple\nHide".into();
        assert!(emit(&config, &view).is_err());
    }
    #[test]
    fn always_show_base_beats_junk_hide_and_plain_base_does_not() {
        let mut view = synthetic_view();
        view.base_types.insert("Synthetic Gear Base".to_owned());
        let mut config = uber_endgame();
        config.protection.always_show_base_types = vec!["Synthetic Gear Base".to_owned()];
        let out = emit(&config, &view).expect("emit");
        let doc = Document::parse(&out);

        // Item: synthetic gear class, synthetic base, ilvl 5 (matches the junk hide).
        let item = |d: &crate::Directive| match d.name.as_str() {
            "Class" => Some(d.args.iter().any(|t| t.text == "Synthetic Gear Class")),
            "BaseType" => Some(d.args.iter().any(|t| t.text == "Synthetic Gear Base")),
            "ItemLevel" => Some(true),
            _ => Some(false),
        };
        let protected = doc.evaluate(item);
        assert!(
            matches!(
                protected,
                crate::Decision::Matched {
                    action: Action::Show,
                    ..
                }
            ),
            "always-show base must win: {protected:?}"
        );

        // Same item without the protection: the junk hide wins (first match).
        config.protection.always_show_base_types.clear();
        let out2 = emit(&config, &view).expect("emit");
        let doc2 = Document::parse(&out2);
        let hidden = doc2.evaluate(item);
        assert!(
            matches!(
                hidden,
                crate::Decision::Matched {
                    action: Action::Hide,
                    ..
                }
            ),
            "without protection the junk hide must apply: {hidden:?}"
        );
    }

    #[test]
    fn unknown_entries_are_never_hidden_and_stay_visible() {
        let mut view = synthetic_view();
        view.classes.insert("BrandNewPatchClass".to_owned()); // known to catalog, unmapped
        let config = uber_endgame();
        let out = emit(&config, &view).expect("emit");
        let doc = Document::parse(&out);

        assert!(
            !out.contains("BrandNewPatchClass"),
            "unmapped classes get no block"
        );
        let report = coverage(&config, &view);
        assert_eq!(report.unmapped_catalog_classes, ["BrandNewPatchClass"]);

        // An item of the unknown class falls through every condition to the guard.
        let decision = doc.evaluate(|d| match d.name.as_str() {
            "Class" => Some(d.args.iter().any(|t| t.text == "BrandNewPatchClass")),
            _ => Some(false),
        });
        match decision {
            crate::Decision::Matched { line, action } => {
                assert_eq!(action, Action::Show);
                let last = doc.blocks().last().unwrap();
                assert_eq!(line, last.line, "unknown items resolve at the Show guard");
            }
            other => panic!("unknown item must match the guard, got {other:?}"),
        }
    }

    #[test]
    fn coverage_matrix_enumerates_stale_new_and_missing_domains() {
        let mut view = synthetic_view();
        // Catalog renamed one gear class and gained an unmapped-in-table one.
        view.category_classes
            .get_mut(&Category::Gear)
            .unwrap()
            .remove("Body Armours");
        view.category_classes
            .get_mut(&Category::Gear)
            .unwrap()
            .insert("New Patch Gear".to_owned());
        view.classes.insert("New Patch Gear".to_owned());
        // Two required domains missing from the pinned release view.
        view.domains.remove("Prefixes");
        view.domains.remove("Suffixes");

        let config = GeneratorConfig::new("Synthetic Coverage");
        let report = coverage(&config, &view);
        let gear = report
            .categories
            .iter()
            .find(|c| c.category == Category::Gear)
            .expect("gear coverage");
        assert!(gear.stale_defaults.contains(&"Body Armours".to_owned()));
        assert!(gear.catalog_only.contains(&"New Patch Gear".to_owned()));
        assert_eq!(report.unmapped_domains, ["Prefixes", "Suffixes"]);
        // Every required category appears exactly once, in declaration order.
        let order: Vec<Category> = report.categories.iter().map(|c| c.category).collect();
        assert_eq!(order, Category::ALL.to_vec());
        assert!(
            report.notes.iter().any(|n| n.contains("HasExplicitMod")),
            "engine-gap note is required"
        );
    }

    #[test]
    fn always_show_base_types_are_validated_fail_closed() {
        let view = synthetic_view();
        let mut config = uber_endgame();
        config.protection.always_show_base_types = vec!["Not In Catalog".to_owned()];
        assert_eq!(
            emit(&config, &view),
            Err(GeneratorError::UnknownBaseType("Not In Catalog".to_owned()))
        );
        config.protection.always_show_base_types = vec!["Bad\"Name".to_owned()];
        assert!(matches!(
            emit(&config, &view),
            Err(GeneratorError::InvalidBaseName(_))
        ));
        config.protection.always_show_base_types = vec!["Clasped Sceptre".to_owned()];
        let out = emit(&config, &view).expect("emit");
        assert!(out.contains("BaseType == \"Clasped Sceptre\""));
        // Empty catalog view is refused: no unverified names are ever emitted.
        assert_eq!(
            emit(&config, &CatalogView::default()),
            Err(GeneratorError::EmptyCatalogView)
        );
    }

    #[test]
    fn audio_and_threshold_bounds_are_confirmed_only() {
        let view = synthetic_view();
        let mut config = uber_endgame();
        config.audio.unique_alert = 0;
        assert_eq!(
            emit(&config, &view),
            Err(GeneratorError::AlertOutOfRange(0))
        );
        config.audio.unique_alert = 17;
        assert_eq!(
            emit(&config, &view),
            Err(GeneratorError::AlertOutOfRange(17))
        );
        config.audio.unique_alert = 3;
        config.audio.volume = 301;
        assert_eq!(
            emit(&config, &view),
            Err(GeneratorError::VolumeOutOfRange(301))
        );
        config.audio.volume = 300;
        config.junk_threshold_overrides.insert(Category::Gear, 101);
        assert_eq!(
            emit(&config, &view),
            Err(GeneratorError::ThresholdOutOfRange(101))
        );
        config.junk_threshold_overrides.clear();

        let out = emit(&config, &view).expect("emit");
        // Confirmed real-filter forms only.
        assert!(out.contains("PlayAlertSound 3 300"), "unique alert form");
        assert!(out.contains("PlayAlertSound 1 300"), "protected alert form");
        assert!(out.contains("DisableDropSound True"), "junk silence form");
        assert!(out.contains("MinimapIcon 1 Cyan Triangle"));
        assert!(out.contains("PlayEffect Cyan"));
    }

    #[test]
    fn name_validation_and_config_bounds() {
        let view = synthetic_view();
        let mut config = GeneratorConfig::new("");
        assert_eq!(emit(&config, &view), Err(GeneratorError::EmptyName));
        config.name = "x".repeat(129);
        assert_eq!(emit(&config, &view), Err(GeneratorError::NameTooLong));
        config.name = "Bad #Name".to_owned();
        assert_eq!(
            emit(&config, &view),
            Err(GeneratorError::NameHasForbiddenCharacter)
        );
        config.name = "Ok Name".to_owned();
        assert!(emit(&config, &view).is_ok());
    }

    #[test]
    fn strictness_diffs_are_transparent_and_complete() {
        assert!(strictness_diff(Strictness::Strict, Strictness::Strict).is_empty());
        let diff = strictness_diff(Strictness::Soft, Strictness::UberEndgame);
        assert!(!diff.is_empty());
        // Every changed category carries both sides of the change.
        for d in &diff {
            assert_ne!(d.from, d.to);
        }
        // Soft shows everything with no thresholds.
        for category in Category::ALL {
            let behavior = stage_behavior(category, Strictness::Soft);
            assert_eq!(behavior.policy, Policy::Show);
            assert_eq!(behavior.junk_threshold, None);
        }
        // The threshold table only tightens as stages rise.
        for pair in [
            (Strictness::Strict, Strictness::VeryStrict),
            (Strictness::VeryStrict, Strictness::Endgame),
            (Strictness::Endgame, Strictness::UberEndgame),
        ] {
            for category in Category::ALL {
                let a = default_junk_threshold(category, pair.0);
                let b = default_junk_threshold(category, pair.1);
                if let (Some(x), Some(y)) = (a, b) {
                    assert!(
                        y >= x,
                        "{category:?} threshold must not loosen: {a:?} -> {b:?}"
                    );
                }
            }
        }
    }

    #[test]
    fn protected_hide_policy_is_reported_inert_not_silent() {
        let mut config = uber_endgame();
        config
            .junk_threshold_overrides
            .insert(Category::Currency, 40);
        let report = coverage(&config, &synthetic_view());
        let currency = report
            .categories
            .iter()
            .find(|c| c.category == Category::Currency)
            .expect("currency coverage");
        assert!(
            currency.emission.contains("inert"),
            "a hide on a protected category must be reported inert: {}",
            currency.emission
        );
        // And the emitted document contains no currency hide block.
        let out = emit(&config, &synthetic_view()).expect("emit");
        let doc = Document::parse(&out);
        assert!(
            doc.blocks()
                .iter()
                .filter(|b| b.action == Action::Hide)
                .all(|b| !b
                    .directives
                    .iter()
                    .any(|d| d.name == "Class"
                        && d.args.iter().any(|t| t.text == "Stackable Currency")))
        );
    }

    #[test]
    fn overrides_apply_and_keep_determinism() {
        let view = synthetic_view();
        let mut config = GeneratorConfig::new("Synthetic Override");
        config.strictness = Strictness::Soft;
        config
            .policy_overrides
            .insert(Category::Gear, Policy::Highlight);
        config.junk_threshold_overrides.insert(Category::Gear, 25);
        config.progression = ProgressionStage::Endgame;
        let out = emit(&config, &view).expect("emit");
        assert!(out.contains("SetFontSize 45"), "override styling emitted");
        assert!(out.contains("ItemLevel < 25"), "override threshold emitted");
        let doc = Document::parse(&out);
        assert!(
            doc.lint(|_| true)
                .iter()
                .all(|d| d.severity != Severity::Error)
        );
        // Coverage explains the soft-stage + override combination honestly.
        let report = coverage(&config, &view);
        let gear = report
            .categories
            .iter()
            .find(|c| c.category == Category::Gear)
            .expect("gear");
        assert_eq!(gear.policy, Policy::Highlight);
        assert_eq!(gear.junk_threshold, Some(25));
    }
}
