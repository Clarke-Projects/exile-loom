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

const BEGIN: &str = "# BEGIN NATIVE BUILD TARGETS";
const END: &str = "# END NATIVE BUILD TARGETS";
const MAX_BYTES: usize = 2_000_000;
pub type Active = Rc<RefCell<Value>>;

fn targets(m: &Value, names: &BTreeSet<String>) -> BTreeSet<String> {
    m["items"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|r| {
            let n = r["name"].as_str()?;
            let slot = r["slot"].as_str()?;
            // Flask and charm rules already have dedicated baseline economy handling.
            if !matches!(
                slot,
                "main"
                    | "off"
                    | "head"
                    | "body"
                    | "amulet"
                    | "ring1"
                    | "ring2"
                    | "gloves"
                    | "boots"
                    | "belt"
            ) || !matches!(r["rarity"].as_str(), Some("Rare" | "Base target"))
                || !names.contains(n)
                || n.contains(['"', '\n', '\r'])
            {
                return None;
            }
            Some(n.to_owned())
        })
        .collect()
}

/// Preserve unrelated bytes verbatim, including leading BOM. Replace only this
/// feature's marked block. Match craftable bases, not identified affixes or uniques.
fn derive(src: &str, names: &BTreeSet<String>) -> Result<String, &'static str> {
    if names.is_empty() {
        return Err("The active build has no verified rare equipment bases.");
    }
    let clean = src.strip_prefix('\u{feff}').unwrap_or(src);
    let mut markers = Vec::new();
    let mut at = 0;
    for l in clean.split_inclusive('\n') {
        match l.trim_end_matches(['\r', '\n']) {
            BEGIN => markers.push((true, at, at + l.len())),
            END => markers.push((false, at, at + l.len())),
            _ => {}
        }
        at += l.len();
    }
    let eol = if clean.contains("\r\n") { "\r\n" } else { "\n" };
    let mut body = Vec::new();
    body.push(BEGIN.into());
    for name in names {
        body.push("Show".into());
        body.push(format!("    BaseType == \"{name}\""));
        body.extend(
            [
                "    Rarity Normal Magic Rare",
                "    Corrupted False",
                "    Mirrored False",
                "    SetFontSize 45",
                "    SetTextColor 175 244 255 255",
                "    SetBorderColor 89 221 247 255",
                "    SetBackgroundColor 9 37 53 239",
                "    MinimapIcon 1 Cyan Triangle",
                "    PlayEffect Cyan",
                "",
            ]
            .map(str::to_owned),
        );
    }
    body.push(END.into());
    body.push(String::new());
    let prefix = body.join(eol);
    let rest = match markers.as_slice() {
        [] => clean.to_owned(),
        [(true, start, _), (false, _, end)] => format!("{}{}", &clean[..*start], &clean[*end..]),
        _ => {
            return Err(
                "The planner rule markers are incomplete or duplicated. Repair them before deriving targets.",
            );
        }
    };
    Ok(format!(
        "{}{prefix}{rest}",
        if clean.len() == src.len() {
            ""
        } else {
            "\u{feff}"
        }
    ))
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
    page.append(&label("Open a local filter, check its rules, or add exact craftable bases from the active build. Export to a new file to try it in game; this editor never installs a filter automatically."));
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
    let check = gtk::Button::with_label("Check rules");
    let add = gtk::Button::with_label("Add build bases");
    let visual = gtk::Button::with_label("Rule tools");
    let save = gtk::Button::with_label("Export copy");
    let restore = gtk::Button::with_label("Revert edits");
    for w in [&open, &check, &add, &visual, &save, &restore] {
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
        "No filter loaded. Open a .filter file, add build bases, or click here to type a rule.",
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
        crate::filter_controls::panel(win, names.clone(), source.clone(), apply);
    tools_shell.set_widget_name("filter-rule-tools-tab");
    let root_tabs = gtk::Notebook::new();
    root_tabs.set_widget_name("filter-root-tabs");
    root_tabs.set_vexpand(true);
    root_tabs.append_page(&split, Some(&gtk::Label::new(Some("Filter editor"))));
    root_tabs.append_page(&tools_shell, Some(&gtk::Label::new(Some("Rule tools"))));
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
        let (n, s, src, set, l, e, dirty) = (
            names.clone(),
            status.clone(),
            source.clone(),
            set.clone(),
            log.clone(),
            editor.clone(),
            dirty.clone(),
        );
        add.connect_clicked(move |_| {
            let t=targets(&active.borrow(),&n);
            let initial=src();
            match derive(&initial,&t) {
                Ok(x) if x.len()<=MAX_BYTES=>{
                    if x!=initial {
                        let adjustment=e.buffer();
                        set(&x,true);
                        let mut start=adjustment.start_iter();
                        e.scroll_to_iter(&mut start,0.0,false,0.0,0.0);
                    }
                    lint(&x,&n,&s,&l);
                    if dirty.get() {s.set_text(&format!("{} verified rare base targets at the top. Cyan labels, minimap markers and beams; existing rules preserved below.",t.len()));}
                },
                Ok(_)=>s.set_text("The derived filter would exceed the 2 MB limit."),
                Err(e)=>s.set_text(e),
            }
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
        assert_eq!(root_tabs.n_pages(), 2);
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
