//! Verified coverage of the packaged seed, distinct from full game coverage.
use super::{Module, Result, read_only};
use std::path::Path;

pub struct Row {
    pub domain: &'static str,
    pub records: i64,
    pub art_bindings: Option<i64>,
}

pub fn baseline(release: &Path) -> Result<Vec<Row>> {
    super::verify(release)?;
    let mut rows = Vec::new();
    for module in Module::ALL {
        let c = read_only(&release.join(module.file()))?;
        let (records, art_bindings) = c.query_row(
            "SELECT count(*), coalesce(sum(coalesce(json_extract(detail_json,'$.art') LIKE 'assets/%',0)),0) FROM entries",
            [], |r| Ok::<(i64,i64),_>((r.get(0)?,r.get(1)?)),
        )?;
        let art_scope = matches!(
            module,
            Module::Bases | Module::Uniques | Module::Skills | Module::Supports | Module::Augments
        );
        rows.push(Row {
            domain: module.label(),
            records,
            art_bindings: art_scope.then_some(art_bindings),
        });
    }
    for (file, table, domain) in [
        ("tree-graph.sqlite", "nodes", "Passive tree nodes"),
        ("tree-graph.sqlite", "edges", "Passive tree edges"),
        ("tree-graph.sqlite", "groups", "Passive tree groups"),
        ("tree-graph.sqlite", "class_index", "Class identities"),
        ("item-pools.sqlite", "base_pool", "Base-to-pool links"),
        ("item-pools.sqlite", "pool_mods", "Affix pool rows"),
    ] {
        let c = read_only(&release.join(file))?;
        let records = c.query_row(&format!("SELECT count(*) FROM {table}"), [], |r| r.get(0))?;
        rows.push(Row {
            domain,
            records,
            art_bindings: None,
        });
    }
    Ok(rows)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn coverage_preserves_missing_unique_art_bindings() {
        let summary = baseline(&crate::default_release()).unwrap();
        let unique = summary.iter().find(|r| r.domain == "Uniques").unwrap();
        assert_eq!((unique.records, unique.art_bindings), (517, Some(514)));
        for (domain, expected) in [
            ("Passive tree nodes", 5593),
            ("Passive tree edges", 6610),
            ("Passive tree groups", 2046),
            ("Class identities", 12),
        ] {
            let row = summary.iter().find(|r| r.domain == domain).unwrap();
            assert_eq!(row.records, expected, "{domain}");
        }
    }
}
