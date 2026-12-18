//! End-to-end wire tests for the owner-approval proposal tools (v1).
//!
//! These drive the real binary over stdio exactly like an MCP client does:
//! initialize -> notifications/initialized -> tools/list / tools/call.
use serde_json::{Value, json};
use std::io::{BufRead, BufReader, Write};
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicUsize, Ordering};

static SEQ: AtomicUsize = AtomicUsize::new(0);

struct Wire {
    child: Child,
    stdin: Option<ChildStdinAlias>,
    stdout: BufReader<ChildStdoutAlias>,
}
type ChildStdinAlias = std::process::ChildStdin;
type ChildStdoutAlias = std::process::ChildStdout;

impl Drop for Wire {
    fn drop(&mut self) {
        // The stdio server lives until stdin EOF; never wait() on a live
        // child — kill it so the test process cannot deadlock.
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

impl Wire {
    fn launch(args: &[&str]) -> Self {
        let mut cmd = Command::new(env!("CARGO_BIN_EXE_demon-planner-mcp"));
        cmd.arg("--release").arg(catalog::default_release());
        for a in args {
            cmd.arg(a);
        }
        let mut child = cmd
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .unwrap();
        let stdin = child.stdin.take();
        let stdout = BufReader::new(child.stdout.take().unwrap());
        Self {
            child,
            stdin,
            stdout,
        }
    }
    fn rpc(&mut self, id: i64, method: &str, params: Value) -> Value {
        let line = format!(
            "{{\"jsonrpc\":\"2.0\",\"id\":{id},\"method\":{method:?},\"params\":{params}}}\n"
        );
        self.stdin
            .as_mut()
            .unwrap()
            .write_all(line.as_bytes())
            .unwrap();
        self.stdin.as_mut().unwrap().flush().unwrap();
        let mut buf = String::new();
        assert_ne!(self.stdout.read_line(&mut buf).unwrap(), 0);
        serde_json::from_str(&buf).unwrap()
    }
    fn notify(&mut self, method: &str, params: Value) {
        let line = format!("{{\"jsonrpc\":\"2.0\",\"method\":{method:?},\"params\":{params}}}\n");
        self.stdin
            .as_mut()
            .unwrap()
            .write_all(line.as_bytes())
            .unwrap();
        self.stdin.as_mut().unwrap().flush().unwrap();
    }
    fn session(&mut self, client: &str) {
        self.rpc(
            1,
            "initialize",
            json!({"protocolVersion":"2025-11-25","capabilities":{},
                "clientInfo":{"name":client,"version":"1"}}),
        );
        self.notify("notifications/initialized", json!({}));
    }
    fn call(&mut self, id: i64, tool: &str, args: Value) -> Value {
        self.rpc(id, "tools/call", json!({"name":tool,"arguments":args}))
    }
    fn temp_db(tag: &str) -> std::path::PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "exile-loom-mcp-proposal-{tag}-{}-{}",
            std::process::id(),
            SEQ.fetch_add(1, Ordering::SeqCst)
        ));
        std::fs::create_dir_all(&dir).unwrap();
        dir.join("builds-v1.sqlite")
    }
}

const WAND: &str = "Metadata/Items/Weapons/OneHandWeapons/Wands/FourWand2";

#[test]
fn proposal_tools_roundtrip_over_stdio() {
    let db = Wire::temp_db("roundtrip");
    let mut wire = Wire::launch(&["--builds-db", db.to_str().unwrap()]);
    wire.session("stdio-proposal-test");

    let listed = wire.rpc(2, "tools/list", json!({}));
    let names: Vec<&str> = listed["result"]["tools"]
        .as_array()
        .unwrap()
        .iter()
        .map(|t| t["name"].as_str().unwrap())
        .collect();
    for expected in [
        "list_builds",
        "get_build",
        "validate_build",
        "propose_build",
        "propose_build_edits",
        "get_proposal",
    ] {
        assert!(names.contains(&expected), "missing {expected}: {names:?}");
    }
    // The propose tools must not claim to be read-only.
    for t in listed["result"]["tools"].as_array().unwrap() {
        if t["name"] == "propose_build" || t["name"] == "propose_build_edits" {
            assert_eq!(t["annotations"]["readOnlyHint"], json!(false), "{}", t);
        }
    }

    let spec = json!({"name":"Wire Test","class":"Witch","ascendancy":"Infernalist",
        "budget":60,"ops":[{"op":"equip","slot":"mainHand","item_id":WAND}],"note":"wire test"});
    let mut validate_args = spec.clone();
    validate_args["kind"] = json!("new_build");
    let v = wire.call(3, "validate_build", validate_args);
    assert_eq!(
        v["result"]["structuredContent"]["valid"],
        json!(true),
        "{v}"
    );

    let p = wire.call(4, "propose_build", spec);
    assert!(
        p["result"]["structuredContent"]["proposal"]["id"].is_string(),
        "{p}"
    );
    let pid = p["result"]["structuredContent"]["proposal"]["id"]
        .as_str()
        .unwrap()
        .to_owned();
    assert_eq!(
        p["result"]["structuredContent"]["proposal"]["status"],
        json!("pending")
    );

    let g = wire.call(5, "get_proposal", json!({"proposal_id": pid}));
    assert_eq!(
        g["result"]["structuredContent"]["status"],
        json!("pending"),
        "{g}"
    );
    assert_eq!(
        g["result"]["structuredContent"]["client"],
        json!("stdio-proposal-test")
    );

    let bad = wire.call(
        6,
        "propose_build",
        json!({"name":"x","class":"Witch","ops":[{"op":"teleport"}]}),
    );
    assert_eq!(bad["result"]["isError"], json!(true), "{bad}");
    assert!(
        bad["result"]["content"][0]["text"]
            .as_str()
            .unwrap()
            .contains("Unknown operation"),
        "{bad}"
    );

    let lb = wire.call(7, "list_builds", json!({}));
    assert!(
        lb["result"]["structuredContent"]["builds"].is_array(),
        "{lb}"
    );
    assert!(lb["result"]["structuredContent"]["dataset"].is_string());

    // An edit proposal pinned to a bogus revision is refused with a reason.
    let ids: Vec<i64> = lb["result"]["structuredContent"]["builds"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|b| b["id"].as_i64())
        .collect();
    if let Some(id) = ids.first() {
        let stale = wire.call(
            8,
            "propose_build_edits",
            json!({"build_id": id, "expected": {"workspace_rev": 9999, "route_rev": 9999},
                "ops": [{"op":"set_level","level":10}]}),
        );
        assert_eq!(stale["result"]["isError"], json!(true), "{stale}");
        assert!(
            stale["result"]["content"][0]["text"]
                .as_str()
                .unwrap()
                .contains("revision"),
            "{stale}"
        );
    }
    let _ = std::fs::remove_dir_all(db.parent().unwrap());
}

#[test]
fn proposal_tools_absent_without_builds_db() {
    let mut wire = Wire::launch(&[]);
    wire.session("plain-client");
    let listed = wire.rpc(2, "tools/list", json!({}));
    let names: Vec<&str> = listed["result"]["tools"]
        .as_array()
        .unwrap()
        .iter()
        .map(|t| t["name"].as_str().unwrap())
        .collect();
    assert!(!names.contains(&"list_builds"), "{names:?}");
    assert!(!names.contains(&"propose_build"), "{names:?}");
    let call = wire.call(3, "list_builds", json!({}));
    assert_eq!(
        call["error"]["message"],
        json!("Unknown tool or invalid tool arguments.")
    );
}

#[test]
fn auto_approve_applies_validated_proposals_immediately() {
    let db = Wire::temp_db("auto");
    let mut wire = Wire::launch(&["--builds-db", db.to_str().unwrap(), "--auto-approve"]);
    wire.session("auto-test");
    let spec = json!({"name":"Auto Build","class":"Witch","ascendancy":"Infernalist",
        "budget":60,"ops":[{"op":"equip","slot":"mainHand","item_id":WAND}]});
    let p = wire.call(2, "propose_build", spec.clone());
    let sc = p["result"]["structuredContent"].clone();
    assert_eq!(sc["proposal"]["status"], json!("applied"), "{p}");
    assert!(sc["applied"]["build_id"].as_i64().is_some(), "{p}");
    assert!(
        sc["proposal"]["decision_note"]
            .as_str()
            .is_some_and(|n| n.contains("Auto-approved")),
        "{p}"
    );
    let store = builds::Store::open(&db).unwrap();
    assert!(store.list().unwrap().iter().any(|b| b.name == "Auto Build"));
    let _ = std::fs::remove_dir_all(db.parent().unwrap());

    // Without the flag the same proposal stays pending for the owner.
    let db2 = Wire::temp_db("autooff");
    let mut wire2 = Wire::launch(&["--builds-db", db2.to_str().unwrap()]);
    wire2.session("auto-off-test");
    let p2 = wire2.call(2, "propose_build", spec);
    assert_eq!(
        p2["result"]["structuredContent"]["proposal"]["status"],
        json!("pending"),
        "{p2}"
    );
    let _ = std::fs::remove_dir_all(db2.parent().unwrap());
}

#[test]
fn filter_tools_round_trip_over_the_wire() {
    let db = Wire::temp_db("filter-tools");
    let store = builds::Store::open(&db).unwrap();
    // Even trusted build mode cannot auto-apply a filter proposal.
    let mut wire = Wire::launch(&["--builds-db", db.to_str().unwrap(), "--auto-approve"]);
    wire.session("filter-test");
    let handle = builds::managed_filter::HANDLE;
    let input = json!({"target": handle, "text":"Hide\n"});
    let denied = wire.call(2, "validate_filter", input.clone());
    assert_eq!(denied["result"]["isError"], true, "{denied}");
    builds::managed_filter::grant_copy(&store, "Show\n").unwrap();
    let v = wire.call(3, "validate_filter", input.clone());
    assert_eq!(
        v["result"]["structuredContent"]["validation"]["parsed"],
        true
    );
    let p = wire.call(
        4,
        "propose_filter",
        json!({
            "target":handle, "ops":[{"op":"set_action","rule_line":1,"action":"Hide"}]
        }),
    );
    let proposal = &p["result"]["structuredContent"]["proposal"];
    assert_eq!(proposal["status"], "pending");
    let id = proposal["id"].as_str().unwrap();
    assert_eq!(
        builds::managed_filter::editor_copy(&store)
            .unwrap()
            .as_deref(),
        Some("Show\n")
    );
    let g = wire.call(5, "get_filter_proposal", json!({"proposal_id":id}));
    assert_eq!(
        g["result"]["structuredContent"]["proposal"]["status"],
        "pending"
    );
    let invalid = wire.call(
        6,
        "get_filter_proposal",
        json!({"proposal_id":"invalid-id"}),
    );
    assert_eq!(invalid["result"]["isError"], true);
    let unmanaged = wire.call(
        7,
        "validate_filter",
        json!({"target":db.to_str().unwrap(),"text":"Hide\n"}),
    );
    assert_eq!(unmanaged["result"]["isError"], true);
    let unknown = wire.call(
        8,
        "propose_filter",
        json!({"target":handle,"text":"Hide\n","teleport":true}),
    );
    assert!(unknown.get("error").is_some());
    let dir = builds::filter_proposals::inbox_dir(&db);
    builds::filter_proposals::decide_filter(&dir, id, true, None).unwrap();
    builds::filter_proposals::apply_filter(&store, &dir, id).unwrap();
    assert_eq!(
        builds::managed_filter::editor_copy(&store)
            .unwrap()
            .as_deref(),
        Some("Hide\n")
    );
    drop(wire);
    std::fs::remove_dir_all(db.parent().unwrap()).unwrap();
}

#[test]
fn builds_db_without_release_is_a_usage_error() {
    let status = Command::new(env!("CARGO_BIN_EXE_demon-planner-mcp"))
        .arg("--builds-db")
        .arg("/tmp/never-created-exile-loom.sqlite")
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .unwrap();
    assert!(
        !status.success(),
        "--builds-db without --release must fail fast"
    );
}

#[test]
fn incompatible_combined_hands_are_refused_without_a_build() {
    let db = Wire::temp_db("mixed-hands-no-build");
    let mut wire = Wire::launch(&["--builds-db", db.to_str().unwrap(), "--auto-approve"]);
    wire.session("disposable-whole-workspace-validation");
    let spec = json!({"name":"Impossible hands fixture","class":"Witch","ops":[
        {"op":"equip","slot":"mainHand","item_id":"Metadata/Items/Weapons/TwoHandWeapons/Bows/FourBow2"},
        {"op":"equip","slot":"offHand","item_id":"Metadata/Items/Weapons/OneHandWeapons/Sceptres/FourSceptre1"}
    ]});
    let before = wire.call(2, "list_builds", json!({}));
    let mut dry_run = spec.clone();
    dry_run["kind"] = json!("new_build");
    let invalid = wire.call(3, "validate_build", dry_run);
    assert_eq!(
        invalid["result"]["structuredContent"]["valid"], false,
        "{invalid}"
    );
    let refused = wire.call(4, "propose_build", spec);
    assert_eq!(refused["result"]["isError"], true, "{refused}");
    let after = wire.call(5, "list_builds", json!({}));
    assert_eq!(
        before["result"]["structuredContent"],
        after["result"]["structuredContent"]
    );
    drop(wire);
    std::fs::remove_dir_all(db.parent().unwrap()).unwrap();
}
