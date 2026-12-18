//! Inspector for an exact, pinned parent/effect choice. RouteGraph remains the
//! sole authority for eligibility, ownership, changes and point accounting.
use gtk::prelude::*;
use gtk4 as gtk;
use serde_json::Value;
use std::cell::Cell;
use std::collections::BTreeSet;
use std::rc::Rc;

#[derive(Clone, Debug)]
pub(super) struct Effect {
    pub id: u32,
    pub text: String,
}

pub(super) fn effects(raw: &Value) -> Option<Vec<Effect>> {
    if raw["isMultipleChoiceVariant"] != true {
        return None;
    }
    raw["variantEffects"]
        .as_array()?
        .iter()
        .map(|row| {
            let id = u32::try_from(row["effect"].as_u64()?).ok()?;
            let lines = row["stats"]
                .as_array()?
                .iter()
                .map(Value::as_str)
                .collect::<Option<Vec<_>>>()?;
            let mut plain = String::new();
            let joined = lines.join("\n");
            let mut tail = joined.as_str();
            while let Some((before, rest)) = tail.split_once("<underline>{") {
                let (name, after) = rest.split_once('}')?;
                plain.push_str(before);
                plain.push_str(name);
                tail = after;
            }
            plain.push_str(tail);
            let text = crate::clean_game_text(&plain);
            (!text.trim().is_empty()).then_some(Effect { id, text })
        })
        .collect()
}

pub(super) fn matches(options: &[Effect], owned: &BTreeSet<u32>) -> bool {
    options.len() == owned.len() && options.iter().map(|o| o.id).collect::<BTreeSet<_>>() == *owned
}

pub(super) struct Panel {
    pub widget: gtk::Box,
    pub save: gtk::Button,
    pub clear: gtk::Button,
    pub pending: Rc<Cell<Option<u32>>>,
    summary: gtk::Label,
    lines: gtk::Box,
}
impl Panel {
    pub fn new() -> Self {
        let widget = crate::vertical(4);
        widget.set_widget_name("passive-variant-panel");
        widget.append(&crate::label("Ascendancy choice"));
        let summary = crate::label("");
        summary.set_widget_name("passive-variant-summary");
        widget.append(&summary);
        let save = gtk::Button::with_label("Save choice");
        save.set_widget_name("passive-variant-save");
        let clear = gtk::Button::with_label("Clear choice");
        clear.set_widget_name("passive-variant-clear");
        widget.append(&save);
        widget.append(&clear);
        let lines = crate::vertical(4);
        widget.append(&lines);
        widget.set_visible(false);
        Self {
            widget,
            save,
            clear,
            pending: Rc::new(Cell::new(None)),
            summary,
            lines,
        }
    }

    pub fn presenter(&self) -> impl Fn(Option<&[Effect]>, Option<u32>, bool) + use<> {
        let widget = self.widget.downgrade();
        let summary = self.summary.downgrade();
        let lines = self.lines.downgrade();
        let save = self.save.downgrade();
        let clear = self.clear.downgrade();
        let pending = self.pending.clone();
        move |options, selected, allocated| {
            let (Some(widget), Some(summary), Some(lines), Some(save_btn), Some(clear)) = (
                widget.upgrade(),
                summary.upgrade(),
                lines.upgrade(),
                save.upgrade(),
                clear.upgrade(),
            ) else {
                return;
            };
            while let Some(row) = lines.first_child() {
                lines.remove(&row);
            }
            pending.set(selected);
            widget.set_visible(options.is_some());
            save_btn.set_visible(allocated);
            save_btn.set_sensitive(false);
            clear.set_visible(allocated && selected.is_some());
            let Some(options) = options else { return };
            summary.set_text(&if let Some(id) = selected {
                format!("Selected effect #{id}")
            } else if allocated {
                "No choice recorded".into()
            } else {
                "Allocate this passive before choosing an effect.".into()
            });
            let mut first: Option<gtk::CheckButton> = None;
            for (i, option) in options.iter().enumerate() {
                let key = format!("passive-variant-effect-{}", option.id);
                let text = crate::label(&format!("{} · #{}\n{}", i + 1, option.id, option.text));
                if !allocated {
                    text.set_widget_name(&key);
                    lines.append(&text);
                    continue;
                }
                let row = gtk::CheckButton::new();
                row.set_widget_name(&key);
                row.set_child(Some(&text));
                row.update_property(&[gtk::accessible::Property::Label(&option.text)]);
                if let Some(first) = &first {
                    row.set_group(Some(first));
                } else {
                    first = Some(row.clone());
                }
                row.set_active(selected == Some(option.id));
                row.connect_toggled({
                    let pending = pending.clone();
                    let save = save.clone();
                    let id = option.id;
                    move |row| {
                        if row.is_active() {
                            pending.set(Some(id));
                            if let Some(btn) = save.upgrade() {
                                btn.set_sensitive(selected != Some(id));
                            }
                        }
                    }
                });
                lines.append(&row);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn all_pinned_variant_tooltips_keep_exact_ids_and_markup_free_text() {
        let data = catalog::tree(&catalog::default_release()).unwrap();
        let mut variants = 0;
        let mut count = 0;
        for node in &data.nodes {
            let raw: Value = serde_json::from_str(&node.raw).unwrap();
            if raw["isMultipleChoiceVariant"] != true {
                assert!(effects(&raw).is_none());
                continue;
            }
            let options = effects(&raw).unwrap();
            variants += 1;
            count += options.len();
            assert!(
                options
                    .iter()
                    .all(|effect| !effect.text.contains("<underline>"))
            );
            if node.id == "11312" {
                assert_eq!(
                    options.iter().map(|o| o.id).collect::<Vec<_>>(),
                    [176, 7897]
                );
                assert!(
                    options
                        .iter()
                        .all(|o| o.text.contains("Grants Skill: Into The Shadows"))
                );
                assert_ne!(options[0].text, options[1].text);
            }
        }
        assert_eq!((variants, count), (15, 47));
    }
}
