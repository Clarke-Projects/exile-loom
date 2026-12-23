//! Grant-scoped typed filter operations. Large UTF-8 uploads are bounded
//! in-memory and revision-pinned; no caller paths or filesystem targets.
use super::{Server, only};
use serde_json::{Map, Value, json};
use std::time::{SystemTime, UNIX_EPOCH};

const CHUNK: usize = 2048;

#[derive(Default)]
pub(super) struct Upload {
    id: String,
    expected: Value,
    text: String,
    complete: bool,
}

pub(super) fn target() -> Value {
    json!({"type":"string","const":"managed-filter"})
}
pub(super) fn expected() -> Value {
    json!({"type":"object","properties":{
        "grant":{"type":"string"},"revision":{"type":"integer","minimum":1},"sha256":{"type":"string"}
    },"required":["grant","revision","sha256"],"additionalProperties":false})
}
pub(super) fn ops() -> Value {
    let line = json!({"type":"integer","minimum":1});
    let exact = |kind: &str, fields: Value, required: &[&str]| {
        let mut properties = fields.as_object().unwrap().clone();
        properties.insert("op".into(), json!({"const":kind,"type":"string"}));
        let mut req = vec!["op"];
        req.extend(required);
        json!({"type":"object","properties":properties,"required":req,"additionalProperties":false})
    };
    json!({"type":"array","maxItems":64,"items":{"oneOf":[
        exact("set_action",json!({"rule_line":line,"action":{"enum":["Show","Hide"]}}),&["rule_line","action"]),
        exact("set_directive",json!({"rule_line":line,"name":{"type":"string"},"value":{"type":"string","maxLength":4096}}),&["rule_line","name","value"]),
        exact("remove_directive",json!({"rule_line":line,"name":{"type":"string"}}),&["rule_line","name"]),
        exact("move_rule",json!({"from_line":line,"to_line":line}),&["from_line","to_line"]),
        exact("duplicate_rule",json!({"rule_line":line}),&["rule_line"]),
        exact("delete_rule",json!({"rule_line":line}),&["rule_line"]),
        exact("insert_base_rule",json!({"base_name":{"type":"string"},"action":{"enum":["Show","Hide"]},"min_ilvl":{"type":"integer","minimum":1,"maximum":100}}),&["base_name","action"]),
        exact("set_overlay",json!({"base_names":{"type":"array","minItems":1,"maxItems":15,"items":{"type":"string"}}}),&["base_names"]),
        exact("remove_overlay",json!({}),&[]),
        exact("set_continue",json!({"rule_line":line,"enabled":{"type":"boolean"}}),&["rule_line","enabled"])
    ]}})
}
pub(super) fn simulate_item() -> Value {
    json!({"type":"object","properties":{
        "name":{"type":"string","minLength":1,"maxLength":256},
        "class":{"type":"string","maxLength":128},
        "rarity":{"enum":["Normal","Magic","Rare","Unique"]},
        "item_level":{"type":"integer","minimum":0,"maximum":65535},
        "drop_level":{"type":"integer","minimum":0,"maximum":65535},
        "area_level":{"type":"integer","minimum":0,"maximum":65535},
        "quality":{"type":"integer","minimum":0,"maximum":65535},
        "sockets":{"type":"integer","minimum":0,"maximum":65535},
        "gem_level":{"type":"integer","minimum":0,"maximum":65535},
        "stack_size":{"type":"integer","minimum":0,"maximum":65535},
        "waystone_tier":{"type":"integer","minimum":0,"maximum":65535},
        "unidentified_item_tier":{"type":"integer","minimum":0,"maximum":65535},
        "width":{"type":"integer","minimum":0,"maximum":65535},
        "height":{"type":"integer","minimum":0,"maximum":65535},
        "base_armour":{"type":"integer","minimum":0,"maximum":65535},
        "base_evasion":{"type":"integer","minimum":0,"maximum":65535},
        "base_energy_shield":{"type":"integer","minimum":0,"maximum":65535},
        "identified":{"type":"boolean"},"corrupted":{"type":"boolean"},"mirrored":{"type":"boolean"},
        "twice_corrupted":{"type":"boolean"},"any_enchantment":{"type":"boolean"},"always_show":{"type":"boolean"},
        "is_vaal_unique":{"type":"boolean"},"has_vaal_unique_mod":{"type":"boolean"},"explicit_mod_names":{"type":"array","maxItems":16,"items":{"type":"string","minLength":1,"maxLength":128},"description":"Complete explicitly supplied actual affix names (not tooltip stats), only on identified items."}
    },"required":["name"],"additionalProperties":false})
}
fn unsigned(v: Option<&Value>, default: usize) -> Result<usize, String> {
    v.map(|v| {
        v.as_u64()
            .and_then(|n| usize::try_from(n).ok())
            .ok_or("Expected a nonnegative integer.".to_owned())
    })
    .unwrap_or(Ok(default))
}
impl Server {
    fn filter_target(a: &Map<String, Value>) -> Result<&str, String> {
        a.get("target")
            .and_then(Value::as_str)
            .filter(|t| *t == builds::managed_filter::HANDLE)
            .ok_or(
                "Only the exact managed-filter handle is permitted; paths are not accepted.".into(),
            )
    }
    pub(super) fn filter_read(&self, a: &Map<String, Value>) -> Result<Value, String> {
        if !only(a, &["target", "expected", "offset", "rule_offset"]) {
            return Err("Unknown get_filter field.".into());
        }
        let store = self.open_read_store()?;
        builds::filter_proposals::read_filter_chunk(
            &store,
            Self::filter_target(a)?,
            a.get("expected"),
            unsigned(a.get("offset"), 0)?,
            unsigned(a.get("rule_offset"), 0)?,
        )
    }
    fn check_filter_pin(&self, a: &Map<String, Value>) -> Result<Value, String> {
        let pin = builds::filter_proposals::current_pin(
            &self.open_read_store()?,
            Self::filter_target(a)?,
        )?;
        if a.get("expected") != Some(&pin) {
            return Err(
                "Managed filter revision changed or missing expected pin. Call get_filter.".into(),
            );
        }
        Ok(pin)
    }
    pub(super) fn stage_filter(&mut self, a: &Map<String, Value>) -> Result<Value, String> {
        if !only(
            a,
            &[
                "target",
                "expected",
                "upload_id",
                "offset",
                "chunk",
                "complete",
            ],
        ) {
            return Err("Unknown stage_filter_text field.".into());
        }
        let pin = self.check_filter_pin(a)?;
        let offset = unsigned(a.get("offset"), 0)?;
        let chunk = a
            .get("chunk")
            .and_then(Value::as_str)
            .ok_or("chunk must be a string.")?;
        let complete = a
            .get("complete")
            .and_then(Value::as_bool)
            .ok_or("complete must be Boolean.")?;
        if chunk.len() > CHUNK || chunk.contains('\0') || (chunk.is_empty() && !complete) {
            return Err(
                "Each nonfinal chunk must contain 1–2048 UTF-8 bytes; NUL not permitted.".into(),
            );
        }
        let mut upload = if let Some(id) = a.get("upload_id") {
            if id.as_str() != Some(&self.filter_upload.id)
                || self.filter_upload.id.is_empty()
                || self.filter_upload.expected != pin
                || self.filter_upload.complete
                || offset != self.filter_upload.text.len()
            {
                return Err("Invalid, stale, completed, or out-of-order filter upload.".into());
            }
            // Reject an oversized append before taking the previous
            // session upload. The last accepted prefix remains retryable.
            if self.filter_upload.text.len().saturating_add(chunk.len())
                > builds::filter_proposals::MAX_BYTES
            {
                return Err("Filter upload exceeds 2 MB.".into());
            }
            std::mem::take(&mut self.filter_upload)
        } else {
            if offset != 0 {
                return Err("A new upload must start at byte offset 0.".into());
            }
            let ns = SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .map_err(|e| e.to_string())?
                .as_nanos();
            Upload {
                id: format!("filter-{ns}"),
                expected: pin,
                text: String::new(),
                complete: false,
            }
        };
        if upload.text.len().saturating_add(chunk.len()) > builds::filter_proposals::MAX_BYTES {
            return Err("Filter upload exceeds 2 MB.".into());
        }
        upload.text.push_str(chunk);
        upload.complete = complete;
        let result = json!({"upload_id":upload.id,"next_offset":upload.text.len(),"complete":upload.complete});
        self.filter_upload = upload;
        Ok(result)
    }
    pub(super) fn filter_edit(
        &self,
        a: &Map<String, Value>,
        submit: bool,
    ) -> Result<Value, String> {
        if !only(
            a,
            &[
                "target",
                "expected",
                "text",
                "ops",
                "upload_id",
                "agent_note",
            ],
        ) || (!submit && a.contains_key("agent_note"))
        {
            return Err("Unknown filter edit field.".into());
        }
        let pin = self.check_filter_pin(a)?;
        let mut spec = a.clone();
        if let Some(upload) = spec.remove("upload_id") {
            if spec.contains_key("text")
                || upload.as_str() != Some(&self.filter_upload.id)
                || self.filter_upload.expected != pin
                || !self.filter_upload.complete
            {
                return Err(
                    "Invalid or incomplete staged filter upload (or conflicting text).".into(),
                );
            }
            spec.insert("text".into(), json!(self.filter_upload.text));
        }
        spec.insert("schema".into(), json!(builds::filter_proposals::SCHEMA));
        spec.insert("kind".into(), json!("filter"));
        let names = catalog::base_names(self.release_path()).map_err(|e| e.to_string())?;
        let store = self.open_read_store()?;
        let spec = Value::Object(spec);
        if submit {
            let dir = builds::filter_proposals::inbox_dir(self.builds_db.as_ref().unwrap());
            let mut doc = builds::filter_proposals::submit_filter_catalog(
                &store,
                &dir,
                &spec,
                &self.client,
                Some(&names),
            )?;
            // Full proposal bytes remain in owner review; response cannot overflow
            // after committing an inbox entry merely because its text is large.
            doc.as_object_mut().unwrap().remove("text");
            Ok(
                json!({"proposal":doc,"next":"The owner reviews exact proposed bytes under Builds · Proposals. Approval updates only the managed copy; export remains manual."}),
            )
        } else {
            builds::filter_proposals::validate_managed_filter_catalog(&store, &spec, Some(&names))
        }
    }

    pub(super) fn filter_simulate(&self, a: &Map<String, Value>) -> Result<Value, String> {
        if !only(a, &["target", "expected", "item"]) {
            return Err("Unknown simulate_filter field.".into());
        }
        let pin = self.check_filter_pin(a)?;
        let text = builds::filter_proposals::pinned_text(
            &self.open_read_store()?,
            Self::filter_target(a)?,
            &pin,
        )?;
        let item = a
            .get("item")
            .and_then(Value::as_object)
            .ok_or("item must be an object.")?;
        if !only(
            item,
            &[
                "name",
                "class",
                "rarity",
                "item_level",
                "drop_level",
                "area_level",
                "quality",
                "sockets",
                "gem_level",
                "stack_size",
                "waystone_tier",
                "unidentified_item_tier",
                "width",
                "height",
                "base_armour",
                "base_evasion",
                "base_energy_shield",
                "identified",
                "corrupted",
                "mirrored",
                "twice_corrupted",
                "any_enchantment",
                "always_show",
                "is_vaal_unique",
                "has_vaal_unique_mod",
                "explicit_mod_names",
            ],
        ) {
            return Err("Unknown item field.".into());
        }
        let string = |key: &str, max: usize| -> Result<Option<&str>, String> {
            item.get(key)
                .map(|v| {
                    v.as_str()
                        .filter(|s| {
                            !s.is_empty() && s.len() <= max && !s.chars().any(char::is_control)
                        })
                        .ok_or(format!("Invalid {key}."))
                })
                .transpose()
        };
        let number = |key: &str| {
            item.get(key)
                .map(|v| {
                    v.as_u64()
                        .and_then(|n| u16::try_from(n).ok())
                        .ok_or(format!("Invalid {key}."))
                })
                .transpose()
        };
        let boolean = |key: &str| {
            item.get(key)
                .map(|v| v.as_bool().ok_or(format!("Invalid {key}.")))
                .transpose()
        };
        use filters::controls::{Item, Rarity};
        let rarity = match string("rarity", 6)? {
            Some("Normal") => Some(Rarity::Normal),
            Some("Magic") => Some(Rarity::Magic),
            Some("Rare") => Some(Rarity::Rare),
            Some("Unique") => Some(Rarity::Unique),
            None => None,
            _ => return Err("Invalid rarity.".into()),
        };
        let name = string("name", 256)?.ok_or("Item name is required.")?;
        let names = catalog::base_names(self.release_path()).map_err(|e| e.to_string())?;
        if !names.contains(name) {
            return Err("Item name is not an exact base in the installed catalog.".into());
        }
        let explicit_mod_names = if let Some(value) = item.get("explicit_mod_names") {
            let list = value
                .as_array()
                .filter(|v| v.len() <= 16)
                .ok_or("Invalid explicit_mod_names array.")?;
            if boolean("identified")? != Some(true) {
                return Err("Explicit mod names require Identified True".into());
            }
            Some(
                list.iter()
                    .map(|v| {
                        v.as_str()
                            .filter(|s| {
                                !s.is_empty() && s.len() <= 128 && !s.chars().any(char::is_control)
                            })
                            .ok_or_else(|| "Invalid explicit modifier name.".to_owned())
                    })
                    .collect::<Result<Vec<_>, String>>()?,
            )
        } else {
            None
        };
        let item = Item {
            name,
            explicit_mod_names: explicit_mod_names.as_deref(),
            rarity,
            class: string("class", 128)?,
            item_level: number("item_level")?,
            drop_level: number("drop_level")?,
            area_level: number("area_level")?,
            quality: number("quality")?,
            sockets: number("sockets")?,
            gem_level: number("gem_level")?,
            stack_size: number("stack_size")?,
            waystone_tier: number("waystone_tier")?,
            unidentified_item_tier: number("unidentified_item_tier")?,
            width: number("width")?,
            height: number("height")?,
            base_armour: number("base_armour")?,
            base_evasion: number("base_evasion")?,
            base_energy_shield: number("base_energy_shield")?,
            identified: boolean("identified")?,
            corrupted: boolean("corrupted")?,
            mirrored: boolean("mirrored")?,
            twice_corrupted: boolean("twice_corrupted")?,
            any_enchantment: boolean("any_enchantment")?,
            always_show: boolean("always_show")?,
            is_vaal_unique: boolean("is_vaal_unique")?,
            has_vaal_unique_mod: boolean("has_vaal_unique_mod")?,
        };
        let decision = filters::controls::preview(&filters::Document::parse(&text), &item);
        let outcome = match decision {
            filters::Decision::NoMatch => json!({"status":"no_match"}),
            filters::Decision::Indeterminate => json!({"status":"indeterminate"}),
            filters::Decision::Matched { line, action } => {
                json!({"status":"matched","rule_line":line,"action":format!("{action:?}")})
            }
        };
        Ok(
            json!({"expected":pin,"decision":outcome,"scope":"Native conservative local visibility simulation; unmatched or indeterminate is not an in-game result."}),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn oversized_filter_append_keeps_accepted_prefix_retryable() {
        let stamp = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let dir = std::env::temp_dir().join(format!(
            "exile-loom-filter-upload-{}-{stamp}",
            std::process::id()
        ));
        std::fs::create_dir(&dir).unwrap();
        let db = dir.join("builds.sqlite");
        let store = builds::Store::open(&db).unwrap();
        builds::managed_filter::grant_copy(&store, "Show\n").unwrap();
        let target = builds::managed_filter::HANDLE;
        let expected = builds::filter_proposals::current_pin(&store, target).unwrap();
        let len = builds::filter_proposals::MAX_BYTES - 1;
        let mut server = Server {
            builds_db: Some(db),
            filter_upload: Upload {
                id: "test-upload".into(),
                expected: expected.clone(),
                text: "x".repeat(len),
                complete: false,
            },
            ..Default::default()
        };
        let request = |chunk: &str| json!({"target":target,"expected":expected,"upload_id":"test-upload","offset":len,"chunk":chunk,"complete":true});
        assert!(
            server
                .stage_filter(request("xx").as_object().unwrap())
                .is_err()
        );
        assert_eq!(server.filter_upload.text.len(), len);
        let result = server
            .stage_filter(request("x").as_object().unwrap())
            .unwrap();
        assert_eq!(result["next_offset"], builds::filter_proposals::MAX_BYTES);
        assert_eq!(result["complete"], true);
        assert_eq!(server.filter_upload.id, "test-upload");
        assert_eq!(
            builds::managed_filter::editor_copy(&store)
                .unwrap()
                .as_deref(),
            Some("Show\n")
        );
        drop(store);
        std::fs::remove_dir_all(dir).unwrap();
    }
}
