//! Editable-build content inside the same responsive Overview as saved plans.
//! It displays only the selected workspace's evidence and verified sheet.
use super::{Controller, draft_report, note, replace, styled, success, target_items, tool};
use crate::{
    build_view::{chapter, connect_anchor, gear_panel, sourced_stat, stat_lines, stat_tiles},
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
    let b = gear_panel(
        "Character Stats",
        &format!("Planned gear · Set {set} · {level} · {}", identity(build)),
        build.ascendancy == "Infernalist",
    );
    b.set_widget_name("overview-character-stats");
    b.append(&note("Verified character subtotals"));
    let r = match draft_report(build, ctrl, None) {
        Ok(r) => r,
        Err(e) => {
            b.append(&note(&format!("Subtotal unavailable: {e}")));
            return b;
        }
    };
    b.append(&styled("ATTRIBUTES", "kicker"));
    for (i, (name, key, css)) in [
        ("Strength", "strength", "stat-fire"),
        ("Dexterity", "dexterity", "stat-dex"),
        ("Intelligence", "intelligence", "stat-chaos"),
    ]
    .into_iter()
    .enumerate()
    {
        let row = sourced_stat(
            name,
            &r.attributes[i].to_string(),
            None,
            css,
            &stat_lines(&r.sources, &[key, "all attributes"]),
        );
        row.set_widget_name(&format!("overview-stat-{key}"));
        b.append(&row);
    }
    b.append(&styled("RESISTANCES · RECORDED CONTRIBUTIONS", "kicker"));
    let resistances = stat_tiles();
    for (i, (name, key, css)) in [
        ("Fire", "fire", "stat-fire"),
        ("Cold", "cold", "stat-cold"),
        ("Lightning", "lightning", "stat-lightning"),
        ("Chaos", "chaos", "stat-chaos"),
    ]
    .into_iter()
    .enumerate()
    {
        let amount = format!("{:+}%", r.resistance_contributions[i]);
        let max = r.max_resistance_contributions[i];
        let detail = (max != 0).then(|| format!("{max:+}% to maximum"));
        resistances.insert(
            &sourced_stat(
                name,
                &amount,
                detail.as_deref(),
                css,
                &stat_lines(&r.sources, &[key, "all elemental"]),
            ),
            -1,
        );
    }
    b.append(&resistances);
    b.append(&styled("DEFENCES AND RESOURCES", "kicker"));
    let base = |i: usize| {
        let [a, z] = r.item_bases[i];
        if a == z {
            a.to_string()
        } else {
            format!("{a}–{z}")
        }
    };
    let pool = |n: Option<i64>| n.map_or_else(|| "—".into(), |n| n.to_string());
    for (name, value, detail, keys) in [
        (
            "Maximum Life",
            pool(r.known_life),
            r.known_life.is_none().then_some("Record a level"),
            &["life"][..],
        ),
        (
            "Energy Shield",
            base(2),
            Some("Recorded item bases only"),
            &["energy shield", "energy_shield"][..],
        ),
        (
            "Maximum Mana",
            pool(r.known_mana),
            r.known_mana.is_none().then_some("Record a level"),
            &["mana"][..],
        ),
        (
            "Spirit",
            r.known_spirit.to_string(),
            Some("Known before reservation"),
            &["spirit"][..],
        ),
        (
            "Armour",
            base(0),
            Some("Recorded item bases only"),
            &["armour"][..],
        ),
        (
            "Evasion Rating",
            base(1),
            Some("Recorded item bases only"),
            &["evasion"][..],
        ),
        (
            "Runic Ward",
            base(3),
            Some("Recorded item bases only"),
            &["ward"][..],
        ),
    ] {
        let row = sourced_stat(name, &value, detail, "", &stat_lines(&r.sources, keys));
        if name == "Spirit" {
            row.set_widget_name("overview-stat-spirit");
        }
        b.append(&row);
    }
    if r.cast_speed_increased != 0 || r.minion_damage_increased != 0 {
        b.append(&styled("RECORDED MODIFIERS", "kicker"));
        for (name, key, value) in [
            ("Cast speed", "cast speed", r.cast_speed_increased),
            ("Minion damage", "minion damage", r.minion_damage_increased),
        ] {
            if value != 0 {
                b.append(&sourced_stat(
                    name,
                    &format!("{value:+}%"),
                    None,
                    "",
                    &stat_lines(&r.sources, &[key]),
                ));
            }
        }
    }
    b.append(&note("Resistances exclude area penalties. Recorded item bases are not final defences; unsupported recovery or reservation values are not estimated."));
    let exp = gtk::Expander::new(Some("Included sources and remaining unknowns"));
    let content = vertical(4);
    for line in r.sources.iter().chain(r.omitted.iter()) {
        content.append(&note(line));
    }
    exp.set_child(Some(&content));
    b.append(&exp);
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
    json!({"character_class":build.class,"ascendancy":build.ascendancy,"name":build.name,"tree":tree})
}

pub fn overview(build: &Build, ctrl: Controller, links: [gtk::Button; 4]) -> gtk::Widget {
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
            let data = preview_data(&b, &c);
            if loaded.borrow().as_ref() == Some(&data) {
                return;
            }
            loaded.replace(Some(data.clone()));
            let (graph, release) = (graph.downgrade(), c.release().to_owned());
            gtk::glib::idle_add_local_once(move || {
                if let Some(graph) = graph.upgrade() {
                    replace(
                        &graph,
                        &crate::passive_view::overview_preview(&release, &data),
                    );
                }
            });
        })
    };
    scroller.vadjustment().connect_value_changed({
        let refresh = update_graph.clone();
        move |_| refresh()
    });

    let refresh_hook: Rc<RefCell<Option<std::rc::Weak<dyn Fn()>>>> = Rc::new(RefCell::new(None));
    let selected = Rc::new(std::cell::Cell::new(None::<&'static str>));
    let refresh: Rc<dyn Fn()> = {
        let (board, sheet, equipment_note, passive_summary, level_status, number, set_i, set_ii) = (
            board_cell.downgrade(),
            sheet.downgrade(),
            equipment_note.downgrade(),
            passive_summary.downgrade(),
            level_status.downgrade(),
            number.downgrade(),
            set_i.downgrade(),
            set_ii.downgrade(),
        );
        let (b, c) = (build.clone(), ctrl.clone());
        let (hook, selected) = (refresh_hook.clone(), selected.clone());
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
                "{count} planned item{} · select a slot to inspect",
                if count == 1 { "" } else { "s" }
            ));
            let actions: crate::armory::SocketPanel = Rc::new({
                let (c, selected, hook) = (c.clone(), selected.clone(), hook.clone());
                move |id| {
                    let slot = loadout::Slot::ALL
                        .into_iter()
                        .find(|s| super::armory_slot(*s) == id)?;
                    let (selected, hook) = (selected.clone(), hook.clone());
                    let after: Rc<dyn Fn()> = Rc::new(move || {
                        selected.set(Some(super::armory_slot(slot)));
                        let refresh = hook.borrow().as_ref().and_then(std::rc::Weak::upgrade);
                        if let Some(refresh) = refresh {
                            refresh();
                        }
                    });
                    super::overview_item_actions(&c, slot, after)
                }
            });
            let (inventory, inspector) =
                crate::armory::overview_with_actions(&plan, Some(actions), selected.get());
            replace(&board, &inventory);
            replace(&sheet, &known_sheet(&b, &c));
            sheet.append(&inspector);
            replace(&summary_cell, &summary(&c));
            update_graph();
        })
    };
    refresh_hook.replace(Some(Rc::downgrade(&refresh)));
    frame.connect_map({
        let r = refresh.clone();
        move |_| r()
    });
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
