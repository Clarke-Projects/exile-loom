mod http;
mod reports;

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

struct Catalog(BTreeMap<&'static str, Connection>, PathBuf);
impl Catalog {
    fn open(path: &Path) -> catalog::Result<Self> {
        catalog::verify(path)?;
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
        Ok(Self(out, path.to_path_buf()))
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
            json!({"module":module,"mode":mode,"dataset":catalog::DATASET,"entries":entries,"truncated":truncated}),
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
    catalog: Option<Catalog>,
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
fn tools(lookup: bool, without_calculations: bool) -> Value {
    fn tool(n: &str, d: &str, p: Value, r: Value) -> Value {
        json!({"name":n,"description":d,"inputSchema":{"type":"object","properties":p,
            "required":r,"additionalProperties":false},
            "annotations":{"readOnlyHint":true,"destructiveHint":false,"idempotentHint":true,"openWorldHint":false}})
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
            "Read a native calculation section for the bundled planned profile.",
            json!({"section":{"type":"string","enum":reports::SECTIONS},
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
                tools(self.catalog.is_some(), self.without_calculations)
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
                        if !self.without_calculations && only(&a, &["section", "target"]) =>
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
                                match reports::calculations(
                                    n,
                                    self.catalog.as_ref().map(|catalog| catalog.1.as_path()),
                                    target,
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
                    _ => return Some(err(id, -32602, "Unknown tool or invalid tool arguments.")),
                }
            }
            _ => return Some(err(id, -32601, "Method not found.")),
        };
        Some(ok(id, result))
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
        let reply = match serde_json::from_slice::<Value>(&frame) {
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
    port: Option<u16>,
    exit_on_stdin_eof: bool,
    without_calculations: bool,
}
fn cli() -> Result<Cli, ()> {
    let mut args = std::env::args_os().skip(1);
    let mut c = Cli::default();
    while let Some(a) = args.next() {
        if a == "--release" && c.release.is_none() {
            c.release = Some(args.next().filter(|v| !v.is_empty()).ok_or(())?.into());
        } else if a == "--http-port" && c.port.is_none() {
            c.port = Some(
                args.next()
                    .and_then(|v| v.to_str()?.parse().ok())
                    .ok_or(())?,
            );
        } else if a == "--without-calculations" && !c.without_calculations {
            c.without_calculations = true;
        } else if a == "--exit-on-stdin-eof" && !c.exit_on_stdin_eof {
            c.exit_on_stdin_eof = true;
        } else {
            return Err(());
        }
    }
    if c.exit_on_stdin_eof && c.port.is_none() {
        return Err(());
    }
    Ok(c)
}
fn main() -> std::process::ExitCode {
    let Ok(Cli {
        release: path,
        port,
        without_calculations,
        exit_on_stdin_eof,
    }) = cli()
    else {
        eprintln!(
            "Usage: demon-planner-mcp [--release CATALOG_DIR] [--http-port PORT] [--without-calculations] [--exit-on-stdin-eof]"
        );
        return std::process::ExitCode::FAILURE;
    };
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
