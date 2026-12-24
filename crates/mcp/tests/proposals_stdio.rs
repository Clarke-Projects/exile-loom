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
        Self::launch_release(&catalog::default_release(), args)
    }
    fn launch_release(release: &std::path::Path, args: &[&str]) -> Self {
        let mut cmd = Command::new(env!("CARGO_BIN_EXE_demon-planner-mcp"));
        cmd.arg("--release").arg(release);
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

#[test]
#[ignore = "requires independently activated actual current source fixture"]
fn actual_source_catalog_and_saved_skill_calculation_over_stdio() {
    let release = std::path::PathBuf::from(std::env::var_os("EXILE_QA_SOURCE_RELEASE").unwrap());
    assert!(release.starts_with(std::env::temp_dir()));
    let verified = catalog::verify_rule_catalog(&release).unwrap();
    let baseline = catalog::default_release();
    let db = Wire::temp_db("current-source");
    let store = builds::Store::open(&db).unwrap();
    let build = store
        .create("Current source QA", "Witch", "Infernalist", false)
        .unwrap();
    let mut w = builds::drafts::Workspace::default();
    let c = builds::drafts::Catalog::new(&release);
    w.level = Some(90);
    let brute = "Metadata/Items/Gems/SkillGemSkeletalBrute";
    w.place_skill(0, brute, &c).unwrap();
    w.set_planned_gem_level(0, Some(20), &c).unwrap();
    w.place_skill(1, "Metadata/Items/Gem/SkillGemEntangle", &c)
        .unwrap();
    w.set_planned_gem_level(1, Some(20), &c).unwrap();
    let caster_ids = [
        "Metadata/Items/Gems/SkillGemSkeletalFrostMage",
        "Metadata/Items/Gems/SkillGemSkeletalStormMage",
    ];
    let mut casters = Vec::new();
    for (slot, id) in caster_ids.iter().enumerate() {
        if c.skill_detail(id)
            .is_some_and(|d| d.get("sourceMinionBasic").is_some())
        {
            w.place_skill(slot + 2, id, &c).unwrap();
            w.set_planned_gem_level(slot + 2, Some(20), &c).unwrap();
            casters.push(*id);
        }
    }
    store.save_workspace(build.id, 0, &w, &release).unwrap();
    let before = store.export_backup(build.id).unwrap();
    let mut wire = Wire::launch_release(
        &release,
        &[
            "--patch-baseline",
            baseline.to_str().unwrap(),
            "--builds-db",
            db.to_str().unwrap(),
            "--with-saved-calculations",
        ],
    );
    wire.session("actual-current-source");
    let read = |response: Value| {
        assert!(
            response["error"].is_null() && response["result"]["isError"] != true,
            "{response}"
        );
        response["result"]["structuredContent"].clone()
    };
    let lookup = read(wire.call(
        2,
        "catalog_lookup",
        json!({"module":"skills","mode":"id","value":brute}),
    ));
    assert_eq!(lookup["catalog_release"], verified.snapshot());
    assert_eq!(lookup["entries"][0]["id"], brute);
    let new_support = read(wire.call(3, "catalog_lookup", json!({"module":"supports","mode":"id","value":"Metadata/Items/Gem/SupportGemToxicResidue"})));
    assert_eq!(new_support["entries"].as_array().unwrap().len(), 1);
    let diff = read(wire.call(
        4,
        "get_patch_diff",
        json!({"from_snapshot":catalog::DATASET,"to_snapshot":verified.snapshot()}),
    ));
    assert_eq!(diff["status"], "available", "{diff}");
    assert_eq!(diff["toSnapshot"], verified.snapshot());
    assert!(
        diff["tables"]
            .as_array()
            .unwrap()
            .iter()
            .any(|t| t["module"] == "item-pools.sqlite")
    );
    let meta = read(wire.call(
        5,
        "get_build_state",
        json!({"build_id":build.id,"source":"planned","weapon_set":"I","section":"metadata"}),
    ));
    let pin = meta["expected"].clone();
    assert_eq!(pin["catalog_release"], verified.snapshot());
    let data = read(wire.call(6, "calculate_saved_build", json!({"build_id":build.id,"source":"planned","weapon_set":"I","section":"skill_damage","expected":pin})));
    let rows = data["output"]["reports"]["rows"].as_array().unwrap();
    let minion = rows
        .iter()
        .find(|r| r["skill"] == "Skeletal Brute")
        .expect("current Brute damage");
    assert_eq!(
        minion["parts"][0]["hitRange"],
        json!([342.0, 636.0]),
        "{minion}"
    );
    assert_eq!(minion["parts"][0]["rate"], 0.57);
    if c.skill_detail(brute)
        .unwrap()
        .get("sourceMinionActors")
        .is_some()
    {
        let d = &minion["minionDefences"];
        assert_eq!(d["monsterLevel"], 40);
        assert_eq!(d["maxLife"], 2988.);
        assert_eq!(d["armour"], 293.);
        assert!(d["lifeRegenPerSecond"].is_null());
    } else {
        assert!(minion["minionDefences"].is_null());
    }
    if c.skill_detail(brute)
        .unwrap()
        .get("sourceMinionCommands")
        .is_some()
    {
        let cmd = &minion["minionCommand"];
        assert_eq!(cmd["actionId"], "ShatteringRoarSkeletalBruteMinion");
        assert_eq!(cmd["parts"][0]["hitRange"], json!([326., 489.]));
        assert_eq!(cmd["parts"][0]["requiresFreeze"], true);
        assert_eq!(cmd["childCooldownMs"], 3000.);
    } else {
        assert!(minion["minionCommand"].is_null());
    }

    assert!(rows.iter().any(|r| {
        r["skill"] == "Entangle"
            && r["repeatableHitDps"]["dps"]
                .as_f64()
                .is_some_and(|d| d > 0.0)
    }));
    for id in casters {
        let row = rows
            .iter()
            .find(|r| r["skillId"] == id)
            .expect("current-sourced caster minion");
        let range = if id.ends_with("FrostMage") {
            json!([132.0, 198.0])
        } else {
            json!([21.0, 408.0])
        };
        assert_eq!(row["parts"][0]["hitRange"], range);
        assert_eq!(row["parts"][0]["rate"], 0.8);
    }
    let planned = read(wire.call(7, "planned_calculations", json!({"section":"skill_damage"})));
    assert_eq!(planned["catalog_release"], verified.snapshot());
    let historic = read(wire.call(8, "planned_calculations", json!({"section":"entangle"})));
    assert_eq!(historic["catalog_release"], catalog::DATASET);
    assert_eq!(historic["selected_catalog_release"], verified.snapshot());
    let pool = read(wire.call(
        9,
        "craft_base_pool",
        json!({"base_id":WAND,"item_level":84,"limit":2}),
    ));
    assert_eq!(pool["catalog_release"], verified.snapshot());
    assert_eq!(store.export_backup(build.id).unwrap(), before);
    if c.skill_detail(brute)
        .unwrap()
        .get("sourceMinionCommands")
        .is_some()
    {
        let ranked = store
            .create("Current command rank QA", "Witch", "Infernalist", false)
            .unwrap();
        let mut rank_workspace = w.clone();
        rank_workspace.loadout = rank_workspace
            .loadout
            .add_support(0, "Metadata/Items/Gems/SupportGemMinionMastery", &c)
            .unwrap();
        rank_workspace.loadout = rank_workspace
            .loadout
            .add_support(0, "Metadata/Items/Gems/SupportGemFeedingFrenzyTwo", &c)
            .unwrap();
        store
            .save_workspace(ranked.id, 0, &rank_workspace, &release)
            .unwrap();
        let before_ranked = store.export_backup(ranked.id).unwrap();
        let meta = read(wire.call(
            10,
            "get_build_state",
            json!({"build_id":ranked.id,"source":"planned","weapon_set":"I","section":"metadata"}),
        ));
        let data = read(wire.call(11, "calculate_saved_build", json!({
            "build_id":ranked.id,"source":"planned","weapon_set":"I","section":"skill_damage","expected":meta["expected"]
        })));
        let rows = data["output"]["reports"]["rows"].as_array().unwrap();
        let brute = rows
            .iter()
            .find(|r| r["skill"] == "Skeletal Brute")
            .unwrap();
        assert_eq!(brute["minionCommand"]["effectiveRank"], 21);
        assert_eq!(
            brute["minionCommand"]["parts"][0]["hitRange"],
            json!([370., 556.])
        );
        let component = &brute["minionCommand"]["parts"][0];
        assert_eq!(component["damageScope"], "secondary");
        assert_eq!(component["baseCritChance"], 12.);
        let scoped = &component["scopedHit"];
        assert!((scoped["hitRange"][0].as_f64().unwrap() - 499.5).abs() < 1e-8);
        assert!((scoped["hitRange"][1].as_f64().unwrap() - 750.6).abs() < 1e-8);
        if c.skill_detail("Metadata/Items/Gems/SkillGemSkeletalBrute")
            .unwrap()["sourceMinionActors"]["baseCritBonus"]
            .is_number()
        {
            assert_eq!(scoped["critBonus"], 100.);
            assert!((scoped["critWeightedAverage"].as_f64().unwrap() - 700.056).abs() < 1e-8);
        } else {
            assert!(scoped["critWeightedAverage"].is_null());
        }
        assert_eq!(brute["parts"].as_array().unwrap().len(), 1);
        assert_eq!(store.export_backup(ranked.id).unwrap(), before_ranked);
        assert_eq!(store.export_backup(build.id).unwrap(), before);
    }
    println!(
        "Actual current source lookup, patch diff, saved skill damage, historical report labeling, current crafting pool and unchanged backup: {}",
        verified.snapshot()
    );
    drop(wire);
    drop(store);
    std::fs::remove_dir_all(db.parent().unwrap()).unwrap();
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
    let read = wire.call(30, "get_filter", json!({"target":handle}));
    let pin = read["result"]["structuredContent"]["expected"].clone();
    assert!(pin.is_object(), "{read}");
    let mut input = input;
    input["expected"] = pin.clone();
    let v = wire.call(3, "validate_filter", input.clone());
    assert_eq!(
        v["result"]["structuredContent"]["validation"]["parsed"],
        true
    );
    let p = wire.call(
        4,
        "propose_filter",
        json!({
            "target":handle, "expected":pin, "ops":[{"op":"set_action","rule_line":1,"action":"Hide"}]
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
fn simulate_filter_typed_preview_fields_over_stdio() {
    let db = Wire::temp_db("filter-simulate");
    let store = builds::Store::open(&db).unwrap();
    let mut w = Wire::launch(&["--builds-db", db.to_str().unwrap()]);
    w.session("filter-simulate");
    let h = builds::managed_filter::HANDLE;
    // The granted filter uses the typed preview fields end to end.
    let source = "Show\n    AreaLevel >= 65\n    GemLevel >= 20\n    IsVaalUnique True\n";
    builds::managed_filter::grant_copy(&store, source).unwrap();
    let read = w.call(2, "get_filter", json!({"target": h}));
    let pin = read["result"]["structuredContent"]["expected"].clone();
    // Supplied fields decide: a matched Show.
    let hit = w.call(
        3,
        "simulate_filter",
        json!({"target": h, "expected": pin.clone(),
            "item": {"name": "Bone Wand", "area_level": 70, "gem_level": 25,
                "is_vaal_unique": true}}),
    );
    assert_eq!(
        hit["result"]["structuredContent"]["decision"]["status"], "matched",
        "{hit}"
    );
    assert_eq!(
        hit["result"]["structuredContent"]["decision"]["action"], "Show",
        "{hit}"
    );
    // A missing supplied field stays indeterminate, never false.
    let partial = w.call(
        4,
        "simulate_filter",
        json!({"target": h, "expected": pin.clone(),
            "item": {"name": "Bone Wand", "area_level": 70, "gem_level": 25}}),
    );
    assert_eq!(
        partial["result"]["structuredContent"]["decision"]["status"], "indeterminate",
        "{partial}"
    );
    // An unmodeled item field is rejected by the strict decoder.
    let unknown = w.call(
        5,
        "simulate_filter",
        json!({"target": h, "expected": pin,
            "item": {"name": "Bone Wand", "invented_field": 1}}),
    );
    assert_eq!(unknown["result"]["isError"], true, "{unknown}");
    drop(w);
    std::fs::remove_dir_all(db.parent().unwrap()).unwrap();
}

#[test]
#[ignore = "requires real pinned catalog and live MCP exchange"]
fn native_generated_filter_preview_uses_exact_planned_set_and_is_read_only() {
    let db = Wire::temp_db("generated-filter");
    let release = catalog::default_release();
    let store = builds::Store::open(&db).unwrap();
    let build = store
        .create("Filter QA", "Witch", "Infernalist", false)
        .unwrap();
    let mut setup = builds::drafts::Workspace::default();
    let catalog = builds::drafts::Catalog::new(&release);
    setup
        .equip_base(loadout::Slot::MainHand, Some(WAND), &catalog)
        .unwrap();
    setup
        .equip_base(loadout::Slot::Boots, Some("unique:110"), &catalog)
        .unwrap();
    setup.weapon_view = 2;
    setup
        .equip_base(
            loadout::Slot::MainHand,
            Some("Metadata/Items/Weapons/OneHandWeapons/Sceptres/FourSceptre8"),
            &catalog,
        )
        .unwrap();
    store.save_workspace(build.id, 0, &setup, &release).unwrap();
    let original = store.export_backup(build.id).unwrap();
    let grant = "Show\n    Rarity Rare\n";
    builds::managed_filter::grant_copy(&store, grant).unwrap();
    let mut wire = Wire::launch(&[
        "--builds-db",
        db.to_str().unwrap(),
        "--with-saved-calculations",
    ]);
    wire.session("generate-filter");
    let meta = wire.call(
        2,
        "get_build_state",
        json!({"build_id":build.id,"source":"planned","weapon_set":"I","section":"metadata"}),
    );
    let pin = meta["result"]["structuredContent"]["expected"].clone();
    assert!(pin.is_object(), "{meta}");
    let profile = json!({"name":"Exact filter QA","strictness":"Uber-Endgame","progression":"Endgame","styles":{"build_target":{"effect":"Cyan","minimap":"1 Cyan Triangle","text":"#123456"}},"audio":{"build_target_alert":16,"volume":222}});
    for (number, set, base, other) in [
        (3, "I", "Bone Wand", "Clasped Sceptre"),
        (4, "II", "Clasped Sceptre", "Bone Wand"),
    ] {
        let response=wire.call(number,"preview_generated_filter",json!({"profile":profile,"planned_build":{"build_id":build.id,"weapon_set":set,"expected":pin}}));
        let result = &response["result"]["structuredContent"];
        assert_eq!(result["status"], "preview", "{response}");
        let text = result["text"].as_str().unwrap();
        assert!(text.contains(&format!("Planned craft/base candidate: {base}")));
        assert!(!text.contains(&format!("Planned craft/base candidate: {other}")));
        assert!(
            text.contains("Planned unique-base candidate (identity unconfirmed): Lattice Sandals")
        );
        assert!(text.contains("PlayAlertSound 16 222"));
        assert!(text.contains("MinimapIcon 1 Cyan Triangle"));
        assert_eq!(result["writes"], false);
        assert_eq!(result["game_reload_verified"], false);
    }
    let both=wire.call(8,"preview_generated_filter",json!({"profile":profile,"planned_build":{"build_id":build.id,"weapon_set":"Both","expected":pin}}));
    let both_result = &both["result"]["structuredContent"];
    assert_eq!(both_result["status"], "preview", "{both}");
    assert_eq!(both_result["scope"]["weapon_set"], "Both");
    let both_text = both_result["text"].as_str().unwrap();
    assert!(both_text.contains("Planned craft/base candidate: Bone Wand"));
    assert!(both_text.contains("Planned craft/base candidate: Clasped Sceptre"));
    assert_eq!(
        both_text
            .matches("Planned unique-base candidate (identity unconfirmed): Lattice Sandals")
            .count(),
        1
    );
    let stale=wire.call(5,"preview_generated_filter",json!({"profile":profile,"planned_build":{"build_id":build.id,"weapon_set":"I","expected":{}}}));
    assert_eq!(stale["result"]["structuredContent"]["status"], "stale");
    let invalid = wire.call(
        6,
        "preview_generated_filter",
        json!({"profile":{"name":"Bad","audio":{"build_target_alert":17}}}),
    );
    assert_eq!(invalid["result"]["isError"], true);
    let standalone = wire.call(
        7,
        "preview_generated_filter",
        json!({"profile": {"name":"Campaign filter","progression":"Campaign","strictness":"Soft"}}),
    );
    let generated = &standalone["result"]["structuredContent"];
    assert_eq!(generated["status"], "preview", "{standalone}");
    assert_eq!(generated["scope"], Value::Null);
    assert_eq!(
        generated["catalog_release"],
        release.file_name().unwrap().to_str().unwrap()
    );
    assert!(
        !generated["text"]
            .as_str()
            .unwrap()
            .contains("Planned craft/base candidate:")
    );
    let custom = json!({"name":"Custom tier QA","audio":{"volume":222,"build_target_alert":16,"tier_modes":{"protected":{"mode":"Positional"},"unique":{"mode":"Required custom","filenames":"Unique.wav"},"build_target":{"mode":"Optional custom","filenames":"Target.wav;Craft.mp3"}}}});
    let generated=wire.call(9,"preview_generated_filter",json!({"profile":custom,"planned_build":{"build_id":build.id,"weapon_set":"Both","expected":pin}}));
    let g = &generated["result"]["structuredContent"];
    assert_eq!(g["status"], "preview", "{generated}");
    let text = g["text"].as_str().unwrap();
    assert!(text.contains("PlayAlertSoundPositional 1 222"));
    assert!(text.contains("CustomAlertSound \"Unique.wav\" 222"));
    assert!(text.contains(
        "PlayAlertSound 16 222\n    CustomAlertSoundOptional \"Target.wav;Craft.mp3\" 222"
    ));
    assert_eq!(g["writes"], false);
    for (number, mode) in [
        (
            10,
            json!({"mode":"Required custom","filenames":"../bad.wav"}),
        ),
        (11, json!({"mode":"Positional","filenames":"ignored.wav"})),
        (12, json!({"mode":"Optional custom"})),
    ] {
        let rejected = wire.call(
            number,
            "preview_generated_filter",
            json!({"profile":{"name":"bad","audio":{"tier_modes":{"protected":mode}}}}),
        );
        assert_eq!(rejected["result"]["isError"], true, "{rejected}");
    }
    assert_eq!(store.export_backup(build.id).unwrap(), original);
    assert_eq!(
        builds::managed_filter::editor_copy(&store)
            .unwrap()
            .as_deref(),
        Some(grant)
    );
    drop(wire);
    std::fs::remove_dir_all(db.parent().unwrap()).unwrap();
}

#[test]
#[ignore = "requires actual pinned catalog and live MCP exchange"]
fn identified_builtin_filter_preview_distinguishes_names_from_unidentified_base() {
    let db = Wire::temp_db("identified-affix-filter");
    let store = builds::Store::open(&db).unwrap();
    let mut wire = Wire::launch(&[
        "--builds-db",
        db.to_str().unwrap(),
        "--with-saved-calculations",
    ]);
    wire.session("identified-filter");
    let meta = wire.call(
        2,
        "get_build_state",
        json!({"build_id":0,"source":"planned","weapon_set":"I","section":"metadata"}),
    );
    let pin = meta["result"]["structuredContent"]["expected"].clone();
    assert!(pin.is_object(), "{meta}");
    let response=wire.call(3,"preview_generated_filter",json!({"profile":{"name":"Identified QA","audio":{"identified_target_alert":16}},"planned_build":{"build_id":0,"weapon_set":"Both","expected":pin}}));
    let result = &response["result"]["structuredContent"];
    assert_eq!(result["status"], "preview", "{response}");
    let text = result["text"].as_str().unwrap();
    let doc = filters::Document::parse(text);
    let wanted = doc
        .blocks()
        .iter()
        .find(|b| {
            b.directives
                .iter()
                .any(|d| d.name == "BaseType" && d.args.iter().any(|a| a.text == "Bone Wand"))
                && b.directives.iter().any(|d| d.name == "HasExplicitMod")
        })
        .unwrap();
    let names = wanted
        .directives
        .iter()
        .find(|d| d.name == "HasExplicitMod")
        .unwrap()
        .args
        .iter()
        .filter(|a| a.quoted)
        .map(|a| a.text.clone())
        .collect::<Vec<_>>();
    assert!(!names.is_empty());
    assert!(
        wanted
            .directives
            .iter()
            .any(|d| d.name == "PlayAlertSound" && d.args[0].text == "16")
    );
    let base = doc
        .blocks()
        .iter()
        .find(|b| {
            b.directives
                .iter()
                .any(|d| d.name == "BaseType" && d.args.iter().any(|a| a.text == "Bone Wand"))
                && !b.directives.iter().any(|d| d.name == "HasExplicitMod")
        })
        .unwrap();
    assert!(wanted.line < base.line);
    builds::managed_filter::grant_copy(&store, text).unwrap();
    let h = builds::managed_filter::HANDLE;
    let read = wire.call(4, "get_filter", json!({"target":h}));
    let expected = read["result"]["structuredContent"]["expected"].clone();
    for (number, identified, mods, line) in [
        (5, true, Some(names.clone()), wanted.line),
        (6, true, Some(names[..names.len() - 1].to_vec()), base.line),
        (7, false, None, base.line),
    ] {
        let mut item = json!({"name":"Bone Wand","rarity":"Rare","identified":identified});
        if let Some(mods) = mods {
            item["explicit_mod_names"] = json!(mods);
        }
        let r = wire.call(
            number,
            "simulate_filter",
            json!({"target":h,"expected":expected,"item":item}),
        );
        assert_eq!(
            r["result"]["structuredContent"]["decision"]["rule_line"], line,
            "{r}"
        );
    }
    let missing=wire.call(8,"simulate_filter",json!({"target":h,"expected":expected,"item":{"name":"Bone Wand","rarity":"Rare","identified":true}}));
    assert_eq!(
        missing["result"]["structuredContent"]["decision"]["status"],
        "indeterminate"
    );
    assert_eq!(
        builds::managed_filter::editor_copy(&store)
            .unwrap()
            .as_deref(),
        Some(text)
    );
    drop(wire);
    std::fs::remove_dir_all(db.parent().unwrap()).unwrap();
}

#[test]
fn typed_sound_rule_proposal_is_lossless_and_requires_review() {
    let db = Wire::temp_db("sound-filter");
    let store = builds::Store::open(&db).unwrap();
    let source = "Show\n    PlayAlertSound 2 100 # note\n    Continue\nHide\n    CustomAlertSound \"custom.wav\"\n";
    builds::managed_filter::grant_copy(&store, source).unwrap();
    let mut wire = Wire::launch(&["--builds-db", db.to_str().unwrap()]);
    wire.session("sound-filter");
    let h = builds::managed_filter::HANDLE;
    let read = wire.call(2, "get_filter", json!({"target":h}));
    let pin = read["result"]["structuredContent"]["expected"].clone();
    let changed=wire.call(3,"propose_filter",json!({"target":h,"expected":pin,"ops":[{"op":"set_directive","rule_line":1,"name":"PlayAlertSound","value":"16 222"},{"op":"set_directive","rule_line":1,"name":"DisableDropSound","value":"True"}]}));
    let id = changed["result"]["structuredContent"]["proposal"]["id"]
        .as_str()
        .unwrap_or_else(|| panic!("{changed}"));
    let persisted = builds::filter_proposals::get(&builds::filter_proposals::inbox_dir(&db), id)
        .unwrap()
        .unwrap();
    assert_eq!(
        persisted["text"],
        source
            .replace("2 100 # note", "16 222 # note")
            .replace("    Continue", "    DisableDropSound True\n    Continue")
    );
    for (number, line, value) in [(4, 1, "17 300"), (5, 4, "1 300"), (6, 1, "1 300\nHide")] {
        let rejected=wire.call(number,"validate_filter",json!({"target":h,"expected":pin,"ops":[{"op":"set_directive","rule_line":line,"name":"PlayAlertSound","value":value}]}));
        assert_eq!(rejected["result"]["isError"], true, "{rejected}");
    }
    assert_eq!(
        builds::managed_filter::editor_copy(&store)
            .unwrap()
            .as_deref(),
        Some(source)
    );
    drop(wire);
    std::fs::remove_dir_all(db.parent().unwrap()).unwrap();
}

#[test]
fn positional_custom_sound_proposal_preserves_source_and_bare_actions() {
    let db = Wire::temp_db("positional-custom-filter");
    let store = builds::Store::open(&db).unwrap();
    let source = "Show\r\n    PlayAlertSoundPositional 2 50 # numbered\r\n    CustomAlertSoundOptional \"Old.wav\" # optional\r\n    Continue\r\n";
    builds::managed_filter::grant_copy(&store, source).unwrap();
    let mut wire = Wire::launch(&["--builds-db", db.to_str().unwrap()]);
    wire.session("positional-custom-filter");
    let h = builds::managed_filter::HANDLE;
    let read = wire.call(2, "get_filter", json!({"target":h}));
    let pin = read["result"]["structuredContent"]["expected"].clone();
    let ops = json!([
        {"op":"set_directive","rule_line":1,"name":"PlayAlertSoundPositional","value":"16 222"},
        {"op":"set_directive","rule_line":1,"name":"CustomAlertSoundOptional","value":"\"Local alert.mp3;Two.wav\" 222"},
        {"op":"set_directive","rule_line":1,"name":"DisableDropSoundIfAlertSound","value":""}
    ]);
    let changed = wire.call(
        3,
        "propose_filter",
        json!({"target":h,"expected":pin,"ops":ops}),
    );
    let id = changed["result"]["structuredContent"]["proposal"]["id"]
        .as_str()
        .unwrap_or_else(|| panic!("{changed}"));
    let persisted = builds::filter_proposals::get(&builds::filter_proposals::inbox_dir(&db), id)
        .unwrap()
        .unwrap();
    assert_eq!(
        persisted["text"],
        source
            .replace("2 50 # numbered", "16 222 # numbered")
            .replace(
                "\"Old.wav\" # optional",
                "\"Local alert.mp3;Two.wav\" 222 # optional"
            )
            .replace(
                "    Continue",
                "    DisableDropSoundIfAlertSound\r\n    Continue"
            )
    );
    for (number, name, value) in [
        (4, "CustomAlertSoundOptional", json!("\"../file.wav\" 100")),
        (5, "CustomAlertSoundOptional", json!("\"Local.wav\" 301")),
        (6, "PlayAlertSoundPositional", json!("")),
        (7, "DisableDropSoundIfAlertSound", Value::Null),
        (8, "SetFontSize", json!("")),
    ] {
        let rejected = wire.call(number, "validate_filter", json!({"target":h,"expected":pin,"ops":[{"op":"set_directive","rule_line":1,"name":name,"value":value}]}));
        assert_eq!(rejected["result"]["isError"], true, "{rejected}");
    }
    let off = wire.call(9, "propose_filter", json!({"target":h,"expected":pin,"ops":[{"op":"set_directive","rule_line":1,"name":"PlayAlertSoundPositional","value":"None"},{"op":"remove_directive","rule_line":1,"name":"CustomAlertSoundOptional"}]}));
    let off_id = off["result"]["structuredContent"]["proposal"]["id"]
        .as_str()
        .unwrap_or_else(|| panic!("{off}"));
    let off_doc = builds::filter_proposals::get(&builds::filter_proposals::inbox_dir(&db), off_id)
        .unwrap()
        .unwrap();
    assert_eq!(
        off_doc["text"],
        source
            .replace("2 50 # numbered", "None # numbered")
            .replace(
                "CustomAlertSoundOptional \"Old.wav\" # optional",
                "# optional"
            )
    );
    assert_eq!(
        builds::managed_filter::editor_copy(&store)
            .unwrap()
            .as_deref(),
        Some(source)
    );
    drop(wire);
    std::fs::remove_dir_all(db.parent().unwrap()).unwrap();
}

#[test]
fn filter_grant_reads_revision_line_edits_styles_and_large_upload() {
    let db = Wire::temp_db("filter-parity");
    let store = builds::Store::open(&db).unwrap();
    let mut w = Wire::launch(&["--builds-db", db.to_str().unwrap()]);
    w.session("filter-parity");
    let h = builds::managed_filter::HANDLE;
    assert_eq!(
        w.call(2, "get_filter", json!({"target":h}))["result"]["isError"],
        true
    );
    let source = "Show\n    BaseType == \"Bone Wand\"\n\nHide\n    Rarity Normal\n";
    builds::managed_filter::grant_copy(&store, source).unwrap();
    let read = w.call(3, "get_filter", json!({"target":h}));
    let result = &read["result"]["structuredContent"];
    let pin = result["expected"].clone();
    assert_eq!(result["text"], source);
    assert_eq!(result["rules"][1]["rule_line"], 4);
    let v = w.call(
        4,
        "validate_filter",
        json!({"target":h,"expected":pin,
        "text":"Show\n    BaseType == \"DefinitelyNotARealBase\"\n"}),
    );
    assert_eq!(
        v["result"]["structuredContent"]["validation"]["lint_warnings"], 1,
        "{v}"
    );
    let v = w.call(
        5,
        "validate_filter",
        json!({"target":h,"expected":pin,
        "text":"Show\n    BaseType == \"Bone Wand\"\n"}),
    );
    assert_eq!(
        v["result"]["structuredContent"]["validation"]["lint_warnings"], 0,
        "{v}"
    );
    let malformed = w.call(
        6,
        "propose_filter",
        json!({"target":h,"expected":pin,"text":"Show\n    SetFontSize banana\n"}),
    );
    assert_eq!(malformed["result"]["isError"], true);
    let invalid = w.call(
        7,
        "validate_filter",
        json!({"target":h,"expected":pin,
        "ops":[{"op":"duplicate_rule","rule_line":1,"garbage":true}]}),
    );
    assert_eq!(invalid["result"]["isError"], true);
    let duplicate=w.call(8,"propose_filter",json!({"target":h,"expected":pin,
        "ops":[{"op":"duplicate_rule","rule_line":1},{"op":"set_directive","rule_line":3,"name":"SetFontSize","value":"35"}]}));
    let id = duplicate["result"]["structuredContent"]["proposal"]["id"]
        .as_str()
        .unwrap_or_else(|| panic!("{duplicate}"));
    let dir = builds::filter_proposals::inbox_dir(&db);
    let persisted = builds::filter_proposals::get(&dir, id).unwrap().unwrap();
    assert_eq!(
        persisted["text"],
        "Show\n    BaseType == \"Bone Wand\"\nShow\n    BaseType == \"Bone Wand\"\n    SetFontSize 35\n\nHide\n    Rarity Normal\n"
    );
    assert_eq!(
        builds::managed_filter::editor_copy(&store)
            .unwrap()
            .as_deref(),
        Some(source)
    );
    let overlay=w.call(51,"propose_filter",json!({"target":h,"expected":pin,
        "ops":[{"op":"set_overlay","base_names":["Bone Wand"]},{"op":"remove_overlay"},{"op":"move_rule","from_line":4,"to_line":1},{"op":"set_continue","rule_line":1,"enabled":true}]}));
    let id = overlay["result"]["structuredContent"]["proposal"]["id"]
        .as_str()
        .unwrap_or_else(|| panic!("{overlay}"));
    let doc = builds::filter_proposals::get(&dir, id).unwrap().unwrap();
    // The move may leave a blank separator, but the rule header is always
    // resolved against the intermediate text.
    let text = doc["text"].as_str().unwrap();
    assert!(text.contains("Continue"));
    assert!(!text.contains("BEGIN NATIVE BUILD TARGETS"));
    let inserted = w.call(
        52,
        "propose_filter",
        json!({"target":h,"expected":pin,"ops":[
        {"op":"insert_base_rule","base_name":"Bone Wand","min_ilvl":80,"action":"Show"}]}),
    );
    let id = inserted["result"]["structuredContent"]["proposal"]["id"]
        .as_str()
        .unwrap_or_else(|| panic!("{inserted}"));
    assert!(
        builds::filter_proposals::get(&dir, id).unwrap().unwrap()["text"]
            .as_str()
            .unwrap()
            .starts_with("Show\n    BaseType == \"Bone Wand\"")
    );
    let sim = w.call(
        9,
        "simulate_filter",
        json!({"target":h,"expected":pin,"item":{"name":"Bone Wand"}}),
    );
    assert_eq!(
        sim["result"]["structuredContent"]["decision"]["action"], "Show",
        "{sim}"
    );
    let large = format!(
        "# {}\nShow\n    BaseType == \"Bone Wand\"\n",
        "X".repeat(24000)
    );
    let mut upload = Value::Null;
    let mut offset = 0;
    for (i, buf) in large.as_bytes().chunks(2048).enumerate() {
        let chunk = std::str::from_utf8(buf).unwrap();
        let mut a = json!({"target":h,"expected":pin,"offset":offset,"chunk":chunk,"complete":offset+buf.len()==large.len()});
        if !upload.is_null() {
            a["upload_id"] = upload.clone();
        }
        let r = w.call(10 + i as i64, "stage_filter_text", a);
        let r = &r["result"]["structuredContent"];
        upload = r["upload_id"].clone();
        offset += buf.len();
        assert_eq!(r["next_offset"], offset);
    }
    let p = w.call(
        40,
        "propose_filter",
        json!({"target":h,"expected":pin,"upload_id":upload}),
    );
    let id = p["result"]["structuredContent"]["proposal"]["id"]
        .as_str()
        .unwrap_or_else(|| panic!("{p}"));
    builds::filter_proposals::decide_filter(&dir, id, true, None).unwrap();
    builds::filter_proposals::apply_filter(&store, &dir, id).unwrap();
    assert_eq!(
        builds::managed_filter::editor_copy(&store)
            .unwrap()
            .as_deref(),
        Some(large.as_str())
    );
    assert_eq!(
        w.call(
            41,
            "get_filter",
            json!({"target":h,"expected":pin,"offset":0})
        )["result"]["isError"],
        true
    );
    let read = w.call(42, "get_filter", json!({"target":h}));
    let result = &read["result"]["structuredContent"];
    assert_eq!(result["text"], &large[..4096]);
    assert_eq!(result["next_offset"], 4096);
    let fresh = result["expected"].clone();
    builds::managed_filter::revoke_copy(&store).unwrap();
    assert_eq!(
        w.call(
            43,
            "get_filter",
            json!({"target":h,"expected":fresh,"offset":4096})
        )["result"]["isError"],
        true
    );
    drop(w);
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

#[test]
fn saved_read_tools_are_opt_in_pinned_and_nonmutating() {
    let path = Wire::temp_db("saved-calculation");
    let store = builds::Store::open(&path).unwrap();
    let release = catalog::default_release();
    let draft = store
        .create("Isolated calculated build", "Witch", "", false)
        .unwrap();
    let mut setup = builds::drafts::Workspace::default().to_json();
    setup["schema"] = json!(3);
    setup["level"] = json!(60);
    setup["weapon_view"] = json!(1);
    setup["weapon_scope"] = Value::Null;
    setup["jewels"] = Value::Null;
    setup["swap_gear"] = json!({"schema":1,"gear":{
        "mainHand":"Metadata/Items/Weapons/OneHandWeapons/Sceptres/FourSceptre8"
    },"skills":[]});
    let ws = builds::drafts::Workspace::from_json(&setup, &release).unwrap();
    store.save_workspace(draft.id, 0, &ws, &release).unwrap();
    let before = std::fs::read(&path).unwrap();
    let build_db = path.to_str().unwrap();
    let mut regular = Wire::launch(&["--builds-db", build_db]);
    regular.session("without-saved-reads");
    let listed = regular.rpc(2, "tools/list", json!({}));
    assert!(
        !listed["result"]["tools"]
            .as_array()
            .unwrap()
            .iter()
            .any(|t| t["name"] == "calculate_build" || t["name"] == "explain_stat")
    );
    assert!(
        regular
            .call(3, "calculate_build", json!({}))
            .get("error")
            .is_some()
    );
    drop(regular);

    let mut wire = Wire::launch(&["--builds-db", build_db, "--with-saved-calculations"]);
    wire.session("saved-read-fixture");
    let listed = wire.rpc(2, "tools/list", json!({}));
    for n in ["calculate_build", "explain_stat"] {
        let t = listed["result"]["tools"]
            .as_array()
            .unwrap()
            .iter()
            .find(|t| t["name"] == n)
            .unwrap();
        assert_eq!(t["annotations"]["readOnlyHint"], true);
    }
    let build = wire.call(3, "get_build", json!({"build_id":draft.id}));
    let pin = &build["result"]["structuredContent"]["calculation_expected"];
    assert_eq!(pin["workspace_rev"], 1);
    assert_eq!(pin["route_rev"], 0);
    assert_eq!(pin["campaign_rev"], 0);
    let section = wire.call(
        4,
        "calculate_build",
        json!({"build_id":draft.id,"weapon_set":"I","expected":pin,"section":"resources"}),
    );
    let out = &section["result"]["structuredContent"];
    assert_eq!(out["status"], "calculated");
    assert_eq!(out["output"]["maximum_life"]["status"], "verified_subtotal");
    let reason = wire.call(
        5,
        "explain_stat",
        json!({"build_id":draft.id,"weapon_set":"II","expected":pin,"stat":"mana_flask_recovery"}),
    );
    let row = &reason["result"]["structuredContent"];
    assert_eq!(row["weapon_set"], "II");
    assert_eq!(row["output"]["status"], "unavailable");
    assert_eq!(row["output"]["reason"], "unsupported_workspace_stat");
    let mut stale = pin.clone();
    stale["workspace_rev"] = json!(0);
    for changed in [stale, {
        let mut p = pin.clone();
        p["campaign_rev"] = json!(1);
        p
    }] {
        let stale = wire.call(
            6,
            "calculate_build",
            json!({"build_id":draft.id,"weapon_set":"I","expected":changed,"section":"resources"}),
        );
        assert_eq!(stale["result"]["structuredContent"]["status"], "stale");
    }
    let unsupported = wire.call(
        7,
        "calculate_build",
        json!({"build_id":0,"weapon_set":"I","expected":pin,"section":"resources"}),
    );
    assert_eq!(
        unsupported["result"]["structuredContent"]["reason"],
        "builtin_plan"
    );
    let unsupported = wire.call(
        8,
        "calculate_build",
        json!({"build_id":draft.id,"weapon_set":"I","expected":pin,"section":"dps"}),
    );
    assert_eq!(unsupported["result"]["isError"], true);
    let malformed = wire.call(
        9,
        "explain_stat",
        json!({"build_id":draft.id,"weapon_set":"III","expected":pin,"stat":"maximum_life"}),
    );
    assert_eq!(malformed["result"]["isError"], true);
    let get_spirit = |wire: &mut Wire, set| {
        wire.call(
            10,
            "explain_stat",
            json!({"build_id":draft.id,"weapon_set":set,"expected":pin,"stat":"spirit_pool"}),
        )["result"]["structuredContent"]["output"]
            .clone()
    };
    let i = get_spirit(&mut wire, "I");
    let ii = get_spirit(&mut wire, "II");
    assert_eq!(ii["value"], json!(100.0), "{ii}");
    assert_ne!(i["value"], ii["value"], "wrong set used: {i}");
    assert_eq!(std::fs::read(&path).unwrap(), before);
    drop(wire);
    std::fs::remove_dir_all(path.parent().unwrap()).unwrap();
}

#[test]
fn compare_gear_uses_both_pinned_planned_equipment_sides() {
    let path = Wire::temp_db("compare-gear-pins");
    let store = builds::Store::open(&path).unwrap();
    let release = catalog::default_release();
    let a = store.create("Planned A", "Witch", "", false).unwrap();
    let b = store.create("Planned B", "Witch", "", false).unwrap();
    let make = |weapon| {
        let w = json!({"schema":1,"level":60,"loadout":{"schema":1,"gear":{"mainHand":weapon},"skills":[]}});
        builds::drafts::Workspace::from_json(&w, &release).unwrap()
    };
    let bow = "Metadata/Items/Weapons/TwoHandWeapons/Bows/FourBow2";
    store
        .save_workspace(a.id, 0, &make(WAND), &release)
        .unwrap();
    store.save_workspace(b.id, 0, &make(bow), &release).unwrap();
    let before = std::fs::read(&path).unwrap();
    let spec = [
        "--builds-db",
        path.to_str().unwrap(),
        "--with-saved-calculations",
    ];
    let mut regular = Wire::launch(&spec[..2]);
    regular.session("without-compare");
    assert!(
        regular
            .call(2, "compare_gear", json!({}))
            .get("error")
            .is_some()
    );
    drop(regular);
    let mut wire = Wire::launch(&spec);
    wire.session("pinned-gear-fixture");
    let pa=wire.call(3,"get_build",json!({"build_id":a.id}))["result"]["structuredContent"]["calculation_expected"].clone();
    let pb=wire.call(4,"get_build",json!({"build_id":b.id}))["result"]["structuredContent"]["calculation_expected"].clone();
    let mut input = json!({"from":{"build_id":a.id,"expected":pa},"to":{"build_id":b.id,"expected":pb},"weapon_set":"I"});
    let first = wire.call(5, "compare_gear", input.clone());
    let result = &first["result"]["structuredContent"];
    assert_eq!(result["status"], "compared", "{first}");
    assert!(
        result["changes"].to_string().contains("Bone Wand"),
        "{result}"
    );
    assert!(
        result["changes"].to_string().contains("Shortbow"),
        "{result}"
    );
    input["weapon_set"] = json!("II");
    let alternate = wire.call(6, "compare_gear", input.clone());
    assert_eq!(
        alternate["result"]["structuredContent"]["change_count"], 0,
        "{alternate}"
    );
    assert_eq!(std::fs::read(&path).unwrap(), before);
    store.save_workspace(b.id, 1, &make(bow), &release).unwrap();
    let edited = std::fs::read(&path).unwrap();
    let stale = wire.call(7, "compare_gear", input.clone());
    assert_eq!(stale["result"]["structuredContent"]["sides"], json!(["to"]));
    assert!(
        stale["result"]["structuredContent"]
            .get("changes")
            .is_none()
    );
    input["from"]["expected"]["workspace_rev"] = json!(0);
    let both = wire.call(8, "compare_gear", input.clone());
    assert_eq!(
        both["result"]["structuredContent"]["sides"],
        json!(["from", "to"])
    );
    input["to"]["build_id"] = json!(0);
    let unsupported = wire.call(9, "compare_gear", input);
    assert_eq!(
        unsupported["result"]["structuredContent"]["reason"],
        "builtin_plan"
    );
    assert_eq!(std::fs::read(&path).unwrap(), edited);
    drop(wire);
    std::fs::remove_dir_all(path.parent().unwrap()).unwrap();
}

#[test]
fn preview_passive_route_reuses_budget_graph_and_does_not_allocate() {
    let path = Wire::temp_db("passive-route-preview");
    let store = builds::Store::open(&path).unwrap();
    let mut setup = Wire::launch(&["--builds-db", path.to_str().unwrap(), "--auto-approve"]);
    setup.session("disposable-route-setup");
    let made = setup.call(
        2,
        "propose_build",
        json!({
            "name":"Preview test","class":"Witch","ascendancy":"Infernalist",
            "ops":[{"op":"set_budget","points":60}]
        }),
    );
    let id = made["result"]["structuredContent"]["applied"]["build_id"]
        .as_i64()
        .unwrap();
    assert!(
        setup
            .call(3, "preview_passive_route", json!({}))
            .get("error")
            .is_some()
    );
    drop(setup);
    let mut wire = Wire::launch(&[
        "--builds-db",
        path.to_str().unwrap(),
        "--with-saved-calculations",
    ]);
    wire.session("disposable-route-reader");
    let pin=wire.call(2,"get_build",json!({"build_id":id}))["result"]["structuredContent"]["calculation_expected"].clone();
    let before = std::fs::read(&path).unwrap();
    let mut args = json!({"build_id":id,"expected":pin,"target_node_id":"4739"});
    let tested = wire.call(3, "preview_passive_route", args.clone());
    let route = &tested["result"]["structuredContent"];
    assert_eq!(route["status"], "preview", "{tested}");
    assert_eq!(route["cost"], 1);
    assert_eq!(route["nodes"], json!(["4739"]));
    assert_eq!(route["main_used_after"], 1);
    args["target_node_id"] = json!("99999999");
    let unknown = wire.call(4, "preview_passive_route", args.clone());
    assert_eq!(
        unknown["result"]["structuredContent"]["reason"],
        "unknown_node"
    );
    args["target_node_id"] = json!("4739");
    assert_eq!(std::fs::read(&path).unwrap(), before);
    let (rev, mut current) = store.load_route(id).unwrap().unwrap();
    current["budget"] = json!(0);
    store.save_route(id, rev, &current).unwrap();
    let after = std::fs::read(&path).unwrap();
    let stale = wire.call(5, "preview_passive_route", args.clone());
    assert_eq!(stale["result"]["structuredContent"]["status"], "stale");
    assert!(stale["result"]["structuredContent"].get("nodes").is_none());
    args["expected"]["route_rev"] = json!(rev + 1);
    let unaffordable = wire.call(6, "preview_passive_route", args);
    assert_eq!(
        unaffordable["result"]["structuredContent"]["status"], "unaffordable",
        "{unaffordable}"
    );
    assert_eq!(std::fs::read(&path).unwrap(), after);
    drop(wire);
    std::fs::remove_dir_all(path.parent().unwrap()).unwrap();
}

#[test]
#[ignore = "requires pinned dataset"]
fn native_pinned_gained_chaos_is_typed_over_stdio_in_both_sets() {
    let release = catalog::default_release();
    let db = Wire::temp_db("gain-matrix");
    let store = builds::Store::open(&db).unwrap();
    let build = store
        .create("Gain fixture", "Witch", "Infernalist", false)
        .unwrap();
    let tree = catalog::tree_for(&release, "Witch", Some("Infernalist")).unwrap();
    let graph = passives::RouteGraph::with_ascendancy(&tree, "Witch", "Infernalist").unwrap();
    let initial = graph
        .set_budget(&passives::RouteState::default(), 120)
        .unwrap();
    let path = graph.shortest_route(&initial, "23738").unwrap().unwrap();
    let route = graph.apply_route(&initial, &path).unwrap();
    store.save_route(build.id, 0, &route.to_json()).unwrap();
    let mut w = builds::drafts::Workspace::default();
    let c = builds::drafts::Catalog::new(&release);
    w.level = Some(90);
    w.place_skill(0, "Metadata/Items/Gem/SkillGemEntangle", &c)
        .unwrap();
    w.set_planned_gem_level(0, Some(20), &c).unwrap();
    store.save_workspace(build.id, 0, &w, &release).unwrap();
    let before = store.export_backup(build.id).unwrap();
    let mut wire = Wire::launch(&[
        "--builds-db",
        db.to_str().unwrap(),
        "--with-saved-calculations",
    ]);
    wire.session("native-gain");
    for set in ["I", "II"] {
        let meta = wire.call(
            2,
            "get_build_state",
            json!({"build_id":build.id,"source":"planned","weapon_set":set,"section":"metadata"}),
        );
        let pin = meta["result"]["structuredContent"]["expected"].clone();
        let data=wire.call(3,"calculate_saved_build",json!({"build_id":build.id,"source":"planned","weapon_set":set,"section":"skill_damage","expected":pin}));
        let part = &data["result"]["structuredContent"]["output"]["reports"]["rows"][0]["parts"][0];
        let typed = part["typedDamage"].as_array().unwrap();
        assert!(
            typed
                .iter()
                .any(|t| t["type"] == "Chaos" && t["hitRange"][0].as_f64().unwrap() > 0.),
            "{data}"
        );
        assert_eq!(
            typed
                .iter()
                .map(|t| t["hitRange"][0].as_f64().unwrap())
                .sum::<f64>(),
            part["hitRange"][0].as_f64().unwrap()
        );
    }
    assert_eq!(store.export_backup(build.id).unwrap(), before);
    drop(wire);
    drop(store);
    std::fs::remove_dir_all(db.parent().unwrap()).unwrap();
}

#[test]
#[ignore = "requires pinned dataset"]
fn native_free_hound_grant_is_visible_over_stdio_without_a_gem_slot() {
    let release = catalog::default_release();
    let db = Wire::temp_db("hound-grant");
    let store = builds::Store::open(&db).unwrap();
    let build = store
        .create("Hound fixture", "Witch", "Infernalist", false)
        .unwrap();
    let tree = catalog::tree_for(&release, "Witch", Some("Infernalist")).unwrap();
    let graph = passives::RouteGraph::with_ascendancy(&tree, "Witch", "Infernalist").unwrap();
    let mut route = passives::RouteState::default();
    for id in ["39470", "17754", "770", "10694"] {
        route = graph.toggle(&route, id).unwrap();
    }
    store.save_route(build.id, 0, &route.to_json()).unwrap();
    let mut w = builds::drafts::Workspace::default();
    w.level = Some(84);
    store.save_workspace(build.id, 0, &w, &release).unwrap();
    let before = store.export_backup(build.id).unwrap();
    let mut wire = Wire::launch(&[
        "--builds-db",
        db.to_str().unwrap(),
        "--with-saved-calculations",
    ]);
    wire.session("native-hound-grant");
    for set in ["I", "II"] {
        let meta = wire.call(
            2,
            "get_build_state",
            json!({"build_id":build.id,"source":"planned","weapon_set":set,"section":"metadata"}),
        );
        let pin = meta["result"]["structuredContent"]["expected"].clone();
        let mut args = json!({"build_id":build.id,"source":"planned","weapon_set":set,"section":"skill_damage","expected":pin});
        let damage = wire.call(3, "calculate_saved_build", args.clone());
        let rows = &damage["result"]["structuredContent"]["output"]["reports"];
        assert_eq!(rows["total"], 1, "{damage}");
        let hound = &rows["rows"][0];
        assert_eq!(hound["skill"], "Summon Infernal Hound");
        assert_eq!(hound["actor"], "minion");
        assert!(hound["parts"][0]["dps"].as_f64().unwrap() > 0.);
        args["section"] = json!("conditions");
        let conditions = wire.call(4, "calculate_saved_build", args);
        let rows = &conditions["result"]["structuredContent"]["output"]["groups"]["rows"];
        assert!(
            rows.as_array()
                .unwrap()
                .iter()
                .any(|g| g["name"] == "Summon Infernal Hound" && g["actor"] == "minion"),
            "{conditions}"
        );
    }
    assert_eq!(store.export_backup(build.id).unwrap(), before);
    let id = builds::drafts::hound_grant::HOUND_GEM;
    let metadata = wire.call(
        5,
        "get_build_state",
        json!({"build_id":build.id,"source":"planned","weapon_set":"I","section":"metadata"}),
    );
    let pin = metadata["result"]["structuredContent"]["expected"].clone();
    let grants=wire.call(6,"get_build_state",json!({"build_id":build.id,"source":"planned","weapon_set":"I","section":"granted_skills","expected":pin}));
    assert_eq!(
        grants["result"]["structuredContent"]["output"]["rows"][0]["capacity"], 3,
        "{grants}"
    );
    let choices=wire.call(7,"get_build_state",json!({"build_id":build.id,"source":"planned","weapon_set":"I","section":"granted_support_choices","socket":0,"gem_id":id,"query":"Meat Shield II","expected":pin}));
    let support = "Metadata/Items/Gems/SupportGemMeatShieldTwo";
    assert!(
        choices["result"]["structuredContent"]["output"]["rows"]
            .as_array()
            .unwrap()
            .iter()
            .any(|r| r["id"] == support),
        "{choices}"
    );
    let read = wire.call(8, "get_build", json!({"build_id":build.id}));
    let expect = read["result"]["structuredContent"]["expect"].clone();
    let bad=wire.call(9,"propose_build_edits",json!({"build_id":build.id,"expected":expect,"ops":[{"op":"set_granted_count","source":"planned","gem_id":id,"weapon_set":1,"count":4}]}));
    assert_eq!(bad["result"]["isError"], true, "{bad}");
    let ops = json!([{"op":"set_granted_support","source":"planned","gem_id":id,"socket":0,"support_id":support},{"op":"set_granted_count","source":"planned","gem_id":id,"weapon_set":1,"count":3},{"op":"set_granted_count","source":"planned","gem_id":id,"weapon_set":2,"count":1}]);
    let proposal = wire.call(
        10,
        "propose_build_edits",
        json!({"build_id":build.id,"expected":expect,"ops":ops}),
    );
    let doc = &proposal["result"]["structuredContent"]["proposal"];
    assert_eq!(doc["status"], "pending", "{proposal}");
    assert_eq!(store.export_backup(build.id).unwrap(), before);
    let proposal_id = doc["id"].as_str().unwrap();
    builds::proposals::decide(&builds::proposals::inbox_dir(&db), proposal_id, true, None).unwrap();
    builds::proposals::apply(&store, &db, &release, proposal_id).unwrap();
    for (set, count) in [("I", 3), ("II", 1)] {
        let meta = wire.call(
            11,
            "get_build_state",
            json!({"build_id":build.id,"source":"planned","weapon_set":set,"section":"metadata"}),
        );
        let pin = meta["result"]["structuredContent"]["expected"].clone();
        let data=wire.call(12,"calculate_saved_build",json!({"build_id":build.id,"source":"planned","weapon_set":set,"section":"skill_damage","expected":pin}));
        let row = &data["result"]["structuredContent"]["output"]["reports"]["rows"][0];
        assert_eq!(row["roster_dps"]["count"], count, "{data}");
        assert!(row["roster_dps"]["total"].as_f64().unwrap() > 0.);
    }
    let (_, saved) = store.load_workspace(build.id, &release).unwrap().unwrap();
    assert_eq!(
        saved
            .skill_slots(&builds::drafts::Catalog::new(&release))
            .used,
        0
    );
    assert_eq!(saved.loadout.groups()[0].supports(), &[support.to_owned()]);
    drop(wire);
    drop(store);
    std::fs::remove_dir_all(db.parent().unwrap()).unwrap();
}

#[test]
#[ignore = "requires pinned dataset"]
fn native_rarity_and_consumption_are_explicit_and_final_only_over_stdio() {
    let release = catalog::default_release();
    let db = Wire::temp_db("target-lifecycle");
    let store = builds::Store::open(&db).unwrap();
    let build = store
        .create("Lifecycle fixture", "Witch", "Infernalist", false)
        .unwrap();
    let c = builds::drafts::Catalog::new(&release);
    let mut w = builds::drafts::Workspace::default();
    w.place_skill(0, "Metadata/Items/Gem/SkillGemBoneCage", &c)
        .unwrap();
    w.set_planned_gem_level(0, Some(20), &c).unwrap();
    w.loadout = w
        .loadout
        .add_support(0, "Metadata/Items/Gems/SupportGemBreakingPin", &c)
        .unwrap();
    store.save_workspace(build.id, 0, &w, &release).unwrap();
    let before = store.export_backup(build.id).unwrap();
    let mut wire = Wire::launch(&[
        "--builds-db",
        db.to_str().unwrap(),
        "--with-saved-calculations",
    ]);
    wire.session("native-target-lifecycle");
    let meta = wire.call(
        2,
        "get_build_state",
        json!({"build_id":build.id,"source":"planned","weapon_set":"I","section":"metadata"}),
    );
    let expected = meta["result"]["structuredContent"]["expected"].clone();
    let mut args = json!({"build_id":build.id,"source":"planned","weapon_set":"I","section":"conditions","expected":expected,"condition_target":{"breaking_pin_source":0,"enemy_rarity":"normal"}});
    let r = wire.call(3, "calculate_saved_build", args.clone());
    let hit = &r["result"]["structuredContent"]["output"]["groups"]["rows"][0]["hits"][0]["condition_scenario"];
    assert_eq!(hit["armour_break_per_hit"]["normal"][0], 4917., "{r}");
    args["condition_target"]["enemy_rarity"] = json!("rare");
    args["condition_target"]["consumption"] =
        json!({"condition":"pin","consumed_before":0,"additional_allowed":0});
    let r = wire.call(4, "calculate_saved_build", args.clone());
    let hit = &r["result"]["structuredContent"]["output"]["groups"]["rows"][0]["hits"][0]["condition_scenario"];
    assert_eq!(hit["consumption_reference"]["remaining_after"], 1, "{r}");
    assert_eq!(hit["consumption_reference"]["immunity_seconds"], 0);
    args["condition_target"]["consumption"]["consumed_before"] = json!(1);
    let r = wire.call(5, "calculate_saved_build", args.clone());
    let hit = &r["result"]["structuredContent"]["output"]["groups"]["rows"][0]["hits"][0]["condition_scenario"];
    assert_eq!(hit["consumption_reference"]["remaining_after"], 0);
    assert_eq!(hit["consumption_reference"]["immunity_seconds"], 1);
    args["condition_target"]["consumption"]["consumed_before"] = json!(2);
    let bad = wire.call(6, "calculate_saved_build", args);
    assert!(
        bad["result"]["isError"] == true || bad["error"].is_object(),
        "{bad}"
    );
    assert_eq!(store.export_backup(build.id).unwrap(), before);
    drop(wire);
    drop(store);
    std::fs::remove_dir_all(db.parent().unwrap()).unwrap();
}

#[test]
#[ignore = "requires pinned dataset"]
fn native_impale_deposit_and_extract_are_separate_over_stdio() {
    let release = catalog::default_release();
    let db = Wire::temp_db("impale-events");
    let store = builds::Store::open(&db).unwrap();
    let build = store
        .create("Impale fixture", "Witch", "Infernalist", false)
        .unwrap();
    let c = builds::drafts::Catalog::new(&release);
    let mut w = builds::drafts::Workspace::default();
    for (i, id) in [
        "Metadata/Items/Gem/SkillGemBonestorm",
        "Metadata/Items/Gems/SkillGemArmourBreaker",
    ]
    .into_iter()
    .enumerate()
    {
        w.place_skill(i, id, &c).unwrap();
        w.set_planned_gem_level(i, Some(20), &c).unwrap();
    }
    for set in [1, 2] {
        w.weapon_view = set;
        w.equip_base(
            loadout::Slot::MainHand,
            Some("Metadata/Items/Weapons/TwoHandWeapons/TwoHandMaces/FourTwoHandMace2"),
            &c,
        )
        .unwrap();
    }
    w.weapon_view = 1;
    store.save_workspace(build.id, 0, &w, &release).unwrap();
    let before = store.export_backup(build.id).unwrap();
    let mut wire = Wire::launch(&[
        "--builds-db",
        db.to_str().unwrap(),
        "--with-saved-calculations",
    ]);
    wire.session("native-impale-events");
    for set in ["I", "II"] {
        let meta = wire.call(
            2,
            "get_build_state",
            json!({"build_id":build.id,"source":"planned","weapon_set":set,"section":"metadata"}),
        );
        let expected = meta["result"]["structuredContent"]["expected"].clone();
        let mut args = json!({"build_id":build.id,"source":"planned","weapon_set":set,"section":"conditions","expected":expected,"condition_facts":["enemy_poisoned"],"condition_target":{"prior_impales":[{"kind":"physical","magnitude":300},{"kind":"physical","magnitude":100}]}});
        let r = wire.call(3, "calculate_saved_build", args.clone());
        let rows = r["result"]["structuredContent"]["output"]["groups"]["rows"]
            .as_array()
            .unwrap();
        let dep = rows
            .iter()
            .filter(|g| g["name"] == "Bonestorm")
            .flat_map(|g| g["hits"].as_array().unwrap())
            .find(|h| h["condition_scenario"]["impale_normal"]["deposit"].is_object())
            .unwrap_or_else(|| panic!("{r}"));
        assert!(dep["condition_scenario"]["impale_normal"]["extraction"].is_null());
        let ext = rows
            .iter()
            .filter(|g| g["name"] == "Armour Breaker")
            .flat_map(|g| g["hits"].as_array().unwrap())
            .find(|h| h["condition_scenario"]["impale_normal"]["extraction"].is_object())
            .unwrap_or_else(|| panic!("{r}"));
        assert_eq!(
            ext["condition_scenario"]["impale_normal"]["extraction"]["physical_added"],
            300.
        );
        assert_eq!(
            ext["condition_scenario"]["impale_normal"]["extraction"]["poisoned_secondary_physical"],
            60.
        );
        args["condition_target"] = json!({"prior_impales":[{"kind":"unknown","magnitude":300}]});
        let bad = wire.call(4, "calculate_saved_build", args);
        assert!(
            bad["result"]["isError"] == true || bad["error"].is_object(),
            "{bad}"
        );
    }
    assert_eq!(store.export_backup(build.id).unwrap(), before);
    drop(wire);
    drop(store);
    std::fs::remove_dir_all(db.parent().unwrap()).unwrap();
}

#[test]
#[ignore = "requires pinned dataset"]
fn native_release_one_target_debuffs_apply_to_exact_saved_hit() {
    let release = catalog::default_release();
    let db = Wire::temp_db("release-one-target");
    let store = builds::Store::open(&db).unwrap();
    let build = store
        .create("Debuff fixture", "Witch", "Infernalist", false)
        .unwrap();
    let c = builds::drafts::Catalog::new(&release);
    let mut w = builds::drafts::Workspace::default();
    w.place_skill(0, "Metadata/Items/Gem/SkillGemEntangle", &c)
        .unwrap();
    w.set_planned_gem_level(0, Some(20), &c).unwrap();
    store.save_workspace(build.id, 0, &w, &release).unwrap();
    let before = store.export_backup(build.id).unwrap();
    let mut wire = Wire::launch(&[
        "--builds-db",
        db.to_str().unwrap(),
        "--with-saved-calculations",
    ]);
    wire.session("native-release-one-target");
    for set in ["I", "II"] {
        let meta = wire.call(
            2,
            "get_build_state",
            json!({"build_id":build.id,"source":"planned","weapon_set":set,"section":"metadata"}),
        );
        let expected = meta["result"]["structuredContent"]["expected"].clone();
        let mut args = json!({"build_id":build.id,"source":"planned","weapon_set":set,"section":"conditions","expected":expected,"condition_target":{"defences":{"armour":0,"cold":0,"fire":0,"lightning":0,"chaos":0}}});
        let base = wire.call(3, "calculate_saved_build", args.clone());
        let hit = &base["result"]["structuredContent"]["output"]["groups"]["rows"][0]["hits"][0]["condition_scenario"];
        let chance = hit["crit_chance"].as_f64().unwrap();
        let normal = hit["effective_normal_hit"][0].as_f64().unwrap();
        args["condition_target"]["critical_weakness_stacks"] = json!(3);
        args["condition_facts"] = json!(["enemy_fully_armour_broken"]);
        let changed = wire.call(4, "calculate_saved_build", args.clone());
        let hit = &changed["result"]["structuredContent"]["output"]["groups"]["rows"][0]["hits"][0]
            ["condition_scenario"];
        assert_eq!(
            hit["critical_weakness_adjusted_chance"],
            (chance + 3.).min(100.),
            "{changed}"
        );
        assert_eq!(hit["effective_normal_hit"][0], normal * 1.25);
        args["condition_facts"] = json!(["enemy_fully_armour_broken", "enemy_sundered_armour"]);
        let r = wire.call(5, "calculate_saved_build", args.clone());
        let hit = &r["result"]["structuredContent"]["output"]["groups"]["rows"][0]["hits"][0]["condition_scenario"];
        assert_eq!(hit["effective_normal_hit"][0], normal * 1.5);
        args["condition_target"]["critical_weakness_stacks"] = json!(11);
        let invalid = wire.call(6, "calculate_saved_build", args);
        assert!(
            invalid["result"]["isError"] == true || invalid["error"].is_object(),
            "{invalid}"
        );
    }
    assert_eq!(store.export_backup(build.id).unwrap(), before);
    drop(wire);
    drop(store);
    std::fs::remove_dir_all(db.parent().unwrap()).unwrap();
}

#[test]
#[ignore = "requires pinned release data"]
fn native_surpassing_impale_passive_branches_over_stdio() {
    let release = catalog::default_release();
    let db = Wire::temp_db("surpassing-impale");
    let store = builds::Store::open(&db).unwrap();
    let build = store
        .create("Surpassing fixture", "Witch", "Infernalist", false)
        .unwrap();
    let tree = catalog::tree_for(&release, "Witch", Some("Infernalist")).unwrap();
    let graph = passives::RouteGraph::with_ascendancy(&tree, "Witch", "Infernalist").unwrap();
    let initial = graph
        .set_budget(&passives::RouteState::default(), 120)
        .unwrap();
    let path = graph.shortest_route(&initial, "8246").unwrap().unwrap();
    let route = graph.apply_route(&initial, &path).unwrap();
    store.save_route(build.id, 0, &route.to_json()).unwrap();
    let c = builds::drafts::Catalog::new(&release);
    let mut w = builds::drafts::Workspace::default();
    w.level = Some(90);
    w.place_skill(0, "Metadata/Items/Gems/SkillGemArmourBreaker", &c)
        .unwrap();
    w.set_planned_gem_level(0, Some(20), &c).unwrap();
    for set in [1, 2] {
        w.weapon_view = set;
        w.equip_base(
            loadout::Slot::MainHand,
            Some("Metadata/Items/Weapons/TwoHandWeapons/TwoHandMaces/FourTwoHandMace2"),
            &c,
        )
        .unwrap();
    }
    w.weapon_view = 1;
    store.save_workspace(build.id, 0, &w, &release).unwrap();
    let before = store.export_backup(build.id).unwrap();
    let mut wire = Wire::launch(&[
        "--builds-db",
        db.to_str().unwrap(),
        "--with-saved-calculations",
    ]);
    wire.session("native-surpassing");
    for set in ["I", "II"] {
        let meta = wire.call(
            2,
            "get_build_state",
            json!({"build_id":build.id,"source":"planned","weapon_set":set,"section":"metadata"}),
        );
        let expected = meta["result"]["structuredContent"]["expected"].clone();
        let args = json!({"build_id":build.id,"source":"planned","weapon_set":set,"section":"conditions","expected":expected,"condition_target":{"defences":{"armour":1000,"chaos":0},"prior_impales":[{"kind":"physical","magnitude":300},{"kind":"spectral","magnitude":100}]}});
        let r = wire.call(3, "calculate_saved_build", args);
        let hit = &r["result"]["structuredContent"]["output"]["groups"]["rows"][0]["hits"][0]["condition_scenario"];
        let branches = hit["impale_normal_branches"]
            .as_array()
            .unwrap_or_else(|| panic!("{r}"));
        assert_eq!(branches.len(), 2, "{r}");
        assert_eq!(branches[0]["probability_percent"], 85.);
        assert_eq!(branches[1]["probability_percent"], 15.);
        assert_eq!(branches[0]["extraction"]["physical_added"], 300.);
        assert_eq!(branches[1]["extraction"]["chaos_added"], 100.);
        assert!(branches[0]["effective_hit"].is_array());
        assert!(hit["effective_normal_hit"].is_null());
    }
    assert_eq!(store.export_backup(build.id).unwrap(), before);
    drop(wire);
    drop(store);
    std::fs::remove_dir_all(db.parent().unwrap()).unwrap();
}

#[test]
#[ignore = "requires pinned release data"]
fn native_ordinary_jewel_surpassing_branches_over_stdio() {
    let release = catalog::default_release();
    let db = Wire::temp_db("ordinary-jewel-surpassing");
    let store = builds::Store::open(&db).unwrap();
    let build = store
        .create("Ordinary jewel fixture", "Witch", "Infernalist", false)
        .unwrap();
    let c = builds::drafts::Catalog::new(&release);
    let mut w = builds::drafts::Workspace::default();
    w.level = Some(90);
    w.weapon_scope = Some(
        json!({"schema":1,"class":"Witch","sharedPool":15,"perSetCap":1,
        "shared":["44871","56216","9485","60685","1826","39037","57710","40783","15358","10320","14548","3443","55180","28544"],
        "set1":["63545"],"set2":["41905"]}),
    );
    w.jewels = Some(
        json!({"schema":1,"catalog":catalog::DATASET,"socketed":{"28544":{
            "id":"Metadata/Items/Jewels/JewelDex","rarity":"Magic","mods":[{"id":"JewelImpaleSurpassingExtract","roll":10}]
        }}}),
    );
    w.place_skill(0, "Metadata/Items/Gems/SkillGemArmourBreaker", &c)
        .unwrap();
    w.set_planned_gem_level(0, Some(20), &c).unwrap();
    for set in [1, 2] {
        w.weapon_view = set;
        w.equip_base(
            loadout::Slot::MainHand,
            Some("Metadata/Items/Weapons/TwoHandWeapons/TwoHandMaces/FourTwoHandMace2"),
            &c,
        )
        .unwrap();
    }
    w.weapon_view = 1;
    store.save_workspace(build.id, 0, &w, &release).unwrap();
    let before = store.export_backup(build.id).unwrap();
    let mut wire = Wire::launch(&[
        "--builds-db",
        db.to_str().unwrap(),
        "--with-saved-calculations",
    ]);
    wire.session("native-ordinary-jewel");
    for set in ["I", "II"] {
        let meta = wire.call(
            2,
            "get_build_state",
            json!({"build_id":build.id,"source":"planned","weapon_set":set,"section":"metadata"}),
        );
        let expected = meta["result"]["structuredContent"]["expected"].clone();
        let args = json!({"build_id":build.id,"source":"planned","weapon_set":set,"section":"conditions","expected":expected,"condition_target":{"defences":{"armour":1000,"chaos":0},"prior_impales":[{"kind":"physical","magnitude":300},{"kind":"spectral","magnitude":100}]}});
        let r = wire.call(3, "calculate_saved_build", args);
        let hit = &r["result"]["structuredContent"]["output"]["groups"]["rows"][0]["hits"][0]["condition_scenario"];
        let branches = hit["impale_normal_branches"]
            .as_array()
            .unwrap_or_else(|| panic!("{r}"));
        assert_eq!(branches.len(), 2, "{r}");
        assert_eq!(branches[0]["probability_percent"], 90.);
        assert_eq!(branches[1]["probability_percent"], 10.);
        assert_eq!(branches[0]["extraction"]["physical_added"], 300.);
        assert_eq!(branches[1]["extraction"]["chaos_added"], 100.);
        assert!(branches[0]["effective_hit"].is_array());
        assert!(hit["effective_normal_hit"].is_null());
    }
    assert_eq!(store.export_backup(build.id).unwrap(), before);
    drop(wire);
    drop(store);
    std::fs::remove_dir_all(db.parent().unwrap()).unwrap();
}

#[test]
#[ignore = "requires pinned release data"]
fn native_disconnected_jewel_proposal_and_dependency_refusal_over_stdio() {
    let release = catalog::default_release();
    let db = Wire::temp_db("disconnected-jewel");
    let store = builds::Store::open(&db).unwrap();
    let build = store
        .create("Disconnected fixture", "Witch", "Infernalist", false)
        .unwrap();
    let mut w = builds::drafts::Workspace::default();
    w.weapon_scope = Some(
        json!({"schema":1,"class":"Witch","sharedPool":20,"perSetCap":3,
        "shared":["44871","56216","9485","60685","1826","39037","57710","40783","15358","10320","14548","3443","55180","28544"],"set1":[],"set2":[]}),
    );
    store.save_workspace(build.id, 0, &w, &release).unwrap();
    let baseline = store.export_backup(build.id).unwrap();
    let mut wire = Wire::launch(&[
        "--builds-db",
        db.to_str().unwrap(),
        "--with-saved-calculations",
    ]);
    wire.session("disconnected-jewels");
    let read = wire.call(2, "get_build", json!({"build_id":build.id}));
    let expect = read["result"]["structuredContent"]["expect"].clone();
    let edit=wire.call(3,"propose_build_edits",json!({"build_id":build.id,"expected":expect,"ops":[
        {"op":"equip_jewel","node_id":"28544","jewel":{"id":"unique:263","rarity":"Unique","mods":[],"variant":{"keystone":"45202"}}},
        {"op":"assign_passive_scope","node_id":"47420","scope":"set1"}
    ]}));
    let doc = &edit["result"]["structuredContent"]["proposal"];
    assert_eq!(doc["status"], "pending", "{edit}");
    assert_eq!(store.export_backup(build.id).unwrap(), baseline);
    let id = doc["id"].as_str().unwrap();
    builds::proposals::decide(&builds::proposals::inbox_dir(&db), id, true, None).unwrap();
    builds::proposals::apply(&store, &db, &release, id).unwrap();
    let after = store.export_backup(build.id).unwrap();
    let (_, saved) = store.load_workspace(build.id, &release).unwrap().unwrap();
    assert_eq!(
        saved.weapon_scope.as_ref().unwrap()["set1"],
        json!(["47420"])
    );
    assert_eq!(saved.weapon_scope.as_ref().unwrap()["set2"], json!([]));
    let read = wire.call(4, "get_build", json!({"build_id":build.id}));
    let expect = read["result"]["structuredContent"]["expect"].clone();
    for op in [
        json!({"op":"assign_passive_scope","node_id":"11048","scope":"set1"}),
        json!({"op":"remove_jewel","node_id":"28544"}),
        json!({"op":"refund_scoped_passive","node_id":"28544"}),
    ] {
        let rejected = wire.call(
            5,
            "propose_build_edits",
            json!({"build_id":build.id,"expected":expect,"ops":[op]}),
        );
        assert_eq!(rejected["result"]["isError"], true, "{rejected}");
        assert_eq!(store.export_backup(build.id).unwrap(), after);
    }
    drop(wire);
    drop(store);
    std::fs::remove_dir_all(db.parent().unwrap()).unwrap();
}

#[test]
#[ignore = "requires pinned release data"]
fn native_signed_radius_jewel_requires_exact_signed_value_over_stdio() {
    let release = catalog::default_release();
    let db = Wire::temp_db("signed-radius-jewel");
    let store = builds::Store::open(&db).unwrap();
    let build = store
        .create("Signed radius fixture", "Witch", "Infernalist", false)
        .unwrap();
    let mut w = builds::drafts::Workspace::default();
    w.weapon_scope = Some(
        json!({"schema":1,"class":"Witch","sharedPool":15,"perSetCap":1,
        "shared":["44871","56216","9485","60685","1826","39037","57710","40783","15358","10320","14548","3443","55180","28544"],
        "set1":["53975"],"set2":["41905"]}),
    );
    store.save_workspace(build.id, 0, &w, &release).unwrap();
    let baseline = store.export_backup(build.id).unwrap();
    let mut wire = Wire::launch(&[
        "--builds-db",
        db.to_str().unwrap(),
        "--with-saved-calculations",
    ]);
    wire.session("signed-radius");
    let read = wire.call(2, "get_build", json!({"build_id":build.id}));
    let expect = read["result"]["structuredContent"]["expect"].clone();
    let op = |roll| json!({"op":"equip_jewel","node_id":"28544","jewel":{"id":"Metadata/Items/Jewels/JewelRadiusDiamond","rarity":"Magic","mods":[{"id":"JewelRadiusSlowEffectOnSelf","roll":roll}]}});
    let bad = wire.call(
        3,
        "propose_build_edits",
        json!({"build_id":build.id,"expected":expect,"ops":[op(4)]}),
    );
    assert_eq!(bad["result"]["isError"], true, "{bad}");
    let good = wire.call(
        4,
        "propose_build_edits",
        json!({"build_id":build.id,"expected":expect,"ops":[op(-4)]}),
    );
    let doc = &good["result"]["structuredContent"]["proposal"];
    assert_eq!(doc["status"], "pending", "{good}");
    assert_eq!(store.export_backup(build.id).unwrap(), baseline);
    let id = doc["id"].as_str().unwrap();
    builds::proposals::decide(&builds::proposals::inbox_dir(&db), id, true, None).unwrap();
    builds::proposals::apply(&store, &db, &release, id).unwrap();
    let (_, saved) = store.load_workspace(build.id, &release).unwrap().unwrap();
    assert_eq!(
        saved.jewels.unwrap()["socketed"]["28544"]["mods"][0]["roll"],
        -4
    );
    drop(wire);
    drop(store);
    std::fs::remove_dir_all(db.parent().unwrap()).unwrap();
}

#[test]
#[ignore = "requires pinned release data"]
fn native_scaled_radius_effects_shared_over_stdio() {
    let release = catalog::default_release();
    let db = Wire::temp_db("scaled-radius-jewel");
    let store = builds::Store::open(&db).unwrap();
    let build = store
        .create("Scaled radius fixture", "Witch", "Infernalist", false)
        .unwrap();
    let mut w = builds::drafts::Workspace::default();
    let c = builds::drafts::Catalog::new(&release);
    let brute = "Metadata/Items/Gems/SkillGemSkeletalBrute";
    w.place_skill(0, brute, &c).unwrap();
    w.set_planned_gem_level(0, Some(20), &c).unwrap();
    w.weapon_scope = Some(
        json!({"schema":1,"class":"Witch","sharedPool":15,"perSetCap":1,
        "shared":["44871","56216","9485","60685","1826","39037","57710","40783","15358","10320","14548","3443","55180","28544"],
        "set1":["63545"],"set2":["41905"]}),
    );
    store.save_workspace(build.id, 0, &w, &release).unwrap();
    let before = store.export_backup(build.id).unwrap();
    let mut wire = Wire::launch(&[
        "--builds-db",
        db.to_str().unwrap(),
        "--with-saved-calculations",
    ]);
    wire.session("scaled-radius");
    let read = wire.call(2, "get_build", json!({"build_id":build.id}));
    let expect = read["result"]["structuredContent"]["expect"].clone();
    let proposal = json!({"kind":"edit_build","build_id":build.id,"expected":expect,"ops":[
        {"op":"equip_jewel","node_id":"28544","jewel":{"id":"Metadata/Items/Jewels/JewelRadiusInt","rarity":"Rare","mods":[
            {"id":"JewelRadiusMinionDamage","roll":2},{"id":"JewelRadiusSmallNodeEffect","roll":20}
        ]}}
    ]});
    for set in ["I", "II"] {
        let response=wire.call(3,"preview_build_calculations",json!({"proposal":proposal,"source":"planned","weapon_set":set,"section":"skill_damage","limit":10}));
        let body = &response["result"]["structuredContent"];
        let dps = |side: &str| {
            body[side]["output"]["reports"]["rows"]
                .as_array()
                .unwrap()
                .iter()
                .find(|row| row["skill"] == "Skeletal Brute")
                .unwrap()["parts"][0]["dps"]
                .as_f64()
                .unwrap()
        };
        assert!(dps("after") > dps("before"), "{response}");
    }
    assert_eq!(store.export_backup(build.id).unwrap(), before);
    let response = wire.call(
        4,
        "propose_build_edits",
        json!({"build_id":build.id,"expected":expect,"ops":proposal["ops"]}),
    );
    let doc = &response["result"]["structuredContent"]["proposal"];
    assert_eq!(doc["status"], "pending", "{response}");
    let id = doc["id"].as_str().unwrap();
    builds::proposals::decide(&builds::proposals::inbox_dir(&db), id, true, None).unwrap();
    builds::proposals::apply(&store, &db, &release, id).unwrap();
    for (set, node) in [("I", "63545"), ("II", "3443")] {
        let meta = wire.call(
            5,
            "get_build_state",
            json!({"build_id":build.id,"source":"planned","weapon_set":set,"section":"metadata"}),
        );
        let pin = meta["result"]["structuredContent"]["expected"].clone();
        let data=wire.call(6,"get_build_state",json!({"build_id":build.id,"source":"planned","weapon_set":set,"section":"passive_nodes","query":node,"limit":20,"expected":pin}));
        // Raw node text includes adjacent IDs, so a textual search may
        // also return neighbors. Select the canonical ID, not the first hit.
        let row = data["result"]["structuredContent"]["output"]["rows"]
            .as_array()
            .unwrap()
            .iter()
            .find(|row| row["id"] == node)
            .unwrap_or_else(|| panic!("Missing exact node {node}: {data}"));
        assert_eq!(row["effective"]["effect_percent"], 120, "{data}");
        assert_eq!(
            row["effective"]["stats"],
            json!(["Minions deal 12% increased Damage"])
        );
        assert_eq!(
            row["effective"]["jewel_effects"][0]["stats"],
            json!(["Minions deal 2% increased Damage"])
        );
    }
    drop(wire);
    drop(store);
    std::fs::remove_dir_all(db.parent().unwrap()).unwrap();
}

#[test]
#[ignore = "requires pinned release data"]
fn native_radius_recoup_shared_resources_over_stdio() {
    let release = catalog::default_release();
    let db = Wire::temp_db("radius-recoup");
    let store = builds::Store::open(&db).unwrap();
    let build = store
        .create("Radius Recoup", "Witch", "Infernalist", false)
        .unwrap();
    let mut w = builds::drafts::Workspace::default();
    w.weapon_scope = Some(
        json!({"schema":1,"class":"Witch","sharedPool":15,"perSetCap":1,
        "shared":["44871","56216","9485","60685","1826","39037","57710","40783","15358","10320","14548","3443","55180","28544"],
        "set1":["63545"],"set2":["41905"]}),
    );
    w.jewels = Some(
        json!({"schema":1,"catalog":catalog::DATASET,"socketed":{"28544":{
            "id":"Metadata/Items/Jewels/JewelRadiusInt","rarity":"Magic",
            "mods":[{"id":"JewelRadiusLifeRecoup","roll":1}]
        }}}),
    );
    store.save_workspace(build.id, 0, &w, &release).unwrap();
    let before = store.export_backup(build.id).unwrap();
    let mut wire = Wire::launch(&[
        "--builds-db",
        db.to_str().unwrap(),
        "--with-saved-calculations",
    ]);
    wire.session("radius-recoup-native");
    for (set, n) in [("I", 1), ("II", 2)] {
        let meta = wire.call(
            2,
            "get_build_state",
            json!({"build_id":build.id,"source":"planned","weapon_set":set,"section":"metadata"}),
        );
        let expected = meta["result"]["structuredContent"]["expected"].clone();
        let resp=wire.call(3,"calculate_saved_build",json!({"build_id":build.id,"source":"planned","weapon_set":set,"section":"resources","expected":expected}));
        let value = &resp["result"]["structuredContent"]["output"]["life_recoup"];
        assert_eq!(value["value"], n, "{resp}");
        let resp=wire.call(4,"explain_saved_stat",json!({"build_id":build.id,"source":"planned","weapon_set":set,"stat":"life_recoup","expected":expected}));
        let value = &resp["result"]["structuredContent"]["output"];
        assert_eq!(value["value"], n, "{resp}");
        assert_eq!(value["evidence_scope"], "life_recoup_section");
        assert_eq!(
            value["sources"]
                .as_array()
                .unwrap()
                .iter()
                .filter(|x| x
                    .as_str()
                    .unwrap()
                    .contains("Radius jewel in socket #28544"))
                .count(),
            n as usize
        );
    }
    assert_eq!(store.export_backup(build.id).unwrap(), before);
    drop(wire);
    drop(store);
    std::fs::remove_dir_all(db.parent().unwrap()).unwrap();
}

#[test]
#[ignore = "requires pinned release data"]
fn native_runic_ward_capacity_and_regeneration_over_stdio() {
    let release = catalog::default_release();
    let db = Wire::temp_db("runic-ward");
    let store = builds::Store::open(&db).unwrap();
    let build = store
        .create("Ward fixture", "Shadow", "Assassin", false)
        .unwrap();
    let mut w = builds::drafts::Workspace::default();
    let c = builds::drafts::Catalog::new(&release);
    w.level = Some(90);
    w.equip_base(
        loadout::Slot::Body,
        Some("Metadata/Items/Armours/BodyArmours/FourBodyDex10EndgameVerisium"),
        &c,
    )
    .unwrap();
    store.save_workspace(build.id, 0, &w, &release).unwrap();
    let before = store.export_backup(build.id).unwrap();
    let mut wire = Wire::launch(&[
        "--builds-db",
        db.to_str().unwrap(),
        "--with-saved-calculations",
    ]);
    wire.session("ward-native");
    for set in ["I", "II"] {
        let meta = wire.call(
            2,
            "get_build_state",
            json!({"build_id":build.id,"source":"planned","weapon_set":set,"section":"metadata"}),
        );
        let expected = meta["result"]["structuredContent"]["expected"].clone();
        let report = wire.call(3,"calculate_saved_build",json!({"build_id":build.id,"source":"planned","weapon_set":set,"section":"defences","expected":expected}));
        let output = &report["result"]["structuredContent"]["output"];
        assert_eq!(output["runic_ward"]["value"], json!([107, 107]), "{report}");
        let amount = output["runic_ward_regeneration"]["value"][0]
            .as_f64()
            .unwrap();
        assert!((amount - 5.35).abs() < 1e-8);
        let detail = wire.call(4,"explain_saved_stat",json!({"build_id":build.id,"source":"planned","weapon_set":set,"stat":"runic_ward","expected":expected}));
        let output = &detail["result"]["structuredContent"]["output"];
        assert_eq!(output["value"], json!([107, 107]), "{detail}");
        assert_eq!(output["evidence_scope"], "runic_ward_section");
    }
    assert_eq!(store.export_backup(build.id).unwrap(), before);
    drop(wire);
    drop(store);
    std::fs::remove_dir_all(db.parent().unwrap()).unwrap();
}

#[test]
#[ignore = "requires pinned release data"]
fn native_necrotic_poison_pool_shared_over_stdio() {
    let release = catalog::default_release();
    let db = Wire::temp_db("necrotic-pool");
    let store = builds::Store::open(&db).unwrap();
    let build = store
        .create("Necrotic fixture", "Witch", "Infernalist", false)
        .unwrap();
    let c = builds::drafts::Catalog::new(&release);
    let mut w = builds::drafts::Workspace::default();
    w.place_skill(0, "Metadata/Items/Gem/SkillGemEntangle", &c)
        .unwrap();
    w.set_planned_gem_level(0, Some(20), &c).unwrap();
    store.save_workspace(build.id, 0, &w, &release).unwrap();
    let before = store.export_backup(build.id).unwrap();
    let mut wire = Wire::launch(&[
        "--builds-db",
        db.to_str().unwrap(),
        "--with-saved-calculations",
    ]);
    wire.session("native-necrotic-pool");
    for set in ["I", "II"] {
        let meta = wire.call(
            2,
            "get_build_state",
            json!({"build_id":build.id,"source":"planned","weapon_set":set,"section":"metadata"}),
        );
        let expected = meta["result"]["structuredContent"]["expected"].clone();
        let mut args = json!({"build_id":build.id,"source":"planned","weapon_set":set,"section":"conditions","expected":expected,"condition_target":{"regular_poison_capacity":1,"festering_wounds":20,"active_poisons":[{"kind":"regular","source_dps":100,"remaining_seconds":4},{"kind":"necrotic","source_dps":20,"remaining_seconds":3},{"kind":"gas","source_dps":15,"remaining_seconds":1}]}});
        let r = wire.call(3, "calculate_saved_build", args.clone());
        let pool = &r["result"]["structuredContent"]["output"]["groups"]["rows"][0]["hits"][0]["condition_scenario"]
            ["active_poison_pool"];
        assert_eq!(pool["combined_source_dps"], 135., "{r}");
        assert!((pool["combined_current_effect_dps"].as_f64().unwrap() - 189.).abs() < 1e-10);
        assert_eq!(pool["regular_count"], 1);
        assert_eq!(pool["necrotic_count"], 1);
        assert_eq!(pool["gas_count"], 1);
        assert_eq!(pool["necrotic_can_spread"], false);
        args["condition_target"]["active_poisons"][1]["kind"] = json!("gas");
        let bad = wire.call(4, "calculate_saved_build", args);
        assert!(
            bad["result"]["isError"] == true || bad["error"].is_object(),
            "{bad}"
        );
    }
    assert_eq!(store.export_backup(build.id).unwrap(), before);
    drop(wire);
    drop(store);
    std::fs::remove_dir_all(db.parent().unwrap()).unwrap();
}

#[test]
#[ignore = "requires pinned release data"]
fn native_victim_conditions_are_per_application_over_stdio() {
    let release = catalog::default_release();
    let db = Wire::temp_db("victim-conditions");
    let store = builds::Store::open(&db).unwrap();
    let build = store
        .create("Victim fixture", "Witch", "Infernalist", false)
        .unwrap();
    let c = builds::drafts::Catalog::new(&release);
    let mut w = builds::drafts::Workspace::default();
    w.place_skill(0, "Metadata/Items/Gem/SkillGemEntangle", &c)
        .unwrap();
    w.set_planned_gem_level(0, Some(20), &c).unwrap();
    for id in [
        "Metadata/Items/Gems/SupportGemLacerate",
        "Metadata/Items/Gems/SupportGemEnvenom",
    ] {
        w.loadout = w.loadout.add_support(0, id, &c).unwrap();
    }
    store.save_workspace(build.id, 0, &w, &release).unwrap();
    let before = store.export_backup(build.id).unwrap();
    let mut wire = Wire::launch(&[
        "--builds-db",
        db.to_str().unwrap(),
        "--with-saved-calculations",
    ]);
    wire.session("native-victim-conditions");
    for set in ["I", "II"] {
        let meta = wire.call(
            2,
            "get_build_state",
            json!({"build_id":build.id,"source":"planned","weapon_set":set,"section":"metadata"}),
        );
        let expected = meta["result"]["structuredContent"]["expected"].clone();
        let mut args = json!({"build_id":build.id,"source":"planned","weapon_set":set,"section":"conditions","expected":expected,"condition_facts":["enemy_dazed","enemy_moving"],"condition_target":{"stun_threshold":1000,"incision_stacks":3,"festering_wounds":20,"preview_aggravated_bleed":true}});
        let r = wire.call(3, "calculate_saved_build", args.clone());
        let groups = r["result"]["structuredContent"]["output"]["groups"]["rows"]
            .as_array()
            .unwrap_or_else(|| panic!("{r}"));
        let hit = groups
            .iter()
            .filter(|g| g["name"] == "Entangle")
            .flat_map(|g| g["hits"].as_array().unwrap())
            .find(|h| {
                h["condition_scenario"]["damaging_applications"]
                    .as_array()
                    .is_some_and(|a| a.iter().any(|a| a["condition"] == "bleeding"))
            })
            .unwrap_or_else(|| panic!("{r}"));
        let v = &hit["condition_scenario"];
        let dot = v["damaging_applications"].as_array().unwrap();
        let bleed = dot.iter().find(|a| a["condition"] == "bleeding").unwrap();
        assert_eq!(bleed["target_application_multiplier"], 2.);
        assert_eq!(
            bleed["incision_reference"]["chance_with_stacks"]["normal_percent"],
            80.
        );
        assert_eq!(bleed["incision_reference"]["remaining_on_success"], 0);
        assert!(bleed["assuming_every_repeatable_action_hits"].is_null());
        let poison = dot.iter().find(|a| a["condition"] == "poison").unwrap();
        assert_eq!(poison["target_application_multiplier"], 1.4);
        assert!(
            v["poise_by_outcome"]
                .as_array()
                .unwrap()
                .iter()
                .any(|a| a["condition"] == "stun" && a["target_daze_multiplier"] == 1.5)
        );
        args["condition_target"]["festering_wounds"] = json!(21);
        let invalid = wire.call(4, "calculate_saved_build", args);
        assert!(
            invalid["result"]["isError"] == true || invalid["error"].is_object(),
            "{invalid}"
        );
    }
    assert_eq!(store.export_backup(build.id).unwrap(), before);
    drop(wire);
    drop(store);
    std::fs::remove_dir_all(db.parent().unwrap()).unwrap();
}

#[test]
#[ignore = "requires pinned dataset"]
fn native_breaking_pin_resolves_live_group_and_rejects_unknown_source() {
    let release = catalog::default_release();
    let db = Wire::temp_db("breaking-pin");
    let store = builds::Store::open(&db).unwrap();
    let build = store
        .create("Active Pin fixture", "Witch", "Infernalist", false)
        .unwrap();
    let c = builds::drafts::Catalog::new(&release);
    let mut w = builds::drafts::Workspace::default();
    for (i, id) in [
        "Metadata/Items/Gem/SkillGemBoneCage",
        "Metadata/Items/Gems/SkillGemSkeletalSniper",
    ]
    .into_iter()
    .enumerate()
    {
        w.place_skill(i, id, &c).unwrap();
        w.set_planned_gem_level(i, Some(20), &c).unwrap();
    }
    w.loadout = w
        .loadout
        .add_support(0, "Metadata/Items/Gems/SupportGemBreakingPin", &c)
        .unwrap();
    store.save_workspace(build.id, 0, &w, &release).unwrap();
    let before = store.export_backup(build.id).unwrap();
    let mut wire = Wire::launch(&[
        "--builds-db",
        db.to_str().unwrap(),
        "--with-saved-calculations",
    ]);
    wire.session("native-breaking-pin");
    for set in ["I", "II"] {
        let meta = wire.call(
            2,
            "get_build_state",
            json!({"build_id":build.id,"source":"planned","weapon_set":set,"section":"metadata"}),
        );
        let expected = meta["result"]["structuredContent"]["expected"].clone();
        let mut args = json!({"build_id":build.id,"source":"planned","weapon_set":set,"section":"conditions","expected":expected});
        let baseline = wire.call(3, "calculate_saved_build", args.clone());
        let output = &baseline["result"]["structuredContent"]["output"];
        let source = &output["breaking_pin_sources"][0];
        assert_eq!(source["source"]["flat_armour"], 1639., "{baseline}");
        args["condition_target"] = json!({"breaking_pin_source":source["source"]["source"]});
        let active = wire.call(4, "calculate_saved_build", args.clone());
        let rows = active["result"]["structuredContent"]["output"]["groups"]["rows"]
            .as_array()
            .unwrap();
        assert!(
            rows.iter()
                .filter(|g| g["actor"] == "minion")
                .flat_map(|g| g["hits"].as_array().unwrap())
                .any(
                    |h| h["condition_scenario"]["armour_break_per_hit"]["active_breaking_pin_flat"]
                        == 1639.
                ),
            "{active}"
        );
        args["condition_target"] = json!({"breaking_pin_source":999});
        let bad = wire.call(5, "calculate_saved_build", args.clone());
        assert!(
            bad["result"]["isError"] == true || bad["error"].is_object(),
            "{bad}"
        );
        args["condition_target"] = json!({"breaking_pin_source":0,"flat_armour":9876});
        let forged = wire.call(6, "calculate_saved_build", args);
        assert!(
            forged["result"]["isError"] == true || forged["error"].is_object(),
            "{forged}"
        );
    }
    assert_eq!(store.export_backup(build.id).unwrap(), before);
    drop(wire);
    drop(store);
    std::fs::remove_dir_all(db.parent().unwrap()).unwrap();
}

#[test]
#[ignore = "requires pinned dataset"]
fn native_personal_pin_count_is_explicit_over_stdio_in_both_sets() {
    let release = catalog::default_release();
    let db = Wire::temp_db("shredding-force");
    let store = builds::Store::open(&db).unwrap();
    let build = store
        .create("Pin fixture", "Witch", "Infernalist", false)
        .unwrap();
    let tree = catalog::tree_for(&release, "Witch", Some("Infernalist")).unwrap();
    let graph = passives::RouteGraph::with_ascendancy(&tree, "Witch", "Infernalist").unwrap();
    let initial = graph
        .set_budget(&passives::RouteState::default(), 120)
        .unwrap();
    let route = graph
        .apply_route(
            &initial,
            &graph.shortest_route(&initial, "5284").unwrap().unwrap(),
        )
        .unwrap();
    store.save_route(build.id, 0, &route.to_json()).unwrap();
    let c = builds::drafts::Catalog::new(&release);
    let mut w = builds::drafts::Workspace::default();
    w.level = Some(90);
    w.place_skill(0, "Metadata/Items/Gem/SkillGemEntangle", &c)
        .unwrap();
    w.set_planned_gem_level(0, Some(20), &c).unwrap();
    store.save_workspace(build.id, 0, &w, &release).unwrap();
    let before = store.export_backup(build.id).unwrap();
    let mut wire = Wire::launch(&[
        "--builds-db",
        db.to_str().unwrap(),
        "--with-saved-calculations",
    ]);
    wire.session("native-shredding-force");
    for set in ["I", "II"] {
        let meta = wire.call(
            2,
            "get_build_state",
            json!({"build_id":build.id,"source":"planned","weapon_set":set,"section":"metadata"}),
        );
        let pin = meta["result"]["structuredContent"]["expected"].clone();
        let mut args = json!({"build_id":build.id,"source":"planned","weapon_set":set,"section":"conditions","expected":pin});
        let baseline = wire.call(3, "calculate_saved_build", args.clone());
        let base =
            &baseline["result"]["structuredContent"]["output"]["groups"]["rows"][0]["hits"][0];
        assert!(base["condition_scenario"].is_object(), "{baseline}");
        assert_eq!(
            base["condition_scenario"]["personally_pinned_count_unresolved"],
            true
        );
        args["condition_facts"] = json!(["enemy_pinned"]);
        let generic = wire.call(4, "calculate_saved_build", args.clone());
        let g = &generic["result"]["structuredContent"]["output"]["groups"]["rows"][0]["hits"][0]["condition_scenario"];
        assert!(g["personally_pinned_crit_bonus"].is_null(), "{generic}");
        args["condition_target"] = json!({"player_recently_pinned_count":0});
        let zero = wire.call(5, "calculate_saved_build", args.clone());
        let z = &zero["result"]["structuredContent"]["output"]["groups"]["rows"][0]["hits"][0]["condition_scenario"];
        let baseline = z["personally_pinned_crit_bonus"].as_f64().unwrap();
        args["condition_target"] = json!({"player_recently_pinned_count":3});
        let counted = wire.call(6, "calculate_saved_build", args.clone());
        let hit = &counted["result"]["structuredContent"]["output"]["groups"]["rows"][0]["hits"][0]
            ["condition_scenario"];
        assert_eq!(
            hit["personally_pinned_crit_bonus"],
            baseline + 30.,
            "{counted}"
        );
        assert_eq!(hit["conditional_hit_damage_requires_recalculation"], false);
        args["condition_target"] = json!({"player_recently_pinned_count":20});
        let capped = wire.call(7, "calculate_saved_build", args.clone());
        let hit = &capped["result"]["structuredContent"]["output"]["groups"]["rows"][0]["hits"][0]
            ["condition_scenario"];
        assert_eq!(
            hit["personally_pinned_crit_bonus"],
            baseline + 50.,
            "{capped}"
        );
        args["condition_target"] = json!({"player_recently_pinned_count":1001});
        let bad = wire.call(8, "calculate_saved_build", args);
        assert!(
            bad["result"]["isError"] == true || bad["error"].is_object(),
            "{bad}"
        );
    }
    assert_eq!(store.export_backup(build.id).unwrap(), before);
    drop(wire);
    drop(store);
    std::fs::remove_dir_all(db.parent().unwrap()).unwrap();
}

#[test]
#[ignore = "requires pinned dataset"]
fn native_ossification_gain_is_replayed_over_stdio_in_both_sets() {
    let release = catalog::default_release();
    let db = Wire::temp_db("ossification");
    let store = builds::Store::open(&db).unwrap();
    let build = store
        .create("Pin fixture", "Witch", "Infernalist", false)
        .unwrap();
    let tree = catalog::tree_for(&release, "Witch", Some("Infernalist")).unwrap();
    let graph = passives::RouteGraph::with_ascendancy(&tree, "Witch", "Infernalist").unwrap();
    let initial = graph
        .set_budget(&passives::RouteState::default(), 120)
        .unwrap();
    let route = graph
        .apply_route(
            &initial,
            &graph.shortest_route(&initial, "58183").unwrap().unwrap(),
        )
        .unwrap();
    store.save_route(build.id, 0, &route.to_json()).unwrap();
    let c = builds::drafts::Catalog::new(&release);
    let mut w = builds::drafts::Workspace::default();
    w.level = Some(90);
    w.place_skill(0, "Metadata/Items/Gem/SkillGemEntangle", &c)
        .unwrap();
    w.set_planned_gem_level(0, Some(20), &c).unwrap();
    store.save_workspace(build.id, 0, &w, &release).unwrap();
    let before = store.export_backup(build.id).unwrap();
    let mut wire = Wire::launch(&[
        "--builds-db",
        db.to_str().unwrap(),
        "--with-saved-calculations",
    ]);
    wire.session("native-ossification");
    for set in ["I", "II"] {
        let meta = wire.call(
            2,
            "get_build_state",
            json!({"build_id":build.id,"source":"planned","weapon_set":set,"section":"metadata"}),
        );
        let pin = meta["result"]["structuredContent"]["expected"].clone();
        let mut args = json!({"build_id":build.id,"source":"planned","weapon_set":set,"section":"conditions","expected":pin});
        let baseline = wire.call(3, "calculate_saved_build", args.clone());
        let base =
            &baseline["result"]["structuredContent"]["output"]["groups"]["rows"][0]["hits"][0];
        assert!(base["condition_scenario"].is_object(), "{baseline}");
        assert!(base["condition_scenario"]["conditional_gain_hit"].is_null());
        args["condition_facts"] = json!(["enemy_pinned"]);
        let pinned = wire.call(4, "calculate_saved_build", args);
        let hit = &pinned["result"]["structuredContent"]["output"]["groups"]["rows"][0]["hits"][0]
            ["condition_scenario"];
        let baseline_total: f64 = base["damage_types"]
            .as_array()
            .unwrap()
            .iter()
            .map(|d| d["hit_range"][0].as_f64().unwrap())
            .sum();
        assert!(
            hit["conditional_gain_hit"][0].as_f64().unwrap() > baseline_total,
            "{pinned}"
        );
        assert_eq!(hit["conditional_hit_damage_requires_recalculation"], false);
    }
    assert_eq!(store.export_backup(build.id).unwrap(), before);
    drop(wire);
    drop(store);
    std::fs::remove_dir_all(db.parent().unwrap()).unwrap();
}

#[test]
#[ignore = "requires pinned dataset"]
fn native_condition_target_is_pinned_and_shared_over_stdio() {
    let release = catalog::default_release();
    let db = Wire::temp_db("condition-target");
    let store = builds::Store::open(&db).unwrap();
    let build = store
        .create("Target fixture", "Witch", "Infernalist", true)
        .unwrap();
    let before = store.export_backup(build.id).unwrap();
    let mut wire = Wire::launch(&[
        "--builds-db",
        db.to_str().unwrap(),
        "--with-saved-calculations",
    ]);
    wire.session("native-condition-target");
    let meta = wire.call(
        2,
        "get_build_state",
        json!({"build_id":build.id,"source":"planned","weapon_set":"I","section":"metadata"}),
    );
    let pin = &meta["result"]["structuredContent"]["expected"];
    assert!(pin.is_object(), "{meta}");
    let mut args = json!({"build_id":build.id,"source":"planned","weapon_set":"I","section":"conditions","expected":pin,"limit":1,"condition_threshold":1000});
    let baseline = wire.call(3, "calculate_saved_build", args.clone());
    let row = &baseline["result"]["structuredContent"]["output"]["groups"]["rows"][0];
    assert!(
        row["hits"][0]["condition_scenario"].is_object(),
        "{baseline}"
    );
    let target = json!({"defences":{"armour":100000,"fire":50,"cold":50,"lightning":50,"chaos":50},"freeze_threshold":2000,"prior_flammability":10});
    args["condition_target"] = target.clone();
    let preview = wire.call(4, "calculate_saved_build", args.clone());
    let output = &preview["result"]["structuredContent"]["output"];
    let result = &output["groups"]["rows"][0];
    let actual = store.actual_read(build.id, &release).unwrap();
    let direct = app_core::condition_report::snapshot(&actual.model, &release).unwrap();
    let target_parsed = serde_json::from_value(target).unwrap();
    let direct_wire: Value = serde_json::from_str(
        &direct.groups[0]
            .json_with_target(Some(1000.), &[], target_parsed)
            .to_string(),
    )
    .unwrap();
    assert_eq!(*result, direct_wire, "{preview}");
    let scen = &result["hits"][0]["condition_scenario"];
    assert!(scen["effective_normal_hit"][0].as_f64().unwrap() > 0.);
    assert_eq!(scen["target"]["freeze_threshold"], 2000.);
    assert_eq!(scen["target"]["prior_flammability"], 10.);
    assert_eq!(
        row["hits"][0]["condition_scenario"]["effective_normal_hit"],
        Value::Null
    );
    args["condition_target"] = json!({"defences":{}});
    let incomplete = wire.call(5, "calculate_saved_build", args.clone());
    let missing = &incomplete["result"]["structuredContent"]["output"]["groups"]["rows"][0]["hits"]
        [0]["condition_scenario"];
    assert!(
        missing["mitigation_unavailable"].is_string(),
        "{incomplete}"
    );
    assert!(missing["effective_normal_hit"].is_null());
    for bad in [
        json!({"freeze_threshold":0}),
        json!({"defences":{"armour":10000001}}),
        json!({"typo":1}),
    ] {
        args["condition_target"] = bad;
        let refusal = wire.call(6, "calculate_saved_build", args.clone());
        assert_eq!(refusal["result"]["isError"], true, "{refusal}");
    }
    args["condition_target"] = json!({"freeze_threshold":1000});
    args["section"] = json!("skill_damage");
    let wrong = wire.call(7, "calculate_saved_build", args);
    assert_eq!(wrong["result"]["isError"], true, "{wrong}");
    assert_eq!(store.export_backup(build.id).unwrap(), before);
    drop(wire);
    drop(store);
    std::fs::remove_dir_all(db.parent().unwrap()).unwrap();
}

#[test]
#[ignore = "requires pinned dataset"]
fn native_workspace_item_grant_rank_support_and_scope_over_stdio() {
    let release = catalog::default_release();
    let db = Wire::temp_db("item-grant-editor");
    let store = builds::Store::open(&db).unwrap();
    let build = store
        .create("Item grant fixture", "Witch", "Infernalist", false)
        .unwrap();
    let c = builds::drafts::Catalog::new(&release);
    let mut w = builds::drafts::Workspace::default();
    let item = "Metadata/Items/Weapons/OneHandWeapons/Wands/FourWand8";
    let skill = "Metadata/Items/Gems/SkillGemExsanguinate";
    let support = "Metadata/Items/Gems/SupportGemLacerate";
    w.level = Some(90);
    for set in [1, 2] {
        w.weapon_view = set;
        w.equip_base(loadout::Slot::MainHand, Some(item), &c)
            .unwrap();
    }
    w.weapon_view = 1;
    store.save_workspace(build.id, 0, &w, &release).unwrap();
    let before = store.export_backup(build.id).unwrap();
    let mut wire = Wire::launch(&[
        "--builds-db",
        db.to_str().unwrap(),
        "--with-saved-calculations",
    ]);
    wire.session("native-item-grant-editor");
    let p = wire.call(
        2,
        "get_build_state",
        json!({"build_id":build.id,"source":"planned","weapon_set":"I","section":"metadata"}),
    );
    let pin = p["result"]["structuredContent"]["expected"].clone();
    let grants=wire.call(3,"get_build_state",json!({"build_id":build.id,"source":"planned","weapon_set":"I","section":"granted_skills","expected":pin}));
    let row = &grants["result"]["structuredContent"]["output"]["rows"][0];
    assert_eq!(row["id"], skill, "{grants}");
    assert!(row["recorded_rank"].is_null());
    assert_eq!(row["ordinary_slot"], false);
    let choices=wire.call(4,"get_build_state",json!({"build_id":build.id,"source":"planned","weapon_set":"I","section":"granted_support_choices","slot":"mainHand","item_id":item,"gem_id":skill,"socket":0,"query":"Bleed I","expected":pin}));
    assert!(
        choices["result"]["structuredContent"]["output"]["rows"]
            .as_array()
            .unwrap()
            .iter()
            .any(|r| r["id"] == support),
        "{choices}"
    );
    let read = wire.call(5, "get_build", json!({"build_id":build.id}));
    let expect = read["result"]["structuredContent"]["expect"].clone();
    let ops = json!([{"op":"set_item_grant_rank","source":"planned","weapon_set":1,"slot":"mainHand","item_id":item,"gem_id":skill,"rank":20},{"op":"set_item_grant_support","source":"planned","weapon_set":1,"slot":"mainHand","item_id":item,"gem_id":skill,"socket":0,"support_id":support},{"op":"set_item_grant_rank","source":"planned","weapon_set":2,"slot":"mainHand","item_id":item,"gem_id":skill,"rank":17}]);
    let proposal = wire.call(
        6,
        "propose_build_edits",
        json!({"build_id":build.id,"expected":expect,"ops":ops}),
    );
    let doc = &proposal["result"]["structuredContent"]["proposal"];
    assert_eq!(doc["status"], "pending", "{proposal}");
    assert_eq!(store.export_backup(build.id).unwrap(), before);
    let id = doc["id"].as_str().unwrap();
    builds::proposals::decide(&builds::proposals::inbox_dir(&db), id, true, None).unwrap();
    builds::proposals::apply(&store, &db, &release, id).unwrap();
    for (set, rank) in [("I", 20), ("II", 17)] {
        let p = wire.call(
            7,
            "get_build_state",
            json!({"build_id":build.id,"source":"planned","weapon_set":set,"section":"metadata"}),
        );
        let pin = p["result"]["structuredContent"]["expected"].clone();
        let g=wire.call(8,"get_build_state",json!({"build_id":build.id,"source":"planned","weapon_set":set,"section":"granted_skills","expected":pin}));
        let row = &g["result"]["structuredContent"]["output"]["rows"][0];
        assert_eq!(row["recorded_rank"], rank, "{g}");
        assert_eq!(
            row["supports"].as_array().unwrap().len(),
            usize::from(set == "I")
        );
        let r=wire.call(9,"calculate_saved_build",json!({"build_id":build.id,"source":"planned","weapon_set":set,"section":"conditions","expected":pin}));
        assert!(
            r["result"]["structuredContent"]["output"]["groups"]["rows"]
                .as_array()
                .unwrap()
                .iter()
                .any(|r| r["skill_id"] == skill),
            "{r}"
        );
    }
    let (_, saved) = store.load_workspace(build.id, &release).unwrap().unwrap();
    assert_eq!(saved.skill_slots(&c).used, 0);
    assert_eq!(saved.item_grant_views(1, &c)[0].rank, Some(20));
    assert_eq!(saved.item_grant_views(2, &c)[0].rank, Some(17));
    drop(wire);
    drop(store);
    std::fs::remove_dir_all(db.parent().unwrap()).unwrap();
}

#[test]
#[ignore = "requires pinned dataset"]
fn native_snapshot_item_grant_is_not_reused_on_empty_alternate_set() {
    let db = Wire::temp_db("snapshot-grant-ownership");
    let store = builds::Store::open(&db).unwrap();
    let snapshot = store
        .create("Grant fixture", "Witch", "Infernalist", true)
        .unwrap();
    let before = store.export_backup(snapshot.id).unwrap();
    let mut wire = Wire::launch(&[
        "--builds-db",
        db.to_str().unwrap(),
        "--with-saved-calculations",
    ]);
    wire.session("native-snapshot-grant");
    for set in ["I", "II"] {
        let p=wire.call(2,"get_build_state",json!({"build_id":snapshot.id,"weapon_set":set,"source":"planned","section":"metadata"}));
        let expected = p["result"]["structuredContent"]["expected"].clone();
        assert!(expected.is_object(), "{p}");
        let mut offset = 0u64;
        let mut aura = false;
        // Rich condition rows may reach the byte bound before the requested
        // limit. Follow every server-supplied page instead of treating absent
        // first-page records as absent skills.
        loop {
            let r=wire.call(3+i64::try_from(offset).unwrap(),"calculate_saved_build",json!({"build_id":snapshot.id,"source":"planned","weapon_set":set,"section":"conditions","expected":expected,"limit":20,"offset":offset}));
            let page = &r["result"]["structuredContent"]["output"]["groups"];
            let rows = page["rows"].as_array().unwrap_or_else(|| panic!("{r}"));
            aura |= rows
                .iter()
                .any(|g| g["skill_id"] == calc::item_grant::HEART_OF_ICE);
            let Some(next) = page["next_offset"].as_u64() else {
                break;
            };
            assert!(next > offset && next <= 100, "{page}");
            offset = next;
        }
        assert_eq!(aura, set == "I", "Heart of Ice ownership in set {set}");
    }
    assert_eq!(store.export_backup(snapshot.id).unwrap(), before);
    drop(wire);
    drop(store);
    std::fs::remove_dir_all(db.parent().unwrap()).unwrap();
}

#[test]
#[ignore = "requires pinned dataset"]
fn native_saved_reads_use_visible_snapshot_draft_and_explicit_sets() {
    let release = catalog::default_release();
    let db = Wire::temp_db("actual-reads");
    let store = builds::Store::open(&db).unwrap();
    let snapshot = store
        .create("Actual snapshot", "Witch", "Infernalist", true)
        .unwrap();
    let draft = store
        .create("Actual draft", "Witch", "Infernalist", false)
        .unwrap();
    let cat = builds::drafts::Catalog::new(&release);
    let mut w = builds::drafts::Workspace::default();
    w.level = Some(80);
    w.equip_base(loadout::Slot::MainHand, Some(WAND), &cat)
        .unwrap();
    w.place_skill(0, "Metadata/Items/Gem/SkillGemEntangle", &cat)
        .unwrap();
    w.set_planned_gem_level(0, Some(20), &cat).unwrap();
    store.save_workspace(draft.id, 0, &w, &release).unwrap();
    let before = store.export_backup(snapshot.id).unwrap();
    let mut wire = Wire::launch(&[
        "--builds-db",
        db.to_str().unwrap(),
        "--with-saved-calculations",
    ]);
    wire.session("native-saved-read-parity");
    let read = |wire: &mut Wire, id, set, source, section, expected: Option<&Value>| {
        let mut input =
            json!({"build_id":id,"weapon_set":set,"source":source,"section":section,"limit":3});
        if let Some(expected) = expected {
            input["expected"] = expected.clone();
        }
        let r = wire.call(2, "get_build_state", input);
        assert_ne!(r["result"]["isError"], true, "{r}");
        r["result"]["structuredContent"].clone()
    };
    let saved = read(&mut wire, snapshot.id, "I", "planned", "metadata", None);
    assert_eq!(saved["output"]["equipment_count"], 15);
    let pin = saved["expected"].clone();
    let gear = read(
        &mut wire,
        snapshot.id,
        "I",
        "planned",
        "equipment",
        Some(&pin),
    );
    assert_eq!(gear["output"]["rows"].as_array().unwrap().len(), 3);
    let swap = read(&mut wire, snapshot.id, "II", "planned", "metadata", None);
    assert_eq!(swap["output"]["equipment_count"], 13);
    let captured = read(&mut wire, snapshot.id, "I", "in_game", "metadata", None);
    assert_eq!(captured["output"]["equipment_count"], 0);
    let query = read(&mut wire, snapshot.id, "I", "planned", "regex", Some(&pin));
    let expected =
        app_core::gear_search::loadout_query(&app_core::gear_search::with_catalog_identities(
            &builds::reference_equipment::planned(&snapshot.model(calc::planned())),
            &cat,
        ))
        .unwrap();
    assert_eq!(query["output"]["text"], expected.text);
    let damage=wire.call(3,"calculate_saved_build",json!({"build_id":snapshot.id,"source":"planned","weapon_set":"I","section":"skill_damage","expected":pin,"limit":1}));
    assert!(
        damage["result"]["structuredContent"]["output"]["reports"]["total"]
            .as_u64()
            .unwrap()
            > 0,
        "{damage}"
    );
    let explain=wire.call(3,"explain_saved_stat",json!({"build_id":snapshot.id,"source":"planned","weapon_set":"I","stat":"maximum_mana","expected":pin}));
    let row = &explain["result"]["structuredContent"]["output"];
    assert!(row["value"].as_f64().unwrap() > 0.0, "{explain}");
    assert_eq!(row["evidence_scope"], "native_snapshot_section");
    let choices=wire.call(3,"get_build_state",json!({"build_id":snapshot.id,"source":"planned","weapon_set":"I","section":"socket_choices","slot":"head","query":"Iron","expected":pin}));
    assert!(
        choices["result"]["structuredContent"]["output"]["choices"]["total"]
            .as_u64()
            .unwrap()
            > 0,
        "{choices}"
    );
    let diff=wire.call(3,"compare_saved_builds",json!({"from":{"build_id":snapshot.id,"source":"planned","weapon_set":"I","expected":pin},"to":{"build_id":snapshot.id,"source":"planned","weapon_set":"II","expected":pin},"section":"equipment","limit":2}));
    assert!(
        diff["result"]["structuredContent"]["changes"]["total"]
            .as_u64()
            .unwrap()
            > 0,
        "{diff}"
    );
    let live = read(&mut wire, draft.id, "I", "planned", "metadata", None);
    assert_eq!(live["output"]["equipment_count"], 1);
    let d=wire.call(4,"calculate_saved_build",json!({"build_id":draft.id,"source":"planned","weapon_set":"I","section":"skill_damage","expected":live["expected"],"limit":1}));
    assert_eq!(
        d["result"]["structuredContent"]["output"]["reports"]["total"], 1,
        "{d}"
    );
    let full=wire.call(4,"compare_saved_builds",json!({"from":{"build_id":snapshot.id,"source":"planned","weapon_set":"I","expected":pin},"to":{"build_id":draft.id,"source":"planned","weapon_set":"I","expected":live["expected"]},"section":"full_planned","limit":2}));
    assert!(
        full["result"]["structuredContent"]["changes"]["total"]
            .as_u64()
            .unwrap()
            > 0,
        "{full}"
    );
    let mut current =
        builds::reference_equipment::planned_seed(&release, &snapshot.model(calc::planned()));
    current.level = Some(70);
    let mut root = builds::drafts::Workspace::default();
    root.equipment_edits[0] = Some(Box::new(current));
    store.select(snapshot.id).unwrap();
    store
        .save_workspace(snapshot.id, 0, &root, &release)
        .unwrap();
    store.select(draft.id).unwrap();
    let stale = read(
        &mut wire,
        snapshot.id,
        "I",
        "planned",
        "equipment",
        Some(&pin),
    );
    assert_eq!(stale["status"], "stale");
    let changed = read(&mut wire, snapshot.id, "I", "planned", "metadata", None);
    assert_eq!(changed["output"]["level"], 70);
    assert_ne!(before, store.export_backup(snapshot.id).unwrap());
    assert_eq!(store.active().unwrap(), draft.id);
}

#[test]
#[ignore = "requires pinned dataset"]
fn full_snapshot_preview_and_owner_approved_gem_and_socket_write() {
    let db = Wire::temp_db("snapshot-preview");
    let store = builds::Store::open(&db).unwrap();
    let build = store
        .create("Synthetic Magus", "Witch", "Infernalist", true)
        .unwrap();
    let before = store.export_backup(build.id).unwrap();
    let mut wire = Wire::launch(&[
        "--builds-db",
        db.to_str().unwrap(),
        "--with-saved-calculations",
    ]);
    wire.session("snapshot-preview");
    let read = wire.call(2, "get_build", json!({"build_id":build.id}));
    let expect = read["result"]["structuredContent"]["expect"].clone();
    assert!(expect["snapshot_sha"].is_string(), "{read}");
    let gem = builds::gem_picker::candidates(
        &build.model(calc::planned()),
        builds::gem_picker::Target {
            group: 2,
            socket: Some(3),
        },
        "Shock Conduction II",
    )
    .into_iter()
    .find(|r| r.name == "Shock Conduction II")
    .unwrap();
    let meta = wire.call(
        30,
        "get_build_state",
        json!({"build_id":build.id,"source":"planned","weapon_set":"I","section":"metadata"}),
    );
    let pin = meta["result"]["structuredContent"]["expected"].clone();
    let mut ops = vec![
        json!({"op":"set_support","source":"planned","group":2,"socket":3,"support_id":gem.id}),
    ];
    for (slot, query, count, id) in [
        ("mainHand", "Greater Iron Rune", 1, "RuneEnhanceGreater"),
        ("helmet", "Greater Iron Rune", 1, "RuneEnhanceGreater"),
        ("gloves", "Greater Iron Rune", 1, "RuneEnhanceGreater"),
        ("body", "Greater Iron Rune", 2, "RuneEnhanceGreater"),
        ("offHand", "Rabbit Idol", 1, "TalismanRabbit"),
    ] {
        let choice=wire.call(31,"get_build_state",json!({"build_id":build.id,"source":"planned","weapon_set":"I","section":"socket_choices","slot":slot,"query":query,"expected":pin}));
        let full = format!("Metadata/Items/SoulCores/{id}");
        let found = &choice["result"]["structuredContent"]["output"]["choices"]["rows"][0]["id"];
        assert_eq!(found, &json!(full), "{choice}");
        ops.push(json!({"op":"set_item_sockets","source":"planned","weapon_set":1,"slot":slot,"sockets":vec![json!({"state":"filled","id":found});count]}));
    }
    let spec = json!({"kind":"edit_build","build_id":build.id,"expected":expect,"ops":ops});
    let preview=wire.call(3,"preview_build_calculations",json!({"proposal":spec,"source":"planned","weapon_set":"I","section":"skill_damage","limit":10}));
    let p = &preview["result"]["structuredContent"];
    fn player_dps(p: &Value, scope: &str) -> f64 {
        let report = &p[scope]["output"]["reports"];
        assert_eq!(
            report["total"], 9,
            "all actor reports must survive the socket edit: {report}"
        );
        report["rows"]
            .as_array()
            .unwrap()
            .iter()
            .find(|r| r["skill"] == "Entangle" && r["actor"] == "player")
            .unwrap()["parts"][0]["dps"]
            .as_f64()
            .unwrap()
    }
    let before_dps = player_dps(p, "before");
    let after_dps = player_dps(p, "after");
    assert!(
        after_dps > before_dps,
        "player spell damage must increase, not disappear: {before_dps} -> {after_dps}"
    );
    assert!((after_dps / before_dps - 1.0).abs() > 0.05);
    // A rich before/after conditions preview shares one 128 KiB MCP envelope.
    // Follow the smaller outstanding offset; unequal pages may overlap but
    // must not skip any complete group on either side.
    let mut offset = 0u64;
    let mut covered = [0u64; 2];
    let mut totals = [0u64; 2];
    loop {
        let response = wire.call(32, "preview_build_calculations", json!({"proposal":spec,"source":"planned","weapon_set":"I","section":"conditions","condition_threshold":1000,"limit":10,"offset":offset}));
        assert!(response.to_string().len() <= 128 * 1024, "preview overflow");
        let payload = &response["result"]["structuredContent"];
        let mut next = None;
        for (i, side) in ["before", "after"].into_iter().enumerate() {
            let output = &payload[side]["output"];
            let page = &output["groups"];
            let rows = page["rows"]
                .as_array()
                .unwrap_or_else(|| panic!("{response}"));
            assert_eq!(page["offset"], offset);
            let total = page["total"].as_u64().unwrap();
            assert!(total >= 9);
            totals[i] = total;
            assert_eq!(output["condition_threshold"], 1000.0);
            assert!(payload[side]["expected"].is_object());
            assert!(output["breaking_pin_sources"].is_array());
            assert!(offset <= covered[i] || covered[i] == total);
            covered[i] = covered[i].max((offset + rows.len() as u64).min(total));
            if let Some(n) = page["next_offset"].as_u64() {
                assert_eq!(n, offset + rows.len() as u64);
                assert!(n > offset && n < total);
                next = Some(next.map_or(n, |current: u64| current.min(n)));
            }
        }
        let Some(n) = next else {
            break;
        };
        offset = n;
    }
    assert_eq!(covered, totals);
    let resources = wire.call(
        33,
        "preview_build_calculations",
        json!({"proposal":spec,"source":"planned","weapon_set":"I","section":"resources"}),
    );
    let r = &resources["result"]["structuredContent"];
    assert!(
        r["after"]["output"]["maximum_energy_shield"][0]
            .as_f64()
            .unwrap()
            > r["before"]["output"]["maximum_energy_shield"][0]
                .as_f64()
                .unwrap()
    );
    let spirit = wire.call(
        34,
        "preview_build_calculations",
        json!({"proposal":spec,"source":"planned","weapon_set":"I","section":"spirit"}),
    );
    let r = &spirit["result"]["structuredContent"];
    assert_eq!(
        r["after"]["output"]["spirit_pool"].as_f64().unwrap()
            - r["before"]["output"]["spirit_pool"].as_f64().unwrap(),
        15.0
    );
    assert_eq!(store.export_backup(build.id).unwrap(), before);
    let mut edit = spec;
    edit.as_object_mut().unwrap().remove("kind");
    let proposal = wire.call(4, "propose_build_edits", edit);
    let doc = &proposal["result"]["structuredContent"]["proposal"];
    assert_eq!(doc["status"], "pending", "{proposal}");
    assert_eq!(store.export_backup(build.id).unwrap(), before);
    let id = doc["id"].as_str().unwrap();
    builds::proposals::decide(&builds::proposals::inbox_dir(&db), id, true, None).unwrap();
    builds::proposals::apply(&store, &db, &catalog::default_release(), id).unwrap();
    let after = store
        .list()
        .unwrap()
        .into_iter()
        .find(|b| b.id == build.id)
        .unwrap();
    assert_eq!(
        after.model(calc::planned())["gems"][2]["links"][3]["id"],
        gem.id
    );
    let ws = store
        .load_workspace(build.id, &catalog::default_release())
        .unwrap()
        .unwrap()
        .1;
    assert!(ws.loadout.equipped(loadout::Slot::MainHand).is_none());
    assert!(ws.equipment_edits[0].is_some());
    assert_eq!(store.active().unwrap(), 0);
    drop(wire);
    std::fs::remove_dir_all(db.parent().unwrap()).unwrap();
}

#[test]
fn native_backup_exchange_is_bounded_and_import_is_owner_reviewed() {
    let db = Wire::temp_db("backup-exchange");
    let store = builds::Store::open(&db).unwrap();
    let b = store
        .create("Backup QA", "Witch", "Infernalist", true)
        .unwrap();
    let expected = store.export_backup(b.id).unwrap();
    assert!(expected.len() > 16384);
    let mut wire = Wire::launch(&["--builds-db", db.to_str().unwrap(), "--auto-approve"]);
    wire.session("backup-exchange");
    let read = wire.call(2, "get_build", json!({"build_id":b.id}));
    let pin = read["result"]["structuredContent"]["lifecycle_sha"].clone();
    assert!(pin.is_string(), "{read}");
    for (number, invalid) in [
        (3, json!(-1)),
        (4, json!("0")),
        (5, Value::Null),
        (6, json!(1.5)),
    ] {
        let refused = wire.call(
            number,
            "get_native_backup",
            json!({"build_id":b.id,"lifecycle_sha":pin,"offset":invalid}),
        );
        assert_eq!(refused["result"]["isError"], true, "{refused}");
    }
    let mut offset = 0;
    let mut uploaded = String::new();
    let mut upload_id = Value::Null;
    for i in 0..1000 {
        let chunk = wire.call(
            100 + i * 2,
            "get_native_backup",
            json!({"build_id":b.id,"lifecycle_sha":pin,"offset":offset}),
        );
        let c = &chunk["result"]["structuredContent"];
        let text = c["chunk"].as_str().unwrap_or_else(|| panic!("{chunk}"));
        uploaded.push_str(text);
        let done = c["complete"].as_bool().unwrap();
        let mut arg = json!({"offset":offset,"chunk":text,"complete":done});
        if !upload_id.is_null() {
            arg["upload_id"] = upload_id.clone();
        }
        if done && !upload_id.is_null() {
            let mut malformed = arg.clone();
            malformed["chunk"] = json!("invalid JSON suffix");
            let refused = wire.call(2998, "stage_native_backup", malformed);
            assert_eq!(refused["result"]["isError"], true, "{refused}");
        }
        let stage = wire.call(101 + i * 2, "stage_native_backup", arg);
        let result = &stage["result"]["structuredContent"];
        upload_id = result["upload_id"].clone();
        assert!(upload_id.is_string(), "{stage}");
        offset = c["next_offset"].as_u64().unwrap();
        if done {
            break;
        }
    }
    assert_eq!(uploaded.as_bytes(), expected);
    let malformed = wire.call(
        2999,
        "stage_native_backup",
        json!({"offset":0,"chunk":"[","complete":true}),
    );
    assert_eq!(malformed["result"]["isError"], true, "{malformed}");
    let spec = json!({"ops":[{"op":"import_native_backup","backup_id":upload_id}]});
    let p = wire.call(3000, "propose_build", spec);
    let doc = &p["result"]["structuredContent"]["proposal"];
    assert_eq!(doc["status"], "pending", "{p}");
    assert!(doc["ops"][0]["backup"].is_null());
    assert_eq!(
        store
            .list()
            .unwrap()
            .iter()
            .filter(|x| x.name == "Backup QA")
            .count(),
        1
    );
    let id = doc["id"].as_str().unwrap();
    builds::proposals::decide(&builds::proposals::inbox_dir(&db), id, true, None).unwrap();
    let applied = builds::proposals::apply(&store, &db, &catalog::default_release(), id).unwrap();
    assert_eq!(applied["imported_native_backup"], true);
    assert_eq!(
        store
            .list()
            .unwrap()
            .iter()
            .filter(|x| x.name == "Backup QA")
            .count(),
        2
    );
    assert_eq!(store.active().unwrap(), 0);
    drop(wire);
    std::fs::remove_dir_all(db.parent().unwrap()).unwrap();
}

#[test]
#[ignore = "requires pinned release data"]
fn native_corrupted_blood_storage_is_not_dps_over_stdio() {
    let release = catalog::default_release();
    let db = Wire::temp_db("corrupted-blood-events");
    let store = builds::Store::open(&db).unwrap();
    let build = store
        .create("Corrupted Blood fixture", "Witch", "Infernalist", false)
        .unwrap();
    let c = builds::drafts::Catalog::new(&release);
    let mut w = builds::drafts::Workspace::default();
    w.place_skill(0, "Metadata/Items/Gem/SkillGemEntangle", &c)
        .unwrap();
    w.set_planned_gem_level(0, Some(20), &c).unwrap();
    store.save_workspace(build.id, 0, &w, &release).unwrap();
    let before = store.export_backup(build.id).unwrap();
    let mut wire = Wire::launch(&[
        "--builds-db",
        db.to_str().unwrap(),
        "--with-saved-calculations",
    ]);
    wire.session("native-corrupted-blood");
    for set in ["I", "II"] {
        let meta = wire.call(
            2,
            "get_build_state",
            json!({"build_id":build.id,"source":"planned","weapon_set":set,"section":"metadata"}),
        );
        let expected = meta["result"]["structuredContent"]["expected"].clone();
        let mut args = json!({"build_id":build.id,"source":"planned","weapon_set":set,"section":"conditions","expected":expected,"condition_target":{"defences":{"armour":0,"fire":0,"cold":0,"lightning":0,"chaos":0},"corrupted_blood":{"max_life":1000,"stored":200,"non_inflicting_life_loss":350}}});
        let r = wire.call(3, "calculate_saved_build", args.clone());
        let rows = r["result"]["structuredContent"]["output"]["groups"]["rows"]
            .as_array()
            .unwrap_or_else(|| panic!("{r}"));
        let hit = rows
            .iter()
            .filter(|g| g["name"] == "Entangle")
            .flat_map(|g| g["hits"].as_array().unwrap())
            .find(|h| h["condition_scenario"]["corrupted_blood_independent_removal"].is_object())
            .unwrap_or_else(|| panic!("{r}"));
        let v = &hit["condition_scenario"];
        // A non-inflicting spell does not gain an application just because
        // there is stored Corrupted Blood in the scenario.
        assert!(v["corrupted_blood_normal"].is_null());
        assert_eq!(v["corrupted_blood_independent_removal"]["remaining"], 0.);
        assert_eq!(
            v["corrupted_blood_independent_removal"]["total_life_loss"],
            550.
        );
        args["condition_target"]["corrupted_blood"]["stored"] = json!(501);
        let bad = wire.call(4, "calculate_saved_build", args);
        assert!(
            bad["result"]["isError"] == true || bad["error"].is_object(),
            "{bad}"
        );
    }
    assert_eq!(store.export_backup(build.id).unwrap(), before);
    drop(wire);
    drop(store);
    std::fs::remove_dir_all(db.parent().unwrap()).unwrap();
}

#[test]
#[ignore = "requires pinned release data"]
fn native_linked_curse_sources_stay_group_scoped_over_stdio() {
    use calc::curse_triggers::{DOEDRES_UNDOING, IMMINENT_DOOM};
    let release = catalog::default_release();
    let db = Wire::temp_db("linked-curse-sources");
    let store = builds::Store::open(&db).unwrap();
    let build = store
        .create("Linked curse fixture", "Witch", "Infernalist", false)
        .unwrap();
    let c = builds::drafts::Catalog::new(&release);
    let mut w = builds::drafts::Workspace::default();
    for (i, id) in [
        "Metadata/Items/Gems/SkillGemVulnerability",
        "Metadata/Items/Gems/SkillGemEnfeeble",
        "Metadata/Items/Gems/SkillGemTemporalChains",
    ]
    .into_iter()
    .enumerate()
    {
        w.place_skill(i, id, &c).unwrap();
        w.set_planned_gem_level(i, Some(20), &c).unwrap();
    }
    w.loadout = w.loadout.add_support(0, IMMINENT_DOOM, &c).unwrap();
    w.loadout = w.loadout.add_support(1, DOEDRES_UNDOING, &c).unwrap();
    store.save_workspace(build.id, 0, &w, &release).unwrap();
    let before = store.export_backup(build.id).unwrap();
    let mut wire = Wire::launch(&[
        "--builds-db",
        db.to_str().unwrap(),
        "--with-saved-calculations",
    ]);
    wire.session("native-linked-curse-sources");
    for set in ["I", "II"] {
        let meta = wire.call(
            2,
            "get_build_state",
            json!({"build_id":build.id,"source":"planned","weapon_set":set,"section":"metadata"}),
        );
        let expected = meta["result"]["structuredContent"]["expected"].clone();
        let r = wire.call(3,"calculate_saved_build",json!({"build_id":build.id,"source":"planned","weapon_set":set,"section":"conditions","expected":expected}));
        let rows = r["result"]["structuredContent"]["output"]["groups"]["rows"]
            .as_array()
            .unwrap_or_else(|| panic!("{r}"));
        let find = |name| {
            rows.iter()
                .find(|g| g["name"] == name)
                .unwrap_or_else(|| panic!("{r}"))
        };
        let doom = &find("Vulnerability")["curse_trigger_sources"];
        assert_eq!(doom["parent_rank"], 20);
        assert_eq!(doom["base_duration_seconds"], 9.);
        assert_eq!(doom["effects"][0]["less_curse_duration_pct"], 60);
        assert_eq!(doom["effects"][0]["max_trigger_delay_ms"], 400);
        let frogs = &find("Enfeeble")["curse_trigger_sources"];
        assert_eq!(frogs["effects"][0]["spawn_interval_ms"], 250);
        assert_eq!(frogs["effects"][0]["base_ground_area_limit"], 2);
        assert!(find("Temporal Chains")["curse_trigger_sources"].is_null());
        for v in [doom, frogs] {
            assert_eq!(v["effects"].as_array().unwrap().len(), 1);
            assert!(v.get("dps").is_none());
        }
    }
    assert_eq!(store.export_backup(build.id).unwrap(), before);
    drop(wire);
    drop(store);
    std::fs::remove_dir_all(db.parent().unwrap()).unwrap();
}

#[test]
#[ignore = "requires actual independently activated current source"]
fn current_unique_grant_edit_and_wire_parity() {
    let release = std::path::PathBuf::from(std::env::var_os("EXILE_QA_SOURCE_RELEASE").unwrap());
    catalog::verify_rule_catalog(&release).unwrap();
    let db = Wire::temp_db("unique-item-grant-current");
    let store = builds::Store::open(&db).unwrap();
    let build = store
        .create("Unique grant QA", "Witch", "Infernalist", false)
        .unwrap();
    let c = builds::drafts::Catalog::new(&release);
    let mut w = builds::drafts::Workspace::default();
    let item = "unique:407";
    let skill = "Metadata/Items/Gems/SkillGemMistRaven";
    w.level = Some(90);
    w.equip_base(loadout::Slot::Body, Some(item), &c).unwrap();
    store.save_workspace(build.id, 0, &w, &release).unwrap();
    let before = store.export_backup(build.id).unwrap();
    let mut wire = Wire::launch_release(
        &release,
        &[
            "--builds-db",
            db.to_str().unwrap(),
            "--with-saved-calculations",
        ],
    );
    wire.session("unique-owned-grant-current");
    let read = |r: Value| {
        assert!(
            r["result"]["isError"] != true && r["error"].is_null(),
            "{r}"
        );
        r["result"]["structuredContent"].clone()
    };
    let metadata = read(wire.call(
        2,
        "get_build_state",
        json!({"build_id":build.id,"source":"planned","weapon_set":"I","section":"metadata"}),
    ));
    let pin = metadata["expected"].clone();
    let grants = read(wire.call(3,"get_build_state",json!({"build_id":build.id,"source":"planned","weapon_set":"I","section":"granted_skills","expected":pin})));
    let row = grants["output"]["rows"]
        .as_array()
        .unwrap()
        .iter()
        .find(|r| r["id"] == skill)
        .unwrap();
    assert_eq!(row["item_id"], item);
    assert_eq!(row["scope"], 0);
    assert_eq!(row["ordinary_slot"], false);
    assert!(row["recorded_rank"].is_null());
    let choices = read(wire.call(4,"get_build_state",json!({"build_id":build.id,"source":"planned","weapon_set":"I","section":"granted_support_choices","slot":"body","item_id":item,"gem_id":skill,"socket":0,"query":"Minion Mastery","expected":pin})));
    let support = choices["output"]["rows"]
        .as_array()
        .unwrap()
        .first()
        .and_then(|r| r["id"].as_str())
        .unwrap_or_else(|| panic!("No verified support: {choices}"));
    let expect = read(wire.call(5, "get_build", json!({"build_id":build.id})))["expect"].clone();
    let proposal = read(wire.call(6,"propose_build_edits",json!({"build_id":build.id,"expected":expect,"ops":[{"op":"set_item_grant_rank","source":"planned","weapon_set":1,"slot":"body","item_id":item,"gem_id":skill,"rank":14},{"op":"set_item_grant_support","source":"planned","weapon_set":1,"slot":"body","item_id":item,"gem_id":skill,"socket":0,"support_id":support}]})));
    let p = &proposal["proposal"];
    assert_eq!(p["status"], "pending", "{proposal}");
    assert_eq!(store.export_backup(build.id).unwrap(), before);
    let proposal_id = p["id"].as_str().unwrap();
    builds::proposals::decide(&builds::proposals::inbox_dir(&db), proposal_id, true, None).unwrap();
    builds::proposals::apply(&store, &db, &release, proposal_id).unwrap();
    for set in ["I", "II"] {
        let metadata = read(wire.call(
            7,
            "get_build_state",
            json!({"build_id":build.id,"source":"planned","weapon_set":set,"section":"metadata"}),
        ));
        let g=read(wire.call(8,"get_build_state",json!({"build_id":build.id,"source":"planned","weapon_set":set,"section":"granted_skills","expected":metadata["expected"]})));
        let row = g["output"]["rows"]
            .as_array()
            .unwrap()
            .iter()
            .find(|r| r["id"] == skill)
            .unwrap();
        assert_eq!(row["recorded_rank"], 14, "{g}");
        assert_eq!(row["supports"], json!([support]));
        if c.skill_detail(skill).unwrap()["sourceMinionWeaponCommand"]["animationDerivedTime"]
            == true
        {
            let scored=read(wire.call(80,"calculate_saved_build",json!({"build_id":build.id,"source":"planned","weapon_set":set,"section":"skill_damage","expected":metadata["expected"]})));
            let row = scored["output"]["reports"]["rows"]
                .as_array()
                .unwrap()
                .iter()
                .find(|r| r["skillId"] == skill)
                .unwrap_or_else(|| panic!("Missing exact owned companion report: {scored}"));
            assert_eq!(row["effectiveLevel"], 14);
            assert_eq!(row["parts"][0]["hitRange"], json!([330., 495.]));
            assert!(row["parts"][0]["rate"].is_null() && row["parts"][0]["dps"].is_null());
            assert!(row["count"].is_null() && row["minionDefences"].is_null());
            let command = &row["minionCommand"];
            assert_eq!(command["actorId"], "MistRavenCompanion");
            assert_eq!(command["effectiveRank"], 14);
            assert_eq!(command["parts"][0]["hitRange"], json!([1100., 1650.]));
            assert_eq!(command["baseMana"], 8.);
            assert_eq!(command["childCooldownMs"], 12000.);
            assert!(command["childActionMs"].is_null());
            let conditions=read(wire.call(81,"calculate_saved_build",json!({"build_id":build.id,"source":"planned","weapon_set":set,"section":"conditions","expected":metadata["expected"],"condition_threshold":1000})));
            let group = conditions["output"]["groups"]["rows"]
                .as_array()
                .unwrap()
                .iter()
                .find(|g| g["skill_id"] == skill)
                .unwrap_or_else(|| {
                    panic!("Missing exact owned companion conditions: {conditions}")
                });
            let hits = group["hits"].as_array().unwrap();
            assert_eq!(hits.len(), 2, "{group}");
            assert!(
                hits.iter().all(|h| h["action_rate"].is_null()
                    && h["minion_count"].is_null()
                    && h["condition_scenario"].is_object()),
                "{group}"
            );
            assert!(hits.iter().any(|h| h["action"] == "Swoop"));
            assert!(hits.iter().any(|h| {
                h["action"]
                    .as_str()
                    .is_some_and(|a| a.contains("Mirror Breaker"))
            }));
        }
    }
    let (_, saved) = store.load_workspace(build.id, &release).unwrap().unwrap();
    assert_eq!(saved.skill_slots(&c).used, 0);
    assert_eq!(saved.item_grant_views(2, &c)[0].rank, Some(14));
    let after = store.export_backup(build.id).unwrap();
    let stale = wire.call(9,"get_build_state",json!({"build_id":build.id,"source":"planned","weapon_set":"I","section":"granted_support_choices","slot":"body","item_id":item,"gem_id":skill,"socket":0,"query":"Minion Mastery","expected":pin}));
    assert_eq!(
        stale["result"]["structuredContent"]["status"], "stale",
        "{stale}"
    );
    let metadata = read(wire.call(
        10,
        "get_build_state",
        json!({"build_id":build.id,"source":"planned","weapon_set":"I","section":"metadata"}),
    ));
    let wrong = wire.call(11,"get_build_state",json!({"build_id":build.id,"source":"planned","weapon_set":"I","section":"granted_support_choices","slot":"body","item_id":"Metadata/Items/Armours/BodyArmours/FourBodyDex13","gem_id":skill,"socket":0,"query":"Minion Mastery","expected":metadata["expected"]}));
    assert!(
        wrong["result"]["isError"] == true || !wrong["error"].is_null(),
        "{wrong}"
    );
    assert_eq!(store.export_backup(build.id).unwrap(), after);
    drop(wire);
    drop(store);
    std::fs::remove_dir_all(db.parent().unwrap()).unwrap();
}

#[test]
#[ignore = "requires actual independently activated current v13 source"]
fn current_granted_command_edit_and_wire_parity() {
    let release = std::path::PathBuf::from(std::env::var_os("EXILE_QA_SOURCE_RELEASE").unwrap());
    catalog::verify_rule_catalog(&release).unwrap();
    let db = Wire::temp_db("granted-command-v13");
    let store = builds::Store::open(&db).unwrap();
    let class = "Sorceress";
    let asc = "Disciple of Varashta";
    let build = store
        .create("Command source QA", class, asc, false)
        .unwrap();
    let tree = catalog::tree_for(&release, class, Some(asc)).unwrap();
    let graph = passives::RouteGraph::with_ascendancy(&tree, class, asc).unwrap();
    let mut route = passives::RouteState::default();
    for target in ["34207", "25683"] {
        let path = graph.shortest_route(&route, target).unwrap().unwrap();
        route = graph.apply_route(&route, &path).unwrap();
    }
    store.save_route(build.id, 0, &route.to_json()).unwrap();
    let mut w = builds::drafts::Workspace::default();
    w.level = Some(90);
    store.save_workspace(build.id, 0, &w, &release).unwrap();
    let before = store.export_backup(build.id).unwrap();
    let mut wire = Wire::launch_release(
        &release,
        &[
            "--builds-db",
            db.to_str().unwrap(),
            "--with-saved-calculations",
        ],
    );
    wire.session("actual-current-granted-command");
    let read = |r: Value| {
        assert!(
            r["result"]["isError"] != true && r["error"].is_null(),
            "{r}"
        );
        r["result"]["structuredContent"].clone()
    };
    let meta = read(wire.call(
        2,
        "get_build_state",
        json!({"build_id":build.id,"source":"planned","weapon_set":"I","section":"metadata"}),
    ));
    let pin = meta["expected"].clone();
    let grants=read(wire.call(3,"get_build_state",json!({"build_id":build.id,"source":"planned","weapon_set":"I","section":"granted_skills","expected":pin})));
    let meteor = "Metadata/Items/Gem/SkillGemAscendancyCommandFireDjinnMeteor";
    let primary = "Metadata/Items/Gem/SkillGemAscendancySummonFireDjinn";
    let row = grants["output"]["rows"]
        .as_array()
        .unwrap()
        .iter()
        .find(|r| r["id"] == meteor)
        .expect("exact grant row");
    assert_eq!(row["owner_gem_id"], primary);
    assert_eq!(row["ordinary_slot"], false);
    let damage=read(wire.call(4,"calculate_saved_build",json!({"build_id":build.id,"source":"planned","weapon_set":"I","section":"skill_damage","expected":pin})));
    let row = damage["output"]["reports"]["rows"]
        .as_array()
        .unwrap()
        .iter()
        .find(|r| r["skillId"] == meteor)
        .expect("exact command damage");
    assert_eq!(
        row["minionCommand"]["parts"][0]["hitRange"],
        json!([444., 666.])
    );
    assert_eq!(row["minionCommand"]["actorEffectiveRank"], 20);
    assert!(row["roster_dps"].is_null());
    // Pick a support from the exact owner-checked choices, not a guessed ID.
    let choices=read(wire.call(5,"get_build_state",json!({"build_id":build.id,"source":"planned","weapon_set":"I","section":"granted_support_choices","socket":0,"gem_id":primary,"query":"Minion Mastery","expected":pin})));
    let support = choices["output"]["rows"]
        .as_array()
        .unwrap()
        .first()
        .and_then(|r| r["id"].as_str())
        .expect("verified primary support");
    let read_build = read(wire.call(6, "get_build", json!({"build_id":build.id})));
    let expect = read_build["expect"].clone();
    let proposal=read(wire.call(7,"propose_build_edits",json!({"build_id":build.id,"expected":expect,"ops":[{"op":"set_granted_support","source":"planned","gem_id":primary,"socket":0,"support_id":support}]})));
    let p = &proposal["proposal"];
    assert_eq!(p["status"], "pending", "{proposal}");
    assert_eq!(store.export_backup(build.id).unwrap(), before);
    let id = p["id"].as_str().unwrap();
    builds::proposals::decide(&builds::proposals::inbox_dir(&db), id, true, None).unwrap();
    builds::proposals::apply(&store, &db, &release, id).unwrap();
    let (_, saved) = store.load_workspace(build.id, &release).unwrap().unwrap();
    assert_eq!(
        saved
            .skill_slots(&builds::drafts::Catalog::new(&release))
            .used,
        0
    );
    assert_eq!(saved.loadout.groups()[0].supports(), &[support.to_owned()]);
    let meta = read(wire.call(
        8,
        "get_build_state",
        json!({"build_id":build.id,"source":"planned","weapon_set":"II","section":"metadata"}),
    ));
    let damage=read(wire.call(9,"calculate_saved_build",json!({"build_id":build.id,"source":"planned","weapon_set":"II","section":"skill_damage","expected":meta["expected"]})));
    let row = damage["output"]["reports"]["rows"]
        .as_array()
        .unwrap()
        .iter()
        .find(|r| r["skillId"] == meteor)
        .unwrap();
    assert_eq!(row["minionCommand"]["actorEffectiveRank"], 21);
    assert_eq!(row["minionCommand"]["effectiveRank"], 20);
    let baseline = row["minionCommand"]["parts"][0]["scopedHit"]["hitRange"][0]
        .as_f64()
        .unwrap();
    let scenario=read(wire.call(10,"calculate_saved_build",json!({"build_id":build.id,"source":"planned","weapon_set":"II","section":"skill_damage","expected":meta["expected"],"minion_scenario":{"recent_damaging_skills":3}})));
    let row = scenario["output"]["reports"]["rows"]
        .as_array()
        .unwrap()
        .iter()
        .find(|r| r["skillId"] == meteor)
        .unwrap();
    let observed = row["minionCommand"]["parts"][0]["scopedHit"]["hitRange"][0]
        .as_f64()
        .unwrap();
    assert!((observed - baseline * 1.3).abs() < 1e-8, "{scenario}");
    drop(wire);
    drop(store);
    std::fs::remove_dir_all(db.parent().unwrap()).unwrap();
}

#[test]
#[ignore = "requires actual independently activated current v14 source"]
fn current_weapon_command_ally_and_character_stats_wire_parity() {
    let release = std::path::PathBuf::from(std::env::var_os("EXILE_QA_SOURCE_RELEASE").unwrap());
    catalog::verify_rule_catalog(&release).unwrap();
    let db = Wire::temp_db("weapon-command-v14");
    let store = builds::Store::open(&db).unwrap();
    let c = builds::drafts::Catalog::new(&release);
    let witch = store
        .create("Weapon command fixture", "Witch", "Infernalist", false)
        .unwrap();
    let mut w = builds::drafts::Workspace::default();
    w.level = Some(90);
    let arsonist = "Metadata/Items/Gems/SkillGemSkeletalArsonist";
    w.place_skill(0, arsonist, &c).unwrap();
    w.set_planned_gem_level(0, Some(20), &c).unwrap();
    store.save_workspace(witch.id, 0, &w, &release).unwrap();
    let tactician = store
        .create("Attribute command fixture", "Mercenary", "Tactician", false)
        .unwrap();
    let tree = catalog::tree_for(&release, "Mercenary", Some("Tactician")).unwrap();
    let graph = passives::RouteGraph::with_ascendancy(&tree, "Mercenary", "Tactician").unwrap();
    let route = passives::RouteState::default();
    let path = graph.shortest_route(&route, "1988").unwrap().unwrap();
    let route = graph.apply_route(&route, &path).unwrap();
    store.save_route(tactician.id, 0, &route.to_json()).unwrap();
    let mut t = builds::drafts::Workspace::default();
    t.level = Some(90);
    store.save_workspace(tactician.id, 0, &t, &release).unwrap();
    let ledger = calc::campaign::set(
        &calc::campaign::empty(&builds::Store::campaign_id(tactician.id)).unwrap(),
        "ngamahu",
        calc::campaign::State::Claimed("str"),
    )
    .unwrap();
    store.save_campaign(&tactician, 0, &ledger).unwrap();
    let before = store.export_backup(witch.id).unwrap();
    let before_t = store.export_backup(tactician.id).unwrap();
    let mut wire = Wire::launch_release(
        &release,
        &[
            "--builds-db",
            db.to_str().unwrap(),
            "--with-saved-calculations",
        ],
    );
    wire.session("actual-current-weapon-command");
    let read = |r: Value| {
        assert!(
            r["result"]["isError"] != true && r["error"].is_null(),
            "{r}"
        );
        r["result"]["structuredContent"].clone()
    };
    let meta = read(wire.call(
        2,
        "get_build_state",
        json!({"build_id":witch.id,"source":"planned","weapon_set":"I","section":"metadata"}),
    ));
    let args = json!({"build_id":witch.id,"source":"planned","weapon_set":"I","section":"skill_damage","expected":meta["expected"]});
    let mut scoped = args.clone();
    scoped["minion_scenario"] = json!({"command_ally":{"maximum_life":1200,"current_life":999,"quality":20,"eligible_damageable_untargeted_minion":true}});
    let damage = read(wire.call(3, "calculate_saved_build", scoped.clone()));
    let find = |v: &Value, id: &str| {
        v["output"]["reports"]["rows"]
            .as_array()
            .unwrap()
            .iter()
            .find(|r| r["skillId"] == id)
            .unwrap()["minionCommand"]
            .clone()
    };
    let command = find(&damage, arsonist);
    assert_eq!(
        command["parts"][0]["scopedHit"]["hitRange"],
        json!([441., 699.])
    );
    let mut condition_args = scoped.clone();
    condition_args["section"] = json!("conditions");
    let conditions = read(wire.call(30, "calculate_saved_build", condition_args.clone()));
    let arsonist_hits = |v: &Value| {
        v["output"]["groups"]["rows"]
            .as_array()
            .unwrap()
            .iter()
            .find(|g| g["skill_id"] == arsonist)
            .unwrap()["hits"]
            .clone()
    };
    let hits = arsonist_hits(&conditions);
    let command_hit = hits
        .as_array()
        .unwrap()
        .iter()
        .find(|h| {
            h["action"]
                .as_str()
                .is_some_and(|s| s.contains("Explosive Demise"))
        })
        .expect("explicit ally hit");
    assert_eq!(
        command_hit["damage_types"][0]["hit_range"],
        json!([441., 699.])
    );
    condition_args["minion_scenario"]["command_ally"]["eligible_damageable_untargeted_minion"] =
        json!(false);
    let refused = read(wire.call(31, "calculate_saved_build", condition_args));
    assert!(arsonist_hits(&refused).as_array().unwrap().iter().all(|h| {
        !h["action"]
            .as_str()
            .is_some_and(|s| s.contains("Explosive Demise"))
    }));
    scoped["minion_scenario"]["command_ally"]["eligible_damageable_untargeted_minion"] =
        json!(false);
    let damage = read(wire.call(4, "calculate_saved_build", scoped.clone()));
    let command = find(&damage, arsonist);
    assert_eq!(command["weaponContext"]["eligibleAlly"], false);
    assert!(command["parts"][0]["scopedHit"].is_null());
    scoped["minion_scenario"]["command_ally"]
        .as_object_mut()
        .unwrap()
        .remove("eligible_damageable_untargeted_minion");
    let invalid = wire.call(5, "calculate_saved_build", scoped);
    assert!(
        invalid["result"]["isError"] == true || !invalid["error"].is_null(),
        "{invalid}"
    );
    let meta = read(wire.call(
        6,
        "get_build_state",
        json!({"build_id":tactician.id,"source":"planned","weapon_set":"II","section":"metadata"}),
    ));
    let args = json!({"build_id":tactician.id,"source":"planned","weapon_set":"II","section":"skill_damage","expected":meta["expected"]});
    let damage = read(wire.call(7, "calculate_saved_build", args));
    let command = find(
        &damage,
        "Metadata/Items/Gems/SkillGemAscendancySupportingFire",
    );
    let (sheet, _) = app_core::saved_calculation::evaluate_saved_workspace(
        &t,
        &release,
        "Mercenary",
        "Tactician",
        Some(&route.to_json()),
        Some(&ledger),
    )
    .unwrap();
    let actual = command["parts"][0]["scopedHit"]["hitRange"][0]
        .as_f64()
        .unwrap();
    assert!(
        (actual
            - 831.67 * (1. + (sheet.attributes[0] + sheet.minion_damage_increased) as f64 / 100.))
            .abs()
            < 1e-8,
        "{command}"
    );
    let conditions = read(wire.call(
        8,
        "calculate_saved_build",
        json!({"build_id":tactician.id,"source":"planned","weapon_set":"II","section":"conditions","expected":meta["expected"]}),
    ));
    let groups = &conditions["output"]["groups"];
    let groups = groups["rows"].as_array().expect("condition group page");
    let row = groups
        .iter()
        .find(|g| g["skill_id"] == "Metadata/Items/Gems/SkillGemAscendancySupportingFire")
        .expect("same allocated command condition row");
    let hit = row["hits"]
        .as_array()
        .unwrap()
        .iter()
        .flat_map(|h| h["damage_types"].as_array().unwrap())
        .find(|d| {
            d["type"]
                .as_str()
                .is_some_and(|s| s.eq_ignore_ascii_case("physical"))
        })
        .expect("same command hit");
    assert_eq!(
        hit["hit_range"],
        command["parts"][0]["scopedHit"]["hitRange"]
    );
    assert_eq!(store.export_backup(witch.id).unwrap(), before);
    assert_eq!(store.export_backup(tactician.id).unwrap(), before_t);
    drop(wire);
    drop(store);
    std::fs::remove_dir_all(db.parent().unwrap()).unwrap();
}

#[test]
#[ignore = "requires independently activated current v15 source"]
fn current_reaver_rage_wire_read_only_and_cap() {
    let release = std::path::PathBuf::from(std::env::var_os("EXILE_QA_SOURCE_RELEASE").unwrap());
    catalog::verify_rule_catalog(&release).unwrap();
    let db = Wire::temp_db("reaver-rage-v15");
    let store = builds::Store::open(&db).unwrap();
    let c = builds::drafts::Catalog::new(&release);
    let build = store
        .create("Reaver fixture", "Witch", "Infernalist", false)
        .unwrap();
    let mut w = builds::drafts::Workspace::default();
    w.level = Some(90);
    let reaver = "Metadata/Items/Gems/SkillGemSkeletalReaver";
    let brute = "Metadata/Items/Gems/SkillGemSkeletalBrute";
    for (i, id) in [reaver, brute].into_iter().enumerate() {
        w.place_skill(i, id, &c).unwrap();
        w.set_planned_gem_level(i, Some(20), &c).unwrap();
    }
    store.save_workspace(build.id, 0, &w, &release).unwrap();
    let before = store.export_backup(build.id).unwrap();
    let mut wire = Wire::launch_release(
        &release,
        &[
            "--builds-db",
            db.to_str().unwrap(),
            "--with-saved-calculations",
        ],
    );
    wire.session("actual-current-rage");
    let read = |r: Value| {
        assert!(
            r["result"]["isError"] != true && r["error"].is_null(),
            "{r}"
        );
        r["result"]["structuredContent"].clone()
    };
    let meta = read(wire.call(
        2,
        "get_build_state",
        json!({"build_id":build.id,"source":"planned","weapon_set":"I","section":"metadata"}),
    ));
    let args = json!({"build_id":build.id,"source":"planned","weapon_set":"I","section":"skill_damage","expected":meta["expected"]});
    let base = read(wire.call(3, "calculate_saved_build", args.clone()));
    let row = |v: &Value, id: &str| {
        v["output"]["reports"]["rows"]
            .as_array()
            .unwrap()
            .iter()
            .find(|r| r["skillId"] == id)
            .unwrap()
            .clone()
    };
    assert_eq!(
        row(&base, reaver)["parts"][0]["hitRange"],
        json!([65., 121.])
    );
    let mut rage = args.clone();
    rage["minion_scenario"] = json!({"minion_base_rage":30});
    let full = read(wire.call(4, "calculate_saved_build", rage.clone()));
    let r = row(&full, reaver);
    assert_eq!(r["parts"][0]["hitRange"], json!([85., 157.]));
    assert_eq!(r["parts"][0]["rate"], 2.29);
    assert!(r["minionCommand"]["parts"].as_array().unwrap().is_empty());
    assert_eq!(r["minionCommand"]["baseMana"], 83.);
    assert_eq!(r["minionCommand"]["manaAfterLinks"], 83.);
    assert_eq!(row(&base, brute)["parts"][0], row(&full, brute)["parts"][0]);
    let mut condition_args = rage.clone();
    condition_args["section"] = json!("conditions");
    let conditions = read(wire.call(6, "calculate_saved_build", condition_args));
    let g = conditions["output"]["groups"]["rows"]
        .as_array()
        .unwrap()
        .iter()
        .find(|g| g["skill_id"] == reaver)
        .unwrap();
    assert!(
        g["hits"]
            .as_array()
            .unwrap()
            .iter()
            .flat_map(|h| h["damage_types"].as_array().unwrap())
            .any(|d| d["hit_range"] == json!([85., 157.])),
        "{g}"
    );
    assert!(
        g["notes"]
            .as_array()
            .unwrap()
            .iter()
            .any(|n| n.as_str().is_some_and(|s| s.contains("2 Rage"))),
        "{g}"
    );
    rage["minion_scenario"]["minion_base_rage"] = json!(31);
    let denied = wire.call(5, "calculate_saved_build", rage);
    assert!(
        denied["result"]["isError"] == true || !denied["error"].is_null(),
        "{denied}"
    );
    assert_eq!(store.export_backup(build.id).unwrap(), before);
    drop(wire);
    drop(store);
    std::fs::remove_dir_all(db.parent().unwrap()).unwrap();
}

#[test]
#[ignore = "requires independently activated current v16 source"]
fn current_frost_mage_ice_armour_wire_separate_recipient_reference() {
    let release = std::path::PathBuf::from(std::env::var_os("EXILE_QA_SOURCE_RELEASE").unwrap());
    catalog::verify_rule_catalog(&release).unwrap();
    let db = Wire::temp_db("ice-armour-v16");
    let store = builds::Store::open(&db).unwrap();
    let c = builds::drafts::Catalog::new(&release);
    let build = store
        .create("Frost Mage fixture", "Witch", "Infernalist", false)
        .unwrap();
    let mut w = builds::drafts::Workspace::default();
    w.level = Some(90);
    let mage = "Metadata/Items/Gems/SkillGemSkeletalFrostMage";
    w.place_skill(0, mage, &c).unwrap();
    w.set_planned_gem_level(0, Some(20), &c).unwrap();
    store.save_workspace(build.id, 0, &w, &release).unwrap();
    let before = store.export_backup(build.id).unwrap();
    let mut wire = Wire::launch_release(
        &release,
        &[
            "--builds-db",
            db.to_str().unwrap(),
            "--with-saved-calculations",
        ],
    );
    wire.session("actual-current-ice-armour");
    let read = |r: Value| {
        assert!(
            r["result"]["isError"] != true && r["error"].is_null(),
            "{r}"
        );
        r["result"]["structuredContent"].clone()
    };
    let meta = read(wire.call(
        2,
        "get_build_state",
        json!({"build_id":build.id,"source":"planned","weapon_set":"I","section":"metadata"}),
    ));
    let args = json!({"build_id":build.id,"source":"planned","weapon_set":"I","section":"skill_damage","expected":meta["expected"]});
    let base = read(wire.call(3, "calculate_saved_build", args.clone()));
    let row = |v: &Value| {
        v["output"]["reports"]["rows"]
            .as_array()
            .unwrap()
            .iter()
            .find(|r| r["skillId"] == mage)
            .unwrap()
            .clone()
    };
    assert!(
        row(&base)["minionCommand"]["parts"]
            .as_array()
            .unwrap()
            .is_empty()
    );
    assert_eq!(
        row(&base)["minionCommand"]["iceArmour"]["reactiveColdBase"],
        json!([107., 160.])
    );
    assert_eq!(row(&base)["minionCommand"]["manaAfterLinks"], 173.);
    let mut scenario = args.clone();
    scenario["minion_scenario"] = json!({"ice_armour_recipient_hit":1000});
    let scoped = read(wire.call(4, "calculate_saved_build", scenario.clone()));
    assert_eq!(row(&base)["parts"], row(&scoped)["parts"]);
    assert_eq!(
        row(&scoped)["minionCommand"]["iceArmour"]["explicitRecipientHitAfterIceArmour"],
        600.
    );
    scenario["section"] = json!("conditions");
    let conditions = read(wire.call(5, "calculate_saved_build", scenario.clone()));
    let g = conditions["output"]["groups"]["rows"]
        .as_array()
        .unwrap()
        .iter()
        .find(|g| g["skill_id"] == mage)
        .unwrap();
    assert!(
        g["notes"].as_array().unwrap().iter().any(|n| n
            .as_str()
            .is_some_and(|s| s.contains("1000.0 before Ice Armour → 600.0 after Ice Armour"))),
        "{g}"
    );
    scenario["minion_scenario"]["ice_armour_recipient_hit"] = json!(-1);
    let refused = wire.call(6, "calculate_saved_build", scenario);
    assert!(
        refused["result"]["isError"] == true || !refused["error"].is_null(),
        "{refused}"
    );
    assert_eq!(store.export_backup(build.id).unwrap(), before);
    drop(wire);
    drop(store);
    std::fs::remove_dir_all(db.parent().unwrap()).unwrap();
}

#[test]
#[ignore = "requires independently activated current v18 source"]
fn current_equipped_companion_plan_approval_and_wire_parity() {
    let release = std::path::PathBuf::from(std::env::var_os("EXILE_QA_SOURCE_RELEASE").unwrap());
    assert!(release.starts_with(std::env::temp_dir()));
    catalog::verify_rule_catalog(&release).unwrap();
    let db = Wire::temp_db("companion-v18");
    let store = builds::Store::open(&db).unwrap();
    let (class, asc) = ("Duelist", "Knight");
    let build = store.create("Companion QA", class, asc, false).unwrap();
    let tree = catalog::tree_for(&release, class, Some(asc)).unwrap();
    let graph = passives::RouteGraph::with_ascendancy(&tree, class, asc).unwrap();
    let route = passives::RouteState::default();
    let path = graph.shortest_route(&route, "52006").unwrap().unwrap();
    let route = graph.apply_route(&route, &path).unwrap();
    store
        .save_route_at(build.id, 0, &route.to_json(), &release)
        .unwrap();
    let mut w = builds::drafts::Workspace::default();
    w.level = Some(90);
    store.save_workspace(build.id, 0, &w, &release).unwrap();
    let before = store.export_backup(build.id).unwrap();
    let owner = "Metadata/Items/Gems/SkillGemAscendancySquireCompanion";
    let main = "Metadata/Items/Weapons/OneHandWeapons/OneHandMaces/FourOneHandMace1";
    let skill = "Metadata/Items/Gems/SkillGemSunder";
    let mut wire = Wire::launch_release(
        &release,
        &[
            "--builds-db",
            db.to_str().unwrap(),
            "--with-saved-calculations",
        ],
    );
    wire.session("current-companion");
    let read = |r: Value| {
        assert!(
            r["result"]["isError"] != true && r["error"].is_null(),
            "{r}"
        );
        r["result"]["structuredContent"].clone()
    };
    let meta = read(wire.call(
        2,
        "get_build_state",
        json!({"build_id":build.id,"source":"planned","weapon_set":"I","section":"metadata"}),
    ));
    let pin = meta["expected"].clone();
    let plans=read(wire.call(3,"get_build_state",json!({"build_id":build.id,"source":"planned","weapon_set":"I","section":"companion_plans","expected":pin})));
    let row = &plans["output"]["rows"][0];
    assert_eq!(row["owner"], owner);
    assert_eq!(row["ordinary_slot"], false);
    assert!(row["plan"].is_null());
    let choices=read(wire.call(4,"get_build_state",json!({"build_id":build.id,"source":"planned","weapon_set":"I","section":"companion_weapon_choices","expected":pin,"gem_id":owner,"slot":"mainHand","query":main})));
    assert_eq!(choices["output"]["rows"][0]["id"], main);
    let choices=read(wire.call(5,"get_build_state",json!({"build_id":build.id,"source":"planned","weapon_set":"I","section":"companion_skill_choices","expected":pin,"gem_id":owner,"query":"Sunder"})));
    assert!(
        choices["output"]["rows"]
            .as_array()
            .unwrap()
            .iter()
            .any(|r| r["id"] == skill)
    );
    let expect = read(wire.call(6, "get_build", json!({"build_id":build.id})))["expect"].clone();
    let mut plan = json!({"owner":owner,"owner_rank":20,"main":main,"off":null,"skills":[{"gem_id":skill,"rank":20}]});
    let mut armour = serde_json::Map::new();
    if let Some(slots) = row["verified_armour_slots"].as_array() {
        for slot in slots {
            let choices=read(wire.call(40,"get_build_state",json!({"build_id":build.id,"source":"planned","weapon_set":"I","section":"companion_equipment_choices","expected":pin,"gem_id":owner,"slot":slot})));
            let id = choices["output"]["rows"][0]["id"].as_str().unwrap();
            armour.insert(slot.as_str().unwrap().to_owned(), json!(id));
        }
    }
    if !armour.is_empty() {
        assert_eq!(armour.len(), 4);
        plan["armour"] = Value::Object(armour);
    }
    let proposal=read(wire.call(7,"propose_build_edits",json!({"build_id":build.id,"expected":expect,"ops":[{"op":"set_companion_plan","source":"planned","plan":plan}]})));
    assert_eq!(proposal["proposal"]["status"], "pending", "{proposal}");
    assert_eq!(store.export_backup(build.id).unwrap(), before);
    let id = proposal["proposal"]["id"].as_str().unwrap();
    builds::proposals::decide(&builds::proposals::inbox_dir(&db), id, true, None).unwrap();
    builds::proposals::apply(&store, &db, &release, id).unwrap();
    for set in ["I", "II"] {
        let meta = read(wire.call(
            8,
            "get_build_state",
            json!({"build_id":build.id,"source":"planned","weapon_set":set,"section":"metadata"}),
        ));
        let v=read(wire.call(9,"get_build_state",json!({"build_id":build.id,"source":"planned","weapon_set":set,"section":"companion_plans","expected":meta["expected"]})));
        let row = &v["output"]["rows"][0];
        assert_eq!(row["plan"], plan);
        assert_eq!(
            row["reference"]["known_intrinsic_attributes"],
            json!([170, 120, 120])
        );
        assert!(row["reference"]["damage"].is_null());
        let base = &row["reference"]["socketed_skill_references"][0]["weapon_base_reference"];
        assert_eq!(base["status"], "verified_base_reference");
        assert!(base["dps"].is_null());
        let range = &base["parts"][0]["physical_weapon_base_contribution"];
        assert!((range[0].as_f64().unwrap() - 39.18).abs() < 1e-8);
        assert!((range[1].as_f64().unwrap() - 65.3).abs() < 1e-8);
    }
    let (_, saved) = store.load_workspace(build.id, &release).unwrap().unwrap();
    assert!(saved.loadout.equipped(loadout::Slot::MainHand).is_none());
    assert_eq!(
        saved
            .skill_slots(&builds::drafts::Catalog::new(&release))
            .used,
        0
    );
    if let Some(armour) = plan["armour"].as_object() {
        for (slot, id) in armour {
            let slot: loadout::Slot = slot.parse().unwrap();
            assert_eq!(saved.companion_plans()[0].equipment(slot), id.as_str());
            assert!(saved.loadout.equipped(slot).is_none());
        }
    }
    let after = store.export_backup(build.id).unwrap();
    assert_ne!(after, before);
    store
        .save_route_at(
            build.id,
            1,
            &passives::RouteState::default().to_json(),
            &release,
        )
        .unwrap();
    let meta = read(wire.call(
        10,
        "get_build_state",
        json!({"build_id":build.id,"source":"planned","weapon_set":"I","section":"metadata"}),
    ));
    let v=read(wire.call(11,"get_build_state",json!({"build_id":build.id,"source":"planned","weapon_set":"I","section":"companion_plans","expected":meta["expected"]})));
    assert_eq!(v["output"]["rows"][0]["allocated"], false);
    assert!(v["output"]["rows"][0]["reference"].is_null());
    assert_eq!(v["output"]["rows"][0]["plan"], plan);
    let expect = read(wire.call(12, "get_build", json!({"build_id":build.id})))["expect"].clone();
    let invalid=wire.call(13,"propose_build_edits",json!({"build_id":build.id,"expected":expect,"ops":[{"op":"set_companion_plan","source":"planned","plan":plan}]}));
    assert!(
        invalid["result"]["isError"] == true || !invalid["error"].is_null(),
        "{invalid}"
    );
    drop(wire);
    drop(store);
    std::fs::remove_dir_all(db.parent().unwrap()).unwrap();
}
