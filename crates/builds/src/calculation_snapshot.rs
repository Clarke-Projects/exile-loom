//! Narrow, read-only view of the records needed by a saved workspace solver.
use super::{Build, CLASSES_BY_NAME, DATASET, Result, Store, TREE, drafts::Workspace};
use rusqlite::OptionalExtension;
use serde_json::Value;
use std::path::Path;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum RecordedScope {
    Workspace,
    BuiltinPlan,
    NativeSnapshot,
    ImportedReference,
}

pub struct Inputs {
    pub build: Build,
    pub workspace: Option<(i64, Workspace)>,
    pub route: Option<(i64, Value)>,
    pub campaign: Option<(i64, Value)>,
}

pub enum Read {
    Workspace(Box<Inputs>),
    Unsupported(RecordedScope),
}

impl Store {
    /// Reads only the explicit target. The deferred read transaction keeps the
    /// profile, workspace, route and campaign on one SQLite snapshot, even
    /// while another connection has an edit pending. No row is modified.
    pub fn calculation_snapshot(&self, id: i64, data: &Path) -> Result<Option<Read>> {
        let tx = self.db.unchecked_transaction()?;
        let read = if id == 0 {
            self.example_visible()?
                .then_some(Read::Unsupported(RecordedScope::BuiltinPlan))
        } else {
            let metadata = tx
                .query_row(
                    "SELECT name,class,ascendancy,snapshot,archived,dataset,tree,
                        CASE WHEN snapshot THEN json_extract(payload, '$.kind') END,
                        payload IS NULL
                 FROM builds WHERE id=?1",
                    [id],
                    |r| {
                        Ok((
                            Build {
                                id,
                                name: r.get(0)?,
                                class: r.get(1)?,
                                ascendancy: r.get(2)?,
                                snapshot: r.get(3)?,
                                archived: r.get(4)?,
                                payload: None,
                            },
                            r.get::<_, String>(5)?,
                            r.get::<_, String>(6)?,
                            r.get::<_, Option<String>>(7)?,
                            r.get::<_, bool>(8)?,
                        ))
                    },
                )
                .optional()?;
            if let Some((build, catalog, tree, kind, no_payload)) = metadata {
                if catalog != DATASET || tree != TREE {
                    return Err("The selected build belongs to an unavailable dataset.".into());
                }
                if !CLASSES_BY_NAME.get(&build.class).is_some_and(|asc| {
                    build.ascendancy.is_empty() || asc.contains(&build.ascendancy)
                }) {
                    return Err("The selected build uses an incompatible class.".into());
                }
                match (build.snapshot, no_payload, kind.as_deref()) {
                    (true, false, Some("external-reference")) => {
                        Some(Read::Unsupported(RecordedScope::ImportedReference))
                    }
                    (true, false, _) => Some(Read::Unsupported(RecordedScope::NativeSnapshot)),
                    (false, true, _) => Some(Read::Workspace(Box::new(Inputs {
                        workspace: self.load_workspace(id, data)?,
                        route: self.load_route(id)?,
                        campaign: self.load_campaign(id)?,
                        build,
                    }))),
                    _ => return Err("The selected build has an incompatible payload.".into()),
                }
            } else {
                None
            }
        };
        tx.commit()?;
        Ok(read)
    }
}
