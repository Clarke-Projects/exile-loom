//! End-to-end test driven by tools/filter_portal_qa.sh on a private X display.
use super::*;

fn descendants(root: &gtk::Widget) -> Vec<gtk::Widget> {
    let mut widgets = vec![root.clone()];
    let mut child = root.first_child();
    while let Some(widget) = child {
        widgets.extend(descendants(&widget));
        child = widget.next_sibling();
    }
    widgets
}

fn until(label: &str, predicate: impl Fn() -> bool) {
    let context = gtk::glib::MainContext::default();
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(30);
    loop {
        while context.iteration(false) {}
        if predicate() {
            break;
        }
        assert!(std::time::Instant::now() < deadline, "timed out: {label}");
        std::thread::sleep(std::time::Duration::from_millis(20));
    }
}

#[test]
#[ignore = "requires tools/filter_portal_qa.sh (private D-Bus + real desktop file chooser)"]
fn native_loot_filter_portal_roundtrip() {
    let root = std::env::var_os("EXILE_FILTER_PORTAL_FIXTURE")
        .map(PathBuf::from)
        .expect("run tools/filter_portal_qa.sh");
    let source = root.join("Source.filter");
    let destination = root.join("Export.filter");
    let bytes = std::fs::read(&source).unwrap();
    assert!(!destination.exists());

    gtk::init().unwrap();
    let win = gtk::ApplicationWindow::builder()
        .title("Exile Loom filter portal fixture")
        .default_width(1030)
        .default_height(720)
        .build();
    let page = filter_view::page(
        &win,
        &catalog::default_release(),
        Rc::new(RefCell::new(serde_json::Value::Null)),
    );
    win.set_child(Some(&page));
    win.present();
    let widgets = descendants(page.upcast_ref());
    let button = |label| {
        widgets
            .iter()
            .find_map(|widget| {
                let b = widget.downcast_ref::<gtk::Button>()?;
                (b.label().as_deref() == Some(label)).then(|| b.clone())
            })
            .unwrap_or_else(|| panic!("missing button: {label}"))
    };
    let shows = |prefix| {
        widgets.iter().any(|widget| {
            widget
                .downcast_ref::<gtk::Label>()
                .is_some_and(|label| label.text().starts_with(prefix))
        })
    };

    let large = std::env::var("EXILE_FILTER_LARGE_FIXTURE").is_ok_and(|value| value == "1");
    let expected = if large {
        "475 rules · 0 errors · 475 warnings"
    } else {
        "1 rules · 0 errors"
    };
    let spinner = widgets
        .iter()
        .find(|widget| widget.widget_name() == "filter-loading-spinner")
        .and_then(|widget| widget.downcast_ref::<gtk::Spinner>())
        .expect("loading spinner");
    let open = button("Open filter");
    let export = button("Export copy");
    open.emit_clicked();
    if large {
        until("feedback arrives while loading the large filter", || {
            spinner.is_spinning() && shows("Loading Source.filter · checking filter rules")
        });
        assert!(
            !export.is_sensitive(),
            "export must not race the pending open"
        );
    }
    until("source opened through portal", || {
        shows("Opened Source.filter")
    });
    assert!(shows(expected));
    assert!(!spinner.is_visible());
    if large {
        let warnings_present = widgets
            .iter()
            .filter_map(|widget| widget.downcast_ref::<gtk::TextView>())
            .map(|view| view.buffer())
            .any(|buffer| {
                let text = buffer.text(&buffer.start_iter(), &buffer.end_iter(), true);
                text.contains("Warning · lines")
                    && text.contains(
                        "Exact BaseType \"__ExileLoom missing fixture base__\" is missing",
                    )
            });
        assert!(warnings_present, "catalog warning details must be retained");
    }
    assert!(export.is_sensitive());
    export.emit_clicked();
    until("copy exported through portal", || {
        shows("Exported Export.filter · not installed.")
    });
    assert_eq!(std::fs::read(&destination).unwrap(), bytes);
    assert_eq!(
        std::fs::read(&source).unwrap(),
        bytes,
        "source was modified"
    );

    open.emit_clicked();
    until("export can be opened through portal", || {
        shows("Opened Export.filter")
    });
    assert!(shows(expected));
    win.close();
}
