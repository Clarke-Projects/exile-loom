//! Manual readings live alongside the build, never in the calculation model.
use crate::{content, heading, label, scrolled, vertical};
use builds::readings::{Metric, Reading};
use gtk::prelude::*;
use gtk4 as gtk;
use std::rc::Rc;

fn field(hint: &str, name: &str, max: i32) -> gtk::Entry {
    let entry = gtk::Entry::builder()
        .placeholder_text(hint)
        .max_length(max)
        .hexpand(true)
        .build();
    entry.update_property(&[gtk::accessible::Property::Label(hint)]);
    entry.set_widget_name(name);
    entry
}
fn number(input: &str) -> Option<f64> {
    let s = input.trim();
    if s.contains(',') && s.contains('.') {
        return None;
    }
    if !s
        .bytes()
        .all(|c| c.is_ascii_digit() || matches!(c, b'.' | b','))
    {
        return None;
    }
    s.replace(',', ".")
        .parse::<f64>()
        .ok()
        .filter(|n| n.is_finite() && (0.0..=1.0e15).contains(n))
}
fn render(out: &gtk::Box, db: &builds::Store, id: i64) {
    while let Some(w) = out.first_child() {
        out.remove(&w);
    }
    let list = match db.readings(id) {
        Ok(v) => v,
        Err(e) => {
            out.append(&label(&format!("Saved readings could not be opened: {e}")));
            return;
        }
    };
    if list.is_empty() {
        out.append(&label("No manually recorded readings for this build."));
    }
    for r in list.into_iter().rev() {
        let c = vertical(6);
        c.add_css_class("plan-card");
        let title = label(&format!("{} · {}", r.skill, r.part));
        title.add_css_class("title-3");
        c.append(&title);
        c.append(&label(&format!("{}: {}", r.metric.label(), r.value)));
        let date = gtk::glib::DateTime::from_unix_utc(r.recorded as i64)
            .ok()
            .and_then(|d| d.format("%Y-%m-%d %H:%M UTC").ok())
            .map(|x| x.to_string())
            .unwrap_or_else(|| "Recorded time unavailable".into());
        c.append(&label(&format!(
            "{} · Skill level {} · Set {} · {date}",
            r.actor,
            r.level,
            if r.set == 1 { "I" } else { "II" }
        )));
        if !r.note.is_empty() {
            c.append(&label(&r.note));
        }
        out.append(&c);
    }
}
pub fn page(db: Rc<builds::Store>, id: i64, editable: bool) -> gtk::ScrolledWindow {
    let b = content();
    b.append(&heading("Build test log"));
    b.append(&label("Record the exact number and label displayed in game. Readings are saved with this build, not used as calculator inputs, and not treated as boss DPS."));
    let out = vertical(7);
    if editable {
        let editor = gtk::Expander::new(Some("Record an in-game reading"));
        let form = vertical(6);
        form.add_css_class("plan-card");
        let [skill, part, value, level, note] = [
            ("Skill shown in game", "reading-skill", 80),
            (
                "Skill part or exact action, e.g. Fissure",
                "reading-part",
                80,
            ),
            ("Displayed number, e.g. 1835.47", "reading-value", 18),
            ("Displayed skill level, e.g. 21", "reading-level", 3),
            (
                "Optional test conditions or screenshot reference",
                "reading-note",
                360,
            ),
        ]
        .map(|(h, n, m)| field(h, n, m));
        let actor =
            gtk::DropDown::from_strings(&["Choose actor", "Player", "Demon Magus", "Other minion"]);
        let metric = gtk::DropDown::from_strings(&[
            "Choose displayed metric",
            "Tooltip DPS",
            "Average damage per hit",
            "Displayed damage (unspecified)",
        ]);
        let set =
            gtk::DropDown::from_strings(&["Choose weapon set", "Weapon Set I", "Weapon Set II"]);
        actor.set_widget_name("reading-actor");
        metric.set_widget_name("reading-metric");
        set.set_widget_name("reading-set");
        for (w, accessible) in [
            (&actor, "Source actor"),
            (&metric, "Displayed metric"),
            (&set, "Weapon set"),
        ] {
            w.set_selected(0);
            w.update_property(&[gtk::accessible::Property::Label(accessible)]);
        }
        let selectors = gtk::FlowBox::builder()
            .selection_mode(gtk::SelectionMode::None)
            .column_spacing(6)
            .row_spacing(4)
            .max_children_per_line(3)
            .build();
        for w in [&actor, &metric, &set] {
            selectors.insert(w, -1);
            if let Some(parent) = w.parent() {
                parent.set_focusable(false);
            }
        }
        form.append(&selectors);
        for w in [&skill, &part, &value, &level, &note] {
            form.append(w);
        }
        let save = gtk::Button::with_label("Save game reading");
        let status = label("");
        status.set_widget_name("reading-status");
        form.append(&save);
        form.append(&status);
        let (live, db0) = (out.downgrade(), db.clone());
        save.connect_clicked(move |_| {
            let result = (|| -> Result<(), String> {
                let actor = Reading::ACTORS
                    .get((actor.selected() as usize).wrapping_sub(1))
                    .copied()
                    .ok_or("Choose the source actor.")?;
                let metric = Metric::ALL
                    .get((metric.selected() as usize).wrapping_sub(1))
                    .copied()
                    .ok_or("Choose the displayed metric.")?;
                let s = set.selected() as u8;
                if !matches!(s, 1 | 2) {
                    return Err("Choose the observed weapon set.".into());
                }
                let amount = number(&value.text())
                    .ok_or("Use a decimal number without thousands separators.")?;
                let l = level
                    .text()
                    .trim()
                    .parse::<u8>()
                    .map_err(|_| "Enter the displayed skill level.")?;
                let time = std::time::SystemTime::now()
                    .duration_since(std::time::UNIX_EPOCH)
                    .map_err(|_| "The computer clock is invalid.")?
                    .as_secs();
                let record = Reading {
                    actor,
                    skill: skill.text().into(),
                    part: part.text().into(),
                    metric,
                    value: amount,
                    level: l,
                    set: s,
                    note: note.text().into(),
                    recorded: time,
                };
                db0.append_reading(id, &record).map_err(|e| e.to_string())?;
                Ok(())
            })();
            match result {
                Ok(()) => {
                    status.set_text(
                        "Saved to this build’s test log. Calculated stats are unchanged.",
                    );
                    if let Some(host) = live.upgrade() {
                        render(&host, &db0, id);
                    }
                    value.set_text("");
                }
                Err(e) => status.set_text(&e),
            }
        });
        editor.set_child(Some(&form));
        b.append(&editor);
    } else {
        b.append(&label(
            "This workspace is read-only. You can still review its recorded readings.",
        ));
    }
    render(&out, &db, id);
    b.append(&out);
    scrolled(&b)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    #[ignore = "requires a local GTK display"]
    fn native_manual_test_log_keeps_exact_units_and_values() {
        fn descendants(w: &gtk::Widget) -> Vec<gtk::Widget> {
            let mut out = vec![w.clone()];
            let mut cursor = w.first_child();
            while let Some(child) = cursor {
                out.extend(descendants(&child));
                cursor = child.next_sibling();
            }
            out
        }
        gtk::init().unwrap();
        let db = Rc::new(builds::Store::memory().unwrap());
        let build = db
            .create("Test notes", "Witch", "Infernalist", false)
            .unwrap();
        let panel = page(db.clone(), build.id, true);
        let win = gtk::Window::builder()
            .child(&panel)
            .default_width(1180)
            .default_height(800)
            .build();
        crate::build_view::install_theme(&win);
        win.present();
        let all = descendants(panel.upcast_ref());
        all.iter()
            .find_map(|w| w.downcast_ref::<gtk::Expander>())
            .unwrap()
            .set_expanded(true);
        let all = descendants(panel.upcast_ref());
        let find = |id: &str| all.iter().find(|w| w.widget_name() == id).unwrap().clone();
        let save = all
            .iter()
            .filter_map(|w| w.downcast_ref::<gtk::Button>())
            .find(|b| b.label().as_deref() == Some("Save game reading"))
            .unwrap();
        save.emit_clicked();
        assert!(db.readings(build.id).unwrap().is_empty());
        for (k, v) in [("actor", 2), ("metric", 2), ("set", 2)] {
            find(&format!("reading-{k}"))
                .downcast::<gtk::DropDown>()
                .unwrap()
                .set_selected(v);
        }
        for (k, v) in [
            ("skill", "Thrashing Vines"),
            ("part", "Overgrown hit"),
            ("level", "21"),
            ("value", "1835,471"),
        ] {
            find(&format!("reading-{k}"))
                .downcast::<gtk::Entry>()
                .unwrap()
                .set_text(v);
        }
        save.emit_clicked();
        let rows = db.readings(build.id).unwrap();
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].actor, "Demon Magus");
        assert_eq!(rows[0].metric, Metric::AverageHit);
        assert_eq!(rows[0].value, 1835.471);
        assert_eq!(rows[0].set, 2);
        assert!(
            descendants(panel.upcast_ref())
                .iter()
                .filter_map(|w| w.downcast_ref::<gtk::Label>())
                .any(|l| l.text() == "Average damage per hit: 1835.471")
        );
        assert!(db.readings(0).unwrap().is_empty());
        win.close();
    }

    #[test]
    fn exact_decimal_inputs_are_unambiguous() {
        assert_eq!(number("1835.47"), Some(1835.47));
        assert_eq!(number("1835,47"), Some(1835.47));
        for v in ["1,835.47", "1.835,47", "NaN", "-17", "1e5", ""] {
            assert!(number(v).is_none());
        }
    }
}
