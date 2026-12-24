use super::{card, minor, title};
use calc::minion_commands;
use gtk::prelude::*;
use gtk4 as gtk;

/// Base reference only; never shown as an active or repeating hit.
pub(crate) fn append(
    panel: &gtk::Box,
    gem: &str,
    rank: Option<u64>,
    catalog_root: &std::path::Path,
) {
    let detail = builds::drafts::Catalog::new(catalog_root).skill_detail(gem);
    if let Some(current) = rank.and_then(|r| minion_commands::current_command(detail.as_ref()?, r))
    {
        panel.append(&current_command_body(&current));
        return;
    }
    let Some(name) = minion_commands::display_name(gem) else {
        return;
    };
    let body = card("skill-browser-calc");
    body.set_widget_name("minion-command-base");
    body.append(&title(&format!("Minion command · {name}")));
    let projected = rank.and_then(|rank| minion_commands::base_impact(gem, detail.as_ref()?, rank));
    let Some(report) = projected else {
        body.append(&minor(
            if detail
                .as_ref()
                .is_some_and(|d| d.get("sourceRequirements").is_some())
            {
                "This command's impact is not yet verified for the selected game version."
            } else {
                "Record a legal rank to show the verified command impact."
            },
        ));
        panel.append(&body);
        return;
    };
    let part = &report.hit.parts[0];
    let damage = part.typed_damage[0].kind.label();
    body.append(&minor(&format!(
        "{:.1}–{:.1} base {damage} damage {} · recorded base rank {}",
        part.minimum, part.maximum, report.condition, report.hit.effective_level
    )));
    body.append(&minor(&format!(
        "Player command: {} base Mana before links · {:.2} s listed cast time.",
        report.command_base_mana,
        report.command_action_ms / 1000.
    )));
    if let (Some(ms), Some(cooldown), Some(uses)) = (
        report.child_action_ms,
        report.child_cooldown_ms,
        report.child_stored_uses,
    ) {
        body.append(&minor(&format!(
            "Minion action: {:.2} s listed action time · {:.2} s base cooldown · {uses} stored use.",
            ms / 1000., cooldown / 1000.
        )));
    }
    if let Some(note) = &part.note {
        body.append(&minor(note));
    }
    body.append(&minor(
        "Separate from the minion’s basic attack; this reference is not included in basic attack DPS.",
    ));
    let sources = gtk::Expander::new(Some("Command calculation sources"));
    let rows = gtk::Box::new(gtk::Orientation::Vertical, 4);
    for source in report.hit.sources {
        rows.append(&minor(&source));
    }
    sources.set_child(Some(&rows));
    body.append(&sources);
    panel.append(&body);
}

pub(crate) fn current_command_body(report: &calc::minion_commands::CurrentCommand) -> gtk::Box {
    let b = card("skill-browser-calc");
    b.set_widget_name("minion-command-current");
    b.append(&title(&format!("Minion command · {}", report.name)));
    let rank = minor(&format!("Command rank {}", report.effective_rank));
    rank.set_widget_name("minion-command-effective-rank");
    b.append(&rank);
    if let Some(actor_rank) = report.actor_effective_rank {
        b.append(&minor(&format!(
            "Owning minion effective rank {actor_rank}"
        )));
    }
    b.append(&minor(&format!(
        "Player command: {} · {:.2} s listed cast time.",
        match (
            report.base_mana,
            report.base_mana_per_minute,
            report.mana_after_links
        ) {
            (Some(base), _, Some(linked)) => format!(
                "{base:.0} base Mana → {linked:.0} with verified links (before character modifiers)"
            ),
            (Some(base), _, None) => format!("{base:.0} base Mana before links"),
            (None, Some(rate), _) => format!(
                "{rate:.0} base Mana/min ({:.2}/s) before linked/character modifiers",
                rate / 60.
            ),
            _ => "Mana not recorded".into(),
        },
        report.command_action_ms / 1000.
    )));
    b.append(&minor(&format!(
        "Minion action: {} · {} · {}.",
        report.child_action_ms.map_or_else(
            || "Animation-dependent duration (rate unavailable)".into(),
            |ms| format!("{:.2} s listed action time", ms / 1000.)
        ),
        report.child_cooldown_ms.map_or_else(
            || "Cooldown not recorded".into(),
            |v| format!("{:.2} s base cooldown", v / 1000.)
        ),
        report.child_stored_uses.map_or_else(
            || "Stored uses not recorded".into(),
            |v| format!("{v} stored use(s)")
        )
    )));
    if !report.description.is_empty() {
        let mut clean = String::new();
        let mut tail = report.description.as_str();
        while let Some((head, rest)) = tail.split_once('[') {
            clean.push_str(head);
            let Some((link, next)) = rest.split_once(']') else {
                clean.push('[');
                tail = rest;
                break;
            };
            clean.push_str(link.rsplit('|').next().unwrap_or(link));
            tail = next;
        }
        clean.push_str(tail);
        b.append(&minor(&clean));
    }
    for note in &report.actor_effects {
        b.append(&minor(note));
    }
    if let Some(c) = &report.weapon_context {
        if let (Some(t), Some(pct), Some(q)) = (
            c.ally_life_threshold,
            c.extra_fire_percent_of_ally_max_life,
            c.extra_fire_percent_per_quality_point,
        ) {
            b.append(&minor(&format!("Eligible living ally: {t:.0} current Life or less. Extra Fire damage: {pct:.0}% of maximum Life, +{q:.1} percentage points per gem quality (integer stat).")));
            match (c.eligible_ally,c.extra_fire_from_ally) {
                (Some(true),Some(extra))=>b.append(&minor(&format!("Explicit eligible ally: +{extra:.1} base Fire damage before scoped modifiers."))),
                (Some(false),_)=>b.append(&minor("Selected ally is not eligible or exceeds the Life threshold; no conditional hit calculated.")),
                _=>b.append(&minor("No eligible ally selected. The weapon-only reference excludes ally Life damage.")),
            }
        }
        if let (Some(n), Some(ms)) = (c.listed_volleys, c.listed_volley_interval_ms) {
            b.append(&minor(&format!("{n:.0} listed volleys · {:.2} s interval. No assumed overlap or repeated hit rate.",ms/1000.)));
        }
        if let (Some(n), Some(ms), Some(duration)) = (
            c.ravens_expended,
            c.listed_tick_interval_ms,
            c.listed_duration_ms,
        ) {
            b.append(&minor(&format!("{n:.0} Ravens expended · {:.2} s listed tick · {:.2} s duration. No assumed target overlap.",ms/1000.,duration/1000.)));
        }
    }
    for p in &report.parts {
        b.append(&minor(&format!(
            "{} · {:.1}–{:.1} base {} damage{}",
            p.name,
            p.hit_range[0],
            p.hit_range[1],
            p.element,
            if p.requires_freeze {
                " per Freeze-consuming explosion"
            } else {
                " per landed component"
            }
        )));
        for (element, range) in &p.typed_base {
            b.append(&minor(&format!(
                "{element}: {:.1}–{:.1} base damage",
                range[0], range[1]
            )));
        }
        if let Some(h) = &p.scoped_hit {
            b.append(&minor(&format!(
                "Scoped modifiers: {:.1}–{:.1} damage per component",
                h.hit_range[0], h.hit_range[1]
            )));
            if let (Some(avg), Some(chance), Some(bonus)) =
                (h.crit_weighted_average, h.crit_chance, h.crit_bonus)
            {
                b.append(&minor(&format!(
                    "Crit-weighted mean {:.1} · {:.1}% crit chance · +{:.1}% crit bonus",
                    avg, chance, bonus
                )));
            } else if let Some(chance) = h.crit_chance {
                b.append(&minor(&format!(
                    "{chance:.1}% calculated crit chance · bonus not verified"
                )));
            }
            let sources = gtk::Expander::new(Some("Command calculation sources"));
            let details = gtk::Box::new(gtk::Orientation::Vertical, 4);
            for (element, range) in &h.damage_types {
                details.append(&minor(&format!(
                    "{element}: {:.1}–{:.1}",
                    range[0], range[1]
                )));
            }
            details.append(&minor(
                "Selected actor inputs; effects outside this command's scope are excluded.",
            ));
            for source in &h.sources {
                details.append(&minor(source));
            }
            sources.set_child(Some(&details));
            b.append(&sources);
            if !h.unevaluated_supports.is_empty() {
                b.append(&minor(&format!(
                    "Command effects not evaluated: {}",
                    h.unevaluated_supports.join(", ")
                )));
            }
        }
    }
    b.append(&minor("Current official actor/action source. Scoped damage includes verified minion ownership/effects; flat added damage, unknown action-specific modifiers, automatic rotation, overlap, target uptime and command DPS are not inferred."));
    b
}
