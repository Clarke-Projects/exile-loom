//! Native stdio parity: approved proposals edit the same saved route/campaign
//! and directory as GTK, never live owner data. One server per test process.
use serde_json::{Value, json};
use std::{
    io::{BufRead, BufReader, Write},
    path::Path,
    process::{Child, ChildStdin, ChildStdout, Command, Stdio},
};
struct Wire {
    child: Child,
    stdin: ChildStdin,
    stdout: BufReader<ChildStdout>,
    next: u64,
}
impl Wire {
    fn start(db: &Path) -> Self {
        let mut child = Command::new(env!("CARGO_BIN_EXE_demon-planner-mcp"))
            .arg("--release")
            .arg(catalog::default_release())
            .arg("--builds-db")
            .arg(db)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .unwrap();
        let mut wire = Self {
            stdin: child.stdin.take().unwrap(),
            stdout: BufReader::new(child.stdout.take().unwrap()),
            child,
            next: 0,
        };
        wire.rpc("initialize",json!({"protocolVersion":"2025-11-25","capabilities":{},"clientInfo":{"name":"route-lifecycle-qa","version":"1"}}));
        writeln!(
            wire.stdin,
            "{}",
            json!({"jsonrpc":"2.0","method":"notifications/initialized","params":{}})
        )
        .unwrap();
        wire.stdin.flush().unwrap();
        wire
    }
    fn rpc(&mut self, method: &str, params: Value) -> Value {
        self.next += 1;
        writeln!(
            self.stdin,
            "{}",
            json!({"jsonrpc":"2.0","id":self.next,"method":method,"params":params})
        )
        .unwrap();
        self.stdin.flush().unwrap();
        let mut line = String::new();
        assert_ne!(self.stdout.read_line(&mut line).unwrap(), 0);
        serde_json::from_str(&line).unwrap()
    }
    fn call(&mut self, name: &str, arguments: Value) -> Value {
        self.rpc("tools/call", json!({"name":name,"arguments":arguments}))
    }
    fn read(&mut self, id: i64) -> Value {
        let r = self.call("get_build", json!({"build_id":id}));
        assert!(
            r["result"]["structuredContent"]["expect"].is_object(),
            "{r}"
        );
        r["result"]["structuredContent"].clone()
    }
    fn proposal(&mut self, id: i64, ops: Value) -> Value {
        let read = self.read(id);
        self.call(
            "propose_build_edits",
            json!({"build_id":id,"expected":read["expect"],"ops":ops}),
        )
    }
}
impl Drop for Wire {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}
fn approve(store: &builds::Store, db: &Path, response: &Value) -> Value {
    let p = &response["result"]["structuredContent"]["proposal"];
    assert_eq!(p["status"], "pending", "{response}");
    let pid = p["id"].as_str().unwrap();
    builds::proposals::decide(
        &builds::proposals::inbox_dir(db),
        pid,
        true,
        Some("Reviewed synthetic QA"),
    )
    .unwrap();
    builds::proposals::apply(store, db, &catalog::default_release(), pid).unwrap()
}
#[test]
fn actual_route_campaign_and_lifecycle_wire() {
    let dir = std::env::temp_dir().join(format!(
        "exile-mcp-native-route-lifecycle-{}",
        std::process::id()
    ));
    std::fs::create_dir(&dir).unwrap();
    let db = dir.join("scratch.sqlite");
    let store = builds::Store::open(&db).unwrap();
    let target = store
        .create("Route QA", "Witch", "Infernalist", false)
        .unwrap();
    let active = store
        .create("Other QA", "Ranger", "Pathfinder", false)
        .unwrap();
    store.select(active.id).unwrap();
    let release = catalog::default_release();
    let initial = passives::RouteState {
        budget: Some(123),
        ..Default::default()
    };
    store
        .save_route_at(target.id, 0, &initial.to_json(), &release)
        .unwrap();
    let tree = catalog::tree_for(&release, "Witch", Some("Infernalist")).unwrap();
    let graph = passives::RouteGraph::with_ascendancy(&tree, "Witch", "Infernalist").unwrap();
    let node = graph
        .allocatable_frontier(&initial)
        .into_iter()
        .find(|id| graph.toggle(&initial, id).unwrap().allocated.contains(id))
        .unwrap();
    let mut wire = Wire::start(&db);
    let allocate = json!([{"op":"allocate_passive","node_id":node},{"op":"set_passive_mark","node_id":node,"marked":true},{"op":"set_campaign_reward","reward_id":"draught","state":"claimed","choice_id":"clarity"}]);
    let response = wire.proposal(target.id, allocate.clone());
    assert_eq!(
        store.load_route(target.id).unwrap().unwrap().1,
        initial.to_json()
    );
    approve(&store, &db, &response);
    let state = store.load_route(target.id).unwrap().unwrap().1;
    assert!(
        passives::RouteState::from_json(&state)
            .unwrap()
            .allocated
            .contains(&node)
    );
    assert!(
        passives::RouteState::from_json(&state)
            .unwrap()
            .marks
            .contains(&node)
    );
    let (_, ledger) = store.load_campaign(target.id).unwrap().unwrap();
    assert!(
        calc::campaign::evaluate(&ledger)
            .unwrap()
            .rows
            .iter()
            .any(|r| r.id == "draught" && r.state == calc::campaign::State::Claimed("clarity"))
    );
    let repeated = wire.proposal(target.id, allocate);
    approve(&store, &db, &repeated);
    assert_eq!(
        store.load_route(target.id).unwrap().unwrap().1,
        state,
        "repeat allocate must not refund"
    );
    let refund = wire.proposal(target.id, json!([{"op":"refund_passive","node_id":node}]));
    approve(&store, &db, &refund);
    assert!(
        passives::RouteState::from_json(&store.load_route(target.id).unwrap().unwrap().1)
            .unwrap()
            .allocated
            .is_empty()
    );
    let read = wire.read(target.id);
    assert!(read["lifecycle_sha"].is_string(), "{read}");
    let duplicate=wire.proposal(target.id,json!([{"op":"duplicate_build","name":"Route duplicated QA","state_sha":read["lifecycle_sha"]}]));
    let duplicate = approve(&store, &db, &duplicate);
    let copy = duplicate["build_id"].as_i64().unwrap();
    assert_ne!(copy, target.id);
    assert_eq!(store.active().unwrap(), active.id);
    let read = wire.read(target.id);
    let archive = wire.proposal(
        target.id,
        json!([{"op":"archive_build","state_sha":read["lifecycle_sha"]}]),
    );
    approve(&store, &db, &archive);
    assert!(
        store
            .list()
            .unwrap()
            .iter()
            .find(|b| b.id == target.id)
            .unwrap()
            .archived
    );
    let read = wire.read(target.id);
    let restore = wire.proposal(
        target.id,
        json!([{"op":"restore_build","state_sha":read["lifecycle_sha"]}]),
    );
    approve(&store, &db, &restore);
    assert!(
        !store
            .list()
            .unwrap()
            .iter()
            .find(|b| b.id == target.id)
            .unwrap()
            .archived
    );
    assert_eq!(store.active().unwrap(), active.id);
    drop(wire);
    drop(store);
    std::fs::remove_dir_all(dir).unwrap();
}
