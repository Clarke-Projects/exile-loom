use crate::{content, heading, label, scrolled, vertical};
use filters::{Action, Decision, Document, controls::*};
use gtk::prelude::*;
use gtk4 as gtk;
use std::{cell::RefCell, collections::BTreeSet, rc::Rc};

type Source = Rc<dyn Fn() -> String>;
type Change = Rc<dyn Fn(String)>;
type ReflectHook = Rc<RefCell<Option<Rc<dyn Fn()>>>>;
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
fn numbered_edit(
    mode: &gtk::DropDown,
    id: &gtk::SpinButton,
    volume: &gtk::SpinButton,
) -> Edit<AlertSetting> {
    match mode.selected() {
        3 => Edit::Apply(AlertSetting::Disabled),
        _ => explicit(
            mode,
            AlertSetting::Numbered(AlertSound {
                id: id.value_as_int() as u8,
                volume: volume.value_as_int() as u16,
            }),
        ),
    }
}
fn custom_edit(
    mode: &gtk::DropDown,
    names: &gtk::Entry,
    volume: &gtk::SpinButton,
) -> Edit<CustomSound> {
    match mode.selected() {
        3 => Edit::Apply(CustomSound::Disabled),
        _ => explicit(
            mode,
            CustomSound::Files {
                names: names.text().to_string(),
                volume: volume.value_as_int() as u16,
            },
        ),
    }
}

fn spin(l: f64, h: f64, value: f64) -> gtk::SpinButton {
    let x = gtk::SpinButton::with_range(l, h, 1.);
    x.set_value(value);
    x.set_numeric(true);
    x
}
/// F2 preview helper: an optional numeric field is a "set" toggle plus a spin.
/// Unchecked means unknown, so the field stays `None` and preview() fails
/// closed instead of guessing a value.
fn preview_numeric(
    key: &str,
    field_label: &str,
    lo: f64,
    hi: f64,
    def: f64,
) -> (gtk::CheckButton, gtk::SpinButton) {
    let set = gtk::CheckButton::with_label(&format!("Set {field_label}"));
    set.set_widget_name(&format!("filter-preview-{key}-set"));
    let sp = spin(lo, hi, def);
    sp.set_widget_name(&format!("filter-preview-{key}"));
    sp.update_property(&[gtk::accessible::Property::Label(&format!(
        "Preview {field_label}; unchecked means unknown"
    ))]);
    sp.set_sensitive(false);
    let sp2 = sp.clone();
    set.connect_toggled(move |b| {
        sp2.set_sensitive(b.is_active());
    });
    (set, sp)
}
/// F2 preview helper: a tri-state boolean defaulting to Unknown, so an unset
/// flag is never silently treated as false.
fn preview_bool(key: &str, field_label: &str) -> gtk::DropDown {
    let dd = choices(
        &["Unknown", "True", "False"],
        &format!("Preview {field_label}"),
    );
    dd.set_widget_name(&format!("filter-preview-{key}"));
    dd.set_selected(0);
    dd
}
/// F2: read an optional numeric field — `None` while its toggle is unchecked.
fn opt_num(set: &gtk::CheckButton, sp: &gtk::SpinButton) -> Option<u16> {
    if !set.is_active() {
        return None;
    }
    // Commit any typed text into the adjustment before reading, matching the
    // lv/area preview path, so a freshly typed number is never read stale.
    sp.update();
    Some(sp.value_as_int() as u16)
}
/// F2: read a tri-state boolean — index 0 (Unknown) is `None`.
fn opt_bool(dd: &gtk::DropDown) -> Option<bool> {
    match dd.selected() {
        1 => Some(true),
        2 => Some(false),
        _ => None,
    }
}
/// LF5: the selected rule's list index, when a real row is selected. The
/// list is the single source of truth for which rule the editors act on.
fn selected_index(list: &gtk::ListBox) -> Option<usize> {
    let i = list.selected_row()?.index();
    (i >= 0).then_some(i as usize)
}
/// LF5: the editing-target label names the rule the list selection points
/// at, for every editor page.
fn set_editing_label(list: &gtk::ListBox, target: &gtk::Label) {
    let text = list
        .selected_row()
        .and_then(|row| row.child())
        .and_then(|c| c.downcast::<gtk::Label>().ok())
        .map(|l| l.text().to_string());
    match text {
        Some(t) => target.set_text(&format!("Editing: {t}")),
        None => target.set_text("Editing: no rule selected"),
    }
}
/// LF1 (2026-12-18): the rule tools live as an in-page tab, not a transient
/// modal window. LF2 added the structured rule list (order = priority) with
/// move/duplicate/delete operations. LF5 (owner feedback 2026-12-18, from the
/// Maxroll rule-first UI audit): list and rule editor sit side by side in a
/// horizontal Paned so the list stays visible while editing, and the list
/// selection is the single source of truth — the old separate appearance
/// picker is gone.
pub fn panel(
    win: &gtk::ApplicationWindow,
    names: Rc<BTreeSet<String>>,
    source: Source,
    change: Change,
) -> (gtk::Box, Rc<dyn Fn()>) {
    let tabs = gtk::Notebook::new();
    tabs.set_widget_name("filter-rule-editor-tabs");
    let status = note("");
    status.set_widget_name("filter-panel-status");
    let shell = vertical(6);
    // LF2: structured rule list — order is priority, top wins.
    let list = gtk::ListBox::new();
    list.set_widget_name("filter-rule-list");
    list.set_selection_mode(gtk::SelectionMode::Single);
    let list_scroll = scrolled(&list);
    // LF5: the list fills the left pane's height so long filters scroll
    // comfortably (the owner's filter has 478 rules) instead of showing a
    // three-row window inside a stacked column.
    list_scroll.set_vexpand(true);
    list_scroll.set_min_content_height(200);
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
    let rules_col = vertical(6);
    rules_col.set_margin_top(8);
    rules_col.set_margin_bottom(8);
    rules_col.set_margin_start(14);
    rules_col.set_margin_end(7);
    rules_col.append(&heading("Rules"));
    rules_col.append(&note("Rule order is priority: the first matching rule wins. Select a rule to edit it, then move, duplicate or delete it. Changes apply to this draft only."));
    rules_col.append(&list_scroll);
    rules_col.append(&ops);
    // LF5: the editing-target label names the rule the list selection points
    // at; it replaces the old second selector inside the Appearance page.
    let editing = note("Editing: no rule selected");
    editing.set_widget_name("filter-rule-editing-target");
    let editor_col = vertical(6);
    editor_col.set_margin_top(8);
    editor_col.set_margin_bottom(8);
    editor_col.set_margin_start(7);
    editor_col.set_margin_end(14);
    editor_col.append(&editing);
    editor_col.append(&tabs);
    tabs.set_vexpand(true);
    let paned = gtk::Paned::builder()
        .orientation(gtk::Orientation::Horizontal)
        .wide_handle(true)
        .vexpand(true)
        .build();
    paned.set_widget_name("filter-rule-paned");
    paned.set_start_child(Some(&rules_col));
    paned.set_end_child(Some(&editor_col));
    paned.set_position(380);
    shell.append(&paned);
    shell.append(&status);
    status.set_margin_start(10);
    status.set_margin_end(10);
    status.set_margin_bottom(8);

    // Per-rule visual effects.
    let visual = content();
    visual.append(&heading("Rule appearance"));
    visual.append(&note("The rule selected in the list is edited here. Change only the selected properties; all other source lines stay as they were."));
    let rules = Rc::new(RefCell::new(Vec::<usize>::new()));
    // The Conditions form reflects the selected rule. The form widgets are
    // built further down, so refresh calls whatever closure is registered
    // here (and the selection connection calls it too).
    let reflect_hook: ReflectHook = Rc::new(RefCell::new(None));
    let refresh: Rc<dyn Fn()> = {
        let (r, s, l, e, reflect_hook) = (
            rules.clone(),
            source.clone(),
            list.downgrade(),
            editing.downgrade(),
            reflect_hook.clone(),
        );
        Rc::new(move || {
            let Some(l) = l.upgrade() else { return };
            let current = selected_index(&l);
            fn rebuild(l: &gtk::ListBox, shown: &[&str], placeholder: &str) {
                while let Some(child) = l.first_child() {
                    l.remove(&child);
                }
                if shown.is_empty() {
                    let row = gtk::ListBoxRow::new();
                    row.set_selectable(false);
                    let lab = gtk::Label::new(Some(placeholder));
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
                // An explicit honest placeholder replaces GTK's localized
                // "(none)" string (de_DE rendered "(keine)" in the old picker).
                rebuild(&l, &[], "Filter too large to list rules");
                if let Some(e) = e.upgrade() {
                    e.set_text("Editing: no rules — the filter is too large to list");
                }
                if let Some(f) = reflect_hook.borrow().as_ref() {
                    f();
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
                            // LF5: honest, compact titles — drop the operator
                            // token and collapse long name lists instead of
                            // splicing up to five raw args into the row.
                            let vals: Vec<&str> = r
                                .args
                                .iter()
                                .map(|q| q.text.as_str())
                                .filter(|t| {
                                    !matches!(*t, "==" | "=" | "!=" | "!" | "<" | ">" | "<=" | ">=")
                                })
                                .collect();
                            match vals.split_first() {
                                Some((first, [])) => first.to_string(),
                                Some((first, rest)) => {
                                    format!("{} +{} more", first, rest.len())
                                }
                                None => String::new(),
                            }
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
            let keep = current.filter(|i| *i < titles.len()).unwrap_or(0);
            rebuild(
                &l,
                &titles.iter().map(String::as_str).collect::<Vec<_>>(),
                "No rules in the current filter",
            );
            if !titles.is_empty()
                && let Some(row) = l.row_at_index(keep as i32)
            {
                l.select_row(Some(&row));
            }
            if let Some(e) = e.upgrade() {
                set_editing_label(&l, &e);
            }
            if let Some(f) = reflect_hook.borrow().as_ref() {
                f();
            }
        })
    };
    {
        // LF5: one selection source — the list drives the editing-target
        // label and the form reflection directly; no sync guards needed.
        let (e, hook) = (editing.downgrade(), reflect_hook.clone());
        list.connect_selected_rows_changed(move |l| {
            if let Some(e) = e.upgrade() {
                set_editing_label(l, &e);
            }
            if let Some(f) = hook.borrow().as_ref() {
                f();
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
    visual.append(&heading("Loot sounds"));
    let audio_status = note("Select a rule to inspect its sound directives.");
    audio_status.set_widget_name("filter-sound-current");
    visual.append(&audio_status);
    let alert_modes = [
        "Keep existing",
        "Replace",
        "Remove from rule",
        "Explicitly disable",
    ];
    let alert_mode = choices(&alert_modes, "Alert sound edit action");
    alert_mode.set_widget_name("filter-alert-mode");
    let alert_id = spin(
        f64::from(AlertSound::MIN_ID),
        f64::from(AlertSound::MAX_ID),
        1.,
    );
    alert_id.set_widget_name("filter-alert-id");
    let alert_volume = spin(0., f64::from(AlertSound::MAX_VOLUME), 300.);
    alert_volume.set_widget_name("filter-alert-volume");
    let positional_mode = choices(&alert_modes, "Positional alert action");
    positional_mode.set_widget_name("filter-positional-alert-mode");
    let positional_id = spin(
        f64::from(AlertSound::MIN_ID),
        f64::from(AlertSound::MAX_ID),
        1.,
    );
    positional_id.set_widget_name("filter-positional-alert-id");
    let positional_volume = spin(0., f64::from(AlertSound::MAX_VOLUME), 50.);
    positional_volume.set_widget_name("filter-positional-alert-volume");
    let custom_mode = choices(&alert_modes, "Required custom alert action");
    custom_mode.set_widget_name("filter-custom-alert-mode");
    let custom_name = gtk::Entry::builder()
        .placeholder_text("Sound filename(s), separated by ;")
        .max_length(512)
        .build();
    custom_name.set_widget_name("filter-custom-alert-name");
    let custom_volume = spin(0., f64::from(AlertSound::MAX_VOLUME), 100.);
    custom_volume.set_widget_name("filter-custom-alert-volume");
    let optional_mode = choices(&modes, "Optional custom alert action");
    optional_mode.set_widget_name("filter-optional-alert-mode");
    let optional_name = gtk::Entry::builder()
        .placeholder_text("Optional sound filename(s)")
        .max_length(512)
        .build();
    optional_name.set_widget_name("filter-optional-alert-name");
    let optional_volume = spin(0., f64::from(AlertSound::MAX_VOLUME), 100.);
    optional_volume.set_widget_name("filter-optional-alert-volume");
    let enable_drop = choices(&modes, "Re-enable ordinary drop sound action");
    enable_drop.set_widget_name("filter-enable-drop-sound");
    let silence_if = choices(&modes, "Suppress if alert sound action");
    silence_if.set_widget_name("filter-silence-if-alert");
    let enable_if = choices(&modes, "Re-enable if alert sound action");
    enable_if.set_widget_name("filter-enable-if-alert");
    let drop_mode = choices(&modes, "Ordinary drop sound suppression action");
    drop_mode.set_widget_name("filter-drop-sound-mode");
    let audio_grid = gtk::Grid::builder()
        .column_spacing(7)
        .row_spacing(8)
        .build();
    audio_grid.attach(&label("Numbered alert (1–16)"), 0, 0, 1, 1);
    audio_grid.attach(&alert_mode, 1, 0, 1, 1);
    audio_grid.attach(&alert_id, 2, 0, 1, 1);
    audio_grid.attach(&alert_volume, 3, 0, 1, 1);
    for (row, title, mode, value, vol) in [
        (
            1,
            "Positional alert",
            &positional_mode,
            positional_id.upcast_ref::<gtk::Widget>(),
            &positional_volume,
        ),
        (
            2,
            "Required custom",
            &custom_mode,
            custom_name.upcast_ref::<gtk::Widget>(),
            &custom_volume,
        ),
        (
            3,
            "Optional custom",
            &optional_mode,
            optional_name.upcast_ref::<gtk::Widget>(),
            &optional_volume,
        ),
    ] {
        audio_grid.attach(&label(title), 0, row, 1, 1);
        audio_grid.attach(mode, 1, row, 1, 1);
        audio_grid.attach(value, 2, row, 1, 1);
        audio_grid.attach(vol, 3, row, 1, 1);
    }
    for (row, title, mode) in [
        (4, "Suppress drop sound", &drop_mode),
        (5, "Enable drop sound", &enable_drop),
        (6, "Suppress drop sound if alert", &silence_if),
        (7, "Enable drop sound if alert", &enable_if),
    ] {
        audio_grid.attach(&label(title), 0, row, 1, 1);
        audio_grid.attach(mode, 1, row, 1, 1);
    }
    visual.append(&audio_grid);
    visual.append(&note("Numbered and positional alerts use 1–16 and volume 0–300. Required custom overrides built-in audio; optional custom leaves it active if the referenced file is absent. Enter only relative sound filenames saved alongside your filter. No file is read, copied or played by the preview. Explicit disable differs from removing a directive; conflicting edits are refused."));
    let reflect_audio: Rc<dyn Fn()> = {
        let (source, rules, list) = (source.clone(), rules.clone(), list.downgrade());
        let (mode, id, volume, drop, status) = (
            alert_mode.clone(),
            alert_id.clone(),
            alert_volume.clone(),
            drop_mode.clone(),
            audio_status.clone(),
        );
        let (pm, pi, pv, cm, cn, cv, om, on, ov, ed, si, ei) = (
            positional_mode.clone(),
            positional_id.clone(),
            positional_volume.clone(),
            custom_mode.clone(),
            custom_name.clone(),
            custom_volume.clone(),
            optional_mode.clone(),
            optional_name.clone(),
            optional_volume.clone(),
            enable_drop.clone(),
            silence_if.clone(),
            enable_if.clone(),
        );
        Rc::new(move || {
            for choice in [&mode, &drop, &pm, &cm, &om, &ed, &si, &ei] {
                choice.set_selected(0);
            }
            id.set_value(1.);
            volume.set_value(300.);
            pi.set_value(1.);
            pv.set_value(50.);
            cn.set_text("");
            cv.set_value(100.);
            on.set_text("");
            ov.set_value(100.);
            let Some(list) = list.upgrade() else { return };
            let Some(line) = selected_index(&list).and_then(|i| rules.borrow().get(i).copied())
            else {
                status.set_text("Select a rule to inspect its sound directives.");
                return;
            };
            let doc = Document::parse(&source());
            let Some(rule) = doc.blocks().iter().find(|r| r.line == line) else {
                return;
            };
            let mut notes = Vec::new();
            for d in &rule.directives {
                match d.name.as_str() {
                    "PlayAlertSound" | "PlayAlertSoundPositional" => {
                        let (sound_id, sound_volume, title) = if d.name == "PlayAlertSound" {
                            (&id, &volume, "Alert")
                        } else {
                            (&pi, &pv, "Positional alert")
                        };
                        let args = d.args.iter().map(|t| t.text.as_str()).collect::<Vec<_>>();
                        match if d.args.iter().all(|t| !t.quoted) {
                            AlertSetting::parse(&args)
                        } else {
                            Err(filters::controls::Error::Range)
                        } {
                            Ok(AlertSetting::Numbered(alert)) => {
                                sound_id.set_value(f64::from(alert.id));
                                sound_volume.set_value(f64::from(alert.volume));
                                notes.push(format!(
                                    "{title} {} · volume {}",
                                    alert.id, alert.volume
                                ));
                            }
                            Ok(AlertSetting::Disabled) => {
                                notes.push(format!("{title} explicitly disabled"))
                            }
                            Err(_) => notes.push(format!("Unmodeled {title} (preserved)")),
                        }
                    }
                    "CustomAlertSound" | "CustomAlertSoundOptional" => {
                        let optional = d.name == "CustomAlertSoundOptional";
                        let (entry, vol) = if optional { (&on, &ov) } else { (&cn, &cv) };
                        match CustomSound::parse(&d.args, optional) {
                            Ok(CustomSound::Files { names, volume }) => {
                                entry.set_text(&names);
                                vol.set_value(f64::from(volume));
                                notes.push(format!("{} · {} · volume {}", d.name, names, volume));
                            }
                            Ok(CustomSound::Disabled) => {
                                notes.push(format!("{} explicitly disabled", d.name))
                            }
                            Err(_) => {
                                notes.push(format!("{} (unmodeled source preserved)", d.name))
                            }
                        }
                    }
                    "DisableDropSound"
                    | "EnableDropSound"
                    | "DisableDropSoundIfAlertSound"
                    | "EnableDropSoundIfAlertSound" => notes.push(format!(
                        "{} {}",
                        d.name,
                        d.args
                            .iter()
                            .map(|t| t.text.as_str())
                            .collect::<Vec<_>>()
                            .join(" ")
                    )),
                    _ => {}
                }
            }
            status.set_text(&if notes.is_empty() {
                "No explicit sound directives in selected rule".into()
            } else {
                notes.join(" · ")
            });
        })
    };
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
        let (source, change, refresh, rules, list) = (
            source.clone(),
            change.clone(),
            refresh.clone(),
            rules.clone(),
            list.downgrade(),
        );
        apply.connect_clicked(move |_| {
            let Some(l) = list.upgrade() else { return };
            if rules.borrow().is_empty() {
                status_rule.set_text("Open a filter containing a rule first.");
                return;
            }
            let Some(line) = selected_index(&l).and_then(|i| rules.borrow().get(i).copied()) else {
                status_rule.set_text("Select a rule first.");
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
                alert: numbered_edit(&alert_mode, &alert_id, &alert_volume),
                positional_alert: numbered_edit(
                    &positional_mode,
                    &positional_id,
                    &positional_volume,
                ),
                custom_alert: custom_edit(&custom_mode, &custom_name, &custom_volume),
                optional_custom_alert: custom_edit(
                    &optional_mode,
                    &optional_name,
                    &optional_volume,
                ),
                silence_drop: explicit(&drop_mode, ()),
                enable_drop: explicit(&enable_drop, ()),
                silence_drop_if_alert: explicit(&silence_if, ()),
                enable_drop_if_alert: explicit(&enable_if, ()),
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
        let (rules, source, change, refresh, status, list) = (
            rules.clone(),
            source.clone(),
            change.clone(),
            refresh.clone(),
            status.clone(),
            list.downgrade(),
        );
        for (button, op) in [(up.clone(), 0u8), (down.clone(), 1u8), (copy.clone(), 2u8)] {
            let (rules, source, change, refresh, status, list) = (
                rules.clone(),
                source.clone(),
                change.clone(),
                refresh.clone(),
                status.clone(),
                list.clone(),
            );
            button.connect_clicked(move |_| {
                let Some(l) = list.upgrade() else { return };
                if rules.borrow().is_empty() {
                    status.set_text("Open a filter containing a rule first.");
                    return;
                }
                let Some(idx) = selected_index(&l) else {
                    status.set_text("Select a rule first.");
                    return;
                };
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
                        if let Some(row) = l.row_at_index(keep as i32) {
                            l.select_row(Some(&row));
                        }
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
        let (rules, source, change, refresh, status, win, list) = (
            rules.clone(),
            source.clone(),
            change.clone(),
            refresh.clone(),
            status.clone(),
            win.clone(),
            list.downgrade(),
        );
        del.connect_clicked(move |_| {
            let Some(l) = list.upgrade() else { return };
            if rules.borrow().is_empty() {
                status.set_text("Open a filter containing a rule first.");
                return;
            }
            let Some(idx) = selected_index(&l) else {
                status.set_text("Select a rule first.");
                return;
            };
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

    // LF3: the rule editor form — visibility + conditions, restricted to the
    // parser's vocabulary. The engine validates every value through the real
    // parser+linter; refusals surface as reasons in the status line.
    let conditions = content();
    conditions.set_widget_name("filter-rule-conditions");
    conditions.append(&heading("Rule conditions"));
    conditions.append(&note("Writes only conditions this editor validates against the filter syntax. Refusals name the reason; anything else stays manual in the source editor."));
    let cmodes = ["Keep existing", "Set", "Remove"];
    let vis = choices(&["Keep existing", "Show", "Hide"], "Rule visibility");
    vis.set_widget_name("filter-rule-visibility");
    let cont = choices(
        &["Keep existing", "Continue", "Stop here"],
        "Rule continuation",
    );
    cont.set_widget_name("filter-rule-continue");
    let bt_mode = choices(&cmodes, "BaseType edit action");
    bt_mode.set_widget_name("filter-rule-basetype-mode");
    let bt_entry = gtk::Entry::builder()
        .placeholder_text("Name, e.g. Clasped Sceptre")
        .max_length(160)
        .build();
    bt_entry.set_widget_name("filter-rule-basetype");
    bt_entry.update_property(&[gtk::accessible::Property::Label("BaseType condition name")]);
    let cls_mode = choices(&cmodes, "Class edit action");
    cls_mode.set_widget_name("filter-rule-class-mode");
    let cls_entry = gtk::Entry::builder()
        .placeholder_text("e.g. Wand")
        .max_length(80)
        .build();
    cls_entry.set_widget_name("filter-rule-class");
    cls_entry.update_property(&[gtk::accessible::Property::Label("Class condition name")]);
    let affix_mode = choices(&cmodes, "Named explicit modifier edit action");
    affix_mode.set_widget_name("filter-rule-affix-mode");
    let affix_count = spin(1., 16., 1.);
    affix_count.set_widget_name("filter-rule-affix-count");
    let affix_entry = gtk::Entry::builder()
        .placeholder_text("Affix names separated by semicolons")
        .max_length(2048)
        .build();
    affix_entry.set_widget_name("filter-rule-affix-names");
    let il_mode = choices(&cmodes, "Item level edit action");
    il_mode.set_widget_name("filter-rule-itemlevel-mode");
    let il_op = choices(&[">=", "=", "<="], "Item level operator");
    il_op.set_widget_name("filter-rule-itemlevel-op");
    let il_value = spin(1., 100., 60.);
    il_value.set_widget_name("filter-rule-itemlevel");
    il_value.update_property(&[gtk::accessible::Property::Label("Item level value")]);
    let ar_mode = choices(&cmodes, "Area level edit action");
    ar_mode.set_widget_name("filter-rule-arealevel-mode");
    let ar_op = choices(&[">=", "=", "<="], "Area level operator");
    ar_op.set_widget_name("filter-rule-arealevel-op");
    let ar_value = spin(1., 100., 65.);
    ar_value.set_widget_name("filter-rule-arealevel");
    ar_value.update_property(&[gtk::accessible::Property::Label("Area level value")]);
    let dl_mode = choices(&cmodes, "Drop level edit action");
    dl_mode.set_widget_name("filter-rule-droplevel-mode");
    let dl_op = choices(&[">=", "=", "<="], "Drop level operator");
    dl_op.set_widget_name("filter-rule-droplevel-op");
    let dl_value = spin(1., 100., 60.);
    dl_value.set_widget_name("filter-rule-droplevel");
    dl_value.update_property(&[gtk::accessible::Property::Label("Drop level value")]);
    let sk_mode = choices(&cmodes, "Socket count edit action");
    sk_mode.set_widget_name("filter-rule-sockets-mode");
    let sk_op = choices(&[">=", "=", "<="], "Socket count operator");
    sk_op.set_widget_name("filter-rule-sockets-op");
    let sk_value = spin(0., 100., 4.);
    sk_value.set_widget_name("filter-rule-sockets");
    sk_value.update_property(&[gtk::accessible::Property::Label("Socket count value")]);
    let gl_mode = choices(&cmodes, "Gem level edit action");
    gl_mode.set_widget_name("filter-rule-gemlevel-mode");
    let gl_op = choices(&[">=", "=", "<="], "Gem level operator");
    gl_op.set_widget_name("filter-rule-gemlevel-op");
    let gl_value = spin(1., 100., 20.);
    gl_value.set_widget_name("filter-rule-gemlevel");
    gl_value.update_property(&[gtk::accessible::Property::Label("Gem level value")]);
    let ss_mode = choices(&cmodes, "Stack size edit action");
    ss_mode.set_widget_name("filter-rule-stacksize-mode");
    let ss_op = choices(&[">=", "=", "<="], "Stack size operator");
    ss_op.set_widget_name("filter-rule-stacksize-op");
    let ss_value = spin(0., 1000., 100.);
    ss_value.set_widget_name("filter-rule-stacksize");
    ss_value.update_property(&[gtk::accessible::Property::Label("Stack size value")]);
    let wt_mode = choices(&cmodes, "Waystone tier edit action");
    wt_mode.set_widget_name("filter-rule-waystonetier-mode");
    let wt_op = choices(&[">=", "=", "<="], "Waystone tier operator");
    wt_op.set_widget_name("filter-rule-waystonetier-op");
    let wt_value = spin(1., 100., 15.);
    wt_value.set_widget_name("filter-rule-waystonetier");
    wt_value.update_property(&[gtk::accessible::Property::Label("Waystone tier value")]);
    let uit_mode = choices(&cmodes, "Unidentified item tier edit action");
    uit_mode.set_widget_name("filter-rule-unidentifieditemtier-mode");
    let uit_op = choices(&[">=", "=", "<="], "Unidentified item tier operator");
    uit_op.set_widget_name("filter-rule-unidentifieditemtier-op");
    let uit_value = spin(1., 100., 60.);
    uit_value.set_widget_name("filter-rule-unidentifieditemtier");
    uit_value.update_property(&[gtk::accessible::Property::Label(
        "Unidentified item tier value",
    )]);
    let wd_mode = choices(&cmodes, "Width edit action");
    wd_mode.set_widget_name("filter-rule-width-mode");
    let wd_op = choices(&[">=", "=", "<="], "Width operator");
    wd_op.set_widget_name("filter-rule-width-op");
    let wd_value = spin(1., 100., 6.);
    wd_value.set_widget_name("filter-rule-width");
    wd_value.update_property(&[gtk::accessible::Property::Label("Width value")]);
    let ht_mode = choices(&cmodes, "Height edit action");
    ht_mode.set_widget_name("filter-rule-height-mode");
    let ht_op = choices(&[">=", "=", "<="], "Height operator");
    ht_op.set_widget_name("filter-rule-height-op");
    let ht_value = spin(1., 100., 6.);
    ht_value.set_widget_name("filter-rule-height");
    ht_value.update_property(&[gtk::accessible::Property::Label("Height value")]);
    let ba_mode = choices(&cmodes, "Base armour edit action");
    ba_mode.set_widget_name("filter-rule-basearmour-mode");
    let ba_op = choices(&[">=", "=", "<="], "Base armour operator");
    ba_op.set_widget_name("filter-rule-basearmour-op");
    let ba_value = spin(0., 65535., 0.);
    ba_value.set_widget_name("filter-rule-basearmour");
    ba_value.update_property(&[gtk::accessible::Property::Label("Base armour value")]);
    let be_mode = choices(&cmodes, "Base evasion edit action");
    be_mode.set_widget_name("filter-rule-baseevasion-mode");
    let be_op = choices(&[">=", "=", "<="], "Base evasion operator");
    be_op.set_widget_name("filter-rule-baseevasion-op");
    let be_value = spin(0., 65535., 0.);
    be_value.set_widget_name("filter-rule-baseevasion");
    be_value.update_property(&[gtk::accessible::Property::Label("Base evasion value")]);
    let bs_mode = choices(&cmodes, "Base energy shield edit action");
    bs_mode.set_widget_name("filter-rule-baseenergyshield-mode");
    let bs_op = choices(&[">=", "=", "<="], "Base energy shield operator");
    bs_op.set_widget_name("filter-rule-baseenergyshield-op");
    let bs_value = spin(0., 65535., 0.);
    bs_value.set_widget_name("filter-rule-baseenergyshield");
    bs_value.update_property(&[gtk::accessible::Property::Label("Base energy shield value")]);
    let twice_cor = choices(
        &["Keep existing", "True", "False"],
        "Twice corrupted condition",
    );
    twice_cor.set_widget_name("filter-rule-twicecorrupted");
    let any_ench = choices(
        &["Keep existing", "True", "False"],
        "Any enchantment condition",
    );
    any_ench.set_widget_name("filter-rule-anyenchantment");
    let always_show = choices(&["Keep existing", "True", "False"], "Always show condition");
    always_show.set_widget_name("filter-rule-alwaysshow");
    let vaal_unique = choices(
        &["Keep existing", "True", "False"],
        "Is Vaal unique condition",
    );
    vaal_unique.set_widget_name("filter-rule-isvaalunique");
    let vaal_mod = choices(
        &["Keep existing", "True", "False"],
        "Has Vaal unique mod condition",
    );
    vaal_mod.set_widget_name("filter-rule-hasvaaluniquemod");
    let quality_mode = choices(&cmodes, "Quality edit action");
    quality_mode.set_widget_name("filter-rule-quality-mode");
    let quality_op = choices(&[">=", "=", "<="], "Quality operator");
    quality_op.set_widget_name("filter-rule-quality-op");
    let quality = spin(0., 100., 20.);
    quality.set_widget_name("filter-rule-quality");
    quality.update_property(&[gtk::accessible::Property::Label("Quality value")]);
    let identified = choices(
        &["Keep existing", "True", "False", "Remove"],
        "Identified condition",
    );
    identified.set_widget_name("filter-rule-identified");
    let rar_mode = choices(&cmodes, "Rarity edit action");
    rar_mode.set_widget_name("filter-rule-rarity-mode");
    let rar_box = gtk::Box::new(gtk::Orientation::Horizontal, 7);
    let mut rarity_checks = Vec::new();
    for name in ["Normal", "Magic", "Rare", "Unique"] {
        let c = gtk::CheckButton::with_label(name);
        c.set_widget_name(&format!("filter-rule-rarity-{}", name.to_lowercase()));
        rar_box.append(&c);
        rarity_checks.push(c);
    }
    let cor = choices(&["Keep existing", "True", "False"], "Corrupted condition");
    cor.set_widget_name("filter-rule-corrupted");
    let mir = choices(&["Keep existing", "True", "False"], "Mirrored condition");
    mir.set_widget_name("filter-rule-mirrored");
    let cgrid = gtk::Grid::builder()
        .column_spacing(7)
        .row_spacing(8)
        .build();
    for (r, (title, widgets)) in [
        ("Visibility", vec![vis.upcast_ref::<gtk::Widget>()]),
        ("Continue", vec![cont.upcast_ref::<gtk::Widget>()]),
        (
            "BaseType",
            vec![bt_mode.upcast_ref::<gtk::Widget>(), bt_entry.upcast_ref()],
        ),
        (
            "Class",
            vec![cls_mode.upcast_ref::<gtk::Widget>(), cls_entry.upcast_ref()],
        ),
        (
            "Named mod count ≥",
            vec![
                affix_mode.upcast_ref::<gtk::Widget>(),
                affix_count.upcast_ref(),
                affix_entry.upcast_ref(),
            ],
        ),
        (
            "Item level",
            vec![
                il_mode.upcast_ref::<gtk::Widget>(),
                il_op.upcast_ref::<gtk::Widget>(),
                il_value.upcast_ref(),
            ],
        ),
        (
            "Drop level",
            vec![
                dl_mode.upcast_ref::<gtk::Widget>(),
                dl_op.upcast_ref::<gtk::Widget>(),
                dl_value.upcast_ref(),
            ],
        ),
        (
            "Socket count",
            vec![
                sk_mode.upcast_ref::<gtk::Widget>(),
                sk_op.upcast_ref::<gtk::Widget>(),
                sk_value.upcast_ref(),
            ],
        ),
        (
            "Area level",
            vec![
                ar_mode.upcast_ref::<gtk::Widget>(),
                ar_op.upcast_ref::<gtk::Widget>(),
                ar_value.upcast_ref(),
            ],
        ),
        (
            "Gem level",
            vec![
                gl_mode.upcast_ref::<gtk::Widget>(),
                gl_op.upcast_ref::<gtk::Widget>(),
                gl_value.upcast_ref(),
            ],
        ),
        (
            "Stack size",
            vec![
                ss_mode.upcast_ref::<gtk::Widget>(),
                ss_op.upcast_ref::<gtk::Widget>(),
                ss_value.upcast_ref(),
            ],
        ),
        (
            "Waystone tier",
            vec![
                wt_mode.upcast_ref::<gtk::Widget>(),
                wt_op.upcast_ref::<gtk::Widget>(),
                wt_value.upcast_ref(),
            ],
        ),
        (
            "Unidentified item tier",
            vec![
                uit_mode.upcast_ref::<gtk::Widget>(),
                uit_op.upcast_ref::<gtk::Widget>(),
                uit_value.upcast_ref(),
            ],
        ),
        (
            "Width",
            vec![
                wd_mode.upcast_ref::<gtk::Widget>(),
                wd_op.upcast_ref::<gtk::Widget>(),
                wd_value.upcast_ref(),
            ],
        ),
        (
            "Height",
            vec![
                ht_mode.upcast_ref::<gtk::Widget>(),
                ht_op.upcast_ref::<gtk::Widget>(),
                ht_value.upcast_ref(),
            ],
        ),
        (
            "Base armour",
            vec![
                ba_mode.upcast_ref::<gtk::Widget>(),
                ba_op.upcast_ref::<gtk::Widget>(),
                ba_value.upcast_ref(),
            ],
        ),
        (
            "Base evasion",
            vec![
                be_mode.upcast_ref::<gtk::Widget>(),
                be_op.upcast_ref::<gtk::Widget>(),
                be_value.upcast_ref(),
            ],
        ),
        (
            "Base energy shield",
            vec![
                bs_mode.upcast_ref::<gtk::Widget>(),
                bs_op.upcast_ref::<gtk::Widget>(),
                bs_value.upcast_ref(),
            ],
        ),
        (
            "Rarity",
            vec![rar_mode.upcast_ref::<gtk::Widget>(), rar_box.upcast_ref()],
        ),
        ("Corrupted", vec![cor.upcast_ref::<gtk::Widget>()]),
        (
            "Twice corrupted",
            vec![twice_cor.upcast_ref::<gtk::Widget>()],
        ),
        ("Mirrored", vec![mir.upcast_ref::<gtk::Widget>()]),
        (
            "Any enchantment",
            vec![any_ench.upcast_ref::<gtk::Widget>()],
        ),
        ("Always show", vec![always_show.upcast_ref::<gtk::Widget>()]),
        ("Identified", vec![identified.upcast_ref::<gtk::Widget>()]),
        (
            "Is Vaal unique",
            vec![vaal_unique.upcast_ref::<gtk::Widget>()],
        ),
        (
            "Has Vaal unique mod",
            vec![vaal_mod.upcast_ref::<gtk::Widget>()],
        ),
        (
            "Quality",
            vec![
                quality_mode.upcast_ref::<gtk::Widget>(),
                quality_op.upcast_ref::<gtk::Widget>(),
                quality.upcast_ref(),
            ],
        ),
    ]
    .into_iter()
    .enumerate()
    {
        cgrid.attach(&label(title), 0, r as i32, 1, 1);
        for (i, w) in widgets.into_iter().enumerate() {
            cgrid.attach(w, i as i32 + 1, r as i32, 1, 1);
        }
    }
    conditions.append(&cgrid);
    let apply_conditions = gtk::Button::with_label("Apply rule conditions");
    apply_conditions.add_css_class("suggested-action");
    apply_conditions.set_widget_name("filter-rule-apply-conditions");
    conditions.append(&apply_conditions);
    tabs.append_page(
        &scrolled(&conditions),
        Some(&gtk::Label::new(Some("Conditions"))),
    );
    {
        let (rules, source, change, refresh, status, list) = (
            rules.clone(),
            source.clone(),
            change.clone(),
            refresh.clone(),
            status.clone(),
            list.downgrade(),
        );
        let (vis, cont, bt_mode, bt_entry, cls_mode, cls_entry, il_mode, il_op, il_value) = (
            vis.clone(),
            cont.clone(),
            bt_mode.clone(),
            bt_entry.clone(),
            cls_mode.clone(),
            cls_entry.clone(),
            il_mode.clone(),
            il_op.clone(),
            il_value.clone(),
        );
        let (affix_mode, affix_count, affix_entry) =
            (affix_mode.clone(), affix_count.clone(), affix_entry.clone());
        let (rar_mode, rarity_checks, cor, mir) = (
            rar_mode.clone(),
            rarity_checks.clone(),
            cor.clone(),
            mir.clone(),
        );
        let (ar_mode, ar_op, ar_value) = (ar_mode.clone(), ar_op.clone(), ar_value.clone());
        let (dl_mode, dl_op, dl_value) = (dl_mode.clone(), dl_op.clone(), dl_value.clone());
        let (sk_mode, sk_op, sk_value) = (sk_mode.clone(), sk_op.clone(), sk_value.clone());
        let (gl_mode, gl_op, gl_value) = (gl_mode.clone(), gl_op.clone(), gl_value.clone());
        let (ss_mode, ss_op, ss_value) = (ss_mode.clone(), ss_op.clone(), ss_value.clone());
        let (wt_mode, wt_op, wt_value) = (wt_mode.clone(), wt_op.clone(), wt_value.clone());
        let (uit_mode, uit_op, uit_value) = (uit_mode.clone(), uit_op.clone(), uit_value.clone());
        let (wd_mode, wd_op, wd_value) = (wd_mode.clone(), wd_op.clone(), wd_value.clone());
        let (ht_mode, ht_op, ht_value) = (ht_mode.clone(), ht_op.clone(), ht_value.clone());
        let (ba_mode, ba_op, ba_value) = (ba_mode.clone(), ba_op.clone(), ba_value.clone());
        let (be_mode, be_op, be_value) = (be_mode.clone(), be_op.clone(), be_value.clone());
        let (bs_mode, bs_op, bs_value) = (bs_mode.clone(), bs_op.clone(), bs_value.clone());
        let (twice_cor, any_ench, always_show, vaal_unique, vaal_mod) = (
            twice_cor.clone(),
            any_ench.clone(),
            always_show.clone(),
            vaal_unique.clone(),
            vaal_mod.clone(),
        );
        let (quality_mode, quality_op, quality, identified) = (
            quality_mode.clone(),
            quality_op.clone(),
            quality.clone(),
            identified.clone(),
        );
        apply_conditions.connect_clicked(move |_| {
            let Some(l) = list.upgrade() else { return };
            if rules.borrow().is_empty() {
                status.set_text("Open a filter containing a rule first.");
                return;
            }
            let Some(line) = selected_index(&l).and_then(|i| rules.borrow().get(i).copied()) else {
                status.set_text("Select a rule first.");
                return;
            };
            fn attempt(failed: &mut Option<String>, doc: &mut String, r: Result<String, Error>) {
                if failed.is_some() {
                    return;
                }
                match r {
                    Ok(t) => *doc = t,
                    Err(e) => *failed = Some(e.to_string()),
                }
            }
            let original = source();
            let mut doc = original.clone();
            let mut failed: Option<String> = None;
            match vis.selected() {
                1 => {
                    let r = set_action(&doc, line, Action::Show);
                    attempt(&mut failed, &mut doc, r);
                }
                2 => {
                    let r = set_action(&doc, line, Action::Hide);
                    attempt(&mut failed, &mut doc, r);
                }
                _ => {}
            }
            match cont.selected() {
                1 => {
                    let r = set_continue(&doc, line, true);
                    attempt(&mut failed, &mut doc, r);
                }
                2 => {
                    let r = set_continue(&doc, line, false);
                    attempt(&mut failed, &mut doc, r);
                }
                _ => {}
            }
            for (mode, entry, name) in [
                (&bt_mode, &bt_entry, "BaseType"),
                (&cls_mode, &cls_entry, "Class"),
            ] {
                match explicit(mode, ()) {
                    Edit::Apply(_) => {
                        let v = entry.text().trim().to_string();
                        if v.is_empty() {
                            failed = Some(format!(
                                "{name}: enter a name first, or keep the existing condition."
                            ));
                        } else {
                            let r = set_directive(&doc, line, name, &format!("== \"{v}\""));
                            attempt(&mut failed, &mut doc, r);
                        }
                    }
                    Edit::Remove => {
                        let r = remove_directive(&doc, line, name);
                        attempt(&mut failed, &mut doc, r);
                    }
                    Edit::Keep => {}
                }
            }
            match explicit(&affix_mode,()) {
                Edit::Apply(_)=>{
                    let text=affix_entry.text();let names=text.split(';').map(str::trim).filter(|s|!s.is_empty()).collect::<Vec<_>>();
                    if names.is_empty()||names.iter().any(|s|s.contains('"')||s.chars().any(char::is_control)) {failed=Some("Enter affix names separated by semicolons, without quotes or control characters.".into());}
                    else {let value=format!(">={} {}",affix_count.value_as_int(),names.iter().map(|n|format!("\"{n}\"")).collect::<Vec<_>>().join(" "));let r=set_directive(&doc,line,"HasExplicitMod",&value);attempt(&mut failed,&mut doc,r);}
                },
                Edit::Remove=>{let r=remove_directive(&doc,line,"HasExplicitMod");attempt(&mut failed,&mut doc,r);},Edit::Keep=>{}
            }
            for (name, mode, condition, value) in [
                ("ItemLevel", &il_mode, &il_op, &il_value),
                ("DropLevel", &dl_mode, &dl_op, &dl_value),
                ("Sockets", &sk_mode, &sk_op, &sk_value),
                ("AreaLevel", &ar_mode, &ar_op, &ar_value),
                ("Quality", &quality_mode, &quality_op, &quality),
                ("GemLevel", &gl_mode, &gl_op, &gl_value),
                ("StackSize", &ss_mode, &ss_op, &ss_value),
                ("WaystoneTier", &wt_mode, &wt_op, &wt_value),
                ("UnidentifiedItemTier", &uit_mode, &uit_op, &uit_value),
                ("Width", &wd_mode, &wd_op, &wd_value),
                ("Height", &ht_mode, &ht_op, &ht_value),
                ("BaseArmour", &ba_mode, &ba_op, &ba_value),
                ("BaseEvasion", &be_mode, &be_op, &be_value),
                ("BaseEnergyShield", &bs_mode, &bs_op, &bs_value),
            ] {
                match explicit(mode, ()) {
                    Edit::Apply(_) => {
                        let op = [">=", "=", "<="]
                            .get(condition.selected() as usize)
                            .copied()
                            .unwrap_or(">=");
                        let r = set_directive(
                            &doc,
                            line,
                            name,
                            &format!("{op} {}", value.value_as_int()),
                        );
                        attempt(&mut failed, &mut doc, r);
                    }
                    Edit::Remove => {
                        let r = remove_directive(&doc, line, name);
                        attempt(&mut failed, &mut doc, r);
                    }
                    Edit::Keep => {}
                }
            }
            match explicit(&rar_mode, ()) {
                Edit::Apply(_) => {
                    let picked: Vec<&str> = ["Normal", "Magic", "Rare", "Unique"]
                        .iter()
                        .zip(rarity_checks.iter())
                        .filter(|(_, c)| c.is_active())
                        .map(|(name, _)| *name)
                        .collect();
                    if picked.is_empty() {
                        failed = Some(
                            "Rarity: tick at least one rarity, or keep the existing condition."
                                .to_string(),
                        );
                    } else {
                        let r = set_directive(&doc, line, "Rarity", &picked.join(" "));
                        attempt(&mut failed, &mut doc, r);
                    }
                }
                Edit::Remove => {
                    let r = remove_directive(&doc, line, "Rarity");
                    attempt(&mut failed, &mut doc, r);
                }
                Edit::Keep => {}
            }
            for (dd, name) in [
                (&cor, "Corrupted"),
                (&mir, "Mirrored"),
                (&identified, "Identified"),
                (&twice_cor, "TwiceCorrupted"),
                (&any_ench, "AnyEnchantment"),
                (&always_show, "AlwaysShow"),
                (&vaal_unique, "IsVaalUnique"),
                (&vaal_mod, "HasVaalUniqueMod"),
            ] {
                match dd.selected() {
                    1 => {
                        let r = set_directive(&doc, line, name, "True");
                        attempt(&mut failed, &mut doc, r);
                    }
                    2 => {
                        let r = set_directive(&doc, line, name, "False");
                        attempt(&mut failed, &mut doc, r);
                    }
                    3 if name == "Identified" => {
                        let r = remove_directive(&doc, line, name);
                        attempt(&mut failed, &mut doc, r);
                    }
                    _ => {}
                }
            }
            if let Some(m) = failed {
                status.set_text(&m);
            } else if doc != original {
                change(doc);
                refresh();
                status.set_text("Conditions updated in this draft; nothing installed.");
            } else {
                status.set_text("No condition changes to apply.");
            }
        });
    }

    // Reflect the selected rule into the form. Only values the form can write
    // back unchanged are reflected (canonical exact-name conditions, the
    // supported item-level operators, known rarity names, True/False flags);
    // hand-written variants stay on Keep so applying can never silently
    // change their semantics.
    {
        let (list, source) = (list.downgrade(), source.clone());
        let reflect: Rc<dyn Fn()> = Rc::new(move || {
            vis.set_selected(0);
            cont.set_selected(0);
            bt_mode.set_selected(0);
            bt_entry.set_text("");
            cls_mode.set_selected(0);
            cls_entry.set_text("");
            affix_mode.set_selected(0);
            affix_count.set_value(1.);
            affix_entry.set_text("");
            il_mode.set_selected(0);
            il_op.set_selected(0);
            il_value.set_value(60.);
            ar_mode.set_selected(0);
            ar_op.set_selected(0);
            ar_value.set_value(65.);
            dl_mode.set_selected(0);
            dl_op.set_selected(0);
            dl_value.set_value(60.);
            sk_mode.set_selected(0);
            sk_op.set_selected(0);
            sk_value.set_value(4.);
            gl_mode.set_selected(0);
            gl_op.set_selected(0);
            gl_value.set_value(20.);
            ss_mode.set_selected(0);
            ss_op.set_selected(0);
            ss_value.set_value(100.);
            wt_mode.set_selected(0);
            wt_op.set_selected(0);
            wt_value.set_value(15.);
            uit_mode.set_selected(0);
            uit_op.set_selected(0);
            uit_value.set_value(60.);
            wd_mode.set_selected(0);
            wd_op.set_selected(0);
            wd_value.set_value(6.);
            ht_mode.set_selected(0);
            ht_op.set_selected(0);
            ht_value.set_value(6.);
            ba_mode.set_selected(0);
            ba_op.set_selected(0);
            ba_value.set_value(0.);
            be_mode.set_selected(0);
            be_op.set_selected(0);
            be_value.set_value(0.);
            bs_mode.set_selected(0);
            bs_op.set_selected(0);
            bs_value.set_value(0.);
            twice_cor.set_selected(0);
            any_ench.set_selected(0);
            always_show.set_selected(0);
            vaal_unique.set_selected(0);
            vaal_mod.set_selected(0);
            quality_mode.set_selected(0);
            quality_op.set_selected(0);
            quality.set_value(20.);
            identified.set_selected(0);
            rar_mode.set_selected(0);
            for c in rarity_checks.iter() {
                c.set_active(false);
            }
            cor.set_selected(0);
            mir.set_selected(0);
            let Some(l) = list.upgrade() else { return };
            let Some(sel) = selected_index(&l) else {
                return;
            };
            let raw = source();
            if raw.len() > 2_000_000 {
                return;
            }
            let doc = Document::parse(&raw);
            let Some(b) = doc.blocks().get(sel) else {
                return;
            };
            vis.set_selected(if b.action == Action::Show { 1 } else { 2 });
            cont.set_selected(if b.continues { 1 } else { 2 });
            let args_of = |d: &filters::Directive| -> Vec<String> {
                d.args.iter().map(|t| t.text.clone()).collect()
            };
            let is_op = |t: &str| matches!(t, "==" | "=" | "!=" | "!" | "<" | ">" | "<=" | ">=");
            for (name, mode, entry) in [
                ("BaseType", &bt_mode, &bt_entry),
                ("Class", &cls_mode, &cls_entry),
            ] {
                let Some(d) = b.directives.iter().find(|x| x.name == name) else {
                    continue;
                };
                let args = args_of(d);
                let (op, vals) = match args.first() {
                    Some(first) if is_op(first) => (Some(first.as_str()), &args[1..]),
                    _ => (None, args.as_slice()),
                };
                if vals.len() == 1 && op.is_some_and(|o| o == "==" || o == "=") {
                    mode.set_selected(1);
                    entry.set_text(&vals[0]);
                }
            }
            let affix_rules = b
                .directives
                .iter()
                .filter(|d| d.name == "HasExplicitMod")
                .collect::<Vec<_>>();
            if let [directive] = affix_rules.as_slice()
                && let Some((count, names)) = filters::explicit_mod_count(&directive.args)
                && count <= 16
                && names.len() <= 64
                && names
                    .iter()
                    .all(|n| n.text.len() <= 128 && !n.text.contains(';'))
            {
                affix_count.set_value(count as f64);
                affix_entry.set_text(
                    &names
                        .iter()
                        .map(|t| t.text.as_str())
                        .collect::<Vec<_>>()
                        .join("; "),
                );
                // Reflect exact values but keep the unchanged source byte-for-byte.
                affix_mode.set_selected(0);
            }
            for (name, mode, op_widget, value, minimum) in [
                ("ItemLevel", &il_mode, &il_op, &il_value, 1),
                ("DropLevel", &dl_mode, &dl_op, &dl_value, 1),
                ("Sockets", &sk_mode, &sk_op, &sk_value, 0),
                ("AreaLevel", &ar_mode, &ar_op, &ar_value, 1),
                ("Quality", &quality_mode, &quality_op, &quality, 0),
                ("GemLevel", &gl_mode, &gl_op, &gl_value, 1),
                ("StackSize", &ss_mode, &ss_op, &ss_value, 0),
                ("WaystoneTier", &wt_mode, &wt_op, &wt_value, 1),
                ("UnidentifiedItemTier", &uit_mode, &uit_op, &uit_value, 1),
                ("Width", &wd_mode, &wd_op, &wd_value, 1),
                ("Height", &ht_mode, &ht_op, &ht_value, 1),
                ("BaseArmour", &ba_mode, &ba_op, &ba_value, 0),
                ("BaseEvasion", &be_mode, &be_op, &be_value, 0),
                ("BaseEnergyShield", &bs_mode, &bs_op, &bs_value, 0),
            ] {
                let Some(d) = b.directives.iter().find(|x| x.name == name) else {
                    continue;
                };
                let args = args_of(d);
                let (parsed, vals) = match args.first() {
                    Some(first) if is_op(first) => (Some(first.as_str()), &args[1..]),
                    _ => (None, args.as_slice()),
                };
                if let (Some(o), [v]) = (parsed, vals)
                    && matches!(o, ">=" | "=" | "<=")
                    && let Ok(n) = v.parse::<i32>()
                    // Reflect against the widget's real adjustment bounds, not a
                    // hardcoded cap: StackSize (0..1000) and the defensive stats
                    // (0..65535) carry values above 100 that must reflect and write
                    // back exactly. Out-of-range values stay untouched (Keep), and
                    // unsupported operators/syntax never reach this branch.
                    && (minimum..=value.adjustment().upper() as i32).contains(&n)
                {
                    mode.set_selected(1);
                    op_widget.set_selected(match o {
                        ">=" => 0,
                        "=" => 1,
                        _ => 2,
                    });
                    value.set_value(n as f64);
                }
            }
            if let Some(d) = b.directives.iter().find(|x| x.name == "Rarity") {
                let args = args_of(d);
                if !args.is_empty()
                    && args
                        .iter()
                        .all(|a| matches!(a.as_str(), "Normal" | "Magic" | "Rare" | "Unique"))
                {
                    rar_mode.set_selected(1);
                    for (c, name) in rarity_checks
                        .iter()
                        .zip(["Normal", "Magic", "Rare", "Unique"])
                    {
                        c.set_active(args.iter().any(|a| a == name));
                    }
                }
            }
            for (d_name, dd) in [
                ("Corrupted", &cor),
                ("Mirrored", &mir),
                ("Identified", &identified),
                ("TwiceCorrupted", &twice_cor),
                ("AnyEnchantment", &any_ench),
                ("AlwaysShow", &always_show),
                ("IsVaalUnique", &vaal_unique),
                ("HasVaalUniqueMod", &vaal_mod),
            ] {
                let Some(d) = b.directives.iter().find(|x| x.name == d_name) else {
                    continue;
                };
                match args_of(d).as_slice() {
                    [v] if v == "True" => dd.set_selected(1),
                    [v] if v == "False" => dd.set_selected(2),
                    _ => {}
                }
            }
        });
        let combined: Rc<dyn Fn()> = Rc::new(move || {
            reflect();
            reflect_audio();
        });
        *reflect_hook.borrow_mut() = Some(combined.clone());
        combined();
    }

    // Add a new exact-base rule or preview the current rules for an item.
    let checks = content();
    checks.append(&heading("Exact base and rule preview"));
    checks.append(&note("The local preview resolves a small set of conditions and rule order only. Inspect unresolved rules or reload the exported filter in game to verify final visibility and effects."));
    let base = gtk::Entry::builder()
        .placeholder_text("Base name, e.g. Clasped Sceptre")
        .max_length(160)
        .build();
    base.update_property(&[gtk::accessible::Property::Label("Exact item base name")]);
    base.set_widget_name("filter-preview-base");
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
    // Rarity starts Unknown so a rule that depends on it stays indeterminate
    // until the user states one, instead of silently assuming Magic. Item and
    // area level join the optional set/unknown pattern, so unset stays None and
    // preview() fails closed for them too.
    let rarity = choices(
        &["Unknown", "Normal", "Magic", "Rare", "Unique"],
        "Preview rarity",
    );
    rarity.set_selected(0);
    rarity.set_widget_name("filter-preview-rarity");
    let (lv_set, lv) = preview_numeric("itemlevel", "Item level", 1., 100., 60.);
    let (area_set, area) = preview_numeric("arealevel", "Area level", 1., 100., 65.);
    for w in [
        rarity.upcast_ref::<gtk::Widget>(),
        lv_set.upcast_ref(),
        lv.upcast_ref(),
        area_set.upcast_ref(),
        area.upcast_ref(),
    ] {
        row.append(w);
    }
    checks.append(&row);
    // F2: every remaining engine visibility field is optional and starts
    // unknown. Unset fields stay `None`, so preview() fails closed (reports
    // Indeterminate) instead of guessing — booleans in particular are no longer
    // defaulted to false.
    let more = gtk::Expander::new(Some("More item conditions (optional)"));
    let more_box = vertical(6);
    let class_entry = gtk::Entry::builder()
        .placeholder_text("Item class, e.g. Ring (empty = unknown)")
        .max_length(80)
        .build();
    class_entry.set_widget_name("filter-preview-class");
    class_entry.update_property(&[gtk::accessible::Property::Label(
        "Preview item class; empty means unknown",
    )]);
    more_box.append(&class_entry);
    // Numeric ranges span the rule editor's engine-supported bounds — the engine
    // stores every numeric as u16 (0..=65535) — so any value a rule can
    // reference is previewable; an unset field stays None via its toggle.
    let (dl_set, dl_spin) = preview_numeric("drop_level", "Drop level", 0., 100., 0.);
    let (quality_set, quality_spin) = preview_numeric("quality", "Quality", 0., 100., 0.);
    let (sockets_set, sockets_spin) = preview_numeric("sockets", "Sockets", 0., 100., 0.);
    let (gem_level_set, gem_level_spin) = preview_numeric("gem_level", "Gem level", 0., 100., 0.);
    let (stack_size_set, stack_size_spin) =
        preview_numeric("stack_size", "Stack size", 0., 1000., 0.);
    let (waystone_tier_set, waystone_tier_spin) =
        preview_numeric("waystone_tier", "Waystone tier", 0., 100., 0.);
    let (uit_set, uit_spin) =
        preview_numeric("unidentified_item_tier", "Unidentified tier", 0., 100., 0.);
    let (width_set, width_spin) = preview_numeric("width", "Width", 0., 100., 0.);
    let (height_set, height_spin) = preview_numeric("height", "Height", 0., 100., 0.);
    let (ba_set, ba_spin) = preview_numeric("base_armour", "Base armour", 0., 65535., 0.);
    let (be_set, be_spin) = preview_numeric("base_evasion", "Base evasion", 0., 65535., 0.);
    let (bs_set, bs_spin) =
        preview_numeric("base_energy_shield", "Base energy shield", 0., 65535., 0.);
    for (set, sp) in [
        (&dl_set, &dl_spin),
        (&quality_set, &quality_spin),
        (&sockets_set, &sockets_spin),
        (&gem_level_set, &gem_level_spin),
        (&stack_size_set, &stack_size_spin),
        (&waystone_tier_set, &waystone_tier_spin),
        (&uit_set, &uit_spin),
        (&width_set, &width_spin),
        (&height_set, &height_spin),
        (&ba_set, &ba_spin),
        (&be_set, &be_spin),
        (&bs_set, &bs_spin),
    ] {
        let line = gtk::Box::new(gtk::Orientation::Horizontal, 6);
        line.append(set);
        line.append(sp);
        more_box.append(&line);
    }
    let corrupted_dd = preview_bool("corrupted", "Corrupted");
    let mirrored_dd = preview_bool("mirrored", "Mirrored");
    let identified_dd = preview_bool("identified", "Identified");
    let twice_corrupted_dd = preview_bool("twice_corrupted", "Twice corrupted");
    let any_enchantment_dd = preview_bool("any_enchantment", "Any enchantment");
    let always_show_dd = preview_bool("always_show", "Always show");
    let is_vaal_unique_dd = preview_bool("is_vaal_unique", "Is Vaal unique");
    let has_vaal_unique_mod_dd = preview_bool("has_vaal_unique_mod", "Has Vaal unique mod");
    let explicit_mod_set = gtk::CheckButton::with_label("Known complete identified affix names");
    explicit_mod_set.set_widget_name("filter-preview-explicit-mod-set");
    let explicit_mod_entry = gtk::Entry::builder()
        .placeholder_text("Exact affix names, separated by semicolons")
        .max_length(2048)
        .build();
    explicit_mod_entry.set_widget_name("filter-preview-explicit-mod-names");
    more_box.append(&explicit_mod_set);
    more_box.append(&explicit_mod_entry);

    for dd in [
        &corrupted_dd,
        &mirrored_dd,
        &identified_dd,
        &twice_corrupted_dd,
        &any_enchantment_dd,
        &always_show_dd,
        &is_vaal_unique_dd,
        &has_vaal_unique_mod_dd,
    ] {
        more_box.append(dd);
    }
    more.set_child(Some(&more_box));
    checks.append(&more);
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
              border:Edit::Apply([89,221,247,255]),text:Edit::Apply([175,244,255,255]),background:Edit::Apply([9,37,53,239]),..Default::default()};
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
            let rarity=if rarity.selected()==0{None}else{[Rarity::Normal,Rarity::Magic,Rarity::Rare,Rarity::Unique].get(rarity.selected() as usize-1).copied()};
            let class_text=class_entry.text();
            let class=if class_text.trim().is_empty(){None}else{Some(class_text.trim())};
            let d=Document::parse(&source());
            // F2: every field the user did not explicitly set stays `None`, so
            // preview() fails closed (Indeterminate) for rules that depend on it.
            let explicit_text=explicit_mod_entry.text();
            let explicit_names=explicit_mod_set.is_active().then(||explicit_text.split(';').map(str::trim).filter(|s|!s.is_empty()).collect::<Vec<_>>());
            if explicit_names.as_ref().is_some_and(|v| v.len()>16||v.iter().any(|s|s.len()>128)||opt_bool(&identified_dd)!=Some(true)){status.set_text("Complete affix names require Identified True; at most 16 names of 128 bytes.");return;}
            let item=Item{
                name:name.trim(),
                explicit_mod_names:explicit_names.as_deref(),
                rarity,
                class,
                item_level:opt_num(&lv_set,&lv),
                drop_level:opt_num(&dl_set,&dl_spin),
                area_level:opt_num(&area_set,&area),
                quality:opt_num(&quality_set,&quality_spin),
                sockets:opt_num(&sockets_set,&sockets_spin),
                identified:opt_bool(&identified_dd),
                corrupted:opt_bool(&corrupted_dd),
                mirrored:opt_bool(&mirrored_dd),
                gem_level:opt_num(&gem_level_set,&gem_level_spin),
                stack_size:opt_num(&stack_size_set,&stack_size_spin),
                waystone_tier:opt_num(&waystone_tier_set,&waystone_tier_spin),
                unidentified_item_tier:opt_num(&uit_set,&uit_spin),
                width:opt_num(&width_set,&width_spin),
                height:opt_num(&height_set,&height_spin),
                base_armour:opt_num(&ba_set,&ba_spin),
                base_evasion:opt_num(&be_set,&be_spin),
                base_energy_shield:opt_num(&bs_set,&bs_spin),
                twice_corrupted:opt_bool(&twice_corrupted_dd),
                any_enchantment:opt_bool(&any_enchantment_dd),
                always_show:opt_bool(&always_show_dd),
                is_vaal_unique:opt_bool(&is_vaal_unique_dd),
                has_vaal_unique_mod:opt_bool(&has_vaal_unique_mod_dd),
            };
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
