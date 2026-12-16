use crate::{catalog_art, clean_game_text, content, friendly, heading, label, scrolled, vertical};
use catalog::{Entry, ItemOrder, ItemScope, Module};
use gtk::prelude::*;
use gtk4 as gtk;
use std::cell::{Cell, RefCell};
use std::path::Path;
use std::rc::Rc;

#[derive(Clone, Copy)]
enum Browse {
    Items(ItemScope),
    Records(Module),
}

const MODES: [(&str, Browse); 10] = [
    ("All items", Browse::Items(ItemScope::All)),
    ("Base items", Browse::Items(ItemScope::Bases)),
    ("Uniques", Browse::Items(ItemScope::Uniques)),
    ("Prefixes", Browse::Records(Module::Prefixes)),
    ("Suffixes", Browse::Records(Module::Suffixes)),
    ("Special modifiers", Browse::Records(Module::Specials)),
    ("Skill and Spirit gems", Browse::Records(Module::Skills)),
    ("Supports", Browse::Records(Module::Supports)),
    ("Augments", Browse::Records(Module::Augments)),
    ("Reference", Browse::Records(Module::Other)),
];

fn mode(which: u32) -> Browse {
    MODES.get(which as usize).unwrap_or(&MODES[0]).1
}

fn art(e: &Entry, size: i32) -> Option<gtk::Widget> {
    let v = serde_json::from_str::<serde_json::Value>(&e.detail).ok()?;
    catalog_art::codex_picture(v["art"].as_str()?, &e.name, size)
}

fn populate(
    list: &gtk::ListBox,
    status: &gtk::Label,
    rows: &Rc<RefCell<Vec<Entry>>>,
    release: &Path,
    mode: Browse,
    query: &str,
    item_type: Option<&str>,
    order: ItemOrder,
) {
    list.unselect_all();
    while let Some(child) = list.first_child() {
        list.remove(&child);
    }
    rows.borrow_mut().clear();
    let result = match mode {
        Browse::Items(scope) => {
            catalog::codex_search_items(release, scope, query, item_type, order)
        }
        Browse::Records(module) => catalog::search(release, module, query),
    };
    match result {
        Ok(found) => {
            for e in &found {
                let row = gtk::Box::new(gtk::Orientation::Horizontal, 8);
                row.set_margin_top(6);
                row.set_margin_bottom(6);
                row.set_margin_start(8);
                row.set_margin_end(8);
                if let Some(pic) = art(e, 32) {
                    row.append(&pic);
                }
                let b = vertical(3);
                b.append(&label(&e.name));
                let c = label(&e.category);
                c.add_css_class("dim-label");
                b.append(&c);
                b.set_valign(gtk::Align::Center);
                row.append(&b);
                list.append(&row);
            }
            status.set_text(&format!(
                "{} shown{}",
                found.len(),
                if found.len() == catalog::CODEX_ITEM_LIMIT {
                    " · refine search or item type for more"
                } else {
                    ""
                }
            ));
            *rows.borrow_mut() = found;
            if let Some(first) = list.row_at_index(0) {
                list.select_row(Some(&first));
            }
        }
        Err(e) => status.set_text(&format!("Could not read the catalog: {e}")),
    }
}

fn codex_detail(e: &Entry, release: &Path) -> String {
    let mut out = format!("{}\n{}\n\n", e.name, e.category);
    let Ok(v) = serde_json::from_str::<serde_json::Value>(&e.detail) else {
        return out + "No readable catalog detail.";
    };
    for key in ["requirements", "properties"] {
        if let Some(fields) = v[key].as_object() {
            let lines = fields
                .iter()
                .filter(|(k, x)| x.as_i64() != Some(0) && !k.starts_with("stack_size"))
                .filter_map(|(k, x)| crate::armory::item_property(k, x, key == "properties"))
                .map(|(k, x)| format!("{k}: {x}"))
                .collect::<Vec<_>>();
            if !lines.is_empty() {
                out += &format!("{}\n{}\n\n", friendly(key), lines.join("\n"));
            }
        }
    }
    for key in ["implicits", "grants"] {
        if let Some(list) = v[key].as_array() {
            let lines = list
                .iter()
                .filter_map(|v| v.as_str())
                .map(|line| {
                    if key == "grants" {
                        if let Ok(Some(record)) = catalog::exact(release, Module::Skills, line) {
                            return record.name;
                        }
                    }
                    clean_game_text(line)
                })
                .collect::<Vec<_>>();
            if !lines.is_empty() {
                out += &format!("{}\n{}\n\n", friendly(key), lines.join("\n"));
            }
        }
    }
    if let Some(stats) = v["stats"].as_array() {
        let lines = stats
            .iter()
            .filter_map(|s| {
                let (id, lo, hi) = (s["id"].as_str()?, s["min"].as_i64()?, s["max"].as_i64()?);
                Some(if lo == hi {
                    format!("{id}: {lo}")
                } else {
                    format!("{id}: {lo}–{hi}")
                })
            })
            .collect::<Vec<_>>();
        if !lines.is_empty() {
            out += &format!("Native stat ranges\n{}\n\n", lines.join("\n"));
        }
    }
    for key in ["text", "description", "flavour_text", "flavor_text"] {
        if let Some(x) = v[key].as_str().filter(|x| !x.is_empty()) {
            out += &format!("{x}\n\n");
        }
    }
    if let Some(cats) = v["augment"]["categories"].as_object() {
        for (k, a) in cats {
            let lines = a["stat_text"]
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(|x| x.as_str())
                .collect::<Vec<_>>();
            out += &format!("{k}\n{}\n\n", lines.join("\n"));
        }
    }
    if let Some(tags) = v["tags"].as_array() {
        let tags = tags
            .iter()
            .filter_map(|x| x.as_str())
            .map(friendly)
            .collect::<Vec<_>>();
        if !tags.is_empty() {
            out += &format!("Tags\n{}\n\n", tags.join(" · "));
        }
    }
    out += &format!("Game ID: {}", e.id);
    clean_game_text(&out)
}
pub(super) fn page(release: &Path) -> gtk::Box {
    let b = content();
    b.append(&heading("Codex"));
    let picker = gtk::DropDown::from_strings(&MODES.map(|m| m.0));
    picker.set_widget_name("codex-scope");
    picker.update_property(&[gtk::accessible::Property::Label("Catalog scope")]);
    let type_picker = gtk::DropDown::from_strings(&["All item types"]);
    type_picker.set_widget_name("codex-item-type");
    type_picker.update_property(&[gtk::accessible::Property::Label("Item type")]);
    let ordering = gtk::DropDown::from_strings(&["Sort by name", "Sort by item type"]);
    ordering.set_widget_name("codex-sort");
    ordering.update_property(&[gtk::accessible::Property::Label("Item sort order")]);
    let entry = gtk::SearchEntry::builder()
        .placeholder_text("Search name or game ID")
        .hexpand(true)
        .build();
    entry.set_widget_name("codex-query");
    let controls = crate::skill_layout::Rows::wrap(false);
    controls.add(&picker);
    controls.add(&type_picker);
    controls.add(&ordering);
    b.append(&controls);
    b.append(&entry);
    let status = label("");
    status.add_css_class("dim-label");
    b.append(&status);
    let list = gtk::ListBox::new();
    list.set_widget_name("codex-results");
    list.add_css_class("boxed-list");
    let info = gtk::TextView::builder()
        .editable(false)
        .wrap_mode(gtk::WrapMode::WordChar)
        .top_margin(12)
        .bottom_margin(10)
        .left_margin(12)
        .right_margin(12)
        .build();
    info.set_widget_name("codex-readable-record");
    let raw_info = gtk::TextView::builder()
        .editable(false)
        .monospace(true)
        .wrap_mode(gtk::WrapMode::WordChar)
        .build();
    let raw = gtk::Expander::new(Some("Raw catalog record"));
    let raw_scroll = scrolled(&raw_info);
    raw_scroll.set_min_content_height(120);
    raw.set_child(Some(&raw_scroll));
    let detail = vertical(6);
    let presentation = gtk::Box::new(gtk::Orientation::Horizontal, 10);
    presentation.set_vexpand(true);
    let artwork = vertical(2);
    artwork.set_widget_name("codex-detail-art");
    artwork.set_valign(gtk::Align::Start);
    let metadata = scrolled(&info);
    metadata.set_hexpand(true);
    metadata.set_vexpand(true);
    presentation.append(&artwork);
    presentation.append(&metadata);
    detail.append(&presentation);
    detail.append(&raw);
    let split = gtk::Paned::builder()
        .orientation(gtk::Orientation::Horizontal)
        .wide_handle(true)
        .vexpand(true)
        .build();
    split.set_start_child(Some(&scrolled(&list)));
    split.set_end_child(Some(&detail));
    split.set_position(390);
    b.append(&split);
    let rows = Rc::new(RefCell::new(Vec::<Entry>::new()));
    {
        let rows = rows.clone();
        let reply_release = release.to_owned();
        list.connect_row_selected(move |_, row| {
            let r = rows.borrow();
            let selected = row.and_then(|selected| r.get(selected.index() as usize));
            while let Some(w) = artwork.first_child() {
                artwork.remove(&w);
            }
            if let Some(e) = selected {
                let paint = art(e, 150);
                artwork.set_visible(paint.is_some());
                if let Some(p) = paint {
                    artwork.append(&p);
                }
            } else {
                artwork.set_visible(false);
            }
            info.buffer().set_text(
                &selected
                    .map(|e| codex_detail(e, &reply_release))
                    .unwrap_or_else(|| "Select a record to see details.".into()),
            );
            raw.set_expanded(false);
            raw_info.buffer().set_text(
                &selected
                    .and_then(|e| serde_json::from_str::<serde_json::Value>(&e.detail).ok())
                    .and_then(|v| serde_json::to_string_pretty(&v).ok())
                    .unwrap_or_default(),
            );
        });
    }
    let busy = Rc::new(Cell::new(false));
    let refresh = {
        let (p, t, s, q) = (
            picker.downgrade(),
            type_picker.downgrade(),
            ordering.downgrade(),
            entry.downgrade(),
        );
        let release = release.to_owned();
        let busy = busy.clone();
        Rc::new(move || {
            if busy.get() {
                return;
            }
            let (Some(p), Some(t), Some(s), Some(q)) =
                (p.upgrade(), t.upgrade(), s.upgrade(), q.upgrade())
            else {
                return;
            };
            let selected = (t.selected() > 0)
                .then(|| t.selected_item()?.downcast::<gtk::StringObject>().ok())
                .flatten()
                .map(|s| s.string());
            populate(
                &list,
                &status,
                &rows,
                &release,
                mode(p.selected()),
                &q.text(),
                selected.as_deref(),
                if s.selected() == 1 {
                    ItemOrder::Type
                } else {
                    ItemOrder::Name
                },
            );
        })
    };
    let refresh_types = {
        let (t, o) = (type_picker.downgrade(), ordering.downgrade());
        let release = release.to_owned();
        Rc::new(move |scope: &gtk::DropDown| {
            let (Some(t), Some(o)) = (t.upgrade(), o.upgrade()) else {
                return;
            };
            busy.set(true);
            let mode = mode(scope.selected());
            let item_mode = matches!(mode, Browse::Items(_));
            t.set_visible(item_mode);
            o.set_visible(item_mode);
            let old = t
                .selected_item()
                .and_downcast::<gtk::StringObject>()
                .map(|s| s.string());
            let new = match mode {
                Browse::Items(scope) => {
                    catalog::codex_item_types(&release, scope).unwrap_or_default()
                }
                Browse::Records(_) => vec![],
            };
            let labels: Vec<_> = std::iter::once("All item types")
                .chain(new.iter().map(String::as_str))
                .collect();
            let selected = labels
                .iter()
                .position(|label| Some(*label) == old.as_deref())
                .unwrap_or_default();
            t.set_model(Some(&gtk::StringList::new(&labels)));
            t.set_selected(selected as u32);
            busy.set(false);
        })
    };
    entry.set_text("Bone Wand");
    refresh_types(&picker);
    refresh();
    {
        let refresh = refresh.clone();
        entry.connect_search_changed(move |_| refresh());
    }
    {
        let refresh = refresh.clone();
        type_picker.connect_selected_notify(move |_| refresh());
    }
    {
        let refresh = refresh.clone();
        ordering.connect_selected_notify(move |_| refresh());
    }
    picker.connect_selected_notify(move |p| {
        refresh_types(p);
        refresh();
    });
    b
}
