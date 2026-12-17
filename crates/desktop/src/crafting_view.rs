//! Native GTK what-if crafting worksheet. Engine owns all eligibility checks.
use crate::{clear, content, heading, label, scrolled, vertical};
use catalog::{Entry, Module};
use crafting::workbench::{
    self as bench, Affix, Block, Exclusion, ExtendedOperation, Hazard, Item, Operation, Pool,
    Provenance, Rarity, RecordedAffix,
};
use gtk::prelude::*;
use gtk4 as gtk;
use std::cell::{Cell, RefCell};
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::mpsc::{self, TryRecvError};
use std::time::Duration;

#[derive(Clone)]
enum ResultRow {
    Allowed(Affix),
    Denied(bench::Excluded),
}
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum Currency {
    Legacy(Operation),
    Extended(ExtendedOperation),
    Evidence(Hazard),
}
struct CandidateView {
    provenance: Provenance,
    candidates: Vec<Affix>,
    excluded: Vec<bench::Excluded>,
    removal: bool,
    withheld: usize,
}
fn supported_base(row: &Entry) -> bool {
    matches!(
        row.category.as_str(),
        "Wands"
            | "Staves"
            | "Sceptres"
            | "Foci"
            | "Helmets"
            | "Body Armours"
            | "Gloves"
            | "Boots"
            | "Rings"
            | "Amulets"
            | "Belts"
    )
}
fn reason(why: &Exclusion) -> String {
    match why {
        Exclusion::ItemLevel { required } => format!("Requires item level {required}"),
        Exclusion::SlotsFull(side) => format!("{side:?} slots are full"),
        Exclusion::AlreadyPresent => "Already on the item".into(),
        Exclusion::ConflictingFamily(name) => format!("Conflicting native family: {name}"),
        Exclusion::ConflictingGroup(name) => format!("Conflicting native group: {name}"),
        Exclusion::NativeTagIneligible => "Not allowed by this base's native tags".into(),
        Exclusion::UnverifiedNativeEligibility => "Native eligibility not verified".into(),
    }
}
fn erase(widget: &gtk::Box) {
    while let Some(w) = widget.first_child() {
        widget.remove(&w);
    }
}
struct View {
    release: PathBuf,
    pool: RefCell<Option<Pool>>,
    item: RefCell<Option<Item>>,
    history: RefCell<Vec<Item>>,
    cached: RefCell<Option<CandidateView>>,
    selected_removal: RefCell<Option<String>>,
    choose_remove: gtk::Button,
    reloading: Cell<bool>,
    sync_controls: Cell<bool>,
    bases: RefCell<Vec<Entry>>,
    existing_options: RefCell<Vec<Affix>>,
    shown_results: RefCell<Vec<ResultRow>>,
    input_fields: RefCell<Vec<gtk::Entry>>,
    manual_fields: RefCell<Vec<gtk::Entry>>,
    item_level: gtk::SpinButton,
    rarity: gtk::DropDown,
    op: gtk::DropDown,
    base_choices: gtk::DropDown,
    load_button: gtk::Button,
    corrupt: gtk::CheckButton,
    mirror: gtk::CheckButton,
    special: gtk::CheckButton,
    existing_pick: gtk::DropDown,
    existing_form: gtk::Box,
    existing_list: gtk::ListBox,
    record: gtk::Button,
    remove: gtk::Button,
    undo: gtk::Button,
    candidates: gtk::ListBox,
    results_filter: gtk::DropDown,
    result_query: gtk::SearchEntry,
    result_form: gtk::Box,
    apply: gtk::Button,
    use_min: gtk::Button,
    use_max: gtk::Button,
    selection: gtk::Label,
    status: gtk::Label,
    detail: gtk::Label,
    change: gtk::Label,
}
impl View {
    fn operation(&self) -> Currency {
        match self.op.selected() {
            1 => Currency::Legacy(Operation::Regal),
            2 => Currency::Extended(ExtendedOperation::Transmutation),
            3 => Currency::Extended(ExtendedOperation::Augmentation),
            4 => Currency::Extended(ExtendedOperation::Annulment),
            5 => Currency::Extended(ExtendedOperation::Chaos),
            6 => Currency::Evidence(Hazard::Vaal),
            7 => Currency::Evidence(Hazard::Chance),
            8 => Currency::Evidence(Hazard::Architect),
            _ => Currency::Legacy(Operation::Exalted),
        }
    }
    fn rarity(&self) -> Rarity {
        match self.rarity.selected() {
            1 => Rarity::Rare,
            2 => Rarity::Normal,
            3 => Rarity::Unique,
            _ => Rarity::Magic,
        }
    }
    fn supports_removal(&self) -> bool {
        matches!(
            self.operation(),
            Currency::Extended(ExtendedOperation::Annulment | ExtendedOperation::Chaos)
        )
    }
    fn select_removal(&self) {
        let Some(row) = self.existing_list.selected_row() else {
            return;
        };
        let chosen = self
            .item
            .borrow()
            .as_ref()
            .and_then(|i| i.explicits.get(row.index() as usize))
            .cloned();
        if let Some(chosen) = chosen {
            self.selected_removal.replace(Some(chosen.id));
            self.refresh();
        }
    }
    fn find(&self, key: &str) {
        let rows = catalog::search(&self.release, Module::Bases, key)
            .unwrap_or_default()
            .into_iter()
            .filter(supported_base)
            .collect::<Vec<_>>();
        let names = rows
            .iter()
            .map(|r| format!("{} · {}", r.name, r.category))
            .collect::<Vec<_>>();
        self.bases.replace(rows);
        self.base_choices.set_model(Some(&gtk::StringList::new(
            &names.iter().map(String::as_str).collect::<Vec<_>>(),
        )));
        if !names.is_empty() {
            self.base_choices.set_selected(0);
        }
        self.load_button
            .set_sensitive(!self.reloading.get() && !names.is_empty());
    }
    fn pick_pool(self: &Rc<Self>) {
        if self.reloading.replace(true) {
            return;
        }
        let Some(row) = self
            .bases
            .borrow()
            .get(self.base_choices.selected() as usize)
            .cloned()
        else {
            self.reloading.set(false);
            return;
        };
        let path = self.release.clone();
        let id = row.id;
        self.load_button.set_sensitive(false);
        self.status
            .set_text("Verifying native dataset and loading affix records…");
        let (sender, recv) = mpsc::channel();
        std::thread::spawn(move || {
            let _ = sender.send(Pool::load(&path, &id).map_err(|e| e.to_string()));
        });
        let weak = Rc::downgrade(self);
        gtk::glib::timeout_add_local(Duration::from_millis(40), move || {
            let Some(v) = weak.upgrade() else {
                return gtk::glib::ControlFlow::Break;
            };
            match recv.try_recv() {
                Ok(Ok(new)) => {
                    v.reloading.set(false);
                    v.load_button.set_sensitive(true);
                    v.new_item(new);
                }
                Ok(Err(e)) => {
                    v.reloading.set(false);
                    v.load_button.set_sensitive(true);
                    v.status.set_text(&e);
                }
                Err(TryRecvError::Disconnected) => {
                    v.reloading.set(false);
                    v.load_button.set_sensitive(true);
                    v.status
                        .set_text("Native crafting worker stopped before loading the pool.");
                }
                Err(TryRecvError::Empty) => return gtk::glib::ControlFlow::Continue,
            }
            gtk::glib::ControlFlow::Break
        });
    }
    fn new_item(&self, pool: Pool) {
        let r = self.rarity();
        let selected = Item::ordinary(
            &pool.base_id,
            self.item_level.value_as_int() as u16,
            r,
            Vec::new(),
        );
        self.history.borrow_mut().clear();
        self.selected_removal.take();
        self.change
            .set_text("New isolated scratch item; no existing affixes recorded.");
        self.pool.replace(Some(pool));
        self.item.replace(Some(selected));
        self.sync_controls_from_item();
        self.rebuild_existing_picker();
        self.refresh();
    }
    fn load_saved(self: &Rc<Self>, path: PathBuf) {
        if self.reloading.replace(true) {
            return;
        }
        let release = self.release.clone();
        let (sender, recv) = mpsc::channel();
        std::thread::spawn(move || {
            let item =
                bench::portable::read(&path).and_then(|v| bench::portable::validate(&v, &release));
            let _ = sender.send(item.map_err(|e| e.to_string()));
        });
        self.load_button.set_sensitive(false);
        self.status
            .set_text("Verifying saved item against its native pool…");
        let weak = Rc::downgrade(self);
        gtk::glib::timeout_add_local(Duration::from_millis(40), move || {
            let Some(v) = weak.upgrade() else {
                return gtk::glib::ControlFlow::Break;
            };
            let result = match recv.try_recv() {
                Ok(r) => r,
                Err(TryRecvError::Disconnected) => {
                    Err("Saved-item worker did not finish.".to_owned())
                }
                Err(TryRecvError::Empty) => return gtk::glib::ControlFlow::Continue,
            };
            v.reloading.set(false);
            v.load_button.set_sensitive(true);
            match result {
                Ok((item, pool)) => {
                    v.history.borrow_mut().clear();
                    v.selected_removal.take();
                    v.change.set_text("Restored exact ordinary rolls from a saved item. No build or game gear changed.");
                    v.pool.replace(Some(pool));
                    v.item.replace(Some(item));
                    v.sync_controls_from_item();
                    v.rebuild_existing_picker();
                    v.refresh();
                }
                Err(e) => v.status.set_text(&format!(
                    "Saved item not opened: {e}. Scratch was left unchanged."
                )),
            }
            gtk::glib::ControlFlow::Break
        });
    }
    fn save_scratch(self: &Rc<Self>, parent: Option<&gtk::Window>) {
        if self.reloading.get() {
            return;
        }
        let result = {
            let i = self.item.borrow();
            let p = self.pool.borrow();
            match (i.as_ref(), p.as_ref()) {
                (Some(i), Some(p)) => bench::portable::encode(i, p).map_err(|e| e.to_string()),
                _ => Err("Open an ordinary scratch item first.".to_owned()),
            }
        };
        let v = match result {
            Ok(v) => v,
            Err(e) => {
                self.status.set_text(&e);
                return;
            }
        };
        let dialog = gtk::FileDialog::builder()
            .title("Save exact scratch item as a new file")
            .initial_name("demon-magus-item.json")
            .build();
        let weak = Rc::downgrade(self);
        dialog.save(parent, None::<&gtk::gio::Cancellable>, move |out| {
            let Some(view) = weak.upgrade() else {
                return;
            };
            let Ok(file) = out else {
                return;
            };
            let Some(path) = file.path() else {
                view.status.set_text("Choose a local file.");
                return;
            };
            match bench::portable::write_new(&path, &v) {
                Ok(()) => view
                    .status
                    .set_text("Saved an exact scratch item; nothing equipped."),
                Err(e) => view.status.set_text(&format!(
                    "Item not saved: {e}. Use a new filename; existing files are not overwritten."
                )),
            }
        });
    }
    fn sync_controls_from_item(&self) {
        let item = self.item.borrow();
        let Some(item) = item.as_ref() else {
            return;
        };
        self.sync_controls.set(true);
        self.item_level.set_value(item.item_level.into());
        self.rarity.set_selected(match item.rarity {
            Rarity::Magic => 0,
            Rarity::Rare => 1,
            Rarity::Normal => 2,
            Rarity::Unique => 3,
        });
        self.corrupt.set_active(item.corrupted);
        self.mirror.set_active(item.mirrored);
        self.special.set_active(item.special_or_unknown_state);
        self.sync_controls.set(false);
    }
    fn edit_controls(&self) {
        if self.sync_controls.get() {
            return;
        }
        let mut item = self.item.borrow_mut();
        let Some(i) = item.as_mut() else {
            return;
        };
        i.item_level = self.item_level.value_as_int() as u16;
        i.rarity = self.rarity();
        i.corrupted = self.corrupt.is_active();
        i.mirrored = self.mirror.is_active();
        i.special_or_unknown_state = self.special.is_active();
        drop(item);
        self.refresh();
    }
    fn rebuild_existing_picker(&self) {
        let list = self
            .pool
            .borrow()
            .as_ref()
            .map(|p| p.natural_affixes().cloned().collect())
            .unwrap_or_default();
        let list: Vec<Affix> = list;
        let names = list
            .iter()
            .map(|a| format!("{:?} · ilvl {} · {}", a.side, a.item_level, a.text))
            .collect::<Vec<_>>();
        self.existing_options.replace(list);
        self.existing_pick.set_model(Some(&gtk::StringList::new(
            &names.iter().map(String::as_str).collect::<Vec<_>>(),
        )));
        self.existing_pick.set_selected(gtk::INVALID_LIST_POSITION);
        self.edit_existing();
    }
    fn fields(form: &gtk::Box, affix: Option<&Affix>) -> Vec<gtk::Entry> {
        erase(form);
        let Some(bounds) = affix.and_then(|a| a.rolls.as_ref()) else {
            return Vec::new();
        };
        bounds
            .iter()
            .map(|b| {
                let line = gtk::Box::new(gtk::Orientation::Horizontal, 7);
                let name = label(&format!("{}  [{}–{}]", b.stat_id, b.min, b.max));
                name.set_hexpand(true);
                line.append(&name);
                let field = gtk::Entry::builder()
                    .input_purpose(gtk::InputPurpose::Number)
                    .width_chars(10)
                    .build();
                if b.min == b.max {
                    field.set_text(&b.min.to_string());
                    field.set_editable(false);
                } else {
                    field.set_placeholder_text(Some("Exact value"));
                }
                line.append(&field);
                form.append(&line);
                field
            })
            .collect()
    }
    fn rolls(fields: &RefCell<Vec<gtk::Entry>>) -> Result<Vec<i64>, &'static str> {
        let fields = fields.borrow();
        if fields.is_empty() {
            return Err("No verified numeric rolls are available.");
        }
        fields
            .iter()
            .map(|w| {
                w.text()
                    .trim()
                    .parse::<i64>()
                    .map_err(|_| "Enter the exact integer for every modifier stat.")
            })
            .collect()
    }
    fn edit_existing(&self) {
        let choices = self.existing_options.borrow();
        let picked = choices.get(self.existing_pick.selected() as usize);
        self.manual_fields
            .replace(Self::fields(&self.existing_form, picked));
        self.record
            .set_sensitive(picked.is_some() && !self.manual_fields.borrow().is_empty());
    }
    fn record_existing(&self) {
        let Some(a) = self
            .existing_options
            .borrow()
            .get(self.existing_pick.selected() as usize)
            .cloned()
        else {
            return;
        };
        let vals = match Self::rolls(&self.manual_fields) {
            Ok(v) => v,
            Err(e) => {
                self.status.set_text(e);
                return;
            }
        };
        let Some(mut item) = self.item.borrow().clone() else {
            return;
        };
        let prior = item.clone();
        item.explicits.push(RecordedAffix {
            id: a.id,
            rolls: vals,
        });
        // Recording an observed roll tuple is not a simulated selection. Use the
        // engine to check ordinary starting legality; full or no candidate is okay.
        let op = if item.rarity == Rarity::Magic {
            Operation::Regal
        } else {
            Operation::Exalted
        };
        let proof = bench::preview(
            self.pool.borrow().as_ref().expect("loaded item has pool"),
            &item,
            op,
        );
        match proof {
            Ok(_) | Err(Block::Full | Block::NoKnownCandidate) => {
                self.history.borrow_mut().push(prior);
                self.item.replace(Some(item));
                self.change.set_text(
                    "Recorded an existing explicit modifier as entered. No roll was generated.",
                );
                self.refresh();
            }
            Err(e) => self.status.set_text(&e.to_string()),
        }
    }
    fn remove_existing(&self) {
        let Some(row) = self.existing_list.selected_row() else {
            return;
        };
        let i = row.index() as usize;
        let Some(mut item) = self.item.borrow().clone() else {
            return;
        };
        if i >= item.explicits.len() {
            return;
        }
        self.history.borrow_mut().push(item.clone());
        item.explicits.remove(i);
        self.item.replace(Some(item));
        self.change
            .set_text("Removed a scratch entry. This is not a simulated annulment.");
        self.refresh();
    }
    fn refresh(&self) {
        clear(&self.existing_list);
        self.remove.set_sensitive(false);
        self.choose_remove.set_sensitive(false);
        self.choose_remove.set_visible(self.supports_removal());
        self.undo.set_sensitive(!self.history.borrow().is_empty());
        let pool = self.pool.borrow();
        let item = self.item.borrow();
        let (Some(pool), Some(item)) = (pool.as_ref(), item.as_ref()) else {
            self.selection
                .set_text("Open a supported base to start an independent scenario.");
            self.cached.replace(None);
            self.rebuild_results();
            return;
        };
        let names = pool
            .natural_affixes()
            .map(|a| (&a.id, &a.text))
            .collect::<std::collections::BTreeMap<_, _>>();
        for row in &item.explicits {
            let title = names.get(&row.id).map(|s| s.as_str()).unwrap_or(&row.id);
            let selected = self.selected_removal.borrow().as_deref() == Some(row.id.as_str());
            self.existing_list.append(&label(&format!(
                "{title} · exact values {:?}{}",
                row.rolls,
                if selected && self.supports_removal() {
                    " · selected removal"
                } else {
                    ""
                }
            )));
        }
        self.selection.set_text(&format!(
            "{} · ilvl {} · {:?} · {} existing explicit{}",
            pool.base_name,
            item.item_level,
            item.rarity,
            item.explicits.len(),
            if item.explicits.len() == 1 { "" } else { "s" }
        ));
        let op = self.operation();
        if let Currency::Evidence(h) = op {
            let evidence = bench::hazard_evidence(pool, h);
            self.status.set_text(&format!(
                "{} · {}
{}",
                evidence.currency.name, evidence.known, evidence.unverified
            ));
            self.cached.take();
            self.rebuild_results();
            return;
        }
        let chosen = self
            .selected_removal
            .borrow()
            .as_deref()
            .filter(|id| item.explicits.iter().any(|a| a.id == *id))
            .map(str::to_owned);
        let checked = match op {
            Currency::Legacy(op) => bench::preview(pool, item, op).map(|p| CandidateView {
                candidates: p.candidates,
                excluded: p.excluded,
                provenance: p.provenance,
                removal: false,
                withheld: 0,
            }),
            Currency::Extended(op) => bench::preview_extended(
                pool,
                item,
                op,
                chosen.as_deref().filter(|_| self.supports_removal()),
            )
            .map(|p| CandidateView {
                candidates: p.additions,
                excluded: p.excluded,
                provenance: p.provenance,
                removal: p.removal_selected.is_some(),
                withheld: p.withheld_repeat_candidates.len(),
            }),
            Currency::Evidence(_) => unreachable!(),
        };
        let mut counts = [0usize; 2];
        for row in &item.explicits {
            if let Some(known) = pool.natural_affixes().find(|f| f.id == row.id) {
                let i = if known.side == bench::Side::Prefix {
                    0
                } else {
                    1
                };
                counts[i] += 1;
            }
        }
        match checked {
            Ok(p) => {
                let next = if self.supports_removal() && !p.removal {
                    " · choose a recorded modifier on the left first".into()
                } else if p.withheld > 0 {
                    format!(" · {} unknown repeat branches withheld", p.withheld)
                } else {
                    String::new()
                };
                self.status.set_text(&format!("{} · {} prefixes / {} suffixes · {} eligible additions · {} excluded · {} · pool {}{next} · server odds unavailable",
                    p.provenance.currency.name,counts[0],counts[1],p.candidates.len(),p.excluded.len(),p.provenance.ruleset,p.provenance.native_pool_id));
                self.cached.replace(Some(p));
            }
            Err(e) => {
                self.cached.take();
                self.status.set_text(&format!("Operation blocked: {e}"));
            }
        }
        self.rebuild_results();
    }
    fn rebuild_results(&self) {
        clear(&self.candidates);
        self.shown_results.borrow_mut().clear();
        let q = self.result_query.text().trim().to_lowercase();
        if let Some(p) = self.cached.borrow().as_ref() {
            let allowed = self.results_filter.selected() == 0;
            let items = if allowed {
                p.candidates
                    .iter()
                    .filter(|a| {
                        q.is_empty() || format!("{} {}", a.id, a.text).to_lowercase().contains(&q)
                    })
                    .cloned()
                    .map(ResultRow::Allowed)
                    .collect::<Vec<_>>()
            } else {
                p.excluded
                    .iter()
                    .filter(|a| {
                        q.is_empty()
                            || a.id.to_lowercase().contains(&q)
                            || a.why.iter().any(|e| reason(e).to_lowercase().contains(&q))
                    })
                    .cloned()
                    .map(ResultRow::Denied)
                    .collect()
            };
            for i in &items {
                let s = match i {
                    ResultRow::Allowed(a) => {
                        format!("{:?} · ilvl {} · {}", a.side, a.item_level, a.text)
                    }
                    ResultRow::Denied(a) => {
                        format!("{:?} · {}", a.side, a.id.trim_start_matches("mod:"))
                    }
                };
                self.candidates.append(&label(&s));
            }
            self.shown_results.replace(items);
        }
        self.select_result();
    }
    fn picked(&self) -> Option<ResultRow> {
        let n = self.candidates.selected_row()?.index() as usize;
        self.shown_results.borrow().get(n).cloned()
    }
    fn select_result(&self) {
        let result = self.picked();
        let ready = matches!(result,Some(ResultRow::Allowed(ref a))if a.can_choose_record());
        let mut fields = Vec::new();
        let line = match result {
            Some(ResultRow::Allowed(a)) => {
                fields = Self::fields(&self.result_form, Some(&a));
                format!(
                    "{}\n{} · {:?} · ilvl {}\nFamily: {} · Groups: {}{}",
                    a.text,
                    a.id,
                    a.side,
                    a.item_level,
                    a.family,
                    a.groups.join(", "),
                    if ready {
                        ""
                    } else {
                        "\nThis eligible branch cannot be chosen: exact joint rolls are not verified."
                    }
                )
            }
            Some(ResultRow::Denied(e)) => {
                erase(&self.result_form);
                format!(
                    "{}\n{}",
                    e.id,
                    e.why.iter().map(reason).collect::<Vec<_>>().join("\n")
                )
            }
            None => {
                erase(&self.result_form);
                self.cached
                    .borrow()
                    .as_ref()
                    .map(|p| {
                        format!(
                            "{}
{}
Select a result to inspect ranges or reasons it was excluded.",
                            crate::clean_game_text(&p.provenance.currency.description),
                            p.provenance.currency.native_id
                        )
                    })
                    .unwrap_or_else(|| {
                        "Select a result to inspect its native rule, ranges or blocking reasons."
                            .into()
                    })
            }
        };
        self.detail.set_text(&line);
        self.input_fields.replace(fields);
        let annul = matches!(
            self.operation(),
            Currency::Extended(ExtendedOperation::Annulment)
        ) && self.cached.borrow().as_ref().is_some_and(|p| p.removal);
        self.apply.set_sensitive(ready || annul);
        self.use_min.set_sensitive(ready);
        self.use_max.set_sensitive(ready);
    }
    fn select_endpoint(&self, max: bool) {
        let Some(ResultRow::Allowed(a)) = self.picked() else {
            return;
        };
        if !a.can_choose_record() {
            return;
        }
        if let Some(rows) = a.rolls {
            for (v, b) in self.input_fields.borrow().iter().zip(rows) {
                v.set_text(&(if max { b.max } else { b.min }).to_string());
            }
        }
    }
    fn apply_branch(&self) {
        let op = self.operation();
        let addition = if matches!(op, Currency::Extended(ExtendedOperation::Annulment)) {
            None
        } else {
            let Some(ResultRow::Allowed(a)) = self.picked() else {
                return;
            };
            let values = match Self::rolls(&self.input_fields) {
                Ok(v) => v,
                Err(e) => {
                    self.status.set_text(e);
                    return;
                }
            };
            Some((a.id, values))
        };
        let computed = {
            let (pool, item, chosen) = (
                self.pool.borrow(),
                self.item.borrow(),
                self.selected_removal.borrow(),
            );
            let (Some(pool), Some(item)) = (pool.as_ref(), item.as_ref()) else {
                return;
            };
            match op {
                Currency::Legacy(op) => {
                    let Some((id, v)) = addition.as_ref() else {
                        return;
                    };
                    bench::choose_branch(pool, item, op, id, v)
                        .map(|r| (r.before, r.after, Some(r.added), None, r.provenance, r.note))
                }
                Currency::Extended(op) => bench::choose_extended(
                    pool,
                    item,
                    op,
                    chosen.as_deref().filter(|_| self.supports_removal()),
                    addition.as_ref().map(|(i, v)| (i.as_str(), v.as_slice())),
                )
                .map(|r| (r.before, r.after, r.added, r.removed, r.provenance, r.note)),
                Currency::Evidence(_) => return,
            }
        };
        match computed {
            Ok((before, after, added, removed, provenance, note)) => {
                let old = before.rarity;
                self.history.borrow_mut().push(before);
                let mut lines = vec![format!(
                    "{}: {:?} → {:?}.",
                    provenance.currency.name, old, after.rarity
                )];
                if let Some(a) = removed {
                    lines.push(format!("Removed {} at {:?}.", a.id, a.rolls));
                }
                if let Some(a) = added {
                    lines.push(format!("Added {} at {:?}.", a.id, a.rolls));
                }
                lines.push(note.into());
                self.change.set_text(&lines.join(" "));
                self.item.replace(Some(after));
                self.selected_removal.take();
                self.sync_controls_from_item();
                match op {
                    Currency::Legacy(Operation::Regal) => self.op.set_selected(0),
                    Currency::Extended(ExtendedOperation::Transmutation) => self.op.set_selected(3),
                    _ => {}
                }
                self.refresh();
            }
            Err(e) => self.status.set_text(&e.to_string()),
        }
    }
    fn undo(&self) {
        let prev = self.history.borrow_mut().pop();
        if let Some(prev) = prev {
            self.item.replace(Some(prev));
            self.sync_controls_from_item();
            self.change.set_text("Undid the last scratch edit only.");
            self.refresh();
        }
    }
}

pub fn page(release: &Path) -> gtk::Box {
    new_view(release).0
}
fn new_view(release: &Path) -> (gtk::Box, Rc<View>) {
    let root = content();
    root.append(&heading("Currency workbench"));
    root.append(&label("Choose verified currency outcomes on an isolated scratch item. No automatic random result, official odds or live game edits."));
    let filter = gtk::SearchEntry::builder()
        .placeholder_text("Find an ordinary base by name or ID")
        .hexpand(true)
        .build();
    let base_choices = gtk::DropDown::from_strings(&[]);
    base_choices.set_hexpand(true);
    let load_button = gtk::Button::with_label("Open base (new scratch item)");
    let picker = gtk::Box::new(gtk::Orientation::Horizontal, 6);
    picker.append(&filter);
    picker.append(&base_choices);
    picker.append(&load_button);
    root.append(&picker);
    let scratch_files = gtk::Box::new(gtk::Orientation::Horizontal, 7);
    let load_saved = gtk::Button::with_label("Open saved scratch…");
    let save_scratch = gtk::Button::with_label("Save exact scratch…");
    load_saved.set_tooltip_text(Some(
        "Replaces only the current scratch workbench after validation. Does not equip the item.",
    ));
    save_scratch.set_tooltip_text(Some(
        "Exports exact ordinary rolls. Does not overwrite an existing file.",
    ));
    scratch_files.append(&load_saved);
    scratch_files.append(&save_scratch);
    root.append(&scratch_files);
    let item_level = gtk::SpinButton::with_range(1., 100., 1.);
    item_level.set_value(80.);
    let rarity =
        gtk::DropDown::from_strings(&["Magic", "Rare", "Normal", "Unique (read-only rules)"]);
    rarity.set_widget_name("craft-rarity");
    let op = gtk::DropDown::from_strings(&[
        "Exalted Orb",
        "Regal Orb",
        "Orb of Transmutation",
        "Orb of Augmentation",
        "Orb of Annulment",
        "Chaos Orb",
        "Vaal Orb · rules only",
        "Orb of Chance · rules only",
        "Architect's Orb · rules only",
    ]);
    op.set_widget_name("craft-currency");
    op.set_selected(1);
    let item_controls = gtk::Box::new(gtk::Orientation::Horizontal, 8);
    item_controls.append(&label("Item level"));
    item_controls.append(&item_level);
    item_controls.append(&label("Rarity"));
    item_controls.append(&rarity);
    item_controls.append(&op);
    root.append(&item_controls);
    let corrupt = gtk::CheckButton::with_label("Corrupted");
    let mirror = gtk::CheckButton::with_label("Mirrored");
    let special = gtk::CheckButton::with_label("Special / unverified state");
    let locks = gtk::Box::new(gtk::Orientation::Horizontal, 7);
    locks.append(&corrupt);
    locks.append(&mirror);
    locks.append(&special);
    root.append(&locks);
    let selection = label("");
    selection.add_css_class("title-3");
    root.append(&selection);
    let status = label("");
    status.set_widget_name("craft-status");
    status.set_selectable(true);
    root.append(&status);
    let change = label("");
    change.set_widget_name("craft-changed");
    change.set_selectable(true);
    root.append(&change);
    let left = vertical(7);
    left.set_widget_name("craft-existing-pane");
    left.append(&label("Existing exact affixes"));
    let existing_list = gtk::ListBox::new();
    existing_list.set_widget_name("craft-existing-list");
    existing_list.add_css_class("boxed-list");
    let existing_scroll = scrolled(&existing_list);
    existing_scroll.set_min_content_height(65);
    existing_scroll.set_vexpand(true);
    left.append(&existing_scroll);
    let remove = gtk::Button::with_label("Remove selected scratch entry");
    remove.set_sensitive(false);
    let undo = gtk::Button::with_label("Undo scratch edit");
    undo.set_sensitive(false);
    let buttons = gtk::Box::new(gtk::Orientation::Horizontal, 6);
    buttons.append(&remove);
    buttons.append(&undo);
    left.append(&buttons);
    let choose_remove = gtk::Button::with_label("Choose selected modifier as currency removal");
    choose_remove.set_visible(false);
    choose_remove.set_sensitive(false);
    left.append(&choose_remove);
    let existing_pick = gtk::DropDown::from_strings(&[]);
    existing_pick.set_widget_name("craft-existing-picker");
    existing_pick.set_enable_search(true);
    left.append(&label("Transcribe an observed explicit modifier with its exact values below. Do not select candidate endpoints as observations."));
    left.append(&existing_pick);
    let existing_form = vertical(4);
    existing_form.set_widget_name("craft-existing-form");
    left.append(&existing_form);
    let record = gtk::Button::with_label("Record existing modifier");
    record.set_sensitive(false);
    left.append(&record);
    let right = vertical(7);
    right.set_widget_name("craft-outcomes-pane");
    let result_query = gtk::SearchEntry::builder()
        .placeholder_text("Filter candidate text or blocked reasons")
        .hexpand(true)
        .build();
    let results_filter = gtk::DropDown::from_strings(&["Eligible outcomes", "Blocked outcomes"]);
    results_filter.set_widget_name("craft-result-kind");
    let right_pick = gtk::Box::new(gtk::Orientation::Horizontal, 6);
    result_query.set_widget_name("craft-result-query");
    right_pick.append(&results_filter);
    right_pick.append(&result_query);
    right.append(&right_pick);
    let candidates = gtk::ListBox::new();
    candidates.set_widget_name("craft-candidates");
    candidates.add_css_class("boxed-list");
    let results_scroll = scrolled(&candidates);
    results_scroll.set_min_content_height(85);
    right.append(&results_scroll);
    let detail = label("");
    detail.set_widget_name("craft-branch-detail");
    detail.set_selectable(true);
    right.append(&detail);
    let result_form = vertical(4);
    right.append(&result_form);
    let use_min = gtk::Button::with_label("Use minimum");
    let use_max = gtk::Button::with_label("Use maximum");
    let apply = gtk::Button::with_label("Apply chosen branch to scratch");
    let choose = gtk::Box::new(gtk::Orientation::Horizontal, 6);
    choose.append(&use_min);
    choose.append(&use_max);
    choose.append(&apply);
    right.append(&choose);
    // A wide workbench keeps the two editors side-by-side; narrow
    // windows stack them once both measured minima cannot fit. A single
    // workbench viewport keeps all controls reachable even when stacked.
    let layout = crate::overview_layout::Layout::columns(&left, &right, 890, 38);
    layout.set_widget_name("craft-workbench-columns");
    let viewport = scrolled(&layout);
    viewport.set_widget_name("craft-workbench-viewport");
    viewport.set_policy(gtk::PolicyType::Never, gtk::PolicyType::Automatic);
    viewport.set_propagate_natural_height(false);
    viewport.set_min_content_height(180);
    root.append(&viewport);
    let v = Rc::new(View {
        release: release.into(),
        pool: RefCell::new(None),
        item: RefCell::new(None),
        history: RefCell::new(Vec::new()),
        cached: RefCell::new(None),
        selected_removal: RefCell::new(None),
        choose_remove,
        reloading: Cell::new(false),
        sync_controls: Cell::new(false),
        bases: RefCell::default(),
        existing_options: RefCell::default(),
        shown_results: RefCell::default(),
        input_fields: RefCell::default(),
        manual_fields: RefCell::default(),
        item_level,
        rarity,
        op,
        base_choices,
        load_button,
        corrupt,
        mirror,
        special,
        existing_pick,
        existing_form,
        existing_list,
        record,
        remove,
        undo,
        candidates,
        results_filter,
        result_query,
        result_form,
        apply,
        use_min,
        use_max,
        selection,
        status,
        detail,
        change,
    });
    macro_rules! bind {
        ($widget:expr,$method:ident,$f:expr) => {{
            let weak = Rc::downgrade(&v);
            $widget.$method(move |w| {
                if let Some(v) = weak.upgrade() {
                    ($f)(&v, w);
                }
            });
        }};
    }
    bind!(
        filter,
        connect_search_changed,
        |v: &Rc<View>, q: &gtk::SearchEntry| v.find(&q.text())
    );
    bind!(v.load_button, connect_clicked, |v: &Rc<View>, _| v
        .pick_pool());
    bind!(v.item_level, connect_value_changed, |v: &Rc<View>, _| v
        .edit_controls());
    bind!(v.rarity, connect_selected_notify, |v: &Rc<View>, _| v
        .edit_controls());
    bind!(v.op, connect_selected_notify, |v: &Rc<View>, _| {
        v.selected_removal.take();
        v.refresh();
    });
    bind!(v.choose_remove, connect_clicked, |v: &Rc<View>, _| v
        .select_removal());
    for w in [&v.corrupt, &v.mirror, &v.special] {
        bind!(w, connect_toggled, |v: &Rc<View>, _| v.edit_controls());
    }
    bind!(
        v.existing_pick,
        connect_selected_notify,
        |v: &Rc<View>, _| v.edit_existing()
    );
    bind!(v.record, connect_clicked, |v: &Rc<View>, _| v
        .record_existing());
    bind!(v.remove, connect_clicked, |v: &Rc<View>, _| v
        .remove_existing());
    bind!(v.undo, connect_clicked, |v: &Rc<View>, _| v.undo());
    bind!(v.result_query, connect_search_changed, |v: &Rc<View>, _| v
        .rebuild_results());
    bind!(
        v.results_filter,
        connect_selected_notify,
        |v: &Rc<View>, _| v.rebuild_results()
    );
    bind!(v.apply, connect_clicked, |v: &Rc<View>, _| v.apply_branch());
    bind!(v.use_min, connect_clicked, |v: &Rc<View>, _| v
        .select_endpoint(false));
    bind!(v.use_max, connect_clicked, |v: &Rc<View>, _| v
        .select_endpoint(true));
    {
        let w = Rc::downgrade(&v);
        v.existing_list.connect_row_selected(move |_, r| {
            if let Some(v) = w.upgrade() {
                v.remove.set_sensitive(r.is_some());
                v.choose_remove
                    .set_sensitive(v.supports_removal() && r.is_some());
            }
        });
    }
    {
        let w = Rc::downgrade(&v);
        v.candidates.connect_row_selected(move |_, _| {
            if let Some(v) = w.upgrade() {
                v.select_result();
            }
        });
    }
    {
        let w = Rc::downgrade(&v);
        load_saved.connect_clicked(move |b| {
            let parent = b.root().and_then(|r| r.downcast::<gtk::Window>().ok());
            let dialog = gtk::FileDialog::builder()
                .title("Open a saved exact scratch item")
                .build();
            let w = w.clone();
            dialog.open(
                parent.as_ref(),
                None::<&gtk::gio::Cancellable>,
                move |out| {
                    let Some(v) = w.upgrade() else {
                        return;
                    };
                    let Ok(file) = out else {
                        return;
                    };
                    if let Some(path) = file.path() {
                        v.load_saved(path);
                    } else {
                        v.status.set_text("Choose a local file.");
                    }
                },
            );
        });
    }
    {
        let w = Rc::downgrade(&v);
        save_scratch.connect_clicked(move |b| {
            if let Some(v) = w.upgrade() {
                let parent = b.root().and_then(|r| r.downcast::<gtk::Window>().ok());
                v.save_scratch(parent.as_ref());
            }
        });
    }
    // Root keeps its controller alive, while child signals use only weak handles.
    let retained = v.clone();
    root.connect_map(move |_| {
        let _ = &retained;
    });
    filter.set_text("Bone Wand");
    v.find("Bone Wand");
    v.refresh();
    (root, v)
}

#[cfg(test)]
mod gtk_tests {
    use super::*;
    fn widgets(w: &gtk::Widget) -> Vec<gtk::Widget> {
        let mut out = vec![w.clone()];
        let mut k = w.first_child();
        while let Some(c) = k {
            out.extend(widgets(&c));
            k = c.next_sibling();
        }
        out
    }
    fn wait_for(ready: impl Fn() -> bool) {
        let start = std::time::Instant::now();
        while !ready() {
            while gtk::glib::MainContext::default().iteration(false) {}
            assert!(
                start.elapsed() < Duration::from_secs(8),
                "GTK workbench did not finish loading"
            );
            std::thread::sleep(Duration::from_millis(12));
        }
    }
    #[test]
    #[ignore = "requires a local GTK display"]
    fn native_craft_workbench_keeps_both_panes_inside_viewport() {
        gtk::init().unwrap();
        for (width, height) in [(1500, 1000), (1076, 766), (810, 720)] {
            let view = page(&catalog::default_release());
            let win = gtk::Window::builder()
                .child(&view)
                .default_width(width)
                .default_height(height)
                .build();
            crate::build_view::install_theme(&win);
            win.present();
            let all = widgets(view.upcast_ref());
            let find = |name| all.iter().find(|w| w.widget_name() == name).unwrap();
            let viewport = find("craft-workbench-viewport");
            let a = find("craft-existing-pane");
            let b = find("craft-outcomes-pane");
            wait_for(|| a.width() > 0 && b.width() > 0);
            let ab = a.compute_bounds(viewport).unwrap();
            let bb = b.compute_bounds(viewport).unwrap();
            for bounds in [ab, bb] {
                assert!(
                    bounds.x() >= 0. && bounds.x() + bounds.width() <= viewport.width() as f32,
                    "clipped at {width}×{height}: {bounds:?}"
                );
            }
            if width == 810 {
                assert!(bb.y() >= ab.y() + ab.height(), "narrow panes stack");
            } else {
                assert!(
                    bb.x() >= ab.x() + ab.width(),
                    "wide panes are separate columns"
                );
            }
            win.close();
        }
    }

    #[test]
    #[ignore = "requires a local GTK display"]
    fn native_workbench_transmute_annul_and_restore() {
        gtk::init().unwrap();
        let (root, view) = new_view(&catalog::default_release());
        let win = gtk::Window::builder()
            .child(&root)
            .default_width(1180)
            .default_height(800)
            .build();
        crate::build_view::install_theme(&win);
        win.present();
        view.item_level.set_value(84.);
        view.rarity.set_selected(2); // Normal.
        view.op.set_selected(2); // Transmutation.
        view.load_button.emit_clicked();
        wait_for(|| view.item.borrow().is_some() && view.cached.borrow().is_some());
        view.result_query.set_text("mod:MoreSpellDamageOnWeapon8");
        view.result_query.emit_by_name::<()>("search-changed", &[]);
        let row = view
            .candidates
            .row_at_index(0)
            .expect("known allowed more-spell modifier");
        view.candidates.select_row(Some(&row));
        assert!(view.detail.text().contains("mod:MoreSpellDamageOnWeapon8"));
        view.use_max.emit_clicked();
        view.apply.emit_clicked();
        let magic = view.item.borrow().as_ref().unwrap().clone();
        assert_eq!(magic.rarity, Rarity::Magic);
        assert!(
            magic
                .explicits
                .iter()
                .any(|a| a.id == "mod:MoreSpellDamageOnWeapon8" && a.rolls == vec![57])
        );
        let doc = bench::portable::encode(&magic, view.pool.borrow().as_ref().unwrap()).unwrap();
        let dir =
            std::env::temp_dir().join(format!("demon-native-craft-gtk-{}", std::process::id()));
        std::fs::create_dir(&dir).unwrap();
        let path = dir.join("item.json");
        bench::portable::write_new(&path, &doc).unwrap();
        view.op.set_selected(4); // Annulment.
        let row = view.existing_list.row_at_index(0).unwrap();
        view.existing_list.select_row(Some(&row));
        view.choose_remove.emit_clicked();
        assert!(view.apply.is_sensitive());
        view.apply.emit_clicked();
        assert!(view.item.borrow().as_ref().unwrap().explicits.is_empty());
        view.load_saved(path.clone());
        wait_for(|| !view.reloading.get());
        assert_eq!(view.item.borrow().as_ref().unwrap(), &magic);
        assert!(view.history.borrow().is_empty());
        let mut bad = doc;
        bad["item"]["explicits"][0]["rolls"][0] = 101.into();
        let path = dir.join("bad.json");
        bench::portable::write_new(&path, &bad).unwrap();
        view.load_saved(path);
        wait_for(|| !view.reloading.get());
        assert!(view.status.text().contains("left unchanged"));
        assert_eq!(view.item.borrow().as_ref().unwrap(), &magic);
        std::fs::remove_dir_all(dir).unwrap();
        win.close();
    }

    #[test]
    #[ignore = "requires a local GTK display"]
    fn native_workbench_regal_endpoint() {
        gtk::init().unwrap();
        let root = page(&catalog::default_release());
        let win = gtk::Window::builder()
            .child(&root)
            .default_width(1230)
            .default_height(800)
            .build();
        crate::build_view::install_theme(&win);
        win.present();
        let all = widgets(root.upcast_ref());
        let find = |id: &str| all.iter().find(|w| w.widget_name() == id).unwrap().clone();
        let button = |title: &str| {
            all.iter()
                .find_map(|w| {
                    w.clone()
                        .downcast::<gtk::Button>()
                        .ok()
                        .filter(|b| b.label().as_deref() == Some(title))
                })
                .unwrap()
        };
        button("Open base (new scratch item)").emit_clicked();
        let status = find("craft-status").downcast::<gtk::Label>().unwrap();
        wait_for(|| status.text().contains("server odds unavailable"));
        let m = find("craft-existing-picker")
            .downcast::<gtk::DropDown>()
            .unwrap();
        let opts = m.model().unwrap().downcast::<gtk::StringList>().unwrap();
        let target = (0..opts.n_items())
            .find(|i| {
                opts.string(*i)
                    .is_some_and(|s| s.contains("(25-27)% increased Cast Speed"))
            })
            .unwrap();
        m.set_selected(target);
        let rolls = widgets(&find("craft-existing-form"))
            .into_iter()
            .find_map(|w| w.downcast::<gtk::Entry>().ok())
            .unwrap();
        rolls.set_text("28");
        button("Record existing modifier").emit_clicked();
        assert!(status.text().contains("Starting rolls"));
        rolls.set_text("27");
        button("Record existing modifier").emit_clicked();
        assert!(status.text().contains("1 suffixes"));
        let q = find("craft-result-query")
            .downcast::<gtk::SearchEntry>()
            .unwrap();
        let r = find("craft-candidates").downcast::<gtk::ListBox>().unwrap();
        let kind = find("craft-result-kind")
            .downcast::<gtk::DropDown>()
            .unwrap();
        let inspect = find("craft-branch-detail")
            .downcast::<gtk::Label>()
            .unwrap();
        q.set_text("mod:MoreSpellDamageOnWeapon8");
        q.emit_by_name::<()>("search-changed", &[]);
        r.select_row(r.row_at_index(0).as_ref());
        assert!(inspect.text().contains("mod:MoreSpellDamageOnWeapon8"));
        button("Use maximum").emit_clicked();
        button("Apply chosen branch to scratch").emit_clicked();
        let change = find("craft-changed").downcast::<gtk::Label>().unwrap();
        assert!(change.text().contains("Magic → Rare") && change.text().contains("[57]"));
        kind.set_selected(1);
        q.set_text("mod:MoreSpellDamageOnWeapon7");
        q.emit_by_name::<()>("search-changed", &[]);
        r.select_row(r.row_at_index(0).as_ref());
        assert!(inspect.text().contains("Conflicting native family"));
        button("Undo scratch edit").emit_clicked();
        assert!(change.text().contains("Undid"));
        let e = find("craft-existing-list")
            .downcast::<gtk::ListBox>()
            .unwrap();
        assert!(e.row_at_index(0).is_some());
        assert!(e.row_at_index(1).is_none());
        button("Undo scratch edit").emit_clicked();
        assert!(e.row_at_index(0).is_none());
        win.close();
    }
}
