#[path = "passive_budget_view.rs"]
mod passive_budget_view;
use passive_budget_view::{Panel as PointsPanel, Points};
#[path = "passive_hub.rs"]
mod passive_hub;
pub(super) use passive_hub::HubAccess;
pub(crate) use passive_hub::profile_portrait;
#[path = "passive_scene_cache.rs"]
mod passive_scene_cache;
#[path = "passive_variant_view.rs"]
mod passive_variant_view;
use passive_scene_cache::{
    OverviewCache, Palette, Spatial, SpriteCache, SpritePlacement, TreeCanvas, WorldTileCache,
    frame_texture, world_rect,
};
#[cfg(test)]
#[path = "passive_perf_probe.rs"]
mod passive_perf_probe;
use crate::{clean_game_text, content, heading, label, scrolled, vertical};
use catalog::{Node, Tree};
use gtk::prelude::*;
use gtk4 as gtk;
pub use passive_route::RouteState;
use passive_route::{MAX_BUDGET, RouteGraph};
use passives as passive_route;
use serde_json::Value;
use std::cell::{Cell, RefCell};
use std::collections::{BTreeMap, BTreeSet};
use std::f64::consts::TAU;
use std::path::Path;
use std::rc::Rc;

const ART_JSON: &str = include_str!("../../../assets/passive-tree/atlas.json");
type Pix = gtk::gdk_pixbuf::Pixbuf;
type Rect = [i32; 4];
type SaveRoute = Rc<dyn Fn(&RouteState) -> Result<(), String>>;
type DeferredAction<T> = Rc<RefCell<Option<Rc<T>>>>;
type FrontierCache = Rc<RefCell<(u64, Rc<BTreeSet<String>>)>>;
type RouteDraw = Rc<dyn Fn(&gtk::Snapshot, &Projection)>;
type OverlayDraw = Rc<dyn Fn(&gtk::Snapshot, &Projection, f64, f64)>;
type MinimapBackdrop = ((i32, i32, i32, Filter, u64, bool), gtk::cairo::ImageSurface);

#[derive(Clone, Copy, Debug, Default)]
struct View {
    x: f64,
    y: f64,
    zoom: f64,
}
/// Presentation state survives a replacement of the saved graph model.
pub(crate) struct ViewState {
    camera: Rc<Cell<View>>,
    initialized: Rc<Cell<bool>>,
    selected: Rc<RefCell<Option<String>>>,
}
impl Default for ViewState {
    fn default() -> Self {
        Self {
            camera: Rc::new(Cell::new(View {
                x: 0.,
                y: 0.,
                zoom: 1.,
            })),
            initialized: Default::default(),
            selected: Default::default(),
        }
    }
}
#[derive(Clone, Copy, Debug)]
struct Projection {
    x: f64,
    y: f64,
    w: f64,
    h: f64,
    z: f64,
}
impl Projection {
    fn new(v: View, w: i32, h: i32, extent: f64) -> Self {
        Self {
            x: v.x,
            y: v.y,
            w: w as f64,
            h: h as f64,
            z: ((w.min(h) as f64) / (2.15 * extent) * v.zoom).max(1e-8),
        }
    }
    fn to_screen(self, x: f64, y: f64) -> (f64, f64) {
        (
            (x - self.x) * self.z + self.w / 2.,
            (y - self.y) * self.z + self.h / 2.,
        )
    }
    fn to_world(self, x: f64, y: f64) -> (f64, f64) {
        (
            (x - self.w / 2.) / self.z + self.x,
            (y - self.h / 2.) / self.z + self.y,
        )
    }
}
fn centered_zoom(v: View, w: i32, h: i32, extent: f64, factor: f64) -> View {
    let base = Projection::new(View { zoom: 1., ..v }, w, h, extent).z;
    View {
        zoom: (v.zoom * factor).clamp(0.009 / base, 0.83 / base),
        ..v
    }
}

fn hub_camera(width: f64, w: i32, h: i32, extent: f64) -> View {
    let v = View {
        x: 0.,
        y: 0.,
        zoom: 1.,
    };
    let base = Projection::new(v, w, h, extent).z;
    let z = (f64::from(w.min(h)) / (width * 1.36)).clamp(0.009, 0.83);
    View {
        zoom: z / base,
        ..v
    }
}

#[derive(Clone, Copy, Eq, PartialEq)]
enum Filter {
    Whole,
    Main,
    Allocated,
}
#[derive(Default)]
struct Detail {
    text: String,
    search: String,
    icon: [Option<Rect>; 2],
    frame: [Option<Rect>; 2],
    mastery: Option<Rect>,
    portrait: Option<&'static str>,
    start: bool,
    special_unlock: bool,
    generic_attribute: bool,
    variants: Option<Vec<passive_variant_view::Effect>>,
}
struct Art {
    images: BTreeMap<&'static str, Pix>,
    index: Value,
}

thread_local! {
    static PINNED_ART: Rc<Art> = Rc::new(Art::new());
}
fn load_art(bytes: &'static [u8]) -> Option<Pix> {
    crate::image_assets::webp(bytes, None).ok()
}
macro_rules! art_bytes {
    ($f:literal) => {
        include_bytes!(concat!("../../../assets/passive-tree/", $f, ".webp"))
    };
}
impl Art {
    fn new() -> Self {
        let images = [
            ("active", art_bytes!("skills").as_slice()),
            ("inactive", art_bytes!("skills-disabled").as_slice()),
            ("mastery", art_bytes!("mastery-effect-disabled").as_slice()),
            ("frame", art_bytes!("frame").as_slice()),
            ("Witch", art_bytes!("witch").as_slice()),
            ("Witch1", art_bytes!("asc").as_slice()),
            ("Witch2", art_bytes!("blood").as_slice()),
            ("Witch3", art_bytes!("lich").as_slice()),
            ("Witch3b", art_bytes!("abyss").as_slice()),
        ]
        .into_iter()
        .filter_map(|(key, bytes)| Some((key, load_art(bytes)?)))
        .collect();
        Self {
            images,
            index: serde_json::from_str(ART_JSON)
                .inspect_err(|e| {
                    eprintln!("Exile Loom passive atlas: {e}; using basic node shapes.")
                })
                .unwrap_or(Value::Null),
        }
    }
    fn rect(&self, which: &str, key: &str) -> Option<Rect> {
        let r = self.index[which][key].as_array()?;
        if r.len() != 4 {
            return None;
        }
        let f = |i: usize| i32::try_from(r[i].as_i64()?).ok();
        let a = [f(0)?, f(1)?, f(2)?, f(3)?];
        let p = self.images.get(which)?;
        (a[0] >= 0
            && a[1] >= 0
            && a[2] > 0
            && a[3] > 0
            && a[0].checked_add(a[2])? <= p.width()
            && a[1].checked_add(a[3])? <= p.height())
        .then_some(a)
    }
    fn picture(&self, d: &Detail, active: bool) -> Option<gtk::gdk::Texture> {
        if let Some(key) = d.portrait {
            return self.images.get(key).map(gtk::gdk::Texture::for_pixbuf);
        }
        let (key, r) = if let Some(r) = d.mastery {
            ("mastery", r)
        } else {
            (
                if active { "active" } else { "inactive" },
                d.icon[active as usize]?,
            )
        };
        let [x, y, w, h] = r;
        self.images
            .get(key)
            .map(|p| gtk::gdk::Texture::for_pixbuf(&p.new_subpixbuf(x, y, w, h)))
    }
    fn paint(&self, c: &gtk::cairo::Context, kind: &str, r: Rect, x: f64, y: f64, sz: f64) -> bool {
        let Some(p) = self.images.get(kind) else {
            return false;
        };
        let [rx, ry, rw, rh] = r;
        let _ = c.save();
        c.translate(x - sz / 2., y - sz / 2.);
        c.rectangle(0., 0., sz, sz);
        c.clip();
        c.scale(sz / rw as f64, sz / rh as f64);
        c.set_source_pixbuf(&p.new_subpixbuf(rx, ry, rw, rh), 0., 0.);
        let _ = c.paint();
        let _ = c.restore();
        true
    }
}
// Keep Inspector art at or below its crop's device-pixel dimensions. A
// snapshot preserves the original atlas pixels; only the declared logical
// display size changes when the window moves between display scales.
fn inspector_size(width: i32, height: i32, scale: f64) -> (i32, i32) {
    let factor = (1. / scale.max(1.)).min(63. / f64::from(width.max(height).max(1)));
    (
        (f64::from(width) * factor).floor() as i32,
        (f64::from(height) * factor).floor() as i32,
    )
}
fn inspector_scale(picture: &gtk::Picture) -> f64 {
    // Use fractional scale on runtimes that expose it (GDK ≥ 4.12), without
    // raising Exile Loom's existing 4.10 minimum.
    picture
        .native()
        .and_then(|native| native.surface())
        .filter(|surface| surface.find_property("scale").is_some())
        .map_or_else(
            || f64::from(picture.scale_factor()),
            |s| s.property::<f64>("scale"),
        )
}
fn paint_inspector(picture: &gtk::Picture, texture: Option<&gtk::gdk::Texture>) {
    let paintable = texture.and_then(|texture| {
        let (w, h) = inspector_size(texture.width(), texture.height(), inspector_scale(picture));
        if w <= 0 || h <= 0 {
            return None;
        }
        let (w, h) = (w as f32, h as f32);
        let snap = gtk::Snapshot::new();
        snap.append_texture(texture, &gtk::graphene::Rect::new(0., 0., w, h));
        snap.to_paintable(Some(&gtk::graphene::Size::new(w, h)))
    });
    picture.set_paintable(paintable.as_ref());
    picture.set_visible(paintable.is_some());
}
fn str_val<'a>(v: &'a Value, field: &str) -> &'a str {
    v[field].as_str().unwrap_or("")
}
fn detail(n: &Node, art: &Art, bld_class: &str, raw: &Value) -> Detail {
    let keys = if n.kind == "keystone" {
        "keystone"
    } else if n.kind == "notable" {
        "notable"
    } else {
        "normal"
    };
    let start = raw["isAscendancyStart"].as_bool().unwrap_or(false)
        || raw["classStartIndex"]
            .as_array()
            .is_some_and(|x| !x.is_empty());
    let icon = str_val(raw, "icon");
    let icon = [("inactive", "Inactive"), ("active", "Active")].map(|(which, suffix)| {
        art.rect(which, &format!("{keys}{suffix}:{icon}"))
            .or_else(|| art.rect(which, &format!("normal{suffix}:{icon}")))
    });
    let frame = [
        ("Unallocated", "PSSkillFrame"),
        ("Allocated", "PSSkillFrameActive"),
    ]
    .map(|(suffix, base)| {
        let k = if raw["isAscendancyStart"].as_bool() == Some(true) {
            return art.rect("frame", "frame:AscendancyStartNode");
        } else if n.kind == "socket" {
            Some("JewelFrame")
        } else if n.kind == "keystone" {
            Some("KeystoneFrame")
        } else if n.ascendancy.is_some() {
            Some(if n.kind == "notable" {
                "AscendancyFrameNotable"
            } else {
                "AscendancyFrameNormal"
            })
        } else if n.kind == "notable" {
            Some("NotableFrame")
        } else {
            None
        };
        let key = k
            .map(|k| format!("{k}{suffix}"))
            .unwrap_or_else(|| base.into());
        art.rect("frame", &format!("frame:{key}"))
    });
    let portrait = if start {
        match n.ascendancy.as_deref() {
            Some("Witch1") => Some("Witch1"),
            Some("Witch2") => Some("Witch2"),
            Some("Witch3") => Some("Witch3"),
            Some("Witch3b") => Some("Witch3b"),
            None if n.id == "54447" && bld_class == "Witch" => Some("Witch"),
            _ => None,
        }
    } else {
        None
    };
    let text = clean_game_text(
        &raw["stats"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(Value::as_str)
            .collect::<Vec<_>>()
            .join("\n"),
    );
    let search = format!("{} {} {}", n.id, n.name, text).to_lowercase();
    let mastery = art.rect(
        "mastery",
        &format!(
            "masteryEffectInactive:{}",
            str_val(raw, "activeEffectImage")
        ),
    );
    Detail {
        text,
        search,
        icon,
        frame,
        mastery,
        portrait,
        start,
        special_unlock: raw.get("unlockConstraint").is_some_and(|v| !v.is_null()),
        generic_attribute: raw["isGenericAttribute"] == true,
        variants: passive_variant_view::effects(raw),
    }
}
fn perf_draw<R>(draw: impl FnOnce() -> R) -> R {
    #[cfg(test)]
    {
        passive_perf_probe::timed(draw)
    }
    #[cfg(not(test))]
    {
        draw()
    }
}
fn scene_cache_frame(
    w: i32,
    h: i32,
    factor: i32,
) -> Option<(gtk::cairo::ImageSurface, gtk::cairo::Context)> {
    let surface = gtk::cairo::ImageSurface::create(
        gtk::cairo::Format::ARgb32,
        w.checked_mul(factor)?,
        h.checked_mul(factor)?,
    )
    .ok()?;
    surface.set_device_scale(factor as f64, factor as f64);
    let ctx = gtk::cairo::Context::new(&surface).ok()?;
    Some((surface, ctx))
}
// The local HTML renderer's radius law (in logical pixels). Keep icon and
// frame proportions separate from map position and physical display scale.
fn node_radius(kind: &str, attribute: bool, start: bool, z: f64) -> f64 {
    let r = if start {
        9.
    } else if attribute {
        3.3
    } else {
        match kind {
            "keystone" => 7.,
            "notable" => 5.5,
            "socket" => 6.7,
            "mastery" => 4.,
            _ => 3.,
        }
    };
    r * (z / 0.11).sqrt().clamp(0.63, 1.7)
}
fn dot_color(c: &gtk::cairo::Context, category: usize) {
    let (a, b, d) = [
        (0.98, 0.76, 0.42),
        (0.56, 0.78, 0.83),
        (0.95, 0.74, 0.48),
        (0.45, 0.59, 0.49),
    ][category];
    c.set_source_rgb(a, b, d);
}
fn visible(n: &Node, filter: Filter, planned: &BTreeSet<String>) -> bool {
    match filter {
        Filter::Whole => true,
        Filter::Main => n.ascendancy.is_none(),
        Filter::Allocated => planned.contains(&n.id),
    }
}
/// Import size cap mirroring the HTML planner's 500 kB file limit (tree.js).
const IMPORT_ROUTE_MAX_BYTES: usize = 500_000;

/// Parse an imported route file fail-closed: the size cap, JSON syntax, the
/// strict schema and the budget checks all run before any state can touch the
/// UI (HTML import contract, tree.js:1290). Errors are owner-readable.
fn parse_route_import(bytes: &[u8]) -> Result<RouteState, String> {
    if bytes.len() > IMPORT_ROUTE_MAX_BYTES {
        return Err("The imported file is too large (500 kB limit).".into());
    }
    let value: Value = serde_json::from_slice(bytes)
        .map_err(|_| "The imported file is not valid JSON.".to_string())?;
    RouteState::from_json(&value)
}

fn parse_planned(build: &Value) -> BTreeSet<String> {
    build["tree"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|n| n.as_str().or_else(|| n["id"].as_str()).map(str::to_owned))
        .collect()
}
fn bounds(data: &Tree, keep: impl Fn(&Node) -> bool) -> Option<(f64, f64, f64, f64)> {
    let mut it = data.nodes.iter().filter(|n| keep(n));
    let n = it.next()?;
    Some(it.fold((n.x, n.y, n.x, n.y), |(a, b, c, d), n| {
        (a.min(n.x), b.min(n.y), c.max(n.x), d.max(n.y))
    }))
}
fn fit(bounds: (f64, f64, f64, f64), w: i32, h: i32, extent: f64) -> View {
    let (a, b, c, d) = bounds;
    let world = (w.min(h) as f64 / (2.15 * extent)).max(1e-8);
    let z = (w as f64 / (c - a + 900.)).min(h as f64 / (d - b + 900.)) / world;
    View {
        x: (a + c) / 2.,
        y: (b + d) / 2.,
        zoom: z.clamp(0.35, 16.),
    }
}
/// Canvas click-to-allocate gate — the HTML planner's "Click an adjacent
/// node to allocate it" contract: a plain click allocates only when the
/// node is not allocated yet and sits in the affordable frontier (adjacent
/// to the owned boundary with budget left). The start itself, allocated
/// nodes (refund stays inspector-only), non-adjacent nodes and exhausted
/// budgets only inspect — the gate never errors on them.
fn canvas_alloc_gate(state: &RouteState, graph: &RouteGraph, id: &str) -> bool {
    !state.contains(id) && graph.allocatable_frontier(state).contains(id)
}

fn start_id(class: &str) -> Option<&'static str> {
    match class {
        "Witch" | "Sorceress" => Some("54447"),
        "Marauder" | "Warrior" => Some("47175"),
        "Ranger" | "Huntress" => Some("50459"),
        "Duelist" | "Mercenary" => Some("50986"),
        "Monk" | "Shadow" => Some("44683"),
        "Templar" | "Druid" => Some("61525"),
        _ => None,
    }
}

/// One-line label for a Find Routes option: point cost plus a shortened node
/// chain, in the spirit of the HTML draft panel.
fn route_label(data: &Tree, graph: &RouteGraph, r: &passive_route::Route) -> String {
    let names: Vec<String> = r
        .nodes
        .iter()
        .map(|id| {
            data.nodes
                .iter()
                .find(|n| &n.id == id)
                .map_or_else(|| id.to_string(), |n| n.name.clone())
        })
        .collect();
    let head = names
        .iter()
        .take(4)
        .map(String::as_str)
        .collect::<Vec<_>>()
        .join(" → ");
    let tail = if names.len() > 4 {
        format!(" → … {} nodes", names.len())
    } else {
        String::new()
    };
    format!("{} pts · {head}{tail}", graph.route_cost(r))
}

pub struct PassiveEdit {
    pub state: RouteState,
    pub save: SaveRoute,
}

#[cfg(test)]
pub fn page(release: &Path, build: &Value) -> gtk::Box {
    page_editable(release, build, None)
}

/// Visual projection only: retain pinned IDs and connections, center the
/// selected ascendancy over the hub like the HTML renderer, and don't draw
/// competing ascendancy panels over it. The canonical DB stays untouched.
fn project_layout(data: Tree, active: Option<&str>, centers: &mut BTreeMap<u64, [f64; 2]>) -> Tree {
    let source_origin = active.and_then(|id| {
        data.nodes.iter().find_map(|n| {
            if n.ascendancy.as_deref() != Some(id) {
                return None;
            }
            let v: Value = serde_json::from_str(&n.raw).ok()?;
            if v["isAscendancyStart"] != true {
                return None;
            }
            centers.get(&v["group"].as_u64()?).copied()
        })
    });
    let mut groups = BTreeSet::new();
    let mut remap = vec![None; data.nodes.len()];
    let mut nodes = Vec::new();
    for (i, mut node) in data.nodes.into_iter().enumerate() {
        if node.ascendancy.is_some() && node.ascendancy.as_deref() != active {
            continue;
        }
        if node.ascendancy.is_some()
            && let Some([ox, oy]) = source_origin
        {
            node.x -= ox;
            node.y -= oy;
            if let Ok(mut raw) = serde_json::from_str::<Value>(&node.raw) {
                if let Some(id) = raw["group"].as_u64() {
                    groups.insert(id);
                }
                if let Some(rows) = raw["connections"].as_array_mut() {
                    for row in rows {
                        if let (Some(x), Some(y)) = (row["orbitX"].as_f64(), row["orbitY"].as_f64())
                        {
                            row["orbitX"] = serde_json::json!(x - ox);
                            row["orbitY"] = serde_json::json!(y - oy);
                        }
                    }
                }
                node.raw = raw.to_string();
            }
        }
        remap[i] = Some(nodes.len());
        nodes.push(node);
    }
    if let Some([ox, oy]) = source_origin {
        for id in groups {
            if let Some(c) = centers.get_mut(&id) {
                c[0] -= ox;
                c[1] -= oy;
            }
        }
    }
    let edges = data
        .edges
        .into_iter()
        .filter_map(|(a, b)| Some((remap[a]?, remap[b]?)))
        .collect();
    Tree {
        nodes,
        edges,
        class_ascendancies: data.class_ascendancies,
    }
}
#[cfg(test)]
pub fn page_editable(release: &Path, build: &Value, edit: Option<PassiveEdit>) -> gtk::Box {
    page_inner(release, build, edit, false, None, None, Default::default())
}

pub(super) fn overview_preview(
    release: &Path,
    build: &Value,
    access: Option<HubAccess>,
) -> gtk::Box {
    page_inner(release, build, None, true, access, None, Default::default())
}

#[cfg(test)]
pub(super) fn with_hub(
    release: &Path,
    build: &Value,
    edit: Option<PassiveEdit>,
    access: Option<HubAccess>,
) -> gtk::Box {
    with_hub_state(release, build, edit, access, Default::default())
}
pub(super) fn with_hub_state(
    release: &Path,
    build: &Value,
    edit: Option<PassiveEdit>,
    access: Option<HubAccess>,
    view: Rc<ViewState>,
) -> gtk::Box {
    page_inner(release, build, edit, false, access, None, view)
}

pub(super) fn with_scoped_points(
    release: &Path,
    build: &Value,
    routes: &passives::weapon_sets::WeaponRoutes,
    active: passives::weapon_sets::Set,
    access: Option<HubAccess>,
    view: Rc<ViewState>,
) -> gtk::Box {
    page_inner(
        release,
        build,
        None,
        false,
        access,
        Some(Points::scoped(routes, active)),
        view,
    )
}

fn page_inner(
    release: &Path,
    build: &Value,
    edit: Option<PassiveEdit>,
    inline: bool,
    access: Option<HubAccess>,
    scoped_points: Option<Points>,
    presentation: Rc<ViewState>,
) -> gtk::Box {
    let shell = if inline { vertical(8) } else { content() };
    if !inline {
        shell.append(&heading("Passive Tree"));
    }
    let mut class = str_val(build, "character_class");
    if class.is_empty() {
        class = str_val(build, "class");
    }
    if class.is_empty() {
        class = str_val(build, "className");
    }
    if class.is_empty() && str_val(build, "id") == "demon-magus" {
        class = "Witch";
    }
    // Class-resolved tree: the export's declared per-class effect overrides
    // (name, stats, icon, classification) are applied before any renderer,
    // search or inspector consumer reads this tree. Physical identity is
    // preserved, so route graphs and saved allocations are unaffected.
    let ascendancy_choice = str_val(build, "ascendancy");
    let Ok(data) = catalog::tree_for(release, class, Some(ascendancy_choice)) else {
        shell.append(&label("The verified tree could not be opened."));
        return shell;
    };
    let active_ascendancy = catalog::ascendancy_id(release, class, str_val(build, "ascendancy"))
        .ok()
        .flatten();
    let mut centers = catalog::passive_orbit_centres(release).unwrap_or_default();
    let data = Rc::new(project_layout(
        data,
        active_ascendancy.as_deref(),
        &mut centers,
    ));
    // Overview reads only the explicit selections from this save's verified
    // normal route. Scoped weapon workspaces have a separate point contract.
    let overview_variants = inline
        .then(|| {
            let access = access.as_ref()?;
            let (_, doc) = access.store.load_route(access.build.id).ok()??;
            let state = RouteState::from_json(&doc).ok()?;
            if state.ascendancy_variants.is_empty()
                || access
                    .store
                    .load_workspace(access.build.id, release)
                    .ok()?
                    .is_some_and(|(_, w)| w.weapon_scope.is_some())
            {
                return None;
            }
            catalog::verify(release).ok()?;
            let graph =
                RouteGraph::with_ascendancy(&data, class, active_ascendancy.as_deref()?).ok()?;
            Some(graph.selected_ascendancy_effects(&state).ok()?.clone())
        })
        .flatten()
        .unwrap_or_default();
    let art = PINNED_ART.with(Clone::clone);
    let hub = passive_hub::Hub::new(&art, release, class, active_ascendancy.as_deref(), access)
        .map_err(|e| {
            eprintln!("Exile Loom hub: {e}");
            shell.append(&label(&format!(
                "Could not open the original hub artwork: {e}"
            )));
        })
        .ok();
    let hub_hover = Rc::new(Cell::new(None));

    let index: Rc<Vec<_>> = Rc::new(
        data.nodes
            .iter()
            .map(|n| {
                detail(
                    n,
                    &art,
                    class,
                    &serde_json::from_str(&n.raw).unwrap_or_default(),
                )
            })
            .collect(),
    );
    let baseline = parse_planned(build);
    // The controller supplies validated editable state only for saved builds.
    // Read-only projections pass None, independently of their baseline rows.
    let mut edit_problem = None;
    let edit = edit.and_then(|e| {
        if catalog::verify(release).is_err() {
            edit_problem = Some("Tree verification failed; editing is unavailable.");
            return None;
        }
        let choice = active_ascendancy.as_deref().unwrap_or("");
        match RouteGraph::with_ascendancy(&data, class, choice)
            .and_then(|g| g.validate(&e.state).map(|_| g))
        {
            Ok(g) => Some((Rc::new(g), Rc::new(RefCell::new(e.state)), e.save)),
            Err(err) => {
                edit_problem = Some(err.note());
                None
            }
        }
    });
    let planned = edit
        .as_ref()
        .map(|(_, state, _)| state.borrow().all_allocated())
        .unwrap_or(baseline);
    let ids = Rc::new(RefCell::new(planned));
    // Marked-nodes filter state (HTML search row: "Marked nodes" toggle plus
    // the "N marked" counter). Marks only exist on editable drafts, so a
    // read-only page keeps the empty set and the toggle stays insensitive.
    let marked_only = Rc::new(Cell::new(false));
    let marks_rc: Rc<RefCell<BTreeSet<String>>> = Rc::new(RefCell::new(
        edit.as_ref()
            .map(|(_, state, _)| state.borrow().marks.clone())
            .unwrap_or_default(),
    ));
    let marked_count = gtk::Label::new(Some(&format!("{} marked", marks_rc.borrow().len())));
    let ids_initial = ids.borrow();
    let known = ids_initial
        .iter()
        .filter(|id| data.nodes.iter().any(|n| &n.id == *id))
        .count();
    let root_id = edit
        .as_ref()
        .map(|(g, _, _)| g.root().to_owned())
        // Data-driven class start: the official tree's `classStartIndex` is
        // the same source the RouteGraph root uses, so the start marker,
        // "Class start" and the initial camera can never disagree with the
        // graph. The static table stays only as a fallback for views where
        // the graph cannot be built (unknown/empty class).
        .or_else(|| {
            RouteGraph::new(&data, class)
                .ok()
                .map(|g| g.root().to_owned())
        })
        .or_else(|| start_id(class).map(str::to_owned));
    let class_root = root_id.and_then(|id| data.nodes.iter().position(|n| n.id == id));
    let status = gtk::Label::new(None);
    status.set_xalign(0.);
    status.set_wrap(true);
    let class_note = if !class.is_empty() {
        format!(" · {class}")
    } else {
        String::new()
    };
    let name = str_val(build, "name");
    let count = if build["kind"] == "external-reference" {
        format!(
            "{known} exact IDs mapped from published reference · allocation and spend not validated"
        )
    } else if known != 0 {
        format!(
            "{known} allocated nodes in {}",
            if name.is_empty() { "this build" } else { name }
        )
    } else {
        "No allocated nodes in this build".into()
    };
    status.set_text(&if edit.is_some() {
        format!("Native route{class_note} · pinned official graph")
    } else {
        format!("{count}{class_note} · pinned official graph · read-only")
    });
    shell.append(&status);
    if edit.is_none() && !inline {
        // Source-only projections and non-persistent windows have no editor.
        shell.append(&label(if scoped_points.is_some() {
            "This graph shows the active set. Cyan borders identify direct jewel eligibility, not available points. Edit scoped points in Weapon routes."
        } else {
            "This view is read-only. Open the saved build from Builds to edit its passive tree."
        }));
    }
    if ids_initial.len() > known {
        shell.append(&label(&format!(
            "{} saved nodes do not exist in this graph revision and are not drawn.",
            ids_initial.len() - known
        )));
    }

    drop(ids_initial);
    if let Some(message) = edit_problem {
        shell.append(&label(message));
    }

    let route_message = label("");
    let spend = gtk::Button::with_label("Allocate passive");
    spend.set_sensitive(false);
    let mark_btn = gtk::Button::with_label("Mark passive");
    mark_btn.set_tooltip_text(Some(
        "Mark for attention without spending points — the HTML planner's Marked key. Shift-click on the tree does the same.",
    ));
    mark_btn.set_sensitive(false);
    // Undo/redo for the planned route (HTML commit()/undo-redo stacks).
    let undo_btn = gtk::Button::with_label("Undo");
    undo_btn.set_tooltip_text(Some("Undo the last route change (Ctrl+Z)."));
    undo_btn.set_sensitive(false);
    let redo_btn = gtk::Button::with_label("Redo");
    redo_btn.set_tooltip_text(Some("Redo the undone change (Ctrl+Y or Ctrl+Shift+Z)."));
    redo_btn.set_sensitive(false);
    // Reset this tree / Export / Import route (HTML tree.js:1362, :172, :1289):
    // reset clears allocations and attribute choices but keeps marks and the
    // planning budget, and is recorded like every other commit; export/import
    // move the RouteState JSON through a file dialog, fail-closed.
    let reset_btn = gtk::Button::with_label("Reset this tree");
    reset_btn.set_tooltip_text(Some(
        "Clear all allocations and passive choices. Marks and the planning budget stay; Undo restores the plan (Ctrl+Z).",
    ));
    reset_btn.set_widget_name("passive-reset-tree");
    reset_btn.set_sensitive(false);
    let export_btn = gtk::Button::with_label("Export route…");
    export_btn.set_tooltip_text(Some("Save the current passive route as a JSON file."));
    export_btn.set_widget_name("passive-export-route");
    export_btn.set_sensitive(false);
    let import_btn = gtk::Button::with_label("Import route…");
    import_btn.set_tooltip_text(Some(
        "Replace the current route from an exported JSON file. Malformed, over-budget or invalid files are rejected without changes.",
    ));
    import_btn.set_widget_name("passive-import-route");
    import_btn.set_sensitive(false);
    let undo_cell: DeferredAction<dyn Fn()> = Rc::new(RefCell::new(None));
    let redo_cell: DeferredAction<dyn Fn()> = Rc::new(RefCell::new(None));
    // Find Routes (HTML routeOptions/applyRoute): options computed from the
    // current allocation, applied as whole routes under budget validation.
    let routes_btn = gtk::Button::with_label("Find routes");
    routes_btn.set_tooltip_text(Some(
        "Preview shortest and alternative routes from this allocation (Ctrl+Shift+R).",
    ));
    routes_btn.set_sensitive(false);
    let routes_store: Rc<RefCell<Vec<passive_route::Route>>> = Rc::new(RefCell::new(Vec::new()));
    let route_preview = Rc::new(RefCell::new(Vec::<usize>::new()));
    let route_apply = gtk::Button::with_label("Apply selected route");
    route_apply.set_visible(false);
    route_apply.set_sensitive(false);
    let route_price = label("");
    route_price.set_ellipsize(gtk::pango::EllipsizeMode::End);
    route_price.set_wrap(false);
    let routes_list = gtk::ListBox::new();
    routes_list.set_activate_on_single_click(false);
    routes_list.add_css_class("boxed-list");
    routes_list.update_property(&[gtk::accessible::Property::Label("Route options")]);
    let routes_scroll = scrolled(&routes_list);
    routes_scroll.set_min_content_height(96);
    routes_scroll.set_policy(gtk::PolicyType::Never, gtk::PolicyType::Automatic);
    routes_scroll.set_visible(false);
    let history_tools = gtk::Box::new(gtk::Orientation::Horizontal, 8);
    if edit.is_some() {
        history_tools.append(&undo_btn);
        history_tools.append(&redo_btn);
        history_tools.append(&reset_btn);
        history_tools.append(&export_btn);
        history_tools.append(&import_btn);
    }
    if edit.is_some() || hub.is_some() {
        shell.append(&history_tools);
    }
    let editor_controls = edit.as_ref().map(|(_, state, _)| {
        let budget = gtk::SpinButton::with_range(0., f64::from(MAX_BUDGET), 1.);
        budget.set_numeric(true);
        budget.set_value(f64::from(state.borrow().main_budget().unwrap_or(0)));
        budget.set_accessible_role(gtk::AccessibleRole::SpinButton);
        budget.update_property(&[gtk::accessible::Property::Label("Main planning limit")]);
        budget.set_tooltip_text(Some(
            "Set an optional lower planning limit. The standard caps are 123 main and 8 separate Ascendancy points; they are not recorded earned points.",
        ));
        let apply = gtk::Button::with_label("Set cap");
        apply.update_property(&[gtk::accessible::Property::Label("Set point budget")]);
        let keys=gtk::EventControllerKey::new();
        keys.set_propagation_phase(gtk::PropagationPhase::Capture);
        keys.connect_key_pressed({
            let b=apply.downgrade();
            move |_,key,_,_|{
                if matches!(key,gtk::gdk::Key::Return | gtk::gdk::Key::KP_Enter)
                    && let Some(b)=b.upgrade(){
                    b.emit_clicked();
                    return gtk::glib::Propagation::Stop;
                }
                gtk::glib::Propagation::Proceed
            }
        });
        budget.add_controller(keys);
        (budget, apply)
    });
    let toolbar = gtk::Box::new(gtk::Orientation::Horizontal, 8);
    let query = gtk::SearchEntry::builder()
        .placeholder_text("Find by name, stat or ID")
        .hexpand(true)
        .build();
    query.set_widget_name("passive-node-search");
    let points_panel = if inline {
        None
    } else {
        let points = scoped_points
            .or_else(|| {
                edit.as_ref()
                    .map(|(g, state, _)| Points::from_route(g, &state.borrow()))
            })
            .or_else(|| {
                if build["kind"] == "external-reference" {
                    return None;
                }
                let graph = RouteGraph::with_ascendancy(
                    &data,
                    class,
                    active_ascendancy.as_deref().unwrap_or(""),
                )
                .ok()?;
                let state = graph.seed_snapshot(&build["tree"]).ok()?;
                Some(Points::from_route(&graph, &state))
            })
            .unwrap_or_default();
        let shortcuts = gtk::EventControllerKey::new();
        shortcuts.set_propagation_phase(gtk::PropagationPhase::Capture);
        shortcuts.connect_key_pressed({
            let (q, r) = (query.downgrade(), routes_btn.downgrade());
            let cap = editor_controls.as_ref().map(|(input, _)| input.downgrade());
            move |_, key, _, mods| {
                if key == gtk::gdk::Key::f
                    && mods.contains(gtk::gdk::ModifierType::CONTROL_MASK)
                    && let Some(q) = q.upgrade()
                {
                    q.grab_focus();
                    return gtk::glib::Propagation::Stop;
                }
                if matches!(key, gtk::gdk::Key::b | gtk::gdk::Key::B)
                    && mods.contains(
                        gtk::gdk::ModifierType::CONTROL_MASK | gtk::gdk::ModifierType::SHIFT_MASK,
                    )
                    && let Some(input) = cap.as_ref().and_then(|b| b.upgrade())
                {
                    input.grab_focus();
                    return gtk::glib::Propagation::Stop;
                }
                if matches!(key, gtk::gdk::Key::r | gtk::gdk::Key::R)
                    && mods.contains(
                        gtk::gdk::ModifierType::CONTROL_MASK | gtk::gdk::ModifierType::SHIFT_MASK,
                    )
                    && let Some(r) = r.upgrade()
                    && r.is_sensitive()
                {
                    r.emit_clicked();
                    return gtk::glib::Propagation::Stop;
                }
                gtk::glib::Propagation::Proceed
            }
        });
        shell.add_controller(shortcuts);
        Some(PointsPanel::new(points, &query, editor_controls.as_ref()))
    };
    let mode = gtk::DropDown::from_strings(&["Whole tree", "Main tree", "Allocated only"]);
    let zoom_in = gtk::Button::with_label("Zoom in");
    zoom_in.set_tooltip_text(Some(
        "Zoom towards the centre — the HTML planner's Zoom in.",
    ));
    let zoom_out = gtk::Button::with_label("Zoom out");
    zoom_out.set_tooltip_text(Some(
        "Zoom out from the centre — the HTML planner's Zoom out.",
    ));
    let reset = gtk::Button::with_label("Fit tree");
    let fit_plan = gtk::Button::with_label("Fit allocation");
    let center = gtk::Button::with_label("Class start");
    let marked_toggle = gtk::CheckButton::with_label("Marked nodes");
    marked_toggle.set_tooltip_text(Some(
        "Show only marked nodes — the HTML planner's Marked nodes filter.",
    ));
    marked_toggle.set_sensitive(edit.is_some());
    fit_plan.set_sensitive(known != 0);
    center.set_sensitive(class_root.is_some());
    let controls: [&gtk::Widget; 9] = [
        query.upcast_ref(),
        mode.upcast_ref(),
        zoom_in.upcast_ref(),
        zoom_out.upcast_ref(),
        reset.upcast_ref(),
        fit_plan.upcast_ref(),
        center.upcast_ref(),
        marked_toggle.upcast_ref(),
        marked_count.upcast_ref(),
    ];
    if inline {
        let wrapped = crate::skill_layout::Rows::wrap(false);
        for w in controls {
            wrapped.add(w);
        }
        shell.append(&wrapped);
    } else {
        for w in controls.into_iter().skip(1) {
            toolbar.append(w);
        }
        shell.append(&toolbar);
    }
    let area = TreeCanvas::new();
    area.set_widget_name("passive-tree-canvas");
    area.update_property(&[
        gtk::accessible::Property::Label("Passive tree map"),
        gtk::accessible::Property::Description(
            "Arrow keys pan; + and − zoom; / focuses passive search.",
        ),
    ]);
    if inline {
        area.set_size_request(250, 435);
        area.set_overflow(gtk::Overflow::Hidden);
    }
    let mini = gtk::DrawingArea::builder()
        .content_width(156)
        .content_height(120)
        .halign(gtk::Align::End)
        .valign(gtk::Align::End)
        .margin_end(12)
        .margin_bottom(12)
        .build();
    mini.set_tooltip_text(Some("Minimap · click to pan"));
    let overlay = gtk::Overlay::new();
    overlay.set_child(Some(&area));
    overlay.add_overlay(&mini);
    // HTML-parity map HUD (tree.css .pt-map-hud): a zoom readout in the same
    // `round(z*1000)%` format as the web planner plus the key colours. Real
    // widgets keep the text crisp, selectable-free and accessible.
    let zoom_label = gtk::Label::new(Some("100%"));
    zoom_label.set_widget_name("passive-tree-zoom");
    let legend = gtk::Box::new(gtk::Orientation::Horizontal, 10);
    legend.set_halign(gtk::Align::Start);
    legend.set_valign(gtk::Align::Start);
    legend.set_margin_start(10);
    legend.set_margin_top(8);
    let hud_key = |markup: &str| {
        let l = gtk::Label::new(None);
        l.set_markup(markup);
        l
    };
    legend.append(&zoom_label);
    legend.append(&hud_key("<span foreground=\"#f0c67b\">●</span> Allocated"));
    legend.append(&hud_key(
        "<span foreground=\"#b9ecba\">●</span> Can allocate",
    ));
    legend.append(&hud_key("<span foreground=\"#eec3ff\">●</span> Marked"));
    if !inline {
        overlay.add_overlay(&legend);
    }
    let side = vertical(6);
    side.set_size_request(205, 0);
    let portrait = gtk::Picture::new();
    portrait.set_widget_name("passive-inspector-art");
    portrait.set_can_shrink(false);
    let inspect_texture = Rc::new(RefCell::new(None::<gtk::gdk::Texture>));
    portrait.connect_scale_factor_notify({
        let texture = inspect_texture.clone();
        move |p| paint_inspector(p, texture.borrow().as_ref())
    });
    // The inspector picture is initially hidden. Connect on its containing
    // sidebar's map so the surface subscription doesn't depend on a selection.
    let scale_subscription = Rc::new(RefCell::new(
        None::<(gtk::gdk::Surface, gtk::glib::SignalHandlerId)>,
    ));
    side.connect_map({
        let (picture, texture, subscription) = (
            portrait.downgrade(),
            inspect_texture.clone(),
            scale_subscription.clone(),
        );
        move |side| {
            let Some(p) = picture.upgrade() else { return };
            paint_inspector(&p, texture.borrow().as_ref());
            let Some(surface) = side.native().and_then(|native| native.surface()) else {
                return;
            };
            if surface.find_property("scale").is_some() && subscription.borrow().is_none() {
                let (picture, texture) = (picture.clone(), texture.clone());
                let handler = surface.connect_notify_local(Some("scale"), move |_, _| {
                    if let Some(p) = picture.upgrade() {
                        paint_inspector(&p, texture.borrow().as_ref());
                    }
                });
                subscription.replace(Some((surface, handler)));
            }
        }
    });
    side.connect_unmap(move |_| {
        if let Some((surface, handler)) = scale_subscription.borrow_mut().take() {
            surface.disconnect(handler);
        }
    });
    portrait.set_halign(gtk::Align::Start);
    portrait.set_visible(false);
    side.append(&portrait);
    let title = label("Inspect a passive");
    title.add_css_class("title-3");
    side.append(&title);
    let stats = label(if inline {
        "Click a node to inspect it. Ctrl + wheel: zoom. Drag: pan."
    } else if edit.is_some() {
        "Click an adjacent node to allocate. Wheel: zoom. Drag: pan. Shift-click marks. Refund from the inspector."
    } else {
        "Click a node or pick a search result to inspect it. Wheel: zoom. Drag: pan."
    });
    stats.set_selectable(true);
    side.append(&stats);
    let attrs =
        gtk::DropDown::from_strings(&["Not recorded", "Strength", "Dexterity", "Intelligence"]);
    attrs.update_property(&[gtk::accessible::Property::Label(
        "Attribute choice on selected passive",
    )]);
    let attr = gtk::Button::with_label("Save attribute choice");
    attrs.set_visible(false);
    attr.set_visible(false);
    let variants = passive_variant_view::Panel::new();
    if edit.is_some() {
        side.append(&spend);
        side.append(&mark_btn);
        side.append(&routes_btn);
        side.append(&routes_scroll);
        side.append(&attrs);
        side.append(&attr);
        side.append(&variants.widget);
        side.append(&route_message);
    }
    let result_status = label("");
    side.append(&result_status);
    let results = gtk::ListBox::new();
    results.set_widget_name("passive-search-results");
    results.add_css_class("boxed-list");
    let results_scroll = scrolled(&results);
    if inline {
        results_scroll.set_min_content_height(120);
    }
    side.append(&results_scroll);
    if inline {
        side.add_css_class("overview-tree-inspector");
        shell.append(&crate::overview_layout::Layout::columns(
            &overlay, &side, 700, 76,
        ));
    } else {
        // A node description or route row must never change the map viewport.
        // The inspector scrolls independently and its text wraps at its own width.
        let inspector = scrolled(&side);
        side.add_css_class("overview-tree-inspector");
        inspector.set_hexpand(false);
        inspector.set_policy(gtk::PolicyType::External, gtk::PolicyType::Automatic);
        inspector.set_size_request(246, -1);
        inspector.set_propagate_natural_width(false);
        inspector.set_propagate_natural_height(false);
        inspector.set_overflow(gtk::Overflow::Hidden);
        let split = gtk::Box::new(gtk::Orientation::Horizontal, 4);
        split.set_vexpand(true);
        overlay.set_hexpand(true);
        overlay.set_vexpand(true);
        split.append(&overlay);
        let right = vertical(4);
        right.set_hexpand(false);
        if let Some(panel) = &points_panel {
            right.append(panel.widget());
        }
        right.append(&inspector);
        if edit.is_some() {
            // Keep the action on screen even when the description or list
            // fills the inspector. Only the body above this footer scrolls.
            let footer = vertical(4);
            footer.add_css_class("overview-tree-inspector");
            footer.append(&route_price);
            footer.append(&route_apply);
            route_apply
                .bind_property("visible", &footer, "visible")
                .sync_create()
                .build();
            right.append(&footer);
        }
        split.append(&right);
        shell.append(&split);
    }
    let extent = data
        .nodes
        .iter()
        .map(|n| n.x.abs().max(n.y.abs()))
        .fold(1., f64::max);
    let map_bounds =
        bounds(&data, |n| n.ascendancy.is_none()).unwrap_or((-extent, -extent, extent, extent));
    let view = presentation.camera.clone();
    let filter = Rc::new(Cell::new(Filter::Whole));
    let picked = Rc::new(Cell::new(None::<usize>));
    let drag_moved = Rc::new(Cell::new(false));
    let spatial = Rc::new(Spatial::with_orbits(&data, &centers));
    let palette = Rc::new(RefCell::new(Palette::default()));
    let revision = Rc::new(Cell::new(0_u64));
    let redraw: Rc<dyn Fn()> = {
        let (a, m, zl) = (area.downgrade(), mini.downgrade(), zoom_label.downgrade());
        let view = view.clone();
        Rc::new(move || {
            let Some(a) = a.upgrade() else { return };
            let z = Projection::new(view.get(), a.width(), a.height(), extent)
                .z
                .max(1e-8);
            if let Some(zl) = zl.upgrade() {
                zl.set_text(&format!("{}%", (z * 1000.).round() as i64));
            }
            a.queue_draw();
            if let Some(m) = m.upgrade() {
                m.queue_draw();
            }
        })
    };
    // Can-allocate frontier + marks overlay: the HTML planner highlights
    // allocatable neighbours ("CanAllocate" frame state) and owner marks
    // (purple key). Rings are recorded onto the finished frame, so the scene
    // caches stay untouched and panning/zooming never re-walks the graph.
    // The frontier itself is cached per route revision (u64::MAX = cold).
    let frontier_cache: FrontierCache = Rc::new(RefCell::new((u64::MAX, Rc::new(BTreeSet::new()))));
    let route_draw: RouteDraw = {
        let (route, data, spatial) = (route_preview.clone(), data.clone(), spatial.clone());
        Rc::new(move |target, p| {
            let route = route.borrow();
            if route.is_empty() {
                return;
            }
            let viewport = gtk::graphene::Rect::new(0., 0., p.w as f32, p.h as f32);
            let ctx = target.append_cairo(&viewport);
            let draw = || {
                for &edge in route.iter() {
                    let (i, j) = data.edges[edge];
                    spatial.path(&ctx, edge, &data.nodes[i], &data.nodes[j], p.z, |x, y| {
                        p.to_screen(x, y)
                    });
                }
            };
            ctx.set_source_rgba(0.18, 0.13, 0.035, 0.96);
            ctx.set_line_width(7.);
            draw();
            let _ = ctx.stroke();
            ctx.set_dash(&[8., 5.], 0.);
            ctx.set_source_rgb(1., 0.88, 0.42);
            ctx.set_line_width(3.5);
            draw();
            let _ = ctx.stroke();
        })
    };
    let overlay_draw: OverlayDraw = {
        let (data, index, filter, ids, spatial) = (
            data.clone(),
            index.clone(),
            filter.clone(),
            ids.clone(),
            spatial.clone(),
        );
        let (marked_only, marks_rc) = (marked_only.clone(), marks_rc.clone());
        let edit = edit
            .as_ref()
            .map(|(g, state, _)| (g.clone(), state.clone()));
        let revision = revision.clone();
        let frontier_cache = frontier_cache.clone();
        let direct = if scoped_points.is_some() {
            build["_direct_jewel_eligible"]
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(Value::as_str)
                .map(str::to_owned)
                .collect::<BTreeSet<_>>()
        } else {
            BTreeSet::new()
        };
        Rc::new(move |target, p, w, h| {
            let (frontier, marks) = if let Some((graph, state)) = edit.as_ref() {
                let rev = revision.get();
                let mut cached = frontier_cache.borrow_mut();
                if cached.0 != rev {
                    cached.1 = Rc::new(graph.allocatable_frontier(&state.borrow()));
                    cached.0 = rev;
                }
                (cached.1.clone(), state.borrow().marks.clone())
            } else {
                (Rc::new(BTreeSet::new()), BTreeSet::new())
            };
            if frontier.is_empty() && marks.is_empty() && direct.is_empty() {
                return;
            }
            let ids = ids.borrow();
            let viewport = gtk::graphene::Rect::new(0., 0., w as f32, h as f32);
            let ring = |i: usize, grow: f64, rgb: (f64, f64, f64), width: f64| {
                let n = &data.nodes[i];
                if !visible(n, filter.get(), &ids)
                    || (marked_only.get() && !marks_rc.borrow().contains(&n.id))
                {
                    return;
                }
                let (x, y) = p.to_screen(n.x, n.y);
                if x < -40. || y < -40. || x > w + 40. || y > h + 40. {
                    return;
                }
                let r =
                    node_radius(&n.kind, index[i].generic_attribute, index[i].start, p.z) + grow;
                let glow = target.append_cairo(&viewport);
                glow.set_source_rgb(rgb.0, rgb.1, rgb.2);
                glow.set_line_width(width);
                glow.arc(x, y, r, 0., TAU);
                let _ = glow.stroke();
            };
            for &i in &spatial.nodes(world_rect(*p, 40.)) {
                let n = &data.nodes[i];
                if frontier.contains(&n.id) {
                    ring(i, 1.6, (0.725, 0.925, 0.729), 1.3);
                }
                if direct.contains(&n.id) && !ids.contains(&n.id) {
                    ring(i, 2.1, (0.32, 0.82, 0.94), 1.6);
                }
                if marks.contains(&n.id) {
                    ring(i, 2.8, (0.933, 0.765, 1.0), 1.8);
                }
            }
        })
    };
    {
        let zl = zoom_label.downgrade();
        let (data, index, art, ids, view, filter, picked) = (
            data.clone(),
            index.clone(),
            art.clone(),
            ids.clone(),
            view.clone(),
            filter.clone(),
            picked.clone(),
        );
        let (marked_only, marks_rc) = (marked_only.clone(), marks_rc.clone());
        let (spatial, palette, revision) = (spatial.clone(), palette.clone(), revision.clone());
        let sprites = RefCell::new(SpriteCache::default());
        let edges = RefCell::new(WorldTileCache::default());
        let overview = RefCell::new(OverviewCache::default());
        let all_bounds = bounds(&data, |_| true).unwrap_or(map_bounds);
        let (hub, hub_hover) = (hub.clone(), hub_hover.clone());
        let witch_portrait = (class == "Witch")
            .then(|| art.images.get("Witch").map(gtk::gdk::Texture::for_pixbuf))
            .flatten();

        let first_paint = Cell::new(true);
        let initialized = presentation.initialized.clone();
        area.set_draw_func(move |widget, target, w, h| {
            if w > 0 && h > 0 && first_paint.replace(false) {
                // The initial fit belongs to the build's presentation, not
                // each replacement canvas. A live route refresh retains it.
                if !initialized.replace(true) && std::env::var_os("PASSIVE_PERF").is_none() {
                    if inline {
                        let allocated = bounds(&data, |n| ids.borrow().contains(&n.id));
                        let camera = match (allocated, hub.as_ref()) {
                            (None, Some(hub)) => hub_camera(hub.width(), w, h, extent),
                            (Some(b), Some(hub)) => {
                                let r = hub.width() / 2. * passive_hub::RIM_RATIO;
                                fit(
                                    (b.0.min(-r), b.1.min(-r), b.2.max(r), b.3.max(r)),
                                    w,
                                    h,
                                    extent,
                                )
                            }
                            (None, None) => fit(map_bounds, w, h, extent),
                            (Some(b), None) => fit(b, w, h, extent),
                        };
                        view.set(camera);
                    } else {
                        let base = Projection::new(
                            View {
                                x: 0.,
                                y: 0.,
                                zoom: 1.,
                            },
                            w,
                            h,
                            extent,
                        )
                        .z;
                        let scale = (f64::from(w) / 5750.)
                            .min(f64::from(h) / 4250.)
                            .clamp(0.05, 0.46);
                        if let Some(hub) = &hub {
                            view.set(hub_camera(hub.width(), w, h, extent));
                        } else {
                            let mut camera = view.get();
                            if let Some(i) = class_root {
                                camera.x = data.nodes[i].x;
                                camera.y = data.nodes[i].y;
                            }
                            camera.zoom = scale / base;
                            view.set(camera);
                        }
                    }
                }
                // A snapshot must not invalidate allocation of a sibling
                // in the same frame. Update the HUD once GTK has painted,
                // including a restored camera on a newly mounted canvas.
                if !inline {
                    let zl = zl.clone();
                    let view = view.clone();
                    gtk::glib::idle_add_local_once(move || {
                        if let Some(zl) = zl.upgrade() {
                            let z =
                                ((w.min(h) as f64) / (2.15 * extent) * view.get().zoom).max(1e-8);
                            zl.set_text(&format!("{}%", (z * 1000.).round() as i64));
                        }
                    });
                }
            }
            perf_draw(|| {
                let mut palette = palette.borrow_mut();
                palette.update(revision.get(), &data, &ids.borrow(), class_root);
                let mut sprites = sprites.borrow_mut();
                let current = filter.get();
                let factor = widget.scale_factor().clamp(1, 4);
                let p = Projection::new(view.get(), w, h, extent);
                let viewport = gtk::graphene::Rect::new(0., 0., p.w as f32, p.h as f32);
                target.append_color(&gtk::gdk::RGBA::new(0.065, 0.10, 0.08, 1.0), &viewport);
                let visible_hub = (current == Filter::Whole && !marked_only.get())
                    .then_some(hub.as_ref())
                    .flatten();
                if let Some(hub) = visible_hub {
                    hub.background(target, p);
                }
                // Marked-only falls through to the inline raster path, which
                // honours the toggle directly; the shared OverviewCache does
                // not know about marks (its owner file stays untouched).
                let cached_edges = !marked_only.get()
                    && overview.borrow_mut().paint(
                        target,
                        p,
                        factor,
                        current,
                        revision.get(),
                        &data,
                        &palette,
                        &spatial,
                        all_bounds,
                        &art,
                        &index,
                    );
                if cached_edges {
                    if let (Some(i), Some(art)) = (class_root, witch_portrait.as_ref()) {
                        let n = &data.nodes[i];
                        let (x, y) = p.to_screen(n.x, n.y);
                        let r = node_radius(&n.kind, false, true, p.z);
                        if x + r >= 0. && y + r >= 0. && x - r <= p.w && y - r <= p.h {
                            let rect = gtk::graphene::Rect::new(
                                (x - r) as f32,
                                (y - r) as f32,
                                (r * 2.) as f32,
                                (r * 2.) as f32,
                            );
                            target.push_rounded_clip(&gtk::gsk::RoundedRect::from_rect(
                                rect, r as f32,
                            ));
                            target.append_texture(art, &rect);
                            target.pop();
                        }
                    }
                    if let Some(i) = picked.get()
                        && palette.visible(i, current)
                        && !(marked_only.get() && !marks_rc.borrow().contains(&data.nodes[i].id))
                    {
                        let n = &data.nodes[i];
                        let (x, y) = p.to_screen(n.x, n.y);
                        let r =
                            node_radius(&n.kind, index[i].generic_attribute, index[i].start, p.z);
                        let glow = target.append_cairo(&viewport);
                        glow.set_source_rgb(0.71, 0.93, 0.98);
                        glow.set_line_width(1.5);
                        glow.arc(x, y, r + 3.0, 0., TAU);
                        let _ = glow.stroke();
                    }
                    overlay_draw(target, &p, w as f64, h as f64);
                    route_draw(target, &p);
                    if let Some(hub) = visible_hub {
                        hub.foreground(target, p, hub_hover.get());
                        if let Some(slot) = hub_hover.get() {
                            hub.paint_tooltip(widget, target, p, slot);
                        }
                    }
                    return;
                }
                // One visible raster per frame. Passing every stroke/sprite
                // through a GTK Cairo recording makes GSK replay all of them.
                let Some((frame, canvas)) = scene_cache_frame(w, h, factor) else {
                    return;
                };
                let c = &canvas;
                let view_nodes = spatial.nodes(world_rect(p, 35.));
                let tiled = !marked_only.get()
                    && edges.borrow_mut().paint(
                        target,
                        p,
                        factor,
                        current,
                        revision.get(),
                        &data,
                        &palette,
                        &spatial,
                        &art,
                        &index,
                    );
                if !tiled {
                    let view_edges = spatial.edges(world_rect(p, 0.));
                    for active in [false, true] {
                        c.set_line_width(if active { 1.8 } else { 0.8 });
                        if active {
                            c.set_source_rgb(0.81, 0.62, 0.35);
                        } else {
                            c.set_source_rgb(0.26, 0.36, 0.29);
                        }
                        let mut paths = 0;
                        for &edge in &view_edges {
                            let (a, b) = data.edges[edge];
                            let (n, m) = (&data.nodes[a], &data.nodes[b]);
                            let marks = marks_rc.borrow();
                            let hidden = marked_only.get()
                                && (!marks.contains(&n.id) || !marks.contains(&m.id));
                            if n.kind == "mastery"
                                || m.kind == "mastery"
                                || hidden
                                || !palette.visible(a, current)
                                || !palette.visible(b, current)
                            {
                                continue;
                            }
                            if active != palette.edge_on[edge] {
                                continue;
                            }
                            spatial.path(c, edge, n, m, p.z, |x, y| p.to_screen(x, y));
                            paths += 1;
                            if paths % 24 == 0 {
                                let _ = c.stroke();
                            }
                        }
                        let _ = c.stroke();
                    }
                }
                let mut selected = if tiled {
                    picked
                        .get()
                        .filter(|&i| palette.visible(i, current))
                        .map(|i| {
                            let n = &data.nodes[i];
                            let d = &index[i];
                            let (x, y) = p.to_screen(n.x, n.y);
                            let r = node_radius(&n.kind, d.generic_attribute, d.start, p.z);
                            (x, y, r)
                        })
                } else {
                    None
                };
                for layer in if tiled { 2..3 } else { 0..3 } {
                    for &i in &view_nodes {
                        let n = &data.nodes[i];
                        let bits = &index[i];
                        let mastery = n.kind == "mastery";
                        let root = Some(i) == class_root || (bits.start && n.ascendancy.is_some());
                        if if layer == 0 {
                            !mastery
                        } else if layer == 1 {
                            mastery || bits.start
                        } else {
                            !root
                        } {
                            continue;
                        }
                        if !palette.visible(i, current)
                            || (marked_only.get() && !marks_rc.borrow().contains(&data.nodes[i].id))
                        {
                            continue;
                        }
                        let (x, y) = p.to_screen(n.x, n.y);
                        if x < -42. || y < -42. || x > p.w + 42. || y > p.h + 42. {
                            continue;
                        }
                        let on = palette.on[i] || Some(i) == class_root;
                        let r = node_radius(&n.kind, bits.generic_attribute, bits.start, p.z);
                        if mastery {
                            if let Some(icon) = bits.mastery {
                                let _ = sprites.paint_scaled(
                                    &art,
                                    c,
                                    "mastery",
                                    Some(icon),
                                    None,
                                    SpritePlacement {
                                        center: [x, y],
                                        diameter: r * 3.1,
                                        base: 40,
                                        factor,
                                    },
                                );
                            }
                        } else if layer == 2 {
                            if Some(i) == class_root
                                && let Some(texture) = &witch_portrait
                            {
                                // Use the class portrait as a round topmost start plaque.
                                let rect = gtk::graphene::Rect::new(
                                    (x - r) as f32,
                                    (y - r) as f32,
                                    (2. * r) as f32,
                                    (2. * r) as f32,
                                );
                                target.push_rounded_clip(&gtk::gsk::RoundedRect::from_rect(
                                    rect, r as f32,
                                ));
                                target.append_texture(texture, &rect);
                                target.pop();
                            } else {
                                let _ = sprites.paint_scaled(
                                    &art,
                                    c,
                                    "frame",
                                    bits.frame[on as usize],
                                    None,
                                    SpritePlacement {
                                        center: [x, y],
                                        diameter: r * 2.,
                                        base: 24,
                                        factor,
                                    },
                                );
                            }
                            c.arc(x, y, r, 0., TAU);
                            c.set_source_rgb(0.93, 0.80, 0.53);
                            c.set_line_width(1.3);
                            let _ = c.stroke();
                        } else {
                            let a = on as usize;
                            let small =
                                !matches!(n.kind.as_str(), "keystone" | "notable" | "socket");
                            let key = if on { "active" } else { "inactive" };
                            let diameter = r * if small { 1.85 } else { 2.1 };
                            let base = if small { 13 } else { 20 };
                            if !sprites.paint_scaled(
                                &art,
                                c,
                                key,
                                bits.icon[a],
                                bits.frame[a],
                                SpritePlacement {
                                    center: [x, y],
                                    diameter,
                                    base,
                                    factor,
                                },
                            ) {
                                let color = if on {
                                    0
                                } else if n.kind == "socket" {
                                    1
                                } else {
                                    3
                                };
                                dot_color(c, color);
                                c.arc(x, y, r, 0., TAU);
                                let _ = c.fill();
                            }
                            if on {
                                let radius = r * 1.52 + 0.8;
                                c.arc(x, y, radius, 0., TAU);
                                c.set_source_rgba(0.15, 0.095, 0.045, 0.88);
                                c.set_line_width(2.4);
                                let _ = c.stroke();
                                c.arc(x, y, radius, 0., TAU);
                                c.set_source_rgb(1., 0.82, 0.45);
                                c.set_line_width(if p.z < 0.046 { 0.95 } else { 1.4 });
                                let _ = c.stroke();
                            }
                        }
                        if picked.get() == Some(i) {
                            selected = Some((x, y, r));
                        }
                    }
                }
                if let Some((x, y, r)) = selected {
                    c.set_source_rgb(0.71, 0.93, 0.98);
                    c.set_line_width(1.5);
                    c.arc(x, y, r + 3.0, 0., TAU);
                    let _ = c.stroke();
                }
                drop(canvas);
                if let Some(texture) = frame_texture(frame) {
                    target.append_texture(
                        &texture,
                        &gtk::graphene::Rect::new(0., 0., w as f32, h as f32),
                    );
                }
                overlay_draw(target, &p, w as f64, h as f64);
                route_draw(target, &p);
                if let Some(hub) = visible_hub {
                    hub.foreground(target, p, hub_hover.get());
                    if let Some(slot) = hub_hover.get() {
                        hub.paint_tooltip(widget, target, p, slot);
                    }
                }
            });
        });
    }
    let mini_projection = move |w: i32, h: i32| {
        let (a, b, c, d) = map_bounds;
        Projection {
            x: (a + c) / 2.,
            y: (b + d) / 2.,
            w: w as f64,
            h: h as f64,
            z: (w as f64 / (c - a + 750.)).min(h as f64 / (d - b + 750.)),
        }
    };
    {
        let (data, view, filter, ids, area) = (
            data.clone(),
            view.clone(),
            filter.clone(),
            ids.clone(),
            area.downgrade(),
        );
        let (marked_only, marks_rc) = (marked_only.clone(), marks_rc.clone());
        let (revision, palette) = (revision.clone(), palette.clone());
        let mut backdrop: Option<MinimapBackdrop> = None;
        mini.set_draw_func(move |widget, c, w, h| {
            perf_draw(|| {
                let mini = mini_projection(w, h);
                let factor = widget.scale_factor().clamp(1, 4);
                let key = (
                    w,
                    h,
                    factor,
                    filter.get(),
                    revision.get(),
                    marked_only.get(),
                );
                if !backdrop.as_ref().is_some_and(|(k, _)| *k == key)
                    && let Ok(s) = gtk::cairo::ImageSurface::create(
                        gtk::cairo::Format::ARgb32,
                        w * factor,
                        h * factor,
                    )
                {
                    s.set_device_scale(factor as f64, factor as f64);
                    if let Ok(canvas) = gtk::cairo::Context::new(&s) {
                        let mut flags = palette.borrow_mut();
                        flags.update(revision.get(), &data, &ids.borrow(), class_root);
                        canvas.set_source_rgba(0.05, 0.09, 0.08, 0.95);
                        let _ = canvas.paint();
                        for (i, n) in data.nodes.iter().enumerate() {
                            if !flags.visible(i, key.3)
                                || (key.5 && !marks_rc.borrow().contains(&n.id))
                            {
                                continue;
                            }
                            let (x, y) = mini.to_screen(n.x, n.y);
                            if flags.on[i] {
                                canvas.set_source_rgb(0.90, 0.69, 0.38);
                            } else {
                                canvas.set_source_rgb(0.34, 0.51, 0.40);
                            }
                            canvas.rectangle(x, y, 1., 1.);
                            let _ = canvas.fill();
                        }
                        backdrop = Some((key, s));
                    }
                }
                if let Some((_, s)) = &backdrop
                    && c.set_source_surface(s, 0., 0.).is_ok()
                {
                    let _ = c.paint();
                }
                if let Some(a) = area.upgrade() {
                    let p = Projection::new(view.get(), a.width(), a.height(), extent);
                    let (a, b) = p.to_world(0., 0.);
                    let (d, e) = p.to_world(p.w, p.h);
                    let (x, y) = mini.to_screen(a, b);
                    let (xx, yy) = mini.to_screen(d, e);
                    c.set_source_rgb(0.70, 0.93, 0.97);
                    c.set_line_width(1.);
                    c.rectangle(x, y, xx - x, yy - y);
                    let _ = c.stroke();
                }
                c.set_source_rgb(0.43, 0.49, 0.36);
                c.rectangle(0.5, 0.5, w as f64 - 1., h as f64 - 1.);
                let _ = c.stroke();
            });
        });
    }
    #[cfg(test)]
    passive_perf_probe::install(&area, view.clone(), redraw.clone());
    let inspect: Rc<dyn Fn(usize, bool)> = {
        let (data, index, ids, art, picked, view, filter, mode, redraw) = (
            data.clone(),
            index.clone(),
            ids.clone(),
            art.clone(),
            picked.clone(),
            view.clone(),
            filter.clone(),
            mode.downgrade(),
            redraw.clone(),
        );
        let edit = edit
            .as_ref()
            .map(|(g, state, _)| (g.clone(), state.clone()));
        let action = spend.downgrade();
        let action_mark = mark_btn.downgrade();
        let action_routes = routes_btn.downgrade();
        let routes_panel = (
            routes_list.downgrade(),
            routes_scroll.downgrade(),
            routes_store.clone(),
            route_preview.clone(),
            route_apply.downgrade(),
        );
        let notice = route_message.downgrade();
        let attr_picker = attrs.downgrade();
        let attr_apply = attr.downgrade();
        let present_variants = variants.presenter();
        let persistent_selection = presentation.selected.clone();
        let effective = build["_effective_passive_views"].clone();
        let effective_error = build["_effective_passive_error"]
            .as_str()
            .map(str::to_owned);
        Rc::new(move |i, focus| {
            let ids = ids.borrow();
            let n = &data.nodes[i];
            let d = &index[i];
            if !visible(n, filter.get(), &ids)
                && let Some(m) = mode.upgrade()
            {
                m.set_selected(0);
            }
            let on = ids.contains(&n.id);
            picked.set(Some(i));
            persistent_selection.replace(Some(n.id.clone()));
            title.set_text(&n.name);
            let texture = art.picture(d, on);
            inspect_texture.replace(texture);
            paint_inspector(&portrait, inspect_texture.borrow().as_ref());
            let mut tags = vec![
                format!("#{} · {}", n.id, n.kind),
                if on {
                    "Allocated in this build".into()
                } else {
                    "Not allocated in this build".into()
                },
            ];
            if let Some(asc) = &n.ascendancy {
                tags.push(format!("Ascendancy ID: {asc}"));
            }
            if d.special_unlock {
                tags.push("Special unlock present in the official export".into());
            }
            if on && effective[&n.id].is_object() {
                let row = &effective[&n.id];
                let percent = row["effect_percent"].as_u64().unwrap_or(100);
                if !d.text.is_empty() {
                    tags.push(format!("Base passive:\n{}", d.text));
                }
                tags.push(format!("Effective passive · {percent}% effect"));
                for line in row["stats"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .filter_map(Value::as_str)
                {
                    tags.push(line.to_owned());
                }
                for jewel in row["jewel_effects"].as_array().into_iter().flatten() {
                    if let Some(source) = jewel["source"].as_str() {
                        tags.push(source.to_owned());
                    }
                    for line in jewel["stats"]
                        .as_array()
                        .into_iter()
                        .flatten()
                        .filter_map(Value::as_str)
                    {
                        tags.push(line.to_owned());
                    }
                }
            } else if on && let Some(error) = &effective_error {
                if !d.text.is_empty() {
                    tags.push(format!("Base passive:\n{}", d.text));
                }
                tags.push(format!("Effective passive projection unavailable: {error}"));
            } else if !d.text.is_empty() {
                tags.push(d.text.clone());
            }
            if on
                && let Some(id) = overview_variants.get(&n.id)
                && let Some(option) = d
                    .variants
                    .as_ref()
                    .and_then(|v| v.iter().find(|o| o.id == *id))
            {
                tags.push(format!("Selected effect #{id}\n{}", option.text));
            }
            stats.set_text(&tags.join("\n"));
            let (options, selected) = edit.as_ref().map_or((None, None), |(g, state)| {
                let options = d.variants.as_deref().filter(|o| {
                    g.ascendancy_effect_options(&n.id)
                        .is_some_and(|owned| passive_variant_view::matches(o, owned))
                });
                let selected = if options.is_some() && on {
                    g.selected_ascendancy_effects(&state.borrow())
                        .ok()
                        .and_then(|choices| choices.get(&n.id).copied())
                } else {
                    None
                };
                (options, selected)
            });
            present_variants(options, selected, on);
            if let Some(((g, state), b)) = edit.as_ref().zip(action.upgrade()) {
                if let (Some(p), Some(apply)) = (attr_picker.upgrade(), attr_apply.upgrade()) {
                    let possible = on && g.attribute_point_value(&n.id).is_some();
                    p.set_visible(possible);
                    apply.set_visible(possible);
                    if possible {
                        let current = state.borrow().attributes.get(&n.id).copied();
                        let ix = current
                            .and_then(|k| passives::Attribute::ALL.iter().position(|a| *a == k))
                            .map_or(0, |i| i + 1);
                        p.set_selected(ix as u32);
                        apply.set_label(&format!(
                            "Save +{} attribute choice",
                            g.attribute_point_value(&n.id).unwrap_or_default()
                        ));
                    }
                }
                let allowed = g.toggle(&state.borrow(), &n.id);
                b.set_label(if on {
                    "Refund passive"
                } else {
                    "Allocate passive"
                });
                b.set_sensitive(allowed.is_ok());
                if let Some(mb) = action_mark.upgrade() {
                    let marked = state.borrow().marks.contains(n.id.as_str());
                    mb.set_label(if marked {
                        "Unmark passive"
                    } else {
                        "Mark passive"
                    });
                    mb.set_sensitive(g.toggle_mark(&state.borrow(), &n.id).is_ok());
                }
                // HTML findRoutes: offered only when a real route exists from
                // the current allocation to an unallocated node.
                if let Some(rb) = action_routes.upgrade() {
                    rb.set_sensitive(
                        !on && g
                            .shortest_route(&state.borrow(), &n.id)
                            .is_ok_and(|r| r.is_some()),
                    );
                }
                // HTML navigate() drops the route draft whenever the
                // selection or the state changes — stale options must never
                // be applicable.
                {
                    let (list_ref, scroll_ref, store_ref, preview, apply) = &routes_panel;
                    preview.borrow_mut().clear();
                    store_ref.borrow_mut().clear();
                    if let Some(b) = apply.upgrade() {
                        b.set_visible(false);
                        b.set_sensitive(false);
                    }
                    if let (Some(l), Some(s)) = (list_ref.upgrade(), scroll_ref.upgrade()) {
                        crate::clear(&l);
                        s.set_visible(false);
                    }
                }
                if let Some(l) = notice.upgrade() {
                    l.set_text(allowed.err().map(|e| e.note()).unwrap_or(""));
                }
            }
            if focus {
                view.set(View {
                    x: n.x,
                    y: n.y,
                    zoom: 8.,
                });
            }
            redraw();
        })
    };
    let drag = gtk::GestureDrag::new();
    {
        let (view, area, redraw, moved) = (
            view.clone(),
            area.downgrade(),
            redraw.clone(),
            drag_moved.clone(),
        );
        let before = Rc::new(Cell::new(View::default()));
        let b = before.clone();
        let bv = view.clone();
        let mv = moved.clone();
        drag.connect_drag_begin(move |_, _, _| {
            b.set(bv.get());
            mv.set(false);
        });
        drag.connect_drag_update(move |_, dx, dy| {
            if dx.hypot(dy) <= 3. {
                return;
            }
            let Some(a) = area.upgrade() else {
                return;
            };
            moved.set(true);
            let p = Projection::new(before.get(), a.width(), a.height(), extent);
            view.set(View {
                x: p.x - dx / p.z,
                y: p.y - dy / p.z,
                zoom: before.get().zoom,
            });
            redraw();
        });
    }
    area.add_controller(drag);
    // Canvas-local shortcuts mirror the HTML map without consuming text
    // entry or assistive shortcuts on adjacent controls.
    {
        let keys = gtk::EventControllerKey::new();
        keys.connect_key_pressed({
            let (un, re) = (undo_cell.clone(), redo_cell.clone());
            let (view, area, query, redraw, hover) = (
                view.clone(),
                area.downgrade(),
                query.downgrade(),
                redraw.clone(),
                hub_hover.clone(),
            );
            move |_, key, _, mods| {
                use gtk::gdk::{Key, ModifierType as Mod};
                use gtk::glib::Propagation::{Proceed, Stop};
                let Some(a) = area.upgrade().filter(|a| a.has_focus()) else {
                    return Proceed;
                };
                if mods
                    .intersects(Mod::ALT_MASK | Mod::SUPER_MASK | Mod::META_MASK | Mod::HYPER_MASK)
                {
                    return Proceed;
                }
                if mods.contains(Mod::CONTROL_MASK) {
                    let shift = mods.contains(Mod::SHIFT_MASK);
                    let acted = match key {
                        Key::z | Key::Z if !shift => un.borrow().clone().map(|f| f()),
                        Key::z | Key::Z | Key::y | Key::Y => re.borrow().clone().map(|f| f()),
                        _ => None,
                    };
                    return if acted.is_some() { Stop } else { Proceed };
                }
                if key == Key::slash {
                    return if query.upgrade().is_some_and(|q| q.grab_focus()) {
                        Stop
                    } else {
                        Proceed
                    };
                }
                let (w, h) = (a.width(), a.height());
                if w <= 0 || h <= 0 {
                    return Proceed;
                }
                let current = view.get();
                let next = match key {
                    Key::plus | Key::equal | Key::KP_Add => {
                        centered_zoom(current, w, h, extent, 1.25)
                    }
                    Key::minus | Key::KP_Subtract => centered_zoom(current, w, h, extent, 0.8),
                    key => {
                        let amount = 66. / Projection::new(current, w, h, extent).z;
                        let (dx, dy) = match key {
                            Key::Left => (-amount, 0.),
                            Key::Right => (amount, 0.),
                            Key::Up => (0., -amount),
                            Key::Down => (0., amount),
                            _ => return Proceed,
                        };
                        View {
                            x: current.x + dx,
                            y: current.y + dy,
                            ..current
                        }
                    }
                };
                hover.set(None);
                a.set_cursor_from_name(None);
                view.set(next);
                redraw();
                Stop
            }
        });
        area.add_controller(keys);
    }
    let mark_cell: DeferredAction<dyn Fn(usize)> = Rc::new(RefCell::new(None));
    // Canvas click-to-allocate action (HTML: "Click an adjacent node to
    // allocate it"). Filled once the editing handles exist (below); without
    // a planned route the cell stays empty and plain clicks inspect only.
    let allocate_cell: DeferredAction<dyn Fn(usize) -> bool> = Rc::new(RefCell::new(None));
    let scroll = gtk::EventControllerScroll::new(gtk::EventControllerScrollFlags::VERTICAL);
    {
        let (view, area, redraw) = (view.clone(), area.downgrade(), redraw.clone());
        let hover = hub_hover.clone();
        scroll.connect_scroll(move |e, _, dy| {
            if inline
                && !e
                    .current_event_state()
                    .contains(gtk::gdk::ModifierType::CONTROL_MASK)
            {
                return gtk::glib::Propagation::Proceed;
            }
            let Some(a) = area.upgrade() else {
                return gtk::glib::Propagation::Proceed;
            };
            hover.set(None);
            a.set_cursor_from_name(None);
            let v = view.get();
            let anchor = e
                .current_event()
                .and_then(|ev| ev.position())
                .and_then(|(x, y)| {
                    let root = a.root()?.dynamic_cast::<gtk::Widget>().ok()?;
                    root.compute_point(&a, &gtk::graphene::Point::new(x as f32, y as f32))
                        .map(|p| (p.x() as f64, p.y() as f64))
                })
                .unwrap_or((a.width() as f64 / 2., a.height() as f64 / 2.));
            let (x, y) =
                Projection::new(v, a.width(), a.height(), extent).to_world(anchor.0, anchor.1);
            let base = Projection::new(
                View {
                    x: 0.,
                    y: 0.,
                    zoom: 1.,
                },
                a.width(),
                a.height(),
                extent,
            )
            .z;
            let z = (v.zoom * (-dy * 0.16).exp()).clamp(0.009 / base, 0.83 / base);
            let ratio = v.zoom / z;
            view.set(View {
                x: x - (x - v.x) * ratio,
                y: y - (y - v.y) * ratio,
                zoom: z,
            });
            redraw();
            gtk::glib::Propagation::Stop
        });
    }
    area.add_controller(scroll);
    if let Some(hub) = hub.clone() {
        let motion = gtk::EventControllerMotion::new();
        motion.connect_motion({
            let (hub, view, filter, marked, hover, area, redraw) = (
                hub.clone(),
                view.clone(),
                filter.clone(),
                marked_only.clone(),
                hub_hover.clone(),
                area.downgrade(),
                redraw.clone(),
            );
            move |_, x, y| {
                let Some(a) = area.upgrade() else {
                    return;
                };
                let p = Projection::new(view.get(), a.width(), a.height(), extent);
                let next = if filter.get() == Filter::Whole && !marked.get() {
                    hub.hit(p, x, y)
                } else {
                    None
                };
                if hover.replace(next) == next {
                    return;
                }
                a.set_cursor_from_name(next.map(|_| "pointer"));
                redraw();
            }
        });
        motion.connect_leave({
            let (hover, area, redraw) = (hub_hover.clone(), area.downgrade(), redraw.clone());
            move |_| {
                if hover.replace(None).is_some() {
                    if let Some(a) = area.upgrade() {
                        a.set_cursor_from_name(None);
                    }
                    redraw();
                }
            }
        });
        area.add_controller(motion);
        area.connect_map({
            let (hub, redraw) = (hub.clone(), redraw.clone());
            move |_| {
                hub.reload();
                redraw();
            }
        });
        {
            let tools = gtk::Box::new(gtk::Orientation::Horizontal, 4);
            let centre = gtk::Button::with_label("Center hub");
            centre.connect_clicked({
                let (view, area, filter, marked, mode, marked_toggle, redraw) = (
                    view.clone(),
                    area.downgrade(),
                    filter.clone(),
                    marked_only.clone(),
                    mode.downgrade(),
                    marked_toggle.downgrade(),
                    redraw.clone(),
                );
                let width = hub.width();
                move |_| {
                    let Some(a) = area.upgrade() else {
                        return;
                    };
                    let (w, h) = (a.width(), a.height());
                    if w <= 0 || h <= 0 {
                        return;
                    }
                    if let Some(m) = mode.upgrade() {
                        m.set_selected(0);
                    }
                    if let Some(b) = marked_toggle.upgrade() {
                        b.set_active(false);
                    }
                    filter.set(Filter::Whole);
                    marked.set(false);
                    view.set(hub_camera(width, w, h, extent));
                    redraw();
                }
            });
            tools.append(&centre);
            {
                let select = gtk::Button::with_label("Reward sockets");
                select.connect_clicked({
                    let (hub, redraw) = (hub.clone(), redraw.clone());
                    move |b| hub.inspect(b, None, redraw.clone())
                });
                tools.append(&select);
            }
            history_tools.append(&tools);
        }
    }
    let click = gtk::GestureClick::new();
    {
        let (data, ids, view, filter, area, inspect, moved) = (
            data.clone(),
            ids.clone(),
            view.clone(),
            filter.clone(),
            area.downgrade(),
            inspect.clone(),
            drag_moved.clone(),
        );
        let (mark_cell, allocate_cell) = (mark_cell.clone(), allocate_cell.clone());
        let (marked_only, marks_rc) = (marked_only.clone(), marks_rc.clone());
        let spatial = spatial.clone();
        let geometry = index.clone();
        let (hub, redraw) = (hub.clone(), redraw.clone());
        let hover = hub_hover.clone();
        click.connect_released(move |gesture, _, x, y| {
            if moved.replace(false) {
                return;
            }
            let Some(a) = area.upgrade() else {
                return;
            };
            a.grab_focus();
            let p = Projection::new(view.get(), a.width(), a.height(), extent);
            if filter.get() == Filter::Whole
                && !marked_only.get()
                && let Some(hub) = hub.as_ref()
                && let Some(slot) = hub.hit(p, x, y)
            {
                hover.set(None);
                redraw();
                hub.inspect(&a, Some(slot), redraw.clone());
                return;
            }
            let ids = ids.borrow();
            let (left, top) = p.to_world(x - 20., y - 20.);
            let (right, bottom) = p.to_world(x + 20., y + 20.);
            let closest = spatial
                .nodes((left, top, right, bottom))
                .into_iter()
                .filter(|i| {
                    visible(&data.nodes[*i], filter.get(), &ids)
                        && !(marked_only.get() && !marks_rc.borrow().contains(&data.nodes[*i].id))
                })
                .map(|i| {
                    let n = &data.nodes[i];
                    let (nx, ny) = p.to_screen(n.x, n.y);
                    (i, (nx - x).hypot(ny - y))
                })
                .filter(|(i, d)| {
                    *d < (node_radius(
                        &data.nodes[*i].kind,
                        geometry[*i].generic_attribute,
                        geometry[*i].start,
                        p.z,
                    ) + 3.)
                        .max(7.)
                })
                .min_by(|a, b| a.1.total_cmp(&b.1));
            // The chosen index is owned. Applying a route or mark writes the
            // same IDs, so release the hit-test borrow before any callbacks.
            drop(ids);
            if let Some((i, _)) = closest {
                // HTML canvas contract: shift-click marks a node without
                // spending points; a plain click allocates an adjacent,
                // affordable node directly and otherwise inspects. Refunds
                // stay inspector-only, so allocated nodes never refund here.
                let mark = mark_cell.borrow().clone();
                if gesture
                    .current_event_state()
                    .contains(gtk::gdk::ModifierType::SHIFT_MASK)
                    && let Some(mark) = mark
                {
                    mark(i);
                    return;
                }
                inspect(i, false);
                if let Some(alloc) = allocate_cell.borrow().clone() {
                    let _allocated = alloc(i);
                }
            }
        });
    }
    area.add_controller(click);
    let mini_click = gtk::GestureClick::new();
    {
        let (view, mini, redraw) = (view.clone(), mini.downgrade(), redraw.clone());
        mini_click.connect_released(move |_, _, x, y| {
            if let Some(m) = mini.upgrade() {
                let (x, y) = mini_projection(m.width(), m.height()).to_world(x, y);
                view.set(View {
                    x,
                    y,
                    zoom: view.get().zoom,
                });
                redraw();
            }
        });
    }
    mini.add_controller(mini_click);

    let result_ids = Rc::new(RefCell::new(Vec::<usize>::new()));
    {
        let (data, index, ids, status, results, stored) = (
            data.clone(),
            index.clone(),
            ids.clone(),
            result_status,
            results.downgrade(),
            result_ids.clone(),
        );
        query.connect_search_changed(move |q| {
            let needle = q.text().trim().trim_start_matches('#').to_lowercase();
            let Some(results) = results.upgrade() else {
                return;
            };
            crate::clear(&results);
            if needle.is_empty() {
                stored.borrow_mut().clear();
                status.set_text("");
                return;
            }
            let tokens: Vec<_> = needle.split_whitespace().collect();
            let mut found: Vec<_> = index
                .iter()
                .enumerate()
                .filter(|(_, d)| tokens.iter().all(|s| d.search.contains(s)))
                .map(|(i, _)| i)
                .collect();
            let ids = ids.borrow();
            found.sort_by_key(|i| {
                let n = &data.nodes[*i];
                (
                    !(n.id == needle || n.name.eq_ignore_ascii_case(&needle)),
                    !ids.contains(&n.id),
                    n.name.as_str(),
                    n.id.as_str(),
                )
            });
            status.set_text(&format!(
                "{} results{}",
                found.len(),
                if found.len() > 60 {
                    " · first 60 shown"
                } else {
                    ""
                }
            ));
            found.truncate(60);
            for &i in &found {
                let n = &data.nodes[i];
                results.append(&label(&format!("{} · #{}", n.name, n.id)));
            }
            stored.replace(found);
        });
    }
    {
        let (stored, inspect_row) = (result_ids.clone(), inspect.clone());
        results.connect_row_activated(move |_, r| {
            if let Some(&i) = stored.borrow().get(r.index() as usize) {
                inspect_row(i, true);
            }
        });
        let inspect = inspect.clone();
        query.connect_activate(move |_| {
            if let Some(&i) = result_ids.borrow().first() {
                inspect(i, true);
            }
        });
    }
    {
        let (filter, redraw) = (filter.clone(), redraw.clone());
        mode.connect_selected_notify(move |m| {
            filter.set(match m.selected() {
                1 => Filter::Main,
                2 => Filter::Allocated,
                _ => Filter::Whole,
            });
            redraw();
        });
    }
    {
        // HTML search row: the "Marked nodes" toggle filters the view to the
        // marked nodes; the counter next to it tracks the mark set.
        let (marked_only_t, redraw_t) = (marked_only.clone(), redraw.clone());
        marked_toggle.connect_toggled(move |t| {
            marked_only_t.set(t.is_active());
            redraw_t();
        });
    }
    {
        // HTML toolbar: Zoom in / Zoom out, centre-anchored with the same
        // clamp as the wheel handler (0.009–0.83 in normalized units).
        let (view_z, area_z, redraw_z) = (view.clone(), area.downgrade(), redraw.clone());
        let zoom_centered: Rc<dyn Fn(f64)> = Rc::new(move |mult: f64| {
            let Some(a) = area_z.upgrade() else {
                return;
            };
            view_z.set(centered_zoom(
                view_z.get(),
                a.width(),
                a.height(),
                extent,
                mult,
            ));
            redraw_z();
        });
        let (zin, zout) = (zoom_centered.clone(), zoom_centered);
        zoom_in.connect_clicked(move |_| zin(1.3));
        zoom_out.connect_clicked(move |_| zout(1.0 / 1.3));
    }
    {
        let (v, a, r) = (view.clone(), area.downgrade(), redraw.clone());
        reset.connect_clicked(move |_| {
            if let Some(a) = a.upgrade() {
                v.set(fit(map_bounds, a.width(), a.height(), extent));
                r();
            }
        });
    }
    {
        let (v, a, r) = (view.clone(), area.downgrade(), redraw.clone());
        let (data, ids) = (data.clone(), ids.clone());
        fit_plan.connect_clicked(move |_| {
            let plan = bounds(&data, |n| ids.borrow().contains(&n.id));
            if let (Some(a), Some(p)) = (a.upgrade(), plan) {
                v.set(fit(p, a.width(), a.height(), extent));
                r();
            }
        });
    }
    if let Some(((g, state, save), (budget, apply))) = edit.zip(editor_controls) {
        // Undo/redo history of the planned route, mirroring the HTML
        // commit()/undo stacks: every recorded change pushes a snapshot and a
        // fresh change after an undo drops the redo branch.
        let history: Rc<RefCell<(Vec<RouteState>, usize)>> =
            Rc::new(RefCell::new((vec![state.borrow().clone()], 0)));
        let refresh_history = {
            let (h, ub, rb) = (history.clone(), undo_btn.downgrade(), redo_btn.downgrade());
            Rc::new(move || {
                let h = h.borrow();
                if let Some(ub) = ub.upgrade() {
                    ub.set_sensitive(h.1 > 0);
                }
                if let Some(rb) = rb.upgrade() {
                    rb.set_sensitive(h.1 + 1 < h.0.len());
                }
            })
        };
        let apply_state: Rc<dyn Fn(Result<RouteState, passive_route::Error>, bool)> = {
            let (g, state, saved, ids, picked, redraw, fit_plan, inspect, report) = (
                g.clone(),
                state.clone(),
                save.clone(),
                ids.clone(),
                picked.clone(),
                redraw.clone(),
                fit_plan.downgrade(),
                inspect.clone(),
                route_message.downgrade(),
            );
            let revision = revision.clone();
            let history = history.clone();
            let points_panel = points_panel.clone();
            let input = budget.downgrade();
            let refresh_history = refresh_history.clone();
            let marks_sync = marks_rc.clone();
            let marked_count_sync = marked_count.downgrade();
            Rc::new(move |next, record| {
                let next = match next {
                    Ok(next) => next,
                    Err(e) => {
                        if let Some(report) = report.upgrade() {
                            report.set_text(e.note());
                        }
                        return;
                    }
                };
                if g.validate(&next).is_err() {
                    return;
                }
                if let Err(e) = saved(&next) {
                    if let Some(report) = report.upgrade() {
                        report.set_text(&format!("Not saved: {e}"));
                    }
                    return;
                }
                if record {
                    let mut h = history.borrow_mut();
                    let cut = h.1 + 1;
                    h.0.truncate(cut);
                    h.0.push(next.clone());
                    h.1 = h.0.len() - 1;
                }
                ids.replace(next.all_allocated());
                revision.set(revision.get().wrapping_add(1));
                let previous_cap = state.borrow().main_budget();
                let next_cap = next.main_budget();
                state.replace(next);
                if previous_cap != next_cap
                    && let Some(input) = input.upgrade()
                {
                    input.set_value(f64::from(next_cap.unwrap_or(0)));
                }
                let marks_now = state.borrow().marks.clone();
                marks_sync.replace(marks_now.clone());
                if let Some(mc) = marked_count_sync.upgrade() {
                    mc.set_text(&format!("{} marked", marks_now.len()));
                }
                refresh_history();
                if let Some(panel) = &points_panel {
                    panel.update(Points::from_route(&g, &state.borrow()));
                }
                if let Some(fit_plan) = fit_plan.upgrade() {
                    fit_plan.set_sensitive(!ids.borrow().is_empty());
                }
                if let Some(i) = picked.get() {
                    inspect(i, false);
                } else {
                    redraw();
                }
            })
        };
        let sync = {
            let apply_state = apply_state.clone();
            Rc::new(move |next: Result<RouteState, passive_route::Error>| apply_state(next, true))
        };
        {
            // Undo/redo actions for the buttons and the Ctrl+Z/Ctrl+Y keys.
            let (apply_state, history) = (apply_state.clone(), history.clone());
            let go: Rc<dyn Fn(bool)> = Rc::new(move |undo| {
                let target = {
                    let mut h = history.borrow_mut();
                    if undo {
                        if h.1 == 0 {
                            return;
                        }
                        h.1 -= 1;
                    } else {
                        if h.1 + 1 >= h.0.len() {
                            return;
                        }
                        h.1 += 1;
                    }
                    h.0[h.1].clone()
                };
                // record=false: the history index already points at this state.
                apply_state(Ok(target), false);
            });
            let undo_fn: Rc<dyn Fn()> = {
                let go = go.clone();
                Rc::new(move || go(true))
            };
            let redo_fn: Rc<dyn Fn()> = {
                let go = go.clone();
                Rc::new(move || go(false))
            };
            *undo_cell.borrow_mut() = Some(undo_fn.clone());
            *redo_cell.borrow_mut() = Some(redo_fn.clone());
            let (u2, r2) = (undo_fn.clone(), redo_fn.clone());
            undo_btn.connect_clicked(move |_| u2());
            redo_btn.connect_clicked(move |_| r2());
        }
        {
            // Reset this tree (HTML tree.js:1362): allocations, ascendancy
            // allocations and passive choices are cleared; marks and the
            // planning budget stay. Recorded like every other commit, so
            // Ctrl+Z restores the plan ("Current plan reset. Undo is
            // available." is the HTML notice).
            let (state, sync, notice) = (state.clone(), sync.clone(), route_message.downgrade());
            reset_btn.set_sensitive(true);
            reset_btn.connect_clicked(move |_| {
                let reset = {
                    let current = state.borrow();
                    RouteState {
                        budget: current.budget,
                        marks: current.marks.clone(),
                        ..RouteState::default()
                    }
                };
                sync(Ok(reset));
                if let Some(n) = notice.upgrade() {
                    n.set_text("Current plan reset. Undo is available.");
                }
            });
        }
        {
            // Export route (HTML 'Export current plan', tree.js:172): the same
            // strict JSON the store keeps, written through a native save dialog.
            let (state, notice) = (state.clone(), route_message.downgrade());
            export_btn.set_sensitive(true);
            export_btn.connect_clicked(move |b| {
                let doc = state.borrow().to_json();
                let Some(window) = b.root().and_downcast::<gtk::Window>() else {
                    return;
                };
                let filter = gtk::FileFilter::new();
                filter.set_name(Some("Passive route JSON (*.json)"));
                filter.add_suffix("json");
                let list = gtk::gio::ListStore::new::<gtk::FileFilter>();
                list.append(&filter);
                let dialog = gtk::FileDialog::builder()
                    .title("Export the current passive route")
                    .modal(true)
                    .filters(&list)
                    .build();
                dialog.set_default_filter(Some(&filter));
                let notice = notice.clone();
                dialog.save(
                    Some(&window),
                    None::<&gtk::gio::Cancellable>,
                    move |result| match result {
                        Ok(file) => {
                            let outcome = file
                                .path()
                                .ok_or_else(|| "Select a local .json file.".to_string())
                                .and_then(|path| {
                                    serde_json::to_vec_pretty(&doc)
                                        .map_err(|e| e.to_string())
                                        .and_then(|bytes| {
                                            std::fs::write(&path, bytes).map_err(|e| e.to_string())
                                        })
                                        .map(|_| path)
                                });
                            match outcome {
                                Ok(path) => {
                                    if let Some(n) = notice.upgrade() {
                                        n.set_text(&format!(
                                            "Route exported to {}.",
                                            path.display()
                                        ));
                                    }
                                }
                                Err(e) => {
                                    if let Some(n) = notice.upgrade() {
                                        n.set_text(&format!("Export failed: {e}"));
                                    }
                                }
                            }
                        }
                        Err(_) => {
                            if let Some(n) = notice.upgrade() {
                                n.set_text("Export cancelled.");
                            }
                        }
                    },
                );
            });
        }
        {
            // Import route (HTML importer, tree.js:1289): fail-closed parse and
            // graph validation run before the commit path, so a rejected file
            // never changes the plan and an accepted one is undoable like any
            // other edit. The HTML prunes unreachable nodes; the native
            // contract is stricter — reject instead of silently altering.
            let (g, sync, notice) = (g.clone(), sync.clone(), route_message.downgrade());
            import_btn.set_sensitive(true);
            import_btn.connect_clicked(move |b| {
                let Some(window) = b.root().and_downcast::<gtk::Window>() else {
                    return;
                };
                let filter = gtk::FileFilter::new();
                filter.set_name(Some("Passive route JSON (*.json)"));
                filter.add_suffix("json");
                let list = gtk::gio::ListStore::new::<gtk::FileFilter>();
                list.append(&filter);
                let dialog = gtk::FileDialog::builder()
                    .title("Import a passive route")
                    .modal(true)
                    .filters(&list)
                    .build();
                dialog.set_default_filter(Some(&filter));
                let (g, sync, notice) = (g.clone(), sync.clone(), notice.clone());
                dialog.open(
                    Some(&window),
                    None::<&gtk::gio::Cancellable>,
                    move |result| match result {
                        Ok(file) => {
                            let outcome = file
                                .path()
                                .ok_or_else(|| "Select a local .json file.".to_string())
                                .and_then(|path| std::fs::read(&path).map_err(|e| e.to_string()))
                                .and_then(|bytes| parse_route_import(&bytes));
                            match outcome {
                                Ok(imported) => {
                                    if let Err(e) = g.validate(&imported) {
                                        if let Some(n) = notice.upgrade() {
                                            n.set_text(&format!("Import rejected: {}", e.note()));
                                        }
                                        return;
                                    }
                                    sync(Ok(imported));
                                    if let Some(n) = notice.upgrade() {
                                        n.set_text("Route imported. Undo is available.");
                                    }
                                }
                                Err(e) => {
                                    if let Some(n) = notice.upgrade() {
                                        n.set_text(&format!("Import rejected: {e}"));
                                    }
                                }
                            }
                        }
                        Err(_) => {
                            if let Some(n) = notice.upgrade() {
                                n.set_text("Import cancelled.");
                            }
                        }
                    },
                );
            });
        }
        {
            let (state, g, sync) = (state.clone(), g.clone(), sync.clone());
            apply.connect_clicked(move |_| {
                budget.update();
                let next = g.set_budget(&state.borrow(), budget.value_as_int() as u16);
                sync(next);
            });
        }
        {
            let (g, state, sync, picked, data) = (
                g.clone(),
                state.clone(),
                sync.clone(),
                picked.clone(),
                data.clone(),
            );
            attr.connect_clicked(move |_| {
                if let Some(i) = picked.get() {
                    let choice = attrs
                        .selected()
                        .checked_sub(1)
                        .and_then(|i| passives::Attribute::ALL.get(i as usize).copied());
                    let next = g.set_attribute(&state.borrow(), &data.nodes[i].id, choice);
                    sync(next);
                }
            });
        }
        for (button, clear) in [(&variants.save, false), (&variants.clear, true)] {
            let (g, state, sync, picked, data, pending) = (
                g.clone(),
                state.clone(),
                sync.clone(),
                picked.clone(),
                data.clone(),
                variants.pending.clone(),
            );
            button.connect_clicked(move |button| {
                if !button.is_sensitive() || !button.is_visible() {
                    return;
                }
                let Some(i) = picked.get() else { return };
                let result = if clear {
                    g.set_ascendancy_effect(&state.borrow(), &data.nodes[i].id, None)
                } else {
                    let Some(effect) = pending.get() else { return };
                    g.set_ascendancy_effect(&state.borrow(), &data.nodes[i].id, Some(effect))
                };
                sync(result);
            });
        }
        let picked = picked.clone();
        let data = data.clone();
        // Clone the editing handles before the spend closure moves them.
        let (mark_g, mark_state, mark_sync, mark_data) =
            (g.clone(), state.clone(), sync.clone(), data.clone());
        let picked_for_mark = picked.clone();
        let picked_for_routes = picked.clone();
        // Clones for the Find Routes wiring below, taken before the
        // spend/mark closures move the originals.
        let (route_g, route_state, route_sync, route_data) =
            (g.clone(), state.clone(), sync.clone(), data.clone());
        // Canvas click-to-allocate shares the spend mechanism (HTML: "Click
        // an adjacent node to allocate it"): the frontier gate keeps
        // non-adjacent and already-allocated clicks inspection-only (quiet,
        // no error spam); refunds stay inspector-only, which keeps reporting
        // validation errors on the deliberate button path.
        let (alloc_g, alloc_state, alloc_sync, alloc_data) =
            (g.clone(), state.clone(), sync.clone(), data.clone());
        {
            let allocate: Rc<dyn Fn(usize) -> bool> = Rc::new(move |i| {
                let id = alloc_data.nodes[i].id.clone();
                let allowed = {
                    let st = alloc_state.borrow();
                    canvas_alloc_gate(&st, &alloc_g, &id)
                };
                if !allowed {
                    return false;
                }
                let result = alloc_g.toggle(&alloc_state.borrow(), &id);
                match result {
                    Ok(next) => {
                        alloc_sync(Ok(next));
                        true
                    }
                    Err(_) => false,
                }
            });
            *allocate_cell.borrow_mut() = Some(allocate);
        }
        spend.connect_clicked(move |_| {
            if let Some(i) = picked.get() {
                let next = g.toggle(&state.borrow(), &data.nodes[i].id);
                sync(next);
            }
        });
        // Mark action shared by the inspector button and shift-clicks on the
        // canvas. Marks cost no points and never touch the budget — the HTML
        // planner's mark() ("Marked <name>. No points changed.").
        {
            let notice = route_message.downgrade();
            let mark: Rc<dyn Fn(usize)> = Rc::new(move |i| {
                let id = mark_data.nodes[i].id.clone();
                let name = mark_data.nodes[i].name.clone();
                let marked = mark_state.borrow().marks.contains(id.as_str());
                // Bind before the match: the scrutinee's state borrow would
                // otherwise live across the arm, and mark_sync re-enters the
                // same RefCell via apply_state.
                let marked_result = mark_g.toggle_mark(&mark_state.borrow(), &id);
                match marked_result {
                    Ok(next) => {
                        mark_sync(Ok(next));
                        // After sync (which re-runs inspect) so the mark
                        // notice survives the refresh, like the HTML notice.
                        let msg = if marked {
                            format!("Unmarked {name}.")
                        } else {
                            format!("Marked {name}. No points changed.")
                        };
                        if let Some(l) = notice.upgrade() {
                            l.set_text(&msg);
                        }
                    }
                    Err(e) => {
                        if let Some(l) = notice.upgrade() {
                            l.set_text(e.note());
                        }
                    }
                }
            });
            *mark_cell.borrow_mut() = Some(mark.clone());
            let (picked2, cell) = (picked_for_mark, mark_cell.clone());
            mark_btn.connect_clicked(move |_| {
                if let (Some(i), Some(mark)) = (picked2.get(), cell.borrow().clone()) {
                    mark(i);
                }
            });
        }
        // Find Routes: compute the options for the picked node (HTML
        // findRoutes/routeOptions) and apply the chosen route as a whole
        // under budget validation (applyRoute).
        {
            let (g, state, data, notice) = (
                route_g.clone(),
                route_state.clone(),
                route_data.clone(),
                route_message.downgrade(),
            );
            let (list, scroll, store) = (
                routes_list.downgrade(),
                routes_scroll.downgrade(),
                routes_store.clone(),
            );
            let picked_routes = picked_for_routes.clone();
            let apply = route_apply.downgrade();
            routes_btn.connect_clicked(move |_| {
                let (Some(list), Some(scroll), Some(notice)) =
                    (list.upgrade(), scroll.upgrade(), notice.upgrade())
                else {
                    return;
                };
                let Some(i) = picked_routes.get() else {
                    return;
                };
                let id = data.nodes[i].id.clone();
                let name = data.nodes[i].name.clone();
                let options = g.route_options(&state.borrow(), &id, 5);
                match options {
                    Ok(options) if !options.is_empty() => {
                        let count = options.len();
                        store.borrow_mut().clear();
                        crate::clear(&list);
                        for (i, r) in options.iter().enumerate() {
                            let row = label(&format!("{}. {}", i + 1, route_label(&data, &g, r)));
                            row.set_margin_start(6);
                            row.set_margin_end(6);
                            row.set_margin_top(3);
                            row.set_margin_bottom(3);
                            row.set_ellipsize(gtk::pango::EllipsizeMode::End);
                            row.set_wrap(false);
                            row.set_tooltip_text(Some(&route_label(&data, &g, r)));
                            list.append(&row);
                        }
                        *store.borrow_mut() = options;
                        scroll.set_visible(true);
                        if let Some(b) = apply.upgrade() {
                            b.set_visible(true);
                        }
                        notice.set_text(&format!(
                            "{count} routes to {name}. Selection previews; Apply spends points."
                        ));
                        list.select_row(list.row_at_index(0).as_ref());
                    }
                    Ok(_) => {
                        store.borrow_mut().clear();
                        crate::clear(&list);
                        scroll.set_visible(false);
                        notice.set_text(
                            "No new route from this route start. Choose another allocated node as the start.",
                        );
                    }
                    Err(e) => notice.set_text(e.note()),
                }
            });
        }
        {
            // Derive geometry from the pinned graph, so even curved orbit
            // connections highlight the exact path that would be allocated.
            let nodes = route_data
                .nodes
                .iter()
                .enumerate()
                .map(|(i, n)| (n.id.clone(), i))
                .collect::<BTreeMap<_, _>>();
            let edge_ids = route_data
                .edges
                .iter()
                .enumerate()
                .map(|(e, &(i, j))| ((i.min(j), i.max(j)), e))
                .collect::<BTreeMap<_, _>>();
            let (data, view, area, preview, store, redraw, apply) = (
                route_data.clone(),
                view.clone(),
                area.downgrade(),
                route_preview.clone(),
                routes_store.clone(),
                redraw.clone(),
                route_apply.downgrade(),
            );
            let price = route_price.downgrade();
            let (g, state, scroll) = (
                route_g.clone(),
                route_state.clone(),
                routes_scroll.downgrade(),
            );
            let (mode, marked) = (mode.downgrade(), marked_toggle.downgrade());
            let selection = move |row: Option<&gtk::ListBoxRow>| {
                let route = row.and_then(|r| store.borrow().get(r.index() as usize).cloned());
                let Some(route) = route else {
                    preview.borrow_mut().clear();
                    if let Some(button) = apply.upgrade() {
                        button.set_sensitive(false);
                    }
                    redraw();
                    return;
                };
                let members: Vec<usize> = std::iter::once(&route.from)
                    .chain(route.nodes.iter())
                    .filter_map(|id| nodes.get(id).copied())
                    .collect();
                *preview.borrow_mut() = members
                    .windows(2)
                    .filter_map(|p| edge_ids.get(&(p[0].min(p[1]), p[0].max(p[1]))).copied())
                    .collect();
                if let Some(mode) = mode.upgrade() {
                    mode.set_selected(0);
                }
                if let Some(marked) = marked.upgrade() {
                    marked.set_active(false);
                }
                if let Some(a) = area.upgrade().filter(|a| a.width() > 0 && a.height() > 0) {
                    let rect = members.iter().map(|&i| &data.nodes[i]).fold(
                        (
                            f64::INFINITY,
                            f64::INFINITY,
                            f64::NEG_INFINITY,
                            f64::NEG_INFINITY,
                        ),
                        |(l, t, r, b), n| (l.min(n.x), t.min(n.y), r.max(n.x), b.max(n.y)),
                    );
                    if rect.0.is_finite() {
                        view.set(fit(rect, a.width(), a.height(), extent));
                    }
                }
                if let Some(button) = apply.upgrade() {
                    let valid = g.apply_route(&state.borrow(), &route);
                    button.set_sensitive(valid.is_ok());
                    if let Some(price) = price.upgrade() {
                        let cost = g.route_cost(&route);
                        let text = if let Err(err) = valid.as_ref() {
                            format!("{cost} pts · {}", err.note())
                        } else {
                            format!("{cost} pts · not spent")
                        };
                        price.set_text(&text);
                        price.set_tooltip_text(Some(&text));
                    }
                    button.set_tooltip_text(valid.err().map(|e| e.note()));
                }
                if let Some(scroll) = scroll.upgrade() {
                    scroll.set_visible(true);
                }
                redraw();
            };
            let selection = Rc::new(selection);
            let keyboard = selection.clone();
            routes_list.connect_row_selected(move |_, row| selection(row));
            routes_list.connect_row_activated(move |list, row| {
                if !row.is_selected() {
                    list.select_row(Some(row));
                } else {
                    keyboard(Some(row));
                }
            });
        }
        {
            let (g, state, sync, data, store, notice) = (
                route_g.clone(),
                route_state.clone(),
                route_sync.clone(),
                route_data.clone(),
                routes_store.clone(),
                route_message.downgrade(),
            );
            let (list, scroll, btn) = (
                routes_list.downgrade(),
                routes_scroll.downgrade(),
                routes_btn.downgrade(),
            );
            route_apply.connect_clicked(move |_| {
                let Some(row) = list.upgrade().and_then(|l| l.selected_row()) else {
                    return;
                };
                let Some(route) = store.borrow().get(row.index() as usize).cloned() else {
                    return;
                };
                let single = route.nodes.len() == 1;
                let last = route.nodes.last().cloned().unwrap_or_default();
                let last_name = data
                    .nodes
                    .iter()
                    .find(|n| n.id == last)
                    .map(|n| n.name.clone())
                    .unwrap_or(last);
                // Bind before the match: sync re-enters the same RefCell.
                let applied = g.apply_route(&state.borrow(), &route);
                match applied {
                    Ok(next) => {
                        sync(Ok(next.clone()));
                        if *state.borrow() != next {
                            return; // save error already shown; retain the route preview
                        }
                        if let Some(l) = list.upgrade() {
                            crate::clear(&l);
                        }
                        store.borrow_mut().clear();
                        if let Some(s) = scroll.upgrade() {
                            s.set_visible(false);
                        }
                        if let Some(b) = btn.upgrade() {
                            b.set_label("Find routes");
                        }
                        if let Some(l) = notice.upgrade() {
                            let message = if single {
                                format!("Allocated {last_name}.")
                            } else {
                                "Added the selected route. Previous allocations were kept."
                                    .to_string()
                            };
                            l.set_text(&message);
                        }
                    }
                    Err(e) => {
                        if let Some(l) = notice.upgrade() {
                            l.set_text(e.note());
                        }
                    }
                }
            });
        }
    }
    {
        let (class_root, view, data, inspect) =
            (class_root, view.clone(), data.clone(), inspect.clone());
        center.connect_clicked(move |_| {
            if let Some(i) = class_root {
                // HTML jumpTo parity: re-centre on the class start without the
                // search close-up. Keep the current zoom when it already shows
                // at least the whole wheel (zoom 1), otherwise fit.
                let v = view.get();
                view.set(View {
                    x: data.nodes[i].x,
                    y: data.nodes[i].y,
                    zoom: v.zoom.max(1.),
                });
                inspect(i, false);
            }
        });
    }
    // Re-resolve by physical node identity; index order is not a view contract.
    let selected = presentation.selected.borrow().clone();
    if let Some(i) = selected
        .as_deref()
        .and_then(|id| data.nodes.iter().position(|node| node.id == id))
    {
        inspect(i, false);
    }

    shell
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn route_import_parse_is_fail_closed() {
        let state = RouteState {
            budget: Some(3),
            allocated: BTreeSet::from(["44871".to_string()]),
            marks: BTreeSet::from(["44871".to_string()]),
            ..RouteState::default()
        };
        let bytes = serde_json::to_vec(&state.to_json()).unwrap();
        let back = parse_route_import(&bytes).unwrap();
        assert_eq!(back.budget, state.budget);
        assert_eq!(back.allocated, state.allocated);
        assert_eq!(back.marks, state.marks);
        assert_eq!(back.ascendancy, state.ascendancy);
        assert_eq!(back.attributes, state.attributes);
        // Size cap, broken JSON, unknown keys and schema violations all fail
        // closed before any state can reach the UI (HTML tree.js:1290).
        assert!(parse_route_import(&vec![b' '; IMPORT_ROUTE_MAX_BYTES + 1]).is_err());
        assert!(parse_route_import(b"{not json").is_err());
        let unknown_key = serde_json::to_vec(&serde_json::json!({
            "budget": 1, "allocated": [], "marks": [], "attributes": {}, "extra": true
        }))
        .unwrap();
        assert!(parse_route_import(&unknown_key).is_err());
        let over_budget = serde_json::to_vec(&serde_json::json!({
            "budget": 1, "allocated": ["1", "2"], "marks": [], "attributes": {}
        }))
        .unwrap();
        assert!(parse_route_import(&over_budget).is_err());
        let stray_attribute = serde_json::to_vec(&serde_json::json!({
            "budget": 1, "allocated": ["44871"], "marks": [], "attributes": {"99999": "Strength"}
        }))
        .unwrap();
        assert!(parse_route_import(&stray_attribute).is_err());
    }

    #[test]
    fn projection_and_build_filter() {
        let p = Projection::new(
            View {
                x: 200.,
                y: -300.,
                zoom: 3.,
            },
            1000,
            700,
            11000.,
        );
        let (x, y) = p.to_screen(8123., -3259.);
        let (a, b) = p.to_world(x, y);
        assert!((a - 8123.).abs() < 1e-9 && (b + 3259.).abs() < 1e-9);
        let set = parse_planned(&serde_json::json!({"tree":[{"id":"123"},"234",{"id":765}]}));
        assert_eq!(set, BTreeSet::from(["123".into(), "234".into()]));
        assert!(parse_planned(&serde_json::json!({"tree":[]})).is_empty());
        assert_eq!(start_id("Druid"), Some("61525"));
    }
    #[test]
    fn new_build_chain_is_editable_copy_chain_is_protected() {
        // Mirrors the "New build" dialog's save handler (build_home.rs):
        // main.rs derives tree editability as `persistent && !chosen.snapshot`,
        // so a created build must NOT be a snapshot or its Passive Tree page
        // would render read-only. "Copy Demon Magus" passes copy=true, which
        // pins the bundled plan as a protected snapshot on purpose.
        let db = builds::Store::memory().unwrap();
        let fresh = db
            .create("Editable check", "Witch", "Infernalist", false)
            .unwrap();
        assert!(!fresh.snapshot, "New build must open an editable tree");
        let dup = db.duplicate(&fresh, "Duplicate check").unwrap();
        assert!(
            !dup.snapshot,
            "duplicating an editable build stays editable"
        );
        let copied = db
            .create("Magus copy", "Witch", "Infernalist", true)
            .unwrap();
        assert!(
            copied.snapshot,
            "Copy Demon Magus stays a protected snapshot"
        );
    }
    #[test]
    fn inspector_crops_never_expand_beyond_device_pixels() {
        for (src, sizes) in [(34, [34, 22, 17]), (49, [49, 32, 24]), (1500, [63; 3])] {
            for (scale, want) in [1., 1.5, 2.].into_iter().zip(sizes) {
                let (w, h) = inspector_size(src, src, scale);
                assert_eq!((w, h), (want, want));
                assert!(f64::from(w.max(h)) * scale <= f64::from(src));
            }
        }
        assert_eq!(inspector_size(49, 32, 1.5), (32, 21));
    }
    #[test]
    fn canvas_alloc_gate_matches_html_frontier_contract() {
        // The canvas click-to-allocate contract (HTML: "Click an adjacent
        // node to allocate it"): only unallocated frontier nodes allocate on
        // a plain click; the start itself, allocated nodes (refund stays
        // inspector-only), non-adjacent nodes and exhausted budgets stay quiet.
        let db = catalog::default_release();
        let tree = catalog::tree(&db).expect("official tree loads");
        let graph = RouteGraph::new(&tree, "Witch").expect("Witch graph builds");
        let root = graph.root().to_owned();

        let state = RouteState {
            budget: Some(5),
            ..Default::default()
        };
        let frontier = graph.allocatable_frontier(&state);
        assert!(
            !frontier.is_empty(),
            "class start has allocatable neighbours"
        );
        let neighbour = frontier.iter().next().unwrap().clone();
        assert!(canvas_alloc_gate(&state, &graph, &neighbour));
        assert!(
            !frontier.contains(&root),
            "start is never click-allocatable"
        );
        assert!(!canvas_alloc_gate(&state, &graph, &root));

        // A legal first allocation opens the next step, but clicking the
        // now-owned node cannot refund it. The root is implicitly owned.
        let first = "4739";
        let second = "18845";
        assert!(canvas_alloc_gate(&state, &graph, first));
        assert!(!canvas_alloc_gate(&state, &graph, second));
        let owned = graph
            .toggle(&state, first)
            .expect("allocate the first Witch node");
        assert!(!canvas_alloc_gate(&owned, &graph, first));
        assert!(canvas_alloc_gate(&owned, &graph, second));

        // No budget or spent budget: nothing allocates from the canvas.
        assert!(
            graph
                .allocatable_frontier(&RouteState::default())
                .is_empty()
        );
        assert!(!canvas_alloc_gate(
            &RouteState::default(),
            &graph,
            &neighbour
        ));
        let spent = RouteState {
            budget: Some(0),
            ..Default::default()
        };
        assert!(graph.allocatable_frontier(&spent).is_empty());
        assert!(!canvas_alloc_gate(&spent, &graph, &neighbour));

        // A node outside the frontier (not adjacent to the owned boundary)
        // only inspects — the gate never errors on it.
        let distant = tree
            .nodes
            .iter()
            .find(|n| n.id != root && !frontier.contains(&n.id))
            .map(|n| n.id.clone())
            .expect("graph has nodes outside the frontier");
        assert!(!canvas_alloc_gate(&state, &graph, &distant));
    }
}

#[cfg(test)]
mod gtk_tests {
    use super::*;
    fn widgets(w: &gtk::Widget) -> Vec<gtk::Widget> {
        let mut out = vec![w.clone()];
        let mut child = w.first_child();
        while let Some(c) = child {
            out.extend(widgets(&c));
            child = c.next_sibling();
        }
        out
    }
    #[test]
    #[ignore = "requires an isolated native Wayland GTK display and pinned catalog"]
    fn native_scaled_radius_effects_show_in_both_passive_inspectors() {
        use serde_json::json;
        gtk::init().unwrap();
        let db = catalog::default_release();
        let store = Rc::new(builds::Store::memory().unwrap());
        let build = store
            .create("Scaled native jewel", "Witch", "Infernalist", false)
            .unwrap();
        let ctrl =
            crate::workspace_view::Controller::open(&build, &db, store.clone(), Rc::new(|_| {}))
                .unwrap();
        ctrl.edit(|w,_| {
            w.weapon_scope=Some(json!({"schema":1,"class":"Witch","sharedPool":15,"perSetCap":1,
                "shared":["44871","56216","9485","60685","1826","39037","57710","40783","15358","10320","14548","3443","55180","28544"],
                "set1":["63545"],"set2":["41905"]}));
            w.jewels=Some(json!({"schema":1,"catalog":catalog::DATASET,"socketed":{"28544":{
                "id":"Metadata/Items/Jewels/JewelRadiusInt","rarity":"Rare","mods":[
                    {"id":"JewelRadiusMinionDamage","roll":2},{"id":"JewelRadiusSmallNodeEffect","roll":20}
                ]}}}));
            Ok(())
        }).unwrap();
        for (number, set, id) in [
            (1, passives::weapon_sets::Set::I, "63545"),
            (2, passives::weapon_sets::Set::II, "3443"),
        ] {
            ctrl.edit(|w, _| {
                w.weapon_view = number;
                Ok(())
            })
            .unwrap();
            let state = ctrl.snapshot();
            let graph = ctrl.weapon_graph().unwrap();
            let route = passives::weapon_sets::WeaponRoutes::from_json(
                state.weapon_scope.as_ref().unwrap(),
                &graph,
            )
            .unwrap();
            let mut doc =
                crate::weapon_view::projection(&build.model(calc::planned()), &route, set);
            doc["_effective_passive_views"] = ctrl.effective_passive_views(&state).unwrap();
            for inline in [false, true] {
                let view = if inline {
                    overview_preview(&db, &doc, None)
                } else {
                    with_scoped_points(&db, &doc, &route, set, None, Default::default())
                };
                let window = gtk::Window::builder()
                    .child(&view)
                    .default_width(1230)
                    .default_height(800)
                    .build();
                crate::build_view::install_theme(&window);
                window.present();
                let search = widgets(view.upcast_ref())
                    .into_iter()
                    .find(|widget| widget.widget_name() == "passive-node-search")
                    .unwrap()
                    .downcast::<gtk::SearchEntry>()
                    .unwrap();
                search.set_text(id);
                search.emit_by_name::<()>("search-changed", &[]);
                search.emit_by_name::<()>("activate", &[]);
                for _ in 0..4 {
                    gtk::glib::MainContext::default().iteration(false);
                }
                assert!(
                    widgets(view.upcast_ref())
                        .into_iter()
                        .filter_map(|w| w.downcast::<gtk::Label>().ok())
                        .any(|l| {
                            let s = l.text();
                            s.contains("Effective passive · 120% effect")
                                && s.contains("Minions deal 12% increased Damage")
                                && s.contains("Minions deal 2% increased Damage")
                                && s.contains("Base passive:")
                        }),
                    "set {number} inline {inline}"
                );
                window.close();
            }
        }
    }

    #[test]
    #[ignore = "requires a local GTK display"]
    fn native_class_hub_portraits_and_fresh_overview_framing() {
        gtk::init().unwrap();
        let db = catalog::default_release();
        let windows = [
            ("Sorceress", "Disciple of Varashta", "varashta"),
            ("Witch", "Infernalist", "infernalist"),
            ("Warrior", "Titan", "titan"),
            ("Sorceress", "", "sorceress-no-ascendancy"),
        ];
        let store = Rc::new(builds::Store::memory().unwrap());
        for (class, ascendancy, id) in windows {
            let b = store.create(id, class, ascendancy, false).unwrap();
            let doc = b.model(calc::planned());
            assert!(parse_planned(&doc).is_empty());
            for inline in [false, true] {
                let saves = Rc::new(Cell::new(0));
                let view = if inline {
                    overview_preview(&db, &doc, None)
                } else {
                    with_hub(
                        &db,
                        &doc,
                        Some(PassiveEdit {
                            state: RouteState::default(),
                            save: {
                                let saves = saves.clone();
                                Rc::new(move |_| {
                                    saves.set(saves.get() + 1);
                                    Ok(())
                                })
                            },
                        }),
                        None,
                    )
                };
                let win = gtk::Window::builder()
                    .default_width(1230)
                    .default_height(800)
                    .build();
                if inline {
                    // The real Overview puts the document, including the
                    // natural-height tree preview, inside a scroll container.
                    let scroll = crate::scrolled(&view);
                    scroll.set_policy(gtk::PolicyType::Never, gtk::PolicyType::Automatic);
                    win.set_child(Some(&scroll));
                } else {
                    win.set_child(Some(&view));
                }
                crate::build_view::install_theme(&win);
                win.present();
                let all = widgets(view.upcast_ref());
                assert!(all.iter().any(|w| {
                    w.downcast_ref::<gtk::Button>()
                        .is_some_and(|b| b.label().as_deref() == Some("Center hub"))
                }));
                let area = all
                    .iter()
                    .find_map(|w| w.downcast_ref::<TreeCanvas>())
                    .unwrap();
                let pp = gtk::WidgetPaintable::new(Some(area));
                let context = gtk::glib::MainContext::default();
                let until = std::time::Instant::now() + std::time::Duration::from_secs(3);
                let node = loop {
                    while context.iteration(false) {}
                    let snap = gtk::Snapshot::new();
                    if area.width() > 0 && area.height() > 0 {
                        pp.snapshot(&snap, f64::from(area.width()), f64::from(area.height()));
                    }
                    if let Some(node) = snap.to_node() {
                        break node;
                    }
                    assert!(
                        std::time::Instant::now() < until,
                        "no painted graph for {id}"
                    );
                    std::thread::sleep(std::time::Duration::from_millis(12));
                };
                let image = win
                    .renderer()
                    .unwrap()
                    .render_texture(&node, None::<&gtk::graphene::Rect>);
                let (w, h) = (image.width() as usize, image.height() as usize);
                let mut pixels = vec![0_u8; w * h * 4];
                image.download(&mut pixels, w * 4);
                // A fresh build's initial position must show a sizeable,
                // colorful portrait in its center, not just ordinary nodes
                // over flat green. Do not click Center hub before capture.
                let side = w.min(h) / 6;
                let mut colours = std::collections::BTreeSet::new();
                for y in h / 2 - side..h / 2 + side {
                    for x in w / 2 - side..w / 2 + side {
                        let j = (y * w + x) * 4;
                        if pixels[j + 3] != 0 {
                            colours.insert([pixels[j], pixels[j + 1], pixels[j + 2]]);
                        }
                    }
                }
                assert!(
                    colours.len() > 1000,
                    "{id} inline={inline}, only {} center colours",
                    colours.len()
                );
                if let Ok(directory) = std::env::var("EXILE_CLASS_HUB_QA_CAPTURES") {
                    let pane = if inline { "overview" } else { "tree" };
                    image
                        .save_to_png(
                            std::path::Path::new(&directory).join(format!("{id}-{pane}.png")),
                        )
                        .unwrap();
                }
                assert_eq!(saves.get(), 0, "initial camera must not save a route");
                win.close();
            }
        }
    }

    /// Owner-reported defect pin (2026-12-21): a Witch / Infernalist build
    /// showed the generic base effect on #4739 instead of the declared Witch
    /// override. Drives the real passive-tree view and asserts the exact
    /// visible strings — search result row and inspector — so this regression
    /// class cannot recur silently.
    #[test]
    #[ignore = "requires a local GTK display"]
    fn native_passive_tree_resolves_witch_class_overrides_in_search_and_inspector() {
        gtk::init().unwrap();
        let db = catalog::default_release();
        let doc = serde_json::json!({
            "character_class": "Witch",
            "ascendancy": "Infernalist",
            "name": "QA",
            "tree": [{"id": "4739"}]
        });
        let view = page(&db, &doc);
        let win = gtk::Window::builder()
            .child(&view)
            .default_width(1230)
            .default_height(770)
            .build();
        crate::build_view::install_theme(&win);
        win.present();
        let all = widgets(view.upcast_ref());
        let search = all
            .iter()
            .find(|w| w.widget_name() == "passive-node-search")
            .unwrap()
            .downcast_ref::<gtk::SearchEntry>()
            .unwrap();
        search.set_text("4739");
        search.emit_by_name::<()>("search-changed", &[]);
        search.emit_by_name::<()>("activate", &[]);
        let context = gtk::glib::MainContext::default();
        for _ in 0..30 {
            context.iteration(false);
        }
        let joined = widgets(view.upcast_ref())
            .iter()
            .filter_map(|w| w.downcast_ref::<gtk::Label>())
            .map(|l| l.text().to_string())
            .collect::<Vec<_>>()
            .join("\n");
        assert!(
            joined.contains("Spell and Minion Damage"),
            "resolved Witch effect name missing from search result/inspector"
        );
        assert!(
            joined.contains("Minions deal 10% increased Damage"),
            "resolved minion damage line missing from inspector"
        );
        assert!(
            !joined.contains("Spell Damage · #4739"),
            "generic base effect still shown for #4739 on a Witch build"
        );
        win.close();
    }

    #[test]
    #[ignore = "requires a local GTK display"]
    fn native_inspector_art_respects_source_pixels() {
        gtk::init().unwrap();
        let db = catalog::default_release();
        // The page renders the class-resolved tree (Witch build document
        // below); the expected art must come from the same resolution or the
        // comparison would pin the pre-fix generic icons.
        let tree = catalog::tree_for(&db, "Witch", Some("")).unwrap();
        let art = PINNED_ART.with(Clone::clone);
        let index = tree
            .nodes
            .iter()
            .map(|n| detail(n, &art, "Witch", &serde_json::from_str(&n.raw).unwrap()))
            .collect::<Vec<_>>();
        let mut cases = vec![("4739", true), ("46972", false)];
        for kind in ["keystone", "mastery"] {
            let representative = tree
                .nodes
                .iter()
                .zip(&index)
                .find(|(n, d)| {
                    n.kind == kind && n.ascendancy.is_none() && art.picture(d, false).is_some()
                })
                .map(|(n, _)| n.id.as_str())
                .unwrap();
            cases.push((representative, false));
        }
        let doc = serde_json::json!({"character_class":"Witch","name":"QA","tree":[{"id":"4739"}]});
        let view = page(&db, &doc);
        let win = gtk::Window::builder()
            .child(&view)
            .default_width(1230)
            .default_height(770)
            .build();
        crate::build_view::install_theme(&win);
        win.present();
        let all = widgets(view.upcast_ref());
        let search = all
            .iter()
            .find(|w| w.widget_name() == "passive-node-search")
            .unwrap()
            .downcast_ref::<gtk::SearchEntry>()
            .unwrap();
        let picture = all
            .iter()
            .find(|w| w.widget_name() == "passive-inspector-art")
            .unwrap()
            .downcast_ref::<gtk::Picture>()
            .unwrap();
        for (id, on) in cases {
            search.set_text(id);
            search.emit_by_name::<()>("search-changed", &[]);
            search.emit_by_name::<()>("activate", &[]);
            let context = gtk::glib::MainContext::default();
            while context.iteration(false) {}
            let d = &index[tree.nodes.iter().position(|n| n.id == id).unwrap()];
            let original = art.picture(d, on).unwrap();
            let scale = inspector_scale(picture);
            let want = inspector_size(original.width(), original.height(), scale);
            if let Ok(scale_requested) = std::env::var("EXILE_EXPECT_INSPECTOR_SCALE") {
                assert!(
                    (scale - scale_requested.parse::<f64>().unwrap()).abs() < 0.01,
                    "actual GTK scale {scale}"
                );
            }
            eprintln!(
                "{id} · {} @ {scale}× · source {}×{} → {}×{} logical",
                if on { "allocated" } else { "unallocated" },
                original.width(),
                original.height(),
                want.0,
                want.1
            );
            let displayed = picture.paintable().expect(id);
            assert_eq!(
                (displayed.intrinsic_width(), displayed.intrinsic_height()),
                want,
                "{id} @ {scale}×"
            );
            assert!(scale * f64::from(want.0) <= f64::from(original.width()));
            assert!(scale * f64::from(want.1) <= f64::from(original.height()));
            if let Ok(directory) = std::env::var("EXILE_INSPECTOR_QA_CAPTURES") {
                // Capture the real paintable at physical size, with a GTK renderer;
                // do not resize a raster screenshot after the fact.
                let snap = gtk::Snapshot::new();
                displayed.snapshot(&snap, f64::from(want.0) * scale, f64::from(want.1) * scale);
                let node = snap.to_node().unwrap();
                win.renderer()
                    .unwrap()
                    .render_texture(&node, None::<&gtk::graphene::Rect>)
                    .save_to_png(std::path::Path::new(&directory).join(format!(
                        "{id}-{}-at-{scale}.png",
                        if on { "allocated" } else { "unallocated" }
                    )))
                    .unwrap();
            }
        }
        win.close();
    }

    #[test]
    #[ignore = "requires a local GTK display"]
    fn native_passive_widgets() {
        gtk::init().unwrap();
        let db = catalog::default_release();
        passive_scene_cache::assert_sprite_art(&catalog::tree(&db).unwrap());
        let v = serde_json::json!({"character_class":"Witch","name":"QA","tree":[{"id":"49363"}]});
        let view = page(&db, &v);
        let win = gtk::Window::builder()
            .child(&view)
            .default_width(1230)
            .default_height(770)
            .build();
        crate::build_view::install_theme(&win);
        win.present();
        let all = widgets(view.upcast_ref());
        let search = all
            .iter()
            .find(|w| w.widget_name() == "passive-node-search")
            .and_then(|w| w.clone().downcast::<gtk::SearchEntry>().ok())
            .unwrap();
        search.set_text("Skill effect duration");
        search.emit_by_name::<()>("search-changed", &[]);
        let list = all
            .iter()
            .find(|w| w.widget_name() == "passive-search-results")
            .unwrap()
            .downcast_ref::<gtk::ListBox>()
            .unwrap();
        assert!(list.first_child().is_some());
        search.set_text("49363");
        search.emit_by_name::<()>("search-changed", &[]);
        search.emit_by_name::<()>("activate", &[]);
        let picture = all
            .iter()
            .find_map(|w| w.clone().downcast::<gtk::Picture>().ok())
            .unwrap();
        assert!(
            picture.paintable().is_some(),
            "verified Wildsurge artwork crop"
        );
        assert!(all.iter().any(|w| {
            w.downcast_ref::<gtk::Label>()
                .is_some_and(|l| l.text().contains("Allocated in this build"))
        }));
        let drop = all
            .iter()
            .find_map(|w| w.clone().downcast::<gtk::DropDown>().ok())
            .unwrap();
        drop.set_selected(2);
        let b = all
            .iter()
            .find_map(|w| {
                w.clone()
                    .downcast::<gtk::Button>()
                    .ok()
                    .filter(|b| b.label().as_deref() == Some("Fit allocation"))
            })
            .unwrap();
        b.emit_clicked();
        for _ in 0..15 {
            gtk::glib::MainContext::default().iteration(false);
        }
        assert_eq!(all.iter().filter(|w| w.is::<gtk::DrawingArea>()).count(), 1);
        assert!(all.iter().any(|w| w.is::<TreeCanvas>()));
        assert!(drop.selected() == 2);
        let blank = page(
            &db,
            &serde_json::json!({"character_class":"Warrior","name":"Blank","tree":[]}),
        );
        let empty = widgets(blank.upcast_ref());
        assert!(
            empty
                .iter()
                .any(|w| w.downcast_ref::<gtk::Label>().is_some_and(|l| l
                    .text()
                    .contains("No allocated nodes in this build · Warrior")))
        );
        assert!(
            empty
                .iter()
                .find_map(|w| w
                    .clone()
                    .downcast::<gtk::Button>()
                    .ok()
                    .filter(|b| b.label().as_deref() == Some("Class start")))
                .unwrap()
                .is_sensitive()
        );
        let saved = Rc::new(RefCell::new(Vec::<RouteState>::new()));
        let deny = Rc::new(Cell::new(false));
        let capture = saved.clone();
        let failures = deny.clone();
        let editable = page_editable(
            &db,
            &serde_json::json!({"character_class":"Witch","name":"Native QA","tree":[]}),
            Some(PassiveEdit {
                state: RouteState::default(),
                save: Rc::new(move |state| {
                    if failures.get() {
                        return Err("QA storage failure".into());
                    }
                    capture.borrow_mut().push(state.clone());
                    Ok(())
                }),
            }),
        );
        let view_widgets = widgets(editable.upcast_ref());
        let search = view_widgets
            .iter()
            .find(|w| w.widget_name() == "passive-node-search")
            .and_then(|w| w.clone().downcast::<gtk::SearchEntry>().ok())
            .unwrap();
        let spin = view_widgets
            .iter()
            .find_map(|w| w.clone().downcast::<gtk::SpinButton>().ok())
            .unwrap();
        let button = |text| {
            view_widgets
                .iter()
                .find_map(|w| {
                    w.clone()
                        .downcast::<gtk::Button>()
                        .ok()
                        .filter(|b| b.label().as_deref() == Some(text))
                })
                .unwrap()
        };
        let pick = |id| {
            search.set_text(id);
            search.emit_by_name::<()>("search-changed", &[]);
            search.emit_by_name::<()>("activate", &[]);
        };
        pick("44871");
        let commit = button("Allocate passive");
        assert!(!commit.is_sensitive());
        spin.set_value(2.);
        button("Set cap").emit_clicked();
        assert_eq!(saved.borrow().len(), 1);
        assert!(commit.is_sensitive());
        deny.set(true);
        commit.emit_clicked();
        assert_eq!(saved.borrow().len(), 1);
        assert_eq!(commit.label().as_deref(), Some("Allocate passive"));
        assert!(view_widgets.iter().any(|w| {
            w.downcast_ref::<gtk::Label>()
                .is_some_and(|l| l.text().contains("Not saved: QA storage failure"))
        }));
        deny.set(false);
        commit.emit_clicked();
        assert!(saved.borrow().last().unwrap().allocated.contains("44871"));
        assert_eq!(commit.label().as_deref(), Some("Refund passive"));
        pick("56216");
        assert!(commit.is_sensitive());
        commit.emit_clicked();
        pick("44871");
        assert_eq!(commit.label().as_deref(), Some("Refund passive"));
        assert!(!commit.is_sensitive());
        let imported = page(&db, &v);
        assert!(
            !widgets(imported.upcast_ref())
                .iter()
                .any(|w| w.is::<gtk::SpinButton>())
        );
        win.close();
    }

    #[test]
    #[ignore = "requires the isolated KWin Wayland input fixture"]
    fn native_passive_canvas_keyboard_pan_zoom_and_search_leave_build_unchanged() {
        gtk::init().unwrap();
        let db = catalog::default_release();
        let build = builds::Store::memory().unwrap();
        let row = build
            .create("Canvas input QA", "Witch", "Infernalist", false)
            .unwrap();
        let record = row.model(calc::planned());
        let before = build.export_backup(row.id).unwrap();
        let store = Rc::new(build);
        let saves = Rc::new(Cell::new(0));
        let page = page_editable(
            &db,
            &record,
            Some(PassiveEdit {
                state: RouteState::default(),
                save: {
                    let saves = saves.clone();
                    Rc::new(move |_| {
                        saves.set(saves.get() + 1);
                        Ok(())
                    })
                },
            }),
        );
        let win = gtk::Window::builder()
            .child(&page)
            .default_width(1230)
            .default_height(770)
            .build();
        crate::build_view::install_theme(&win);
        win.fullscreen();
        win.present();
        let all = widgets(page.upcast_ref());
        let canvas = all
            .iter()
            .find_map(|widget| widget.downcast_ref::<TreeCanvas>())
            .unwrap();
        let search = all
            .iter()
            .find(|widget| widget.widget_name() == "passive-node-search")
            .and_then(|w| w.downcast_ref::<gtk::SearchEntry>())
            .unwrap();
        let zoom = all
            .iter()
            .find(|widget| widget.widget_name() == "passive-tree-zoom")
            .and_then(|w| w.downcast_ref::<gtk::Label>())
            .unwrap();
        let injector =
            std::env::var_os("EXILE_CANVAS_QA_INPUT").expect("private native input fixture");
        let ctx = gtk::glib::MainContext::default();
        let until = |step: &str, check: &dyn Fn() -> bool| {
            let deadline = std::time::Instant::now() + std::time::Duration::from_secs(8);
            loop {
                while ctx.iteration(false) {}
                if check() {
                    break;
                }
                assert!(
                    std::time::Instant::now() < deadline,
                    "timed out waiting for real Wayland canvas input: {step}"
                );
                std::thread::sleep(std::time::Duration::from_millis(12));
            }
        };
        until("active fullscreen viewport", &|| {
            canvas.is_mapped() && win.is_fullscreen() && win.is_active() && canvas.width() > 0
        });
        let send = |args: &[&str]| {
            // The helper creates the compositor pointer dynamically. GTK
            // must drain its seat notification before the pointer clicks.
            let mut child = std::process::Command::new(&injector)
                .args(args)
                .spawn()
                .unwrap();
            let deadline = std::time::Instant::now() + std::time::Duration::from_secs(8);
            loop {
                while ctx.iteration(false) {}
                if let Some(status) = child.try_wait().unwrap() {
                    assert!(status.success(), "native input helper failed: {args:?}");
                    break;
                }
                if std::time::Instant::now() >= deadline {
                    let _ = child.kill();
                    let _ = child.wait();
                    panic!("native input helper timed out: {args:?}");
                }
                std::thread::sleep(std::time::Duration::from_millis(6));
            }
        };
        let key = |number| send(&["key", number]);
        let pixels = || {
            use gtk::subclass::prelude::{ObjectSubclassIsExt, WidgetImpl};
            let snapshot = gtk::Snapshot::new();
            canvas.imp().snapshot(&snapshot);
            win.renderer()
                .unwrap()
                .render_texture(snapshot.to_node().unwrap(), None)
                .save_to_png_bytes()
        };
        assert!(search.grab_focus());
        assert!(!canvas.has_focus());
        let original_zoom = zoom.text();
        let bounds = canvas.compute_bounds(&win).unwrap();
        send(&[
            "click",
            &(bounds.x() + 4.).to_string(),
            &(bounds.y() + 4.).to_string(),
        ]);
        until("pointer focuses canvas", &|| canvas.has_focus());
        let original = pixels();
        // Linux input keycodes: Right then Down must move the rendered scene
        // without changing zoom; KP_Add/KP_Subtract rescale then restore.
        key("106");
        until("Right pans the rendered scene", &|| pixels() != original);
        let right = pixels();
        key("108");
        until("Down pans the rendered scene", &|| pixels() != right);
        assert_eq!(zoom.text(), original_zoom);
        key("78");
        until("keypad zoom in", &|| zoom.text() != original_zoom);
        let larger = zoom.text().trim_end_matches('%').parse::<u32>().unwrap();
        assert!(larger > original_zoom.trim_end_matches('%').parse::<u32>().unwrap());
        key("74");
        until("keypad zoom out", &|| zoom.text() == original_zoom);
        key("53");
        until("slash focuses search", &|| !canvas.has_focus());
        // A printable character now goes to the passive search, not the map.
        key("4");
        until("search receives 3", &|| search.text() == "3");
        let after_search = zoom.text();
        key("13");
        until("search receives equals", &|| search.text() == "3=");
        assert_eq!(zoom.text(), after_search);
        assert_eq!(saves.get(), 0);
        assert!(store.load_campaign(row.id).unwrap().is_none());
        assert_eq!(store.export_backup(row.id).unwrap(), before);
        win.close();
    }

    #[test]
    #[ignore = "requires a local GTK display"]
    fn native_passive_undo_routes_and_marks_wiring() {
        gtk::init().unwrap();
        let db = catalog::default_release();
        let saved = Rc::new(RefCell::new(Vec::<RouteState>::new()));
        let capture = saved.clone();
        let editable = page_editable(
            &db,
            &serde_json::json!({"character_class":"Witch","name":"QA Routes","tree":[]}),
            Some(PassiveEdit {
                state: RouteState::default(),
                save: Rc::new(move |state| {
                    capture.borrow_mut().push(state.clone());
                    Ok(())
                }),
            }),
        );
        let win = gtk::Window::builder()
            .child(&editable)
            .default_width(1230)
            .default_height(770)
            .build();
        crate::build_view::install_theme(&win);
        win.present();
        let all = widgets(editable.upcast_ref());
        let button = |text: &str| {
            all.iter()
                .find_map(|w| {
                    w.clone()
                        .downcast::<gtk::Button>()
                        .ok()
                        .filter(|b| b.label().as_deref() == Some(text))
                })
                .unwrap_or_else(|| panic!("missing button {text}"))
        };
        let search = all
            .iter()
            .find(|w| w.widget_name() == "passive-node-search")
            .and_then(|w| w.clone().downcast::<gtk::SearchEntry>().ok())
            .unwrap();
        let spin = all
            .iter()
            .find_map(|w| w.clone().downcast::<gtk::SpinButton>().ok())
            .unwrap();
        let pick = |id: &str| {
            search.set_text(id);
            search.emit_by_name::<()>("search-changed", &[]);
            search.emit_by_name::<()>("activate", &[]);
        };
        // The route-editing controls exist but stay inert until there is
        // something to undo/redo or a route to compute.
        let undo = button("Undo");
        let redo = button("Redo");
        let routes = button("Find routes");
        assert!(!undo.is_sensitive());
        assert!(!redo.is_sensitive());
        assert!(!routes.is_sensitive());
        spin.set_value(3.);
        button("Set cap").emit_clicked();
        // Budget changes are recorded like any other commit (HTML parity).
        assert!(undo.is_sensitive());
        pick("44871");
        assert!(
            routes.is_sensitive(),
            "a route from the start to 44871 exists"
        );
        button("Allocate passive").emit_clicked();
        assert!(saved.borrow().last().unwrap().allocated.contains("44871"));
        assert!(undo.is_sensitive() && !redo.is_sensitive());
        undo.emit_clicked();
        assert!(!saved.borrow().last().unwrap().allocated.contains("44871"));
        assert!(redo.is_sensitive());
        redo.emit_clicked();
        assert!(saved.borrow().last().unwrap().allocated.contains("44871"));
        // Find Routes computes the options for the picked node and applies the
        // selected one as a whole route under budget validation (the HTML
        // findRoutes/applyRoute contract).
        pick("56216");
        assert!(routes.is_sensitive());
        let map = all
            .iter()
            .find_map(|w| w.clone().downcast::<TreeCanvas>().ok())
            .unwrap();
        let flush = || {
            for _ in 0..5 {
                std::thread::sleep(std::time::Duration::from_millis(18));
                while gtk::glib::MainContext::default().iteration(false) {}
            }
        };
        flush();
        let canvas_before = (map.width(), map.height());
        assert!(canvas_before.0 > 0);
        routes.emit_clicked();
        flush();
        assert_eq!(
            (map.width(), map.height()),
            canvas_before,
            "opening routes keeps the map anchored"
        );
        let route_list = all
            .iter()
            .find_map(|w| {
                let list = w.clone().downcast::<gtk::ListBox>().ok()?;
                let mut row = list.first_child();
                while let Some(r) = row {
                    let has_pts = widgets(&r).iter().any(|x| {
                        x.downcast_ref::<gtk::Label>()
                            .is_some_and(|l| l.text().contains(" pts · "))
                    });
                    if has_pts {
                        return Some(list);
                    }
                    row = r.next_sibling();
                }
                None
            })
            .expect("a route-options list with point costs");
        assert!(
            all.iter().any(|w| w
                .downcast_ref::<gtk::Label>()
                .is_some_and(|l| l.text().contains("Selection previews"))),
            "the notice names the goal and the option count"
        );
        let first = route_list.first_child().unwrap();
        let row_obj: gtk::glib::Object = first.upcast();
        let before_preview = saved.borrow().len();
        route_list.emit_by_name::<()>("row-activated", &[&row_obj]);
        assert_eq!(saved.borrow().len(), before_preview, "preview never writes");
        button("Apply selected route").emit_clicked();
        for _ in 0..8 {
            gtk::glib::MainContext::default().iteration(false);
        }
        let last = saved.borrow().last().cloned().unwrap();
        assert!(last.allocated.contains("56216"), "the route applied whole");
        assert!(last.allocated.len() <= 3);
        assert!(undo.is_sensitive());
        // Marked-nodes filter + counter (HTML search row), then the new
        // centre-anchored Zoom in/out toolbar buttons.
        let mark = button("Mark passive");
        mark.emit_clicked();
        assert!(saved.borrow().last().unwrap().marks.contains("56216"));
        assert!(
            all.iter().any(|w| w
                .downcast_ref::<gtk::Label>()
                .is_some_and(|l| l.text() == "1 marked")),
            "the counter tracks the mark set"
        );
        let marked_toggle = all
            .iter()
            .find_map(|w| w.clone().downcast::<gtk::CheckButton>().ok())
            .expect("Marked nodes toggle");
        assert!(
            marked_toggle.is_sensitive(),
            "marks exist on editable drafts"
        );
        marked_toggle.set_active(true);
        for _ in 0..4 {
            gtk::glib::MainContext::default().iteration(false);
        }
        assert!(marked_toggle.is_active());
        marked_toggle.set_active(false);
        button("Zoom in").emit_clicked();
        button("Zoom out").emit_clicked();
        win.close();
    }

    #[test]
    #[ignore = "requires an isolated native Wayland GTK display and pinned catalog"]
    fn native_ascendancy_choice_edit_reopen_overview_and_refund() {
        gtk::init().unwrap();
        let db = catalog::default_release();
        let graph =
            RouteGraph::with_ascendancy(&catalog::tree(&db).unwrap(), "Ranger", "Ranger3").unwrap();
        let temp = std::env::temp_dir().join(format!(
            "exile-native-ascendancy-choice-{}",
            std::process::id()
        ));
        std::fs::create_dir(&temp).unwrap();
        let file = temp.join("builds.sqlite");
        let store = Rc::new(builds::Store::open(&file).unwrap());
        let build = store
            .create("Native choice QA", "Ranger", "Pathfinder", false)
            .unwrap();
        let other = store
            .create("Native choice QA", "Ranger", "Pathfinder", false)
            .unwrap();
        let entry = graph.toggle(&RouteState::default(), "49503").unwrap();
        assert_eq!(
            store
                .save_route_at(build.id, 0, &entry.to_json(), &db)
                .unwrap(),
            1
        );
        assert_eq!(
            store
                .save_route_at(other.id, 0, &entry.to_json(), &db)
                .unwrap(),
            1
        );
        store.select(other.id).unwrap();

        let open = |store: Rc<builds::Store>, inline: bool| {
            let mut model = build.model(calc::planned());
            store.overlay_passives(&build, &db, &mut model).unwrap();
            let view = if inline {
                overview_preview(
                    &db,
                    &model,
                    Some(HubAccess {
                        store: store.clone(),
                        build: build.clone(),
                        changed: Rc::new(|_| {}),
                    }),
                )
            } else {
                let (rev, state) = store.passive_plan(&build, &db, &model).unwrap();
                let revision = Cell::new(rev);
                let (db, id) = (db.clone(), build.id);
                page_editable(
                    &db.clone(),
                    &model,
                    Some(PassiveEdit {
                        state,
                        save: Rc::new(move |state| {
                            let rev = store
                                .save_route_at(id, revision.get(), &state.to_json(), &db)
                                .map_err(|e| e.to_string())?;
                            revision.set(rev);
                            Ok(())
                        }),
                    }),
                )
            };
            let window = gtk::Window::builder()
                .child(&view)
                .default_width(1230)
                .default_height(800)
                .build();
            crate::build_view::install_theme(&window);
            window.present();
            (view, window)
        };
        let widget = |view: &gtk::Box, name: &str| {
            widgets(view.upcast_ref())
                .into_iter()
                .find(|w| w.widget_name() == name)
                .unwrap_or_else(|| panic!("missing {name}"))
        };
        let pick = |view: &gtk::Box, id: &str| {
            let search = widget(view, "passive-node-search")
                .downcast::<gtk::SearchEntry>()
                .unwrap();
            search.set_text(id);
            search.emit_by_name::<()>("search-changed", &[]);
            search.emit_by_name::<()>("activate", &[]);
        };
        let button = |view: &gtk::Box, text: &str| {
            widgets(view.upcast_ref())
                .into_iter()
                .find_map(|w| {
                    w.downcast::<gtk::Button>()
                        .ok()
                        .filter(|b| b.label().as_deref() == Some(text))
                })
                .unwrap_or_else(|| panic!("missing {text}"))
        };
        let current = |store: &builds::Store| {
            let (r, v) = store.load_route(build.id).unwrap().unwrap();
            (r, RouteState::from_json(&v).unwrap())
        };
        let radio = |view: &gtk::Box, id: u32| {
            widget(view, &format!("passive-variant-effect-{id}"))
                .downcast::<gtk::CheckButton>()
                .unwrap()
        };
        let (view, window) = open(store.clone(), false);
        pick(&view, "57141");
        assert!(widget(&view, "passive-variant-panel").is_visible());
        assert!(!button(&view, "Save choice").is_visible());
        let preview = widget(&view, "passive-variant-effect-38004")
            .downcast::<gtk::Label>()
            .unwrap();
        assert!(
            preview
                .text()
                .contains("Grants Skill: Explosive Concoction")
        );
        assert!(!preview.text().contains("<underline>"));
        assert_eq!(current(&store).0, 1, "inspection does not save");
        button(&view, "Allocate passive").emit_clicked();
        let (rev, no_choice) = current(&store);
        assert_eq!(rev, 2);
        assert_eq!(graph.ascendancy_spent(&no_choice), 2);
        assert!(
            graph
                .selected_ascendancy_effects(&no_choice)
                .unwrap()
                .is_empty()
        );
        assert!(!button(&view, "Save choice").is_sensitive());
        radio(&view, 38004).set_active(true);
        assert_eq!(current(&store).0, 2, "staging a radio option does not save");
        button(&view, "Save choice").emit_clicked();
        assert_eq!(
            current(&store).1.ascendancy_variants.get("57141"),
            Some(&38004)
        );
        radio(&view, 18940).set_active(true);
        assert!(!radio(&view, 38004).is_active());
        button(&view, "Save choice").emit_clicked();
        let (_, chosen) = current(&store);
        assert_eq!(
            chosen.ascendancy_variants,
            BTreeMap::from([("57141".into(), 18940)])
        );
        assert_eq!(chosen.ascendancy, no_choice.ascendancy);
        assert_eq!(chosen.allocated, no_choice.allocated);
        window.close();
        drop(view);
        drop(window);
        drop(store);

        let store = Rc::new(builds::Store::open(&file).unwrap());
        let (preview, preview_window) = open(store.clone(), true);
        pick(&preview, "57141");
        let texts = widgets(preview.upcast_ref())
            .into_iter()
            .filter_map(|w| w.downcast::<gtk::Label>().ok())
            .map(|w| w.text().to_string())
            .collect::<Vec<_>>();
        assert!(
            texts
                .iter()
                .any(|t| t.contains("Selected effect #18940\nGrants Skill: Shattering Concoction"))
        );
        assert!(widgets(preview.upcast_ref()).iter().all(|w| !matches!(
            w.widget_name().as_str(),
            "passive-variant-save" | "passive-variant-clear"
        )));
        preview_window.close();

        let (editor, second_window) = open(store.clone(), false);
        pick(&editor, "57141");
        assert!(radio(&editor, 18940).is_active());
        button(&editor, "Clear choice").emit_clicked();
        assert!(current(&store).1.ascendancy_variants.is_empty());
        assert_eq!(graph.ascendancy_spent(&current(&store).1), 2);
        radio(&editor, 56618).set_active(true);
        button(&editor, "Save choice").emit_clicked();
        button(&editor, "Refund passive").emit_clicked();
        let (_, refunded) = current(&store);
        assert_eq!(refunded, entry);
        assert_eq!(
            store.load_route(other.id).unwrap(),
            Some((1, entry.to_json()))
        );
        assert_eq!(store.active().unwrap(), other.id);
        second_window.close();
        drop(editor);
        drop(second_window);
        drop(store);
        std::fs::remove_dir_all(temp).unwrap();
    }

    #[test]
    #[ignore = "requires a local GTK display"]
    fn native_passive_reset_and_route_file_actions() {
        gtk::init().unwrap();
        let db = catalog::default_release();
        let saved = Rc::new(RefCell::new(Vec::<RouteState>::new()));
        let capture = saved.clone();
        let editable = page_editable(
            &db,
            &serde_json::json!({"character_class":"Witch","name":"QA Reset","tree":[]}),
            Some(PassiveEdit {
                state: RouteState::default(),
                save: Rc::new(move |state| {
                    capture.borrow_mut().push(state.clone());
                    Ok(())
                }),
            }),
        );
        let win = gtk::Window::builder()
            .child(&editable)
            .default_width(1230)
            .default_height(770)
            .build();
        crate::build_view::install_theme(&win);
        win.present();
        let all = widgets(editable.upcast_ref());
        let by_name = |name: &str| {
            all.iter()
                .find(|w| w.widget_name() == name)
                .cloned()
                .unwrap_or_else(|| panic!("missing widget {name}"))
        };
        let reset = by_name("passive-reset-tree")
            .downcast::<gtk::Button>()
            .unwrap();
        let export = by_name("passive-export-route")
            .downcast::<gtk::Button>()
            .unwrap();
        let import = by_name("passive-import-route")
            .downcast::<gtk::Button>()
            .unwrap();
        assert!(
            reset.is_sensitive() && export.is_sensitive() && import.is_sensitive(),
            "route tools are actionable on an editable plan"
        );
        let button = |text: &str| {
            all.iter()
                .find_map(|w| {
                    w.clone()
                        .downcast::<gtk::Button>()
                        .ok()
                        .filter(|b| b.label().as_deref() == Some(text))
                })
                .unwrap_or_else(|| panic!("missing button {text}"))
        };
        let search = all
            .iter()
            .find(|w| w.widget_name() == "passive-node-search")
            .and_then(|w| w.clone().downcast::<gtk::SearchEntry>().ok())
            .unwrap();
        let spin = all
            .iter()
            .find_map(|w| w.clone().downcast::<gtk::SpinButton>().ok())
            .unwrap();
        let pick = |id: &str| {
            search.set_text(id);
            search.emit_by_name::<()>("search-changed", &[]);
            search.emit_by_name::<()>("activate", &[]);
        };
        spin.set_value(3.);
        button("Set cap").emit_clicked();
        pick("44871");
        button("Mark passive").emit_clicked();
        button("Allocate passive").emit_clicked();
        let before = saved.borrow().last().unwrap().clone();
        assert!(before.allocated.contains("44871"));
        assert!(before.marks.contains("44871"));
        assert_eq!(before.budget, Some(3));
        reset.emit_clicked();
        let after = saved.borrow().last().unwrap().clone();
        assert!(
            after.allocated.is_empty() && after.ascendancy.is_empty(),
            "reset clears every allocation pool"
        );
        assert!(after.marks.contains("44871"), "reset keeps marks");
        assert_eq!(after.budget, Some(3), "reset keeps the planning budget");
        assert!(
            after.attributes.is_empty(),
            "reset clears attribute choices"
        );
        assert!(
            all.iter().any(|w| w
                .downcast_ref::<gtk::Label>()
                .is_some_and(|l| l.text() == "Current plan reset. Undo is available.")),
            "reset shows the HTML-parity notice"
        );
        button("Undo").emit_clicked();
        let restored = saved.borrow().last().unwrap().clone();
        assert!(
            restored.allocated.contains("44871"),
            "undo restores the allocation after a reset"
        );
        // Export/Import open native file dialogs; the fail-closed parse is
        // covered headlessly, and the destructive tools stay out of
        // read-only projections.
        let read_only = page_editable(
            &db,
            &serde_json::json!({"character_class":"Witch","name":"QA RO","tree":[]}),
            None,
        );
        let ro = widgets(read_only.upcast_ref());
        assert!(
            ro.iter().all(|w| !matches!(
                w.widget_name().as_str(),
                "passive-reset-tree" | "passive-export-route" | "passive-import-route"
            )),
            "read-only projections expose no reset/export/import"
        );
        win.close();
    }
}

#[cfg(test)]
#[test]
fn native_ascendancy_hub_layout_matches_the_html_anchor() {
    let source = catalog::default_release();
    let mut groups = catalog::passive_orbit_centres(&source).unwrap();
    let original = catalog::tree(&source).unwrap();
    let asc = catalog::ascendancy_id(&source, "Witch", "Infernalist").unwrap();
    let expected_edges = original
        .edges
        .iter()
        .filter(|&&(a, b)| {
            [a, b].into_iter().all(|i| {
                original.nodes[i]
                    .ascendancy
                    .as_deref()
                    .is_none_or(|id| id == "Witch1")
            })
        })
        .count();
    let identities = original.class_ascendancies.clone();
    let visual = project_layout(original, asc.as_deref(), &mut groups);
    assert_eq!(visual.class_ascendancies, identities);
    assert_eq!(
        RouteGraph::with_ascendancy(&visual, "Witch", "Infernalist")
            .unwrap()
            .ascendancy_root(),
        Some("32699")
    );
    let anchor = visual.nodes.iter().find(|n| n.id == "32699").unwrap();
    assert!(anchor.x.abs() < 0.1);
    assert!((anchor.y + 1320.).abs() < 0.1);
    assert_eq!(visual.edges.len(), expected_edges);
    assert!(
        visual
            .nodes
            .iter()
            .all(|n| n.ascendancy.as_deref().is_none_or(|id| id == "Witch1"))
    );
}

#[cfg(test)]
#[test]
fn native_node_radii_follow_the_web_reference_law() {
    assert!((node_radius("other", false, false, 0.02) - 1.89).abs() < 1e-8);
    assert!((node_radius("other", true, false, 0.02) - 2.079).abs() < 1e-8);
    assert!((node_radius("notable", false, false, 0.11) - 5.5).abs() < 1e-8);
    assert!((node_radius("keystone", false, false, 0.44) - 11.9).abs() < 1e-8);
    assert!(
        node_radius("notable", false, false, 0.068) < node_radius("notable", false, false, 0.070)
    );
}
