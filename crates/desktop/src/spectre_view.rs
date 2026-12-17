//! Read-only browser over patch-pinned Spectre records.
use crate::{content, heading, label, scrolled, vertical};
use catalog::spectres::{
    ActionFilter, ActionKind, Catalog, DamageFilter, DamageType, Order, Spectre,
};
use gtk::prelude::*;
use gtk4 as gtk;
use std::cell::{Cell, RefCell};
use std::rc::Rc;

const PAGE_SIZE: usize = 96;

pub(super) fn render_detail(catalog: &Catalog, row: &Spectre) -> String {
    let optional = |v: Option<f64>, f: &dyn Fn(f64) -> String| {
        v.map(f)
            .unwrap_or_else(|| "Not supplied by pinned source".into())
    };
    let other_shown = ["Fire", "Cold", "Lightning", "Chaos"]
        .into_iter()
        .zip(row.resists)
        .map(|(name, amount)| format!("{name} {amount:+}%"))
        .collect::<Vec<_>>()
        .join(" · ");
    let mut out = format!(
        "{}\n{}\n\nBinding and locations\n{} Spirit before build modifiers · {}\n{}\n\nBound Spectre template\nLife ×{} · damage ×{} (base spread ±{}%)\nAttack time {} · base crit chance {}%\nResistances: {}\nArmour: {}\nEvasion: {}\nEnergy shield: {}\nLife regeneration: not supplied by pinned source\nAccuracy: {}\nMovement speed: {}\n",
        row.name,
        row.id,
        row.spirit,
        row.family,
        if row.locations.is_empty() {
            "Location not supplied by pinned source".into()
        } else {
            row.locations.join(" · ")
        },
        row.life_multiplier,
        row.damage_multiplier,
        row.damage_spread * 100.0,
        if row.attack_time_s > 0.0 {
            format!("{} s (template)", row.attack_time_s)
        } else {
            "not supplied (source field is zero)".into()
        },
        row.crit_chance_percent,
        other_shown,
        optional(row.armour_multiplier, &|v| { format!("×{v} base") }),
        optional(row.evasion_multiplier, &|v| { format!("×{v} base") }),
        optional(row.energy_shield_life_fraction, &|v| {
            format!("{}% of base life", v * 100.0)
        }),
        optional(row.accuracy_multiplier, &|v| format!("×{v} base")),
        optional(row.movement_speed_raw, &|v| format!(
            "{} m/s base",
            v / 10.0
        )),
    );
    if !row.tags.is_empty() {
        out.push_str(&format!("Tags: {}\n", row.tags.join(", ")));
    }
    out.push_str("\nActions\nTiming and cooldown are raw skill-record fields, not effective stats or AI use rates.\n");
    if row.actions.is_empty() {
        out.push_str("No actions supplied by pinned source.\n");
    }
    for id in &row.actions {
        if let Some(action) = catalog.action(id) {
            let kinds = action
                .classified_types
                .iter()
                .filter(|s| matches!(s.as_str(), "Attack" | "Spell"))
                .map(String::as_str)
                .collect::<Vec<_>>();
            let name = action
                .pob_name
                .as_deref()
                .or(action.game_name.as_deref())
                .unwrap_or("Unnamed action");
            let kinds = if kinds.is_empty() {
                "Attack/Spell tag not supplied".into()
            } else {
                kinds.join(" / ")
            };
            out.push_str(&format!(
                "• {name} · {kinds} · cast time field {}",
                if action.cast_time_ms > 0 {
                    format!("{} ms", action.cast_time_ms)
                } else {
                    "zero (no usable timing)".into()
                }
            ));
            let elements = action
                .damage_evidence
                .keys()
                .map(|t| t.label())
                .collect::<Vec<_>>();
            if elements.is_empty() {
                out.push_str(" · damage type not recorded here");
            } else {
                out.push_str(&format!(" · recorded damage: {}", elements.join(" / ")));
            }
            if let Some(ms) = action.cooldown_ms {
                out.push_str(&format!(" · cooldown field {ms} ms"));
            }
            if let Some(uses) = action.stored_uses {
                out.push_str(&format!(" · stored uses {uses}"));
            }
            if action.uses_animation_length {
                out.push_str(" · animation-derived timing");
            }
            out.push_str(&format!("\n  {id}"));
            if let Some(name) = action.game_name.as_deref()
                && Some(name) != action.pob_name.as_deref()
                && action.pob_name.is_some()
            {
                out.push_str(&format!(" · game label {name}"));
            }
            out.push('\n');
            for (element, stats) in &action.damage_evidence {
                out.push_str(&format!(
                    "  {} evidence: {}\n",
                    element.label(),
                    stats.join(", ")
                ));
            }
        } else {
            out.push_str(&format!("• {id} · detail not in pinned skill data\n"));
        }
    }
    if let Some(duplicate) = catalog
        .coverage
        .duplicate_definitions
        .iter()
        .find(|duplicate| duplicate.id == row.id)
    {
        out.push_str(&format!(
            "\nSource lists this ID {} times. The published stat/location projection agrees between definitions; this is one variant, not multiple.\n",
            duplicate.definitions
        ));
    }
    out.push_str(&format!(
        "\nSources\n{}\n{}\n{}\n{}\n\nCommunity observations and historical game values are not applied here. This offline tab does not edit your minions.\n",
        catalog.source_release, catalog.source_url, catalog.actions_url, catalog.repoe_url
    ));
    out
}

fn build(catalog: &'static Catalog) -> gtk::Box {
    let root = content();
    root.append(&heading("Spectres"));
    let c = &catalog.coverage;
    let coverage = label(&format!(
        "{} pinned native IDs from {} source definitions ({} duplicate IDs). {} of {} distinct action IDs matched an exact skill record; {} unresolved. {} have explicit damage-type evidence; {} have a recorded cooldown field. Missing evidence is not evidence that a Spectre lacks a damage type.",
        c.unique_native_ids,
        c.source_definitions,
        c.duplicate_definitions.len(),
        c.resolved_action_ids,
        c.distinct_action_ids,
        c.unresolved_action_ids,
        c.action_ids_with_damage_evidence,
        c.action_ids_with_cooldown
    ));
    coverage.add_css_class("planner-note");
    root.append(&coverage);
    let search = gtk::SearchEntry::builder()
        .placeholder_text("Search name, location or native ID")
        .hexpand(true)
        .build();
    search.set_widget_name("spectre-search");
    root.append(&search);

    let families = catalog.families().into_iter().collect::<Vec<_>>();
    let choices = std::iter::once("All families")
        .chain(families.iter().copied())
        .collect::<Vec<_>>();
    let family = gtk::DropDown::from_strings(&choices);
    family.set_widget_name("spectre-family");
    family.update_property(&[gtk::accessible::Property::Label("Spectre family")]);
    let action_kind =
        gtk::DropDown::from_strings(&["Any action", "Attacks", "Spells", "Unclassified actions"]);
    action_kind.set_widget_name("spectre-action-kind");
    action_kind.update_property(&[gtk::accessible::Property::Label("Spectre action type")]);
    let damage_choices = std::iter::once("Any damage type")
        .chain(DamageType::ALL.into_iter().map(DamageType::label))
        .chain(std::iter::once("No damage-type evidence"))
        .collect::<Vec<_>>();
    let damage = gtk::DropDown::from_strings(&damage_choices);
    damage.set_widget_name("spectre-action-damage");
    damage.update_property(&[gtk::accessible::Property::Label(
        "Recorded action damage type",
    )]);
    damage.set_tooltip_text(Some("Matches explicit damage stats on the same recorded action, not the Spectre's resistances or a build's final damage."));
    let order =
        gtk::DropDown::from_strings(&["Name", "Spirit: low to high", "Spirit: high to low"]);
    order.set_widget_name("spectre-order");
    order.update_property(&[gtk::accessible::Property::Label("Sort Spectres")]);
    let controls = gtk::FlowBox::builder()
        .homogeneous(false)
        .max_children_per_line(4)
        .selection_mode(gtk::SelectionMode::None)
        .column_spacing(6)
        .row_spacing(4)
        .build();
    controls.insert(&family, -1);
    controls.insert(&action_kind, -1);
    controls.insert(&damage, -1);
    controls.insert(&order, -1);
    let previous = gtk::Button::with_label("Previous page");
    let next = gtk::Button::with_label("Next page");
    controls.insert(&previous, -1);
    controls.insert(&next, -1);
    let status = label("");
    status.set_widget_name("spectre-summary");
    controls.insert(&status, -1);
    root.append(&controls);
    let list = gtk::ListBox::new();
    list.add_css_class("boxed-list");
    list.set_widget_name("spectre-rows");
    let detail = gtk::TextView::builder()
        .editable(false)
        .wrap_mode(gtk::WrapMode::WordChar)
        .top_margin(10)
        .bottom_margin(10)
        .left_margin(10)
        .right_margin(10)
        .build();
    detail.set_widget_name("spectre-detail");
    let split = gtk::Paned::builder()
        .orientation(gtk::Orientation::Horizontal)
        .wide_handle(true)
        .vexpand(true)
        .position(320)
        .build();
    split.set_start_child(Some(&scrolled(&list)));
    split.set_end_child(Some(&scrolled(&detail)));
    root.append(&split);
    let page = Rc::new(Cell::new(0));
    let subset = Rc::new(RefCell::new(Vec::<&'static Spectre>::new()));
    {
        let detail = detail.clone();
        let subset = subset.clone();
        list.connect_row_selected(move |_, row| {
            let rows = subset.borrow();
            let text = row
                .and_then(|r| rows.get(r.index() as usize))
                .map(|r| render_detail(catalog, r))
                .unwrap_or_else(|| "Select a Spectre to inspect the pinned record.".into());
            detail.buffer().set_text(&text);
        });
    }
    let render: Rc<dyn Fn()> = {
        let search = search.downgrade();
        let family = family.downgrade();
        let action_kind = action_kind.downgrade();
        let damage = damage.downgrade();
        let order = order.downgrade();
        let list = list.downgrade();
        let status = status.downgrade();
        let previous = previous.downgrade();
        let next = next.downgrade();
        let page = page.clone();
        Rc::new(move || {
            let (
                Some(search),
                Some(family),
                Some(action_kind),
                Some(damage),
                Some(order),
                Some(list),
                Some(status),
                Some(previous),
                Some(next),
            ) = (
                search.upgrade(),
                family.upgrade(),
                action_kind.upgrade(),
                damage.upgrade(),
                order.upgrade(),
                list.upgrade(),
                status.upgrade(),
                previous.upgrade(),
                next.upgrade(),
            )
            else {
                return;
            };
            let filter = ActionFilter {
                kind: match action_kind.selected() {
                    1 => Some(ActionKind::Attack),
                    2 => Some(ActionKind::Spell),
                    3 => Some(ActionKind::Unclassified),
                    _ => None,
                },
                damage: match damage.selected() {
                    1..=5 => Some(DamageFilter::Recorded(
                        DamageType::ALL[damage.selected() as usize - 1],
                    )),
                    6 => Some(DamageFilter::Unrecorded),
                    _ => None,
                },
            };
            let rows = catalog.search_actions(
                &search.text(),
                (family.selected() as usize)
                    .checked_sub(1)
                    .and_then(|i| families.get(i).copied()),
                match order.selected() {
                    1 => Order::LeastSpirit,
                    2 => Order::MostSpirit,
                    _ => Order::Name,
                },
                filter,
            );
            page.set(page.get().min(rows.len().saturating_sub(1) / PAGE_SIZE));
            let offset = page.get() * PAGE_SIZE;
            let end = (offset + PAGE_SIZE).min(rows.len());
            while let Some(w) = list.first_child() {
                list.remove(&w);
            }
            subset.replace(rows[offset..end].to_vec());
            for row in &rows[offset..end] {
                let b = vertical(2);
                for (line, css) in [
                    (row.name.clone(), "title-3"),
                    (
                        format!("{} · {} Spirit", row.family, row.spirit),
                        "planner-note",
                    ),
                    (
                        row.id.rsplit('/').next().unwrap_or(&row.id).into(),
                        "dim-label",
                    ),
                ] {
                    let l = label(&line);
                    l.add_css_class(css);
                    l.set_wrap_mode(gtk::pango::WrapMode::WordChar);
                    b.append(&l);
                }
                list.append(&b);
            }
            if let Some(first) = list.row_at_index(0) {
                list.select_row(Some(&first));
            }
            let start = if rows.is_empty() { 0 } else { offset + 1 };
            status.set_text(&format!("{start}–{end} of {}", rows.len()));
            previous.set_sensitive(offset != 0);
            next.set_sensitive(end < rows.len());
        })
    };
    {
        let page = page.clone();
        let render = render.clone();
        search.connect_search_changed(move |_| {
            page.set(0);
            render();
        });
    }
    for control in [family, action_kind, damage, order] {
        let page = page.clone();
        let render = render.clone();
        control.connect_selected_notify(move |_| {
            page.set(0);
            render();
        });
    }
    {
        let page = page.clone();
        let render = render.clone();
        previous.connect_clicked(move |_| {
            page.set(page.get().saturating_sub(1));
            render();
        });
    }
    {
        let page = page.clone();
        let render = render.clone();
        next.connect_clicked(move |_| {
            page.set(page.get() + 1);
            render();
        });
    }
    render();
    root
}

pub(super) fn page() -> gtk::Box {
    let host = vertical(0);
    host.connect_map(|b| {
        if b.first_child().is_none() {
            match catalog::spectres::load() {
                Ok(data) => b.append(&build(data)),
                Err(error) => b.append(&label(error)),
            }
        }
    });
    host
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    #[ignore = "requires an isolated native GTK display"]
    fn native_codex_spectres_search_filter_and_select() {
        gtk::init().unwrap();
        let data = catalog::spectres::load().unwrap();
        let tab = page();
        let win = gtk::Window::builder()
            .default_width(940)
            .default_height(680)
            .child(&tab)
            .build();
        win.present();
        fn named(w: &gtk::Widget, name: &str) -> Option<gtk::Widget> {
            if w.widget_name() == name {
                return Some(w.clone());
            }
            let mut child = w.first_child();
            while let Some(w) = child {
                child = w.next_sibling();
                if let Some(found) = named(&w, name) {
                    return Some(found);
                }
            }
            None
        }
        let get = |name| named(tab.upcast_ref(), name).unwrap();
        let query = get("spectre-search")
            .downcast::<gtk::SearchEntry>()
            .unwrap();
        let family = get("spectre-family").downcast::<gtk::DropDown>().unwrap();
        let tally = get("spectre-summary").downcast::<gtk::Label>().unwrap();
        let detail = get("spectre-detail").downcast::<gtk::TextView>().unwrap();
        let family_index =
            |name| 1 + data.families().iter().position(|v| *v == name).unwrap() as u32;
        assert_eq!(tally.text(), "1–96 of 609");
        query.set_text("Metadata/Monsters/PlagueBringer/PlagueBringer");
        family.set_selected(family_index("Beast")); // Recompute synchronously using the current search.
        assert_eq!(tally.text(), "1–1 of 1");
        let text = detail.buffer().text(
            &detail.buffer().start_iter(),
            &detail.buffer().end_iter(),
            false,
        );
        assert!(
            text.contains("84 Spirit") && text.contains("Fire -30%"),
            "{text}"
        );
        family.set_selected(family_index("Humanoid"));
        assert_eq!(tally.text(), "0–0 of 0");
        family.set_selected(0);
        query.set_text("Metadata/Monsters/CrazedCannibalPicts/PictFemaleBow");
        let kind = get("spectre-action-kind")
            .downcast::<gtk::DropDown>()
            .unwrap();
        let damage = get("spectre-action-damage")
            .downcast::<gtk::DropDown>()
            .unwrap();
        kind.set_selected(1);
        damage.set_selected(5);
        assert!(tally.text().starts_with("1–"), "{tally:?}");
        let text = detail.buffer().text(
            &detail.buffer().start_iter(),
            &detail.buffer().end_iter(),
            false,
        );
        assert!(text.contains("recorded damage: Chaos"), "{text}");
        query.set_text("Metadata/Monsters/BloodClan/BloodClanCaster");
        damage.set_selected(3);
        assert_eq!(tally.text(), "0–0 of 0");
        kind.set_selected(2);
        assert_eq!(tally.text(), "1–1 of 1");
        win.close();
    }

    #[test]
    fn spectre_defences_use_direct_pinned_factors() {
        let c = catalog::spectres::load().unwrap();
        let row = c
            .lookup("Metadata/Monsters/LeagueAbyss/Lightless/Cocoon3Spectre")
            .unwrap();
        let text = render_detail(c, row);
        assert!(text.contains("Armour: ×0.4 base"), "{text}");
        assert!(!text.contains("Armour: ×1.4"), "{text}");
    }

    #[test]
    fn spectre_details_state_evidence_and_unknown_values() {
        let c = catalog::spectres::load().unwrap();
        let row = c
            .lookup("Metadata/Monsters/PlagueBringer/PlagueBringer")
            .unwrap();
        let text = render_detail(c, row);
        for needle in [
            "84 Spirit",
            "Mawdun Quarry (Act 2)",
            "Fire -30%",
            "Life ×2",
            "Life regeneration: not supplied",
            "Basic Attack",
            "DTTPlagueBringerDash",
            "cooldown field 12000 ms",
            "not effective stats or AI use rates",
        ] {
            assert!(text.contains(needle), "{needle}");
        }
    }
}
