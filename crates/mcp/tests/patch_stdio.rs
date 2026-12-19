use serde_json::{Value, json};
use std::io::{BufRead, BufReader, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdin, ChildStdout, Command, Stdio};

struct Client(Child, ChildStdin, BufReader<ChildStdout>);
impl Client {
    fn launch(release: Option<&Path>, baseline: Option<&Path>) -> Self {
        let mut command = Command::new(env!("CARGO_BIN_EXE_demon-planner-mcp"));
        if let Some(release) = release {
            command.arg("--release").arg(release);
        }
        if let Some(baseline) = baseline {
            command.arg("--patch-baseline").arg(baseline);
        }
        let mut child = command
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .unwrap();
        let writer = child.stdin.take().unwrap();
        let reader = BufReader::new(child.stdout.take().unwrap());
        let mut this = Self(child, writer, reader);
        let init = this.rpc(
            1,
            "initialize",
            json!({
                "protocolVersion":"2025-11-25","capabilities":{},
                "clientInfo":{"name":"readonly-wire-test","version":"1"}
            }),
        );
        assert!(init["result"].is_object(), "{init:?}");
        writeln!(
            this.1,
            "{}",
            json!({"jsonrpc":"2.0","method":"notifications/initialized"})
        )
        .unwrap();
        this
    }

    fn rpc(&mut self, id: u64, method: &str, params: Value) -> Value {
        writeln!(
            self.1,
            "{}",
            json!({"jsonrpc":"2.0","id":id,"method":method,"params":params})
        )
        .unwrap();
        let mut line = String::new();
        assert_ne!(self.2.read_line(&mut line).unwrap(), 0);
        let response: Value = serde_json::from_str(&line).unwrap();
        assert_eq!(response["id"], id);
        response
    }

    fn tool(&mut self, id: u64, name: &str, args: Value) -> Value {
        self.rpc(id, "tools/call", json!({"name":name,"arguments":args}))
    }
}
impl Drop for Client {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

fn patch_request() -> Value {
    json!({"from_snapshot":catalog::DATASET,"to_snapshot":catalog::PATCH_100C_SNAPSHOT})
}
fn structured(response: Value) -> Value {
    assert!(
        response["result"]["structuredContent"].is_object(),
        "{response:?}"
    );
    response["result"]["structuredContent"].clone()
}

#[test]
fn patch_diff_is_not_exposed_without_operator_inputs() {
    let mut client = Client::launch(None, None);
    let list = client.rpc(2, "tools/list", json!({}));
    assert!(!list.to_string().contains("get_patch_diff"));
    assert!(!list.to_string().contains("simulate_filter"));
    let disabled = client.tool(3, "get_patch_diff", patch_request());
    assert_eq!(disabled["error"]["code"], -32602);
    let invalid_cli = Command::new(env!("CARGO_BIN_EXE_demon-planner-mcp"))
        .args(["--patch-baseline", "/not-granted"])
        .output()
        .unwrap();
    assert!(!invalid_cli.status.success());
    assert!(invalid_cli.stdout.is_empty());
}

struct Fixture(PathBuf);
impl Fixture {
    fn new() -> Self {
        let root = std::env::temp_dir().join(format!(
            "exile-mcp-patch-diff-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        std::fs::create_dir(&root).unwrap();
        Self(root)
    }
}
impl Drop for Fixture {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

#[test]
#[ignore = "uses the project-built catalog; installs into a disposable fixture only"]
fn verified_patch_diff_compares_only_the_operator_supplied_exact_pair() {
    use catalog::candidate::{PatchRow, RuneAvailability, install_supported_100c};
    let fixture = Fixture::new();
    let base = catalog::default_release();
    let mut edits = Vec::new();
    for (suffix, before, after) in [
        ("Weapon", "Crimson Copper", "Sanguar Resin"),
        ("Armour", "Crimson Leather", "Sanguar Thread"),
        ("Jewellery", "Crimson Silver", "Sanguar Oil"),
    ] {
        edits.push(PatchRow::BaseName {
            id: format!("Metadata/Items/Currency/ConquerorsReforge{suffix}ModTier"),
            before: before.into(),
            after: after.into(),
        });
    }
    edits.push(PatchRow::UniqueTemplateLine {
        id:"unique:140".into(),
        before:"Every 4 seconds, Recover 4 Life for every 0.2 Life Recovery per second from Regeneration".into(),
        after:"Every 4 seconds, Recover 4 Life for every 0.5 Life Recovery per second from Regeneration".into(),
    });
    for (id, name, effect) in [
        (
            "RuneAccuracy",
            "Vision Rune",
            RuneAvailability::NoLongerObtainable,
        ),
        (
            "RuneAccuracyLesser",
            "Lesser Vision Rune",
            RuneAvailability::NoLongerObtainable,
        ),
        (
            "RuneAccuracyGreater",
            "Greater Vision Rune",
            RuneAvailability::NoLongerObtainable,
        ),
        (
            "RuneAccuracyPerfect",
            "Perfect Vision Rune",
            RuneAvailability::NoLongerObtainable,
        ),
        (
            "RuneOlrothsLegacyKingsguard",
            "Legacy of Kingsguard",
            RuneAvailability::DisabledForNew,
        ),
    ] {
        edits.push(PatchRow::RuneAvailability {
            id: format!("Metadata/Items/SoulCores/{id}"),
            name: name.into(),
            effect,
        });
    }
    let (active, _) = install_supported_100c(
        &base,
        &fixture.0,
        &json!({"fixture":"pinned patch-diff wire test","replay_sha256":"1111111111111111111111111111111111111111111111111111111111111111"}),
        &edits,
    )
    .unwrap();
    let original = std::fs::read(active.join("manifest.json")).unwrap();
    let file_names = |p: &Path| {
        std::fs::read_dir(p)
            .unwrap()
            .map(|entry| entry.unwrap().file_name())
            .collect::<std::collections::BTreeSet<_>>()
    };
    let files_before = file_names(&active);
    {
        let mut c = Client::launch(Some(&active), Some(&base));
        let list = c.rpc(2, "tools/list", json!({}));
        let t = list["result"]["tools"]
            .as_array()
            .unwrap()
            .iter()
            .find(|t| t["name"] == "get_patch_diff")
            .unwrap();
        assert_eq!(t["annotations"]["readOnlyHint"], true);
        let unknown_field = c.tool(5, "get_patch_diff", json!({
            "from_snapshot":catalog::DATASET, "to_snapshot":catalog::PATCH_100C_SNAPSHOT, "extra":true
        }));
        assert_eq!(unknown_field["error"]["code"], -32602);
        let exact = structured(c.tool(3, "get_patch_diff", patch_request()));
        assert_eq!(exact["status"], "available", "{exact:?}");
        assert_eq!(exact["toSnapshot"], catalog::PATCH_100C_SNAPSHOT);
        let tables = exact["tables"].as_array().unwrap();
        let counts = tables
            .iter()
            .filter_map(|row| row["changed"].as_u64())
            .sum::<u64>();
        assert_eq!(counts, 9);
        let bases = tables
            .iter()
            .find(|row| row["module"] == "base-items.sqlite")
            .unwrap();
        assert_eq!(bases["changed"], 3);
        assert!(
            bases["changedExamples"]
                .to_string()
                .contains("ConquerorsReforgeWeaponModTier")
        );
        let wrong = structured(c.tool(
            4,
            "get_patch_diff",
            json!({
                "from_snapshot":catalog::DATASET,"to_snapshot":catalog::PATCH_100C_V3_SNAPSHOT
            }),
        ));
        assert_eq!(wrong["reason"]["code"], "exact_patch_pair_unavailable");
    }
    assert_eq!(
        std::fs::read(active.join("manifest.json")).unwrap(),
        original
    );
    assert_eq!(file_names(&active), files_before);
    catalog::verify_supported_100c(&active).unwrap();
    catalog::verify_base(&base).unwrap();
}
