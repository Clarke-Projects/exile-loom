//! Shared native companion card for Overview and Skill Gems. All validation
//! and numerical projection live in builds::drafts::equipped_companion.
use super::*;
use builds::drafts::equipped_companion::{Grant, Plan};
use serde_json::{Value, json};

fn grants(ctrl: &Controller, catalog: &Catalog<'_>) -> Vec<Grant> {
    let Ok(tree) = ctrl.tree_data() else {
        return vec![];
    };
    let Ok(route) = ctrl.ordinary() else {
        return vec![];
    };
    Grant::allocated(&tree, &ctrl.class, &ctrl.ascendancy, &route, catalog)
}

pub(super) fn append(
    board: &gtk::Box,
    ctrl: &Controller,
    draft: &Workspace,
    catalog: &Catalog<'_>,
) {
    let grants = grants(ctrl, catalog);
    for row in draft.companion_views(&grants, catalog) {
        let Some(owner) = row["owner"].as_str() else {
            continue;
        };
        let card = ui::card("skill-browser-calc");
        card.set_widget_name("equipped-companion-card");
        let name = catalog
            .gem_label(owner, false)
            .unwrap_or_else(|| owner.into());
        card.append(&ui::title(&format!("{name} · Separate companion")));
        card.append(&note("Own recorded equipment targets and socketed skills. No ordinary player skill slot or player gear substitution."));
        if row["allocated"] != true {
            card.append(&note("Saved plan is dormant: the exact class grant is not allocated or not verified in this source."));
        } else if row["plan"].is_null() {
            card.append(&note("Record the companion's actual rank, equipment targets and socketed active gems. Unverified socket capacity is not inferred."));
        } else if let Some(error) = row["error"].as_str() {
            card.append(&note(error));
        } else {
            let report = &row["reference"];
            if let Some(a) = report["known_intrinsic_attributes"]
                .as_array()
                .filter(|a| a.len() == 3)
            {
                card.append(&note(&format!(
                    "Known intrinsic attributes: STR {} · DEX {} · INT {}",
                    a[0], a[1], a[2]
                )));
            }
            if let Some(level) = report["actor_level"].as_u64() {
                card.append(&note(&format!(
                    "Actor level {level} · recorded owner rank {}",
                    report["recorded_owner_rank"]
                )));
            }
            card.append(&note(&format!(
                "Intrinsic elemental resistance bonus +{}%",
                report["elemental_resistance_bonus"]
            )));
            for (key, label) in [("main", "Main hand"), ("off", "Off hand")] {
                if let Some(id) = row["plan"][key].as_str() {
                    let name = catalog
                        .entry(catalog::Module::Bases, id)
                        .or_else(|| catalog.entry(catalog::Module::Uniques, id))
                        .map(|e| e.name)
                        .unwrap_or_else(|| id.into());
                    card.append(&note(&format!(
                        "{label}: {name} (planned identity, rolls unrecorded)"
                    )));
                }
            }
            for (key, label) in [
                ("helmet", "Helmet"),
                ("body", "Body armour"),
                ("gloves", "Gloves"),
                ("boots", "Boots"),
            ] {
                if let Some(id) = row["plan"]["armour"][key].as_str() {
                    let name = catalog
                        .entry(catalog::Module::Bases, id)
                        .or_else(|| catalog.entry(catalog::Module::Uniques, id))
                        .map(|e| e.name)
                        .unwrap_or_else(|| id.into());
                    card.append(&note(&format!(
                        "{label}: {name} (planned identity, rolls unrecorded)"
                    )));
                }
            }
            for s in row["plan"]["skills"].as_array().into_iter().flatten() {
                let id = s["gem_id"].as_str().unwrap_or_default();
                let name = catalog.gem_label(id, false).unwrap_or_else(|| id.into());
                card.append(&note(&format!("{} · rank {}", name, s["rank"])));
            }
            for skill in report["socketed_skill_references"]
                .as_array()
                .into_iter()
                .flatten()
            {
                let name = skill["gem_id"]
                    .as_str()
                    .and_then(|id| catalog.gem_label(id, false))
                    .unwrap_or_else(|| "Socketed skill".into());
                let reference = &skill["weapon_base_reference"];
                if reference["status"] == "verified_base_reference" {
                    for part in reference["parts"].as_array().into_iter().flatten() {
                        if let (Some(lo), Some(hi)) = (
                            part["physical_weapon_base_contribution"][0].as_f64(),
                            part["physical_weapon_base_contribution"][1].as_f64(),
                        ) {
                            card.append(&note(&format!("{name} · {}: {:.2}–{:.2} bare weapon-base Physical contribution (pre-conversion)",part["label"].as_str().unwrap_or("Hit"),lo,hi)));
                        }
                    }
                } else if let Some(reason) = reference["reason"].as_str() {
                    card.append(&note(&format!("{name}: {reason}")));
                }
            }
            card.append(&note("No full attributes, socket capacity or final damage estimate until their inputs and recipient rules are verified."));
        }
        let status = note("");
        if row["allocated"] == true {
            let edit = gtk::Button::with_label("Edit companion plan");
            edit.set_widget_name("equipped-companion-edit");
            let (c, id) = (ctrl.clone(), owner.to_owned());
            edit.connect_clicked(move |b| {
                if let Some(host) = b.root().and_downcast::<gtk::Window>() {
                    editor(&host, c.clone(), id.clone());
                }
            });
            card.append(&edit);
        }
        if !row["plan"].is_null() {
            let clear = gtk::Button::with_label("Clear recorded companion plan");
            clear.set_widget_name("equipped-companion-clear");
            let (c, id, message) = (ctrl.clone(), owner.to_owned(), status.clone());
            clear.connect_clicked(move |_| {
                if let Err(e) = c.edit(|w, _| {
                    if w.clear_companion_plan(&id) {
                        Ok(())
                    } else {
                        Err("No recorded plan.".into())
                    }
                }) {
                    message.set_text(&e.to_string());
                }
            });
            card.append(&clear);
        }
        card.append(&status);
        board.append(&card);
    }
}

fn dropdown(
    rows: &[Value],
    existing: Option<&str>,
    allow_none: bool,
) -> (gtk::DropDown, Vec<Value>) {
    let mut list = Vec::new();
    if allow_none {
        list.push(json!({"id":null,"name":"None recorded"}));
    }
    list.extend_from_slice(rows);
    if let Some(id) = existing
        && !list.iter().any(|r| r["id"] == id)
    {
        list.push(json!({"id":id,"name":format!("Unavailable saved identity: {id}")}));
    }
    let names = list
        .iter()
        .map(|r| r["name"].as_str().unwrap_or_default())
        .collect::<Vec<_>>();
    let select = gtk::DropDown::from_strings(&names);
    select.set_enable_search(true);
    let pos = existing.and_then(|id| list.iter().position(|r| r["id"] == id));
    select.set_selected(pos.map(|n| n as u32).unwrap_or(if allow_none {
        0
    } else {
        gtk::INVALID_LIST_POSITION
    }));
    (select, list)
}

fn render_skill_rows(box_: &gtk::Box, skills: &Rc<RefCell<Vec<Value>>>, ctrl: &Controller) {
    while let Some(w) = box_.first_child() {
        box_.remove(&w);
    }
    let cat = Catalog::new(ctrl.release());
    for (index, row) in skills.borrow().iter().enumerate() {
        let line = gtk::Box::new(gtk::Orientation::Horizontal, 6);
        let id = row["gem_id"].as_str().unwrap_or_default();
        let name = cat.gem_label(id, false).unwrap_or_else(|| id.into());
        let text = note(&format!("{name} · rank {}", row["rank"]));
        text.set_hexpand(true);
        line.append(&text);
        let remove = gtk::Button::with_label("Remove");
        let (weak_box, skills, c) = (box_.downgrade(), skills.clone(), ctrl.clone());
        remove.connect_clicked(move |_| {
            if index < skills.borrow().len() {
                skills.borrow_mut().remove(index);
            }
            if let Some(b) = weak_box.upgrade() {
                render_skill_rows(&b, &skills, &c);
            }
        });
        line.append(&remove);
        box_.append(&line);
    }
}
fn editor(host: &gtk::Window, ctrl: Controller, owner: String) {
    let cat = Catalog::new(ctrl.release());
    let Some(grant) = grants(&ctrl, &cat).into_iter().find(|g| g.owner() == owner) else {
        return;
    };
    let w = ctrl.snapshot();
    let existing = w
        .companion_plans()
        .iter()
        .find(|p| p.owner() == owner)
        .cloned();
    let dialog = gtk::Window::builder()
        .transient_for(host)
        .modal(true)
        .title("Separate companion plan")
        .default_width(550)
        .default_height(610)
        .build();
    dialog.set_widget_name("equipped-companion-editor");
    dialog.add_css_class("planner-app");
    let scroll = gtk::ScrolledWindow::builder()
        .hscrollbar_policy(gtk::PolicyType::Never)
        .vscrollbar_policy(gtk::PolicyType::Automatic)
        .build();
    let body = content();
    body.append(&heading("Separate companion plan"));
    body.append(&note("Record source-verified equipment identities and active gem ranks. No companion equipment or socket count is invented."));
    let rank = gtk::Entry::builder()
        .placeholder_text("Recorded owner rank (1–40)")
        .build();
    rank.set_widget_name("equipped-companion-owner-rank");
    if let Some(p) = &existing {
        rank.set_text(&p.owner_rank().to_string());
    }
    body.append(&label("Recorded owner rank"));
    body.append(&rank);
    let status = note("");
    let main = grant.weapon_choices(loadout::Slot::MainHand, "", &cat);
    let off = grant.weapon_choices(loadout::Slot::OffHand, "", &cat);
    let active = grant.skill_choices("", &cat);
    let (main, off, active) = match (main, off, active) {
        (Ok(m), Ok(o), Ok(a)) => (m, o, a),
        _ => {
            body.append(&note("Current companion catalog choices unavailable."));
            scroll.set_child(Some(&body));
            dialog.set_child(Some(&scroll));
            dialog.present();
            return;
        }
    };
    let (main, main_rows) = dropdown(
        &main,
        existing
            .as_ref()
            .and_then(|p| p.weapon(loadout::Slot::MainHand)),
        true,
    );
    main.set_widget_name("equipped-companion-main");
    body.append(&label("Main hand target"));
    body.append(&main);
    let (off, off_rows) = dropdown(
        &off,
        existing
            .as_ref()
            .and_then(|p| p.weapon(loadout::Slot::OffHand)),
        true,
    );
    off.set_widget_name("equipped-companion-off");
    body.append(&label("Off hand target"));
    body.append(&off);
    let mut armour = Vec::new();
    for slot in grant.armour_slots() {
        let rows = match grant.equipment_choices(slot, "", &cat) {
            Ok(rows) => rows,
            Err(e) => {
                body.append(&note(&e.to_string()));
                scroll.set_child(Some(&body));
                dialog.set_child(Some(&scroll));
                dialog.present();
                return;
            }
        };
        let (select, rows) = dropdown(
            &rows,
            existing.as_ref().and_then(|p| p.equipment(slot)),
            true,
        );
        select.set_widget_name(&format!("equipped-companion-{}", slot.key()));
        body.append(&label(match slot {
            loadout::Slot::Helmet => "Helmet target",
            loadout::Slot::Body => "Body armour target",
            loadout::Slot::Gloves => "Gloves target",
            loadout::Slot::Boots => "Boots target",
            _ => unreachable!(),
        }));
        body.append(&select);
        armour.push((slot, select, rows));
    }
    let skills = Rc::new(RefCell::new(
        existing
            .as_ref()
            .map(|p| {
                p.to_json()["skills"]
                    .as_array()
                    .cloned()
                    .unwrap_or_default()
            })
            .unwrap_or_default(),
    ));
    let skill_box = vertical(6);
    body.append(&label("Recorded socketed active skills"));
    body.append(&skill_box);
    render_skill_rows(&skill_box, &skills, &ctrl);
    let (select, active_rows) = dropdown(&active, None, false);
    select.set_widget_name("equipped-companion-skill");
    let skill_rank = gtk::SpinButton::with_range(1., 20., 1.);
    skill_rank.set_widget_name("equipped-companion-skill-rank");
    let add = gtk::Button::with_label("Add recorded gem");
    add.set_widget_name("equipped-companion-add-skill");
    add.set_sensitive(false);
    let active_rows = Rc::new(active_rows);
    {
        let (rows, level, button) = (active_rows.clone(), skill_rank.clone(), add.clone());
        select.connect_selected_notify(move |d| {
            let row = rows.get(d.selected() as usize);
            button.set_sensitive(row.is_some());
            if let Some(row) = row {
                let min = row["minimum_rank"].as_u64().unwrap_or(1) as f64;
                let max = row["max_rank"].as_u64().unwrap_or(20) as f64;
                level.set_range(min, max);
                level.set_value(min);
            }
        });
    }
    {
        let (rows, select, rank, list, box_, status, c) = (
            active_rows,
            select.clone(),
            skill_rank.clone(),
            skills.clone(),
            skill_box.clone(),
            status.clone(),
            ctrl.clone(),
        );
        add.connect_clicked(move |_| {
            let Some(id) = rows
                .get(select.selected() as usize)
                .and_then(|v| v["id"].as_str())
            else {
                return;
            };
            rank.update();
            if list.borrow().iter().any(|v| v["gem_id"] == id) {
                status.set_text("This exact active gem is already in the recorded list.");
                return;
            }
            list.borrow_mut()
                .push(json!({"gem_id":id,"rank":rank.value_as_int()}));
            render_skill_rows(&box_, &list, &c);
            status.set_text("");
        });
    }
    body.append(&select);
    body.append(&skill_rank);
    body.append(&add);
    let save = gtk::Button::with_label("Save companion plan");
    save.set_widget_name("equipped-companion-save");
    save.add_css_class("suggested-action");
    let d = dialog.downgrade();
    // Reject stale editor instead of overwriting concurrent saved edits.
    let original = existing.as_ref().map(Plan::to_json);
    let message = status.clone();
    save.connect_clicked(move|_|{
        let Ok(n)=rank.text().trim().parse::<u8>()else{message.set_text("Enter the recorded owner rank.");return};
        let item=|rows:&[Value],select:&gtk::DropDown|rows.get(select.selected() as usize).map(|v|v["id"].clone()).unwrap_or(Value::Null);
        let mut value=json!({"owner":owner,"owner_rank":n,"main":item(&main_rows,&main),"off":item(&off_rows,&off),"skills":&*skills.borrow()});
        let selected_armour = armour.iter().filter_map(|(slot,select,rows)|{
            let v=item(rows,select);
            (!v.is_null()).then(||(slot.key().to_owned(),v))
        }).collect::<serde_json::Map<String,Value>>();
        // A dormant newer record must not silently lose armour during rollback.
        if armour.is_empty() && original.as_ref().is_some_and(|v| v.get("armour").is_some()) {
            message.set_text("This older source cannot edit the saved companion armour. Restore its source or clear the plan.");
            return;
        }
        if !selected_armour.is_empty() { value["armour"]=Value::Object(selected_armour); }
        let result=ctrl.edit(|w,cat|{
            if w.companion_plans().iter().find(|p|p.owner()==owner).map(Plan::to_json)!=original{
                return Err("The companion plan changed while this editor was open. Reopen it.".into());
            }
            let proof=grants(&ctrl,cat).into_iter().find(|g|g.owner()==owner).ok_or("Allocate the exact companion grant first.")?;
            w.set_companion_plan(&proof,&value,cat)
        });
        match result{Ok(())=>if let Some(d)=d.upgrade(){d.close()},Err(e)=>message.set_text(&e.to_string())}
    });
    body.append(&status);
    body.append(&save);
    scroll.set_child(Some(&body));
    dialog.set_child(Some(&scroll));
    dialog.present();
}
