use super::{card, minor, title};
use calc::staged_release::{self, StageOrigin};
use gtk::prelude::*;
use gtk4 as gtk;

pub(crate) fn append(
    panel: &gtk::Box,
    gem: &str,
    rank: Option<u64>,
    release: &std::path::Path,
    gear: Option<calc::skill_system::GearContext<'_>>,
) {
    if gem == calc::damage::WORLDCUTTER {
        append_weapon(panel, rank, release, gear);
        return;
    }
    let Some(name) = staged_release::name(gem) else {
        return;
    };
    let body = card("skill-browser-calc");
    body.set_widget_name("staged-release-card");
    body.append(&title(&format!("{name} · staged release")));
    let Some(stage) = rank.and_then(|rank| {
        let detail = builds::drafts::Catalog::new(release).skill_detail(gem)?;
        staged_release::reference(gem, &detail, rank)
    }) else {
        body.append(&minor(
            "An exact recorded rank and checked stage data are required.",
        ));
        panel.append(&body);
        return;
    };
    body.append(&minor(&format!(
        "Recorded rank {} · unscaled base {:.2}–{:.2} Fire · {:.0}% base crit (not applied).",
        stage.rank, stage.base[0], stage.base[1], stage.base_crit_percent,
    )));
    body.append(&minor(&format!(
        "{}% more {} damage {}. Listed timing unit {:.3} s, not the whole release cycle.",
        stage.per_stage_more_percent,
        stage.part,
        match stage.origin {
            StageOrigin::IncludesFirst => "per stage, including the first",
            StageOrigin::AfterFirst => "per stage after the first",
        },
        stage.listed_unit_ms / 1000.,
    )));
    let labels = std::iter::once("Choose release stage".to_owned())
        .chain((1..=stage.max_stages).map(|x| format!("Stage {x}")))
        .collect::<Vec<_>>();
    let choices = labels.iter().map(String::as_str).collect::<Vec<_>>();
    let pick = gtk::DropDown::from_strings(&choices);
    pick.set_widget_name("staged-release-selection");
    let result = minor("No release stage selected.");
    result.set_widget_name("staged-release-result");
    pick.connect_selected_notify({
        let weak = result.downgrade();
        move |pick| {
            if let Some(result) = weak.upgrade() {
                let observation = u8::try_from(pick.selected())
                    .ok()
                    .and_then(|n| stage.at_stage(n));
                let value = if let Some(r) = observation {
                    format!(
                        "Stage {} · {:.2}–{:.2} base Fire per one landed {} (×{:.2}).",
                        r.stage, r.damage[0], r.damage[1], stage.part, r.multiplier
                    )
                } else {
                    "No release stage selected.".into()
                };
                result.set_text(&value);
            }
        }
    });
    body.append(&pick);
    body.append(&result);
    body.append(&minor("Base reference only. No crit, build modifiers, projectiles, damage over time or DPS are included."));
    panel.append(&body);
}

fn append_weapon(
    panel: &gtk::Box,
    rank: Option<u64>,
    release: &std::path::Path,
    gear: Option<calc::skill_system::GearContext<'_>>,
) {
    let body = card("skill-browser-calc");
    body.set_widget_name("staged-release-card");
    body.append(&title("Worldcutter · staged release"));
    body.append(&minor("Unenhanced Strike only. Blood-Enhanced and Sand-Enhanced are separate; neither is included."));
    let Some((rank, gear, detail)) = rank.zip(gear).and_then(|(rank, gear)| {
        Some((
            rank,
            gear,
            builds::drafts::Catalog::new(release).skill_detail(calc::damage::WORLDCUTTER)?,
        ))
    }) else {
        body.append(&minor(
            "Requires a recorded rank and checked equipment for this weapon set.",
        ));
        panel.append(&body);
        return;
    };
    let stages = [1, 2, 3].map(|stage| {
        let report = calc::damage::worldcutter_stage(&detail, rank, gear, stage)?;
        let [strike] = report.parts.as_slice() else {
            return Err("Missing checked unenhanced Strike.");
        };
        Ok(format!(
            "Stage {stage} · {:.0}–{:.0} Physical per landed Strike (weapon subtotal).",
            strike.minimum, strike.maximum
        ))
    });
    let pick =
        gtk::DropDown::from_strings(&["Choose release stage", "Stage 1", "Stage 2", "Stage 3"]);
    pick.set_widget_name("staged-release-selection");
    let result = minor("No release stage selected.");
    result.set_widget_name("staged-release-result");
    pick.connect_selected_notify({
        let weak = result.downgrade();
        move |pick| {
            if let Some(result) = weak.upgrade() {
                let value = pick
                    .selected()
                    .checked_sub(1)
                    .and_then(|i| stages.get(i as usize));
                result.set_text(match value {
                    Some(Ok(text)) => text,
                    Some(Err(error)) => error,
                    None => "No release stage selected.",
                });
            }
        }
    });
    body.append(&pick);
    body.append(&result);
    body.append(&minor("Recorded rank and checked local weapon rolls only. No global modifiers, crit, stance effects or release-cycle DPS."));
    panel.append(&body);
}
