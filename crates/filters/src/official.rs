//! Official GGG ItemFilter API shapes (developer docs, "Account Item Filters"
//! + "object ItemFilter", scope `account:item_filter`).
//!
//! P3-ready: `create_envelope` produces exactly the documented
//! `POST /item-filter` body, and `parse_record` accepts exactly the
//! documented response shapes. There is NO network here — this is the local
//! conformance layer that turns a future authenticated push into a one-line
//! handoff. Field semantics follow the docs verbatim:
//! - create body: filter_name (string), realm (pc|xbox|sony|poe2),
//!   description/version ?string, type ?string (Normal|Ruthless),
//!   public ?bool (defaults to false), filter (string).
//! - update body: partial; `public` must be true if present (a public filter
//!   cannot be made private again — server-side state rule, surfaced here as
//!   a local violation when an update body carries public=false).
//! - record: id/filter_name/realm/description/version/type are strings;
//!   public ?bool; filter ?string (absent when listing); validation ?object
//!   {valid bool, version ?string, validated ?string ISO8601} (absent when
//!   listing). A 202 Accepted response carries an extra error object for
//!   additional processing — `parse_record` rejects that shape explicitly so
//!   callers never confuse it with a completed create/update.

use serde_json::{Value, json};

/// realm values accepted by the API (docs: "pc, xbox, sony, or poe2").
pub const REALMS: [&str; 4] = ["pc", "xbox", "sony", "poe2"];
/// type values (docs: "either Normal or Ruthless").
pub const TYPES: [&str; 2] = ["Normal", "Ruthless"];

/// Build the `POST /item-filter` create body from a filter name + text.
/// `public` defaults to false per the docs. Fail-closed: every violation is
/// reported, nothing is silently dropped.
pub fn create_envelope(
    filter_name: &str,
    realm: &str,
    filter: &str,
    description: Option<&str>,
    version: Option<&str>,
    filter_type: Option<&str>,
    public: Option<bool>,
) -> Result<Value, String> {
    let errors = validate_create_shape(filter_name, realm, filter, filter_type);
    if !errors.is_empty() {
        return Err(errors.join("; "));
    }
    let mut o = json!({
        "filter_name": filter_name,
        "realm": realm,
        "filter": filter,
    });
    if let Some(d) = description {
        o["description"] = json!(d);
    }
    if let Some(v) = version {
        o["version"] = json!(v);
    }
    if let Some(t) = filter_type {
        o["type"] = json!(t);
    }
    o["public"] = json!(public.unwrap_or(false));
    Ok(o)
}

fn validate_create_shape(
    filter_name: &str,
    realm: &str,
    filter: &str,
    filter_type: Option<&str>,
) -> Vec<String> {
    let mut errors = Vec::new();
    if filter_name.trim().is_empty() {
        errors.push("filter_name must be a non-empty string".to_owned());
    }
    if !REALMS.contains(&realm) {
        errors.push(format!("realm must be one of {REALMS:?}, got {realm:?}"));
    }
    if filter.trim().is_empty() {
        errors.push("filter must be a non-empty string".to_owned());
    }
    if let Some(t) = filter_type
        && !TYPES.contains(&t)
    {
        errors.push(format!("type must be one of {TYPES:?}, got {t:?}"));
    }
    errors
}

/// Local conformance check of a create body (`POST /item-filter`) against the
/// docs' schema. Returns EVERY violation (fail-closed list, not first-error).
pub fn validate_create_body(v: &Value) -> Vec<String> {
    let mut errors = Vec::new();
    let Some(o) = v.as_object() else {
        return vec!["body must be a JSON object".to_owned()];
    };
    let name = o.get("filter_name").and_then(Value::as_str).unwrap_or("");
    let realm = o.get("realm").and_then(Value::as_str).unwrap_or("");
    let filter = o.get("filter").and_then(Value::as_str).unwrap_or("");
    let filter_type = o.get("type").and_then(Value::as_str);
    errors.extend(validate_create_shape(name, realm, filter, filter_type));
    if o.get("filter_name").is_some_and(|x| !x.is_string()) {
        errors.push("filter_name must be a string".to_owned());
    }
    for key in ["description", "version"] {
        if let Some(x) = o.get(key)
            && !x.is_string()
        {
            errors.push(format!("{key} must be a string when present"));
        }
    }
    if let Some(t) = o.get("type")
        && !t.is_string()
    {
        errors.push("type must be a string when present".to_owned());
    }
    if let Some(p) = o.get("public")
        && !p.is_boolean()
    {
        errors.push("public must be a boolean when present".to_owned());
    }
    if o.get("filter").is_some_and(|x| !x.is_string()) {
        errors.push("filter must be a string".to_owned());
    }
    errors
}

/// Local conformance check of an update body (`POST /item-filter/<id>`).
/// Partial is allowed; `public` must be true when present (docs: "must be
/// true if present"; a public filter cannot be made private again).
pub fn validate_update_body(v: &Value) -> Vec<String> {
    let mut errors = Vec::new();
    let Some(o) = v.as_object() else {
        return vec!["body must be a JSON object".to_owned()];
    };
    if o.is_empty() {
        errors.push("update body must carry at least one property".to_owned());
    }
    for key in [
        "filter_name",
        "realm",
        "description",
        "version",
        "type",
        "filter",
    ] {
        if let Some(x) = o.get(key)
            && !x.is_string()
        {
            errors.push(format!("{key} must be a string when present"));
        }
    }
    if let Some(realm) = o.get("realm").and_then(Value::as_str)
        && !REALMS.contains(&realm)
    {
        errors.push(format!("realm must be one of {REALMS:?}, got {realm:?}"));
    }
    if let Some(t) = o.get("type").and_then(Value::as_str)
        && !TYPES.contains(&t)
    {
        errors.push(format!("type must be one of {TYPES:?}, got {t:?}"));
    }
    if let Some(p) = o.get("public") {
        match p {
            Value::Bool(true) => {}
            Value::Bool(false) => errors.push(
                "public must be true if present (a public filter cannot be made private again)"
                    .to_owned(),
            ),
            _ => errors.push("public must be a boolean when present".to_owned()),
        }
    }
    errors
}

/// Server-side validation object (`validation` on a record).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Validation {
    pub valid: bool,
    /// Game version the filter was validated against (docs: ?string).
    pub version: Option<String>,
    /// ISO8601 validation timestamp (docs: ?string; kept as text — strict
    /// ISO parsing would add a date dependency for no local behaviour).
    pub validated: Option<String>,
}

/// A parsed ItemFilter record (GET /item-filter/<id>, or a create/update
/// response). Listing shapes (no `filter`/`validation`) parse with those
/// fields None; a 202-Accepted payload (extra `error` object) is rejected so
/// callers never mistake "accepted, more processing required" for success.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FilterRecord {
    pub id: String,
    pub filter_name: String,
    pub realm: String,
    pub description: String,
    pub version: String,
    /// "Normal" or "Ruthless" (docs type enum).
    pub filter_type: String,
    pub public: Option<bool>,
    pub filter: Option<String>,
    pub validation: Option<Validation>,
}

fn string_field(
    o: &serde_json::Map<String, Value>,
    key: &str,
    errors: &mut Vec<String>,
) -> Option<String> {
    match o.get(key) {
        Some(Value::String(s)) => Some(s.clone()),
        Some(_) => {
            errors.push(format!("{key} must be a string"));
            None
        }
        None => {
            errors.push(format!("{key} is required"));
            None
        }
    }
}

/// Parse a server ItemFilter record per the docs' object schema. Fail-closed:
/// every violation is collected; realm/type enum values are enforced.
pub fn parse_record(v: &Value) -> Result<FilterRecord, String> {
    let Some(o) = v.as_object() else {
        return Err("record must be a JSON object".to_owned());
    };
    if o.contains_key("error") {
        return Err(
            "202 Accepted shape: additional processing required (error object present); not a completed record"
                .to_owned(),
        );
    }
    let mut errors = Vec::new();
    let id = string_field(o, "id", &mut errors).unwrap_or_default();
    let filter_name = string_field(o, "filter_name", &mut errors).unwrap_or_default();
    let realm = string_field(o, "realm", &mut errors).unwrap_or_default();
    let description = string_field(o, "description", &mut errors).unwrap_or_default();
    let version = string_field(o, "version", &mut errors).unwrap_or_default();
    let filter_type = string_field(o, "type", &mut errors).unwrap_or_default();
    if !realm.is_empty() && !REALMS.contains(&realm.as_str()) {
        errors.push(format!("realm must be one of {REALMS:?}, got {realm:?}"));
    }
    if !filter_type.is_empty() && !TYPES.contains(&filter_type.as_str()) {
        errors.push(format!(
            "type must be one of {TYPES:?}, got {filter_type:?}"
        ));
    }
    let mut public = None;
    if let Some(p) = o.get("public").filter(|x| !x.is_null()) {
        match p {
            Value::Bool(b) => public = Some(*b),
            _ => errors.push("public must be a boolean when present".to_owned()),
        }
    }
    let mut filter = None;
    if let Some(f) = o.get("filter").filter(|x| !x.is_null()) {
        match f {
            Value::String(s) => filter = Some(s.clone()),
            _ => errors.push("filter must be a string when present".to_owned()),
        }
    }
    let mut validation = None;
    if let Some(val) = o.get("validation").filter(|x| !x.is_null()) {
        let Some(vo) = val.as_object() else {
            errors.push("validation must be an object when present".to_owned());
            return Err(errors.join("; "));
        };
        let valid = match vo.get("valid") {
            Some(Value::Bool(b)) => *b,
            _ => {
                errors.push("validation.valid must be a boolean".to_owned());
                false
            }
        };
        let mut vversion = None;
        let mut vvalidated = None;
        for (key, slot) in [("version", &mut vversion), ("validated", &mut vvalidated)] {
            match vo.get(key).filter(|x| !x.is_null()) {
                Some(Value::String(s)) => *slot = Some(s.clone()),
                Some(_) => errors.push(format!("validation.{key} must be a string when present")),
                None => {}
            }
        }
        validation = Some(Validation {
            valid,
            version: vversion,
            validated: vvalidated,
        });
    }
    if !errors.is_empty() {
        return Err(errors.join("; "));
    }
    Ok(FilterRecord {
        id,
        filter_name,
        realm,
        description,
        version,
        filter_type,
        public,
        filter,
        validation,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    // Synthetic bodies/records (labelled): the official shapes come from the
    // GGG developer docs (Item Filter section + object ItemFilter), pinned in
    // coordination/.../docs-extracts/game-docs-text.txt.

    #[test]
    fn create_envelope_matches_the_official_body_shape() {
        let body = create_envelope(
            "Demon Magus",
            "poe2",
            "Show\n    Class \"Ring\"",
            Some("Exile Loom LF-G output"),
            Some("1.0.1"),
            None,
            None,
        )
        .unwrap();
        assert_eq!(body["filter_name"], "Demon Magus");
        assert_eq!(body["realm"], "poe2");
        assert!(body["filter"].as_str().unwrap().contains("Show"));
        assert_eq!(
            body["public"],
            json!(false),
            "docs: public defaults to false"
        );
        assert_eq!(body["description"], "Exile Loom LF-G output");
        assert_eq!(body["version"], "1.0.1");
        assert!(body.get("type").is_none(), "absent type stays absent");
        assert!(validate_create_body(&body).is_empty());
    }

    #[test]
    fn create_envelope_reports_every_violation() {
        let err = create_envelope("", "poe1", "  ", None, None, Some("Nightmare"), None)
            .err()
            .unwrap();
        assert!(err.contains("filter_name"), "{err}");
        assert!(err.contains("realm"), "{err}");
        assert!(err.contains("filter must be"), "{err}");
        assert!(err.contains("type"), "{err}");
    }

    #[test]
    fn update_body_forbids_public_false_and_empty_patches() {
        assert!(validate_update_body(&json!({"public": true})).is_empty());
        let errs = validate_update_body(&json!({"public": false}));
        assert_eq!(errs.len(), 1);
        assert!(errs[0].contains("cannot be made private"), "{errs:?}");
        assert!(!validate_update_body(&json!({})).is_empty());
        let errs = validate_update_body(&json!({"type": "Ruthless", "realm": "sony"}));
        assert!(errs.is_empty(), "{errs:?}");
    }

    #[test]
    fn record_parsing_accepts_documented_shapes_only() {
        // Full record with validation (create/update response shape).
        let full = json!({
            "id": "abc123", "filter_name": "Demon Magus", "realm": "poe2",
            "description": "d", "version": "1.0.1", "type": "Normal",
            "public": true, "filter": "Show\n",
            "validation": {"valid": true, "version": "1.0.1", "validated": "2026-12-24T00:00:00Z"}
        });
        let r = parse_record(&full).unwrap();
        assert_eq!(r.id, "abc123");
        assert_eq!(r.filter_type, "Normal");
        assert_eq!(r.public, Some(true));
        let v = r.validation.unwrap();
        assert!(v.valid);
        assert_eq!(v.validated.as_deref(), Some("2026-12-24T00:00:00Z"));
        // Listing shape: filter/validation absent -> None, everything else OK.
        let listing = json!({
            "id": "abc123", "filter_name": "Demon Magus", "realm": "poe2",
            "description": "d", "version": "1.0.1", "type": "Ruthless"
        });
        let r2 = parse_record(&listing).unwrap();
        assert!(r2.filter.is_none() && r2.validation.is_none() && r2.public.is_none());
        assert_eq!(r2.filter_type, "Ruthless");
    }

    #[test]
    fn record_parsing_fails_closed() {
        // 202 Accepted shape carries an error object -> never a record.
        let accepted =
            json!({"filter": {"id": "x"}, "error": {"code": 1, "message": "processing"}});
        let err = parse_record(&accepted).unwrap_err();
        assert!(err.contains("202 Accepted"), "{err}");
        // Wrong types / bad enums.
        for bad in [
            json!({"id": 5, "filter_name": "n", "realm": "poe2", "description": "d", "version": "v", "type": "Normal"}),
            json!({"id": "x", "filter_name": "n", "realm": "poe1", "description": "d", "version": "v", "type": "Normal"}),
            json!({"id": "x", "filter_name": "n", "realm": "poe2", "description": "d", "version": "v", "type": "Nightmare"}),
            json!({"id": "x", "filter_name": "n", "realm": "poe2", "description": "d", "version": "v", "type": "Normal", "validation": {"valid": "yes"}}),
        ] {
            assert!(parse_record(&bad).is_err(), "{bad}");
        }
        // Missing required fields are reported, not defaulted.
        let err = parse_record(&json!({"id": "x"})).unwrap_err();
        assert!(err.contains("filter_name is required"), "{err}");
    }
}
