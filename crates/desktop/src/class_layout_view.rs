//! Class projections are read-only and use the exact matched tree revision.
use crate::{content, heading, label, scrolled, vertical};
use gtk::prelude::*;
use gtk4 as gtk;
use serde_json::Value;
use std::{cell::OnceCell, collections::BTreeMap, path::Path, rc::Rc};

pub fn page(release: &Path) -> gtk::Box {
    let b = content();
    b.append(&heading("Class layouts"));
    b.append(&label("The official layout may share a start anchor between classes. Class attributes and ascendancy layouts remain separate. Preview only; selecting a layout does not change the active build."));
    let choice = gtk::DropDown::from_strings(&catalog::layouts::CLASSES);
    choice.set_selected(1);
    choice.set_widget_name("catalog-class-layout");
    choice.update_property(&[gtk::accessible::Property::Label("Class layout to inspect")]);
    choice.set_halign(gtk::Align::Start);
    b.append(&choice);
    let list = vertical(7);
    b.append(&scrolled(&list));
    let release = release.to_owned();
    let data: Rc<OnceCell<Result<BTreeMap<String, Value>, String>>> = Rc::new(OnceCell::new());
    let update: Rc<dyn Fn(u32)> = {
        let w = list.downgrade();
        let data = data.clone();
        Rc::new(move |i| {
            let Some(list) = w.upgrade() else { return };
            while let Some(w) = list.first_child() {
                list.remove(&w);
            }
            let entries = match data
                .get_or_init(|| catalog::layouts::all(&release).map_err(|e| e.to_string()))
            {
                Ok(data) => data,
                Err(e) => {
                    list.append(&label(&format!("Class layouts could not be opened: {e}")));
                    return;
                }
            };
            let Some((name, v)) = catalog::layouts::CLASSES
                .get(i as usize)
                .and_then(|k| entries.get_key_value(*k))
            else {
                return;
            };
            list.append(&heading(name));
            let attrs = &v["base_attributes"];
            list.append(&label(&format!(
                "{} base Strength · {} base Dexterity · {} base Intelligence",
                attrs[0], attrs[1], attrs[2]
            )));
            let start = &v["start"];
            list.append(&label(&format!(
                "Pinned tree start #{} · position {}, {}",
                start["id"].as_str().unwrap_or("?"),
                start["x"],
                start["y"]
            )));
            if let Some(start) = start["name"].as_str().filter(|n| !n.is_empty()) {
                list.append(&label(&format!("Official anchor label: {start}")));
            }
            let portrait = gtk::Expander::new(Some("Original artwork binding"));
            let binding = label(
                v["image_path"]
                    .as_str()
                    .unwrap_or("No class artwork binding in the export."),
            );
            binding.set_selectable(true);
            portrait.set_child(Some(&binding));
            list.append(&portrait);
            let mut shown = 0;
            for x in v["ascendancies"].as_array().into_iter().flatten() {
                let Some(name) = x["name"].as_str().filter(|n| !n.is_empty()) else {
                    continue;
                };
                let card = vertical(6);
                card.add_css_class("plan-card");
                let title = label(name);
                title.add_css_class("title-3");
                card.append(&title);
                let caption = if let Some(id) = x["start"]["id"].as_str() {
                    format!("Start #{id} · {} catalogued nodes", x["node_count"])
                } else {
                    format!(
                        "No positioned start in this pin · {} catalogued nodes",
                        x["node_count"]
                    )
                };
                card.append(&label(&caption));
                if let Some(flavour) = x["flavour"].as_str() {
                    card.append(&label(flavour));
                }
                list.append(&card);
                shown += 1;
            }
            if shown == 0 {
                list.append(&label("No named ascendancy layout in this pinned export."));
            }
        })
    };
    {
        let update = update.clone();
        choice.connect_selected_notify(move |q| update(q.selected()));
    }
    {
        let picker = choice.downgrade();
        b.connect_map(move |_| {
            if let Some(q) = picker.upgrade() {
                update(q.selected());
            }
        });
    }
    b
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    #[ignore = "requires a local GTK display"]
    fn native_codex_class_layouts_keep_ascendancies_separate() {
        fn descendants(w: &gtk::Widget) -> Vec<gtk::Widget> {
            let mut out = vec![w.clone()];
            let mut c = w.first_child();
            while let Some(child) = c {
                out.extend(descendants(&child));
                c = child.next_sibling();
            }
            out
        }
        gtk::init().unwrap();
        let panel = page(&catalog::default_release());
        let win = gtk::Window::builder()
            .child(&panel)
            .default_width(1180)
            .default_height(800)
            .build();
        crate::build_view::install_theme(&win);
        win.present();
        let has = |value: &str| {
            descendants(panel.upcast_ref())
                .iter()
                .filter_map(|w| w.downcast_ref::<gtk::Label>())
                .any(|l| l.text() == value)
        };
        assert!(has("Infernalist"));
        assert!(!has("Oracle"));
        let picker = descendants(panel.upcast_ref())
            .into_iter()
            .find(|w| w.widget_name() == "catalog-class-layout")
            .unwrap()
            .downcast::<gtk::DropDown>()
            .unwrap();
        let druid = catalog::layouts::CLASSES
            .iter()
            .position(|c| *c == "Druid")
            .unwrap() as u32;
        picker.set_selected(druid);
        assert!(has("Oracle"));
        assert!(!has("Infernalist"));
        assert!(
            descendants(panel.upcast_ref())
                .iter()
                .filter_map(|w| w.downcast_ref::<gtk::Label>())
                .any(|l| l.text().starts_with("Start #42761"))
        );
        win.close();
    }
}
