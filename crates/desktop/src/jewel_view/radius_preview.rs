//! Read-only view of the same official-coordinate coverage used by the
//! radius-jewel engine. The miniature diagram draws that set, never a second
//! geometric hit test or a suggestion that a jewel was equipped.
use crate::{heading, label, vertical, workspace_view::Controller};
use gtk::prelude::*;
use gtk4 as gtk;
use passives::{
    radius_jewels::{Coverage, FAMILIES, Geometry, Kind, RINGS, SIZES, Variant},
    weapon_sets::{Scope, Set, WeaponRoutes},
};
use std::{
    cell::{Cell, RefCell},
    collections::{BTreeMap, BTreeSet},
    rc::Rc,
};

type Error = Box<dyn std::error::Error>;

struct RoutePreview {
    set: Set,
    sockets: BTreeSet<String>,
    active: BTreeSet<String>,
    shared: BTreeSet<String>,
    leylines: bool,
}

impl RoutePreview {
    fn load(ctrl: &Controller, geometry: &Geometry) -> Result<Self, Error> {
        let w = ctrl.snapshot();
        let data = w.weapon_scope.as_ref().ok_or(
            "Enable weapon-set routes and allocate an ordinary shared jewel socket to preview it.",
        )?;
        let graph = ctrl.weapon_graph()?;
        let route = WeaponRoutes::from_json(data, &graph)?;
        let set = match w.weapon_view {
            1 => Set::I,
            2 => Set::II,
            _ => return Err("The active weapon set is not recorded correctly.".into()),
        };
        let ordinary = ctrl.ordinary()?;
        ctrl.route_graph()?
            .validate(&ordinary)
            .map_err(|error| error.note())?;
        let shared = route.allocated(Scope::Shared).clone();
        Ok(Self {
            set,
            sockets: geometry
                .socket_ids()
                .filter(|id| shared.contains(*id))
                .map(str::to_owned)
                .collect(),
            active: route.active(set).into_iter().map(str::to_owned).collect(),
            shared,
            leylines: ordinary.ascendancy.contains("36891"),
        })
    }

    fn set_name(&self) -> &'static str {
        match self.set {
            Set::I => "Set I",
            Set::II => "Set II",
        }
    }

    fn allocation(&self, id: &str) -> &'static str {
        if self.shared.contains(id) {
            "Allocated (shared)"
        } else if self.active.contains(id) {
            match self.set {
                Set::I => "Allocated (Set I)",
                Set::II => "Allocated (Set II)",
            }
        } else {
            "Not allocated in active set"
        }
    }
}

fn options(geometry: &Geometry, kind: Kind) -> Vec<(String, Option<Variant>)> {
    match kind {
        Kind::TimeLost => SIZES
            .into_iter()
            .map(|size| (size.name().to_owned(), Some(Variant::Size(size))))
            .collect(),
        Kind::ControlledMetamorphosis => RINGS
            .into_iter()
            .map(|ring| (ring.name().to_owned(), Some(Variant::Ring(ring))))
            .collect(),
        Kind::FromNothing => {
            let mut rows: Vec<_> = geometry
                .keystones()
                .map(|(id, name)| {
                    (
                        format!("{name} · #{id}"),
                        Some(Variant::Keystone(id.to_owned())),
                    )
                })
                .collect();
            rows.sort_by(|a, b| a.0.cmp(&b.0));
            rows.insert(0, ("Select a keystone…".into(), None));
            rows
        }
        Kind::AgainstDarkness | Kind::Timeless => {
            vec![("Fixed radius".into(), Some(Variant::Fixed))]
        }
    }
}

fn drop_down(title: &str, name: &str, choices: &[&str]) -> gtk::DropDown {
    let pick = gtk::DropDown::from_strings(choices);
    pick.set_widget_name(name);
    pick.set_hexpand(true);
    pick.update_property(&[gtk::accessible::Property::Label(title)]);
    pick
}

struct Diagram {
    coverage: Coverage,
    nodes: Vec<([f64; 2], bool)>,
}

fn draw_diagram(c: &gtk::cairo::Context, w: i32, h: i32, d: &Diagram) {
    let outer = d.coverage.outer;
    let scale = (f64::from(w.min(h)) * 0.43) / outer;
    if !scale.is_finite() || scale <= 0.0 {
        return;
    }
    let center = [f64::from(w) * 0.5, f64::from(h) * 0.5];
    c.set_source_rgba(0.31, 0.63, 0.78, 0.15);
    c.arc(
        center[0],
        center[1],
        outer * scale,
        0.0,
        std::f64::consts::TAU,
    );
    if d.coverage.inner > 0.0 {
        c.new_sub_path();
        c.arc_negative(
            center[0],
            center[1],
            d.coverage.inner * scale,
            std::f64::consts::TAU,
            0.0,
        );
    }
    let _ = c.fill_preserve();
    c.set_source_rgba(0.50, 0.80, 0.91, 0.92);
    c.set_line_width(1.0);
    let _ = c.stroke();
    for &([x, y], active) in &d.nodes {
        let [ox, oy] = d.coverage.origin;
        let r = if active { 3.2 } else { 2.2 };
        if active {
            c.set_source_rgb(0.99, 0.76, 0.36);
        } else {
            c.set_source_rgb(0.65, 0.76, 0.81);
        }
        c.arc(
            center[0] + (x - ox) * scale,
            center[1] + (y - oy) * scale,
            r,
            0.,
            std::f64::consts::TAU,
        );
        let _ = c.fill();
    }
    c.set_source_rgb(0.55, 0.84, 0.96);
    c.move_to(center[0] - 4.0, center[1]);
    c.line_to(center[0] + 4.0, center[1]);
    c.move_to(center[0], center[1] - 4.0);
    c.line_to(center[0], center[1] + 4.0);
    let _ = c.stroke();
}

pub(super) fn page(ctrl: Controller, class: &str) -> gtk::Box {
    let b = vertical(8);
    b.append(&heading("Radius jewel preview"));
    b.append(&label(&format!(
        "{class} · Read-only. These are geometric candidates, not applied effects or permission to allocate nodes. Previewing a jewel does not equip it."
    )));
    let status = label("");
    status.set_widget_name("radius-jewel-preview-status");
    status.add_css_class("planner-note");
    b.append(&status);
    let geometry = match catalog::tree(ctrl.release())
        .and_then(|tree| Geometry::new(&tree).map_err(Into::into))
    {
        Ok(value) => value,
        Err(e) => {
            status.set_text(&format!("Radius preview unavailable: {e}"));
            return b;
        }
    };
    let class_tree = match ctrl.tree_data() {
        Ok(tree) => tree,
        Err(e) => {
            status.set_text(&format!("Radius preview unavailable: {e}"));
            return b;
        }
    };
    let names = class_tree
        .nodes
        .iter()
        .map(|n| (n.id.clone(), n.name.clone()))
        .collect::<BTreeMap<_, _>>();

    let controls = gtk::Grid::builder()
        .row_spacing(6)
        .column_spacing(10)
        .hexpand(true)
        .build();
    let socket = drop_down(
        "Allocated shared socket",
        "radius-jewel-preview-socket",
        &[],
    );
    let family = drop_down(
        "Radius jewel",
        "radius-jewel-preview-family",
        &FAMILIES.iter().map(|j| j.name).collect::<Vec<_>>(),
    );
    let variant = drop_down(
        "Radius or jewel variant",
        "radius-jewel-preview-variant",
        &[],
    );
    variant.set_enable_search(true);
    for (row, title, pick) in [
        (0, "Allocated shared socket", &socket),
        (1, "Jewel", &family),
        (2, "Radius or variant", &variant),
    ] {
        controls.attach(&label(title), 0, row, 1, 1);
        controls.attach(pick, 1, row, 1, 1);
    }
    b.append(&controls);
    let refresh_button = gtk::Button::with_label("Refresh from active route");
    refresh_button.set_halign(gtk::Align::Start);
    b.append(&refresh_button);
    let summary = label("");
    summary.set_widget_name("radius-jewel-preview-summary");
    b.append(&summary);

    let picture = gtk::DrawingArea::builder()
        .height_request(200)
        .hexpand(true)
        .build();
    picture.set_widget_name("radius-jewel-preview-diagram");
    picture.update_property(&[gtk::accessible::Property::Label(
        "Jewel radius diagram. Gold indicates candidates allocated in the active set.",
    )]);
    let diagram = Rc::new(RefCell::new(None::<Diagram>));
    {
        let diagram = diagram.clone();
        picture.set_draw_func(move |_, c, w, h| {
            if let Some(d) = diagram.borrow().as_ref() {
                draw_diagram(c, w, h, d);
            }
        });
    }
    b.append(&picture);
    let list = vertical(3);
    list.set_widget_name("radius-jewel-preview-rows");
    let disclosure = gtk::Expander::new(Some("Nodes in radius"));
    disclosure.set_widget_name("radius-jewel-preview-disclosure");
    disclosure.set_child(Some(&list));
    b.append(&disclosure);
    let refresh: Rc<dyn Fn()> = {
        let (socket, family, variant, status, summary, picture, list, disclosure) = (
            socket.downgrade(),
            family.downgrade(),
            variant.downgrade(),
            status.downgrade(),
            summary.downgrade(),
            picture.downgrade(),
            list.downgrade(),
            disclosure.downgrade(),
        );
        let busy = Cell::new(false);
        let known_sockets = RefCell::new(Vec::<String>::new());
        let current_family = Cell::new(None);
        let variants = RefCell::new(Vec::<(String, Option<Variant>)>::new());
        Rc::new(move || {
            if busy.replace(true) {
                return;
            }
            if let (
                Some(socket),
                Some(family),
                Some(variant),
                Some(status),
                Some(summary),
                Some(picture),
                Some(list),
                Some(disclosure),
            ) = (
                socket.upgrade(),
                family.upgrade(),
                variant.upgrade(),
                status.upgrade(),
                summary.upgrade(),
                picture.upgrade(),
                list.upgrade(),
                disclosure.upgrade(),
            ) {
                let refresh = || -> Result<(), Error> {
                    let route = RoutePreview::load(&ctrl, &geometry)?;
                    let selected = known_sockets
                        .borrow()
                        .get(socket.selected() as usize)
                        .cloned();
                    let sockets = route.sockets.iter().cloned().collect::<Vec<_>>();
                    if sockets != *known_sockets.borrow() {
                        let socket_rows = sockets
                            .iter()
                            .map(|id| format!("#{id}"))
                            .collect::<Vec<_>>();
                        socket.set_model(Some(&gtk::StringList::new(
                            &socket_rows.iter().map(String::as_str).collect::<Vec<_>>(),
                        )));
                        socket.set_selected(
                            selected
                                .and_then(|id| sockets.iter().position(|row| row == &id))
                                .map_or_else(
                                    || {
                                        if sockets.is_empty() {
                                            gtk::INVALID_LIST_POSITION
                                        } else {
                                            0
                                        }
                                    },
                                    |i| i as u32,
                                ),
                        );
                        known_sockets.replace(sockets);
                    }
                    let f = FAMILIES
                        .get(family.selected() as usize)
                        .ok_or("Select a radius jewel.")?;
                    if current_family.replace(Some(f.id)) != Some(f.id) {
                        let rows = options(&geometry, f.kind);
                        variant.set_model(Some(&gtk::StringList::new(
                            &rows
                                .iter()
                                .map(|(name, _)| name.as_str())
                                .collect::<Vec<_>>(),
                        )));
                        // From Nothing explicitly chooses its recorded keystone.
                        variant.set_selected(if rows.is_empty() {
                            gtk::INVALID_LIST_POSITION
                        } else {
                            0
                        });
                        variants.replace(rows);
                    }
                    let sockets = known_sockets.borrow();
                    let socket_id = sockets
                        .get(socket.selected() as usize)
                        .ok_or("Allocate an ordinary shared jewel socket to preview its radius.")?;
                    let variants = variants.borrow();
                    let Some((variant_name, Some(variant))) =
                        variants.get(variant.selected() as usize)
                    else {
                        return Err(
                            "Select the exact keystone or radius variant recorded on the jewel."
                                .into(),
                        );
                    };
                    let coverage = geometry.coverage_with_leylines(
                        socket_id,
                        f.id,
                        variant.clone(),
                        route.leylines,
                    )?;
                    let mut nodes = coverage
                        .nodes
                        .iter()
                        .map(|node| {
                            let active = route.active.contains(node.id.as_str());
                            let name = names.get(&node.id).unwrap_or(&node.name);
                            (active, node, name, node.position)
                        })
                        .collect::<Vec<_>>();
                    nodes.sort_by(|a, b| (!a.0, a.2, &a.1.id).cmp(&(!b.0, b.2, &b.1.id)));
                    let active = nodes.iter().filter(|n| n.0).count();
                    let center = names.get(&coverage.center).map_or("Center", String::as_str);
                    summary.set_text(&format!(
                        "{} · {} · Center: {center} #{} · {} candidates, {active} allocated with {} active",
                        f.name,
                        variant_name,
                        coverage.center,
                        nodes.len(),
                        route.set_name(),
                    ));
                    status.set_text(if f.kind == Kind::TimeLost && route.leylines {
                        "Baryanic Leylines: +40% Time-Lost radius. Gold: allocated in the active set. Pale blue: not allocated. The diagram does not apply jewel effects."
                    } else {
                        "Gold: allocated in the active set. Pale blue: not allocated. The diagram does not apply jewel effects."
                    });
                    while let Some(row) = list.first_child() {
                        list.remove(&row);
                    }
                    for (_, node, name, _) in &nodes {
                        list.append(&label(&format!(
                            "{name} · #{} · {} · {}",
                            node.id,
                            node.kind.name(),
                            route.allocation(&node.id),
                        )));
                    }
                    let nodes = nodes
                        .into_iter()
                        .map(|(active, _, _, position)| (position, active))
                        .collect();
                    diagram.replace(Some(Diagram { coverage, nodes }));
                    picture.set_visible(true);
                    picture.queue_draw();
                    disclosure.set_visible(true);
                    Ok(())
                };
                if let Err(e) = refresh() {
                    status.set_text(&e.to_string());
                    summary.set_text("");
                    diagram.replace(None);
                    picture.set_visible(false);
                    disclosure.set_visible(false);
                    while let Some(row) = list.first_child() {
                        list.remove(&row);
                    }
                    if ctrl.snapshot().weapon_scope.is_none() {
                        known_sockets.borrow_mut().clear();
                        socket.set_model(None::<&gtk::StringList>);
                    }
                }
            }
            busy.set(false);
        })
    };
    for choice in [socket, family, variant] {
        let refresh = refresh.clone();
        choice.connect_selected_notify(move |_| refresh());
    }
    refresh_button.connect_clicked({
        let refresh = refresh.clone();
        move |_| refresh()
    });
    b.connect_map({
        let refresh = refresh.clone();
        move |_| refresh()
    });
    refresh();
    b
}

#[cfg(test)]
mod tests {
    use super::*;
    use builds::Store;
    use serde_json::json;

    fn widget(root: &gtk::Widget, name: &str) -> Option<gtk::Widget> {
        if root.widget_name() == name {
            return Some(root.clone());
        }
        let mut child = root.first_child();
        while let Some(node) = child {
            if let Some(found) = widget(&node, name) {
                return Some(found);
            }
            child = node.next_sibling();
        }
        None
    }

    #[test]
    #[ignore = "requires an isolated native GTK display"]
    fn native_radius_jewel_preview_shows_exact_ring_and_never_saves() {
        gtk::init().unwrap();
        let db = Rc::new(Store::memory().unwrap());
        let build = db
            .create("Radius preview QA", "Witch", "Infernalist", false)
            .unwrap();
        let p = catalog::default_release();
        let ctrl = Controller::open(&build, &p, db.clone(), Rc::new(|_| {})).unwrap();
        ctrl.edit(|w, _| {
            w.weapon_scope = Some(json!({
                "schema":1,"class":"Witch","sharedPool":15,"perSetCap":1,
                "shared":["44871","56216","9485","60685","1826","39037","57710","40783","15358","10320","14548","3443","55180","28544"],
                "set1":["53975"],"set2":["30346"],
            }));
            w.weapon_view = 2;
            Ok(())
        })
        .unwrap();
        let before = db.export_backup(build.id).unwrap();
        let panel = page(ctrl.clone(), "Witch");
        // The app always shows this panel inside the jewel page's scroll
        // container (jewel_view::page wraps it with scrolled()). A bare box
        // makes the panel's ~527px minimum the window's minimum, and a WM-less
        // Xvfb maps below it, emitting a fatal Gtk-WARNING under
        // G_DEBUG=fatal-warnings. Mirror the app's structure instead.
        let scroll = gtk::ScrolledWindow::new();
        scroll.set_child(Some(&panel));
        let window = gtk::Window::builder().child(&scroll).build();
        window.present();
        let find_drop = |name| {
            widget(panel.upcast_ref(), name)
                .unwrap()
                .downcast::<gtk::DropDown>()
                .unwrap()
        };
        let find_label = |name| {
            widget(panel.upcast_ref(), name)
                .unwrap()
                .downcast::<gtk::Label>()
                .unwrap()
        };
        let family = find_drop("radius-jewel-preview-family");
        let variant = find_drop("radius-jewel-preview-variant");
        let socket = find_drop("radius-jewel-preview-socket");
        assert_eq!(socket.model().unwrap().n_items(), 1);
        assert_eq!(family.model().unwrap().n_items(), FAMILIES.len() as u32);
        let ring_index = FAMILIES.iter().position(|f| f.id == "unique:264").unwrap();
        family.set_selected(ring_index as u32);
        assert_eq!(variant.model().unwrap().n_items(), 8);
        variant.set_selected(4);
        let summary = find_label("radius-jewel-preview-summary").text();
        assert!(summary.contains("Controlled Metamorphosis · Medium-Large"));
        assert!(summary.contains("#28544"));
        assert!(summary.contains("Set II active"));
        let g = Geometry::new(&catalog::tree(&p).unwrap()).unwrap();
        let expected = g
            .coverage("28544", "unique:264", Variant::Ring(RINGS[4]))
            .unwrap();
        assert!(expected.inner > 0. && !expected.nodes.is_empty());
        assert!(summary.contains(&format!("{} candidates", expected.nodes.len())));
        let disclosure = widget(panel.upcast_ref(), "radius-jewel-preview-disclosure")
            .unwrap()
            .downcast::<gtk::Expander>()
            .unwrap();
        disclosure.set_expanded(true);
        let rows = disclosure.child().unwrap();
        let mut current = rows.first_child();
        let mut actual = BTreeSet::new();
        while let Some(row) = current {
            current = row.next_sibling();
            let text = row.downcast::<gtk::Label>().unwrap().text();
            let id = text
                .split(" · #")
                .nth(1)
                .unwrap()
                .split(" · ")
                .next()
                .unwrap();
            assert!(actual.insert(id.to_owned()));
        }
        assert_eq!(
            actual,
            expected.nodes.into_iter().map(|member| member.id).collect()
        );

        let keystone_index = FAMILIES.iter().position(|f| f.id == "unique:263").unwrap();
        family.set_selected(keystone_index as u32);
        assert_eq!(variant.selected(), 0);
        assert!(
            find_label("radius-jewel-preview-status")
                .text()
                .contains("Select the exact keystone")
        );
        variant.set_selected(1);
        let selected = variant
            .selected_item()
            .unwrap()
            .downcast::<gtk::StringObject>()
            .unwrap();
        let selection = selected.string();
        let chosen_id = selection.rsplit_once('#').unwrap().1;
        assert_ne!(chosen_id, "28544");
        let expected = g
            .coverage("28544", "unique:263", Variant::Keystone(chosen_id.into()))
            .unwrap();
        let summary = find_label("radius-jewel-preview-summary").text();
        assert!(summary.contains(&format!("{} candidates", expected.nodes.len())));
        assert!(summary.contains(&format!("#{chosen_id}")));
        assert_eq!(db.export_backup(build.id).unwrap(), before);
        window.close();
    }
}
