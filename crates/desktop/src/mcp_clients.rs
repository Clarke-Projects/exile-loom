use gtk::prelude::*;
use gtk4 as gtk;
use serde_json::{Value, json};
use std::io::{Read, Write};
use std::os::unix::fs::{OpenOptionsExt, PermissionsExt};
use std::path::{Path, PathBuf};
use std::rc::Rc;

const ID: &str = "demon-magus";
const MAX: u64 = 512 * 1024;
type R<T> = Result<T, Box<dyn std::error::Error>>;
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Client {
    Codex,
    Claude,
    Code,
    Cursor,
    OpenCode,
}
impl Client {
    const ALL: [Self; 5] = [
        Self::Codex,
        Self::Claude,
        Self::Code,
        Self::Cursor,
        Self::OpenCode,
    ];
    fn name(self) -> &'static str {
        match self {
            Self::Codex => "Codex",
            Self::Claude => "Claude Code",
            Self::Code => "VS Code",
            Self::Cursor => "Cursor",
            Self::OpenCode => "OpenCode",
        }
    }
    fn exe(self) -> &'static str {
        match self {
            Self::Codex => "codex",
            Self::Claude => "claude",
            Self::Code => "code",
            Self::Cursor => "cursor",
            Self::OpenCode => "opencode",
        }
    }
    fn relative(self) -> &'static str {
        match self {
            Self::Codex => ".codex/config.toml",
            Self::Claude => ".claude.json",
            Self::Code => ".config/Code/User/mcp.json",
            Self::Cursor => ".cursor/mcp.json",
            Self::OpenCode => ".config/opencode/opencode.json",
        }
    }
    fn table(self) -> &'static str {
        match self {
            Self::Cursor => "mcpServers",
            Self::OpenCode => "mcp",
            _ => "servers",
        }
    }
    fn automatic(self) -> bool {
        matches!(self, Self::Code | Self::Cursor | Self::OpenCode)
    }
    fn record(self, url: &str) -> Value {
        match self {
            Self::Cursor => json!({"url":url}),
            Self::OpenCode => json!({"type":"remote","url":url,"enabled":true}),
            _ => json!({"type":"http","url":url}),
        }
    }
    fn snippet(self, url: &str) -> String {
        match self {
            Self::Codex => format!("codex mcp add {ID} --url {url}"),
            Self::Claude => format!("claude mcp add --transport http --scope user {ID} {url}"),
            _ => {
                let mut v = json!({});
                v[self.table()][ID] = self.record(url);
                serde_json::to_string_pretty(&v).unwrap()
            }
        }
    }
    fn detected(self, home: &Path) -> bool {
        home.join(self.relative()).exists()
            || std::env::var_os("PATH").is_some_and(|p| {
                std::env::split_paths(&p).any(|p| {
                    p.join(self.exe())
                        .metadata()
                        .is_ok_and(|m| m.is_file() && m.permissions().mode() & 0o111 != 0)
                })
            })
    }
}
fn valid(url: &str) -> bool {
    url.strip_prefix("http://127.0.0.1:")
        .and_then(|s| s.strip_suffix("/mcp"))
        .filter(|s| !s.is_empty() && s.bytes().all(|c| c.is_ascii_digit()))
        .and_then(|p| p.parse::<u16>().ok())
        .is_some_and(|p| p > 0)
}
fn read(path: &Path) -> R<Option<(Vec<u8>, u32)>> {
    match path.symlink_metadata() {
        Ok(m) if !m.is_file() || m.file_type().is_symlink() => {
            return Err("Not a regular configuration file.".into());
        }
        Ok(m) if m.len() > MAX => return Err("Configuration exceeds the safe size limit.".into()),
        Ok(m) => {
            let mut buf = vec![];
            std::fs::File::open(path)?
                .take(MAX + 1)
                .read_to_end(&mut buf)?;
            if buf.len() as u64 > MAX {
                return Err("Configuration exceeds the safe size limit.".into());
            }
            Ok(Some((buf, m.permissions().mode() & 0o777)))
        }
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(e.into()),
    }
}
fn write(path: &Path, value: &Value, old: Option<&[u8]>, mode: u32) -> R<()> {
    let dir = path.parent().ok_or("Missing directory.")?;
    std::fs::create_dir_all(dir)?;
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)?
        .as_nanos();
    let tmp = dir.join(format!(".demon-mcp-{}-{now}", std::process::id()));
    let mut f = std::fs::OpenOptions::new()
        .mode(mode)
        .write(true)
        .create_new(true)
        .open(&tmp)?;
    let result: R<()> = (|| {
        serde_json::to_writer_pretty(&mut f, value)?;
        f.write_all(b"\n")?;
        f.sync_all()?;
        if read(path)?.as_ref().map(|(bytes, _)| bytes.as_slice()) != old {
            return Err("The configuration changed. Refresh and retry.".into());
        }
        std::fs::rename(&tmp, path)?;
        Ok(())
    })();
    if result.is_err() {
        let _ = std::fs::remove_file(tmp);
    }
    result
}
fn owned_path(home: &Path, c: Client) -> PathBuf {
    home.join(".config/demon-magus/client-configs")
        .join(format!("{}.json", c.exe()))
}
fn object(raw: &Option<(Vec<u8>, u32)>) -> R<Value> {
    let v = if let Some((bytes, _)) = raw {
        serde_json::from_slice::<Value>(bytes).map_err(|_|"Not strict JSON (comments or trailing commas may be present). Use Copy setup; this file was not changed.")?
    } else {
        json!({})
    };
    if !v.is_object() {
        return Err("Expected a JSON configuration object.".into());
    }
    Ok(v)
}
fn configure(home: &Path, c: Client, url: Option<&str>) -> R<&'static str> {
    if !c.automatic() {
        return Err("Use the client-native setup command.".into());
    }
    if url.is_some_and(|u| !valid(u)) {
        return Err("Expected the app's local MCP URL.".into());
    }
    let path = home.join(c.relative());
    let receipt = owned_path(home, c);
    // Do not write through client config directory symlinks.
    for p in [&path, &receipt] {
        let home = home.canonicalize()?;
        let mut a = p.parent();
        while let Some(parent) = a {
            if parent.exists() {
                if !parent.canonicalize()?.starts_with(&home) {
                    return Err("Configuration directory resolves outside home.".into());
                }
                break;
            }
            a = parent.parent();
        }
    }
    let raw = read(&path)?;
    let prior = read(&receipt)?;
    let known = object(&prior)?;
    let expected = known
        .get("url")
        .and_then(Value::as_str)
        .filter(|u| valid(u))
        .map(|u| c.record(u));
    let mut data = object(&raw)?;
    let table = data
        .as_object_mut()
        .unwrap()
        .entry(c.table())
        .or_insert_with(|| json!({}));
    let table = table
        .as_object_mut()
        .ok_or("Unexpected MCP configuration section.")?;
    if let Some(existing) = table.get(ID) {
        if expected.as_ref() != Some(existing) {
            return Err(
                "A Demon Magus entry exists but this app does not own it. Nothing was changed."
                    .into(),
            );
        }
    }
    let old = raw.as_ref().map(|(v, _)| v.as_slice());
    let mode = raw.as_ref().map_or(0o600, |(_, m)| *m);
    if let Some(url) = url {
        table.insert(ID.into(), c.record(url));
        write(&path, &data, old, mode)?;
        write(
            &receipt,
            &json!({"url":url}),
            prior.as_ref().map(|(v, _)| v.as_slice()),
            0o600,
        )?;
        Ok("Configured Demon Magus. Reload the client to connect.")
    } else {
        if table.remove(ID).is_none() {
            return Ok("No Demon Magus entry to remove.");
        }
        write(&path, &data, old, mode)?;
        write(
            &receipt,
            &json!({}),
            prior.as_ref().map(|(v, _)| v.as_slice()),
            0o600,
        )?;
        Ok("Removed only the Demon Magus entry.")
    }
}
fn state(home: &Path, c: Client, endpoint: Option<&str>) -> String {
    if !c.automatic() {
        return if c.detected(home) {
            "Detected · client-native setup"
        } else {
            "Not detected · client-native setup"
        }
        .into();
    }
    let path = home.join(c.relative());
    let current = (|| -> R<Option<Value>> {
        let doc = object(&read(&path)?)?;
        Ok(doc[c.table()].get(ID).cloned())
    })();
    match current {
        Ok(Some(entry)) => {
            let own = read(&owned_path(home, c))
                .and_then(|r| object(&r))
                .ok()
                .and_then(|r| r["url"].as_str().filter(|u| valid(u)).map(|u| c.record(u)));
            if own.as_ref() == Some(&entry) {
                match endpoint {
                    Some(url) if entry["url"].as_str() == Some(url) => {
                        "Configured for this endpoint"
                    }
                    Some(_) => "Configured for an old port · reconfigure",
                    None => "Configured by Demon Magus · server stopped",
                }
            } else {
                "Existing entry · not managed by this app"
            }
        }
        Ok(None) if c.detected(home) => "Detected · not configured",
        Ok(None) => "Not detected · setup available",
        Err(_) => "Configuration unreadable · copy setup",
    }
    .into()
}

pub(super) fn page(endpoint: Rc<dyn Fn() -> Option<String>>) -> gtk::Box {
    let b = crate::content();
    let title = crate::label("AI clients");
    title.add_css_class("title-2");
    b.append(&title);
    b.append(&crate::label("Set up a client for the running endpoint. Only the client you choose is changed. Detection does not mean connected."));
    let Some(home) = std::env::var_os("HOME")
        .map(PathBuf::from)
        .filter(|p| p.is_absolute())
    else {
        b.append(&crate::label("No local home directory available."));
        return b;
    };
    let status = crate::label("");
    status.set_widget_name("mcp-client-action-status");
    let refresh = gtk::Button::with_label("Refresh client status");
    refresh.set_tooltip_text(Some(
        "Check local client installations and Demon Magus configuration entries",
    ));
    refresh.set_halign(gtk::Align::Start);
    b.append(&refresh);
    b.append(&status);
    for c in Client::ALL {
        let row = gtk::Box::new(gtk::Orientation::Horizontal, 8);
        let description = crate::vertical(4);
        description.set_hexpand(true);
        description.append(&crate::label(c.name()));
        let current = crate::label(&state(&home, c, endpoint().as_deref()));
        description.append(&current);
        row.append(&description);
        let (h, l, ep) = (home.clone(), current.downgrade(), endpoint.clone());
        refresh.connect_clicked(move |_| {
            if let Some(l) = l.upgrade() {
                l.set_text(&state(&h, c, ep().as_deref()));
            }
        });
        {
            let (h, l, ep) = (home.clone(), current.downgrade(), endpoint.clone());
            let previous = std::cell::RefCell::new(endpoint());
            gtk::glib::timeout_add_local(std::time::Duration::from_millis(300), move || {
                let Some(l) = l.upgrade() else {
                    return gtk::glib::ControlFlow::Break;
                };
                let now = ep();
                if *previous.borrow() != now {
                    l.set_text(&state(&h, c, now.as_deref()));
                    previous.replace(now);
                }
                gtk::glib::ControlFlow::Continue
            });
        }
        if c.automatic() {
            for (name, remove) in [("Configure / Reconfigure", false), ("Remove", true)] {
                let btn = gtk::Button::with_label(name);
                btn.set_valign(gtk::Align::Center);
                row.append(&btn);
                let (h, e, s, l) = (
                    home.clone(),
                    endpoint.clone(),
                    status.downgrade(),
                    current.downgrade(),
                );
                btn.connect_clicked(move |_| {
                    let Some(s) = s.upgrade() else { return };
                    let url = if remove { None } else { e() };
                    if !remove && url.as_deref().is_none_or(|u| !valid(u)) {
                        s.set_text("Start the local server from Settings first.");
                        return;
                    }
                    match configure(&h, c, url.as_deref()) {
                        Ok(text) => s.set_text(text),
                        Err(error) => s.set_text(&error.to_string()),
                    }
                    if let Some(l) = l.upgrade() {
                        l.set_text(&state(&h, c, e().as_deref()));
                    }
                });
            }
        }
        let copy = gtk::Button::with_label(if c.automatic() {
            "Copy setup"
        } else {
            "Copy setup command"
        });
        copy.set_valign(gtk::Align::Center);
        row.append(&copy);
        let (e, s) = (endpoint.clone(), status.downgrade());
        copy.connect_clicked(move |button| {
            let Some(s) = s.upgrade() else { return };
            let Some(url) = e().filter(|u| valid(u)) else {
                s.set_text("Start the local server from Settings first.");
                return;
            };
            button.clipboard().set_text(&c.snippet(&url));
            s.set_text("Copied client setup.");
        });
        b.append(&row);
        b.append(&gtk::Separator::new(gtk::Orientation::Horizontal));
    }
    b
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn managed_clients_roundtrip_preserves_unrelated_and_rejects_foreign() {
        let home =
            std::env::temp_dir().join(format!("demon-mcp-client-test-{}", std::process::id()));
        std::fs::create_dir(&home).unwrap();
        let a = "http://127.0.0.1:8001/mcp";
        let b = "http://127.0.0.1:8011/mcp";
        for c in [Client::Code, Client::Cursor, Client::OpenCode] {
            let path = home.join(c.relative());
            let mut unrelated = json!({"otherSetting":true});
            unrelated[c.table()]["other"] = json!({"url":"https://example.test"});
            write(&path, &unrelated, None, 0o600).unwrap();
            configure(&home, c, Some(a)).unwrap();
            assert!(state(&home, c, Some(a)).contains("this endpoint"));
            assert!(state(&home, c, Some(b)).contains("old port"));
            configure(&home, c, Some(b)).unwrap();
            assert_eq!(
                object(&read(&path).unwrap()).unwrap()[c.table()][ID],
                c.record(b)
            );
            configure(&home, c, None).unwrap();
            assert_eq!(object(&read(&path).unwrap()).unwrap(), unrelated);
            unrelated[c.table()][ID] = json!({"url":"https://example.test"});
            std::fs::write(&path, unrelated.to_string()).unwrap();
            assert!(configure(&home, c, Some(a)).is_err());
            assert!(configure(&home, c, None).is_err());
            assert_eq!(object(&read(&path).unwrap()).unwrap(), unrelated);
        }
        assert!(!valid("http://127.0.0.1:22/mcp;test"));
        std::fs::remove_dir_all(home).unwrap();
    }
}
