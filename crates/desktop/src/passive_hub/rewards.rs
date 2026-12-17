//! Screenshot-verified hub identities mapped to exact quest-item catalog IDs.
//! Never match translated names, nearby sockets, or a loosely related item.
use calc::campaign;
use gtk4::gdk::Texture;
use std::path::Path;

pub(super) const CLAN_SLOT: usize = 3;
pub(super) const CLANS: [(&str, &str, &str); 2] = [
    ("kabala", "Kabala Clan", "Act2/MedallionSerpentClan"),
    ("sun", "Sun Clan", "Act2/MedallionHyenaClan"),
];
pub(super) fn clan_textures(release: &Path) -> [Option<Texture>; 2] {
    CLANS.map(|(_, _, key)| crate::catalog_art::bound_texture(&catalog_binding(release, key)?))
}
fn key(reward: &str) -> Option<&'static str> {
    Some(match reward {
        "beira" => "Act1/CroneDrop",
        "gembloom" => "Act1/SpiritDraught1",
        "candlemass" => "Act1/ManorGargoyleDrop",
        "clans" => "Act2/MedallionCombined",
        // The socket shows the cluster even when choice 3 is selected.
        "draught" => "Act3/SnakeLadyPotion",
        "flame" => "Act3/SoulCoreConsumable",
        "gemrot" => "Act2/SpiritDraught2",
        "lesson" => "Act4/RakiataTotem",
        "tawhoa" => "Act4/Tattoo1_2",
        "tasalio" => "Act4/Tattoo2_2",
        "ngamahu" => "Act4/Tattoo3_2",
        "vial" => "Act5/WaterWheelVial",
        "gemcrust" => "Act3/SpiritDraught3",
        _ => return None,
    })
}
fn catalog_binding(release: &Path, key: &str) -> Option<String> {
    let id = format!("Metadata/Items/QuestItems/Gallows/{key}");
    let row = catalog::exact(release, catalog::Module::Bases, &id).ok()??;
    if row.category != "Quest Items" {
        return None;
    }
    let raw: serde_json::Value = serde_json::from_str(&row.detail).ok()?;
    let art = raw["art"].as_str()?;
    crate::catalog_art::relative_path(art)?;
    Some(art.to_owned())
}
pub(super) fn texture(release: &Path, slot: usize) -> Option<Texture> {
    let source = key(&campaign::hub_reward(slot)?.id)?;
    crate::catalog_art::bound_texture(&catalog_binding(release, source)?)
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn exact_hub_bindings_reuse_codex_quest_art() {
        let release = catalog::default_release();
        let mut keys = campaign::verified_hub_rewards()
            .iter()
            .filter_map(|r| key(&r.id))
            .collect::<Vec<_>>();
        // Independently assert the artwork binding even when testing this
        // change without the companion campaign metadata commit.
        let vial = key("vial").unwrap();
        if !keys.contains(&vial) {
            keys.push(vial);
        }
        assert_eq!(keys.len(), 13);
        for path in keys {
            assert!(catalog_binding(&release, path).is_some(), "{path}");
        }
        let bound = |id| catalog_binding(&release, key(id).unwrap()).unwrap();
        assert_eq!(
            bound("beira"),
            "assets/poe2-codex/f89fffbf6e3279468323.webp"
        );
        assert_eq!(
            bound("gembloom"),
            "assets/poe2-codex/a27fad1b827673a44493.webp"
        );
        assert_eq!(
            bound("gemcrust"),
            "assets/poe2-codex/1de83da3741c257df1b2.webp"
        );
        assert_eq!(
            bound("draught"),
            "assets/poe2-codex/2694bba0f60cbf9119c5.webp"
        );
        assert_eq!(bound("vial"), "assets/poe2-codex/88838a941f0af6250ba7.webp");
        for ((id, _, key), hash) in CLANS
            .into_iter()
            .zip(["ddb09b250071691ee8c1", "dad3c2aea3ef04b4e518"])
        {
            assert!(
                campaign::hub_reward(CLAN_SLOT)
                    .unwrap()
                    .options
                    .iter()
                    .any(|o| o.id == id)
            );
            assert_eq!(
                catalog_binding(&release, key).unwrap(),
                format!("assets/poe2-codex/{hash}.webp")
            );
        }
        assert_eq!(campaign::hub_reward(15).unwrap().id, "gemcrust");
        assert_eq!(campaign::hub_reward(4).unwrap().id, "garukhan");
        assert!(key("navali").is_none());
        assert!(key("justice").is_none());
        assert!(catalog_binding(&release, "Act3/NOT_A_QUEST").is_none());
    }
}
