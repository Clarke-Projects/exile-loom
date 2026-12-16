//! A reviewed native plan revision, separate from the archived HTML fixture.
//! Existing copied snapshots remain unchanged and verifiable.
use serde_json::Value;
use std::sync::LazyLock;
const HOUND_ID: &str = "Metadata/Items/Gem/SkillGemAscendancySummonInfernalHound";
static ADDON: LazyLock<Value> = LazyLock::new(|| {
    serde_json::from_str(include_str!("../../../assets/preview/planned-hound.json"))
        .expect("pinned Hound plan")
});
pub(super) fn contains(model: &Value) -> bool {
    model["gems"]
        .as_array()
        .is_some_and(|g| g.iter().any(|g| g["id"] == HOUND_ID))
}
pub(super) fn add(model: &mut Value) -> crate::Result<()> {
    let a = &*ADDON;
    if a["schema"] != 1
        || model["catalog"] != a["catalog"]
        || model["tree_revision"] != a["tree_revision"]
        || model["level"] != a["character_level"]
        || a["skill"]["id"] != HOUND_ID
        || model["character_class"] != "Witch"
        || model["ascendancy"] != "Infernalist"
        || !model["tree"].as_array().is_some_and(|tree| {
            tree.iter().any(|n| {
                n["id"] == a["grant_node"]
                    && n["allocation"] == "asc"
                    && n["stats"].as_array().is_some_and(|s| {
                        s.iter().any(|s| s == "Grants Skill: Summon Infernal Hound")
                    })
            })
        })
    {
        return Err(
            "The pinned Infernal Hound group requires the reviewed level and allocated grant."
                .into(),
        );
    }
    let skills = model["gems"]
        .as_array_mut()
        .ok_or("Missing planned skill groups.")?;
    if let Some(already) = skills.iter().find(|g| g["id"] == HOUND_ID) {
        if already != &a["skill"] {
            return Err("Unreviewed Infernal Hound links.".into());
        }
    } else {
        skills.push(a["skill"].clone());
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn original_copies_and_archive_keep_exact_hound_and_older_plans_still_verify() {
        let baseline = calc::planned();
        assert!(!contains(&baseline));
        crate::rolls::validate(&baseline).unwrap();
        let original = crate::Build::original().model(baseline.clone());
        let hound = original["gems"]
            .as_array()
            .unwrap()
            .iter()
            .find(|g| g["id"] == HOUND_ID)
            .unwrap();
        assert_eq!(hound["lv"], 20);
        assert_eq!(
            hound["links"]
                .as_array()
                .unwrap()
                .iter()
                .map(|l| l["name"].as_str().unwrap())
                .collect::<Vec<_>>(),
            ["Meat Shield II", "Last Gasp", "Elemental Army"]
        );
        crate::rolls::verify_model(&original).unwrap();
        let mut tampered = original;
        let hound = tampered["gems"]
            .as_array_mut()
            .unwrap()
            .iter_mut()
            .find(|g| g["id"] == HOUND_ID)
            .unwrap();
        hound["links"][0]["id"] = Value::from("invalid-support");
        assert!(crate::rolls::verify_model(&tampered).is_err());
        let store = crate::Store::memory().unwrap();
        let child = store
            .create("Hound copy", "Witch", "Infernalist", true)
            .unwrap();
        assert!(contains(&child.model(baseline)));
        let backup = store.export_backup(0).unwrap();
        let doc: Value = serde_json::from_slice(&backup).unwrap();
        assert!(doc.to_string().contains(HOUND_ID));
    }
}
