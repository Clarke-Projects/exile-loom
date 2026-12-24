//! Map only stable exact IDs from the pinned local catalog. Imported text is
//! displayed as notes; no external links are opened or converted into stats.
use crate::{content, heading, label, scrolled, vertical};
use gtk::prelude::*;
use gtk4 as gtk;
use imports::{Gem, LevelInterval, Resolution, Resolver};
use serde_json::{Value, json};
use std::cell::RefCell;
use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

struct Lookup<'a> {
    path: &'a Path,
    nodes: BTreeMap<String, Vec<u32>>,
    gems: RefCell<BTreeMap<String, String>>,
}
impl<'a> Lookup<'a> {
    fn new(path: &'a Path) -> catalog::Result<Self> {
        let mut nodes = BTreeMap::<String, Vec<u32>>::new();
        for n in catalog::tree(path)?.nodes {
            let Ok(i) = n.id.parse::<u32>() else {
                continue;
            };
            nodes.entry(n.id.clone()).or_default().push(i);
            let d: Value = serde_json::from_str(&n.raw)?;
            if let Some(slug) = d["id"].as_str().filter(|s| !s.is_empty()) {
                nodes.entry(slug.to_owned()).or_default().push(i);
            }
        }
        Ok(Self {
            path,
            nodes,
            gems: RefCell::new(BTreeMap::new()),
        })
    }
}
impl Resolver for Lookup<'_> {
    fn passive_ids(&self, id: &str) -> Vec<u32> {
        self.nodes.get(id).cloned().unwrap_or_default()
    }
    fn gem_ids(&self, id: &str, support: bool) -> Vec<String> {
        const PREFIX: &str = "Metadata/Items/";
        let short = id.rsplit('/').next().unwrap_or(id);
        if !short.starts_with("SkillGem") && !short.starts_with("SupportGem") {
            return Vec::new();
        }
        let module = if support {
            catalog::Module::Supports
        } else {
            catalog::Module::Skills
        };
        let Ok(found) = catalog::search(self.path, module, short) else {
            return Vec::new();
        };
        let mut names = self.gems.borrow_mut();
        found
            .into_iter()
            .filter(|e| {
                if id.starts_with(PREFIX) {
                    e.id == id
                } else {
                    e.id.rsplit('/').next() == Some(id)
                }
            })
            .map(|e| {
                names.insert(e.id.clone(), e.name);
                e.id
            })
            .collect()
    }
}
fn range(v: Option<LevelInterval>) -> Value {
    v.map(|LevelInterval(a, b)| json!([a, b]))
        .unwrap_or(Value::Null)
}
fn gem(g: &Gem, names: &BTreeMap<String, String>) -> Value {
    let (id, quality) = match &g.catalog_id {
        Resolution::Exact(id) => (Some(id), "exact"),
        Resolution::Missing => (None, "unresolved"),
        Resolution::Ambiguous(_) => (None, "ambiguous"),
    };
    json!({"source_id":g.source_id,"name":id.and_then(|id|names.get(id)),"id":id,"resolution":quality,
        "character_level_range":range(g.level_interval),"note":g.additional_text,
        "candidate_ids":match &g.catalog_id { Resolution::Ambiguous(ids)=>ids.clone(), _=>vec![] }})
}
pub fn import(
    path: &Path,
    file: &Path,
    store: &builds::Store,
) -> Result<builds::ReferenceImport, Box<dyn std::error::Error>> {
    let bytes = builds::read_backup_file(file)?;
    let lookup = Lookup::new(path)?;
    let data = imports::parse_ggg(&bytes, &lookup)?;
    // The parser preserves the raw official id even when its lightweight
    // standalone display mapping does not know it. Native import resolves
    // canonical identities against the selected catalog; never derive an
    // ascendancy from an index guess or from text.
    let tree = catalog::tree(path)?;
    let matches = tree
        .class_ascendancies
        .iter()
        .flat_map(|(class, choices)| {
            choices.iter().filter_map(|(asc, id)| {
                (data.ascendancy_id.as_deref() == Some(id.as_str()))
                    .then_some((class.as_str(), asc.as_str()))
            })
        })
        .collect::<Vec<_>>();
    let (class, asc) = match matches.as_slice() {
        [(class, asc)] => (*class, *asc),
        [] => (
            data.class
                .ok_or("This file did not identify a supported player class.")?,
            "",
        ),
        _ => return Err("The official ascendancy ID is ambiguous in the selected catalog.".into()),
    };
    let mut import_record = data.to_json();
    if !asc.is_empty() {
        import_record["class"] = json!(class);
        import_record["ascendancy"] = json!(asc);
        if let Some(warnings) = import_record["warnings"].as_array_mut() {
            warnings.retain(|v| {
                !matches!(
                    v.as_str(),
                    Some(
                        "Character class is not verified."
                            | "Ascendancy ID has no verified display mapping."
                    )
                )
            });
        }
    }
    let notes=data.equipment.as_ref().map(|list|list.iter().map(|x|
        json!({"slot":x.inventory_id,"name":x.unique_name,"note":x.additional_text,"character_level_range":range(x.level_interval)})).collect::<Vec<_>>());
    let names = lookup.gems.borrow();
    let skills=data.skills.as_ref().map(|list|list.iter().map(|x|
        json!({"gem":gem(&x.gem,&names),"links":x.supports.as_ref().map(|v|v.iter().map(|l|gem(l,&names)).collect::<Vec<_>>())})).collect::<Vec<_>>());
    let mut ids = BTreeSet::new();
    let passives=data.passives.as_ref().map(|list|list.iter().map(|x| {
       let (id,resolution)=match x.node_id{
          Resolution::Exact(id)=>{ids.insert(id);(Some(id),"exact")},
          Resolution::Missing=>(None,"unresolved"),
          Resolution::Ambiguous(_)=>(None,"ambiguous"),
       };
       json!({"source_id":x.source_id,"id":id,"resolution":resolution,"note":x.additional_text,"character_level_range":range(x.level_interval)})
    }).collect::<Vec<_>>());
    let name = data.name.chars().take(60).collect::<String>();
    let model = json!({"schema":1,"kind":"external-reference","source_format":"ggg-json","catalog":"1.0.0.4",
      "tree_revision":"73854d1d3484e99dac5a4f82f3b6e0ab9ee45c18","level":null,"items":[],"gems":[],
      "tree":ids.into_iter().map(|id|json!({"id":id.to_string()})).collect::<Vec<_>>(),
      "import_record":import_record,
      "reference":{"title":data.name,"source":"Imported GGG .build file","author":data.author,"description":data.description,
      "imported_at":imported_at_utc(),"source_file":source_file_name(file),
      "equipment":notes,"skills":skills,"passives":passives}});
    store.create_reference(&name, class, asc, model, &bytes)
}
pub fn import_pob(
    release: &Path,
    bytes: &[u8],
    fallback_name: &str,
    store: &builds::Store,
) -> Result<builds::ReferenceImport, Box<dyn std::error::Error>> {
    import_pob_reference(release, bytes, fallback_name, store, None, None)
}

/// `source_file` is the local file the bytes came from, when the import was
/// file-based; pasted codes and fetched links keep it null. Only the base
/// name is ever recorded.
pub fn import_pob_reference(
    release: &Path,
    bytes: &[u8],
    fallback_name: &str,
    store: &builds::Store,
    origin: Option<imports::ShareOrigin>,
    source_file: Option<&Path>,
) -> Result<builds::ReferenceImport, Box<dyn std::error::Error>> {
    let lookup = Lookup::new(release)?;
    let data = imports::parse_pob(bytes, &lookup)?;
    let class = data
        .class
        .as_deref()
        .ok_or("PoB reference has no supported character class.")?;
    let asc = data
        .ascendancy
        .as_deref()
        .filter(|n| !matches!(*n, "None" | "No Ascendancy"))
        .unwrap_or("");
    let mut raw = data.to_json();
    let name = raw["title"]
        .as_str()
        .filter(|n| !n.trim().is_empty())
        .or_else(|| (!fallback_name.trim().is_empty()).then_some(fallback_name))
        .unwrap_or("PoB 2 reference")
        .chars()
        .take(60)
        .collect::<String>();
    let specs = raw["passives"]["specs"]
        .as_array()
        .cloned()
        .unwrap_or_default();
    let active_spec = raw["passives"]["active_spec"].as_u64();
    let chosen = match active_spec {
        Some(n) => n
            .checked_sub(1)
            .and_then(|index| usize::try_from(index).ok())
            .and_then(|index| specs.get(index)),
        None if specs.len() == 1 => specs.first(),
        None => None,
    };
    let tree_status = match (active_spec, chosen.is_some(), specs.len()) {
        (Some(_), true, _) => "active",
        (Some(_), false, _) => "invalid-active-index",
        (None, true, _) => "sole",
        (None, false, 0) => "absent",
        (None, false, _) => "not-selected",
    };
    let source_choices = chosen.map(|spec| &spec["variant_overrides"]);
    let passives = chosen
        .and_then(|n| n["nodes"].as_array())
        .map(|nodes| {
            nodes.iter().map(|n|json!({
        "source_id":n["source_id"].to_string(),"id":n["node_id"],"resolution":n["resolution"]
    })).collect::<Vec<_>>()
        })
        .unwrap_or_default();
    let ids = passives
        .iter()
        .filter_map(|n| n["id"].as_u64())
        .collect::<BTreeSet<_>>();
    let names = lookup.gems.borrow();
    // Do not turn a missing Skills section (null) into an object merely by
    // indexing it. Only decorate exact IDs already present in the input.
    if let Some(skills) = raw.get_mut("skills").and_then(Value::as_object_mut) {
        fn attach(group: &mut Value, names: &BTreeMap<String, String>) {
            if let Some(gems) = group.get_mut("gems").and_then(Value::as_array_mut) {
                for g in gems {
                    if let Some(name) = g["catalog_id"].as_str().and_then(|id| names.get(id)) {
                        g["verified_name"] = json!(name);
                    }
                }
            }
        }
        if let Some(groups) = skills
            .get_mut("legacy_skill_groups")
            .and_then(Value::as_array_mut)
        {
            for group in groups {
                attach(group, &names);
            }
        }
        if let Some(sets) = skills.get_mut("skill_sets").and_then(Value::as_array_mut) {
            for row in sets {
                if let Some(groups) = row.get_mut("skill_groups").and_then(Value::as_array_mut) {
                    for group in groups {
                        attach(group, &names);
                    }
                }
            }
        }
    }
    let mut model = json!({"schema":1,"kind":"external-reference","source_format":"pob2","catalog":"1.0.0.4",
      "tree_revision":"73854d1d3484e99dac5a4f82f3b6e0ab9ee45c18","level":null,"items":[],"gems":[],
      "tree":ids.into_iter().map(|id|json!({"id":id.to_string()})).collect::<Vec<_>>(),
      "reference":{"title":name,"source":"Imported Path of Building 2 reference","description":raw["notes"],
        "planning_level":data.level,"passives":passives,"pob_tree_status":tree_status,"pob_variant_choices":source_choices,
        "imported_at":imported_at_utc(),"source_file":source_file.map(source_file_name)},
      "import_record":raw});
    if let Some(origin) = origin {
        model["reference"]["source"] = json!(origin.source_label());
        model["reference"]["source_url"] = json!(origin.url());
    }
    store.create_reference(&name, class, asc, model, bytes)
}
pub fn read_pob_file(p: &Path) -> Result<Vec<u8>, Box<dyn std::error::Error>> {
    use std::io::Read;
    if !std::fs::metadata(p)?.is_file() {
        return Err("Select a regular local XML or code file.".into());
    }
    let mut data = Vec::new();
    std::fs::File::open(p)?
        .take((imports::MAX_POB_XML_BYTES + 1) as u64)
        .read_to_end(&mut data)?;
    if data.len() > imports::MAX_POB_XML_BYTES {
        return Err("PoB file exceeds 4 MiB.".into());
    }
    Ok(data)
}
/// Civil date from days since 1970-01-01 (Howard Hinnant's algorithm).
fn civil_from_days(days: i64) -> (i64, u32, u32) {
    let z = days + 719_468;
    let era = z / 146_097;
    let doe = z - era * 146_097; // [0, 146096]
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = (doy - (153 * mp + 2) / 5 + 1) as u32;
    let m = if mp < 10 { mp + 3 } else { mp - 9 } as u32;
    (y + i64::from(m <= 2), m, d)
}
/// RFC3339 UTC for a Unix timestamp, without a date crate dependency.
fn utc_rfc3339(secs: u64) -> String {
    let rem = secs % 86_400;
    let (y, m, d) = civil_from_days((secs / 86_400) as i64);
    format!(
        "{y:04}-{m:02}-{d:02}T{:02}:{:02}:{:02}Z",
        rem / 3600,
        (rem % 3600) / 60,
        rem % 60
    )
}
/// The import event's own clock record — never a provider timestamp.
fn imported_at_utc() -> String {
    let secs = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    utc_rfc3339(secs)
}
/// Record only the file's base name — never the directory (which could leak
/// the user name) and never the full path.
fn source_file_name(file: &Path) -> Option<String> {
    file.file_name().and_then(|n| n.to_str()).map(str::to_owned)
}
fn poh_equipment(b: &gtk::Box, raw: &Value) {
    b.append(&tag("Original PoB item text and item-set membership. Numerical ranges are not turned into native mod rolls."));
    for set in raw["item_sets"].as_array().into_iter().flatten() {
        let card = note_box(set["title"].as_str().unwrap_or("PoB item set"));
        if set["id"] == raw["active_item_set"] && !set["id"].is_null() {
            card.append(&tag("Active in the export"));
        }
        for row in set["slots"].as_array().into_iter().flatten() {
            if let Some(id) = row["item_id"].as_u64().filter(|n| *n != 0) {
                card.append(&label(&format!(
                    "{} · item #{}",
                    label_val(row, "name"),
                    id
                )));
            }
        }
        for r in set["rune_slots"].as_array().into_iter().flatten() {
            card.append(&label(&format!(
                "{} · {}",
                label_val(r, "slot_name"),
                label_val(r, "rune_name")
            )));
        }
        b.append(&card);
    }
    for item in raw["items"].as_array().into_iter().flatten() {
        let number = item["item_id"].as_u64().unwrap_or_default();
        let card = note_box(&format!("Item #{number}"));
        let lines = label(label_val(item, "note"));
        lines.set_selectable(true);
        lines.add_css_class("monospace");
        card.append(&lines);
        b.append(&card);
    }
    if raw["items"].as_array().is_none_or(Vec::is_empty) {
        b.append(&label("No item text was recorded."));
    }
}
// These are explicit flags in the reference, not an actual in-game or
// calculator activation. Only the exact PoB boolean spellings are interpreted.
fn pob_export_flag(value: &Value) -> &'static str {
    match value.as_str() {
        Some("true") => "active",
        Some("false") => "inactive",
        _ if value.is_null() => "not recorded",
        _ => "unrecognized",
    }
}

fn pob_skills(b: &gtk::Box, raw: &Value) {
    b.append(&tag("PoB socket groups preserve order, explicit base levels and quality. Activation flags describe the export only. Effective levels, reservation and calculator outputs are not inferred."));
    let add = |part: &gtk::Box, groups: &Value| {
        for g in groups.as_array().into_iter().flatten() {
            let c = note_box(
                g["label"]
                    .as_str()
                    .or_else(|| g["slot"].as_str())
                    .unwrap_or("PoB socket group"),
            );
            c.append(&tag(&format!(
                "Group enabled flag in export: {}",
                pob_export_flag(&g["enabled"])
            )));
            c.append(&tag(&format!(
                "Weapon-set flags in export: Set 1 {} · Set 2 {} · Set 3 {}",
                pob_export_flag(&g["weapon_sets"][0]),
                pob_export_flag(&g["weapon_sets"][1]),
                pob_export_flag(&g["weapon_sets"][2]),
            )));
            if !g["removed"].is_null() {
                let removed = match g["removed"].as_str() {
                    Some("true") => "yes",
                    Some("false") => "no",
                    _ => "unrecognized",
                };
                c.append(&tag(&format!("Group removed flag in export: {removed}")));
            }
            for entry in g["gems"].as_array().into_iter().flatten() {
                let name = ["verified_name", "name", "gem_id", "skill_id"]
                    .into_iter()
                    .find_map(|k| entry[k].as_str())
                    .unwrap_or("Unidentified gem");
                let lv = entry["level"]
                    .as_u64()
                    .map(|n| format!(" · base level {n}"))
                    .unwrap_or_default();
                let q = entry["quality"]
                    .as_str()
                    .filter(|s| !s.is_empty())
                    .map(|n| format!(" · quality {n}%"))
                    .unwrap_or_default();
                let resolution = if entry["resolution"] == "exact" {
                    ""
                } else {
                    " · unresolved catalog ID"
                };
                c.append(&label(&format!(
                    "{name}{lv}{q}{resolution} · export gem flag: {}",
                    pob_export_flag(&entry["enabled"])
                )));
                if let Some(n) = entry["note"].as_str() {
                    c.append(&tag(n));
                }
            }
            part.append(&c);
        }
    };
    for s in raw["skill_sets"].as_array().into_iter().flatten() {
        let part = vertical(7);
        let title = s["title"].as_str().unwrap_or("PoB skill set");
        let text = if s["id"] == raw["active_skill_set"] && !s["id"].is_null() {
            format!("{title} · active in export")
        } else {
            title.to_owned()
        };
        part.append(&section(&text));
        add(&part, &s["skill_groups"]);
        b.append(&part);
    }
    add(b, &raw["legacy_skill_groups"]);
    if raw["skill_sets"].as_array().is_none_or(Vec::is_empty)
        && raw["legacy_skill_groups"]
            .as_array()
            .is_none_or(Vec::is_empty)
    {
        b.append(&label("No gem groups were recorded."));
    }
}
fn label_val<'a>(v: &'a Value, k: &str) -> &'a str {
    v[k].as_str().unwrap_or("")
}
fn tag(s: &str) -> gtk::Label {
    let l = label(s);
    l.add_css_class("planner-note");
    l
}
fn section(s: &str) -> gtk::Label {
    let l = label(s);
    l.add_css_class("title-2");
    l
}
fn note_box(s: &str) -> gtk::Box {
    let b = vertical(6);
    b.add_css_class("plan-card");
    b.append(&section(s));
    b
}
// GGG guide text uses nested <tag>{...} spans. Keep source bytes
// unchanged in the import record; native labels display only plain text.
fn guide_plain_text(note: &str) -> String {
    let mut plain = String::new();
    let mut spans = Vec::new();
    let mut rest = note;
    while !rest.is_empty() {
        if let Some(after) = ["<m>{", "<b>{", "<i>{", "<r>{"]
            .iter()
            .find_map(|tag| rest.strip_prefix(tag))
        {
            spans.push(true);
            rest = after;
            continue;
        }
        let ch = rest.chars().next().unwrap();
        rest = &rest[ch.len_utf8()..];
        if ch == '{' {
            spans.push(false);
        } else if ch == '}' && spans.pop() == Some(true) {
            continue;
        }
        plain.push(ch);
    }
    plain
}
fn add_note(b: &gtk::Box, v: &Value) {
    if let Some(n) = v["note"].as_str() {
        b.append(&label(&guide_plain_text(n)));
    }
    if let Some(l) = v["character_level_range"].as_array() {
        b.append(&tag(&format!(
            "Author progression range: {}–{}",
            l[0], l[1]
        )));
    }
}
pub fn overview(data: &Value) -> gtk::Box {
    let b = content();
    let r = &data["reference"];
    b.append(&heading(label_val(data, "name")));
    b.append(&tag(&format!(
        "{} · {} · imported guide evidence",
        label_val(data, "character_class"),
        label_val(data, "ascendancy")
    )));
    if let Some(source) = r["source"].as_str() {
        b.append(&tag(source));
    }
    if let Some(url) = r["source_url"].as_str() {
        b.append(&tag(url));
    }
    if let Some(file) = r["source_file"].as_str() {
        b.append(&tag(&format!("Source file: {file}")));
    }
    if let Some(at) = r["imported_at"].as_str() {
        b.append(&tag(&format!(
            "Imported at {at} UTC · Exile Loom local record, not a provider timestamp"
        )));
    }
    if let Some(level) = r["planning_level"].as_u64() {
        b.append(&tag(&format!(
            "Level {level} in the PoB plan · not an in-game observation"
        )));
    }
    if let Some(a) = r["author"].as_str() {
        b.append(&label(&format!("Author: {a}")));
    }
    let aa = data["tree"].as_array().map_or(0, Vec::len);
    let unresolved = r["passives"]
        .as_array()
        .map_or(0, |p| p.iter().filter(|x| x["id"].is_null()).count());
    let info = note_box("Evidence in this import");
    info.append(&label(&format!(
        "{aa} exact mapped passive IDs · {unresolved} unresolved passive entries."
    )));
    if data["source_format"] == "pob2" {
        let selection = match r["pob_tree_status"].as_str() {
            Some("active") => "Showing the active tree specified in the PoB export.",
            Some("sole") => "Showing the sole tree in the PoB export.",
            Some("invalid-active-index") => {
                "The PoB active-tree index does not point to any exported tree. No tree or passive choices are shown."
            }
            Some("not-selected") => {
                "The PoB export contains multiple trees but does not select one. No tree or passive choices are shown."
            }
            Some("absent") => "The PoB export did not include a passive tree.",
            _ => "Showing the passive data saved with this reference.",
        };
        info.append(&tag(selection));
        info.append(&tag("Raw item text, different sets and base gem levels are preserved. Native rolls and calculations are not inferred."));
    } else {
        info.append(&tag("Mapped nodes come from the published progression. They are not a validated point spend. Gear notes and links do not establish exact item rolls or effective gem levels."));
    }
    b.append(&info);
    if let Some(desc) = r["description"].as_str().filter(|s| !s.trim().is_empty()) {
        b.append(&label(desc));
    }
    if let Some(choices) = r["pob_variant_choices"]
        .as_array()
        .filter(|v| !v.is_empty())
    {
        let detail = gtk::Expander::new(Some("Passive choices from PoB (read-only)"));
        let rows = vertical(3);
        rows.append(&tag(
            "Source IDs only. Not applied to your build or its calculations.",
        ));
        for choice in choices {
            if let Some((node, effect)) =
                choice["node_id"].as_u64().zip(choice["effect_id"].as_u64())
            {
                rows.append(&label(&format!("Node #{node} · effect #{effect}")));
            }
        }
        detail.set_child(Some(&rows));
        b.append(&detail);
    }
    let passives = gtk::Expander::new(Some("Unresolved passives"));
    let rows = vertical(3);
    for p in r["passives"]
        .as_array()
        .into_iter()
        .flatten()
        .filter(|p| p["id"].is_null())
    {
        rows.append(&label(&format!(
            "{} · {}",
            label_val(p, "source_id"),
            label_val(p, "resolution")
        )));
    }
    passives.set_child(Some(&rows));
    b.append(&passives);
    b
}
pub fn equipment(data: &Value) -> gtk::ScrolledWindow {
    let b = content();
    b.append(&heading("Equipment reference"));
    if data["source_format"] == "pob2" {
        poh_equipment(&b, &data["import_record"]["equipment"]);
        return scrolled(&b);
    }
    b.append(&tag("Author’s gear notes only. Slots, actual equipped rolls and character stats are not inferred."));
    let r = &data["reference"]["equipment"];
    if let Some(items) = r.as_array() {
        if items.is_empty() {
            b.append(&label("The export contains no gear notes."));
        }
        for e in items {
            let c = note_box(e["name"].as_str().unwrap_or_else(|| label_val(e, "slot")));
            add_note(&c, e);
            b.append(&c);
        }
    } else {
        b.append(&label("Equipment was not recorded in this file."));
    }
    scrolled(&b)
}
fn gem_name(v: &Value) -> String {
    v["name"].as_str().map(str::to_owned).unwrap_or_else(|| {
        format!(
            "{} · {}",
            label_val(v, "source_id"),
            label_val(v, "resolution")
        )
    })
}
pub fn skills(data: &Value) -> gtk::ScrolledWindow {
    let b = content();
    b.append(&heading("Skill reference"));
    if data["source_format"] == "pob2" {
        pob_skills(&b, &data["import_record"]["skills"]);
        return scrolled(&b);
    }
    b.append(&tag(
        "Skill IDs and support links only. The file does not establish effective gem levels.",
    ));
    let r = &data["reference"]["skills"];
    if let Some(items) = r.as_array() {
        if items.is_empty() {
            b.append(&label("No skills listed in this export."));
        }
        for g in items {
            let base = &g["gem"];
            let c = note_box(&gem_name(base));
            add_note(&c, base);
            if let Some(links) = g["links"].as_array() {
                for l in links {
                    c.append(&label(&format!("Support · {}", gem_name(l))));
                    add_note(&c, l);
                }
            } else {
                c.append(&tag("Support links were not recorded."));
            }
            b.append(&c);
        }
    } else {
        b.append(&label("Skills were not recorded in this file."));
    }
    scrolled(&b)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn ggg_guide_note_drops_known_formatting_without_consuming_text() {
        let source = "<m>{<b>{Rusted Greathelm}\n+78 to maximum Life\n<i>{Use {this} first}}";
        assert_eq!(
            guide_plain_text(source),
            "Rusted Greathelm\n+78 to maximum Life\nUse {this} first"
        );
        assert_eq!(
            guide_plain_text("<unknown>{leave it} <scale"),
            "<unknown>{leave it} <scale"
        );
    }
    #[test]
    fn ggg_file_import_detects_same_bytes_under_a_new_path() {
        let release = catalog::default_release();
        let store = builds::Store::memory().unwrap();
        let dir = std::env::temp_dir().join(format!("demon-ggg-ref-{}", std::process::id()));
        std::fs::create_dir(&dir).unwrap();
        let bytes = br#"{"name":"Public Witch fixture","ascendancy":"Witch1"}"#;
        let first = dir.join("first.build");
        let second = dir.join("second.build");
        std::fs::write(&first, bytes).unwrap();
        std::fs::write(&second, bytes).unwrap();
        // The import records where the bytes came from — base name only.
        let builds::ReferenceImport::Created(first_ref) = import(&release, &first, &store).unwrap()
        else {
            panic!("the first import must create a reference")
        };
        let provenance = first_ref.model(calc::planned());
        assert_eq!(provenance["reference"]["source_file"], json!("first.build"));
        let at = provenance["reference"]["imported_at"].as_str().unwrap();
        assert_eq!(at.len(), 20);
        assert!(at.ends_with('Z') && at.contains('T'));
        assert!(matches!(
            import(&release, &second, &store).unwrap(),
            builds::ReferenceImport::AlreadyImported { name, archived: false } if name == "Public Witch fixture"
        ));
        assert_eq!(store.list().unwrap().len(), 2);
        assert_eq!(store.active().unwrap(), 0);
        std::fs::remove_dir_all(dir).unwrap();
    }
    #[test]
    fn exact_pob_ui_model_is_reference_only_and_round_trips() {
        let release = catalog::default_release();
        let store = builds::Store::memory().unwrap();
        let xml=br#"<PathOfBuilding2><Build className="Witch" ascendClassName="Infernalist" level="90"/>
        <Items activeItemSet="1"><Item id="4">Rarity: RARE
        Evidence Wand
        Bone Wand</Item><ItemSet id="1"><Slot name="Weapon 1" itemId="4"/></ItemSet></Items>
        <Skills activeSkillSet="1"><SkillSet id="1"><Skill label="Plants"><Gem gemId="Metadata/Items/Gem/SkillGemEntangle" level="20"/></Skill></SkillSet></Skills>
        <Tree activeSpec="2"><Spec nodes="18158"><Overrides><VariantOverride nodeId="18158" effectId="60556"/></Overrides></Spec>
        <Spec nodes="49363,90001"><Overrides><VariantOverride nodeId="18158" effectId="14424"/></Overrides></Spec></Tree>
        </PathOfBuilding2>"#;
        let builds::ReferenceImport::Created(b) =
            import_pob(&release, xml, "Reference", &store).unwrap()
        else {
            panic!("first import must create a reference")
        };
        let other = store.create("Other build", "Witch", "", false).unwrap();
        store.select(other.id).unwrap();
        let old_count = store.list().unwrap().len();
        assert!(matches!(
            import_pob(&release, xml, "Different filename", &store).unwrap(),
            builds::ReferenceImport::AlreadyImported { name, archived: false } if name == "Reference"
        ));
        assert_eq!(store.list().unwrap().len(), old_count);
        assert_eq!(store.active().unwrap(), other.id);
        store.archive(b.id, true).unwrap();
        assert!(matches!(
            import_pob(&release, xml, "Different filename", &store).unwrap(),
            builds::ReferenceImport::AlreadyImported { archived: true, .. }
        ));
        store.select(0).unwrap();
        let m = b.model(calc::planned());
        assert_eq!(m["tree"][0]["id"], "49363");
        assert_eq!(m["reference"]["planning_level"], 90);
        assert_eq!(
            m["reference"]["pob_variant_choices"],
            json!([{"node_id":18158,"effect_id":14424}])
        );
        assert_eq!(
            m["import_record"]["passives"]["specs"][0]["variant_overrides"][0]["effect_id"],
            60556
        );
        assert!(m["level"].is_null() && m["items"].as_array().unwrap().is_empty());
        assert_eq!(
            m["import_record"]["skills"]["skill_sets"][0]["skill_groups"][0]["gems"][0]["verified_name"],
            "Entangle"
        );
        assert!(calc::evaluate(&m).is_err());
        let next = store
            .import_backup(&store.export_backup(b.id).unwrap())
            .unwrap();
        assert_eq!(
            next.model(calc::planned())["import_record"],
            m["import_record"]
        );
        assert_eq!(store.active().unwrap(), 0);
        assert_eq!(
            next.model(calc::planned())["source_sha256"],
            m["source_sha256"]
        );
        assert_eq!(m["source_sha256"].as_str().unwrap().len(), 64);
    }

    #[test]
    fn pob_reference_keeps_same_named_active_and_support_records_separate() {
        let active = "Metadata/Items/Gems/SkillGemTriggeredAcceleratedGrowthOnDrench";
        let support = "Metadata/Items/Gems/SupportGemExplosiveGrowth";
        let xml = format!(
            r#"<PathOfBuilding2><Build className="Witch"/>
        <Skills><Skill source="Item:4:Weapon 1">
          <Gem nameSpec="Accelerated Growth" gemId="{active}"/>
          <Gem nameSpec="Accelerated Growth" gemId="{support}"/>
          <Gem nameSpec="Accelerated Growth" skillId="UnknownSameNameAction"/>
        </Skill></Skills></PathOfBuilding2>"#
        );
        let store = builds::Store::memory().unwrap();
        let builds::ReferenceImport::Created(build) = import_pob(
            &catalog::default_release(),
            xml.as_bytes(),
            "Granted skill fixture",
            &store,
        )
        .unwrap() else {
            panic!("first import must create a reference")
        };
        let model = build.model(calc::planned());
        let gems = &model["import_record"]["skills"]["legacy_skill_groups"][0]["gems"];
        assert_eq!(gems[0]["verified_name"], "Accelerated Growth");
        assert_eq!(gems[1]["verified_name"], "Accelerated Growth");
        assert_eq!(gems[0]["catalog_id"], active);
        assert_eq!(gems[1]["catalog_id"], support);
        assert!(gems[2]["catalog_id"].is_null());
        assert!(calc::evaluate(&model).is_err());
    }

    #[test]
    fn pob_reference_never_substitutes_a_tree_for_an_invalid_active_spec() {
        let release = catalog::default_release();
        for (attr, expected_id, status) in [
            ("", Some("18158"), "sole"),
            (r#" activeSpec="1""#, Some("18158"), "active"),
            (r#" activeSpec="0""#, None, "invalid-active-index"),
            (r#" activeSpec="2""#, None, "invalid-active-index"),
        ] {
            let store = builds::Store::memory().unwrap();
            let xml = format!(
                r#"<PathOfBuilding2><Build className="Witch" ascendClassName="Infernalist"/>
            <Tree{attr}><Spec nodes="18158"><Overrides><VariantOverride nodeId="18158" effectId="14424"/></Overrides></Spec></Tree>
            </PathOfBuilding2>"#
            );
            let builds::ReferenceImport::Created(build) =
                import_pob(&release, xml.as_bytes(), "Active tree fixture", &store).unwrap()
            else {
                panic!("first import must create a reference")
            };
            let model = build.model(calc::planned());
            assert_eq!(model["tree"][0]["id"].as_str(), expected_id, "{attr}");
            assert_eq!(model["reference"]["pob_tree_status"], status, "{attr}");
            assert_eq!(
                model["reference"]["pob_variant_choices"][0]["effect_id"].as_u64(),
                expected_id.map(|_| 14424),
                "{attr}"
            );
            assert_eq!(
                model["import_record"]["passives"]["specs"][0]["variant_overrides"][0]["effect_id"],
                14424
            );
            assert!(calc::evaluate(&model).is_err());
            assert_eq!(store.active().unwrap(), 0);
        }
    }

    #[test]
    #[ignore = "requires an isolated native GTK display"]
    fn native_pob_skill_reference_shows_only_explicit_exported_activation() {
        gtk::init().unwrap();
        let store = builds::Store::memory().unwrap();
        let editable = store.create("Local plan", "Witch", "", false).unwrap();
        store.select(editable.id).unwrap();
        let xml = br#"<PathOfBuilding2><Build className="Witch"/>
        <Skills activeSkillSet="5"><SkillSet id="5" title="Imported source">
          <Skill label="Inactive group" enabled="false" set1="false" set2="true">
            <Gem nameSpec="Recorded inactive" level="7" enabled="false"/>
            <Gem nameSpec="Recorded active" level="8" enabled="true"/>
            <Gem nameSpec="Unknown state" level="9" enabled="something"/>
            <Gem nameSpec="Missing state" level="10"/>
          </Skill>
          <Skill label="Unspecified group" set1="something"/>
        </SkillSet></Skills></PathOfBuilding2>"#;
        let builds::ReferenceImport::Created(build) =
            import_pob(&catalog::default_release(), xml, "Source", &store).unwrap()
        else {
            panic!("first import must create a reference")
        };
        let model = build.model(calc::planned());
        let before = store.export_backup(build.id).unwrap();
        let groups = &model["import_record"]["skills"]["skill_sets"][0]["skill_groups"];
        assert_eq!(groups[0]["enabled"], "false");
        assert_eq!(groups[0]["weapon_sets"], json!(["false", "true", null]));

        fn collect(widget: &gtk::Widget, labels: &mut Vec<String>) {
            if let Some(label) = widget.downcast_ref::<gtk::Label>() {
                labels.push(label.text().to_string());
            }
            let mut child = widget.first_child();
            while let Some(w) = child {
                collect(&w, labels);
                child = w.next_sibling();
            }
        }
        let view = skills(&model);
        let win = gtk::Window::builder().child(&view).build();
        win.present();
        let mut labels = Vec::new();
        collect(view.upcast_ref(), &mut labels);
        for expected in [
            "Group enabled flag in export: inactive",
            "Weapon-set flags in export: Set 1 inactive · Set 2 active · Set 3 not recorded",
            "Group enabled flag in export: not recorded",
            "Weapon-set flags in export: Set 1 unrecognized · Set 2 not recorded · Set 3 not recorded",
        ] {
            assert!(
                labels.iter().any(|label| label == expected),
                "missing {expected}"
            );
        }
        for (name, state) in [
            ("Recorded inactive", "inactive"),
            ("Recorded active", "active"),
            ("Unknown state", "unrecognized"),
            ("Missing state", "not recorded"),
        ] {
            assert!(
                labels.iter().any(|label| label.starts_with(name)
                    && label.ends_with(&format!(" · export gem flag: {state}"))),
                "missing gem state for {name}"
            );
        }
        assert!(calc::evaluate(&model).is_err());
        assert_eq!(store.active().unwrap(), editable.id);
        assert!(
            store
                .load_workspace(editable.id, &catalog::default_release())
                .unwrap()
                .is_none()
        );
        assert_eq!(store.export_backup(build.id).unwrap(), before);
        win.close();
    }

    #[test]
    #[ignore = "requires an isolated native GTK display"]
    fn native_pob_reference_shows_active_passive_variant_only() {
        gtk::init().unwrap();
        let store = builds::Store::memory().unwrap();
        let xml = br#"<PathOfBuilding2><Build className="Witch" ascendClassName="Infernalist"/>
        <Tree activeSpec="2">
          <Spec nodes="18158"><Overrides><VariantOverride nodeId="18158" effectId="60556"/></Overrides></Spec>
          <Spec nodes="18158"><Overrides><VariantOverride nodeId="18158" effectId="14424"/></Overrides></Spec>
        </Tree></PathOfBuilding2>"#;
        let builds::ReferenceImport::Created(b) =
            import_pob(&catalog::default_release(), xml, "Variant", &store).unwrap()
        else {
            panic!("first import must create a reference")
        };

        fn collect(widget: &gtk::Widget, labels: &mut Vec<String>) {
            if let Some(label) = widget.downcast_ref::<gtk::Label>() {
                labels.push(label.text().to_string());
            }
            if let Some(expander) = widget.downcast_ref::<gtk::Expander>()
                && expander.label().as_deref() == Some("Passive choices from PoB (read-only)")
            {
                expander.set_expanded(true);
            }
            let mut child = widget.first_child();
            while let Some(w) = child {
                collect(&w, labels);
                child = w.next_sibling();
            }
        }
        let mut labels = Vec::new();
        collect(
            overview(&b.model(calc::planned())).upcast_ref(),
            &mut labels,
        );
        assert!(
            labels
                .iter()
                .any(|label| label == "Node #18158 · effect #14424")
        );
        assert!(!labels.iter().any(|label| label.contains("60556")));
        assert!(
            labels
                .iter()
                .any(|label| label.contains("Not applied to your build"))
        );
    }

    #[test]
    fn ggg_and_pob_reference_matrix_leaves_editable_build_and_ownership_untouched() {
        let release = catalog::default_release();
        let store = builds::Store::memory().unwrap();
        let owner = store
            .create("Synthetic editable owner", "Witch", "", false)
            .unwrap();
        store.select(owner.id).unwrap();
        let owner_before = store.export_backup(owner.id).unwrap();
        let scratch = std::env::temp_dir().join(format!(
            "exile-reference-matrix-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        std::fs::create_dir(&scratch).unwrap();
        struct Remove(std::path::PathBuf);
        impl Drop for Remove {
            fn drop(&mut self) {
                let _ = std::fs::remove_dir_all(&self.0);
            }
        }
        let _guard = Remove(scratch.clone());
        let file = scratch.join("input.build");
        let ggg = [
            (
                include_bytes!("../../imports/tests/fixtures/raxx-cheap-excerpt.json").as_slice(),
                "Druid",
                "Oracle",
                true,
            ),
            (
                include_bytes!("../../imports/tests/fixtures/poe-vault-endgame-excerpt.json")
                    .as_slice(),
                "Witch",
                "Infernalist",
                true,
            ),
            (
                br#"{"name":"Partial local Witch","ascendancy":"Witch97","skills":[]}"#.as_slice(),
                "Witch",
                "",
                false,
            ),
        ];
        for (input, class, asc, full) in ggg {
            std::fs::write(&file, input).unwrap();
            let builds::ReferenceImport::Created(b) = import(&release, &file, &store).unwrap()
            else {
                panic!("different valid file must create exactly one inert reference")
            };
            assert_eq!((b.class.as_str(), b.ascendancy.as_str()), (class, asc));
            assert!(b.snapshot);
            let v = b.model(calc::planned());
            assert_eq!(v["source_format"], "ggg-json");
            assert!(v["level"].is_null());
            assert_eq!(v["items"], json!([]));
            assert_eq!(v["gems"], json!([]));
            assert!(calc::evaluate(&v).is_err());
            if full {
                assert_eq!(v["reference"]["equipment"].as_array().unwrap().len(), 2);
                assert_eq!(v["reference"]["skills"].as_array().unwrap().len(), 2);
            } else {
                assert!(v["reference"]["equipment"].is_null());
                assert_eq!(v["reference"]["skills"], json!([]));
                assert!(v["reference"]["passives"].is_null());
                assert_eq!(v["import_record"]["ascendancy_id"], "Witch97");
            }
            assert!(store.load_workspace(b.id, &release).unwrap().is_none());
            assert!(matches!(
                import(&release, &file, &store).unwrap(),
                builds::ReferenceImport::AlreadyImported { .. }
            ));
        }
        let after_ggg = store.list().unwrap().len();
        for bad in [
            br#"{"name":"Unknown identity","ascendancy":"Unknown1"}"#.as_slice(),
            br#"{"name":"No identity"}"#.as_slice(),
            br#"{"name":"Malformed","ascendancy":"Witch1","skills":42}"#.as_slice(),
            br#"{"name":"Duplicate","ascendancy":"Witch1","ascendancy":"Druid1"}"#.as_slice(),
        ] {
            std::fs::write(&file, bad).unwrap();
            assert!(import(&release, &file, &store).is_err());
            assert_eq!(store.list().unwrap().len(), after_ggg);
        }
        assert!(import(&release, &scratch.join("missing.build"), &store).is_err());

        let pob = [
            (br#"<PathOfBuilding2><Build className="Witch" ascendClassName="Lich" level="92"/><Items><Item id="1">source note</Item><ItemSet id="1"><Slot name="Weapon 1" itemId="1"/></ItemSet></Items><Skills><SkillSet id="1"><Skill><Gem gemId="Metadata/Items/Gems/SkillGemSkeletalBrute" level="20" count="12"/></Skill></SkillSet></Skills><Tree><Spec nodes="49363,90001"/></Tree></PathOfBuilding2>"#.as_slice(), "Witch", "Lich", true),
            (br#"<PathOfBuilding2><Build className="Sorceress"/><Tree><Spec treeVersion="0_4"><URL>https://invalid.example/not-an-ownership-record</URL></Spec></Tree></PathOfBuilding2>"#.as_slice(), "Sorceress", "", false),
        ];
        for (input, class, asc, full) in pob {
            let builds::ReferenceImport::Created(b) =
                import_pob(&release, input, "Native matrix PoB", &store).unwrap()
            else {
                panic!("different valid export must create exactly one inert reference")
            };
            assert_eq!((b.class.as_str(), b.ascendancy.as_str()), (class, asc));
            let v = b.model(calc::planned());
            assert_eq!(v["source_format"], "pob2");
            assert!(v["level"].is_null());
            assert_eq!(v["items"], json!([]));
            assert_eq!(v["gems"], json!([]));
            assert!(calc::evaluate(&v).is_err());
            assert!(store.load_workspace(b.id, &release).unwrap().is_none());
            if full {
                let g =
                    &v["import_record"]["skills"]["skill_sets"][0]["skill_groups"][0]["gems"][0];
                assert_eq!(g["catalog_id"], "Metadata/Items/Gems/SkillGemSkeletalBrute");
                assert_eq!(g["count"], 12);
                assert_eq!(v["tree"], json!([{"id":"49363"}]));
                assert_eq!(v["import_record"]["unresolved_nodes"], 1);
            } else {
                assert!(v["import_record"]["equipment"].is_null());
                assert!(v["import_record"]["skills"].is_null());
                assert!(v["reference"]["planning_level"].is_null());
                assert_eq!(v["tree"], json!([]));
                assert_eq!(
                    v["import_record"]["passives"]["specs"][0]["has_legacy_url"],
                    true
                );
                assert!(!v.to_string().contains("invalid.example"));
            }
            let next = store
                .import_backup(&store.export_backup(b.id).unwrap())
                .unwrap();
            assert_eq!(
                next.model(calc::planned())["import_record"],
                v["import_record"]
            );
        }
        let builds::ReferenceImport::Created(empty) = import_pob(
            &release,
            br#"<PathOfBuilding2><Build className="Witch"/><Skills/></PathOfBuilding2>"#,
            "Explicitly empty PoB",
            &store,
        )
        .unwrap() else {
            panic!("explicit empty section is a valid new import")
        };
        let empty = empty.model(calc::planned());
        assert_eq!(
            empty["import_record"]["skills"]["legacy_skill_groups"],
            json!([])
        );
        assert_eq!(empty["import_record"]["skills"]["skill_sets"], json!([]));
        let count = store.list().unwrap().len();
        for bad in [
            br#"<PathOfBuilding2><Build/></PathOfBuilding2>"#.as_slice(),
            br#"<PathOfBuilding2><Build className="Unmapped"/></PathOfBuilding2>"#.as_slice(),
            br#"<PathOfBuilding2><Build className="Witch" ascendClassName="Oracle"/></PathOfBuilding2>"#.as_slice(),
            br#"<PathOfBuilding2><Build className="Witch"/>"#.as_slice(),
            b"https://maxroll.gg/poe2/pob/unknown".as_slice(),
        ] {
            assert!(import_pob(&release, bad, "invalid", &store).is_err());
            assert_eq!(store.list().unwrap().len(), count);
        }
        assert_eq!(store.active().unwrap(), owner.id);
        assert_eq!(store.export_backup(owner.id).unwrap(), owner_before);
    }
    #[test]
    fn utc_rfc3339_formats_known_epochs() {
        assert_eq!(utc_rfc3339(0), "1970-01-01T00:00:00Z");
        // Century leap day: 2000 is a leap year, 1900 and 2100 are not.
        assert_eq!(utc_rfc3339(951_782_400), "2000-02-29T00:00:00Z");
        assert_eq!(utc_rfc3339(1_704_067_200), "2024-01-01T00:00:00Z");
        assert_eq!(utc_rfc3339(1_704_153_600), "2024-01-02T00:00:00Z");
        assert_eq!(utc_rfc3339(1_704_074_400), "2024-01-01T02:00:00Z");
    }
    #[test]
    fn pob_provenance_distinguishes_file_from_pasted_imports() {
        let release = catalog::default_release();
        let store = builds::Store::memory().unwrap();
        let dir = std::env::temp_dir().join(format!(
            "exile-provenance-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        std::fs::create_dir(&dir).unwrap();
        struct Remove(std::path::PathBuf);
        impl Drop for Remove {
            fn drop(&mut self) {
                let _ = std::fs::remove_dir_all(&self.0);
            }
        }
        let _guard = Remove(dir.clone());
        let file = dir.join("captured export.xml");
        let xml = br#"<PathOfBuilding2><Build className="Witch" ascendClassName="Infernalist"/></PathOfBuilding2>"#;
        std::fs::write(&file, xml).unwrap();
        let bytes = std::fs::read(&file).unwrap();
        let builds::ReferenceImport::Created(from_file) =
            import_pob_reference(&release, &bytes, "Fallback", &store, None, Some(&file)).unwrap()
        else {
            panic!("a file import must create a reference")
        };
        let v = from_file.model(calc::planned());
        assert_eq!(v["reference"]["source_file"], json!("captured export.xml"));
        let at = v["reference"]["imported_at"].as_str().unwrap();
        assert_eq!(at.len(), 20);
        assert!(at.ends_with('Z') && at.contains('T'));
        // The directory (and with it any user name) never enters the model.
        assert!(!v.to_string().contains(&dir.display().to_string()));
        // Pasted bytes keep source_file null but still record the event.
        let builds::ReferenceImport::Created(pasted) = import_pob(
            &release,
            br#"<PathOfBuilding2><Build className="Sorceress"/></PathOfBuilding2>"#,
            "Pasted",
            &store,
        )
        .unwrap() else {
            panic!("a paste import must create a reference")
        };
        let p = pasted.model(calc::planned());
        assert!(p["reference"]["source_file"].is_null());
        assert!(p["reference"]["imported_at"].as_str().is_some());
        // Backup round-trips preserve the provenance record exactly.
        let next = store
            .import_backup(&store.export_backup(from_file.id).unwrap())
            .unwrap();
        let n = next.model(calc::planned());
        assert_eq!(n["reference"]["source_file"], v["reference"]["source_file"]);
        assert_eq!(n["reference"]["imported_at"], v["reference"]["imported_at"]);
        // Reference imports never take over the active build.
        assert_eq!(store.active().unwrap(), 0);
    }
}

#[cfg(test)]
mod official_bridge_tests {
    use super::*;

    /// The official Titan Warrior example (GGG developer docs), same pinned
    /// fixture as crates/imports/tests — this drives the REAL desktop import
    /// flow against the official bytes on a disposable store.
    const TITAN: &[u8] = include_bytes!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../crates/imports/tests/fixtures/ggg-official-titan-warrior-v1.build"
    ));

    #[test]
    fn official_example_resolves_and_imports_end_to_end() {
        let release = catalog::default_release();
        // Real Lookup against the pinned seed: every official passive resolves.
        let lookup = Lookup::new(&release).unwrap();
        let data = imports::parse_ggg(TITAN, &lookup).unwrap();
        let ps = data.passives.clone().unwrap();
        assert_eq!(ps.len(), 34);
        assert!(ps.iter().all(|p| matches!(p.node_id, Resolution::Exact(_))));
        // Store flow on a disposable store — the owner store is untouched.
        let dir = std::env::temp_dir().join(format!(
            "exile-loom-bridge-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("titan.build");
        std::fs::write(&file, TITAN).unwrap();
        let store = builds::Store::open(&dir.join("store.sqlite")).unwrap();
        let out = import(&release, &file, &store).expect("official example must import");
        match out {
            builds::ReferenceImport::Created(b) => {
                assert_eq!(b.name, "Titan Warrior");
                assert_eq!(b.class, "Warrior");
            }
            _ => panic!("expected a created reference import"),
        }
        let _ = std::fs::remove_dir_all(&dir);
    }
}
