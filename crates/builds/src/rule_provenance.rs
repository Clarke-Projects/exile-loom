//! Draft rule-record codec. This does not select a calculator or write backups.
use crate::Result;
use catalog::VerifiedRuleCatalog;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct KnownRules {
    catalog: VerifiedRuleCatalog,
    engine: String,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum Record {
    /// Historical backup omitted the exact rule identity. Do not infer it.
    Unrecorded,
    /// An exact context was supplied and matches every recorded component.
    Exact(KnownRules),
}

impl KnownRules {
    /// Identify exact rule artifact bytes obtained from the trusted application
    /// registry, never an imported record, version string or build label.
    pub fn from_engine_rules(catalog: VerifiedRuleCatalog, artifact: &[u8]) -> Result<Self> {
        if artifact.is_empty() {
            return Err("Missing exact engine-rule artifact.".into());
        }
        let mut digest = Sha256::new();
        digest.update(b"exile-loom-engine-rule-artifact-v1\0");
        digest.update(artifact);
        Ok(Self {
            catalog,
            engine: format!("{:x}", digest.finalize()),
        })
    }

    pub fn to_json(&self) -> Value {
        json!({
            "schema": 1,
            "catalog_snapshot": self.catalog.snapshot(),
            "catalog_module_rows_sha256": self.catalog.module_rows_sha256(),
            "passive_tree_rows_sha256": self.catalog.tree_rows_sha256(),
            "engine_rules_sha256": self.engine,
        })
    }
}

/// Validate application-authored metadata only against a known exact context.
/// None is absence, not permission to assume what's currently installed.
pub fn read_record(metadata: Option<&Value>, known: Option<&KnownRules>) -> Result<Record> {
    let Some(metadata) = metadata else {
        return Ok(Record::Unrecorded);
    };
    if metadata.is_null() {
        return Ok(Record::Unrecorded);
    }
    let known = known.ok_or("Recorded build rules are unavailable; no matching context loaded.")?;
    if *metadata != known.to_json() {
        return Err("Recorded build rules differ from the loaded context.".into());
    }
    Ok(Record::Exact(known.clone()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn legacy_absence_or_null_never_implies_active_rules() {
        assert_eq!(read_record(None, None).unwrap(), Record::Unrecorded);
        assert_eq!(
            read_record(Some(&Value::Null), None).unwrap(),
            Record::Unrecorded
        );
        assert!(read_record(Some(&json!({"schema":1})), None).is_err());
    }

    #[test]
    fn only_a_verified_catalog_and_exact_engine_record_match() {
        let path = catalog::default_release();
        let catalog = catalog::verify_rule_catalog(&path).unwrap();
        assert_ne!(catalog.module_rows_sha256(), catalog.tree_rows_sha256());
        assert_eq!(catalog.snapshot(), catalog::DATASET);
        assert!(KnownRules::from_engine_rules(catalog.clone(), b"").is_err());
        let changed =
            KnownRules::from_engine_rules(catalog.clone(), b"rule-version-test-b").unwrap();
        let exact = KnownRules::from_engine_rules(catalog, b"rule-version-test-a").unwrap();
        assert_eq!(read_record(None, Some(&exact)).unwrap(), Record::Unrecorded);
        let value = exact.to_json();
        assert_eq!(
            read_record(Some(&value), Some(&exact)).unwrap(),
            Record::Exact(exact.clone())
        );
        assert!(read_record(Some(&value), None).is_err());
        assert!(read_record(Some(&value), Some(&changed)).is_err());
        for key in [
            "schema",
            "catalog_snapshot",
            "catalog_module_rows_sha256",
            "passive_tree_rows_sha256",
            "engine_rules_sha256",
            "unknown",
        ] {
            let mut altered = value.clone();
            altered[key] = json!("v3");
            assert!(read_record(Some(&altered), Some(&exact)).is_err(), "{key}");
        }
    }
    #[test]
    #[ignore = "requires an independently replayed and verified v3 catalog directory"]
    fn previous_catalog_record_is_rejected_after_patch() {
        let baseline = catalog::verify_rule_catalog(&catalog::default_release()).unwrap();
        let patch = std::env::var_os("EXILE_LOOM_QA_PATCH_V3").expect("explicit v3 fixture");
        let patch = catalog::verify_rule_catalog(std::path::Path::new(&patch)).unwrap();
        assert_eq!(patch.snapshot(), catalog::PATCH_100C_V3_SNAPSHOT);
        assert_eq!(baseline.tree_rows_sha256(), patch.tree_rows_sha256());
        assert_ne!(baseline.module_rows_sha256(), patch.module_rows_sha256());
        let before = KnownRules::from_engine_rules(baseline, b"same-rule-artifact").unwrap();
        let after = KnownRules::from_engine_rules(patch, b"same-rule-artifact").unwrap();
        assert_eq!(read_record(None, Some(&after)).unwrap(), Record::Unrecorded);
        assert!(read_record(Some(&before.to_json()), Some(&after)).is_err());
        assert_eq!(
            read_record(Some(&before.to_json()), Some(&before)).unwrap(),
            Record::Exact(before)
        );
    }
}
