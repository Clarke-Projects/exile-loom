use super::*;
use std::collections::HashMap;
const CELL: f64 = 640.;
type Layer = HashMap<(i32, i32), Vec<usize>>;
#[derive(Default)]
pub(super) struct Spatial {
    nodes: Layer,
    edges: Layer,
    broad: Vec<usize>,
    node_count: usize,
    edge_count: usize,
    shapes: Vec<Option<OrbitEdge>>,
}

#[derive(Clone, Copy, Debug)]
struct OrbitEdge {
    center: [f64; 2],
    radius: f64,
    start: f64,
    sweep: f64,
}
impl OrbitEdge {
    fn from_nodes(a: &Node, b: &Node, center: [f64; 2]) -> Option<Self> {
        let [cx, cy] = center;
        let (ax, ay, bx, by) = (a.x - cx, a.y - cy, b.x - cx, b.y - cy);
        let (r, t) = (ax.hypot(ay), bx.hypot(by));
        if r <= 1. || (r - t).abs() >= r.mul_add(0.04, 0.).max(1.) {
            return None;
        }
        let start = ay.atan2(ax);
        let end = by.atan2(bx);
        let sweep = (end - start).sin().atan2((end - start).cos());
        Some(Self {
            center,
            radius: r,
            start,
            sweep,
        })
    }
    fn bounds(&self, a: &Node, b: &Node) -> [f64; 4] {
        let mut v = [a.x.min(b.x), a.y.min(b.y), a.x.max(b.x), a.y.max(b.y)];
        let [ox, oy] = self.center;
        for angle in [0., TAU / 4., TAU / 2., TAU * 0.75] {
            let at = if self.sweep >= 0. {
                (angle - self.start).rem_euclid(TAU)
            } else {
                (self.start - angle).rem_euclid(TAU)
            };
            if at <= self.sweep.abs() + 1e-8 {
                let (x, y) = (
                    ox + self.radius * angle.cos(),
                    oy + self.radius * angle.sin(),
                );
                v = [v[0].min(x), v[1].min(y), v[2].max(x), v[3].max(y)];
            }
        }
        v
    }
}

fn bin(x: f64) -> i32 {
    (x / CELL).floor() as i32
}
impl Spatial {
    #[cfg(test)]
    pub(super) fn new(data: &Tree) -> Self {
        Self::with_orbits(data, &BTreeMap::new())
    }
    pub(super) fn with_orbits(data: &Tree, centers: &BTreeMap<u64, [f64; 2]>) -> Self {
        let mut g = Self {
            node_count: data.nodes.len(),
            edge_count: data.edges.len(),
            ..Self::default()
        };
        for (i, n) in data.nodes.iter().enumerate() {
            g.nodes.entry((bin(n.x), bin(n.y))).or_default().push(i);
        }
        let bindings = data
            .nodes
            .iter()
            .map(|n| {
                let raw: Value = serde_json::from_str(&n.raw).unwrap_or_default();
                let connections = raw["connections"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .filter_map(|row| {
                        let id = row["to"].as_str()?.to_owned();
                        Some((id, [row["orbitX"].as_f64()?, row["orbitY"].as_f64()?]))
                    })
                    .collect::<HashMap<_, _>>();
                (connections, raw["group"].as_u64(), raw["orbit"].as_u64())
            })
            .collect::<Vec<_>>();
        g.shapes = data
            .edges
            .iter()
            .map(|&(i, j)| {
                let (a, b) = (&data.nodes[i], &data.nodes[j]);
                let (center, rev) = if let Some(c) = bindings[i].0.get(&b.id) {
                    (*c, false)
                } else if let Some(c) = bindings[j].0.get(&a.id) {
                    (*c, true)
                } else {
                    let group = bindings[i].1.filter(|g| Some(*g) == bindings[j].1)?;
                    bindings[i]
                        .2
                        .filter(|o| *o != 0 && Some(*o) == bindings[j].2)?;
                    let &[x, y] = centers.get(&group)?;
                    let (ra, rb) = ((a.x - x).hypot(a.y - y), (b.x - x).hypot(b.y - y));
                    if ra.min(rb) < 1. || (ra - rb).abs() > 1. {
                        return None;
                    }
                    ([x, y], false)
                };
                if rev {
                    OrbitEdge::from_nodes(b, a, center).map(|p| OrbitEdge {
                        start: p.start + p.sweep,
                        sweep: -p.sweep,
                        ..p
                    })
                } else {
                    OrbitEdge::from_nodes(a, b, center)
                }
            })
            .collect();
        for (i, &(a, b)) in data.edges.iter().enumerate() {
            let (a, b) = (&data.nodes[a], &data.nodes[b]);
            if a.kind == "mastery" || b.kind == "mastery" {
                continue;
            }
            let [l, t, r, bt] = g.shapes[i].map(|s| s.bounds(a, b)).unwrap_or([
                a.x.min(b.x),
                a.y.min(b.y),
                a.x.max(b.x),
                a.y.max(b.y),
            ]);
            let (x0, y0, x1, y1) = (bin(l), bin(t), bin(r), bin(bt));
            if i64::from(x1 - x0 + 1) * i64::from(y1 - y0 + 1) > 36 {
                g.broad.push(i);
                continue;
            }
            for y in y0..=y1 {
                for x in x0..=x1 {
                    g.edges.entry((x, y)).or_default().push(i);
                }
            }
        }
        g
    }
    fn select(
        map: &Layer,
        bounds: (f64, f64, f64, f64),
        total: usize,
        base: &[usize],
    ) -> Vec<usize> {
        let (x0, y0, x1, y1) = (bin(bounds.0), bin(bounds.1), bin(bounds.2), bin(bounds.3));
        if i64::from(x1.saturating_sub(x0).saturating_add(1))
            * i64::from(y1.saturating_sub(y0).saturating_add(1))
            > (map.len() as i64 * 2).max(64)
        {
            return (0..total).collect();
        }
        let mut out = base.to_vec();
        for y in y0..=y1 {
            for x in x0..=x1 {
                if let Some(row) = map.get(&(x, y)) {
                    out.extend(row);
                }
            }
        }
        out.sort_unstable();
        out.dedup();
        out
    }
    pub(super) fn path(
        &self,
        c: &gtk::cairo::Context,
        e: usize,
        n: &Node,
        m: &Node,
        z: f64,
        screen: impl Fn(f64, f64) -> (f64, f64),
    ) {
        c.new_sub_path();
        if z >= 0.04
            && let Some(s) = self.shapes[e]
        {
            let (cx, cy) = screen(s.center[0], s.center[1]);
            if s.sweep < 0. {
                c.arc_negative(cx, cy, s.radius * z, s.start, s.start + s.sweep);
            } else {
                c.arc(cx, cy, s.radius * z, s.start, s.start + s.sweep);
            }
        } else {
            let (x, y) = screen(n.x, n.y);
            let (xx, yy) = screen(m.x, m.y);
            c.move_to(x, y);
            c.line_to(xx, yy);
        }
    }
    fn has_arc(&self, e: usize) -> bool {
        self.shapes[e].is_some()
    }
    pub(super) fn nodes(&self, bounds: (f64, f64, f64, f64)) -> Vec<usize> {
        Self::select(&self.nodes, bounds, self.node_count, &[])
    }
    pub(super) fn edges(&self, bounds: (f64, f64, f64, f64)) -> Vec<usize> {
        Self::select(&self.edges, bounds, self.edge_count, &self.broad)
    }
}
pub(super) fn world_rect(p: Projection, margin: f64) -> (f64, f64, f64, f64) {
    let (a, b) = p.to_world(-margin, -margin);
    let (c, d) = p.to_world(p.w + margin, p.h + margin);
    (a, b, c, d)
}
/// Filter bits and route/edge highlights are indexed once per edited route.
#[derive(Default)]
pub(super) struct Palette {
    old: Option<u64>,
    pub(super) on: Vec<bool>,
    pub(super) main: Vec<bool>,
    pub(super) edge_on: Vec<bool>,
}
impl Palette {
    pub(super) fn update(
        &mut self,
        revision: u64,
        data: &Tree,
        ids: &BTreeSet<String>,
        root: Option<usize>,
    ) {
        if self.old == Some(revision) {
            return;
        }
        self.old = Some(revision);
        if self.main.is_empty() {
            self.main = data.nodes.iter().map(|n| n.ascendancy.is_none()).collect();
        }
        self.on = data.nodes.iter().map(|n| ids.contains(&n.id)).collect();
        self.edge_on = data
            .edges
            .iter()
            .map(|&(a, b)| (self.on[a] || Some(a) == root) && (self.on[b] || Some(b) == root))
            .collect();
    }
    pub(super) fn visible(&self, i: usize, filter: Filter) -> bool {
        match filter {
            Filter::Whole => true,
            Filter::Main => self.main[i],
            Filter::Allocated => self.on[i],
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Hash)]
pub(super) struct Sprite {
    kind: &'static str,
    icon: Option<Rect>,
    frame: Option<Rect>,
    size: i32,
    outer: i32,
    factor: i32,
}
/// Destination geometry and pixel density for one atlas sprite.
pub(super) struct SpritePlacement {
    pub center: [f64; 2],
    pub diameter: f64,
    pub base: i32,
    pub factor: i32,
}
#[derive(Default)]
pub(super) struct SpriteCache {
    factor: i32,
    sprites: HashMap<Sprite, (gtk::cairo::ImageSurface, i32)>,
}
impl SpriteCache {
    pub(super) fn paint_scaled(
        &mut self,
        art: &Art,
        c: &gtk::cairo::Context,
        kind: &'static str,
        icon: Option<Rect>,
        frame: Option<Rect>,
        placement: SpritePlacement,
    ) -> bool {
        let SpritePlacement {
            center: [x, y],
            diameter,
            base,
            factor,
        } = placement;
        let size = diameter.round().max(1.) as i32;
        let outer = if frame.is_some() {
            (diameter * f64::from(base + 7) / f64::from(base))
                .round()
                .max(f64::from(size)) as i32
        } else {
            size
        };
        let half = f64::from(outer) / 2.;
        let scale = f64::from(factor);
        // Keep the baked antialiasing and align only the destination raster.
        let snap = |v: f64| ((v - half) * scale).round() / scale + half;
        self.paint_pair(
            art,
            c,
            kind,
            icon,
            frame,
            snap(x),
            snap(y),
            size,
            outer,
            factor,
        )
    }
    #[allow(clippy::too_many_arguments)]
    #[cfg(test)]
    pub(super) fn paint(
        &mut self,
        art: &Art,
        c: &gtk::cairo::Context,
        kind: &'static str,
        icon: Option<Rect>,
        frame: Option<Rect>,
        x: f64,
        y: f64,
        size: i32,
        factor: i32,
    ) -> bool {
        self.paint_pair(
            art,
            c,
            kind,
            icon,
            frame,
            x,
            y,
            size,
            size + if frame.is_some() { 7 } else { 0 },
            factor,
        )
    }
    #[allow(clippy::too_many_arguments)]
    fn paint_pair(
        &mut self,
        art: &Art,
        c: &gtk::cairo::Context,
        kind: &'static str,
        icon: Option<Rect>,
        frame: Option<Rect>,
        x: f64,
        y: f64,
        size: i32,
        outer: i32,
        factor: i32,
    ) -> bool {
        if icon.is_none() && frame.is_none() {
            return false;
        }
        if self.factor != factor {
            self.factor = factor;
            self.sprites.clear();
        }
        let key = Sprite {
            kind,
            icon,
            frame,
            size,
            outer,
            factor,
        };
        if !self.sprites.contains_key(&key) {
            let span = outer;
            let Ok(s) = gtk::cairo::ImageSurface::create(
                gtk::cairo::Format::ARgb32,
                span * factor,
                span * factor,
            ) else {
                return false;
            };
            s.set_device_scale(factor as f64, factor as f64);
            let Ok(canvas) = gtk::cairo::Context::new(&s) else {
                return false;
            };
            let center = span as f64 / 2.;
            let mut ok = false;
            if let Some(r) = icon {
                ok |= art.paint(&canvas, kind, r, center, center, size as f64);
            }
            if let Some(r) = frame {
                ok |= art.paint(&canvas, "frame", r, center, center, f64::from(outer));
            }
            if !ok {
                return false;
            }
            // Bounded cache, no scale/view buckets retain rendered map surfaces.
            if self.sprites.len() >= 4096 {
                self.sprites.clear();
            }
            self.sprites.insert(key, (s, span));
        }
        let (s, span) = &self.sprites[&key];
        let h = *span as f64 / 2.;
        if c.set_source_surface(s, x - h, y - h).is_err() {
            return false;
        }
        // Rectangle fill rather than temporary clips and a full-canvas paint.
        c.rectangle(x - h, y - h, *span as f64, *span as f64);
        c.fill().is_ok()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn official_orbits_are_curved_without_adding_connections() {
        let data = catalog::tree(&catalog::default_release()).unwrap();
        let spatial = Spatial::new(&data);
        assert_eq!(spatial.shapes.len(), data.edges.len());
        let index = data
            .edges
            .iter()
            .position(|&(a, b)| {
                let ids = [data.nodes[a].id.as_str(), data.nodes[b].id.as_str()];
                ids.contains(&"42761") && ids.contains(&"11335")
            })
            .unwrap();
        let arc = spatial.shapes[index].expect("official Oracle orbit link");
        assert!((arc.center[0] - -23478.3).abs() < 0.1);
        assert!((arc.center[1] - -1744.49).abs() < 0.1);
        assert!(arc.sweep.abs() > 0.05);
    }
    #[test]
    fn spatial_queries_match_full_scan_and_keep_crossing_edges() {
        let d = catalog::tree(&catalog::default_release()).unwrap();
        let g = Spatial::new(&d);
        for size in [11., 820., 12000., 999999.] {
            let bounds = (-1300. - size, -3100. - size, -1300. + size, -3100. + size);
            let (a, b, c, e) = bounds;
            let ids: Vec<_> = d
                .nodes
                .iter()
                .enumerate()
                .filter(|(_, n)| n.x >= a && n.x <= c && n.y >= b && n.y <= e)
                .map(|(i, _)| i)
                .collect();
            for id in ids {
                assert!(g.nodes(bounds).binary_search(&id).is_ok());
            }
            let candidates = g.edges(bounds);
            for (i, &(u, v)) in d.edges.iter().enumerate() {
                let (u, v) = (&d.nodes[u], &d.nodes[v]);
                if u.kind != "mastery"
                    && v.kind != "mastery"
                    && u.x.min(v.x) <= c
                    && u.x.max(v.x) >= a
                    && u.y.min(v.y) <= e
                    && u.y.max(v.y) >= b
                {
                    assert!(candidates.binary_search(&i).is_ok());
                }
            }
        }
    }
}

mod viewport_imp {
    use super::*;
    use gtk::glib;
    use gtk::subclass::prelude::*;
    type Paint = Box<dyn Fn(&super::TreeCanvas, &gtk::Snapshot, i32, i32)>;
    #[derive(Default)]
    pub struct TreeCanvas {
        pub draw: RefCell<Option<Paint>>,
    }
    #[gtk::glib::object_subclass]
    impl ObjectSubclass for TreeCanvas {
        const NAME: &'static str = "DemonMagusPassiveViewport";
        type Type = super::TreeCanvas;
        type ParentType = gtk::Widget;
    }
    impl ObjectImpl for TreeCanvas {}
    impl WidgetImpl for TreeCanvas {
        fn snapshot(&self, s: &gtk::Snapshot) {
            let view = self.obj();
            let (width, height) = (view.width(), view.height());
            if width <= 0 || height <= 0 {
                return;
            }
            if let Some(draw) = self.draw.borrow().as_ref() {
                // Both tree views pan in canvas coordinates. Clip the complete
                // scene here so the portrait, rim, nodes and hover cards cannot
                // paint into sibling widgets, regardless of render path.
                s.push_clip(&gtk::graphene::Rect::new(
                    0.,
                    0.,
                    width as f32,
                    height as f32,
                ));
                draw(&view, s, width, height);
                s.pop();
            }
        }
    }
}
gtk::glib::wrapper! {
    pub struct TreeCanvas(ObjectSubclass<viewport_imp::TreeCanvas>)
        @extends gtk::Widget, @implements gtk::Accessible, gtk::Buildable, gtk::ConstraintTarget;
}
impl TreeCanvas {
    pub(super) fn new() -> Self {
        gtk::glib::Object::builder()
            .property("hexpand", true)
            .property("vexpand", true)
            .property("focusable", true)
            .build()
    }
    pub(super) fn set_draw_func(&self, draw: impl Fn(&Self, &gtk::Snapshot, i32, i32) + 'static) {
        use gtk::subclass::prelude::ObjectSubclassIsExt;
        self.imp().draw.replace(Some(Box::new(draw)));
        self.queue_draw();
    }
}
#[cfg(test)]
mod viewport_tests {
    use super::*;
    use gtk::subclass::prelude::{ObjectSubclassIsExt, WidgetImpl};

    #[test]
    #[ignore = "requires a display"]
    fn native_passive_canvas_clips_every_layer_to_its_allocation() {
        gtk::init().unwrap();
        let area = TreeCanvas::new();
        area.allocate(320, 180, -1, None);
        // Model panning at high zoom: the artwork's draw bounds extend past
        // all four edges, even though its upper-left corner is off-screen.
        area.set_draw_func(|_, snapshot, w, h| {
            let frame = gtk::graphene::Rect::new(0., 0., w as f32, h as f32);
            snapshot.append_color(&gtk::gdk::RGBA::BLACK, &frame);
            let art = gtk::gdk::MemoryTexture::new(
                1,
                1,
                gtk::gdk::MemoryFormat::R8g8b8a8,
                &gtk::glib::Bytes::from_static(&[255, 0, 0, 255]),
                4,
            );
            snapshot.append_texture(
                &art,
                &gtk::graphene::Rect::new(-200., -300., w as f32 + 410., h as f32 + 630.),
            );
        });
        let snapshot = gtk::Snapshot::new();
        area.imp().snapshot(&snapshot);
        let node = snapshot.to_node().unwrap();
        assert_eq!(
            node.bounds(),
            gtk::graphene::Rect::new(0., 0., 320., 180.),
            "canvas scene may not paint on its toolbar, tabs, or inspector"
        );
    }
}

pub(super) fn frame_texture(surface: gtk::cairo::ImageSurface) -> Option<gtk::gdk::MemoryTexture> {
    let (w, h, stride) = (surface.width(), surface.height(), surface.stride() as usize);
    // Hand the exclusive Cairo raster to immutable GBytes instead of copying
    // the entire viewport on every paint. No drawing context is retained.
    let bytes = gtk::glib::Bytes::from_owned(surface.take_data().ok()?);
    let format = if cfg!(target_endian = "little") {
        gtk::gdk::MemoryFormat::B8g8r8a8Premultiplied
    } else {
        gtk::gdk::MemoryFormat::A8r8g8b8Premultiplied
    };
    Some(gtk::gdk::MemoryTexture::new(w, h, format, &bytes, stride))
}

// Render close to the high-density handoff so icon proportions stay
// consistent as the view passes between the atlas and the live renderer.
// Full-width panes preserve canvas height as the limiting dimension; keep
// the exact-art atlas through the entire dense overview rather than falling
// onto the live full-viewport Cairo renderer during a small zoom sweep.
const OVERVIEW_Z: f64 = 0.048;
const OVERVIEW_MAX_Z: f64 = 0.061;
const OVERVIEW_BUDGET: usize = 48 * 1024 * 1024;

/// World-registered low-zoom edges and exact icon art. Live portraits are
/// drawn independently. This surface is never replaced with a dot-only map.
#[derive(Default)]
pub(super) struct OverviewCache {
    rows: std::collections::VecDeque<Overview>,
    bytes: usize,
}
struct Overview {
    key: (i32, i32, Filter, u64),
    bytes: usize,
    texture: gtk::gdk::MemoryTexture,
}
impl OverviewCache {
    #[allow(clippy::too_many_arguments)]
    pub(super) fn paint(
        &mut self,
        snapshot: &gtk::Snapshot,
        p: Projection,
        _factor: i32,
        filter: Filter,
        revision: u64,
        data: &Tree,
        flags: &Palette,
        spatial: &Spatial,
        b: (f64, f64, f64, f64),
        art: &Art,
        detail: &[Detail],
    ) -> bool {
        if p.z >= OVERVIEW_MAX_Z || p.z <= 0. {
            return false;
        }
        let z = OVERVIEW_Z;
        // Keep the entire registered map in one bounded surface per bucket.
        let (x0, y0, x1, y1) = b;
        let pad = 8.;
        let w = ((x1 - x0) * z + 2. * pad).ceil() as i32;
        let h = ((y1 - y0) * z + 2. * pad).ceil() as i32;
        let pixels = (w as usize).saturating_mul(h as usize);
        // Prefer a 2× raster for crisp art, but drop the raster factor rather
        // than abandon the entire cache if the HiDPI atlas exceeds one slot.
        let factor = if pixels.saturating_mul(16) <= OVERVIEW_BUDGET / 2 {
            2
        } else {
            1
        };
        let bytes = pixels.saturating_mul((factor * factor * 4) as usize);
        if bytes > OVERVIEW_BUDGET / 2 || w <= 0 || h <= 0 {
            return false;
        }
        let key = (0, factor, filter, revision);
        let old = self.rows.iter().position(|v| v.key == key);
        let row = if let Some(i) = old {
            self.rows.remove(i).unwrap()
        } else {
            let Some((surface, canvas)) = scene_cache_frame(w, h, factor) else {
                return false;
            };
            let screen = |x: f64, y: f64| ((x - x0) * z + pad, (y - y0) * z + pad);
            for active in [false, true] {
                canvas.set_line_width(if active { 1.8 } else { 0.8 });
                if active {
                    canvas.set_source_rgb(0.81, 0.62, 0.35);
                } else {
                    canvas.set_source_rgb(0.26, 0.36, 0.29);
                }
                let mut count = 0;
                for (eid, &(a, b)) in data.edges.iter().enumerate() {
                    let (u, v) = (&data.nodes[a], &data.nodes[b]);
                    if flags.edge_on[eid] != active
                        || !flags.visible(a, filter)
                        || !flags.visible(b, filter)
                        || u.kind == "mastery"
                        || v.kind == "mastery"
                    {
                        continue;
                    }
                    spatial.path(&canvas, eid, u, v, z, screen);
                    count += 1;
                    if count % 96 == 0 {
                        let _ = canvas.stroke();
                    }
                }
                let _ = canvas.stroke();
            }
            let mut sprites = SpriteCache::default();
            for mastery in [true, false] {
                for (i, n) in data.nodes.iter().enumerate() {
                    if (n.kind == "mastery") != mastery || !flags.visible(i, filter) {
                        continue;
                    }
                    let (x, y) = screen(n.x, n.y);
                    let d = &detail[i];
                    let r = node_radius(&n.kind, d.generic_attribute, d.start, z);
                    let on = flags.on[i];
                    if mastery {
                        let _ = sprites.paint_scaled(
                            art,
                            &canvas,
                            "mastery",
                            d.mastery,
                            None,
                            SpritePlacement {
                                center: [x, y],
                                diameter: r * 3.1,
                                base: 40,
                                factor,
                            },
                        );
                    } else {
                        let small = !matches!(n.kind.as_str(), "keystone" | "notable" | "socket");
                        let size = r * if small { 1.85 } else { 2.1 };
                        let base = if small { 13 } else { 20 };
                        let key = if on { "active" } else { "inactive" };
                        if !sprites.paint_scaled(
                            art,
                            &canvas,
                            key,
                            d.icon[on as usize],
                            d.frame[on as usize],
                            SpritePlacement {
                                center: [x, y],
                                diameter: size,
                                base,
                                factor,
                            },
                        ) {
                            dot_color(
                                &canvas,
                                if on {
                                    0
                                } else if n.kind == "socket" {
                                    1
                                } else {
                                    3
                                },
                            );
                            canvas.arc(x, y, r, 0., TAU);
                            let _ = canvas.fill();
                        }
                        if on {
                            canvas.set_source_rgb(1., 0.82, 0.45);
                            canvas.set_line_width(1.0);
                            canvas.arc(x, y, r * 1.52 + 0.6, 0., TAU);
                            let _ = canvas.stroke();
                        }
                    }
                }
            }
            drop(canvas);
            while self.bytes + bytes > OVERVIEW_BUDGET {
                if let Some(old) = self.rows.pop_front() {
                    self.bytes -= old.bytes;
                } else {
                    break;
                }
            }
            self.bytes += bytes;
            let Some(texture) = frame_texture(surface) else {
                self.bytes -= bytes;
                return false;
            };
            Overview {
                key,
                bytes,
                texture,
            }
        };
        // Map the cached texels to the exact live camera, including subpixel
        // pan. The selection halo is drawn separately at its exact old size.
        let (x, y) = p.to_screen(x0, y0);
        let ratio = p.z / z;
        let viewport = gtk::graphene::Rect::new(0., 0., p.w as f32, p.h as f32);
        snapshot.push_clip(&viewport);
        snapshot.append_texture(
            &row.texture,
            &gtk::graphene::Rect::new(
                (x - pad * ratio) as f32,
                (y - pad * ratio) as f32,
                (w as f64 * ratio) as f32,
                (h as f64 * ratio) as f32,
            ),
        );
        snapshot.pop();
        self.rows.push_back(row);
        true
    }
}

// Mid zoom reuses fixed world-space tiles containing the actual pinned node
// art and links. Overscan covers large node frames; each world tile is clipped
// back to its own territory so neighboring copies cannot darken overlaps.
const EDGE_TILE: i32 = 512;
const EDGE_PAD: i32 = 30;
const EDGE_REFERENCE_Z: f64 = 0.145;
const EDGE_MAX_Z: f64 = 0.19;
const EDGE_WORLD: f64 = EDGE_TILE as f64 / EDGE_REFERENCE_Z;
const EDGE_BUDGET: usize = 64 * 1024 * 1024;
const EDGE_BUILDS_PER_FRAME: usize = 3;
type EdgeKey = (i32, i32, i32, Filter, u64); // tx, ty, factor, filter, revision — no zoom bucket
#[derive(Default)]
pub(super) struct WorldTileCache {
    rows: std::collections::VecDeque<(EdgeKey, gtk::gdk::MemoryTexture)>,
    bytes: usize,
    sprites: SpriteCache,
}

fn tile_raster(
    tile: (i32, i32),
    factor: i32,
    filter: Filter,
    data: &Tree,
    flags: &Palette,
    spatial: &Spatial,
    nodes: Option<(&Art, &[Detail], &mut SpriteCache)>,
) -> Option<gtk::cairo::ImageSurface> {
    let logical = EDGE_TILE + EDGE_PAD * 2;
    let (frame, canvas) = scene_cache_frame(logical, logical, factor)?;
    let (ox, oy) = (tile.0 as f64 * EDGE_WORLD, tile.1 as f64 * EDGE_WORLD);
    let bleed = f64::from(EDGE_PAD + 2) / EDGE_REFERENCE_Z;
    let es = spatial.edges((
        ox - bleed,
        oy - bleed,
        ox + EDGE_WORLD + bleed,
        oy + EDGE_WORLD + bleed,
    ));
    let pad = f64::from(EDGE_PAD);
    for active in [false, true] {
        canvas.set_line_width(if active { 1.8 } else { 0.8 });
        if active {
            canvas.set_source_rgb(0.81, 0.62, 0.35);
        } else {
            canvas.set_source_rgb(0.26, 0.36, 0.29);
        }
        let mut paths = 0;
        for &eid in &es {
            let (a, b) = data.edges[eid];
            let (u, v) = (&data.nodes[a], &data.nodes[b]);
            if flags.edge_on[eid] != active
                || !flags.visible(a, filter)
                || !flags.visible(b, filter)
                || u.kind == "mastery"
                || v.kind == "mastery"
            {
                continue;
            }
            let (x, y, xx, yy) = (
                (u.x - ox) * EDGE_REFERENCE_Z + pad,
                (u.y - oy) * EDGE_REFERENCE_Z + pad,
                (v.x - ox) * EDGE_REFERENCE_Z + pad,
                (v.y - oy) * EDGE_REFERENCE_Z + pad,
            );
            if !spatial.has_arc(eid)
                && (x.max(xx) < -2.
                    || y.max(yy) < -2.
                    || x.min(xx) > f64::from(logical) + 2.
                    || y.min(yy) > f64::from(logical) + 2.)
            {
                continue;
            }
            spatial.path(&canvas, eid, u, v, EDGE_REFERENCE_Z, |x, y| {
                (
                    (x - ox) * EDGE_REFERENCE_Z + pad,
                    (y - oy) * EDGE_REFERENCE_Z + pad,
                )
            });
            paths += 1;
            if paths % 48 == 0 {
                let _ = canvas.stroke();
            }
        }
        let _ = canvas.stroke();
    }
    if let Some((art, details, sprites)) = nodes {
        let visible = spatial.nodes((
            ox - bleed,
            oy - bleed,
            ox + EDGE_WORLD + bleed,
            oy + EDGE_WORLD + bleed,
        ));
        let z = EDGE_REFERENCE_Z;
        for mastery in [true, false] {
            for &i in &visible {
                let n = &data.nodes[i];
                let d = &details[i];
                if (n.kind == "mastery") != mastery || !flags.visible(i, filter) || d.start {
                    continue;
                }
                let x = (n.x - ox) * z + pad;
                let y = (n.y - oy) * z + pad;
                let r = node_radius(&n.kind, d.generic_attribute, false, z);
                if mastery {
                    let _ = sprites.paint_scaled(
                        art,
                        &canvas,
                        "mastery",
                        d.mastery,
                        None,
                        SpritePlacement {
                            center: [x, y],
                            diameter: r * 3.1,
                            base: 40,
                            factor,
                        },
                    );
                    continue;
                }
                let on = flags.on[i];
                let a = usize::from(on);
                let small = !matches!(n.kind.as_str(), "keystone" | "notable" | "socket");
                if !sprites.paint_scaled(
                    art,
                    &canvas,
                    if on { "active" } else { "inactive" },
                    d.icon[a],
                    d.frame[a],
                    SpritePlacement {
                        center: [x, y],
                        diameter: r * if small { 1.85 } else { 2.1 },
                        base: if small { 13 } else { 20 },
                        factor,
                    },
                ) {
                    dot_color(
                        &canvas,
                        if on {
                            0
                        } else if n.kind == "socket" {
                            1
                        } else {
                            3
                        },
                    );
                    canvas.arc(x, y, r, 0., TAU);
                    let _ = canvas.fill();
                }
                if on {
                    let radius = r * 1.52 + 0.8;
                    canvas.arc(x, y, radius, 0., TAU);
                    canvas.set_source_rgba(0.15, 0.095, 0.045, 0.88);
                    canvas.set_line_width(2.4);
                    let _ = canvas.stroke();
                    canvas.arc(x, y, radius, 0., TAU);
                    canvas.set_source_rgb(1., 0.82, 0.45);
                    canvas.set_line_width(1.4);
                    let _ = canvas.stroke();
                }
            }
        }
    }
    drop(canvas);
    Some(frame)
}
fn tile_cost(factor: i32) -> usize {
    ((EDGE_TILE + EDGE_PAD * 2) as usize * factor as usize).pow(2) * 4
}
impl WorldTileCache {
    #[allow(clippy::too_many_arguments)]
    pub(super) fn paint(
        &mut self,
        s: &gtk::Snapshot,
        p: Projection,
        factor: i32,
        filter: Filter,
        revision: u64,
        data: &Tree,
        flags: &Palette,
        spatial: &Spatial,
        art: &Art,
        detail: &[Detail],
    ) -> bool {
        if !(OVERVIEW_MAX_Z..EDGE_MAX_Z).contains(&p.z) {
            return false;
        }
        let (a, b, c, d) = world_rect(p, 0.);
        let tile = |world: f64| (world / EDGE_WORLD).floor() as i32;
        let (x0, y0, x1, y1) = (tile(a), tile(b), tile(c), tile(d));
        let count = i64::from(x1 - x0 + 1) * i64::from(y1 - y0 + 1);
        let factor = if count > (EDGE_BUDGET / tile_cost(2)) as i64 {
            1
        } else {
            factor.clamp(1, 2)
        };
        let cost = tile_cost(factor);
        if count <= 0 || count > (EDGE_BUDGET / cost) as i64 {
            return false;
        }
        let mut drawn = Vec::with_capacity(count as usize);
        let mut budget = EDGE_BUILDS_PER_FRAME;
        let mut touched = 0;
        for ty in y0..=y1 {
            for tx in x0..=x1 {
                let key = (tx, ty, factor, filter, revision);
                let r = if let Some(j) = self.rows.iter().position(|(existing, _)| *existing == key)
                {
                    self.rows.remove(j).unwrap()
                } else {
                    if budget == 0 {
                        continue;
                    }
                    budget -= 1;
                    let Some(texture) = tile_raster(
                        (tx, ty),
                        factor,
                        filter,
                        data,
                        flags,
                        spatial,
                        Some((art, detail, &mut self.sprites)),
                    )
                    .and_then(frame_texture) else {
                        return false;
                    };
                    while self.bytes + cost > EDGE_BUDGET {
                        if let Some((old, _)) = self.rows.pop_front() {
                            self.bytes -= tile_cost(old.2);
                        } else {
                            break;
                        }
                    }
                    self.bytes += cost;
                    (key, texture)
                };
                let (x, y) = p.to_screen(tx as f64 * EDGE_WORLD, ty as f64 * EDGE_WORLD);
                let span = EDGE_WORLD * p.z;
                let pad = f64::from(EDGE_PAD) * p.z / EDGE_REFERENCE_Z;
                drawn.push((
                    r.1.clone(),
                    gtk::graphene::Rect::new(x as f32, y as f32, span as f32, span as f32),
                    gtk::graphene::Rect::new(
                        (x - pad) as f32,
                        (y - pad) as f32,
                        (span + pad * 2.) as f32,
                        (span + pad * 2.) as f32,
                    ),
                ));
                self.rows.push_back(r);
                touched += 1;
            }
        }
        // Cold tiles must not block a frame or leave gaps. Until every
        // visible tile is ready, the same exact inline scene path is used.
        if touched != count {
            return false;
        }
        let viewport = gtk::graphene::Rect::new(0., 0., p.w as f32, p.h as f32);
        s.push_clip(&viewport);
        for (t, clip, rect) in drawn {
            s.push_clip(&clip);
            s.append_texture(&t, &rect);
            s.pop();
        }
        s.pop();
        true
    }
}

#[cfg(test)]
mod edge_tests {
    use super::*;
    #[test]
    fn tile_gutter_preserves_an_edge_crossing_world_tile_boundary() {
        let node = |id: &str, x: f64, y: f64| Node {
            id: id.into(),
            name: id.into(),
            x,
            y,
            kind: "other".into(),
            raw: "{}".into(),
            ascendancy: None,
        };
        let data = Tree {
            class_ascendancies: Default::default(),
            nodes: vec![
                node("a", EDGE_WORLD - 200., 180. / EDGE_REFERENCE_Z),
                node("b", EDGE_WORLD + 300., 220. / EDGE_REFERENCE_Z),
            ],
            edges: vec![(0, 1)],
        };
        let mut flags = Palette::default();
        flags.update(1, &data, &BTreeSet::from(["a".into(), "b".into()]), None);
        let spatial = Spatial::new(&data);
        let mut left =
            tile_raster((0, 0), 1, Filter::Whole, &data, &flags, &spatial, None).unwrap();
        let mut right =
            tile_raster((1, 0), 1, Filter::Whole, &data, &flags, &spatial, None).unwrap();
        let (direct, ctx) = scene_cache_frame(EDGE_TILE * 2, EDGE_TILE, 1).unwrap();
        ctx.set_line_width(1.8);
        ctx.set_source_rgb(0.81, 0.62, 0.35);
        ctx.move_to(
            (EDGE_WORLD - 200.) * EDGE_REFERENCE_Z,
            180. / EDGE_REFERENCE_Z * EDGE_REFERENCE_Z,
        );
        ctx.line_to(
            (EDGE_WORLD + 300.) * EDGE_REFERENCE_Z,
            220. / EDGE_REFERENCE_Z * EDGE_REFERENCE_Z,
        );
        ctx.stroke().unwrap();
        drop(ctx);
        let mut direct = direct;
        let (s_l, s_r, s_d) = (
            left.stride() as usize,
            right.stride() as usize,
            direct.stride() as usize,
        );
        let (bytes_l, bytes_r, bytes_d) = (
            left.data().unwrap(),
            right.data().unwrap(),
            direct.data().unwrap(),
        );
        for y in 175..225 {
            for x in (EDGE_TILE - 24) as usize..(EDGE_TILE + 34) as usize {
                let alpha = if x < EDGE_TILE as usize {
                    bytes_l[(y + EDGE_PAD as usize) * s_l + (x + EDGE_PAD as usize) * 4 + 3]
                } else {
                    bytes_r[(y + EDGE_PAD as usize) * s_r
                        + (x - EDGE_TILE as usize + EDGE_PAD as usize) * 4
                        + 3]
                };
                assert!(
                    alpha.abs_diff(bytes_d[y * s_d + x * 4 + 3]) <= 1,
                    "edge coverage at {x},{y}"
                );
            }
        }
        assert!(
            bytes_d[(200 * s_d + EDGE_TILE as usize * 4)..(204 * s_d + EDGE_TILE as usize * 4)]
                .iter()
                .any(|a| *a > 0)
        );
    }
}

#[cfg(test)]
pub(super) fn assert_sprite_art(data: &Tree) {
    let a = Art::new();
    let n = data.nodes.iter().find(|n| n.id == "49363").unwrap();
    let detail = super::detail(n, &a, "Witch", &serde_json::from_str(&n.raw).unwrap());
    for (state, key) in ["inactive", "active"].into_iter().enumerate() {
        let icon = detail.icon[state];
        let frame = detail.frame[state];
        assert!(icon.is_some());
        let Some((mut baseline, raw)) = scene_cache_frame(64, 64, 1) else {
            panic!("test raster");
        };
        if let Some(r) = icon {
            assert!(a.paint(&raw, key, r, 32., 32., 19.));
        }
        if let Some(r) = frame {
            assert!(a.paint(&raw, "frame", r, 32., 32., 26.));
        }
        drop(raw);
        let Some((mut cached, out)) = scene_cache_frame(64, 64, 1) else {
            panic!("test raster");
        };
        assert!(SpriteCache::default().paint(&a, &out, key, icon, frame, 32., 32., 19, 1));
        drop(out);
        let ref_bytes = baseline.data().unwrap();
        let actual = cached.data().unwrap();
        // Same full-size icon, frame, alpha and geometry: at most ordinary
        // premultiplied component rounding at the atlas-crop boundary.
        assert!(
            ref_bytes
                .iter()
                .zip(actual.iter())
                .filter(|(a, b)| a.abs_diff(**b) > 2)
                .count()
                <= 40
        );
        assert!(
            actual
                .as_chunks::<4>()
                .0
                .iter()
                .filter(|p| p[3] > 15)
                .count()
                > 70
        );
    }
}
