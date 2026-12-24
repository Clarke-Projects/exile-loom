//! Explicit owner-local gear capture evidence viewer, independent of planned
//! builds. Does not fetch an account, trust local JSON, or write build storage.
use gtk::prelude::*;
use gtk4 as gtk;
use imports::Resolution;
use imports::character::{
    CapturedItem, CatalogResolver, CharacterCapture,
    archive::{self, WeaponSet},
};
use std::path::Path;
use std::rc::Rc;

struct Prepared {
    capture: CharacterCapture,
    archive: Vec<u8>,
}
fn prepare(path: &Path, release: &Path) -> Result<Prepared, Box<dyn std::error::Error>> {
    let source = archive::read_file(path)?;
    let resolver = CatalogResolver::open(release)?;
    // The strict archive parser remains authoritative (including on duplicate
    // keys). This probe only routes an archive vs an original response.
    let probe: serde_json::Value =
        serde_json::from_slice(source.strip_prefix(&[0xEF, 0xBB, 0xBF]).unwrap_or(&source))?;
    let (capture, archive) = if probe.get("payload").is_some() {
        (archive::open_archive(&source, &resolver)?, source)
    } else {
        archive::create_archive(&source, &resolver)?
    };
    Ok(Prepared { capture, archive })
}
fn identity(label: &str, value: &Resolution<String>) -> String {
    match value {
        Resolution::Missing => format!("{label} · not resolved"),
        Resolution::Exact(id) => format!("{label} · {id}"),
        Resolution::Ambiguous(ids) => format!("{label} · ambiguous ({})", ids.join(", ")),
    }
}
fn append_item(panel: &gtk::Box, row: &CapturedItem, nested: bool) {
    let title = crate::label(&format!(
        "{}{} · {} · {}",
        if nested { "Socketed: " } else { "" },
        if row.name.is_empty() {
            &row.type_line
        } else {
            &row.name
        },
        row.base_type,
        row.rarity.as_deref().unwrap_or("Rarity not recorded")
    ));
    title.add_css_class("title-3");
    panel.append(&title);
    let mut parts = vec![
        format!(
            "Inventory: {} · position {},{} · mapped slot {:?} · item level {}",
            row.location
                .inventory_id
                .as_deref()
                .unwrap_or("not recorded"),
            row.location
                .x
                .map(|n| n.to_string())
                .unwrap_or_else(|| "—".into()),
            row.location
                .y
                .map(|n| n.to_string())
                .unwrap_or_else(|| "—".into()),
            row.location.slot,
            row.ilvl
        ),
        format!(
            "Observed ID: {}",
            row.item_id.as_deref().unwrap_or("not recorded")
        ),
        identity("Base ID", &row.identity.base),
        identity("Unique ID", &row.identity.unique),
        identity("Augment ID", &row.identity.augment),
        format!(
            "Identified: {} · API verified flag: {} (local evidence only)",
            row.identified, row.verified_flag
        ),
    ];
    for (field, lines) in &row.mod_lines {
        for line in lines {
            parts.push(format!(
                "{field}: {}{}",
                line.description,
                line.flags
                    .as_ref()
                    .map(|flags| format!(
                        " [{}]",
                        flags.iter().cloned().collect::<Vec<_>>().join(", ")
                    ))
                    .unwrap_or_default()
            ));
        }
    }
    for (field, lines) in &row.text_mods {
        for line in lines {
            parts.push(format!("{field}: {line}"));
        }
    }
    for (field, properties) in &row.properties {
        for p in properties {
            parts.push(format!(
                "{field}: {} {}",
                p.name,
                p.values
                    .iter()
                    .map(|(text, ty)| format!("{text} (type {ty})"))
                    .collect::<Vec<_>>()
                    .join(", ")
            ));
        }
    }
    if !row.true_flags.is_empty() {
        parts.push(format!(
            "Flags: {}",
            row.true_flags
                .iter()
                .cloned()
                .collect::<Vec<_>>()
                .join(", ")
        ));
    }
    match &row.sockets {
        None => parts.push("Socket descriptors not recorded.".into()),
        Some(sockets) if sockets.is_empty() => {
            parts.push("Explicit empty socket descriptor list.".into())
        }
        Some(sockets) => {
            for socket in sockets {
                parts.push(format!(
                    "Socket group {} · type {} · item {}",
                    socket.group,
                    socket.socket_type.as_deref().unwrap_or("unknown"),
                    socket.item.as_deref().unwrap_or("unknown")
                ));
            }
        }
    }
    if let Some(index) = row.socket_index {
        parts.push(format!("Observed socket index: {index}"));
    }
    if !row.unprojected_fields.is_empty() {
        parts.push(format!(
            "Unsupported source fields: {}",
            row.unprojected_fields.join(", ")
        ));
    }
    let field = crate::label(&parts.join("\n"));
    field.set_selectable(true);
    field.set_wrap(true);
    panel.append(&field);
    match &row.socketed_items {
        None => panel.append(&crate::label("Socketed item records not returned.")),
        Some(items) if items.is_empty() => {
            panel.append(&crate::label("Explicit empty socketed item list."))
        }
        Some(items) => {
            for item in items {
                append_item(panel, item, true);
            }
        }
    }
    panel.append(&gtk::Separator::new(gtk::Orientation::Horizontal));
}
fn gear_panel(rows: Option<Vec<&CapturedItem>>) -> gtk::ScrolledWindow {
    let panel = crate::vertical(8);
    panel.set_margin_top(12);
    panel.set_margin_bottom(12);
    match rows {
        None => panel.append(&crate::label("Equipment was not returned by the source.")),
        Some(rows) if rows.is_empty() => panel.append(&crate::label(
            "No matching records in this view. This does not establish an empty equipment slot.",
        )),
        Some(rows) => {
            for row in rows {
                append_item(&panel, row, false);
            }
        }
    }
    crate::scrolled(&panel)
}
fn show(win: &gtk::ApplicationWindow, prepared: Prepared) -> gtk::Window {
    let window = gtk::Window::builder()
        .title("Character gear capture · local evidence")
        .transient_for(win)
        .modal(true)
        .default_width(940)
        .default_height(800)
        .build();
    let panel = crate::content();
    let capture = &prepared.capture;
    panel.append(&crate::heading(&format!(
        "{} · {} · level {}",
        capture.name, capture.class, capture.level
    )));
    panel.append(&crate::label("Captured gear only. Planned gear and native build calculations are unchanged. This local JSON is not authenticated by GGG."));
    let provenance = crate::label(&format!(
        "Source: {} · realm {} · SHA-256 {}\nUnimported domains: {:?}",
        capture.source, capture.realm, capture.source_sha256, capture.unimported_domains
    ));
    provenance.set_selectable(true);
    provenance.set_wrap(true);
    panel.append(&provenance);
    let tabs = gtk::Notebook::new();
    tabs.set_vexpand(true);
    tabs.append_page(
        &gear_panel(capture.gear_for(WeaponSet::I)),
        Some(&gtk::Label::new(Some("Captured Set I"))),
    );
    tabs.append_page(
        &gear_panel(capture.gear_for(WeaponSet::II)),
        Some(&gtk::Label::new(Some("Captured Set II"))),
    );
    tabs.append_page(
        &gear_panel(
            capture
                .equipment
                .as_ref()
                .map(|_| capture.unmapped_gear().collect()),
        ),
        Some(&gtk::Label::new(Some("Unmapped records"))),
    );
    panel.append(&tabs);
    let status = crate::label(
        "Export a private versioned archive to retain this evidence. Existing files are never overwritten.",
    );
    status.set_wrap(true);
    panel.append(&status);
    let save = gtk::Button::with_label("Save new gear capture archive");
    save.set_halign(gtk::Align::Start);
    panel.append(&save);
    let bytes = Rc::new(prepared.archive);
    let weak = window.downgrade();
    save.connect_clicked(move |_| {
        let Some(window) = weak.upgrade() else {
            return;
        };
        let dialog = gtk::FileDialog::builder()
            .title("Save new character gear archive")
            .initial_name("character-gear.capture.json")
            .modal(true)
            .build();
        let bytes = bytes.clone();
        let status = status.clone();
        dialog.save(
            Some(&window),
            None::<&gtk::gio::Cancellable>,
            move |result| match result {
                Ok(file) => match file
                    .path()
                    .ok_or_else(|| "Choose a local archive path.".into())
                    .and_then(|path| archive::save_new_file(&path, &bytes))
                {
                    Ok(()) => status.set_text("Saved new private capture archive."),
                    Err(e) => status.set_text(&format!("Not saved: {e}")),
                },
                Err(e) if e.matches(gtk::DialogError::Dismissed) => {}
                Err(e) => status.set_text(&format!("Save dialog failed: {e}")),
            },
        );
    });
    window.set_child(Some(&panel));
    window.present();
    window
}
pub fn button(win: &gtk::ApplicationWindow, release: &Path) -> gtk::Button {
    let button = gtk::Button::with_label("Import / inspect official character JSON");
    button.set_halign(gtk::Align::Start);
    button.set_widget_name("character-capture-import");
    let win = win.downgrade();
    let release = release.to_owned();
    button.connect_clicked(move |button| {
        let Some(window) = win.upgrade() else {
            return;
        };
        let dialog = gtk::FileDialog::builder()
            .title("Open local character JSON or capture archive")
            .modal(true)
            .build();
        let button = button.clone();
        let window = window.downgrade();
        let release = release.clone();
        dialog.open(
            window.upgrade().as_ref(),
            None::<&gtk::gio::Cancellable>,
            move |result| {
                let file = match result {
                    Ok(file) => file,
                    Err(e) if e.matches(gtk::DialogError::Dismissed) => return,
                    Err(e) => {
                        button.set_label(&format!("Open failed: {e}"));
                        return;
                    }
                };
                let Some(path) = file.path() else {
                    button.set_label("Select a local JSON file");
                    return;
                };
                button.set_sensitive(false);
                button.set_label("Verifying local character evidence…");
                let (send, recv) = std::sync::mpsc::channel();
                std::thread::spawn(move || {
                    let _ = send.send(prepare(&path, &release).map_err(|e| e.to_string()));
                });
                gtk::glib::timeout_add_local(std::time::Duration::from_millis(100), move || {
                    match recv.try_recv() {
                        Ok(result) => {
                            button.set_sensitive(true);
                            button.set_label("Import / inspect official character JSON");
                            match result {
                                Ok(prepared) => {
                                    if let Some(window) = window.upgrade() {
                                        show(&window, prepared);
                                    }
                                }
                                Err(e) => {
                                    button.set_label(&format!("Import refused: {e}"));
                                }
                            }
                            gtk::glib::ControlFlow::Break
                        }
                        Err(std::sync::mpsc::TryRecvError::Empty) => {
                            gtk::glib::ControlFlow::Continue
                        }
                        Err(std::sync::mpsc::TryRecvError::Disconnected) => {
                            button.set_sensitive(true);
                            button.set_label("Import failed · retry");
                            gtk::glib::ControlFlow::Break
                        }
                    }
                });
            },
        );
    });
    button
}

#[cfg(test)]
mod tests {
    use super::*;

    fn text_in(widget: &gtk::Widget) -> String {
        let own = widget
            .downcast_ref::<gtk::Label>()
            .map(|l| l.text().to_string())
            .unwrap_or_default();
        let mut result = own;
        let mut child = widget.first_child();
        while let Some(w) = child {
            result.push_str(&text_in(&w));
            result.push('\n');
            child = w.next_sibling();
        }
        result
    }

    fn notebook_in(widget: &gtk::Widget) -> Option<gtk::Notebook> {
        if let Ok(n) = widget.clone().downcast::<gtk::Notebook>() {
            return Some(n);
        }
        let mut child = widget.first_child();
        while let Some(w) = child {
            if let Some(n) = notebook_in(&w) {
                return Some(n);
            }
            child = w.next_sibling();
        }
        None
    }

    #[test]
    #[ignore = "requires isolated native Wayland and verified catalog"]
    fn native_character_capture_preserves_weapon_sets_and_archive() {
        gtk::init().unwrap();
        let app = gtk::Application::builder()
            .application_id("io.github.demonmagus.CharacterCaptureQA")
            .flags(gtk::gio::ApplicationFlags::NON_UNIQUE)
            .build();
        app.register(None::<&gtk::gio::Cancellable>).unwrap();
        let parent = gtk::ApplicationWindow::builder().application(&app).build();
        let release = std::env::var_os("EXILE_QA_SOURCE_RELEASE")
            .map(std::path::PathBuf::from)
            .unwrap_or_else(catalog::default_release);
        let root =
            std::env::temp_dir().join(format!("eloom-character-view-{}", std::process::id()));
        std::fs::create_dir(&root).unwrap();
        let source = root.join("source.json");
        std::fs::write(
            &source,
            include_bytes!("../../imports/tests/fixtures/ggg-character-synthetic.json"),
        )
        .unwrap();
        let prepared = prepare(&source, &release).unwrap();
        let output = root.join("gear.capture.json");
        archive::save_new_file(&output, &prepared.archive).unwrap();
        assert!(archive::save_new_file(&output, &prepared.archive).is_err());
        let reopened = prepare(&output, &release).unwrap();
        assert_eq!(reopened.archive, prepared.archive);
        let window = show(&parent, reopened);
        let notebook = notebook_in(&window.clone().upcast()).unwrap();
        assert_eq!(notebook.n_pages(), 3);
        let text = |page| text_in(&notebook.nth_page(Some(page)).unwrap());
        assert!(text(0).contains("QA Bone Wand") && !text(0).contains("QA alternate wand"));
        assert!(text(1).contains("QA alternate wand") && !text(1).contains("QA Bone Wand"));
        assert!(text(0).contains("Bones of Ullr") && text(1).contains("Bones of Ullr"));
        assert!(text(2).contains("QA Life Flask") && !text(2).contains("QA Bone Wand"));
        assert!(text_in(&window.clone().upcast()).contains("not authenticated by GGG"));
        window.close();
        parent.close();
        std::fs::remove_dir_all(root).unwrap();
    }
}
