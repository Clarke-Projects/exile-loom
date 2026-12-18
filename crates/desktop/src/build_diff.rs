use crate::{content, heading, label, scrolled, vertical};
use app_core::captured_diff::{Delta, RECORDED_GEAR_LIMIT, compare_recorded_gems};
use builds::{
    Store,
    captured_gems::{CaptureField, WeaponSet},
};
use gtk::prelude::*;
use gtk4 as gtk;
use std::{path::Path, rc::Rc};

pub(super) fn button(
    parent: &gtk::ApplicationWindow,
    release: &Path,
    store: Rc<Store>,
) -> gtk::Button {
    let open = gtk::Button::with_label("Compare saved builds");
    let parent = parent.downgrade();
    let release = release.to_owned();
    open.connect_clicked(move |_| {
        let Some(parent) = parent.upgrade() else {
            return;
        };
        let window = gtk::Window::builder()
            .transient_for(&parent)
            .title("Compare saved builds")
            .modal(true)
            .default_width(960)
            .default_height(680)
            .build();
        window.add_css_class("planner-app");
        window.set_child(Some(&scrolled(&comparison(&release, store.clone()))));
        window.present();
    });
    open
}

fn comparison(release: &Path, store: Rc<Store>) -> gtk::Box {
    let body = content();
    body.append(&heading("Compare saved builds"));
    body.append(&label("Read-only comparison of planned equipment and rolls, skill links, passive allocations, and recorded campaign rewards. In-game gem notes are separate and only compared when their capture source matches. Recorded in-game equipment, snapshot My loadout, and simulated DPS are not compared."));
    let builds = match store.list() {
        Ok(builds) => builds,
        Err(e) => {
            body.append(&label(&format!("Saved builds could not be opened: {e}")));
            return body;
        }
    };
    if builds.len() < 2 {
        body.append(&label("Save at least two builds to compare them."));
        return body;
    }
    let names = builds
        .iter()
        .map(|b| {
            format!(
                "{} · {}{} (#{})",
                b.name,
                b.class,
                if b.archived { " · archived" } else { "" },
                b.id
            )
        })
        .collect::<Vec<_>>();
    let names = std::iter::once("Choose a saved build…")
        .chain(names.iter().map(String::as_str))
        .collect::<Vec<_>>();
    let stack = vertical(5);
    let picker = |title: &str| {
        let select = gtk::DropDown::from_strings(&names);
        select.set_selected(0);
        select.update_property(&[gtk::accessible::Property::Label(title)]);
        let row = vertical(3);
        row.set_hexpand(true);
        row.append(&label(title));
        row.append(&select);
        stack.append(&row);
        select
    };
    let from = picker("From build");
    let to = picker("To build");
    body.append(&stack);
    let compare = gtk::Button::with_label("Compare");
    compare.add_css_class("suggested-action");
    compare.set_halign(gtk::Align::Start);
    compare.set_sensitive(false);
    body.append(&compare);
    let status = label("Choose two different saved builds.");
    body.append(&status);
    let rows = vertical(8);
    body.append(&rows);
    for pick in [&from, &to] {
        let (from, to, compare, rows, status) = (
            from.downgrade(),
            to.downgrade(),
            compare.downgrade(),
            rows.downgrade(),
            status.downgrade(),
        );
        pick.connect_selected_notify(move |_| {
            let (Some(from), Some(to), Some(compare), Some(rows), Some(status)) = (
                from.upgrade(),
                to.upgrade(),
                compare.upgrade(),
                rows.upgrade(),
                status.upgrade(),
            ) else {
                return;
            };
            let valid =
                from.selected() != 0 && to.selected() != 0 && from.selected() != to.selected();
            compare.set_sensitive(valid);
            status.set_text(if valid {
                "Ready to compare."
            } else {
                "Choose two different saved builds."
            });
            crate::replace_page(&rows, &vertical(0));
        });
    }
    let release = release.to_owned();
    compare.connect_clicked(move |_| {
        let selected = |d: &gtk::DropDown| {
            d.selected()
                .checked_sub(1)
                .and_then(|n| builds.get(n as usize))
        };
        let (Some(a), Some(b)) = (selected(&from), selected(&to)) else {
            return;
        };
        let output = vertical(12);
        match app_core::build_diff::compare(&store, &release, [a.id, b.id]) {
            Err(e) => status.set_text(&e),
            Ok(sections) => {
                status.set_text(&format!(
                    "From: {} (#{})   →   To: {} (#{})",
                    a.name, a.id, b.name, b.id
                ));
                for section in sections {
                    let panel = vertical(6);
                    panel.add_css_class("planner-card");
                    let title = label(section.name);
                    title.add_css_class("heading");
                    panel.append(&title);
                    if !section.unavailable.is_empty() {
                        for warning in section.unavailable {
                            panel.append(&label(&warning));
                        }
                    } else if section.changes.is_empty() {
                        panel.append(&label("No recorded differences."));
                    } else {
                        let group = vertical(2);
                        group.append(&label(&format!("{} changed fields", section.changes.len())));
                        for change in section.changes {
                            let line = vertical(3);
                            let name = label(&format!("{} · {}", change.row, change.field));
                            name.add_css_class("heading");
                            line.append(&name);
                            let columns = gtk::Box::new(gtk::Orientation::Horizontal, 12);
                            columns.set_homogeneous(true);
                            for (name, value) in [("From", change.before), ("To", change.after)] {
                                let cell = label(&format!("{name}: {value}"));
                                cell.set_wrap_mode(gtk::pango::WrapMode::WordChar);
                                cell.set_selectable(true);
                                columns.append(&cell);
                            }
                            line.append(&columns);
                            group.append(&line);
                            group.append(&gtk::Separator::new(gtk::Orientation::Horizontal));
                        }
                        panel.append(&group);
                    }
                    output.append(&panel);
                }
                captured_panels(&output, &store, &release, [a.id, b.id]);
            }
        }
        crate::replace_page(&rows, &output);
    });
    body
}

fn captured_panels(output: &gtk::Box, store: &Store, release: &Path, selections: [i64; 2]) {
    let section = vertical(5);
    section.add_css_class("planner-card");
    section.append(&heading("In-game records"));
    section.append(&label(RECORDED_GEAR_LIMIT));
    section.append(&label("Gem notes use the same bundled reference and each build’s saved edits. They are not independent game captures. Displayed levels are not gem base ranks."));
    output.append(&section);
    let name = |id: &str| {
        [catalog::Module::Skills, catalog::Module::Supports]
            .into_iter()
            .find_map(|m| {
                catalog::exact(release, m, id)
                    .ok()
                    .flatten()
                    .map(|r| r.name)
            })
            .unwrap_or_else(|| id.into())
    };
    for set in WeaponSet::ALL {
        let panel = vertical(6);
        panel.add_css_class("planner-card");
        panel.append(&heading(&format!(
            "In-game gem notes · Set {}",
            set.label()
        )));
        match compare_recorded_gems(store, selections, set) {
            Err(e) => panel.append(&label(&format!("Not comparable. {e}"))),
            Ok(report) => {
                panel.append(&label(&format!(
                    "{} comparable fields · {} unverified or out-of-set fields omitted.",
                    report.matched_fields, report.unverified_fields
                )));
                let revision = label(&format!(
                    "Shared capture revision (SHA-256): {}",
                    report.source_sha256
                ));
                revision.set_wrap_mode(gtk::pango::WrapMode::WordChar);
                revision.set_selectable(true);
                panel.append(&revision);
                if report.groups.is_empty() {
                    panel.append(&label("No differences in comparable gem notes."));
                }
                for delta in report.groups {
                    panel.append(&heading(&format!(
                        "Captured group {} · {}",
                        delta.position + 1,
                        name(&delta.original_id)
                    )));
                    if let Some(change) = delta.skill {
                        captured_change(&panel, "Skill", change, |v| name(v));
                    }
                    if let Some(change) = delta.displayed_level {
                        captured_change(&panel, "Displayed level", change, u64::to_string);
                    }
                    for (socket, change) in delta.sockets {
                        captured_change(&panel, &format!("Socket {socket}"), change, |v| {
                            v.as_deref().map_or_else(|| "Empty socket".into(), name)
                        });
                    }
                }
            }
        }
        output.append(&panel);
    }
}

fn captured_change<T>(
    panel: &gtk::Box,
    field: &str,
    change: Delta<T>,
    format: impl Fn(&T) -> String,
) {
    let title = label(field);
    title.add_css_class("heading");
    panel.append(&title);
    let columns = gtk::Box::new(gtk::Orientation::Horizontal, 12);
    columns.set_homogeneous(true);
    for (side, value) in [("From", change.before), ("To", change.after)] {
        let text = match value {
            CaptureField::Displayed(v) => format!("{} · observed", format(&v)),
            CaptureField::Entered(v) => format!("{} · user-entered", format(&v)),
            CaptureField::Unrecorded => "Unrecorded".into(),
        };
        let row = label(&format!("{side}: {text}"));
        row.set_wrap_mode(gtk::pango::WrapMode::WordChar);
        row.set_selectable(true);
        columns.append(&row);
    }
    panel.append(&columns);
}

#[cfg(test)]
mod tests {
    use super::*;
    fn widgets(w: &gtk::Widget) -> Vec<gtk::Widget> {
        let mut tree = vec![w.clone()];
        let mut child = w.first_child();
        while let Some(next) = child {
            tree.extend(widgets(&next));
            child = next.next_sibling();
        }
        tree
    }

    #[test]
    #[ignore = "requires a native GTK display"]
    fn native_compare_builds_has_explicit_selections_and_is_read_only() {
        gtk::init().unwrap();
        let store = Rc::new(Store::memory().unwrap());
        let release = catalog::default_release();
        let left = store
            .create("Identical name", "Witch", "Infernalist", false)
            .unwrap();
        let right = store
            .create("Identical name", "Witch", "Infernalist", false)
            .unwrap();
        let active = store.active().unwrap();
        let ledger = |id, choice| {
            calc::campaign::set(
                &calc::campaign::empty(&Store::campaign_id(id)).unwrap(),
                "tawhoa",
                calc::campaign::State::Claimed(choice),
            )
            .unwrap()
        };
        store
            .save_campaign(&left, 0, &ledger(left.id, "dex"))
            .unwrap();
        store
            .save_campaign(&right, 0, &ledger(right.id, "res"))
            .unwrap();
        let left_bytes = store.export_backup(left.id).unwrap();
        let mut draft = builds::drafts::Workspace::default();
        draft.level = Some(12);
        draft
            .equip_base(
                loadout::Slot::MainHand,
                Some("Metadata/Items/Weapons/OneHandWeapons/Wands/FourWand2"),
                &builds::drafts::Catalog::new(&release),
            )
            .unwrap();
        store.save_workspace(right.id, 0, &draft, &release).unwrap();
        let right_bytes = store.export_backup(right.id).unwrap();
        let source = Store::memory().unwrap();
        for set in WeaponSet::ALL {
            let capture = source.captured_gem_groups(0, set).unwrap();
            source
                .edit_captured_gem(
                    0,
                    set,
                    &capture,
                    builds::gem_picker::Target {
                        group: 8,
                        socket: Some(0),
                    },
                    None,
                    1,
                )
                .unwrap();
        }
        let restored = store
            .import_backup(&source.export_backup(0).unwrap())
            .unwrap();
        let saved_capture = store.export_backup(restored.id).unwrap();
        let app = gtk::Application::builder()
            .application_id("io.exileloom.test.diff")
            .build();
        app.register(None::<&gtk::gio::Cancellable>).unwrap();
        let parent = gtk::ApplicationWindow::builder().application(&app).build();
        let on: Rc<dyn Fn(builds::Build, bool)> =
            Rc::new(|_, _| panic!("comparison selected an active build"));
        parent.set_child(Some(&crate::build_home::page(
            &parent,
            &release,
            store.clone(),
            true,
            "",
            on,
        )));
        parent.present();
        let open = widgets(parent.upcast_ref())
            .into_iter()
            .filter_map(|w| w.downcast::<gtk::Button>().ok())
            .find(|b| b.label().as_deref() == Some("Compare saved builds"))
            .unwrap();
        open.emit_clicked();
        let dialog = gtk::Window::list_toplevels()
            .into_iter()
            .filter_map(|w| w.downcast::<gtk::Window>().ok())
            .find(|w| w.title().as_deref() == Some("Compare saved builds"))
            .unwrap();
        let all = widgets(dialog.upcast_ref());
        let dropdowns = all
            .iter()
            .filter_map(|w| w.clone().downcast::<gtk::DropDown>().ok())
            .collect::<Vec<_>>();
        let compare = all
            .iter()
            .filter_map(|w| w.clone().downcast::<gtk::Button>().ok())
            .find(|b| b.label().as_deref() == Some("Compare"))
            .unwrap();
        assert_eq!(dropdowns.len(), 2);
        assert!(dropdowns.iter().all(|d| d.selected() == 0));
        assert!(!compare.is_sensitive());
        let builds = store.list().unwrap();
        let index = |id| builds.iter().position(|b| b.id == id).unwrap() as u32 + 1;
        dropdowns[0].set_selected(index(left.id));
        dropdowns[1].set_selected(index(left.id));
        assert!(!compare.is_sensitive());
        dropdowns[1].set_selected(index(right.id));
        assert!(compare.is_sensitive());
        compare.emit_clicked();
        let output = widgets(dialog.upcast_ref())
            .into_iter()
            .filter_map(|w| w.downcast::<gtk::Label>().ok())
            .map(|l| l.text().to_string())
            .collect::<Vec<_>>();
        assert!(output.iter().any(|t| t.contains("To: Bone Wand")));
        assert!(output.iter().any(|t| t.contains("To: 12")));
        assert!(output.iter().any(|t| t.contains(&format!(
            "From: Identical name (#{})   →   To: Identical name (#{})",
            left.id, right.id
        ))));
        assert!(output.iter().any(|t| t.contains("Passive allocations")));
        assert!(output.iter().any(|t| t == "Recorded campaign rewards"));
        assert!(output.iter().any(|t| t == "From: dex"));
        assert!(output.iter().any(|t| t == "To: res"));
        assert_eq!(store.active().unwrap(), active);
        assert_eq!(store.export_backup(left.id).unwrap(), left_bytes);
        assert_eq!(store.export_backup(right.id).unwrap(), right_bytes);
        assert!(output.iter().any(|t| t.contains("Not comparable.")));
        assert!(output.iter().any(|t| t == RECORDED_GEAR_LIMIT));

        dropdowns[0].set_selected(index(0));
        dropdowns[1].set_selected(index(restored.id));
        compare.emit_clicked();
        let output = widgets(dialog.upcast_ref())
            .into_iter()
            .filter_map(|w| w.downcast::<gtk::Label>().ok())
            .map(|l| l.text().to_string())
            .collect::<Vec<_>>();
        let i = output
            .iter()
            .position(|t| t == "In-game gem notes · Set I")
            .unwrap();
        let ii = output
            .iter()
            .position(|t| t == "In-game gem notes · Set II")
            .unwrap();
        assert!(
            output[i..ii]
                .iter()
                .any(|t| t == "No differences in comparable gem notes.")
        );
        assert!(!output[i..ii].iter().any(|t| t.contains("Empty socket")));
        assert!(
            output[ii..]
                .iter()
                .any(|t| t.contains("Accelerated Growth · observed"))
        );
        assert!(
            output[ii..]
                .iter()
                .any(|t| t == "To: Empty socket · user-entered")
        );
        assert!(output.iter().any(|t| t == RECORDED_GEAR_LIMIT));
        assert_eq!(store.active().unwrap(), active);
        assert_eq!(store.export_backup(restored.id).unwrap(), saved_capture);
        dialog.close();
        parent.close();
    }
}
