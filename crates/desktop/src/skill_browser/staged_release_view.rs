use super::{card, minor, title};
use calc::staged_release::{self, StageOrigin};
use gtk::prelude::*;
use gtk4 as gtk;

pub(crate) fn append(panel: &gtk::Box, gem: &str, rank: Option<u64>, release: &std::path::Path) {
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
