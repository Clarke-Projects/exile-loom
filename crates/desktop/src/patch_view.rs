use crate::{content, heading, label, scrolled, vertical};
use gtk::prelude::*;
use gtk4 as gtk;
use patches::current::{HistoryPull, HistoryScope, pull_history};
use patches::{
    Archive, CoveragePlan, Decision, Expected, Hash, Note, Review, SourceTopic, Stage, hash_hex,
};
use std::{
    cell::RefCell,
    io::Read,
    path::{Path, PathBuf},
    rc::Rc,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
        mpsc,
    },
    time::Duration,
};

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

type PullFn = Arc<dyn Fn(HistoryScope, Arc<AtomicBool>) -> HistoryPull + Send + Sync>;
type ArtworkFn =
    Arc<dyn Fn(&Path, &dyn Fn() -> bool) -> crate::patch_artwork::ArtReport + Send + Sync>;

fn work<T: Send + 'static>(
    request: impl FnOnce() -> T + Send + 'static,
    done: impl FnOnce(Result<T, ()>) + 'static,
) {
    let (sender, receiver) = mpsc::sync_channel(1);
    std::thread::spawn(move || {
        let _ = sender.send(request());
    });
    let mut done = Some(done);
    gtk::glib::timeout_add_local(Duration::from_millis(70), move || {
        use gtk::glib::ControlFlow;
        let result = match receiver.try_recv() {
            Ok(value) => Ok(value),
            Err(mpsc::TryRecvError::Disconnected) => Err(()),
            Err(mpsc::TryRecvError::Empty) => return ControlFlow::Continue,
        };
        if let Some(done) = done.take() {
            done(result);
        }
        ControlFlow::Break
    });
}
fn show_receipt(panel: &gtk::Box, title: &str, receipt: crate::patch_recipe::Receipt) {
    while let Some(child) = panel.first_child() {
        panel.remove(&child);
    }
    let h = label(title);
    h.add_css_class("title-3");
    panel.append(&h);
    let has_skills = !receipt.skills.is_empty();
    for (group, version, url, rows) in [
        (
            "Rune availability",
            "1.0",
            "https://pathofexile2.com/en/community/post/683",
            receipt.runes,
        ),
        (
            "Unique item modifier",
            "1.0.0c",
            "https://pathofexile2.com/en/community/post/12865",
            receipt.items,
        ),
        (
            "Currency names",
            "1.0.0c",
            "https://pathofexile2.com/en/community/post/12865",
            receipt.currency,
        ),
        (
            "Skill quality and compatibility",
            "1.0.0c",
            "https://pathofexile2.com/en/community/post/12865",
            receipt.skills,
        ),
    ] {
        if rows.is_empty() {
            continue;
        }
        let block = vertical(4);
        block.add_css_class("plan-card");
        let caption = gtk::Box::new(gtk::Orientation::Horizontal, 8);
        let name = label(group);
        name.add_css_class("heading");
        caption.append(&name);
        caption.append(&gtk::LinkButton::with_label(
            url,
            &format!("Official {version} notes"),
        ));
        block.append(&caption);
        for row in rows {
            let text = if row.name == "Name" {
                format!("{} → {}", row.before, row.after)
            } else if group == "Unique item modifier" {
                format!("{}\nBefore: {}\nAfter: {}", row.name, row.before, row.after)
            } else {
                format!("{}: {} → {}", row.name, row.before, row.after)
            };
            let line = label(&text);
            line.set_selectable(true);
            block.append(&line);
        }
        if group == "Rune availability" {
            block.append(&note_label("Existing socketed runes are kept."));
        }
        panel.append(&block);
    }
    panel.append(&note_label(if has_skills {
        "No passive values changed. Saved builds were not rewritten."
    } else {
        "No skill or passive values changed. Saved builds were not rewritten."
    }));
    panel.set_visible(true);
}

/// Refused startup selection: do not show calculations from another version.
pub(crate) fn selection_recovery(
    reason: &str,
    baseline: &Path,
    activated: Rc<dyn Fn(PathBuf)>,
) -> gtk::Box {
    let root = content();
    root.append(&heading("Game-data version unavailable"));
    let status = note_label(reason);
    status.set_selectable(true);
    root.append(&status);
    root.append(&note_label("No catalog or MCP server is active. Choose the verified packaged baseline to recover without altering your saves or installed snapshots."));
    let recover = gtk::Button::with_label("Select verified packaged baseline");
    root.append(&recover);
    let baseline = baseline.to_path_buf();
    let label = status.downgrade();
    recover.connect_clicked(move |button| {
        button.set_sensitive(false);
        let baseline = baseline.clone();
        let activated = activated.clone();
        let status = label.clone();
        let weak = button.downgrade();
        work(
            move || {
                crate::patch_recipe::select_active_snapshot(
                    &baseline,
                    crate::patch_recipe::SelectionTarget::Baseline,
                )
            },
            move |result| match result {
                Ok(Ok(receipt)) => activated(receipt.path),
                other => {
                    if let Some(button) = weak.upgrade() {
                        button.set_sensitive(true);
                    }
                    if let Some(status) = status.upgrade() {
                        status.set_text(&match other {
                            Ok(Err(reason)) => format!("Baseline selection refused: {reason}"),
                            _ => "Verification worker stopped unexpectedly.".to_owned(),
                        });
                    }
                }
            },
        );
    });
    root
}

/// Select an already verified local release without deleting snapshots. The
/// worker re-verifies the target at selection time; discovery is not approval.
enum ReadyPatch {
    Legacy(crate::patch_recipe::PreparedPatch),
    Versioned(catalog::source_activation::PreparedSource),
}

fn connect_snapshot_selection(
    container: &gtk::Box,
    baseline: &Path,
    activated: Rc<dyn Fn(PathBuf)>,
    pull: &gtk::Button,
    apply: &gtk::Button,
    full: &gtk::CheckButton,
    ready: Rc<RefCell<Option<ReadyPatch>>>,
) {
    use crate::patch_recipe::{
        SelectionTarget, active_selection_status, available_active_targets, select_active_snapshot,
    };
    container.append(&heading("Installed game-data versions"));
    container.append(&note_label(
        "Choose a verified local version to roll back or re-activate. Saved builds, archived notes and existing snapshots are not deleted. Version changes stop the local MCP server; reopen Options to start it on the selected version.",
    ));
    let row = gtk::Box::new(gtk::Orientation::Horizontal, 8);
    let check = gtk::Button::with_label("Check installed versions");
    let list = gtk::DropDown::from_strings(&[]);
    list.set_widget_name("patch-snapshot-selection");
    list.update_property(&[gtk::accessible::Property::Label(
        "Verified installed game-data version",
    )]);
    list.set_hexpand(true);
    list.set_sensitive(false);
    let switch = gtk::Button::with_label("Switch game-data version");
    switch.set_sensitive(false);
    row.append(&check);
    row.append(&list);
    row.append(&switch);
    container.append(&row);
    let status = note_label("Check installed versions to review available snapshots.");
    status.set_selectable(true);
    container.append(&status);
    let targets = Rc::new(RefCell::new(Vec::<SelectionTarget>::new()));
    {
        let switch = switch.downgrade();
        let targets = targets.clone();
        list.connect_selected_notify(move |list| {
            if let Some(switch) = switch.upgrade() {
                switch.set_sensitive(
                    list.selected()
                        .checked_sub(1)
                        .is_some_and(|index| targets.borrow().get(index as usize).is_some()),
                );
            }
        });
    }
    {
        let (pull, apply, full, list, switch, status) = (
            pull.downgrade(),
            apply.downgrade(),
            full.downgrade(),
            list.downgrade(),
            switch.downgrade(),
            status.downgrade(),
        );
        let targets = targets.clone();
        let baseline = baseline.to_path_buf();
        check.connect_clicked(move |button| {
            let (Some(pull), Some(apply), Some(full), Some(list), Some(switch), Some(status)) = (
                pull.upgrade(),
                apply.upgrade(),
                full.upgrade(),
                list.upgrade(),
                switch.upgrade(),
                status.upgrade(),
            ) else {
                return;
            };
            let was_ready = apply.is_sensitive();
            pull.set_sensitive(false);
            apply.set_sensitive(false);
            full.set_sensitive(false);
            button.set_sensitive(false);
            list.set_sensitive(false);
            switch.set_sensitive(false);
            targets.borrow_mut().clear();
            status.set_text("Verifying installed snapshots…");
            let (p, a, f, c, l, s, t) = (
                pull.downgrade(),
                apply.downgrade(),
                full.downgrade(),
                button.downgrade(),
                list.downgrade(),
                switch.downgrade(),
                status.downgrade(),
            );
            let baseline = baseline.clone();
            let targets = targets.clone();
            work(
                move || {
                    (
                        available_active_targets(&baseline),
                        active_selection_status(&baseline),
                    )
                },
                move |response| {
                    let (Some(p), Some(a), Some(f), Some(c), Some(l), Some(s), Some(t)) = (
                        p.upgrade(),
                        a.upgrade(),
                        f.upgrade(),
                        c.upgrade(),
                        l.upgrade(),
                        s.upgrade(),
                        t.upgrade(),
                    ) else {
                        return;
                    };
                    p.set_sensitive(true);
                    a.set_sensitive(was_ready);
                    f.set_sensitive(true);
                    c.set_sensitive(true);
                    let Ok((choices, current)) = response else {
                        t.set_text(
                            "Snapshot verification stopped unexpectedly. Nothing was changed.",
                        );
                        return;
                    };
                    // GTK may select the first row automatically when a model
                    // is installed. A real placeholder requires an explicit
                    // choice even for the first verified catalog.
                    let mut labels = vec!["Choose verified version…".to_owned()];
                    let mut notes = Vec::new();
                    for (target, result) in choices {
                        match result {
                            Ok(()) => {
                                labels.push(target.label().to_owned());
                                targets.borrow_mut().push(target);
                            }
                            Err(reason) => notes.push(format!("{}: {reason}", target.label())),
                        }
                    }
                    let refs = labels.iter().map(String::as_str).collect::<Vec<_>>();
                    l.set_model(Some(&gtk::StringList::new(&refs)));
                    l.set_selected(0);
                    l.set_sensitive(labels.len() > 1);
                    s.set_sensitive(false);
                    let mut message = format!(
                        "Loaded version: {}.",
                        current
                            .active
                            .as_deref()
                            .and_then(Path::file_name)
                            .and_then(|v| v.to_str())
                            .unwrap_or("no verified active version")
                    );
                    if let Some(reason) = current.refused {
                        message.push_str(&format!(" Selection refused: {reason}"));
                    } else if let Some(target) = current.explicit {
                        message.push_str(&format!(" Explicit selection: {}.", target.label()));
                    }
                    if !notes.is_empty() {
                        message.push_str(&format!("\nUnavailable versions:\n{}", notes.join("\n")));
                    }
                    t.set_text(&message);
                },
            );
        });
    }
    {
        let (pull, apply, full, check, list, status) = (
            pull.downgrade(),
            apply.downgrade(),
            full.downgrade(),
            check.downgrade(),
            list.downgrade(),
            status.downgrade(),
        );
        let baseline = baseline.to_path_buf();
        switch.connect_clicked(move |button| {
            let (Some(pull), Some(apply), Some(full), Some(check), Some(list), Some(status)) = (
                pull.upgrade(),
                apply.upgrade(),
                full.upgrade(),
                check.upgrade(),
                list.upgrade(),
                status.upgrade(),
            ) else {
                return;
            };
            let Some(target) = list
                .selected()
                .checked_sub(1)
                .and_then(|index| targets.borrow().get(index as usize).cloned())
            else {
                return;
            };
            let was_ready = apply.is_sensitive();
            pull.set_sensitive(false);
            apply.set_sensitive(false);
            full.set_sensitive(false);
            check.set_sensitive(false);
            list.set_sensitive(false);
            button.set_sensitive(false);
            crate::options_view::begin_catalog_transition();
            status.set_text("Re-verifying and switching the selected version…");
            let baseline = baseline.clone();
            let activated = activated.clone();
            let ready = ready.clone();
            let (p, a, f, c, l, s, t) = (
                pull.downgrade(),
                apply.downgrade(),
                full.downgrade(),
                check.downgrade(),
                list.downgrade(),
                button.downgrade(),
                status.downgrade(),
            );
            work(
                move || select_active_snapshot(&baseline, target),
                move |response| {
                    if let Ok(Ok(receipt)) = &response {
                        ready.take();
                        if let Some(t) = t.upgrade() {
                            t.set_text("Verified version selected. Reloading game-data views…");
                        }
                        activated(receipt.path.clone());
                        return;
                    }
                    crate::options_view::finish_catalog_transition();
                    if let (Some(p), Some(a), Some(f), Some(c), Some(l), Some(s), Some(t)) = (
                        p.upgrade(),
                        a.upgrade(),
                        f.upgrade(),
                        c.upgrade(),
                        l.upgrade(),
                        s.upgrade(),
                        t.upgrade(),
                    ) {
                        p.set_sensitive(true);
                        a.set_sensitive(was_ready);
                        f.set_sensitive(true);
                        c.set_sensitive(true);
                        l.set_sensitive(true);
                        s.set_sensitive(true);
                        let reason = match response {
                            Ok(Err(reason)) => reason,
                            _ => "The snapshot worker stopped unexpectedly.".to_owned(),
                        };
                        t.set_text(&format!("Version switch refused: {reason}"));
                    }
                },
            );
        });
    }
}

impl PatchUpdate {
    fn new(data: &Path, baseline: &Path) -> Self {
        let active = data != baseline;
        let root = vertical(10);
        root.append(&heading("Patch updates"));
        let actions = gtk::Box::new(gtk::Orientation::Horizontal, 8);
        let pull = gtk::Button::with_label("Pull patch notes");
        let apply = gtk::Button::with_label("Apply");
        let cancel = gtk::Button::with_label("Cancel pull");
        pull.add_css_class("suggested-action");
        apply.add_css_class("suggested-action");
        apply.update_property(&[gtk::accessible::Property::Description(
            "Apply supported official patch changes to the active catalog.",
        )]);
        apply.set_sensitive(false);
        cancel.set_visible(false);
        for button in [&pull, &apply, &cancel] {
            actions.append(button);
        }
        root.append(&actions);
        let status = note_label(&if active {
            format!(
                "Active catalog: {}.",
                crate::patch_recipe::active_label(data)
            )
        } else {
            "Pull the official notes, then Apply updates the supported game data.".into()
        });
        status.set_selectable(true);
        root.append(&status);
        root.append(&note_label(
            "Notes without a supported catalog change are kept in the archive only.",
        ));
        let receipt = vertical(8);
        receipt.set_widget_name("catalog-patch-receipt");
        receipt.set_visible(false);
        if active {
            match crate::patch_recipe::applied_receipt(baseline, data) {
                Ok(changes) => show_receipt(&receipt, "Applied changes", changes),
                Err(_) => {
                    receipt.append(&note_label("The active catalog is loaded, but its exact changes couldn’t be displayed."));
                    receipt.set_visible(true);
                }
            }
        }
        if active && let Some((cached, needed)) = crate::patch_artwork::source_art_counts(data) {
            root.append(&note_label(&format!(
                "Official current-source replacement artwork: {cached}/{needed} distinct missing player-facing images retrieved and verified. Pull checks remaining artwork."
            )));
            if let Ok(unresolved) = catalog::source_art::unresolved_unique_reference_art(data) {
                for (name, path) in unresolved {
                    root.append(&note_label(&format!("Reference-only unresolved unique: {name} has no verified current item template or artwork binding ({path}). No substitute image is used.")));
                }
            }
        } else if active {
            let count = crate::patch_artwork::cached_count(data);
            root.append(&note_label(&format!(
                "Replacement artwork: {count}/3 verified. {}",
                if count == 3 {
                    "Cached from Poe2DB."
                } else {
                    "Pull patch notes to check Poe2DB for missing icons."
                }
            )));
            if count > 0 {
                let artwork = gtk::Box::new(gtk::Orientation::Horizontal, 6);
                artwork.set_widget_name("verified-patch-artwork");
                for icon in patches::discovery::artwork::SanguarArt::ALL {
                    let Some(verified) =
                        crate::patch_artwork::cached_art(data, catalog::Module::Bases, icon.id())
                    else {
                        continue;
                    };
                    let Ok(pixels) = crate::image_assets::pixbuf_from_path(&verified.path, None)
                    else {
                        continue;
                    };
                    let texture = gtk::gdk::Texture::for_pixbuf(&pixels);
                    let widget = crate::catalog_art::contained(texture.upcast(), 32);
                    widget.update_property(&[gtk::accessible::Property::Label(icon.name())]);
                    widget.set_tooltip_text(Some(&format!(
                        "{} · verified Poe2DB artwork\n{}",
                        icon.name(),
                        verified.source
                    )));
                    artwork.append(&widget);
                }
                root.append(&artwork);
            }
        }
        root.append(&receipt);
        let details = gtk::Expander::new(Some("Pull options and details"));
        let inner = vertical(8);
        let full = gtk::CheckButton::with_label("Include full Early Access history");
        inner.append(&full);
        inner.append(&note_label("Pull checks the current official feed by default, even on a fresh profile. Select full Early Access history only when you want to populate that archive; it can take a few minutes."));
        inner.append(&note_label("On Linux x86-64, Pull also acquires the exact current client data. First use downloads the separately maintained, checksum-pinned GGPK Explorer from its upstream release into this application's private cache; no system package installation is required. The reviewed DAT schema is included. This may take a few minutes."));
        let report = editor();
        report.set_editable(false);
        report.update_property(&[gtk::accessible::Property::Label("Patch pull coverage")]);
        let report_scroll = scrolled(&report);
        report_scroll.set_min_content_height(120);
        inner.append(&report_scroll);
        details.set_child(Some(&inner));
        root.append(&details);
        let selection = vertical(8);
        root.append(&selection);
        Self {
            root,
            pull,
            apply,
            cancel,
            status,
            full,
            report,
            receipt,
            selection,
            active_at_open: crate::patch_recipe::current_snapshot(data),
            artwork_release: active.then(|| data.to_path_buf()),
        }
    }

    fn connect(
        self,
        db: Rc<patches::store::Store>,
        baseline: PathBuf,
        activated: Rc<dyn Fn(PathBuf)>,
        source: PullFn,
        artwork: ArtworkFn,
        refresh: Rc<dyn Fn()>,
    ) {
        use crate::patch_recipe::{install, install_source, prepare_official};
        let Self {
            root,
            pull,
            apply,
            cancel,
            status,
            full,
            report,
            receipt,
            selection,
            active_at_open,
            artwork_release,
        } = self;
        let has_early = |archive: Archive| {
            archive
                .entries()
                .any(|(_, e)| e.note.source() == SourceTopic::LegacyForum(3594952))
        };
        full.set_active(false);
        let stop = Arc::new(AtomicBool::new(false));
        {
            let (stop, status) = (stop.clone(), status.downgrade());
            cancel.connect_clicked(move |b| {
                stop.store(true, Ordering::Relaxed);
                b.set_sensitive(false);
                if let Some(s) = status.upgrade() {
                    s.set_text("Canceling after the current request…");
                }
            });
        }
        {
            let stop = stop.clone();
            root.connect_destroy(move |_| {
                stop.store(true, Ordering::Relaxed);
            });
        }
        let ready = Rc::new(RefCell::new(None::<ReadyPatch>));
        connect_snapshot_selection(
            &selection,
            &baseline,
            activated.clone(),
            &pull,
            &apply,
            &full,
            ready.clone(),
        );
        {
            let (apply, cancel, status, full, report, receipt, ready) = (
                apply.downgrade(),
                cancel.downgrade(),
                status.downgrade(),
                full.downgrade(),
                report.downgrade(),
                receipt.downgrade(),
                ready.clone(),
            );
            let artwork = artwork.clone();
            let activated = activated.clone();
            let selection = selection.downgrade();
            pull.connect_clicked(move |b| {
                let (Some(a), Some(c), Some(s), Some(f), Some(t)) =
                    (apply.upgrade(), cancel.upgrade(), status.upgrade(), full.upgrade(), report.upgrade())
                    else { return };
                let scope = if f.is_active() { HistoryScope::All } else { HistoryScope::Current };
                ready.take();
                let receipt = receipt.clone();
                if artwork_release.is_none() && let Some(panel) = receipt.upgrade() {
                    panel.set_visible(false);
                }
                stop.store(false, Ordering::Relaxed);
                if let Some(selection) = selection.upgrade() { selection.set_sensitive(false); }
                let selection = selection.clone();
                b.set_sensitive(false);
                a.set_sensitive(false);
                f.set_sensitive(false);
                c.set_sensitive(true);
                c.set_visible(true);
                t.buffer().set_text("");
                s.set_text(if scope == HistoryScope::All {
                    "Pulling current and Early Access notes from GGG. This can take a few minutes."
                } else { "Pulling the current official patch notes…" });
                let (stop, source, db, refresh, ready) =
                    (stop.clone(), source.clone(), db.clone(), refresh.clone(), ready.clone());
                let (b, a, c, s, f, t) = (b.downgrade(), a.downgrade(), c.downgrade(), s.downgrade(), f.downgrade(), t.downgrade());
                let live_cancel = stop.clone();
                let (artwork, artwork_release, activated) = (
                    artwork.clone(), artwork_release.clone(), activated.clone()
                );
                work(
                    move || {
                        let report = source(scope, stop.clone());
                        let preparatory = if stop.load(Ordering::Relaxed) || !report.verified_current() {
                            Err("The current official feed could not be verified.".to_owned())
                        } else if let Some(live) = &report.client_source {
                            match live {
                                Ok(s) => match &s.activation_source {
                                    Some(p)=>catalog::source_activation::prepare(&p.candidate,&p.archive_dir,&p.official_dir,&p.unique_dir).map(ReadyPatch::Versioned).map_err(|e|e.to_string()),
                                    None=>Err(format!("Current source {} is staged but the complete independently verified catalog and calculator source is not available. The older 1.0.0c note recipe is not applicable.",s.release.version)),
                                },
                                Err(e) => Err(format!("Current source acquisition incomplete: {e}")),
                            }
                        } else {
                            let current = report.notes.iter().filter(|row| matches!(
                                row.note.source(), SourceTopic::PoE2Community { comment: None, .. }
                            )).cloned().collect::<Vec<_>>();
                            prepare_official(&current).map(ReadyPatch::Legacy).map_err(|e| e.to_string())
                        };
                        // When this pull prepares a newer snapshot, fetch its
                        // artwork on Apply. Otherwise repair any missing art on
                        // the already installed snapshot without needing Apply.
                        let art = if !stop.load(Ordering::Relaxed)
                            && (active_at_open || preparatory.is_err())
                        {
                            artwork_release.map(|path| {
                                let report = artwork(&path, &|| stop.load(Ordering::Relaxed));
                                (path, report)
                            })
                        } else { None };
                        (report, preparatory, art, stop.load(Ordering::Relaxed))
                    },
                    move |response| {
                        let (Some(b), Some(a), Some(c), Some(s), Some(f), Some(t)) =
                            (b.upgrade(), a.upgrade(), c.upgrade(), s.upgrade(), f.upgrade(), t.upgrade())
                            else { return };
                        b.set_sensitive(true);
                        f.set_sensitive(true);
                        if let Some(selection) = selection.upgrade() { selection.set_sensitive(true); }
                        c.set_visible(false);
                        let Ok((report, prepared, art, canceled)) = response else {
                            s.set_text("The patch pull stopped unexpectedly. Nothing was archived or applied.");
                            return;
                        };
                        if canceled || report.cancelled || live_cancel.load(Ordering::Relaxed) {
                            s.set_text("Pull canceled. Nothing was archived or applied.");
                            return;
                        }
                        let mut report_text = format!(
                            "{} pulled notes · {} current and {} historical pages.\nArchive chronology: official publication times; apply order: verified release and hotfix sequence.\n",
                            report.notes.len(), report.current_pages, report.legacy_pages
                        );
                        if !report.gaps.is_empty() {
                            report_text.push_str("Source notes and coverage gaps:\n");
                            for gap in &report.gaps {
                                report_text.push_str(&format!("• {gap}\n"));
                            }
                        }
                        if !report.notes.is_empty() {
                            report_text.push_str("\nOfficial publication order (oldest first):\n");
                        }
                        for row in &report.notes {
                            report_text.push_str(&format!("{} · {} · {}\n", row.published_at, row.title, row.note.source()));
                        }
                        t.buffer().set_text(&report_text);
                        let count = report.notes.len();
                        let client_source = report.client_source.as_ref().map(|source| match source {
                            Ok(staged) => format!(" GGG live client {}: {} source archive staged ({} bytes, {} individually verified files, {} normalization tables; {} exact gem rows and {} item/modifier rows staged in native SQLite modules; {} physical passives normalized). Official planner tree: {}. Unique references: {}. Catalog and calculator inputs independently verified before Apply; only modeled mechanics are calculated.", staged.release.version, staged.provider, staged.release.bytes, staged.verified_members, staged.verified_tables, staged.normalized_gems.map_or_else(||"not yet".into(),|n|n.to_string()), staged.normalized_items.map_or_else(||"not yet".into(),|n|n.to_string()), staged.normalized_nodes.map_or_else(||"not yet".into(),|n|n.to_string()), staged.official_tree_nodes.map_or_else(||staged.official_tree_error.clone().unwrap_or_else(||"not yet".into()),|n|format!("{n} exact nodes with class variants")), staged.unique_templates.map_or_else(||staged.unique_reference_error.clone().unwrap_or_else(||"not yet".into()),|n|format!("{n} current reference templates, {} exact base identities",staged.unique_base_identities.unwrap_or(0)))),
                            Err(err) => format!(" Versioned game-data source unavailable: {err}"),
                        });
                        let verified_current=report.verified_current();
                        let latest_current=report.notes.iter().filter(|row| matches!(row.note.source(), SourceTopic::PoE2Community { comment: None, .. })).max_by(|a,b|a.published_at.cmp(&b.published_at)).map(|row|row.title.clone());
                        let historical_gap = report.legacy_index_end == Some(false);
                        let result = if count == 0 { Ok(Vec::new()) } else { db.stage_pull(report.notes) };
                        match result {
                            Ok(outcomes) => {
                                let newly_staged = outcomes.iter().filter(|o| matches!(o, Stage::Staged(_))).count();
                                let duplicates = outcomes.iter().filter(|o| matches!(o, Stage::Duplicate(_))).count();
                                let conflicts = outcomes.len().saturating_sub(newly_staged + duplicates);
                                if count > 0 { refresh(); }
                                if scope == HistoryScope::All && db.read().is_ok_and(has_early) { f.set_active(false); }
                                let mut summary = format!(
                                    "{count} official notes pulled: {newly_staged} archived, {duplicates} already present, {conflicts} conflicts."
                                );
                                if let Some(title)=latest_current.as_ref(){
                                    if verified_current{summary.push_str(&format!(" Latest verified current-feed note: {title}."));}
                                    else{summary.push_str(&format!(" Newest fetched current-feed note: {title}; current coverage is incomplete."));}
                                }
                                if historical_gap { summary.push_str(" Historical coverage has a gap; see details."); }
                                if let Some(source) = client_source.as_ref() { summary.push_str(source); }
                                match prepared {
                                    Ok(ReadyPatch::Legacy(_)) if active_at_open => {
                                        summary.push_str(" The supported update is already active. Nothing to apply.");
                                    }
                                    Ok(p) => {
                                        if let Some(panel) = receipt.upgrade() {
                                            match &p {
                                                ReadyPatch::Legacy(p)=>show_receipt(&panel,"Ready to apply (not yet applied)",p.receipt()),
                                                ReadyPatch::Versioned(p)=>{while let Some(child)=panel.first_child(){panel.remove(&child);}panel.append(&note_label(&format!("Ready to apply {}: full verified current-source catalog and calculator input archive. Unmodeled combat mechanics remain explicit; saved builds and previous catalog snapshots are preserved.",p.version())));panel.set_visible(true);}
                                            }
                                        }
                                        ready.replace(Some(p));
                                        a.set_sensitive(true);
                                        summary.push_str(" The supported update is ready to apply.");
                                    }
                                    Err(e) => {
                                        summary.push_str(&format!(" Apply unavailable: {e}"));
                                    }
                                }
                                if let Some((path, art)) = art {
                                    summary.push(' ');
                                    summary.push_str(&art.summary());
                                    s.set_text(&summary);
                                    // Refresh the other catalog/editor surfaces in the
                                    // same window, except while a new patch is ready to
                                    // apply: a refresh would discard that pending plan.
                                    if art.downloaded > 0 && !a.is_sensitive() {
                                        activated(path);
                                    }
                                } else {
                                    s.set_text(&summary);
                                }
                            }
                            Err(e) => s.set_text(&format!("Patch archive rejected the pull. Nothing was applied: {e}")),
                        }
                    }
                );
            });
        }
        {
            let (pull, status, full) = (pull.downgrade(), status.downgrade(), full.downgrade());
            let selection = selection.downgrade();
            apply.connect_clicked(move |button| {
                let (Some(pull_button), Some(s), Some(f)) =
                    (pull.upgrade(), status.upgrade(), full.upgrade())
                else {
                    return;
                };
                let Some(prepared) = ready.take() else { return };
                if let Some(selection) = selection.upgrade() { selection.set_sensitive(false); }
                let selection = selection.clone();
                button.set_sensitive(false);
                pull_button.set_sensitive(false);
                f.set_sensitive(false);
                crate::options_view::begin_catalog_transition();
                s.set_text("Applying the verified changes, then checking replacement artwork…");
                let (baseline, activated, artwork) = (baseline.clone(), activated.clone(), artwork.clone());
                let (p, s, f) = (pull_button.downgrade(), s.downgrade(), f.downgrade());
                work(
                    move || (match prepared { ReadyPatch::Legacy(p)=>install(p,&baseline), ReadyPatch::Versioned(p)=>install_source(p,&baseline) }).map(|outcome| {
                        let art = artwork(&outcome.path, &|| false);
                        (outcome, art)
                    }).map_err(|e| e.to_string()),
                    move |response| {
                        if let Some(p) = p.upgrade() { p.set_sensitive(true); }
                        if let Some(f) = f.upgrade() { f.set_sensitive(true); }
                        if let Some(selection) = selection.upgrade() { selection.set_sensitive(true); }
                        let status = s.upgrade();
                        match response {
                            Ok(Ok((outcome, art))) if outcome.changed || !active_at_open || art.downloaded > 0 => {
                                if let Some(s) = &status {
                                    s.set_text(&format!("Applied. {} Refreshing the active catalog…", art.summary()));
                                }
                                // Apply can finish after navigating elsewhere. The
                                // window should still reload the installed data.
                                activated(outcome.path);
                            }
                            other => {
                                crate::options_view::finish_catalog_transition();
                                if let Some(s) = status {
                                match other {
                                    Ok(Ok((_, art))) => s.set_text(&format!("The supported catalog update is already active. {}", art.summary())),
                                    Ok(Err(e)) => s.set_text(&format!("Nothing was applied: {e}. Pull again to retry.")),
                                    Err(()) => s.set_text("The patch worker stopped without a result. Pull again to retry."),
                                }
                                }
                            },
                        }
                    },
                );
            });
        }
    }
}

struct PatchUpdate {
    root: gtk::Box,
    pull: gtk::Button,
    apply: gtk::Button,
    cancel: gtk::Button,
    status: gtk::Label,
    full: gtk::CheckButton,
    report: gtk::TextView,
    receipt: gtk::Box,
    selection: gtk::Box,
    active_at_open: bool,
    artwork_release: Option<PathBuf>,
}

pub fn page(
    win: &gtk::ApplicationWindow,
    data: &Path,
    baseline: &Path,
    activated: Rc<dyn Fn(PathBuf)>,
) -> gtk::Box {
    page_with_worker(
        win,
        data,
        baseline,
        activated,
        Arc::new(|scope, stop| {
            let mut pulled = pull_history(scope, || stop.load(Ordering::Relaxed));
            if !pulled.cancelled && !stop.load(Ordering::Relaxed) {
                pulled.client_source = Some(
                    patches::client_source::discover_and_stage(&stop).and_then(|mut source| {
                        let verified = patches::source_tables::load_staged(&source)?;
                        let mut gems = catalog::source_skills::normalize_gems(
                            &verified.tables["skill_gems.min.json"],
                            &verified.tables["skills.min.json"],
                        )?;
                        if verified.tables.contains_key("calculator/Minions.min.json") {
                            catalog::source_granted_commands::apply_contract(&mut gems,catalog::source_actors::Inputs{
                                raw_skills:&verified.tables["skills.min.json"],actors:&verified.tables["calculator/Minions.min.json"],actor_actions:&verified.tables["calculator/Skills/minion.min.json"],misc:&verified.tables["calculator/Misc.min.json"],level_scaling:&verified.tables["level_scaling.min.json"],default_monster_stats:&verified.tables["default_monster_stats.min.json"]
                            },&verified.tables["game_constants.min.json"],&verified.tables["monsters.min.json"],&verified.tables["character_constants.min.json"],&verified.tables["passive_skill_trees/Default.min.json"])?;
                            catalog::source_minion_weapon::apply(&mut gems,catalog::source_actors::Inputs{
                                raw_skills:&verified.tables["skills.min.json"],actors:&verified.tables["calculator/Minions.min.json"],actor_actions:&verified.tables["calculator/Skills/minion.min.json"],misc:&verified.tables["calculator/Misc.min.json"],level_scaling:&verified.tables["level_scaling.min.json"],default_monster_stats:&verified.tables["default_monster_stats.min.json"]
                            },&verified.tables["monsters.min.json"],&verified.tables["calculator/Skills/act_int.min.json"]);
catalog::source_minion_weapon::apply_class_grant(&mut gems,&verified.tables["passive_skill_trees/Default.min.json"]);
                            catalog::source_minion_rage::apply(&mut gems,catalog::source_actors::Inputs{
                                raw_skills:&verified.tables["skills.min.json"],actors:&verified.tables["calculator/Minions.min.json"],actor_actions:&verified.tables["calculator/Skills/minion.min.json"],misc:&verified.tables["calculator/Misc.min.json"],level_scaling:&verified.tables["level_scaling.min.json"],default_monster_stats:&verified.tables["default_monster_stats.min.json"]
                            },&verified.tables["monsters.min.json"],&verified.tables["calculator/Skills/act_int.min.json"],&verified.tables["game_constants.min.json"],&verified.tables["character_constants.min.json"]);
                            catalog::source_minion_ice_armour::apply(&mut gems,catalog::source_actors::Inputs{
                                raw_skills:&verified.tables["skills.min.json"],actors:&verified.tables["calculator/Minions.min.json"],actor_actions:&verified.tables["calculator/Skills/minion.min.json"],misc:&verified.tables["calculator/Misc.min.json"],level_scaling:&verified.tables["level_scaling.min.json"],default_monster_stats:&verified.tables["default_monster_stats.min.json"]
                            },&verified.tables["monsters.min.json"],&verified.tables["calculator/Skills/act_int.min.json"],&verified.tables["game_constants.min.json"]);



                            catalog::source_companions::apply(&mut gems,&verified.tables);
                        }
                        let archive_dir = source
                            .archive
                            .parent()
                            .ok_or("Missing staged game-data directory.")?;
                        let mut counts = std::collections::BTreeMap::<String, usize>::new();
                        for r in verified.tables["uniques.min.json"]
                            .as_object()
                            .ok_or("Missing source unique identities.")?
                            .values()
                            .filter(|r| r["is_alternate_art"] != true)
                        {
                            if let Some(name) = r["name"].as_str() {
                                *counts.entry(name.into()).or_default() += 1;
                            }
                        }
                        let variants = counts
                            .into_iter()
                            .filter(|(_, count)| *count > 1)
                            .map(|(name, _)| name)
                            .collect();
                        let references = patches::discovery::unique_templates::fetch_and_stage(
                            archive_dir,
                            &variants,
                        );
                        let revision = references.as_ref().map_or_else(
                            |_| "unique-reference-unavailable".into(),
                            |r| format!("unique-{}", r.sha256),
                        );
                        let dir = archive_dir
                            .join(catalog::source_snapshot::ADAPTER_DIRECTORY)
                            .join(revision);
                        std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
                        source.normalized_gems = Some(catalog::source_skills::stage_projection(
                            &dir.join("normalized-skill-rows.json"),
                            &source.release.version,
                            &source.release.sha256,
                            &gems,
                        )?);
                        let table = |name| {
                            verified
                                .tables
                                .get(name)
                                .ok_or("Required source normalization table is absent.")
                        };
                        let mut items =
                            catalog::source_items::normalize(catalog::source_items::Inputs {
                                bases: table("base_items.min.json")?,
                                classes: table("item_classes.min.json")?,
                                gems: table("skill_gems.min.json")?,
                                mods: table("mods.min.json")?,
                                pools: table("mods_by_base.min.json")?,
                                augments: table("augments.min.json")?,
                                uniques: table("uniques.min.json")?,
                                unique_details: table("unique_details.min.json")?,
                            })?;
                        match references {
                            Ok(references) => {
                                let coverage = catalog::source_items::apply_unique_references(
                                    &mut items,
                                    &references.cards,
                                    &references.sha256,
                                )?;
                                source.unique_templates = coverage["matched_templates"]
                                    .as_u64()
                                    .and_then(|n| usize::try_from(n).ok());
                                source.unique_base_identities = coverage["exact_base_identities"]
                                    .as_u64()
                                    .and_then(|n| usize::try_from(n).ok());
                            }
                            Err(e) => source.unique_reference_error = Some(e),
                        }
                        catalog::source_art::bind_verified_paths(&mut gems,&mut items,table("base_items.min.json")?)?;
                        catalog::source_snapshot::stage_modules(
                            &dir.join("normalized-modules"),
                            &source.release.version,
                            &source.release.sha256,
                            &gems,
                            &items,
                        )
                        .map_err(|e| e.to_string())?;
                        source.normalized_items = Some(items.rows.len());
                        let graph = catalog::source_tree::normalize(
                            table("passive_skill_trees/Default.min.json")?,
                            table("characters.min.json")?,
                            table("ascendancies.min.json")?,
                        )?;
                        source.normalized_nodes = Some(catalog::source_tree::stage(
                            &dir.join("normalized-passive-source.json"),
                            &source.release.version,
                            &source.release.sha256,
                            &graph,
                        )?);
                        // Exact official release commit carries the class variants;
                        // reconcile it with the current client graph before writing
                        // the native planner tree. Keep prior source stages if GGG
                        // has not yet published its matching release.
                        let official_result = (|| -> Result<usize, String> {
                            let official = patches::official_tree::discover_and_stage(
                                &source.release.version,
                                archive_dir,
                            )?;
                            let combined = catalog::source_snapshot::assemble_candidate(
                                &dir,
                                catalog::source_snapshot::CombinedInputs {
                                    version: &source.release.version,
                                    archive_sha: &source.release.sha256,
                                    manifest_sha: &source.release.manifest_sha256,
                                    gems: &gems,
                                    items: &items,
                                    official: &official.tree,
                                    graph: &graph,
                                    official_sha: &official.sha256,
                                },
                            )
                            .map_err(|e| e.to_string())?;
                            if verified.tables.contains_key("calculator/Minions.min.json")
                                && let Some(id)=combined["id"].as_str()
                                && let Some(unique_sha)=combined["identity"]["module_source"]["unique_reference_sha256"].as_str() {
                                source.activation_source=Some(patches::client_source::SourceCandidatePaths{candidate:dir.join("combined-candidates").join(id),archive_dir:archive_dir.to_path_buf(),official_dir:archive_dir.join("official-tree").join(&official.commit),unique_dir:archive_dir.join("unique-references").join(unique_sha)});
                            }
                            let receipt = &combined["identity"]["official_tree"];
                            receipt["identity"]["official_nodes"]
                                .as_u64()
                                .and_then(|n| usize::try_from(n).ok())
                                .ok_or("Invalid official tree node receipt.".into())
                        })();
                        match official_result {
                            Ok(count) => source.official_tree_nodes = Some(count),
                            Err(e) => source.official_tree_error = Some(e),
                        }
                        Ok(source)
                    }),
                );
            }
            pulled
        }),
        Arc::new(|path, cancel| crate::patch_artwork::fetch_missing(path, cancel)),
    )
}

#[cfg(test)]
pub(crate) fn page_with_pull(
    win: &gtk::ApplicationWindow,
    data: &Path,
    baseline: &Path,
    activated: Rc<dyn Fn(PathBuf)>,
    pull: impl Fn(HistoryScope, Arc<AtomicBool>) -> HistoryPull + Send + Sync + 'static,
) -> gtk::Box {
    page_with_worker(
        win,
        data,
        baseline,
        activated,
        Arc::new(pull),
        Arc::new(|_, _| crate::patch_artwork::ArtReport::default()),
    )
}

fn page_with_worker(
    win: &gtk::ApplicationWindow,
    data: &Path,
    baseline: &Path,
    activated: Rc<dyn Fn(PathBuf)>,
    source: PullFn,
    artwork: ArtworkFn,
) -> gtk::Box {
    let b = content();
    let update = PatchUpdate::new(data, baseline);
    b.append(&update.root);
    let more = gtk::Expander::new(Some("Advanced patch archive"));
    let advanced = vertical(8);
    more.set_child(Some(&advanced));
    b.append(&more);
    advanced.append(&note_label("Inspect or import archived evidence. Reviews below are for provenance audits and are not required for Pull → Apply."));
    let buttons = gtk::Box::new(gtk::Orientation::Horizontal, 7);
    let idx = gtk::LinkButton::with_label(patches::OFFICIAL_INDEX, "Official GGG patch-note index");
    let file = gtk::Button::with_label("Import local note");
    let review = gtk::Button::with_label("Review selected");
    let discover = gtk::Button::with_label("Inspect historical posts");
    for w in [
        idx.upcast_ref::<gtk::Widget>(),
        file.upcast_ref(),
        review.upcast_ref(),
        discover.upcast_ref(),
    ] {
        buttons.append(w);
    }
    advanced.append(&buttons);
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
    advanced.append(&current);
    advanced.append(&note_label("Fetch makes one anonymous request to GGG and opens a preview. Nothing is archived until you choose Stage for review."));

    advanced.append(&note_label("Local UTF-8 note format: poe2-patch-note-v1 on the first line; Version:, Date-UTC: and Source: on the following lines; blank line; exact note body."));
    let msg = note_label("");
    advanced.append(&msg);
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
            update
                .status
                .set_text(&format!("Patch archive unavailable: {e}"));
            update.pull.set_sensitive(false);
            fetch.set_sensitive(false);
            return b;
        }
    };
    let select = gtk::DropDown::from_strings(&[]);
    select.set_hexpand(true);
    select.update_property(&[gtk::accessible::Property::Label("Archived patch note")]);
    advanced.append(&select);
    let logs = editor();
    logs.set_editable(false);
    logs.update_property(&[gtk::accessible::Property::Label(
        "Patch note text and review evidence",
    )]);
    let show = scrolled(&logs);
    show.set_min_content_height(125);
    advanced.append(&show);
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
        let db = db.clone();
        run.connect_clicked(move |_| {
            let output = plan(&text(&steps)).and_then(|p| db.read().map(|a| coverage(&a, &p)));
            result
                .buffer()
                .set_text(&output.unwrap_or_else(|e| e.to_string()));
        });
    }
    d.set_child(Some(&area));
    advanced.append(&d);
    refresh();
    update.connect(
        db,
        baseline.to_path_buf(),
        activated,
        source,
        artwork,
        refresh,
    );
    b
}
