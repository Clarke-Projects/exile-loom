//! Runtime lazy decode of exact locally verified art bindings. No arbitrary
//! paths, remote fetches, placeholder art, or live item-name guesses.
use gtk::prelude::*;
use gtk4 as gtk;
use std::{
    cell::RefCell,
    collections::VecDeque,
    path::{Path, PathBuf},
};

thread_local! {
    static CACHE:RefCell<VecDeque<(PathBuf,i32,gtk::gdk::Texture)>>=const{RefCell::new(VecDeque::new())};
}
pub(crate) fn asset_root() -> PathBuf {
    if let Some(p) = std::env::var_os("DEMON_CATALOG_ART_DIR")
        .map(PathBuf::from)
        .filter(|p| p.is_absolute())
    {
        return p;
    }
    assets_subdir("catalog-art")
        .unwrap_or_else(|| Path::new(catalog::ROOT).join("assets/catalog-art"))
}

/// Resolve assets from the running executable's package first. A local
/// source checkout is only the development layout, never preferred over
/// an actual staged bundle, AppImage or Flatpak installation.
pub(crate) fn assets_subdir(sub: &str) -> Option<PathBuf> {
    if let Ok(exe) = std::env::current_exe() {
        let mut dir = exe.parent().map(Path::to_path_buf);
        for _ in 0..4 {
            let Some(d) = dir else {
                break;
            };
            for candidate in [
                d.join("assets").join(sub),
                d.join("share/demon-magus/assets").join(sub),
            ] {
                if candidate.is_dir() {
                    return Some(candidate);
                }
            }
            if d.join("BUNDLE-METADATA.json").is_file() {
                return Some(d.join("share/demon-magus/assets").join(sub));
            }
            dir = d.parent().map(Path::to_path_buf);
        }
    }
    let dev = Path::new(catalog::ROOT).join("assets").join(sub);
    dev.is_dir().then_some(dev)
}
pub fn relative_path(binding: &str) -> Option<&str> {
    let s = binding.strip_prefix("assets/")?;
    let (scope, file) = s.split_once('/')?;
    if !matches!(scope, "poe2-gear" | "poe2-gems" | "poe2-codex") {
        return None;
    }
    let id = file.strip_suffix(".webp")?;
    (matches!(id.len(), 19 | 20)
        && id
            .bytes()
            .all(|b| b.is_ascii_digit() || matches!(b, b'a'..=b'f')))
    .then_some(s)
}
fn texture(path: PathBuf, max_edge: Option<i32>) -> Option<gtk::gdk::Texture> {
    let edge = max_edge.unwrap_or(0);
    CACHE.with_borrow_mut(|cache| {
        if let Some(i) = cache.iter().position(|(p, s, _)| p == &path && *s == edge) {
            let hit = cache.remove(i)?;
            let texture = hit.2.clone();
            cache.push_front(hit);
            return Some(texture);
        }
        let p = crate::image_assets::pixbuf_from_path(&path, max_edge).ok()?;
        let t = gtk::gdk::Texture::for_pixbuf(&p);
        cache.push_front((path, edge, t.clone()));
        if cache.len() > 256 {
            cache.pop_back();
        }
        Some(t)
    })
}
fn scaled(path: PathBuf, alt: &str, request: i32, size: i32) -> Option<gtk::Picture> {
    let img = gtk::Picture::for_paintable(&texture(path, Some(size))?);
    img.set_size_request(request, request);
    img.set_can_shrink(true);
    img.set_alternative_text(Some(alt));
    Some(img)
}
pub fn picture_scaled(binding: &str, alt: &str, request: i32, size: i32) -> Option<gtk::Picture> {
    scaled(
        asset_root().join(relative_path(binding)?),
        alt,
        request,
        size,
    )
}

/// Native pixels from the same verified binding used by Codex and gear art.
pub(super) fn bound_texture(binding: &str) -> Option<gtk::gdk::Texture> {
    texture(asset_root().join(relative_path(binding)?), None)
}

fn native_pixels(path: PathBuf, alt: &str, size: i32) -> Option<gtk::Widget> {
    let image = contained_inner(texture(path, None)?.upcast(), size, true);
    image.update_property(&[gtk::accessible::Property::Label(alt)]);
    Some(image)
}

/// Both active catalog and older isolated snapshots resolve only their own
/// reviewed patch art. No import may supply a cache path or a network URL.
pub(super) fn patched_picture(
    release: &Path,
    module: catalog::Module,
    id: &str,
    alt: &str,
    request: i32,
    size: i32,
) -> Option<gtk::Picture> {
    let art = crate::patch_artwork::cached_art(release, module, id)?;
    scaled(art.path, alt, request, size)
}

/// Decode exact original pixels, with active provenance separated from the
/// bundled pin. Codex thumbnails and detail share the same texture.
pub(super) fn codex_picture(
    release: &Path,
    module: catalog::Module,
    id: &str,
    binding: Option<&str>,
    alt: &str,
    size: i32,
) -> Option<(gtk::Widget, Option<&'static str>)> {
    if let Some(art) = crate::patch_artwork::cached_art(release, module, id)
        && let Some(image) = native_pixels(art.path, alt, size)
    {
        return Some((image, Some(art.source)));
    }
    let image = contained_inner(bound_texture(binding?)?.upcast(), size, true);
    image.update_property(&[gtk::accessible::Property::Label(alt)]);
    Some((image, None))
}

fn crisp_display_width(layout_width: f64, source_width: i32, scale: i32) -> f64 {
    if source_width > 0 {
        layout_width.min(f64::from(source_width) / f64::from(scale.max(1)))
    } else {
        layout_width
    }
}

/// At the backing surface's native resolution, keep odd-sized image bounds
/// off half pixels. A half-pixel translation can make even an unscaled
/// texture resample. Upscale is still limited separately.
fn pixel_aligned_center(cell: f64, drawn: f64, scale: i32) -> f64 {
    let center = ((cell - drawn) / 2.).max(0.);
    let scale = f64::from(scale.max(1));
    let offset = (center * scale).round() / scale;
    if offset + drawn <= cell {
        offset
    } else {
        center
    }
}

mod art_cell {
    use gtk::glib;
    use gtk::prelude::*;
    use gtk::subclass::prelude::*;
    use gtk4 as gtk;
    use std::cell::{Cell, RefCell};
    #[derive(Default)]
    pub struct Art {
        pub(super) size: Cell<i32>,
        pub(super) native_pixels: Cell<bool>,
        pub(super) image: RefCell<Option<gtk::gdk::Paintable>>,
    }
    #[glib::object_subclass]
    impl ObjectSubclass for Art {
        const NAME: &'static str = "DemonMagusContainedArtwork";
        type Type = super::ContainedArt;
        type ParentType = gtk::Widget;
    }
    impl ObjectImpl for Art {}
    impl WidgetImpl for Art {
        fn measure(&self, _: gtk::Orientation, _: i32) -> (i32, i32, i32, i32) {
            (self.size.get(), self.size.get(), -1, -1)
        }
        fn snapshot(&self, snapshot: &gtk::Snapshot) {
            let paintable = self.image.borrow();
            let Some(image) = paintable.as_ref() else {
                return;
            };
            let obj = self.obj();
            let (w, h) = (obj.width() as f64, obj.height() as f64);
            let r = image.intrinsic_aspect_ratio();
            if r <= 0. || w <= 0. || h <= 0. {
                return;
            }
            let size = f64::from(self.size.get());
            let mut iw = w.min(size).min(h.min(size) * r);
            if self.native_pixels.get() {
                // GTK reports the backing surface scale; do not fill a
                // larger slot by stretching a small image on HiDPI.
                iw = super::crisp_display_width(iw, image.intrinsic_width(), obj.scale_factor());
            }
            let ih = iw / r;
            let (x, y) = if self.native_pixels.get() {
                let scale = obj.scale_factor();
                (
                    super::pixel_aligned_center(w, iw, scale),
                    super::pixel_aligned_center(h, ih, scale),
                )
            } else {
                ((w - iw) / 2., (h - ih) / 2.)
            };
            snapshot.save();
            snapshot.translate(&gtk::graphene::Point::new(x as f32, y as f32));
            image.snapshot(snapshot, iw, ih);
            snapshot.restore();
        }
    }
}
gtk::glib::wrapper! {
    pub struct ContainedArt(ObjectSubclass<art_cell::Art>)
        @extends gtk::Widget, @implements gtk::Accessible, gtk::Buildable, gtk::ConstraintTarget;
}

// Bound layout size independently of texture resolution, even at desktop scaling.
pub(super) fn contained(image: gtk::gdk::Paintable, size: i32) -> gtk::Widget {
    contained_inner(image, size, false)
}

fn contained_inner(image: gtk::gdk::Paintable, size: i32, native_pixels: bool) -> gtk::Widget {
    use gtk::subclass::prelude::ObjectSubclassIsExt;
    let w: ContainedArt = gtk::glib::Object::new();
    w.imp().size.set(size);
    w.imp().native_pixels.set(native_pixels);
    w.imp().image.replace(Some(image));
    w.set_halign(gtk::Align::Center);
    w.set_valign(gtk::Align::Center);
    w.upcast()
}
#[cfg(test)]
mod tests {
    #[test]
    fn codex_display_respects_original_pixels_at_all_surface_scales() {
        use super::crisp_display_width;
        assert_eq!(crisp_display_width(104., 32, 1), 32.);
        assert_eq!(crisp_display_width(104., 32, 2), 16.);
        assert_eq!(crisp_display_width(104., 212, 2), 104.);
        assert_eq!(crisp_display_width(18., 212, 2), 18.);
    }

    #[test]
    fn native_pixel_origin_does_not_blur_odd_width_originals() {
        use super::pixel_aligned_center;
        assert_eq!(pixel_aligned_center(150., 105., 1), 23.);
        assert_eq!(pixel_aligned_center(150., 52.5, 2), 49.);
        assert_eq!(pixel_aligned_center(150., 150., 2), 0.);
    }

    #[test]
    #[ignore = "requires a local GTK display"]
    fn native_codex_flask_list_and_detail_share_original_texture_and_aligned_bounds() {
        use super::{ContainedArt, codex_picture};
        use gtk::prelude::*;
        use gtk::subclass::prelude::{ObjectSubclassIsExt, WidgetImpl};
        use gtk4 as gtk;

        gtk::init().unwrap();
        let release = catalog::default_release();
        let id = "Metadata/Items/Flasks/FourFlaskLife1";
        let entries = catalog::codex_search_items(
            &release,
            catalog::ItemScope::Bases,
            id,
            Some("Life Flasks"),
            catalog::ItemOrder::Type,
        )
        .unwrap();
        let exact = entries.iter().find(|row| row.id == id).unwrap();
        let detail: serde_json::Value = serde_json::from_str(&exact.detail).unwrap();
        let binding = detail["art"].as_str().unwrap();
        assert_eq!(binding, "assets/poe2-gear/732fec7092d01b4209ea.webp");
        let art = |size| {
            let (node, patch) = codex_picture(
                &release,
                catalog::Module::Bases,
                id,
                Some(binding),
                &exact.name,
                size,
            )
            .unwrap();
            assert!(patch.is_none());
            node.downcast::<ContainedArt>().unwrap()
        };
        let list = art(32);
        let detail = art(150);
        let view = gtk::Box::new(gtk::Orientation::Horizontal, 0);
        view.append(&list);
        view.append(&detail);
        let window = gtk::Window::builder().child(&view).build();
        window.present();
        let ctx = gtk::glib::MainContext::default();
        for _ in 0..100 {
            while ctx.iteration(false) {}
            if detail.width() == 150 && list.width() == 32 {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        let scale = detail.scale_factor();
        if let Ok(expected) = std::env::var("CODEX_ART_EXPECTED_SCALE") {
            assert_eq!(scale, expected.parse::<i32>().unwrap());
        }
        let paint = |item: &ContainedArt| {
            let bound = item.imp().image.borrow().as_ref().unwrap().clone();
            assert_eq!(
                (bound.intrinsic_width(), bound.intrinsic_height()),
                (105, 212)
            );
            let snapshot = gtk::Snapshot::new();
            item.imp().snapshot(&snapshot);
            (bound, snapshot.to_node().unwrap())
        };
        let (shared_list, thumbnail) = paint(&list);
        let (shared_detail, inspector) = paint(&detail);
        assert_eq!(
            shared_list, shared_detail,
            "not a thumbnail upscaled into detail"
        );
        let scale = scale as f32;
        for rect in [thumbnail.bounds(), inspector.bounds()] {
            for origin in [rect.x(), rect.y()] {
                assert_eq!(
                    (origin * scale).fract(),
                    0.,
                    "art origin crossed backing pixels"
                );
            }
            assert!(rect.width() * scale <= 105.001 && rect.height() * scale <= 212.001);
        }
        assert_eq!(thumbnail.bounds().height(), 32.);
        assert!((inspector.bounds().height() - 150.0f32.min(212. / scale)).abs() < 0.001);
        eprintln!(
            "backing scale {scale}: original 105x212; list {:?}; detail {:?}",
            thumbnail.bounds(),
            inspector.bounds()
        );
        if let Some(prefix) = std::env::var_os("CODEX_ART_QA_CAPTURE") {
            let prefix = std::path::PathBuf::from(prefix);
            let r = window.renderer().unwrap();
            assert!(
                r.render_texture(&thumbnail, None)
                    .save_to_png(prefix.with_extension("list.png"))
                    .is_ok()
            );
            assert!(
                r.render_texture(&inspector, None)
                    .save_to_png(prefix.with_extension("detail.png"))
                    .is_ok()
            );
        }
        window.close();
    }

    #[test]
    fn only_known_art_paths_are_opened() {
        assert_eq!(
            super::relative_path("assets/poe2-gear/2c5a98c410b8c981d107.webp"),
            Some("poe2-gear/2c5a98c410b8c981d107.webp")
        );
        for bad in [
            "https://example.com/art.webp",
            "assets/poe2-gems/../image.webp",
            "assets/poe2-gear/a.webp",
            "/etc/passwd",
        ] {
            assert!(super::relative_path(bad).is_none());
        }
    }
}
