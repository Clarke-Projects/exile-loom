//! Editable-build content inside the same responsive Overview as saved plans.
//! It displays only the selected workspace's evidence and verified sheet.
use super::{Controller, draft_character, note, replace, styled, success, target_items, tool};
use crate::{
    build_view::{
        chapter, connect_anchor, gear_panel_portrait, number, sourced_stat, stat_lines, stats_core,
        stats_detail_card, stats_resources,
    },
    heading, label,
    overview_layout::Layout,
    vertical,
};
use builds::Build;
use gtk::prelude::*;
use gtk4 as gtk;
use serde_json::{Value, json};
use std::{cell::RefCell, rc::Rc};

fn identity(build: &Build) -> String {
    if build.ascendancy.is_empty() {
        build.class.clone()
    } else {
        format!("{} · {}", build.class, build.ascendancy)
    }
}
pub(super) fn known_sheet(build: &Build, ctrl: &Controller) -> gtk::Box {
    let workspace = ctrl.snapshot();
    let set = if workspace.weapon_view == 2 {
        "II"
    } else {
        "I"
    };
    let level = workspace
        .level
        .map_or_else(|| "Level not recorded".into(), |n| format!("Level {n}"));
    let b = gear_panel_portrait(
        "Character Stats",
        &format!("Planned gear · Set {set} · {level} · {}", identity(build)),
        crate::passive_view::profile_portrait(ctrl.release(), &build.class, &build.ascendancy),
    );
    b.set_widget_name("overview-character-stats");
    let report = draft_character(build, ctrl, None);
    let r = report.as_ref().ok().map(|(sheet, _)| sheet);
    let budget = report.as_ref().ok().map(|(_, budget)| budget);
    let evidence = r.map(|r| r.sources.as_slice()).unwrap_or_default();
    let base_attributes = ctrl.base_attributes().ok();
    let stat = |name, value: &str, css, mut lines: Vec<String>, fallback: &str| {
        if lines.is_empty() && !fallback.is_empty() {
            lines.push(fallback.to_owned());
        }
        sourced_stat(name, value, None, css, &lines)
    };
    let attributes = [
        ("Strength", "strength", "stat-fire"),
        ("Dexterity", "dexterity", "stat-dex"),
        ("Intelligence", "intelligence", "stat-chaos"),
    ];
    let rows = std::array::from_fn(|i| {
        let (name, key, css) = attributes[i];
        let value = r.map_or("—".into(), |r| r.attributes[i].to_string());
        let mut lines = stat_lines(evidence, &[key, "all attributes", "all_attributes"]);
        if let Some(base) = base_attributes {
            lines.insert(0, format!("{} · {name}: {}", build.class, base[i]));
        }
        let row = stat(
            name,
            &value,
            css,
            lines,
            "No verified subtotal for this build.",
        );
        row.set_widget_name(&format!("overview-stat-{key}"));
        row
    });
    let resistances = [
        ("Fire", "fire", "stat-fire"),
        ("Cold", "cold", "stat-cold"),
        ("Lightning", "lightning", "stat-lightning"),
        ("Chaos", "chaos", "stat-chaos"),
    ];
    let resist =
        std::array::from_fn(|i| {
            let (name, key, css) = resistances[i];
            let mut sources = stat_lines(evidence, &[key, "all elemental"]);
            let value =
                r.map_or("—".into(), |r| {
                    let max = r.max_resistance_contributions[i];
                    sources.insert(0, format!(
                "Recorded contribution before area penalties; {max:+}% to maximum recorded."
            ));
                    format!("{:+}%", r.resistance_contributions[i])
                });
            stat(
                name,
                &value,
                css,
                sources,
                "No verified subtotal for this build.",
            )
        });
    let attrs_detail = vertical(3);
    attrs_detail.append(&label("Verified character subtotals. Resistances are recorded contributions before caps and area penalties."));
    if let Err(e) = &report {
        attrs_detail.append(&label(&format!("Subtotal unavailable: {e}")));
    }
    for line in evidence {
        attrs_detail.append(&label(line));
    }
    b.append(&stats_core(rows, resist, &attrs_detail));

    let int = |x: i64| number(x as f64).trim_end_matches(".00").to_owned();
    let base = |i: usize| {
        r.map_or("—".into(), |r| {
            let [a, z] = r.item_bases[i];
            if a == z {
                int(a)
            } else {
                format!("{}–{}", int(a), int(z))
            }
        })
    };
    let pool = |n: Option<i64>| n.map_or("—".into(), int);
    let defence = |title, value: String, keys: &[&str], fallback| {
        stat(title, &value, "", stat_lines(evidence, keys), fallback)
    };
    let life_mana = if workspace.level.is_none() {
        "Record a level to show a verified subtotal."
    } else {
        "Verified subtotal before unsupported effects."
    };
    let rating = |name, armour: bool| {
        let Some(defences) = r.map(|r| &r.defences) else {
            return stat(
                name,
                "—",
                "",
                Vec::new(),
                "Verified defence subtotal unavailable.",
            );
        };
        match defences {
            Ok(report) => {
                let [low, high] = if armour {
                    report.armour
                } else {
                    report.evasion
                };
                let value = if low == high {
                    int(low)
                } else {
                    format!("{}–{}", int(low), int(high))
                };
                let mut lines = report
                    .sources
                    .iter()
                    .filter(|row| (if armour { row.armour } else { row.evasion }) != [0; 2])
                    .map(|row| format!("{}: {}", row.source, row.modifier))
                    .collect::<Vec<_>>();
                lines.extend(report.notes.iter().cloned());
                if [low, high] == [0, 0] {
                    lines.push(if report.partial {
                        "Zero in the verified subtotal; incomplete effects are not zero.".into()
                    } else {
                        "Verified zero from selected planned input, not a missing value.".into()
                    });
                }
                stat(name, &value, "", lines, "")
            }
            Err(reason) => stat(
                name,
                "—",
                "",
                vec![format!("Verified defence subtotal unavailable: {reason}")],
                "",
            ),
        }
    };
    let shield = r.and_then(|r| r.energy_shield.as_ref().ok());
    let shield_stat = |name, values: Option<[f64; 2]>, precision, unit: &str| {
        let value = values.map_or_else(
            || "—".into(),
            |[low, high]| {
                let display = |n: f64| format!("{n:.precision$}");
                if low == high {
                    format!("{}{unit}", display(low))
                } else {
                    format!("{}–{}{unit}", display(low), display(high))
                }
            },
        );
        let lines = if let Some(report) = shield {
            report
                .sources
                .iter()
                .chain(&report.notes)
                .cloned()
                .collect::<Vec<_>>()
        } else {
            r.and_then(|s| s.energy_shield.as_ref().err())
                .map_or_else(Vec::new, |why| {
                    vec![format!(
                        "Verified Energy Shield subtotal unavailable: {why}"
                    )]
                })
        };
        stat(name, &value, "", lines, "")
    };
    let defence_basis = "Recorded item bases only; not final defences.";
    let spirit = defence(
        "Spirit",
        pool(r.map(|r| r.known_spirit)),
        &["spirit"],
        "Known Spirit before reservation.",
    );
    spirit.set_widget_name("overview-stat-spirit");
    let [ward_max, ward_regen] = crate::build_view::ward_tiles(r.map(|r| &r.runic_ward));
    let resources = [
        defence(
            "Maximum Life",
            pool(r.and_then(|r| r.known_life)),
            &["life"],
            life_mana,
        ),
        shield_stat("Energy Shield", shield.and_then(|s| s.maximum), 0, ""),
        defence(
            "Maximum Mana",
            pool(r.and_then(|r| r.known_mana)),
            &["mana"],
            life_mana,
        ),
        spirit,
        rating("Armour", true),
        rating("Evasion Rating", false),
        ward_max,
    ];
    let placeholder = |name, key| stat(name, "—", "", Vec::new(), key);
    let recoup = r
        .ok_or("Verified character sheet unavailable.")
        .and_then(|report| report.life_recoup.as_ref().map_err(|reason| *reason));
    let [life_recoup, recoup_speed] = crate::build_view::life_recoup_view::tiles(recoup);
    let recovery = [
        {
            let mut sources = stat_lines(
                evidence,
                &["mana regeneration", "mana_regeneration", "mana recovery"],
            );
            let mana_regen = r.and_then(|r| r.known_mana_regen);
            if mana_regen.is_some() {
                sources.push("Verified unconditional subtotal. Unmodeled Mana and conditional recovery effects are not included.".into());
            } else if workspace.level.is_none()
                && !sources
                    .iter()
                    .any(|source| source.contains("maximum Life is unknown"))
            {
                sources
                    .push("Record a level to show a verified Mana regeneration subtotal.".into());
            } else if sources.is_empty() {
                sources.push("The required resource pools are not verified for this Mana regeneration subtotal.".into());
            }
            let value = mana_regen.map_or_else(|| "—".into(), |n| format!("{n:.1}/s"));
            let row = stat("Mana regen", &value, "", sources, "");
            row.set_widget_name("overview-stat-mana-regen");
            row
        },
        shield_stat("ES recharge", shield.and_then(|s| s.recharge), 1, "/s"),
        shield_stat("Recharge delay", shield.and_then(|s| s.delay), 2, " s"),
        placeholder(
            "Mana flask",
            "Mana flask recovery is not modeled for this workspace.",
        ),
        life_recoup,
        recoup_speed,
        ward_regen,
    ];
    let spirit_budget = if let Some(budget) = budget {
        let sources = budget
            .lines
            .iter()
            .chain(&budget.unresolved)
            .cloned()
            .collect::<Vec<_>>();
        let reserved = budget.known_reserved.map_or_else(
            || "—".into(),
            |value| {
                if budget.available.is_some() {
                    format!("{value:.0}")
                } else {
                    format!("{value:.0} known")
                }
            },
        );
        let available = budget
            .available
            .map_or_else(|| "—".into(), |value| format!("{value:.0}"));
        let reservation_row = stat(
            "Modeled reservation",
            &reserved,
            "",
            sources.clone(),
            "Record which persistent skills are active.",
        );
        reservation_row.set_widget_name("overview-spirit-reserved");
        let available_row = stat(
            "Available Spirit",
            &available,
            "",
            sources,
            "Full Spirit balance requires verified inputs.",
        );
        available_row.set_widget_name("overview-spirit-available");
        [reservation_row, available_row]
    } else {
        [
            placeholder("Modeled reservation", ""),
            placeholder("Available Spirit", ""),
        ]
    };
    let details = stats_detail_card();
    details.append(&label("Shows verified recovery subtotals and recorded Spirit reservations. Unknown inputs are not treated as zero."));
    if let Some(budget) = budget {
        details.append(&label("Record activation and any minion count in the Skill Gems inspector for this weapon set."));
        for line in budget.lines.iter().chain(&budget.unresolved) {
            details.append(&label(line));
        }
    }
    if let Some(report) = shield {
        if let Some([low, high]) = report.regeneration {
            details.append(&label(&format!(
                "Energy Shield regeneration: {}/s, separate from recharge.",
                if low == high {
                    format!("{low:.1}")
                } else {
                    format!("{low:.1}–{high:.1}")
                }
            )));
        }
        for source in report.sources.iter().chain(&report.notes) {
            details.append(&label(source));
        }
    }
    if let Some(r) = r {
        for source in stat_lines(&r.sources, &["mana regeneration", "mana_regeneration"]) {
            details.append(&label(&source));
        }
        if let Some(rule) = r.periodic_life_recovery {
            let item = note(&format!(
                "Igniferis · periodic Life recovery: {}. {}. The amount depends on your Life regeneration and is not included in continuous recovery.",
                rule.exact_line(),
                rule.suppression()
            ));
            item.set_widget_name("overview-periodic-life-recovery");
            details.append(&item);
        }
        details.append(&label(&format!(
            "Runic Ward: {} · {defence_basis}",
            base(3)
        )));
        for (name, value) in [
            ("Cast speed", r.cast_speed_increased),
            ("Minion damage", r.minion_damage_increased),
        ] {
            if value != 0 {
                details.append(&label(&format!("{name}: {value:+}% recorded modifier")));
            }
        }
        for line in &r.omitted {
            details.append(&note(line));
        }
    }
    b.append(&stats_resources(
        resources,
        recovery,
        spirit_budget,
        &details,
    ));
    b.append(&crate::build_view::passive_coverage_panel(
        &crate::build_view::life_recoup_view::visible_omissions(
            r.map_or_else(Vec::new, |report| report.omitted_passives.clone()),
            recoup.ok(),
        ),
    ));
    let (ctrl, build) = (ctrl.clone(), build.clone());
    b.append(&crate::condition_view::panel_with_scenario(
        app_core::skills::source_minion_rage_cap(ctrl.release()),
        app_core::skills::source_ice_armour_available(ctrl.release()),
        move |options| {
            let route = ctrl.ordinary()?;
            let campaign = ctrl.store.load_campaign(build.id)?.map(|(_, v)| v);
            app_core::condition_report::workspace_with_campaign_and_options(
                &workspace,
                ctrl.release(),
                &build.class,
                &build.ascendancy,
                Some(&route.to_json()),
                campaign.as_ref(),
                options,
            )
        },
    ));
    b
}

fn summary(ctrl: &Controller) -> gtk::Box {
    let b = vertical(4);
    match ctrl.ordinary() {
        Ok(rs) => {
            let w = ctrl.snapshot();
            let sets = w.weapon_scope.as_ref().and_then(|v| {
                ctrl.weapon_graph()
                    .ok()
                    .and_then(|g| passives::weapon_sets::WeaponRoutes::from_json(v, &g).ok())
            });
            let active = if w.weapon_view == 2 {
                passives::weapon_sets::Set::II
            } else {
                passives::weapon_sets::Set::I
            };
            let regular = sets
                .as_ref()
                .map_or(rs.allocated.len(), |r| r.active(active).len());
            let mut line = format!(
                "{regular} points allocated · {} Ascendancy",
                rs.ascendancy.len()
            );
            if !rs.marks.is_empty() {
                line.push_str(&format!(" · {} marked", rs.marks.len()));
            }
            if let Some((tree, _)) = ctrl.campaign_points() {
                line.push_str(&format!(" · {tree} tree points available at this level"));
            }
            b.append(&note(&line));
            if regular == 0 && rs.ascendancy.is_empty() {
                b.append(&note(
                    "No points spent yet. Open the Passive Tree to start allocating.",
                ));
            }
        }
        Err(e) => b.append(&note(&format!("Passive plan unavailable: {e}"))),
    }
    b
}
fn preview_data(build: &Build, ctrl: &Controller) -> Value {
    let w = ctrl.snapshot();
    let Ok(rs) = ctrl.ordinary() else {
        return json!({"character_class":build.class,"ascendancy":build.ascendancy,"name":build.name,"tree":[]});
    };
    let scoped = w.weapon_scope.as_ref().and_then(|v| {
        ctrl.weapon_graph()
            .ok()
            .and_then(|g| passives::weapon_sets::WeaponRoutes::from_json(v, &g).ok())
    });
    let active = if w.weapon_view == 2 {
        passives::weapon_sets::Set::II
    } else {
        passives::weapon_sets::Set::I
    };
    let ids = scoped.as_ref().map_or_else(
        || {
            rs.allocated
                .iter()
                .map(String::as_str)
                .collect::<std::collections::BTreeSet<_>>()
        },
        |r| r.active(active),
    );
    let tree = ids
        .into_iter()
        .chain(rs.ascendancy.iter().map(String::as_str))
        .map(|id| json!({"id":id}))
        .collect::<Vec<_>>();
    json!({"character_class":build.class,"ascendancy":build.ascendancy,"name":build.name,"tree":tree,"_jewel_record":w.jewels,"_weapon_set":w.weapon_view})
}

pub fn overview(
    build: &Build,
    ctrl: Controller,
    links: [gtk::Button; 4],
    edit_slot: crate::armory::SlotPick,
    access: crate::passive_view::HubAccess,
    campaign_refresh: &std::cell::OnceCell<std::rc::Weak<dyn Fn()>>,
) -> gtk::Widget {
    let [open_equipment, open_skills, open_tree, open_diff] = links;
    let out = vertical(14);
    out.set_margin_top(18);
    out.set_margin_bottom(20);
    out.set_margin_start(20);
    out.set_margin_end(20);
    let scroller = gtk::ScrolledWindow::builder()
        .hscrollbar_policy(gtk::PolicyType::Never)
        .vscrollbar_policy(gtk::PolicyType::Automatic)
        .hexpand(true)
        .vexpand(true)
        .child(&out)
        .build();
    scroller.set_widget_name("overview-scroll");
    let rail = vertical(6);
    rail.set_widget_name("overview-rail");
    rail.add_css_class("overview-rail");
    rail.set_margin_top(18);
    rail.set_margin_end(14);
    rail.append(&styled("On this page", "overview-rail-title"));
    let shell = Layout::rail(&scroller, &rail);
    shell.set_vexpand(true);
    let frame = Layout::center(&shell, 1460);
    frame.set_vexpand(true);

    let hero = vertical(0);
    hero.add_css_class("overview-banner");
    let copy = vertical(7);
    copy.add_css_class("overview-banner-copy");
    copy.append(&styled("EXILE LOOM  /  BUILD OVERVIEW", "kicker"));
    copy.append(&heading(&build.name));
    copy.append(&note(&identity(build)));
    let pill_host = vertical(0);
    let refresh_pills: Rc<dyn Fn()> = {
        let host = pill_host.downgrade();
        let c = ctrl.clone();
        let last = RefCell::new(None::<Vec<String>>);
        Rc::new(move || {
            let Some(host) = host.upgrade() else {
                return;
            };
            let workspace = c.snapshot();
            let catalogue = builds::drafts::Catalog::new(c.release());
            let mut ids = workspace
                .loadout
                .groups()
                .iter()
                .map(|g| g.gem().to_owned())
                .collect::<Vec<_>>();
            // Equipment grants are exact selected-set identities. A saved
            // rank is not required merely to display the grant's name;
            // this header never asserts that it is currently active.
            ids.extend(
                workspace
                    .item_grant_views(workspace.weapon_view, &catalogue)
                    .into_iter()
                    .map(|grant| grant.owner.skill_id),
            );
            if last.borrow().as_ref() == Some(&ids) {
                return;
            }
            replace(
                &host,
                &crate::build_view::overview_skill_pills(
                    c.release(),
                    ids.iter().map(String::as_str),
                ),
            );
            last.replace(Some(ids));
        })
    };
    ctrl.on_workspace_edit(&refresh_pills);
    refresh_pills();
    pill_host.connect_map(move |_| refresh_pills());
    copy.append(&pill_host);
    hero.append(&copy);
    out.append(&hero);

    let toolbar = crate::skill_layout::Rows::wrap(false);
    toolbar.set_halign(gtk::Align::Start);
    out.append(&toolbar);
    let guide = chapter("01  /  BUILD GUIDE", "Build guide");
    let gear = vertical(13);
    gear.add_css_class("overview-chapter");
    gear.add_css_class("overview-equipment");
    let gems = vertical(10);
    gems.add_css_class("overview-chapter");
    let tree = chapter("04  /  PATHING", "Passive Tree");
    for (i, (key, name, target)) in [
        ("guide", "Build guide", &guide),
        ("equipment", "Equipment", &gear),
        ("skills", "Skill Gems", &gems),
        ("tree", "Passive Tree", &tree),
    ]
    .into_iter()
    .enumerate()
    {
        let button = gtk::Button::with_label(name);
        button.set_widget_name(&format!("overview-jump-{key}"));
        connect_anchor(&button, &scroller, &out, target);
        toolbar.add(&button);
        let anchor = gtk::Button::new();
        anchor.set_child(Some(&label(&format!("{}. {name}", i + 1))));
        anchor.add_css_class("overview-anchor");
        connect_anchor(&anchor, &scroller, &out, target);
        rail.append(&anchor);
        out.append(target);
    }

    let save_info = note("");
    let level_status = note("");
    let number = gtk::SpinButton::with_range(1., 100., 1.);
    number.set_numeric(true);
    number.update_property(&[gtk::accessible::Property::Label("Character level")]);
    let level_row = crate::skill_layout::Rows::wrap(false);
    level_row.add(&label("Character level"));
    level_row.add(&number);
    guide.append(&level_status);
    guide.append(&level_row);
    guide.append(&save_info);

    let gear_title = vertical(4);
    gear_title.append(&styled("02  /  LOADOUT", "kicker"));
    gear_title.append(&heading("Equipment"));
    let gear_actions = crate::skill_layout::Rows::wrap(true);
    let set_i = gtk::ToggleButton::with_label("Set I");
    let set_ii = gtk::ToggleButton::with_label("Set II");
    set_ii.set_group(Some(&set_i));
    for set in [&set_i, &set_ii] {
        set.add_css_class("overview-gear-mode");
        gear_actions.add(set);
    }
    gear_actions.add(&open_equipment);
    open_diff.add_css_class("overview-gear-action");
    gear_actions.add(&open_diff);
    gear.append(&Layout::columns(&gear_title, &gear_actions, 680, 32));

    let board = vertical(10);
    board.add_css_class("overview-inventory-panel");
    let equipment_note = note("");
    let board_cell = vertical(0);
    board.append(&equipment_note);
    board.append(&board_cell);
    let sheet = vertical(10);
    let columns = Layout::columns(&board, &sheet, 790, 59);
    columns.set_widget_name("overview-equipment-columns");
    gear.append(&columns);
    let search_box = vertical(8);
    search_box.add_css_class("overview-inventory-panel");
    search_box.set_widget_name("overview-loadout-search");
    search_box.append(&styled("Loadout search", "kicker"));
    search_box.append(&note(
        "English PoE2 vendor or stash search for the items in this set. Paste it with the quotes. It finds candidates, not guaranteed upgrades.",
    ));
    let search_parts = vertical(6);
    search_parts.set_widget_name("overview-loadout-parts");
    search_box.append(&search_parts);
    gear.append(&search_box);

    let skill_title = vertical(4);
    skill_title.append(&styled("03  /  LOADOUT", "kicker"));
    skill_title.append(&heading("Skill Gems"));
    let skill_actions = crate::skill_layout::Rows::wrap(true);
    skill_actions.add(&open_skills);
    gems.append(&Layout::columns(&skill_title, &skill_actions, 680, 60));
    gems.append(&super::gem_board(ctrl.clone()));

    let passive_summary = vertical(0);
    tree.append(&passive_summary);
    open_tree.set_halign(gtk::Align::Start);
    tree.append(&open_tree);
    let graph = vertical(0);
    graph.add_css_class("overview-tree");
    graph.set_widget_name("overview-embedded-tree");
    graph.set_height_request(555);
    graph.append(&note(
        "Plan preview · scroll here to load the pinned passive graph.",
    ));
    tree.append(&graph);
    let loaded = Rc::new(RefCell::new(None::<Value>));
    let update_graph: Rc<dyn Fn()> = {
        let (graph, doc, scroll, loaded) = (
            graph.downgrade(),
            out.downgrade(),
            scroller.downgrade(),
            loaded.clone(),
        );
        let (b, c) = (build.clone(), ctrl.clone());
        Rc::new(move || {
            let (Some(graph), Some(doc), Some(scroll)) =
                (graph.upgrade(), doc.upgrade(), scroll.upgrade())
            else {
                return;
            };
            let adj = scroll.vadjustment();
            let Some(bounds) = graph.compute_bounds(&doc) else {
                return;
            };
            if adj.page_size() <= 0. || f64::from(bounds.y()) > adj.value() + adj.page_size() + 180.
            {
                return;
            }
            let mut data = preview_data(&b, &c);
            if loaded.borrow().as_ref() == Some(&data) {
                return;
            }
            loaded.replace(Some(data.clone()));
            let w = c.snapshot();
            if w.jewels.is_some() {
                match c.effective_passive_views(&w) {
                    Ok(views) => data["_effective_passive_views"] = views,
                    Err(e) => data["_effective_passive_error"] = json!(e.to_string()),
                }
            }
            let (graph, release) = (graph.downgrade(), c.release().to_owned());
            let access = access.clone();
            gtk::glib::idle_add_local_once(move || {
                if let Some(graph) = graph.upgrade() {
                    replace(
                        &graph,
                        &crate::passive_view::overview_preview(&release, &data, Some(access)),
                    );
                }
            });
        })
    };
    scroller.vadjustment().connect_value_changed({
        let refresh = update_graph.clone();
        move |_| refresh()
    });

    let selected = Rc::new(std::cell::Cell::new(None::<&'static str>));
    let refresh: Rc<dyn Fn()> = {
        let (
            board,
            sheet,
            equipment_note,
            passive_summary,
            level_status,
            number,
            set_i,
            set_ii,
            search_cell,
        ) = (
            board_cell.downgrade(),
            sheet.downgrade(),
            equipment_note.downgrade(),
            passive_summary.downgrade(),
            level_status.downgrade(),
            number.downgrade(),
            set_i.downgrade(),
            set_ii.downgrade(),
            search_parts.downgrade(),
        );
        let (b, c) = (build.clone(), ctrl.clone());
        let (edit_slot, selected) = (edit_slot.clone(), selected.clone());
        Rc::new(move || {
            let (
                Some(board),
                Some(sheet),
                Some(title),
                Some(summary_cell),
                Some(level),
                Some(number),
                Some(set_i),
                Some(set_ii),
            ) = (
                board.upgrade(),
                sheet.upgrade(),
                equipment_note.upgrade(),
                passive_summary.upgrade(),
                level_status.upgrade(),
                number.upgrade(),
                set_i.upgrade(),
                set_ii.upgrade(),
            )
            else {
                return;
            };
            let w = c.snapshot();
            level.set_text(&w.level.map_or_else(
                || "Level not recorded.".into(),
                |n| format!("Saved character level: {n}"),
            ));
            number.set_value(f64::from(w.level.unwrap_or(1)));
            if w.weapon_view == 2 {
                set_ii.set_active(true)
            } else {
                set_i.set_active(true)
            }
            let plan = crate::armory::planned(&target_items(&w, c.release()));
            let count = plan
                .as_object()
                .map_or(0, |m| m.values().filter(|v| v.is_object()).count());
            title.set_text(&format!(
                "{count} planned item{} · click a slot to add or edit gear",
                if count == 1 { "" } else { "s" }
            ));
            let (last, edit) = (selected.clone(), edit_slot.clone());
            let inventory = crate::armory::silhouette(
                &plan,
                selected.get(),
                Rc::new(move |id| {
                    if let Some(key) = super::inline_equipment::slot_key(id) {
                        last.set(Some(key));
                        edit(key);
                    }
                }),
            );
            replace(&board, &inventory);
            replace(&sheet, &known_sheet(&b, &c));
            replace(&summary_cell, &summary(&c));
            if let Some(parts) = search_cell.upgrade() {
                let items = app_core::gear_search::with_catalog_identities(
                    &plan,
                    &builds::drafts::Catalog::new(c.release()),
                );
                let built = vertical(6);
                let label = gtk::Label::new(None);
                label.set_selectable(true);
                label.set_wrap(true);
                label.set_wrap_mode(gtk::pango::WrapMode::WordChar);
                label.set_xalign(0.0);
                label.set_widget_name("overview-loadout-regex");
                match app_core::gear_search::loadout_query(&items) {
                    Ok(query) => {
                        label.set_text(&query.text);
                        let copy = gtk::Button::with_label("Copy loadout search");
                        copy.set_widget_name("overview-copy-loadout-search");
                        copy.set_halign(gtk::Align::Start);
                        let status = note("");
                        let result = status.downgrade();
                        let omitted = query.omitted_affixes;
                        copy.connect_clicked(move |button| {
                            button.clipboard().set_text(&query.text);
                            if let Some(result) = result.upgrade() {
                                result.set_text("Copied. Paste into the English PoE2 vendor or stash search box.");
                            }
                        });
                        built.append(&copy);
                        built.append(&label);
                        built.append(&status);
                        if omitted > 0 {
                            built.append(&note(&format!(
                                "Every equipped slot is represented; {omitted} modifier lines were not included."
                            )));
                        }
                    }
                    Err(e) => {
                        label.set_text(&format!("Loadout search unavailable: {e}"));
                        built.append(&label);
                    }
                }
                replace(&parts, &built);
            }
            update_graph();
        })
    };
    frame.connect_map({
        let r = refresh.clone();
        move |_| r()
    });
    let _ = campaign_refresh.set(Rc::downgrade(&refresh));
    // Initial content exists even before the page is mapped by the stack.
    refresh();
    for (button, set) in [(set_i, 1), (set_ii, 2)] {
        let (c, r, status) = (ctrl.clone(), refresh.clone(), save_info.downgrade());
        button.connect_toggled(move |b| {
            if !b.is_active() || c.snapshot().weapon_view == set {
                return;
            }
            if let Some(status) = status.upgrade() {
                let result = c.edit(|w, _| {
                    w.weapon_view = set;
                    Ok(())
                });
                if let Err(e) = result {
                    status.set_text(&e.to_string());
                }
                r();
            }
        });
    }
    let (a, status, r) = (ctrl.clone(), save_info.clone(), refresh.clone());
    level_row.add(&tool("Save level", move || {
        number.update();
        let data = number.value_as_int() as u8;
        success(
            &status,
            a.edit(|v, _| {
                v.level = Some(data);
                Ok(())
            }),
            || r(),
        );
    }));
    level_row.add(&tool("Clear recorded level", move || {
        success(
            &save_info,
            ctrl.edit(|v, _| {
                v.level = None;
                Ok(())
            }),
            || refresh(),
        );
    }));
    frame.upcast()
}

#[cfg(test)]
mod stats_layout_tests {
    use super::*;

    #[test]
    #[ignore = "requires a local GTK display"]
    fn native_lich_soulless_form_calculates_life_based_mana_regeneration() {
        gtk::init().unwrap();
        let db = Rc::new(builds::Store::memory().unwrap());
        let release = catalog::default_release();
        let build = db
            .create("Lich resource QA", "Witch", "Lich", false)
            .unwrap();
        let mut workspace = builds::drafts::Workspace::default();
        workspace.level = Some(60);
        db.save_workspace(build.id, 0, &workspace, &release)
            .unwrap();
        let ctrl = Controller::open(&build, &release, db.clone(), Rc::new(|_| {})).unwrap();
        let graph = ctrl.route_graph().unwrap();
        let empty = passives::RouteState::default();
        let path = graph.shortest_route(&empty, "33570").unwrap().unwrap();
        let allocated = graph.apply_route(&empty, &path).unwrap();
        assert!(allocated.ascendancy.contains("33570"));
        db.save_route_at(build.id, 0, &allocated.to_json(), &release)
            .unwrap();
        fn labels(w: &gtk::Widget, selected: bool, rows: &mut Vec<String>) {
            let selected = selected || w.widget_name() == "overview-stat-mana-regen";
            if selected && let Some(label) = w.downcast_ref::<gtk::Label>() {
                rows.push(label.text().to_string());
            }
            let mut cursor = w.first_child();
            while let Some(child) = cursor {
                labels(&child, selected, rows);
                cursor = child.next_sibling();
            }
        }
        let sheet = known_sheet(&build, &ctrl);
        let mut rows = Vec::new();
        labels(sheet.upcast_ref(), false, &mut rows);
        // Level 60 Witch base life = 750; the ascendancy's 3% travel node
        // floors the legal allocated Life pool to 772 before Soulless Form.
        assert!(rows.iter().any(|row| row == "46.3/s"), "{rows:?}");
        ctrl.edit(|w, _| {
            w.level = None;
            Ok(())
        })
        .unwrap();
        let unknown = known_sheet(&build, &ctrl);
        rows.clear();
        labels(unknown.upcast_ref(), false, &mut rows);
        assert!(rows.iter().any(|row| row == "—"), "{rows:?}");
        assert!(!rows.iter().any(|row| row == "0.0/s"), "{rows:?}");
    }

    #[test]
    #[ignore = "requires a local GTK display"]
    fn native_radius_recoup_uses_shared_sheet_for_each_weapon_set() {
        gtk::init().unwrap();
        let db = Rc::new(builds::Store::memory().unwrap());
        let release = catalog::default_release();
        let build = db
            .create("Radius recoup QA", "Witch", "Infernalist", false)
            .unwrap();
        let mut w = builds::drafts::Workspace::default();
        w.weapon_scope = Some(
            json!({"schema":1,"class":"Witch","sharedPool":15,"perSetCap":1,
            "shared":["44871","56216","9485","60685","1826","39037","57710","40783","15358","10320","14548","3443","55180","28544"],
            "set1":["63545"],"set2":["41905"]}),
        );
        w.jewels = Some(
            json!({"schema":1,"catalog":catalog::DATASET,"socketed":{"28544":{
                "id":"Metadata/Items/Jewels/JewelRadiusInt","rarity":"Magic","mods":[{"id":"JewelRadiusLifeRecoup","roll":1}]
            }}}),
        );
        db.save_workspace(build.id, 0, &w, &release).unwrap();
        let ctrl = Controller::open(&build, &release, db.clone(), Rc::new(|_| {})).unwrap();
        fn find(w: &gtk::Widget, name: &str) -> Option<gtk::Widget> {
            if w.widget_name() == name {
                return Some(w.clone());
            }
            let mut cursor = w.first_child();
            while let Some(child) = cursor {
                if let Some(v) = find(&child, name) {
                    return Some(v);
                }
                cursor = child.next_sibling();
            }
            None
        }
        fn collect(w: &gtk::Widget, labels: &mut Vec<String>) {
            if let Some(l) = w.downcast_ref::<gtk::Label>() {
                labels.push(l.text().into());
            }
            let mut cursor = w.first_child();
            while let Some(child) = cursor {
                collect(&child, labels);
                cursor = child.next_sibling();
            }
        }
        for (set, n) in [(1, 1), (2, 2)] {
            ctrl.edit(|w, _| {
                w.weapon_view = set;
                Ok(())
            })
            .unwrap();
            let board = known_sheet(&build, &ctrl);
            let tile = find(board.upcast_ref(), "overview-stat-life-recoup").unwrap();
            let mut labels = Vec::new();
            collect(&tile, &mut labels);
            assert!(labels.iter().any(|s| s == &format!("{n}%")), "{labels:?}");
        }
    }

    #[test]
    #[ignore = "requires a local GTK display"]
    fn native_shared_life_recoup_tiles_keep_exact_frostguard_wearer_scope() {
        gtk::init().unwrap();
        let db = Rc::new(builds::Store::memory().unwrap());
        let release = catalog::default_release();
        let bytes = include_bytes!("../../test-data/frostguard-lich.native-backup.json");
        let build = db.import_backup_at(bytes, &release).unwrap();
        let ctrl = Controller::open(&build, &release, db.clone(), Rc::new(|_| {})).unwrap();
        let refs = crate::build_view::planned_reference_sheet(&calc::planned());
        let live = known_sheet(&build, &ctrl);
        fn find(w: &gtk::Widget, name: &str) -> Option<gtk::Widget> {
            if w.widget_name() == name {
                return Some(w.clone());
            }
            let mut cursor = w.first_child();
            while let Some(child) = cursor {
                if let Some(value) = find(&child, name) {
                    return Some(value);
                }
                cursor = child.next_sibling();
            }
            None
        }
        fn labels(w: &gtk::Widget, lines: &mut Vec<String>) {
            if let Some(l) = w.downcast_ref::<gtk::Label>() {
                lines.push(l.text().to_string());
            }
            let mut cursor = w.first_child();
            while let Some(child) = cursor {
                labels(&child, lines);
                cursor = child.next_sibling();
            }
        }
        let source_labels = |tile: &gtk::Widget| {
            let row = tile.first_child().unwrap();
            let sources = row
                .last_child()
                .unwrap()
                .downcast::<gtk::MenuButton>()
                .unwrap();
            let list = sources.popover().unwrap();
            let mut found = Vec::new();
            labels(list.upcast_ref(), &mut found);
            found
        };
        let life = find(live.upcast_ref(), "overview-stat-life-recoup").unwrap();
        let speed = find(live.upcast_ref(), "overview-stat-recoup-speed").unwrap();
        let reference = find(refs.upcast_ref(), "overview-stat-life-recoup").unwrap();
        let mut lines = Vec::new();
        labels(&life, &mut lines);
        assert!(lines.iter().any(|text| text == "84%"), "{lines:?}");
        lines.clear();
        labels(&speed, &mut lines);
        assert!(lines.iter().any(|text| text == "+61%"), "{lines:?}");
        assert!(
            lines
                .iter()
                .any(|text| text.contains("+20% additional elemental")),
            "{lines:?}"
        );
        lines.clear();
        labels(&reference, &mut lines);
        assert!(lines.iter().any(|text| text == "—"), "{lines:?}");
        assert!(!lines.iter().any(|text| text == "0%"), "{lines:?}");
        let life_sources = source_labels(&life);
        assert!(
            life_sources
                .iter()
                .any(|line| line.contains("+24%") && line.contains("Lunar Amulet")),
            "{life_sources:?}"
        );
        assert!(
            !life_sources
                .iter()
                .any(|line| line.contains("Minions Recoup 15%"))
        );
        let speed_sources = source_labels(&speed);
        assert!(
            speed_sources
                .iter()
                .any(|line| line.contains("+20%") && line.contains("Loose Flesh"))
        );
        assert!(
            speed_sources
                .iter()
                .any(|line| line.contains("+25%") && line.contains("Pliable Flesh"))
        );
        let unknown_sources = source_labels(&reference);
        assert!(
            unknown_sources
                .iter()
                .any(|line| line.contains("not a confirmed zero")),
            "{unknown_sources:?}"
        );
        assert_eq!(db.export_backup(build.id).unwrap(), bytes);
    }

    #[test]
    #[ignore = "requires a local GTK display"]
    fn native_saved_t8_routes_checked_gear_in_both_editors_and_retains_original_item_card() {
        use builds::drafts::{Catalog, Workspace};
        use calc::passive_coverage::NECROMANTIC_TALISMAN;
        use crafting::workbench::{self as bench, Item, Pool, Rarity, RecordedAffix};
        use loadout::Slot;
        const DUSK: &str = "Metadata/Items/Amulets/FourAmuletLake1";
        const LUNAR: &str = "Metadata/Items/Amulets/FourAmulet6";
        const MAGE: &str = "Metadata/Items/Gems/SkillGemSkeletalFrostMage";
        gtk::init().unwrap();
        let db = Rc::new(builds::Store::memory().unwrap());
        let release = catalog::default_release();
        let repo = Catalog::new(&release);
        let build = db
            .create("T8 native disposition QA", "Witch", "Infernalist", false)
            .unwrap();
        let pool = Pool::load(&release, DUSK).unwrap();
        let craft = Item::ordinary(
            DUSK,
            60,
            Rarity::Magic,
            vec![RecordedAffix {
                id: "mod:SpellDamage1".into(),
                rolls: vec![14],
            }],
        );
        let doc = bench::portable::encode(&craft, &pool).unwrap();
        let mut workspace = Workspace::default();
        workspace.level = Some(95);
        workspace.equip_craft(Slot::Amulet, &doc, &repo).unwrap();
        workspace
            .equip_base(
                Slot::MainHand,
                Some("Metadata/Items/Weapons/OneHandWeapons/Sceptres/FourSceptre8"),
                &repo,
            )
            .unwrap();
        workspace.place_skill(0, MAGE, &repo).unwrap();
        workspace.set_planned_gem_level(0, Some(20), &repo).unwrap();
        db.save_workspace(build.id, 0, &workspace, &release)
            .unwrap();
        let ctrl = Controller::open(&build, &release, db.clone(), Rc::new(|_| {})).unwrap();
        fn labels(w: &gtk::Widget, result: &mut Vec<String>) {
            if let Some(label) = w.downcast_ref::<gtk::Label>() {
                result.push(label.text().to_string());
            }
            if let Some(expander) = w.downcast_ref::<gtk::Expander>()
                && let Some(child) = expander.child()
            {
                labels(&child, result);
            }
            let mut cursor = w.first_child();
            while let Some(child) = cursor {
                labels(&child, result);
                cursor = child.next_sibling();
            }
        }
        let text = |widget: &gtk::Box| {
            let mut rows = Vec::new();
            labels(widget.upcast_ref(), &mut rows);
            rows
        };
        fn find_named(w: &gtk::Widget, name: &str) -> Option<gtk::Widget> {
            if w.widget_name() == name {
                return Some(w.clone());
            }
            let mut cursor = w.first_child();
            while let Some(child) = cursor {
                if let Some(target) = find_named(&child, name) {
                    return Some(target);
                }
                cursor = child.next_sibling();
            }
            None
        }
        let spirit = |sheet: &gtk::Box, expected: &str| {
            let row = find_named(sheet.upcast_ref(), "overview-stat-spirit").unwrap();
            let mut values = Vec::new();
            labels(&row, &mut values);
            assert!(values.iter().any(|value| value == expected), "{values:?}");
        };
        let damage = |widget: &gtk::Box| {
            text(widget)
                .into_iter()
                .find(|row| row.contains("modeled DPS / minion"))
                .expect("exact Frost Mage action output")
        };
        let item = || {
            crate::armory::selected_item_card(
                &crate::armory::planned(&target_items(&ctrl.snapshot(), &release)),
                "amulet",
                None,
                true,
            )
        };
        let raw_card = text(&item());
        assert!(raw_card.iter().any(|row| row.contains("exact roll 14")));
        let before = damage(&super::super::gem_board(ctrl.clone()));
        let graph = ctrl.route_graph().unwrap();
        let start = passives::RouteState {
            budget: Some(123),
            ..Default::default()
        };
        let path = graph
            .shortest_route(&start, NECROMANTIC_TALISMAN)
            .unwrap()
            .unwrap();
        let allocated = graph.apply_route(&start, &path).unwrap();
        db.save_route_at(build.id, 0, &allocated.to_json(), &release)
            .unwrap();
        let on = super::super::gem_board(ctrl.clone());
        let owned_hit = damage(&on);
        assert_ne!(before, owned_hit);
        assert!(
            text(&on)
                .iter()
                .any(|row| row.contains("1 exact equipped amulet modifier"))
        );
        let sheet = known_sheet(&build, &ctrl);
        assert!(
            text(&sheet)
                .iter()
                .any(|row| row.contains("1 exact equipped amulet modifier"))
        );
        spirit(&sheet, "100");
        assert_eq!(text(&item()), raw_card);
        ctrl.edit(|w, _| {
            w.weapon_view = 2;
            Ok(())
        })
        .unwrap();
        assert_eq!(damage(&super::super::gem_board(ctrl.clone())), owned_hit);
        spirit(&known_sheet(&build, &ctrl), "0");
        assert_eq!(text(&item()), raw_card);
        ctrl.edit(|w, repo| w.equip_base(Slot::Amulet, Some(LUNAR), repo))
            .unwrap();
        let skills = text(&super::super::gem_board(ctrl.clone()));
        let sheet = text(&known_sheet(&build, &ctrl));
        for labels in [&skills, &sheet] {
            assert!(
                labels
                    .iter()
                    .any(|row| row.contains("Necromantic Talisman unavailable")
                        && row.contains("AmuletImplicitEnergyShield1"))
            );
        }
        assert!(
            !skills
                .iter()
                .any(|row| row.contains("modeled DPS / minion"))
        );
        assert!(text(&item()).iter().any(|row| row.contains("Lunar Amulet")));
    }

    #[test]
    #[ignore = "requires a local GTK display"]
    fn native_character_stats_names_unmodeled_allocated_necromantic_talisman() {
        use calc::passive_coverage::NECROMANTIC_TALISMAN;
        gtk::init().unwrap();
        let db = Rc::new(builds::Store::memory().unwrap());
        let release = catalog::default_release();
        let build = db
            .create("Coverage QA", "Witch", "Infernalist", false)
            .unwrap();
        let mut workspace = builds::drafts::Workspace::default();
        workspace.level = Some(60);
        workspace
            .equip_base(
                loadout::Slot::Amulet,
                Some("Metadata/Items/Amulets/FourAmulet6"),
                &builds::drafts::Catalog::new(&release),
            )
            .unwrap();
        db.save_workspace(build.id, 0, &workspace, &release)
            .unwrap();
        let ctrl = Controller::open(&build, &release, db.clone(), Rc::new(|_| {})).unwrap();
        let graph = ctrl.route_graph().unwrap();
        let before = passives::RouteState {
            budget: Some(123),
            ..Default::default()
        };
        let route = graph
            .shortest_route(&before, NECROMANTIC_TALISMAN)
            .unwrap()
            .unwrap();
        let after = graph.apply_route(&before, &route).unwrap();
        assert!(after.allocated.contains(NECROMANTIC_TALISMAN));
        db.save_route_at(build.id, 0, &after.to_json(), &release)
            .unwrap();
        let draft_panel = known_sheet(&build, &ctrl);
        let mut original = calc::planned();
        let tree = ctrl.tree_data().unwrap();
        let pinned = tree
            .nodes
            .iter()
            .find(|node| node.id == NECROMANTIC_TALISMAN)
            .unwrap();
        let raw: Value = serde_json::from_str(&pinned.raw).unwrap();
        original["tree"].as_array_mut().unwrap().push(json!({
            "id": pinned.id, "name": pinned.name, "stats": raw["stats"]
        }));
        let snapshot_panel = crate::build_view::planned_reference_sheet(&original);
        fn find(w: &gtk::Widget, name: &str) -> Option<gtk::Widget> {
            if w.widget_name() == name {
                return Some(w.clone());
            }
            if let Some(expander) = w.downcast_ref::<gtk::Expander>()
                && let Some(child) = expander.child()
                && let Some(found) = find(&child, name)
            {
                return Some(found);
            }
            let mut cursor = w.first_child();
            while let Some(child) = cursor {
                cursor = child.next_sibling();
                if let Some(found) = find(&child, name) {
                    return Some(found);
                }
            }
            None
        }
        fn has_notice(w: &gtk::Widget) -> bool {
            if let Some(label) = w.downcast_ref::<gtk::Label>() {
                let text = label.text();
                return text.contains("Necromantic Talisman unavailable")
                    && text.contains("AmuletImplicitEnergyShield1");
            }
            if let Some(expander) = w.downcast_ref::<gtk::Expander>()
                && expander.child().is_some_and(|child| has_notice(&child))
            {
                return true;
            }
            let mut cursor = w.first_child();
            while let Some(child) = cursor {
                if has_notice(&child) {
                    return true;
                }
                cursor = child.next_sibling();
            }
            false
        }
        assert!(has_notice(draft_panel.upcast_ref()));
        {
            let panel = snapshot_panel;
            let warning = find(panel.upcast_ref(), "unmodeled-necromantic-talisman")
                .unwrap()
                .downcast::<gtk::Label>()
                .unwrap();
            assert!(warning.text().contains("does not transfer"));
            let row = find(panel.upcast_ref(), "omitted-passive-39935")
                .unwrap()
                .downcast::<gtk::Label>()
                .unwrap();
            assert!(row.text().contains("Necromantic Talisman · #39935"));
            assert!(
                row.text().contains(
                    "All bonuses from Equipped Amulet apply to your Minions instead of you"
                )
            );
        }
        assert_eq!(db.load_route(build.id).unwrap().unwrap().0, 1);
    }

    #[test]
    #[ignore = "requires a local GTK display"]
    fn native_custom_character_stats_match_plant_magus_layout() {
        gtk::init().unwrap();
        let db = Rc::new(builds::Store::memory().unwrap());
        let release = catalog::default_release();
        let build = db.create("Layout QA", "Shadow", "Assassin", false).unwrap();
        let ctrl = Controller::open(&build, &release, db, Rc::new(|_| {})).unwrap();
        let custom = known_sheet(&build, &ctrl);
        let reference = crate::build_view::planned_reference_sheet(&calc::planned());
        fn visit(w: &gtk::Widget, f: &mut impl FnMut(&gtk::Widget)) {
            f(w);
            if w.is::<gtk::MenuButton>() || w.is::<gtk::Expander>() {
                return;
            }
            let mut child = w.first_child();
            while let Some(w) = child {
                child = w.next_sibling();
                visit(&w, f);
            }
        }
        fn structure(root: &gtk::Box) -> Vec<String> {
            let mut seen = Vec::new();
            visit(root.upcast_ref(), &mut |w| {
                if let Some(l) = w.downcast_ref::<gtk::Label>() {
                    if l.has_css_class("kicker") || l.text() == "Character Stats" {
                        seen.push(l.text().into());
                    }
                } else if let Some(exp) = w.downcast_ref::<gtk::Expander>() {
                    seen.push(exp.label().unwrap().into());
                }
                if w.has_css_class("overview-stat") {
                    let top = w.first_child().unwrap();
                    let name = top.first_child().unwrap().downcast::<gtk::Label>().unwrap();
                    seen.push(name.text().into());
                    assert!(top.last_child().is_some());
                    if w.widget_name() == "overview-stat-recoup-speed" {
                        let detail = top.next_sibling().expect("elemental Life recoup detail");
                        assert!(detail.has_css_class("overview-stat-detail"));
                        assert!(detail.next_sibling().is_none());
                    } else {
                        assert!(
                            top.next_sibling().is_none(),
                            "no extra notes altering tile heights"
                        );
                    }
                }
            });
            seen
        }
        let expected = [
            "Character Stats",
            "ATTRIBUTES",
            "Strength",
            "Dexterity",
            "Intelligence",
            "RESISTANCES",
            "Fire",
            "Cold",
            "Lightning",
            "Chaos",
            "Attribute and resistance sources",
            "DEFENCES AND RESOURCES",
            "Maximum Life",
            "Energy Shield",
            "Maximum Mana",
            "Spirit",
            "Armour",
            "Evasion Rating",
            "Runic Ward",
            "RECOVERY RATES",
            "Mana regen",
            "ES recharge",
            "Recharge delay",
            "Mana flask",
            "Life recoup",
            "Recoup speed",
            "Ward regen",
            "SPIRIT BUDGET",
            "Modeled reservation",
            "Available Spirit",
            "Reservation and recovery sources",
            "Passive effects not included",
            "Ailments and conditions",
        ];
        // The reference has minions, so its optional scenario precedes the
        // condition report. An empty custom build must not show those controls.
        let mut reference_expected = expected.to_vec();
        reference_expected.insert(
            reference_expected.len() - 1,
            "Minion condition scenario (optional)",
        );
        assert_eq!(structure(&reference), reference_expected);
        assert_eq!(structure(&custom), expected);
        fn value(panel: &gtk::Box, key: &str) -> String {
            let mut found = None;
            visit(panel.upcast_ref(), &mut |w| {
                if !w.has_css_class("overview-stat") {
                    return;
                }
                let row = w.first_child().unwrap();
                let name = row.first_child().unwrap().downcast::<gtk::Label>().unwrap();
                if name.text() == key {
                    let text = name
                        .next_sibling()
                        .unwrap()
                        .downcast::<gtk::Label>()
                        .unwrap();
                    found = Some(text.text().to_string());
                }
            });
            found.unwrap()
        }
        assert_eq!(value(&custom, "Dexterity"), "11");
        assert_eq!(value(&reference, "Intelligence"), "195");
        assert_eq!(value(&custom, "Armour"), "0");
        assert_eq!(value(&custom, "Runic Ward"), "0");
        assert_eq!(value(&reference, "Runic Ward"), "0");
        assert_eq!(value(&custom, "Evasion Rating"), "7");
        assert_eq!(value(&custom, "Maximum Mana"), "—");
        assert_eq!(value(&custom, "Mana regen"), "—");
        assert_ne!(value(&reference, "Mana regen"), "—");
        ctrl.edit(|draft, catalogue| {
            draft.equip_base(
                loadout::Slot::Body,
                Some("Metadata/Items/Armours/BodyArmours/FourBodyDex10EndgameVerisium"),
                catalogue,
            )?;
            Ok(())
        })
        .unwrap();
        let ward = known_sheet(&build, &ctrl);
        assert_eq!(value(&ward, "Runic Ward"), "107");
        assert_eq!(value(&ward, "Ward regen"), "5.35/s");
        ctrl.edit(|draft, catalogue| {
            draft.equip_base(loadout::Slot::Body, None, catalogue)?;
            Ok(())
        })
        .unwrap();
        ctrl.edit(|draft, _| {
            draft.level = Some(60);
            Ok(())
        })
        .unwrap();
        let leveled_custom = known_sheet(&build, &ctrl);
        // Shadow starts at 11 Intelligence. No gear or campaign bonus.
        assert_eq!(value(&leveled_custom, "Maximum Mana"), "292");
        assert_eq!(value(&leveled_custom, "Mana regen"), "11.7/s");
        ctrl.edit(|draft, catalogue| {
            draft.equip_base(
                loadout::Slot::Helmet,
                Some("Metadata/Items/Armours/Helmets/FourHelmetInt8Endgame"),
                catalogue,
            )
        })
        .unwrap();
        let equipped_custom = known_sheet(&build, &ctrl);
        assert_eq!(value(&equipped_custom, "Energy Shield"), "109");
        assert_eq!(value(&equipped_custom, "ES recharge"), "13.6/s");
        assert_eq!(value(&equipped_custom, "Recharge delay"), "4.00 s");

        let preview = gtk::Box::new(gtk::Orientation::Horizontal, 16);
        preview.set_homogeneous(true);
        preview.append(&reference);
        preview.append(&custom);
        let window = gtk::Window::builder()
            .default_width(1180)
            .default_height(720)
            .child(&preview)
            .build();
        crate::build_view::install_theme(&window);
        window.present();
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(3);
        while custom.width() < 500 && std::time::Instant::now() < deadline {
            while gtk::glib::MainContext::default().pending() {
                gtk::glib::MainContext::default().iteration(false);
            }
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        assert_eq!(reference.width(), custom.width());
        let bounds = |root: &gtk::Box| {
            let mut out = Vec::new();
            visit(root.upcast_ref(), &mut |w| {
                if w.widget_name().starts_with("character-stats-") {
                    assert!(w.is_mapped());
                    let bounds = w.compute_bounds(root).unwrap();
                    out.push((bounds.y(), bounds.height()));
                }
            });
            assert_eq!(out.len(), 3);
            out
        };
        assert_eq!(bounds(&reference), bounds(&custom), "panel sections align");
        let heights = |root: &gtk::Box, width| {
            let mut out = Vec::new();
            visit(root.upcast_ref(), &mut |w| {
                if w.widget_name().starts_with("character-stats-") {
                    out.push(w.measure(gtk::Orientation::Vertical, width).1);
                }
            });
            out
        };
        for width in [340, 475, 540, 580] {
            assert_eq!(
                heights(&reference, width),
                heights(&custom, width),
                "same layout height at {width}px"
            );
        }
        if let Some(path) = std::env::var_os("EXILE_STATS_LAYOUT_QA_PNG") {
            let paint = gtk::WidgetPaintable::new(Some(&window));
            let snap = gtk::Snapshot::new();
            paint.snapshot(&snap, f64::from(window.width()), f64::from(window.height()));
            let node = snap.to_node().expect("visible comparison");
            window
                .renderer()
                .unwrap()
                .render_texture(&node, None)
                .save_to_png(path)
                .unwrap();
        }
        window.close();
    }
}
