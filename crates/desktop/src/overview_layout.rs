//! Native width cap and breakpoints for the editorial Overview. GTK handles
//! the child widgets, accessibility and theming; only geometry is custom.
use gtk::glib;
use gtk::prelude::*;
use gtk::subclass::prelude::*;
use gtk4 as gtk;
use std::cell::Cell;

#[derive(Clone, Copy)]
enum Mode {
    Center(i32),
    Columns { at: i32, percent: i32, gap: i32 },
    Rail { at: i32, width: i32, gap: i32 },
}
impl Default for Mode {
    fn default() -> Self {
        Self::Center(1420)
    }
}
fn column_widths(
    a: &gtk::Widget,
    b: &gtk::Widget,
    width: i32,
    at: i32,
    percent: i32,
    gap: i32,
) -> Option<(i32, i32)> {
    let a_min = a.measure(gtk::Orientation::Horizontal, -1).0;
    let b_min = b.measure(gtk::Orientation::Horizontal, -1).0;
    let space = width - gap;
    if width < at || space < a_min + b_min {
        return None;
    }
    let left = (space * percent / 100).clamp(a_min, space - b_min);
    Some((left, space - left))
}
mod imp {
    use super::*;
    #[derive(Default)]
    pub struct Layout {
        pub(super) mode: Cell<Mode>,
    }
    #[glib::object_subclass]
    impl ObjectSubclass for Layout {
        const NAME: &'static str = "DemonMagusOverviewLayout";
        type Type = super::Layout;
        type ParentType = gtk::Widget;
    }
    impl ObjectImpl for Layout {
        fn dispose(&self) {
            while let Some(w) = self.obj().first_child() {
                w.unparent();
            }
        }
    }
    impl WidgetImpl for Layout {
        fn request_mode(&self) -> gtk::SizeRequestMode {
            gtk::SizeRequestMode::HeightForWidth
        }
        fn measure(&self, ori: gtk::Orientation, width: i32) -> (i32, i32, i32, i32) {
            let this = self.obj();
            let Some(a) = this.first_child() else {
                return (0, 0, -1, -1);
            };
            let b = a.next_sibling();
            let mode = self.mode.get();
            let sizes = |w: &gtk::Widget, n: i32| {
                let (min, nat, _, _) = w.measure(ori, n);
                (min, nat)
            };
            let (low, ideal) = if ori == gtk::Orientation::Horizontal {
                let (lo, hi) = sizes(&a, -1);
                match (mode, b.as_ref()) {
                    (Mode::Center(cap), _) => (lo.min(cap), hi.min(cap).max(lo.min(cap))),
                    (Mode::Columns { at, gap, .. }, Some(b)) => {
                        let (blo, bhi) = sizes(b, -1);
                        (lo.max(blo), at.max(hi + gap + bhi).min(1420))
                    }
                    (Mode::Rail { width, gap, .. }, _) => (lo, hi.saturating_add(width + gap)),
                    _ => (lo, hi),
                }
            } else {
                let width = if width > 0 { width } else { 820 };
                match (mode, b.as_ref()) {
                    (Mode::Center(cap), _) => sizes(&a, width.min(cap)),
                    (Mode::Columns { at, percent, gap }, Some(b)) => {
                        if let Some((left, right)) = column_widths(&a, b, width, at, percent, gap) {
                            let (lo, hi) = sizes(&a, left);
                            let (blo, bhi) = sizes(b, right);
                            (lo.max(blo), hi.max(bhi))
                        } else {
                            let (lo, hi) = sizes(&a, width);
                            let (blo, bhi) = sizes(b, width);
                            (lo + gap + blo, hi + gap + bhi)
                        }
                    }
                    (
                        Mode::Rail {
                            at,
                            width: rail,
                            gap,
                        },
                        _,
                    ) if width >= at => sizes(&a, width - rail - gap),
                    _ => sizes(&a, width),
                }
            };
            (low, ideal.max(low), -1, -1)
        }
        fn size_allocate(&self, w: i32, h: i32, _baseline: i32) {
            let this = self.obj();
            let Some(a) = this.first_child() else { return };
            let b = a.next_sibling();
            let place = |child: &gtk::Widget, x, y, w: i32, h: i32| {
                let at = gtk::gsk::Transform::new()
                    .translate(&gtk::graphene::Point::new(x as f32, y as f32));
                child.allocate(w.max(0), h.max(0), -1, Some(at));
            };
            let nat =
                |child: &gtk::Widget, width| child.measure(gtk::Orientation::Vertical, width).1;
            match (self.mode.get(), b.as_ref()) {
                (Mode::Center(cap), _) => {
                    let span = w.min(cap);
                    place(&a, (w - span) / 2, 0, span, h);
                }
                (Mode::Columns { at, percent, gap }, Some(b)) => {
                    if let Some((left, right)) = column_widths(&a, b, w, at, percent, gap) {
                        place(&a, 0, 0, left, h.min(nat(&a, left)));
                        place(b, left + gap, 0, right, h.min(nat(b, right)));
                    } else {
                        let first = nat(&a, w).min(h);
                        place(&a, 0, 0, w, first);
                        place(b, 0, first + gap, w, h - first - gap);
                    }
                }
                (Mode::Rail { at, width, gap }, Some(b)) => {
                    let wide = w >= at;
                    if b.is_child_visible() != wide {
                        b.set_child_visible(wide);
                    }
                    let main = if wide { w - width - gap } else { w };
                    place(&a, 0, 0, main, h);
                    if wide {
                        place(b, main + gap, 0, width, h.min(nat(b, width)));
                    }
                }
                _ => place(&a, 0, 0, w, h),
            }
        }
        fn snapshot(&self, snapshot: &gtk::Snapshot) {
            let this = self.obj();
            let mut child = this.first_child();
            while let Some(w) = child {
                if w.is_visible() && w.is_child_visible() {
                    this.snapshot_child(&w, snapshot);
                }
                child = w.next_sibling();
            }
        }
    }
}
glib::wrapper! {
    pub struct Layout(ObjectSubclass<imp::Layout>)
        @extends gtk::Widget, @implements gtk::Accessible, gtk::Buildable, gtk::ConstraintTarget;
}
impl Layout {
    fn make(mode: Mode, a: &gtk::Widget, b: Option<&gtk::Widget>) -> Self {
        let w: Self = glib::Object::new();
        w.imp().mode.set(mode);
        a.set_parent(&w);
        if let Some(b) = b {
            b.set_parent(&w);
        }
        w.set_hexpand(true);
        w
    }
    pub fn center(child: &impl IsA<gtk::Widget>, cap: i32) -> Self {
        Self::make(Mode::Center(cap), child.upcast_ref(), None)
    }
    pub fn columns(
        a: &impl IsA<gtk::Widget>,
        b: &impl IsA<gtk::Widget>,
        at: i32,
        percent: i32,
    ) -> Self {
        Self::make(
            Mode::Columns {
                at,
                percent,
                gap: 14,
            },
            a.upcast_ref(),
            Some(b.upcast_ref()),
        )
    }
    pub(super) fn stat_pair(a: &gtk::Box, b: &gtk::Box, breakpoint: i32) -> Self {
        Self::make(
            Mode::Columns {
                at: breakpoint,
                percent: 50,
                gap: 8,
            },
            a.upcast_ref(),
            Some(b.upcast_ref()),
        )
    }
    pub fn rail(a: &impl IsA<gtk::Widget>, b: &impl IsA<gtk::Widget>) -> Self {
        Self::make(
            Mode::Rail {
                at: 1100,
                width: 158,
                gap: 16,
            },
            a.upcast_ref(),
            Some(b.upcast_ref()),
        )
    }
}
