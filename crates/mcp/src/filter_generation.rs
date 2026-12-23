//! Read-only native filter generation. No managed copy or filesystem writes.
use filters::controls::AlertSound;
use filters::generator::{
    Category, GeneratorConfig, Policy, ProgressionStage, Rgb, SoundTier, Strictness, TierAlert,
    TierStyle,
};
use serde_json::{Map, Value, json};
use std::path::Path;

fn object<'a>(v: &'a Value, fields: &[&str]) -> Result<&'a Map<String, Value>, String> {
    v.as_object()
        .filter(|m| crate::only(m, fields))
        .ok_or_else(|| "Unknown field or invalid filter generator object".into())
}
fn number(v: &Value, min: u64, max: u64) -> Result<u64, String> {
    v.as_u64()
        .filter(|n| (min..=max).contains(n))
        .ok_or_else(|| "Invalid filter generator integer".into())
}
fn rgb(v: &Value) -> Result<Rgb, String> {
    let s = v
        .as_str()
        .and_then(|s| s.strip_prefix('#'))
        .filter(|s| s.len() == 6 && s.bytes().all(|b| b.is_ascii_hexdigit()))
        .ok_or("Use #RRGGBB colors")?;
    let byte = |i| u8::from_str_radix(&s[i..i + 2], 16).map_err(|_| "Invalid RGB color".to_owned());
    Ok(Rgb {
        r: byte(0)?,
        g: byte(2)?,
        b: byte(4)?,
    })
}
fn text(v: &Value) -> Result<String, String> {
    v.as_str()
        .filter(|x| x.len() <= 128 && !x.chars().any(char::is_control))
        .map(str::to_owned)
        .ok_or_else(|| "Invalid filter generator string".into())
}
fn change_style(style: &mut TierStyle, value: &Value) -> Result<(), String> {
    for (field, v) in object(
        value,
        &[
            "text",
            "border",
            "background",
            "font_size",
            "minimap",
            "effect",
        ],
    )? {
        match field.as_str() {
            "text" => style.text = rgb(v)?,
            "border" => style.border = rgb(v)?,
            "background" => style.background = rgb(v)?,
            "font_size" => style.font_size = number(v, 18, 45)? as u32,
            "minimap" => style.minimap = text(v)?,
            "effect" => style.effect = text(v)?,
            _ => unreachable!("checked fields"),
        }
    }
    Ok(())
}
fn config(v: &Value) -> Result<GeneratorConfig, String> {
    let m = object(
        v,
        &[
            "name",
            "strictness",
            "progression",
            "categories",
            "styles",
            "audio",
        ],
    )?;
    let mut c = GeneratorConfig::new(text(m.get("name").ok_or("Filter name required")?)?);
    if let Some(v) = m.get("strictness") {
        c.strictness = Strictness::ALL
            .into_iter()
            .find(|x| v.as_str() == Some(x.label()))
            .ok_or("Unknown strictness")?;
    }
    if let Some(v) = m.get("progression") {
        c.progression = ProgressionStage::ALL
            .into_iter()
            .find(|x| v.as_str() == Some(x.label()))
            .ok_or("Unknown progression")?;
    }
    if let Some(v) = m.get("categories") {
        for (key, value) in v.as_object().ok_or("Invalid categories")? {
            let category = Category::ALL
                .into_iter()
                .find(|x| x.label() == key)
                .ok_or("Unknown category")?;
            let opts = object(value, &["policy", "hide_below", "protect"])?;
            if let Some(v) = opts.get("policy") {
                c.policy_overrides.insert(
                    category,
                    match v.as_str() {
                        Some("Show") => Policy::Show,
                        Some("Highlight") => Policy::Highlight,
                        _ => return Err("Unknown category policy".into()),
                    },
                );
            }
            if let Some(v) = opts.get("hide_below") {
                c.junk_threshold_overrides
                    .insert(category, number(v, 1, 100)? as u32);
            }
            if let Some(v) = opts.get("protect")
                && v.as_bool().ok_or("Invalid protection flag")?
            {
                c.protection.extra_protected.insert(category);
            }
        }
    }
    if let Some(v) = m.get("styles") {
        for (key, value) in object(
            v,
            &[
                "protected",
                "unique",
                "highlight",
                "build_target",
                "identified_target",
            ],
        )? {
            change_style(
                match key.as_str() {
                    "protected" => &mut c.theme.protected,
                    "unique" => &mut c.theme.unique,
                    "highlight" => &mut c.theme.highlight,
                    "build_target" => &mut c.theme.build_target,
                    "identified_target" => &mut c.theme.identified_target,
                    _ => unreachable!("checked fields"),
                },
                value,
            )?;
        }
    }
    if let Some(v) = m.get("audio") {
        for (key, value) in object(
            v,
            &[
                "protected_alert",
                "unique_alert",
                "highlight_alert",
                "build_target_alert",
                "identified_target_alert",
                "volume",
                "silence_junk",
                "tier_modes",
            ],
        )? {
            match key.as_str() {
                "protected_alert" => {
                    c.audio.protected_alert = number(
                        value,
                        u64::from(AlertSound::MIN_ID),
                        u64::from(AlertSound::MAX_ID),
                    )? as u8
                }
                "unique_alert" => {
                    c.audio.unique_alert = number(
                        value,
                        u64::from(AlertSound::MIN_ID),
                        u64::from(AlertSound::MAX_ID),
                    )? as u8
                }
                "highlight_alert" => {
                    c.audio.highlight_alert = number(
                        value,
                        u64::from(AlertSound::MIN_ID),
                        u64::from(AlertSound::MAX_ID),
                    )? as u8
                }
                "build_target_alert" => {
                    c.audio.build_target_alert = number(
                        value,
                        u64::from(AlertSound::MIN_ID),
                        u64::from(AlertSound::MAX_ID),
                    )? as u8
                }
                "identified_target_alert" => {
                    c.audio.identified_target_alert = number(
                        value,
                        u64::from(AlertSound::MIN_ID),
                        u64::from(AlertSound::MAX_ID),
                    )? as u8
                }
                "volume" => {
                    c.audio.volume = number(value, 0, u64::from(AlertSound::MAX_VOLUME))? as u16
                }
                "silence_junk" => {
                    c.audio.silence_junk = value.as_bool().ok_or("Invalid silence_junk flag")?
                }
                "tier_modes" => {
                    for (tier, mode) in object(value, &SoundTier::ALL.map(SoundTier::key))? {
                        let tier = SoundTier::ALL
                            .into_iter()
                            .find(|t| t.key() == tier)
                            .ok_or("Unknown sound tier")?;
                        let fields = object(mode, &["mode", "filenames"])?;
                        let label = fields
                            .get("mode")
                            .and_then(Value::as_str)
                            .ok_or("Sound mode selection is required")?;
                        let names = fields
                            .get("filenames")
                            .map(|v| v.as_str().ok_or("Sound filenames must be text"))
                            .transpose()?;
                        c.audio.tier_modes.insert(
                            tier,
                            TierAlert::from_label(label, names).map_err(|e| e.to_string())?,
                        );
                    }
                }
                _ => unreachable!("checked fields"),
            }
        }
    }
    Ok(c)
}
pub fn schema() -> Value {
    let rgb = json!({"type":"string","pattern":"^#[0-9A-Fa-f]{6}$"});
    let style = json!({"type":"object","additionalProperties":false,"properties":{"text":rgb,"border":rgb,"background":rgb,"font_size":{"type":"integer","minimum":18,"maximum":45},"minimap":{"type":"string","description":"Verified size color shape, e.g. 1 Cyan Triangle"},"effect":{"type":"string","description":"Verified beam color"}}});
    let alert = json!({"type":"integer","minimum":AlertSound::MIN_ID,"maximum":AlertSound::MAX_ID});
    let mode = json!({"type":"object","additionalProperties":false,"required":["mode"],"properties":{"mode":{"enum":TierAlert::LABELS},"filenames":{"type":"string","maxLength":512,"description":"Required/optional custom only: relative filenames separated by semicolons"}}});
    let sound_tiers = SoundTier::ALL
        .into_iter()
        .map(|tier| (tier.key().to_owned(), mode.clone()))
        .collect::<Map<_, _>>();
    let category = json!({"type":"object","additionalProperties":false,"properties":{"policy":{"enum":["Show","Highlight"]},"hide_below":{"type":"integer","minimum":1,"maximum":100},"protect":{"type":"boolean"}}});
    let categories = Category::ALL
        .into_iter()
        .map(|x| (x.label().to_owned(), category.clone()))
        .collect::<Map<_, _>>();
    json!({"profile":{"type":"object","additionalProperties":false,"required":["name"],"properties":{"name":{"type":"string","minLength":1,"maxLength":128},"strictness":{"enum":Strictness::ALL.map(Strictness::label)},"progression":{"enum":ProgressionStage::ALL.map(ProgressionStage::label)},"categories":{"type":"object","additionalProperties":false,"properties":categories},"styles":{"type":"object","additionalProperties":false,"properties":{"protected":style,"unique":style,"highlight":style,"build_target":style,"identified_target":style}},"audio":{"type":"object","additionalProperties":false,"properties":{"protected_alert":alert,"unique_alert":alert,"highlight_alert":alert,"build_target_alert":alert,"identified_target_alert":alert,"volume":{"type":"integer","minimum":0,"maximum":AlertSound::MAX_VOLUME},"silence_junk":{"type":"boolean"},"tier_modes":{"type":"object","additionalProperties":false,"properties":sound_tiers}}}}},"planned_build":{"type":"object","additionalProperties":false,"required":["build_id","weapon_set","expected"],"properties":{"build_id":{"type":"integer","minimum":0},"weapon_set":{"enum":["I","II","Both"]},"expected":{"type":"object"}}}})
}
pub fn preview(
    store: &builds::Store,
    release: &Path,
    args: &Map<String, Value>,
) -> Result<Value, String> {
    if !crate::only(args, &["profile", "planned_build"]) {
        return Err("Unknown filter preview field".into());
    }
    let config = config(args.get("profile").ok_or("Filter profile required")?)?;
    catalog::verify(release).map_err(|e| e.to_string())?;
    let (model, pin, scope) = if let Some(v) = args.get("planned_build") {
        let m = object(v, &["build_id", "weapon_set", "expected"])?;
        let id = m
            .get("build_id")
            .and_then(Value::as_i64)
            .filter(|n| *n >= 0)
            .ok_or("Explicit saved build ID required")?;
        let set = app_core::filter_generator::PlannedScope::ALL
            .into_iter()
            .find(|s| m.get("weapon_set").and_then(Value::as_str) == Some(s.label()))
            .ok_or("Explicit weapon set I, II or Both required")?;
        let actual = store.actual_read(id, release).map_err(|e| e.to_string())?;
        if m.get("expected") != Some(&actual.pin) {
            return Ok(
                json!({"status":"stale","reason":"Re-read get_build_state metadata for the exact saved pins."}),
            );
        }
        let mut sets = actual.planned;
        if actual.build.is_reference() {
            sets[1] = Value::Null;
        }
        let model = app_core::filter_generator::planned_scope_model_with_proof(
            &sets,
            set,
            actual.build.snapshot && !actual.build.is_reference(),
            !actual.build.is_reference(),
        )
        .map_err(|e| e.to_string())?;
        (
            Some(model),
            actual.pin,
            json!({"build_id":id,"source":"planned","weapon_set":set.label()}),
        )
    } else {
        (None, Value::Null, Value::Null)
    };
    let (text, coverage) =
        app_core::filter_generator::generate_preview(release, config, model.as_ref(), 20_000)?;
    let catalog_release = release
        .file_name()
        .and_then(|s| s.to_str())
        .ok_or("Missing verified catalog identity")?;
    let result = json!({"status":"preview","catalog_release":catalog_release,"scope":scope,"expected":pin,"text":text,"coverage":coverage,"writes":false,"game_reload_verified":false});
    if result.to_string().len() > 28_000 {
        return Err("Generated preview exceeds bounded response size".into());
    }
    Ok(result)
}
