use super::*;
use calc::remnant_evidence as evidence;

pub(crate) fn append<'a>(
    out: &gtk::Box,
    gem: &str,
    rank: Option<u64>,
    linked_supports: impl IntoIterator<Item = &'a str>,
) {
    let active = evidence::active_actions()
        .iter()
        .filter(|action| action.gem_id == gem)
        .collect::<Vec<_>>();
    let linked_supports = linked_supports.into_iter().collect::<Vec<_>>();
    let supports = evidence::support_actions()
        .iter()
        .filter(|action| linked_supports.contains(&action.gem_id.as_str()))
        .collect::<Vec<_>>();
    if active.is_empty() && supports.is_empty() {
        return;
    }
    let section = gtk::Expander::new(Some("Remnant generation and pickup"));
    section.set_widget_name("skill-remnant-evidence");
    let rows = vertical(4);
    rows.append(&minor("Pinned game data 1.0.0.4. Conditions are listed, not assumed met. No pickups, uptime, or effects on Character Stats are calculated."));
    for action in &active {
        rows.append(&style(
            &format!("{} · {}", action.name, action.action_id),
            "kicker",
        ));
        if action
            .types
            .iter()
            .any(|tag| tag == "RemnantCannotBeShared")
        {
            rows.append(&minor("This action’s remnants cannot be shared."));
        }
        for line in action.always.iter().filter(|line| !line.is_empty()) {
            rows.append(&minor(line));
        }
        if let Some((rank, sets)) = rank.and_then(|rank| {
            action
                .ranked_matching_stat_sets
                .get(&rank)
                .map(|sets| (rank, sets))
        }) {
            rows.append(&minor(&format!("Exact catalog rank {rank}")));
            for set in sets {
                rows.append(&style(&set.set, "kicker"));
                for line in &set.lines {
                    rows.append(&minor(line));
                }
            }
        } else if !action.ranked_matching_stat_sets.is_empty() {
            rows.append(&minor(
                "Exact rank evidence unavailable. Ranked effects are not shown.",
            ));
        }
    }
    for support in supports {
        rows.append(&style(
            &format!("{} · {} · static support", support.name, support.action_id),
            "kicker",
        ));
        for line in &support.always {
            rows.append(&minor(line));
        }
        if support
            .support_rules
            .excluded_types
            .iter()
            .any(|tag| tag == "RemnantCannotBeShared")
        {
            rows.append(&minor(
                "Requires a remnant-generating action whose remnants can be shared.",
            ));
            let mut found = false;
            for action in &active {
                if action
                    .types
                    .iter()
                    .any(|tag| support.support_rules.allowed_types.contains(tag))
                {
                    found = true;
                    let excluded = action
                        .types
                        .iter()
                        .any(|tag| support.support_rules.excluded_types.contains(tag));
                    rows.append(&minor(&format!(
                        "{} · {}. Ally presence is not verified.",
                        action.action_id,
                        if excluded {
                            "excluded by sharing rule"
                        } else {
                            "passes the source remnant-sharing rule"
                        }
                    )));
                }
            }
            if !found {
                rows.append(&minor("No matching remnant generator verified for this skill. Support effects are not applied."));
            }
        }
    }
    section.set_child(Some(&rows));
    out.append(&section);
}
