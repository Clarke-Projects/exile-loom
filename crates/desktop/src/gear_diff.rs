use gtk::prelude::*;
use gtk4 as gtk;
use serde_json::Value;
use std::collections::{BTreeMap, BTreeSet};
use std::rc::Rc;

const SLOTS: &[(&str, &str)] = &[
    ("main", "Main hand"),
    ("off", "Off hand"),
    ("head", "Helmet"),
    ("body", "Body armour"),
    ("amulet", "Amulet"),
    ("ring1", "Left ring"),
    ("ring2", "Right ring"),
    ("gloves", "Gloves"),
    ("boots", "Boots"),
    ("belt", "Belt"),
    ("life", "Life flask"),
    ("mana", "Mana flask"),
    ("charm1", "Charm 1"),
    ("charm2", "Charm 2"),
    ("charm3", "Charm 3"),
];

pub fn captured_slots<'a>(c: &'a Value, active: &str) -> BTreeMap<&'a str, &'a Value> {
    let set = c["current"]["weaponSet"].as_str().unwrap_or("I");
    let current = (active == set).then_some(&c["current"]);
    let mut selected = BTreeMap::new();
    for (key, value) in c["slots"].as_object().into_iter().flatten() {
        if value["weaponSet"].as_str().is_none_or(|tag| tag == active)
            && !current
                .and_then(|m| m["omittedSlots"].as_array())
                .is_some_and(|x| x.iter().any(|k| k.as_str() == Some(key.as_str())))
        {
            selected.insert(key.as_str(), value);
        }
    }
    if let Some(m) = current {
        selected.extend(
            m["slots"]
                .as_object()
                .into_iter()
                .flatten()
                .map(|(key, value)| (key.as_str(), value)),
        );
    }
    selected
}

fn slots(model: &Value) -> BTreeMap<&str, &Value> {
    let mut out = BTreeMap::new();
    if let Some(items) = model["items"].as_array() {
        for item in items {
            if let Some(slot) = item["slot"].as_str() {
                out.insert(slot, item);
            }
        }
    } else {
        return captured_slots(model, "I");
    }
    out
}

fn lines(item: &Value) -> Vec<&str> {
    ["innate", "lines"]
        .into_iter()
        .flat_map(|key| item[key].as_array().into_iter().flatten())
        .filter_map(Value::as_str)
        .flat_map(str::lines)
        .collect()
}

// Require identical wording (including units) around one number. Ranges, compound
// lines and duplicate templates never receive a fabricated numeric delta.
fn roll(line: &str) -> Option<((&str, &str), f64)> {
    let start = line.find(|c: char| c.is_ascii_digit())?;
    let end = line[start..]
        .find(|c: char| !(c.is_ascii_digit() || c == '.'))
        .map_or(line.len(), |offset| start + offset);
    let tail = &line[end..];
    if tail.bytes().any(|b| b.is_ascii_digit()) {
        return None;
    }
    let prefix = &line[..start];
    let sign = if prefix.ends_with('-') || prefix.ends_with('−') {
        -1.0
    } else {
        1.0
    };
    let n = line[start..end].parse::<f64>().ok()?;
    n.is_finite().then_some(((prefix, tail), sign * n))
}

fn comparison<'a>(
    left: &[&'a str],
    right: &[&'a str],
) -> Vec<(Option<&'a str>, Option<&'a str>, Option<f64>)> {
    let mut used = vec![false; right.len()];
    let mut rows = Vec::new();
    for &a in left {
        let candidate = roll(a).and_then(|(key, n)| {
            if left
                .iter()
                .filter(|x| roll(x).is_some_and(|(k, _)| k == key))
                .count()
                != 1
            {
                return None;
            }
            let mut candidates = right.iter().enumerate().filter_map(|(i, b)| {
                let (k, r) = roll(b)?;
                (k == key).then_some((i, r))
            });
            let (i, r) = candidates.next()?;
            (candidates.next().is_none() && !used[i]).then_some((i, r - n))
        });
        let (index, delta) = if let Some((i, d)) = candidate {
            (Some(i), Some(d))
        } else {
            (
                right
                    .iter()
                    .enumerate()
                    .find(|(i, b)| !used[*i] && a == **b)
                    .map(|(i, _)| i),
                None,
            )
        };
        let b = index.map(|i| {
            used[i] = true;
            right[i]
        });
        rows.push((Some(a), b, delta));
    }
    for (i, &b) in right.iter().enumerate() {
        if !used[i] {
            rows.push((None, Some(b), None));
        }
    }
    rows
}

fn text(s: &str) -> gtk::Label {
    gtk::Label::builder()
        .label(s)
        .xalign(0.0)
        .wrap(true)
        .wrap_mode(gtk::pango::WrapMode::WordChar)
        .selectable(true)
        .build()
}

fn heading(s: &str) -> gtk::Label {
    let l = text(s);
    l.add_css_class("title-3");
    l
}

fn item_summary(i: &Value) -> gtk::Box {
    let b = gtk::Box::new(gtk::Orientation::Vertical, 6);
    b.append(&heading(i["name"].as_str().unwrap_or("Not recorded")));
    for key in ["rarity", "evidence", "corruption", "grantedPassive"] {
        if let Some(s) = i[key].as_str() {
            b.append(&text(s));
        }
    }
    if let Some(level) = i["ilvl"].as_u64() {
        b.append(&text(&format!("Item level {level}")));
    }
    if let Some(props) = i["properties"].as_object() {
        for (key, v) in props {
            if let Some((key, value)) =
                crate::armory::item_property(key, v, i["catalog_base_units"] == true)
            {
                b.append(&text(&format!("{key}: {value}")));
            }
        }
    }
    if let Some(sockets) = i["sockets"].as_array() {
        if sockets.is_empty() {
            b.append(&text("No socket entries."));
        }
        for (index, s) in sockets.iter().enumerate() {
            let value = match s["state"].as_str() {
                Some("empty") => "Empty",
                _ => s["name"]
                    .as_str()
                    .or_else(|| s["augment"]["name"].as_str())
                    .or_else(|| s["effect"].as_str())
                    .unwrap_or("Unknown"),
            };
            b.append(&text(&format!("Socket {}: {value}", index + 1)));
        }
    } else {
        b.append(&text("Socket contents not recorded."));
    }
    b
}

/// A game's item header already incorporates its own local Spirit roll. A
/// structured planner record stores base Spirit and that local roll separately.
fn item_spirit(v: &Value) -> Option<(u64, &'static str)> {
    if let Some(recorded) = v["properties"]["Spirit"].as_u64() {
        return Some((recorded, "in-game item header"));
    }
    let base = v["properties"]["spirit"].as_f64()?;
    let rolls = v["stats"].as_array()?;
    let mut local = 0.;
    for r in rolls.iter().filter(|r| r[0] == "local_spirit_+%") {
        local += r[1].as_f64()?;
    }
    let value = (base * (1. + local / 100.) + 1e-8).floor();
    (value.is_finite() && value >= 0.).then_some((value as u64, "base plus local roll"))
}
struct Impact {
    player: [calc::Report; 2],
    resources: [calc::recovery::ResourceReport; 2],
}
fn impact(before: &Value, after: &Value, slot: &str) -> Result<Option<Impact>, String> {
    builds::rolls::verify_model(before).map_err(|e| e.to_string())?;
    builds::rolls::verify_model(after).map_err(|e| e.to_string())?;
    let target = slots(after)
        .get(slot)
        .ok_or("No target item in this slot.")?
        .to_owned();
    let mut candidate = before.clone();
    let src = candidate["items"]
        .as_array_mut()
        .and_then(|items| items.iter_mut().find(|i| i["slot"] == slot))
        .ok_or("No source item in this slot.")?;
    if src == target
        && builds::socket_projection::slot_record(before, slot)
            == builds::socket_projection::slot_record(after, slot)
    {
        return Ok(None);
    }
    *src = target.clone();
    let old_rune = builds::socket_projection::slot_record(before, slot);
    let new_rune = builds::socket_projection::slot_record(after, slot);
    builds::socket_projection::swap_slot_overlay(&mut candidate, after, slot);
    builds::rolls::verify_model(&candidate).map_err(|e| e.to_string())?;
    let o = calc::recovery::RecoveryOptions::default();
    let a = builds::socket_projection::evaluate(before).map_err(|e| e.to_string())?;
    let b = builds::socket_projection::evaluate(&candidate).map_err(|e| e.to_string())?;
    if old_rune == new_rune && a.fixture == b.fixture {
        return Ok(None);
    }
    Ok(Some(Impact {
        player: [calc::evaluate(&a.fixture)?, calc::evaluate(&b.fixture)?],
        resources: [
            calc::recovery::evaluate(&a.fixture, o)?,
            calc::recovery::evaluate(&b.fixture, o)?,
        ],
    }))
}
fn triple(a: f64, b: f64, digits: usize) -> String {
    let d = b - a;
    if d.abs() < 0.5 * 10f64.powi(-(digits as i32)) {
        format!("{a:.digits$} → {b:.digits$} · no change")
    } else {
        format!("{a:.digits$} → {b:.digits$} · {d:+.digits$}")
    }
}
fn append_impact(box_: &gtk::Box, v: &Impact) {
    let [a, b] = &v.player;
    let [x, y] = &v.resources;
    let grid = gtk::Grid::builder()
        .column_spacing(16)
        .row_spacing(6)
        .build();
    let mut row = 0;
    let mut add = |n: &str, s: String| {
        grid.attach(&text(n), 0, row, 1, 1);
        grid.attach(&text(&s), 1, row, 1, 1);
        row += 1;
    };
    add(
        "Entangle effective level",
        triple(a.effective as f64, b.effective as f64, 0),
    );
    add("Entangle Fissure tooltip DPS", triple(a.dps, b.dps, 2));
    add(
        "Entangle held cast mana/s",
        triple(a.mana_per_second, b.mana_per_second, 2),
    );
    add("Maximum Mana", triple(x.maximum_mana, y.maximum_mana, 0));
    add(
        "Mana regeneration/s · lower bound",
        triple(x.mana_regen[0], y.mana_regen[0], 1),
    );
    add(
        "Energy Shield · lower bound",
        triple(x.maximum_es[0], y.maximum_es[0], 0),
    );
    add(
        "ES recharge/s · lower bound",
        triple(x.es_recharge[0], y.es_recharge[0], 1),
    );
    add("Maximum Spirit", triple(x.spirit_total, y.spirit_total, 0));
    add(
        "Unreserved Spirit",
        triple(x.spirit_unreserved, y.spirit_unreserved, 0),
    );
    box_.append(&grid);
    box_.append(&text("Only the selected slot changed; all other source gear, skills and passives stayed fixed. These metrics do not cover every affix, including resistance, Presence, minion-only and low-life effects."));
}
fn layout(
    content: &gtk::Box,
    a: &Value,
    b: &Value,
    comparison_context: Option<(&Value, &Value, &str)>,
) {
    while let Some(w) = content.first_child() {
        content.remove(&w);
    }
    let pair = gtk::Box::new(gtk::Orientation::Horizontal, 24);
    pair.set_homogeneous(true);
    pair.append(&item_summary(a));
    pair.append(&item_summary(b));
    content.append(&pair);
    if let (Some((a, ak)), Some((b, bk))) = (item_spirit(a), item_spirit(b)) {
        let d = b as i64 - a as i64;
        content.append(&text(&format!(
            "Item Spirit: {a} ({ak}) → {b} ({bk}) · {d:+} before character-wide modifiers."
        )));
    }
    content.append(&heading("Modifier changes"));
    let rows = comparison(&lines(a), &lines(b));
    if rows.is_empty() {
        content.append(&text("No modifier values were recorded for either item."));
    }
    let grid = gtk::Grid::builder()
        .column_spacing(16)
        .row_spacing(8)
        .column_homogeneous(true)
        .build();
    for (i, s) in ["Source roll", "Target roll", "Change"].iter().enumerate() {
        grid.attach(&heading(s), i as i32, 0, 1, 1);
    }
    for (i, (a, b, d)) in rows.into_iter().enumerate() {
        let delta = if let Some(d) = d {
            if d.abs() < 1e-10 {
                "Same roll".to_owned()
            } else {
                let unit = if a.is_some_and(|s| s.contains('%')) {
                    " pp"
                } else {
                    ""
                };
                format!("{d:+.4}")
                    .trim_end_matches('0')
                    .trim_end_matches('.')
                    .to_owned()
                    + unit
            }
        } else if a.is_some() && b.is_some() {
            "Same text".to_owned()
        } else {
            "No matching recorded roll".to_owned()
        };
        for (col, s) in [
            a.unwrap_or("Not recorded"),
            b.unwrap_or("Not recorded"),
            &delta,
        ]
        .into_iter()
        .enumerate()
        {
            grid.attach(&text(s), col as i32, i as i32 + 1, 1, 1);
        }
    }
    content.append(&grid);
    content.append(&text("Missing values are not zero."));
    content.append(&heading("One-slot build impact"));
    if let Some((before, after, slot)) = comparison_context {
        match impact(before, after, slot) {
            Ok(Some(v)) => append_impact(content, &v),
            Ok(None) => content.append(&text(
                "No supported rolls in this slot differ from the unedited plan.",
            )),
            Err(e) => content.append(&text(&format!("No calculation: {e}"))),
        }
    } else {
        content.append(&text("Not calculated for this capture: complete normalized gear, skills and passives for the same in-game weapon set were not recorded. Compare a native edited copy with the bundled plan for exact supported roll effects."));
    }
}

pub(super) fn saved_sets(
    a: &[Value],
    b: &[Value],
    left: Result<&calc::draft_sheet::Sheet, &String>,
    right: Result<&calc::draft_sheet::Sheet, &String>,
) -> gtk::ScrolledWindow {
    let list = crate::vertical(10);
    if let (Ok(l), Ok(r)) = (left, right) {
        let result = crate::vertical(6);
        result.add_css_class("plan-card");
        result.append(&heading("Verified subtotal changes · Set I → Set II"));
        let row = |name: &str, a: i64, b: i64| text(&format!("{name}: {a} → {b} ({:+})", b - a));
        result.append(&row(
            "Known Spirit before reservation",
            l.known_spirit,
            r.known_spirit,
        ));
        if let (Some(a), Some(b)) = (l.known_mana, r.known_mana) {
            result.append(&row("Known Mana", a, b));
        }
        if let (Some(a), Some(b)) = (l.known_life, r.known_life) {
            result.append(&row("Known Life", a, b));
        }
        for (i, key) in ["Strength", "Dexterity", "Intelligence"]
            .into_iter()
            .enumerate()
        {
            if l.attributes[i] != r.attributes[i] {
                result.append(&row(key, l.attributes[i], r.attributes[i]));
            }
        }
        if l.cast_speed_increased != r.cast_speed_increased {
            result.append(&text(&format!(
                "Known cast speed: {:+}% → {:+}% ({:+} pp)",
                l.cast_speed_increased,
                r.cast_speed_increased,
                r.cast_speed_increased - l.cast_speed_increased
            )));
        }
        if l.minion_damage_increased != r.minion_damage_increased {
            result.append(&text(&format!(
                "Known minion damage: {:+}% → {:+}% ({:+} pp)",
                l.minion_damage_increased,
                r.minion_damage_increased,
                r.minion_damage_increased - l.minion_damage_increased
            )));
        }
        for (i, key) in ["Fire", "Cold", "Lightning", "Chaos"]
            .into_iter()
            .enumerate()
        {
            let at = l.resistance_contributions[i];
            let bt = r.resistance_contributions[i];
            if at != bt {
                result.append(&text(&format!(
                    "Recorded {key} resistance: {at:+}% → {bt:+}% ({:+} pp)",
                    bt - at
                )));
            }
        }
        result.append(&text("Includes each set’s active weapon pair and its scoped passive route. This is not a one-slot DPS simulation."));
        list.append(&result);
    } else {
        list.append(&text(
            "A verified character subtotal is not available for both sets.",
        ));
    }
    for (slot, title) in [("main", "Main hand"), ("off", "Off hand")] {
        let panel = crate::vertical(8);
        panel.add_css_class("plan-card");
        panel.append(&heading(title));
        let pair = gtk::Box::new(gtk::Orientation::Horizontal, 16);
        pair.set_homogeneous(true);
        let empty = Value::Null;
        let old = a.iter().find(|x| x["slot"] == slot).unwrap_or(&empty);
        let new = b.iter().find(|x| x["slot"] == slot).unwrap_or(&empty);
        for (tag, current) in [("Set I", old), ("Set II", new)] {
            let c = crate::vertical(6);
            c.append(&heading(tag));
            if current.is_null() {
                c.append(&text("Nothing equipped in this saved slot."));
            } else {
                if let Some(binding) = current["catalog_art"].as_str()
                    && let Some(art) = crate::catalog_art::picture(
                        binding,
                        current["name"].as_str().unwrap_or(title),
                        56,
                    )
                {
                    art.set_halign(gtk::Align::Start);
                    c.append(&art);
                }
                c.append(&item_summary(current));
                for line in lines(current) {
                    c.append(&text(&crate::clean_game_text(line)));
                }
            }
            pair.append(&c);
        }
        panel.append(&pair);
        let exact = |item: &Value| {
            let mut rows = BTreeMap::<String, Vec<i64>>::new();
            for stat in item["craft_stats"].as_array().into_iter().flatten() {
                if let (Some(k), Some(n)) = (stat[0].as_str(), stat[1].as_i64()) {
                    rows.entry(k.to_owned()).or_default().push(n);
                }
            }
            rows
        };
        let (x, y) = (exact(old), exact(new));
        for (key, values) in x.iter() {
            if let [a] = values.as_slice()
                && let Some([b]) = y.get(key).map(|v| v.as_slice())
                && a != b
            {
                let name = match key.as_str() {
                    "local_spirit_+%" => "Local Spirit modifier".into(),
                    "base_cast_speed_+%" => "Cast speed modifier".into(),
                    _ => crate::friendly(key),
                };
                panel.append(&text(&format!("{name}: {a} → {b} ({:+})", b - a)));
            }
        }
        list.append(&panel);
    }
    crate::scrolled(&list)
}

/// Read-only comparison for native items arrays and legacy character capture slots.
pub fn page(before: &Value, after: &Value) -> gtk::Box {
    page_with_source(before, after, None)
}
pub fn page_with_source(before: &Value, after: &Value, original: Option<Value>) -> gtk::Box {
    let root = gtk::Box::new(gtk::Orientation::Vertical, 10);
    root.set_margin_top(12);
    root.set_margin_bottom(12);
    root.set_margin_start(20);
    root.set_margin_end(20);
    root.append(&heading("Equipment Diff"));
    let names = text("");
    root.append(&names);
    let a = slots(before);
    let b = slots(after);
    let keys: BTreeSet<_> = a.keys().chain(b.keys()).copied().collect();
    let mut selected: Vec<_> = SLOTS
        .iter()
        .filter(|(k, _)| keys.contains(k))
        .copied()
        .collect();
    selected.extend(
        keys.iter()
            .copied()
            .filter(|k| !SLOTS.iter().any(|(s, _)| s == k))
            .map(|k| (k, k)),
    );
    if selected.is_empty() {
        root.append(&text("Neither source has recorded equipment to compare."));
        return root;
    }
    let labels: Vec<_> = selected.iter().map(|(_, label)| *label).collect();
    let selector = gtk::DropDown::from_strings(&labels);
    selector.set_tooltip_text(Some("Select an equipment slot to compare"));
    root.append(&selector);

    let mut modes = vec!["In-game Set I capture", "In-game Set II archive"];
    if original.is_some() {
        modes.push("Bundled plan (unedited)");
    }
    let switch = gtk::DropDown::from_strings(&modes);
    switch.set_tooltip_text(Some("Choose the source equipment"));
    root.append(&switch);
    let detail = gtk::Box::new(gtk::Orientation::Vertical, 16);
    let scroll = gtk::ScrolledWindow::builder()
        .vexpand(true)
        .hscrollbar_policy(gtk::PolicyType::Never)
        .child(&detail)
        .build();
    root.append(&scroll);
    let (before, after) = (before.clone(), after.clone());
    let keys = selected
        .into_iter()
        .map(|(k, _)| k.to_string())
        .collect::<Vec<_>>();
    let choose: Rc<dyn Fn(u32, u32)> = Rc::new(move |slot, mode| {
        let Some(key) = keys.get(slot as usize) else {
            return;
        };
        let native = (mode == 2).then_some(original.as_ref()).flatten();
        let data = native.unwrap_or(&before);
        let desc = if native.is_some() {
            "Bundled plan (unedited)"
        } else if mode == 1 {
            "In-game Set II archive"
        } else {
            "In-game Set I capture"
        };
        let target = after["name"].as_str().unwrap_or("Planned gear");
        names.set_text(&format!("Source: {desc}  →  Target: {target}"));
        let a = if mode == 1 {
            captured_slots(data, "II")
        } else {
            slots(data)
        };
        let b = slots(&after);
        layout(
            &detail,
            a.get(key.as_str()).copied().unwrap_or(&Value::Null),
            b.get(key.as_str()).copied().unwrap_or(&Value::Null),
            native.map(|_| (data, &after, key.as_str())),
        );
    });
    choose(0, 0);
    {
        let switch = switch.downgrade();
        let choose = choose.clone();
        selector.connect_selected_notify(move |s| {
            choose(s.selected(), switch.upgrade().map_or(0, |m| m.selected()))
        });
    }
    {
        let w = switch;
        let select = selector.downgrade();
        w.connect_selected_notify(move |m| {
            if let Some(s) = select.upgrade() {
                choose(s.selected(), m.selected());
            }
        });
    }
    root
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn captured_set_i_keeps_exact_rolls_and_never_uses_stale_ring() {
        let captured: Value = serde_json::from_str(include_str!(
            "../../../assets/preview/in-game-equipment.json"
        ))
        .unwrap();
        let data = slots(&captured);
        assert_eq!(data["main"]["name"], "Eagle Cry");
        assert_eq!(data["off"]["name"], "Woe Bane");
        assert_eq!(data["off"]["properties"]["Spirit"], 167);
        assert_eq!(data["amulet"]["name"], "Horror Beads");
        assert_eq!(data["ring1"]["name"], "Miracle Spiral");
        assert!(lines(data["ring1"]).contains(&"22% increased Cast Speed"));
        assert_eq!(data["ring2"]["capture"], "art-only");
        assert!(lines(data["ring2"]).is_empty());
    }

    #[test]
    #[ignore = "requires a local GTK display"]
    fn native_diff_swaps_rendered_slot() {
        gtk::init().unwrap();
        let before: Value = serde_json::from_str(include_str!(
            "../../../assets/preview/in-game-equipment.json"
        ))
        .unwrap();
        let after: Value =
            serde_json::from_str(include_str!("../../../assets/preview/planned-input.json"))
                .unwrap();
        let page = page(&before, &after);
        let selector = page
            .first_child()
            .unwrap()
            .next_sibling()
            .unwrap()
            .next_sibling()
            .unwrap()
            .downcast::<gtk::DropDown>()
            .unwrap();
        fn has_label(w: &gtk::Widget, name: &str) -> bool {
            if w.downcast_ref::<gtk::Label>()
                .is_some_and(|l| l.label() == name)
            {
                return true;
            }
            let mut child = w.first_child();
            while let Some(w) = child {
                if has_label(&w, name) {
                    return true;
                }
                child = w.next_sibling();
            }
            false
        }
        assert!(has_label(page.upcast_ref(), "Eagle Cry"));
        assert!(has_label(page.upcast_ref(), "Bone Wand"));
        selector.set_selected(1);
        assert!(has_label(page.upcast_ref(), "Woe Bane"));
        assert!(has_label(page.upcast_ref(), "Displayed Spirit: 167"));
        assert!(has_label(page.upcast_ref(), "Base Spirit: 100"));
        selector.set_selected(6);
        assert!(has_label(page.upcast_ref(), "Amethyst Ring"));
        assert!(has_label(page.upcast_ref(), "Not recorded"));
        assert!(!has_label(page.upcast_ref(), "Glyph Knuckle"));
    }

    #[test]
    fn exact_spirit_and_isolated_copy_delta() {
        let capture: Value = serde_json::from_str(include_str!(
            "../../../assets/preview/in-game-equipment.json"
        ))
        .unwrap();
        let base = calc::planned();
        assert_eq!(item_spirit(slots(&capture)["off"]).unwrap().0, 167);
        assert_eq!(item_spirit(slots(&base)["off"]).unwrap().0, 138);
        let store = builds::Store::memory().unwrap();
        let copy = store.create("Diff", "Witch", "Infernalist", true).unwrap();
        let wand = store
            .gear_options(&copy)
            .unwrap()
            .into_iter()
            .find(|f| f.stat == "wand_mod_all_spell_damage_+%_final")
            .unwrap();
        let edited = store
            .set_roll(&copy, &wand.slot, &wand.modifier, wand.field, 52)
            .unwrap()
            .model(calc::planned());
        assert!(impact(&capture, &edited, "main").is_err());
        assert!(impact(&base, &edited, "off").unwrap().is_none());
        let delta = impact(&base, &edited, "main").unwrap().unwrap();
        assert!(delta.player[1].dps < delta.player[0].dps);
        assert_eq!(
            delta.resources[0].spirit_total,
            delta.resources[1].spirit_total
        );
    }

    #[test]
    fn captured_weapon_sets_preserve_same_set_only() {
        let c: Value = serde_json::from_str(include_str!(
            "../../../assets/preview/in-game-equipment.json"
        ))
        .unwrap();
        let a = captured_slots(&c, "I");
        let b = captured_slots(&c, "II");
        assert_eq!(a["off"]["name"], "Woe Bane");
        assert_eq!(b["off"]["name"], "Onslaught Grinder");
        assert_eq!(a["amulet"]["name"], "Horror Beads");
        assert_eq!(b["amulet"]["name"], "Gale Locket");
    }

    #[test]
    fn current_overrides_base_but_keeps_other_captured_slots() {
        let input = json!({"slots":{"boots":{"name":"Ullr"},"main":{"name":"Old"}},
                           "current":{"slots":{"main":{"name":"Eagle Cry"}}}});
        let s = slots(&input);
        assert_eq!(s["main"]["name"], "Eagle Cry");
        assert_eq!(s["boots"]["name"], "Ullr");
        assert!(!s.contains_key("off"));
    }

    #[test]
    fn pairs_only_comparable_exact_wording() {
        let a = [
            "22% increased Cast Speed",
            "Adds 4 to 7 Cold Damage",
            "+3 to Level of all Spell Skills",
        ];
        let b = [
            "30% increased Cast Speed",
            "Adds 5 to 9 Cold Damage",
            "+3 to Level of all Minion Skills",
        ];
        let rows = comparison(&a, &b);
        assert_eq!(rows[0].2, Some(8.0));
        assert_eq!(rows.iter().filter(|r| r.2.is_some()).count(), 1);
        assert_eq!(rows.len(), 5);
    }

    #[test]
    fn missing_and_ambiguous_values_never_become_zero() {
        assert_eq!(comparison(&[], &["+22 to maximum Mana"])[0].2, None);
        let rows = comparison(
            &["5% increased Movement Speed", "6% increased Movement Speed"],
            &[
                "6% increased Movement Speed",
                "12% increased Movement Speed",
            ],
        );
        assert_eq!(rows.iter().filter(|r| r.2.is_some()).count(), 0);
        assert_eq!(
            rows.iter().filter(|r| r.0.is_some() && r.0 == r.1).count(),
            1
        );
    }
}
