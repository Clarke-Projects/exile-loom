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

fn fill(p: &gtk::Box, slot: &Slot, i: &Value, sockets: Option<&SocketPanel>) {
    while let Some(w) = p.first_child() {
        p.remove(&w);
    }
    let h = label(slot.label);
    h.add_css_class("kicker");
    p.append(&h);
    let name = text(i, "name");
    let title = label(if name.is_empty() {
        "Not recorded"
    } else {
        name
    });
    title.add_css_class("title-2");
    title.set_selectable(true);
    p.append(&title);
    if i.is_null() {
        p.append(&note(
            "This slot isn't recorded. No item or stat is inferred.",
        ));
        return;
    }
    if let Some(art) = safe_art(i, 104, 160) {
        art.set_halign(gtk::Align::Start);
        p.append(&art);
    }
    let description = ["rarity", "category", "baseName"]
        .into_iter()
        .filter_map(|k| i[k].as_str())
        .collect::<Vec<_>>()
        .join(" · ");
    if !description.is_empty() {
        p.append(&note(&description));
    }
    if let Some(l) = i["ilvl"].as_u64() {
        p.append(&note(&format!("Item level {l}")));
    }
    if let Some(l) = i["level"].as_u64() {
        p.append(&note(&format!("Required level {l}")));
    }
    if let Some(props) = i["properties"].as_object() {
        for (k, v) in props {
            if let Some((key, value)) = item_property(k, v, i["catalog_base_units"] == true) {
                p.append(&note(&format!("{key}: {value}")));
            }
        }
    }
    for k in ["innate", "lines"] {
        let lines = i[k]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(Value::as_str);
        for l in lines {
            let a = label(&crate::clean_game_text(l));
            a.set_selectable(true);
            p.append(&a);
        }
    }
    if let Some(granted) = i["granted"].as_str() {
        p.append(&note(granted));
    }
    if let Some(obs) = i["evidence"].as_str() {
        p.append(&note(obs));
    }
    if i["capture"] == "art-only" {
        p.append(&note(
            "Base identified by artwork only. Exact rolls were not recorded.",
        ));
    }
    if let Some(records) = i["sockets"].as_array() {
        let l = label("Source socket evidence");
        l.add_css_class("kicker");
        p.append(&l);
        for (ix, data) in records.iter().enumerate() {
            let status = match data["state"].as_str() {
                Some("empty") => "Empty".to_owned(),
                Some("filled") => data["name"]
                    .as_str()
                    .or_else(|| data["id"].as_str())
                    .unwrap_or("Filled; identity not recorded")
                    .to_owned(),
                _ => "Occupied marker recorded; contents unknown".to_owned(),
            };
            p.append(&note(&format!("Socket {}: {status}", ix + 1)));
        }
    }
    if let Some(exact) = i["applied_socket"].as_str() {
        let visual = gtk::Box::new(gtk::Orientation::Horizontal, 7);
        if let Some(art) = crate::equipment::socket_icon(exact, 30) {
            visual.append(&art);
        }
        visual.append(&note("Ordinary rune applied to the planned calculation"));
        p.append(&visual);
    }
    if let Some(contents) = sockets.and_then(|get| get(slot.id)) {
        p.append(&contents);
    }
}
pub(super) fn socket_marks(item: &Value) -> Option<gtk::Box> {
    let sockets = if let Some(id) = item["applied_socket"].as_str() {
        vec![sockets::Socket::Filled(id.into())]
    } else {
        item["sockets"]
            .as_array()?
            .iter()
            .filter_map(|s| sockets::Socket::from_json(s).ok())
            .collect::<Vec<_>>()
    };
    if sockets.is_empty() {
        return None;
    }
    let marks = gtk::Box::new(gtk::Orientation::Horizontal, 2);
    marks.add_css_class("armory-sockets");
    marks.set_halign(gtk::Align::End);
    marks.set_valign(gtk::Align::Start);
    marks.set_can_target(false);
    for s in sockets.into_iter().take(6) {
        if let Some(img) = s.id().and_then(|id| crate::equipment::socket_icon(id, 17)) {
            img.set_can_target(false);
            marks.append(&img);
        } else {
            let empty = matches!(s, sockets::Socket::Empty);
            let marker = gtk::Label::new(Some(if empty { "○" } else { "?" }));
            marker.set_tooltip_text(Some(if empty {
                "Empty socket"
            } else {
                "Socket contents not recorded"
            }));
            marker.set_can_target(false);
            marks.append(&marker);
        }
    }
    Some(marks)
}
pub fn view(items: &Value, sockets: Option<SocketPanel>) -> Refresh {
    view_inner(items, sockets, false)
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

pub(super) fn overview_view(items: &Value) -> (InventoryBoard, gtk::Expander) {
    let board: InventoryBoard = gtk::glib::Object::new();
    board.set_widget_name("overview-inventory");
    board.set_hexpand(true);
    board.update_property(&[gtk::accessible::Property::Label("Equipment slots")]);
    let detail = vertical(5);
    detail.add_css_class("overview-item-detail");
    let inspector = gtk::Expander::new(Some("Selected item"));
    inspector.set_child(Some(&detail));
    let items = Rc::new(items.clone());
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
        let label = format!(
            "{} · {}",
            slot.label,
            if i.is_null() { "Not recorded" } else { name }
        );
        b.set_tooltip_text(Some(&label));
        b.update_property(&[gtk::accessible::Property::Label(&label)]);
        if let Some(lead) = &group {
            b.set_group(Some(lead));
        } else {
            group = Some(b.clone());
        }
        let (items, fold, detail) = (items.clone(), inspector.downgrade(), detail.downgrade());
        b.connect_clicked(move |b| {
            if let (Some(fold), Some(detail)) = (fold.upgrade(), detail.upgrade()) {
                b.set_active(true);
                fill(&detail, slot, &items[key], None);
                let exact = items[key]["name"].as_str().unwrap_or(slot.label);
                fold.set_label(Some(&format!("Selected slot: {} · {exact}", slot.label)));
                fold.set_expanded(true);
            }
        });
        b.set_parent(&board);
    }
    if let Some(lead) = group {
        lead.set_active(true);
    }
    fill(&detail, &SHAPE[0], &items["main"], None);
    (board, inspector)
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

fn view_inner(items: &Value, sockets: Option<SocketPanel>, inline: bool) -> Refresh {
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
    let active = Rc::new(std::cell::Cell::new(0));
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
        b.set_tooltip_text(Some(&format!(
            "{} · {}",
            slot.label,
            if name.is_empty() {
                "not recorded"
            } else {
                name
            }
        )));
        b.update_property(&[gtk::accessible::Property::Label(&format!(
            "{}: {}",
            slot.label,
            if name.is_empty() {
                "not recorded"
            } else {
                name
            }
        ))]);
        if let Some(g) = group.as_ref() {
            b.set_group(Some(g));
        } else {
            group = Some(b.clone());
        }
        let inline_detail = detail_fold.as_ref().map(|e| e.downgrade());
        let (a, r) = (active.clone(), render.clone());
        b.connect_toggled(move |b| {
            if b.is_active() {
                a.set(ix);
                r();
                if let Some(e) = inline_detail.as_ref().and_then(|w| w.upgrade()) {
                    e.set_expanded(true);
                }
            }
        });
        board.attach(&b, slot.x, slot.y, slot.w, slot.h);
    }
    if let Some(g) = group {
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
                && let Some(id) = record["augment"]
                    .as_str()
                    .and_then(|a| a.strip_prefix("Metadata/Items/SoulCores/"))
            {
                item["applied_socket"] = json!(id);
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
        }
        slots.insert(slot.to_owned(), item);
    }
    Value::Object(slots)
}

#[cfg(test)]
mod tests {
    use super::*;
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
