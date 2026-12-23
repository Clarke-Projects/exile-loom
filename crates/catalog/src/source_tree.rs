//! Versioned passive-graph input validation. The physical node hashes are
//! identities; group ordinals are local to this source version. Preserve
//! the original orbit and spline coordinates rather than guessing geometry.
//! Class variants are a separate required source, not interchangeable with
//! the physical graph or alternative ascendancy mappings.
use serde_json::{Value, json};
use std::collections::{BTreeMap, BTreeSet};

pub fn normalize(tree: &Value, characters: &Value, ascendancies: &Value) -> Result<Value, String> {
    let source = tree["passives"]
        .as_object()
        .ok_or("Missing passive definitions.")?;
    let groups = tree["groups"]
        .as_array()
        .ok_or("Missing physical groups.")?;
    let radii = tree["orbit_radii"]
        .as_array()
        .ok_or("Missing orbit radii.")?;
    let sizes = tree["skills_per_orbit"]
        .as_array()
        .ok_or("Missing orbit sizes.")?;
    if source.is_empty()
        || groups.is_empty()
        || radii.is_empty()
        || radii.len() != sizes.len()
        || radii
            .iter()
            .any(|v| !v.as_f64().is_some_and(|x| x.is_finite() && x >= 0.))
        || sizes.iter().any(|v| !v.as_u64().is_some_and(|x| x > 0))
    {
        return Err("Invalid passive graph geometry inventory.".into());
    }
    let asc = ascendancies
        .as_object()
        .ok_or("Missing ascendancy definitions.")?;
    let chars = characters
        .as_array()
        .ok_or("Missing character definitions.")?;
    let mut ids = BTreeSet::new();
    let mut names = BTreeSet::new();
    for c in chars {
        if !ids.insert(c["integer_id"].as_u64().ok_or("Missing class ID.")?)
            || !names.insert(
                c["name"]
                    .as_str()
                    .filter(|s| !s.is_empty())
                    .ok_or("Missing class name.")?,
            )
        {
            return Err("Duplicate character identity.".into());
        }
    }
    if ids.is_empty() || asc.is_empty() {
        return Err("Empty character inventory.".into());
    }
    let mut nodes = BTreeMap::new();
    let mut edges = BTreeSet::new();
    let mut self_edges = BTreeSet::new();
    for (group_index, group) in groups.iter().enumerate() {
        for axis in ["x", "y"] {
            if !group[axis].as_f64().is_some_and(f64::is_finite) {
                return Err("Invalid group position.".into());
            }
        }
        let members = group["passives"]
            .as_array()
            .ok_or("Missing group members.")?;
        if members.is_empty() {
            return Err("Empty physical group.".into());
        }
        for m in members {
            let hash = m["hash"].as_u64().ok_or("Missing physical node hash.")?;
            let n = source
                .get(&hash.to_string())
                .ok_or("Physical node definition missing.")?;
            if n["hash"].as_u64() != Some(hash)
                || !n["id"].as_str().is_some_and(|s| !s.is_empty())
                || !n["stat_text"].is_array()
                || !n["stats"].is_object()
            {
                return Err("Invalid passive definition.".into());
            }
            if let Some(a) = n.get("ascendancy")
                && !a.as_str().is_some_and(|a| asc.contains_key(a))
            {
                return Err("Unknown passive ascendancy.".into());
            }
            let orbit = m["radius"]
                .as_u64()
                .and_then(|v| usize::try_from(v).ok())
                .ok_or("Missing orbit.")?;
            let slot = m["position_clockwise"]
                .as_u64()
                .ok_or("Missing orbit position.")?;
            if sizes
                .get(orbit)
                .and_then(Value::as_u64)
                .is_none_or(|s| slot >= s)
            {
                return Err("Passive orbit position out of range.".into());
            }
            let connections = m["connections"]
                .as_array()
                .ok_or("Missing passive connections.")?;
            let splines = m["splines"]
                .as_array()
                .ok_or("Missing passive spline list.")?;
            if connections.len() != splines.len() || splines.iter().any(|s| s.as_i64().is_none()) {
                return Err("Invalid passive spline inventory.".into());
            }
            for e in connections {
                let to = e.as_u64().ok_or("Invalid connection hash.")?;
                if !source.contains_key(&to.to_string()) {
                    return Err("Dangling passive connection.".into());
                }
                if hash == to {
                    self_edges.insert(hash);
                } else {
                    edges.insert((hash.min(to), hash.max(to)));
                }
            }
            if nodes
                .insert(
                    hash,
                    json!({"group":group_index,"geometry":m,"definition":n}),
                )
                .is_some()
            {
                return Err("Duplicate physical passive hash.".into());
            }
        }
    }
    if nodes.len() != source.len() {
        return Err("Passive definitions and physical node inventory differ.".into());
    }
    let roots = tree["roots"].as_array().ok_or("Missing root nodes.")?;
    if roots.is_empty()
        || roots
            .iter()
            .any(|r| !r.as_u64().is_some_and(|id| nodes.contains_key(&id)))
    {
        return Err("Invalid root references.".into());
    }
    let mut overrides = BTreeMap::new();
    for (id, a) in asc {
        let Some(p) = a.get("passive_overrides") else {
            continue;
        };
        let base = a["overrides_ascendancy"]
            .as_str()
            .filter(|base| asc.contains_key(*base))
            .ok_or("Missing base ascendancy.")?;
        for entry in p.as_array().ok_or("Invalid ascendancy override table.")? {
            let from = entry["from_hash"]
                .as_u64()
                .ok_or("Missing override origin.")?;
            let to = &entry["to_passive"];
            if source
                .get(&from.to_string())
                .is_none_or(|n| n["ascendancy"].as_str() != Some(base))
                || to.get("ascendancy").is_some_and(|v| v.as_str() != Some(id))
                || to["hash"].as_u64().is_none()
                || !to["id"].is_string()
                || !to["stats"].is_object()
                || !to["stat_text"].is_array()
            {
                return Err("Invalid ascendancy replacement reference.".into());
            }
            if overrides
                .insert(format!("{id}:{from}"), entry.clone())
                .is_some()
            {
                return Err("Duplicate ascendancy replacement.".into());
            }
        }
    }
    Ok(json!({
        "schema":"source-passive-geometry-v1",
        "nodes":nodes, "groups":groups, "edges":edges, "source_self_connections":self_edges,
        "roots":roots,"orbit_radii":radii,"skills_per_orbit":sizes,
        "characters":characters,"ascendancies":ascendancies,"ascendancy_overrides":overrides,
        "class_override_table_present":false
    }))
}

/// Persist exact normalized graph evidence without activating it. An existing
/// projection is compared byte-for-byte to a fresh normalization of the source.
pub fn stage(
    target: &std::path::Path,
    version: &str,
    hash: &str,
    graph: &Value,
) -> Result<usize, String> {
    use std::io::Write;
    let count = graph["nodes"]
        .as_object()
        .ok_or("Missing normalized nodes.")?
        .len();
    if count == 0 || hash.len() != 64 || !hash.bytes().all(|b| b.is_ascii_hexdigit()) {
        return Err("Missing exact graph source receipt.".into());
    }
    let raw = serde_json::to_vec(&json!({"version":version,"source_sha256":hash,"graph":graph}))
        .map_err(|e| e.to_string())?;
    if target.exists() {
        let m = std::fs::symlink_metadata(target).map_err(|e| e.to_string())?;
        if !m.is_file()
            || m.len() != raw.len() as u64
            || std::fs::read(target).map_err(|e| e.to_string())? != raw
        {
            return Err("Existing graph projection differs from verified source.".into());
        }
        return Ok(count);
    }
    let dir = target.parent().ok_or("Missing graph staging directory.")?;
    let tmp = dir.join(format!(".tree-source-{}.tmp", std::process::id()));
    let mut file = std::fs::OpenOptions::new()
        .create_new(true)
        .write(true)
        .open(&tmp)
        .map_err(|e| e.to_string())?;
    let result = (|| {
        file.write_all(&raw)?;
        file.sync_all()?;
        std::fs::hard_link(&tmp, target)
    })();
    let _ = std::fs::remove_file(tmp);
    result.map_err(|e| e.to_string())?;
    Ok(count)
}

/// The official planner export supplies the authoritative class effects
/// and display geometry, while the verified game-source graph independently
/// checks its physical identities and all edges. The export can deliberately
/// omit unreleased client nodes; record those exclusions, never synthesize
/// them or create allocation paths to them.
pub fn reconcile_official(official: &Value, source: &Value) -> Result<Value, String> {
    let nodes = official["nodes"]
        .as_object()
        .ok_or("Missing official nodes.")?;
    let raw = source["nodes"]
        .as_object()
        .ok_or("Missing client graph nodes.")?;
    let effects = official["skillOverrides"]
        .as_object()
        .ok_or("Missing official class effects.")?;
    let classes = official["classes"]
        .as_array()
        .ok_or("Missing official classes.")?;
    let source_classes = source["characters"]
        .as_array()
        .ok_or("Missing source classes.")?;
    let mut name_set = BTreeSet::new();
    let mut class_pairs = 0;
    let mut alternate_pairs = 0;
    let mut audit_exclusions = vec![];
    let mut official_edges = BTreeSet::new();
    for (id, node) in nodes {
        if id != "root" {
            let hash = id
                .parse::<u64>()
                .map_err(|_| "Invalid official node hash.")?;
            let physical = raw
                .get(id)
                .ok_or("Official node does not exist in exact client graph.")?;
            if node["skill"].as_u64() != Some(hash)
                || node
                    .get("id")
                    .filter(|v| !v.is_null())
                    .is_some_and(|v| v != &physical["definition"]["id"])
            {
                return Err(format!(
                    "Official and client passive identities disagree at {id}."
                ));
            }
        }
        for kind in ["in", "out"] {
            for dest in node[kind].as_array().ok_or("Missing official edge list.")? {
                let dest = dest.as_str().ok_or("Invalid official edge destination.")?;
                if !nodes.contains_key(dest) {
                    return Err("Dangling official edge.".into());
                }
                if id != "root" && dest != "root" && id != dest {
                    let a = id.as_str().min(dest);
                    let b = id.as_str().max(dest);
                    official_edges.insert((a.to_owned(), b.to_owned()));
                }
            }
        }
    }
    let raw_edges = source["edges"]
        .as_array()
        .ok_or("Missing exact client graph edges.")?
        .iter()
        .map(|edge| {
            let a = edge[0].as_u64().ok_or("Invalid source edge.")?.to_string();
            let b = edge[1].as_u64().ok_or("Invalid source edge.")?.to_string();
            Ok(if a <= b { (a, b) } else { (b, a) })
        })
        .collect::<Result<BTreeSet<_>, String>>()?;
    let common_edges = raw_edges
        .iter()
        .filter(|(a, b)| nodes.contains_key(a) && nodes.contains_key(b))
        .cloned()
        .collect::<BTreeSet<_>>();
    if common_edges != official_edges {
        return Err("Official planner and exact client graph topology disagree.".into());
    }
    let roots = source["roots"]
        .as_array()
        .ok_or("Missing source roots.")?
        .iter()
        .map(|v| {
            v.as_u64()
                .map(|n| n.to_string())
                .ok_or("Invalid source root.")
        })
        .collect::<Result<BTreeSet<_>, _>>()?;
    let official_roots = nodes
        .get("root")
        .and_then(|n| n["out"].as_array())
        .ok_or("Missing official root.")?
        .iter()
        .map(|v| v.as_str().map(str::to_owned).ok_or("Invalid planner root."))
        .collect::<Result<BTreeSet<_>, _>>()?;
    if roots != official_roots {
        return Err("Official and client class roots differ.".into());
    }
    for c in classes {
        let name = c["name"].as_str().ok_or("Missing class identity.")?;
        if !name_set.insert(name) || !source_classes.iter().any(|r| r["name"] == name) {
            return Err("Unknown or duplicate official class.".into());
        }
        for (physical, effect) in crate::override_pairs(c).map_err(|e| e.to_string())? {
            class_pairs += 1;
            if !effects.contains_key(&effect) {
                return Err("Missing official class effect.".into());
            }
            if !nodes.contains_key(&physical) {
                if raw.contains_key(&physical)
                    || !crate::AUDITED_OVERRIDE_EXCLUSIONS
                        .iter()
                        .any(|(c, p, e)| *c == name && *p == physical && *e == effect)
                {
                    return Err("Unexpected absent official class override node.".into());
                }
                audit_exclusions.push(json!({"class":name,"node":physical,"effect":effect}));
                continue;
            }
            if nodes[&physical].get("ascendancyId").is_some() {
                return Err("Class override incorrectly targets an ascendancy.".into());
            }
        }
        for panel in c["ascendancies"]
            .as_array()
            .ok_or("Missing ascendancy list.")?
        {
            let id = panel["id"].as_str().ok_or("Missing ascendancy identity.")?;
            for (physical, effect) in crate::override_pairs(panel).map_err(|e| e.to_string())? {
                alternate_pairs += 1;
                let physical_node = nodes
                    .get(&physical)
                    .ok_or("Missing official alternate ascendancy physical node.")?;
                if !effects.contains_key(&effect) {
                    return Err("Missing alternate ascendancy effect.".into());
                }
                let client = source["ascendancy_overrides"]
                    .get(format!("{id}:{physical}"))
                    .ok_or("Missing exact source alternate ascendancy mapping.")?;
                if client["to_passive"]["hash"]
                    .as_u64()
                    .map(|n| n.to_string())
                    .as_deref()
                    != Some(effect.as_str())
                    || physical_node["ascendancyId"]
                        != source["ascendancies"][id]["overrides_ascendancy"]
                {
                    return Err("Official and source alternative ascendancy differ.".into());
                }
            }
        }
    }
    if name_set.len() != source_classes.len()
        || alternate_pairs
            != source["ascendancy_overrides"]
                .as_object()
                .ok_or("Invalid alternate source mapping.")?
                .len()
    {
        return Err("Official tree class/alternate mapping inventory differs.".into());
    }
    let omitted = raw
        .keys()
        .filter(|id| !nodes.contains_key(*id))
        .cloned()
        .collect::<Vec<_>>();
    Ok(
        json!({"official_nodes":nodes.len(),"common_edges":official_edges.len(),"classes":classes.len(),
        "class_pairs":class_pairs,"alternate_pairs":alternate_pairs,"override_effects":effects.len(),
        "audited_absent_pairs":audit_exclusions,"client_only_excluded_nodes":omitted,
        "class_override_table_present":true}),
    )
}

pub(crate) fn official_tree_fingerprint(path: &std::path::Path) -> crate::Result<String> {
    use sha2::{Digest, Sha256};
    let db = crate::read_only(path)?;
    if db.query_row("PRAGMA quick_check", [], |r| r.get::<_, String>(0))? != "ok" {
        return Err("Official tree SQLite integrity check failed.".into());
    }
    let mut h = Sha256::new();
    for (key, query) in [
        (
            "nodes",
            "SELECT id,name,x,y,kind,ascendancy,raw FROM nodes ORDER BY id COLLATE BINARY",
        ),
        (
            "edges",
            "SELECT a,b FROM edges ORDER BY a COLLATE BINARY,b COLLATE BINARY",
        ),
        (
            "groups",
            "SELECT id,raw FROM groups ORDER BY id COLLATE BINARY",
        ),
        (
            "class_index",
            "SELECT name,raw FROM class_index ORDER BY name COLLATE BINARY",
        ),
        (
            "skill_overrides",
            "SELECT id,raw FROM skill_overrides ORDER BY id COLLATE BINARY",
        ),
    ] {
        crate::semantic::table(&db, &mut h, key, query)?;
    }
    Ok(format!("{:x}", h.finalize()))
}

pub fn stage_official(
    target: &std::path::Path,
    official: &Value,
    graph: &Value,
    official_sha: &str,
) -> crate::Result<Value> {
    let identity = reconcile_official(official, graph)?;
    if official_sha.len() != 64 || !official_sha.bytes().all(|b| b.is_ascii_hexdigit()) {
        return Err("Missing exact official tree source SHA.".into());
    }
    let parent = target
        .parent()
        .ok_or("Missing official tree staging parent.")?;
    let temp = parent.join(format!(".official-native-tree-{}", std::process::id()));
    std::fs::create_dir(&temp)?;
    let result = (|| -> crate::Result<Value> {
        crate::write_tree(&temp, official)?;
        let fingerprint = official_tree_fingerprint(&temp.join("tree-graph.sqlite"))?;
        let receipt = json!({"identity":identity,"official_sha256":official_sha,"semantic_sha256":fingerprint});
        if target.exists() {
            if official_tree_fingerprint(&target.join("tree-graph.sqlite"))? != fingerprint
                || serde_json::from_slice::<Value>(&std::fs::read(target.join("receipt.json"))?)?
                    != receipt
            {
                return Err("Existing native official tree differs from rederived source.".into());
            }
        } else {
            std::fs::write(
                temp.join("receipt.json"),
                serde_json::to_vec_pretty(&receipt)?,
            )?;
            std::fs::rename(&temp, target)?;
        }
        Ok(receipt)
    })();
    if temp.exists() {
        let _ = std::fs::remove_dir_all(&temp);
    }
    result
}

/// Resolve an authenticated, staged current tree through the same resolver
/// as active historical builds. This is a source-preview verification path;
/// it does not mark the complete catalog or calculation engine active.
pub fn resolve_verified_stage(
    target: &std::path::Path,
    official: &Value,
    graph: &Value,
    official_sha: &str,
    class: &str,
    ascendancy: Option<&str>,
) -> crate::Result<crate::Tree> {
    // Re-derive native semantic rows from both authoritative inputs and
    // verify byte-independent content before any resolver use.
    let receipt = stage_official(target, official, graph, official_sha)?;
    if receipt["identity"]["class_override_table_present"] != true {
        return Err("Missing verified current class effect table.".into());
    }
    let overrides = crate::skill_overrides_rows(&target.join("tree-graph.sqlite"))?
        .ok_or("Missing verified override rows.")?;
    crate::resolve_tree_for(
        target,
        class,
        ascendancy,
        &overrides,
        crate::AUDITED_OVERRIDE_EXCLUSIONS,
        &|id| {
            graph["ascendancies"][id]["overrides_ascendancy"]
                .as_str()
                .unwrap_or(id)
                .to_owned()
        },
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn exact_graph_and_invalid_references() {
        let mut tree = json!({"passives":{"1":{"hash":1,"id":"a","stat_text":[],"stats":{}},"2":{"hash":2,"id":"b","stat_text":[],"stats":{}}},
            "groups":[{"x":0,"y":0,"passives":[{"hash":1,"radius":0,"position_clockwise":0,"connections":[2,1],"splines":[0,0]}]},
            {"x":3,"y":5,"passives":[{"hash":2,"radius":0,"position_clockwise":0,"connections":[],"splines":[]}]}],
            "roots":[1],"orbit_radii":[0],"skills_per_orbit":[1]});
        let c = json!([{"integer_id":0,"name":"Witch"}]);
        let a = json!({"Witch1":{}});
        let n = normalize(&tree, &c, &a).unwrap();
        assert_eq!(n["edges"], json!([[1, 2]]));
        assert_eq!(n["source_self_connections"], json!([1]));
        assert_eq!(n["class_override_table_present"], false);
        tree["groups"][0]["passives"][0]["connections"][0] = json!(3);
        assert!(normalize(&tree, &c, &a).is_err());
    }
    #[test]
    #[ignore = "requires independently SHA-verified versioned source fixture"]
    fn actual_source_tree_inventory() {
        let dir =
            std::path::PathBuf::from(std::env::var_os("EXILE_LOOM_SOURCE_TREE_FIXTURE").unwrap());
        let read = |file: &str| {
            serde_json::from_slice::<Value>(&std::fs::read(dir.join(file)).unwrap()).unwrap()
        };
        let graph = normalize(
            &read("Default.min.json"),
            &read("characters.min.json"),
            &read("ascendancies.min.json"),
        )
        .unwrap();
        println!(
            "physical nodes {}, groups {}, edges {}, class rows {}, ascendancy overrides {}",
            graph["nodes"].as_object().unwrap().len(),
            graph["groups"].as_array().unwrap().len(),
            graph["edges"].as_array().unwrap().len(),
            graph["characters"].as_array().unwrap().len(),
            graph["ascendancy_overrides"].as_object().unwrap().len()
        );
        assert_eq!(graph["nodes"].as_object().unwrap().len(), 5631);
        assert_eq!(graph["groups"].as_array().unwrap().len(), 2054);
        assert_eq!(graph["characters"].as_array().unwrap().len(), 12);
        assert_eq!(graph["ascendancy_overrides"].as_object().unwrap().len(), 13);
    }
    #[test]
    #[ignore = "requires verified official and exact client tree fixtures"]
    fn actual_official_and_client_graphs_match() {
        let dir = std::path::PathBuf::from(std::env::var_os("EXILE_VERIFIED_SOURCE_TREE").unwrap());
        let read = |file: &str| {
            serde_json::from_slice::<Value>(&std::fs::read(dir.join(file)).unwrap()).unwrap()
        };
        let graph = normalize(
            &read("tree-normalizer-inputs/Default.min.json"),
            &read("tree-normalizer-inputs/characters.min.json"),
            &read("tree-normalizer-inputs/ascendancies.min.json"),
        )
        .unwrap();
        let official = read("ggg-official-tree-1.0.1/data.json");
        let d = reconcile_official(&official, &graph).unwrap();
        println!("Official/source tree identity: {d}");
        assert_eq!(d["common_edges"], 6630);
        assert_eq!(d["class_pairs"], 223);
        assert_eq!(d["alternate_pairs"], 13);
        assert_eq!(d["override_effects"], 337);
        assert_eq!(d["class_override_table_present"], true);
        let temp = std::env::temp_dir().join(format!("eloom-official-tree-{}", std::process::id()));
        std::fs::create_dir(&temp).unwrap();
        let target = temp.join("graph");
        let receipt = stage_official(&target, &official, &graph, &"a".repeat(64)).unwrap();
        assert_eq!(
            stage_official(&target, &official, &graph, &"a".repeat(64)).unwrap(),
            receipt
        );
        let witch = resolve_verified_stage(
            &target,
            &official,
            &graph,
            &"a".repeat(64),
            "Witch",
            Some("Infernalist"),
        )
        .unwrap();
        let sorc = resolve_verified_stage(
            &target,
            &official,
            &graph,
            &"a".repeat(64),
            "Sorceress",
            None,
        )
        .unwrap();
        let node = |tree: &crate::Tree| {
            tree.nodes
                .iter()
                .find(|r| r.id == "4739")
                .unwrap()
                .raw
                .clone()
        };
        let w: Value = serde_json::from_str(&node(&witch)).unwrap();
        let s: Value = serde_json::from_str(&node(&sorc)).unwrap();
        assert_ne!(w["stats"], s["stats"]);
        assert_eq!(w["skill"], s["skill"]);
        let ab = resolve_verified_stage(
            &target,
            &official,
            &graph,
            &"a".repeat(64),
            "Witch",
            Some("Abyssal Lich"),
        )
        .unwrap();
        let li = resolve_verified_stage(
            &target,
            &official,
            &graph,
            &"a".repeat(64),
            "Witch",
            Some("Lich"),
        )
        .unwrap();
        let n = |t: &crate::Tree| {
            t.nodes
                .iter()
                .find(|r| r.id == "23352")
                .unwrap()
                .name
                .clone()
        };
        assert_ne!(n(&ab), n(&li));
        println!(
            "Actual 1.0.1 Witch/Sorceress #4739: {} vs {}; alternate Lich #23352: {} vs {}",
            w["stats"],
            s["stats"],
            n(&ab),
            n(&li)
        );

        std::fs::remove_dir_all(temp).unwrap();
    }
}
