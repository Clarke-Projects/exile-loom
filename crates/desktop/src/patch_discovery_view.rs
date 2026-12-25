use crate::{content, heading, label, scrolled};
use gtk::prelude::*;
use gtk4 as gtk;
use patches::{
    DateUtc, Note, Stage,
    current::{HistoryPull, HistoryScope, pull_history},
    discovery::{DiscoveredTopic, Discovery, TopicPost, discover_index_from, fetch_topic},
};
use std::{
    cell::{Cell, RefCell},
    rc::Rc,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
        mpsc,
    },
    time::Duration,
};

fn note(s: &str) -> gtk::Label {
    let l = label(s);
    l.add_css_class("planner-note");
    l
}
fn task<T: Send + 'static, E: std::fmt::Display>(
    request: impl FnOnce() -> Result<T, E> + Send + 'static,
    done: impl FnOnce(Result<T, String>) + 'static,
) {
    let (tx, rx) = mpsc::sync_channel(1);
    std::thread::spawn(move || {
        let _ = tx.send(request().map_err(|e| e.to_string()));
    });
    let done = RefCell::new(Some(done));
    gtk::glib::timeout_add_local(Duration::from_millis(86), move || match rx.try_recv() {
        Ok(result) => {
            if let Some(f) = done.borrow_mut().take() {
                f(result);
            }
            gtk::glib::ControlFlow::Break
        }
        Err(mpsc::TryRecvError::Empty) => gtk::glib::ControlFlow::Continue,
        Err(mpsc::TryRecvError::Disconnected) => {
            if let Some(f) = done.borrow_mut().take() {
                f(Err("Patch discovery closed unexpectedly.".into()));
            }
            gtk::glib::ControlFlow::Break
        }
    });
}
// Cancellation is authoritative even when the worker sent its report just
// before the UI processed the Cancel click (the channel is polled).
fn accepted_history(
    result: Result<HistoryPull, String>,
    stop: &AtomicBool,
) -> Result<Option<HistoryPull>, String> {
    if stop.load(Ordering::Relaxed) {
        return Ok(None);
    }
    result.map(|report| (!report.cancelled).then_some(report))
}
fn stage_message(s: Stage) -> &'static str {
    match s {
        Stage::Staged(_) => "Staged for local review. Catalogue unchanged.",
        Stage::Duplicate(_) => "This verified transcript is already archived.",
        Stage::Conflict { .. } => {
            "Conflicting source text was retained separately for manual review."
        }
    }
}
pub fn open(win: &gtk::ApplicationWindow, db: Rc<patches::store::Store>, refresh: Rc<dyn Fn()>) {
    let d = gtk::Window::builder()
        .transient_for(win)
        .title("Official patch discovery")
        .modal(true)
        .default_width(790)
        .default_height(655)
        .build();
    d.add_css_class("planner-app");
    let ui = content();
    ui.append(&heading("Official GGG patch notes"));
    ui.append(&note("Pull the current feed or the full official archive in batches, or inspect a specific historical first post below. Acquiring evidence never changes the active catalogue."));
    let bulk = gtk::Button::with_label("Open patch history pull…");
    {
        let (w, db, refresh) = (d.downgrade(), db.clone(), refresh.clone());
        bulk.connect_clicked(move |_| {
            if let Some(window) = w.upgrade() {
                open_history(&window, db.clone(), refresh.clone());
            }
        });
    }
    ui.append(&bulk);
    let row = gtk::Box::new(gtk::Orientation::Horizontal, 7);
    let primary = gtk::LinkButton::with_label(
        "https://pathofexile2.com/community/post/683",
        "Open current official notes",
    );
    let first = gtk::SpinButton::with_range(1., 1000., 1.);
    first.set_value(1.);
    first.update_property(&[gtk::accessible::Property::Label(
        "First historical forum page",
    )]);
    let scan = gtk::Button::with_label("Scan next 2 pages");
    row.append(&primary);
    row.append(&label("Start page"));
    row.append(&first);
    row.append(&scan);
    ui.append(&row);
    let status = note("");
    ui.append(&status);
    let select = gtk::DropDown::from_strings(&[]);
    select.set_hexpand(true);
    select.update_property(&[gtk::accessible::Property::Label(
        "Historical staff-origin topic",
    )]);
    ui.append(&select);
    let fetch = gtk::Button::with_label("Fetch selected first post");
    fetch.set_sensitive(false);
    ui.append(&fetch);
    let record = gtk::TextView::builder()
        .wrap_mode(gtk::WrapMode::WordChar)
        .editable(false)
        .left_margin(10)
        .top_margin(8)
        .build();
    record.update_property(&[gtk::accessible::Property::Label("Official post preview")]);
    ui.append(&scrolled(&record));
    let out = gtk::Box::new(gtk::Orientation::Horizontal, 6);
    let date = gtk::Entry::builder()
        .max_length(10)
        .placeholder_text("Verified UTC date (YYYY-MM-DD)")
        .hexpand(true)
        .build();
    let stage = gtk::Button::with_label("Stage displayed transcript");
    stage.set_sensitive(false);
    out.append(&date);
    out.append(&stage);
    ui.append(&out);
    ui.append(&note("The legacy site displays localized times. A UTC date is prefilled only when the official page identifies an unambiguous offset or supported timezone. Staging is not approval."));
    d.set_child(Some(&ui));
    let topics = Rc::new(RefCell::new(Vec::<DiscoveredTopic>::new()));
    let fetched = Rc::new(RefCell::new(None::<(DiscoveredTopic, TopicPost)>));
    let busy = Rc::new(Cell::new(false));
    {
        let (root, s, select, fetch, stage, topics, fetched, date, record, busy) = (
            d.downgrade(),
            status.clone(),
            select.clone(),
            fetch.clone(),
            stage.clone(),
            topics.clone(),
            fetched.clone(),
            date.clone(),
            record.clone(),
            busy.clone(),
        );
        scan.connect_clicked(move |scan|{
            if busy.replace(true){return;}
            first.update();
            let start=first.value_as_int() as u16;
            scan.set_sensitive(false);fetch.set_sensitive(false);stage.set_sensitive(false);
            s.set_text("Reading the public historical index…");
            let (root,s,select,fetch,stage,topics,fetched,date,record,busy,scan,first)=(root.clone(),s.clone(),select.clone(),fetch.clone(),stage.clone(),topics.clone(),fetched.clone(),date.clone(),record.clone(),busy.clone(),scan.downgrade(),first.downgrade());
            task(move ||discover_index_from(start,2),move |result:Result<Discovery,String>|{
                if root.upgrade().is_none(){return;}
                busy.set(false);
                if let Some(b)=scan.upgrade(){b.set_sensitive(true);}
                match result{
                    Ok(r)=>{
                        let skipped=r.pages.iter().map(|p|p.skipped_non_staff+p.ambiguous_rows).sum::<usize>();
                        let description=format!("{} staff-origin topics across {} page(s) · {} rows skipped or ambiguous. {}",
                            r.topics.len(),r.pages.len(),skipped,
                            r.resume_page.map_or_else(||"No verified next page in this scan.".into(),|n|format!("Resume from page {n}.")));
                        let options=r.topics.iter().map(|t|format!("{} · {}",t.title,t.author)).collect::<Vec<_>>();
                        topics.replace(r.topics);
                        fetched.take();
                        date.set_text("");
                        record.buffer().set_text("");
                        stage.set_sensitive(false);
                        select.set_model(Some(&gtk::StringList::new(&options.iter().map(String::as_str).collect::<Vec<_>>())));
                        select.set_selected(if options.is_empty(){gtk::INVALID_LIST_POSITION}else{0});
                        fetch.set_sensitive(!options.is_empty());
                        if let Some((resume,first))=r.resume_page.zip(first.upgrade()){first.set_value(f64::from(resume));}
                        s.set_text(&description);
                    },
                    Err(e)=>{s.set_text(&e);fetch.set_sensitive(!topics.borrow().is_empty());}
                }
            });
        });
    }
    {
        let (f, st, date, record) = (fetched.clone(), stage.clone(), date.clone(), record.clone());
        select.connect_selected_notify(move |_| {
            f.take();
            st.set_sensitive(false);
            date.set_text("");
            record.buffer().set_text("");
        });
    }
    {
        let (root, s, select, stage, topics, fetched, date, record, busy) = (
            d.downgrade(),
            status.clone(),
            select.clone(),
            stage.clone(),
            topics.clone(),
            fetched.clone(),
            date.clone(),
            record.clone(),
            busy.clone(),
        );
        fetch.connect_clicked(move |button|{
            if busy.replace(true){return;}
            let Some(topic)=topics.borrow().get(select.selected() as usize).cloned()else{busy.set(false);return;};
            button.set_sensitive(false);select.set_sensitive(false);stage.set_sensitive(false);
            s.set_text("Reading the selected first post…");
            let request=topic.clone();
            let (s,select,stage,date,record,fetched,busy,button,root)=(s.clone(),select.clone(),stage.clone(),date.clone(),record.clone(),fetched.clone(),busy.clone(),button.downgrade(),root.clone());
            task(move ||fetch_topic(&request),move |result|{
                if root.upgrade().is_none(){return;}
                if let Some(b)=button.upgrade(){b.set_sensitive(true);}
                select.set_sensitive(true);busy.set(false);
                match result{
                    Ok(p)=>{
                        let shown=p.posted.display.as_deref().unwrap_or("Date not displayed");
                        let mut content=format!("{}\n{}\n{} · {}\n\n{}",p.title,p.topic,p.author,shown,p.text);
                        let migration=!p.community_links.is_empty();
                        if migration{
                            content.push_str("\n\nOfficial PoE2 site links in this post:\n");
                            content.push_str(&p.community_links.join("\n"));
                        }
                        record.buffer().set_text(&content);
                        if let Some(known)=p.posted.date_utc{date.set_text(&known.to_string());}
                        stage.set_sensitive(topic.title_version.is_some()&&!migration);
                        s.set_text(if migration{"This post links to the new official site. Import the verified note itself rather than staging this link."}else{"First staff post loaded. Nothing was saved or applied."});
                        fetched.replace(Some((topic,p)));
                    },
                    Err(e)=>{fetched.take();date.set_text("");record.buffer().set_text("");s.set_text(&e);}
                }
            });
        });
    }
    {
        let status = status.clone();
        stage.connect_clicked(move |button| {
            let f = fetched.borrow();
            let Some((t, p)) = f.as_ref() else { return };
            let Some(version) = t.title_version else {
                return;
            };
            if !p.community_links.is_empty() {
                return;
            }
            let written = date.text().parse::<DateUtc>();
            let result = (|| -> Result<Stage, Box<dyn std::error::Error>> {
                let utc = written?;
                if p.posted.date_utc.is_some_and(|d| d != utc) {
                    return Err("Use the explicit UTC date supplied by the official post.".into());
                }
                let data = Note::new(version, utc, p.topic, &p.text)?;
                db.stage(data)
            })();
            match result {
                Ok(value) => {
                    refresh();
                    status.set_text(stage_message(value));
                    button.set_sensitive(false);
                }
                Err(e) => status.set_text(&e.to_string()),
            }
        });
    }
    d.present();
}
fn history_preview(report: &HistoryPull) -> String {
    let mut out = String::new();
    if !report.gaps.is_empty() {
        out.push_str("Coverage gaps (no rules will be applied):\n");
        for gap in &report.gaps {
            out.push_str(&format!("• {gap}\n"));
        }
        out.push('\n');
    }
    out.push_str("Official publication order (oldest first):\n");
    for entry in &report.notes {
        out.push_str(&format!(
            "{}  ·  {}\n{}\n\n",
            entry.published_at.replace(".000000000Z", "Z"),
            entry.title,
            entry.note.source(),
        ));
    }
    out
}

pub(crate) fn open_history(
    parent: &impl IsA<gtk::Window>,
    db: Rc<patches::store::Store>,
    refresh: Rc<dyn Fn()>,
) {
    let window = gtk::Window::builder()
        .transient_for(parent)
        .title("Pull official PoE2 patch history")
        .modal(true)
        .default_width(850)
        .default_height(650)
        .build();
    window.add_css_class("planner-app");
    let ui = content();
    ui.append(&heading("Pull official PoE2 patch notes"));
    ui.append(&note(
        "Pull English staff notes from Grinding Gear Games. Current covers the new site starting at 1.0; full history also reads the paginated Early Access forum and its staff posts. Full history can take a few minutes. Missing or unverifiable notes are listed explicitly. Pulling and staging do not change game data.",
    ));
    let row = gtk::Box::new(gtk::Orientation::Horizontal, 7);
    let current = gtk::Button::with_label("Pull 1.0 onward");
    let full = gtk::Button::with_label("Pull full history");
    let cancel = gtk::Button::with_label("Cancel pull");
    let stage = gtk::Button::with_label("Stage verified notes for review");
    cancel.set_sensitive(false);
    stage.set_sensitive(false);
    row.append(&current);
    row.append(&full);
    row.append(&cancel);
    row.append(&stage);
    ui.append(&row);
    let status = note("Nothing has been pulled yet.");
    ui.append(&status);
    let preview = gtk::TextView::builder()
        .wrap_mode(gtk::WrapMode::WordChar)
        .editable(false)
        .monospace(true)
        .left_margin(10)
        .top_margin(8)
        .build();
    preview.update_property(&[gtk::accessible::Property::Label(
        "Patch pull coverage and publication order",
    )]);
    ui.append(&scrolled(&preview));
    window.set_child(Some(&ui));
    let state = Rc::new(RefCell::new(None::<HistoryPull>));
    let stop = Arc::new(AtomicBool::new(false));
    {
        let c = stop.clone();
        let s = status.clone();
        cancel.connect_clicked(move |b| {
            c.store(true, Ordering::Relaxed);
            b.set_sensitive(false);
            s.set_text("Stopping after the current request…");
        });
        let c = stop.clone();
        window.connect_close_request(move |_| {
            c.store(true, Ordering::Relaxed);
            gtk::glib::Propagation::Proceed
        });
    }
    for (button, scope) in [
        (&current, HistoryScope::Current),
        (&full, HistoryScope::All),
    ] {
        let (w, c, f, x, st, s, p, a, stop) = (
            window.downgrade(),
            current.downgrade(),
            full.downgrade(),
            cancel.downgrade(),
            stage.downgrade(),
            status.clone(),
            preview.clone(),
            state.clone(),
            stop.clone(),
        );
        button.connect_clicked(move |_| {
            let (Some(c), Some(f), Some(x), Some(st)) = (c.upgrade(), f.upgrade(), x.upgrade(), st.upgrade()) else { return };
            c.set_sensitive(false);
            f.set_sensitive(false);
            x.set_sensitive(true);
            st.set_sensitive(false);
            stop.store(false, Ordering::Relaxed);
            a.take();
            p.buffer().set_text("");
            s.set_text(if scope == HistoryScope::All { "Reading both official archives… This can take a few minutes." } else { "Reading the current official patch feed…" });
            let request_stop = stop.clone();
            let finish_stop = stop.clone();
            let (w, s, p, a) = (w.clone(), s.clone(), p.clone(), a.clone());
            task(move || Ok::<_, String>(pull_history(scope, || request_stop.load(Ordering::Relaxed))), move |result| {
                if w.upgrade().is_none() { return; }
                c.set_sensitive(true);
                f.set_sensitive(true);
                x.set_sensitive(false);
                match accepted_history(result, &finish_stop) {
                    Ok(None) => s.set_text("Pull canceled. No notes were staged."),
                    Ok(Some(report)) => {
                        let description = format!(
                            "{} verified notes · {} current and {} historical page(s) · {} reported gap(s). {}",
                            report.notes.len(), report.current_pages, report.legacy_pages, report.gaps.len(),
                            if report.clean_indexes() { "Requested official indexes reached their verified ends." } else { "Coverage is partial; check the report." },
                        );
                        s.set_text(&description);
                        p.buffer().set_text(&history_preview(&report));
                        st.set_sensitive(!report.notes.is_empty());
                        a.replace(Some(report));
                    }
                    Err(e) => s.set_text(&e),
                }
            });
        });
    }
    stage.connect_clicked(move |button| {
        let snapshot = state.borrow();
        let Some(report) = snapshot.as_ref() else { return };
        match db.stage_pull(report.notes.clone()) {
            Ok(outcomes) => {
                let staged = outcomes.iter().filter(|s| matches!(s, Stage::Staged(_))).count();
                let duplicates = outcomes.iter().filter(|s| matches!(s, Stage::Duplicate(_))).count();
                let conflicts = outcomes.len().saturating_sub(staged + duplicates);
                status.set_text(&format!("Staged {staged}; already archived {duplicates}; conflicting originals {conflicts}. Game data unchanged."));
                button.set_sensitive(false);
                refresh();
            }
            Err(e) => status.set_text(&format!("Nothing was staged: {e}")),
        }
    });
    window.present();
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn historical_pull_cancel_wins_even_after_worker_completes() {
        let stop = AtomicBool::new(false);
        assert!(
            accepted_history(Ok(HistoryPull::default()), &stop)
                .unwrap()
                .is_some()
        );
        // Worker finished before Cancel, its pending result must not become a preview.
        let completed = Ok(HistoryPull::default());
        stop.store(true, Ordering::Relaxed);
        assert!(accepted_history(completed, &stop).unwrap().is_none());
        assert!(
            accepted_history(Err("late error".into()), &stop)
                .unwrap()
                .is_none()
        );
        stop.store(false, Ordering::Relaxed);
        assert!(
            accepted_history(
                Ok(HistoryPull {
                    cancelled: true,
                    ..HistoryPull::default()
                }),
                &stop
            )
            .unwrap()
            .is_none()
        );
        assert!(accepted_history(Err("genuine failure".into()), &stop).is_err());
    }
    #[test]
    fn history_preview_explicit_gap_and_no_application_claim() {
        let pulled = HistoryPull {
            gaps: vec!["Historical index page 2 failed.".into()],
            ..HistoryPull::default()
        };
        let text = history_preview(&pulled);
        assert!(text.contains("Coverage gaps"));
        assert!(text.contains("Historical index page 2 failed."));
        assert!(text.contains("oldest first"));
    }
}
