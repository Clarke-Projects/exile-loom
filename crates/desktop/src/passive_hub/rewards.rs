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
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn exact_clan_inspector_parts_match_the_codex() {
        let release = catalog::default_release();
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
    }
}

// These are the game's original Passive Tree sprites, not inventory icons.
// The previous Codex bindings intentionally remain only for the two item
// illustrations shown beside the Clan radio choices in the inspector.
type ArtBytes = &'static [u8];
struct NativeReward {
    reward: &'static str,
    active: ArtBytes,
    inactive: ArtBytes,
    variants: &'static [ArtBytes],
}
macro_rules! sprite {
    ($name:literal) => {
        include_bytes!(concat!(
            "../../../../assets/passive-tree/bonus/",
            $name,
            ".webp"
        )) as ArtBytes
    };
}
macro_rules! icon {
    ($id:literal, $on:literal, $off:literal $(, $variant:literal)*) => {
        NativeReward {
            reward: $id,
            active: sprite!($on),
            inactive: sprite!($off),
            variants: &[$(sprite!($variant)),*],
        }
    };
}
// Same order as the independently verified ring geometry and campaign metadata.
const NATIVE: [NativeReward; campaign::HUB_SLOTS] = [
    icon!("beira", "a1wolfhead", "a1wolfheadunallocated"),
    icon!("gembloom", "a1skull", "a1skullunallocated"),
    icon!("candlemass", "a1candlemass", "a1candlemassunallocated"),
    icon!(
        "clans",
        "a2altar",
        "a2altarunallocated",
        "a2altarleft",
        "a2altarright"
    ),
    // The original quest reward table explicitly links Garukhan to A2Shrine.
    icon!("garukhan", "a2shrine", "a2shrineunallocated"),
    icon!(
        "draught",
        "a3potion",
        "a3potionunallocated",
        "a3potionred",
        "a3potiongreen",
        "a3potionblue"
    ),
    icon!("flame", "a3flamecore", "a3flamecoreunallocated"),
    icon!("gemrot", "a3skull", "a3skullunallocated"),
    // JusticeScaleActive1_ is Life (right); Active2 is Mana (left).
    icon!(
        "justice",
        "a4goddess",
        "a4goddessunallocated",
        "a4goddessright",
        "a4goddessleft"
    ),
    icon!("lesson", "a4sharkfin", "a4sharkfinunallocated"),
    icon!("navali", "a4hinekora", "a4hinekoraunallocated"),
    icon!("tawhoa", "a4tattoodex", "a4tattoodexunallocated"),
    icon!("tasalio", "a4tattooint", "a4tattoointunallocated"),
    icon!("ngamahu", "a4tattoostr", "a4tattoostrunallocated"),
    icon!("vial", "a5vial", "a5vialunallocated"),
    icon!("gemcrust", "a5skull", "a5skullunallocated"),
];

#[derive(Clone, Default)]
pub(super) struct SocketArt {
    active: Option<Texture>,
    inactive: Option<Texture>,
    variants: Vec<Option<Texture>>,
}
impl SocketArt {
    pub(super) fn texture(&self, claimed: bool, choice: u8) -> Option<&Texture> {
        if !claimed {
            self.inactive.as_ref()
        } else if choice > 0 && !self.variants.is_empty() {
            self.variants
                .get(usize::from(choice - 1))
                .and_then(Option::as_ref)
        } else {
            self.active.as_ref()
        }
    }
    pub(super) fn complete(&self) -> bool {
        self.active.is_some()
            && self.inactive.is_some()
            && self.variants.iter().all(Option::is_some)
    }
}
thread_local! {
    static NATIVE_TEXTURES: [SocketArt; campaign::HUB_SLOTS] = {
        let icons = NATIVE.map(|row| {
            let load = |bytes| super::texture(bytes, 168).ok();
            SocketArt {
                active: load(row.active),
                inactive: load(row.inactive),
                variants: row.variants.iter().map(|bytes| load(bytes)).collect(),
            }
        });
        let missing: Vec<_> = NATIVE.iter().zip(&icons)
            .filter_map(|(row, art)| (!art.complete()).then_some(row.reward))
            .collect();
        if !missing.is_empty() {
            eprintln!("Exile Loom hub: artwork unavailable or incomplete for {}; using numbered sockets where needed.", missing.join(", "));
        }
        icons
    };
}
pub(super) fn socket_textures() -> [SocketArt; campaign::HUB_SLOTS] {
    // All embedded rows are bound to the exact ruleset for this ring.
    debug_assert!((0..campaign::HUB_SLOTS).all(|slot| {
        campaign::hub_reward(slot).is_some_and(|row| row.id == NATIVE[slot].reward)
    }));
    NATIVE_TEXTURES.with(Clone::clone)
}
#[cfg(test)]
mod native_asset_tests {
    use super::*;
    #[test]
    fn embedded_native_art_covers_every_verified_slot_in_order() {
        for (i, art) in NATIVE.iter().enumerate() {
            let reward = campaign::hub_reward(i).unwrap();
            assert_eq!(art.reward, reward.id);
            assert!(art.variants.is_empty() || art.variants.len() == reward.options.len());
        }
        let eye = &NATIVE[10];
        assert_eq!(eye.reward, "navali");
        assert_ne!(eye.active, eye.inactive);
        assert_ne!(NATIVE[3].variants[0], NATIVE[3].variants[1]);
        assert_eq!(NATIVE[5].variants.len(), 3);
    }
}
