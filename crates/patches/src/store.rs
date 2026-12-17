//! Writable SQLite ledger. Canonical archives and reports are recomputed
//! from retained evidence every time; no database values become game rules.
use crate::{
    Archive, Decision, Hash, Note, Review, Stage, current::PulledNote, discovery::normalized_utc,
    hash_hex,
};
use rusqlite::{Connection, params};
use std::{
    collections::BTreeMap,
    path::{Path, PathBuf},
};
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

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Publication {
    pub published_at: String,
    pub title: String,
    pub hotfix_number: Option<u16>,
}
impl Publication {
    fn validate(&self, note: &Note) -> Result<()> {
        if self.title.trim().is_empty()
            || self.title.len() > 512
            || self.title.chars().any(char::is_control)
            || self.hotfix_number == Some(0)
            || !normalized_utc(&self.published_at)
                .is_some_and(|(date, stamp)| date == note.date() && stamp == self.published_at)
        {
            return Err("Malformed official publication metadata; no changes made.".into());
        }
        Ok(())
    }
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
        } else if version != 1 && version != 2 {
            return Err("Archive version not supported. Nothing was changed.".into());
        }
        if version < 2 {
            tx.execute_batch(
                "CREATE TABLE publications(
                hash TEXT PRIMARY KEY NOT NULL REFERENCES notes(hash),
                published_at TEXT NOT NULL, title TEXT NOT NULL, hotfix_number INTEGER
                CHECK(hotfix_number IS NULL OR hotfix_number BETWEEN 1 AND 65535));
                PRAGMA user_version=2;",
            )?;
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
        self.stage_many(vec![note])?
            .pop()
            .ok_or_else(|| "No note was staged.".into())
    }
    /// Single transaction, including conflicts. Existing reviewed evidence is
    /// immutable; a failed batch never leaves a partly staged archive.
    pub fn stage_many(&self, notes: Vec<Note>) -> Result<Vec<Stage>> {
        self.stage_batch(notes.into_iter().map(|note| (note, None)))
    }
    /// Store the exact publication metadata separately so adding it to an
    /// already archived transcript never invalidates its checksum or review.
    pub fn stage_pull(&self, notes: Vec<PulledNote>) -> Result<Vec<Stage>> {
        self.stage_batch(notes.into_iter().map(|pulled| {
            (
                pulled.note,
                Some(Publication {
                    published_at: pulled.published_at,
                    title: pulled.title,
                    hotfix_number: pulled.hotfix_number,
                }),
            )
        }))
    }
    fn stage_batch(
        &self,
        notes: impl IntoIterator<Item = (Note, Option<Publication>)>,
    ) -> Result<Vec<Stage>> {
        let tx = self.db.unchecked_transaction()?;
        let mut view = Self::load(&tx)?;
        let mut publications = Self::load_publications(&tx, &view)?;
        let mut outcomes = Vec::new();
        for (note, publication) in notes {
            let hash = hash_hex(&note.canonical_hash());
            let result = view.stage(note.clone())?;
            if !matches!(result, Stage::Duplicate(_)) {
                tx.execute(
                    "INSERT INTO notes(hash,content) VALUES(?1,?2)",
                    params![hash, note.to_local_text()],
                )?;
            }
            if let Some(p) = publication {
                p.validate(&note)?;
                if let Some(previous) = publications.get(&hash) {
                    if previous != &p {
                        return Err("Official publication metadata conflicts with the archived note; nothing was overwritten.".into());
                    }
                } else {
                    tx.execute(
                        "INSERT INTO publications(hash,published_at,title,hotfix_number) VALUES(?1,?2,?3,?4)",
                        params![hash, p.published_at, p.title, p.hotfix_number],
                    )?;
                    publications.insert(hash, p);
                }
            }
            outcomes.push(result);
        }
        tx.commit()?;
        Ok(outcomes)
    }
    fn load_publications(
        db: &Connection,
        archive: &Archive,
    ) -> Result<BTreeMap<String, Publication>> {
        let key_map = archive
            .entries()
            .map(|(hash, entry)| (hash_hex(hash), &entry.note))
            .collect::<BTreeMap<_, _>>();
        let mut q = db.prepare("SELECT hash,published_at,title,hotfix_number FROM publications")?;
        let mut result = BTreeMap::new();
        for item in q.query_map([], |row| {
            Ok((
                row.get::<_, String>(0)?,
                Publication {
                    published_at: row.get(1)?,
                    title: row.get(2)?,
                    hotfix_number: row.get(3)?,
                },
            ))
        })? {
            let (id, publication) = item?;
            publication.validate(
                key_map
                    .get(&id)
                    .ok_or("Publication metadata points to a missing note.")?,
            )?;
            result.insert(id, publication);
        }
        Ok(result)
    }
    pub fn publications(&self) -> Result<BTreeMap<String, Publication>> {
        let tx = self.db.unchecked_transaction()?;
        let archive = Self::load(&tx)?;
        let result = Self::load_publications(&tx, &archive)?;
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
    fn bulk_archive_migrates_v1_preserves_reviews_and_rolls_back_invalid_metadata() {
        let connection = Connection::open_in_memory().unwrap();
        connection.execute_batch("CREATE TABLE notes(hash TEXT PRIMARY KEY NOT NULL, content TEXT NOT NULL);
              CREATE TABLE reviews(id INTEGER PRIMARY KEY AUTOINCREMENT,hash TEXT NOT NULL UNIQUE,
                decision INTEGER NOT NULL CHECK(decision IN(0,1)),reviewer TEXT NOT NULL, rationale TEXT NOT NULL, reviewed_on TEXT NOT NULL);
              PRAGMA user_version=1;").unwrap();
        let db = Store::from_db(connection).unwrap();
        let first = Note::new(
            "1.0.0c".parse().unwrap(),
            "2026-12-17".parse().unwrap(),
            crate::SourceTopic::PoE2Community {
                post: 11,
                comment: None,
            },
            "Synthetic note",
        )
        .unwrap();
        let second = Note::new(
            "1.0.0c".parse().unwrap(),
            "2026-12-17".parse().unwrap(),
            crate::SourceTopic::PoE2Community {
                post: 12,
                comment: None,
            },
            "Another fixture",
        )
        .unwrap();
        let hash = first.canonical_hash();
        db.stage(first.clone()).unwrap();
        db.review(
            &hash,
            Review {
                decision: Decision::Accept,
                reviewer: "QA".into(),
                rationale: "Fixture statement".into(),
                reviewed_on: first.date(),
            },
        )
        .unwrap();
        let pulled = |note: Note, stamp: &str| PulledNote {
            note,
            published_at: stamp.into(),
            title: "1.0.0c Hotfix 2".into(),
            hotfix_number: Some(2),
        };
        let attached = pulled(first.clone(), "2026-12-17T04:55:02.000000000Z");
        assert!(
            db.stage_pull(vec![
                attached.clone(),
                pulled(second.clone(), "2026-12-18T04:55:02.000000000Z")
            ])
            .is_err()
        );
        assert_eq!(db.read().unwrap().entries().count(), 1);
        assert!(db.publications().unwrap().is_empty());
        assert!(matches!(
            db.stage_pull(vec![attached]).unwrap()[0],
            Stage::Duplicate(_)
        ));
        assert_eq!(
            db.publications().unwrap()[&hash_hex(&hash)].hotfix_number,
            Some(2)
        );
        assert!(
            db.read()
                .unwrap()
                .entries()
                .next()
                .unwrap()
                .1
                .review
                .is_some()
        );
        assert!(
            db.stage_pull(vec![pulled(first, "2026-12-17T04:55:03.000000000Z")])
                .is_err()
        );
    }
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
