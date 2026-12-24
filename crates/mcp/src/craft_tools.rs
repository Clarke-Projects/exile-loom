//! Stateless, read-only MCP facade over the native workbench. Portable checked
//! documents may be submitted separately through the owner-approved build
//! proposal API. Never open caller-provided paths or mutate a scratch/store.
use crafting::workbench::{
    self as bench, ActiveSideOmen, Affix, CurrencyEvidence, Excluded, Exclusion, ExtendedOperation,
    Hazard, HazardScope, Item, Operation, Pool, Provenance, Rarity, RecordedAffix, RollBound, Side,
    hazard_outcomes::{self, OmenScenario},
    portable,
    recipe::{self, Action, Recipe, Step},
};
use serde_json::{Map, Value, json};
use std::path::Path;

type Result<T> = std::result::Result<T, String>;
const NAMES: [&str; 6] = [
    "craft_base_pool",
    "craft_prepare_item",
    "craft_preview",
    "craft_choose",
    "craft_replay",
    "craft_hazard",
];
pub fn handles(name: &str) -> bool {
    NAMES.contains(&name)
}

fn tool(name: &str, description: &str, properties: Value, required: Value) -> Value {
    json!({"name":name,"description":description,
        "inputSchema":{"type":"object","properties":properties,"required":required,"additionalProperties":false},
        "annotations":{"readOnlyHint":true,"destructiveHint":false,"idempotentHint":true,"openWorldHint":false}})
}

pub fn tools() -> Vec<Value> {
    let exact_id = json!({"type":"string","minLength":1,"maxLength":250});
    let item = json!({"type":"object","description":"Exact native portable ordinary item document (from craft_base_pool, craft_choose or a checked native workbench export)."});
    let operation = json!({"type":"string","enum":["exalted","regal","transmutation","augmentation","annulment","chaos"]});
    let query = json!({"type":"string","minLength":1,"maxLength":160,"description":"Optional case-insensitive substring in row ID or display text."});
    let offset = json!({"type":"integer","minimum":0,"maximum":10000,"default":0});
    let limit = json!({"type":"integer","minimum":1,"maximum":20,"default":10});
    let exact_affix = json!({"type":"object","properties":{"id":exact_id,"rolls":{"type":"array","minItems":1,"maxItems":16,"items":{"type":"integer","minimum":-1000000,"maximum":1000000}}},"required":["id","rolls"],"additionalProperties":false});
    let saved_recipe =
        json!({"type":"object","description":"Exact native ordinary recipe document."});
    vec![
        tool(
            "craft_base_pool",
            "Read the pinned base-specific ordinary affix pool (eligible rows, exact native roll order and bounds). Prepare an empty Normal scratch. Results are not currency odds.",
            json!({"base_id":exact_id,"item_level":{"type":"integer","minimum":1,"maximum":100},"side":{"type":"string","enum":["prefix","suffix"]},"query":query,"offset":offset,"limit":limit}),
            json!(["base_id", "item_level"]),
        ),
        tool(
            "craft_prepare_item",
            "Prepare and validate an exact planned ordinary item from a pinned base, rarity and selected rolls. No currency recipe, server outcome, or saved-build mutation is implied. Returns a portable item and verified stat rows.",
            json!({"base_id":exact_id,"item_level":{"type":"integer","minimum":1,"maximum":100},
                "rarity":{"type":"string","enum":["normal","magic","rare"]},
                "explicits":{"type":"array","maxItems":6,"items":exact_affix}}),
            json!(["base_id", "item_level", "rarity", "explicits"]),
        ),
        tool(
            "craft_preview",
            "Preview ordinary native currency eligibility for a portable scratch item. For Chaos first get removals, then preview with remove_id. Candidate rows are checked branches, not server odds.",
            json!({"item":item,"operation":operation,"remove_id":exact_id,"section":{"type":"string","enum":["additions","excluded","withheld"],"default":"additions"},"query":query,"offset":offset,"limit":limit}),
            json!(["item", "operation"]),
        ),
        tool(
            "craft_choose",
            "Select one exact legal ordinary currency branch on a copy, or one verified singleton-side Omen Annulment. Returns a portable item and checked recipe. Optional previous_recipe must replay exactly to this input item. No inventory or saved build changes.",
            json!({"item":item,"operation":operation,"remove_id":exact_id,
                "add":exact_affix,
                "active_omen":{"type":"string","enum":["sinistral_annulment","dextral_annulment"],"description":"Explicit sole-active-Omen scenario; only for Annulment with one affix on that side. The removal is derived by the native rules."},
                "previous_recipe":saved_recipe}),
            json!(["item", "operation"]),
        ),
        tool(
            "craft_replay",
            "Validate an exact native recipe including its final portable item. Return the checked result and currency counts only after all steps match. No inventory, disk or build changes.",
            json!({"recipe":saved_recipe}),
            json!(["recipe"]),
        ),
        tool(
            "craft_hazard",
            "Inspect pinned Vaal, Chance or Architect evidence and conditional consequence families. Optionally select the exact terminal consequence of hypothetical destruction with explicit no active Omen. No target eligibility, odds, random outcome, portable post-hazard item or build mutation is asserted. State flags must be explicit, on top of a verified ordinary item document.",
            json!({"item":item,"hazard":{"type":"string","enum":["vaal","chance","architect"]},
                "corrupted":{"type":"boolean"},"mirrored":{"type":"boolean"},"special_or_unknown_state":{"type":"boolean"},
                "active_omen":{"type":"string","enum":["none","chance_protection"],"description":"Explicit hypothetical assumption about sole active Omen, not observed inventory."},
                "select_outcome":{"type":"string","enum":["destroyed"],"description":"Non-applicable terminal consequence only, conditional on server acceptance and selection. Requires active_omen=none."},
                "offset":offset,"limit":limit}),
            json!([
                "item",
                "hazard",
                "corrupted",
                "mirrored",
                "special_or_unknown_state"
            ]),
        ),
    ]
}

fn no_extra(args: &Map<String, Value>, keys: &[&str]) -> Result<()> {
    if args.keys().any(|k| !keys.contains(&k.as_str())) {
        return Err("Unexpected craft tool argument.".into());
    }
    Ok(())
}
fn id(value: &Value) -> Result<&str> {
    value
        .as_str()
        .filter(|s| {
            !s.is_empty()
                && s.len() <= 250
                && s.bytes()
                    .all(|c| c.is_ascii_alphanumeric() || matches!(c, b'_' | b'/' | b'-' | b':'))
        })
        .ok_or_else(|| "Expected an exact native ID.".into())
}
fn optional_id<'a>(args: &'a Map<String, Value>, key: &str) -> Result<Option<&'a str>> {
    args.get(key).map(id).transpose()
}
fn required<'a>(args: &'a Map<String, Value>, key: &str) -> Result<&'a Value> {
    args.get(key).ok_or_else(|| format!("Missing {key}."))
}
fn page(args: &Map<String, Value>, mut rows: Vec<Value>) -> Result<Value> {
    if let Some(q) = args.get("query") {
        let q = q
            .as_str()
            .filter(|s| !s.trim().is_empty() && s.len() <= 160 && !s.chars().any(char::is_control))
            .ok_or("Invalid candidate query.")?
            .to_lowercase();
        rows.retain(|row| {
            ["id", "text"].iter().any(|key| {
                row[*key]
                    .as_str()
                    .is_some_and(|s| s.to_lowercase().contains(&q))
            })
        });
    }
    let search = |key, default, min, max| -> Result<usize> {
        args.get(key)
            .map_or(Some(default), Value::as_u64)
            .filter(|n| (min..=max).contains(n))
            .map(|n| n as usize)
            .ok_or_else(|| format!("Invalid pagination {key}."))
    };
    let offset = search("offset", 0, 0, 10000)?;
    let limit = search("limit", 10, 1, 20)?;
    let total = rows.len();
    let next = offset + limit;
    Ok(
        json!({"offset":offset,"total":total,"next_offset":(next < total).then_some(next),
        "rows":rows.into_iter().skip(offset).take(limit).collect::<Vec<_>>()}),
    )
}
fn side(s: Side) -> &'static str {
    match s {
        Side::Prefix => "prefix",
        Side::Suffix => "suffix",
    }
}
fn rarity(r: Rarity) -> &'static str {
    match r {
        Rarity::Normal => "normal",
        Rarity::Magic => "magic",
        Rarity::Rare => "rare",
        Rarity::Unique => "unique",
    }
}
fn rolls(b: &[RollBound]) -> Vec<Value> {
    b.iter()
        .map(|r| json!({"stat_id":r.stat_id,"min":r.min,"max":r.max}))
        .collect()
}
fn affix(a: &Affix) -> Value {
    json!({"id":a.id,"text":a.text,"side":side(a.side),"family":a.family,"groups":a.groups,
        "item_level":a.item_level,"roll_bounds":a.rolls.as_ref().map(|r| rolls(r)),
        "can_choose_exact":a.can_choose_record()})
}
fn recorded(r: &RecordedAffix) -> Value {
    json!({"id":r.id,"rolls":r.rolls})
}
fn exclusion(e: &Exclusion) -> Value {
    match e {
        Exclusion::ItemLevel { required } => json!({"kind":"item_level","required":required}),
        Exclusion::SlotsFull(s) => json!({"kind":"slots_full","side":side(*s)}),
        Exclusion::AlreadyPresent => json!({"kind":"already_present"}),
        Exclusion::ConflictingFamily(s) => json!({"kind":"family_conflict","family":s}),
        Exclusion::ConflictingGroup(s) => json!({"kind":"group_conflict","group":s}),
        Exclusion::NativeTagIneligible => json!({"kind":"native_tag_ineligible"}),
        Exclusion::UnverifiedNativeEligibility => json!({"kind":"unverified_native_eligibility"}),
    }
}
fn excluded(e: &Excluded) -> Value {
    json!({"id":e.id,"side":side(e.side),"reasons":e.why.iter().map(exclusion).collect::<Vec<_>>()})
}
fn currency(e: &CurrencyEvidence) -> Value {
    json!({"id":e.native_id,"name":e.name,"description":e.description,"help":e.help})
}
fn provenance(p: &Provenance) -> Value {
    json!({"ruleset":p.ruleset,"dataset":p.dataset,"native_pool":p.native_pool_id,"currency":currency(&p.currency)})
}
fn checked<T, E: std::fmt::Display>(r: std::result::Result<T, E>) -> Result<T> {
    r.map_err(|e| e.to_string())
}
fn verified_rolls(item: &Item, pool: &Pool) -> Result<Vec<Value>> {
    Ok(checked(portable::rows(item, pool))?
        .iter()
        .map(|r| json!({"id":r.modifier,"text":r.text,"stats":r.stats}))
        .collect())
}
fn pool_context(p: &Pool) -> Value {
    json!({"dataset":catalog::DATASET,"native_pool":p.native_pool_id,"base_id":p.base_id,
        "base_name":p.base_name,"category":p.category,"currency_scenario_supported":bench::supported_category(&p.category)})
}
fn scenario(p: &Pool) -> Result<()> {
    if !bench::supported_category(&p.category) {
        return Err("This base has an ordinary planning pool but is outside the native crafting currency scenario scope.".into());
    }
    Ok(())
}
fn ordinary(args: &Map<String, Value>, release: &Path) -> Result<(Item, Pool)> {
    checked(portable::validate(required(args, "item")?, release))
}
fn action(args: &Map<String, Value>) -> Result<Action> {
    match required(args, "operation")?.as_str() {
        Some("exalted") => Ok(Action::Standard(Operation::Exalted)),
        Some("regal") => Ok(Action::Standard(Operation::Regal)),
        Some("transmutation") => Ok(Action::Extended(ExtendedOperation::Transmutation)),
        Some("augmentation") => Ok(Action::Extended(ExtendedOperation::Augmentation)),
        Some("annulment") => Ok(Action::Extended(ExtendedOperation::Annulment)),
        Some("chaos") => Ok(Action::Extended(ExtendedOperation::Chaos)),
        _ => Err("Invalid ordinary crafting operation.".into()),
    }
}
fn parse_add(v: &Value) -> Result<RecordedAffix> {
    let m = v.as_object().ok_or("Malformed exact addition.")?;
    no_extra(m, &["id", "rolls"])?;
    let id = id(required(m, "id")?)?.to_owned();
    let rolls = required(m, "rolls")?
        .as_array()
        .filter(|r| (1..=16).contains(&r.len()))
        .ok_or("Missing exact roll vector.")?
        .iter()
        .map(|r| {
            r.as_i64()
                .filter(|v| (-1000000..=1000000).contains(v))
                .ok_or("Invalid roll number.")
        })
        .collect::<std::result::Result<Vec<_>, _>>()?;
    Ok(RecordedAffix { id, rolls })
}
fn base_pool(args: &Map<String, Value>, release: &Path) -> Result<Value> {
    no_extra(
        args,
        &["base_id", "item_level", "side", "query", "offset", "limit"],
    )?;
    let base = id(required(args, "base_id")?)?;
    let level = required(args, "item_level")?
        .as_u64()
        .filter(|n| (1..=100).contains(n))
        .ok_or("Invalid item level.")? as u16;
    let selected_side = match args.get("side") {
        None => None,
        Some(v) if v == "prefix" => Some(Side::Prefix),
        Some(v) if v == "suffix" => Some(Side::Suffix),
        _ => return Err("Invalid modifier side.".into()),
    };
    let pool = checked(Pool::load(release, base))?;
    let rows = pool
        .natural_affixes()
        .filter(|a| a.item_level <= level && selected_side.is_none_or(|s| a.side == s))
        .map(affix)
        .collect();
    let item = Item::ordinary(base, level, Rarity::Normal, Vec::new());
    Ok(
        json!({"context":pool_context(&pool),"item":checked(portable::encode(&item,&pool))?,
        "affixes":page(args,rows)?,"verified_server_odds":false}),
    )
}
fn prepare_item(args: &Map<String, Value>, release: &Path) -> Result<Value> {
    no_extra(args, &["base_id", "item_level", "rarity", "explicits"])?;
    let base = id(required(args, "base_id")?)?;
    let level = required(args, "item_level")?
        .as_u64()
        .filter(|n| (1..=100).contains(n))
        .ok_or("Invalid item level.")? as u16;
    let rarity = match required(args, "rarity")?.as_str() {
        Some("normal") => Rarity::Normal,
        Some("magic") => Rarity::Magic,
        Some("rare") => Rarity::Rare,
        _ => {
            return Err(
                "Only ordinary Normal, Magic and Rare planning items are supported.".into(),
            );
        }
    };
    let explicits = required(args, "explicits")?
        .as_array()
        .filter(|r| r.len() <= 6)
        .ok_or("Invalid ordinary explicit count.")?
        .iter()
        .map(parse_add)
        .collect::<Result<Vec<_>>>()?;
    let pool = checked(Pool::load(release, base))?;
    let item = Item::ordinary(base, level, rarity, explicits);
    Ok(
        json!({"status":"checked_planned_item","context":pool_context(&pool),"item":checked(portable::encode(&item,&pool))?,
        "verified_rolls":verified_rolls(&item,&pool)?,"recipe":null,"verified_server_odds":false,"applied_to_build":false}),
    )
}
fn preview(args: &Map<String, Value>, release: &Path) -> Result<Value> {
    no_extra(
        args,
        &[
            "item",
            "operation",
            "remove_id",
            "section",
            "query",
            "offset",
            "limit",
        ],
    )?;
    let (item, pool) = ordinary(args, release)?;
    scenario(&pool)?;
    let remove = optional_id(args, "remove_id")?;
    let section = args
        .get("section")
        .map_or(Some("additions"), Value::as_str)
        .filter(|s| ["additions", "excluded", "withheld"].contains(s))
        .ok_or("Invalid preview section.")?;
    let (additions, exclusions, withheld, removals, selected, evidence, result_rarity) =
        match action(args)? {
            Action::Standard(op) => {
                if remove.is_some() {
                    return Err("This operation cannot remove an affix.".into());
                }
                let p = checked(bench::preview(&pool, &item, op))?;
                (
                    p.candidates,
                    p.excluded,
                    Vec::new(),
                    Vec::new(),
                    None,
                    p.provenance,
                    p.result_rarity,
                )
            }
            Action::Extended(op) => {
                let p = checked(bench::preview_extended(&pool, &item, op, remove))?;
                (
                    p.additions,
                    p.excluded,
                    p.withheld_repeat_candidates,
                    p.removals,
                    p.removal_selected,
                    p.provenance,
                    p.result_rarity,
                )
            }
            Action::SingletonOmenAnnulment(_) => return Err("Invalid preview action.".into()),
        };
    let counts =
        json!({"additions":additions.len(),"excluded":exclusions.len(),"withheld":withheld.len()});
    let rows = match section {
        "additions" => additions.iter().map(affix).collect(),
        "excluded" => exclusions.iter().map(excluded).collect(),
        _ => withheld.iter().map(affix).collect(),
    };
    Ok(
        json!({"context":pool_context(&pool),"provenance":provenance(&evidence),
        "result_rarity":rarity(result_rarity),"removals":removals.iter().map(recorded).collect::<Vec<_>>(),
        "removal_selected":selected.as_ref().map(recorded),"counts":counts,"section":section,
        "candidates":page(args,rows)?,"verified_server_odds":false}),
    )
}
fn choose(args: &Map<String, Value>, release: &Path) -> Result<Value> {
    no_extra(
        args,
        &[
            "item",
            "operation",
            "remove_id",
            "add",
            "active_omen",
            "previous_recipe",
        ],
    )?;
    let (item, pool) = ordinary(args, release)?;
    scenario(&pool)?;
    let remove = optional_id(args, "remove_id")?;
    let add = args.get("add").map(parse_add).transpose()?;
    let action = action(args)?;
    let (after, step) = if let Some(omen) = args.get("active_omen") {
        if action != Action::Extended(ExtendedOperation::Annulment)
            || remove.is_some()
            || add.is_some()
        {
            return Err(
                "Singleton Omen requires Annulment without an explicit addition or removal.".into(),
            );
        }
        let omen = match omen.as_str() {
            Some("sinistral_annulment") => ActiveSideOmen::SinistralAnnulment,
            Some("dextral_annulment") => ActiveSideOmen::DextralAnnulment,
            _ => return Err("Unsupported sole-active-Omen scenario.".into()),
        };
        let b = checked(bench::singleton_omen_annulment(&pool, &item, omen))?;
        (
            b.after,
            Step {
                action: Action::SingletonOmenAnnulment(omen),
                removed: Some(b.removed),
                added: None,
            },
        )
    } else {
        match action {
            Action::Standard(op) => {
                let add = add
                    .as_ref()
                    .filter(|_| remove.is_none())
                    .ok_or("This operation requires an addition only.")?;
                let b = checked(bench::choose_branch(&pool, &item, op, &add.id, &add.rolls))?;
                (
                    b.after,
                    Step {
                        action,
                        removed: None,
                        added: Some(b.added),
                    },
                )
            }
            Action::Extended(op) => {
                let b = checked(bench::choose_extended(
                    &pool,
                    &item,
                    op,
                    remove,
                    add.as_ref().map(|a| (a.id.as_str(), a.rolls.as_slice())),
                ))?;
                (
                    b.after,
                    Step {
                        action,
                        removed: b.removed,
                        added: b.added,
                    },
                )
            }
            Action::SingletonOmenAnnulment(_) => return Err("Invalid choice action.".into()),
        }
    };
    let mut recipe = if let Some(v) = args.get("previous_recipe") {
        let prior = checked(recipe::validate(v, release))?;
        if prior.frames.last() != Some(&item) {
            return Err("Previous recipe final item differs from current scratch.".into());
        }
        prior.recipe
    } else {
        Recipe {
            start: item,
            steps: Vec::new(),
        }
    };
    recipe.steps.push(step);
    let doc = checked(recipe::encode(&recipe, &pool, &after))?;
    let (_, spend) = checked(recipe.replay_with_spend(&pool))?;
    Ok(
        json!({"status":"selected_checked_branch","item":checked(portable::encode(&after,&pool))?,
        "recipe":doc,"verified_rolls":verified_rolls(&after,&pool)?,"currency_counts":spend,"verified_server_odds":false,"applied_to_build":false}),
    )
}
fn replay(args: &Map<String, Value>, release: &Path) -> Result<Value> {
    no_extra(args, &["recipe"])?;
    let replayed = checked(recipe::validate(required(args, "recipe")?, release))?;
    scenario(&replayed.pool)?;
    let final_item = replayed.frames.last().ok_or("Recipe returned no frames.")?;
    Ok(
        json!({"status":"replayed","item":checked(portable::encode(final_item,&replayed.pool))?,
        "verified_rolls":verified_rolls(final_item,&replayed.pool)?,"currency_counts":replayed.spend,"steps":replayed.recipe.steps.len(),"verified_server_odds":false,"applied_to_build":false}),
    )
}
fn hazard(args: &Map<String, Value>, release: &Path) -> Result<Value> {
    no_extra(
        args,
        &[
            "item",
            "hazard",
            "corrupted",
            "mirrored",
            "special_or_unknown_state",
            "active_omen",
            "select_outcome",
            "offset",
            "limit",
        ],
    )?;
    let (mut item, pool) = ordinary(args, release)?;
    scenario(&pool)?;
    let flag = |k| -> Result<bool> {
        required(args, k)?
            .as_bool()
            .ok_or_else(|| format!("{k} must be bool."))
    };
    item.corrupted = flag("corrupted")?;
    item.mirrored = flag("mirrored")?;
    item.special_or_unknown_state = flag("special_or_unknown_state")?;
    let hazard = match required(args, "hazard")?.as_str() {
        Some("vaal") => Hazard::Vaal,
        Some("chance") => Hazard::Chance,
        Some("architect") => Hazard::Architect,
        _ => return Err("Unsupported hazard.".into()),
    };
    let omen = match args.get("active_omen").map(Value::as_str) {
        None => OmenScenario::Unspecified,
        Some(Some("none")) => OmenScenario::NoActiveOmen,
        Some(Some("chance_protection")) => OmenScenario::SoleChanceProtection,
        _ => return Err("Unsupported hazard Omen scenario.".into()),
    };
    let consequences = hazard_outcomes::inspect(&pool, &item, hazard, omen)?;
    let conditional_outcomes: Vec<Value> = consequences
        .outcomes
        .iter()
        .map(|o| {
            json!({
                "id":o.id,"label":o.label,"consequence":o.consequence,"item_survives":o.survives,
                "exact_result_available":!o.survives,
            })
        })
        .collect();
    let selected_preview = match args.get("select_outcome").map(Value::as_str) {
        None => Value::Null,
        Some(Some("destroyed")) => {
            let terminal = hazard_outcomes::preview_destruction(&pool, &item, hazard, omen)?;
            json!({"status":"conditional_terminal_consequence","outcome":terminal.outcome.id,
                "condition":terminal.note,"item_survives":false,"item":Value::Null,
                "server_target_eligibility":Value::Null,"recipe":Value::Null,
                "applied_to_build":false,"sampled":false})
        }
        _ => return Err("Unsupported hazard outcome selection.".into()),
    };
    let evidence = bench::hazard_evidence(&pool, hazard);
    let (status,reason,rows) = match bench::inspect_hazard(&pool,&item,hazard) {
        HazardScope::Blocked(reason) => ("blocked",reason,Vec::new()),
        HazardScope::Unverified(reason) => ("unverified",reason.into(),Vec::new()),
        HazardScope::CorruptionReferences(rows) => ("reference_only","Base-tag and level matched records, not confirmed currency outcomes.".into(),
            rows.iter().map(|r|json!({"id":r.id,"text":r.text,"item_level":r.required_level,"matching_tag":r.matching_tag,"roll_bounds":rolls(&r.stats)})).collect()),
    };
    Ok(
        json!({"context":pool_context(&pool),"status":status,"reason":reason,"currency":currency(&evidence.currency),
        "known":evidence.known,"unverified":evidence.unverified,"references":page(args,rows)?,
        "conditional_outcomes":conditional_outcomes,"conditional_scope":consequences.note,
        "protection_source":consequences.protection.as_ref().map(currency),
        "outcome_ruleset":hazard_outcomes::RULESET,"selected_preview":selected_preview,
        "verified_server_odds":false,"server_target_eligibility":Value::Null,"applied_to_build":false}),
    )
}

pub fn call(name: &str, args: &Map<String, Value>, release: &Path) -> Result<Value> {
    let verified = checked(catalog::verify_rule_catalog(release))?;
    let mut result = match name {
        "craft_base_pool" => base_pool(args, release),
        "craft_prepare_item" => prepare_item(args, release),
        "craft_preview" => preview(args, release),
        "craft_choose" => choose(args, release),
        "craft_replay" => replay(args, release),
        "craft_hazard" => hazard(args, release),
        _ => Err("Unknown crafting tool.".into()),
    }?;
    result["catalog_release"] = json!(verified.snapshot());
    Ok(result)
}
