//! Read-only comparison against the same baseline used by Revert edits.
use super::*;

fn first_changed_line(before: &str, after: &str) -> Option<usize> {
    let mut before_lines = before.split_inclusive('\n');
    let mut after_lines = after.split_inclusive('\n');
    let mut line = 1;
    loop {
        match (before_lines.next(), after_lines.next()) {
            (None, None) => return None,
            (Some(before), Some(after)) if before == after => line += 1,
            _ => return Some(line),
        }
    }
}

fn pane(title: &str) -> (gtk::Box, gtk::TextView) {
    let panel = vertical(4);
    let view = gtk::TextView::builder()
        .editable(false)
        .cursor_visible(false)
        .monospace(true)
        .build();
    view.update_property(&[gtk::accessible::Property::Label(title)]);
    let area = scrolled(&view);
    area.set_vexpand(true);
    area.set_min_content_height(120);
    panel.append(&label(title));
    panel.append(&area);
    (panel, view)
}

pub(super) fn mount(
    tabs: &gtk::Notebook,
    open: &gtk::Button,
    baseline: Rc<RefCell<String>>,
    source: Rc<dyn Fn() -> String>,
) {
    let page = vertical(8);
    page.append(&label(
        "Compare the draft with the baseline used by Revert edits: the last opened filter or exported copy, or an empty draft if neither exists. This does not save, revert, or install anything.",
    ));
    let summary = label("Select this tab to compare the current draft.");
    summary.set_widget_name("filter-revision-comparison-summary");
    page.append(&summary);

    let (left, original) = pane("Baseline source");
    let (right, current) = pane("Current draft source");
    let split = gtk::Paned::builder()
        .orientation(gtk::Orientation::Horizontal)
        .start_child(&left)
        .end_child(&right)
        .wide_handle(true)
        .position(600)
        .vexpand(true)
        .build();
    page.append(&split);
    let index = tabs.append_page(&page, Some(&gtk::Label::new(Some("Compare"))));
    tabs.connect_switch_page(move |_, _, selected| {
        if selected != index {
            return;
        }
        let baseline = baseline.borrow();
        let draft = source();
        if draft.len() > MAX_BYTES {
            original.buffer().set_text("");
            current.buffer().set_text("");
            summary.set_text("Draft exceeds the 2 MB local editor limit. Shorten it before comparing.");
            return;
        }
        let first = first_changed_line(&baseline, &draft);
        let message = match first {
            None => format!("No byte differences · {} bytes.", draft.len()),
            Some(line) => format!(
                "First differing line: {line} · Baseline: {} bytes · Draft: {} bytes. Line endings and a Unicode BOM count as differences.",
                baseline.len(),
                draft.len()
            ),
        };
        summary.set_text(&message);
        for (view, text) in [(&original, baseline.as_str()), (&current, draft.as_str())] {
            let buffer = view.buffer();
            buffer.set_text(text);
            if let Some(mut at) = first
                .and_then(|line| i32::try_from(line.saturating_sub(1)).ok())
                .and_then(|line| buffer.iter_at_line(line))
            {
                view.scroll_to_iter(&mut at, 0.1, true, 0.0, 0.1);
            }
        }
    });
    let tabs = tabs.downgrade();
    open.connect_clicked(move |_| {
        if let Some(tabs) = tabs.upgrade() {
            tabs.set_current_page(Some(index));
        }
    });
}

#[cfg(test)]
mod tests {
    use super::first_changed_line;

    #[test]
    fn exact_comparison_reports_first_different_byte_line() {
        for (before, after, expected) in [
            ("", "", None),
            (
                "\u{feff}Show\r\n# note\r\n",
                "\u{feff}Show\r\n# note\r\n",
                None,
            ),
            ("\u{feff}Show\r\n", "Show\r\n", Some(1)),
            ("Show\nHide\r\n", "Show\nHide\n", Some(2)),
            ("Show\nHide", "Show\nHide\n", Some(2)),
            ("Show\n", "Show\nHide\n", Some(2)),
            ("Show\nHide\n", "Show\n", Some(2)),
        ] {
            assert_eq!(first_changed_line(before, after), expected);
        }
    }
    #[test]
    #[ignore = "requires a local GTK display"]
    fn native_compare_refreshes_without_editing_either_source() {
        use super::*;
        gtk::init().unwrap();
        let tabs = gtk::Notebook::new();
        tabs.append_page(
            &gtk::Label::new(Some("Editor")),
            Some(&gtk::Label::new(Some("Edit"))),
        );
        let open = gtk::Button::with_label("Compare with baseline");
        let baseline = Rc::new(RefCell::new("Show\r\n# original\r\n".to_owned()));
        let draft = Rc::new(RefCell::new("Show\r\n# edited\r\n".to_owned()));
        mount(&tabs, &open, baseline.clone(), {
            let draft = draft.clone();
            Rc::new(move || draft.borrow().clone())
        });
        let page = tabs.nth_page(Some(1)).unwrap();
        let summary = page
            .first_child()
            .unwrap()
            .next_sibling()
            .unwrap()
            .downcast::<gtk::Label>()
            .unwrap();
        let split = summary
            .next_sibling()
            .unwrap()
            .downcast::<gtk::Paned>()
            .unwrap();
        let view = |panel: gtk::Widget| {
            panel
                .last_child()
                .unwrap()
                .downcast::<gtk::ScrolledWindow>()
                .unwrap()
                .child()
                .unwrap()
                .downcast::<gtk::TextView>()
                .unwrap()
        };
        let left = view(split.start_child().unwrap());
        let right = view(split.end_child().unwrap());
        let win = gtk::Window::new();
        win.set_child(Some(&tabs));
        win.present();
        open.emit_clicked();
        assert_eq!(tabs.current_page(), Some(1));
        assert!(summary.text().starts_with("First differing line: 2"));
        assert!(!left.is_editable() && !right.is_editable());
        assert_eq!(buffer_text(&left), *baseline.borrow());
        assert_eq!(buffer_text(&right), *draft.borrow());
        tabs.set_current_page(Some(0));
        *draft.borrow_mut() = baseline.borrow().clone();
        open.emit_clicked();
        assert!(summary.text().starts_with("No byte differences"));
        assert_eq!(buffer_text(&left), buffer_text(&right));
        win.close();
    }
}
