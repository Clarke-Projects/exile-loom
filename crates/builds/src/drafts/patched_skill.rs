//! Reviewed skill details stored in the verified active catalog. They describe
//! exact interactions and quality ranges, never a selected quality or DPS.
use serde_json::Value;

pub(super) const SPELL_CASCADE: &str = "Metadata/Items/Gem/SupportGemSpellCascade";
const CASCADE: [(&str, &str); 2] = [
    (
        "Metadata/Items/Gem/SkillGemLivingBombPlayer",
        "LivingBombPlayer",
    ),
    (
        "Metadata/Items/Gem/SkillGemAbyssalLivingBomb",
        "AbyssalLivingBomb",
    ),
];
const BRAND: (&str, &str) = (
    "Metadata/Items/Gem/SkillGemAscendancySummonFireDjinn",
    "CommandFireDjinnLivingBombPlayer",
);
const QUALITY: [(&str, &str); 3] = [
    (
        "Metadata/Items/Gem/SkillGemExplosiveShot",
        "ExplosiveShotPlayer",
    ),
    ("Metadata/Items/Gems/SkillGemWarmth", "WarmthPlayer"),
    (
        "Metadata/Items/Gems/SkillGemPerfectDraw",
        "PerfectDrawPlayer",
    ),
];

fn effect_exists(detail: &Value, id: &str) -> bool {
    detail["effects"]
        .as_array()
        .into_iter()
        .flatten()
        .filter(|effect| effect["id"].as_str() == Some(id))
        .count()
        == 1
}

pub(super) fn spell_cascade(id: &str, detail: &Value) -> bool {
    CASCADE.iter().any(|&(skill, effect)| {
        id == skill
            && detail["patchSkill"]["spellCascadeEffect"].as_str() == Some(effect)
            && effect_exists(detail, effect)
    })
}

pub fn quality<'a>(id: &str, detail: &'a Value) -> Option<&'a str> {
    let patch = &detail["patchSkill"]["quality"];
    let (_, effect) = QUALITY.iter().copied().find(|&(key, _)| id == key)?;
    let checked = |field: &str| {
        patch[field]
            .as_str()
            .filter(|v| !v.is_empty() && v.len() <= 240 && !v.chars().any(char::is_control))
    };
    (patch["effect"].as_str() == Some(effect)
        && checked("before").is_some()
        && checked("before") != checked("after")
        && effect_exists(detail, effect))
    .then(|| checked("after"))
    .flatten()
}

pub fn lines(id: &str, detail: &Value) -> Vec<String> {
    let mut lines = Vec::new();
    if let Some(after) = quality(id, detail) {
        lines.push(format!(
            "Quality bonus (official 1.0.0c range): {after}. No quality value is assumed or calculated."
        ));
    }
    if spell_cascade(id, detail) {
        lines.push("Spell Cascade support verified in the official 1.0.0c notes.".into());
    }
    if id == BRAND.0
        && detail["patchSkill"]["spellCascadeCommandEffect"].as_str() == Some(BRAND.1)
        && effect_exists(detail, BRAND.1)
    {
        lines.push("Spell Cascade: Ruzhan’s Brand command only (official 1.0.0c). This does not make the summon skill itself eligible.".into());
    }
    lines
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn exact_quality_effect_and_scoped_cascade_provenance() {
        let q = QUALITY[0];
        let mut detail = json!({
            "effects":[{"id":q.1},{"id":"ExplosiveShotAmmoPlayer"}],
            "patchSkill":{"quality":{"effect":q.1,"before":"0–30% more Ignite Magnitude","after":"0–20% more Reload Speed"}}
        });
        assert_eq!(quality(q.0, &detail), Some("0–20% more Reload Speed"));
        assert_eq!(quality(QUALITY[1].0, &detail), None);
        let info = lines(q.0, &detail).join("\n");
        assert!(info.contains("0–20% more Reload Speed"));
        assert!(!info.contains("Ignite"));
        detail["patchSkill"]["quality"]["effect"] = json!("ExplosiveShotAmmoPlayer");
        assert!(lines(q.0, &detail).is_empty());

        for (skill, effect) in CASCADE {
            let value = json!({
                "effects":[{"id":effect}],"patchSkill":{"spellCascadeEffect":effect}
            });
            assert!(spell_cascade(skill, &value));
            assert!(!spell_cascade(BRAND.0, &value));
            assert!(!spell_cascade(skill, &json!({"effects":[{"id":effect}]})));
        }
        let brand = json!({
            "effects":[{"id":BRAND.1}],
            "patchSkill":{"spellCascadeCommandEffect":BRAND.1,"spellCascadeEffect":BRAND.1}
        });
        assert!(!spell_cascade(BRAND.0, &brand));
        assert!(lines(BRAND.0, &brand).join("\n").contains("command only"));
    }
}
