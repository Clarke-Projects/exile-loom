//! Reviewed PoE2 1.0 mappings from official notes. Deliberately separate from
//! the base data source. Unknown notes/fields do not become catalog changes.
use catalog::candidate::{PatchRow, RuneAvailability};
use patches::{
    Archive, Decision, Note, Review, SourceTopic,
    current::PulledNote,
    hash_hex,
    replay::{self, Batch, Domain, Edit, Key, Point, State},
};
use serde_json::{Value, json};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;
/// Local alias for the owner-selection API: refusals are plain, actionable
/// strings (the module-level `Result` alias stays the boxed-error one).
type ApiResult<T> = std::result::Result<T, String>;

const CHANGES: [(&str, &str, &str); 3] = [
    (
        "Metadata/Items/Currency/ConquerorsReforgeWeaponModTier",
        "Crimson Copper",
        "Sanguar Resin",
    ),
    (
        "Metadata/Items/Currency/ConquerorsReforgeArmourModTier",
        "Crimson Leather",
        "Sanguar Thread",
    ),
    (
        "Metadata/Items/Currency/ConquerorsReforgeJewelleryModTier",
        "Crimson Silver",
        "Sanguar Oil",
    ),
];
const IGNIFERIS: &str = "unique:140";
const PINNED_LINE: &str =
    "Every 4 seconds, Recover 4 Life for every 0.2 Life Recovery per second from Regeneration";
const RUNES: [(&str, &str, RuneAvailability); 5] = [
    (
        "Metadata/Items/SoulCores/RuneAccuracy",
        "Vision Rune",
        RuneAvailability::NoLongerObtainable,
    ),
    (
        "Metadata/Items/SoulCores/RuneAccuracyLesser",
        "Lesser Vision Rune",
        RuneAvailability::NoLongerObtainable,
    ),
    (
        "Metadata/Items/SoulCores/RuneAccuracyGreater",
        "Greater Vision Rune",
        RuneAvailability::NoLongerObtainable,
    ),
    (
        "Metadata/Items/SoulCores/RuneAccuracyPerfect",
        "Perfect Vision Rune",
        RuneAvailability::NoLongerObtainable,
    ),
    (
        "Metadata/Items/SoulCores/RuneOlrothsLegacyKingsguard",
        "Legacy of Kingsguard",
        RuneAvailability::DisabledForNew,
    ),
];
const ATS: &str = "unique:74";
const ATS_BEFORE: &str = "Critical Hits Poison the enemy";
const ATS_AFTER: &str = "Ambushing Hits inflict Poison";
const QUALITY: [(&str, &str, &str, &str, &str); 3] = [
    (
        "Metadata/Items/Gem/SkillGemExplosiveShot",
        "Explosive Shot",
        "ExplosiveShotPlayer",
        "0–30% more Ignite Magnitude",
        "0–20% more Reload Speed",
    ),
    (
        "Metadata/Items/Gems/SkillGemWarmth",
        "Warmth",
        "WarmthPlayer",
        "+0–0.03 Life Regeneration",
        "Aura grants 0–10% increased speed of Recoup Effects",
    ),
    (
        "Metadata/Items/Gems/SkillGemPerfectDraw",
        "Perfect Draw",
        "PerfectDrawPlayer",
        "No quality bonus",
        "0–20% increased Cooldown Recovery Rate",
    ),
];
const CASCADE: [(&str, &str, &str, bool); 3] = [
    (
        "Metadata/Items/Gem/SkillGemLivingBombPlayer",
        "Living Bomb",
        "LivingBombPlayer",
        false,
    ),
    (
        "Metadata/Items/Gem/SkillGemAbyssalLivingBomb",
        "Untether",
        "AbyssalLivingBomb",
        false,
    ),
    (
        "Metadata/Items/Gem/SkillGemAscendancySummonFireDjinn",
        "Ruzhan’s Brand command only",
        "CommandFireDjinnLivingBombPlayer",
        true,
    ),
];
fn skill_extension() -> Vec<(
    String,
    &'static str,
    &'static str,
    Value,
    &'static str,
    &'static str,
)> {
    QUALITY
        .into_iter()
        .map(|(id, name, effect, before, after)| {
            (
                id.to_owned(),
                name,
                effect,
                json!({"quality":{"effect":effect,"before":before,"after":after}}),
                before,
                after,
            )
        })
        .chain(CASCADE.into_iter().map(|(id, name, effect, command)| {
            let detail = if command {
                json!({"spellCascadeCommandEffect":effect})
            } else {
                json!({"spellCascadeEffect":effect})
            };
            (
                id.to_owned(),
                name,
                effect,
                detail,
                "Not present in pinned catalog",
                "Spell Cascade supported",
            )
        }))
        .collect()
}
const PREVIOUS_ROWS: usize = 1 + CHANGES.len() + RUNES.len();
const REVIEWED_ROWS: usize = PREVIOUS_ROWS + 1 + QUALITY.len() + CASCADE.len();
/// Only the historical, independently reviewed recipe uses these steps.
/// A new step must define its metadata, evidence and replay edits in exhaustive
/// matches; an unhandled numeric post ID cannot reach an `unreachable!()`.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum ReviewedStep {
    Launch,
    HotfixFive,
    PatchB,
    PatchC,
}
impl ReviewedStep {
    const fn metadata(self) -> (u64, &'static str, u16, &'static str) {
        match self {
            Self::Launch => (683, "1.0.0", 0, "2026-12-08"),
            Self::HotfixFive => (2941, "1.0.0", 5, "2026-12-12"),
            Self::PatchB => (8442, "1.0.0b", 0, "2026-12-14"),
            Self::PatchC => (12865, "1.0.0c", 0, "2026-12-17"),
        }
    }
}
const REQUIRED: [ReviewedStep; 4] = [
    ReviewedStep::Launch,
    ReviewedStep::HotfixFive,
    ReviewedStep::PatchB,
    ReviewedStep::PatchC,
];
fn version(v: &str, hotfix: u16) -> Point {
    Point {
        version: v.parse().expect("fixed official version"),
        hotfix,
    }
}
fn gain(life: u16, regen_tenths: u16) -> Value {
    json!({"life":life,"regen_per_second_tenths":regen_tenths,"interval_seconds":4})
}
fn exact_claims(note: &Note, step: ReviewedStep) -> bool {
    let text = note.body().to_lowercase();
    let has = |s: &str| text.contains(s);
    match step {
        ReviewedStep::Launch => {
            has("vision runes can no longer be obtained")
                && has("legacy of kingsguard rune has been disabled")
                && has("existing items are unaffected")
        }
        ReviewedStep::HotfixFive => {
            has("igniferis") && has("1 life for every 0.2") && has("4 life every 0.2")
        }
        ReviewedStep::PatchB => has("crimson amulets") && has("forge hammer") && has("atsak"),
        ReviewedStep::PatchC => {
            has("igniferis")
                && has("4 life for every 0.5")
                && has("1 life for every 0.2")
                && has("ambushing hits inflict poison")
                && has("critical hits poison the enemy")
                && has("living bomb, the master's reach untether skill")
                && has("ruzhan's brand command skill can all now be supported by spell cascade")
                && has("0-10% increased speed of recoup effects")
                && has("+0-0.03 life regeneration")
                && has("0-20% more reload speed")
                && has("0-30% more ignite magnitude")
                && has("0-20% increased cooldown recovery rate")
                && has("previously had nothing")
                && CHANGES
                    .iter()
                    .all(|(_, old, new)| has(&old.to_lowercase()) && has(&new.to_lowercase()))
        }
    }
}
fn preview(archive: &Archive) -> Result<(Vec<PatchRow>, Value)> {
    let anchor = version("0.5.5h", 0);
    let mut before = BTreeMap::new();
    let ign = Key(Domain::Items, IGNIFERIS.into());
    let ats = Key(Domain::Items, ATS.into());
    let skill_extension = skill_extension();
    before.insert(ats.clone(), State::Live(json!(ATS_BEFORE)));
    for (id, _, _, _, _, _) in &skill_extension {
        before.insert(Key(Domain::Skills, id.clone()), State::Live(json!({})));
    }
    for (id, _, _) in RUNES {
        before.insert(
            Key(Domain::Runes, id.into()),
            State::Live(json!({"new_acquisition":true})),
        );
    }

    let mut plan = Vec::new();
    let mut batches = Vec::new();
    let mut trace = Vec::new();
    let mut old = anchor;
    for step in REQUIRED {
        let (id, v, h, d) = step.metadata();
        let p = version(v, h);
        let source = SourceTopic::PoE2Community {
            post: id,
            comment: None,
        };
        let (hash, entry) = archive
            .entries()
            .find(|(_, r)| {
                r.note.source() == source
                    && r.review
                        .as_ref()
                        .is_some_and(|r| r.decision == patches::Decision::Accept)
            })
            .ok_or_else(|| format!("Accept the official review for {p} (post {id}) first."))?;
        if entry.note.date().to_string() != d || !exact_claims(&entry.note, step) {
            return Err(format!("Reviewed {p} no longer matches the official evidence used by this recipe. Recheck it before applying.").into());
        }
        let mut edits = Vec::new();
        let coverage = match step {
            ReviewedStep::Launch => {
                for (id, _, _) in RUNES {
                    edits.push(Edit::Remove {
                        key: Key(Domain::Runes, id.into()),
                        before: json!({"new_acquisition":true}),
                    });
                }
                // Launch state comes from the immutable seed and the follow-up
                // hotfix's correction of the actually deployed Igniferis value.
                edits.push(Edit::Add {
                    key: ign.clone(),
                    value: gain(4, 2),
                });
                for (id, name, _) in CHANGES {
                    edits.push(Edit::Add {
                        key: Key(Domain::Currency, id.into()),
                        value: json!(name),
                    });
                }
                "Tombstoned acquisition for the four Vision Rune IDs and disabled Legacy of Kingsguard for new use; existing item records are preserved."
            }
            ReviewedStep::HotfixFive => {
                edits.push(Edit::Replace {
                    key: ign.clone(),
                    before: gain(4, 2),
                    after: gain(1, 2),
                });
                "Applied temporary Igniferis recovery: 1 per 0.2; interval 4 seconds."
            }
            ReviewedStep::PatchB => {
                "Order checkpoint only. Its skill, item and gameplay fixes are not mapped by this recipe."
            }
            ReviewedStep::PatchC => {
                edits.push(Edit::Replace {
                    key: ign.clone(),
                    before: gain(1, 2),
                    after: gain(4, 5),
                });
                for (id, old, new) in CHANGES {
                    edits.push(Edit::Replace {
                        key: Key(Domain::Currency, id.into()),
                        before: json!(old),
                        after: json!(new),
                    });
                }
                edits.push(Edit::Replace {
                    key: ats.clone(),
                    before: json!(ATS_BEFORE),
                    after: json!(ATS_AFTER),
                });
                for (id, _, _, evidence, _, _) in &skill_extension {
                    edits.push(Edit::Replace {
                        key: Key(Domain::Skills, id.clone()),
                        before: json!({}),
                        after: evidence.clone(),
                    });
                }
                "Applied final Igniferis recovery, the current Atsak’s Sight modifier, three currency renames and six exact skill effect records. Artwork is verified separately."
            }
        };
        plan.push((p, source));
        batches.push(Batch {
            previous: old,
            point: p,
            source,
            note: *hash,
            edits,
        });
        trace.push(json!({"point":p.to_string(),"published_date_utc":d,"source":source.to_string(),"note_sha256":hash_hex(hash),"coverage":coverage}));
        old = p;
    }
    let out = replay::run(archive, anchor, &before, &plan, &batches)?;
    let mut rows = Vec::new();
    let Some(State::Live(igniferis)) = out.snapshot.get(&ign) else {
        return Err("Igniferis missing after replay.".into());
    };
    let get = |key: &str| {
        igniferis[key]
            .as_u64()
            .ok_or("Malformed reviewed Igniferis field.")
    };
    let regen = get("regen_per_second_tenths")?;
    let after = format!(
        "Every {} seconds, Recover {} Life for every {}.{} Life Recovery per second from Regeneration",
        get("interval_seconds")?,
        get("life")?,
        regen / 10,
        regen % 10
    );
    rows.push(PatchRow::UniqueTemplateLine {
        id: IGNIFERIS.into(),
        before: PINNED_LINE.into(),
        after,
    });
    let Some(State::Live(ats_after)) = out.snapshot.get(&ats) else {
        return Err("Reviewed unique modifier missing.".into());
    };
    rows.push(PatchRow::CurrentUniqueTemplateLine {
        id: ATS.into(),
        before: ATS_BEFORE.into(),
        after: ats_after
            .as_str()
            .ok_or("Malformed reviewed modifier.")?
            .into(),
    });
    for (id, _, effect, _, _, _) in skill_extension {
        let Some(State::Live(value)) = out.snapshot.get(&Key(Domain::Skills, id.clone())) else {
            return Err("Reviewed skill effect missing.".into());
        };
        rows.push(PatchRow::SkillEvidence {
            id,
            effect: effect.into(),
            evidence: value.clone(),
        });
    }
    for (id, old, _) in CHANGES {
        let key = Key(Domain::Currency, id.into());
        let Some(State::Live(value)) = out.snapshot.get(&key) else {
            return Err("Reviewed currency missing.".into());
        };
        rows.push(PatchRow::BaseName {
            id: id.into(),
            before: old.into(),
            after: value.as_str().ok_or("Currency name missing.")?.into(),
        });
    }
    for (id, name, effect) in RUNES {
        let key = Key(Domain::Runes, id.into());
        if !matches!(out.snapshot.get(&key), Some(State::Removed{at,..}) if *at==version("1.0.0",0))
        {
            return Err("A reviewed launch removal did not survive replay.".into());
        }
        rows.push(PatchRow::RuneAvailability {
            id: id.into(),
            name: name.into(),
            effect,
        });
    }
    Ok((
        rows,
        json!({
            "replay_sha256":out.manifest_sha256,"scope":"reviewed records only; not a full game patch or an activation",
            "target":out.point.to_string(),"baseline_anchor":"Reviewed pre-launch rune availability plus observed launch records from the pinned seed; not a complete historical snapshot",
            "ordered_patches":trace,"remaining":["Artwork verified separately","Ambiguous alternate quest currency IDs","Unmapped notes, passives, skills, affixes and other mechanics","All hotfixes after 1.0.0c"],
        }),
    ))
}
#[cfg(test)]
fn create_candidate(archive: &Archive, baseline: &Path, parent: &Path) -> Result<PathBuf> {
    let (rows, provenance) = preview(archive)?;
    catalog::candidate::stage_patch_rows(baseline, parent, &provenance, &rows)
}

pub const ACTIVE_LABEL: &str = "1.0.0c · 16 supported catalog changes";
pub fn current_snapshot(path: &Path) -> bool {
    path.file_name().and_then(|p| p.to_str()) == Some(catalog::PATCH_100C_V3_SNAPSHOT)
}
pub fn active_label(path: &Path) -> String {
    if let Some(SelectionTarget::Versioned(id)) = path
        .file_name()
        .and_then(|p| p.to_str())
        .and_then(SelectionTarget::parse_id)
    {
        let version = id
            .strip_prefix("poe2-")
            .and_then(|s| s.split_once("-native-source-"))
            .map_or(id.as_str(), |(v, _)| v);
        format!("{version} · independently verified current source catalog")
    } else if current_snapshot(path) {
        ACTIVE_LABEL.into()
    } else {
        "1.0.0c · 9 supported catalog changes".into()
    }
}
pub struct PreparedPatch {
    rows: Vec<PatchRow>,
    provenance: Value,
}
pub struct InstallResult {
    pub path: PathBuf,
    pub changed: bool,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ChangeReceipt {
    pub name: String,
    pub before: String,
    pub after: String,
}
#[derive(Default, Debug, Eq, PartialEq)]
pub struct Receipt {
    pub runes: Vec<ChangeReceipt>,
    pub items: Vec<ChangeReceipt>,
    pub currency: Vec<ChangeReceipt>,
    pub skills: Vec<ChangeReceipt>,
}
fn change(
    name: impl Into<String>,
    before: impl Into<String>,
    after: impl Into<String>,
) -> ChangeReceipt {
    ChangeReceipt {
        name: name.into(),
        before: before.into(),
        after: after.into(),
    }
}
fn rune_status(db_value: &str) -> Result<&'static str> {
    match db_value {
        "released" => Ok("Available for new use"),
        "no_longer_obtainable" => Ok("No longer obtainable"),
        "disabled_for_new" => Ok("Disabled for new use"),
        _ => Err("Unrecognized catalog availability.".into()),
    }
}

impl PreparedPatch {
    pub fn receipt(&self) -> Receipt {
        let mut receipt = Receipt::default();
        for row in &self.rows {
            match row {
                PatchRow::RuneAvailability { name, effect, .. } => receipt.runes.push(change(
                    name,
                    "Available for new use",
                    match effect {
                        RuneAvailability::NoLongerObtainable => "No longer obtainable",
                        RuneAvailability::DisabledForNew => "Disabled for new use",
                    },
                )),
                PatchRow::UniqueTemplateLine { before, after, .. } => {
                    receipt.items.push(change("Igniferis", before, after));
                }
                PatchRow::CurrentUniqueTemplateLine { before, after, .. } => {
                    receipt.items.push(change("Atsak's Sight", before, after));
                }
                PatchRow::SkillResources { id, edits, .. } => {
                    for edit in edits {
                        let (name, before, after) = edit.receipt();
                        receipt
                            .skills
                            .push(change(format!("{id} · {name}"), before, after));
                    }
                }
                PatchRow::SkillEvidence { id, .. } => {
                    if let Some((_, name, _, _, before, after)) =
                        skill_extension().into_iter().find(|row| row.0 == *id)
                    {
                        receipt.skills.push(change(name, before, after));
                    }
                }
                PatchRow::BaseName { before, after, .. } => {
                    receipt.currency.push(change("Name", before, after));
                }
            }
        }
        receipt
    }
}

/// Read the actual paired fields from the two validated snapshots. The
/// receipt is not a second ledger, so it also works for pre-receipt installs
/// and never reports merely pulled notes as applied.
pub fn applied_receipt(baseline: &Path, active: &Path) -> Result<Receipt> {
    use catalog::Module;
    if baseline == active {
        return Err("No patch snapshot is active.".into());
    }
    let entries = |module, id: &str| -> Result<(catalog::Entry, catalog::Entry)> {
        let get = |path| -> Result<catalog::Entry> {
            catalog::exact(path, module, id)?
                .ok_or_else(|| format!("Catalog record {id} is missing.").into())
        };
        Ok((get(baseline)?, get(active)?))
    };
    let detail = |row: &catalog::Entry| -> Result<Value> { Ok(serde_json::from_str(&row.detail)?) };
    let mut receipt = Receipt::default();
    for (id, name, _) in RUNES {
        let (old, new) = entries(Module::Augments, id)?;
        let (o, n) = (detail(&old)?, detail(&new)?);
        if old.name != name
            || new.name != name
            || o["state"] == n["state"]
            || n["patchAvailability"]["existingItemRecordPreserved"] != true
        {
            return Err("An installed rune change could not be verified.".into());
        }
        receipt.runes.push(change(
            new.name,
            rune_status(o["state"].as_str().unwrap_or_default())?,
            rune_status(n["state"].as_str().unwrap_or_default())?,
        ));
    }
    let (old, new) = entries(Module::Uniques, IGNIFERIS)?;
    let (o, n) = (detail(&old)?, detail(&new)?);
    let at = o["templates"][0]["lines"]
        .as_array()
        .and_then(|lines| lines.iter().position(|v| v.as_str() == Some(PINNED_LINE)))
        .ok_or("The original Igniferis modifier is missing.")?;
    let after = n["templates"][0]["lines"][at]
        .as_str()
        .filter(|v| *v != PINNED_LINE)
        .ok_or("The installed Igniferis modifier is missing.")?;
    receipt.items.push(change(new.name, PINNED_LINE, after));
    for (id, _, _) in CHANGES {
        let (old, new) = entries(Module::Bases, id)?;
        if old.name == new.name {
            return Err("An installed currency rename could not be verified.".into());
        }
        receipt.currency.push(change("Name", old.name, new.name));
    }
    if current_snapshot(active) {
        let (old, new) = entries(Module::Uniques, ATS)?;
        let (o, n) = (detail(&old)?, detail(&new)?);
        let contains = |v: &Value, exact: &str| {
            v["currentTemplate"]["explicit"]
                .as_array()
                .into_iter()
                .flatten()
                .filter(|line| *line == exact)
                .count()
                == 1
        };
        if !contains(&o, ATS_BEFORE)
            || !contains(&n, ATS_AFTER)
            || contains(&n, ATS_BEFORE)
            || o["templates"] != n["templates"]
        {
            return Err("The installed Atsak’s Sight change could not be verified.".into());
        }
        receipt.items.push(change(new.name, ATS_BEFORE, ATS_AFTER));
        for (id, name, _, evidence, before, after) in skill_extension() {
            let (old, new) = entries(Module::Skills, &id)?;
            if old.name != new.name
                || detail(&old)?.get("patchSkill").is_some()
                || detail(&new)?["patchSkill"] != evidence
            {
                return Err("The installed skill evidence could not be verified.".into());
            }
            receipt.skills.push(change(name, before, after));
        }
    }
    Ok(receipt)
}

/// Only consume notes produced by the official pull. Archive imports and
/// manually approved transcripts remain useful for audit, not installation.
pub fn prepare_official(notes: &[PulledNote]) -> Result<PreparedPatch> {
    let mut verified = Archive::default();
    let mut last_time = None;
    for step in REQUIRED {
        let (post, version, hotfix, date) = step.metadata();
        let source = SourceTopic::PoE2Community {
            post,
            comment: None,
        };
        let mut matches = notes.iter().filter(|n| n.note.source() == source);
        let entry = matches
            .next()
            .ok_or_else(|| format!("Official {version} evidence (post {post}) is missing."))?;
        if matches.next().is_some()
            || entry.note.version().to_string() != version
            || entry.note.date().to_string() != date
            || entry.hotfix_number != (hotfix != 0).then_some(hotfix)
            || last_time.is_some_and(|t: &str| t >= entry.published_at.as_str())
            || !exact_claims(&entry.note, step)
        {
            return Err(format!("Official {version} evidence (post {post}) conflicts with the supported update. Game data was not changed.").into());
        }
        last_time = Some(&entry.published_at);
        verified.stage(entry.note.clone())?;
        verified.review(&entry.note.canonical_hash(), Review {
            decision: Decision::Accept,
            reviewer: "Exile Loom's built-in source validation".into(),
            rationale: "Official source, version, hotfix, publication order and supported patch claims matched.".into(),
            reviewed_on: entry.note.date(),
        })?;
    }
    let endpoint = last_time.ok_or("The reviewed patch recipe is empty.")?;
    for newer in notes.iter().filter(|n| n.published_at.as_str() > endpoint) {
        let SourceTopic::PoE2Community { post, .. } = newer.note.source() else {
            continue;
        };
        let text = newer.note.body().to_lowercase();
        if [
            "igniferis",
            "vision rune",
            "legacy of kingsguard",
            "atsak",
            "untether",
            "living bomb",
            "perfect draw",
            "warmth skill",
            "explosive shot",
            "spell cascade",
            "ruzhan",
        ]
        .iter()
        .any(|key| text.contains(key))
            || CHANGES.iter().any(|(_, old, new)| {
                text.contains(&old.to_lowercase()) || text.contains(&new.to_lowercase())
            })
        {
            return Err(format!("Newer official post {post} mentions a record in this update. Exile Loom cannot safely apply the older value.").into());
        }
    }
    let (rows, mut provenance) = preview(&verified)?;
    provenance["scope"] = json!("Supported 1.0 changes; not a full game patch");
    if rows.len() != REVIEWED_ROWS {
        return Err("Not all supported catalog changes were verified.".into());
    }
    Ok(PreparedPatch { rows, provenance })
}
fn install_parent() -> Result<PathBuf> {
    patches::store::path()
        .and_then(|p| {
            p.parent()
                .map(|directory| directory.join("active-game-data"))
        })
        .ok_or_else(|| "No local game-data directory available.".into())
}
const FINAL_IGNIFERIS: &str =
    "Every 4 seconds, Recover 4 Life for every 0.5 Life Recovery per second from Regeneration";

fn carried_patch(legacy: &Path) -> Result<PreparedPatch> {
    use catalog::Module;
    if !std::fs::symlink_metadata(legacy)?.is_dir() {
        return Err("The previous installed snapshot is not a regular directory.".into());
    }
    catalog::verify_legacy_supported_100c(legacy)?;
    let entry = |module, id| -> Result<catalog::Entry> {
        catalog::exact(legacy, module, id)?
            .ok_or_else(|| format!("Previously applied catalog row {id} is missing.").into())
    };
    let mut rows = Vec::with_capacity(REVIEWED_ROWS);
    let item = entry(Module::Uniques, IGNIFERIS)?;
    let detail: Value = serde_json::from_str(&item.detail)?;
    let templates = detail["templates"]
        .as_array()
        .ok_or("Missing prior installed Igniferis templates.")?;
    if item.name != "Igniferis" || templates.len() != 1 {
        return Err("Unexpected previously installed Igniferis identity.".into());
    }
    let one_exact_line = |lines: &Value| -> Result<String> {
        let lines = lines
            .as_array()
            .ok_or("Missing prior installed modifier lines.")?;
        let mut found = lines
            .iter()
            .filter_map(Value::as_str)
            .filter(|line| *line == FINAL_IGNIFERIS);
        let line = found
            .next()
            .ok_or("Previously installed Igniferis roll is missing.")?;
        if found.next().is_some() {
            return Err("Ambiguous previously installed Igniferis roll.".into());
        }
        Ok(line.to_owned())
    };
    let after = one_exact_line(&templates[0]["lines"])?;
    if !detail["currentTemplate"].is_null()
        && one_exact_line(&detail["currentTemplate"]["explicit"])? != after
    {
        return Err("Previously installed Igniferis template variants disagree.".into());
    }
    rows.push(PatchRow::UniqueTemplateLine {
        id: IGNIFERIS.into(),
        before: PINNED_LINE.into(),
        after,
    });
    for (id, before, expected) in CHANGES {
        let row = entry(Module::Bases, id)?;
        if row.name != expected || row.category != "Stackable Currency" {
            return Err(format!(
                "Unexpected previously installed currency name or category for {id}."
            )
            .into());
        }
        rows.push(PatchRow::BaseName {
            id: id.into(),
            before: before.into(),
            after: row.name,
        });
    }
    for (id, name, expected) in RUNES {
        let row = entry(Module::Augments, id)?;
        let d: Value = serde_json::from_str(&row.detail)?;
        let effect = match d["state"].as_str() {
            Some("no_longer_obtainable") => RuneAvailability::NoLongerObtainable,
            Some("disabled_for_new") => RuneAvailability::DisabledForNew,
            _ => {
                return Err(format!(
                    "Unrecognized previously installed rune availability for {id}."
                )
                .into());
            }
        };
        if row.name != name
            || effect != expected
            || d["patchAvailability"]["newAcquisition"] != false
            || d["patchAvailability"]["existingItemRecordPreserved"] != true
        {
            return Err(format!("Unexpected previously installed rune change for {id}.").into());
        }
        rows.push(PatchRow::RuneAvailability {
            id: id.into(),
            name: row.name,
            effect,
        });
    }
    let proven = REQUIRED
        .iter()
        .map(|step| {
            let (post, v, h, date) = step.metadata();
            let point = version(v, h);
            let source = SourceTopic::PoE2Community {
                post,
                comment: None,
            };
            json!({"point":point.to_string(),"published_date_utc":date,"source":source.to_string()})
        })
        .collect::<Vec<_>>();
    // Ignore PATCH-PROVENANCE.json from the old directory: it was not itself
    // part of the old row anchors. We carry verified outcomes, not claims about
    // which local archive evidence originally produced them.
    let provenance = json!({
        "kind":"verified installed catalog migration; no patch notes were pulled or reapplied",
        "verified_legacy_migration_sha256":catalog::legacy_supported_100c_anchor(),
        "previous_snapshot":catalog::LEGACY_PATCH_100C_SNAPSHOT,"new_snapshot":catalog::PATCH_100C_SNAPSHOT,
        "new_packaged_seed_sha256":catalog::CATALOG_SHA,"target":"1.0.0c",
        "scope":"carried nine supported changes only; not a full game patch",
        "recipe_sources":proven
    });
    Ok(PreparedPatch { rows, provenance })
}
fn active_at(baseline: &Path, parent: &Path) -> Result<Option<PathBuf>> {
    let extended = parent.join(catalog::PATCH_100C_V3_SNAPSHOT);
    if extended.try_exists()? {
        catalog::verify_base(baseline)?;
        match catalog::verify_supported_100c_v3(&extended) {
            Ok(()) => return Ok(Some(extended)),
            Err(e) => {
                eprintln!("Extended patch data not loaded; checking the previous snapshot: {e}")
            }
        }
    }
    let current = parent.join(catalog::PATCH_100C_SNAPSHOT);
    let legacy = parent.join(catalog::LEGACY_PATCH_100C_SNAPSHOT);
    if current.try_exists()? {
        catalog::verify_base(baseline)?;
        catalog::verify_supported_100c(&current)?;
        Ok(Some(current))
    } else if legacy.try_exists()? {
        catalog::verify_base(baseline)?;
        let patch = carried_patch(&legacy)?;
        Ok(Some(install_at(patch, baseline, parent)?.path))
    } else {
        Ok(None)
    }
}
pub fn active_for(baseline: &Path) -> ApiResult<PathBuf> {
    let parent = install_parent().map_err(|e| e.to_string())?;
    resolve_active(baseline, &parent)
}
pub fn install(prepared: PreparedPatch, baseline: &Path) -> Result<InstallResult> {
    let parent = install_parent()?;
    install_and_select(prepared, baseline, &parent)
}
pub fn install_source(
    prepared: catalog::source_activation::PreparedSource,
    baseline: &Path,
) -> Result<InstallResult> {
    let parent = install_parent()?;
    if patches::client_source::official_version()? != prepared.version() {
        return Err("GGG client version changed since Pull. Pull the current source again.".into());
    }
    let old = resolve_active(baseline, &parent)?;
    let previous = if old == baseline {
        SelectionTarget::Baseline
    } else {
        old.file_name()
            .and_then(|n| n.to_str())
            .and_then(SelectionTarget::parse_id)
            .ok_or("Current snapshot is not an exact selectable version.")?
    };
    if read_pointer(&parent)? != Some(previous.clone()) {
        select_snapshot(baseline, &parent, previous.clone())?;
    }
    let path = catalog::source_activation::install(&prepared, &parent)?;
    let chosen = SelectionTarget::parse_id(prepared.id())
        .ok_or("Prepared source is not an exact selectable version.")?;
    if chosen != previous {
        select_snapshot(baseline, &parent, chosen.clone())?;
    }
    Ok(InstallResult {
        path,
        changed: chosen != previous,
    })
}

fn install_and_select(
    prepared: PreparedPatch,
    baseline: &Path,
    parent: &Path,
) -> Result<InstallResult> {
    // Pin the currently verified version before staging. Even a failed or
    // interrupted installation cannot activate a newer directory implicitly.
    let old = resolve_active(baseline, parent)?;
    let previous = if old == baseline {
        SelectionTarget::Baseline
    } else {
        old.file_name()
            .and_then(|n| n.to_str())
            .and_then(SelectionTarget::parse_id)
            .ok_or("Current snapshot is not an exact selectable version.")?
    };
    if read_pointer(parent)? != Some(previous.clone()) {
        select_snapshot(baseline, parent, previous.clone())?;
    }
    let mut result = install_at(prepared, baseline, parent)?;
    let chosen = result
        .path
        .file_name()
        .and_then(|n| n.to_str())
        .and_then(SelectionTarget::parse_id)
        .ok_or("Installed snapshot is not an exact selectable version.")?;
    if chosen != previous {
        select_snapshot(baseline, parent, chosen)?;
        result.changed = true;
    }
    Ok(result)
}
fn install_at(prepared: PreparedPatch, baseline: &Path, parent: &Path) -> Result<InstallResult> {
    let install = match prepared.rows.len() {
        PREVIOUS_ROWS => catalog::candidate::install_supported_100c,
        REVIEWED_ROWS => catalog::candidate::install_supported_100c_v3,
        _ => return Err("Unknown supported catalog transition.".into()),
    };
    let (path, changed) = install(baseline, parent, &prepared.provenance, &prepared.rows)?;
    Ok(InstallResult { path, changed })
}

// ---- Owner snapshot selection (1.0.1 patch lane; HAL's rollback API) ----
//
// The owner explicitly chooses which verified dataset is active. The choice
// is a single atomic pointer file inside the install parent — the only
// persisted state, so resolution is identical after a restart. Selecting,
// resolving or clearing never deletes or modifies a snapshot directory; the
// old test-side "rollback" that removed a snapshot is exactly the gap this
// replaces. Verification rules match the implicit preference resolution.

/// The owner's explicit choice of active dataset. Snapshot variants map
/// 1:1 onto the immutable snapshot directory names.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SelectionTarget {
    /// The packaged, pinned 1.0.0.4 release.
    Baseline,
    Supported100cV3,
    Supported100cV2,
    Legacy100cV1,
    /// Content-identified current source snapshot, regardless of patch number.
    Versioned(String),
}

impl SelectionTarget {
    pub const ALL: [Self; 4] = [
        Self::Baseline,
        Self::Supported100cV3,
        Self::Supported100cV2,
        Self::Legacy100cV1,
    ];
    /// Human label for controls and receipts.
    #[allow(dead_code)] // owner-rollback API; HAL's native controls consume it (board claim 18:58 CET)
    pub fn label(&self) -> &str {
        match self {
            Self::Baseline => "Packaged 1.0.0.4 baseline",
            Self::Supported100cV3 => "1.0.0c · 16 supported catalog changes",
            Self::Supported100cV2 => "1.0.0c · 9 supported catalog changes",
            Self::Legacy100cV1 => "Legacy 1.0.0c snapshot (v1)",
            Self::Versioned(id) => id.as_str(),
        }
    }
    /// Stable pointer id: "baseline" or the immutable snapshot directory name.
    pub fn id(&self) -> &str {
        match self {
            Self::Baseline => "baseline",
            Self::Supported100cV3 => catalog::PATCH_100C_V3_SNAPSHOT,
            Self::Supported100cV2 => catalog::PATCH_100C_SNAPSHOT,
            Self::Legacy100cV1 => catalog::LEGACY_PATCH_100C_SNAPSHOT,
            Self::Versioned(id) => id.as_str(),
        }
    }
    fn parse_id(id: &str) -> Option<Self> {
        if let Some(t) = Self::ALL.into_iter().find(|t| t.id() == id) {
            return Some(t);
        }
        let (version, hash) = id.strip_prefix("poe2-")?.split_once("-native-source-")?;
        let parts = version.split('.').collect::<Vec<_>>();
        if version.len() > 40
            || !(4..=5).contains(&parts.len())
            || parts
                .iter()
                .any(|p| p.is_empty() || !p.bytes().all(|b| b.is_ascii_digit()))
            || hash.len() != 64
            || !hash
                .bytes()
                .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
        {
            return None;
        }
        Some(Self::Versioned(id.into()))
    }
}

/// Pointer file name inside the install parent directory.
pub const SELECTION_FILE: &str = "active-selection.json";

/// What a selection changed and verified.
#[derive(Debug, Clone, PartialEq, Eq)]
#[allow(dead_code)] // owner-rollback API; HAL's native controls consume it (board claim 18:58 CET)
pub struct SelectionReceipt {
    /// The pointer's previous target (None = implicit preference).
    pub previous: Option<SelectionTarget>,
    pub selected: SelectionTarget,
    /// Human verification note for the selected target.
    pub verified: String,
    /// Exact verified path to use for all catalog readers.
    pub path: PathBuf,
}

/// Honest UI state: what the pointer holds, what resolution actually
/// returns, and why an explicit selection was refused.
#[derive(Debug, Clone, PartialEq, Eq)]
#[allow(dead_code)] // owner-rollback API; HAL's native controls consume it (board claim 18:58 CET)
pub struct SelectionStatus {
    pub explicit: Option<SelectionTarget>,
    pub refused: Option<String>,
    pub active: Option<PathBuf>,
    pub explicit_active: bool,
}

fn require_dir(path: &Path, target: &SelectionTarget) -> ApiResult<()> {
    if std::fs::symlink_metadata(path).is_ok_and(|m| m.is_dir()) {
        Ok(())
    } else {
        Err(format!(
            "Snapshot {} does not exist as a real directory in the install parent.",
            target.id()
        ))
    }
}

/// Verify a target right now, with the same rules as implicit resolution.
/// Pure verification: never installs, migrates, or modifies anything.
fn verify_target(baseline: &Path, parent: &Path, target: &SelectionTarget) -> ApiResult<PathBuf> {
    catalog::verify_base(baseline)
        .map_err(|e| format!("Packaged baseline verification failed: {e}"))?;
    let path = match target {
        SelectionTarget::Baseline => return Ok(baseline.to_path_buf()),
        SelectionTarget::Supported100cV3 => {
            let p = parent.join(catalog::PATCH_100C_V3_SNAPSHOT);
            require_dir(&p, target)?;
            catalog::verify_supported_100c_v3(&p).map_err(|e| {
                format!(
                    "Snapshot {} is not a verified 1.0.0c-v3 catalog: {e}",
                    target.id()
                )
            })?;
            p
        }
        SelectionTarget::Supported100cV2 => {
            let p = parent.join(catalog::PATCH_100C_SNAPSHOT);
            require_dir(&p, target)?;
            catalog::verify_supported_100c(&p).map_err(|e| {
                format!(
                    "Snapshot {} is not a verified 1.0.0c-v2 catalog: {e}",
                    target.id()
                )
            })?;
            p
        }
        SelectionTarget::Legacy100cV1 => {
            return Err("Legacy v1 is a migration source, not a compatible active catalog. Select a verified current snapshot instead.".into());
        }
        SelectionTarget::Versioned(id) => {
            if SelectionTarget::parse_id(id).as_ref() != Some(target) {
                return Err("Invalid versioned snapshot identity.".into());
            }
            let p = parent.join(id);
            require_dir(&p, target)?;
            // A legal directory name does not authorize activation. Require
            // the catalog verifier's independently established exact identity.
            let proof = catalog::verify_rule_catalog(&p).map_err(|e| {
                format!("Current source snapshot is not verified for activation: {e}")
            })?;
            if proof.snapshot() != id {
                return Err("Verified snapshot identity differs from requested version.".into());
            }
            p
        }
    };
    Ok(path)
}

const POINTER_KIND: &str = "exile-loom-active-selection/1";
const POINTER_LIMIT: u64 = 512;

fn read_pointer(parent: &Path) -> ApiResult<Option<SelectionTarget>> {
    use std::io::Read;
    let path = parent.join(SELECTION_FILE);
    let meta = match std::fs::symlink_metadata(&path) {
        Ok(meta) => meta,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(e) => return Err(format!("Cannot inspect {SELECTION_FILE}: {e}")),
    };
    if !meta.file_type().is_file() || meta.len() > POINTER_LIMIT {
        return Err(format!("{SELECTION_FILE} is not a bounded regular file."));
    }
    let mut bytes = Vec::new();
    std::fs::File::open(&path)
        .map_err(|e| e.to_string())?
        .take(POINTER_LIMIT + 1)
        .read_to_end(&mut bytes)
        .map_err(|e| e.to_string())?;
    if bytes.len() as u64 > POINTER_LIMIT {
        return Err(format!("{SELECTION_FILE} is too large."));
    }
    let value: Value =
        serde_json::from_slice(&bytes).map_err(|e| format!("{SELECTION_FILE} is corrupt: {e}"))?;
    if value["kind"] != POINTER_KIND || value.as_object().is_none_or(|o| o.len() != 2) {
        return Err(format!("{SELECTION_FILE} has an unsupported schema."));
    }
    let id = value["target"]
        .as_str()
        .ok_or_else(|| format!("{SELECTION_FILE} names no target."))?;
    SelectionTarget::parse_id(id)
        .map(Some)
        .ok_or_else(|| format!("{SELECTION_FILE} names an unknown target {id:?}."))
}

fn write_pointer(parent: &Path, target: &SelectionTarget) -> ApiResult<()> {
    use std::{
        io::Write,
        os::unix::fs::OpenOptionsExt,
        sync::atomic::{AtomicU64, Ordering},
    };
    static NEXT: AtomicU64 = AtomicU64::new(0);
    std::fs::create_dir_all(parent)
        .map_err(|e| format!("Cannot create game-data directory: {e}"))?;
    if !std::fs::symlink_metadata(parent)
        .map_err(|e| e.to_string())?
        .is_dir()
    {
        return Err("Game-data directory must be a real directory.".into());
    }
    let body = serde_json::to_vec_pretty(&json!({"kind": POINTER_KIND, "target": target.id()}))
        .map_err(|e| format!("Cannot serialize the selection: {e}"))?;
    let tmp = parent.join(format!(
        ".{SELECTION_FILE}.tmp.{}.{}",
        std::process::id(),
        NEXT.fetch_add(1, Ordering::Relaxed)
    ));
    let mut file = std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(0o600)
        .open(&tmp)
        .map_err(|e| format!("Cannot create the selection: {e}"))?;
    let result = (|| -> std::io::Result<()> {
        file.write_all(&body)?;
        file.sync_all()?;
        drop(file);
        // Replacing a symlink at this exact pointer path unlinks only the
        // directory entry, never opens or changes its target.
        std::fs::rename(&tmp, parent.join(SELECTION_FILE))?;
        std::fs::File::open(parent)?.sync_all()?;
        Ok(())
    })();
    if let Err(e) = result {
        let _ = std::fs::remove_file(&tmp);
        return Err(format!("Cannot finalize the selection: {e}"));
    }
    Ok(())
}

/// Persist the owner's explicit selection. The target is verified first; a
/// missing or corrupt target is refused with a reason and nothing is
/// written. Snapshot directories are never deleted or modified.
#[allow(dead_code)] // owner-rollback API; HAL's native controls consume it (board claim 18:58 CET)
pub fn select_snapshot(
    baseline: &Path,
    parent: &Path,
    target: SelectionTarget,
) -> ApiResult<SelectionReceipt> {
    // An explicit choice can replace an invalid pointer, but only after its
    // requested target passes full verification. Never follow the old file.
    let previous = read_pointer(parent).ok().flatten();
    let path = verify_target(baseline, parent, &target)?;
    let receipt = SelectionReceipt {
        previous,
        selected: target.clone(),
        verified: format!("{} verified at {}", target.label(), path.display()),
        path,
    };
    write_pointer(parent, &target)?;
    Ok(receipt)
}

/// Remove the pointer file only (snapshots untouched). Idempotent; a
/// corrupt pointer is still clearable.
#[allow(dead_code)] // owner-rollback API; HAL's native controls consume it (board claim 18:58 CET)
pub fn clear_selection(parent: &Path) -> ApiResult<Option<SelectionTarget>> {
    let previous = read_pointer(parent).ok().flatten();
    let path = parent.join(SELECTION_FILE);
    if path.is_file() {
        std::fs::remove_file(&path).map_err(|e| format!("Cannot remove {SELECTION_FILE}: {e}"))?;
    }
    Ok(previous)
}

/// Resolve the active dataset. An explicit stale or corrupt choice is
/// refused; callers must show recovery controls instead of loading another
/// version without the owner's action.
pub fn resolve_active(baseline: &Path, parent: &Path) -> ApiResult<PathBuf> {
    if let Some(target) = read_pointer(parent)? {
        return verify_target(baseline, parent, &target);
    }
    catalog::verify_base(baseline)
        .map_err(|e| format!("Packaged baseline verification failed: {e}"))?;
    Ok(active_at(baseline, parent)
        .map_err(|e| format!("Installed patch data could not be resolved: {e}"))?
        .unwrap_or_else(|| baseline.to_path_buf()))
}

/// Honest status for controls: pointer content, refusal reason, and what
/// resolution actually returns (degrading to the packaged baseline).
#[allow(dead_code)] // owner-rollback API; HAL's native controls consume it (board claim 18:58 CET)
pub fn selection_status(baseline: &Path, parent: &Path) -> SelectionStatus {
    let explicit = read_pointer(parent).ok().flatten();
    let mut refused = None;
    let active = match resolve_active(baseline, parent) {
        Ok(path) => Some(path),
        Err(e) => {
            refused = Some(e);
            None
        }
    };
    let explicit_active = explicit.is_some() && refused.is_none();
    SelectionStatus {
        explicit,
        refused,
        active,
        explicit_active,
    }
}

/// Convenience for native controls: select within the app's own install
/// parent. Returns the receipt or a refusal reason.
#[allow(dead_code)] // owner-rollback API; HAL's native controls consume it (board claim 18:58 CET)
pub fn select_active_snapshot(
    baseline: &Path,
    target: SelectionTarget,
) -> ApiResult<SelectionReceipt> {
    let parent = install_parent().map_err(|e| e.to_string())?;
    select_snapshot(baseline, &parent, target)
}

pub fn available_active_targets(baseline: &Path) -> Vec<(SelectionTarget, ApiResult<()>)> {
    let parent = install_parent().map_err(|e| e.to_string());
    let mut targets = SelectionTarget::ALL.to_vec();
    if let Ok(parent) = &parent
        && let Ok(entries) = std::fs::read_dir(parent)
    {
        let mut dynamic = entries
            .filter_map(|entry| entry.ok())
            .filter(|entry| entry.file_type().is_ok_and(|t| t.is_dir()))
            .filter_map(|entry| SelectionTarget::parse_id(entry.file_name().to_str()?))
            .filter(|t| matches!(t, SelectionTarget::Versioned(_)))
            .collect::<Vec<_>>();
        dynamic.sort_by(|a, b| a.id().cmp(b.id()));
        targets.extend(dynamic);
    }
    targets
        .into_iter()
        .map(|target| {
            let verified = parent
                .as_ref()
                .map_err(Clone::clone)
                .and_then(|parent| verify_target(baseline, parent, &target).map(|_| ()));
            (target, verified)
        })
        .collect()
}

pub fn active_selection_status(baseline: &Path) -> SelectionStatus {
    let Ok(parent) = install_parent() else {
        return SelectionStatus {
            explicit: None,
            refused: Some("No local game-data directory available.".into()),
            active: None,
            explicit_active: false,
        };
    };
    selection_status(baseline, &parent)
}

#[cfg(test)]
pub(crate) mod tests {
    #[test]
    fn versioned_selection_requires_canonical_content_id_and_independent_verification() {
        let id = format!("poe2-1.0.1.1-native-source-{}", "a".repeat(64));
        let target = super::SelectionTarget::parse_id(&id).unwrap();
        assert_eq!(target.id(), id);
        assert!(super::SelectionTarget::parse_id("../other").is_none());
        assert!(super::SelectionTarget::parse_id("poe2-1.0.1.1-native-source-../other").is_none());
        assert!(
            super::SelectionTarget::parse_id("poe2-1.0.1-prepatch-native-source-aaaa").is_none()
        );
        let fabricated = super::SelectionTarget::Versioned("../other".into());
        assert_ne!(
            super::SelectionTarget::parse_id(fabricated.id()).as_ref(),
            Some(&fabricated)
        );
    }

    use super::*;
    pub(crate) fn archive() -> Archive {
        let mut a = Archive::default();
        for step in REQUIRED.into_iter().rev() {
            let (id, v, _, date) = step.metadata();
            let body = match step {
                ReviewedStep::Launch => {
                    "Vision Runes can no longer be obtained. Legacy of Kingsguard Rune has been disabled; existing items are unaffected."
                }
                ReviewedStep::HotfixFive => {
                    "Igniferis: temporary 1 Life for every 0.2; launched with 4 Life every 0.2."
                }
                ReviewedStep::PatchB => {
                    "Crimson Amulets, Forge Hammer, Atsak: reviewed separately."
                }
                ReviewedStep::PatchC => {
                    "Igniferis: 4 Life for every 0.5 replaces 1 Life for every 0.2. Crimson Copper to Sanguar Resin; Crimson Leather to Sanguar Thread; Crimson Silver to Sanguar Oil. Ambushing Hits inflict Poison instead of Critical Hits Poison the enemy. Living Bomb, The Master's Reach Untether Skill, and Disciple of Varashta's Ruzhan's Brand Command Skill can all now be supported by Spell Cascade. 0-10% increased speed of Recoup Effects instead of +0-0.03 Life Regeneration. 0-20% more Reload Speed instead of 0-30% more Ignite Magnitude. 0-20% increased Cooldown Recovery Rate (previously had nothing)."
                }
            };
            let n = Note::new(
                v.parse().unwrap(),
                date.parse().unwrap(),
                SourceTopic::PoE2Community {
                    post: id,
                    comment: None,
                },
                body,
            )
            .unwrap();
            let hash = n.canonical_hash();
            a.stage(n).unwrap();
            a.review(
                &hash,
                Review {
                    decision: Decision::Accept,
                    reviewer: "Fixture".into(),
                    rationale: "Synthetic evidence for ordered mapping".into(),
                    reviewed_on: date.parse().unwrap(),
                },
            )
            .unwrap();
        }
        a
    }
    pub(crate) fn pulled_fixture() -> Vec<PulledNote> {
        archive()
            .entries()
            .map(|(_, entry)| {
                let post = entry.note.source();
                let hotfix = REQUIRED
                    .iter()
                    .map(|step| step.metadata())
                    .find(|(id, ..)| {
                        post == SourceTopic::PoE2Community {
                            post: *id,
                            comment: None,
                        }
                    })
                    .unwrap()
                    .2;
                PulledNote {
                    published_at: format!("{}T12:00:00.000000000Z", entry.note.date()),
                    title: entry.note.version().to_string(),
                    hotfix_number: (hotfix != 0).then_some(hotfix),
                    note: entry.note.clone(),
                }
            })
            .collect()
    }
    #[test]
    fn every_reviewed_step_has_unique_evidence_and_is_required_for_prepare() {
        let fixtures = pulled_fixture();
        let mut ids = std::collections::BTreeSet::new();
        assert_eq!(fixtures.len(), REQUIRED.len());
        for step in REQUIRED {
            let (post, _, _, _) = step.metadata();
            assert!(ids.insert(post), "Duplicate recipe post {post}");
            let source = SourceTopic::PoE2Community {
                post,
                comment: None,
            };
            let note = fixtures.iter().find(|n| n.note.source() == source).unwrap();
            assert!(exact_claims(&note.note, step));
            let incomplete = fixtures
                .iter()
                .filter(|n| n.note.source() != source)
                .cloned()
                .collect::<Vec<_>>();
            let err = prepare_official(&incomplete)
                .err()
                .expect("Every reviewed step must be required");
            assert!(err.to_string().contains(&format!("post {post}")), "{err}");
        }
        assert_eq!(
            prepare_official(&fixtures).unwrap().rows.len(),
            REVIEWED_ROWS
        );
    }
    #[test]
    fn automatic_extract_refuses_missing_historical_checkpoint_wrong_hotfix_and_newer_overlap() {
        let fixtures = pulled_fixture();
        let mut no_launch = fixtures.clone();
        no_launch.retain(|p| {
            p.note.source()
                != (SourceTopic::PoE2Community {
                    post: 683,
                    comment: None,
                })
        });
        assert!(prepare_official(&no_launch).is_err());
        let mut mistimed = fixtures.clone();
        mistimed
            .iter_mut()
            .find(|e| e.hotfix_number == Some(5))
            .unwrap()
            .hotfix_number = Some(6);
        assert!(prepare_official(&mistimed).is_err());
        let mut overlapping = fixtures.clone();
        overlapping.push(PulledNote {
            note: Note::new(
                "1.0.0d".parse().unwrap(),
                "2026-12-18".parse().unwrap(),
                SourceTopic::PoE2Community {
                    post: 19_000,
                    comment: None,
                },
                "Changed Igniferis again.",
            )
            .unwrap(),
            published_at: "2026-12-18T12:00:00.000000000Z".into(),
            title: "Future patch".into(),
            hotfix_number: None,
        });
        assert!(prepare_official(&overlapping).is_err());
        let p = prepare_official(&fixtures).unwrap();
        assert_eq!(p.rows.len(), REVIEWED_ROWS);
        assert_eq!(
            p.provenance["ordered_patches"][1]["point"],
            "1.0.0 Hotfix 5"
        );
    }
    #[test]
    fn recipe_checks_three_posts_and_final_values_and_refuses_missing_review() {
        assert!(preview(&Archive::default()).is_err());
        let (r, p) = preview(&archive()).unwrap();
        assert_eq!(r.len(), REVIEWED_ROWS);
        assert!(
            matches!(&r[0],PatchRow::UniqueTemplateLine{after,..} if after.contains("4 Life for every 0.5"))
        );
        assert_eq!(p["ordered_patches"][0]["point"], "1.0.0");
        assert_eq!(p["ordered_patches"][1]["point"], "1.0.0 Hotfix 5");
        assert_eq!(p["ordered_patches"][2]["point"], "1.0.0b");
        assert_eq!(p["ordered_patches"][3]["point"], "1.0.0c");
    }
    #[test]
    fn staged_candidate_preserves_pin_and_updates_only_expected_rows() {
        let run = std::env::temp_dir().join(format!(
            "exile-reviewed-candidate-test-{}",
            std::process::id()
        ));
        std::fs::create_dir(&run).unwrap();
        struct Clean(PathBuf);
        impl Drop for Clean {
            fn drop(&mut self) {
                let _ = std::fs::remove_dir_all(&self.0);
            }
        }
        let _clean = Clean(run.clone());
        let pin = catalog::default_release();
        let dest = create_candidate(&archive(), &pin, &run).unwrap();
        let found = catalog::search(&dest, catalog::Module::Bases, "Sanguar Resin").unwrap();
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].id, CHANGES[0].0);
        let detail: Value = serde_json::from_str(&found[0].detail).unwrap();
        assert!(detail["art"].is_null());
        let found = catalog::search(&dest, catalog::Module::Uniques, "Igniferis").unwrap();
        assert_eq!(found.len(), 1);
        assert!(found[0].detail.contains("4 Life for every 0.5"));
        let old_picker = catalog::released_augments(&pin).unwrap();
        let new_picker = catalog::released_augments(&dest).unwrap();
        for (id, name, effect) in RUNES {
            assert!(old_picker.iter().any(|a| a.id == id));
            assert!(!new_picker.iter().any(|a| a.id == id));
            let after = catalog::search(&dest, catalog::Module::Augments, name)
                .unwrap()
                .into_iter()
                .find(|r| r.id == id)
                .unwrap();
            let original = catalog::search(&pin, catalog::Module::Augments, name)
                .unwrap()
                .into_iter()
                .find(|r| r.id == id)
                .unwrap();
            let changed: Value = serde_json::from_str(&after.detail).unwrap();
            let mut reconstructed = changed.clone();
            reconstructed["state"] = json!("released");
            reconstructed
                .as_object_mut()
                .unwrap()
                .remove("patchAvailability");
            assert_eq!(
                reconstructed,
                serde_json::from_str::<Value>(&original.detail).unwrap()
            );
            assert_eq!(changed["patchAvailability"]["newAcquisition"], false);
            assert_eq!(
                changed["state"],
                match effect {
                    RuneAvailability::NoLongerObtainable => "no_longer_obtainable",
                    RuneAvailability::DisabledForNew => "disabled_for_new",
                }
            );
        }
        assert!(
            catalog::search(&pin, catalog::Module::Bases, "Sanguar Resin")
                .unwrap()
                .is_empty()
        );
        catalog::verify(&pin).unwrap();
        assert!(
            catalog::verify(&dest).is_err(),
            "candidate must not be a pinned active release"
        );
    }
    struct MigrationTestDir(PathBuf);
    impl MigrationTestDir {
        fn create() -> Self {
            let time = std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos();
            let root = std::env::temp_dir().join(format!(
                "exile-supported-patch-migration-{}-{time}",
                std::process::id()
            ));
            std::fs::create_dir(&root).unwrap();
            Self(root)
        }
    }
    impl Drop for MigrationTestDir {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }
    fn copy_fixture(source: &Path, target: &Path) {
        std::fs::create_dir(target).unwrap();
        for entry in std::fs::read_dir(source).unwrap() {
            let entry = entry.unwrap();
            assert!(entry.file_type().unwrap().is_file());
            std::fs::copy(entry.path(), target.join(entry.file_name())).unwrap();
        }
    }
    #[test]
    fn current_install_preserves_new_codex_seed_with_supported_patch_rows() {
        let run = MigrationTestDir::create();
        let base = catalog::default_release();
        catalog::verify_base(&base).unwrap();
        assert_eq!(active_at(&base, &run.0).unwrap(), None);
        let prepared = prepare_official(&pulled_fixture()).unwrap();
        let wanted = prepared.receipt();
        let mut previous = prepare_official(&pulled_fixture()).unwrap();
        previous.rows.retain(|row| {
            !matches!(
                row,
                PatchRow::CurrentUniqueTemplateLine { .. } | PatchRow::SkillEvidence { .. }
            )
        });
        let previous = install_at(previous, &base, &run.0).unwrap().path;
        let old_manifest = std::fs::read(previous.join("manifest.json")).unwrap();
        assert_eq!(active_at(&base, &run.0).unwrap(), Some(previous.clone()));
        assert!(applied_receipt(&base, &previous).unwrap().skills.is_empty());
        let installed = install_at(prepared, &base, &run.0).unwrap();
        assert_eq!(
            std::fs::read(previous.join("manifest.json")).unwrap(),
            old_manifest
        );
        catalog::verify_supported_100c(&previous).unwrap();
        assert!(installed.changed);
        assert!(installed.path.ends_with(catalog::PATCH_100C_V3_SNAPSHOT));
        assert_eq!(
            active_at(&base, &run.0).unwrap(),
            Some(installed.path.clone())
        );
        let actual = applied_receipt(&base, &installed.path).unwrap();
        assert_eq!(actual, wanted);
        assert_eq!(actual.skills.len(), 6);
        assert_eq!(actual.items.len(), 2);
        let atlas = builds::drafts::Catalog::new(&installed.path);
        let slot = loadout::Slot::Helmet;
        let item = atlas
            .gear_record(slot, ATS)
            .expect("Atsak’s Sight is selectable");
        assert!(
            item["lines"]
                .as_array()
                .unwrap()
                .iter()
                .any(|line| line == ATS_AFTER)
        );
        assert!(
            !item["lines"]
                .as_array()
                .unwrap()
                .iter()
                .any(|line| line == ATS_BEFORE)
        );
        let row = |p| {
            catalog::exact(p, catalog::Module::Uniques, "unique:120")
                .unwrap()
                .unwrap()
                .detail
        };
        let wulfsbane = row(&base);
        assert!(wulfsbane.contains("https://poe2db.tw/us/Wulfsbane"));
        assert_eq!(row(&installed.path), wulfsbane);
        assert!(catalog::verify_base(&base).is_ok());
    }
    #[test]
    fn interrupted_patch_stage_and_failed_exact_retry_never_replace_verified_previous() {
        let run = MigrationTestDir::create();
        let base = catalog::default_release();
        let packaged = std::fs::read(base.join("manifest.json")).unwrap();
        let mut previous = prepare_official(&pulled_fixture()).unwrap();
        previous.rows.retain(|row| {
            !matches!(
                row,
                PatchRow::CurrentUniqueTemplateLine { .. } | PatchRow::SkillEvidence { .. }
            )
        });
        let previous = install_at(previous, &base, &run.0).unwrap().path;
        let old_manifest = std::fs::read(previous.join("manifest.json")).unwrap();
        let old_receipt = applied_receipt(&base, &previous).unwrap();
        let final_path = run.0.join(catalog::PATCH_100C_V3_SNAPSHOT);
        let orphan = run
            .0
            .join(".poe2-reviewed-patch-preview-fixture-12.staging");
        std::fs::create_dir(&orphan).unwrap();
        std::fs::write(
            orphan.join("manifest.json"),
            b"truncated before atomic rename",
        )
        .unwrap();
        assert_eq!(active_at(&base, &run.0).unwrap(), Some(previous.clone()));

        // Fail after creating the stage and copying database files, while
        // applying the exact predecessor check. No incomplete row may publish.
        let mut bad = prepare_official(&pulled_fixture()).unwrap();
        let Some(PatchRow::BaseName { before, .. }) = bad
            .rows
            .iter_mut()
            .find(|r| matches!(r, PatchRow::BaseName { .. }))
        else {
            panic!("fixture must include an exact previous currency name")
        };
        *before = "not the pinned predecessor".into();
        assert!(install_at(bad, &base, &run.0).is_err());
        assert!(!final_path.exists());
        assert_eq!(active_at(&base, &run.0).unwrap(), Some(previous.clone()));
        let mut staged = std::fs::read_dir(&run.0)
            .unwrap()
            .map(|r| r.unwrap().path())
            .filter(|p| p.extension().is_some_and(|s| s == "staging"))
            .collect::<Vec<_>>();
        staged.sort();
        assert_eq!(staged.as_slice(), std::slice::from_ref(&orphan));

        // Reject corrupt data even at the exact final name. Deliberate
        // removal of this invalid path is simulated only in the test store.
        copy_fixture(&previous, &final_path);
        assert_eq!(active_at(&base, &run.0).unwrap(), Some(previous.clone()));
        assert!(install_at(prepare_official(&pulled_fixture()).unwrap(), &base, &run.0).is_err());
        std::fs::remove_dir_all(&final_path).unwrap();

        let prepared = prepare_official(&pulled_fixture()).unwrap();
        let wanted = prepared.receipt();
        let result = install_at(prepared, &base, &run.0).unwrap();
        assert!(result.changed);
        assert_eq!(result.path, final_path);
        assert_eq!(active_at(&base, &run.0).unwrap(), Some(final_path.clone()));
        assert_eq!(applied_receipt(&base, &final_path).unwrap(), wanted);
        assert_eq!(applied_receipt(&base, &previous).unwrap(), old_receipt);
        assert_eq!(
            std::fs::read(previous.join("manifest.json")).unwrap(),
            old_manifest
        );
        assert_eq!(std::fs::read(base.join("manifest.json")).unwrap(), packaged);
        assert_eq!(
            std::fs::read(orphan.join("manifest.json")).unwrap(),
            b"truncated before atomic rename"
        );
        assert!(
            !install_at(prepare_official(&pulled_fixture()).unwrap(), &base, &run.0)
                .unwrap()
                .changed
        );
    }

    /// Snapshot every file under `root` as (relative path, bytes) so a test
    /// can prove byte-identity across an apply/rollback cycle.
    fn directory_bytes(root: &Path) -> std::collections::BTreeMap<PathBuf, Vec<u8>> {
        fn walk(dir: &Path, root: &Path, out: &mut std::collections::BTreeMap<PathBuf, Vec<u8>>) {
            for entry in std::fs::read_dir(dir).unwrap() {
                let path = entry.unwrap().path();
                if path.is_dir() {
                    walk(&path, root, out);
                } else {
                    out.insert(
                        path.strip_prefix(root).unwrap().to_path_buf(),
                        std::fs::read(&path).unwrap(),
                    );
                }
            }
        }
        let mut out = Default::default();
        walk(root, root, &mut out);
        out
    }
    #[test]
    fn rollback_after_install_restores_the_packaged_baseline_byte_for_byte() {
        let run = MigrationTestDir::create();
        let base = catalog::default_release();
        catalog::verify_base(&base).unwrap();
        // Pre-apply: no snapshot is active and the packaged state is the
        // pinned pre-patch state.
        assert_eq!(active_at(&base, &run.0).unwrap(), None);
        assert!(
            catalog::search(&base, catalog::Module::Bases, "Sanguar Resin")
                .unwrap()
                .is_empty()
        );
        let igniferis = |path: &Path| {
            catalog::exact(path, catalog::Module::Uniques, IGNIFERIS)
                .unwrap()
                .unwrap()
                .detail
        };
        assert!(igniferis(&base).contains(PINNED_LINE));
        let before = directory_bytes(&base);
        assert!(!before.is_empty());

        // Apply through the real path into the disposable parent.
        let prepared = prepare_official(&pulled_fixture()).unwrap();
        let wanted = prepared.receipt();
        let installed = install_at(prepared, &base, &run.0).unwrap();
        assert!(installed.changed);
        assert_eq!(
            active_at(&base, &run.0).unwrap(),
            Some(installed.path.clone())
        );
        assert_eq!(applied_receipt(&base, &installed.path).unwrap(), wanted);
        assert_eq!(
            catalog::search(&installed.path, catalog::Module::Bases, "Sanguar Resin")
                .unwrap()
                .len(),
            1
        );
        // Applying never touches the packaged baseline, not even one byte.
        assert_eq!(directory_bytes(&base), before);

        // Rollback: deactivation is removal of the snapshot; nothing else has
        // to be restored because the baseline was never modified.
        std::fs::remove_dir_all(&installed.path).unwrap();
        assert_eq!(active_at(&base, &run.0).unwrap(), None);
        assert_eq!(
            std::fs::read_dir(&run.0).unwrap().count(),
            0,
            "no orphaned staging data after rollback"
        );
        // The receipt honestly reports that no patch is active.
        assert!(applied_receipt(&base, &base).is_err());
        // The packaged baseline is byte-identical to the pre-apply snapshot
        // and the pre-patch probes hold again.
        assert_eq!(directory_bytes(&base), before);
        catalog::verify_base(&base).unwrap();
        assert!(
            catalog::search(&base, catalog::Module::Bases, "Sanguar Resin")
                .unwrap()
                .is_empty()
        );
        assert!(igniferis(&base).contains(PINNED_LINE));
    }

    #[test]
    #[ignore = "requires an actual prior installed v1 snapshot in a disposable fixture path"]
    fn verified_legacy_snapshot_migrates_without_repulled_notes_and_preserves_rollback() {
        let run = MigrationTestDir::create();
        let source = PathBuf::from(
            std::env::var_os("EXILE_LEGACY_PATCH_FIXTURE")
                .expect("Set fixture path to an actual old installed patch snapshot"),
        );
        catalog::verify_legacy_supported_100c(&source).unwrap();
        assert!(catalog::verify(&source).is_err());
        let base = catalog::default_release();
        let old = run.0.join(catalog::LEGACY_PATCH_100C_SNAPSHOT);
        copy_fixture(&source, &old);
        let old_files_before: Vec<_> = std::fs::read_dir(&old)
            .unwrap()
            .map(|e| {
                let e = e.unwrap();
                (e.file_name(), std::fs::read(e.path()).unwrap())
            })
            .collect();
        let migrated = active_at(&base, &run.0)
            .unwrap()
            .expect("migration must be active");
        assert_eq!(migrated, run.0.join(catalog::PATCH_100C_SNAPSHOT));
        assert_eq!(active_at(&base, &run.0).unwrap(), Some(migrated.clone()));
        catalog::verify_supported_100c(&migrated).unwrap();
        let receipt = applied_receipt(&base, &migrated).unwrap();
        assert!(receipt.skills.is_empty());
        assert_eq!(receipt.items.len(), 1);
        assert_eq!(receipt.currency.len(), 3);
        assert_eq!(receipt.runes.len(), 5);
        for (file, before) in old_files_before {
            assert_eq!(std::fs::read(old.join(file)).unwrap(), before);
        }
        let provenance: Value =
            serde_json::from_slice(&std::fs::read(migrated.join("PATCH-PROVENANCE.json")).unwrap())
                .unwrap();
        assert_eq!(
            provenance["previous_snapshot"],
            catalog::LEGACY_PATCH_100C_SNAPSHOT
        );
        assert_eq!(
            provenance["verified_legacy_migration_sha256"],
            catalog::legacy_supported_100c_anchor()
        );
        assert!(provenance["replay_sha256"].is_null()); // Not a fresh official replay.
        assert!(!run.0.join("patch-archive-v1.sqlite").exists());

        // Simulate a locally replaced SQL file with its manifest digest
        // updated. The legacy semantic audit must still reject the snapshot.
        let reject = MigrationTestDir::create();
        let tampered = reject.0.join(catalog::LEGACY_PATCH_100C_SNAPSHOT);
        copy_fixture(&source, &tampered);
        let manifest_at = tampered.join("manifest.json");
        let mut old_manifest: Value =
            serde_json::from_slice(&std::fs::read(&manifest_at).unwrap()).unwrap();
        let new_manifest: Value =
            serde_json::from_slice(&std::fs::read(base.join("manifest.json")).unwrap()).unwrap();
        std::fs::copy(base.join("uniques.sqlite"), tampered.join("uniques.sqlite")).unwrap();
        old_manifest["files"]["uniques.sqlite"] = new_manifest["files"]["uniques.sqlite"].clone();
        let changed_manifest = serde_json::to_vec_pretty(&old_manifest).unwrap();
        std::fs::write(&manifest_at, &changed_manifest).unwrap();
        let err = active_at(&base, &reject.0).unwrap_err().to_string();
        assert!(
            err.contains("Pinned game content changed in uniques.sqlite"),
            "{err}"
        );
        assert!(!reject.0.join(catalog::PATCH_100C_SNAPSHOT).exists());
        assert_eq!(std::fs::read(&manifest_at).unwrap(), changed_manifest);
    }

    #[test]
    #[ignore = "requires anonymous live HTTPS to GGG and a disposable output directory"]
    fn official_pull_installs_supported_active_catalog() {
        let report =
            patches::current::pull_history(patches::current::HistoryScope::Current, || false);
        assert!(report.verified_current(), "{:?}", report.gaps);
        assert!(report.notes.len() >= 18, "{}", report.notes.len());
        let root = PathBuf::from(
            std::env::var_os("EXILE_LIVE_PATCH_TEST_DIR").expect("disposable test directory"),
        );
        assert!(root.starts_with(std::env::temp_dir()));
        let pin = catalog::default_release();
        let prepared = prepare_official(&report.notes).unwrap();
        let result = install_at(prepared, &pin, &root).unwrap();
        assert!(result.changed);
        catalog::verify_supported_100c_v3(&result.path).unwrap();
        assert!(catalog::verify_base(&pin).is_ok());
        println!(
            "{} official notes; {} changes installed and checked in a disposable catalog.",
            report.notes.len(),
            REVIEWED_ROWS
        );
    }
    #[test]
    #[ignore = "requires anonymous live HTTPS to GGG; uses only in-memory evidence"]
    fn real_ggg_notes_replay_end_to_end() {
        let db = patches::store::Store::memory().unwrap();
        for step in REQUIRED.into_iter().rev() {
            let (id, _, _, date) = step.metadata();
            let note =
                patches::current::fetch(id).unwrap_or_else(|e| panic!("Official post {id}: {e}"));
            assert!(
                exact_claims(&note, step),
                "official evidence changed for {id}"
            );
            let hash = note.canonical_hash();
            db.stage(note).unwrap();
            db.review(
                &hash,
                Review {
                    decision: Decision::Accept,
                    reviewer: "Live smoke".into(),
                    rationale: "Verified fixed official-source claims in disposable archive".into(),
                    reviewed_on: date.parse().unwrap(),
                },
            )
            .unwrap();
        }
        let (changes, provenance) = preview(&db.read().unwrap()).unwrap();
        assert_eq!(changes.len(), REVIEWED_ROWS);
        assert!(
            matches!(&changes[0],PatchRow::UniqueTemplateLine{after,..} if after.contains("4 Life for every 0.5"))
        );
        assert_eq!(provenance["target"], "1.0.0c");
        if let Some(output) = std::env::var_os("EXILE_PATCH_REVIEW_OUTPUT") {
            let path = create_candidate(
                &db.read().unwrap(),
                &catalog::default_release(),
                Path::new(&output),
            )
            .unwrap();
            println!("Verified real-source candidate: {}", path.display());
        }
        println!(
            "Verified real official notes 683, 2941, 8442, 12865, pulled in reverse and mapped in explicit deployment order."
        );
    }

    #[test]
    fn owner_selection_is_explicit_persistent_and_preserves_every_snapshot() {
        let run = MigrationTestDir::create();
        let base = catalog::default_release();
        catalog::verify_base(&base).unwrap();
        // Install both supported snapshots: v2 (9 rows) first, then v3 (16).
        let mut previous = prepare_official(&pulled_fixture()).unwrap();
        previous.rows.retain(|row| {
            !matches!(
                row,
                PatchRow::CurrentUniqueTemplateLine { .. } | PatchRow::SkillEvidence { .. }
            )
        });
        let v2 = install_at(previous, &base, &run.0).unwrap().path;
        let v3 = install_at(prepare_official(&pulled_fixture()).unwrap(), &base, &run.0)
            .unwrap()
            .path;
        assert_eq!(v2, run.0.join(catalog::PATCH_100C_SNAPSHOT));
        assert_eq!(v3, run.0.join(catalog::PATCH_100C_V3_SNAPSHOT));
        // Implicit preference: v3 wins while no selection exists.
        assert_eq!(active_at(&base, &run.0).unwrap(), Some(v3.clone()));
        assert_eq!(resolve_active(&base, &run.0).unwrap(), v3);
        let base_bytes = directory_bytes(&base);
        let v2_bytes = directory_bytes(&v2);
        let v3_bytes = directory_bytes(&v3);

        // Owner rollback: explicitly select the previous snapshot.
        let receipt = select_snapshot(&base, &run.0, SelectionTarget::Supported100cV2).unwrap();
        assert_eq!(receipt.previous, None, "no pointer existed before");
        assert_eq!(receipt.selected, SelectionTarget::Supported100cV2);
        assert!(receipt.verified.contains("verified at"));
        assert!(run.0.join(SELECTION_FILE).is_file());

        // Restart semantics: the pointer file is the only state — a fresh
        // resolution (no in-memory cache anywhere) honours the selection.
        assert_eq!(resolve_active(&base, &run.0).unwrap(), v2);

        // Snapshot immutability: selection changed nothing but the pointer.
        assert_eq!(directory_bytes(&base), base_bytes);
        assert_eq!(directory_bytes(&v2), v2_bytes);
        assert_eq!(directory_bytes(&v3), v3_bytes);

        // Status reports the explicit, verified selection truthfully.
        let status = selection_status(&base, &run.0);
        assert_eq!(status.explicit, Some(SelectionTarget::Supported100cV2));
        assert_eq!(status.active, Some(v2.clone()));
        assert!(status.explicit_active);
        assert_eq!(status.refused, None);

        // Re-selecting records the previous target in the receipt.
        let receipt2 = select_snapshot(&base, &run.0, SelectionTarget::Baseline).unwrap();
        assert_eq!(receipt2.previous, Some(SelectionTarget::Supported100cV2));
        assert_eq!(resolve_active(&base, &run.0).unwrap(), base);

        // A new explicit Apply after rollback must reactivate the installed
        // snapshot even if no database bytes need to change.
        let reapplied =
            install_and_select(prepare_official(&pulled_fixture()).unwrap(), &base, &run.0)
                .unwrap();
        assert!(reapplied.changed);
        assert_eq!(reapplied.path, v3);
        assert_eq!(resolve_active(&base, &run.0).unwrap(), v3);
        assert!(
            !install_and_select(prepare_official(&pulled_fixture()).unwrap(), &base, &run.0)
                .unwrap()
                .changed
        );
        select_snapshot(&base, &run.0, SelectionTarget::Baseline).unwrap();
        // Clearing removes only the pointer; the implicit preference returns.
        let cleared = clear_selection(&run.0).unwrap();
        assert_eq!(cleared, Some(SelectionTarget::Baseline));
        assert!(!run.0.join(SELECTION_FILE).exists());
        assert_eq!(resolve_active(&base, &run.0).unwrap(), v3);
        // Clearing again is idempotent.
        assert_eq!(clear_selection(&run.0).unwrap(), None);

        // An interrupted pointer write leaves a stray tmp; resolution
        // ignores it and reads only the exact pointer file.
        std::fs::write(
            run.0.join(format!(".{SELECTION_FILE}.tmp.999999")),
            b"partial write",
        )
        .unwrap();
        assert_eq!(resolve_active(&base, &run.0).unwrap(), v3);
        // Every snapshot and the baseline survived the whole cycle byte-identical.
        assert_eq!(directory_bytes(&base), base_bytes);
        assert_eq!(directory_bytes(&v2), v2_bytes);
        assert_eq!(directory_bytes(&v3), v3_bytes);
    }

    #[test]
    fn stale_corrupt_and_missing_selection_targets_are_refused() {
        let run = MigrationTestDir::create();
        let base = catalog::default_release();
        let mut previous = prepare_official(&pulled_fixture()).unwrap();
        previous.rows.retain(|row| {
            !matches!(
                row,
                PatchRow::CurrentUniqueTemplateLine { .. } | PatchRow::SkillEvidence { .. }
            )
        });
        let v2 = install_at(previous, &base, &run.0).unwrap().path;
        let v2_bytes = directory_bytes(&v2);

        // Missing target: refused at selection time, nothing written.
        let err = select_snapshot(&base, &run.0, SelectionTarget::Supported100cV3).unwrap_err();
        assert!(err.contains("does not exist"), "{err}");
        assert!(!run.0.join(SELECTION_FILE).exists());

        // Select the present snapshot, then corrupt it behind the API's back.
        select_snapshot(&base, &run.0, SelectionTarget::Supported100cV2).unwrap();
        assert_eq!(resolve_active(&base, &run.0).unwrap(), v2);
        let manifest = v2.join("manifest.json");
        let original = std::fs::read(&manifest).unwrap();
        std::fs::write(&manifest, b"corrupted behind the API").unwrap();

        // Stale/corrupt selection: refused at resolution, never used silently.
        let err = resolve_active(&base, &run.0).unwrap_err();
        assert!(err.contains("not a verified"), "{err}");
        let status = selection_status(&base, &run.0);
        assert_eq!(status.explicit, Some(SelectionTarget::Supported100cV2));
        assert!(status.refused.is_some());
        assert!(!status.explicit_active);
        assert_eq!(
            status.active, None,
            "a rejected choice has no active catalog"
        );

        // Repairing the snapshot makes the same selection resolve again.
        std::fs::write(&manifest, original).unwrap();
        assert_eq!(resolve_active(&base, &run.0).unwrap(), v2);
        assert_eq!(directory_bytes(&v2), v2_bytes);

        // A corrupt pointer file is refused too — and still clearable.
        std::fs::write(run.0.join(SELECTION_FILE), b"not json").unwrap();
        assert!(resolve_active(&base, &run.0).is_err());
        let status = selection_status(&base, &run.0);
        assert!(status.refused.is_some());
        assert!(!status.explicit_active);
        assert_eq!(
            clear_selection(&run.0).unwrap(),
            None,
            "corrupt pointer reports no target"
        );
        assert_eq!(
            resolve_active(&base, &run.0).unwrap(),
            v2,
            "implicit preference after clearing"
        );
    }

    #[test]
    fn first_explicit_baseline_selection_validates_pointer_schema_and_recovers_invalid_pointer() {
        use std::os::unix::fs::symlink;
        let run = MigrationTestDir::create();
        let parent = run.0.join("new-data-parent");
        let base = catalog::default_release();
        assert!(!parent.exists());
        let receipt = select_snapshot(&base, &parent, SelectionTarget::Baseline).unwrap();
        assert_eq!(receipt.path, base);
        assert_eq!(resolve_active(&base, &parent).unwrap(), base);
        let pointer = parent.join(SELECTION_FILE);
        std::fs::write(&pointer, br#"{"kind":"wrong","target":"baseline"}"#).unwrap();
        assert!(
            resolve_active(&base, &parent)
                .unwrap_err()
                .contains("schema")
        );
        assert!(selection_status(&base, &parent).active.is_none());
        let unrelated = run.0.join("unrelated");
        std::fs::write(&unrelated, b"preserve").unwrap();
        std::fs::remove_file(&pointer).unwrap();
        symlink(&unrelated, &pointer).unwrap();
        assert!(resolve_active(&base, &parent).is_err());
        assert_eq!(std::fs::read(&unrelated).unwrap(), b"preserve");
        let receipt = select_snapshot(&base, &parent, SelectionTarget::Baseline).unwrap();
        assert_eq!(receipt.path, base);
        assert_eq!(std::fs::read(&unrelated).unwrap(), b"preserve");
        assert!(std::fs::symlink_metadata(&pointer).unwrap().is_file());
        assert_eq!(resolve_active(&base, &parent).unwrap(), base);
        assert!(
            verify_target(&base, &parent, &SelectionTarget::Legacy100cV1)
                .unwrap_err()
                .contains("migration source")
        );
    }
}
