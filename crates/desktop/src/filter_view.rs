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
fn lint(text: &str, names: &BTreeSet<String>, info: &gtk::Label, log: &gtk::TextView) -> bool {
    if text.len() > MAX_BYTES {
        info.set_text("Filter exceeds the 2 MB local editor limit.");
        log.buffer().set_text("");
        return false;
    }
    let document = Document::parse(text);
    let all = document.lint(|n| names.contains(n));
    let (errors, warnings) = count_fmt(&all);
    info.set_text(&format!(
        "{} rules · {errors} errors · {warnings} warnings. A local lint is not game validation.",
        document.blocks().len()
    ));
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
    log.buffer().set_text(&lines.join("\n"));
    errors == 0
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
    page.append(&status);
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
    split.set_start_child(Some(&scrolled(&editor)));
    split.set_end_child(Some(&detail));
    split.set_shrink_start_child(false);
    split.set_shrink_end_child(false);
    page.append(&split);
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
        editor.buffer().connect_changed(move |_| {
            if !update.get() {
                manual.set(true);
                dirty.set(true);
                restore.set_sensitive(true);
                status.set_text("Edited · check rules before exporting.");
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
    {
        let (w, n, s, l, src, set) = (
            win.downgrade(),
            names.clone(),
            status.clone(),
            log.clone(),
            source.clone(),
            set.clone(),
        );
        visual.connect_clicked(move |_| {
            if let Some(w) = w.upgrade() {
                let all = n.clone();
                let (s, l, n, set) = (s.clone(), l.clone(), n.clone(), set.clone());
                let apply = Rc::new(move |t: String| {
                    if t.len() > MAX_BYTES {
                        s.set_text("Draft would exceed the 2 MB local editor limit.");
                        return;
                    }
                    set(&t, true);
                    lint(&t, &n, &s, &l);
                });
                crate::filter_controls::open(&w, all, src.clone(), apply);
            }
        });
    }
    {
        let (w, e, n, s, set, d, o, l, info) = (
            win.downgrade(),
            editor.clone(),
            names.clone(),
            status.clone(),
            set.clone(),
            dirty.clone(),
            original.clone(),
            log.clone(),
            note.clone(),
        );
        open.connect_clicked(move |_| {
            if d.get(){s.set_text("Export or revert your edits before opening another filter.");return;}
            let Some(w)=w.upgrade() else{return};
            let (n,s,set,o,l,info,e,d)=(n.clone(),s.clone(),set.clone(),o.clone(),l.clone(),info.clone(),e.clone(),d.clone());
            dialog("Open a local loot filter").open(Some(&w),None::<&gtk::gio::Cancellable>,move |result| match result {
                Ok(f)=>match f.path().ok_or_else(||"Select a local file.".into()).and_then(|p| read_local(&p).map(|t|(p,t))){
                    Ok((p,t))=>{
                        if d.get(){s.set_text("New edits were made while the picker was open. Export or revert them first.");return;}
                        set(&t,false);*o.borrow_mut()=t.clone();
                        info.set_text(&format!("Opened {} · source is not modified.",p.file_name().unwrap_or_default().to_string_lossy()));
                        lint(&t,&n,&s,&l);e.grab_focus();
                    },
                    Err(error)=>s.set_text(&error.to_string()),
                },
                Err(e) if e.matches(gtk::DialogError::Dismissed)=>{},
                Err(e)=>s.set_text(&e.to_string())
            });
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
