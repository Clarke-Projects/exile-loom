use serde_json::{Value, json};
type R = Result<Value, &'static str>;
pub const SECTIONS: &[&str] = &[
    "entangle",
    "skill_damage",
    "conditions",
    "recovery",
    "minions",
    "requirements",
    "defences",
    "freeze",
    "thrashing_vines",
    "thunderstorm",
];

fn bundled_plan() -> Value {
    builds::Build::original().model(calc::planned())
}

pub fn profile() -> Value {
    let v = bundled_plan();
    json!({
        "scope":"Bundled planned build, not a live game or personal save.",
        "name":v["name"],"class":v["character_class"],"ascendancy":v["ascendancy"],
        "level":v["level"],"ruleset":v["catalog"],"treeRevision":v["tree_revision"],
        "equipment":v["items"],"skills":v["gems"],"tree":v["tree"],"instill":v["instill"]
    })
}
fn hit(h: &calc::minions::Hit) -> Value {
    json!({"minimum":h.minimum,"maximum":h.maximum,"average":h.average,
        "critChance":h.crit_chance,"criticalDamageBonus":h.crit_bonus,
        "damageTypes":h.damage_types})
}
pub fn calculations(
    section: &str,
    native_catalog: Option<&std::path::Path>,
    target: Option<calc::target_hit::Defences>,
) -> R {
    let v = bundled_plan();
    let selected = native_catalog
        .map(catalog::verify_rule_catalog)
        .transpose()
        .map_err(|_| "Selected native catalog failed verification.")?;
    let native_projection = matches!(section, "skill_damage" | "conditions") && selected.is_some();
    // Legacy specialized reports use compiled baseline evidence. They are
    // historically useful, but must never claim current-source calculations.
    let result = match section {
        "skill_damage" => skill_damage(&v, native_catalog, target),
        "conditions" => app_core::condition_report::snapshot(
            &v,
            native_catalog.ok_or("Native catalog required for conditions.")?,
        )
        .map_err(|_| "Condition inputs unavailable.")?
        .json(),
        "entangle" => {
            let r = calc::evaluate(&v)?;
            json!({"effectiveLevel":r.effective,"fissureTooltipDps":r.dps,
                "manaPerCast":r.mana_per_cast,"manaPerSecond":r.mana_per_second,
                "hitMinimum":r.low,"hitMaximum":r.high,"critChance":r.crit,
                "castsPerSecond":r.cast_rate,"sources":r.sources,
                "scope":"Modeled self-cast tooltip, not sustained boss DPS."})
        }
        "recovery" => {
            let r = calc::recovery::evaluate(&v, Default::default())?;
            let reservations:Vec<_>=r.reservations.iter().map(|x|json!({
                "name":x.name,"level":x.level,"count":x.count,"baseEach":x.base_each,"reservedEach":x.reserved_each
            })).collect();
            json!({"maximumLife":r.maximum_life,"intelligence":r.intelligence,"maximumMana":r.maximum_mana,
                "maximumEnergyShield":r.maximum_es,"manaRegenerationPerSecond":r.mana_regen,
                "flaskManaPerSecond":r.mana_flask,"esRechargePerSecond":r.es_recharge,
                "esRechargeDelaySeconds":r.es_recharge_delay,"esRegenerationPerSecond":r.es_regen,
                "spiritTotal":r.spirit_total,"spiritReserved":r.spirit_reserved,"spiritUnreserved":r.spirit_unreserved,
                "baseSpiritReservation":r.known_base_reservation,"reservationBreakdown":reservations,"sources":r.sources})
        }
        "minions" => {
            let r = calc::minions::evaluate(&v, Default::default())?;
            let basic:Vec<_>=r.basic_actions.iter().map(|a|json!({
                "name":a.name,"action":a.action,"effectiveLevel":a.effective_level,
                "attack":a.attack,"hit":hit(&a.hit),"actionsPerSecond":a.action_rate,"dpsPerMinion":a.dps_per_minion,
                "count":a.count,"sources":a.sources})).collect();
            let magus=r.magus.as_ref().map(|m|{
                let spells:Vec<_>=m.spells.iter().map(|s|{
                    let parts:Vec<_>=s.parts.iter().map(|p|json!({"name":p.name,"hit":hit(&p.hit)})).collect();
                    json!({"name":s.name,"effectiveLevel":s.effective_level,"manaPerCast":s.mana_per_cast,
                        "parts":parts,"sources":s.sources})
                }).collect();
                json!({"effectiveLevel":m.effective_level,"distinctSpells":m.distinct_spells,
                    "morePerRosterPercent":m.more_per_roster_percent,"spells":spells,"sources":m.sources})
            });
            json!({"basicActions":basic,"magus":magus,
                "scope":"Magus per-hit/per-cast only. No inferred AI cadence or sustained DPS."})
        }
        "thrashing_vines" | "thunderstorm" => {
            use calc::spell_parts::{self, PlayerSpell};
            let which = if section == "thrashing_vines" {
                PlayerSpell::ThrashingVines
            } else {
                PlayerSpell::Thunderstorm
            };
            let r = spell_parts::evaluate(&v, which)?;
            let two = |range: spell_parts::Range| json!([range.low, range.high]);
            let summary = |h: &spell_parts::Hit| {
                json!({
                    "hitRange":two(h.total),"physical":two(h.physical),"fire":two(h.fire),"cold":two(h.cold),"lightning":two(h.lightning),"chaos":two(h.chaos),
                    "averageHitWithCriticals":h.expected_average,"averageHitWithoutCriticals":h.crit_free_average
                })
            };
            json!({"part":r.part,"effectiveLevel":r.effective_level,"normal":summary(&r.normal),
                "overgrown":r.overgrown.as_ref().map(summary),"baseHit":two(r.base),"manaPerUse":r.mana_per_use,"baseManaPerUse":r.base_mana_per_use,
                "critChance":r.crit_chance,"criticalDamageBonus":r.crit_damage_bonus,"sources":r.sources,
                "scope":"Player primary hit before enemy mitigation. No overlaps, repeat cadence or sustained DPS inferred."})
        }
        "freeze" => {
            let r = calc::ailments::entangle(&v)?;
            json!({"skill":"Entangle","freezeMultiplier":r.freeze_multiplier, "freezeIncreased":r.freeze_increased,
                "freezeMore":r.freeze_more,"chillMagnitudeIncreased":r.chill_magnitude_increased,"chillDurationIncreased":r.chill_duration_increased,
                "sources":r.sources,"scope":"Eligible hits only. No freeze success, uptime or damage is assumed."})
        }
        "defences" => {
            let r = calc::defences::evaluate(&v, Default::default())?;
            let sources=r.sources.iter().map(|x|json!({"source":x.source,"modifier":x.modifier,"armour":x.armour,"evasion":x.evasion})).collect::<Vec<_>>();
            let ward = calc::runic_ward::snapshot(&v)?;
            json!({"armourRating":r.armour,"evasionRating":r.evasion,"notes":r.notes,"sources":sources,
                "runicWard":ward.maximum,"runicWardRegenerationPerSecond":ward.regeneration,
                "wardSources":ward.sources,"wardNotes":ward.notes,
                "scope":"Native rating intervals and unconditional Ward. Not a mitigation or enemy hit chance prediction."})
        }
        "requirements" => {
            let r = calc::requirements::evaluate(&v, Default::default())?;
            let resistances:Vec<_>=["fire","cold","lightning","chaos"].into_iter().zip(&r.resistances).map(|(name,x)|
                json!({"name":name,"uncapped":x.uncapped,"cap":x.cap,"effective":x.effective})).collect();
            let gems:Vec<_>=r.gems.iter().map(|g|json!({
                "name":g.name,"parent":g.parent,"baseLevel":g.base_level,"characterLevelRequired":g.character_level_required,
                "attributeRequirements":g.attribute_requirements,"state":state(g.state),"reason":g.reason
            })).collect();
            json!({"characterLevel":r.character_level,"attributeOrder":["strength","dexterity","intelligence"],
                "attributes":r.attributes,"resistances":resistances,"gems":gems,
                "supportCapacity":{"used":r.support_capacity.used,"available":r.support_capacity.available,
                    "state":state(r.support_capacity.state)},
                "sources":r.sources,"notes":r.notes})
        }
        _ => return Err("Unknown calculation section."),
    };
    Ok(
        json!({"section":section,"profile":"bundled-planned","ruleset":v["catalog"],
            "catalog_release": if native_projection { selected.as_ref().map(|p| p.snapshot()).unwrap() } else { catalog::DATASET },
            "selected_catalog_release": selected.as_ref().map(|p| p.snapshot()),
            "calculation_scope": if native_projection { "selected native catalog; only verified modeled mechanics" } else { "historical bundled baseline calculation; not the selected active catalog" },
            "values":result}),
    )
}
fn state(s: calc::requirements::State) -> &'static str {
    match s {
        calc::requirements::State::Met => "met",
        calc::requirements::State::Unmet => "unmet",
        calc::requirements::State::Uncertain => "uncertain",
        calc::requirements::State::Unknown => "unknown",
        calc::requirements::State::ItemGranted => "itemGranted",
    }
}

fn skill_damage(
    v: &Value,
    native_catalog: Option<&std::path::Path>,
    target: Option<calc::target_hit::Defences>,
) -> Value {
    let reports = match native_catalog {
        Some(root) => app_core::skills::evaluate_snapshot_groups(v, root, Default::default()),
        None => calc::damage::evaluate(v, Default::default()),
    };
    let unavailable: Vec<_> = v["gems"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|g| Some((g["id"].as_str()?, g["name"].as_str()?)))
        .filter(|(id, _)| !reports.iter().any(|r| r.group_id == *id))
        .map(|(_, name)| name)
        .collect();
    let timing = native_catalog.map(|root| {
        v["gems"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|group| {
                let id = group["id"].as_str()?;
                let timing = app_core::skills::snapshot_action_timing(group, &reports, root);
                (!timing.is_empty()).then(|| {
                    let actions: Vec<_> = timing
                        .into_iter()
                        .map(|t| {
                            json!({"actionId":t.action_id,
                    "name":t.name,"activity":t.activity.label(),"listedActionMs":t.listed_action_ms,
                    "baseCooldownMs":t.cooldown_ms,"storedUses":t.stored_uses})
                        })
                        .collect();
                    json!({"skillId":id,"actions":actions})
                })
            })
            .collect::<Vec<_>>()
    });
    let skills = serialize_skills(&reports, target);
    json!({"skills":skills,"withoutModeledDamage":unavailable,"baseActionTiming":timing,
        "projection":if native_catalog.is_some() {"sharedNative"} else {"bundledReference"},
        "scope":"Bundled planned build, baseline conditions. Hit bounds are before criticals and enemy mitigation. No cross-skill sum, overlap, target uptime or encounter DPS. Null means not reported, never zero."})
}

/// Same per-part serialization for bundled and saved reports.
pub fn serialize_skills(
    reports: &[calc::damage::SkillReport],
    target: Option<calc::target_hit::Defences>,
) -> Vec<Value> {
    use calc::damage::{Actor, DpsKind, RateKind};
    let skills: Vec<_> = reports.iter().map(|r| {
        let actor = match r.actor {
            Actor::Player => "player",
            Actor::Minion => "minion",
            Actor::DemonMagus => "demonMagus",
            Actor::TriggeredAction => "triggeredAction",
            Actor::ProxyAction => "proxyAction",
            Actor::CatalogEffect => "catalogEffect",
        };
        let parts: Vec<_> = r.parts.iter().map(|p| {
            let dps_kind = p.dps_kind.map(|t| match t {
                DpsKind::Tooltip => "tooltip",
                DpsKind::PerMinionAction => "perMinionAction",
                DpsKind::BaseDamageOverTime => "baseDamageOverTime",
                DpsKind::ScopedDamageOverTime => "scopedDamageOverTime",
            });
            let rate_kind = p.rate_kind.map(|t| match t {
                RateKind::CastsPerSecond => "castsPerSecond",
                RateKind::ActionsPerSecond => "actionsPerSecond",
            });
            let typed: Vec<_> = p.typed_damage.iter().map(|d|
                json!({"type":d.kind.label(),"shareBasisPoints":d.share_bps,"hitRange":d.bounds})
            ).collect();
            let target = target.map(|target| match calc::target_hit::preview(&p.typed_damage, [p.minimum, p.maximum], target) {
                Ok(preview) => {
                    let types: Vec<_> = preview.components.iter().map(|(kind, range)|
                        json!({"type":kind.label(),"hitRange":range})).collect();
                    json!({"hitRange":preview.bounds,"typedDamage":types,"scope":"Before critical hits; entered defences only; not DPS."})
                },
                Err(reason) => json!({"hitRange":null, "reason":reason}),
            });
            json!({"part":p.name,"targetPreview":target,"hitRange":(!matches!(p.dps_kind, Some(DpsKind::BaseDamageOverTime | DpsKind::ScopedDamageOverTime))).then_some([p.minimum,p.maximum]),"averageHit":p.average,"averageHitWithCriticals":p.average.filter(|_| p.crit_chance.is_some()),
                "dps":p.dps,"dpsKind":dps_kind,"rate":p.rate,"rateKind":rate_kind,
                "manaPerUse":p.mana_per_use,"criticalChancePercent":p.crit_chance,
                "criticalDamageBonusPercent":p.crit_bonus,"typedDamage":(!typed.is_empty()).then_some(typed),"note":p.note})
        }).collect();
        let repeatable = r.repeatable.as_ref().map(|d| json!({
            "actionId":d.action_id,"averageHit":d.average,"actionsPerSecond":d.per_second,
            "dps":d.dps,"attack":d.attack,"scope":d.scope,"source":d.source
        }));
        json!({"skill":r.name,"skillId":r.group_id,"actor":actor,"effectiveLevel":r.effective_level,
            "count":r.count,"parts":parts,"repeatableHitDps":repeatable,"minionDefences":r.minion_defences,"minionCommand":r.minion_command,"sources":r.sources})
    }).collect();
    skills
}
