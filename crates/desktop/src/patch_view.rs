use crate::{content, heading, label, scrolled, vertical};
use gtk::prelude::*;
use gtk4 as gtk;
use patches::{Archive, CoveragePlan, Decision, Expected, Hash, Note, Review, Stage, hash_hex};
use std::{cell::RefCell, io::Read, path::Path, rc::Rc};

type Rows = Vec<(Hash, patches::Entry)>;
fn note_label(text: &str) -> gtk::Label {
    let b = label(text);
    b.add_css_class("planner-note");
    b
}
fn read_note(path: &Path) -> Result<Note, Box<dyn std::error::Error>> {
    if !std::fs::metadata(path)?.is_file() {
        return Err("Select a regular local patch note file.".into());
    }
    let mut buffer = String::new();
    std::fs::File::open(path)?
        .take((patches::MAX_NOTE_BYTES + 1) as u64)
        .read_to_string(&mut buffer)?;
    Ok(Note::parse_local(&buffer)?)
}
fn editor() -> gtk::TextView {
    gtk::TextView::builder()
        .monospace(true)
        .wrap_mode(gtk::WrapMode::WordChar)
        .left_margin(10)
        .right_margin(10)
        .top_margin(8)
        .accepts_tab(false)
        .build()
}
fn text(v: &gtk::TextView) -> String {
    let b = v.buffer();
    b.text(&b.start_iter(), &b.end_iter(), true).to_string()
}
fn plan(input: &str) -> Result<CoveragePlan, Box<dyn std::error::Error>> {
    if input.len() > 40_000 {
        return Err("Coverage plan exceeds 40 KB.".into());
    }
    let mut rows = Vec::new();
    for (i, s) in input.lines().enumerate() {
        let s = s.trim();
        if s.is_empty() || s.starts_with('#') {
            continue;
        }
        let (version, source) = s
            .split_once(char::is_whitespace)
            .map_or((s, None), |(a, b)| (a, Some(b.trim())));
        rows.push(Expected {
            version: version
                .parse()
                .map_err(|e| format!("Line {}: {e}", i + 1))?,
            source: source
                .filter(|s| !s.is_empty())
                .map(str::parse)
                .transpose()
                .map_err(|e| format!("Line {}: {e}", i + 1))?,
        });
    }
    Ok(CoveragePlan::new(rows, None)?)
}
fn label_status(s: &patches::CoverageStatus) -> &'static str {
    use patches::CoverageStatus::*;
    match s {
        Covered => "Accepted and verified for this plan",
        Missing => "Missing",
        AwaitingReview => "Needs review",
        Rejected => "Rejected",
        Conflict => "Conflicting or ambiguous source",
        WrongVersion => "Topic has a different version",
        OutsideWindow => "Date outside the plan window",
        DateOutOfOrder => "Publication date out of order",
    }
}
fn coverage(a: &Archive, p: &CoveragePlan) -> String {
    let c = a.coverage(p);
    let mut rows = Vec::new();
    for r in c.rows() {
        let src = r
            .expected
            .source
            .as_ref()
            .map(ToString::to_string)
            .unwrap_or_default();
        rows.push(format!(
            "{} {} · {}",
            r.expected.version,
            src,
            label_status(&r.status)
        ));
    }
    rows.push(format!(
        "{} archived notes are outside this explicit plan.",
        c.extras().len()
    ));
    if let Some(m) = c.manifest() {
        rows.push(format!(
            "Coverage manifest SHA-256: {}",
            hash_hex(&m.digest)
        ));
        rows.extend(m.ordered_notes.iter().map(hash_hex));
    } else {
        rows.push(
            "No coverage manifest: all planned entries need accepted, unambiguous evidence.".into(),
        );
    }
    rows.join("\n")
}
fn stage_message(stage: Stage) -> &'static str {
    match stage {
        Stage::Staged(_) => "Staged for review. The active game catalog was not changed.",
        Stage::Duplicate(_) => "That canonical note is already archived; nothing changed.",
        Stage::Conflict { .. } => {
            "Conflicting text for the same topic was retained separately. Review the competing copies."
        }
    }
}
fn review_popup(
    win: &gtk::ApplicationWindow,
    store: Rc<patches::store::Store>,
    hash: Hash,
    note: gtk::Label,
    refresh: Rc<dyn Fn()>,
) {
    let d = gtk::Window::builder()
        .title("Review patch evidence")
        .transient_for(win)
        .modal(true)
        .default_width(510)
        .build();
    d.add_css_class("planner-app");
    let b = content();
    b.append(&heading("Review patch evidence"));
    b.append(&note_label("Use the official topic to check authorship, date and text before accepting. A review is final in this local ledger. It cannot change the active game dataset."));
    let reviewer = gtk::Entry::builder()
        .placeholder_text("Reviewer name")
        .max_length(60)
        .build();
    let date = gtk::Entry::builder()
        .placeholder_text("Review date UTC (YYYY-MM-DD)")
        .max_length(10)
        .build();
    let reason = gtk::Entry::builder()
        .placeholder_text("What did you verify, or why reject it?")
        .max_length(960)
        .build();
    for w in [&reviewer, &date, &reason] {
        b.append(w);
    }
    let err = label("");
    err.add_css_class("build-error");
    b.append(&err);
    let row = gtk::Box::new(gtk::Orientation::Horizontal, 7);
    for (action, choice) in [
        ("Accept evidence", Decision::Accept),
        ("Reject evidence", Decision::Reject),
    ] {
        let button = gtk::Button::with_label(action);
        let (d, s, r, v, a, e, status, refresh) = (
            d.downgrade(),
            store.clone(),
            reason.clone(),
            reviewer.clone(),
            date.clone(),
            err.clone(),
            note.clone(),
            refresh.clone(),
        );
        button.connect_clicked(move |_| {
            let result = (|| -> Result<(), Box<dyn std::error::Error>> {
                let review = Review {
                    decision: choice,
                    reviewer: v.text().to_string(),
                    rationale: r.text().to_string(),
                    reviewed_on: a.text().parse()?,
                };
                s.review(&hash, review)?;
                Ok(())
            })();
            match result {
                Ok(()) => {
                    refresh();
                    status.set_text("Review saved. Active catalog unchanged.");
                    if let Some(d) = d.upgrade() {
                        d.close();
                    }
                }
                Err(x) => e.set_text(&x.to_string()),
            }
        });
        row.append(&button);
    }
    let cancel = gtk::Button::with_label("Cancel");
    let w = d.downgrade();
    cancel.connect_clicked(move |_| {
        if let Some(w) = w.upgrade() {
            w.close();
        }
    });
    row.append(&cancel);
    b.append(&row);
    d.set_child(Some(&b));
    d.present();
}
fn current_note_preview(
    win: &gtk::ApplicationWindow,
    db: Rc<patches::store::Store>,
    note: Note,
    msg: gtk::Label,
    refresh: Rc<dyn Fn()>,
) {
    let win = gtk::Window::builder()
        .transient_for(win)
        .title("Review fetched official note")
        .modal(true)
        .default_width(760)
        .default_height(530)
        .build();
    win.add_css_class("planner-app");
    let b = content();
    b.append(&heading(&format!("Official PoE2 patch {}", note.version())));
    b.append(&note_label(&format!(
        "{} · {}\nSHA-256: {}",
        note.date(),
        note.source(),
        hash_hex(&note.canonical_hash())
    )));
    let body = editor();
    body.set_editable(false);
    body.buffer().set_text(note.body());
    let scroll = scrolled(&body);
    scroll.set_vexpand(true);
    b.append(&scroll);
    let status = note_label("");
    b.append(&status);
    let stage = gtk::Button::with_label("Stage for review");
    stage.add_css_class("suggested-action");
    let cancel = gtk::Button::with_label("Cancel");
    let actions = gtk::Box::new(gtk::Orientation::Horizontal, 8);
    actions.append(&stage);
    actions.append(&cancel);
    b.append(&actions);
    let weak = win.downgrade();
    stage.connect_clicked(move |_| match db.stage(note.clone()) {
        Ok(result) => {
            refresh();
            msg.set_text(stage_message(result));
            if let Some(win) = weak.upgrade() {
                win.close();
            }
        }
        Err(e) => status.set_text(&e.to_string()),
    });
    let weak = win.downgrade();
    cancel.connect_clicked(move |_| {
        if let Some(win) = weak.upgrade() {
            win.close();
        }
    });
    win.set_child(Some(&b));
    win.present();
}

pub fn page(win: &gtk::ApplicationWindow, data: &Path) -> gtk::Box {
    let b = content();
    b.append(&heading("Patch archive and coverage"));
    b.append(&note_label("Local notes are staged for review. Their prose does not modify item rules, passives, calculations or the active dataset."));
    let buttons = gtk::Box::new(gtk::Orientation::Horizontal, 7);
    let idx = gtk::LinkButton::with_label(patches::OFFICIAL_INDEX, "Official GGG patch-note index");
    let file = gtk::Button::with_label("Import local note");
    let review = gtk::Button::with_label("Review selected");
    let discover = gtk::Button::with_label("Inspect historical posts");
    let pull = gtk::Button::with_label("Pull official patch history…");
    for w in [
        idx.upcast_ref::<gtk::Widget>(),
        file.upcast_ref(),
        review.upcast_ref(),
        discover.upcast_ref(),
    ] {
        buttons.append(w);
    }
    b.append(&buttons);
    b.append(&pull);
    let current = gtk::Box::new(gtk::Orientation::Horizontal, 7);
    let post = gtk::Entry::builder()
        .text(patches::current::OFFICIAL_100C_POST.to_string())
        .max_length(20)
        .width_chars(10)
        .input_purpose(gtk::InputPurpose::Digits)
        .build();
    post.update_property(&[gtk::accessible::Property::Label(
        "Official PoE2 patch post ID",
    )]);
    let fetch = gtk::Button::with_label("Fetch official post");
    current.append(&label("Current-site post ID"));
    current.append(&post);
    current.append(&fetch);
    b.append(&current);
    b.append(&note_label("Fetch makes one anonymous request to GGG and opens a preview. Nothing is archived until you choose Stage for review."));

    b.append(&note_label("Local UTF-8 note format: poe2-patch-note-v1 on the first line; Version:, Date-UTC: and Source: on the following lines; blank line; exact note body."));
    let msg = note_label("");
    b.append(&msg);
    let db = match patches::store::path()
        .ok_or_else(|| "No data location for patch archive.".into())
        .and_then(|p| patches::store::Store::open(&p))
    {
        Ok(db) => Rc::new(db),
        Err(e) => {
            msg.set_text(&format!("Patch archive unavailable: {e}"));
            file.set_sensitive(false);
            review.set_sensitive(false);
            discover.set_sensitive(false);
            pull.set_sensitive(false);
            fetch.set_sensitive(false);
            return b;
        }
    };
    let candidate = gtk::Button::with_label("Build reviewed 1.0.0c candidate");
    let recipe = gtk::Expander::new(Some("Apply reviewed 1.0 changes"));
    let recipe_details = vertical(8);
    recipe_details.append(&note_label(crate::patch_recipe::instructions()));
    recipe_details.append(&candidate);
    recipe.set_child(Some(&recipe_details));
    b.append(&recipe);
    {
        let (db, data, status) = (db.clone(), data.to_path_buf(), msg.downgrade());
        candidate.connect_clicked(move |button| {
            let Some(status_widget) = status.upgrade() else { return; };
            let archive = match db.read() { Ok(v)=>v, Err(e)=>{status_widget.set_text(&e.to_string()); return;} };
            let Some(parent) = patches::store::path().and_then(|p| p.parent().map(|directory|directory.join("patch-candidates"))) else {
                status_widget.set_text("No candidate directory available."); return;
            };
            button.set_sensitive(false);
            status_widget.set_text("Replaying reviewed changes against the immutable baseline…");
            let (send,recv)=std::sync::mpsc::channel();
            let data=data.clone();
            std::thread::spawn(move || {
                let r = crate::patch_recipe::create_candidate(&archive,&data,&parent).map_err(|e|e.to_string());
                let _ = send.send(r);
            });
            let (button,status)=(button.downgrade(),status.clone());
            gtk::glib::timeout_add_local(std::time::Duration::from_millis(100),move || {
                use gtk::glib::ControlFlow;
                let (Some(b),Some(s))=(button.upgrade(),status.upgrade()) else {return ControlFlow::Break;};
                match recv.try_recv() {
                    Ok(Ok(path))=>{
                        s.set_text(&format!("Staged {} reviewed rows. Active data is unchanged. Open this directory in Catalog audit:\n{}",crate::patch_recipe::REVIEWED_ROWS,path.display()));
                        s.set_selectable(true);
                    }
                    Ok(Err(err))=>s.set_text(&err),
                    Err(std::sync::mpsc::TryRecvError::Empty)=>return ControlFlow::Continue,
                    Err(std::sync::mpsc::TryRecvError::Disconnected)=>s.set_text("The patch candidate worker stopped without a result."),
                }
                b.set_sensitive(true);
                ControlFlow::Break
            });
        });
    }
    let select = gtk::DropDown::from_strings(&[]);
    select.set_hexpand(true);
    select.update_property(&[gtk::accessible::Property::Label("Archived patch note")]);
    b.append(&select);
    let logs = editor();
    logs.set_editable(false);
    logs.update_property(&[gtk::accessible::Property::Label(
        "Patch note text and review evidence",
    )]);
    let show = scrolled(&logs);
    show.set_min_content_height(125);
    b.append(&show);
    let all = Rc::new(RefCell::new(Rows::new()));
    let refresh: Rc<dyn Fn()> = {
        let (all, s, m, db, l, rv) = (
            all.clone(),
            select.downgrade(),
            msg.downgrade(),
            db.clone(),
            logs.downgrade(),
            review.downgrade(),
        );
        Rc::new(move || {
            let (Some(s), Some(m), Some(l), Some(rv)) =
                (s.upgrade(), m.upgrade(), l.upgrade(), rv.upgrade())
            else {
                return;
            };
            match db
                .read()
                .and_then(|archive| Ok((archive, db.publications()?)))
            {
                Ok((archive, publications)) => {
                    let current = all.borrow().get(s.selected() as usize).map(|(h, _)| *h);
                    let mut rows = archive
                        .entries()
                        .map(|(h, m)| (*h, m.clone()))
                        .collect::<Rows>();
                    let list = |h: &Hash| publications.get(&hash_hex(h));
                    rows.sort_by(|x, y| {
                        y.1.note
                            .date()
                            .cmp(&x.1.note.date())
                            .then_with(|| {
                                list(&y.0)
                                    .map(|p| &p.published_at)
                                    .cmp(&list(&x.0).map(|p| &p.published_at))
                            })
                            .then_with(|| y.1.note.version().cmp(&x.1.note.version()))
                            .then_with(|| x.1.note.source().cmp(&y.1.note.source()))
                    });
                    let tags = rows
                        .iter()
                        .map(|(hash, e)| {
                            let (title, when) = list(hash).map_or_else(
                                || {
                                    (
                                        e.note.version().to_string(),
                                        format!("{} · time not recorded", e.note.date()),
                                    )
                                },
                                |published| {
                                    (published.title.clone(), published.published_at.clone())
                                },
                            );
                            format!(
                                "{title} · {when} · {}",
                                match e.review.as_ref().map(|r| r.decision) {
                                    None => "Staged",
                                    Some(Decision::Accept) => "Accepted",
                                    Some(Decision::Reject) => "Rejected",
                                }
                            )
                        })
                        .collect::<Vec<_>>();
                    let pos = current
                        .and_then(|h| rows.iter().position(|(id, _)| *id == h))
                        .unwrap_or(0);
                    all.replace(rows);
                    s.set_model(Some(&gtk::StringList::new(
                        &tags.iter().map(String::as_str).collect::<Vec<_>>(),
                    )));
                    if tags.is_empty() {
                        l.buffer().set_text("No local patch notes archived.");
                        rv.set_sensitive(false);
                    } else {
                        s.set_selected(pos as u32);
                        s.notify("selected");
                    }
                }
                Err(e) => {
                    m.set_text(&e.to_string());
                    rv.set_sensitive(false);
                }
            }
        })
    };
    {
        let (all, l, rv) = (all.clone(), logs.clone(), review.downgrade());
        select.connect_selected_notify(move |s| {
            let Some(rv) = rv.upgrade() else { return };
            if let Some((id, e)) = all.borrow().get(s.selected() as usize) {
                let status = e
                    .review
                    .as_ref()
                    .map(|r| {
                        format!(
                            "{:?} · {} · {}\n{}",
                            r.decision, r.reviewer, r.reviewed_on, r.rationale
                        )
                    })
                    .unwrap_or_else(|| "Not yet reviewed".into());
                l.buffer().set_text(&format!(
                    "SHA-256: {}\n{}\n\n{}",
                    hash_hex(id),
                    status,
                    e.note.to_local_text()
                ));
                rv.set_sensitive(e.review.is_none());
            } else {
                rv.set_sensitive(false);
            }
        });
    }
    {
        let (w, s, all, db, msg, refresh) = (
            win.downgrade(),
            select.clone(),
            all.clone(),
            db.clone(),
            msg.clone(),
            refresh.clone(),
        );
        review.connect_clicked(move |_| {
            if let Some(w) = w.upgrade()
                && let Some((h, _)) = all.borrow().get(s.selected() as usize)
            {
                review_popup(&w, db.clone(), *h, msg.clone(), refresh.clone());
            }
        });
    }
    {
        let (w, db, m, refresh) = (win.downgrade(), db.clone(), msg.clone(), refresh.clone());
        file.connect_clicked(move |_| {
            let Some(w) = w.upgrade() else { return };
            let (db, m, refresh) = (db.clone(), m.clone(), refresh.clone());
            gtk::FileDialog::builder()
                .title("Stage a local patch note")
                .modal(true)
                .build()
                .open(
                    Some(&w),
                    None::<&gtk::gio::Cancellable>,
                    move |result| match result {
                        Ok(f) => match f
                            .path()
                            .ok_or_else(|| "Select a local file.".into())
                            .and_then(|p| read_note(&p))
                            .and_then(|note| db.stage(note))
                        {
                            Ok(out) => {
                                refresh();
                                m.set_text(stage_message(out));
                            }
                            Err(e) => m.set_text(&e.to_string()),
                        },
                        Err(e) if e.matches(gtk::DialogError::Dismissed) => {}
                        Err(e) => m.set_text(&e.to_string()),
                    },
                );
        });
    }
    {
        let (w, db, r) = (win.downgrade(), db.clone(), refresh.clone());
        pull.connect_clicked(move |_| {
            if let Some(w) = w.upgrade() {
                crate::patch_discovery_view::open_history(&w, db.clone(), r.clone());
            }
        });
    }
    {
        let (w, db, r) = (win.downgrade(), db.clone(), refresh.clone());
        discover.connect_clicked(move |_| {
            if let Some(w) = w.upgrade() {
                crate::patch_discovery_view::open(&w, db.clone(), r.clone());
            }
        });
    }
    {
        let (w, db, m, refresh) = (win.downgrade(), db.clone(), msg.clone(), refresh.clone());
        fetch.connect_clicked(move |button| {
            let Ok(id) = post.text().trim().parse::<u64>() else {
                m.set_text("Enter a positive numeric official GGG community post ID.");
                return;
            };
            if id == 0 {
                m.set_text("Enter a positive numeric official GGG community post ID.");
                return;
            }
            button.set_sensitive(false);
            m.set_text("Fetching the official post…");
            let (send, receive) = std::sync::mpsc::channel();
            std::thread::spawn(move || {
                let _ = send.send(patches::current::fetch(id));
            });
            let (w, db, m, refresh, button) = (
                w.clone(),
                db.clone(),
                m.clone(),
                refresh.clone(),
                button.downgrade(),
            );
            gtk::glib::timeout_add_local(std::time::Duration::from_millis(70), move || {
                use gtk::glib::ControlFlow;
                let Some(b) = button.upgrade() else {
                    return ControlFlow::Break;
                };
                let result = match receive.try_recv() {
                    Ok(result) => result,
                    Err(std::sync::mpsc::TryRecvError::Empty) => return ControlFlow::Continue,
                    Err(std::sync::mpsc::TryRecvError::Disconnected) => {
                        Err(patches::current::Error::Transport)
                    }
                };
                b.set_sensitive(true);
                match (w.upgrade(), result) {
                    (Some(win), Ok(note)) => {
                        m.set_text("Fetched official note. Review it before staging.");
                        current_note_preview(&win, db.clone(), note, m.clone(), refresh.clone());
                    }
                    (_, Err(e)) => m.set_text(&e.to_string()),
                    _ => {}
                }
                ControlFlow::Break
            });
        });
    }
    let d = gtk::Expander::new(Some("Audit an explicit replay plan"));
    let area = vertical(7);
    area.append(&note_label("List each expected version on its own line, in replay order. Add the exact source topic after the version when a version had multiple posts. No history is inferred from numeric gaps."));
    let steps = editor();
    steps.update_property(&[gtk::accessible::Property::Label(
        "Expected patch versions and topic URLs",
    )]);
    let input = scrolled(&steps);
    input.set_min_content_height(72);
    area.append(&input);
    let run = gtk::Button::with_label("Check coverage");
    area.append(&run);
    let result = editor();
    result.set_editable(false);
    result.update_property(&[gtk::accessible::Property::Label(
        "Patch replay coverage report",
    )]);
    let report = scrolled(&result);
    report.set_min_content_height(100);
    area.append(&report);
    {
        run.connect_clicked(move |_| {
            let output = plan(&text(&steps)).and_then(|p| db.read().map(|a| coverage(&a, &p)));
            result
                .buffer()
                .set_text(&output.unwrap_or_else(|e| e.to_string()));
        });
    }
    d.set_child(Some(&area));
    b.append(&d);
    refresh();
    b
}
