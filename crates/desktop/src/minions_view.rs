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
    line
}
pub fn page(model: &Value) -> gtk::ScrolledWindow {
    let b = content();
    b.append(&heading("Minions"));
    let Ok(result) = calc::minions::evaluate(model, calc::minions::MinionOptions::default()) else {
        b.append(&note(
            "This workspace does not have a supported minion setup yet.",
        ));
        return scrolled(&b);
    };
    b.append(&note("Baseline: no recent player hit or assumed Presence bonus. These are modeled actions, not whole-roster or boss DPS."));
    if !result.basic_actions.is_empty() {
        b.append(&section("Basic actions"));
    }
    for a in &result.basic_actions {
        let c = card();
        c.append(&section(&a.name));
        c.append(&label(&format!(
            "{} · Level {} · {} selected",
            a.action, a.effective_level, a.count
        )));
        let headline = section(&format!("{:.2} modeled DPS / minion", a.dps_per_minion));
        headline.add_css_class("plan-ice");
        c.append(&headline);
        c.append(&label(&format!(
            "{} · {:.2} {}/s",
            hit_text(&a.hit),
            a.action_rate,
            if a.attack { "attacks" } else { "casts" }
        )));
        c.append(&source_list(&a.sources));
        b.append(&c);
    }
    if let Some(reason) = result.magus_unavailable {
        b.append(&section("Demon Magus"));
        b.append(&note(reason));
    }
    if let Some(m) = &result.magus {
        b.append(&section("Demon Magus"));
        b.append(&note(&format!("Level {} · {} distinct spells · {:.0}% more damage from socketed spell types. No repeat cadence or sustained DPS is inferred.",m.effective_level,m.distinct_spells,m.more_per_roster_percent)));
        b.append(&source_list(&m.sources));
        for spell in &m.spells {
            let c = card();
            c.append(&section(&spell.name));
            c.append(&label(&format!(
                "Level {}{}",
                spell.effective_level,
                spell
                    .mana_per_cast
                    .map(|v| format!(" · {:.0} Mana per cast", v))
                    .unwrap_or_default()
            )));
            for part in &spell.parts {
                c.append(&label(&format!("{}: {}", part.name, hit_text(&part.hit))));
            }
            c.append(&source_list(&spell.sources));
            b.append(&c);
        }
    }
    scrolled(&b)
}
