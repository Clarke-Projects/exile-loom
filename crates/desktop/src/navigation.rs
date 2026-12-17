use gtk::prelude::*;
use gtk4 as gtk;
use std::{cell::Cell, rc::Rc};

/// Height-for-width navigation: every page remains visible at compact widths,
/// including screens too narrow for GTK StackSwitcher's single row.
pub fn page(stack: &gtk::Stack) -> gtk::FlowBox {
    let nav = gtk::FlowBox::builder()
        .selection_mode(gtk::SelectionMode::None)
        .row_spacing(2)
        .column_spacing(3)
        .min_children_per_line(1)
        .max_children_per_line(14)
        .homogeneous(false)
        .valign(gtk::Align::Start)
        .hexpand(true)
        .build();
    nav.add_css_class("planner-nav");
    nav.update_property(&[gtk::accessible::Property::Label("Planner pages")]);
    let model = stack.pages();
    let changing = Rc::new(Cell::new(false));
    let mut selected = Vec::new();
    for i in 0..model.n_items() {
        let Some(p) = model.item(i).and_downcast::<gtk::StackPage>() else {
            continue;
        };
        let Some(name) = p.name() else { continue };
        let title = p.title().unwrap_or_else(|| name.clone());
        let b = gtk::ToggleButton::with_label(&title);
        b.set_widget_name(&format!("nav-{name}"));
        b.set_hexpand(true);
        b.set_active(stack.visible_child_name() == Some(name.clone()));
        let weak = stack.downgrade();
        let change = changing.clone();
        let dest = name.clone();
        b.connect_toggled(move |b| {
            if change.get() {
                return;
            }
            if let Some(s) = weak.upgrade() {
                if s.visible_child_name().as_deref() == Some(dest.as_str()) && !b.is_active() {
                    change.set(true);
                    b.set_active(true);
                    change.set(false);
                } else if b.is_active() {
                    s.set_visible_child_name(&dest);
                }
            }
        });
        selected.push((name, b.downgrade()));
        nav.insert(&b, -1);
        if let Some(parent) = b.parent() {
            // The button is navigable; avoid a second focus stop on its list container.
            parent.set_focusable(false);
        }
    }
    stack.connect_visible_child_name_notify(move |s| {
        changing.set(true);
        let name = s.visible_child_name();
        for (page, b) in &selected {
            if let Some(b) = b.upgrade() {
                b.set_active(name.as_deref() == Some(page.as_str()));
            }
        }
        changing.set(false);
    });
    nav
}

fn step(stack: &gtk::Stack, delta: i32) -> bool {
    let model = stack.pages();
    let n = model.n_items();
    if n <= 1 {
        return false;
    }
    if let Some(i) = (0..n).find(|i| model.is_selected(*i)) {
        let next = (i as i64 + i64::from(delta)).rem_euclid(n as i64) as u32;
        if let Some(p) = model.item(next).and_downcast::<gtk::StackPage>()
            && let Some(name) = p.name()
        {
            stack.set_visible_child_name(&name);
            return true;
        }
    }
    false
}
fn editing_text(mut widget: Option<gtk::Widget>) -> bool {
    while let Some(w) = widget {
        if w.is::<gtk::TextView>()
            || w.is::<gtk::Text>()
            || w.is::<gtk::Entry>()
            || w.is::<gtk::SearchEntry>()
            || w.is::<gtk::SpinButton>()
        {
            return true;
        }
        widget = w.parent();
    }
    false
}
pub fn gamepad(win: &gtk::ApplicationWindow, stack: &gtk::Stack) -> gtk::Label {
    let status = crate::label("Controller navigation enabled");
    status.add_css_class("plan-footer");
    let (mut pad, error) = match gamepad::Gamepad::open() {
        Ok(p) => (Some(p), None),
        Err(e) => (None, Some(e.to_string())),
    };
    if let Some(e) = error {
        status.set_text(&format!(
            "Controller unavailable: {e}. Keyboard remains available."
        ));
        return status;
    }
    let timer = std::time::Instant::now();
    let (w, s, indicator) = (win.downgrade(), stack.downgrade(), status.downgrade());
    let mut previous = None;
    gtk::glib::timeout_add_local(std::time::Duration::from_millis(32), move || {
        let (Some(w), Some(s), Some(i), Some(p)) =
            (w.upgrade(), s.upgrade(), indicator.upgrade(), pad.as_mut())
        else {
            return gtk::glib::ControlFlow::Break;
        };
        let text = editing_text(gtk::prelude::GtkWindowExt::focus(&w));
        let status = p.poll(w.is_active() && !text, timer.elapsed());
        let present = match status {
            Ok(v) => v,
            Err(e) => {
                i.set_text(&format!(
                    "Controller unavailable: {e}. Keyboard remains available."
                ));
                return gtk::glib::ControlFlow::Break;
            }
        };
        if previous != Some(present) {
            previous = Some(present);
            let line = match present {
                gamepad::DeviceStatus::Connected => {
                    "Controller connected · D-pad moves focus · shoulders change page · B returns to Builds"
                }
                gamepad::DeviceStatus::NoController => {
                    "Controller navigation ready · no gamepad detected"
                }
                gamepad::DeviceStatus::Inactive => {
                    "Controller paused while the window is inactive or editing text"
                }
            };
            i.set_text(line);
        }
        for _ in 0..8 {
            let Some(a) = p.pop_action() else { break };
            match a {
                gamepad::Action::PreviousTab => {
                    step(&s, -1);
                }
                gamepad::Action::NextTab => {
                    step(&s, 1);
                }
                gamepad::Action::Back => {
                    if s.child_by_name("builds").is_some() {
                        s.set_visible_child_name("builds");
                    }
                }
                gamepad::Action::Activate => {
                    if let Some(w) = gtk::prelude::GtkWindowExt::focus(&w) {
                        let safe = w.widget_name().starts_with("nav-")
                            || w.downcast_ref::<gtk::Button>()
                                .and_then(|b| b.label())
                                .is_some_and(|l| {
                                    matches!(
                                        l.as_str(),
                                        "Open build"
                                            | "Open active build"
                                            | "Equipment"
                                            | "Skill gems"
                                            | "Passive tree"
                                            | "Inspect minion actions"
                                            | "Back to Builds"
                                            | "Check rules"
                                    )
                                });
                        if safe || w.is::<gtk::Expander>() {
                            w.activate();
                        }
                    }
                }
                direction => {
                    let dir = match direction {
                        gamepad::Action::Up => gtk::DirectionType::Up,
                        gamepad::Action::Down => gtk::DirectionType::Down,
                        gamepad::Action::Left => gtk::DirectionType::Left,
                        gamepad::Action::Right => gtk::DirectionType::Right,
                        _ => unreachable!(),
                    };
                    if !w.child_focus(dir) {
                        let fallback =
                            if matches!(direction, gamepad::Action::Up | gamepad::Action::Left) {
                                gtk::DirectionType::TabBackward
                            } else {
                                gtk::DirectionType::TabForward
                            };
                        w.child_focus(fallback);
                    }
                }
            }
        }
        gtk::glib::ControlFlow::Continue
    });
    status
}

pub fn keyboard(view: &impl IsA<gtk::Widget>, stack: &gtk::Stack) {
    let ctrl = gtk::EventControllerKey::new();
    let stack = stack.downgrade();
    ctrl.connect_key_pressed(move |_, key, _, mods| {
        if !mods.contains(gtk::gdk::ModifierType::CONTROL_MASK) {
            return gtk::glib::Propagation::Proceed;
        }
        let delta = match key {
            gtk::gdk::Key::Page_Up => -1,
            gtk::gdk::Key::Page_Down => 1,
            _ => return gtk::glib::Propagation::Proceed,
        };
        let Some(stack) = stack.upgrade() else {
            return gtk::glib::Propagation::Proceed;
        };
        if step(&stack, delta) {
            return gtk::glib::Propagation::Stop;
        }
        gtk::glib::Propagation::Proceed
    });
    view.add_controller(ctrl);
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    #[ignore = "requires a local GTK display"]
    fn native_navigation_active_and_wrapped() {
        gtk::init().unwrap();
        let s = gtk::Stack::new();
        for (i, k) in (0..10).zip([
            "Builds",
            "Overview",
            "Equipment",
            "Gear Diff",
            "Skill Gems",
            "Minions",
            "Passive Tree",
            "Codex",
            "Crafting",
            "Loot Filters",
        ]) {
            s.add_titled(&gtk::Label::new(None), Some(&format!("nav{i}")), k);
        }
        let entry = gtk::SearchEntry::new();
        assert!(editing_text(Some(entry.clone().upcast())));
        if let Some(text) = entry.first_child() {
            assert!(editing_text(Some(text)));
        }
        let nav = page(&s);
        assert!(!editing_text(Some(nav.clone().upcast())));
        let last = nav
            .child_at_index(9)
            .unwrap()
            .child()
            .unwrap()
            .downcast::<gtk::ToggleButton>()
            .unwrap();
        last.emit_clicked();
        assert_eq!(s.visible_child_name().as_deref(), Some("nav9"));
        last.emit_clicked();
        assert!(last.is_active());
        s.set_visible_child_name("nav0");
        assert!(!last.is_active());
        let (_, wide, _, _) = nav.measure(gtk::Orientation::Vertical, 1250);
        let (_, compact, _, _) = nav.measure(gtk::Orientation::Vertical, 680);
        assert!(compact > wide, "compact {compact}, wide {wide}");
    }
}
