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
    if let Some(rows) = c["_equipment_capture_sets"][usize::from(active == "II")].as_object() {
        return rows
            .iter()
            .map(|(key, item)| (key.as_str(), item))
            .collect();
    }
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

#[cfg(test)]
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
use app_core::gear_diff::{Impact, Slot, compare_slot};

fn impact(before: &Value, after: &Value, slot: &str) -> Result<Option<Impact>, String> {
    compare_slot(
        before,
        after,
        Slot::try_from(slot)?,
        &crate::build_view::overview_release(),
    )
}
const REPEATABLE_DPS: &str = "repeatable hit DPS subtotal";
const UNINFUSED_DPS: &str = "uninfused scoped hit DPS subtotal";
type SkillValues<'a> = BTreeMap<(&'a str, &'a str, &'static str), (&'a str, f64, u8, bool)>;

fn skill_values(reports: &[calc::damage::SkillReport]) -> SkillValues<'_> {
    use calc::damage::{Basis, DpsKind, RateKind};
    let mut values = BTreeMap::new();
    for report in reports {
        // An exact group ID must identify a single player report. A display name
        // alone cannot establish identity or make two action quantities comparable.
        if reports
            .iter()
            .filter(|r| r.group_id == report.group_id)
            .count()
            != 1
        {
            continue;
        }
        let id = report.group_id.as_str();
        let name = report.name.as_str();
        values.insert(
            (id, "", "effective level"),
            (name, report.effective_level as f64, 0, false),
        );
        if report.actor == calc::damage::Actor::Player
            && let Some(dps) = report.repeatable
        {
            values.insert(
                (
                    id,
                    dps.action_id,
                    if dps.scope.is_some() {
                        UNINFUSED_DPS
                    } else {
                        REPEATABLE_DPS
                    },
                ),
                (name, dps.dps, 2, false),
            );
        }
        for part in &report.parts {
            let action = part.name.as_str();
            if action.is_empty() || report.parts.iter().filter(|p| p.name == action).count() != 1 {
                continue;
            }
            if let Some((kind, dps)) = part.dps_kind.zip(part.dps) {
                let metric = match kind {
                    DpsKind::Tooltip => "tooltip DPS",
                    DpsKind::ScopedDamageOverTime => "damage/s while applied",
                    DpsKind::BaseDamageOverTime => "base damage/s while applied",
                    DpsKind::PerMinionAction => continue,
                };
                values.insert((id, action, metric), (name, dps, 2, false));
            } else {
                let (min_label, max_label) = match part.kind {
                    Basis::Modeled => ("minimum hit", "maximum hit"),
                    Basis::DraftSubtotal => (
                        "minimum verified hit subtotal",
                        "maximum verified hit subtotal",
                    ),
                    Basis::BaseReference => (
                        "minimum base hit or contribution",
                        "maximum base hit or contribution",
                    ),
                };
                values.insert((id, action, min_label), (name, part.minimum, 2, false));
                values.insert((id, action, max_label), (name, part.maximum, 2, false));
            }
            if part.rate_kind == Some(RateKind::CastsPerSecond)
                && let Some((cost, rate)) = part.mana_per_use.zip(part.rate)
            {
                values.insert(
                    (id, action, "held cast mana/s"),
                    (name, cost * rate, 2, true),
                );
            }
        }
    }
    values
}

fn append_impact(box_: &gtk::Box, v: &Impact) {
    let [a, b] = v.player.each_ref().map(|reports| skill_values(reports));
    let skill_keys = a
        .keys()
        .chain(b.keys())
        .copied()
        .collect::<std::collections::BTreeSet<_>>();
    let grid = gtk::FlowBox::builder()
        .selection_mode(gtk::SelectionMode::None)
        .homogeneous(true)
        .min_children_per_line(1)
        .max_children_per_line(3)
        .column_spacing(6)
        .row_spacing(6)
        .build();
    for key @ (_, action, metric) in skill_keys {
        let p = a.get(&key);
        let q = b.get(&key);
        let Some(&(name, _, digits, invert)) = p.or(q) else {
            continue;
        };
        let title = [
            name,
            if matches!(metric, REPEATABLE_DPS | UNINFUSED_DPS) {
                ""
            } else {
                action
            },
            metric,
        ]
        .into_iter()
        .filter(|s| !s.is_empty())
        .collect::<Vec<_>>()
        .join(" ");
        impact_value(
            &grid,
            &title,
            p.map(|x| x.1),
            q.map(|x| x.1),
            digits,
            invert,
        );
    }
    if a.is_empty() && b.is_empty() {
        box_.append(&styled_diff(
            "No verified player skill result for this source.",
            "diff-notice",
        ));
    }
    match &v.resources {
        [Ok(x), Ok(y)] => {
            for (title, p, q, digits, invert) in [
                ("Maximum Mana", x.maximum_mana, y.maximum_mana, 0, false),
                (
                    "Mana regen/s · lower bound",
                    x.mana_regen[0],
                    y.mana_regen[0],
                    1,
                    false,
                ),
                (
                    "Energy Shield · lower bound",
                    x.maximum_es[0],
                    y.maximum_es[0],
                    0,
                    false,
                ),
                (
                    "ES recharge/s · lower bound",
                    x.es_recharge[0],
                    y.es_recharge[0],
                    1,
                    false,
                ),
                ("Maximum Spirit", x.spirit_total, y.spirit_total, 0, false),
                (
                    "Unreserved Spirit",
                    x.spirit_unreserved,
                    y.spirit_unreserved,
                    0,
                    false,
                ),
            ] {
                impact_value(&grid, title, Some(p), Some(q), digits, invert);
            }
        }
        states => {
            for (side, state) in ["Source", "After swap"].into_iter().zip(states) {
                if let Err(e) = state {
                    box_.append(&styled_diff(
                        &format!("{side} resources unavailable: {e}"),
                        "diff-notice",
                    ));
                }
            }
        }
    }
    box_.append(&grid);
    match &v.resistances {
        Ok([before, after]) => {
            box_.append(&styled_diff(
                "Resistances · before campaign adjustments",
                "diff-item-name",
            ));
            let fmt = |v: [i64; 2]| {
                if v[0] == v[1] {
                    format!("{}%", v[0])
                } else {
                    format!("{}–{}%", v[0], v[1])
                }
            };
            for ((name, a), b) in ["Fire", "Cold", "Lightning", "Chaos"]
                .into_iter()
                .zip(before)
                .zip(after)
            {
                box_.append(&text(&format!(
                    "{name}: {} → {} uncapped · {} → {} effective (cap {} → {})",
                    fmt(a.uncapped),
                    fmt(b.uncapped),
                    fmt(a.effective),
                    fmt(b.effective),
                    fmt(a.cap),
                    fmt(b.cap),
                )));
            }
        }
        Err(e) => box_.append(&styled_diff(
            &format!("Resistances not calculated: {e}"),
            "diff-notice",
        )),
    }
    box_.append(&styled_diff("Only the selected slot changed; all other source gear, skills and passives stayed fixed. Only verified player skill metrics are shown. Base values and partial subtotals are not full DPS; minion and triggered actions are not compared.","diff-muted"));
}

fn impact_value(
    grid: &gtk::FlowBox,
    title: &str,
    p: Option<f64>,
    q: Option<f64>,
    digits: u8,
    invert: bool,
) {
    let digits = usize::from(digits);
    let c = crate::vertical(4);
    c.add_css_class("diff-item");
    c.append(&styled_diff(title, "diff-muted"));
    let fmt = |v: Option<f64>| v.map_or_else(|| "Unavailable".into(), |n| format!("{n:.digits$}"));
    c.append(&styled_diff(
        &format!("{} → {}", fmt(p), fmt(q)),
        "diff-item-name",
    ));
    if let Some(d) = p.zip(q).map(|(p, q)| q - p) {
        if d.abs() >= 0.5 * 10f64.powi(-(digits as i32)) {
            c.append(&styled_diff(
                &format!("{d:+.digits$}"),
                if (d > 0.) ^ invert {
                    "diff-up"
                } else {
                    "diff-down"
                },
            ));
        } else {
            c.append(&styled_diff("Unchanged", "diff-muted"));
        }
    }
    grid.insert(&c, -1);
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum SlotStatus {
    Replace,
    Modified,
    Same,
    Unknown,
}
impl SlotStatus {
    fn label(self) -> &'static str {
        match self {
            Self::Replace => "Replace",
            Self::Modified => "Modified",
            Self::Same => "Same",
            Self::Unknown => "Unknown",
        }
    }
    fn css(self) -> &'static str {
        match self {
            Self::Replace => "diff-replace",
            Self::Modified => "diff-modified",
            Self::Same => "diff-same",
            Self::Unknown => "diff-unknown",
        }
    }
}

struct DiffSource {
    name: &'static str,
    items: Value,
    capture: bool,
    model: Option<Value>,
    saved: Option<Vec<(&'static str, i64, bool)>>,
}
impl DiffSource {
    fn item(&self, key: &str) -> &Value {
        &self.items[key]
    }
    fn unknown(&self, key: &str) -> bool {
        let v = self.item(key);
        v["capture"] == "art-only" || (self.capture && v.is_null())
    }
}
fn diff_status(a: &DiffSource, b: &DiffSource, slot: &str) -> SlotStatus {
    let (a_item, b_item) = (a.item(slot), b.item(slot));
    if a.unknown(slot) || b.unknown(slot) {
        return SlotStatus::Unknown;
    }
    let identity = |item: &Value| {
        item["id"]
            .as_str()
            .or_else(|| item["baseName"].as_str())
            .or_else(|| item["name"].as_str())
            .unwrap_or_default()
            .to_owned()
    };
    if identity(a_item) != identity(b_item) {
        return SlotStatus::Replace;
    }
    if rows_for(a_item, b_item, false, false)
        .iter()
        .any(|r| r.change != "Unchanged" && (r.change != "Unknown" || r.from != r.to))
    {
        SlotStatus::Modified
    } else {
        SlotStatus::Same
    }
}
#[derive(Debug)]
struct DisplayRow {
    modifier: String,
    from: String,
    to: String,
    change: String,
    tone: &'static str,
}
fn numeric(v: f64) -> String {
    format!("{v:.4}")
        .trim_end_matches('0')
        .trim_end_matches('.')
        .to_owned()
}
fn delta_label(d: f64, percent: bool) -> (String, &'static str) {
    if d.abs() < 1e-10 {
        return ("Unchanged".into(), "");
    }
    (
        format!(
            "{}{}{}",
            if d > 0. { "+" } else { "−" },
            numeric(d.abs()),
            if percent { " pp" } else { "" }
        ),
        if d > 0. { "diff-up" } else { "diff-down" },
    )
}
fn capitalization(value: &str) -> String {
    let mut chars = value.chars();
    chars
        .next()
        .map(|f| f.to_uppercase().collect::<String>() + chars.as_str())
        .unwrap_or_default()
}
fn expression(s: &str) -> (String, String, bool) {
    let Some(((prefix, tail), v)) = roll(s) else {
        return ("Recorded modifier".into(), crate::clean_game_text(s), false);
    };
    let pct = tail.starts_with('%');
    let after = tail.strip_prefix('%').unwrap_or(tail).trim_start();
    let before = prefix.trim().trim_end_matches(['+', '-', '−']).trim_end();
    let key = if before == "Gain" || before == "Minions Gain" {
        if let Some((source, kind)) = after.strip_prefix("of ").and_then(|s| s.split_once(" as ")) {
            format!(
                "{}{} gained as extra {}",
                if before.starts_with("Minions") {
                    "Minions: "
                } else {
                    ""
                },
                source,
                kind.strip_prefix("Extra ").unwrap_or(kind)
            )
        } else {
            format!("{before} {after}")
        }
    } else if before.is_empty() {
        capitalization(after.strip_prefix("to ").unwrap_or(after))
    } else {
        format!("{before} · {after}")
    };
    (
        crate::clean_game_text(&key),
        format!("{}{}", numeric(v), if pct { "%" } else { "" }),
        pct,
    )
}
#[derive(PartialEq)]
enum Field {
    N(f64),
    Text(String),
    Unknown,
}
fn field(value: String) -> Field {
    Field::Text(value)
}
impl Field {
    fn shown(&self) -> String {
        match self {
            Self::N(n) => numeric(*n),
            Self::Text(s) => s.clone(),
            Self::Unknown => "Unknown".into(),
        }
    }
}
fn headers(item: &Value) -> Vec<(String, Field)> {
    let mut out = Vec::new();
    if let Some((spirit, _)) = item_spirit(item) {
        out.push(("Spirit on item".into(), Field::N(spirit as f64)));
    }
    if let Some(props) = item["properties"].as_object() {
        for (k, v) in props {
            if k.eq_ignore_ascii_case("spirit") {
                continue;
            }
            if let Some((title, value)) =
                crate::armory::item_property(k, v, item["catalog_base_units"] == true)
            {
                let name = if title.starts_with("Requires ") {
                    title
                } else {
                    format!("{title} on item")
                };
                if value.is_empty() {
                    continue;
                }
                let value = if let Ok(n) = value.parse::<f64>() {
                    Field::N(n)
                } else {
                    field(value)
                };
                out.push((name, value));
            }
        }
    }
    if let Some(level) = item["level"].as_f64() {
        out.push(("Requires level".into(), Field::N(level)));
    }
    let granted = item["granted"].as_str().map(str::to_owned).or_else(|| {
        item["granted"]
            .as_array()
            .filter(|v| !v.is_empty())
            .map(|v| {
                v.iter()
                    .filter_map(Value::as_str)
                    .collect::<Vec<_>>()
                    .join(" · ")
            })
    });
    if let Some(s) = granted {
        out.push(("Granted skill".into(), field(crate::clean_game_text(&s))));
    }
    if let Some(p) = item["grantedPassive"]
        .as_str()
        .or_else(|| item["grantedPassive"]["name"].as_str())
    {
        out.push(("Instilled passive".into(), field(p.into())));
    }
    if item["corrupted"] == true {
        out.push((
            "Corruption".into(),
            field(item["corruption"].as_str().unwrap_or("Corrupted").into()),
        ));
    }
    if let Some(sockets) = item["sockets"].as_array() {
        out.push((
            "Recorded item sockets".into(),
            Field::N(sockets.len() as f64),
        ));
        for (i, s) in sockets.iter().enumerate() {
            let f = match s["state"].as_str() {
                Some("empty") => field("Empty".into()),
                Some("unknown") | None => Field::Unknown,
                _ => s["name"]
                    .as_str()
                    .or_else(|| s["augment"]["name"].as_str())
                    .or_else(|| s["effect"].as_str())
                    .map(|s| field(s.into()))
                    .unwrap_or(Field::Unknown),
            };
            out.push((format!("Item socket {}", i + 1), f));
        }
    }
    let rune_field = |id: &str| {
        if id == "unknown" {
            return Field::Unknown;
        }
        let key = format!("Metadata/Items/SoulCores/{id}");
        calc::socket_effects::catalog()["runes"][key]["name"]
            .as_str()
            .map(|name| field(name.to_owned()))
            .unwrap_or(Field::Unknown)
    };
    if let Some(applied) = item["applied_sockets"].as_array() {
        for (i, state) in applied.iter().enumerate() {
            out.push((
                format!("Applied socket {}", i + 1),
                state
                    .as_str()
                    .map(rune_field)
                    .unwrap_or_else(|| field("Empty".into())),
            ));
        }
    } else if let Some(id) = item["applied_socket"].as_str() {
        out.push(("Applied socket 1".into(), rune_field(id)));
    }
    out
}
fn rows_for(a: &Value, b: &Value, left_unknown: bool, right_unknown: bool) -> Vec<DisplayRow> {
    let missing = |unknown| if unknown { "Unknown" } else { "—" };
    let (alines, blines) = (lines(a), lines(b));
    let mut out = comparison(&alines, &blines)
        .into_iter()
        .map(|(old, new, d)| {
            let (modifier, _, pct) = expression(old.or(new).unwrap_or_default());
            let shown = |value: Option<&str>, unknown| {
                value
                    .map(|s| expression(s).1)
                    .unwrap_or_else(|| missing(unknown).to_owned())
            };
            let ambiguous = old.or(new).and_then(roll).is_some_and(|(key, _)| {
                [&alines, &blines].iter().any(|lines| {
                    lines
                        .iter()
                        .filter(|s| roll(s).is_some_and(|(k, _)| k == key))
                        .count()
                        > 1
                })
            });
            let (change, tone) = if left_unknown || right_unknown {
                ("Unknown".into(), "diff-unknown")
            } else if let Some(d) = d {
                delta_label(d, pct)
            } else if old == new {
                ("Unchanged".into(), "")
            } else if ambiguous {
                ("Multiple rolls".into(), "diff-unknown")
            } else if old.is_some() {
                ("Removed".into(), "")
            } else {
                ("Added".into(), "")
            };
            DisplayRow {
                modifier,
                from: shown(old, left_unknown),
                to: shown(new, right_unknown),
                change,
                tone,
            }
        })
        .collect::<Vec<_>>();
    let (al, bl) = (headers(a), headers(b));
    let mut seen = BTreeSet::new();
    for (name, _) in al.iter().chain(bl.iter()) {
        if !seen.insert(name) {
            continue;
        }
        let old = al.iter().find(|(k, _)| k == name).map(|p| &p.1);
        let new = bl.iter().find(|(k, _)| k == name).map(|p| &p.1);
        // Recorded capture sockets and explicitly applied planned sockets
        // are independent evidence. Missing capture evidence never erases a
        // verified planned socket row.
        let missing_socket = (name.starts_with("Item socket") || name == "Recorded item sockets")
            && (a["sockets"].is_null() || b["sockets"].is_null());
        let (change, tone) = if left_unknown
            || right_unknown
            || missing_socket
            || matches!(old, Some(Field::Unknown))
            || matches!(new, Some(Field::Unknown))
        {
            ("Unknown".into(), "diff-unknown")
        } else if old == new {
            ("Unchanged".into(), "")
        } else {
            match (old, new) {
                (Some(Field::N(x)), Some(Field::N(y))) => delta_label(y - x, false),
                (Some(_), Some(_)) => ("Changed".into(), ""),
                (Some(_), None) => ("Removed".into(), ""),
                (None, Some(_)) => ("Added".into(), ""),
                _ => ("Unchanged".into(), ""),
            }
        };
        out.push(DisplayRow {
            modifier: name.clone(),
            from: old
                .map(Field::shown)
                .unwrap_or_else(|| missing(left_unknown || missing_socket).into()),
            to: new
                .map(Field::shown)
                .unwrap_or_else(|| missing(right_unknown || missing_socket).into()),
            change,
            tone,
        });
    }
    out
}

fn saved_totals(
    report: Result<&calc::draft_sheet::Sheet, &String>,
) -> Vec<(&'static str, i64, bool)> {
    let Ok(r) = report else { return Vec::new() };
    let mut rows = vec![("Known Spirit before reservation", r.known_spirit, false)];
    if let Some(n) = r.known_mana {
        rows.push(("Known Mana", n, false));
    }
    if let Some(n) = r.known_life {
        rows.push(("Known Life", n, false));
    }
    for (name, n) in ["Strength", "Dexterity", "Intelligence"]
        .into_iter()
        .zip(r.attributes)
    {
        rows.push((name, n, false));
    }
    rows.push(("Known cast speed", r.cast_speed_increased, true));
    rows.push(("Known minion damage", r.minion_damage_increased, true));
    for (name, n) in [
        "Fire resistance contribution",
        "Cold resistance contribution",
        "Lightning resistance contribution",
        "Chaos resistance contribution",
    ]
    .into_iter()
    .zip(r.resistance_contributions)
    {
        rows.push((name, n, true));
    }
    rows
}
pub(super) fn saved_sets(
    a: &[Value],
    b: &[Value],
    left: Result<&calc::draft_sheet::Sheet, &String>,
    right: Result<&calc::draft_sheet::Sheet, &String>,
) -> gtk::Box {
    let map = |items: &[Value]| {
        Value::Object(
            items
                .iter()
                .filter_map(|i| Some((i["slot"].as_str()?.into(), i.clone())))
                .collect(),
        )
    };
    diff_screen(vec![
        DiffSource {
            name: "Saved weapon Set I",
            items: map(a),
            capture: false,
            model: None,
            saved: Some(saved_totals(left)),
        },
        DiffSource {
            name: "Saved weapon Set II",
            items: map(b),
            capture: false,
            model: None,
            saved: Some(saved_totals(right)),
        },
    ])
}

fn clear_box(b: &gtk::Box) {
    while let Some(w) = b.first_child() {
        b.remove(&w);
    }
}
fn styled_diff(s: &str, css: &str) -> gtk::Label {
    let v = text(s);
    v.add_css_class(css);
    v
}
fn status_label(status: SlotStatus, chip: bool) -> gtk::Label {
    let v = styled_diff(status.label(), status.css());
    if chip {
        v.add_css_class("diff-status-pill");
    } else {
        v.add_css_class("diff-tile-status");
    }
    v.set_wrap(false);
    v.set_ellipsize(gtk::pango::EllipsizeMode::End);
    v
}
fn image_for(item: &Value, size: i32) -> gtk::Widget {
    if item.is_null() {
        let spacer = crate::vertical(0);
        spacer.set_size_request(size, size);
        return spacer.upcast();
    }
    if let Some(image) =
        crate::armory::safe_art(item, 0, (size * 3).max(168)).and_then(|pic| pic.paintable())
    {
        crate::catalog_art::contained(image, size)
    } else {
        let icon = gtk::Image::from_icon_name("image-missing-symbolic");
        icon.set_pixel_size(16);
        icon.set_size_request(size, size);
        icon.add_css_class("diff-unknown");
        icon.upcast()
    }
}

fn compare_card(source: &DiffSource, key: &str) -> gtk::Box {
    let i = source.item(key);
    let b = gtk::Box::new(gtk::Orientation::Horizontal, 10);
    b.add_css_class("diff-item");
    b.append(&image_for(i, 52));
    let meta = crate::vertical(3);
    meta.set_hexpand(true);
    meta.set_valign(gtk::Align::Center);
    meta.append(&styled_diff(source.name, "diff-muted"));
    let name = i["name"].as_str().unwrap_or(if source.unknown(key) {
        "Not recorded"
    } else {
        "Nothing equipped"
    });
    meta.append(&styled_diff(name, "diff-item-name"));
    let mut hints = Vec::new();
    if let Some(base) = i["baseName"].as_str().filter(|n| *n != name) {
        hints.push(base.into());
    }
    if let Some(ilvl) = i["ilvl"].as_u64() {
        hints.push(format!("ilvl {ilvl}"));
    }
    if let Some(n) = i["rarity"].as_str() {
        hints.push(n.into());
    }
    if let Some(level) = i["level"].as_u64() {
        hints.push(format!("Requires level {level}"));
    }
    if !hints.is_empty() {
        meta.append(&styled_diff(&hints.join(" · "), "diff-muted"));
    }
    if let Some((spirit, _)) = item_spirit(i) {
        meta.append(&styled_diff(
            &format!(
                "{} Spirit: {spirit}",
                if source.capture { "Displayed" } else { "Item" }
            ),
            "diff-muted",
        ));
        if let Some(base) = i["properties"]["spirit"].as_u64() {
            meta.append(&styled_diff(&format!("Base Spirit: {base}"), "diff-muted"));
        }
    }
    if let Some(marks) = crate::armory::socket_marks(i) {
        marks.set_halign(gtk::Align::Start);
        meta.append(&marks);
    } else if !i.is_null() {
        meta.append(&styled_diff(
            if i["sockets"].is_array() {
                "No recorded sockets"
            } else {
                "Socket count not recorded"
            },
            "diff-muted",
        ));
    }
    if source.unknown(key) && !i.is_null() {
        meta.append(&styled_diff("Exact rolls not recorded", "diff-unknown"));
    }
    b.append(&meta);
    b
}
fn section_title(s: &str) -> gtk::Label {
    styled_diff(s, "diff-section-title")
}
fn diff_table(rows: &[DisplayRow]) -> gtk::Grid {
    let grid = gtk::Grid::builder()
        .column_homogeneous(true)
        .hexpand(true)
        .build();
    grid.add_css_class("diff-table");
    grid.set_widget_name("diff-affixes");
    for (row, cells) in std::iter::once(["Modifier", "From", "To", "Change"])
        .chain(rows.iter().map(|r| {
            [
                r.modifier.as_str(),
                r.from.as_str(),
                r.to.as_str(),
                r.change.as_str(),
            ]
        }))
        .enumerate()
    {
        for ((x, w), (col, val)) in [(0, 5), (5, 2), (7, 2), (9, 3)]
            .into_iter()
            .zip(cells.into_iter().enumerate())
        {
            let b = crate::vertical(0);
            b.add_css_class("diff-cell");
            if row == 0 {
                b.add_css_class("diff-cell-head");
            } else if row % 2 == 1 {
                b.add_css_class("diff-odd");
            }
            let v = text(val);
            v.set_max_width_chars(if col == 0 { 44 } else { 22 });
            if row > 0 {
                if col == 0 {
                    v.add_css_class("diff-modifier");
                }
                if col == 3 {
                    v.add_css_class("diff-change");
                    let tone = rows[row - 1].tone;
                    if !tone.is_empty() {
                        v.add_css_class(tone);
                    }
                }
            }
            b.append(&v);
            grid.attach(&b, x, row as i32, w, 1);
        }
    }
    grid
}
fn detail_view(content: &gtk::Box, a: &DiffSource, b: &DiffSource, slot: &str, title: &str) {
    clear_box(content);
    let head = gtk::Box::new(gtk::Orientation::Horizontal, 9);
    head.append(&section_title(title));
    head.append(&status_label(diff_status(a, b, slot), true));
    content.append(&head);
    let pair = gtk::Box::new(gtk::Orientation::Horizontal, 9);
    pair.set_homogeneous(true);
    pair.append(&compare_card(a, slot));
    pair.append(&compare_card(b, slot));
    content.append(&pair);
    content.append(&gtk::Separator::new(gtk::Orientation::Horizontal));
    content.append(&section_title("1 · Item changes"));
    let rows = rows_for(a.item(slot), b.item(slot), a.unknown(slot), b.unknown(slot));
    if rows.is_empty() {
        content.append(&styled_diff(
            if a.unknown(slot) || b.unknown(slot) {
                "No verified modifier comparison for this slot."
            } else {
                "No modifiers recorded on either side."
            },
            "diff-muted",
        ));
    } else {
        content.append(&diff_table(&rows));
    }
    content.append(&styled_diff("“Increased” and “more” are separate. pp = percentage points. An item’s displayed Spirit already includes its local roll.","diff-muted"));
    content.append(&gtk::Separator::new(gtk::Orientation::Horizontal));
    if let (Some(left), Some(right)) = (&a.saved, &b.saved) {
        content.append(&section_title("2 · Saved set totals"));
        if left.is_empty() || right.is_empty() {
            content.append(&styled_diff(
                "A verified character subtotal is not available for both sets.",
                "diff-notice",
            ));
        } else {
            for &(name, x, percent) in left {
                if let Some((_, y, _)) = right.iter().find(|r| r.0 == name) {
                    let unit = if percent { "%" } else { "" };
                    let delta_unit = if percent { " pp" } else { "" };
                    content.append(&text(&format!(
                        "{name}: {x}{unit} → {y}{unit} ({:+}{delta_unit})",
                        y - x
                    )));
                }
            }
        }
        content.append(&styled_diff("Each total uses that saved weapon set and its scoped passive route. This is not a one-slot DPS simulation.","diff-muted"));
        return;
    }
    content.append(&section_title("2 · One-slot build impact"));
    if let (Some(a), Some(b)) = (&a.model, &b.model) {
        match impact(a, b, slot) {
            Ok(Some(v)) => append_impact(content, &v),
            Ok(None) => content.append(&styled_diff(
                "No supported rolls in this slot differ between these builds.",
                "diff-muted",
            )),
            Err(e) => content.append(&styled_diff(&format!("Not calculated: {e}"), "diff-notice")),
        }
    } else {
        content.append(&styled_diff("Not calculated for this capture. Complete gear, skill links and passives for the same in-game weapon set were not recorded. Compare an edited native copy with the bundled plan for exact supported roll effects.","diff-notice"));
    }
}
fn select_field(label: &str, choices: &[&str], id: &str) -> (gtk::Box, gtk::DropDown) {
    let b = crate::vertical(3);
    b.append(&styled_diff(label, "kicker"));
    let menu = gtk::DropDown::from_strings(choices);
    menu.set_widget_name(id);
    menu.set_size_request(218, -1);
    menu.update_property(&[gtk::accessible::Property::Label(label)]);
    b.append(&menu);
    (b, menu)
}
fn go_back(page: &gtk::Widget) -> bool {
    if let Some(main) = page
        .ancestor(gtk::Stack::static_type())
        .and_downcast::<gtk::Stack>()
        && main.child_by_name("overview").is_some()
        && main.visible_child_name().as_deref() == Some("gear-diff")
    {
        main.set_visible_child_name("overview");
        true
    } else {
        false
    }
}
fn diff_screen(sources: Vec<DiffSource>) -> gtk::Box {
    use std::cell::Cell;
    let outer = crate::vertical(0);
    outer.set_vexpand(true);
    let root = crate::vertical(12);
    root.add_css_class("diff-page");
    let scroll = crate::scrolled(&root);
    scroll.set_hscrollbar_policy(gtk::PolicyType::Never);
    let center = crate::overview_layout::Layout::center(&scroll, 1472);
    center.set_vexpand(true);
    outer.append(&center);
    let head = gtk::Box::new(gtk::Orientation::Horizontal, 12);
    let words = crate::vertical(6);
    words.set_hexpand(true);
    words.append(&styled_diff("PROJECT DEMON MAGUS  /  LOADOUT", "kicker"));
    words.append(&crate::heading("Equipment Diff"));
    head.append(&words);
    let close = gtk::Button::with_label("Close");
    close.add_css_class("diff-action");
    close.set_valign(gtk::Align::Center);
    let weak = outer.downgrade();
    close.connect_clicked(move |_| {
        if let Some(w) = weak.upgrade() {
            go_back(w.upcast_ref());
        }
    });
    head.append(&close);
    root.append(&head);
    let keys = gtk::EventControllerKey::new();
    let weak = outer.downgrade();
    keys.connect_key_pressed(move |_, key, _, _| {
        if key == gtk::gdk::Key::Escape && weak.upgrade().is_some_and(|w| go_back(w.upcast_ref())) {
            gtk::glib::Propagation::Stop
        } else {
            gtk::glib::Propagation::Proceed
        }
    });
    outer.add_controller(keys);
    root.append(&gtk::Separator::new(gtk::Orientation::Horizontal));
    let options = sources.iter().map(|s| s.name).collect::<Vec<_>>();
    let (a_field, from) = select_field("From", &options, "diff-from");
    let (b_field, to) = select_field("To", &options, "diff-to");
    to.set_selected(1);
    let controls = gtk::FlowBox::builder()
        .selection_mode(gtk::SelectionMode::None)
        .max_children_per_line(5)
        .column_spacing(7)
        .row_spacing(6)
        .build();
    controls.set_halign(gtk::Align::Start);
    let controls_shell = crate::vertical(0);
    controls_shell.add_css_class("diff-controls");
    let reverse = gtk::Button::with_label("Reverse");
    reverse.add_css_class("diff-action");
    reverse.set_widget_name("diff-reverse");
    reverse.set_valign(gtk::Align::End);
    let filter = gtk::ToggleButton::with_label("Only changed slots");
    filter.set_widget_name("diff-filter");
    filter.add_css_class("diff-action");
    filter.set_valign(gtk::Align::End);
    let flag = styled_diff("READ-ONLY", "diff-status-pill");
    flag.set_wrap(false);
    flag.set_halign(gtk::Align::Start);
    flag.set_valign(gtk::Align::Center);
    controls.insert(&a_field, -1);
    controls.insert(&b_field, -1);
    controls.insert(&reverse, -1);
    controls.insert(&filter, -1);
    controls.set_hexpand(true);
    let controls_line = gtk::Box::new(gtk::Orientation::Horizontal, 5);
    controls_line.append(&controls);
    controls_line.append(&flag);
    controls_shell.append(&controls_line);
    root.append(&controls_shell);
    let left = crate::vertical(8);
    left.add_css_class("diff-panel");
    left.append(&section_title("Equipment slots"));
    left.append(&styled_diff(
        "Select a slot to inspect what changes.",
        "diff-muted",
    ));
    let shortcut = gtk::Button::with_label("View comparison ↓");
    shortcut.add_css_class("diff-jump");
    shortcut.set_halign(gtk::Align::Start);
    left.append(&shortcut);
    let gallery = gtk::FlowBox::builder()
        .selection_mode(gtk::SelectionMode::None)
        .min_children_per_line(2)
        .max_children_per_line(2)
        .homogeneous(true)
        .column_spacing(6)
        .row_spacing(6)
        .build();
    gallery.set_widget_name("diff-slots");
    left.append(&gallery);
    let detail = crate::vertical(10);
    detail.add_css_class("diff-panel");
    detail.set_widget_name("diff-detail");
    root.append(&crate::overview_layout::Layout::columns(
        &left, &detail, 715, 26,
    ));
    let scroll_to: Rc<dyn Fn()> = {
        let (scroll, root, detail) = (scroll.downgrade(), root.downgrade(), detail.downgrade());
        Rc::new(move || {
            if let (Some(s), Some(root), Some(d)) =
                (scroll.upgrade(), root.upgrade(), detail.upgrade())
                && let Some(bounds) = d.compute_bounds(&root)
            {
                s.vadjustment().set_value(f64::from(bounds.y()) - 10.);
            }
        })
    };
    shortcut.connect_clicked({
        let f = scroll_to.clone();
        move |_| f()
    });
    // Hide the jump button on the wide, two-panel layout without removing compact access.
    let weak = shortcut.downgrade();
    scroll.hadjustment().connect_page_size_notify(move |a| {
        if let Some(button) = weak.upgrade() {
            button.set_visible(a.page_size() < 760.);
        }
    });
    shortcut.set_visible(false);
    let selected = Rc::new(Cell::new(0_usize));
    let sources = Rc::new(sources);
    let busy = Rc::new(Cell::new(false));
    let redraw: Rc<dyn Fn()> = {
        let (gal, detail, from, to, filter) = (
            gallery.downgrade(),
            detail.downgrade(),
            from.downgrade(),
            to.downgrade(),
            filter.downgrade(),
        );
        let (sources, selected, busy) = (sources.clone(), selected.clone(), busy.clone());
        Rc::new(move || {
            if busy.get() {
                return;
            }
            let (Some(g), Some(detail), Some(from), Some(to), Some(filter)) = (
                gal.upgrade(),
                detail.upgrade(),
                from.upgrade(),
                to.upgrade(),
                filter.upgrade(),
            ) else {
                return;
            };
            let (left, right) = (from.selected() as usize, to.selected() as usize);
            let (Some(a), Some(b)) = (sources.get(left), sources.get(right)) else {
                return;
            };
            while let Some(w) = g.first_child() {
                g.remove(&w);
            }
            let mut first: Option<gtk::ToggleButton> = None;
            for (ix, (key, title)) in SLOTS.iter().copied().enumerate() {
                let status = diff_status(a, b, key);
                if filter.is_active() && status == SlotStatus::Same && ix != selected.get() {
                    continue;
                }
                let button = gtk::ToggleButton::new();
                button.set_widget_name(&format!("diff-slot-{key}"));
                button.add_css_class("diff-slot");
                let info = crate::vertical(3);
                let sprite = if a.item(key).is_null() {
                    b.item(key)
                } else {
                    a.item(key)
                };
                let art = image_for(
                    sprite,
                    if matches!(key, "main" | "off") {
                        54
                    } else {
                        34
                    },
                );
                art.set_halign(gtk::Align::Center);
                info.append(&art);
                info.append(&styled_diff(title, "diff-slot-name"));
                info.append(&status_label(status, false));
                button.set_child(Some(&info));
                button.update_property(&[gtk::accessible::Property::Label(&format!(
                    "{title}: {}",
                    status.label()
                ))]);
                if let Some(first) = &first {
                    button.set_group(Some(first));
                } else {
                    first = Some(button.clone());
                }
                if ix == selected.get() {
                    button.set_active(true);
                }
                let detail = detail.downgrade();
                let (sources, selected) = (sources.clone(), selected.clone());
                button.connect_toggled(move |button| {
                    if button.is_active()
                        && let Some(detail) = detail.upgrade()
                    {
                        selected.set(ix);
                        detail_view(&detail, &sources[left], &sources[right], key, title);
                    }
                });
                g.insert(&button, -1);
            }
            let (key, title) = SLOTS[selected.get()];
            detail_view(&detail, a, b, key, title);
        })
    };
    from.connect_selected_notify({
        let r = redraw.clone();
        move |_| r()
    });
    to.connect_selected_notify({
        let r = redraw.clone();
        move |_| r()
    });
    filter.connect_toggled({
        let r = redraw.clone();
        move |_| r()
    });
    reverse.connect_clicked({
        let (a, b) = (from.downgrade(), to.downgrade());
        let (r, busy) = (redraw.clone(), busy.clone());
        move |_| {
            if let (Some(a), Some(b)) = (a.upgrade(), b.upgrade()) {
                let (old, new) = (a.selected(), b.selected());
                busy.set(true);
                a.set_selected(new);
                b.set_selected(old);
                busy.set(false);
                r();
            }
        }
    });
    redraw();
    outer
}

/// Read-only comparison for native planned gear and recorded weapon sets.
pub fn page(before: &Value, after: &Value) -> gtk::Box {
    page_with_source(before, after, None)
}
pub fn page_with_source(before: &Value, after: &Value, original: Option<Value>) -> gtk::Box {
    let prep = |model: &Value| {
        let mut v = crate::armory::planned(model);
        if let Some(n) = model["instill"]["name"].as_str()
            && let Some(i) = v.get_mut("amulet")
        {
            i["grantedPassive"] = Value::from(n);
        }
        v
    };
    let plan = prep(after);
    let mut choices = vec![
        DiffSource {
            name: "Planned gear",
            items: plan.clone(),
            capture: false,
            model: Some(after.clone()),
            saved: None,
        },
        DiffSource {
            name: "In-game gear · Set I",
            items: crate::build_view::captured_overview_gear(before, &plan, "I"),
            capture: true,
            model: None,
            saved: None,
        },
        DiffSource {
            name: "In-game gear · Set II",
            items: crate::build_view::captured_overview_gear(before, &plan, "II"),
            capture: true,
            model: None,
            saved: None,
        },
    ];
    if let Some(model) = original {
        choices.push(DiffSource {
            name: "Bundled plan (unedited)",
            items: prep(&model),
            capture: false,
            model: Some(model),
            saved: None,
        });
    }
    let mut alt = after["_equipment_plan_set_ii"].clone();
    if !alt.is_object() {
        alt = plan.clone();
        if let Some(items) = alt.as_object_mut() {
            items.remove("main");
            items.remove("off");
        }
    }
    let mut model = after.clone();
    if let Some(root) = model.as_object_mut() {
        root.remove(builds::socket_projection::KEY);
    }
    model["items"] = Value::Array(
        alt.as_object()
            .into_iter()
            .flat_map(|m| m.iter())
            .map(|(slot, item)| {
                let mut item = item.clone();
                item["slot"] = Value::from(slot.as_str());
                item
            })
            .collect(),
    );
    // Preserve the positions of existing comparison sources.
    choices.push(DiffSource {
        name: "Planned gear · Set II",
        items: alt,
        capture: false,
        model: Some(model),
        saved: None,
    });
    diff_screen(choices)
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
        fn find(w: &gtk::Widget, key: &str) -> Option<gtk::Widget> {
            if w.widget_name() == key {
                return Some(w.clone());
            }
            let mut child = w.first_child();
            while let Some(w) = child {
                if let Some(found) = find(&w, key) {
                    return Some(found);
                }
                child = w.next_sibling();
            }
            None
        }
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
        let page: &gtk::Widget = page.upcast_ref();
        assert!(has_label(page, "Eagle Cry"));
        assert!(has_label(page, "Bone Wand"));
        assert!(has_label(page, "−9 pp"));
        for cell in ["Modifier", "From", "To", "Change"] {
            assert!(has_label(&find(page, "diff-affixes").unwrap(), cell));
        }
        let click = |name| {
            find(page, name)
                .unwrap()
                .downcast::<gtk::ToggleButton>()
                .unwrap()
                .set_active(true)
        };
        let store = builds::Store::memory().unwrap();
        let copy = store
            .create("Edited native copy", "Witch", "Infernalist", true)
            .unwrap();
        let roll = store
            .gear_options(&copy)
            .unwrap()
            .into_iter()
            .find(|r| r.stat == "wand_mod_all_spell_damage_+%_final")
            .unwrap();
        let changed = store
            .set_roll(&copy, &roll.slot, &roll.modifier, roll.field, 52)
            .unwrap();
        let one_slot = page_with_source(
            &before,
            &changed.model(calc::planned()),
            Some(after.clone()),
        );
        find(one_slot.upcast_ref(), "diff-from")
            .unwrap()
            .downcast::<gtk::DropDown>()
            .unwrap()
            .set_selected(3);
        find(one_slot.upcast_ref(), "diff-to")
            .unwrap()
            .downcast::<gtk::DropDown>()
            .unwrap()
            .set_selected(0);
        assert!(has_label(
            one_slot.upcast_ref(),
            "Entangle Fissure tooltip DPS"
        ));
        assert!(has_label(one_slot.upcast_ref(), "Entangle effective level"));
        click("diff-slot-off");
        assert!(has_label(page, "Woe Bane"));
        assert!(has_label(page, "Displayed Spirit: 167"));
        assert!(has_label(page, "Base Spirit: 100"));
        assert!(has_label(page, "+29"));
        click("diff-slot-ring2");
        assert!(has_label(page, "Amethyst Ring"));
        assert!(has_label(page, "Unknown"));
        assert!(!has_label(page, "Glyph Knuckle"));
        let target = find(page, "diff-to")
            .unwrap()
            .downcast::<gtk::DropDown>()
            .unwrap();
        target.set_selected(2);
        click("diff-slot-off");
        assert!(has_label(page, "Onslaught Grinder"));
        click("diff-slot-main");
        target.set_selected(1);
        find(page, "diff-reverse")
            .unwrap()
            .downcast::<gtk::Button>()
            .unwrap()
            .emit_clicked();
        assert_eq!(
            find(page, "diff-from")
                .unwrap()
                .downcast::<gtk::DropDown>()
                .unwrap()
                .selected(),
            1
        );
        assert!(has_label(page, "+9 pp"));
        click("diff-filter");
        assert!(
            find(page, "diff-slot-ring2").is_some(),
            "unverified gear stays visible"
        );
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
        let dps = |reports: &[calc::damage::SkillReport]| {
            reports
                .iter()
                .find(|r| r.name == "Entangle")
                .unwrap()
                .parts
                .iter()
                .find(|p| p.name == "Fissure")
                .unwrap()
                .dps
                .unwrap()
        };
        assert!(dps(&delta.player[1]) < dps(&delta.player[0]));
        assert_eq!(
            delta.resources[0].as_ref().unwrap().spirit_total,
            delta.resources[1].as_ref().unwrap().spirit_total
        );
    }

    #[test]
    fn compared_main_slot_preserves_scoped_spell_dps_without_merging_alternate_hits() {
        let id = "Metadata/Items/Gems/SkillGemComet";
        let store = builds::Store::memory().unwrap();
        let copy = store
            .create("Diff DPS", "Witch", "Infernalist", true)
            .unwrap();
        let source = store
            .create("Diff DPS source", "Witch", "Infernalist", true)
            .unwrap();
        let from = store
            .edit_gem(
                &source,
                builds::gem_picker::Target {
                    group: 0,
                    socket: None,
                },
                Some(id),
                20,
            )
            .unwrap()
            .model(calc::planned());
        let modifier = store
            .gear_options(&copy)
            .unwrap()
            .into_iter()
            .find(|f| f.stat == "wand_mod_all_spell_damage_+%_final")
            .unwrap();
        let to = store
            .set_roll(
                &copy,
                &modifier.slot,
                &modifier.modifier,
                modifier.field,
                52,
            )
            .unwrap()
            .model(calc::planned());
        let delta = impact(&from, &to, "main").unwrap().unwrap();
        let [a, b] = delta.player.each_ref().map(|reports| skill_values(reports));
        let key = (id, "CometPlayer", REPEATABLE_DPS);
        assert!(a[&key].1 > b[&key].1);
        assert_eq!(
            a.keys()
                .filter(|&&(skill, _, value)| skill == id && value.contains("DPS"))
                .count(),
            1
        );
        assert!(
            !b.keys()
                .any(|&(key, _, _)| key == "Metadata/Items/Gem/SkillGemEntangle")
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
    fn four_column_rows_keep_scopes_totals_and_unknowns() {
        let a = json!({"lines":["57% more Spell Damage", "Gain 30% of Damage as Extra Cold Damage", "+4 to Level of all Physical Spell Skills"], "properties":{"spirit":100}, "stats":[["local_spirit_+%", 38]],"sockets":[{"state":"unknown"}]});
        let b = json!({"lines":["57% increased Spell Damage", "Gain 21% of Damage as Extra Cold Damage", "+4 to Level of all Physical Spell Skills"], "properties":{"Spirit":167},"sockets":[{"state":"unknown"}]});
        let rows = rows_for(&a, &b, false, false);
        let row = |title| rows.iter().find(|r| r.modifier == title).unwrap();
        assert_eq!(row("More Spell Damage").change, "Removed");
        assert_eq!(row("Increased Spell Damage").change, "Added");
        assert_eq!(row("Damage gained as extra Cold Damage").change, "−9 pp");
        assert_eq!(
            row("Level of all Physical Spell Skills").change,
            "Unchanged"
        );
        assert_eq!(row("Spirit on item").from, "138");
        assert_eq!(row("Spirit on item").change, "+29");
        assert_eq!(row("Item socket 1").change, "Unknown");
        assert!(
            rows_for(&a, &Value::Null, false, true)
                .iter()
                .all(|r| r.to == "Unknown" && r.change == "Unknown")
        );
    }

    #[test]
    fn applied_socket_rows_keep_duplicate_runes_in_separate_positions() {
        let old = json!({"applied_sockets":["RuneFireGreater",null]});
        let new = json!({"applied_sockets":["RuneFireGreater","RuneFireGreater"]});
        let rows = rows_for(&old, &new, false, false);
        assert!(
            rows.iter()
                .any(|r| r.modifier == "Applied socket 1" && r.change == "Unchanged")
        );
        assert!(rows.iter().any(|r| r.modifier == "Applied socket 2"
            && r.from == "Empty"
            && r.to == "Greater Desert Rune"));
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
