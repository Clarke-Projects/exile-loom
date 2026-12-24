pub(crate) mod life_recoup_view;
use crate::{content, heading, label, scrolled, vertical};
use gtk::prelude::*;
use gtk4 as gtk;
use serde_json::Value;
use std::{path::Path, rc::Rc};

pub fn install_theme(win: &impl IsA<gtk::Widget>) {
    win.add_css_class("planner-app");
    let provider = gtk::CssProvider::new();
    provider.load_from_data(include_str!("theme.css"));
    gtk::style_context_add_provider_for_display(
        &gtk::prelude::WidgetExt::display(win),
        &provider,
        gtk::STYLE_PROVIDER_PRIORITY_APPLICATION,
    );
}
fn styled(text: &str, class: &str) -> gtk::Label {
    let l = label(text);
    l.add_css_class(class);
    l
}
fn card() -> gtk::Box {
    let b = vertical(6);
    b.add_css_class("plan-card");
    b
}
fn section(text: &str) -> gtk::Label {
    styled(text, "title-2")
}
fn preview_assets() -> std::path::PathBuf {
    std::env::var_os("DEMON_ASSET_DIR")
        .map(std::path::PathBuf::from)
        .filter(|p| p.is_absolute())
        .unwrap_or_else(|| {
            crate::catalog_art::assets_subdir("preview")
                .unwrap_or_else(|| Path::new(catalog::ROOT).join("assets/preview"))
        })
}
pub(crate) fn boxed_art(name: &str, alt: &str, size: i32) -> Option<gtk::Picture> {
    boxed_art_scaled(name, alt, size, size)
}
pub(crate) fn boxed_art_scaled(
    name: &str,
    alt: &str,
    request: i32,
    pixels: i32,
) -> Option<gtk::Picture> {
    if name.contains('/') || name.contains('\\') {
        return None;
    }
    let p = preview_assets().join(name);
    if !p.is_file() {
        return None;
    }
    let pixels = crate::image_assets::pixbuf_from_path(&p, Some(pixels)).ok()?;
    let image = gtk::Picture::for_paintable(&gtk::gdk::Texture::for_pixbuf(&pixels));
    image.set_size_request(request, request);
    image.set_can_shrink(true);
    image.set_alternative_text(Some(alt));
    Some(image)
}
fn text<'a>(v: &'a Value, k: &str) -> &'a str {
    v[k].as_str().unwrap_or("")
}
pub(super) fn number(n: f64) -> String {
    let s = format!("{n:.2}");
    let (a, b) = s.split_once('.').unwrap();
    let mut out = String::new();
    for (i, c) in a.chars().enumerate() {
        if i > 0 && (a.len() - i) % 3 == 0 {
            out.push(',');
        }
        out.push(c);
    }
    out.push('.');
    out.push_str(b);
    out
}
fn interval(values: [f64; 2], places: usize) -> String {
    let low = format!("{:.*}", places, values[0]);
    let high = format!("{:.*}", places, values[1]);
    if low == high {
        low
    } else {
        format!("{low}–{high}")
    }
}
pub(super) fn gear_panel(title: &str, subtitle: &str, infernalist: bool) -> gtk::Box {
    gear_panel_portrait(
        title,
        subtitle,
        infernalist.then_some(include_bytes!("../../../assets/passive-tree/asc.webp").as_slice()),
    )
}
pub(super) fn gear_panel_portrait(
    title: &str,
    subtitle: &str,
    portrait: Option<&'static [u8]>,
) -> gtk::Box {
    let c = card();
    c.add_css_class("overview-sheet");
    let row = gtk::Box::new(gtk::Orientation::Horizontal, 11);
    if let Some(p) = portrait
        .and_then(|bytes| gtk::gdk_pixbuf::Pixbuf::from_read(std::io::Cursor::new(bytes)).ok())
        .and_then(|p| p.scale_simple(44, 44, gtk::gdk_pixbuf::InterpType::Bilinear))
    {
        let image = gtk::Image::from_paintable(Some(&gtk::gdk::Texture::for_pixbuf(&p)));
        image.set_pixel_size(44);
        image.set_valign(gtk::Align::Center);
        image.add_css_class("overview-profile-icon");
        row.append(&image);
    }
    let copy = vertical(4);
    copy.append(&section(title));
    copy.append(&note_line(subtitle));
    row.append(&copy);
    c.append(&row);
    c
}
fn mode_buttons(view: &gtk::Stack, choices: &[(&str, &str)], active: &str) -> gtk::FlowBox {
    let flow = gtk::FlowBox::builder()
        .selection_mode(gtk::SelectionMode::None)
        .column_spacing(4)
        .row_spacing(4)
        .max_children_per_line(5)
        .build();
    flow.set_halign(gtk::Align::Start);
    let mut group: Option<gtk::ToggleButton> = None;
    for &(key, title) in choices {
        let b = gtk::ToggleButton::with_label(title);
        b.add_css_class("overview-gear-mode");
        if let Some(g) = &group {
            b.set_group(Some(g));
        } else {
            group = Some(b.clone());
        }
        let weak = view.downgrade();
        let k = key.to_owned();
        if key == active {
            b.set_active(true);
        }
        b.connect_toggled(move |b| {
            if b.is_active()
                && let Some(view) = weak.upgrade()
                && view.child_by_name(&k).is_some()
            {
                view.set_visible_child_name(&k);
            }
        });
        let weak = b.downgrade();
        let key = key.to_owned();
        view.connect_visible_child_name_notify(move |stack| {
            if let Some(b) = weak.upgrade() {
                b.set_active(stack.visible_child_name().as_deref() == Some(key.as_str()));
            }
        });
        flow.insert(&b, -1);
    }
    flow
}
/// Open the same item and weapon set in the shared equipment editor.
fn reference_inventory(
    items: &Value,
    stats: &gtk::Box,
    stack: &gtk::Stack,
    source: &'static str,
    set: u8,
) -> (crate::armory::InventoryBoard, gtk::Box) {
    let column = vertical(10);
    let selected = vertical(8);
    column.append(&selected);
    column.append(stats);
    let (items, selected, stack) = (items.clone(), selected.downgrade(), stack.downgrade());
    let board = crate::armory::silhouette(
        &items.clone(),
        Some("main"),
        Rc::new({
            let items = items.clone();
            let mut_ref = selected.clone();
            move |slot| {
                let (Some(target), Some(nav)) = (mut_ref.upgrade(), stack.upgrade()) else {
                    return;
                };
                let names = [
                    ("main", "Main hand"),
                    ("off", "Off hand"),
                    ("head", "Helmet"),
                    ("body", "Body"),
                    ("gloves", "Gloves"),
                    ("boots", "Boots"),
                    ("amulet", "Amulet"),
                    ("belt", "Belt"),
                    ("ring1", "Left ring"),
                    ("ring2", "Right ring"),
                    ("life", "Life flask"),
                    ("mana", "Mana flask"),
                    ("charm1", "Charm 1"),
                    ("charm2", "Charm 2"),
                    ("charm3", "Charm 3"),
                ];
                let slot_name = names
                    .iter()
                    .find(|(k, _)| *k == slot)
                    .map_or(slot, |(_, n)| *n);
                let card = vertical(8);
                card.add_css_class("overview-inventory-panel");
                card.append(&section(&format!("Selected slot: {slot_name}")));
                let edit = gtk::Button::with_label("Edit this item");
                edit.set_halign(gtk::Align::Start);
                let (nav, slot_id) = (nav.downgrade(), slot.to_owned());
                edit.connect_clicked(move |_| {
                    if let Some(nav) = nav.upgrade() {
                        crate::workspace_view::inline_equipment::edit_from_overview(
                            &nav, source, set, &slot_id,
                        );
                    }
                });
                card.append(&edit);
                card.append(&crate::armory::selected_item_card(
                    &items, slot, None, false,
                ));
                while let Some(w) = target.first_child() {
                    target.remove(&w);
                }
                target.append(&card);
            }
        }),
    );
    (board, column)
}
pub(super) fn stat_lines(source: &[String], terms: &[&str]) -> Vec<String> {
    source
        .iter()
        .filter(|s| {
            let row = s.to_ascii_lowercase();
            terms.iter().any(|t| row.contains(t))
        })
        .cloned()
        .collect()
}
fn sources_chip(title: &str, lines: &[String]) -> Option<gtk::MenuButton> {
    if lines.is_empty() {
        return None;
    }
    let menu = gtk::MenuButton::builder().label("Sources").build();
    menu.add_css_class("overview-sources");
    menu.update_property(&[gtk::accessible::Property::Label(&format!(
        "{title} sources"
    ))]);
    let pop = gtk::Popover::new();
    let text = vertical(5);
    text.set_margin_start(10);
    text.set_margin_end(10);
    text.set_margin_top(10);
    text.set_margin_bottom(10);
    text.append(&styled(title, "title-3"));
    for s in lines {
        let l = label(s);
        l.set_max_width_chars(43);
        l.set_selectable(true);
        text.append(&l);
    }
    let list = scrolled(&text);
    list.set_hscrollbar_policy(gtk::PolicyType::Never);
    list.set_propagate_natural_height(true);
    list.set_max_content_height(290);
    list.set_min_content_width(248);
    pop.set_child(Some(&list));
    menu.set_popover(Some(&pop));
    Some(menu)
}

pub(super) fn stat_tiles() -> gtk::FlowBox {
    gtk::FlowBox::builder()
        .selection_mode(gtk::SelectionMode::None)
        .homogeneous(true)
        .min_children_per_line(1)
        .max_children_per_line(2)
        .column_spacing(4)
        .row_spacing(4)
        .build()
}
fn stat_tile(title: &str, value: &str, detail: Option<&str>, css: &str) -> gtk::Box {
    sourced_stat(title, value, detail, css, &[])
}
pub(super) fn sourced_stat(
    title: &str,
    value: &str,
    detail: Option<&str>,
    css: &str,
    lines: &[String],
) -> gtk::Box {
    let c = vertical(1);
    c.add_css_class("overview-stat");
    if !css.is_empty() {
        c.add_css_class(css);
    }
    let row = gtk::Box::new(gtk::Orientation::Horizontal, 5);
    row.set_height_request(21);
    let name = label(title);
    name.set_wrap(false);
    name.set_ellipsize(gtk::pango::EllipsizeMode::End);
    name.set_tooltip_text(Some(title));
    name.set_hexpand(true);
    row.append(&name);
    let value = styled(value, "overview-stat-value");
    value.set_wrap(false);
    row.append(&value);
    if let Some(menu) = sources_chip(title, lines) {
        row.append(&menu);
    }
    c.append(&row);
    if let Some(detail) = detail {
        c.append(&styled(detail, "overview-stat-detail"));
    }
    c
}
// A shorter value or absent Sources button doesn't change when a section
// stacks its rows. Both builds get the same breakpoints and row spacing.
fn stats_grid(rows: &[gtk::Box], breakpoint: i32) -> gtk::Box {
    let grid = vertical(8);
    grid.set_margin_start(3);
    grid.set_margin_end(3);
    let (pairs, remainder) = rows.as_chunks::<2>();
    for pair in pairs {
        grid.append(&crate::overview_layout::Layout::stat_pair(
            &pair[0], &pair[1], breakpoint,
        ));
    }
    for tile in remainder {
        grid.append(tile);
    }
    grid
}

/// The planned and workspace views share the same layout; only values and
/// provenance change. No calculator or capture is called by these renderers.
pub(super) fn stats_core(
    attributes: [gtk::Box; 3],
    resistances: [gtk::Box; 4],
    details: &gtk::Box,
) -> gtk::Box {
    let b = vertical(6);
    b.set_widget_name("character-stats-core");
    b.append(&styled("ATTRIBUTES", "kicker"));
    for row in attributes {
        b.append(&row);
    }
    b.append(&styled("RESISTANCES", "kicker"));
    b.append(&stats_grid(&resistances, 410));
    let sources = gtk::Expander::new(Some("Attribute and resistance sources"));
    sources.set_child(Some(details));
    b.append(&sources);
    b
}
pub(super) fn ward_tiles(
    report: Option<&Result<calc::runic_ward::Report, &'static str>>,
) -> [gtk::Box; 2] {
    let mut sources = Vec::new();
    let (maximum, regeneration) = match report {
        Some(Ok(r)) => {
            sources.extend(r.sources.iter().chain(&r.notes).cloned());
            (
                r.maximum.map(pair),
                r.regeneration.map(|v| format!("{}/s", interval(v, 2))),
            )
        }
        Some(Err(e)) => {
            sources.push(format!("Verified Ward unavailable: {e}"));
            (None, None)
        }
        None => (None, None),
    };
    [
        sourced_stat(
            "Runic Ward",
            maximum.as_deref().unwrap_or("—"),
            None,
            "",
            &sources,
        ),
        sourced_stat(
            "Ward regen",
            regeneration.as_deref().unwrap_or("—"),
            None,
            "",
            &sources,
        ),
    ]
}

pub(super) fn stats_resources(
    resources: [gtk::Box; 7],
    recovery: [gtk::Box; 7],
    spirit: [gtk::Box; 2],
    details: &gtk::Box,
) -> gtk::Box {
    let b = vertical(7);
    b.set_widget_name("character-stats-resources");
    for (heading, tiles, breakpoint) in [
        ("DEFENCES AND RESOURCES", resources.as_slice(), 510),
        ("RECOVERY RATES", recovery.as_slice(), 510),
        ("SPIRIT BUDGET", spirit.as_slice(), 410),
    ] {
        b.append(&styled(heading, "kicker"));
        b.append(&stats_grid(tiles, breakpoint));
    }
    let ex = gtk::Expander::new(Some("Reservation and recovery sources"));
    ex.set_child(Some(details));
    b.append(&ex);
    b
}
pub(super) fn stats_detail_card() -> gtk::Box {
    card()
}

/// Shared diagnostics for omitted effects in the current Character Stats
/// projection. A line may be understood by a separate skill/companion model.
pub(super) fn passive_coverage_panel(omitted: &[calc::passive_coverage::OmittedLine]) -> gtk::Box {
    let outer = vertical(5);
    let list = vertical(4);
    let expander = gtk::Expander::new(Some("Passive effects not included"));
    expander.set_widget_name("character-stats-passive-coverage");
    if omitted.is_empty() {
        list.append(&note_line(
            "No unapplied allocated passive lines were identified by this calculation.",
        ));
    } else {
        list.append(&note_line(&format!(
            "{} allocated passive effect line(s) do not contribute to this Character Stats sheet. Some affect only skills, enemies, or minions.",
            omitted.len()
        )));
        for row in omitted {
            let entry = note_line(&format!(
                "{} · #{}: {}",
                row.name,
                row.id,
                crate::clean_game_text(&row.text)
            ));
            entry.set_widget_name(&format!("omitted-passive-{}", row.id));
            list.append(&entry);
        }
    }
    let scroll = gtk::ScrolledWindow::builder()
        .hscrollbar_policy(gtk::PolicyType::Never)
        .max_content_height(280)
        .propagate_natural_height(true)
        .child(&list)
        .build();
    expander.set_child(Some(&scroll));
    if omitted
        .iter()
        .any(calc::passive_coverage::OmittedLine::is_necromantic_talisman_ownership)
    {
        let warning = note_line(
            "Necromantic Talisman is not modeled here. The sheet still counts the equipped amulet on the player; it does not transfer those bonuses to minions.",
        );
        warning.set_widget_name("unmodeled-necromantic-talisman");
        outer.append(&warning);
    }
    outer.append(&expander);
    outer
}

fn snapshot_passive_panel(
    data: &Value,
    requirements: Option<&calc::requirements::Report>,
    resources: Option<&calc::recovery::ResourceReport>,
    defences: Option<&calc::defences::Report>,
    recoup: Option<&calc::life_recoup::Report>,
) -> gtk::Box {
    let sources = [
        requirements.map(|r| &r.applied_passives),
        resources.map(|r| &r.applied_passives),
        defences.map(|r| &r.applied_passives),
    ]
    .into_iter()
    .flatten()
    .collect::<Vec<_>>();
    passive_coverage_panel(&life_recoup_view::visible_omissions(
        calc::passive_coverage::snapshot_omissions(data, &sources),
        recoup,
    ))
}

fn verified_resources(
    resources: &calc::recovery::ResourceReport,
    ward: &Result<calc::runic_ward::Report, &'static str>,
    defences: Option<&calc::defences::Report>,
    spend: Option<f64>,
    recoup: Result<&calc::life_recoup::Report, &str>,
) -> gtk::Box {
    let int = |x: f64| number(x.round()).trim_end_matches(".00").to_owned();
    let resource = |label, value: String, keys| {
        sourced_stat(
            label,
            &value,
            None,
            "",
            &stat_lines(&resources.sources, keys),
        )
    };
    let defence = |is_armour| {
        let title = if is_armour {
            "Armour"
        } else {
            "Evasion Rating"
        };
        let Some(d) = defences else {
            return stat_tile(title, "—", None, "");
        };
        let value = if is_armour { d.armour } else { d.evasion };
        let mut sources = d
            .sources
            .iter()
            .filter(|r| {
                if is_armour {
                    r.armour != [0, 0]
                } else {
                    r.evasion != [0, 0]
                }
            })
            .map(|r| format!("{} · {}", r.source, r.modifier))
            .collect::<Vec<_>>();
        sources.extend(d.notes.iter().cloned());
        if value == [0, 0] {
            sources.push(if d.partial {
                "Zero in the verified subtotal; incomplete effects are not zero.".into()
            } else {
                "Verified zero from the selected planned input, not a missing value.".into()
            });
        }
        sourced_stat(title, &pair(value), None, "", &sources)
    };
    let [ward_max, ward_regen] = ward_tiles(Some(ward));
    let body = [
        resource(
            "Maximum Life",
            int(resources.maximum_life),
            &["life", "maximum_life"][..],
        ),
        resource(
            "Energy Shield",
            interval(resources.maximum_es, 0),
            &["energy shield", "energy_shield"][..],
        ),
        resource(
            "Maximum Mana",
            int(resources.maximum_mana),
            &["maximum mana", "maximum_mana"][..],
        ),
        resource("Spirit", int(resources.spirit_total), &["spirit"][..]),
        defence(true),
        defence(false),
        ward_max,
    ];
    let [life_recoup, recoup_speed] = life_recoup_view::tiles(recoup);
    let recovery = [
        resource(
            "Mana regen",
            format!("{}/s", interval(resources.mana_regen, 1)),
            &["mana regeneration", "mana_regeneration", "clarity"][..],
        ),
        resource(
            "ES recharge",
            format!("{}/s", interval(resources.es_recharge, 1)),
            &["recharge", "maximum_energy_shield"][..],
        ),
        stat_tile(
            "Recharge delay",
            &resources
                .es_recharge_delay
                .map_or("—".into(), |v| format!("{} s", interval(v, 2))),
            None,
            "",
        ),
        resources.mana_flask.map_or_else(
            || stat_tile("Mana flask", "—", None, ""),
            |v| {
                resource(
                    "Mana flask",
                    format!("{}/s", interval(v, 1)),
                    &["flask", "lavianga"][..],
                )
            },
        ),
        life_recoup,
        recoup_speed,
        ward_regen,
    ];
    let spirit = [
        stat_tile(
            "Modeled reservation",
            &int(resources.spirit_reserved),
            None,
            "",
        ),
        stat_tile(
            "Available Spirit",
            &int(resources.spirit_unreserved),
            None,
            "",
        ),
    ];
    let lines = stats_detail_card();
    let flask = resources.mana_flask.unwrap_or([0.; 2]);
    let recovered = [
        resources.mana_regen[0] + flask[0],
        resources.mana_regen[1] + flask[1],
    ];
    if let Some(f) = resources.mana_flask {
        lines.append(&label(&format!(
            "Constant mana flask: {}/s, separate from regeneration.",
            interval(f, 1)
        )));
    }
    lines.append(&label(&format!("Total modeled mana recovery: {}/s. Range covers the applicable Presence and equipped flask inputs.",interval(recovered,1))));
    if let Some(cost) = spend {
        lines.append(&label(&format!(
            "Recovery minus continuous Entangle: {}/s before other casts.",
            interval([recovered[0] - cost, recovered[1] - cost], 1)
        )));
    }
    if let Some(delay) = resources.es_recharge_delay {
        lines.append(&label(&format!(
            "Energy Shield recharge delay: {} s. ES regeneration: {}/s.",
            interval(delay, 2),
            interval(resources.es_regen, 1)
        )));
    }
    lines.append(&label(&format!(
        "{:.0} maximum life before reservation · {:.0} Intelligence",
        resources.maximum_life, resources.intelligence
    )));
    for row in &resources.reservations {
        lines.append(&label(&format!(
            "{} · Lv {} · {} × {:.0} reserved (base {:.0} each)",
            row.name, row.level, row.count, row.reserved_each, row.base_each
        )));
    }
    for line in &resources.sources {
        lines.append(&styled(line, "planner-note"));
    }
    stats_resources(body, recovery, spirit, &lines)
}
fn pair(v: [i64; 2]) -> String {
    if v[0] == v[1] {
        v[0].to_string()
    } else {
        format!("{}–{}", v[0], v[1])
    }
}
fn character_sheet(
    r: &calc::requirements::Report,
    defences: Option<&calc::defences::Report>,
    campaign_recorded: bool,
) -> gtk::Box {
    let attribute_rows = [
        ("Strength", "strength", "stat-fire"),
        ("Dexterity", "dexterity", "stat-dex"),
        ("Intelligence", "intelligence", "stat-chaos"),
    ];
    let attributes = std::array::from_fn(|i| {
        let (name, key, css) = attribute_rows[i];
        sourced_stat(
            name,
            &pair(r.attributes[i]),
            None,
            css,
            &stat_lines(&r.sources, &[key, "all attributes", "all_attributes"]),
        )
    });
    let resistance_rows = [
        ("Fire", "stat-fire"),
        ("Cold", "stat-cold"),
        ("Lightning", "stat-lightning"),
        ("Chaos", "stat-chaos"),
    ];
    let resistances = std::array::from_fn(|i| {
        let (name, css) = resistance_rows[i];
        let x = &r.resistances[i];
        let n = name.to_ascii_lowercase();
        let mut lines = stat_lines(
            &r.sources,
            &[
                &n,
                if i < 3 {
                    "all elemental"
                } else {
                    "chaos resistance"
                },
                if i < 3 {
                    "all_elements"
                } else {
                    "chaos_resistance"
                },
            ],
        );
        lines.insert(
            0,
            format!("{}% uncapped · {}% cap", pair(x.uncapped), pair(x.cap)),
        );
        sourced_stat(
            name,
            &format!("{}% / {}%", pair(x.effective), pair(x.cap)),
            None,
            css,
            &lines,
        )
    });
    let detail = vertical(3);
    detail.append(&note_line(if campaign_recorded {
        "Includes explicitly recorded campaign inputs; unverified bonuses and penalties are not assumed."
    } else {
        "Before campaign adjustments; unverified rewards and penalties are not assumed."
    }));
    for line in r.notes.iter().chain(r.sources.iter()) {
        detail.append(&label(line));
    }
    if let Some(d) = defences {
        for l in &d.sources {
            detail.append(&label(&format!("{}: {}", l.source, l.modifier)));
        }
        for l in &d.notes {
            detail.append(&label(l));
        }
    }
    stats_core(attributes, resistances, &detail)
}
fn snapshot_value(stats: &Value, key: &str, resistance: bool) -> String {
    let Some(value) = stats[key].as_i64() else {
        return "Not recorded".into();
    };
    if !resistance {
        return value.to_string();
    }
    match stats[format!("{key}Raw")].as_i64() {
        Some(raw) => format!("{value}% · {raw}% uncapped"),
        None => format!("{value}%"),
    }
}

fn character_sheet_evidence(
    ward: &Result<calc::runic_ward::Report, &'static str>,
    verified: &calc::requirements::Report,
    defences: Option<&calc::defences::Report>,
    resources: Option<&calc::recovery::ResourceReport>,
) -> Option<gtk::Expander> {
    let capture: Value = serde_json::from_str(include_str!(
        "../../../assets/preview/in-game-equipment.json"
    ))
    .ok()?;
    let sheet = capture.get("sheet")?;
    let stats = sheet.get("stats")?;
    let level = stats["level"].as_i64()?;
    let mut rows = vec![(
        "Level",
        "level",
        verified.character_level.to_string(),
        false,
    )];
    for (i, (name, key)) in [
        ("Strength", "str"),
        ("Dexterity", "dex"),
        ("Intelligence", "int"),
    ]
    .into_iter()
    .enumerate()
    {
        rows.push((name, key, pair(verified.attributes[i]), false));
    }
    for (i, (name, key)) in [
        ("Fire resistance", "fire"),
        ("Cold resistance", "cold"),
        ("Lightning resistance", "lightning"),
        ("Chaos resistance", "chaos"),
    ]
    .into_iter()
    .enumerate()
    {
        let r = &verified.resistances[i];
        rows.push((
            name,
            key,
            format!("{}% · {}% uncapped", pair(r.effective), pair(r.uncapped)),
            true,
        ));
    }
    let missing = || "Not modeled".to_string();
    rows.extend([
        (
            "Maximum Life",
            "life",
            resources
                .map(|r| format!("{:.0}", r.maximum_life))
                .unwrap_or_else(missing),
            false,
        ),
        (
            "Energy Shield",
            "es",
            resources
                .map(|r| interval(r.maximum_es, 0))
                .unwrap_or_else(missing),
            false,
        ),
        (
            "Maximum Mana",
            "mana",
            resources
                .map(|r| format!("{:.0}", r.maximum_mana))
                .unwrap_or_else(missing),
            false,
        ),
        (
            "Armour",
            "armour",
            defences
                .map(|r| {
                    if r.armour == [0, 0] {
                        if r.partial {
                            "0 · known subtotal".into()
                        } else {
                            "0 · calculated".into()
                        }
                    } else {
                        pair(r.armour)
                    }
                })
                .unwrap_or_else(missing),
            false,
        ),
        (
            "Evasion",
            "evasion",
            defences.map(|r| pair(r.evasion)).unwrap_or_else(missing),
            false,
        ),
        (
            "Runic Ward",
            "ward",
            ward.as_ref()
                .ok()
                .and_then(|r| r.maximum)
                .map(pair)
                .unwrap_or_else(missing),
            false,
        ),
        (
            "Total Spirit",
            "spirit",
            resources
                .map(|r| format!("{:.0}", r.spirit_total))
                .unwrap_or_else(missing),
            false,
        ),
        (
            "Free Spirit",
            "spiritFree",
            resources
                .map(|r| format!("{:.0}", r.spirit_unreserved))
                .unwrap_or_else(missing),
            false,
        ),
    ]);
    let out = gtk::Expander::new(Some("Character-sheet comparison"));
    let body = card();
    body.append(&note_line(&format!(
        "Archived in-game capture, level {level} versus current planned inputs. Different gear and levels: this is not a calculator discrepancy test."
    )));
    body.append(&note_line("Runic Ward on the right is the recorded character value, independent of the planned calculation. Calculated zero is distinct from an unknown value."));
    if let Some(source) = sheet["captured"].as_str() {
        body.append(&note_line(source));
    }
    let grid = gtk::Grid::builder()
        .row_spacing(5)
        .column_spacing(16)
        .build();
    for (column, title) in ["Stat", "Planned calculation", "In-game capture"]
        .into_iter()
        .enumerate()
    {
        let header = styled(title, "kicker");
        header.set_xalign(0.);
        header.set_hexpand(true);
        header.set_wrap(true);
        grid.attach(&header, column as i32, 0, 1, 1);
    }
    for (i, (name, key, model, resistance)) in rows.into_iter().enumerate() {
        let row = (i + 1) as i32;
        grid.attach(&label(name), 0, row, 1, 1);
        grid.attach(&label(&model), 1, row, 1, 1);
        grid.attach(
            &label(&snapshot_value(stats, key, resistance)),
            2,
            row,
            1,
            1,
        );
    }
    body.append(&grid);
    out.set_child(Some(&body));
    Some(out)
}

fn ghazzy_sheet() -> gtk::Expander {
    let out = gtk::Expander::new(Some("Ghazzy reference sheet"));
    let body = card();
    body.append(&note_line(
        "Archived HTML-planner reference only. These values never feed this build’s calculations.",
    ));
    let grid = gtk::Grid::builder()
        .row_spacing(5)
        .column_spacing(18)
        .build();
    for (i, (name, value)) in [
        ("Strength", "32"),
        ("Dexterity", "27"),
        ("Intelligence", "106"),
        ("Life", "798"),
        ("Energy Shield", "637"),
        ("Mana", "124"),
        ("Armour", "176"),
        ("Fire / Cold / Lightning resistance", "75% each"),
        ("Chaos resistance", "34%"),
    ]
    .into_iter()
    .enumerate()
    {
        grid.attach(&label(name), 0, i as i32, 1, 1);
        grid.attach(&label(value), 1, i as i32, 1, 1);
    }
    body.append(&grid);
    out.set_child(Some(&body));
    out
}

#[test]
fn archived_sheet_values_preserve_caps_and_unknowns() {
    let fixture = serde_json::json!({"fire":75,"fireRaw":79,"chaos":0,"ward":78});
    assert_eq!(snapshot_value(&fixture, "fire", true), "75% · 79% uncapped");
    assert_eq!(snapshot_value(&fixture, "chaos", true), "0%");
    assert_eq!(snapshot_value(&fixture, "ward", false), "78");
    assert_eq!(snapshot_value(&fixture, "mana", false), "Not recorded");
}

#[test]
#[ignore = "requires an isolated native GTK display"]
fn native_overview_character_sheet_evidence() {
    fn find(w: &gtk::Widget, caption: &str) -> Option<gtk::Expander> {
        if let Ok(e) = w.clone().downcast::<gtk::Expander>()
            && e.label().as_deref() == Some(caption)
        {
            return Some(e);
        }
        let mut child = w.first_child();
        while let Some(w) = child {
            if let Some(e) = find(&w, caption) {
                return Some(e);
            }
            child = w.next_sibling();
        }
        None
    }
    fn contains_label(w: &gtk::Widget, text: &str) -> bool {
        if w.downcast_ref::<gtk::Label>()
            .is_some_and(|l| l.text() == text)
        {
            return true;
        }
        let mut child = w.first_child();
        while let Some(w) = child {
            if contains_label(&w, text) {
                return true;
            }
            child = w.next_sibling();
        }
        false
    }
    gtk::init().unwrap();
    let mut model: Value =
        serde_json::from_str(include_str!("../../../assets/preview/planned-input.json")).unwrap();
    model["workspace_id"] = serde_json::json!(0);
    let nav = gtk::Stack::new();
    let page = overview_campaign(&model, &nav, None, None, Default::default(), None);
    let comparison = find(page.upcast_ref(), "Character-sheet comparison").unwrap();
    comparison.set_expanded(true);
    let body = comparison.child().unwrap();
    assert!(contains_label(&body, "75% · 79% uncapped"));
    assert!(contains_label(&body, "Planned calculation"));
    assert!(contains_label(&body, "In-game capture"));
    assert!(contains_label(&body, "Runic Ward"));
    assert!(contains_label(
        &body,
        &calc::runic_ward::snapshot(&model)
            .ok()
            .and_then(|r| r.maximum)
            .map(pair)
            .unwrap_or_else(|| "Not modeled".into())
    ));
    assert!(contains_label(&body, "78"));
    // The pinned plan has Bones of Ullr with an unknown socket. Its
    // Armour contribution is a checked zero subtotal, not complete.
    let actual = calc::defences::evaluate(&model, Default::default()).unwrap();
    assert_eq!(actual.armour, [0, 0]);
    assert!(actual.partial);
    assert!(contains_label(&body, "0 · known subtotal"));

    let pills = overview_skill_pills(
        &overview_release(),
        model["gems"]
            .as_array()
            .unwrap()
            .iter()
            .filter_map(|row| row["id"].as_str()),
    );
    for name in [
        "Entangle",
        "Thrashing Vines",
        "Thunderstorm",
        "Demon Magus",
        "Vulnerability",
        "Heart of Ice",
        "Skeletal Frost Mage",
        "Skeletal Brute",
    ] {
        assert!(
            contains_label(pills.upcast_ref(), name),
            "missing saved skill tag: {name}"
        );
    }
    if let Some(path) = std::env::var_os("EXILE_OVERVIEW_COMPARISON_QA_PNG") {
        let req = calc::requirements::evaluate(&model, Default::default()).unwrap();
        let def = calc::defences::evaluate(&model, Default::default()).ok();
        let res =
            calc::recovery::evaluate_with_campaign(&model, Default::default(), Default::default())
                .ok();
        let rendered = character_sheet_evidence(
            &calc::runic_ward::snapshot(&model),
            &req,
            def.as_ref(),
            res.as_ref(),
        )
        .unwrap();
        rendered.set_expanded(true);
        let surface = vertical(12);
        surface.append(&pills);
        surface.append(&rendered);
        let scroll = gtk::ScrolledWindow::builder().child(&surface).build();
        let win = gtk::Window::builder()
            .default_width(850)
            .default_height(770)
            .child(&scroll)
            .build();
        install_theme(&win);
        win.present();
        let deadline = std::time::Instant::now() + std::time::Duration::from_millis(650);
        while std::time::Instant::now() < deadline {
            while gtk::glib::MainContext::default().pending() {
                gtk::glib::MainContext::default().iteration(false);
            }
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        let paint = gtk::WidgetPaintable::new(Some(&win));
        let snap = gtk::Snapshot::new();
        paint.snapshot(&snap, f64::from(win.width()), f64::from(win.height()));
        win.renderer()
            .unwrap()
            .render_texture(snap.to_node().unwrap(), None)
            .save_to_png(path)
            .unwrap();
        win.close();
    }
    let ghazzy = find(page.upcast_ref(), "Ghazzy reference sheet").unwrap();
    ghazzy.set_expanded(true);
    assert!(contains_label(&ghazzy.child().unwrap(), "637"));
    model["workspace_id"] = serde_json::json!(42);
    let independent = overview_campaign(&model, &nav, None, None, Default::default(), None);
    assert!(find(independent.upcast_ref(), "Character-sheet comparison").is_none());
    assert!(find(independent.upcast_ref(), "Ghazzy reference sheet").is_none());
}

#[test]
#[ignore = "requires an isolated native GTK display"]
fn native_overview_one_page_navigation() {
    fn named(w: &gtk::Widget, name: &str) -> Option<gtk::Widget> {
        if w.widget_name() == name {
            return Some(w.clone());
        }
        let mut next = w.first_child();
        while let Some(c) = next {
            if let Some(result) = named(&c, name) {
                return Some(result);
            }
            next = c.next_sibling();
        }
        None
    }
    fn settle() {
        for _ in 0..28 {
            while gtk::glib::MainContext::default().pending() {
                gtk::glib::MainContext::default().iteration(false);
            }
            std::thread::sleep(std::time::Duration::from_millis(12));
        }
    }
    gtk::init().unwrap();
    let nav = gtk::Stack::new();
    let model = builds::Build::original().model(calc::planned());
    let page = overview_campaign(&model, &nav, None, None, Default::default(), None);
    let win = gtk::Window::builder()
        .default_width(1220)
        .default_height(820)
        .child(&page)
        .build();
    install_theme(&win);
    win.present();
    settle();
    let scroll = named(&page, "overview-scroll")
        .unwrap()
        .downcast::<gtk::ScrolledWindow>()
        .unwrap();
    let rail = named(&page, "overview-rail").unwrap();
    let stages = ["guide", "equipment", "skills", "tree"];
    assert_eq!(scroll.vadjustment().value(), 0.);
    let mut prev = -1.;
    for stage in stages {
        let button = named(&page, &format!("overview-jump-{stage}"))
            .unwrap()
            .downcast::<gtk::Button>()
            .unwrap();
        button.emit_clicked();
        settle();
        let pos = scroll.vadjustment().value();
        assert!(pos > prev, "{stage} must scroll forward within Overview");
        prev = pos;
    }
    let tree = named(&page, "overview-embedded-tree").unwrap();
    assert!(
        tree.first_child().is_some_and(|w| w.is::<gtk::Box>()),
        "expected lazy native tree, not placeholder"
    );
    let gear = named(&page, "overview-gear-source")
        .unwrap()
        .downcast::<gtk::Stack>()
        .unwrap();
    assert_eq!(gear.visible_child_name().as_deref(), Some("planned-gear"));
    gear.set_visible_child_name("in-game-gear");
    settle();
    assert_eq!(gear.visible_child_name().as_deref(), Some("in-game-gear"));
    let captured = gear.visible_child().unwrap();
    let sets = named(&captured, "overview-capture-sets")
        .unwrap()
        .downcast::<gtk::Stack>()
        .unwrap();
    assert_eq!(sets.visible_child_name().as_deref(), Some("I"));
    let first = sets.visible_child().unwrap();
    let board = named(&first, "overview-inventory").unwrap();
    let slot = |key| {
        named(&board, &format!("overview-slot-{key}"))
            .unwrap()
            .downcast::<gtk::ToggleButton>()
            .unwrap()
    };
    let main = slot("main");
    let head = slot("head");
    let chest = slot("body");
    let bounds = |w: &gtk::ToggleButton| w.compute_bounds(&board).unwrap();
    assert!(bounds(&main).height() > bounds(&head).height());
    assert!(bounds(&head).x() > bounds(&main).x() + bounds(&main).width());
    assert_eq!(bounds(&head).x(), bounds(&chest).x());
    assert!(bounds(&slot("amulet")).width() < bounds(&head).width());
    assert!(bounds(&slot("charm2")).height() < bounds(&slot("life")).height());
    let boots = slot("boots");
    let marks = named(boots.upcast_ref(), "overview-sockets-boots")
        .expect("occupied socket evidence preserved");
    let unknown = named(&marks, "item-socket-1").expect("independent socket frame");
    assert!(unknown.has_css_class("armory-socket-unknown"));
    assert_eq!(
        unknown
            .first_child()
            .unwrap()
            .downcast::<gtk::Label>()
            .unwrap()
            .text(),
        "?"
    );
    boots.emit_clicked();
    assert!(slot("boots").is_active());
    sets.set_visible_child_name("II");
    settle();
    let second = sets.visible_child().unwrap();
    assert!(named(&second, "overview-inventory").is_some());
    sets.set_visible_child_name("I");
    let collapse = named(&page, "skill-collapse")
        .unwrap()
        .downcast::<gtk::Button>()
        .unwrap();
    collapse.emit_clicked();
    assert_eq!(collapse.label().as_deref(), Some("Expand skills"));
    let compact = named(&page, "skill-compact-links-0").unwrap();
    assert!(compact.is_child_visible());
    collapse.emit_clicked();
    assert_eq!(collapse.label().as_deref(), Some("Collapse skills"));
    let dd = named(&page, "overview-damage-skill")
        .unwrap()
        .downcast::<gtk::DropDown>()
        .unwrap();
    let model = dd.model().unwrap().downcast::<gtk::StringList>().unwrap();
    let vines = (0..model.n_items())
        .find(|&i| {
            model
                .string(i)
                .is_some_and(|s| s.starts_with("Thrashing Vines · Player"))
        })
        .unwrap();
    dd.set_selected(vines);
    let components = named(&page, "overview-damage-component")
        .unwrap()
        .downcast::<gtk::DropDown>()
        .unwrap();
    let parts = components
        .model()
        .unwrap()
        .downcast::<gtk::StringList>()
        .unwrap();
    assert!(parts.string(0).is_some_and(|s| s.contains("Vine")));
    let hound = named(&page, "skill-group-8")
        .expect("reviewed Hound appears in the original plan")
        .downcast::<gtk::ToggleButton>()
        .unwrap();
    hound.set_active(true);
    fn mentions(w: &gtk::Widget, value: &str) -> bool {
        if w.downcast_ref::<gtk::Label>()
            .is_some_and(|l| l.text().contains(value))
        {
            return true;
        }
        let mut next = w.first_child();
        while let Some(c) = next {
            if mentions(&c, value) {
                return true;
            }
            next = c.next_sibling();
        }
        false
    }
    for value in ["Meat Shield II", "Last Gasp", "Elemental Army", "1,444.82"] {
        assert!(mentions(&page, value), "planned Hound displays {value}");
    }
    let frost = named(&page, "skill-group-6")
        .unwrap()
        .downcast::<gtk::ToggleButton>()
        .unwrap();
    frost.set_active(true);
    let recent = named(&page, "skill-recent-hit")
        .unwrap()
        .downcast::<gtk::CheckButton>()
        .unwrap();
    recent.set_active(true);
    let presence = named(&page, "skill-in-presence")
        .unwrap()
        .downcast::<gtk::CheckButton>()
        .unwrap();
    presence.set_active(true);
    assert!(recent.is_active() && presence.is_active());
    let mode = named(&page, "skill-source-captured")
        .unwrap()
        .downcast::<gtk::Button>()
        .unwrap();
    mode.emit_clicked();
    assert!(named(&page, "skill-captured-set-II").unwrap().is_visible());
    let set = named(&page, "skill-captured-set-II")
        .unwrap()
        .downcast::<gtk::ToggleButton>()
        .unwrap();
    set.set_active(true);
    let summary = named(&page, "skill-source-summary")
        .unwrap()
        .downcast::<gtk::Label>()
        .unwrap();
    assert!(summary.text().contains("reference only"));
    assert!(named(&page, "skill-group-11").is_some());
    if page.width() >= 1100 {
        assert!(rail.is_child_visible());
    }
    win.set_default_size(820, 650);
    settle();
    if page.width() < 1100 {
        assert!(!rail.is_child_visible());
    }
    win.close();
}

fn status_label(state: calc::requirements::State) -> &'static str {
    use calc::requirements::State::*;
    match state {
        Met => "Met",
        Unmet => "Not met",
        Uncertain => "Depends on unresolved inputs",
        Unknown => "Not verified",
        ItemGranted => "Item-granted",
    }
}
pub(super) fn skill_req(r: &calc::requirements::GemCheck) -> String {
    let mut parts = Vec::new();
    if let Some(l) = r.character_level_required {
        parts.push(format!("character level {l}"));
    }
    if let Some(attributes) = r.attribute_requirements {
        for (i, name) in ["Str", "Dex", "Int"].into_iter().enumerate() {
            if attributes[i] != 0 {
                parts.push(format!("{} {name}", attributes[i]));
            }
        }
    }
    if parts.is_empty() {
        format!("{} · {}", status_label(r.state), r.reason)
    } else {
        format!("Requires {} · {}", parts.join(", "), status_label(r.state))
    }
}
fn note_line(text: &str) -> gtk::Label {
    styled(text, "planner-note")
}
fn follow(stack: &gtk::Stack, page: &'static str, text: &str) -> gtk::Button {
    let b = gtk::Button::with_label(text);
    let stack = stack.downgrade();
    b.connect_clicked(move |_| {
        if let Some(s) = stack.upgrade() {
            s.set_visible_child_name(page);
        }
    });
    b
}
fn dashboard_grid() -> gtk::FlowBox {
    gtk::FlowBox::builder()
        .selection_mode(gtk::SelectionMode::None)
        .homogeneous(true)
        .min_children_per_line(1)
        .max_children_per_line(3)
        .column_spacing(10)
        .row_spacing(10)
        .build()
}

fn dashboard_card(kicker: &str, title: &str, detail: &str) -> gtk::Box {
    let c = card();
    c.append(&styled(kicker, "kicker"));
    let title = section(title);
    title.set_max_width_chars(22);
    c.append(&title);
    let detail = note_line(detail);
    detail.set_max_width_chars(29);
    c.append(&detail);
    c
}

/// Show saved top-level skill identities, not inferred active or triggered
/// actions. Use the same catalog tags and wrapping layout for every build.
pub(super) fn overview_skill_pills<'a>(
    release: &Path,
    ids: impl IntoIterator<Item = &'a str>,
) -> gtk::Box {
    let c = builds::drafts::Catalog::new(release);
    let mut seen = std::collections::BTreeSet::new();
    let panel = vertical(4);
    panel.set_widget_name("overview-skill-pills");
    let pills = gtk::FlowBox::builder()
        .selection_mode(gtk::SelectionMode::None)
        .column_spacing(4)
        .row_spacing(4)
        .max_children_per_line(4)
        .build();
    pills.set_halign(gtk::Align::Start);
    for id in ids {
        if !seen.insert(id) {
            continue;
        }
        let Some(name) = c.gem_label(id, false) else {
            continue;
        };
        let cold = c
            .skill_detail(id)
            .and_then(|d| {
                d["tags"]
                    .as_array()
                    .map(|tags| tags.iter().any(|tag| tag == "cold"))
            })
            .unwrap_or(false);
        let tag = styled(
            &name,
            if cold {
                "skill-pill-cold"
            } else {
                "skill-pill"
            },
        );
        tag.set_tooltip_text(Some(&name));
        pills.insert(&tag, -1);
    }
    if pills.first_child().is_some() {
        panel.append(&styled("SAVED SKILLS AND EQUIPMENT GRANTS", "kicker"));
        panel.append(&pills);
    }
    panel
}

fn has_gem(data: &Value, name: &str) -> bool {
    data["gems"]
        .as_array()
        .into_iter()
        .flatten()
        .any(|g| text(g, "name") == name)
}

fn tree_counts(data: &Value) -> (usize, usize) {
    data["tree"].as_array().into_iter().flatten().fold(
        (0, 0),
        |(regular, ascendancy), n| match text(n, "allocation") {
            // Bundled legacy rows say "witch"; new local allocations say "main".
            "witch" | "main" => (regular + 1, ascendancy),
            "asc" => (regular, ascendancy + 1),
            _ => (regular, ascendancy),
        },
    )
}

fn field_notes(data: &Value) -> gtk::Expander {
    let e = gtk::Expander::new(Some("What’s tested and what’s open"));
    let c = card();
    c.append(&styled("ARCHIVED DEMON MAGUS TESTS", "kicker"));
    c.append(&label("Tested: Entangle froze campaign enemies with minions disabled. The Magus can cast the tested socketed spells and uses the Witch’s mana; Wildsurge Incantation reduced that shared mana draw in the recorded test."));
    c.append(&note_line("Open: Boss freeze, cross-caster Overgrowth and sustained mana. Socket compatibility alone does not establish that physical damage contributes to Freeze."));
    let samples = gtk::Expander::new(Some("Captured player and minion readings"));
    samples.set_child(Some(&crate::evidence_view::observations()));
    c.append(&samples);
    if !has_gem(data, "Heart of Ice") {
        c.append(&note_line("Heart of Ice is not in this revision’s gem list. Historical readings do not change this build."));
    }
    e.set_child(Some(&c));
    e
}
pub(super) fn chapter(kicker: &str, title: &str) -> gtk::Box {
    let c = vertical(12);
    c.add_css_class("overview-chapter");
    c.append(&styled(kicker, "kicker"));
    c.append(&section(title));
    c
}
fn banner() -> Option<gtk::Picture> {
    let p =
        crate::image_assets::pixbuf_from_path(&preview_assets().join("banner.png"), None).ok()?;
    let image = gtk::Picture::for_paintable(&gtk::gdk::Texture::for_pixbuf(&p));
    image.set_content_fit(gtk::ContentFit::Cover);
    image.set_can_shrink(true);
    image.set_size_request(0, 204);
    Some(image)
}
fn button_bar(stack: &gtk::Stack, links: &[(&'static str, &'static str)]) -> gtk::FlowBox {
    let bar = gtk::FlowBox::builder()
        .selection_mode(gtk::SelectionMode::None)
        .column_spacing(4)
        .row_spacing(4)
        .max_children_per_line(4)
        .build();
    bar.set_halign(gtk::Align::Start);
    for &(key, text) in links {
        bar.insert(&follow(stack, key, text), -1);
    }
    bar
}
pub(super) fn connect_anchor(
    button: &gtk::Button,
    root: &gtk::ScrolledWindow,
    document: &gtk::Box,
    target: &gtk::Box,
) {
    let (root, document, target) = (root.downgrade(), document.downgrade(), target.downgrade());
    button.connect_clicked(move |_| {
        if let (Some(root), Some(document), Some(target)) =
            (root.upgrade(), document.upgrade(), target.upgrade())
            && let Some(bounds) = target.compute_bounds(&document)
        {
            root.vadjustment().set_value(f64::from(bounds.y()) - 10.);
        }
    });
}
fn mount_overview_tree(
    scroller: &gtk::ScrolledWindow,
    doc: &gtk::Box,
    host: &gtk::Box,
    data: &Value,
    access: Option<crate::passive_view::HubAccess>,
) {
    let (doc, host) = (doc.downgrade(), host.downgrade());
    let data = data.clone();
    let done = std::cell::Cell::new(false);
    scroller.vadjustment().connect_value_changed(move |a| {
        if done.get() {
            return;
        }
        let (Some(doc), Some(host)) = (doc.upgrade(), host.upgrade()) else {
            return;
        };
        let Some(bounds) = host.compute_bounds(&doc) else {
            return;
        };
        if a.page_size() <= 0. || f64::from(bounds.y()) > a.value() + a.page_size() + 260. {
            return;
        }
        done.set(true);
        let host = host.downgrade();
        let data = data.clone();
        let access = access.clone();
        gtk::glib::idle_add_local_once(move || {
            let Some(host) = host.upgrade() else { return };
            let release = overview_release();
            while let Some(w) = host.first_child() {
                host.remove(&w);
            }
            host.append(&crate::passive_view::overview_preview(
                &release, &data, access,
            ));
        });
    });
}

thread_local! {
    static OVERVIEW_RELEASE: std::cell::RefCell<Option<std::path::PathBuf>> = const { std::cell::RefCell::new(None) };
    static OVERVIEW_BASELINE: std::cell::RefCell<Option<std::path::PathBuf>> = const { std::cell::RefCell::new(None) };
}
pub(crate) fn set_overview_release(path: &Path, baseline: &Path) {
    OVERVIEW_RELEASE.with(|p| p.replace(Some(path.into())));
    OVERVIEW_BASELINE.with(|p| p.replace(Some(baseline.into())));
}
pub(crate) fn overview_baseline() -> Option<std::path::PathBuf> {
    OVERVIEW_BASELINE.with(|p| p.borrow().clone())
}
pub(crate) fn overview_release() -> std::path::PathBuf {
    if let Some(path) = OVERVIEW_RELEASE.with(|p| p.borrow().clone()) {
        return path;
    }
    std::env::var_os("DEMON_DATA_DIR")
        .map(std::path::PathBuf::from)
        .unwrap_or_else(catalog::default_release)
}

pub(super) fn captured_overview_gear(source: &Value, plan: &Value, set: &str) -> Value {
    captured_gear(&overview_release(), source, plan, set)
}

pub(super) use builds::reference_equipment::captured_gear;
pub(super) fn captured_sheet(source: &Value, set: &str) -> gtk::Box {
    let stats = &source["sheet"]["stats"];
    let recorded_set = text(&source["current"], "weaponSet");
    let subtitle = if set == recorded_set {
        format!(
            "In-game gear · Set {set} · Level {} · Infernalist",
            stats["level"]
        )
    } else {
        format!("In-game gear · Set {set} · recorded slots only")
    };
    let c = gear_panel("Character Stats", &subtitle, true);
    if set != recorded_set {
        c.append(&note_line("No full character sheet was recorded for this weapon set. Set I totals are not copied here."));
        return c;
    }
    let source_note = text(&source["sheet"], "captured").to_owned();
    c.append(&styled("ATTRIBUTES", "kicker"));
    for (name, key, css) in [
        ("Strength", "str", "stat-fire"),
        ("Dexterity", "dex", "stat-dex"),
        ("Intelligence", "int", "stat-chaos"),
    ] {
        if stats[key].is_number() {
            c.append(&sourced_stat(
                name,
                &snapshot_value(stats, key, false),
                None,
                css,
                std::slice::from_ref(&source_note),
            ));
        }
    }
    c.append(&styled("RESISTANCES", "kicker"));
    let resistances = stat_tiles();
    for (name, key, css) in [
        ("Fire", "fire", "stat-fire"),
        ("Cold", "cold", "stat-cold"),
        ("Lightning", "lightning", "stat-lightning"),
        ("Chaos", "chaos", "stat-chaos"),
    ] {
        let Some(v) = stats[key].as_i64() else {
            continue;
        };
        let cap = stats[format!("{key}Cap")].as_i64();
        let value = cap
            .map(|cap| format!("{v}% / {cap}%"))
            .unwrap_or_else(|| format!("{v}%"));
        let lines = [snapshot_value(stats, key, true), source_note.clone()];
        resistances.insert(&sourced_stat(name, &value, None, css, &lines), -1);
    }
    c.append(&resistances);
    c.append(&styled("DEFENCES AND RESOURCES", "kicker"));
    let rows = stat_tiles();
    for (name, key) in [
        ("Maximum Life", "life"),
        ("Energy Shield", "es"),
        ("Maximum Mana", "mana"),
        ("Armour", "armour"),
        ("Evasion Rating", "evasion"),
        ("Spirit", "spirit"),
        ("Runic Ward", "ward"),
    ] {
        if stats[key].is_number() {
            rows.insert(
                &sourced_stat(
                    name,
                    &snapshot_value(stats, key, false),
                    None,
                    "",
                    std::slice::from_ref(&source_note),
                ),
                -1,
            );
        }
    }
    c.append(&rows);
    if stats["spiritFree"].is_number() {
        c.append(&styled("SPIRIT BUDGET", "kicker"));
        c.append(&sourced_stat(
            "Available Spirit",
            &snapshot_value(stats, "spiritFree", false),
            None,
            "",
            std::slice::from_ref(&source_note),
        ));
    }
    c.append(&note_line(
        "Screenshot values only, not the HTML planner’s projections.",
    ));
    c
}

fn append_periodic_life_recovery(card: &gtk::Box, profile: &Value) {
    if let Some(rule) = profile["items"]
        .as_array()
        .into_iter()
        .flatten()
        .find_map(calc::draft_sheet::PeriodicLifeRecovery::equipped_record)
    {
        card.append(&note_line(&format!(
            "Igniferis · periodic Life recovery: {}. {}. Not added to continuous regeneration.",
            rule.exact_line(),
            rule.suppression()
        )));
    }
}

pub(super) fn planned_reference_sheet(data: &Value) -> gtk::Box {
    let model = data.clone();
    planned_reference_sheet_with_conditions(
        data,
        app_core::skills::source_minion_rage_cap(&overview_release()),
        app_core::skills::source_ice_armour_available(&overview_release()),
        move |options| {
            app_core::condition_report::snapshot_with_options(&model, &overview_release(), options)
        },
    )
}
pub(super) fn planned_reference_sheet_with_conditions(
    data: &Value,
    rage_cap: Option<u16>,
    ice_available: bool,
    conditions: impl Fn(
        calc::minions::MinionOptions,
    ) -> Result<app_core::condition_report::Report, Box<dyn std::error::Error>>
    + 'static,
) -> gtk::Box {
    let c = gear_panel(
        "Character Stats",
        "Planned gear · calculated values",
        text(data, "ascendancy") == "Infernalist",
    );
    let defences = calc::defences::evaluate(data, calc::defences::Options::default()).ok();
    let verified = calc::requirements::evaluate(data, calc::requirements::Options::default()).ok();
    let resources = calc::recovery::evaluate_with_campaign(
        data,
        calc::recovery::RecoveryOptions::default(),
        Default::default(),
    )
    .ok();
    if let Some(verified) = &verified {
        c.append(&character_sheet(verified, defences.as_ref(), false));
    }
    let recoup = life_recoup_view::snapshot(data).map_err(|error| error.to_string());
    if let Some(res) = &resources {
        c.append(&verified_resources(
            res,
            &calc::runic_ward::snapshot(data),
            defences.as_ref(),
            None,
            recoup.as_ref().map_err(String::as_str),
        ));
    }
    c.append(&snapshot_passive_panel(
        data,
        verified.as_ref(),
        resources.as_ref(),
        defences.as_ref(),
        recoup.as_ref().ok(),
    ));
    append_periodic_life_recovery(&c, data);
    c.append(&crate::condition_view::panel_with_scenario(
        rage_cap,
        ice_available,
        conditions,
    ));
    c.append(&note_line("Calculated from the selected planned gear and available verified inputs. Campaign bonuses are not assumed."));
    c
}

pub fn overview_campaign(
    data: &Value,
    stack: &gtk::Stack,
    ledger: Option<&Value>,
    gem_action: Option<crate::skill_browser::GemEdit>,
    skill_view: Rc<crate::skill_browser::ViewState>,
    access: Option<crate::passive_view::HubAccess>,
) -> gtk::Widget {
    let original_model = data;
    let projected = builds::socket_projection::evaluate(data);
    let fixture = match projected.as_ref() {
        Ok(p) => &p.fixture,
        Err(e) => {
            let p = content();
            p.append(&heading("Saved socket effects could not be verified"));
            p.append(&label(&format!("{e}. Nothing was reapplied. Clear the saved socket effects on the editable copy to restore its base calculations.")));
            return scrolled(&p).upcast();
        }
    };
    let data = fixture;
    let out = vertical(14);
    out.set_margin_top(18);
    out.set_margin_bottom(20);
    out.set_margin_start(20);
    out.set_margin_end(20);
    let scroller = gtk::ScrolledWindow::builder()
        .hscrollbar_policy(gtk::PolicyType::Never)
        .vscrollbar_policy(gtk::PolicyType::Automatic)
        .hexpand(true)
        .vexpand(true)
        .child(&out)
        .build();
    scroller.set_widget_name("overview-scroll");
    let rail = vertical(6);
    rail.set_widget_name("overview-rail");
    rail.add_css_class("overview-rail");
    rail.set_margin_top(18);
    rail.set_margin_end(14);
    rail.append(&styled("On this page", "overview-rail-title"));
    let shell = crate::overview_layout::Layout::rail(&scroller, &rail);
    shell.set_vexpand(true);
    let frame = crate::overview_layout::Layout::center(&shell, 1460);
    frame.set_vexpand(true);
    let toolbar = gtk::FlowBox::builder()
        .selection_mode(gtk::SelectionMode::None)
        .column_spacing(3)
        .row_spacing(3)
        .max_children_per_line(4)
        .build();
    toolbar.set_halign(gtk::Align::Start);
    let is_magus = has_gem(data, "Demon Magus") && has_gem(data, "Entangle");
    let hero = gtk::Overlay::new();
    hero.add_css_class("overview-banner");
    if let Some(art) = banner() {
        hero.set_child(Some(&art));
    }
    let copy = vertical(7);
    copy.add_css_class("overview-banner-copy");
    copy.append(&styled("DEMON MAGUS PLANNER  /  BUILD OVERVIEW", "kicker"));
    copy.append(&heading(if is_magus {
        "Plants and frost"
    } else {
        text(data, "name")
    }));
    if is_magus {
        let intro = label(
            "Cast plant spells alongside your Demon Magus, then add cold damage and freeze for control.",
        );
        intro.set_max_width_chars(44);
        copy.append(&intro);
    }
    let level = data["level"]
        .as_u64()
        .map(|n| format!("Level {n}"))
        .unwrap_or_else(|| "Level not set".into());
    let mut sub = format!("{level} · {}", text(data, "character_class"));
    if !text(data, "ascendancy").is_empty() {
        sub.push_str(&format!(" · {}", text(data, "ascendancy")));
    }
    copy.append(&note_line(&sub));
    let release = overview_release();
    let pills = overview_skill_pills(
        &release,
        data["gems"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|row| row["id"].as_str()),
    );
    if pills.first_child().is_some() {
        copy.append(&pills);
    }
    hero.add_overlay(&copy);
    hero.set_measure_overlay(&copy, true);
    out.append(&hero);

    if data["level"].is_null() {
        let empty = card();
        empty.append(&section("Empty build"));
        empty.append(&note_line(
            "No gear, gems or allocated passives were copied into this workspace.",
        ));
        empty.append(&follow(stack, "builds", "Back to Builds"));
        out.append(&empty);
        return frame.upcast();
    }
    out.append(&toolbar);
    let guide = chapter(
        "01  /  BUILD GUIDE",
        if is_magus {
            "Ice Plant Demon Magus"
        } else {
            "Build guide"
        },
    );
    let gear = vertical(13);
    gear.add_css_class("overview-chapter");
    gear.add_css_class("overview-equipment");
    gear.set_widget_name("overview-reward-gear");
    let skills = vertical(10);
    skills.set_widget_name("overview-reward-skills");
    skills.add_css_class("overview-chapter");
    let path = chapter("04  /  PATHING", "Passive Tree");
    for (key, name, target, n) in [
        ("guide", "Build guide", &guide, 1),
        ("equipment", "Equipment", &gear, 2),
        ("skills", "Skill Gems", &skills, 3),
        ("tree", "Passive Tree", &path, 4),
    ] {
        let button = gtk::Button::with_label(name);
        button.set_widget_name(&format!("overview-jump-{key}"));
        connect_anchor(&button, &scroller, &out, target);
        toolbar.insert(&button, -1);
        let b = gtk::Button::new();
        let caption = label(&format!("{n}. {name}"));
        b.set_child(Some(&caption));
        b.add_css_class("overview-anchor");
        connect_anchor(&b, &scroller, &out, target);
        rail.append(&b);
        out.append(target);
    }

    let campaign = ledger.and_then(|m| calc::campaign::evaluate(m).ok());
    let totals = campaign.as_ref().map(|r| r.totals).unwrap_or_default();
    let (regular, ascendancy) = tree_counts(data);
    let campaign_count = campaign.as_ref().map(|r| {
        r.rows
            .iter()
            .filter(|r| matches!(r.state, calc::campaign::State::Claimed(_)))
            .count()
    });
    let campaign_status = match campaign_count {
        Some(n) => format!("{n} campaign rewards recorded as claimed"),
        None => "No saved campaign rewards are included".into(),
    };
    if is_magus {
        guide.append(&note_line("The Witch’s plant spells are the main plan. Keep casting Entangle and Thrashing Vines when minions are down; let the Demon Magus add a second layer when he is up."));
    }
    let dashboard = dashboard_grid();
    if is_magus {
        dashboard.insert(&dashboard_card("01  /  PLAY THE BUILD", "Cast the plants yourself",
            "Keep the Witch’s plant hits separate from the Magus’s socketed spells and minion actions. They share mana, not one tooltip DPS number."), -1);
        if has_gem(data, "Heart of Ice") {
            dashboard.insert(&dashboard_card("02  /  BUILD THE LOADOUT", "Wand + Heart of Ice sceptre",
                "The wand powers your casts. The sceptre supplies Spirit and the aura. Heart of Ice chills and lowers Freeze Threshold; use eligible hits for the first freeze."), -1);
        }
    }
    let route = dashboard_card(
        "03  /  PROGRESSION",
        "Build a route, don’t copy one",
        &format!(
            "{regular} regular · {ascendancy} ascendancy nodes in the current calculation. {campaign_status}."
        ),
    );
    if let Some(summary) = route.last_child().and_downcast::<gtk::Label>() {
        summary.set_widget_name("overview-guide-campaign");
    }
    let route_link = gtk::Button::with_label("See this passive route");
    route_link.set_halign(gtk::Align::Start);
    connect_anchor(&route_link, &scroller, &out, &path);
    route.append(&route_link);
    dashboard.insert(&route, -1);
    guide.append(&dashboard);
    if is_magus {
        guide.append(&field_notes(data));
    }

    let result = calc::evaluate(data);
    let resources = calc::recovery::evaluate_with_campaign(
        data,
        calc::recovery::RecoveryOptions::default(),
        totals,
    );
    let verified = calc::requirements::evaluate(
        data,
        calc::requirements::Options {
            campaign_attributes: totals.attributes,
            campaign_resistances: totals.resistances,
            // Reserved: campaign::Totals carries no act-penalty field (its
            // resistances are documented "before caps and any user-entered
            // penalty"), and the penalty must never be inferred from level.
            // Explicit 0 until a recorded penalty source exists.
            elemental_penalty: 0,
        },
    );
    let defences = calc::defences::evaluate(data, calc::defences::Options::default()).ok();

    let gear_title = vertical(4);
    gear_title.append(&styled("PROJECT DEMON MAGUS  /  LOADOUT", "kicker"));
    gear_title.append(&heading("Equipment"));
    let header_commands = crate::skill_layout::Rows::wrap(true);
    header_commands.add(&follow(stack, "equipment", "Open Equipment"));
    let diff = follow(stack, "gear-diff", "Equipment Diff");
    diff.add_css_class("overview-gear-action");
    header_commands.add(&diff);

    let plan = crate::armory::planned(data);
    let board = vertical(10);
    board.add_css_class("overview-inventory-panel");
    board.append(&note_line(&format!(
        "{} planned items · active build · select a slot to inspect",
        plan.as_object().map_or(0, |m| m.len())
    )));
    let inventory_host = vertical(0);
    board.append(&inventory_host);
    if let Ok(p) = &projected
        && !p.effects.is_empty()
    {
        let runes = card();
        runes.append(&styled("APPLIED RUNES", "kicker"));
        for e in &p.effects {
            runes.append(&label(&format!(
                "{} · socket {} · {}: {}",
                e.item_name, e.socket_number, e.rune_name, e.source_label
            )));
        }
        board.append(&runes);
    }
    let sheet = gear_panel(
        "Character Stats",
        &format!("Planned gear · {sub}"),
        text(data, "ascendancy") == "Infernalist",
    );
    match &verified {
        Ok(r) => sheet.append(&character_sheet(
            r,
            defences.as_ref(),
            campaign_count.unwrap_or_default() > 0,
        )),
        Err(e) => sheet.append(&note_line(&format!(
            "Attributes and resistances unavailable: {e}"
        ))),
    }
    let recoup = life_recoup_view::snapshot(data).map_err(|error| error.to_string());
    match &resources {
        Ok(r) => sheet.append(&verified_resources(
            r,
            &calc::runic_ward::snapshot(data),
            defences.as_ref(),
            result.as_ref().ok().map(|x| x.mana_per_second),
            recoup.as_ref().map_err(String::as_str),
        )),
        Err(e) => sheet.append(&note_line(&format!(
            "Reservation and recovery unavailable: {e}"
        ))),
    }
    sheet.append(&snapshot_passive_panel(
        data,
        verified.as_ref().ok(),
        resources.as_ref().ok(),
        defences.as_ref(),
        recoup.as_ref().ok(),
    ));
    append_periodic_life_recovery(&sheet, data);
    let condition_model = data.clone();
    sheet.append(&crate::condition_view::panel_with_scenario(
        app_core::skills::source_minion_rage_cap(&overview_release()),
        app_core::skills::source_ice_armour_available(&overview_release()),
        move |options| {
            app_core::condition_report::snapshot_projected_with_options(
                &condition_model,
                &overview_release(),
                options,
            )
        },
    ));
    if is_magus && data["workspace_id"].as_i64() == Some(0) {
        if let Ok(v) = &verified
            && let Some(s) = character_sheet_evidence(
                &calc::runic_ward::snapshot(data),
                v,
                defences.as_ref(),
                resources.as_ref().ok(),
            )
        {
            sheet.append(&s);
        }
        sheet.append(&ghazzy_sheet());
    }
    let planned_sets = gtk::Stack::new();
    planned_sets.set_widget_name("overview-planned-sets");
    planned_sets.set_hhomogeneous(false);
    planned_sets.set_vhomogeneous(false);
    let set_modes = [("I", "Set 1"), ("II", "Set 2")];
    let (inventory, planned_inspector) = reference_inventory(&plan, &sheet, stack, "planned", 1);
    inventory_host.append(&inventory);
    board.prepend(&mode_buttons(&planned_sets, &set_modes, "I"));
    planned_sets.add_named(
        &crate::overview_layout::Layout::columns(&board, &planned_inspector, 790, 59),
        Some("I"),
    );
    let mut alternate = data["_equipment_plan_set_ii"].clone();
    if !alternate.is_object() {
        alternate = plan.clone();
        if let Some(items) = alternate.as_object_mut() {
            items.remove("main");
            items.remove("off");
        }
    }
    let alternate_board = vertical(9);
    alternate_board.add_css_class("overview-inventory-panel");
    alternate_board.append(&mode_buttons(&planned_sets, &set_modes, "II"));
    let alt_stats = vertical(6);
    alt_stats.append(&note_line(
        "Planned gear · Set II. Open Equipment to view this set's other calculated stats.",
    ));
    let raw_alternate = if original_model["_equipment_plan_set_ii"].is_object() {
        original_model["_equipment_plan_set_ii"].clone()
    } else {
        builds::reference_equipment::planned_sets(original_model)[1].clone()
    };
    let selected_workspace = access.as_ref().and_then(|a| {
        a.store
            .load_workspace(a.build.id, &overview_release())
            .ok()
            .flatten()
            .map(|(_, w)| w)
    });
    let condition_model = original_model.clone();
    alt_stats.append(&crate::condition_view::panel_with_scenario(
        app_core::skills::source_minion_rage_cap(&overview_release()),
        app_core::skills::source_ice_armour_available(&overview_release()),
        move |options| {
            app_core::condition_report::snapshot_selected_with_options(
                &condition_model,
                &raw_alternate,
                selected_workspace
                    .as_ref()
                    .and_then(|w| w.equipment_edits[0].as_deref()),
                &overview_release(),
                options,
            )
        },
    ));
    let (alt_inventory, alt_inspector) =
        reference_inventory(&alternate, &alt_stats, stack, "planned", 2);
    alternate_board.append(&alt_inventory);
    planned_sets.add_named(
        &crate::overview_layout::Layout::columns(&alternate_board, &alt_inspector, 790, 59),
        Some("II"),
    );
    planned_sets.set_visible_child_name("I");
    let planned_columns = planned_sets;
    if data["workspace_id"].as_i64() == Some(0) {
        let captured: Value = serde_json::from_str(include_str!(
            "../../../assets/preview/in-game-equipment.json"
        ))
        .expect("pinned game capture");
        let choices = gtk::Stack::new();
        choices.set_widget_name("overview-gear-source");
        choices.set_hhomogeneous(false);
        choices.set_vhomogeneous(false);
        let mode = mode_buttons(
            &choices,
            &[
                ("in-game-gear", "In-game gear"),
                ("planned-gear", "Planned gear"),
            ],
            "planned-gear",
        );
        mode.insert_before(&header_commands, header_commands.first_child().as_ref());
        let sets = gtk::Stack::new();
        sets.set_widget_name("overview-capture-sets");
        sets.set_hhomogeneous(false);
        sets.set_vhomogeneous(false);
        let set_i = [("I", "Set 1"), ("II", "Set 2")];
        for (set, _) in set_i {
            let capture_board = vertical(9);
            capture_board.add_css_class("overview-inventory-panel");
            let rows = &data["_equipment_capture_sets"][usize::from(set == "II")];
            let items = if rows.is_object() {
                rows.clone()
            } else {
                captured_overview_gear(&captured, &plan, set)
            };
            let count = items
                .as_object()
                .map_or(0, |m| m.values().filter(|v| v.is_object()).count());
            let mut line = format!("{count} equipped items recorded · Weapon Set {set}");
            for key in ["main", "off"] {
                let name = text(&items[key], "name");
                if !name.is_empty() {
                    line.push_str(&format!(" · {name}"));
                }
            }
            if items["ring2"]["capture"] == "art-only" {
                line.push_str(" · right ring rolls incomplete");
            }
            capture_board.append(&note_line(&line));
            capture_board.append(&mode_buttons(&sets, &set_i, set));
            let stats = captured_sheet(&captured, set);
            let (inventory, inspector) = reference_inventory(
                &items,
                &stats,
                stack,
                "capture",
                if set == "II" { 2 } else { 1 },
            );
            capture_board.append(&inventory);
            sets.add_named(
                &crate::overview_layout::Layout::columns(&capture_board, &inspector, 790, 59),
                Some(set),
            );
        }
        choices.add_named(&sets, Some("in-game-gear"));
        choices.add_named(&planned_columns, Some("planned-gear"));
        choices.set_visible_child_name("planned-gear");
        gear.append(&crate::overview_layout::Layout::columns(
            &gear_title,
            &header_commands,
            680,
            32,
        ));
        gear.append(&choices);
    } else {
        gear.append(&crate::overview_layout::Layout::columns(
            &gear_title,
            &header_commands,
            680,
            32,
        ));
        gear.append(&planned_columns);
    }

    skills.append(&crate::skill_browser::page(
        data,
        verified.ok(),
        Some(stack),
        gem_action,
        skill_view,
    ));
    if is_magus && data["workspace_id"].as_i64() == Some(0) {
        let evidence = crate::evidence_view::overview_observations();
        evidence.add_css_class("overview-calculator");
        skills.append(&evidence);
    }

    let reward_status = note_line(&format!(
        "{regular} regular allocated · {ascendancy} ascendancy allocated. {campaign_status}."
    ));
    reward_status.set_widget_name("overview-reward-summary");
    path.append(&reward_status);
    path.append(&button_bar(
        stack,
        &[("tree", "Open route and campaign workspace")],
    ));
    let graph = vertical(0);
    graph.add_css_class("overview-tree");
    graph.set_widget_name("overview-embedded-tree");
    graph.set_height_request(555);
    graph.append(&note_line(
        "Plan preview · scroll here to load the pinned passive graph.",
    ));
    path.append(&graph);
    mount_overview_tree(&scroller, &out, &graph, data, access);
    frame.upcast()
}

pub(super) fn gem_details(v: &Value) -> Vec<String> {
    let mut rows = Vec::new();
    if let Some(cost) = v["mult"].as_u64() {
        rows.push(format!("Cost multiplier: {cost}%"));
    }
    rows.extend(
        v["stat"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(Value::as_str)
            .map(crate::clean_game_text)
            .filter(|s| !s.trim().is_empty()),
    );
    if let Some(tags) = v["tags"].as_array() {
        let tags = tags.iter().filter_map(Value::as_str).collect::<Vec<_>>();
        if !tags.is_empty() {
            rows.push(format!("Tags: {}", tags.join(" · ")));
        }
    }
    rows
}
pub(super) fn gem(
    v: &Value,
    depth: usize,
    placement: &str,
    parent: Option<&str>,
    requirements: Option<&calc::requirements::Report>,
) -> gtk::Box {
    let c = vertical(4);
    c.add_css_class(if depth == 0 { "plan-card" } else { "plan-gem" });
    let row = gtk::Box::new(gtk::Orientation::Horizontal, 8);
    let art = text(v, "art");
    let picture = if art.starts_with("poe2-gems/") {
        crate::catalog_art::picture_scaled(&format!("assets/{art}"), text(v, "name"), 34, 34)
    } else {
        boxed_art(art, text(v, "name"), 34)
    };
    if let Some(a) = picture {
        row.append(&a);
    }
    let n = text(v, "name");
    let id = v["lv"]
        .as_u64()
        .map(|l| format!("{n} · base level {l}"))
        .unwrap_or_else(|| n.into());
    let name = styled(&id, if depth == 0 { "title-2" } else { "plan-ice" });
    let details = gem_details(v);
    if !details.is_empty() {
        let tip = details.join(
            "
",
        );
        row.set_tooltip_text(Some(&tip));
        name.set_tooltip_text(Some(&tip));
    }
    let copy = vertical(2);
    copy.append(&name);
    copy.append(&styled(placement, "planner-note"));
    if let Some(r) = requirements.and_then(|report| {
        report.gems.iter().find(|r| {
            r.name == n && r.parent.as_deref() == parent && r.base_level == v["lv"].as_u64()
        })
    }) {
        let state = if r.state == calc::requirements::State::Unmet {
            "build-error"
        } else {
            "planner-note"
        };
        copy.append(&styled(&skill_req(r), state));
    }
    row.append(&copy);
    c.append(&row);
    let exp = gtk::Expander::new(Some("Gem details"));
    exp.update_property(&[gtk::accessible::Property::Label(&format!(
        "{n} gem details"
    ))]);
    let expanded = vertical(4);
    if details.is_empty() {
        expanded.append(&label("No effect text is recorded for this entry."));
    }
    for l in &details {
        let text = label(l);
        text.set_selectable(true);
        expanded.append(&text);
    }
    exp.set_child(Some(&expanded));
    c.append(&exp);
    for (ix, link) in v["links"].as_array().into_iter().flatten().enumerate() {
        let class = if link["mult"].is_u64() {
            "Support"
        } else {
            "Socketed skill"
        };
        c.append(&gem(
            link,
            depth + 1,
            &format!("Slot {} · {class}", ix + 1),
            Some(n),
            requirements,
        ));
    }
    c
}
pub fn skills(
    data: &Value,
    gem_editor: Option<crate::skill_browser::GemEdit>,
    skill_view: Rc<crate::skill_browser::ViewState>,
) -> gtk::ScrolledWindow {
    let b = content();
    let projection = match builds::socket_projection::evaluate(data) {
        Ok(p) => p,
        Err(e) => {
            b.append(&heading("Skill Gems"));
            b.append(&note_line(&format!(
                "Saved effects could not be verified: {e}"
            )));
            return scrolled(&b);
        }
    };
    let checks =
        calc::requirements::evaluate(&projection.fixture, calc::requirements::Options::default())
            .ok();
    b.append(&crate::skill_browser::page(
        &projection.fixture,
        checks,
        None,
        gem_editor,
        skill_view,
    ));
    scrolled(&b)
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    #[ignore = "requires a local GTK display"]
    fn native_overview_campaign_stat_sources() {
        gtk::init().unwrap();
        let data = calc::planned();
        let report = calc::requirements::evaluate(
            &data,
            calc::requirements::Options {
                campaign_attributes: [5, 0, 0],
                campaign_resistances: [10, 0, 0, 2],
                elemental_penalty: -20,
            },
        )
        .unwrap();
        let sheet = character_sheet(&report, None, true);
        fn visit(w: &gtk::Widget, f: &mut impl FnMut(&gtk::Widget)) {
            f(w);
            let mut child = w.first_child();
            while let Some(w) = child {
                child = w.next_sibling();
                visit(&w, f);
            }
        }
        let mut sources = Vec::new();
        visit(sheet.upcast_ref(), &mut |w| {
            if let Some(menu) = w.downcast_ref::<gtk::MenuButton>()
                && let Some(pop) = menu.popover()
                && let Some(child) = pop.child()
            {
                let mut lines = Vec::new();
                visit(&child, &mut |w| {
                    if let Some(l) = w.downcast_ref::<gtk::Label>() {
                        lines.push(l.text().to_string());
                    }
                });
                sources.push(lines);
            }
        });
        for (tile, expected) in [
            ("Strength", "Recorded campaign reward: +5 Strength"),
            ("Fire", "Recorded campaign reward: +10% Fire resistance"),
            ("Fire", "Recorded campaign penalty: -20% Fire resistance"),
            ("Chaos", "Recorded campaign reward: +2% Chaos resistance"),
        ] {
            let lines = sources
                .iter()
                .find(|r| r.first().is_some_and(|s| s == tile))
                .unwrap();
            assert!(lines.iter().any(|s| s == expected), "{tile}: {expected}");
        }
    }

    #[test]
    fn exact_skill_and_support_details() {
        let m = calc::planned();
        let g = m["gems"]
            .as_array()
            .unwrap()
            .iter()
            .find(|g| g["name"] == "Entangle")
            .unwrap();
        let l = g["links"]
            .as_array()
            .unwrap()
            .iter()
            .find(|g| g["name"] == "Freeze")
            .unwrap();
        let lines = gem_details(l);
        assert!(lines.iter().any(|l| l == "Cost multiplier: 120%"));
        assert!(
            lines
                .iter()
                .any(|l| l == "Supported Skills cause 50% more Freeze Buildup")
        );
        assert!(
            gem_details(g)
                .iter()
                .any(|l| l == "Fissure length is 8 metres")
        );
    }
}
