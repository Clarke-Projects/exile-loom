//! Click-to-edit skill draft slots. GTK is only a projection of Workspace's
//! verified capacity, planned gem levels, and sourced skill reports.
use super::*;
use crate::skill_browser as ui;
mod equipped_companion_panel;

#[derive(Clone, Copy)]
enum Socket {
    Main(usize),
    Support(usize, usize),
    HoundSupport(usize),
    GrantedCommandSupport(usize),
    ItemGrantSupport(usize),
}

#[derive(Default)]
pub(crate) struct ViewState {
    selected: RefCell<Option<String>>,
    compact: Cell<bool>,
}

pub fn gem_board(ctrl: Controller) -> gtk::Box {
    let board = vertical(8);
    board.set_widget_name("active-skill-editor");
    board.append(&super::skill_list(ctrl.clone()));
    let deck = vertical(0);
    board.append(&deck);
    let redraw: Rc<dyn Fn()> = {
        let deck = deck.downgrade();
        let ctrl = ctrl.clone();
        Rc::new(move || {
            let Some(deck) = deck.upgrade() else { return };
            let draft = ctrl.snapshot();
            let catalog = Catalog::new(ctrl.release());
            let slots = draft.skill_slots(&catalog);
            super::replace(&deck, &summary(&ctrl, draft, slots));
        })
    };
    redraw();
    ctrl.on_workspace_edit(&redraw);
    board.connect_map(move |_| redraw());
    board
}

fn checked_hound(
    ctrl: &Controller,
    catalog: &Catalog<'_>,
) -> Option<builds::drafts::hound_grant::HoundGrant> {
    let tree = ctrl.tree_data().ok()?;
    let route = ctrl.ordinary().ok()?;
    builds::drafts::hound_grant::HoundGrant::checked(
        &tree,
        &ctrl.class,
        &ctrl.ascendancy,
        &route,
        catalog,
    )
}

fn checked_granted_command(
    ctrl: &Controller,
    catalog: &Catalog<'_>,
    id: &str,
) -> Option<builds::drafts::granted_command::GrantedCommand> {
    let tree = ctrl.tree_data().ok()?;
    let route = ctrl.ordinary().ok()?;
    builds::drafts::granted_command::GrantedCommand::checked(
        &tree,
        &ctrl.class,
        &ctrl.ascendancy,
        &route,
        catalog,
        id,
    )
}

fn summary(
    ctrl: &Controller,
    draft: Workspace,
    slots: builds::drafts::skill_slots::SkillSlots,
) -> gtk::Box {
    use builds::drafts::skill_slots::SlotState;
    let catalog = Catalog::new(ctrl.release());
    let card_deck = vertical(8);
    let cap = note(&format!(
        "Skill gem slots: {} / {} used",
        slots.used, slots.capacity
    ));
    cap.set_widget_name("draft-gem-capacity");
    card_deck.append(&cap);
    let active_set = match calc::skill_system::ActiveWeaponSet::try_from(draft.weapon_view) {
        Ok(set) => set,
        Err(message) => {
            card_deck.append(&note(message));
            return card_deck;
        }
    };
    if slots.used > 0 {
        card_deck.append(&note(match active_set {
            calc::skill_system::ActiveWeaponSet::I => "Skill calculations · Weapon Set I",
            calc::skill_system::ActiveWeaponSet::II => "Skill calculations · Weapon Set II",
        }));
    }
    if let Some(action) = super::default_weapon_view::card_for(&draft, ctrl.release()) {
        card_deck.append(&action);
    }
    if slots.used == 0 {
        card_deck.append(&note("No skill groups selected."));
    }
    card_deck.append(&note("Click a main gem or support socket to edit. Support sockets are planned slots, not a readout of in-game unlocks."));
    card_deck.add_css_class("skill-browser");
    let flow = crate::skill_layout::Rows::grid(4);
    flow.set_widget_name("skill-groups");
    let selection = gtk::Stack::new();
    selection.set_hhomogeneous(false);
    selection.set_vhomogeneous(false);
    selection.set_valign(gtk::Align::Start);
    selection.set_widget_name("skill-inspector");
    let left = vertical(8);
    left.append(&flow);
    let order = crate::skill_layout::Rows::wrap(false);
    let order_box = vertical(4);
    order_box.append(&ui::style("GEM ORDER", "kicker"));
    order_box.append(&order);
    left.append(&order_box);
    let view = ctrl.gem_view.clone();
    let decks = Rc::new(RefCell::new(Vec::<gtk::glib::WeakRef<gtk::Stack>>::new()));
    let collapse = gtk::Button::with_label(if view.compact.get() {
        "Expand skills"
    } else {
        "Collapse skills"
    });
    collapse.set_halign(gtk::Align::Start);
    collapse.set_widget_name("skill-collapse");
    collapse.add_css_class("skill-browser-action");
    collapse.connect_clicked({
        let view = view.clone();
        let decks = decks.clone();
        move |button| {
            let short = !view.compact.get();
            view.compact.set(short);
            button.set_label(if short {
                "Expand skills"
            } else {
                "Collapse skills"
            });
            for deck in decks.borrow().iter().filter_map(|d| d.upgrade()) {
                deck.set_visible_child_name(if short { "compact" } else { "expanded" });
            }
        }
    });
    card_deck.append(&collapse);
    let selected = Selection::default();
    let groups = draft.loadout.groups();
    let selected_index = view
        .selected
        .borrow()
        .as_ref()
        .and_then(|id| {
            groups.iter().position(|g| {
                g.gem() == id
                    && !builds::drafts::hound_grant::is_hound(g.gem())
                    && !builds::drafts::granted_command::is_grant(g.gem(), &catalog)
            })
        })
        .or_else(|| {
            groups.iter().position(|g| {
                !builds::drafts::hound_grant::is_hound(g.gem())
                    && !builds::drafts::granted_command::is_grant(g.gem(), &catalog)
            })
        })
        .unwrap_or(0);
    let diagnostics = draft.loadout.validate(&catalog);
    let hound_route = ctrl.ordinary().ok().filter(|route| {
        route
            .ascendancy
            .contains(app_core::ascendancy_grants::HOUND_NODE)
    });
    let class_grant_route = ctrl.ordinary().ok().filter(|r| {
        !r.ascendancy.is_empty()
            && catalog
                .granted_command_gem_ids()
                .is_ok_and(|ids| !ids.is_empty())
    });
    let item_grants = draft.item_grant_views(draft.weapon_view, &catalog);
    let items = (!groups.is_empty()
        || hound_route.is_some()
        || class_grant_route.is_some()
        || !item_grants.is_empty())
    .then(|| ctrl.calculation_equipment(&draft));
    if let Some(result) = &items {
        match result {
            Ok(equipment) => {
                if let Some(line) = equipment.ownership_note() {
                    let label = note(line);
                    label.set_widget_name("skill-ownership-note");
                    card_deck.append(&label);
                }
            }
            Err(error) => {
                let label = note(&format!("Skill calculations unavailable: {error}"));
                label.set_widget_name("skill-ownership-unavailable");
                card_deck.append(&label);
            }
        }
    }
    let active_modifiers = if slots.used == 0
        && hound_route.is_none()
        && class_grant_route.is_none()
        && item_grants.is_empty()
    {
        Ok(Default::default())
    } else {
        ctrl.skill_modifiers(&draft)
    };
    if let Err(error) = &active_modifiers {
        card_deck.append(&note(&format!("Passive modifiers unavailable: {error}")));
    }
    for (i, group) in groups.iter().enumerate() {
        if builds::drafts::hound_grant::is_hound(group.gem())
            || builds::drafts::granted_command::is_grant(group.gem(), &catalog)
        {
            continue;
        }
        let card = ui::card("skill-browser-tile");
        let panel = ui::card("skill-browser-inspector");
        panel.append(&ui::style("SELECTED GEM", "kicker"));
        let name = catalog
            .gem_label(group.gem(), false)
            .unwrap_or_else(|| group.gem().into());
        let target = GemSelection {
            id: group.gem().into(),
            index: i,
            view: view.clone(),
        };
        let is_bind = group.gem() == builds::drafts::BIND_SPECTRE;
        let bound = is_bind.then(|| draft.bound_spectre()).flatten();
        let monster = bound.and_then(|id| catalog::spectres::load().ok()?.lookup(id));
        let main = socket_button(
            ctrl,
            Socket::Main(i),
            Some((group.gem(), &name)),
            None,
            false,
        );
        if i == selected_index {
            main.add_css_class("active-build");
            *selected.borrow_mut() = main.downgrade();
        }
        card.append(&main);
        let panel_header = gtk::Box::new(gtk::Orientation::Horizontal, 9);
        panel_header.append(&badge(Some(group.gem()), &name, 38));
        let words = vertical(4);
        words.append(&ui::title(&name));
        panel_header.append(&words);
        panel.append(&panel_header);
        let minimum = catalog.planned_gem_minimum(group.gem());
        let shown_level = group.level();
        let legal_level = shown_level.filter(|&n| minimum.is_none_or(|min| n >= min));
        let level_text = match (shown_level, minimum, legal_level) {
            (Some(n), _, Some(_)) => format!("Base gem level {n}"),
            (Some(n), Some(min), None) => {
                format!("Base gem level {n} is below minimum {min} · edit gem")
            }
            (None, Some(min), _) => {
                format!("Level {min} preview · click the gem to record its actual level")
            }
            _ => "Base gem level not recorded · click the gem to set it".into(),
        };
        let level_caption = note(&level_text);
        level_caption.set_widget_name(&format!("draft-gem-level-{i}"));
        words.append(&level_caption);
        if slots.rows[i] == SlotState::Equipped
            && let Some(base) = legal_level.or(minimum.filter(|_| shown_level.is_none()))
        {
            let text = requirement_label(
                group.gem(),
                base,
                catalog.skill_detail(group.gem()).as_ref(),
            )
            .unwrap_or_else(|| "No verified equip requirements at this base level".into());
            let requirement = note(&text);
            requirement.set_widget_name(&format!("draft-gem-requirements-{i}"));
            words.append(&requirement);
        }
        for detail in catalog.patched_skill_lines(group.gem()) {
            let caption = note(&detail);
            caption.set_widget_name("draft-skill-patch-detail");
            panel.append(&caption);
        }
        if slots.rows[i] != SlotState::Equipped {
            panel.append(&note(match slots.rows[i] {
                SlotState::Overflow => {
                    "Not equipped · no free skill slot. Saved with its supports."
                }
                SlotState::Duplicate => {
                    "Not equipped · duplicate skill gem. Saved with its supports."
                }
                SlotState::GrantedSkill => "Not equipped · cannot occupy a main skill slot.",
                SlotState::Equipped => unreachable!(),
            }));
        }
        let socket_deck = gtk::Stack::new();
        socket_deck.set_hhomogeneous(false);
        socket_deck.set_vhomogeneous(false);
        let expanded = vertical(3);
        let icons = crate::skill_layout::Rows::wrap(false);
        let count = group.supports().len();
        for j in 0..loadout::MAX_LINKS_PER_GROUP {
            let id = group.supports().get(j);
            let name = id.map(|id| catalog.gem_label(id, true).unwrap_or_else(|| id.into()));
            let why = if let Some(id) = id {
                Some(match &diagnostics {
                    Ok(list) if list.iter().any(|e| e.group == i && e.support == *id) => {
                        "Compatibility not verified"
                    }
                    Ok(_) => "Catalogue link allowed",
                    Err(_) => "Build validation failed",
                })
            } else if j > count {
                Some("Fill the preceding planned socket first.")
            } else if j >= 2 {
                Some("Plan extra support · in-game unlock not recorded")
            } else {
                None
            };
            let gem = id
                .zip(name.as_ref())
                .map(|(id, name)| (id.as_str(), name.as_str()));
            for compact in [false, true] {
                let b = socket_button(ctrl, Socket::Support(i, j), gem, why, compact);
                b.set_sensitive(
                    id.is_some()
                        || (j == count
                            && count + group.linked_skills().len() < loadout::MAX_LINKS_PER_GROUP
                            && slots.rows[i] == SlotState::Equipped),
                );
                on_select(&b, &selection, &selected, &main, &target);
                if compact {
                    b.set_widget_name("");
                    icons.add(&b);
                } else {
                    expanded.append(&b);
                }
            }
        }
        socket_deck.add_named(&expanded, Some("expanded"));
        socket_deck.add_named(&icons, Some("compact"));
        socket_deck.set_visible_child_name(if view.compact.get() {
            "compact"
        } else {
            "expanded"
        });
        decks.borrow_mut().push(socket_deck.downgrade());
        card.append(&socket_deck);
        if let Some(role) = catalog.linked_skill_host(group.gem()) {
            let editable = slots.rows[i] == SlotState::Equipped;
            let gear = items
                .as_ref()
                .filter(|_| editable && active_modifiers.is_ok())
                .and_then(|equipment| equipment.as_ref().ok())
                .map(app_core::workspace_equipment::WorkspaceEquipment::context);
            panel.append(&linked_skill_panel(
                ctrl, i, group, &catalog, role, editable, gear,
            ));
        }
        let mut remnant_rank = None;
        let mut current_command = None;
        let mut damage = None;
        let mut level_badge = None;
        if is_bind {
            panel.append(&spectre_panel(
                ctrl,
                &draft,
                slots.rows[i] == SlotState::Equipped,
            ));
            damage = monster.map(|row| row.name.clone());
        }
        if slots.rows[i] == SlotState::Equipped
            && let Some(rule) = catalog.reservation_rule(group.gem())
        {
            panel.append(&reservation_controls(ctrl, &draft, group.gem(), rule));
        }
        if slots.rows[i] == SlotState::Equipped
            && let Ok(passives) = &active_modifiers
            && let Some(Ok(items)) = &items
            && let Some(level) = legal_level.or(minimum.filter(|_| shown_level.is_none()))
            && let Some(detail) = catalog.skill_detail(group.gem())
        {
            let links_verified = diagnostics
                .as_ref()
                .is_ok_and(|list| !list.iter().any(|entry| entry.group == i));
            let exact = group
                .supports()
                .iter()
                .map(|id| {
                    (
                        id.clone(),
                        catalog.gem_label(id, true).unwrap_or_else(|| id.clone()),
                        catalog.support_detail(id),
                    )
                })
                .collect::<Vec<_>>();
            let skill = group.gem().to_owned();
            let roster = shown_level.and_then(|_| {
                app_core::skills::workspace_minion_count(&draft, active_set, &catalog, &skill)
            });
            let project = |options| {
                let links = exact
                    .iter()
                    .map(|(id, name, detail)| calc::skill_resources::Support {
                        id,
                        name,
                        detail: detail.as_ref(),
                    })
                    .collect::<Vec<_>>();
                calc::skill_system::evaluate_group_with_options(
                    &skill,
                    calc::skill_system::Input {
                        detail: &detail,
                        base: u64::from(level),
                        equipment: items.context(),
                        links: links_verified.then_some(links.as_slice()),
                        passives,
                    },
                    options,
                )
            };
            let mut result = project(calc::minions::MinionOptions::default());
            current_command = result.minion_command.clone();
            if let (Some(roster), Ok(report)) = (&roster, &mut result.damage) {
                roster.attach(report);
            }
            let prefers_catalog = result.prefers_catalog();
            let coverage = result.coverage();
            let mut projected = result.catalog;
            if shown_level.is_none() {
                projected.resources.isolated_ward_addition = None;
            }
            if shown_level.is_some() && links_verified && detail["state"] == "released" && !is_bind
            {
                level_badge = ui::GemLevelBadge::from_rank(
                    u64::from(level),
                    &projected.rank,
                    (!prefers_catalog)
                        .then(|| result.damage.as_ref().ok())
                        .flatten(),
                );
            }
            if shown_level.is_some() {
                ui::curse_evidence(&panel, &skill, projected.rank.effective);
                remnant_rank = links_verified.then_some(projected.rank.effective);
            }
            if is_bind {
                ui::timing_evidence(&panel, &projected.action_timing);
                panel.append(&skill_numbers(i, &detail, level, &projected.resources));
                let bound = bound.map(str::to_owned);
                let summon = catalog.skill_detail(calc::spectre_projectile::SUMMON);
                let is_projectile = bound
                    .as_deref()
                    .and_then(calc::spectre_projectile::action_id)
                    .is_some();
                let items = items.clone();
                let passives = passives.clone();
                let spectral = move |options| {
                    if shown_level.is_none() {
                        return Err("Record the Bind Spectre base gem level to calculate a hit.");
                    }
                    let links = exact
                        .iter()
                        .map(|(id, name, detail)| calc::skill_resources::Support {
                            id,
                            name,
                            detail: detail.as_ref(),
                        })
                        .collect::<Vec<_>>();
                    let mut report = app_core::skills::bound_spectre_action(
                        &skill,
                        bound.as_deref(),
                        summon.as_ref(),
                        &calc::skill_system::Input {
                            detail: &detail,
                            base: u64::from(level),
                            equipment: items.context(),
                            links: links_verified.then_some(links.as_slice()),
                            passives: &passives,
                        },
                        options,
                    )?;
                    if !is_projectile && let Some(roster) = &roster {
                        roster.attach(&mut report);
                    }
                    Ok(report)
                };
                let card = ui::card("skill-browser-calc");
                card.append(&ui::title(if is_projectile {
                    "Bound Spectre · Basic Projectile Spell"
                } else {
                    "Bound Spectre · Basic Attack"
                }));
                match spectral(calc::minions::MinionOptions::default()) {
                    Ok(report) => {
                        if shown_level.is_some() && links_verified {
                            level_badge = ui::GemLevelBadge::from_rank(
                                u64::from(level),
                                &projected.rank,
                                Some(&report),
                            );
                        }
                        damage = ui::damage_headline(&report);
                        ui::minion_condition_preview(&card, None, false, move |out, options| {
                            if let Ok(report) = spectral(options) {
                                let result = vertical(4);
                                result.set_widget_name(&format!("draft-gem-calculation-{i}"));
                                result.append(&note(&format!(
                                    "{} · Effective gem level {}",
                                    report.name, report.effective_level
                                )));
                                for part in &report.parts {
                                    ui::render_part(&result, part);
                                }
                                ui::sources(&result, &report.sources, "Calculation sources");
                                out.append(&result);
                            }
                        });
                    }
                    Err(reason) => {
                        let status = note(reason);
                        status.set_widget_name(&format!("draft-gem-calculation-unavailable-{i}"));
                        card.append(&status);
                    }
                }
                panel.append(&card);
            } else {
                let report = result.damage;
                let calc = ui::card("skill-browser-calc");
                calc.append(&ui::title(
                    if report.as_ref().is_ok_and(|r| {
                        matches!(
                            r.actor,
                            calc::damage::Actor::Minion | calc::damage::Actor::DemonMagus
                        )
                    }) {
                        "Calculated minion damage"
                    } else {
                        "Skill damage"
                    },
                ));
                damage = projected
                    .repeatable
                    .as_ref()
                    .map(ui::repeatable_headline)
                    .or_else(|| {
                        projected
                            .parts
                            .iter()
                            .find_map(|p| p.timed_dot)
                            .map(ui::timed_dot_headline)
                    })
                    .or_else(|| report.as_ref().ok().and_then(ui::damage_headline));
                let scope = note(coverage.caption());
                scope.set_widget_name("skill-calculation-coverage");
                calc.append(&scope);
                if !links_verified {
                    calc.append(&note(
                        "Unverified support links are excluded from this calculation.",
                    ));
                }
                if report
                    .as_ref()
                    .is_ok_and(|r| r.actor == calc::damage::Actor::Minion)
                {
                    let passives = passives.clone();
                    let items = items.clone();
                    // The command must follow the same live scenario as its owning minion.
                    // Do not leave a second, baseline-only command panel outside the preview.
                    current_command = None;
                    ui::minion_condition_preview(
                        &calc,
                        calc::minions::minion_base_rage_cap(&detail),
                        detail["sourceMinionIceArmour"]["schema"] == 1,
                        move |out, options| {
                            let links = exact
                                .iter()
                                .map(|(id, name, detail)| calc::skill_resources::Support {
                                    id,
                                    name,
                                    detail: detail.as_ref(),
                                })
                                .collect::<Vec<_>>();
                            let mut fresh = calc::skill_system::evaluate_group_with_options(
                                &skill,
                                calc::skill_system::Input {
                                    detail: &detail,
                                    base: u64::from(level),
                                    equipment: items.context(),
                                    links: links_verified.then_some(links.as_slice()),
                                    passives: &passives,
                                },
                                options,
                            );
                            if let (Some(roster), Ok(report)) = (&roster, &mut fresh.damage) {
                                roster.attach(report);
                            }
                            let prefer = fresh.prefers_catalog();
                            let command = fresh.minion_command.take();
                            out.append(&skill_result(
                                i,
                                &detail,
                                level,
                                fresh.damage,
                                &fresh.catalog,
                                prefer,
                            ));
                            if let Some(command) = command {
                                out.append(&ui::minion_command_view::current_command_body(
                                    &command,
                                ));
                            }
                        },
                    );
                } else {
                    calc.append(&skill_result(
                        i,
                        &detail,
                        level,
                        report,
                        &projected,
                        prefers_catalog,
                    ));
                }
                panel.append(&calc);
            }
        } else if slots.rows[i] == SlotState::Equipped && active_modifiers.is_err() {
            let card = ui::card("skill-browser-calc");
            let status = note(
                "Skill calculation unavailable until the active passive route can be verified.",
            );
            status.set_widget_name(&format!("draft-gem-calculation-unavailable-{i}"));
            card.append(&status);
            panel.append(&card);
        } else if !is_bind {
            let calc = ui::card("skill-browser-calc");
            calc.append(&ui::title("Skill damage"));
            calc.append(&note(
                "No calculation for this slot. Equip the gem and record a legal base level.",
            ));
            panel.append(&calc);
        }
        ui::herald_evidence(
            &panel,
            group.gem(),
            legal_level
                .filter(|_| slots.rows[i] == SlotState::Equipped)
                .map(u64::from),
            ctrl.release(),
        );
        ui::secondary_trigger_evidence(
            &panel,
            group.gem(),
            legal_level
                .filter(|_| slots.rows[i] == SlotState::Equipped)
                .map(u64::from),
            ctrl.release(),
        );
        ui::staged_release_evidence(
            &panel,
            group.gem(),
            legal_level
                .filter(|_| slots.rows[i] == SlotState::Equipped)
                .map(u64::from),
            ctrl.release(),
            items
                .as_ref()
                .and_then(|items| items.as_ref().ok())
                .map(app_core::workspace_equipment::WorkspaceEquipment::context),
        );
        if let Some(command) = &current_command {
            panel.append(&ui::minion_command_view::current_command_body(command));
        } else {
            let historical = catalog
                .skill_detail(group.gem())
                .is_some_and(|d| d.get("sourceRequirements").is_none());
            ui::minion_command_evidence(
                &panel,
                group.gem(),
                legal_level
                    .filter(|_| historical && slots.rows[i] == SlotState::Equipped)
                    .map(u64::from),
                ctrl.release(),
            );
        }
        ui::remnant_evidence(
            &panel,
            group.gem(),
            remnant_rank,
            group.supports().iter().map(String::as_str),
        );
        let facts = match (shown_level, minimum, legal_level) {
            (Some(level), _, Some(_)) => format!("Base Lv {level}"),
            (None, Some(level), _) => format!("Base Lv {level} preview"),
            (Some(level), _, None) => format!("Base Lv {level} · invalid"),
            _ => "Level not recorded".into(),
        };
        if let Some(rank) = &level_badge {
            rank.inspector(&words);
        }
        main.set_child(Some(&ui::gem_header(
            &badge(Some(group.gem()), &name, 29),
            &name,
            &facts,
            damage.as_deref(),
            level_badge.as_ref(),
        )));
        selection.add_named(&panel, Some(&i.to_string()));
        on_select(&main, &selection, &selected, &main, &target);
        let jump = gtk::Button::new();
        jump.add_css_class("skill-browser-socket");
        jump.set_widget_name(&format!("draft-gem-order-{i}"));
        jump.set_child(Some(&badge(Some(group.gem()), &name, 23)));
        jump.set_tooltip_text(Some(&name));
        jump.update_property(&[gtk::accessible::Property::Label(&name)]);
        on_select(&jump, &selection, &selected, &main, &target);
        order.add(&jump);
        flow.add(&card);
    }
    if groups.iter().any(|g| {
        !builds::drafts::hound_grant::is_hound(g.gem())
            && !builds::drafts::granted_command::is_grant(g.gem(), &catalog)
    }) {
        selection.set_visible_child_name(&selected_index.to_string());
    } else {
        order_box.set_visible(false);
        let empty = ui::card("skill-browser-inspector");
        empty.append(&ui::style("SELECTED GEM", "kicker"));
        empty.append(&note(
            "Add a skill gem to see its details and calculations.",
        ));
        selection.add_named(&empty, Some("empty"));
    }
    for i in 0..slots.capacity.saturating_sub(slots.used) {
        let card = ui::card("skill-browser-tile");
        let b = socket_button(ctrl, Socket::Main(groups.len()), None, None, false);
        b.set_widget_name(&format!("draft-empty-main-{i}"));
        card.append(&b);
        flow.add(&card);
    }
    card_deck.append(&ui::grid_with_inspector(&left, &selection));
    // Class grants do not consume the nine ordinary skill slots. This is the
    // same report used by saved-build reads and the condition engine.
    if let Some(route) = hound_route
        && let Ok(tree) = ctrl.tree_data()
        && let Some(Ok(items)) = &items
        && let Ok(passives) = &active_modifiers
        && let Some(grant) = app_core::skills::workspace_hound_grant(
            &draft,
            &tree,
            &route,
            &catalog,
            items.context(),
            passives,
        )
    {
        let card = ui::card("skill-browser-calc");
        card.set_widget_name("draft-hound-grant");
        let header = gtk::Box::new(gtk::Orientation::Horizontal, 9);
        header.append(&badge(
            Some(app_core::ascendancy_grants::HOUND_GEM),
            "Summon Infernal Hound",
            38,
        ));
        header.append(&ui::title("Summon Infernal Hound · Ascendancy grant"));
        card.append(&header);
        card.append(&note(&format!(
            "0 base Spirit · Granted roster capacity {} · No ordinary skill slot",
            grant.capacity
        )));
        if let Some(base) = grant.base {
            card.append(&note(&format!("Base rank {base} from character level")));
        } else {
            card.append(&note(
                "Set the build's character level to calculate the granted skill rank.",
            ));
        }
        let saved_group = draft.hound_group_index().map(|i| &groups[i]);
        let links = saved_group.map_or(&[][..], |g| g.supports());
        let sockets = crate::skill_layout::Rows::wrap(false);
        for slot in 0..loadout::MAX_LINKS_PER_GROUP {
            let gem = links
                .get(slot)
                .and_then(|id| catalog.gem_label(id, true).map(|name| (id, name)));
            let button = socket_button(
                ctrl,
                Socket::HoundSupport(slot),
                gem.as_ref().map(|(id, name)| (id.as_str(), name.as_str())),
                None,
                false,
            );
            button.set_sensitive(slot <= links.len());
            sockets.add(&button);
        }
        card.append(&sockets);
        let row = gtk::Box::new(gtk::Orientation::Horizontal, 6);
        row.append(&label(
            "Planned active Hounds in this weapon set (-1 = unknown)",
        ));
        let count = gtk::SpinButton::with_range(-1., grant.capacity as f64, 1.);
        count.set_widget_name("draft-hound-count");
        count.set_numeric(true);
        count.set_value(
            draft
                .reservation_count(draft.weapon_view, app_core::ascendancy_grants::HOUND_GEM)
                .filter(|n| u64::from(*n) <= grant.capacity)
                .map_or(-1., f64::from),
        );
        let save = gtk::Button::with_label("Save count");
        save.set_widget_name("draft-hound-count-save");
        let status = note("");
        let c = ctrl.clone();
        let field = count.clone();
        let message = status.clone();
        let set = draft.weapon_view;
        save.connect_clicked(move |_| {
            field.update();
            let value = field.value_as_int();
            let result = c.edit(|w, cat| {
                if w.weapon_view != set {
                    return Err("Active weapon set changed; reopen this editor.".into());
                }
                let proof = checked_hound(&c, cat).ok_or("Allocate the exact Hound grant.")?;
                w.record_hound_count(proof, set, u16::try_from(value).ok(), cat)
            });
            if let Err(e) = result {
                message.set_text(&e.to_string());
            }
        });
        row.append(&count);
        row.append(&save);
        card.append(&row);
        card.append(&status);
        if let Some(report) = grant.damage {
            card.append(&note(&format!(
                "Effective level {} · Basic action",
                report.effective_level
            )));
            for part in &report.parts {
                ui::render_part(&card, part);
            }
            ui::render_minion_roster(&card, &report);
            ui::target_reports(&card, &report.parts);
            ui::sources(&card, &report.sources, "Calculation sources");
        } else if grant.base.is_some() {
            card.append(&note(
                "No verified basic-action report for the saved grant.",
            ));
        }
        card.append(&note(
            "Capacity is not an active count. Command and innate Ignite coverage remain separate.",
        ));
        card_deck.append(&card);
    }
    if let Some(route) = class_grant_route
        && let Ok(tree) = ctrl.tree_data()
        && let Some(Ok(items)) = &items
        && let Ok(passives) = &active_modifiers
    {
        for view in app_core::skills::workspace_granted_commands(
            &draft,
            &tree,
            &ctrl.class,
            &ctrl.ascendancy,
            &route,
            app_core::skills::GrantedCommandContext {
                catalog: &catalog,
                equipment: items.context(),
                passives,
                options: calc::minions::MinionOptions {
                    character_attributes: ctrl.store.load_campaign(ctrl.id).ok().and_then(
                        |campaign| {
                            app_core::skills::workspace_command_attributes(
                                &draft,
                                &ctrl.release,
                                &ctrl.class,
                                &ctrl.ascendancy,
                                Some(&route.to_json()),
                                campaign.as_ref().map(|(_, v)| v),
                            )
                        },
                    ),
                    ..Default::default()
                },
            },
        ) {
            let id = view.grant.gem().to_owned();
            let name = catalog.gem_label(&id, false).unwrap_or_else(|| id.clone());
            let card = ui::card("skill-browser-calc");
            card.set_widget_name(&format!("draft-granted-command-{}", view.grant.node()));
            let header = gtk::Box::new(gtk::Orientation::Horizontal, 9);
            header.append(&badge(Some(&id), &name, 38));
            header.append(&ui::title(&format!("{name} · Ascendancy grant")));
            card.append(&header);
            card.append(&note(&format!(
                "Owning summon: {} · no ordinary gem slot",
                catalog
                    .gem_label(view.grant.owner_gem(), false)
                    .unwrap_or_else(|| view.grant.owner_gem().to_owned())
            )));
            if let Some(base) = view.base {
                card.append(&note(&format!("Base rank {base} from character level")));
            } else {
                card.append(&note(
                    "Set the build's character level to derive grant rank.",
                ));
            }
            if let Ok(index) = view.grant.group_index(&draft) {
                let links = index.map_or(&[][..], |i| groups[i].supports());
                let sockets = crate::skill_layout::Rows::wrap(false);
                for slot in 0..loadout::MAX_LINKS_PER_GROUP {
                    let gem = links
                        .get(slot)
                        .and_then(|id| catalog.gem_label(id, true).map(|name| (id, name)));
                    let button = socket_button_owned(
                        ctrl,
                        Socket::GrantedCommandSupport(slot),
                        gem.as_ref().map(|(id, name)| (id.as_str(), name.as_str())),
                        None,
                        false,
                        None,
                        Some(id.clone()),
                    );
                    button.set_sensitive(slot <= links.len());
                    sockets.add(&button);
                }
                card.append(&sockets);
            } else {
                card.append(&note("Duplicate saved grant groups; edit unavailable."));
            }
            if let Some(report) = view.damage {
                if let Some(command) = &report.minion_command {
                    card.append(&ui::minion_command_view::current_command_body(command));
                }
                ui::sources(&card, &report.sources, "Calculation sources");
            } else {
                card.append(&note("No independently verified damage component for this saved command; a utility action is not a zero hit."));
                if let Some(detail) = catalog.skill_detail(&id)
                    && let Some(description) =
                        detail["sourceGrantedCommand"]["actionSource"]["description"].as_str()
                    && !description.is_empty()
                {
                    card.append(&note(description));
                }
            }
            card_deck.append(&card);
        }
    }
    for grant in item_grants {
        let card = ui::card("skill-browser-calc");
        card.set_widget_name("draft-item-grant");
        let header = gtk::Box::new(gtk::Orientation::Horizontal, 9);
        header.append(&badge(Some(&grant.owner.skill_id), &grant.skill_name, 38));
        header.append(&ui::title(&format!(
            "{} · Item-granted skill",
            grant.skill_name
        )));
        card.append(&header);
        card.append(&note(&format!(
            "{} · {} · no ordinary gem slot",
            grant.item_name,
            grant.owner.slot.key()
        )));
        let rank_row = gtk::Box::new(gtk::Orientation::Horizontal, 6);
        rank_row.append(&label("Recorded effective skill rank (0 = unknown)"));
        let rank = gtk::SpinButton::with_range(0., 40., 1.);
        rank.set_numeric(true);
        rank.set_value(f64::from(grant.rank.unwrap_or(0)));
        rank.set_widget_name("draft-item-grant-rank");
        rank_row.append(&rank);
        let save = gtk::Button::with_label("Save rank");
        save.set_widget_name("draft-item-grant-rank-save");
        rank_row.append(&save);
        card.append(&rank_row);
        let status = note("");
        card.append(&status);
        let (c, owner, field, msg) = (
            ctrl.clone(),
            grant.owner.clone(),
            rank.clone(),
            status.clone(),
        );
        save.connect_clicked(move |_| {
            field.update();
            let value = field.value_as_int();
            if let Err(e) = c.edit(|w, r| {
                w.record_item_grant_rank(&owner, (value > 0).then_some(value as u8), r)
            }) {
                msg.set_text(&e.to_string());
            }
        });
        let sockets = crate::skill_layout::Rows::wrap(false);
        for slot in 0..loadout::MAX_LINKS_PER_GROUP {
            let gem = grant
                .supports
                .get(slot)
                .and_then(|id| catalog.gem_label(id, true).map(|name| (id, name)));
            let button = socket_button_owned(
                ctrl,
                Socket::ItemGrantSupport(slot),
                gem.as_ref().map(|(id, name)| (id.as_str(), name.as_str())),
                None,
                false,
                Some(grant.owner.clone()),
                None,
            );
            button.set_sensitive(slot <= grant.supports.len());
            sockets.add(&button);
        }
        card.append(&sockets);
        if !grant.unique_action {
            card.append(&note("Identical active skill instances have ambiguous ownership; combined damage is not inferred."));
        } else if let Some(Ok(items)) = &items
            && let Ok(passives) = &active_modifiers
            && let Some(report) = app_core::skills::workspace_item_grant_damage(
                &grant,
                &catalog,
                items.context(),
                passives,
            )
        {
            card.append(&note(&format!(
                "Recorded effective rank {}",
                report.effective_level
            )));
            for part in &report.parts {
                ui::render_part(&card, part);
            }
            if let Some(command) = &report.minion_command {
                card.append(&ui::minion_command_view::current_command_body(command));
            }
            ui::target_reports(&card, &report.parts);
            ui::sources(&card, &report.sources, "Calculation sources");
        } else {
            card.append(&note("Record the effective skill rank for this exact equipped item. No rank or damage is assumed."));
        }
        card_deck.append(&card);
    }
    equipped_companion_panel::append(&card_deck, ctrl, &draft, &catalog);
    card_deck
}

type Selection = Rc<RefCell<gtk::glib::WeakRef<gtk::Button>>>;
#[derive(Clone)]
struct GemSelection {
    id: String,
    index: usize,
    view: Rc<ViewState>,
}

fn on_select(
    b: &gtk::Button,
    stack: &gtk::Stack,
    selected: &Selection,
    main: &gtk::Button,
    target: &GemSelection,
) {
    let target = target.clone();
    let (stack, main) = (stack.downgrade(), main.downgrade());
    let selected = selected.clone();
    b.connect_clicked(move |_| {
        if let (Some(stack), Some(main)) = (stack.upgrade(), main.upgrade()) {
            target.view.selected.replace(Some(target.id.clone()));
            stack.set_visible_child_name(&target.index.to_string());
            if let Some(previous) = selected.borrow().upgrade() {
                previous.remove_css_class("active-build");
            }
            main.add_css_class("active-build");
            *selected.borrow_mut() = main.downgrade();
        }
    });
}

// Keep each in-game component distinct (e.g. Blade Plunge's Blood Ground
// damage is damage over time, not an ordinary weapon hit or encounter DPS).
fn skill_numbers(
    index: usize,
    detail: &Value,
    level: u8,
    resources: &calc::skill_resources::Report,
) -> gtk::Box {
    let source = vertical(4);
    let list = vertical(4);
    let rows = gtk::Expander::new(Some("Pinned gem stats and resource details"));
    rows.set_child(Some(&list));
    let key = level.to_string();
    let mut displayed = false;
    let mut caption_used = false;
    let mut ward_supplied = false;
    for action in &resources.actions {
        displayed = true;
        list.append(&label(&action.name));
        let display_cost_summary = !caption_used;
        for cost in &action.costs {
            let text = resource_cost_label(cost);
            if matches!(cost.key.as_str(), "Ward" | "WardPerMinute" | "WardPercent") {
                ward_supplied = true;
                let caption = note(&format!("{} · {text}", action.name));
                if !caption_used {
                    caption.set_widget_name(&format!("draft-gem-base-cost-{index}"));
                    caption_used = true;
                }
                source.append(&caption);
            } else if display_cost_summary {
                // Both upfront Mana and Mana/min belong to one channelled
                // action. Neither unit should be hidden in the expander.
                let caption = note(&text);
                if !caption_used {
                    caption.set_widget_name(&format!("draft-gem-base-cost-{index}"));
                    caption_used = true;
                }
                source.append(&caption);
            }
            list.append(&note(&text));
            if let Some(value) = cost.mana_with_supports {
                list.append(&note(&format!(
                    "With checked support costs: {value:.0} Mana/use · before gear and passives"
                )));
            }
        }
        if let Some(spirit) = action.spirit {
            let scope = if action.per_entity { " per summon" } else { "" };
            let text = format!("Base Spirit reservation: {spirit}{scope}");
            if !caption_used {
                let caption = note(&text);
                caption.set_widget_name(&format!("draft-gem-base-cost-{index}"));
                source.append(&caption);
                caption_used = true;
            }
            list.append(&note(&text));
            if let Some(value) = action.spirit_with_supports {
                list.append(&note(&format!(
                    "With checked supports: {value:.4} Spirit{scope} · before reservation efficiency and final rounding"
                )));
            }
            list.append(&note("Not counted as active automatically."));
        }
    }
    if ward_supplied {
        let scope = note(
            "Runic Ward is separate from Mana and Spirit. Base action costs only; see Character Stats for verified Ward capacity and regeneration. Total cost and ability to cast are not calculated. Zero base cost does not prove a free action.",
        );
        scope.set_widget_name(&format!("draft-gem-ward-scope-{index}"));
        source.append(&scope);
    }
    if let Some(ward) = &resources.isolated_ward_addition {
        let projection = note(&format!(
            "{} · +{} Runic Ward/use from {} ({}% of {} Life and {} Mana, rounded separately). Linked base costs only · PoB v0.26.0; excludes character modifiers.",
            ward.action, ward.extra, ward.support, ward.percent, ward.life, ward.mana
        ));
        projection.set_widget_name(&format!("draft-gem-ward-addition-{index}"));
        source.append(&projection);
        displayed = true;
    }
    for (topic, excluded) in [
        ("Cost effects not included", &resources.unavailable_cost),
        (
            "Reservation effects not included",
            &resources.unavailable_reservation,
        ),
    ] {
        if displayed && !excluded.is_empty() {
            list.append(&note(&format!("{topic}: {}", excluded.join(", "))));
        }
    }
    for evidence in &resources.sources {
        list.append(&note(evidence));
    }
    for effect in detail["effects"].as_array().into_iter().flatten() {
        let row = &effect["levels"][&key];
        let mut lines = effect["always"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(Value::as_str)
            .filter(|s| !s.trim().is_empty())
            .map(crate::clean_game_text)
            .collect::<Vec<_>>();
        for sub in row["effects"].as_array().into_iter().flatten() {
            let text = sub["lines"]
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(Value::as_str)
                .filter(|s| !s.trim().is_empty())
                .map(crate::clean_game_text)
                .collect::<Vec<_>>();
            if !text.is_empty() {
                if let Some(name) = sub["set"].as_str().filter(|s| !s.is_empty()) {
                    lines.push(format!("{}: {}", title_component(name), text.join(" · ")));
                } else {
                    lines.extend(text);
                }
            }
        }
        if !lines.is_empty() {
            displayed = true;
            if let Some(name) = effect["name"].as_str() {
                list.append(&label(name));
            }
            for line in lines {
                list.append(&note(&line));
            }
        }
    }
    if displayed {
        let provenance = note(&format!("Pinned game data · base gem level {level}"));
        provenance.set_widget_name(&format!("draft-gem-base-source-{index}"));
        list.prepend(&provenance);
        source.append(&rows);
    }
    source
}

fn reservation_controls(
    ctrl: &Controller,
    draft: &Workspace,
    id: &str,
    rule: builds::drafts::spirit_plan::Rule,
) -> gtk::Box {
    use builds::drafts::spirit_plan::{MAX_RECORDED_COPIES, Mode, Scope};
    let controls = vertical(4);
    let set = draft.weapon_view;
    let mode = rule.mode;
    let heading = if rule.scope == Scope::BothSets {
        "SPIRIT PLAN · BOTH WEAPON SETS".to_owned()
    } else {
        format!("SPIRIT PLAN · SET {}", if set == 2 { "II" } else { "I" })
    };
    let heading = ui::style(&heading, "kicker");
    heading.set_widget_name("draft-spirit-scope");
    controls.append(&heading);
    let states = if mode == Mode::Ambiguous {
        &["Not recorded", "Inactive"][..]
    } else {
        &["Not recorded", "Inactive", "Active"][..]
    };
    let choice = gtk::DropDown::from_strings(states);
    choice.set_widget_name("draft-spirit-activation");
    choice.update_property(&[gtk::accessible::Property::Label(
        "Recorded Spirit activation",
    )]);
    let recorded = draft.checked_reservation_count(set, id, rule.scope);
    if let Err(reason) = recorded {
        controls.append(&note(reason));
    }
    let stored = recorded.ok().flatten();
    choice.set_selected(stored.map_or(0, |count| if count == 0 { 1 } else { 2 }));
    controls.append(&choice);
    let copies = gtk::SpinButton::with_range(0.0, f64::from(MAX_RECORDED_COPIES), 1.0);
    copies.set_numeric(true);
    copies.set_widget_name("draft-spirit-copies");
    copies.update_property(&[gtk::accessible::Property::Label("Recorded active copies")]);
    copies.set_value(f64::from(stored.unwrap_or(0)));
    if mode == Mode::PerEntity {
        controls.append(&note(
            "Enter the active copy count. This does not assume or calculate a roster cap.",
        ));
        controls.append(&copies);
        copies.set_sensitive(choice.selected() == 2);
        let field = copies.downgrade();
        choice.connect_selected_notify(move |s| {
            if let Some(field) = field.upgrade() {
                field.set_sensitive(s.selected() == 2);
            }
        });
    } else if mode == Mode::Ambiguous {
        controls.append(&note(
            "This skill’s exact reservation action is not modeled. It can only be marked inactive.",
        ));
    }
    let status = note("Planning record only; it does not change the game.");
    let apply = gtk::Button::with_label("Save Spirit state");
    apply.set_widget_name("draft-spirit-save");
    let (choice, copies, response) = (choice.downgrade(), copies, status.clone());
    let ctrl = ctrl.clone();
    let id = id.to_owned();
    apply.connect_clicked(move |_| {
        let Some(choice) = choice.upgrade() else {
            return;
        };
        let count = match choice.selected() {
            0 => None,
            1 => Some(0),
            2 if mode == Mode::Single => Some(1),
            2 if mode == Mode::PerEntity && copies.value_as_int() > 0 => {
                Some(copies.value_as_int() as u16)
            }
            _ => {
                response.set_text("Enter a positive recorded count before saving Active.");
                return;
            }
        };
        match ctrl.edit(|draft, catalogue| {
            if draft.weapon_view != set {
                return Err("The selected weapon set changed. Reopen this skill.".into());
            }
            draft.record_reservation(set, &id, count, catalogue)
        }) {
            Ok(()) => response.set_text("Spirit state saved."),
            Err(reason) => response.set_text(&reason.to_string()),
        }
    });
    controls.append(&apply);
    controls.append(&status);
    controls
}

fn requirement_label(id: &str, level: u8, detail: Option<&serde_json::Value>) -> Option<String> {
    let entry = calc::gem_requirements::equip_from_detail(id, detail?, level)?;
    let mut limits = Vec::new();
    if entry.character_level != 0 {
        limits.push(format!("level {}", entry.character_level));
    }
    for (name, value) in ["Str", "Dex", "Int"].into_iter().zip(entry.attributes) {
        if value > 0 {
            limits.push(format!("{value} {name}"));
        }
    }
    if limits.is_empty() {
        Some("No individual equip requirements".into())
    } else {
        Some(format!(
            "Requires {} (base level {level})",
            limits.join(", ")
        ))
    }
}

fn resource_cost_label(cost: &calc::skill_resources::Cost) -> String {
    let key = cost.key.as_str();
    if key == calc::skill_resources::MANA_FLASK_CHARGES {
        return format!("Base cost: {} Mana Flask charges/use", cost.base);
    }
    let (unit, rate) = key
        .strip_suffix("PerMinute")
        .map_or((key, false), |u| (u, true));
    let (unit, percent) = unit
        .strip_suffix("Percent")
        .map_or((unit, false), |u| (u, true));
    let unit = match unit {
        "ES" => "Energy Shield",
        "Ward" => "Runic Ward",
        other => other,
    };
    let value = cost.base;
    let p = if percent { "%" } else { "" };
    if rate {
        format!("Base cost: {value}{p} {unit}/min ({:.2}{p}/s)", value / 60.)
    } else if key == "Ward" {
        format!("Base cost: {value} Runic Ward/use")
    } else {
        format!("Base cost: {value}{p} {unit}")
    }
}

fn skill_result(
    index: usize,
    detail: &Value,
    level: u8,
    report: std::result::Result<calc::damage::SkillReport, &'static str>,
    projected: &calc::skill_system::Report,
    prefer_catalog: bool,
) -> gtk::Box {
    use calc::damage::DpsKind;
    let out = vertical(5);
    if prefer_catalog {
        out.append(&catalog_results(index, level, projected));
    } else {
        match report {
            Ok(report) => {
                let headline = vertical(3);
                headline.set_widget_name(&format!("draft-gem-calculation-{index}"));
                let effective = format!(
                    "{} · {} · Effective gem level {}",
                    report.name,
                    ui::actor(&report.actor),
                    report.effective_level
                );
                headline.append(&ui::style(&effective, "skill-browser-caption"));
                for part in &report.parts {
                    ui::render_part(&headline, part);
                }
                ui::render_minion_roster(&headline, &report);
                out.append(&headline);
                ui::target_reports(&out, &report.parts);
                if report.group_id == "Metadata/Items/Gems/SkillGemBladePlunge"
                    && report.parts.len() == 1
                    && report.parts[0].dps_kind == Some(DpsKind::BaseDamageOverTime)
                {
                    out.append(&note(
                    "No Plunge hit: this weapon set needs a two-handed sword with known base damage.",
                ));
                }
                ui::sources(&out, &report.sources, "Calculation sources");
            }
            Err(reason) => {
                let status = note(reason);
                status.set_widget_name(&format!("draft-gem-calculation-unavailable-{index}"));
                out.append(&status);
            }
        }
    }
    if let Some(result) = projected.repeatable.as_ref() {
        ui::render_repeatable(&out, result, &format!("repeatable-player-hit-dps-{index}"));
    }
    ui::timing_evidence(&out, &projected.action_timing);
    out.append(&skill_numbers(index, detail, level, &projected.resources));
    out
}

fn catalog_results(index: usize, base: u8, report: &calc::skill_system::Report) -> gtk::Box {
    use calc::catalog_skill::{Activity, IntrinsicDamage};
    let out = vertical(4);
    let head = vertical(4);
    head.set_widget_name(&format!("draft-gem-calculation-{index}"));
    if report.rank.effective != u64::from(base) {
        head.append(&note(&format!(
            "Effective gem level {}",
            report.rank.effective
        )));
    }
    let rest = vertical(4);
    let mut target_hits = Vec::new();
    for (i, row) in report.parts.iter().enumerate() {
        let activity = match row.activity {
            Activity::MinionCommand => "minion command",
            Activity::MinionCreation => "minion creation",
            Activity::ProxyCreation | Activity::ProxyUse => "proxy",
            Activity::Triggered => "triggered",
            Activity::Attack => "attack",
            Activity::Spell => "spell",
            Activity::Other => "skill effect",
        };
        let effect = title_component(&row.component);
        let value = match row.amount {
            IntrinsicDamage::Hit { element, low, high } => {
                if let Some([a, b]) = row.hit_subtotal {
                    format!("{a:.2}–{b:.2} hit subtotal ({low:.2}–{high:.2} base {element:?})")
                } else {
                    format!("{low:.2}–{high:.2} base {element:?} damage/hit")
                }
            }
            IntrinsicDamage::BaseContribution { element, low, high } => {
                format!("{low:.2}–{high:.2} {element:?} base contribution")
            }
            IntrinsicDamage::DamageOverTime {
                element,
                per_second,
            } => match row.dot_subtotal {
                Some(amount) => {
                    format!("{amount:.2} {element:?} damage/s while applied ({per_second:.2} base)")
                }
                None => format!("{per_second:.2} base {element:?} damage/s"),
            },
        };
        let text = if !effect.is_empty() && effect != row.action {
            format!("{} · {effect} ({activity}): {value}", row.action)
        } else {
            format!("{} ({activity}): {value}", row.action)
        };
        if let IntrinsicDamage::Hit { low, high, .. } = row.amount {
            target_hits.push(ui::TargetPreviewHit {
                name: if effect.is_empty() || effect == row.action {
                    row.action.clone()
                } else {
                    format!("{} · {effect}", row.action)
                },
                before: row.hit_subtotal.unwrap_or([low, high]),
                parts: row.typed_damage.clone(),
            });
        }
        if let Some(v) = row.scheduled_hit {
            ui::render_scheduled_hit(if i < 2 { &head } else { &rest }, v);
        }
        if let Some(v) = row.timed_dot {
            ui::render_timed_dot(if i < 2 { &head } else { &rest }, v);
        } else if i < 2 {
            head.append(&note(&text));
        } else {
            rest.append(&note(&text));
        }
    }
    head.append(&note("Alternates shown separately. Verified direct modifiers only; no assumed Area scope, overlap, crit or full build DPS."));
    out.append(&head);
    ui::target_preview(&out, target_hits);
    for line in &report.rank.sources {
        rest.append(&note(line));
    }
    for line in &report.subtotal_sources {
        rest.append(&note(line));
    }
    if rest.first_child().is_some() {
        let expander = gtk::Expander::new(Some("Other components and calculation sources"));
        expander.set_child(Some(&rest));
        out.append(&expander);
    }
    out
}

fn title_component(raw: &str) -> String {
    let mut title = String::new();
    let mut lower = false;
    for ch in raw.chars() {
        if lower && ch.is_ascii_uppercase() {
            title.push(' ');
        }
        title.push(ch);
        lower = ch.is_ascii_lowercase();
    }
    title
}

fn badge(id: Option<&str>, name: &str, edge: i32) -> gtk::Widget {
    if let Some(art) = id.and_then(builds::gem_picker::artwork) {
        let path = if art.starts_with("assets/") {
            art.to_owned()
        } else {
            format!("assets/{art}")
        };
        if let Some(p) = crate::catalog_art::picture_scaled(&path, name, edge, edge * 2)
            .and_then(|p| p.paintable())
        {
            return crate::catalog_art::contained(p, edge).upcast();
        }
    }
    ui::empty_socket(id.is_none(), name, edge)
}

fn socket_button(
    ctrl: &Controller,
    socket: Socket,
    gem: Option<(&str, &str)>,
    why: Option<&str>,
    compact: bool,
) -> gtk::Button {
    socket_button_owned(ctrl, socket, gem, why, compact, None, None)
}
fn socket_button_owned(
    ctrl: &Controller,
    socket: Socket,
    gem: Option<(&str, &str)>,
    why: Option<&str>,
    compact: bool,
    item_owner: Option<builds::drafts::item_grants::Owner>,
    class_owner: Option<String>,
) -> gtk::Button {
    let b = gtk::Button::new();
    let is_main = matches!(socket, Socket::Main(_));
    let name = gem.map(|(_, n)| n).unwrap_or(match socket {
        Socket::Main(_) => "Empty skill slot",
        Socket::Support(_, slot)
        | Socket::HoundSupport(slot)
        | Socket::ItemGrantSupport(slot)
        | Socket::GrantedCommandSupport(slot)
            if slot >= 2 =>
        {
            "Plan a support socket"
        }
        Socket::Support(_, _)
        | Socket::HoundSupport(_)
        | Socket::ItemGrantSupport(_)
        | Socket::GrantedCommandSupport(_) => "Empty support socket",
    });
    if is_main {
        b.add_css_class("skill-browser-gem-button");
    }
    match socket {
        Socket::Main(i) => b.set_widget_name(&format!("draft-main-gem-{i}")),
        Socket::Support(i, j) => b.set_widget_name(&format!("draft-gem-socket-{i}-{j}")),
        Socket::HoundSupport(j) => b.set_widget_name(&format!("draft-hound-socket-{j}")),
        Socket::GrantedCommandSupport(j) => {
            b.set_widget_name(&format!("draft-granted-command-socket-{j}"))
        }
        Socket::ItemGrantSupport(j) => b.set_widget_name(&format!("draft-item-grant-socket-{j}")),
    }
    b.update_property(&[gtk::accessible::Property::Label(name)]);
    let edge = if is_main {
        28
    } else if compact {
        22
    } else {
        24
    };
    if is_main {
        let art = badge(gem.map(|(id, _)| id), name, edge);
        b.set_child(Some(&ui::socket_row(&art, Some(name))));
    } else {
        let face = match gem {
            Some((id, _)) => ui::filled_socket(&badge(Some(id), name, edge - 5), name, edge),
            None => ui::empty_socket(true, name, edge),
        };
        face.set_widget_name("skill-socket-badge");
        ui::install_socket_control(&b, &face, name, compact);
    }
    b.set_tooltip_text(why.or(Some(name)));
    let ctrl = ctrl.clone();
    b.connect_clicked(move |b| {
        if let Some(host) = b.root().and_downcast::<gtk::Window>() {
            picker_with_owner(
                &host,
                ctrl.clone(),
                socket,
                item_owner.clone(),
                class_owner.clone(),
            );
        }
    });
    b
}

fn observed_energy_preview() -> gtk::Expander {
    let section = gtk::Expander::new(Some("Events before the next trigger"));
    section.set_widget_name("linked-skill-observed-energy");
    let body = vertical(4);
    section.set_child(Some(&body));
    body.append(&note("Enter actual Energy values for this setup. This counts equal, qualifying events to the first trigger only; it does not estimate seconds, successful procs or DPS."));
    let grid = gtk::Grid::builder()
        .column_spacing(8)
        .row_spacing(4)
        .build();
    let mut fields = Vec::new();
    for (row, title) in [
        "Actual maximum Energy",
        "Current Energy",
        "Energy gained per event",
    ]
    .into_iter()
    .enumerate()
    {
        let entry = gtk::Entry::new();
        entry.set_widget_name(&format!("meta-observed-energy-{row}"));
        entry.update_property(&[gtk::accessible::Property::Label(title)]);
        grid.attach(&label(title), 0, row as i32, 1, 1);
        grid.attach(&entry, 1, row as i32, 1, 1);
        fields.push(entry);
    }
    body.append(&grid);
    let status = note("Enter all three Energy values. Enter 0 explicitly when empty.");
    status.set_widget_name("meta-observed-energy-result");
    let inputs: Vec<_> = fields.iter().map(|e| e.downgrade()).collect();
    let weak = status.downgrade();
    let redraw = Rc::new(move || {
        let Some(status) = weak.upgrade() else { return };
        let observed: Option<Vec<_>> = inputs
            .iter()
            .map(|entry| calc::meta_energy::parse_observed_energy(entry.upgrade()?.text().as_str()))
            .collect();
        let Some(values) = observed else {
            status.set_text("Enter valid non-negative Energy values with up to two decimals.");
            return;
        };
        match calc::meta_energy::events_until_threshold(values[0], values[1], values[2]) {
            Some(0) => status.set_text("Already at the entered Energy threshold."),
            Some(n) => status.set_text(&format!(
                "{n} qualifying {} until the first trigger.",
                if n == 1 { "event" } else { "events" }
            )),
            None => status.set_text(
                "Maximum and gain must be positive; current Energy cannot exceed the maximum.",
            ),
        }
    });
    for input in fields {
        let redraw = redraw.clone();
        input.connect_changed(move |_| redraw());
    }
    body.append(&status);
    section
}

fn observed_ailment_energy_preview(
    rank: u64,
    profile: calc::meta_energy::EventProfile,
) -> gtk::Expander {
    use calc::meta_energy::{AilmentEvent, parse_observed_energy};
    let section = gtk::Expander::new(Some("Energy from one observed Ailment"));
    section.set_widget_name("meta-ailment-energy");
    let body = vertical(4);
    section.set_child(Some(&body));
    body.append(&note(&format!(
        "Base gem rank {rank}: {}% increased Energy gained. No quality, support modifiers, rounding or frequency applied.",
        profile.increased_energy
    )));
    if let Some(cap) = profile.manual_base_cap {
        body.append(&note(&format!(
            "Manual invocation · base stored Energy cap {cap}. This is not the cost to invoke."
        )));
    }
    body.append(&note("Select one event your skill hit caused while this Meta gem was active. The enemy's Power must already be known."));
    let action = gtk::DropDown::from_strings(&[
        "Select observed event…",
        "Froze one enemy",
        "Shocked one enemy",
    ]);
    action.set_widget_name("meta-ailment-event");
    let input = gtk::Entry::new();
    input.set_widget_name("meta-ailment-power");
    input.set_placeholder_text(Some("Observed enemy Power"));
    input.set_input_purpose(gtk::InputPurpose::Number);
    input.update_property(&[gtk::accessible::Property::Label("Observed enemy Power")]);
    let status = note("No Energy calculated without an event and its enemy Power.");
    status.set_widget_name("meta-ailment-result");
    body.append(&action);
    body.append(&input);
    body.append(&status);
    let redraw = Rc::new({
        let action = action.downgrade();
        let input = input.downgrade();
        let status = status.downgrade();
        move || {
            let Some((action, (input, status))) =
                action.upgrade().zip(input.upgrade().zip(status.upgrade()))
            else {
                return;
            };
            let event = match action.selected() {
                1 => Some(AilmentEvent::Freeze),
                2 => Some(AilmentEvent::Shock),
                _ => None,
            };
            let value = event
                .zip(parse_observed_energy(input.text().as_str()))
                .and_then(|(event, power)| profile.energy_before_rounding(event, power));
            status.set_text(&value.map_or_else(
                || "No Energy calculated without an event and positive enemy Power.".into(),
                |value| format!("{value:.4} Energy before rounding from this one event. No trigger or DPS inferred."),
            ));
        }
    });
    let event_changed = redraw.clone();
    action.connect_selected_notify(move |_| event_changed());
    input.connect_changed(move |_| redraw());
    section
}

fn linked_skill_panel(
    ctrl: &Controller,
    group_index: usize,
    group: &loadout::SkillGroup,
    catalog: &Catalog<'_>,
    role: loadout::LinkedRole,
    editable: bool,
    gear: Option<calc::skill_system::GearContext<'_>>,
) -> gtk::Box {
    let panel = ui::card("skill-browser-calc");
    panel.set_widget_name("linked-skill-panel");
    let actor = match role {
        loadout::LinkedRole::Triggered => "Triggered",
        loadout::LinkedRole::Proxy => "Proxy",
    };
    panel.append(&ui::title(&format!("{actor} skill sockets")));
    let used = group.supports().len() + group.linked_skills().len();
    panel.append(&note(&format!("{used} / {} shared sockets used. Linked skills do not use a top-level skill slot and are not self-cast DPS.", loadout::MAX_LINKS_PER_GROUP)));
    if let Some(energy) = app_core::skills::meta_base_energy(
        group.gem(),
        group
            .linked_skills()
            .iter()
            .map(|s| (s.gem.as_str(), s.level)),
        ctrl.release(),
    ) {
        let activation = if energy.automatic_at_threshold {
            "automatic at threshold"
        } else {
            "manual invocation"
        };
        let row = note(&format!(
            "Base Energy from linked cast times: {:.2} · {activation}. Total cast-time modifiers and event frequency are not included.",
            energy.energy
        ));
        row.set_widget_name("linked-skill-base-energy");
        panel.append(&row);
        if energy.automatic_at_threshold {
            panel.append(&observed_energy_preview());
        }
        if let Some((rank, profile)) = group.level().map(u64::from).and_then(|rank| {
            let parent = catalog.skill_detail(group.gem())?;
            Some((
                rank,
                calc::meta_energy::ailment_event_profile(group.gem(), &parent, rank)?,
            ))
        }) {
            panel.append(&observed_ailment_energy_preview(rank, profile));
        }
    }
    for (slot, child) in group.linked_skills().iter().enumerate() {
        let name = catalog
            .gem_label(&child.gem, false)
            .unwrap_or_else(|| child.gem.clone());
        let row = crate::skill_layout::Rows::wrap(false);
        let change = gtk::Button::with_label(&format!("{name} · Base Lv {}", child.level));
        change.set_widget_name(&format!("linked-skill-edit-{slot}"));
        change.set_sensitive(editable);
        let controller = ctrl.clone();
        let parent = group.gem().to_owned();
        change.connect_clicked(move |b| {
            if let Some(host) = b.root().and_downcast::<gtk::Window>() {
                linked_skill_picker(&host, controller.clone(), group_index, slot, parent.clone());
            }
        });
        row.add(&change);
        panel.append(&row);
        if let Some(result) = gear.and_then(|selected| {
            app_core::skills::linked_proxy_hit(group.gem(), child, selected, ctrl.release())
        }) {
            let evidence = ui::card("skill-browser-calc");
            evidence.set_widget_name(&format!("linked-proxy-hit-{slot}"));
            evidence.append(&note("Totem weapon-base hit · socketed gem rank only"));
            match result {
                Ok(report) => {
                    for hit in report.parts {
                        evidence.append(&note(&format!(
                            "{}: {:.0}–{:.0} / hit",
                            hit.name, hit.minimum, hit.maximum
                        )));
                    }
                    evidence.append(&note(
                        "No wearer modifiers, supports, activation or combat rate assumed.",
                    ));
                    let sources = gtk::Expander::new(Some("Totem hit sources"));
                    let details = vertical(4);
                    for source in report.sources {
                        details.append(&note(&source));
                    }
                    sources.set_child(Some(&details));
                    panel.append(&sources);
                }
                Err(reason) => evidence.append(&note(reason)),
            }
            panel.append(&evidence);
        }

        if let Some(detail) = catalog.skill_detail(&child.gem)
            && let Ok(raw) = calc::catalog_skill::evaluate(&detail, u64::from(child.level))
        {
            let timings: Vec<_> = raw.actions.iter().filter_map(|a| a.timing()).collect();
            ui::timing_evidence(&panel, &timings);
            let detail = gtk::Expander::new(Some("Linked skill base hit evidence"));
            let body = vertical(4);
            for action in raw.actions {
                for part in action.components {
                    for item in part.damage {
                        if let calc::catalog_skill::IntrinsicDamage::Hit { element, low, high } =
                            item
                        {
                            body.append(&note(&format!(
                                "{} · {}: {low:.2}–{high:.2} base {element:?} hit",
                                action.name,
                                title_component(&part.label)
                            )));
                        }
                    }
                }
            }
            if body.first_child().is_some() {
                body.append(&note("Unmodified values only. Trigger frequency, actor bonuses and overlap are not inferred."));
                detail.set_child(Some(&body));
                panel.append(&detail);
            }
        }
    }
    let add = gtk::Button::with_label("Link an active skill…");
    add.set_widget_name("linked-skill-add");
    add.set_sensitive(editable && used < loadout::MAX_LINKS_PER_GROUP);
    add.set_halign(gtk::Align::Start);
    let slot = group.linked_skills().len();
    let controller = ctrl.clone();
    let parent = group.gem().to_owned();
    add.connect_clicked(move |b| {
        if let Some(host) = b.root().and_downcast::<gtk::Window>() {
            linked_skill_picker(&host, controller.clone(), group_index, slot, parent.clone());
        }
    });
    panel.append(&add);
    panel
}

fn linked_skill_picker(
    host: &gtk::Window,
    ctrl: Controller,
    group: usize,
    slot: usize,
    parent: String,
) {
    type Choice = (String, String, u8);
    let dialog = gtk::Window::builder()
        .transient_for(host)
        .modal(true)
        .title("Link an active skill")
        .default_width(500)
        .build();
    dialog.set_widget_name("linked-skill-picker");
    dialog.add_css_class("planner-app");
    let body = content();
    body.append(&heading("Link an active skill"));
    body.append(&note(
        "Only exact compatible active gems are listed. This uses one of the parent's sockets.",
    ));
    let query = gtk::SearchEntry::builder()
        .placeholder_text("Search for a compatible skill")
        .build();
    query.set_widget_name("linked-skill-query");
    body.append(&query);
    let select = gtk::DropDown::from_strings(&[]);
    select.set_widget_name("linked-skill-results");
    body.append(&select);
    let level = gtk::SpinButton::with_range(1., 20., 1.);
    level.set_widget_name("linked-skill-level");
    body.append(&label("Base gem level"));
    body.append(&level);
    let status = note("");
    body.append(&status);
    let save = gtk::Button::with_label("Save link");
    save.set_widget_name("linked-skill-save");
    save.add_css_class("suggested-action");
    body.append(&save);
    let clear = gtk::Button::with_label("Remove link");
    clear.set_widget_name("linked-skill-remove");
    body.append(&clear);
    let existing = ctrl
        .snapshot()
        .loadout
        .groups()
        .get(group)
        .filter(|g| g.gem() == parent)
        .and_then(|g| g.linked_skills().get(slot))
        .cloned();
    clear.set_visible(existing.is_some());
    dialog.set_child(Some(&body));
    let choices = Rc::new(RefCell::new(Vec::<Choice>::new()));
    let tune_level = {
        let (choices, level, save, existing) = (
            choices.clone(),
            level.clone(),
            save.clone(),
            existing.clone(),
        );
        move |select: &gtk::DropDown| {
            let choices = choices.borrow();
            let selected = choices.get(select.selected() as usize);
            save.set_sensitive(selected.is_some());
            if let Some((id, _, min)) = selected {
                level.set_range(f64::from(*min), 20.);
                level.set_value(f64::from(
                    existing
                        .as_ref()
                        .filter(|e| &e.gem == id)
                        .map_or(*min, |e| e.level),
                ));
            }
        }
    };
    select.connect_selected_notify(tune_level.clone());
    let update = {
        let (ctrl, parent, select, choices, save, status) = (
            ctrl.clone(),
            parent.clone(),
            select.downgrade(),
            choices.clone(),
            save.downgrade(),
            status.downgrade(),
        );
        let tune = tune_level.clone();
        move |query: &gtk::SearchEntry| {
            let (Some(select), Some(save), Some(status)) =
                (select.upgrade(), save.upgrade(), status.upgrade())
            else {
                return;
            };
            let query = query.text();
            let catalog = Catalog::new(ctrl.release());
            let state = ctrl.snapshot();
            let list = if state
                .loadout
                .groups()
                .get(group)
                .is_none_or(|g| g.gem() != parent)
            {
                Vec::new()
            } else {
                catalog::search_gems(ctrl.release(), Module::Skills, &query)
                    .unwrap_or_default()
                    .into_iter()
                    .filter_map(|entry| {
                        let min = catalog.planned_gem_minimum(&entry.id)?;
                        state
                            .loadout
                            .set_linked_skill(group, slot, &entry.id, min, &catalog)
                            .ok()?;
                        Some((entry.id, entry.name, min))
                    })
                    .collect()
            };
            let labels: Vec<_> = list
                .iter()
                .map(|(_, name, min)| format!("{name} · min Lv {min}"))
                .collect();
            let strings: Vec<_> = labels.iter().map(String::as_str).collect();
            let empty = list.is_empty();
            choices.replace(list);
            select.set_model(Some(&gtk::StringList::new(&strings)));
            select.set_selected(if empty { gtk::INVALID_LIST_POSITION } else { 0 });
            tune(&select);
            status.set_text(if empty {
                "No verified compatible active skills found."
            } else {
                ""
            });
            save.set_sensitive(!empty);
        }
    };
    if let Some(child) = existing.as_ref() {
        let catalog = Catalog::new(ctrl.release());
        if let Some(name) = catalog.gem_label(&child.gem, false) {
            query.set_text(&name);
        }
    }
    query.connect_changed(update.clone());
    update(&query);
    for (button, removing) in [(&save, false), (&clear, true)] {
        let (ctrl, select, level, choices, dialog, status, parent) = (
            ctrl.clone(),
            select.clone(),
            level.clone(),
            choices.clone(),
            dialog.downgrade(),
            status.clone(),
            parent.clone(),
        );
        button.connect_clicked(move |_| {
            let selected = choices
                .borrow()
                .get(select.selected() as usize)
                .map(|p| p.0.clone());
            let selected_level = level.value_as_int() as u8;
            let changed = ctrl.edit(|w, catalog| {
                if w.loadout
                    .groups()
                    .get(group)
                    .is_none_or(|g| g.gem() != parent)
                {
                    return Err("The parent skill changed. Reopen this socket.".into());
                }
                w.loadout = if removing {
                    w.loadout.remove_linked_skill(group, slot, catalog)?
                } else {
                    let gem = selected.as_deref().ok_or("Select a compatible skill.")?;
                    w.loadout
                        .set_linked_skill(group, slot, gem, selected_level, catalog)?
                };
                Ok(())
            });
            match changed {
                Ok(()) => {
                    if let Some(dialog) = dialog.upgrade() {
                        dialog.close();
                    }
                }
                Err(e) => status.set_text(&e.to_string()),
            }
        });
    }
    dialog.present();
    query.grab_focus();
}

fn spectre_panel(ctrl: &Controller, draft: &Workspace, equipped: bool) -> gtk::Box {
    let panel = ui::card("skill-browser-calc");
    panel.append(&ui::title("Bound Spectre"));
    let data = match catalog::spectres::load() {
        Ok(data) => data,
        Err(error) => {
            panel.append(&note(error));
            return panel;
        }
    };
    if let Some(row) = draft.bound_spectre().and_then(|id| data.lookup(id)) {
        let caption = ui::style(
            &format!("{} · {} base Spirit", row.name, row.spirit),
            "skill-browser-result",
        );
        caption.set_widget_name("bound-spectre-summary");
        panel.append(&caption);
        let details = gtk::Expander::new(Some("Spectre details and recorded actions"));
        details.set_child(Some(&note(&crate::spectre_view::render_detail(data, row))));
        panel.append(&details);
    } else {
        let caption = note("No monster bound. Choose which Spectre this gem summons.");
        caption.set_widget_name("bound-spectre-summary");
        panel.append(&caption);
    }
    let choose = gtk::Button::with_label(if draft.bound_spectre().is_some() {
        "Change Spectre…"
    } else {
        "Choose Spectre…"
    });
    choose.set_widget_name("choose-bound-spectre");
    choose.set_halign(gtk::Align::Start);
    choose.set_sensitive(equipped);
    let ctrl = ctrl.clone();
    choose.connect_clicked(move |b| {
        if let Some(host) = b.root().and_downcast::<gtk::Window>() {
            spectre_picker(&host, ctrl.clone());
        }
    });
    panel.append(&choose);
    panel
}

fn spectre_picker(host: &gtk::Window, ctrl: Controller) {
    use catalog::spectres::{Order, Spectre};
    let Ok(data) = catalog::spectres::load() else {
        return;
    };
    let old = ctrl.snapshot().bound_spectre().map(str::to_owned);
    let dialog = gtk::Window::builder()
        .transient_for(host)
        .modal(true)
        .title("Choose Spectre")
        .default_width(620)
        .default_height(420)
        .build();
    dialog.set_widget_name("bind-spectre-picker");
    dialog.add_css_class("planner-app");
    let body = content();
    body.append(&heading("Choose Spectre"));
    body.append(&note("Search the pinned monster catalogue. This changes only this build’s planned Bind Spectre gem."));
    let search = gtk::SearchEntry::builder()
        .placeholder_text("Search name, family, location or ID")
        .build();
    search.set_widget_name("bind-spectre-query");
    body.append(&search);
    let results = gtk::DropDown::from_strings(&[]);
    results.set_widget_name("bind-spectre-results");
    results.update_property(&[gtk::accessible::Property::Label("Matching Spectres")]);
    let factory = gtk::SignalListItemFactory::new();
    factory.connect_setup(|_, object| {
        if let Some(item) = object.downcast_ref::<gtk::ListItem>() {
            let text = gtk::Label::new(None);
            text.set_ellipsize(gtk::pango::EllipsizeMode::End);
            text.set_max_width_chars(55);
            text.set_xalign(0.0);
            item.set_child(Some(&text));
        }
    });
    factory.connect_bind(|_, object| {
        if let Some(item) = object.downcast_ref::<gtk::ListItem>()
            && let Some(text) = item.child().and_downcast::<gtk::Label>()
            && let Some(value) = item.item().and_downcast::<gtk::StringObject>()
        {
            text.set_text(&value.string());
        }
    });
    results.set_factory(Some(&factory));
    results.set_list_factory(Some(&factory));
    body.append(&results);
    let tally = note("");
    tally.set_widget_name("bind-spectre-count");
    body.append(&tally);
    let preview = note("");
    preview.set_widget_name("bind-spectre-preview");
    body.append(&preview);
    let status = note("");
    body.append(&status);
    let row = crate::skill_layout::Rows::wrap(false);
    let save = gtk::Button::with_label("Bind selected Spectre");
    save.set_widget_name("bind-spectre-save");
    save.add_css_class("suggested-action");
    row.add(&save);
    let clear = gtk::Button::with_label("Clear binding");
    clear.set_widget_name("bind-spectre-clear");
    clear.set_visible(old.is_some());
    row.add(&clear);
    let cancel = gtk::Button::with_label("Cancel");
    row.add(&cancel);
    body.append(&row);

    let choices = Rc::new(RefCell::new(Vec::<&'static Spectre>::new()));
    let shown = Rc::new(Cell::new(false));
    let refresh_preview: Rc<dyn Fn()> = {
        let (results, preview, save, choices, shown) = (
            results.downgrade(),
            preview.downgrade(),
            save.downgrade(),
            choices.clone(),
            shown.clone(),
        );
        Rc::new(move || {
            if shown.get() {
                return;
            }
            if let (Some(results), Some(preview), Some(save)) =
                (results.upgrade(), preview.upgrade(), save.upgrade())
            {
                let hits = choices.borrow();
                let picked = hits.get(results.selected() as usize);
                save.set_sensitive(picked.is_some());
                preview.set_text(
                    &picked
                        .map(|row| {
                            format!(
                                "{} · {} base Spirit\n{}\n{}",
                                row.name,
                                row.spirit,
                                row.locations.join(" · "),
                                row.id
                            )
                        })
                        .unwrap_or_else(|| "No matching monster selected.".into()),
                );
            }
        })
    };
    results.connect_selected_notify({
        let refresh = refresh_preview.clone();
        move |_| refresh()
    });
    let update = {
        let (results, tally, choices) = (results.downgrade(), tally.downgrade(), choices.clone());
        let refresh = refresh_preview.clone();
        move |query: &gtk::SearchEntry| {
            let (Some(results), Some(tally)) = (results.upgrade(), tally.upgrade()) else {
                return;
            };
            let text = query.text();
            let hits = data.search(&text, None, Order::Name);
            let labels = hits
                .iter()
                .map(|r| {
                    format!(
                        "{} · {} Spirit · {}",
                        r.name,
                        r.spirit,
                        r.id.rsplit('/').next().unwrap_or(&r.id)
                    )
                })
                .collect::<Vec<_>>();
            let preferred = if text.trim().is_empty() {
                old.as_ref()
                    .and_then(|id| hits.iter().position(|r| &r.id == id))
                    .map_or(gtk::INVALID_LIST_POSITION, |i| i as u32)
            } else if hits.is_empty() {
                gtk::INVALID_LIST_POSITION
            } else {
                0
            };
            shown.set(true);
            tally.set_text(&format!("{} matching Spectres", hits.len()));
            choices.replace(hits);
            results.set_model(Some(&gtk::StringList::new(
                &labels.iter().map(String::as_str).collect::<Vec<_>>(),
            )));
            results.set_selected(preferred);
            shown.set(false);
            refresh();
        }
    };
    update(&search);
    search.connect_changed(update);
    for (button, removing) in [(&save, false), (&clear, true)] {
        let (ctrl, results, choices, dialog, status) = (
            ctrl.clone(),
            results.clone(),
            choices.clone(),
            dialog.downgrade(),
            status.clone(),
        );
        button.connect_clicked(move |_| {
            let id = choices
                .borrow()
                .get(results.selected() as usize)
                .map(|row| row.id.as_str());
            if !removing && id.is_none() {
                return;
            }
            match ctrl.edit(|w, _| w.set_bound_spectre(if removing { None } else { id })) {
                Ok(()) => {
                    if let Some(dialog) = dialog.upgrade() {
                        dialog.close();
                    }
                }
                Err(error) => status.set_text(&error.to_string()),
            }
        });
    }
    let weak = dialog.downgrade();
    cancel.connect_clicked(move |_| {
        if let Some(dialog) = weak.upgrade() {
            dialog.close()
        }
    });
    dialog.set_child(Some(&scrolled(&body)));
    dialog.present();
    search.grab_focus();
}

#[cfg(test)]
fn picker(host: &gtk::Window, ctrl: Controller, socket: Socket) {
    picker_with_owner(host, ctrl, socket, None, None);
}
fn picker_with_owner(
    host: &gtk::Window,
    ctrl: Controller,
    socket: Socket,
    item_owner: Option<builds::drafts::item_grants::Owner>,
    class_owner: Option<String>,
) {
    let draft = ctrl.snapshot();
    let class_proof = class_owner
        .as_ref()
        .and_then(|id| checked_granted_command(&ctrl, &Catalog::new(ctrl.release()), id));
    if class_owner.is_some() && class_proof.is_none() {
        return;
    }
    let hound = matches!(socket, Socket::HoundSupport(_));
    let (main, group, link) = match socket {
        Socket::Main(group) => (true, group, None),
        Socket::Support(group, link) => (false, group, Some(link)),
        Socket::ItemGrantSupport(link) => (false, usize::MAX, Some(link)),
        Socket::GrantedCommandSupport(link) => (
            false,
            class_proof
                .as_ref()
                .and_then(|p| p.group_index(&draft).ok())
                .flatten()
                .unwrap_or(draft.loadout.groups().len()),
            Some(link),
        ),
        Socket::HoundSupport(link) => (
            false,
            draft
                .hound_group_index()
                .unwrap_or(draft.loadout.groups().len()),
            Some(link),
        ),
    };
    let old = draft.loadout.groups().get(group);
    let item_view = item_owner.as_ref().and_then(|owner| {
        draft
            .item_grant_views(draft.weapon_view, &Catalog::new(ctrl.release()))
            .into_iter()
            .find(|r| &r.owner == owner)
    });
    if item_owner.is_some() && item_view.is_none() {
        return;
    }
    let current_id = item_view
        .as_ref()
        .and_then(|r| link.and_then(|i| r.supports.get(i).cloned()))
        .or_else(|| {
            old.and_then(|g| {
                link.map_or(Some(g.gem()), |l| g.supports().get(l).map(String::as_str))
            })
            .map(str::to_owned)
        });
    let dlg = gtk::Window::builder()
        .transient_for(host)
        .modal(true)
        .title(if main {
            "Choose skill gem"
        } else {
            "Choose support gem"
        })
        .default_width(510)
        .resizable(false)
        .build();
    dlg.add_css_class("planner-app");
    dlg.set_widget_name("draft-socket-picker");
    let b = content();
    b.append(&heading(if main {
        "Main skill gem"
    } else {
        "Support gem"
    }));
    if let Some(l) = link
        && let Some(g) = old
    {
        let n = Catalog::new(ctrl.release())
            .gem_label(g.gem(), false)
            .unwrap_or_else(|| g.gem().into());
        b.append(&note(&format!("{n} · support socket {}", l + 1)));
        if l >= 2 {
            b.append(&note(
                "Planned extra support. The in-game unlock is not recorded.",
            ));
        }
    }
    if let Some(item) = &item_view {
        b.append(&note(&format!(
            "{} · {} · item-grant support socket {}",
            item.skill_name,
            item.item_name,
            link.unwrap() + 1
        )));
    }
    if hound && old.is_none() {
        b.append(&note("Summon Infernal Hound · allocated class grant"));
    }
    if main && old.is_some() {
        b.append(&note("Replacing the skill clears its existing supports. Keeping it only updates its base level."));
    }
    let search = gtk::SearchEntry::builder()
        .placeholder_text("Search exact catalogue names")
        .build();
    search.set_widget_name("draft-socket-picker-search");
    let result = gtk::DropDown::from_strings(&[]);
    result.set_widget_name("draft-socket-picker-results");
    result.update_property(&[gtk::accessible::Property::Label("Matching catalogue gems")]);
    let level = gtk::SpinButton::with_range(0., 20., 1.);
    level.set_numeric(true);
    level.set_widget_name("draft-socket-picker-level");
    b.append(&search);
    b.append(&result);
    let skill_patch = note("");
    skill_patch.set_widget_name("draft-picker-skill-patch-detail");
    skill_patch.set_visible(false);
    if main {
        b.append(&skill_patch);
    }
    if main {
        let row = gtk::Box::new(gtk::Orientation::Horizontal, 8);
        row.append(&label("Planned base level"));
        row.append(&level);
        b.append(&row);
    }
    let status = note("");
    b.append(&status);
    let buttons = gtk::Box::new(gtk::Orientation::Horizontal, 8);
    let apply = gtk::Button::with_label("Save gem");
    apply.add_css_class("suggested-action");
    apply.set_widget_name("draft-socket-picker-save");
    let clear = gtk::Button::with_label("Clear socket");
    clear.set_widget_name("draft-socket-picker-clear");
    clear.set_visible(current_id.is_some());
    if main && current_id.as_deref() == Some(builds::drafts::BIND_SPECTRE) {
        let choose = gtk::Button::with_label("Choose Spectre…");
        let (original, host, ctrl) = (dlg.downgrade(), host.downgrade(), ctrl.clone());
        choose.connect_clicked(move |_| {
            if let (Some(original), Some(host)) = (original.upgrade(), host.upgrade()) {
                original.close();
                spectre_picker(&host, ctrl.clone());
            }
        });
        buttons.append(&choose);
    }
    let cancel = gtk::Button::with_label("Cancel");
    buttons.append(&apply);
    buttons.append(&clear);
    buttons.append(&cancel);
    b.append(&buttons);
    dlg.set_child(Some(&b));
    let ids = Rc::new(RefCell::new(Vec::<catalog::GemMatch>::new()));
    let updating_search = Rc::new(Cell::new(false));
    let edited_level = ui::GemLevelEdit::watch(&level);
    let refresh_pick: Rc<dyn Fn(u32)> = {
        let widget = skill_patch.downgrade();
        let level = level.downgrade();
        let ids = ids.clone();
        let c = ctrl.clone();
        let current_id = current_id.clone();
        let current_level = old.and_then(|g| g.level());
        let shown_id = RefCell::new(None::<String>);
        Rc::new(move |selected| {
            if !main {
                return;
            }
            let (Some(widget), Some(level)) = (widget.upgrade(), level.upgrade()) else {
                return;
            };
            let ids = ids.borrow();
            let id = ids.get(selected as usize).map(|row| &row.id);
            let catalog = Catalog::new(c.release());
            let details = id
                .map(|id| catalog.patched_skill_lines(id))
                .unwrap_or_default()
                .join("\n");
            widget.set_visible(!details.is_empty());
            widget.set_text(&details);
            level.set_sensitive(id.is_some());
            if shown_id.borrow().as_ref() != id {
                let min = id.and_then(|id| catalog.planned_gem_minimum(id));
                let saved = (id.is_some() && current_id.as_ref() == id)
                    .then_some(current_level)
                    .flatten();
                // Choosing a gem sets its legal minimum, without silently
                // discarding a level that was explicitly typed in this dialog.
                edited_level.select(
                    &level,
                    f64::from(min.unwrap_or(0)),
                    20.,
                    f64::from(saved.or(min).unwrap_or(0)),
                );
                shown_id.replace(id.cloned());
            }
        })
    };
    {
        let refresh = refresh_pick.clone();
        let updating_search = updating_search.clone();
        result.connect_selected_notify(move |picker| {
            if !updating_search.get() {
                refresh(picker.selected());
            }
        });
    }
    let refresh: Rc<dyn Fn()> = {
        let (s, r, a, msg, c, ids, current_id) = (
            search.downgrade(),
            result.downgrade(),
            apply.downgrade(),
            status.downgrade(),
            ctrl.clone(),
            ids.clone(),
            current_id.clone(),
        );
        let refresh_pick = refresh_pick.clone();
        let item_owner = item_owner.clone();
        let class_owner = class_owner.clone();
        Rc::new(move || {
            let (Some(s), Some(r), Some(a), Some(msg)) =
                (s.upgrade(), r.upgrade(), a.upgrade(), msg.upgrade())
            else {
                return;
            };
            let q = s.text();
            let catalog = Catalog::new(c.release());
            let w = c.snapshot();
            let class_proof = class_owner
                .as_ref()
                .and_then(|id| checked_granted_command(&c, &catalog, id));
            let existing = if let Some(proof) = &class_proof {
                proof
                    .group_index(&w)
                    .ok()
                    .flatten()
                    .map(|i| &w.loadout.groups()[i])
            } else if hound {
                w.hound_group_index().map(|i| &w.loadout.groups()[i])
            } else {
                w.loadout.groups().get(group)
            };
            let active = if hound {
                catalog.gem(app_core::ascendancy_grants::HOUND_GEM)
            } else {
                existing.and_then(|g| catalog.gem(g.gem()))
            };
            let proof = hound.then(|| checked_hound(&c, &catalog)).flatten();
            let sibling_links = existing
                .into_iter()
                .flat_map(|g| g.supports())
                .enumerate()
                .filter(|(index, _)| Some(*index) != link)
                .map(|(_, id)| id.clone())
                .collect::<Vec<_>>();
            let mut rows = match catalog::search_gems(
                c.release(),
                if main {
                    Module::Skills
                } else {
                    Module::Supports
                },
                &q,
            ) {
                Ok(rows) => rows,
                Err(e) => {
                    msg.set_text(&e.to_string());
                    a.set_sensitive(false);
                    ids.borrow_mut().clear();
                    refresh_pick(gtk::INVALID_LIST_POSITION);
                    return;
                }
            };
            rows.retain(|entry| {
                if let Some(owner) = &item_owner {
                    w.clone()
                        .set_item_grant_support(owner, link.unwrap(), Some(&entry.id), &catalog)
                        .is_ok()
                } else if class_owner.is_some() {
                    class_proof.as_ref().is_some_and(|p| {
                        p.set_support(&mut w.clone(), link.unwrap(), Some(&entry.id), &catalog)
                            .is_ok()
                    })
                } else if main {
                    catalog.socketable_skill(&entry.id).is_some()
                        && !w
                            .loadout
                            .groups()
                            .iter()
                            .enumerate()
                            .any(|(i, g)| i != group && g.gem() == entry.id)
                } else {
                    active
                        .as_ref()
                        .and_then(|skill| catalog.gem(&entry.id).map(|g| (skill, g)))
                        .is_some_and(|(skill, support)| {
                            support.kind == GemKind::Support
                                && catalog.compatibility_with_links(skill, &support, &sibling_links)
                                    == Compatibility::Verified
                        })
                        && if hound {
                            proof.is_some_and(|p| {
                                w.clone()
                                    .set_hound_support(p, link.unwrap(), Some(&entry.id), &catalog)
                                    .is_ok()
                            })
                        } else if let Some(i) = link.filter(|&i| {
                            w.loadout
                                .groups()
                                .get(group)
                                .is_some_and(|g| i < g.supports().len())
                        }) {
                            w.loadout
                                .replace_support(group, i, &entry.id, &catalog)
                                .is_ok()
                        } else {
                            w.loadout.add_support(group, &entry.id, &catalog).is_ok()
                        }
                }
            });
            rows.sort_by_key(|r| {
                if q.trim().is_empty() && current_id.as_ref() == Some(&r.id) {
                    0
                } else if r.name.eq_ignore_ascii_case(q.trim()) {
                    1
                } else {
                    2
                }
            });
            a.set_sensitive(!rows.is_empty());
            msg.set_text(if rows.is_empty() {
                "No compatible catalogue gems match."
            } else {
                ""
            });
            let select = if rows.is_empty() {
                gtk::INVALID_LIST_POSITION
            } else {
                0
            };
            let names = rows.iter().map(|e| e.name.as_str()).collect::<Vec<_>>();
            let names = gtk::StringList::new(&names);
            updating_search.set(true);
            ids.replace(rows);
            r.set_model(Some(&names));
            r.set_selected(select);
            updating_search.set(false);
            refresh_pick(select);
        })
    };
    {
        let refresh = refresh.clone();
        let apply = apply.downgrade();
        search.connect_changed(move |_| {
            if let Some(apply) = apply.upgrade() {
                apply.set_sensitive(false)
            }
        });
        let activate = refresh.clone();
        search.connect_activate(move |_| activate());
        search.connect_search_changed(move |_| refresh());
    }
    let weak = dlg.downgrade();
    cancel.connect_clicked(move |_| {
        if let Some(d) = weak.upgrade() {
            d.close();
        }
    });
    let weak = dlg.downgrade();
    let escape = gtk::EventControllerKey::new();
    escape.connect_key_pressed(move |_, key, _, _| {
        if key == gtk::gdk::Key::Escape {
            if let Some(d) = weak.upgrade() {
                d.close();
            }
            return gtk::glib::Propagation::Stop;
        }
        gtk::glib::Propagation::Proceed
    });
    dlg.add_controller(escape);
    for (button, removing) in [(&apply, false), (&clear, true)] {
        let (d, ctrl, ids, result, status, level) = (
            dlg.downgrade(),
            ctrl.clone(),
            ids.clone(),
            result.clone(),
            status.clone(),
            level.clone(),
        );
        let item_owner = item_owner.clone();
        let class_owner = class_owner.clone();
        button.connect_clicked(move |_| {
            let picked = ids
                .borrow()
                .get(result.selected() as usize)
                .map(|e| e.id.clone());
            if !removing && picked.is_none() {
                return;
            }
            level.update();
            let n = level.value_as_int() as u8;
            let changed = ctrl.edit(|w, r| {
                if let Some(owner) = &item_owner {
                    return w.set_item_grant_support(
                        owner,
                        link.unwrap(),
                        if removing { None } else { picked.as_deref() },
                        r,
                    );
                }
                if let Some(id) = &class_owner {
                    let proof = checked_granted_command(&ctrl, r, id)
                        .ok_or("Allocate the exact command and owning summon first.")?;
                    return proof.set_support(
                        w,
                        link.unwrap(),
                        if removing { None } else { picked.as_deref() },
                        r,
                    );
                }
                if hound {
                    let proof =
                        checked_hound(&ctrl, r).ok_or("Allocate the exact class grant first.")?;
                    return w.set_hound_support(
                        proof,
                        link.unwrap(),
                        if removing { None } else { picked.as_deref() },
                        r,
                    );
                }
                if let Some(link) = link {
                    w.loadout = if removing {
                        let id = w
                            .loadout
                            .groups()
                            .get(group)
                            .and_then(|g| g.supports().get(link))
                            .ok_or("No support is in this socket.")?;
                        w.loadout.remove_support(group, id, r)?
                    } else if w
                        .loadout
                        .groups()
                        .get(group)
                        .is_some_and(|g| link < g.supports().len())
                    {
                        w.loadout
                            .replace_support(group, link, picked.as_ref().unwrap(), r)?
                    } else {
                        w.loadout.add_support(group, picked.as_ref().unwrap(), r)?
                    };
                } else if removing {
                    w.remove_skill(group, r)?;
                } else {
                    w.place_skill(group, picked.as_ref().unwrap(), r)?;
                    w.set_planned_gem_level(group, (n != 0).then_some(n), r)?;
                }
                Ok(())
            });
            match changed {
                Ok(()) => {
                    if let Some(d) = d.upgrade() {
                        d.close();
                    }
                    if main && !removing {
                        ctrl.gem_view.selected.replace(picked);
                    }
                }
                Err(e) => status.set_text(&e.to_string()),
            }
        });
    }
    refresh();
    dlg.present();
    search.grab_focus();
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    #[ignore = "requires a local GTK display"]
    fn native_effective_gem_levels_follow_gear_supports_and_weapon_sets() {
        use crafting::workbench::{self as bench, Item, Pool, Rarity, RecordedAffix};
        gtk::init().unwrap();
        let db = Rc::new(Store::memory().unwrap());
        let release = catalog::default_release();
        let build = db
            .create("Level header QA", "Witch", "Infernalist", false)
            .unwrap();
        let ctrl = Controller::open(&build, &release, db.clone(), Rc::new(|_| {})).unwrap();
        let make = |base: &str, mod_id: &str, roll: i64| {
            let item = Item::ordinary(
                base,
                82,
                Rarity::Magic,
                vec![RecordedAffix {
                    id: mod_id.into(),
                    rolls: vec![roll],
                }],
            );
            bench::portable::encode(&item, &Pool::load(&release, base).unwrap()).unwrap()
        };
        let brute = "Metadata/Items/Gems/SkillGemSkeletalBrute";
        let cage = "Metadata/Items/Gem/SkillGemBoneCage";
        let curse = "Metadata/Items/Gems/SkillGemVulnerability";
        ctrl.edit(|w, c| {
            w.level = Some(100);
            w.equip_craft(
                Slot::MainHand,
                &make(
                    "Metadata/Items/Weapons/OneHandWeapons/Wands/FourWand2",
                    "mod:GlobalPhysicalSpellGemsLevelWeaponPrefix4",
                    4,
                ),
                c,
            )?;
            w.equip_craft(
                Slot::OffHand,
                &make(
                    "Metadata/Items/Weapons/OneHandWeapons/Sceptres/FourSceptre8",
                    "mod:GlobalMinionSpellSkillGemLevelWeaponPrefix4",
                    4,
                ),
                c,
            )?;
            w.equip_craft(
                Slot::Helmet,
                &make(
                    "Metadata/Items/Armours/Helmets/FourHelmetInt8Endgame",
                    "mod:GlobalMinionSpellSkillGemLevel2",
                    2,
                ),
                c,
            )?;
            w.equip_craft(
                Slot::Amulet,
                &make(
                    "Metadata/Items/Amulets/FourAmulet6",
                    "mod:GlobalMinionSpellSkillGemLevel3",
                    3,
                ),
                c,
            )?;
            for (i, id) in [brute, cage, curse].into_iter().enumerate() {
                w.place_skill(i, id, c)?;
                w.set_planned_gem_level(i, Some(20), c)?;
            }
            w.loadout =
                w.loadout
                    .add_support(0, "Metadata/Items/Gems/SupportGemMinionMastery", c)?;
            w.loadout =
                w.loadout
                    .add_support(1, "Metadata/Items/Gems/SupportGemPhysicalMastery", c)?;
            Ok(())
        })
        .unwrap();
        let board = gem_board(ctrl.clone());
        let alternate_board = gem_board(ctrl.clone());
        let window = gtk::Window::builder()
            .default_width(1230)
            .default_height(870)
            .build();
        crate::build_view::install_theme(&window);
        // The real pages are mounted in a scrolling surface. A bare stack
        // requires its entire skill board to fit into the virtual output,
        // which produces a sizing warning unrelated to the gem-level logic.
        let views = gtk::Stack::builder()
            .hhomogeneous(false)
            .vhomogeneous(false)
            .build();
        views.add_named(&board, Some("Overview"));
        views.add_named(&alternate_board, Some("Skill Gems"));
        window.set_child(Some(&crate::scrolled(&views)));
        window.present();
        let drain = || {
            for _ in 0..16 {
                gtk::glib::MainContext::default().iteration(false);
                std::thread::sleep(std::time::Duration::from_millis(6));
            }
        };
        let check = |w: &gtk::Widget, group, name: &str, source: &str| {
            let card = find(w, &format!("draft-main-gem-{group}")).unwrap();
            let label = find(&card, "skill-effective-level")
                .unwrap()
                .downcast::<gtk::Label>()
                .unwrap();
            assert_eq!(label.text(), name);
            assert!(label.tooltip_text().unwrap().contains(source));
        };
        for (page, w) in [("Overview", &board), ("Skill Gems", &alternate_board)] {
            views.set_visible_child_name(page);
            drain();
            check(w.upcast_ref(), 0, "Effective Lv 30 (+10)", "Minion Mastery");
            check(
                w.upcast_ref(),
                1,
                "Effective Lv 25 (+5)",
                "Physical Mastery",
            );
            check(w.upcast_ref(), 2, "Effective Lv 24 (+4)", "Bone Wand");
            let card = find(w.upcast_ref(), "draft-main-gem-0").unwrap();
            let label = find(&card, "skill-effective-level")
                .unwrap()
                .downcast::<gtk::Label>()
                .unwrap();
            let tooltip = label.tooltip_text().unwrap();
            for source in ["Clasped Sceptre", "Ancestral Tiara", "Lunar Amulet"] {
                assert!(tooltip.contains(source), "{tooltip}");
            }
        }
        let original = db.export_backup(build.id).unwrap();
        assert_eq!(db.export_backup(build.id).unwrap(), original);
        ctrl.edit(|w, _| {
            w.weapon_view = 2;
            Ok(())
        })
        .unwrap();
        drain();
        for (page, w) in [("Overview", &board), ("Skill Gems", &alternate_board)] {
            views.set_visible_child_name(page);
            drain();
            check(w.upcast_ref(), 0, "Effective Lv 26 (+6)", "Minion Mastery");
            check(
                w.upcast_ref(),
                1,
                "Effective Lv 21 (+1)",
                "Physical Mastery",
            );
            let card = find(w.upcast_ref(), "draft-main-gem-2").unwrap();
            assert!(find(&card, "skill-effective-level").is_none());
        }
        window.close();
        drain();
    }

    #[test]
    #[ignore = "requires a local GTK display"]
    fn native_roster_dps_matches_both_skill_entry_points_and_the_selected_set() {
        gtk::init().unwrap();
        let db = Rc::new(Store::memory().unwrap());
        let release = std::env::var_os("EXILE_QA_SOURCE_RELEASE")
            .map(std::path::PathBuf::from)
            .unwrap_or_else(catalog::default_release);
        catalog::verify_rule_catalog(&release).unwrap();
        let build = db
            .create("Native roster QA", "Sorceress", "", false)
            .unwrap();
        let ctrl = Controller::open(&build, &release, db.clone(), Rc::new(|_| {})).unwrap();
        const BRUTE: &str = "Metadata/Items/Gems/SkillGemSkeletalBrute";
        ctrl.edit(|w, catalog| {
            w.level = Some(92);
            w.place_skill(0, BRUTE, catalog)?;
            w.set_planned_gem_level(0, Some(20), catalog)?;
            w.record_reservation(1, BRUTE, Some(12), catalog)?;
            w.record_reservation(2, BRUTE, Some(0), catalog)
        })
        .unwrap();
        let original = db.export_backup(build.id).unwrap();
        let overview = super::super::overview(
            &build,
            ctrl.clone(),
            std::array::from_fn(|_| gtk::Button::new()),
            Rc::new(|_| {}),
            crate::passive_view::HubAccess {
                store: db.clone(),
                build: build.clone(),
                changed: Rc::new(|_| {}),
            },
            &std::cell::OnceCell::new(),
        );
        let skills: gtk::Widget = super::super::skills(ctrl.clone()).upcast();
        let views = gtk::Stack::new();
        views.add_named(&overview, Some("overview"));
        views.add_named(&skills, Some("skills"));
        let window = gtk::Window::builder()
            .default_width(1230)
            .default_height(870)
            .build();
        crate::build_view::install_theme(&window);
        window.set_child(Some(&views));
        window.present();
        let drain = || {
            let ctx = gtk::glib::MainContext::default();
            while ctx.pending() {
                ctx.iteration(false);
            }
        };
        fn by_text(w: &gtk::Widget, want: &str) -> bool {
            if w.downcast_ref::<gtk::Label>()
                .is_some_and(|label| label.text() == want)
            {
                return true;
            }
            let mut cursor = w.first_child();
            while let Some(node) = cursor {
                if by_text(&node, want) {
                    return true;
                }
                cursor = node.next_sibling();
            }
            false
        }
        fn toggle(w: &gtk::Widget, name: &str) -> Option<gtk::ToggleButton> {
            if let Some(b) = w
                .downcast_ref::<gtk::ToggleButton>()
                .filter(|b| b.label().as_deref() == Some(name))
            {
                return Some(b.clone());
            }
            let mut cursor = w.first_child();
            while let Some(node) = cursor {
                if let Some(b) = toggle(&node, name) {
                    return Some(b);
                }
                cursor = node.next_sibling();
            }
            None
        }
        let check_views = |want: Option<&str>, set: &str| {
            for (page, widget) in [("overview", &overview), ("skills", &skills)] {
                views.set_visible_child_name(page);
                drain();
                assert!(
                    widget.is_mapped(),
                    "{page} must be the actual mounted widget"
                );
                assert!(by_text(
                    widget,
                    &format!("Skill calculations · Weapon Set {set}")
                ));
                assert!(
                    by_text(widget, "Basic Attack · 292.67 modeled DPS / minion"),
                    "{page} lost the independent basic rate"
                );
                let row = find(widget, "skill-minion-roster-dps").and_downcast::<gtk::Label>();
                assert_eq!(
                    row.map(|label| label.text().to_string()).as_deref(),
                    want,
                    "{page}"
                );
            }
        };
        // Rank-20 base range 342–636, 5% crit with +100% bonus, and 0.57/s
        // give 292.6665 before display rounding. Multiply that, not 292.67.
        check_views(
            Some("3,512.00 modeled basic-action DPS · 12 × 292.67 per minion"),
            "I",
        );
        assert_eq!(db.export_backup(build.id).unwrap(), original);
        views.set_visible_child_name("overview");
        drain();
        toggle(&overview, "Set II").unwrap().set_active(true);
        assert_eq!(ctrl.snapshot().weapon_view, 2);
        check_views(
            Some("0.00 modeled basic-action DPS · 0 × 292.67 per minion"),
            "II",
        );

        ctrl.edit(|w, c| w.record_reservation(2, BRUTE, None, c))
            .unwrap();
        let unknown = db.export_backup(build.id).unwrap();
        check_views(None, "II");
        assert_eq!(db.export_backup(build.id).unwrap(), unknown);
        views.set_visible_child_name("overview");
        drain();
        toggle(&overview, "Set I").unwrap().set_active(true);
        check_views(
            Some("3,512.00 modeled basic-action DPS · 12 × 292.67 per minion"),
            "I",
        );
        let (_, after) = db.load_workspace(build.id, &release).unwrap().unwrap();
        assert_eq!(after.weapon_view, 1);
        assert_eq!(after.reservation_count(1, BRUTE), Some(12));
        assert_eq!(after.reservation_count(2, BRUTE), None);
        if builds::drafts::Catalog::new(&release)
            .skill_detail(BRUTE)
            .unwrap()
            .get("sourceMinionCommands")
            .is_some()
        {
            ctrl.edit(|w, c| {
                w.loadout =
                    w.loadout
                        .add_support(0, "Metadata/Items/Gems/SupportGemMinionMastery", c)?;
                Ok(())
            })
            .unwrap();
            for (page, widget) in [("overview", &overview), ("skills", &skills)] {
                views.set_visible_child_name(page);
                drain();
                assert!(widget.is_mapped());
                assert!(by_text(widget, "Command rank 21"), "{page}");
                assert!(
                    by_text(
                        widget,
                        "Shattering Roar · 370.0–556.0 base cold damage per Freeze-consuming explosion"
                    ),
                    "{page}"
                );
                assert!(!by_text(widget, "Command rank 20"), "{page}");
            }
            ctrl.edit(|w, c| {
                w.loadout = w.loadout.add_support(
                    0,
                    "Metadata/Items/Gems/SupportGemFeedingFrenzyTwo",
                    c,
                )?;
                Ok(())
            })
            .unwrap();
            for (page, widget) in [("overview", &overview), ("skills", &skills)] {
                views.set_visible_child_name(page);
                drain();
                assert!(
                    by_text(widget, "Scoped modifiers: 499.5–750.6 damage per component"),
                    "{page}"
                );
                assert!(
                    by_text(
                        widget,
                        "Shattering Roar · 370.0–556.0 base cold damage per Freeze-consuming explosion"
                    ),
                    "{page}"
                );
            }
            let saved = db.export_backup(build.id).unwrap();
            drain();
            assert_eq!(db.export_backup(build.id).unwrap(), saved);
        }
        window.close();
        drain();
    }

    #[test]
    #[ignore = "requires a local GTK display"]
    fn native_worldcutter_stage_uses_selected_sword_only() {
        gtk::init().unwrap();
        let db = Rc::new(Store::memory().unwrap());
        let release = catalog::default_release();
        let build = db.create("Staged weapon QA", "Duelist", "", false).unwrap();
        let ctrl = Controller::open(&build, &release, db.clone(), Rc::new(|_| {})).unwrap();
        ctrl.edit(|w, r| {
            w.place_skill(0, calc::damage::WORLDCUTTER, r)?;
            w.set_planned_gem_level(0, Some(20), r)?;
            w.weapon_view = 2;
            w.equip_base(
                Slot::MainHand,
                Some("Metadata/Items/Weapons/TwoHandWeapons/TwoHandSwords/FourTwoHandSword1"),
                r,
            )?;
            w.weapon_view = 1;
            Ok(())
        })
        .unwrap();
        let check = |has_sword| {
            let saved = db.export_backup(build.id).unwrap();
            let board = gem_board(ctrl.clone());
            let picker = find(board.upcast_ref(), "staged-release-selection")
                .and_downcast::<gtk::DropDown>()
                .unwrap();
            let result = find(board.upcast_ref(), "staged-release-result")
                .and_downcast::<gtk::Label>()
                .unwrap();
            assert_eq!(result.text(), "No release stage selected.");
            picker.set_selected(3);
            let text = result.text();
            if has_sword {
                assert!(
                    text.contains("Stage 3") && text.contains("Physical per landed Strike"),
                    "{text}"
                );
                assert!(!text.contains("DPS"), "{text}");
            } else {
                assert!(text.contains("Two Hand Swords"), "{text}");
            }
            picker.set_selected(0);
            assert_eq!(result.text(), "No release stage selected.");
            assert_eq!(db.export_backup(build.id).unwrap(), saved);
            assert!(find(board.upcast_ref(), "repeatable-player-hit-dps").is_none());
        };
        check(false);
        ctrl.edit(|w, _| {
            w.weapon_view = 2;
            Ok(())
        })
        .unwrap();
        check(true);
    }

    #[test]
    #[ignore = "requires a local GTK display"]
    fn native_staged_spell_observation_never_records_a_stage_or_assumes_one() {
        gtk::init().unwrap();
        let db = Rc::new(Store::memory().unwrap());
        let release = catalog::default_release();
        for (class, id, maximum, first, last) in [
            (
                "Sorceress",
                "Metadata/Items/Gems/SkillGemFlameblast",
                10,
                "427.00–642.25",
                "2074.00–3119.50",
            ),
            (
                "Druid",
                "Metadata/Items/Gems/SkillGemVolcano",
                4,
                "129.00–194.00",
                "709.50–1067.00",
            ),
        ] {
            let build = db.create("Staged QA", class, "", false).unwrap();
            let ctrl = Controller::open(&build, &release, db.clone(), Rc::new(|_| {})).unwrap();
            ctrl.edit(|w, r| {
                w.place_skill(0, id, r)?;
                w.set_planned_gem_level(0, Some(20), r)
            })
            .unwrap();
            let initial = db.export_backup(build.id).unwrap();
            let board = gem_board(ctrl.clone());
            let picker = find(board.upcast_ref(), "staged-release-selection")
                .and_downcast::<gtk::DropDown>()
                .unwrap();
            let value = find(board.upcast_ref(), "staged-release-result")
                .and_downcast::<gtk::Label>()
                .unwrap();
            assert_eq!(value.text(), "No release stage selected.");
            picker.set_selected(1);
            assert!(value.text().contains(first));
            picker.set_selected(maximum);
            assert!(value.text().contains(last));
            assert!(!value.text().contains("DPS"));
            picker.set_selected(0);
            assert_eq!(value.text(), "No release stage selected.");
            assert_eq!(db.export_backup(build.id).unwrap(), initial);
            assert!(find(board.upcast_ref(), "repeatable-player-hit-dps").is_none());
        }
    }

    #[test]
    #[ignore = "requires a local GTK display"]
    fn native_minion_command_basic_and_recorded_rank_are_distinct() {
        gtk::init().unwrap();
        let db = Rc::new(Store::memory().unwrap());
        let release = catalog::default_release();
        let build = db.create("Sniper QA", "Witch", "", false).unwrap();
        let ctrl = Controller::open(&build, &release, db.clone(), Rc::new(|_| {})).unwrap();
        let id = "Metadata/Items/Gems/SkillGemSkeletalSniper";
        let board_text = |ctrl: &Controller| {
            let board = gem_board(ctrl.clone());
            let panel = find(board.upcast_ref(), "minion-command-base").unwrap();
            let mut rows = Vec::new();
            let mut next = panel.first_child();
            while let Some(node) = next {
                next = node.next_sibling();
                if let Some(label) = node.downcast_ref::<gtk::Label>() {
                    rows.push(label.text().to_string());
                }
            }
            rows.join(" | ")
        };
        ctrl.edit(|work, catalog| {
            work.place_skill(0, id, catalog)?;
            work.set_planned_gem_level(0, None, catalog)
        })
        .unwrap();
        let unrecorded = board_text(&ctrl);
        assert!(
            unrecorded.contains("Record a legal rank") && !unrecorded.contains("131.2"),
            "{unrecorded}"
        );
        ctrl.edit(|work, catalog| work.set_planned_gem_level(0, Some(20), catalog))
            .unwrap();
        let before = db.load_workspace(build.id, &release).unwrap().unwrap().1;
        let recorded = board_text(&ctrl);
        assert!(
            recorded.contains("131.2–243.2 base Physical damage if one arrow lands"),
            "{recorded}"
        );
        assert!(recorded.contains("85 base Mana before links"));
        assert!(
            recorded.contains("Separate from the minion’s basic attack"),
            "{recorded}"
        );
        assert!(
            recorded.contains("not included in basic attack DPS"),
            "{recorded}"
        );
        assert_eq!(
            before,
            db.load_workspace(build.id, &release).unwrap().unwrap().1
        );
    }

    #[test]
    #[ignore = "requires a local GTK display"]
    fn native_secondary_trigger_is_separate_on_the_actual_draft_board() {
        gtk::init().unwrap();
        let db = Rc::new(Store::memory().unwrap());
        let release = catalog::default_release();
        let build = db.create("Arcane Parry QA", "Warrior", "", false).unwrap();
        let ctrl = Controller::open(&build, &release, db.clone(), Rc::new(|_| {})).unwrap();
        let id = calc::secondary_trigger::ARCANE_PARRY;
        ctrl.edit(|work, catalog| {
            work.place_skill(0, id, catalog)?;
            work.set_planned_gem_level(0, Some(20), catalog)
        })
        .unwrap();
        let base = db.load_workspace(build.id, &release).unwrap().unwrap().1;
        let board = gem_board(ctrl);
        let result = find(board.upcast_ref(), "secondary-trigger-result")
            .unwrap()
            .downcast::<gtk::Label>()
            .unwrap();
        assert!(result.text().contains("No active hit"));
        let check = find(board.upcast_ref(), "secondary-trigger-confirmed")
            .unwrap()
            .downcast::<gtk::CheckButton>()
            .unwrap();
        check.set_active(true);
        assert!(
            result
                .text()
                .contains("94–141 base Physical damage / triggered hit"),
            "{}",
            result.text()
        );
        check.set_active(false);
        assert!(result.text().contains("No active hit"));
        assert_eq!(
            base,
            db.load_workspace(build.id, &release).unwrap().unwrap().1,
            "The event preview must never edit the build"
        );
    }

    #[test]
    #[ignore = "requires a local GTK display"]
    fn native_herald_observation_on_both_editor_entry_points_never_saves() {
        gtk::init().unwrap();
        let db = Rc::new(Store::memory().unwrap());
        let release = catalog::default_release();
        let build = db.create("Herald QA", "Witch", "", false).unwrap();
        let ctrl = Controller::open(&build, &release, db.clone(), Rc::new(|_| {})).unwrap();
        let id = "Metadata/Items/Gem/SkillGemHeraldOfPlague";
        ctrl.edit(|work, catalog| {
            work.place_skill(0, id, catalog)?;
            work.set_planned_gem_level(0, Some(20), catalog)
        })
        .unwrap();
        let base = db.load_workspace(build.id, &release).unwrap().unwrap().1;
        let overview = super::super::overview(
            &build,
            ctrl.clone(),
            std::array::from_fn(|_| gtk::Button::new()),
            Rc::new(|_| {}),
            crate::passive_view::HubAccess {
                store: db.clone(),
                build: build.clone(),
                changed: Rc::new(|_| {}),
            },
            &std::cell::OnceCell::new(),
        );
        let spells = super::super::skills(ctrl);
        for view in [overview.upcast(), spells.upcast()] {
            let result = find(&view, "herald-scenario-result")
                .unwrap()
                .downcast::<gtk::Label>()
                .unwrap();
            let check = find(&view, "herald-observation-confirmed")
                .unwrap()
                .downcast::<gtk::CheckButton>()
                .unwrap();
            assert!(result.text().contains("No active effect"));
            check.set_active(true);
            assert!(
                result.text().contains("within 1.8 metres; 29% chance"),
                "{}",
                result.text()
            );
            check.set_active(false);
            assert!(result.text().contains("No active effect"));
        }
        assert_eq!(
            base,
            db.load_workspace(build.id, &release).unwrap().unwrap().1
        );
    }

    #[test]
    #[ignore = "requires a local GTK display"]
    fn native_remnant_evidence_on_both_editor_entry_points() {
        gtk::init().unwrap();
        let db = Rc::new(Store::memory().unwrap());
        let build = db.create("Static Remnants", "Witch", "", false).unwrap();
        let ctrl = Controller::open(
            &build,
            &catalog::default_release(),
            db.clone(),
            Rc::new(|_| {}),
        )
        .unwrap();
        const MANA: &str = "Metadata/Items/Gem/SkillGemManaRemnants";
        const SELFLESS: &str = "Metadata/Items/Gem/SupportGemFigurehead";
        ctrl.edit(|w, c| {
            w.place_skill(0, MANA, c)?;
            w.set_planned_gem_level(0, Some(20), c)?;
            w.loadout = w.loadout.add_support(0, SELFLESS, c)?;
            Ok(())
        })
        .unwrap();
        let shown = ctrl.snapshot();
        let overview = super::super::overview(
            &build,
            ctrl.clone(),
            std::array::from_fn(|_| gtk::Button::new()),
            Rc::new(|_| {}),
            crate::passive_view::HubAccess {
                store: db.clone(),
                build: build.clone(),
                changed: Rc::new(|_| {}),
            },
            &std::cell::OnceCell::new(),
        );
        let spells = super::super::skills(ctrl.clone());
        fn text(w: &gtk::Widget) -> String {
            if let Some(label) = w.downcast_ref::<gtk::Label>() {
                return label.text().to_string();
            }
            let mut out = String::new();
            let mut child = w.first_child();
            while let Some(w) = child {
                out.push_str(&text(&w));
                child = w.next_sibling();
            }
            out
        }
        let win = gtk::Window::builder()
            .default_width(1200)
            .default_height(800)
            .build();
        let pages = gtk::Stack::new();
        pages.add_named(&overview, Some("overview"));
        pages.add_named(&spells, Some("skills"));
        crate::build_view::install_theme(&win);
        win.set_child(Some(&pages));
        win.present();
        let context = gtk::glib::MainContext::default();
        for (page, widget) in [("overview", &overview), ("skills", spells.upcast_ref())] {
            pages.set_visible_child_name(page);
            while context.pending() {
                context.iteration(false);
            }
            let evidence = find(widget, "skill-remnant-evidence").expect(page);
            let section = evidence.downcast::<gtk::Expander>().unwrap();
            section.set_expanded(true);
            let labels = text(&section.child().unwrap());
            for exact in [
                "ManaRemnantsPlayer",
                "Exact catalog rank 20",
                "25% chance to spawn a Remnant on killing an enemy affected by an Elemental Ailment",
                "Each Remnant grants 281 Mana",
                "SupportSelflessRemnantsPlayer",
                "affect Allies in your Presence instead of you when collected",
                "passes the source remnant-sharing rule",
            ] {
                assert!(labels.contains(exact), "{page} missing {exact}: {labels}");
            }
        }
        assert_eq!(ctrl.snapshot().loadout.groups(), shown.loadout.groups());

        let unresolved = vertical(5);
        ui::remnant_evidence(&unresolved, MANA, None, []);
        ui::remnant_evidence(
            &unresolved,
            "Metadata/Items/Gem/SkillGemGrimFeast",
            None,
            [SELFLESS],
        );
        let mut labels = String::new();
        let mut child = unresolved.first_child();
        while let Some(w) = child {
            let section = w.clone().downcast::<gtk::Expander>().unwrap();
            labels.push_str(&text(&section.child().unwrap()));
            child = w.next_sibling();
        }
        assert!(labels.contains("Exact rank evidence unavailable"));
        assert!(!labels.contains("Each Remnant grants 281 Mana"));
        assert!(labels.contains("GrimFeastPlayer · excluded by sharing rule"));
        win.close();
    }

    #[test]
    #[ignore = "requires a local GTK display"]
    fn native_socketed_mace_totem_discloses_separate_hits_only() {
        gtk::init().unwrap();
        let db = Rc::new(Store::memory().unwrap());
        let release = catalog::default_release();
        let catalog = Catalog::new(&release);
        let build = db.create("Totem QA", "Warrior", "Titan", false).unwrap();
        let ctrl = Controller::open(&build, &release, db, Rc::new(|_| {})).unwrap();
        let parent = "Metadata/Items/Gems/SkillGemAncestralWarriorTotem";
        let sunder = "Metadata/Items/Gems/SkillGemSunder";
        let mace = catalog::equipment_picker_entries(&release, Module::Bases).unwrap().into_iter()
            .find(|e| e.category == "Two Hand Maces" &&
                catalog.gear(&e.id).is_some() &&
                serde_json::from_str::<Value>(&e.detail).unwrap()["properties"]["physical_damage_max"].is_number()
            ).unwrap().id;
        ctrl.edit(|w, r| {
            w.place_skill(0, parent, r)?;
            w.set_planned_gem_level(0, Some(20), r)?;
            w.loadout = w.loadout.set_linked_skill(0, 0, sunder, 20, r)?;
            w.equip_base(Slot::MainHand, Some(&mace), r)
        })
        .unwrap();
        let board = gem_board(ctrl.clone());
        let evidence = find(board.upcast_ref(), "linked-proxy-hit-0").unwrap();
        let mut next = evidence.first_child();
        let mut rows = Vec::new();
        while let Some(node) = next {
            next = node.next_sibling();
            rows.push(node.downcast::<gtk::Label>().unwrap().text().to_string());
        }
        let text = rows.join(" | ");
        assert!(text.contains("Totem weapon-base hit"));
        assert!(
            text.contains("Wave") && text.contains("Shockwave"),
            "{text}"
        );
        assert_eq!(text.matches(" / hit").count(), 2);
        assert!(!text.contains("DPS") && !text.contains("hits/s"));
        ctrl.edit(|w, r| w.equip_base(Slot::MainHand, None, r))
            .unwrap();
        let board = gem_board(ctrl);
        let evidence = find(board.upcast_ref(), "linked-proxy-hit-0").unwrap();
        let reason = evidence
            .last_child()
            .unwrap()
            .downcast::<gtk::Label>()
            .unwrap();
        assert!(reason.text().contains("weapon"), "{}", reason.text());
    }

    #[test]
    #[ignore = "requires a local GTK display"]
    fn native_support_picker_hides_deleted_and_converted_gems() {
        gtk::init().unwrap();
        let db = Rc::new(Store::memory().unwrap());
        let release = catalog::default_release();
        let build = db.create("Current support QA", "Witch", "", false).unwrap();
        let ctrl = Controller::open(&build, &release, db.clone(), Rc::new(|_| {})).unwrap();
        ctrl.edit(|w, c| w.place_skill(0, "Metadata/Items/Gem/SkillGemFireball", c))
            .unwrap();
        let window = gtk::Window::new();
        window.present();
        picker(&window, ctrl.clone(), Socket::Support(0, 0));
        let dialog = gtk::Window::list_toplevels()
            .into_iter()
            .find(|w| w.is_visible() && w.widget_name() == "draft-socket-picker")
            .unwrap();
        let search = find(dialog.upcast_ref(), "draft-socket-picker-search")
            .unwrap()
            .downcast::<gtk::SearchEntry>()
            .unwrap();
        let result = find(dialog.upcast_ref(), "draft-socket-picker-results")
            .unwrap()
            .downcast::<gtk::DropDown>()
            .unwrap();
        let save = find(dialog.upcast_ref(), "draft-socket-picker-save")
            .unwrap()
            .downcast::<gtk::Button>()
            .unwrap();
        search.set_text("Volatility");
        search.emit_by_name::<()>("activate", &[]);
        assert_eq!(result.model().unwrap().n_items(), 0);
        assert!(!save.is_sensitive());
        search.set_text("Elemental Penetration");
        search.emit_by_name::<()>("activate", &[]);
        assert_eq!(result.model().unwrap().n_items(), 1);
        assert!(save.is_sensitive());
        save.emit_clicked();
        let (_, workspace) = db.load_workspace(build.id, &release).unwrap().unwrap();
        assert_eq!(
            workspace.loadout.groups()[0].supports(),
            &["Metadata/Items/Gems/SupportGemElementalPenetration"]
        );
        window.close();
    }

    #[test]
    #[ignore = "requires a local GTK display"]
    fn native_mace_totem_picker_blocks_new_bows_and_repairs_legacy_link() {
        gtk::init().unwrap();
        let db = Rc::new(Store::memory().unwrap());
        let release = catalog::default_release();
        let build = db
            .create("Legacy totem QA", "Warrior", "Titan", false)
            .unwrap();
        let ctrl = Controller::open(&build, &release, db.clone(), Rc::new(|_| {})).unwrap();
        let parent = calc::damage::ANCESTRAL_MACE_HOST;
        let bow = "Metadata/Items/Gem/SkillGemIceShot";
        let sunder = "Metadata/Items/Gems/SkillGemSunder";
        let legacy = serde_json::json!({"schema": 2, "gear": {}, "skills": [
            {"gem":parent, "level":20, "supports":[], "linkedSkills":[{"gem":bow,"level":20}]}
        ]});
        let catalog = Catalog::new(&release);
        let seed_legacy = || {
            ctrl.edit(|w, r| {
                w.loadout = loadout::Draft::from_json(&legacy, r)?;
                Ok(())
            })
            .unwrap();
            assert_eq!(
                db.load_workspace(build.id, &release)
                    .unwrap()
                    .unwrap()
                    .1
                    .loadout
                    .to_json(),
                legacy
            );
        };
        let empty = loadout::Draft::default()
            .set_skill_group(0, parent, &catalog)
            .unwrap();
        assert!(matches!(
            empty.set_linked_skill(0, 0, bow, 20, &catalog),
            Err(loadout::Error::IncompatibleLinkedSkill { .. })
        ));
        seed_legacy();
        let win = gtk::Window::builder()
            .default_width(920)
            .default_height(720)
            .build();
        win.add_css_class("planner-app");
        crate::build_view::install_theme(&win);
        win.set_child(Some(&scrolled(&gem_board(ctrl.clone()))));
        win.present();
        let settle = || while gtk::glib::MainContext::default().iteration(false) {};
        let picker = || {
            linked_skill_picker(&win, ctrl.clone(), 0, 0, parent.into());
            settle();
            gtk::Window::list_toplevels()
                .into_iter()
                .find(|w| w.is_visible() && w.widget_name() == "linked-skill-picker")
                .unwrap()
        };
        let button = |w: &gtk::Widget, name| {
            find(w.upcast_ref(), name)
                .unwrap()
                .downcast::<gtk::Button>()
                .unwrap()
        };
        let dlg = picker();
        let save = button(&dlg, "linked-skill-save");
        let remove = button(&dlg, "linked-skill-remove");
        assert!(!save.is_sensitive() && remove.is_visible() && remove.is_sensitive());
        let query = find(dlg.upcast_ref(), "linked-skill-query")
            .unwrap()
            .downcast::<gtk::SearchEntry>()
            .unwrap();
        query.set_text("Sunder");
        settle();
        assert!(save.is_sensitive());
        save.emit_clicked();
        settle();
        assert_eq!(
            db.load_workspace(build.id, &release)
                .unwrap()
                .unwrap()
                .1
                .loadout
                .groups()[0]
                .linked_skills()[0]
                .gem,
            sunder
        );

        seed_legacy();
        let dlg = picker();
        button(&dlg, "linked-skill-remove").emit_clicked();
        settle();
        assert!(
            db.load_workspace(build.id, &release)
                .unwrap()
                .unwrap()
                .1
                .loadout
                .groups()[0]
                .linked_skills()
                .is_empty()
        );
        win.close();
    }

    #[test]
    #[ignore = "requires a local GTK display"]
    fn native_meta_observed_ailment_requires_a_valid_child_and_explicit_event() {
        gtk::init().unwrap();
        let db = Rc::new(Store::memory().unwrap());
        let release = catalog::default_release();
        for (parent, freeze, shock) in [
            (
                "Metadata/Items/Gems/SkillGemCastOnElementalAilment",
                "39.2500",
                "3.9250",
            ),
            (
                "Metadata/Items/Gem/SkillGemElementalInvocation",
                "42.0000",
                "4.2000",
            ),
        ] {
            let build = db.create(parent, "Witch", "", false).unwrap();
            let ctrl = Controller::open(&build, &release, db.clone(), Rc::new(|_| {})).unwrap();
            ctrl.edit(|w, c| {
                w.place_skill(0, parent, c)?;
                w.set_planned_gem_level(0, Some(20), c)
            })
            .unwrap();
            let unlinked = gem_board(ctrl.clone());
            assert!(find(unlinked.upcast_ref(), "meta-ailment-energy").is_none());
            ctrl.edit(|w, c| {
                w.loadout = w.loadout.set_linked_skill(
                    0,
                    0,
                    "Metadata/Items/Gem/SkillGemFireball",
                    20,
                    c,
                )?;
                Ok(())
            })
            .unwrap();
            let base = db.load_workspace(build.id, &release).unwrap().unwrap().1;
            let board = gem_board(ctrl);
            find(board.upcast_ref(), "meta-ailment-energy")
                .unwrap_or_else(|| panic!("missing ailment Energy preview for {parent}"))
                .downcast::<gtk::Expander>()
                .unwrap()
                .set_expanded(true);
            let result = find(board.upcast_ref(), "meta-ailment-result")
                .unwrap()
                .downcast::<gtk::Label>()
                .unwrap();
            let event = find(board.upcast_ref(), "meta-ailment-event")
                .unwrap()
                .downcast::<gtk::DropDown>()
                .unwrap();
            let power = find(board.upcast_ref(), "meta-ailment-power")
                .unwrap()
                .downcast::<gtk::Entry>()
                .unwrap();
            power.set_text("2.5");
            assert!(result.text().contains("No Energy calculated"));
            event.set_selected(1);
            assert!(result.text().contains(freeze), "{}", result.text());
            event.set_selected(2);
            assert!(result.text().contains(shock), "{}", result.text());
            power.set_text("NaN");
            assert!(result.text().contains("No Energy calculated"));
            assert_eq!(
                base,
                db.load_workspace(build.id, &release).unwrap().unwrap().1
            );
        }
    }

    #[test]
    #[ignore = "requires a local GTK display"]
    fn native_meta_skill_editor_validates_persists_and_removes_child() {
        gtk::init().unwrap();
        let db = Rc::new(Store::memory().unwrap());
        let release = catalog::default_release();
        let build = db.create("Meta socket QA", "Witch", "", false).unwrap();
        let ctrl = Controller::open(&build, &release, db.clone(), Rc::new(|_| {})).unwrap();
        let parent = "Metadata/Items/Gems/SkillGemCastOnCritical";
        ctrl.edit(|w, c| {
            w.place_skill(0, parent, c)?;
            Ok(())
        })
        .unwrap();
        let win = gtk::Window::builder()
            .default_width(1200)
            .default_height(800)
            .build();
        let board = gem_board(ctrl.clone());
        win.add_css_class("planner-app");
        crate::build_view::install_theme(&win);
        win.set_child(Some(&scrolled(&board)));
        win.present();
        let settle = || while gtk::glib::MainContext::default().iteration(false) {};
        settle();
        let click = |root: &gtk::Widget, name| {
            find(root, name)
                .unwrap_or_else(|| panic!("missing {name}"))
                .downcast::<gtk::Button>()
                .unwrap()
                .emit_clicked();
            settle();
        };
        let picker = || {
            gtk::Window::list_toplevels()
                .into_iter()
                .find(|w| w.is_visible() && w.widget_name() == "linked-skill-picker")
                .unwrap()
        };
        click(board.upcast_ref(), "linked-skill-add");
        let dlg = picker();
        let query = find(dlg.upcast_ref(), "linked-skill-query")
            .unwrap()
            .downcast::<gtk::SearchEntry>()
            .unwrap();
        let save = find(dlg.upcast_ref(), "linked-skill-save")
            .unwrap()
            .downcast::<gtk::Button>()
            .unwrap();
        query.set_text("Sunder");
        settle();
        assert!(!save.is_sensitive());
        query.set_text("Fireball");
        settle();
        assert!(save.is_sensitive());
        find(dlg.upcast_ref(), "linked-skill-level")
            .unwrap()
            .downcast::<gtk::SpinButton>()
            .unwrap()
            .set_value(20.);
        save.emit_clicked();
        settle();
        assert!(!dlg.is_visible());
        let (_, workspace) = db.load_workspace(build.id, &release).unwrap().unwrap();
        let children = workspace.loadout.groups()[0].linked_skills();
        assert_eq!(children.len(), 1);
        assert!(children[0].gem.ends_with("SkillGemFireball"));
        assert_eq!(children[0].level, 20);
        let budget = find(board.upcast_ref(), "linked-skill-base-energy")
            .unwrap()
            .downcast::<gtk::Label>()
            .unwrap()
            .text();
        assert!(
            budget.contains("120.00") && budget.contains("automatic at threshold"),
            "{budget}"
        );

        find(board.upcast_ref(), "linked-skill-observed-energy")
            .unwrap()
            .downcast::<gtk::Expander>()
            .unwrap()
            .set_expanded(true);
        for (index, value) in ["120", "5", "39.25"].into_iter().enumerate() {
            find(board.upcast_ref(), &format!("meta-observed-energy-{index}"))
                .unwrap()
                .downcast::<gtk::Entry>()
                .unwrap()
                .set_text(value);
        }
        let result = find(board.upcast_ref(), "meta-observed-energy-result")
            .unwrap()
            .downcast::<gtk::Label>()
            .unwrap()
            .text();
        assert_eq!(result, "3 qualifying events until the first trigger.");
        assert_eq!(
            workspace,
            db.load_workspace(build.id, &release).unwrap().unwrap().1
        );
        assert_eq!(workspace.skill_slots(&Catalog::new(&release)).used, 1);
        click(board.upcast_ref(), "linked-skill-edit-0");
        let dlg = picker();
        click(dlg.upcast_ref(), "linked-skill-remove");
        assert!(
            ctrl.snapshot().loadout.groups()[0]
                .linked_skills()
                .is_empty()
        );
        win.close();
    }

    #[test]
    #[ignore = "requires a local GTK display"]
    fn native_blink_spirit_editor_records_one_state_for_both_weapon_sets() {
        gtk::init().unwrap();
        let db = Rc::new(builds::Store::memory().unwrap());
        let release = catalog::default_release();
        let build = db
            .create("Shared Blink QA", "Sorceress", "", false)
            .unwrap();
        let ctrl = Controller::open(&build, &release, db.clone(), Rc::new(|_| {})).unwrap();
        let id = "Metadata/Items/Gem/SkillGemBlink";
        ctrl.edit(|draft, catalogue| {
            draft.level = Some(60);
            draft.equip_base(
                Slot::MainHand,
                Some("Metadata/Items/Weapons/OneHandWeapons/Sceptres/FourSceptre8"),
                catalogue,
            )?;
            draft.place_skill(0, id, catalogue)
        })
        .unwrap();
        let gems = gem_board(ctrl.clone());
        let win = gtk::Window::builder()
            .child(&gems)
            .default_width(1230)
            .default_height(870)
            .build();
        win.present();
        let visible = find(gems.upcast_ref(), "draft-spirit-scope")
            .unwrap()
            .downcast::<gtk::Label>()
            .unwrap();
        assert_eq!(visible.text(), "SPIRIT PLAN · BOTH WEAPON SETS");
        let activation = find(gems.upcast_ref(), "draft-spirit-activation")
            .unwrap()
            .downcast::<gtk::DropDown>()
            .unwrap();
        assert_eq!(activation.selected(), 0);
        activation.set_selected(2);
        find(gems.upcast_ref(), "draft-spirit-save")
            .unwrap()
            .downcast::<gtk::Button>()
            .unwrap()
            .emit_clicked();
        let reopened = Controller::open(&build, &release, db, Rc::new(|_| {})).unwrap();
        for set in [1, 2] {
            reopened
                .edit(|draft, _| {
                    draft.weapon_view = set;
                    Ok(())
                })
                .unwrap();
            assert_eq!(reopened.snapshot().reservation_count(set, id), Some(1));
            let sheet = crate::workspace_view::draft_overview::known_sheet(&build, &reopened);
            let row = find(sheet.upcast_ref(), "overview-spirit-reserved").unwrap();
            let top = row.first_child().unwrap();
            let label = top
                .first_child()
                .unwrap()
                .next_sibling()
                .unwrap()
                .downcast::<gtk::Label>()
                .unwrap();
            assert_eq!(label.text(), "60");
        }
        win.close();
    }

    #[test]
    #[ignore = "requires a local GTK display"]
    fn native_draft_spirit_budget_waits_for_explicit_activation() {
        use gtk::prelude::*;
        gtk::init().unwrap();
        let db = Rc::new(builds::Store::memory().unwrap());
        let release = catalog::default_release();
        let build = db
            .create("Spirit QA", "Ranger", "Pathfinder", false)
            .unwrap();
        let ctrl = Controller::open(&build, &release, db.clone(), Rc::new(|_| {})).unwrap();
        let id = "Metadata/Items/Gem/SkillGemWindDancer";
        ctrl.edit(|draft, catalogue| {
            draft.level = Some(60);
            draft.equip_base(
                loadout::Slot::MainHand,
                Some("Metadata/Items/Weapons/OneHandWeapons/Sceptres/FourSceptre8"),
                catalogue,
            )?;
            draft.place_skill(0, id, catalogue)
        })
        .unwrap();
        let sheet =
            |ctrl: &Controller| crate::workspace_view::draft_overview::known_sheet(&build, ctrl);
        let value = |ctrl: &Controller| {
            let outer = sheet(ctrl);
            let row = find(outer.upcast_ref(), "overview-spirit-available").unwrap();
            let top = row.first_child().unwrap();
            let label = top
                .first_child()
                .unwrap()
                .next_sibling()
                .unwrap()
                .downcast::<gtk::Label>()
                .unwrap();
            label.text().to_string()
        };
        assert_eq!(value(&ctrl), "—");

        let gems = gem_board(ctrl.clone());
        let activation = find(gems.upcast_ref(), "draft-spirit-activation")
            .unwrap()
            .downcast::<gtk::DropDown>()
            .unwrap();
        assert_eq!(activation.selected(), 0);
        activation.set_selected(2);
        let save = find(gems.upcast_ref(), "draft-spirit-save")
            .unwrap()
            .downcast::<gtk::Button>()
            .unwrap();
        save.emit_clicked();
        assert_eq!(ctrl.snapshot().reservation_count(1, id), Some(1));
        assert_eq!(value(&ctrl), "70");

        let reopened = Controller::open(&build, &release, db, Rc::new(|_| {})).unwrap();
        assert_eq!(value(&reopened), "70");
        reopened
            .edit(|draft, _| {
                draft.weapon_view = 2;
                Ok(())
            })
            .unwrap();
        assert_eq!(value(&reopened), "—");
        assert_eq!(reopened.snapshot().reservation_count(1, id), Some(1));
    }

    #[test]
    #[ignore = "requires a local GTK display"]
    fn native_default_weapon_action_follows_shared_editor_and_selected_set() {
        gtk::init().unwrap();
        let db = Rc::new(Store::memory().unwrap());
        let release = catalog::default_release();
        let build = db.create("Default weapon UI", "Ranger", "", false).unwrap();
        let ctrl = Controller::open(&build, &release, db.clone(), Rc::new(|_| {})).unwrap();
        ctrl.edit(|draft, catalog| {
            draft.level = Some(90);
            draft.equip_base(
                Slot::MainHand,
                Some("Metadata/Items/Weapons/TwoHandWeapons/Bows/FourBow1"),
                catalog,
            )
        })
        .unwrap();
        let overview = super::super::overview(
            &build,
            ctrl.clone(),
            std::array::from_fn(|_| gtk::Button::new()),
            Rc::new(|_| {}),
            crate::passive_view::HubAccess {
                store: db.clone(),
                build: build.clone(),
                changed: Rc::new(|_| {}),
            },
            &std::cell::OnceCell::new(),
        );
        let spells = super::super::skills(ctrl.clone());
        let views: [gtk::Widget; 2] = [overview.upcast(), spells.upcast()];
        let text = |view: &gtk::Widget, name| {
            find(view, name)
                .unwrap()
                .downcast::<gtk::Label>()
                .unwrap()
                .text()
        };
        for view in &views {
            assert!(
                text(view, "default-weapon-action-title")
                    .contains("Bow Shot · Rank 20 · Weapon Set I")
            );
            assert!(text(view, "default-weapon-action-hit").contains("18.72–28.08 base Physical"));
            assert!(
                text(view, "default-weapon-action-base-dps")
                    .contains("28.08 base Physical DPS · 1.20 attacks/s")
            );
            assert!(text(view, "draft-gem-capacity").contains("0 /"));
        }

        let settle = || while gtk::glib::MainContext::default().iteration(false) {};
        ctrl.edit(|draft, _| {
            draft.weapon_view = 2;
            Ok(())
        })
        .unwrap();
        settle();
        for view in &views {
            assert!(find(view, "default-weapon-action").is_none());
        }
        ctrl.edit(|draft, catalog| {
            draft.equip_base(
                Slot::MainHand,
                Some("Metadata/Items/Weapons/OneHandWeapons/OneHandMaces/FourOneHandMace1"),
                catalog,
            )
        })
        .unwrap();
        settle();
        for view in &views {
            assert!(
                text(view, "default-weapon-action-title")
                    .contains("Mace Strike · Rank 20 · Weapon Set II")
            );
            assert!(text(view, "default-weapon-action-hit").contains("18.72–31.20 base Physical"));
            assert!(
                text(view, "default-weapon-action-base-dps")
                    .contains("36.19 base Physical DPS · 1.45 attacks/s")
            );
            assert!(text(view, "draft-gem-capacity").contains("0 /"));
        }
    }

    #[test]
    #[ignore = "requires a local GTK display"]
    fn native_same_named_spectres_keep_projectile_hit_owner_separate() {
        fn text(w: &gtk::Widget) -> String {
            let mut s = w
                .downcast_ref::<gtk::Label>()
                .map(|v| v.text().to_string())
                .unwrap_or_default();
            let mut first = w.first_child();
            while let Some(child) = first {
                s.push_str(&text(&child));
                s.push(' ');
                first = child.next_sibling();
            }
            s
        }
        gtk::init().unwrap();
        let db = Rc::new(Store::memory().unwrap());
        for (suffix, expected, other) in [("01", "Lightning", "Fire"), ("02", "Fire", "Lightning")]
        {
            let release = catalog::default_release();
            let build = db
                .create(&format!("Lost Men Zealot {suffix}"), "Witch", "", false)
                .unwrap();
            let ctrl = Controller::open(&build, &release, db.clone(), Rc::new(|_| {})).unwrap();
            ctrl.edit(|w, c| {
                w.level = Some(90);
                w.place_skill(0, builds::drafts::BIND_SPECTRE, c)?;
                w.set_planned_gem_level(0, Some(20), c)?;
                w.set_bound_spectre(Some(&format!(
                    "Metadata/Monsters/BoneCultists/BoneCultist_Zealots/BoneCultistZealot{suffix}"
                )))
            })
            .unwrap();
            let board = gem_board(ctrl);
            let result = find(board.upcast_ref(), "draft-gem-calculation-0").unwrap();
            let content = text(&result);
            assert!(
                content.contains("Lost Men Zealot · Effective gem level 20"),
                "{content}"
            );
            assert!(
                content.contains(&format!("{expected} · primary projectile")),
                "{content}"
            );
            assert!(
                !content.contains(&format!("{other} · primary projectile")),
                "{content}"
            );
            assert!(content.contains("1.333 s"), "{content}");
            assert!(content.contains("or DPS inferred"), "{content}");
        }
    }

    fn find(w: &gtk::Widget, name: &str) -> Option<gtk::Widget> {
        if w.widget_name() == name {
            return Some(w.clone());
        }
        let mut next = w.first_child();
        while let Some(w) = next {
            if let Some(found) = find(&w, name) {
                return Some(found);
            }
            next = w.next_sibling();
        }
        None
    }

    #[test]
    #[ignore = "requires a local GTK display"]
    fn native_pinned_gain_node_shows_chaos_on_both_shared_skill_boards() {
        gtk::init().unwrap();
        let db = Rc::new(Store::memory().unwrap());
        let release = catalog::default_release();
        let build = db
            .create("Gain fixture", "Witch", "Infernalist", false)
            .unwrap();
        let ctrl = Controller::open(&build, &release, db.clone(), Rc::new(|_| {})).unwrap();
        ctrl.edit(|w, c| {
            w.level = Some(90);
            w.place_skill(0, "Metadata/Items/Gem/SkillGemEntangle", c)?;
            w.set_planned_gem_level(0, Some(20), c)?;
            Ok(())
        })
        .unwrap();
        let graph = ctrl.route_graph().unwrap();
        let initial = graph
            .set_budget(&passives::RouteState::default(), 120)
            .unwrap();
        let path = graph.shortest_route(&initial, "23738").unwrap().unwrap();
        let route = graph.apply_route(&initial, &path).unwrap();
        db.save_route(build.id, 0, &route.to_json()).unwrap();
        for board in [gem_board(ctrl.clone()), gem_board(ctrl.clone())] {
            fn typed_text(w: &gtk::Widget, rows: &mut Vec<String>) {
                if w.widget_name() == "skill-typed-hit-component"
                    && let Some(l) = w.downcast_ref::<gtk::Label>()
                {
                    rows.push(l.text().to_string());
                }
                let mut child = w.first_child();
                while let Some(c) = child {
                    typed_text(&c, rows);
                    child = c.next_sibling();
                }
            }
            let mut rows = vec![];
            typed_text(board.upcast_ref(), &mut rows);
            assert!(
                rows.iter()
                    .any(|text| text.contains("Chaos") && text.contains("damage / hit")),
                "{rows:?}"
            );
        }
        let stored = ctrl.snapshot();
        assert_eq!(stored.loadout.groups().len(), 1);
    }

    #[test]
    #[ignore = "requires a local GTK display"]
    fn native_item_grant_rank_shared_without_ordinary_slot() {
        gtk::init().unwrap();
        let db = Rc::new(Store::memory().unwrap());
        let release = catalog::default_release();
        let build = db
            .create("Item grant", "Witch", "Infernalist", false)
            .unwrap();
        let ctrl = Controller::open(&build, &release, db.clone(), Rc::new(|_| {})).unwrap();
        ctrl.edit(|w, c| {
            w.level = Some(90);
            w.equip_base(
                loadout::Slot::MainHand,
                Some("Metadata/Items/Weapons/OneHandWeapons/Wands/FourWand8"),
                c,
            )?;
            Ok(())
        })
        .unwrap();
        let a = gem_board(ctrl.clone());
        let b = gem_board(ctrl.clone());
        let rank = find(a.upcast_ref(), "draft-item-grant-rank")
            .unwrap()
            .downcast::<gtk::SpinButton>()
            .unwrap();
        assert_eq!(rank.value_as_int(), 0);
        rank.set_value(20.);
        find(a.upcast_ref(), "draft-item-grant-rank-save")
            .unwrap()
            .downcast::<gtk::Button>()
            .unwrap()
            .emit_clicked();
        let context = gtk::glib::MainContext::default();
        for _ in 0..50 {
            while context.pending() {
                context.iteration(false);
            }
            if find(b.upcast_ref(), "draft-item-grant-rank")
                .and_then(|w| w.downcast::<gtk::SpinButton>().ok())
                .is_some_and(|s| s.value_as_int() == 20)
            {
                break;
            }
        }
        assert_eq!(
            find(b.upcast_ref(), "draft-item-grant-rank")
                .unwrap()
                .downcast::<gtk::SpinButton>()
                .unwrap()
                .value_as_int(),
            20
        );
        let c = Catalog::new(&release);
        assert_eq!(ctrl.snapshot().skill_slots(&c).used, 0);
        assert_eq!(ctrl.snapshot().item_grant_views(1, &c)[0].rank, Some(20));
        let owner = ctrl.snapshot().item_grant_views(1, &c)[0].owner.clone();
        ctrl.edit(|w, c| {
            w.set_item_grant_support(&owner, 0, Some("Metadata/Items/Gems/SupportGemLacerate"), c)
        })
        .unwrap();
        assert_eq!(ctrl.snapshot().item_grant_views(1, &c)[0].supports.len(), 1);
    }

    #[test]
    #[ignore = "requires actual current source and disposable Wayland display"]
    fn native_current_unique_grant_rank_shared_without_ordinary_slot() {
        gtk::init().unwrap();
        let db = Rc::new(Store::memory().unwrap());
        let release =
            std::path::PathBuf::from(std::env::var_os("EXILE_QA_SOURCE_RELEASE").unwrap());
        catalog::verify_rule_catalog(&release).unwrap();
        let build = db
            .create("Unique grant QA", "Witch", "Infernalist", false)
            .unwrap();
        let ctrl = Controller::open(&build, &release, db.clone(), Rc::new(|_| {})).unwrap();
        ctrl.edit(|w, c| {
            w.level = Some(90);
            w.equip_base(loadout::Slot::Body, Some("unique:407"), c)?;
            Ok(())
        })
        .unwrap();
        let window = gtk::Window::builder()
            .default_width(1030)
            .default_height(720)
            .build();
        window.add_css_class("planner-app");
        crate::build_view::install_theme(&window);
        let a = gem_board(ctrl.clone());
        let b = gem_board(ctrl.clone());
        window.set_child(Some(&super::super::scrolled(&a)));
        window.present();
        let context = gtk::glib::MainContext::default();
        while context.iteration(false) {}
        let rank = find(a.upcast_ref(), "draft-item-grant-rank")
            .unwrap()
            .downcast::<gtk::SpinButton>()
            .unwrap();
        assert_eq!(rank.value_as_int(), 0);
        rank.set_value(14.);
        find(a.upcast_ref(), "draft-item-grant-rank-save")
            .unwrap()
            .downcast::<gtk::Button>()
            .unwrap()
            .emit_clicked();
        window.set_child(Some(&super::super::scrolled(&b)));
        while context.iteration(false) {}
        assert_eq!(
            find(b.upcast_ref(), "draft-item-grant-rank")
                .unwrap()
                .downcast::<gtk::SpinButton>()
                .unwrap()
                .value_as_int(),
            14
        );
        let c = Catalog::new(&release);
        let draft = ctrl.snapshot();
        assert_eq!(draft.skill_slots(&c).used, 0);
        for set in [1, 2] {
            let view = draft.item_grant_views(set, &c);
            assert_eq!(view.len(), 1);
            assert_eq!(
                view[0].owner.skill_id,
                "Metadata/Items/Gems/SkillGemMistRaven"
            );
            assert_eq!(view[0].rank, Some(14));
        }
        if c.skill_detail("Metadata/Items/Gems/SkillGemMistRaven")
            .unwrap()["sourceMinionWeaponCommand"]["animationDerivedTime"]
            == true
        {
            fn text(w: &gtk::Widget) -> String {
                if let Some(l) = w.downcast_ref::<gtk::Label>() {
                    return l.text().to_string();
                }
                let mut out = String::new();
                let mut child = w.first_child();
                while let Some(c) = child {
                    out.push_str(&text(&c));
                    out.push(' ');
                    child = c.next_sibling();
                }
                out
            }
            for board in [&a, &b] {
                let item = find(board.upcast_ref(), "draft-item-grant").unwrap();
                let labels = text(&item);
                assert!(
                    labels.contains("Swoop")
                        && labels.contains("330")
                        && labels.contains("495")
                        && labels.contains("Mirror Breaker")
                        && labels.contains("1100.0–1650.0")
                        && labels.contains("Animation-dependent duration"),
                    "{labels}"
                );
                assert!(find(board.upcast_ref(), "minion-command-current").is_some());
                assert!(!labels.contains("modeled DPS / minion"), "{labels}");
            }
        }
        let owner = draft.item_grant_views(1, &c)[0].owner.clone();
        ctrl.edit(|w, c| {
            w.set_item_grant_support(
                &owner,
                0,
                Some("Metadata/Items/Gems/SupportGemMinionMastery"),
                c,
            )
        })
        .unwrap();
        assert_eq!(ctrl.snapshot().item_grant_views(2, &c)[0].supports.len(), 1);
        ctrl.edit(|w, c| w.equip_base(loadout::Slot::Body, None, c))
            .unwrap();
        while context.iteration(false) {}
        assert!(find(b.upcast_ref(), "draft-item-grant-rank").is_none());
        window.close();
    }

    #[test]
    #[ignore = "requires actual v18 source and disposable Wayland display"]
    fn native_equipped_companion_plan_shared_across_both_boards() {
        gtk::init().unwrap();
        let db = Rc::new(Store::memory().unwrap());
        let release =
            std::path::PathBuf::from(std::env::var_os("EXILE_QA_SOURCE_RELEASE").unwrap());
        catalog::verify_rule_catalog(&release).unwrap();
        let build = db
            .create("Squire fixture", "Duelist", "Knight", false)
            .unwrap();
        let ctrl = Controller::open(&build, &release, db.clone(), Rc::new(|_| {})).unwrap();
        let graph = ctrl.route_graph().unwrap();
        let route = passives::RouteState::default();
        let path = graph.shortest_route(&route, "52006").unwrap().unwrap();
        let route = graph.apply_route(&route, &path).unwrap();
        db.save_route_at(build.id, 0, &route.to_json(), &release)
            .unwrap();
        ctrl.edit(|w, _| {
            w.level = Some(90);
            Ok(())
        })
        .unwrap();
        let a = gem_board(ctrl.clone());
        let b = gem_board(ctrl.clone());
        let pane = vertical(6);
        pane.append(&a);
        pane.append(&b);
        let win = gtk::Window::builder()
            .default_width(1030)
            .default_height(720)
            .build();
        win.add_css_class("planner-app");
        crate::build_view::install_theme(&win);
        win.set_child(Some(&scrolled(&pane)));
        win.present();
        let context = gtk::glib::MainContext::default();
        while context.iteration(false) {}
        find(a.upcast_ref(), "equipped-companion-edit")
            .unwrap()
            .downcast::<gtk::Button>()
            .unwrap()
            .emit_clicked();
        let dialog = gtk::Window::list_toplevels()
            .into_iter()
            .find(|w| w.is_visible() && w.widget_name() == "equipped-companion-editor")
            .unwrap();
        find(&dialog, "equipped-companion-owner-rank")
            .unwrap()
            .downcast::<gtk::Entry>()
            .unwrap()
            .set_text("20");
        let c = Catalog::new(&release);
        let owner = "Metadata/Items/Gems/SkillGemAscendancySquireCompanion";
        let grant = builds::drafts::equipped_companion::Grant::checked(
            &ctrl.tree_data().unwrap(),
            &ctrl.class,
            &ctrl.ascendancy,
            &route,
            &c,
            owner,
        )
        .unwrap();
        let main = "Metadata/Items/Weapons/OneHandWeapons/OneHandMaces/FourOneHandMace1";
        let skill = "Metadata/Items/Gems/SkillGemSunder";
        let weapons = grant
            .weapon_choices(loadout::Slot::MainHand, "", &c)
            .unwrap();
        let skill_rows = grant.skill_choices("", &c).unwrap();
        let main_index = weapons.iter().position(|v| v["id"] == main).unwrap() + 1;
        let skill_index = skill_rows.iter().position(|v| v["id"] == skill).unwrap();
        find(&dialog, "equipped-companion-main")
            .unwrap()
            .downcast::<gtk::DropDown>()
            .unwrap()
            .set_selected(main_index as u32);
        let mut selected_armour = Vec::new();
        for slot in grant.armour_slots() {
            let rows = grant.equipment_choices(slot, "", &c).unwrap();
            let select = find(&dialog, &format!("equipped-companion-{}", slot.key()))
                .unwrap()
                .downcast::<gtk::DropDown>()
                .unwrap();
            select.set_selected(1);
            selected_armour.push((
                slot,
                rows[0]["id"].as_str().unwrap().to_owned(),
                rows[0]["name"].as_str().unwrap().to_owned(),
            ));
        }
        find(&dialog, "equipped-companion-skill")
            .unwrap()
            .downcast::<gtk::DropDown>()
            .unwrap()
            .set_selected(skill_index as u32);
        find(&dialog, "equipped-companion-skill-rank")
            .unwrap()
            .downcast::<gtk::SpinButton>()
            .unwrap()
            .set_value(20.);
        find(&dialog, "equipped-companion-add-skill")
            .unwrap()
            .downcast::<gtk::Button>()
            .unwrap()
            .emit_clicked();
        find(&dialog, "equipped-companion-save")
            .unwrap()
            .downcast::<gtk::Button>()
            .unwrap()
            .emit_clicked();
        assert!(!dialog.is_visible());
        fn text(w: &gtk::Widget) -> String {
            if let Some(l) = w.downcast_ref::<gtk::Label>() {
                return l.text().to_string();
            }
            let mut rows = Vec::new();
            let mut child = w.first_child();
            while let Some(c) = child {
                rows.push(text(&c));
                child = c.next_sibling();
            }
            rows.join(" ")
        }
        let card =
            |root: &gtk::Box| text(&find(root.upcast_ref(), "equipped-companion-card").unwrap());
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(30);
        while std::time::Instant::now() < deadline {
            while context.pending() {
                context.iteration(false);
            }
            if card(&a).contains("STR 170") && card(&b).contains("STR 170") {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        assert_eq!(card(&a), card(&b));
        assert!(
            card(&a).contains("STR 170")
                && card(&a).contains("DEX 120")
                && card(&a).contains("INT 120"),
            "{}",
            card(&a)
        );
        assert!(card(&a).contains("Sunder · rank 20"));
        for (slot, id, name) in selected_armour {
            assert_eq!(
                ctrl.snapshot().companion_plans()[0].equipment(slot),
                Some(id.as_str())
            );
            assert!(card(&a).contains(&name), "missing {name}: {}", card(&a));
            assert!(ctrl.snapshot().loadout.equipped(slot).is_none());
        }

        assert!(
            card(&a).contains("39.18–65.30 bare weapon-base Physical contribution"),
            "{}",
            card(&a)
        );
        let saved = ctrl.snapshot();
        assert_eq!(
            saved.companion_plans()[0].weapon(loadout::Slot::MainHand),
            Some(main)
        );
        assert!(saved.loadout.equipped(loadout::Slot::MainHand).is_none());
        assert_eq!(saved.skill_slots(&c).used, 0);
        win.close();
    }

    #[test]
    #[ignore = "requires actual v13 source and disposable Wayland display"]
    fn native_granted_command_shares_both_boards_and_owner_rank() {
        gtk::init().unwrap();
        let db = Rc::new(Store::memory().unwrap());
        let release =
            std::path::PathBuf::from(std::env::var_os("EXILE_QA_SOURCE_RELEASE").unwrap());
        catalog::verify_rule_catalog(&release).unwrap();
        let build = db
            .create(
                "Djinn grant fixture",
                "Sorceress",
                "Disciple of Varashta",
                false,
            )
            .unwrap();
        let ctrl = Controller::open(&build, &release, db.clone(), Rc::new(|_| {})).unwrap();
        let graph = ctrl.route_graph().unwrap();
        let mut route = passives::RouteState::default();
        for target in ["34207", "25683"] {
            let path = graph.shortest_route(&route, target).unwrap().unwrap();
            route = graph.apply_route(&route, &path).unwrap();
        }
        db.save_route(build.id, 0, &route.to_json()).unwrap();
        ctrl.edit(|w, _| {
            w.level = Some(90);
            Ok(())
        })
        .unwrap();
        let a = gem_board(ctrl.clone());
        let b = gem_board(ctrl.clone());
        fn text(w: &gtk::Widget) -> String {
            if let Some(l) = w.downcast_ref::<gtk::Label>() {
                return l.text().to_string();
            }
            let mut rows = Vec::new();
            let mut child = w.first_child();
            while let Some(c) = child {
                rows.push(text(&c));
                child = c.next_sibling();
            }
            rows.join(" ")
        }
        let card = |root: &gtk::Box| {
            text(&find(root.upcast_ref(), "draft-granted-command-25683").unwrap())
        };
        for board in [&a, &b] {
            let t = card(board);
            assert!(
                t.contains("Command rank 20") && t.contains("Owning minion effective rank 20"),
                "{t}"
            );
            assert!(
                t.contains("444.0–666.0") && t.contains("1527.0–2291.0"),
                "{t}"
            );
            assert!(
                text(&find(board.upcast_ref(), "draft-gem-capacity").unwrap()).contains("0 / 9")
            );
        }
        let pane = vertical(5);
        pane.append(&a);
        pane.append(&b);
        let win = gtk::Window::builder()
            .default_width(1030)
            .default_height(720)
            .build();
        win.add_css_class("planner-app");
        crate::build_view::install_theme(&win);
        win.set_child(Some(&scrolled(&pane)));
        win.present();
        let context = gtk::glib::MainContext::default();
        while context.iteration(false) {}
        let primary = find(a.upcast_ref(), "draft-granted-command-34207").unwrap();
        find(&primary, "draft-granted-command-socket-0")
            .unwrap()
            .downcast::<gtk::Button>()
            .unwrap()
            .emit_clicked();
        let dialog = gtk::Window::list_toplevels()
            .into_iter()
            .find(|w| w.is_visible() && w.widget_name() == "draft-socket-picker")
            .unwrap();
        let search = find(&dialog, "draft-socket-picker-search")
            .unwrap()
            .downcast::<gtk::SearchEntry>()
            .unwrap();
        search.set_text("Minion Mastery");
        search.emit_by_name::<()>("activate", &[]);
        find(&dialog, "draft-socket-picker-save")
            .unwrap()
            .downcast::<gtk::Button>()
            .unwrap()
            .emit_clicked();
        assert!(!dialog.is_visible());
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(30);
        while std::time::Instant::now() < deadline {
            while context.pending() {
                context.iteration(false);
            }
            if card(&a).contains("Owning minion effective rank 21")
                && card(&b).contains("Owning minion effective rank 21")
            {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        assert_eq!(card(&a), card(&b));
        assert!(
            card(&a).contains("Owning minion effective rank 21"),
            "{}",
            card(&a)
        );
        let c = Catalog::new(&release);
        assert_eq!(ctrl.snapshot().skill_slots(&c).used, 0);
        assert_eq!(
            ctrl.snapshot().loadout.groups()[0].supports(),
            &["Metadata/Items/Gems/SupportGemMinionMastery".to_string()]
        );
        let baseline = card(&a);
        let minions = super::super::minions(ctrl.clone());
        win.set_child(Some(&minions));
        while context.iteration(false) {}
        let field = find(minions.upcast_ref(), "minion-recent-damaging-skills")
            .unwrap()
            .downcast::<gtk::SpinButton>()
            .unwrap();
        assert_eq!(field.value_as_int(), -1);
        field.set_value(3.);
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(30);
        while std::time::Instant::now() < deadline {
            while context.pending() {
                context.iteration(false);
            }
            if text(minions.upcast_ref())
                .contains("Explicit scenario: 3 different damaging skills used recently")
            {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        assert!(
            text(minions.upcast_ref())
                .contains("Explicit scenario: 3 different damaging skills used recently"),
            "{}",
            text(minions.upcast_ref())
        );
        assert_eq!(card(&a), baseline);
        win.close();
    }

    #[test]
    #[ignore = "requires actual v14 source and disposable Wayland display"]
    fn native_weapon_commands_share_cards_and_ally_scenario() {
        gtk::init().unwrap();
        let db = Rc::new(Store::memory().unwrap());
        let release =
            std::path::PathBuf::from(std::env::var_os("EXILE_QA_SOURCE_RELEASE").unwrap());
        catalog::verify_rule_catalog(&release).unwrap();
        let build = db
            .create("Weapon command fixture", "Witch", "Infernalist", false)
            .unwrap();
        let ctrl = Controller::open(&build, &release, db.clone(), Rc::new(|_| {})).unwrap();
        ctrl.edit(|w, c| {
            w.level = Some(90);
            w.place_skill(0, "Metadata/Items/Gems/SkillGemSkeletalArsonist", c)?;
            w.set_planned_gem_level(0, Some(20), c)?;
            w.equip_base(
                loadout::Slot::MainHand,
                Some("Metadata/Items/Weapons/TwoHandWeapons/Staves/FourStaffUnique4"),
                c,
            )?;
            let grant = w
                .item_grant_views(1, c)
                .into_iter()
                .find(|r| r.owner.skill_id == "Metadata/Items/Gems/SkillGemSpiralingConspiracy")
                .unwrap();
            w.record_item_grant_rank(&grant.owner, Some(20), c)?;
            Ok(())
        })
        .unwrap();
        fn text(w: &gtk::Widget) -> String {
            if let Some(l) = w.downcast_ref::<gtk::Label>() {
                return l.text().to_string();
            }
            let mut rows = Vec::new();
            let mut child = w.first_child();
            while let Some(c) = child {
                rows.push(text(&c));
                child = c.next_sibling();
            }
            rows.join(" ")
        }
        let a = gem_board(ctrl.clone());
        let b = gem_board(ctrl.clone());
        for board in [&a, &b] {
            let item = find(board.upcast_ref(), "draft-item-grant").unwrap();
            let labels = text(&item);
            assert!(
                labels.contains("599.5–902.0") && labels.contains("Ravens expended"),
                "{labels}"
            );
        }
        let minions = super::super::minions(ctrl.clone());
        let win = gtk::Window::builder()
            .default_width(1030)
            .default_height(720)
            .build();
        win.add_css_class("planner-app");
        crate::build_view::install_theme(&win);
        win.set_child(Some(&minions));
        win.present();
        let context = gtk::glib::MainContext::default();
        while context.iteration(false) {}
        let expander = find(minions.upcast_ref(), "command-ally-scenario")
            .expect("shared ally scenario expander")
            .downcast::<gtk::Expander>()
            .unwrap();
        expander.set_expanded(true);
        while context.iteration(false) {}
        for (name, value) in [
            ("command-ally-max", 1200.),
            ("command-ally-current", 999.),
            ("command-ally-quality", 20.),
        ] {
            find(minions.upcast_ref(), name)
                .unwrap()
                .downcast::<gtk::SpinButton>()
                .unwrap()
                .set_value(value);
        }
        let eligible = find(minions.upcast_ref(), "command-ally-eligible")
            .unwrap()
            .downcast::<gtk::CheckButton>()
            .unwrap();
        assert!(!eligible.is_active());
        assert!(!text(minions.upcast_ref()).contains("Explicit eligible ally: +144.0"));
        eligible.set_active(true);
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(30);
        while std::time::Instant::now() < deadline {
            while context.pending() {
                context.iteration(false);
            }
            if text(minions.upcast_ref()).contains("Explicit eligible ally: +144.0") {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        let labels = text(minions.upcast_ref());
        assert!(
            labels.contains("Explicit eligible ally: +144.0") && labels.contains("441.0–699.0"),
            "{labels}"
        );
        eligible.set_active(false);
        assert!(!text(minions.upcast_ref()).contains("Explicit eligible ally: +144.0"));
        let before = db.export_backup(build.id).unwrap();
        let stats = super::super::draft_overview::known_sheet(&build, &ctrl);
        win.set_child(Some(&stats));
        for id in ["condition-minion-scenario", "command-ally-scenario"] {
            while context.iteration(false) {}
            find(stats.upcast_ref(), id)
                .unwrap()
                .downcast::<gtk::Expander>()
                .unwrap()
                .set_expanded(true);
        }
        while context.iteration(false) {}
        for (name, value) in [
            ("command-ally-max", 1200.),
            ("command-ally-current", 999.),
            ("command-ally-quality", 20.),
        ] {
            find(stats.upcast_ref(), name)
                .unwrap()
                .downcast::<gtk::SpinButton>()
                .unwrap()
                .set_value(value);
        }
        let eligible = find(stats.upcast_ref(), "command-ally-eligible")
            .unwrap()
            .downcast::<gtk::CheckButton>()
            .unwrap();
        let apply = find(stats.upcast_ref(), "condition-minion-scenario-apply")
            .unwrap()
            .downcast::<gtk::Button>()
            .unwrap();
        let read_group = || {
            while context.iteration(false) {}
            let name = "condition-group-Metadata/Items/Gems/SkillGemSkeletalArsonist";
            let group = find(stats.upcast_ref(), name)
                .unwrap_or_else(|| panic!("Missing condition group: {}", text(stats.upcast_ref())))
                .downcast::<gtk::Expander>()
                .unwrap();
            group.set_expanded(true);
            while context.iteration(false) {}
            text(group.upcast_ref())
        };
        eligible.set_active(true);
        apply.emit_clicked();
        let scoped = read_group();
        assert!(scoped.contains("Fire 441.0–699.0"), "{scoped}");
        eligible.set_active(false);
        apply.emit_clicked();
        let unscoped = read_group();
        assert!(!unscoped.contains("Fire 441.0–699.0"), "{unscoped}");
        assert!(unscoped.contains("eligible ally"), "{unscoped}");
        assert_eq!(db.export_backup(build.id).unwrap(), before);
        win.close();
    }

    #[test]
    #[ignore = "requires actual v15 source and disposable Wayland display"]
    fn native_reaver_rage_shared_roster_and_gem_card() {
        gtk::init().unwrap();
        let db = Rc::new(Store::memory().unwrap());
        let release =
            std::path::PathBuf::from(std::env::var_os("EXILE_QA_SOURCE_RELEASE").unwrap());
        catalog::verify_rule_catalog(&release).unwrap();
        let build = db
            .create("Reaver fixture", "Witch", "Infernalist", false)
            .unwrap();
        let ctrl = Controller::open(&build, &release, db.clone(), Rc::new(|_| {})).unwrap();
        ctrl.edit(|w, c| {
            w.level = Some(90);
            w.place_skill(0, "Metadata/Items/Gems/SkillGemSkeletalReaver", c)?;
            w.set_planned_gem_level(0, Some(20), c)?;
            Ok(())
        })
        .unwrap();
        let before = db.export_backup(build.id).unwrap();
        fn text(w: &gtk::Widget) -> String {
            if let Some(l) = w.downcast_ref::<gtk::Label>() {
                return l.text().to_string();
            }
            let mut rows = Vec::new();
            let mut child = w.first_child();
            while let Some(c) = child {
                rows.push(text(&c));
                child = c.next_sibling();
            }
            rows.join(" ")
        }
        let win = gtk::Window::builder()
            .default_width(1030)
            .default_height(720)
            .build();
        win.add_css_class("planner-app");
        crate::build_view::install_theme(&win);
        let roster = super::super::minions(ctrl.clone());
        win.set_child(Some(&roster));
        win.present();
        let context = gtk::glib::MainContext::default();
        while context.iteration(false) {}
        let spin = find(roster.upcast_ref(), "minion-base-rage")
            .unwrap()
            .downcast::<gtk::SpinButton>()
            .unwrap();
        assert_eq!(spin.adjustment().upper(), 30.);
        let baseline = text(roster.upcast_ref());
        assert!(
            baseline.contains("65–121 damage per hit") && baseline.contains("Enrage"),
            "{baseline}"
        );
        spin.set_value(30.);
        while context.iteration(false) {}
        let scoped = text(roster.upcast_ref());
        assert!(
            scoped.contains("85–157 damage per hit") && scoped.contains("2.29 actions/s"),
            "{scoped}"
        );
        spin.set_value(-1.);
        assert!(text(roster.upcast_ref()).contains("65–121 damage per hit"));
        let board = gem_board(ctrl.clone());
        win.set_child(Some(&super::super::scrolled(&board)));
        while context.iteration(false) {}
        let spin = find(board.upcast_ref(), "minion-base-rage")
            .expect("Reaver per-skill scenario")
            .downcast::<gtk::SpinButton>()
            .unwrap();
        assert_eq!(spin.adjustment().upper(), 30.);
        spin.set_value(30.);
        while context.iteration(false) {}
        let labels = text(board.upcast_ref());
        assert!(
            labels.contains("85–157") && labels.contains("Enrage"),
            "{labels}"
        );
        let stats = super::super::draft_overview::known_sheet(&build, &ctrl);
        win.set_child(Some(&super::super::scrolled(&stats)));
        while context.iteration(false) {}
        find(stats.upcast_ref(), "condition-minion-scenario")
            .unwrap()
            .downcast::<gtk::Expander>()
            .unwrap()
            .set_expanded(true);
        while context.iteration(false) {}
        find(stats.upcast_ref(), "minion-base-rage")
            .unwrap()
            .downcast::<gtk::SpinButton>()
            .unwrap()
            .set_value(30.);
        find(stats.upcast_ref(), "condition-minion-scenario-apply")
            .unwrap()
            .downcast::<gtk::Button>()
            .unwrap()
            .emit_clicked();
        while context.iteration(false) {}
        let group = find(
            stats.upcast_ref(),
            "condition-group-Metadata/Items/Gems/SkillGemSkeletalReaver",
        )
        .unwrap()
        .downcast::<gtk::Expander>()
        .unwrap();
        group.set_expanded(true);
        while context.iteration(false) {}
        let labels = text(group.upcast_ref());
        assert!(
            labels.contains("Physical 85.0–157.0") && labels.contains("2 Rage"),
            "{labels}"
        );
        assert_eq!(db.export_backup(build.id).unwrap(), before);
        win.close();
    }

    #[test]
    #[ignore = "requires actual v16 source and disposable Wayland display"]
    fn native_frost_mage_ice_armour_shared_recipient_reference() {
        gtk::init().unwrap();
        let db = Rc::new(Store::memory().unwrap());
        let release =
            std::path::PathBuf::from(std::env::var_os("EXILE_QA_SOURCE_RELEASE").unwrap());
        catalog::verify_rule_catalog(&release).unwrap();
        let build = db
            .create("Frost Mage fixture", "Witch", "Infernalist", false)
            .unwrap();
        let ctrl = Controller::open(&build, &release, db.clone(), Rc::new(|_| {})).unwrap();
        ctrl.edit(|w, c| {
            w.level = Some(90);
            w.place_skill(0, "Metadata/Items/Gems/SkillGemSkeletalFrostMage", c)?;
            w.set_planned_gem_level(0, Some(20), c)?;
            Ok(())
        })
        .unwrap();
        let before = db.export_backup(build.id).unwrap();
        fn text(w: &gtk::Widget) -> String {
            if let Some(l) = w.downcast_ref::<gtk::Label>() {
                return l.text().to_string();
            }
            let mut rows = Vec::new();
            let mut child = w.first_child();
            while let Some(c) = child {
                rows.push(text(&c));
                child = c.next_sibling();
            }
            rows.join(" ")
        }
        let win = gtk::Window::builder()
            .default_width(1030)
            .default_height(720)
            .build();
        win.add_css_class("planner-app");
        crate::build_view::install_theme(&win);
        let roster = super::super::minions(ctrl.clone());
        win.set_child(Some(&roster));
        win.present();
        let context = gtk::glib::MainContext::default();
        while context.iteration(false) {}
        let baseline = text(roster.upcast_ref());
        assert!(
            baseline.contains("Reactive Cold base reference 107–160")
                && baseline.contains("40% less damage taken from Hits"),
            "{baseline}"
        );
        let spin = find(roster.upcast_ref(), "ice-armour-recipient-hit")
            .unwrap()
            .downcast::<gtk::SpinButton>()
            .unwrap();
        spin.set_value(1000.);
        while context.iteration(false) {}
        let values = "1000.0 before Ice Armour → 600.0 after Ice Armour";
        let scoped = text(roster.upcast_ref());
        assert!(scoped.contains(values), "{scoped}");
        spin.set_value(-1.);
        assert!(!text(roster.upcast_ref()).contains(values));
        let board = gem_board(ctrl.clone());
        win.set_child(Some(&super::super::scrolled(&board)));
        while context.iteration(false) {}
        find(board.upcast_ref(), "ice-armour-recipient-hit")
            .unwrap()
            .downcast::<gtk::SpinButton>()
            .unwrap()
            .set_value(1000.);
        while context.iteration(false) {}
        let labels = text(board.upcast_ref());
        assert!(labels.contains(values), "{labels}");
        let stats = super::super::draft_overview::known_sheet(&build, &ctrl);
        win.set_child(Some(&super::super::scrolled(&stats)));
        while context.iteration(false) {}
        find(stats.upcast_ref(), "condition-minion-scenario")
            .unwrap()
            .downcast::<gtk::Expander>()
            .unwrap()
            .set_expanded(true);
        while context.iteration(false) {}
        find(stats.upcast_ref(), "ice-armour-recipient-hit")
            .unwrap()
            .downcast::<gtk::SpinButton>()
            .unwrap()
            .set_value(1000.);
        find(stats.upcast_ref(), "condition-minion-scenario-apply")
            .unwrap()
            .downcast::<gtk::Button>()
            .unwrap()
            .emit_clicked();
        while context.iteration(false) {}
        let group = find(
            stats.upcast_ref(),
            "condition-group-Metadata/Items/Gems/SkillGemSkeletalFrostMage",
        )
        .unwrap()
        .downcast::<gtk::Expander>()
        .unwrap();
        group.set_expanded(true);
        while context.iteration(false) {}
        let labels = text(group.upcast_ref());
        assert!(labels.contains(values), "{labels}");
        assert_eq!(db.export_backup(build.id).unwrap(), before);
        win.close();
    }

    #[test]
    #[ignore = "requires a local GTK display"]
    fn native_hound_grant_shares_both_boards_without_a_gem_slot() {
        gtk::init().unwrap();
        let db = Rc::new(Store::memory().unwrap());
        let build = db
            .create("Grant fixture", "Witch", "Infernalist", false)
            .unwrap();
        let release = catalog::default_release();
        let ctrl = Controller::open(&build, &release, db.clone(), Rc::new(|_| {})).unwrap();
        let mut route = passives::RouteState::default();
        for id in ["39470", "17754", "770", "10694"] {
            route = ctrl.route_graph().unwrap().toggle(&route, id).unwrap();
        }
        db.save_route(build.id, 0, &route.to_json()).unwrap();
        let a = gem_board(ctrl.clone());
        let b = gem_board(ctrl.clone());
        fn text(w: &gtk::Widget) -> String {
            if let Some(l) = w.downcast_ref::<gtk::Label>() {
                return l.text().to_string();
            }
            let mut rows = Vec::new();
            let mut child = w.first_child();
            while let Some(c) = child {
                rows.push(text(&c));
                child = c.next_sibling();
            }
            rows.join(" ")
        }
        let card = |root: &gtk::Box| text(&find(root.upcast_ref(), "draft-hound-grant").unwrap());
        assert!(card(&a).contains("Granted roster capacity 3"));
        assert!(card(&a).contains("Set the build's character level"));
        ctrl.edit(|w, _| {
            w.level = Some(84);
            Ok(())
        })
        .unwrap();
        // Workspace commits intentionally schedule redraw on GTK's idle loop.
        // Wait for that real listener rather than reading the stale prior frame.
        let context = gtk::glib::MainContext::default();
        for _ in 0..100 {
            while context.pending() {
                context.iteration(false);
            }
            if card(&a).contains("Effective level 19") && card(&b).contains("Effective level 19") {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        for board in [&a, &b] {
            let read = card(board);
            assert!(read.contains("Effective level 19"), "{read}");
            assert!(read.contains("Basic action"), "{read}");
            assert!(read.contains("DPS"), "{read}");
            assert!(
                text(&find(board.upcast_ref(), "draft-gem-capacity").unwrap()).contains("0 / 9")
            );
        }
        assert_eq!(card(&a), card(&b));
        assert!(ctrl.snapshot().loadout.groups().is_empty());
        let pane = vertical(5);
        pane.append(&a);
        pane.append(&b);
        let win = gtk::Window::builder()
            .default_width(1030)
            .default_height(720)
            .build();
        win.add_css_class("planner-app");
        crate::build_view::install_theme(&win);
        win.set_child(Some(&scrolled(&pane)));
        win.present();
        while context.iteration(false) {}
        find(a.upcast_ref(), "draft-hound-socket-0")
            .unwrap()
            .downcast::<gtk::Button>()
            .unwrap()
            .emit_clicked();
        let dialog = gtk::Window::list_toplevels()
            .into_iter()
            .find(|w| w.is_visible() && w.widget_name() == "draft-socket-picker")
            .unwrap();
        let search = find(&dialog, "draft-socket-picker-search")
            .unwrap()
            .downcast::<gtk::SearchEntry>()
            .unwrap();
        search.set_text("Meat Shield II");
        search.emit_by_name::<()>("activate", &[]);
        find(&dialog, "draft-socket-picker-save")
            .unwrap()
            .downcast::<gtk::Button>()
            .unwrap()
            .emit_clicked();
        assert!(!dialog.is_visible());
        while context.iteration(false) {}
        find(b.upcast_ref(), "draft-hound-count")
            .unwrap()
            .downcast::<gtk::SpinButton>()
            .unwrap()
            .set_value(3.);
        find(b.upcast_ref(), "draft-hound-count-save")
            .unwrap()
            .downcast::<gtk::Button>()
            .unwrap()
            .emit_clicked();
        while context.iteration(false) {}
        for board in [&a, &b] {
            assert!(card(board).contains("3 ×"), "{}", card(board));
            assert!(card(board).contains("Meat Shield II"), "{}", card(board));
            assert!(
                text(&find(board.upcast_ref(), "draft-gem-capacity").unwrap()).contains("0 / 9")
            );
        }
        let (_, saved) = db.load_workspace(build.id, &release).unwrap().unwrap();
        assert_eq!(
            saved.loadout.groups()[0].supports(),
            &["Metadata/Items/Gems/SupportGemMeatShieldTwo".to_owned()]
        );
        assert_eq!(
            saved.reservation_count(1, app_core::ascendancy_grants::HOUND_GEM),
            Some(3)
        );
        win.close();
    }

    #[test]
    #[ignore = "requires a local GTK display"]
    fn native_draft_skill_levels_refresh_combat_subtotals_on_both_boards() {
        gtk::init().unwrap();
        let db = Rc::new(Store::memory().unwrap());
        let build = db
            .create("Screenshot case", "Shadow", "Assassin", false)
            .unwrap();
        let release = catalog::default_release();
        let legacy = db
            .create("Old gem draft", "Shadow", "Assassin", false)
            .unwrap();
        let legacy_ctrl = Controller::open(&legacy, &release, db.clone(), Rc::new(|_| {})).unwrap();
        legacy_ctrl
            .edit(|w, catalog| {
                w.loadout =
                    w.loadout
                        .set_skill_group(0, "Metadata/Items/Gem/SkillGemEntangle", catalog)?;
                Ok(())
            })
            .unwrap();
        let ctrl = Controller::open(&build, &release, db.clone(), Rc::new(|_| {})).unwrap();
        let context = gtk::glib::MainContext::default();
        let pane = vertical(5);
        let overview = gem_board(ctrl.clone());
        let skill_page = gem_board(ctrl.clone());
        pane.append(&overview);
        pane.append(&skill_page);
        let win = gtk::Window::builder()
            .default_width(1030)
            .default_height(720)
            .build();
        win.add_css_class("planner-app");
        crate::build_view::install_theme(&win);
        win.set_child(Some(&scrolled(&pane)));
        win.present();
        let node_text = |root: &gtk::Box, name: &str| {
            fn text(node: &gtk::Widget) -> String {
                if let Some(label) = node.downcast_ref::<gtk::Label>() {
                    return label.text().to_string();
                }
                let mut lines = Vec::new();
                let mut child = node.first_child();
                while let Some(w) = child {
                    lines.push(text(&w));
                    child = w.next_sibling();
                }
                lines.join(" ")
            }
            text(&find(root.upcast_ref(), name).unwrap_or_else(|| panic!("missing {name}")))
        };
        let legacy_board = gem_board(legacy_ctrl);
        assert!(node_text(&legacy_board, "draft-gem-level-0").contains("Level 1 preview"));
        assert!(node_text(&legacy_board, "draft-gem-calculation-0").contains("Fissure"));
        assert!(
            node_text(&legacy_board, "draft-gem-calculation-0").contains("tooltip DPS (subtotal)")
        );
        let (_, legacy_saved) = db.load_workspace(legacy.id, &release).unwrap().unwrap();
        assert_eq!(legacy_saved.loadout.groups()[0].level(), None);
        let open = |button: &str, query: &str| {
            find(overview.upcast_ref(), button)
                .unwrap()
                .downcast::<gtk::Button>()
                .unwrap()
                .emit_clicked();
            let d = gtk::Window::list_toplevels()
                .into_iter()
                .find(|w| w.is_visible() && w.widget_name() == "draft-socket-picker")
                .unwrap();
            let search = find(&d, "draft-socket-picker-search")
                .unwrap()
                .downcast::<gtk::SearchEntry>()
                .unwrap();
            search.set_text(query);
            search.emit_by_name::<()>("activate", &[]);
            d
        };
        let save = |d: &gtk::Widget| {
            find(d, "draft-socket-picker-save")
                .unwrap()
                .downcast::<gtk::Button>()
                .unwrap()
                .emit_clicked();
            assert!(!d.is_visible(), "gem must save to this build");
            while context.iteration(false) {}
        };
        for (i, query, expected) in [(0, "Entangle", 1), (1, "Blade Plunge", 5)] {
            let d = open(&format!("draft-empty-main-{i}"), query);
            let level = find(&d, "draft-socket-picker-level")
                .unwrap()
                .downcast::<gtk::SpinButton>()
                .unwrap();
            assert_eq!(level.value_as_int(), expected);
            assert_eq!(level.adjustment().lower(), f64::from(expected));
            save(&d);
        }
        // Mirror the user's linked Entangle setup.
        for (i, query) in ["Accelerated Growth", "Cold Attunement", "Heft"]
            .into_iter()
            .enumerate()
        {
            let d = open(&format!("draft-gem-socket-0-{i}"), query);
            save(&d);
        }
        for root in [&overview, &skill_page] {
            assert_eq!(node_text(root, "draft-gem-level-1"), "Base gem level 5");
            assert!(node_text(root, "draft-gem-base-cost-0").contains("9 Mana"));
            assert!(node_text(root, "draft-gem-base-cost-1").contains("806 Mana/min"));
            let e = node_text(root, "draft-gem-calculation-0");
            assert!(e.contains("Fissure") && e.contains("Vine"), "{e}");
            assert!(
                e.contains("tooltip DPS (subtotal)") && e.contains("1.11 casts/s"),
                "{e}"
            );
            assert!(find(root.upcast_ref(), "skill-inspector").is_some());
            let blade = node_text(root, "draft-gem-calculation-1");
            assert!(
                blade.contains("34.80 base damage/s") && !blade.contains("hit subtotal"),
                "{blade}"
            );
        }
        let d = open("draft-main-gem-0", "Entangle");
        find(&d, "draft-socket-picker-level")
            .unwrap()
            .downcast::<gtk::SpinButton>()
            .unwrap()
            .set_value(10.);
        save(&d);
        for root in [&overview, &skill_page] {
            assert_eq!(node_text(root, "draft-gem-level-0"), "Base gem level 10");
            assert!(node_text(root, "draft-gem-base-cost-0").contains("32 Mana"));
        }
        let d = open("draft-gem-socket-0-2", "Physical Mastery");
        save(&d);
        for root in [&overview, &skill_page] {
            assert!(node_text(root, "draft-gem-calculation-0").contains("Effective gem level 11"));
        }
        // The sword lives in Set II; it must not affect Set I calculations.
        ctrl.edit(|w, r| {
            w.weapon_view = 2;
            w.equip_base(
                Slot::MainHand,
                Some("Metadata/Items/Weapons/TwoHandWeapons/TwoHandSwords/FourTwoHandSword1"),
                r,
            )
        })
        .unwrap();
        while context.iteration(false) {}
        for root in [&overview, &skill_page] {
            assert!(node_text(root, "draft-gem-calculation-1").contains("hit subtotal"));
        }
        ctrl.edit(|w, _| {
            w.weapon_view = 1;
            Ok(())
        })
        .unwrap();
        while context.iteration(false) {}
        for root in [&overview, &skill_page] {
            assert!(!node_text(root, "draft-gem-calculation-1").contains("hit subtotal"));
        }
        let (_, workspace) = db.load_workspace(build.id, &release).unwrap().unwrap();
        assert_eq!(workspace.loadout.groups()[0].supports().len(), 3);
        assert_eq!(workspace.loadout.groups()[0].level(), Some(10));
        assert_eq!(workspace.loadout.groups()[1].level(), Some(5));
        assert_eq!(
            db.list()
                .unwrap()
                .iter()
                .filter(|b| b.name == "Screenshot case")
                .count(),
            1
        );
        win.close();
    }

    #[test]
    #[ignore = "requires a local GTK display"]
    fn native_shared_skill_system_crosses_attack_spell_and_persistent_builds() {
        gtk::init().unwrap();
        let db = Rc::new(Store::memory().unwrap());
        let release = catalog::default_release();
        let catalog = Catalog::new(&release);
        let id = |name| {
            catalog::search_gems(&release, Module::Skills, name)
                .unwrap()
                .into_iter()
                .find(|m| m.name == name && catalog.socketable_skill(&m.id).is_some())
                .unwrap()
                .id
        };
        let attack = db
            .create("Shared attack QA", "Warrior", "Titan", false)
            .unwrap();
        let spell = db
            .create("Shared spell QA", "Sorceress", "Stormweaver", false)
            .unwrap();
        let id_blade = id("Sunder");
        let id_molten = id("Molten Blast");
        let id_spark = id("Spark");
        let id_buff = id("Wind Dancer");
        let warrior = Controller::open(&attack, &release, db.clone(), Rc::new(|_| {})).unwrap();
        let sorceress = Controller::open(&spell, &release, db.clone(), Rc::new(|_| {})).unwrap();
        let mace = catalog::equipment_picker_entries(&release, Module::Bases).unwrap().into_iter()
            .find(|e| e.category == "One Hand Maces" &&
                catalog.gear(&e.id).is_some() &&
                serde_json::from_str::<Value>(&e.detail).unwrap()["properties"]["physical_damage_max"].is_number()
            ).unwrap().id;
        warrior
            .edit(|w, r| {
                w.place_skill(0, &id_blade, r)?;
                w.set_planned_gem_level(0, Some(20), r)?;
                w.place_skill(1, &id_molten, r)?;
                w.set_planned_gem_level(1, Some(20), r)?;
                w.equip_base(Slot::MainHand, Some(&mace), r)
            })
            .unwrap();
        sorceress
            .edit(|w, r| {
                w.place_skill(0, &id_spark, r)?;
                w.place_skill(1, &id_buff, r)?;
                Ok(())
            })
            .unwrap();
        let a = gem_board(warrior.clone());
        let b = gem_board(sorceress.clone());
        let txt = |root: &gtk::Box, name| {
            fn collect(node: &gtk::Widget) -> String {
                if let Some(label) = node.downcast_ref::<gtk::Label>() {
                    return label.text().to_string();
                }
                let mut out = String::new();
                let mut child = node.first_child();
                while let Some(w) = child {
                    out.push_str(&collect(&w));
                    out.push(' ');
                    child = w.next_sibling();
                }
                out
            }
            collect(&find(root.upcast_ref(), name).unwrap_or_else(|| panic!("missing {name}")))
        };
        assert!(txt(&a, "draft-gem-requirements-0").contains("level 90"));
        let weapon = txt(&a, "draft-gem-calculation-0");
        assert!(
            weapon.contains("Wave") && weapon.contains("Shockwave"),
            "{weapon}"
        );
        let typed_result = txt(&a, "draft-gem-calculation-1");
        assert!(
            typed_result.contains("40% Physical")
                && typed_result.contains("60% Fire")
                && !typed_result.contains("tooltip DPS"),
            "{typed_result}"
        );
        let spark = txt(&b, "draft-gem-calculation-0");
        assert!(
            spark.contains("Lightning") && spark.contains("Cold"),
            "{spark}"
        );
        assert_eq!(
            txt(&b, "draft-gem-base-cost-1"),
            "Base Spirit reservation: 30"
        );
        warrior
            .edit(|w, r| w.equip_base(Slot::OffHand, Some(&mace), r))
            .unwrap();
        while gtk::glib::MainContext::default().iteration(false) {}
        let dual = txt(&a, "draft-gem-calculation-0");
        assert!(
            dual.contains("Wave · Main hand") && dual.contains("Wave · Off hand"),
            "{dual}"
        );
        assert!(!dual.contains("tooltip DPS"), "{dual}");
        warrior
            .edit(|w, r| w.equip_base(Slot::MainHand, None, r))
            .unwrap();
        while gtk::glib::MainContext::default().iteration(false) {}
        assert!(txt(&a, "draft-gem-calculation-unavailable-0").contains("weapon"));
        assert!(txt(&b, "draft-gem-calculation-0").contains("Lightning"));
        let (_, saved_spell) = db.load_workspace(spell.id, &release).unwrap().unwrap();
        assert_eq!(saved_spell.loadout.groups().len(), 2);
    }

    #[test]
    #[ignore = "requires a local GTK display"]
    fn native_scheduled_orb_preview_requires_confirmation_and_keeps_cast_separate() {
        gtk::init().unwrap();
        let db = Rc::new(Store::memory().unwrap());
        let release = catalog::default_release();
        let sorc = db
            .create("Orb cadence", "Sorceress", "Stormweaver", false)
            .unwrap();
        let ctrl = Controller::open(&sorc, &release, db, Rc::new(|_| {})).unwrap();
        ctrl.edit(|w, r| {
            w.place_skill(0, "Metadata/Items/Gems/SkillGemOrbOfStorms", r)?;
            w.set_planned_gem_level(0, Some(20), r)
        })
        .unwrap();
        let board = gem_board(ctrl);
        let get = |name| find(board.upcast_ref(), name).unwrap();
        let evidence = get("skill-scheduled-hit-evidence")
            .downcast::<gtk::Label>()
            .unwrap()
            .text();
        assert!(
            evidence.contains("every 4.00 s") && evidence.contains("Base creation cast: 0.80 s"),
            "{evidence}"
        );
        let preview = get("skill-scheduled-hit-preview")
            .downcast::<gtk::Expander>()
            .unwrap();
        assert!(!preview.is_expanded());
        preview.set_expanded(true);
        let confirm = get("skill-scheduled-hit-confirm")
            .downcast::<gtk::CheckButton>()
            .unwrap();
        let result = get("skill-scheduled-hit-result")
            .downcast::<gtk::Label>()
            .unwrap();
        assert!(result.text().is_empty());
        confirm.set_active(true);
        assert!(
            result.text().starts_with("37.6") && result.text().contains("while in range"),
            "{}",
            result.text()
        );
        confirm.set_active(false);
        assert!(result.text().is_empty());
    }

    #[test]
    #[ignore = "requires a local GTK display"]
    fn native_timed_dot_support_changes_total_and_duration_not_damage_per_second() {
        gtk::init().unwrap();
        let db = Rc::new(Store::memory().unwrap());
        let release = catalog::default_release();
        let witch = db.create("Timed DoT QA", "Witch", "Lich", false).unwrap();
        let ctrl = Controller::open(&witch, &release, db, Rc::new(|_| {})).unwrap();
        let id = "Metadata/Items/Gems/SkillGemContagion";
        let support = "Metadata/Items/Gems/SupportGemPersistenceTwo";
        ctrl.edit(|w, r| {
            w.place_skill(0, id, r)?;
            w.set_planned_gem_level(0, Some(20), r)?;
            Ok(())
        })
        .unwrap();
        let board = gem_board(ctrl.clone());
        let text = || {
            find(board.upcast_ref(), "skill-timed-dot-application")
                .unwrap()
                .downcast::<gtk::Label>()
                .unwrap()
                .text()
                .to_string()
        };
        let before = text();
        assert!(
            before.contains("93.90 Chaos damage/s")
                && before.contains("5.00 s")
                && before.contains("469.50 total"),
            "{before}"
        );
        ctrl.edit(|w, r| {
            w.loadout = w.loadout.add_support(0, support, r)?;
            Ok(())
        })
        .unwrap();
        while gtk::glib::MainContext::default().iteration(false) {}
        let after = text();
        assert!(
            after.contains("93.90 Chaos damage/s")
                && after.contains("6.75 s")
                && after.contains("633.83 total"),
            "{after}"
        );
        let scenario = find(board.upcast_ref(), "skill-timed-dot-repeat")
            .unwrap()
            .downcast::<gtk::Expander>()
            .unwrap();
        assert!(!scenario.is_expanded());
        scenario.set_expanded(true);
        let interval = find(scenario.upcast_ref(), "skill-timed-dot-repeat-interval")
            .unwrap()
            .downcast::<gtk::Entry>()
            .unwrap();
        let result = find(scenario.upcast_ref(), "skill-timed-dot-repeat-result")
            .unwrap()
            .downcast::<gtk::Label>()
            .unwrap();
        assert!(result.text().is_empty());
        interval.set_text("9");
        assert!(
            result.text().contains("75.0% of the interval covered")
                && result.text().contains("2.25 s gap")
        );
        interval.set_text("1");
        assert!(result.text().contains("93.90 average") && result.text().contains("100.0%"));
        interval.set_text("0");
        assert!(result.text().contains("positive interval"));
        interval.set_text("");
        assert!(result.text().is_empty());
        assert_eq!(text(), after);
    }

    #[test]
    #[ignore = "requires a local GTK display"]
    fn native_uninfused_gem_cards_label_only_the_pinned_base_hit() {
        gtk::init().unwrap();
        let db = Rc::new(Store::memory().unwrap());
        let release = catalog::default_release();
        let sorc = db
            .create("Normal spell hits", "Sorceress", "Stormweaver", false)
            .unwrap();
        let ctrl = Controller::open(&sorc, &release, db, Rc::new(|_| {})).unwrap();
        ctrl.edit(|w, r| {
            for (slot, gem) in [
                (0, "Metadata/Items/Gems/SkillGemArc"),
                (1, "Metadata/Items/Gems/SkillGemIceNova"),
                (2, "Metadata/Items/Gem/SkillGemFireball"),
            ] {
                w.place_skill(slot, gem, r)?;
                w.set_planned_gem_level(slot, Some(20), r)?;
            }
            Ok(())
        })
        .unwrap();
        let board = gem_board(ctrl);
        for (slot, scope, dps) in [
            (0, "Uninfused Arc · initial target only", "305.20"),
            (1, "Uninfused Ice Nova · self-centred hit only", "183.12"),
            (
                2,
                "Uninfused Fireball · primary projectile hit only",
                "296.48",
            ),
        ] {
            let row = find(
                board.upcast_ref(),
                &format!("repeatable-player-hit-dps-{slot}"),
            )
            .unwrap()
            .downcast::<gtk::Label>()
            .unwrap()
            .text();
            assert!(
                row.contains(&format!("{dps} hit DPS subtotal · {scope}"))
                    && row.contains("alternate origins excluded"),
                "{row}"
            );
        }
    }

    #[test]
    #[ignore = "requires a local GTK display"]
    fn native_cyclone_shows_scoped_hit_without_channel_dps() {
        gtk::init().unwrap();
        let id = "Metadata/Items/Gem/SkillGemCyclone";
        let release = catalog::default_release();
        let catalog = builds::drafts::Catalog::new(&release);
        let detail = catalog.skill_detail(id).unwrap();
        let equipment = [
            serde_json::json!({"slot":"main","category":"Two Hand Swords",
                "catalog_base_units":true,"name":"Chieftain Sword",
                "properties":{"physical_damage_min":39,"physical_damage_max":72,"attack_time":800}
            }),
        ];
        let passives = calc::skill_modifiers::HitModifiers::from_passives(&[
            (
                "Devastation".into(),
                vec!["15% increased [Attack] Area Damage".into()],
            ),
            (
                "Melee Damage".into(),
                vec!["12% increased [Melee] Damage".into()],
            ),
        ]);
        let shared = calc::skill_system::evaluate_group(
            id,
            calc::skill_system::Input {
                detail: &detail,
                base: 20,
                equipment: calc::skill_system::GearContext::from_recorded(&equipment),
                links: Some(&[]),
                passives: &passives,
            },
        );
        let preferred = shared.prefers_catalog();
        let panel = skill_result(0, &detail, 20, shared.damage, &shared.catalog, preferred);
        let mut labels = Vec::new();
        fn read_labels(w: &gtk::Widget, labels: &mut Vec<String>) {
            if let Some(label) = w.downcast_ref::<gtk::Label>() {
                labels.push(label.text().to_string());
            }
            let mut next = w.first_child();
            while let Some(w) = next {
                read_labels(&w, labels);
                next = w.next_sibling();
            }
        }
        read_labels(panel.upcast_ref(), &mut labels);
        assert!(
            labels
                .iter()
                .any(|label| label.contains("28.00–51.00 hit subtotal")),
            "{labels:?}"
        );
        assert!(find(panel.upcast_ref(), "repeatable-player-hit-dps-0").is_none());
    }

    #[test]
    #[ignore = "requires a local GTK display"]
    fn native_repeatable_player_hit_dps_uses_real_attack_spell_and_active_weapon() {
        gtk::init().unwrap();
        let db = Rc::new(Store::memory().unwrap());
        let release = catalog::default_release();
        let warrior = db
            .create("Attack DPS QA", "Warrior", "Titan", false)
            .unwrap();
        let sorceress = db
            .create("Spell DPS QA", "Sorceress", "Stormweaver", false)
            .unwrap();
        let a = Controller::open(&warrior, &release, db.clone(), Rc::new(|_| {})).unwrap();
        let b = Controller::open(&sorceress, &release, db, Rc::new(|_| {})).unwrap();
        a.edit(|w, r| {
            w.place_skill(0, "Metadata/Items/Gems/SkillGemArmourBreaker", r)?;
            w.set_planned_gem_level(0, Some(20), r)?;
            w.equip_base(
                Slot::MainHand,
                Some("Metadata/Items/Weapons/TwoHandWeapons/TwoHandMaces/FourTwoHandMace2"),
                r,
            )
        })
        .unwrap();
        b.edit(|w, r| {
            w.place_skill(0, "Metadata/Items/Gems/SkillGemComet", r)?;
            w.set_planned_gem_level(0, Some(20), r)?;
            w.place_skill(1, "Metadata/Items/Gems/SkillGemEssenceDrain", r)?;
            w.set_planned_gem_level(1, Some(20), r)
        })
        .unwrap();
        let attack = gem_board(a.clone());
        let spell = gem_board(b.clone());
        let dps_label = |board: &gtk::Box, name: &str| {
            find(board.upcast_ref(), name)
                .unwrap()
                .downcast::<gtk::Label>()
                .unwrap()
                .text()
                .to_string()
        };
        let row_0 = "repeatable-player-hit-dps-0";
        let row_1 = "repeatable-player-hit-dps-1";
        let armour = dps_label(&attack, row_0);
        assert!(
            armour.contains("attacks per second") && armour.contains("Noncritical"),
            "{armour}"
        );
        let comet = dps_label(&spell, row_0);
        assert!(
            comet.contains("463.30 hit DPS subtotal") && comet.contains("0.4167 casts"),
            "{comet}"
        );
        let drain = dps_label(&spell, row_1);
        assert!(
            drain.contains("264.16 hit DPS subtotal") && drain.contains("1.2500 casts"),
            "{drain}"
        );
        a.edit(|w, _| {
            w.weapon_view = 2;
            Ok(())
        })
        .unwrap();
        while gtk::glib::MainContext::default().iteration(false) {}
        assert!(find(attack.upcast_ref(), row_0).is_none());
        a.edit(|w, _| {
            w.weapon_view = 1;
            Ok(())
        })
        .unwrap();
        while gtk::glib::MainContext::default().iteration(false) {}
        assert_eq!(dps_label(&attack, row_0), armour);
        assert_eq!(dps_label(&spell, row_0), comet);
    }

    #[test]
    #[ignore = "requires a local GTK display"]
    fn native_dual_weapon_strike_checks_both_hands_of_the_active_set() {
        gtk::init().unwrap();
        let db = Rc::new(Store::memory().unwrap());
        let release = catalog::default_release();
        let catalog = Catalog::new(&release);
        let sword = catalog::equipment_picker_entries(&release, Module::Bases)
            .unwrap()
            .into_iter()
            .find(|row| {
                row.category == "One Hand Swords"
                    && catalog
                        .gear_record(Slot::MainHand, &row.id)
                        .is_some_and(|item| item["properties"]["physical_damage_max"].is_number())
            })
            .unwrap()
            .id;
        let gem = "Metadata/Items/Gems/SkillGemGladiatorsProwess";
        let collect = |board: &gtk::Box| {
            let scored = find(board.upcast_ref(), "draft-gem-calculation-0").unwrap();
            let mut rows = Vec::new();
            fn descend(widget: &gtk::Widget, rows: &mut Vec<String>) {
                if let Some(label) = widget.downcast_ref::<gtk::Label>() {
                    rows.push(label.text().to_string());
                }
                let mut next = widget.first_child();
                while let Some(node) = next {
                    next = node.next_sibling();
                    descend(&node, rows);
                }
            }
            descend(&scored, &mut rows);
            rows
        };
        let mut expected = None;
        for (class, asc) in [("Warrior", "Titan"), ("Witch", "Infernalist")] {
            let build = db
                .create(&format!("{class} paired strike QA"), class, asc, false)
                .unwrap();
            let ctrl = Controller::open(&build, &release, db.clone(), Rc::new(|_| {})).unwrap();
            ctrl.edit(|w, c| {
                w.place_skill(0, gem, c)?;
                w.set_planned_gem_level(0, Some(20), c)?;
                w.equip_base(Slot::MainHand, Some(&sword), c)?;
                w.equip_base(Slot::OffHand, Some(&sword), c)?;
                w.weapon_view = 2;
                w.equip_base(Slot::MainHand, Some(&sword), c)?;
                w.weapon_view = 1;
                Ok(())
            })
            .unwrap();
            let board = gem_board(ctrl.clone());
            let rows = collect(&board);
            for hand in ["Main hand", "Off hand"] {
                assert!(rows.iter().any(|text| text.contains(hand)), "{rows:?}");
            }
            assert!(!rows.iter().any(|text| text.contains("DPS")));
            if let Some(other) = &expected {
                assert_eq!(&rows, other);
            } else {
                expected = Some(rows);
            }
            ctrl.edit(|w, _| {
                w.weapon_view = 2;
                Ok(())
            })
            .unwrap();
            let board = gem_board(ctrl);
            assert!(find(board.upcast_ref(), "draft-gem-calculation-0").is_none());
            let unavailable = find(board.upcast_ref(), "draft-gem-calculation-unavailable-0")
                .unwrap()
                .downcast::<gtk::Label>()
                .unwrap();
            assert!(unavailable.text().contains("active set"));
        }
    }

    #[test]
    #[ignore = "requires a local GTK display"]
    fn native_isolated_linked_ward_only_reports_one_legal_direct_action() {
        gtk::init().unwrap();
        let release = catalog::default_release();
        let store = Rc::new(Store::memory().unwrap());
        let build = store.create("Ward link QA", "Witch", "", false).unwrap();
        let ctrl = Controller::open(&build, &release, store, Rc::new(|_| {})).unwrap();
        let skill = "Metadata/Items/Gem/SkillGemFireball";
        let support = "Metadata/Items/Gems/SupportGemRunicExtraction";
        ctrl.edit(|w, c| {
            w.level = Some(90);
            w.place_skill(0, skill, c)?;
            w.set_planned_gem_level(0, None, c)?;
            w.loadout = w.loadout.add_support(0, support, c)?;
            Ok(())
        })
        .unwrap();
        let unknown_level = gem_board(ctrl.clone());
        assert!(find(unknown_level.upcast_ref(), "draft-gem-ward-addition-0").is_none());
        ctrl.edit(|w, c| w.set_planned_gem_level(0, Some(20), c))
            .unwrap();
        let view = gem_board(ctrl.clone());
        let addition = find(view.upcast_ref(), "draft-gem-ward-addition-0")
            .unwrap()
            .downcast::<gtk::Label>()
            .unwrap();
        assert!(
            addition
                .text()
                .contains("Fireball · +21 Runic Ward/use from Runic Extraction")
        );
        let frozen = "Metadata/Items/Gems/SupportGemScouringFlame";
        ctrl.edit(|w, c| {
            w.loadout = w.loadout.add_support(0, frozen, c)?;
            Ok(())
        })
        .unwrap();
        let view = gem_board(ctrl);
        assert!(find(view.upcast_ref(), "draft-gem-ward-addition-0").is_none());

        // Real two-action gem: the on-hit child is not an eligible parent.
        let catalog = Catalog::new(&release);
        let invalid = "Metadata/Items/Gem/SkillGemAncestralCry";
        let skill = catalog.skill_detail(invalid).unwrap();
        let detail = catalog.support_detail(support).unwrap();
        let report = calc::skill_resources::evaluate(
            &skill,
            Some(20),
            Some(&[calc::skill_resources::Support {
                id: support,
                name: "Runic Extraction",
                detail: Some(&detail),
            }]),
        );
        assert!(report.isolated_ward_addition.is_none());
        let view = skill_numbers(0, &skill, 20, &report);
        assert!(find(view.upcast_ref(), "draft-gem-ward-addition-0").is_none());
    }

    #[test]
    #[ignore = "requires a local GTK display"]
    fn native_ward_cost_keeps_exact_owner_rate_and_spend_separate() {
        gtk::init().unwrap();
        let release = catalog::default_release();
        let catalog = Catalog::new(&release);
        fn labels(w: &gtk::Widget, output: &mut Vec<String>) {
            if let Some(expander) = w.downcast_ref::<gtk::Expander>()
                && let Some(content) = expander.child()
            {
                labels(&content, output);
                return;
            }
            if let Some(l) = w.downcast_ref::<gtk::Label>() {
                output.push(l.text().into());
            }
            let mut child = w.first_child();
            while let Some(next) = child {
                child = next.next_sibling();
                labels(&next, output);
            }
        }
        for (skill, expected) in [
            ("Skyfall", vec!["135 Runic Ward/use"]),
            (
                "RunicReprieve",
                vec!["780 Runic Ward/min (13.00/s)", "Requires at least 20%"],
            ),
            (
                "RainOfBlades",
                vec!["59 Runic Ward/use", "27 Runic Ward/use"],
            ),
            (
                "HollowShell",
                vec!["13 Runic Ward/use", "Pulse spends 100%"],
            ),
            (
                "AnimusSplinters",
                vec![
                    "0 Runic Ward/use",
                    "Zero base cost does not prove a free action",
                ],
            ),
        ] {
            let id = format!("Metadata/Items/Gems/SkillGem{skill}");
            let detail = catalog.skill_detail(&id).unwrap();
            let report = calc::skill_resources::evaluate(&detail, Some(20), Some(&[]));
            let view = skill_numbers(0, &detail, 20, &report);
            assert!(find(view.upcast_ref(), "draft-gem-ward-scope-0").is_some());
            let mut shown = vec![];
            labels(view.upcast_ref(), &mut shown);
            for wanted in expected {
                assert!(
                    shown.iter().any(|text| text.contains(wanted)),
                    "{skill}: {shown:?}"
                );
            }
            for action in &report.actions {
                for cost in action
                    .costs
                    .iter()
                    .filter(|cost| cost.key.starts_with("Ward"))
                {
                    assert!(
                        shown.iter().any(|text| text
                            == &format!("{} · {}", action.name, resource_cost_label(cost)))
                    );
                    assert!(cost.mana_with_supports.is_none());
                }
            }
        }
    }

    #[test]
    #[ignore = "requires a local GTK display"]
    fn native_crossbow_firing_cost_is_not_replaced_by_load_action() {
        gtk::init().unwrap();
        let release = catalog::default_release();
        let catalog = Catalog::new(&release);
        for (gem, load, fire, mana) in [
            (
                "PermafrostBolts",
                "PermafrostBoltsAmmoPlayer",
                "PermafrostBoltsPlayer",
                19,
            ),
            (
                "FragmentationRounds",
                "FragmentationRoundsAmmoPlayer",
                "FragmentationRoundsPlayer",
                20,
            ),
            (
                "ArmourPiercingRounds",
                "ArmourPiercingBoltsAmmoPlayer",
                "ArmourPiercingBoltsPlayer",
                7,
            ),
        ] {
            let id = format!("Metadata/Items/Gem/SkillGem{gem}");
            let detail = catalog.skill_detail(&id).unwrap();
            assert!(
                detail["effects"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .any(|e| e["id"] == load)
            );
            let report = calc::skill_resources::evaluate(&detail, Some(10), Some(&[]));
            assert_eq!(report.actions.len(), 1);
            let action = &report.actions[0];
            assert_eq!(action.id, fire);
            assert_eq!(action.costs.len(), 1);
            assert_eq!(action.costs[0].key, "Mana");
            assert_eq!(action.costs[0].base, f64::from(mana));

            let view = skill_numbers(0, &detail, 10, &report);
            let summary = find(view.upcast_ref(), "draft-gem-base-cost-0")
                .unwrap()
                .downcast::<gtk::Label>()
                .unwrap();
            assert_eq!(summary.text(), format!("Base cost: {mana} Mana"));
        }
    }

    #[test]
    #[ignore = "requires a local GTK display"]
    fn native_pinned_flask_charge_cost_is_separate_from_mana() {
        gtk::init().unwrap();
        let release = catalog::default_release();
        let catalog = Catalog::new(&release);
        for skill in [
            "Bleeding",
            "Explosive",
            "Fulminating",
            "Poisonous",
            "Shattering",
        ] {
            let id = format!("Metadata/Items/Gem/SkillGemAscendancy{skill}Concoction");
            let detail = catalog.skill_detail(&id).unwrap();
            let report = calc::skill_resources::evaluate(&detail, Some(20), Some(&[]));
            let view = skill_numbers(0, &detail, 20, &report);
            let base_cost = find(view.upcast_ref(), "draft-gem-base-cost-0")
                .unwrap()
                .downcast::<gtk::Label>()
                .unwrap();
            assert_eq!(base_cost.text(), "Base cost: 5 Mana Flask charges/use");
            assert!(
                report.actions[0]
                    .costs
                    .iter()
                    .any(|cost| cost.key == "Mana" && cost.base == 0.)
            );
        }
    }

    #[test]
    #[ignore = "requires a local GTK display"]
    fn native_invalid_active_route_never_calculates_without_passives() {
        gtk::init().unwrap();
        let db = Rc::new(Store::memory().unwrap());
        let build = db.create("Route verification", "Witch", "", false).unwrap();
        let release = catalog::default_release();
        let ctrl = Controller::open(&build, &release, db, Rc::new(|_| {})).unwrap();
        let catalog = Catalog::new(&release);
        let mut valid = Workspace::default();
        valid
            .place_skill(0, "Metadata/Items/Gem/SkillGemEntangle", &catalog)
            .unwrap();
        valid.set_planned_gem_level(0, Some(20), &catalog).unwrap();
        let slots = valid.skill_slots(&catalog);
        let original = summary(&ctrl, valid.clone(), slots.clone());
        assert!(find(original.upcast_ref(), "draft-gem-calculation-0").is_some());

        let mut invalid = valid;
        invalid.weapon_scope = Some(serde_json::json!({"schema": 999}));
        assert!(ctrl.skill_modifiers(&invalid).is_err());
        let blocked = summary(&ctrl, invalid, slots);
        assert!(find(blocked.upcast_ref(), "draft-gem-calculation-0").is_none());
        assert!(find(blocked.upcast_ref(), "draft-gem-calculation-unavailable-0").is_some());
        assert!(find(blocked.upcast_ref(), "draft-main-gem-0").is_some());
    }

    #[test]
    #[ignore = "requires a local GTK display"]
    fn native_shared_skill_inspector_renders_same_inputs_across_classes() {
        gtk::init().unwrap();
        let db = Rc::new(Store::memory().unwrap());
        let release = catalog::default_release();
        let make = |name, class, asc| {
            let build = db.create(name, class, asc, false).unwrap();
            let ctrl = Controller::open(&build, &release, db.clone(), Rc::new(|_| {})).unwrap();
            ctrl.edit(|w, c| {
                w.place_skill(0, "Metadata/Items/Gem/SkillGemEntangle", c)?;
                w.place_skill(1, "Metadata/Items/Gems/SkillGemBladePlunge", c)?;
                w.place_skill(2, "Metadata/Items/Gem/SkillGemThrashingVines", c)?;
                w.place_skill(3, "Metadata/Items/Gems/SkillGemThunderstorm", c)?;
                w.place_skill(4, "Metadata/Items/Gem/SkillGemFireball", c)?;
                w.place_skill(5, "Metadata/Items/Gem/SkillGemBonestorm", c)?;
                w.place_skill(6, "Metadata/Items/Gems/SkillGemVolcano", c)?;
                w.place_skill(7, "Metadata/Items/Gems/SkillGemEssenceDrain", c)?;
                w.place_skill(8, "Metadata/Items/Gems/SkillGemSkeletalBrute", c)
            })
            .unwrap();
            gem_board(ctrl)
        };
        let shadow = make("Shadow parity", "Shadow", "Assassin");
        let witch = make("Witch parity", "Witch", "Infernalist");
        let sorceress = make("Sorceress parity", "Sorceress", "Stormweaver");
        fn labels(w: &gtk::Widget, into: &mut Vec<String>) {
            if let Some(l) = w.downcast_ref::<gtk::Label>() {
                into.push(l.text().to_string());
            }
            let mut child = w.first_child();
            while let Some(w) = child {
                labels(&w, into);
                child = w.next_sibling();
            }
        }
        let mut expected = Vec::new();
        let mut expected_advanced = Vec::new();
        for board in [&shadow, &witch, &sorceress] {
            let grid = find(board.upcast_ref(), "skill-groups").unwrap();
            assert!(grid.is::<crate::skill_layout::Rows>());
            let inspector = find(board.upcast_ref(), "skill-inspector")
                .unwrap()
                .downcast::<gtk::Stack>()
                .unwrap();
            assert_eq!(inspector.visible_child_name().as_deref(), Some("0"));
            let mut result = Vec::new();
            labels(&inspector.visible_child().unwrap(), &mut result);
            assert!(
                result
                    .iter()
                    .any(|text| text.contains("Fissure") && text.contains("tooltip DPS"))
            );
            assert!(
                result
                    .iter()
                    .any(|text| text.contains("Vine") && !text.contains("DPS"))
            );
            if expected.is_empty() {
                expected = result;
            } else {
                assert_eq!(expected, result);
            }
            let collapse = find(board.upcast_ref(), "skill-collapse")
                .unwrap()
                .downcast::<gtk::Button>()
                .unwrap();
            collapse.emit_clicked();
            assert_eq!(collapse.label().as_deref(), Some("Expand skills"));
            let blade = find(board.upcast_ref(), "draft-main-gem-1")
                .unwrap()
                .downcast::<gtk::Button>()
                .unwrap();
            blade.emit_clicked();
            assert_eq!(inspector.visible_child_name().as_deref(), Some("1"));
            assert!(
                find(
                    &inspector.visible_child().unwrap(),
                    "draft-gem-calculation-1"
                )
                .is_some()
            );
            let each_spell = |slot: usize, text: &str, has_mana: bool| {
                let gem = find(board.upcast_ref(), &format!("draft-main-gem-{slot}"))
                    .unwrap()
                    .downcast::<gtk::Button>()
                    .unwrap();
                gem.emit_clicked();
                assert_eq!(
                    inspector.visible_child_name().as_deref(),
                    Some(slot.to_string().as_str())
                );
                let mut values = Vec::new();
                labels(&inspector.visible_child().unwrap(), &mut values);
                assert!(
                    values.iter().any(|label| label.contains(text)),
                    "{values:?}"
                );
                assert_eq!(
                    values
                        .iter()
                        .filter(|label| label.contains("mana/use"))
                        .count(),
                    usize::from(has_mana),
                    "{values:?}"
                );
                assert!(
                    !values.iter().any(|label| label.contains("tooltip DPS")),
                    "{values:?}"
                );
                values
            };
            let advanced = [
                each_spell(2, "Vine hit · Overgrown", true),
                each_spell(3, "Lightning impact", true),
                each_spell(4, "Requires consuming a Fire Infusion", true),
                each_spell(5, "Explosion", false),
                each_spell(6, "Eruption", true),
                each_spell(7, "16.50 Chaos damage/s while applied", false),
                each_spell(8, "modeled DPS / minion", false),
            ];
            assert!(
                advanced[2]
                    .iter()
                    .any(|line| line.starts_with("Firebolts · "))
            );
            assert!(advanced[3].iter().any(|line| line.contains("Mana/min")));
            assert!(
                advanced[4]
                    .iter()
                    .any(|line| line.starts_with("Projectiles · "))
            );
            assert!(
                advanced[4].iter().any(|line| line.contains("Mana/min")),
                "{:?}",
                advanced[4]
            );
            assert!(!advanced[4].iter().any(|line| line.starts_with("Hidden · ")));
            assert!(advanced[5].iter().any(|line| {
                line.contains("4.00 s (4.00 s base)")
                    && line.contains("66.00 total per full application")
            }));
            assert!(advanced[5].iter().any(|line| {
                line.contains("Projectile (spell): 8.00–16.00 base Chaos damage/hit")
            }));
            if expected_advanced.is_empty() {
                expected_advanced.extend(advanced);
            } else {
                assert_eq!(expected_advanced, advanced);
            }
        }
    }

    #[test]
    #[ignore = "requires a local GTK display"]
    fn native_clickable_draft_gem_sockets_save_one_build() {
        gtk::init().unwrap();
        let db = Rc::new(Store::memory().unwrap());
        let build = db.create("Clickable QA", "Witch", "", false).unwrap();
        let other = db.create("Other QA", "Witch", "", false).unwrap();
        let release = catalog::default_release();
        let ctrl = Controller::open(&build, &release, db.clone(), Rc::new(|_| {})).unwrap();
        let win = gtk::Window::builder()
            .default_width(1030)
            .default_height(720)
            .build();
        let board = gem_board(ctrl.clone());
        win.add_css_class("planner-app");
        crate::build_view::install_theme(&win);
        win.set_child(Some(&scrolled(&board)));
        win.present();
        let node =
            |name| find(board.upcast_ref(), name).unwrap_or_else(|| panic!("missing {name}"));
        let click = |name| node(name).downcast::<gtk::Button>().unwrap().emit_clicked();
        let edit = |slot, query: &str, level: Option<f64>| {
            click(slot);
            let d = gtk::Window::list_toplevels()
                .into_iter()
                .find(|w| w.is_visible() && w.widget_name() == "draft-socket-picker")
                .unwrap();
            let search = find(&d, "draft-socket-picker-search")
                .unwrap()
                .downcast::<gtk::SearchEntry>()
                .unwrap();
            search.set_text(query);
            search.emit_by_name::<()>("activate", &[]);
            if let Some(n) = level {
                find(&d, "draft-socket-picker-level")
                    .unwrap()
                    .downcast::<gtk::SpinButton>()
                    .unwrap()
                    .set_value(n);
            }
            let save = find(&d, "draft-socket-picker-save")
                .unwrap()
                .downcast::<gtk::Button>()
                .unwrap();
            assert!(save.is_sensitive(), "{query} must resolve to a legal gem");
            save.emit_clicked();
            assert!(!d.is_visible(), "{query} should save");
            let context = gtk::glib::MainContext::default();
            for _ in 0..50 {
                if !context.pending() {
                    break;
                }
                context.iteration(false);
            }
        };
        assert!(find(board.upcast_ref(), "draft-empty-main-8").is_some());
        assert!(find(board.upcast_ref(), "draft-empty-main-9").is_none());
        edit("draft-empty-main-0", "Entangle", Some(17.));
        assert!(node("draft-gem-socket-0-0").is_sensitive());
        assert!(!node("draft-gem-socket-0-1").is_sensitive());
        edit("draft-gem-socket-0-0", "Freeze", None);
        assert!(node("draft-gem-socket-0-1").is_sensitive());
        edit("draft-gem-socket-0-0", "Physical Mastery", None);
        let reopened = Controller::open(&build, &release, db.clone(), Rc::new(|_| {})).unwrap();
        let state = reopened.snapshot();
        assert_eq!(state.loadout.groups()[0].level(), Some(17));
        assert_eq!(
            state.loadout.groups()[0].supports(),
            ["Metadata/Items/Gems/SupportGemPhysicalMastery"]
        );
        assert!(db.load_workspace(other.id, &release).unwrap().is_none());
        let ring = builds::drafts::skill_slots::UNSET_RING;
        ctrl.edit(|w, r| w.equip_base(Slot::RingLeft, Some(ring), r))
            .unwrap();
        let context = gtk::glib::MainContext::default();
        for _ in 0..50 {
            if !context.pending() {
                break;
            }
            context.iteration(false);
        }
        assert_eq!(
            node("draft-gem-capacity")
                .downcast::<gtk::Label>()
                .unwrap()
                .text(),
            "Skill gem slots: 1 / 10 used"
        );
        assert!(find(board.upcast_ref(), "draft-empty-main-8").is_some());
        win.close();
    }
    #[test]
    #[ignore = "requires a local GTK display"]
    fn native_spirit_support_resources_keep_command_cost_and_raw_reservation_separate() {
        gtk::init().unwrap();
        let release = catalog::default_release();
        let catalogue = builds::drafts::Catalog::new(&release);
        let id = "Metadata/Items/Gems/SkillGemSkeletalBrute";
        let support = "Metadata/Items/Gems/SupportGemEssenceHarvest";
        let detail = catalogue.skill_detail(id).unwrap();
        let essence = catalogue.support_detail(support).unwrap();
        let checked = calc::skill_resources::evaluate(
            &detail,
            Some(20),
            Some(&[calc::skill_resources::Support {
                id: support,
                name: "Essence Harvest",
                detail: Some(&essence),
            }]),
        );
        let panel = skill_numbers(0, &detail, 20, &checked);
        let win = gtk::Window::builder().child(&panel).build();
        crate::build_view::install_theme(&win);
        win.present();
        let mut data = panel.last_child();
        while let Some(w) = data {
            if let Some(expander) = w.downcast_ref::<gtk::Expander>() {
                expander.set_expanded(true);
            }
            data = w.prev_sibling();
        }
        fn texts(w: &gtk::Widget, rows: &mut Vec<String>) {
            if let Some(label) = w.downcast_ref::<gtk::Label>() {
                rows.push(label.text().to_string());
            }
            let mut child = w.first_child();
            while let Some(c) = child {
                texts(&c, rows);
                child = c.next_sibling();
            }
        }
        let mut rows = Vec::new();
        texts(panel.upcast_ref(), &mut rows);
        assert!(
            rows.iter()
                .any(|text| text == "Base Spirit reservation: 48 per summon"),
            "{rows:?}"
        );
        assert!(
            rows.iter()
                .any(|text| text.contains("52.8000 Spirit per summon")
                    && text.contains("before reservation efficiency")),
            "{rows:?}"
        );
        assert!(
            rows.iter().any(|text| text == "Base cost: 83 Mana"),
            "{rows:?}"
        );
        assert!(
            rows.iter()
                .any(|text| text.contains("+10% Spirit reservation multiplier")
                    && text.contains("SupportEssenceHarvestPlayer")),
            "{rows:?}"
        );
        win.close();
    }
}
