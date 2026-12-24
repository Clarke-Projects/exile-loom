//! Single equipment projection for native saved workspace calculations.
//! The displayed equipment and persisted records are never altered.
use builds::drafts::{Catalog, Workspace};
use calc::{
    ownership_redirect::{
        self as routing, AllocationScope, Effect, Equipment, Evidence, RecipientMods, Resolution,
        ScopedAllocation,
    },
    passive_coverage::{NECROMANTIC_TALISMAN, OmittedLine},
    skill_system::{ActiveWeaponSet, GearContext},
};
use catalog::Module;
use loadout::Slot;
use serde_json::{Value, json};
use std::path::Path;

#[derive(Clone)]
pub struct WorkspaceEquipment {
    set: ActiveWeaponSet,
    wearer: Vec<Value>,
    recipient: Option<RecipientMods>,
    note: Option<String>,
}

impl WorkspaceEquipment {
    pub fn context(&self) -> GearContext<'_> {
        let context = GearContext::from_selected_set(self.set, &self.wearer);
        match &self.recipient {
            // Both are private fields created from the same validated set below.
            Some(recipient) => context
                .with_recipient(recipient)
                .expect("projected recipient and wearer use the same validated workspace scope"),
            None => context,
        }
    }

    pub fn wearer_rows(&self) -> &[Value] {
        &self.wearer
    }

    pub fn ownership_note(&self) -> Option<&str> {
        self.note.as_deref()
    }
}

#[derive(Clone, Copy)]
enum Field {
    Implicit(usize),
    Ordinary(usize),
}

struct Row {
    id: String,
    code: Option<String>,
    amount: i32,
    field: Option<Field>,
    local: bool,
}
impl Row {
    fn blocked(id: impl Into<String>) -> Self {
        Self {
            id: id.into(),
            code: None,
            amount: 0,
            field: None,
            local: false,
        }
    }
    fn effect(&self) -> Effect<'_> {
        let evidence = match (self.local, self.code.as_deref()) {
            (true, _) => Evidence::LocalCraftingLimit {
                exact_value: self.amount,
            },
            // Spell damage is the first fully checked live recipient route.
            // Known resource/rank codes enter only to name exact blockers.
            (
                false,
                Some(
                    code @ ("spell_damage_+%"
                    | "base_spirit_from_equipment"
                    | "base_maximum_mana"
                    | "base_maximum_life"
                    | "minion_skill_gem_level_+"
                    | "spell_skill_gem_level_+"),
                ),
            ) => Evidence::Global {
                code,
                value: self.amount,
            },
            _ => Evidence::UnknownOrInexact,
        };
        Effect {
            id: &self.id,
            evidence,
        }
    }
}

fn proof(catalog: &Catalog<'_>, row: &Value, craft_exists: bool) -> Vec<Row> {
    let mut effects = Vec::new();
    let item_id = row["id"].as_str().unwrap_or("");
    let Some(base) = catalog
        .entry(Module::Bases, item_id)
        .filter(|entry| entry.category == "Amulets")
        .and_then(|entry| serde_json::from_str::<Value>(&entry.detail).ok())
    else {
        return vec![Row::blocked(format!("{item_id}:base-or-unique-evidence"))];
    };

    if base["state"] != "released" || row["catalog_base_units"] != true {
        effects.push(Row::blocked(format!("{item_id}:base-provenance")));
    }
    if !base["properties"].as_object().is_some_and(|p| p.is_empty())
        || !row["properties"].as_object().is_some_and(|p| p.is_empty())
    {
        effects.push(Row::blocked(format!(
            "{item_id}:unreviewed-item-properties"
        )));
    }
    if !base["grants"].as_array().is_some_and(|r| r.is_empty())
        || !row["granted_skill_ids"]
            .as_array()
            .is_some_and(|r| r.is_empty())
    {
        for grant in base["grants"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(Value::as_str)
        {
            effects.push(Row::blocked(format!("{item_id}:grant:{grant}")));
        }
        effects.push(Row::blocked(format!("{item_id}:item-grant-set")));
    }
    if !row["sockets"].is_null() && !row["sockets"].as_array().is_some_and(|s| s.is_empty()) {
        effects.push(Row::blocked(format!("{item_id}:socket-or-augment-set")));
    }
    let Some(implicit_ids) = base["implicits"]
        .as_array()
        .filter(|_| base["implicits"] == row["innate"])
    else {
        effects.push(Row::blocked(format!("{item_id}:implicit-set")));
        return effects;
    };
    let fixed = row["fixed_implicit_stats"]
        .as_array()
        .map(Vec::as_slice)
        .unwrap_or_default();
    let mut position = 0usize;
    for implicit in implicit_ids {
        let id = implicit.as_str().unwrap_or("");
        let Some(detail) = catalog
            .entry(Module::Specials, &format!("mod:{id}"))
            .and_then(|r| serde_json::from_str::<Value>(&r.detail).ok())
            .filter(|detail| detail["domain"] == "item")
        else {
            effects.push(Row::blocked(format!("implicit:{id}")));
            continue;
        };
        let Some(stats) = detail["stats"].as_array().filter(|rows| !rows.is_empty()) else {
            effects.push(Row::blocked(format!("implicit:{id}:stats")));
            continue;
        };
        for (index, stat) in stats.iter().enumerate() {
            let code = stat["id"].as_str().unwrap_or("");
            let source = format!("implicit:{id}:{index}:{code}");
            let Some(amount) = stat["min"]
                .as_i64()
                .filter(|_| stat["min"] == stat["max"])
                .and_then(|amount| i32::try_from(amount).ok())
            else {
                effects.push(Row::blocked(source));
                continue;
            };
            if !fixed
                .get(position)
                .is_some_and(|row| row[0] == code && row[1] == amount)
            {
                effects.push(Row::blocked(source));
                continue;
            }
            let local = matches!(
                code,
                "local_maximum_prefixes_allowed_+" | "local_maximum_suffixes_allowed_+"
            );
            effects.push(Row {
                id: source,
                code: Some(code.to_owned()),
                amount,
                field: Some(Field::Implicit(position)),
                local,
            });
            position += 1;
        }
    }
    if position != fixed.len() {
        effects.push(Row::blocked(format!(
            "{item_id}:implicit-source-accounting"
        )));
    }
    let exact = row["craft_exact"] == true;
    if exact != craft_exists
        || (exact && !matches!(row["rarity"].as_str(), Some("Magic" | "Rare")))
        || (!exact && (row["rarity"] != "Base target" || !row["craft_stats"].is_null()))
    {
        effects.push(Row::blocked(format!("{item_id}:exact-ordinary-craft")));
    }
    if exact {
        let Some(rolls) = row["craft_stats"]
            .as_array()
            .filter(|rows| !rows.is_empty())
        else {
            effects.push(Row::blocked(format!("{item_id}:exact-ordinary-roll-set")));
            return effects;
        };
        // This is the complete exact roll list reconstructed by the Workspace
        // from the already validated stored ordinary craft. No display parsing.
        for (index, stat) in rolls.iter().enumerate() {
            let code = stat[0].as_str().unwrap_or("");
            let modifier = stat[2].as_str().unwrap_or("");
            let source = format!("ordinary:{modifier}:{index}:{code}");
            let Some(amount) = stat[1]
                .as_i64()
                .and_then(|value| i32::try_from(value).ok())
                .filter(|_| !code.is_empty() && !modifier.is_empty())
            else {
                effects.push(Row::blocked(source));
                continue;
            };
            effects.push(Row {
                id: source,
                code: Some(code.to_owned()),
                amount,
                field: Some(Field::Ordinary(index)),
                local: false,
            });
        }
    }
    effects
}

fn describe_blocks(blocks: &[routing::Block<'_>]) -> String {
    use routing::{Block, EffectBlock};
    blocks
        .iter()
        .map(|block| match block {
            Block::Effect { id, reason } => {
                let why = match reason {
                    EffectBlock::InvalidOrRepeatedId => "invalid or repeated source",
                    EffectBlock::NumericBounds => "modifier value is outside reviewed bounds",
                    EffectBlock::ResourceNotProjected => "recipient resource is not modeled",
                    EffectBlock::RankNotProjected => "recipient gem rank is not modeled",
                    EffectBlock::UnverifiedRecipient => "modifier applicability is not verified",
                    EffectBlock::InstillNotResolved => "instill ownership is not verified",
                    EffectBlock::SkillGrantNotResolved => "granted skill ownership is not verified",
                    EffectBlock::UnknownOrInexact => "source is unreviewed or not an exact roll",
                };
                format!("{id} ({why})")
            }
            Block::IncompleteItem(id) => format!("{id}: incomplete item evidence"),
            Block::UnverifiedRule => {
                "keystone identity or effect does not match the pinned rule".into()
            }
            Block::UnknownWeaponScope => "weapon set could not be verified".into(),
            Block::MultipleActiveRules => "more than one active ownership rule".into(),
            Block::SlotNotVerified => "equipped amulet position could not be verified".into(),
            Block::WrongItemScope => {
                "item evidence belongs to another position or weapon set".into()
            }
        })
        .collect::<Vec<_>>()
        .join("; ")
}

/// Called only after the workspace's active graph/weapon route is validated.
pub fn project(
    workspace: &Workspace,
    release: &Path,
    tree: &catalog::Tree,
    active: &std::collections::BTreeSet<String>,
) -> Result<WorkspaceEquipment, String> {
    let set = ActiveWeaponSet::try_from(workspace.weapon_view)?;
    workspace
        .validate_hand_policy(workspace.weapon_view, &Catalog::new(release))
        .map_err(|e| e.to_string())?;
    let mut result = WorkspaceEquipment {
        set,
        wearer: workspace.calculation_items(release),
        recipient: None,
        note: None,
    };
    if !active.contains(NECROMANTIC_TALISMAN) {
        return Ok(result);
    }
    let node = tree
        .nodes
        .iter()
        .find(|row| row.id == NECROMANTIC_TALISMAN)
        .ok_or("Necromantic Talisman unavailable: allocated rule missing from the pinned tree.")?;
    let raw: Value = serde_json::from_str(&node.raw).map_err(|e| e.to_string())?;
    let text = raw["stats"]
        .as_array()
        .filter(|lines| lines.len() == 1)
        .and_then(|lines| lines[0].as_str())
        .ok_or("Necromantic Talisman unavailable: unreviewed tree effect.")?;
    let node = OmittedLine {
        id: node.id.clone(),
        name: node.name.clone(),
        text: text.to_owned(),
    };
    let allocations = [ScopedAllocation {
        // A verified keystone allocation is shared, even in a scoped route.
        scope: AllocationScope::Shared,
        node: &node,
    }];
    let scope = result.context().scope();
    let position = result.wearer.iter().position(|row| row["slot"] == "amulet");
    let equipped = workspace.loadout.equipped(Slot::Amulet);
    let source = match (position, equipped) {
        (None, None) => Equipment::Empty {
            slot: Slot::Amulet,
            scope,
        },
        (Some(index), Some(id)) if result.wearer[index]["id"] == id => {
            let proof = proof(
                &Catalog::new(release),
                &result.wearer[index],
                workspace
                    .equipped_craft(Slot::Amulet, workspace.weapon_view)
                    .is_some(),
            );
            let effects = proof.iter().map(Row::effect).collect::<Vec<_>>();
            let source = Equipment::Equipped {
                slot: Slot::Amulet,
                scope,
                item_id: id,
                complete: proof.iter().all(|row| row.code.is_some()),
                effects: &effects,
            };
            return match routing::resolve(scope, &allocations, source) {
                Resolution::Checked(plan) => {
                    let mut remove_implicit = Vec::new();
                    let mut remove_ordinary = Vec::new();
                    for (effect, _) in plan.transferred_minion_effects() {
                        match proof
                            .iter()
                            .find(|row| row.id == effect.id)
                            .and_then(|row| row.field)
                        {
                            Some(Field::Implicit(i)) => remove_implicit.push(i),
                            Some(Field::Ordinary(i)) => remove_ordinary.push(i),
                            None => {
                                return Err(format!(
                                    "Necromantic Talisman unavailable: missing source occurrence {}.",
                                    effect.id
                                ));
                            }
                        }
                    }
                    let row = &mut result.wearer[index];
                    for (field, remove) in [
                        ("fixed_implicit_stats", remove_implicit),
                        ("craft_stats", remove_ordinary),
                    ] {
                        if !remove.is_empty() {
                            let source = row[field]
                                .as_array()
                                .ok_or("missing exact modifier source")?;
                            row[field] = json!(
                                source
                                    .iter()
                                    .enumerate()
                                    .filter(|(i, _)| !remove.contains(i))
                                    .map(|(_, row)| row)
                                    .collect::<Vec<_>>()
                            );
                        }
                    }
                    // The item display retains its real original text. The
                    // calculation copy cannot re-apply it from a text fallback.
                    row["lines"] = Value::Null;
                    result.note = Some(format!(
                        "Necromantic Talisman: {} exact equipped amulet modifier(s) transferred to minions.",
                        plan.transferred_minion_effects().len()
                    ));
                    result.recipient = Some(plan.recipient_mods());
                    Ok(result)
                }
                Resolution::Unavailable(blocks) => Err(format!(
                    "Necromantic Talisman unavailable for {id}: {}.",
                    describe_blocks(&blocks)
                )),
                Resolution::Unchanged => Err(
                    "Necromantic Talisman unavailable: active amulet ownership was not resolved."
                        .to_owned(),
                ),
            };
        }
        _ => Equipment::Unrecorded,
    };
    match routing::resolve(scope, &allocations, source) {
        Resolution::Unchanged => {
            result.note = Some("Necromantic Talisman: no amulet equipped.".to_owned());
            Ok(result)
        }
        Resolution::Unavailable(blocks) => Err(format!(
            "Necromantic Talisman unavailable: {}.",
            describe_blocks(&blocks)
        )),
        Resolution::Checked(_) => {
            Err("Necromantic Talisman unavailable: expected an empty amulet position.".to_owned())
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use calc::skill_system::{self, GearScope, Input};
    use crafting::workbench::{self as bench, Item, Pool, Rarity, RecordedAffix};
    use passives::{RouteGraph, RouteState};
    const DUSK: &str = "Metadata/Items/Amulets/FourAmuletLake1";
    const LUNAR: &str = "Metadata/Items/Amulets/FourAmulet6";
    const ENTANGLE: &str = "Metadata/Items/Gem/SkillGemEntangle";
    const MAGE: &str = "Metadata/Items/Gems/SkillGemSkeletalFrostMage";
    const AFFIX: &str = "mod:SpellDamage1";

    #[test]
    fn exact_saved_dusk_modifier_leaves_player_once_and_reaches_checked_minion_in_both_sets() {
        let path = catalog::default_release();
        let db = builds::Store::memory().unwrap();
        let build = db
            .create("T8 item projection QA", "Witch", "Infernalist", false)
            .unwrap();
        let catalog = Catalog::new(&path);
        let tree = catalog::tree(&path).unwrap();
        let graph = RouteGraph::with_ascendancy(&tree, &build.class, &build.ascendancy).unwrap();
        let prior = RouteState {
            budget: Some(123),
            ..Default::default()
        };
        let route = graph
            .shortest_route(&prior, NECROMANTIC_TALISMAN)
            .unwrap()
            .unwrap();
        let allocated = graph.apply_route(&prior, &route).unwrap();
        db.save_route_at(build.id, 0, &allocated.to_json(), &path)
            .unwrap();

        let pool = Pool::load(&path, DUSK).unwrap();
        let item = Item::ordinary(
            DUSK,
            60,
            Rarity::Magic,
            vec![RecordedAffix {
                id: AFFIX.into(),
                rolls: vec![14],
            }],
        );
        let doc = bench::portable::encode(&item, &pool).unwrap();
        let mut w = Workspace::default();
        w.level = Some(60);
        w.equip_craft(Slot::Amulet, &doc, &catalog).unwrap();
        w.equip_base(
            Slot::MainHand,
            Some("Metadata/Items/Weapons/OneHandWeapons/Sceptres/FourSceptre8"),
            &catalog,
        )
        .unwrap();

        db.save_workspace(build.id, 0, &w, &path).unwrap();
        let saved_json = db.export_backup(build.id).unwrap();
        let (_, mut w) = db.load_workspace(build.id, &path).unwrap().unwrap();
        let empty = std::collections::BTreeSet::new();
        let active = allocated.all_allocated();
        assert!(active.contains(NECROMANTIC_TALISMAN));
        let base = project(&w, &path, &tree, &empty).unwrap();
        let score = |id, gear: &WorkspaceEquipment| {
            let detail = catalog.skill_detail(id).unwrap();
            let passives = Default::default();
            let r = skill_system::evaluate_group(
                id,
                Input {
                    detail: &detail,
                    base: 20,
                    equipment: gear.context(),
                    links: Some(&[]),
                    passives: &passives,
                },
            )
            .damage
            .unwrap();
            r.parts[0].minimum
        };
        let player_before = score(ENTANGLE, &base);
        let minion_before = score(MAGE, &base);
        let mut bare = w.clone();
        bare.equip_base(Slot::Amulet, None, &catalog).unwrap();
        let bare = project(&bare, &path, &tree, &empty).unwrap();
        let player_without_affix = score(ENTANGLE, &bare);
        assert!(player_before > player_without_affix);
        let mut spirit_by_set = Vec::new();

        let actual_item = w
            .items(&path)
            .into_iter()
            .find(|row| row["slot"] == "amulet")
            .unwrap();
        assert_eq!(actual_item["craft_stats"][0][1], 14);
        for (index, scope, set) in [
            (1, GearScope::SetI, ActiveWeaponSet::I),
            (2, GearScope::SetII, ActiveWeaponSet::II),
        ] {
            w.weapon_view = index;
            let resolved = project(&w, &path, &tree, &active).unwrap();
            assert_eq!(resolved.context().scope(), scope);
            assert!(
                resolved
                    .ownership_note()
                    .unwrap()
                    .contains("1 exact equipped")
            );
            let row = resolved
                .wearer_rows()
                .iter()
                .find(|row| row["slot"] == "amulet")
                .unwrap();
            assert_eq!(row["id"], DUSK);
            assert!(row["craft_stats"].as_array().unwrap().is_empty());
            assert_eq!(row["fixed_implicit_stats"].as_array().unwrap().len(), 2);
            assert_eq!(score(ENTANGLE, &resolved), player_without_affix);
            assert_eq!(score(MAGE, &resolved), (minion_before * 1.14).round());
            let recalculated =
                crate::saved_calculation::calculate_build(&db, &path, build.id, set).unwrap();
            let crate::saved_calculation::Calculation::Workspace(recalculated) = recalculated
            else {
                panic!("expected checked saved sheet")
            };
            spirit_by_set.push(recalculated.sheet.known_spirit);
            assert!(
                recalculated
                    .sheet
                    .sources
                    .iter()
                    .any(|line| line.contains("1 exact equipped amulet modifier"))
            );
        }
        assert_eq!(spirit_by_set[0] - spirit_by_set[1], 100);
        let restored = project(&w, &path, &tree, &empty).unwrap();
        assert_eq!(score(ENTANGLE, &restored), player_before);
        assert_eq!(score(MAGE, &restored), minion_before);
        assert_eq!(
            w.items(&path)
                .into_iter()
                .find(|row| row["slot"] == "amulet")
                .unwrap(),
            actual_item
        );
        assert_eq!(db.export_backup(build.id).unwrap(), saved_json);

        w.equip_base(Slot::Amulet, Some(LUNAR), &catalog).unwrap();
        let error = project(&w, &path, &tree, &active).err().unwrap();
        assert!(error.contains("AmuletImplicitEnergyShield1"), "{error}");
        assert!(error.contains(LUNAR));
        db.save_workspace(build.id, 1, &w, &path).unwrap();
        let unavailable =
            crate::saved_calculation::calculate_build(&db, &path, build.id, ActiveWeaponSet::I)
                .err()
                .unwrap()
                .to_string();
        assert!(unavailable.contains("AmuletImplicitEnergyShield1"));
    }
}
