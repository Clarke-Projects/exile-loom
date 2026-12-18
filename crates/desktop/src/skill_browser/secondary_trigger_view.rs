use super::{card, minor, title};
use calc::secondary_trigger::{ARCANE_PARRY, TriggerObservation, observed_hit};
use gtk::prelude::*;
use gtk4 as gtk;

pub(crate) fn append(
    panel: &gtk::Box,
    gem: &str,
    rank: Option<u64>,
    catalog_root: &std::path::Path,
) {
    if gem != ARCANE_PARRY {
        return;
    }
    let body = card("skill-browser-calc");
    body.set_widget_name("secondary-trigger-scenario");
    body.append(&title("Arcane Wave · observed trigger"));
    let Some((rank, detail)) =
        rank.zip(builds::drafts::Catalog::new(catalog_root).skill_detail(gem))
    else {
        body.append(&minor(
            "Exact gem rank or active catalog evidence unavailable.",
        ));
        panel.append(&body);
        return;
    };
    let observed = gtk::CheckButton::with_label(
        "Successful Parry while Arcane Parry was active and fully imbued",
    );
    observed.set_widget_name("secondary-trigger-confirmed");
    body.append(&observed);
    let status = minor("Trigger not confirmed. No active hit is calculated.");
    status.set_widget_name("secondary-trigger-result");
    body.append(&status);
    observed.connect_toggled(move |checked| {
        let condition = if checked.is_active() {
            TriggerObservation::SuccessfulFullyImbuedParry
        } else {
            TriggerObservation::NotObserved
        };
        let report = observed_hit(ARCANE_PARRY, &detail, rank, condition);
        match report.as_ref().and_then(|r| r.parts.first()) {
            Some(part) => status.set_text(&format!(
                "{:.0}–{:.0} base Physical damage / triggered hit · recorded rank {rank}\nOnly the listed base range; no full hit, DPS, or trigger frequency is inferred.",
                part.minimum, part.maximum
            )),
            None if checked.is_active() => status.set_text("This exact owner, secondary action and rank could not be verified."),
            None => status.set_text("Trigger not confirmed. No active hit is calculated."),
        }
    });
    panel.append(&body);
}

#[cfg(test)]
#[test]
#[ignore = "requires a local GTK display"]
fn native_secondary_trigger_has_no_hit_until_confirmed_and_clears_on_reset() {
    gtk::init().unwrap();
    let panel = gtk::Box::new(gtk::Orientation::Vertical, 0);
    append(&panel, ARCANE_PARRY, Some(20), &catalog::default_release());
    let card = panel.first_child().unwrap().downcast::<gtk::Box>().unwrap();
    let check = card
        .first_child()
        .unwrap()
        .next_sibling()
        .unwrap()
        .downcast::<gtk::CheckButton>()
        .unwrap();
    let result = card.last_child().unwrap().downcast::<gtk::Label>().unwrap();
    assert!(result.text().contains("No active hit"));
    assert!(!result.text().contains("94"));
    check.set_active(true);
    assert!(
        result
            .text()
            .contains("94–141 base Physical damage / triggered hit")
    );
    assert!(
        result
            .text()
            .contains("no full hit, DPS, or trigger frequency")
    );
    check.set_active(false);
    assert!(result.text().contains("No active hit"));
    assert!(!result.text().contains("141"));
}
