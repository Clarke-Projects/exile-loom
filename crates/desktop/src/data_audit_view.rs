use crate::{content, heading, label, scrolled};
use catalog::candidate::{CandidateReport, Severity, compare};
use gtk::prelude::*;
use gtk4 as gtk;
use std::{path::Path, sync::mpsc, time::Duration};

fn report(input: CandidateReport) -> String {
    let mut out = vec![
        format!(
            "Candidate: {}",
            input.candidate_id.as_deref().unwrap_or("unidentified")
        ),
        if input.reviewable {
            "Structurally reviewable. The candidate is not authenticated, approved or active."
                .into()
        } else {
            "Blocked. The pinned app catalog is unchanged.".into()
        },
        String::new(),
    ];
    for item in input.diagnostics {
        out.push(format!(
            "{}: {}",
            if item.severity == Severity::Blocking {
                "BLOCKING"
            } else {
                "REVIEW"
            },
            item.message
        ));
    }
    out.push(String::new());
    for r in input.tables {
        out.push(format!(
            "{} / {}: {} → {} rows · +{} added, −{} removed, {} changed",
            r.module, r.table, r.baseline_count, r.candidate_count, r.added, r.removed, r.changed
        ));
        for (prefix, examples) in [
            ("+", &r.added_examples),
            ("−", &r.removed_examples),
            ("~", &r.changed_examples),
        ] {
            if !examples.is_empty() {
                out.push(format!("  {prefix} {}", examples.join(", ")));
            }
        }
    }
    if input.aliases.compared {
        let a = input.aliases;
        out.push(String::new());
        out.push(format!("Passive aliases: {} unresolved, {} remapped; ambiguous {} → {}; missing aliases {} → {}.",
            a.unresolved_aliases,a.remapped_aliases,a.baseline_ambiguous_aliases,a.candidate_ambiguous_aliases,
            a.baseline_missing_node_aliases,a.candidate_missing_node_aliases));
        out.extend(
            a.unresolved_examples
                .iter()
                .map(|s| format!("  Unresolved: {s}")),
        );
        out.extend(
            a.remapped_examples
                .iter()
                .map(|s| format!("  Remapped: {s}")),
        );
    } else {
        out.push("Passive aliases could not be compared for this candidate.".into());
    }
    out.join("\n")
}
pub fn page(win: &gtk::ApplicationWindow, release: &Path) -> gtk::Box {
    let b = content();
    b.append(&heading("Catalog candidate audit"));
    b.append(&label(&format!(
        "Active release: {} · pinned native baseline.",
        catalog::DATASET
    )));
    b.append(&label("Compare the known modular SQLite files in a candidate folder. This checks file checksums and row/schema changes; it does not trust or activate a new release. Patch review and numerical fixture tests are separate gates."));
    let r = gtk::Box::new(gtk::Orientation::Horizontal, 7);
    let select = gtk::Button::with_label("Choose a candidate folder");
    let copy = gtk::Button::with_label("Copy review report");
    copy.set_sensitive(false);
    r.append(&select);
    r.append(&copy);
    b.append(&r);
    let msg = label("");
    msg.add_css_class("planner-note");
    b.append(&msg);
    let log = gtk::TextView::builder()
        .editable(false)
        .monospace(true)
        .wrap_mode(gtk::WrapMode::WordChar)
        .left_margin(10)
        .right_margin(10)
        .top_margin(8)
        .build();
    log.update_property(&[gtk::accessible::Property::Label(
        "Catalog comparison report",
    )]);
    b.append(&scrolled(&log));
    {
        let w = win.downgrade();
        let base = release.to_owned();
        let report = log.clone();
        let copied = copy.clone();
        let hint = msg.clone();
        select.connect_clicked(move |button| {
            let Some(w) = w.upgrade() else { return };
            let (button, base, report, copied, hint) = (
                button.downgrade(),
                base.clone(),
                report.downgrade(),
                copied.downgrade(),
                hint.downgrade(),
            );
            gtk::FileDialog::builder()
                .title("Select a staged native catalog directory")
                .modal(true)
                .build()
                .select_folder(Some(&w), None::<&gtk::gio::Cancellable>, move |result| {
                    let (Some(b), Some(h), Some(c)) =
                        (button.upgrade(), hint.upgrade(), copied.upgrade())
                    else {
                        return;
                    };
                    let path = match result {
                        Ok(f) => match f.path() {
                            Some(p) => p,
                            None => {
                                h.set_text("Select a local folder rather than a remote URI.");
                                return;
                            }
                        },
                        Err(e) if e.matches(gtk::DialogError::Dismissed) => return,
                        Err(e) => {
                            h.set_text(&e.to_string());
                            return;
                        }
                    };
                    let archive = path.file_name().unwrap_or_default().to_string_lossy();
                    h.set_text(&format!("Checking {archive} against the pinned baseline…"));
                    b.set_sensitive(false);
                    c.set_sensitive(false);
                    if let Some(log) = report.upgrade() {
                        log.buffer().set_text("");
                    }
                    let (send, recv) = mpsc::sync_channel(1);
                    std::thread::spawn(move || {
                        let output = compare(&base, &path)
                            .map(crate::data_audit_view::report)
                            .map_err(|e| e.to_string());
                        let _ = send.send(output);
                    });
                    gtk::glib::timeout_add_local(Duration::from_millis(100), move || {
                        let (Some(b), Some(h), Some(c), Some(v)) = (
                            button.upgrade(),
                            hint.upgrade(),
                            copied.upgrade(),
                            report.upgrade(),
                        ) else {
                            return gtk::glib::ControlFlow::Break;
                        };
                        match recv.try_recv() {
                            Ok(Ok(out)) => {
                                h.set_text("Audit complete. No active catalog or build changed.");
                                v.buffer().set_text(&out);
                                c.set_sensitive(true);
                                b.set_sensitive(true);
                            }
                            Ok(Err(e)) => {
                                h.set_text(&e);
                                b.set_sensitive(true);
                            }
                            Err(mpsc::TryRecvError::Disconnected) => {
                                h.set_text("Catalog audit stopped before completion.");
                                b.set_sensitive(true);
                            }
                            Err(mpsc::TryRecvError::Empty) => {
                                return gtk::glib::ControlFlow::Continue;
                            }
                        }
                        gtk::glib::ControlFlow::Break
                    });
                });
        });
    }
    copy.connect_clicked(move |w| {
        let b = log.buffer();
        let s = b.text(&b.start_iter(), &b.end_iter(), true);
        gtk::prelude::WidgetExt::display(w).clipboard().set_text(&s);
        msg.set_text("Catalog audit copied.");
    });
    b
}
