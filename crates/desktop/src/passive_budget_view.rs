//! Passive-tree point readout. Planning capacity is not proof of earned points.
use crate::{label, vertical};
use gtk::prelude::*;
use gtk4 as gtk;
use passives::weapon_sets::{Scope, Set, WeaponRoutes};
use passives::{MAX_ASCENDANCY_BUDGET, RouteGraph, RouteState};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) struct Pool {
    spent: usize,
    cap: Option<u16>,
}
impl Pool {
    fn new(spent: usize, cap: u16) -> Self {
        Self {
            spent,
            cap: Some(cap),
        }
    }
    fn value(self) -> String {
        match self.cap {
            Some(cap) => {
                let cap = usize::from(cap);
                if self.spent > cap {
                    format!("+{}", self.spent - cap)
                } else {
                    (cap - self.spent).to_string()
                }
            }
            None => "—".into(),
        }
    }
    fn summary(self) -> String {
        match self.cap {
            Some(cap) if self.spent > usize::from(cap) => {
                format!("{}/{} planned · over limit", self.spent, cap)
            }
            Some(cap) => format!("{}/{} planned", self.spent, cap),
            None => "Not recorded".into(),
        }
    }
}
#[derive(Clone, Copy, Debug, Default)]
pub(super) struct Points {
    main: Pool,
    sets: [Pool; 2],
    ascendancy: Pool,
}
impl Points {
    pub fn from_route(graph: &RouteGraph, state: &RouteState) -> Self {
        Self {
            main: Pool {
                spent: state.allocated.len(),
                cap: state.main_budget(),
            },
            ascendancy: Pool::new(graph.ascendancy_spent(state), MAX_ASCENDANCY_BUDGET),
            ..Self::default()
        }
    }
    pub fn scoped(route: &WeaponRoutes, active: Set) -> Self {
        let caps = route.budget();
        Self {
            main: Pool::new(route.active(active).len(), caps.shared_pool),
            sets: [
                Pool::new(route.allocated(Scope::Set1).len(), caps.per_set_cap),
                Pool::new(route.allocated(Scope::Set2).len(), caps.per_set_cap),
            ],
            // A scoped ordinary route has no validated Ascendancy component.
            ascendancy: Pool::default(),
        }
    }
}
#[derive(Clone)]
struct Readout {
    title: &'static str,
    value: gtk::Label,
    status: gtk::Label,
    row: gtk::Box,
}
impl Readout {
    fn new(name: &'static str, emblem: &str, class: &str, key: &str) -> Self {
        let row = gtk::Box::new(gtk::Orientation::Horizontal, 6);
        row.set_widget_name(key);
        row.add_css_class("poe-point-plaque");
        row.add_css_class(class);
        let emblem = label(emblem);
        emblem.add_css_class("poe-point-emblem");
        emblem.set_valign(gtk::Align::Center);
        row.append(&emblem);
        let title = label(name);
        title.add_css_class("poe-point-title");
        title.set_hexpand(true);
        row.append(&title);
        let status = label("");
        status.add_css_class("poe-point-caption");
        status.set_xalign(1.);
        row.append(&status);
        let value = label("");
        value.add_css_class("poe-point-value");
        value.set_width_chars(3);
        value.set_xalign(1.);
        value.set_valign(gtk::Align::Center);
        row.append(&value);
        Self {
            title: name,
            value,
            status,
            row,
        }
    }
    fn update(&self, pool: Pool) {
        let value = pool.value();
        let summary = pool.summary();
        self.value.set_text(&value);
        self.status.set_visible(pool.cap.is_some());
        self.status.set_text(
            &pool
                .cap
                .map(|cap| format!("{}/{}", pool.spent, cap))
                .unwrap_or_default(),
        );
        let label = match pool.cap {
            None => format!("{}: not recorded", self.title),
            Some(b) if pool.spent > usize::from(b) => {
                format!("{}: {value} over the planning limit, {summary}", self.title)
            }
            Some(_) => format!("{}: {value} remaining in the plan, {summary}", self.title),
        };
        self.row
            .update_property(&[gtk::accessible::Property::Label(&label)]);
        self.row.set_tooltip_text(Some(&label));
    }
}
#[derive(Clone)]
pub(super) struct Panel {
    widget: gtk::Box,
    rows: [Readout; 4],
}
impl Panel {
    pub fn new(
        points: Points,
        query: &gtk::SearchEntry,
        editor: Option<&(gtk::SpinButton, gtk::Button)>,
    ) -> Self {
        let widget = vertical(3);
        widget.add_css_class("poe-point-panel");
        widget.set_widget_name("poe-point-panel");
        let rows = [
            Readout::new("Skill Points", "✦", "point-main", "poe-points-main"),
            Readout::new("Weapon Set I", "Ⅰ", "point-set-one", "poe-points-set-one"),
            Readout::new("Weapon Set II", "Ⅱ", "point-set-two", "poe-points-set-two"),
            Readout::new("Ascendancy Points", "✦", "point-asc", "poe-points-asc"),
        ];
        widget.append(&rows[0].row);
        if let Some((limit, apply)) = editor {
            let controls = gtk::Box::new(gtk::Orientation::Horizontal, 4);
            controls.add_css_class("poe-point-controls");
            let title = label("Plan cap");
            title.set_hexpand(true);
            title.add_css_class("poe-point-caption");
            controls.append(&title);
            limit.set_width_chars(3);
            limit.set_hexpand(false);
            controls.append(limit);
            controls.append(apply);
            widget.append(&controls);
        }
        for row in &rows[1..] {
            widget.append(&row.row);
        }
        query.set_hexpand(false);
        query.add_css_class("poe-point-search");
        query.set_placeholder_text(Some("Find a passive"));
        query.update_property(&[gtk::accessible::Property::Label(
            "Find a passive by name, stat or ID",
        )]);
        widget.append(query);
        let note = label("Planning only · — not recorded");
        note.add_css_class("poe-point-caption");
        widget.append(&note);
        let this = Self { widget, rows };
        this.update(points);
        this
    }
    pub fn update(&self, points: Points) {
        let [i, ii] = points.sets;
        for (row, pool) in self
            .rows
            .iter()
            .zip([points.main, i, ii, points.ascendancy])
        {
            row.update(pool);
        }
    }
    pub fn widget(&self) -> &gtk::Box {
        &self.widget
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn readouts_distinguish_remaining_unrecorded_and_legacy_overage() {
        let points = Pool::new(120, 123);
        assert_eq!(points.value(), "3");
        assert_eq!(Pool::new(8, 8).value(), "0");
        assert_eq!(Pool::default().summary(), "Not recorded");
        assert_eq!(
            Pool::new(124, 123).summary(),
            "124/123 planned · over limit"
        );
        assert_eq!(Pool::new(124, 123).value(), "+1");
    }
    #[test]
    fn scoped_panel_uses_saved_cap_and_only_the_active_set_in_main() {
        use passives::weapon_sets::{Budget, WeaponGraph};
        let release = catalog::default_release();
        let data = catalog::tree(&release).unwrap();
        let graph = WeaponGraph::new(&data, "Witch").unwrap();
        let routes = WeaponRoutes::new(
            &graph,
            Budget {
                shared_pool: 5,
                per_set_cap: 2,
            },
        )
        .unwrap()
        .assign("4739", Some(Scope::Set1), &graph)
        .unwrap();
        let first = Points::scoped(&routes, Set::I);
        let second = Points::scoped(&routes, Set::II);
        assert_eq!(first.main.summary(), "1/5 planned");
        assert_eq!(second.main.summary(), "0/5 planned");
        assert_eq!(first.sets[0].summary(), "1/2 planned");
        assert_eq!(first.sets[1].value(), "2");
        assert_eq!(first.sets, second.sets);
        assert_eq!(first.ascendancy.summary(), "Not recorded");
    }
}
