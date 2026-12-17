//! Exact, individually pinned game centre art, keyed by class label or graph ascendancy ID.
pub(super) fn bytes(key: &str) -> Option<&'static [u8]> {
    Some(match key {
        "Druid" => include_bytes!("../../../../assets/passive-tree/portraits/portrait-druid.webp"),
        "Druid1" => {
            include_bytes!("../../../../assets/passive-tree/portraits/ascendancy-oracle.webp")
        }
        "Druid2" => {
            include_bytes!("../../../../assets/passive-tree/portraits/ascendancy-shaman.webp")
        }
        "Duelist" => {
            include_bytes!("../../../../assets/passive-tree/portraits/portrait-duelist.webp")
        }
        "Duelist1" => include_bytes!(
            "../../../../assets/passive-tree/portraits/ascendancy-master-at-arms.webp"
        ),
        "Duelist2" => {
            include_bytes!("../../../../assets/passive-tree/portraits/ascendancy-knight.webp")
        }
        "Huntress" => {
            include_bytes!("../../../../assets/passive-tree/portraits/portrait-huntress.webp")
        }
        "Huntress1" => {
            include_bytes!("../../../../assets/passive-tree/portraits/ascendancy-amazon.webp")
        }
        "Huntress2" => include_bytes!(
            "../../../../assets/passive-tree/portraits/ascendancy-spirit-walker.webp"
        ),
        "Huntress3" => {
            include_bytes!("../../../../assets/passive-tree/portraits/ascendancy-ritualist.webp")
        }
        "Mercenary" => {
            include_bytes!("../../../../assets/passive-tree/portraits/portrait-mercenary.webp")
        }
        "Mercenary1" => {
            include_bytes!("../../../../assets/passive-tree/portraits/ascendancy-tactician.webp")
        }
        "Mercenary2" => {
            include_bytes!("../../../../assets/passive-tree/portraits/ascendancy-witchhunter.webp")
        }
        "Mercenary3" => include_bytes!(
            "../../../../assets/passive-tree/portraits/ascendancy-gemling-legionnaire.webp"
        ),
        "Monk" => include_bytes!("../../../../assets/passive-tree/portraits/portrait-monk.webp"),
        "Monk1" => include_bytes!(
            "../../../../assets/passive-tree/portraits/ascendancy-martial-artist.webp"
        ),
        "Monk2" => {
            include_bytes!("../../../../assets/passive-tree/portraits/ascendancy-invoker.webp")
        }
        "Monk3" => include_bytes!(
            "../../../../assets/passive-tree/portraits/ascendancy-acolyte-of-chayula.webp"
        ),
        "Ranger" => {
            include_bytes!("../../../../assets/passive-tree/portraits/portrait-ranger.webp")
        }
        "Ranger1" => {
            include_bytes!("../../../../assets/passive-tree/portraits/ascendancy-deadeye.webp")
        }
        "Ranger3" => {
            include_bytes!("../../../../assets/passive-tree/portraits/ascendancy-pathfinder.webp")
        }
        "Shadow" => {
            include_bytes!("../../../../assets/passive-tree/portraits/portrait-shadow.webp")
        }
        "Shadow1" => {
            include_bytes!("../../../../assets/passive-tree/portraits/ascendancy-assassin.webp")
        }
        "Shadow2" => {
            include_bytes!("../../../../assets/passive-tree/portraits/ascendancy-infiltrator.webp")
        }
        "Sorceress" => {
            include_bytes!("../../../../assets/passive-tree/portraits/portrait-sorceress.webp")
        }
        "Sorceress1" => {
            include_bytes!("../../../../assets/passive-tree/portraits/ascendancy-stormweaver.webp")
        }
        "Sorceress2" => {
            include_bytes!("../../../../assets/passive-tree/portraits/ascendancy-chronomancer.webp")
        }
        "Sorceress3" => include_bytes!(
            "../../../../assets/passive-tree/portraits/ascendancy-disciple-of-varashta.webp"
        ),
        "Warrior" => {
            include_bytes!("../../../../assets/passive-tree/portraits/portrait-warrior.webp")
        }
        "Warrior1" => {
            include_bytes!("../../../../assets/passive-tree/portraits/ascendancy-titan.webp")
        }
        "Warrior2" => {
            include_bytes!("../../../../assets/passive-tree/portraits/ascendancy-warbringer.webp")
        }
        "Warrior3" => include_bytes!(
            "../../../../assets/passive-tree/portraits/ascendancy-smith-of-kitava.webp"
        ),
        "Witch" => include_bytes!("../../../../assets/passive-tree/portraits/portrait-witch.webp"),
        "Witch1" => include_bytes!("../../../../assets/passive-tree/hub-infernalist.webp"),
        "Witch2" => {
            include_bytes!("../../../../assets/passive-tree/portraits/ascendancy-blood-mage.webp")
        }
        "Witch3" => {
            include_bytes!("../../../../assets/passive-tree/portraits/ascendancy-lich.webp")
        }
        "Witch3b" => {
            include_bytes!("../../../../assets/passive-tree/portraits/ascendancy-abyssal-lich.webp")
        }
        _ => return None,
    })
}
