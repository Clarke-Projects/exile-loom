use crate::{catalog_art, clean_game_text, content, friendly, heading, label, scrolled, vertical};
use catalog::{Entry, ItemOrder, ItemScope, Module};
use gtk::prelude::*;
use gtk4 as gtk;
use std::cell::{Cell, RefCell};
use std::path::Path;
use std::rc::Rc;

#[derive(Clone, Copy, PartialEq, Eq)]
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

fn art(
    release: &Path,
    mode: Browse,
    e: &Entry,
    size: i32,
) -> Option<(gtk::Widget, Option<&'static str>)> {
    let module = match mode {
        Browse::Items(_) if e.id.starts_with("unique:") => Module::Uniques,
        Browse::Items(_) => Module::Bases,
        Browse::Records(module) => module,
    };
    let v = serde_json::from_str::<serde_json::Value>(&e.detail).ok()?;
    catalog_art::codex_picture(release, module, &e.id, v["art"].as_str(), &e.name, size)
}

struct Search<'a> {
    mode: Browse,
    query: &'a str,
    item_type: Option<&'a str>,
    order: ItemOrder,
}

fn populate(
    list: &gtk::ListBox,
    status: &gtk::Label,
    rows: &Rc<RefCell<Vec<Entry>>>,
    release: &Path,
    search: Search<'_>,
) {
    let Search {
        mode,
        query,
        item_type,
        order,
    } = search;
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
                if let Some((pic, _)) = art(release, mode, e, 32) {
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

/// Render the single verified current variant, or an unbranched pinned
/// template. Never merge historical, alternate or versioned modifiers.
fn append_unique_detail(out: &mut String, id: &str, v: &serde_json::Value) {
    let append_section = |out: &mut String, heading: &str, lines: &[&str]| {
        if !lines.is_empty() {
            out.push_str(&format!("{heading}\n{}\n\n", lines.join("\n")));
        }
    };
    let current = &v["currentTemplate"];
    let mut implicit = Vec::new();
    let mut explicit = Vec::new();
    let mut meta = Vec::new();
    let mut level = None;
    let (base, source) = if let Some(base) = current["base"].as_str() {
        let template_lines = |key| {
            current[key]
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(|line| line.as_str())
                .collect::<Vec<_>>()
        };
        implicit = template_lines("implicit");
        explicit = template_lines("explicit");
        level = current["level"].as_u64();
        (base, current["source"].as_str())
    } else {
        let Some(templates) = v["templates"].as_array() else {
            return;
        };
        let [template] = templates.as_slice() else {
            out.push_str(if templates.is_empty() {
                "No modifier template is available in the pinned catalog.\n\n"
            } else {
                "Current modifiers are not resolved across the pinned templates. See Raw catalog record for source variants.\n\n"
            });
            return;
        };
        let Some(base) = template["base"].as_str().filter(|s| is_plain_base(s)) else {
            out.push_str("Current base and modifiers are not resolved. See Raw catalog record for source variants.\n\n");
            return;
        };
        let Some(lines) = template["lines"].as_array() else {
            return;
        };
        let mut implicit_count = None;
        for line in lines {
            let Some(mut line) = line.as_str() else {
                return;
            };
            if line.is_empty() {
                continue;
            }
            if [
                "Variant:",
                "Selected Variant:",
                "Has Alt Variant",
                "Selected Alt Variant",
                "Version:",
                "Allow Duplicate Variants:",
            ]
            .iter()
            .any(|prefix| line.starts_with(prefix))
            {
                out.push_str("Current modifiers are not resolved across the pinned variants. See Raw catalog record for source variants.\n\n");
                return;
            }
            if let Some(n) = line.strip_prefix("Implicits: ") {
                if implicit_count.is_some() || !implicit.is_empty() || !explicit.is_empty() {
                    out.push_str("The source implicit and explicit modifiers cannot be separated safely.\n\n");
                    return;
                }
                let Ok(n) = n.parse::<usize>() else { return };
                implicit_count = Some(n);
                continue;
            }
            if let Some(n) = line.strip_prefix("Requires Level ") {
                level = n.parse().ok();
                continue;
            }
            if [
                "League:",
                "Source:",
                "Sockets:",
                "Quality:",
                "Limited to:",
                "Radius:",
            ]
            .iter()
            .any(|prefix| line.starts_with(prefix))
            {
                meta.push(line);
                continue;
            }
            // Tags and unscalable flags describe the following effect; version
            // and variant directives decide whether it exists and must not be stripped.
            while let Some((tag, rest)) = line.strip_prefix('{').and_then(|s| s.split_once('}')) {
                if tag.starts_with("tags:") || tag == "unscalable" {
                    line = rest;
                } else {
                    out.push_str("Current modifiers are not resolved across the pinned variants. See Raw catalog record for source variants.\n\n");
                    return;
                }
            }
            if implicit.len() < implicit_count.unwrap_or(0) {
                implicit.push(line);
            } else {
                explicit.push(line);
            }
        }
        if implicit.len() != implicit_count.unwrap_or(0) {
            out.push_str(
                "The source implicit and explicit modifiers cannot be separated safely.\n\n",
            );
            return;
        }
        (base, template["source"].as_str())
    };
    let poe2db = source.is_some_and(|url| url.starts_with("https://poe2db.tw/"));
    out.push_str(if poe2db {
        "Item modifiers · Poe2DB reference\n"
    } else if current["base"].is_string() {
        "Verified current variant\n"
    } else {
        "Path of Building template\n"
    });
    out.push_str(&format!("Base type: {base}\n"));
    if let Some(level) = level {
        out.push_str(&format!("Requires Level {level}\n"));
    }
    out.push('\n');
    append_section(out, "Implicit modifiers", &implicit);
    if poe2db
        && id == "unique:448"
        && explicit
            .iter()
            .filter(|line| **line == "Legacy of Mage's Legacy")
            .count()
            == 4
    {
        explicit.retain(|line| *line != "Legacy of Mage's Legacy");
        explicit.insert(0, "4 Mage’s Legacy modifiers · exact Legacies vary");
    }
    append_section(out, "Explicit modifiers", &explicit);
    append_section(out, "Template information", &meta);
    // Distinguish the values actually in this catalog from notes that
    // have not been mapped into it.
    if id == "unique:106" {
        out.push_str("Official 1.0.0c note · drop behavior\nGGG fixed Thunderstep not dropping; exact drop conditions are not specified.\n");
        out.push_str("https://pathofexile2.com/en/community/post/12865\n\n");
    } else if id == "unique:74" && explicit.contains(&"Critical Hits Poison the enemy") {
        out.push_str("Official 1.0.0c note · not applied to this catalog\nAmbushing Hits inflict Poison\nhttps://pathofexile2.com/en/community/post/12865\n\n");
    } else if id == "unique:140"
        && explicit
            .iter()
            .any(|line| line.contains("4 Life for every 0.5 Life Recovery"))
    {
        out.push_str("Official 1.0.0c update\nThe revised recovery effect also applies to existing items.\nhttps://pathofexile2.com/en/community/post/12865\n\n");
    }

    if implicit.is_empty() && explicit.is_empty() {
        out.push_str("No modifiers were provided by the pinned template.\n\n");
    }
    if let Some(source) = source {
        let caption = if poe2db {
            "Poe2DB source"
        } else if source.starts_with("https://github.com/PathOfBuildingCommunity/") {
            "Path of Building source"
        } else {
            "Catalog template source"
        };
        out.push_str(&format!("{caption}\n{source}\n\n"));
    }
}

fn is_plain_base(base: &str) -> bool {
    !base.is_empty() && !base.starts_with('{') && !base.contains(':')
}

pub(super) fn codex_detail(e: &Entry, release: &Path) -> String {
    let mut out = format!("{}\n{}\n\n", e.name, e.category);
    let Ok(v) = serde_json::from_str::<serde_json::Value>(&e.detail) else {
        return out + "No readable catalog detail.";
    };
    if e.id.starts_with("unique:") {
        append_unique_detail(&mut out, &e.id, &v);
    } else if v["properties"].is_object() && v["state"].is_string() {
        if let Some(level) = v["dropLevel"].as_u64().filter(|level| *level > 0) {
            out.push_str(&format!("Drop level: {level}\n"));
        }
        if let Some(size) = v["size"].as_array()
            && let [width, height] = size.as_slice()
            && let Some((width, height)) = width.as_u64().zip(height.as_u64())
        {
            out.push_str(&format!("Inventory size: {width} × {height}\n"));
        }
        out.push('\n');
    }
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
                    if key == "grants"
                        && let Ok(Some(record)) = catalog::exact(release, Module::Skills, line)
                    {
                        return record.name;
                    }
                    if key == "implicits" {
                        let id = format!("mod:{line}");
                        for module in [Module::Specials, Module::Prefixes, Module::Suffixes] {
                            if let Ok(Some(record)) = catalog::exact(release, module, &id)
                                && let Ok(detail) =
                                    serde_json::from_str::<serde_json::Value>(&record.detail)
                                && let Some(text) = detail["text"]
                                    .as_str()
                                    .filter(|text| !text.trim().is_empty())
                            {
                                return clean_game_text(text);
                            }
                        }
                        return format!("Description unavailable ({line})");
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
    let skill_patch = builds::drafts::patched_skill::lines(&e.id, &v);
    if !skill_patch.is_empty() {
        out += &format!("Applied skill details\n{}\n\n", skill_patch.join("\n"));
    }
    out += &format!("Game ID: {}", e.id);
    clean_game_text(&out)
}
/// Jump to the exact pinned database ID, never a same-name replica.
pub(crate) fn open_item_from_widget(from: &gtk::Widget, id: &str) {
    fn find(node: &gtk::Widget, name: &str) -> Option<gtk::Widget> {
        if node.widget_name() == name {
            return Some(node.clone());
        }
        let mut next = node.first_child();
        while let Some(w) = next {
            if let Some(found) = find(&w, name) {
                return Some(found);
            }
            next = w.next_sibling();
        }
        None
    }
    let mut node = from.parent();
    while let Some(parent) = node {
        if let Some(stack) = parent.downcast_ref::<gtk::Stack>()
            && let Some(page) = stack.child_by_name("codex")
        {
            stack.set_visible_child_name("codex");
            if let Some(book) = page
                .clone()
                .downcast::<gtk::Notebook>()
                .ok()
                .or_else(|| page.first_child().and_downcast::<gtk::Notebook>())
            {
                book.set_current_page(Some(0));
            }
            if let Some(p) = find(&page, "codex-scope").and_downcast::<gtk::DropDown>() {
                p.set_selected(if id.starts_with("unique:") { 2 } else { 1 });
            }
            if let Some(p) = find(&page, "codex-item-type").and_downcast::<gtk::DropDown>() {
                p.set_selected(0);
            }
            if let Some(q) = find(&page, "codex-query").and_downcast::<gtk::SearchEntry>() {
                q.set_text(id);
                q.emit_by_name::<()>("activate", &[]);
            }
            return;
        }
        node = parent.parent();
    }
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
    status.set_widget_name("codex-search-status");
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
        let art_scope = picker.downgrade();
        list.connect_row_selected(move |_, row| {
            let r = rows.borrow();
            let selected = row.and_then(|selected| r.get(selected.index() as usize));
            while let Some(w) = artwork.first_child() {
                artwork.remove(&w);
            }
            if let Some(e) = selected {
                let paint = art_scope
                    .upgrade()
                    .and_then(|p| art(&reply_release, mode(p.selected()), e, 150));
                artwork.set_visible(paint.is_some());
                if let Some((p, source)) = paint {
                    artwork.append(&p);
                    if let Some(source) = source {
                        artwork.append(&gtk::LinkButton::with_label(source, "Patch art source"));
                    }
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
        let last_request = RefCell::new(None);
        Rc::new(move |explicit: bool| {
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
            let order = if s.selected() == 1 {
                ItemOrder::Type
            } else {
                ItemOrder::Name
            };
            let request = (mode(p.selected()), q.text(), selected, order);
            // GTK can deliver the delayed search signal after Enter or a filter
            // has already applied this exact request. Keep its result/selection.
            // Enter is an explicit retry, including when the catalog was offline.
            if !explicit && last_request.borrow().as_ref() == Some(&request) {
                return;
            }
            populate(
                &list,
                &status,
                &rows,
                &release,
                Search {
                    mode: request.0,
                    query: &request.1,
                    item_type: request.2.as_deref(),
                    order: request.3,
                },
            );
            last_request.replace(Some(request));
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
    refresh(false);
    {
        let refresh = refresh.clone();
        let pending_clear = Rc::new(Cell::new(false));
        entry.connect_search_changed(move |entry| {
            if !entry.text().is_empty() {
                refresh(false);
                return;
            }
            // SearchEntry emits empty synchronously while replacing text.
            // Wait one main-loop turn so that intermediate value cannot
            // rebuild the entire list. A deliberate clear still browses all.
            if pending_clear.replace(true) {
                return;
            }
            let entry = entry.downgrade();
            let pending = pending_clear.clone();
            let refresh = refresh.clone();
            gtk::glib::idle_add_local_once(move || {
                pending.set(false);
                if entry.upgrade().is_some_and(|entry| entry.text().is_empty()) {
                    refresh(false);
                }
            });
        });
    }
    {
        let refresh = refresh.clone();
        entry.connect_activate(move |_| refresh(true));
    }
    {
        let refresh = refresh.clone();
        type_picker.connect_selected_notify(move |_| refresh(false));
    }
    {
        let refresh = refresh.clone();
        ordering.connect_selected_notify(move |_| refresh(false));
    }
    picker.connect_selected_notify(move |p| {
        refresh_types(p);
        refresh(false);
    });
    b
}

#[cfg(test)]
mod tests {
    use super::*;
    fn named(root: &gtk::Widget, name: &str) -> Option<gtk::Widget> {
        if root.widget_name() == name {
            return Some(root.clone());
        }
        let mut next = root.first_child();
        while let Some(node) = next {
            if let Some(found) = named(&node, name) {
                return Some(found);
            }
            next = node.next_sibling();
        }
        None
    }

    fn settle_for(milliseconds: u32) {
        let until =
            std::time::Instant::now() + std::time::Duration::from_millis(milliseconds.into());
        let main = gtk::glib::MainContext::default();
        while std::time::Instant::now() < until {
            for _ in 0..8 {
                if !main.iteration(false) {
                    break;
                }
            }
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
    }

    #[test]
    #[ignore = "requires an isolated native GTK display and pinned catalog"]
    fn native_codex_replacement_refreshes_once_and_deliberate_clear_still_browses_all() {
        gtk::init().unwrap();
        let root = catalog::default_release();
        let view = page(&root);
        let win = gtk::Window::builder()
            .child(&view)
            .default_width(1230)
            .default_height(800)
            .build();
        crate::build_view::install_theme(&win);
        win.present();
        let find = |name| named(view.upcast_ref(), name).unwrap();
        let query = find("codex-query").downcast::<gtk::SearchEntry>().unwrap();
        let list = find("codex-results").downcast::<gtk::ListBox>().unwrap();
        let detail = find("codex-readable-record")
            .downcast::<gtk::TextView>()
            .unwrap();
        let list_items = list.observe_children();
        let counts = Rc::new(Cell::new((0, 0)));
        list_items.connect_items_changed({
            let counts = counts.clone();
            move |_, _, removed, added| {
                let (r, a) = counts.get();
                counts.set((r + removed, a + added));
            }
        });
        let delay = query.search_delay() + 120;
        settle_for(delay);
        for text in ["a", "sangu", "Bone Wand", ""] {
            counts.set((0, 0));
            let before = list_items.n_items();
            let source =
                catalog::codex_search_items(&root, ItemScope::All, text, None, ItemOrder::Name)
                    .unwrap();
            query.set_text(text);
            assert_eq!(
                counts.get(),
                (0, 0),
                "transient empty must not update the current list"
            );
            assert_eq!(list_items.n_items(), before);
            settle_for(delay);
            assert_eq!(
                counts.get(),
                (before, source.len() as u32),
                "one exact rebuild for {text:?}"
            );
            let record = detail.buffer();
            assert!(
                record
                    .text(&record.start_iter(), &record.end_iter(), true)
                    .starts_with(&source[0].name)
            );
            if text == "sangu" {
                assert!(source.len() > 1);
                let row = list.row_at_index(1).unwrap();
                list.select_row(Some(&row));
                counts.set((0, 0));
                query.emit_by_name::<()>("search-changed", &[]);
                settle_for(delay);
                assert_eq!(
                    counts.get(),
                    (0, 0),
                    "identical automatic signal preserves selection"
                );
                assert_eq!(list.selected_row().as_ref(), Some(&row));
            }
            if text.is_empty() {
                assert_eq!(list_items.n_items(), catalog::CODEX_ITEM_LIMIT as u32);
            }
        }
        counts.set((0, 0));
        query.set_text("Bone Wand");
        query.emit_by_name::<()>("activate", &[]);
        settle_for(delay);
        assert_eq!(counts.get(), (catalog::CODEX_ITEM_LIMIT as u32, 1));
        assert!(find("codex-detail-art").is_visible());
        win.close();
    }

    #[cfg(unix)]
    #[test]
    #[ignore = "requires an isolated native GTK display and pinned catalog"]
    fn native_codex_explicit_retry_preserves_error_and_restores_exact_item() {
        gtk::init().unwrap();
        let source = catalog::default_release();
        let fixture =
            std::env::temp_dir().join(format!("exile-codex-source-retry-{}", std::process::id()));
        std::fs::create_dir(&fixture).unwrap();
        let view = page(&fixture);
        let win = gtk::Window::builder()
            .child(&view)
            .default_width(1100)
            .default_height(800)
            .build();
        crate::build_view::install_theme(&win);
        win.present();
        let find = |name| named(view.upcast_ref(), name).unwrap();
        let status = find("codex-search-status")
            .downcast::<gtk::Label>()
            .unwrap();
        let query = find("codex-query").downcast::<gtk::SearchEntry>().unwrap();
        let list = find("codex-results").downcast::<gtk::ListBox>().unwrap();
        assert!(status.text().starts_with("Could not read the catalog:"));
        assert!(list.first_child().is_none());
        for module in [Module::Bases, Module::Uniques] {
            std::os::unix::fs::symlink(source.join(module.file()), fixture.join(module.file()))
                .unwrap();
        }
        query.emit_by_name::<()>("search-changed", &[]);
        assert!(status.text().starts_with("Could not read the catalog:"));
        query.emit_by_name::<()>("activate", &[]);
        assert_eq!(status.text(), "1 shown");
        let detail = find("codex-readable-record")
            .downcast::<gtk::TextView>()
            .unwrap()
            .buffer();
        assert!(
            detail
                .text(&detail.start_iter(), &detail.end_iter(), true)
                .starts_with("Bone Wand")
        );
        assert!(find("codex-detail-art").is_visible());
        win.close();
        std::fs::remove_dir_all(fixture).unwrap();
    }

    #[test]
    fn patch_notes_do_not_override_inactive_catalog_values() {
        let root = catalog::default_release();
        for (id, present, absent) in [
            (
                "unique:140",
                "4 Life for every 0.2 Life Recovery",
                "4 Life for every 0.5 Life Recovery",
            ),
            ("unique:74", "not applied to this catalog", ""),
            (
                "unique:106",
                "fixed Thunderstep not dropping",
                "No longer obtainable",
            ),
        ] {
            let item = catalog::exact(&root, Module::Uniques, id).unwrap().unwrap();
            let shown = codex_detail(&item, &root);
            assert!(shown.contains(present), "{shown}");
            assert!(absent.is_empty() || !shown.contains(absent), "{shown}");
        }
    }

    #[test]
    fn approved_active_skill_quality_is_a_range_not_an_assumed_stat() {
        let root = catalog::default_release();
        let id = "Metadata/Items/Gem/SkillGemExplosiveShot";
        let mut row = catalog::exact(&root, Module::Skills, id).unwrap().unwrap();
        assert!(!codex_detail(&row, &root).contains("Quality bonus"));
        let mut detail: serde_json::Value = serde_json::from_str(&row.detail).unwrap();
        detail["patchSkill"] = serde_json::json!({"quality": {
            "effect": "ExplosiveShotPlayer",
            "before": "0–30% more Ignite Magnitude",
            "after": "0–20% more Reload Speed"
        }});
        row.detail = detail.to_string();
        let shown = codex_detail(&row, &root);
        assert!(shown.contains("Quality bonus (official 1.0.0c range)"));
        assert!(shown.contains("0–20% more Reload Speed"));
        assert!(shown.contains("No quality value is assumed or calculated"));
        assert!(!shown.contains("0–30% more Ignite Magnitude"));
    }

    #[test]
    fn external_unique_template_keeps_its_own_source_label() {
        let detail = serde_json::json!({"currentTemplate": {
            "base":"Loaded Belt", "implicit":["Has (1-3) Charm Slots"], "explicit":["Test modifier"],
            "source":"https://poe2db.tw/us/Test_Belt"
        }});
        let mut shown = String::new();
        append_unique_detail(&mut shown, "fixture", &detail);
        assert!(shown.contains("Poe2DB reference"));
        assert!(shown.contains("Poe2DB source\nhttps://poe2db.tw/us/Test_Belt"));
        assert!(!shown.contains("Path of Building") && !shown.contains("Verified current variant"));
    }
}
