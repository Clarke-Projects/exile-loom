//! Central portrait furniture, separate from the allocatable passive graph.
use super::{Art, Projection};
use calc::campaign::{self, State};
use gtk::cairo::{Context, FontSlant, FontWeight, LinearGradient};
use gtk::gdk::Texture;
use gtk::prelude::*;
use gtk4 as gtk;
use std::cell::Cell;
use std::f64::consts::TAU;
use std::rc::Rc;

// Dec 17 owner capture, 2048 × 1536. Trace centres against the portrait
// (855, 800), radius 548. Keep the first 14 slots in legacy web order.
const SLOTS: [(f64, f64, &str); campaign::HUB_SLOTS] = [
    (1064., 261., ""),
    (1147., 297., ""),
    (1220., 349., ""),
    (1426., 745., ""),
    (1426., 839., "?"),
    (1220., 1245., "3"),
    (1146., 1290., ""),
    (1064., 1329., ""),
    (729., 1357., "1"),
    (666., 1339., "2"),
    (604., 1312., ""),
    (545., 1280., "2"),
    (490., 1240., "2"),
    (438., 1195., "2"),
    (284., 839., ""),
    (284., 745., ""),
];
const CENTRE: (f64, f64) = (855., 800.);
const REF_RADIUS: f64 = 548.;

thread_local! {
    static HUB_FRAME: (Texture, Texture) = (
        texture(include_bytes!("../../../assets/passive-tree/hub-frame.webp"), 2200),
        texture(include_bytes!("../../../assets/passive-tree/hub-active.webp"), 2200)
    );
    static INFERNALIST: Texture =
        texture(include_bytes!("../../../assets/passive-tree/hub-infernalist.webp"), 1500);
}
fn texture(data: &'static [u8], side: i32) -> Texture {
    let stream = gtk::gio::MemoryInputStream::from_bytes(&gtk::glib::Bytes::from_static(data));
    let image = gtk::gdk_pixbuf::Pixbuf::from_stream_at_scale(
        &stream,
        side,
        side,
        true,
        None::<&gtk::gio::Cancellable>,
    )
    .expect("bundled PoE2 centre sprite");
    Texture::for_pixbuf(&image)
}

#[derive(Clone, Copy, PartialEq, Eq, Default)]
enum Marker {
    #[default]
    Unmatched,
    Unrecorded,
    Unclaimed,
    Claimed,
}
#[derive(Clone)]
pub(crate) struct HubAccess {
    pub store: Rc<builds::Store>,
    pub build: builds::Build,
    pub changed: crate::campaign_view::Changed,
}
#[derive(Clone)]
pub(super) struct Hub {
    width: f64,
    portrait: Option<Texture>,
    socket: Option<Texture>,
    lit_socket: Option<Texture>,
    access: Option<HubAccess>,
    states: Rc<Cell<[Marker; campaign::HUB_SLOTS]>>,
}
impl Hub {
    pub fn new(art: &Art, key: &str, width: f64, access: Option<HubAccess>) -> Self {
        let socket = |name| {
            let [x, y, w, h] = art.rect("frame", name)?;
            Some(Texture::for_pixbuf(
                &art.images.get("frame")?.new_subpixbuf(x, y, w, h),
            ))
        };
        let hub = Self {
            width,
            portrait: if key == "Witch1" {
                Some(INFERNALIST.with(Clone::clone))
            } else {
                art.images.get(key).map(Texture::for_pixbuf)
            },
            socket: socket("frame:AscendancyFrameNotableUnallocated"),
            lit_socket: socket("frame:AscendancyFrameNotableAllocated"),
            access,
            states: Rc::new(Cell::new([Marker::Unmatched; campaign::HUB_SLOTS])),
        };
        hub.reload();
        hub
    }
    pub fn reload(&self) {
        let mut states = [Marker::Unmatched; campaign::HUB_SLOTS];
        if let Some(a) = self.access.as_ref()
            && let Ok((_, doc)) = crate::campaign_view::loaded(&a.store, &a.build)
            && let (Ok(links), Ok(report)) =
                (campaign::marker_links(&doc), campaign::evaluate(&doc))
        {
            for (slot, id) in links {
                if let Some(row) = report.rows.iter().find(|r| r.id == id) {
                    states[slot] = match row.state {
                        State::Unknown => Marker::Unrecorded,
                        State::Unclaimed => Marker::Unclaimed,
                        State::Claimed(_) => Marker::Claimed,
                    };
                }
            }
        }
        self.states.set(states);
    }
    pub fn width(&self) -> f64 {
        self.width
    }
    fn rect(cx: f64, cy: f64, r: f64) -> gtk::graphene::Rect {
        gtk::graphene::Rect::new(
            (cx - r) as f32,
            (cy - r) as f32,
            (2. * r) as f32,
            (2. * r) as f32,
        )
    }
    fn slots(&self, p: Projection) -> impl Iterator<Item = (usize, f64, f64, f64)> {
        let (x, y) = p.to_screen(0., 0.);
        let r = p.z * self.width / 2.;
        let sr = (r * 0.052).clamp(7., 32.);
        SLOTS
            .iter()
            .enumerate()
            .filter_map(move |(i, &(sx, sy, _))| {
                let px = x + (sx - CENTRE.0) * r / REF_RADIUS;
                let py = y + (sy - CENTRE.1) * r / REF_RADIUS;
                (r >= 72. && px >= sr && px <= p.w - sr && py >= sr && py <= p.h - sr)
                    .then_some((i, px, py, sr))
            })
    }
    pub fn hit(&self, p: Projection, x: f64, y: f64) -> Option<usize> {
        self.slots(p)
            .find(|&(_, cx, cy, r)| (x - cx).hypot(y - cy) <= r)
            .map(|(i, ..)| i)
    }
    pub fn background(&self, target: &gtk::Snapshot, p: Projection) {
        let (x, y) = p.to_screen(0., 0.);
        let r = p.z * self.width / 2.;
        let clip = r * 4008. / 3000.;
        if r < 0.7 || x + clip < 0. || x - clip > p.w || y + clip < 0. || y - clip > p.h {
            return;
        }
        let rect = Self::rect(x, y, r);
        target.push_rounded_clip(&gtk::gsk::RoundedRect::from_rect(rect, r as f32));
        target.append_color(&gtk::gdk::RGBA::new(0.055, 0.043, 0.037, 1.), &rect);
        if let Some(art) = &self.portrait {
            target.append_texture(art, &rect);
        }
        target.pop();

        let ring = Self::rect(x, y, r * 4008. / 3000.);
        HUB_FRAME.with(|images| {
            target.append_texture(&images.1, &ring);
            target.append_texture(&images.0, &ring);
        });
    }
    pub fn foreground(&self, t: &gtk::Snapshot, p: Projection, hover: Option<usize>) {
        let states = self.states.get();
        for (i, x, y, r) in self.slots(p) {
            let claimed = states[i] == Marker::Claimed;
            let highlight = hover == Some(i);
            let rect = Self::rect(x, y, r);
            t.push_rounded_clip(&gtk::gsk::RoundedRect::from_rect(rect, r as f32));
            let base = t.append_cairo(&rect);
            let fill = LinearGradient::new(x, y - r, x, y + r);
            fill.add_color_stop_rgb(0., 0.26, 0.219, 0.151);
            fill.add_color_stop_rgb(0.5, 0.119, 0.101, 0.072);
            fill.add_color_stop_rgb(1., 0.054, 0.043, 0.030);
            let _ = base.set_source(&fill);
            let _ = base.paint();
            if let Some(socket) = if claimed || highlight {
                &self.lit_socket
            } else {
                &self.socket
            } {
                t.append_texture(socket, &rect);
            }
            t.pop();
            let c = t.append_cairo(&Self::rect(x, y, r + 3.));
            if highlight {
                c.set_line_width(1.4);
                c.set_source_rgb(0.75, 0.92, 0.92);
                c.arc(x, y, r + 1.4, 0., TAU);
                let _ = c.stroke();
            }
            let glyph = SLOTS[i].2;
            if glyph.is_empty() {
                let tone = match states[i] {
                    Marker::Unmatched => (0.53, 0.46, 0.34),
                    Marker::Unclaimed => (0.46, 0.42, 0.34),
                    Marker::Unrecorded => (0.64, 0.78, 0.74),
                    Marker::Claimed => (0.99, 0.84, 0.47),
                };
                gem(&c, x, y, r, tone);
            } else {
                c.select_font_face("Serif", FontSlant::Normal, FontWeight::Bold);
                c.set_font_size(r * 1.12);
                if let Ok(e) = c.text_extents(glyph) {
                    let gx = x - e.width() / 2. - e.x_bearing();
                    let gy = y - e.height() / 2. - e.y_bearing();
                    c.move_to(gx + 0.6, gy + 0.8);
                    c.set_source_rgb(0.08, 0.06, 0.035);
                    let _ = c.show_text(glyph);
                    c.move_to(gx, gy);
                    c.set_source_rgb(0.91, 0.81, 0.60);
                    let _ = c.show_text(glyph);
                }
            }
        }
    }
}
fn gem(c: &Context, x: f64, y: f64, r: f64, (red, g, b): (f64, f64, f64)) {
    c.move_to(x, y - r * 0.37);
    c.line_to(x + r * 0.26, y);
    c.line_to(x, y + r * 0.36);
    c.line_to(x - r * 0.26, y);
    c.close_path();
    c.set_source_rgb(red, g, b);
    let _ = c.fill_preserve();
    c.set_line_width(0.85);
    c.set_source_rgb(red * 0.58, g * 0.58, b * 0.58);
    let _ = c.stroke();
}

impl Hub {
    pub fn inspect(&self, parent: &impl IsA<gtk::Widget>, initial: usize, redraw: Rc<dyn Fn()>) {
        let w = gtk::Window::builder()
            .title("Campaign reward socket")
            .modal(true)
            .default_width(430)
            .build();
        if let Some(root) = parent.root().and_then(|r| r.downcast::<gtk::Window>().ok()) {
            w.set_transient_for(Some(&root));
            w.set_destroy_with_parent(true);
        }
        let b = crate::content();
        b.append(&crate::heading("Campaign reward socket"));
        let labels = SLOTS
            .iter()
            .enumerate()
            .map(|(i, s)| {
                if s.2.is_empty() {
                    format!("Socket {}", i + 1)
                } else {
                    format!("Socket {} · {}", i + 1, s.2)
                }
            })
            .collect::<Vec<_>>();
        let names = labels.iter().map(String::as_str).collect::<Vec<_>>();
        let slot = gtk::DropDown::from_strings(&names);
        slot.set_widget_name("campaign-hub-slot");
        slot.set_selected(initial as u32);
        slot.update_property(&[gtk::accessible::Property::Label("Campaign socket")]);
        b.append(&slot);
        b.append(&crate::label("A socket’s position or glyph does not identify a reward or grant any points. Match it using the in-game tooltip."));
        let detail = crate::vertical(8);
        b.append(&detail);
        let done = gtk::Button::with_label("Done");
        done.connect_clicked({
            let w = w.downgrade();
            move |_| {
                if let Some(w) = w.upgrade() {
                    w.close();
                }
            }
        });
        b.append(&done);
        let paint: Rc<dyn Fn(&gtk::DropDown)> = {
            let (hub, host) = (self.clone(), detail.downgrade());
            Rc::new(move |slot| {
                let Some(host) = host.upgrade() else {
                    return;
                };
                while let Some(c) = host.first_child() {
                    host.remove(&c);
                }
                let Some(a) = hub.access.as_ref() else {
                    host.append(&crate::label(
                        "No campaign checklist is attached to this preview.",
                    ));
                    return;
                };
                let Ok((rev, doc)) = crate::campaign_view::loaded(&a.store, &a.build) else {
                    host.append(&crate::label("Saved checklist could not be opened safely."));
                    return;
                };
                let Ok(report) = campaign::evaluate(&doc) else {
                    return;
                };
                let links = campaign::marker_links(&doc).unwrap_or_default();
                let i = slot.selected() as usize;
                let current = links.get(&i).copied();
                let rows = report
                    .rows
                    .into_iter()
                    .filter(|r| !links.iter().any(|(&n, &id)| n != i && id == r.id))
                    .collect::<Vec<_>>();
                let editable = crate::campaign_view::can_edit(&a.build);
                let mut choices = vec!["Unmatched".to_owned()];
                choices.extend(rows.iter().map(|r| format!("{} · {}", r.name, r.location)));
                let reward = gtk::DropDown::from_strings(
                    &choices.iter().map(String::as_str).collect::<Vec<_>>(),
                );
                reward.set_widget_name("campaign-hub-reward");
                reward.set_selected(
                    current
                        .and_then(|id| rows.iter().position(|r| r.id == id))
                        .map_or(0, |i| i as u32 + 1),
                );
                reward.set_sensitive(editable);
                reward.update_property(&[gtk::accessible::Property::Label(
                    "Reward named by the in-game tooltip",
                )]);
                host.append(&reward);
                let status = crate::label("");
                status.set_text(if editable {"Linking a reward does not change its claim. Record a claim on the Campaign rewards tab."}
                    else {"The bundled example or reference does not record character claims. Open a local character build to match sockets."});
                if let Some(id) = current
                    && let Some(row) = rows.iter().find(|r| r.id == id)
                {
                    let state = match row.state {
                        State::Unknown => "Not recorded",
                        State::Unclaimed => "Not claimed",
                        State::Claimed(_) => row.label.unwrap_or("Claimed"),
                    };
                    host.append(&crate::label(state));
                }
                host.append(&status);
                if !editable {
                    return;
                }
                let save = gtk::Button::with_label("Save socket match");
                let (a, hub, redraw) = (a.clone(), hub.clone(), redraw.clone());
                let (status, reward, slot) =
                    (status.downgrade(), reward.downgrade(), slot.downgrade());
                save.connect_clicked(move |btn| {
                    let (Some(status), Some(reward), Some(_slot)) =
                        (status.upgrade(), reward.upgrade(), slot.upgrade())
                    else {
                        return;
                    };
                    let next = usize::try_from(reward.selected())
                        .ok()
                        .and_then(|j| j.checked_sub(1))
                        .and_then(|j| rows.get(j))
                        .map(|r| r.id);
                    let result = (|| -> Result<(), Box<dyn std::error::Error>> {
                        let proposed = campaign::link_marker(&doc, i, next)?;
                        if proposed != doc {
                            a.store.save_campaign(&a.build, rev, &proposed)?;
                            (a.changed)(&proposed);
                        }
                        Ok(())
                    })();
                    match result {
                        Ok(()) => {
                            hub.reload();
                            redraw();
                            status.set_text("Socket match saved. No claims changed.");
                            btn.set_sensitive(false);
                            reward.set_sensitive(false);
                        }
                        Err(e) => status.set_text(&format!("Not saved: {e}")),
                    }
                });
                host.append(&save);
            })
        };
        paint(&slot);
        slot.connect_selected_notify(move |s| paint(s));
        w.set_child(Some(&b));
        w.present();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn hub_socket_positions_round_trip_and_hide_at_overview_zoom() {
        let hub = Hub {
            width: 3000.,
            portrait: None,
            socket: None,
            lit_socket: None,
            access: None,
            states: Default::default(),
        };
        let mut p = Projection {
            x: 0.,
            y: 0.,
            w: 1000.,
            h: 900.,
            z: 0.19,
        };
        let all = hub.slots(p).collect::<Vec<_>>();
        assert_eq!(all.len(), 16);
        assert!(all.iter().all(|&(i, x, y, _)| hub.hit(p, x, y) == Some(i)));
        assert_eq!(hub.hit(p, 500., 450.), None);
        p.z = 0.03;
        assert!(hub.slots(p).next().is_none());
    }
}
