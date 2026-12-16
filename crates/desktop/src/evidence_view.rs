//! Archived evidence is intentionally never sent to calculators.
use crate::{content, heading, label, scrolled, vertical};
use gtk::prelude::*;
use gtk4 as gtk;
use serde_json::Value;

fn data() -> Value {
    serde_json::from_str(include_str!(
        "../../../assets/preview/reference-observations.json"
    ))
    .expect("pinned observations")
}
fn note(text: &str) -> gtk::Label {
    let x = label(text);
    x.add_css_class("planner-note");
    x
}
fn card(text: &str) -> gtk::Box {
    let b = vertical(6);
    b.add_css_class("plan-card");
    let title = label(text);
    title.add_css_class("title-3");
    b.append(&title);
    b
}
fn text<'a>(v: &'a Value, k: &str) -> &'a str {
    v[k].as_str().unwrap_or("")
}
pub fn observations() -> gtk::Box {
    observations_inner(false)
}
pub(super) fn overview_observations() -> gtk::Box {
    observations_inner(true)
}
fn observations_inner(inline: bool) -> gtk::Box {
    let b = if inline { vertical(8) } else { content() };
    let model = data();
    let title = if inline {
        label("Damage benchmarks · in-game evidence")
    } else {
        heading("In-game evidence")
    };
    if inline {
        title.add_css_class("title-2");
    }
    b.append(&title);
    b.append(&note("Readings are tied to the captured skill part, effective level and weapon set. They do not replace build calculations, and are not compared across those conditions."));
    for r in model["observations"].as_array().into_iter().flatten() {
        let c = card(&format!("{} · {}", text(r, "skill"), text(r, "component")));
        c.append(&note(&format!(
            "Level {} · Weapon Set {}",
            r["level"],
            text(r, "weaponSet")
        )));
        let words = |key: &str, title: &str| r[key].as_f64().map(|n| format!("{title}: {n:.2}"));
        let lines = [
            words("tooltipDps", "Tooltip DPS"),
            words("averageHit", "Average damage per hit"),
        ]
        .into_iter()
        .flatten()
        .collect::<Vec<_>>();
        c.append(&label(&lines.join(" · ")));
        if let Some(n) = r["count"].as_u64() {
            c.append(&note(&format!("{} companions selected in the capture; this is one action’s readout, not total roster DPS.",n)));
        }
        b.append(&c);
    }
    let r = card("Raxx’s Plant Oracle · reported display values");
    for t in model["targets"].as_array().into_iter().flatten() {
        let level = t["displayedGemLevel"]
            .as_u64()
            .map(|l| format!(" · shown level {l}"))
            .unwrap_or_default();
        r.append(&label(&format!(
            "{}: {}{level}",
            text(t, "skill"),
            t["reportedDamage"]
        )));
    }
    r.append(&note(text(&model, "target_metric")));
    b.append(&r);
    b
}
pub fn freeze(model: &Value) -> gtk::Box {
    let b = content();
    b.append(&heading("Freeze Engine"));
    b.append(&note("Freeze buildup, chill magnitude and elemental damage are separate. No enemy ailment threshold or freeze uptime is assumed."));
    match calc::ailments::entangle(model) {
        Ok(r) => {
            let f = card("Entangle · eligible hits");
            f.append(&label(&format!(
                "{:.3}× freeze buildup from verified modifiers ({:+.0}% increased / {:.0}% more).",
                r.freeze_multiplier, r.freeze_increased, r.freeze_more
            )));
            f.append(&label(&format!(
                "{:+.0}% chill magnitude · {:+.0}% chill duration.",
                r.chill_magnitude_increased, r.chill_duration_increased
            )));
            let exp = gtk::Expander::new(Some("Exact passive and support sources"));
            let c = vertical(4);
            for s in r.sources {
                c.append(&note(&s));
            }
            exp.set_child(Some(&c));
            f.append(&exp);
            b.append(&f);
        }
        Err(e) => b.append(&note(e)),
    }
    let items = card("Heart of Ice and cold support interactions");
    if let Some(g) = model["gems"]
        .as_array()
        .into_iter()
        .flatten()
        .find(|g| g["name"] == "Heart of Ice")
    {
        items.append(&label(&format!(
            "Heart of Ice · item-granted level {}.",
            g["lv"]
        )));
    }
    items.append(&note("Presence is a distinct source and range. This page does not add shatters, Freeze consumption, Brittle Armour damage amplification or Drench to baseline DPS."));
    b.append(&items);
    b
}
pub fn progression(model: &Value, catalog: Option<&sockets::Catalog>) -> gtk::Box {
    let b = content();
    b.append(&heading("Demon Magus progression"));
    let v = data();
    let current = card("Active planned equipment · socket artwork");
    current.append(&note("This section follows the current plan; the archived stages below keep their original numbers and evidence."));
    if let Some(catalog) = catalog {
        current.append(&crate::equipment::roadmap_sockets(model, catalog));
    } else {
        current.append(&note("Verified socket records are unavailable."));
    }
    b.append(&current);
    b.append(&note(text(&v["roadmap"], "metric")));
    b.append(&note("Archived stages are evidence for the original build plan. Selecting or reading one does not change the active loadout, passive tree or computed stats."));
    for s in v["roadmap"]["stages"].as_array().into_iter().flatten() {
        let c = card(&format!("Stage {} · {}", s["stage"], text(s, "label")));
        let n = s["dps"].as_f64().unwrap_or_default();
        c.append(&label(&format!(
            "{n:.2} · level {} · {}",
            s["effective_gem_level"],
            text(s, "dps_source")
        )));
        for (k, name) in [
            ("gear", "Equipment"),
            ("changes", "Changes"),
            ("cost", "Tradeoff"),
            ("gates", "Requirements"),
        ] {
            c.append(&label(&format!("{name}: {}", text(s, k))));
        }
        let notes = if s["stage"] == 0 {
            "Later observations use different levels and setups; this is not a calibrated stage delta."
        } else {
            "Socket states were not recorded for this archived stage."
        };
        c.append(&note(notes));
        b.append(&c);
    }
    b
}

pub fn skill_tabs(
    main: &impl IsA<gtk::Widget>,
    model: &Value,
    include_history: bool,
    progression_host: &gtk::Box,
) -> gtk::Notebook {
    let ui = gtk::Notebook::new();
    ui.set_vexpand(true);
    ui.append_page(main, Some(&gtk::Label::new(Some("Skill workbench"))));
    if include_history {
        ui.append_page(
            &scrolled(&freeze(model)),
            Some(&gtk::Label::new(Some("Freeze Engine"))),
        );
        ui.append_page(
            &scrolled(&observations()),
            Some(&gtk::Label::new(Some("In-game evidence"))),
        );
        ui.append_page(
            &scrolled(progression_host),
            Some(&gtk::Label::new(Some("Progression"))),
        );
    }
    ui
}
