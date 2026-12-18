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
    if !minion_commands::known(gem) {
        return;
    }
    let body = card("skill-browser-calc");
    body.set_widget_name("minion-command-base");
    body.append(&title("Minion command · Gas Arrow"));
    let projected = rank.and_then(|rank| {
        let detail = builds::drafts::Catalog::new(catalog_root).skill_detail(gem)?;
        minion_commands::base_impact(gem, &detail, rank)
    });
    let Some(report) = projected else {
        body.append(&minor(
            "Record a legal rank to show the verified command impact.",
        ));
        panel.append(&body);
        return;
    };
    let part = &report.hit.parts[0];
    body.append(&minor(&format!(
        "{:.1}–{:.1} base Physical damage if one arrow lands · recorded rank {}",
        part.minimum, part.maximum, report.hit.effective_level
    )));
    body.append(&minor(&format!(
        "Player command: {:.0} base Mana before links. Separate from the Sniper’s basic attack; no cloud damage, crit, repeats, or DPS assumed.",
        report.command_base_mana
    )));
    let sources = gtk::Expander::new(Some("Command calculation sources"));
    let rows = gtk::Box::new(gtk::Orientation::Vertical, 4);
    for source in report.hit.sources {
        rows.append(&minor(&source));
    }
    sources.set_child(Some(&rows));
    body.append(&sources);
    panel.append(&body);
}
