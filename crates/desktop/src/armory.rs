use crate::{build_view::boxed_art_scaled, content, label, vertical};
use gtk::prelude::*;
use gtk4 as gtk;
use serde_json::{Value, json};
use std::rc::Rc;

#[derive(Clone, Copy)]
struct Slot {
    id: &'static str,
    label: &'static str,
    x: i32,
    y: i32,
    w: i32,
    h: i32,
}
const SHAPE: &[Slot] = &[
    Slot {
        id: "main",
        label: "Main hand",
        x: 0,
        y: 0,
        w: 1,
        h: 3,
    },
    Slot {
        id: "off",
        label: "Off hand",
        x: 3,
        y: 0,
        w: 1,
        h: 3,
    },
    Slot {
        id: "head",
        label: "Helmet",
        x: 1,
        y: 0,
        w: 1,
        h: 1,
    },
    Slot {
        id: "amulet",
        label: "Amulet",
        x: 2,
        y: 0,
        w: 1,
        h: 1,
    },
    Slot {
        id: "body",
        label: "Body",
        x: 1,
        y: 1,
        w: 1,
        h: 1,
    },
    Slot {
        id: "gloves",
        label: "Gloves",
        x: 2,
        y: 1,
        w: 1,
        h: 1,
    },
    Slot {
        id: "boots",
        label: "Boots",
        x: 1,
        y: 2,
        w: 1,
        h: 1,
    },
    Slot {
        id: "belt",
        label: "Belt",
        x: 2,
        y: 2,
        w: 1,
        h: 1,
    },
    Slot {
        id: "life",
        label: "Life flask",
        x: 0,
        y: 3,
        w: 1,
        h: 1,
    },
    Slot {
        id: "ring1",
        label: "Left ring",
        x: 1,
        y: 3,
        w: 1,
        h: 1,
    },
    Slot {
        id: "ring2",
        label: "Right ring",
        x: 2,
        y: 3,
        w: 1,
        h: 1,
    },
    Slot {
        id: "mana",
        label: "Mana flask",
        x: 3,
        y: 3,
        w: 1,
        h: 1,
    },
    Slot {
        id: "charm1",
        label: "Charm 1",
        x: 0,
        y: 4,
        w: 1,
        h: 1,
    },
    Slot {
        id: "charm2",
        label: "Charm 2",
        x: 1,
        y: 4,
        w: 1,
        h: 1,
    },
    Slot {
        id: "charm3",
        label: "Charm 3",
        x: 2,
        y: 4,
        w: 1,
        h: 1,
    },
];
pub type SocketPanel = Rc<dyn Fn(&str) -> Option<gtk::Box>>;
pub struct Refresh {
    pub widget: gtk::Box,
    pub detail: Rc<dyn Fn()>,
}
fn text<'a>(v: &'a Value, k: &str) -> &'a str {
    v[k].as_str().unwrap_or("")
}
fn note(s: &str) -> gtk::Label {
    let l = label(s);
    l.add_css_class("planner-note");
    l
}
fn mini(s: &str) -> gtk::Label {
    let l = gtk::Label::new(Some(s));
    l.set_ellipsize(gtk::pango::EllipsizeMode::End);
    l.set_max_width_chars(14);
    l.set_width_chars(8);
    l
}
pub(super) fn safe_art(i: &Value, sz: i32, texture: i32) -> Option<gtk::Picture> {
    let id = i["id"].as_str().unwrap_or("");
    let module = if id.starts_with("unique:") {
        catalog::Module::Uniques
    } else {
        catalog::Module::Bases
    };
    if let Some(art) = crate::catalog_art::patched_picture(
        &crate::build_view::overview_release(),
        module,
        id,
        text(i, "name"),
        sz,
        texture,
    ) {
        return Some(art);
    }
    i["art"]
        .as_str()
        .and_then(|a| boxed_art_scaled(a, text(i, "name"), sz, texture))
        .or_else(|| {
            i["catalog_art"]
                .as_str()
                .and_then(|a| crate::catalog_art::picture_scaled(a, text(i, "name"), sz, texture))
        })
}
/// RePoE stores weapon time in milliseconds, flask duration in tenths
/// of a second and base crit in hundredths of a percentage point. Separately
/// captured tooltip values have already been formatted and aren't converted.
pub(super) fn item_property(key: &str, v: &Value, base_units: bool) -> Option<(String, String)> {
    let (label, scale, suffix) = match (key, base_units) {
        ("spirit", _) => ("Base Spirit".into(), 1., ""),
        ("Spirit", _) => ("Displayed Spirit".into(), 1., ""),
        ("energy_shield", _) => ("Energy Shield".into(), 1., ""),
        ("ward", _) => ("Runic Ward".into(), 1., ""),
        ("attack_time", true) => ("Base attack time".into(), 0.001, " s"),
        ("critical_strike_chance", true) => ("Base critical hit chance".into(), 0.01, "%"),
        ("duration", true) => ("Base duration".into(), 0.1, " s"),
        ("mana_per_use", _) => ("Mana per use".into(), 1., ""),
        ("life_per_use", _) => ("Life per use".into(), 1., ""),
        ("charges_max", _) => ("Maximum charges".into(), 1., ""),
        _ => (crate::friendly(key), 1., ""),
    };
    let number = |n: f64| {
        format!("{:.3}", n * scale)
            .trim_end_matches('0')
            .trim_end_matches('.')
            .to_owned()
    };
    let value = if let Some(s) = v.as_str() {
        s.to_owned()
    } else if let Some([a, b]) = v["min"]
        .as_f64()
        .zip(v["max"].as_f64())
        .map(|(a, b)| [a, b])
    {
        if a == b {
            format!("{}{suffix}", number(a))
        } else {
            format!("{}–{}{suffix}", number(a), number(b))
        }
    } else {
        format!("{}{suffix}", number(v.as_f64()?))
    };
    (!value.is_empty()).then_some((label, value))
}

const UNRECORDED_ITEM: &str = "This slot isn't recorded. No item or stat is inferred.";

fn item_name(i: &Value) -> &str {
    i["name"]
        .as_str()
        .filter(|n| !n.is_empty())
        .unwrap_or("Not recorded")
}

#[derive(Clone, Copy)]
enum DetailTone {
    Property,
    Implicit,
    Note,
    Mod,
    Heading,
    SocketEffect,
    BondedEffect,
}

fn item_subtitle(i: &Value) -> String {
    if i.is_null() {
        return "No item assigned".into();
    }
    ["baseName", "category", "rarity"]
        .into_iter()
        .filter_map(|k| {
            i[k].as_str()
                .filter(|s| !s.is_empty() && *s != item_name(i))
        })
        .collect::<Vec<_>>()
        .join(" · ")
}

fn applied_socket_ids(i: &Value) -> Option<Vec<Option<&str>>> {
    if let Some(rows) = i["applied_sockets"].as_array() {
        Some(rows.iter().map(Value::as_str).collect())
    } else {
        i["applied_socket"].as_str().map(|id| vec![Some(id)])
    }
}
fn applied_socket_effect(item: &Value, id: &str) -> Option<&'static str> {
    let catalog = calc::socket_effects::catalog();
    let base = &catalog["bases"][item["slot"].as_str()?];
    if base["id"] != item["id"] {
        return None;
    }
    let target = base["target"].as_str()?;
    catalog["runes"][format!("Metadata/Items/SoulCores/{id}")]["targets"][target]["label"].as_str()
}

fn item_rows(i: &Value) -> Vec<(DetailTone, String)> {
    if i.is_null() {
        return vec![(DetailTone::Note, UNRECORDED_ITEM.into())];
    }
    let mut rows = Vec::new();
    if let Some(props) = i["properties"].as_object() {
        for (k, v) in props {
            if let Some((key, value)) = item_property(k, v, i["catalog_base_units"] == true) {
                rows.push((DetailTone::Property, format!("{key}: {value}")));
            }
        }
    }
    if let Some(rule) = calc::draft_sheet::PeriodicLifeRecovery::equipped_record(i)
        && !i["lines"]
            .as_array()
            .is_some_and(|lines| lines.iter().any(|line| line == &rule.exact_line()))
    {
        rows.push((
            DetailTone::Note,
            format!(
                "Active catalog rule · {}. Captured rolls below are unchanged.",
                rule.exact_line()
            ),
        ));
    }
    if let Some(l) = i["level"]
        .as_u64()
        .or_else(|| i["requirements"]["level"].as_u64())
    {
        rows.push((DetailTone::Property, format!("Requires Level {l}")));
    }
    for (key, name) in [
        ("strength", "Strength"),
        ("dexterity", "Dexterity"),
        ("intelligence", "Intelligence"),
    ] {
        if i["properties"].get(format!("Requires {name}")).is_none()
            && let Some(n) = i["requirements"][key].as_u64().filter(|n| *n != 0)
        {
            rows.push((DetailTone::Property, format!("Requires {name}: {n}")));
        }
    }
    if let Some(l) = i["ilvl"].as_u64() {
        rows.push((DetailTone::Note, format!("Item level {l}")));
    }
    let granted = i["granted"].as_str().into_iter().chain(
        i["granted"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(Value::as_str),
    );
    for name in granted {
        rows.push((
            DetailTone::Implicit,
            format!("Grants Skill: {}", crate::clean_game_text(name)),
        ));
    }
    // The checked Demon Magus projection appends these exact effect lines to
    // the end of "lines". Move only that verified suffix into the socket section.
    let applied = applied_socket_ids(i);
    let scoped_lines = applied
        .clone()
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|id| applied_socket_effect(i, id))
        .collect::<Vec<_>>();
    let lines = i["lines"].as_array();
    let omit_suffix = lines
        .filter(|_| i["_checked_socket_modifier_lines"] == true)
        .is_some_and(|lines| {
            lines.len() >= scoped_lines.len()
                && lines[lines.len() - scoped_lines.len()..]
                    .iter()
                    .zip(&scoped_lines)
                    .all(|(line, effect)| line.as_str() == Some(*effect))
        });
    for line in i["innate"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(Value::as_str)
    {
        rows.push((DetailTone::Implicit, crate::clean_game_text(line)));
    }
    if let Some(lines) = lines {
        let count = if omit_suffix {
            lines.len() - scoped_lines.len()
        } else {
            lines.len()
        };
        for line in lines[..count].iter().filter_map(Value::as_str) {
            rows.push((DetailTone::Mod, crate::clean_game_text(line)));
        }
    }
    if i["corrupted"] == true {
        rows.push((
            DetailTone::Note,
            i["corruption"].as_str().unwrap_or("Corrupted").into(),
        ));
    }
    if let Some(finish) = i["finish"].as_str() {
        rows.push((DetailTone::Note, finish.into()));
    }
    if let Some(name) = i["grantedPassive"]["name"].as_str()
        && let Some(stats) = i["grantedPassive"]["stats"].as_array()
    {
        let effects = stats
            .iter()
            .filter_map(Value::as_str)
            .collect::<Vec<_>>()
            .join(" · ");
        if !effects.is_empty() {
            rows.push((
                DetailTone::Implicit,
                format!("{name}: {effects} · one allocation only"),
            ));
        }
    }
    if let Some(kind) = i["captured_kind"].as_str()
        && i["capture"] != "art-only"
    {
        let kind = if let Some(set) = i["weaponSet"].as_str() {
            format!("In-game tooltip · Weapon Set {set}")
        } else {
            kind.to_owned()
        };
        rows.push((DetailTone::Note, format!("{kind} · item level not shown")));
    }
    if let Some(obs) = i["evidence"].as_str() {
        rows.push((DetailTone::Note, obs.into()));
    }
    if i["capture"] == "art-only" {
        rows.push((
            DetailTone::Note,
            "Base identified by artwork only. Exact rolls were not recorded.".into(),
        ));
    }
    if let Some(records) = i["sockets"].as_array().filter(|_| applied.is_none()) {
        rows.push((DetailTone::Heading, "Item sockets".into()));
        if records.is_empty() {
            rows.push((DetailTone::Note, "No sockets recorded.".into()));
        }
        for (ix, data) in records.iter().enumerate() {
            let shown = i["socket_details"].get(ix).unwrap_or(data);
            let status = match data["state"].as_str() {
                Some("empty") => "Empty".to_owned(),
                Some("filled") => shown["name"]
                    .as_str()
                    .or_else(|| data["id"].as_str())
                    .unwrap_or("Filled; identity not recorded")
                    .to_owned(),
                _ => "Occupied marker recorded; contents unknown".to_owned(),
            };
            rows.push((DetailTone::Note, format!("Socket {}: {status}", ix + 1)));
            if data["state"] == "filled" {
                for (key, tone) in [
                    ("effects", DetailTone::SocketEffect),
                    ("bonded_effects", DetailTone::BondedEffect),
                ] {
                    for effect in shown[key]
                        .as_array()
                        .into_iter()
                        .flatten()
                        .filter_map(Value::as_str)
                    {
                        let effect = crate::clean_game_text(effect);
                        rows.push((
                            tone,
                            if key == "bonded_effects" {
                                format!("Bonded (not applied): {effect}")
                            } else {
                                effect
                            },
                        ));
                    }
                }
            }
        }
    }
    if !i["sockets"].is_array() || applied.is_some() {
        rows.push((DetailTone::Heading, "Item sockets".into()));
        if applied.is_none() {
            rows.push((DetailTone::Note, "Socket count not recorded.".into()));
        }
    }
    for (ix, id) in applied.into_iter().flatten().enumerate() {
        let Some(id) = id else {
            rows.push((DetailTone::Note, format!("Socket {}: Empty", ix + 1)));
            continue;
        };
        if id == "unknown" {
            rows.push((
                DetailTone::Note,
                format!("Socket {}: contents unknown", ix + 1),
            ));
            continue;
        }
        let rune = calc::socket_effects::catalog()["runes"]
            .get(format!("Metadata/Items/SoulCores/{id}"))
            .and_then(|r| r["name"].as_str());
        rows.push((
            DetailTone::Note,
            match rune {
                Some(name) => format!(
                    "Socket {}: {name} · ordinary rune applied to the planned calculation",
                    ix + 1
                ),
                None => format!("Socket {}: augment effect not recorded", ix + 1),
            },
        ));
        if omit_suffix && let Some(effect) = applied_socket_effect(i, id) {
            rows.push((DetailTone::SocketEffect, crate::clean_game_text(effect)));
        }
    }
    rows
}

fn hover_label(text: &str, class: &str) -> gtk::Label {
    let l = gtk::Label::new(Some(text));
    l.add_css_class(class);
    l.set_wrap(true);
    l.set_wrap_mode(gtk::pango::WrapMode::WordChar);
    l.set_justify(gtk::Justification::Center);
    l.set_max_width_chars(47);
    l.set_xalign(0.5);
    l
}

fn item_hover_card(slot: &Slot, item: &Value) -> gtk::Box {
    item_card(slot, item, false)
}

fn item_card(slot: &Slot, item: &Value, selectable: bool) -> gtk::Box {
    let card = vertical(0);
    card.set_widget_name(if selectable {
        "gear-selected-item-card"
    } else {
        "gear-hover-card"
    });
    card.add_css_class("gear-hover-card");
    card.add_css_class(match item["rarity"].as_str() {
        Some("Rare") => "gear-hover-rare",
        Some("Unique") => "gear-hover-unique",
        Some("Magic") => "gear-hover-magic",
        _ => "gear-hover-normal",
    });
    let head = vertical(3);
    head.add_css_class("gear-hover-header");
    let title = if item.is_null() {
        slot.label
    } else {
        item_name(item)
    };
    let title = hover_label(title, "gear-hover-title");
    title.set_selectable(selectable);
    head.append(&title);
    let subtitle = item_subtitle(item);
    if !subtitle.is_empty() {
        let subtitle = hover_label(&subtitle, "gear-hover-subtitle");
        subtitle.set_selectable(selectable);
        head.append(&subtitle);
    }
    card.append(&head);
    let body = vertical(4);
    body.add_css_class("gear-hover-body");
    for (tone, text) in item_rows(item) {
        let row = hover_label(
            &text,
            match tone {
                DetailTone::Property => "gear-hover-property",
                DetailTone::Implicit => "gear-hover-implicit",
                DetailTone::Mod => "gear-hover-mod",
                DetailTone::Note => "gear-hover-note",
                DetailTone::Heading => "gear-hover-section",
                DetailTone::SocketEffect => "gear-hover-socket-effect",
                DetailTone::BondedEffect => "gear-hover-bonded-effect",
            },
        );
        row.set_selectable(selectable);
        body.append(&row);
    }
    if let Some(marks) = socket_marks(item) {
        marks.set_halign(gtk::Align::Center);
        body.append(&marks);
    }
    card.append(&body);
    card
}

/// A persistent read-only item tooltip. Optional actions are provided by the
/// caller so viewing a captured item can never invoke planned item edit logic.
pub(super) fn selected_item_card(
    items: &Value,
    key: &str,
    actions: Option<&SocketPanel>,
    show_heading: bool,
) -> gtk::Box {
    let pane = vertical(9);
    pane.set_widget_name("equipment-selected-slot");
    pane.add_css_class("overview-item-detail");
    let Some(slot) = SHAPE.iter().find(|s| s.id == key) else {
        pane.append(&note("No known equipment slot was selected."));
        return pane;
    };
    if show_heading {
        let title = label(&format!("Selected slot: {}", slot.label));
        title.add_css_class("title-3");
        pane.append(&title);
    }
    let card = item_card(slot, &items[slot.id], true);
    pane.append(&card);
    if let Some(action) = actions.and_then(|get| get(slot.id)) {
        pane.append(&action);
    }
    pane
}

#[cfg(test)]
fn selected_slot_card(items: &Value, key: &str, actions: Option<&SocketPanel>) -> gtk::Box {
    selected_item_card(items, key, actions, true)
}
// GTK wraps custom content in a theme-owned tooltip. Scope the transparent
// outer shell to this card while it is attached, then restore the shared shell
// before GTK reuses it for an ordinary tooltip.
fn style_gear_hover_shell(card: &gtk::Box) {
    let shell: Rc<std::cell::RefCell<Option<gtk::glib::WeakRef<gtk::Widget>>>> =
        Rc::new(std::cell::RefCell::new(None));
    card.connect_parent_notify(move |card| {
        if let Some(old) = shell.borrow_mut().take().and_then(|w| w.upgrade()) {
            old.remove_css_class("gear-hover-shell");
        }
        let mut ancestor = card.parent();
        while let Some(widget) = ancestor {
            if widget.css_name() == "tooltip" {
                widget.add_css_class("gear-hover-shell");
                shell.replace(Some(widget.downgrade()));
                break;
            }
            ancestor = widget.parent();
        }
    });
}

/// On native hover GTK owns popup timing, surface constraints and dismissal.
/// The persistent keyboard inspector uses the very same evidence rows.
fn bind_slot_tooltip(button: &gtk::ToggleButton, slot: &Slot, item: &Value) {
    let title = format!("{} · {}", slot.label, item_name(item));
    button.update_property(&[gtk::accessible::Property::Label(&title)]);
    let (slot, item) = (*slot, item.clone());
    button.set_has_tooltip(true);
    button.connect_query_tooltip(move |_, _, _, _, tooltip| {
        let card = item_hover_card(&slot, &item);
        card.set_hexpand(true);
        card.set_vexpand(true);
        style_gear_hover_shell(&card);
        tooltip.set_custom(Some(&card));
        true
    });
}

fn fill(p: &gtk::Box, slot: &Slot, i: &Value, sockets: Option<&SocketPanel>) {
    while let Some(w) = p.first_child() {
        p.remove(&w);
    }
    let h = label(slot.label);
    h.add_css_class("kicker");
    p.append(&h);
    let title = label(item_name(i));
    title.add_css_class("title-2");
    title.set_selectable(true);
    p.append(&title);
    if i.is_null() {
        p.append(&note(UNRECORDED_ITEM));
        return;
    }
    if let Some(art) = safe_art(i, 104, 160) {
        art.set_halign(gtk::Align::Start);
        p.append(&art);
    }
    let subtitle = item_subtitle(i);
    if !subtitle.is_empty() {
        p.append(&note(&subtitle));
    }
    for (tone, text) in item_rows(i) {
        let row = match tone {
            DetailTone::Note => note(&text),
            DetailTone::Property | DetailTone::Implicit | DetailTone::Mod => {
                let row = label(&text);
                row.set_selectable(true);
                row
            }
            DetailTone::Heading => {
                let row = label(&text);
                row.add_css_class("kicker");
                row
            }
            DetailTone::SocketEffect | DetailTone::BondedEffect => {
                let row = label(&text);
                row.add_css_class(if matches!(tone, DetailTone::BondedEffect) {
                    "gear-hover-bonded-effect"
                } else {
                    "gear-hover-socket-effect"
                });
                row.set_selectable(true);
                row
            }
        };
        p.append(&row);
    }
    for id in applied_socket_ids(i).into_iter().flatten().flatten() {
        if let Some(icon) = crate::equipment::socket_icon(id, 30) {
            p.append(&icon);
        }
    }
    if let Some(contents) = sockets.and_then(|get| get(slot.id)) {
        p.append(&contents);
    }
}
pub(super) fn socket_marks(item: &Value) -> Option<gtk::Box> {
    let sockets = if let Some(ids) = applied_socket_ids(item) {
        ids.into_iter()
            .map(|id| match id {
                Some("unknown") => sockets::Socket::Unknown,
                Some(id) => sockets::Socket::Filled(id.into()),
                None => sockets::Socket::Empty,
            })
            .collect::<Vec<_>>()
    } else {
        item["sockets"]
            .as_array()?
            .iter()
            .map(|s| sockets::Socket::from_json(s).unwrap_or(sockets::Socket::Unknown))
            .collect()
    };
    if sockets.is_empty() {
        return None;
    }
    let marks = gtk::Box::new(gtk::Orientation::Horizontal, 4);
    marks.add_css_class("armory-sockets");
    marks.set_halign(gtk::Align::End);
    marks.set_valign(gtk::Align::Start);
    marks.set_can_target(false);
    for (index, s) in sockets.into_iter().take(6).enumerate() {
        let frame = gtk::Box::new(gtk::Orientation::Horizontal, 0);
        frame.set_widget_name(&format!("item-socket-{}", index + 1));
        frame.add_css_class("armory-socket");
        frame.add_css_class(match s {
            sockets::Socket::Filled(_) => "armory-socket-filled",
            sockets::Socket::Empty => "armory-socket-empty",
            sockets::Socket::Unknown => "armory-socket-unknown",
        });
        frame.set_can_target(false);
        let art = s.id().and_then(|id| {
            let detail = item["socket_details"].get(index);
            detail
                .and_then(|d| d["art"].as_str())
                .and_then(|path| {
                    crate::catalog_art::picture_scaled(
                        path,
                        detail
                            .and_then(|d| d["name"].as_str())
                            .unwrap_or("Socket augment"),
                        17,
                        34,
                    )
                })
                .map(|w| w.upcast::<gtk::Widget>())
                .or_else(|| crate::equipment::socket_icon(id, 17).map(|w| w.upcast()))
        });
        let content = art.unwrap_or_else(|| {
            gtk::Label::new(Some(match s {
                sockets::Socket::Empty => "·",
                sockets::Socket::Unknown => "?",
                sockets::Socket::Filled(_) => "◆",
            }))
            .upcast()
        });
        content.set_halign(gtk::Align::Center);
        content.set_valign(gtk::Align::Center);
        content.set_hexpand(true);
        content.set_vexpand(true);
        content.set_can_target(false);
        frame.append(&content);
        marks.append(&frame);
    }
    Some(marks)
}
pub fn view(items: &Value, sockets: Option<SocketPanel>) -> Refresh {
    view_inner(items, sockets, false, None, None)
}
pub(super) type SlotPick = Rc<dyn Fn(&str)>;
#[cfg(test)]
pub(super) fn view_pick(items: &Value, initial: &str, pick: SlotPick) -> Refresh {
    view_inner(items, None, false, Some(initial), Some(pick))
}
// Exact zero-based translation of the HTML's 16-column, 8-row inventory.
const SILHOUETTE: [(&str, i32, i32, i32, i32); 15] = [
    ("main", 0, 0, 4, 4),
    ("off", 12, 0, 4, 4),
    ("head", 6, 0, 4, 2),
    ("body", 6, 2, 4, 3),
    ("amulet", 10, 2, 2, 1),
    ("ring1", 4, 3, 2, 1),
    ("ring2", 10, 3, 2, 1),
    ("gloves", 2, 4, 4, 2),
    ("boots", 10, 4, 4, 2),
    ("belt", 6, 5, 4, 1),
    ("life", 3, 6, 2, 2),
    ("charm1", 5, 6, 2, 2),
    ("charm2", 7, 6, 2, 2),
    ("charm3", 9, 6, 2, 2),
    ("mana", 11, 6, 2, 2),
];

fn inventory_density(width: i32) -> (i32, i32) {
    (
        (width * 96 / 1000).clamp(34, 62),
        if width < 440 { 3 } else { 5 },
    )
}

mod inventory {
    use super::*;
    use gtk::glib;
    use gtk::subclass::prelude::*;
    #[derive(Default)]
    pub struct Board;
    #[gtk::glib::object_subclass]
    impl ObjectSubclass for Board {
        const NAME: &'static str = "DemonMagusInventorySilhouette";
        type Type = super::InventoryBoard;
        type ParentType = gtk::Widget;
    }
    impl ObjectImpl for Board {
        fn dispose(&self) {
            while let Some(w) = self.obj().first_child() {
                w.unparent();
            }
        }
    }
    impl WidgetImpl for Board {
        fn request_mode(&self) -> gtk::SizeRequestMode {
            gtk::SizeRequestMode::HeightForWidth
        }
        fn measure(&self, ori: gtk::Orientation, width: i32) -> (i32, i32, i32, i32) {
            if ori == gtk::Orientation::Horizontal {
                return (310, 632, -1, -1);
            }
            let (rh, gap) = inventory_density(if width > 0 { width } else { 632 });
            let h = 8 * rh + 7 * gap;
            (h, h, -1, -1)
        }
        fn size_allocate(&self, width: i32, _height: i32, _baseline: i32) {
            let (rh, gap) = inventory_density(width);
            let col = |i| (width + gap) * i / 16;
            let row = |i| (rh + gap) * i;
            let mut child = self.obj().first_child();
            for (name, x, y, w, h) in SILHOUETTE {
                let Some(slot) = child else { break };
                child = slot.next_sibling();
                let mut top = row(y);
                let mut height = row(h) - gap;
                if name.starts_with("charm") {
                    top += (rh + gap) / 2;
                    height = rh;
                }
                let pos = gtk::gsk::Transform::new()
                    .translate(&gtk::graphene::Point::new(col(x) as f32, top as f32));
                slot.allocate((col(x + w) - col(x) - gap).max(0), height, -1, Some(pos));
            }
        }
        fn snapshot(&self, s: &gtk::Snapshot) {
            let this = self.obj();
            let mut child = this.first_child();
            while let Some(w) = child {
                this.snapshot_child(&w, s);
                child = w.next_sibling();
            }
        }
    }
}
gtk::glib::wrapper! {
    pub struct InventoryBoard(ObjectSubclass<inventory::Board>)
        @extends gtk::Widget, @implements gtk::Accessible, gtk::Buildable, gtk::ConstraintTarget;
}

#[cfg(test)]
pub(super) fn overview_view(items: &Value) -> (InventoryBoard, gtk::Expander) {
    overview_with_actions(items, None, None)
}
#[cfg(test)]
pub(super) fn overview_with_actions(
    items: &Value,
    actions: Option<SocketPanel>,
    initial: Option<&str>,
) -> (InventoryBoard, gtk::Expander) {
    let detail = vertical(5);
    detail.add_css_class("overview-item-detail");
    let inspector = gtk::Expander::new(Some("Selected item"));
    inspector.set_child(Some(&detail));
    let initial_slot = initial
        .and_then(|id| SHAPE.iter().find(|s| s.id == id))
        .unwrap_or(&SHAPE[0]);
    fill(
        &detail,
        initial_slot,
        &items[initial_slot.id],
        actions.as_ref(),
    );
    inspector.set_expanded(initial.is_some());
    let board = silhouette(
        items,
        initial,
        Rc::new({
            let (items, fold, detail) = (items.clone(), inspector.downgrade(), detail.downgrade());
            move |key| {
                if let (Some(fold), Some(detail), Some(slot)) = (
                    fold.upgrade(),
                    detail.upgrade(),
                    SHAPE.iter().find(|s| s.id == key),
                ) {
                    fill(&detail, slot, &items[key], actions.as_ref());
                    let exact = items[key]["name"].as_str().unwrap_or(slot.label);
                    fold.set_label(Some(&format!("Selected slot: {} · {exact}", slot.label)));
                    fold.set_expanded(true);
                }
            }
        }),
    );
    (board, inspector)
}

/// The same 16-column silhouette in Overview and Equipment. Selection is
/// local UI state; mounting or changing the initial slot never fires a pick.
pub(super) fn silhouette(items: &Value, initial: Option<&str>, pick: SlotPick) -> InventoryBoard {
    let board: InventoryBoard = gtk::glib::Object::new();
    board.set_widget_name("overview-inventory");
    board.set_hexpand(true);
    board.update_property(&[gtk::accessible::Property::Label("Equipment slots")]);
    let initial = initial
        .filter(|id| SHAPE.iter().any(|s| s.id == *id))
        .unwrap_or(SHAPE[0].id);
    let mut initial_button = None;
    let mut group: Option<gtk::ToggleButton> = None;
    for (key, _, _, _, _) in SILHOUETTE {
        let slot = SHAPE
            .iter()
            .find(|s| s.id == key)
            .expect("known inventory slot");
        let i = &items[key];
        let name = i["name"]
            .as_str()
            .filter(|n| !n.is_empty())
            .unwrap_or(slot.label);
        let b = gtk::ToggleButton::new();
        b.set_widget_name(&format!("overview-slot-{key}"));
        b.add_css_class("overview-slot");
        b.add_css_class(match i["rarity"].as_str() {
            Some("Unique") => "overview-unique",
            Some("Rare") => "overview-rare",
            Some("Magic") => "overview-magic",
            _ if i.is_null() || i["capture"] == "art-only" => "overview-unrecorded",
            _ => "overview-normal",
        });
        b.set_overflow(gtk::Overflow::Hidden);
        let body = vertical(0);
        let image_box = gtk::Overlay::new();
        image_box.set_vexpand(true);
        image_box.set_hexpand(true);
        if let Some(art) = safe_art(i, 0, 368) {
            art.set_content_fit(gtk::ContentFit::Contain);
            art.set_hexpand(true);
            art.set_vexpand(true);
            image_box.set_child(Some(&art));
        } else {
            let blank = gtk::Image::from_icon_name(if i.is_null() {
                "list-add-symbolic"
            } else {
                "image-missing-symbolic"
            });
            blank.add_css_class("overview-slot-placeholder");
            blank.set_pixel_size(18);
            blank.set_halign(gtk::Align::Center);
            blank.set_valign(gtk::Align::Center);
            image_box.set_child(Some(&blank));
        }
        if let Some(marks) = socket_marks(i) {
            marks.set_widget_name(&format!("overview-sockets-{key}"));
            marks.set_halign(gtk::Align::Center);
            marks.set_valign(gtk::Align::End);
            image_box.add_overlay(&marks);
        }
        body.append(&image_box);
        let caption = gtk::Label::new(Some(name));
        caption.set_xalign(0.5);
        caption.set_ellipsize(gtk::pango::EllipsizeMode::End);
        caption.add_css_class("overview-slot-caption");
        body.append(&caption);
        b.set_child(Some(&body));
        bind_slot_tooltip(&b, slot, i);
        if let Some(lead) = &group {
            b.set_group(Some(lead));
        } else {
            group = Some(b.clone());
        }
        let pick = pick.clone();
        b.connect_clicked(move |b| {
            b.set_active(true);
            pick(key);
        });
        if key == initial {
            initial_button = Some(b.clone());
        }
        b.set_parent(&board);
    }
    if let Some(lead) = initial_button {
        lead.set_active(true);
    }
    board
}

#[test]
fn overview_silhouette_leaves_gaps_and_keeps_all_slots_disjoint() {
    let mut used = std::collections::BTreeSet::new();
    for (_, x, y, w, h) in SILHOUETTE {
        assert!(x + w <= 16 && y + h <= 8);
        for col in x..x + w {
            for row in y..y + h {
                assert!(used.insert((col, row)));
            }
        }
    }
    assert_eq!(SILHOUETTE.len(), SHAPE.len());
    assert!(!used.contains(&(5, 0)) && !used.contains(&(11, 1)));
    assert_eq!(inventory_density(632), (60, 5));
}

fn view_inner(
    items: &Value,
    sockets: Option<SocketPanel>,
    inline: bool,
    initial: Option<&str>,
    pick: Option<SlotPick>,
) -> Refresh {
    let root = vertical(7);
    let pane = gtk::Paned::builder()
        .orientation(gtk::Orientation::Horizontal)
        .vexpand(true)
        .wide_handle(true)
        .position(440)
        .build();
    pane.set_shrink_start_child(false);
    pane.set_shrink_end_child(true);
    let board = gtk::Grid::builder()
        .column_homogeneous(true)
        .column_spacing(6)
        .row_spacing(6)
        .valign(gtk::Align::Start)
        .hexpand(true)
        .build();
    let board_scroll = gtk::ScrolledWindow::builder()
        .hexpand(true)
        .vexpand(true)
        .build();
    board_scroll.set_min_content_width(286);
    board_scroll.set_hscrollbar_policy(gtk::PolicyType::Never);
    let detail = content();
    detail.add_css_class("plan-card");
    let detail_scroll = gtk::ScrolledWindow::builder()
        .hexpand(true)
        .vexpand(true)
        .build();
    detail_scroll.set_min_content_width(220);
    detail_scroll.set_hscrollbar_policy(gtk::PolicyType::Never);
    let detail_fold = inline.then(|| gtk::Expander::new(Some("Selected item details")));
    if let Some(detail_fold) = &detail_fold {
        detail_fold.set_child(Some(&detail));
        root.append(&board);
        root.append(detail_fold);
    } else {
        board_scroll.set_child(Some(&board));
        detail_scroll.set_child(Some(&detail));
        pane.set_start_child(Some(&board_scroll));
        pane.set_end_child(Some(&detail_scroll));
        root.append(&pane);
    }
    let model = Rc::new(items.clone());
    let mut group: Option<gtk::ToggleButton> = None;
    let initial = initial
        .and_then(|id| SHAPE.iter().position(|s| s.id == id))
        .unwrap_or(0);
    let active = Rc::new(std::cell::Cell::new(initial));
    let mut initial_button = None;
    let render: Rc<dyn Fn()> = {
        let model = model.clone();
        let d = detail.downgrade();
        let a = active.clone();
        let scroll = detail_scroll.downgrade();
        Rc::new(move || {
            let slot = &SHAPE[a.get()];
            let Some(d) = d.upgrade() else { return };
            fill(&d, slot, &model[slot.id], sockets.as_ref());
            if let Some(s) = scroll.upgrade() {
                s.vadjustment().set_value(0.);
            }
        })
    };
    for (ix, slot) in SHAPE.iter().enumerate() {
        let i = &model[slot.id];
        let b = gtk::ToggleButton::new();
        b.set_widget_name(&format!("armory-{}", slot.id));
        b.add_css_class("gear-slot");
        let body = vertical(4);
        body.set_halign(gtk::Align::Center);
        body.set_valign(gtk::Align::Center);
        let art_height = if slot.h > 1 { 99 } else { 40 };
        if let Some(art) = safe_art(i, art_height, if slot.h > 1 { 292 } else { 72 }) {
            art.set_halign(gtk::Align::Center);
            let illustrated = gtk::Overlay::new();
            illustrated.set_child(Some(&art));
            if let Some(marks) = socket_marks(i) {
                illustrated.add_overlay(&marks);
            }
            body.append(&illustrated);
        }
        let title = if inline {
            label(slot.label)
        } else {
            mini(slot.label)
        };
        if inline {
            title.set_xalign(0.5);
        }
        title.add_css_class("kicker");
        body.append(&title);
        let name = text(i, "name");
        body.append(&mini(if name.is_empty() {
            "Not recorded"
        } else {
            name
        }));
        b.set_child(Some(&body));
        bind_slot_tooltip(&b, slot, i);
        if let Some(g) = group.as_ref() {
            b.set_group(Some(g));
        } else {
            group = Some(b.clone());
        }
        let inline_detail = detail_fold.as_ref().map(|e| e.downgrade());
        if ix == initial {
            initial_button = Some(b.clone());
        }
        let (a, r, pick) = (active.clone(), render.clone(), pick.clone());
        b.connect_toggled(move |b| {
            if b.is_active() {
                a.set(ix);
                r();
                if let Some(pick) = &pick {
                    pick(slot.id);
                }
                if let Some(e) = inline_detail.as_ref().and_then(|w| w.upgrade()) {
                    e.set_expanded(true);
                }
            }
        });
        board.attach(&b, slot.x, slot.y, slot.w, slot.h);
    }
    if let Some(g) = initial_button {
        g.set_active(true);
    }
    render();
    if let Some(e) = &detail_fold {
        e.set_expanded(false);
    }
    let hint = note("Select any equipment slot to see its recorded stats and sources.");
    root.prepend(&hint);
    Refresh {
        widget: root,
        detail: render,
    }
}
pub fn planned(model: &Value) -> Value {
    let mut slots = serde_json::Map::new();
    for i in model["items"].as_array().into_iter().flatten() {
        if let Some(s) = i["slot"].as_str() {
            let mut item = i.clone();
            if let Some(record) = builds::socket_projection::slot_record(model, s)
                && record["item"] == i["id"]
            {
                let ids = builds::socket_projection::socket_states(&record)
                    .into_iter()
                    .map(|s| match s {
                        sockets::Socket::Unknown => Some("unknown".to_owned()),
                        sockets::Socket::Empty => None,
                        sockets::Socket::Filled(id) => Some(id),
                    })
                    .collect::<Vec<_>>();
                item["applied_sockets"] = json!(ids);
                if model["_checked_socket_effect_projection"].is_string() {
                    item["_checked_socket_modifier_lines"] = json!(true);
                }
                if let [Some(id)] = ids.as_slice() {
                    item["applied_socket"] = json!(id);
                }
            }
            slots.insert(s.to_owned(), item);
        }
    }
    Value::Object(slots)
}
pub fn capture(source: &Value, plan: &Value) -> Value {
    capture_set(source, plan, "I")
}
pub fn capture_set(source: &Value, plan: &Value, set: &str) -> Value {
    let mut slots = serde_json::Map::new();
    for (slot, i) in crate::gear_diff::captured_slots(source, set) {
        let mut item = i.clone();
        let latest = source["current"]["weaponSet"].as_str() == Some(set)
            && source["current"]["slots"].get(slot).is_some();
        let provenance = if latest {
            "Current Set I capture"
        } else {
            "Earlier recorded gear"
        };
        item["captured_kind"] = json!(provenance);
        // Same exact unique or an independently recorded exact base name only.
        let name = text(i, "baseName");
        let record = &plan[slot];
        if (!name.is_empty() && name == text(record, "name"))
            || (!text(i, "name").is_empty() && text(i, "name") == text(record, "name"))
        {
            item["art"] = record["art"].clone();
            if item["category"].is_null() && record["category"].is_string() {
                item["category"] = record["category"].clone();
            }
        }
        slots.insert(slot.to_owned(), item);
    }
    Value::Object(slots)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    #[ignore = "requires an isolated native GTK display"]
    fn native_gear_tooltip_uses_exact_slot_evidence() {
        fn child_named(root: &gtk::Widget, name: &str) -> Option<gtk::Widget> {
            if root.widget_name() == name {
                return Some(root.clone());
            }
            let mut child = root.first_child();
            while let Some(widget) = child {
                if let Some(found) = child_named(&widget, name) {
                    return Some(found);
                }
                child = widget.next_sibling();
            }
            None
        }
        fn has_label(root: &gtk::Widget, text: &str) -> bool {
            if root
                .downcast_ref::<gtk::Label>()
                .is_some_and(|l| l.text() == text)
            {
                return true;
            }
            let mut child = root.first_child();
            while let Some(widget) = child {
                if has_label(&widget, text) {
                    return true;
                }
                child = widget.next_sibling();
            }
            false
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
        let source: Value = serde_json::from_str(include_str!(
            "../../../assets/preview/in-game-equipment.json"
        ))
        .unwrap();
        let mut plan = planned(&calc::planned());
        plan["head"]["applied_socket"] = json!("RuneFireGreater");
        let captured = capture(&source, &plan);
        let old = capture_set(&source, &plan, "II");
        let (board, inspector) = overview_view(&captured);
        let equipment = view(&plan, None);
        let old_equipment = view(&old, None);
        let slot = |root: &gtk::Widget, name| {
            child_named(root, name)
                .unwrap()
                .downcast::<gtk::ToggleButton>()
                .unwrap()
        };
        let hover = |items: &Value, id| {
            let slot = SHAPE.iter().find(|s| s.id == id).unwrap();
            item_hover_card(slot, &items[id])
        };
        let sceptre = hover(&captured, "off");
        assert!(sceptre.has_css_class("gear-hover-rare"));
        for evidence in [
            "Woe Bane",
            "Clasped Sceptre · Sceptres · Rare",
            "Displayed Spirit: 167",
            "Requires Intelligence: 65",
            "Requires Level 38",
            "Grants Skill: Level 13 Heart of Ice",
            "67% increased Spirit",
            "In-game tooltip · Weapon Set I · item level not shown",
            "Socket count not recorded.",
        ] {
            assert!(has_label(sceptre.upcast_ref(), evidence), "{evidence}");
        }
        assert!(has_label(
            hover(&captured, "ring2").upcast_ref(),
            "Base identified by artwork only. Exact rolls were not recorded."
        ));
        assert!(has_label(
            hover(&captured, "boots").upcast_ref(),
            "Socket 1: Occupied marker recorded; contents unknown"
        ));
        let planned_wand = hover(&plan, "main");
        assert!(has_label(planned_wand.upcast_ref(), "Bone Wand"));
        assert!(has_label(
            planned_wand.upcast_ref(),
            "57% more Spell Damage"
        ));
        assert!(has_label(
            planned_wand.upcast_ref(),
            "Grants Skill: Bone Blast"
        ));
        assert!(has_label(
            hover(&plan, "head").upcast_ref(),
            "Socket 1: Greater Desert Rune · ordinary rune applied to the planned calculation"
        ));
        assert!(!has_label(
            hover(&old, "off").upcast_ref(),
            "Displayed Spirit: 167"
        ));
        assert!(has_label(
            hover(&Value::Null, "head").upcast_ref(),
            UNRECORDED_ITEM
        ));
        for (root, id) in [
            (board.upcast_ref::<gtk::Widget>(), "overview-slot-off"),
            (equipment.widget.upcast_ref(), "armory-main"),
            (old_equipment.widget.upcast_ref(), "armory-off"),
        ] {
            let tip_target = slot(root, id);
            assert!(tip_target.has_tooltip());
            assert!(tip_target.tooltip_text().is_none());
        }

        let page = vertical(4);
        page.append(&board);
        page.append(&inspector);
        let window = gtk::Window::builder()
            .default_width(930)
            .default_height(800)
            .child(&page)
            .build();
        crate::build_view::install_theme(&window);
        window.present();
        settle();
        let target = slot(board.upcast_ref(), "overview-slot-off");
        assert!(target.grab_focus());
        assert!(target.activate());
        settle();
        assert!(inspector.is_expanded());
        assert!(has_label(inspector.upcast_ref(), "Displayed Spirit: 167"));
        let picked = Rc::new(std::cell::RefCell::new(Vec::new()));
        let inline = silhouette(
            &captured,
            Some("boots"),
            Rc::new({
                let picked = picked.clone();
                move |key| picked.borrow_mut().push(key.to_owned())
            }),
        );
        assert!(
            picked.borrow().is_empty(),
            "initial selection does not fire a click"
        );
        assert!(slot(inline.upcast_ref(), "overview-slot-boots").is_active());
        assert!(child_named(inline.upcast_ref(), "overview-sockets-boots").is_some());
        assert!(slot(inline.upcast_ref(), "overview-slot-off").has_tooltip());
        slot(inline.upcast_ref(), "overview-slot-off").emit_clicked();
        assert_eq!(&*picked.borrow(), &["off".to_owned()]);
        assert!(slot(inline.upcast_ref(), "overview-slot-off").is_active());
        assert!(!slot(inline.upcast_ref(), "overview-slot-boots").is_active());

        // Two copies of the same rune still have separate frames; missing
        // evidence for another socket never turns into an ordinary modifier.
        let mut socketed = plan.clone();
        socketed["head"]
            .as_object_mut()
            .unwrap()
            .remove("applied_socket");
        let rune = sockets::Socket::Filled("RuneFireGreater".into()).as_json();
        let detail = json!({
            "state": "filled",
            "name": "Greater Desert Rune",
            "effects": ["+18% to Fire Resistance"],
            "bonded_effects": ["+20 to maximum Life"]
        });
        socketed["head"]["sockets"] = json!([rune, rune, {"state": "empty"}, {"state": "unknown"}]);
        socketed["head"]["socket_details"] = json!([detail, detail]);
        let tile = silhouette(&socketed, Some("head"), Rc::new(|_| {}));
        let marks = child_named(tile.upcast_ref(), "overview-sockets-head").unwrap();
        let mut cursor = marks.first_child();
        for class in [
            "armory-socket-filled",
            "armory-socket-filled",
            "armory-socket-empty",
            "armory-socket-unknown",
        ] {
            let frame = cursor.expect("each physical socket has a separate frame");
            assert!(frame.has_css_class("armory-socket"));
            assert!(frame.has_css_class(class));
            assert!(!frame.can_target());
            cursor = frame.next_sibling();
        }
        assert!(cursor.is_none());
        for card in [
            hover(&socketed, "head"),
            selected_slot_card(&socketed, "head", None),
        ] {
            for exact in [
                "Item sockets",
                "Socket 1: Greater Desert Rune",
                "Socket 2: Greater Desert Rune",
                "+18% to Fire Resistance",
                "Bonded (not applied): +20 to maximum Life",
                "Socket 3: Empty",
                "Socket 4: Occupied marker recorded; contents unknown",
            ] {
                assert!(has_label(card.upcast_ref(), exact), "{exact}");
            }
            assert!(!has_label(
                card.upcast_ref(),
                "Socket 1: Greater Desert Rune · ordinary rune applied to the planned calculation"
            ));
        }

        let actions: SocketPanel = Rc::new(|id| {
            assert_eq!(id, "off");
            let action = vertical(0);
            action.append(&gtk::Button::with_label("See stat contributions"));
            Some(action)
        });
        let card = selected_slot_card(&captured, "off", Some(&actions));
        let inspect = child_named(card.upcast_ref(), "gear-selected-item-card").unwrap();
        assert!(inspect.has_css_class("gear-hover-rare"));
        for evidence in [
            "Selected slot: Off hand",
            "Woe Bane",
            "Clasped Sceptre · Sceptres · Rare",
            "Displayed Spirit: 167",
            "67% increased Spirit",
            "In-game tooltip · Weapon Set I · item level not shown",
            "Socket count not recorded.",
        ] {
            assert!(has_label(card.upcast_ref(), evidence), "{evidence}");
        }
        let action = card
            .last_child()
            .unwrap()
            .first_child()
            .unwrap()
            .downcast::<gtk::Button>()
            .unwrap();
        assert_eq!(action.label().as_deref(), Some("See stat contributions"));
        assert!(has_label(
            selected_slot_card(&captured, "ring2", None).upcast_ref(),
            "Base identified by artwork only. Exact rolls were not recorded."
        ));
        assert!(has_label(
            selected_slot_card(&Value::Null, "off", None).upcast_ref(),
            UNRECORDED_ITEM
        ));
        window.close();
    }

    #[test]
    fn checked_legacy_rune_lines_do_not_appear_as_ordinary_mods() {
        let catalog = calc::socket_effects::catalog();
        let iid = catalog["bases"]["main"]["id"].as_str().unwrap();
        let mut fixture = calc::planned();
        fixture[builds::socket_projection::KEY] = json!({
            "schema": 1,
            "placements": [{
                "slot": "main",
                "item": iid,
                "augment": "Metadata/Items/SoulCores/RuneEnhanceGreater"
            }]
        });
        let mut evaluated = builds::socket_projection::evaluate(&fixture)
            .unwrap()
            .fixture;
        evaluated[builds::socket_projection::KEY] = fixture[builds::socket_projection::KEY].clone();
        let rendered = planned(&evaluated);
        let rows = item_rows(&rendered["main"]);
        let matching = rows
            .iter()
            .filter(|(_, s)| s == "50% increased Spell Damage")
            .collect::<Vec<_>>();
        assert_eq!(matching.len(), 1);
        assert!(matches!(matching[0].0, DetailTone::SocketEffect));
    }

    #[test]
    fn capture_preserves_current_unknown_rings() {
        let a: Value = serde_json::from_str(include_str!(
            "../../../assets/preview/in-game-equipment.json"
        ))
        .unwrap();
        let b = planned(&calc::planned());
        let c = capture(&a, &b);
        assert_eq!(c["ring2"]["capture"], "art-only");
        assert_eq!(c["off"]["name"], "Woe Bane");
        assert_eq!(c["off"]["properties"]["Spirit"], 167);
        assert_eq!(c["boots"]["captured_kind"], "Earlier recorded gear");
    }
}
