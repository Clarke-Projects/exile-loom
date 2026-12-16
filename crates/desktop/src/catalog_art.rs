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
fn asset_root() -> PathBuf {
    if let Some(p) = std::env::var_os("DEMON_CATALOG_ART_DIR")
        .map(PathBuf::from)
        .filter(|p| p.is_absolute())
    {
        return p;
    }
    Path::new(catalog::ROOT).join("assets/catalog-art")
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
pub fn picture_scaled(binding: &str, alt: &str, request: i32, size: i32) -> Option<gtk::Picture> {
    let path = asset_root().join(relative_path(binding)?);
    let tex = CACHE.with_borrow_mut(|cache| {
        if let Some(i) = cache.iter().position(|(p, s, _)| p == &path && s == &size) {
            let hit = cache.remove(i)?;
            let texture = hit.2.clone();
            cache.push_front(hit);
            return Some(texture);
        }
        let p = gtk::gdk_pixbuf::Pixbuf::from_file_at_scale(&path, size, size, true).ok()?;
        let t = gtk::gdk::Texture::for_pixbuf(&p);
        cache.push_front((path, size, t.clone()));
        if cache.len() > 256 {
            cache.pop_back();
        }
        Some(t)
    })?;
    let img = gtk::Picture::for_paintable(&tex);
    img.set_size_request(request, request);
    img.set_can_shrink(true);
    img.set_alternative_text(Some(alt));
    Some(img)
}

/// Decode the exact original asset once. Codex thumbnails and detail views
/// share the native pixel texture even when their logical display sizes differ.
pub(super) fn codex_picture(binding: &str, alt: &str, size: i32) -> Option<gtk::Widget> {
    let path = asset_root().join(relative_path(binding)?);
    let tex = CACHE.with_borrow_mut(|cache| {
        if let Some(i) = cache.iter().position(|(p, s, _)| p == &path && *s == 0) {
            let hit = cache.remove(i)?;
            let texture = hit.2.clone();
            cache.push_front(hit);
            return Some(texture);
        }
        let p = gtk::gdk_pixbuf::Pixbuf::from_file(&path).ok()?;
        let t = gtk::gdk::Texture::for_pixbuf(&p);
        cache.push_front((path, 0, t.clone()));
        if cache.len() > 256 {
            cache.pop_back();
        }
        Some(t)
    })?;
    let image = contained_inner(tex.upcast(), size, true);
    image.update_property(&[gtk::accessible::Property::Label(alt)]);
    Some(image)
}

fn crisp_display_width(layout_width: f64, source_width: i32, scale: i32) -> f64 {
    if source_width > 0 {
        layout_width.min(f64::from(source_width) / f64::from(scale.max(1)))
    } else {
        layout_width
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
            snapshot.save();
            snapshot.translate(&gtk::graphene::Point::new(
                ((w - iw) / 2.) as f32,
                ((h - ih) / 2.) as f32,
            ));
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
