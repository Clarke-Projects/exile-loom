use super::*;
use calc::life_recoup::{self, Kind, Recipient, Report, Source};
use std::collections::BTreeSet;
type UiResult<T> = std::result::Result<T, Box<dyn std::error::Error>>;

pub(super) fn snapshot(data: &Value) -> UiResult<Report> {
    app_core::recoup::snapshot(data, &overview_release())
}

fn source_label(source: &Source) -> String {
    match source {
        Source::Passive { node, name, text } => {
            format!("{name} · #{node}: {}", crate::clean_game_text(text))
        }
        Source::Item {
            name,
            slot,
            stat,
            evidence,
            ..
        } => {
            let evidence = match evidence {
                life_recoup::EquipmentEvidence::CheckedOrdinaryRoll => "checked ordinary roll",
                life_recoup::EquipmentEvidence::FixedImplicit => "fixed implicit",
                life_recoup::EquipmentEvidence::CheckedSocket => "checked socket",
                life_recoup::EquipmentEvidence::VerifiedSnapshotStat => "checked snapshot stat",
                life_recoup::EquipmentEvidence::TooltipOnly => "tooltip only",
            };
            format!("{name} · {slot}: {stat} ({evidence})")
        }
    }
}

pub(crate) fn visible_omissions(
    omitted: Vec<calc::passive_coverage::OmittedLine>,
    report: Option<&Report>,
) -> Vec<calc::passive_coverage::OmittedLine> {
    let known = report
        .into_iter()
        .flat_map(|report| &report.sources)
        .filter(|entry| entry.recipient == Recipient::Wearer)
        .filter_map(|entry| match &entry.source {
            Source::Passive { node, text, .. } => {
                Some((node.as_str(), crate::clean_game_text(text)))
            }
            Source::Item { .. } => None,
        })
        .collect::<BTreeSet<_>>();
    omitted
        .into_iter()
        .filter(|row| !known.contains(&(row.id.as_str(), crate::clean_game_text(&row.text))))
        .collect()
}

pub(crate) fn tiles(recoup: Result<&Report, &str>) -> [gtk::Box; 2] {
    let have = |kind| {
        recoup.as_ref().is_ok_and(|report| {
            report
                .sources
                .iter()
                .any(|entry| entry.recipient == Recipient::Wearer && entry.kind == kind)
        })
    };
    let wearer = recoup
        .as_ref()
        .ok()
        .map_or_else(Default::default, |report| report.wearer);
    let general = if have(Kind::GeneralLife) {
        format!("{}%", wearer.general_life_pct)
    } else {
        "—".into()
    };
    let speed = if have(Kind::IncreasedRecoupSpeed) {
        format!("{:+}%", wearer.increased_speed_pct)
    } else {
        "—".into()
    };
    let elemental = if have(Kind::AdditionalElementalLife) {
        format!(
            "{:+}% additional elemental Life recoup",
            wearer.additional_elemental_life_pct
        )
    } else {
        "Elemental Life recoup: —".into()
    };
    let sources = |main| {
        let mut lines = vec!["Known player modifiers only. Minion effects, recovery rate and uptime are not included.".into()];
        match recoup {
            Ok(report) => {
                let mut count = 0;
                for line in report.sources.iter().filter(|entry| {
                    entry.recipient == Recipient::Wearer
                        && (entry.kind == Kind::GeneralLife) == main
                }) {
                    count += 1;
                    let kind = match line.kind {
                        Kind::GeneralLife => "of damage taken recouped as Life",
                        Kind::AdditionalElementalLife => {
                            "additional elemental damage taken recouped as Life"
                        }
                        Kind::IncreasedRecoupSpeed => "increased recoup speed",
                    };
                    lines.push(format!(
                        "+{}% {kind} · {}",
                        line.percent,
                        source_label(&line.source)
                    ));
                }
                if count == 0 {
                    lines.push(
                        "— means no verified contribution in this category, not a confirmed zero."
                            .into(),
                    );
                }
                for row in &report.excluded {
                    let why = match row.reason {
                        life_recoup::Reason::UncheckedUnique => "exact unique roll not verified",
                        life_recoup::Reason::UnverifiedItemRoll => "exact item roll not verified",
                        life_recoup::Reason::UnverifiedOwnershipTransfer => {
                            "recipient not verified for this amulet"
                        }
                        life_recoup::Reason::ConditionalOrUnsupported => {
                            "conditional or separate mechanic; not assumed active"
                        }
                    };
                    lines.push(format!("{} · excluded: {why}", source_label(&row.source)));
                }
            }
            Err(error) => lines.push(format!("Recoup verification unavailable: {error}")),
        }
        lines
    };
    let life = sourced_stat("Life recoup", &general, None, "", &sources(true));
    life.set_widget_name("overview-stat-life-recoup");
    let recovery = sourced_stat(
        "Recoup speed",
        &speed,
        Some(&elemental),
        "",
        &sources(false),
    );
    recovery.set_widget_name("overview-stat-recoup-speed");
    [life, recovery]
}
