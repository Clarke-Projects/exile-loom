mod armory;
mod build_home;
mod build_view;
mod campaign_view;
mod catalog_art;
mod chrome;
mod class_layout_view;
mod crafting_view;
mod data_audit_view;
mod equipment;
mod evidence_view;
mod filter_controls;
mod filter_view;
mod gear_diff;
mod gear_roll_editor;
mod import_reference;
mod jewel_view;
mod mcp_clients;
mod mcp_service;
mod minions_view;
mod navigation;
mod options_view;
mod overview_layout;
mod passive_view;
mod patch_discovery_view;
mod patch_view;
mod planned_skill_editor;
mod reading_view;
mod skill_browser;
mod skill_layout;
mod weapon_view;
mod workspace_view;
use catalog::{Entry, Module};
use gtk::prelude::*;
use gtk4 as gtk;
use std::cell::{Cell, RefCell};
use std::path::{Path, PathBuf};
use std::rc::Rc;

fn label(text: &str) -> gtk::Label {
    let l = gtk::Label::new(Some(text));
    l.set_xalign(0.0);
    l.set_wrap(true);
    l
}
fn heading(text: &str) -> gtk::Label {
    let l = label(text);
    l.add_css_class("title-1");
    l
}
fn vertical(spacing: i32) -> gtk::Box {
    gtk::Box::new(gtk::Orientation::Vertical, spacing)
}
fn content() -> gtk::Box {
    let b = vertical(12);
    b.set_margin_top(18);
    b.set_margin_bottom(18);
    b.set_margin_start(22);
    b.set_margin_end(22);
    b
}
fn scrolled(w: &impl IsA<gtk::Widget>) -> gtk::ScrolledWindow {
    gtk::ScrolledWindow::builder()
        .child(w)
        .hexpand(true)
        .vexpand(true)
        .build()
}
fn clear(list: &gtk::ListBox) {
    while let Some(child) = list.first_child() {
        list.remove(&child);
    }
}
fn populate(
    list: &gtk::ListBox,
    status: &gtk::Label,
    rows: &Rc<RefCell<Vec<Entry>>>,
    release: &Path,
    module: Module,
    q: &str,
) {
    clear(list);
    rows.borrow_mut().clear();
    match catalog::search(release, module, q) {
        Ok(found) => {
            for e in &found {
                let b = vertical(3);
                b.set_margin_top(6);
                b.set_margin_bottom(6);
                b.set_margin_start(8);
                b.set_margin_end(8);
                b.append(&label(&e.name));
                let c = label(&e.category);
                c.add_css_class("dim-label");
                b.append(&c);
                list.append(&b);
            }
            status.set_text(&format!(
                "{} shown{}",
                found.len(),
                if found.len() == 180 {
                    " · refine search for more"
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
// Keep player-facing details readable. The raw record remains available on request.
fn clean_game_text(s: &str) -> String {
    let mut out = String::new();
    let mut tail = s;
    while let Some((before, rest)) = tail.split_once('[') {
        out.push_str(before);
        if let Some((tag, after)) = rest.split_once(']') {
            out.push_str(tag.rsplit('|').next().unwrap_or(tag));
            tail = after;
        } else {
            out.push('[');
            out.push_str(rest);
            return out;
        }
    }
    out.push_str(tail);
    out
}
fn friendly(key: &str) -> String {
    let key = key.replace('_', " ");
    let mut chars = key.chars();
    chars
        .next()
        .map(|c| c.to_uppercase().collect::<String>() + chars.as_str())
        .unwrap_or_default()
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
fn codex(release: &Path) -> gtk::Box {
    let release = release.to_owned();
    let b = content();
    b.append(&heading("Codex"));
    let modes = Module::ALL.map(Module::label);
    let picker = gtk::DropDown::from_strings(&modes);
    let entry = gtk::SearchEntry::builder()
        .placeholder_text("Search name or game ID")
        .hexpand(true)
        .build();
    let controls = gtk::Box::new(gtk::Orientation::Horizontal, 8);
    controls.append(&picker);
    controls.append(&entry);
    b.append(&controls);
    let status = label("");
    status.add_css_class("dim-label");
    b.append(&status);
    let list = gtk::ListBox::new();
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
    let art = vertical(2);
    art.set_valign(gtk::Align::Start);
    let metadata = scrolled(&info);
    metadata.set_hexpand(true);
    metadata.set_vexpand(true);
    presentation.append(&art);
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
        let reply_release = release.clone();
        list.connect_row_selected(move |_, row| {
            let r = rows.borrow();
            let selected = row.and_then(|selected| r.get(selected.index() as usize));
            while let Some(w) = art.first_child() {
                art.remove(&w);
            }
            if let Some(e) = selected
                && let Ok(v) = serde_json::from_str::<serde_json::Value>(&e.detail)
                && let Some(path) = v["art"].as_str()
                && let Some(p) = catalog_art::picture_scaled(path, &e.name, 86, 206)
            {
                p.set_halign(gtk::Align::Start);
                art.append(&p);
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
    let refresh = Rc::new(move |which: u32, query: &str| {
        populate(
            &list,
            &status,
            &rows,
            &release,
            Module::ALL
                .get(which as usize)
                .copied()
                .unwrap_or(Module::Bases),
            query,
        )
    });
    entry.set_text("Bone Wand");
    refresh(0, "Bone Wand");
    {
        let refresh = refresh.clone();
        let picker = picker.clone();
        entry.connect_search_changed(move |q| refresh(picker.selected(), &q.text()));
    }
    {
        let refresh = refresh.clone();
        picker.connect_selected_notify(move |p| refresh(p.selected(), &entry.text()));
    }
    b
}
fn passive(
    release: &Path,
    build: &serde_json::Value,
    store: Rc<builds::Store>,
    editable: bool,
) -> gtk::Box {
    let id = build["workspace_id"].as_i64().unwrap_or(0);
    if !editable || id == 0 {
        return passive_view::page(release, build);
    }
    let loaded = store
        .load_route(id)
        .map_err(|e| e.to_string())
        .and_then(|row| match row {
            Some((rev, data)) => Ok((rev, passive_view::RouteState::from_json(&data)?)),
            None => Ok((0, passive_view::RouteState::default())),
        });
    let (version, state) = match loaded {
        Ok(v) => v,
        Err(e) => {
            let b = passive_view::page(release, build);
            b.append(&label(&format!(
                "Saved tree draft could not be opened; not changed. {e}"
            )));
            return b;
        }
    };
    let revision = Cell::new(version);
    let save = Rc::new(move |state: &passive_view::RouteState| {
        let next = store
            .save_route(id, revision.get(), &state.to_json())
            .map_err(|e| e.to_string())?;
        revision.set(next);
        Ok(())
    });
    passive_view::page_editable(
        release,
        build,
        Some(passive_view::PassiveEdit { state, save }),
    )
}

fn tree_and_campaign(
    p: &Path,
    model: &serde_json::Value,
    chosen: builds::Build,
    store: Rc<builds::Store>,
    persistent: bool,
    on: campaign_view::Changed,
    workspace: Option<workspace_view::Controller>,
) -> gtk::Notebook {
    let tabs = gtk::Notebook::new();
    tabs.set_vexpand(true);
    let graph = vertical(0);
    {
        let w = workspace.clone();
        let model = model.clone();
        let store = store.clone();
        let release = p.to_owned();
        let editable = persistent && !chosen.snapshot;
        // Don't construct an interactive graph while the user is still in
        // Builds, Overview or Equipment. On remap, only rebuild if the actual
        // workspace route or weapon scope changed.
        let graph_state = RefCell::new(None::<(serde_json::Value, u8)>);
        graph.connect_map(move |host| {
            if let Some(w) = w.as_ref() {
                let state = w.snapshot();
                if let Some(route) = state.weapon_scope.as_ref() {
                    let cached = (route.clone(), state.weapon_view);
                    if graph_state.borrow().as_ref() == Some(&cached) {
                        return;
                    }
                    if let Ok(g) = w.weapon_graph()
                        && let Ok(routes) =
                            passives::weapon_sets::WeaponRoutes::from_json(route, &g)
                    {
                        let set = if state.weapon_view == 2 {
                            passives::weapon_sets::Set::II
                        } else {
                            passives::weapon_sets::Set::I
                        };
                        let projected = weapon_view::projection(&model, &routes, set);
                        graph_state.replace(Some(cached));
                        replace_page(host, &passive_view::page(&release, &projected));
                    } else {
                        let error = content();
                        error.append(&label(
                            "This workspace’s saved route cannot be opened on the verified graph.",
                        ));
                        replace_page(host, &error);
                    }
                    return;
                }
            }
            if host.first_child().is_none() {
                host.append(&passive(&release, &model, store.clone(), editable));
            }
        });
    }
    tabs.append_page(&graph, Some(&gtk::Label::new(Some("Passive graph"))));
    if let Some(w) = workspace {
        let details = vertical(0);
        {
            let w = w.clone();
            details.connect_map(move |b| {
                if b.first_child().is_none() {
                    b.append(&weapon_view::page(w.clone()));
                }
            });
        }
        tabs.append_page(&details, Some(&gtk::Label::new(Some("Weapon routes"))));
        let class = chosen.class.clone();
        let jewels = vertical(0);
        jewels.connect_map(move |b| {
            if b.first_child().is_none() {
                b.append(&jewel_view::page(w.clone(), &class));
            }
        });
        tabs.append_page(&jewels, Some(&gtk::Label::new(Some("Sapphire jewels"))));
    }
    let saved = model["level"].as_u64().and_then(|n| u16::try_from(n).ok());
    let level = {
        let (s, id, p) = (store.clone(), chosen.id, p.to_owned());
        Rc::new(move || {
            saved.or_else(|| {
                s.load_workspace(id, &p)
                    .ok()
                    .flatten()
                    .and_then(|(_, w)| w.level)
                    .map(u16::from)
            })
        })
    };
    tabs.append_page(
        &campaign_view::page(store, chosen, persistent, level, on),
        Some(&gtk::Label::new(Some("Campaign rewards"))),
    );
    tabs
}
fn craft_page(release: &Path) -> gtk::Box {
    let b = content();
    b.append(&heading("Crafting · Pool inspector"));
    b.append(&label("Inspect every candidate in the catalog before applying item-state rules in the currency workbench. This tab does not calculate odds."));
    let r = gtk::Box::new(gtk::Orientation::Horizontal, 8);
    let input = gtk::SearchEntry::builder()
        .placeholder_text("Find an item base")
        .hexpand(true)
        .build();
    let choices = gtk::DropDown::from_strings(&[]);
    choices.set_hexpand(true);
    let level = gtk::SpinButton::with_range(1.0, 100.0, 1.0);
    level.set_value(84.0);
    r.append(&input);
    r.append(&choices);
    r.append(&label("Item level"));
    r.append(&level);
    b.append(&r);
    let status = label("");
    b.append(&status);
    let lines = gtk::TextView::builder()
        .editable(false)
        .monospace(true)
        .wrap_mode(gtk::WrapMode::WordChar)
        .build();
    b.append(&scrolled(&lines));
    let found = Rc::new(RefCell::new(Vec::<Entry>::new()));
    let refresh = {
        let found = found.clone();
        let status = status.clone();
        let choices = choices.clone();
        let level = level.clone();
        let p = release.to_owned();
        Rc::new(move || {
            let found = found.borrow();
            let Some(base) = found.get(choices.selected() as usize) else {
                status.set_text("No matching base selected.");
                lines.buffer().set_text("");
                return;
            };
            match catalog::pool_candidates(&p, &base.id, level.value_as_int() as u16) {
                Ok(items) => {
                    status.set_text(&format!("{} · {} catalog candidates; item state and currency restrictions are not applied",base.name,items.len()));
                    lines.buffer().set_text(
                        &items
                            .iter()
                            .map(|(id, text, g, il)| {
                                format!("{g:<7}  ilvl {il:>2}  {text}  [{id}]")
                            })
                            .collect::<Vec<_>>()
                            .join("\n"),
                    );
                }
                Err(e) => {
                    status.set_text(&format!("Pool could not be read: {e}"));
                    lines.buffer().set_text("");
                }
            }
        })
    };
    let search = {
        let choices = choices.clone();
        let p = release.to_owned();
        let refresh = refresh.clone();
        Rc::new(move |value: &str| {
            let results = catalog::search(&p, Module::Bases, value).unwrap_or_default();
            let names = results
                .iter()
                .map(|r| format!("{} · {}", r.name, r.category))
                .collect::<Vec<_>>();
            let model = gtk::StringList::new(&names.iter().map(String::as_str).collect::<Vec<_>>());
            *found.borrow_mut() = results;
            choices.set_model(Some(&model));
            if model.n_items() > 0 {
                choices.set_selected(0);
            }
            refresh();
        })
    };
    {
        let refresh = refresh.clone();
        choices.connect_selected_notify(move |_| refresh());
    }
    level.connect_value_changed(move |_| refresh());
    input.set_text("Clasped Sceptre");
    search("Clasped Sceptre");
    input.connect_search_changed(move |e| search(&e.text()));
    b
}
fn smoke(p: &Path) -> catalog::Result<()> {
    catalog::verify(p)?;
    let sceptre = catalog::search(p, Module::Bases, "Clasped Sceptre")?
        .into_iter()
        .find(|x| x.name == "Clasped Sceptre")
        .ok_or("missing Clasped Sceptre")?;
    let low = catalog::pool_candidates(p, &sceptre.id, 38)?;
    let high = catalog::pool_candidates(p, &sceptre.id, 84)?;
    if low.is_empty()
        || high.len() <= low.len()
        || !low.iter().all(|x| x.3 <= 38)
        || catalog::tree(p)?.nodes.len() < 4900
        || !catalog::search(p, Module::Skills, "Entangle")?
            .iter()
            .any(|e| e.name == "Entangle")
        || catalog::search(p, Module::Supports, "Cold Attunement")?.is_empty()
    {
        return Err("native seed entry point did not return expected catalog and tree data".into());
    }
    println!(
        "Verified Clasped Sceptre pool: {} candidates at ilvl 38, {} at ilvl 84",
        low.len(),
        high.len()
    );
    Ok(())
}
fn replace_page(page: &gtk::Box, new: &impl IsA<gtk::Widget>) {
    while let Some(w) = page.first_child() {
        page.remove(&w);
    }
    page.append(new);
}
fn window(
    app: &gtk::Application,
    p: &Path,
    smoke_mode: bool,
    preview_page: Option<&str>,
    gamepad_enabled: bool,
) {
    window_session(app, p, smoke_mode, preview_page, gamepad_enabled, None);
}
fn window_session(
    app: &gtk::Application,
    p: &Path,
    smoke_mode: bool,
    preview_page: Option<&str>,
    gamepad_enabled: bool,
    store_for_test: Option<Rc<builds::Store>>,
) {
    let win = gtk::ApplicationWindow::builder()
        .application(app)
        .title(chrome::WINDOW_TITLE)
        .default_width(1030)
        .default_height(720)
        .build();
    if let Some(path) = std::env::var_os("DEMON_ICON_DIR") {
        gtk::IconTheme::for_display(&gtk::prelude::WidgetExt::display(&win))
            .add_search_path(std::path::PathBuf::from(path));
    }
    win.set_icon_name(Some(chrome::APP_ID));
    build_view::install_theme(&win);
    let header = chrome::header(&win);
    let options = gtk::Button::with_label("Options");
    options.set_widget_name("open-planner-options");
    options.set_tooltip_text(Some("Application settings and local MCP setup"));
    let target = win.downgrade();
    let release = p.to_owned();
    options.connect_clicked(move |_| {
        if let Some(win) = target.upgrade() {
            options_view::show(&win, &release);
        }
    });
    header.pack_start(&options);
    win.set_titlebar(Some(&header));
    let outer = vertical(0);
    let stack = gtk::Stack::builder()
        .vexpand(true)
        .hhomogeneous(false)
        .vhomogeneous(false)
        .build();
    outer.append(&stack);
    match catalog::verify(p) {
        Ok(()) => {
            let (store, persistent, warning) = if let Some(store) = store_for_test {
                (store, true, String::new())
            } else {
                match builds::path()
                    .ok_or_else(|| "XDG build data directory is unavailable".into())
                    .and_then(|path| builds::Store::open(&path))
                {
                    Ok(s) => (Rc::new(s), true, String::new()),
                    Err(e) => (
                        Rc::new(builds::Store::memory().expect("local fallback memory store")),
                        false,
                        format!("Build library opened read-only: {e}"),
                    ),
                }
            };
            let current = store
                .active_build()
                .unwrap_or_else(|_| builds::Build::no_active());
            let overview_slot = vertical(0);
            let minion_slot = vertical(0);
            let diff_slot = vertical(0);
            let capture = Rc::new(
                serde_json::from_str::<serde_json::Value>(include_str!(
                    "../../../assets/preview/in-game-equipment.json"
                ))
                .expect("pinned in-game comparison"),
            );

            let equipment_slot = vertical(0);
            let skills_slot = vertical(0);
            let tree_slot = vertical(0);
            let filter_active = Rc::new(RefCell::new(serde_json::Value::Null));
            let context = label("");
            context.add_css_class("plan-footer");
            context.set_widget_name("active-build-context");
            let release_label = match std::env::var("DEMON_SOURCE_REVISION") {
                Ok(rev)
                    if matches!(rev.len(), 40 | 64)
                        && rev.bytes().all(|c| c.is_ascii_hexdigit()) =>
                {
                    format!("  ·  Release {}", &rev[..8])
                }
                _ => "  ·  Unversioned preview".to_owned(),
            };
            type ChangeBuild = dyn Fn(builds::Build, bool);
            let dispatch = Rc::new(RefCell::new(None::<std::rc::Weak<ChangeBuild>>));
            let change: Rc<ChangeBuild> = {
                let dispatch = dispatch.clone();
                let captured_resume = Rc::new(Cell::new(None::<builds::captured_gems::WeaponSet>));
                let p = p.to_owned();
                let stack = stack.downgrade();
                let store = store.clone();
                let filter_active = filter_active.clone();
                let (ov, eq, sk, tr, diff, minions, context) = (
                    overview_slot.downgrade(),
                    equipment_slot.downgrade(),
                    skills_slot.downgrade(),
                    tree_slot.downgrade(),
                    diff_slot.downgrade(),
                    minion_slot.downgrade(),
                    context.downgrade(),
                );
                Rc::new(move |chosen, open| {
                    let (
                        Some(stack),
                        Some(ov),
                        Some(eq),
                        Some(sk),
                        Some(tr),
                        Some(diff),
                        Some(minions),
                        Some(context),
                    ) = (
                        stack.upgrade(),
                        ov.upgrade(),
                        eq.upgrade(),
                        sk.upgrade(),
                        tr.upgrade(),
                        diff.upgrade(),
                        minions.upgrade(),
                        context.upgrade(),
                    )
                    else {
                        return;
                    };
                    if chosen.id < 0 {
                        *filter_active.borrow_mut() = serde_json::Value::Null;
                        context.set_text(&format!("No active build  ·  Offline{release_label}"));
                        for slot in [&ov, &eq, &sk, &tr, &diff, &minions] {
                            let panel = content();
                            panel.append(&heading("No active build"));
                            panel.append(&label(
                                "Open, create, or import a build from the library.",
                            ));
                            let button = gtk::Button::with_label("Open Builds");
                            let nav = stack.downgrade();
                            button.connect_clicked(move |_| {
                                if let Some(nav) = nav.upgrade() {
                                    nav.set_visible_child_name("builds");
                                }
                            });
                            panel.append(&button);
                            replace_page(slot, &panel);
                        }
                        stack.set_visible_child_name("builds");
                        return;
                    }
                    let model = chosen.model(calc::planned());
                    *filter_active.borrow_mut() = model.clone();
                    context.set_text(&format!(
                        "Active build: {}  ·  {}{}  ·  Offline{release_label}",
                        chosen.name,
                        chosen.class,
                        if chosen.ascendancy.is_empty() {
                            String::new()
                        } else {
                            format!(" / {}", chosen.ascendancy)
                        }
                    ));
                    if chosen.is_reference() {
                        replace_page(&ov, &scrolled(&import_reference::overview(&model)));
                        replace_page(&eq, &import_reference::equipment(&model));
                        replace_page(&sk, &import_reference::skills(&model));
                        replace_page(&tr, &passive(&p, &model, store.clone(), false));
                        for (slot, title, explanation) in [
                            (
                                &diff,
                                "Gear Diff",
                                "Published gear notes don't contain exact rolls. No equipment delta was calculated.",
                            ),
                            (
                                &minions,
                                "Minions",
                                "The guide export doesn't establish effective levels, item rolls, or the active minion roster.",
                            ),
                        ] {
                            let b = content();
                            b.append(&heading(title));
                            b.append(&label(explanation));
                            replace_page(slot, &b);
                        }
                        if open {
                            stack.set_visible_child_name("overview");
                        }
                        return;
                    }
                    if persistent && !chosen.snapshot {
                        let (active, release) = (filter_active.clone(), p.clone());
                        let change = Rc::new(move |w: &builds::drafts::Workspace| {
                            *active.borrow_mut() = workspace_view::target_items(w, &release);
                        });
                        match workspace_view::Controller::open(&chosen, &p, store.clone(), change) {
                            Ok(controller) => {
                                *filter_active.borrow_mut() =
                                    workspace_view::target_items(&controller.snapshot(), &p);
                                let follow = |name: &'static str, title: &str| {
                                    let w = gtk::Button::with_label(title);
                                    let s = stack.downgrade();
                                    w.connect_clicked(move |_| {
                                        if let Some(s) = s.upgrade() {
                                            s.set_visible_child_name(name);
                                        }
                                    });
                                    w
                                };
                                replace_page(
                                    &ov,
                                    &workspace_view::overview(
                                        &chosen,
                                        controller.clone(),
                                        [
                                            follow("equipment", "Equipment"),
                                            follow("skills", "Skill gems"),
                                            follow("tree", "Passive tree"),
                                        ],
                                    ),
                                );
                                replace_page(&eq, &workspace_view::gear(controller.clone()));
                                let skills = gtk::Notebook::new();
                                skills.set_vexpand(true);
                                skills.append_page(
                                    &workspace_view::skills(controller.clone()),
                                    Some(&gtk::Label::new(Some("Skill draft"))),
                                );
                                skills.append_page(
                                    &reading_view::page(store.clone(), chosen.id, persistent),
                                    Some(&gtk::Label::new(Some("Test log"))),
                                );
                                replace_page(&sk, &skills);
                                replace_page(
                                    &diff,
                                    &workspace_view::gear_diff(chosen.clone(), controller.clone()),
                                );
                                replace_page(
                                    &tr,
                                    &tree_and_campaign(
                                        &p,
                                        &model,
                                        chosen.clone(),
                                        store.clone(),
                                        persistent,
                                        Rc::new(|_| {}),
                                        Some(controller),
                                    ),
                                );
                                let panel = content();
                                panel.append(&heading("Minions"));
                                panel.append(&label("This draft has no verified minion combat model. Record actual minion readouts on Skill Gems → Test log; the Demon Magus reference isn't used in its place."));
                                replace_page(&minions, &panel);
                                if open {
                                    stack.set_visible_child_name("overview");
                                }
                                return;
                            }
                            Err(e) => {
                                let panel = content();
                                panel.append(&heading("Could not open this native draft"));
                                panel.append(&label(&e.to_string()));
                                replace_page(&ov, &panel);
                                for slot in [&eq, &sk, &tr, &diff, &minions] {
                                    let x = content();
                                    x.append(&label("This workspace could not be opened safely. Saved data was left unchanged."));
                                    replace_page(slot, &x);
                                }
                                if open {
                                    stack.set_visible_child_name("overview");
                                }
                                return;
                            }
                        }
                    }
                    let recorded = Rc::new(RefCell::new(
                        store
                            .load_campaign(chosen.id)
                            .ok()
                            .flatten()
                            .map(|(_, v)| v),
                    ));
                    let live_model = Rc::new(RefCell::new(model.clone()));
                    let gem_editor = {
                        let (store, dispatch) = (store.clone(), dispatch.clone());
                        let captured_resume = captured_resume.clone();
                        let selected_capture = captured_resume.take();
                        Rc::new(move |source: &builds::Build| {
                            if !persistent || !source.snapshot || source.archived {
                                return None;
                            }
                            let (source, store, dispatch) =
                                (source.clone(), store.clone(), dispatch.clone());
                            let capture = if source.id == 0 {
                                use builds::captured_gems::WeaponSet;
                                let sets =
                                    store.captured_gem_groups(0, WeaponSet::I).and_then(|a| {
                                        store
                                            .captured_gem_groups(0, WeaponSet::II)
                                            .map(|b| Rc::new([a, b]))
                                    });
                                sets.ok().map(|sets| {
                                    let (store, dispatch, resume) =
                                        (store.clone(), dispatch.clone(), captured_resume.clone());
                                    let expected = sets.clone();
                                    skill_browser::CaptureEdit {
                                        sets,
                                        resume: selected_capture,
                                        save: Rc::new(move |set, target, id, level| {
                                            let change = dispatch
                                                .borrow()
                                                .as_ref()
                                                .and_then(std::rc::Weak::upgrade)
                                                .ok_or(
                                                    "Build navigation is no longer available.",
                                                )?;
                                            store
                                                .edit_captured_gem(
                                                    0,
                                                    set,
                                                    &expected[usize::from(set == WeaponSet::II)],
                                                    target,
                                                    id,
                                                    level,
                                                )
                                                .map_err(|e| e.to_string())?;
                                            let source =
                                                store.builtin_plan().map_err(|e| e.to_string())?;
                                            resume.set(Some(set));
                                            change(source, false);
                                            Ok(())
                                        }),
                                    }
                                })
                            } else {
                                None
                            };
                            Some(skill_browser::GemEdit {
                                capture,
                                save: Rc::new(move |target, id, level| {
                                    let change = dispatch
                                        .borrow()
                                        .as_ref()
                                        .and_then(std::rc::Weak::upgrade)
                                        .ok_or("Build navigation is no longer available.")?;
                                    let changed = store
                                        .edit_gem(&source, target, id, level)
                                        .map_err(|e| e.to_string())?;
                                    change(changed, false);
                                    Ok(())
                                }),
                            })
                        })
                    };
                    let gem_action = gem_editor(&chosen);
                    replace_page(
                        &ov,
                        &build_view::overview_campaign(
                            &model,
                            &stack,
                            recorded.borrow().as_ref(),
                            gem_action.clone(),
                        ),
                    );
                    let skill_host = vertical(0);
                    replace_page(&skill_host, &build_view::skills(&model, gem_action.clone()));
                    let progress_host = vertical(0);
                    let progress_catalog = Rc::new(
                        chosen
                            .snapshot
                            .then(|| sockets::read_catalog(&p).ok())
                            .flatten(),
                    );
                    if chosen.snapshot {
                        replace_page(
                            &progress_host,
                            &evidence_view::progression(&model, progress_catalog.as_ref().as_ref()),
                        );
                    }
                    let deck = evidence_view::skill_tabs(
                        &skill_host,
                        &model,
                        chosen.snapshot,
                        &progress_host,
                    );
                    if chosen.snapshot {
                        deck.append_page(
                            &reading_view::page(store.clone(), chosen.id, persistent),
                            Some(&gtk::Label::new(Some("Test log"))),
                        );
                        let edit = if persistent && chosen.id != 0 {
                            let shared = Rc::new(RefCell::new(chosen.clone()));
                            let (o, d, m, view, s, before) = (
                                ov.downgrade(),
                                diff.downgrade(),
                                minions.downgrade(),
                                skill_host.downgrade(),
                                stack.downgrade(),
                                capture.clone(),
                            );
                            let (live, c) = (live_model.clone(), recorded.clone());
                            let progress = progress_host.downgrade();
                            let editor = gem_editor.clone();
                            let updated: Rc<dyn Fn(builds::Build)> = Rc::new(move |changed| {
                                let v = changed.model(calc::planned());
                                let gem_action = editor(&changed);
                                live.replace(v.clone());
                                if let (Some(o), Some(s)) = (o.upgrade(), s.upgrade()) {
                                    replace_page(
                                        &o,
                                        &build_view::overview_campaign(
                                            &v,
                                            &s,
                                            c.borrow().as_ref(),
                                            gem_action.clone(),
                                        ),
                                    );
                                }
                                if let Some(d) = d.upgrade() {
                                    replace_page(
                                        &d,
                                        &gear_diff::page_with_source(
                                            &before,
                                            &v,
                                            Some(calc::planned()),
                                        ),
                                    );
                                }
                                if let Some(m) = m.upgrade() {
                                    replace_page(&m, &minions_view::page(&v));
                                }
                                if let Some(sk) = view.upgrade() {
                                    replace_page(&sk, &build_view::skills(&v, gem_action));
                                }
                                if let Some(host) = progress.upgrade() {
                                    replace_page(
                                        &host,
                                        &evidence_view::progression(
                                            &v,
                                            progress_catalog.as_ref().as_ref(),
                                        ),
                                    );
                                }
                            });
                            let edit_panel = planned_skill_editor::page(
                                store.clone(),
                                shared.clone(),
                                updated.clone(),
                            );
                            deck.append_page(
                                &scrolled(&edit_panel),
                                Some(&gtk::Label::new(Some("Edit Entangle"))),
                            );
                            Some(gear_roll_editor::Edit {
                                store: store.clone(),
                                build: shared,
                                updated,
                            })
                        } else {
                            None
                        };
                        replace_page(
                            &eq,
                            &equipment::page(&p, &model, persistent.then(|| store.clone()), edit),
                        );
                        if chosen.id == 0 {
                            replace_page(&diff, &gear_diff::page(&capture, &model));
                        } else {
                            replace_page(
                                &diff,
                                &gear_diff::page_with_source(
                                    &capture,
                                    &model,
                                    Some(calc::planned()),
                                ),
                            );
                        }
                    } else {
                        let b = content();
                        b.append(&heading("Equipment"));
                        b.append(&label("This workspace has no recorded items."));
                        replace_page(&eq, &b);
                        let empty = content();
                        empty.append(&heading("Gear Diff"));
                        empty.append(&label("Open a planned build with recorded equipment to compare it with the in-game capture."));
                        replace_page(&diff, &empty);
                    }
                    replace_page(&sk, &deck);
                    replace_page(&minions, &minions_view::page(&model));
                    let campaign_change = {
                        let (o, s) = (ov.downgrade(), stack.downgrade());
                        Rc::new(move |ledger: &serde_json::Value| {
                            recorded.replace(Some(ledger.clone()));
                            if let (Some(o), Some(s)) = (o.upgrade(), s.upgrade()) {
                                replace_page(
                                    &o,
                                    &build_view::overview_campaign(
                                        &live_model.borrow(),
                                        &s,
                                        Some(ledger),
                                        gem_action.clone(),
                                    ),
                                );
                            }
                        })
                    };
                    replace_page(
                        &tr,
                        &tree_and_campaign(
                            &p,
                            &model,
                            chosen.clone(),
                            store.clone(),
                            persistent,
                            campaign_change,
                            None,
                        ),
                    );
                    if open {
                        stack.set_visible_child_name("overview");
                    }
                })
            };
            *dispatch.borrow_mut() = Some(Rc::downgrade(&change));
            stack.add_titled(
                &build_home::page(&win, p, store, persistent, &warning, change.clone()),
                Some("builds"),
                "Builds",
            );
            stack.add_titled(&overview_slot, Some("overview"), "Overview");
            stack.add_titled(&equipment_slot, Some("equipment"), "Equipment");
            stack.add_titled(&diff_slot, Some("gear-diff"), "Gear Diff");
            stack.add_titled(&skills_slot, Some("skills"), "Skill Gems");
            stack.add_titled(&minion_slot, Some("minions"), "Minions");
            let codex_tabs = gtk::Notebook::new();
            codex_tabs.set_vexpand(true);
            codex_tabs.append_page(&codex(p), Some(&gtk::Label::new(Some("Game data"))));
            codex_tabs.append_page(
                &scrolled(&patch_view::page(&win)),
                Some(&gtk::Label::new(Some("Patch archive"))),
            );
            codex_tabs.append_page(
                &data_audit_view::page(&win, p),
                Some(&gtk::Label::new(Some("Catalog audit"))),
            );
            codex_tabs.append_page(
                &class_layout_view::page(p),
                Some(&gtk::Label::new(Some("Class layouts"))),
            );
            stack.add_titled(&codex_tabs, Some("codex"), "Codex");
            stack.add_titled(&tree_slot, Some("tree"), "Passive Tree");
            let crafting = gtk::Notebook::new();
            crafting.set_vexpand(true);
            crafting.append_page(
                &crafting_view::page(p),
                Some(&gtk::Label::new(Some("Currency workbench"))),
            );
            crafting.append_page(
                &craft_page(p),
                Some(&gtk::Label::new(Some("Raw affix pool"))),
            );
            stack.add_titled(&crafting, Some("crafting"), "Crafting");
            stack.add_titled(
                &filter_view::page(&win, p, filter_active),
                Some("loot-filters"),
                "Loot Filters",
            );
            outer.append(&context);
            change(current, false);
            stack.set_visible_child_name("builds");
        }
        Err(e) => {
            let b = content();
            b.append(&heading("Verified dataset unavailable"));
            b.append(&label(&format!(
                "{e}\nFrom the Linux app directory run: cargo xtask build-data"
            )));
            stack.add_titled(&b, Some("missing"), "Dataset");
        }
    }
    let nav = navigation::page(&stack);
    outer.prepend(&nav);
    navigation::keyboard(&win, &stack);
    if gamepad_enabled {
        outer.append(&navigation::gamepad(&win, &stack));
    }
    if let Some(page) = preview_page.filter(|p| stack.child_by_name(p).is_some()) {
        stack.set_visible_child_name(page);
    }
    win.set_child(Some(&outer));
    win.present();
    if smoke_mode {
        let step = Rc::new(Cell::new(0));
        gtk::glib::timeout_add_local(std::time::Duration::from_millis(330), move || {
            let pages = [
                "builds",
                "overview",
                "equipment",
                "gear-diff",
                "skills",
                "minions",
                "codex",
                "tree",
                "crafting",
                "loot-filters",
            ];
            let i = step.get();
            if let Some(page) = pages.get(i) {
                assert!(
                    stack.child_by_name(page).is_some(),
                    "missing preview page {page}"
                );
                stack.set_visible_child_name(page);
                assert_eq!(stack.visible_child_name().as_deref(), Some(*page));
                step.set(i + 1);
                gtk::glib::ControlFlow::Continue
            } else {
                println!("Native GTK window rendered and cycled through all ten pages.");
                win.close();
                gtk::glib::ControlFlow::Break
            }
        });
    }
}

fn main() -> std::process::ExitCode {
    // Default to the normal GTK fallback chain without Vulkan. On this Linux
    // desktop the Vulkan loader can discover an injected third-party layer
    // that lacks vkGetInstanceProcAddr. Leave explicit renderer/debug choices
    // alone. This is a process-local setting, never written to desktop config.
    if std::env::var_os("GSK_RENDERER").is_none() && std::env::var_os("GDK_DISABLE").is_none() {
        // SAFETY: this is the first action in main, before GTK starts or any
        // threads or other environment readers are created by this program.
        unsafe {
            std::env::set_var("GDK_DISABLE", "vulkan");
        }
    }
    let smoke_mode = std::env::args_os().skip(1).any(|x| x == "--smoke");
    let p = std::env::var_os("DEMON_DATA_DIR")
        .map(PathBuf::from)
        .unwrap_or_else(catalog::default_release);
    if smoke_mode && let Err(e) = smoke(&p) {
        eprintln!("{e}");
        return std::process::ExitCode::FAILURE;
    }
    gtk::glib::set_application_name(chrome::APP_NAME);
    let app = gtk::Application::builder()
        .application_id(chrome::APP_ID)
        .flags(gtk::gio::ApplicationFlags::NON_UNIQUE)
        .build();
    let preview_page = std::env::args_os().skip(1).find_map(|v| {
        v.to_str()
            .and_then(|s| s.strip_prefix("--page="))
            .map(str::to_owned)
    });
    let gamepad_enabled = std::env::args_os().skip(1).any(|s| s == "--gamepad");
    app.connect_activate(move |a| {
        window(a, &p, smoke_mode, preview_page.as_deref(), gamepad_enabled)
    });
    let status = app.run_with_args(&["exile-loom"]);
    options_view::stop_managed_server();
    if status == gtk::glib::ExitCode::SUCCESS {
        std::process::ExitCode::SUCCESS
    } else {
        std::process::ExitCode::FAILURE
    }
}

#[cfg(test)]
mod session_tests {
    use super::*;
    fn find(w: &gtk::Widget, pred: impl Fn(&gtk::Widget) -> bool + Copy) -> Option<gtk::Widget> {
        if pred(w) {
            return Some(w.clone());
        }
        let mut c = w.first_child();
        while let Some(w) = c {
            if let Some(match_) = find(&w, pred) {
                return Some(match_);
            }
            c = w.next_sibling();
        }
        None
    }
    fn settle() {
        let context = gtk::glib::MainContext::default();
        for _ in 0..4 {
            // GtkAnimation can keep a continuously ready frame source on a
            // virtual software display; never drain it without a bound.
            if context.pending() {
                context.iteration(false);
            }
            std::thread::sleep(std::time::Duration::from_millis(6));
        }
    }
    fn rss_kib() -> u64 {
        std::fs::read_to_string("/proc/self/status")
            .unwrap()
            .lines()
            .find(|line| line.starts_with("VmRSS:"))
            .unwrap()
            .split_whitespace()
            .nth(1)
            .unwrap()
            .parse()
            .unwrap()
    }
    #[test]
    #[ignore = "requires a local GTK display"]
    fn native_codex_keeps_readable_stats_visible_with_item_art() {
        gtk::init().unwrap();
        let pane = codex(&catalog::default_release());
        let win = gtk::Window::builder()
            .child(&pane)
            .default_width(1030)
            .default_height(720)
            .build();
        build_view::install_theme(&win);
        win.present();
        settle();
        let info = find(pane.upcast_ref(), |w| {
            w.widget_name() == "codex-readable-record"
        })
        .unwrap()
        .downcast::<gtk::TextView>()
        .unwrap();
        let text = info
            .buffer()
            .text(&info.buffer().start_iter(), &info.buffer().end_iter(), true);
        assert!(
            text.contains("Bone Wand") && text.contains("Wands") && text.contains("Bone Blast")
        );
        for _ in 0..30 {
            if info.is_mapped() && info.height() > 120 {
                break;
            }
            settle();
        }
        assert!(
            info.is_mapped() && info.height() > 120,
            "art displaced the readable item statistics (allocated {}x{})",
            info.width(),
            info.height()
        );
        win.close();
    }

    #[test]
    #[ignore = "requires a local GTK display and the pinned catalog"]
    fn native_options_and_gem_draft_entry() {
        gtk::init().unwrap();
        let folder =
            std::env::temp_dir().join(format!("magus-direct-id-zero-{}", std::process::id()));
        std::fs::create_dir(&folder).unwrap();
        let db_file = folder.join("magus.sqlite");
        let db = Rc::new(builds::Store::open(&db_file).unwrap());
        let release = catalog::default_release();
        let app = gtk::Application::builder()
            .application_id("io.github.demonmagus.PlannerOptionsQA")
            .flags(gtk::gio::ApplicationFlags::NON_UNIQUE)
            .build();
        app.register(None::<&gtk::gio::Cancellable>).unwrap();
        window_session(
            &app,
            &release,
            false,
            Some("overview"),
            false,
            Some(db.clone()),
        );
        let window = app.active_window().unwrap();
        let root = window.child().unwrap();
        let title = window.titlebar().unwrap();
        find(&title, |w| w.widget_name() == "open-planner-options")
            .unwrap()
            .downcast::<gtk::Button>()
            .unwrap()
            .emit_clicked();
        settle();
        let dialog = gtk::Window::list_toplevels()
            .into_iter()
            .filter_map(|w| w.downcast::<gtk::Window>().ok())
            .find(|w| w.widget_name() == "planner-options")
            .expect("application Options opened");
        assert!(
            find(dialog.upcast_ref(), |w| w.widget_name()
                == "mcp-service-status")
            .is_some()
        );
        dialog.close();
        let select = |page: &str| {
            let target = format!("nav-{page}");
            find(&root, |w| w.widget_name() == target)
                .unwrap()
                .downcast::<gtk::ToggleButton>()
                .unwrap()
                .emit_clicked();
            settle();
        };
        let saved = builds::Build::original().model(calc::planned());
        let picker = || {
            settle();
            gtk::Window::list_toplevels()
                .into_iter()
                .filter_map(|w| w.downcast::<gtk::Window>().ok())
                .find(|w| w.widget_name() == "gem-slot-picker" && w.is_mapped())
                .expect("editing the clicked planned slot opens its picker")
        };
        let save = |d: &gtk::Window, query: &str| {
            let field = find(d.upcast_ref(), |w| w.widget_name() == "gem-picker-query")
                .unwrap()
                .downcast::<gtk::SearchEntry>()
                .unwrap();
            field.set_text(query);
            field.emit_by_name::<()>("activate", &[]);
            let apply = find(d.upcast_ref(), |w| w.widget_name() == "gem-picker-apply")
                .unwrap()
                .downcast::<gtk::Button>()
                .unwrap();
            assert!(apply.is_sensitive(), "{query} is a verified option");
            apply.emit_clicked();
            settle();
            assert!(!d.is_visible(), "{query} saved and closed the picker");
        };
        select("skills");
        let magus_socket = |name| {
            find(&root, |w| w.widget_name() == name && w.is_mapped())
                .expect("visible Demon Magus socket")
                .downcast::<gtk::Button>()
                .unwrap()
        };
        magus_socket("skill-support-3-0").emit_clicked();
        let d = picker();
        assert!(d.title().is_some_and(|s| s.contains("socketed spell 1")));
        let field = find(d.upcast_ref(), |w| w.widget_name() == "gem-picker-query")
            .unwrap()
            .downcast::<gtk::SearchEntry>()
            .unwrap();
        let level = find(d.upcast_ref(), |w| w.widget_name() == "gem-picker-level")
            .unwrap()
            .downcast::<gtk::SpinButton>()
            .unwrap();
        level.set_value(17.);
        // The text signal must update results without pressing Enter.
        field.set_text("Unearth");
        assert!(
            !find(d.upcast_ref(), |w| w.widget_name() == "gem-picker-apply")
                .unwrap()
                .is_sensitive(),
            "a minion-creating spell cannot go in Magus"
        );
        save(&d, "Spark");
        let magus_id = db.active().unwrap();
        assert_eq!(magus_id, 0, "editing Magus stays in the built-in build");
        assert_eq!(db.list().unwrap().len(), 1, "no build was created");
        let magus_model = || {
            db.list()
                .unwrap()
                .into_iter()
                .find(|b| b.id == magus_id)
                .unwrap()
                .model(calc::planned())
        };
        let after_spell = magus_model();
        assert_eq!(after_spell["gems"][3]["links"][0]["name"], "Spark");
        assert_eq!(after_spell["gems"][3]["links"][0]["lv"], 17);
        let calc = calc::minions::evaluate(&after_spell, Default::default()).unwrap();
        assert!(calc.magus.is_none() && !calc.basic_actions.is_empty());
        assert_eq!(
            after_spell["gems"][3]["links"][1],
            saved["gems"][3]["links"][1]
        );
        magus_socket("skill-support-3-3").emit_clicked();
        let d = picker();
        assert!(d.title().is_some_and(|s| s.contains("support 4")));
        save(&d, "Meat Shield II");
        let after_magus = magus_model();
        assert_eq!(after_magus["gems"][3]["links"][3]["name"], "Meat Shield II");
        assert_eq!(
            after_magus["gems"][3]["links"][0],
            after_spell["gems"][3]["links"][0]
        );
        assert_eq!(db.active().unwrap(), magus_id);
        magus_socket("skill-support-3-1").emit_clicked();
        let d = picker();
        find(d.upcast_ref(), |w| w.widget_name() == "gem-picker-clear")
            .unwrap()
            .downcast::<gtk::Button>()
            .unwrap()
            .emit_clicked();
        settle();
        assert!(magus_model()["gems"][3]["links"][1].is_null());
        magus_socket("skill-support-3-1").emit_clicked();
        let d = picker();
        assert!(d.title().is_some_and(|s| s.contains("empty socket 2")));
        save(&d, "Last Gasp");
        let after_magus = magus_model();
        assert_eq!(after_magus["gems"][3]["links"][1]["name"], "Last Gasp");
        assert_eq!(after_magus["gems"][3]["links"][3]["name"], "Meat Shield II");
        assert_eq!(db.list().unwrap().len(), 1);
        let slot = find(&root, |w| {
            w.widget_name() == "skill-support-0-4" && w.is_mapped()
        })
        .expect("actual Entangle support row")
        .downcast::<gtk::Button>()
        .unwrap();
        slot.emit_clicked();
        save(&picker(), "Efficiency II");
        let active = db.active().unwrap();
        assert_eq!(active, magus_id);
        let model = || {
            db.list()
                .unwrap()
                .into_iter()
                .find(|b| b.id == active)
                .unwrap()
                .model(calc::planned())
        };
        let after_support = model();
        assert_eq!(
            after_support["gems"][0]["links"][4]["name"],
            "Efficiency II"
        );
        assert!(
            calc::evaluate(&after_support).is_ok(),
            "audited replacement is still calculated"
        );
        select("overview");
        find(&root, |w| {
            w.widget_name() == "overview-jump-skills" && w.is_mapped()
        })
        .expect("Overview skill anchor")
        .downcast::<gtk::Button>()
        .unwrap()
        .emit_clicked();
        settle();
        find(&root, |w| {
            w.widget_name() == "skill-group-1" && w.is_mapped()
        })
        .expect("actual Overview active-gem card")
        .downcast::<gtk::ToggleButton>()
        .unwrap()
        .emit_clicked();
        save(&picker(), "Unearth");
        assert_eq!(
            db.active().unwrap(),
            active,
            "subsequent edits stay in the same build"
        );
        let changed = model();
        assert_eq!(changed["gems"][1]["name"], "Unearth");
        assert_eq!(changed["items"], saved["items"]);
        assert_eq!(changed["tree"], saved["tree"]);
        assert_eq!(changed["gems"][0], after_support["gems"][0]);
        assert_eq!(changed["gems"][2], saved["gems"][2]);
        assert_eq!(changed["gems"][3], after_magus["gems"][3]);
        assert_eq!(builds::Build::original().model(calc::planned()), saved);
        assert_eq!(db.list().unwrap().len(), 1, "no hidden copied build");
        assert_eq!(changed["name"], saved["name"]);
        {
            let reopened = builds::Store::open(&db_file).unwrap();
            assert_eq!(reopened.active().unwrap(), 0);
            assert_eq!(reopened.list().unwrap().len(), 1);
            assert_eq!(
                reopened.builtin_plan().unwrap().model(calc::planned()),
                changed
            );
        }

        let backup = db.export_backup(active).unwrap();
        let other = builds::Store::memory()
            .unwrap()
            .import_backup_at(&backup, &release)
            .unwrap()
            .model(calc::planned());
        for key in ["items", "gems", "tree"] {
            assert_eq!(changed[key], other[key]);
        }
        select("builds");
        let row = format!("build-record-{}", active);
        assert!(find(&root, |w| w.widget_name() == row).is_some());
        window.close();
        drop(db);
        std::fs::remove_dir_all(&folder).unwrap();
    }

    #[test]
    #[ignore = "requires a local GTK display and the pinned catalog"]
    fn native_capture_gems_stay_in_set_and_keep_archive_and_plan() {
        use builds::captured_gems::WeaponSet;
        gtk::init().unwrap();
        let folder =
            std::env::temp_dir().join(format!("magus-captured-gem-ui-{}", std::process::id()));
        std::fs::create_dir(&folder).unwrap();
        let path = folder.join("local.sqlite");
        let db = Rc::new(builds::Store::open(&path).unwrap());
        let release = catalog::default_release();
        let app = gtk::Application::builder()
            .application_id("io.github.demonmagus.CapturedGemsQA")
            .flags(gtk::gio::ApplicationFlags::NON_UNIQUE)
            .build();
        app.register(None::<&gtk::gio::Cancellable>).unwrap();
        window_session(
            &app,
            &release,
            false,
            Some("skills"),
            false,
            Some(db.clone()),
        );
        let window = app.active_window().unwrap();
        let root = window.child().unwrap();
        let before = db.builtin_plan().unwrap().model(calc::planned());
        let set_i = db.captured_gem_groups(0, WeaponSet::I).unwrap();
        let control = |name| {
            find(&root, |w| w.widget_name() == name && w.is_mapped())
                .unwrap_or_else(|| panic!("missing visible control {name}"))
        };
        let open = || {
            settle();
            gtk::Window::list_toplevels()
                .into_iter()
                .filter_map(|w| w.downcast::<gtk::Window>().ok())
                .find(|w| w.widget_name() == "gem-slot-picker" && w.is_mapped())
                .unwrap()
        };
        let save = |d: &gtk::Window, query: &str, lv: Option<f64>| {
            if let Some(level) = lv {
                find(d.upcast_ref(), |w| w.widget_name() == "gem-picker-level")
                    .unwrap()
                    .downcast::<gtk::SpinButton>()
                    .unwrap()
                    .set_value(level);
            }
            find(d.upcast_ref(), |w| w.widget_name() == "gem-picker-query")
                .unwrap()
                .downcast::<gtk::SearchEntry>()
                .unwrap()
                .set_text(query);
            let button = find(d.upcast_ref(), |w| w.widget_name() == "gem-picker-apply")
                .unwrap()
                .downcast::<gtk::Button>()
                .unwrap();
            assert!(button.is_sensitive(), "{query} is a pinned selection");
            button.emit_clicked();
            settle();
            assert!(!d.is_visible(), "{query} was saved");
        };
        let label_has = |w: &gtk::Widget, needle: &str| {
            find(w, |w| {
                w.downcast_ref::<gtk::Label>()
                    .is_some_and(|l| l.text().contains(needle))
            })
            .is_some()
        };
        settle();
        control("skill-source-captured")
            .downcast::<gtk::Button>()
            .unwrap()
            .emit_clicked();
        control("skill-captured-set-II")
            .downcast::<gtk::ToggleButton>()
            .unwrap()
            .set_active(true);
        settle();
        let entangle = |root: &gtk::Widget| {
            find(root, |w| {
                w.widget_name() == "skill-group-8" && w.is_mapped()
            })
            .unwrap()
        };
        assert!(label_has(&entangle(&root), "1,085.47 recorded tooltip DPS"));
        control("skill-support-8-4")
            .downcast::<gtk::Button>()
            .unwrap()
            .emit_clicked();
        save(&open(), "Efficiency II", None);
        assert!(
            control("skill-captured-set-II")
                .downcast::<gtk::ToggleButton>()
                .unwrap()
                .is_active()
        );
        assert!(!label_has(&entangle(&root), "1,085.47"));
        assert!(label_has(&entangle(&root), "User-edited in-game record"));
        let after_support = db.captured_gem_groups(0, WeaponSet::II).unwrap();
        assert_eq!(after_support[8]["links"][4]["name"], "Efficiency II");
        assert_eq!(after_support[8]["lv"], 17);
        entangle(&root)
            .downcast::<gtk::ToggleButton>()
            .unwrap()
            .emit_clicked();
        save(&open(), "Spark", Some(24.));
        assert!(
            control("skill-captured-set-II")
                .downcast::<gtk::ToggleButton>()
                .unwrap()
                .is_active()
        );
        let reopened = builds::Store::open(&path).unwrap();
        let second = reopened.captured_gem_groups(0, WeaponSet::II).unwrap();
        assert_eq!(second[8]["name"], "Spark");
        assert_eq!(second[8]["lv"], 24);
        assert_eq!(second[7], after_support[7]);
        assert_eq!(
            reopened.captured_gem_groups(0, WeaponSet::I).unwrap(),
            set_i
        );
        assert_eq!(
            reopened.builtin_plan().unwrap().model(calc::planned()),
            before
        );
        assert_eq!(reopened.list().unwrap().len(), 1);
        assert_eq!(reopened.active().unwrap(), 0);
        window.close();
        drop(reopened);
        std::fs::remove_dir_all(&folder).unwrap();
    }

    #[test]
    #[ignore = "requires a local GTK display"]
    fn native_deleted_example_reopens_empty_workspace() {
        gtk::init().unwrap();
        let folder =
            std::env::temp_dir().join(format!("demon-empty-window-{}", std::process::id()));
        std::fs::create_dir(&folder).unwrap();
        let path = folder.join("builds.sqlite");
        {
            let db = builds::Store::open(&path).unwrap();
            assert_eq!(db.delete(0).unwrap().active_fallback.unwrap().id, -1);
        }
        let db = Rc::new(builds::Store::open(&path).unwrap());
        let release = catalog::default_release();
        let app = gtk::Application::builder()
            .application_id("io.github.demonmagus.PlannerQA")
            .flags(gtk::gio::ApplicationFlags::NON_UNIQUE)
            .build();
        app.register(None::<&gtk::gio::Cancellable>).unwrap();
        window_session(&app, &release, false, None, false, Some(db.clone()));
        let window = app.active_window().unwrap();
        let root = window.child().unwrap();
        let footer = || {
            find(&root, |w| w.widget_name() == "active-build-context")
                .unwrap()
                .downcast::<gtk::Label>()
                .unwrap()
                .text()
        };
        assert!(footer().contains("No active build"));
        assert!(find(&root, |w| w.widget_name() == "build-record-0").is_none());
        let restore = find(&root, |w| {
            w.downcast_ref::<gtk::Button>()
                .is_some_and(|b| b.label().as_deref() == Some("Restore Demon Magus example"))
        })
        .unwrap()
        .downcast::<gtk::Button>()
        .unwrap();
        assert!(restore.is_visible());
        restore.emit_clicked();
        settle();
        assert!(footer().contains("Active build: Demon Magus"));
        assert_eq!(db.active().unwrap(), 0);
        window.close();
        drop(db);
        std::fs::remove_dir_all(folder).unwrap();
    }

    #[test]
    #[ignore = "requires a local GTK display"]
    fn native_full_session_profile_switching_isolated() {
        gtk::init().unwrap();
        let db = Rc::new(builds::Store::memory().unwrap());
        let release = catalog::default_release();
        let witch = db
            .create("One Witch", "Witch", "Infernalist", false)
            .unwrap();
        let ranger = db.create("Two Ranger", "Ranger", "Deadeye", false).unwrap();
        let druid = db.create("Three Druid", "Druid", "Oracle", false).unwrap();
        let repo = builds::drafts::Catalog::new(&release);
        let mut draft = builds::drafts::Workspace::default();
        draft
            .equip_base(
                loadout::Slot::OffHand,
                Some("Metadata/Items/Weapons/OneHandWeapons/Sceptres/FourSceptre8"),
                &repo,
            )
            .unwrap();
        db.save_workspace(witch.id, 0, &draft, &release).unwrap();
        let app = gtk::Application::builder()
            .application_id("io.github.demonmagus.PlannerQA")
            .flags(gtk::gio::ApplicationFlags::NON_UNIQUE)
            .build();
        app.register(None::<&gtk::gio::Cancellable>).unwrap();
        window_session(&app, &release, false, None, false, Some(db.clone()));
        let window = app.active_window().unwrap();
        let root = window.child().unwrap();
        let select = |page: &str| {
            let target = format!("nav-{page}");
            let b = find(&root, |w| w.widget_name() == target)
                .unwrap()
                .downcast::<gtk::ToggleButton>()
                .unwrap();
            b.emit_clicked();
            settle();
        };
        let open = |profile: &builds::Build, spirit: &str| {
            select("builds");
            let id = format!("build-record-{}", profile.id);
            let card = find(&root, |w| w.widget_name() == id).expect("profile row visible");
            let control = find(&card, |w| {
                w.downcast_ref::<gtk::Button>()
                    .and_then(|b| b.label())
                    .is_some_and(|l| l.starts_with("Open"))
            })
            .unwrap();
            control.downcast::<gtk::Button>().unwrap().emit_clicked();
            settle();
            assert_eq!(db.active().unwrap(), profile.id);
            let text = find(&root, |w| w.widget_name() == "active-build-context")
                .unwrap()
                .downcast::<gtk::Label>()
                .unwrap();
            assert!(text.text().contains(&profile.name));
            assert!(
                find(&root, |w| w.is_mapped()
                    && w.downcast_ref::<gtk::Label>()
                        .is_some_and(|l| l.text().starts_with(spirit)))
                .is_some()
            );
        };
        let recurring = || {
            open(&witch, "100 known Spirit");
            select("equipment");
            select("tree");
            open(&ranger, "0 known Spirit");
            select("skills");
            open(&druid, "0 known Spirit");
            select("gear-diff");
        };
        recurring();
        recurring();
        let baseline = rss_kib();
        let s = std::time::Instant::now();
        for _ in 0..6 {
            recurring();
        }
        let end = rss_kib();
        println!(
            "PROFILE_QA 18 verified switches in {:?}; RSS after warm-up {baseline} KiB -> {end} KiB",
            s.elapsed()
        );
        assert!(
            end.saturating_sub(baseline) < 160 * 1024,
            "profile navigation retained excessive memory"
        );
        assert!(db.load_workspace(ranger.id, &release).unwrap().is_none());
        assert!(db.load_workspace(druid.id, &release).unwrap().is_none());
        window.close();
        settle();
    }
}
