use crate::{content, heading, label, scrolled, vertical};
use filters::{Document, Severity};
use gtk::prelude::*;
use gtk4 as gtk;
use serde_json::Value;
use std::{
    cell::{Cell, RefCell},
    collections::{BTreeMap, BTreeSet},
    io::Read,
    path::Path,
    rc::Rc,
    sync::{Arc, mpsc},
};

mod overlay_review;
mod revision_compare;
mod wizard;

#[cfg(test)]
use filters::overlay::BEGIN;
use filters::overlay::{derive, split_overlay};
const MAX_BYTES: usize = 2_000_000;
pub type Active = Rc<RefCell<Value>>;

fn target_slots(m: &Value, names: &BTreeSet<String>) -> BTreeMap<String, BTreeSet<&'static str>> {
    let mut targets = BTreeMap::<String, BTreeSet<&'static str>>::new();
    for row in m["items"].as_array().into_iter().flatten() {
        let (Some(name), Some(slot)) = (row["name"].as_str(), row["slot"].as_str()) else {
            continue;
        };
        // Flask and charm rules already have dedicated baseline economy handling.
        let slot_name = match slot {
            "main" => "Main hand",
            "off" => "Off hand",
            "head" => "Helmet",
            "body" => "Body armour",
            "amulet" => "Amulet",
            "ring1" => "Ring 1",
            "ring2" => "Ring 2",
            "gloves" => "Gloves",
            "boots" => "Boots",
            "belt" => "Belt",
            _ => continue,
        };
        if matches!(row["rarity"].as_str(), Some("Rare" | "Base target"))
            && names.contains(name)
            && !name.contains(['"', '\n', '\r'])
        {
            targets
                .entry(name.to_owned())
                .or_default()
                .insert(slot_name);
        }
    }
    targets
}

#[cfg(test)]
fn targets(m: &Value, names: &BTreeSet<String>) -> BTreeSet<String> {
    target_slots(m, names).into_keys().collect()
}

fn read_local(p: &Path) -> Result<String, Box<dyn std::error::Error>> {
    // Don't open special files (FIFOs can hang the GUI before metadata on handles).
    if !std::fs::metadata(p)?.is_file() {
        return Err("Select a regular local .filter file.".into());
    }
    let mut bytes = Vec::new();
    std::fs::File::open(p)?
        .take((MAX_BYTES + 1) as u64)
        .read_to_end(&mut bytes)?;
    if bytes.len() > MAX_BYTES {
        return Err("Filter exceeds the 2 MB local editor limit.".into());
    }
    Ok(String::from_utf8(bytes)?)
}
fn dialog(title: &str) -> gtk::FileDialog {
    let spec = gtk::FileFilter::new();
    spec.set_name(Some("Path of Exile 2 loot filter (*.filter)"));
    spec.add_suffix("filter");
    let list = gtk::gio::ListStore::new::<gtk::FileFilter>();
    list.append(&spec);
    let d = gtk::FileDialog::builder()
        .title(title)
        .filters(&list)
        .modal(true)
        .build();
    d.set_default_filter(Some(&spec));
    d
}
fn count_fmt(all: &[filters::Diagnostic]) -> (usize, usize) {
    let errors = all.iter().filter(|d| d.severity == Severity::Error).count();
    (errors, all.len() - errors)
}
struct LintReport {
    summary: String,
    details: String,
    valid: bool,
}

impl LintReport {
    fn show(&self, info: &gtk::Label, log: &gtk::TextView) {
        info.set_text(&self.summary);
        log.buffer().set_text(&self.details);
    }
}

fn inspect_filter(text: &str, names: &BTreeSet<String>) -> LintReport {
    if text.trim().is_empty() {
        return LintReport {
            summary: "No filter rules entered.".into(),
            details: "Nothing to check yet. Open a filter, add build bases, or type a rule.".into(),
            valid: false,
        };
    }
    if text.len() > MAX_BYTES {
        return LintReport {
            summary: "Filter exceeds the 2 MB local editor limit.".into(),
            details: "No diagnostics generated for an oversized filter.".into(),
            valid: false,
        };
    }
    let document = Document::parse(text);
    let all = document.lint(|n| names.contains(n));
    let (errors, warnings) = count_fmt(&all);
    let summary = format!(
        "{} rules · {errors} errors · {warnings} warnings. A local lint is not game validation.",
        document.blocks().len()
    );
    let mut grouped: BTreeMap<&str, Vec<usize>> = BTreeMap::new();
    for x in all.iter().filter(|d| d.severity == Severity::Warning) {
        grouped.entry(x.message.as_str()).or_default().push(x.line);
    }
    let mut lines = all
        .iter()
        .filter(|d| d.severity == Severity::Error)
        .map(|x| format!("Error at {}:{} · {}", x.line, x.column, x.message))
        .collect::<Vec<_>>();
    for (m, mut at) in grouped {
        at.dedup();
        let loc = at
            .iter()
            .take(6)
            .map(usize::to_string)
            .collect::<Vec<_>>()
            .join(", ");
        let more = if at.len() > 6 {
            format!(" (+{} more)", at.len() - 6)
        } else {
            String::new()
        };
        lines.push(format!("Warning · lines {loc}{more}: {m}"));
    }
    let details = if lines.is_empty() {
        "No local diagnostics. Verify the filter in game before using it.".into()
    } else {
        lines.join("\n")
    };
    LintReport {
        summary,
        details,
        valid: errors == 0,
    }
}

fn lint(text: &str, names: &BTreeSet<String>, info: &gtk::Label, log: &gtk::TextView) -> bool {
    let report = inspect_filter(text, names);
    report.show(info, log);
    report.valid
}

fn buffer_text(v: &gtk::TextView) -> String {
    let b = v.buffer();
    b.text(&b.start_iter(), &b.end_iter(), true).to_string()
}

pub fn page(win: &gtk::ApplicationWindow, release: &Path, active: Active) -> gtk::Box {
    let page = content();
    page.append(&heading("Loot Filters"));
    page.append(&label("Open a local filter, check its rules, or review highlights from the active build. Export to a new file to try it in game; this editor never installs a filter automatically."));
    let names = match catalog::base_names(release) {
        Ok(v) => Rc::new(v),
        Err(e) => {
            page.append(&label(&format!(
                "Verified base names could not be opened: {e}"
            )));
            return page;
        }
    };
    let bar = gtk::Box::new(gtk::Orientation::Horizontal, 6);
    let open = gtk::Button::with_label("Open filter");
    let create = gtk::Button::with_label("Create filter");
    create.set_widget_name("open-filter-wizard");
    let check = gtk::Button::with_label("Check rules");
    let add = gtk::Button::with_label("Review build bases");
    add.set_widget_name("review-build-bases");
    let visual = gtk::Button::with_label("Rule tools");
    let compare = gtk::Button::with_label("Compare with baseline");
    let save = gtk::Button::with_label("Export copy");
    let restore = gtk::Button::with_label("Revert edits");
    for w in [
        &create, &open, &check, &add, &visual, &compare, &save, &restore,
    ] {
        bar.append(w);
    }
    page.append(&bar);
    let note = label("Open any .filter file, or start with an empty filter.");
    note.add_css_class("planner-note");
    page.append(&note);
    let status = label("");
    status.add_css_class("planner-note");
    status.set_widget_name("filter-load-status");
    let status_row = gtk::Box::new(gtk::Orientation::Horizontal, 8);
    let load_spinner = gtk::Spinner::new();
    load_spinner.set_widget_name("filter-loading-spinner");
    load_spinner.set_visible(false);
    status_row.append(&load_spinner);
    status_row.append(&status);
    page.append(&status_row);
    let editor = gtk::TextView::builder()
        .monospace(true)
        .left_margin(10)
        .right_margin(10)
        .top_margin(10)
        .bottom_margin(10)
        .accepts_tab(false)
        .build();
    editor.update_property(&[gtk::accessible::Property::Label("Loot filter source")]);
    let log = gtk::TextView::builder()
        .editable(false)
        .monospace(true)
        .wrap_mode(gtk::WrapMode::WordChar)
        .left_margin(10)
        .top_margin(6)
        .build();
    log.update_property(&[gtk::accessible::Property::Label("Filter diagnostics")]);
    let detail = vertical(6);
    detail.append(&label("Diagnostics"));
    let ds = scrolled(&log);
    ds.set_min_content_height(105);
    detail.append(&ds);
    let split = gtk::Paned::builder()
        .orientation(gtk::Orientation::Vertical)
        .position(430)
        .wide_handle(true)
        .vexpand(true)
        .build();
    let source_panel = gtk::Overlay::new();
    source_panel.set_child(Some(&scrolled(&editor)));
    let empty = label(
        "No filter loaded. Open a .filter file, review build bases, or click here to type a rule.",
    );
    empty.set_widget_name("filter-empty-source");
    empty.set_halign(gtk::Align::Center);
    empty.set_valign(gtk::Align::Center);
    empty.set_max_width_chars(40);
    empty.set_margin_start(12);
    empty.set_margin_end(12);
    empty.add_css_class("planner-note");
    empty.set_can_target(false);
    source_panel.add_overlay(&empty);
    split.set_start_child(Some(&source_panel));
    log.buffer()
        .set_text("No diagnostics yet. Use Check rules after opening or editing a filter.");
    split.set_end_child(Some(&detail));
    split.set_shrink_start_child(false);
    split.set_shrink_end_child(false);
    let original = Rc::new(RefCell::new(String::new()));
    let exact = Rc::new(RefCell::new(String::new()));
    let dirty = Rc::new(Cell::new(false));
    let manual = Rc::new(Cell::new(false));
    let update = Rc::new(Cell::new(false));
    restore.set_sensitive(false);
    {
        let dirty = dirty.clone();
        let manual = manual.clone();
        let update = update.clone();
        let restore = restore.clone();
        let status = status.clone();
        let log = log.clone();
        editor.buffer().connect_changed(move |buffer| {
            empty.set_visible(buffer.char_count() == 0);
            if !update.get() {
                manual.set(true);
                dirty.set(true);
                restore.set_sensitive(true);
                status.set_text("Edited · check rules before exporting.");
                log.buffer()
                    .set_text("Rules changed. Run Check rules to view current diagnostics.");
            }
        });
    }
    let source = {
        let (e, x, d) = (editor.clone(), exact.clone(), manual.clone());
        Rc::new(move || {
            if d.get() {
                buffer_text(&e)
            } else {
                x.borrow().clone()
            }
        })
    };
    let set = {
        let (e, x, d, u, rt, manual) = (
            editor.clone(),
            exact.clone(),
            dirty.clone(),
            update.clone(),
            restore.clone(),
            manual.clone(),
        );
        Rc::new(move |s: &str, changed: bool| {
            u.set(true);
            e.buffer().set_text(s);
            u.set(false);
            *x.borrow_mut() = s.to_owned();
            manual.set(false);
            d.set(changed);
            rt.set_sensitive(changed);
        })
    };
    let managed = gtk::Box::new(gtk::Orientation::Horizontal, 6);
    let grant = gtk::Button::with_label("Grant MCP copy");
    grant.set_tooltip_text(Some("Grant a separate copy of the current text to MCP proposals. This does not grant access to the original file."));
    let revoke = gtk::Button::with_label("Revoke MCP copy");
    let load_copy = gtk::Button::with_label("Load MCP copy");
    for button in [&grant, &revoke, &load_copy] {
        managed.append(button);
    }
    page.append(&managed);
    let open_store = || {
        builds::path()
            .ok_or("Build store is unavailable.")
            .and_then(|path| {
                builds::Store::open(&path).map_err(|_| "Build store could not be opened.")
            })
    };
    {
        let (source, status) = (source.clone(), status.clone());
        grant.connect_clicked(move |_| match open_store().map_err(str::to_owned).and_then(|store|
            builds::managed_filter::grant_copy(&store, &source()).map_err(|e| e.to_string()))
        {
            Ok(()) => status.set_text("Granted managed-filter copy. New proposals require your approval. The original file is unchanged."),
            Err(e) => status.set_text(&e),
        });
    }
    {
        let status = status.clone();
        revoke.connect_clicked(move |_| match open_store().map_err(str::to_owned).and_then(|store|
            builds::managed_filter::revoke_copy(&store).map_err(|e| e.to_string()))
        {
            Ok(()) => status.set_text("Revoked the managed-filter grant. Previous proposals cannot change a newly granted copy."),
            Err(e) => status.set_text(&e),
        });
    }
    {
        let (set, dirty, original, status, note) = (
            set.clone(),
            dirty.clone(),
            original.clone(),
            status.clone(),
            note.clone(),
        );
        load_copy.connect_clicked(move |_| {
            if dirty.get() {
                status.set_text("Export or revert local edits before loading the managed copy.");
                return;
            }
            match open_store().map_err(str::to_owned).and_then(|store| {
                builds::managed_filter::editor_copy(&store).map_err(|e| e.to_string())
            }) {
                Ok(Some(text)) => {
                    *original.borrow_mut() = text.clone();
                    set(&text, false);
                    note.set_text(
                        "Managed MCP filter copy · use Export copy to write a file yourself.",
                    );
                    status.set_text("Loaded the managed copy.");
                }
                Ok(None) => status.set_text("No managed filter is granted."),
                Err(e) => status.set_text(&e),
            }
        });
    }
    // LF1 (2026-12-18): Rule tools is an in-page tab, never a transient
    // modal window. The action-bar button switches to the tab; the panel
    // refreshes its rule list whenever the tab becomes visible.
    let apply: Rc<dyn Fn(String)> = {
        let (s, n, l, set) = (status.clone(), names.clone(), log.clone(), set.clone());
        Rc::new(move |t: String| {
            if t.len() > MAX_BYTES {
                s.set_text("Draft would exceed the 2 MB local editor limit.");
                return;
            }
            set(&t, true);
            lint(&t, &n, &s, &l);
        })
    };
    let (tools_shell, tools_refresh) =
        crate::filter_controls::panel(win, names.clone(), source.clone(), apply.clone());
    tools_shell.set_widget_name("filter-rule-tools-tab");
    let root_tabs = gtk::Notebook::new();
    root_tabs.set_widget_name("filter-root-tabs");
    root_tabs.set_vexpand(true);
    root_tabs.append_page(&split, Some(&gtk::Label::new(Some("Filter editor"))));
    root_tabs.append_page(&tools_shell, Some(&gtk::Label::new(Some("Rule tools"))));
    overlay_review::mount(
        &root_tabs,
        &add,
        active.clone(),
        names.clone(),
        source.clone(),
        apply.clone(),
    );
    wizard::mount(
        &root_tabs,
        &create,
        release,
        active,
        source.clone(),
        dirty.clone(),
        apply,
    );
    {
        let refresh = tools_refresh.clone();
        root_tabs.connect_switch_page(move |_, _, page_num| {
            if page_num == 1 {
                refresh();
            }
        });
    }
    {
        let tabs = root_tabs.clone();
        visual.connect_clicked(move |_| {
            tabs.set_current_page(Some(1));
        });
    }
    revision_compare::mount(&root_tabs, &compare, original.clone(), source.clone());
    page.append(&root_tabs);
    {
        let w = win.downgrade();
        let names = Arc::new(names.as_ref().clone());
        let progress = load_spinner.clone();
        let (editor, status, set, dirty, original, log, note, bar, tabs) = (
            editor.clone(),
            status.clone(),
            set.clone(),
            dirty.clone(),
            original.clone(),
            log.clone(),
            note.clone(),
            bar.clone(),
            root_tabs.clone(),
        );
        let choosing = Rc::new(Cell::new(false));
        open.connect_clicked(move |_| {
            if dirty.get() {
                status.set_text("Export or revert your edits before opening another filter.");
                return;
            }
            if choosing.replace(true) {
                return;
            }
            let Some(parent) = w.upgrade() else {
                choosing.set(false);
                return;
            };
            let (names, progress, editor, status, set, dirty, original, log, note, bar, tabs, choosing) = (
                names.clone(), progress.clone(), editor.clone(), status.clone(), set.clone(),
                dirty.clone(), original.clone(), log.clone(), note.clone(), bar.clone(), tabs.clone(),
                choosing.clone()
            );
            dialog("Open a local loot filter").open(
                Some(&parent), None::<&gtk::gio::Cancellable>, move |result| {
                    choosing.set(false);
                    let path = match result {
                        Ok(file) => match file.path() {
                            Some(path) => path,
                            None => {
                                status.set_text("Select a local file.");
                                return;
                            }
                        },
                        Err(e) if e.matches(gtk::DialogError::Dismissed) => return,
                        Err(e) => {
                            status.set_text(&e.to_string());
                            return;
                        }
                    };
                    if dirty.get() {
                        status.set_text("New edits were made while the picker was open. Export or revert them first.");
                        return;
                    }
                    let filename = path.file_name().unwrap_or_default().to_string_lossy().into_owned();
                    status.set_text(&format!("Loading {filename} · checking filter rules…"));
                    progress.set_visible(true);
                    progress.start();
                    bar.set_sensitive(false);
                    tabs.set_sensitive(false);
                    let (send, receive) = mpsc::sync_channel(1);
                    let worker = std::thread::Builder::new().name("loot-filter-load".into()).spawn(move || {
                        let outcome = read_local(&path)
                            .map(|text| {
                                let report = inspect_filter(&text, &names);
                                (text, report)
                            })
                            .map_err(|error| error.to_string());
                        let _ = send.send(outcome);
                    });
                    let done = move |result: Result<(String, LintReport), String>| {
                        progress.stop();
                        progress.set_visible(false);
                        bar.set_sensitive(true);
                        tabs.set_sensitive(true);
                        match result {
                            Ok((text, report)) => {
                                set(&text, false);
                                *original.borrow_mut() = text;
                                note.set_text(&format!("Opened {filename} · source is not modified."));
                                report.show(&status, &log);
                                editor.grab_focus();
                            }
                            Err(error) => status.set_text(&error),
                        }
                    };
                    if let Err(error) = worker {
                        done(Err(format!("Could not start filter loading: {error}")));
                        return;
                    }
                    let mut done = Some(done);
                    gtk::glib::timeout_add_local(std::time::Duration::from_millis(32), move || {
                        use gtk::glib::ControlFlow;
                        let outcome = match receive.try_recv() {
                            Ok(outcome) => outcome,
                            Err(mpsc::TryRecvError::Empty) => return ControlFlow::Continue,
                            Err(mpsc::TryRecvError::Disconnected) => Err("Filter loading did not complete.".into()),
                        };
                        if let Some(done) = done.take() {
                            done(outcome);
                        }
                        ControlFlow::Break
                    });
                },
            );
        });
    }
    {
        let (n, s, src, l) = (names.clone(), status.clone(), source.clone(), log.clone());
        check.connect_clicked(move |_| {
            lint(&src(), &n, &s, &l);
        });
    }
    {
        let (w, n, s, src, l, o, info, set) = (
            win.downgrade(),
            names.clone(),
            status.clone(),
            source.clone(),
            log.clone(),
            original.clone(),
            note.clone(),
            set.clone(),
        );
        save.connect_clicked(move |_| {
            let text=src();
            if text.trim().is_empty(){s.set_text("There's no filter to export yet.");return;}
            if !lint(&text,&n,&s,&l){return;}
            let Some(w)=w.upgrade() else{return};
            let (s,o,info,set,src)=(s.clone(),o.clone(),info.clone(),set.clone(),src.clone());
            let picker=dialog("Export a local filter copy");
            picker.set_initial_name(Some("Demon Magus - Native.filter"));
            picker.save(Some(&w),None::<&gtk::gio::Cancellable>,move |result| match result {
                Ok(f)=>match f.path().ok_or_else(||"Select a local file.".into()).and_then(|p|{
                    if p.extension().and_then(|x|x.to_str())!=Some("filter"){return Err("Use the .filter extension.".into());}
                    // Export a new copy only. A hand-edited source or installed filter is never overwritten.
                    use std::io::Write;
                    let mut file=std::fs::OpenOptions::new().write(true).create_new(true).open(&p)
                        .map_err(|e|format!("Could not create a new copy: {e}"))?;
                    if let Err(e)=file.write_all(text.as_bytes()).and_then(|_|file.sync_all()) {
                        let _=std::fs::remove_file(&p);
                        return Err(e.into());
                    }
                    Ok::<_,Box<dyn std::error::Error>>(p)
                }){
                    Ok(p)=>{
                        if src()==text {
                            set(&text,false);*o.borrow_mut()=text.clone();
                            info.set_text(&format!("Exported {} · not installed.",p.file_name().unwrap_or_default().to_string_lossy()));
                        }
                        s.set_text("Filter copy saved. Load it in game to verify parser and effects.");
                    },
                    Err(error)=>s.set_text(&error.to_string()),
                },
                Err(e) if e.matches(gtk::DialogError::Dismissed)=>{},
                Err(e)=>s.set_text(&e.to_string())
            });
        });
    }
    {
        let (n, s, set, o, l) = (
            names.clone(),
            status.clone(),
            set.clone(),
            original.clone(),
            log.clone(),
        );
        restore.connect_clicked(move |_| {
            let initial = o.borrow();
            set(&initial, false);
            lint(&initial, &n, &s, &l);
        });
    }
    page
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn exact_repeated_derivation_respects_bom_and_rest() {
        let src = "\u{feff}# old filter\r\nHide\r\n    Rarity Normal";
        let names = ["Clasped Sceptre".to_owned()].into_iter().collect();
        let out = derive(src, &names).unwrap();
        assert!(out.starts_with(&format!("\u{feff}{BEGIN}\r\n")));
        assert!(out.ends_with(src.trim_start_matches('\u{feff}')));
        assert_eq!(derive(&out, &names).unwrap(), out);
        let doc = Document::parse(&out);
        assert!(doc.lint(|n| names.contains(n)).is_empty());
        assert_eq!(doc.blocks()[0].action, filters::Action::Show);
        assert!(out.contains("PlayEffect Cyan") && !out.contains("ItemLevel"));
        assert!(derive(BEGIN, &names).is_err());
    }
    #[test]
    #[ignore = "requires a local GTK display and disposable XDG_DATA_HOME"]
    fn native_managed_filter_requires_explicit_grant_and_can_revoke() {
        gtk::init().unwrap();
        fn walk(w: &gtk::Widget, out: &mut Vec<gtk::Widget>) {
            out.push(w.clone());
            let mut child = w.first_child();
            while let Some(c) = child {
                child = c.next_sibling();
                walk(&c, out);
            }
        }
        let win = gtk::ApplicationWindow::builder().build();
        let view = page(
            &win,
            &catalog::default_release(),
            Rc::new(RefCell::new(Value::Null)),
        );
        win.set_child(Some(&view));
        let store = builds::Store::open(&builds::path().unwrap()).unwrap();
        let mut widgets = vec![];
        walk(view.upcast_ref(), &mut widgets);
        let editor = widgets
            .iter()
            .find_map(|w| w.downcast_ref::<gtk::TextView>())
            .unwrap();
        editor.buffer().set_text("Show\n    Class \"Ring\"\n");
        assert!(
            builds::managed_filter::editor_copy(&store)
                .unwrap()
                .is_none()
        );
        let click = |name| {
            widgets
                .iter()
                .filter_map(|w| w.downcast_ref::<gtk::Button>())
                .find(|b| b.label().as_deref() == Some(name))
                .unwrap()
                .emit_clicked()
        };
        click("Grant MCP copy");
        assert_eq!(
            builds::managed_filter::editor_copy(&store)
                .unwrap()
                .as_deref(),
            Some("Show\n    Class \"Ring\"\n")
        );
        click("Revoke MCP copy");
        assert!(
            builds::managed_filter::editor_copy(&store)
                .unwrap()
                .is_none()
        );
        win.close();
    }

    #[test]
    #[ignore = "requires a local GTK display"]
    fn native_filter_wizard_reviews_exact_build_targets_and_refuses_stale_draft() {
        gtk::init().unwrap();
        fn widgets(w: &gtk::Widget) -> Vec<gtk::Widget> {
            let mut out = vec![w.clone()];
            let mut child = w.first_child();
            while let Some(c) = child {
                out.extend(widgets(&c));
                child = c.next_sibling();
            }
            out
        }
        let win = gtk::ApplicationWindow::builder()
            .default_width(1200)
            .default_height(800)
            .build();
        crate::build_view::install_theme(&win);
        let mut model = serde_json::json!({"items":[{"id":"Metadata/Items/Weapons/OneHandWeapons/Wands/FourWand2","slot":"main","rarity":"Rare"},{"id":"unique:110","slot":"boots","rarity":"Unique"}]});
        let first = builds::reference_equipment::planned(&model);
        let mut second = first.clone();
        second["main"]["id"] =
            serde_json::json!("Metadata/Items/Weapons/OneHandWeapons/Sceptres/FourSceptre8");
        second["main"]["ilvl"] = serde_json::json!(84);
        second["main"]["craft_exact"] = serde_json::json!(true);
        second["main"]["craft_stats"] = serde_json::json!([
            ["local_spirit_+%", 38, "mod:LocalIncreasedSpiritAndMana7"],
            ["base_maximum_mana", 45, "mod:LocalIncreasedSpiritAndMana7"]
        ]);

        model["_filter_planned_sets"] = serde_json::json!([first, second]);
        model["_filter_build_id"] = serde_json::json!(1);
        model["_filter_checked_crafts"] = serde_json::json!(true);
        let active = Rc::new(RefCell::new(model.clone()));
        let view = page(&win, &catalog::default_release(), active.clone());
        win.set_child(Some(&view));
        win.present();
        let initial = widgets(view.upcast_ref());
        initial
            .iter()
            .filter_map(|w| w.downcast_ref::<gtk::Button>())
            .find(|b| b.widget_name() == "open-filter-wizard")
            .expect("open wizard button")
            .emit_clicked();
        widgets(view.upcast_ref())
            .iter()
            .filter_map(|w| w.downcast_ref::<gtk::Expander>())
            .find(|e| e.label().as_deref() == Some("Loot sound settings"))
            .expect("loot sound settings")
            .set_expanded(true);
        let all = widgets(view.upcast_ref());
        let named = |name| {
            all.iter()
                .find(|w| w.widget_name() == name)
                .unwrap_or_else(|| panic!("missing widget {name}"))
        };
        let press = |name| {
            named(name)
                .downcast_ref::<gtk::Button>()
                .unwrap()
                .emit_clicked()
        };
        let source = all
            .iter()
            .find_map(|w| w.downcast_ref::<gtk::TextView>())
            .unwrap();
        let generated = named("wizard-source")
            .downcast_ref::<gtk::TextView>()
            .unwrap();
        let review = named("wizard-apply").downcast_ref::<gtk::Button>().unwrap();
        let status = named("wizard-status").downcast_ref::<gtk::Label>().unwrap();
        named("wizard-build-targets")
            .downcast_ref::<gtk::CheckButton>()
            .unwrap()
            .set_active(true);
        named("wizard-target-alert")
            .downcast_ref::<gtk::SpinButton>()
            .unwrap()
            .set_value(5.);
        named("wizard-alert-volume")
            .downcast_ref::<gtk::SpinButton>()
            .unwrap()
            .set_value(222.);
        let await_preview = || {
            press("wizard-preview");
            let deadline = std::time::Instant::now() + std::time::Duration::from_secs(30);
            while !review.is_sensitive() {
                let ctx = gtk::glib::MainContext::default();
                if ctx.pending() {
                    ctx.iteration(false);
                }
                std::thread::sleep(std::time::Duration::from_millis(10));
                assert!(std::time::Instant::now() < deadline, "{}", status.text());
            }
        };
        await_preview();
        assert!(buffer_text(source).is_empty());
        assert!(buffer_text(generated).contains("Planned craft/base candidate: Bone Wand"));
        assert!(
            buffer_text(generated)
                .contains("Planned unique-base candidate (identity unconfirmed): Lattice Sandals")
        );
        assert!(buffer_text(generated).contains("PlayAlertSound 5 222"));
        assert!(buffer_text(generated).contains("Planned craft/base candidate: Clasped Sceptre"));
        assert!(
            buffer_text(generated)
                .contains("Identified planned affix-name candidate: Clasped Sceptre")
        );
        assert!(buffer_text(generated).contains("HasExplicitMod >=1 \"Chancellor's\""));

        // A fresh preview must contain the selected per-tier modes, not
        // merely the default numbered sounds. The actual editor stays untouched.
        named("wizard-build_target-sound-mode")
            .downcast_ref::<gtk::DropDown>()
            .unwrap()
            .set_selected(3);
        named("wizard-build_target-sound-names")
            .downcast_ref::<gtk::Entry>()
            .unwrap()
            .set_text("Target.wav;Craft.mp3");
        named("wizard-identified_target-sound-mode")
            .downcast_ref::<gtk::DropDown>()
            .unwrap()
            .set_selected(1);
        await_preview();
        assert!(buffer_text(generated).contains(
            "PlayAlertSound 5 222\n    CustomAlertSoundOptional \"Target.wav;Craft.mp3\" 222"
        ));
        assert!(buffer_text(generated).contains("PlayAlertSoundPositional 6 222"));
        assert!(buffer_text(source).is_empty());

        let scope = named("wizard-build-scope")
            .downcast_ref::<gtk::DropDown>()
            .unwrap();
        scope.set_selected(0);
        press("wizard-apply");
        assert!(buffer_text(source).is_empty());
        assert!(status.text().contains("changed"));
        await_preview();
        assert!(buffer_text(generated).contains("Planned craft/base candidate: Bone Wand"));
        assert!(!buffer_text(generated).contains("Planned craft/base candidate: Clasped Sceptre"));
        scope.set_selected(1);
        await_preview();
        assert!(!buffer_text(generated).contains("Planned craft/base candidate: Bone Wand"));
        assert!(buffer_text(generated).contains("Planned craft/base candidate: Clasped Sceptre"));
        assert!(
            buffer_text(generated)
                .contains("Identified planned affix-name candidate: Clasped Sceptre")
        );
        assert!(buffer_text(generated).contains("HasExplicitMod >=1 \"Chancellor's\""));

        scope.set_selected(2);
        await_preview();
        source.buffer().set_text("Show\n    Rarity Rare\n");
        press("wizard-apply");
        assert_eq!(buffer_text(source), "Show\n    Rarity Rare\n");
        all.iter()
            .filter_map(|w| w.downcast_ref::<gtk::Button>())
            .find(|b| b.label().as_deref() == Some("Revert edits"))
            .unwrap()
            .emit_clicked();
        await_preview();
        *active.borrow_mut() = Value::Null;
        press("wizard-apply");
        assert!(buffer_text(source).is_empty());
        assert!(status.text().contains("changed"));
        *active.borrow_mut() = model;
        await_preview();
        let exact = buffer_text(generated);
        press("wizard-apply");
        assert_eq!(buffer_text(source), exact);
        assert_eq!(
            named("filter-root-tabs")
                .downcast_ref::<gtk::Notebook>()
                .unwrap()
                .current_page(),
            Some(0)
        );
        win.close();
    }

    #[test]
    #[ignore = "requires a local GTK display"]
    fn native_loot_filter_editor_and_diagnostics_report_empty_states() {
        gtk::init().unwrap();
        fn widgets(w: &gtk::Widget) -> Vec<gtk::Widget> {
            let mut out = vec![w.clone()];
            let mut child = w.first_child();
            while let Some(c) = child {
                out.extend(widgets(&c));
                child = c.next_sibling();
            }
            out
        }
        let win = gtk::ApplicationWindow::builder()
            .default_width(1076)
            .default_height(766)
            .build();
        let view = page(
            &win,
            &catalog::default_release(),
            Rc::new(RefCell::new(Value::Null)),
        );
        win.set_child(Some(&view));
        win.present();
        let all = widgets(view.upcast_ref());
        let placeholder = all
            .iter()
            .find(|w| w.widget_name() == "filter-empty-source")
            .unwrap();
        let mut boxes = all.iter().filter_map(|w| w.downcast_ref::<gtk::TextView>());
        let source = boxes.next().unwrap();
        let log = boxes.next().unwrap();
        let check = all
            .iter()
            .filter_map(|w| w.downcast_ref::<gtk::Button>())
            .find(|b| b.label().as_deref() == Some("Check rules"))
            .unwrap();
        assert!(placeholder.is_visible());
        assert!(buffer_text(log).contains("No diagnostics yet"));
        check.emit_clicked();
        assert!(buffer_text(log).contains("Nothing to check yet"));
        source.buffer().set_text("Hide\n    Rarity Normal\n");
        assert!(!placeholder.is_visible());
        assert!(buffer_text(log).contains("Rules changed."));
        check.emit_clicked();
        assert!(buffer_text(log).contains("No local diagnostics."));
        source.buffer().set_text("");
        assert!(placeholder.is_visible());
        assert!(
            buffer_text(source).is_empty(),
            "the hint is never filter source"
        );
        win.close();
    }

    #[test]
    #[ignore = "requires a local GTK display"]
    fn native_loot_filter_rule_tools_is_a_tab_not_a_popup() {
        gtk::init().unwrap();
        fn widgets(w: &gtk::Widget) -> Vec<gtk::Widget> {
            let mut out = vec![w.clone()];
            let mut child = w.first_child();
            while let Some(c) = child {
                out.extend(widgets(&c));
                child = c.next_sibling();
            }
            out
        }
        fn named(all: &[gtk::Widget], name: &str) -> gtk::Widget {
            all.iter()
                .find(|w| w.widget_name() == name)
                .unwrap_or_else(|| panic!("missing widget {name}"))
                .clone()
        }
        let win = gtk::ApplicationWindow::builder()
            .default_width(1076)
            .default_height(766)
            .build();
        let view = page(
            &win,
            &catalog::default_release(),
            Rc::new(RefCell::new(Value::Null)),
        );
        win.set_child(Some(&view));
        win.present();
        let all = widgets(view.upcast_ref());
        // The rule tools must never appear as a separate top-level window.
        assert!(
            !all.iter().any(|w| w.is::<gtk::Window>()),
            "rule tools must be embedded in the page, not a popup window"
        );
        let root_tabs = named(&all, "filter-root-tabs")
            .downcast::<gtk::Notebook>()
            .unwrap();
        // Filter editor, Rule tools, build-overlay review, creation wizard
        // and revision comparison are embedded; no popup rule editor.
        assert_eq!(root_tabs.n_pages(), 5);
        let tools = named(&all, "filter-rule-tools-tab");
        let mut anc = tools.parent();
        let mut inside = false;
        while let Some(p) = anc {
            if p.widget_name() == "filter-root-tabs" {
                inside = true;
                break;
            }
            anc = p.parent();
        }
        assert!(inside, "the rule-tools tab is not inside the page notebook");
        // The action-bar button switches to the tab instead of opening a popup.
        let rule_tools_button = all
            .iter()
            .filter_map(|w| w.downcast_ref::<gtk::Button>())
            .find(|b| b.label().as_deref() == Some("Rule tools"))
            .unwrap()
            .clone();
        rule_tools_button.emit_clicked();
        assert_eq!(root_tabs.current_page(), Some(1));
        // Switching to the tab refreshes the rule list with honest entries
        // (no localized "(none)"/"(keine)" placeholder), and the list row
        // selection is the single source of truth (LF5 — the duplicate
        // appearance picker is gone).
        let source = all
            .iter()
            .filter_map(|w| w.downcast_ref::<gtk::TextView>())
            .next()
            .unwrap()
            .clone();
        source.buffer().set_text("Hide\n    Rarity Normal\n");
        root_tabs.set_current_page(Some(0));
        rule_tools_button.emit_clicked();
        let list = named(&all, "filter-rule-list")
            .downcast::<gtk::ListBox>()
            .unwrap();
        let first = list
            .first_child()
            .and_then(|r| r.downcast::<gtk::ListBoxRow>().ok())
            .and_then(|r| r.child())
            .and_then(|c| c.downcast::<gtk::Label>().ok())
            .map(|l| l.text().to_string())
            .unwrap_or_default();
        assert!(
            first.starts_with("Line 1") && first.contains("Hide"),
            "rule list entry should summarize the rule, got {first:?}"
        );
        assert!(
            !all.iter().any(|w| w.widget_name() == "filter-rule-picker"),
            "the duplicate appearance selector must be gone (single selection source)"
        );
        // LF5: list and editor sit side by side in a horizontal Paned, and
        // the editing-target label names the selected rule.
        let paned = named(&all, "filter-rule-paned")
            .downcast::<gtk::Paned>()
            .unwrap();
        assert_eq!(paned.orientation(), gtk::Orientation::Horizontal);
        fn has_ancestor(w: &gtk::Widget, name: &str) -> bool {
            let mut cur = w.parent();
            while let Some(p) = cur {
                if p.widget_name() == name {
                    return true;
                }
                cur = p.parent();
            }
            false
        }
        assert!(has_ancestor(
            list.upcast_ref::<gtk::Widget>(),
            "filter-rule-paned"
        ));
        let editor_tabs = named(&all, "filter-rule-editor-tabs")
            .downcast::<gtk::Notebook>()
            .unwrap();
        assert_eq!(editor_tabs.n_pages(), 3);
        assert!(has_ancestor(
            editor_tabs.upcast_ref::<gtk::Widget>(),
            "filter-rule-paned"
        ));
        let target = named(&all, "filter-rule-editing-target")
            .downcast::<gtk::Label>()
            .unwrap();
        assert!(
            target.text().starts_with("Editing: Line 1"),
            "editing target should name the selected rule, got {:?}",
            target.text()
        );
        win.close();
    }

    #[test]
    #[ignore = "requires a local GTK display"]
    fn native_loot_filter_rule_list_reorders_and_deletes() {
        gtk::init().unwrap();
        fn widgets(w: &gtk::Widget) -> Vec<gtk::Widget> {
            let mut out = vec![w.clone()];
            let mut child = w.first_child();
            while let Some(c) = child {
                out.extend(widgets(&c));
                child = c.next_sibling();
            }
            out
        }
        fn named(all: &[gtk::Widget], name: &str) -> gtk::Widget {
            all.iter()
                .find(|w| w.widget_name() == name)
                .unwrap_or_else(|| panic!("missing widget {name}"))
                .clone()
        }
        fn rows(list: &gtk::ListBox) -> Vec<gtk::ListBoxRow> {
            let mut out = Vec::new();
            let mut child = list.first_child();
            while let Some(c) = child {
                if let Some(r) = c.downcast_ref::<gtk::ListBoxRow>() {
                    out.push(r.clone());
                }
                child = c.next_sibling();
            }
            out
        }
        fn row_text(row: &gtk::ListBoxRow) -> String {
            row.child()
                .and_then(|c| c.downcast::<gtk::Label>().ok())
                .map(|l| l.text().to_string())
                .unwrap_or_default()
        }
        fn button(all: &[gtk::Widget], label: &str) -> gtk::Button {
            all.iter()
                .filter_map(|w| w.downcast_ref::<gtk::Button>())
                .find(|b| b.label().as_deref() == Some(label))
                .unwrap_or_else(|| panic!("missing button {label}"))
                .clone()
        }
        let win = gtk::ApplicationWindow::builder()
            .default_width(1076)
            .default_height(766)
            .build();
        let view = page(
            &win,
            &catalog::default_release(),
            Rc::new(RefCell::new(Value::Null)),
        );
        win.set_child(Some(&view));
        win.present();
        let all = widgets(view.upcast_ref());
        let source = all
            .iter()
            .filter_map(|w| w.downcast_ref::<gtk::TextView>())
            .next()
            .unwrap()
            .clone();
        source.buffer().set_text(
            "Show\n    BaseType == \"Clasped Sceptre\"\n    Rarity Normal Magic Rare\n\nHide\n    BaseType == \"Bone Wand\"\n    Rarity Normal\n\nShow\n    BaseType == \"Clasped Sceptre\"\n    MinimapIcon 1 Cyan Triangle\n",
        );
        // Opening the Rule tools tab rebuilds the list from the buffer.
        button(&all, "Rule tools").emit_clicked();
        let list = named(&all, "filter-rule-list")
            .downcast::<gtk::ListBox>()
            .unwrap();
        let listed = rows(&list);
        assert_eq!(listed.len(), 3);
        assert!(row_text(&listed[0]).starts_with("Line 1 · Show"));
        assert!(row_text(&listed[0]).contains("Clasped Sceptre"));
        // Move the first rule down: the Hide rule becomes the first block.
        list.select_row(Some(&listed[0]));
        button(&all, "Move down").emit_clicked();
        let text = buffer_text(&source);
        let doc = filters::Document::parse(&text);
        assert_eq!(
            doc.blocks().iter().map(|b| b.action).collect::<Vec<_>>(),
            vec![
                filters::Action::Hide,
                filters::Action::Show,
                filters::Action::Show
            ]
        );
        assert!(text.starts_with("\nHide\n"));
        // Duplicate the moved Show rule; the copy lands directly below.
        let listed = rows(&list);
        assert_eq!(listed.len(), 3);
        list.select_row(Some(&listed[1]));
        button(&all, "Duplicate").emit_clicked();
        let text = buffer_text(&source);
        assert_eq!(text.matches("Clasped Sceptre").count(), 3);
        assert_eq!(rows(&list).len(), 4);
        // Delete the Hide rule through the confirmation dialog.
        let listed = rows(&list);
        list.select_row(Some(&listed[0]));
        button(&all, "Delete rule").emit_clicked();
        let dialog = gtk::Window::list_toplevels()
            .into_iter()
            .find(|w| w.widget_name() == "filter-rule-delete-dialog")
            .expect("delete confirmation dialog");
        let confirm = widgets(dialog.upcast_ref())
            .iter()
            .filter_map(|w| w.downcast_ref::<gtk::Button>())
            .find(|b| b.widget_name() == "filter-rule-delete-confirm")
            .unwrap()
            .clone();
        confirm.emit_clicked();
        let text = buffer_text(&source);
        assert!(!text.contains("Bone Wand"));
        assert_eq!(rows(&list).len(), 3);
        assert!(text.starts_with("\nShow\n"));
        win.close();
    }

    #[test]
    #[ignore = "requires a local GTK display"]
    fn native_loot_filter_rule_sound_updates_and_refuses_custom_conflict() {
        gtk::init().unwrap();
        fn widgets(w: &gtk::Widget) -> Vec<gtk::Widget> {
            let mut out = vec![w.clone()];
            let mut child = w.first_child();
            while let Some(c) = child {
                out.extend(widgets(&c));
                child = c.next_sibling();
            }
            out
        }
        let win = gtk::ApplicationWindow::builder()
            .default_width(1200)
            .default_height(800)
            .build();
        crate::build_view::install_theme(&win);
        let view = page(
            &win,
            &catalog::default_release(),
            Rc::new(RefCell::new(Value::Null)),
        );
        win.set_child(Some(&view));
        win.present();
        let all = widgets(view.upcast_ref());
        let named = |name| {
            all.iter()
                .find(|w| w.widget_name() == name)
                .unwrap_or_else(|| panic!("missing widget {name}"))
        };
        let press = |name| {
            all.iter()
                .filter_map(|w| w.downcast_ref::<gtk::Button>())
                .find(|b| b.label().as_deref() == Some(name))
                .unwrap()
                .emit_clicked()
        };
        let source = all
            .iter()
            .find_map(|w| w.downcast_ref::<gtk::TextView>())
            .unwrap();
        let input = "Show\n    PlayAlertSound 2 100 # note\n    Continue\nHide\n    CustomAlertSound \"custom.wav\"\n";
        source.buffer().set_text(input);
        press("Rule tools");
        let mode = named("filter-alert-mode")
            .downcast_ref::<gtk::DropDown>()
            .unwrap();
        let id = named("filter-alert-id")
            .downcast_ref::<gtk::SpinButton>()
            .unwrap();
        let vol = named("filter-alert-volume")
            .downcast_ref::<gtk::SpinButton>()
            .unwrap();
        let drop = named("filter-drop-sound-mode")
            .downcast_ref::<gtk::DropDown>()
            .unwrap();
        let info = named("filter-sound-current")
            .downcast_ref::<gtk::Label>()
            .unwrap();
        assert_eq!(id.value_as_int(), 2);
        assert_eq!(vol.value_as_int(), 100);
        mode.set_selected(1);
        id.set_value(16.);
        vol.set_value(222.);
        drop.set_selected(1);
        press("Apply rule appearance");
        let expected = input
            .replace("2 100 # note", "16 222 # note")
            .replace("    Continue", "    DisableDropSound True\n    Continue");
        assert_eq!(buffer_text(source), expected);
        assert!(info.text().contains("Alert 16 · volume 222"));
        assert_eq!(mode.selected(), 0);
        assert_eq!(drop.selected(), 0);
        let list = named("filter-rule-list")
            .downcast_ref::<gtk::ListBox>()
            .unwrap();
        list.select_row(list.row_at_index(1).as_ref());
        assert!(info.text().contains("CustomAlertSound"));
        mode.set_selected(1);
        press("Apply rule appearance");
        assert_eq!(buffer_text(source), expected);
        assert!(
            named("filter-panel-status")
                .downcast_ref::<gtk::Label>()
                .unwrap()
                .text()
                .contains("positional/custom")
        );
        list.select_row(list.row_at_index(0).as_ref());
        mode.set_selected(2);
        drop.set_selected(2);
        press("Apply rule appearance");
        assert!(buffer_text(source).contains("    # note\n    Continue"));
        assert!(buffer_text(source).contains("CustomAlertSound \"custom.wav\""));
        win.close();
    }

    #[test]
    #[ignore = "requires a local GTK display"]
    fn native_loot_filter_positional_custom_sound_edits() {
        gtk::init().unwrap();
        fn widgets(w: &gtk::Widget) -> Vec<gtk::Widget> {
            let mut out = vec![w.clone()];
            let mut child = w.first_child();
            while let Some(c) = child {
                out.extend(widgets(&c));
                child = c.next_sibling();
            }
            out
        }
        let win = gtk::ApplicationWindow::builder()
            .default_width(1200)
            .default_height(800)
            .build();
        crate::build_view::install_theme(&win);
        let view = page(
            &win,
            &catalog::default_release(),
            Rc::new(RefCell::new(Value::Null)),
        );
        win.set_child(Some(&view));
        win.present();
        let all = widgets(view.upcast_ref());
        let named = |name| {
            all.iter()
                .find(|w| w.widget_name() == name)
                .unwrap_or_else(|| panic!("missing widget {name}"))
        };
        let press = |name| {
            all.iter()
                .filter_map(|w| w.downcast_ref::<gtk::Button>())
                .find(|b| b.label().as_deref() == Some(name))
                .unwrap()
                .emit_clicked()
        };
        let mode = |name| named(name).downcast_ref::<gtk::DropDown>().unwrap();
        let spin = |name| named(name).downcast_ref::<gtk::SpinButton>().unwrap();
        let entry = |name| named(name).downcast_ref::<gtk::Entry>().unwrap();
        let source = all
            .iter()
            .find_map(|w| w.downcast_ref::<gtk::TextView>())
            .unwrap();
        let info = named("filter-sound-current")
            .downcast_ref::<gtk::Label>()
            .unwrap();
        let input = "Show\n    PlayAlertSoundPositional 2 50 # numbered\n    CustomAlertSoundOptional \"Old.wav\" # optional\n    Continue\n";
        source.buffer().set_text(input);
        press("Rule tools");
        assert_eq!(spin("filter-positional-alert-id").value_as_int(), 2);
        assert_eq!(entry("filter-optional-alert-name").text(), "Old.wav");
        mode("filter-positional-alert-mode").set_selected(1);
        spin("filter-positional-alert-id").set_value(16.);
        spin("filter-positional-alert-volume").set_value(222.);
        mode("filter-optional-alert-mode").set_selected(1);
        entry("filter-optional-alert-name").set_text("Local alert.mp3;Two.wav");
        spin("filter-optional-alert-volume").set_value(222.);
        mode("filter-silence-if-alert").set_selected(1);
        press("Apply rule appearance");
        let expected = input
            .replace("2 50 # numbered", "16 222 # numbered")
            .replace(
                "\"Old.wav\" # optional",
                "\"Local alert.mp3;Two.wav\" 222 # optional",
            )
            .replace(
                "    Continue",
                "    DisableDropSoundIfAlertSound\n    Continue",
            );
        assert_eq!(buffer_text(source), expected);
        assert!(info.text().contains("Positional alert 16 · volume 222"));
        assert!(info.text().contains("Local alert.mp3;Two.wav · volume 222"));
        mode("filter-optional-alert-mode").set_selected(1);
        entry("filter-optional-alert-name").set_text("../not-local.wav");
        press("Apply rule appearance");
        assert_eq!(buffer_text(source), expected);
        // After a refused edit, deliberately choose removal to clear the
        // invalid form entry, and explicitly disable (not remove) positional.
        mode("filter-optional-alert-mode").set_selected(2);
        mode("filter-positional-alert-mode").set_selected(3);
        press("Apply rule appearance");
        assert_eq!(
            buffer_text(source),
            expected
                .replace("16 222 # numbered", "None # numbered")
                .replace(
                    "CustomAlertSoundOptional \"Local alert.mp3;Two.wav\" 222 # optional",
                    "# optional"
                )
        );
        assert!(info.text().contains("Positional alert explicitly disabled"));
        win.close();
    }

    #[test]
    #[ignore = "requires a local GTK display"]
    fn native_loot_filter_named_affix_condition_edit_preserves_source() {
        gtk::init().unwrap();
        fn widgets(w: &gtk::Widget) -> Vec<gtk::Widget> {
            let mut out = vec![w.clone()];
            let mut child = w.first_child();
            while let Some(c) = child {
                out.extend(widgets(&c));
                child = c.next_sibling();
            }
            out
        }
        let win = gtk::ApplicationWindow::builder()
            .default_width(1200)
            .default_height(800)
            .build();
        crate::build_view::install_theme(&win);
        let view = page(
            &win,
            &catalog::default_release(),
            Rc::new(RefCell::new(Value::Null)),
        );
        win.set_child(Some(&view));
        win.present();
        let all = widgets(view.upcast_ref());
        let named = |name| {
            all.iter()
                .find(|w| w.widget_name() == name)
                .unwrap_or_else(|| panic!("missing widget {name}"))
        };
        let press = |name| {
            all.iter()
                .filter_map(|w| w.downcast_ref::<gtk::Button>())
                .find(|b| b.label().as_deref() == Some(name))
                .unwrap()
                .emit_clicked()
        };
        let source = all
            .iter()
            .find_map(|w| w.downcast_ref::<gtk::TextView>())
            .unwrap();
        let input = "Show\n    Identified True\n    HasExplicitMod >=1 \"Runic\" # note\nHide\n";
        source.buffer().set_text(input);
        press("Rule tools");
        let mode = named("filter-rule-affix-mode")
            .downcast_ref::<gtk::DropDown>()
            .unwrap();
        let count = named("filter-rule-affix-count")
            .downcast_ref::<gtk::SpinButton>()
            .unwrap();
        let names = named("filter-rule-affix-names")
            .downcast_ref::<gtk::Entry>()
            .unwrap();
        assert_eq!(mode.selected(), 0);
        assert_eq!(count.value_as_int(), 1);
        assert_eq!(names.text(), "Runic");
        press("Apply rule conditions");
        assert_eq!(buffer_text(source), input);
        mode.set_selected(1);
        count.set_value(2.);
        names.set_text("Runic; of Finesse");
        press("Apply rule conditions");
        let expected = input.replace(">=1 \"Runic\"", ">=2 \"Runic\" \"of Finesse\"");
        assert_eq!(buffer_text(source), expected);
        assert_eq!(mode.selected(), 0);
        assert_eq!(count.value_as_int(), 2);
        mode.set_selected(2);
        press("Apply rule conditions");
        assert!(buffer_text(source).contains("    # note\nHide"));
        win.close();
    }

    #[test]
    #[ignore = "requires a local GTK display"]
    fn native_loot_filter_rule_conditions_apply() {
        gtk::init().unwrap();
        fn widgets(w: &gtk::Widget) -> Vec<gtk::Widget> {
            let mut out = vec![w.clone()];
            let mut child = w.first_child();
            while let Some(c) = child {
                out.extend(widgets(&c));
                child = c.next_sibling();
            }
            out
        }
        fn named(all: &[gtk::Widget], name: &str) -> gtk::Widget {
            all.iter()
                .find(|w| w.widget_name() == name)
                .unwrap_or_else(|| panic!("missing widget {name}"))
                .clone()
        }
        fn button(all: &[gtk::Widget], label: &str) -> gtk::Button {
            all.iter()
                .filter_map(|w| w.downcast_ref::<gtk::Button>())
                .find(|b| b.label().as_deref() == Some(label))
                .unwrap_or_else(|| panic!("missing button {label}"))
                .clone()
        }
        let win = gtk::ApplicationWindow::builder()
            .default_width(1076)
            .default_height(766)
            .build();
        let view = page(
            &win,
            &catalog::default_release(),
            Rc::new(RefCell::new(Value::Null)),
        );
        win.set_child(Some(&view));
        win.present();
        let all = widgets(view.upcast_ref());
        let source = all
            .iter()
            .filter_map(|w| w.downcast_ref::<gtk::TextView>())
            .next()
            .unwrap()
            .clone();
        source
            .buffer()
            .set_text("Show\n    BaseType == \"Clasped Sceptre\"\n    Rarity Normal\nHide\n");
        // Opening the Rule tools tab selects the first rule.
        button(&all, "Rule tools").emit_clicked();
        let vis = named(&all, "filter-rule-visibility")
            .downcast::<gtk::DropDown>()
            .unwrap();
        vis.set_selected(2); // Hide
        let bt_mode = named(&all, "filter-rule-basetype-mode")
            .downcast::<gtk::DropDown>()
            .unwrap();
        bt_mode.set_selected(1); // Set
        let bt_entry = named(&all, "filter-rule-basetype")
            .downcast::<gtk::Entry>()
            .unwrap();
        bt_entry.set_text("Bone Wand");
        let ar_mode = named(&all, "filter-rule-arealevel-mode")
            .downcast::<gtk::DropDown>()
            .unwrap();
        ar_mode.set_selected(1); // Set — the spin's default 65 applies as-is
        let quality = named(&all, "filter-rule-quality-mode")
            .downcast::<gtk::DropDown>()
            .unwrap();
        quality.set_selected(1);
        let identified = named(&all, "filter-rule-identified")
            .downcast::<gtk::DropDown>()
            .unwrap();
        identified.set_selected(2);
        named(&all, "filter-rule-apply-conditions");
        button(&all, "Apply rule conditions").emit_clicked();
        let text = buffer_text(&source);
        let doc = filters::Document::parse(&text);
        assert_eq!(doc.blocks().len(), 2);
        assert_eq!(doc.blocks()[0].action, filters::Action::Hide);
        assert!(text.starts_with("Hide\n"));
        assert!(text.contains("BaseType == \"Bone Wand\""));
        assert!(text.contains("Rarity Normal"));
        assert!(text.contains("AreaLevel >= 65"));
        assert!(text.contains("Quality >= 20"));
        assert!(text.contains("Identified False"));
        assert_eq!(quality.selected(), 1);
        assert_eq!(identified.selected(), 2);
        // The form now reflects the selected rule after the refresh.
        let vis = named(&all, "filter-rule-visibility")
            .downcast::<gtk::DropDown>()
            .unwrap();
        assert_eq!(vis.selected(), 2);
        let bt_mode = named(&all, "filter-rule-basetype-mode")
            .downcast::<gtk::DropDown>()
            .unwrap();
        assert_eq!(bt_mode.selected(), 1);
        let bt_entry = named(&all, "filter-rule-basetype")
            .downcast::<gtk::Entry>()
            .unwrap();
        assert_eq!(bt_entry.text(), "Bone Wand");
        let rar_mode = named(&all, "filter-rule-rarity-mode")
            .downcast::<gtk::DropDown>()
            .unwrap();
        assert_eq!(rar_mode.selected(), 1);
        let rar_normal = named(&all, "filter-rule-rarity-normal")
            .downcast::<gtk::CheckButton>()
            .unwrap();
        assert!(rar_normal.is_active());
        let il_mode = named(&all, "filter-rule-itemlevel-mode")
            .downcast::<gtk::DropDown>()
            .unwrap();
        assert_eq!(il_mode.selected(), 0);
        let ar_mode = named(&all, "filter-rule-arealevel-mode")
            .downcast::<gtk::DropDown>()
            .unwrap();
        assert_eq!(ar_mode.selected(), 1);
        // An empty BaseType in Set mode is refused with a reason, atomically.
        let bt_mode = named(&all, "filter-rule-basetype-mode")
            .downcast::<gtk::DropDown>()
            .unwrap();
        bt_mode.set_selected(1);
        let bt_entry = named(&all, "filter-rule-basetype")
            .downcast::<gtk::Entry>()
            .unwrap();
        bt_entry.set_text("");
        button(&all, "Apply rule conditions").emit_clicked();
        assert_eq!(buffer_text(&source), text);
        win.close();
    }

    #[test]
    #[ignore = "requires a local GTK display"]
    fn native_loot_filter_rule_continue_toggle_is_reflected_and_byte_exact() {
        gtk::init().unwrap();
        fn widgets(w: &gtk::Widget) -> Vec<gtk::Widget> {
            let mut out = vec![w.clone()];
            let mut child = w.first_child();
            while let Some(c) = child {
                out.extend(widgets(&c));
                child = c.next_sibling();
            }
            out
        }
        fn named(all: &[gtk::Widget], name: &str) -> gtk::Widget {
            all.iter()
                .find(|w| w.widget_name() == name)
                .unwrap_or_else(|| panic!("missing widget {name}"))
                .clone()
        }
        fn button(all: &[gtk::Widget], label: &str) -> gtk::Button {
            all.iter()
                .filter_map(|w| w.downcast_ref::<gtk::Button>())
                .find(|b| b.label().as_deref() == Some(label))
                .unwrap_or_else(|| panic!("missing button {label}"))
                .clone()
        }
        let win = gtk::ApplicationWindow::builder()
            .default_width(1076)
            .default_height(766)
            .build();
        let view = page(
            &win,
            &catalog::default_release(),
            Rc::new(RefCell::new(Value::Null)),
        );
        win.set_child(Some(&view));
        win.present();
        let all = widgets(view.upcast_ref());
        let source = all
            .iter()
            .filter_map(|w| w.downcast_ref::<gtk::TextView>())
            .next()
            .unwrap()
            .clone();
        let original = "Show\n    BaseType == \"Clasped Sceptre\"\nHide\n";
        source.buffer().set_text(original);
        button(&all, "Rule tools").emit_clicked();
        // The first rule is terminal, so the form reflects "Stop here".
        let cont = named(&all, "filter-rule-continue")
            .downcast::<gtk::DropDown>()
            .unwrap();
        assert_eq!(cont.selected(), 2);
        cont.set_selected(1);
        button(&all, "Apply rule conditions").emit_clicked();
        let text = buffer_text(&source);
        let doc = filters::Document::parse(&text);
        assert_eq!(doc.blocks().len(), 2);
        assert!(doc.blocks()[0].continues);
        assert!(!doc.blocks()[1].continues);
        assert!(text.contains("    BaseType == \"Clasped Sceptre\"\n    Continue\n"));
        assert!(text.ends_with("Hide\n"));
        // After the refresh the form reflects the new continuation state.
        let cont = named(&all, "filter-rule-continue")
            .downcast::<gtk::DropDown>()
            .unwrap();
        assert_eq!(cont.selected(), 1);
        // Toggling back removes only the Continue line: byte-exact restore.
        cont.set_selected(2);
        button(&all, "Apply rule conditions").emit_clicked();
        assert_eq!(buffer_text(&source), original);
        let doc = filters::Document::parse(&buffer_text(&source));
        assert!(!doc.blocks()[0].continues);
        win.close();
    }

    #[test]
    #[ignore = "requires a local GTK display"]
    fn native_loot_filter_rule_droplevel_and_sockets_are_typed_and_reflected() {
        gtk::init().unwrap();
        fn widgets(w: &gtk::Widget) -> Vec<gtk::Widget> {
            let mut out = vec![w.clone()];
            let mut child = w.first_child();
            while let Some(c) = child {
                out.extend(widgets(&c));
                child = c.next_sibling();
            }
            out
        }
        fn named(all: &[gtk::Widget], name: &str) -> gtk::Widget {
            all.iter()
                .find(|w| w.widget_name() == name)
                .unwrap_or_else(|| panic!("missing widget {name}"))
                .clone()
        }
        fn button(all: &[gtk::Widget], label: &str) -> gtk::Button {
            all.iter()
                .filter_map(|w| w.downcast_ref::<gtk::Button>())
                .find(|b| b.label().as_deref() == Some(label))
                .unwrap_or_else(|| panic!("missing button {label}"))
                .clone()
        }
        let win = gtk::ApplicationWindow::builder()
            .default_width(1076)
            .default_height(766)
            .build();
        let view = page(
            &win,
            &catalog::default_release(),
            Rc::new(RefCell::new(Value::Null)),
        );
        win.set_child(Some(&view));
        win.present();
        let all = widgets(view.upcast_ref());
        let source = all
            .iter()
            .filter_map(|w| w.downcast_ref::<gtk::TextView>())
            .next()
            .unwrap()
            .clone();
        source
            .buffer()
            .set_text("Show\n    BaseType == \"Clasped Sceptre\"\nHide\n");
        button(&all, "Rule tools").emit_clicked();
        // Set DropLevel >= 70 and Sockets >= 4 through the typed controls.
        let dl_mode = named(&all, "filter-rule-droplevel-mode")
            .downcast::<gtk::DropDown>()
            .unwrap();
        dl_mode.set_selected(1); // Set
        let dl_op = named(&all, "filter-rule-droplevel-op")
            .downcast::<gtk::DropDown>()
            .unwrap();
        dl_op.set_selected(0); // >=
        let dl_value = named(&all, "filter-rule-droplevel")
            .downcast::<gtk::SpinButton>()
            .unwrap();
        dl_value.set_value(70.);
        let sk_mode = named(&all, "filter-rule-sockets-mode")
            .downcast::<gtk::DropDown>()
            .unwrap();
        sk_mode.set_selected(1);
        let sk_op = named(&all, "filter-rule-sockets-op")
            .downcast::<gtk::DropDown>()
            .unwrap();
        sk_op.set_selected(0);
        let sk_value = named(&all, "filter-rule-sockets")
            .downcast::<gtk::SpinButton>()
            .unwrap();
        sk_value.set_value(4.);
        button(&all, "Apply rule conditions").emit_clicked();
        let text = buffer_text(&source);
        let doc = filters::Document::parse(&text);
        assert_eq!(doc.blocks().len(), 2);
        assert!(text.contains("DropLevel >= 70"));
        assert!(text.contains("Sockets >= 4"));
        assert!(text.contains("BaseType == \"Clasped Sceptre\""));
        // The form reflects the written-back values after the refresh.
        let dl_mode = named(&all, "filter-rule-droplevel-mode")
            .downcast::<gtk::DropDown>()
            .unwrap();
        assert_eq!(dl_mode.selected(), 1);
        let dl_value = named(&all, "filter-rule-droplevel")
            .downcast::<gtk::SpinButton>()
            .unwrap();
        assert_eq!(dl_value.value_as_int(), 70);
        let sk_value = named(&all, "filter-rule-sockets")
            .downcast::<gtk::SpinButton>()
            .unwrap();
        assert_eq!(sk_value.value_as_int(), 4);
        // Removing DropLevel through the typed control leaves Sockets intact.
        let dl_mode = named(&all, "filter-rule-droplevel-mode")
            .downcast::<gtk::DropDown>()
            .unwrap();
        dl_mode.set_selected(2); // Remove
        button(&all, "Apply rule conditions").emit_clicked();
        let text = buffer_text(&source);
        assert!(!text.contains("DropLevel"));
        assert!(text.contains("Sockets >= 4"));
        assert!(text.contains("BaseType == \"Clasped Sceptre\""));
        win.close();
    }

    #[test]
    #[ignore = "requires a local GTK display"]
    fn native_loot_filter_preview_evaluates_area_level_visibility() {
        gtk::init().unwrap();
        fn named(all: &[gtk::Widget], name: &str) -> gtk::Widget {
            all.iter()
                .find(|w| w.widget_name() == name)
                .unwrap_or_else(|| panic!("missing widget {name}"))
                .clone()
        }
        fn widgets(w: &gtk::Widget) -> Vec<gtk::Widget> {
            let mut out = vec![w.clone()];
            let mut child = w.first_child();
            while let Some(c) = child {
                out.extend(widgets(&c));
                child = c.next_sibling();
            }
            out
        }
        fn button(all: &[gtk::Widget], label: &str) -> gtk::Button {
            all.iter()
                .filter_map(|w| w.downcast_ref::<gtk::Button>())
                .find(|b| b.label().as_deref() == Some(label))
                .unwrap_or_else(|| panic!("missing button {label}"))
                .clone()
        }
        let win = gtk::ApplicationWindow::builder()
            .default_width(1076)
            .default_height(766)
            .build();
        let view = page(
            &win,
            &catalog::default_release(),
            Rc::new(RefCell::new(Value::Null)),
        );
        win.set_child(Some(&view));
        win.present();
        let all = widgets(view.upcast_ref());
        let source = all
            .iter()
            .filter_map(|w| w.downcast_ref::<gtk::TextView>())
            .next()
            .unwrap()
            .clone();
        source
            .buffer()
            .set_text("Show\n    BaseType == \"Clasped Sceptre\"\n    AreaLevel >= 65\n");
        let base = named(&all, "filter-preview-base")
            .downcast::<gtk::Entry>()
            .unwrap();
        base.set_text("Clasped Sceptre");
        // Area level is optional now: enable it explicitly so the supplied
        // value — not an unknown field — decides the verdict.
        named(&all, "filter-preview-arealevel-set")
            .downcast::<gtk::CheckButton>()
            .unwrap()
            .set_active(true);
        let area = named(&all, "filter-preview-arealevel")
            .downcast::<gtk::SpinButton>()
            .unwrap();
        let status = named(&all, "filter-panel-status")
            .downcast::<gtk::Label>()
            .unwrap();
        // The supplied area level decides the verdict; nothing is guessed.
        area.set_value(70.);
        button(&all, "Preview this item").emit_clicked();
        assert!(
            status.text().contains("Show from rule at line 1"),
            "unexpected status: {:?}",
            status.text()
        );
        area.set_value(60.);
        button(&all, "Preview this item").emit_clicked();
        assert!(
            status.text().contains("No modeled rule matched"),
            "unexpected status: {:?}",
            status.text()
        );
        win.close();
    }

    #[test]
    #[ignore = "requires a local GTK display"]
    fn native_loot_filter_retention_tier_conditions_apply_and_reflect() {
        gtk::init().unwrap();
        fn widgets(w: &gtk::Widget) -> Vec<gtk::Widget> {
            let mut out = vec![w.clone()];
            let mut child = w.first_child();
            while let Some(c) = child {
                out.extend(widgets(&c));
                child = c.next_sibling();
            }
            out
        }
        fn named(all: &[gtk::Widget], name: &str) -> gtk::Widget {
            all.iter()
                .find(|w| w.widget_name() == name)
                .unwrap_or_else(|| panic!("missing widget {name}"))
                .clone()
        }
        fn button(all: &[gtk::Widget], label: &str) -> gtk::Button {
            all.iter()
                .filter_map(|w| w.downcast_ref::<gtk::Button>())
                .find(|b| b.label().as_deref() == Some(label))
                .unwrap_or_else(|| panic!("missing button {label}"))
                .clone()
        }
        let win = gtk::ApplicationWindow::builder()
            .default_width(1076)
            .default_height(766)
            .build();
        let view = page(
            &win,
            &catalog::default_release(),
            Rc::new(RefCell::new(Value::Null)),
        );
        win.set_child(Some(&view));
        win.present();
        let all = widgets(view.upcast_ref());
        let source = all
            .iter()
            .filter_map(|w| w.downcast_ref::<gtk::TextView>())
            .next()
            .unwrap()
            .clone();
        source
            .buffer()
            .set_text("Show\n    BaseType == \"Clasped Sceptre\"\nHide\n");
        button(&all, "Rule tools").emit_clicked();
        // A retention-tier numeric condition and a boolean condition together.
        let gl_mode = named(&all, "filter-rule-gemlevel-mode")
            .downcast::<gtk::DropDown>()
            .unwrap();
        gl_mode.set_selected(1); // Set
        let gl_op = named(&all, "filter-rule-gemlevel-op")
            .downcast::<gtk::DropDown>()
            .unwrap();
        gl_op.set_selected(0); // >=
        let gl_value = named(&all, "filter-rule-gemlevel")
            .downcast::<gtk::SpinButton>()
            .unwrap();
        gl_value.set_value(25.);
        let vaal = named(&all, "filter-rule-isvaalunique")
            .downcast::<gtk::DropDown>()
            .unwrap();
        vaal.set_selected(1); // True
        button(&all, "Apply rule conditions").emit_clicked();
        let text = buffer_text(&source);
        let doc = filters::Document::parse(&text);
        assert_eq!(doc.blocks().len(), 2);
        assert!(text.contains("GemLevel >= 25"));
        assert!(text.contains("IsVaalUnique True"));
        assert!(text.contains("BaseType == \"Clasped Sceptre\""));
        // Both reflect after the refresh.
        let gl_mode = named(&all, "filter-rule-gemlevel-mode")
            .downcast::<gtk::DropDown>()
            .unwrap();
        assert_eq!(gl_mode.selected(), 1);
        let gl_value = named(&all, "filter-rule-gemlevel")
            .downcast::<gtk::SpinButton>()
            .unwrap();
        assert_eq!(gl_value.value_as_int(), 25);
        let vaal = named(&all, "filter-rule-isvaalunique")
            .downcast::<gtk::DropDown>()
            .unwrap();
        assert_eq!(vaal.selected(), 1);
        // Removing GemLevel leaves the boolean condition intact.
        let gl_mode = named(&all, "filter-rule-gemlevel-mode")
            .downcast::<gtk::DropDown>()
            .unwrap();
        gl_mode.set_selected(2); // Remove
        button(&all, "Apply rule conditions").emit_clicked();
        let text = buffer_text(&source);
        assert!(!text.contains("GemLevel"));
        assert!(text.contains("IsVaalUnique True"));
        assert!(text.contains("BaseType == \"Clasped Sceptre\""));
        win.close();
    }

    #[test]
    #[ignore = "requires a local GTK display"]
    fn native_loot_filter_rule_numeric_conditions_above_100_reflect_and_write_back() {
        gtk::init().unwrap();
        fn widgets(w: &gtk::Widget) -> Vec<gtk::Widget> {
            let mut out = vec![w.clone()];
            let mut child = w.first_child();
            while let Some(c) = child {
                out.extend(widgets(&c));
                child = c.next_sibling();
            }
            out
        }
        fn named(all: &[gtk::Widget], name: &str) -> gtk::Widget {
            all.iter()
                .find(|w| w.widget_name() == name)
                .unwrap_or_else(|| panic!("missing widget {name}"))
                .clone()
        }
        fn button(all: &[gtk::Widget], label: &str) -> gtk::Button {
            all.iter()
                .filter_map(|w| w.downcast_ref::<gtk::Button>())
                .find(|b| b.label().as_deref() == Some(label))
                .unwrap_or_else(|| panic!("missing button {label}"))
                .clone()
        }
        let win = gtk::ApplicationWindow::builder()
            .default_width(1076)
            .default_height(766)
            .build();
        let view = page(
            &win,
            &catalog::default_release(),
            Rc::new(RefCell::new(Value::Null)),
        );
        win.set_child(Some(&view));
        win.present();
        let all = widgets(view.upcast_ref());
        let source = all
            .iter()
            .filter_map(|w| w.downcast_ref::<gtk::TextView>())
            .next()
            .unwrap()
            .clone();
        // StackSize (0..1000) and the defensive stats (0..65535) carry values
        // above the old hardcoded reflect cap of 100. They must reflect into the
        // widgets' real adjustment bounds and write back exactly.
        source
            .buffer()
            .set_text("Show\n    StackSize >= 250\n    BaseArmour >= 1200\n");
        button(&all, "Rule tools").emit_clicked();
        let ss_mode = named(&all, "filter-rule-stacksize-mode")
            .downcast::<gtk::DropDown>()
            .unwrap();
        assert_eq!(
            ss_mode.selected(),
            1,
            "StackSize >= 250 must reflect as Set, not be capped at the old 100 limit"
        );
        let ss_value = named(&all, "filter-rule-stacksize")
            .downcast::<gtk::SpinButton>()
            .unwrap();
        assert_eq!(ss_value.value_as_int(), 250);
        let ba_mode = named(&all, "filter-rule-basearmour-mode")
            .downcast::<gtk::DropDown>()
            .unwrap();
        assert_eq!(ba_mode.selected(), 1);
        let ba_value = named(&all, "filter-rule-basearmour")
            .downcast::<gtk::SpinButton>()
            .unwrap();
        assert_eq!(ba_value.value_as_int(), 1200);
        // Applying writes the exact values back into the source.
        button(&all, "Apply rule conditions").emit_clicked();
        let text = buffer_text(&source);
        assert!(
            text.contains("StackSize >= 250"),
            "unexpected source: {text:?}"
        );
        assert!(
            text.contains("BaseArmour >= 1200"),
            "unexpected source: {text:?}"
        );
        win.close();
    }

    #[test]
    #[ignore = "requires a local GTK display"]
    fn native_loot_filter_preview_optional_fields_fail_closed_until_set() {
        gtk::init().unwrap();
        fn widgets(w: &gtk::Widget) -> Vec<gtk::Widget> {
            let mut out = vec![w.clone()];
            let mut child = w.first_child();
            while let Some(c) = child {
                out.extend(widgets(&c));
                child = c.next_sibling();
            }
            // GtkExpander keeps its content in a bin child that the container
            // first_child() walk does not enumerate, so follow it explicitly to
            // reach the optional preview conditions inside the expander.
            if let Some(exp) = w.downcast_ref::<gtk::Expander>()
                && let Some(c) = exp.child()
            {
                out.extend(widgets(&c));
            }
            out
        }
        fn named(all: &[gtk::Widget], name: &str) -> gtk::Widget {
            all.iter()
                .find(|w| w.widget_name() == name)
                .unwrap_or_else(|| panic!("missing widget {name}"))
                .clone()
        }
        fn button(all: &[gtk::Widget], label: &str) -> gtk::Button {
            all.iter()
                .filter_map(|w| w.downcast_ref::<gtk::Button>())
                .find(|b| b.label().as_deref() == Some(label))
                .unwrap_or_else(|| panic!("missing button {label}"))
                .clone()
        }
        let win = gtk::ApplicationWindow::builder()
            .default_width(1076)
            .default_height(766)
            .build();
        let view = page(
            &win,
            &catalog::default_release(),
            Rc::new(RefCell::new(Value::Null)),
        );
        win.set_child(Some(&view));
        win.present();
        let all = widgets(view.upcast_ref());
        let source = all
            .iter()
            .filter_map(|w| w.downcast_ref::<gtk::TextView>())
            .next()
            .unwrap()
            .clone();
        // One rule that needs both a boolean and a retention numeric.
        source.buffer().set_text(
            "Show\n    BaseType == \"Clasped Sceptre\"\n    Corrupted True\n    BaseArmour >= 100\n",
        );
        let base = named(&all, "filter-preview-base")
            .downcast::<gtk::Entry>()
            .unwrap();
        base.set_text("Clasped Sceptre");
        let status = named(&all, "filter-panel-status")
            .downcast::<gtk::Label>()
            .unwrap();
        let preview = button(&all, "Preview this item");
        // Booleans now default to Unknown and the numeric is unset, so the rule
        // cannot be resolved: the preview fails closed instead of guessing the
        // item is "not corrupted" (the old fail-open default).
        preview.emit_clicked();
        assert!(
            status.text().contains("Undetermined"),
            "unknown fields must be indeterminate, got {:?}",
            status.text()
        );
        // Supplying the boolean still leaves the unset armour unknown.
        let corrupted = named(&all, "filter-preview-corrupted")
            .downcast::<gtk::DropDown>()
            .unwrap();
        corrupted.set_selected(1); // True
        preview.emit_clicked();
        assert!(
            status.text().contains("Undetermined"),
            "unset BaseArmour must stay indeterminate, got {:?}",
            status.text()
        );
        // Setting the armour to a matching value resolves the rule to Show.
        let ba_set = named(&all, "filter-preview-base_armour-set")
            .downcast::<gtk::CheckButton>()
            .unwrap();
        ba_set.set_active(true);
        let ba_spin = named(&all, "filter-preview-base_armour")
            .downcast::<gtk::SpinButton>()
            .unwrap();
        ba_spin.set_value(150.);
        preview.emit_clicked();
        assert!(
            status.text().contains("Show from rule at line 1"),
            "corrupted + armour>=100 should Show, got {:?}",
            status.text()
        );
        // Below the threshold the rule no longer matches.
        ba_spin.set_value(50.);
        preview.emit_clicked();
        assert!(
            status.text().contains("No modeled rule matched"),
            "armour 50 < 100 should not match, got {:?}",
            status.text()
        );
        win.close();
    }

    #[test]
    #[ignore = "requires a local GTK display"]
    fn native_loot_filter_preview_unknown_distinct_from_false_and_unset_conditions() {
        gtk::init().unwrap();
        fn widgets(w: &gtk::Widget) -> Vec<gtk::Widget> {
            let mut out = vec![w.clone()];
            let mut child = w.first_child();
            while let Some(c) = child {
                out.extend(widgets(&c));
                child = c.next_sibling();
            }
            // Follow the expander's bin child so the optional conditions inside
            // it are reachable, matching the fail-closed preview test.
            if let Some(exp) = w.downcast_ref::<gtk::Expander>()
                && let Some(c) = exp.child()
            {
                out.extend(widgets(&c));
            }
            out
        }
        fn named(all: &[gtk::Widget], name: &str) -> gtk::Widget {
            all.iter()
                .find(|w| w.widget_name() == name)
                .unwrap_or_else(|| panic!("missing widget {name}"))
                .clone()
        }
        fn button(all: &[gtk::Widget], label: &str) -> gtk::Button {
            all.iter()
                .filter_map(|w| w.downcast_ref::<gtk::Button>())
                .find(|b| b.label().as_deref() == Some(label))
                .unwrap_or_else(|| panic!("missing button {label}"))
                .clone()
        }
        let win = gtk::ApplicationWindow::builder()
            .default_width(1076)
            .default_height(766)
            .build();
        let view = page(
            &win,
            &catalog::default_release(),
            Rc::new(RefCell::new(Value::Null)),
        );
        win.set_child(Some(&view));
        win.present();
        let all = widgets(view.upcast_ref());
        let source = all
            .iter()
            .filter_map(|w| w.downcast_ref::<gtk::TextView>())
            .next()
            .unwrap()
            .clone();
        named(&all, "filter-preview-base")
            .downcast::<gtk::Entry>()
            .unwrap()
            .set_text("Clasped Sceptre");
        let status = named(&all, "filter-panel-status")
            .downcast::<gtk::Label>()
            .unwrap();
        let preview = button(&all, "Preview this item");
        let corrupted = named(&all, "filter-preview-corrupted")
            .downcast::<gtk::DropDown>()
            .unwrap();
        let rarity = named(&all, "filter-preview-rarity")
            .downcast::<gtk::DropDown>()
            .unwrap();
        let ilv_set = named(&all, "filter-preview-itemlevel-set")
            .downcast::<gtk::CheckButton>()
            .unwrap();
        let ilv = named(&all, "filter-preview-itemlevel")
            .downcast::<gtk::SpinButton>()
            .unwrap();

        // A boolean left Unknown is indeterminate; an explicit False is a
        // decisive non-match; True matches. Unknown is never silently False.
        source
            .buffer()
            .set_text("Show\n    BaseType == \"Clasped Sceptre\"\n    Corrupted True\n");
        preview.emit_clicked();
        assert!(
            status.text().contains("Undetermined"),
            "unknown corrupted must be indeterminate, got {:?}",
            status.text()
        );
        corrupted.set_selected(2); // False
        preview.emit_clicked();
        assert!(
            status.text().contains("No modeled rule matched"),
            "explicit False must be a decisive non-match, got {:?}",
            status.text()
        );
        corrupted.set_selected(1); // True
        preview.emit_clicked();
        assert!(
            status.text().contains("Show from rule at line 1"),
            "True must match, got {:?}",
            status.text()
        );

        // A rule that depends on rarity stays indeterminate while rarity is
        // Unknown and resolves once a rarity is stated. Each rule only reads the
        // fields it names, so an earlier scenario's state cannot leak in.
        source
            .buffer()
            .set_text("Show\n    BaseType == \"Clasped Sceptre\"\n    Rarity Magic\n");
        rarity.set_selected(0); // Unknown
        preview.emit_clicked();
        assert!(
            status.text().contains("Undetermined"),
            "unknown rarity must be indeterminate, got {:?}",
            status.text()
        );
        rarity.set_selected(2); // Magic
        preview.emit_clicked();
        assert!(
            status.text().contains("Show from rule at line 1"),
            "stated Magic rarity must match, got {:?}",
            status.text()
        );

        // The same fail-closed behaviour for an unset item level.
        source
            .buffer()
            .set_text("Show\n    BaseType == \"Clasped Sceptre\"\n    ItemLevel >= 50\n");
        preview.emit_clicked();
        assert!(
            status.text().contains("Undetermined"),
            "unset item level must be indeterminate, got {:?}",
            status.text()
        );
        ilv_set.set_active(true);
        ilv.set_value(60.);
        preview.emit_clicked();
        assert!(
            status.text().contains("Show from rule at line 1"),
            "item level 60 >= 50 must match, got {:?}",
            status.text()
        );
        win.close();
    }

    #[test]
    #[ignore = "requires a local GTK display"]
    fn native_review_build_overlay_applies_only_after_review_and_can_remove_it() {
        gtk::init().unwrap();
        fn widgets(w: &gtk::Widget) -> Vec<gtk::Widget> {
            let mut out = vec![w.clone()];
            let mut child = w.first_child();
            while let Some(c) = child {
                out.extend(widgets(&c));
                child = c.next_sibling();
            }
            out
        }
        let win = gtk::ApplicationWindow::builder()
            .default_width(1280)
            .default_height(800)
            .build();
        let active = Rc::new(RefCell::new(serde_json::json!({"items":[
            {"name":"Bone Wand", "slot":"main", "rarity":"Rare"},
            {"name":"Clasped Sceptre", "slot":"off", "rarity":"Base target"},
            {"name":"Bones of Ullr", "slot":"boots", "rarity":"Unique"}
        ]})));
        let view = page(&win, &catalog::default_release(), active.clone());
        win.set_child(Some(&view));
        win.present();
        let all = widgets(view.upcast_ref());
        let by_name = |name| {
            all.iter()
                .find(|widget| widget.widget_name() == name)
                .unwrap()
        };
        let tabs = by_name("filter-root-tabs")
            .downcast_ref::<gtk::Notebook>()
            .unwrap();
        let action = |name| by_name(name).downcast_ref::<gtk::Button>().unwrap();
        let source = all
            .iter()
            .find_map(|widget| widget.downcast_ref::<gtk::TextView>())
            .unwrap();
        let live_before = "\u{feff}# own rule\r\nHide\r\n    Rarity Normal\r\n";
        source.buffer().set_text(live_before);
        assert_eq!(buffer_text(source), live_before);
        let review = action("review-build-bases");
        let apply = action("apply-build-filter-overlay");
        let before = by_name("Current managed block")
            .downcast_ref::<gtk::TextView>()
            .unwrap();
        let after = by_name("Proposed managed block")
            .downcast_ref::<gtk::TextView>()
            .unwrap();
        let message = by_name("build-filter-overlay-status")
            .downcast_ref::<gtk::Label>()
            .unwrap();
        review.emit_clicked();
        assert_eq!(tabs.current_page(), Some(2));
        assert_eq!(buffer_text(source), live_before);
        assert_eq!(buffer_text(before), "(none)");
        assert!(buffer_text(after).contains("Bone Wand"));
        assert!(buffer_text(after).contains("Clasped Sceptre"));
        assert!(!buffer_text(after).contains("Bones of Ullr"));
        let reasons = by_name("Build target reasons")
            .downcast_ref::<gtk::TextView>()
            .unwrap();
        assert!(buffer_text(reasons).contains("Bone Wand · Main hand"));
        assert!(buffer_text(reasons).contains("Clasped Sceptre · Off hand"));
        let proposed = buffer_text(after);
        assert!(proposed.contains("    PlayEffect Cyan\r\n"));
        assert!(proposed.contains("    MinimapIcon 1 Cyan Triangle\r\n"));
        let changed = format!("{live_before}\r\n# unrelated edit");
        source.buffer().set_text(&changed);
        apply.emit_clicked();
        assert!(message.text().contains("changed"));
        assert_eq!(buffer_text(source), changed);
        review.emit_clicked();
        let previous_build = active.borrow().clone();
        // A change in the reviewed slot is stale even when the name set (and generated bytes) matches.
        active.borrow_mut()["items"][0]["slot"] = "off".into();
        apply.emit_clicked();
        assert!(message.text().contains("changed"));
        assert_eq!(buffer_text(source), changed);
        *active.borrow_mut() = previous_build.clone();
        review.emit_clicked();
        *active.borrow_mut() = Value::Null;
        apply.emit_clicked();
        assert!(message.text().contains("changed"));
        assert_eq!(buffer_text(source), changed);
        *active.borrow_mut() = previous_build;
        review.emit_clicked();
        apply.emit_clicked();
        let derived = buffer_text(source);
        assert_eq!(tabs.current_page(), Some(0));
        assert!(derived.starts_with(&format!("\u{feff}{BEGIN}\r\n")));
        assert!(derived.ends_with(changed.trim_start_matches('\u{feff}')));
        review.emit_clicked();
        assert!(!apply.is_sensitive(), "same overlay is already present");
        let remove = all
            .iter()
            .filter_map(|w| w.downcast_ref::<gtk::Button>())
            .find(|b| b.label().as_deref() == Some("Preview removal"))
            .unwrap();
        remove.emit_clicked();
        assert!(buffer_text(before).contains("Clasped Sceptre"));
        assert!(buffer_text(reasons).is_empty());
        assert_eq!(buffer_text(after), "(remove this block)");
        assert_eq!(buffer_text(source), derived);
        apply.emit_clicked();
        assert_eq!(buffer_text(source), changed, "remove only managed bytes");
        win.close();
    }

    #[test]
    fn exact_target_reasons_group_slots_without_expanding_eligible_bases() {
        let names = ["Amethyst Ring", "Ultimate Life Flask", "Bone Wand"]
            .map(str::to_owned)
            .into_iter()
            .collect();
        let model = serde_json::json!({"items":[
            {"name":"Amethyst Ring","slot":"ring2","rarity":"Rare"},
            {"name":"Amethyst Ring","slot":"ring2","rarity":"Rare"},
            {"name":"Amethyst Ring","slot":"ring1","rarity":"Base target"},
            {"name":"Ultimate Life Flask","slot":"life_flask","rarity":"Rare"},
            {"name":"Bone Wand","slot":"main","rarity":"Unique"},
            {"name":"bone wand","slot":"main","rarity":"Rare"},
            {"name":"Gleaming Ring","slot":"ring1","rarity":"Rare"}
        ]});
        let reasons = target_slots(&model, &names);
        assert_eq!(reasons.len(), 1);
        assert_eq!(
            reasons["Amethyst Ring"],
            ["Ring 1", "Ring 2"].into_iter().collect()
        );
    }

    #[test]
    fn canonical_no_unique_duplicates_or_flasks() {
        let names = catalog::base_names(&catalog::default_release()).unwrap();
        let t = targets(&calc::planned(), &names);
        for expected in ["Clasped Sceptre", "Bone Wand", "Amethyst Ring"] {
            assert!(t.contains(expected));
        }
        for invalid in ["Apex Cleaver", "Bones of Ullr", "Ultimate Life Flask"] {
            assert!(!t.contains(invalid));
        }
        assert!(targets(&Value::Null, &names).is_empty());
    }
}
