//! Exact versioned game artwork checkout from PoE2DB's public item pages.
use super::{Error, Node, fetch_fixed, norm, read_html};
use sha2::{Digest, Sha256};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum SanguarArt {
    Resin,
    Thread,
    Oil,
}

pub const MAX_WEBP: usize = 64 * 1024;
impl SanguarArt {
    pub const ALL: [Self; 3] = [Self::Resin, Self::Thread, Self::Oil];

    pub fn from_id(id: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|art| art.id() == id)
    }
    pub const fn id(self) -> &'static str {
        match self {
            Self::Resin => "Metadata/Items/Currency/ConquerorsReforgeWeaponModTier",
            Self::Thread => "Metadata/Items/Currency/ConquerorsReforgeArmourModTier",
            Self::Oil => "Metadata/Items/Currency/ConquerorsReforgeJewelleryModTier",
        }
    }
    pub const fn name(self) -> &'static str {
        match self {
            Self::Resin => "Sanguar Resin",
            Self::Thread => "Sanguar Thread",
            Self::Oil => "Sanguar Oil",
        }
    }
    pub const fn page(self) -> &'static str {
        match self {
            Self::Resin => "https://poe2db.tw/us/Sanguar_Resin",
            Self::Thread => "https://poe2db.tw/us/Sanguar_Thread",
            Self::Oil => "https://poe2db.tw/us/Sanguar_Oil",
        }
    }
    fn icon(self) -> &'static str {
        match self {
            Self::Resin => "Art/2DItems/Currency/ConquerorsofWraeclast/SanguarResin",
            Self::Thread => "Art/2DItems/Currency/ConquerorsofWraeclast/SanguarThread",
            Self::Oil => "Art/2DItems/Currency/ConquerorsofWraeclast/SanguarOil",
        }
    }
    pub fn source_dds_path(self) -> String {
        format!("{}.dds", self.icon())
    }
    fn cdn(self) -> String {
        format!("https://cdn.poe2db.tw/image/{}.webp", self.icon())
    }
    pub const fn sha256(self) -> &'static str {
        match self {
            Self::Resin => "03e923901a886b6eb157cd43a5dd756bb7f8a64446f485d08d6d256513b84640",
            Self::Thread => "f44c461225766a993a31726e6fcc42d821a2e517a01d8b7d9ca88add2b48bf20",
            Self::Oil => "8464c4933bef0b8a30582f6f73bf118d4c714f7d79730433c953ff6dd3119a72",
        }
    }
    pub fn verify_image(self, bytes: &[u8]) -> bool {
        bytes.len() <= MAX_WEBP
            && bytes.starts_with(b"RIFF")
            && bytes.get(8..12) == Some(b"WEBP")
            && format!("{:x}", Sha256::digest(bytes)) == self.sha256()
    }

    /// The page contains both a human preview and stable Type/Class/Icon
    /// fields. Require agreement inside the same record; page-level art or
    /// same-name quest variants are not source evidence for this exact ID.
    fn verify_page(self, bytes: &[u8]) -> Result<(), Error> {
        let doc = read_html(bytes)?;
        let mut matches = 0;
        for container in doc.find(|n| n.children.len() >= 2) {
            for pair in container.children.windows(2) {
                let (preview, metadata) = (&pair[0], &pair[1]);
                if !preview.class("py-2") || !metadata.class("row-cols-lg-3") {
                    continue;
                }
                let cards = metadata.find(|n| n.class("card") && n.class("name-value"));
                let field = |key| -> Option<String> {
                    let mut matches = cards.iter().filter(|n| {
                        n.child(|c| c.class("name"))
                            .is_some_and(|c| norm(&c.text) == key)
                    });
                    let value = matches.next()?.child(|n| n.class("value"))?;
                    matches.next().is_none().then(|| norm(&value.text))
                };
                if field("Type").as_deref() != Some(self.id()) {
                    continue;
                }
                let [img]: &[&Node] = &preview.find(|n| n.class("itemboximage")) else {
                    return Err(Error::TopicMismatch);
                };
                let [name]: &[&Node] =
                    &preview.find(|n| n.class("itemName") && n.class("typeLine"))
                else {
                    return Err(Error::TopicMismatch);
                };
                let [painting]: &[&Node] = &img.find(|n| n.name == "img") else {
                    return Err(Error::TopicMismatch);
                };
                if norm(&name.text) != self.name()
                    || field("BaseType").as_deref() != Some(self.name())
                    || field("Class").as_deref() != Some("Stackable Currency")
                    || field("Icon").as_deref() != Some(self.icon())
                    || painting.attr("src") != Some(self.cdn().as_str())
                {
                    return Err(Error::TopicMismatch);
                }
                matches += 1;
            }
        }
        if matches != 1 {
            return Err(Error::TopicMismatch);
        }
        Ok(())
    }

    /// Read-only public requests to a fixed item URL and a fixed CDN asset.
    /// No HTML-derived or caller-provided URL is sent to the network.
    pub fn download(self) -> Result<Vec<u8>, String> {
        let html = fetch_fixed(self.page(), "text/html")
            .map_err(|e| format!("Poe2DB item page unavailable: {e}"))?;
        self.verify_page(&html)
            .map_err(|_| "Poe2DB did not confirm the exact item ID, name, class and artwork on the same record.".to_owned())?;
        let image = fetch_fixed(&self.cdn(), "image/webp")
            .map_err(|e| format!("Poe2DB artwork unavailable: {e}"))?;
        if !self.verify_image(&image) {
            return Err("Poe2DB returned artwork bytes different from the verified patch artwork. Nothing was cached.".into());
        }
        Ok(image)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn row(key: &str, value: &str) -> String {
        format!(
            r#"<div class="col"><div class="card name-value"><div class="name">{key}</div><div class="value">{value}</div></div></div>"#
        )
    }
    fn item(art: SanguarArt, id: &str, name: &str, cdn: &str) -> String {
        format!(
            r#"<div class="py-2"><div class="itemName typeLine">{name}</div><div class="itemboximage"><img src="{cdn}" /></div></div><div class="row row-cols-lg-3">{}{}{}{}</div>"#,
            row("BaseType", name),
            row("Class", "Stackable Currency"),
            row("Type", id),
            row("Icon", art.icon())
        )
    }
    #[test]
    fn exact_record_not_neighbouring_quest_tab_or_external_image() {
        let art = SanguarArt::Resin;
        let correct = item(art, art.id(), art.name(), &art.cdn());
        let quest = item(
            art,
            "Metadata/Items/Currency/ConquerorsReforgeWeaponLowQuest",
            art.name(),
            &art.cdn(),
        );
        art.verify_page(format!("<main>{quest}{correct}</main>").as_bytes())
            .unwrap();
        assert!(art.verify_page(quest.as_bytes()).is_err());
        let wrong_picture = item(
            art,
            art.id(),
            art.name(),
            "https://example.invalid/art.webp",
        );
        assert!(
            art.verify_page(format!("<main>{quest}{wrong_picture}</main>").as_bytes())
                .is_err()
        );
        let duplicates = format!("<main>{correct}{correct}</main>");
        assert!(art.verify_page(duplicates.as_bytes()).is_err());
        assert_eq!(SanguarArt::from_id("Sanguar Resin"), None);
        assert_eq!(SanguarArt::from_id(art.id()), Some(art));
        assert!(!art.verify_image(b"RIFF0000WEBPfake"));
    }
    #[test]
    #[ignore = "explicit anonymous HTTPS to Poe2DB and its CDN"]
    fn exact_poe2db_art_live() {
        for art in SanguarArt::ALL {
            let bytes = art
                .download()
                .unwrap_or_else(|e| panic!("{}: {e}", art.name()));
            assert!(art.verify_image(&bytes));
            eprintln!("{} · {} · {} bytes", art.name(), art.sha256(), bytes.len());
        }
    }
}
