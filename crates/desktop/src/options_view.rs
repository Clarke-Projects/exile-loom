//! Native dashboard for the application-owned loopback MCP server.
use crate::mcp_service::{Endpoint, Phase, Service, Settings, Tool};
use gtk::prelude::*;
use gtk4 as gtk;
use serde_json::{Value, json};
use std::cell::{RefCell, RefMut};
use std::fs::{File, OpenOptions};
use std::io::Read;
use std::os::unix::fs::OpenOptionsExt;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

const LIMIT: u64 = 512;
thread_local! { static MCP: RefCell<Service> = RefCell::new(Service::default()); }
fn service<T>(f: impl FnOnce(RefMut<'_, Service>) -> T) -> T {
    MCP.with(|state| f(state.borrow_mut()))
}
pub(super) fn stop_managed_server() {
    service(|mut s| s.stop());
}

// The owned MCP process is pinned to the release passed at its launch.
// Stop stale servers and prevent old Options dialogs from restarting them.
thread_local! {
    static CATALOG_TRANSITION: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
    static CATALOG_EPOCH: std::cell::Cell<u64> = const { std::cell::Cell::new(0) };
}
pub(super) fn begin_catalog_transition() {
    CATALOG_TRANSITION.set(true);
    CATALOG_EPOCH.set(CATALOG_EPOCH.get().wrapping_add(1));
    service(|mut s| {
        if matches!(s.phase, Phase::Starting | Phase::Running) {
            s.stop();
            s.detail = "Stopped for a game-data version change. Reopen Options to start with the selected version.".into();
        }
    });
}
pub(super) fn finish_catalog_transition() {
    CATALOG_TRANSITION.set(false);
}
fn catalog_endpoint_current(epoch: u64) -> bool {
    !CATALOG_TRANSITION.get() && CATALOG_EPOCH.get() == epoch
}

fn options_path() -> Option<PathBuf> {
    std::env::var_os("XDG_CONFIG_HOME")
        .map(PathBuf::from)
        .filter(|p| p.is_absolute())
        .or_else(|| {
            std::env::var_os("HOME")
                .map(PathBuf::from)
                .filter(|p| p.is_absolute())
                .map(|p| p.join(".config"))
        })
        .map(|p| p.join("demon-magus/options.json"))
}
fn load(path: &Path) -> Result<Settings, String> {
    let file = match File::open(path) {
        Ok(f) => f,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(Settings::default()),
        Err(e) => return Err(e.to_string()),
    };
    let mut bytes = vec![];
    file.take(LIMIT + 1)
        .read_to_end(&mut bytes)
        .map_err(|e| e.to_string())?;
    if bytes.len() as u64 > LIMIT {
        return Err("Options file is too large.".into());
    }
    let raw: Value =
        serde_json::from_slice(&bytes).map_err(|_| "Options file is not valid JSON.")?;
    let count = raw.as_object().map(|o| o.len());
    let catalog = || {
        raw["mcp_catalog_lookup"]
            .as_bool()
            .ok_or("Missing MCP catalog preference.")
    };
    match (raw["schema"].as_u64(), count) {
        (Some(1), Some(2)) => Ok(Settings {
            catalog: catalog()?,
            ..Settings::default()
        }),
        (Some(2), Some(4)) => Ok(Settings {
            catalog: catalog()?,
            port: raw["mcp_http_port"]
                .as_u64()
                .and_then(|n| u16::try_from(n).ok())
                .filter(|&p| p >= 1024)
                .ok_or("Invalid MCP HTTP port.")?,
            calculations: raw["mcp_calculations"]
                .as_bool()
                .ok_or("Missing MCP calculations preference.")?,
            ..Settings::default()
        }),
        (Some(2), Some(5)) => Ok(Settings {
            catalog: catalog()?,
            port: raw["mcp_http_port"]
                .as_u64()
                .and_then(|n| u16::try_from(n).ok())
                .filter(|&p| p >= 1024)
                .ok_or("Invalid MCP HTTP port.")?,
            calculations: raw["mcp_calculations"]
                .as_bool()
                .ok_or("Missing MCP calculations preference.")?,
            auto_approve: raw["mcp_auto_approve"].as_bool().unwrap_or(false),
        }),
        _ => Err("Unsupported options file format.".into()),
    }
}
fn save(path: &Path, prefs: Settings) -> Result<(), String> {
    load(path)?;
    if prefs.port < 1024 {
        return Err("Choose a port from 1024 to 65535.".into());
    }
    let dir = path.parent().ok_or("No options directory.")?;
    std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    let time = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_err(|e| e.to_string())?
        .as_nanos();
    let tmp = dir.join(format!(".options-{}-{time}.tmp", std::process::id()));
    let mut file = OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(0o600)
        .open(&tmp)
        .map_err(|e| e.to_string())?;
    let result = (|| {
        serde_json::to_writer(
            &mut file,
            &json!({
                "schema":2, "mcp_catalog_lookup":prefs.catalog,
                "mcp_http_port":prefs.port, "mcp_calculations":prefs.calculations,
                "mcp_auto_approve":prefs.auto_approve
            }),
        )
        .map_err(std::io::Error::other)?;
        file.sync_all()?;
        std::fs::rename(&tmp, path)
    })();
    if result.is_err() {
        let _ = std::fs::remove_file(tmp);
    }
    result.map_err(|e| e.to_string())
}

pub(super) fn show(win: &gtk::ApplicationWindow, release: &Path, baseline: Option<&Path>) {
    let endpoint = std::env::current_exe()
        .ok()
        .and_then(|p| Endpoint::from_exe(&p, release, baseline));
    let dialog = gtk::Window::builder()
        .title("Options · MCP Server")
        .transient_for(win)
        .modal(true)
        .destroy_with_parent(true)
        .default_width(870)
        .default_height(790)
        .build();
    dialog.set_widget_name("planner-options");
    dialog.add_css_class("planner-app");
    let title = gtk::HeaderBar::builder().show_title_buttons(false).build();
    title.set_title_widget(Some(&gtk::Label::new(Some("Options · MCP Server"))));
    let close = gtk::Button::with_label("Done");
    close.set_widget_name("mcp-options-close");
    let window = dialog.downgrade();
    close.connect_clicked(move |_| {
        if let Some(window) = window.upgrade() {
            window.close();
        }
    });
    title.pack_end(&close);
    dialog.set_titlebar(Some(&title));
    dialog.set_child(Some(&content(endpoint, options_path())));
    dialog.present();
}

fn section(name: &str, description: &str) -> gtk::Box {
    let b = crate::content();
    let title = crate::label(name);
    title.add_css_class("title-2");
    b.append(&title);
    b.append(&crate::label(description));
    b
}
fn tool_lines(list: &gtk::Box, tools: &[Tool], running: bool) {
    while let Some(w) = list.first_child() {
        list.remove(&w);
    }
    if !running {
        list.append(&crate::label(
            "Start the server to inspect the tools it actually advertises.",
        ));
        return;
    }
    let mut domains = vec![
        "Core",
        "Calculations",
        "Catalog",
        "Builds",
        "Passive Tree",
        "Crafting",
        "Loot Filters",
        "Other",
    ];
    for tool in tools {
        if !domains.contains(&tool.domain()) {
            domains.push(tool.domain());
        }
    }
    for domain in domains {
        let mut entries = tools.iter().filter(|t| t.domain() == domain).peekable();
        if entries.peek().is_none() {
            continue;
        }
        let title = crate::label(domain);
        title.add_css_class("title-2");
        list.append(&title);
        for tool in entries {
            let tx = crate::label(&format!("{} · {}", tool.name, tool.description));
            tx.set_selectable(true);
            tx.set_widget_name(&format!("mcp-tool-{}", tool.name));
            list.append(&tx);
        }
    }
}

fn content(ep: Option<Endpoint>, path: Option<PathBuf>) -> gtk::Box {
    let b = crate::vertical(0);
    let status_panel = crate::content();
    status_panel.add_css_class("plan-hero");
    let title = crate::heading("MCP Server");
    status_panel.append(&title);
    let status = crate::label("");
    status.set_widget_name("mcp-service-status");
    status_panel.append(&status);
    let url = crate::label("");
    url.set_widget_name("mcp-running-endpoint");
    url.set_selectable(true);
    status_panel.append(&url);
    let buttons = gtk::Box::new(gtk::Orientation::Horizontal, 7);
    let start = gtk::Button::with_label("Start server");
    start.add_css_class("suggested-action");
    start.set_widget_name("mcp-start-server");
    let stop = gtk::Button::with_label("Stop");
    stop.set_widget_name("mcp-stop-server");
    let test = gtk::Button::with_label("Test connection");
    test.set_widget_name("mcp-test-server");
    for w in [&start, &stop, &test] {
        buttons.append(w);
    }
    status_panel.append(&buttons);
    b.append(&status_panel);

    let tabs = gtk::Notebook::new();
    tabs.set_vexpand(true);
    tabs.set_widget_name("mcp-dashboard-pages");
    let clients = crate::mcp_clients::page(Rc::new(|| service(|s| s.url())));
    tabs.append_page(
        &crate::scrolled(&clients),
        Some(&gtk::Label::new(Some("Clients"))),
    );

    let loaded = path.as_deref().map(load).transpose();
    let value = loaded.as_ref().ok().and_then(|r| *r).unwrap_or_default();
    let tool_page = section(
        "Tool groups",
        "Core stays available. Choose the optional groups to publish. Tool changes take effect after Apply and restart.",
    );
    let calc = gtk::CheckButton::with_label(
        "Calculations · damage, recovery and requirements from the bundled plan",
    );
    calc.set_widget_name("mcp-calculations");
    calc.set_active(value.calculations);
    let catalog = gtk::CheckButton::with_label("Catalog · exact pinned game-data lookup");
    catalog.set_active(value.catalog);
    catalog.set_widget_name("mcp-catalog-lookup");
    let auto_approve = gtk::CheckButton::with_label(
        "Auto-approve builds · apply validated build proposals immediately (trusted agents only)",
    );
    auto_approve.set_active(value.auto_approve);
    auto_approve.set_widget_name("mcp-auto-approve");
    let mandatory =
        gtk::CheckButton::with_label("Core · built-in planned profile (always available)");
    mandatory.set_active(true);
    mandatory.set_sensitive(false);
    for w in [&mandatory, &calc, &catalog, &auto_approve] {
        tool_page.append(w);
    }
    let shown = crate::vertical(7);
    shown.set_widget_name("mcp-advertised-tools");
    tool_page.append(&gtk::Separator::new(gtk::Orientation::Horizontal));
    tool_page.append(&shown);
    tabs.append_page(
        &crate::scrolled(&tool_page),
        Some(&gtk::Label::new(Some("Tools"))),
    );

    let settings = section(
        "Server settings",
        "Streamable HTTP on this computer only. No telemetry, API key or remote access. Agents can read builds and submit proposals. Auto-approve builds applies to ordinary validated build edits. Filter, archive/restore and backup import proposals always need your approval in the app.",
    );
    let line = gtk::Box::new(gtk::Orientation::Horizontal, 10);
    line.append(&crate::label("HTTP port"));
    let port = gtk::SpinButton::with_range(1024., 65535., 1.);
    port.set_value(f64::from(value.port));
    port.set_numeric(true);
    port.set_widget_name("mcp-http-port");
    port.update_property(&[gtk::accessible::Property::Label("HTTP port")]);
    line.append(&port);
    settings.append(&line);
    settings.append(&crate::label("Endpoint: 127.0.0.1 · /mcp. The server stops when the app exits. If you change ports, reconfigure clients from the Clients tab."));
    let issue = crate::label("");
    issue.set_widget_name("mcp-settings-notice");
    if let Err(e) = &loaded {
        issue.set_text(&format!("Could not read saved settings: {e}"));
    }
    if ep.is_none() {
        issue.set_text("MCP executable missing. Open the packaged launcher, or build desktop and demon-planner-mcp together.");
    }
    settings.append(&issue);
    tabs.append_page(
        &crate::scrolled(&settings),
        Some(&gtk::Label::new(Some("Settings"))),
    );
    b.append(&tabs);
    tabs.set_current_page(Some(if service(|s| s.phase == Phase::Running) {
        0
    } else {
        2
    }));

    let footer = gtk::Box::new(gtk::Orientation::Horizontal, 8);
    footer.set_margin_top(8);
    footer.set_margin_bottom(13);
    footer.set_margin_start(22);
    let apply = gtk::Button::with_label("Apply and restart");
    apply.set_widget_name("mcp-apply-restart");
    let defaults = gtk::Button::with_label("Reset settings fields");
    footer.append(&apply);
    footer.append(&defaults);
    b.append(&footer);
    {
        let (p, c, d, aa) = (
            port.clone(),
            calc.clone(),
            catalog.clone(),
            auto_approve.clone(),
        );
        defaults.connect_clicked(move |_| {
            let defaults = Settings::default();
            p.set_value(f64::from(defaults.port));
            c.set_active(defaults.calculations);
            d.set_active(defaults.catalog);
            aa.set_active(defaults.auto_approve);
        });
    }
    let valid = ep.is_some() && loaded.is_ok();
    let catalog_epoch = CATALOG_EPOCH.get();
    let invoke = {
        let ep = ep.clone();
        let notice = issue.clone();
        let (p, c, d, aa) = (port, calc, catalog, auto_approve);
        Rc::new(move || {
            if !catalog_endpoint_current(catalog_epoch) {
                notice.set_text("Game-data version changing or changed. Close and reopen Options.");
                return;
            }
            let Some(ep) = ep.as_ref() else {
                return;
            };
            p.update();
            let prefs = Settings {
                port: p.value_as_int() as u16,
                calculations: c.is_active(),
                catalog: d.is_active(),
                auto_approve: aa.is_active(),
            };
            if let Some(path) = path.as_deref() {
                if let Err(e) = save(path, prefs) {
                    notice.set_text(&format!("Not applied: {e}"));
                    return;
                }
                notice.set_text("Settings saved locally.");
            } else {
                notice.set_text("Applied for this session. No local configuration directory.");
            }
            service(|mut s| s.start(ep, prefs));
        })
    };
    for w in [&start, &apply] {
        let invoke = invoke.clone();
        w.connect_clicked(move |_| invoke());
    }
    stop.connect_clicked(|_| stop_managed_server());
    test.connect_clicked(|_| service(|mut s| s.probe()));

    let redraw = {
        let (status, url, shown) = (status.downgrade(), url.downgrade(), shown.downgrade());
        let (start, stop, test, apply) = (
            start.downgrade(),
            stop.downgrade(),
            test.downgrade(),
            apply.downgrade(),
        );
        let last = RefCell::new(None::<(Phase, Vec<Tool>)>);
        move || {
            let (
                Some(status),
                Some(url),
                Some(shown),
                Some(start),
                Some(stop),
                Some(test),
                Some(apply),
            ) = (
                status.upgrade(),
                url.upgrade(),
                shown.upgrade(),
                start.upgrade(),
                stop.upgrade(),
                test.upgrade(),
                apply.upgrade(),
            )
            else {
                return gtk::glib::ControlFlow::Break;
            };
            service(|mut s| {
                s.tick();
                let phase = s.phase;
                let prefix = match phase {
                    Phase::Running => "Running",
                    Phase::Starting => "Starting",
                    Phase::Failed => "Server error",
                    Phase::Stopped => "Stopped",
                };
                let detail = format!("{prefix} · {}", s.detail);
                if status.text() != detail {
                    status.set_text(&detail);
                }
                let location = s
                    .url()
                    .unwrap_or_else(|| "Local only · proposals need owner approval".into());
                if url.text() != location {
                    url.set_text(&location);
                }
                let current_catalog = catalog_endpoint_current(catalog_epoch);
                start.set_sensitive(
                    valid && current_catalog && matches!(phase, Phase::Stopped | Phase::Failed),
                );
                stop.set_sensitive(matches!(phase, Phase::Running | Phase::Starting));
                test.set_sensitive(phase == Phase::Running && !s.test_running);
                apply.set_sensitive(valid && current_catalog && phase != Phase::Starting);
                let current = (phase, s.tools.clone());
                if last.borrow().as_ref() != Some(&current) {
                    tool_lines(&shown, &current.1, phase == Phase::Running);
                    last.replace(Some(current));
                }
            });
            gtk::glib::ControlFlow::Continue
        }
    };
    let _ = redraw();
    gtk::glib::timeout_add_local(Duration::from_millis(120), redraw);
    b
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::fs::PermissionsExt;
    use std::time::Instant;
    fn scratch() -> PathBuf {
        std::env::temp_dir().join(format!(
            "demon-native-options-{}-{}",
            std::process::id(),
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ))
    }
    #[test]
    fn options_are_atomic_preserved_and_local() {
        let dir = scratch();
        std::fs::create_dir(&dir).unwrap();
        let path = dir.join("prefs.json");
        std::fs::write(&path, r#"{"schema":1,"mcp_catalog_lookup":false}"#).unwrap();
        assert_eq!(
            load(&path).unwrap(),
            Settings {
                catalog: false,
                ..Settings::default()
            }
        );
        let picked = Settings {
            catalog: false,
            calculations: false,
            port: 8766,
            auto_approve: true,
        };
        save(&path, picked).unwrap();
        assert_eq!(load(&path).unwrap(), picked);
        assert_eq!(path.metadata().unwrap().permissions().mode() & 0o777, 0o600);
        assert_eq!(std::fs::read_dir(&dir).unwrap().count(), 1);
        std::fs::write(&path, r#"{"schema":999,"mcp_catalog_lookup":true}"#).unwrap();
        assert!(save(&path, picked).is_err());
        assert_eq!(
            std::fs::read_to_string(&path).unwrap(),
            r#"{"schema":999,"mcp_catalog_lookup":true}"#
        );
        let _ = std::fs::remove_dir_all(&dir);
    }
    #[test]
    #[ignore = "requires GTK, an isolated display and the built local MCP binary"]
    fn native_options_mcp_switch_and_probe() {
        fn named(w: &gtk::Widget, name: &str) -> Option<gtk::Widget> {
            if w.widget_name() == name {
                return Some(w.clone());
            }
            let mut c = w.first_child();
            while let Some(k) = c {
                if let Some(out) = named(&k, name) {
                    return Some(out);
                }
                c = k.next_sibling();
            }
            None
        }
        let dir = scratch();
        let path = dir.join("options.json");
        gtk::init().unwrap();
        let ep = Endpoint::from_exe(
            &std::env::current_exe().unwrap(),
            &catalog::default_release(),
            None,
        )
        .expect("build the MCP binary first");
        let page = content(Some(ep), Some(path.clone()));
        let window = gtk::Window::builder()
            .child(&page)
            .default_width(720)
            .default_height(650)
            .build();
        crate::build_view::install_theme(&window);
        window.present();
        let widget = |name| named(page.upcast_ref(), name).unwrap();
        let port = widget("mcp-http-port")
            .downcast::<gtk::SpinButton>()
            .unwrap();
        let spare = || {
            std::net::TcpListener::bind("127.0.0.1:0")
                .unwrap()
                .local_addr()
                .unwrap()
                .port()
        };
        let first = spare();
        port.set_value(f64::from(first));
        let press = |name| {
            widget(name)
                .downcast::<gtk::Button>()
                .unwrap()
                .emit_clicked()
        };
        let timed = |condition: &dyn Fn() -> bool| {
            let now = Instant::now();
            let ctx = gtk::glib::MainContext::default();
            while !condition() {
                for _ in 0..16 {
                    if ctx.pending() {
                        ctx.iteration(false);
                    }
                }
                assert!(
                    now.elapsed() < Duration::from_secs(22),
                    "{}",
                    service(|s| s.detail.clone())
                );
                std::thread::sleep(Duration::from_millis(15));
            }
        };
        press("mcp-start-server");
        timed(&|| service(|s| s.phase == Phase::Running));
        // Normal native launcher exposes real saved build calculations as well as proposals.
        assert!(service(|s| s.tools.iter().any(|t| t.name == "get_build")));
        assert!(service(|s| s
            .tools
            .iter()
            .any(|t| t.name == "calculate_build")));
        // Every advertised family must be rendered, including new domains.
        let advertised = service(|s| s.tools.clone());
        timed(&|| {
            advertised
                .iter()
                .all(|tool| named(page.upcast_ref(), &format!("mcp-tool-{}", tool.name)).is_some())
        });
        assert_eq!(service(|s| s.port), Some(first));
        let cat = widget("mcp-catalog-lookup")
            .downcast::<gtk::CheckButton>()
            .unwrap();
        cat.set_active(false);
        let calc = widget("mcp-calculations")
            .downcast::<gtk::CheckButton>()
            .unwrap();
        calc.set_active(false);
        let second = (0..20)
            .map(|_| spare())
            .find(|&p| p != first)
            .expect("a second free port");
        port.set_value(f64::from(second));
        press("mcp-apply-restart");
        timed(&|| service(|s| s.phase == Phase::Running && s.port == Some(second)));
        assert_eq!(service(|s| s.tools.len()), 1);
        assert!(std::net::TcpStream::connect(("127.0.0.1", first)).is_err());
        assert_eq!(
            load(&path).unwrap(),
            Settings {
                port: second,
                catalog: false,
                calculations: false,
                auto_approve: false
            }
        );
        press("mcp-test-server");
        timed(&|| service(|s| s.phase == Phase::Running && !s.test_running));
        press("mcp-stop-server");
        assert!(std::net::TcpStream::connect(("127.0.0.1", second)).is_err());
        assert_eq!(service(|s| s.phase), Phase::Stopped);
        let occupied = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let other_port = occupied.local_addr().unwrap().port();
        port.set_value(f64::from(other_port));
        press("mcp-start-server");
        timed(&|| service(|s| s.phase == Phase::Failed));
        assert!(service(|s| s.url()).is_none());
        assert!(std::net::TcpStream::connect(("127.0.0.1", other_port)).is_ok());
        drop(occupied);

        // A catalog transition stops the actual managed process before data
        // changes, and even a synthetic click cannot restart an old endpoint.
        let transition_port = spare();
        port.set_value(f64::from(transition_port));
        press("mcp-start-server");
        timed(&|| service(|s| s.phase == Phase::Running));
        begin_catalog_transition();
        assert_eq!(service(|s| s.phase), Phase::Stopped);
        assert!(std::net::TcpStream::connect(("127.0.0.1", transition_port)).is_err());
        press("mcp-start-server");
        assert_eq!(service(|s| s.phase), Phase::Stopped);
        finish_catalog_transition();
        timed(&|| !widget("mcp-start-server").is_sensitive());
        press("mcp-start-server");
        assert_eq!(service(|s| s.phase), Phase::Stopped);
        assert_eq!(load(&path).unwrap().port, transition_port);
        let fresh = content(
            Endpoint::from_exe(
                &std::env::current_exe().unwrap(),
                &catalog::default_release(),
                None,
            ),
            Some(path.clone()),
        );
        window.set_child(Some(&fresh));
        let fresh_start = named(fresh.upcast_ref(), "mcp-start-server")
            .unwrap()
            .downcast::<gtk::Button>()
            .unwrap();
        timed(&|| fresh_start.is_sensitive());
        fresh_start.emit_clicked();
        timed(&|| service(|s| s.phase == Phase::Running && s.port == Some(transition_port)));
        stop_managed_server();
        window.close();
        let _ = std::fs::remove_dir_all(&dir);
    }
}
