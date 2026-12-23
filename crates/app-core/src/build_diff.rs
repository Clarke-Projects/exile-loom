//! Recorded build changes, not simulated damage or synthesized item rolls.
use builds::{
    Build, Store,
    drafts::{Catalog, Workspace},
};
use passives::weapon_sets::{Scope, WeaponRoutes};
use serde_json::Value;
use std::{
    collections::{BTreeMap, BTreeSet},
    path::Path,
};

type Rows = BTreeMap<String, Record>;

#[derive(Debug, Default)]
struct Record {
    label: String,
    fields: BTreeMap<String, String>,
}

impl Record {
    fn new(label: impl Into<String>) -> Self {
        Self {
            label: label.into(),
            fields: BTreeMap::new(),
        }
    }

    fn set(&mut self, field: impl Into<String>, value: impl Into<String>) {
        self.fields.insert(field.into(), value.into());
    }

    fn saved(&mut self, field: impl Into<String>, value: &Value) {
        match value {
            Value::Null => {}
            Value::String(s) => self.set(field, s),
            Value::Array(values) if values.iter().all(Value::is_string) => self.set(
                field,
                values
                    .iter()
                    .filter_map(Value::as_str)
                    .collect::<Vec<_>>()
                    .join("\n"),
            ),
            _ => self.set(field, value.to_string()),
        }
    }
}

#[derive(Debug, PartialEq, Eq)]
pub struct Change {
    pub row: String,
    pub field: String,
    pub before: String,
    pub after: String,
}

#[derive(Debug, PartialEq, Eq)]
pub struct Section {
    pub name: &'static str,
    pub unavailable: Vec<String>,
    pub changes: Vec<Change>,
}

fn delta(name: &'static str, from: Result<Rows, String>, to: Result<Rows, String>) -> Section {
    let mut section = Section {
        name,
        unavailable: Vec::new(),
        changes: Vec::new(),
    };
    let from = from.inspect_err(|e| section.unavailable.push(format!("From: {e}")));
    let to = to.inspect_err(|e| section.unavailable.push(format!("To: {e}")));
    let (Ok(from), Ok(to)) = (from, to) else {
        return section;
    };
    for key in from.keys().chain(to.keys()).collect::<BTreeSet<_>>() {
        let a = from.get(key);
        let b = to.get(key);
        let Some(row) = a.or(b) else { continue };
        let empty = BTreeMap::new();
        let af = a.map(|r| &r.fields).unwrap_or(&empty);
        let bf = b.map(|r| &r.fields).unwrap_or(&empty);
        for field in af.keys().chain(bf.keys()).collect::<BTreeSet<_>>() {
            if af.get(field) != bf.get(field) {
                let show = |entry: Option<&Record>, fields: &BTreeMap<String, String>| {
                    fields.get(field).cloned().unwrap_or_else(|| {
                        if entry.is_none() {
                            "Not present".into()
                        } else {
                            "Not recorded".into()
                        }
                    })
                };
                section.changes.push(Change {
                    row: row.label.clone(),
                    field: field.clone(),
                    before: show(a, af),
                    after: show(b, bf),
                });
            }
        }
    }
    section
}

const SLOTS: [(&str, &str); 15] = [
    ("main", "Main hand"),
    ("off", "Off hand"),
    ("head", "Helmet"),
    ("body", "Body armour"),
    ("gloves", "Gloves"),
    ("boots", "Boots"),
    ("belt", "Belt"),
    ("amulet", "Amulet"),
    ("ring1", "Left ring"),
    ("ring2", "Right ring"),
    ("life", "Life flask"),
    ("mana", "Mana flask"),
    ("charm1", "Charm 1"),
    ("charm2", "Charm 2"),
    ("charm3", "Charm 3"),
];

fn gear(rows: &[Value], second: bool) -> Rows {
    let mut result = Rows::new();
    for row in rows {
        let Some((index, &(slot, label))) = SLOTS
            .iter()
            .enumerate()
            .find(|(_, (slot, _))| row["slot"] == *slot)
        else {
            continue;
        };
        if second && !matches!(slot, "main" | "off") {
            continue;
        }
        let label = if second {
            format!("{label} · Set II")
        } else {
            label.into()
        };
        let mut record = Record::new(label);
        for (field, key) in [
            ("Item", "name"),
            ("Item ID", "id"),
            ("Rarity", "rarity"),
            ("Item level", "ilvl"),
            ("Recorded modifier lines", "lines"),
            ("Implicit modifier lines", "innate"),
            ("Exact crafting rolls", "craft_stats"),
            ("Sockets", "sockets"),
            ("Quality", "quality"),
        ] {
            record.saved(field, &row[key]);
        }
        if let Some(stats) = row["stats"].as_array() {
            // Keep the original typed stat ID and signed value independent of
            // the display modifier wording. One modifier may contain multiple
            // typed rows (including repeated IDs), so preserve their order.
            let exact = stats
                .iter()
                .map(|stat| match (stat[0].as_str(), stat[1].as_i64()) {
                    (Some(id), Some(value)) => format!("{id}: {value}"),
                    _ => stat.to_string(),
                })
                .collect::<Vec<_>>()
                .join("\n");
            record.set("Exact recorded stat values", exact);
        }
        if row["lines"].is_array()
            && row["stats"].is_null()
            && row["craft_stats"].is_null()
            && let Some(evidence) = row["evidence"].as_str()
        {
            record.set("Modifier evidence", evidence);
        }
        result.insert(format!("{}:{index:02}", u8::from(second)), record);
    }
    result
}

fn gem_fields(row: &Value, out: &mut Record, title: &str) {
    for (field, key) in [
        ("Name", "name"),
        ("ID", "id"),
        ("Level", "lv"),
        ("Quality", "quality"),
    ] {
        out.saved(format!("{title} · {field}"), &row[key]);
    }
}

fn gems(model: &Value, draft: Option<&Workspace>, catalog: &Catalog<'_>) -> Rows {
    let mut groups = Rows::new();
    if let Some(draft) = draft {
        fn entry(out: &mut Record, title: &str, id: &str, is_support: bool, catalog: &Catalog<'_>) {
            out.set(format!("{title} · ID"), id);
            if let Some(name) = catalog.gem_label(id, is_support) {
                out.set(format!("{title} · Name"), name);
            }
        }
        for (i, group) in draft.loadout.groups().iter().enumerate() {
            let mut r = Record::new(format!("Group {}", i + 1));
            entry(&mut r, "Main gem", group.gem(), false, catalog);
            if let Some(level) = group.level() {
                r.set("Main gem · Level", level.to_string());
            }
            for (j, id) in group.supports().iter().enumerate() {
                entry(&mut r, &format!("Support {}", j + 1), id, true, catalog);
            }
            for (j, link) in group.linked_skills().iter().enumerate() {
                let title = format!("Linked active skill {}", j + 1);
                entry(&mut r, &title, &link.gem, false, catalog);
                r.set(format!("{title} · Level"), link.level.to_string());
            }
            groups.insert(format!("{i:02}"), r);
        }
        if let Some(id) = draft.bound_spectre() {
            let mut r = Record::new("Bind Spectre");
            r.set("Bound Spectre ID", id);
            groups.insert("spectre".into(), r);
        }
    } else if let Some(rows) = model["gems"].as_array() {
        for (i, row) in rows.iter().enumerate() {
            let mut r = Record::new(format!("Group {}", i + 1));
            gem_fields(row, &mut r, "Main gem");
            let (mut support, mut child) = (0, 0);
            for link in row["links"].as_array().into_iter().flatten() {
                let is_support = link["id"]
                    .as_str()
                    .is_some_and(|id| catalog.support_detail(id).is_some());
                let title = if is_support {
                    support += 1;
                    format!("Support {support}")
                } else {
                    child += 1;
                    format!("Linked active skill {child}")
                };
                gem_fields(link, &mut r, &title);
            }
            groups.insert(format!("{i:02}"), r);
        }
    }
    groups
}

fn allocations(
    store: &Store,
    release: &Path,
    b: &Build,
    model: &Value,
    draft: Option<&Workspace>,
) -> Result<Rows, String> {
    if b.is_reference() && store.load_route(b.id).map_err(|e| e.to_string())?.is_none() {
        return Err("The imported route has no verified local allocation record.".into());
    }
    let (_, route) = store
        .passive_plan(b, release, model)
        .map_err(|e| e.to_string())?;
    let tree =
        catalog::tree_for(release, &b.class, Some(&b.ascendancy)).map_err(|e| e.to_string())?;
    let names = tree
        .nodes
        .iter()
        .map(|n| (n.id.as_str(), n.name.as_str()))
        .collect::<BTreeMap<_, _>>();
    let mut rows = Rows::new();
    let mut node = |id: &str, scope: &str, attr: Option<&passives::Attribute>| {
        let label = match names.get(id).filter(|n| !n.is_empty()) {
            Some(name) => format!("{name} (#{id})"),
            None => format!("Passive #{id}"),
        };
        let mut r = Record::new(label);
        r.set("Allocation", scope);
        if let Some(attr) = attr {
            r.set("Attribute choice", attr.name());
        }
        rows.insert(id.into(), r);
    };
    if let Some((draft, raw)) = draft.and_then(|d| d.weapon_scope.as_ref().map(|raw| (d, raw))) {
        let graph =
            builds::drafts::scoped_weapon_graph(release, &tree, &b.class, draft.jewels.as_ref())
                .map_err(|e| e.to_string())?;
        let scoped = WeaponRoutes::from_json(raw, &graph).map_err(|e| e.to_string())?;
        let attributes = draft.scope_attributes.as_ref().unwrap_or(&route.attributes);
        for (scope, label) in [
            (Scope::Shared, "Shared"),
            (Scope::Set1, "Weapon Set I"),
            (Scope::Set2, "Weapon Set II"),
        ] {
            for id in scoped.allocated(scope) {
                node(id, label, attributes.get(id));
            }
        }
    } else {
        for id in &route.allocated {
            node(id, "Shared", route.attributes.get(id));
        }
    }
    for id in &route.ascendancy {
        node(id, "Ascendancy", route.attributes.get(id));
    }
    Ok(rows)
}

fn campaign(store: &Store, id: i64) -> Result<Rows, String> {
    use calc::campaign::{State, evaluate};
    let (_, ledger) = store
        .load_campaign(id)
        .map_err(|e| e.to_string())?
        .ok_or("No comparable campaign ledger was recorded.")?;
    // Only the stored character ledger can supply a claim. Hub art, level
    // and additive totals are not independent claim evidence.
    let report = evaluate(&ledger).map_err(|e| e.to_string())?;
    Ok(report
        .rows
        .into_iter()
        .map(|reward| {
            let mut row = Record::new(reward.name);
            let state = match reward.state {
                State::Unknown => "Not recorded",
                State::Unclaimed => "Unclaimed",
                State::Claimed(choice) => {
                    row.set("Choice", reward.label.unwrap_or(choice));
                    row.set("Choice ID", choice);
                    "Claimed"
                }
            };
            row.set("Claim", state);
            (reward.id.to_owned(), row)
        })
        .collect())
}

struct Side {
    profile: Rows,
    equipment: Result<Rows, String>,
    alternate_weapons: Result<Rows, String>,
    skills: Result<Rows, String>,
    passives: Result<Rows, String>,
    campaign: Result<Rows, String>,
}

fn read(store: &Store, release: &Path, b: &Build) -> Side {
    let mut model = b.model(calc::planned());
    let workspace = store
        .load_workspace(b.id, release)
        .map(|w| w.map(|(_, d)| d))
        .map_err(|e| e.to_string());
    let mut profile = Record::new("Character");
    profile.set("Class", &b.class);
    if !b.ascendancy.is_empty() {
        profile.set("Ascendancy", &b.ascendancy);
    }
    let draft = workspace.as_ref().ok().and_then(Option::as_ref);
    if b.snapshot
        && !b.is_reference()
        && let Some(draft) = draft
    {
        builds::reference_equipment::project_planned(release, &mut model, draft);
    }
    if !b.snapshot
        && let Some(level) = draft.and_then(|d| d.level)
    {
        profile.set("Character level", level.to_string());
    } else {
        profile.saved("Character level", &model["level"]);
    }
    let mut out = Side {
        profile: Rows::from([("profile".into(),profile)]),
        equipment: Err("Imported equipment is reference evidence only; no comparable saved loadout was recorded.".into()),
        alternate_weapons: Err("No comparable Set II weapons were recorded.".into()),
        skills: Err("Imported gems are reference evidence only; no comparable saved groups were recorded.".into()),
        passives: allocations(store,release,b,&model,draft),
        campaign: campaign(store, b.id),
    };
    if b.is_reference() {
        return out;
    }
    if b.snapshot {
        if let Some(rows) = model["items"].as_array() {
            out.equipment = Ok(gear(rows, false));
        }
        if let Some(rows) = model["_equipment_plan_set_ii"].as_object() {
            out.alternate_weapons = Ok(gear(
                &rows
                    .iter()
                    .map(|(slot, item)| {
                        let mut item = item.clone();
                        item["slot"] = serde_json::json!(slot);
                        item
                    })
                    .collect::<Vec<_>>(),
                true,
            ));
        }
        if model["gems"].is_array() {
            out.skills = Ok(gems(&model, None, &Catalog::new(release)));
        }
    } else {
        match workspace {
            Ok(draft) => {
                let draft = draft.unwrap_or_default();
                out.equipment = Ok(gear(&draft.items_for_set(release, 1), false));
                out.alternate_weapons = Ok(gear(&draft.items_for_set(release, 2), true));
                out.skills = Ok(gems(&model, Some(&draft), &Catalog::new(release)));
            }
            Err(e) => {
                out.equipment = Err(e.clone());
                out.alternate_weapons = Err(e.clone());
                out.skills = Err(e.clone());
                out.passives = Err(format!("Could not verify weapon-set scopes: {e}"));
            }
        }
    }
    out
}

/// Compare two canonical equipment slot maps with the existing native diff vocabulary.
pub fn compare_recorded_gear(before: &Value, after: &Value) -> Section {
    let rows = |items: &Value| {
        items
            .as_object()
            .into_iter()
            .flatten()
            .map(|(slot, item)| {
                let mut item = item.clone();
                item["slot"] = serde_json::json!(slot);
                item
            })
            .collect::<Vec<_>>()
    };
    delta(
        "Selected equipment",
        Ok(gear(&rows(before), false)),
        Ok(gear(&rows(after), false)),
    )
}

/// Compare two already-pinned planned workspaces in the same weapon scope,
/// preserving shared slots, actual item data, and the native diff vocabulary.
pub fn compare_workspace_gear(
    before: &Workspace,
    after: &Workspace,
    release: &Path,
    set: calc::skill_system::ActiveWeaponSet,
) -> Section {
    use calc::skill_system::ActiveWeaponSet::{I, II};
    let (index, label) = match set {
        I => (1, "Planned equipment · Set I"),
        II => (2, "Planned equipment · Set II"),
    };
    delta(
        label,
        Ok(gear(&before.items_for_set(release, index), false)),
        Ok(gear(&after.items_for_set(release, index), false)),
    )
}

/// Selections must be explicit and distinct. Never changes the active build
/// or persists anything. The full report is a comparison of planned inputs.
pub fn compare(
    store: &Store,
    release: &Path,
    selections: [i64; 2],
) -> Result<Vec<Section>, String> {
    if selections[0] == selections[1] {
        return Err("Choose two different saved builds.".into());
    }
    let builds = store.list().map_err(|e| e.to_string())?;
    let load = |id| {
        builds
            .iter()
            .find(|b| b.id == id)
            .map(|b| read(store, release, b))
            .ok_or_else(|| {
                String::from("A selected build no longer exists. Reopen Compare builds.")
            })
    };
    let a = load(selections[0])?;
    let b = load(selections[1])?;
    Ok(vec![
        delta("Character", Ok(a.profile), Ok(b.profile)),
        delta("Planned equipment", a.equipment, b.equipment),
        delta(
            "Planned weapons · Set II",
            a.alternate_weapons,
            b.alternate_weapons,
        ),
        delta("Planned skill gems", a.skills, b.skills),
        delta("Passive allocations", a.passives, b.passives),
        delta("Recorded campaign rewards", a.campaign, b.campaign),
    ])
}

#[cfg(test)]
mod tests {
    use super::*;
    use passives::{RouteGraph, RouteState};

    #[test]
    fn exact_saved_links_rolls_and_local_route_compare_without_writes() {
        let store = Store::memory().unwrap();
        let data = catalog::default_release();
        let c = Catalog::new(&data);
        let a = store
            .create("Before", "Witch", "Infernalist", false)
            .unwrap();
        let b = store
            .create("After", "Witch", "Infernalist", false)
            .unwrap();
        let gem = "Metadata/Items/Gem/SkillGemEntangle";
        let support = "Metadata/Items/Gems/SupportGemExplosiveGrowth";
        let mut w = Workspace::default();
        w.loadout = w.loadout.set_skill_group(0, gem, &c).unwrap();
        w.loadout = w.loadout.set_gem_level(0, Some(12), &c).unwrap();
        store.save_workspace(a.id, 0, &w, &data).unwrap();
        w.loadout = w.loadout.add_support(0, support, &c).unwrap();
        w.loadout = w.loadout.set_gem_level(0, Some(14), &c).unwrap();
        store.save_workspace(b.id, 0, &w, &data).unwrap();
        let tree = catalog::tree(&data).unwrap();
        let graph = RouteGraph::new(&tree, "Witch").unwrap();
        let empty = RouteState {
            budget: Some(40),
            ..Default::default()
        };
        let id = graph
            .allocatable_frontier(&empty)
            .into_iter()
            .next()
            .unwrap();
        let route = graph.toggle(&empty, &id).unwrap();
        store
            .save_route_at(b.id, 0, &route.to_json(), &data)
            .unwrap();
        store.select(a.id).unwrap();
        let before = [
            store.export_backup(a.id).unwrap(),
            store.export_backup(b.id).unwrap(),
        ];
        let changes = compare(&store, &data, [a.id, b.id]).unwrap();
        assert!(
            changes[3]
                .changes
                .iter()
                .any(|r| r.before == "12" && r.after == "14")
        );
        assert!(
            changes[3]
                .changes
                .iter()
                .any(|r| r.field == "Support 1 · ID"
                    && r.before == "Not recorded"
                    && r.after == support)
        );
        assert!(
            changes[4]
                .changes
                .iter()
                .any(|r| r.row.contains(&format!("#{id}"))
                    && r.before == "Not present"
                    && r.after == "Shared")
        );
        let reverse = compare(&store, &data, [b.id, a.id]).unwrap();
        assert!(
            reverse[3]
                .changes
                .iter()
                .any(|r| r.before == "14" && r.after == "12")
        );
        assert_eq!(store.active().unwrap(), a.id);
        assert_eq!(
            [
                store.export_backup(a.id).unwrap(),
                store.export_backup(b.id).unwrap()
            ],
            before
        );

        let snapshot = store
            .create("Reference rolls", "Witch", "Infernalist", true)
            .unwrap();
        let roll = store
            .gear_options(&snapshot)
            .unwrap()
            .into_iter()
            .find(|f| f.stat == "wand_mod_all_spell_damage_+%_final")
            .unwrap();
        let changed = store
            .set_roll(&snapshot, &roll.slot, &roll.modifier, roll.field, 52)
            .unwrap();
        // A separate My loadout never replaces the snapshot's planned roll.
        store.select(changed.id).unwrap();
        let mut personal = Workspace::default();
        personal
            .equip_base(
                loadout::Slot::MainHand,
                Some("Metadata/Items/Weapons/OneHandWeapons/Wands/FourWand2"),
                &c,
            )
            .unwrap();
        store
            .save_workspace(changed.id, 0, &personal, &data)
            .unwrap();
        let result = compare(&store, &data, [0, changed.id]).unwrap();
        assert!(
            result[1]
                .changes
                .iter()
                .any(|r| r.field == "Recorded modifier lines"
                    && r.before.contains("57% more Spell Damage")
                    && r.after.contains("52% more Spell Damage"))
        );
        assert!(result[3].changes.is_empty());
        assert!(!result[2].unavailable.is_empty());
    }

    #[test]
    fn compares_exact_campaign_claims_without_inference_or_writes() {
        use calc::campaign::{State, empty, set};
        let store = Store::memory().unwrap();
        let data = catalog::default_release();
        let make = |name| store.create(name, "Witch", "Infernalist", false).unwrap();
        let a = make("Before");
        let b = make("After");
        let absent = make("No ledger");
        let for_build = |id, choice| {
            set(
                &empty(&Store::campaign_id(id)).unwrap(),
                "tawhoa",
                State::Claimed(choice),
            )
            .unwrap()
        };
        let left = for_build(a.id, "dex");
        let right = set(&for_build(b.id, "res"), "beira", State::Unclaimed).unwrap();
        store.save_campaign(&a, 0, &left).unwrap();
        store.save_campaign(&b, 0, &right).unwrap();
        store.select(a.id).unwrap();
        let before = [
            store.export_backup(a.id).unwrap(),
            store.export_backup(b.id).unwrap(),
        ];
        let report = compare(&store, &data, [a.id, b.id]).unwrap();
        let section = report.last().unwrap();
        assert_eq!(section.name, "Recorded campaign rewards");
        assert!(section.unavailable.is_empty());
        assert_eq!(section.changes.len(), 3);
        assert!(section.changes.iter().any(|row| row.field == "Claim"
            && row.before == "Not recorded"
            && row.after == "Unclaimed"));
        assert!(
            section
                .changes
                .iter()
                .any(|row| row.field == "Choice ID" && row.before == "dex" && row.after == "res")
        );
        let reverse = compare(&store, &data, [b.id, a.id]).unwrap();
        assert!(
            reverse
                .last()
                .unwrap()
                .changes
                .iter()
                .any(|row| row.field == "Choice ID" && row.before == "res" && row.after == "dex")
        );
        let neither_inferred = compare(&store, &data, [b.id, absent.id]).unwrap();
        let no_ledger = neither_inferred.last().unwrap();
        assert!(no_ledger.changes.is_empty());
        assert_eq!(
            no_ledger.unavailable,
            ["To: No comparable campaign ledger was recorded."]
        );
        assert_eq!(store.active().unwrap(), a.id);
        assert_eq!(
            before,
            [
                store.export_backup(a.id).unwrap(),
                store.export_backup(b.id).unwrap()
            ]
        );
    }

    #[test]
    fn authoritative_snapshot_numbers_diff_even_when_modifier_prose_is_identical() {
        let fixtures = [55, 60].map(|value| {
            serde_json::json!({"slot":"main","id":"fixture",
                "lines":["Gain extra Cold Damage"],
                "stats":[["physical_damage_to_gain_as_cold",value,"Gain extra Cold Damage"],
                         ["physical_damage_to_gain_as_cold",10,"A second independent modifier"]]})
        });
        let result = delta(
            "Equipment",
            Ok(gear(&fixtures[..1], false)),
            Ok(gear(&fixtures[1..], false)),
        );
        assert_eq!(
            result.changes,
            [Change {
                row: "Main hand".into(),
                field: "Exact recorded stat values".into(),
                before: "physical_damage_to_gain_as_cold: 55\nphysical_damage_to_gain_as_cold: 10"
                    .into(),
                after: "physical_damage_to_gain_as_cold: 60\nphysical_damage_to_gain_as_cold: 10"
                    .into(),
            }]
        );
    }

    #[test]
    fn missing_source_never_becomes_a_removal_and_self_comparison_is_refused() {
        let record = Record {
            label: "Main hand".into(),
            fields: BTreeMap::from([("Name".into(), "Example item".into())]),
        };
        let report = delta(
            "Fixture",
            Ok(Rows::from([("main".into(), record)])),
            Err("not recorded".into()),
        );
        assert!(report.changes.is_empty());
        assert_eq!(report.unavailable, ["To: not recorded"]);
        let store = Store::memory().unwrap();
        assert!(
            compare(&store, &catalog::default_release(), [0, 0])
                .unwrap_err()
                .contains("different")
        );
    }
}
