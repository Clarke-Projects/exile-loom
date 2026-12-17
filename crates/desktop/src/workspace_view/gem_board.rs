//! Click-to-edit skill draft slots. GTK is only a projection of Workspace's
//! verified capacity and loadout mutations; no slots enter damage here.
use super::*;

#[derive(Clone, Copy)]
enum Socket {
    Main(usize),
    Support(usize, usize),
}

pub fn gem_board(ctrl: Controller) -> gtk::Box {
    board(ctrl, Rc::new(|| {}))
}

pub(super) fn board(ctrl: Controller, after_save: Rc<dyn Fn()>) -> gtk::Box {
    let board = vertical(8);
    let redraw: Rc<dyn Fn()> = {
        let board = board.downgrade();
        let refresh: Rc<RefCell<Option<Weak<dyn Fn()>>>> = Rc::new(RefCell::new(None));
        let redraw: Rc<dyn Fn()> = {
            let refresh = refresh.clone();
            Rc::new(move || {
                let (Some(board), Some(redraw)) = (
                    board.upgrade(),
                    refresh.borrow().as_ref().and_then(Weak::upgrade),
                ) else {
                    return;
                };
                let draft = ctrl.snapshot();
                let catalog = Catalog::new(ctrl.release());
                let slots = draft.skill_slots(&catalog);
                super::replace(
                    &board,
                    &summary(&ctrl, draft, slots, redraw, after_save.clone()),
                );
            })
        };
        *refresh.borrow_mut() = Some(Rc::downgrade(&redraw));
        redraw
    };
    redraw();
    board.connect_map(move |_| redraw());
    board
}

fn summary(
    ctrl: &Controller,
    draft: Workspace,
    slots: builds::drafts::skill_slots::SkillSlots,
    redraw: Rc<dyn Fn()>,
    after_save: Rc<dyn Fn()>,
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
    if slots.used == 0 {
        card_deck.append(&note("No skill groups selected."));
    }
    card_deck.append(&note("Click a main gem or support socket to edit. Support sockets are planned slots, not a readout of in-game unlocks."));
    let flow = gtk::FlowBox::builder()
        .selection_mode(gtk::SelectionMode::None)
        .activate_on_single_click(false)
        .column_spacing(8)
        .row_spacing(8)
        .homogeneous(true)
        .min_children_per_line(1)
        .max_children_per_line(4)
        .build();
    let groups = draft.loadout.groups();
    let diagnostics = draft.loadout.validate(&catalog);
    for (i, group) in groups.iter().enumerate() {
        let card = vertical(5);
        card.add_css_class("plan-card");
        let name = catalog
            .gem_label(group.gem(), false)
            .unwrap_or_else(|| group.gem().into());
        card.append(&socket_button(
            ctrl,
            Socket::Main(i),
            Some((group.gem(), &name)),
            None,
            redraw.clone(),
            after_save.clone(),
        ));
        card.append(&note(
            &group
                .level()
                .map(|n| format!("Base gem level {n}"))
                .unwrap_or_else(|| "Base gem level not recorded".into()),
        ));
        for detail in catalog.patched_skill_lines(group.gem()) {
            let caption = note(&detail);
            caption.set_widget_name("draft-skill-patch-detail");
            card.append(&caption);
        }
        if slots.rows[i] != SlotState::Equipped {
            card.append(&note(match slots.rows[i] {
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
            let b = socket_button(
                ctrl,
                Socket::Support(i, j),
                id.zip(name.as_ref())
                    .map(|(id, name)| (id.as_str(), name.as_str())),
                why,
                redraw.clone(),
                after_save.clone(),
            );
            b.set_sensitive(id.is_some() || (j == count && slots.rows[i] == SlotState::Equipped));
            card.append(&b);
        }
        flow.append(&card);
    }
    for i in 0..slots.capacity.saturating_sub(slots.used) {
        let card = vertical(5);
        card.add_css_class("plan-card");
        let b = socket_button(
            ctrl,
            Socket::Main(groups.len()),
            None,
            None,
            redraw.clone(),
            after_save.clone(),
        );
        b.set_widget_name(&format!("draft-empty-main-{i}"));
        card.append(&b);
        flow.append(&card);
    }
    card_deck.append(&flow);
    card_deck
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
    let ring = gtk::Overlay::new();
    ring.add_css_class("skill-browser-unknown-icon");
    ring.set_size_request(edge, edge);
    let glyph = gtk::Label::new(Some(if id.is_none() { "+" } else { "?" }));
    glyph.set_halign(gtk::Align::Center);
    glyph.set_valign(gtk::Align::Center);
    glyph.set_can_target(false);
    ring.add_overlay(&glyph);
    ring.upcast()
}

fn socket_button(
    ctrl: &Controller,
    socket: Socket,
    gem: Option<(&str, &str)>,
    why: Option<&str>,
    redraw: Rc<dyn Fn()>,
    after_save: Rc<dyn Fn()>,
) -> gtk::Button {
    let b = gtk::Button::new();
    let is_main = matches!(socket, Socket::Main(_));
    let name = gem.map(|(_, n)| n).unwrap_or(match socket {
        Socket::Main(_) => "Empty skill slot",
        Socket::Support(_, slot) if slot >= 2 => "Plan extra support",
        Socket::Support(_, _) => "Empty support socket",
    });
    b.add_css_class(if is_main {
        "skill-browser-compact-group"
    } else {
        "skill-browser-socket"
    });
    match socket {
        Socket::Main(i) => b.set_widget_name(&format!("draft-main-gem-{i}")),
        Socket::Support(i, j) => b.set_widget_name(&format!("draft-gem-socket-{i}-{j}")),
    }
    b.update_property(&[gtk::accessible::Property::Label(name)]);
    let row = gtk::Box::new(gtk::Orientation::Horizontal, 7);
    row.append(&badge(
        gem.map(|(id, _)| id),
        name,
        if is_main { 28 } else { 21 },
    ));
    row.append(&label(name));
    b.set_child(Some(&row));
    b.set_tooltip_text(why.or(Some(name)));
    let ctrl = ctrl.clone();
    b.connect_clicked(move |b| {
        if let Some(host) = b.root().and_downcast::<gtk::Window>() {
            picker(
                &host,
                ctrl.clone(),
                socket,
                redraw.clone(),
                after_save.clone(),
            );
        }
    });
    b
}

fn picker(
    host: &gtk::Window,
    ctrl: Controller,
    socket: Socket,
    redraw: Rc<dyn Fn()>,
    after_save: Rc<dyn Fn()>,
) {
    let (main, group, link) = match socket {
        Socket::Main(group) => (true, group, None),
        Socket::Support(group, link) => (false, group, Some(link)),
    };
    let draft = ctrl.snapshot();
    let old = draft.loadout.groups().get(group);
    let current_id = old
        .and_then(|g| link.map_or(Some(g.gem()), |l| g.supports().get(l).map(String::as_str)))
        .map(str::to_owned);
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
    if main && old.is_some() {
        b.append(&note("Replacing the skill clears its existing supports. Keeping it only updates its recorded level."));
    }
    let search = gtk::SearchEntry::builder()
        .placeholder_text("Search exact catalogue names")
        .build();
    search.set_widget_name("draft-socket-picker-search");
    let result = gtk::DropDown::from_strings(&[]);
    result.set_widget_name("draft-socket-picker-results");
    result.update_property(&[gtk::accessible::Property::Label("Matching catalogue gems")]);
    let level = gtk::SpinButton::with_range(0., 20., 1.);
    level.set_value(old.and_then(|g| g.level()).unwrap_or_default() as f64);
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
        row.append(&label("Base level · 0 = not recorded"));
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
    let cancel = gtk::Button::with_label("Cancel");
    buttons.append(&apply);
    buttons.append(&clear);
    buttons.append(&cancel);
    b.append(&buttons);
    dlg.set_child(Some(&b));
    let ids = Rc::new(RefCell::new(Vec::<catalog::GemMatch>::new()));
    let update_skill_patch: Rc<dyn Fn(u32)> = {
        let widget = skill_patch.downgrade();
        let ids = ids.clone();
        let c = ctrl.clone();
        Rc::new(move |selected| {
            if let Some(widget) = widget.upgrade() {
                let details = if main {
                    ids.borrow()
                        .get(selected as usize)
                        .map(|entry| Catalog::new(c.release()).patched_skill_lines(&entry.id))
                        .unwrap_or_default()
                        .join("\n")
                } else {
                    String::new()
                };
                widget.set_visible(!details.is_empty());
                widget.set_text(&details);
            }
        })
    };
    {
        let update = update_skill_patch.clone();
        result.connect_selected_notify(move |picker| update(picker.selected()));
    }
    let refresh: Rc<dyn Fn()> = {
        let (s, r, a, msg, c, ids, current_id, level) = (
            search.downgrade(),
            result.downgrade(),
            apply.downgrade(),
            status.downgrade(),
            ctrl.clone(),
            ids.clone(),
            current_id.clone(),
            level.downgrade(),
        );
        let update_skill_patch = update_skill_patch.clone();
        Rc::new(move || {
            let (Some(s), Some(r), Some(a), Some(msg), Some(level)) = (
                s.upgrade(),
                r.upgrade(),
                a.upgrade(),
                msg.upgrade(),
                level.upgrade(),
            ) else {
                return;
            };
            let q = s.text();
            let catalog = Catalog::new(c.release());
            let w = c.snapshot();
            let active = w
                .loadout
                .groups()
                .get(group)
                .and_then(|g| catalog.gem(g.gem()));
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
                    update_skill_patch(gtk::INVALID_LIST_POSITION);
                    return;
                }
            };
            rows.retain(|entry| {
                if main {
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
                                && catalog.compatibility(skill, &support) == Compatibility::Verified
                        })
                        && if let Some(i) = link.filter(|&i| {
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
            if main && current_id.as_ref() != rows.first().map(|e| &e.id) {
                level.set_value(0.);
            }
            ids.replace(rows);
            r.set_model(Some(&names));
            r.set_selected(select);
            update_skill_patch(select);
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
        let (d, ctrl, ids, result, status, level, redraw, after_save) = (
            dlg.downgrade(),
            ctrl.clone(),
            ids.clone(),
            result.clone(),
            status.clone(),
            level.clone(),
            redraw.clone(),
            after_save.clone(),
        );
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
                    w.loadout = w.loadout.remove_skill_group(group, r)?;
                } else {
                    w.place_skill(group, picked.as_ref().unwrap(), r)?;
                    w.loadout = w.loadout.set_gem_level(group, (n != 0).then_some(n), r)?;
                }
                Ok(())
            });
            match changed {
                Ok(()) => {
                    if let Some(d) = d.upgrade() {
                        d.close();
                    }
                    redraw();
                    after_save();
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
        win.set_child(gtk::Widget::NONE);
        win.set_child(Some(&board));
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
}
