use crate::{content, heading, label, scrolled};
use gtk::prelude::*;
use gtk4 as gtk;
use patches::{
    DateUtc, Note, Stage,
    discovery::{DiscoveredTopic, Discovery, TopicPost, discover_index_from, fetch_topic},
};
use std::{
    cell::{Cell, RefCell},
    rc::Rc,
    sync::mpsc,
    time::Duration,
};

fn note(s: &str) -> gtk::Label {
    let l = label(s);
    l.add_css_class("planner-note");
    l
}
fn task<T: Send + 'static>(
    request: impl FnOnce() -> Result<T, patches::discovery::Error> + Send + 'static,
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
    ui.append(&heading("Historical GGG patch notes"));
    ui.append(&note("This sends an explicit, read-only request to the old public PoE2 forum. The first 1.0 entry there points to the new site; the old index is not evidence that every current patch was found. Discovery never changes the active catalogue."));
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
    ui.append(&note("The legacy site displays localized dates without an offset. Only enter a UTC date you can verify. Staging is not approval; use the archive review to confirm the evidence."));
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
