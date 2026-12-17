//! Central portrait furniture, separate from the allocatable passive graph.
use super::{Art, Projection};
use calc::campaign::{self, State};
use gtk::cairo::{FontSlant, FontWeight, LinearGradient};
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
    (1426., 839., ""),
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
    static HUB_FRAME: [Option<Texture>; 2] = [
        checked_texture("rim illumination", include_bytes!("../../../assets/passive-tree/hub-active.webp"), 2200),
        checked_texture("hub frame", include_bytes!("../../../assets/passive-tree/hub-frame.webp"), 2200),
    ];
}

fn texture(data: &'static [u8], side: i32) -> Result<Texture, gtk::glib::Error> {
    let stream = gtk::gio::MemoryInputStream::from_bytes(&gtk::glib::Bytes::from_static(data));
    gtk::gdk_pixbuf::Pixbuf::from_stream_at_scale(
        &stream,
        side,
        side,
        true,
        None::<&gtk::gio::Cancellable>,
    )
    .map(|image| Texture::for_pixbuf(&image))
}
fn checked_texture(role: &str, data: &'static [u8], side: i32) -> Option<Texture> {
    texture(data, side)
        .inspect_err(|e| {
            eprintln!("Exile Loom hub: {role} could not decode ({e}); rewards remain available.")
        })
        .ok()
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
    portrait: Option<Texture>,
    socket: Option<Texture>,
    lit_socket: Option<Texture>,
    quest_icons: [rewards::SocketArt; campaign::HUB_SLOTS],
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
        let id = ascendancy.unwrap_or(class);
        let portrait = checked_texture(id, portraits::bytes(id)?, 1500);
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
            quest_icons: rewards::socket_textures(),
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
    pub fn degraded(&self) -> bool {
        self.portrait.is_none()
            || self.quest_icons.iter().any(|icon| !icon.complete())
            || HUB_FRAME.with(|images| images.iter().any(Option::is_none))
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
        if let Some(portrait) = &self.portrait {
            target.append_texture(portrait, &rect);
        }
        target.pop();

        let ring = Self::rect(x, y, r * RIM_RATIO);
        HUB_FRAME.with(|images| {
            for texture in images.iter().flatten() {
                target.append_texture(texture, &ring);
            }
            if images[1].is_none() {
                let cairo = target.append_cairo(&ring);
                cairo.set_source_rgb(0.45, 0.33, 0.17);
                cairo.set_line_width((r * 0.012).clamp(1.0, 4.0));
                cairo.arc(x, y, r * 1.04, 0., TAU);
                let _ = cairo.stroke();
            }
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
            let icon = self.quest_icons[i].texture(claimed, selected);
            if let Some(image) = icon {
                // Keep the original sprite's transparent margins.
                t.append_texture(image, &rect);
            }
            t.pop();
            let c = t.append_cairo(&Self::rect(x, y, r + 3.));
            if highlight {
                c.set_line_width(1.4);
                c.set_source_rgb(0.75, 0.92, 0.92);
                c.arc(x, y, r + 1.4, 0., TAU);
                let _ = c.stroke();
            }
            if icon.is_none() {
                // Plain visual fallback, not artwork for a different reward.
                c.set_line_width(1.2);
                if claimed {
                    c.set_source_rgb(0.91, 0.81, 0.60);
                } else {
                    c.set_source_rgb(0.72, 0.68, 0.58);
                }
                c.arc(x, y, r - 1., 0., TAU);
                let _ = c.stroke();
                let glyph = (i + 1).to_string();
                c.select_font_face("Serif", FontSlant::Normal, FontWeight::Bold);
                c.set_font_size((r * 0.9).max(8.));
                if let Ok(e) = c.text_extents(&glyph) {
                    c.move_to(
                        x - e.width() / 2. - e.x_bearing(),
                        y - e.height() / 2. - e.y_bearing(),
                    );
                    let _ = c.show_text(&glyph);
                }
            }
            if (!clan || icon.is_none()) && selected > 0 {
                // A recorded choice remains legible without covering the art.
                let bx = x + r * 0.49;
                let by = y + r * 0.49;
                c.arc(bx, by, (r * 0.34).max(4.), 0., TAU);
                c.set_source_rgb(0.09, 0.07, 0.04);
                let _ = c.fill_preserve();
                c.set_source_rgb(0.74, 0.58, 0.30);
                c.set_line_width(0.8);
                let _ = c.stroke();
                let glyph = selected.to_string();
                c.select_font_face("Serif", FontSlant::Normal, FontWeight::Bold);
                c.set_font_size((r * 0.52).max(7.));
                if let Ok(e) = c.text_extents(&glyph) {
                    let gx = bx - e.width() / 2. - e.x_bearing();
                    let gy = by - e.height() / 2. - e.y_bearing();
                    c.move_to(gx, gy);
                    c.set_source_rgb(0.91, 0.81, 0.60);
                    let _ = c.show_text(&glyph);
                }
            }
        }
    }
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
            "life" => Some("Life Flask"),
            "mana" => Some("Mana Flask"),
            "kaom" => Some("Kaom"),
            "rakiata" => Some("Rakiata"),
            "dex" => Some("Dexterity"),
            "int" => Some("Intelligence"),
            "str" => Some("Strength"),
            "res" => Some("Resistance"),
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
                    .filter(|_| reward.id == "draught")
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
            host.append(&crate::label(
                "Read-only preview. Open an editable build to record a reward.",
            ));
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
        if record.options.len() > 1 {
            let group = crate::vertical(5);
            group.append(&crate::label("Choose one option, then save:"));
            let options = gtk::FlowBox::builder()
                .selection_mode(gtk::SelectionMode::None)
                .column_spacing(8)
                .row_spacing(4)
                .max_children_per_line(3)
                .build();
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
                let label = if i < 2 {
                    name.to_owned()
                } else {
                    format!("{} · {name}", i - 1)
                };
                let b = gtk::CheckButton::with_label(&label);
                b.set_widget_name(&format!("campaign-hub-choice-{id}"));
                if let Some(first) = buttons.first() {
                    b.set_group(Some(first));
                }
                b.set_active(i as u32 == initial);
                if i < 2 {
                    records.append(&b);
                } else {
                    options.insert(&b, -1);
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

    pub fn inspect(
        &self,
        parent: &impl IsA<gtk::Widget>,
        fixed: Option<usize>,
        redraw: Rc<dyn Fn()>,
    ) {
        self.reload();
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
        b.append(&crate::label(
            "Each socket has a fixed reward. Only a saved choice changes your campaign checklist.",
        ));
        let detail = crate::vertical(8);
        let paint = {
            let (hub, host) = (self.clone(), detail.downgrade());
            move |i| {
                let Some(host) = host.upgrade() else { return };
                while let Some(c) = host.first_child() {
                    host.remove(&c);
                }
                if let (Some(record), Some(card)) = (campaign::hub_reward(i), hub.reward_details(i))
                {
                    let display = crate::vertical(0);
                    display.append(&card);
                    host.append(&display);
                    hub.claim_controls(&host, record, &display, redraw.clone());
                }
            }
        };
        if let Some(i) = fixed {
            paint(i);
        } else {
            // Keyboard-accessible browsing only. This never changes the
            // identity or position of a socket on the hub.
            let labels = campaign::verified_hub_rewards()
                .iter()
                .map(|r| format!("Socket {} · {}", r.slot + 1, reward_title(r)))
                .collect::<Vec<_>>();
            let names = labels.iter().map(String::as_str).collect::<Vec<_>>();
            let slot = gtk::DropDown::from_strings(&names);
            slot.set_widget_name("campaign-hub-slot");
            slot.update_property(&[gtk::accessible::Property::Label(
                "Browse fixed campaign sockets",
            )]);
            b.append(&slot);
            paint(0);
            slot.connect_selected_notify(move |s| paint(s.selected() as usize));
        }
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
        w.set_child(Some(&b));
        w.present();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    #[ignore = "requires GTK display"]
    fn native_reward_hub_keeps_fixed_sockets_and_choice_saves_without_artwork() {
        gtk::init().unwrap();
        let db = Rc::new(builds::Store::memory().unwrap());
        let build = db
            .create("Missing hub art QA", "Witch", "Infernalist", false)
            .unwrap();
        let mut hub = Hub::new(
            &Art::new(),
            &catalog::default_release(),
            "Witch",
            Some("Witch1"),
            Some(HubAccess {
                store: db.clone(),
                build: build.clone(),
                changed: Rc::new(|_| {}),
            }),
        )
        .unwrap();
        hub.portrait = checked_texture("fixture", b"not an image", 1500);
        hub.socket = None;
        hub.lit_socket = None;
        hub.quest_icons = std::array::from_fn(|_| rewards::SocketArt::default());
        assert!(hub.degraded());
        let p = Projection {
            x: 0.,
            y: 0.,
            w: 1000.,
            h: 900.,
            z: 0.19,
        };
        let snapshot = gtk::Snapshot::new();
        hub.background(&snapshot, p);
        hub.foreground(&snapshot, p, Some(5));
        assert!(snapshot.to_node().is_some());
        let (_, x, y, _) = Hub::slots(p).find(|(i, ..)| *i == 5).unwrap();
        assert_eq!(hub.hit(p, x, y), Some(5));
        let win = gtk::Window::new();
        hub.inspect(&win, hub.hit(p, x, y), Rc::new(|| {}));
        let dialog = gtk::Window::list_toplevels()
            .into_iter()
            .filter_map(|w| w.downcast::<gtk::Window>().ok())
            .find(|w| w.title().as_deref() == Some("Campaign reward socket"))
            .unwrap();
        fn find(
            w: &gtk::Widget,
            predicate: impl Fn(&gtk::Widget) -> bool + Copy,
        ) -> Option<gtk::Widget> {
            if predicate(w) {
                return Some(w.clone());
            }
            let mut child = w.first_child();
            while let Some(c) = child {
                if let Some(hit) = find(&c, predicate) {
                    return Some(hit);
                }
                child = c.next_sibling();
            }
            None
        }
        let form = dialog.child().unwrap();
        assert!(find(&form, |w| w.widget_name() == "campaign-hub-slot").is_none());
        let choice = find(&form, |w| w.widget_name() == "campaign-hub-choice-clarity")
            .unwrap()
            .downcast::<gtk::CheckButton>()
            .unwrap();
        choice.set_active(true);
        assert!(db.load_campaign(build.id).unwrap().is_none());
        find(&form, |w| {
            w.downcast_ref::<gtk::Button>()
                .is_some_and(|b| b.label().as_deref() == Some("Save reward choice"))
        })
        .unwrap()
        .downcast::<gtk::Button>()
        .unwrap()
        .emit_clicked();
        let (_, saved) = db.load_campaign(build.id).unwrap().unwrap();
        assert!(
            campaign::evaluate(&saved)
                .unwrap()
                .rows
                .iter()
                .any(|r| r.id == "draught" && r.state == State::Claimed("clarity"))
        );
        assert!(db.load_route(build.id).unwrap().is_none());
        dialog.close();
    }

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
