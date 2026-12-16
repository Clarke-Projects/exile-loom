//! Permanently remove a user workspace and its local data in one writer transaction.
use super::{Build, Result, Store};
use rusqlite::{OptionalExtension, Transaction, TransactionBehavior};

#[derive(Debug)]
pub struct DeletedBuild {
    pub name: String,
    /// Replacement or the empty workspace when the deleted row was active.
    pub active_fallback: Option<Build>,
}

impl Store {
    pub fn delete(&self, id: i64) -> Result<DeletedBuild> {
        let tx = Transaction::new_unchecked(&self.db, TransactionBehavior::Immediate)?;
        let name: String = if id == 0 && self.example_visible()? {
            tx.execute("UPDATE preferences SET builtin_visible=0 WHERE id=1", [])?;
            tx.execute("DELETE FROM builtin_gem_edits WHERE singleton=0", [])?;
            Build::original().name
        } else {
            tx.query_row("SELECT name FROM builds WHERE id=?1", [id], |r| r.get(0))
                .optional()?
                .ok_or("That build is no longer available.")?
        };
        let is_active = self.active()? == id;
        // These predate foreign-key cascades. Keep this list aligned with
        // Store's migrations; the schema coverage test detects new tables.
        for table in BUILD_TABLES {
            tx.execute(&format!("DELETE FROM {table} WHERE build_id=?1"), [id])?;
        }
        tx.execute("DELETE FROM builds WHERE id=?1", [id])?;
        let active_fallback = if is_active {
            tx.execute(
                "UPDATE preferences SET active=?1 WHERE id=1",
                [self.fallback_id()?],
            )?;
            Some(self.active_build()?)
        } else {
            None
        };
        tx.commit()?;
        Ok(DeletedBuild {
            name,
            active_fallback,
        })
    }
}

const BUILD_TABLES: &[&str] = &[
    "route_drafts",
    "gear_history",
    "socket_worksheets",
    "workspace_drafts",
    "campaign_ledgers",
    "skill_history",
    "observations",
    "captured_gem_edits",
];

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::BTreeSet;

    fn scoped_tables(s: &Store) -> BTreeSet<String> {
        s.db.prepare("SELECT name FROM sqlite_schema WHERE type='table' AND EXISTS (SELECT 1 FROM pragma_table_info(sqlite_schema.name) WHERE name='build_id')")
            .unwrap()
            .query_map([], |r| r.get(0)).unwrap()
            .collect::<std::result::Result<_, _>>().unwrap()
    }

    fn seed(s: &Store, id: i64, scopes: &BTreeSet<String>) {
        for table in scopes {
            match table.as_str() {
                "gear_history" | "skill_history" | "observations" =>
                    s.db.execute(&format!("INSERT INTO {table}(build_id,payload) VALUES(?1,'{{}}')"), [id]),
                "captured_gem_edits" =>
                    s.db.execute("INSERT INTO captured_gem_edits(build_id,weapon_set,payload) VALUES(?1,'I','{}')", [id]),
                _ => s.db.execute(&format!("INSERT INTO {table}(build_id,rev,payload) VALUES(?1,1,'{{}}')"), [id]),
            }.unwrap();
        }
    }

    fn count(s: &Store, table: &str, id: i64) -> i64 {
        s.db.query_row(
            &format!("SELECT count(*) FROM {table} WHERE build_id=?1"),
            [id],
            |r| r.get(0),
        )
        .unwrap()
    }

    #[test]
    fn deleting_example_persists_across_restart_and_restores_only_clean_seed() {
        let temp =
            std::env::temp_dir().join(format!("demon-example-deletion-{}", std::process::id()));
        std::fs::create_dir(&temp).unwrap();
        let db_path = temp.join("builds.sqlite");
        {
            let s = Store::open(&db_path).unwrap();
            let scopes = scoped_tables(&s);
            seed(&s, 0, &scopes);
            s.db.execute("INSERT INTO builtin_gem_edits VALUES(0, '{}')", [])
                .unwrap();
            let kept = s.create("Kept", "Witch", "", false).unwrap();
            assert_eq!(s.delete(0).unwrap().active_fallback.unwrap().id, kept.id);
            for table in scopes {
                assert_eq!(count(&s, &table, 0), 0);
            }
            assert!(s.export_backup(0).is_err());
            assert!(s.select(0).is_err());
            assert!(s.delete(0).is_err());
            assert_eq!(s.delete(kept.id).unwrap().active_fallback.unwrap().id, -1);
        }
        {
            let s = Store::open(&db_path).unwrap();
            assert_eq!(s.active_build().unwrap().id, -1);
            assert!(s.list().unwrap().is_empty());
            assert_eq!(
                s.restore_example().unwrap().model(calc::planned()),
                Build::original().model(calc::planned())
            );
            assert_eq!(s.active().unwrap(), 0);
            assert!(s.restore_example().is_err());
        }
        std::fs::remove_dir_all(temp).unwrap();
    }

    #[test]
    fn removing_archived_and_active_builds_cleans_every_scope_and_protects_seed() {
        let s = Store::memory().unwrap();
        let other = s.create("Kept", "Witch", "", false).unwrap();
        let active = s.create("Active draft", "Witch", "", false).unwrap();
        let archived = s.create("Archived draft", "Witch", "", false).unwrap();
        s.archive(archived.id, true).unwrap();
        s.select(active.id).unwrap();
        let scopes = scoped_tables(&s);
        for id in [0, other.id, active.id, archived.id] {
            seed(&s, id, &scopes);
        }
        assert!(s.delete(999_999).is_err());
        let removed = s.delete(archived.id).unwrap();
        assert_eq!(removed.name, archived.name);
        assert!(removed.active_fallback.is_none());
        assert_eq!(s.active().unwrap(), active.id);
        let removed = s.delete(active.id).unwrap();
        assert_eq!(removed.name, active.name);
        assert_eq!(removed.active_fallback.unwrap().id, 0);
        assert_eq!(s.active().unwrap(), 0);
        for table in scopes {
            for id in [0, other.id] {
                assert_eq!(
                    count(&s, &table, id),
                    1,
                    "{table} must retain unrelated rows"
                );
            }
            for id in [active.id, archived.id] {
                assert_eq!(count(&s, &table, id), 0, "{table} contains an orphan");
            }
        }
        assert_eq!(
            s.list()
                .unwrap()
                .into_iter()
                .map(|b| b.id)
                .collect::<Vec<_>>(),
            [0, other.id]
        );
    }

    #[test]
    fn deleting_an_imported_guide_allows_importing_the_same_bytes_again() {
        let s = Store::memory().unwrap();
        let payload = serde_json::json!({
            "schema": 1, "kind": "external-reference", "source_format": "ggg-json",
            "catalog": super::super::DATASET, "tree_revision": super::super::TREE, "level": null,
            "items": [], "gems": [], "tree": [], "reference": {}
        });
        let import = || {
            s.create_reference(
                "Local guide",
                "Witch",
                "Infernalist",
                payload.clone(),
                b"exact source",
            )
            .unwrap()
        };
        let super::super::ReferenceImport::Created(first) = import() else {
            panic!("expected a new reference")
        };
        s.select(first.id).unwrap();
        assert!(first.is_reference());
        assert_eq!(s.delete(first.id).unwrap().active_fallback.unwrap().id, 0);
        let super::super::ReferenceImport::Created(second) = import() else {
            panic!("deleted references must not block importing that file again")
        };
        assert_ne!(first.id, second.id);
        assert_eq!(s.active().unwrap(), 0);
    }
    #[test]
    fn deletion_rolls_back_dependents_and_active_selection_on_error() {
        let s = Store::memory().unwrap();
        let b = s.create("Kept if failure", "Witch", "", false).unwrap();
        let scopes = scoped_tables(&s);
        seed(&s, b.id, &scopes);
        s.select(b.id).unwrap();
        s.db.execute_batch("CREATE TRIGGER test_stop_delete BEFORE DELETE ON builds BEGIN SELECT RAISE(ABORT,'test failure'); END;").unwrap();
        assert!(s.delete(b.id).is_err());
        assert_eq!(s.active().unwrap(), b.id);
        assert!(s.list().unwrap().iter().any(|row| row.id == b.id));
        for table in scopes {
            assert_eq!(count(&s, &table, b.id), 1);
        }
    }
}
