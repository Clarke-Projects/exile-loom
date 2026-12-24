#![recursion_limit = "256"]
mod actual_reads;
mod backup_tools;
mod craft_tools;
mod filter_generation;
mod filter_tools;
mod gear_reads;
mod http;
mod patch_read;
mod reports;
mod route_reads;
mod saved_reads;

use catalog::Module;
use rusqlite::{Connection, OpenFlags, params};
use serde_json::{Map, Value, json};
use std::collections::BTreeMap;
use std::io::{self, BufRead, Write};
use std::path::{Path, PathBuf};

const FRAME: usize = 16 * 1024;
const REPLY: usize = 128 * 1024;
const CURRENT: &str = "2025-11-25";
const OLDER: &str = "2025-06-18";
const MODULES: [(&str, Module); 9] = [
    ("bases", Module::Bases),
    ("uniques", Module::Uniques),
    ("prefixes", Module::Prefixes),
    ("suffixes", Module::Suffixes),
    ("specials", Module::Specials),
    ("skills", Module::Skills),
    ("supports", Module::Supports),
    ("augments", Module::Augments),
    ("reference", Module::Other),
];

struct Catalog(BTreeMap<&'static str, Connection>, PathBuf, String);
impl Catalog {
    fn open(path: &Path) -> catalog::Result<Self> {
        let identity = catalog::verify_rule_catalog(path)?;
        let mut out = BTreeMap::new();
        for (name, module) in MODULES {
            let db = Connection::open_with_flags(
                path.join(module.file()),
                OpenFlags::SQLITE_OPEN_READ_ONLY,
            )?;
            db.execute_batch(
                "PRAGMA query_only=ON; PRAGMA trusted_schema=OFF; PRAGMA temp_store=MEMORY;",
            )?;
            out.insert(name, db);
        }
        Ok(Self(
            out,
            path.to_path_buf(),
            identity.snapshot().to_owned(),
        ))
    }
    fn lookup(&self, module: &str, mode: &str, value: &str, limit: i64) -> Result<Value, ()> {
        let c = self.0.get(module).ok_or(())?;
        let sql = match mode {
            "id" => "SELECT id,name,category,detail_json FROM entries WHERE id=?1 LIMIT ?2",
            "name" => {
                "SELECT id,name,category,detail_json FROM entries WHERE name=?1 COLLATE NOCASE ORDER BY id LIMIT ?2"
            }
            "namePrefix" => {
                "SELECT id,name,category,NULL FROM entries WHERE name LIKE ?1 ESCAPE '!' ORDER BY name COLLATE NOCASE,id LIMIT ?2"
            }
            _ => return Err(()),
        };
        let term = if mode == "namePrefix" {
            value
                .replace('!', "!!")
                .replace('%', "!%")
                .replace('_', "!_")
                + "%"
        } else {
            value.to_owned()
        };
        let mut stmt = c.prepare(sql).map_err(|_| ())?;
        let mut rows = stmt.query(params![term, limit + 1]).map_err(|_| ())?;
        let mut entries = Vec::new();
        let mut truncated = false;
        while let Some(row) = rows.next().map_err(|_| ())? {
            if entries.len() as i64 == limit {
                truncated = true;
                break;
            }
            let mut item = json!({"id":row.get::<_,String>(0).map_err(|_|())?,
                "name":row.get::<_,String>(1).map_err(|_|())?,"category":row.get::<_,String>(2).map_err(|_|())?});
            if let Some(raw) = row.get::<_, Option<String>>(3).map_err(|_| ())? {
                // A long record can still be found by ID without returning unbounded data.
                if raw.len() <= 4096 {
                    item["detail"] = serde_json::from_str(&raw).map_err(|_| ())?;
                } else {
                    item["detailOmitted"] = "Record exceeds 4 KiB detail limit.".into();
                }
            }
            entries.push(item);
        }
        Ok(
            json!({"module":module,"mode":mode,"dataset":catalog::DATASET,"catalog_release":self.2,"entries":entries,"truncated":truncated}),
        )
    }
}

#[derive(Default, PartialEq, Eq)]
enum Phase {
    #[default]
    Fresh,
    AwaitReady,
    Ready,
}
#[derive(Default)]
struct Server {
    phase: Phase,
    without_calculations: bool,
    with_saved_calculations: bool,
    catalog: Option<Catalog>,
    release: Option<PathBuf>,
    patch_baseline: Option<PathBuf>,
    builds_db: Option<PathBuf>,
    auto_approve: bool,
    client: String,
    filter_upload: filter_tools::Upload,
    backup_upload: backup_tools::Upload,
}
fn err(id: Value, code: i64, message: &str) -> Value {
    json!({"jsonrpc":"2.0","id":id,"error":{"code":code,"message":message}})
}
fn ok(id: Value, result: Value) -> Value {
    json!({"jsonrpc":"2.0","id":id,"result":result})
}
fn tool_result(v: Value) -> Value {
    json!({"content":[{"type":"text","text":v.to_string()}],"structuredContent":v})
}
fn tool_error(msg: &str) -> Value {
    json!({"isError":true,"content":[{"type":"text","text":msg}]})
}
fn obj(v: Option<&Value>) -> Option<Map<String, Value>> {
    match v {
        None => Some(Map::new()),
        Some(Value::Object(m)) => Some(m.clone()),
        _ => None,
    }
}
fn only(m: &Map<String, Value>, keys: &[&str]) -> bool {
    m.keys().all(|k| keys.contains(&k.as_str()))
}
fn valid_id(x: &Value) -> bool {
    x.as_i64().is_some()
        || x.as_u64().is_some()
        || x.as_str()
            .is_some_and(|s| !s.is_empty() && s.len() <= 128 && !s.chars().any(char::is_control))
}
fn bounded(x: &Value, max: usize) -> Option<&str> {
    x.as_str()
        .filter(|s| !s.trim().is_empty() && s.len() <= max && !s.chars().any(char::is_control))
}
fn tools(
    lookup: bool,
    without_calculations: bool,
    builds: bool,
    saved: bool,
    patch_read: bool,
) -> Value {
    fn tool(n: &str, d: &str, p: Value, r: Value) -> Value {
        tool_annotated(n, d, p, r, true)
    }
    fn tool_annotated(n: &str, d: &str, p: Value, r: Value, ro: bool) -> Value {
        json!({"name":n,"description":d,"inputSchema":{"type":"object","properties":p,
            "required":r,"additionalProperties":false},
            "annotations":{"readOnlyHint":ro,"destructiveHint":false,"idempotentHint":ro,"openWorldHint":false}})
    }
    fn op_schema() -> Value {
        json!({"type":"array","maxItems":64,"items":{"type":"object",
            "properties":{
                "op":{"type":"string","enum":builds::proposals::operation_names()},
                "slot":{"type":"string","description":"mainHand, offHand, helmet, body, gloves, boots, belt, amulet, ringLeft, ringRight, lifeFlask, manaFlask, charm1, charm2, charm3"},
                "item_id":{"type":"string","description":"Exact catalog item ID (catalog_lookup, mode id or name)."},
                "node_id":{"type":"string","description":"Node ID from the pinned tree."},
                "level":{"type":["integer","null"],"minimum":1,"maximum":100},
                "points":{"type":"integer","minimum":0,"maximum":999},
                "source":{"enum":["planned","in_game"]},"weapon_set":{"enum":[1,2]},
                "group":{"type":"integer","minimum":0},"socket":{"type":["integer","null"],"minimum":0},
                "gem_id":{"type":["string","null"]},"support_id":{"type":["string","null"]},"monster_id":{"type":["string","null"]},
                "count":{"type":["integer","null"]},"sockets":{"type":["array","null"]},"document":{"type":"object"},
                "variant":{"type":"integer"},"modifier":{"type":"string"},"value":{},"name":{"type":"string"},
                "scope":{"type":"string"},"attribute":{"type":["string","null"]},"choice":{"type":"string"},"reward_id":{"type":"string"},"choice_id":{"type":"string"},"marked":{"type":"boolean"},"path":{"type":"array"},"nodes":{"type":"array"},"set":{"type":"integer"},"shared_pool":{"type":"integer"},"per_set_cap":{"type":"integer"},"from":{"type":"string"},"effect_id":{"type":["integer","null"]},"state":{"type":"string"},"jewel":{"type":"object"},"state_sha":{"type":"string"},"backup":{"type":"object"},"backup_id":{"type":"string"},"field":{"type":"integer"},"displayed_level":{"type":"integer","minimum":1,"maximum":100}},
            "required":["op"],"additionalProperties":false}})
    }
    fn expected_schema() -> Value {
        json!({"type":"object","properties":{"workspace_rev":{"type":"integer","minimum":0},"route_rev":{"type":"integer","minimum":0},"snapshot_sha":{"type":"string"},"campaign_rev":{"type":"integer","minimum":0},"worksheet_rev":{"type":"integer","minimum":0},"metadata_sha":{"type":"string"},"capture_sha":{"type":"string"}},"required":["workspace_rev","route_rev"],"additionalProperties":false})
    }
    let mut list = vec![
        tool(
            "planned_profile",
            "Read the bundled planned profile, not personal build slots or a live game.",
            json!({}),
            json!([]),
        ),
        tool(
            "planned_calculations",
            "Read a native calculation section for the bundled planned profile; conditions returns bounded exact group pages.",
            json!({"section":{"type":"string","enum":reports::SECTIONS},
            "offset":{"type":"integer","minimum":0,"maximum":100000,"description":"Zero-based condition group offset; conditions section only."},
            "limit":{"type":"integer","minimum":1,"maximum":20,"default":5,"description":"Maximum condition groups requested; actual page may be shorter to preserve the protocol bound."},
            "target":{"type":"object","description":"Optional explicit target Armour and effective resistances for skill_damage hits only; missing defences are unknown.",
                "additionalProperties":false,"properties":{
                "armour":{"type":"integer","minimum":0,"maximum":10000000},
                "fire":{"type":"integer","minimum":-200,"maximum":100},
                "cold":{"type":"integer","minimum":-200,"maximum":100},
                "lightning":{"type":"integer","minimum":-200,"maximum":100},
                "chaos":{"type":"integer","minimum":-200,"maximum":100}
            }}}),
            json!(["section"]),
        ),
    ];
    if without_calculations {
        list.pop();
    }
    if lookup {
        list.push(tool("catalog_lookup","Look up literal IDs, exact names or narrow name prefixes in one pinned local catalog module.",
        json!({"module":{"type":"string","enum":MODULES.map(|(n,_)|n)},
                "mode":{"type":"string","enum":["id","name","namePrefix"]},
                "value":{"type":"string","minLength":1,"maxLength":160},
                "limit":{"type":"integer","minimum":1,"maximum":10,"default":5}}),json!(["module","mode","value"])));
    }
    if lookup {
        list.extend(craft_tools::tools());
    }
    if builds {
        let ops = op_schema();
        let expected = expected_schema();
        let note = json!({"type":"string","maxLength":2000});
        list.push(tool("list_builds",
            "List the owner's saved local builds with their current revisions. Read-only: build changes happen only through an owner-approved proposal.",
            json!({}), json!([])));
        list.push(tool("get_build",
            "Read one build: level, equipped base IDs, route summary and the exact workspace/route revisions propose_build_edits must pin.",
            json!({"build_id":{"type":"integer","minimum":0}}), json!(["build_id"])));
        list.push(tool("validate_build",
            "Dry-run a build proposal against the pinned catalog, tree and current revisions. Writes nothing.",
            json!({"kind":{"type":"string","enum":["new_build","edit_build"]},
                "name":{"type":"string","minLength":1,"maxLength":64},
                "class":{"type":"string","maxLength":32},
                "ascendancy":{"type":"string","maxLength":32},
                "copy_source":{"type":"boolean"},
                "budget":{"type":"integer","minimum":0,"maximum":999},
                "build_id":{"type":"integer","minimum":0},
                "expected":expected,"ops":ops,"note":note}),
            json!(["kind","ops"])));
        list.push(tool_annotated("propose_build",
            "Submit a new-build proposal to the owner's inbox. The owner approves or rejects it in the app; nothing is applied without that approval — unless the owner enabled auto-approval in the MCP settings, which applies validated proposals immediately.",
            json!({"name":{"type":"string","minLength":1,"maxLength":64},
                "class":{"type":"string","maxLength":32},
                "ascendancy":{"type":"string","maxLength":32},
                "copy_source":{"type":"boolean"},
                "budget":{"type":"integer","minimum":0,"maximum":999},
                "ops":ops,"note":note}),
            json!(["ops"]), false));
        list.push(tool_annotated("propose_build_edits",
            "Submit edit operations for an existing build, pinned to the revisions get_build reports. The owner approves or rejects it in the app — unless auto-approval is enabled in the MCP settings, which applies validated proposals immediately.",
            json!({"build_id":{"type":"integer","minimum":0},
                "expected":expected,"ops":ops,"note":note}),
            json!(["build_id","expected","ops"]), false));
        list.push(tool("get_proposal",
            "Read a proposal's status (pending, approved, rejected, applied, failed) and the recorded owner decision.",
            json!({"proposal_id":{"type":"string","minLength":1,"maxLength":96}}), json!(["proposal_id"])));
        list.push(tool("get_native_backup","Read one bounded native backup chunk pinned to the exact saved build lifecycle SHA. No filesystem path.",json!({"build_id":{"type":"integer"},"lifecycle_sha":{"type":"string"},"offset":{"type":"integer","minimum":0}}),json!(["build_id","lifecycle_sha"])));
        list.push(tool_annotated("stage_native_backup","Stage native backup JSON in ordered UTF-8 chunks of at most 2048 bytes. No saved build writes; use upload_id in import_native_backup proposal.",json!({"upload_id":{"type":"string"},"offset":{"type":"integer","minimum":0},"chunk":{"type":"string","maxLength":2048},"complete":{"type":"boolean"}}),json!(["offset","chunk","complete"]),false));
        list.push(tool("get_filter", "Read a bounded UTF-8 chunk and rule headers of the explicitly granted managed filter. Return expected pin for subsequent pages and edits.",
            json!({"target":filter_tools::target(),"expected":filter_tools::expected(),"offset":{"type":"integer","minimum":0},"rule_offset":{"type":"integer","minimum":0}}),json!(["target"])));
        list.push(tool_annotated("stage_filter_text","Stage UTF-8 replacement text in 2048-byte ordered chunks, pinned to the current grant and revision. No copy edits or filesystem writes.",
            json!({"target":filter_tools::target(),"expected":filter_tools::expected(),"upload_id":{"type":"string"},"offset":{"type":"integer","minimum":0},"chunk":{"type":"string","maxLength":2048},"complete":{"type":"boolean"}}),json!(["target","expected","offset","chunk","complete"]),false));
        list.push(tool("simulate_filter","Preview the granted filter's ordered visibility decision using the native conservative matcher.",
            json!({"target":filter_tools::target(),"expected":filter_tools::expected(),"item":filter_tools::simulate_item()}),json!(["target","expected","item"])));
        list.push(tool("validate_filter",
            "Dry-run replacement text, staged upload or sequential rule operations against pinned managed-filter bytes. All rule addresses are one-based header lines in the current intermediate document.",
            json!({"target":filter_tools::target(),"expected":filter_tools::expected(),"text":{"type":"string"},"upload_id":{"type":"string"},"ops":filter_tools::ops()}),json!(["target","expected"])));
        list.push(tool_annotated("propose_filter",
            "Propose replacement text, staged upload or sequential rule operations. Explicit owner approval applies only the managed copy; export is manual.",
            json!({"target":filter_tools::target(),"expected":filter_tools::expected(),"text":{"type":"string"},"upload_id":{"type":"string"},"agent_note":{"type":"string","maxLength":500},"ops":filter_tools::ops()}),json!(["target","expected"]),false));
        list.push(tool(
            "get_filter_proposal",
            "Read a filter proposal's status, target, recorded validation and the owner decision.",
            json!({"proposal_id":{"type":"string","minLength":1,"maxLength":96}}),
            json!(["proposal_id"]),
        ));
    }
    if saved {
        list.push(tool("preview_generated_filter", "Generate a complete read-only native filter draft using the verified catalog, typed styles and audio, optionally pinned to planned gear in an exact saved weapon set. No writes; submit reviewed text using the managed filter workflow.", filter_generation::schema(), json!(["profile"])));
        list.push(tool("explain_saved_stat","Explain one actual saved source/set stat with exact metadata pin and native evidence scope; snapshot section evidence is explicitly labeled.",actual_reads::explain_schema(),json!(["build_id","source","weapon_set","stat","expected"])));
        list.push(tool("compare_saved_builds","Native comparison of two exact source/set scopes or both complete planned builds. Supply metadata pins for each side.",actual_reads::compare_schema(),json!(["from","to","section"])));
        list.push(tool("get_build_state","Read native saved build source/set with exact immutable read pins, bounded equipment, skills, passive/campaign, regex and compatibility pages. Start with metadata.", actual_reads::state_schema(), json!(["build_id","source","weapon_set","section"])));
        list.push(tool("preview_build_calculations","Replay a validated proposal in a disposable native store and compare exact before/after calculation sections without submitting or modifying any saved build.",json!({"proposal":{"type":"object"},"source":{"enum":["planned","in_game"]},"weapon_set":{"enum":["I","II"]},"section":{"type":"string"},"condition_threshold":{"type":"number","exclusiveMinimum":0,"maximum":1000000000},"condition_facts":{"type":"array","items":{"type":"string"}},"condition_target":actual_reads::condition_target_schema(),"offset":{"type":"integer","minimum":0},"limit":{"type":"integer","minimum":1,"maximum":10}}),json!(["proposal","source","weapon_set","section"])));
        list.push(tool("calculate_saved_build","Native calculation for exact saved source and set. Supply expected pins from get_build_state metadata. No inferred whole-build DPS.",actual_reads::calc_schema(),json!(["build_id","source","weapon_set","section","expected"])));
        list.push(tool("calculate_build",
            "Calculate one bounded section of the verified saved workspace sheet for explicit set I/II and revision pins. No whole-build DPS.",
            saved_reads::schema(false), json!(["build_id","weapon_set","expected","section"])));
        list.push(tool(
            "explain_stat",
            "Explain one verified saved workspace stat with the native evidence scope and limits.",
            saved_reads::schema(true),
            json!(["build_id", "weapon_set", "expected", "stat"]),
        ));
        list.push(tool("compare_gear",
            "Compare planned equipment on two explicitly pinned saved builds using the same weapon set and shared slots. No captured gear or DPS.",
            gear_reads::schema(), json!(["from","to","weapon_set"])));
        list.push(tool("preview_passive_route",
            "Preview a bounded connected passive path on the pinned ordinary saved route. Never allocates.",
            route_reads::schema(), json!(["build_id","expected","target_node_id"])));
    }
    if patch_read {
        list.push(tool("get_patch_diff",
            "Compare canonical rows in two explicitly operator-configured verified snapshots. Read-only and not full patch notes.",
            json!({"from_snapshot":{"type":"string","maxLength":128},"to_snapshot":{"type":"string","maxLength":128}}),
            json!(["from_snapshot","to_snapshot"])));
    }
    json!({"tools":list})
}
impl Server {
    fn receive(&mut self, req: Value) -> Option<Value> {
        let Some(m) = req.as_object() else {
            return Some(err(Value::Null, -32600, "Invalid request."));
        };
        let id = m.get("id").cloned().unwrap_or(Value::Null);
        let method = m.get("method").and_then(Value::as_str);
        if m.get("jsonrpc").and_then(Value::as_str) != Some("2.0")
            || method.is_none()
            || !only(m, &["jsonrpc", "id", "method", "params"])
            || (m.contains_key("id") && !valid_id(&id))
        {
            return Some(err(Value::Null, -32600, "Invalid request."));
        }
        let method = method.unwrap_or_default();
        let args = obj(m.get("params"));
        if !m.contains_key("id") {
            if method == "notifications/initialized"
                && args.as_ref().is_some_and(|a| only(a, &["_meta"]))
                && self.phase == Phase::AwaitReady
            {
                self.phase = Phase::Ready;
            }
            return None;
        }
        let Some(p) = args else {
            return Some(err(id, -32602, "Invalid params."));
        };
        if p.get("_meta").is_some_and(|x| !x.is_object()) {
            return Some(err(id, -32602, "Invalid params."));
        }
        let result = match method {
            "initialize" => {
                let info = p.get("clientInfo");
                if !only(
                    &p,
                    &["protocolVersion", "capabilities", "clientInfo", "_meta"],
                ) || !p.get("capabilities").is_some_and(Value::is_object)
                    || !info.is_some_and(|v| {
                        bounded(&v["name"], 128).is_some() && bounded(&v["version"], 128).is_some()
                    })
                    || p.get("protocolVersion")
                        .and_then(|v| bounded(v, 32))
                        .is_none()
                {
                    return Some(err(id, -32602, "Invalid initialize params."));
                }
                if self.phase != Phase::Fresh {
                    return Some(err(id, -32600, "Session already initialized."));
                }
                self.phase = Phase::AwaitReady;
                if let Some(name) = info.and_then(|v| bounded(&v["name"], 128)) {
                    self.client = name.to_owned();
                }
                let version = if p["protocolVersion"] == OLDER {
                    OLDER
                } else {
                    CURRENT
                };
                json!({"protocolVersion":version,"capabilities":{"tools":{}},"serverInfo":{
                    "name":"demon-planner-mcp","version":env!("CARGO_PKG_VERSION")}})
            }
            "ping" if only(&p, &["_meta"]) => json!({}),
            "ping" => return Some(err(id, -32602, "Invalid params.")),
            "tools/list" | "tools/call" if self.phase != Phase::Ready => {
                return Some(err(id, -32002, "Session not initialized."));
            }
            "tools/list" => {
                if !only(&p, &["_meta", "cursor"]) || p.contains_key("cursor") {
                    return Some(err(id, -32602, "No pagination cursor is supported."));
                }
                tools(
                    self.catalog.is_some(),
                    self.without_calculations,
                    self.release.is_some() && self.builds_db.is_some(),
                    self.saved_reads_ready(),
                    self.patch_baseline.is_some(),
                )
            }
            "tools/call" => {
                if !only(&p, &["_meta", "name", "arguments"]) {
                    return Some(err(id, -32602, "Invalid tool params."));
                }
                let name = p.get("name").and_then(|v| bounded(v, 64));
                let Some(a) = obj(p.get("arguments")) else {
                    return Some(err(id, -32602, "Invalid tool arguments."));
                };
                match name {
                    Some("planned_profile") if a.is_empty() => tool_result(reports::profile()),
                    Some("planned_calculations")
                        if !self.without_calculations
                            && only(&a, &["section", "target", "offset", "limit"]) =>
                    {
                        match a
                            .get("section")
                            .and_then(|s| bounded(s, 32))
                            .filter(|n| reports::SECTIONS.contains(n))
                        {
                            Some(n) => {
                                let target = match a.get("target") {
                                    None => None,
                                    Some(v) if n == "skill_damage" => {
                                        let Some(target) =
                                            serde_json::from_value::<calc::target_hit::Defences>(
                                                v.clone(),
                                            )
                                            .ok()
                                            .and_then(|d| d.validate().ok())
                                        else {
                                            return Some(err(
                                                id,
                                                -32602,
                                                "Invalid target defences.",
                                            ));
                                        };
                                        Some(target)
                                    }
                                    Some(_) => {
                                        return Some(err(
                                            id,
                                            -32602,
                                            "Target defences apply only to skill_damage.",
                                        ));
                                    }
                                };
                                let page = if n == "conditions" {
                                    match reports::ConditionPage::from_args(&a) {
                                        Ok(page) => Some(page),
                                        Err(message) => return Some(err(id, -32602, message)),
                                    }
                                } else {
                                    if a.contains_key("offset") || a.contains_key("limit") {
                                        return Some(err(
                                            id,
                                            -32602,
                                            "Pagination applies only to conditions.",
                                        ));
                                    }
                                    None
                                };
                                match reports::calculations(
                                    n,
                                    self.catalog.as_ref().map(|catalog| catalog.1.as_path()),
                                    target,
                                    page,
                                ) {
                                    Ok(v) => tool_result(v),
                                    Err(e) => tool_error(e),
                                }
                            }
                            None => return Some(err(id, -32602, "Unknown calculation section.")),
                        }
                    }
                    Some("catalog_lookup") if self.catalog.is_some() => {
                        if !only(&a, &["module", "mode", "value", "limit"]) {
                            return Some(err(
                                id,
                                -32602,
                                "catalog_lookup accepts only module, mode, value, and optional limit.",
                            ));
                        }
                        let Some(module) = a
                            .get("module")
                            .and_then(|v| bounded(v, 32))
                            .filter(|m| MODULES.iter().any(|(known, _)| known == m))
                        else {
                            return Some(err(
                                id,
                                -32602,
                                "Choose an allowed catalog module from catalog_lookup's tool schema.",
                            ));
                        };
                        let Some(mode) = a
                            .get("mode")
                            .and_then(|v| bounded(v, 16))
                            .filter(|m| ["id", "name", "namePrefix"].contains(m))
                        else {
                            return Some(err(
                                id,
                                -32602,
                                "catalog_lookup mode must be id, name, or namePrefix.",
                            ));
                        };
                        let Some(value) = a.get("value").and_then(|v| bounded(v, 160)) else {
                            return Some(err(
                                id,
                                -32602,
                                "catalog_lookup value must be nonempty text of at most 160 bytes, without control characters.",
                            ));
                        };
                        let Some(limit) = a
                            .get("limit")
                            .map_or(Some(5), Value::as_i64)
                            .filter(|n| (1..=10).contains(n))
                        else {
                            return Some(err(
                                id,
                                -32602,
                                "catalog_lookup limit must be an integer from 1 to 10.",
                            ));
                        };
                        if mode == "namePrefix" && value.trim().chars().count() < 3 {
                            return Some(err(
                                id,
                                -32602,
                                "catalog_lookup namePrefix needs at least three characters.",
                            ));
                        }
                        match self
                            .catalog
                            .as_ref()
                            .unwrap()
                            .lookup(module, mode, value, limit)
                        {
                            Ok(v) => tool_result(v),
                            Err(()) => tool_error("Local catalog lookup failed."),
                        }
                    }
                    Some(name) if craft_tools::handles(name) && self.catalog.is_some() => {
                        let Some(catalog) = self.catalog.as_ref() else {
                            return Some(err(id, -32602, "Missing verified catalog."));
                        };
                        let release = &catalog.1;
                        match craft_tools::call(name, &a, release) {
                            Ok(v) => tool_result(v),
                            Err(e) => tool_error(&e),
                        }
                    }
                    Some("get_patch_diff") if self.patch_baseline.is_some() => {
                        if !only(&a, &["from_snapshot", "to_snapshot"]) {
                            return Some(err(
                                id,
                                -32602,
                                "get_patch_diff accepts only two exact snapshot IDs.",
                            ));
                        }
                        let (Some(from), Some(to)) = (
                            a.get("from_snapshot").and_then(|value| bounded(value, 128)),
                            a.get("to_snapshot").and_then(|value| bounded(value, 128)),
                        ) else {
                            return Some(err(
                                id,
                                -32602,
                                "get_patch_diff requires both exact snapshot IDs.",
                            ));
                        };
                        tool_result(patch_read::patch_diff(
                            self.patch_baseline.as_deref(),
                            self.release.as_deref(),
                            from,
                            to,
                        ))
                    }
                    Some("list_builds") if self.builds_ready() && a.is_empty() => {
                        match self.list_builds() {
                            Ok(v) => tool_result(v),
                            Err(e) => tool_error(&e),
                        }
                    }
                    Some("get_build") if self.builds_ready() => {
                        if !only(&a, &["build_id"]) {
                            return Some(err(id, -32602, "get_build accepts only: build_id."));
                        }
                        match a
                            .get("build_id")
                            .and_then(Value::as_i64)
                            .filter(|n| *n >= 0)
                        {
                            Some(build_id) => match self.get_build(build_id) {
                                Ok(v) => tool_result(v),
                                Err(e) => tool_error(&e),
                            },
                            None => {
                                return Some(err(
                                    id,
                                    -32602,
                                    "\"build_id\" must be a non-negative integer.",
                                ));
                            }
                        }
                    }
                    Some("validate_build") if self.builds_ready() => {
                        if !only(
                            &a,
                            &[
                                "kind",
                                "name",
                                "class",
                                "ascendancy",
                                "copy_source",
                                "budget",
                                "build_id",
                                "expected",
                                "ops",
                                "note",
                            ],
                        ) {
                            return Some(err(
                                id,
                                -32602,
                                "validate_build accepts only: kind, name, class, ascendancy, copy_source, budget, build_id, expected, ops, note.",
                            ));
                        }
                        match self.validate_spec("validate_build", &Value::Object(a.clone())) {
                            Ok(v) => tool_result(v),
                            Err(e) => tool_error(&e),
                        }
                    }
                    Some("propose_build") if self.builds_ready() => {
                        if !only(
                            &a,
                            &[
                                "name",
                                "class",
                                "ascendancy",
                                "copy_source",
                                "budget",
                                "ops",
                                "note",
                            ],
                        ) {
                            return Some(err(
                                id,
                                -32602,
                                "propose_build accepts only: name, class, ascendancy, copy_source, budget, ops, note.",
                            ));
                        }
                        match self.submit_spec("propose_build", &Value::Object(a.clone())) {
                            Ok(v) => tool_result(v),
                            Err(e) => tool_error(&e),
                        }
                    }
                    Some("propose_build_edits") if self.builds_ready() => {
                        if !only(&a, &["build_id", "expected", "ops", "note"]) {
                            return Some(err(
                                id,
                                -32602,
                                "propose_build_edits accepts only: build_id, expected, ops, note.",
                            ));
                        }
                        match self.submit_spec("propose_build_edits", &Value::Object(a.clone())) {
                            Ok(v) => tool_result(v),
                            Err(e) => tool_error(&e),
                        }
                    }
                    Some("stage_native_backup") if self.builds_ready() => {
                        match self.stage_native_backup(&a) {
                            Ok(v) => tool_result(v),
                            Err(e) => tool_error(&e),
                        }
                    }
                    Some("get_native_backup") if self.builds_ready() => {
                        match self.get_native_backup(&a) {
                            Ok(v) => tool_result(v),
                            Err(e) => tool_error(&e),
                        }
                    }
                    Some("get_filter") if self.builds_ready() => match self.filter_read(&a) {
                        Ok(v) => tool_result(v),
                        Err(e) => tool_error(&e),
                    },
                    Some("stage_filter_text") if self.builds_ready() => match self.stage_filter(&a)
                    {
                        Ok(v) => tool_result(v),
                        Err(e) => tool_error(&e),
                    },
                    Some("simulate_filter") if self.builds_ready() => {
                        match self.filter_simulate(&a) {
                            Ok(v) => tool_result(v),
                            Err(e) => tool_error(&e),
                        }
                    }
                    Some("validate_filter" | "propose_filter") if self.builds_ready() => {
                        let submit = p["name"] == "propose_filter";
                        if !only(
                            &a,
                            &[
                                "target",
                                "expected",
                                "text",
                                "ops",
                                "upload_id",
                                "agent_note",
                            ],
                        ) {
                            return Some(err(id, -32602, "Unknown filter edit field."));
                        }
                        match self.filter_edit(&a, submit) {
                            Ok(v) => tool_result(v),
                            Err(e) => tool_error(&e),
                        }
                    }
                    Some("get_filter_proposal") if self.builds_ready() => {
                        if !only(&a, &["proposal_id"]) {
                            return Some(err(
                                id,
                                -32602,
                                "get_filter_proposal accepts only: proposal_id.",
                            ));
                        }
                        let dir =
                            builds::filter_proposals::inbox_dir(self.builds_db.as_ref().unwrap());
                        let pid = a
                            .get("proposal_id")
                            .and_then(Value::as_str)
                            .unwrap_or_default();
                        match self.open_read_store().and_then(|store| {
                            builds::filter_proposals::get_filter_status(&store, &dir, pid)
                        }) {
                            Ok(Some(doc)) => tool_result(json!({"proposal": doc})),
                            Ok(None) => tool_error(&format!(
                                "Proposal \"{}\" does not exist.",
                                a.get("proposal_id").and_then(Value::as_str).unwrap_or("")
                            )),
                            Err(e) => tool_error(&e),
                        }
                    }
                    Some("preview_build_calculations") if self.saved_reads_ready() => {
                        match self.preview_calculations(&a) {
                            Ok(v) => tool_result(v),
                            Err(e) => tool_error(&e),
                        }
                    }
                    Some("explain_saved_stat") if self.saved_reads_ready() => {
                        match self.open_read_store().and_then(|store| {
                            actual_reads::explain(&store, self.release_path(), &a)
                        }) {
                            Ok(v) => tool_result(v),
                            Err(e) => tool_error(&e),
                        }
                    }
                    Some("preview_generated_filter") if self.saved_reads_ready() => {
                        match self.open_read_store().and_then(|store| {
                            filter_generation::preview(&store, self.release_path(), &a)
                        }) {
                            Ok(v) => tool_result(v),
                            Err(e) => tool_error(&e),
                        }
                    }
                    Some("compare_saved_builds") if self.saved_reads_ready() => {
                        match self.open_read_store().and_then(|store| {
                            actual_reads::compare(&store, self.release_path(), &a)
                        }) {
                            Ok(v) => tool_result(v),
                            Err(e) => tool_error(&e),
                        }
                    }
                    Some(name @ ("get_build_state" | "calculate_saved_build"))
                        if self.saved_reads_ready() =>
                    {
                        let outcome = self.open_read_store().and_then(|store| {
                            if name == "get_build_state" {
                                actual_reads::state(&store, self.release_path(), &a)
                            } else {
                                actual_reads::calculate(&store, self.release_path(), &a)
                            }
                        });
                        match outcome {
                            Ok(v) => tool_result(v),
                            Err(e) => tool_error(&e),
                        }
                    }
                    Some("preview_passive_route") if self.saved_reads_ready() => {
                        let outcome = self
                            .open_read_store()
                            .and_then(|store| route_reads::read(&store, self.release_path(), &a));
                        match outcome {
                            Ok(value) => tool_result(value),
                            Err(e) => tool_error(&e),
                        }
                    }
                    Some("compare_gear") if self.saved_reads_ready() => {
                        let outcome = self
                            .open_read_store()
                            .and_then(|store| gear_reads::compare(&store, self.release_path(), &a));
                        match outcome {
                            Ok(value) => tool_result(value),
                            Err(e) => tool_error(&e),
                        }
                    }
                    Some(name @ ("calculate_build" | "explain_stat"))
                        if self.saved_reads_ready() =>
                    {
                        let outcome = self.open_read_store().and_then(|store| {
                            saved_reads::read(
                                &store,
                                self.release_path(),
                                &a,
                                name == "explain_stat",
                            )
                        });
                        match outcome {
                            Ok(value) => tool_result(value),
                            Err(e) => tool_error(&e),
                        }
                    }
                    Some("get_proposal") if self.builds_ready() => {
                        if !only(&a, &["proposal_id"]) {
                            return Some(err(
                                id,
                                -32602,
                                "get_proposal accepts only: proposal_id.",
                            ));
                        }
                        match a.get("proposal_id").and_then(|v| bounded(v, 96)) {
                            Some(pid) => match self.get_proposal(pid) {
                                Ok(v) => tool_result(v),
                                Err(e) => tool_error(&e),
                            },
                            None => {
                                return Some(err(
                                    id,
                                    -32602,
                                    "\"proposal_id\" must be a string of 1..=96 characters.",
                                ));
                            }
                        }
                    }
                    _ => return Some(err(id, -32602, "Unknown tool or invalid tool arguments.")),
                }
            }
            _ => return Some(err(id, -32601, "Method not found.")),
        };
        Some(ok(id, result))
    }
}
impl Server {
    fn saved_reads_ready(&self) -> bool {
        self.with_saved_calculations && !self.without_calculations && self.builds_ready()
    }
    fn builds_ready(&self) -> bool {
        self.release.is_some() && self.builds_db.is_some()
    }
    fn release_path(&self) -> &Path {
        self.release.as_ref().unwrap()
    }
    fn open_read_store(&self) -> Result<builds::Store, String> {
        let path = self
            .builds_db
            .as_ref()
            .ok_or("The app build store was not supplied.")?;
        builds::managed_filter::open_reader(path)
            .map_err(|_| "No existing app build store can be opened read-only.".to_owned())
    }
    fn open_store(&self) -> Result<builds::Store, String> {
        builds::Store::open(self.builds_db.as_ref().unwrap())
            .map_err(|e| format!("The local build store could not be opened: {e}"))
    }
    fn list_builds(&self) -> Result<Value, String> {
        let store = self.open_store()?;
        let active = store.active().map_err(|e| e.to_string())?;
        let mut out = Vec::new();
        for b in store.list().map_err(|e| e.to_string())? {
            out.push(builds::proposals::build_summary(
                &store,
                self.release_path(),
                &b,
                active,
            )?);
        }
        Ok(
            json!({"dataset": catalog::DATASET, "catalog_release": self.catalog.as_ref().map(|c| &c.2), "builds": out,
            "note": "Read-only view. Build changes happen only through an owner-approved proposal (propose_build / propose_build_edits)."}),
        )
    }
    fn get_build(&self, build_id: i64) -> Result<Value, String> {
        let store = if self.saved_reads_ready() {
            self.open_read_store()?
        } else {
            self.open_store()?
        };
        let active = store.active().map_err(|e| e.to_string())?;
        let build = store
            .list()
            .map_err(|e| e.to_string())?
            .into_iter()
            .find(|b| b.id == build_id)
            .ok_or_else(|| {
                format!("Build {build_id} does not exist; list_builds shows the current IDs.")
            })?;
        let mut summary =
            builds::proposals::build_summary(&store, self.release_path(), &build, active)?;
        summary["expect"] = builds::proposals::edit_expectation(&store, &build, &summary)
            .map_err(|e| e.to_string())?;
        if self.saved_reads_ready() {
            summary["calculation_expected"] =
                saved_reads::pin_for_build(&store, self.release_path(), build_id)?
                    .unwrap_or(Value::Null);
        }
        Ok(summary)
    }
    fn preview_calculations(&self, a: &Map<String, Value>) -> Result<Value, String> {
        if !only(
            a,
            &[
                "proposal",
                "source",
                "weapon_set",
                "section",
                "condition_threshold",
                "condition_facts",
                "condition_target",
                "offset",
                "limit",
            ],
        ) {
            return Err("Unknown preview field.".into());
        }
        let input = a
            .get("proposal")
            .ok_or("Expected a validate_build proposal object.")?;
        let input = self.backup_upload.expand(input)?;
        let spec =
            builds::proposals::parse_spec("validate_build", &input).map_err(|e| e.to_string())?;
        let owner = self.open_read_store()?;
        let release = self.release_path();
        let (scratch, id) =
            builds::proposals::preview_store(&owner, release, &spec).map_err(|e| e.to_string())?;
        let evaluate = |store: &builds::Store, id: i64| -> Result<Value, String> {
            let mut args = json!({"build_id":id,"source":a.get("source"),"weapon_set":a.get("weapon_set"),"section":"metadata"});
            let meta = actual_reads::state(
                store,
                release,
                args.as_object().ok_or("Invalid preview scope.")?,
            )?;
            args["expected"] = meta["expected"].clone();
            args["section"] = a
                .get("section")
                .cloned()
                .ok_or("Expected calculation section.")?;
            args["offset"] = a.get("offset").cloned().unwrap_or(json!(0));
            args["limit"] = a.get("limit").cloned().unwrap_or(json!(3));
            if let Some(f) = a.get("condition_facts") {
                args["condition_facts"] = f.clone();
            }
            if let Some(v) = a.get("condition_target") {
                args["condition_target"] = v.clone();
            }
            if let Some(t) = a.get("condition_threshold") {
                args["condition_threshold"] = t.clone();
            }
            if args["limit"].as_u64().is_none_or(|n| n == 0 || n > 10) {
                return Err("Preview limit must be 1..=10.".into());
            }
            // A preview combines two complete reports in the same MCP envelope.
            // Its temporary and saved read pins must both remain intact.
            actual_reads::calculate_with_condition_budget(
                store,
                release,
                args.as_object().ok_or("Invalid preview calculation.")?,
                reports::CONDITION_BUDGET / 2,
            )
        };
        let before = if let Some(source) = spec["build_id"].as_i64() {
            evaluate(&owner, source)?
        } else {
            Value::Null
        };
        let after = evaluate(&scratch, id)?;
        let (errors, _) = builds::proposals::validate(&owner, release, &spec);
        if !errors.is_empty() {
            return Err(errors.join(" "));
        }
        let value = json!({"before":before,"after":after,"note":"Disposable native replay; after build ID is temporary, submit the original proposal to make reviewed changes. No owner records changed."});
        if a.get("section").and_then(Value::as_str) == Some("conditions")
            && !reports::fits_wire(&value, reports::CONDITION_BUDGET)
        {
            return Err(
                "Condition preview exceeds safe MCP response bound; request fewer groups.".into(),
            );
        }
        Ok(value)
    }

    fn validate_spec(&self, tool: &str, a: &Value) -> Result<Value, String> {
        let store = self.open_store()?;
        let expanded = self.backup_upload.expand(a)?;
        let spec = builds::proposals::parse_spec(tool, &expanded).map_err(|e| e.to_string())?;
        let (errors, warnings) = builds::proposals::validate(&store, self.release_path(), &spec);
        Ok(
            json!({"valid": errors.is_empty(), "errors": errors, "warnings": warnings,
            "note": "Dry run: nothing was written. A valid spec can be submitted with the matching propose tool; the owner then approves it in the app."}),
        )
    }
    fn submit_spec(&self, tool: &str, a: &Value) -> Result<Value, String> {
        let store = self.open_store()?;
        let expanded = self.backup_upload.expand(a)?;
        let spec = builds::proposals::parse_spec(tool, &expanded).map_err(|e| e.to_string())?;
        let doc = builds::proposals::submit(
            &store,
            self.builds_db.as_ref().unwrap(),
            self.release_path(),
            &spec,
            &self.client,
        )
        .map_err(|e| e.to_string())?;
        if !self.auto_approve || builds::proposals::requires_explicit_approval(&doc) {
            return Ok(json!({"proposal": backup_tools::summary(&doc),
                "next": "The owner sees this proposal under Builds · Proposals and approves or rejects it in the app. Nothing changes until then; get_proposal reports the outcome."}));
        }
        // Trusted-agent mode: the owner enabled auto-approval in the MCP
        // settings. Validation ran at submit and runs again at apply; only
        // the human approval step is skipped, and the decision is recorded
        // verbatim on the proposal.
        let db = self.builds_db.as_ref().unwrap();
        let dir = builds::proposals::inbox_dir(db);
        let id = doc["id"].as_str().unwrap_or_default().to_owned();
        let decided = builds::proposals::decide(
            &dir,
            &id,
            true,
            Some("Auto-approved: the owner enabled trusted-agent mode in the MCP settings."),
        )
        .map_err(|e| e.to_string())?;
        match builds::proposals::apply(&store, db, self.release_path(), &id) {
            Ok(summary) => {
                // SQLite is authoritative after apply returned its receipt.
                // A failed inbox projection or read must not undo the result.
                let mut stored = builds::proposals::get_with_receipt(&store, &dir, &id)
                    .ok()
                    .flatten()
                    .unwrap_or(decided);
                stored["status"] = json!("applied");
                stored["applied"] = summary.clone();
                Ok(json!({"proposal": stored, "applied": summary,
                    "next": "Applied immediately: the owner enabled auto-approval for MCP agents. Every validation check still ran; get_proposal reports the outcome."}))
            }
            Err(e) => Err(format!(
                "Auto-approval is enabled but proposal {id} failed to apply: {e}. Check get_proposal for the recorded status."
            )),
        }
    }
    fn get_proposal(&self, pid: &str) -> Result<Value, String> {
        let dir = builds::proposals::inbox_dir(self.builds_db.as_ref().unwrap());
        builds::proposals::get_with_receipt(&self.open_store()?, &dir, pid)
            .map_err(|e| e.to_string())?
            .map(|doc| backup_tools::summary(&doc))
            .ok_or_else(|| format!("Proposal \"{pid}\" does not exist."))
    }
}
fn run(mut input: impl BufRead, mut output: impl Write, mut server: Server) -> io::Result<()> {
    let mut frame = Vec::with_capacity(FRAME);
    loop {
        let bytes = input.fill_buf()?;
        if bytes.is_empty() {
            return Ok(());
        }
        let end = bytes.iter().position(|b| *b == b'\n');
        let chunk = end.unwrap_or(bytes.len());
        if frame.len() + chunk > FRAME {
            // Close rather than wait for an arbitrary oversized stream to end.
            writeln!(
                output,
                "{}",
                err(Value::Null, -32600, "Input frame exceeds 16 KiB.")
            )?;
            output.flush()?;
            return Ok(());
        }
        frame.extend_from_slice(&bytes[..chunk]);
        input.consume(chunk + usize::from(end.is_some()));
        if end.is_none() {
            continue;
        }
        let reply = match builds::strict_json::parse(&frame) {
            Ok(m) => server.receive(m),
            Err(_) => Some(err(Value::Null, -32700, "Parse error.")),
        };
        frame.clear();
        if let Some(mut reply) = reply {
            let mut bytes = reply.to_string();
            if bytes.len() > REPLY {
                let id = reply["id"].take();
                bytes = err(id, -32000, "Response exceeds 128 KiB.").to_string();
            }
            output.write_all(bytes.as_bytes())?;
            output.write_all(b"\n")?;
            output.flush()?;
        }
    }
}
#[derive(Default)]
struct Cli {
    release: Option<PathBuf>,
    patch_baseline: Option<PathBuf>,
    builds_db: Option<PathBuf>,
    port: Option<u16>,
    exit_on_stdin_eof: bool,
    without_calculations: bool,
    with_saved_calculations: bool,
    auto_approve: bool,
}
fn cli() -> Result<Cli, ()> {
    let mut args = std::env::args_os().skip(1);
    let mut c = Cli::default();
    while let Some(a) = args.next() {
        if a == "--release" && c.release.is_none() {
            c.release = Some(args.next().filter(|v| !v.is_empty()).ok_or(())?.into());
        } else if a == "--patch-baseline" && c.patch_baseline.is_none() {
            c.patch_baseline = Some(args.next().filter(|v| !v.is_empty()).ok_or(())?.into());
        } else if a == "--builds-db" && c.builds_db.is_none() {
            c.builds_db = Some(args.next().filter(|v| !v.is_empty()).ok_or(())?.into());
        } else if a == "--http-port" && c.port.is_none() {
            c.port = Some(
                args.next()
                    .and_then(|v| v.to_str()?.parse().ok())
                    .ok_or(())?,
            );
        } else if a == "--without-calculations" && !c.without_calculations {
            c.without_calculations = true;
        } else if a == "--with-saved-calculations" && !c.with_saved_calculations {
            c.with_saved_calculations = true;
        } else if a == "--auto-approve" && !c.auto_approve {
            c.auto_approve = true;
        } else if a == "--exit-on-stdin-eof" && !c.exit_on_stdin_eof {
            c.exit_on_stdin_eof = true;
        } else {
            return Err(());
        }
    }
    if c.patch_baseline.is_some() && c.release.is_none() {
        return Err(());
    }
    if c.exit_on_stdin_eof && c.port.is_none() {
        return Err(());
    }
    if c.builds_db.is_some() && c.release.is_none() {
        // Build tools validate against the pinned tree; without a catalog
        // release there is nothing honest to offer.
        return Err(());
    }
    if c.with_saved_calculations
        && (c.builds_db.is_none() || c.release.is_none() || c.without_calculations)
    {
        return Err(());
    }
    Ok(c)
}
fn main() -> std::process::ExitCode {
    let Ok(Cli {
        release: path,
        patch_baseline,
        builds_db,
        port,
        without_calculations,
        with_saved_calculations,
        exit_on_stdin_eof,
        auto_approve,
    }) = cli()
    else {
        eprintln!(
            "Usage: demon-planner-mcp [--release CATALOG_DIR] [--patch-baseline BASE_CATALOG_DIR] [--builds-db BUILDS_SQLITE] [--http-port PORT] [--without-calculations] [--with-saved-calculations] [--auto-approve] [--exit-on-stdin-eof]"
        );
        return std::process::ExitCode::FAILURE;
    };
    if patch_baseline
        .as_deref()
        .is_some_and(|p| catalog::verify_base(p).is_err())
    {
        eprintln!("Patch baseline verification failed.");
        return std::process::ExitCode::FAILURE;
    }
    let release_dir = path.clone();
    let catalog = match path {
        None => None,
        Some(p) => match Catalog::open(&p) {
            Ok(c) => Some(c),
            Err(_) => {
                eprintln!("Catalog release verification failed.");
                return std::process::ExitCode::FAILURE;
            }
        },
    };
    let server = Server {
        catalog,
        without_calculations,
        with_saved_calculations,
        release: release_dir,
        patch_baseline,
        builds_db,
        auto_approve,
        ..Default::default()
    };
    if let Some(port) = port {
        if exit_on_stdin_eof {
            std::thread::spawn(|| {
                let _ = io::copy(&mut io::stdin().lock(), &mut io::sink());
                std::process::exit(0);
            });
        }
        return match http::run(port, server) {
            Ok(()) => std::process::ExitCode::SUCCESS,
            Err(e) => {
                eprintln!("MCP HTTP server could not run: {e}");
                std::process::ExitCode::FAILURE
            }
        };
    }
    if run(io::stdin().lock(), io::stdout().lock(), server).is_err() {
        eprintln!("MCP stdio transport closed with an I/O error.");
        std::process::ExitCode::FAILURE
    } else {
        std::process::ExitCode::SUCCESS
    }
}
