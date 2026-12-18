use crate::{content, heading, label, scrolled, vertical};
use gtk::prelude::*;
use gtk4 as gtk;
use serde_json::Value;

fn section(text: &str) -> gtk::Label {
    let l = label(text);
    l.add_css_class("title-2");
    l
}
fn note(text: &str) -> gtk::Label {
    let l = label(text);
    l.add_css_class("planner-note");
    l
}
fn card() -> gtk::Box {
    let b = vertical(6);
    b.add_css_class("plan-card");
    b
}
fn source_list(lines: &[String]) -> gtk::Expander {
    let exp = gtk::Expander::new(Some("Calculation sources"));
    let list = vertical(3);
    for line in lines {
        list.append(&note(line));
    }
    exp.set_child(Some(&list));
    exp
}
fn hit_text(h: &calc::minions::Hit) -> String {
    let mut line = format!("{:.0}–{:.0} damage per hit", h.minimum, h.maximum);
    if let Some(avg) = h.average {
        line += &format!(" · {:.2} average including crits", avg);
    }
    if let Some(crit) = h.crit_chance {
        line += &format!(" · {:.1}% crit chance", crit);
    }
    if let Some(bonus) = h.crit_bonus {
        line += &format!(" · +{:.1}% crit damage bonus", bonus);
    }
    line
}
fn value(v: Option<f64>, decimals: usize) -> String {
    v.map(|v| format!("{v:.decimals$}"))
        .unwrap_or_else(|| "Not verified".into())
}

fn defences(d: &calc::minions::Defences) -> gtk::Box {
    let b = vertical(4);
    b.append(&section("Defences"));
    if let Some(level) = d.monster_level {
        b.append(&note(&format!("Minion actor level {level}")));
    }
    b.append(&label(&format!(
        "Maximum Life: {} (base {}; {:+.1}% increased) · Life regeneration: {}",
        value(d.max_life, 0),
        value(d.base_max_life, 0),
        d.inc_max_life,
        d.life_regen_per_second
            .map(|v| format!("{v:.1}/s"))
            .unwrap_or_else(|| "Not verified".into()),
    )));
    b.append(&label(&format!(
        "Armour: {} · Evasion: {} · Energy Shield: {}",
        value(d.armour, 0),
        value(d.evasion, 0),
        value(d.energy_shield, 0),
    )));
    if let Some(rows) = &d.resistances {
        b.append(&note("Resistance: effective / cap (uncapped; base)"));
        for (name, r) in calc::minions::RESISTANCES.into_iter().zip(rows) {
            b.append(&label(&format!(
                "{name}: {:.0}% / {:.0}% ({:.0}%; base {:.0}%)",
                r.effective, r.cap, r.uncapped, r.base,
            )));
        }
    } else {
        b.append(&note(
            "Fire, Cold, Lightning and Chaos resistances: Not verified",
        ));
    }
    if d.damage_taken_multiplier != 1. {
        b.append(&label(&format!(
            "Damage taken multiplier: ×{:.2}",
            d.damage_taken_multiplier
        )));
    }
    b.append(&source_list(&d.sources));
    b
}

fn modifier_text(m: &calc::minions::DamageModifiers) -> String {
    format!(
        "General damage: {:+.1}% increased · ×{:.3} more/less multiplier\nAttack speed: {:+.1}% · Cast speed: {:+.1}% (modeled increases)",
        m.increased, m.more_multiplier, m.increased_attack_speed, m.increased_cast_speed,
    )
}

fn reservation(report: Option<&calc::recovery::ResourceReport>, name: &str) -> String {
    let info = report.and_then(|r| {
        let mut matches = r.reservations.iter().filter(|g| g.name == name);
        let one = matches.next()?;
        matches.next().is_none().then_some(one)
    });
    match info {
        Some(r) => format!(
            "Spirit per minion: {:.0} modeled ({:.0} before reservation efficiency)",
            r.reserved_each, r.base_each
        ),
        None => "Spirit per minion: Not verified".into(),
    }
}

fn render(
    b: &gtk::Box,
    model: &Value,
    reserves: Option<&calc::recovery::ResourceReport>,
    options: calc::minions::MinionOptions,
) {
    while let Some(w) = b.first_child() {
        b.remove(&w);
    }
    let result = match calc::minions::inspect(model, options) {
        Ok(v) => v,
        Err(reason) => {
            b.append(&note(&format!("Minion report not available: {reason}.")));
            return;
        }
    };
    if result.basic_actions.is_empty()
        && result.magus.is_none()
        && result.magus_unavailable.is_none()
        && result.unmodeled_minions.is_empty()
    {
        b.append(&note("This build has no selected minions."));
    }
    if let Some(total) = calc::minions::known_basic_roster_dps(&result.basic_actions) {
        let groups = total.unresolved_groups + result.unmodeled_minions.len();
        let summary = section(&format!(
            "{} known basic-action DPS · {} minions",
            crate::build_view::number(total.dps),
            total.known_minions,
        ));
        summary.set_widget_name("minions-known-roster-dps");
        b.append(&summary);
        if groups > 0 {
            b.append(&note(&format!(
                "{groups} groups not included because damage or count is unknown."
            )));
        }
    }
    for a in &result.basic_actions {
        let c = card();
        c.append(&section(&a.name));
        c.append(&label(&format!(
            "{} · Base skill level {} → effective {} · {}",
            a.action,
            a.base_level,
            a.effective_level,
            a.recorded_count
                .map_or_else(|| "count not recorded".into(), |n| format!("{n} selected"))
        )));
        c.append(&note(&reservation(reserves, &a.name)));
        let headline = section(&format!("{:.2} modeled DPS / minion", a.dps_per_minion));
        headline.add_css_class("plan-ice");
        c.append(&headline);
        if let Some(total) = a
            .recorded_count
            .and_then(|count| calc::damage::MinionRosterDps::from_known(count, a.dps_per_minion))
        {
            let group = label(&format!(
                "{} modeled basic-action DPS · {} minions",
                crate::build_view::number(total.total),
                total.count
            ));
            group.set_widget_name("minions-roster-dps");
            c.append(&group);
        }
        c.append(&label(&format!(
            "{} · {:.2} {}/s · base action time {:.3} s",
            hit_text(&a.hit),
            a.action_rate,
            if a.attack { "attacks" } else { "casts" },
            a.base_action_seconds
        )));
        c.append(&note(&modifier_text(&a.modifiers)));
        c.append(&source_list(&a.sources));
        c.append(&defences(&a.defence));
        b.append(&c);
    }
    for (name, base, count, reason) in &result.unmodeled_minions {
        let c = card();
        c.append(&section(name));
        c.append(&note(&format!(
            "Base skill level {} · {} selected",
            base.map_or_else(|| "Not recorded".into(), |v| v.to_string()),
            count.map_or_else(|| "unknown count".into(), |v| v.to_string()),
        )));
        c.append(&note(&reservation(reserves, name)));
        c.append(&note(reason));
        b.append(&c);
    }
    if let Some(reason) = result.magus_unavailable {
        b.append(&section("Demon Magus"));
        b.append(&note(reason));
    }
    if let Some(m) = &result.magus {
        let c = card();
        c.append(&section("Demon Magus"));
        c.append(&label(&format!(
            "Base skill level {} → effective {} · {} distinct spells · {:.0}% more damage from socketed spell types",
            m.base_level, m.effective_level, m.distinct_spells, m.more_per_roster_percent,
        )));
        c.append(&note(&reservation(reserves, "Demon Magus")));
        c.append(&note("No repeat cadence or sustained DPS is inferred."));
        c.append(&source_list(&m.sources));
        c.append(&defences(&m.defence));
        b.append(&c);
        for spell in &m.spells {
            let c = card();
            c.append(&section(&spell.name));
            c.append(&label(&format!(
                "Effective skill level {}{}",
                spell.effective_level,
                spell
                    .mana_per_cast
                    .map(|v| format!(" · {:.0} Mana per cast", v))
                    .unwrap_or_default()
            )));
            for part in &spell.parts {
                c.append(&label(&format!("{}: {}", part.name, hit_text(&part.hit))));
                c.append(&note(&modifier_text(&part.modifiers)));
            }
            c.append(&source_list(&spell.sources));
            b.append(&c);
        }
    }
}

pub fn page(model: &Value) -> gtk::Notebook {
    use std::rc::Rc;
    let b = content();
    b.append(&heading("Minions"));
    b.append(&note("Minion totals use known counts and repeatable basic actions before enemy mitigation. Temporary effects are off unless explicitly enabled below."));
    let choices = vertical(3);
    let recent = gtk::CheckButton::with_label("Player has hit recently");
    let presence = gtk::CheckButton::with_label("Minions are in your Presence");
    choices.append(&recent);
    choices.append(&presence);
    b.append(&choices);
    let report = vertical(8);
    b.append(&report);
    let model = Rc::new(model.clone());
    let reserves = calc::recovery::evaluate(&model, Default::default()).ok();
    render(&report, &model, reserves.as_ref(), Default::default());
    let update = {
        let (report, recent, presence) =
            (report.downgrade(), recent.downgrade(), presence.downgrade());
        Rc::new(move || {
            if let (Some(report), Some(recent), Some(presence)) =
                (report.upgrade(), recent.upgrade(), presence.upgrade())
            {
                render(
                    &report,
                    &model,
                    reserves.as_ref(),
                    calc::minions::MinionOptions {
                        recent_player_hit: recent.is_active(),
                        minions_in_presence: presence.is_active(),
                    },
                );
            }
        })
    };
    recent.connect_toggled({
        let update = update.clone();
        move |_| update()
    });
    presence.connect_toggled(move |_| update());
    let notebook = gtk::Notebook::new();
    notebook.append_page(&scrolled(&b), Some(&gtk::Label::new(Some("Roster"))));
    const SPECTRE_TAB: u32 = 1;
    let spectres = vertical(0);
    notebook.append_page(&spectres, Some(&gtk::Label::new(Some("Spectre catalog"))));
    notebook.connect_switch_page(move |_, _, index| {
        if index == SPECTRE_TAB && spectres.first_child().is_none() {
            spectres.append(&crate::spectre_view::page());
        }
    });
    notebook
}

#[cfg(test)]
mod tests {
    use super::*;

    fn widgets<W: IsA<gtk::Widget>>(root: &W) -> Vec<gtk::Widget> {
        fn walk(w: &gtk::Widget, result: &mut Vec<gtk::Widget>) {
            result.push(w.clone());
            let mut child = w.first_child();
            while let Some(c) = child {
                child = c.next_sibling();
                walk(&c, result);
            }
        }
        let mut result = Vec::new();
        walk(root.upcast_ref(), &mut result);
        result
    }

    #[test]
    #[ignore = "requires a local GTK display"]
    fn native_minions_defence_conditions_and_spectre_tab() {
        gtk::init().unwrap();
        let notebook = page(&calc::planned());
        let window = gtk::Window::builder()
            .default_width(1100)
            .default_height(820)
            .child(&notebook)
            .build();
        crate::build_view::install_theme(&window);
        window.present();
        let settle = || {
            while gtk::glib::MainContext::default().pending() {
                gtk::glib::MainContext::default().iteration(false);
            }
        };
        let has = |needle: &str| {
            widgets(&notebook)
                .into_iter()
                .filter_map(|w| w.downcast::<gtk::Label>().ok())
                .any(|l| l.text().contains(needle))
        };
        settle();
        assert!(has("Maximum Life"));
        assert!(has("Life regeneration"));
        assert!(has("No repeat cadence or sustained DPS is inferred."));
        let presence = widgets(&notebook)
            .into_iter()
            .filter_map(|w| w.downcast::<gtk::CheckButton>().ok())
            .find(|c| c.label().as_deref() == Some("Minions are in your Presence"))
            .unwrap();
        assert!(!presence.is_active());
        assert!(has("Cold: 80% / 80% (100%; base 50%)"));
        presence.set_active(true);
        assert!(has("Cold: 80% / 80% (118%; base 50%)"));
        notebook.set_current_page(Some(1));
        settle();
        assert!(has("Spectre catalog"));
        assert!(
            widgets(&notebook)
                .into_iter()
                .any(|w| w.is::<gtk::SearchEntry>())
        );
        notebook.set_current_page(Some(0));
        assert!(presence.is_active());
        window.close();
        settle();
    }
}
