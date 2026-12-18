use crate::{content, heading, label, scrolled, vertical};
use filters::{Action, Decision, Document, controls::*};
use gtk::prelude::*;
use gtk4 as gtk;
use std::{cell::RefCell, collections::BTreeSet, rc::Rc};

type Source = Rc<dyn Fn() -> String>;
type Change = Rc<dyn Fn(String)>;
fn note(s: &str) -> gtk::Label {
    let l = label(s);
    l.add_css_class("planner-note");
    l
}
fn choices(values: &[&str], name: &str) -> gtk::DropDown {
    let w = gtk::DropDown::from_strings(values);
    w.update_property(&[gtk::accessible::Property::Label(name)]);
    w
}
fn action_title(a: Action) -> &'static str {
    if a == Action::Show { "Show" } else { "Hide" }
}
fn color(v: &gtk::DropDown) -> Color {
    Color::ALL
        .get(v.selected() as usize)
        .copied()
        .unwrap_or(Color::Cyan)
}
fn swatch(name: &str) -> (gtk::Box, gtk::CheckButton, gtk::ColorDialogButton) {
    let box_ = gtk::Box::new(gtk::Orientation::Horizontal, 5);
    let enabled = gtk::CheckButton::with_label(name);
    let chooser = gtk::ColorDialogButton::new(Some(gtk::ColorDialog::new()));
    chooser.set_rgba(&gtk::gdk::RGBA::new(0.52, 0.87, 0.97, 1.));
    chooser.update_property(&[gtk::accessible::Property::Label(name)]);
    box_.append(&enabled);
    box_.append(&chooser);
    (box_, enabled, chooser)
}
fn rgba(active: &gtk::CheckButton, select: &gtk::ColorDialogButton) -> Edit<[u8; 4]> {
    if !active.is_active() {
        return Edit::Keep;
    }
    let v = select.rgba();
    Edit::Apply(
        [v.red(), v.green(), v.blue(), v.alpha()].map(|f| (f.clamp(0., 1.) * 255.).round() as u8),
    )
}
fn explicit<T>(m: &gtk::DropDown, t: T) -> Edit<T> {
    match m.selected() {
        1 => Edit::Apply(t),
        2 => Edit::Remove,
        _ => Edit::Keep,
    }
}
fn spin(l: f64, h: f64, value: f64) -> gtk::SpinButton {
    let x = gtk::SpinButton::with_range(l, h, 1.);
    x.set_value(value);
    x.set_numeric(true);
    x
}
/// LF1 (2026-12-18): the rule tools live as an in-page tab, not a transient
/// modal window. Returns the embeddable shell plus a refresh closure the host
/// page calls when the tab becomes visible. LF2 adds the structured rule list
/// (order = priority) with move/duplicate/delete operations.
pub fn panel(
    win: &gtk::ApplicationWindow,
    names: Rc<BTreeSet<String>>,
    source: Source,
    change: Change,
) -> (gtk::Box, Rc<dyn Fn()>) {
    let tabs = gtk::Notebook::new();
    let status = note("");
    let shell = vertical(6);
    // LF2: structured rule list — order is priority, top wins.
    let list = gtk::ListBox::new();
    list.set_widget_name("filter-rule-list");
    list.set_selection_mode(gtk::SelectionMode::Single);
    let list_scroll = scrolled(&list);
    list_scroll.set_vexpand(false);
    list_scroll.set_min_content_height(96);
    let ops = gtk::Box::new(gtk::Orientation::Horizontal, 7);
    let up = gtk::Button::with_label("Move up");
    up.set_widget_name("filter-rule-move-up");
    let down = gtk::Button::with_label("Move down");
    down.set_widget_name("filter-rule-move-down");
    let copy = gtk::Button::with_label("Duplicate");
    copy.set_widget_name("filter-rule-duplicate");
    let del = gtk::Button::with_label("Delete rule");
    del.set_widget_name("filter-rule-delete");
    del.add_css_class("destructive-action");
    ops.append(&up);
    ops.append(&down);
    ops.append(&copy);
    ops.append(&del);
    let rules_head = vertical(6);
    rules_head.set_margin_top(14);
    rules_head.set_margin_bottom(4);
    rules_head.set_margin_start(22);
    rules_head.set_margin_end(22);
    rules_head.append(&heading("Rules"));
    rules_head.append(&note("Rule order is priority: the first matching rule wins. Select a rule, then move, duplicate or delete it. Changes apply to this draft only."));
    rules_head.append(&list_scroll);
    rules_head.append(&ops);
    shell.append(&rules_head);
    shell.append(&tabs);
    tabs.set_vexpand(true);
    shell.append(&status);
    status.set_margin_start(10);
    status.set_margin_end(10);
    status.set_margin_bottom(8);

    // Per-rule visual effects.
    let visual = content();
    visual.append(&heading("Rule appearance"));
    visual.append(&note("Select an existing rule. Change only the selected properties; all other source lines stay as they were."));
    let picker = choices(&[], "Rule to edit");
    picker.set_widget_name("filter-rule-picker");
    picker.set_hexpand(true);
    visual.append(&picker);
    let rules = Rc::new(RefCell::new(Vec::<usize>::new()));
    let sync = Rc::new(RefCell::new(false));
    let refresh: Rc<dyn Fn()> = {
        let (r, p, s, l, sync) = (
            rules.clone(),
            picker.downgrade(),
            source.clone(),
            list.downgrade(),
            sync.clone(),
        );
        Rc::new(move || {
            let Some(p) = p.upgrade() else { return };
            let current = p.selected();
            fn rebuild(l: &gtk::ListBox, shown: &[&str]) {
                while let Some(child) = l.first_child() {
                    l.remove(&child);
                }
                if shown.is_empty() {
                    let row = gtk::ListBoxRow::new();
                    row.set_selectable(false);
                    let lab = gtk::Label::new(Some("No rules in the current filter"));
                    lab.set_xalign(0.0);
                    lab.set_margin_top(6);
                    lab.set_margin_bottom(6);
                    lab.set_margin_start(10);
                    lab.set_margin_end(10);
                    row.set_child(Some(&lab));
                    l.append(&row);
                } else {
                    for title in shown {
                        let row = gtk::ListBoxRow::new();
                        let lab = gtk::Label::new(Some(title));
                        lab.set_xalign(0.0);
                        lab.set_ellipsize(gtk::pango::EllipsizeMode::End);
                        lab.set_margin_top(4);
                        lab.set_margin_bottom(4);
                        lab.set_margin_start(10);
                        lab.set_margin_end(10);
                        row.set_child(Some(&lab));
                        l.append(&row);
                    }
                }
            }
            let raw = s();
            if raw.len() > 2_000_000 {
                r.borrow_mut().clear();
                // An explicit honest item replaces GTK's localized "(none)"
                // placeholder (de_DE rendered "(keine)" in this picker).
                p.set_model(Some(&gtk::StringList::new(&[
                    "Filter too large to list rules",
                ])));
                p.set_selected(0);
                if let Some(l) = l.upgrade() {
                    *sync.borrow_mut() = true;
                    rebuild(&l, &[]);
                    *sync.borrow_mut() = false;
                }
                return;
            }
            let doc = Document::parse(&raw);
            let titles = doc
                .blocks()
                .iter()
                .map(|b| {
                    let cond = b
                        .directives
                        .iter()
                        .find(|f| matches!(f.name.as_str(), "BaseType" | "Class"))
                        .map(|r| {
                            r.args
                                .iter()
                                .map(|q| q.text.as_str())
                                .take(5)
                                .collect::<Vec<_>>()
                                .join(" ")
                        })
                        .unwrap_or_default();
                    let mut title = format!("Line {} · {}", b.line, action_title(b.action));
                    if !cond.is_empty() {
                        title.push_str(" · ");
                        title.push_str(&cond);
                    }
                    if b.continues {
                        title.push_str(" · continue");
                    }
                    title
                })
                .collect::<Vec<_>>();
            r.replace(doc.blocks().iter().map(|b| b.line).collect());
            let picker_items: Vec<&str> = if titles.is_empty() {
                vec!["No rules in the current filter"]
            } else {
                titles.iter().map(String::as_str).collect()
            };
            p.set_model(Some(&gtk::StringList::new(&picker_items)));
            let keep = if titles.is_empty() || current as usize >= titles.len() {
                0
            } else {
                current
            };
            *sync.borrow_mut() = true;
            p.set_selected(keep);
            if let Some(l) = l.upgrade() {
                let list_items: Vec<&str> = titles.iter().map(String::as_str).collect();
                rebuild(&l, &list_items);
                if !titles.is_empty() {
                    if let Some(row) = l.row_at_index(keep as i32) {
                        l.select_row(Some(&row));
                    }
                }
            }
            *sync.borrow_mut() = false;
        })
    };
    {
        let (p, sync) = (picker.downgrade(), sync.clone());
        list.connect_selected_rows_changed(move |l| {
            if *sync.borrow() {
                return;
            }
            let Some(row) = l.selected_row() else { return };
            let idx = row.index();
            if idx < 0 {
                return;
            }
            if let Some(p) = p.upgrade() {
                *sync.borrow_mut() = true;
                p.set_selected(idx as u32);
                *sync.borrow_mut() = false;
            }
        });
    }
    {
        let (l, sync) = (list.downgrade(), sync.clone());
        picker.connect_selected_notify(move |p| {
            if *sync.borrow() {
                return;
            }
            let Some(l) = l.upgrade() else { return };
            if let Some(row) = l.row_at_index(p.selected() as i32) {
                *sync.borrow_mut() = true;
                l.select_row(Some(&row));
                *sync.borrow_mut() = false;
            }
        });
    }
    let modes = ["Keep existing", "Replace", "Remove from rule"];
    let beam = choices(&modes, "Beam edit action");
    let beam_color = choices(&Color::ALL.map(Color::name), "Beam colour");
    beam_color.set_selected(6);
    let temporary = gtk::CheckButton::with_label("Temporary");
    let icon = choices(&modes, "Minimap edit action");
    let icon_size = choices(&["Large", "Medium", "Small"], "Minimap icon size");
    icon_size.set_selected(1);
    let icon_color = choices(&Color::ALL.map(Color::name), "Minimap icon colour");
    icon_color.set_selected(6);
    let shape = choices(&Shape::ALL.map(Shape::name), "Minimap icon shape");
    shape.set_selected(5);
    let font = choices(&modes, "Font edit action");
    let size = spin(18., 45., 42.);
    size.update_property(&[gtk::accessible::Property::Label("Label font size")]);
    let grid = gtk::Grid::builder()
        .column_spacing(7)
        .row_spacing(8)
        .build();
    for (r, title, widgets) in [
        (
            0,
            "Light beam",
            vec![
                beam.upcast_ref::<gtk::Widget>(),
                beam_color.upcast_ref(),
                temporary.upcast_ref(),
            ],
        ),
        (
            1,
            "Minimap",
            vec![
                icon.upcast_ref(),
                icon_size.upcast_ref(),
                icon_color.upcast_ref(),
                shape.upcast_ref(),
            ],
        ),
        (2, "Font size", vec![font.upcast_ref(), size.upcast_ref()]),
    ] {
        grid.attach(&label(title), 0, r, 1, 1);
        for (i, w) in widgets.into_iter().enumerate() {
            grid.attach(w, i as i32 + 1, r, 1, 1);
        }
    }
    visual.append(&grid);
    let (a, t, tx) = swatch("Change text colour");
    visual.append(&a);
    let (a, b, bg) = swatch("Change background colour");
    visual.append(&a);
    let (a, o, br) = swatch("Change border colour");
    visual.append(&a);
    let apply = gtk::Button::with_label("Apply rule appearance");
    apply.add_css_class("suggested-action");
    visual.append(&apply);
    let status_rule = status.clone();
    {
        let (source, change, refresh, rules, picker) = (
            source.clone(),
            change.clone(),
            refresh.clone(),
            rules.clone(),
            picker.clone(),
        );
        apply.connect_clicked(move |_| {
            let Some(line) = rules.borrow().get(picker.selected() as usize).copied() else {
                status_rule.set_text("Open a filter containing a rule first.");
                return;
            };
            let doc = Document::parse(&source());
            let styles = Style {
                beam: explicit(&beam, (color(&beam_color), temporary.is_active())),
                icon: explicit(
                    &icon,
                    (
                        [IconSize::Large, IconSize::Medium, IconSize::Small]
                            .get(icon_size.selected() as usize)
                            .copied()
                            .unwrap_or(IconSize::Medium),
                        color(&icon_color),
                        Shape::ALL
                            .get(shape.selected() as usize)
                            .copied()
                            .unwrap_or(Shape::Triangle),
                    ),
                ),
                font: explicit(&font, size.value_as_int() as u8),
                border: rgba(&o, &br),
                text: rgba(&t, &tx),
                background: rgba(&b, &bg),
            };
            match edit_style(&doc, line, styles) {
                Ok(result) if result != doc.as_text() => {
                    change(result);
                    refresh();
                    status_rule.set_text("Appearance updated in this draft; nothing installed.");
                }
                Ok(_) => status_rule.set_text("No appearance changes to apply."),
                Err(e) => status_rule.set_text(&e.to_string()),
            }
        });
    }
    // LF2 rule-list operations. Up/Down/Duplicate act directly; Delete asks
    // first, matching the build-deletion confirmation pattern.
    {
        let (rules, picker, source, change, refresh, status, list, sync) = (
            rules.clone(),
            picker.downgrade(),
            source.clone(),
            change.clone(),
            refresh.clone(),
            status.clone(),
            list.downgrade(),
            sync.clone(),
        );
        for (button, op) in [(up.clone(), 0u8), (down.clone(), 1u8), (copy.clone(), 2u8)] {
            let (rules, picker, source, change, refresh, status, list, sync) = (
                rules.clone(),
                picker.clone(),
                source.clone(),
                change.clone(),
                refresh.clone(),
                status.clone(),
                list.clone(),
                sync.clone(),
            );
            button.connect_clicked(move |_| {
                let Some(p) = picker.upgrade() else { return };
                if rules.borrow().is_empty() {
                    status.set_text("Open a filter containing a rule first.");
                    return;
                }
                let idx = p.selected() as usize;
                let count = rules.borrow().len();
                if idx >= count {
                    status.set_text("Select a rule first.");
                    return;
                }
                let cur = source();
                let outcome = match op {
                    0 => {
                        if idx == 0 {
                            status.set_text("Already the top rule.");
                            return;
                        }
                        move_rule(&cur, idx, idx - 1)
                    }
                    1 => {
                        if idx + 1 >= count {
                            status.set_text("Already the bottom rule.");
                            return;
                        }
                        move_rule(&cur, idx, idx + 1)
                    }
                    _ => duplicate_rule(&cur, idx),
                };
                match outcome {
                    Ok(text) if text != cur => {
                        change(text);
                        refresh();
                        // Keep the operated rule selected; after a duplicate
                        // that is the fresh copy directly below the original.
                        let keep = if op == 0 { idx - 1 } else { idx + 1 };
                        *sync.borrow_mut() = true;
                        p.set_selected(keep as u32);
                        if let Some(l) = list.upgrade() {
                            if let Some(row) = l.row_at_index(keep as i32) {
                                l.select_row(Some(&row));
                            }
                        }
                        *sync.borrow_mut() = false;
                        let msg = match op {
                            0 => format!("Moved to position {} of {}.", idx, count),
                            1 => format!("Moved to position {} of {}.", idx + 2, count),
                            _ => "Duplicated directly below the original.".to_string(),
                        };
                        status.set_text(&msg);
                    }
                    Ok(_) => status.set_text("No change."),
                    Err(e) => status.set_text(&e.to_string()),
                }
            });
        }
    }
    {
        let (rules, picker, source, change, refresh, status, win) = (
            rules.clone(),
            picker.downgrade(),
            source.clone(),
            change.clone(),
            refresh.clone(),
            status.clone(),
            win.clone(),
        );
        del.connect_clicked(move |_| {
            let Some(p) = picker.upgrade() else { return };
            if rules.borrow().is_empty() {
                status.set_text("Open a filter containing a rule first.");
                return;
            }
            let idx = p.selected() as usize;
            if idx >= rules.borrow().len() {
                status.set_text("Select a rule first.");
                return;
            }
            let line = rules.borrow()[idx];
            let dialog = gtk::Window::builder()
                .title("Delete rule?")
                .transient_for(&win)
                .modal(true)
                .default_width(460)
                .resizable(false)
                .build();
            dialog.add_css_class("planner-app");
            dialog.set_widget_name("filter-rule-delete-dialog");
            let body = content();
            body.append(&heading(&format!("Delete the rule at line {line}?")));
            body.append(&label("The rule is removed from this filter draft. Revert edits on the Loot Filters page restores the saved filter; unsaved draft changes are lost."));
            let actions = gtk::Box::new(gtk::Orientation::Horizontal, 7);
            actions.set_halign(gtk::Align::End);
            let cancel = gtk::Button::with_label("Cancel");
            cancel.set_widget_name("filter-rule-delete-cancel");
            let confirm = gtk::Button::with_label("Delete rule");
            confirm.set_widget_name("filter-rule-delete-confirm");
            confirm.add_css_class("destructive-action");
            actions.append(&cancel);
            actions.append(&confirm);
            body.append(&actions);
            dialog.set_child(Some(&body));
            dialog.set_default_widget(Some(&cancel));
            let dismiss = dialog.downgrade();
            cancel.connect_clicked(move |_| {
                if let Some(d) = dismiss.upgrade() {
                    d.close();
                }
            });
            let dismiss = dialog.downgrade();
            let escape = gtk::EventControllerKey::new();
            escape.connect_key_pressed(move |_, key, _, _| {
                if key == gtk::gdk::Key::Escape {
                    if let Some(d) = dismiss.upgrade() {
                        d.close();
                    }
                    return gtk::glib::Propagation::Stop;
                }
                gtk::glib::Propagation::Proceed
            });
            dialog.add_controller(escape);
            let (source, change, refresh, status) = (
                source.clone(),
                change.clone(),
                refresh.clone(),
                status.clone(),
            );
            let dismiss = dialog.downgrade();
            confirm.connect_clicked(move |_| {
                match delete_rule(&source(), idx) {
                    Ok(text) => {
                        change(text);
                        refresh();
                        status.set_text("Rule deleted from this draft.");
                        if let Some(d) = dismiss.upgrade() {
                            d.close();
                        }
                    }
                    Err(e) => status.set_text(&e.to_string()),
                }
            });
            dialog.present();
            cancel.grab_focus();
        });
    }
    tabs.append_page(
        &scrolled(&visual),
        Some(&gtk::Label::new(Some("Appearance"))),
    );

    // Add a new exact-base rule or preview the current rules for an item.
    let checks = content();
    checks.append(&heading("Exact base and rule preview"));
    checks.append(&note("The local preview resolves a small set of conditions and rule order only. Inspect unresolved rules or reload the exported filter in game to verify final visibility and effects."));
    let base = gtk::Entry::builder()
        .placeholder_text("Base name, e.g. Clasped Sceptre")
        .max_length(160)
        .build();
    base.update_property(&[gtk::accessible::Property::Label("Exact item base name")]);
    checks.append(&base);
    let group = gtk::Box::new(gtk::Orientation::Horizontal, 7);
    let min = gtk::CheckButton::with_label("Set minimum item level on new rule");
    let ilvl = spin(1., 100., 1.);
    ilvl.update_property(&[gtk::accessible::Property::Label(
        "New rule minimum item level",
    )]);
    group.append(&min);
    group.append(&ilvl);
    checks.append(&group);
    let add = gtk::Button::with_label("Add cyan priority rule at top");
    checks.append(&add);
    let row = gtk::Box::new(gtk::Orientation::Horizontal, 7);
    let rarity = choices(&["Normal", "Magic", "Rare", "Unique"], "Preview rarity");
    rarity.set_selected(1);
    let lv = spin(1., 100., 60.);
    lv.update_property(&[gtk::accessible::Property::Label("Preview item level")]);
    let corrupt = gtk::CheckButton::with_label("Corrupted");
    let mirror = gtk::CheckButton::with_label("Mirrored");
    let identify = gtk::CheckButton::with_label("Identified");
    for w in [
        rarity.upcast_ref::<gtk::Widget>(),
        lv.upcast_ref(),
        corrupt.upcast_ref(),
        mirror.upcast_ref(),
        identify.upcast_ref(),
    ] {
        row.append(w);
    }
    checks.append(&row);
    let preview_button = gtk::Button::with_label("Preview this item");
    checks.append(&preview_button);
    {
        let (base, names, status, source, change, refresh) = (
            base.clone(),
            names.clone(),
            status.clone(),
            source.clone(),
            change.clone(),
            refresh.clone(),
        );
        add.connect_clicked(move |_|{
            if min.is_active(){ilvl.update();}
            let level=min.is_active().then(||ilvl.value_as_int() as u16);
            let style=Style{beam:Edit::Apply((Color::Cyan,false)),
              icon:Edit::Apply((IconSize::Medium,Color::Cyan,Shape::Triangle)),font:Edit::Apply(45),
              border:Edit::Apply([89,221,247,255]),text:Edit::Apply([175,244,255,255]),background:Edit::Apply([9,37,53,239])};
            match insert_base_rule(&source(),base.text().trim(),|n|names.contains(n),level,Action::Show,style){
                Ok(t)=>{change(t);refresh();status.set_text("Added at top for normal, magic and rare items that are not corrupted or mirrored.");},
                Err(e)=>status.set_text(&e.to_string()),
            }
        });
    }
    {
        let status = status.clone();
        preview_button.connect_clicked(move |_|{
            let name=base.text();
            if !names.contains(name.trim()){status.set_text("Enter a verified exact base name first.");return;}
            lv.update();
            let rarity=[Rarity::Normal,Rarity::Magic,Rarity::Rare,Rarity::Unique].get(rarity.selected() as usize).copied();
            let d=Document::parse(&source());
            let item=Item{name:name.trim(),rarity,item_level:Some(lv.value_as_int() as u16),
                corrupted:Some(corrupt.is_active()),mirrored:Some(mirror.is_active()),identified:Some(identify.is_active()),..Default::default()};
            match preview(&d,&item){
                Decision::Matched{line,action}=>status.set_text(&format!("{} from rule at line {line}. Effective styles still need in-game verification.",action_title(action))),
                Decision::NoMatch=>status.set_text("No modeled rule matched. Game default visibility is not inferred."),
                Decision::Indeterminate=>status.set_text("Undetermined: a potentially matching rule has predicates or syntax this preview does not model."),
            }
        });
    }
    tabs.append_page(
        &scrolled(&checks),
        Some(&gtk::Label::new(Some("Base and preview"))),
    );
    refresh();
    (shell, refresh)
}
