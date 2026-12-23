//! P1a: export a parsed GGG reference build back to the OFFICIAL .build shape
//! (GGG developer docs, Build Planner, format "Version 1 (Experimental)").
//!
//! Source ids only — catalog resolutions, warnings and the reference-persistence
//! fields of `to_json` are NOT part of the official format and stay out. The
//! reference stance is preserved: exported gear text is reference text, never
//! calculator input or executable markup.
use serde_json::{Value, json};

use crate::{EquipmentNote, Gem, LevelInterval, Passive, ReferenceBuild, Skill};

/// Official spec: entries may be a bare id string OR an object; collapse to a
/// string when no optional field is present (matches the doc example's style).
/// Structural round-trip only — byte-identical re-export is not promised.
fn gem_entry(g: &Gem) -> Value {
    if g.level_interval.is_none() && g.additional_text.is_none() {
        return json!(g.source_id);
    }
    let mut o = json!({"id": g.source_id});
    if let Some(LevelInterval(lo, hi)) = g.level_interval {
        o["level_interval"] = json!([lo, hi]);
    }
    if let Some(t) = &g.additional_text {
        o["additional_text"] = json!(t);
    }
    o
}

fn passive_entry(p: &Passive) -> Value {
    if p.level_interval.is_none() && p.additional_text.is_none() {
        return json!(p.source_id);
    }
    let mut o = json!({"id": p.source_id});
    if let Some(LevelInterval(lo, hi)) = p.level_interval {
        o["level_interval"] = json!([lo, hi]);
    }
    if let Some(t) = &p.additional_text {
        o["additional_text"] = json!(t);
    }
    o
}

fn skill_entry(s: &Skill) -> Value {
    let mut o = json!({"id": s.gem.source_id});
    if let Some(LevelInterval(lo, hi)) = s.gem.level_interval {
        o["level_interval"] = json!([lo, hi]);
    }
    if let Some(t) = &s.gem.additional_text {
        o["additional_text"] = json!(t);
    }
    if let Some(supports) = &s.supports {
        // None means "links were not recorded" (key absent); Some(empty) is an
        // explicit empty array — the distinction survives the export.
        o["support_skills"] = Value::Array(supports.iter().map(gem_entry).collect());
    }
    o
}

fn slot_entry(e: &EquipmentNote) -> Value {
    let mut o = json!({"inventory_id": e.inventory_id});
    if let Some(x) = e.slot_x {
        o["slot_x"] = json!(x);
    }
    if let Some(y) = e.slot_y {
        o["slot_y"] = json!(y);
    }
    if let Some(LevelInterval(lo, hi)) = e.level_interval {
        o["level_interval"] = json!([lo, hi]);
    }
    if let Some(u) = &e.unique_name {
        o["unique_name"] = json!(u);
    }
    if let Some(t) = &e.additional_text {
        o["additional_text"] = json!(t);
    }
    o
}

impl ReferenceBuild {
    /// The official .build object. `parse_ggg(to_ggg_json(parse_ggg(x)))` equals
    /// `parse_ggg(x)` for the same resolver, modulo the string/object
    /// normalization the official format allows.
    pub fn to_ggg_json(&self) -> Value {
        let mut out = json!({"name": self.name});
        if let Some(a) = &self.author {
            out["author"] = json!(a);
        }
        if let Some(l) = &self.link {
            out["link"] = json!(l);
        }
        if let Some(d) = &self.description {
            out["description"] = json!(d);
        }
        if let Some(asc) = &self.ascendancy_id {
            out["ascendancy"] = json!(asc);
        }
        if let Some(ps) = &self.passives {
            out["passives"] = Value::Array(ps.iter().map(passive_entry).collect());
        }
        if let Some(ss) = &self.skills {
            out["skills"] = Value::Array(ss.iter().map(skill_entry).collect());
        }
        if let Some(eq) = &self.equipment {
            out["inventory_slots"] = Value::Array(eq.iter().map(slot_entry).collect());
        }
        out
    }
}
