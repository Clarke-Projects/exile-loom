mod armory;
mod build_diff;
mod build_export;
mod build_home;
mod build_view;
mod campaign_view;
mod catalog_art;
mod character_capture_view;
mod chrome;
mod class_layout_view;
mod codex_view;
mod condition_view;
mod crafting_view;
mod data_audit_view;
mod equipment;
mod evidence_view;
mod filter_controls;
#[cfg(test)]
mod filter_portal_fixture;
mod filter_view;
mod gear_diff;
mod gear_roll_editor;
mod image_assets;
mod import_reference;
mod jewel_view;
mod mcp_clients;
mod mcp_service;
mod minions_view;
mod navigation;
mod options_view;
mod overview_layout;
mod passive_diff_view;
mod passive_view;
mod patch_artwork;
mod patch_discovery_view;
mod patch_recipe;
mod patch_view;
mod reading_view;
mod skill_browser;
mod skill_layout;
mod spectre_view;
mod startup_timing;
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
use app_core::game_text::clean_game_text;
fn friendly(key: &str) -> String {
    let key = key.replace('_', " ");
    let mut chars = key.chars();
    chars
        .next()
        .map(|c| c.to_uppercase().collect::<String>() + chars.as_str())
        .unwrap_or_default()
}
type PassiveSaved = Rc<dyn Fn(i64)>;

fn passive(
    release: &Path,
    build: &serde_json::Value,
    store: Rc<builds::Store>,
    chosen: Option<&builds::Build>,
    changed: PassiveSaved,
    access: Option<passive_view::HubAccess>,
    graph_view: Rc<passive_view::ViewState>,
) -> gtk::Box {
    let Some(chosen) = chosen.filter(|b| b.allows_passive_edit()) else {
        return passive_view::with_hub_state(
            release,
            build,
            None,
            access.clone(),
            graph_view.clone(),
        );
    };
    let id = chosen.id;
    let (version, state) = match store.passive_plan(chosen, release, build) {
        Ok(v) => v,
        Err(e) if chosen.is_reference() && matches!(store.load_route(id), Ok(None)) => {
            // An incomplete published route can be preserved as source
            // evidence while the user starts a separate local allocation.
            let container = vertical(0);
            let banner = content();
            let start = gtk::Button::with_label("Start editable route on this build");
            banner.append(&label(&format!("This guide’s route could not be seeded on the pinned tree. Its original stays in the guide. {e}")));
            banner.append(&start);
            container.append(&banner);
            container.append(&passive_view::with_hub_state(
                release,
                build,
                None,
                access.clone(),
                graph_view.clone(),
            ));
            let (container_ref, store, build, chosen, release) = (
                container.downgrade(),
                store.clone(),
                build.clone(),
                chosen.clone(),
                release.to_owned(),
            );
            let banner = banner.downgrade();
            start.connect_clicked(move |_| {
                let state = passives::RouteState {
                    budget: Some(passives::MAX_BUDGET),
                    ..Default::default()
                };
                match store.save_route_at(id, 0, &state.to_json(), &release) {
                    Ok(_) => {
                        if let Some(host) = container_ref.upgrade() {
                            replace_page(
                                &host,
                                &passive(
                                    &release,
                                    &build,
                                    store.clone(),
                                    Some(&chosen),
                                    changed.clone(),
                                    access.clone(),
                                    graph_view.clone(),
                                ),
                            );
                        }
                        changed(id);
                    }
                    Err(e) => {
                        if let Some(banner) = banner.upgrade() {
                            banner.append(&label(&e.to_string()));
                        }
                    }
                }
            });
            return container;
        }
        Err(e) => {
            let b = passive_view::with_hub_state(
                release,
                build,
                None,
                access.clone(),
                graph_view.clone(),
            );
            b.prepend(&label(&format!(
                "Saved tree could not be opened safely. Nothing was changed. {e}"
            )));
            return b;
        }
    };
    let release_path = release.to_owned();
    let revision = Cell::new(version);
    let save = Rc::new(move |state: &passive_view::RouteState| {
        let next = store
            .save_route_at(id, revision.get(), &state.to_json(), &release_path)
            .map_err(|e| e.to_string())?;
        revision.set(next);
        changed(id);
        Ok(())
    });
    passive_view::with_hub_state(
        release,
        build,
        Some(passive_view::PassiveEdit { state, save }),
        access,
        graph_view,
    )
}

// The Overview graph is still a route preview, but its reward sockets edit
// the same local ledger as the full Passive Tree. Reuse the campaign update
// path from either entry point so calculated values never lag the saved choice.
#[derive(Clone)]
struct SnapshotCampaignUi {
    host: gtk::glib::WeakRef<gtk::Box>,
    stack: gtk::glib::WeakRef<gtk::Stack>,
    model: Rc<RefCell<serde_json::Value>>,
    ledger: Rc<RefCell<Option<serde_json::Value>>>,
    gems: Rc<RefCell<Option<skill_browser::GemEdit>>>,
    skill_view: Rc<skill_browser::ViewState>,
    store: Rc<builds::Store>,
    build: builds::Build,
    persistent: bool,
}
impl SnapshotCampaignUi {
    fn changed(&self) -> campaign_view::Changed {
        let ui = self.clone();
        Rc::new(move |ledger| {
            ui.ledger.replace(Some(ledger.clone()));
            let ui = ui.clone();
            // The save handler still has to repaint its open reward dialog.
            gtk::glib::idle_add_local_once(move || ui.render(true));
        })
    }

    fn render(&self, preserve_position: bool) {
        let (Some(host), Some(stack)) = (self.host.upgrade(), self.stack.upgrade()) else {
            return;
        };
        let access = self.persistent.then(|| passive_view::HubAccess {
            store: self.store.clone(),
            build: self.build.clone(),
            changed: self.changed(),
        });
        let page = build_view::overview_campaign(
            &self.model.borrow(),
            &stack,
            self.ledger.borrow().as_ref(),
            self.gems.borrow().clone(),
            self.skill_view.clone(),
            access,
        );
        if preserve_position && let Some(old) = host.first_child() {
            // Patch only campaign-dependent sections. Keep the scroller,
            // anchors, and rendered canvas (including zoom and pan) mounted.
            for name in ["overview-guide-campaign", "overview-reward-summary"] {
                if let (Some(target), Some(next)) = (
                    find_overview_widget(&old, name).and_downcast::<gtk::Label>(),
                    find_overview_widget(&page, name).and_downcast::<gtk::Label>(),
                ) {
                    target.set_text(&next.text());
                }
            }
            for name in ["overview-reward-gear", "overview-reward-skills"] {
                if let (Some(target), Some(next)) = (
                    find_overview_widget(&old, name).and_downcast::<gtk::Box>(),
                    find_overview_widget(&page, name).and_downcast::<gtk::Box>(),
                ) {
                    while let Some(w) = target.first_child() {
                        target.remove(&w);
                    }
                    while let Some(w) = next.first_child() {
                        next.remove(&w);
                        target.append(&w);
                    }
                }
            }
        } else {
            replace_page(&host, &page);
        }
    }
}

fn find_overview_widget(widget: &gtk::Widget, name: &str) -> Option<gtk::Widget> {
    if widget.widget_name() == name {
        return Some(widget.clone());
    }
    let mut child = widget.first_child();
    while let Some(w) = child {
        if let Some(found) = find_overview_widget(&w, name) {
            return Some(found);
        }
        child = w.next_sibling();
    }
    None
}

struct TreeEvents {
    campaign_saved: campaign_view::Changed,
    route_saved: PassiveSaved,
    graph_view: Rc<passive_view::ViewState>,
}
fn tree_and_campaign(
    p: &Path,
    model: &serde_json::Value,
    chosen: builds::Build,
    store: Rc<builds::Store>,
    persistent: bool,
    workspace: Option<workspace_view::Controller>,
    events: TreeEvents,
) -> gtk::Notebook {
    let TreeEvents {
        campaign_saved: on,
        route_saved: changed,
        graph_view,
    } = events;
    let tabs = gtk::Notebook::new();
    tabs.set_vexpand(true);
    let graph = vertical(0);
    {
        let w = workspace.clone();
        let model = model.clone();
        let store = store.clone();
        let release = p.to_owned();
        let edit_build = persistent.then(|| chosen.clone());
        let access = persistent.then(|| passive_view::HubAccess {
            store: store.clone(),
            build: chosen.clone(),
            changed: on.clone(),
        });
        // Don't construct an interactive graph while the user is still in
        // Builds, Overview or Equipment. On remap, only rebuild if the actual
        // workspace route or weapon scope changed.
        let graph_state = RefCell::new(None::<(serde_json::Value, u8, Option<serde_json::Value>)>);
        graph.connect_map(move |host| {
            if let Some(w) = w.as_ref() {
                let state = w.snapshot();
                if let Some(route) = state.weapon_scope.as_ref() {
                    let cached = (route.clone(), state.weapon_view, state.jewels.clone());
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
                        let Ok(direct) = routes.direct_jewel_targets(&g) else {
                            return;
                        };
                        let mut projected = weapon_view::projection(&model, &routes, set);
                        projected["_direct_jewel_eligible"] = serde_json::json!(direct);
                        if state.jewels.is_some() {
                            match w.effective_passive_views(&state) {
                                Ok(views) => projected["_effective_passive_views"] = views,
                                Err(e) => {
                                    projected["_effective_passive_error"] =
                                        serde_json::json!(e.to_string())
                                }
                            }
                        }
                        graph_state.replace(Some(cached));
                        replace_page(
                            host,
                            &passive_view::with_scoped_points(
                                &release,
                                &projected,
                                &routes,
                                set,
                                access.clone(),
                                graph_view.clone(),
                            ),
                        );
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
                host.append(&passive(
                    &release,
                    &model,
                    store.clone(),
                    edit_build.as_ref(),
                    changed.clone(),
                    access.clone(),
                    graph_view.clone(),
                ));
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
        tabs.append_page(&jewels, Some(&gtk::Label::new(Some("Tree jewels"))));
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
        &passive_diff_view::page(p, store.clone(), chosen.id),
        Some(&gtk::Label::new(Some("Tree Diff"))),
    );
    let campaign = vertical(0);
    {
        let rendered_rev = Cell::new(None);
        campaign.connect_map(move |host| {
            let revision = campaign_view::loaded(&store, &chosen)
                .ok()
                .map(|(rev, _)| rev);
            if host.first_child().is_none() || rendered_rev.replace(revision) != revision {
                rendered_rev.set(revision);
                replace_page(
                    host,
                    &campaign_view::page(
                        store.clone(),
                        chosen.clone(),
                        persistent,
                        level.clone(),
                        on.clone(),
                    ),
                );
            }
        });
    }
    tabs.append_page(&campaign, Some(&gtk::Label::new(Some("Campaign rewards"))));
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
    let spectres = catalog::spectres::load()?;
    if spectres
        .lookup("Metadata/Monsters/PlagueBringer/PlagueBringer")
        .is_none_or(|r| r.name != "Plague Harvester" || r.spirit != 84)
    {
        return Err("Missing pinned Plague Harvester Spectre record".into());
    }
    println!(
        "Verified {} pinned Spectre IDs",
        spectres.coverage.unique_native_ids
    );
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
fn mapped_scroll(widget: &gtk::Widget) -> Option<gtk::ScrolledWindow> {
    if !widget.is_mapped() {
        return None;
    }
    if let Some(scroll) = widget.downcast_ref::<gtk::ScrolledWindow>() {
        return Some(scroll.clone());
    }
    let mut child = widget.first_child();
    while let Some(w) = child {
        if let Some(found) = mapped_scroll(&w) {
            return Some(found);
        }
        child = w.next_sibling();
    }
    None
}
fn mapped_selection(widget: &gtk::Widget) -> Option<String> {
    if !widget.is_mapped() {
        return None;
    }
    if widget.widget_name().starts_with("overview-slot-")
        && widget
            .downcast_ref::<gtk::ToggleButton>()
            .is_some_and(|b| b.is_active())
    {
        return Some(widget.widget_name().to_string());
    }
    let mut child = widget.first_child();
    while let Some(w) = child {
        if let Some(found) = mapped_selection(&w) {
            return Some(found);
        }
        child = w.next_sibling();
    }
    None
}
fn mapped_named(widget: &gtk::Widget, name: &str) -> Option<gtk::Widget> {
    if !widget.is_mapped() {
        return None;
    }
    if widget.widget_name() == name {
        return Some(widget.clone());
    }
    let mut child = widget.first_child();
    while let Some(w) = child {
        if let Some(found) = mapped_named(&w, name) {
            return Some(found);
        }
        child = w.next_sibling();
    }
    None
}
struct PageResume {
    name: String,
    notebook: Option<u32>,
    scroll: Option<f64>,
    gear_modes: Vec<(&'static str, String)>,
    selected_slot: Option<String>,
}
impl PageResume {
    fn capture(stack: &gtk::Stack) -> Option<Self> {
        let name = stack.visible_child_name()?.to_string();
        let host = stack.child_by_name(&name)?;
        let notebook = host
            .first_child()
            .and_downcast::<gtk::Notebook>()
            .and_then(|n| n.current_page());
        let scroll = mapped_scroll(&host).map(|w| w.vadjustment().value());
        let gear_modes = if name == "overview" {
            [
                "overview-gear-source",
                "overview-capture-sets",
                "overview-planned-sets",
            ]
            .into_iter()
            .filter_map(|key| {
                let view = find_overview_widget(&host, key).and_downcast::<gtk::Stack>()?;
                Some((key, view.visible_child_name()?.to_string()))
            })
            .collect()
        } else {
            Vec::new()
        };
        let selected_slot = (name == "overview")
            .then(|| mapped_selection(&host))
            .flatten();
        Some(Self {
            name,
            notebook,
            scroll,
            gear_modes,
            selected_slot,
        })
    }
    fn restore(self, stack: &gtk::Stack) {
        if stack.visible_child_name().as_deref() != Some(self.name.as_str()) {
            return;
        }
        let Some(host) = stack.child_by_name(&self.name) else {
            return;
        };
        if let (Some(n), Some(page)) = (
            host.first_child().and_downcast::<gtk::Notebook>(),
            self.notebook,
        ) && page < n.n_pages()
        {
            n.set_current_page(Some(page));
        }
        for (key, selected) in self.gear_modes {
            if let Some(view) = find_overview_widget(&host, key).and_downcast::<gtk::Stack>()
                && view.child_by_name(&selected).is_some()
            {
                view.set_visible_child_name(&selected);
            }
        }
        if let Some(name) = self.selected_slot.as_deref()
            && let Some(button) = mapped_named(&host, name).and_downcast::<gtk::ToggleButton>()
            && !button.is_active()
        {
            button.emit_clicked();
        }
        if let Some(value) = self.scroll.filter(|v| *v > 0.) {
            let stack = stack.downgrade();
            let ticks = Cell::new(0);
            host.add_tick_callback(move |host, _| {
                let frames = ticks.get() + 1;
                ticks.set(frames);
                if stack
                    .upgrade()
                    .is_none_or(|s| s.visible_child_name().as_deref() != Some(self.name.as_str()))
                {
                    return gtk::glib::ControlFlow::Break;
                }
                if let Some(scroll) = mapped_scroll(host) {
                    let a = scroll.vadjustment();
                    if a.upper() > a.page_size() || frames >= 8 {
                        a.set_value(value.min((a.upper() - a.page_size()).max(a.lower())));
                        return gtk::glib::ControlFlow::Break;
                    }
                }
                if frames >= 8 {
                    gtk::glib::ControlFlow::Break
                } else {
                    gtk::glib::ControlFlow::Continue
                }
            });
        }
    }
}

fn planner_window(app: &gtk::Application) -> gtk::ApplicationWindow {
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
    options.connect_clicked(move |_| {
        if let Some(win) = target.upgrade() {
            options_view::show(
                &win,
                &build_view::overview_release(),
                build_view::overview_baseline().as_deref(),
            );
        }
    });
    header.pack_start(&options);
    win.set_titlebar(Some(&header));
    win
}
fn window(
    app: &gtk::Application,
    baseline: &Path,
    smoke_mode: bool,
    preview_page: Option<&str>,
    gamepad_enabled: bool,
) {
    let active = if smoke_mode {
        Ok(baseline.into())
    } else {
        patch_recipe::active_for(baseline)
    };
    let win = planner_window(app);
    match active {
        Ok(active) => render_window(
            &win,
            &active,
            baseline,
            smoke_mode,
            preview_page,
            gamepad_enabled,
            None,
        ),
        Err(reason) => {
            // No other catalog is loaded without owner selection. Recovery
            // remains available even when the persisted target is corrupt.
            options_view::begin_catalog_transition();
            let baseline = baseline.to_path_buf();
            let weak = win.downgrade();
            let recovery_base = baseline.clone();
            let panel = patch_view::selection_recovery(
                &reason,
                &baseline,
                Rc::new(move |installed| {
                    if let Some(win) = weak.upgrade() {
                        render_window(
                            &win,
                            &installed,
                            &recovery_base,
                            false,
                            Some("patch-archive"),
                            gamepad_enabled,
                            None,
                        );
                    }
                }),
            );
            win.set_child(Some(&scrolled(&panel)));
            win.present();
        }
    }
}
#[cfg(test)]
fn window_session(
    app: &gtk::Application,
    p: &Path,
    smoke_mode: bool,
    preview_page: Option<&str>,
    gamepad_enabled: bool,
    store_for_test: Option<Rc<builds::Store>>,
) {
    render_window(
        &planner_window(app),
        p,
        p,
        smoke_mode,
        preview_page,
        gamepad_enabled,
        store_for_test,
    );
}

/// Register navigation immediately, but construct a standalone browser
/// only on first selection. Mount synchronously for exact-control deep links.
fn deferred_page(
    stack: &gtk::Stack,
    name: &'static str,
    title: &str,
    build: impl FnOnce() -> Option<gtk::Notebook> + 'static,
) {
    let host = vertical(0);
    host.set_vexpand(true);
    let first = RefCell::new(Some(build));
    let weak = host.downgrade();
    let mount = move |stack: &gtk::Stack| {
        if stack.visible_child_name().as_deref() != Some(name) {
            return;
        }
        let build = first.borrow_mut().take();
        if let Some(host) = weak.upgrade()
            && let Some(notebook) = build.and_then(|build| build())
        {
            host.append(&notebook);
        }
    };
    stack.connect_visible_child_notify(move |stack| mount(stack));
    stack.add_titled(&host, Some(name), title);
}

fn render_window(
    win: &gtk::ApplicationWindow,
    p: &Path,
    baseline: &Path,
    smoke_mode: bool,
    preview_page: Option<&str>,
    gamepad_enabled: bool,
    existing_store: Option<Rc<builds::Store>>,
) {
    let compose_phase = startup_timing::phase("compose_window");
    build_view::set_overview_release(p, baseline);
    let outer = vertical(0);
    let stack = gtk::Stack::builder()
        .vexpand(true)
        .hhomogeneous(false)
        .vhomogeneous(false)
        .build();
    outer.append(&stack);
    let verification = {
        let _phase = startup_timing::phase("verify_catalog");
        catalog::verify(p)
    };
    match verification {
        Ok(()) => {
            let store_phase = startup_timing::phase("open_build_store");
            let (store, persistent, warning) = if let Some(store) = existing_store {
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
            // Establish the committed receipt cursor before loading the view;
            // a commit racing initial rendering remains visible on the next tick.
            let (mut watcher, mut reconnect) = match persistent.then(|| store.watch_build_updates())
            {
                Some(Ok(watcher)) => (watcher, false),
                Some(Err(error)) => {
                    eprintln!(
                        "Agent synchronization will retry opening the build store observer: {error}"
                    );
                    (None, true)
                }
                None => (None, false),
            };
            let current = store
                .active_build()
                .unwrap_or_else(|_| builds::Build::no_active());
            drop(store_phase);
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
            let deferred_tree_refresh = Rc::new(Cell::new(None::<i64>));
            let deferred_equipment_refresh = Rc::new(Cell::new(None::<i64>));
            // An edited route can retain its graph while Overview is rebuilt.
            // Retained hub and checklist callbacks must target the new Overview.
            let campaign_target = Rc::new(RefCell::new(None::<(i64, campaign_view::Changed)>));
            let keep_tree = Rc::new(Cell::new(false));
            let rendered_id = Rc::new(Cell::new(current.id));
            type ChangeBuild = dyn Fn(builds::Build, bool);
            let dispatch = Rc::new(RefCell::new(None::<std::rc::Weak<ChangeBuild>>));
            let change: Rc<ChangeBuild> = {
                let dispatch = dispatch.clone();
                let rendered_id = rendered_id.clone();
                let equipment_views = RefCell::new(std::collections::BTreeMap::<
                    i64,
                    Rc<workspace_view::inline_equipment::ViewState>,
                >::new());
                // Keep the draft Overview's selected slot across rebuilds without
                // replaying an edit click (which would navigate to Equipment).
                let overview_slots = RefCell::new(std::collections::BTreeMap::<
                    i64,
                    Rc<Cell<Option<&'static str>>>,
                >::new());
                let draft_skill_views = RefCell::new(std::collections::BTreeMap::<
                    i64,
                    Rc<workspace_view::SkillViewState>,
                >::new());
                let graph_views = RefCell::new(std::collections::BTreeMap::<
                    i64,
                    Rc<passive_view::ViewState>,
                >::new());
                let campaign_target = campaign_target.clone();
                let keep_tree = keep_tree.clone();
                let deferred_tree_refresh = deferred_tree_refresh.clone();
                let deferred_equipment_refresh = deferred_equipment_refresh.clone();
                let snapshot_skill_views = Rc::new(RefCell::new(std::collections::BTreeMap::<
                    i64,
                    Rc<skill_browser::ViewState>,
                >::new()));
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
                    rendered_id.set(chosen.id);
                    let equipment_view = equipment_views
                        .borrow_mut()
                        .entry(chosen.id)
                        .or_default()
                        .clone();
                    let draft_skill_view = draft_skill_views
                        .borrow_mut()
                        .entry(chosen.id)
                        .or_default()
                        .clone();
                    let graph_view = graph_views
                        .borrow_mut()
                        .entry(chosen.id)
                        .or_default()
                        .clone();
                    if chosen.id < 0 {
                        campaign_target.replace(None);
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
                    let preserve_tree = keep_tree.replace(false);
                    if !preserve_tree {
                        deferred_tree_refresh.set(None);
                    }
                    let mut model = chosen.model(calc::planned());
                    if chosen.snapshot
                        && let Some(items) = model["items"].as_array_mut()
                    {
                        let catalog = builds::drafts::Catalog::new(&p);
                        for item in items {
                            catalog.annotate_igniferis(item);
                        }
                    }
                    if let Err(e) = store.overlay_passives(&chosen, &p, &mut model) {
                        context.set_tooltip_text(Some(&format!(
                            "Saved passive projection could not be verified: {e}"
                        )));
                    } else {
                        context.set_tooltip_text(None);
                    }
                    let mut equipment_refs = None;
                    let mut projected_capture = None;
                    if persistent && chosen.snapshot && !chosen.is_reference() {
                        let refs = workspace_view::inline_equipment::References {
                            plan: model.clone(),
                            capture: (chosen.id == 0).then(|| (*capture).clone()),
                        };
                        let pending = deferred_equipment_refresh.clone();
                        let id = chosen.id;
                        let changed =
                            Rc::new(move |_: &builds::drafts::Workspace| pending.set(Some(id)));
                        if let Ok(ctrl) =
                            workspace_view::Controller::open(&chosen, &p, store.clone(), changed)
                        {
                            (model, projected_capture) =
                                workspace_view::inline_equipment::reference_model(&ctrl, &refs);
                            equipment_refs = Some((ctrl, refs));
                        }
                    }
                    let after_route = {
                        let pending = deferred_tree_refresh.clone();
                        Rc::new(move |id| pending.set(Some(id))) as PassiveSaved
                    };
                    let mut filter_model = model.clone();
                    if chosen.snapshot {
                        let mut sets = if chosen.is_reference() {
                            [
                                builds::reference_equipment::planned(&model),
                                serde_json::Value::Null,
                            ]
                        } else {
                            builds::reference_equipment::planned_sets(&model)
                        };
                        if !chosen.is_reference() && model["_equipment_plan_set_ii"].is_object() {
                            sets[1] = model["_equipment_plan_set_ii"].clone();
                        }
                        filter_model["_filter_planned_sets"] = serde_json::json!(sets);
                        filter_model["_filter_build_id"] = serde_json::json!(chosen.id);
                        filter_model["_filter_reviewed_snapshot"] =
                            serde_json::json!(!chosen.is_reference());
                        filter_model["_filter_checked_crafts"] =
                            serde_json::json!(!chosen.is_reference());
                    }
                    *filter_active.borrow_mut() = filter_model;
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
                        campaign_target.replace(None);
                        replace_page(&ov, &scrolled(&import_reference::overview(&model)));
                        replace_page(&eq, &import_reference::equipment(&model));
                        replace_page(&sk, &import_reference::skills(&model));
                        if !preserve_tree {
                            replace_page(
                                &tr,
                                &passive(
                                    &p,
                                    &model,
                                    store.clone(),
                                    persistent.then_some(&chosen),
                                    after_route,
                                    None,
                                    graph_view.clone(),
                                ),
                            );
                        }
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
                        campaign_target.replace(None);
                        let (active, release, build_id) =
                            (filter_active.clone(), p.clone(), chosen.id);
                        let change = Rc::new(move |w: &builds::drafts::Workspace| {
                            *active.borrow_mut() =
                                workspace_view::filter_target_items(w, &release, build_id);
                        });
                        match workspace_view::Controller::open_with_view(
                            &chosen,
                            &p,
                            store.clone(),
                            change,
                            draft_skill_view.clone(),
                        ) {
                            Ok(controller) => {
                                *filter_active.borrow_mut() = workspace_view::filter_target_items(
                                    &controller.snapshot(),
                                    &p,
                                    chosen.id,
                                );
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
                                let campaign_refresh =
                                    Rc::new(std::cell::OnceCell::<std::rc::Weak<dyn Fn()>>::new());
                                let on_campaign: campaign_view::Changed = {
                                    let refresh = campaign_refresh.clone();
                                    Rc::new(move |_| {
                                        if let Some(f) =
                                            refresh.get().and_then(std::rc::Weak::upgrade)
                                        {
                                            f();
                                        }
                                    })
                                };
                                replace_page(
                                    &ov,
                                    &workspace_view::overview(
                                        &chosen,
                                        controller.clone(),
                                        [
                                            follow("equipment", "Open Equipment"),
                                            follow("skills", "Open Skill Gems"),
                                            follow("tree", "Open Passive Tree"),
                                            follow("gear-diff", "Equipment Diff"),
                                        ],
                                        {
                                            let stack = stack.downgrade();
                                            Rc::new(move |slot| {
                                                if let Some(stack) = stack.upgrade() {
                                                    workspace_view::inline_equipment::edit_from_overview(&stack, "planned", 0, slot);
                                                }
                                            })
                                        },
                                        passive_view::HubAccess {
                                            store: store.clone(),
                                            build: chosen.clone(),
                                            changed: on_campaign.clone(),
                                        },
                                        &campaign_refresh,
                                        overview_slots
                                            .borrow_mut()
                                            .entry(chosen.id)
                                            .or_default()
                                            .clone(),
                                    ),
                                );
                                replace_page(
                                    &eq,
                                    &workspace_view::inline_equipment::page_with_state(
                                        chosen.clone(),
                                        controller.clone(),
                                        None,
                                        None,
                                        equipment_view.clone(),
                                    ),
                                );
                                let skills = gtk::Notebook::new();
                                skills.set_vexpand(true);
                                skills.append_page(
                                    &workspace_view::skills(controller.clone()),
                                    Some(&gtk::Label::new(Some("Skill Gems"))),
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
                                        Some(controller.clone()),
                                        TreeEvents {
                                            campaign_saved: on_campaign,
                                            route_saved: Rc::new(|_| {}),
                                            graph_view: graph_view.clone(),
                                        },
                                    ),
                                );
                                replace_page(
                                    &minions,
                                    &workspace_view::minions(controller.clone()),
                                );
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
                    // Presentation state is independent of permission to edit a snapshot.
                    let skill_view = snapshot_skill_views
                        .borrow_mut()
                        .entry(chosen.id)
                        .or_default()
                        .clone();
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
                            let capture = {
                                let capture_id = source.id;
                                use builds::captured_gems::WeaponSet;
                                let sets = store
                                    .captured_gem_groups(capture_id, WeaponSet::I)
                                    .and_then(|a| {
                                        store
                                            .captured_gem_groups(capture_id, WeaponSet::II)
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
                                                    capture_id,
                                                    set,
                                                    &expected[usize::from(set == WeaponSet::II)],
                                                    target,
                                                    id,
                                                    level,
                                                )
                                                .map_err(|e| e.to_string())?;
                                            let source = store
                                                .list()
                                                .map_err(|e| e.to_string())?
                                                .into_iter()
                                                .find(|build| {
                                                    build.id == capture_id && !build.archived
                                                })
                                                .ok_or("This build is no longer available.")?;
                                            resume.set(Some(set));
                                            change(source, false);
                                            Ok(())
                                        }),
                                    }
                                })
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
                    let campaign_ui = SnapshotCampaignUi {
                        host: ov.downgrade(),
                        stack: stack.downgrade(),
                        model: live_model,
                        ledger: recorded,
                        gems: Rc::new(RefCell::new(gem_action.clone())),
                        skill_view: skill_view.clone(),
                        store: store.clone(),
                        build: chosen.clone(),
                        persistent,
                    };
                    campaign_ui.render(false);
                    campaign_target.replace(Some((chosen.id, campaign_ui.changed())));
                    let skill_host = vertical(0);
                    replace_page(
                        &skill_host,
                        &build_view::skills(&model, gem_action.clone(), skill_view),
                    );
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
                            let (d, m, view, before) = (
                                diff.downgrade(),
                                minions.downgrade(),
                                skill_host.downgrade(),
                                capture.clone(),
                            );
                            let campaign_ui = campaign_ui.clone();
                            let progress = progress_host.downgrade();
                            let editor = gem_editor.clone();
                            let (projection_store, release) = (store.clone(), p.clone());
                            let updated: gear_roll_editor::Recalculate = Rc::new(move |changed| {
                                let mut v = changed.model(calc::planned());
                                projection_store
                                    .overlay_passives(&changed, &release, &mut v)
                                    .map_err(|e| {
                                        format!("Saved, but calculations were not refreshed: {e}")
                                    })?;
                                let gem_action = editor(&changed);
                                campaign_ui.model.replace(v.clone());
                                campaign_ui.gems.replace(gem_action.clone());
                                campaign_ui.render(false);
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
                                    replace_page(&m, &minions_view::page_for_source(&v, &release));
                                }
                                if let Some(sk) = view.upgrade() {
                                    replace_page(
                                        &sk,
                                        &build_view::skills(
                                            &v,
                                            gem_action,
                                            campaign_ui.skill_view.clone(),
                                        ),
                                    );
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
                                Ok(())
                            });
                            Some(gear_roll_editor::Edit {
                                store: store.clone(),
                                build: shared,
                                updated,
                            })
                        } else {
                            None
                        };
                        let reference_tools =
                            equipment::page(&p, &model, persistent.then(|| store.clone()), edit);
                        if let Some((controller, references)) = equipment_refs {
                            replace_page(
                                &eq,
                                &workspace_view::inline_equipment::page_with_state(
                                    chosen.clone(),
                                    controller,
                                    Some(references),
                                    Some(reference_tools),
                                    equipment_view.clone(),
                                ),
                            );
                        } else {
                            replace_page(&eq, &reference_tools);
                        }
                        if chosen.id == 0 {
                            replace_page(
                                &diff,
                                &gear_diff::page(
                                    projected_capture.as_ref().unwrap_or(&capture),
                                    &model,
                                ),
                            );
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
                    replace_page(&minions, &minions_view::page_for_source(&model, &p));
                    if !preserve_tree {
                        let on_campaign: campaign_view::Changed = {
                            let latest = campaign_target.clone();
                            let id = chosen.id;
                            Rc::new(move |ledger| {
                                let handler = latest
                                    .borrow()
                                    .as_ref()
                                    .filter(|(active, _)| *active == id)
                                    .map(|(_, f)| f.clone());
                                if let Some(handler) = handler {
                                    handler(ledger);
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
                                None,
                                TreeEvents {
                                    campaign_saved: on_campaign,
                                    route_saved: after_route,
                                    graph_view: graph_view.clone(),
                                },
                            ),
                        );
                    }
                    if open {
                        stack.set_visible_child_name("overview");
                    }
                })
            };
            *dispatch.borrow_mut() = Some(Rc::downgrade(&change));
            {
                let store = store.clone();
                let dispatch = Rc::downgrade(&change);
                stack.connect_visible_child_name_notify(move |stack| {
                    if stack.visible_child_name().as_deref() != Some("equipment")
                        && let Some(id) = deferred_equipment_refresh.take()
                        && let Ok(build) = store.active_build()
                        && build.id == id
                        && let Some(dispatch) = dispatch.upgrade()
                    {
                        keep_tree.set(true);
                        dispatch(build, false);
                        return;
                    }
                    if stack.visible_child_name().as_deref() == Some("tree") {
                        return;
                    }
                    if let Some(id) = deferred_tree_refresh.take()
                        && let Ok(build) = store.active_build()
                        && build.id == id
                        && let Some(dispatch) = dispatch.upgrade()
                    {
                        keep_tree.set(true);
                        dispatch(build, false);
                    }
                });
            }

            let (library, refresh_library) = build_home::page_with_refresh(
                win,
                p,
                store.clone(),
                persistent,
                &warning,
                change.clone(),
            );
            stack.add_titled(&library, Some("builds"), "Builds");
            if watcher.is_some() || reconnect {
                let (window, root, navigation, context) = (
                    win.downgrade(),
                    outer.downgrade(),
                    stack.downgrade(),
                    context.downgrade(),
                );
                let change = Rc::downgrade(&change);
                let store = store.clone();
                let mut pending = std::collections::BTreeSet::new();
                gtk::glib::timeout_add_local(std::time::Duration::from_millis(150), move || {
                    let (Some(window), Some(root), Some(stack), Some(change), Some(context)) = (
                        window.upgrade(),
                        root.upgrade(),
                        navigation.upgrade(),
                        change.upgrade(),
                        context.upgrade(),
                    ) else {
                        return gtk::glib::ControlFlow::Break;
                    };
                    if window.child().as_ref() != Some(root.upcast_ref()) {
                        return gtk::glib::ControlFlow::Break;
                    }
                    if reconnect {
                        match store.watch_build_updates() {
                            Ok(Some(observer)) => {
                                watcher = Some(observer);
                                reconnect = false;
                                // Recover any commit that occurred while the observer was unavailable.
                                pending.insert(rendered_id.get());
                            }
                            Ok(None) => return gtk::glib::ControlFlow::Break,
                            Err(_) => {
                                context.set_tooltip_text(Some("Agent synchronization is waiting for the saved-build database. Retrying automatically."));
                                return gtk::glib::ControlFlow::Continue;
                            }
                        }
                    }
                    if let Some(observer) = watcher.as_mut()
                        && let Ok(ids) = observer.poll()
                    {
                        pending.extend(ids);
                    }
                    if pending.is_empty() {
                        return gtk::glib::ControlFlow::Continue;
                    }
                    // Read the active build only after a committed transaction.
                    // A concurrent writer lock defers the update, not the receipt.
                    let Ok(active) = store.active_build() else {
                        return gtk::glib::ControlFlow::Continue;
                    };
                    if pending.contains(&active.id) || active.id != rendered_id.get() {
                        let same = active.id == rendered_id.get();
                        let resume = same.then(|| PageResume::capture(&stack)).flatten();
                        change(active, false);
                        if let Some(resume) = resume {
                            resume.restore(&stack);
                        }
                        context.set_text(&format!(
                            "{}  ·  Agent changes synchronized",
                            context.text()
                        ));
                    }
                    if stack.visible_child_name().as_deref() == Some("builds") {
                        refresh_library();
                    }
                    pending.clear();
                    gtk::glib::ControlFlow::Continue
                });
            }
            stack.add_titled(&overview_slot, Some("overview"), "Overview");
            stack.add_titled(&equipment_slot, Some("equipment"), "Equipment");
            stack.add_titled(&diff_slot, Some("gear-diff"), "Gear Diff");
            stack.add_titled(&skills_slot, Some("skills"), "Skill Gems");
            stack.add_titled(&minion_slot, Some("minions"), "Minions");
            {
                let w = win.downgrade();
                let release = p.to_owned();
                let baseline = baseline.to_owned();
                let store = persistent.then(|| store.clone());
                let open_archive = preview_page == Some("patch-archive");
                deferred_page(&stack, "codex", "Codex", move || {
                    let _phase = startup_timing::phase("construct_codex");
                    let win = w.upgrade()?;
                    let codex = gtk::Notebook::new();
                    codex.set_vexpand(true);
                    codex.append_page(
                        &codex_view::page(&release),
                        Some(&gtk::Label::new(Some("Game data"))),
                    );
                    let activated: Rc<dyn Fn(PathBuf)> = {
                        let baseline = baseline.clone();
                        Rc::new(move |installed| {
                            let (w, baseline, store) = (w.clone(), baseline.clone(), store.clone());
                            gtk::glib::idle_add_local_once(move || {
                                if let Some(w) = w.upgrade() {
                                    render_window(
                                        &w,
                                        &installed,
                                        &baseline,
                                        false,
                                        Some("patch-archive"),
                                        gamepad_enabled,
                                        store,
                                    );
                                } else {
                                    options_view::finish_catalog_transition();
                                }
                            });
                        })
                    };
                    codex.append_page(
                        &scrolled(&patch_view::page(&win, &release, &baseline, activated)),
                        Some(&gtk::Label::new(Some("Patch archive"))),
                    );
                    codex.append_page(
                        &data_audit_view::page(&win, &baseline),
                        Some(&gtk::Label::new(Some("Catalog audit"))),
                    );
                    codex.append_page(
                        &class_layout_view::page(&release),
                        Some(&gtk::Label::new(Some("Class layouts"))),
                    );
                    codex.append_page(
                        &spectre_view::page(),
                        Some(&gtk::Label::new(Some("Spectres"))),
                    );
                    if open_archive {
                        codex.set_current_page(Some(1));
                    }
                    Some(codex)
                });
            }
            stack.add_titled(&tree_slot, Some("tree"), "Passive Tree");
            {
                let release = p.to_owned();
                deferred_page(&stack, "crafting", "Crafting", move || {
                    let _phase = startup_timing::phase("construct_crafting");
                    let crafting = gtk::Notebook::new();
                    crafting.set_vexpand(true);
                    crafting.append_page(
                        &crafting_view::page(&release),
                        Some(&gtk::Label::new(Some("Currency workbench"))),
                    );
                    crafting.append_page(
                        &craft_page(&release),
                        Some(&gtk::Label::new(Some("Raw affix pool"))),
                    );
                    Some(crafting)
                });
            }
            stack.add_titled(
                &filter_view::page(win, p, filter_active),
                Some("loot-filters"),
                "Loot Filters",
            );
            outer.append(&context);
            let change_phase = startup_timing::phase("build_active_workspace");
            change(current, false);
            drop(change_phase);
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
    navigation::keyboard(&outer, &stack);
    if gamepad_enabled {
        outer.append(&navigation::gamepad(win, &stack));
    }
    let preview_page = preview_page.map(|page| {
        if page == "patch-archive" {
            "codex"
        } else {
            page
        }
    });
    if let Some(page) = preview_page.filter(|p| stack.child_by_name(p).is_some()) {
        stack.set_visible_child_name(page);
    }
    win.set_child(Some(&outer));
    options_view::finish_catalog_transition();
    drop(compose_phase);
    startup_timing::window(win, &stack);
    win.present();
    if smoke_mode {
        let step = Rc::new(Cell::new(0));
        let win = win.clone();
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
    startup_timing::start();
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
    let verify_data = std::env::args_os().skip(1).any(|x| x == "--verify-data");
    let p = std::env::var_os("DEMON_DATA_DIR")
        .map(PathBuf::from)
        .unwrap_or_else(catalog::default_release);
    if smoke_mode || verify_data {
        if let Err(e) = smoke(&p) {
            eprintln!("{e}");
            return std::process::ExitCode::FAILURE;
        }
        if verify_data && !smoke_mode {
            return std::process::ExitCode::SUCCESS;
        }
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
    #[test]
    #[ignore = "requires isolated native GTK Wayland and compiled MCP sibling"]
    fn native_live_mcp_commits_refresh_open_build_without_navigation() {
        use serde_json::{Value, json};
        use std::{
            io::{BufRead, BufReader, Write},
            process::{Child, Command, Stdio},
            time::{Duration, Instant},
        };
        struct Agent {
            child: Child,
            read: BufReader<std::process::ChildStdout>,
            write: std::process::ChildStdin,
            seq: u64,
        }
        impl Agent {
            fn rpc(&mut self, method: &str, params: Value) -> Value {
                self.seq += 1;
                writeln!(
                    self.write,
                    "{}",
                    json!({"jsonrpc":"2.0","id":self.seq,"method":method,"params":params})
                )
                .unwrap();
                self.write.flush().unwrap();
                let mut line = String::new();
                self.read.read_line(&mut line).unwrap();
                serde_json::from_str(&line).unwrap()
            }
            fn call(&mut self, name: &str, args: Value) -> Value {
                let v = self.rpc("tools/call", json!({"name":name,"arguments":args}));
                assert!(
                    !v["result"]["isError"].as_bool().unwrap_or(false) && v.get("error").is_none(),
                    "{v}"
                );
                v["result"]["structuredContent"].clone()
            }
            fn edit(&mut self, id: i64, ops: Value) {
                let b = self.call("get_build", json!({"build_id":id}));
                let v = self.call(
                    "propose_build_edits",
                    json!({"build_id":id,"expected":b["expect"],"ops":ops}),
                );
                assert_eq!(v["proposal"]["status"], "applied", "{v}");
            }
        }
        impl Drop for Agent {
            fn drop(&mut self) {
                let _ = self.child.kill();
                let _ = self.child.wait();
            }
        }
        gtk::init().unwrap();
        let dir = std::env::temp_dir().join(format!("exile-ui-live-mcp-{}", std::process::id()));
        std::fs::create_dir(&dir).unwrap();
        let dbpath = dir.join("builds-v1.sqlite");
        let release = catalog::default_release();
        let db = Rc::new(builds::Store::open(&dbpath).unwrap());
        let active = db
            .create("Live MCP Magus QA", "Witch", "Infernalist", true)
            .unwrap();
        let inactive = db
            .create("Inactive MCP QA", "Witch", "Lich", false)
            .unwrap();
        db.select(active.id).unwrap();
        let app = gtk::Application::builder()
            .application_id("io.exileloom.live.sync.qa")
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
        let win = app.active_window().unwrap();
        let root = win.child().unwrap();
        let stack = find(&root, |w| {
            w.downcast_ref::<gtk::Stack>()
                .is_some_and(|s| s.child_by_name("builds").is_some())
        })
        .and_downcast::<gtk::Stack>()
        .unwrap();
        let wait = |name: &str| {
            let deadline = Instant::now() + Duration::from_secs(8);
            loop {
                settle();
                if let Some(w) = mapped_named(&root, name) {
                    break w;
                }
                assert!(Instant::now() < deadline, "missing visible widget {name}");
            }
        };
        let contains = |w: &gtk::Widget, s: &str| {
            find(w, |w| {
                w.downcast_ref::<gtk::Label>()
                    .is_some_and(|l| l.text().contains(s))
            })
            .is_some()
        };
        let selected = wait("skill-group-2")
            .downcast::<gtk::ToggleButton>()
            .unwrap();
        selected.set_active(true);
        assert!(!contains(&wait("skill-support-2-3"), "Shock Conduction II"));
        let binary = std::env::current_exe()
            .unwrap()
            .parent()
            .unwrap()
            .parent()
            .unwrap()
            .join("demon-planner-mcp");
        let mut child = Command::new(binary)
            .arg("--release")
            .arg(&release)
            .arg("--builds-db")
            .arg(&dbpath)
            .arg("--auto-approve")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .unwrap();
        let mut agent = Agent {
            read: BufReader::new(child.stdout.take().unwrap()),
            write: child.stdin.take().unwrap(),
            child,
            seq: 0,
        };
        agent.rpc("initialize",json!({"protocolVersion":"2025-11-25","capabilities":{},"clientInfo":{"name":"native live refresh QA","version":"1"}}));
        writeln!(
            agent.write,
            "{}",
            json!({"jsonrpc":"2.0","method":"notifications/initialized","params":{}})
        )
        .unwrap();
        agent.write.flush().unwrap();
        // A commit on an inactive build must not destroy the live editor.
        agent.edit(inactive.id, json!([{"op":"set_level","level":10}]));
        let deadline = Instant::now() + Duration::from_millis(650);
        while Instant::now() < deadline {
            settle();
        }
        assert_eq!(
            wait("skill-group-2"),
            selected.clone().upcast::<gtk::Widget>()
        );
        let support = builds::gem_picker::candidates(
            &active.model(calc::planned()),
            builds::gem_picker::Target {
                group: 2,
                socket: Some(3),
            },
            "Shock Conduction II",
        )
        .into_iter()
        .find(|r| r.name == "Shock Conduction II")
        .unwrap();
        agent.edit(active.id,json!([{"op":"set_support","group":2,"socket":3,"support_id":support.id,"source":"planned"},{"op":"set_item_sockets","slot":"mainHand","source":"planned","weapon_set":1,"sockets":[{"state":"filled","id":"Metadata/Items/SoulCores/RuneEnhanceGreater"}]}]));
        let start = Instant::now();
        while !contains(&wait("skill-support-2-3"), "Shock Conduction II") {
            settle();
            assert!(
                start.elapsed() < Duration::from_secs(8),
                "MCP support not painted"
            );
        }
        assert!(
            contains(&wait("skill-group-0"), "27,844.20"),
            "calculated player DPS did not refresh with the socket"
        );
        println!("Live skill refresh: {} ms", start.elapsed().as_millis());
        assert_eq!(stack.visible_child_name().as_deref(), Some("skills"));
        assert!(
            wait("skill-group-2")
                .downcast::<gtk::ToggleButton>()
                .unwrap()
                .is_active()
        );
        stack.set_visible_child_name("equipment");
        let slot = wait("overview-slot-head")
            .downcast::<gtk::ToggleButton>()
            .unwrap();
        slot.emit_clicked();
        assert!(slot.is_active());
        assert!(mapped_named(&root, "overview-sockets-head").is_none());
        agent.edit(active.id,json!([{"op":"set_item_sockets","slot":"helmet","source":"planned","weapon_set":1,"sockets":[{"state":"filled","id":"Metadata/Items/SoulCores/RuneEnhanceGreater"}]}]));
        let start = Instant::now();
        let sockets = wait("overview-sockets-head");
        assert!(find(&sockets, |w| w.widget_name() == "item-socket-1").is_some());
        println!("Live equipment refresh: {} ms", start.elapsed().as_millis());
        assert_eq!(stack.visible_child_name().as_deref(), Some("equipment"));
        assert!(
            wait("overview-slot-head")
                .downcast::<gtk::ToggleButton>()
                .unwrap()
                .is_active()
        );
        // A manually approved proposal committed on the UI's own store must
        // use the same observer, without relying on navigating to Builds.
        let b = agent.call("get_build", json!({"build_id":active.id}));
        let spec=builds::proposals::parse_spec("propose_build_edits",&json!({"build_id":active.id,"expected":b["expect"],"ops":[{"op":"set_item_sockets","slot":"gloves","source":"planned","weapon_set":1,"sockets":[{"state":"filled","id":"Metadata/Items/SoulCores/RuneEnhanceGreater"}]}]})).unwrap();
        let doc = builds::proposals::submit(
            &db,
            &dbpath,
            &release,
            &spec,
            "native sync owner approval test",
        )
        .unwrap();
        let proposal = doc["id"].as_str().unwrap();
        builds::proposals::decide(&builds::proposals::inbox_dir(&dbpath), proposal, true, None)
            .unwrap();
        builds::proposals::apply(&db, &dbpath, &release, proposal).unwrap();
        assert!(
            find(&wait("overview-sockets-gloves"), |w| w.widget_name()
                == "item-socket-1")
            .is_some()
        );
        assert_eq!(stack.visible_child_name().as_deref(), Some("equipment"));
        assert!(
            wait("overview-slot-head")
                .downcast::<gtk::ToggleButton>()
                .unwrap()
                .is_active()
        );
        // Refresh the actual visible passive graph, retaining its camera.
        stack.set_visible_child_name("tree");
        let canvas = wait("passive-tree-canvas");
        let zoom_in = find(&root, |w| {
            w.is_mapped()
                && w.downcast_ref::<gtk::Button>()
                    .is_some_and(|b| b.label().as_deref() == Some("Zoom in"))
        })
        .and_downcast::<gtk::Button>()
        .unwrap();
        zoom_in.emit_clicked();
        settle();
        let zoom = wait("passive-tree-zoom")
            .downcast::<gtk::Label>()
            .unwrap()
            .text();
        agent.edit(active.id, json!([{"op":"set_budget","points":122}]));
        let start = Instant::now();
        while wait("passive-tree-canvas") == canvas {
            settle();
            assert!(
                start.elapsed() < Duration::from_secs(8),
                "MCP route did not refresh"
            );
        }
        assert_eq!(stack.visible_child_name().as_deref(), Some("tree"));
        let until = Instant::now() + Duration::from_secs(3);
        while wait("passive-tree-zoom")
            .downcast::<gtk::Label>()
            .unwrap()
            .text()
            != zoom
        {
            settle();
            assert!(
                Instant::now() < until,
                "passive camera reverted instead of retaining zoom"
            );
        }
        assert_eq!(db.load_route(active.id).unwrap().unwrap().1["budget"], 122);
        println!("Live route refresh: {} ms", start.elapsed().as_millis());
        assert_eq!(db.active().unwrap(), active.id);
        // The same observer and dispatch also update an ordinary editable draft,
        // including an agent-selected active build, not only Magus snapshots.
        agent.edit(inactive.id, json!([{"op":"select_build"}]));
        let until = Instant::now() + Duration::from_secs(8);
        while !wait("active-build-context")
            .downcast::<gtk::Label>()
            .unwrap()
            .text()
            .contains("Inactive MCP QA")
        {
            settle();
            assert!(Instant::now() < until);
        }
        assert_eq!(db.active().unwrap(), inactive.id);
        stack.set_visible_child_name("skills");
        wait("draft-empty-main-0");
        agent.edit(inactive.id,json!([{"op":"set_gem","group":0,"gem_id":"Metadata/Items/Gem/SkillGemEntangle","level":1,"source":"planned"}]));
        let start = Instant::now();
        assert!(contains(&wait("draft-main-gem-0"), "Entangle"));
        assert_eq!(stack.visible_child_name().as_deref(), Some("skills"));
        println!(
            "Live ordinary-draft refresh: {} ms",
            start.elapsed().as_millis()
        );

        // Draft Overview selection is persistent UI state, not an edit request.
        // Clicking legitimately opens Equipment, but restoring after MCP must not.
        stack.set_visible_child_name("overview");
        wait("overview-slot-head")
            .downcast::<gtk::ToggleButton>()
            .unwrap()
            .emit_clicked();
        assert_eq!(stack.visible_child_name().as_deref(), Some("equipment"));
        stack.set_visible_child_name("overview");
        let before = wait("overview-slot-head")
            .downcast::<gtk::ToggleButton>()
            .unwrap();
        assert!(before.is_active());
        agent.edit(inactive.id, json!([{"op":"set_level","level":20}]));
        let until = Instant::now() + Duration::from_secs(8);
        loop {
            settle();
            assert_eq!(
                stack.visible_child_name().as_deref(),
                Some("overview"),
                "Restoring the Overview selection must never navigate"
            );
            if let Some(after) =
                mapped_named(&root, "overview-slot-head").and_downcast::<gtk::ToggleButton>()
                && after != before
            {
                assert!(after.is_active());
                assert!(contains(&root, "Saved character level: 20"));
                break;
            }
            assert!(
                Instant::now() < until,
                "Overview did not refresh after the MCP commit"
            );
        }

        drop(agent);
        win.close();
        drop(db);
        std::fs::remove_dir_all(&dir).unwrap();
    }
    #[test]
    #[ignore = "requires an isolated native GTK display"]
    fn native_lazy_codex_and_crafting_keep_navigation_and_first_use_state() {
        gtk::init().unwrap();
        let data = catalog::default_release();
        let app = gtk::Application::builder()
            .application_id("io.github.demonmagus.DeferredPagesQA")
            .flags(gtk::gio::ApplicationFlags::NON_UNIQUE)
            .build();
        app.register(None::<&gtk::gio::Cancellable>).unwrap();
        let store = Rc::new(builds::Store::memory().unwrap());
        let win = planner_window(&app);
        render_window(
            &win,
            &data,
            &data,
            false,
            Some("builds"),
            false,
            Some(store.clone()),
        );
        let stack = find(win.upcast_ref(), |w| {
            w.downcast_ref::<gtk::Stack>()
                .is_some_and(|s| s.child_by_name("builds").is_some())
        })
        .unwrap()
        .downcast::<gtk::Stack>()
        .unwrap();
        let codex = stack.child_by_name("codex").unwrap();
        let craft = stack.child_by_name("crafting").unwrap();
        assert!(codex.first_child().is_none());
        assert!(craft.first_child().is_none());
        let navigate = |title| {
            find(win.upcast_ref(), |w| {
                w.downcast_ref::<gtk::Button>()
                    .is_some_and(|b| b.label().as_deref() == Some(title))
            })
            .unwrap()
            .downcast::<gtk::Button>()
            .unwrap()
            .emit_clicked();
            settle();
        };
        let build_page = stack.child_by_name("builds").unwrap();
        let from = build_page.first_child().unwrap();
        let target = "Metadata/Items/Weapons/OneHandWeapons/Wands/FourWand2";
        codex_view::open_item_from_widget(&from, target);
        assert_eq!(stack.visible_child_name().as_deref(), Some("codex"));
        let query = find(&codex, |w| w.widget_name() == "codex-query")
            .unwrap()
            .downcast::<gtk::SearchEntry>()
            .unwrap();
        assert_eq!(query.text(), target);
        assert!(craft.first_child().is_none());
        navigate("Crafting");
        assert_eq!(stack.visible_child_name().as_deref(), Some("crafting"));
        let book = craft
            .first_child()
            .unwrap()
            .downcast::<gtk::Notebook>()
            .unwrap();
        assert_eq!(book.n_pages(), 2);
        assert!(find(craft.upcast_ref(), |w| w.widget_name() == "craft-item-card").is_some());
        book.set_current_page(Some(1));
        navigate("Builds");
        navigate("Crafting");
        assert_eq!(craft.first_child().as_ref(), Some(book.upcast_ref()));
        assert_eq!(book.current_page(), Some(1));
        navigate("Codex");
        assert_eq!(query.text(), target);
        assert!(
            find(&codex, |w| w.widget_name() == "codex-query")
                .is_some_and(|w| w == query.clone().upcast::<gtk::Widget>())
        );
        win.close();
        let win = planner_window(&app);
        render_window(
            &win,
            &data,
            &data,
            false,
            Some("patch-archive"),
            false,
            Some(store),
        );
        let archive = find(win.upcast_ref(), |w| {
            w.downcast_ref::<gtk::Stack>()
                .is_some_and(|s| s.visible_child_name().as_deref() == Some("codex"))
        })
        .unwrap()
        .downcast::<gtk::Stack>()
        .unwrap()
        .child_by_name("codex")
        .unwrap();
        assert_eq!(
            archive
                .first_child()
                .unwrap()
                .downcast::<gtk::Notebook>()
                .unwrap()
                .current_page(),
            Some(1)
        );
        win.close();
    }

    #[test]
    #[ignore = "requires live GGG patch-version server and mirror in disposable Wayland profile"]
    fn native_live_patch_pull_stages_verified_source_sqlite_modules() {
        gtk::init().unwrap();
        let data =
            PathBuf::from(std::env::var_os("XDG_DATA_HOME").expect("disposable XDG_DATA_HOME"));
        assert!(data.starts_with(std::env::temp_dir()));
        let archive = patches::store::path().unwrap();
        assert!(!archive.exists());
        let version = patches::client_source::official_version().unwrap();
        // A prior live Pull can be interrupted after the verified source
        // archive and index have been acquired. In this explicit disposable
        // test mode, replay those actual bytes, never a synthetic catalog.
        if let Some(fixture) =
            std::env::var_os("EXILE_QA_REPLAY_ACQUIRED_SOURCE").map(PathBuf::from)
        {
            use sha2::{Digest, Sha256};
            let sha = |bytes: &[u8]| format!("{:x}", Sha256::digest(bytes));
            let manifest_bytes = std::fs::read(fixture.join("manifest.json")).unwrap();
            let m: serde_json::Value = serde_json::from_slice(&manifest_bytes).unwrap();
            assert_eq!(m["gameVersion"], version);
            let archive_name = m["archive"]["path"].as_str().unwrap();
            let bytes = std::fs::read(fixture.join(archive_name)).unwrap();
            let release = patches::client_source::SourceRelease {
                version: version.clone(),
                archive: archive_name.into(),
                bytes: bytes.len() as u64,
                sha256: sha(&bytes),
                manifest_sha256: sha(&manifest_bytes),
            };
            assert_eq!(m["archive"]["sha256"], release.sha256);
            patches::source_tables::read_verified(&release, &manifest_bytes, &bytes).unwrap();
            let root = data.join("demon-magus/patch-source-data");
            let destination = patches::client_source::source_directory(&root, &release).unwrap();
            std::fs::create_dir_all(&destination).unwrap();
            std::fs::write(destination.join("manifest.json"), &manifest_bytes).unwrap();
            std::fs::write(destination.join(archive_name), &bytes).unwrap();
            // The independently acquired reference HTML belongs to the
            // identical exact current archive, not an earlier patch.
            if let Ok(expected) =
                std::fs::read_to_string(fixture.join("reference-source.archive.sha256"))
            {
                assert_eq!(expected.trim(), release.sha256);
                let reference_root = fixture.join("unique-references");
                let target = destination.join("unique-references");
                std::fs::create_dir_all(&target).unwrap();
                for r in std::fs::read_dir(reference_root).unwrap() {
                    let r = r.unwrap();
                    assert!(r.file_type().unwrap().is_dir());
                    let to = target.join(r.file_name());
                    std::fs::create_dir(&to).unwrap();
                    for f in std::fs::read_dir(r.path()).unwrap() {
                        let f = f.unwrap();
                        assert!(f.file_type().unwrap().is_file());
                        std::fs::copy(f.path(), to.join(f.file_name())).unwrap();
                    }
                }
            }
            let index = &m["source"]["index"];
            let hash = index["sha256"].as_str().unwrap();
            let relative = PathBuf::from("art-index-cache")
                .join(&version)
                .join(format!("{hash}.bin"));
            let index_bytes = std::fs::read(fixture.join(&relative)).unwrap();
            assert_eq!(sha(&index_bytes), hash);
            assert_eq!(index_bytes.len() as u64, index["bytes"].as_u64().unwrap());
            std::fs::create_dir_all(root.join(&relative).parent().unwrap()).unwrap();
            std::fs::write(root.join(relative), index_bytes).unwrap();
            let receipts = root.join("direct-acquisition-receipts");
            std::fs::create_dir_all(&receipts).unwrap();
            std::fs::write(
                receipts.join(format!("{version}.json")),
                serde_json::to_vec(&serde_json::json!({
                    "schema":1,"version":version,"archive_sha256":release.sha256,
                    "manifest_sha256":release.manifest_sha256,"archive_bytes":release.bytes,
                    "index_sha256":hash,"binary_sha256":m["source"]["binary_sha256"],
                    "schema_sha256":m["source"]["schema_sha256"]
                }))
                .unwrap(),
            )
            .unwrap();
            println!(
                "REPLAY MODE: actual independently acquired direct CDN data and exact index; live source resume will reverify current version, ETag and all bytes."
            );
        }
        let expect_direct = cfg!(target_arch = "x86_64")
            || patches::direct_source::bundled_companion()
                .unwrap()
                .is_some();
        let app = gtk::Application::builder()
            .application_id("io.github.demonmagus.LivePatchSourceQA")
            .flags(gtk::gio::ApplicationFlags::NON_UNIQUE)
            .build();
        app.register(None::<&gtk::gio::Cancellable>).unwrap();
        let win = planner_window(&app);
        let pin = catalog::default_release();
        let selected = Rc::new(RefCell::new(Vec::<PathBuf>::new()));
        let observed = selected.clone();
        let panel = crate::patch_view::page(
            &win,
            &pin,
            &pin,
            Rc::new(move |path| observed.borrow_mut().push(path)),
        );
        let db = Rc::new(builds::Store::memory().unwrap());
        let profile = db
            .create("Source activation fixture", "Witch", "Infernalist", false)
            .unwrap();
        db.select(profile.id).unwrap();
        let saved = db.export_backup(profile.id).unwrap();
        win.set_child(Some(&scrolled(&panel)));
        win.present();
        let button = |label: &str| {
            find(&panel.clone().upcast(), |w| {
                w.downcast_ref::<gtk::Button>()
                    .is_some_and(|b| b.label().as_deref() == Some(label))
            })
            .unwrap()
            .downcast::<gtk::Button>()
            .unwrap()
        };
        button("Pull patch notes").emit_clicked();
        let end = std::time::Instant::now()
            + std::time::Duration::from_secs(if expect_direct { 1800 } else { 240 });
        let status = loop {
            settle();
            if let Some(label) = find(&panel.clone().upcast(), |w| {
                w.downcast_ref::<gtk::Label>().is_some_and(|l| {
                    l.text().contains("official notes pulled:")
                        && (l.text().contains("GGG live client")
                            || l.text().contains("Versioned game-data source unavailable"))
                })
            }) {
                break label.downcast::<gtk::Label>().unwrap().text().to_string();
            }
            assert!(
                std::time::Instant::now() < end,
                "Live patch pull never reported the verified source stages"
            );
        };
        println!("LIVE SOURCE UI: {status}");
        if expect_direct {
            assert!(
                status.contains("Direct official CDN"),
                "Pinned direct provider failed: {status}"
            );
        }
        if status.contains("Versioned game-data source unavailable") {
            assert!(
                status.contains(&version),
                "Must accurately report the actual detected client version"
            );
            assert!(
                !button("Apply").is_sensitive(),
                "Never apply earlier data when the current source is missing"
            );
            assert!(!data.join("demon-magus/active-game-data").exists());
            assert!(
                archive.exists(),
                "Official patch notes should still be archived"
            );
            win.close();
            return;
        }
        let version_dir = data.join("demon-magus/patch-source-data").join(&version);
        let child_dirs = |root: &std::path::Path| {
            std::fs::read_dir(root)
                .unwrap()
                .filter_map(|e| e.ok())
                .filter(|e| e.file_type().is_ok_and(|t| t.is_dir()))
                .map(|e| e.path())
                .collect::<Vec<_>>()
        };
        let archives = child_dirs(&version_dir);
        let [archive] = archives.as_slice() else {
            panic!("Exactly one source archive identity expected");
        };
        let manifests = child_dirs(archive);
        let [manifest] = manifests.as_slice() else {
            panic!("Exactly one source manifest identity expected");
        };
        let source: serde_json::Value =
            serde_json::from_slice(&std::fs::read(manifest.join("manifest.json")).unwrap())
                .unwrap();
        assert_eq!(source["gameVersion"], version);
        if status.contains("Direct official CDN") {
            assert_eq!(source["source"]["provider"], "official_cdn");
            assert_eq!(source["source"]["calculator_report"]["version"], version);
            let calculator_files = source["files"]
                .as_array()
                .unwrap()
                .iter()
                .filter(|r| {
                    r["min"]["path"]
                        .as_str()
                        .is_some_and(|p| p.starts_with("calculator/"))
                })
                .count();
            assert!(calculator_files > 0);
            if version == "1.0.1.1.2" {
                assert!(calculator_files >= 886);
            }
        }
        let revisions = manifest.join(catalog::source_snapshot::ADAPTER_DIRECTORY);
        let candidates = std::fs::read_dir(&revisions)
            .unwrap()
            .filter_map(|e| e.ok())
            .filter(|e| e.file_type().is_ok_and(|t| t.is_dir()))
            .collect::<Vec<_>>();
        let [candidate] = candidates.as_slice() else {
            panic!("Exactly one immutable derived candidate expected")
        };
        let dir = candidate.path().join("normalized-modules");
        let receipt: serde_json::Value =
            serde_json::from_slice(&std::fs::read(dir.join("source-candidate.json")).unwrap())
                .unwrap();
        assert_eq!(receipt["identity"]["version"], version);
        assert_eq!(receipt["identity"]["activation_ready"], false);
        assert_eq!(receipt["module_hashes"].as_object().unwrap().len(), 10);
        let graph: serde_json::Value = serde_json::from_slice(
            &std::fs::read(dir.parent().unwrap().join("normalized-passive-source.json")).unwrap(),
        )
        .unwrap();
        assert_eq!(graph["version"], version);
        assert_eq!(graph["graph"]["class_override_table_present"], false);
        assert!(!data.join("demon-magus/active-game-data").exists());
        if matches!(version.as_str(), "1.0.1.1" | "1.0.1.1.2") {
            assert_eq!(receipt["identity"]["gem_rows"], 1494);
            assert_eq!(receipt["identity"]["item_rows"], 23330);
            assert_eq!(receipt["identity"]["base_pool_links"], 2143);
            assert!(
                receipt["identity"]["unique_reference_templates"]
                    .as_u64()
                    .unwrap()
                    >= 512
            );
            assert_eq!(graph["graph"]["nodes"].as_object().unwrap().len(), 5631);
            assert_eq!(
                graph["graph"]["ascendancy_overrides"]
                    .as_object()
                    .unwrap()
                    .len(),
                13
            );
            let trees = std::fs::read_dir(dir.parent().unwrap())
                .unwrap()
                .filter_map(|e| e.ok())
                .filter(|e| {
                    e.file_name()
                        .to_string_lossy()
                        .starts_with("official-native-tree-")
                })
                .collect::<Vec<_>>();
            let [tree] = trees.as_slice() else {
                panic!("Exactly one verified official revision expected");
            };
            let official: serde_json::Value =
                serde_json::from_slice(&std::fs::read(tree.path().join("receipt.json")).unwrap())
                    .unwrap();
            assert_eq!(official["identity"]["official_nodes"], 5630);
            assert_eq!(official["identity"]["override_effects"], 337);
            assert_eq!(official["identity"]["class_pairs"], 223);
            let combined = std::fs::read_dir(dir.parent().unwrap().join("combined-candidates"))
                .unwrap()
                .map(|e| e.unwrap().path())
                .filter(|p| {
                    p.file_name()
                        .and_then(|n| n.to_str())
                        .is_some_and(|n| n.starts_with("poe2-") && n.contains("-native-source-"))
                })
                .collect::<Vec<_>>();
            let [combined] = combined.as_slice() else {
                panic!("Exactly one combined candidate expected");
            };
            let checked: serde_json::Value = serde_json::from_slice(
                &std::fs::read(combined.join("combined-source.json")).unwrap(),
            )
            .unwrap();
            assert_eq!(checked["catalog_module_count"], 11);
            assert_eq!(
                checked["semantic_fingerprints"].as_object().unwrap().len(),
                11
            );
            assert_eq!(
                checked["id"],
                combined.file_name().unwrap().to_str().unwrap()
            );
            assert_eq!(checked["activation_ready"], false);
            if !expect_direct {
                assert!(!button("Apply").is_sensitive());
            }
        }
        assert!(
            selected.borrow().is_empty(),
            "Pull must never activate the source automatically"
        );
        if expect_direct {
            assert!(
                button("Apply").is_sensitive(),
                "Exact current source not prepared: {status}"
            );
            button("Apply").emit_clicked();
            let wait = |stage: &str, f: &dyn Fn() -> bool| {
                let deadline = std::time::Instant::now() + std::time::Duration::from_secs(900);
                while !f() {
                    settle();
                    assert!(std::time::Instant::now() < deadline, "Timeout: {stage}");
                }
            };
            wait("native source Apply", &|| selected.borrow().len() == 1);
            let active = selected.borrow()[0].clone();
            let verified = catalog::verify_rule_catalog(&active).unwrap();
            assert!(
                verified
                    .snapshot()
                    .starts_with(&format!("poe2-{version}-native-source-"))
            );
            assert_eq!(crate::patch_recipe::active_for(&pin).unwrap(), active);
            let witch = catalog::tree_for(&active, "Witch", Some("Infernalist")).unwrap();
            let sorc = catalog::tree_for(&active, "Sorceress", Some("Stormweaver")).unwrap();
            assert!(
                witch
                    .nodes
                    .iter()
                    .any(|n| n.id == "4739" && n.raw.contains("Minion"))
            );
            assert!(
                sorc.nodes
                    .iter()
                    .any(|n| n.id == "4739" && !n.raw.contains("Minion"))
            );
            let brute = catalog::exact(
                &active,
                catalog::Module::Skills,
                "Metadata/Items/Gems/SkillGemSkeletalBrute",
            )
            .unwrap()
            .unwrap();
            let detail: serde_json::Value = serde_json::from_str(&brute.detail).unwrap();
            assert_eq!(
                detail["sourceMinionBasic"]["levels"]["20"],
                serde_json::json!([342.0, 636.0, 1])
            );
            assert_eq!(db.export_backup(profile.id).unwrap(), saved);
            if version == "1.0.1.1.2" {
                if let Some(label) = find(&panel.clone().upcast(), |w| {
                    w.downcast_ref::<gtk::Label>()
                        .is_some_and(|l| l.text().starts_with("Applied."))
                }) {
                    println!(
                        "LIVE SOURCE ARTWORK: {}",
                        label.downcast::<gtk::Label>().unwrap().text()
                    );
                }
                assert_eq!(
                    crate::patch_artwork::source_art_counts(&active),
                    Some((14, 14)),
                    "Exact current player-facing replacement art must be retrieved and hash-checked."
                );
                let unresolved =
                    catalog::source_art::unresolved_unique_reference_art(&active).unwrap();
                assert!(
                    unresolved
                        .iter()
                        .any(|(name, path)| name == "Silver Wolves Heirloom"
                            && path.ends_with("DomhansDespair.dds"))
                );
                assert!(
                    crate::patch_artwork::cached_art(
                        &active,
                        catalog::Module::Uniques,
                        "unique:511"
                    )
                    .is_none()
                );
                println!(
                    "Reference-only Silver Wolves Heirloom remains unresolved: exact current DDS absent from official CDN index; no substitute."
                );
                for (module, id) in [
                    (
                        catalog::Module::Bases,
                        "Metadata/Items/Amulets/FourAmuletVampire1",
                    ),
                    (
                        catalog::Module::Supports,
                        "Metadata/Items/Gem/SupportGemToxicResidue",
                    ),
                ] {
                    let verified_art = crate::patch_artwork::cached_art(&active, module, id)
                        .expect("Exact newly added source art");
                    assert!(
                        crate::image_assets::pixbuf_from_path(&verified_art.path, None).is_ok()
                    );
                }
            }
            let target =
                crate::patch_recipe::SelectionTarget::Versioned(verified.snapshot().to_owned());
            let switch_to = |target: crate::patch_recipe::SelectionTarget,
                             expected: &std::path::Path,
                             count: usize| {
                let check = button("Check installed versions");
                check.emit_clicked();
                let list = find(&panel.clone().upcast(), |w| {
                    w.widget_name() == "patch-snapshot-selection"
                })
                .unwrap()
                .downcast::<gtk::DropDown>()
                .unwrap();
                wait("verified local source choices", &|| {
                    list.is_sensitive() && check.is_sensitive()
                });
                let model = list.model().unwrap().downcast::<gtk::StringList>().unwrap();
                let pos = (0..model.n_items())
                    .find(|i| model.string(*i).as_deref() == Some(target.label()))
                    .expect("actual verified version choice");
                list.set_selected(pos);
                let switch = button("Switch game-data version");
                wait("switch sensitive", &|| switch.is_sensitive());
                switch.emit_clicked();
                wait("selected verified rollback or reactivation", &|| {
                    selected.borrow().len() == count
                });
                assert_eq!(crate::patch_recipe::active_for(&pin).unwrap(), expected);
                assert_eq!(db.export_backup(profile.id).unwrap(), saved);
                assert!(active.is_dir());
            };
            switch_to(crate::patch_recipe::SelectionTarget::Baseline, &pin, 2);
            switch_to(target, &active, 3);
            // A modified runtime catalog cannot be selected even if its own
            // manifest is edited. The local acquisition anchor is independent.
            let manifest = active.join("manifest.json");
            let original = std::fs::read(&manifest).unwrap();
            let mut changed: serde_json::Value = serde_json::from_slice(&original).unwrap();
            changed["engine_contract"] = serde_json::json!("forged");
            std::fs::write(&manifest, serde_json::to_vec(&changed).unwrap()).unwrap();
            assert!(catalog::verify_rule_catalog(&active).is_err());
            std::fs::write(&manifest, original).unwrap();
            assert_eq!(crate::patch_recipe::active_for(&pin).unwrap(), active);
            println!(
                "LIVE APPLY/ROLLBACK/REACTIVATE verified {} with preserved build backup and independent anchor rejection",
                verified.snapshot()
            );
        }
        win.close();
    }

    #[test]
    #[ignore = "requires a local GTK display and disposable XDG_DATA_HOME"]
    fn native_patch_update_is_inline_and_installs_active_catalog() {
        gtk::init().unwrap();
        let data =
            PathBuf::from(std::env::var_os("XDG_DATA_HOME").expect("disposable XDG_DATA_HOME"));
        assert!(data.starts_with(std::env::temp_dir()));
        let archive = patches::store::path().unwrap();
        assert!(!archive.exists(), "Use a fresh disposable archive");
        let app = gtk::Application::builder()
            .application_id("io.github.demonmagus.PatchRecipeQA")
            .flags(gtk::gio::ApplicationFlags::NON_UNIQUE)
            .build();
        app.register(None::<&gtk::gio::Cancellable>).unwrap();
        let win = planner_window(&app);
        let pin = catalog::default_release();
        let applied = Rc::new(RefCell::new(None::<PathBuf>));
        let active_path = applied.clone();
        let weak = win.downgrade();
        let baseline = pin.clone();
        let pull_calls = std::sync::Arc::new(std::sync::atomic::AtomicUsize::new(0));
        let observed = pull_calls.clone();
        let panel = crate::patch_view::page_with_pull(
            &win,
            &pin,
            &pin,
            Rc::new(move |installed| {
                active_path.replace(Some(installed.clone()));
                let baseline = baseline.clone();
                let weak = weak.clone();
                gtk::glib::idle_add_local_once(move || {
                    let win = weak.upgrade().unwrap();
                    render_window(
                        &win,
                        &installed,
                        &baseline,
                        false,
                        Some("patch-archive"),
                        false,
                        Some(Rc::new(builds::Store::memory().unwrap())),
                    );
                });
            }),
            move |scope, _| {
                let call = observed.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
                assert_eq!(
                    scope,
                    if call == 0 {
                        patches::current::HistoryScope::Current
                    } else {
                        patches::current::HistoryScope::All
                    }
                );
                patches::current::HistoryPull {
                    current_pages: 2,
                    current_index_end: true,
                    legacy_index_end: (call != 0).then_some(false),
                    gaps: if call == 0 {
                        vec![]
                    } else {
                        vec!["Historical index page 11 is empty.".into()]
                    },
                    notes: crate::patch_recipe::tests::pulled_fixture(),
                    ..Default::default()
                }
            },
        );
        win.set_child(Some(&scrolled(&panel)));
        win.present();
        let button = |label: &str| {
            find(&panel.clone().upcast(), |w| {
                w.downcast_ref::<gtk::Button>()
                    .is_some_and(|p| p.label().as_deref() == Some(label))
            })
            .unwrap()
            .downcast::<gtk::Button>()
            .unwrap()
        };
        let pull = button("Pull patch notes");
        let apply = button("Apply");
        assert!(!apply.is_sensitive());
        find(&panel.clone().upcast(), |w| {
            w.downcast_ref::<gtk::Expander>()
                .is_some_and(|e| e.label().as_deref() == Some("Pull options and details"))
        })
        .unwrap()
        .downcast::<gtk::Expander>()
        .unwrap()
        .set_expanded(true);
        settle();
        let full = find(&panel.clone().upcast(), |w| {
            w.downcast_ref::<gtk::CheckButton>()
                .is_some_and(|c| c.label().as_deref() == Some("Include full Early Access history"))
        })
        .unwrap()
        .downcast::<gtk::CheckButton>()
        .unwrap();
        assert!(
            !full.is_active(),
            "First pull prioritizes latest official data"
        );
        pull.emit_clicked();
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(60);
        let await_until = |f: &dyn Fn() -> bool| {
            while !f() {
                settle();
                assert!(std::time::Instant::now() < deadline);
            }
        };
        await_until(&|| apply.is_sensitive());
        let shown = |root: &gtk::Widget, text: &str| {
            find(root, |w| {
                w.downcast_ref::<gtk::Label>()
                    .is_some_and(|l| l.text().contains(text))
            })
            .is_some()
        };
        let widget = panel.clone().upcast();
        assert!(shown(&widget, "Latest verified current-feed note:"));
        assert_eq!(pull_calls.load(std::sync::atomic::Ordering::SeqCst), 1);
        assert!(shown(&widget, "Ready to apply (not yet applied)"));
        full.set_active(true); // explicitly test optional full-history archive path
        pull.emit_clicked();
        await_until(&|| apply.is_sensitive());
        assert_eq!(pull_calls.load(std::sync::atomic::Ordering::SeqCst), 2);
        assert!(shown(&widget, "Historical coverage has a gap"));
        assert!(shown(&widget, "Ready to apply (not yet applied)"));
        assert!(shown(&widget, "Crimson Leather → Sanguar Thread"));
        assert!(!shown(&widget, "Applied changes"));
        assert_eq!(app.windows().len(), 1);
        assert_eq!(crate::patch_recipe::active_for(&pin).unwrap(), pin);
        let archive_db = patches::store::Store::open(&archive).unwrap();
        assert_eq!(archive_db.publications().unwrap().len(), 4);
        assert!(
            archive_db
                .read()
                .unwrap()
                .entries()
                .all(|(_, e)| e.review.is_none())
        );
        apply.emit_clicked();
        await_until(&|| {
            win.child()
                .is_some_and(|root| shown(&root, "Applied changes"))
        });
        assert_eq!(app.windows().len(), 1);
        let active = applied.borrow().clone().unwrap();
        assert_eq!(crate::patch_recipe::active_for(&pin).unwrap(), active);
        assert!(catalog::verify_base(&active).is_err());
        let root = win.child().unwrap();
        for text in [
            "Applied changes",
            "No passive values changed",
            "Skill quality and compatibility",
            "0–20% more Reload Speed",
            "Ambushing Hits inflict Poison",
            "Legacy of Kingsguard: Available for new use → Disabled for new use",
            "Greater Vision Rune: Available for new use → No longer obtainable",
            "Before: Every 4 seconds, Recover 4 Life for every 0.2",
            "After: Every 4 seconds, Recover 4 Life for every 0.5",
            "Crimson Copper → Sanguar Resin",
            "Crimson Leather → Sanguar Thread",
            "Crimson Silver → Sanguar Oil",
        ] {
            assert!(shown(&root, text), "{text}");
        }
        let receipt = crate::patch_recipe::applied_receipt(&pin, &active).unwrap();
        let prepared =
            crate::patch_recipe::prepare_official(&crate::patch_recipe::tests::pulled_fixture())
                .unwrap()
                .receipt();
        assert_eq!(receipt, prepared);
        let info = |p: &Path| {
            let item = catalog::exact(p, catalog::Module::Uniques, "unique:140")
                .unwrap()
                .unwrap();
            codex_view::codex_detail(&item, p)
        };
        assert!(info(&pin).contains("4 Life for every 0.2 Life Recovery"));
        assert!(!info(&pin).contains("4 Life for every 0.5 Life Recovery"));
        assert!(info(&active).contains("4 Life for every 0.5 Life Recovery"));
        assert!(!info(&active).contains("4 Life for every 0.2 Life Recovery"));
        let explosive = catalog::exact(
            &active,
            catalog::Module::Skills,
            "Metadata/Items/Gem/SkillGemExplosiveShot",
        )
        .unwrap()
        .unwrap();
        let change = codex_view::codex_detail(&explosive, &active);
        assert!(change.contains("0–20% more Reload Speed"));
        assert!(!change.contains("0–30% more Ignite Magnitude"));

        assert_eq!(
            catalog::search(&active, catalog::Module::Bases, "Sanguar Thread")
                .unwrap()
                .len(),
            1
        );
        assert!(
            catalog::search(&pin, catalog::Module::Bases, "Sanguar Thread")
                .unwrap()
                .is_empty()
        );
        assert!(
            catalog::released_augments(&pin)
                .unwrap()
                .iter()
                .any(|e| e.name == "Vision Rune")
        );
        assert!(
            !catalog::released_augments(&active)
                .unwrap()
                .iter()
                .any(|e| e.name.contains("Vision Rune"))
        );
        let old_catalog = builds::drafts::Catalog::new(&pin);
        let patched_catalog = builds::drafts::Catalog::new(&active);
        use calc::draft_sheet::IGNIFERIS_ID;
        let db = Rc::new(builds::Store::memory().unwrap());
        let profile = db
            .create("Igniferis patch QA", "Witch", "Infernalist", false)
            .unwrap();
        db.select(profile.id).unwrap();
        let mut gear = builds::drafts::Workspace::default();
        gear.equip_base(loadout::Slot::Amulet, Some(IGNIFERIS_ID), &old_catalog)
            .unwrap();
        db.save_workspace(profile.id, 0, &gear, &pin).unwrap();
        let before = db.load_workspace(profile.id, &pin).unwrap().unwrap();
        let after = db.load_workspace(profile.id, &active).unwrap().unwrap();
        assert_eq!(before.0, after.0);
        assert_eq!(before.1.to_json(), after.1.to_json());
        let evaluate = |items: &[serde_json::Value]| {
            calc::draft_sheet::evaluate(calc::draft_sheet::Input {
                class: [7, 7, 15],
                level: Some(60),
                chosen: [0; 3],
                unassigned: 0,
                ordinary: &[],
                campaign: Default::default(),
                mana_from_one_sixth_of_life: false,
                gear: calc::skill_system::GearContext::from_recorded(items),
            })
            .unwrap()
        };
        let old = evaluate(&before.1.calculation_items(&pin));
        let current = evaluate(&after.1.calculation_items(&active));
        assert!(
            old.periodic_life_recovery
                .unwrap()
                .exact_line()
                .contains("every 0.2")
        );
        assert!(
            current
                .periodic_life_recovery
                .unwrap()
                .exact_line()
                .contains("every 0.5")
        );
        assert_eq!(old.known_life, current.known_life);
        let mut capture = serde_json::json!({
            "id":IGNIFERIS_ID,"slot":"amulet","name":"Igniferis","rarity":"Unique",
            "lines":["+17% to Fire Resistance","27% increased Mana Regeneration Rate",
                "Every 4 seconds, Recover 4 Life for every 0.2 Life Recovery per second from Regeneration"],
        });
        let saved_capture = capture.clone();
        patched_catalog.annotate_igniferis(&mut capture);
        assert_eq!(capture["lines"], saved_capture["lines"]);
        assert_eq!(capture["name"], saved_capture["name"]);
        assert!(
            capture["verified_periodic_life_recovery"]
                .as_str()
                .unwrap()
                .contains("every 0.5")
        );
        let test_win = planner_window(&app);
        render_window(
            &test_win,
            &active,
            &pin,
            false,
            Some("overview"),
            false,
            Some(db.clone()),
        );
        let gear_view = test_win.child().unwrap();
        let stats = find(&gear_view, |widget| {
            widget.widget_name() == "overview-character-stats"
        })
        .expect("saved custom Overview loaded");
        let expander = find(&stats, |widget| {
            widget.downcast_ref::<gtk::Expander>().is_some_and(|exp| {
                exp.label().as_deref() == Some("Reservation and recovery sources")
            })
        })
        .expect("recovery sources expander in saved custom Overview")
        .downcast::<gtk::Expander>()
        .unwrap();
        expander.set_expanded(true);
        settle();
        assert!(shown(&stats, "periodic Life recovery"));
        assert!(shown(&stats, "every 0.5"));
        assert!(shown(&stats, "not included in continuous recovery"));
        assert_eq!(
            db.load_workspace(profile.id, &active)
                .unwrap()
                .unwrap()
                .1
                .to_json(),
            gear.to_json()
        );
        test_win.close();
        let mut build = builds::drafts::Workspace::default();
        let robe = "Metadata/Items/Armours/BodyArmours/FourBodyInt8Endgame";
        build
            .equip_base(loadout::Slot::Body, Some(robe), &old_catalog)
            .unwrap();
        let vision = sockets::Socket::Filled("RuneAccuracy".into());
        build
            .set_item_sockets(
                loadout::Slot::Body,
                Some(vec![vision.clone(), sockets::Socket::Empty]),
                &old_catalog,
            )
            .unwrap();
        let mut restored = builds::drafts::Workspace::from_json(&build.to_json(), &active).unwrap();
        assert_eq!(restored.to_json(), build.to_json());
        assert_eq!(
            restored.items(&active)[0]["socket_details"][0]["name"],
            "Vision Rune"
        );
        let body = restored
            .socket_plan(loadout::Slot::Body, &patched_catalog)
            .unwrap()
            .unwrap();
        assert!(
            body.choices
                .iter()
                .any(|c| c.id == "RuneAccuracy" && c.existing_only)
        );
        assert!(
            restored
                .set_item_sockets(
                    loadout::Slot::Body,
                    Some(vec![sockets::Socket::Empty, vision.clone()]),
                    &patched_catalog
                )
                .is_err()
        );
        restored
            .set_item_sockets(
                loadout::Slot::Body,
                Some(vec![vision.clone()]),
                &patched_catalog,
            )
            .unwrap();
        restored
            .set_item_sockets(
                loadout::Slot::Body,
                Some(vec![sockets::Socket::Empty]),
                &patched_catalog,
            )
            .unwrap();
        assert!(
            !restored
                .socket_plan(loadout::Slot::Body, &patched_catalog)
                .unwrap()
                .unwrap()
                .choices
                .iter()
                .any(|c| c.id == "RuneAccuracy")
        );
        assert!(
            restored
                .set_item_sockets(loadout::Slot::Body, Some(vec![vision]), &patched_catalog)
                .is_err()
        );
        let prepared =
            crate::patch_recipe::prepare_official(&crate::patch_recipe::tests::pulled_fixture())
                .unwrap();
        assert!(
            !crate::patch_recipe::install(prepared, &pin)
                .unwrap()
                .changed
        );
        // The shipped launcher sets DEMON_ASSET_DIR to the preview directory.
        // Verify real paintables rather than merely the underlying item names:
        // a misplaced asset root otherwise leaves the entire board blank.
        for release in [&pin, &active] {
            let artwork_win = planner_window(&app);
            render_window(
                &artwork_win,
                release,
                &pin,
                false,
                Some("overview"),
                false,
                Some(Rc::new(builds::Store::memory().unwrap())),
            );
            artwork_win.present();
            settle();
            let root = artwork_win.child().unwrap();
            let verify_gear = || {
                let board = find(&root, |w| {
                    w.is_mapped() && w.widget_name() == "overview-inventory"
                })
                .expect("mapped inventory board");
                for key in ["main", "off", "head", "body", "boots", "life", "ring1"] {
                    let tile = find(&board, |w| {
                        w.widget_name() == format!("overview-slot-{key}")
                    })
                    .unwrap_or_else(|| panic!("missing inventory slot {key}"));
                    assert!(
                        find(&tile, |w| w.downcast_ref::<gtk::Picture>().is_some_and(
                            |p| p.paintable().is_some_and(
                                |a| a.intrinsic_width() > 0 && a.intrinsic_height() > 0
                            )
                        ))
                        .is_some(),
                        "missing actual gear artwork: {key} in {}",
                        release.display()
                    );
                }
            };
            let verify_gems = || {
                for name in ["skill-group-0", "skill-support-0-0"] {
                    let tile = find(&root, |w| w.is_mapped() && w.widget_name() == name)
                        .unwrap_or_else(|| panic!("missing gem control {name}"));
                    assert!(
                        find(&tile, |w| w.is::<crate::catalog_art::ContainedArt>()).is_some(),
                        "missing actual gem artwork: {name} in {}",
                        release.display()
                    );
                }
            };
            let select = |page: &str| {
                find(&root, |w| {
                    w.is_mapped() && w.widget_name() == format!("nav-{page}")
                })
                .unwrap()
                .downcast::<gtk::ToggleButton>()
                .unwrap()
                .emit_clicked();
                settle();
            };
            verify_gear();
            verify_gems();
            select("equipment");
            verify_gear();
            select("skills");
            verify_gems();
            artwork_win.close();
        }
        assert!(!data.join("demon-magus/builds-v1.sqlite").exists());
        win.close();
    }

    #[test]
    #[ignore = "requires a local GTK display and disposable XDG_DATA_HOME"]
    fn native_patch_selection_rolls_back_and_reactivates_without_rewrite() {
        use crate::patch_recipe::SelectionTarget;
        gtk::init().unwrap();
        let data =
            PathBuf::from(std::env::var_os("XDG_DATA_HOME").expect("disposable XDG_DATA_HOME"));
        assert!(data.starts_with(std::env::temp_dir()));
        assert!(!patches::store::path().unwrap().exists());
        let pin = catalog::default_release();
        catalog::verify_base(&pin).unwrap();
        let prepared =
            crate::patch_recipe::prepare_official(&crate::patch_recipe::tests::pulled_fixture())
                .unwrap();
        let installed = crate::patch_recipe::install(prepared, &pin).unwrap().path;
        let receipt = crate::patch_recipe::applied_receipt(&pin, &installed).unwrap();
        let app = gtk::Application::builder()
            .application_id("io.github.demonmagus.PatchSelectionQA")
            .flags(gtk::gio::ApplicationFlags::NON_UNIQUE)
            .build();
        app.register(None::<&gtk::gio::Cancellable>).unwrap();
        let db = Rc::new(builds::Store::memory().unwrap());
        let profile = db
            .create("Patch selection fixture", "Witch", "Infernalist", false)
            .unwrap();
        db.select(profile.id).unwrap();
        let before = db.export_backup(profile.id).unwrap();
        let win = planner_window(&app);
        render_window(
            &win,
            &installed,
            &pin,
            false,
            Some("patch-archive"),
            false,
            Some(db.clone()),
        );
        win.present();
        let await_until = |stage: &str, f: &dyn Fn() -> bool| {
            let deadline = std::time::Instant::now() + std::time::Duration::from_secs(120);
            while !f() {
                settle();
                assert!(
                    std::time::Instant::now() < deadline,
                    "native patch selection timed out: {stage}"
                );
            }
        };
        let buttons = |text: &str| {
            find(&win.child().unwrap(), |w| {
                w.downcast_ref::<gtk::Button>()
                    .is_some_and(|b| b.label().as_deref() == Some(text))
            })
            .unwrap()
            .downcast::<gtk::Button>()
            .unwrap()
        };
        let switch_to = |target: SelectionTarget, expected: &Path| {
            let check = buttons("Check installed versions");
            check.emit_clicked();
            let list = find(&win.child().unwrap(), |w| {
                w.widget_name() == "patch-snapshot-selection"
            })
            .unwrap()
            .downcast::<gtk::DropDown>()
            .unwrap();
            await_until("verify installed versions", &|| {
                list.is_sensitive() && check.is_sensitive()
            });
            let model = list.model().unwrap().downcast::<gtk::StringList>().unwrap();
            let pos = (0..model.n_items())
                .find(|i| model.string(*i).as_deref() == Some(target.label()))
                .expect("exact verified snapshot choice");
            assert_eq!(
                list.selected(),
                0,
                "selection should be explicitly unchosen"
            );
            assert!(pos > 0, "first row is a non-actionable placeholder");
            let switch = buttons("Switch game-data version");
            assert!(!switch.is_sensitive());
            list.set_selected(pos);
            await_until("select verified target", &|| switch.is_sensitive());
            let before_root = win.child().unwrap();
            switch.emit_clicked();
            await_until("reload selected catalog", &|| {
                win.child().is_some_and(|root| root != before_root)
            });
            assert_eq!(crate::patch_recipe::active_for(&pin).unwrap(), expected);
            assert_eq!(db.export_backup(profile.id).unwrap(), before);
            assert_eq!(
                crate::patch_recipe::applied_receipt(&pin, &installed).unwrap(),
                receipt
            );
            assert_eq!(app.windows().len(), 1);
            assert!(
                installed.exists(),
                "selection must never delete immutable snapshots"
            );
        };
        // A real managed MCP server must advertise the diff even though its
        // packaged baseline is in a separate directory from the active snapshot.
        let start_mcp = |patch_diff: bool| {
            find(&win.titlebar().unwrap(), |w| {
                w.widget_name() == "open-planner-options"
            })
            .unwrap()
            .downcast::<gtk::Button>()
            .unwrap()
            .emit_clicked();
            let dialog = gtk::Window::list_toplevels()
                .into_iter()
                .find(|w| w.widget_name() == "planner-options")
                .unwrap()
                .downcast::<gtk::Window>()
                .unwrap();
            let root = dialog.child().unwrap();
            let port = std::net::TcpListener::bind("127.0.0.1:0")
                .unwrap()
                .local_addr()
                .unwrap()
                .port();
            find(&root, |w| w.widget_name() == "mcp-http-port")
                .unwrap()
                .downcast::<gtk::SpinButton>()
                .unwrap()
                .set_value(f64::from(port));
            find(&root, |w| w.widget_name() == "mcp-start-server")
                .unwrap()
                .downcast::<gtk::Button>()
                .unwrap()
                .emit_clicked();
            let status = find(&root, |w| w.widget_name() == "mcp-service-status")
                .unwrap()
                .downcast::<gtk::Label>()
                .unwrap();
            let notice = find(&root, |w| w.widget_name() == "mcp-settings-notice")
                .unwrap()
                .downcast::<gtk::Label>()
                .unwrap();
            await_until("MCP startup and handshake", &|| {
                let message = status.text();
                assert!(
                    !message.starts_with("Server error"),
                    "MCP startup: {message}"
                );
                assert!(
                    !notice.text().starts_with("Not applied"),
                    "MCP settings: {}",
                    notice.text()
                );
                find(&root, |w| w.widget_name() == "mcp-tool-planned_profile").is_some()
            });
            assert_eq!(
                find(&root, |w| w.widget_name() == "mcp-tool-get_patch_diff").is_some(),
                patch_diff
            );
            dialog.close();
            settle();
            port
        };
        assert!(!data.join("demon-magus/builds-v1.sqlite").exists());
        let patched_port = start_mcp(true);
        switch_to(SelectionTarget::Baseline, &pin);
        assert!(std::net::TcpStream::connect(("127.0.0.1", patched_port)).is_err());
        let base_port = start_mcp(false);
        assert!(
            catalog::search(&pin, catalog::Module::Bases, "Sanguar Thread")
                .unwrap()
                .is_empty()
        );
        switch_to(SelectionTarget::Supported100cV3, &installed);
        assert!(std::net::TcpStream::connect(("127.0.0.1", base_port)).is_err());
        let final_port = start_mcp(true);
        options_view::stop_managed_server();
        assert!(std::net::TcpStream::connect(("127.0.0.1", final_port)).is_err());
        assert_eq!(
            catalog::search(&installed, catalog::Module::Bases, "Sanguar Thread")
                .unwrap()
                .len(),
            1
        );
        assert_eq!(db.export_backup(profile.id).unwrap(), before);
        win.close();
    }

    #[test]
    #[ignore = "requires a local GTK display"]
    fn native_fresh_amazon_overview_equips_offhand_and_saves_exact_roll() {
        gtk::init().unwrap();
        let db = Rc::new(builds::Store::memory().unwrap());
        let release = catalog::default_release();
        let build = db
            .create("Fresh Amazon QA", "Huntress", "Amazon", false)
            .unwrap();
        db.select(build.id).unwrap();
        let app = gtk::Application::builder()
            .application_id("io.github.demonmagus.AmazonEquipmentQA")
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
        let wait = |name: &str| -> gtk::Widget {
            let deadline = std::time::Instant::now() + std::time::Duration::from_secs(20);
            loop {
                settle();
                if let Some(w) = find(&root, |w| w.is_mapped() && w.widget_name() == name) {
                    return w;
                }
                assert!(
                    std::time::Instant::now() < deadline,
                    "missing visible {name}"
                );
            }
        };
        let open = |slot: &str| {
            wait(slot)
                .downcast::<gtk::ToggleButton>()
                .unwrap()
                .emit_clicked()
        };
        let click = |name: &str| {
            let b = wait(name).downcast::<gtk::Button>().unwrap();
            assert!(b.is_sensitive(), "{name} should be actionable");
            b.emit_clicked();
        };
        let search = |name: &str, term: &str| {
            let e = wait(name).downcast::<gtk::SearchEntry>().unwrap();
            e.set_text(term);
            e.emit_by_name::<()>("activate", &[]);
            settle();
        };
        click("overview-jump-equipment");
        open("overview-slot-off");
        let viewport = wait("inline-equipment")
            .downcast::<gtk::ScrolledWindow>()
            .unwrap();
        let visible_deadline = std::time::Instant::now() + std::time::Duration::from_secs(3);
        while viewport.height() <= window.height() / 2
            && std::time::Instant::now() < visible_deadline
        {
            settle();
        }
        assert!(
            viewport.height() > window.height() / 2,
            "Equipment viewport collapsed to {}px in a {}px window",
            viewport.height(),
            window.height()
        );
        let picker = wait("inline-item-search");
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(3);
        loop {
            let bounds = picker.compute_bounds(&viewport).unwrap();
            if bounds.height() > 0.
                && bounds.y() >= 0.
                && bounds.bottom_right().y() < viewport.height() as f32
            {
                break;
            }
            assert!(
                std::time::Instant::now() < deadline,
                "The item search must be onscreen after the Overview slot click: {bounds:?} in a {}px viewport",
                viewport.height()
            );
            settle();
        }
        search("inline-item-search", "Leather Buckler");
        click("inline-use-item");
        let level = wait("inline-item-level")
            .downcast::<gtk::SpinButton>()
            .unwrap();
        level.set_value(71.);
        click("inline-apply-item");
        search("inline-filter-suffix", "mod:FireResist7");
        click("inline-add-suffix");
        let save = wait("inline-save-suffix-roll")
            .downcast::<gtk::Button>()
            .unwrap();
        let card = save.parent().unwrap();
        let value = find(&card, |w| w.widget_name() == "inline-roll-0")
            .unwrap()
            .downcast::<gtk::Entry>()
            .unwrap();
        assert_eq!(value.text(), "36");
        value.set_text("39");
        save.emit_clicked();
        settle();
        let (_, workspace) = db.load_workspace(build.id, &release).unwrap().unwrap();
        let doc = workspace.equipped_craft(loadout::Slot::OffHand, 1).unwrap();
        assert_eq!(
            doc["item"]["base"],
            "Metadata/Items/Armours/Shields/FourShieldDex1"
        );
        assert_eq!(doc["item"]["itemLevel"], 71);
        assert_eq!(
            doc["item"]["explicits"][0]["rolls"],
            serde_json::json!([39])
        );
        assert!(
            workspace
                .loadout
                .equipped(loadout::Slot::MainHand)
                .is_none()
        );
        assert_eq!(db.active().unwrap(), build.id);
        open("nav-overview");
        assert!(
            find(&root, |w| w.is_mapped()
                && w.downcast_ref::<gtk::Label>()
                    .is_some_and(|l| l.text() == "+39%"))
            .is_some()
        );
        open("overview-slot-off");
        let save_again = wait("inline-save-suffix-roll");
        assert_eq!(
            find(&save_again.parent().unwrap(), |w| w.widget_name()
                == "inline-roll-0")
            .unwrap()
            .downcast::<gtk::Entry>()
            .unwrap()
            .text(),
            "39"
        );
        window.close();
        settle();
    }
    #[test]
    #[ignore = "requires a local GTK display"]
    fn native_bowless_quiver_and_equipment_filters() {
        use loadout::Slot;
        gtk::init().unwrap();
        let db = Rc::new(builds::Store::memory().unwrap());
        let release = catalog::default_release();
        let build = db.create("Quiver QA", "Huntress", "Amazon", false).unwrap();
        db.select(build.id).unwrap();
        let app = gtk::Application::builder()
            .application_id("io.github.demonmagus.QuiverQA")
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
        let wait = |name: &str| -> gtk::Widget {
            let deadline = std::time::Instant::now() + std::time::Duration::from_secs(30);
            loop {
                settle();
                if let Some(w) = find(&root, |w| w.is_mapped() && w.widget_name() == name) {
                    return w;
                }
                assert!(std::time::Instant::now() < deadline, "missing {name}");
            }
        };
        let open = |slot: &str| {
            wait(slot)
                .downcast::<gtk::ToggleButton>()
                .unwrap()
                .emit_clicked();
        };
        let click = |name: &str| {
            let control = wait(name).downcast::<gtk::Button>().unwrap();
            assert!(control.is_sensitive(), "{name}");
            control.emit_clicked();
        };
        let query = |term: &str| {
            let entry = wait("inline-item-search")
                .downcast::<gtk::SearchEntry>()
                .unwrap();
            entry.set_text(term);
            entry.emit_by_name::<()>("activate", &[]);
            settle();
        };
        let selected = || {
            let list = wait("inline-item-results")
                .downcast::<gtk::ListBox>()
                .unwrap();
            list.selected_row()
                .and_then(|row| row.child())
                .and_downcast::<gtk::Label>()
                .map(|l| l.text().to_string())
        };
        let snapshot = || db.load_workspace(build.id, &release).unwrap().unwrap().1;
        click("overview-jump-equipment");
        open("overview-slot-off");
        let preview = wait("inline-equipment");
        find(&preview, |w| {
            w.downcast_ref::<gtk::ToggleButton>()
                .is_some_and(|b| b.label().as_deref() == Some("Set II"))
        })
        .unwrap()
        .downcast::<gtk::ToggleButton>()
        .unwrap()
        .set_active(true);
        wait("inline-item-rarity-filter")
            .downcast::<gtk::DropDown>()
            .unwrap()
            .set_selected(2);
        query("Broadhead Quiver");
        assert!(
            selected().is_some_and(|item| item.starts_with("Asphyxia's Wrath · Quivers · Unique"))
        );
        click("inline-use-item");
        let bowless = snapshot();
        assert_eq!(bowless.weapon_view, 2);
        let off = bowless.swap_gear.as_ref().unwrap();
        assert!(off.equipped(Slot::MainHand).is_none());
        assert_eq!(off.equipped(Slot::OffHand), Some("unique:138"));
        assert!(
            !bowless
                .calculation_items(&release)
                .iter()
                .any(|i| i["category"] == "Quivers")
        );
        open("nav-overview");
        open("overview-slot-main");
        query("Artillery Bow");
        assert!(selected().is_some_and(|item| item.contains("base lvl 45")));
        let limit = wait("inline-item-level-filter")
            .downcast::<gtk::SpinButton>()
            .unwrap();
        limit.set_value(44.);
        assert!(selected().is_none());
        assert!(!wait("inline-use-item").is_sensitive());
        limit.set_value(45.);
        click("inline-use-item");
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(25);
        while snapshot()
            .swap_gear
            .as_ref()
            .and_then(|d| d.equipped(Slot::MainHand))
            .is_none()
        {
            assert!(
                std::time::Instant::now() < deadline,
                "Set II bow did not save"
            );
            settle();
        }
        assert!(
            snapshot()
                .calculation_items(&release)
                .iter()
                .any(|i| i["category"] == "Quivers")
        );
        let saved = snapshot();
        assert_eq!(saved.weapon_view, 2);
        let pair = saved.swap_gear.unwrap();
        assert!(
            pair.equipped(Slot::MainHand)
                .unwrap()
                .ends_with("/FourBow9")
        );
        assert_eq!(pair.equipped(Slot::OffHand), Some("unique:138"));
        assert!(saved.loadout.equipped(Slot::MainHand).is_none());
        assert!(saved.loadout.equipped(Slot::OffHand).is_none());
        click("inline-clear-slot");
        let cleared = snapshot();
        let still_there = cleared.swap_gear.unwrap();
        assert!(still_there.equipped(Slot::MainHand).is_none());
        assert_eq!(still_there.equipped(Slot::OffHand), Some("unique:138"));
        window.close();
        settle();
    }
    #[test]
    #[ignore = "requires a local GTK display"]
    fn native_fresh_overview_all_gear_slots_and_both_weapon_sets() {
        use loadout::Slot;
        gtk::init().unwrap();
        let db = Rc::new(builds::Store::memory().unwrap());
        let release = catalog::default_release();
        let build = db
            .create("All gear slots QA", "Huntress", "Amazon", false)
            .unwrap();
        db.select(build.id).unwrap();
        let app = gtk::Application::builder()
            .application_id("io.github.demonmagus.AllEquipmentQA")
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
        let wait = |name: &str| -> gtk::Widget {
            let deadline = std::time::Instant::now() + std::time::Duration::from_secs(30);
            loop {
                settle();
                if let Some(w) = find(&root, |w| w.is_mapped() && w.widget_name() == name) {
                    return w;
                }
                assert!(
                    std::time::Instant::now() < deadline,
                    "missing visible {name}"
                );
            }
        };
        let open = |name: &str| {
            wait(name)
                .downcast::<gtk::ToggleButton>()
                .unwrap()
                .emit_clicked()
        };
        let fill = |key: &str, label: &str| {
            open("nav-overview");
            open(&format!("overview-slot-{key}"));
            let e = wait("inline-item-search")
                .downcast::<gtk::SearchEntry>()
                .unwrap();
            e.set_text(label);
            e.emit_by_name::<()>("activate", &[]);
            let use_item = wait("inline-use-item").downcast::<gtk::Button>().unwrap();
            assert!(use_item.is_sensitive(), "{key}: {label} must be selectable");
            use_item.emit_clicked();
            wait("inline-clear-slot");
            let board = wait("overview-inventory");
            let exact = find(&board, |w| {
                w.widget_name() == format!("overview-slot-{key}")
            })
            .unwrap();
            assert!(
                find(&exact, |w| w
                    .downcast_ref::<gtk::Label>()
                    .is_some_and(|l| l.text() == label))
                .is_some(),
                "The {key} slot must now display {label}"
            );
        };
        let cases = [
            (Slot::MainHand, "main", "Hardwood Spear", "FourSpear1"),
            (Slot::OffHand, "off", "Leather Buckler", "FourShieldDex1"),
            (Slot::Helmet, "head", "Shabby Hood", "FourHelmetDex1"),
            (Slot::Body, "body", "Leather Vest", "FourBodyDex1"),
            (Slot::Gloves, "gloves", "Suede Bracers", "FourGlovesDex1"),
            (Slot::Boots, "boots", "Rawhide Boots", "FourBootsDex1"),
            (Slot::Amulet, "amulet", "Amber Amulet", "FourAmulet3"),
            (Slot::Belt, "belt", "Rawhide Belt", "FourBelt1"),
            (Slot::RingLeft, "ring1", "Ruby Ring", "FourRing3"),
            (Slot::RingRight, "ring2", "Sapphire Ring", "FourRing4"),
            (
                Slot::LifeFlask,
                "life",
                "Lesser Life Flask",
                "FourFlaskLife1",
            ),
            (
                Slot::ManaFlask,
                "mana",
                "Lesser Mana Flask",
                "FourFlaskMana1",
            ),
            (Slot::Charm1, "charm1", "Stone Charm", "FourCharm6"),
            (Slot::Charm2, "charm2", "Thawing Charm", "FourCharm1"),
            (Slot::Charm3, "charm3", "Staunching Charm", "FourCharm2"),
        ];
        for (slot, key, label, _) in cases {
            fill(key, label);
            if !matches!(
                slot,
                Slot::LifeFlask | Slot::ManaFlask | Slot::Charm1 | Slot::Charm2 | Slot::Charm3
            ) {
                let item_level = wait("inline-item-level")
                    .downcast::<gtk::SpinButton>()
                    .unwrap();
                item_level.set_value(68.);
                wait("inline-apply-item")
                    .downcast::<gtk::Button>()
                    .unwrap()
                    .emit_clicked();
                settle();
            }
            eprintln!("Verified Set I {key}: {label}");
        }
        let board = wait("inline-equipment");
        find(&board, |w| {
            w.downcast_ref::<gtk::ToggleButton>()
                .is_some_and(|b| b.label().as_deref() == Some("Set II"))
        })
        .unwrap()
        .downcast::<gtk::ToggleButton>()
        .unwrap()
        .set_active(true);
        fill("main", "Attuned Wand");
        fill("off", "Clasped Sceptre");

        let (_, workspace) = db.load_workspace(build.id, &release).unwrap().unwrap();
        assert_eq!(workspace.weapon_view, 2);
        for (slot, _, label, suffix) in cases {
            assert!(
                workspace.loadout.equipped(slot).unwrap().ends_with(suffix),
                "{label} persisted in the wrong slot"
            );
            if let Some(doc) = workspace.equipped_craft(slot, 1) {
                assert_eq!(doc["item"]["itemLevel"], 68, "{label} edit did not save");
            } else {
                assert!(matches!(
                    slot,
                    Slot::LifeFlask | Slot::ManaFlask | Slot::Charm1 | Slot::Charm2 | Slot::Charm3
                ));
            }
        }
        let alt = workspace.swap_gear.unwrap();
        assert!(
            alt.equipped(Slot::MainHand)
                .unwrap()
                .ends_with("/FourWand3")
        );
        assert!(
            alt.equipped(Slot::OffHand)
                .unwrap()
                .ends_with("/FourSceptre8")
        );
        assert_eq!(db.active().unwrap(), build.id);
        window.close();
        settle();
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
        let pane = codex_view::page(&catalog::default_release());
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
        let search = find(pane.upcast_ref(), |w| w.widget_name() == "codex-query")
            .unwrap()
            .downcast::<gtk::SearchEntry>()
            .unwrap();
        let show_record = |name| {
            search.set_text(name);
            search.emit_by_name::<()>("search-changed", &[]);
            settle();
            let b = info.buffer();
            b.text(&b.start_iter(), &b.end_iter(), true)
        };
        let headhunter = show_record("Headhunter");
        for expected in [
            "Verified current variant\nBase type: Heavy Belt",
            "Implicit modifiers",
            "Has (1-3) Charm Slot",
            "(20-30)% increased Stun Threshold",
            "Explicit modifiers",
            "+(40-60) to maximum Life",
            "+(10-20) to Strength",
            "+(10-20) to Dexterity",
            "When you kill a Rare monster, you gain its Modifiers for 60 seconds",
        ] {
            assert!(
                headhunter.contains(expected),
                "Headhunter missing: {expected}"
            );
        }
        let ullr = show_record("Bones of Ullr");
        assert!(ullr.contains("Verified current variant"));
        assert!(ullr.contains("(20-30)% increased Reservation Efficiency"));
        assert!(
            !ullr.contains("reduced Reservation Efficiency") && !ullr.contains("to maximum Mana")
        );
        let belt = show_record("Heavy Belt");
        assert!(belt.contains("Drop level: 50") && belt.contains("Inventory size: 2 × 1"));
        assert!(belt.contains("(20-30)% increased Stun Threshold"));
        assert!(!belt.contains("BeltImplicitIncreasedStunThreshold1"));
        let belmund = show_record("Belmund's Bandolier");
        for expected in [
            "Poe2DB reference",
            "Base type: Loaded Belt",
            "+(15-25) to Strength and Dexterity",
            "(50-75)% increased Crossbow Reload speed",
            "https://poe2db.tw/us/Belmunds_Bandolier",
        ] {
            assert!(
                belmund.contains(expected),
                "Belmund’s Bandolier missing: {expected}"
            );
        }
        let mageblood = show_record("Mageblood");
        for expected in [
            "Poe2DB reference",
            "Base type: Utility Belt",
            "4 Mage’s Legacy modifiers · exact Legacies vary",
            "20% of Flask Recovery applied Instantly",
        ] {
            assert!(
                mageblood.contains(expected),
                "Mageblood missing: {expected}"
            );
        }
        let data = catalog::default_release();
        let fallback = builds::drafts::Catalog::new(&data)
            .gear_record(loadout::Slot::Belt, "unique:451")
            .unwrap();
        assert!(
            fallback["evidence"]
                .as_str()
                .is_some_and(|s| s.contains("Poe2DB reference"))
        );
        assert!(fallback["verified_template_lines"].is_null());
        let unknown = show_record("Zalatl's Ire");
        assert!(unknown.contains("No modifier template is available"));
        assert!(!unknown.contains("Explicit modifiers"));
        win.close();
    }

    #[test]
    #[ignore = "requires a local GTK display"]
    fn native_codex_filters_and_orders_exact_item_types() {
        gtk::init().unwrap();
        let pane = codex_view::page(&catalog::default_release());
        let win = gtk::Window::builder()
            .child(&pane)
            .default_width(1030)
            .default_height(720)
            .build();
        build_view::install_theme(&win);
        win.present();
        settle();
        let named = |name| find(pane.upcast_ref(), |w| w.widget_name() == name).unwrap();
        let search = named("codex-query").downcast::<gtk::SearchEntry>().unwrap();
        let item_type = named("codex-item-type")
            .downcast::<gtk::DropDown>()
            .unwrap();
        let scope = named("codex-scope").downcast::<gtk::DropDown>().unwrap();
        let sort = named("codex-sort").downcast::<gtk::DropDown>().unwrap();
        let list = named("codex-results").downcast::<gtk::ListBox>().unwrap();
        let detail = named("codex-detail-art");
        assert!(
            detail.first_child().is_some(),
            "exact Bone Wand art is packaged"
        );
        let select_type = |name: &str| {
            let m = item_type
                .model()
                .unwrap()
                .downcast::<gtk::StringList>()
                .unwrap();
            let index = (0..m.n_items())
                .find(|&i| m.string(i).as_deref() == Some(name))
                .unwrap();
            item_type.set_selected(index);
        };
        search.set_text("");
        sort.set_selected(1);
        select_type("Wands");
        // Apply the active search plus type synchronously when switching scopes.
        scope.set_selected(1);
        settle();
        let mut i = 0;
        while let Some(row) = list.row_at_index(i) {
            assert!(
                find(row.upcast_ref(), |w| w
                    .downcast_ref::<gtk::Label>()
                    .is_some_and(|l| l.text() == "Wands"))
                .is_some()
            );
            i += 1;
        }
        assert!(i > 0);
        scope.set_selected(2);
        select_type("Boots");
        search.set_text("Bones of Ullr");
        search.emit_by_name::<()>("search-changed", &[]);
        settle();
        assert!(list.row_at_index(0).is_some());
        assert!(list.row_at_index(1).is_none());
        let info = named("codex-readable-record")
            .downcast::<gtk::TextView>()
            .unwrap();
        assert!(
            info.buffer()
                .text(&info.buffer().start_iter(), &info.buffer().end_iter(), true)
                .contains("Bones of Ullr")
        );
        let row = list.row_at_index(0).unwrap();
        assert!(find(row.upcast_ref(), |w| w.is::<catalog_art::ContainedArt>()).is_some());
        assert!(
            detail
                .first_child()
                .is_some_and(|w| w.is::<catalog_art::ContainedArt>())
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
    #[ignore = "requires GTK and pinned catalog"]
    fn native_overview_campaign_choices_are_fixed_exclusive_and_persistent() {
        use calc::campaign::{self, State};
        gtk::init().unwrap();
        let db = Rc::new(builds::Store::memory().unwrap());
        let release = catalog::default_release();
        let app = gtk::Application::builder()
            .application_id("io.github.demonmagus.OverviewRewardQA")
            .flags(gtk::gio::ApplicationFlags::NON_UNIQUE)
            .build();
        app.register(None::<&gtk::gio::Cancellable>).unwrap();
        let draft = db
            .create("Overview reward QA", "Witch", "Infernalist", false)
            .unwrap();
        for build in [db.builtin_plan().unwrap(), draft] {
            db.select(build.id).unwrap();
            let original_route = db.load_route(build.id).unwrap();
            let original_model = build.model(calc::planned());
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
            for _ in 0..10 {
                settle();
            }
            let anchor = find(&root, |w| w.widget_name() == "overview-jump-tree")
                .unwrap()
                .downcast::<gtk::Button>()
                .unwrap();
            anchor.emit_clicked();
            for _ in 0..10 {
                settle();
            }
            let open = |phase| {
                let deadline = std::time::Instant::now() + std::time::Duration::from_secs(8);
                let button = loop {
                    if let Some(b) = find(&root, |w| {
                        w.is_mapped()
                            && w.downcast_ref::<gtk::Button>()
                                .is_some_and(|b| b.label().as_deref() == Some("Reward sockets"))
                    }) {
                        break b.downcast::<gtk::Button>().unwrap();
                    }
                    assert!(
                        std::time::Instant::now() < deadline,
                        "reward controls mounted in Overview: build {} {phase}; graph={:?}",
                        build.id,
                        find(&root, |w| w.widget_name() == "overview-embedded-tree")
                            .and_then(|w| w.first_child())
                            .map(|w| (w.type_().name(), w.is_mapped(), w.height()))
                    );
                    settle();
                };
                button.emit_clicked();
                settle();
                gtk::Window::list_toplevels()
                    .into_iter()
                    .filter_map(|w| w.downcast::<gtk::Window>().ok())
                    .find(|w| {
                        w.is_mapped() && w.title().as_deref() == Some("Campaign reward socket")
                    })
                    .unwrap()
            };
            let choose_slot = |form: &gtk::Widget, i| {
                find(form, |w| w.widget_name() == "campaign-hub-slot")
                    .unwrap()
                    .downcast::<gtk::DropDown>()
                    .unwrap()
                    .set_selected(i);
                settle();
                assert!(find(form, |w| w.widget_name() == "campaign-hub-reward").is_none());
            };
            let radio = |form: &gtk::Widget, id: &str| {
                let key = format!("campaign-hub-choice-{id}");
                find(form, |w| w.widget_name() == key)
                    .unwrap()
                    .downcast::<gtk::CheckButton>()
                    .unwrap()
            };
            let all = [
                (3, "clans", &["kabala", "sun"][..]),
                (5, "draught", &["stone", "veil", "clarity"]),
                (8, "justice", &["life", "mana"]),
                (9, "lesson", &["kaom", "rakiata"]),
                (11, "tawhoa", &["dex", "res"]),
                (12, "tasalio", &["int", "res"]),
                (13, "ngamahu", &["str", "res"]),
            ];
            let dialog = open("initial");
            let overview_offset = || {
                find(&root, |w| {
                    w.is_mapped() && w.widget_name() == "overview-scroll"
                })
                .unwrap()
                .downcast::<gtk::ScrolledWindow>()
                .unwrap()
                .vadjustment()
                .value()
            };
            let original_offset = overview_offset();
            assert!(original_offset > 300.0);
            let form = dialog.child().unwrap();
            for reward in campaign::verified_hub_rewards() {
                choose_slot(&form, reward.slot as u32);
                assert!(
                    find(&form, |w| w
                        .downcast_ref::<gtk::Label>()
                        .is_some_and(|l| l.text() == reward.title))
                    .is_some()
                );
            }
            assert!(db.load_campaign(build.id).unwrap().is_none());
            for (slot, reward, choices) in all {
                choose_slot(&form, slot);
                for id in choices {
                    let before = db.load_campaign(build.id).unwrap();
                    radio(&form, id).set_active(true);
                    assert_eq!(
                        choices
                            .iter()
                            .filter(|x| radio(&form, x).is_active())
                            .count(),
                        1
                    );
                    assert_eq!(db.load_campaign(build.id).unwrap(), before);
                    find(&form, |w| {
                        w.downcast_ref::<gtk::Button>()
                            .is_some_and(|b| b.label().as_deref() == Some("Save reward choice"))
                    })
                    .unwrap()
                    .downcast::<gtk::Button>()
                    .unwrap()
                    .emit_clicked();
                    settle();
                    let (_, doc) = db.load_campaign(build.id).unwrap().unwrap();
                    let report = campaign::evaluate(&doc).unwrap();
                    assert_eq!(
                        report.rows.iter().find(|r| r.id == reward).unwrap().state,
                        State::Claimed(id)
                    );
                    assert_eq!(report.totals.campaign_weapon_set_points, 0);
                }
            }
            dialog.close();
            for _ in 0..10 {
                settle();
            }
            assert!(
                (overview_offset() - original_offset).abs() <= 40.0,
                "build {} jumped after save: {} → {}",
                build.id,
                original_offset,
                overview_offset()
            );
            let reopened = open("after save");
            let form = reopened.child().unwrap();
            for (slot, _, choices) in all {
                choose_slot(&form, slot);
                assert!(radio(&form, choices.last().unwrap()).is_active());
            }
            assert_eq!(db.load_route(build.id).unwrap(), original_route);
            assert_eq!(
                db.active_build().unwrap().model(calc::planned()),
                original_model
            );
            assert_eq!(db.active().unwrap(), build.id);
            assert_eq!(db.list().unwrap().len(), 2);
            reopened.close();
            window.close();
            settle();
        }
    }

    #[test]
    #[ignore = "requires the real GTK window and pinned catalog"]
    fn native_hub_exclusive_campaign_choices_replace_and_reopen() {
        use calc::campaign::{self, State};
        gtk::init().unwrap();
        let db = Rc::new(builds::Store::memory().unwrap());
        let build = db
            .create("Exclusive rewards QA", "Witch", "Infernalist", false)
            .unwrap();
        db.select(build.id).unwrap();
        let release = catalog::default_release();
        let app = gtk::Application::builder()
            .application_id("io.github.demonmagus.ExclusiveRewardQA")
            .flags(gtk::gio::ApplicationFlags::NON_UNIQUE)
            .build();
        app.register(None::<&gtk::gio::Cancellable>).unwrap();
        window_session(&app, &release, false, Some("tree"), false, Some(db.clone()));
        let window = app.active_window().unwrap();
        let root = window.child().unwrap();
        settle();
        let button = |w: &gtk::Widget, name: &str| {
            find(w, |w| {
                w.downcast_ref::<gtk::Button>()
                    .is_some_and(|b| b.label().as_deref() == Some(name))
            })
            .unwrap()
            .downcast::<gtk::Button>()
            .unwrap()
        };
        let open = || {
            button(&root, "Reward sockets").emit_clicked();
            settle();
            gtk::Window::list_toplevels()
                .into_iter()
                .filter_map(|w| w.downcast::<gtk::Window>().ok())
                .find(|w| w.title().as_deref() == Some("Campaign reward socket"))
                .unwrap()
        };
        let select = |form: &gtk::Widget, i| {
            find(form, |w| w.widget_name() == "campaign-hub-slot")
                .unwrap()
                .downcast::<gtk::DropDown>()
                .unwrap()
                .set_selected(i);
            settle();
        };
        let radio = |form: &gtk::Widget, id| {
            let name = format!("campaign-hub-choice-{id}");
            find(form, |w| w.widget_name() == name)
                .unwrap_or_else(|| panic!("Missing choice {id}"))
                .downcast::<gtk::CheckButton>()
                .unwrap()
        };
        let read = |key| {
            let (_, doc) = db.load_campaign(build.id).unwrap().unwrap();
            let report = campaign::evaluate(&doc).unwrap();
            assert_eq!(report.totals.campaign_weapon_set_points, 0);
            report.rows.into_iter().find(|r| r.id == key).unwrap().state
        };
        let dialog = open();
        let form = dialog.child().unwrap();
        select(&form, 3);
        assert!(db.load_campaign(build.id).unwrap().is_none());
        for (active, other) in [("kabala", "sun"), ("sun", "kabala"), ("kabala", "sun")] {
            radio(&form, active).set_active(true);
            assert!(!radio(&form, other).is_active());
            button(&form, "Save reward choice").emit_clicked();
            settle();
            assert_eq!(read("clans"), State::Claimed(active));
        }
        select(&form, 5);
        for active in ["stone", "veil", "clarity"] {
            radio(&form, active).set_active(true);
            assert!(
                ["stone", "veil", "clarity"]
                    .into_iter()
                    .filter(|&id| radio(&form, id).is_active())
                    .eq([active])
            );
            button(&form, "Save reward choice").emit_clicked();
            settle();
            assert_eq!(read("draught"), State::Claimed(active));
        }
        select(&form, 14);
        assert_eq!(read("vial"), State::Unknown);
        assert!(
            find(&form, |w| w
                .downcast_ref::<gtk::Label>()
                .is_some_and(|l| l.text() == "5% increased maximum Life"))
            .is_some()
        );
        dialog.close();
        settle();
        let reopened = open();
        let form = reopened.child().unwrap();
        select(&form, 3);
        assert!(radio(&form, "kabala").is_active());
        select(&form, 5);
        assert!(radio(&form, "clarity").is_active());
        assert!(db.load_route(build.id).unwrap().is_none());
        reopened.close();
        window.close();
    }

    #[test]
    #[ignore = "requires the real GTK window and pinned catalog"]
    fn native_campaign_hub_matches_without_claiming_or_spending() {
        use calc::campaign::{self, State};
        gtk::init().unwrap();
        let db = Rc::new(builds::Store::memory().unwrap());
        let build = db
            .create("Campaign hub QA", "Witch", "Infernalist", false)
            .unwrap();
        db.select(build.id).unwrap();
        let release = catalog::default_release();
        let app = gtk::Application::builder()
            .application_id("io.github.demonmagus.CampaignHubQA")
            .flags(gtk::gio::ApplicationFlags::NON_UNIQUE)
            .build();
        app.register(None::<&gtk::gio::Cancellable>).unwrap();
        window_session(&app, &release, false, Some("tree"), false, Some(db.clone()));
        let window = app.active_window().unwrap();
        let root = window.child().unwrap();
        settle();
        let button = |w: &gtk::Widget, name| {
            find(w, |w| {
                w.downcast_ref::<gtk::Button>()
                    .is_some_and(|b| b.label().as_deref() == Some(name))
            })
            .unwrap()
            .downcast::<gtk::Button>()
            .unwrap()
        };
        button(&root, "Center hub").emit_clicked();
        settle();
        button(&root, "Reward sockets").emit_clicked();
        settle();
        let dialog = gtk::Window::list_toplevels()
            .into_iter()
            .filter_map(|w| w.downcast::<gtk::Window>().ok())
            .find(|w| w.title().as_deref() == Some("Campaign reward socket"))
            .unwrap();
        let form = dialog.child().unwrap();
        find(&form, |w| w.widget_name() == "campaign-hub-slot")
            .unwrap()
            .downcast::<gtk::DropDown>()
            .unwrap()
            .set_selected(4);
        settle();
        assert!(
            find(&form, |w| w
                .downcast_ref::<gtk::Label>()
                .is_some_and(|l| l.text() == "Sisters of Garukhan"))
            .is_some()
        );
        assert!(db.load_campaign(build.id).unwrap().is_none());
        assert!(db.load_route(build.id).unwrap().is_none());
        dialog.close();
        // Pre-audit custom links remain serialized but cannot supersede the
        // now-verified game socket or imply that a reward was claimed.
        let mut legacy = campaign::empty(&builds::Store::campaign_id(build.id)).unwrap();
        legacy["hub_markers"] = serde_json::json!({"4":"crowbell"});
        let doc = campaign::set(&legacy, "garukhan", State::Unclaimed).unwrap();
        db.save_campaign(&build, 0, &doc).unwrap();
        button(&root, "Reward sockets").emit_clicked();
        settle();
        let reopened = gtk::Window::list_toplevels()
            .into_iter()
            .filter_map(|w| w.downcast::<gtk::Window>().ok())
            .find(|w| w.title().as_deref() == Some("Campaign reward socket"))
            .unwrap();
        let form = reopened.child().unwrap();
        find(&form, |w| w.widget_name() == "campaign-hub-slot")
            .unwrap()
            .downcast::<gtk::DropDown>()
            .unwrap()
            .set_selected(4);
        settle();
        assert!(
            find(&form, |w| w
                .downcast_ref::<gtk::Label>()
                .is_some_and(|l| l.text() == "Not claimed"))
            .is_some()
        );
        let rev_before = db.load_campaign(build.id).unwrap().unwrap();
        let sockets = find(&form, |w| w.widget_name() == "campaign-hub-slot")
            .unwrap()
            .downcast::<gtk::DropDown>()
            .unwrap();
        sockets.set_selected(7);
        settle();
        let has = |text| {
            find(&form, |w| {
                w.downcast_ref::<gtk::Label>()
                    .is_some_and(|l| l.text() == text)
            })
            .is_some()
        };
        assert!(has("Gemrot Skull") && has("+30 to Spirit") && has("Claim not recorded"));
        assert_eq!(db.load_campaign(build.id).unwrap().unwrap(), rev_before);
        assert!(
            find(&form, |w| w.widget_name() == "campaign-hub-reward").is_none(),
            "verified identity cannot be relabelled"
        );
        sockets.set_selected(9);
        settle();
        assert!(
            has("Rakiata’s Lesson")
                && has(
                    "+15% of Armour also applies to Elemental Damage\nGain Deflection Rating equal to 12% of Evasion Rating\n12% faster start of Energy Shield Recharge"
                )
        );
        assert_eq!(db.load_campaign(build.id).unwrap().unwrap(), rev_before);
        sockets.set_selected(7);
        settle();
        find(&form, |w| w.widget_name() == "campaign-hub-claim")
            .unwrap()
            .downcast::<gtk::DropDown>()
            .unwrap()
            .set_selected(2);
        button(&form, "Save reward choice").emit_clicked();
        settle();
        assert!(has("Claim recorded"));
        let after = db.load_campaign(build.id).unwrap().unwrap().1;
        assert_eq!(campaign::evaluate(&after).unwrap().totals.spirit, 30);
        assert_eq!(after["hub_markers"], rev_before.1["hub_markers"]);
        assert!(db.load_route(build.id).unwrap().is_none());
        reopened.close();
        window.close();
    }

    #[test]
    #[ignore = "requires a local GTK display and the pinned catalog"]
    fn native_builtin_passives_edit_in_place() {
        gtk::init().unwrap();
        let db = Rc::new(builds::Store::memory().unwrap());
        let release = catalog::default_release();
        let app = gtk::Application::builder()
            .application_id("io.github.demonmagus.PassiveOverlayQA")
            .flags(gtk::gio::ApplicationFlags::NON_UNIQUE)
            .build();
        app.register(None::<&gtk::gio::Cancellable>).unwrap();
        window_session(&app, &release, false, Some("tree"), false, Some(db.clone()));
        let window = app.active_window().unwrap();
        let root = window.child().unwrap();
        settle();
        let panel = find(&root, |w| w.widget_name() == "poe-point-panel").unwrap();
        for _ in 0..30 {
            if panel.width() > 0 {
                break;
            }
            settle();
        }
        assert!(
            (220..=275).contains(&panel.width()),
            "the point panel cannot steal canvas width: {}",
            panel.width()
        );
        let pool = |key, text| {
            let row = find(&panel, |w| w.widget_name() == key).unwrap();
            find(&row, |w| {
                w.downcast_ref::<gtk::Label>()
                    .is_some_and(|l| l.text() == text)
            })
            .is_some()
        };
        assert!(pool("poe-points-main", "3") && pool("poe-points-main", "120/123"));
        assert!(pool("poe-points-asc", "0") && pool("poe-points-asc", "8/8"));
        assert!(pool("poe-points-set-one", "—") && pool("poe-points-set-two", "—"));
        assert!(find(&panel, |w| w.is::<gtk::SearchEntry>()).is_some());
        let tree = catalog::tree(&release).unwrap();
        let graph = passives::RouteGraph::with_ascendancy(&tree, "Witch", "Infernalist").unwrap();
        let source = db.builtin_plan().unwrap();
        let plan = source.model(calc::planned());
        let (_, baseline) = db.passive_plan(&source, &release, &plan).unwrap();
        let target = graph
            .allocatable_frontier(&baseline)
            .into_iter()
            .next()
            .unwrap();
        let query = find(&root, |w| w.is_mapped() && w.is::<gtk::SearchEntry>())
            .unwrap()
            .downcast::<gtk::SearchEntry>()
            .unwrap();
        query.set_text(&format!("#{target}"));
        query.emit_by_name::<()>("search-changed", &[]);
        query.emit_by_name::<()>("activate", &[]);
        settle();
        let allocate = find(&root, |w| {
            w.is_mapped()
                && w.downcast_ref::<gtk::Button>()
                    .is_some_and(|b| b.label().as_deref() == Some("Allocate passive"))
        })
        .unwrap()
        .downcast::<gtk::Button>()
        .unwrap();
        assert!(allocate.is_sensitive());
        allocate.emit_clicked();
        settle();
        let saved = passives::RouteState::from_json(&db.load_route(0).unwrap().unwrap().1).unwrap();
        assert!(pool("poe-points-main", "2") && pool("poe-points-main", "121/123"));
        assert!(saved.allocated.contains(&target));
        assert_eq!(saved.ascendancy, baseline.ascendancy);
        assert_eq!(db.list().unwrap().len(), 1);
        assert_eq!(db.active().unwrap(), 0);
        let stack = find(&root, |w| {
            w.downcast_ref::<gtk::Stack>()
                .is_some_and(|s| s.child_by_name("tree").is_some())
        })
        .unwrap()
        .downcast::<gtk::Stack>()
        .unwrap();
        stack.set_visible_child_name("overview");
        settle();
        stack.set_visible_child_name("tree");
        settle();
        assert!(
            query.is_mapped(),
            "switching tabs did not replace the live tree"
        );
        assert_eq!(allocate.label().as_deref(), Some("Refund passive"));
        let show = find(&root, |w| {
            w.is_mapped()
                && w.downcast_ref::<gtk::Button>()
                    .is_some_and(|b| b.label().as_deref() == Some("Reward sockets"))
        })
        .unwrap()
        .downcast::<gtk::Button>()
        .unwrap();
        show.emit_clicked();
        settle();
        let dialog = gtk::Window::list_toplevels()
            .into_iter()
            .filter_map(|w| w.downcast::<gtk::Window>().ok())
            .find(|w| w.title().as_deref() == Some("Campaign reward socket"))
            .unwrap();
        let form = dialog.child().unwrap();
        find(&form, |w| w.widget_name() == "campaign-hub-slot")
            .unwrap()
            .downcast::<gtk::DropDown>()
            .unwrap()
            .set_selected(5);
        find(&form, |w| w.widget_name() == "campaign-hub-choice-clarity")
            .unwrap()
            .downcast::<gtk::CheckButton>()
            .unwrap()
            .set_active(true);
        find(&form, |w| {
            w.downcast_ref::<gtk::Button>()
                .is_some_and(|b| b.label().as_deref() == Some("Save reward choice"))
        })
        .unwrap()
        .downcast::<gtk::Button>()
        .unwrap()
        .emit_clicked();
        let (_, campaign) = db
            .load_campaign(0)
            .unwrap()
            .expect("hub save reached its ledger");
        assert!(
            calc::campaign::evaluate(&campaign)
                .unwrap()
                .rows
                .iter()
                .any(|r| r.id == "draught" && r.state == calc::campaign::State::Claimed("clarity"))
        );
        dialog.close();
        stack.set_visible_child_name("overview");
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(8);
        let summary = loop {
            let text = find(&root, |w| {
                w.widget_name() == "overview-reward-summary" && w.is_mapped()
            })
            .and_downcast::<gtk::Label>()
            .map(|l| l.text())
            .unwrap_or_default();
            if text.contains("campaign reward") && !text.contains("No saved") {
                break text;
            }
            assert!(
                std::time::Instant::now() < deadline,
                "campaign summary did not refresh: {text}"
            );
            settle();
        };
        assert!(
            summary.contains("121 regular allocated"),
            "stale route count: {summary}"
        );
        assert!(summary.contains("1 campaign reward"), "{summary}");
        assert_eq!(db.load_route(0).unwrap().unwrap().1, saved.to_json());
        window.close();
    }

    #[test]
    #[ignore = "requires a local GTK display and the pinned catalog"]
    fn native_snapshot_has_one_skill_editor_and_keeps_reference_rolls() {
        gtk::init().unwrap();
        let db = Rc::new(builds::Store::memory().unwrap());
        let build = db
            .create("Shared editor QA", "Witch", "Infernalist", true)
            .unwrap();
        db.select(build.id).unwrap();
        let backup = db.export_backup(build.id).unwrap();
        let app = gtk::Application::builder()
            .application_id("io.github.demonmagus.SharedEditorQA")
            .flags(gtk::gio::ApplicationFlags::NON_UNIQUE)
            .build();
        app.register(None::<&gtk::gio::Cancellable>).unwrap();
        window_session(
            &app,
            &catalog::default_release(),
            false,
            Some("skills"),
            false,
            Some(db.clone()),
        );
        let window = app.active_window().unwrap();
        let root = window.child().unwrap();
        settle();
        let has_label = |text: &str| {
            find(&root, |w| {
                w.downcast_ref::<gtk::Label>()
                    .is_some_and(|l| l.text() == text)
            })
        };
        assert!(
            find(&root, |w| w.is_mapped()
                && w.downcast_ref::<gtk::Label>()
                    .is_some_and(
                        |l| l.text().contains("25,195.15") && l.text().contains("tooltip DPS")
                    ))
            .is_some(),
            "Snapshot must render the verified shared Fissure tooltip result."
        );
        assert!(has_label("Edit Entangle").is_none());
        assert!(
            find(&root, |w| w.is_mapped()
                && w.widget_name() == "skill-group-0")
            .is_some()
        );
        let stack = find(&root, |w| {
            w.downcast_ref::<gtk::Stack>()
                .is_some_and(|s| s.child_by_name("equipment").is_some())
        })
        .and_downcast::<gtk::Stack>()
        .unwrap();
        stack.set_visible_child_name("equipment");
        settle();
        let click = |text: &str| {
            let button = find(&root, |w| {
                w.is_mapped()
                    && w.downcast_ref::<gtk::Button>()
                        .is_some_and(|b| b.label().as_deref() == Some(text))
            })
            .and_downcast::<gtk::Button>()
            .unwrap_or_else(|| panic!("missing button: {text}"));
            assert!(button.is_sensitive(), "disabled button: {text}");
            button.emit_clicked();
            settle();
            button
        };
        click("Reference tools");
        let roll_tab = has_label("Edit rolls").unwrap();
        let notebook = roll_tab
            .ancestor(gtk::Notebook::static_type())
            .and_downcast::<gtk::Notebook>()
            .unwrap();
        let page = (0..notebook.n_pages())
            .find(|&i| {
                notebook
                    .nth_page(Some(i))
                    .is_some_and(|p| notebook.tab_label(&p).as_ref() == Some(&roll_tab))
            })
            .unwrap();
        notebook.set_current_page(Some(page));
        settle();
        let spin = find(&notebook.nth_page(Some(page)).unwrap(), |w| {
            w.is_mapped() && w.is::<gtk::SpinButton>()
        })
        .and_downcast::<gtk::SpinButton>()
        .unwrap();
        let initial = spin.value();
        let adj = spin.adjustment();
        let new_roll = if initial > adj.lower() {
            adj.lower()
        } else {
            adj.upper()
        };
        assert_ne!(new_roll, initial);
        spin.set_value(new_roll);
        click("Save roll");
        assert!(has_label("Roll saved. Overview and Gear Diff now use the new input.").is_some());
        assert_ne!(db.export_backup(build.id).unwrap(), backup);
        click("Undo last gear roll");
        assert!(has_label("Previous gear roll restored.").is_some());
        assert_eq!(spin.value(), initial);
        assert_eq!(db.active().unwrap(), build.id);
        window.close();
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
        let backup = reopened.export_backup(0).unwrap();
        let other_path = folder.join("restored.sqlite");
        let restored_db = Rc::new(builds::Store::open(&other_path).unwrap());
        let restored = restored_db.import_backup(&backup).unwrap();
        restored_db.select(restored.id).unwrap();
        window.close();
        window_session(
            &app,
            &release,
            false,
            Some("skills"),
            false,
            Some(restored_db.clone()),
        );
        let other = app.active_window().unwrap();
        let restored_root = other.child().unwrap();
        let restored_control =
            |name| find(&restored_root, |w| w.widget_name() == name && w.is_mapped()).unwrap();
        settle();
        restored_control("skill-source-captured")
            .downcast::<gtk::Button>()
            .unwrap()
            .emit_clicked();
        restored_control("skill-captured-set-II")
            .downcast::<gtk::ToggleButton>()
            .unwrap()
            .set_active(true);
        settle();
        let spark = entangle(&restored_root);
        assert!(label_has(&spark, "Spark"));
        spark
            .downcast::<gtk::ToggleButton>()
            .unwrap()
            .emit_clicked();
        save(&open(), "Spark", Some(25.));
        assert_eq!(restored_db.active().unwrap(), restored.id);
        assert!(label_has(&entangle(&restored_root), "Spark"));
        assert_eq!(
            restored_db
                .captured_gem_groups(restored.id, WeaponSet::II)
                .unwrap()[8]["lv"],
            25
        );
        assert_ne!(
            restored_db.captured_gem_groups(0, WeaponSet::II).unwrap()[8]["name"],
            "Spark"
        );
        other.close();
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
    fn native_full_monk_loadout_character_stats() {
        use loadout::Slot;
        gtk::init().unwrap();
        let db = Rc::new(builds::Store::memory().unwrap());
        let release = catalog::default_release();
        let build = db
            .create("Full Monk loadout", "Monk", "Acolyte of Chayula", false)
            .unwrap();
        db.select(build.id).unwrap();
        let catalog = builds::drafts::Catalog::new(&release);
        let mut draft = builds::drafts::Workspace::default();
        draft.level = Some(90);
        for (slot, id) in [
            (
                Slot::MainHand,
                "Metadata/Items/Weapons/OneHandWeapons/Flails/FourFlail8Endgame",
            ),
            (
                Slot::OffHand,
                "Metadata/Items/Armours/Shields/FourShieldDex13",
            ),
            (Slot::Helmet, "unique:54"),
            (
                Slot::Body,
                "Metadata/Items/Armours/BodyArmours/FourBodyStr15",
            ),
            (Slot::Gloves, "Metadata/Items/Armours/Gloves/FourGlovesInt8"),
            (
                Slot::Boots,
                "Metadata/Items/Armours/Boots/FourBootsStrIntUnique1",
            ),
            (Slot::Amulet, "Metadata/Items/Amulets/FourAmulet3"),
            (Slot::Belt, "unique:184"),
            (Slot::RingLeft, "unique:177"),
            (Slot::RingRight, "Metadata/Items/Rings/FourRing12"),
            (Slot::LifeFlask, "Metadata/Items/Flasks/FourFlaskLife7"),
            (Slot::ManaFlask, "Metadata/Items/Flasks/FourFlaskMana7"),
            (Slot::Charm1, "unique:357"),
            (Slot::Charm2, "unique:356"),
            (Slot::Charm3, "Metadata/Items/Flasks/FourCharm11"),
        ] {
            draft.equip_base(slot, Some(id), &catalog).unwrap();
        }
        let gear = draft.calculation_items(&release);
        assert_eq!(gear.len(), 15);
        let class = catalog::class_attributes(&release, "Monk").unwrap();
        let sheet = calc::draft_sheet::evaluate(calc::draft_sheet::Input {
            class,
            level: draft.level,
            chosen: [0; 3],
            unassigned: 0,
            ordinary: &[],
            campaign: Default::default(),
            mana_from_one_sixth_of_life: false,
            gear: calc::skill_system::GearContext::from_recorded(&gear),
        })
        .unwrap();
        assert_eq!(sheet.known_spirit, 60);
        assert_eq!(sheet.attributes, [class[0], class[1] + 10, class[2]]);
        assert_eq!(sheet.resistance_contributions, [-20, -20, -20, 0]);
        assert!(sheet.known_life.is_some() && sheet.known_mana.is_some());
        assert!(sheet.item_bases[0][0] >= 570);
        assert!(
            sheet
                .sources
                .iter()
                .any(|s| s.contains("Alpha's Howl") && s.contains("+60 to Spirit"))
        );
        db.save_workspace(build.id, 0, &draft, &release).unwrap();
        let app = gtk::Application::builder()
            .application_id("io.github.demonmagus.MonkCharacterStatsQA")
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
        settle();
        let panel = find(&root, |w| {
            w.is_mapped() && w.widget_name() == "overview-character-stats"
        })
        .unwrap();
        let spirit = find(&panel, |w| w.widget_name() == "overview-stat-spirit").unwrap();
        assert!(
            find(&spirit, |w| w
                .downcast_ref::<gtk::Label>()
                .is_some_and(|l| l.text() == "60"))
            .is_some()
        );
        assert!(
            find(&panel, |w| w
                .downcast_ref::<gtk::Label>()
                .is_some_and(|l| l.text().contains("Subtotal unavailable")))
            .is_none()
        );
        assert_eq!(
            db.load_workspace(build.id, &release).unwrap().unwrap().1,
            draft
        );
        window.close();
        settle();
    }

    #[test]
    #[ignore = "requires a local GTK display"]
    fn native_overview_and_skill_gems_share_editor_state_and_spectre_binding() {
        gtk::init().unwrap();
        let db = Rc::new(builds::Store::memory().unwrap());
        let ranger = db
            .create("Gem parity", "Ranger", "Pathfinder", false)
            .unwrap();
        let other = db
            .create("Unbound witch", "Witch", "Infernalist", false)
            .unwrap();
        let release = catalog::default_release();
        let repo = builds::drafts::Catalog::new(&release);
        let mut draft = builds::drafts::Workspace::default();
        for (i, name) in ["Volcano", "Detonate"].into_iter().enumerate() {
            let item = catalog::search_gems(&release, catalog::Module::Skills, name)
                .unwrap()
                .into_iter()
                .find(|row| row.name == name && repo.socketable_skill(&row.id).is_some())
                .unwrap();
            draft.place_skill(i, &item.id, &repo).unwrap();
        }
        draft
            .place_skill(2, builds::drafts::BIND_SPECTRE, &repo)
            .unwrap();
        assert_eq!(draft.loadout.groups()[2].level(), Some(7));
        db.save_workspace(ranger.id, 0, &draft, &release).unwrap();
        db.select(ranger.id).unwrap();
        let app = gtk::Application::builder()
            .application_id("io.github.demonmagus.PlannerSkillParityQA")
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
        window.add_css_class("planner-app");
        let root = window.child().unwrap();
        settle();
        let active = |name: &str| {
            find(&root, |w| w.is_mapped() && w.widget_name() == name)
                .unwrap_or_else(|| panic!("missing active {name}"))
        };
        let select = |page: &str| {
            active(&format!("nav-{page}"))
                .downcast::<gtk::ToggleButton>()
                .unwrap()
                .emit_clicked();
            settle();
        };
        let chosen = || {
            active("skill-inspector")
                .downcast::<gtk::Stack>()
                .unwrap()
                .visible_child_name()
        };
        let button = |name: &str| active(name).downcast::<gtk::Button>().unwrap();
        let socket = active("draft-gem-socket-0-0");
        assert!(socket.has_css_class("skill-browser-socket-control"));
        assert!(find(&socket, |w| w.has_css_class("skill-socket-face")).is_some());
        assert_eq!(chosen().as_deref(), Some("0"));
        button("draft-gem-order-2").emit_clicked();
        assert_eq!(chosen().as_deref(), Some("2"));
        button("skill-collapse").emit_clicked();
        fn collect_toggles(w: &gtk::Widget, out: &mut Vec<gtk::Button>) {
            if w.widget_name() == "skill-collapse"
                && let Some(b) = w.downcast_ref::<gtk::Button>()
            {
                out.push(b.clone());
            }
            let mut child = w.first_child();
            while let Some(w) = child {
                child = w.next_sibling();
                collect_toggles(&w, out);
            }
        }
        let mut toggles = Vec::new();
        collect_toggles(&root, &mut toggles);
        assert_eq!(toggles.len(), 2, "both draft boards exist");
        assert!(
            toggles
                .iter()
                .all(|b| b.label().as_deref() == Some("Expand skills")),
            "hidden board must update without navigation"
        );
        select("skills");
        assert_eq!(chosen().as_deref(), Some("2"));
        assert_eq!(
            button("skill-collapse").label().as_deref(),
            Some("Expand skills")
        );
        let editor = active("active-skill-editor");
        let visible_faces = |w: &gtk::Widget| w.is_mapped() && w.has_css_class("skill-socket-face");
        let compact_slot = find(&editor, |w| {
            w.is_mapped() && w.has_css_class("skill-browser-socket-control")
        })
        .unwrap();
        assert!(find(&compact_slot, visible_faces).is_some());
        assert!(
            find(&compact_slot, |w| w.is_mapped()
                && w.is::<gtk::Label>()
                && w.downcast_ref::<gtk::Label>()
                    .is_some_and(|l| l.text() == "Empty support socket"))
            .is_none()
        );
        button("choose-bound-spectre").emit_clicked();
        settle();
        let picker = gtk::Window::list_toplevels()
            .into_iter()
            .find(|w| w.is_mapped() && w.widget_name() == "bind-spectre-picker")
            .unwrap();
        let field = |name| find(&picker, |w| w.widget_name() == name).unwrap();
        assert_eq!(
            field("bind-spectre-count")
                .downcast::<gtk::Label>()
                .unwrap()
                .text(),
            "609 matching Spectres"
        );
        let query = field("bind-spectre-query")
            .downcast::<gtk::SearchEntry>()
            .unwrap();
        query.set_text("zz-no-such-spectre-416d");
        let save = field("bind-spectre-save")
            .downcast::<gtk::Button>()
            .unwrap();
        assert!(!save.is_sensitive());
        let pin = catalog::spectres::load().unwrap();
        let expected = pin.search("Plague Harvester", None, catalog::spectres::Order::Name)[0];
        query.set_text(&expected.id);
        assert!(save.is_sensitive());
        assert!(
            field("bind-spectre-preview")
                .downcast::<gtk::Label>()
                .unwrap()
                .text()
                .contains(&expected.id)
        );
        save.emit_clicked();
        settle();
        assert!(!picker.is_visible());
        select("overview");
        assert_eq!(chosen().as_deref(), Some("2"));
        let shown = active("bound-spectre-summary")
            .downcast::<gtk::Label>()
            .unwrap()
            .text();
        assert_eq!(
            shown,
            format!("{} · {} base Spirit", expected.name, expected.spirit)
        );
        let report_text = || {
            let r = active("draft-gem-calculation-2");
            let mut labels = Vec::new();
            fn gather(w: &gtk::Widget, into: &mut Vec<String>) {
                if let Some(l) = w.downcast_ref::<gtk::Label>() {
                    into.push(l.text().to_string());
                }
                let mut child = w.first_child();
                while let Some(c) = child {
                    gather(&c, into);
                    child = c.next_sibling();
                }
            }
            gather(&r, &mut labels);
            labels.join("\n")
        };
        let report = report_text();
        assert!(report.contains("Plague Harvester"));
        assert!(report.contains("Basic Attack"));
        assert!(!report.lines().any(|l| l.contains("modeled DPS")));
        select("skills");
        assert_eq!(report_text(), report);
        select("overview");
        let (_, saved) = db.load_workspace(ranger.id, &release).unwrap().unwrap();
        assert_eq!(saved.bound_spectre(), Some(expected.id.as_str()));
        assert_eq!(saved.loadout, draft.loadout);
        assert_eq!(db.load_workspace(other.id, &release).unwrap(), None);
        button("choose-bound-spectre").emit_clicked();
        let picker = gtk::Window::list_toplevels()
            .into_iter()
            .find(|w| w.is_visible() && w.widget_name() == "bind-spectre-picker")
            .unwrap();
        find(&picker, |w| w.widget_name() == "bind-spectre-clear")
            .unwrap()
            .downcast::<gtk::Button>()
            .unwrap()
            .emit_clicked();
        settle();
        assert!(
            db.load_workspace(ranger.id, &release)
                .unwrap()
                .unwrap()
                .1
                .bound_spectre()
                .is_none()
        );
        select("skills");
        assert_eq!(chosen().as_deref(), Some("2"));
        assert!(
            active("bound-spectre-summary")
                .downcast::<gtk::Label>()
                .unwrap()
                .text()
                .starts_with("No monster bound")
        );
        assert!(
            active("draft-gem-calculation-unavailable-2")
                .downcast::<gtk::Label>()
                .unwrap()
                .text()
                .contains("Bind an exact monster")
        );
        window.close();
        settle();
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
            // The shared character sheet presents an exact value in a
            // named Spirit row, not the retired flat "known Spirit" caption.
            let deadline = std::time::Instant::now() + std::time::Duration::from_secs(30);
            loop {
                settle();
                if let Some(row) = find(&root, |w| {
                    w.is_mapped() && w.widget_name() == "overview-stat-spirit"
                }) && find(&row, |w| {
                    w.is_mapped()
                        && w.downcast_ref::<gtk::Label>()
                            .is_some_and(|l| l.text() == spirit)
                })
                .is_some()
                {
                    break;
                }
                assert!(
                    std::time::Instant::now() < deadline,
                    "{}: expected visible Spirit {spirit}",
                    profile.name
                );
            }
        };
        let recurring = || {
            open(&witch, "100");
            select("equipment");
            select("tree");
            open(&ranger, "0");
            select("skills");
            open(&druid, "0");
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
