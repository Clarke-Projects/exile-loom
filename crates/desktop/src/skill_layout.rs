//! Small height-for-width layout for the gem browser. GTK FlowBox's
//! heterogeneous minimums can emit size warnings when resizing mixed cards.
use gtk::glib;
use gtk::prelude::*;
use gtk::subclass::prelude::*;
use gtk4 as gtk;
use std::cell::Cell;

#[derive(Clone, Copy, Default)]
enum Mode {
    #[default]
    Wrap,
    Grid(usize),
}
#[derive(Clone, Copy)]
struct At {
    x: i32,
    y: i32,
    w: i32,
    h: i32,
}
mod imp {
    use super::*;
    #[derive(Default)]
    pub struct Rows {
        pub(super) mode: Cell<Mode>,
        pub(super) right: Cell<bool>,
    }
    #[glib::object_subclass]
    impl ObjectSubclass for Rows {
        const NAME: &'static str = "DemonMagusSkillRows";
        type Type = super::Rows;
        type ParentType = gtk::Widget;
    }
    impl ObjectImpl for Rows {
        fn dispose(&self) {
            while let Some(w) = self.obj().first_child() {
                w.unparent();
            }
        }
    }
    impl WidgetImpl for Rows {
        fn request_mode(&self) -> gtk::SizeRequestMode {
            gtk::SizeRequestMode::HeightForWidth
        }
        fn measure(&self, ori: gtk::Orientation, width: i32) -> (i32, i32, i32, i32) {
            let kids = children(&self.obj());
            if ori == gtk::Orientation::Horizontal {
                let lens = kids.iter().map(|w| w.measure(ori, -1)).collect::<Vec<_>>();
                let min = lens.iter().map(|r| r.0).max().unwrap_or(0);
                let nat = match self.mode.get() {
                    Mode::Wrap => {
                        lens.iter().map(|r| r.1).sum::<i32>()
                            + 6 * lens.len().saturating_sub(1) as i32
                    }
                    Mode::Grid(c) => {
                        lens.iter().map(|r| r.1.max(145)).max().unwrap_or(0)
                            * (c.min(lens.len()) as i32)
                            + 6 * (c.min(lens.len()).saturating_sub(1) as i32)
                    }
                };
                (min, nat.max(min), -1, -1)
            } else {
                let (_, height) = positions(&kids, self.mode.get(), width, self.right.get());
                (height, height, -1, -1)
            }
        }
        fn size_allocate(&self, w: i32, _: i32, _: i32) {
            let kids = children(&self.obj());
            let (places, _) = positions(&kids, self.mode.get(), w, self.right.get());
            for (child, p) in kids.iter().zip(places) {
                let tr = gtk::gsk::Transform::new()
                    .translate(&gtk::graphene::Point::new(p.x as f32, p.y as f32));
                child.allocate(p.w, p.h, -1, Some(tr));
            }
        }
        fn snapshot(&self, s: &gtk::Snapshot) {
            let this = self.obj();
            for w in children(&this) {
                this.snapshot_child(&w, s);
            }
        }
    }
}
glib::wrapper! {
    pub struct Rows(ObjectSubclass<imp::Rows>)
        @extends gtk::Widget, @implements gtk::Accessible, gtk::Buildable, gtk::ConstraintTarget;
}
fn children(row: &Rows) -> Vec<gtk::Widget> {
    let mut list = Vec::new();
    let mut n = row.first_child();
    while let Some(w) = n {
        n = w.next_sibling();
        if w.is_visible() {
            list.push(w);
        }
    }
    list
}
fn positions(kids: &[gtk::Widget], mode: Mode, width: i32, right: bool) -> (Vec<At>, i32) {
    if kids.is_empty() {
        return (Vec::new(), 0);
    }
    let gap = 6;
    let dims = kids
        .iter()
        .map(|w| w.measure(gtk::Orientation::Horizontal, -1))
        .collect::<Vec<_>>();
    let min = dims.iter().map(|x| x.0).max().unwrap_or(1);
    let width = if width < 0 {
        700.max(min)
    } else {
        width.max(min)
    };
    let heights = |i: usize, w| kids[i].measure(gtk::Orientation::Vertical, w).1;
    let mut places = Vec::with_capacity(kids.len());
    let mut y = 0;
    match mode {
        Mode::Grid(max) => {
            let cols = (((width + gap) / (min.max(130) + gap)).max(1) as usize)
                .min(max)
                .min(kids.len());
            let slot = (width + gap) / cols as i32;
            let w = slot - gap;
            for start in (0..kids.len()).step_by(cols) {
                let end = (start + cols).min(kids.len());
                let h = (start..end).map(|i| heights(i, w)).max().unwrap_or(0);
                for i in start..end {
                    places.push(At {
                        x: (i - start) as i32 * slot,
                        y,
                        w,
                        h,
                    });
                }
                y += h + gap;
            }
        }
        Mode::Wrap => {
            let mut start = 0;
            while start < kids.len() {
                let (mut length, mut h, mut end) = (0, 0, start);
                while end < kids.len() {
                    let w = dims[end].1.min(width).max(dims[end].0);
                    let extra = if end == start { 0 } else { gap };
                    if end > start && length + extra + w > width {
                        break;
                    }
                    length += extra + w;
                    h = h.max(heights(end, w));
                    end += 1;
                }
                let mut x = if right { width - length } else { 0 };
                for (i, d) in dims.iter().enumerate().take(end).skip(start) {
                    let w = d.1.min(width).max(d.0);
                    let own = heights(i, w);
                    places.push(At {
                        x,
                        y: y + (h - own) / 2,
                        w,
                        h: own,
                    });
                    x += w + gap;
                }
                y += h + gap;
                start = end;
            }
        }
    }
    (places, (y - gap).max(0))
}
impl Rows {
    fn new(mode: Mode, right: bool) -> Self {
        let w: Self = glib::Object::new();
        w.imp().mode.set(mode);
        w.imp().right.set(right);
        w.set_hexpand(true);
        w
    }
    pub(super) fn wrap(right: bool) -> Self {
        Self::new(Mode::Wrap, right)
    }
    pub(super) fn grid(cols: usize) -> Self {
        Self::new(Mode::Grid(cols), false)
    }
    pub(super) fn add(&self, w: &impl IsA<gtk::Widget>) {
        w.set_parent(self);
    }
    pub(super) fn clear(&self) {
        while let Some(w) = self.first_child() {
            w.unparent();
        }
    }
}
