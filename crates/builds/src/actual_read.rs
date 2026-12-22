//! A transactionally consistent view of the exact native saved build.
use crate::{Build, Result, Store, drafts::Workspace, reference_equipment as gear};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::path::Path;

pub struct ActualRead {
    pub build: Build,
    pub workspace: Workspace,
    pub model: Value,
    pub route: Option<Value>,
    pub campaign: Option<Value>,
    pub planned: [Value; 2],
    pub captured: [Value; 2],
    pub captured_skills: [Option<Vec<Value>>; 2],
    pub capture_stats: Option<Value>,
    pub pin: Value,
}
impl Store {
    /// No default DB, active substitution, or writes. All revisions and source
    /// contents are observed in one read transaction, including capture edits.
    pub fn actual_read(&self, id: i64, release: &Path) -> Result<ActualRead> {
        let tx = self.db.unchecked_transaction()?;
        let build = self
            .list()?
            .into_iter()
            .find(|b| b.id == id)
            .ok_or("Build not found")?;
        if build.archived {
            return Err("Archived build must be restored before native calculations".into());
        }
        let (workspace_rev, workspace) = self.load_workspace(id, release)?.unwrap_or_default();
        let route = self.load_route(id)?;
        let campaign = self.load_campaign(id)?;
        let worksheet_rev = self.load_worksheet(id)?.map_or(0, |(rev, _)| rev);
        let mut model = build.model(calc::planned());
        if !build.is_reference() {
            if let Some(items) = model["items"].as_array_mut() {
                let cat = crate::drafts::Catalog::new(release);
                for item in items {
                    cat.annotate_igniferis(item);
                }
            }
            self.overlay_passives(&build, release, &mut model)?;
        }
        let planned = if build.snapshot {
            if build.is_reference() {
                [gear::planned(&model), Value::Object(Default::default())]
            } else {
                gear::project_planned(release, &mut model, &workspace);
                let mut sets = gear::planned_sets(&model);
                if model["_equipment_plan_set_ii"].is_object() {
                    sets[1] = model["_equipment_plan_set_ii"].clone();
                }
                sets
            }
        } else {
            [1, 2].map(|s| gear::planned(&json!({"items":workspace.items_for_set(release,s)})))
        };
        let source = (id == 0)
            .then(|| {
                serde_json::from_str::<Value>(include_str!(
                    "../../../assets/preview/in-game-equipment.json"
                ))
            })
            .transpose()?;
        let mut capture = source
            .as_ref()
            .map(|s| gear::capture_sets(release, s, &model))
            .unwrap_or_else(|| std::array::from_fn(|_| json!({})));
        if let Some(current) = workspace.equipment_edits[1].as_deref() {
            let seed = gear::seed(
                release,
                &capture,
                source
                    .as_ref()
                    .and_then(|s| s["sheet"]["stats"]["level"].as_u64())
                    .and_then(|n| n.try_into().ok()),
            );
            capture = [1, 2].map(|s| gear::items(release, &capture, &seed, current, s));
        }
        let captured_skills = [
            crate::captured_gems::WeaponSet::I,
            crate::captured_gems::WeaponSet::II,
        ]
        .map(|set| self.captured_gem_groups(id, set).ok());
        let capture_stats = source
            .as_ref()
            .map(|s| json!({"weapon_set":s["current"]["weaponSet"],"recorded":s["sheet"]}));
        let source_sha = format!("{:x}", Sha256::digest(serde_json::to_vec(&build.payload)?));
        let capture_sha = format!(
            "{:x}",
            Sha256::digest(serde_json::to_vec(&captured_skills)?)
        );
        let pin = json!({"build_id":build.id,"class":build.class,"ascendancy":build.ascendancy,"workspace_rev":workspace_rev,"route_rev":route.as_ref().map_or(0,|r|r.0),"campaign_rev":campaign.as_ref().map_or(0,|r|r.0),"worksheet_rev":worksheet_rev,"snapshot_sha":source_sha,"captured_skill_sha":capture_sha,"dataset":catalog::DATASET,"catalog_release":release.file_name().and_then(|s|s.to_str()).ok_or("No catalog release identity")?});
        tx.commit()?;
        Ok(ActualRead {
            build,
            workspace,
            model,
            route: route.map(|r| r.1),
            campaign: campaign.map(|r| r.1),
            planned,
            captured: capture,
            captured_skills,
            capture_stats,
            pin,
        })
    }
}
