//! Native Armour and Evasion ratings for a pinned planned fixture or recorded gear.
//! Ratings are not chances, mitigation percentages, or a predictive Runic Ward model.
use serde_json::Value;
use std::collections::{BTreeMap, BTreeSet};

type R<T> = Result<T, &'static str>;
type Range = [i64; 2];
type Pair = [Range; 2]; // Armour then Evasion.
const ARM: usize = 0;
const EVA: usize = 1;
const TREE: &str = "73854d1d3484e99dac5a4f82f3b6e0ab9ee45c18";
const SOURCE: &str = "PoB2 v0.26.0 Misc.lua, Item.lua, CalcDefence.lua and ModParser.lua";
const ARMOUR_SLOTS: [&str; 6] = ["head", "body", "gloves", "boots", "off", "third"];
const EQUIPMENT: [&str; 10] = [
    "main", "off", "head", "body", "amulet", "ring1", "ring2", "gloves", "boots", "belt",
];

#[derive(Debug, Clone, Copy, Default)]
pub struct Options {
    /// Explicit confirmed global increases, Armour / Evasion (e.g. active Kaom's Lesson).
    /// Do not pass item rolls or campaign percentages already represented in input.
    pub added_increases: [i64; 2],
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CaptureSet {
    I,
    II,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Conversion {
    EvasionToArmour,
    ArmourToEvasion,
}
#[derive(Debug)]
pub struct Trace {
    pub source: String,
    pub modifier: String,
    pub armour: Range,
    pub evasion: Range,
}
#[derive(Debug)]
pub struct Report {
    pub armour: Range,
    pub evasion: Range,
    pub base: Pair,
    pub increases: Pair,
    pub conversion: Option<Conversion>,
    /// Sum of observed item Ward headers only; not a calculated character Ward stat.
    pub observed_item_ward: Option<i64>,
    pub partial: bool,
    pub sources: Vec<Trace>,
    pub notes: Vec<String>,
    pub applied_passives: crate::passive_coverage::Applied,
}
#[derive(Default)]
struct Model {
    flat: Pair,
    inc: Pair,
    conversion: Option<Conversion>,
    observed_ward: Option<i64>,
    sources: Vec<Trace>,
    notes: Vec<String>,
    applied_passives: crate::passive_coverage::Applied,
    partial: bool,
}
fn range(v: &Value) -> R<Range> {
    let out = if let Some(n) = v.as_i64() {
        [n, n]
    } else {
        [
            v["min"]
                .as_i64()
                .ok_or("Malformed rating or modifier minimum.")?,
            v["max"]
                .as_i64()
                .ok_or("Malformed rating or modifier maximum.")?,
        ]
    };
    if out[0] > out[1] || out.iter().any(|x| !(-1_000_000..=1_000_000).contains(x)) {
        return Err("Invalid rating or modifier range.");
    }
    Ok(out)
}
fn optional(v: &Value) -> R<Range> {
    if v.is_null() { Ok([0; 2]) } else { range(v) }
}
fn add(a: &mut Pair, b: Pair) {
    for i in 0..2 {
        for j in 0..2 {
            a[i][j] += b[i][j];
        }
    }
}
fn apply(mask: [bool; 2], v: Range) -> Pair {
    mask.map(|yes| if yes { v } else { [0; 2] })
}
fn scale(base: i64, inc: i64, q: i64) -> i64 {
    // All supported inputs bounded; nonnegative integer nearest with half up.
    let numerator = base.max(0) as i128 * (100 + inc).max(0) as i128 * (100 + q).max(0) as i128;
    ((numerator + 5000) / 10000) as i64
}
fn mode(slot: &str) -> bool {
    ARMOUR_SLOTS.contains(&slot)
}
fn typed(key: &str) -> Option<(bool, bool, [bool; 2])> {
    let local = key.starts_with("local_");
    let k = key.trim_start_matches("local_");
    let row = match k {
        "base_physical_damage_reduction_rating" | "base_armour" => (false, [true, false]),
        "base_evasion_rating" => (false, [false, true]),
        "base_armour_and_evasion_rating" | "base_armour_and_evasion" => (false, [true, true]),
        "physical_damage_reduction_rating_+%" | "armour_+%" | "armour_and_energy_shield_+%" => {
            (true, [true, false])
        }
        "evasion_rating_+%" | "evasion_and_energy_shield_+%" => (true, [false, true]),
        "armour_and_evasion_+%"
        | "armour_and_evasion_and_energy_shield_+%"
        | "global_armour_evasion_energy_shield_+%"
        | "defences_+%" => (true, [true, true]),
        _ => return None,
    };
    Some((local, row.0, row.1))
}
fn text_modifier(line: &str) -> Option<(bool, bool, [bool; 2], i64)> {
    let line = line.trim().to_ascii_lowercase();
    let (a, b) = line.split_once(' ')?;
    let (inc, n, k) = if let Some(a) = a.strip_suffix('%') {
        let n = a.parse::<i64>().ok()?;
        if let Some(k) = b.strip_prefix("increased ") {
            (true, n, k)
        } else {
            (true, -n, b.strip_prefix("reduced ")?)
        }
    } else {
        (false, a.parse::<i64>().ok()?, b.strip_prefix("to ")?)
    };
    let global = k.starts_with("global ");
    let mask = match k.trim_start_matches("global ") {
        "armour" | "armour and energy shield" => [true, false],
        "evasion"
        | "evasion rating"
        | "evasion and energy shield"
        | "evasion rating and energy shield" => [false, true],
        "armour and evasion"
        | "armour and evasion rating"
        | "armour, evasion and energy shield"
        | "defences" => [true, true],
        _ => return None,
    };
    Some((global, inc, mask, n))
}
fn relevant(line: &str) -> bool {
    let line = line.trim().to_ascii_lowercase();
    if line.starts_with("minions ")
        || line.starts_with("allies ")
        || line.starts_with("enemy ")
        || line.starts_with("enemies ")
        || line.starts_with("minion_")
        || line.starts_with("allies_")
    {
        return false;
    }
    if line.contains("armour break")
        || line.contains("armour is broken")
        || line.contains("armour broken")
        || line.contains("break armour")
        || line.contains("body armour and a staff")
        || line.contains("martial weapon and body armour")
        || line.contains("when you have no body armour") && !line.contains("evasion")
    {
        return false;
    }
    // Context such as armour applying to elemental hits, Deflection, and evade chance
    // describes neither of these two raw ratings.
    if line.contains("applies to elemental damage")
        || line.contains("applying to elemental damage")
        || line.contains(" as deflection")
        || line.contains("chance to evade")
    {
        return false;
    }
    [
        "armour",
        "evasion",
        "defences",
        "physical_damage_reduction_rating",
        "physical damage reduction rating",
    ]
    .iter()
    .any(|k| line.contains(k))
}
impl Model {
    fn new(o: Options) -> R<Self> {
        if o.added_increases.iter().any(|n| !(-100..=1000).contains(n)) {
            return Err("Campaign defence increase outside checked input bounds.");
        }
        let mut m = Self::default();
        m.add("Character base", SOURCE, false, [[0, 0], [7, 7]]);
        if o.added_increases != [0, 0] {
            m.add(
                "Explicit inputs",
                "Global defence increases",
                true,
                o.added_increases.map(|n| [n, n]),
            );
        }
        Ok(m)
    }
    fn add(&mut self, source: &str, label: &str, inc: bool, v: Pair) {
        if v == [[0, 0]; 2] {
            return;
        }
        add(if inc { &mut self.inc } else { &mut self.flat }, v);
        self.sources.push(Trace {
            source: source.into(),
            modifier: label.into(),
            armour: v[ARM],
            evasion: v[EVA],
        });
    }
    fn line(&mut self, source: &str, label: &str) -> R<bool> {
        if let Some((_, inc, mask, n)) = text_modifier(label) {
            self.add(source, label, inc, apply(mask, range(&Value::from(n))?));
            return Ok(true);
        }
        let conv = match label.trim().to_ascii_lowercase().as_str() {
            "converts all evasion rating to armour" => Some(Conversion::EvasionToArmour),
            "convert all armour to evasion rating" | "converts all armour to evasion rating" => {
                Some(Conversion::ArmourToEvasion)
            }
            _ => None,
        };
        let Some(conv) = conv else {
            return Ok(false);
        };
        if self.conversion.is_some() {
            return Err("Multiple or chained defence conversions are not evaluated.");
        }
        self.conversion = Some(conv);
        self.sources.push(Trace {
            source: source.into(),
            modifier: label.into(),
            armour: [0; 2],
            evasion: [0; 2],
        });
        Ok(true)
    }
    fn finish(mut self) -> Report {
        let mut base = self.flat;
        if let Some(conv) = self.conversion {
            let (src, dst) = match conv {
                Conversion::EvasionToArmour => (EVA, ARM),
                Conversion::ArmourToEvasion => (ARM, EVA),
            };
            let source = std::mem::take(&mut base[src]);
            for (dest, amount) in base[dst].iter_mut().zip(source) {
                *dest += amount;
            }
            self.notes.push("Converted base is scaled by the destination rating's increases; source-only increases do not transfer.".into());
        }
        let result = std::array::from_fn::<_, 2, _>(|i| {
            std::array::from_fn(|j| scale(base[i][j], self.inc[i][j], 0))
        });
        Report {
            armour: result[ARM],
            evasion: result[EVA],
            base,
            increases: self.inc,
            conversion: self.conversion,
            observed_item_ward: self.observed_ward,
            partial: self.partial,
            sources: self.sources,
            notes: self.notes,
            applied_passives: self.applied_passives,
        }
    }
}
/// Check the pinned canonical fixture. Does not read data from a live game.
pub fn evaluate(b: &Value, o: Options) -> R<Report> {
    if b["schema"] != 1
        || b["catalog"] != "1.0.0.4"
        || b["tree_revision"] != TREE
        || b["character_class"] != "Witch"
        || b["ascendancy"] != "Infernalist"
    {
        return Err("Checked defences require the pinned Witch/Infernalist fixture.");
    }
    let table: Value = serde_json::from_str(include_str!(
        "../../../assets/preview/requirement-inputs.json"
    ))
    .expect("pinned item implicits");
    let mut m = Model::new(o)?;
    let mut ids = BTreeSet::new();
    for n in b["tree"]
        .as_array()
        .ok_or("Missing allocated tree.")?
        .iter()
        .chain(Some(&b["instill"]).filter(|n| !n.is_null()))
    {
        let id = n["id"].as_str().ok_or("Passive without native ID.")?;
        if !ids.insert(id) {
            continue;
        }
        let name = n["name"].as_str().unwrap_or(id);
        for line in n["stats"]
            .as_array()
            .ok_or("Malformed passive modifiers.")?
            .iter()
            .filter_map(Value::as_str)
            .flat_map(str::lines)
        {
            if m.line(name, line)? {
                crate::passive_coverage::record(&mut m.applied_passives, id, line);
            } else if relevant(line) {
                return Err("An active passive defence modifier is outside checked scope.");
            }
        }
    }
    let mut seen = BTreeSet::new();
    let equipment = crate::skill_system::GearContext::from_snapshot(b)?;
    for item in equipment.wearer_rows() {
        let slot = item["slot"].as_str().ok_or("Item has no slot.")?;
        if !seen.insert(slot) {
            return Err("Duplicate equipment slot.");
        }
        if ["life", "mana"].contains(&slot) || slot.starts_with("charm") {
            continue;
        }
        if !EQUIPMENT.contains(&slot) {
            return Err("Unreviewed planned equipment slot.");
        }
        let id = item["id"].as_str().ok_or("Item has no native ID.")?;
        let name = item["name"].as_str().unwrap_or(id);
        let imp = table["base_implicits"][id]
            .as_array()
            .ok_or("Base armour/evasion rules not reviewed for this item.")?;
        planned_item(&mut m, item, name, slot, imp)?;
    }
    m.notes.push("Runic Ward has its own capacity/regeneration report; block, evade chance and hit mitigation are not derived by this rating calculation.".into());
    Ok(m.finish())
}
/// Consume normalized planned gear. Local and quality rounding happens
/// before global increases for both draft and snapshot adapters.
fn planned_item(m: &mut Model, item: &Value, name: &str, slot: &str, imp: &[Value]) -> R<()> {
    let properties = item["properties"]
        .as_object()
        .ok_or("Missing item properties.")?;
    let captured = properties.contains_key("Armour") || properties.contains_key("Evasion Rating");
    if captured {
        return Err("Captured rating headers cannot be combined with planned local rolls.");
    }
    if properties.contains_key("ward") || properties.contains_key("Runic Ward") {
        m.notes.push(format!(
            "{name}: Runic Ward is evaluated separately from Armour and Evasion."
        ));
    }
    let mut base = [
        optional(&item["properties"]["armour"])?,
        optional(&item["properties"]["evasion"])?,
    ];
    let mut inc = [[0; 2]; 2];
    let mut mapped_labels = BTreeSet::new();
    let mut apply_stat = |key: &str, v: Range, label: &str| -> R<()> {
        if let Some((local, is_inc, mask)) = typed(key) {
            mapped_labels.insert(label.to_ascii_lowercase());
            let x = apply(mask, v);
            if local {
                if !mode(slot) {
                    return Err("Item-local defence modifier on a non-armour slot.");
                }
                add(if is_inc { &mut inc } else { &mut base }, x);
            } else {
                m.add(name, label, is_inc, x);
            }
        } else if relevant(key) {
            return Err("An active typed equipment defence modifier is outside checked scope.");
        }
        Ok(())
    };
    for e in imp {
        let key = e[2].as_str().ok_or("Malformed base implicit ID.")?;
        let a = range(&e[0])?[0];
        let b = range(&e[1])?[1];
        if a > b {
            return Err("Reversed implicit range.");
        }
        apply_stat(key, [a, b], key)?;
    }
    for e in item["stats"]
        .as_array()
        .ok_or("Missing typed equipment modifiers.")?
    {
        let key = e[0].as_str().ok_or("Malformed equipment stat ID.")?;
        if typed(key).is_some() || relevant(key) {
            apply_stat(key, range(&e[1])?, e[2].as_str().unwrap_or(key))?;
        }
    }
    for line in lines(item, "lines") {
        if relevant(line) && !mapped_labels.contains(&line.to_ascii_lowercase()) {
            return Err("An equipment defence line has no checked typed modifier.");
        }
    }
    let quality = item["quality"].as_i64().unwrap_or(0);
    if !(0..=30).contains(&quality)
        || (!item["quality"].is_null() && !item["quality"].is_i64())
        || (quality != 0 && !mode(slot))
    {
        return Err("Unsupported equipment defence quality.");
    }
    let rating =
        std::array::from_fn(|i| std::array::from_fn(|j| scale(base[i][j], inc[i][j], quality)));
    if rating != [[0, 0]; 2] {
        m.add(
            name,
            &format!("Item after local bases {base:?}, increases {inc:?}, {quality}% quality"),
            false,
            rating,
        );
    }
    if item["sockets"]
        .as_array()
        .is_some_and(|s| s.iter().any(|r| r["state"] != "empty"))
    {
        m.partial = true;
        m.notes
            .push(format!("{name}: unverified socket effects not applied."));
    }
    Ok(())
}

pub(crate) fn evaluate_draft(
    gear: &[Value],
    passive_rows: &[crate::draft_sheet::PassiveInput],
) -> R<Report> {
    let mut m = Model::new(Options::default())?;
    for node in passive_rows {
        let source = format!("{} · #{}", node.name, node.id);
        for line in node
            .stats
            .iter()
            .flat_map(|text| text.lines())
            .map(str::trim)
        {
            if m.line(&source, line)? {
                crate::passive_coverage::record(&mut m.applied_passives, &node.id, line);
            } else if relevant(line) {
                m.partial = true;
                m.notes.push(format!(
                    "{source}: not included in the defence subtotal: {line}"
                ));
            }
        }
    }
    let mut seen = BTreeSet::new();
    for item in gear {
        let name = item["name"].as_str().unwrap_or("Equipment");
        let Some(slot) = item["slot"].as_str() else {
            // Callers without a trusted slot cannot contribute local or global
            // ratings. Record the omission rather than attaching the item to
            // an invented slot.
            m.partial = true;
            m.notes.push(format!(
                "{name}: equipment slot is not verified for defence."
            ));
            continue;
        };
        if !seen.insert(slot) {
            return Err("Duplicate equipment slot.");
        }
        if ["life", "mana"].contains(&slot) || slot.starts_with("charm") {
            continue;
        }
        if !EQUIPMENT.contains(&slot) || item["catalog_base_units"] != true {
            m.partial = true;
            m.notes
                .push(format!("{name}: no verified planned base properties."));
            continue;
        }
        let mut stats = Vec::new();
        for field in ["fixed_implicit_stats", "craft_stats", "socket_stats"] {
            if field == "craft_stats" && item["craft_exact"] != true {
                continue;
            }
            for entry in item[field].as_array().into_iter().flatten() {
                let key = entry[0].as_str().ok_or("Malformed draft item stat ID.")?;
                if typed(key).is_some() {
                    stats.push(entry.clone());
                } else if relevant(key) {
                    m.partial = true;
                    m.notes
                        .push(format!("{name}: unmodeled defence stat {key}."));
                }
            }
        }
        if item["rarity"] == "Unique"
            && (item["lines"].is_null() || lines(item, "lines").any(relevant))
        {
            m.partial = true;
            m.notes.push(format!(
                "{name}: unselected unique defence rolls are not included."
            ));
        }
        if mode(slot) && item["quality"].is_null() {
            m.partial = true;
            m.notes
                .push(format!("{name}: no quality added; no quality is recorded."));
        }
        planned_item(
            &mut m,
            &serde_json::json!({
                "properties": item["properties"], "stats": stats, "quality": item["quality"],
            }),
            name,
            slot,
            &[],
        )?;
    }
    m.notes.push(
        "Armour and Evasion Rating are verified subtotals; block and mitigation are not derived."
            .into(),
    );
    Ok(m.finish())
}

fn lines<'a>(item: &'a Value, k: &str) -> impl Iterator<Item = &'a str> {
    item[k]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(Value::as_str)
        .flat_map(str::lines)
}
/// Read the fixed bundled tooltip input, using Set I overrides only for Set I.
pub fn captured(set: CaptureSet, o: Options) -> R<Report> {
    let data: Value = serde_json::from_str(include_str!(
        "../../../assets/preview/in-game-equipment.json"
    ))
    .expect("pinned capture");
    evaluate_capture(&data, set, o)
}
pub fn evaluate_capture(c: &Value, set: CaptureSet, o: Options) -> R<Report> {
    let mut slots: BTreeMap<&str, &Value> = c["slots"]
        .as_object()
        .ok_or("Missing recorded equipment.")?
        .iter()
        .map(|(k, v)| (k.as_str(), v))
        .collect();
    if set == CaptureSet::I {
        slots.extend(
            c["current"]["slots"]
                .as_object()
                .ok_or("Missing recorded Set I overrides.")?
                .iter()
                .map(|(k, v)| (k.as_str(), v)),
        );
    }
    let mut m = Model::new(o)?;
    let mut ward = None;
    let mut uncertain_ward = false;
    let mut seen = BTreeSet::new();
    for slot in EQUIPMENT {
        let Some(i) = slots.get(slot).filter(|i| i.is_object()) else {
            m.partial = true;
            m.notes
                .push(format!("No capture for {slot}; this is a known subtotal."));
            continue;
        };
        let name = i["name"].as_str().unwrap_or(slot);
        if i["capture"] == "art-only" {
            m.partial = true;
            m.notes.push(format!(
                "{name}: art only; unknown item modifiers were not treated as verified zero."
            ));
            continue;
        }
        let p = i["properties"]
            .as_object()
            .ok_or("Missing captured tooltip properties.")?;
        let mut value = [[0, 0]; 2];
        for (j, key) in ["Armour", "Evasion Rating"].into_iter().enumerate() {
            if let Some(v) = p.get(key) {
                let v = v.as_i64().filter(|n| (0..=1_000_000).contains(n)).ok_or(
                    "Captured rating requires an exact number; header range is unsupported.",
                )?;
                value[j] = [v, v];
            }
        }
        if let Some(w) = p.get("Runic Ward") {
            if let Some(n) = w.as_i64().filter(|n| (0..=1_000_000).contains(n)) {
                ward = Some(ward.unwrap_or(0) + n);
            } else {
                uncertain_ward = true;
                m.notes.push(format!("{name}: unsupported Ward header, so no complete Ward header subtotal is reported."));
            }
        }
        m.add(
            name,
            "Recorded item header (local rolls/augments/quality already included)",
            false,
            value,
        );
        for line in lines(i, "innate").chain(lines(i, "lines")) {
            if let Some((global, inc, mask, n)) = text_modifier(line) {
                if mode(slot) && !global {
                    // A local rating already incorporated in header must never be rescaled.
                    if mask
                        .iter()
                        .enumerate()
                        .any(|(j, yes)| *yes && value[j] == [0; 2])
                    {
                        // A hybrid defence modifier may lawfully be on pure ES gear.
                        // A flat modifier against an absent header is not verifiable.
                        if !inc {
                            return Err("Captured local flat defence has no exact rating header.");
                        }
                    }
                    continue;
                }
                m.add(name, line, inc, apply(mask, range(&Value::from(n))?));
            } else if !m.line(name, line)? && relevant(line) {
                return Err("A captured equipment defence effect is outside checked scope.");
            }
        }
        let g = &i["grantedPassive"];
        if let Some(id) = g["id"].as_str().filter(|id| seen.insert(id.to_string())) {
            for line in lines(g, "stats") {
                if !m.line(g["name"].as_str().unwrap_or(id), line)? && relevant(line) {
                    return Err("A captured instill defence effect is outside checked scope.");
                }
            }
        }
    }
    m.observed_ward = if uncertain_ward { None } else { ward };
    m.notes.push("Capture ratings use the bundled equipment and explicit global inputs; no live character tree or inferred campaign state. Ward is only an observed item-header subtotal.".into());
    Ok(m.finish())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    #[test]
    fn exact_planned_and_captured_ratings() {
        let r = evaluate(&crate::planned(), Options::default()).unwrap();
        assert_eq!(
            (r.armour, r.evasion, r.observed_item_ward),
            ([0; 2], [7; 2], None)
        );
        let r = captured(CaptureSet::I, Options::default()).unwrap();
        assert_eq!(
            (r.armour, r.evasion, r.observed_item_ward),
            ([578; 2], [263; 2], Some(78))
        );
        assert!(r.partial);
        let r = captured(CaptureSet::II, Options::default()).unwrap();
        assert_eq!(
            (r.armour, r.evasion, r.observed_item_ward),
            ([455; 2], [109; 2], Some(78))
        );
        assert!(!r.partial);
    }
    #[test]
    fn local_rounding_before_global_and_single_direction_conversion() {
        let mut b = crate::planned();
        let item = &mut b["items"][2];
        item["properties"]["armour"] = json!({"min":100,"max":104});
        item["quality"] = json!(20);
        item["stats"].as_array_mut().unwrap().extend([
            json!([
                "local_base_physical_damage_reduction_rating",
                3,
                "+3 to Armour"
            ]),
            json!([
                "local_physical_damage_reduction_rating_+%",
                12,
                "12% increased Armour"
            ]),
        ]);
        let named = |id, name, t| json!({"id":id,"name":name,"stats":[t]});
        let tree = b["tree"].as_array_mut().unwrap();
        tree.extend([
            named("gain-eva", "Evasion", "50% increased Evasion Rating"),
            named("plus-eva", "Evasion Flat", "+11 to Evasion Rating"),
            named(
                "convert",
                "Iron Reflexes",
                "Converts all Evasion Rating to Armour",
            ),
        ]);
        let r = evaluate(
            &b,
            Options {
                added_increases: [30, 0],
            },
        )
        .unwrap();
        assert_eq!(r.conversion, Some(Conversion::EvasionToArmour));
        assert_eq!(
            (r.base, r.armour, r.evasion),
            ([[156, 162], [0; 2]], [203, 211], [0; 2])
        );
        b["tree"].as_array_mut().unwrap().push(named(
            "reverse",
            "Opposite",
            "Convert all Armour to Evasion Rating",
        ));
        assert!(evaluate(&b, Options::default()).is_err());
    }
    #[test]
    fn unknown_and_capture_local_errors_are_not_silent() {
        let mut b = crate::planned();
        b["items"][0]["id"] = json!("unknown");
        assert!(evaluate(&b, Options::default()).is_err());
        let mut c: Value = serde_json::from_str(include_str!(
            "../../../assets/preview/in-game-equipment.json"
        ))
        .unwrap();
        c["slots"]["body"]["properties"]["Runic Ward"] = json!({"min":61,"max":66});
        let r = evaluate_capture(&c, CaptureSet::II, Options::default()).unwrap();
        assert_eq!(
            (r.armour, r.evasion, r.observed_item_ward),
            ([455; 2], [109; 2], None)
        );
        c["slots"]["body"]["properties"]["Armour"] = json!({"min":435,"max":439});
        assert!(evaluate_capture(&c, CaptureSet::II, Options::default()).is_err());
    }
}

#[cfg(test)]
mod shared_draft_tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn exact_armour_evasion_inputs_match_across_formats_without_double_scaling() {
        let properties = json!({"armour":{"min":100,"max":120},"evasion":40});
        let stats = json!([
            ["local_base_armour", 10, "+10 local Armour"],
            ["local_armour_+%", 50, "50% increased local Armour"]
        ]);
        let armour = "Metadata/Items/Armours/Helmets/FourHelmetInt8Endgame";
        let mut snapshot = crate::planned();
        snapshot["items"] = json!([{
            "id":armour,"name":"Test helmet","slot":"head","properties":properties,
            "stats":stats,"quality":20
        }]);
        snapshot["tree"] =
            json!([{"id":"test-arm","name":"Training", "stats":["50% increased Armour"]}]);
        snapshot["instill"] = Value::Null;
        let draft_nodes = [crate::draft_sheet::PassiveInput {
            id: "test-arm".into(),
            name: "Training".into(),
            stats: vec!["50% increased Armour".into()],
        }];
        let draft_gear = json!({
            "id":armour,"name":"Test helmet","slot":"head","properties":properties,
            "craft_stats":stats,"quality":20,"craft_exact":true,"catalog_base_units":true
        });
        let old = evaluate(&snapshot, Options::default()).unwrap();
        let same = evaluate_draft(std::slice::from_ref(&draft_gear), &draft_nodes).unwrap();
        assert_eq!((same.armour, same.evasion), ([297, 351], [55; 2]));
        assert_eq!((same.armour, same.evasion), (old.armour, old.evasion));
        assert_eq!(same.applied_passives, old.applied_passives);
        let mut unknown = draft_gear.clone();
        unknown["craft_exact"] = json!(false);
        unknown["quality"] = Value::Null;
        let base = evaluate_draft(&[unknown], &draft_nodes).unwrap();
        assert!(base.partial);
        assert_eq!((base.armour, base.evasion), ([150, 180], [47; 2]));
        let mut final_rating = draft_gear;
        final_rating["properties"] = json!({"Armour":198,"Evasion Rating":48});
        assert!(evaluate_draft(&[final_rating], &draft_nodes).is_err());
    }
}
