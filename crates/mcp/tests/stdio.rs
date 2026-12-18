use serde_json::{Value, json};
use std::io::{BufRead, BufReader, Write};
use std::process::{Child, ChildStdin, ChildStdout, Command, Stdio};

struct Client(Child, Option<ChildStdin>, BufReader<ChildStdout>);
impl Client {
    fn launch(release: bool) -> Self {
        let mut cmd = Command::new(env!("CARGO_BIN_EXE_demon-planner-mcp"));
        if release {
            cmd.arg("--release").arg(catalog::default_release());
        }
        let mut child = cmd
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .unwrap();
        let writer = child.stdin.take();
        let reader = BufReader::new(child.stdout.take().unwrap());
        Self(child, writer, reader)
    }
    fn raw(&mut self, bytes: &[u8]) {
        self.1.as_mut().unwrap().write_all(bytes).unwrap();
    }
    fn send(&mut self, v: Value) {
        self.raw(format!("{v}\n").as_bytes());
    }
    fn read(&mut self) -> Value {
        let mut line = String::new();
        assert_ne!(self.2.read_line(&mut line).unwrap(), 0);
        serde_json::from_str(&line).unwrap()
    }
    fn rpc(&mut self, id: i64, method: &str, params: Value) -> Value {
        self.send(json!({"jsonrpc":"2.0","id":id,"method":method,"params":params}));
        let v = self.read();
        assert_eq!(v["id"], id);
        assert_eq!(v["jsonrpc"], "2.0");
        v
    }
    fn initialize(&mut self, version: &str) -> Value {
        self.rpc(1,"initialize",json!({"protocolVersion":version,"capabilities":{},"clientInfo":{"name":"native-wire-test","version":"1"}}))
    }
    fn ready(&mut self) {
        self.send(json!({"jsonrpc":"2.0","method":"notifications/initialized"}));
    }
    fn call(&mut self, id: i64, name: &str, a: Value) -> Value {
        self.rpc(id, "tools/call", json!({"name":name,"arguments":a}))
    }
}
impl Drop for Client {
    fn drop(&mut self) {
        self.1.take();
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

#[test]
fn handshake_and_native_outputs() {
    let mut c = Client::launch(false);
    assert_eq!(c.rpc(0, "tools/list", json!({}))["error"]["code"], -32002);
    assert_eq!(
        c.initialize("2099-12-31")["result"]["protocolVersion"],
        "2025-11-25"
    );
    assert_eq!(c.rpc(2, "tools/list", json!({}))["error"]["code"], -32002);
    c.ready();
    let t = c.rpc(3, "tools/list", json!({}));
    assert_eq!(t["result"]["tools"].as_array().unwrap().len(), 2);
    assert!(
        t["result"]["tools"]
            .as_array()
            .unwrap()
            .iter()
            .all(|t| t["annotations"]["readOnlyHint"] == true)
    );
    let p = c.call(4, "planned_profile", json!({}));
    assert_eq!(p["result"]["structuredContent"]["level"], 90);
    assert_eq!(p["result"]["structuredContent"]["class"], "Witch");
    let r = c.call(5, "planned_calculations", json!({"section":"requirements"}));
    let structured = &r["result"]["structuredContent"];
    assert_eq!(
        structured["values"]["attributes"],
        json!([[87, 87], [7, 7], [195, 195]])
    );
    assert_eq!(
        structured["values"]["gems"][0]["attributeRequirements"],
        json!([86, 0, 86])
    );
    assert_eq!(
        &serde_json::from_str::<Value>(r["result"]["content"][0]["text"].as_str().unwrap())
            .unwrap(),
        structured
    );
    let r = c.call(6, "planned_calculations", json!({"section":"minions"}));
    assert!(r["result"]["structuredContent"]["values"]["magus"]["spells"].is_array());
    assert!(r["result"]["structuredContent"]["values"]["magus"]["dps"].is_null());
    let r = c.call(7, "planned_calculations", json!({"section":"recovery"}));
    assert!(r["result"]["structuredContent"]["values"]["manaRegenerationPerSecond"].is_array());
    let r = c.call(8, "planned_calculations", json!({"section":"entangle"}));
    assert!(
        r["result"]["structuredContent"]["values"]["fissureTooltipDps"]
            .as_f64()
            .unwrap()
            > 1000.
    );
}
#[test]
fn verified_skill_parts_not_exposed_as_sustained_dps() {
    let mut c = Client::launch(false);
    assert!(c.initialize("2025-11-25")["result"].is_object());
    c.ready();
    let values = |r: Value| r["result"]["structuredContent"]["values"].clone();
    let v = values(c.call(
        8,
        "planned_calculations",
        json!({"section":"thrashing_vines"}),
    ));
    assert_eq!(v["manaPerUse"], 64);
    assert!((v["normal"]["averageHitWithCriticals"].as_f64().unwrap() - 15797.30).abs() < 0.01);
    assert!((v["overgrown"]["averageHitWithCriticals"].as_f64().unwrap() - 23695.30).abs() < 0.01);
    assert!(v.get("dps").is_none());
    let storm = values(c.call(9, "planned_calculations", json!({"section":"thunderstorm"})));
    assert_eq!(storm["manaPerUse"], 45);
    assert!(storm["overgrown"].is_null());
    let freeze = values(c.call(10, "planned_calculations", json!({"section":"freeze"})));
    assert_eq!(freeze["freezeMultiplier"], 2.625);
    let defence = values(c.call(11, "planned_calculations", json!({"section":"defences"})));
    assert_eq!(defence["armourRating"], json!([0, 0]));
    assert_eq!(defence["evasionRating"], json!([7, 7]));
    let r = c.call(12, "planned_calculations", json!({"section":"boss_dps"}));
    assert_eq!(r["error"]["code"], -32602);
}
#[test]
fn shared_skill_damage_matches_native_plan_and_keeps_actor_scopes() {
    let mut c = Client::launch(false);
    assert!(c.initialize("2025-11-25")["result"].is_object());
    c.ready();
    let r = c.call(2, "planned_profile", json!({}));
    let v = &r["result"]["structuredContent"];
    let h = v["skills"]
        .as_array()
        .unwrap()
        .iter()
        .find(|g| g["name"] == "Summon Infernal Hound")
        .unwrap();
    assert_eq!(
        h["links"]
            .as_array()
            .unwrap()
            .iter()
            .map(|link| link["name"].as_str().unwrap())
            .collect::<Vec<_>>(),
        ["Meat Shield II", "Last Gasp", "Elemental Army"]
    );
    let r = c.call(3, "planned_calculations", json!({"section":"skill_damage"}));
    let v = &r["result"]["structuredContent"]["values"];
    let skills = v["skills"].as_array().unwrap();
    let h = skills
        .iter()
        .find(|r| r["skill"] == "Summon Infernal Hound")
        .unwrap();
    assert_eq!(h["actor"], "minion");
    assert_eq!(h["effectiveLevel"], 26);
    assert_eq!(h["count"], 1);
    let bite = &h["parts"][0];
    assert_eq!(bite["hitRange"], json!([646.0, 1201.0]));
    assert_eq!(bite["dpsKind"], "perMinionAction");
    assert_eq!(bite["rateKind"], "actionsPerSecond");
    assert!((bite["dps"].as_f64().unwrap() - 1444.82).abs() < 0.01);
    let self_cast = skills
        .iter()
        .find(|r| r["skill"] == "Entangle" && r["actor"] == "player")
        .unwrap();
    assert_eq!(self_cast["parts"][0]["dpsKind"], "tooltip");
    assert!((self_cast["parts"][0]["dps"].as_f64().unwrap() - 25195.15).abs() < 0.01);
    assert!(self_cast["parts"][1]["dps"].is_null());
    let magus = skills
        .iter()
        .filter(|r| r["actor"] == "demonMagus")
        .collect::<Vec<_>>();
    assert_eq!(magus.len(), 3);
    assert!(magus.iter().all(|r| {
        r["parts"]
            .as_array()
            .unwrap()
            .iter()
            .all(|p| p["dps"].is_null() && p["rate"].is_null())
    }));
    assert!(
        v["withoutModeledDamage"]
            .as_array()
            .unwrap()
            .contains(&json!("Vulnerability"))
    );
    let r = c.call(4, "planned_calculations", json!({"section":"recovery"}));
    assert_eq!(
        r["result"]["structuredContent"]["values"]["spiritReserved"],
        json!(147.0)
    );
}

#[test]
fn malformed_and_oversize_frames_are_bounded() {
    let mut c = Client::launch(false);
    c.raw(b"{\n");
    assert_eq!(c.read()["error"]["code"], -32700);
    c.raw(b"{}\n[]\n");
    for _ in 0..2 {
        assert_eq!(c.read()["error"]["code"], -32600);
    }
    assert_eq!(
        c.initialize("2025-06-18")["result"]["protocolVersion"],
        "2025-06-18"
    );
    c.ready();
    assert_eq!(
        c.rpc(2, "server/discover", json!({}))["error"]["code"],
        -32601
    );
    assert_eq!(
        c.call(3, "catalog_lookup", json!({"path":"/etc/passwd"}))["error"]["code"],
        -32602
    );
    assert_eq!(
        c.call(4, "planned_profile", json!({"path":"/etc/passwd"}))["error"]["code"],
        -32602
    );
    assert_eq!(
        c.rpc(5, "tools/list", json!({"cursor":"anything"}))["error"]["code"],
        -32602
    );
    c.raw(&vec![b'a'; 16 * 1024 + 1]);
    assert_eq!(c.read()["error"]["code"], -32600);
    assert!(c.0.wait().unwrap().success());
}
#[test]
#[ignore = "uses the local project-built catalog release"]
fn catalog_backed_mcp_uses_the_native_skill_projection() {
    let mut c = Client::launch(true);
    assert!(c.initialize("2025-11-25")["result"].is_object());
    c.ready();
    let result = c.call(2, "planned_calculations", json!({"section":"skill_damage"}));
    let report = &result["result"]["structuredContent"]["values"];
    assert_eq!(report["projection"], "sharedNative", "{result}");
    let rows = report["skills"].as_array().unwrap();
    let entangle = rows
        .iter()
        .find(|row| row["skill"] == "Entangle" && row["actor"] == "player")
        .unwrap();
    assert_eq!(entangle["skillId"], "Metadata/Items/Gem/SkillGemEntangle");
    assert!((entangle["parts"][0]["dps"].as_f64().unwrap() - 25195.15).abs() < 0.01);
    let part = &entangle["parts"][0];
    let damage = part["typedDamage"].as_array().unwrap();
    assert!(damage.iter().any(|d| d["type"] == "Physical"));
    assert!(damage.iter().any(|d| d["type"] == "Cold"));
    assert!(damage.iter().all(|d| d["shareBasisPoints"].is_null()));
    for index in 0..2 {
        let total: f64 = damage
            .iter()
            .map(|d| d["hitRange"][index].as_f64().unwrap())
            .sum();
        assert_eq!(total, part["hitRange"][index].as_f64().unwrap());
    }
    assert!(entangle["parts"][1]["dps"].is_null());
    let storm = rows
        .iter()
        .find(|row| row["skill"] == "Thunderstorm" && row["actor"] == "player")
        .unwrap();
    assert_eq!(storm["parts"][0]["manaPerUse"], 45.0);
    assert!(storm["parts"][0]["dps"].is_null());
    assert_eq!(
        rows.iter()
            .filter(|row| row["actor"] == "demonMagus")
            .count(),
        3
    );
}
#[test]
#[ignore = "uses the local project-built catalog release"]
fn explicit_target_defences_leave_skill_baseline_untouched() {
    let mut c = Client::launch(true);
    assert!(c.initialize("2025-11-25")["result"].is_object());
    c.ready();
    let read = |response: Value| {
        let v = response["result"]["structuredContent"]["values"]["skills"]
            .as_array()
            .unwrap();
        v.iter()
            .find(|r| r["skill"] == "Entangle" && r["actor"] == "player")
            .unwrap()["parts"][0]
            .clone()
    };
    let baseline = read(c.call(2, "planned_calculations", json!({"section":"skill_damage"})));
    let partial = read(c.call(
        3,
        "planned_calculations",
        json!({"section":"skill_damage","target":{}}),
    ));
    assert!(partial["targetPreview"]["hitRange"].is_null(), "{partial}");
    let explicit = read(c.call(
        4,
        "planned_calculations",
        json!({"section":"skill_damage","target":{"armour":20000,"fire":0,"cold":50,"lightning":0,"chaos":0}}),
    ));
    assert_eq!(explicit["hitRange"], baseline["hitRange"]);
    assert_eq!(explicit["dps"], baseline["dps"]);
    let after = explicit["targetPreview"]["hitRange"].as_array().unwrap();
    assert!(after[0].as_f64().unwrap() < baseline["hitRange"][0].as_f64().unwrap());
    assert!(
        c.call(
            5,
            "planned_calculations",
            json!({"section":"defences","target":{"armour":0}})
        )["error"]
            .is_object()
    );
    assert!(
        c.call(
            6,
            "planned_calculations",
            json!({"section":"skill_damage","target":{"cold":101}})
        )["error"]
            .is_object()
    );
}

#[test]
#[ignore = "uses the local project-built catalog release"]
fn catalog_lookup_returns_field_specific_error_reasons() {
    let mut c = Client::launch(true);
    assert!(c.initialize("2025-11-25")["result"].is_object());
    c.ready();
    for (i, (args, reason)) in [
        (
            json!({"module":"unsupported","mode":"name", "value":"Entangle"}),
            "allowed catalog module",
        ),
        (
            json!({"module":"skills","mode":"fuzzy","value":"Entangle"}),
            "mode must be",
        ),
        (
            json!({"module":"skills","mode":"name"}),
            "value must be nonempty",
        ),
        (
            json!({"module":"skills","mode":"namePrefix","value":"En"}),
            "at least three characters",
        ),
        (
            json!({"module":"skills","mode":"name","value":"Entangle","limit":11}),
            "integer from 1 to 10",
        ),
        (
            json!({"module":"skills","mode":"name","value":"Entangle","other":true}),
            "accepts only",
        ),
    ]
    .into_iter()
    .enumerate()
    {
        let r = c.call(i as i64 + 2, "catalog_lookup", args);
        assert_eq!(r["error"]["code"], -32602, "{r}");
        assert!(
            r["error"]["message"].as_str().unwrap().contains(reason),
            "{r}"
        );
    }
}

#[test]
#[ignore = "uses the local project-built catalog release"]
fn verified_catalog_exact_and_prefix() {
    let mut c = Client::launch(true);
    assert!(c.initialize("2025-11-25")["result"].is_object());
    c.ready();
    assert_eq!(
        c.rpc(2, "tools/list", json!({}))["result"]["tools"]
            .as_array()
            .unwrap()
            .len(),
        3
    );
    let result = c.call(
        3,
        "catalog_lookup",
        json!({"module":"skills","mode":"name","value":"Entangle","limit":1}),
    );
    let details = &result["result"]["structuredContent"]["entries"][0];
    assert_eq!(details["name"], "Entangle");
    let id = details["id"].as_str().unwrap();
    let r = c.call(
        4,
        "catalog_lookup",
        json!({"module":"skills","mode":"id","value":id}),
    );
    assert_eq!(&r["result"]["structuredContent"]["entries"][0], details);
    let r = c.call(
        5,
        "catalog_lookup",
        json!({"module":"supports","mode":"namePrefix","value":"Col","limit":1}),
    );
    assert_eq!(
        r["result"]["structuredContent"]["entries"]
            .as_array()
            .unwrap()
            .len(),
        1
    );
    assert_eq!(r["result"]["structuredContent"]["truncated"], true);
    for a in [
        json!({"module":"skills","mode":"namePrefix","value":"a"}),
        json!({"module":"skills","mode":"namePrefix","value":"Col","limit":11}),
        json!({"module":"skills","mode":"name","value":"Entangle","path":"."}),
        json!({"module":"../skills","mode":"name","value":"Entangle"}),
    ] {
        assert_eq!(c.call(6, "catalog_lookup", a)["error"]["code"], -32602);
    }
    let r = c.call(
        7,
        "catalog_lookup",
        json!({"module":"skills","mode":"namePrefix","value":"%%%"}),
    );
    assert!(
        r["result"]["structuredContent"]["entries"]
            .as_array()
            .unwrap()
            .is_empty()
    );
}
