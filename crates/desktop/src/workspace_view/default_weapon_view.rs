//! Shared draft-native skill card for a verified equipment-granted action.
use super::{Catalog, Workspace, note};
use app_core::default_weapon;
use calc::skill_system::ActiveWeaponSet;
use catalog::Module;
use gtk::prelude::*;
use gtk4 as gtk;
use std::path::Path;

pub(super) fn card_for(draft: &Workspace, root: &Path) -> Option<gtk::Box> {
    let report = default_weapon::project(draft, root)?;
    let catalog = Catalog::new(root);
    let skill_name = catalog.gem_label(report.action.gem, false)?;
    let weapon = catalog.entry(Module::Bases, &report.weapon_id)?;
    let body = crate::skill_browser::card("skill-browser-calc");
    body.set_widget_name("default-weapon-action");
    body.append(&crate::skill_browser::title("Equipment-granted attack"));
    let scope = match report.set {
        ActiveWeaponSet::I => "I",
        ActiveWeaponSet::II => "II",
    };
    let heading = note(&format!(
        "{skill_name} · Rank {} · Weapon Set {scope} · {}",
        report.action.rank, weapon.name
    ));
    heading.set_widget_name("default-weapon-action-title");
    body.append(&heading);
    let [minimum, maximum] = report.physical_bps.map(|v| v as f64 / 10_000.);
    let result = note(&format!(
        "{minimum:.2}–{maximum:.2} base Physical damage / landed hit"
    ));
    result.set_widget_name("default-weapon-action-hit");
    body.append(&result);
    body.append(&note(
        "From the selected main-hand base and natural skill rank. No modifiers, crit, cadence, or DPS included. This action uses no gem slot.",
    ));
    Some(body)
}
