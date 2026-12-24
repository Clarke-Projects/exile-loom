//! Explicit source/set, immutable read pins and bounded pages for native saved builds.
use builds::{
    Store,
    actual_read::ActualRead,
    drafts::{Catalog, Workspace},
    reference_equipment as gear,
};
use serde_json::{Map, Value, json};
use std::path::Path;

pub fn state_schema() -> Value {
    json!({"build_id":{"type":"integer","minimum":0},"source":{"type":"string","enum":["planned","in_game"]},"weapon_set":{"type":"string","enum":["I","II"]},"section":{"type":"string","enum":["metadata","equipment","skills","passives","campaign","regex","support_choices","granted_skills","granted_support_choices","companion_plans","companion_weapon_choices","companion_equipment_choices","companion_skill_choices","socket_choices","spectre_choices","equipment_choices","passive_nodes"]},"expected":{"type":"object"},"offset":{"type":"integer","minimum":0},"limit":{"type":"integer","minimum":1,"maximum":20},"slot":{"type":"string"},"group":{"type":"integer","minimum":0},"gem_id":{"type":"string"},"item_id":{"type":"string"},"socket":{"type":"integer","minimum":0,"maximum":4},"query":{"type":"string","maxLength":128}})
}
pub fn condition_target_schema() -> Value {
    let poisons = json!({"type":"array","maxItems":64,"description":"Explicit active Poison applications before target effects; omit unknown, [] known empty. One gas-cloud Necrotic only.","items":{"type":"object","additionalProperties":false,"required":["kind","source_dps","remaining_seconds"],"properties":{"kind":{"enum":["regular","necrotic","gas"]},"source_dps":{"type":"number","minimum":0,"maximum":1000000000000_u64},"remaining_seconds":{"type":"number","exclusiveMinimum":0,"maximum":1000000}}}});
    let blood = json!({"type":"object","additionalProperties":false,"description":"Explicit standard Corrupted Blood target state and one independent non-inflicting Life-loss or excess recovery event.","properties":{"max_life":{"type":"number","exclusiveMinimum":0,"maximum":1000000000000_u64},"stored":{"type":"number","minimum":0,"maximum":1000000000000_u64},"non_inflicting_life_loss":{"type":"number","minimum":0,"maximum":1000000000000_u64},"excess_life_recovery":{"type":"number","minimum":0,"maximum":1000000000000_u64}}});
    let threshold = json!({"type":"number","exclusiveMinimum":0,"maximum":1000000000});
    json!({"type":"object","additionalProperties":false,"description":"Explicit effective enemy defences and separate effective condition thresholds, after external debuffs. No enemy defaults.","properties":{
        "defences":{"type":"object","additionalProperties":false,"properties":{"armour":{"type":"integer","minimum":0,"maximum":10000000},"fire":{"type":"integer","minimum":-200,"maximum":100},"cold":{"type":"integer","minimum":-200,"maximum":100},"lightning":{"type":"integer","minimum":-200,"maximum":100},"chaos":{"type":"integer","minimum":-200,"maximum":100}}},
        "ailment_threshold":threshold,"freeze_threshold":threshold,"stun_threshold":threshold,"pin_threshold":threshold,"electrocute_threshold":threshold,
        "prior_flammability":{"type":"number","minimum":0,"maximum":1000000000},
        "player_recently_pinned_count":{"type":"integer","minimum":0,"maximum":1000,"description":"Enemies personally pinned by the player in the past 8 seconds; omit when unknown. No minion or enemy-state inference."},
        "breaking_pin_source":{"type":"integer","minimum":0,"description":"Select the source index from breaking_pin_sources in the same revision-pinned calculation report. Explicitly assumes that exact Pin is currently active."},
        "critical_weakness_stacks":{"type":"integer","minimum":0,"maximum":10,"description":"Explicit surviving standard Critical Weakness stacks on the target. Each adds one point to total critical chance."},
        "enemy_rarity":{"enum":["normal","magic","rare","unique"],"description":"Explicit target rarity for player armour break, Exposure effect, and immobilisation consumption. Omit when unknown."},
        "consumption":{"type":"object","additionalProperties":false,"required":["condition","consumed_before","additional_allowed"],"properties":{"condition":{"enum":["pin","freeze","electrocute"]},"consumed_before":{"type":"integer","minimum":0},"additional_allowed":{"type":"integer","minimum":0,"maximum":1000}},"description":"Preview one explicitly eligible consumption from an active debuff. No automatic application or skill benefit assumed."},

        "incision_stacks":{"type":"integer","minimum":0,"maximum":10,"description":"Explicit surviving Incision; all consumed on a successful Bleeding application."},
        "festering_wounds":{"type":"integer","minimum":0,"maximum":20,"description":"Explicit surviving target Festering Wounds; each 2% more Poison effect."},
        "preview_aggravated_bleed":{"type":"boolean","description":"Independently preview this new Bleeding application as aggravated. Does not infer from prior aggravated Bleeds."},
        "active_poisons":poisons,
        "regular_poison_capacity":{"type":"integer","minimum":0,"maximum":10000,"description":"Explicit regular capacity only; Necrotic and gas do not count."},
        "corrupted_blood":blood,
        "prior_impales":{"type":"array","maxItems":128,"description":"Explicit surviving Impales on the hypothetical target; omit if unknown, [] if known empty. Extraction is read-only and independently previewed for normal/critical outcomes.","items":{"type":"object","additionalProperties":false,"required":["kind","magnitude"],"properties":{"kind":{"enum":["physical","spectral"]},"magnitude":{"type":"number","minimum":0,"maximum":1000000000000_u64}}}}
    }})
}
pub fn calc_schema() -> Value {
    json!({"build_id":{"type":"integer","minimum":0},"source":{"type":"string","enum":["planned","in_game"]},"weapon_set":{"type":"string","enum":["I","II"]},"expected":{"type":"object"},"minion_scenario":{"type":"object","additionalProperties":false,"description":"Explicit hypothetical minion circumstances, planned skill_damage and conditions only. Omitted values remain baseline/unknown.","properties":{"recent_player_hit":{"type":"boolean"},"minions_in_presence":{"type":"boolean"},"recent_damaging_skills":{"type":"integer","minimum":0,"maximum":100,"description":"Number of different damaging skills used recently; explicit Ruzhan scenario."},"ice_armour_recipient_hit":{"type":"number","minimum":0,"maximum":1000000000,"description":"Explicit one eligible Ice Armour recipient hit after other mitigation, before Ice Armour; no actual recipient or uptime assumed."},"minion_base_rage":{"type":"integer","minimum":0,"maximum":10000,"description":"Explicit zero-quality base Rage reference; limited by the selected verified source's base cap."},"command_ally":{"type":"object","additionalProperties":false,"required":["maximum_life","current_life","quality","eligible_damageable_untargeted_minion"],"properties":{"maximum_life":{"type":"integer","minimum":1,"maximum":1000000000},"current_life":{"type":"integer","minimum":1,"maximum":1000000000},"quality":{"type":"integer","minimum":0,"maximum":100},"eligible_damageable_untargeted_minion":{"type":"boolean","description":"Explicit confirmation the selected living allied minion is damageable and not already targeted."}},"description":"Explicit living target ally and Arsonist gem quality for Explosive Demise."}}},"condition_target":condition_target_schema(),"condition_facts":{"type":"array","items":{"type":"string"},"description":"Explicit hypothetical target states, never action/critical tags; conditions section only."},"condition_threshold":{"type":"number","exclusiveMinimum":0,"maximum":1000000000,"description":"Common reference threshold; individual condition_target thresholds override it. Conditions section only."},"section":{"type":"string","enum":["skill_damage","conditions","attributes","resources","defences","resistances","spirit","requirements"]},"offset":{"type":"integer","minimum":0},"limit":{"type":"integer","minimum":1,"maximum":20}})
}
struct Scope {
    actual: ActualRead,
    set: u8,
    planned: bool,
    section: String,
    offset: usize,
    limit: usize,
}
impl Scope {
    fn new(
        store: &Store,
        release: &Path,
        args: &Map<String, Value>,
        calc: bool,
    ) -> Result<Self, String> {
        let schema = if calc { calc_schema() } else { state_schema() };
        if !args.keys().all(|k| schema.get(k).is_some()) {
            return Err("Unknown saved-read field".into());
        }
        let id = args
            .get("build_id")
            .and_then(Value::as_i64)
            .filter(|n| *n >= 0)
            .ok_or("Explicit saved build ID required")?;
        let planned = match args.get("source").and_then(Value::as_str) {
            Some("planned") => true,
            Some("in_game") => false,
            _ => return Err("Select planned or in_game gear source".into()),
        };
        let set = match args.get("weapon_set").and_then(Value::as_str) {
            Some("I") => 1,
            Some("II") => 2,
            _ => return Err("Select weapon set I or II explicitly".into()),
        };
        let section = args
            .get("section")
            .and_then(Value::as_str)
            .ok_or("Select a section")?;
        if !schema["section"]["enum"]
            .as_array()
            .is_some_and(|s| s.iter().any(|x| x == section))
        {
            return Err("Unknown section".into());
        }
        let count = |key: &str, default: usize, max: usize| -> Result<usize, String> {
            if let Some(v) = args.get(key) {
                v.as_u64()
                    .and_then(|n| usize::try_from(n).ok())
                    .filter(|n| *n <= max)
                    .ok_or_else(|| format!("Invalid {key}"))
            } else {
                Ok(default)
            }
        };
        let offset = count("offset", 0, 100000)?;
        let limit = count("limit", 5, 20)?;
        if limit == 0 {
            return Err("limit must be positive".into());
        }
        catalog::verify(release).map_err(|e| e.to_string())?;
        let actual = store.actual_read(id, release).map_err(|e| e.to_string())?;
        Ok(Self {
            actual,
            set,
            planned,
            section: section.into(),
            offset,
            limit,
        })
    }
    fn source(&self) -> &str {
        if self.planned { "planned" } else { "in_game" }
    }
    fn set_name(&self) -> &str {
        if self.set == 1 { "I" } else { "II" }
    }
    fn rows(&self) -> &Value {
        &(if self.planned {
            &self.actual.planned
        } else {
            &self.actual.captured
        })[usize::from(self.set - 1)]
    }
    fn response(&self, output: Value) -> Value {
        json!({"status":"read","build_id":self.actual.build.id,"source":self.source(),"weapon_set":self.set_name(),"section":self.section,"expected":self.actual.pin,"output":output})
    }
    fn stale(&self, args: &Map<String, Value>) -> bool {
        args.get("expected") != Some(&self.actual.pin)
    }
    fn page(&self, rows: Vec<Value>) -> Value {
        let total = rows.len();
        let mut result = Vec::new();
        let mut bytes = 0;
        for row in rows.into_iter().skip(self.offset).take(self.limit) {
            let n = row.to_string().len();
            if bytes + n > 45000 {
                if result.is_empty() {
                    return unavailable("Single response row exceeds safe protocol bound");
                }
                return json!({"rows":result,"total":total,"offset":self.offset,"next_offset":self.offset+result.len(),"reason":"bounded response: query fewer rows"});
            }
            bytes += n;
            result.push(row);
        }
        let next = self.offset + result.len();
        json!({"rows":result,"total":total,"offset":self.offset,"next_offset":(next<total).then_some(next)})
    }
    fn equipment_workspace(&self, release: &Path) -> Workspace {
        let mut result = if self.planned && !self.actual.build.snapshot {
            self.actual.workspace.clone()
        } else if let Some(w) =
            self.actual.workspace.equipment_edits[usize::from(!self.planned)].as_deref()
        {
            w.clone()
        } else if self.planned {
            gear::planned_seed(release, &self.actual.model)
        } else {
            gear::seed(
                release,
                &self.actual.captured,
                self.actual
                    .capture_stats
                    .as_ref()
                    .and_then(|x| x["recorded"]["stats"]["level"].as_u64())
                    .and_then(|x| x.try_into().ok()),
            )
        };
        result.weapon_view = self.set;
        result
    }
    fn workspace_stats(
        &self,
        release: &Path,
        selected: &str,
        detail: bool,
    ) -> Result<Value, String> {
        use app_core::saved_calculation::{Calculated, Calculation, SavedRevisions};
        use calc::skill_system::ActiveWeaponSet;
        let workspace = self.equipment_workspace(release);
        let (sheet, spirit) = app_core::saved_calculation::evaluate_saved_workspace(
            &workspace,
            release,
            &self.actual.build.class,
            &self.actual.build.ascendancy,
            self.actual.route.as_ref(),
            self.actual.campaign.as_ref(),
        )
        .map_err(|e| e.to_string())?;
        let calc = Calculation::Workspace(Box::new(Calculated {
            saved_id: self.actual.build.id,
            set: ActiveWeaponSet::try_from(self.set).map_err(|e| e.to_string())?,
            level: workspace.level,
            revisions: SavedRevisions {
                workspace: self.actual.pin["workspace_rev"].as_i64(),
                route: self.actual.pin["route_rev"].as_i64(),
                campaign: self.actual.pin["campaign_rev"].as_i64(),
            },
            sheet,
            spirit,
        }));
        crate::saved_reads::project_calculation(&calc, selected, detail)
    }
    fn model(&self) -> Value {
        let mut model = self.actual.model.clone();
        if self.set == 2 {
            model["items"] = json!(
                self.rows()
                    .as_object()
                    .into_iter()
                    .flatten()
                    .map(|(slot, row)| {
                        let mut row = row.clone();
                        row["slot"] = json!(slot);
                        row
                    })
                    .collect::<Vec<_>>()
            );
            builds::socket_projection::retain_placements(&mut model, |p| {
                p["slot"] != "main" && p["slot"] != "off"
            });
        }
        model
    }
}
fn query(args: &Map<String, Value>) -> Result<&str, String> {
    match args.get("query") {
        None => Ok(""),
        Some(v) => v
            .as_str()
            .filter(|s| s.len() <= 128 && !s.chars().any(char::is_control))
            .ok_or_else(|| "Invalid search query".into()),
    }
}
fn slot(args: &Map<String, Value>) -> Result<loadout::Slot, String> {
    args.get("slot")
        .and_then(Value::as_str)
        .and_then(|name| {
            name.parse().ok().or_else(|| {
                loadout::Slot::ALL
                    .into_iter()
                    .find(|s| s.calculation_key() == name)
            })
        })
        .ok_or_else(|| "Choose an exact equipment slot key".into())
}
fn lookup_pin(args: &Map<String, Value>, key: &str) -> Result<usize, String> {
    args.get(key)
        .and_then(Value::as_u64)
        .and_then(|n| n.try_into().ok())
        .ok_or_else(|| format!("Explicit {key} index required"))
}
fn unavailable(error: impl std::fmt::Display) -> Value {
    json!({"status":"unavailable","reason":error.to_string()})
}
fn stale() -> Value {
    json!({"status":"stale","reason":"Re-read get_build_state metadata for the exact current saved pins."})
}

pub fn state(store: &Store, release: &Path, args: &Map<String, Value>) -> Result<Value, String> {
    let s = Scope::new(store, release, args, false)?;
    for key in ["slot", "group", "socket", "query", "gem_id", "item_id"] {
        if args.contains_key(key)
            && !matches!(
                (s.section.as_str(), key),
                ("regex", "slot")
                    | ("socket_choices", "slot" | "query")
                    | ("support_choices", "group" | "socket" | "query")
                    | (
                        "granted_support_choices",
                        "gem_id" | "socket" | "query" | "slot" | "item_id"
                    )
                    | (
                        "companion_weapon_choices" | "companion_equipment_choices",
                        "gem_id" | "slot" | "query"
                    )
                    | ("companion_skill_choices", "gem_id" | "query")
                    | ("spectre_choices" | "passive_nodes", "query")
                    | ("equipment_choices", "slot" | "query")
            )
        {
            return Err(format!("Unexpected {key} for selected section"));
        }
    }
    if s.section != "metadata" && s.stale(args) {
        return Ok(stale());
    }
    if s.section == "metadata" && args.get("expected").is_some() && s.stale(args) {
        return Ok(stale());
    }
    let q = query(args)?;
    let cat = Catalog::new(release);
    let o = match s.section.as_str() {
        "metadata" => {
            json!({"name":s.actual.build.name,"class":s.actual.build.class,"ascendancy":s.actual.build.ascendancy,"snapshot":s.actual.build.snapshot,"imported_reference":s.actual.build.is_reference(),"level":if s.planned&&s.actual.build.snapshot{s.actual.model["level"].clone()}else{json!(s.equipment_workspace(release).level)},"equipment_count":s.rows().as_object().map_or(0,Map::len),"skill_count":if !s.planned{s.actual.captured_skills[usize::from(s.set-1)].as_ref().map(Vec::len)}else if s.actual.build.snapshot{s.actual.model["gems"].as_array().map(Vec::len)}else{Some(s.actual.workspace.loadout.groups().len())}})
        }
        "equipment" => s.page(
            s.rows()
                .as_object()
                .into_iter()
                .flatten()
                .map(|(slot, item)| json!({"slot":slot,"item":item}))
                .collect(),
        ),
        "skills" => {
            if !s.planned {
                match &s.actual.captured_skills[usize::from(s.set - 1)] {
                    Some(x) => s.page(x.clone()),
                    None => unavailable(
                        "No in-game skill record for this build/set; planned gems not substituted",
                    ),
                }
            } else if s.actual.build.snapshot {
                match s.actual.model["gems"].as_array() {
                    Some(x) => s.page(x.clone()),
                    None => unavailable("No native skill groups in this source"),
                }
            } else {
                let w = &s.actual.workspace;
                let states = w.skill_slots(&cat);
                s.page(w.loadout.groups().iter().enumerate().map(|(i,g)|json!({"group":i,"id":g.gem(),"name":cat.gem_label(g.gem(),false),"base_level":g.level(),"level_minimum":cat.planned_gem_minimum(g.gem()),"equipped":format!("{:?}",states.rows[i]),"supports":g.supports(),"linked_skills":g.linked_skills().iter().map(|x|json!({"id":x.gem,"level":x.level})).collect::<Vec<_>>(),"reservation_count":w.reservation_count(s.set,g.gem()),"bound_spectre":(g.gem()==builds::drafts::BIND_SPECTRE).then(||w.bound_spectre()).flatten()})).collect())
            }
        }
        "passives" => {
            let draft=&s.actual.workspace;
            let direct=if s.planned && !s.actual.build.snapshot && draft.weapon_scope.is_some() {
                let tree=catalog::tree_for(release,&s.actual.build.class,Some(&s.actual.build.ascendancy)).map_err(|e|e.to_string())?;
                builds::drafts::direct_jewel_targets(release,&tree,&s.actual.build.class,draft).map_err(|e|e.to_string())?
            }else{None};
            json!({"saved_route":s.actual.route,"source_nodes":s.actual.model["tree"],"weapon_scope":draft.weapon_scope,"attribute_choices":draft.scope_attributes.as_ref().map(|m|m.iter().map(|(k,v)|(k,format!("{:?}",v))).collect::<std::collections::BTreeMap<_,_>>()),"jewels":draft.jewels,"direct_jewel_eligible_nodes":direct,"direct_jewel_scope":"eligibility only; each allocation costs ordinary passive points and cannot create a path unless physically connected"})
        }
        "campaign" => {
            json!({"ledger":s.actual.campaign,"choices":calc::campaign::catalog()["rows"],"scope":"Only explicit recorded claims are used"})
        }
        "regex" => {
            let rows = app_core::gear_search::with_catalog_identities(s.rows(), &cat);
            let v = if args.contains_key("slot") {
                app_core::gear_search::slot_query(&rows[gear::armory_slot(slot(args)?)])
            } else {
                app_core::gear_search::loadout_query(&rows)
            };
            match v {
                Ok(q) => {
                    json!({"text":q.text,"kind":format!("{:?}",q.kind),"omitted_affixes":q.omitted_affixes,"limit":app_core::gear_search::QUERY_LIMIT})
                }
                Err(e) => unavailable(e),
            }
        }
        "socket_choices" => match s
            .equipment_workspace(release)
            .socket_plan(slot(args)?, &cat)
            .map_err(|e| e.to_string())?
        {
            Some(p) => {
                json!({"item_id":p.item_id,"name":p.name,"limit":p.limit,"sockets":p.sockets.map(|x|x.iter().map(|s|s.as_json()).collect::<Vec<_>>()),"choices":s.page(p.choices.into_iter().filter(|x|x.name.to_lowercase().contains(&q.to_lowercase())).map(|x|json!({"id":format!("Metadata/Items/SoulCores/{}",x.id),"name":x.name,"lines":x.lines,"bonded":x.bonded,"required_level":x.required_level,"existing_only":x.existing_only})).collect())})
            }
            None => unavailable("This native slot has no ordinary socket editor"),
        },
        "spectre_choices"=>s.page(catalog::spectres::load()?.search(q,None,catalog::spectres::Order::Name).into_iter().map(|m|json!({"id":m.id,"name":m.name,"family":m.family,"spirit":m.spirit,"actions":m.actions,"locations":m.locations})).collect()),
        "equipment_choices"=>{
            let slot=slot(args)?;let w=s.equipment_workspace(release);let mut rows=Vec::new();let q=q.to_lowercase();for module in [catalog::Module::Bases,catalog::Module::Uniques]{for item in catalog::equipment_picker_entries(release,module).map_err(|e|e.to_string())? {if !item.name.to_lowercase().contains(&q)&&!item.id.to_lowercase().contains(&q){continue;}let mut next=w.clone();if next.equip_base(slot,Some(&item.id),&cat).is_ok(){rows.push(json!({"id":item.id,"name":item.name,"category":item.category,"unique":module==catalog::Module::Uniques}));}}}s.page(rows)
        },
        "passive_nodes"=>{
            let tree=catalog::tree_for(release,&s.actual.build.class,Some(&s.actual.build.ascendancy)).map_err(|e|e.to_string())?;
            let q=q.to_lowercase();
            // The original catalog definition is always distinct from the
            // selected planned route's actual effect projection.
            let (views,error)=if s.planned && !s.actual.build.snapshot && !s.actual.build.is_reference()
                && s.actual.workspace.jewels.is_some(){
                let result={
                    let mut w=s.actual.workspace.clone();
                    w.weapon_view=s.set;
                    app_core::saved_calculation::saved_effective_node_views(&w,release,&tree,
                        &s.actual.build.class,&s.actual.build.ascendancy,s.actual.route.as_ref())
                };
                match result{Ok(views)=>(views,None),Err(e)=>(Default::default(),Some(e.to_string()))}
            }else{(Default::default(),None)};
            s.page(tree.nodes.into_iter().filter(|n|n.id==q||n.name.to_lowercase().contains(&q)||n.raw.to_lowercase().contains(&q))
                .map(|n|json!({"id":n.id,"name":n.name,"kind":n.kind,"ascendancy":n.ascendancy,
                    "stats":serde_json::from_str::<Value>(&n.raw).ok().and_then(|v|v.get("stats").cloned()),
                    "effective":views.get(&n.id),"effective_error":error})).collect())
        },
        "companion_plans" | "companion_weapon_choices" | "companion_equipment_choices" | "companion_skill_choices" => {
            if !s.planned || s.actual.build.snapshot || s.actual.build.is_reference() {
                return Err("Companion plans require an editable native planned draft.".into());
            }
            let tree=catalog::tree_for(release,&s.actual.build.class,Some(&s.actual.build.ascendancy)).map_err(|e|e.to_string())?;
            let grants=builds::drafts::equipped_companion::Grant::allocated_from_saved_route(&tree,&s.actual.build.class,&s.actual.build.ascendancy,s.actual.route.as_ref(),&cat)?;
            if s.section=="companion_plans" {
                s.page(s.actual.workspace.companion_views(&grants,&cat))
            } else {
                let owner=args.get("gem_id").and_then(Value::as_str).ok_or("Exact companion grant ID required.")?;
                let grant=grants.iter().find(|g|g.owner()==owner).ok_or("Allocate the exact companion grant first.")?;
                let rows=if s.section=="companion_weapon_choices" {
                    grant.weapon_choices(slot(args)?,q,&cat)
                } else if s.section=="companion_equipment_choices" {
                    grant.equipment_choices(slot(args)?,q,&cat)
                } else {
                    grant.skill_choices(q,&cat)
                }.map_err(|e|e.to_string())?;
                s.page(rows)
            }
        },
        "granted_skills" | "granted_support_choices" => {
            use builds::drafts::hound_grant::{HOUND_GEM,HoundGrant};
            if !s.planned || s.actual.build.snapshot || s.actual.build.is_reference(){
                return Err("Grant choices require an editable native planned draft.".into());
            }
            let tree=catalog::tree_for(release,&s.actual.build.class,Some(&s.actual.build.ascendancy)).map_err(|e|e.to_string())?;
            let proof=HoundGrant::from_saved_route(&tree,&s.actual.build.class,&s.actual.build.ascendancy,s.actual.route.as_ref(),&cat);
            let draft=&s.actual.workspace;
            let class_grants=builds::drafts::granted_command::GrantedCommand::allocated_from_saved_route(&tree,&s.actual.build.class,&s.actual.build.ascendancy,s.actual.route.as_ref(),&cat)?;
            if s.section=="granted_skills" {
                s.page(proof.into_iter().map(|p|{
                    let group=draft.hound_group_index().map(|i|&draft.loadout.groups()[i]);
                    let count=draft.reservation_count(s.set,HOUND_GEM);
                    json!({"id":HOUND_GEM,"name":"Summon Infernal Hound","capacity":p.capacity(),"base_level":draft.level.and_then(|n|calc::minions::infernal_hound_grant_level_for(&cat.skill_detail(HOUND_GEM)?,u64::from(n))),"active_count":count.filter(|n|u64::from(*n)<=p.capacity()),"saved_count":count,"supports":group.map_or(&[][..],|g|g.supports()),"ordinary_slot":false})
                }).chain(class_grants.iter().map(|p|{
                    let group=p.group_index(draft).ok().flatten().map(|i|&draft.loadout.groups()[i]);
                    json!({"origin":"ascendancy","id":p.gem(),"name":cat.gem_label(p.gem(),false),"owner_gem_id":p.owner_gem(),"node":p.node(),"owner_node":p.owner_node(),"base_level":draft.level.and_then(|n|p.base_rank(u64::from(n),&cat)),"supports":group.map_or(&[][..],|g|g.supports()),"ordinary_slot":false,"active_count":null})
                })).chain(draft.item_grant_views(s.set,&cat).into_iter().map(|r|json!({"origin":"item_granted","id":r.owner.skill_id,"name":r.skill_name,"slot":r.owner.slot.key(),"item_id":r.owner.item_id,"item_name":r.item_name,"scope":r.owner.set,"recorded_rank":r.rank,"supports":r.supports,"unique_action":r.unique_action,"ordinary_slot":false}))).collect())
            }else{
                if let Some(p)=class_grants.iter().find(|p|args.get("gem_id").and_then(Value::as_str)==Some(p.gem())) {
                    if args.contains_key("slot") || args.contains_key("item_id") { return Err("Class grants cannot have an equipment owner.".into()); }
                    let socket=lookup_pin(args,"socket")?;
                    if socket>=loadout::MAX_LINKS_PER_GROUP{return Err("Invalid support position.".into())}
                    let list=catalog::search_gems(release,catalog::Module::Supports,q).map_err(|e|e.to_string())?;
                    return Ok(s.response(s.page(list.into_iter().filter(|x|p.set_support(&mut draft.clone(),socket,Some(&x.id),&cat).is_ok()).map(|x|json!({"id":x.id,"name":x.name})).collect())));
                }
                if args.get("gem_id").and_then(Value::as_str)!=Some(HOUND_GEM){
                    let selected_slot=slot(args)?;
                    let item_id=args.get("item_id").and_then(Value::as_str).ok_or("Exact granting item ID required.")?;
                    let gem_id=args.get("gem_id").and_then(Value::as_str).ok_or("Exact granted skill ID required.")?;
                    let mut w=draft.clone();w.weapon_view=s.set;
                    let owner=w.item_grant_views(s.set,&cat).into_iter().find(|r|r.owner.slot==selected_slot&&r.owner.item_id==item_id&&r.owner.skill_id==gem_id).ok_or("Exact item grant not present.")?.owner;
                    let socket=lookup_pin(args,"socket")?;
                    if socket>=loadout::MAX_LINKS_PER_GROUP{return Err("Invalid support position.".into())}
                    let list=catalog::search_gems(release,catalog::Module::Supports,q).map_err(|e|e.to_string())?;
                    return Ok(s.response(s.page(list.into_iter().filter(|x|w.clone().set_item_grant_support(&owner,socket,Some(&x.id),&cat).is_ok()).map(|x|json!({"id":x.id,"name":x.name})).collect())));
                }
                if args.contains_key("slot") || args.contains_key("item_id") {
                    return Err("Class grants cannot have an equipment owner.".into());
                }
                let p=proof.ok_or("Allocate the exact class grant first.")?;
                let socket=lookup_pin(args,"socket")?;
                if socket>=loadout::MAX_LINKS_PER_GROUP{return Err("Invalid support position.".into())}
                let list=catalog::search_gems(release,catalog::Module::Supports,q).map_err(|e|e.to_string())?;
                s.page(list.into_iter().filter(|x|draft.clone().set_hound_support(p,socket,Some(&x.id),&cat).is_ok()).map(|x|json!({"id":x.id,"name":x.name})).collect())
            }
        }
        "support_choices" => {
            if !s.planned {
                return Err(
                    "Use planned skill choices; in-game notes are not a planning model".into(),
                );
            }
            let group = lookup_pin(args, "group")?;
            let socket = lookup_pin(args, "socket")?;
            if socket >= loadout::MAX_LINKS_PER_GROUP {
                return Err("Invalid support position".into());
            }
            let query = query(args)?;
            if s.actual.build.snapshot {
                s.page(
                    builds::gem_picker::candidates(
                        &s.actual.model,
                        builds::gem_picker::Target {
                            group,
                            socket: Some(socket),
                        },
                        query,
                    )
                    .into_iter()
                    .map(|x| json!({"id":x.id,"name":x.name}))
                    .collect(),
                )
            } else {
                let draft = &s.actual.workspace.loadout;
                let g = draft.groups().get(group).ok_or("Unknown group")?;
                if socket > g.supports().len() {
                    return Err("Fill preceding support slots first".into());
                }
                let list = catalog::search_gems(release, catalog::Module::Supports, query)
                    .map_err(|e| e.to_string())?;
                s.page(
                    list.into_iter()
                        .filter(|candidate| {
                            let next = if socket == g.supports().len() {
                                draft.add_support(group, &candidate.id, &cat)
                            } else {
                                draft.replace_support(group, socket, &candidate.id, &cat)
                            };
                            next.is_ok_and(|d| {
                                d.validate(&cat).is_ok_and(|diagnostics| {
                                    !diagnostics
                                        .iter()
                                        .any(|x| x.group == group && x.support == candidate.id)
                                })
                            })
                        })
                        .map(|x| json!({"id":x.id,"name":x.name}))
                        .collect(),
                )
            }
        }
        _ => return Err("Unknown section".into()),
    };
    Ok(s.response(o))
}

pub fn calculate(
    store: &Store,
    release: &Path,
    args: &Map<String, Value>,
) -> Result<Value, String> {
    calculate_with_condition_budget(store, release, args, crate::reports::CONDITION_BUDGET)
}

/// Preview calls share a single response envelope between two complete reports.
pub fn calculate_with_condition_budget(
    store: &Store,
    release: &Path,
    args: &Map<String, Value>,
    condition_budget: usize,
) -> Result<Value, String> {
    let s = Scope::new(store, release, args, true)?;
    if s.stale(args) {
        return Ok(stale());
    }
    let minion_options = if let Some(value) = args.get("minion_scenario") {
        if !matches!(s.section.as_str(), "skill_damage" | "conditions") || !s.planned {
            return Err(
                "Minion scenario applies only to planned skill damage or conditions.".into(),
            );
        }
        let row = value.as_object().ok_or("Invalid minion scenario.")?;
        if row.keys().any(|k| {
            !matches!(
                k.as_str(),
                "recent_player_hit"
                    | "minions_in_presence"
                    | "recent_damaging_skills"
                    | "command_ally"
                    | "minion_base_rage"
                    | "ice_armour_recipient_hit"
            )
        }) {
            return Err("Unknown minion scenario field.".into());
        }
        let boolean = |key: &str| {
            row.get(key)
                .map(|v| v.as_bool().ok_or("Invalid minion scenario flag."))
                .transpose()
                .map(|n| n.unwrap_or(false))
        };
        let command_ally = row
            .get("command_ally")
            .map(|v| -> Result<_, String> {
                let v = v.as_object().ok_or("Invalid ally context.")?;
                if v.len() != 4 {
                    return Err(
                        "Ally context requires exact maximum_life, current_life, quality and eligible_damageable_untargeted_minion."
                            .into(),
                    );
                }
                let read = |k: &str| {
                    v.get(k)
                        .and_then(Value::as_u64)
                        .ok_or("Invalid ally context field.")
                };
                let ally = calc::minion_commands::CommandAlly {
                    maximum_life: read("maximum_life")?,
                    current_life: read("current_life")?,
                    quality: u16::try_from(read("quality")?)
                        .map_err(|_| "Invalid ally quality.")?,
                    eligible_damageable_untargeted_minion: v.get("eligible_damageable_untargeted_minion").and_then(Value::as_bool).ok_or("Missing explicit ally eligibility.")?,
                };
                if !ally.valid() {
                    return Err("Invalid ally life or gem quality.".into());
                }
                Ok(ally)
            })
            .transpose()?;
        let minion_base_rage = row
            .get("minion_base_rage")
            .map(|v| {
                v.as_u64()
                    .and_then(|n| u16::try_from(n).ok())
                    .filter(|n| *n <= 10000)
                    .ok_or("Invalid explicit minion base Rage.")
            })
            .transpose()?;
        app_core::skills::validate_minion_rage(release, minion_base_rage)?;
        let ice_armour_recipient_hit = row
            .get("ice_armour_recipient_hit")
            .map(|v| {
                v.as_f64()
                    .filter(|n| n.is_finite() && (0. ..=1e9).contains(n))
                    .ok_or("Invalid explicit Ice Armour hit reference.")
            })
            .transpose()?;
        app_core::skills::validate_ice_armour_reference(release, ice_armour_recipient_hit)?;
        calc::minions::MinionOptions {
            command_ally,
            minion_base_rage,
            ice_armour_recipient_hit,
            character_attributes: None,
            recent_player_hit: boolean("recent_player_hit")?,
            minions_in_presence: boolean("minions_in_presence")?,
            recent_damaging_skills: row
                .get("recent_damaging_skills")
                .map(|v| {
                    v.as_u64()
                        .filter(|n| *n <= 100)
                        .map(|n| n as u16)
                        .ok_or("Invalid recent damaging skill count.")
                })
                .transpose()?,
        }
    } else {
        Default::default()
    };
    let condition_threshold = if let Some(value) = args.get("condition_threshold") {
        if s.section != "conditions" || !s.planned {
            return Err("Reference poise threshold applies only to planned conditions.".into());
        }
        Some(
            value
                .as_f64()
                .filter(|n| n.is_finite() && *n > 0. && *n <= 1e9)
                .ok_or("Invalid reference poise threshold")?,
        )
    } else {
        None
    };
    let condition_target = if let Some(value) = args.get("condition_target") {
        if s.section != "conditions" || !s.planned {
            return Err("Explicit target applies only to planned conditions.".into());
        }
        serde_json::from_value::<calc::conditions::scenario::Target>(value.clone())
            .map_err(|_| "Invalid condition target")?
            .validate()?
    } else {
        calc::conditions::scenario::Target::default()
    };
    use calc::conditions::conditional::{Fact, validate_facts};
    let condition_facts: Vec<Fact> = if let Some(value) = args.get("condition_facts") {
        if s.section != "conditions" || !s.planned {
            return Err("Hypothetical condition facts apply only to planned conditions.".into());
        }
        let facts: Vec<Fact> =
            serde_json::from_value(value.clone()).map_err(|_| "Unknown condition fact")?;
        if facts.len() > Fact::USER.len() || facts.iter().any(|f| !Fact::USER.contains(f)) {
            return Err("Unknown target assumption or action fact".into());
        }
        validate_facts(&facts)?;
        facts
    } else {
        vec![]
    };
    let result = if s.actual.build.is_reference() {
        unavailable("Imported reference is not a verified native calculation model")
    } else if !s.planned {
        match &s.actual.capture_stats {
            Some(v) if v["weapon_set"] == s.set_name() => {
                json!({"status":"recorded_only","sheet":v["recorded"],"scope":"Original game capture. These recorded totals do not change with manual edits."})
            }
            _ if s.actual.workspace.equipment_edits[1].is_some()
                && crate::saved_reads::SECTIONS.contains(&s.section.as_str()) =>
            {
                json!({"status":"editor_subtotal","scope":"Manual in-game equipment editor; planned gem groups and historical screenshot values are not copied.","stats":s.workspace_stats(release,&s.section,false)?})
            }
            _ => unavailable(
                "No complete in-game calculation model for this set; planned gear is not substituted",
            ),
        }
    } else if s.section == "conditions" {
        let report = if s.actual.build.snapshot {
            if s.set == 2 {
                app_core::condition_report::snapshot_selected_with_options(
                    &s.actual.model,
                    s.rows(),
                    s.actual.workspace.equipment_edits[0].as_deref(),
                    release,
                    minion_options,
                )
            } else {
                app_core::condition_report::snapshot_with_options(
                    &s.model(),
                    release,
                    minion_options,
                )
            }
        } else {
            app_core::condition_report::workspace_with_campaign_and_options(
                &s.equipment_workspace(release),
                release,
                &s.actual.build.class,
                &s.actual.build.ascendancy,
                s.actual.route.as_ref(),
                s.actual.campaign.as_ref(),
                minion_options,
            )
        };
        let report = match report {
            Ok(r) => r,
            Err(e) => return Ok(s.response(unavailable(e.to_string()))),
        };
        let pin = report.resolve_breaking_pin(condition_target)?;
        if let Some(c) = condition_target.consumption {
            let mut active = condition_facts.clone();
            if pin.is_some() && !active.contains(&Fact::EnemyPinned) {
                active.push(Fact::EnemyPinned);
            }
            c.preview(condition_target.enemy_rarity, &active)?;
        }

        let mut header = report.header_json();
        header["condition_threshold"] = json!(condition_threshold);
        header["condition_facts"] = json!(condition_facts);
        header["condition_target"] = json!(condition_target);
        if let Some(scenario) = args.get("minion_scenario") {
            header["minion_scenario"] = scenario.clone();
        }
        let total = report.groups.len();
        // Unlike other state pages, condition rows may contain substantial
        // scenario-dependent provenance. Bound the exact final envelope,
        // including the repeated header and read pins, not raw row bytes.
        return crate::reports::bounded_condition_rows(
            report
                .groups
                .iter()
                .skip(s.offset)
                .take(s.limit)
                .map(|group| {
                    group.json_with_target_and_pin(
                        condition_threshold,
                        &condition_facts,
                        condition_target,
                        pin,
                    )
                }),
            |rows| {
                let next = s.offset + rows.len();
                let mut result = header.clone();
                result["groups"] = json!({"rows":rows,"total":total,"offset":s.offset,
                    "next_offset":(next < total).then_some(next)});
                s.response(result)
            },
            condition_budget,
        )
        .map_err(str::to_string);
    } else if s.section == "skill_damage" {
        let reports = if s.actual.build.snapshot {
            {
                let fixture = builds::socket_projection::evaluate(&s.model())
                    .map_err(|e| e.to_string())?
                    .fixture;
                app_core::skills::evaluate_snapshot_groups(&fixture, release, minion_options)
            }
        } else {
            app_core::skills::evaluate_workspace_groups_with_campaign(
                &s.equipment_workspace(release),
                release,
                &s.actual.build.class,
                &s.actual.build.ascendancy,
                s.actual.route.as_ref(),
                s.actual.campaign.as_ref(),
                minion_options,
            )
            .map_err(|e| e.to_string())?
        };
        let mut rows = crate::reports::serialize_skills(&reports, None);
        for (report, row) in reports.iter().zip(&mut rows) {
            if let Some(total) = report.minion_roster_dps() {
                row["roster_dps"] =
                    json!({"count":total.count,"per_minion":total.per_minion,"total":total.total});
            }
        }
        let mut result = json!({"reports":s.page(rows),"scope":"Native modeled per-part values only; no unsupported action, target uptime, or whole-build DPS inferred. Null is not zero."});
        if let Some(scenario) = args.get("minion_scenario") {
            result["minion_scenario"] = scenario.clone();
        }
        result
    } else if !s.actual.build.snapshot {
        if s.section == "requirements" {
            unavailable(
                "Native draft requirements are individual gem records; no aggregate source report",
            )
        } else {
            s.workspace_stats(release, &s.section, false)?
        }
    } else {
        let projected =
            builds::socket_projection::evaluate(&s.model()).map_err(|e| e.to_string())?;
        let model = &projected.fixture;
        let totals = s
            .actual
            .campaign
            .as_ref()
            .map(calc::campaign::evaluate)
            .transpose()?
            .map_or_else(Default::default, |c| c.totals);
        match s.section.as_str() {
            "resources" | "spirit" => {
                match calc::recovery::evaluate_with_campaign(model, Default::default(), totals) {
                    Ok(r) => {
                        if s.section == "spirit" {
                            json!({"spirit_pool":r.spirit_total,"known_reserved":r.spirit_reserved,"available":r.spirit_unreserved,"reservations":r.reservations.iter().map(|x|json!({"name":x.name,"level":x.level,"count":x.count,"base_each":x.base_each,"reserved_each":x.reserved_each})).collect::<Vec<_>>(),"sources":r.sources})
                        } else {
                            let mut out = json!({"maximum_life":r.maximum_life,"maximum_mana":r.maximum_mana,"maximum_energy_shield":r.maximum_es,"mana_regeneration":r.mana_regen,"mana_flask_recovery":r.mana_flask,"energy_shield_recharge":r.es_recharge,"energy_shield_recharge_delay":r.es_recharge_delay,"energy_shield_regeneration":r.es_regen,"sources":r.sources});
                            let recoup = app_core::recoup::snapshot(model, release);
                            use calc::life_recoup::{Kind, Recipient};
                            for (field, kind) in [
                                ("life_recoup", Kind::GeneralLife),
                                ("elemental_life_recoup", Kind::AdditionalElementalLife),
                                ("recoup_speed", Kind::IncreasedRecoupSpeed),
                            ] {
                                out[field] = json!(
                                    recoup
                                        .as_ref()
                                        .ok()
                                        .and_then(|r| r.known(Recipient::Wearer, kind))
                                );
                                out[format!("{field}_sources")] =
                                    json!(recoup.as_ref().ok().map(|r| {
                                        r.sources
                                            .iter()
                                            .filter(|row| {
                                                row.recipient == Recipient::Wearer
                                                    && row.kind == kind
                                            })
                                            .map(|row| row.source.explanation())
                                            .collect::<Vec<_>>()
                                    }));
                            }
                            out["recoup_notes"] = match recoup {
                                Ok(r) => json!(
                                    r.excluded
                                        .iter()
                                        .map(|row| format!(
                                            "Excluded {:?}: {}",
                                            row.reason,
                                            row.source.explanation()
                                        ))
                                        .collect::<Vec<_>>()
                                ),
                                Err(e) => json!([e.to_string()]),
                            };
                            out
                        }
                    }
                    Err(e) => unavailable(e),
                }
            }
            "defences" => {
                let mut out = match calc::defences::evaluate(model, Default::default()) {
                    Ok(r) => {
                        json!({"armour":r.armour,"evasion":r.evasion,"partial":r.partial,"notes":r.notes,"sources":r.sources.iter().map(|x|json!({"source":x.source,"modifier":x.modifier,"armour":x.armour,"evasion":x.evasion})).collect::<Vec<_>>() })
                    }
                    Err(e) => {
                        json!({"armour":null,"evasion":null,"partial":true,"status":"unavailable","reason":e,"notes":[e]})
                    }
                };
                match calc::runic_ward::snapshot(model) {
                    Ok(r) => {
                        out["runic_ward"] = json!(r.maximum);
                        out["runic_ward_regeneration"] = json!(r.regeneration);
                        out["ward_sources"] = json!(r.sources);
                        out["ward_notes"] = json!(r.notes);
                    }
                    Err(e) => {
                        out["runic_ward"] = Value::Null;
                        out["runic_ward_regeneration"] = Value::Null;
                        out["ward_notes"] = json!([e]);
                    }
                }
                out
            }
            "attributes" | "resistances" | "requirements" => match calc::requirements::evaluate(
                model,
                calc::requirements::Options {
                    campaign_attributes: totals.attributes,
                    campaign_resistances: totals.resistances,
                    elemental_penalty: 0,
                },
            ) {
                Ok(r) => match s.section.as_str() {
                    "attributes" => {
                        json!({"strength":r.attributes[0],"dexterity":r.attributes[1],"intelligence":r.attributes[2],"sources":r.sources,"notes":r.notes})
                    }
                    "resistances" => {
                        json!({"resistances":(["fire","cold","lightning","chaos"]).into_iter().zip(r.resistances).map(|(name,x)|json!({"name":name,"uncapped":x.uncapped,"cap":x.cap,"effective":x.effective})).collect::<Vec<_>>(),"sources":r.sources,"notes":r.notes})
                    }
                    _ => {
                        json!({"level":r.character_level,"support_capacity":{"used":r.support_capacity.used,"available":r.support_capacity.available,"state":format!("{:?}",r.support_capacity.state)},"gems":s.page(r.gems.iter().map(|g|json!({"name":g.name,"parent":g.parent,"base_level":g.base_level,"level_required":g.character_level_required,"attribute_requirements":g.attribute_requirements,"state":format!("{:?}",g.state),"reason":g.reason})).collect())})
                    }
                },
                Err(e) => unavailable(e),
            },
            _ => return Err("Unknown calculation section".into()),
        }
    };
    Ok(s.response(result))
}

pub fn compare_schema() -> Value {
    let side = json!({"type":"object","additionalProperties":false,"properties":{"build_id":{"type":"integer","minimum":0},"source":{"type":"string","enum":["planned","in_game"]},"weapon_set":{"type":"string","enum":["I","II"]},"expected":{"type":"object"}},"required":["build_id","source","weapon_set","expected"]});
    json!({"from":side,"to":side,"section":{"type":"string","enum":["equipment","full_planned"]},"offset":{"type":"integer","minimum":0},"limit":{"type":"integer","minimum":1,"maximum":20}})
}
pub fn compare(store: &Store, release: &Path, args: &Map<String, Value>) -> Result<Value, String> {
    let schema = compare_schema();
    if !args.keys().all(|k| schema.get(k).is_some()) {
        return Err("Unknown compare field".into());
    }
    let section = args
        .get("section")
        .and_then(Value::as_str)
        .ok_or("Choose comparison section")?;
    if !matches!(section, "equipment" | "full_planned") {
        return Err("Unknown comparison section".into());
    }
    let side = |key: &str| -> Result<Scope, String> {
        let mut a = args
            .get(key)
            .and_then(Value::as_object)
            .filter(|m| {
                m.len() == 4
                    && m.keys().all(|k| {
                        matches!(
                            k.as_str(),
                            "build_id" | "source" | "weapon_set" | "expected"
                        )
                    })
            })
            .cloned()
            .ok_or("Each side requires exact build_id, source, weapon_set and expected pins")?;
        a.insert("section".into(), json!("metadata"));
        for name in ["offset", "limit"] {
            if let Some(v) = args.get(name) {
                a.insert(name.into(), v.clone());
            }
        }
        let s = Scope::new(store, release, &a, false)?;
        if s.stale(&a) {
            return Err(format!("Stale {key} read pins"));
        }
        Ok(s)
    };
    let a = side("from")?;
    let b = side("to")?;
    if a.actual.build.id == b.actual.build.id && a.source() == b.source() && a.set == b.set {
        return Err("Choose two distinct saved scopes".into());
    }
    let sections = if section == "equipment" {
        if a.actual.build.is_reference() || b.actual.build.is_reference() {
            return Ok(unavailable(
                "Reference items are not a verified comparable native loadout",
            ));
        }
        vec![app_core::build_diff::compare_recorded_gear(
            a.rows(),
            b.rows(),
        )]
    } else {
        if !a.planned
            || !b.planned
            || a.set != 1
            || b.set != 1
            || a.actual.build.id == b.actual.build.id
        {
            return Err("Full native planned comparison uses two distinct planned builds with Set I arguments; both weapon sets included".into());
        }
        app_core::build_diff::compare(store, release, [a.actual.build.id, b.actual.build.id])?
    };
    // Refuse to report a mixture of revisions after the native compare loaded
    // its independently saved fields. The comparison never mutates the store.
    if store
        .actual_read(a.actual.build.id, release)
        .map_err(|e| e.to_string())?
        .pin
        != a.actual.pin
        || store
            .actual_read(b.actual.build.id, release)
            .map_err(|e| e.to_string())?
            .pin
            != b.actual.pin
    {
        return Ok(stale());
    }
    let rows=sections.into_iter().flat_map(|s|{let name=s.name;let mut rows=s.changes.into_iter().map(|d|json!({"section":name,"row":d.row,"field":d.field,"before":d.before,"after":d.after})).collect::<Vec<_>>();rows.extend(s.unavailable.into_iter().map(|why|json!({"section":name,"unavailable":why})));rows}).collect();
    Ok(
        json!({"status":"compared","from":a.actual.pin,"to":b.actual.pin,"section":section,"changes":a.page(rows),"scope":"Native recorded inputs, no hypothetical aggregate DPS"}),
    )
}

pub fn explain_schema() -> Value {
    let mut schema = calc_schema();
    let map = schema.as_object_mut().expect("schema object");
    map.remove("section");
    map.remove("offset");
    map.remove("limit");
    map.remove("condition_threshold");
    map.remove("condition_facts");
    map.remove("condition_target");
    map.insert("stat".into(),json!({"type":"string","enum":["strength","dexterity","intelligence","maximum_life","maximum_mana","mana_regeneration","mana_flask_recovery","life_recoup","elemental_life_recoup","recoup_speed","energy_shield","energy_shield_recharge","energy_shield_recharge_delay","energy_shield_regeneration","armour","evasion","runic_ward","runic_ward_regeneration","spirit_pool","known_spirit_reservation","available_spirit","fire_resistance_contribution","cold_resistance_contribution","lightning_resistance_contribution","chaos_resistance_contribution"]}));
    schema
}
pub fn explain(store: &Store, release: &Path, args: &Map<String, Value>) -> Result<Value, String> {
    let schema = explain_schema();
    if !args.keys().all(|k| schema.get(k).is_some()) {
        return Err("Unknown saved-stat field".into());
    }
    let stat = args
        .get("stat")
        .and_then(Value::as_str)
        .ok_or("Choose a stat")?;
    if !schema["stat"]["enum"]
        .as_array()
        .is_some_and(|s| s.iter().any(|x| x == stat))
    {
        return Err("Unsupported saved stat".into());
    }
    let section = match stat {
        "strength" | "dexterity" | "intelligence" => "attributes",
        "armour" | "evasion" | "runic_ward" | "runic_ward_regeneration" => "defences",
        "spirit_pool" | "known_spirit_reservation" | "available_spirit" => "spirit",
        s if s.ends_with("resistance_contribution") => "resistances",
        _ => "resources",
    };
    let mut request = args.clone();
    request.remove("stat");
    request.insert("section".into(), json!(section));
    let s = Scope::new(store, release, &request, true)?;
    if s.stale(args) {
        return Ok(stale());
    }
    let output = if s.planned && !s.actual.build.snapshot {
        s.workspace_stats(release, stat, true)?
    } else if !s.planned {
        let key = match stat {
            "strength" => "str",
            "dexterity" => "dex",
            "intelligence" => "int",
            "maximum_life" => "life",
            "maximum_mana" => "mana",
            "energy_shield" => "es",
            "armour" => "armour",
            "evasion" => "evasion",
            "runic_ward" => "ward",
            "spirit_pool" => "spirit",
            "available_spirit" => "spiritFree",
            _ => "",
        };
        match &s.actual.capture_stats {
            Some(c)
                if c["weapon_set"] == s.set_name()
                    && !key.is_empty()
                    && c["recorded"]["stats"][key].is_number() =>
            {
                json!({"status":"recorded_only","value":c["recorded"]["stats"][key],"source":c["recorded"]["captured"],"scope":"Original screenshot; manual edits do not change this recorded observation"})
            }
            _ if s.actual.workspace.equipment_edits[1].is_some() => {
                json!({"status":"editor_subtotal","scope":"Manual in-game equipment editor, not screenshot","stat":s.workspace_stats(release,stat,true)?})
            }
            _ => unavailable("No original screenshot evidence for this stat and set"),
        }
    } else {
        let report = calculate(store, release, &request)?;
        if report["status"] != "read" {
            return Ok(report);
        }
        let r = &report["output"];
        let value = if stat.ends_with("resistance_contribution") {
            let name = stat.split('_').next().unwrap_or("");
            r["resistances"]
                .as_array()
                .and_then(|a| a.iter().find(|r| r["name"] == name))
                .map(|r| r["uncapped"].clone())
                .unwrap_or_default()
        } else {
            let field = match stat {
                "energy_shield" => "maximum_energy_shield",
                "known_spirit_reservation" => "known_reserved",
                "available_spirit" => "available",
                _ => stat,
            };
            r[field].clone()
        };
        let recoup_stat = matches!(
            stat,
            "life_recoup" | "elemental_life_recoup" | "recoup_speed"
        );
        if recoup_stat {
            json!({"status":if value.is_null() {"unavailable"} else {"verified_subtotal"},
                "value":value,"unit":"percentage_points","sources":r[format!("{stat}_sources")],
                "notes":r["recoup_notes"],"evidence_scope":"life_recoup_section",
                "scope":"Known player modifiers only; no recovery rate or uptime inferred."})
        } else if value.is_null() {
            if stat.starts_with("runic_ward") {
                json!({"status":"unavailable","reason":"Ward inputs are not fully verified","notes":r["ward_notes"],"sources":r["ward_sources"]})
            } else if r["status"] == "unavailable" {
                r.clone()
            } else {
                unavailable("Native snapshot section does not provide this stat")
            }
        } else {
            json!({"status":"verified_subtotal","value":value,"sources":if stat.starts_with("runic_ward") {&r["ward_sources"]} else {&r["sources"]},"notes":if stat.starts_with("runic_ward") {&r["ward_notes"]} else {&r["notes"]},"evidence_scope":"native_snapshot_section","scope":"Native snapshot section sources, not a separately apportioned list of contributors to only this stat. Resistance values before any unrecorded area penalty; caps/effective values available in resistances section."})
        }
    };
    Ok(
        json!({"status":"explained","build_id":s.actual.build.id,"source":s.source(),"weapon_set":s.set_name(),"expected":s.actual.pin,"stat":stat,"output":output}),
    )
}
