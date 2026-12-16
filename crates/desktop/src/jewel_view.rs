use crate::{content, heading, label, scrolled, vertical, workspace_view::Controller};
use gtk::prelude::*;
use gtk4 as gtk;
use passives::{
    jewels::{Effect, Jewel, JewelContext, Jewels, Rarity, Roll, SAPPHIRE_ID},
    weapon_sets::{Scope, WeaponRoutes},
};
use std::{
    cell::{Cell, RefCell},
    rc::Rc,
};
type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;
fn name(e: Effect) -> &'static str {
    match e {
        Effect::PresenceArea => "Presence area",
        Effect::FreezeBuildup => "Freeze buildup",
        Effect::MaximumEnergyShield => "Maximum Energy Shield",
        Effect::PlayerCastSpeed => "Player cast speed",
        Effect::MinionDamage => "Minion damage",
        Effect::MinionAttackSpeed => "Minion attack speed",
        Effect::MinionCastSpeed => "Minion cast speed",
    }
}
pub fn page(ctrl: Controller, class: &str) -> gtk::ScrolledWindow {
    let b = content();
    b.append(&heading("Sapphire jewels"));
    b.append(&label("Only a shared, allocated ordinary jewel socket can hold one of these Sapphires. Record exact rolled values. No cluster, unique or corruption effect is inferred."));
    let start = gtk::Button::with_label("Open verified Sapphire editor");
    let status = label("Enable a scoped route and allocate a shared jewel socket first.");
    status.add_css_class("planner-note");
    b.append(&start);
    b.append(&status);
    let editor_host = vertical(6);
    b.append(&editor_host);
    let (class, down) = (class.to_owned(), editor_host.downgrade());
    start.connect_clicked(move |_| {
        let Some(host) = down.upgrade() else { return };
        if ctrl.snapshot().weapon_scope.is_none() {
            status.set_text("Enable a scoped route first.");
            return;
        }
        match JewelContext::open(ctrl.release(), &class) {
            Ok(ctx) => {
                while let Some(w) = host.first_child() {
                    host.remove(&w);
                }
                host.append(&editor(ctrl.clone(), Rc::new(ctx), status.clone()));
            }
            Err(e) => status.set_text(&e.to_string()),
        }
    });
    scrolled(&b)
}
fn editor(ctrl: Controller, ctx: Rc<JewelContext>, status: gtk::Label) -> gtk::Box {
    let b = vertical(7);
    let picker = gtk::DropDown::from_strings(&[]);
    picker.set_hexpand(true);
    picker.update_property(&[gtk::accessible::Property::Label("Allocated shared socket")]);
    let rarity = gtk::DropDown::from_strings(&["Magic", "Rare"]);
    let row = gtk::Box::new(gtk::Orientation::Horizontal, 7);
    row.append(&label("Socket"));
    row.append(&picker);
    row.append(&label("Jewel rarity"));
    row.append(&rarity);
    b.append(&row);
    let rows = vertical(5);
    b.append(&rows);
    let result = vertical(4);
    let total = gtk::Expander::new(Some("Exact effects from allocated jewels"));
    total.set_child(Some(&result));
    b.append(&total);
    let button = gtk::Box::new(gtk::Orientation::Horizontal, 7);
    let apply = gtk::Button::with_label("Save Sapphire in selected socket");
    let remove = gtk::Button::with_label("Remove jewel from selected socket");
    button.append(&apply);
    button.append(&remove);
    b.append(&button);
    let available = Rc::new(RefCell::new(Vec::<String>::new()));
    let fields = Rc::new(RefCell::new(Vec::<(
        &'static str,
        gtk::CheckButton,
        gtk::SpinButton,
    )>::new()));
    let guard = Rc::new(Cell::new(false));
    let refresh: Rc<dyn Fn()> = {
        let (p, r, total, s, apply, remove, st, c, ctx, ids, forms, busy) = (
            picker.downgrade(),
            rarity.downgrade(),
            result.downgrade(),
            rows.downgrade(),
            apply.downgrade(),
            remove.downgrade(),
            status.downgrade(),
            ctrl.clone(),
            ctx.clone(),
            available.clone(),
            fields.clone(),
            guard.clone(),
        );
        Rc::new(move || {
            let (Some(p), Some(r), Some(t), Some(s), Some(apply), Some(remove), Some(st)) = (
                p.upgrade(),
                r.upgrade(),
                total.upgrade(),
                s.upgrade(),
                apply.upgrade(),
                remove.upgrade(),
                st.upgrade(),
            ) else {
                return;
            };
            let result = (|| -> Result<()> {
                let base = c.snapshot();
                let route = WeaponRoutes::from_json(
                    base.weapon_scope.as_ref().ok_or("No saved scoped route.")?,
                    ctx.graph(),
                )?;
                let jewels = base
                    .jewels
                    .as_ref()
                    .map(|j| Jewels::from_json(j, &ctx, &route))
                    .transpose()?
                    .unwrap_or_default();
                let saved = ids.borrow().get(p.selected() as usize).cloned();
                let sockets = route
                    .allocated(Scope::Shared)
                    .iter()
                    .filter(|id| ctx.is_ordinary_socket(id))
                    .cloned()
                    .collect::<Vec<_>>();
                let state = saved
                    .and_then(|id| sockets.iter().position(|x| *x == id))
                    .unwrap_or(0);
                if sockets != *ids.borrow() {
                    busy.set(true);
                    p.set_model(Some(&gtk::StringList::new(
                        &sockets.iter().map(String::as_str).collect::<Vec<_>>(),
                    )));
                    p.set_selected(if sockets.is_empty() {
                        gtk::INVALID_LIST_POSITION
                    } else {
                        state as u32
                    });
                    busy.set(false);
                    ids.replace(sockets);
                }
                let location = ids.borrow().get(p.selected() as usize).cloned();
                let live = location.as_deref().and_then(|id| jewels.socketed().get(id));
                apply.set_sensitive(location.is_some());
                remove.set_sensitive(live.is_some());
                r.set_selected(if live.is_some_and(|j| j.rarity() == Rarity::Rare) {
                    1
                } else {
                    0
                });
                while let Some(w) = s.first_child() {
                    s.remove(&w);
                }
                while let Some(w) = t.first_child() {
                    t.remove(&w);
                }
                forms.borrow_mut().clear();
                if let Some(id) = location {
                    st.set_text(&format!("Selected shared socket #{id}."));
                    for a in ctx.affixes() {
                        let row = gtk::Box::new(gtk::Orientation::Horizontal, 6);
                        let title = a
                            .effects
                            .iter()
                            .map(|&e| name(e))
                            .collect::<Vec<_>>()
                            .join(" and ");
                        let check = gtk::CheckButton::with_label(&format!(
                            "{title} · {:?} · {}–{}%",
                            a.side, a.min, a.max
                        ));
                        let spin =
                            gtk::SpinButton::with_range(f64::from(a.min), f64::from(a.max), 1.);
                        spin.set_numeric(true);
                        spin.update_property(&[gtk::accessible::Property::Label(&format!(
                            "{title} exact roll"
                        ))]);
                        if let Some(old) = live.and_then(|j| j.mods().iter().find(|f| f.id == a.id))
                        {
                            check.set_active(true);
                            spin.set_value(f64::from(old.roll));
                        }
                        row.append(&check);
                        row.append(&spin);
                        s.append(&row);
                        forms.borrow_mut().push((a.id, check, spin));
                    }
                } else {
                    st.set_text("No ordinary socket is allocated in the shared route.");
                }
                let effects = jewels.effects(&ctx, &route)?;
                for e in effects.traces {
                    t.append(&label(&format!(
                        "#{} · {}: +{}% increased {} · {}",
                        e.socket,
                        e.affix_id,
                        e.increased_pct,
                        name(e.effect),
                        e.raw_stat_id
                    )));
                }
                if effects.increased_pct.is_empty() {
                    t.append(&label("No verified jewel effects saved."));
                }
                Ok(())
            })();
            if let Err(e) = result {
                st.set_text(&e.to_string());
                apply.set_sensitive(false);
                remove.set_sensitive(false);
            }
        })
    };
    {
        let (r, g) = (refresh.clone(), guard.clone());
        picker.connect_selected_notify(move |_| {
            if !g.get() {
                r();
            }
        });
    }
    for (button, clear) in [(apply, false), (remove, true)] {
        let (c, p, ids, ctx, fields, refresh, status, rarity) = (
            ctrl.clone(),
            picker.clone(),
            available.clone(),
            ctx.clone(),
            fields.clone(),
            refresh.clone(),
            status.clone(),
            rarity.clone(),
        );
        button.connect_clicked(move |_| {
            let Some(id) = ids.borrow().get(p.selected() as usize).cloned() else {
                return;
            };
            let proposal = (|| -> Result<Option<Jewel>> {
                if clear {
                    return Ok(None);
                }
                let roll = fields
                    .borrow()
                    .iter()
                    .filter(|(_, r, _)| r.is_active())
                    .map(|(id, _, v)| {
                        v.update();
                        Roll {
                            id: (*id).to_owned(),
                            roll: v.value_as_int() as u16,
                        }
                    })
                    .collect::<Vec<_>>();
                let r = if rarity.selected() == 1 {
                    Rarity::Rare
                } else {
                    Rarity::Magic
                };
                Ok(Some(Jewel::new(SAPPHIRE_ID, r, roll)?))
            })();
            let update = proposal.and_then(|planned| {
                c.edit(|w, _| {
                    let route = WeaponRoutes::from_json(
                        w.weapon_scope.as_ref().ok_or("No saved scoped route")?,
                        ctx.graph(),
                    )?;
                    let current = w
                        .jewels
                        .as_ref()
                        .map(|j| Jewels::from_json(j, &ctx, &route))
                        .transpose()?
                        .unwrap_or_default();
                    let next = current.equip(&id, planned, &ctx, &route)?;
                    w.jewels = (!next.socketed().is_empty()).then(|| next.to_json());
                    Ok(())
                })
            });
            match update {
                Ok(()) => {
                    refresh();
                    status.set_text("Jewel saved. Only its verified allocated effects are shown.");
                }
                Err(e) => status.set_text(&e.to_string()),
            }
        });
    }
    b.connect_map({
        let r = refresh.clone();
        move |_| r()
    });
    refresh();
    b
}
