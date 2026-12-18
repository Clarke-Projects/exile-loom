use super::*;
use calc::{curse_preview as curses, skill_modifiers::DamageType, target_hit::Defences};

pub(crate) fn curse_evidence(out: &gtk::Box, gem: &str, rank: u64) {
    let Some(e) = u8::try_from(rank)
        .ok()
        .and_then(|rank| curses::evidence(gem, rank))
    else {
        return;
    };
    let section = gtk::Expander::new(Some("Base curse effects"));
    section.set_widget_name("skill-curse-evidence");
    let rows = vertical(4);
    rows.append(&minor(&format!(
        "{} · exact catalog rank {} · action {}",
        e.curse.name, e.rank, e.curse.action,
    )));
    rows.append(&minor(
        "Listed base effects only. No scaling, application, target state or uptime is included.",
    ));
    if !e.curse.cuttable {
        rows.append(&minor(
            "Catalog reference only; a cuttable gem is not verified.",
        ));
    }
    for line in &e.curse.always {
        rows.append(&minor(line));
    }
    for set in e.effects {
        rows.append(&style(&set.id, "kicker"));
        for line in &set.lines {
            rows.append(&minor(line));
        }
    }
    section.set_child(Some(&rows));
    out.append(&section);
}

pub(super) struct Controls {
    choices: Rc<Vec<&'static curses::Curse>>,
    curse: gtk::DropDown,
    rank: gtk::Entry,
    enemy: gtk::Entry,
}

impl Controls {
    pub(super) fn append(body: &gtk::Box, kinds: &[DamageType]) -> Option<Self> {
        let options = Rc::new(curses::selectable(kinds));
        if options.is_empty() {
            return None;
        }
        let section = gtk::Expander::new(Some("One active curse (optional)"));
        section.set_widget_name("skill-target-curse");
        let fields = vertical(4);
        fields.append(&minor("If you explicitly choose an active curse, enter pre-curse resistance as the value to reduce directly. Enter its exact rank. No caps, reduced curse effect, stacking, application delay, or uptime are estimated."));
        let choices = std::iter::once("None".to_owned())
            .chain(options.iter().map(|r| r.name.to_owned()))
            .collect::<Vec<_>>();
        let row_names = choices.iter().map(String::as_str).collect::<Vec<_>>();
        let curse = gtk::DropDown::from_strings(&row_names);
        curse.set_widget_name("skill-target-active-curse");
        curse.update_property(&[gtk::accessible::Property::Label("Active curse (optional)")]);
        fields.append(&curse);
        let row = gtk::Grid::builder()
            .row_spacing(4)
            .column_spacing(8)
            .build();
        let rank = gtk::Entry::new();
        rank.set_widget_name("skill-target-curse-rank");
        rank.set_placeholder_text(Some("Unknown"));
        rank.update_property(&[gtk::accessible::Property::Label("Exact curse rank (1–40)")]);
        row.attach(&label("Exact curse rank (1–40)"), 0, 0, 1, 1);
        row.attach(&rank, 1, 0, 1, 1);
        let enemy = gtk::Entry::new();
        enemy.set_widget_name("skill-target-curse-enemy-level");
        enemy.set_placeholder_text(Some("Unknown"));
        enemy.update_property(&[gtk::accessible::Property::Label(
            "Target level, when required by this rank",
        )]);
        row.attach(&label("Target level, when required"), 0, 1, 1, 1);
        row.attach(&enemy, 1, 1, 1, 1);
        row.set_sensitive(false);
        let weak = row.downgrade();
        curse.connect_selected_notify(move |drop| {
            if let Some(row) = weak.upgrade() {
                row.set_sensitive(
                    drop.selected() > 0 && drop.selected() != gtk::INVALID_LIST_POSITION,
                );
            }
        });
        fields.append(&row);
        section.set_child(Some(&fields));
        body.append(&section);
        Some(Self {
            choices: options,
            curse,
            rank,
            enemy,
        })
    }

    pub(super) fn attach(&self, refresh: Rc<dyn Fn()>) {
        let f = refresh.clone();
        self.curse.connect_selected_notify(move |_| f());
        let f = refresh.clone();
        self.rank.connect_changed(move |_| f());
        self.enemy.connect_changed(move |_| refresh());
    }

    pub(super) fn read(
        &self,
    ) -> impl Fn(Defences) -> Result<(Defences, Option<String>), &'static str> + use<> {
        let choices = self.choices.clone();
        let curse = self.curse.downgrade();
        let rank = self.rank.downgrade();
        let enemy = self.enemy.downgrade();
        move |before| {
            let (Some(c), Some(r), Some(enemy)) =
                (curse.upgrade(), rank.upgrade(), enemy.upgrade())
            else {
                return Ok((before, None));
            };
            let Some(chosen) = c
                .selected()
                .checked_sub(1)
                .and_then(|i| choices.get(i as usize))
            else {
                return Ok((before, None));
            };
            let rank = r
                .text()
                .trim()
                .parse::<u8>()
                .map_err(|_| "Enter an exact curse rank from 1 to 40.")?;
            let enemy = enemy.text();
            let enemy_level = if enemy.trim().is_empty() {
                None
            } else {
                Some(
                    enemy
                        .trim()
                        .parse::<u8>()
                        .map_err(|_| "Enter a target level from 1 to 100.")?,
                )
            };
            let effect = curses::effect(&chosen.gem, rank)?;
            let target = curses::apply(before, effect, enemy_level)?;
            Ok((
                target,
                Some(format!(
                    "{} rank {rank}: −{} percentage points to applicable entered resistance. Base effect only, assumed active for this hit.",
                    chosen.name, effect.reduction,
                )),
            ))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use calc::damage::TypedDamage;

    fn find(w: &gtk::Widget, name: &str) -> Option<gtk::Widget> {
        if w.widget_name() == name {
            return Some(w.clone());
        }
        let mut next = w.first_child();
        while let Some(w) = next {
            if let Some(found) = find(&w, name) {
                return Some(found);
            }
            next = w.next_sibling();
        }
        None
    }

    #[test]
    fn curse_projection_matches_every_exact_released_catalog_action_and_rank() {
        let path = catalog::default_release();
        for row in &curses::source().rows {
            let item = catalog::exact(&path, catalog::Module::Skills, &row.gem)
                .unwrap()
                .unwrap();
            let raw: Value = serde_json::from_str(&item.detail).unwrap();
            let action = raw["effects"]
                .as_array()
                .unwrap()
                .iter()
                .find(|a| a["id"] == row.action)
                .unwrap();
            assert!(
                action["types"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .any(|t| t == "AppliesCurse")
            );
            assert_eq!(action["always"], serde_json::json!(row.always));
            for rank in 1..=40 {
                let found = curses::evidence(&row.gem, rank).unwrap();
                let expected = action["levels"][rank.to_string()]["effects"]
                    .as_array()
                    .unwrap();
                assert_eq!(expected.len(), found.effects.len());
                for (raw, actual) in expected.iter().zip(found.effects) {
                    assert_eq!(raw["set"], actual.id);
                    assert_eq!(raw["lines"], serde_json::json!(actual.lines));
                }
            }
        }
    }

    #[test]
    #[ignore = "requires a local GTK display"]
    fn native_target_curse_only_applies_after_explicit_rank_and_required_target_level() {
        gtk::init().unwrap();
        let body = vertical(4);
        super::super::target_preview(
            &body,
            [super::super::TargetPreviewHit {
                name: "One cold hit".into(),
                before: [100., 100.],
                parts: vec![TypedDamage {
                    kind: DamageType::Cold,
                    share_bps: None,
                    bounds: [100., 100.],
                }],
            }],
        );
        let win = gtk::Window::builder()
            .child(&body)
            .default_width(620)
            .default_height(610)
            .build();
        crate::build_view::install_theme(&win);
        win.present();
        let lookup =
            |name| find(body.upcast_ref(), name).unwrap_or_else(|| panic!("missing {name}"));
        for name in ["skill-target-defences", "skill-target-curse"] {
            lookup(name)
                .downcast::<gtk::Expander>()
                .unwrap()
                .set_expanded(true);
        }
        let input = |name| lookup(name).downcast::<gtk::Entry>().unwrap();
        let result = || {
            lookup("skill-target-result")
                .first_child()
                .and_downcast::<gtk::Label>()
                .unwrap()
                .text()
        };
        input("skill-target-cold").set_text("25");
        assert!(result().contains("75.00–75.00"));
        let curse = lookup("skill-target-active-curse")
            .downcast::<gtk::DropDown>()
            .unwrap();
        assert_eq!(curse.selected(), 0);
        curse.set_selected(1);
        assert!(result().contains("Enter an exact curse rank"));
        input("skill-target-curse-rank").set_text("20");
        assert!(result().contains("134.00–134.00"));
        input("skill-target-cold").set_text("");
        assert!(result().contains("Enter effective resistance"));
        input("skill-target-cold").set_text("25");
        input("skill-target-curse-rank").set_text("10");
        assert!(result().contains("Enter target level"));
        input("skill-target-curse-enemy-level").set_text("53");
        assert!(result().contains("does not apply above"));
        input("skill-target-curse-enemy-level").set_text("52");
        assert!(result().contains("124.00–124.00"));
        curse.set_selected(0);
        assert!(result().contains("75.00–75.00"));
        let info = vertical(2);
        curse_evidence(&info, "Metadata/Items/Gems/SkillGemVulnerability", 20);
        assert!(find(info.upcast_ref(), "skill-curse-evidence").is_some());
        win.close();
    }
}
