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
            | Metric::ChaosDamageAsArmourBreak => format!("{:.1}%", m.added),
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
) -> String {
    let v = match input.preview(facts, (threshold > 0.).then_some(threshold)) {
        Ok(v) => v,
        Err(e) => return e.into(),
    };
    let mut lines = vec![];
    if v["conditional_hit_damage_requires_recalculation"] == true {
        lines.push("Conditional hit damage changes are identified; this reference does not recompute the hit itself.".into());
    }
    let range = |v: &serde_json::Value| {
        format!(
            "{:.2}–{:.2}",
            v[0].as_f64().unwrap_or_default(),
            v[1].as_f64().unwrap_or_default()
        )
    };
    for r in v["poise_by_outcome"].as_array().into_iter().flatten() {
        let b = &r["buildup"];
        lines.push(format!(
            "{} · normal {}% · critical {}% · mean {:.2}% per successful hit",
            r["condition"].as_str().unwrap_or("Condition"),
            range(&b["normal_percent"]),
            range(&b["critical_percent"]),
            b["average_percent_per_successful_hit"]
                .as_f64()
                .unwrap_or_default()
        ));
    }
    for r in v["damaging_applications"].as_array().into_iter().flatten() {
        let a = &r["application"];
        if let (Some(n), Some(c)) = (
            r["assuming_every_repeatable_action_hits"]["applications_per_second"].as_f64(),
            r["stack_cap_reference"].as_u64(),
        ) {
            lines.push(format!("If every modeled repeatable action hits: {n:.2} applications/s · stack cap {c} (not assumed active stacks)."));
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
        let c = &r["reference_no_mitigation"];
        if let (Some(n), Some(z)) = (c["normal_percent"].as_f64(), c["critical_percent"].as_f64()) {
            if n > 0. || z > 0. {
                lines.push(format!(
                    "Shock chance (unmitigated reference): {n:.2}% normal / {z:.2}% critical"
                ));
            }
        }
        if r["condition"] == "chill" {
            lines.push(format!(
                "Chill magnitude if applied · normal {}% · critical {}%",
                range(&r["normal_magnitude_percent_if_applied"]),
                range(&r["critical_magnitude_percent_if_applied"])
            ));
        }
        let f = &r["reference_zero_prior_flammability"];
        if let (Some(n), Some(z)) = (f["normal_added"].as_f64(), f["critical_added"].as_f64()) {
            if n > 0. || z > 0. {
                lines.push(format!(
                    "Flammability added: {n:.2}% normal / {z:.2}% critical (no prior stacks)"
                ));
            }
        }
    }
    if !facts.is_empty() {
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
pub fn panel(result: Result<Report, Box<dyn std::error::Error>>) -> gtk::Box {
    let b = crate::vertical(6);
    b.set_widget_name("character-conditions");
    // The top-level title/expander structure is identical for every build;
    // individual sources and skill roles depend exclusively on the inputs.
    let content = crate::vertical(6);
    content.append(&crate::label(SCOPE));
    let threshold = gtk::SpinButton::with_range(0., 1000000000., 1000.);
    threshold.set_value(0.);
    let target = crate::vertical(3);
    target.append(&crate::label("Optional reference poise threshold · 0 = unknown. Enter the effective threshold for the condition; no enemy mitigation assumed."));
    target.append(&threshold);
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
                        let l = crate::label(&preview_text(&input, &[], 0.));
                        l.set_wrap(true);
                        let exp =
                            gtk::Expander::new(Some("Normal / critical application reference"));
                        exp.set_child(Some(&l));
                        body.append(&exp);
                        let update: Rc<dyn Fn(f64)> = Rc::new({
                            let weak = l.downgrade();
                            let facts = facts.clone();
                            move |t| {
                                if let Some(l) = weak.upgrade() {
                                    l.set_text(&preview_text(&input, &facts.borrow(), t));
                                }
                            }
                        });
                        let callback = update.clone();
                        threshold.connect_value_changed(move |spin| callback(spin.value()));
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
                if g.effects.is_empty() && g.hits.is_empty() {
                    body.append(&crate::label(
                        "No verified condition effects for this action.",
                    ));
                }
                let exp = gtk::Expander::new(Some(&format!("{} · {}", g.name, g.actor)));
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
        if let Some(path) = std::env::var_os("EXILE_CONDITIONS_QA_PNG") {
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
