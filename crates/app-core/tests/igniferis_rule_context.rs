//! Test only: verify independently retained data selects an exact rule for
//! an identical item; this is not a registry of archived executable engines.
use app_core::saved_calculation::{Calculation, calculate_build};
use builds::{
    Store,
    drafts::{Catalog, Workspace},
    rule_provenance::{KnownRules, Record, read_record},
};
use calc::{draft_sheet::IGNIFERIS_ID, skill_system::ActiveWeaponSet};
use loadout::Slot;
use serde_json::{Value, json};
use std::path::PathBuf;

struct FixtureContext {
    release: PathBuf,
    known: KnownRules,
}

// This bytestring identifies only the source path exercised in this test.
// It does not cover all calculator dependencies or prove an archived engine.
fn fixture_artifact() -> Vec<u8> {
    [
        include_bytes!("../../calc/src/draft_sheet.rs").as_slice(),
        include_bytes!("../../builds/src/drafts.rs").as_slice(),
        include_bytes!("../src/saved_calculation.rs").as_slice(),
    ]
    .into_iter()
    .flat_map(|source| {
        (source.len() as u64)
            .to_be_bytes()
            .into_iter()
            .chain(source.iter().copied())
    })
    .collect()
}

fn context(release: PathBuf, expected_id: &str, artifact: &[u8]) -> FixtureContext {
    let verified = catalog::verify_rule_catalog(&release).unwrap();
    assert_eq!(verified.snapshot(), expected_id);
    let known = KnownRules::from_engine_rules(verified, artifact).unwrap();
    FixtureContext { release, known }
}

fn evaluate(
    available: &[&FixtureContext],
    requested: Option<&Value>,
    store: &Store,
    id: i64,
    calls: &mut usize,
) -> Result<String, Box<dyn std::error::Error>> {
    let requested = requested.ok_or("Historical rules unrecorded")?;
    let selected = available
        .iter()
        .find(|ctx| {
            matches!(
                read_record(Some(requested), Some(&ctx.known)),
                Ok(Record::Exact(_))
            )
        })
        .ok_or("Exact historical rules unavailable")?;
    *calls += 1;
    let Calculation::Workspace(result) =
        calculate_build(store, &selected.release, id, ActiveWeaponSet::I)?
    else {
        return Err("Workspace is unavailable under the selected verified rules".into());
    };
    let effect = result
        .sheet
        .periodic_life_recovery
        .ok_or("No verified equipped effect")?;
    Ok(effect.exact_line())
}

fn supplied(var: &str) -> PathBuf {
    std::env::var_os(var)
        .map(PathBuf::from)
        .unwrap_or_else(|| panic!("provide {var}"))
}

#[test]
#[ignore = "requires explicit previously verified catalog v2 and v3 paths"]
fn same_saved_igniferis_uses_exact_isolated_catalogs_only() {
    let artifact = fixture_artifact();
    let baseline = context(catalog::default_release(), catalog::DATASET, &artifact);
    let v2 = context(
        supplied("EXILE_LOOM_QA_PATCH_V2"),
        catalog::PATCH_100C_SNAPSHOT,
        &artifact,
    );
    let v3 = context(
        supplied("EXILE_LOOM_QA_PATCH_V3"),
        catalog::PATCH_100C_V3_SNAPSHOT,
        &artifact,
    );
    let store = Store::memory().unwrap();
    let build = store
        .create("Historical Igniferis test", "Witch", "Infernalist", false)
        .unwrap();
    let mut input = Workspace::default();
    input
        .equip_base(
            Slot::Amulet,
            Some(IGNIFERIS_ID),
            &Catalog::new(&baseline.release),
        )
        .unwrap();
    assert_eq!(
        store
            .save_workspace(build.id, 0, &input, &baseline.release)
            .unwrap(),
        1
    );
    let before = store.export_backup(build.id).unwrap();
    let active = store.active().unwrap();
    let paths = [&v2, &v3, &baseline];
    let mut calls = 0;
    for (context, tenths) in [(&v3, 5), (&baseline, 2), (&v2, 5), (&baseline, 2)] {
        let line = evaluate(
            &paths,
            Some(&context.known.to_json()),
            &store,
            build.id,
            &mut calls,
        )
        .unwrap();
        assert_eq!(
            line,
            format!(
                "Every 4 seconds, Recover 4 Life for every 0.{tenths} Life Recovery per second from Regeneration"
            )
        );
        assert_eq!(store.export_backup(build.id).unwrap(), before);
        assert_eq!(store.active().unwrap(), active);
        println!("{}: {line}", context.known.to_json()["catalog_snapshot"]);
    }
    assert_eq!(calls, 4);
    let baseline_identity = baseline.known.to_json();
    let mut mismatched = baseline_identity.clone();
    mismatched["engine_rules_sha256"] = json!("f".repeat(64));
    let mut mixed = baseline_identity.clone();
    mixed["catalog_module_rows_sha256"] = v3.known.to_json()["catalog_module_rows_sha256"].clone();
    assert!(evaluate(&paths, None, &store, build.id, &mut calls).is_err());
    assert!(evaluate(&paths, Some(&Value::Null), &store, build.id, &mut calls).is_err());
    assert!(evaluate(&paths, Some(&mismatched), &store, build.id, &mut calls).is_err());
    assert!(evaluate(&paths, Some(&mixed), &store, build.id, &mut calls).is_err());
    assert!(
        evaluate(
            &[&v3],
            Some(&baseline_identity),
            &store,
            build.id,
            &mut calls
        )
        .is_err()
    );
    assert_eq!(calls, 4, "unresolved requests must not invoke calculator");
    println!(
        "Missing/null, mixed data, wrong engine and unavailable exact context dispatched no calculation."
    );
}
