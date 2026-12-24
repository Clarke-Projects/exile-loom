//! Shared native editor operations for reviewed MCP proposals.  Replay is pure;
//! the caller commits all affected records under the proposal's writer lock.
use crate::{
    Build, Result,
    drafts::{Catalog, Workspace},
    gem_picker, rolls,
};
use loadout::{Compatibility, Slot};
use serde_json::Value;
use std::path::Path;

pub const OPS: &[&str] = &[
    "equip",
    "clear_equipment",
    "equip_crafted",
    "set_item_sockets",
    "set_unique_roll",
    "set_snapshot_roll",
    "set_level",
    "set_gem",
    "set_gem_level",
    "set_support",
    "set_linked_skill",
    "bind_spectre",
    "set_reservation",
    "set_granted_support",
    "set_granted_count",
    "set_item_grant_rank",
    "set_companion_plan",
    "clear_companion_plan",
    "set_item_grant_support",
];
fn text(v: &Value) -> Result<&str> {
    v.as_str()
        .filter(|s| !s.is_empty() && s.len() <= 512 && !s.chars().any(char::is_control))
        .ok_or_else(|| "Expected a bounded exact identifier.".into())
}
fn optional_text(v: &Value) -> Result<Option<&str>> {
    if v.is_null() {
        Ok(None)
    } else {
        text(v).map(Some)
    }
}
fn integer(v: &Value, min: u64, max: u64) -> Result<u64> {
    v.as_u64()
        .filter(|n| (min..=max).contains(n))
        .ok_or_else(|| format!("Expected integer in {min}..={max}.").into())
}
fn slot(v: &Value) -> Result<Slot> {
    let key = text(v)?;
    Slot::ALL
        .into_iter()
        .find(|s| s.key() == key)
        .ok_or_else(|| "Unknown equipment slot.".into())
}
fn require(v: &Value, key: &str) -> Result<()> {
    if v.get(key).is_none() {
        Err(format!("Missing field {key}.").into())
    } else {
        Ok(())
    }
}
pub fn is_operation(v: &Value) -> bool {
    v["op"].as_str().is_some_and(|s| OPS.contains(&s))
}
fn gear_op(name: &str) -> bool {
    matches!(
        name,
        "equip"
            | "clear_equipment"
            | "equip_crafted"
            | "set_item_sockets"
            | "set_unique_roll"
            | "set_snapshot_roll"
            | "set_level"
    )
}
pub fn parse(v: &Value) -> Result<Value> {
    let name = text(&v["op"])?;
    let fields: &[&str] = match name {
        "equip" => &["slot", "item_id"],
        "clear_equipment" => &["slot"],
        "equip_crafted" => &["slot", "document"],
        "set_item_sockets" => &["slot", "sockets"],
        "set_unique_roll" => &["slot", "variant", "modifier", "value"],
        "set_snapshot_roll" => &["slot", "modifier", "field", "value"],
        "set_level" => &["level"],
        "set_gem" => &["group", "gem_id", "level"],
        "set_gem_level" => &["group", "level"],
        "set_support" => &["group", "socket", "support_id"],
        "set_linked_skill" => &["group", "socket", "gem_id", "level"],
        "bind_spectre" => &["monster_id"],
        "set_reservation" | "set_granted_count" => &["gem_id", "count"],
        "set_granted_support" => &["gem_id", "socket", "support_id"],
        "set_item_grant_rank" => &["slot", "item_id", "gem_id", "rank"],
        "set_companion_plan" => &["plan"],
        "clear_companion_plan" => &["gem_id"],
        "set_item_grant_support" => &["slot", "item_id", "gem_id", "socket", "support_id"],
        _ => return Err("Unknown editor operation.".into()),
    };
    for key in v.as_object().ok_or("Expected operation object.")?.keys() {
        if !fields.contains(&key.as_str())
            && !matches!(key.as_str(), "op" | "source" | "weapon_set")
        {
            return Err(format!("Unknown field {key} on {name}.").into());
        }
    }
    if let Some(s) = v.get("source")
        && !matches!(s.as_str(), Some("planned" | "in_game"))
    {
        return Err("source must be planned or in_game.".into());
    }
    if let Some(s) = v.get("weapon_set") {
        integer(s, 1, 2)?;
    }
    if matches!(name, "set_companion_plan" | "clear_companion_plan") {
        if v["source"] != "planned" || v.get("weapon_set").is_some() {
            return Err("A separate companion plan is shared across player weapon sets; select planned source only.".into());
        }
        if name == "set_companion_plan" {
            crate::drafts::equipped_companion::Plan::decode(&v["plan"])?;
        } else {
            text(&v["gem_id"])?;
        }
        return Ok(v.clone());
    }
    if matches!(name, "set_item_grant_rank" | "set_item_grant_support") {
        if v["source"] != "planned" {
            return Err("Item grant edits require planned source.".into());
        }
        slot(&v["slot"])?;
        text(&v["item_id"])?;
        text(&v["gem_id"])?;
        integer(&v["weapon_set"], 1, 2)?;
        if name == "set_item_grant_rank" {
            require(v, "rank")?;
            if !v["rank"].is_null() {
                integer(&v["rank"], 1, 40)?;
            }
        } else {
            integer(&v["socket"], 0, (loadout::MAX_LINKS_PER_GROUP - 1) as u64)?;
            require(v, "support_id")?;
            optional_text(&v["support_id"])?;
        }
    } else if gear_op(name) {
        if name != "set_level" && (name != "clear_equipment" || !v["slot"].is_null()) {
            slot(&v["slot"])?;
        }
        match name {
            "equip" => {
                text(&v["item_id"])?;
            }
            "set_level" => {
                integer(&v["level"], 1, 100)?;
            }
            "equip_crafted" => {
                if !v["document"].is_object() {
                    return Err("Expected native portable crafted item object.".into());
                }
            }
            "set_item_sockets" => {
                require(v, "sockets")?;
                if !v["sockets"].is_null() {
                    for entry in v["sockets"]
                        .as_array()
                        .filter(|a| a.len() <= 10)
                        .ok_or("Expected at most 10 socket states or null.")?
                    {
                        sockets::Socket::from_json(entry)?;
                    }
                }
            }
            "set_snapshot_roll" => {
                integer(&v["field"], 0, 16)?;
                text(&v["modifier"])?;
                v["value"].as_i64().ok_or("Exact integer roll required.")?;
            }
            "set_unique_roll" => {
                integer(&v["variant"], 0, u64::MAX)?;
                text(&v["modifier"])?;
                require(v, "value")?;
                if !v["value"].is_null() && !v["value"].is_i64() {
                    return Err("Roll must be a signed integer or null.".into());
                }
            }
            _ => {}
        }
    } else {
        if matches!(
            name,
            "set_gem" | "set_gem_level" | "set_support" | "set_linked_skill"
        ) {
            integer(&v["group"], 0, 63)?;
        }
        if matches!(
            name,
            "set_support" | "set_linked_skill" | "set_granted_support"
        ) {
            integer(&v["socket"], 0, 9)?;
        }
        if matches!(name, "set_gem" | "set_linked_skill") {
            require(v, "gem_id")?;
            if optional_text(&v["gem_id"])?.is_some() && !v["level"].is_null() {
                integer(&v["level"], 1, 20)?;
            }
        }
        if name == "set_gem_level" {
            require(v, "level")?;
            if !v["level"].is_null() {
                integer(&v["level"], 1, 20)?;
            }
        }
        if matches!(name, "set_support" | "set_granted_support") {
            require(v, "support_id")?;
            optional_text(&v["support_id"])?;
        }
        if name == "bind_spectre" {
            require(v, "monster_id")?;
            optional_text(&v["monster_id"])?;
        }
        if matches!(name, "set_reservation" | "set_granted_count") {
            text(&v["gem_id"])?;
            require(v, "count")?;
            if !v["count"].is_null() {
                integer(&v["count"], 0, u16::MAX as u64)?;
            }
            integer(&v["weapon_set"], 1, 2)?;
        }
        // Planned gem groups are shared, not separate weapon-set skill boards.
        if v.get("weapon_set").is_some() && !matches!(name, "set_reservation" | "set_granted_count")
        {
            return Err(
                "This planned gem operation is shared across weapon sets; no weapon_set accepted."
                    .into(),
            );
        }
    }
    if matches!(name, "set_granted_support" | "set_granted_count") {
        text(&v["gem_id"])?;
        if v["source"] != "planned"
            || (name == "set_granted_count" && v["gem_id"] != crate::drafts::hound_grant::HOUND_GEM)
        {
            return Err("Select the exact planned class grant; only the Hound has the verified editable roster count.".into());
        }
    }
    Ok(v.clone())
}

/// The same editor as GTK for drafts, and the same two nested equipment
/// workspaces for native snapshots. Never write into a hidden legacy draft.
pub fn replay(
    op: &Value,
    build: &Build,
    workspace: &mut Workspace,
    payload: &mut Option<Value>,
    release: &Path,
    route: &passives::RouteState,
) -> Result<()> {
    let op = parse(op)?;
    if build.is_reference() {
        return Err(
            "Imported reference is read-only. Create an editable native copy first.".into(),
        );
    }
    let name = op["op"].as_str().ok_or("Missing operation.")?;
    let cat = Catalog::new(release);
    let source = op["source"].as_str().unwrap_or("planned");
    if build.snapshot && op.get("source").is_none() {
        return Err("Snapshot edits require explicit source: planned or in_game.".into());
    }
    if matches!(name, "set_companion_plan" | "clear_companion_plan") {
        if build.snapshot || source != "planned" {
            return Err(
                "Separate companion editing requires an editable native planned draft.".into(),
            );
        }
        if name == "clear_companion_plan" {
            if !workspace.clear_companion_plan(text(&op["gem_id"])?) {
                return Err("No recorded plan for this exact companion.".into());
            }
            return Ok(());
        }
        let tree = catalog::tree_for(release, &build.class, Some(&build.ascendancy))?;
        let owner = text(&op["plan"]["owner"])?;
        let grant = crate::drafts::equipped_companion::Grant::checked(
            &tree,
            &build.class,
            &build.ascendancy,
            route,
            &cat,
            owner,
        )
        .ok_or("Allocate the exact verified companion grant first.")?;
        return workspace.set_companion_plan(&grant, &op["plan"], &cat);
    }
    if matches!(name, "set_item_grant_rank" | "set_item_grant_support") {
        if build.snapshot || source != "planned" {
            return Err(
                "Item-granted rank/link editing requires an editable native planned draft.".into(),
            );
        }
        let set = op["weapon_set"].as_u64().unwrap() as u8;
        let slot = slot(&op["slot"])?;
        let saved = workspace.weapon_view;
        let mut next = workspace.clone();
        next.weapon_view = set;
        let owner = next
            .item_grant_views(set, &cat)
            .into_iter()
            .find(|r| {
                r.owner.slot == slot
                    && r.owner.item_id == op["item_id"]
                    && r.owner.skill_id == op["gem_id"]
            })
            .ok_or("Exact item grant not present in the selected weapon set.")?
            .owner;
        if name == "set_item_grant_rank" {
            next.record_item_grant_rank(&owner, op["rank"].as_u64().map(|n| n as u8), &cat)?;
        } else {
            next.set_item_grant_support(
                &owner,
                op["socket"].as_u64().unwrap() as usize,
                optional_text(&op["support_id"])?,
                &cat,
            )?;
        }
        next.weapon_view = saved;
        *workspace = next;
        return Ok(());
    }
    if matches!(name, "set_granted_support" | "set_granted_count") {
        if build.snapshot || !matches!(source, "planned") {
            return Err("Use a native editable draft for class-grant links and roster.".into());
        }
        let tree = catalog::tree_for(release, &build.class, Some(&build.ascendancy))?;
        if name == "set_granted_support" && op["gem_id"] != crate::drafts::hound_grant::HOUND_GEM {
            let proof = crate::drafts::granted_command::GrantedCommand::checked(
                &tree,
                &build.class,
                &build.ascendancy,
                route,
                &cat,
                text(&op["gem_id"])?,
            )
            .ok_or("Allocate the exact command and its owning class grant first.")?;
            return proof.set_support(
                workspace,
                op["socket"].as_u64().unwrap() as usize,
                optional_text(&op["support_id"])?,
                &cat,
            );
        }
        let grant = crate::drafts::hound_grant::HoundGrant::checked(
            &tree,
            &build.class,
            &build.ascendancy,
            route,
            &cat,
        )
        .ok_or("Allocate the exact class grant first.")?;
        if name == "set_granted_support" {
            return workspace.set_hound_support(
                grant,
                op["socket"].as_u64().unwrap() as usize,
                optional_text(&op["support_id"])?,
                &cat,
            );
        }
        return workspace.record_hound_count(
            grant,
            op["weapon_set"].as_u64().unwrap() as u8,
            op["count"].as_u64().map(|n| n as u16),
            &cat,
        );
    }
    if name == "set_snapshot_roll" {
        if !build.snapshot || build.id == 0 || source != "planned" || op["weapon_set"] != 1 {
            return Err("Exact snapshot roll editing requires a copied native planned snapshot and weapon_set 1.".into());
        }
        let slot = slot(&op["slot"])?;
        let key = crate::reference_equipment::armory_slot(slot);
        let raw = payload.as_mut().ok_or("Missing snapshot payload.")?;
        let mut projected = raw.clone();
        crate::reference_equipment::project_planned(release, &mut projected, workspace);
        let row = crate::reference_equipment::planned(&projected)[key].clone();
        let original = crate::reference_equipment::planned(raw)[key].clone();
        if row["id"] != original["id"]
            || row["craft_exact"].is_boolean()
            || row["checked_unique_rolls"].is_array()
        {
            return Err("This slot is replaced by the current equipment overlay; edit its exact crafted item or current unique rolls instead.".into());
        }
        *raw = rolls::change(
            raw,
            key,
            text(&op["modifier"])?,
            op["field"].as_u64().ok_or("Missing roll field.")? as usize,
            op["value"].as_i64().ok_or("Missing roll.")?,
        )?;
        return Ok(());
    }
    if gear_op(name) {
        let set = op["weapon_set"].as_u64().unwrap_or(1) as u8;
        if (build.snapshot || source == "in_game")
            && name != "set_level"
            && op.get("weapon_set").is_none()
        {
            return Err("Equipment edits require explicit weapon_set 1 or 2.".into());
        }
        let model = build.model(calc::planned());
        let scope = if source == "in_game" {
            Some(1)
        } else if build.snapshot {
            Some(0)
        } else {
            None
        };
        let w = if let Some(index) = scope {
            workspace.equipment_edits[index]
                .get_or_insert_with(|| {
                    Box::new(if index == 0 {
                        crate::reference_equipment::planned_seed(release, &model)
                    } else if build.id == 0 && build.snapshot {
                        {
                            let capture: Value = serde_json::from_str(include_str!(
                                "../../../assets/preview/in-game-equipment.json"
                            ))
                            .expect("pinned capture");
                            let rows =
                                crate::reference_equipment::capture_sets(release, &capture, &model);
                            crate::reference_equipment::seed(
                                release,
                                &rows,
                                capture["sheet"]["stats"]["level"]
                                    .as_u64()
                                    .and_then(|n| n.try_into().ok()),
                            )
                        }
                    } else {
                        Workspace::default()
                    })
                })
                .as_mut()
        } else {
            workspace
        };
        let old_view = w.weapon_view;
        w.weapon_view = set;
        let outcome = match name {
            "equip" => w
                .equip_base(slot(&op["slot"])?, Some(text(&op["item_id"])?), &cat)
                .map_err(|e| format!("Item does not fit slot: {e}").into()),
            "clear_equipment" => {
                if let Some(s) = optional_text(&op["slot"])? {
                    w.equip_base(slot(&Value::String(s.into()))?, None, &cat)?;
                } else {
                    for s in Slot::ALL {
                        w.equip_base(s, None, &cat)?;
                    }
                }
                Ok(())
            }
            "set_level" => {
                w.level = Some(integer(&op["level"], 1, 100)? as u8);
                Ok(())
            }
            "equip_crafted" => w.equip_craft(slot(&op["slot"])?, &op["document"], &cat),
            "set_item_sockets" => {
                let states = op["sockets"]
                    .as_array()
                    .map(|a| {
                        a.iter()
                            .map(sockets::Socket::from_json)
                            .collect::<std::result::Result<Vec<_>, _>>()
                    })
                    .transpose()?;
                w.set_item_sockets(slot(&op["slot"])?, states, &cat)
            }
            "set_unique_roll" => w.set_unique_roll(
                slot(&op["slot"])?,
                op["variant"].as_u64().ok_or("Missing variant.")?,
                text(&op["modifier"])?,
                op["value"].as_i64(),
                &cat,
            ),
            _ => Err("Unknown gear operation.".into()),
        };
        w.weapon_view = old_view;
        return outcome;
    }
    if source != "planned" {
        return Err("In-game skill records require a verified capture-specific editing scope; planned edits cannot change them.".into());
    }
    let group = op["group"].as_u64().unwrap_or(0) as usize;
    let socket = op["socket"].as_u64().unwrap_or(0) as usize;
    let level = op["level"].as_u64().map(|v| v as u8);
    if build.snapshot {
        let raw = payload.as_mut().ok_or("Snapshot payload is unavailable.")?;
        let mut model = raw.clone();
        gem_picker::project(&mut model);
        let current = &model["gems"][group];
        let (target, id, level) = match name {
            "set_gem" => {
                let id = text(&op["gem_id"])?;
                (
                    gem_picker::Target {
                        group,
                        socket: None,
                    },
                    Some(id),
                    level
                        .or_else(|| gem_picker::planned_minimum(id))
                        .ok_or("Explicit base gem level required.")?,
                )
            }
            "set_gem_level" => (
                gem_picker::Target {
                    group,
                    socket: None,
                },
                Some(text(&current["id"])?),
                level.ok_or("A snapshot gem level cannot be cleared.")?,
            ),
            "set_support" => (
                gem_picker::Target {
                    group,
                    socket: Some(socket),
                },
                optional_text(&op["support_id"])?,
                1,
            ),
            "set_linked_skill" => (
                gem_picker::Target {
                    group,
                    socket: Some(socket),
                },
                optional_text(&op["gem_id"])?,
                level.unwrap_or(1),
            ),
            _ => {
                return Err(
                    "This operation is not supported by the native snapshot skill editor.".into(),
                );
            }
        };
        rolls::validate(raw)?;
        gem_picker::apply(raw, target, id, level)?;
        rolls::validate(raw)?;
        return Ok(());
    }
    let w = workspace;
    if matches!(
        name,
        "set_gem" | "set_gem_level" | "set_support" | "set_linked_skill"
    ) && w.loadout.groups().get(group).is_some_and(|g| {
        crate::drafts::hound_grant::is_hound(g.gem())
            || crate::drafts::granted_command::is_grant(g.gem(), &cat)
    }) {
        return Err("Use the allocated class-grant editor for this group.".into());
    }
    match name {
        "set_gem" => {
            if let Some(id) = optional_text(&op["gem_id"])? {
                w.place_skill(group, id, &cat)?;
                if let Some(l) = level {
                    w.set_planned_gem_level(group, Some(l), &cat)?;
                }
            } else {
                w.remove_skill(group, &cat)?;
            }
        }
        "set_gem_level" => w.set_planned_gem_level(group, level, &cat)?,
        "set_support" => {
            let links = w
                .loadout
                .groups()
                .get(group)
                .ok_or("Unknown skill group.")?
                .supports();
            let id = optional_text(&op["support_id"])?;
            if let Some(id) = id {
                let next = if socket == links.len() {
                    w.loadout.add_support(group, id, &cat)?
                } else {
                    w.loadout.replace_support(group, socket, id, &cat)?
                };
                if next.validate(&cat)?.iter().any(|d| {
                    d.group == group
                        && d.support == id
                        && d.compatibility != Compatibility::Verified
                }) {
                    return Err("Support compatibility is not verified for this skill.".into());
                }
                w.loadout = next;
            } else {
                let prior = links.get(socket).ok_or("Unknown support socket.")?;
                w.loadout = w.loadout.remove_support(group, prior, &cat)?;
            }
        }
        "set_linked_skill" => {
            if let Some(id) = optional_text(&op["gem_id"])? {
                w.loadout = w.loadout.set_linked_skill(
                    group,
                    socket,
                    id,
                    level
                        .or_else(|| cat.planned_gem_minimum(id))
                        .ok_or("Explicit linked gem level required.")?,
                    &cat,
                )?;
            } else {
                w.loadout = w.loadout.remove_linked_skill(group, socket, &cat)?;
            }
        }
        "bind_spectre" => w.set_bound_spectre(optional_text(&op["monster_id"])?)?,
        "set_reservation" => w.record_reservation(
            op["weapon_set"].as_u64().ok_or("Missing weapon set.")? as u8,
            text(&op["gem_id"])?,
            op["count"].as_u64().map(|v| v as u16),
            &cat,
        )?,
        _ => return Err("Unknown skill operation.".into()),
    }
    Ok(())
}
