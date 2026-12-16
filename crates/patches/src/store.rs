//! Writable SQLite ledger. Canonical archives and reports are recomputed
//! from retained evidence every time; no database values become game rules.
use crate::{Archive, Decision, Hash, Note, Review, Stage, hash_hex};
use rusqlite::{Connection, params};
use std::path::{Path, PathBuf};
type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;

pub fn path() -> Option<PathBuf> {
    std::env::var_os("XDG_DATA_HOME")
        .map(PathBuf::from)
        .filter(|p| p.is_absolute())
        .or_else(|| {
            std::env::var_os("HOME")
                .map(PathBuf::from)
                .filter(|p| p.is_absolute())
                .map(|p| p.join(".local/share"))
        })
        .map(|p| p.join("demon-magus/patch-archive-v1.sqlite"))
}
pub struct Store {
    db: Connection,
}
impl Store {
    pub fn open(path: &Path) -> Result<Self> {
        std::fs::create_dir_all(path.parent().ok_or("Missing archive directory.")?)?;
        Self::from_db(Connection::open(path)?)
    }
    pub fn memory() -> Result<Self> {
        Self::from_db(Connection::open_in_memory()?)
    }
    fn from_db(db: Connection) -> Result<Self> {
        db.busy_timeout(std::time::Duration::from_secs(2))?;
        let tx = db.unchecked_transaction()?;
        let version: i64 = tx.query_row("PRAGMA user_version", [], |r| r.get(0))?;
        if version == 0 {
            let tables: i64 = tx.query_row(
                "SELECT COUNT(*) FROM sqlite_schema WHERE name NOT LIKE 'sqlite_%'",
                [],
                |r| r.get(0),
            )?;
            if tables != 0 {
                return Err("Unrecognized database; no changes made.".into());
            }
            tx.execute_batch("CREATE TABLE notes(hash TEXT PRIMARY KEY NOT NULL, content TEXT NOT NULL);
              CREATE TABLE reviews(id INTEGER PRIMARY KEY AUTOINCREMENT,hash TEXT NOT NULL UNIQUE,
                decision INTEGER NOT NULL CHECK(decision IN(0,1)),reviewer TEXT NOT NULL, rationale TEXT NOT NULL, reviewed_on TEXT NOT NULL);
              PRAGMA user_version=1;")?;
        } else if version != 1 {
            return Err("Archive version not supported. Nothing was changed.".into());
        }
        tx.commit()?;
        let result = Self { db };
        result.read()?;
        Ok(result)
    }
    fn load(db: &Connection) -> Result<Archive> {
        let mut archive = Archive::default();
        let mut all = db.prepare("SELECT hash,content FROM notes ORDER BY rowid")?;
        let mut keys = std::collections::BTreeMap::new();
        for r in all.query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)))? {
            let (id, content) = r?;
            let note = Note::parse_local(&content)?;
            let sum = note.canonical_hash();
            if hash_hex(&sum) != id {
                return Err("A stored note failed its checksum. No data has been changed.".into());
            }
            archive.stage(note)?;
            keys.insert(id, sum);
        }
        let mut q = db.prepare(
            "SELECT hash,decision,reviewer,rationale,reviewed_on FROM reviews ORDER BY id",
        )?;
        for r in q.query_map([], |r| {
            Ok((
                r.get::<_, String>(0)?,
                r.get::<_, bool>(1)?,
                r.get::<_, String>(2)?,
                r.get::<_, String>(3)?,
                r.get::<_, String>(4)?,
            ))
        })? {
            let (id, accept, reviewer, rationale, when) = r?;
            archive.review(
                keys.get(&id).ok_or("Review references an unknown note.")?,
                Review {
                    decision: if accept {
                        Decision::Accept
                    } else {
                        Decision::Reject
                    },
                    reviewer,
                    rationale,
                    reviewed_on: when.parse()?,
                },
            )?;
        }
        Ok(archive)
    }
    pub fn read(&self) -> Result<Archive> {
        let tx = self.db.unchecked_transaction()?;
        let view = Self::load(&tx)?;
        tx.commit()?;
        Ok(view)
    }
    pub fn stage(&self, note: Note) -> Result<Stage> {
        let tx = self.db.unchecked_transaction()?;
        let mut view = Self::load(&tx)?;
        let result = view.stage(note.clone())?;
        if !matches!(result, Stage::Duplicate(_)) {
            tx.execute(
                "INSERT INTO notes(hash,content) VALUES(?1,?2)",
                params![hash_hex(&note.canonical_hash()), note.to_local_text()],
            )?;
        }
        tx.commit()?;
        Ok(result)
    }
    pub fn review(&self, hash: &Hash, r: Review) -> Result<()> {
        let tx = self.db.unchecked_transaction()?;
        let mut view = Self::load(&tx)?;
        view.review(hash, r.clone())?;
        tx.execute("INSERT INTO reviews(hash,decision,reviewer,rationale,reviewed_on) VALUES(?1,?2,?3,?4,?5)",
            params![hash_hex(hash),r.decision==Decision::Accept,r.reviewer,r.rationale,r.reviewed_on.to_string()])?;
        tx.commit()?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn exact_checksum_review_and_no_overwrite() {
        let db = Store::memory().unwrap();
        let note=Note::parse_local("poe2-patch-note-v1\nVersion: 1.0.0.4\nDate-UTC: 2026-12-16\nSource: https://www.pathofexile.com/forum/view-thread/1234\n\nSynthetic local note.").unwrap();
        let key = note.canonical_hash();
        assert!(matches!(db.stage(note.clone()).unwrap(), Stage::Staged(_)));
        assert!(matches!(db.stage(note).unwrap(), Stage::Duplicate(_)));
        let review = Review {
            decision: Decision::Accept,
            reviewed_on: "2026-12-16".parse().unwrap(),
            reviewer: "Local reviewer".into(),
            rationale: "Synthetic audited fixture".into(),
        };
        db.review(&key, review.clone()).unwrap();
        assert!(db.review(&key, review).is_err());
        assert_eq!(db.read().unwrap().entries().count(), 1);
        db.db
            .execute("UPDATE notes SET content=content||'tampered'", [])
            .unwrap();
        assert!(db.read().is_err());
    }
}
