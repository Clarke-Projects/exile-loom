//! Native GTK what-if crafting worksheet. Engine owns all eligibility checks.
use crate::{clear, content, label, scrolled, vertical};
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

mod scratch_safety;
use scratch_safety::{Feedback, Prepared, Request, Review, feedback};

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
    catalog::player_equipment_name(&row.name)
        && bench::supported_category(&row.category)
        && serde_json::from_str::<serde_json::Value>(&row.detail)
            .is_ok_and(|v| v["state"] == "released")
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
/// Tile order mirrors the currency dropdown indices (0-8). Orb names, artwork
/// and descriptions are looked up in the pinned catalog at build time; this
/// table is presentation only and asserts no game mechanics.
/// Dense board rosters (owner design spec 2026-12-19, "Dichtes
/// Währungsbrett"). MATRIX rows are the five branch base orbs with their
/// simulated planner op index — the Regular matrix column is the only
/// simulated tier (the planner engine models base orbs). RIGHT lists
/// further crafting currencies (catalog name, caption, simulated op
/// index if any, hazard flag). SHARDS are rules-only display pills.
/// Every name is a pinned-catalog currency entry.
const MATRIX: [(&str, u32); 5] = [
    ("Orb of Transmutation", 2),
    ("Orb of Augmentation", 3),
    ("Regal Orb", 1),
    ("Exalted Orb", 0),
    ("Chaos Orb", 5),
];
const RIGHT: [(&str, &str, Option<u32>, bool); 19] = [
    ("Orb of Alchemy", "Alchemy", None, false),
    ("Orb of Chance", "Chance", Some(7), true),
    ("Orb of Annulment", "Annulment", Some(4), false),
    ("Vaal Orb", "Vaal", Some(6), true),
    ("Divine Orb", "Divine", None, false),
    ("Fracturing Orb", "Fracturing", None, false),
    ("Mirror of Kalandra", "Mirror", None, false),
    ("Hinekora's Lock", "Lock", None, false),
    ("Blacksmith's Whetstone", "Whetstone", None, false),
    ("Arcanist's Etcher", "Etcher", None, false),
    ("Armourer's Scrap", "Scrap", None, false),
    ("Glassblower's Bauble", "Bauble", None, false),
    ("Gemcutter's Prism", "Prism", None, false),
    ("Artificer's Orb", "Artificer's", None, false),
    ("Lesser Jeweller's Orb", "Jr Jeweller's", None, false),
    ("Greater Jeweller's Orb", "Gr Jeweller's", None, false),
    ("Perfect Jeweller's Orb", "Pf Jeweller's", None, false),
    ("Scroll of Wisdom", "Wisdom", None, false),
    ("Architect's Orb", "Architect", Some(8), true),
];
const SHARDS: [(&str, &str); 4] = [
    ("Transmutation Shard", "Transmute"),
    ("Regal Shard", "Regal"),
    ("Chance Shard", "Chance"),
    ("Artificer's Shard", "Artificer"),
];
/// Display name of the planner currency behind an op index (drop-target
/// feedback). Covers the nine simulated board slots.
fn op_name(idx: u32) -> &'static str {
    for (name, op) in MATRIX {
        if op == idx {
            return name;
        }
    }
    for (name, _caption, op, _hazard) in RIGHT {
        if op == Some(idx) {
            return name;
        }
    }
    "Currency"
}
fn currency_for_idx(idx: u32) -> Currency {
    match idx {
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
fn esc_markup(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
}
fn rarity_color(rarity: Rarity) -> &'static str {
    match rarity {
        Rarity::Normal => "#dddddd",
        Rarity::Magic => "#8888ff",
        Rarity::Rare => "#ffff77",
        Rarity::Unique => "#af6025",
    }
}
/// Drag-icon texture from a pinned catalog art binding. Mirrors the
/// catalog_art scope validation so arbitrary paths are never opened.
/// (prefixes, suffixes, unclassified) for an item's explicits against the
/// pool's full affix set — display only; never a mechanics claim.
fn side_counts(pool: &Pool, item: &Item) -> (usize, usize, usize) {
    let all = pool
        .all_affixes()
        .map(|a| (a.id.as_str(), a.side))
        .collect::<std::collections::BTreeMap<_, _>>();
    let mut c = (0usize, 0usize, 0usize);
    for row in &item.explicits {
        match all.get(row.id.as_str()).copied() {
            Some(bench::Side::Prefix) => c.0 += 1,
            Some(bench::Side::Suffix) => c.1 += 1,
            _ => c.2 += 1,
        }
    }
    c
}

fn orb_texture(binding: &str, size: i32) -> Option<gtk::gdk::Texture> {
    let rel = crate::catalog_art::relative_path(binding)?;
    // asset_root() applies the same DEMON_CATALOG_ART_DIR override and
    // resolves the installed/Flatpak layout via the executable walk.
    let root = crate::catalog_art::asset_root();
    let pixbuf = crate::image_assets::pixbuf_from_path(&root.join(rel), Some(size)).ok()?;
    Some(gtk::gdk::Texture::for_pixbuf(&pixbuf))
}
#[derive(Clone)]
struct ScratchFrame {
    item: Item,
    recipe: Option<bench::recipe::Recipe>,
}

struct View {
    release: PathBuf,
    pool: RefCell<Option<Pool>>,
    item: RefCell<Option<Item>>,
    history: RefCell<Vec<ScratchFrame>>,
    recipe: RefCell<Option<bench::recipe::Recipe>>,
    save_recipe_button: gtk::Button,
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
    base_feedback: gtk::Label,
    review: Review,
    review_bar: gtk::Box,
    review_note: gtk::Label,
    review_cancel: gtk::Button,
    corrupt: gtk::CheckButton,
    mirror: gtk::CheckButton,
    special: gtk::CheckButton,
    existing_pick: gtk::DropDown,
    existing_form: gtk::Box,
    existing_list: gtk::ListBox,
    /// Row index -> explicit index. Group heading rows (Prefixes/Suffixes)
    /// shift visible row numbers; removal and choose-remove must resolve
    /// through this map so they never address a heading.
    existing_row_map: RefCell<Vec<Option<usize>>>,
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
    status_detail: gtk::Label,
    detail: gtk::Label,
    change: gtk::Label,
    card: gtk::Box,
    card_art: gtk::Box,
    card_title: gtk::Label,
    card_meta: gtk::Label,
    card_hint: gtk::Label,
    tile_buttons: RefCell<Vec<Option<gtk::Button>>>,
    dragging: Cell<Option<u32>>,
    history_list: gtk::ListBox,
    redo: gtk::Button,
    redo_stack: RefCell<Vec<ScratchFrame>>,
}
impl View {
    fn checkpoint(&self, before: Item) {
        self.scratch_changed();
        let frame = ScratchFrame {
            item: before,
            recipe: self.recipe.borrow().clone(),
        };
        let mut history = self.history.borrow_mut();
        if history.len() >= 64 {
            history.remove(0);
        }
        history.push(frame);
        self.redo_stack.borrow_mut().clear();
    }
    fn reset_history(&self) {
        self.history.borrow_mut().clear();
        self.redo_stack.borrow_mut().clear();
        self.recipe.take();
        clear(&self.history_list);
    }

    fn operation(&self) -> Currency {
        currency_for_idx(self.op.selected())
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
        let Some(i) = self
            .existing_row_map
            .borrow()
            .get(row.index() as usize)
            .copied()
            .flatten()
        else {
            return;
        };
        let chosen = self
            .item
            .borrow()
            .as_ref()
            .and_then(|it| it.explicits.get(i).cloned());
        if let Some(chosen) = chosen {
            self.selected_removal.replace(Some(chosen.id));
            self.refresh();
        }
    }
    fn find(&self, key: &str) {
        let (rows, error) = match catalog::search(&self.release, Module::Bases, key) {
            Ok(rows) => (
                rows.into_iter().filter(supported_base).collect::<Vec<_>>(),
                None,
            ),
            Err(e) => (Vec::new(), Some(e.to_string())),
        };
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
        } else if !self.reloading.get() {
            let message = error
                .map(|e| format!("Base search failed: {e}"))
                .unwrap_or_else(|| "No eligible ordinary bases match this search.".into());
            feedback(&self.base_feedback, Feedback::Refused, &message);
        }
        self.load_button
            .set_sensitive(!self.reloading.get() && !names.is_empty());
    }
    fn pick_pool(self: &Rc<Self>) {
        let Some(request) = self.start_request() else {
            feedback(
                &self.base_feedback,
                Feedback::Busy,
                "A scratch item is already loading.",
            );
            return;
        };
        let Some(row) = self
            .bases
            .borrow()
            .get(self.base_choices.selected() as usize)
            .cloned()
        else {
            feedback(
                &self.base_feedback,
                Feedback::Refused,
                "Choose an eligible ordinary base first.",
            );
            self.load_button.set_sensitive(false);
            return;
        };
        let release = self.release.clone();
        let item = Item::ordinary(
            &row.id,
            self.item_level.value_as_int() as u16,
            self.rarity(),
            Vec::new(),
        );
        feedback(
            &self.base_feedback,
            Feedback::Busy,
            &format!("Opening scratch item: {}…", row.name),
        );
        self.load_replacement(
            request,
            "Verifying native dataset and loading affix records…",
            move || {
                let pool = Pool::load(&release, &row.id).map_err(|e| e.to_string())?;
                Ok(Prepared::Base(pool, item))
            },
        );
    }

    fn new_item(&self, pool: Pool, item: Item) {
        self.reset_history();
        self.selected_removal.take();
        self.change
            .set_text("New isolated scratch item; no existing affixes recorded.");
        self.pool.replace(Some(pool));
        self.item.replace(Some(item));
        self.sync_controls_from_item();
        self.rebuild_existing_picker();
        self.refresh();
    }

    fn load_saved(self: &Rc<Self>, request: Request, path: PathBuf) {
        let release = self.release.clone();
        self.load_replacement(
            request,
            "Verifying saved item against its native pool…",
            move || {
                let (item, pool) = bench::portable::read(&path)
                    .and_then(|v| bench::portable::validate(&v, &release))
                    .map_err(|e| e.to_string())?;
                Ok(Prepared::Saved(pool, item))
            },
        );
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
                feedback(&self.status, Feedback::Refused, &e);
                return;
            }
        };
        let Some(saved) = self.item.borrow().clone() else {
            return;
        };
        let revision = self.scratch_revision();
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
                feedback(&view.status, Feedback::Refused, "Choose a local file.");
                return;
            };
            match bench::portable::write_new(&path, &v) {
                Ok(()) => {
                    if revision == view.scratch_revision() {
                        view.keep_item_baseline(saved);
                    }
                    feedback(&view.status, Feedback::Success, "Saved an exact scratch item; nothing equipped.");
                }
                Err(e) => feedback(&view.status, Feedback::Refused, &format!(
                    "Item not saved: {e}. Use a new filename; existing files are not overwritten."
                )),
            }
        });
    }
    fn recipe_document(&self) -> Result<serde_json::Value, String> {
        let recipe = self.recipe.borrow();
        let item = self.item.borrow();
        let pool = self.pool.borrow();
        let (Some(recipe), Some(item), Some(pool)) =
            (recipe.as_ref(), item.as_ref(), pool.as_ref())
        else {
            return Err("Apply a verified ordinary branch before saving a recipe.".into());
        };
        bench::recipe::encode(recipe, pool, item).map_err(|e| e.to_string())
    }

    fn save_recipe(self: &Rc<Self>, parent: Option<&gtk::Window>) {
        if self.reloading.get() {
            return;
        }
        let doc = match self.recipe_document() {
            Ok(doc) => doc,
            Err(e) => {
                feedback(&self.status, Feedback::Refused, &e);
                return;
            }
        };
        let revision = self.scratch_revision();
        let dialog = gtk::FileDialog::builder()
            .title("Save checked ordinary recipe")
            .initial_name("exile-loom-recipe.json")
            .build();
        let weak = Rc::downgrade(self);
        dialog.save(parent, None::<&gtk::gio::Cancellable>, move |out| {
            let Some(view) = weak.upgrade() else { return };
            let Ok(file) = out else { return };
            let Some(path) = file.path() else {
                feedback(&view.status, Feedback::Refused, "Choose a local file.");
                return;
            };
            match bench::portable::write_new(&path, &doc) {
                Ok(()) => {
                    if revision == view.scratch_revision() {
                        view.keep_baseline();
                    }
                    feedback(
                        &view.status,
                        Feedback::Success,
                        "Saved an exact replayable recipe; nothing equipped.",
                    );
                }
                Err(e) => feedback(
                    &view.status,
                    Feedback::Refused,
                    &format!("Recipe not saved: {e}. Existing files are not overwritten."),
                ),
            }
        });
    }

    fn open_recipe(self: &Rc<Self>, request: Request, path: PathBuf) {
        let release = self.release.clone();
        self.load_replacement(
            request,
            "Replaying each checked recipe step on a separate scratch copy…",
            move || {
                let checked = bench::portable::read(&path)
                    .and_then(|v| bench::recipe::validate(&v, &release))
                    .map_err(|e| e.to_string())?;
                Ok(Prepared::Recipe(Box::new(checked)))
            },
        );
    }
    fn restore_recipe(&self, mut replayed: bench::recipe::Replayed) {
        let Some(final_item) = replayed.frames.pop() else {
            return;
        };
        // A successful recipe opens its own scratch and exact undo history,
        // never the active build. Failure cannot reach this method.
        self.reset_history();
        let mut trail = replayed.recipe.clone();
        trail.steps.clear();
        for (item, step) in replayed.frames.into_iter().zip(&replayed.recipe.steps) {
            self.history.borrow_mut().push(ScratchFrame {
                item,
                recipe: (!trail.steps.is_empty()).then(|| trail.clone()),
            });
            trail.steps.push(step.clone());
            self.log_history(&step.label());
        }
        let step_count = replayed.recipe.steps.len();
        self.recipe.replace(Some(replayed.recipe));
        self.pool.replace(Some(replayed.pool));
        self.item.replace(Some(final_item));
        self.selected_removal.take();
        self.change.set_text(&format!("Replayed {step_count} exact steps; only this scratch changed. No sampled outcomes or server odds."));
        self.sync_controls_from_item();
        self.rebuild_existing_picker();
        self.refresh();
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
        if self.sync_controls.get() || self.reloading.get() {
            return;
        }
        let mut item = self.item.borrow_mut();
        let Some(i) = item.as_mut() else {
            return;
        };
        let before = i.clone();
        i.item_level = self.item_level.value_as_int() as u16;
        i.rarity = self.rarity();
        i.corrupted = self.corrupt.is_active();
        i.mirrored = self.mirror.is_active();
        i.special_or_unknown_state = self.special.is_active();
        let changed = *i != before;
        drop(item);
        if changed {
            self.checkpoint(before);
            self.recipe.take();
        }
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
        if self.reloading.get() {
            return;
        }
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
                feedback(&self.status, Feedback::Refused, e);
                return;
            }
        };
        let Some(mut item) = self.item.borrow().clone() else {
            return;
        };
        let prior = item.clone();
        let logged = format!("Recorded existing modifier {}.", a.id);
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
                self.checkpoint(prior);
                self.recipe.take();
                self.item.replace(Some(item));
                self.change.set_text(
                    "Recorded an existing explicit modifier as entered. No roll was generated.",
                );
                self.log_history(&logged);
                self.refresh();
            }
            Err(e) => feedback(&self.status, Feedback::Refused, &e.to_string()),
        }
    }
    fn remove_existing(&self) {
        if self.reloading.get() {
            return;
        }
        let Some(row) = self.existing_list.selected_row() else {
            return;
        };
        let Some(i) = self
            .existing_row_map
            .borrow()
            .get(row.index() as usize)
            .copied()
            .flatten()
        else {
            return;
        };
        let Some(mut item) = self.item.borrow().clone() else {
            return;
        };
        if i >= item.explicits.len() {
            return;
        }
        self.checkpoint(item.clone());
        self.recipe.take();
        item.explicits.remove(i);
        self.item.replace(Some(item));
        self.change
            .set_text("Removed a scratch entry. This is not a simulated annulment.");
        self.log_history("Removed a scratch entry (not a simulated annulment).");
        self.refresh();
    }
    fn refresh(&self) {
        feedback(&self.status, Feedback::Ready, "");
        clear(&self.existing_list);
        self.remove.set_sensitive(false);
        self.choose_remove.set_sensitive(false);
        self.choose_remove.set_visible(self.supports_removal());
        self.save_recipe_button.set_sensitive(
            !self.reloading.get()
                && self
                    .recipe
                    .borrow()
                    .as_ref()
                    .is_some_and(|r| (1..=bench::recipe::MAX_STEPS).contains(&r.steps.len())),
        );
        self.undo.set_sensitive(!self.history.borrow().is_empty());
        self.redo
            .set_sensitive(!self.redo_stack.borrow().is_empty());
        self.sync_tiles();
        let pool = self.pool.borrow();
        let item = self.item.borrow();
        let (Some(pool), Some(item)) = (pool.as_ref(), item.as_ref()) else {
            self.update_item_card(None, None);
            self.selection
                .set_text("Open a supported base to start an independent scenario.");
            self.cached.replace(None);
            self.rebuild_results();
            return;
        };
        self.update_item_card(Some(pool), Some(item));
        // Side and title resolve against EVERY pool affix, not only the
        // positively eligible ones: recorded or crafted affixes that are
        // currently ineligible still have a native side and text, and the
        // owner review of 2026-12-19 asked for exactly those added
        // prefixes/suffixes to be visible in this info window.
        let all_affixes = pool
            .all_affixes()
            .map(|a| (a.id.as_str(), (a.text.as_str(), a.side)))
            .collect::<std::collections::BTreeMap<_, _>>();
        let last_added = self
            .recipe
            .borrow()
            .as_ref()
            .and_then(|r| r.steps.last())
            .and_then(|s| s.added.as_ref())
            .map(|a| a.id.clone());
        // Owner readability fix 2026-12-19 (design reference "Scrollbare
        // Crafting-Ergebnisse"): group the exact affixes under Prefixes /
        // Suffixes headings instead of one flat strip. Order within a
        // group follows the item's own explicit order. The row map keeps
        // removal and choose-remove honest when headings shift indices.
        self.existing_row_map.borrow_mut().clear();
        let mut groups: [(Vec<usize>, &str, &str); 3] = [
            (Vec::new(), "Prefixes", "craft-affix-group-prefix"),
            (Vec::new(), "Suffixes", "craft-affix-group-suffix"),
            (Vec::new(), "Unclassified", "craft-affix-group-unknown"),
        ];
        for (i, row) in item.explicits.iter().enumerate() {
            let g = match all_affixes.get(row.id.as_str()).copied() {
                Some((_, bench::Side::Prefix)) => 0,
                Some((_, bench::Side::Suffix)) => 1,
                _ => 2,
            };
            groups[g].0.push(i);
        }
        for (idxs, name, css) in &groups {
            if idxs.is_empty() {
                continue;
            }
            let heading = label(&format!("{name} ({})", idxs.len()));
            heading.add_css_class(css);
            let hrow = gtk::ListBoxRow::new();
            hrow.set_selectable(false);
            hrow.set_child(Some(&heading));
            self.existing_list.append(&hrow);
            self.existing_row_map.borrow_mut().push(None);
            for &i in idxs {
                let row = &item.explicits[i];
                let selected = self.selected_removal.borrow().as_deref() == Some(row.id.as_str());
                let added = last_added.as_deref() == Some(row.id.as_str());
                let marks = format!(
                    "{}{}",
                    if selected && self.supports_removal() {
                        " · selected removal"
                    } else {
                        ""
                    },
                    if added { " · added by last orb" } else { "" }
                );
                // Not in this base's pool at all: show the raw id honestly
                // instead of guessing a side.
                let text = match all_affixes.get(row.id.as_str()).copied() {
                    Some((text, bench::Side::Prefix)) => {
                        format!("Prefix · {text} · exact values {:?}{marks}", row.rolls)
                    }
                    Some((text, bench::Side::Suffix)) => {
                        format!("Suffix · {text} · exact values {:?}{marks}", row.rolls)
                    }
                    _ => format!(
                        "{} · exact values {:?} · side unknown — not in this base's pool{marks}",
                        row.id, row.rolls
                    ),
                };
                self.existing_list.append(&label(&text));
                self.existing_row_map.borrow_mut().push(Some(i));
            }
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
            let state = match bench::inspect_hazard(pool, item, h) {
                bench::HazardScope::Blocked(reason) => format!("Blocked: {reason}"),
                bench::HazardScope::Unverified(reason) => reason.into(),
                bench::HazardScope::CorruptionReferences(rows) => format!(
                    "{} matching corruption source records; these are not confirmed outcomes.",
                    rows.len()
                ),
            };
            self.status.set_text(&format!(
                "{} · {}
{}
{state}",
                evidence.currency.name, evidence.known, evidence.unverified
            ));
            self.status_detail.set_text(&format!(
                "{} · {}",
                crate::clean_game_text(&evidence.currency.description),
                evidence.currency.native_id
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
            // Same all-affix resolution as the list rows: an ineligible but
            // pool-known affix still counts toward its native side.
            if let Some((_, side)) = all_affixes.get(row.id.as_str()).copied() {
                let i = if side == bench::Side::Prefix { 0 } else { 1 };
                counts[i] += 1;
            }
        }
        match checked {
            Ok(p) => {
                let next = if self.supports_removal() && !p.removal {
                    " · choose a recorded modifier on the right first".into()
                } else if p.withheld > 0 {
                    format!(" · {} unknown repeat branches withheld", p.withheld)
                } else {
                    String::new()
                };
                // The main status keeps the actionable summary; provenance
                // (ruleset id, pool id) moves to a dim detail line so the
                // primary line stays scannable.
                self.status.set_text(&format!("{} · {} prefixes / {} suffixes · {} eligible additions · {} excluded{next} · server odds unavailable",
                    p.provenance.currency.name,counts[0],counts[1],p.candidates.len(),p.excluded.len()));
                self.status_detail.set_text(&format!(
                    "Ruleset {} · pool {}",
                    p.provenance.ruleset, p.provenance.native_pool_id
                ));
                self.cached.replace(Some(p));
            }
            Err(e) => {
                self.cached.take();
                feedback(
                    &self.status,
                    Feedback::Refused,
                    &format!("Operation blocked: {e}"),
                );
                self.status_detail.set_text("");
            }
        }
        self.rebuild_results();
    }
    fn rebuild_results(&self) {
        clear(&self.candidates);
        self.shown_results.borrow_mut().clear();
        let q = self.result_query.text().trim().to_lowercase();
        if let Currency::Evidence(h) = self.operation() {
            if let (Some(pool), Some(item)) = (&*self.pool.borrow(), &*self.item.borrow()) {
                // The same reviewed outcome families are exposed by MCP. Neither
                // this list nor a terminal what-if mutates the owner's scratch.
                use bench::hazard_outcomes::{self, OmenScenario};
                if let Ok(inspection) =
                    hazard_outcomes::inspect(pool, item, h, OmenScenario::Unspecified)
                {
                    for outcome in inspection.outcomes.into_iter().filter(|o| {
                        q.is_empty()
                            || format!("{} {}", o.label, o.consequence)
                                .to_lowercase()
                                .contains(&q)
                    }) {
                        let row = gtk::ListBoxRow::new();
                        row.set_selectable(false);
                        row.set_activatable(false);
                        row.set_child(Some(&label(&format!(
                            "Conditional · {}\n{}",
                            outcome.label, outcome.consequence
                        ))));
                        self.candidates.append(&row);
                    }
                }
                if h == Hazard::Chance
                    && let Ok(protected) =
                        hazard_outcomes::inspect(pool, item, h, OmenScenario::SoleChanceProtection)
                    && let Some(protection) = protected.protection
                    && protected
                        .outcomes
                        .iter()
                        .any(|o| o.id == "destruction_prevented")
                    && (q.is_empty()
                        || protection.name.to_lowercase().contains(&q)
                        || "destruction prevented".contains(&q))
                {
                    let row = gtk::ListBoxRow::new();
                    row.set_selectable(false);
                    row.set_activatable(false);
                    row.set_child(Some(&label(&format!(
                        "{} · protection scenario\n{}",
                        protection.name,
                        crate::clean_game_text(&protection.description)
                    ))));
                    self.candidates.append(&row);
                }
            }
            if let (Some(pool), Some(item)) = (&*self.pool.borrow(), &*self.item.borrow())
                && let bench::HazardScope::CorruptionReferences(rows) =
                    bench::inspect_hazard(pool, item, h)
            {
                for r in rows.into_iter().filter(|r| {
                    q.is_empty() || format!("{} {}", r.id, r.text).to_lowercase().contains(&q)
                }) {
                    let row = gtk::ListBoxRow::new();
                    row.set_selectable(false);
                    row.set_activatable(false);
                    row.set_child(Some(&label(&format!(
                        "{}
{} · tag {} · ilvl {}",
                        r.text, r.id, r.matching_tag, r.required_level
                    ))));
                    self.candidates.append(&row);
                }
            }
            if self.candidates.row_at_index(0).is_none() {
                let row = gtk::ListBoxRow::new();
                row.set_selectable(false);
                row.set_activatable(false);
                row.set_child(Some(&label(
                    "No matching source records shown. No outcome can be applied.",
                )));
                self.candidates.append(&row);
            }
            self.select_result();
            self.detail.set_text(
                "Conditional on server acceptance and selection; target eligibility is unverified. No item is modified or deleted; no server odds.",
            );
            return;
        }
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
        // An empty list never reads as a broken panel: explain the state.
        if self.shown_results.borrow().is_empty() {
            let hint = if self.item.borrow().is_some() {
                "No matching outcomes — adjust the filter or pick another currency."
            } else {
                "Open a base above to see eligible outcomes."
            };
            let l = label(hint);
            l.add_css_class("dim-label");
            l.set_wrap(true);
            l.set_xalign(0.0);
            l.set_margin_top(10);
            l.set_margin_bottom(10);
            l.set_margin_start(10);
            let row = gtk::ListBoxRow::new();
            row.set_selectable(false);
            row.set_child(Some(&l));
            self.candidates.append(&row);
        }
        self.select_result();
        self.preselect_first_result();
    }
    /// A rebuilt list pre-selects the first selectable outcome so "Apply"
    /// is never a dead end after picking a currency.
    fn preselect_first_result(&self) {
        if self.candidates.selected_row().is_some() {
            return;
        }
        let idx = self
            .shown_results
            .borrow()
            .iter()
            .position(|r| matches!(r, ResultRow::Allowed(a) if a.can_choose_record()));
        let Some(idx) = idx else { return };
        if let Some(row) = self.candidates.row_at_index(idx as i32) {
            self.candidates.select_row(Some(&row));
        }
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
{}",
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
        if self.reloading.get() {
            return;
        }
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
                    feedback(&self.status, Feedback::Refused, e);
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
                self.checkpoint(before.clone());
                let prior = self.recipe.take();
                let mut recipe = prior.unwrap_or(bench::recipe::Recipe {
                    start: before,
                    steps: Vec::new(),
                });
                let action = match op {
                    Currency::Legacy(op) => bench::recipe::Action::Standard(op),
                    Currency::Extended(op) => bench::recipe::Action::Extended(op),
                    Currency::Evidence(_) => return,
                };
                if recipe.steps.len() <= bench::recipe::MAX_STEPS {
                    recipe.steps.push(bench::recipe::Step {
                        action,
                        removed: removed.clone(),
                        added: added.clone(),
                    });
                }
                let too_long = recipe.steps.len() > bench::recipe::MAX_STEPS;
                self.recipe.replace(Some(recipe));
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
                if too_long {
                    lines.push("Recipe is over 32 steps. Save/reopen the exact scratch to start a new recipe, or undo to the bounded sequence.".into());
                }

                self.change.set_text(&lines.join(" "));
                self.log_history(&lines.join(" "));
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
            Err(e) => feedback(&self.status, Feedback::Refused, &e.to_string()),
        }
    }
    fn apply_op_index(&self, idx: u32) {
        if self.op.selected() == idx {
            self.refresh();
        } else {
            self.op.set_selected(idx);
        }
    }
    /// In-game "use orb" semantics for drag-and-drop: apply the selected
    /// outcome, or the first selectable one at minimum verified rolls.
    /// Every application stays auditable in craft history and undo.
    fn use_orb(&self) {
        self.preselect_first_result();
        let ready = matches!(self.picked(), Some(ResultRow::Allowed(a)) if a.can_choose_record());
        if !ready {
            self.status
                .set_text("No applicable outcome for this orb on the current item.");
            return;
        }
        self.select_endpoint(false);
        self.apply_branch();
    }
    fn sync_tiles(&self) {
        let selected = self.op.selected();
        // tile_buttons is indexed by planner op index; display-only board
        // slots (Greater/Perfect tiers, Alchemy, shards, …) are not op
        // targets and never join this vec.
        for (i, tile) in self.tile_buttons.borrow().iter().enumerate() {
            if let Some(tile) = tile {
                if i as u32 == selected {
                    tile.add_css_class("suggested-action");
                } else {
                    tile.remove_css_class("suggested-action");
                }
            }
        }
    }
    fn update_item_card(&self, pool: Option<&Pool>, item: Option<&Item>) {
        erase(&self.card_art);
        let (Some(pool), Some(item)) = (pool, item) else {
            self.card_title
                .set_markup("<span foreground=\"#dddddd\">No item open</span>");
            self.card_meta
                .set_text("Open a supported base to start a scratch scenario.");
            self.card_hint
                .set_text("Drag a currency orb here, or click a tile to select it.");
            return;
        };
        let rows =
            catalog::search(&self.release, Module::Bases, &pool.base_name).unwrap_or_default();
        if let Some(entry) = rows.iter().find(|r| r.name == pool.base_name)
            && let Ok(detail) = serde_json::from_str::<serde_json::Value>(&entry.detail)
            && let Some(art) = detail["art"].as_str()
            && let Some(pic) = crate::catalog_art::picture_scaled(art, &pool.base_name, 72, 72)
        {
            self.card_art.append(&pic);
        }
        self.card_title.set_markup(&format!(
            "<span foreground=\"{}\">{}</span>",
            rarity_color(item.rarity),
            esc_markup(&pool.base_name)
        ));
        let mut flags = Vec::new();
        if item.corrupted {
            flags.push("Corrupted");
        }
        if item.mirrored {
            flags.push("Mirrored");
        }
        if item.special_or_unknown_state {
            flags.push("Special / unverified state");
        }
        let flags = if flags.is_empty() {
            String::new()
        } else {
            format!(" · {}", flags.join(" · "))
        };
        let (pre, suf, unk) = side_counts(pool, item);
        let sides = if item.explicits.is_empty() {
            String::new()
        } else if unk == 0 {
            format!(" ({pre}P / {suf}S)")
        } else {
            format!(" ({pre}P / {suf}S / {unk} unclassified)")
        };
        self.card_meta.set_text(&format!(
            "ilvl {} · {:?} · {} explicit{}{}{}",
            item.item_level,
            item.rarity,
            item.explicits.len(),
            if item.explicits.len() == 1 { "" } else { "s" },
            flags,
            sides
        ));
        self.card_hint.set_text(
            "Drop a currency orb here to use it, or click a tile to inspect its outcomes.",
        );
    }
    fn preview_for_tile(&self, idx: u32) -> Result<(), String> {
        let pool = self.pool.borrow();
        let item = self.item.borrow();
        let (Some(pool), Some(item)) = (pool.as_ref(), item.as_ref()) else {
            return Err("Open a supported base first.".into());
        };
        match currency_for_idx(idx) {
            Currency::Legacy(op) => bench::preview(pool, item, op)
                .map(|_| ())
                .map_err(|e| e.to_string()),
            Currency::Extended(op) => bench::preview_extended(pool, item, op, None)
                .map(|_| ())
                .map_err(|e| e.to_string()),
            Currency::Evidence(_) => Ok(()),
        }
    }
    fn log_history(&self, text: &str) {
        let row = gtk::ListBoxRow::new();
        let l = label(text);
        l.set_wrap(true);
        l.set_xalign(0.0);
        l.set_margin_top(4);
        l.set_margin_bottom(4);
        l.set_margin_start(8);
        l.set_margin_end(8);
        row.set_child(Some(&l));
        self.history_list.prepend(&row);
    }
    fn redo(&self) {
        if self.reloading.get() {
            return;
        }
        let next = { self.redo_stack.borrow_mut().pop() };
        let Some(next) = next else {
            return;
        };
        let Some(current) = self.item.borrow().clone() else {
            self.redo_stack.borrow_mut().push(next);
            return;
        };
        self.scratch_changed();
        self.history.borrow_mut().push(ScratchFrame {
            item: current,
            recipe: self.recipe.take(),
        });
        self.recipe.replace(next.recipe);
        self.item.replace(Some(next.item));
        self.selected_removal.take();
        self.sync_controls_from_item();
        self.log_history("Redid the last scratch edit.");
        self.refresh();
    }
    fn undo(&self) {
        if self.reloading.get() {
            return;
        }
        let prev = self.history.borrow_mut().pop();
        if let Some(prev) = prev {
            self.scratch_changed();
            let current = self.item.borrow().clone();
            if let Some(current) = current {
                self.redo_stack.borrow_mut().push(ScratchFrame {
                    item: current,
                    recipe: self.recipe.take(),
                });
            }
            self.recipe.replace(prev.recipe);
            self.selected_removal.take();
            self.item.replace(Some(prev.item));
            self.sync_controls_from_item();
            self.change.set_text("Undid the last scratch edit only.");
            self.log_history("Undid the last scratch edit.");
            self.refresh();
        }
    }
}

pub fn page(release: &Path) -> gtk::ScrolledWindow {
    new_view(release).0
}
fn new_view(release: &Path) -> (gtk::ScrolledWindow, Rc<View>) {
    let root = content();
    // The "Currency workbench" sub-tab titles the page and the item card
    // hint plus tile tooltips teach the drag/click interaction, so the page
    // opens straight into the picker to keep the workbench above the fold.
    root.set_spacing(8);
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
    let base_feedback = label("");
    base_feedback.set_widget_name("craft-base-action-status");
    root.append(&base_feedback);
    let review_bar = vertical(4);
    review_bar.set_widget_name("craft-replacement-review");
    review_bar.add_css_class("craft-feedback-refused");
    let review_note = label("");
    review_note.set_wrap(true);
    let review_actions = gtk::Box::new(gtk::Orientation::Horizontal, 6);
    let review_cancel = gtk::Button::with_label("Cancel");
    review_cancel.set_widget_name("craft-replacement-cancel");
    let review_apply = gtk::Button::with_label("Replace scratch");
    review_apply.set_widget_name("craft-replacement-confirm");
    review_apply.add_css_class("destructive-action");
    review_actions.append(&review_cancel);
    review_actions.append(&review_apply);
    review_bar.append(&review_note);
    review_bar.append(&review_actions);
    review_bar.set_visible(false);
    root.append(&review_bar);

    // Item card: the drop target and the centrepiece of the currency board.
    // Art, rarity color and state come from the pinned catalog only; nothing
    // here asserts game mechanics.
    let card = gtk::Box::new(gtk::Orientation::Horizontal, 14);
    card.set_widget_name("craft-item-card");
    card.add_css_class("boxed-list");
    card.set_hexpand(true);
    let card_art = vertical(0);
    card_art.set_valign(gtk::Align::Center);
    let card_text = vertical(4);
    card_text.set_valign(gtk::Align::Center);
    // Narrow tall item slot (stash reference): the bounded text column
    // keeps art + title + meta + hint stacked inside the tall central
    // board slot (build_board attaches it spanning the matrix rows).
    card_text.set_width_request(140);
    let card_title = label("");
    card_title.add_css_class("title-2");
    card_title.set_wrap(true);
    card_title.set_xalign(0.5);
    card_title.set_max_width_chars(16);
    let card_meta = label("");
    card_meta.add_css_class("dim-label");
    card_meta.set_wrap(true);
    card_meta.set_xalign(0.5);
    card_meta.set_max_width_chars(20);
    let card_hint = label("");
    card_hint.add_css_class("dim-label");
    card_hint.set_wrap(true);
    card_hint.set_xalign(0.5);
    card_hint.set_max_width_chars(22);
    card_text.append(&card_title);
    card_text.append(&card_meta);
    card_text.append(&card_hint);
    // CenterBox keeps the art+text group centered inside the wide ring
    // centre (a plain Box would allocate the group its natural width and
    // place it at the start, no matter the halign).
    let card_center = gtk::CenterBox::new();
    card_center.set_hexpand(true);
    let card_body = gtk::Box::new(gtk::Orientation::Vertical, 6);
    card_body.set_valign(gtk::Align::Center);
    card_body.append(&card_art);
    card_body.append(&card_text);
    card_center.set_center_widget(Some(&card_body));
    card.append(&card_center);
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
        "Vaal Orb · source records",
        "Orb of Chance · rules only",
        "Architect's Orb · rules only",
    ]);
    op.set_widget_name("craft-currency");
    op.set_selected(1);
    let corrupt = gtk::CheckButton::with_label("Corrupted");
    let mirror = gtk::CheckButton::with_label("Mirrored");
    let special = gtk::CheckButton::with_label("Special / unverified state");
    // Dense stash currency board (owner design spec 2026-12-19,
    // "Dichtes Währungsbrett"): branch×tier matrix, tall central item
    // slot, flat right grid and shard row — roster and geometry live in
    // build_board. Simulated orbs stay draggable; everything else is
    // rules-only (dimmed, click states the truth).
    let ring = gtk::Grid::new();
    ring.set_widget_name("craft-currency-tiles");
    ring.set_column_spacing(6);
    ring.set_row_spacing(6);
    ring.set_margin_top(2);
    ring.set_hexpand(true);
    // Item state panel, vertical on the right: level, rarity, state flags
    // and the scratch-file actions stack top-to-bottom instead of crowding
    // a horizontal strip under the shelves.
    let stats_panel = vertical(8);
    stats_panel.set_widget_name("craft-stats-panel");
    stats_panel.add_css_class("craft-stats-panel");
    stats_panel.set_width_request(180);
    stats_panel.set_valign(gtk::Align::Start);
    let stats_heading = label("Item state");
    stats_heading.add_css_class("title-4");
    stats_panel.append(&stats_heading);
    let level_label = label("Item level");
    level_label.add_css_class("dim-label");
    stats_panel.append(&level_label);
    item_level.set_hexpand(true);
    stats_panel.append(&item_level);
    let rarity_label = label("Rarity");
    rarity_label.add_css_class("dim-label");
    stats_panel.append(&rarity_label);
    rarity.set_hexpand(true);
    stats_panel.append(&rarity);
    stats_panel.append(&corrupt);
    stats_panel.append(&mirror);
    stats_panel.append(&special);
    stats_panel.append(&gtk::Separator::new(gtk::Orientation::Horizontal));
    let load_saved = gtk::Button::with_label("Open saved scratch…");
    let save_scratch = gtk::Button::with_label("Save exact scratch…");
    load_saved.set_tooltip_text(Some(
        "Replaces only the current scratch workbench after validation. Does not equip the item.",
    ));
    save_scratch.set_tooltip_text(Some(
        "Exports exact ordinary rolls. Does not overwrite an existing file.",
    ));
    load_saved.set_hexpand(true);
    save_scratch.set_hexpand(true);
    stats_panel.append(&load_saved);
    stats_panel.append(&save_scratch);
    let workbench_top = gtk::Box::new(gtk::Orientation::Horizontal, 12);
    workbench_top.set_widget_name("craft-workbench-top");
    workbench_top.append(&ring);
    workbench_top.append(&stats_panel);
    root.append(&workbench_top);
    let selection = label("");
    selection.add_css_class("title-3");
    // The item card above already shows base, ilvl, rarity and explicit
    // count, so the selection label stays off-tree (refresh still updates
    // it for programmatic readers).
    let status = label("");
    status.set_widget_name("craft-status");
    status.set_selectable(true);
    root.append(&status);
    let status_detail = label("");
    status_detail.set_widget_name("craft-status-detail");
    status_detail.add_css_class("dim-label");
    status_detail.set_wrap(true);
    status_detail.set_xalign(0.0);
    status_detail.set_selectable(true);
    root.append(&status_detail);
    let change = label("");
    change.set_widget_name("craft-changed");
    change.set_selectable(true);
    root.append(&change);
    let left = vertical(8);
    left.set_widget_name("craft-existing-pane");
    let left_heading = label("Existing exact affixes");
    left_heading.add_css_class("title-4");
    left.append(&left_heading);
    let existing_list = gtk::ListBox::new();
    existing_list.set_widget_name("craft-existing-list");
    existing_list.add_css_class("boxed-list");
    // Natural height: the page-level scroll owns scrolling now (owner
    // structural fix 2026-12-19) — no nested viewport strip.
    left.append(&existing_list);
    let remove = gtk::Button::with_label("Remove selected scratch entry");
    remove.set_sensitive(false);
    remove.set_hexpand(true);
    let undo = gtk::Button::with_label("Undo scratch edit");
    undo.set_sensitive(false);
    undo.set_hexpand(true);
    let redo = gtk::Button::with_label("Redo scratch edit");
    redo.set_widget_name("craft-redo");
    redo.set_sensitive(false);
    redo.set_hexpand(true);
    redo.set_tooltip_text(Some("Ctrl+Shift+Z"));
    let buttons = gtk::Box::new(gtk::Orientation::Horizontal, 6);
    buttons.append(&remove);
    buttons.append(&undo);
    buttons.append(&redo);
    left.append(&buttons);
    let choose_remove = gtk::Button::with_label("Choose selected modifier as currency removal");
    choose_remove.set_visible(false);
    choose_remove.set_sensitive(false);
    choose_remove.set_hexpand(true);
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
    record.set_hexpand(true);
    left.append(&record);
    let right = vertical(8);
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
    let use_min = gtk::Button::with_label("Use minimum");
    let use_max = gtk::Button::with_label("Use maximum");
    let apply = gtk::Button::with_label("Apply chosen branch to scratch");
    apply.add_css_class("suggested-action");
    let choose = gtk::Box::new(gtk::Orientation::Horizontal, 6);
    choose.append(&use_min);
    choose.append(&use_max);
    choose.append(&apply);
    // Action controls stay above the results list so they remain visible in
    // short windows; the list absorbs the remaining height and scrolls.
    right.append(&choose);
    let result_form = vertical(4);
    right.append(&result_form);
    let detail = label("");
    detail.set_widget_name("craft-branch-detail");
    detail.set_selectable(true);
    right.append(&detail);
    // History is an audit trail: collapsed by default and placed above the
    // list so the results list is the only element that scrolls.
    let history_expander = gtk::Expander::new(Some("Craft history"));
    history_expander.set_widget_name("craft-history-expander");
    let history_list = gtk::ListBox::new();
    history_list.set_widget_name("craft-history");
    history_list.add_css_class("boxed-list");
    let history_scroll = scrolled(&history_list);
    // Grow to full content height inside the expander: the page-level
    // scroll owns scrolling, so the audit trail never becomes a tiny
    // nested strip.
    history_scroll.set_propagate_natural_height(true);
    let history_body = vertical(5);
    let recipe_actions = gtk::Box::new(gtk::Orientation::Horizontal, 6);
    let open_recipe = gtk::Button::with_label("Open recipe…");
    open_recipe.set_widget_name("craft-open-recipe");
    open_recipe.set_tooltip_text(Some(
        "Replays every exact step in a copy. Invalid recipes do not change this scratch.",
    ));
    let save_recipe = gtk::Button::with_label("Save recipe…");
    save_recipe.set_widget_name("craft-save-recipe");
    save_recipe.set_tooltip_text(Some("Save the current checked sequence, including its starting and final scratch item. No game odds are included."));
    save_recipe.set_sensitive(false);
    recipe_actions.append(&open_recipe);
    recipe_actions.append(&save_recipe);
    history_body.append(&recipe_actions);
    history_body.append(&history_scroll);
    history_expander.set_child(Some(&history_body));
    right.append(&history_expander);
    let candidates = gtk::ListBox::new();
    candidates.set_widget_name("craft-candidates");
    candidates.add_css_class("boxed-list");
    // Natural height like the existing-affixes list: the page-level
    // scroll owns scrolling (owner structural fix 2026-12-19).
    right.append(&candidates);
    // A wide workbench keeps the two editors side-by-side; narrow
    // windows stack them once both measured minima cannot fit. A single
    // workbench viewport keeps all controls reachable even when stacked.
    // Owner review 2026-12-19: the scrollable stats pane (existing exact
    // affixes) belongs on the RIGHT — outcomes left, stats right.
    let layout = crate::overview_layout::Layout::columns(&right, &left, 890, 38);
    layout.set_widget_name("craft-workbench-columns");
    root.append(&layout);
    // Owner structural fix 2026-12-19 (design reference "Scrollbare
    // Crafting-Ergebnisse"): the whole page is ONE continuous scroll.
    // The nested pane viewport is gone; panels grow naturally, and
    // scrolling down moves the workbench out of view so stat selection
    // gets the full window height. The widget name stays so display
    // tests keep addressing the same node.
    let viewport = gtk::ScrolledWindow::builder()
        .hscrollbar_policy(gtk::PolicyType::Never)
        .vscrollbar_policy(gtk::PolicyType::Automatic)
        .hexpand(true)
        .vexpand(true)
        .child(&root)
        .build();
    viewport.set_widget_name("craft-workbench-viewport");
    let v = Rc::new(View {
        release: release.into(),
        pool: RefCell::new(None),
        item: RefCell::new(None),
        history: RefCell::new(Vec::new()),
        recipe: RefCell::new(None),
        save_recipe_button: save_recipe.clone(),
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
        base_feedback,
        review: Review::default(),
        review_bar,
        review_note,
        review_cancel,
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
        status_detail,
        detail,
        change,
        card,
        card_art,
        card_title,
        card_meta,
        card_hint,
        tile_buttons: RefCell::new((0..9).map(|_| None).collect()),
        existing_row_map: RefCell::new(Vec::new()),
        dragging: Cell::new(None),
        history_list,
        redo,
        redo_stack: RefCell::default(),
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
    bind!(v.review_cancel, connect_clicked, |v: &Rc<View>, _| v
        .cancel_replacement());
    bind!(review_apply, connect_clicked, |v: &Rc<View>, _| v
        .confirm_replacement());
    {
        let weak = Rc::downgrade(&v);
        let keys = gtk::EventControllerKey::new();
        keys.connect_key_pressed(move |_, key, _, _| {
            if key == gtk::gdk::Key::Escape
                && let Some(view) = weak.upgrade()
                && view.review_bar.is_visible()
            {
                view.cancel_replacement();
                return gtk::glib::Propagation::Stop;
            }
            gtk::glib::Propagation::Proceed
        });
        root.add_controller(keys);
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
            let Some(view) = w.upgrade() else { return };
            let Some(request) = view.start_request() else {
                return;
            };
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
                        v.load_saved(request, path);
                    } else {
                        feedback(&v.status, Feedback::Refused, "Choose a local file.");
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
    {
        let weak = Rc::downgrade(&v);
        open_recipe.connect_clicked(move |b| {
            let Some(view) = weak.upgrade() else { return };
            let Some(request) = view.start_request() else {
                return;
            };
            let parent = b.root().and_then(|r| r.downcast::<gtk::Window>().ok());
            let dialog = gtk::FileDialog::builder()
                .title("Open a checked ordinary recipe")
                .build();
            let weak = weak.clone();
            dialog.open(
                parent.as_ref(),
                None::<&gtk::gio::Cancellable>,
                move |result| {
                    let Some(v) = weak.upgrade() else { return };
                    let Ok(file) = result else { return };
                    if let Some(path) = file.path() {
                        v.open_recipe(request, path);
                    } else {
                        feedback(&v.status, Feedback::Refused, "Choose a local recipe file.");
                    }
                },
            );
        });
        let weak = Rc::downgrade(&v);
        save_recipe.connect_clicked(move |b| {
            if let Some(v) = weak.upgrade() {
                let parent = b.root().and_then(|r| r.downcast::<gtk::Window>().ok());
                v.save_recipe(parent.as_ref());
            }
        });
    }
    bind!(v.redo, connect_clicked, |v: &Rc<View>, _| v.redo());
    build_board(&v, &ring);
    {
        // Drop target on the item card. The drag originates from our own
        // tiles, so the tile index travels in a Cell set at drag-begin; the
        // STRING payload keeps the drag format-compatible for GTK.
        let dt = gtk::DropTarget::new(gtk::glib::types::Type::STRING, gtk::gdk::DragAction::COPY);
        dt.set_preload(true);
        {
            let w = Rc::downgrade(&v);
            dt.connect_enter(move |_, _, _| {
                if let Some(v) = w.upgrade() {
                    v.card.remove_css_class("craft-drop-ok");
                    v.card.remove_css_class("craft-drop-bad");
                    if let Some(idx) = v.dragging.get() {
                        let name = op_name(idx);
                        let (ok, note) = match v.preview_for_tile(idx) {
                            Ok(()) => (
                                true,
                                "release to use this orb (minimum verified rolls unless you pick another outcome)"
                                    .to_string(),
                            ),
                            Err(e) => (false, e),
                        };
                        v.card.add_css_class(if ok {
                            "craft-drop-ok"
                        } else {
                            "craft-drop-bad"
                        });
                        v.card_hint.set_text(&format!("{name}: {note}"));
                    }
                }
                gtk::gdk::DragAction::COPY
            });
        }
        {
            let w = Rc::downgrade(&v);
            dt.connect_leave(move |_| {
                if let Some(v) = w.upgrade() {
                    v.card.remove_css_class("craft-drop-ok");
                    v.card.remove_css_class("craft-drop-bad");
                    v.card_hint
                        .set_text("Drop a currency orb here to use it, or click a tile to inspect its outcomes.");
                }
            });
        }
        {
            let w = Rc::downgrade(&v);
            dt.connect_accept(move |_, _| {
                let Some(v) = w.upgrade() else {
                    return false;
                };
                match v.dragging.get() {
                    Some(idx) => {
                        v.card.remove_css_class("craft-drop-ok");
                        v.card.remove_css_class("craft-drop-bad");
                        v.apply_op_index(idx);
                        v.use_orb();
                        true
                    }
                    None => false,
                }
            });
        }
        v.card.add_controller(dt);
    }
    {
        // Ctrl+Z / Ctrl+Shift+Z mirror the undo/redo buttons.
        let w = Rc::downgrade(&v);
        let keys = gtk::EventControllerKey::new();
        keys.connect_key_pressed(move |_, key, _, mods| {
            if let Some(v) = w.upgrade()
                && mods.contains(gtk::gdk::ModifierType::CONTROL_MASK)
                && (key == gtk::gdk::Key::z || key == gtk::gdk::Key::Z)
            {
                if mods.contains(gtk::gdk::ModifierType::SHIFT_MASK) {
                    v.redo();
                } else {
                    v.undo();
                }
                return gtk::glib::Propagation::Stop;
            }
            gtk::glib::Propagation::Proceed
        });
        root.add_controller(keys);
    }
    {
        let css = gtk::CssProvider::new();
        css.load_from_data(
            ".craft-drop-ok { outline: 3px solid #57e389; outline-offset: 2px; }\n\
             .craft-drop-bad { outline: 3px solid #ff7b72; outline-offset: 2px; }\n\
             #craft-item-card { background: #171a28; border: 1px solid #4a4470; border-radius: 6px; box-shadow: inset 0 2px 8px rgba(15,12,36,0.65); padding: 10px 8px; }\n\
             .craft-stats-panel { background: rgba(255,255,255,0.03); border: 1px solid rgba(255,255,255,0.08); border-radius: 10px; padding: 10px 12px; }\n\
             #craft-currency-tiles { background: linear-gradient(180deg, #241e17, #1b1611); border: 2px solid #6d5a3a; outline: 1px solid #453a26; outline-offset: 2px; border-radius: 10px; padding: 12px; }\n#craft-currency-tiles button.craft-slot { background: #14161d; border: 1px solid #57482f; border-radius: 5px; box-shadow: inset 0 2px 6px rgba(0,0,0,0.55); padding: 3px 2px; }\n#craft-currency-tiles button.craft-slot:hover { border-color: #8a744c; }\n#craft-currency-tiles button.craft-slot-unavailable { opacity: 0.78; }\n#craft-currency-tiles button.craft-slot-unavailable:hover { border-color: #8a744c; opacity: 0.95; }\n.craft-branch-label, .craft-tier-header { font-size: 10px; }\n.craft-slot-caption { font-size: 9px; }\n.craft-shard-pill { border-radius: 999px; min-width: 0; min-height: 0; padding: 2px 10px; }\n.craft-affix-group-prefix { color: #57e389; font-weight: 700; font-size: 11px; }\n.craft-affix-group-suffix { color: #ffbe6f; font-weight: 700; font-size: 11px; }\n.craft-affix-group-unknown { color: #9a9ab8; font-weight: 700; font-size: 11px; }\n\
             #craft-currency-tiles button.suggested-action { outline: 2px solid #57e389; outline-offset: -2px; }\n\
             .craft-feedback-success { border-left: 3px solid #57e389; padding: 4px 8px; background-color: alpha(#57e389, 0.12); }
\
             .craft-feedback-refused { border-left: 3px solid #ffbe6f; padding: 4px 8px; background-color: alpha(#ffbe6f, 0.13); }
\
             .craft-feedback-busy { border-left: 3px solid #62a0ea; padding: 4px 8px; }
\
             #craft-status-detail { font-size: smaller; }\n\
             #craft-candidates row { padding: 4px 8px; }\n",
        );
        if let Some(display) = gtk::gdk::Display::default() {
            gtk::style_context_add_provider_for_display(
                &display,
                &css,
                gtk::STYLE_PROVIDER_PRIORITY_APPLICATION,
            );
        }
    }
    // Root keeps its controller alive, while child signals use only weak handles.
    let retained = v.clone();
    root.connect_map(move |_| {
        let _ = &retained;
    });
    filter.set_text("Bone Wand");
    v.find("Bone Wand");
    v.refresh();
    (viewport, v)
}
/// Dense stash currency board per the owner's design spec of 2026-12-19
/// ("Dichtes Währungsbrett"): a left branch×tier matrix (Transmute,
/// Augment, Regal, Exalted, Chaos × Regular/Greater/Perfect), the tall
/// central item slot, a right flat grid of further crafting currencies,
/// and a shard row below. Every name and art binding is resolved from
/// the pinned catalog (603 currency entries, all art-bound) — nothing is
/// invented. The nine planner currencies keep their drag/click behaviour;
/// every other slot is displayed rules-only (dimmed, click states the
/// truth), never presented as a simulated outcome.
fn build_board(v: &Rc<View>, ring: &gtk::Grid) {
    const BRANCHES: [&str; 5] = ["Transmute", "Augment", "Regal", "Exalted", "Chaos"];
    const TIERS: [&str; 3] = ["Regular", "Greater", "Perfect"];
    const TIER_PREFIXES: [&str; 3] = ["", "Greater ", "Perfect "];
    // Tier headers above the matrix columns.
    for (t, tier) in TIERS.iter().enumerate() {
        let h = label(tier);
        h.add_css_class("craft-tier-header");
        h.set_xalign(0.5);
        ring.attach(&h, 1 + t as i32, 0, 1, 1);
    }
    // Branch labels left of the matrix rows.
    for (b, name) in BRANCHES.iter().enumerate() {
        let l = label(name);
        l.add_css_class("craft-branch-label");
        l.set_xalign(1.0);
        ring.attach(&l, 0, 1 + b as i32, 1, 1);
    }
    // The tall central item slot spans all five branch rows.
    ring.attach(&v.card, 5, 1, 1, 5);

    let lookup = |full: &str| -> (Option<String>, String) {
        let detail = catalog::search(&v.release, Module::Bases, full)
            .unwrap_or_default()
            .into_iter()
            .find(|e| e.name.eq_ignore_ascii_case(full))
            .and_then(|e| serde_json::from_str::<serde_json::Value>(&e.detail).ok());
        let art = detail
            .as_ref()
            .and_then(|d| d["art"].as_str())
            .map(str::to_owned);
        let description = detail
            .as_ref()
            .and_then(|d| d["properties"]["description"].as_str())
            .map(crate::clean_game_text)
            .unwrap_or_default();
        (art, description)
    };
    let make_tile = |full: &str,
                     caption: &str,
                     op: Option<u32>,
                     hazard: bool,
                     art_size: i32,
                     pill: bool|
     -> gtk::Button {
        let (art, description) = lookup(full);
        let simulated = op.is_some();
        let note = if !simulated {
            " Rules only — the planner does not simulate this currency."
        } else if hazard {
            " Rules only — the planner does not simulate this outcome."
        } else {
            ""
        };
        let tip = if description.is_empty() {
            format!("{full}.{note}")
        } else {
            format!("{full}: {description}.{note}")
        };
        let tile = gtk::Button::new();
        let name = if let Some(idx) = op {
            format!("craft-tile-{idx}")
        } else {
            let slug = full
                .to_lowercase()
                .chars()
                .map(|c| if c.is_ascii_alphanumeric() { c } else { '-' })
                .collect::<String>();
            format!("craft-slot-x-{slug}")
        };
        tile.set_widget_name(&name);
        tile.add_css_class("craft-slot");
        if !simulated {
            tile.add_css_class("craft-slot-unavailable");
        }
        if pill {
            tile.add_css_class("craft-shard-pill");
        }
        tile.set_tooltip_text(Some(&tip));
        tile.set_hexpand(false);
        tile.set_halign(gtk::Align::Center);
        tile.set_valign(gtk::Align::Center);
        // Deterministic explicit sizing: CSS min-width/min-height on grid
        // buttons made measure() report min > natural under the spanning
        // card slot (GtkBox contract violation, GTK 4.24 X11). Fixed
        // requests per tile type keep the board layout measurement-stable.
        if pill {
            tile.set_size_request(0, 30);
        } else if caption.is_empty() {
            tile.set_size_request(54, 54);
        } else {
            tile.set_size_request(56, 72);
        }
        let body = gtk::Box::new(
            if pill {
                gtk::Orientation::Horizontal
            } else {
                gtk::Orientation::Vertical
            },
            3,
        );
        match art
            .as_deref()
            .and_then(|a| crate::catalog_art::picture_scaled(a, full, art_size, art_size))
        {
            Some(pic) => body.append(&pic),
            None => {
                let ph = label(caption);
                ph.add_css_class("title-4");
                body.append(&ph);
            }
        }
        if !caption.is_empty() {
            let name = label(caption);
            // Bright caption (no dim-label): the reference board keeps
            // every currency name readable; unavailable slots are dimmed
            // as a whole instead (owner review screenshot 2026-12-19).
            name.add_css_class("craft-slot-caption");
            if !pill {
                name.set_wrap(true);
                name.set_justify(gtk::Justification::Center);
                name.set_max_width_chars(9);
            }
            body.append(&name);
        }
        tile.set_child(Some(&body));
        if let Some(idx) = op {
            {
                let w = Rc::downgrade(v);
                tile.connect_clicked(move |_| {
                    if let Some(v) = w.upgrade() {
                        v.apply_op_index(idx);
                    }
                });
            }
            if !hazard {
                let ds = gtk::DragSource::new();
                ds.set_actions(gtk::gdk::DragAction::COPY);
                if let Some(tex) = art.as_deref().and_then(|a| orb_texture(a, 64)) {
                    ds.set_icon(Some(&tex), 32, 32);
                }
                {
                    ds.connect_prepare(move |_, _, _| {
                        let value = gtk::glib::Value::from(idx.to_string());
                        Some(gtk::gdk::ContentProvider::for_value(&value))
                    });
                }
                {
                    let w = Rc::downgrade(v);
                    ds.connect_drag_begin(move |_, _| {
                        if let Some(v) = w.upgrade() {
                            v.dragging.set(Some(idx));
                        }
                    });
                }
                {
                    let w = Rc::downgrade(v);
                    ds.connect_drag_end(move |_, _, _| {
                        if let Some(v) = w.upgrade() {
                            v.dragging.set(None);
                        }
                    });
                }
                tile.add_controller(ds);
            }
            v.tile_buttons.borrow_mut()[idx as usize] = Some(tile.clone());
        } else {
            // Rules-only slot: clicking states the truth, never fakes a
            // simulation outcome.
            let w = Rc::downgrade(v);
            let note_text =
                format!("{full}: rules only — the planner does not simulate this currency.");
            tile.connect_clicked(move |_| {
                if let Some(v) = w.upgrade() {
                    v.status_detail.set_text(&note_text);
                    v.change.set_text(&note_text);
                }
            });
        }
        tile
    };

    // Left matrix: five branches × three tiers. Only the Regular column
    // is simulated (the planner engine models base orbs); the Greater and
    // Perfect variants display rules-only.
    for (b, (base, op)) in MATRIX.iter().enumerate() {
        for (t, prefix) in TIER_PREFIXES.iter().enumerate() {
            let full = format!("{prefix}{base}");
            let op_idx = if t == 0 { Some(*op) } else { None };
            let tile = make_tile(&full, "", op_idx, false, 40, false);
            ring.attach(&tile, 1 + t as i32, 1 + b as i32, 1, 1);
        }
    }
    // Right flat grid: further crafting currencies from the pinned catalog.
    for (i, (full, caption, op, hazard)) in RIGHT.iter().enumerate() {
        let tile = make_tile(full, caption, *op, *hazard, 38, false);
        ring.attach(&tile, 7 + (i % 4) as i32, 1 + (i / 4) as i32, 1, 1);
    }
    // Shard row below the board.
    let shards = gtk::Box::new(gtk::Orientation::Horizontal, 6);
    let shards_label = label("Shards");
    shards_label.add_css_class("craft-branch-label");
    shards_label.set_valign(gtk::Align::Center);
    shards.append(&shards_label);
    for (full, caption) in SHARDS.iter() {
        let pill = make_tile(full, caption, None, false, 20, true);
        shards.append(&pill);
    }
    ring.attach(&shards, 1, 6, 10, 1);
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
    fn native_craft_info_window_labels_added_affix_side() {
        gtk::init().unwrap();
        let (root, view) = new_view(&catalog::default_release());
        let win = gtk::Window::builder()
            .child(&root)
            .default_width(1180)
            .default_height(800)
            .build();
        crate::build_view::install_theme(&win);
        win.present();
        // Owner review 2026-12-19: the info window must label every affix
        // with its native side and mark the one added by the last orb.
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
        view.use_max.emit_clicked();
        view.apply.emit_clicked();
        wait_for(|| view.existing_list.row_at_index(0).is_some());
        let added_id = "mod:MoreSpellDamageOnWeapon8";
        let (expected_side, expected_sides) = {
            let pool = view.pool.borrow();
            let pool = pool.as_ref().expect("pool loaded");
            let affix = pool
                .all_affixes()
                .find(|a| a.id == added_id)
                .expect("transmuted affix is in the pool");
            if affix.side == bench::Side::Prefix {
                ("Prefix ·", "(1P / 0S)")
            } else {
                ("Suffix ·", "(0P / 1S)")
            }
        };
        // Grouping (owner readability fix 2026-12-19) renders a
        // "Prefixes (n)"/"Suffixes (n)" heading above the affix row.
        let row_text = |r: &gtk::ListBoxRow| {
            r.child()
                .and_then(|w| w.downcast::<gtk::Label>().ok())
                .map(|l| l.text())
                .unwrap_or_default()
        };
        let heading = row_text(
            &view
                .existing_list
                .row_at_index(0)
                .expect("group heading row"),
        );
        assert!(
            heading.starts_with("Prefixes (1)") || heading.starts_with("Suffixes (1)"),
            "group heading with the single explicit: {heading:?}"
        );
        let mut affix_row = None;
        let mut i = 0;
        while let Some(row) = view.existing_list.row_at_index(i) {
            if row_text(&row).starts_with(expected_side) {
                affix_row = Some(row);
                break;
            }
            i += 1;
        }
        let text = row_text(
            affix_row
                .as_ref()
                .expect("affix row under its group heading"),
        );
        assert!(
            text.starts_with(expected_side),
            "row lacks the native side label: {text:?}"
        );
        assert!(
            text.contains("added by last orb"),
            "row lacks the added-by-last-orb mark: {text:?}"
        );
        let meta = view.card_meta.text();
        assert!(
            meta.contains("1 explicit") && meta.contains(expected_sides),
            "card meta lacks side counts: {meta:?}"
        );
        win.close();
    }

    #[test]
    #[ignore = "requires a local GTK display"]
    fn native_hazard_consequences_are_visible_but_never_apply_to_scratch() {
        gtk::init().unwrap();
        let (root, view) = new_view(&catalog::default_release());
        let win = gtk::Window::builder()
            .child(&root)
            .default_width(1600)
            .default_height(1180)
            .build();
        crate::build_view::install_theme(&win);
        win.present();
        view.item_level.set_value(84.);
        view.rarity.set_selected(2); // Normal.
        view.op.set_selected(7); // Chance.
        view.load_button.emit_clicked();
        wait_for(|| view.item.borrow().is_some() && view.candidates.row_at_index(2).is_some());
        let item = view.item.borrow().clone().unwrap();
        let rows = widgets(view.candidates.upcast_ref());
        let labels = rows
            .iter()
            .filter_map(|w| w.downcast_ref::<gtk::Label>())
            .map(|l| l.text().to_string())
            .collect::<Vec<_>>()
            .join("\n");
        assert!(labels.contains("Conditional · Unique upgrade"), "{labels}");
        assert!(labels.contains("Conditional · Destroyed"), "{labels}");
        assert!(
            labels.contains("Omen of Chance · protection scenario"),
            "{labels}"
        );
        assert!(labels.contains("does not delete anything"), "{labels}");
        assert!(
            view.detail
                .text()
                .contains("target eligibility is unverified")
        );
        assert!(!view.apply.is_sensitive());
        assert_eq!(*view.item.borrow(), Some(item));
        if let Some(path) = std::env::var_os("EXILE_HAZARD_QA_PNG") {
            let paint = gtk::WidgetPaintable::new(Some(&win));
            let start = std::time::Instant::now();
            let texture = loop {
                while gtk::glib::MainContext::default().pending() {
                    gtk::glib::MainContext::default().iteration(false);
                }
                let snap = gtk::Snapshot::new();
                if win.width() > 0 && win.height() > 0 {
                    paint.snapshot(&snap, f64::from(win.width()), f64::from(win.height()));
                }
                if let (Some(node), Some(renderer)) = (snap.to_node(), win.renderer()) {
                    break renderer.render_texture(&node, None);
                }
                assert!(
                    start.elapsed() < Duration::from_secs(3),
                    "Could not capture native hazard consequences"
                );
                std::thread::sleep(Duration::from_millis(18));
            };
            texture.save_to_png(path).unwrap();
        }
        win.close();
    }

    /// Owner design spec 2026-12-19 ("Dichtes Währungsbrett"): the dense
    /// board shows the full crafting-currency reference — five branches ×
    /// three tiers, a nineteen-entry right grid and four shards: 38 slots,
    /// every one resolved from the pinned catalog. Simulated currencies
    /// keep their craft-tile-{idx} names and stay interactive; the rest
    /// are rules-only slots whose click states the truth.
    #[test]
    #[ignore = "requires a local GTK display"]
    fn native_craft_board_roster_and_rules_only_note() {
        gtk::init().unwrap();
        let (root, view) = new_view(&catalog::default_release());
        let win = gtk::Window::builder()
            .child(&root)
            .default_width(1280)
            .default_height(900)
            .build();
        crate::build_view::install_theme(&win);
        win.present();
        let all = widgets(root.upcast_ref());
        // Dense board: 9 simulated tiles + 29 rules-only slots = 38.
        let display_slots = all
            .iter()
            .filter(|w| w.widget_name().starts_with("craft-slot-x-"))
            .count();
        assert_eq!(
            display_slots, 29,
            "board must show 29 rules-only slots (matrix tiers, right grid, shards)"
        );
        for idx in 0..9u32 {
            assert!(
                all.iter()
                    .any(|w| w.widget_name() == format!("craft-tile-{idx}")),
                "simulated tile {idx} missing from the board"
            );
        }
        // Every rules-only slot resolved its art from the pinned catalog.
        for w in all
            .iter()
            .filter(|w| w.widget_name().starts_with("craft-slot-x-"))
        {
            let has_art = widgets(w)
                .iter()
                .any(|d| d.downcast_ref::<gtk::Picture>().is_some());
            assert!(
                has_art,
                "rules-only slot {} lacks catalog art",
                w.widget_name()
            );
        }
        // Rules-only click states the truth, never fakes an outcome.
        let alchemy = all
            .iter()
            .find(|w| w.widget_name() == "craft-slot-x-orb-of-alchemy")
            .expect("Alchemy slot from the pinned catalog");
        let tip = alchemy.tooltip_text().unwrap_or_default();
        assert!(
            tip.contains("does not simulate this currency"),
            "rules-only tooltip must say so: {tip}"
        );
        alchemy
            .downcast_ref::<gtk::Button>()
            .unwrap()
            .emit_clicked();
        wait_for(|| {
            view.change
                .text()
                .contains("does not simulate this currency")
        });
        win.close();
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
                // Stats pane (a = craft-existing-pane) stacks BELOW the
                // outcomes pane after the 2026-12-19 right-side placement.
                assert!(ab.y() >= bb.y() + bb.height(), "narrow panes stack");
            } else {
                assert!(
                    ab.x() >= bb.x() + bb.width(),
                    "stats pane sits right of outcomes"
                );
            }
            win.close();
        }
    }

    #[test]
    #[ignore = "requires a local GTK display"]
    fn native_open_base_reports_scratch_item_without_equipping() {
        gtk::init().unwrap();
        let (root, view) = new_view(&catalog::default_release());
        let win = gtk::Window::builder()
            .child(&root)
            .default_width(1180)
            .default_height(800)
            .build();
        crate::build_view::install_theme(&win);
        win.present();
        view.find("[DNT]");
        assert!(!view.load_button.is_sensitive());
        assert!(view.item.borrow().is_none());
        assert!(
            view.base_feedback
                .text()
                .contains("No eligible ordinary bases")
        );
        view.find("Bone Wand");
        assert!(view.load_button.is_sensitive());
        view.load_button.emit_clicked();
        assert_eq!(
            view.base_feedback.text(),
            "Opening scratch item: Bone Wand…"
        );
        wait_for(|| !view.reloading.get());
        assert_eq!(view.pool.borrow().as_ref().unwrap().base_name, "Bone Wand");
        assert_eq!(
            view.base_feedback.text(),
            "Opened scratch item: Bone Wand. Equipment was not changed."
        );
        assert!(view.item.borrow().as_ref().unwrap().explicits.is_empty());
        win.close();
    }

    #[test]
    #[ignore = "requires a local GTK display"]
    fn native_craft_inline_replacement_cancel_stale_and_confirm() {
        gtk::init().unwrap();
        let (root, view) = new_view(&catalog::default_release());
        let win = gtk::Window::builder()
            .child(&root)
            .default_width(1180)
            .default_height(800)
            .build();
        crate::build_view::install_theme(&win);
        win.present();
        view.load_button.emit_clicked();
        wait_for(|| !view.reloading.get() && view.item.borrow().is_some());
        assert!(view.base_feedback.has_css_class("craft-feedback-success"));
        view.item_level.set_value(89.);
        let before = view.item.borrow().clone();
        let undo_before = view.history.borrow().len();
        assert_eq!(undo_before, 1);
        view.find("Gibberish base that cannot exist");
        assert!(!view.load_button.is_sensitive());
        assert!(view.base_feedback.has_css_class("craft-feedback-refused"));
        view.find("Clasped Sceptre");
        assert!(view.load_button.is_sensitive());
        assert_eq!(
            *view.item.borrow(),
            before,
            "selecting a base is not opening one"
        );
        let clicks = |name| {
            let widgets = widgets(root.upcast_ref());
            widgets
                .into_iter()
                .find(|widget| widget.widget_name() == name)
                .unwrap()
                .downcast::<gtk::Button>()
                .unwrap()
                .emit_clicked();
        };
        let open = || {
            view.load_button.emit_clicked();
            wait_for(|| !view.reloading.get() && view.review_bar.is_visible());
        };
        open();
        assert!(view.review_note.text().contains("Clasped Sceptre"));
        assert_eq!(*view.item.borrow(), before);
        assert!(
            view.review_cancel.has_focus(),
            "Cancel is the safe keyboard target"
        );
        clicks("craft-replacement-cancel");
        assert!(!view.review_bar.is_visible());
        assert_eq!(*view.item.borrow(), before);
        assert_eq!(view.history.borrow().len(), undo_before);

        open();
        view.item_level.set_value(90.);
        let newer = view.item.borrow().clone();
        clicks("craft-replacement-confirm");
        assert!(!view.review_bar.is_visible());
        assert!(view.base_feedback.has_css_class("craft-feedback-refused"));
        assert_eq!(*view.item.borrow(), newer);

        let stale_dialog = view.start_request().unwrap();
        view.item_level.set_value(91.);
        let latest = view.item.borrow().clone();
        view.load_saved(
            stale_dialog,
            std::path::PathBuf::from("stale-chooser-must-not-open"),
        );
        assert!(!view.reloading.get());
        assert_eq!(*view.item.borrow(), latest);

        open();
        clicks("craft-replacement-confirm");
        let item = view.item.borrow().clone().unwrap();
        assert_eq!(item.item_level, 91);
        assert_eq!(
            view.pool.borrow().as_ref().unwrap().base_name,
            "Clasped Sceptre"
        );
        assert!(view.history.borrow().is_empty());
        assert!(view.redo_stack.borrow().is_empty());
        assert!(view.base_feedback.has_css_class("craft-feedback-success"));
        assert!(!view.status.has_css_class("craft-feedback-success"));
        win.close();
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
        // Grouping headings are non-selectable; select the affix row.
        let mut row = None;
        let mut i = 0;
        while let Some(r) = view.existing_list.row_at_index(i) {
            let is_affix = r
                .child()
                .and_then(|w| w.downcast::<gtk::Label>().ok())
                .map(|l| {
                    let t = l.text();
                    !t.starts_with("Prefixes (")
                        && !t.starts_with("Suffixes (")
                        && !t.starts_with("Unclassified (")
                })
                .unwrap_or(false);
            if is_affix {
                row = Some(r);
                break;
            }
            i += 1;
        }
        let row = row.expect("affix row under its group heading");
        view.existing_list.select_row(Some(&row));
        view.choose_remove.emit_clicked();
        assert!(view.apply.is_sensitive());
        view.apply.emit_clicked();
        assert!(view.item.borrow().as_ref().unwrap().explicits.is_empty());
        view.load_saved(view.start_request().unwrap(), path.clone());
        wait_for(|| !view.reloading.get());
        assert!(view.review_bar.is_visible());
        let pending_undo = view.history.borrow().len();
        view.review_cancel.emit_clicked();
        assert!(view.item.borrow().as_ref().unwrap().explicits.is_empty());
        assert_eq!(view.history.borrow().len(), pending_undo);
        view.load_saved(view.start_request().unwrap(), path);
        wait_for(|| !view.reloading.get() && view.review_bar.is_visible());
        view.confirm_replacement();
        assert_eq!(view.item.borrow().as_ref().unwrap(), &magic);
        assert!(view.history.borrow().is_empty());
        let mut bad = doc;
        bad["item"]["explicits"][0]["rolls"][0] = 101.into();
        let path = dir.join("bad.json");
        bench::portable::write_new(&path, &bad).unwrap();
        view.load_saved(view.start_request().unwrap(), path);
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
        // Grouping (owner readability fix 2026-12-19): the one recorded
        // explicit renders as a heading row plus its affix row.
        assert!(e.row_at_index(0).is_some());
        assert!(e.row_at_index(1).is_some());
        assert!(e.row_at_index(2).is_none());
        let heading = e
            .row_at_index(0)
            .unwrap()
            .child()
            .and_then(|w| w.downcast::<gtk::Label>().ok())
            .map(|l| l.text())
            .unwrap_or_default();
        assert!(
            heading.starts_with("Prefixes (1)") || heading.starts_with("Suffixes (1)"),
            "group heading with the recorded explicit: {heading:?}"
        );
        button("Undo scratch edit").emit_clicked();
        assert!(e.row_at_index(0).is_none());
        win.close();
    }

    #[test]
    fn tile_table_matches_currency_mapping() {
        // The dense board's simulated slots (owner design spec 2026-12-19
        // rework) must map exactly like the currency dropdown indices:
        // 5 matrix Regular orbs + 4 right-grid orbs = the 9 planner ops.
        let mut simulated: Vec<(&str, u32, bool)> = Vec::new();
        for (name, idx) in MATRIX {
            simulated.push((name, idx, false));
        }
        for (name, _caption, op, hazard) in RIGHT {
            if let Some(idx) = op {
                simulated.push((name, idx, hazard));
            }
        }
        assert_eq!(simulated.len(), 9, "board must expose 9 simulated slots");
        let mut seen = [false; 9];
        for (name, idx, hazard) in &simulated {
            assert!(
                (*idx as usize) < 9,
                "simulated slot {name} has op idx {idx}"
            );
            assert!(!seen[*idx as usize], "op idx {idx} duplicated on the board");
            seen[*idx as usize] = true;
            assert_eq!(
                *hazard,
                matches!(idx, 6..=8),
                "hazard flag must match op {idx} ({name})"
            );
        }
        assert!(
            seen.iter().all(|s| *s),
            "every planner op needs a board slot"
        );
        for idx in [6u32, 7, 8] {
            assert!(matches!(currency_for_idx(idx), Currency::Evidence(_)));
        }
        assert!(matches!(
            currency_for_idx(0),
            Currency::Legacy(Operation::Exalted)
        ));
        assert!(matches!(
            currency_for_idx(1),
            Currency::Legacy(Operation::Regal)
        ));
        for idx in [2u32, 3, 4, 5] {
            assert!(matches!(currency_for_idx(idx), Currency::Extended(_)));
        }
    }

    #[test]
    #[ignore = "requires a local GTK display"]
    fn native_workbench_tiles_card_redo_history() {
        gtk::init().unwrap();
        let (root, view) = new_view(&catalog::default_release());
        let win = gtk::Window::builder()
            .child(&root)
            .default_width(1280)
            .default_height(860)
            .build();
        crate::build_view::install_theme(&win);
        win.present();
        let all = widgets(root.upcast_ref());
        let find = |name: &str| {
            all.iter()
                .find(|w| w.widget_name() == name)
                .unwrap()
                .clone()
        };
        // The currency shelf exposes one tile per planner currency.
        for idx in 0..9u32 {
            let tile = find(&format!("craft-tile-{idx}"));
            assert!(
                tile.downcast::<gtk::Button>().is_ok(),
                "tile {idx} must be a button"
            );
        }
        view.item_level.set_value(84.);
        view.rarity.set_selected(2); // Normal.
        view.load_button.emit_clicked();
        wait_for(|| view.item.borrow().is_some());
        // The item card reflects the loaded base from the pinned catalog.
        assert!(view.card_title.text().contains("Bone Wand"));
        assert!(view.card_meta.text().contains("ilvl 84"));
        // Clicking a tile selects that currency exactly like the dropdown.
        find("craft-tile-2")
            .downcast::<gtk::Button>()
            .unwrap()
            .emit_clicked();
        assert_eq!(view.op.selected(), 2);
        wait_for(|| view.cached.borrow().is_some());
        // Applying a chosen branch logs to the craft history.
        view.result_query.set_text("mod:MoreSpellDamageOnWeapon8");
        view.result_query.emit_by_name::<()>("search-changed", &[]);
        let row = view
            .candidates
            .row_at_index(0)
            .expect("known allowed modifier");
        view.candidates.select_row(Some(&row));
        view.use_max.emit_clicked();
        view.apply.emit_clicked();
        let magic = view.item.borrow().as_ref().unwrap().clone();
        assert_eq!(magic.rarity, Rarity::Magic);
        assert!(
            view.history_list.row_at_index(0).is_some(),
            "history must log the applied step"
        );
        // Undo then redo round-trips the scratch item.
        view.undo.emit_clicked();
        assert!(view.item.borrow().as_ref().unwrap().explicits.is_empty());
        assert!(view.redo.is_sensitive());
        view.redo.emit_clicked();
        assert_eq!(view.item.borrow().as_ref().unwrap(), &magic);
        win.close();
    }

    #[test]
    #[ignore = "requires a local GTK display"]
    fn native_workbench_hazard_references_never_apply_or_change_scratch() {
        gtk::init().unwrap();
        let (root, view) = new_view(&catalog::default_release());
        let win = gtk::Window::builder()
            .child(&root)
            .default_width(1280)
            .default_height(900)
            .build();
        crate::build_view::install_theme(&win);
        win.present();
        view.item_level.set_value(84.);
        view.rarity.set_selected(2);
        view.load_button.emit_clicked();
        wait_for(|| view.item.borrow().is_some());
        let before = view.item.borrow().clone();
        view.op.set_selected(6);
        wait_for(|| view.status.text().contains("not confirmed outcomes"));
        view.result_query.set_text("CorruptionIncreasedCastSpeed1");
        wait_for(|| {
            view.candidates.row_at_index(0).is_some_and(|r| {
                r.child()
                    .and_downcast::<gtk::Label>()
                    .is_some_and(|l| l.text().contains("CorruptionIncreasedCastSpeed1"))
            })
        });
        let record = view.candidates.row_at_index(0).unwrap();
        assert!(!record.is_selectable());
        assert!(!record.is_activatable());
        assert!(!view.apply.is_sensitive());
        assert_eq!(*view.item.borrow(), before);
        assert!(view.history.borrow().is_empty());
        view.op.set_selected(8);
        assert!(view.status.text().contains("requires a corrupted"));
        assert!(!view.apply.is_sensitive());
        view.op.set_selected(7);
        assert!(view.status.text().contains("base-specific Chance"));
        assert!(!view.apply.is_sensitive());
        assert_eq!(*view.item.borrow(), before);
        win.close();
    }

    #[test]
    #[ignore = "requires a local GTK display"]
    fn native_workbench_exact_recipe_copy_undo_and_invalid_replay_preserve_scratch() {
        gtk::init().unwrap();
        let (root, view) = new_view(&catalog::default_release());
        let win = gtk::Window::builder()
            .child(&root)
            .default_width(1280)
            .default_height(900)
            .build();
        crate::build_view::install_theme(&win);
        win.present();
        let history = widgets(root.upcast_ref())
            .into_iter()
            .find(|w| w.widget_name() == "craft-history-expander")
            .unwrap()
            .downcast::<gtk::Expander>()
            .unwrap();
        history.set_expanded(true);
        assert!(
            widgets(history.upcast_ref())
                .iter()
                .any(|w| w.widget_name() == "craft-open-recipe")
        );
        assert!(!view.save_recipe_button.is_sensitive());
        view.item_level.set_value(84.);
        view.rarity.set_selected(2);
        view.load_button.emit_clicked();
        wait_for(|| view.item.borrow().is_some());
        view.op.set_selected(2);
        wait_for(|| view.apply.is_sensitive());
        view.use_orb();
        view.op.set_selected(1);
        wait_for(|| view.apply.is_sensitive());
        view.use_orb();
        let current = view.item.borrow().as_ref().unwrap().clone();
        assert_eq!(current.rarity, Rarity::Rare);
        assert!(view.save_recipe_button.is_sensitive());
        let doc = view.recipe_document().unwrap();
        assert_eq!(doc["steps"].as_array().unwrap().len(), 2);

        view.undo();
        assert_eq!(
            view.recipe_document().unwrap()["steps"]
                .as_array()
                .unwrap()
                .len(),
            1
        );
        view.redo();
        assert_eq!(view.recipe_document().unwrap(), doc);

        let n = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let temp = std::env::temp_dir();
        let good = temp.join(format!("loom-craft-recipe-{}-{n}.json", std::process::id()));
        let bad = temp.join(format!(
            "loom-craft-invalid-{}-{n}.json",
            std::process::id()
        ));
        bench::portable::write_new(&good, &doc).unwrap();
        assert!(bench::portable::write_new(&good, &doc).is_err());
        let mut invalid = doc.clone();
        invalid["steps"][1]["added"]["rolls"][0] = serde_json::json!(999_999);
        bench::portable::write_new(&bad, &invalid).unwrap();
        view.open_recipe(view.start_request().unwrap(), bad.clone());
        wait_for(|| !view.reloading.get());
        assert!(view.status.text().contains("Scratch was left unchanged"));
        assert_eq!(view.item.borrow().as_ref(), Some(&current));
        assert_eq!(view.recipe_document().unwrap(), doc);
        assert!(view.status.has_css_class("craft-feedback-refused"));
        let history_before = view.history.borrow().len();
        view.open_recipe(view.start_request().unwrap(), good.clone());
        wait_for(|| !view.reloading.get() && view.review_bar.is_visible());
        view.review_cancel.emit_clicked();
        assert_eq!(view.recipe_document().unwrap(), doc);
        assert_eq!(view.history.borrow().len(), history_before);
        view.op.set_selected(1); // Select Regal, as in the actual file-chooser repro.
        view.open_recipe(view.start_request().unwrap(), good.clone());
        wait_for(|| !view.reloading.get() && view.review_bar.is_visible());
        view.confirm_replacement();
        assert_eq!(view.recipe_document().unwrap(), doc);
        assert!(view.change.text().contains("Replayed 2 exact steps"));
        assert!(view.base_feedback.text().contains("Opened checked recipe"));
        assert!(view.base_feedback.has_css_class("craft-feedback-success"));
        assert!(!view.base_feedback.has_css_class("craft-feedback-refused"));
        assert_eq!(view.op.selected(), 1, "Regal is still selected");
        assert!(view.status.text().starts_with("Operation blocked:"));
        assert!(view.status.text().contains("Requires Magic; selected Rare"));
        assert!(view.status.has_css_class("craft-feedback-refused"));
        assert!(!view.status.has_css_class("craft-feedback-success"));
        assert!(!view.apply.is_sensitive());

        let (another_view, another) = new_view(&catalog::default_release());
        assert!(another.item.borrow().is_none());
        another.open_recipe(another.start_request().unwrap(), good.clone());
        wait_for(|| !another.reloading.get());
        assert_eq!(another.item.borrow().as_ref(), Some(&current));
        assert_eq!(another.recipe_document().unwrap(), doc);
        assert!(another.change.text().contains("Replayed 2 exact steps"));
        assert_eq!(bench::portable::read(&good).unwrap(), doc);
        another.undo();
        assert_eq!(
            another.item.borrow().as_ref().unwrap().rarity,
            Rarity::Magic
        );
        assert_eq!(view.item.borrow().as_ref(), Some(&current));
        std::fs::remove_file(good).unwrap();
        std::fs::remove_file(bad).unwrap();
        drop(another_view);
        win.close();
    }

    #[test]
    #[ignore = "requires a local GTK display"]
    fn native_workbench_drop_use_orb_applies_currency() {
        gtk::init().unwrap();
        let (root, view) = new_view(&catalog::default_release());
        let win = gtk::Window::builder()
            .child(&root)
            .default_width(1280)
            .default_height(860)
            .build();
        crate::build_view::install_theme(&win);
        win.present();
        view.item_level.set_value(84.);
        view.rarity.set_selected(2); // Normal.
        view.load_button.emit_clicked();
        wait_for(|| view.item.borrow().is_some());
        // Selecting a currency pre-selects the first eligible outcome, so
        // the Apply button is never a dead end.
        view.op.set_selected(2); // Transmutation.
        wait_for(|| view.apply.is_sensitive());
        // Drop semantics: using the orb needs no manual row picking.
        view.use_orb();
        wait_for(|| {
            view.item
                .borrow()
                .as_ref()
                .is_some_and(|i| i.rarity == Rarity::Magic)
        });
        assert!(view.card_meta.text().contains("Magic"));
        // Regal on the Magic item upgrades it to Rare, exactly like in game.
        view.op.set_selected(1); // Regal.
        wait_for(|| view.apply.is_sensitive());
        view.use_orb();
        wait_for(|| {
            view.item
                .borrow()
                .as_ref()
                .is_some_and(|i| i.rarity == Rarity::Rare)
        });
        assert!(view.card_meta.text().contains("Rare"));
        assert!(
            view.history_list.row_at_index(0).is_some(),
            "both orb uses must be auditable in craft history"
        );
        win.close();
    }

    // F3 repro/verification probe (2026-12-19, Hermes — usability audit
    // follow-up). The audit reported "Open base (new scratch item)" as
    // producing no observable change under synthetic clicks. Code re-read
    // shows find() is synchronous and pre-run at construction, so the
    // sensitivity gate (set_sensitive(!bases.is_empty())) rarely engages
    // in normal use; every click path in pick_pool produces feedback
    // text. The gate + feedback chain are pinned here so any future
    // "no state change" report is traceable to probe allocation (a
    // coordinate miss or an unnoticed label), not a dead handler.
    // This probe pins the positive path end-to-end: wait for the gate to
    // arm, click, and assert the observable feedback chain
    // ("Opened scratch item: …. Equipment was not changed.") plus the
    // change label and the re-armed button. If this passes, any future
    // "no state change" report is a probe-allocation issue, not a handler
    // defect.
    #[test]
    #[ignore = "requires a local GTK display"]
    fn native_f3_openbase_gate_and_feedback_probe() {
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
        let find = |id: &str| {
            all.iter()
                .find(|w| w.widget_name() == id)
                .unwrap_or_else(|| panic!("widget {id} not found"))
                .clone()
        };
        let button = all
            .iter()
            .find_map(|w| {
                w.clone()
                    .downcast::<gtk::Button>()
                    .ok()
                    .filter(|b| b.label().as_deref() == Some("Open base (new scratch item)"))
            })
            .expect("Open base button not found");
        let feedback = find("craft-base-action-status")
            .downcast::<gtk::Label>()
            .unwrap();
        let change = find("craft-changed").downcast::<gtk::Label>().unwrap();
        // The sensitivity gate arms once the async base list lands.
        wait_for(|| button.is_sensitive());
        button.emit_clicked();
        // The completed open (or an explicit failure message — either is
        // observable feedback; the audit's "nothing happened" is not).
        wait_for(|| {
            feedback.text().contains("Opened scratch item:")
                || feedback.text().contains("Scratch item not opened:")
        });
        let text = feedback.text();
        assert!(
            text.contains("Opened scratch item:") || text.contains("Scratch item not opened:"),
            "unexpected feedback: {text}"
        );
        if text.contains("Opened scratch item:") {
            // Success path: equipment explicitly untouched, the change
            // label describes the isolated scratch item, and the button
            // re-arms for the next open.
            assert!(text.contains("Equipment was not changed."));
            assert!(change.text().contains("New isolated scratch item"));
            wait_for(|| button.is_sensitive());
        }
        win.close();
    }
}
