//! Own the app's local MCP child. No external process is adopted or stopped.
use serde_json::{Value, json};
use std::io::{BufRead, BufReader, Read, Write};
use std::net::{Ipv4Addr, SocketAddr, TcpStream};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::mpsc::{self, Receiver, TryRecvError};
use std::time::{Duration, Instant};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Settings {
    pub port: u16,
    pub calculations: bool,
    pub catalog: bool,
    pub auto_approve: bool,
}
impl Default for Settings {
    fn default() -> Self {
        Self {
            port: 8765,
            calculations: true,
            catalog: true,
            auto_approve: false,
        }
    }
}

#[derive(Clone, Debug)]
pub struct Endpoint {
    command: PathBuf,
    catalog: PathBuf,
}
fn executable(path: &Path) -> bool {
    use std::os::unix::fs::PermissionsExt;
    path.metadata()
        .is_ok_and(|m| m.is_file() && m.permissions().mode() & 0o111 != 0)
}
impl Endpoint {
    pub fn from_exe(exe: &Path, catalog: &Path) -> Option<Self> {
        let dir = exe.parent()?;
        let dir = if dir.file_name().is_some_and(|n| n == "deps") {
            dir.parent()?
        } else {
            dir
        };
        let command = dir.join("demon-planner-mcp");
        executable(&command).then(|| Self {
            command,
            catalog: catalog.to_owned(),
        })
    }
    fn args(&self, settings: Settings) -> Vec<std::ffi::OsString> {
        let mut a = vec![
            "--http-port".into(),
            settings.port.to_string().into(),
            "--exit-on-stdin-eof".into(),
        ];
        if !settings.calculations {
            a.push("--without-calculations".into());
        }
        if settings.catalog {
            a.extend(["--release".into(), self.catalog.as_os_str().to_owned()]);
            // Operator-owned pinned release directory only. Never accept a
            // patch path from a client or silently use the same snapshot twice.
            if (catalog::verify_supported_100c(&self.catalog).is_ok()
                || catalog::verify_supported_100c_v3(&self.catalog).is_ok())
                && let Some(parent) = self.catalog.parent()
            {
                let baseline = parent.join(catalog::DATASET);
                if baseline != self.catalog && catalog::verify_base(&baseline).is_ok() {
                    a.extend(["--patch-baseline".into(), baseline.into_os_string()]);
                }
            }

            // The proposal tools validate against the pinned tree and the
            // owner's local build store; both live behind the same catalog
            // gate. Without --builds-db the child keeps its old surface.
            if let Some(db) = builds::path() {
                a.extend(["--builds-db".into(), db.as_os_str().to_owned()]);
                if settings.calculations {
                    a.push("--with-saved-calculations".into());
                }
            }
        }
        if settings.auto_approve {
            a.push("--auto-approve".into());
        }
        a
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Phase {
    Stopped,
    Starting,
    Running,
    Failed,
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Tool {
    pub name: String,
    pub description: String,
}
impl Tool {
    pub fn domain(&self) -> &'static str {
        match self.name.as_str() {
            "planned_profile" => "Core",
            "catalog_lookup" => "Catalog",
            "planned_calculations"
            | "calculate_build"
            | "explain_stat"
            | "compare_gear"
            | "calculate_saved_build"
            | "explain_saved_stat"
            | "preview_build_calculations"
            | "compare_saved_builds" => "Calculations",
            name if name.starts_with("craft_") => "Crafting",
            name if name.contains("filter") => "Loot Filters",
            name if name.contains("build")
                || name.contains("proposal")
                || name.contains("backup") =>
            {
                "Builds"
            }
            name if name.contains("passive") => "Passive Tree",
            _ => "Other",
        }
    }
}
struct Probe {
    protocol: String,
    version: String,
    tools: Vec<Tool>,
}
enum Event {
    Ready(Result<u16, String>),
    Checked(Result<Probe, String>),
}
pub struct Service {
    child: Option<Child>,
    events: Option<Receiver<Event>>,
    send: Option<mpsc::Sender<Event>>,
    pub phase: Phase,
    pub detail: String,
    pub tools: Vec<Tool>,
    pub port: Option<u16>,
    pub settings: Option<Settings>,
    pub test_running: bool,
    started: Instant,
}
impl Default for Service {
    fn default() -> Self {
        Self {
            child: None,
            events: None,
            send: None,
            phase: Phase::Stopped,
            detail: "No server is running.".into(),
            tools: vec![],
            port: None,
            settings: None,
            test_running: false,
            started: Instant::now(),
        }
    }
}
impl Service {
    pub fn start(&mut self, endpoint: &Endpoint, settings: Settings) {
        self.stop();
        let launch = Command::new(&endpoint.command)
            .args(endpoint.args(settings))
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn();
        let mut child = match launch {
            Ok(child) => child,
            Err(e) => {
                self.fail(format!("Could not launch the local MCP server: {e}"));
                return;
            }
        };
        let (tx, rx) = mpsc::channel();
        let mut stdout = BufReader::new(child.stdout.take().expect("piped MCP stdout"));
        let mut err = child.stderr.take().expect("piped MCP stderr");
        let tx_read = tx.clone();
        std::thread::spawn(move || {
            let mut line = String::new();
            let ready = (&mut stdout)
                .take(256)
                .read_line(&mut line)
                .is_ok_and(|n| n > 0);
            let port = ready
                .then_some(line.trim())
                .and_then(|s| s.strip_prefix("MCP_HTTP_READY http://127.0.0.1:"))
                .and_then(|s| s.strip_suffix("/mcp"))
                .and_then(|s| s.parse::<u16>().ok())
                .filter(|&p| p != 0 && (settings.port == 0 || p == settings.port));
            if let Some(port) = port {
                let _ = tx_read.send(Event::Ready(Ok(port)));
            } else {
                let mut detail = String::new();
                // A failed launch closes stderr. Bound diagnostic bytes and the GUI wait.
                let _ = (&mut err).take(500).read_to_string(&mut detail);
                let mut detail = detail.trim().replace(char::is_control, " ");
                if detail.is_empty() {
                    detail = "Server did not return a valid local endpoint.".into();
                }
                let _ = tx_read.send(Event::Ready(Err(detail)));
            }
        });
        self.child = Some(child);
        self.events = Some(rx);
        self.send = Some(tx);
        self.phase = Phase::Starting;
        self.detail = "Starting server and checking its MCP handshake…".into();
        self.settings = Some(settings);
        self.started = Instant::now();
    }
    pub fn stop(&mut self) {
        if let Some(mut child) = self.child.take() {
            let _ = child.kill();
            let _ = child.wait();
        }
        self.phase = Phase::Stopped;
        self.port = None;
        self.settings = None;
        self.detail = "No server is running.".into();
        self.tools.clear();
        self.send = None;
        self.events = None;
        self.test_running = false;
    }
    fn fail(&mut self, message: String) {
        self.stop();
        self.phase = Phase::Failed;
        self.detail = message;
    }
    pub fn url(&self) -> Option<String> {
        (self.phase == Phase::Running)
            .then_some(self.port)
            .flatten()
            .map(|p| format!("http://127.0.0.1:{p}/mcp"))
    }
    pub fn probe(&mut self) {
        if self.test_running {
            return;
        }
        let (Some(port), Some(tx)) = (self.port, self.send.clone()) else {
            return;
        };
        self.test_running = true;
        self.detail = "Checking the HTTP MCP handshake…".into();
        std::thread::spawn(move || {
            let _ = tx.send(Event::Checked(check(port)));
        });
    }
    pub fn tick(&mut self) {
        loop {
            let event = self.events.as_ref().map(Receiver::try_recv);
            match event {
                Some(Ok(Event::Ready(Ok(port)))) => {
                    self.port = Some(port);
                    self.probe();
                }
                Some(Ok(Event::Ready(Err(e)))) => {
                    self.fail(e);
                    break;
                }
                Some(Ok(Event::Checked(result))) => {
                    self.test_running = false;
                    match result {
                        Ok(Probe {
                            protocol,
                            version,
                            tools,
                        }) => {
                            let expected = self.settings.unwrap_or_default();
                            let has = |name| tools.iter().any(|t| t.name == name);
                            if !has("planned_profile")
                                || has("planned_calculations") != expected.calculations
                                || has("catalog_lookup") != expected.catalog
                            {
                                self.fail(
                                    "Server did not advertise the configured tool groups.".into(),
                                );
                                break;
                            }
                            self.phase = Phase::Running;
                            self.detail = format!(
                                "Connected · server v{version} · protocol {protocol} · {} available tools (build and filter changes follow review settings).",
                                tools.len()
                            );
                            self.tools = tools;
                        }
                        Err(e) => {
                            self.fail(format!("MCP connection check failed: {e}"));
                            break;
                        }
                    }
                }
                Some(Err(TryRecvError::Disconnected)) | Some(Err(TryRecvError::Empty)) | None => {
                    break;
                }
            }
        }
        if self.phase == Phase::Starting && self.started.elapsed() > Duration::from_secs(18) {
            self.fail("The server did not start within 18 seconds.".into());
        } else if self.phase == Phase::Running
            && self
                .child
                .as_mut()
                .is_some_and(|p| !matches!(p.try_wait(), Ok(None)))
        {
            self.fail("The local MCP server stopped unexpectedly.".into());
        }
    }
}
impl Drop for Service {
    fn drop(&mut self) {
        self.stop();
    }
}

fn post(port: u16, msg: &Value, extra: &[(&str, &str)]) -> Result<(u16, String, Vec<u8>), String> {
    let addr = SocketAddr::from((Ipv4Addr::LOCALHOST, port));
    let deadline = Instant::now() + Duration::from_secs(3);
    let mut s =
        TcpStream::connect_timeout(&addr, Duration::from_secs(2)).map_err(|e| e.to_string())?;
    s.set_write_timeout(Some(Duration::from_secs(2)))
        .map_err(|e| e.to_string())?;
    let body = msg.to_string();
    write!(s, "POST /mcp HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\nAccept: application/json, text/event-stream\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n", body.len())
        .map_err(|e| e.to_string())?;
    for (name, value) in extra {
        if value.len() > 256 || !value.bytes().all(|b| b.is_ascii_graphic()) {
            return Err("Invalid response session header.".into());
        }
        write!(s, "{name}: {value}\r\n").map_err(|e| e.to_string())?;
    }
    write!(s, "\r\n{body}").map_err(|e| e.to_string())?;
    let mut buf = [0; 4096];
    let mut reply = Vec::new();
    loop {
        let remaining = deadline.saturating_duration_since(Instant::now());
        if remaining.is_zero() {
            return Err("HTTP check timed out.".into());
        }
        s.set_read_timeout(Some(remaining))
            .map_err(|e| e.to_string())?;
        let n = s.read(&mut buf).map_err(|e| e.to_string())?;
        if n == 0 {
            break;
        }
        reply.extend_from_slice(&buf[..n]);
        if reply.len() > 136 * 1024 {
            return Err("HTTP check response exceeded the bounded tool-list limit.".into());
        }
    }
    let cut = reply
        .windows(4)
        .position(|w| w == b"\r\n\r\n")
        .ok_or("Malformed HTTP reply.")?;
    let head = std::str::from_utf8(&reply[..cut])
        .map_err(|_| "Malformed HTTP headers.")?
        .to_owned();
    let code = head
        .lines()
        .next()
        .and_then(|l| l.split_whitespace().nth(1))
        .and_then(|s| s.parse().ok())
        .ok_or("No HTTP response code.")?;
    Ok((code, head, reply[cut + 4..].to_vec()))
}
fn check(port: u16) -> Result<Probe, String> {
    let (status, head, body) = post(
        port,
        &json!({"jsonrpc":"2.0","id":1,"method":"initialize",
        "params":{"protocolVersion":"2025-11-25","capabilities":{},"clientInfo":{"name":"Demon Magus Dashboard","version":"1"}}}),
        &[],
    )?;
    if status != 200 {
        return Err(format!("Initialize returned HTTP {status}."));
    }
    let initial: Value = serde_json::from_slice(&body).map_err(|_| "Invalid initialize reply.")?;
    let version = initial["result"]["protocolVersion"]
        .as_str()
        .ok_or("Missing negotiated version.")?;
    if initial["id"] != 1 || initial["result"]["serverInfo"]["name"] != "demon-planner-mcp" {
        return Err("The port did not respond as Demon Magus MCP.".into());
    }
    let session = head.lines().find_map(|line| {
        let (k, v) = line.split_once(':')?;
        k.eq_ignore_ascii_case("Mcp-Session-Id").then_some(v.trim())
    });
    let mut args = vec![("MCP-Protocol-Version", version)];
    if let Some(s) = session {
        args.push(("Mcp-Session-Id", s));
    }
    let (status, _, _) = post(
        port,
        &json!({"jsonrpc":"2.0","method":"notifications/initialized"}),
        &args,
    )?;
    if status != 202 {
        return Err(format!("Ready notification returned HTTP {status}."));
    }
    let (status, _, data) = post(
        port,
        &json!({"jsonrpc":"2.0","id":2,"method":"tools/list","params":{}}),
        &args,
    )?;
    if status != 200 {
        return Err(format!("Tools list returned HTTP {status}."));
    }
    let value: Value = serde_json::from_slice(&data).map_err(|_| "Invalid tools list.")?;
    let tools = value["result"]["tools"]
        .as_array()
        .ok_or("No reported tools.")?;
    if value["id"] != 2 || tools.len() > 64 {
        return Err("Invalid tools list.".into());
    }
    let tools = tools
        .iter()
        .map(|t| {
            let name = t["name"].as_str().ok_or("Tool missing a name.")?;
            let description = t["description"]
                .as_str()
                .ok_or("Tool missing a description.")?;
            if t["annotations"]["readOnlyHint"] != true {
                // The proposal tools are the single approved exception:
                // they write only to the owner's proposal inbox, never
                // into a build or a filter file, and applying stays
                // owner-gated (or owner-controlled via the auto-approve
                // setting for builds). Every other write-enabled tool is
                // still refused.
                if !matches!(
                    name,
                    "propose_build"
                        | "propose_build_edits"
                        | "propose_filter"
                        | "stage_filter_text"
                        | "stage_native_backup"
                ) {
                    return Err("Unexpected write-enabled tool.".into());
                }
            }
            Ok(Tool {
                name: name.into(),
                description: description.into(),
            })
        })
        .collect::<Result<Vec<_>, String>>()?;
    let version_label = initial["result"]["serverInfo"]["version"]
        .as_str()
        .filter(|s| !s.is_empty() && s.len() <= 32 && !s.chars().any(char::is_control))
        .ok_or("Missing server version.")?;
    Ok(Probe {
        protocol: version.into(),
        version: version_label.into(),
        tools,
    })
}
