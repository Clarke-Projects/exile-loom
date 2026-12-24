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

/// Shared selected-build roster, using the same actor calculations and
/// explicit counts as Skill Gems and MCP. No historical curve is used for
/// an activated current source snapshot.
pub(crate) type SharedMinionCompute = std::rc::Rc<
    dyn Fn(calc::minions::MinionOptions) -> Result<Vec<calc::damage::SkillReport>, String>,
>;

pub(crate) fn shared_page(
    rage_cap: Option<u16>,
    ice_available: bool,
    compute: SharedMinionCompute,
    register: impl FnOnce(&std::rc::Rc<dyn Fn()>),
) -> gtk::Notebook {
    use std::rc::Rc;
    let body = content();
    body.append(&heading("Minions"));
    body.append(&note("Shared selected-build minion calculations. Only verified actions with explicit selected counts enter the roster DPS subtotal."));
    let choices = vertical(3);
    let recent = gtk::CheckButton::with_label("Player has hit recently");
    let presence = gtk::CheckButton::with_label("Minions are in your Presence");
    choices.append(&recent);
    choices.append(&presence);
    let (damaging_row, damaging) = crate::skill_browser::recent_damaging_skills_picker();
    choices.append(&damaging_row);
    let (rage_row, rage) = crate::skill_browser::minion_base_rage_picker(rage_cap);
    choices.append(&rage_row);
    let (ice_row, ice_hit) = crate::skill_browser::ice_armour_hit_picker(ice_available);
    choices.append(&ice_row);
    let (ally_row, ally, eligible) = crate::skill_browser::command_ally_picker();
    choices.append(&ally_row);
    body.append(&choices);
    let report = vertical(8);
    body.append(&report);
    let refresh: Rc<dyn Fn()> = {
        let (report, recent, presence, damaging) = (
            report.downgrade(),
            recent.downgrade(),
            presence.downgrade(),
            damaging.downgrade(),
        );
        let weak_ally = ally.clone().map(|w| w.downgrade());
        let weak_eligible = eligible.downgrade();
        let weak_rage = rage.downgrade();
        let weak_ice = ice_hit.downgrade();
        Rc::new(move || {
            let (Some(b), Some(recent), Some(presence), Some(damaging)) = (
                report.upgrade(),
                recent.upgrade(),
                presence.upgrade(),
                damaging.upgrade(),
            ) else {
                return;
            };
            if !b.is_mapped() {
                return;
            }
            while let Some(w) = b.first_child() {
                b.remove(&w);
            }
            let [Some(max), Some(cur), Some(q)] = weak_ally.clone().map(|w| w.upgrade()) else {
                return;
            };
            let (Some(eligible), Some(rage), Some(ice)) = (
                weak_eligible.upgrade(),
                weak_rage.upgrade(),
                weak_ice.upgrade(),
            ) else {
                return;
            };
            let options = calc::minions::MinionOptions {
                recent_player_hit: recent.is_active(),
                minions_in_presence: presence.is_active(),
                recent_damaging_skills: u16::try_from(damaging.value_as_int()).ok(),
                command_ally: crate::skill_browser::read_command_ally(
                    &[max, cur, q],
                    eligible.is_active(),
                ),
                minion_base_rage: u16::try_from(rage.value_as_int()).ok(),
                ice_armour_recipient_hit: (ice.value() >= 0.).then(|| ice.value()),
                character_attributes: None,
            };
            let reports = match compute(options) {
                Ok(r) => r,
                Err(e) => {
                    b.append(&note(&format!("Minion calculations unavailable: {e}")));
                    return;
                }
            };
            let minions = reports
                .iter()
                .filter(|r| r.actor == calc::damage::Actor::Minion)
                .collect::<Vec<_>>();
            if minions.is_empty() {
                b.append(&note(
                    "No verified selected minion action is available for this build.",
                ));
            }
            let totals = minions
                .iter()
                .filter_map(|r| r.minion_roster_dps())
                .collect::<Vec<_>>();
            if !totals.is_empty() {
                let dps = totals.iter().map(|t| t.total).sum::<f64>();
                let count = totals.iter().map(|t| t.count).sum::<u64>();
                let summary = section(&format!(
                    "{} known basic-action DPS · {count} minions",
                    crate::build_view::number(dps)
                ));
                summary.set_widget_name("minions-known-roster-dps");
                b.append(&summary);
            }
            for r in minions {
                let c = card();
                c.append(&section(&r.name));
                c.append(&label(&format!(
                    "Effective skill level {} · {}",
                    r.effective_level,
                    if r.parts.is_empty() && r.minion_command.is_some() {
                        "separate command; no additional roster count".into()
                    } else {
                        r.count.map_or_else(
                            || "count not recorded".into(),
                            |n| format!("{n} selected"),
                        )
                    }
                )));
                for p in &r.parts {
                    c.append(&label(&format!(
                        "{} · {:.0}–{:.0} damage per hit",
                        p.name, p.minimum, p.maximum
                    )));
                    if let Some(rate) = p.rate {
                        c.append(&note(&format!("{rate:.2} actions/s")));
                    }
                    if let Some(dps) = p
                        .dps
                        .filter(|_| p.dps_kind == Some(calc::damage::DpsKind::PerMinionAction))
                    {
                        let headline = section(&format!("{dps:.2} modeled DPS / minion"));
                        headline.add_css_class("plan-ice");
                        c.append(&headline);
                    }
                    if let Some(n) = &p.note {
                        c.append(&note(n));
                    }
                }
                if let Some(total) = r.minion_roster_dps() {
                    let line = label(&format!(
                        "{} modeled basic-action DPS · {} minions",
                        crate::build_view::number(total.total),
                        total.count
                    ));
                    line.set_widget_name("minions-roster-dps");
                    c.append(&line);
                }
                if let Some(command) = &r.minion_command {
                    c.append(
                        &crate::skill_browser::minion_command_view::current_command_body(command),
                    );
                }
                if let Some(defence) = &r.minion_defences {
                    c.append(&defences(defence));
                }
                c.append(&source_list(&r.sources));
                b.append(&c);
            }
            b.append(&note("Unverified actions, commands, defenses and encounter uptime are not included in this damage subtotal."));
        })
    };
    register(&refresh);
    report.connect_map({
        let update = refresh.clone();
        move |_| update()
    });
    recent.connect_toggled({
        let update = refresh.clone();
        move |_| update()
    });
    presence.connect_toggled({
        let update = refresh.clone();
        move |_| update()
    });
    damaging.connect_value_changed({
        let refresh = refresh.clone();
        move |_| refresh()
    });
    rage.connect_value_changed({
        let refresh = refresh.clone();
        move |_| refresh()
    });
    ice_hit.connect_value_changed({
        let refresh = refresh.clone();
        move |_| refresh()
    });
    for input in ally {
        let refresh = refresh.clone();
        input.connect_value_changed(move |_| refresh());
    }
    eligible.connect_toggled({
        let refresh = refresh.clone();
        move |_| refresh()
    });
    let notebook = gtk::Notebook::new();
    notebook.append_page(&scrolled(&body), Some(&gtk::Label::new(Some("Roster"))));
    let spectres = vertical(0);
    notebook.append_page(&spectres, Some(&gtk::Label::new(Some("Spectre catalog"))));
    notebook.connect_switch_page(move |_, _, index| {
        if index == 1 && spectres.first_child().is_none() {
            spectres.append(&crate::spectre_view::page());
        }
        if index == 0 {
            refresh();
        }
    });
    notebook
}

pub fn page_for_source(model: &Value, release: &std::path::Path) -> gtk::Notebook {
    if release
        .file_name()
        .and_then(|n| n.to_str())
        .is_some_and(|n| n.starts_with("poe2-") && n.contains("-native-source-"))
    {
        let model = model.clone();
        let release = release.to_owned();
        shared_page(
            app_core::skills::source_minion_rage_cap(&release),
            app_core::skills::source_ice_armour_available(&release),
            std::rc::Rc::new(move |options| {
                Ok(app_core::skills::evaluate_snapshot_groups(
                    &model, &release, options,
                ))
            }),
            |_| {},
        )
    } else {
        page(model)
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
                        recent_damaging_skills: None,
                        command_ally: None,
                        minion_base_rage: None,
                        ice_armour_recipient_hit: None,
                        character_attributes: None,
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
    #[ignore = "requires a local GTK display and optional independently verified current release"]
    fn native_draft_shared_minion_roster_uses_same_saved_build() {
        use std::rc::Rc;
        gtk::init().unwrap();
        let release = std::env::var_os("EXILE_QA_SOURCE_RELEASE")
            .map(std::path::PathBuf::from)
            .unwrap_or_else(catalog::default_release);
        catalog::verify_rule_catalog(&release).unwrap();
        let store = Rc::new(builds::Store::memory().unwrap());
        let build = store
            .create("Shared minion roster test", "Witch", "Infernalist", false)
            .unwrap();
        let mut draft = builds::drafts::Workspace::default();
        let catalog = builds::drafts::Catalog::new(&release);
        let id = "Metadata/Items/Gems/SkillGemSkeletalBrute";
        draft.level = Some(90);
        draft.place_skill(0, id, &catalog).unwrap();
        draft.set_planned_gem_level(0, Some(20), &catalog).unwrap();
        draft.record_reservation(1, id, Some(3), &catalog).unwrap();
        store.save_workspace(build.id, 0, &draft, &release).unwrap();
        let expected = app_core::skills::evaluate_workspace_groups(
            &draft,
            &release,
            "Witch",
            "Infernalist",
            None,
        )
        .unwrap();
        let total = expected
            .iter()
            .find(|r| r.group_id == id)
            .unwrap()
            .minion_roster_dps()
            .unwrap();
        let ctrl =
            crate::workspace_view::Controller::open(&build, &release, store, Rc::new(|_| {}))
                .unwrap();
        let notebook = crate::workspace_view::minions(ctrl.clone());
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
        settle();
        let headline = widgets(&notebook)
            .into_iter()
            .find(|w| w.widget_name() == "minions-known-roster-dps")
            .unwrap()
            .downcast::<gtk::Label>()
            .unwrap();
        assert_eq!(
            headline.text(),
            format!(
                "{} known basic-action DPS · 3 minions",
                crate::build_view::number(total.total)
            )
        );
        if let Some(defence) = expected
            .iter()
            .find(|r| r.group_id == id)
            .unwrap()
            .minion_defences
            .as_ref()
        {
            let life = format!("Maximum Life: {}", value(defence.max_life, 0));
            assert!(
                widgets(&notebook)
                    .into_iter()
                    .filter_map(|w| w.downcast::<gtk::Label>().ok())
                    .any(|l| l.text().contains(&life)),
                "{life}"
            );
        }
        if catalog
            .skill_detail(id)
            .unwrap()
            .get("sourceMinionActors")
            .is_some()
        {
            assert_eq!(
                expected
                    .iter()
                    .find(|r| r.group_id == id)
                    .unwrap()
                    .minion_defences
                    .as_ref()
                    .unwrap()
                    .max_life,
                Some(2988.)
            );
        }
        if catalog
            .skill_detail(id)
            .unwrap()
            .get("sourceMinionCommands")
            .is_some()
        {
            assert!(
                widgets(&notebook)
                    .into_iter()
                    .any(|w| w.widget_name() == "minion-command-current")
            );
            assert!(
                widgets(&notebook)
                    .into_iter()
                    .filter_map(|w| w.downcast::<gtk::Label>().ok())
                    .any(|l| l
                        .text()
                        .contains("326.0–489.0 base cold damage per Freeze-consuming explosion"))
            );
        }
        ctrl.edit(|w, c| w.record_reservation(1, id, Some(2), c))
            .unwrap();
        settle();
        let changed = widgets(&notebook)
            .into_iter()
            .find(|w| w.widget_name() == "minions-known-roster-dps")
            .unwrap()
            .downcast::<gtk::Label>()
            .unwrap();
        assert!(changed.text().contains("2 minions"), "{}", changed.text());
        window.close();
        println!(
            "Actual draft minion roster matches shared saved-build damage; live count refresh verified."
        );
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
