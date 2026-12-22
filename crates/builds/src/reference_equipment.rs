//! Shared reference equipment projection used by desktop and MCP.
use crate::drafts::{Catalog, Workspace};
use loadout::Slot;
use serde_json::{Value, json};
use std::{collections::BTreeMap, path::Path};
fn text<'a>(v: &'a Value, k: &str) -> &'a str {
    v[k].as_str().unwrap_or("")
}
fn weapon(slot: Slot) -> bool {
    matches!(slot, Slot::MainHand | Slot::OffHand)
}
pub fn armory_slot(slot: Slot) -> &'static str {
    match slot {
        Slot::MainHand => "main",
        Slot::OffHand => "off",
        Slot::Helmet => "head",
        Slot::Body => "body",
        Slot::Gloves => "gloves",
        Slot::Boots => "boots",
        Slot::Belt => "belt",
        Slot::Amulet => "amulet",
        Slot::RingLeft => "ring1",
        Slot::RingRight => "ring2",
        Slot::LifeFlask => "life",
        Slot::ManaFlask => "mana",
        Slot::Charm1 => "charm1",
        Slot::Charm2 => "charm2",
        Slot::Charm3 => "charm3",
    }
}
pub fn planned(model: &Value) -> Value {
    let mut slots = serde_json::Map::new();
    for i in model["items"].as_array().into_iter().flatten() {
        if let Some(s) = i["slot"].as_str() {
            let mut item = i.clone();
            if let Some(record) = crate::socket_projection::slot_record(model, s)
                && record["item"] == i["id"]
            {
                let ids = crate::socket_projection::socket_states(&record)
                    .into_iter()
                    .map(|s| match s {
                        sockets::Socket::Unknown => Some("unknown".to_owned()),
                        sockets::Socket::Empty => None,
                        sockets::Socket::Filled(id) => Some(id),
                    })
                    .collect::<Vec<_>>();
                item["applied_sockets"] = json!(ids);
                if model["_checked_socket_effect_projection"].is_string() {
                    item["_checked_socket_modifier_lines"] = json!(true);
                }
                if let [Some(id)] = ids.as_slice() {
                    item["applied_socket"] = json!(id);
                }
            }
            slots.insert(s.to_owned(), item);
        }
    }
    Value::Object(slots)
}
pub fn captured_slots<'a>(c: &'a Value, active: &str) -> BTreeMap<&'a str, &'a Value> {
    if let Some(rows) = c["_equipment_capture_sets"][usize::from(active == "II")].as_object() {
        return rows
            .iter()
            .map(|(key, item)| (key.as_str(), item))
            .collect();
    }
    let set = c["current"]["weaponSet"].as_str().unwrap_or("I");
    let current = (active == set).then_some(&c["current"]);
    let mut selected = BTreeMap::new();
    for (key, value) in c["slots"].as_object().into_iter().flatten() {
        if value["weaponSet"].as_str().is_none_or(|tag| tag == active)
            && !current
                .and_then(|m| m["omittedSlots"].as_array())
                .is_some_and(|x| x.iter().any(|k| k.as_str() == Some(key.as_str())))
        {
            selected.insert(key.as_str(), value);
        }
    }
    if let Some(m) = current {
        selected.extend(
            m["slots"]
                .as_object()
                .into_iter()
                .flatten()
                .map(|(key, value)| (key.as_str(), value)),
        );
    }
    selected
}

pub fn capture_set(source: &Value, plan: &Value, set: &str) -> Value {
    let mut slots = serde_json::Map::new();
    for (slot, i) in captured_slots(source, set) {
        let mut item = i.clone();
        let latest = source["current"]["weaponSet"].as_str() == Some(set)
            && source["current"]["slots"].get(slot).is_some();
        let provenance = if latest {
            "Current Set I capture"
        } else {
            "Earlier recorded gear"
        };
        item["captured_kind"] = json!(provenance);
        // Same exact unique or an independently recorded exact base name only.
        let name = text(i, "baseName");
        let record = &plan[slot];
        if (!name.is_empty() && name == text(record, "name"))
            || (!text(i, "name").is_empty() && text(i, "name") == text(record, "name"))
        {
            item["art"] = record["art"].clone();
            if item["category"].is_null() && record["category"].is_string() {
                item["category"] = record["category"].clone();
            }
        }
        slots.insert(slot.to_owned(), item);
    }
    Value::Object(slots)
}

pub fn relative_path(binding: &str) -> Option<&str> {
    let s = binding.strip_prefix("assets/")?;
    let (scope, file) = s.split_once('/')?;
    if !matches!(scope, "poe2-gear" | "poe2-gems" | "poe2-codex") {
        return None;
    }
    let id = file.strip_suffix(".webp")?;
    (matches!(id.len(), 19 | 20)
        && id
            .bytes()
            .all(|b| b.is_ascii_digit() || matches!(b, b'a'..=b'f')))
    .then_some(s)
}
pub fn captured_gear(release: &Path, source: &Value, plan: &Value, set: &str) -> Value {
    let mut gear = capture_set(source, plan, set);
    if let Some(items) = gear.as_object_mut() {
        let equip_catalog = Catalog::new(release);
        for (slot, item) in items.iter_mut() {
            let (module, exact) = if item["rarity"] == "Unique" {
                (catalog::Module::Uniques, text(item, "name"))
            } else {
                (catalog::Module::Bases, text(item, "baseName"))
            };
            let id = text(item, "id").to_owned();
            let row = if !id.is_empty()
                && id.starts_with("Metadata/Items/")
                && module == catalog::Module::Bases
            {
                catalog::exact(release, module, &id)
                    .ok()
                    .flatten()
                    .filter(|r| exact.is_empty() || r.name == exact)
            } else if !exact.is_empty() {
                catalog::search(release, module, exact)
                    .ok()
                    .and_then(|entries| {
                        let mut candidates = entries.into_iter().filter(|e| e.name == exact);
                        candidates.next().filter(|_| candidates.next().is_none())
                    })
            } else {
                None
            };
            if let Some(row) = row {
                if item["id"].is_null() {
                    item["id"] = serde_json::json!(&row.id);
                }
                if slot == "amulet"
                    && module == catalog::Module::Uniques
                    && row.id == calc::draft_sheet::IGNIFERIS_ID
                    && (id.is_empty() || id == row.id)
                {
                    item["slot"] = serde_json::json!(slot);
                    item["id"] = serde_json::json!(row.id);
                    equip_catalog.annotate_igniferis(item);
                }
                // Add only catalog identity to the presentation. Recorded
                // properties, quality, rolls, and socket evidence never change.
                if module == catalog::Module::Bases {
                    if text(item, "baseName").is_empty() {
                        item["baseName"] = serde_json::json!(row.name);
                    }
                    if text(item, "category").is_empty() {
                        item["category"] = serde_json::json!(row.category);
                    }
                }
                if !item["art"].is_string()
                    && !item["catalog_art"].is_string()
                    && let Ok(v) = serde_json::from_str::<Value>(&row.detail)
                    && let Some(binding) = v["art"].as_str()
                    && relative_path(binding).is_some()
                {
                    item["catalog_art"] = serde_json::json!(binding);
                }
            }
        }
    }
    gear
}

/// Exact seed used by the native equipment editor.
pub fn seed(release: &Path, rows: &[Value; 2], level: Option<u8>) -> Workspace {
    let c = Catalog::new(release);
    let mut seed = Workspace {
        level: level.filter(|n| (1..=100).contains(n)),
        ..Default::default()
    };
    for (i, data) in rows.iter().enumerate() {
        seed.weapon_view = i as u8 + 1;
        for slot in Slot::ALL {
            if i == 1 && !weapon(slot) {
                continue;
            }
            let row = &data[armory_slot(slot)];
            let Some(id) = row["id"].as_str() else {
                continue;
            };
            if seed.equip_base(slot, Some(id), &c).is_err() {
                continue;
            }
            let sockets = row["sockets"]
                .as_array()
                .and_then(|rows| {
                    rows.iter()
                        .map(|v| sockets::Socket::from_json(v).ok())
                        .collect::<Option<Vec<_>>>()
                })
                .or_else(|| {
                    row["applied_sockets"].as_array().map(|rows| {
                        rows.iter()
                            .map(|v| match v.as_str() {
                                Some("unknown") => sockets::Socket::Unknown,
                                Some(id) => sockets::Socket::Filled(id.into()),
                                None => sockets::Socket::Empty,
                            })
                            .collect()
                    })
                });
            if sockets.is_some() {
                // Unsupported historical socket evidence stays on the original card.
                let _ = seed.set_item_sockets(slot, sockets, &c);
            }
        }
    }
    seed.weapon_view = 1;

    seed
}
/// Preserve immutable tooltip/roll evidence for untouched slot data.
pub fn items(
    release: &Path,
    rows: &[Value; 2],
    seed: &Workspace,
    current: &Workspace,
    set: u8,
) -> Value {
    if current == seed {
        return rows[usize::from(set - 1)].clone();
    }
    let base = planned(&serde_json::json!({"items":seed.items_for_set(release,set)}));
    let edited = planned(&serde_json::json!({"items":current.items_for_set(release,set)}));
    let mut out = rows[usize::from(set - 1)].clone();
    for slot in Slot::ALL {
        let k = armory_slot(slot);
        if base[k] == edited[k] {
            continue;
        }
        if edited[k].is_null() {
            if let Some(rows) = out.as_object_mut() {
                rows.remove(k);
            }
        } else if out[k].is_object()
            && base[k]["id"] == edited[k]["id"]
            && out[k]["id"] == edited[k]["id"]
            && !edited[k]["craft_exact"].is_boolean()
            && !edited[k]["checked_unique_rolls"].is_array()
        {
            // Socket-only edits keep the original tooltip and affixes.
            let Some(row) = out[k].as_object_mut() else {
                continue;
            };
            for field in [
                "sockets",
                "socket_details",
                "socket_stats",
                "socket_notes",
                "applied_sockets",
                "applied_socket",
            ] {
                if let Some(value) = edited[k].get(field) {
                    row.insert(field.into(), value.clone());
                } else {
                    row.remove(field);
                }
            }
        } else {
            out[k] = edited[k].clone();
        }
    }
    out
}
pub fn planned_sets(plan: &Value) -> [Value; 2] {
    let first = planned(plan);
    let mut second = first.clone();
    if let Some(items) = second.as_object_mut() {
        items.remove("main");
        items.remove("off");
    }
    [first, second]
}
pub fn planned_seed(release: &Path, plan: &Value) -> Workspace {
    seed(
        release,
        &planned_sets(plan),
        plan["level"].as_u64().and_then(|n| n.try_into().ok()),
    )
}
pub fn capture_sets(release: &Path, source: &Value, plan: &Value) -> [Value; 2] {
    let mut sets = ["I", "II"].map(|set| captured_gear(release, source, &planned(plan), set));
    let recorded = usize::from(source["current"]["weaponSet"] == "II");
    let other = 1 - recorded;
    for slot in Slot::ALL.into_iter().filter(|s| !weapon(*s)) {
        let k = armory_slot(slot);
        if sets[recorded][k].is_object() {
            sets[other][k] = sets[recorded][k].clone();
        } else if let Some(items) = sets[other].as_object_mut() {
            items.remove(k);
        }
    }
    sets
}
pub fn project_planned(release: &Path, model: &mut Value, workspace: &Workspace) {
    let Some(current) = workspace.equipment_edits[0].as_deref() else {
        return;
    };
    let rows = planned_sets(model);
    let seed = planned_seed(release, model);
    if current.level != seed.level {
        model["level"] = json!(current.level);
    }
    let first = items(release, &rows, &seed, current, 1);
    let second = items(release, &rows, &seed, current, 2);
    crate::socket_projection::retain_placements(model, |p| {
        p["slot"].as_str().is_some_and(|k| {
            first[k]["id"] == rows[0][k]["id"]
                && first[k]["sockets"] == rows[0][k]["sockets"]
                && first[k]["applied_sockets"] == rows[0][k]["applied_sockets"]
        })
    });
    let mut order = model["items"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|row| row["slot"].as_str().map(str::to_owned))
        .collect::<Vec<_>>();
    for key in first.as_object().into_iter().flat_map(|rows| rows.keys()) {
        if !order.contains(key) {
            order.push(key.clone());
        }
    }
    model["items"] = Value::Array(
        order
            .into_iter()
            .filter_map(|slot| {
                let mut row = first.get(&slot)?.clone();
                row["slot"] = json!(slot);
                Some(row)
            })
            .collect(),
    );
    model["_equipment_plan_set_ii"] = second;
}
