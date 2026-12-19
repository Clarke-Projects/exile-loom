//! Read-only before/after review for the marked build highlight overlay.
use super::*;

struct Pending {
    source: String,
    next: String,
    targets: Option<BTreeMap<String, BTreeSet<&'static str>>>,
}

fn review_text(name: &'static str) -> (gtk::TextView, gtk::ScrolledWindow) {
    let v = gtk::TextView::builder()
        .editable(false)
        .cursor_visible(false)
        .monospace(true)
        .build();
    v.set_widget_name(name);
    v.update_property(&[gtk::accessible::Property::Label(name)]);
    let area = scrolled(&v);
    area.set_min_content_height(110);
    area.set_vexpand(true);
    (v, area)
}

pub(super) fn mount(
    tabs: &gtk::Notebook,
    open: &gtk::Button,
    active: Active,
    names: Rc<BTreeSet<String>>,
    source: Rc<dyn Fn() -> String>,
    apply: Rc<dyn Fn(String)>,
) {
    let page = vertical(8);
    page.set_widget_name("build-filter-overlay-review");
    page.append(&label(
        "Review an overlay made of exact craftable equipment bases. This puts Show rules before the existing filter. It does not match an affix or item level, or install anything in game.",
    ));
    let bar = gtk::Box::new(gtk::Orientation::Horizontal, 6);
    let generate = gtk::Button::with_label("Preview from active build");
    let remove = gtk::Button::with_label("Preview removal");
    let confirm = gtk::Button::with_label("Apply reviewed overlay change");
    confirm.set_widget_name("apply-build-filter-overlay");
    confirm.set_sensitive(false);
    for button in [&generate, &remove, &confirm] {
        bar.append(button);
    }
    page.append(&bar);
    let status = label("Preview a change first. The filter draft has not been edited.");
    status.set_widget_name("build-filter-overlay-status");
    page.append(&status);
    let (reasons, reason_area) = review_text("Build target reasons");
    reasons.set_wrap_mode(gtk::WrapMode::WordChar);
    reason_area.set_vexpand(false);
    reason_area.set_min_content_height(72);
    page.append(&label("Why these bases"));
    page.append(&reason_area);
    let (before, left) = review_text("Current managed block");
    let (after, right) = review_text("Proposed managed block");
    page.append(&label("Current managed block"));
    page.append(&left);
    page.append(&label("Proposed managed block"));
    page.append(&right);
    let index = tabs.append_page(&page, Some(&gtk::Label::new(Some("Build overlay"))));

    let staged = Rc::new(RefCell::new(None::<Pending>));
    let preview = {
        let staged = staged.clone();
        let confirm = confirm.clone();
        let status = status.clone();
        let (active, names, source) = (active.clone(), names.clone(), source.clone());
        Rc::new(move |removal: bool| {
            staged.borrow_mut().take();
            confirm.set_sensitive(false);
            reasons.buffer().set_text("");
            before.buffer().set_text("");
            after.buffer().set_text("");
            let src = source();
            let result = (|| {
                let (bom, old, rest) = split_overlay(&src)?;
                before.buffer().set_text(old.unwrap_or("(none)"));
                let bases = (!removal).then(|| target_slots(&active.borrow(), &names));
                let next = match &bases {
                    Some(bases) => {
                        let description = bases
                            .iter()
                            .map(|(name, slots)| {
                                let slots = slots.iter().copied().collect::<Vec<_>>().join(", ");
                                format!("{name} · {slots}: exact base in the active build")
                            })
                            .collect::<Vec<_>>()
                            .join("\n");
                        reasons.buffer().set_text(&description);
                        derive(&src, &bases.keys().cloned().collect())?
                    }
                    None if old.is_some() => format!("{bom}{rest}"),
                    None => return Err("There is no managed build overlay to remove."),
                };
                if next.len() > MAX_BYTES {
                    return Err("The derived filter would exceed the 2 MB limit.");
                }
                let (_, new, _) = split_overlay(&next)?;
                after
                    .buffer()
                    .set_text(new.unwrap_or("(remove this block)"));
                if next == src {
                    return Err("The draft already has this overlay at the top.");
                }
                Ok((next, bases))
            })();
            match result {
                Ok((next, targets)) => {
                    let summary = match &targets {
                        Some(names) => format!(
                            "{} exact base targets. The shown rules will go at the top; bytes outside the managed block are preserved.",
                            names.len()
                        ),
                        None => "Only the shown managed block will be removed. Other rules remain as written.".to_owned(),
                    };
                    status.set_text(&summary);
                    *staged.borrow_mut() = Some(Pending {
                        source: src,
                        next,
                        targets,
                    });
                    confirm.set_sensitive(true);
                }
                Err(reason) => status.set_text(reason),
            }
        })
    };
    {
        let (tabs, preview) = (tabs.downgrade(), preview.clone());
        open.connect_clicked(move |_| {
            if let Some(tabs) = tabs.upgrade() {
                tabs.set_current_page(Some(index));
                preview(false);
            }
        });
    }
    {
        let preview = preview.clone();
        generate.connect_clicked(move |_| preview(false));
    }
    remove.connect_clicked(move |_| preview(true));
    let tabs = tabs.downgrade();
    confirm.connect_clicked(move |button| {
        let Some(pending) = staged.borrow_mut().take() else {
            return;
        };
        button.set_sensitive(false);
        if source() != pending.source
            || pending.targets.is_some_and(|targets_before| {
                target_slots(&active.borrow(), &names) != targets_before
            })
        {
            status.set_text("The draft or build targets changed. Preview again before applying.");
            return;
        }
        apply(pending.next);
        status.set_text("Applied to the draft only. Export a copy to save it.");
        if let Some(tabs) = tabs.upgrade() {
            tabs.set_current_page(Some(0));
        }
    });
}
