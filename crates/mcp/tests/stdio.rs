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
fn duplicate_json_rpc_fields_are_refused_without_mutating_session() {
    let mut c = Client::launch(false);
    c.raw(b"{\"jsonrpc\":\"2.0\",\"id\":1,\"method\":\"not-initialize\",\"method\":\"initialize\",\"params\":{\"protocolVersion\":\"2025-11-25\",\"capabilities\":{},\"clientInfo\":{\"name\":\"ambiguous\",\"version\":\"1\"}}}\n");
    assert_eq!(c.read()["error"]["code"], -32700);
    assert!(c.initialize("2025-11-25")["result"].is_object());
    c.ready();
    c.raw(b"{\"jsonrpc\":\"2.0\",\"id\":3,\"method\":\"tools/call\",\"params\":{\"name\":\"planned_calculations\",\"arguments\":{\"section\":\"entangle\",\"section\":\"requirements\"}}}\n");
    assert_eq!(c.read()["error"]["code"], -32700);
    assert!(c.rpc(4, "tools/list", json!({}))["result"].is_object());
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
    let listed = c.rpc(2, "tools/list", json!({}));
    assert!(
        listed["result"]["tools"]
            .as_array()
            .unwrap()
            .iter()
            .any(|t| t["name"] == "catalog_lookup")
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

#[test]
#[ignore = "uses the local project-built catalog release"]
fn native_crafting_tools_check_all_ordinary_branches_and_replay() {
    fn result(v: Value) -> Value {
        assert!(
            v["error"].is_null() && v["result"]["isError"].is_null(),
            "{v}"
        );
        let out = v["result"]["structuredContent"].clone();
        assert_eq!(out["verified_server_odds"], false);
        out
    }
    fn refused(v: Value, why: &str) {
        assert_eq!(v["result"]["isError"], true, "{v}");
        assert!(
            v["result"]["content"][0]["text"]
                .as_str()
                .unwrap()
                .contains(why),
            "{v}"
        );
    }
    let base = "Metadata/Items/Weapons/OneHandWeapons/Wands/FourWand2";
    let level = 84;
    let cast_speed = json!({"id":"mod:IncreasedCastSpeed6","rolls":[27]});
    let spell_damage = json!({"id":"mod:MoreSpellDamageOnWeapon8","rolls":[57]});
    let mut c = Client::launch(true);
    assert!(c.initialize("2025-11-25")["result"].is_object());
    c.ready();
    let listed = c.rpc(2, "tools/list", json!({}));
    for n in [
        "craft_base_pool",
        "craft_prepare_item",
        "craft_preview",
        "craft_choose",
        "craft_replay",
        "craft_hazard",
    ] {
        let t = listed["result"]["tools"]
            .as_array()
            .unwrap()
            .iter()
            .find(|t| t["name"] == n)
            .unwrap();
        assert_eq!(t["annotations"]["readOnlyHint"], true);
    }
    refused(
        c.call(
            3,
            "craft_base_pool",
            json!({"base_id":base,"item_level":level,"path":"/tmp/forbidden"}),
        ),
        "Unexpected",
    );
    refused(
        c.call(
            4,
            "craft_base_pool",
            json!({"base_id":base,"item_level":level,"limit":1000}),
        ),
        "pagination",
    );
    let begun = result(c.call(
        5,
        "craft_base_pool",
        json!({"base_id":base,"item_level":level,"side":"prefix","limit":1}),
    ));
    assert_eq!(begun["context"]["native_pool"], "519");
    assert_eq!(begun["affixes"]["rows"][0]["side"], "prefix");
    assert_eq!(begun["affixes"]["next_offset"], 1);
    let begun2 = result(c.call(
        6,
        "craft_base_pool",
        json!({"base_id":base,"item_level":level,"side":"prefix","limit":1,"offset":1}),
    ));
    assert_ne!(
        begun["affixes"]["rows"][0]["id"],
        begun2["affixes"]["rows"][0]["id"]
    );
    let search = result(c.call(
        60,
        "craft_base_pool",
        json!({"base_id":base,"item_level":level,
        "side":"suffix","query":"IncreasedCastSpeed6"}),
    ));
    assert_eq!(search["affixes"]["total"], 1);
    assert_eq!(search["affixes"]["rows"][0]["id"], cast_speed["id"]);
    let normal = begun["item"].clone();
    assert_eq!(normal["item"]["rarity"], "normal");
    let initial_preview = result(c.call(
        7,
        "craft_preview",
        json!({"item":normal,"operation":"transmutation","limit":2}),
    ));
    assert_eq!(initial_preview["result_rarity"], "magic");
    assert_eq!(
        initial_preview["candidates"]["rows"]
            .as_array()
            .unwrap()
            .len(),
        2
    );
    refused(c.call(8,"craft_choose",json!({"item":normal,"operation":"transmutation","add":{"id":"mod:IncreasedCastSpeed6","rolls":[9999]}})),"outside");
    let magic = result(c.call(
        9,
        "craft_choose",
        json!({"item":normal,"operation":"transmutation","add":cast_speed}),
    ));
    assert_eq!(magic["item"]["item"]["explicits"], json!([cast_speed]));
    assert_eq!(magic["verified_rolls"][0]["id"], cast_speed["id"]);
    assert_eq!(magic["verified_rolls"][0]["stats"][0][1], 27);
    refused(
        c.call(
            61,
            "craft_choose",
            json!({"item":normal,"operation":"transmutation","add":cast_speed,
        "previous_recipe":magic["recipe"]}),
        ),
        "differs from current scratch",
    );

    let aug = result(c.call(10,"craft_choose",json!({"item":magic["item"],"operation":"augmentation","add":spell_damage,"previous_recipe":magic["recipe"]})));
    assert_eq!(aug["item"]["item"]["rarity"], "magic");
    assert_eq!(
        aug["item"]["item"]["explicits"],
        json!([cast_speed, spell_damage])
    );
    refused(
        c.call(
            11,
            "craft_choose",
            json!({"item":aug["item"],"operation":"regal","add":spell_damage}),
        ),
        "not eligible",
    );
    let pick = |p: &Value| {
        p["candidates"]["rows"].as_array().unwrap().iter().find(|r|r["can_choose_exact"]==true)
          .map(|r|json!({"id":r["id"],"rolls":r["roll_bounds"].as_array().unwrap().iter().map(|b|b["max"].clone()).collect::<Vec<_>>()}))
    };
    let choose_at = |c: &mut Client, mut rpc_id, item: &Value, op: &str, remove: Option<&Value>| {
        let mut offset = 0;
        loop {
            let mut args = json!({"item":item,"operation":op,"offset":offset,"limit":20});
            if let Some(remove) = remove {
                args["remove_id"] = remove.clone();
            }
            let p = result(c.call(rpc_id, "craft_preview", args));
            if let Some(a) = pick(&p) {
                return a;
            }
            offset = p["candidates"]["next_offset"]
                .as_u64()
                .expect("verified eligible row");
            rpc_id += 1;
        }
    };
    let regal_add = choose_at(&mut c, 20, &aug["item"], "regal", None);
    let regal = result(c.call(30,"craft_choose",json!({"item":aug["item"],"operation":"regal","add":regal_add,"previous_recipe":aug["recipe"]})));
    assert_eq!(regal["item"]["item"]["rarity"], "rare");
    let exalt_add = choose_at(&mut c, 31, &regal["item"], "exalted", None);
    let exalt = result(c.call(40,"craft_choose",json!({"item":regal["item"],"operation":"exalted","add":exalt_add,"previous_recipe":regal["recipe"]})));
    assert_eq!(
        exalt["item"]["item"]["explicits"].as_array().unwrap().len(),
        4
    );
    let removals = result(c.call(
        41,
        "craft_preview",
        json!({"item":exalt["item"],"operation":"chaos"}),
    ));
    assert_eq!(removals["removals"].as_array().unwrap().len(), 4);
    let chaos_add = choose_at(&mut c, 42, &exalt["item"], "chaos", Some(&cast_speed["id"]));
    let chaos = result(c.call(50,"craft_choose",json!({"item":exalt["item"],"operation":"chaos","remove_id":cast_speed["id"],"add":chaos_add,"previous_recipe":exalt["recipe"]})));
    assert_eq!(
        chaos["item"]["item"]["explicits"].as_array().unwrap().len(),
        4
    );
    let annul = result(c.call(51,"craft_choose",json!({"item":chaos["item"],"operation":"annulment","remove_id":chaos_add["id"],"previous_recipe":chaos["recipe"]})));
    let replayed = result(c.call(52, "craft_replay", json!({"recipe":annul["recipe"]})));
    assert_eq!(replayed["steps"], 6);
    assert_eq!(replayed["currency_counts"].as_object().unwrap().len(), 6);
    assert_eq!(replayed["item"], annul["item"]);
    assert_eq!(replayed["applied_to_build"], false);
    let native =
        crafting::workbench::recipe::validate(&annul["recipe"], &catalog::default_release())
            .unwrap();
    assert_eq!(native.frames.len(), 7);
    let mut forged = annul["recipe"].clone();
    forged["result"] = magic["item"].clone();
    refused(
        c.call(53, "craft_replay", json!({"recipe":forged})),
        "final item",
    );
    // Omen is derived only from a single affix on that side. The client cannot
    // submit an alternative removal or misreport the sole-active scenario.
    let omen = result(c.call(54,"craft_choose",json!({"item":aug["item"],"operation":"annulment","active_omen":"sinistral_annulment","previous_recipe":aug["recipe"]})));
    assert_eq!(omen["recipe"]["schema"], 2);
    assert_eq!(omen["item"]["item"]["explicits"], json!([cast_speed]));
    assert_eq!(
        omen["currency_counts"]["Metadata/Items/Currency/OmenOnAnnulRemovePrefixes"],
        1
    );
    refused(c.call(55,"craft_choose",json!({"item":omen["item"],"operation":"annulment","active_omen":"sinistral_annulment"})),"found 0");
    let rec = result(c.call(56,"craft_hazard",json!({"item":normal,"hazard":"vaal","corrupted":false,"mirrored":false,"special_or_unknown_state":false})));
    assert_eq!(rec["status"], "reference_only");
    let rec = result(c.call(57,"craft_hazard",json!({"item":magic["item"],"hazard":"chance","corrupted":false,"mirrored":false,"special_or_unknown_state":false})));
    assert_eq!(rec["status"], "blocked");
    let rec = result(c.call(58,"craft_hazard",json!({"item":normal,"hazard":"architect","corrupted":true,"mirrored":false,"special_or_unknown_state":false})));
    assert_eq!(rec["status"], "unverified");
    let chance = json!({"item":normal,"hazard":"chance","corrupted":false,"mirrored":false,"special_or_unknown_state":false,"active_omen":"none","select_outcome":"destroyed"});
    let terminal = result(c.call(62, "craft_hazard", chance.clone()));
    assert_eq!(terminal["status"], "unverified");
    assert_eq!(
        terminal["selected_preview"]["status"],
        "conditional_terminal_consequence"
    );
    assert_eq!(terminal["selected_preview"]["item_survives"], false);
    assert_eq!(terminal["selected_preview"]["item"], Value::Null);
    assert_eq!(terminal["selected_preview"]["recipe"], Value::Null);
    assert_eq!(terminal["selected_preview"]["applied_to_build"], false);
    assert_eq!(terminal["server_target_eligibility"], Value::Null);
    assert_eq!(terminal["verified_server_odds"], false);
    let mut protected = chance.clone();
    protected["active_omen"] = json!("chance_protection");
    refused(
        c.call(63, "craft_hazard", protected.clone()),
        "no-active-Omen",
    );
    protected.as_object_mut().unwrap().remove("select_outcome");
    let protected = result(c.call(64, "craft_hazard", protected));
    assert_eq!(
        protected["protection_source"]["id"],
        "Metadata/Items/Currency/OmenOnChanceNotDestroy"
    );
    assert!(
        protected["conditional_outcomes"]
            .as_array()
            .unwrap()
            .iter()
            .all(|row| row["id"] != "destroyed")
    );
    assert!(
        protected["conditional_outcomes"]
            .as_array()
            .unwrap()
            .iter()
            .any(|row| row["id"] == "destruction_prevented")
    );
    let mut bad = chance.clone();
    bad["mirrored"] = json!(true);
    refused(c.call(65, "craft_hazard", bad), "No reviewed destruction");
    let mut bad = chance.clone();
    bad["hazard"] = json!("vaal");
    refused(c.call(66, "craft_hazard", bad), "No reviewed destruction");
    let mut architect = chance.clone();
    architect["hazard"] = json!("architect");
    architect["corrupted"] = json!(true);
    let terminal = result(c.call(67, "craft_hazard", architect));
    assert_eq!(terminal["selected_preview"]["item_survives"], false);
    let mut unspecified = chance;
    unspecified.as_object_mut().unwrap().remove("active_omen");
    refused(c.call(68, "craft_hazard", unspecified), "no-active-Omen");
}

#[test]
#[ignore = "uses the local project-built catalog release"]
fn native_crafting_prepare_exact_planned_item_without_currency_claim() {
    let mut c = Client::launch(true);
    assert!(c.initialize("2025-11-25")["result"].is_object());
    c.ready();
    let base = "Metadata/Items/Weapons/OneHandWeapons/Wands/FourWand2";
    let p = json!({"base_id":base,"item_level":84,"rarity":"rare","explicits":[
        {"id":"mod:IncreasedCastSpeed6","rolls":[27]},{"id":"mod:MoreSpellDamageOnWeapon8","rolls":[57]}
    ]});
    let v = c.call(2, "craft_prepare_item", p.clone());
    let out = &v["result"]["structuredContent"];
    assert_eq!(out["status"], "checked_planned_item");
    assert_eq!(out["recipe"], Value::Null);
    assert_eq!(out["applied_to_build"], false);
    assert_eq!(out["verified_server_odds"], false);
    assert_eq!(out["verified_rolls"].as_array().unwrap().len(), 2);
    let native = crafting::workbench::portable::validate(&out["item"], &catalog::default_release())
        .unwrap()
        .0;
    assert_eq!(native.explicits.len(), 2);
    let mut forged = p.clone();
    forged["item_level"] = json!(79);
    let v = c.call(3, "craft_prepare_item", forged);
    assert_eq!(v["result"]["isError"], true);
    let mut duplicate = p;
    duplicate["explicits"][1] = duplicate["explicits"][0].clone();
    assert_eq!(
        c.call(4, "craft_prepare_item", duplicate)["result"]["isError"],
        true
    );
}

#[test]
#[ignore = "uses the local project-built catalog release"]
fn catalog_backed_conditions_pages_reconstruct_native_report() {
    let release = catalog::default_release();
    let model = builds::Build::original().model(calc::planned());
    let native = app_core::condition_report::snapshot(&model, &release).unwrap();
    // Compare the exact serialized native projection after the same
    // serde_json wire roundtrip, rather than comparing parser-dependent
    // in-memory floating point representations before serialization.
    let wire_native: Value = serde_json::from_str(&native.json().to_string()).unwrap();
    let mut header = wire_native;
    let exact = header.as_object_mut().unwrap().remove("groups").unwrap();
    let exact = exact.as_array().unwrap().clone();
    assert!(
        exact.len() > 5,
        "fixture should require at least two default pages"
    );
    let mut c = Client::launch(true);
    assert!(c.initialize("2025-11-25")["result"].is_object());
    c.ready();
    // Verify a default call also succeeds and explains how to continue.
    let first = c.call(2, "planned_calculations", json!({"section":"conditions"}));
    let first = &first["result"]["structuredContent"]["values"];
    assert_eq!(first["group_page"]["offset"], 0);
    assert_eq!(first["groups"].as_array().unwrap().len(), 5);
    assert_eq!(first["group_page"]["next_offset"], 5);
    // Request a deliberately large row limit. Byte bounds can shorten the
    // requested page, but the next offset must make every exact row reachable.
    let mut offset = 0;
    let mut id = 3;
    let mut reconstructed = Vec::new();
    loop {
        let wire = c.call(
            id,
            "planned_calculations",
            json!({"section":"conditions","offset":offset,"limit":20}),
        );
        id += 1;
        assert!(wire.to_string().len() < 128 * 1024, "{wire}");
        let mut page = wire["result"]["structuredContent"]["values"].clone();
        assert_eq!(page["group_page"]["total"], exact.len());
        assert_eq!(page["group_page"]["offset"], offset);
        let info = page.as_object_mut().unwrap().remove("group_page").unwrap();
        let rows = page.as_object_mut().unwrap().remove("groups").unwrap();
        assert_eq!(page, header, "global header or provenance was dropped");
        let slice = rows.as_array().unwrap();
        assert!(!slice.is_empty());
        reconstructed.extend(slice.iter().cloned());
        if let Some(next) = info["next_offset"].as_u64() {
            assert_eq!(next as usize, offset + slice.len());
            offset = next as usize;
        } else {
            break;
        }
    }
    assert_eq!(reconstructed, exact);
    let beyond = c.call(
        id,
        "planned_calculations",
        json!({"section":"conditions","offset":exact.len()}),
    );
    let v = &beyond["result"]["structuredContent"]["values"];
    assert_eq!(v["groups"], json!([]));
    assert!(v["group_page"]["next_offset"].is_null());
    for bad in [
        json!({"section":"conditions","offset":-1}),
        json!({"section":"conditions","offset":100001}),
        json!({"section":"conditions","limit":0}),
        json!({"section":"conditions","limit":21}),
        json!({"section":"recovery","limit":2}),
    ] {
        id += 1;
        assert_eq!(
            c.call(id, "planned_calculations", bad)["error"]["code"],
            -32602
        );
    }
}
