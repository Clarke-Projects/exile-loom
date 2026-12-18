use super::{card, minor, title};
use calc::heralds::{self, Observation, ResultStage, Stage};
use gtk::prelude::*;
use gtk4 as gtk;

pub(crate) fn append(panel: &gtk::Box, gem: &str, rank: Option<u64>, release: &std::path::Path) {
    if !heralds::supported(gem) {
        return;
    }
    let body = card("skill-browser-calc");
    body.set_widget_name("herald-scenario");
    body.append(&title("Herald · observed event"));
    let Some((rank, stage)) = rank.and_then(|rank| {
        let detail = builds::drafts::Catalog::new(release).skill_detail(gem)?;
        Some((rank, heralds::record(gem, &detail, rank)?))
    }) else {
        body.append(&minor(
            "Exact recorded rank or active catalog evidence unavailable.",
        ));
        panel.append(&body);
        return;
    };
    body.append(&minor(&format!(
        "Recorded gem rank {rank} · zero-quality reference. This scenario does not alter damage totals, global modifiers, or reservations."
    )));
    let (condition, first, second) = match stage {
        Stage::Ash { .. } => (
            "While active, my non-Herald attack killed the enemy",
            Some("Observed overkill damage"),
            Some("Slain enemy’s maximum Life"),
        ),
        Stage::Blood {
            bleed_magnitude_pct,
            ..
        } => {
            body.append(&minor(&format!("While active: {bleed_magnitude_pct}% increased magnitude of Bleeding you inflict (not applied to the build sheet here).")));
            (
                "While active, I killed an enemy with Blood Loss",
                Some("Observed accumulated Blood Loss"),
                None,
            )
        }
        Stage::Ice { .. } => (
            "While active, I shattered an enemy with a non-Herald attack hit",
            None,
            None,
        ),
        Stage::Plague { .. } => (
            "While active, I killed an enemy with existing Poison",
            None,
            None,
        ),
        Stage::Thunder { attacks, .. } => {
            body.append(&minor(&format!("Eligible kills can empower the next {attacks} attack hits at this rank. This is a limit, not a rate.")));
            (
                "While active, one subsequent attack hit used an available bolt from my non-Herald attack kill of a Shocked enemy",
                None,
                None,
            )
        }
    };
    let confirmed = gtk::CheckButton::new();
    let label = minor(condition);
    confirmed.set_child(Some(&label));
    confirmed.set_widget_name("herald-observation-confirmed");
    body.append(&confirmed);
    let entry = |caption: Option<&str>| {
        caption.map(|caption| {
            body.append(&minor(caption));
            let input = gtk::Entry::new();
            input.set_input_purpose(gtk::InputPurpose::Number);
            body.append(&input);
            input
        })
    };
    let fields = (entry(first), entry(second));
    let out = minor("Event not confirmed. No active effect is calculated.");
    out.set_widget_name("herald-scenario-result");
    body.append(&out);
    let update = std::rc::Rc::new({
        let out = out.downgrade();
        let confirmed = confirmed.downgrade();
        let first = fields.0.as_ref().map(gtk::Entry::downgrade);
        let second = fields.1.as_ref().map(gtk::Entry::downgrade);
        move || {
            let Some((out, confirmed)) = out.upgrade().zip(confirmed.upgrade()) else {
                return;
            };
            let parse = |entry: &Option<gtk::glib::WeakRef<gtk::Entry>>| -> Option<f64> {
                entry.as_ref()?.upgrade()?.text().trim().parse().ok()
            };
            let event = match stage {
                Stage::Ash { .. } => {
                    parse(&first)
                        .zip(parse(&second))
                        .map(|(excess, enemy_max_life)| Observation::Overkill {
                            excess,
                            enemy_max_life,
                        })
                }
                Stage::Blood { .. } => {
                    parse(&first).map(|accumulated| Observation::BloodLoss { accumulated })
                }
                Stage::Ice { .. } => Some(Observation::Shatter),
                Stage::Plague { .. } => Some(Observation::PoisonedKill),
                Stage::Thunder { .. } => Some(Observation::ChargedAttack),
            };
            out.set_text(&if !confirmed.is_active() {
                "Event not confirmed. No active effect is calculated.".into()
            } else if let Some(result) = event.and_then(|event| heralds::observed(stage, event)) {
                describe(result)
            } else if matches!(stage, Stage::Ash { .. }) {
                "Enter both observed numbers. Overkill must be at least 20% of the slain enemy’s maximum Life.".into()
            } else {
                "Enter verified accumulated Blood Loss greater than zero.".into()
            });
        }
    });
    {
        let update = update.clone();
        confirmed.connect_toggled(move |_| update());
    }
    for field in [fields.0, fields.1].into_iter().flatten() {
        let update = update.clone();
        field.connect_changed(move |_| update());
    }
    panel.append(&body);
}

fn describe(result: ResultStage) -> String {
    match result {
        ResultStage::WeaponAttack {
            effectiveness_pct,
            stage,
        } => {
            let (action, element) = if matches!(stage, Stage::Ice { .. }) {
                ("Explosion", "Cold")
            } else {
                ("Bolt", "Lightning")
            };
            format!(
                "{action}: {effectiveness_pct}% attack damage effectiveness; 100% of Physical damage converted to {element}. No active weapon/hand subtotal or DPS is inferred."
            )
        }
        ResultStage::IgniteFireBasis(amount) => format!(
            "{amount:.2} unscalable Fire damage used as the basis for Ignite, not a hit or Ignite DPS."
        ),
        ResultStage::BloodExplosion {
            physical: [low, high],
            unscalable_physical,
        } => format!(
            "{low}–{high} base Physical damage, plus {unscalable_physical:.2} unscalable Physical damage from observed Blood Loss. No full hit or DPS is inferred."
        ),
        ResultStage::PoisonSpread {
            radius_decimetres,
            hinder_pct,
        } => format!(
            "Spreads existing Poison within {:.1} metres; {hinder_pct}% chance to Hinder on spread. No new Poison damage or extra targets inferred.",
            f64::from(radius_decimetres) / 10.
        ),
    }
}

#[cfg(test)]
#[test]
#[ignore = "requires a local GTK display"]
fn native_herald_observation_requires_active_confirmation() {
    gtk::init().unwrap();
    let panel = gtk::Box::new(gtk::Orientation::Vertical, 0);
    append(
        &panel,
        "Metadata/Items/Gems/SkillGemHeraldOfIce",
        Some(20),
        &catalog::default_release(),
    );
    let body = panel.first_child().unwrap().downcast::<gtk::Box>().unwrap();
    let check = body
        .first_child()
        .unwrap()
        .next_sibling()
        .unwrap()
        .next_sibling()
        .unwrap()
        .downcast::<gtk::CheckButton>()
        .unwrap();
    let out = body.last_child().unwrap().downcast::<gtk::Label>().unwrap();
    assert!(out.text().contains("No active effect"));
    check.set_active(true);
    assert!(out.text().contains("286% attack damage effectiveness"));
    assert!(out.text().contains("converted to Cold"));
    check.set_active(false);
    assert!(out.text().contains("No active effect"));
}
