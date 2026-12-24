//! Native gem browser: presentation and source selection only. Damage models
//! live in calc; archived readings are never passed to that module as inputs.
use crate::{label, vertical};
use builds::captured_gems::{self, WeaponSet};
use calc::damage::{Actor, Basis, PartReport, SkillReport};
use calc::minions::MinionOptions;
use gtk::prelude::*;
use gtk4 as gtk;
use serde_json::Value;
use std::{
    cell::{Cell, RefCell},
    rc::Rc,
};

mod curse_view;
mod herald_view;
pub(crate) mod minion_command_view;
mod remnant_view;
mod secondary_trigger_view;
mod staged_release_view;
pub(crate) use curse_view::curse_evidence;
pub(crate) use herald_view::append as herald_evidence;
pub(crate) use minion_command_view::append as minion_command_evidence;
pub(crate) use remnant_view::append as remnant_evidence;
pub(crate) use secondary_trigger_view::append as secondary_trigger_evidence;
pub(crate) use staged_release_view::append as staged_release_evidence;

#[derive(Clone, Copy, PartialEq, Eq)]
enum Source {
    Planned,
    Captured,
    Reference,
}
struct ViewData {
    title: String,
    note: String,
    groups: Vec<Value>,
    kind: Source,
    set: String,
}
fn t<'a>(v: &'a Value, k: &str) -> &'a str {
    v[k].as_str().unwrap_or("")
}
fn array(v: &Value) -> &[Value] {
    v.as_array().map_or(&[], Vec::as_slice)
}
fn clean(l: &str) -> String {
    crate::clean_game_text(l)
}
pub(super) fn minor(s: &str) -> gtk::Label {
    style(s, "planner-note")
}
pub(super) fn style(s: &str, class: &str) -> gtk::Label {
    let w = label(s);
    w.set_wrap_mode(gtk::pango::WrapMode::WordChar);
    w.add_css_class(class);
    w
}
pub(super) fn title(s: &str) -> gtk::Label {
    style(s, "title-2")
}
pub(super) fn card(c: &str) -> gtk::Box {
    let b = vertical(6);
    b.add_css_class(c);
    b
}
fn clear(b: &gtk::Box) {
    while let Some(w) = b.first_child() {
        b.remove(&w);
    }
}
fn group_name(g: &Value) -> &str {
    ["displayName", "name", "label", "id"]
        .into_iter()
        .map(|k| t(g, k))
        .find(|x| !x.is_empty())
        .unwrap_or("Unidentified gem")
}
fn pict(g: &Value, edge: i32) -> gtk::Widget {
    let source = t(g, "art");
    let alt = group_name(g);
    let pic = if source.starts_with("assets/") {
        crate::catalog_art::picture_scaled(source, alt, edge, edge * 2)
    } else if source.starts_with("poe2-gems/") {
        crate::catalog_art::picture_scaled(&format!("assets/{source}"), alt, edge, edge * 2)
    } else {
        crate::build_view::boxed_art_scaled(source, alt, edge, edge * 2)
    };
    if let Some(image) = pic.and_then(|p| p.paintable()) {
        let w = crate::catalog_art::contained(image, edge);
        w.update_property(&[gtk::accessible::Property::Label(alt)]);
        w
    } else {
        empty_socket(g.is_null(), alt, edge)
    }
}
/// Draw the socket from one radius. A longer label, GTK theme padding,
/// window scaling, or an overallocated box cannot change it into an oval.
fn paint_socket(ctx: &gtk::cairo::Context, width: f64, height: f64, edge: f64, muted: bool) {
    let radius = (width.min(height).min(edge) / 2. - 0.75).max(0.);
    if radius == 0. {
        return;
    }
    ctx.arc(width / 2., height / 2., radius, 0., std::f64::consts::TAU);
    ctx.set_source_rgb(0.13, 0.16, 0.13);
    if ctx.fill_preserve().is_ok() {
        let opacity = if muted { 0.64 } else { 1. };
        ctx.set_source_rgba(0.63, 0.55, 0.35, opacity);
        ctx.set_line_width(1.25);
        if let Err(error) = ctx.stroke() {
            eprintln!("Could not render a skill socket: {error}");
        }
    }
}

fn socket_face(inside: &impl IsA<gtk::Widget>, title: &str, edge: i32, muted: bool) -> gtk::Widget {
    let face = gtk::Overlay::new();
    face.add_css_class("skill-socket-face");
    face.set_halign(gtk::Align::Center);
    face.set_valign(gtk::Align::Center);
    let background = gtk::DrawingArea::new();
    background.set_content_width(edge);
    background.set_content_height(edge);
    background.set_can_target(false);
    background.set_draw_func(move |_, ctx, width, height| {
        paint_socket(
            ctx,
            f64::from(width),
            f64::from(height),
            f64::from(edge),
            muted,
        );
    });
    face.set_child(Some(&background));
    inside.set_halign(gtk::Align::Center);
    inside.set_valign(gtk::Align::Center);
    inside.set_can_target(false);
    face.add_overlay(inside);
    face.update_property(&[gtk::accessible::Property::Label(title)]);
    face.upcast()
}

pub(super) fn empty_socket(empty: bool, label: &str, edge: i32) -> gtk::Widget {
    let glyph = gtk::Label::new(Some(if empty { "+" } else { "?" }));
    socket_face(&glyph, label, edge, !empty)
}
pub(super) fn filled_socket(art: &impl IsA<gtk::Widget>, label: &str, edge: i32) -> gtk::Widget {
    if art.has_css_class("skill-socket-face") {
        // Missing/unobserved artwork already has its own marked circle.
        return art.clone().upcast();
    }
    socket_face(art, label, edge, false)
}

fn kind(g: &Value) -> &'static str {
    match t(g, "origin") {
        "item_granted" => "Item-granted skill",
        "ascendancy" => "Ascendancy skill",
        _ if group_name(g) == "Heart of Ice" => "Item-granted skill",
        _ if group_name(g) == "Demon Magus" => "Ascendancy · socketed spells",
        _ => "",
    }
}
fn socket_count(g: &Value) -> usize {
    g["cap"]
        .as_u64()
        .unwrap_or(array(&g["links"]).len() as u64)
        .min(18) as usize
}
fn low_high(a: f64, b: f64) -> String {
    if (b - a).abs() < 0.0001 {
        format!("{a:.0}")
    } else {
        format!("{a:.0}–{b:.0}")
    }
}
pub(super) fn actor(r: &Actor) -> &'static str {
    match r {
        Actor::Player => "Player",
        Actor::Minion => "Minion",
        Actor::DemonMagus => "Demon Magus",
        Actor::TriggeredAction => "Triggered action",
        Actor::ProxyAction => "Proxy action",
        Actor::CatalogEffect => "Catalog effect",
    }
}
pub(super) fn sources(out: &gtk::Box, rows: &[String], caption: &str) {
    if rows.is_empty() {
        return;
    }
    let ex = gtk::Expander::new(Some(caption));
    let list = vertical(4);
    for s in rows {
        list.append(&minor(&clean(s)));
    }
    ex.set_child(Some(&list));
    out.append(&ex);
}
pub(super) fn render_timed_dot(out: &gtk::Box, v: calc::timed_dot::Output) {
    let line = minor(&format!(
        "{}: {:.2} Chaos damage/s while applied · {:.2} s ({:.2} s base) · {:.2} total per full application, before mitigation. No unrecorded quality, stacking, spread, Decay bonuses, or uptime assumed.",
        v.application.label(),
        v.damage_per_second,
        v.modeled_seconds,
        v.base_seconds,
        v.damage_per_application,
    ));
    line.set_widget_name("skill-timed-dot-application");
    out.append(&line);
    if v.supports_reapplication_preview() {
        let scenario = gtk::Expander::new(Some("Preview repeated successful applications"));
        scenario.set_widget_name("skill-timed-dot-repeat");
        let body = vertical(4);
        body.append(&minor("Planner scenario: one unchanged target, equally strong applications, no spread or added effects. The entered interval is between successful applications, not cast time or observed combat frequency."));
        let entry = gtk::Entry::new();
        entry.set_widget_name("skill-timed-dot-repeat-interval");
        entry.set_placeholder_text(Some("Seconds between successful applications"));
        entry.update_property(&[gtk::accessible::Property::Label(
            "Seconds between successful applications",
        )]);
        body.append(&entry);
        let result = minor("");
        result.set_widget_name("skill-timed-dot-repeat-result");
        body.append(&result);
        let output = result.downgrade();
        entry.connect_changed(move |entry| {
            let Some(result) = output.upgrade() else { return };
            let value = entry.text();
            if value.trim().is_empty() {
                result.set_text("");
                return;
            }
            let valid = value.trim().replace(',', ".").parse().ok()
                .and_then(calc::timed_dot::ApplicationInterval::from_seconds)
                .and_then(|interval| v.repeated_throughput(interval));
            if let Some(window) = valid {
                result.set_text(&format!(
                    "{:.2} average Chaos damage/s in this scenario, before mitigation · {:.1}% of the interval covered · {:.2} s gap. Overlapping copies do not add damage.",
                    window.average_damage_per_second, window.modeled_active_fraction * 100.,
                    window.modeled_uncovered_seconds_per_interval,
                ));
            } else {
                result.set_text("Enter a positive interval in seconds.");
            }
        });
        scenario.set_child(Some(&body));
        out.append(&scenario);
    }
}
pub(super) fn render_scheduled_hit(out: &gtk::Box, v: calc::scheduled_hit::Output) {
    let notice = minor(&format!(
        "{}: one scheduled event every {:.2} s while eligible. Base creation cast: {:.2} s (separate). Crit-weighted hit subtotal: {:.2} before mitigation; unmodeled Area and conditional effects excluded.",
        v.condition.event_label(),
        v.period_seconds,
        v.base_creation_seconds,
        v.mean_hit,
    ));
    notice.set_widget_name("skill-scheduled-hit-evidence");
    out.append(&notice);
    if let Some(limits) = v.limits {
        out.append(&minor(&format!(
            "Base source limits: {} active orb, {:.0} s lifetime, {} bolts total across passive and spell-triggered bolts. No total timed-hit count inferred.",
            limits.max_sources, f64::from(limits.base_lifetime_ms) / 1000.,
            limits.total_bolts,
        )));
    }
    let row = vertical(4);
    row.append(&minor(v.condition.scenario_label()));
    let confirm = gtk::CheckButton::with_label("Preview damage rate under these conditions");
    confirm.set_widget_name("skill-scheduled-hit-confirm");
    row.append(&confirm);
    let result = minor("");
    result.set_widget_name("skill-scheduled-hit-result");
    row.append(&result);
    let weak = result.downgrade();
    confirm.connect_toggled(move |check| {
        if let Some(result) = weak.upgrade() {
            if let Some(rate) = v.damage_per_second_in_contact(check.is_active()) {
                result.set_text(&format!("{rate:.2} hit damage/s while in range, before mitigation. No extrapolation across placement, expiry, or an encounter."));
            } else {
                result.set_text("");
            }
        }
    });
    let preview = gtk::Expander::new(Some("Preview one in-range source"));
    preview.set_child(Some(&row));
    preview.set_widget_name("skill-scheduled-hit-preview");
    out.append(&preview);
}
pub(super) fn render_part(out: &gtk::Box, p: &PartReport) {
    if let Some(v) = p.scheduled_hit {
        render_scheduled_hit(out, v);
    }
    if let Some(v) = p.timed_dot {
        render_timed_dot(out, v);
        return;
    }
    let b = card("skill-browser-part");
    if matches!(
        p.dps_kind,
        Some(
            calc::damage::DpsKind::BaseDamageOverTime | calc::damage::DpsKind::ScopedDamageOverTime
        )
    ) {
        if let Some(damage) = p.dps {
            b.append(&style(
                &format!(
                    "{} · {:.2} {}",
                    p.name,
                    damage,
                    if p.dps_kind == Some(calc::damage::DpsKind::ScopedDamageOverTime) {
                        "damage/s while applied"
                    } else {
                        "base damage/s"
                    }
                ),
                "skill-browser-result",
            ));
        }
        if let Some(note) = p.note.as_deref() {
            b.append(&minor(note));
        }
        out.append(&b);
        return;
    }
    let value = match p.dps {
        Some(n) if p.dps_kind == Some(calc::damage::DpsKind::PerMinionAction) => {
            format!("{} modeled DPS / minion", crate::build_view::number(n))
        }
        Some(n) if p.kind == Basis::DraftSubtotal => {
            format!("{} tooltip DPS (subtotal)", crate::build_view::number(n))
        }
        Some(n) => format!("{} tooltip DPS", crate::build_view::number(n)),
        None if p.kind == Basis::DraftSubtotal => {
            format!("{:.2}–{:.2} hit subtotal", p.minimum, p.maximum)
        }
        None => format!("{} damage / hit", low_high(p.minimum, p.maximum)),
    };
    b.append(&style(
        &format!("{} · {value}", p.name),
        "skill-browser-result",
    ));
    let mut nums = vec![format!("{} hit range", low_high(p.minimum, p.maximum))];
    if let Some(n) = p.average {
        nums.push(format!("{n:.2} average hit"));
    }
    if let Some(n) = p.rate {
        let unit = if p.rate_kind == Some(calc::damage::RateKind::CastsPerSecond) {
            "casts/s"
        } else {
            "actions/s"
        };
        nums.push(format!("{n:.2} {unit}"));
    }
    if let Some(n) = p.crit_chance {
        nums.push(format!("{n:.1}% crit"));
    }
    if let Some(n) = p.mana_per_use {
        nums.push(format!("{n:.2} mana/use"));
    }
    b.append(&label(&nums.join(" · ")));
    for damage in &p.typed_damage {
        let row = minor(&format!(
            "{} · {} damage / hit",
            damage.kind.label(),
            low_high(damage.bounds[0], damage.bounds[1])
        ));
        row.set_widget_name("skill-typed-hit-component");
        b.append(&row);
    }
    if matches!(p.kind, Basis::BaseReference) {
        b.append(&minor(
            "Base reference only. Gear, supports and passives are not included.",
        ));
    }
    if let Some(note) = &p.note {
        b.append(&minor(note));
    }
    out.append(&b);
}
fn for_group<'a>(reports: &'a [SkillReport], g: &Value) -> Vec<&'a SkillReport> {
    let Some(id) = g["id"].as_str() else {
        return Vec::new();
    };
    reports
        .iter()
        .filter(|report| report.group_id == id)
        .collect()
}
fn headline(reports: &[SkillReport], g: &Value, mode: Source) -> Option<String> {
    if mode != Source::Planned {
        return None;
    }
    let rs = for_group(reports, g);
    if group_name(g) == "Demon Magus" && !rs.is_empty() {
        return Some(format!("{} socketed spell hits", rs.len()));
    }
    let r = rs.first()?;
    damage_headline(r)
}
pub(super) fn repeatable_headline(r: &calc::repeatable_player::Output) -> String {
    if let Some(scope) = r.scope {
        format!("{:.2} hit DPS subtotal · {scope}", r.dps)
    } else {
        format!("{:.2} hit DPS subtotal", r.dps)
    }
}
pub(super) fn render_repeatable(
    out: &gtk::Box,
    result: &calc::repeatable_player::Output,
    name: &str,
) {
    let block = minor(&format!(
        "{} · {:.2} mean hit × {:.4} {} per second. Before mitigation; one landed hit per use. {} No overlap, secondary hits, damage over time or encounter uptime.
{}",
        repeatable_headline(result), result.average, result.per_second,
        if result.attack { "attacks" } else { "casts" },
        if result.attack { "Noncritical weapon-hit contribution." } else { "Normal direct hit with modeled critical strikes; unsupported area/conditional effects excluded." },
        result.source
    ));
    block.set_widget_name(name);
    out.append(&block);
}
pub(super) fn timed_dot_headline(v: calc::timed_dot::Output) -> String {
    format!("{:.2} DoT/s while applied", v.damage_per_second)
}
pub(super) fn damage_headline(r: &SkillReport) -> Option<String> {
    if let Some(result) = r.repeatable.as_ref() {
        return Some(repeatable_headline(result));
    }
    if let Some(result) = r.parts.iter().find_map(|p| p.timed_dot) {
        return Some(timed_dot_headline(result));
    }
    if let Some(total) = r.minion_roster_dps() {
        return Some(format!(
            "{} modeled DPS · {} minions",
            crate::build_view::number(total.total),
            total.count
        ));
    }
    let p = r
        .parts
        .iter()
        .find(|p| p.dps_kind == Some(calc::damage::DpsKind::Tooltip))
        .or_else(|| r.parts.iter().find(|p| matches!(p.kind, Basis::Modeled)))
        .or_else(|| r.parts.first())?;
    Some(if let Some(n) = p.dps {
        if p.dps_kind == Some(calc::damage::DpsKind::ScopedDamageOverTime) {
            format!("{} damage/s while applied", crate::build_view::number(n))
        } else if p.dps_kind == Some(calc::damage::DpsKind::BaseDamageOverTime) {
            format!("{} base damage/s", crate::build_view::number(n))
        } else if matches!(r.actor, Actor::Minion) {
            format!("{} modeled DPS / minion", crate::build_view::number(n))
        } else if p.kind == Basis::DraftSubtotal {
            format!("{} tooltip DPS (subtotal)", crate::build_view::number(n))
        } else {
            format!("{} tooltip DPS", crate::build_view::number(n))
        }
    } else if matches!(p.kind, Basis::BaseReference) {
        format!("{} base hit range", low_high(p.minimum, p.maximum))
    } else if p.kind == Basis::DraftSubtotal {
        // A sparse exact-rank curve can leave only an alternate hit. Keep the
        // stat-set label on the chip so a conditional hit is never headlined
        // as if it were the ordinary projectile.
        let component = p.name.strip_suffix(" · weapon-base hit").unwrap_or(&p.name);
        format!("{component}: {} / hit", low_high(p.minimum, p.maximum))
    } else {
        format!("{} damage / hit", low_high(p.minimum, p.maximum))
    })
}
pub(crate) fn recent_damaging_skills_picker() -> (gtk::Box, gtk::SpinButton) {
    let row = gtk::Box::new(gtk::Orientation::Horizontal, 8);
    row.append(&minor(
        "Different damaging skills used recently (-1 = unknown)",
    ));
    let count = gtk::SpinButton::with_range(-1., 100., 1.);
    count.set_numeric(true);
    count.set_value(-1.);
    count.set_widget_name("minion-recent-damaging-skills");
    row.append(&count);
    (row, count)
}
pub(crate) fn command_ally_picker() -> (gtk::Expander, [gtk::SpinButton; 3], gtk::CheckButton) {
    let expander = gtk::Expander::new(Some("Explosive Demise · optional ally scenario"));
    expander.set_widget_name("command-ally-scenario");
    let fields = vertical(4);
    let inputs = [
        gtk::SpinButton::with_range(0., 1e9, 1.),
        gtk::SpinButton::with_range(0., 1e9, 1.),
        gtk::SpinButton::with_range(-1., 100., 1.),
    ];
    for ((label, id), input) in [
        ("Ally maximum Life (0 = unknown)", "command-ally-max"),
        ("Ally current Life (0 = unknown)", "command-ally-current"),
        ("Gem quality (-1 = unknown)", "command-ally-quality"),
    ]
    .into_iter()
    .zip(&inputs)
    {
        let row = gtk::Box::new(gtk::Orientation::Horizontal, 8);
        row.append(&minor(label));
        input.set_numeric(true);
        input.set_widget_name(id);
        row.append(input);
        fields.append(&row);
    }
    inputs[2].set_value(-1.);
    let eligible =
        gtk::CheckButton::with_label("Living, damageable allied minion not already targeted");
    eligible.set_widget_name("command-ally-eligible");
    fields.append(&eligible);
    fields.append(&minor("Explicit ally eligibility and gem quality enable the additional hit. Does not change saved values."));
    expander.set_child(Some(&fields));
    (expander, inputs, eligible)
}
pub(crate) fn read_command_ally(
    inputs: &[gtk::SpinButton; 3],
    eligible: bool,
) -> Option<calc::minion_commands::CommandAlly> {
    let a = calc::minion_commands::CommandAlly {
        maximum_life: u64::try_from(inputs[0].value_as_int()).ok()?,
        current_life: u64::try_from(inputs[1].value_as_int()).ok()?,
        quality: u16::try_from(inputs[2].value_as_int()).ok()?,
        eligible_damageable_untargeted_minion: eligible,
    };
    a.valid().then_some(a)
}
/// A source-checked maximum is supplied by the same selected catalog as
/// the calculator; no old patch's cap is reused. -1 means no scenario.
pub(crate) fn minion_base_rage_picker(cap: Option<u16>) -> (gtk::Box, gtk::SpinButton) {
    let row = gtk::Box::new(gtk::Orientation::Horizontal, 8);
    let rage = gtk::SpinButton::with_range(-1., f64::from(cap.unwrap_or(0)), 1.);
    rage.set_numeric(true);
    rage.set_value(-1.);
    rage.set_widget_name("minion-base-rage");
    let caption = cap.map_or_else(
        || "No verified base Rage in selected source".into(),
        |cap| format!("Minion base Rage (-1 = unknown, max {cap}; zero-quality reference)"),
    );
    row.append(&minor(&caption));
    row.append(&rage);
    row.set_visible(cap.is_some());
    (row, rage)
}

pub(crate) fn ice_armour_hit_picker(available: bool) -> (gtk::Box, gtk::SpinButton) {
    let row = gtk::Box::new(gtk::Orientation::Horizontal, 8);
    let hit = gtk::SpinButton::with_range(-1., 1e9, 1.);
    hit.set_numeric(true);
    hit.set_value(-1.);
    hit.set_widget_name("ice-armour-recipient-hit");
    row.append(&minor("Ice Armour: one eligible recipient hit after other mitigation, before Ice Armour (-1 = unknown)"));
    row.append(&hit);
    row.set_visible(available);
    (row, hit)
}
pub(crate) fn minion_condition_preview(
    out: &gtk::Box,
    rage_cap: Option<u16>,
    ice_available: bool,
    render: impl Fn(&gtk::Box, MinionOptions) + 'static,
) {
    let recent = gtk::CheckButton::with_label("You hit recently");
    recent.set_widget_name("skill-recent-hit");
    let presence = gtk::CheckButton::with_label("Minions in your Presence");
    presence.set_widget_name("skill-in-presence");
    out.append(&crate::overview_layout::Layout::columns(
        &recent, &presence, 390, 48,
    ));
    let (recent_row, damaging) = recent_damaging_skills_picker();
    out.append(&recent_row);
    let (rage_row, rage) = minion_base_rage_picker(rage_cap);
    out.append(&rage_row);
    let (ice_row, ice_hit) = ice_armour_hit_picker(ice_available);
    out.append(&ice_row);
    let (ally_row, ally, eligible) = command_ally_picker();
    out.append(&ally_row);
    out.append(&minor(
        "Conditions change this breakdown only. Gem cards keep their baseline values.",
    ));
    let results = vertical(6);
    render(&results, MinionOptions::default());
    let (r, p, h, d) = (
        recent.downgrade(),
        presence.downgrade(),
        results.downgrade(),
        damaging.downgrade(),
    );
    let weak_ally = ally.clone().map(|w| w.downgrade());
    let weak_eligible = eligible.downgrade();
    let weak_rage = rage.downgrade();
    let weak_ice = ice_hit.downgrade();
    let draw = Rc::new(move || {
        if let (Some(r), Some(p), Some(h), Some(d)) =
            (r.upgrade(), p.upgrade(), h.upgrade(), d.upgrade())
        {
            let [Some(max), Some(cur), Some(q)] = weak_ally.clone().map(|w| w.upgrade()) else {
                return;
            };
            let (Some(eligible), Some(rage), Some(ice)) = (
                weak_eligible.upgrade(),
                weak_rage.upgrade(),
                weak_ice.upgrade(),
            ) else {
                return;
            };
            clear(&h);
            render(
                &h,
                MinionOptions {
                    recent_player_hit: r.is_active(),
                    minions_in_presence: p.is_active(),
                    recent_damaging_skills: u16::try_from(d.value_as_int()).ok(),
                    command_ally: read_command_ally(&[max, cur, q], eligible.is_active()),
                    minion_base_rage: u16::try_from(rage.value_as_int()).ok(),
                    ice_armour_recipient_hit: (ice.value() >= 0.).then(|| ice.value()),
                    character_attributes: None,
                },
            );
        }
    });
    recent.connect_toggled({
        let draw = draw.clone();
        move |_| draw()
    });
    presence.connect_toggled({
        let draw = draw.clone();
        move |_| draw()
    });
    for input in ally {
        let draw = draw.clone();
        input.connect_value_changed(move |_| draw());
    }
    eligible.connect_toggled({
        let draw = draw.clone();
        move |_| draw()
    });
    rage.connect_value_changed({
        let draw = draw.clone();
        move |_| draw()
    });
    ice_hit.connect_value_changed({
        let draw = draw.clone();
        move |_| draw()
    });
    damaging.connect_value_changed(move |_| draw());
    out.append(&results);
}

pub(crate) fn timing_evidence(out: &gtk::Box, timing: &[calc::catalog_skill::ActionTiming]) {
    if timing.is_empty() {
        return;
    }
    let details = vertical(4);
    let expander = gtk::Expander::new(Some("Action timing evidence"));
    expander.set_widget_name("skill-action-timing");
    expander.set_child(Some(&details));
    details.append(&minor("Listed base timing only. This does not estimate triggers, animation or how often an action lands."));
    for action in timing {
        let mut values = Vec::new();
        if let Some(ms) = action.listed_action_ms {
            values.push(format!("{:.3} s listed action time", ms / 1000.));
        }
        if let Some(ms) = action.cooldown_ms {
            values.push(format!("{:.3} s base cooldown", ms / 1000.));
        }
        if let Some(n) = action.stored_uses {
            values.push(format!(
                "{n} stored {}",
                if n == 1 { "use" } else { "uses" }
            ));
        }
        details.append(&minor(&format!(
            "{} ({}) · {}",
            action.name,
            action.activity.label(),
            values.join(" · ")
        )));
    }
    out.append(&expander);
}

pub(crate) struct TargetPreviewHit {
    pub name: String,
    pub before: [f64; 2],
    pub parts: Vec<calc::damage::TypedDamage>,
}

pub(crate) fn target_preview(out: &gtk::Box, hits: impl IntoIterator<Item = TargetPreviewHit>) {
    use calc::{skill_modifiers::DamageType, target_hit};
    let hits: Vec<_> = hits.into_iter().filter(|h| !h.parts.is_empty()).collect();
    if hits.is_empty() {
        return;
    }
    let body = vertical(4);
    let expander = gtk::Expander::new(Some("Target defences preview"));
    expander.set_child(Some(&body));
    expander.set_widget_name("skill-target-defences");
    body.append(&minor("Enter the target's Armour and effective resistances. Blank is unknown; enter 0 for none. This previews one pre-critical hit, not DPS. No penetration, armour break or curse effects are inferred."));
    let grid = gtk::Grid::builder()
        .column_spacing(8)
        .row_spacing(4)
        .build();
    let mut fields = Vec::new();
    for kind in DamageType::ALL {
        if !hits
            .iter()
            .any(|h| h.parts.iter().any(|p| p.kind == kind && p.bounds[1] > 0.))
        {
            continue;
        }
        let title = if kind == DamageType::Physical {
            "Armour".into()
        } else {
            format!("{} resistance (%)", kind.label())
        };
        let row = fields.len() as i32;
        grid.attach(&label(&title), 0, row, 1, 1);
        let entry = gtk::Entry::new();
        entry.set_widget_name(&format!(
            "skill-target-{}",
            kind.label().to_ascii_lowercase()
        ));
        entry.set_placeholder_text(Some("Unknown"));
        entry.update_property(&[gtk::accessible::Property::Label(&title)]);
        grid.attach(&entry, 1, row, 1, 1);
        fields.push((kind, entry));
    }
    if fields.is_empty() {
        return;
    }
    body.append(&grid);
    let kinds = fields.iter().map(|(kind, _)| *kind).collect::<Vec<_>>();
    let curse = curse_view::Controls::append(&body, &kinds);
    let read_curse = curse.as_ref().map(curse_view::Controls::read);
    let result = vertical(3);
    result.set_widget_name("skill-target-result");
    result.append(&minor("Enter target defences to preview a hit."));
    let inputs: Vec<_> = fields.iter().map(|(k, e)| (*k, e.downgrade())).collect();
    let weak = result.downgrade();
    let redraw = Rc::new(move || {
        let Some(result) = weak.upgrade() else { return };
        clear(&result);
        let mut target = target_hit::Defences::default();
        for &(kind, ref input) in &inputs {
            let Some(input) = input.upgrade() else {
                continue;
            };
            let text = input.text();
            if text.trim().is_empty() {
                continue;
            }
            if kind == DamageType::Physical {
                let Ok(armour) = text.trim().parse() else {
                    result.append(&minor("Enter Armour as a non-negative whole number."));
                    return;
                };
                target.armour = Some(armour);
            } else {
                let Ok(resist) = text.trim().parse() else {
                    result.append(&minor(
                        "Enter effective resistance as a signed whole percent.",
                    ));
                    return;
                };
                match kind {
                    DamageType::Fire => target.fire = Some(resist),
                    DamageType::Cold => target.cold = Some(resist),
                    DamageType::Lightning => target.lightning = Some(resist),
                    DamageType::Chaos => target.chaos = Some(resist),
                    _ => continue,
                }
            }
        }
        if let Err(e) = target.validate() {
            result.append(&minor(e));
            return;
        }
        let mut applied_summary = None;
        for h in &hits {
            let (target, applied) = match &read_curse {
                Some(read) => match read(target, &h.parts) {
                    Ok(pair) => pair,
                    Err(e) => {
                        result.append(&minor(&format!("{}: {e}", h.name)));
                        continue;
                    }
                },
                None => (target, None),
            };
            let text = match target_hit::preview(&h.parts, h.before, target) {
                Ok(p) => format!(
                    "{}: {:.2}–{:.2} damage after entered defences{}",
                    h.name,
                    p.bounds[0],
                    p.bounds[1],
                    if applied.is_some() {
                        " and one active curse"
                    } else {
                        ""
                    }
                ),
                Err(e) => format!("{}: {e}", h.name),
            };
            result.append(&minor(&text));
            if applied.is_some() {
                applied_summary = applied;
            }
        }
        if let Some(applied) = applied_summary {
            result.append(&minor(&applied));
        }
    });
    for (_, entry) in fields {
        let redraw = redraw.clone();
        entry.connect_changed(move |_| redraw());
    }
    if let Some(curse) = &curse {
        curse.attach(redraw);
    }
    body.append(&result);
    out.append(&expander);
}

pub(crate) fn target_reports(out: &gtk::Box, parts: &[PartReport]) {
    target_preview(
        out,
        parts.iter().map(|p| TargetPreviewHit {
            name: p.name.clone(),
            before: [p.minimum, p.maximum],
            parts: p.typed_damage.clone(),
        }),
    );
}

pub(super) fn render_minion_roster(out: &gtk::Box, r: &SkillReport) {
    if let Some(total) = r.minion_roster_dps() {
        let row = style(
            &format!(
                "{} modeled basic-action DPS · {} × {} per minion",
                crate::build_view::number(total.total),
                total.count,
                crate::build_view::number(total.per_minion),
            ),
            "skill-browser-result",
        );
        row.set_widget_name("skill-minion-roster-dps");
        out.append(&row);
    }
}

fn report_panel(out: &gtk::Box, reports: &[SkillReport], g: &Value) {
    let list = for_group(reports, g);
    if list.is_empty() {
        out.append(&minor("No supported damage model for this skill in this build. Gem data and requirements are still available below."));
        return;
    }
    let mut commands = list.iter().filter_map(|r| r.minion_command.as_ref());
    let command = commands.next().filter(|_| commands.next().is_none());
    for r in list {
        out.append(&style(
            &format!(
                "{} · {} · effective level {}{}",
                r.name,
                actor(&r.actor),
                r.effective_level,
                r.count
                    .map(|n| format!(" · {n} selected"))
                    .unwrap_or_default()
            ),
            "skill-browser-caption",
        ));
        for p in &r.parts {
            render_part(out, p);
        }
        if let Some(dps) = r.repeatable.as_ref() {
            render_repeatable(out, dps, "repeatable-player-hit-dps");
        }
        render_minion_roster(out, r);
        target_reports(out, &r.parts);
        sources(out, &r.sources, "Calculation sources");
    }
    if let Some(command) = command {
        out.append(&minion_command_view::current_command_body(command));
    }
}
struct InspectorContext<'a> {
    model: &'a Rc<Value>,
    reports: &'a [SkillReport],
    ranks: &'a std::collections::BTreeMap<String, calc::skill_system::SkillRank>,
    requirements: Option<&'a calc::requirements::Report>,
    recorded: &'a Value,
}
pub(super) fn grid_with_inspector(
    left: &impl IsA<gtk::Widget>,
    inspector: &impl IsA<gtk::Widget>,
) -> crate::overview_layout::Layout {
    crate::overview_layout::Layout::columns(left, inspector, 785, 64)
}

/// Shared display only: the rank comes from the same verified group
/// evaluator as the damage/resource pipeline, never from textual modifiers.
#[derive(Clone, Debug)]
pub(super) struct GemLevelBadge {
    base: u64,
    effective: u64,
    sources: Vec<String>,
}
impl GemLevelBadge {
    pub(super) fn from_rank(
        base: u64,
        rank: &calc::skill_system::SkillRank,
        actor_report: Option<&SkillReport>,
    ) -> Option<Self> {
        let effective = actor_report.map_or(rank.effective, |r| r.effective_level);
        if effective <= base {
            return None;
        }
        let mut sources = rank.sources.clone();
        if effective != rank.effective {
            // Never attribute a different actor rank to unverified sources.
            sources.clear();
            sources.push("Effective rank comes from the actor-specific calculation.".into());
            if let Some(report) = actor_report {
                for line in &report.sources {
                    if !sources.contains(line)
                        && (line.to_ascii_lowercase().contains("skill level")
                            || line.to_ascii_lowercase().contains("gem level")
                            || line.contains("to Level of"))
                    {
                        sources.push(line.clone());
                    }
                }
            }
        }
        Some(Self {
            base,
            effective,
            sources,
        })
    }
    fn text(&self) -> String {
        format!(
            "Effective Lv {} (+{})",
            self.effective,
            self.effective - self.base
        )
    }
    fn tooltip(&self) -> String {
        let title = format!(
            "Base level {} → effective level {} (+{})",
            self.base,
            self.effective,
            self.effective - self.base
        );
        if self.sources.is_empty() {
            title
        } else {
            format!("{title}\n{}", self.sources.join("\n"))
        }
    }
    fn label(&self) -> gtk::Label {
        let label = style(&self.text(), "skill-browser-result");
        label.set_widget_name("skill-effective-level");
        label.set_tooltip_text(Some(&self.tooltip()));
        label
    }
    pub(super) fn inspector(&self, out: &gtk::Box) {
        out.append(&self.label());
        sources(out, &self.sources, "Gem level sources");
    }
}
fn planned_badge(
    group: &Value,
    ranks: &std::collections::BTreeMap<String, calc::skill_system::SkillRank>,
    reports: &[SkillReport],
) -> Option<GemLevelBadge> {
    let base = group["lv"].as_u64()?;
    let rank = ranks.get(group["id"].as_str()?)?;
    let exact = for_group(reports, group)
        .into_iter()
        .filter(|r| {
            matches!(
                r.actor,
                Actor::Player | Actor::Minion | Actor::CatalogEffect
            )
        })
        .collect::<Vec<_>>();
    // Never pick a child or an arbitrary different-rank action.
    let actor_report = exact.first().copied().filter(|r| {
        exact
            .iter()
            .all(|other| other.effective_level == r.effective_level)
    });
    if !exact.is_empty() && actor_report.is_none() {
        return None;
    }
    GemLevelBadge::from_rank(base, rank, actor_report)
}

pub(super) fn gem_header(
    art: &impl IsA<gtk::Widget>,
    name: &str,
    facts: &str,
    damage: Option<&str>,
    rank: Option<&GemLevelBadge>,
) -> gtk::Box {
    let body = gtk::Box::new(gtk::Orientation::Horizontal, 6);
    body.append(art);
    let meta = vertical(2);
    meta.append(&style(name, "skill-browser-gem-name"));
    meta.append(&minor(facts));
    if let Some(rank) = rank {
        meta.append(&rank.label());
        body.set_tooltip_text(Some(&rank.tooltip()));
    }
    if let Some(headline) = damage {
        meta.append(&style(headline, "skill-browser-result"));
    }
    body.append(&meta);
    body
}

fn chosen_inspector(
    out: &gtk::Box,
    source: &ViewData,
    group: &Value,
    slot: Option<usize>,
    context: InspectorContext<'_>,
) {
    let InspectorContext {
        model,
        reports,
        ranks,
        requirements: req,
        recorded,
    } = context;
    clear(out);
    let panel = card("skill-browser-inspector");
    panel.append(&style("SELECTED GEM", "kicker"));
    let row = gtk::Box::new(gtk::Orientation::Horizontal, 9);
    row.append(&pict(group, 38));
    let words = vertical(4);
    words.append(&title(group_name(group)));
    let lv = group["lv"]
        .as_u64()
        .map(|n| {
            format!(
                "{} level {n}",
                if source.kind == Source::Planned {
                    "Base"
                } else {
                    "Displayed"
                }
            )
        })
        .unwrap_or_else(|| "Level not recorded".into());
    let mut info = lv;
    if !kind(group).is_empty() {
        info.push_str(&format!(" · {}", kind(group)));
    }
    if let Some(s) = group["captureSet"]
        .as_str()
        .or_else(|| group["badge"].as_str())
    {
        info.push_str(&format!(" · Set {s}"));
    }
    if let Some(n) = group["count"].as_u64() {
        info.push_str(&format!(" · ×{n}"));
    }
    words.append(&minor(&info));
    let rank = (source.kind == Source::Planned)
        .then(|| planned_badge(group, ranks, reports))
        .flatten();
    if let Some(rank) = &rank {
        words.append(&rank.label());
    }
    if let Some(c) = req
        .and_then(|r| {
            r.gems
                .iter()
                .find(|c| c.name == group_name(group) && c.parent.is_none())
        })
        .filter(|_| source.kind == Source::Planned)
    {
        words.append(&minor(&crate::build_view::skill_req(c)));
    }
    row.append(&words);
    panel.append(&row);
    if let Some(rank) = rank {
        sources(&panel, &rank.sources, "Gem level sources");
    }
    if source.kind == Source::Planned
        && let Some(id) = group["id"].as_str()
    {
        let release = crate::build_view::overview_release();
        for line in builds::drafts::Catalog::new(&release).patched_skill_lines(id) {
            let caption = minor(&line);
            caption.set_widget_name("planned-skill-patch-detail");
            panel.append(&caption);
        }
    }
    if let Some(e) = group["evidence"].as_str() {
        panel.append(&minor(e));
    }
    if group["recordedOutsideSet"].as_bool().unwrap_or_default() {
        panel.append(&minor(
            "Last recorded on another set. Do not treat it as a new reading for this set.",
        ));
    }
    if group["inheritedSockets"].as_bool().unwrap_or_default() {
        panel.append(&minor("The slot layout carries forward earlier recorded sockets; this view did not confirm them again."));
    }
    if let Some(id) = group["id"].as_str() {
        let rank = if source.kind == Source::Planned {
            let exact = for_group(reports, group)
                .iter()
                .filter(|report| report.actor != Actor::DemonMagus)
                .map(|report| report.effective_level)
                .collect::<std::collections::BTreeSet<_>>();
            (exact.len() == 1).then(|| exact.first().copied()).flatten()
        } else {
            group["lv"].as_u64().filter(|_| {
                group["recordedOutsideSet"] != true && group["userEditedCapture"] != true
            })
        };
        let event_rank = group["lv"]
            .as_u64()
            .filter(|_| group["recordedOutsideSet"] != true && group["userEditedCapture"] != true);
        herald_evidence(
            &panel,
            id,
            event_rank,
            &crate::build_view::overview_release(),
        );
        secondary_trigger_evidence(
            &panel,
            id,
            event_rank,
            &crate::build_view::overview_release(),
        );
        let release = crate::build_view::overview_release();
        let scoped = if source.kind == Source::Planned {
            let checked = for_group(reports, group);
            let mut commands = checked.iter().filter_map(|r| r.minion_command.as_ref());
            let first = commands.next();
            if commands.next().is_none() {
                first
            } else {
                None
            }
        } else {
            None
        };
        // Planned command details are rendered in report_panel, which is refreshed
        // with the active minion scenario. Historical evidence remains separate.
        if scoped.is_none() {
            let historical = builds::drafts::Catalog::new(&release)
                .skill_detail(id)
                .is_some_and(|d| d.get("sourceRequirements").is_none());
            minion_command_evidence(
                &panel,
                id,
                event_rank.filter(|_| historical || source.kind != Source::Planned),
                &release,
            );
        }
        let staged_gear = (source.kind == Source::Planned && id == calc::damage::WORLDCUTTER)
            .then(|| app_core::skills::planned_snapshot_skill_equipment(model).ok())
            .flatten();
        staged_release_evidence(
            &panel,
            id,
            event_rank,
            &crate::build_view::overview_release(),
            staged_gear
                .as_deref()
                .map(calc::skill_system::GearContext::from_recorded),
        );
        remnant_evidence(
            &panel,
            id,
            rank,
            array(&group["links"])
                .iter()
                .filter(|support| support["unknown"] != true)
                .filter_map(|support| support["id"].as_str()),
        );
    }
    if source.kind == Source::Planned && group["id"] == calc::item_grant::HEART_OF_ICE {
        let aura = card("skill-browser-calc");
        aura.set_widget_name("item-granted-presence-reference");
        aura.append(&title("Heart of Ice · item-granted aura"));
        if let Some(reference) = app_core::skills::checked_item_skill_reference(
            model,
            calc::item_grant::HEART_OF_ICE,
            &crate::build_view::overview_release(),
        ) {
            aura.append(&minor(&format!(
                "Clasped Sceptre · recorded planned rank {}",
                reference.recorded_rank
            )));
            aura.append(&minor(&format!(
                "Enemies in your Presence have {}% less Freeze Threshold.",
                reference.freeze_threshold_less_percent
            )));
            aura.append(&minor(&format!(
                "Chills enemies in your Presence as though dealing {}–{} Cold damage. This does not hit.",
                reference.chill_reference_cold[0], reference.chill_reference_cold[1]
            )));
            aura.append(&minor("Base aura reference only. Active status, effective rank bonuses, target chill magnitude and DPS are not inferred."));
        } else {
            aura.append(&minor("An exact equipped Clasped Sceptre and a recorded rank are required for this aura reference."));
        }
        panel.append(&aura);
    } else if source.kind == Source::Planned {
        let calc = card("skill-browser-calc");
        let matches = for_group(reports, group);
        let nonplayer = matches
            .iter()
            .any(|r| matches!(r.actor, Actor::Minion | Actor::DemonMagus));
        let modeled_minion = matches
            .iter()
            .any(|r| r.actor != Actor::Player && r.parts.iter().any(|p| p.kind == Basis::Modeled));
        calc.append(&title(if nonplayer {
            "Calculated minion damage"
        } else {
            "Skill damage"
        }));
        let source_detail = group["id"].as_str().and_then(|id| {
            builds::drafts::Catalog::new(&crate::build_view::overview_release()).skill_detail(id)
        });
        let rage_cap = source_detail
            .as_ref()
            .and_then(calc::minions::minion_base_rage_cap);
        let ice_available = source_detail
            .as_ref()
            .is_some_and(|d| d["sourceMinionIceArmour"]["schema"] == 1);
        if modeled_minion || rage_cap.is_some() || ice_available {
            if group_name(group) == "Demon Magus" {
                calc.append(&minor("Per-hit and per-cast values only. Magus cadence and sustained DPS are not inferred."));
            }
            let (m, g) = (model.clone(), group.clone());
            minion_condition_preview(&calc, rage_cap, ice_available, move |out, options| {
                let fresh = app_core::skills::evaluate_snapshot_groups(
                    &m,
                    &crate::build_view::overview_release(),
                    options,
                );
                report_panel(out, &fresh, &g);
            });
        } else {
            report_panel(&calc, reports, group);
        }
        let timing = app_core::skills::snapshot_action_timing(
            group,
            reports,
            &crate::build_view::overview_release(),
        );
        timing_evidence(&calc, &timing);
        if let Some(id) = group["id"].as_str() {
            let ranks: std::collections::BTreeSet<_> = matches
                .iter()
                .filter(|r| r.actor != Actor::DemonMagus)
                .map(|r| r.effective_level)
                .collect();
            let rank = if ranks.is_empty() {
                group["lv"].as_u64()
            } else if ranks.len() == 1 {
                ranks.first().copied()
            } else {
                None
            };
            if let Some(rank) = rank {
                curse_evidence(&calc, id, rank);
            }
        }
        panel.append(&calc);
    } else {
        inert_damage(&panel, group, source, recorded);
    }
    if let Some(i) = slot {
        let detail = card("skill-browser-part");
        let sockets = array(&group["links"]);
        detail.append(&title(&format!("Socket {}", i + 1)));
        if let Some(g) = sockets.get(i) {
            if g.is_null() {
                detail.append(&minor("Recorded empty socket."));
            } else {
                detail.append(&label(group_name(g)));
                if g["unknown"] == true {
                    detail.append(&minor(
                        "The artwork does not identify an exact support or tier.",
                    ));
                }
                for l in crate::build_view::gem_details(g) {
                    detail.append(&minor(&l));
                }
            }
        } else {
            detail.append(&minor("This socket was not visible in the capture."));
        }
        panel.append(&detail);
    }
    let details = gtk::Expander::new(Some("Gem and support details"));
    if source.kind == Source::Planned {
        details.set_child(Some(&crate::build_view::gem(
            group,
            0,
            "Active planned group",
            None,
            req,
        )));
    } else {
        let b = vertical(5);
        for l in crate::build_view::gem_details(group) {
            b.append(&minor(&l));
        }
        for g in array(&group["links"]) {
            if g.is_object() {
                b.append(&style(group_name(g), "skill-browser-caption"));
                for l in crate::build_view::gem_details(g) {
                    b.append(&minor(&l));
                }
            }
        }
        details.set_child(Some(&b));
    }
    panel.append(&details);
    out.append(&panel);
}
fn matching_readings<'a>(
    recorded: &'a Value,
    g: &'a Value,
    source: &'a ViewData,
) -> impl Iterator<Item = &'a Value> {
    array(&recorded["readings"]).iter().filter(move |r| {
        t(r, "skill") == group_name(g)
            && t(r, "weaponSet") == source.set
            && r["level"].as_u64().is_some()
            && r["level"].as_u64() == g["lv"].as_u64()
            && g["recordedOutsideSet"] != true
            && g["userEditedCapture"] != true
    })
}
fn recorded_badge(recorded: &Value, g: &Value, source: &ViewData) -> Option<String> {
    matching_readings(recorded, g, source).find_map(|r| {
        if let Some(n) = r["tooltipDps"].as_f64() {
            return Some(format!(
                "{} recorded tooltip DPS",
                crate::build_view::number(n)
            ));
        }
        let n = r["value"].as_f64()?;
        match t(r, "metric") {
            "rounded_tooltip_dps" => Some(format!("{n:.0} recorded DPS")),
            "damage_badge_not_dps" => Some(format!("{n:.0} recorded damage")),
            _ => None,
        }
    })
}
fn inert_damage(out: &gtk::Box, g: &Value, source: &ViewData, recorded: &Value) {
    let box_ = card("skill-browser-calc");
    let mut available = false;
    if source.kind == Source::Captured {
        box_.append(&title("Recorded damage"));
        for r in matching_readings(recorded, g, source) {
            let mut values = Vec::new();
            if let Some(n) = r["tooltipDps"].as_f64() {
                values.push(format!("{} tooltip DPS", crate::build_view::number(n)));
            }
            if let Some(n) = r["averageHit"].as_f64() {
                values.push(format!("{n:.2} average damage / hit"));
            }
            if let Some(n) = r["value"].as_f64() {
                let key = t(r, "metric");
                let legend = if key == "rounded_tooltip_dps" {
                    "displayed DPS (rounded)"
                } else {
                    "displayed damage, not verified as DPS"
                };
                values.push(format!("{n:.0} {legend}"));
            }
            if values.is_empty() {
                continue;
            }
            available = true;
            box_.append(&style(
                &format!("{} · {}", t(r, "component"), values.join(" · ")),
                "skill-browser-result",
            ));
        }
        if !available {
            box_.append(&minor(if g["userEditedCapture"] == true {
                "This row was edited. The archived damage reading no longer describes this setup."
            } else {
                "No matching damage reading for this skill, level and set."
            }));
        }
        box_.append(&minor(
            "Earlier screenshot readings; not a linked-build calculation.",
        ));
    } else {
        box_.append(&title("Reference skill data"));
        box_.append(&minor("Creator links and levels are reference only. They are not substituted into your build."));
    }
    if let Some(r) = g["lv"].as_u64().and_then(|n| {
        calc::damage::base_reference(t(g, "id"), n)
            .or_else(|| calc::damage::base_reference(group_name(g), n))
    }) {
        let ex = gtk::Expander::new(Some("Pinned base damage at this level"));
        let b = vertical(6);
        for p in &r.parts {
            render_part(&b, p);
        }
        sources(&b, &r.sources, "Data sources");
        ex.set_child(Some(&b));
        box_.append(&ex);
    }
    out.append(&box_);
}

fn load_views(data: &Value, fixture: &Value, capture: Option<&CaptureEdit>) -> Vec<ViewData> {
    let mut views=vec![ViewData {
        title:"Planned gems".into(), note:"The grid uses this build’s planned gems. Linked results use the same gear, skills and passive setup; no boss uptime is assumed.".into(),
        groups:array(&data["gems"]).to_vec(), kind:Source::Planned, set:String::new()
    }];
    let builtin = data["workspace_id"].as_i64() == Some(0);
    if !builtin && capture.is_none() {
        return views;
    }
    for (set, label) in [
        ("I", "In-game gems · Set I"),
        ("II", "In-game gems · Set II"),
    ] {
        let groups = WeaponSet::from_label(set)
            .and_then(|set| capture.map(|e| e.groups(set)))
            .unwrap_or_else(|| array(&fixture["views"][set]["groups"]));
        if groups.is_empty() {
            continue;
        }
        views.push(ViewData {
            title: label.into(),
            note: if capture.is_some() {
                "Click a skill or a visible socket to record what’s equipped for this weapon set. Edits are saved separately from the original screenshots and never change calculated damage.".into()
            } else {
                t(fixture, "notes").into()
            },
            groups: groups.to_vec(),
            kind: Source::Captured,
            set: set.into(),
        });
    }
    if !builtin {
        return views;
    }
    for r in array(&fixture["references"]) {
        views.push(ViewData {
            title: t(r, "label").into(),
            note: t(r, "notes").into(),
            groups: array(&r["groups"]).to_vec(),
            kind: Source::Reference,
            set: String::new(),
        });
    }
    views
}
fn socket_label(s: Option<&Value>) -> String {
    match s {
        None => "Socket not observed".into(),
        Some(g) if g.is_null() => "Empty socket".into(),
        Some(g) if t(g, "kind") == "socketed_spell" => {
            format!("{} · socketed spell", group_name(g))
        }
        Some(g) => group_name(g).into(),
    }
}
fn socket_button(s: Option<&Value>, title: &str, compact: bool) -> gtk::Button {
    let b = gtk::Button::new();
    let edge = if compact { 22 } else { 24 };
    let art = match s {
        Some(gem) if !gem.is_null() => filled_socket(&pict(gem, edge - 5), title, edge),
        Some(_) => empty_socket(true, title, edge),
        None => empty_socket(false, "Unobserved socket", edge),
    };
    art.set_widget_name("skill-socket-badge");
    install_socket_control(&b, &art, title, compact);
    b.update_property(&[gtk::accessible::Property::Label(title)]);
    let tooltip = s.map(crate::build_view::gem_details).unwrap_or_default();
    b.set_tooltip_text(Some(
        if tooltip.is_empty() {
            title.into()
        } else {
            format!("{title}\n{}", tooltip.join("\n"))
        }
        .as_str(),
    ));
    b
}

pub(super) fn install_socket_control(
    button: &gtk::Button,
    face: &impl IsA<gtk::Widget>,
    title: &str,
    compact: bool,
) {
    // The accessible click target may be wider than its circular emblem.
    // It must not paint an extra border/background that reads as a socket.
    button.add_css_class("skill-browser-socket");
    button.add_css_class("skill-browser-socket-control");
    if compact {
        button.set_halign(gtk::Align::Center);
        button.set_valign(gtk::Align::Center);
    }
    button.set_child(Some(&socket_row(face, (!compact).then_some(title))));
}
pub(super) fn socket_row(art: &impl IsA<gtk::Widget>, title: Option<&str>) -> gtk::Box {
    let row = gtk::Box::new(gtk::Orientation::Horizontal, 6);
    art.set_halign(gtk::Align::Center);
    art.set_valign(gtk::Align::Center);
    row.append(art);
    if let Some(title) = title {
        row.append(&label(title));
    }
    row
}

fn mode_choice(labels: &[&str], help: &str) -> gtk::DropDown {
    let d = gtk::DropDown::from_strings(labels);
    d.set_tooltip_text(Some(help));
    d.update_property(&[gtk::accessible::Property::Label(help)]);
    d
}
struct CalcChoice {
    label: String,
    key: String,
    estimated: u64,
    index: Option<usize>,
}
fn damage_calculator(model: &Value, reports: &Rc<Vec<SkillReport>>) -> gtk::Box {
    let out = card("skill-browser-calc");
    out.append(&title("Skill damage calculator"));
    out.append(&minor("Follows the active planned build, not the captured/reference tabs. To inspect another effective level, turn off Follow build level; those values are base data only."));
    let mut choices = reports
        .iter()
        .enumerate()
        .map(|(i, r)| CalcChoice {
            label: format!("{} · {}", r.name, actor(&r.actor)),
            key: if r.actor == Actor::DemonMagus {
                r.name.clone()
            } else {
                r.group_id.clone()
            },
            estimated: r.effective_level,
            index: Some(i),
        })
        .collect::<Vec<_>>();
    for g in array(&model["gems"]) {
        let n = group_name(g);
        if !reports.iter().any(|r| r.group_id == t(g, "id")) {
            choices.push(CalcChoice {
                label: n.into(),
                key: t(g, "id").into(),
                estimated: g["lv"].as_u64().unwrap_or(1),
                index: None,
            });
        }
    }
    if choices.is_empty() {
        out.append(&minor("No skill groups are present in this build."));
        return out;
    }
    let names = choices.iter().map(|r| r.label.as_str()).collect::<Vec<_>>();
    let skill = mode_choice(&names, "Damage skill and actor");
    skill.set_widget_name("overview-damage-skill");
    let part = mode_choice(&[], "Hit component");
    part.set_widget_name("overview-damage-component");
    let level = gtk::SpinButton::with_range(1., 40., 1.);
    level.set_widget_name("overview-damage-level");
    level.set_numeric(true);
    level.update_property(&[gtk::accessible::Property::Label(
        "Reference effective gem level",
    )]);
    let follow = gtk::CheckButton::with_label("Follow build level");
    follow.set_widget_name("overview-damage-follow");
    follow.set_active(true);
    let toolbar = crate::skill_layout::Rows::wrap(false);
    let decorated = |caption: &str, w: &gtk::Widget| -> gtk::Box {
        let b = vertical(3);
        b.append(&style(caption, "kicker"));
        b.append(w);
        b
    };
    toolbar.add(&decorated("DAMAGE SKILL", skill.upcast_ref()));
    toolbar.add(&decorated("HIT COMPONENT", part.upcast_ref()));
    toolbar.add(&decorated("EFFECTIVE LEVEL", level.upcast_ref()));
    toolbar.add(&follow);
    out.append(&toolbar);
    let result = vertical(6);
    result.set_widget_name("overview-damage-result");
    out.append(&result);
    let (a, b, c, d, e) = (
        skill.downgrade(),
        part.downgrade(),
        level.downgrade(),
        follow.downgrade(),
        result.downgrade(),
    );
    let busy = Cell::new(false);
    let reports = reports.clone();
    let refresh: Rc<dyn Fn(bool)> = Rc::new(move |reset| {
        if busy.get() {
            return;
        }
        let (Some(a), Some(b), Some(c), Some(d), Some(e)) = (
            a.upgrade(),
            b.upgrade(),
            c.upgrade(),
            d.upgrade(),
            e.upgrade(),
        ) else {
            return;
        };
        let Some(choice) = choices.get(a.selected() as usize) else {
            return;
        };
        busy.set(true);
        if d.is_active() {
            c.set_value(choice.estimated.clamp(1, 40) as f64);
        }
        c.set_sensitive(!d.is_active());
        let reference;
        let result = if d.is_active() {
            choice.index.and_then(|i| reports.get(i))
        } else {
            reference = calc::damage::base_reference(&choice.key, c.value_as_int() as u64);
            reference.as_ref()
        };
        let result = result.filter(|r| !r.parts.is_empty());
        if reset {
            let part_names = result
                .map(|r| r.parts.iter().map(|p| p.name.as_str()).collect::<Vec<_>>())
                .unwrap_or_default();
            let list = gtk::StringList::new(&part_names);
            b.set_model(Some(&list));
            if !part_names.is_empty() {
                b.set_selected(0);
            }
        }
        b.set_sensitive(result.is_some());
        clear(&e);
        if let Some(r) = result {
            if let Some(p) = r.parts.get(b.selected() as usize) {
                render_part(&e, p);
                if p.dps_kind == Some(calc::damage::DpsKind::PerMinionAction) {
                    render_minion_roster(&e, r);
                }
                if let Some(dps) = r.repeatable.as_ref() {
                    render_repeatable(&e, dps, "repeatable-player-hit-dps-calculator");
                }
                sources(&e, &r.sources, "Calculation sources");
            }
        } else {
            e.append(&minor(if d.is_active() {"Linked damage is not modeled for this skill. Uncheck Follow build level to look for pinned base damage."}
                else {"No pinned base damage for this skill at the selected effective level."}));
        }
        busy.set(false);
    });
    skill.connect_selected_notify({
        let r = refresh.clone();
        move |_| r(true)
    });
    part.connect_selected_notify({
        let r = refresh.clone();
        move |_| r(false)
    });
    level.connect_value_changed({
        let r = refresh.clone();
        move |_| r(true)
    });
    follow.connect_toggled({
        let r = refresh.clone();
        move |_| r(true)
    });
    refresh(true);
    out
}
type SaveGem = dyn Fn(builds::gem_picker::Target, Option<&str>, u8) -> Result<(), String>;
type SaveCaptured =
    dyn Fn(WeaponSet, builds::gem_picker::Target, Option<&str>, u8) -> Result<(), String>;
#[derive(Clone)]
pub(super) struct CaptureEdit {
    pub(super) sets: Rc<[Vec<Value>; 2]>,
    pub(super) resume: Option<WeaponSet>,
    pub(super) save: Rc<SaveCaptured>,
}
impl CaptureEdit {
    fn groups(&self, set: WeaponSet) -> &[Value] {
        &self.sets[usize::from(set == WeaponSet::II)]
    }
}
/// One presentation mode per build, shared by every mounted gem board.
/// GTK widgets cannot have two parents, but their display mode must not be
/// copied into an independent local widget state for each navigation surface.
#[derive(Default)]
pub(super) struct SkillDisplayMode {
    compact: Cell<bool>,
    buttons: RefCell<Vec<gtk::glib::WeakRef<gtk::Button>>>,
    sockets: RefCell<Vec<gtk::glib::WeakRef<gtk::Stack>>>,
}
impl SkillDisplayMode {
    fn label(&self) -> &'static str {
        if self.compact.get() {
            "Expand skills"
        } else {
            "Collapse skills"
        }
    }
    fn child(&self) -> &'static str {
        if self.compact.get() {
            "compact"
        } else {
            "expanded"
        }
    }
    pub(super) fn bind_toggle(self: &Rc<Self>, button: &gtk::Button) {
        button.set_label(self.label());
        self.buttons.borrow_mut().retain(|w| w.upgrade().is_some());
        self.buttons.borrow_mut().push(button.downgrade());
        let mode = self.clone();
        button.connect_clicked(move |_| mode.toggle());
    }
    pub(super) fn bind_sockets(&self, stack: &gtk::Stack) {
        stack.set_visible_child_name(self.child());
        self.sockets.borrow_mut().retain(|w| w.upgrade().is_some());
        self.sockets.borrow_mut().push(stack.downgrade());
    }
    fn toggle(&self) {
        self.compact.set(!self.compact.get());
        self.buttons.borrow_mut().retain(|w| {
            let Some(b) = w.upgrade() else { return false };
            b.set_label(self.label());
            true
        });
        self.sockets.borrow_mut().retain(|w| {
            let Some(s) = w.upgrade() else { return false };
            s.set_visible_child_name(self.child());
            true
        });
    }
}
#[derive(Default)]
pub(super) struct ViewState {
    group: Rc<Cell<(usize, usize)>>,
    socket: Rc<Cell<Option<usize>>>,
    compact: Rc<SkillDisplayMode>,
}

#[derive(Clone)]
pub(super) struct GemEdit {
    pub(super) save: Rc<SaveGem>,
    pub(super) capture: Option<CaptureEdit>,
}
impl GemEdit {
    fn action(&self, source: &ViewData) -> Option<(Option<WeaponSet>, Rc<SaveGem>)> {
        match source.kind {
            Source::Planned => Some((None, self.save.clone())),
            Source::Captured => {
                let set = WeaponSet::from_label(&source.set)?;
                let saved = self.capture.as_ref()?.save.clone();
                Some((Some(set), Rc::new(move |t, id, l| saved(set, t, id, l))))
            }
            Source::Reference => None,
        }
    }
}
/// Keep an explicit edit across search results. The cutting minimum still
/// clamps it when the newly selected gem cannot legally use that level.
#[derive(Clone, Default)]
pub(super) struct GemLevelEdit {
    entered: Rc<Cell<Option<f64>>>,
    updating: Rc<Cell<bool>>,
}
impl GemLevelEdit {
    pub(super) fn watch(spin: &gtk::SpinButton) -> Self {
        let state = Self::default();
        let observer = state.clone();
        spin.connect_value_changed(move |spin| {
            if !observer.updating.get() {
                observer.entered.set(Some(spin.value()));
            }
        });
        state
    }

    pub(super) fn select(&self, spin: &gtk::SpinButton, min: f64, max: f64, default: f64) {
        self.updating.set(true);
        spin.set_range(min, max);
        spin.set_value(self.entered.get().unwrap_or(default).clamp(min, max));
        self.updating.set(false);
    }
}

fn open_gem_picker(
    widget: &gtk::Widget,
    model: &Value,
    target: builds::gem_picker::Target,
    save: Rc<SaveGem>,
    capture: Option<WeaponSet>,
) {
    use builds::gem_picker;
    let Some(parent) = widget.root().and_downcast::<gtk::Window>() else {
        return;
    };
    let slot = &model["gems"][target.group];
    let Some(kind) = gem_picker::kind(model, target) else {
        return;
    };
    let mixed = gem_picker::mixed_socket(model, target);
    let name = group_name(slot);
    let title = match (kind, target.socket) {
        (gem_picker::SlotKind::SocketedSpell, Some(i)) => {
            format!("{name} · socketed spell {}", i + 1)
        }
        (_, Some(i)) if mixed && slot["links"][i].is_null() => {
            format!("{name} · empty socket {}", i + 1)
        }
        (_, Some(i)) => format!("{name} · support {}", i + 1),
        _ => format!("Edit {name}"),
    };
    let dialog = gtk::Window::builder()
        .transient_for(&parent)
        .modal(true)
        .title(&title)
        .default_width(510)
        .build();
    dialog.set_widget_name("gem-slot-picker");
    dialog.add_css_class("planner-app");
    let body = crate::content();
    body.append(&crate::heading(&title));
    if let Some(set) = capture {
        body.append(&minor(&format!("Records a user edit for in-game Set {}. It does not change the plan or replace screenshot evidence.",set.label())));
    } else {
        body.append(&minor(
            "Changes save to this build. Other skills, gear and passives are kept.",
        ));
    }
    if mixed {
        body.append(&minor("Each Demon Magus socket can hold an eligible spell or support. Choose the type below, or clear the socket."));
    } else if kind == gem_picker::SlotKind::Active {
        body.append(&minor(if capture.is_some() {
            "Replacing the recorded skill clears its old socket contents. Confirm the level shown in game."
        } else {
            "Replacing the skill keeps only compatible supports. The shown base level is the one you save."
        }));
    }
    let modes = gtk::DropDown::from_strings(&["Support gems", "Socketed spells"]);
    modes.set_widget_name("gem-picker-slot-mode");
    modes.update_property(&[gtk::accessible::Property::Label("Gem type for this socket")]);
    modes.set_selected(u32::from(kind == gem_picker::SlotKind::SocketedSpell));
    if mixed {
        body.append(&modes);
    }
    let search = gtk::SearchEntry::builder()
        .placeholder_text("Search compatible gems")
        .build();
    search.set_widget_name("gem-picker-query");
    let existing = target.socket.map_or(slot, |i| &slot["links"][i]);
    let existing_id = existing["id"].as_str().map(str::to_owned);
    body.append(&search);
    let list = gtk::DropDown::from_strings(&[]);
    list.set_widget_name("gem-picker-results");
    list.update_property(&[gtk::accessible::Property::Label("Matching compatible gems")]);
    body.append(&list);
    let highest = if capture.is_some() { 100. } else { 20. };
    let level = gtk::SpinButton::with_range(1., highest, 1.);
    level.set_value(existing["lv"].as_f64().unwrap_or(1.).clamp(1., highest));
    level.set_numeric(true);
    level.set_widget_name("gem-picker-level");
    let level_row = gtk::Box::new(gtk::Orientation::Horizontal, 8);
    level_row.append(&label(if capture.is_some() {
        "Displayed level in game"
    } else {
        "Base gem level"
    }));
    level_row.append(&level);
    body.append(&level_row);
    let result = minor("");
    result.set_widget_name("gem-picker-status");
    body.append(&result);
    let row = gtk::Box::new(gtk::Orientation::Horizontal, 8);
    let apply = gtk::Button::with_label("Save gem change");
    apply.set_widget_name("gem-picker-apply");
    apply.add_css_class("suggested-action");
    let cancel = gtk::Button::with_label("Cancel");
    row.append(&apply);
    row.append(&cancel);
    if target.socket.is_some() && !existing.is_null() {
        let remove = gtk::Button::with_label("Clear socket");
        remove.set_widget_name("gem-picker-clear");
        let (save, result, dialog) = (save.clone(), result.clone(), dialog.downgrade());
        remove.connect_clicked(move |_| match save(target, None, 1) {
            Ok(()) => {
                if let Some(d) = dialog.upgrade() {
                    d.close();
                }
            }
            Err(e) => result.set_text(&e),
        });
        row.append(&remove);
    }
    body.append(&row);
    let choices = Rc::new(RefCell::new(Vec::<gem_picker::Candidate>::new()));
    let filling = Rc::new(Cell::new(false));
    let edited_level = GemLevelEdit::watch(&level);
    let rank: Rc<dyn Fn(u32)> = {
        let level = level.downgrade();
        let hits = choices.clone();
        let existing_id = existing_id.clone();
        let saved_level = existing["lv"].as_f64();
        let recorded = capture.is_some();
        let shown_id = RefCell::new(None::<String>);
        Rc::new(move |selected| {
            if recorded {
                return;
            }
            let Some(level) = level.upgrade() else { return };
            let hits = hits.borrow();
            let id = hits.get(selected as usize).map(|row| &row.id);
            let min = id
                .and_then(|id| gem_picker::planned_minimum(id))
                .map_or(1., f64::from);
            if shown_id.borrow().as_ref() != id {
                let restored = if existing_id.as_ref() == id {
                    saved_level.unwrap_or(min)
                } else {
                    min
                };
                edited_level.select(&level, min, highest, restored);
                shown_id.replace(id.cloned());
            }
        })
    };
    {
        let (m, show, choices, apply, status, level_row) = (
            model.clone(),
            list.clone(),
            choices.clone(),
            apply.clone(),
            result.clone(),
            level_row.clone(),
        );
        let search_ref = search.downgrade();
        let mode_ref = modes.downgrade();
        let apply_ref = apply.downgrade();
        let refresh_filling = filling.clone();
        let refresh_rank = rank.clone();
        let change = Rc::new(move || {
            let Some(search) = search_ref.upgrade() else {
                return;
            };
            let mode = if mixed {
                if mode_ref.upgrade().is_some_and(|x| x.selected() == 1) {
                    gem_picker::SlotKind::SocketedSpell
                } else {
                    gem_picker::SlotKind::Support
                }
            } else {
                kind
            };
            level_row.set_visible(mode != gem_picker::SlotKind::Support);
            let query = search.text();
            let hits = gem_picker::candidates_in(&m, target, mode, &query);
            let names = hits.iter().map(|c| c.name.as_str()).collect::<Vec<_>>();
            refresh_filling.set(true);
            show.set_model(Some(&gtk::StringList::new(&names)));
            let selected = if query.trim().is_empty() {
                existing_id
                    .as_ref()
                    .and_then(|id| hits.iter().position(|c| &c.id == id))
                    .map(|i| i as u32)
            } else if hits.is_empty() {
                None
            } else {
                Some(0)
            };
            show.set_selected(selected.unwrap_or(gtk::INVALID_LIST_POSITION));
            apply.set_sensitive(selected.is_some());
            status.set_text(&format!(
                "{} compatible {}",
                hits.len(),
                if hits.len() == 1 { "gem" } else { "gems" }
            ));
            choices.replace(hits);
            refresh_filling.set(false);
            refresh_rank(show.selected());
        });
        change();
        search.connect_changed({
            let change = change.clone();
            move |_| change()
        });
        modes.connect_selected_notify(move |_| change());
        list.connect_selected_notify(move |s| {
            if filling.get() {
                return;
            }
            rank(s.selected());
            if let Some(a) = apply_ref.upgrade() {
                a.set_sensitive(s.selected() != gtk::INVALID_LIST_POSITION);
            }
        });
    }
    let weak = dialog.downgrade();
    cancel.connect_clicked(move |_| {
        if let Some(d) = weak.upgrade() {
            d.close();
        }
    });
    let weak = dialog.downgrade();
    apply.connect_clicked(move |_| {
        let Some(chosen) = choices
            .borrow()
            .get(list.selected() as usize)
            .map(|c| c.id.clone())
        else {
            return;
        };
        level.update();
        match save(target, Some(&chosen), level.value_as_int() as u8) {
            Ok(()) => {
                if let Some(d) = weak.upgrade() {
                    d.close();
                }
            }
            Err(e) => result.set_text(&e),
        }
    });
    dialog.set_child(Some(&body));
    dialog.present();
    search.grab_focus();
}

pub(super) fn page(
    data: &Value,
    req: Option<calc::requirements::Report>,
    nav: Option<&gtk::Stack>,
    gem_editor: Option<GemEdit>,
    view: Rc<ViewState>,
) -> gtk::Box {
    let box_ = vertical(10);
    box_.add_css_class("skill-browser");
    let header = vertical(3);
    header.append(&style("PROJECT DEMON MAGUS  /  LOADOUT", "kicker"));
    header.append(&crate::heading("Skill Gems"));
    if gem_editor.is_some() {
        header.append(&minor("Click a skill or socket to edit the selected gem setup. The plan and recorded in-game sets are separate."));
    }
    let fixture: Rc<Value> = Rc::new(
        serde_json::from_str(include_str!("../../../assets/preview/skills-observed.json"))
            .expect("pinned skill evidence fixture"),
    );
    let views = Rc::new(load_views(
        data,
        &fixture,
        gem_editor.as_ref().and_then(|e| e.capture.as_ref()),
    ));
    let resume = gem_editor
        .as_ref()
        .and_then(|e| e.capture.as_ref())
        .and_then(|e| e.resume);

    let model = Rc::new(data.clone());
    let reports = Rc::new(app_core::skills::evaluate_snapshot_groups(
        data,
        &crate::build_view::overview_release(),
        MinionOptions::default(),
    ));
    let ranks = Rc::new(app_core::skills::snapshot_group_ranks(
        data,
        &crate::build_view::overview_release(),
    ));
    let req = Rc::new(req);
    let controls = crate::skill_layout::Rows::wrap(true);
    if let Some(nav) = nav {
        let open = gtk::Button::with_label("Open Skill Gems");
        open.add_css_class("skill-browser-action");
        let nav = nav.downgrade();
        open.connect_clicked(move |_| {
            if let Some(nav) = nav.upgrade() {
                nav.set_visible_child_name("skills")
            }
        });
        controls.add(&open);
    }
    let captures = views
        .iter()
        .enumerate()
        .filter(|(_, v)| v.kind == Source::Captured)
        .map(|(i, _)| i)
        .collect::<Vec<_>>();
    let refs = views
        .iter()
        .enumerate()
        .filter(|(_, v)| v.kind == Source::Reference)
        .map(|(i, _)| i)
        .collect::<Vec<_>>();
    let plan = gtk::Button::with_label("Planned gems");
    plan.set_widget_name("skill-source-planned");
    plan.add_css_class("skill-browser-action");
    controls.add(&plan);
    let game = gtk::Button::with_label("In-game gems");
    game.set_widget_name("skill-source-captured");
    game.add_css_class("skill-browser-action");
    if !captures.is_empty() {
        controls.add(&game);
    }
    let ref_names = std::iter::once("Creator references")
        .chain(refs.iter().map(|i| views[*i].title.as_str()))
        .collect::<Vec<_>>();
    let references = mode_choice(&ref_names, "Creator skill references");
    references.set_widget_name("skill-source-references");
    if !refs.is_empty() {
        controls.add(&references);
    }
    let collapse = gtk::Button::with_label("Collapse skills");
    collapse.set_widget_name("skill-collapse");
    collapse.add_css_class("skill-browser-action");
    controls.add(&collapse);
    box_.append(&crate::overview_layout::Layout::columns(
        &header, &controls, 850, 33,
    ));
    box_.append(&gtk::Separator::new(gtk::Orientation::Horizontal));
    let summary = minor("");
    summary.set_widget_name("skill-source-summary");
    box_.append(&summary);
    let note_box = card("skill-browser-notice");
    let source_note = label("");
    note_box.append(&source_note);
    let cap_controls = gtk::Box::new(gtk::Orientation::Horizontal, 5);
    let set_buttons = captures
        .iter()
        .map(|i| {
            let b = gtk::ToggleButton::with_label(&format!("Set {}", views[*i].set));
            b.set_widget_name(&format!("skill-captured-set-{}", views[*i].set));
            b.add_css_class("skill-browser-action");
            cap_controls.append(&b);
            b
        })
        .collect::<Vec<_>>();
    if let Some(first) = set_buttons.first() {
        for b in set_buttons.iter().skip(1) {
            b.set_group(Some(first));
        }
    }
    note_box.append(&cap_controls);
    if !captures.is_empty() {
        let evidence = gtk::Button::with_label("Open test evidence");
        evidence.set_halign(gtk::Align::Start);
        if let Some(nav) = nav {
            let weak = nav.downgrade();
            evidence.connect_clicked(move |_| {
                if let Some(nav) = weak.upgrade() {
                    nav.set_visible_child_name("skills");
                    if let Some(w) = nav.visible_child().and_downcast::<gtk::Box>()
                        && let Some(n) = w.first_child().and_downcast::<gtk::Notebook>()
                    {
                        for i in 0..n.n_pages() {
                            if let Some(p) = n.nth_page(Some(i))
                                && n.tab_label_text(&p).as_deref() == Some("In-game evidence")
                            {
                                n.set_current_page(Some(i));
                                break;
                            }
                        }
                    }
                }
            });
            cap_controls.append(&evidence);
        }
    }
    box_.append(&note_box);
    let list = crate::skill_layout::Rows::grid(4);
    list.set_widget_name("skill-groups");
    let selection = vertical(0);
    selection.set_widget_name("skill-inspector");
    let left = vertical(8);
    left.append(&list);
    let order = crate::skill_layout::Rows::wrap(false);
    let order_box = vertical(4);
    order_box.append(&style("GEM ORDER", "kicker"));
    order_box.append(&order);
    left.append(&order_box);
    box_.append(&grid_with_inspector(&left, &selection));
    let (state, chosen_slot, compact) = (
        view.group.clone(),
        view.socket.clone(),
        view.compact.clone(),
    );
    compact.bind_toggle(&collapse);
    let update_inspector: Rc<dyn Fn()> = {
        let ranks = ranks.clone();
        let (selection, state, chosen_slot) =
            (selection.downgrade(), state.clone(), chosen_slot.clone());
        let (views, model, reports, fixture, req) = (
            views.clone(),
            model.clone(),
            reports.clone(),
            fixture.clone(),
            req.clone(),
        );
        Rc::new(move || {
            let Some(host) = selection.upgrade() else {
                return;
            };
            let (idx, i) = state.get();
            let Some(view) = views.get(idx) else { return };
            if let Some(g) = view.groups.get(i) {
                chosen_inspector(
                    &host,
                    view,
                    g,
                    chosen_slot.get(),
                    InspectorContext {
                        model: &model,
                        reports: &reports,
                        ranks: &ranks,
                        requirements: req.as_ref().as_ref(),
                        recorded: &fixture,
                    },
                );
            } else {
                clear(&host);
                host.append(&minor("No skill groups in this view."));
            }
        })
    };
    let reload: Rc<dyn Fn(usize)> = {
        let ranks = ranks.clone();
        let (list, order, summary, source_note, cap_controls, plan, game, references) = (
            list.downgrade(),
            order.downgrade(),
            summary.downgrade(),
            source_note.downgrade(),
            cap_controls.downgrade(),
            plan.downgrade(),
            game.downgrade(),
            references.downgrade(),
        );
        let (views, state, chosen_slot, compact, reports, update_inspector) = (
            views.clone(),
            state.clone(),
            chosen_slot.clone(),
            compact.clone(),
            reports.clone(),
            update_inspector.clone(),
        );
        let recorded = fixture.clone();
        let edit_model = model.clone();
        let gem_editor = gem_editor.clone();
        let busy = Rc::new(Cell::new(false));
        // Prevent re-entering the source switch when reflecting an active weapon set or reference.
        let buttons = set_buttons
            .iter()
            .map(|b| b.downgrade())
            .collect::<Vec<_>>();
        let cap_indices = captures.clone();
        let ref_indices = refs.clone();
        Rc::new(move |index| {
            if busy.replace(true) {
                return;
            }
            let Some(v) = views.get(index) else {
                busy.set(false);
                return;
            };
            let (Some(list), Some(order), Some(summary), Some(note), Some(cap), Some(planned)) = (
                list.upgrade(),
                order.upgrade(),
                summary.upgrade(),
                source_note.upgrade(),
                cap_controls.upgrade(),
                plan.upgrade(),
            ) else {
                busy.set(false);
                return;
            };
            let (prior_view, prior_group) = state.get();
            let index_in_view = if index == prior_view {
                prior_group.min(v.groups.len().saturating_sub(1))
            } else {
                0
            };
            if index != prior_view || index_in_view != prior_group {
                chosen_slot.set(None);
            }
            state.set((index, index_in_view));
            if v.kind == Source::Planned {
                planned.add_css_class("active-build");
            } else {
                planned.remove_css_class("active-build");
            }
            if let Some(b) = game.upgrade() {
                if v.kind == Source::Captured {
                    b.add_css_class("active-build");
                } else {
                    b.remove_css_class("active-build");
                }
            }
            if let Some(r) = references.upgrade() {
                let position = ref_indices.iter().position(|&i| i == index);
                r.set_selected(position.map_or(0, |i| (i + 1) as u32));
            }
            cap.set_visible(v.kind == Source::Captured);
            if let Some(ix) = cap_indices.iter().position(|&x| x == index)
                && let Some(b) = buttons.get(ix).and_then(|w| w.upgrade())
            {
                b.set_active(true);
            }
            list.clear();
            order.clear();
            let action = gem_editor.as_ref().and_then(|e| e.action(v));
            let qualified = if v.kind == Source::Captured && action.is_some() {
                Rc::new(captured_gems::picker_model(&v.groups))
            } else {
                edit_model.clone()
            };
            let mut first: Option<gtk::ToggleButton> = None;
            let mut filled = 0;
            let mut known = 0;
            for (i, g) in v.groups.iter().enumerate() {
                filled += array(&g["links"]).iter().filter(|s| !s.is_null()).count();
                known += socket_count(g);
                let name = group_name(g);
                let tile = card("skill-browser-tile");
                let button = gtk::ToggleButton::new();
                button.set_widget_name(&format!("skill-group-{i}"));
                button.add_css_class("skill-browser-gem-button");
                let lv = g["lv"]
                    .as_u64()
                    .map(|n| {
                        format!(
                            "{}Lv {n}",
                            if v.kind == Source::Planned {
                                "Base "
                            } else {
                                ""
                            }
                        )
                    })
                    .unwrap_or_else(|| "Level not recorded".into());
                let mut facts = lv;
                if let Some(s) = g["captureSet"].as_str().or_else(|| g["badge"].as_str()) {
                    facts.push_str(&format!(" · Set {s}"));
                }
                if let Some(n) = g["count"].as_u64() {
                    facts.push_str(&format!(" · ×{n}"));
                }
                let damage = headline(&reports, g, v.kind).or_else(|| {
                    (v.kind == Source::Captured)
                        .then(|| recorded_badge(&recorded, g, v))
                        .flatten()
                });
                let rank = (v.kind == Source::Planned)
                    .then(|| planned_badge(g, &ranks, &reports))
                    .flatten();
                let body = gem_header(&pict(g, 29), name, &facts, damage.as_deref(), rank.as_ref());
                if g["userEditedCapture"] == true {
                    let marker = minor("User-edited in-game record");
                    marker.set_widget_name(&format!("capture-edited-group-{i}"));
                    if let Some(meta) = body.last_child().and_downcast::<gtk::Box>() {
                        meta.append(&marker);
                    }
                }
                button.set_child(Some(&body));
                button.update_property(&[gtk::accessible::Property::Label(name)]);
                if let Some(lead) = &first {
                    button.set_group(Some(lead));
                } else {
                    first = Some(button.clone());
                }
                button.set_active(i == index_in_view);
                button.connect_toggled({
                    let (state, slot, draw) =
                        (state.clone(), chosen_slot.clone(), update_inspector.clone());
                    move |b| {
                        if b.is_active() {
                            state.set((index, i));
                            slot.set(None);
                            draw();
                        }
                    }
                });
                button.connect_clicked({
                    let (state, slot, draw) =
                        (state.clone(), chosen_slot.clone(), update_inspector.clone());
                    move |b| {
                        if !b.is_active() {
                            b.set_active(true);
                        }
                        state.set((index, i));
                        slot.set(None);
                        draw();
                    }
                });
                let active_target = builds::gem_picker::Target {
                    group: i,
                    socket: None,
                };
                if let Some((set, save)) = &action
                    && builds::gem_picker::editable(&qualified, active_target)
                {
                    let (set, save, model) = (*set, save.clone(), qualified.clone());
                    button.connect_clicked(move |b| {
                        open_gem_picker(b.upcast_ref(), &model, active_target, save.clone(), set);
                    });
                    button.set_tooltip_text(Some(if set.is_some() {
                        "Edit this in-game skill"
                    } else {
                        "Edit this planned skill slot"
                    }));
                }
                tile.append(&button);
                if !kind(g).is_empty() {
                    let caption = if group_name(g) == "Demon Magus"
                        && v.kind == Source::Planned
                        && gem_editor.is_some()
                    {
                        "Ascendancy · click a socket to edit"
                    } else {
                        kind(g)
                    };
                    tile.append(&style(caption, "skill-browser-kind"));
                }
                if g["socketsObscured"] == true || g["capacityKnown"] == false {
                    tile.append(&minor("Socket row not fully visible"));
                }
                let sockets = gtk::Stack::new();
                sockets.set_hhomogeneous(false);
                sockets.set_vhomogeneous(false);
                let expanded = vertical(3);
                expanded.set_widget_name(&format!("skill-expanded-links-{i}"));
                let icons = crate::skill_layout::Rows::wrap(false);
                icons.set_widget_name(&format!("skill-compact-links-{i}"));
                let count = if v.kind == Source::Planned && gem_editor.is_some() {
                    builds::gem_picker::planned_capacity(g)
                } else {
                    socket_count(g)
                };
                for j in 0..count {
                    let gem = array(&g["links"]).get(j);
                    let planning = v.kind == Source::Planned && gem_editor.is_some();
                    let unlisted_plan = planning && gem.is_none();
                    let name = match gem {
                        None if unlisted_plan && g["cap"].is_u64() => "Empty support socket".into(),
                        None if unlisted_plan => "Plan a support socket".into(),
                        Some(v) if planning && v.is_null() => "Empty support socket".into(),
                        _ => socket_label(gem),
                    };
                    let visual = if unlisted_plan {
                        Some(&Value::Null)
                    } else {
                        gem
                    };
                    for is_compact in [false, true] {
                        let socket = socket_button(visual, &name, is_compact);
                        if !is_compact {
                            socket.set_widget_name(&format!("skill-support-{i}-{j}"));
                        }
                        let target = builds::gem_picker::Target {
                            group: i,
                            socket: Some(j),
                        };
                        if let Some((set, save)) = &action
                            && let Some(kind) = builds::gem_picker::kind(&qualified, target)
                        {
                            let (set, save, model) = (*set, save.clone(), qualified.clone());
                            let verb = if kind == builds::gem_picker::SlotKind::SocketedSpell {
                                "Edit socketed spell"
                            } else {
                                "Edit support"
                            };
                            let accessible = format!("{verb}: {name}");
                            socket.set_tooltip_text(Some(&accessible));
                            socket
                                .update_property(&[gtk::accessible::Property::Label(&accessible)]);
                            socket.connect_clicked(move |b| {
                                open_gem_picker(b.upcast_ref(), &model, target, save.clone(), set);
                            });
                        }

                        let (card, state, slot, draw) = (
                            button.downgrade(),
                            state.clone(),
                            chosen_slot.clone(),
                            update_inspector.clone(),
                        );
                        socket.connect_clicked(move |_| {
                            if let Some(card) = card.upgrade() {
                                card.set_active(true);
                            }
                            state.set((index, i));
                            slot.set(Some(j));
                            draw();
                        });
                        if is_compact {
                            icons.add(&socket);
                        } else {
                            expanded.append(&socket);
                        }
                    }
                }
                sockets.add_named(&expanded, Some("expanded"));
                sockets.add_named(&icons, Some("compact"));
                compact.bind_sockets(&sockets);
                tile.append(&sockets);
                list.add(&tile);
                let jump = gtk::Button::new();
                jump.add_css_class("skill-browser-socket");
                jump.set_child(Some(&pict(g, 23)));
                jump.set_tooltip_text(Some(name));
                jump.update_property(&[gtk::accessible::Property::Label(name)]);
                let weak = button.downgrade();
                jump.connect_clicked(move |_| {
                    if let Some(b) = weak.upgrade() {
                        b.emit_clicked();
                    }
                });
                order.add(&jump);
            }
            let count = if v.kind == Source::Planned {
                format!("{filled} linked sockets")
            } else {
                format!("{filled}/{known} recorded sockets filled")
            };
            summary.set_text(&format!(
                "{} groups · {count} · {}",
                v.groups.len(),
                if v.kind == Source::Planned {
                    "active planned build"
                } else if v.kind == Source::Captured && action.is_some() {
                    "in-game record · not calculation input"
                } else {
                    "reference only"
                }
            ));
            note.set_text(if v.note.is_empty() {
                "Read-only reference. Missing rows, rolls and socket details are not inferred."
            } else {
                &v.note
            });
            update_inspector();
            busy.set(false);
        })
    };
    plan.connect_clicked({
        let reload = reload.clone();
        move |_| reload(0)
    });
    game.connect_clicked({
        let (reload, idx) = (reload.clone(), captures.first().copied());
        move |_| {
            if let Some(i) = idx {
                reload(i)
            }
        }
    });
    for (&i, b) in captures.iter().zip(&set_buttons) {
        b.connect_toggled({
            let f = reload.clone();
            move |b| {
                if b.is_active() {
                    f(i)
                }
            }
        });
    }
    references.connect_selected_notify({
        let f = reload.clone();
        move |r| {
            if let Some(i) = (r.selected() as usize)
                .checked_sub(1)
                .and_then(|i| refs.get(i))
            {
                f(*i)
            }
        }
    });
    let index = resume
        .and_then(|set| {
            views
                .iter()
                .position(|v| v.kind == Source::Captured && v.set == set.label())
        })
        .unwrap_or_else(|| state.get().0.min(views.len().saturating_sub(1)));
    reload(index);
    box_.connect_map({
        let state = state.clone();
        move |_| reload(state.get().0)
    });
    box_.append(&damage_calculator(data, &reports));
    box_
}

#[cfg(test)]
mod socket_geometry_tests {
    use super::*;

    #[test]
    fn socket_paint_is_circular_in_rectangular_allocations_at_multiple_scales() {
        use gtk::cairo::{Context, Format, ImageSurface};
        for (width, height) in [(23, 49), (49, 23), (38, 38), (11, 40)] {
            for scale in [1, 2, 3] {
                let mut surface =
                    ImageSurface::create(Format::ARgb32, width * scale, height * scale).unwrap();
                let ctx = Context::new(&surface).unwrap();
                ctx.scale(f64::from(scale), f64::from(scale));
                paint_socket(&ctx, f64::from(width), f64::from(height), 23., false);
                drop(ctx);
                surface.flush();
                let stride = surface.stride() as usize;
                let data = surface.data().unwrap();
                let (mut x0, mut x1, mut y0, mut y1) = (i32::MAX, -1, i32::MAX, -1);
                for y in 0..height * scale {
                    for x in 0..width * scale {
                        let offset = y as usize * stride + x as usize * 4;
                        if u32::from_ne_bytes(data[offset..offset + 4].try_into().unwrap()) >> 24
                            > 80
                        {
                            (x0, x1, y0, y1) = (x0.min(x), x1.max(x), y0.min(y), y1.max(y));
                        }
                    }
                }
                assert!(x1 > x0 && y1 > y0);
                assert!(
                    ((x1 - x0) - (y1 - y0)).abs() <= 1,
                    "{width}×{height} at {scale}×: {x0},{x1},{y0},{y1}"
                );
                if height > width {
                    assert!(y0 > 0 && y1 < height * scale - 1);
                }
                if width > height {
                    assert!(x0 > 0 && x1 < width * scale - 1);
                }
            }
        }
    }

    #[test]
    #[ignore = "requires a GTK display and the pinned catalog"]
    fn native_readonly_skill_mode_shares_mounted_and_hidden_boards() {
        gtk::init().unwrap();
        let display = gtk::gdk::Display::default().unwrap();
        let css = gtk::CssProvider::new();
        css.load_from_data(include_str!("theme.css"));
        gtk::style_context_add_provider_for_display(
            &display,
            &css,
            gtk::STYLE_PROVIDER_PRIORITY_APPLICATION,
        );
        let data = calc::planned();
        let view = Rc::new(ViewState::default());
        let overview = page(&data, None, None, None, view.clone());
        let tab = page(&data, None, None, None, view.clone());
        fn descendants(w: &gtk::Widget, out: &mut Vec<gtk::Widget>) {
            out.push(w.clone());
            let mut child = w.first_child();
            while let Some(c) = child {
                child = c.next_sibling();
                descendants(&c, out);
            }
        }
        let toggle = |board: &gtk::Box| {
            let mut nodes = Vec::new();
            descendants(board.upcast_ref(), &mut nodes);
            nodes
                .into_iter()
                .find(|w| w.widget_name() == "skill-collapse")
                .unwrap()
                .downcast::<gtk::Button>()
                .unwrap()
        };
        let check = |board: &gtk::Box, compact: bool| {
            assert_eq!(
                toggle(board).label().as_deref(),
                Some(if compact {
                    "Expand skills"
                } else {
                    "Collapse skills"
                })
            );
            let mut nodes = Vec::new();
            descendants(board.upcast_ref(), &mut nodes);
            let stacks: Vec<_> = nodes
                .into_iter()
                .filter_map(|w| w.downcast::<gtk::Stack>().ok())
                .filter(|s| {
                    s.child_by_name("compact").is_some() && s.child_by_name("expanded").is_some()
                })
                .collect();
            assert!(!stacks.is_empty(), "actual gem groups rendered");
            for s in stacks {
                assert_eq!(
                    s.visible_child_name().as_deref(),
                    Some(if compact { "compact" } else { "expanded" })
                );
            }
        };
        let nav = gtk::Stack::new();
        // Match the real navigation hosts: skill reports can be taller than
        // a screen, and a bare GtkWindow cannot allocate their full minimum.
        nav.add_named(&crate::scrolled(&overview), Some("overview"));
        nav.add_named(&crate::scrolled(&tab), Some("skills"));
        let window = gtk::Window::builder()
            .default_width(1180)
            .default_height(800)
            .build();
        window.add_css_class("planner-app");
        window.set_child(Some(&nav));
        window.present();
        let ctx = gtk::glib::MainContext::default();
        for width in [1180, 900, 1280, 820] {
            window.set_default_size(width, 800);
            for (name, board, compact) in [("overview", &overview, true), ("skills", &tab, false)] {
                nav.set_visible_child_name(name);
                while ctx.pending() {
                    ctx.iteration(false);
                }
                toggle(board).emit_clicked();
                // Both instances update now; no map or workspace edit needed.
                check(&overview, compact);
                check(&tab, compact);
                while ctx.pending() {
                    ctx.iteration(false);
                }
            }
        }
        // Recreated read-only view adopts the same mode, but another build does not.
        toggle(&overview).emit_clicked();
        let recreated = page(&data, None, None, None, view);
        check(&recreated, true);
        let another = page(&data, None, None, None, Default::default());
        check(&another, false);
        window.close();
        while ctx.pending() {
            ctx.iteration(false);
        }
    }

    #[test]
    #[ignore = "requires a GTK display"]
    fn native_skill_socket_badges_stay_round() {
        gtk::init().unwrap();
        let display = gtk::gdk::Display::default().unwrap();
        let css = gtk::CssProvider::new();
        css.load_from_data(include_str!("theme.css"));
        gtk::style_context_add_provider_for_display(
            &display,
            &css,
            gtk::STYLE_PROVIDER_PRIORITY_APPLICATION,
        );

        let w = gtk::Window::builder().default_width(260).build();
        w.add_css_class("planner-app");
        let body = vertical(4);
        let empty = Value::Null;
        let art = serde_json::json!({
            "name": "Socket artwork",
            "art": "gem-ba314d280b505b3eea38.webp",
        });
        let mut cases = vec![];
        for gem in [None, Some(&empty), Some(&art)] {
            for compact in [false, true] {
                let b = socket_button(gem, "A long support name\nwrapped onto line two", compact);
                body.append(&b);
                cases.push((b, compact, if compact { 22 } else { 24 }));
            }
        }
        let conditional = "Vs Frozen: 1,429–2,858 / hit";
        let conditional_art = empty_socket(true, "Conditional skill badge", 21);
        let conditional_header = gem_header(
            &conditional_art,
            "Fragmentation Rounds",
            "Base level 20",
            Some(conditional),
            None,
        );
        let value_label = conditional_header
            .last_child()
            .unwrap()
            .last_child()
            .unwrap()
            .downcast::<gtk::Label>()
            .unwrap();
        body.append(&conditional_header);
        let draft_button = gtk::Button::new();
        let badge = empty_socket(true, "Empty support socket", 21);
        install_socket_control(&draft_button, &badge, "Empty support\nsocket", false);
        cases.push((draft_button.clone(), false, 21));
        body.append(&draft_button);
        w.set_child(Some(&body));
        w.present();
        let cx = gtk::glib::MainContext::default();
        for _ in 0..50 {
            while cx.pending() {
                cx.iteration(false);
            }
            if cases.iter().all(|(b, _, _)| b.width() > 0) {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        for (b, compact, edge) in cases {
            let badge = b.child().unwrap().first_child().unwrap();
            assert_eq!(badge.width(), badge.height(), "socket badge must be square");
            assert!(
                (edge - 2..=edge).contains(&badge.width()),
                "expected {edge}px badge, allocated {}px",
                badge.width()
            );
            if compact {
                assert_eq!(b.width(), b.height(), "compact socket hit target is round");
            } else {
                assert!(b.height() > edge, "the label really forced a tall row");
            }
        }
        assert_eq!(conditional_art.width(), conditional_art.height());
        assert_eq!(value_label.text(), conditional);
        let (text_width, text_height) = value_label.layout().pixel_size();
        assert!(text_width <= value_label.width() && text_height <= value_label.height());
        assert!(!value_label.layout().is_ellipsized());
        w.close();
    }
}

#[cfg(test)]
mod shared_calculation_tests {
    use super::*;
    use serde_json::json;

    #[test]
    #[ignore = "requires a local GTK display"]
    fn native_minion_condition_preview_recalculates_and_restores_verified_baseline() {
        gtk::init().unwrap();
        let data = calc::planned();
        let root = catalog::default_release();
        let box_ = vertical(4);
        let results = Rc::new(std::cell::RefCell::new(Vec::<(bool, f64)>::new()));
        let log = results.clone();
        minion_condition_preview(&box_, None, false, move |out, options| {
            let reports = app_core::skills::evaluate_snapshot_groups(&data, &root, options);
            let dps = reports
                .iter()
                .find(|r| r.name == "Skeletal Brute")
                .unwrap()
                .parts[0]
                .dps
                .unwrap();
            log.borrow_mut().push((options.recent_player_hit, dps));
            out.append(&minor(&format!("{dps:.2}")));
        });
        fn search(w: &gtk::Widget) -> Option<gtk::CheckButton> {
            if w.widget_name() == "skill-recent-hit" {
                return w.clone().downcast().ok();
            }
            let mut child = w.first_child();
            while let Some(node) = child {
                if let Some(check) = search(&node) {
                    return Some(check);
                }
                child = node.next_sibling();
            }
            None
        }
        let check = search(box_.upcast_ref()).unwrap();
        check.set_active(true);
        check.set_active(false);
        let results = results.borrow();
        assert_eq!(results.len(), 3);
        assert!(results[1].0 && results[1].1 > results[0].1);
        assert_eq!(results[2], results[0]);
    }

    #[test]
    #[ignore = "requires a local GTK display"]
    fn native_target_preview_requires_each_relevant_defence() {
        use calc::{damage::TypedDamage, skill_modifiers::DamageType};
        gtk::init().unwrap();
        let body = vertical(4);
        target_preview(
            &body,
            [TargetPreviewHit {
                name: "Verified mixed hit".into(),
                before: [150., 300.],
                parts: vec![
                    TypedDamage {
                        kind: DamageType::Physical,
                        share_bps: None,
                        bounds: [100., 200.],
                    },
                    TypedDamage {
                        kind: DamageType::Cold,
                        share_bps: None,
                        bounds: [50., 100.],
                    },
                ],
            }],
        );
        fn find(w: &gtk::Widget, name: &str) -> Option<gtk::Widget> {
            if w.widget_name() == name {
                return Some(w.clone());
            }
            let mut child = w.first_child();
            while let Some(node) = child {
                if let Some(found) = find(&node, name) {
                    return Some(found);
                }
                child = node.next_sibling();
            }
            None
        }
        find(body.upcast_ref(), "skill-target-defences")
            .unwrap()
            .downcast::<gtk::Expander>()
            .unwrap()
            .set_expanded(true);
        let armour = find(body.upcast_ref(), "skill-target-physical")
            .unwrap()
            .downcast::<gtk::Entry>()
            .unwrap();
        let cold = find(body.upcast_ref(), "skill-target-cold")
            .unwrap()
            .downcast::<gtk::Entry>()
            .unwrap();
        let output = find(body.upcast_ref(), "skill-target-result").unwrap();
        let result = || {
            output
                .first_child()
                .unwrap()
                .downcast::<gtk::Label>()
                .unwrap()
                .text()
        };
        armour.set_text("1000");
        assert!(result().contains("Enter effective resistance"));
        cold.set_text("50");
        assert!(result().contains("75.00–183.33"));
        cold.set_text("");
        assert!(result().contains("Enter effective resistance"));
    }

    #[test]
    #[ignore = "requires a local GTK display"]
    fn native_snapshot_effective_levels_are_planned_only() {
        gtk::init().unwrap();
        let mut planned = calc::planned();
        planned["workspace_id"] = json!(0);
        let ranks = app_core::skills::snapshot_group_ranks(&planned, &catalog::default_release());
        let view = page(&planned, None, None, None, Default::default());
        fn find(w: &gtk::Widget, name: &str) -> Option<gtk::Widget> {
            if w.widget_name() == name {
                return Some(w.clone());
            }
            let mut child = w.first_child();
            while let Some(node) = child {
                if let Some(found) = find(&node, name) {
                    return Some(found);
                }
                child = node.next_sibling();
            }
            None
        }
        let brute = "Metadata/Items/Gems/SkillGemSkeletalBrute";
        for id in [
            "Metadata/Items/Gem/SkillGemEntangle",
            brute,
            "Metadata/Items/Gems/SkillGemVulnerability",
        ] {
            let index = array(&planned["gems"])
                .iter()
                .position(|g| g["id"] == id)
                .unwrap();
            let card = find(view.upcast_ref(), &format!("skill-group-{index}")).unwrap();
            let label = find(&card, "skill-effective-level")
                .unwrap()
                .downcast::<gtk::Label>()
                .unwrap();
            let rank = &ranks[id];
            assert_eq!(
                label.text(),
                format!("Effective Lv {} (+{})", rank.effective, rank.effective - 20)
            );
            if id == brute {
                assert!(label.tooltip_text().unwrap().contains("Minion Mastery"));
            }
        }
        find(view.upcast_ref(), "skill-source-captured")
            .unwrap()
            .downcast::<gtk::Button>()
            .unwrap()
            .emit_clicked();
        let card = find(view.upcast_ref(), "skill-group-0").unwrap();
        assert!(
            find(&card, "skill-effective-level").is_none(),
            "Captured display must not inherit planned gear levels"
        );
        find(view.upcast_ref(), "skill-source-planned")
            .unwrap()
            .downcast::<gtk::Button>()
            .unwrap()
            .emit_clicked();
        assert!(
            find(
                &find(view.upcast_ref(), "skill-group-0").unwrap(),
                "skill-effective-level"
            )
            .is_some()
        );
    }

    #[test]
    #[ignore = "requires a local GTK display"]
    fn native_snapshot_repeatable_dps_renders_one_detail_and_uses_shared_headline() {
        gtk::init().unwrap();
        let mut planned = calc::planned();
        let id = "Metadata/Items/Gems/SkillGemComet";
        planned["gems"] = json!([{"id":id,"name":"Comet","lv":20,"links":[]}]);
        let reports = app_core::skills::evaluate_snapshot_groups(
            &planned,
            &catalog::default_release(),
            Default::default(),
        );
        let value = reports
            .iter()
            .find(|r| r.group_id == id)
            .unwrap()
            .repeatable
            .as_ref()
            .unwrap();
        let view = page(&planned, None, None, None, Default::default());
        fn count(w: &gtk::Widget, label: &str, counts: &mut (usize, usize)) {
            if let Some(text) = w.downcast_ref::<gtk::Label>() {
                if text.text() == label {
                    counts.0 += 1;
                }
                if w.widget_name() == "repeatable-player-hit-dps" {
                    assert!(text.text().contains("one landed hit per use"));
                    counts.1 += 1;
                }
            }
            let mut next = w.first_child();
            while let Some(node) = next {
                count(&node, label, counts);
                next = node.next_sibling();
            }
        }
        let mut counts = (0, 0);
        count(view.upcast_ref(), &repeatable_headline(value), &mut counts);
        assert!(counts.0 >= 1, "{counts:?}");
        assert_eq!(counts.1, 1, "{counts:?}");
    }

    #[test]
    #[ignore = "requires a local GTK display"]
    fn native_action_timing_evidence_never_claims_hit_frequency() {
        gtk::init().unwrap();
        let data = json!({"id":"Metadata/Items/Gems/SkillGemFrostBomb","lv":20});
        let rows =
            app_core::skills::snapshot_action_timing(&data, &[], &catalog::default_release());
        let body = vertical(4);
        timing_evidence(&body, &rows);
        let expander = body
            .first_child()
            .unwrap()
            .downcast::<gtk::Expander>()
            .unwrap();
        expander.set_expanded(true);
        let details = expander.child().unwrap().downcast::<gtk::Box>().unwrap();
        let line = details
            .last_child()
            .unwrap()
            .downcast::<gtk::Label>()
            .unwrap()
            .text();
        assert!(line.contains("0.800 s listed action time"), "{line}");
        assert!(line.contains("6.000 s base cooldown"), "{line}");
        assert!(line.contains("1 stored use"), "{line}");
        assert!(!line.contains("DPS") && !line.contains("hits/s"), "{line}");
    }

    #[test]
    #[ignore = "requires a local GTK display"]
    fn native_brute_command_card_keeps_frozen_explosion_and_timings_separate() {
        gtk::init().unwrap();
        let mut planned = calc::planned();
        let id = "Metadata/Items/Gems/SkillGemSkeletalBrute";
        planned["gems"] = json!([{"id":id,"name":"Skeletal Brute","lv":20,"links":[]}]);
        let view = page(&planned, None, None, None, Default::default());
        fn inspect(widget: &gtk::Widget, lines: &mut Vec<String>) {
            if let Some(label) = widget.downcast_ref::<gtk::Label>() {
                lines.push(label.text().into());
            }
            let mut next = widget.first_child();
            while let Some(node) = next {
                inspect(&node, lines);
                next = node.next_sibling();
            }
        }
        let mut lines = Vec::new();
        inspect(view.upcast_ref(), &mut lines);
        assert!(
            lines
                .iter()
                .any(|s| s == "Minion command · Shattering Roar")
        );
        assert!(lines.iter().any(|s| s.starts_with("7983.0–11974.0 base Cold damage per explosion from consuming Freeze on one frozen target")));
        assert!(
            lines.iter().any(
                |s| s == "Player command: 83 base Mana before links · 1.00 s listed cast time."
            )
        );
        assert!(lines.iter().any(|s| s
            == "Minion action: 1.00 s listed action time · 3.00 s base cooldown · 1 stored use."));
        assert!(
            !lines
                .iter()
                .any(|s| s.contains("Shattering Roar") && s.contains("DPS"))
        );
        let unrecorded = vertical(4);
        minion_command_evidence(&unrecorded, id, None, &catalog::default_release());
        lines.clear();
        inspect(unrecorded.upcast_ref(), &mut lines);
        assert!(lines.iter().any(|s| s.contains("Record a legal rank")));
        assert!(!lines.iter().any(|s| s.contains("7983")));
    }

    #[test]
    #[ignore = "requires a local GTK display"]
    fn native_clasped_sceptre_aura_never_displays_its_chill_basis_as_hit_damage() {
        gtk::init().unwrap();
        let mut planned = calc::planned();
        planned["gems"]
            .as_array_mut()
            .unwrap()
            .retain(|g| g["id"] == calc::item_grant::HEART_OF_ICE);
        fn inspect(widget: &gtk::Widget, lines: &mut Vec<String>) {
            if let Some(label) = widget.downcast_ref::<gtk::Label>() {
                lines.push(label.text().into());
            }
            let mut next = widget.first_child();
            while let Some(node) = next {
                inspect(&node, lines);
                next = node.next_sibling();
            }
        }
        let mut lines = Vec::new();
        inspect(
            page(&planned, None, None, None, Default::default()).upcast_ref(),
            &mut lines,
        );
        assert!(
            lines
                .iter()
                .any(|s| s == "Clasped Sceptre · recorded planned rank 13")
        );
        assert!(
            lines
                .iter()
                .any(|s| s == "Enemies in your Presence have 16% less Freeze Threshold.")
        );
        assert!(lines.iter().any(|s| s == "Chills enemies in your Presence as though dealing 1247–1871 Cold damage. This does not hit."));
        assert!(
            !lines
                .iter()
                .any(|s| s == "Skill damage" || s.contains("tooltip DPS"))
        );
        planned["items"]
            .as_array_mut()
            .unwrap()
            .retain(|i| i["id"] != calc::item_grant::CLASPED_SCEPTRE);
        lines.clear();
        inspect(
            page(&planned, None, None, None, Default::default()).upcast_ref(),
            &mut lines,
        );
        assert!(
            lines
                .iter()
                .any(|s| s.contains("An exact equipped Clasped Sceptre"))
        );
        assert!(!lines.iter().any(|s| s.contains("1247–1871")));
    }

    #[test]
    fn subtotal_headline_names_the_only_supported_alternate() {
        let equipment = [json!({
            "name": "Crossbow test", "slot": "main", "category": "Crossbows",
            "catalog_base_units": true, "craft_exact": true,
            "properties": {"physical_damage_min": 100, "physical_damage_max": 200},
            "craft_stats": [["attack_skill_gem_level_+", 5]]
        })];
        let mut report = calc::damage::draft_from_equipment(
            "Metadata/Items/Gem/SkillGemFragmentationRounds",
            Some(20),
            &[],
            None,
            &equipment,
        )
        .unwrap();
        assert_eq!(report.effective_level, 25);
        // The exact rank-25 primary slot is now proven by the client.
        assert_eq!(report.parts.len(), 2);
        let primary = damage_headline(&report).unwrap();
        assert!(primary.starts_with("Projectile: "), "{primary}");
        // Independently exercise a genuinely alternate-only display shape
        // without relying on a known missing game-data row as the fixture.
        report.parts.retain(|p| p.name.starts_with("Vs Frozen"));
        assert_eq!(report.parts.len(), 1);
        let headline = damage_headline(&report).unwrap();
        assert!(headline.starts_with("Vs Frozen: "), "{headline}");
        assert!(headline.ends_with(" / hit") && !headline.contains("DPS"));
    }

    #[test]
    fn same_display_name_never_matches_another_exact_gem() {
        let mut reports = calc::damage::evaluate(&calc::planned(), MinionOptions::default());
        let mut other = reports
            .iter()
            .find(|r| r.name == "Entangle")
            .unwrap()
            .clone();
        let other_id = "TestOtherGem";
        other.group_id = other_id.into();
        reports.push(other);
        let selected = for_group(&reports, &json!({"id":other_id,"name":"Entangle"}));
        assert_eq!(selected.len(), 1);
        assert_eq!(selected[0].group_id, other_id);
        assert!(for_group(&reports, &json!({"id":"UnknownGem","name":"Entangle"})).is_empty());
    }
}
