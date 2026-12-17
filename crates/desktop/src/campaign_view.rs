use crate::{content, heading, label, scrolled, vertical};
use builds::{Build, Store};
use calc::campaign::{self, State};
use gtk::prelude::*;
use gtk4 as gtk;
use serde_json::Value;
use std::{
    cell::{Cell, RefCell},
    rc::Rc,
};

pub type Changed = Rc<dyn Fn(&Value)>;
fn styled(s: &str, c: &str) -> gtk::Label {
    let l = label(s);
    l.add_css_class(c);
    l
}
pub fn loaded(store: &Store, build: &Build) -> Result<(i64, Value), Box<dyn std::error::Error>> {
    match store.load_campaign(build.id)? {
        Some(v) => Ok(v),
        None => Ok((0, campaign::empty(&Store::campaign_id(build.id))?)),
    }
}
pub fn can_edit(build: &Build) -> bool {
    build.id >= 0 && !build.is_reference() && !build.archived
}
pub fn page(
    store: Rc<Store>,
    build: Build,
    persistent: bool,
    level: Rc<dyn Fn() -> Option<u16>>,
    changed: Changed,
) -> gtk::ScrolledWindow {
    let b = content();
    b.append(&heading("Campaign rewards"));
    b.append(&styled("Only recorded claims apply. Character level, quest ring highlights and reference builds do not prove which rewards you picked.","planner-note"));
    if build.is_reference() {
        b.append(&label(
            "This imported reference is not linked to an in-game character.",
        ));
        return scrolled(&b);
    }
    let is_active = persistent && can_edit(&build);
    if !is_active {
        b.append(&styled(
            "This view does not write campaign claims. Open an editable build.",
            "planner-note",
        ));
    }
    let (version, start) = match loaded(&store, &build) {
        Ok(x) => x,
        Err(e) => {
            b.append(&styled(
                &format!("Saved claims not loaded: {e}. Original left unchanged."),
                "build-error",
            ));
            return scrolled(&b);
        }
    };
    let rev = Rc::new(Cell::new(version));
    let state = Rc::new(RefCell::new(start));
    let count = styled("", "kicker");
    b.append(&count);
    let status = styled("", "planner-note");
    b.append(&status);
    let benefits = styled("", "plan-ice");
    b.append(&benefits);
    let points = styled("", "planner-note");
    b.append(&points);
    let summarize: Rc<dyn Fn()> = {
        let (s, k, m, p) = (
            state.clone(),
            count.downgrade(),
            benefits.downgrade(),
            points.downgrade(),
        );
        Rc::new(move || {
            let (Some(k), Some(m), Some(p)) = (k.upgrade(), m.upgrade(), p.upgrade()) else {
                return;
            };
            let Ok(r) = campaign::evaluate(&s.borrow()) else {
                return;
            };
            let active = r
                .rows
                .iter()
                .filter(|x| matches!(x.state, State::Claimed(_)))
                .count();
            let missing = r.rows.iter().filter(|x| x.state == State::Unknown).count();
            k.set_text(&format!("{active} claimed · {missing} not recorded"));
            let t = r.totals;
            let [st, dx, it] = t.attributes;
            let [f, c, l, z] = t.resistances;
            let mut shown = format!(
                "Confirmed: {:+} Spirit · {st:+} Str · {dx:+} Dex · {it:+} Int · {f:+}% Fire · {c:+}% Cold · {l:+}% Lightning · {z:+}% Chaos",
                t.spirit
            );
            for (value, units, name) in [
                (t.maximum_life_flat, "", "maximum Life"),
                (t.maximum_life_increased, "%", "increased maximum Life"),
                (t.maximum_mana_increased, "%", "increased maximum Mana"),
                (
                    t.mana_regeneration_increased,
                    "%",
                    "increased Mana Regeneration Rate",
                ),
            ] {
                if value != 0 {
                    shown.push_str(&format!(" · {value:+}{units} {name}"));
                }
            }
            m.set_text(&shown);
            let q = t.campaign_weapon_set_points + t.expedition_weapon_set_points;
            if let Some(b) = level().and_then(|l| r.budget(l).ok()) {
                p.set_text(&format!("{} confirmed shared passive points ({} from level + {q} recorded rewards). Up to {} points can be assigned per weapon set, not in addition. {} catalogued points still unconfirmed.",b.shared_tree_points,b.level_points,b.per_weapon_set_limit,b.unknown_weapon_set_points));
            } else {
                p.set_text(&format!("{q} confirmed reward points. Record a character level to include level points. {} catalogued reward points remain unconfirmed.",r.unknown_weapon_set_points));
            }
        })
    };
    b.connect_map({
        let s = summarize.clone();
        move |_| s()
    });
    summarize();
    let defs = campaign::catalog()["rows"]
        .as_array()
        .expect("pinned campaign rows");
    let report = campaign::evaluate(&state.borrow()).expect("validated campaign");
    let mut groups = std::collections::BTreeMap::<u8, gtk::Box>::new();
    for r in &report.rows {
        let v = groups.entry(r.chapter).or_insert_with(|| vertical(8));
        let Some(def) = defs.iter().find(|x| x["id"] == r.id) else {
            continue;
        };
        let opts = def["options"].as_array().expect("validated choices");
        let choices = opts
            .iter()
            .filter_map(|x| {
                Some((
                    x["id"].as_str()?,
                    x["label"].as_str()?,
                    x["unmodeled"].as_bool().unwrap_or(true),
                ))
            })
            .collect::<Vec<_>>();
        let mut names = vec!["Not recorded".to_owned(), "Not claimed".to_owned()];
        names.extend(choices.iter().map(|(_, name, unmodeled)| {
            if *unmodeled {
                format!("Claimed: {name} (effect not modeled)")
            } else {
                format!("Claimed: {name}")
            }
        }));
        let f = vertical(6);
        f.add_css_class("plan-card");
        f.append(&styled(r.name, "title-3"));
        f.append(&styled(r.location, "planner-note"));
        let select =
            gtk::DropDown::from_strings(&names.iter().map(String::as_str).collect::<Vec<_>>());
        select.update_property(&[gtk::accessible::Property::Label(r.name)]);
        let start = match r.state {
            State::Unknown => 0,
            State::Unclaimed => 1,
            State::Claimed(id) => choices
                .iter()
                .position(|(c, _, _)| *c == id)
                .map_or(0, |i| i + 2),
        };
        select.set_selected(start as u32);
        select.set_sensitive(is_active);
        f.append(&select);
        let source = styled("", "planner-note");
        let refresh_source =
            |url: Option<&str>| url.map(|u| format!("Evidence: {u}")).unwrap_or_default();
        source.set_text(&refresh_source(r.evidence_url));
        source.set_selectable(true);
        f.append(&source);
        if is_active {
            let (s, db, build, rev, source, status, summarize, changed) = (
                state.clone(),
                store.clone(),
                build.clone(),
                rev.clone(),
                source.clone(),
                status.clone(),
                summarize.clone(),
                changed.clone(),
            );
            let k = r.id;
            let previous = Cell::new(start as u32);
            let loading = Cell::new(false);
            select.connect_selected_notify(move |q| {
                if loading.get() {
                    return;
                }
                let chosen = match q.selected() {
                    0 => State::Unknown,
                    1 => State::Unclaimed,
                    i => {
                        let Some((c, _, _)) = choices.get((i - 2) as usize) else {
                            return;
                        };
                        State::Claimed(c)
                    }
                };
                let result = (|| -> Result<(), Box<dyn std::error::Error>> {
                    let proposal = campaign::set(&s.borrow(), k, chosen)?;
                    let next = db.save_campaign(&build, rev.get(), &proposal)?;
                    rev.set(next);
                    s.replace(proposal);
                    Ok(())
                })();
                match result {
                    Ok(()) => {
                        previous.set(q.selected());
                        status.set_text("Claim saved for this build.");
                        if let Ok(r) = campaign::evaluate(&s.borrow()) {
                            source.set_text(&refresh_source(
                                r.rows
                                    .iter()
                                    .find(|r| r.id == k)
                                    .and_then(|r| r.evidence_url),
                            ));
                        }
                        summarize();
                        changed(&s.borrow());
                    }
                    Err(e) => {
                        status.set_text(&format!("Not saved: {e}"));
                        loading.set(true);
                        q.set_selected(previous.get());
                        loading.set(false);
                    }
                }
            });
        }
        v.append(&f);
    }
    for (chapter, box_) in groups {
        let text = match chapter {
            5 => "Interludes".into(),
            6 => "Maps and Expedition".into(),
            n => format!("Act {n}"),
        };
        let gate = gtk::Expander::new(Some(&text));
        gate.set_child(Some(&box_));
        if chapter == 1 {
            gate.set_expanded(true);
        }
        b.append(&gate);
    }
    scrolled(&b)
}
