//! Screenshot-verified hub identities mapped to exact quest-item catalog IDs.
//! Never match translated names, nearby sockets, or a loosely related item.
use calc::campaign;
use gtk4::gdk::Texture;
use std::path::Path;

#[derive(Clone, Default)]
pub(super) struct Icons {
    default: Option<Texture>,
    options: Vec<Option<Texture>>,
}
type Bindings = (
    Option<&'static str>,
    &'static [(&'static str, &'static str)],
);

fn keys(reward: &str) -> Bindings {
    match reward {
        "beira" => (Some("Act1/CroneDrop"), &[]),
        "gembloom" => (Some("Act1/SpiritDraught1"), &[]),
        "candlemass" => (Some("Act1/ManorGargoyleDrop"), &[]),
        "clans" => (
            Some("Act2/MedallionCombined"),
            &[
                ("kabala", "Act2/MedallionSerpentClan"),
                ("sun", "Act2/MedallionHyenaClan"),
            ],
        ),
        "draught" => (
            Some("Act3/SnakeLadyPotion"),
            &[
                ("stone", "Act3/SnakeLadyPotionConsumable"),
                ("veil", "Act3/SnakeLadyPotionConsumable2"),
                ("clarity", "Act3/SnakeLadyPotionConsumable3"),
            ],
        ),
        "flame" => (Some("Act3/SoulCoreConsumable"), &[]),
        "gemrot" => (Some("Act2/SpiritDraught2"), &[]),
        "lesson" => (
            Some("Act4/RakiataTotem"),
            &[("kaom", "Act4/KaomTotem"), ("rakiata", "Act4/RakiataTotem")],
        ),
        "tawhoa" => (Some("Act4/Tattoo1"), &[]),
        "tasalio" => (Some("Act4/Tattoo2"), &[]),
        "ngamahu" => (Some("Act4/Tattoo3"), &[]),
        "gemcrust" => (Some("Act3/SpiritDraught3"), &[]),
        _ => (None, &[]),
    }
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
impl Icons {
    pub(super) fn load(release: &Path, slot: usize) -> Self {
        let Some(reward) = campaign::hub_reward(slot) else {
            return Self::default();
        };
        let (default, options) = keys(&reward.id);
        let load = |id| crate::catalog_art::bound_texture(&catalog_binding(release, id)?);
        Self {
            default: default.and_then(load),
            options: reward
                .options
                .iter()
                .map(|o| {
                    options
                        .iter()
                        .find(|(id, _)| *id == o.id)
                        .and_then(|(_, key)| load(key))
                })
                .collect(),
        }
    }
    pub(super) fn choose(&self, choice: u8) -> Option<&Texture> {
        choice
            .checked_sub(1)
            .and_then(|i| self.options.get(usize::from(i)))
            .and_then(Option::as_ref)
            .or(self.default.as_ref())
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn exact_hub_bindings_reuse_codex_quest_art() {
        let release = catalog::default_release();
        for r in campaign::verified_hub_rewards() {
            let (default, options) = keys(&r.id);
            for path in default
                .into_iter()
                .chain(options.iter().map(|(_, key)| *key))
            {
                assert!(catalog_binding(&release, path).is_some(), "{path}");
            }
            for (choice, _) in options {
                assert!(r.options.iter().any(|o| o.id == *choice));
            }
        }
        let bound = |id| catalog_binding(&release, keys(id).0.unwrap()).unwrap();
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
        assert_eq!(campaign::hub_reward(15).unwrap().id, "gemcrust");
        assert!(campaign::hub_reward(4).is_none());
        assert!(catalog_binding(&release, "Act3/NOT_A_QUEST").is_none());
    }
}
