//! Immutable native draft; no inferred requirements, affixes or combat output.
use serde_json::{Value, json};
use std::collections::{BTreeMap, BTreeSet};
use std::{fmt, str::FromStr};

pub const MAX_SKILL_GROUPS: usize = 16;
pub const MAX_LINKS_PER_GROUP: usize = 5;

#[derive(Clone, Copy, Debug, Eq, PartialEq, Ord, PartialOrd)]
pub enum Slot {
    MainHand,
    OffHand,
    Helmet,
    Body,
    Gloves,
    Boots,
    Belt,
    Amulet,
    RingLeft,
    RingRight,
    LifeFlask,
    ManaFlask,
    Charm1,
    Charm2,
    Charm3,
}
impl Slot {
    pub const ALL: [Self; 15] = [
        Self::MainHand,
        Self::OffHand,
        Self::Helmet,
        Self::Body,
        Self::Gloves,
        Self::Boots,
        Self::Belt,
        Self::Amulet,
        Self::RingLeft,
        Self::RingRight,
        Self::LifeFlask,
        Self::ManaFlask,
        Self::Charm1,
        Self::Charm2,
        Self::Charm3,
    ];
    /// Legacy calculation rows have stable slot keys distinct from the save schema.
    pub fn calculation_key(self) -> &'static str {
        match self {
            Self::MainHand => "main",
            Self::OffHand => "off",
            Self::Helmet => "head",
            Self::Body => "body",
            Self::Gloves => "gloves",
            Self::Boots => "boots",
            Self::Belt => "belt",
            Self::Amulet => "amulet",
            Self::RingLeft => "ring1",
            Self::RingRight => "ring2",
            Self::LifeFlask => "life",
            Self::ManaFlask => "mana",
            Self::Charm1 => "charm1",
            Self::Charm2 => "charm2",
            Self::Charm3 => "charm3",
        }
    }
    pub fn key(self) -> &'static str {
        match self {
            Self::MainHand => "mainHand",
            Self::OffHand => "offHand",
            Self::Helmet => "helmet",
            Self::Body => "body",
            Self::Gloves => "gloves",
            Self::Boots => "boots",
            Self::Belt => "belt",
            Self::Amulet => "amulet",
            Self::RingLeft => "ringLeft",
            Self::RingRight => "ringRight",
            Self::LifeFlask => "lifeFlask",
            Self::ManaFlask => "manaFlask",
            Self::Charm1 => "charm1",
            Self::Charm2 => "charm2",
            Self::Charm3 => "charm3",
        }
    }
}
impl FromStr for Slot {
    type Err = Error;
    fn from_str(s: &str) -> Result<Self, Error> {
        Self::ALL
            .into_iter()
            .find(|k| k.key() == s)
            .ok_or_else(|| Error::BadSlot(s.into()))
    }
}
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum PairedMelee {
    Axe,
    Mace,
    Sword,
    Claw,
    Dagger,
    Flail,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum GearClass {
    OneHandWeapon,
    PairedMelee(PairedMelee),
    TwoHandWeapon,
    Bow,
    Sceptre,
    Shield,
    Focus,
    Quiver,
    Helmet,
    Body,
    Gloves,
    Boots,
    Belt,
    Amulet,
    Ring,
    LifeFlask,
    ManaFlask,
    Charm,
}
impl GearClass {
    /// Categories are the exact labels in the pinned base-items catalog. No
    /// inference from display substring, localized label or unique category.
    pub fn from_base_category(s: &str) -> Option<Self> {
        Some(match s {
            "One Hand Axes" => Self::PairedMelee(PairedMelee::Axe),
            "One Hand Maces" => Self::PairedMelee(PairedMelee::Mace),
            "One Hand Swords" => Self::PairedMelee(PairedMelee::Sword),
            "Claws" => Self::PairedMelee(PairedMelee::Claw),
            "Daggers" => Self::PairedMelee(PairedMelee::Dagger),
            "Flails" => Self::PairedMelee(PairedMelee::Flail),
            "Spears" | "Wands" => Self::OneHandWeapon,
            "Bows" => Self::Bow,
            // Steam 27491293: WieldableClasses row 22 → ItemClasses row 98
            // (TrapTool), TwoWeaponSlots = 1. This is eligibility only.
            "Traps" => Self::TwoHandWeapon,
            "Crossbows" | "Quarterstaves" | "Staves" | "Two Hand Axes" | "Two Hand Maces"
            | "Two Hand Swords" | "Talismans" => Self::TwoHandWeapon,
            "Sceptres" => Self::Sceptre,
            "Bucklers" | "Crest Shields" | "Targes" | "Tower Shields" => Self::Shield,
            "Foci" => Self::Focus,
            "Quivers" => Self::Quiver,
            "Helmets" => Self::Helmet,
            "Body Armours" => Self::Body,
            "Gloves" => Self::Gloves,
            "Boots" => Self::Boots,
            "Belts" => Self::Belt,
            "Amulets" => Self::Amulet,
            "Rings" => Self::Ring,
            "Life Flasks" => Self::LifeFlask,
            "Mana Flasks" => Self::ManaFlask,
            "Charms" => Self::Charm,
            _ => return None,
        })
    }
    pub fn fits(self, s: Slot) -> bool {
        match s {
            Slot::MainHand => matches!(
                self,
                Self::OneHandWeapon
                    | Self::PairedMelee(_)
                    | Self::TwoHandWeapon
                    | Self::Bow
                    | Self::Sceptre
            ),
            Slot::OffHand => matches!(
                self,
                Self::PairedMelee(_) | Self::Shield | Self::Focus | Self::Sceptre | Self::Quiver
            ),
            Slot::Helmet => self == Self::Helmet,
            Slot::Body => self == Self::Body,
            Slot::Gloves => self == Self::Gloves,
            Slot::Boots => self == Self::Boots,
            Slot::Belt => self == Self::Belt,
            Slot::Amulet => self == Self::Amulet,
            Slot::RingLeft | Slot::RingRight => self == Self::Ring,
            Slot::LifeFlask => self == Self::LifeFlask,
            Slot::ManaFlask => self == Self::ManaFlask,
            Slot::Charm1 | Slot::Charm2 | Slot::Charm3 => self == Self::Charm,
        }
    }
}
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ItemKind {
    Base,
    Unique,
}
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct GearSpec {
    pub id: String,
    pub class: GearClass,
    pub kind: ItemKind,
}
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum GemKind {
    Skill,
    Support,
}
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct GemSpec {
    pub id: String,
    pub kind: GemKind,
}
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Compatibility {
    Verified,
    Incompatible,
    Unverified,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum LinkedRole {
    Triggered,
    Proxy,
}

/// A restriction from a versioned item-class source. Absence of a projected
/// policy is not proof of unrestricted wielding; older records retain their
/// previous behavior. An explicitly unverified changed rule blocks a pair.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum HandPolicy {
    #[default]
    NoEvidence,
    NoDualWield,
    OnlyClaw,
    Unverified,
}
impl HandPolicy {
    pub fn from_source(value: Option<&Value>, class: GearClass) -> Self {
        let Some(value) = value else {
            return Self::NoEvidence;
        };
        if value["schema"] != 1 {
            return Self::Unverified;
        }
        match (value["class"].as_str(), value["rule"].as_str(), class) {
            (Some("Flail"), Some("noDualWield"), GearClass::PairedMelee(PairedMelee::Flail))
            | (Some("Spear"), Some("noDualWield"), GearClass::OneHandWeapon) => Self::NoDualWield,
            (Some("Claw"), Some("onlyClaw"), GearClass::PairedMelee(PairedMelee::Claw)) => {
                Self::OnlyClaw
            }
            _ => Self::Unverified,
        }
    }
}

/// Shared additional constraints (not a general proof of legality). An
/// offhand alone may be saved as a planned target; when both are present,
/// validate the exact main/off pair before it participates in calculations.
pub fn check_hand_policy(
    main: Option<(GearClass, HandPolicy)>,
    off: Option<(GearClass, HandPolicy)>,
) -> Result<(), Error> {
    let (Some((main, m)), Some((off, o))) = (main, off) else {
        return Ok(());
    };
    if matches!(m, HandPolicy::Unverified) || matches!(o, HandPolicy::Unverified) {
        return Err(Error::UnverifiedHandRule);
    }
    let weapon = |class| {
        matches!(
            class,
            GearClass::OneHandWeapon
                | GearClass::PairedMelee(_)
                | GearClass::TwoHandWeapon
                | GearClass::Bow
        )
    };
    if (m == HandPolicy::NoDualWield && weapon(off))
        || (o == HandPolicy::NoDualWield && weapon(main))
    {
        return Err(Error::NoDualWield);
    }
    let claw = GearClass::PairedMelee(PairedMelee::Claw);
    if (m == HandPolicy::OnlyClaw && off != claw) || (o == HandPolicy::OnlyClaw && main != claw) {
        return Err(Error::ClawOffhand);
    }
    Ok(())
}

/// Adapters must return an exact pinned record and classify unique items by
/// their confirmed underlying base (never a generic "Mace"/"Shield" display
/// category). An unsupported or ambiguous item returns None.
pub trait Resolver {
    fn gear(&self, id: &str) -> Option<GearSpec>;
    fn gem(&self, id: &str) -> Option<GemSpec>;
    fn hand_policy(&self, _gear: &GearSpec) -> HandPolicy {
        HandPolicy::NoEvidence
    }
    /// Exact rules for an active child gem. A possible-but-unverified link
    /// stays unavailable, rather than counting as a support or self-cast.
    fn linked_skill_role(
        &self,
        _parent: &GemSpec,
        _child: &GemSpec,
        _level: u8,
    ) -> Option<LinkedRole> {
        None
    }

    /// Optional stricter rule for newly saved child links. Existing records
    /// retain the structural/socket validation above so they can be repaired.
    fn linked_skill_placement_allowed(&self, _parent: &GemSpec, _child: &GemSpec) -> bool {
        true
    }

    /// New placements can be stricter than reopening historical links.
    fn support_placement_allowed(&self, _id: &str) -> bool {
        true
    }

    fn support_categories(&self, _id: &str) -> Vec<String> {
        Vec::new()
    }
    fn compatibility(&self, _skill: &GemSpec, _support: &GemSpec) -> Compatibility {
        Compatibility::Unverified
    }
    /// Check a proposed link in the context of other sockets in its group.
    /// Resolvers with only base skill-type evidence keep their prior behavior.
    fn compatibility_with_links(
        &self,
        skill: &GemSpec,
        support: &GemSpec,
        _other_supports: &[String],
    ) -> Compatibility {
        self.compatibility(skill, support)
    }
}

#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct Draft {
    gear: BTreeMap<Slot, String>,
    skills: Vec<SkillGroup>,
}
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct LinkedSkill {
    pub gem: String,
    pub level: u8,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct SkillGroup {
    gem: String,
    level: Option<u8>,
    supports: Vec<String>,
    linked_skills: Vec<LinkedSkill>,
}
impl SkillGroup {
    pub fn gem(&self) -> &str {
        &self.gem
    }
    pub fn level(&self) -> Option<u8> {
        self.level
    }
    pub fn supports(&self) -> &[String] {
        &self.supports
    }
    pub fn linked_skills(&self) -> &[LinkedSkill] {
        &self.linked_skills
    }
}
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct LinkDiagnostic {
    pub group: usize,
    pub skill: String,
    pub support: String,
    pub compatibility: Compatibility,
}
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum Error {
    InvalidDocument,
    InvalidId,
    BadSlot(String),
    GearUnknown(String),
    GemUnknown(String),
    WrongGearSlot { slot: Slot, id: String },
    UnsupportedOffhand(String),
    TwoHandOffhand,
    DoubleSceptre,
    MismatchedDualWeapons,
    NoDualWield,
    ClawOffhand,
    UnverifiedHandRule,
    WrongGemKind(String),
    BadGroup,
    TooManyGroups,
    TooManySupports,
    InvalidGemLevel,
    DuplicateSupport(String),
    RetiredSupport(String),
    IncompatibleLinkedSkill { parent: String, child: String },
    DuplicateCategory(String),
    IncompatibleSupport { skill: String, support: String },
}
impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        use Error::*;
        match self {
            InvalidDocument => write!(f, "Invalid or unsupported loadout draft schema."),
            InvalidId => write!(f, "Expected an exact nonempty catalog ID."),
            BadSlot(s) => write!(f, "Unknown equipment slot: {s}."),
            GearUnknown(id) => write!(f, "Unresolved or unsupported gear catalog entry: {id}."),
            GemUnknown(id) => write!(f, "Unresolved or unsupported gem catalog entry: {id}."),
            WrongGearSlot { slot, id } => write!(f, "{id} does not fit {}.", slot.key()),
            UnsupportedOffhand(id) => write!(
                f,
                "Offhand combination for {id} is not validated in this editor."
            ),
            TwoHandOffhand => write!(
                f,
                "Remove the offhand before equipping a two-handed weapon."
            ),
            MismatchedDualWeapons => write!(f, "Dual wielding requires matching weapon classes."),
            NoDualWield => write!(f, "The selected weapon cannot be dual wielded."),
            ClawOffhand => write!(f, "A Claw may only be combined with another Claw."),
            UnverifiedHandRule => {
                write!(f, "The current source does not verify this hand pairing.")
            }

            DoubleSceptre => write!(
                f,
                "Two-sceptre combinations are not supported in this editor."
            ),
            WrongGemKind(id) => write!(f, "{id} is not the expected skill/support catalog kind."),
            BadGroup => write!(f, "No such skill group."),
            TooManyGroups => write!(f, "The draft has too many skill groups."),
            TooManySupports => write!(f, "The draft group has too many support links."),
            InvalidGemLevel => write!(
                f,
                "Use an unmodified base gem level from 1 to 20, or leave it unrecorded."
            ),
            RetiredSupport(id) => write!(f, "{id} is no longer available for new support links."),
            DuplicateSupport(id) => write!(f, "The same support {id} is already in this group."),
            DuplicateCategory(id) => write!(
                f,
                "Only one support from category {id} can occupy a skill group."
            ),
            IncompatibleLinkedSkill { parent, child } => {
                write!(
                    f,
                    "No verified active-skill link from {parent} to {child} at this level."
                )
            }
            IncompatibleSupport { skill, support } => {
                write!(f, "{support} is marked incompatible with {skill}.")
            }
        }
    }
}
impl std::error::Error for Error {}
fn id_ok(id: &str) -> bool {
    !id.is_empty() && id.len() <= 512 && !id.chars().any(|c| c.is_control() || c.is_whitespace())
}
fn gear(id: &str, r: &impl Resolver) -> Result<GearSpec, Error> {
    if !id_ok(id) {
        return Err(Error::InvalidId);
    }
    r.gear(id)
        .filter(|v| v.id == id)
        .ok_or_else(|| Error::GearUnknown(id.into()))
}
fn gem(id: &str, kind: GemKind, r: &impl Resolver) -> Result<GemSpec, Error> {
    if !id_ok(id) {
        return Err(Error::InvalidId);
    }
    let g = r
        .gem(id)
        .filter(|v| v.id == id)
        .ok_or_else(|| Error::GemUnknown(id.into()))?;
    if g.kind != kind {
        return Err(Error::WrongGemKind(id.into()));
    }
    Ok(g)
}
impl Draft {
    pub fn equipped(&self, slot: Slot) -> Option<&str> {
        self.gear.get(&slot).map(String::as_str)
    }
    pub fn groups(&self) -> &[SkillGroup] {
        &self.skills
    }
    pub fn equip(&self, slot: Slot, id: Option<&str>, r: &impl Resolver) -> Result<Self, Error> {
        let mut next = self.clone();
        if let Some(id) = id {
            next.gear.insert(slot, id.into());
        } else {
            next.gear.remove(&slot);
        }
        next.validate(r)?;
        if matches!(slot, Slot::MainHand | Slot::OffHand) && self.equipped(slot) != id {
            next.validate_hand_policy(r)?;
        }
        Ok(next)
    }
    pub fn validate_hand_policy(&self, r: &impl Resolver) -> Result<(), Error> {
        let read = |slot| {
            self.equipped(slot)
                .map(|id| gear(id, r).map(|spec| (spec.class, r.hand_policy(&spec))))
                .transpose()
        };
        check_hand_policy(read(Slot::MainHand)?, read(Slot::OffHand)?)
    }
    /// Index equal to len appends. Replacing a different active gem clears
    /// its old links; no support is silently carried to a different skill.
    pub fn set_skill_group(
        &self,
        index: usize,
        id: &str,
        r: &impl Resolver,
    ) -> Result<Self, Error> {
        let mut next = self.clone();
        if index > next.skills.len() {
            return Err(Error::BadGroup);
        }
        if index == next.skills.len() {
            if index >= MAX_SKILL_GROUPS {
                return Err(Error::TooManyGroups);
            }
            next.skills.push(SkillGroup {
                gem: id.into(),
                level: None,
                supports: vec![],
                linked_skills: vec![],
            });
        } else if next.skills[index].gem != id {
            next.skills[index] = SkillGroup {
                gem: id.into(),
                level: None,
                supports: vec![],
                linked_skills: vec![],
            };
        }
        next.validate(r)?;
        Ok(next)
    }
    pub fn set_linked_skill(
        &self,
        group: usize,
        slot: usize,
        id: &str,
        level: u8,
        r: &impl Resolver,
    ) -> Result<Self, Error> {
        let mut next = self.clone();
        let children = &mut next
            .skills
            .get_mut(group)
            .ok_or(Error::BadGroup)?
            .linked_skills;
        if slot > children.len() {
            return Err(Error::BadGroup);
        }
        let child = LinkedSkill {
            gem: id.into(),
            level,
        };
        if slot == children.len() {
            children.push(child);
        } else {
            children[slot] = child;
        }
        next.validate(r)?;
        let parent = gem(next.skills[group].gem(), GemKind::Skill, r)?;
        let child = gem(id, GemKind::Skill, r)?;
        if !r.linked_skill_placement_allowed(&parent, &child) {
            return Err(Error::IncompatibleLinkedSkill {
                parent: parent.id,
                child: child.id,
            });
        }
        Ok(next)
    }

    pub fn remove_linked_skill(
        &self,
        group: usize,
        slot: usize,
        r: &impl Resolver,
    ) -> Result<Self, Error> {
        let mut next = self.clone();
        let children = &mut next
            .skills
            .get_mut(group)
            .ok_or(Error::BadGroup)?
            .linked_skills;
        if slot >= children.len() {
            return Err(Error::BadGroup);
        }
        children.remove(slot);
        next.validate(r)?;
        Ok(next)
    }

    pub fn set_gem_level(
        &self,
        index: usize,
        level: Option<u8>,
        r: &impl Resolver,
    ) -> Result<Self, Error> {
        if level.is_some_and(|n| !(1..=20).contains(&n)) {
            return Err(Error::InvalidGemLevel);
        }
        let mut next = self.clone();
        let g = next.skills.get_mut(index).ok_or(Error::BadGroup)?;
        g.level = level;
        next.validate(r)?;
        Ok(next)
    }
    pub fn remove_skill_group(&self, index: usize, r: &impl Resolver) -> Result<Self, Error> {
        let mut next = self.clone();
        if index >= next.skills.len() {
            return Err(Error::BadGroup);
        }
        next.skills.remove(index);
        next.validate(r)?;
        Ok(next)
    }
    pub fn add_support(&self, index: usize, id: &str, r: &impl Resolver) -> Result<Self, Error> {
        if !r.support_placement_allowed(id) {
            return Err(Error::RetiredSupport(id.into()));
        }
        let mut next = self.clone();
        next.skills
            .get_mut(index)
            .ok_or(Error::BadGroup)?
            .supports
            .push(id.into());
        next.validate(r)?;
        Ok(next)
    }
    /// Atomically replace one link in place. The former link does not
    /// participate in compatibility or support-family checks.
    pub fn replace_support(
        &self,
        group: usize,
        slot: usize,
        id: &str,
        r: &impl Resolver,
    ) -> Result<Self, Error> {
        let mut next = self.clone();
        let link = next
            .skills
            .get_mut(group)
            .and_then(|g| g.supports.get_mut(slot))
            .ok_or(Error::BadGroup)?;
        if *link != id && !r.support_placement_allowed(id) {
            return Err(Error::RetiredSupport(id.into()));
        }
        *link = id.into();
        next.validate(r)?;
        Ok(next)
    }
    pub fn remove_support(&self, index: usize, id: &str, r: &impl Resolver) -> Result<Self, Error> {
        let mut next = self.clone();
        let g = next.skills.get_mut(index).ok_or(Error::BadGroup)?;
        g.supports.retain(|v| v != id);
        next.validate(r)?;
        Ok(next)
    }
    /// Revalidate exact references, structural rules and each known link. An
    /// unresolved semantic link can be retained as a plan, but is diagnostic
    /// and shall not be passed to any verified calculator.
    pub fn validate(&self, r: &impl Resolver) -> Result<Vec<LinkDiagnostic>, Error> {
        let mut hands = BTreeMap::new();
        for (&slot, id) in &self.gear {
            let spec = gear(id, r)?;
            if !spec.class.fits(slot) {
                if slot == Slot::OffHand && spec.class == GearClass::OneHandWeapon {
                    return Err(Error::UnsupportedOffhand(id.into()));
                }
                return Err(Error::WrongGearSlot {
                    slot,
                    id: id.into(),
                });
            }
            if matches!(slot, Slot::MainHand | Slot::OffHand) {
                hands.insert(slot, spec.class);
            }
        }
        if let Some(off) = hands.get(&Slot::OffHand).copied() {
            let main = hands.get(&Slot::MainHand).copied();
            match (main, off) {
                // Store the quiver as an independent planned off hand.
                // Its effects are only evaluated by a bow-aware calculation.
                (_, GearClass::Quiver) => {}
                (Some(GearClass::Bow | GearClass::TwoHandWeapon), _) => {
                    return Err(Error::TwoHandOffhand);
                }
                (Some(main), off @ GearClass::PairedMelee(_)) if main != off => {
                    return Err(Error::MismatchedDualWeapons);
                }
                _ => {}
            }
        }
        if hands.get(&Slot::OffHand) == Some(&GearClass::Sceptre)
            && hands.get(&Slot::MainHand) == Some(&GearClass::Sceptre)
        {
            return Err(Error::DoubleSceptre);
        }
        if self.skills.len() > MAX_SKILL_GROUPS {
            return Err(Error::TooManyGroups);
        }
        let mut diagnostics = Vec::new();
        for (i, g) in self.skills.iter().enumerate() {
            let s = gem(&g.gem, GemKind::Skill, r)?;
            if g.supports.len() + g.linked_skills.len() > MAX_LINKS_PER_GROUP {
                return Err(Error::TooManySupports);
            }
            let mut nested = BTreeSet::new();
            for entry in &g.linked_skills {
                if !(1..=20).contains(&entry.level) {
                    return Err(Error::InvalidGemLevel);
                }
                let child = gem(&entry.gem, GemKind::Skill, r)?;
                if child.id == s.id
                    || !nested.insert(child.id.clone())
                    || r.linked_skill_role(&s, &child, entry.level).is_none()
                {
                    return Err(Error::IncompatibleLinkedSkill {
                        parent: s.id.clone(),
                        child: child.id,
                    });
                }
            }
            let mut ids = BTreeSet::new();
            let mut families = BTreeSet::new();
            for id in &g.supports {
                if !ids.insert(id) {
                    return Err(Error::DuplicateSupport(id.into()));
                }
                let u = gem(id, GemKind::Support, r)?;
                let unique = r
                    .support_categories(id)
                    .into_iter()
                    .collect::<BTreeSet<_>>();
                for family in unique {
                    if !families.insert(family.clone()) {
                        return Err(Error::DuplicateCategory(family));
                    }
                }
                let status = r.compatibility_with_links(&s, &u, &g.supports);
                match status {
                    Compatibility::Verified => {}
                    Compatibility::Unverified => diagnostics.push(LinkDiagnostic {
                        group: i,
                        skill: s.id.clone(),
                        support: u.id,
                        compatibility: status,
                    }),
                    Compatibility::Incompatible => {
                        return Err(Error::IncompatibleSupport {
                            skill: s.id,
                            support: u.id,
                        });
                    }
                }
            }
        }
        Ok(diagnostics)
    }
    pub fn to_json(&self) -> Value {
        let gear = self
            .gear
            .iter()
            .map(|(s, id)| (s.key(), id.clone()))
            .collect::<BTreeMap<_, _>>();
        let mut schema = 1;
        let skills = self
            .skills
            .iter()
            .map(|g| {
                let mut row = json!({"gem":g.gem,"level":g.level,"supports":g.supports});
                if !g.linked_skills.is_empty() {
                    schema = 2;
                    row["linkedSkills"] = json!(
                        g.linked_skills
                            .iter()
                            .map(|s| json!({"gem":s.gem,"level":s.level}))
                            .collect::<Vec<_>>()
                    );
                }
                row
            })
            .collect::<Vec<_>>();
        json!({"schema":schema,"gear":gear,"skills":skills})
    }
    pub fn from_json(v: &Value, r: &impl Resolver) -> Result<Self, Error> {
        let schema = v["schema"].as_u64().ok_or(Error::InvalidDocument)?;
        if !v.as_object().is_some_and(|o| o.len() == 3) || !matches!(schema, 1 | 2) {
            return Err(Error::InvalidDocument);
        }
        let mut gear = BTreeMap::new();
        let object = v["gear"].as_object().ok_or(Error::InvalidDocument)?;
        if object.len() > Slot::ALL.len() {
            return Err(Error::InvalidDocument);
        }
        for (k, v) in object {
            let id = v.as_str().ok_or(Error::InvalidDocument)?;
            if !id_ok(id) {
                return Err(Error::InvalidId);
            }
            gear.insert(k.parse()?, id.into());
        }
        let groups = v["skills"].as_array().ok_or(Error::InvalidDocument)?;
        if groups.len() > MAX_SKILL_GROUPS {
            return Err(Error::TooManyGroups);
        }
        let mut skills = Vec::new();
        for g in groups {
            if !g.as_object().is_some_and(|o| {
                o.contains_key("gem")
                    && o.contains_key("supports")
                    && o.keys().all(|k| {
                        matches!(k.as_str(), "gem" | "level" | "supports")
                            || (schema == 2 && k == "linkedSkills")
                    })
            }) {
                return Err(Error::InvalidDocument);
            }
            let id = g["gem"].as_str().ok_or(Error::InvalidDocument)?;
            if !id_ok(id) {
                return Err(Error::InvalidId);
            }
            let raw = g["supports"].as_array().ok_or(Error::InvalidDocument)?;
            if raw.len() > MAX_LINKS_PER_GROUP {
                return Err(Error::TooManySupports);
            }
            let mut supports = Vec::new();
            for v in raw {
                let s = v.as_str().ok_or(Error::InvalidDocument)?;
                if !id_ok(s) {
                    return Err(Error::InvalidId);
                }
                supports.push(s.into());
            }
            let level = if g["level"].is_null() {
                None
            } else {
                Some(
                    g["level"]
                        .as_u64()
                        .and_then(|n| u8::try_from(n).ok())
                        .filter(|n| (1..=20).contains(n))
                        .ok_or(Error::InvalidGemLevel)?,
                )
            };
            let mut linked_skills = Vec::new();
            if let Some(raw) = g.get("linkedSkills") {
                let children = raw.as_array().ok_or(Error::InvalidDocument)?;
                if supports.len() + children.len() > MAX_LINKS_PER_GROUP {
                    return Err(Error::TooManySupports);
                }
                for child in children {
                    if !child.as_object().is_some_and(|o| {
                        o.len() == 2 && o.contains_key("gem") && o.contains_key("level")
                    }) {
                        return Err(Error::InvalidDocument);
                    }
                    let gem = child["gem"]
                        .as_str()
                        .filter(|id| id_ok(id))
                        .ok_or(Error::InvalidId)?;
                    let level = child["level"]
                        .as_u64()
                        .and_then(|n| u8::try_from(n).ok())
                        .filter(|n| (1..=20).contains(n))
                        .ok_or(Error::InvalidGemLevel)?;
                    linked_skills.push(LinkedSkill {
                        gem: gem.into(),
                        level,
                    });
                }
            }
            skills.push(SkillGroup {
                gem: id.into(),
                level,
                supports,
                linked_skills,
            });
        }
        if schema == 2 && skills.iter().all(|group| group.linked_skills.is_empty()) {
            return Err(Error::InvalidDocument);
        }
        let draft = Self { gear, skills };
        draft.validate(r)?;
        Ok(draft)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    const WAND: &str = "Metadata/Items/Weapons/OneHandWeapons/Wands/FourWand1";
    const BOW: &str = "Metadata/Items/Weapons/TwoHandWeapons/Bows/FourBow1";
    const QUIVER: &str = "Metadata/Items/Quivers/FourQuiver1";
    const TALISMAN: &str = "Metadata/Items/Weapons/TwoHandWeapons/Talismans/Talisman1";
    const LIFE: &str = "Metadata/Items/Flasks/FourFlaskLife1";
    const FOCUS: &str = "Metadata/Items/Armours/Focii/FourFocus1";
    const SCEPTRE: &str = "Metadata/Items/Weapons/OneHandWeapons/Sceptres/FourSceptre8";
    const BRAMBLE: &str = "unique:0";
    const ULLR: &str = "unique:110";
    const UNEARTH: &str = "Metadata/Items/Gem/SkillGemUnearth";
    const SPIRITS: &str = "Metadata/Items/Gem/SkillGemRagingSpirits";
    const MASTERY: &str = "Metadata/Items/Gems/SupportGemMinionMastery";
    const HEX: &str = "Metadata/Items/Gem/SupportGemAbidingHex";
    struct PinnedFixture;
    impl Resolver for PinnedFixture {
        fn gear(&self, id: &str) -> Option<GearSpec> {
            let category = match id {
                WAND => "Wands",
                BOW => "Bows",
                QUIVER => "Quivers",
                TALISMAN => "Talismans",
                LIFE => "Life Flasks",
                FOCUS => "Foci",
                SCEPTRE => "Sceptres",
                BRAMBLE => "Body Armours",
                ULLR => "Boots",
                "broken-alias" => return self.gear(WAND),
                _ => return None,
            };
            Some(GearSpec {
                id: id.into(),
                class: GearClass::from_base_category(category)?,
                kind: if id.starts_with("unique:") {
                    ItemKind::Unique
                } else {
                    ItemKind::Base
                },
            })
        }
        fn gem(&self, id: &str) -> Option<GemSpec> {
            Some(GemSpec {
                id: id.into(),
                kind: match id {
                    UNEARTH | SPIRITS => GemKind::Skill,
                    MASTERY | HEX => GemKind::Support,
                    _ => return None,
                },
            })
        }
        // Synthetic compatibility fixture only: not evidence for actual game mechanics.
        fn compatibility(&self, _s: &GemSpec, u: &GemSpec) -> Compatibility {
            if u.id == HEX {
                Compatibility::Incompatible
            } else {
                Compatibility::Unverified
            }
        }
    }
    #[test]
    fn exact_slot_matching_and_handedness_without_mutation() {
        let r = PinnedFixture;
        let empty = Draft::default();
        assert!(matches!(
            empty.equip(Slot::Body, Some(WAND), &r),
            Err(Error::WrongGearSlot { .. })
        ));
        assert!(matches!(
            empty.equip(Slot::Helmet, Some(BRAMBLE), &r),
            Err(Error::WrongGearSlot { .. })
        ));
        assert!(matches!(
            empty.equip(Slot::MainHand, Some("Clasped Sceptre"), &r),
            Err(Error::InvalidId)
        ));
        assert!(matches!(
            empty.equip(Slot::MainHand, Some("broken-alias"), &r),
            Err(Error::GearUnknown(_))
        ));
        let with_focus = empty.equip(Slot::OffHand, Some(FOCUS), &r).unwrap();
        assert!(empty.equipped(Slot::OffHand).is_none());
        assert_eq!(
            with_focus.equip(Slot::MainHand, Some(BOW), &r),
            Err(Error::TwoHandOffhand)
        );
        let with_bow = empty.equip(Slot::MainHand, Some(BOW), &r).unwrap();
        assert_eq!(
            with_bow.equip(Slot::OffHand, Some(FOCUS), &r),
            Err(Error::TwoHandOffhand)
        );
        let ranged = with_bow.equip(Slot::OffHand, Some(QUIVER), &r).unwrap();
        assert_eq!(ranged.equipped(Slot::OffHand), Some(QUIVER));
        assert_eq!(Draft::from_json(&ranged.to_json(), &r).unwrap(), ranged);
        let switched = ranged.equip(Slot::MainHand, Some(TALISMAN), &r).unwrap();
        assert_eq!(switched.equipped(Slot::OffHand), Some(QUIVER));
        let quiver_first = empty.equip(Slot::OffHand, Some(QUIVER), &r).unwrap();
        assert_eq!(quiver_first.equipped(Slot::MainHand), None);
        assert_eq!(
            Draft::from_json(&quiver_first.to_json(), &r).unwrap(),
            quiver_first
        );
        assert!(empty.equip(Slot::LifeFlask, Some(LIFE), &r).is_ok());
        assert!(empty.equip(Slot::ManaFlask, Some(LIFE), &r).is_err());
        let selected = with_focus
            .equip(Slot::MainHand, Some(WAND), &r)
            .unwrap()
            .equip(Slot::Body, Some(BRAMBLE), &r)
            .unwrap()
            .equip(Slot::Boots, Some(ULLR), &r)
            .unwrap();
        assert_eq!(selected.equipped(Slot::Boots), Some(ULLR));
        assert_eq!(Draft::from_json(&selected.to_json(), &r).unwrap(), selected);
    }
    #[test]
    fn safe_gem_links_use_exact_ids_and_unknown_is_reported() {
        let r = PinnedFixture;
        let d = Draft::default().set_skill_group(0, UNEARTH, &r).unwrap();
        assert_eq!(
            d.add_support(0, UNEARTH, &r),
            Err(Error::WrongGemKind(UNEARTH.into()))
        );
        assert_eq!(
            d.set_skill_group(0, MASTERY, &r),
            Err(Error::WrongGemKind(MASTERY.into()))
        );
        assert_eq!(
            d.add_support(0, HEX, &r),
            Err(Error::IncompatibleSupport {
                skill: UNEARTH.into(),
                support: HEX.into()
            })
        );
        let d = d.add_support(0, MASTERY, &r).unwrap();
        assert_eq!(d.replace_support(0, 0, MASTERY, &r).unwrap(), d);
        assert!(matches!(
            d.replace_support(0, 0, HEX, &r),
            Err(Error::IncompatibleSupport { .. })
        ));
        assert_eq!(d.replace_support(0, 4, HEX, &r), Err(Error::BadGroup));
        assert_eq!(d.groups()[0].supports(), &[MASTERY]);

        assert_eq!(
            d.validate(&r).unwrap(),
            [LinkDiagnostic {
                group: 0,
                skill: UNEARTH.into(),
                support: MASTERY.into(),
                compatibility: Compatibility::Unverified
            }]
        );
        assert_eq!(
            d.add_support(0, MASTERY, &r),
            Err(Error::DuplicateSupport(MASTERY.into()))
        );
        let both = d
            .set_skill_group(1, SPIRITS, &r)
            .unwrap()
            .add_support(1, MASTERY, &r)
            .unwrap();
        assert_eq!(both.validate(&r).unwrap().len(), 2);
        assert!(
            both.set_skill_group(0, SPIRITS, &r).unwrap().groups()[0]
                .supports()
                .is_empty()
        );
        assert!(
            both.remove_support(1, MASTERY, &r).unwrap().groups()[1]
                .supports()
                .is_empty()
        );
        assert_eq!(Draft::from_json(&both.to_json(), &r).unwrap(), both);
    }
    #[test]
    fn imported_draft_is_revalidated_and_unsupported_categories_fail_closed() {
        let r = PinnedFixture;
        assert_eq!(GearClass::from_base_category("Mace"), None);
        assert_eq!(GearClass::from_base_category("Wand"), None);
        assert_eq!(
            GearClass::from_base_category("Wands"),
            Some(GearClass::OneHandWeapon)
        );
        assert!(matches!(
            Draft::from_json(&json!({"schema":1,"gear":{"body":WAND},"skills":[]}), &r),
            Err(Error::WrongGearSlot { .. })
        ));
        assert_eq!(
            Draft::from_json(
                &json!({"schema":1,"gear":{"mainHand":BOW,"offHand":FOCUS},"skills":[]}),
                &r
            ),
            Err(Error::TwoHandOffhand)
        );
        assert_eq!(
            Draft::from_json(&json!({"schema":2,"gear":{},"skills":[]}), &r),
            Err(Error::InvalidDocument)
        );
        assert_eq!(
            Draft::from_json(
                &json!({"schema":1,"gear":{},"skills":[{"gem":UNEARTH,"supports":(vec![MASTERY;6])}]}),
                &r
            ),
            Err(Error::TooManySupports)
        );
    }
}
