//! One Character Stats section, shared by Overview and Equipment.
use app_core::condition_report::{Report, SCOPE};
use calc::conditions::{Effects, conditional::Fact};
use gtk::prelude::*;
use gtk4 as gtk;
use std::{cell::RefCell, rc::Rc};

fn sources(parent: &gtk::Box, title: &str, lines: &[String]) {
    if lines.is_empty() {
        return;
    }
    let content = crate::vertical(3);
    for line in lines {
        content.append(&crate::label(line));
    }
    let exp = gtk::Expander::new(Some(title));
    exp.set_child(Some(&content));
    parent.append(&exp);
}
fn effect_rows(parent: &gtk::Box, e: &Effects) {
    for m in e.modifiers() {
        use calc::conditions::Metric;
        let value = match m.metric {
            Metric::Chance | Metric::AvoidChance => {
                format!("{:+.1} pp · ×{:.2}", m.added, m.multiplier())
            }
            Metric::PhysicalDamageAsArmourBreak
            | Metric::FireDamageAsArmourBreak
            | Metric::PoisonDamageAsArmourBreak
            | Metric::ChaosDamageAsArmourBreak
            | Metric::DamageGainAsPhysical => format!("{:.1}%", m.added),
            Metric::CriticalDamageBonusPerPersonallyPinned => m.description(),
            Metric::ImpalesPerHit
            | Metric::ImpaleAdditionalExtraction
            | Metric::ImpaleSurpassingExtractionChance
            | Metric::ImpaleCannotExtract
            | Metric::ImpaleCanExtract
            | Metric::SpectralImpale
            | Metric::ImpaleColdAsPhysical => m.description(),
            Metric::FasterDamage => format!("{:+.1}%", m.increased),
            Metric::MaxStacks
            | Metric::FlatArmourReduction
            | Metric::AdditionalResistanceReduction => m.description(),
            Metric::BaseDuration
            | Metric::BuildupCapExclusive
            | Metric::Immunity
            | Metric::Unaffected => m.description(),
            _ => format!("×{:.3}", m.multiplier()),
        };
        let mut lines = vec![m.description()];
        lines.extend(m.sources.clone());
        parent.append(&crate::build_view::sourced_stat(
            &format!("{} · {}", m.condition.label(), m.metric.label()),
            &value,
            None,
            "",
            &lines,
        ));
    }
    for c in &e.disabled {
        parent.append(&crate::label(&format!(
            "{} disabled by linked modifier",
            c.label()
        )));
    }
    let conditional = e
        .conditional
        .iter()
        .map(|r| format!("{} — {}", r.description(), r.source))
        .collect::<Vec<_>>();
    sources(parent, "Explicit conditional modifiers", &conditional);
    let applications = e
        .applications
        .iter()
        .map(|a| {
            format!(
                "{} · {:?}{}{}{} · {}",
                a.condition.label(),
                a.event,
                a.element.map_or(String::new(), |e| format!(" · {e:?}")),
                a.chance_percent
                    .map_or(String::new(), |p| format!(" · {p:.1}% base chance")),
                a.duration_seconds
                    .map_or(String::new(), |d| format!(" · {d:.1}s base duration")),
                a.source
            )
        })
        .collect::<Vec<_>>();
    sources(
        parent,
        "Application events (not assumed active)",
        &applications,
    );
    for row in calc::conditions::target::standard(e) {
        parent.append(&crate::label(&format!(
            "{} · if applied{}: {:.1} {} ({})",
            row.condition.label(),
            row.element.map_or(String::new(), |e| format!(" · {e:?}")),
            row.amount,
            row.stat,
            row.stacking
        )));
    }
    let eligibility = e
        .eligibility
        .iter()
        .map(|r| {
            format!(
                "{} · {} {} · {}",
                r.condition.label(),
                if r.eligible { "includes" } else { "excludes" },
                r.damage_types
                    .iter()
                    .map(|t| t.label())
                    .collect::<Vec<_>>()
                    .join(", "),
                r.source
            )
        })
        .collect::<Vec<_>>();
    sources(parent, "Condition damage eligibility", &eligibility);
    sources(parent, "Skill / condition rules", &e.rules);
    sources(parent, "Conditional or not yet evaluated", &e.unresolved);
}
fn preview_text(
    input: &calc::conditions::scenario::HitInput,
    facts: &[Fact],
    threshold: f64,
    target: calc::conditions::scenario::Target,
    pin: Option<calc::conditions::scenario::ActiveBreakingPin>,
) -> String {
    let v = match input.preview_target_with_pin(
        facts,
        (threshold > 0.).then_some(threshold),
        target,
        pin,
    ) {
        Ok(v) => v,
        Err(e) => return e.into(),
    };
    let mut lines = vec![];
    if let Some(e) = v["mitigation_unavailable"].as_str() {
        lines.push(format!("Target mitigation unavailable: {e}"));
    }
    if v["conditional_hit_damage_requires_recalculation"] == true {
        lines.push(
            "Some conditional hit changes are identified but not yet included in this reference."
                .into(),
        );
    }
    let range = |v: &serde_json::Value| {
        v[0].as_f64()
            .zip(v[1].as_f64())
            .map_or_else(|| "unknown".into(), |(a, b)| format!("{a:.2}–{b:.2}"))
    };
    for (outcome, key) in [("Normal", "impale_normal"), ("Critical", "impale_critical")] {
        let event = &v[key];
        if event["unresolved"] == true {
            lines.push(format!(
                "{outcome} Impale event has unresolved modifiers or extraction order."
            ));
        }
        let deposit = &event["deposit"];
        if deposit.is_object() {
            lines.push(format!("{outcome} Impale: {} stored per deposit · {} on success · {}% chance · source cap {}",range(&deposit["stored_per_impale"]),deposit["count_on_success"],deposit["chance_percent"],deposit["source_maximum"]));
        }
        let extract = &event["extraction"];
        if extract.is_object()
            && extract["consumed"]
                .as_array()
                .is_some_and(|a| !a.is_empty())
        {
            lines.push(format!("{outcome} extraction: +{} Physical / +{} Chaos unscalable per hit · remaining {} · poisoned secondary Physical {} · spectral secondary Chaos {}",extract["physical_added"],extract["chaos_added"],extract["remaining"].as_array().map_or(0,Vec::len),extract["poisoned_secondary_physical"],extract["spectral_secondary_chaos"]));
            if extract["spectral_poison_overlap_unresolved"] == true {
                lines.push("Spectral + poisoned extraction overlap is not inferred.".into());
            }
        }
    }
    if let Some(chance) = v["critical_weakness_adjusted_chance"].as_f64() {
        lines.push(format!(
            "Total crit chance including explicit Critical Weakness stacks: {chance:.1}%"
        ));
    } else if v["critical_weakness_unresolved"] == true {
        lines
            .push("Critical Weakness: exact critical eligibility or chance is unavailable.".into());
    }
    for (outcome, key) in [
        ("Normal", "impale_normal_branches"),
        ("Critical", "impale_critical_branches"),
    ] {
        for branch in v[key].as_array().into_iter().flatten() {
            let e = &branch["extraction"];
            lines.push(format!("{outcome} Impale outcome · {}% · extracts {} · +{} Physical / +{} Chaos · hit {} premitigation / {} effective",
                branch["probability_percent"],e["consumed"].as_array().map_or(0,Vec::len),e["physical_added"],e["chaos_added"],range(&branch["premitigation_hit"]),range(&branch["effective_hit"])));
        }
    }
    if v["impale_branch_dependent_conditions_unresolved"] == true {
        lines.push("Impale outcomes vary; downstream condition amounts are not inferred from an average hit.".into());
    }
    if let Some(m) = v["standard_physical_taken_multiplier"]
        .as_f64()
        .filter(|v| *v > 1.)
    {
        lines.push(format!("Explicit fully broken / sundered Armour: +{:.0}% Physical taken (effective target only)",(m-1.)*100.));
    }
    if let Some(b) = v["personally_pinned_crit_bonus"].as_f64() {
        lines.push(format!(
            "Critical damage bonus with explicit recent personal Pins: {b:.1}%"
        ));
    } else if v["personally_pinned_count_unresolved"] == true {
        lines.push("Recent personal Pins or verified critical bonus inputs unknown; no conditional critical hit assumed.".into());
    }
    if v["conditional_gain_hit"].is_array() {
        lines.push(format!(
            "Conditional gain-as-extra hit (before mitigation) · {}",
            range(&v["conditional_gain_hit"])
        ));
    }
    for r in v["poise_by_outcome"].as_array().into_iter().flatten() {
        let b = &r["buildup"];
        if r["target_daze_multiplier"] == 1.5 {
            lines.push("Dazed target: 50% more Stun Buildup taken (if active).".into());
        }
        lines.push(format!(
            "{} ({}) · normal {}% · critical {}% · mean {:.2}% per successful hit",
            r["condition"].as_str().unwrap_or("Condition"),
            if r["mitigated"] == true {
                "effective target"
            } else {
                "unmitigated reference"
            },
            range(&b["normal_percent"]),
            range(&b["critical_percent"]),
            b["average_percent_per_successful_hit"]
                .as_f64()
                .unwrap_or_default()
        ));
    }
    for r in v["damaging_applications"].as_array().into_iter().flatten() {
        let a = &r["application"];
        let target_ailment = &r["target_application"];
        if target_ailment.is_object() {
            lines.push(format!("{} target effect ×{} · normal {}/s · critical {}/s (before other target mitigation; not uptime)",
                r["condition"].as_str().unwrap_or("Condition"), r["target_application_multiplier"],
                range(&target_ailment["normal_dps"]), range(&target_ailment["critical_dps"])));
        }
        if r["incision_reference"].is_object() {
            let ir = &r["incision_reference"];
            lines.push(format!(
                "Incision: {} prior stacks · remaining on successful Bleeding {} · on failure {}",
                ir["prior_stacks"], ir["remaining_on_success"], ir["remaining_on_failure"]
            ));
        }
        if let (Some(n), Some(c)) = (
            r["assuming_every_repeatable_action_hits"]["applications_per_second"].as_f64(),
            r["stack_cap_reference"].as_u64(),
        ) {
            lines.push(format!("If every modeled repeatable action hits: {n:.2} applications/s · stack cap {c} (not assumed active stacks)."));
        }
        let break_ref = &r["poison_armour_break_reference"];
        if break_ref.is_object() {
            lines.push(format!("Poison armour break · normal {}/s · critical {}/s (if applied, before target chaos resistance)",range(&break_ref["normal_per_second"]),range(&break_ref["critical_per_second"])));
        }
        lines.push(format!(
            "{} · normal {}/s · critical {}/s · {:.1}% per successful hit · {:.2}s",
            r["condition"].as_str().unwrap_or("Condition"),
            range(&a["normal_dps"]),
            range(&a["critical_dps"]),
            a["chance_per_successful_hit_percent"]
                .as_f64()
                .unwrap_or_default(),
            a["duration_seconds"].as_f64().unwrap_or_default()
        ));
    }
    for r in v["chance_references"].as_array().into_iter().flatten() {
        let effective = &r["effective_target_chance"];
        let c = if effective.is_object() {
            effective
        } else {
            &r["reference_no_mitigation"]
        };
        if let (Some(n), Some(z)) = (c["normal_percent"].as_f64(), c["critical_percent"].as_f64())
            && (n > 0. || z > 0.)
        {
            lines.push(format!(
                "Shock chance ({}): {n:.2}% normal / {z:.2}% critical",
                if effective.is_object() {
                    "effective target"
                } else {
                    "unmitigated reference"
                }
            ));
        }
        if r["condition"] == "chill" {
            lines.push(format!(
                "Chill magnitude if applied · normal {}% · critical {}%",
                range(&r["normal_magnitude_percent_if_applied"]),
                range(&r["critical_magnitude_percent_if_applied"])
            ));
        }
        let explicit = &r["explicit_prior_flammability"];
        let f = if explicit.is_object() {
            explicit
        } else {
            &r["reference_zero_prior_flammability"]
        };
        if let (Some(n), Some(z)) = (f["normal_added"].as_f64(), f["critical_added"].as_f64())
            && (n > 0. || z > 0.)
        {
            lines.push(format!(
                "Flammability added: {n:.2}% normal / {z:.2}% critical ({} prior Flammability)",
                r["prior_flammability"].as_f64().unwrap_or(0.)
            ));
        }
    }
    for row in v["exposure_for_rarity"].as_array().into_iter().flatten() {
        lines.push(format!(
            "Exposure if applied to selected enemy rarity: {} −{}pp",
            row["element"].as_str().unwrap_or("unknown"),
            row["amount"]
        ));
    }
    for (outcome, key) in [
        ("Normal", "corrupted_blood_normal"),
        ("Critical", "corrupted_blood_critical"),
    ] {
        let blood = &v[key];
        if blood.is_object() {
            lines.push(format!("Corrupted Blood · {outcome} hit storage: {} (requested {}) · resulting pool {}. Inflicting hit cannot remove stored Blood.",
                range(&blood["deposited"]), range(&blood["requested"]), range(&blood["resulting_pool"])));
        }
    }
    let pool = &v["active_poison_pool"];
    if pool.is_object() {
        lines.push(format!("Active Poison pool (explicit target, not skill DPS) · regular {} · Necrotic {} · gas {} · combined source {}/s",
          pool["regular_count"],pool["necrotic_count"],pool["gas_count"],pool["combined_source_dps"]));
        if let Some(dps) = pool["combined_current_effect_dps"].as_f64() {
            lines.push(format!("Current combined effect with explicit Festering Wounds: {dps:.2}/s before other target mitigation; no uptime inferred."));
        }
        lines.push("Necrotic Poison is outside regular capacity, cannot Spread, and only one gas-cloud application may affect the target.".into());
    }
    let removal = &v["corrupted_blood_independent_removal"];
    if removal.is_object() {
        lines.push(format!("Independent Corrupted Blood event · removed {} · remaining {} · additional Life lost {} (not a skill DPS event)",
            removal["removed"], removal["remaining"], removal["additional_life_loss"]));
    }
    let consumption = &v["consumption_reference"];
    if consumption.is_object() {
        lines.push(format!(
            "One legal consumption: {} → {} remaining · {} second immunity after this event",
            consumption["remaining_before"],
            consumption["remaining_after"],
            consumption["immunity_seconds"]
        ));
    }
    let armour = &v["armour_break_per_hit"];
    if armour.is_object() {
        if armour["blocked_by_sundered"] == true {
            lines.push("Sundered Armour prevents further Armour Break.".into());
        } else if armour["player_rarity_multiplier"].is_null() {
            lines.push("Enemy rarity not supplied: base player armour break reference, final multiplier unknown.".into());
        } else if let Some(m) = armour["player_rarity_multiplier"].as_f64() {
            lines.push(format!("Armour break rarity multiplier ×{m:.0}"));
        }

        if let Some(flat) = armour["active_breaking_pin_flat"].as_f64() {
            lines.push(format!(
                "Active Breaking Pin: {flat:.0} flat armour break per eligible hit"
            ));
        }

        lines.push(format!(
            "Armour break per hit ({}): normal {} · critical {}",
            if armour["mitigated"] == true {
                "effective target"
            } else {
                "unmitigated reference"
            },
            range(&armour["normal"]),
            range(&armour["critical"])
        ));
        if let Some(d) = armour["standard_armour_break_base_duration_seconds"].as_u64() {
            lines.push(format!(
                "Standard armour break base duration: {d} seconds (no uptime assumed)"
            ));
        }
        if armour["normal_reduction_to_zero"].is_array() {
            lines.push(format!("Reduction down to zero armour · normal {} · critical {} (below-zero break not assumed)",range(&armour["normal_reduction_to_zero"]),range(&armour["critical_reduction_to_zero"])));
        }
    }
    if !facts.is_empty() || pin.is_some() {
        for m in v["normal_modifiers"]["modifiers"]
            .as_array()
            .into_iter()
            .flatten()
        {
            let c = m["condition"].as_str().unwrap_or("");
            let metric = m["metric"].as_str().unwrap_or("");
            let inc = m["increased"].as_f64().unwrap_or_default();
            let more = m["more_multiplier"].as_f64().unwrap_or(1.);
            let added = m["added"].as_f64().unwrap_or_default();
            if input.effects.modifiers().any(|base| {
                serde_json::to_value(base.condition)
                    .ok()
                    .and_then(|v| v.as_str().map(str::to_owned))
                    .as_deref()
                    == Some(c)
                    && serde_json::to_value(base.metric)
                        .ok()
                        .and_then(|v| v.as_str().map(str::to_owned))
                        .as_deref()
                        == Some(metric)
                    && base.increased == inc
                    && base.more == more
                    && base.added == added
            }) {
                continue;
            }
            lines.push(format!(
                "Conditional scenario · {c} {metric}: {added:+.1}, {inc:+.1}% increased, ×{more:.2}"
            ));
        }
    }
    if lines.is_empty() {
        lines.push("No additional verified outcome for this reference. Critical values require known hit critical chance and bonus.".into());
    }
    lines.join("\n")
}
/// The explicit scenario is a view-only calculation. Apply once after
/// entering inputs (rather than recalculating the entire build on each spin).
pub(crate) fn panel_with_scenario(
    rage_cap: Option<u16>,
    ice_available: bool,
    calculate: impl Fn(calc::minions::MinionOptions) -> Result<Report, Box<dyn std::error::Error>>
    + 'static,
) -> gtk::Box {
    let baseline = calculate(Default::default());
    if !baseline
        .as_ref()
        .is_ok_and(|r| r.groups.iter().any(|g| g.actor == "minion"))
    {
        return panel(baseline);
    }
    let b = crate::vertical(6);
    let controls = crate::vertical(4);
    let scenario = gtk::Expander::new(Some("Minion condition scenario (optional)"));
    scenario.set_widget_name("condition-minion-scenario");
    let recent = gtk::CheckButton::with_label("You hit recently");
    let presence = gtk::CheckButton::with_label("Minions in your Presence");
    controls.append(&recent);
    controls.append(&presence);
    let (recent_row, damaging) = crate::skill_browser::recent_damaging_skills_picker();
    controls.append(&recent_row);
    let (rage_row, rage) = crate::skill_browser::minion_base_rage_picker(rage_cap);
    controls.append(&rage_row);
    let (ice_row, ice_hit) = crate::skill_browser::ice_armour_hit_picker(ice_available);
    controls.append(&ice_row);
    let (ally_row, ally, eligible) = crate::skill_browser::command_ally_picker();
    controls.append(&ally_row);
    let apply = gtk::Button::with_label("Calculate condition scenario");
    apply.set_widget_name("condition-minion-scenario-apply");
    controls.append(&apply);
    controls.append(&crate::label("View-only preview. Applying a different minion scenario resets the target reference inputs below. No build values are saved."));
    scenario.set_child(Some(&controls));
    b.append(&scenario);
    let output = crate::vertical(4);
    output.append(&panel(baseline));
    b.append(&output);
    // Siblings are captured weakly to avoid a widget reference cycle.
    let weak = output.downgrade();
    let recent = recent.downgrade();
    let presence = presence.downgrade();
    let damaging = damaging.downgrade();
    let rage = rage.downgrade();
    let ice = ice_hit.downgrade();
    let ally = ally.map(|w| w.downgrade());
    let eligible = eligible.downgrade();
    apply.connect_clicked(move |_| {
        let (
            Some(out),
            Some(recent),
            Some(presence),
            Some(damaging),
            Some(eligible),
            Some(rage),
            Some(ice),
        ) = (
            weak.upgrade(),
            recent.upgrade(),
            presence.upgrade(),
            damaging.upgrade(),
            eligible.upgrade(),
            rage.upgrade(),
            ice.upgrade(),
        )
        else {
            return;
        };
        let [Some(max), Some(current), Some(quality)] = ally.clone().map(|w| w.upgrade()) else {
            return;
        };
        damaging.update();
        rage.update();
        ice.update();
        for input in [&max, &current, &quality] {
            input.update();
        }
        let options = calc::minions::MinionOptions {
            recent_player_hit: recent.is_active(),
            minions_in_presence: presence.is_active(),
            recent_damaging_skills: u16::try_from(damaging.value_as_int()).ok(),
            command_ally: crate::skill_browser::read_command_ally(
                &[max, current, quality],
                eligible.is_active(),
            ),
            minion_base_rage: u16::try_from(rage.value_as_int()).ok(),
            ice_armour_recipient_hit: (ice.value() >= 0.).then(|| ice.value()),
            character_attributes: None,
        };
        let next = panel(calculate(options));
        while let Some(child) = out.first_child() {
            out.remove(&child);
        }
        out.append(&next);
    });
    b
}
pub fn panel(result: Result<Report, Box<dyn std::error::Error>>) -> gtk::Box {
    let b = crate::vertical(6);
    b.set_widget_name("character-conditions");
    // The top-level title/expander structure is identical for every build;
    // individual sources and skill roles depend exclusively on the inputs.
    let content = crate::vertical(6);
    content.append(&crate::label(SCOPE));
    let threshold = gtk::SpinButton::with_range(0., 1000000000., 1000.);
    threshold.set_value(0.);
    threshold.set_widget_name("condition-common-threshold");
    let target = crate::vertical(3);
    target.append(&crate::label("Common reference threshold · 0 = unknown. Set exact separate thresholds and effective defences below when available."));
    target.append(&threshold);
    // All values are explicit and effective (after external debuffs).
    // No target defence defaults are silently activated.
    let target_values = Rc::new(RefCell::new(calc::conditions::scenario::Target::default()));
    let details = crate::vertical(3);
    details.append(&crate::label("Separate effective thresholds (0 = use reference threshold). Effective defences must already include active curses, armour break and exposure."));
    type TargetSetter = fn(&mut calc::conditions::scenario::Target, f64);
    let inputs: [(&str, TargetSetter); 6] = [
        ("Ailment threshold", |t, v| {
            t.ailment_threshold = (v > 0.).then_some(v)
        }),
        ("Freeze threshold", |t, v| {
            t.freeze_threshold = (v > 0.).then_some(v)
        }),
        ("Heavy stun threshold", |t, v| {
            t.stun_threshold = (v > 0.).then_some(v)
        }),
        ("Pin threshold", |t, v| {
            t.pin_threshold = (v > 0.).then_some(v)
        }),
        ("Electrocution threshold", |t, v| {
            t.electrocute_threshold = (v > 0.).then_some(v)
        }),
        ("Prior surviving Flammability (%)", |t, v| {
            t.prior_flammability = Some(v)
        }),
    ];
    let mut target_controls = Vec::new();
    for (name, set) in inputs {
        let row = gtk::Box::new(gtk::Orientation::Horizontal, 6);
        row.append(&crate::label(name));
        let spin = gtk::SpinButton::with_range(0., 1e9, 100.);
        spin.set_value(0.);
        spin.set_widget_name(&format!(
            "condition-target-{}",
            name.replace(' ', "-").to_ascii_lowercase()
        ));
        let values = target_values.clone();
        spin.connect_value_changed(move |s| set(&mut values.borrow_mut(), s.value()));
        row.append(&spin);
        details.append(&row);
        target_controls.push(spin);
    }
    let pin_row = gtk::Box::new(gtk::Orientation::Horizontal, 6);
    pin_row.append(&crate::label(
        "Enemies personally pinned in the last 8 seconds (-1 = unknown)",
    ));
    let pin_count = gtk::SpinButton::with_range(-1., 1000., 1.);
    pin_count.set_value(-1.);
    pin_count.set_widget_name("condition-player-recently-pinned-count");
    let values = target_values.clone();
    pin_count.connect_value_changed(move |s| {
        let n = s.value_as_int();
        values.borrow_mut().player_recently_pinned_count = u32::try_from(n).ok();
    });
    pin_row.append(&pin_count);
    details.append(&pin_row);
    target_controls.push(pin_count);
    let weakness_row = gtk::Box::new(gtk::Orientation::Horizontal, 6);
    weakness_row.append(&crate::label("Critical Weakness stacks (-1 = unknown)"));
    let weakness = gtk::SpinButton::with_range(-1., 10., 1.);
    weakness.set_value(-1.);
    weakness.set_widget_name("condition-critical-weakness-stacks");
    let values = target_values.clone();
    weakness.connect_value_changed(move |s| {
        values.borrow_mut().critical_weakness_stacks = u32::try_from(s.value_as_int()).ok();
    });
    weakness_row.append(&weakness);
    details.append(&weakness_row);
    target_controls.push(weakness);
    type StackSetter = fn(&mut calc::conditions::scenario::Target, Option<u32>);
    let stacks: [(&str, &str, u32, StackSetter); 2] = [
        ("Incision stacks (-1 = unknown)", "incision", 10, |t, v| {
            t.incision_stacks = v
        }),
        (
            "Festering Wounds stacks (-1 = unknown)",
            "festering-wounds",
            20,
            |t, v| t.festering_wounds = v,
        ),
    ];
    for (label, id, max, set) in stacks {
        let row = gtk::Box::new(gtk::Orientation::Horizontal, 6);
        row.append(&crate::label(label));
        let spin = gtk::SpinButton::with_range(-1., f64::from(max), 1.);
        spin.set_value(-1.);
        spin.set_widget_name(&format!("condition-{id}"));
        let values = target_values.clone();
        spin.connect_value_changed(move |spin| {
            set(
                &mut values.borrow_mut(),
                u32::try_from(spin.value_as_int()).ok(),
            )
        });
        row.append(&spin);
        details.append(&row);
        target_controls.push(spin);
    }
    let aggravated = gtk::DropDown::from_strings(&[
        "New Bleeding: no aggravated assumption",
        "Preview this Bleeding as aggravated",
    ]);
    aggravated.set_widget_name("condition-preview-aggravated-bleed");
    let values = target_values.clone();
    aggravated.connect_selected_notify(move |s| {
        values.borrow_mut().preview_aggravated_bleed = (s.selected() == 1).then_some(true)
    });
    details.append(&aggravated);
    type BloodSetter = fn(&mut calc::conditions::corrupted_blood::State, Option<f64>);
    let blood_inputs: [(&str, &str, BloodSetter); 4] = [
        ("Target maximum Life", "max-life", |s, v| s.max_life = v),
        ("Existing Corrupted Blood", "stored", |s, v| s.stored = v),
        (
            "Independent non-inflicting Life loss",
            "life-loss",
            |s, v| s.non_inflicting_life_loss = v,
        ),
        ("Independent excess Life recovery", "recovery", |s, v| {
            s.excess_life_recovery = v
        }),
    ];
    let blood_details = crate::vertical(3);
    blood_details.append(&crate::label("Corrupted Blood: storage uses effective hit damage. Preview a separate non-inflicting Life loss OR excess recovery, not both. −1 means unknown."));
    for (name, id, set) in blood_inputs {
        let row = gtk::Box::new(gtk::Orientation::Horizontal, 6);
        row.append(&crate::label(name));
        let spin = gtk::SpinButton::with_range(-1., 1e12, 1.);
        spin.set_value(-1.);
        spin.set_widget_name(&format!("condition-blood-{id}"));
        let values = target_values.clone();
        spin.connect_value_changed(move |spin| {
            let v = spin.value();
            let mut t = values.borrow_mut();
            let b = t.corrupted_blood.get_or_insert_with(Default::default);
            set(b, (v >= 0.).then_some(v));
            if b.max_life.is_none()
                && b.stored.is_none()
                && b.non_inflicting_life_loss.is_none()
                && b.excess_life_recovery.is_none()
            {
                t.corrupted_blood = None;
            }
        });
        row.append(&spin);
        blood_details.append(&row);
        target_controls.push(spin);
    }
    let blood_expander = gtk::Expander::new(Some("Corrupted Blood target state"));
    blood_expander.set_child(Some(&blood_details));
    details.append(&blood_expander);
    let poison_entry = gtk::Entry::new();
    poison_entry.set_widget_name("condition-active-poisons");
    poison_entry.set_placeholder_text(Some("regular:100:4, necrotic:20:3, gas:15:1"));
    poison_entry.set_max_length(4096);
    let pool_details = crate::vertical(3);
    pool_details.append(&crate::label("Actual active Poison applications before target effects: kind:DPS:remaining seconds. Blank unknown, [] known none."));
    pool_details.append(&poison_entry);
    let cap_row = gtk::Box::new(gtk::Orientation::Horizontal, 6);
    cap_row.append(&crate::label("Known regular Poison capacity (−1 unknown)"));
    let poison_cap = gtk::SpinButton::with_range(-1., 10000., 1.);
    poison_cap.set_widget_name("condition-regular-poison-capacity");
    poison_cap.set_value(-1.);
    let values = target_values.clone();
    poison_cap.connect_value_changed(move |spin| {
        values.borrow_mut().regular_poison_capacity = u32::try_from(spin.value_as_int()).ok()
    });
    cap_row.append(&poison_cap);
    pool_details.append(&cap_row);
    target_controls.push(poison_cap);
    let pool_expander = gtk::Expander::new(Some("Active Poison target state"));
    pool_expander.set_child(Some(&pool_details));
    details.append(&pool_expander);
    let poison_error = Rc::new(RefCell::new(None::<&'static str>));
    let err = poison_error.clone();
    let values = target_values.clone();
    poison_entry.connect_changed(
        move |entry| match calc::conditions::poison_pool::Pool::parse_user(&entry.text()) {
            Ok(p) => {
                values.borrow_mut().active_poisons = p;
                *err.borrow_mut() = None;
            }
            Err(e) => {
                values.borrow_mut().active_poisons = None;
                *err.borrow_mut() = Some(e);
            }
        },
    );
    let impale_entry = gtk::Entry::new();
    impale_entry.set_widget_name("condition-prior-impales");
    impale_entry.set_placeholder_text(Some("physical:1000, spectral:800"));
    impale_entry.set_max_length(4096);
    details.append(&crate::label(
        "Existing Impales (actual stored damage; blank unknown, [] none)",
    ));
    details.append(&impale_entry);
    let impale_error = Rc::new(RefCell::new(None::<&'static str>));
    let err = impale_error.clone();
    let values = target_values.clone();
    impale_entry.connect_changed(move |entry| {
        match calc::conditions::impale::Pool::parse_user(&entry.text()) {
            Ok(p) => {
                values.borrow_mut().prior_impales = p;
                *err.borrow_mut() = None;
            }
            Err(e) => {
                values.borrow_mut().prior_impales = None;
                *err.borrow_mut() = Some(e);
            }
        }
    });
    use calc::conditions::lifecycle::{Consumption, EnemyRarity, Immobilisation};
    let rarity_selector =
        gtk::DropDown::from_strings(&["Unknown rarity", "Normal", "Magic", "Rare", "Unique"]);
    rarity_selector.set_widget_name("condition-enemy-rarity");
    details.append(&crate::label("Enemy rarity (explicit)"));
    details.append(&rarity_selector);
    let values = target_values.clone();
    rarity_selector.connect_selected_notify(move |s| {
        values.borrow_mut().enemy_rarity = match s.selected() {
            1 => Some(EnemyRarity::Normal),
            2 => Some(EnemyRarity::Magic),
            3 => Some(EnemyRarity::Rare),
            4 => Some(EnemyRarity::Unique),
            _ => None,
        };
    });
    let consumption_selector =
        gtk::DropDown::from_strings(&["No consumption preview", "Pin", "Freeze", "Electrocution"]);
    consumption_selector.set_widget_name("condition-consumption");
    let consumed = gtk::SpinButton::with_range(0., 1003., 1.);
    consumed.set_widget_name("condition-consumed-before");
    let extra = gtk::SpinButton::with_range(0., 1000., 1.);
    extra.set_widget_name("condition-consume-extra");
    details.append(&crate::label(
        "Preview one eligible consumption of an explicitly active debuff",
    ));
    details.append(&consumption_selector);
    let row = gtk::Box::new(gtk::Orientation::Horizontal, 6);
    row.append(&crate::label("Already consumed"));
    row.append(&consumed);
    row.append(&crate::label("Additional allowed"));
    row.append(&extra);
    details.append(&row);
    let update_consumption: Rc<dyn Fn()> = Rc::new({
        let values = target_values.clone();
        let selection = consumption_selector.clone();
        let consumed = consumed.clone();
        let extra = extra.clone();
        move || {
            let condition = match selection.selected() {
                1 => Some(Immobilisation::Pin),
                2 => Some(Immobilisation::Freeze),
                3 => Some(Immobilisation::Electrocute),
                _ => None,
            };
            values.borrow_mut().consumption = condition.map(|condition| Consumption {
                condition,
                consumed_before: consumed.value_as_int() as u32,
                additional_allowed: extra.value_as_int() as u32,
            });
        }
    });
    let callback = update_consumption.clone();
    consumption_selector.connect_selected_notify(move |_| callback());
    let callback = update_consumption.clone();
    consumed.connect_value_changed(move |_| callback());
    extra.connect_value_changed(move |_| update_consumption());
    target_controls.extend([consumed, extra]);
    let use_defences =
        gtk::CheckButton::with_label("Use explicit effective armour and resistances below");
    use_defences.set_widget_name("condition-use-defences");
    details.append(&use_defences);
    let defences = Rc::new(RefCell::new(calc::target_hit::Defences {
        armour: Some(0),
        fire: Some(0),
        cold: Some(0),
        lightning: Some(0),
        chaos: Some(0),
    }));
    type DefenceSetter = fn(&mut calc::target_hit::Defences, i32);
    let fields: [(&str, f64, f64, DefenceSetter); 5] = [
        ("Armour", 0., 1e7, |d, v| d.armour = Some(v as u32)),
        ("Fire resistance (%)", -200., 100., |d, v| {
            d.fire = Some(v as i16)
        }),
        ("Cold resistance (%)", -200., 100., |d, v| {
            d.cold = Some(v as i16)
        }),
        ("Lightning resistance (%)", -200., 100., |d, v| {
            d.lightning = Some(v as i16)
        }),
        ("Chaos resistance (%)", -200., 100., |d, v| {
            d.chaos = Some(v as i16)
        }),
    ];
    for (name, min, max, set) in fields {
        let row = gtk::Box::new(gtk::Orientation::Horizontal, 6);
        row.append(&crate::label(name));
        let spin = gtk::SpinButton::with_range(min, max, 1.);
        spin.set_value(0.);
        spin.set_widget_name(&format!(
            "condition-target-{}",
            name.replace(' ', "-").to_ascii_lowercase()
        ));
        let d = defences.clone();
        let values = target_values.clone();
        let enabled = use_defences.downgrade();
        spin.connect_value_changed(move |s| {
            set(&mut d.borrow_mut(), s.value_as_int());
            if enabled.upgrade().is_some_and(|c| c.is_active()) {
                values.borrow_mut().defences = Some(*d.borrow());
            }
        });
        row.append(&spin);
        details.append(&row);
        target_controls.push(spin);
    }
    let d = defences.clone();
    let values = target_values.clone();
    use_defences.connect_toggled(move |c| {
        values.borrow_mut().defences = c.is_active().then(|| *d.borrow())
    });
    let detail_exp =
        gtk::Expander::new(Some("Effective target defences and thresholds (optional)"));
    detail_exp.set_child(Some(&details));
    target.append(&detail_exp);
    let pin_sources = Rc::new(
        result
            .as_ref()
            .map_or_else(|_| vec![], |r| r.breaking_pin_sources()),
    );
    let mut pin_choices = vec!["No active Breaking Pin source. ".to_owned()];
    pin_choices.extend(pin_sources.iter().map(|s| {
        format!(
            "{} · {} · {} · {:.0} armour",
            s.skill, s.actor, s.action, s.source.flat_armour
        )
    }));
    let labels = pin_choices.iter().map(String::as_str).collect::<Vec<_>>();
    let pin_selector = gtk::DropDown::from_strings(&labels);
    pin_selector.set_widget_name("condition-active-breaking-pin");
    if !pin_sources.is_empty() {
        target.append(&crate::label(
            "Assume an active Pin caused by this exact supported action; no automatic uptime.",
        ));
        target.append(&pin_selector);
    }
    let source_choices = pin_sources.clone();
    let values = target_values.clone();
    pin_selector.connect_selected_notify(move |s| {
        values.borrow_mut().breaking_pin_source = s
            .selected()
            .checked_sub(1)
            .and_then(|i| source_choices.get(i as usize))
            .map(|source| source.source.source);
    });
    let fact_box = crate::vertical(3);
    let fact_controls = Fact::USER
        .iter()
        .map(|&f| {
            let c = gtk::CheckButton::with_label(f.label());
            fact_box.append(&c);
            (f, c)
        })
        .collect::<Vec<_>>();
    let exp = gtk::Expander::new(Some("Hypothetical target conditions (optional)"));
    exp.set_child(Some(&fact_box));
    target.append(&exp);
    let facts = Rc::new(RefCell::new(Vec::<Fact>::new()));
    for (fact, c) in &fact_controls {
        let f = *fact;
        let facts = facts.clone();
        c.connect_toggled(move |c| {
            let mut current = facts.borrow_mut();
            current.retain(|v| *v != f);
            if c.is_active() {
                current.push(f);
            }
        });
    }
    content.append(&target);
    match result {
        Err(err) => content.append(&crate::label(&format!(
            "Condition calculations unavailable: {err}"
        ))),
        Ok(r) => {
            for (name, e) in [
                ("PLAYER · GLOBAL", &r.global.player),
                ("MINIONS · GLOBAL", &r.global.minion),
            ] {
                let t = crate::label(name);
                t.add_css_class("kicker");
                content.append(&t);
                if e.is_empty() {
                    content.append(&crate::label(
                        "No verified outgoing condition modifiers recorded.",
                    ));
                }
                effect_rows(&content, e);
            }
            for g in r.groups {
                let body = crate::vertical(4);
                effect_rows(&body, &g.effects);
                if let Some(source) = &g.curse_trigger_sources {
                    use calc::curse_triggers::LinkedEffect;
                    let heading = crate::label("Linked curse trigger sources");
                    heading.add_css_class("kicker");
                    body.append(&heading);
                    body.append(&crate::label(&format!(
                        "Parent effective level {} · base cast {:.0}ms · base curse duration {:.2}s · base application delay {:.2}s",
                        source.parent_rank, source.base_cast_ms, source.base_duration_seconds, source.base_application_delay_seconds
                    )));
                    for effect in &source.effects {
                        let description = match effect {
                            LinkedEffect::CurseRemoval {
                                less_curse_duration_pct,
                                max_trigger_delay_ms,
                                ..
                            } => format!(
                                "Imminent Doom · {less_curse_duration_pct}% less curse duration · Doom Blast on removal · up to {max_trigger_delay_ms}ms trigger delay"
                            ),
                            LinkedEffect::GroundSpawn {
                                base_ground_area_limit,
                                displayed_toads_per_area_limit,
                                spawn_interval_ms,
                                ..
                            } => format!(
                                "Doedre's Undoing · one Witchtoad spawn per {spawn_interval_ms}ms per ground area · base ground limit {base_ground_area_limit} · displayed toad limit {displayed_toads_per_area_limit} per area"
                            ),
                        };
                        body.append(&crate::label(&description));
                    }
                    body.append(&crate::label("Source evidence only. Final child level, hit damage and actual trigger rate are not yet verified; spawn rate is not enemy hit rate."));
                }
                for h in &g.hits {
                    let types = h
                        .types
                        .iter()
                        .map(|(kind, [a, z])| format!("{kind} {a:.1}–{z:.1}"))
                        .collect::<Vec<_>>()
                        .join(" · ");
                    let rate = h
                        .rate
                        .map_or(String::new(), |r| format!(" · {r:.2} actions/s"));
                    let count = h
                        .count
                        .map_or(String::new(), |n| format!(" · {n} planned minions"));
                    body.append(&crate::label(&format!(
                        "{} · {types}{rate}{count}",
                        h.action
                    )));
                    if let Some([a, z]) = h.freeze_cold_input {
                        body.append(&crate::label(&format!("Freeze · weighted cold hit {a:.1}–{z:.1} before target threshold (non-critical, group modifiers).")));
                    }
                    for reference in &h.condition_references {
                        let [a, z] = reference.range;
                        let name = reference.condition.label();
                        let chance = reference
                            .known_chance_percent
                            .map_or(String::new(), |c| format!(" · {c:.1}% known chance"));
                        let duration = reference
                            .duration_seconds
                            .map_or(String::new(), |d| format!(" · {d:.2}s base/mod duration"));
                        let desc = match reference.quantity {
                            "poise_numerator" => {
                                format!("{name} · poise numerator {a:.1}–{z:.1}{duration}")
                            }
                            "per_application_damage_per_second" => format!(
                                "{name} · {a:.1}–{z:.1}/s per applied ailment{chance}{duration}"
                            ),
                            _ => format!("{name} · {a:.1}–{z:.1} per unmitigated hit"),
                        };
                        body.append(&crate::label(&desc));
                        if reference.quantity == "poise_numerator" {
                            let l = crate::label("Enter a reference threshold for buildup %.");
                            body.append(&l);
                            let r = reference.clone();
                            let weak = l.downgrade();
                            threshold.connect_value_changed(move|spin|{
                                if let Some(l)=weak.upgrade() {
                                    if let Some([a,z])=r.reference_buildup_percent(spin.value()) {
                                        let drenched=r.drenched_reference_percent(spin.value()).map_or(String::new(),|[x,y]| format!(" · if Drenched: {x:.2}–{y:.2}%"));
                                        l.set_text(&format!("Unmitigated non-critical reference buildup: {a:.2}–{z:.2}%{drenched}"));
                                    } else {l.set_text("Enter a reference threshold for buildup %.");}
                                }
                            });
                        }
                    }
                    if let Some(input) = h.scenario.clone() {
                        let l =
                            crate::label(&preview_text(&input, &[], 0., Default::default(), None));
                        l.set_wrap(true);
                        l.set_widget_name("condition-target-result");
                        let exp =
                            gtk::Expander::new(Some("Normal / critical application reference"));
                        exp.set_child(Some(&l));
                        body.append(&exp);
                        let update: Rc<dyn Fn(f64)> = Rc::new({
                            let weak = l.downgrade();
                            let facts = facts.clone();
                            let values = target_values.clone();
                            let source_choices = pin_sources.clone();
                            let impale_error = impale_error.clone();
                            let poison_error = poison_error.clone();
                            move |t| {
                                if let Some(l) = weak.upgrade() {
                                    if let Some(err) =
                                        (*impale_error.borrow()).or(*poison_error.borrow())
                                    {
                                        l.set_text(err);
                                        return;
                                    }
                                    l.set_text(&preview_text(
                                        &input,
                                        &facts.borrow(),
                                        t,
                                        *values.borrow(),
                                        values
                                            .borrow()
                                            .breaking_pin_source
                                            .and_then(|idx| {
                                                source_choices
                                                    .iter()
                                                    .find(|s| s.source.source == idx)
                                            })
                                            .map(|s| s.source),
                                    ));
                                }
                            }
                        });
                        let callback = update.clone();
                        threshold.connect_value_changed(move |spin| callback(spin.value()));
                        for spin in &target_controls {
                            let callback = update.clone();
                            let weak = threshold.downgrade();
                            spin.connect_value_changed(move |_| {
                                if let Some(t) = weak.upgrade() {
                                    callback(t.value());
                                }
                            });
                        }
                        let callback = update.clone();
                        let weak = threshold.downgrade();
                        use_defences.connect_toggled(move |_| {
                            if let Some(t) = weak.upgrade() {
                                callback(t.value());
                            }
                        });
                        let callback = update.clone();
                        let weak = threshold.downgrade();
                        pin_selector.connect_selected_notify(move |_| {
                            if let Some(t) = weak.upgrade() {
                                callback(t.value());
                            }
                        });
                        let callback = update.clone();
                        let weak = threshold.downgrade();
                        let poison_callback = update.clone();
                        let poison_weak = threshold.downgrade();
                        poison_entry.connect_changed(move |_| {
                            if let Some(t) = poison_weak.upgrade() {
                                poison_callback(t.value());
                            }
                        });
                        impale_entry.connect_changed(move |_| {
                            if let Some(t) = weak.upgrade() {
                                callback(t.value());
                            }
                        });
                        for selector in [&rarity_selector, &consumption_selector, &aggravated] {
                            let callback = update.clone();
                            let weak = threshold.downgrade();
                            selector.connect_selected_notify(move |_| {
                                if let Some(t) = weak.upgrade() {
                                    callback(t.value());
                                }
                            });
                        }
                        for (_, c) in &fact_controls {
                            let callback = update.clone();
                            let weak = threshold.downgrade();
                            c.connect_toggled(move |_| {
                                if let Some(t) = weak.upgrade() {
                                    callback(t.value());
                                }
                            });
                        }
                    }
                    if let Some([a, z]) = h.roster_freeze_cold_input_per_second {
                        body.append(&crate::label(&format!("Planned minion roster · weighted cold input {a:.1}–{z:.1}/s (if all basic actions hit).")));
                    }
                }
                for action in &g.actions {
                    let detail = crate::vertical(4);
                    effect_rows(&detail, &action.effects);
                    detail.append(&crate::label(if action.merged {
                        "Includes verified group modifiers."
                    } else {
                        "Intrinsic action only; actor inheritance not assumed."
                    }));
                    let action_exp = gtk::Expander::new(Some(&format!(
                        "{} · {} · Level {}",
                        action.name, action.component, action.rank
                    )));
                    action_exp.set_child(Some(&detail));
                    body.append(&action_exp);
                }
                for n in g.notes {
                    body.append(&crate::label(&n));
                }
                if g.effects.is_empty() && g.hits.is_empty() && g.curse_trigger_sources.is_none() {
                    body.append(&crate::label(
                        "No verified condition effects for this action.",
                    ));
                }
                let exp = gtk::Expander::new(Some(&format!("{} · {}", g.name, g.actor)));
                exp.set_widget_name(&format!("condition-group-{}", g.id));
                exp.set_child(Some(&body));
                // Important skill-specific modifiers are visible immediately,
                // without expanding every action's evidence or damage rows.
                content.append(&exp);
                {
                    let mut summary = g
                        .effects
                        .modifiers()
                        .map(|m| {
                            format!(
                                "{} {}: {}",
                                m.condition.label(),
                                m.metric.label(),
                                m.description()
                            )
                        })
                        .collect::<Vec<_>>();
                    for h in &g.hits {
                        if let Some([a, z]) = h.freeze_cold_input {
                            summary.push(format!("{} · Freeze input {a:.0}–{z:.0}", h.action));
                        }
                    }
                    for action in &g.actions {
                        for m in action.effects.modifiers().filter(|m| {
                            matches!(
                                m.metric,
                                calc::conditions::Metric::EnemyThreshold
                                    | calc::conditions::Metric::FlatArmourReduction
                            )
                        }) {
                            summary.push(format!(
                                "{} · {}: {}",
                                action.name,
                                m.metric.label(),
                                m.description()
                            ));
                        }
                    }
                    for c in &g.effects.disabled {
                        summary.push(format!("{} disabled", c.label()));
                    }
                    if !summary.is_empty() {
                        let l = crate::label(&summary.join(" · "));
                        l.set_margin_start(12);
                        content.append(&l);
                    }
                }
            }
            for n in r.notes {
                content.append(&crate::label(&n));
            }
        }
    }
    let exp = gtk::Expander::new(Some("Ailments and conditions"));
    exp.set_expanded(true);
    exp.set_child(Some(&content));
    b.append(&exp);
    b
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{
        path::PathBuf,
        time::{Duration, Instant},
    };
    #[test]
    #[ignore = "requires isolated Wayland/GTK display"]
    fn native_rarity_and_consumption_preview_restore_baseline() {
        gtk::init().unwrap();
        let release = catalog::default_release();
        let c = builds::drafts::Catalog::new(&release);
        let mut w = builds::drafts::Workspace::default();
        w.place_skill(0, "Metadata/Items/Gem/SkillGemBoneCage", &c)
            .unwrap();
        w.set_planned_gem_level(0, Some(20), &c).unwrap();
        let report =
            app_core::condition_report::workspace(&w, &release, "Witch", "Infernalist", None)
                .unwrap();
        let b = panel(Ok(report));
        fn descend(w: &gtk::Widget, rows: &mut Vec<gtk::Widget>) {
            if rows.contains(w) {
                return;
            }
            rows.push(w.clone());
            let mut child = w.first_child();
            while let Some(c) = child {
                child = c.next_sibling();
                descend(&c, rows);
            }
            if let Some(exp) = w.downcast_ref::<gtk::Expander>()
                && let Some(c) = exp.child()
            {
                descend(&c, rows);
            }
        }
        let mut rows = vec![];
        descend(b.upcast_ref(), &mut rows);
        let rarity = rows
            .iter()
            .find(|w| w.widget_name() == "condition-enemy-rarity")
            .unwrap()
            .downcast_ref::<gtk::DropDown>()
            .unwrap();
        let consume = rows
            .iter()
            .find(|w| w.widget_name() == "condition-consumption")
            .unwrap()
            .downcast_ref::<gtk::DropDown>()
            .unwrap();
        let prior = rows
            .iter()
            .find(|w| w.widget_name() == "condition-consumed-before")
            .unwrap()
            .downcast_ref::<gtk::SpinButton>()
            .unwrap();
        let pin = rows
            .iter()
            .filter_map(|w| w.downcast_ref::<gtk::CheckButton>())
            .find(|b| b.label().as_deref() == Some("Enemy pinned"))
            .unwrap();
        let result = || {
            rows.iter()
                .filter(|w| w.widget_name() == "condition-target-result")
                .filter_map(|w| w.downcast_ref::<gtk::Label>())
                .map(|l| l.text().to_string())
                .collect::<Vec<_>>()
        };
        let before = result();
        rarity.set_selected(3);
        pin.set_active(true);
        consume.set_selected(1);
        assert!(
            result()
                .iter()
                .any(|v| v.contains("2 → 1 remaining · 0 second immunity")),
            "{:?}",
            result()
        );
        prior.set_value(1.);
        assert!(
            result()
                .iter()
                .any(|v| v.contains("1 → 0 remaining · 1 second immunity")),
            "{:?}",
            result()
        );
        consume.set_selected(0);
        rarity.set_selected(0);
        pin.set_active(false);
        assert_eq!(result(), before);
    }

    #[test]
    #[ignore = "requires isolated Wayland/GTK display"]
    fn native_surpassing_impale_branches_restore_baseline() {
        gtk::init().unwrap();
        let release = catalog::default_release();
        let c = builds::drafts::Catalog::new(&release);
        let tree = catalog::tree_for(&release, "Witch", Some("Infernalist")).unwrap();
        let graph = passives::RouteGraph::with_ascendancy(&tree, "Witch", "Infernalist").unwrap();
        let initial = graph
            .set_budget(&passives::RouteState::default(), 120)
            .unwrap();
        let path = graph.shortest_route(&initial, "8246").unwrap().unwrap();
        let route = graph.apply_route(&initial, &path).unwrap();
        let mut w = builds::drafts::Workspace::default();
        w.level = Some(90);
        w.place_skill(0, "Metadata/Items/Gems/SkillGemArmourBreaker", &c)
            .unwrap();
        w.set_planned_gem_level(0, Some(20), &c).unwrap();
        w.equip_base(
            loadout::Slot::MainHand,
            Some("Metadata/Items/Weapons/TwoHandWeapons/TwoHandMaces/FourTwoHandMace2"),
            &c,
        )
        .unwrap();
        let report = app_core::condition_report::workspace(
            &w,
            &release,
            "Witch",
            "Infernalist",
            Some(&route.to_json()),
        )
        .unwrap();
        let b = panel(Ok(report));
        fn descend(w: &gtk::Widget, rows: &mut Vec<gtk::Widget>) {
            if rows.contains(w) {
                return;
            }
            rows.push(w.clone());
            let mut child = w.first_child();
            while let Some(c) = child {
                child = c.next_sibling();
                descend(&c, rows);
            }
            if let Some(exp) = w.downcast_ref::<gtk::Expander>()
                && let Some(c) = exp.child()
            {
                descend(&c, rows);
            }
        }
        let mut rows = vec![];
        descend(b.upcast_ref(), &mut rows);
        let entry = rows
            .iter()
            .find(|w| w.widget_name() == "condition-prior-impales")
            .unwrap()
            .downcast_ref::<gtk::Entry>()
            .unwrap();
        let result = || {
            rows.iter()
                .filter(|w| w.widget_name() == "condition-target-result")
                .filter_map(|w| w.downcast_ref::<gtk::Label>())
                .map(|l| l.text().to_string())
                .collect::<Vec<_>>()
        };
        let before = result();
        entry.set_text("physical:300,spectral:100");
        assert!(
            result().iter().any(|r| r.contains("Impale outcome")
                && r.contains("85.0%")
                && r.contains("15.0%")),
            "{:?}",
            result()
        );
        entry.set_text("");
        assert_eq!(result(), before);
    }

    #[test]
    #[ignore = "requires isolated Wayland/GTK display"]
    fn native_necrotic_pool_controls_restore_baseline() {
        gtk::init().unwrap();
        let release = catalog::default_release();
        let c = builds::drafts::Catalog::new(&release);
        let mut w = builds::drafts::Workspace::default();
        w.place_skill(0, "Metadata/Items/Gem/SkillGemEntangle", &c)
            .unwrap();
        w.set_planned_gem_level(0, Some(20), &c).unwrap();
        let report =
            app_core::condition_report::workspace(&w, &release, "Witch", "Infernalist", None)
                .unwrap();
        let b = panel(Ok(report));
        fn descend(w: &gtk::Widget, rows: &mut Vec<gtk::Widget>) {
            if rows.contains(w) {
                return;
            }
            rows.push(w.clone());
            let mut child = w.first_child();
            while let Some(c) = child {
                child = c.next_sibling();
                descend(&c, rows);
            }
            if let Some(exp) = w.downcast_ref::<gtk::Expander>()
                && let Some(c) = exp.child()
            {
                descend(&c, rows);
            }
        }
        let mut rows = vec![];
        descend(b.upcast_ref(), &mut rows);
        let entry = rows
            .iter()
            .find(|w| w.widget_name() == "condition-active-poisons")
            .unwrap()
            .downcast_ref::<gtk::Entry>()
            .unwrap();
        let cap = rows
            .iter()
            .find(|w| w.widget_name() == "condition-regular-poison-capacity")
            .unwrap()
            .downcast_ref::<gtk::SpinButton>()
            .unwrap();
        let result = || {
            rows.iter()
                .filter(|w| w.widget_name() == "condition-target-result")
                .filter_map(|w| w.downcast_ref::<gtk::Label>())
                .map(|l| l.text().to_string())
                .collect::<Vec<_>>()
        };
        let before = result();
        cap.set_value(1.);
        entry.set_text("regular:100:4,necrotic:20:3,gas:15:1");
        assert!(
            result().iter().any(|r| r.contains("combined source 135")),
            "{:?}",
            result()
        );
        entry.set_text("gas:10:2,gas:15:1");
        assert!(
            result().iter().any(|r| r.contains("Only one gas-cloud")),
            "{:?}",
            result()
        );
        entry.set_text("");
        cap.set_value(-1.);
        assert_eq!(result(), before);
    }

    #[test]
    #[ignore = "requires isolated Wayland/GTK display"]
    fn native_linked_curse_sources_stay_group_scoped() {
        use calc::curse_triggers::{DOEDRES_UNDOING, IMMINENT_DOOM};
        gtk::init().unwrap();
        let release = catalog::default_release();
        let c = builds::drafts::Catalog::new(&release);
        let mut w = builds::drafts::Workspace::default();
        for (i, id) in [
            "Metadata/Items/Gems/SkillGemVulnerability",
            "Metadata/Items/Gems/SkillGemEnfeeble",
            "Metadata/Items/Gems/SkillGemTemporalChains",
        ]
        .into_iter()
        .enumerate()
        {
            w.place_skill(i, id, &c).unwrap();
            w.set_planned_gem_level(i, Some(20), &c).unwrap();
        }
        w.loadout = w.loadout.add_support(0, IMMINENT_DOOM, &c).unwrap();
        w.loadout = w.loadout.add_support(1, DOEDRES_UNDOING, &c).unwrap();
        let report =
            app_core::condition_report::workspace(&w, &release, "Witch", "Infernalist", None)
                .unwrap();
        let b = panel(Ok(report));
        fn descend(w: &gtk::Widget, rows: &mut Vec<gtk::Widget>) {
            if rows.contains(w) {
                return;
            }
            rows.push(w.clone());
            let mut child = w.first_child();
            while let Some(c) = child {
                child = c.next_sibling();
                descend(&c, rows);
            }
            if let Some(exp) = w.downcast_ref::<gtk::Expander>()
                && let Some(c) = exp.child()
            {
                descend(&c, rows);
            }
        }
        let scroller = gtk::ScrolledWindow::builder()
            .child(&b)
            .hscrollbar_policy(gtk::PolicyType::Never)
            .build();
        let win = gtk::Window::builder()
            .default_width(850)
            .default_height(700)
            .child(&scroller)
            .build();
        crate::build_view::install_theme(&win);
        win.present();
        let mut rows = vec![];
        descend(b.upcast_ref(), &mut rows);
        let labels = |name: &str| {
            let group = rows
                .iter()
                .filter_map(|r| r.downcast_ref::<gtk::Expander>())
                .find(|e| {
                    e.label()
                        .is_some_and(|l| l.starts_with(&format!("{name} · ")))
                })
                .unwrap();
            group.set_expanded(true);
            let mut inner = vec![];
            descend(&group.child().unwrap(), &mut inner);
            inner
                .iter()
                .filter_map(|w| w.downcast_ref::<gtk::Label>())
                .map(|l| l.text().to_string())
                .collect::<Vec<_>>()
                .join("\n")
        };
        let doom = labels("Vulnerability");
        assert!(
            doom.contains("Linked curse trigger sources")
                && doom.contains("60% less curse duration")
                && doom.contains("400ms trigger delay"),
            "{doom}"
        );
        assert!(
            doom.contains("Parent effective level 20")
                && doom.contains("base curse duration 9.00s"),
            "{doom}"
        );
        assert!(!doom.contains("Witchtoad spawn"));
        let frogs = labels("Enfeeble");
        assert!(
            frogs.contains("250ms per ground area") && frogs.contains("base ground limit 2"),
            "{frogs}"
        );
        assert!(!frogs.contains("Doom Blast on removal"));
        assert!(!labels("Temporal Chains").contains("Linked curse trigger sources"));
        assert!(
            doom.contains("actual trigger rate are not yet verified")
                && frogs.contains("spawn rate is not enemy hit rate")
        );
        win.close();
    }

    #[test]
    #[ignore = "requires isolated Wayland/GTK display"]
    fn native_victim_condition_controls_restore_baseline() {
        gtk::init().unwrap();
        let release = catalog::default_release();
        let c = builds::drafts::Catalog::new(&release);
        let mut w = builds::drafts::Workspace::default();
        w.place_skill(0, "Metadata/Items/Gem/SkillGemEntangle", &c)
            .unwrap();
        w.set_planned_gem_level(0, Some(20), &c).unwrap();
        for id in [
            "Metadata/Items/Gems/SupportGemLacerate",
            "Metadata/Items/Gems/SupportGemEnvenom",
        ] {
            w.loadout = w.loadout.add_support(0, id, &c).unwrap();
        }
        let report =
            app_core::condition_report::workspace(&w, &release, "Witch", "Infernalist", None)
                .unwrap();
        let b = panel(Ok(report));
        fn descend(w: &gtk::Widget, rows: &mut Vec<gtk::Widget>) {
            if rows.contains(w) {
                return;
            }
            rows.push(w.clone());
            let mut child = w.first_child();
            while let Some(c) = child {
                child = c.next_sibling();
                descend(&c, rows);
            }
            if let Some(exp) = w.downcast_ref::<gtk::Expander>()
                && let Some(c) = exp.child()
            {
                descend(&c, rows);
            }
        }
        let mut rows = vec![];
        descend(b.upcast_ref(), &mut rows);
        let find = |id: &str| rows.iter().find(|w| w.widget_name() == id).unwrap();
        let spin = |id: &str| find(id).downcast_ref::<gtk::SpinButton>().unwrap();
        let aggravated = find("condition-preview-aggravated-bleed")
            .downcast_ref::<gtk::DropDown>()
            .unwrap();
        let result = || {
            rows.iter()
                .filter(|w| w.widget_name() == "condition-target-result")
                .filter_map(|w| w.downcast_ref::<gtk::Label>())
                .map(|l| l.text().to_string())
                .collect::<Vec<_>>()
        };
        let before = result();
        spin("condition-incision").set_value(3.);
        spin("condition-festering-wounds").set_value(20.);
        aggravated.set_selected(1);
        let after = result();
        assert!(
            after.iter().any(|r| r.contains("Incision: 3")
                && r.contains("bleeding target effect ×2")
                && r.contains("poison target effect ×1.4")),
            "{after:?}"
        );
        spin("condition-incision").set_value(-1.);
        spin("condition-festering-wounds").set_value(-1.);
        aggravated.set_selected(0);
        assert_eq!(result(), before);
    }

    #[test]
    #[ignore = "requires isolated Wayland/GTK display"]
    fn native_corrupted_blood_event_controls_restore_baseline() {
        gtk::init().unwrap();
        let release = catalog::default_release();
        let c = builds::drafts::Catalog::new(&release);
        let mut w = builds::drafts::Workspace::default();
        w.place_skill(0, "Metadata/Items/Gem/SkillGemEntangle", &c)
            .unwrap();
        w.set_planned_gem_level(0, Some(20), &c).unwrap();
        let report =
            app_core::condition_report::workspace(&w, &release, "Witch", "Infernalist", None)
                .unwrap();
        let b = panel(Ok(report));
        fn descend(w: &gtk::Widget, rows: &mut Vec<gtk::Widget>) {
            if rows.contains(w) {
                return;
            }
            rows.push(w.clone());
            let mut child = w.first_child();
            while let Some(c) = child {
                child = c.next_sibling();
                descend(&c, rows);
            }
            if let Some(exp) = w.downcast_ref::<gtk::Expander>()
                && let Some(c) = exp.child()
            {
                descend(&c, rows);
            }
        }
        let mut rows = vec![];
        descend(b.upcast_ref(), &mut rows);
        let spin = |id: &str| {
            rows.iter()
                .find(|w| w.widget_name() == id)
                .unwrap()
                .downcast_ref::<gtk::SpinButton>()
                .unwrap()
        };
        let result = || {
            rows.iter()
                .filter(|w| w.widget_name() == "condition-target-result")
                .filter_map(|w| w.downcast_ref::<gtk::Label>())
                .map(|l| l.text().to_string())
                .collect::<Vec<_>>()
        };
        let before = result();
        assert!(
            !before
                .iter()
                .any(|r| r.contains("Independent Corrupted Blood")),
            "{before:?}"
        );
        spin("condition-blood-max-life").set_value(1000.);
        spin("condition-blood-stored").set_value(200.);
        spin("condition-blood-life-loss").set_value(350.);
        assert!(
            result()
                .iter()
                .any(|r| r.contains("additional Life lost 200")),
            "{:?}",
            result()
        );
        spin("condition-blood-recovery").set_value(20.);
        assert!(
            result().iter().any(|r| r.contains("one independent")),
            "{:?}",
            result()
        );
        for id in ["max-life", "stored", "life-loss", "recovery"] {
            spin(&format!("condition-blood-{id}")).set_value(-1.);
        }
        assert_eq!(result(), before);
    }

    #[test]
    #[ignore = "requires isolated Wayland/GTK display"]
    fn native_impale_pool_entry_recalculates_and_restores() {
        gtk::init().unwrap();
        let release = catalog::default_release();
        let c = builds::drafts::Catalog::new(&release);
        let mut w = builds::drafts::Workspace::default();
        for (i, id) in [
            "Metadata/Items/Gem/SkillGemBonestorm",
            "Metadata/Items/Gems/SkillGemArmourBreaker",
        ]
        .into_iter()
        .enumerate()
        {
            w.place_skill(i, id, &c).unwrap();
            w.set_planned_gem_level(i, Some(20), &c).unwrap();
        }
        w.equip_base(
            loadout::Slot::MainHand,
            Some("Metadata/Items/Weapons/TwoHandWeapons/TwoHandMaces/FourTwoHandMace2"),
            &c,
        )
        .unwrap();
        let report =
            app_core::condition_report::workspace(&w, &release, "Witch", "Infernalist", None)
                .unwrap();
        let b = panel(Ok(report));
        fn descend(w: &gtk::Widget, rows: &mut Vec<gtk::Widget>) {
            if rows.contains(w) {
                return;
            }
            rows.push(w.clone());
            let mut child = w.first_child();
            while let Some(c) = child {
                child = c.next_sibling();
                descend(&c, rows);
            }
            if let Some(exp) = w.downcast_ref::<gtk::Expander>()
                && let Some(c) = exp.child()
            {
                descend(&c, rows);
            }
        }
        let mut rows = vec![];
        descend(b.upcast_ref(), &mut rows);
        let entry = rows
            .iter()
            .find(|w| w.widget_name() == "condition-prior-impales")
            .unwrap()
            .downcast_ref::<gtk::Entry>()
            .unwrap();
        let result = || {
            rows.iter()
                .filter(|w| w.widget_name() == "condition-target-result")
                .filter_map(|w| w.downcast_ref::<gtk::Label>())
                .map(|l| l.text().to_string())
                .collect::<Vec<_>>()
        };
        let before = result();
        assert!(before.iter().any(|r| r.contains("Impale:")), "{before:?}");
        entry.set_text("physical:300,physical:100");
        assert!(
            result().iter().any(|v| v.contains("extraction: +300")),
            "{:?}",
            result()
        );
        entry.set_text("not a value");
        assert!(result().iter().any(|v| v.contains("Use physical")));
        entry.set_text("");
        assert_eq!(result(), before);
    }

    #[test]
    #[ignore = "requires isolated Wayland/GTK display"]
    fn native_release_one_target_debuffs_toggle_and_restore() {
        gtk::init().unwrap();
        let release = catalog::default_release();
        let c = builds::drafts::Catalog::new(&release);
        let mut w = builds::drafts::Workspace::default();
        w.place_skill(0, "Metadata/Items/Gem/SkillGemEntangle", &c)
            .unwrap();
        w.set_planned_gem_level(0, Some(20), &c).unwrap();
        let report =
            app_core::condition_report::workspace(&w, &release, "Witch", "Infernalist", None)
                .unwrap();
        let b = panel(Ok(report));
        fn descend(w: &gtk::Widget, rows: &mut Vec<gtk::Widget>) {
            if rows.contains(w) {
                return;
            }
            rows.push(w.clone());
            let mut child = w.first_child();
            while let Some(c) = child {
                child = c.next_sibling();
                descend(&c, rows);
            }
            if let Some(exp) = w.downcast_ref::<gtk::Expander>()
                && let Some(c) = exp.child()
            {
                descend(&c, rows);
            }
        }
        let mut rows = vec![];
        descend(b.upcast_ref(), &mut rows);
        let weakness = rows
            .iter()
            .find(|w| w.widget_name() == "condition-critical-weakness-stacks")
            .unwrap()
            .downcast_ref::<gtk::SpinButton>()
            .unwrap();
        let broken = rows
            .iter()
            .filter_map(|w| w.downcast_ref::<gtk::CheckButton>())
            .find(|b| b.label().as_deref() == Some("Enemy fully armour broken"))
            .unwrap();
        let result = || {
            rows.iter()
                .filter(|w| w.widget_name() == "condition-target-result")
                .filter_map(|w| w.downcast_ref::<gtk::Label>())
                .map(|l| l.text().to_string())
                .collect::<Vec<_>>()
        };
        let before = result();
        weakness.set_value(3.);
        broken.set_active(true);
        assert!(
            result().iter().any(|v| v
                .contains("Total crit chance including explicit Critical Weakness")
                && v.contains("+25% Physical taken")),
            "{:?}",
            result()
        );
        weakness.set_value(-1.);
        broken.set_active(false);
        assert_eq!(result(), before);
    }

    #[test]
    #[ignore = "requires isolated Wayland/GTK display"]
    fn native_active_breaking_pin_source_selects_and_restores() {
        gtk::init().unwrap();
        let release = catalog::default_release();
        let c = builds::drafts::Catalog::new(&release);
        let mut w = builds::drafts::Workspace::default();
        for (i, id) in [
            "Metadata/Items/Gem/SkillGemBoneCage",
            "Metadata/Items/Gems/SkillGemSkeletalSniper",
        ]
        .into_iter()
        .enumerate()
        {
            w.place_skill(i, id, &c).unwrap();
            w.set_planned_gem_level(i, Some(20), &c).unwrap();
        }
        w.loadout = w
            .loadout
            .add_support(0, "Metadata/Items/Gems/SupportGemBreakingPin", &c)
            .unwrap();
        let report =
            app_core::condition_report::workspace(&w, &release, "Witch", "Infernalist", None)
                .unwrap();
        let b = panel(Ok(report));
        fn descend(w: &gtk::Widget, rows: &mut Vec<gtk::Widget>) {
            if rows.contains(w) {
                return;
            }
            rows.push(w.clone());
            let mut child = w.first_child();
            while let Some(c) = child {
                child = c.next_sibling();
                descend(&c, rows);
            }
            if let Some(exp) = w.downcast_ref::<gtk::Expander>()
                && let Some(c) = exp.child()
            {
                descend(&c, rows);
            }
        }
        let mut rows = vec![];
        descend(b.upcast_ref(), &mut rows);
        let dropdown = rows
            .iter()
            .find(|w| w.widget_name() == "condition-active-breaking-pin")
            .unwrap()
            .downcast_ref::<gtk::DropDown>()
            .unwrap();
        let result = || {
            rows.iter()
                .filter(|w| w.widget_name() == "condition-target-result")
                .filter_map(|w| w.downcast_ref::<gtk::Label>())
                .map(|l| l.text().to_string())
                .collect::<Vec<_>>()
        };
        let before = result();
        assert!(!before.iter().any(|v| v.contains("Active Breaking Pin:")));
        dropdown.set_selected(1);
        assert!(
            result()
                .iter()
                .filter(|v| v.contains("Active Breaking Pin: 1639"))
                .count()
                >= 2,
            "{:?}",
            result()
        );
        dropdown.set_selected(0);
        assert_eq!(result(), before);
    }

    #[test]
    #[ignore = "requires isolated Wayland/GTK display"]
    fn native_personal_pin_count_recomputes_and_restores() {
        gtk::init().unwrap();
        let release = catalog::default_release();
        let tree = catalog::tree_for(&release, "Witch", Some("Infernalist")).unwrap();
        let graph = passives::RouteGraph::with_ascendancy(&tree, "Witch", "Infernalist").unwrap();
        let initial = graph
            .set_budget(&passives::RouteState::default(), 120)
            .unwrap();
        let route = graph
            .apply_route(
                &initial,
                &graph.shortest_route(&initial, "5284").unwrap().unwrap(),
            )
            .unwrap();
        let c = builds::drafts::Catalog::new(&release);
        let mut w = builds::drafts::Workspace::default();
        w.place_skill(0, "Metadata/Items/Gem/SkillGemEntangle", &c)
            .unwrap();
        w.set_planned_gem_level(0, Some(20), &c).unwrap();
        let report = app_core::condition_report::workspace(
            &w,
            &release,
            "Witch",
            "Infernalist",
            Some(&route.to_json()),
        )
        .unwrap();
        let b = panel(Ok(report));
        fn descend(w: &gtk::Widget, rows: &mut Vec<gtk::Widget>) {
            if rows.contains(w) {
                return;
            }
            rows.push(w.clone());
            let mut child = w.first_child();
            while let Some(c) = child {
                child = c.next_sibling();
                descend(&c, rows);
            }
            if let Some(exp) = w.downcast_ref::<gtk::Expander>()
                && let Some(c) = exp.child()
            {
                descend(&c, rows);
            }
        }
        let mut rows = vec![];
        descend(b.upcast_ref(), &mut rows);
        let count = rows
            .iter()
            .find(|w| w.widget_name() == "condition-player-recently-pinned-count")
            .unwrap()
            .downcast_ref::<gtk::SpinButton>()
            .unwrap();
        let result = || {
            rows.iter()
                .filter(|w| w.widget_name() == "condition-target-result")
                .filter_map(|w| w.downcast_ref::<gtk::Label>())
                .map(|l| l.text().to_string())
                .collect::<Vec<_>>()
        };
        let before = result();
        assert!(before.iter().any(|r| r.contains("Recent personal Pins")));
        count.set_value(0.);
        let zero = result();
        assert!(
            zero.iter()
                .any(|r| r.contains("Critical damage bonus with explicit recent personal Pins")),
            "{zero:?}"
        );
        count.set_value(3.);
        assert_ne!(result(), zero);
        count.set_value(5.);
        let capped = result();
        count.set_value(20.);
        assert_eq!(result(), capped);
        count.set_value(-1.);
        assert_eq!(result(), before);
    }

    #[test]
    #[ignore = "requires isolated Wayland/GTK display"]
    fn native_pinned_gain_condition_toggle_recomputes_and_restores() {
        gtk::init().unwrap();
        let release = catalog::default_release();
        let tree = catalog::tree_for(&release, "Witch", Some("Infernalist")).unwrap();
        let graph = passives::RouteGraph::with_ascendancy(&tree, "Witch", "Infernalist").unwrap();
        let initial = graph
            .set_budget(&passives::RouteState::default(), 120)
            .unwrap();
        let route = graph
            .apply_route(
                &initial,
                &graph.shortest_route(&initial, "58183").unwrap().unwrap(),
            )
            .unwrap();
        let c = builds::drafts::Catalog::new(&release);
        let mut w = builds::drafts::Workspace::default();
        w.place_skill(0, "Metadata/Items/Gem/SkillGemEntangle", &c)
            .unwrap();
        w.set_planned_gem_level(0, Some(20), &c).unwrap();
        let report = app_core::condition_report::workspace(
            &w,
            &release,
            "Witch",
            "Infernalist",
            Some(&route.to_json()),
        )
        .unwrap();
        let b = panel(Ok(report));
        fn descend(w: &gtk::Widget, rows: &mut Vec<gtk::Widget>) {
            if rows.contains(w) {
                return;
            }
            rows.push(w.clone());
            let mut child = w.first_child();
            while let Some(c) = child {
                child = c.next_sibling();
                descend(&c, rows);
            }
            if let Some(exp) = w.downcast_ref::<gtk::Expander>()
                && let Some(c) = exp.child()
            {
                descend(&c, rows);
            }
        }
        let mut rows = vec![];
        descend(b.upcast_ref(), &mut rows);
        let toggle = rows
            .iter()
            .filter_map(|w| w.downcast_ref::<gtk::CheckButton>())
            .find(|c| c.label().as_deref() == Some("Enemy pinned"))
            .unwrap();
        let result = || {
            rows.iter()
                .filter(|w| w.widget_name() == "condition-target-result")
                .filter_map(|w| w.downcast_ref::<gtk::Label>())
                .map(|l| l.text().to_string())
                .collect::<Vec<_>>()
        };
        let before = result();
        assert!(
            !before
                .iter()
                .any(|r| r.contains("Conditional gain-as-extra hit"))
        );
        toggle.set_active(true);
        assert!(
            result()
                .iter()
                .any(|r| r.contains("Conditional gain-as-extra hit")),
            "{:?}",
            result()
        );
        toggle.set_active(false);
        assert_eq!(result(), before);
    }

    #[test]
    #[ignore = "requires isolated Wayland/GTK display"]
    fn native_condition_panel_snapshot_and_workspace_parity() {
        gtk::init().unwrap();
        let release = catalog::default_release();
        let store = builds::Store::memory().unwrap();
        let model = if let Some(path) = std::env::var_os("EXILE_CONDITIONS_QA_BACKUP") {
            let input = std::fs::read(path).unwrap();
            let imported = store.import_backup_at(&input, &release).unwrap();
            store.actual_read(imported.id, &release).unwrap().model
        } else {
            calc::planned()
        };
        let r = app_core::condition_report::snapshot(&model, &release).unwrap();
        use calc::conditions::{Condition, Metric};
        let player = r
            .groups
            .iter()
            .find(|r| r.name == "Entangle" && r.actor == "player")
            .expect("player plant action");
        assert_eq!(
            player
                .effects
                .modifier(Condition::Freeze, Metric::Buildup)
                .unwrap()
                .multiplier(),
            2.625
        );
        assert!(player.hits.iter().any(|h| h.freeze_cold_input.is_some()));
        let mage = r
            .groups
            .iter()
            .find(|r| r.name == "Skeletal Frost Mage" && r.actor == "minion")
            .unwrap();
        assert_ne!(
            mage.effects
                .modifier(Condition::Freeze, Metric::Buildup)
                .map(|m| m.multiplier()),
            Some(2.625)
        );
        assert!(mage.hits.iter().any(|h| h.freeze_cold_input.is_some()));
        if let Some(path) = std::env::var_os("EXILE_CONDITIONS_QA_JSON") {
            std::fs::write(path, serde_json::to_string_pretty(&r.json()).unwrap()).unwrap();
        }
        let panel = panel(Ok(r));
        let exp = panel
            .first_child()
            .unwrap()
            .downcast::<gtk::Expander>()
            .unwrap();
        assert!(exp.is_expanded());
        assert_eq!(exp.label().as_deref(), Some("Ailments and conditions"));
        let scroller = gtk::ScrolledWindow::builder()
            .child(&panel)
            .hscrollbar_policy(gtk::PolicyType::Never)
            .build();
        let window = gtk::Window::builder()
            .title("Exile Loom · Character Stats · Conditions QA")
            .default_width(850)
            .default_height(920)
            .child(&scroller)
            .build();
        crate::build_view::install_theme(&window);
        window.present();
        let start = Instant::now();
        while start.elapsed() < Duration::from_millis(700) {
            while gtk::glib::MainContext::default().iteration(false) {}
            std::thread::sleep(Duration::from_millis(10));
        }
        assert!(panel.is_mapped());
        assert!(panel.width() <= window.width());
        fn descendants(w: &gtk::Widget) -> Vec<gtk::Widget> {
            let mut out = vec![w.clone()];
            let mut c = w.first_child();
            while let Some(v) = c {
                c = v.next_sibling();
                out.extend(descendants(&v));
            }
            // GTK does not parent a collapsed Expander's child in the
            // widget hierarchy until expanded; inspect its owned content.
            if let Some(exp) = w.downcast_ref::<gtk::Expander>()
                && let Some(child) = exp.child()
                && !out.contains(&child)
            {
                out.extend(descendants(&child));
            }
            out
        }
        let widgets = descendants(panel.upcast_ref());
        let named = |name: &str| {
            widgets
                .iter()
                .find(|w| w.widget_name() == name)
                .unwrap()
                .clone()
        };
        let results = || {
            widgets
                .iter()
                .filter(|w| w.widget_name() == "condition-target-result")
                .filter_map(|w| w.downcast_ref::<gtk::Label>())
                .map(|l| l.text().to_string())
                .collect::<Vec<_>>()
        };
        let common = named("condition-common-threshold")
            .downcast::<gtk::SpinButton>()
            .unwrap();
        common.set_value(100000.);
        let baseline = results();
        assert!(
            baseline
                .iter()
                .any(|r| r.contains("freeze (unmitigated reference)")),
            "No visible freeze reference after threshold edit: {baseline:?}"
        );
        let cold = named("condition-target-cold-resistance-(%)")
            .downcast::<gtk::SpinButton>()
            .unwrap();
        cold.set_value(50.);
        let check = named("condition-use-defences")
            .downcast::<gtk::CheckButton>()
            .unwrap();
        check.set_active(true);
        let half = results();
        assert!(half.iter().any(|r| r.contains("freeze (effective target)")));
        assert_ne!(baseline, half);
        cold.set_value(100.);
        assert_ne!(results(), half);
        check.set_active(false);
        assert_eq!(results(), baseline);
        if let Some(path) = std::env::var_os("EXILE_CONDITIONS_QA_PNG") {
            cold.set_value(50.);
            check.set_active(true);
            let details = widgets
                .iter()
                .filter_map(|w| w.downcast_ref::<gtk::Expander>())
                .find(|e| {
                    e.label().as_deref()
                        == Some("Effective target defences and thresholds (optional)")
                })
                .unwrap();
            details.set_expanded(true);
            let start = Instant::now();
            while start.elapsed() < Duration::from_millis(700) {
                while gtk::glib::MainContext::default().iteration(false) {}
                std::thread::sleep(Duration::from_millis(10));
            }
            assert!(panel.width() <= window.width());
            let paint = gtk::WidgetPaintable::new(Some(&window));
            let snap = gtk::Snapshot::new();
            paint.snapshot(&snap, f64::from(window.width()), f64::from(window.height()));
            let node = snap.to_node().unwrap();
            window
                .renderer()
                .unwrap()
                .render_texture(&node, None)
                .save_to_png(PathBuf::from(path))
                .unwrap();
        }
        window.close();
        // Same renderer backed by a different class/draft, not a stored
        // example's initial gear or passive allocation.
        let w = builds::drafts::Workspace::default();
        let p = super::panel(app_core::condition_report::workspace(
            &w, &release, "Warrior", "", None,
        ));
        assert_eq!(p.widget_name(), "character-conditions");
    }
}
