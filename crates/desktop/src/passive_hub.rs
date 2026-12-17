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

#[path = "passive_hub/portraits.rs"]
mod portraits;
#[path = "passive_hub/rewards.rs"]
mod rewards;

pub(crate) fn profile_portrait(
    release: &std::path::Path,
    class: &str,
    ascendancy: &str,
) -> Option<&'static [u8]> {
    if ascendancy == "Infernalist" && class == "Witch" {
        return Some(include_bytes!("../../../assets/passive-tree/asc.webp"));
    }
    catalog::ascendancy_id(release, class, ascendancy)
        .ok()
        .flatten()
        .and_then(|id| portraits::bytes(&id))
        .or_else(|| portraits::bytes(class))
}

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
pub(super) const DIAMETER: f64 = 3000.;
pub(super) const RIM_RATIO: f64 = 4008. / 3000.;

thread_local! {
    static HUB_FRAME: (Texture, Texture) = (
        texture(include_bytes!("../../../assets/passive-tree/hub-frame.webp"), 2200),
        texture(include_bytes!("../../../assets/passive-tree/hub-active.webp"), 2200)
    );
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
    portrait: Texture,
    socket: Option<Texture>,
    lit_socket: Option<Texture>,
    quest_icons: [Option<Texture>; campaign::HUB_SLOTS],
    clan_icons: [Option<Texture>; 2],
    access: Option<HubAccess>,
    states: Rc<Cell<[Marker; campaign::HUB_SLOTS]>>,
    choices: Rc<Cell<[u8; campaign::HUB_SLOTS]>>,
}
impl Hub {
    pub fn new(
        art: &Art,
        release: &std::path::Path,
        class: &str,
        ascendancy: Option<&str>,
        access: Option<HubAccess>,
    ) -> Option<Self> {
        // IDs come from the pinned catalog. Never borrow another class's
        // portrait just to fill the centre if no artwork is available.
        let portrait = texture(portraits::bytes(ascendancy.unwrap_or(class))?, 1500);
        let socket = |name| {
            let [x, y, w, h] = art.rect("frame", name)?;
            Some(Texture::for_pixbuf(
                &art.images.get("frame")?.new_subpixbuf(x, y, w, h),
            ))
        };
        let hub = Self {
            portrait,
            socket: socket("frame:AscendancyFrameNotableUnallocated"),
            lit_socket: socket("frame:AscendancyFrameNotableAllocated"),
            quest_icons: std::array::from_fn(|slot| rewards::texture(release, slot)),
            clan_icons: rewards::clan_textures(release),
            access,
            states: Rc::new(Cell::new([Marker::Unmatched; campaign::HUB_SLOTS])),
            choices: Default::default(),
        };
        hub.reload();
        Some(hub)
    }
    pub fn reload(&self) {
        let mut states = [Marker::Unmatched; campaign::HUB_SLOTS];
        let mut choices = [0; campaign::HUB_SLOTS];
        for v in campaign::verified_hub_rewards() {
            states[v.slot] = Marker::Unrecorded;
        }
        if let Some(a) = self.access.as_ref()
            && let Ok((_, doc)) = crate::campaign_view::loaded(&a.store, &a.build)
            && let (Ok(links), Ok(report)) = (
                campaign::effective_hub_links(&doc),
                campaign::evaluate(&doc),
            )
        {
            for (slot, id) in links {
                if let Some(row) = report.rows.iter().find(|r| r.id == id) {
                    states[slot] = match row.state {
                        State::Unknown => Marker::Unrecorded,
                        State::Unclaimed => Marker::Unclaimed,
                        State::Claimed(id) => {
                            if let Some(record) = campaign::hub_reward(slot)
                                && record.options.len() > 1
                                && let Some(n) = record.options.iter().position(|o| o.id == id)
                            {
                                choices[slot] = (n + 1) as u8;
                            }
                            Marker::Claimed
                        }
                    };
                }
            }
        }
        self.states.set(states);
        self.choices.set(choices);
    }
    pub fn width(&self) -> f64 {
        DIAMETER
    }
    fn rect(cx: f64, cy: f64, r: f64) -> gtk::graphene::Rect {
        gtk::graphene::Rect::new(
            (cx - r) as f32,
            (cy - r) as f32,
            (2. * r) as f32,
            (2. * r) as f32,
        )
    }
    fn slots(p: Projection) -> impl Iterator<Item = (usize, f64, f64, f64)> {
        let (x, y) = p.to_screen(0., 0.);
        let r = p.z * DIAMETER / 2.;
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
        Self::slot_at(p, x, y)
    }
    fn slot_at(p: Projection, x: f64, y: f64) -> Option<usize> {
        Self::slots(p)
            .find(|&(_, cx, cy, r)| (x - cx).hypot(y - cy) <= r)
            .map(|(i, ..)| i)
    }
    pub fn background(&self, target: &gtk::Snapshot, p: Projection) {
        let (x, y) = p.to_screen(0., 0.);
        let r = p.z * DIAMETER / 2.;
        let clip = r * RIM_RATIO;
        if r < 0.7 || x + clip < 0. || x - clip > p.w || y + clip < 0. || y - clip > p.h {
            return;
        }
        let rect = Self::rect(x, y, r);
        target.push_rounded_clip(&gtk::gsk::RoundedRect::from_rect(rect, r as f32));
        target.append_color(&gtk::gdk::RGBA::new(0.055, 0.043, 0.037, 1.), &rect);
        target.append_texture(&self.portrait, &rect);
        target.pop();

        let ring = Self::rect(x, y, r * RIM_RATIO);
        HUB_FRAME.with(|images| {
            target.append_texture(&images.1, &ring);
            target.append_texture(&images.0, &ring);
        });
    }
    /// Draw on the canvas surface, not a second GtkTooltip or an overlay
    /// that changes GTK allocation during hover-to-modal input.
    pub fn paint_tooltip(
        &self,
        widget: &impl IsA<gtk::Widget>,
        t: &gtk::Snapshot,
        p: Projection,
        slot: usize,
    ) {
        let Some(reward) = campaign::hub_reward(slot) else {
            return;
        };
        let Some((_, x, y, r)) = Self::slots(p).find(|&(i, ..)| i == slot) else {
            return;
        };
        let max_width = (p.w - 32.).min(365.).max(60.) as i32;
        let layout = |text: &str, font: &str| {
            let l = widget.create_pango_layout(Some(text));
            l.set_font_description(Some(&gtk::pango::FontDescription::from_string(font)));
            l.set_width((max_width - 22) * gtk::pango::SCALE);
            l.set_wrap(gtk::pango::WrapMode::WordChar);
            l
        };
        let title = layout(reward_title(reward), "Serif Bold 12");
        let choices = reward
            .options
            .iter()
            .enumerate()
            .map(|(i, o)| {
                let text = o.lines.join("\n");
                let text = if reward.options.len() > 1 {
                    if let Some(name) = choice_name(&o.id) {
                        format!("{name}\n{text}")
                    } else {
                        format!("{}  {}", i + 1, text)
                    }
                } else {
                    text
                };
                layout(&text, "Sans 10")
            })
            .collect::<Vec<_>>();
        let state = layout(
            match self.states.get()[slot] {
                Marker::Claimed => "Claim recorded",
                Marker::Unclaimed => "Not claimed",
                _ => "Claim not recorded",
            },
            "Sans 9",
        );
        let width = (std::iter::once(&title)
            .chain(&choices)
            .chain(std::iter::once(&state))
            .map(|l| l.pixel_size().0)
            .max()
            .unwrap_or(0)
            + 22)
            .max(167)
            .min(max_width) as f64;
        let height = (title.pixel_size().1
            + 28
            + state.pixel_size().1
            + choices.iter().map(|l| l.pixel_size().1 + 4).sum::<i32>())
            as f64;
        let left = (x + r + 8.).clamp(4., (p.w - width - 5.).max(4.));
        let top = (y - height / 2.).clamp(4., (p.h - height - 5.).max(4.));
        let rect = gtk::graphene::Rect::new(left as f32, top as f32, width as f32, height as f32);
        t.append_color(&gtk::gdk::RGBA::new(0.44, 0.36, 0.23, 1.), &rect);
        let inside = gtk::graphene::Rect::new(
            (left + 1.) as f32,
            (top + 1.) as f32,
            (width - 2.) as f32,
            (height - 2.) as f32,
        );
        t.append_color(&gtk::gdk::RGBA::new(0.073, 0.069, 0.052, 0.99), &inside);
        let mut line = top + 7.;
        let paint = |l: &gtk::pango::Layout, line: f64, color: gtk::gdk::RGBA| {
            t.save();
            t.translate(&gtk::graphene::Point::new((left + 10.) as f32, line as f32));
            t.append_layout(l, &color);
            t.restore();
        };
        paint(&title, line, gtk::gdk::RGBA::new(0.94, 0.87, 0.72, 1.));
        line += f64::from(title.pixel_size().1) + 7.;
        for (i, c) in choices.iter().enumerate() {
            if self.choices.get()[slot] as usize == i + 1 {
                t.append_color(
                    &gtk::gdk::RGBA::new(0.23, 0.19, 0.12, 1.),
                    &gtk::graphene::Rect::new(
                        (left + 6.) as f32,
                        line as f32,
                        (width - 12.) as f32,
                        (c.pixel_size().1 + 2) as f32,
                    ),
                );
            }
            paint(c, line, gtk::gdk::RGBA::new(0.76, 0.72, 1., 1.));
            line += f64::from(c.pixel_size().1) + 4.;
        }
        paint(&state, line + 1., gtk::gdk::RGBA::new(0.75, 0.79, 0.72, 1.));
    }
    pub fn foreground(&self, t: &gtk::Snapshot, p: Projection, hover: Option<usize>) {
        let states = self.states.get();
        for (i, x, y, r) in Self::slots(p) {
            let clan = i == rewards::CLAN_SLOT;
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
            if let Some(socket) = if (claimed && !clan) || highlight {
                &self.lit_socket
            } else {
                &self.socket
            } {
                t.append_texture(socket, &rect);
            }
            let selected = self.choices.get()[i];
            let icon = self.quest_icons[i].as_ref();
            if clan {
                for (n, texture) in self.clan_icons.iter().enumerate() {
                    let Some(texture) = texture else { continue };
                    let at = x + if n == 0 { -r * 0.41 } else { r * 0.41 };
                    let active = usize::from(selected) == n + 1;
                    if active {
                        t.append_color(
                            &gtk::gdk::RGBA::new(0.9, 0.69, 0.3, 0.32),
                            &Self::rect(at, y, r * 0.39),
                        );
                    }
                    t.push_opacity(if active { 1. } else { 0.56 });
                    t.append_texture(texture, &Self::rect(at, y, r * 0.39));
                    t.pop();
                }
            } else if let Some(icon) = icon {
                let edge = (r * 1.48).min(f64::from(icon.width().max(icon.height())));
                let scale = edge / f64::from(icon.width().max(icon.height()));
                let width = f64::from(icon.width()) * scale;
                let height = f64::from(icon.height()) * scale;
                let bounds = gtk::graphene::Rect::new(
                    (x - width / 2.) as f32,
                    (y - height / 2.) as f32,
                    width as f32,
                    height as f32,
                );
                t.append_texture(icon, &bounds);
            }
            t.pop();
            let c = t.append_cairo(&Self::rect(x, y, r + 3.));
            if highlight {
                c.set_line_width(1.4);
                c.set_source_rgb(0.75, 0.92, 0.92);
                c.arc(x, y, r + 1.4, 0., TAU);
                let _ = c.stroke();
            }
            let choice_number = selected.to_string();
            let glyph = if clan {
                ""
            } else if campaign::hub_reward(i).is_some() {
                if selected == 0 {
                    ""
                } else {
                    choice_number.as_str()
                }
            } else {
                SLOTS[i].2
            };
            if glyph.is_empty() && icon.is_none() && !clan {
                let tone = match states[i] {
                    Marker::Unmatched => (0.53, 0.46, 0.34),
                    Marker::Unclaimed => (0.46, 0.42, 0.34),
                    Marker::Unrecorded => (0.64, 0.78, 0.74),
                    Marker::Claimed => (0.99, 0.84, 0.47),
                };
                gem(&c, x, y, r, tone);
            } else if !glyph.is_empty() {
                // A recorded choice remains legible without covering the art.
                let (gx, gy) = if icon.is_some() {
                    let bx = x + r * 0.49;
                    let by = y + r * 0.49;
                    c.arc(bx, by, (r * 0.34).max(4.), 0., TAU);
                    c.set_source_rgb(0.09, 0.07, 0.04);
                    let _ = c.fill_preserve();
                    c.set_source_rgb(0.74, 0.58, 0.30);
                    c.set_line_width(0.8);
                    let _ = c.stroke();
                    (bx, by)
                } else {
                    (x, y)
                };
                c.select_font_face("Serif", FontSlant::Normal, FontWeight::Bold);
                c.set_font_size(if icon.is_some() {
                    (r * 0.52).max(7.)
                } else {
                    r * 1.12
                });
                if let Ok(e) = c.text_extents(glyph) {
                    let gx = gx - e.width() / 2. - e.x_bearing();
                    let gy = gy - e.height() / 2. - e.y_bearing();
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

fn choice_name(id: &str) -> Option<&'static str> {
    rewards::CLANS
        .iter()
        .find(|c| c.0 == id)
        .map(|c| c.1)
        .or(match id {
            "stone" => Some("Stone"),
            "veil" => Some("Veil"),
            "clarity" => Some("Clarity"),
            _ => None,
        })
}
fn reward_title(record: &campaign::HubReward) -> &str {
    if record.id == "draught" {
        "Venom Draught"
    } else {
        &record.title
    }
}

impl Hub {
    pub fn reward_details(&self, slot: usize) -> Option<gtk::Box> {
        let reward = campaign::hub_reward(slot)?;
        let panel = crate::vertical(5);
        panel.add_css_class("hub-reward-card");
        let title = crate::label(reward_title(reward));
        title.add_css_class("hub-reward-title");
        panel.append(&title);
        let count = reward.options.len();
        if slot == rewards::CLAN_SLOT {
            let cards = gtk::Box::new(gtk::Orientation::Horizontal, 7);
            cards.set_homogeneous(true);
            for (i, (id, name, _)) in rewards::CLANS.iter().enumerate() {
                let Some(opt) = reward.options.iter().find(|o| &o.id == id) else {
                    continue;
                };
                let card = crate::vertical(5);
                card.add_css_class("hub-reward-choice");
                let saved = self.choices.get()[slot] as usize == i + 1;
                if saved {
                    card.add_css_class("saved");
                }
                if let Some(image) = &self.clan_icons[i] {
                    let picture = gtk::Picture::for_paintable(image);
                    picture.set_size_request(44, 44);
                    picture.set_halign(gtk::Align::Center);
                    card.append(&picture);
                }
                card.append(&crate::label(name));
                card.append(&crate::label(&opt.lines.join("\n")));
                if saved {
                    card.append(&crate::label("Active choice"));
                }
                cards.append(&card);
            }
            panel.append(&cards);
        }
        for (i, opt) in reward
            .options
            .iter()
            .enumerate()
            .filter(|_| slot != rewards::CLAN_SLOT)
        {
            let row = gtk::Box::new(gtk::Orientation::Horizontal, 7);
            row.add_css_class("hub-reward-choice");
            if self.choices.get()[slot] as usize == i + 1 {
                row.add_css_class("saved");
            }
            if count > 1 {
                let number = crate::label(&(i + 1).to_string());
                number.set_valign(gtk::Align::Start);
                number.add_css_class("hub-choice-number");
                row.append(&number);
            }
            let effect = opt.lines.join("\n");
            let lines = crate::label(
                &choice_name(&opt.id)
                    .map_or_else(|| effect.clone(), |name| format!("{name}\n{effect}")),
            );
            lines.set_max_width_chars(55);
            lines.add_css_class("hub-reward-effect");
            row.append(&lines);
            panel.append(&row);
        }
        let status = crate::label(match self.states.get()[slot] {
            Marker::Claimed => "Claim recorded",
            Marker::Unclaimed => "Not claimed",
            _ => "Claim not recorded",
        });
        status.add_css_class("planner-note");
        panel.append(&status);
        Some(panel)
    }
    fn claim_controls(
        &self,
        host: &gtk::Box,
        record: &'static campaign::HubReward,
        display: &gtk::Box,
        redraw: Rc<dyn Fn()>,
    ) {
        let Some(access) = self.access.as_ref() else {
            return;
        };
        let Ok((_, doc)) = crate::campaign_view::loaded(&access.store, &access.build) else {
            host.append(&crate::label("Saved checklist could not be opened safely."));
            return;
        };
        let Ok(report) = campaign::evaluate(&doc) else {
            return;
        };
        let Some(row) = report.rows.iter().find(|r| r.id == record.id) else {
            return;
        };
        if !crate::campaign_view::can_edit(&access.build) {
            host.append(&crate::label(
                "This view shows the reward without modifying a character checklist.",
            ));
            return;
        }
        let choose: Box<dyn Fn() -> Option<u32>>;
        let initial = match row.state {
            State::Unknown => 0,
            State::Unclaimed => 1,
            State::Claimed(id) => record
                .options
                .iter()
                .position(|o| o.id == id)
                .map_or(0, |i| i as u32 + 2),
        };
        if matches!(record.id.as_str(), "clans" | "draught") {
            let group = crate::vertical(5);
            group.append(&crate::label("Choose one option, then save:"));
            let options = gtk::Box::new(gtk::Orientation::Horizontal, 8);
            let records = gtk::Box::new(gtk::Orientation::Horizontal, 8);
            let mut buttons = Vec::new();
            for (i, (id, name)) in [("unknown", "Not recorded"), ("unclaimed", "Not claimed")]
                .into_iter()
                .chain(
                    record
                        .options
                        .iter()
                        .map(|o| (o.id.as_str(), choice_name(&o.id).unwrap_or(o.id.as_str()))),
                )
                .enumerate()
            {
                let b = gtk::CheckButton::with_label(name);
                b.set_widget_name(&format!("campaign-hub-choice-{id}"));
                if let Some(first) = buttons.first() {
                    b.set_group(Some(first));
                }
                b.set_active(i as u32 == initial);
                if i < 2 {
                    records.append(&b);
                } else {
                    options.append(&b);
                }
                buttons.push(b);
            }
            group.append(&options);
            group.append(&records);
            host.append(&group);
            let buttons = buttons.iter().map(|b| b.downgrade()).collect::<Vec<_>>();
            choose = Box::new(move || {
                buttons
                    .iter()
                    .position(|b| b.upgrade().is_some_and(|b| b.is_active()))
                    .map(|i| i as u32)
            });
        } else {
            let mut choices = vec!["Not recorded".to_owned(), "Not claimed".to_owned()];
            choices.extend(record.options.iter().enumerate().map(|(i, _)| {
                if record.options.len() == 1 {
                    "Record as claimed".to_owned()
                } else {
                    format!("Record option {}", i + 1)
                }
            }));
            let dropdown = gtk::DropDown::from_strings(
                &choices.iter().map(String::as_str).collect::<Vec<_>>(),
            );
            dropdown.set_widget_name("campaign-hub-claim");
            dropdown.set_selected(initial);
            dropdown.update_property(&[gtk::accessible::Property::Label(
                "Record a campaign reward choice",
            )]);
            host.append(&dropdown);
            let dropdown = dropdown.downgrade();
            choose = Box::new(move || dropdown.upgrade().map(|q| q.selected()));
        }
        let status = crate::label(if record.unmodeled {
            "The choice is saved to the checklist; this reward’s effects are not all part of Exile Loom’s calculations."
        } else {
            "Saving here updates the same campaign checklist. No passive points are spent."
        });
        host.append(&status);
        let save = gtk::Button::with_label("Save reward choice");
        host.append(&save);
        let (hub, access, status) = (self.clone(), access.clone(), status.downgrade());
        let display = display.downgrade();
        save.connect_clicked(move |_| {
            let (Some(choice), Some(status)) = (choose(), status.upgrade()) else {
                return;
            };
            let state = match choice {
                0 => State::Unknown,
                1 => State::Unclaimed,
                n => {
                    let Some(o) = record.options.get((n - 2) as usize) else {
                        return;
                    };
                    State::Claimed(&o.id)
                }
            };
            let result = (|| -> Result<(), Box<dyn std::error::Error>> {
                let (revision, doc) = crate::campaign_view::loaded(&access.store, &access.build)?;
                let next = campaign::set(&doc, &record.id, state)?;
                if next != doc {
                    access.store.save_campaign(&access.build, revision, &next)?;
                    (access.changed)(&next);
                }
                Ok(())
            })();
            match result {
                Ok(()) => {
                    hub.reload();
                    redraw();
                    if let Some(view) = display.upgrade() {
                        while let Some(c) = view.first_child() {
                            view.remove(&c);
                        }
                        if let Some(card) = hub.reward_details(record.slot) {
                            view.append(&card);
                        }
                    }
                    status.set_text("Reward choice saved to Campaign rewards.");
                }
                Err(e) => status.set_text(&format!("Not saved: {e}")),
            }
        });
    }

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
                if let Some(record) = campaign::hub_reward(i) {
                    format!("Socket {} · {}", i + 1, reward_title(record))
                } else if s.2.is_empty() {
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
        b.append(&crate::label("Verified rewards show the in-game choices. For an unmatched socket, use the tooltip from the game. Viewing a reward never claims it."));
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
                let i = slot.selected() as usize;
                if let Some(record) = campaign::hub_reward(i) {
                    let display = crate::vertical(0);
                    display.append(&hub.reward_details(i).expect("known reward"));
                    host.append(&display);
                    hub.claim_controls(&host, record, &display, redraw.clone());
                    return;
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
                let effective = campaign::effective_hub_links(&doc).unwrap_or_default();
                let current = effective.get(&i).copied();
                let rows = report
                    .rows
                    .into_iter()
                    .filter(|r| {
                        !campaign::verified_hub_rewards()
                            .iter()
                            .any(|verified| verified.id == r.id)
                            && !links.iter().any(|(&n, &id)| n != i && id == r.id)
                    })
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
    #[ignore = "requires GTK display"]
    fn native_exclusive_hub_choices_switch_in_place_only_on_save() {
        gtk::init().unwrap();
        let db = Rc::new(builds::Store::memory().unwrap());
        let build = db.create("Hub QA", "Witch", "Infernalist", false).unwrap();
        let release = catalog::default_release();
        let hub = Hub::new(
            &Art::new(),
            &release,
            "Witch",
            Some("Witch1"),
            Some(HubAccess {
                store: db.clone(),
                build: build.clone(),
                changed: Rc::new(|_| {}),
            }),
        )
        .unwrap();
        assert!(hub.clan_icons.iter().all(Option::is_some));
        fn lookup(root: &gtk::Widget, name: &str) -> Option<gtk::CheckButton> {
            if root.widget_name() == name {
                return root.clone().downcast().ok();
            }
            let mut cursor = root.first_child();
            while let Some(w) = cursor {
                if let Some(b) = lookup(&w, name) {
                    return Some(b);
                }
                cursor = w.next_sibling();
            }
            None
        }
        assert!(db.load_campaign(build.id).unwrap().is_none());
        for (slot, expected) in [
            (3, ["kabala", "sun", "kabala"]),
            (5, ["veil", "clarity", "stone"]),
        ] {
            let record = campaign::hub_reward(slot).unwrap();
            let controls = crate::vertical(5);
            let cards = crate::vertical(5);
            hub.claim_controls(&controls, record, &cards, Rc::new(|| {}));
            let btn = controls
                .last_child()
                .unwrap()
                .downcast::<gtk::Button>()
                .unwrap();
            for id in expected {
                let b =
                    lookup(controls.upcast_ref(), &format!("campaign-hub-choice-{id}")).unwrap();
                let before = db.load_campaign(build.id).unwrap();
                b.set_active(true);
                assert_eq!(db.load_campaign(build.id).unwrap(), before);
                for opt in &record.options {
                    assert_eq!(
                        lookup(
                            controls.upcast_ref(),
                            &format!("campaign-hub-choice-{}", opt.id)
                        )
                        .unwrap()
                        .is_active(),
                        opt.id == id
                    );
                }
                btn.emit_clicked();
                let (_, saved) = db.load_campaign(build.id).unwrap().unwrap();
                assert_eq!(
                    campaign::evaluate(&saved)
                        .unwrap()
                        .rows
                        .iter()
                        .find(|r| r.id == record.id)
                        .unwrap()
                        .state,
                    State::Claimed(id)
                );
                assert!(btn.is_sensitive());
            }
        }
        assert_eq!(db.list().unwrap().len(), 2);
        assert!(db.load_route(build.id).unwrap().is_none());

        // Access-free Overview previews must not expose claim actions.
        let preview = Hub::new(&Art::new(), &release, "Witch", Some("Witch1"), None).unwrap();
        let controls = crate::vertical(5);
        preview.claim_controls(
            &controls,
            campaign::hub_reward(3).unwrap(),
            &controls,
            Rc::new(|| {}),
        );
        assert!(controls.first_child().is_none());
        assert_eq!(preview.choices.get()[3], 0);
    }
    #[test]
    fn hub_socket_positions_round_trip_and_hide_at_overview_zoom() {
        let mut p = Projection {
            x: 0.,
            y: 0.,
            w: 1000.,
            h: 900.,
            z: 0.19,
        };
        let all = Hub::slots(p).collect::<Vec<_>>();
        assert_eq!(all.len(), 16);
        assert!(
            all.iter()
                .all(|&(i, x, y, _)| Hub::slot_at(p, x, y) == Some(i))
        );
        assert_eq!(Hub::slot_at(p, 500., 450.), None);
        p.z = 0.03;
        assert!(Hub::slots(p).next().is_none());
    }
}

#[cfg(test)]
mod art_tests {
    use super::*;
    #[test]
    fn exact_artwork_covers_all_pinned_build_choices() {
        let release = catalog::default_release();
        for (class, choices) in builds::CLASSES_BY_NAME.iter() {
            assert!(portraits::bytes(class).is_some(), "{class} base portrait");
            for choice in choices {
                let key = catalog::ascendancy_id(&release, class, choice)
                    .unwrap()
                    .unwrap();
                assert!(
                    portraits::bytes(&key).is_some(),
                    "{class} / {choice} ({key})"
                );
            }
        }
        assert!(portraits::bytes("Unknown").is_none());
    }
}
