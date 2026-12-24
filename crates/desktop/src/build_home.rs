use crate::{content, heading, label, scrolled, vertical};
use builds::{Build, CLASSES_BY_NAME, Store};
use gtk::prelude::*;
use gtk4 as gtk;
use std::cell::RefCell;
use std::path::Path;
use std::rc::Rc;

type Change = Rc<dyn Fn(Build, bool)>;
type Refresh = Rc<dyn Fn()>;
fn styled(text: &str, class: &str) -> gtk::Label {
    let l = label(text);
    l.add_css_class(class);
    l
}
fn button(text: &str, callback: impl Fn() + 'static) -> gtk::Button {
    let b = gtk::Button::with_label(text);
    b.connect_clicked(move |_| callback());
    b
}
fn action(status: &gtk::Label, f: impl FnOnce() -> Result<(), Box<dyn std::error::Error>>) {
    if let Err(e) = f() {
        status.set_text(&e.to_string());
    }
}
fn choose_file(title: &str, suffix: &str) -> gtk::FileDialog {
    let filter = gtk::FileFilter::new();
    filter.set_name(Some(title));
    filter.add_suffix(suffix);
    let list = gtk::gio::ListStore::new::<gtk::FileFilter>();
    list.append(&filter);
    let dialog = gtk::FileDialog::builder()
        .filters(&list)
        .modal(true)
        .build();
    dialog.set_default_filter(Some(&filter));
    dialog
}
fn backup_import(
    win: &gtk::ApplicationWindow,
    release: &Path,
    s: Rc<Store>,
    status: gtk::Label,
    refresh: Refresh,
) {
    let d = choose_file("Native build backup (*.json)", "json");
    d.set_title("Import a native build backup");
    let release = release.to_owned();
    d.open(
        Some(win),
        None::<&gtk::gio::Cancellable>,
        move |result| match result {
            Ok(f) => action(&status, || {
                let p = f
                    .path()
                    .ok_or("Select a local file; remote URI backups aren't opened.")?;
                let b = s.import_backup_at(&builds::read_backup_file(&p)?, &release)?;
                refresh();
                status.set_text(&format!("Imported {} as a separate build.", b.name));
                Ok(())
            }),
            Err(e) if e.matches(gtk::DialogError::Dismissed) => {}
            Err(e) => status.set_text(&format!("Could not open backup picker: {e}")),
        },
    );
}
fn report_reference_import(
    result: builds::ReferenceImport,
    status: &gtk::Label,
    refresh: &Refresh,
) {
    match result {
        builds::ReferenceImport::Created(build) => {
            refresh();
            status.set_text(&format!(
                "Imported {} as a reference. You can edit its local Passive Tree without changing the source. Your active build is unchanged.",
                build.name
            ));
        }
        builds::ReferenceImport::AlreadyImported { name, archived } => {
            let location = if archived { " (archived)" } else { "" };
            status.set_text(&format!(
                "These exact bytes were already imported as {name}{location}. No new reference was created."
            ));
        }
    }
}

fn reference_import(
    win: &gtk::ApplicationWindow,
    release: &Path,
    s: Rc<Store>,
    status: gtk::Label,
    refresh: Refresh,
) {
    let d = choose_file("Published guide (*.build)", "build");
    d.set_title("Import a local GGG guide export");
    let release = release.to_owned();
    d.open(
        Some(win),
        None::<&gtk::gio::Cancellable>,
        move |result| match result {
            Ok(f) => action(&status, || {
                let path = f.path().ok_or("Select a local .build file.")?;
                let result = crate::import_reference::import(&release, &path, &s)?;
                report_reference_import(result, &status, &refresh);
                Ok(())
            }),
            Err(e) if e.matches(gtk::DialogError::Dismissed) => {}
            Err(e) => status.set_text(&format!("Could not open guide picker: {e}")),
        },
    );
}
fn pob_import(
    win: &gtk::ApplicationWindow,
    release: &Path,
    store: Rc<Store>,
    status: gtk::Label,
    refresh: Refresh,
) {
    let window = gtk::Window::builder()
        .title("Import a PoB 2 reference")
        .transient_for(win)
        .modal(true)
        .default_width(630)
        .default_height(420)
        .build();
    window.add_css_class("planner-app");
    let body = content();
    body.append(&heading("Import from Path of Building 2"));
    body.append(&label("Open a local PoB 2 file, paste an export code, or paste a public Maxroll or pob.codes PoB 2 share link and choose Fetch share link. Imports are references only and do not equip anything."));
    let editor = gtk::TextView::builder()
        .monospace(true)
        .wrap_mode(gtk::WrapMode::Char)
        .accepts_tab(false)
        .build();
    editor.update_property(&[gtk::accessible::Property::Label(
        "PoB 2 export code or public share link",
    )]);
    let input = scrolled(&editor);
    // This text view wraps even very long export-code tokens.
    input.set_policy(gtk::PolicyType::Never, gtk::PolicyType::Automatic);
    input.set_min_content_height(120);
    body.append(&input);
    let note = styled("", "build-error");
    body.append(&note);
    let actions = gtk::Box::new(gtk::Orientation::Horizontal, 7);
    let file = gtk::Button::with_label("Open XML / code file");
    let paste = gtk::Button::with_label("Import pasted code");
    paste.add_css_class("suggested-action");
    let share = gtk::Button::with_label("Fetch share link");
    let cancel = gtk::Button::with_label("Cancel");
    for w in [&file, &paste, &share, &cancel] {
        actions.append(w);
    }
    body.append(&actions);
    window.set_child(Some(&body));
    type AcceptPob =
        dyn Fn(Vec<u8>, String, Option<imports::ShareOrigin>, Option<std::path::PathBuf>);
    let accept: Rc<AcceptPob> = {
        let w = window.downgrade();
        let release = release.to_owned();
        let note = note.clone();
        Rc::new(move |bytes, name, origin, source_file| {
            // A plain paste has neither a share origin nor a source file and
            // goes through the byte-import wrapper; anything else carries its
            // provenance explicitly.
            let result = if origin.is_none() && source_file.is_none() {
                crate::import_reference::import_pob(&release, &bytes, &name, &store)
            } else {
                crate::import_reference::import_pob_reference(
                    &release,
                    &bytes,
                    &name,
                    &store,
                    origin,
                    source_file.as_deref(),
                )
            };
            match result {
                Ok(result) => {
                    report_reference_import(result, &status, &refresh);
                    if let Some(w) = w.upgrade() {
                        w.close();
                    }
                }
                Err(e) => note.set_text(&e.to_string()),
            }
        })
    };
    {
        let w = window.downgrade();
        cancel.connect_clicked(move |_| {
            if let Some(w) = w.upgrade() {
                w.close();
            }
        });
    }
    {
        let w = window.downgrade();
        let c = gtk::EventControllerKey::new();
        c.connect_key_pressed(move |_, key, _, _| {
            if key == gtk::gdk::Key::Escape {
                if let Some(w) = w.upgrade() {
                    w.close();
                }
                return gtk::glib::Propagation::Stop;
            }
            gtk::glib::Propagation::Proceed
        });
        window.add_controller(c);
    }
    {
        let accept = accept.clone();
        let editor = editor.clone();
        paste.connect_clicked(move |_| {
            let b = editor.buffer();
            let text = b.text(&b.start_iter(), &b.end_iter(), true);
            accept(
                text.as_bytes().to_vec(),
                "PoB 2 reference".into(),
                None,
                None,
            );
        });
    }
    {
        let w = window.downgrade();
        let accept = accept.clone();
        let note = note.clone();
        let actions = [file.downgrade(), paste.downgrade(), share.downgrade()];
        share.connect_clicked(move |_| {
            let b = editor.buffer();
            let text = b.text(&b.start_iter(), &b.end_iter(), true);
            let target = match imports::ShareOrigin::parse(&text) {
                Ok(target) => target,
                Err(e) => {
                    note.set_text(&e.to_string());
                    return;
                }
            };
            for button in actions.iter().filter_map(|button| button.upgrade()) {
                button.set_sensitive(false);
            }
            note.set_text("Fetching the public PoB 2 share code…");
            let (send, receive) = std::sync::mpsc::sync_channel(1);
            let target_to_fetch = target.clone();
            if std::thread::Builder::new()
                .name("pob-share-fetch".into())
                .spawn(move || {
                    let _ = send.send(target_to_fetch.fetch());
                })
                .is_err()
            {
                for button in actions.iter().filter_map(|button| button.upgrade()) {
                    button.set_sensitive(true);
                }
                note.set_text("Could not start the share download.");
                return;
            }
            let (w, note, accept, actions) =
                (w.clone(), note.clone(), accept.clone(), actions.clone());
            let name = target.reference_name().to_owned();
            gtk::glib::timeout_add_local(std::time::Duration::from_millis(100), move || {
                if w.upgrade().is_none_or(|window| !window.is_visible()) {
                    return gtk::glib::ControlFlow::Break;
                }
                let result = match receive.try_recv() {
                    Ok(result) => result.map_err(|e| e.to_string()),
                    Err(std::sync::mpsc::TryRecvError::Empty) => {
                        return gtk::glib::ControlFlow::Continue;
                    }
                    Err(std::sync::mpsc::TryRecvError::Disconnected) => {
                        Err("The Maxroll download did not finish.".to_string())
                    }
                };
                for button in actions.iter().filter_map(|button| button.upgrade()) {
                    button.set_sensitive(true);
                }
                match result {
                    Ok(bytes) => accept(bytes, name.clone(), Some(target.clone()), None),
                    Err(e) => note.set_text(&e),
                }
                gtk::glib::ControlFlow::Break
            });
        });
    }
    {
        let w = window.downgrade();
        file.connect_clicked(move |_| {
            let Some(w) = w.upgrade() else { return };
            let filter = gtk::FileFilter::new();
            filter.set_name(Some("PoB 2 XML or text export (*.xml, *.txt)"));
            filter.add_suffix("xml");
            filter.add_suffix("txt");
            let list = gtk::gio::ListStore::new::<gtk::FileFilter>();
            list.append(&filter);
            let d = gtk::FileDialog::builder()
                .title("Open a local PoB 2 export")
                .modal(true)
                .filters(&list)
                .build();
            d.set_default_filter(Some(&filter));
            let (note, accept) = (note.clone(), accept.clone());
            d.open(
                Some(&w),
                None::<&gtk::gio::Cancellable>,
                move |result| match result {
                    Ok(f) => match f
                        .path()
                        .ok_or_else(|| "Select a local file.".into())
                        .and_then(|p| crate::import_reference::read_pob_file(&p).map(|v| (p, v)))
                    {
                        Ok((p, data)) => {
                            let stem = p
                                .file_stem()
                                .and_then(|e| e.to_str())
                                .unwrap_or("PoB 2 reference")
                                .to_owned();
                            accept(data, stem, None, Some(p));
                        }
                        Err(e) => note.set_text(&e.to_string()),
                    },
                    Err(e) if e.matches(gtk::DialogError::Dismissed) => {}
                    Err(e) => note.set_text(&e.to_string()),
                },
            );
        });
    }
    window.present();
}
fn backup_export(win: &gtk::ApplicationWindow, s: Rc<Store>, build: &Build, status: gtk::Label) {
    let id = build.id;
    let d = choose_file("Native build backup (*.json)", "json");
    d.set_title("Export native build backup");
    let title = build
        .name
        .chars()
        .map(|c| if c.is_alphanumeric() { c } else { '-' })
        .collect::<String>();
    d.set_initial_name(Some(&format!("{title}.demon-build.json")));
    d.save(
        Some(win),
        None::<&gtk::gio::Cancellable>,
        move |result| match result {
            Ok(f) => action(&status, || {
                let p = f
                    .path()
                    .ok_or("Select a local file; remote URI backups aren't written.")?;
                builds::write_backup_file(&p, &s.export_backup(id)?)?;
                status.set_text("Build backup saved. Includes any route draft and registered socket worksheet.");
                Ok(())
            }),
            Err(e) if e.matches(gtk::DialogError::Dismissed) => {}
            Err(e) => status.set_text(&format!("Could not open backup picker: {e}")),
        },
    );
}

/// Export a build to the official GGG Build Planner `.build` format. The
/// slot mapping and node-id resolution are fail-closed (see build_export);
/// the status line reports every gap the export encountered.
fn ggg_export(
    win: &gtk::ApplicationWindow,
    s: Rc<Store>,
    build: &Build,
    release: &Path,
    status: gtk::Label,
) {
    let b = build.clone();
    let release = release.to_owned();
    let d = choose_file("GGG Build Planner build (*.build)", "build");
    d.set_title("Export GGG Build Planner build");
    let title = b
        .name
        .chars()
        .map(|c| if c.is_alphanumeric() { c } else { '-' })
        .collect::<String>();
    let preferred = std::env::var_os("HOME")
        .as_deref()
        .map(Path::new)
        .and_then(crate::build_export::steam_build_planner_directory);
    if let Some(folder) = preferred {
        d.set_initial_folder(Some(&gtk::gio::File::for_path(&folder)));
        let filename = crate::build_export::suggested_ggg_filename(&folder, &title);
        d.set_initial_name(filename.as_deref());
    } else {
        d.set_initial_name(Some(&format!("{title}.build")));
    }
    d.save(
        Some(win),
        None::<&gtk::gio::Cancellable>,
        move |result| match result {
            Ok(f) => action(&status, || {
                let p = f
                    .path()
                    .ok_or("Select a local file; remote URIs aren't written.")?;
                // HAL review item (1): export through the shared persisted
                // projection (Store::actual_read — workspace + saved route,
                // the same source the app/MCP planned views use), not
                // Build::model alone, which is empty for non-snapshot drafts.
                let read = s
                    .actual_read(b.id, &release)
                    .map_err(|e| e.to_string())?;
                let (model, exported, omitted) = crate::build_export::planned_export_model(&read, &release)?;
                let report = crate::build_export::write_ggg_build(&p, &release, &model)?;
                if read.build.is_reference() {
                    status.set_text(if model["_ggg_reference_route_overlay"] == true {
                        "GGG .build saved — original reference skills, support links, equipment hints and other source notes retained; the verified local passive route replaces only the original passive plan."
                    } else {
                        "GGG .build saved — original reference skills, support links, equipment hints, passive scopes and source notes retained."
                    });
                } else {
                    let gems = model["gems"].as_array().map_or(0, Vec::len);
                    status.set_text(&format!(
                        "GGG .build saved — equipment hints for weapon set {exported} exported, other set {omitted} omitted; both verified passive scopes retained; {gems} gems/skills; {} unsupported or malformed gem/link rows omitted; {} tree passives unresolved; {} equipment slots skipped (no verified official id){}. The official format does not preserve item rolls or ranks.",
                        report.skipped_links + report.malformed_gem_rows,
                        report.unresolved_passives.len() + report.malformed_tree_rows,
                        report.skipped_unmapped_slots,
                        if report.ascendancy_unverified { "; ascendancy omitted (unverified)" } else { "" },
                    ));
                }
                Ok(())
            }),
            Err(e) if e.matches(gtk::DialogError::Dismissed) => {}
            Err(e) => status.set_text(&format!("Could not open .build picker: {e}")),
        },
    );
}

fn sync_asc(drop: &gtk::DropDown, class: &str, selected: &str) {
    let labels = ["No ascendancy selected"]
        .into_iter()
        .chain(
            CLASSES_BY_NAME
                .get(class)
                .into_iter()
                .flatten()
                .map(String::as_str),
        )
        .collect::<Vec<_>>();
    let model = gtk::StringList::new(&labels);
    drop.set_model(Some(&model));
    drop.set_selected(labels.iter().position(|x| *x == selected).unwrap_or(0) as u32);
}
fn selected(d: &gtk::DropDown) -> String {
    d.selected_item()
        .and_downcast::<gtk::StringObject>()
        .map(|o| o.string().to_string())
        .unwrap_or_default()
}
#[derive(Clone, Copy)]
enum Edit {
    New,
    Copy,
    Rename,
}
fn dialog(
    win: &gtk::ApplicationWindow,
    release: &Path,
    s: Rc<Store>,
    old: Build,
    mode: Edit,
    on: Change,
    refresh: Refresh,
) {
    let title = match mode {
        Edit::New => "New build",
        Edit::Copy => "Duplicate build",
        Edit::Rename => "Rename build",
    };
    let d = gtk::Window::builder()
        .title(title)
        .transient_for(win)
        .modal(true)
        .default_width(430)
        .build();
    d.add_css_class("planner-app");
    let form = content();
    let name = gtk::Entry::builder()
        .placeholder_text("Build name")
        .max_length(60)
        .activates_default(true)
        .build();
    match mode {
        Edit::New => {}
        Edit::Copy => name.set_text(&format!(
            "{} copy",
            old.name.chars().take(55).collect::<String>()
        )),
        Edit::Rename => name.set_text(&old.name),
    }
    let names = CLASSES_BY_NAME
        .keys()
        .map(String::as_str)
        .collect::<Vec<_>>();
    let cls = gtk::DropDown::from_strings(&names);
    cls.set_selected(
        names
            .iter()
            .position(|n| *n == old.class.as_str())
            .unwrap_or(0) as u32,
    );
    let asc = gtk::DropDown::from_strings(&[]);
    sync_asc(
        &asc,
        &selected(&cls),
        if matches!(mode, Edit::New) {
            ""
        } else {
            &old.ascendancy
        },
    );
    {
        let asc = asc.clone();
        cls.connect_selected_notify(move |c| sync_asc(&asc, &selected(c), ""));
    }
    form.append(&label("Name"));
    form.append(&name);
    form.append(&label("Class"));
    form.append(&cls);
    form.append(&label("Ascendancy"));
    form.append(&asc);
    if !matches!(mode, Edit::New) {
        cls.set_sensitive(false);
        asc.set_sensitive(false);
    }
    let err = styled("", "build-error");
    form.append(&err);
    let actions = gtk::Box::new(gtk::Orientation::Horizontal, 8);
    let cancel = gtk::Button::with_label("Cancel");
    let save = gtk::Button::with_label("Save");
    save.add_css_class("suggested-action");
    actions.append(&cancel);
    actions.append(&save);
    form.append(&actions);
    d.set_child(Some(&form));
    d.set_default_widget(Some(&save));
    {
        let w = d.downgrade();
        cancel.connect_clicked(move |_| {
            if let Some(d) = w.upgrade() {
                d.close();
            }
        });
    }
    {
        let w = d.downgrade();
        let keys = gtk::EventControllerKey::new();
        keys.connect_key_pressed(move |_, key, _, _| {
            if key == gtk::gdk::Key::Escape {
                if let Some(d) = w.upgrade() {
                    d.close();
                }
                return gtk::glib::Propagation::Stop;
            }
            gtk::glib::Propagation::Proceed
        });
        d.add_controller(keys);
    }
    let n = name.clone();
    let w = d.downgrade();
    let release = release.to_owned();
    save.connect_clicked(move |_| {
        let result = (|| -> Result<(), Box<dyn std::error::Error>> {
            if matches!(mode, Edit::Rename) {
                s.rename(old.id, &n.text())?;
                if s.active()? == old.id
                    && let Some(b) = s.list()?.into_iter().find(|f| f.id == old.id)
                {
                    on(b, false);
                }
            } else {
                let ascendancy = if asc.selected() == 0 {
                    String::new()
                } else {
                    selected(&asc)
                };
                let b = if matches!(mode, Edit::Copy) {
                    s.duplicate_at(&old, &n.text(), &release)?
                } else {
                    s.create(&n.text(), &selected(&cls), &ascendancy, false)?
                };
                s.select(b.id)?;
                on(b, true);
            }
            Ok(())
        })();
        if let Err(e) = result {
            err.set_text(&e.to_string());
            return;
        }
        refresh();
        if let Some(d) = w.upgrade() {
            d.close();
        }
    });
    d.present();
    name.grab_focus();
    name.select_region(0, -1);
}
fn confirm_delete(
    win: &gtk::ApplicationWindow,
    store: Rc<Store>,
    build: Build,
    status: gtk::Label,
    on: Change,
    refresh: Refresh,
) {
    let dialog = gtk::Window::builder()
        .title("Delete build?")
        .transient_for(win)
        .modal(true)
        .default_width(460)
        .resizable(false)
        .build();
    dialog.add_css_class("planner-app");
    let body = content();
    body.append(&heading(&format!("Delete {}?", build.name)));
    body.append(&label(
        "This permanently removes the local build and its saved planner data. It cannot be undone. Export a backup first if you want to keep a copy.",
    ));
    if build.id == 0 {
        body.append(&label("You can restore a clean bundled example later. Local in-game gem edits are removed from this build. Export a backup first to keep them."));
    }
    if store.active().ok() == Some(build.id) {
        body.append(&styled(
            "Another available build will open. If none remain, the library stays empty.",
            "planner-note",
        ));
    }
    let error = styled("", "build-error");
    body.append(&error);
    let actions = gtk::Box::new(gtk::Orientation::Horizontal, 7);
    actions.set_halign(gtk::Align::End);
    let cancel = gtk::Button::with_label("Cancel");
    let confirm = gtk::Button::with_label("Delete permanently");
    confirm.add_css_class("destructive-action");
    actions.append(&cancel);
    actions.append(&confirm);
    body.append(&actions);
    dialog.set_child(Some(&body));
    dialog.set_default_widget(Some(&cancel));
    let dismiss = dialog.downgrade();
    cancel.connect_clicked(move |_| {
        if let Some(dialog) = dismiss.upgrade() {
            dialog.close();
        }
    });
    let dismiss = dialog.downgrade();
    let escape = gtk::EventControllerKey::new();
    escape.connect_key_pressed(move |_, key, _, _| {
        if key == gtk::gdk::Key::Escape {
            if let Some(dialog) = dismiss.upgrade() {
                dialog.close();
            }
            return gtk::glib::Propagation::Stop;
        }
        gtk::glib::Propagation::Proceed
    });
    dialog.add_controller(escape);
    let dismiss = dialog.downgrade();
    confirm.connect_clicked(move |confirm| match store.delete(build.id) {
        Ok(deleted) => {
            confirm.set_sensitive(false);
            if let Some(plan) = deleted.active_fallback {
                on(plan, false);
            }
            refresh();
            status.set_text(&format!("Deleted {}.", deleted.name));
            if let Some(dialog) = dismiss.upgrade() {
                dialog.close();
            }
        }
        Err(e) => error.set_text(&e.to_string()),
    });
    dialog.present();
    cancel.grab_focus();
}

#[cfg(test)]
pub fn page(
    win: &gtk::ApplicationWindow,
    release: &Path,
    store: Rc<Store>,
    persistent: bool,
    warning: &str,
    on: Change,
) -> gtk::ScrolledWindow {
    page_with_refresh(win, release, store, persistent, warning, on).0
}
pub(super) fn page_with_refresh(
    win: &gtk::ApplicationWindow,
    release: &Path,
    store: Rc<Store>,
    persistent: bool,
    warning: &str,
    on: Change,
) -> (gtk::ScrolledWindow, Refresh) {
    let b = content();
    let hero = vertical(7);
    hero.add_css_class("plan-hero");
    hero.append(&styled("LOCAL BUILD LIBRARY", "kicker"));
    hero.append(&heading("Builds"));
    hero.append(&styled(
        "Open, create, or import a build. Demon Magus is the bundled example.",
        "planner-note",
    ));
    b.append(&hero);
    let toolbar = gtk::Box::new(gtk::Orientation::Horizontal, 8);
    let search = gtk::SearchEntry::builder()
        .hexpand(true)
        .placeholder_text("Search build, class or ascendancy")
        .build();
    let classes = ["All classes"]
        .into_iter()
        .chain(CLASSES_BY_NAME.keys().map(String::as_str))
        .collect::<Vec<_>>();
    let filter = gtk::DropDown::from_strings(&classes);
    let show_archived = gtk::CheckButton::with_label("Show archived");
    toolbar.append(&search);
    toolbar.append(&filter);
    toolbar.append(&show_archived);
    b.append(&toolbar);
    let actions = gtk::Box::new(gtk::Orientation::Horizontal, 7);
    let new = gtk::Button::with_label("New build");
    new.add_css_class("suggested-action");
    let copy = gtk::Button::with_label("Copy Demon Magus");
    let restore = gtk::Button::with_label("Restore Demon Magus example");
    let proposals_btn = gtk::Button::with_label("Proposals");
    proposals_btn.set_widget_name("builds-proposals");
    actions.append(&new);
    actions.append(&copy);
    actions.append(&restore);
    actions.append(&proposals_btn);
    let import = gtk::Button::with_label("Import backup");
    import.set_sensitive(persistent);
    actions.append(&import);
    let reference = gtk::Button::with_label("Import .build reference");
    reference.set_sensitive(persistent);
    actions.append(&reference);
    let pob = gtk::Button::with_label("Import PoB 2");
    pob.set_sensitive(persistent);
    actions.append(&pob);

    b.append(&actions);
    let compare = crate::build_diff::button(win, release, store.clone());
    compare.set_halign(gtk::Align::Start);
    b.append(&compare);
    b.append(&crate::character_capture_view::button(win, release));
    new.set_sensitive(persistent);
    copy.set_sensitive(persistent);
    restore.set_sensitive(persistent);
    proposals_btn.set_sensitive(persistent);
    let status = styled(
        warning,
        if persistent {
            "planner-note"
        } else {
            "build-error"
        },
    );
    b.append(&status);
    let rows = vertical(8);
    b.append(&rows);
    let hook = Rc::new(RefCell::new(None::<std::rc::Weak<dyn Fn()>>));
    let refresh: Refresh = {
        let rows = rows.downgrade();
        let copy = copy.downgrade();
        let restore = restore.downgrade();
        let search = search.downgrade();
        let filter = filter.downgrade();
        let show_archived = show_archived.downgrade();
        let status = status.downgrade();
        let win = win.downgrade();
        let store = store.clone();
        let on = on.clone();
        let hook = hook.clone();
        let release = release.to_owned();
        Rc::new(move || {
            let (
                Some(rows),
                Some(search),
                Some(filter),
                Some(show_archived),
                Some(status),
                Some(win),
            ) = (
                rows.upgrade(),
                search.upgrade(),
                filter.upgrade(),
                show_archived.upgrade(),
                status.upgrade(),
                win.upgrade(),
            )
            else {
                return;
            };
            while let Some(c) = rows.first_child() {
                rows.remove(&c);
            }
            let needle = search.text().to_lowercase();
            let class = selected(&filter);
            let active = store.active().unwrap_or(0);
            let f = match store.list() {
                Ok(v) => v,
                Err(e) => {
                    status.set_text(&e.to_string());
                    return;
                }
            };
            if let Some(copy) = copy.upgrade() {
                copy.set_visible(f.iter().any(|b| b.id == 0));
            }
            if let Some(restore) = restore.upgrade() {
                restore.set_visible(!f.iter().any(|b| b.id == 0));
            }
            let mut last = String::new();
            let mut shown = 0;
            for x in f {
                if (!show_archived.is_active() && x.archived)
                    || (filter.selected() != 0 && class != x.class)
                    || !format!("{} {} {}", x.name, x.class, x.ascendancy)
                        .to_lowercase()
                        .contains(&needle)
                {
                    continue;
                }
                if last != x.class {
                    rows.append(&styled(&x.class, "title-2"));
                    last = x.class.clone();
                }
                shown += 1;
                let card = vertical(6);
                card.set_widget_name(&format!("build-record-{}", x.id));
                card.add_css_class("plan-card");
                if x.id == active {
                    card.add_css_class("active-build");
                }
                card.append(&styled(&x.name, "title-2"));
                let kind = if x.id == 0 && persistent {
                    "Demon Magus plan · editable gems and passives"
                } else if x.id == 0 {
                    "Bundled plan · read-only"
                } else if x.is_reference() {
                    "Imported guide · editable passive plan"
                } else if x.snapshot {
                    "Demon Magus copy · editable passives"
                } else {
                    "Local build · editable"
                };
                let mut tags = vec![kind];
                if !x.ascendancy.is_empty() {
                    tags.insert(0, &x.ascendancy);
                }
                if x.id == active {
                    tags.push("Active");
                }
                if x.archived {
                    tags.push("Archived");
                }
                card.append(&styled(&tags.join(" · "), "planner-note"));
                let line = gtk::Box::new(gtk::Orientation::Horizontal, 6);
                let rise = hook.borrow().as_ref().and_then(|w| w.upgrade());
                if !x.archived {
                    let (s, on, status, br, rise) = (
                        store.clone(),
                        on.clone(),
                        status.clone(),
                        x.clone(),
                        rise.clone(),
                    );
                    let open = button(
                        if x.id == active {
                            "Open active build"
                        } else {
                            "Open build"
                        },
                        move || {
                            action(&status, || {
                                s.select(br.id)?;
                                on(br.clone(), true);
                                if let Some(r) = &rise {
                                    r();
                                }
                                Ok(())
                            })
                        },
                    );
                    line.append(&open);
                }
                if persistent && let Some(rise) = rise {
                    if !x.archived {
                        let (s, on, rise, br, w) = (
                            store.clone(),
                            on.clone(),
                            rise.clone(),
                            x.clone(),
                            win.downgrade(),
                        );
                        let release = release.clone();
                        line.append(&button("Duplicate", move || {
                            if let Some(w) = w.upgrade() {
                                dialog(
                                    &w,
                                    &release,
                                    s.clone(),
                                    br.clone(),
                                    Edit::Copy,
                                    on.clone(),
                                    rise.clone(),
                                );
                            }
                        }));
                    }
                    {
                        let (s, br, w, status) =
                            (store.clone(), x.clone(), win.downgrade(), status.clone());
                        line.append(&button("Export backup", move || {
                            if let Some(w) = w.upgrade() {
                                backup_export(&w, s.clone(), &br, status.clone());
                            }
                        }));
                    }
                    {
                        let (s, br, w, status, rel) = (
                            store.clone(),
                            x.clone(),
                            win.downgrade(),
                            status.clone(),
                            release.clone(),
                        );
                        line.append(&button("Export .build", move || {
                            if let Some(w) = w.upgrade() {
                                ggg_export(&w, s.clone(), &br, &rel, status.clone());
                            }
                        }));
                    }
                    let (s, delete_on, delete_refresh, br, w, delete_status) = (
                        store.clone(),
                        on.clone(),
                        rise.clone(),
                        x.clone(),
                        win.downgrade(),
                        status.clone(),
                    );
                    line.append(&button("Delete…", move || {
                        if let Some(w) = w.upgrade() {
                            confirm_delete(
                                &w,
                                s.clone(),
                                br.clone(),
                                delete_status.clone(),
                                delete_on.clone(),
                                delete_refresh.clone(),
                            );
                        }
                    }));
                    if x.id != 0 {
                        let (s, rename_on, rename_refresh, br, w) = (
                            store.clone(),
                            on.clone(),
                            rise.clone(),
                            x.clone(),
                            win.downgrade(),
                        );
                        let release = release.clone();
                        line.append(&button("Rename", move || {
                            if let Some(w) = w.upgrade() {
                                dialog(
                                    &w,
                                    &release,
                                    s.clone(),
                                    br.clone(),
                                    Edit::Rename,
                                    rename_on.clone(),
                                    rename_refresh.clone(),
                                );
                            }
                        }));
                        let (s, on, status, br) =
                            (store.clone(), on.clone(), status.clone(), x.clone());
                        line.append(&button(
                            if x.archived { "Restore" } else { "Archive" },
                            move || {
                                action(&status, || {
                                    s.archive(br.id, !br.archived)?;
                                    if !br.archived && br.id == active {
                                        on(s.active_build()?, false);
                                    }
                                    rise();
                                    Ok(())
                                })
                            },
                        ));
                    }
                }
                card.append(&line);
                rows.append(&card);
            }
            if shown == 0 {
                rows.append(&styled(
                    if active < 0 {
                        "No active build. Create or import a build, or restore the example."
                    } else {
                        "No builds match your filters."
                    },
                    "planner-note",
                ));
            }
        })
    };
    *hook.borrow_mut() = Some(Rc::downgrade(&refresh));
    let (proposals_section, refresh_proposals) =
        proposals_section_with_refresh(release, &store, &status, &refresh);
    b.append(&proposals_section);
    let pbox = proposals_section.clone();
    proposals_btn.connect_clicked(move |btn| {
        let show = !pbox.is_visible();
        pbox.set_visible(show);
        btn.set_label(if show { "Hide proposals" } else { "Proposals" });
    });
    {
        let w = win.downgrade();
        let s = store.clone();
        let r = refresh.clone();
        let status = status.clone();
        let release = release.to_owned();
        import.connect_clicked(move |_| {
            if let Some(w) = w.upgrade() {
                backup_import(&w, &release, s.clone(), status.clone(), r.clone());
            }
        });
    }
    {
        let w = win.downgrade();
        let s = store.clone();
        let r = refresh.clone();
        let status = status.clone();
        let release = release.to_owned();
        reference.connect_clicked(move |_| {
            if let Some(w) = w.upgrade() {
                reference_import(&w, &release, s.clone(), status.clone(), r.clone());
            }
        });
    }
    {
        let (w, s, r, n, p) = (
            win.downgrade(),
            store.clone(),
            refresh.clone(),
            status.clone(),
            release.to_owned(),
        );
        pob.connect_clicked(move |_| {
            if let Some(w) = w.upgrade() {
                pob_import(&w, &p, s.clone(), n.clone(), r.clone());
            }
        });
    }
    {
        let (s, r, o, status) = (store.clone(), refresh.clone(), on.clone(), status.clone());
        restore.connect_clicked(move |_| {
            action(&status, || {
                o(s.restore_example()?, true);
                r();
                Ok(())
            })
        });
    }
    for (widget, mode) in [(new, Edit::New), (copy, Edit::Copy)] {
        let (win, s, r, o) = (win.downgrade(), store.clone(), refresh.clone(), on.clone());
        let release = release.to_owned();
        widget.connect_clicked(move |_| {
            if let Some(w) = win.upgrade() {
                dialog(
                    &w,
                    &release,
                    s.clone(),
                    Build::original(),
                    mode,
                    o.clone(),
                    r.clone(),
                );
            }
        });
    }
    {
        let r = refresh.clone();
        search.connect_search_changed(move |_| r());
    }
    {
        let r = refresh.clone();
        filter.connect_selected_notify(move |_| r());
    }
    {
        let r = refresh.clone();
        show_archived.connect_toggled(move |_| r());
    }
    refresh();
    let result = scrolled(&b);
    let refresh_live: Refresh = {
        let refresh = refresh.clone();
        let proposals = proposals_section.downgrade();
        Rc::new(move || {
            refresh();
            if proposals.upgrade().is_some_and(|p| p.is_mapped()) {
                refresh_proposals();
            }
        })
    };
    {
        let refresh = refresh_live.clone();
        result.connect_map(move |_| refresh());
    }
    (result, refresh_live)
}

/// The owner-approval queue for agent proposals (INTEGRATIONS.md §D).
/// Pending proposals render inline — no popup; Approve applies a proposal
/// through the owned, revision-checked store paths, Reject records the
/// decision. Nothing here mutates a build without this explicit owner act.
#[cfg(test)]
fn proposals_section(
    release: &Path,
    store: &Rc<Store>,
    status: &gtk::Label,
    refresh: &Refresh,
) -> gtk::Box {
    proposals_section_with_refresh(release, store, status, refresh).0
}
fn proposals_section_with_refresh(
    release: &Path,
    store: &Rc<Store>,
    status: &gtk::Label,
    refresh: &Refresh,
) -> (gtk::Box, Refresh) {
    let section = vertical(8);
    section.set_widget_name("proposals-section");
    section.set_visible(false);
    section.append(&styled("AGENT PROPOSALS", "kicker"));
    section.append(&styled(
        "Agents submit build and loot-filter changes over MCP. Approve applies them; Reject records the decision. Nothing changes without your approval here.",
        "planner-note",
    ));
    let list = vertical(6);
    list.set_widget_name("proposals-list");
    section.append(&list);
    let again = gtk::Button::with_label("Refresh");
    again.set_widget_name("proposals-refresh");
    section.append(&again);
    let hook = Rc::new(RefCell::new(None::<std::rc::Weak<dyn Fn()>>));
    let rebuild: Rc<dyn Fn()> = {
        let (list, status) = (list.downgrade(), status.downgrade());
        let (store, refresh, release, hook) = (
            store.clone(),
            refresh.clone(),
            release.to_owned(),
            hook.clone(),
        );
        Rc::new(move || {
            let (Some(list), Some(status)) = (list.upgrade(), status.upgrade()) else {
                return;
            };
            while let Some(c) = list.first_child() {
                list.remove(&c);
            }
            let Some(db) = builds::path() else {
                list.append(&styled(
                    "The proposal inbox needs the file-backed build store.",
                    "build-error",
                ));
                return;
            };
            let dir = builds::proposals::inbox_dir(&db);
            let (all, skipped) = match builds::proposals::list(&dir, None) {
                Ok(v) => v,
                Err(e) => {
                    list.append(&styled(
                        &format!("The proposal inbox could not be read: {e}"),
                        "build-error",
                    ));
                    return;
                }
            };
            for name in skipped {
                list.append(&styled(
                    &format!("Skipped an unreadable proposal file ({name})."),
                    "planner-note",
                ));
            }
            let pending: Vec<_> = all
                .iter()
                .filter(|d| d["status"].as_str() == Some("pending"))
                .cloned()
                .collect();
            let recent: Vec<_> = all
                .iter()
                .filter(|d| d["status"].as_str() != Some("pending"))
                .rev()
                .take(5)
                .cloned()
                .collect();
            if pending.is_empty() {
                list.append(&styled("No pending proposals.", "planner-note"));
            }
            for doc in pending {
                list.append(&proposal_card(
                    &doc, &db, &release, &store, &status, &refresh, &hook,
                ));
            }
            // Recent decisions stay visible so auto-approved or rejected
            // agent work is never silent.
            if !recent.is_empty() {
                list.append(&styled("RECENT DECISIONS", "kicker"));
                for doc in recent {
                    let detail = doc["applied"]["build_name"]
                        .as_str()
                        .or(doc["decision_note"].as_str())
                        .unwrap_or("");
                    let line = format!(
                        "{} · {}{}",
                        doc["id"].as_str().unwrap_or("?"),
                        doc["status"].as_str().unwrap_or("?"),
                        if detail.is_empty() {
                            String::new()
                        } else {
                            format!(" · {detail}")
                        },
                    );
                    list.append(&styled(&line, "planner-note"));
                }
            }
        })
    };
    *hook.borrow_mut() = Some(Rc::downgrade(&rebuild));
    again.connect_clicked({
        let r = rebuild.clone();
        move |_| r()
    });
    rebuild();
    // Pending proposals are written to the inbox (not the SQLite store).
    // Poll its directory timestamp only while the queue is visible. Atomic
    // rename of a submitted/decided proposal updates this timestamp.
    let weak = section.downgrade();
    let guarded = Rc::downgrade(&rebuild);
    let mut previous = None;
    if let Some(db) = builds::path() {
        let dir = builds::proposals::inbox_dir(&db);
        gtk::glib::timeout_add_local(std::time::Duration::from_millis(250), move || {
            let (Some(section), Some(rebuild)) = (weak.upgrade(), guarded.upgrade()) else {
                return gtk::glib::ControlFlow::Break;
            };
            if !section.is_mapped() {
                previous = None;
                return gtk::glib::ControlFlow::Continue;
            }
            let current = std::fs::metadata(&dir).and_then(|m| m.modified()).ok();
            if previous != Some(current) {
                previous = Some(current);
                rebuild();
            }
            gtk::glib::ControlFlow::Continue
        });
    }
    (section, rebuild)
}

/// The queue's rebuild hook, shared with the page-level refresh pattern.
type ProposalHook = Rc<RefCell<Option<std::rc::Weak<dyn Fn()>>>>;

fn proposal_card(
    doc: &serde_json::Value,
    db: &Path,
    release: &Path,
    store: &Rc<Store>,
    status: &gtk::Label,
    refresh: &Refresh,
    hook: &ProposalHook,
) -> gtk::Box {
    let card = vertical(5);
    card.add_css_class("plan-hero");
    let id = doc["id"].as_str().unwrap_or_default();
    let title = if doc["kind"].as_str() == Some("new_build") {
        format!(
            "New build: {} · {} / {}",
            doc["build"]["name"].as_str().unwrap_or("?"),
            doc["build"]["class"].as_str().unwrap_or("?"),
            doc["build"]["ascendancy"]
                .as_str()
                .filter(|s| !s.is_empty())
                .unwrap_or("no ascendancy yet"),
        )
    } else if doc["kind"].as_str() == Some("filter") {
        format!(
            "Filter proposal · {}",
            doc["target"].as_str().unwrap_or("?")
        )
    } else {
        format!("Edit build #{}", doc["build_id"].as_i64().unwrap_or(-1))
    };
    card.append(&heading(&title));
    if doc["kind"].as_str() == Some("filter") {
        card.append(&styled(
            &format!("Target: {}", doc["target"].as_str().unwrap_or("?")),
            "planner-note",
        ));
        if let Some(w) = doc["warnings"].as_array() {
            for msg in w.iter().filter_map(serde_json::Value::as_str) {
                card.append(&styled(&format!("Warning: {msg}"), "planner-note"));
            }
        }
        let text = doc["text"].as_str().unwrap_or("");
        let review = gtk::Expander::new(Some(&format!(
            "Review complete replacement · {} bytes",
            text.len()
        )));
        let source = gtk::TextView::builder()
            .editable(false)
            .monospace(true)
            .build();
        source.buffer().set_text(text);
        let scroll = gtk::ScrolledWindow::builder()
            .min_content_height(220)
            .child(&source)
            .build();
        review.set_child(Some(&scroll));
        card.append(&review);
        if let Some(n) = doc["agent_note"].as_str().filter(|s| !s.is_empty()) {
            card.append(&styled(&format!("Agent note: {n}"), "planner-note"));
        }
    }
    card.append(&styled(
        &format!(
            "{} · {} · {} · {}",
            id,
            doc["client"].as_str().unwrap_or("?"),
            doc["created_at"].as_str().unwrap_or("?"),
            doc["ops"].as_array().map(|a| a.len()).unwrap_or(0),
        ),
        "planner-note",
    ));
    for op in doc["ops"].as_array().into_iter().flatten() {
        let line = match op["op"].as_str().unwrap_or_default() {
            "equip" => format!(
                "Equip {} in {} ({}, set {})",
                op["item_id"].as_str().unwrap_or("?"),
                op["slot"].as_str().unwrap_or("?"),
                op["source"].as_str().unwrap_or("planned"),
                op["weapon_set"].as_u64().unwrap_or(1)
            ),
            "allocate_passive" => {
                format!("Allocate passive {}", op["node_id"].as_str().unwrap_or("?"))
            }
            "set_level" => format!("Set level {}", op["level"].as_u64().unwrap_or(0)),
            "set_budget" => format!("Set planning budget {}", op["points"].as_u64().unwrap_or(0)),
            "clear_equipment" => match op.get("slot").and_then(|s| s.as_str()) {
                Some(slot) => format!("Clear slot {slot}"),
                None => "Clear all equipment".to_owned(),
            },
            "import_native_backup" => format!(
                "Import native backup: {} ({}/{})",
                op["backup"]["profile"]["name"].as_str().unwrap_or("?"),
                op["backup"]["profile"]["class"].as_str().unwrap_or("?"),
                op["backup"]["profile"]["ascendancy"]
                    .as_str()
                    .unwrap_or("?")
            ),
            _ if doc["kind"] == "filter" => op.to_string(),
            _ => op.to_string(),
        };
        card.append(&styled(&format!("· {line}"), "planner-note"));
    }
    for warning in doc["validation"]["warnings"]
        .as_array()
        .into_iter()
        .flatten()
    {
        card.append(&styled(
            &format!("Note: {}", warning.as_str().unwrap_or("?")),
            "planner-note",
        ));
    }
    if let Some(note) = doc["note"].as_str() {
        card.append(&styled(&format!("Agent note: {note}"), "planner-note"));
    }
    let row = gtk::Box::new(gtk::Orientation::Horizontal, 6);
    let approve = gtk::Button::with_label("Approve");
    approve.add_css_class("suggested-action");
    approve.set_widget_name("proposals-approve");
    let reject = gtk::Button::with_label("Reject");
    reject.set_widget_name("proposals-reject");
    row.append(&approve);
    row.append(&reject);
    card.append(&row);
    approve.connect_clicked({
        let (db, release, store, status, refresh, hook, id) = (
            db.to_path_buf(),
            release.to_path_buf(),
            store.clone(),
            status.clone(),
            refresh.clone(),
            hook.clone(),
            id.to_owned(),
        );
        move |_| {
            let dir = builds::proposals::inbox_dir(&db);
            // The kind comes from the stored document, so the handler never
            // guesses what it is approving.
            let kind = builds::filter_proposals::get(&dir, &id)
                .ok()
                .flatten()
                .and_then(|d| d["kind"].as_str().map(str::to_owned))
                .unwrap_or_default();
            let result = if kind == "filter" {
                builds::filter_proposals::decide_filter(&dir, &id, true, None)
                    .and_then(|_| builds::filter_proposals::apply_filter(&store, &dir, &id))
            } else {
                builds::proposals::decide(&dir, &id, true, None)
                    .and_then(|_| builds::proposals::apply(&store, &db, &release, &id))
                    .map_err(|e| e.to_string())
            };
            match result {
                Ok(summary) => {
                    if kind == "filter" {
                        status.set_text(&format!(
                            "Approved proposal {id}: filter {} updated.",
                            summary["target"].as_str().unwrap_or("?")
                        ));
                    } else {
                        status.set_text(&format!(
                            "Approved proposal {id}: build {} updated.",
                            summary["build_name"].as_str().unwrap_or("?")
                        ));
                    }
                    refresh();
                }
                Err(e) => status.set_text(&format!("Proposal {id} was not applied: {e}")),
            }
            if let Some(r) = hook.borrow().as_ref().and_then(|w| w.upgrade()) {
                r();
            }
        }
    });
    reject.connect_clicked({
        let (db, status, hook, id) = (
            db.to_path_buf(),
            status.clone(),
            hook.clone(),
            id.to_owned(),
        );
        move |_| {
            let dir = builds::proposals::inbox_dir(&db);
            let kind = builds::filter_proposals::get(&dir, &id)
                .ok()
                .flatten()
                .and_then(|d| d["kind"].as_str().map(str::to_owned))
                .unwrap_or_default();
            let decision = if kind == "filter" {
                builds::filter_proposals::decide_filter(&dir, &id, false, None)
            } else {
                builds::proposals::decide(&dir, &id, false, None).map_err(|e| e.to_string())
            };
            match decision {
                Ok(_) => status.set_text(&format!("Rejected proposal {id}.")),
                Err(e) => status.set_text(&format!("Proposal {id} was not rejected: {e}")),
            }
            if let Some(r) = hook.borrow().as_ref().and_then(|w| w.upgrade()) {
                r();
            }
        }
    });
    card
}

#[cfg(test)]
mod tests {
    use super::*;

    fn find(w: &gtk::Widget, pred: impl Fn(&gtk::Widget) -> bool + Copy) -> Option<gtk::Widget> {
        if pred(w) {
            return Some(w.clone());
        }
        let mut child = w.first_child();
        while let Some(c) = child {
            if let Some(found) = find(&c, pred) {
                return Some(found);
            }
            child = c.next_sibling();
        }
        None
    }

    #[test]
    #[ignore = "requires an isolated native GTK display"]
    fn native_pob_duplicate_notice_keeps_active_workspace() {
        gtk::init().unwrap();
        let host = gtk::ApplicationWindow::builder()
            .title("Builds test")
            .build();
        let store = Rc::new(Store::memory().unwrap());
        let active = store.create("Current build", "Witch", "", false).unwrap();
        store.select(active.id).unwrap();
        let release = catalog::default_release();
        let status = gtk::Label::new(None);
        let refreshes = Rc::new(std::cell::Cell::new(0));
        let refresh: Refresh = {
            let count = refreshes.clone();
            Rc::new(move || count.set(count.get() + 1))
        };
        for expected in [
            "Imported PoB 2 reference",
            "These exact bytes were already imported",
        ] {
            pob_import(
                &host,
                &release,
                store.clone(),
                status.clone(),
                refresh.clone(),
            );
            let dialog = gtk::Window::list_toplevels()
                .into_iter()
                .filter_map(|w| w.downcast::<gtk::Window>().ok())
                .find(|w| {
                    w.is_visible() && w.title().as_deref() == Some("Import a PoB 2 reference")
                })
                .unwrap();
            let editor = find(dialog.upcast_ref(), |w| w.is::<gtk::TextView>())
                .unwrap()
                .downcast::<gtk::TextView>()
                .unwrap();
            editor
                .buffer()
                .set_text(r#"<PathOfBuilding2><Build className="Witch"/></PathOfBuilding2>"#);
            let submit = find(dialog.upcast_ref(), |w| {
                w.downcast_ref::<gtk::Button>()
                    .is_some_and(|b| b.label().as_deref() == Some("Import pasted code"))
            })
            .unwrap()
            .downcast::<gtk::Button>()
            .unwrap();
            submit.emit_clicked();
            assert!(status.text().contains(expected), "{}", status.text());
            assert!(!dialog.is_visible());
            assert_eq!(store.list().unwrap().len(), 3); // bundled, current, reference
            assert_eq!(store.active().unwrap(), active.id);
        }
        assert_eq!(refreshes.get(), 1);
    }
    #[test]
    #[ignore = "requires isolated GTK and an explicitly supplied public Maxroll PoB2 share URL"]
    fn native_maxroll_link_is_explicit_and_never_activates_or_equips() {
        gtk::init().unwrap();
        let host = gtk::ApplicationWindow::builder()
            .title("Maxroll QA")
            .build();
        crate::build_view::install_theme(&host);
        let store = Rc::new(Store::memory().unwrap());
        let build = store.create("Synthetic owner", "Witch", "", false).unwrap();
        store.select(build.id).unwrap();
        let initial = store.export_backup(build.id).unwrap();
        let release = catalog::default_release();
        let status = gtk::Label::new(None);
        let url = std::env::var("EXILE_MAXROLL_QA_URL").unwrap();
        let link = imports::maxroll::ShareLink::parse(&url).unwrap();
        let ctx = gtk::glib::MainContext::default();
        for duplicate in [false, true] {
            pob_import(
                &host,
                &release,
                store.clone(),
                status.clone(),
                Rc::new(|| {}),
            );
            let dialog = gtk::Window::list_toplevels()
                .into_iter()
                .filter_map(|w| w.downcast::<gtk::Window>().ok())
                .find(|w| {
                    w.is_visible() && w.title().as_deref() == Some("Import a PoB 2 reference")
                })
                .unwrap();
            let editor = find(dialog.upcast_ref(), |w| w.is::<gtk::TextView>())
                .and_downcast::<gtk::TextView>()
                .unwrap();
            let button = |label| {
                find(dialog.upcast_ref(), |w| {
                    w.downcast_ref::<gtk::Button>()
                        .is_some_and(|b| b.label().as_deref() == Some(label))
                })
                .and_downcast::<gtk::Button>()
                .unwrap()
            };
            editor.buffer().set_text(&url);
            button("Import pasted code").emit_clicked();
            assert!(dialog.is_visible());
            assert_eq!(store.list().unwrap().len(), if duplicate { 3 } else { 2 });
            button("Fetch share link").emit_clicked();
            assert!(!button("Fetch share link").is_sensitive());
            for _ in 0..300 {
                while ctx.iteration(false) {}
                if !dialog.is_visible() {
                    break;
                }
                std::thread::sleep(std::time::Duration::from_millis(50));
            }
            assert!(!dialog.is_visible(), "explicit fetch did not complete");
            let expected = if duplicate {
                "These exact bytes were already imported"
            } else {
                " as a reference."
            };
            assert!(status.text().contains(expected), "{}", status.text());
            assert_eq!(store.active().unwrap(), build.id);
            assert_eq!(store.export_backup(build.id).unwrap(), initial);
            let all = store.list().unwrap();
            assert_eq!(all.len(), 3); // bundled, editable owner, imported reference
            let reference = all.iter().find(|r| r.is_reference()).unwrap();
            let model = reference.model(calc::planned());
            assert_eq!(
                model["reference"]["source"],
                "Imported Maxroll public PoB 2 reference"
            );
            assert_eq!(model["reference"]["source_url"], link.url());
            assert_eq!(model["items"], serde_json::json!([]));
            assert_eq!(model["gems"], serde_json::json!([]));
            assert!(calc::evaluate(&model).is_err());
            assert!(
                store
                    .load_workspace(reference.id, &release)
                    .unwrap()
                    .is_none()
            );
        }
    }

    #[test]
    #[ignore = "requires an isolated native GTK display"]
    fn native_build_deletion_requires_confirmation_and_preserves_selection() {
        fn within(win: &gtk::ApplicationWindow, id: i64) -> Option<gtk::Widget> {
            find(win.upcast_ref(), |w| {
                w.widget_name().as_str() == format!("build-record-{id}")
            })
        }
        fn named_button(w: &gtk::Widget, label: &'static str) -> Option<gtk::Button> {
            find(w, |w| {
                w.downcast_ref::<gtk::Button>()
                    .is_some_and(|b| b.label().as_deref() == Some(label))
            })
            .and_downcast::<gtk::Button>()
        }
        fn prompt() -> gtk::Window {
            gtk::Window::list_toplevels()
                .into_iter()
                .filter_map(|w| w.downcast::<gtk::Window>().ok())
                .find(|w| w.is_visible() && w.title().as_deref() == Some("Delete build?"))
                .unwrap()
        }
        gtk::init().unwrap();
        let host = gtk::ApplicationWindow::builder()
            .title("Builds test")
            .build();
        let store = Rc::new(Store::memory().unwrap());
        let keeper = store.create("Keep this", "Witch", "", false).unwrap();
        let active = store.create("Delete active", "Witch", "", false).unwrap();
        let archived = store.create("Delete archived", "Witch", "", false).unwrap();
        store.archive(archived.id, true).unwrap();
        store.select(active.id).unwrap();
        let switches = Rc::new(RefCell::new(Vec::new()));
        let on: Change = {
            let switches = switches.clone();
            Rc::new(move |b, navigate| switches.borrow_mut().push((b.id, navigate)))
        };
        let page = page(
            &host,
            &catalog::default_release(),
            store.clone(),
            true,
            "",
            on,
        );
        host.set_child(Some(&page));
        host.present();

        assert!(named_button(&within(&host, 0).unwrap(), "Delete…").is_some());
        assert!(within(&host, archived.id).is_none());
        let show = find(host.upcast_ref(), |w| {
            w.downcast_ref::<gtk::CheckButton>()
                .is_some_and(|b| b.label().as_deref() == Some("Show archived"))
        })
        .and_downcast::<gtk::CheckButton>()
        .unwrap();
        show.set_active(true);
        named_button(&within(&host, archived.id).unwrap(), "Delete…")
            .unwrap()
            .emit_clicked();
        let dialog = prompt();
        assert_eq!(
            dialog
                .default_widget()
                .and_downcast::<gtk::Button>()
                .unwrap()
                .label()
                .as_deref(),
            Some("Cancel")
        );
        named_button(dialog.upcast_ref(), "Cancel")
            .unwrap()
            .emit_clicked();
        assert!(!dialog.is_visible());
        assert!(within(&host, archived.id).is_some());
        assert!(switches.borrow().is_empty());

        for (id, expected_active) in [
            (archived.id, active.id),
            (active.id, 0),
            (0, keeper.id),
            (keeper.id, -1),
        ] {
            named_button(&within(&host, id).unwrap(), "Delete…")
                .unwrap()
                .emit_clicked();
            let dialog = prompt();
            named_button(dialog.upcast_ref(), "Delete permanently")
                .unwrap()
                .emit_clicked();
            assert!(!dialog.is_visible());
            assert!(within(&host, id).is_none());
            assert_eq!(within(&host, keeper.id).is_some(), id != keeper.id);
            assert_eq!(store.active().unwrap(), expected_active);
        }
        assert_eq!(
            switches.borrow().as_slice(),
            &[(0, false), (keeper.id, false), (-1, false)]
        );
        let restore = named_button(host.upcast_ref(), "Restore Demon Magus example").unwrap();
        assert!(restore.is_visible());
        restore.emit_clicked();
        assert!(within(&host, 0).is_some());
        assert_eq!(switches.borrow().last(), Some(&(0, true)));
        host.close();
    }

    #[test]
    #[ignore = "requires an isolated native GTK display"]
    fn proposals_section_approve_applies_through_the_owned_paths() {
        gtk::init().unwrap();
        let db = builds::path().expect("the harness provides a disposable XDG store");
        let store = Rc::new(Store::open(&db).unwrap());
        let release = catalog::default_release();
        let spec = serde_json::json!({"schema": builds::proposals::SCHEMA, "kind": "new_build",
            "build": {"name": "Wire Test Agent", "class": "Witch", "ascendancy": "Infernalist",
                "copy_source": false, "budget": 60},
            "ops": [{"op": "equip", "slot": "mainHand",
                "item_id": "Metadata/Items/Weapons/OneHandWeapons/Wands/FourWand2"}],
            "note": "section test"});
        let doc = builds::proposals::submit(&store, &db, &release, &spec, "section-test").unwrap();
        let id = doc["id"].as_str().unwrap().to_owned();
        let status = gtk::Label::new(None);
        let refreshes = Rc::new(std::cell::Cell::new(0));
        let refresh: Refresh = {
            let count = refreshes.clone();
            Rc::new(move || count.set(count.get() + 1))
        };
        let section = proposals_section(&release, &store, &status, &refresh);
        section.set_visible(true);
        let host = gtk::ApplicationWindow::builder()
            .title("Proposals test")
            .build();
        host.set_child(Some(&section));
        let approve = find(section.upcast_ref(), |w| {
            w.widget_name() == "proposals-approve"
        })
        .expect("the pending proposal renders an Approve button");
        assert!(
            find(section.upcast_ref(), |w| w
                .downcast_ref::<gtk::Label>()
                .is_some_and(|l| l.text().contains("section-test")))
            .is_some(),
            "the agent note renders"
        );
        approve
            .downcast_ref::<gtk::Button>()
            .expect("the finder returned the Approve button")
            .emit_clicked();
        assert!(
            status.text().contains("Approved proposal"),
            "{:?}",
            status.text()
        );
        assert_eq!(refreshes.get(), 1);
        let applied = builds::proposals::get(&builds::proposals::inbox_dir(&db), &id)
            .unwrap()
            .unwrap();
        assert_eq!(applied["status"], serde_json::json!("applied"));
        assert!(
            store
                .list()
                .unwrap()
                .iter()
                .any(|b| b.name == "Wire Test Agent")
        );
        assert!(
            find(section.upcast_ref(), |w| w
                .downcast_ref::<gtk::Label>()
                .is_some_and(|l| l.text() == "No pending proposals."))
            .is_some(),
            "the queue rebuilds empty after the decision"
        );
        host.close();
    }
}
