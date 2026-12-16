use crate::{content, heading, label, scrolled, vertical};
use gtk::prelude::*;
use gtk4 as gtk;
use serde_json::Value;
use sockets::{Catalog, ITEMS, Item, Sheet, Socket, effect, read_catalog, validate};
use std::cell::{Cell, RefCell};

use std::path::{Path, PathBuf};
use std::rc::Rc;

const AUGMENTS: &[(&str, &str, &[u8])] = &[
    (
        "RuneEnhance",
        "Iron Rune",
        include_bytes!("../../../assets/augments/6c7bf6487abba93628ed.webp"),
    ),
    (
        "RuneEnhanceGreater",
        "Greater Iron Rune",
        include_bytes!("../../../assets/augments/875b99aaf5ae7f468f24.webp"),
    ),
    (
        "RuneColdGreater",
        "Greater Glacial Rune",
        include_bytes!("../../../assets/augments/64f4210a419d938d7180.webp"),
    ),
    (
        "RuneFireGreater",
        "Greater Desert Rune",
        include_bytes!("../../../assets/augments/d702f5acadd7d5aae1b5.webp"),
    ),
    (
        "TalismanSpecial7",
        "Idol of Ralakesh",
        include_bytes!("../../../assets/augments/f847192382d8e9147d85.webp"),
    ),
    (
        "TalismanMonkey",
        "Primate Idol",
        include_bytes!("../../../assets/augments/22be0b58deaffbe8d054.webp"),
    ),
    (
        "TalismanRabbit",
        "Rabbit Idol",
        include_bytes!("../../../assets/augments/6d3ef06dfe307a1704a0.webp"),
    ),
];

// Exact Ghazzy/Lollash reference IDs and order from the published Endgame export.
// These are filled observations, not the item's socket capacity.
const ARCHIVE: &[(Item, &[&str])] = &[
    (
        Item {
            slot: "head",
            name: "Dire Crown",
            category: "Helmet",
            worksheet_limit: 1,
        },
        &["TalismanSpecial7"],
    ),
    (
        Item {
            slot: "body",
            name: "Pain Shell",
            category: "Body Armour",
            worksheet_limit: 2,
        },
        &["RuneFireGreater", "RuneFireGreater"],
    ),
    (
        Item {
            slot: "gloves",
            name: "Spirit Hold",
            category: "Gloves",
            worksheet_limit: 1,
        },
        &["RuneColdGreater"],
    ),
    (
        Item {
            slot: "boots",
            name: "Bones of Ullr",
            category: "Boots",
            worksheet_limit: 1,
        },
        &["RuneColdGreater"],
    ),
    (
        Item {
            slot: "main",
            name: "Plague Gnarl",
            category: "Sceptre",
            worksheet_limit: 1,
        },
        &["TalismanMonkey"],
    ),
    (
        Item {
            slot: "off",
            name: "Fate Emblem",
            category: "Focus",
            worksheet_limit: 1,
        },
        &["RuneEnhanceGreater"],
    ),
];

fn config_path(build_id: i64) -> Option<PathBuf> {
    let base = gtk::glib::user_config_dir();
    base.is_absolute().then(|| {
        base.join("demon-magus").join(if build_id == 0 {
            "equipment-sockets-v1.json".into()
        } else {
            format!("equipment-sockets-build-{build_id}-v1.json")
        })
    })
}

fn load(path: &Path, catalog: &Catalog) -> Result<Option<Sheet>, String> {
    use std::io::Read;
    let metadata = match std::fs::metadata(path) {
        Ok(x) => x,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(e) => return Err(e.to_string()),
    };
    if !metadata.is_file() {
        return Err("Saved worksheet is not a regular file.".into());
    }
    let mut raw = Vec::new();
    std::fs::File::open(path)
        .map_err(|e| e.to_string())?
        .take(32_769)
        .read_to_end(&mut raw)
        .map_err(|e| e.to_string())?;
    if raw.len() > 32768 {
        return Err("Worksheet exceeds the format size limit".into());
    }
    let raw: Value = serde_json::from_slice(&raw).map_err(|e| e.to_string())?;
    sockets::decode(&raw, catalog).map(Some)
}
#[cfg(test)]
fn save(path: &Path, sheet: &Sheet) -> Result<(), String> {
    let dir = path.parent().ok_or("Missing worksheet location")?;
    std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    let temp = dir.join(format!(".equipment-sockets-{}.tmp", std::process::id()));
    let result = (|| {
        use std::io::Write;
        let mut f = std::fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&temp)?;
        f.write_all(&serde_json::to_vec_pretty(&sockets::encode(sheet))?)?;
        f.sync_all()?;
        std::fs::rename(&temp, path)
    })();
    if result.is_err() {
        let _ = std::fs::remove_file(temp);
    }
    result.map_err(|e| e.to_string())
}

fn item_picture(item: Item) -> Option<gtk::Picture> {
    let source: &[u8] = match item.name {
        "Bone Wand" => include_bytes!("../../../assets/equipment/2c5a98c410b8c981d107.webp"),
        "Clasped Sceptre" => include_bytes!("../../../assets/equipment/00dddf2b4533790490d5.webp"),
        "Ancestral Tiara" => include_bytes!("../../../assets/equipment/59cad737fc5f41431d71.webp"),
        "Sacramental Robe" => include_bytes!("../../../assets/equipment/5e405d1427822440850b.webp"),
        "Sirenscale Gloves" => {
            include_bytes!("../../../assets/equipment/bde5ec2068f985974205.webp")
        }
        "Bones of Ullr" => include_bytes!("../../../assets/equipment/bc3e7fc5dcba61d67b00.webp"),
        "Plague Gnarl" => include_bytes!("../../../assets/equipment/1846f5cbd8a0aec14fca.webp"),
        "Fate Emblem" => include_bytes!("../../../assets/equipment/5abe80fc20b4d2f037c0.webp"),
        "Dire Crown" => include_bytes!("../../../assets/equipment/3522e5c6002173c29393.webp"),
        "Pain Shell" => include_bytes!("../../../assets/equipment/67dc346311250d67b58c.webp"),
        "Spirit Hold" => include_bytes!("../../../assets/equipment/99d035e3f654349238d3.webp"),
        _ => return None,
    };
    let bytes = gtk::glib::Bytes::from_static(source);
    let stream = gtk::gio::MemoryInputStream::from_bytes(&bytes);
    let pixels =
        gtk::gdk_pixbuf::Pixbuf::from_stream(&stream, None::<&gtk::gio::Cancellable>).ok()?;
    let image = gtk::Picture::for_paintable(&gtk::gdk::Texture::for_pixbuf(&pixels));
    image.set_size_request(58, 72);
    image.set_halign(gtk::Align::Start);
    image.set_alternative_text(Some(item.name));
    Some(image)
}

pub(super) fn socket_icon(id: &str, size: i32) -> Option<gtk::Picture> {
    let (_, name, art) = AUGMENTS.iter().find(|(k, _, _)| *k == id)?;
    let bytes = gtk::glib::Bytes::from_static(art);
    let stream = gtk::gio::MemoryInputStream::from_bytes(&bytes);
    let pixels =
        gtk::gdk_pixbuf::Pixbuf::from_stream(&stream, None::<&gtk::gio::Cancellable>).ok()?;
    let image = gtk::Picture::for_paintable(&gtk::gdk::Texture::for_pixbuf(&pixels));
    image.set_size_request(size, size);
    image.set_can_shrink(true);
    image.set_alternative_text(Some(name));
    image.set_tooltip_text(Some(name));
    Some(image)
}
fn row(item: Item, socket: &Socket, catalog: &Catalog) -> gtk::Box {
    let id = socket.id();
    let out = gtk::Box::new(gtk::Orientation::Horizontal, 10);
    if let Some(a) = id.and_then(|id| catalog.get(id)) {
        if let Some(img) = id.and_then(|id| socket_icon(id, 38)) {
            out.append(&img);
        }
        let text = vertical(2);
        text.append(&label(&a.name));
        for line in effect(item, a).unwrap_or_default() {
            text.append(&label(line));
        }
        out.append(&text);
    } else {
        let marker = gtk::DrawingArea::builder()
            .content_width(38)
            .content_height(38)
            .build();
        let unknown = matches!(socket, Socket::Unknown);
        marker.set_draw_func(move |_, ctx, w, h| {
            let (x, y) = (w as f64 / 2.0, h as f64 / 2.0);
            ctx.arc(x, y, 13.0, 0.0, std::f64::consts::TAU);
            ctx.set_source_rgba(0.73, 0.61, 0.39, 0.85);
            ctx.set_line_width(2.0);
            if unknown {
                ctx.set_dash(&[3.0, 3.0], 0.0);
            }
            let _ = ctx.stroke();
        });
        out.append(&marker);
        out.append(&label(if id.is_some() {
            "Augment not in the verified catalog"
        } else {
            if matches!(socket, Socket::Unknown) {
                "Socket present · contents not recorded"
            } else {
                "Empty socket"
            }
        }));
    }
    out
}

/// Show only evidence attached to the active model. Draft worksheet entries
/// and historical roadmap stages must never become socket placements here.
pub(super) fn roadmap_sockets(model: &Value, catalog: &Catalog) -> gtk::Box {
    let list = vertical(9);
    list.set_widget_name("roadmap-sockets");
    for &item in ITEMS {
        let Some(source) = model["items"]
            .as_array()
            .into_iter()
            .flatten()
            .find(|value| value["slot"] == item.slot)
        else {
            continue;
        };
        let row_box = gtk::Box::new(gtk::Orientation::Horizontal, 12);
        row_box.add_css_class("plan-card");
        if let Some(art) = item_picture(item) {
            row_box.append(&art);
        }
        let info = vertical(5);
        let title = label(source["name"].as_str().unwrap_or(item.name));
        title.add_css_class("title-3");
        info.append(&title);
        let applied = builds::socket_projection::slot_record(model, item.slot)
            .filter(|r| r["item"].as_str().is_some() && r["item"] == source["id"])
            .and_then(|r| {
                r["augment"]
                    .as_str()
                    .and_then(|id| id.strip_prefix("Metadata/Items/SoulCores/"))
                    .map(str::to_owned)
            });
        if let Some(augment) = applied {
            info.append(&label("Confirmed ordinary socket · applied to this build"));
            info.append(&row(item, &Socket::Filled(augment), catalog));
        } else if let Some(source) = source["sockets"].as_array() {
            if source.is_empty() {
                info.append(&label("Source records no sockets."));
            }
            for socket in source {
                match Socket::from_json(socket) {
                    Ok(socket) => info.append(&row(item, &socket, catalog)),
                    Err(_) => {
                        info.append(&label("Source socket details not in the native format."))
                    }
                }
            }
        } else {
            info.append(&label("Socket state not recorded."));
        }
        row_box.append(&info);
        list.append(&row_box);
    }
    list
}

fn replace_contents(box_: &gtk::Box) {
    while let Some(w) = box_.first_child() {
        box_.remove(&w);
    }
}

type Save = Rc<dyn Fn(&Sheet) -> Result<(), String>>;
fn update(
    save: &Save,
    sheet: &RefCell<Sheet>,
    catalog: &Catalog,
    slot: &str,
    proposed: Vec<Socket>,
) -> Result<(), String> {
    let mut next = sheet.borrow().clone();
    next.insert(slot.into(), proposed);
    validate(&next, catalog)?;
    save(&next)?;
    sheet.replace(next);
    Ok(())
}
pub fn page(
    release: &Path,
    build: &Value,
    store: Option<Rc<builds::Store>>,
    edit: Option<crate::gear_roll_editor::Edit>,
) -> gtk::Box {
    let b = content();
    b.append(&heading("Equipment"));
    b.append(&label(
        "Planned items, in-game captures, and a separate augment worksheet.",
    ));
    let Ok(data) = read_catalog(release) else {
        b.append(&label(
            "Pinned augment records are unavailable. Regenerate the verified dataset.",
        ));
        return b;
    };
    let data = Rc::new(data);
    let tabs = gtk::Notebook::new();
    tabs.set_vexpand(true);
    b.append(&tabs);
    let target = vertical(4);
    let sockets = Rc::new(RefCell::new(Sheet::new()));
    let saved = Rc::new(RefCell::new(build.clone()));
    let (book, lookup, active) = (sockets.clone(), data.clone(), saved.clone());
    let annotated: crate::armory::SocketPanel = Rc::new(move |slot| {
        let item = *ITEMS.iter().find(|i| i.slot == slot)?;
        let book = book.borrow();
        let contents = book.get(slot)?;
        let pane = vertical(4);
        let title = label("Recorded in this build’s socket worksheet");
        title.add_css_class("kicker");
        pane.append(&title);
        if contents.is_empty() {
            pane.append(&label("No sockets declared."));
        }
        for entry in contents {
            pane.append(&row(item, entry, &lookup));
        }
        let current = active.borrow();
        if let Some(record) = builds::socket_projection::slot_record(&current, slot) {
            let found = record["augment"]
                .as_str()
                .and_then(|id| id.strip_prefix("Metadata/Items/SoulCores/"));
            let matches = contents.len() == 1 && contents[0].id() == found;
            pane.append(&label(if matches{"This exact rune is applied to the planned calculations."}
                else{"The saved applied rune differs from the worksheet. Apply the updated worksheet or clear its saved effects."}));
        } else {
            pane.append(&label(
                "Worksheet effect shown for reference. It is not applied.",
            ));
        }
        Some(pane)
    });
    let planned = crate::armory::planned(build);
    let current = crate::armory::view(&planned, Some(annotated.clone()));
    let redraw_detail = Rc::new(RefCell::new(current.detail));
    target.append(&current.widget);
    tabs.append_page(&target, Some(&gtk::Label::new(Some("Planned gear"))));

    let archive = content();
    archive.append(&label("Ghazzy / Lollash · published Endgame reference"));
    archive.append(&label(
        "Only filled augments are recorded by this export. Empty socket count is unknown.",
    ));
    for &(item, ids) in ARCHIVE {
        let frame = gtk::Frame::new(Some(item.name));
        let list = content();
        if let Some(art) = item_picture(item) {
            list.append(&art);
        }
        for id in ids {
            list.append(&row(item, &Socket::Filled((*id).into()), &data));
        }
        frame.set_child(Some(&list));
        archive.append(&frame);
    }
    tabs.append_page(
        &scrolled(&archive),
        Some(&gtk::Label::new(Some("Published example"))),
    );

    let work = content();
    work.append(&label(
        "Personal socket worksheet · planned equipment bases",
    ));
    work.append(&label("Record exact socket contents per build and inspect the augment artwork and effects. The ceiling includes special sockets and does not establish how many are actually present. Worksheet entries go into native backups. Only an explicit Apply action includes supported ordinary runes in calculations on a copied plan. Captured items never change."));
    let status = label("");
    status.set_wrap(true);
    work.append(&status);
    tabs.append_page(
        &scrolled(&work),
        Some(&gtk::Label::new(Some("My worksheet"))),
    );
    let capture = vertical(5);
    capture.append(&label("Current Set I evidence overrides earlier captures for the same slot. Missing rolls aren’t filled by the planned gear."));
    let source: Value = serde_json::from_str(include_str!(
        "../../../assets/preview/in-game-equipment.json"
    ))
    .expect("pinned game capture");
    let items = crate::armory::capture(&source, &planned);
    let d = data.clone();
    let socket_notes: crate::armory::SocketPanel = Rc::new(move |slot| {
        if slot != "boots" {
            return None;
        }
        let boots = *ITEMS.iter().find(|i| i.slot == "boots")?;
        let info = vertical(4);
        info.append(&row(boots, &Socket::Unknown, &d));
        info.append(&label("One occupied marker is visible. Its contents and the total available count were not recorded."));
        Some(info)
    });
    let sets = gtk::Stack::builder()
        .vexpand(true)
        .hhomogeneous(false)
        .build();
    sets.add_titled(
        &crate::armory::view(&items, Some(socket_notes.clone())).widget,
        Some("capture-one"),
        "Set I",
    );
    let archive = crate::armory::capture_set(&source, &planned, "II");
    sets.add_titled(
        &crate::armory::view(&archive, Some(socket_notes)).widget,
        Some("capture-two"),
        "Archived Set II",
    );
    let select = gtk::StackSwitcher::builder()
        .stack(&sets)
        .halign(gtk::Align::Start)
        .build();
    capture.append(&select);
    capture.append(&sets);
    tabs.append_page(&capture, Some(&gtk::Label::new(Some("In-game capture"))));
    if let Some(mut edit) = edit {
        let shared = edit.build.clone();
        let data = release.to_owned();
        let db = edit.store.clone();
        let workbook_status = status.clone();
        let outer = edit.updated;
        let target_weak = target.downgrade();
        let detail = redraw_detail.clone();
        edit.updated = Rc::new(move |chosen| {
            saved.replace(chosen.model(calc::planned()));
            if let Some(dst) = target_weak.upgrade() {
                replace_contents(&dst);
                let m = crate::armory::planned(&chosen.model(calc::planned()));
                let view = crate::armory::view(&m, Some(annotated.clone()));
                detail.replace(view.detail);
                dst.append(&view.widget);
            }
            outer(chosen);
        });
        let flags = gtk::CheckButton::with_label(
            "I confirm the filled entries are one ordinary socket per planned item",
        );
        work.append(&flags);
        let row = gtk::Box::new(gtk::Orientation::Horizontal, 7);
        let apply = gtk::Button::with_label("Apply confirmed runes");
        let clear = gtk::Button::with_label("Clear applied runes");
        apply.set_sensitive(false);
        row.append(&apply);
        row.append(&clear);
        work.append(&row);
        let a = apply.downgrade();
        flags.connect_toggled(move |x| {
            if let Some(a) = a.upgrade() {
                a.set_sensitive(x.is_active());
            }
        });
        let updated = edit.updated.clone();
        for (button, apply) in [(apply, true), (clear, false)] {
            let (store, build, data, updated, s) = (
                db.clone(),
                shared.clone(),
                data.clone(),
                updated.clone(),
                workbook_status.clone(),
            );
            button.connect_clicked(move |_| {
                let result = {
                    let build = build.borrow();
                    store.set_socket_projection(&build, &data, apply)
                };
                match result {
                    Ok(next) => {
                        build.replace(next.clone());
                        updated(next);
                        s.set_text(if apply {
                            "Verified ordinary runes saved and applied to this build."
                        } else {
                            "Applied runes cleared. Worksheet entries preserved."
                        });
                    }
                    Err(e) => s.set_text(&e.to_string()),
                }
            });
        }
        let panel = content();
        panel.append(&crate::gear_roll_editor::page(edit));
        tabs.append_page(
            &scrolled(&panel),
            Some(&gtk::Label::new(Some("Edit rolls"))),
        );
    }
    tabs.set_current_page(Some(0));

    let id = build["workspace_id"].as_i64().unwrap_or(0);
    let Some(store) = store else {
        status.set_text("The build library is unavailable. The worksheet has been left unchanged.");
        return b;
    };
    let (version,initial)=match store.load_worksheet(id).map_err(|e|e.to_string()).and_then(|row| match row{
        Some((version,doc))=>sockets::decode(&doc,&data).map(|draft|(version,draft)),
        None=>{
            let legacy=config_path(id).map(|path|load(&path,&data)).transpose()?.flatten();
            if legacy.is_some(){status.set_text("Loaded the older worksheet. The next edit saves it into this build's native database without changing the original file.");}
            Ok((0,legacy.unwrap_or_default()))
        }
    }){
        Ok(v)=>v,
        Err(e)=>{
            status.set_text(&format!("Saved worksheet could not be loaded: {e}. Original left untouched."));
            return b;
        }
    };
    sockets.replace(initial);
    redraw_detail.borrow()();
    let revision = Cell::new(version);
    let release = release.to_owned();
    let save: Save = Rc::new(move |sheet| {
        let next = store
            .save_worksheet(id, revision.get(), &sockets::encode(sheet), &release)
            .map_err(|e| e.to_string())?;
        revision.set(next);
        Ok(())
    });
    let sheet = sockets;
    for &item in ITEMS {
        let frame = gtk::Frame::new(Some(item.name));
        let inside = content();
        if let Some(art) = item_picture(item) {
            inside.append(&art);
        }
        let caps: Vec<_> = std::iter::once("Not recorded".to_owned())
            .chain(
                (0..=item.worksheet_limit)
                    .map(|k| format!("{k} declared socket{}", if k == 1 { "" } else { "s" })),
            )
            .collect();
        let sizes =
            gtk::DropDown::from_strings(&caps.iter().map(String::as_str).collect::<Vec<_>>());
        let index = sheet.borrow().get(item.slot).map_or(0, |v| v.len() + 1);
        sizes.set_selected(index as u32);
        inside.append(&sizes);
        let rows = vertical(7);
        inside.append(&rows);
        let refreshing = Rc::new(Cell::new(false));
        let redraw: Rc<dyn Fn()> = {
            let render = redraw_detail.clone();
            let (rows, sheet, data, status, save) = (
                rows.clone(),
                sheet.clone(),
                data.clone(),
                status.clone(),
                save.clone(),
            );
            Rc::new(move || {
                replace_contents(&rows);
                let current = sheet.borrow().get(item.slot).cloned();
                let Some(current) = current else {
                    rows.append(&label("Socket state not recorded."));
                    return;
                };
                if current.is_empty() {
                    rows.append(&label("No sockets declared."));
                }
                let compatible: Vec<_> = data
                    .iter()
                    .filter(|(_, a)| effect(item, a).is_some())
                    .map(|(id, a)| (id.clone(), a.name.clone()))
                    .collect();
                for (i, id) in current.iter().enumerate() {
                    let pane = vertical(3);
                    pane.append(&row(item, id, &data));
                    let choices: Vec<_> = ["Contents not recorded", "Leave socket empty"]
                        .into_iter()
                        .chain(compatible.iter().map(|(_, n)| n.as_str()))
                        .collect();
                    let pick = gtk::DropDown::from_strings(&choices);
                    pick.set_selected(match id {
                        Socket::Unknown => 0,
                        Socket::Empty => 1,
                        Socket::Filled(id) => compatible
                            .iter()
                            .position(|(k, _)| k == id)
                            .map_or(0, |x| x + 2)
                            as u32,
                    });
                    let ids = compatible.clone();
                    let (p, s, d, st, pane_copy) = (
                        save.clone(),
                        sheet.clone(),
                        data.clone(),
                        status.clone(),
                        pane.downgrade(),
                    );
                    let render = render.clone();
                    let last = Rc::new(Cell::new(pick.selected()));
                    let changing = Rc::new(Cell::new(false));
                    pick.connect_selected_notify(move |q| {
                        if changing.get() {
                            return;
                        }
                        let chosen = match q.selected() {
                            0 => Socket::Unknown,
                            1 => Socket::Empty,
                            i => {
                                let Some((id, _)) = ids.get((i - 2) as usize) else {
                                    return;
                                };
                                Socket::Filled(id.clone())
                            }
                        };
                        let Some(mut proposed) = s.borrow().get(item.slot).cloned() else {
                            return;
                        };
                        proposed[i] = chosen.clone();
                        match update(&p, &s, &d, item.slot, proposed) {
                            Ok(()) => {
                                st.set_text("Worksheet saved.");
                                last.set(q.selected());
                                render.borrow()();
                                if let Some(pane_copy) = pane_copy.upgrade() {
                                    if let Some(w) = pane_copy.first_child() {
                                        pane_copy.remove(&w);
                                    }
                                    pane_copy.prepend(&row(item, &chosen, &d));
                                }
                            }
                            Err(e) => {
                                st.set_text(&e);
                                changing.set(true);
                                q.set_selected(last.get());
                                changing.set(false);
                            }
                        }
                    });
                    pane.append(&pick);
                    rows.append(&pane);
                }
            })
        };
        {
            let (p, s, d, st, repaint) = (
                save.clone(),
                sheet.clone(),
                data.clone(),
                status.clone(),
                redraw.clone(),
            );
            let refresh_detail = redraw_detail.clone();
            sizes.connect_selected_notify(move |q| {
                if refreshing.get() {
                    return;
                }
                let old = s.borrow().get(item.slot).cloned();
                let no = q.selected() as usize;
                let result = if no == 0 {
                    if old.iter().flatten().any(|s| s.id().is_some()) {
                        Err("Clear filled augments before marking sockets unrecorded.".into())
                    } else {
                        let mut next = s.borrow().clone();
                        next.remove(item.slot);
                        p(&next).map(|()| {
                            s.replace(next);
                        })
                    }
                } else {
                    let mut proposed = old.clone().unwrap_or_default();
                    if proposed.iter().skip(no - 1).any(|s| s.id().is_some()) {
                        Err("Clear filled augments before reducing socket count.".into())
                    } else {
                        proposed.resize(no - 1, Socket::Unknown);
                        update(&p, &s, &d, item.slot, proposed)
                    }
                };
                match result {
                    Ok(()) => {
                        st.set_text("Worksheet saved.");
                        repaint();
                        refresh_detail.borrow()();
                    }
                    Err(e) => {
                        st.set_text(&e);
                        refreshing.set(true);
                        q.set_selected(old.map_or(0, |v| v.len() + 1) as u32);
                        refreshing.set(false);
                    }
                }
            });
        }
        redraw();
        frame.set_child(Some(&inside));
        work.append(&frame);
    }
    b
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    #[ignore = "requires a local GTK display"]
    fn native_roadmap_socket_evidence() {
        gtk::init().unwrap();
        let db = builds::Store::memory().unwrap();
        let build = db
            .create("Roadmap QA", "Witch", "Infernalist", true)
            .unwrap();
        let release = catalog::default_release();
        let catalog = read_catalog(&release).unwrap();
        let mut sheet = Sheet::new();
        sheet.insert(
            "main".into(),
            vec![Socket::Filled("RuneEnhanceGreater".into())],
        );
        db.save_worksheet(build.id, 0, &sockets::encode(&sheet), &release)
            .unwrap();

        fn inspect(widget: &gtk::Widget, texts: &mut Vec<String>, pictures: &mut Vec<String>) {
            if let Some(label) = widget.downcast_ref::<gtk::Label>() {
                texts.push(label.text().to_string());
            }
            if let Some(picture) = widget
                .downcast_ref::<gtk::Picture>()
                .filter(|p| p.paintable().is_some())
            {
                pictures.push(picture.alternative_text().unwrap_or_default().into());
            }
            let mut child = widget.first_child();
            while let Some(w) = child {
                inspect(&w, texts, pictures);
                child = w.next_sibling();
            }
        }
        let status = |b: &builds::Build, applied: bool| {
            let model = b.model(calc::planned());
            let roadmap = crate::evidence_view::progression(&model, Some(&catalog));
            let (mut text, mut pictures) = (Vec::new(), Vec::new());
            inspect(roadmap.upcast_ref(), &mut text, &mut pictures);
            assert!(pictures.iter().any(|t| t == "Bones of Ullr"));
            assert!(pictures.iter().any(|t| t == "Bone Wand"));
            assert!(
                text.iter()
                    .any(|t| t.contains("Socket present · contents not recorded"))
            );
            assert!(
                text.iter()
                    .any(|t| t.contains("Socket states were not recorded for this archived stage"))
            );
            assert_eq!(text.iter().any(|t| t == "Greater Iron Rune"), applied);
            assert_eq!(pictures.iter().any(|t| t == "Greater Iron Rune"), applied);
            assert_eq!(
                text.iter().any(|t| t == "50% increased Spell Damage"),
                applied
            );
        };
        status(&build, false);
        let b = db.set_socket_projection(&build, &release, true).unwrap();
        status(&b, true);
        let b = db.set_socket_projection(&b, &release, false).unwrap();
        status(&b, false);
        assert!(db.load_worksheet(build.id).unwrap().is_some());
    }

    #[test]
    fn pinned_art_effects_and_worksheet_validation() {
        let path = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../data")
            .join(catalog::DATASET);
        let d = read_catalog(&path).unwrap();
        assert_eq!(
            effect(ITEMS[0], &d["RuneEnhanceGreater"]).unwrap(),
            &["50% increased Spell Damage"]
        );
        assert!(effect(ITEMS[1], &d["RuneEnhanceGreater"]).is_none());
        assert_eq!(
            effect(ITEMS[2], &d["TalismanSpecial7"]).unwrap(),
            &["8% increased Reservation Efficiency of Minion Skills"]
        );
        assert!(
            ARCHIVE
                .iter()
                .all(|(item, ids)| ids.iter().all(|id| effect(*item, &d[*id]).is_some()))
        );
        let mut s = Sheet::new();
        s.insert(
            "body".into(),
            vec![
                Socket::Unknown,
                Socket::Empty,
                Socket::Filled("RuneFireGreater".into()),
            ],
        );
        s.insert(
            "off".into(),
            vec![Socket::Filled("TalismanSpecial7".into())],
        );
        assert!(validate(&s, &d).is_ok());
        let round_path = std::env::temp_dir()
            .join(format!("demon-socket-qa-{}", std::process::id()))
            .join("roundtrip.json");
        save(&round_path, &s).unwrap();
        assert_eq!(load(&round_path, &d).unwrap(), Some(s.clone()));
        std::fs::remove_dir_all(round_path.parent().unwrap()).unwrap();
        s.insert(
            "head".into(),
            vec![Socket::Filled("TalismanSpecial7".into())],
        );
        assert!(validate(&s, &d).is_err());
        s.remove("head");
        s.insert(
            "off".into(),
            vec![Socket::Filled("RuneEnhanceGreater".into())],
        );
        assert!(validate(&s, &d).is_err());
        s.insert("off".into(), vec![Socket::Unknown; 4]);
        assert!(validate(&s, &d).is_err());
    }
}
