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

pub struct GearInput {
    pub workspace: Workspace,
    pub workspace_rev: i64,
    pub route_rev: Option<i64>,
    pub campaign_rev: Option<i64>,
}

pub enum GearRead {
    Planned(Box<GearInput>),
    Unavailable(&'static str),
}

pub struct RoutePreviewInput {
    pub class: String,
    pub ascendancy: String,
    pub route: Value,
    pub workspace_rev: Option<i64>,
    pub route_rev: i64,
    pub campaign_rev: Option<i64>,
}

pub enum RoutePreviewRead {
    Saved(RoutePreviewInput),
    Unavailable(&'static str),
}

impl Store {
    /// Reads only the explicit target. The deferred read transaction keeps the
    /// profile, workspace, route and campaign on one SQLite snapshot, even
    /// while another connection has an edit pending. No row is modified.
    pub fn calculation_snapshot(&self, id: i64, data: &Path) -> Result<Option<Read>> {
        let tx = self.db.unchecked_transaction()?;
        let read = self.calculation_snapshot_on(&tx, id, data)?;
        tx.commit()?;
        Ok(read)
    }

    /// Both sides are observed on one deferred read snapshot. Only the
    /// workspace contents and revision numbers needed for the pin are read.
    pub fn planned_gear_snapshot_pair(&self, ids: [i64; 2], data: &Path) -> Result<[GearRead; 2]> {
        if ids[0] == ids[1] {
            return Err("Comparison needs two different saved builds.".into());
        }
        let tx = self.db.unchecked_transaction()?;
        let read = |id| -> Result<GearRead> {
            if id == 0 {
                return Ok(GearRead::Unavailable("builtin_plan"));
            }
            let metadata: Option<(bool, bool, String, String)> = tx
                .query_row(
                    "SELECT snapshot,archived,dataset,tree FROM builds WHERE id=?1",
                    [id],
                    |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)),
                )
                .optional()?;
            let Some((snapshot, archived, dataset, tree)) = metadata else {
                return Ok(GearRead::Unavailable("missing_build"));
            };
            if dataset != DATASET || tree != TREE {
                return Ok(GearRead::Unavailable("unavailable_dataset"));
            }
            if snapshot || archived {
                return Ok(GearRead::Unavailable(if archived {
                    "archived_build"
                } else {
                    "recorded_or_reference_scope"
                }));
            }
            let Some((workspace_rev, workspace)) = self.load_workspace(id, data)? else {
                return Ok(GearRead::Unavailable("missing_workspace"));
            };
            let route_rev = tx
                .query_row(
                    "SELECT rev FROM route_drafts WHERE build_id=?1",
                    [id],
                    |r| r.get(0),
                )
                .optional()?;
            let campaign_rev = tx
                .query_row(
                    "SELECT rev FROM campaign_ledgers WHERE build_id=?1",
                    [id],
                    |r| r.get(0),
                )
                .optional()?;
            Ok(GearRead::Planned(Box::new(GearInput {
                workspace,
                workspace_rev,
                route_rev,
                campaign_rev,
            })))
        };
        let pair = [read(ids[0])?, read(ids[1])?];
        tx.commit()?;
        Ok(pair)
    }

    pub fn route_preview_snapshot(&self, id: i64) -> Result<RoutePreviewRead> {
        if id == 0 {
            return Ok(RoutePreviewRead::Unavailable("builtin_plan"));
        }
        let tx = self.db.unchecked_transaction()?;
        let read = || -> Result<RoutePreviewRead> {
            let metadata: Option<(String, String, bool, bool, String, String)> = tx.query_row(
                "SELECT class,ascendancy,snapshot,archived,dataset,tree FROM builds WHERE id=?1", [id],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?, r.get(5)?)),
            ).optional()?;
            let Some((class, ascendancy, snapshot, archived, dataset, tree)) = metadata else {
                return Ok(RoutePreviewRead::Unavailable("missing_build"));
            };
            if snapshot || archived || dataset != DATASET || tree != TREE {
                return Ok(RoutePreviewRead::Unavailable("unsupported_build_scope"));
            }
            let workspace: Option<(i64, bool)> = tx
                .query_row(
                    "SELECT rev, coalesce(json_type(payload,'$.weapon_scope') <> 'null', 0)
                    FROM workspace_drafts WHERE build_id=?1",
                    [id],
                    |r| Ok((r.get(0)?, r.get(1)?)),
                )
                .optional()?;
            if workspace.is_some_and(|(_, scoped)| scoped) {
                return Ok(RoutePreviewRead::Unavailable("scoped_weapon_route"));
            }
            let Some((route_rev, route)) = self.load_route(id)? else {
                return Ok(RoutePreviewRead::Unavailable("missing_local_route"));
            };
            let campaign_rev = tx
                .query_row(
                    "SELECT rev FROM campaign_ledgers WHERE build_id=?1",
                    [id],
                    |r| r.get(0),
                )
                .optional()?;
            Ok(RoutePreviewRead::Saved(RoutePreviewInput {
                class,
                ascendancy,
                route,
                workspace_rev: workspace.map(|(r, _)| r),
                route_rev,
                campaign_rev,
            }))
        };
        let result = read()?;
        tx.commit()?;
        Ok(result)
    }

    fn calculation_snapshot_on(
        &self,
        tx: &rusqlite::Connection,
        id: i64,
        data: &Path,
    ) -> Result<Option<Read>> {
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
        Ok(read)
    }
}
